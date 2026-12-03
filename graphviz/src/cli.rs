//! `dot` command line interface.
//!
//! Port of upstream argument handling:
//! - `$GV_C/lib/gvc/gvc.c` (`gvParseArgs`) drives a config pre-pass over
//!   `-v…`/`-O`/`-c` before the main flag loop;
//! - `$GV_C/lib/common/args.c` (`neato_extra_args`) owns the `-n` semantics;
//! - `$GV_C/lib/common/input.c` (`dotneato_args_initialize`, `getFlagOpt`,
//!   `dotneato_usage`) owns the flag switch, the value lookup and the usage
//!   text.
//!
//! Deviations, all mandated by the M0 plan (Task 2 brief and controller
//! rulings):
//! - the `-V` banner is date-free and deterministic: `dot - graphviz version
//!   16.1.0` (upstream appends the build date);
//! - `--` terminates option parsing (upstream has no `--` and reports
//!   `option -- unrecognized`);
//! - getopt-style bundling of single-character flags (`-yx`) is accepted;
//!   upstream's main loop reads only `argv[i][1]` and drops the rest of the
//!   argument (`-v` consumes its whole argument here too, mirroring the
//!   config pre-pass that removes it from argv);
//! - the brief fixes the `Options` fields, so flags whose upstream effect has
//!   no field yet (`-q`, `-s`, `-l`, `--filepath=`; `-c` is not a field but
//!   an early exit — see `config_pre_pass`)
//!   are recognized and consumed — keeping argument positions faithful —
//!   while their effects land with the tasks that own them.  W1 adds the two
//!   engine-owned reads: `-x` → `Options::reduce` (upstream `Reduce`) and the
//!   `-L…` fdp family → `Options::fdp` (upstream's `fdp_parms`).
//!
//! Deviations introduced with the M0 input pipeline (Task 11, probed on the
//! reference binary):
//! - `-Tcanon` is byte-exact; `-Tdot`/`-Tgv` reuse the same writer without a
//!   layout (upstream lays the graph out first, so their output carries `pos`,
//!   `bb` and the layout-time attribute order — real layout is M1);
//! - every other recognized format (C's device list) is accepted at argument
//!   time but its render reports the M0 boundary — an explicit
//!   not-implemented error, exit 1 — instead of bytes (SVG lands with Task
//!   14, plain with Task 15); the `-o` file is still created and its
//!   first-graph slot consumed, it just stays empty (see `gvc::Job::render`);
//! - the layout engines that really lay out (`neato`, `fdp`, `sfdp`, `twopi`,
//!   `circo`, `osage`, `patchwork`) fail with an explicit not-implemented
//!   error where C runs a real layout (`gvc` documents the boundary); the nop
//!   family (`-Knop`, `-Knop1`, `-Knop2`) is ported, and `-Tcanon` under it
//!   is byte-exact;
//! - layout-engine diagnostics are partly absent: `-v` prints no `Using
//!   render/device/layout` lines, `-q` does not yet raise the reporting level
//!   (`agseterr` lands with the error-reporting task), and the layout-time
//!   warnings (charset, font metrics, port resolution, `layout` set on a
//!   non-root graph) are not produced.

#![allow(
    unfulfilled_lint_expectations,
    reason = "strict disallowed-macros table is only active under CLIPPY_CONF_DIR"
)]
#![expect(
    clippy::disallowed_macros,
    reason = "C's stderr text is the product: usage, errors and warnings exit verbatim (RULEBOOK §1 error model)"
)]

use std::io::Read;
use std::io;
use std::io::Write;

use crate::VERSION;
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::cgraph::parser::{ErrorKind, parse_stream_named_with_warnings};
use crate::gvc::{self, Engine, LAYOUT_PLUGIN_LIST, LayoutFailure};

/// Program name used in messages. Upstream derives it from `argv[0]`'s basename
/// (`dotneato_basename`); the binary installed by this crate is always `dot`.
const CMD_NAME: &str = "dot";

/// Exit code when usage is printed due to a bad flag (upstream `cmd/dot` runs
/// with `GvExitOnUsage` set, so `dotneato_usage(argv0, 1)` exits 1).
const EXIT_USAGE: i32 = 1;

/// The fdp tuning flags `-L<name>[=<value>]` (lib/common/args.c:150-185
/// `setFDPAttr`, :186-220 `fdp_extra_args`) write C's process-global
/// `fdp_parms` (lib/common/globals.c:22-35 — the static initializer is the
/// default set; lib/fdpgen/fdp.h:93-104 the struct).  W1 parses and stores
/// them exactly (including `setDouble`/`setInt`'s error path); W7's fdp wave
/// consumes them.
#[derive(Clone, Debug, PartialEq)]
pub struct FdpParams {
    /// `-Lg` → `useGrid = 0` (grid acceleration off).
    pub use_grid: bool,
    /// `-LO` → `useNew = 0`.
    pub use_new: bool,
    /// `-Ln<int>`; C's static default `-1`.
    pub num_iters: i32,
    /// `-LU<int>`; static default `50`.
    pub unscaled: i32,
    /// `-LC<double>`; static default `0.0`.
    pub c: f64,
    /// `-LT*<double>` (the `*` scales the temperature); static default
    /// `1.0`.  Distinct from plain `-LT`, which writes `T0`.
    pub tfact: f64,
    /// `-LT<double>` (initial temperature); static default `-1.0`
    /// ("unset" — tlayout.c:164's `if (D_T0 == -1.0)` read).
    pub t0: f64,
    /// `-Lm<double>`; static default `HUGE_VAL`.
    pub mlimit: f64,
}

impl Default for FdpParams {
    fn default() -> Self {
        // lib/common/globals.c:22-35, field for field.
        FdpParams {
            use_grid: true,
            use_new: true,
            num_iters: -1,
            unscaled: 50,
            c: 0.0,
            tfact: 1.0,
            t0: -1.0,
            mlimit: f64::INFINITY,
        }
    }
}

/// `setDouble` (args.c:123-132): any `strtod`-parsable prefix stores
/// (trailing garbage ignored, exactly like `strtod`); a leading non-number
/// is `Err` — the caller renders `bad value in flag -L%s - ignored`.
fn set_fdp_double(current: &mut f64, value: &str) -> Result<(), ()> {
    match crate::common::strconv::c_strtod(value) {
        Some((d, _)) => {
            *current = d;
            Ok(())
        }
        None => Err(()),
    }
}

/// `setInt` (args.c:134-143): `strtol` prefix, `(int)` truncation
/// (LONG/INT extremes truncate like C's `(int)` cast).
fn set_fdp_int(current: &mut i32, value: &str) -> Result<(), ()> {
    match crate::common::strconv::c_strtol(value) {
        Some(v) => {
            *current = v as i32;
            Ok(())
        }
        None => Err(()),
    }
}

/// Parsed `dot` command line (Task 2 brief; field set is fixed there).
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// `-K<engine>`; `None` falls back to the command name upstream
    /// (input.c:427-437), i.e. `dot`.
    pub engine: Option<String>,
    /// `-T<format>`; upstream default is `dot` (input.c:439-446).
    pub format: String,
    /// `-Gname=val` graph attribute defaults.
    pub graph_attrs: Vec<(String, String)>,
    /// `-Nname=val` node attribute defaults.
    pub node_attrs: Vec<(String, String)>,
    /// `-Ename=val` edge attribute defaults.
    pub edge_attrs: Vec<(String, String)>,
    /// `-n[<level>]` no-layout level (upstream `Nop`); `0` means "not given".
    pub no_layout: u8,
    /// `-o<file>`; upstream keeps one output job per `-o`, the brief fixes a
    /// single `Option`, so the last `-o` wins.
    pub outfile: Option<String>,
    /// `-O` (args.c:97-99, `gvc->common.auto_outfile_names`): derive the
    /// output filename from the input name and the format (gvdevice.c:85-113),
    /// one file per rendered graph.  Overrides every `-o` — the usage text says
    /// so and `auto_output_filename` overwrites `job->output_filename`.
    pub auto_outfile: bool,
    /// Non-option arguments, in order.
    pub files: Vec<String>,
    /// `-P` (input.c:362-364): render the plugin graph instead of the inputs.
    pub plugin_graph: bool,
    /// `-v[<level>]` (upstream counts levels; the brief fixes a `bool`).
    pub verbose: bool,
    /// `-x` (upstream `Reduce`, set by BOTH the neato pre-pass
    /// args.c:46-48 and the main loop input.c:412-414 — same effect):
    /// scan_graph_mode's singleton/tree elimination (stuff.c:216), consumed
    /// by W5's neato init.
    pub reduce: bool,
    /// The `-L…` fdp tuning flags (upstream writes the `fdp_parms` global).
    pub fdp: FdpParams,
    /// `-y` (upstream `Y_invert = true`, input.c:415-416): the writers flip
    /// every y through `yDir(y, GD_bb.UR.y + GD_bb.LL.y)` (output.c:31-37) —
    /// `-Tplain`'s coordinates and `-Tdot`'s attached geometry; `-Tsvg` is
    /// byte-invariant (its Y_GOES_DOWN flag selects the same translate arm,
    /// emit.c:1570-1581) and `-Tcanon` sees no coordinates.
    pub y_invert: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            engine: None,
            format: "dot".to_string(),
            graph_attrs: Vec::new(),
            node_attrs: Vec::new(),
            edge_attrs: Vec::new(),
            no_layout: 0,
            outfile: None,
            auto_outfile: false,
            files: Vec::new(),
            plugin_graph: false,
            verbose: false,
            reduce: false,
            fdp: FdpParams::default(),
            y_invert: false,
        }
    }
}

/// Version banner printed by `-V` (and by `-v`, upstream input.c:239-243,
/// :267): `%s - %s version %s (%s)`, the build stamp pinned to the
/// reference's.
fn version_banner() -> String {
    format!(
        "{CMD_NAME} - graphviz version {VERSION} ({})",
        crate::BUILD_DATE
    )
}

/// Full usage message; upstream interpolates `argv[0]` verbatim into the
/// `Usage:` line, then emits the three "(additional options for …)" headers
/// and only then the flag/item groups — the exact emission order of
/// `dotneato_usage` (`$GV_C/lib/common/input.c:90-96`), byte-matched
/// including trailing spaces.
fn usage_message(argv0: Option<&str>) -> String {
    let argv0 = argv0.unwrap_or(CMD_NAME);
    format!(
        concat!(
            "Usage: {} [-Vv?] [-(GNEA)name=val] [-(KTlso)<val>] <dot files>\n",
            "(additional options for neato)    [-x] [-n<v>]\n",
            "(additional options for fdp)      [-L(gO)] [-L(nUCT)<val>]\n",
            "(additional options for config)  [-cv]\n",
            "\n",
            " -V          - Print version and exit\n",
            " -v[n]       - Enable verbose mode at level 1, or set to the level 'n' if provided\n",
            " -Gname=val  - Set graph attribute 'name' to 'val'\n",
            " -Nname=val  - Set node attribute 'name' to 'val'\n",
            " -Ename=val  - Set edge attribute 'name' to 'val'\n",
            " -Aname=val  - Set attribute 'name' to 'val' for graph, node, and edge\n",
            " -Tv         - Set output format to 'v'\n",
            " -Kv         - Set layout engine to 'v' (overrides default based on command name)\n",
            " -lv         - Use external library 'v'\n",
            " -ofile      - Write output to 'file'\n",
            " -O          - Automatically generate an output filename based on the input filename with a .'format' appended. (Causes all -ofile options to be ignored.) \n",
            " -P          - Internally generate a graph of the current plugins. \n",
            " -q[l]       - Set level of message suppression (=1)\n",
            " -s[v]       - Scale input by 'v' (=72)\n",
            " -y          - Invert y coordinate in output\n",
            "\n",
            " -n[v]       - No layout mode 'v' (=1)\n",
            " -x          - Reduce graph\n",
            "\n",
            " -Lg         - Don't use grid\n",
            " -LO         - Use old attractive force\n",
            " -Lm<l>      - Set m-limit to l\n",
            " -Ln<i>      - Set number of iterations to i\n",
            " -LU<i>      - Set unscaled factor to i\n",
            " -LC<v>      - Set overlap expansion factor to v\n",
            " -LT[*]<v>   - Set temperature (temperature factor) to v\n",
            "\n",
            " -c          - Configure plugins (Writes $prefix/lib/graphviz/config \n",
            "               with available plugin information.  Needs write privilege.)\n",
            " -?          - Print usage and exit\n",
        ),
        argv0
    )
}

/// `dotneato_usage(argv0, 1)` (`$GV_C/lib/common/input.c:76-101`): with
/// `GvExitOnUsage` set, the message plus usage go to stderr and `cmd/dot`
/// exits 1.
fn usage_error(argv0: &str, message: &str) -> String {
    let mut err = String::from(message);
    err.push_str(&usage_message(Some(argv0)));
    err
}

/// `agerrorf("%s: option -%c unrecognized\n\n", cmdname, c)` followed by
/// `dotneato_usage` (input.c:418-421). `agerrorf` prepends the `Error: `
/// prefix (`lib/cgraph/agerror.c:112`). `flag` is `None` for a bare `-`,
/// where upstream reports `argv[i][1] == '\0'`.
fn unrecognized_option_error(argv0: &str, flag: Option<char>) -> String {
    let Some(c) = flag else {
        // a bare `-` reaches the switch with `c = argv[i][1] == '\0'`, so
        // `agerrorf`'s `%c` writes a NUL into the message buffer and every
        // byte after it — the rest of the text and both newlines — is
        // truncated away.  C therefore prints "Error: dot: option -" and the
        // usage on the same line (probed, od-verified).
        return usage_error(argv0, &format!("Error: {CMD_NAME}: option -"));
    };
    usage_error(
        argv0,
        &format!("Error: {CMD_NAME}: option -{c} unrecognized\n\n"),
    )
}

/// "Missing argument for -X flag" plus usage. Upstream prints these with plain
/// `fprintf` (no `Error: ` prefix, input.c:285/293/301/310/318/338/368/377)
/// before calling `dotneato_usage`.
fn missing_argument_error(argv0: &str, flag: char) -> String {
    usage_error(argv0, &format!("Missing argument for -{flag} flag\n"))
}

/// Splits an upstream `global_def` declaration `name[=value]`
/// (`$GV_C/lib/common/input.c:178-193`). A declaration without `=` keeps C's
/// default right-hand side `"true"` (`char *rhs = "true"`), which is what the
/// oracle prints for `dot -Tcanon -Gfoo` (`graph [foo=true]`).
fn split_def(dcl: &str) -> (String, String) {
    match dcl.split_once('=') {
        Some((name, val)) => (name.to_string(), val.to_string()),
        None => (dcl.to_string(), "true".to_string()),
    }
}

/// glibc `atoi`, i.e. `(int)strtol(s, NULL, 10)`: leading whitespace and an
/// optional sign are skipped, base-10 digits are consumed up to the first
/// other character, overflow saturates at `LONG_MAX`/`LONG_MIN`, and the
/// result is truncated to the low 32 bits of `long`. Upstream feeds every
/// `-n`/`-q`/`-v` value through it (args.c:51, input.c:386, args.c:94), so
/// the truncation is observable: the oracle rejects `-n2147483648`
/// (`(int)…` = `INT_MIN`) and `-n4294967296` (`(int)…` = 0) but accepts
/// `-n2147483647`. `strtol` skips C `isspace`, which includes `\v` — the one
/// member Rust's `char::is_ascii_whitespace` leaves out.
fn atoi(s: &str) -> i32 {
    let body = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\u{0B}');
    let negative = body.starts_with('-');
    let digits = body
        .strip_prefix('-')
        .or_else(|| body.strip_prefix('+'))
        .unwrap_or(body);
    let mut acc = 0i64;
    for b in digits.bytes() {
        let d = match b {
            b'0'..=b'9' => i64::from(b - b'0'),
            _ => break,
        };
        // Accumulate sign-aware so a negative overflow saturates at `i64::MIN`
        // exactly like `strtol`, not at `-i64::MAX`.
        acc = if negative {
            acc.saturating_mul(10).saturating_sub(d)
        } else {
            acc.saturating_mul(10).saturating_add(d)
        };
    }
    acc as i32
}

/// Upstream `getFlagOpt` (`$GV_C/lib/common/input.c:181-196`): the value is
/// whatever follows the flag character inside the same argument, else — only
/// if the next argument exists and neither is empty nor starts with `-` —
/// that argument (consumed by advancing `i`).
fn take_value(rest: &str, args: &[String], i: &mut usize) -> Option<String> {
    if !rest.is_empty() {
        return Some(rest.to_string());
    }
    let next = args.get(*i + 1)?;
    if next.is_empty() || next.starts_with('-') {
        return None;
    }
    *i += 1;
    Some(next.clone())
}

/// What the ordered scan terminated early with. Upstream checks `-V…` /
/// `--version` and `-?…` / `--help` inline in the same loop that parses every
/// other flag (input.c:264-274), so an earlier flag error wins over a later
/// `-V`, and vice versa; it likewise rejects an unknown `-T` value right in
/// its own case (input.c:321-341, `graphviz_exit(1)`), so all three fire at
/// the argument's position: `-Tbogus -V` never reaches the banner, `-Tbogus
/// -?` never reaches the usage, `-Tbogus -q0` never warns — while an earlier
/// `-q0` still warns first (all probed).
enum Termination {
    Version,
    Help,
    /// The unrecognized `-T` value.
    Format(String),
    /// The unrecognized `-K` value.
    Engine(String),
}

/// Applies one `-`-introduced argument; `body` is everything after the `-`.
/// Flag characters are walked getopt-style, so bundles like `-yx` work; a
/// value-taking flag consumes the rest of the argument. Non-fatal upstream
/// diagnostics (the `-q` warning) are appended to `warnings` in argument
/// order; `run` emits them after the `-v` banner, like C.
fn apply_flags(
    body: &str,
    args: &[String],
    i: &mut usize,
    opts: &mut Options,
    argv0: &str,
    warnings: &mut Vec<String>,
) -> Result<Option<Termination>, String> {
    if body.is_empty() {
        // Bare `-`: upstream reads `argv[i][1] == '\0'` and feeds it to `%c`
        // in the unrecognized-option message; we render no option character.
        return Err(unrecognized_option_error(argv0, None));
    }

    // C's flag loop is one flag CHARACTER per token (`switch (c =
    // argv[i][1])` over `rest = &argv[i][2]`, input.c:279-280): every case
    // either reads `rest` as its value or drops it, and none ever continues
    // to a second flag in the same token — so the port parses exactly one
    // character here and every arm below owns the whole argument.
    let c = body.chars().next().expect("non-empty body checked above");
    let rest = &body[c.len_utf8()..];
    match c {
            'G' | 'N' | 'E' | 'A' => {
                // Upstream requires the declaration to be attached
                // (`if (*rest) global_def(rest, ...)`, input.c:281-314), so a
                // separated value is not taken here.
                if rest.is_empty() {
                    return Err(missing_argument_error(argv0, c));
                }
                let (name, val) = split_def(rest);
                if c == 'G' {
                    opts.graph_attrs.push((name, val));
                } else if c == 'N' {
                    opts.node_attrs.push((name, val));
                } else if c == 'E' {
                    opts.edge_attrs.push((name, val));
                } else {
                    // `-A` is upstream shorthand for the same declaration on
                    // graph, node and edge (input.c:305-314).
                    opts.graph_attrs.push((name.clone(), val.clone()));
                    opts.node_attrs.push((name.clone(), val.clone()));
                    opts.edge_attrs.push((name, val));
                }
                return Ok(None);
            }
            'T' => {
                let val =
                    take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'T'))?;
                // input.c:321-341: `gvjobs_output_langname` fails for an
                // unknown device, the message goes out with no `Error: `
                // prefix, and `GvExitOnUsage` exits 1 — right here, before any
                // later argument (`-V`, `-?`, `-q0`) is looked at.
                if !is_known_device(&val) {
                    return Ok(Some(Termination::Format(val)));
                }
                opts.format = val;
                return Ok(None);
            }
            'K' => {
                let val =
                    take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'K'))?;
                // input.c:343-361, symmetric with the `-T` case: the engine is
                // resolved (`gvlayout_select`) right here, so an unknown value
                // reports at its own position — before any later `-V`/`-?`/`-q0`
                // is looked at — and `GvExitOnUsage` exits 1.
                if Engine::parse(&val).is_none() {
                    return Ok(Some(Termination::Engine(val)));
                }
                opts.engine = Some(val);
                return Ok(None);
            }
            'o' => {
                let val =
                    take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'o'))?;
                opts.outfile = Some(val);
                return Ok(None);
            }
            'l' => {
                // Consumed for argument-position fidelity; external libraries
                // (`use_library`) land with the plugin tasks.
                take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'l'))?;
                return Ok(None);
            }
            'n' => {
                // lib/common/args.c:49-59: `-n` alone is level 1 and
                // `-n<val>` is read with `atoi` (prefix, whitespace, sign and
                // int truncation included); anything <= 0 is rejected.
                let level = if rest.is_empty() {
                    1
                } else {
                    let v = atoi(rest);
                    if v <= 0 {
                        return Err(usage_error(
                            argv0,
                            &format!("Error: Invalid parameter \"{rest}\" for -n flag\n"),
                        ));
                    }
                    v
                };
                // The brief fixes `no_layout` to `u8` (upstream keeps an
                // `int`); larger levels saturate.
                opts.no_layout = u8::try_from(level).unwrap_or(u8::MAX);
                return Ok(None);
            }
            's' => {
                // input.c:405-410 — an attached value is atof'd (a negative
                // rejects with usage exit 1; an EXACTLY-zero value stores 72);
                // a bare `-s` stores 72.  The value rides the C
                // process-global carrier (`state::set_psinputscale`) that
                // `get_inputscale` reads.
                if rest.is_empty() {
                    crate::layout::neato::state::set_psinputscale(72.0);
                    return Ok(None);
                }
                let v = crate::common::strconv::c_strtod(rest).map(|(v, _)| v).unwrap_or(0.0);
                if v < 0.0 {
                    return Err(usage_error(
                        argv0,
                        &format!("Invalid parameter \"{rest}\" for -s flag\n"),
                    ));
                }
                crate::layout::neato::state::set_psinputscale(if v == 0.0 { 72.0 } else { v });
                return Ok(None);
            }
            'v' => {
                // The config pre-pass (lib/common/args.c:92-95) removes the
                // whole `-v…` argument from argv — setting verbose=1, or, when
                // the character after `v` is a digit, `atoi` of the rest — so
                // nothing bundled after the `v` ever reaches the flag loop:
                // the oracle takes `-verbose`, `-vfoo` and even `-vZ` as
                // verbose with rc 0, while `-v0`/`-v0x` are level 0.
                opts.verbose = verbose_of_v_body(rest);
                return Ok(None);
            }
            'q' => {
                // input.c:384-397: an attached level is read with `atoi`; a
                // value <= 0 draws a plain `fprintf` warning — no `Error: `
                // prefix, no usage, no exit — and parsing continues. The
                // level itself (`agseterr`) lands with the error-reporting
                // task. Like every upstream main-loop case this owns the
                // whole argument, so the tail is not re-parsed as flags.
                if !rest.is_empty() && atoi(rest) <= 0 {
                    warnings.push(format!(
                        "Invalid parameter \"{rest}\" for -q flag - ignored\n"
                    ));
                }
                return Ok(None);
            }
            'L' => {
                // setFDPAttr (lib/common/args.c:150-185) over the text after
                // `-L`: the letter is consumed first (`*arg++`), the value
                // is the rest.  Unknown letters warn and continue; a
                // non-parsable value errors with the usage and exits 1
                // (fdp_extra_args args.c:206-210 → dotneato_usage →
                // graphviz_exit(1) under GvExitOnUsage).
                //
                // The bad-value `%s` starts one char before the VALUE
                // pointer (`arg - 1`): the letter for `-Lmfoo` → "mfoo", the
                // `*` for `-LT*abc` → "*abc" (args.c:179 passes arg+1, whose
                // one-char-back is the `*`).
                let bad = |flag_body: &str| {
                    usage_error(
                        argv0,
                        &format!("Error: bad value in flag -L{flag_body} - ignored\n"),
                    )
                };
                let letter = match rest.chars().next() {
                    Some(c) => c,
                    None => {
                        // `-L` alone: the switch reads the NUL, takes the
                        // default arm, and `arg - 1` is the empty tail
                        warnings.push("Warning: unknown flag -L - ignored\n".to_string());
                        return Ok(None);
                    }
                };
                let value = &rest[letter.len_utf8()..];
                let fdp = &mut opts.fdp;
                match letter {
                    'g' => fdp.use_grid = false,
                    'O' => fdp.use_new = false,
                    'm' => {
                        set_fdp_double(&mut fdp.mlimit, value)
                            .map_err(|_| bad(&format!("{letter}{value}")))?;
                    }
                    'n' => {
                        set_fdp_int(&mut fdp.num_iters, value)
                            .map_err(|_| bad(&format!("{letter}{value}")))?;
                    }
                    'U' => {
                        set_fdp_int(&mut fdp.unscaled, value)
                            .map_err(|_| bad(&format!("{letter}{value}")))?;
                    }
                    'C' => {
                        set_fdp_double(&mut fdp.c, value)
                            .map_err(|_| bad(&format!("{letter}{value}")))?;
                    }
                    'T' => {
                        if let Some(star) = value.strip_prefix('*') {
                            set_fdp_double(&mut fdp.tfact, star).map_err(|_| bad(value))?;
                        } else {
                            set_fdp_double(&mut fdp.t0, value)
                                .map_err(|_| bad(&format!("{letter}{value}")))?;
                        }
                    }
                    _ => {
                        // args.c:183-184 — `agwarningf("unknown flag -L%s -
                        // ignored\n", arg - 1)`: the whole body after `-L`
                        warnings.push(format!("Warning: unknown flag -L{rest} - ignored\n"));
                    }
                }
                return Ok(None);
            }
            // Every one of these cases owns the WHOLE argument in C — the
            // flag loop is one flag character per token (`rest =
            // &argv[i][2]`, input.c:279), and none of them reads `rest`, so
            // a bundled tail (`-y=1`, `-Ofoo`, `-c2`, `-P2`, `-yy`) is
            // silently dropped, never re-parsed as flags (probed rc 0 on
            // every one).
            'x' => {
                // upstream `Reduce = true` (input.c:412-414 in the main
                // loop, and the neato pre-pass args.c:46-48 — the same
                // effect in both; W5's scan_graph_mode consumes it)
                opts.reduce = true;
                // C's Reduce is a process global (input.c:412-414) — the
                // neato engine's scan_graph_mode reads the carrier
                crate::layout::neato::state::set_reduce(true);
                return Ok(None);
            }
            'y' => {
                // upstream `Y_invert = true` (input.c:415-416)
                opts.y_invert = true;
                return Ok(None);
            }
            'O' => {
                // `-O` (args.c:97-99): `gvc->common.auto_outfile_names = true`
                opts.auto_outfile = true;
                return Ok(None);
            }
            'P' => {
                // `-P` (input.c:362-364): `P_graph = gvplugin_graph(gvc)`
                opts.plugin_graph = true;
                return Ok(None);
            }
            'c' => {
                // `-c` (args.c:100-102) sets `gvc->common.config`, but the
                // effect is not a flag loop side effect: `run` exits through
                // [`config_pre_pass`] before this loop is even reached, so the
                // arm only keeps `-c` from reading as an unknown option here.
                return Ok(None);
            }
            _ => Err(unrecognized_option_error(argv0, Some(c))),
        }
}

/// `config_extra_args`' `-v` case (`lib/common/args.c:92-95`):
/// ```c
/// case 'v':
///     gvc->common.verbose = 1;
///     if (gv_isdigit(arg[2]))
///         gvc->common.verbose = atoi(&arg[2]);
///     break;
/// ```
/// applied to `rest`, everything after the flag character: a bare `-v` (or
/// `-v<non-digit>…`) is verbose level 1, while an attached digit run replaces
/// the level with `atoi` — so `-v0` and `-v0x` are level 0 (no banner,
/// probed) and `-v2x` is level 2.
fn verbose_of_v_body(rest: &str) -> bool {
    if rest.starts_with(|c: char| c.is_ascii_digit()) {
        atoi(rest) != 0
    } else {
        true
    }
}

/// Upstream's config pre-pass (`lib/common/args.c:81-119`) strips `-v…`
/// arguments from argv *before* the main flag loop — each one updating
/// `gvc->common.verbose` per [`verbose_of_v_body`] — so `-v` takes effect even
/// when the loop stops early (`dot -V -v` prints the banner twice, `dot -v
/// -Z` still prints the `-v` banner before failing), and `-v0` prints none.
/// The last `-v` argument wins, like the sequential assignment in C.
fn verbose_pre_pass(args: &[String]) -> bool {
    args.iter()
        .take_while(|a| a.as_str() != "--")
        .filter(|a| a.strip_prefix('-').is_some_and(|b| b.starts_with('v')))
        .fold(false, |_, a| verbose_of_v_body(&a[2..]))
}

/// `config_extra_args`' `-c` case (`lib/common/args.c:100-102`):
/// ```c
/// case 'c':
///     gvc->common.config = true;
///     break;
/// ```
/// C reads only `arg[1]`, so every `-c…` spelling sets the flag, wherever it
/// sits in argv.  `dotneato_args_initialize` then runs
/// `gvconfig(gvc, true); graphviz_exit(0);` *before* its own flag loop
/// (input.c:246-250) — so nothing else is looked at, not an unknown flag, not
/// a bad `-T`/`-K`, not even `-V`, and no input is opened (probed:
/// `dot -c -Tbogus`, `dot -c -Z` and `dot -c missing.gv` are all rc 0 with
/// empty stdout/stderr).  The pinned build is static (DEMAND_LOADING=0), so
/// `gvconfig` writes nothing either: the only bytes `-c` can emit are the
/// 46-byte `-v` banner, printed just above this check (input.c:239-243).
fn config_pre_pass(args: &[String]) -> bool {
    args.iter()
        .skip(1) // C starts at argv[1]; argv[0] is the program name
        .take_while(|a| a.as_str() != "--")
        .any(|a| a.as_bytes().starts_with(b"-c"))
}

/// Walks argv (without `argv[0]`) exactly once, in order, like upstream's
/// single scan in `dotneato_args_initialize`. Warnings raised along the way
/// (`-q`) are appended to `warnings` in argument order — including on the
/// error path, since C prints them before the failure that ends the loop.
fn scan_args(
    argv: &[String],
    warnings: &mut Vec<String>,
) -> Result<(Options, Option<Termination>), String> {
    let mut opts = Options::default();
    let argv0 = argv.first().map(String::as_str).unwrap_or(CMD_NAME);
    let args: &[String] = if argv.is_empty() { &[] } else { &argv[1..] };

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();

        // The brief extends upstream with `--`: everything after it is an
        // input file, never a flag.
        if arg == "--" {
            opts.files.extend(args[i + 1..].iter().cloned());
            break;
        }

        // Checked before the flag switch on every argument (input.c:264-274),
        // so `-Vfoo` and `--version` both mean version, and a flag error on
        // an earlier argument wins over a later `-V`.
        if arg.starts_with("-V") || arg == "--version" {
            return Ok((opts, Some(Termination::Version)));
        }
        if arg.starts_with("-?") || arg == "--help" {
            return Ok((opts, Some(Termination::Help)));
        }

        if arg.starts_with("--filepath=") {
            // Upstream sets `Gvfilepath` (input.c:275-277); the file search
            // path lands with the tasks that read input.
            i += 1;
            continue;
        }

        if let Some(body) = arg.strip_prefix('-') {
            if let Some(termination) = apply_flags(body, args, &mut i, &mut opts, argv0, warnings)?
            {
                return Ok((opts, Some(termination)));
            }
        } else {
            opts.files.push(arg.to_string());
        }
        i += 1;
    }
    Ok((opts, None))
}

/// Parses `dot` arguments, including `argv[0]` (mirroring upstream's argv
/// conventions: it is interpolated verbatim into the `Usage:` line).
///
/// `-V…`/`--version` and `-?…`/`--help` are accepted: the brief's `Options`
/// has no field for them, so `parse_args` folds them into a plain `Ok` and
/// `run` performs their side effects (version banner, usage on stdout).
pub fn parse_args(argv: &[String]) -> Result<Options, String> {
    scan_args(argv, &mut Vec::new()).map(|(opts, _)| opts)
}

/// `agerr`'s levels (cgraph.h:948 `enum { AGWARN, AGERR, AGMAX, AGPREV }`).
/// `agerrors()` returns the *maximum* level seen (`agmaxerr`), so any error
/// makes it 1 while warnings leave it alone.
const AGERR: i32 = 1;

/// The output devices the reference build installs — the list C prints for an
/// unrecognized `-T` value, `gvplugin_list(gvc, API_device, val)`
/// (input.c:328-331; each name is prefixed with a space). M0 has no plugin
/// configuration, so the reference build's list is pinned verbatim (probed
/// byte-exactly, leading space included). Public so the tests can pin
/// `gvc::Format::parse` against it.
pub const REFERENCE_DEVICES: &str = concat!(
    " canon cmap cmapx cmapx_np dot dot_json eps fig gv imap imap_np ismap",
    " json json0 pic plain plain-ext pov ps ps2 svg svg_inline svgz tk",
    " vt vt-24bit vt-4up vt-6up vt-8up vt-8up2 xdot xdot1.2 xdot1.4 xdot_json",
);

/// Writes a diagnostic to stderr with P13's inverse projection: the text
/// holds the Latin-1 projection of the raw input bytes (one `char` per byte),
/// and C prints those bytes verbatim, so each char goes back out as a single
/// byte — a plain `eprint!` would re-encode them as UTF-8 and corrupt every
/// non-ASCII node name, `pos` value or quoted lexeme the message quotes.
/// Chars above U+00FF cannot come from an input (`read_input`); like the
/// writer's projection, hitting one is a bug.
fn eprint_raw(text: &str) {
    use std::io::Write as _;
    if text.is_ascii() {
        eprint!("{text}");
        return;
    }
    let mut buf = Vec::with_capacity(text.len());
    for c in text.chars() {
        debug_assert!(
            c as u32 <= 0xFF,
            "model holds a char above U+00FF: non-Latin-1 projection"
        );
        buf.push(c as u8);
    }
    let _ = std::io::stderr().write_all(&buf);
}

/// `gvjobs_output_langname` (gvjobs.c:63-84): whether `format` names an
/// installed device plugin.  The reference build's device table is modelled in
/// [`gvc::DEVICE_PLUGINS`], so this is the same lookup `gvplugin_load` runs —
/// including its verdict: the six vt names are listed by `gvplugin_list` but
/// their `cairo` dependency names no renderer, so they never load.
fn is_known_device(format: &str) -> bool {
    gvc::device_plugin_loadable(format)
}

/// One input to read: a named file, or the stdin stream (`input_filenames[0]
/// == NULL` → `fp = stdin`, input.c:522-527).
enum Input {
    File(String),
    Stdin,
}

/// C's `strerror(errno)`: the text of an OS error without the
/// ` (os error N)` suffix Rust's `io::Error` Display appends.
fn strerror(e: &std::io::Error) -> String {
    let text = e.to_string();
    match e.raw_os_error() {
        Some(code) => match text.rfind(&format!(" (os error {code})")) {
            Some(at) => text[..at].to_string(),
            None => text,
        },
        None => text,
    }
}

/// Reads one input as raw bytes, with C's `fgets`-shaped failure semantics.
/// An unopenable file is a reported error (input.c:529); a read failure after
/// a successful open is indistinguishable from end of input through the
/// `Agiodisc_t` channel (io.c:24 returns 0 both ways), which is why the
/// reference binary reads a directory as an empty stream (probed: `dot
/// -Tcanon /tmp` exits 0 silently).
fn read_input(input: &Input) -> Result<Vec<u8>, String> {
    match input {
        Input::Stdin => {
            let mut bytes = Vec::new();
            let _ = std::io::stdin().read_to_end(&mut bytes);
            Ok(bytes)
        }
        Input::File(name) => {
            let mut file = std::fs::File::open(name).map_err(|e| strerror(&e))?;
            let mut bytes = Vec::new();
            let _ = file.read_to_end(&mut bytes);
            Ok(bytes)
        }
    }
}

/// `global_def`'s effect on a graph read afterwards: the command-line
/// declaration lives in the proto-graph dict (`agattr_text(NULL, kind, …)`,
/// input.c:190) with `fixed` set, and `agcopydict` transfers it into every
/// graph that opens — *before* any statement is parsed, so every object's
/// value slot is seeded with the command-line value. The M0 plan pins the
/// injection to run after the parse, which is the same state except where the
/// port's own creation-time seeding saw the file's default instead of C's;
/// re-seeding those slots (objects still holding the pre-injection default)
/// closes that gap. What stays invisible, matching C:
///
/// * the *default* takes the command-line value, and `grammar.c:1780`
///   (`if (!aptr->u.asym->fixed || S->g != G)`) means a root-level
///   `graph[kk=9]` cannot overwrite it;
/// * an object the file *explicitly* set keeps that value (`a [color=blue]`
///   stays blue with `-Ncolor=red`);
/// * `print` stays as the file left it, so an empty command-line value prints
///   only when the file's own statement made the attribute printable
///   (`-Gkk=` + `graph[kk=9]` → `kk=""`, probed).
///
/// Still off in this approximation (M0 gap, resolved when Task 12 owns the
/// proto-graph): a value the file *explicitly* assigns to an object is
/// indistinguishable from the creation-time seed when the texts are equal, so
/// `-Nlabel=foo` with a literal `a[label="\N"]` re-seeds `a` where C keeps
/// the file's value. The M0 plan pins injection to run after the parse
/// (plan Task 11: 「属性在解析后注入」); C's timing is the proto-graph dict.
fn apply_global_defs(g: &mut Graph, opts: &Options) {
    for (name, val) in &opts.graph_attrs {
        // the proto-graph declaration: a derived graph's `agget` sees this
        // and not the file's `graph [name=value]` (see
        // `Graph::proto_graph_attr`)
        g.cmd_graph_attrs.push((name.clone(), val.clone()));
        let old = g.attrs.graph.get(name).map(str::to_string);
        g.attrs.graph.set(name, val);
        // the graph's own slot is initialized from the dict when it opens
        if g.attrs.own.get(name).is_none() {
            g.attrs.own.set(name, val);
        }
        // the same chain applies to subgraphs: an unset `own` slot reads the
        // root's default, so `-Glabel=x` labels every cluster too
        for path in g.all_graph_paths() {
            let sub = g.subgraph_mut(&path);
            let cur = sub.attrs.own.get(name).map(str::to_string);
            if cur.is_none() || cur == old {
                sub.attrs.own.set(name, val);
            }
        }
    }
    // C's dicts chain to the default dict, so an object that never assigned
    // `name` reads the new default the moment `-N`/`-E` sets it.  The port's
    // `Attrs::get` reads the object's own list only, so the value has to be
    // written through: to every object still holding the *old* default, and to
    // every object that has none at all (`-Npenwidth=3`, `-Elabel=x` — the
    // attributes the renderers read straight off the object).
    for (name, val) in &opts.node_attrs {
        let old = g.attrs.node.get(name).map(str::to_string);
        g.attrs.node.set(name, val);
        let ids: Vec<NodeId> = g.iter_nodes().map(|(id, _)| id).collect();
        for id in ids {
            let cur = g.node(id).attrs.get(name).map(str::to_string);
            if cur.is_none() || cur == old {
                g.node_mut(id).attrs.set(name, val);
            }
        }
    }
    for (name, val) in &opts.edge_attrs {
        let old = g.attrs.edge.get(name).map(str::to_string);
        g.attrs.edge.set(name, val);
        for i in 0..g.edges.len() {
            let cur = g.edges[i].attrs.get(name).map(str::to_string);
            if cur.is_none() || cur == old {
                g.edges[i].attrs.set(name, val);
            }
        }
    }
}

/// The `-o` state across a run's graphs. C finalizes a job per graph, and
/// `gvdevice_close` (gvdevice.c:318-330) closes the output file *and* clears
/// `job->output_filename` once `output_file != stdout`, so the next graph's
/// `gvdevice_initialize` (gvdevice.c:129-142) finds no filename and falls back
/// to stdout: only the first graph that renders reaches `-o`, everything after
/// goes to stdout (probed with 2 and 3 inputs, `-o` on either side of the file
/// list). A graph that never renders (parse failure) runs no job, so the next
/// good graph is the one the file takes (probed); an unopenable file is
/// reported per graph, because the failed open clears nothing.
struct OutTarget {
    /// `-o`'s file while its (single) write is in flight.
    file: Option<std::fs::File>,
    /// True once the file was written and closed: later graphs hit stdout.
    diverted: bool,
}

impl OutTarget {
    fn new() -> OutTarget {
        OutTarget {
            file: None,
            diverted: false,
        }
    }
}


/// `auto_output_filename` (gvdevice.c:85-113): the `-O` name.
///
/// `input` is C's `job->input_filename` (`NULL` for stdin, which falls back
/// to `noname.gv`); `graph_index` is the 0-based index of the graph inside
/// that input — C appends `.<index+1>` for every graph after the first.  The
/// format is C's `output_langname`, split on `:` **from the end**, each
/// component emitted followed by a dot, so `svg` gives `t.gv.svg` and
/// `svg:cairo` would give `t.gv.cairo.svg`.
fn auto_output_filename(input: Option<&str>, graph_index: usize, format: &str) -> String {
    let mut name = String::from(input.unwrap_or("noname.gv"));
    if graph_index > 0 {
        name.push('.');
        name.push_str(&(graph_index + 1).to_string());
    }
    name.push('.');
    let src = format.as_bytes();
    let mut src_end = src.len();
    let mut q = src.len();
    loop {
        if q < src.len() && src[q] == b':' {
            name.push_str(&format[q + 1..src_end]);
            name.push('.');
            src_end = q;
        }
        if q == 0 {
            name.push_str(&format[..src_end]);
            break;
        }
        q -= 1;
    }
    name
}

/// `gvRender` with the device's write discipline applied.
///
/// `-Tsvgz` is a *device* (gvrender_core_svg.c:823-840), not a renderer:
/// `gvdevice_initialize` (gvdevice.c:160-186) opens the stream by writing the
/// 10-byte gzip header before the renderer emits anything, and
/// `gvdevice_finalize` (:341-386) appends the CRC-32 and the length once the
/// job is done.  C finalizes a job per graph, so each graph is its own gzip
/// member and a multi-graph input is a concatenation — hence the writer lives
/// here, per graph, and not around the whole run.  The trailer is written even
/// when the render reported an error: the finalize hook runs unconditionally
/// once the job began, and the bytes already written are a valid member.
#[cfg(feature = "svgz")]
fn render_job(
    job: &crate::gvc::Job,
    g: &mut Graph,
    sink: &mut dyn Write,
) -> io::Result<()> {
    if job.format == crate::gvc::Format::Svgz {
        let mut gz = crate::render::svgz::GzWriter::new(sink)?;
        let rendered = job.render(g, &mut gz);
        match gz.finish() {
            Ok(()) => rendered,
            Err(e) => Err(e),
        }
    } else {
        job.render(g, sink)
    }
}

#[cfg(not(feature = "svgz"))]
fn render_job(
    job: &crate::gvc::Job,
    g: &mut Graph,
    sink: &mut dyn Write,
) -> io::Result<()> {
    job.render(g, sink)
}

/// Lays out and renders one parsed graph the way C's job does: into `-o`'s
/// file — once, see [`OutTarget`] — or stdout. A file that cannot be opened
/// reports per job (gvdevice.c:135) and leaves the graph unwritten. Returns
/// whether an error was reported (C's `agreseterrors` sees one).
fn layout_and_render(
    g: &mut Graph,
    opts: &Options,
    out: &mut OutTarget,
    input_name: Option<&str>,
    graph_index: usize,
) -> bool {
    let mut reported = false;
    // `gvLayoutJobs` first re-selects the engine from the `layout` graph
    // attribute (gvlayout.c:66-74, `agget(g, "layout")` — set and non-NULL
    // even when empty), which `-Glayout=…` injects like any other default.
    let engine = match g.attr(&[], AttrCat::Graph, "layout") {
        Some(name) => match Engine::parse(name) {
            Some(engine) => engine,
            None => {
                // NO_SUPPORT: `gvLayoutJobs` returns before `graph_init`, so
                // emit aborts with nothing written at all (probed: no stdout,
                // no `-o` file) — unlike a nop failure, which still renders.
                eprintln!(
                    "Error: Layout type: \"{name}\" not recognized. Use one of:{LAYOUT_PLUGIN_LIST}"
                );
                eprintln!("Error: Layout was not done.  Missing layout plugins? ");
                return true;
            }
        },
        // no `-K` (or an accepted one): the engine is the command name, `dot`
        None => Engine::parse(opts.engine.as_deref().unwrap_or("dot")).expect("validated -K"),
    };

    // The dot engine's ranking-phase structure mutation is engine-side since
    // M1's T2 (run by the `DotEngine` plugin's real phase-1 sequencer; T3
    // re-homed the slice into `layout::dot::rank`), so the model `layout`
    // mutates is the model the writer reads — there is no writer-side prefix
    // anymore.  Every engine
    // dispatches through `Engine::plugin()`; the unported seven Err from
    // their plugins.
    // the -L flags wrote `fdp_parms` during C's arg parse (args.c:150-198
    // setFDPAttr/fdp_extra_args — a process global the engine reads); the
    // port threads the parsed copy here, before the engine call
    crate::layout::fdp::set_fdp_parms(opts.fdp.clone());
    let job = gvc::Job {
        engine,
        format: gvc::Format::parse(&opts.format).expect("validated -T"),
        diagnostics: Default::default(),
        y_invert: opts.y_invert,
    };
    match job.layout(g) {
        Ok(()) => {
            // T8's DEV-009 consumption (RULEBOOK §6 evolution 4): the
            // records an engine raised print here, in raise order, with
            // C's prefixes — `agerr` prints immediately and adds nothing
            // (agerror.c:86-125); count-only records carry no text.  The
            // level folds into the exit like `r = agreseterrors()`
            // (cmd/dot/dot.c:74).
            let mut sink = job.diagnostics.borrow_mut();
            use crate::layout::DiagLevel;
            for d in sink.iter() {
                if d.text.is_empty() {
                    continue;
                }
                match d.level {
                    DiagLevel::Err => eprint_raw(&format!("Error: {}", d.text)),
                    DiagLevel::Warn => eprint_raw(&format!("Warning: {}", d.text)),
                    DiagLevel::Raw => eprint_raw(&d.text),
                }
            }
            if sink.reset() == Some(DiagLevel::Err) {
                reported = true;
            }
            drop(sink);
        }
        Err(LayoutFailure::Nop(nop)) => {
            // C's raise order on the failing nop path: per node the
            // `common_init_node` records then that node's `user_pos` error
            // (`pre` — both halves of `neato_init_node_edge`'s node loop,
            // neatoinit.c:128-140), then the edge walk's port warnings
            // (neatoinit.c:142-145), then init_nop's pair — one message
            // across two lines (`agerr(AGPREV, …)` appends without a new
            // `Error: ` prefix)
            use crate::layout::DiagLevel;
            for (level, text) in &nop.pre {
                if text.is_empty() {
                    continue;
                }
                match level {
                    DiagLevel::Err => eprint_raw(&format!("Error: {text}")),
                    DiagLevel::Warn => eprint_raw(&format!("Warning: {text}")),
                    DiagLevel::Raw => eprint_raw(text),
                }
            }
            for text in nop.port_warnings {
                eprint_raw(&format!("Warning: {text}\n"));
            }
            if let Some((node, graph)) = &nop.no_pos {
                eprint_raw(&format!(
                    "Error: node {node} in graph {graph} has no position\n"
                ));
                eprint_raw("as required by the -n flag\n");
            }
            // the `pre` records already printed from the failure payload —
            // drop the channel's copy so the post-render drain stays silent
            job.diagnostics.borrow_mut().reset();
            // `neato_layout` returns normally after the error and
            // `gvLayoutJobs` reports success, so the graph still renders —
            // fall through to the render below with the error recorded.
            reported = true;
        }
        Err(LayoutFailure::Unimplemented(engine)) => {
            // M0 boundary: upstream runs a real layout here (probed:
            // `-Kneato -Tcanon` succeeds on a pos-less graph); the port
            // refuses to fake that output, reports like any layout failure
            // and writes nothing — so the `-o` slot is not consumed.
            eprintln!(
                "Error: layout engine \"{engine}\" is not implemented in this build \
                 (implemented: circo, dot, fdp, neato, nop, nop1, nop2, osage, \
                 patchwork, sfdp, twopi)"
            );
            return true;
        }
        Err(LayoutFailure::UnimplementedFeature { feature, anchor }) => {
            // P24 loud boundary (RULEBOOK §0.5): a known-unported feature was
            // reached inside a ported engine — exit 1, zero stdout bytes, and
            // the message names the feature and its C anchor. Nothing has
            // been written yet, so the `-o` slot is not consumed, exactly
            // like the engine boundary above. T8's diagnostics completion
            // (DEV-005) owns the final stderr-equality pass over this text.
            eprintln!("Error: {feature} is not implemented in this build ({anchor})");
            return true;
        }
        Err(LayoutFailure::Aborted { message, anchor: _ }) => {
            // ABORT-class (DEV-009): C's `agerrorf` + immediate
            // `graphviz_exit(EXIT_FAILURE)` — zero stdout, exit 1. C's stderr
            // carries only the message; `anchor` names the site for the
            // port's own greppability and prints nothing. The literal
            // carries its own trailing newline (agerror.c:86-125 prints the
            // buffer verbatim; mincross.c:1726), so no `\n` is appended.
            eprint!("Error: {message}");
            return true;
        }
    }

    let mut stdout = std::io::stdout().lock();
    // `-O` (gvdevice.c:85-113): every rendered graph gets its own file, named
    // from the input name, the graph index and the format; it overrides `-o`.
    let auto_name = if opts.auto_outfile {
        Some(auto_output_filename(input_name, graph_index, &opts.format))
    } else {
        None
    };
    let mut auto_file: std::fs::File;
    // `to_file` is decided per job, exactly like C's `if (!job->output_file)`
    // branch: after the first write the filename is gone, so this is false.
    let to_file = auto_name.is_none() && opts.outfile.is_some() && !out.diverted;
    let name = auto_name
        .as_deref()
        .or_else(|| opts.outfile.as_deref().filter(|_| to_file));
    let sink: &mut dyn Write = if let Some(name) = name {
        if auto_name.is_some() {
            match std::fs::File::create(name) {
                Ok(f) => auto_file = f,
                Err(e) => {
                    eprintln!(
                        "Error: Could not open \"{name}\" for writing : {}",
                        strerror(&e)
                    );
                    return true;
                }
            }
            &mut auto_file
        } else {
            if out.file.is_none() {
                match std::fs::File::create(name) {
                    Ok(f) => out.file = Some(f),
                    Err(e) => {
                        eprintln!(
                            "Error: Could not open \"{name}\" for writing : {}",
                            strerror(&e)
                        );
                        return true;
                    }
                }
            }
            out.file.as_mut().expect("just opened")
        }
    } else {
        &mut stdout
    };
    let rendered = render_job(&job, g, sink);
    // the render side's own records (the html fatal arm's level rides the
    // same sink through `Job::render`)
    {
        let mut sink = job.diagnostics.borrow_mut();
        use crate::layout::DiagLevel;
        for d in sink.iter() {
            if d.text.is_empty() {
                continue;
            }
            match d.level {
                DiagLevel::Err => eprint_raw(&format!("Error: {}", d.text)),
                DiagLevel::Warn => eprint_raw(&format!("Warning: {}", d.text)),
                DiagLevel::Raw => eprint_raw(&d.text),
            }
        }
        if sink.reset() == Some(DiagLevel::Err) {
            reported = true;
        }
    }
    if let Err(e) = rendered {
        eprintln!("Error: {e}");
        reported = true;
    }
    // gvdevice_close: the file is closed and its name forgotten
    if to_file {
        out.file = None;
        out.diverted = true;
    }
    reported
}

/// Runs the `dot` CLI over `argv` (including `argv[0]`) and returns the exit code.
pub fn run(argv: &[String]) -> i32 {
    // one invocation = one process: the neato family's process RNG streams
    // start at C's process-start state
    crate::common::rng::reset_process_streams();
    // one invocation = one C process: the remove_overlap stub's once flag
    // (overlap.c:591) starts unset
    crate::layout::sfdp::reset_overlap_stub();
    let argv0 = argv.first().map(String::as_str);
    let mut warnings = Vec::new();
    let scanned = scan_args(&argv, &mut warnings);

    // Upstream prints the `-v` banner during argument initialization
    // (input.c:239-243), i.e. before anything the flag loop reports; the
    // loop's own output (`-q` warnings, then the `-V` banner or an error)
    // follows in argument order.
    if verbose_pre_pass(&argv) {
        eprintln!("{}", version_banner());
    }

    // `-c` (args.c:100-102) is answered before the flag loop runs: C calls
    // `gvconfig(gvc, true)` and `graphviz_exit(0)` at input.c:246-250, i.e.
    // before `-T`/`-K`/`-V`/`-?` are examined and before any input is
    // opened.  In this static build `gvconfig` writes nothing, so the run is
    // over here — no warnings, no usage, no output, exit 0.
    if config_pre_pass(&argv) {
        return 0;
    }

    if !warnings.is_empty() {
        let mut err = io::stderr().lock();
        for warning in &warnings {
            let _ = write!(err, "{warning}");
        }
    }

    let (opts, termination) = match scanned {
        Ok(ok) => ok,
        Err(err) => {
            eprint!("{err}");
            return EXIT_USAGE;
        }
    };

    match termination {
        Some(Termination::Version) => {
            eprintln!("{}", version_banner());
            return 0;
        }
        Some(Termination::Help) => {
            // `dotneato_usage(argv0, 0)`: usage goes to stdout, exit 0.
            print!("{}", usage_message(argv0));
            return 0;
        }
        Some(Termination::Format(val)) => {
            // input.c:321-341: an unrecognized `-T` value is reported at its
            // own position in the flag loop — before any input is read (probed:
            // also with a closed stdin) and before any later `-V`/`-?`/`-q0`
            // is looked at — with no `Error: ` prefix, and `GvExitOnUsage`
            // exits 1.
            // gvc.c:90-96 prints `gvplugin_list(gvc, API_device, format)` — the
            // plain list for a name without ':', the matching
            // `typestr:package` entries otherwise
            eprintln!(
                "Format: \"{val}\" not recognized. Use one of:{}",
                gvc::plugin_list(&val)
            );
            return 1;
        }
        Some(Termination::Engine(val)) => {
            // input.c:343-361: the `-K` twin of the `-T` case, at its own
            // position, with no `Error: ` prefix and exit 1. C branches again
            // on the value — `dot` draws a "Perhaps \"dot -c\" …" hint and an
            // empty plugin list a "No layouts found." note — but both arms are
            // unreachable in the reference build (the dot engine is installed
            // and the list is never empty), so the one reachable arm is pinned.
            eprintln!("There is no layout engine support for \"{val}\"");
            eprintln!(" Use one of:{LAYOUT_PLUGIN_LIST}");
            return 1;
        }
        None => {}
    }

    // `gvNextInputGraph`'s inputs: the file list in order, or stdin once when
    // the list is empty (input.c:521-532).
    let inputs: Vec<Input> = if opts.files.is_empty() {
        vec![Input::Stdin]
    } else {
        opts.files.iter().map(|f| Input::File(f.clone())).collect()
    };

    // C's exit accounting (cmd/dot/dot.c:39-59): `graphviz_errors` counts
    // unopenable inputs and is never reset; `agerrors()` is the *maximum*
    // error level since the last `agreseterrors()`, which runs after each
    // rendered graph; `main` exits `MAX(rc, graphviz_errors + agerrors())`.
    let mut graphviz_errors: i32 = 0;
    let mut max_err: i32 = 0;
    let mut rc: i32 = 0;
    let mut out = OutTarget::new();

    // `-P` (input.c:362-364): the plugin graph replaces the inputs entirely
    // (probed: a missing input still exits 0) and renders once, under C's
    // literal `'<internal>'` input name (probed: `-P -O` writes
    // `'<internal>'.canon`).
    if opts.plugin_graph {
        let mut graph = crate::plugins::plugin_graph();
        apply_global_defs(&mut graph, &opts);
        if layout_and_render(&mut graph, &opts, &mut out, Some("'<internal>'"), 0) {
            max_err = max_err.max(AGERR);
        }
        if crate::common::take_max_error() {
            max_err = max_err.max(AGERR);
        }
        rc = rc.max(max_err);
        return rc.max(graphviz_errors);
    }

    for input in &inputs {
        let name = match input {
            Input::File(name) => name.as_str(),
            Input::Stdin => "<stdin>",
        };
        // C's `job->input_filename`: the argv spelling, NULL for stdin (which
        // `auto_output_filename` turns into `noname.gv`).
        let input_name = match input {
            Input::File(name) => Some(name.as_str()),
            Input::Stdin => None,
        };
        // `job->graph_index`: 0-based, reset per input, advanced per graph.
        let mut graph_index: usize = 0;
        let bytes = match read_input(input) {
            Ok(bytes) => bytes,
            Err(err) => {
                let _ = writeln!(io::stderr().lock(), "Error: {CMD_NAME}: can't open {name}: {err}");
                graphviz_errors += 1;
                max_err = max_err.max(AGERR);
                continue;
            }
        };

        // P13: the input is bytes, projected one character per byte (Latin-1);
        // the model and the writer round-trip those characters byte for byte.
        let src: String = bytes.iter().map(|&b| b as char).collect();
        // `gvNextInputGraph` re-enters `agconcat` on the same channel, so an
        // input holding several graphs renders them all: each parse stops at
        // its root `}` and the channel resumes at the next line boundary (see
        // `parser::StreamGraph`). A parse failure closes the channel — C moves
        // on to the *next input*, dropping the rest of this one.
        let mut rest = src.as_str();
        loop {
            let mut graph_warnings = Vec::new();
            let parsed = parse_stream_named_with_warnings(rest, Some(name), &mut graph_warnings);
            // C prints warnings as the scanner raises them, so they all precede
            // the error that stops the graph (there are none after it).
            for w in &graph_warnings {
                eprint_raw(&format!("Warning: {w}"));
            }
            let stream = match parsed {
                Ok(stream) => stream,
                Err(e) => {
                    match e.kind {
                        // aagerror (scan.l): `Error: <file>: <msg>`, where the
                        // file is the name `agconcat` was handed — `<stdin>` or
                        // the command-line spelling.
                        ErrorKind::Syntax => {
                            // two domains: `name` comes from argv (real
                            // UTF-8, which C echoes byte for byte — plain
                            // stderr writing), while `e.msg` quotes input
                            // lexemes (the Latin-1 projection, which must go
                            // back out one byte per char)
                            let _ = write!(io::stderr().lock(), "Error: {name}: ");
                            eprint_raw(&format!("{}\n", e.msg));
                            max_err = max_err.max(AGERR);
                        }
                        // unreachable through this entry point (the empty input is
                        // `Ok(None)` here), and C treats it as no graph at all
                        ErrorKind::NoGraph => {}
                    }
                    break;
                }
            };
            // `graph : /* empty */`: C's `agconcat` returns NULL with no
            // message and the channel ends there (probed: empty stream, exit
            // 0; a trailing `@` behaves the same way).
            let Some(mut graph) = stream.graph else { break };
            rest = &rest[stream.resume..];
            // C's per-graph notice flags (utils.c:1190-1194) reset on the
            // graph object; the port resets them per parsed graph
            crate::common::begin_graph_epoch();

            apply_global_defs(&mut graph, &opts);
            // `gvLayoutJobs` + `gvRenderJobs`, then `agreseterrors()` (dot.c):
            // the per-graph errors fold into `rc` and the level resets, so a
            // later graph's success does not wash out an earlier failure.
            if layout_and_render(&mut graph, &opts, &mut out, input_name, graph_index) {
                max_err = max_err.max(AGERR);
            }
            graph_index += 1;
            // the render-side ERROR-class sites (the color-list check at the
            // html fill) print immediately and count here — C's `agmaxerr`
            // read through `agreseterrors` (cmd/dot/dot.c:74)
            if crate::common::take_max_error() {
                max_err = max_err.max(AGERR);
            }
            rc = rc.max(max_err);
            max_err = 0;
        }
    }

    rc.max(graphviz_errors.saturating_add(max_err))
}
