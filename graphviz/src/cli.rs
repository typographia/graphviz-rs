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
//! - `-G`/`-N`/`-E`/`-A` declarations without `=value` record an empty value;
//!   upstream `global_def` defaults the value to `"true"`;
//! - the brief fixes the `Options` fields, so flags whose upstream effect has
//!   no field yet (`-q`, `-y`, `-x`, `-s`, `-l`, `-P`, `-O`, `-c`, `-L…`,
//!   `--filepath=`) are recognized and consumed — keeping argument positions
//!   faithful — while their effects land with the tasks that own them.

use std::io::Read;

use crate::VERSION;

/// Program name used in messages. Upstream derives it from `argv[0]`'s basename
/// (`dotneato_basename`); the binary installed by this crate is always `dot`.
const CMD_NAME: &str = "dot";

/// Exit code when usage is printed due to a bad flag (upstream `cmd/dot` runs
/// with `GvExitOnUsage` set, so `dotneato_usage(argv0, 1)` exits 1).
const EXIT_USAGE: i32 = 1;

/// Parsed `dot` command line (Task 2 brief; field set is fixed there).
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// Non-option arguments, in order.
    pub files: Vec<String>,
    /// `-v[<level>]` (upstream counts levels; the brief fixes a `bool`).
    pub verbose: bool,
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
            files: Vec::new(),
            verbose: false,
        }
    }
}

/// Version banner printed by `-V` (and by `-v`, upstream input.c:239-243).
/// Upstream appends the build date in parentheses; the port fixes the
/// date-free form (Ruling P7: determinism over the build stamp).
fn version_banner() -> String {
    format!("{CMD_NAME} - graphviz version {VERSION}")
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
    let c = flag.map(|c| c.to_string()).unwrap_or_default();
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
/// (`$GV_C/lib/common/input.c:199-213`). The brief fixes the missing-value
/// case to the empty string (upstream uses `"true"`).
fn split_def(dcl: &str) -> (String, String) {
    match dcl.split_once('=') {
        Some((name, val)) => (name.to_string(), val.to_string()),
        None => (dcl.to_string(), String::new()),
    }
}

/// glibc `atoi`, i.e. `(int)strtol(s, NULL, 10)`: leading whitespace and an
/// optional sign are skipped, base-10 digits are consumed up to the first
/// other character, overflow saturates at `LONG_MAX`/`LONG_MIN`, and the
/// result is truncated to the low 32 bits of `long`. Upstream feeds every
/// `-n`/`-q`/`-v` value through it (args.c:51, input.c:386, args.c:94), so
/// the truncation is observable: the oracle rejects `-n2147483648`
/// (`(int)…` = `INT_MIN`) and `-n4294967296` (`(int)…` = 0) but accepts
/// `-n2147483647`.
fn atoi(s: &str) -> i32 {
    let body = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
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
/// `-V`, and vice versa.
enum Termination {
    Version,
    Help,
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
) -> Result<(), String> {
    if body.is_empty() {
        // Bare `-`: upstream reads `argv[i][1] == '\0'` and feeds it to `%c`
        // in the unrecognized-option message; we render no option character.
        return Err(unrecognized_option_error(argv0, None));
    }

    let bytes = body.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        let c = body[pos..].chars().next().unwrap();
        pos += c.len_utf8();
        let rest = &body[pos..];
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
                return Ok(());
            }
            'T' => {
                let val =
                    take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'T'))?;
                opts.format = val;
                return Ok(());
            }
            'K' => {
                let val =
                    take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'K'))?;
                opts.engine = Some(val);
                return Ok(());
            }
            'o' => {
                let val =
                    take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'o'))?;
                opts.outfile = Some(val);
                return Ok(());
            }
            'l' => {
                // Consumed for argument-position fidelity; external libraries
                // (`use_library`) land with the plugin tasks.
                take_value(rest, args, i).ok_or_else(|| missing_argument_error(argv0, 'l'))?;
                return Ok(());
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
                return Ok(());
            }
            's' => {
                // Attached value only (input.c:398-411); `-s` alone means
                // "scale by 72". The scale itself lands with the layout
                // tasks; upstream's rejection of negative values stays.
                if rest.parse::<f64>().is_ok_and(|v| v < 0.0) {
                    return Err(usage_error(
                        argv0,
                        &format!("Invalid parameter \"{rest}\" for -s flag\n"),
                    ));
                }
                return Ok(());
            }
            'v' => {
                opts.verbose = true;
                // The config pre-pass (lib/common/args.c:92-95) removes the
                // whole `-v…` argument from argv, digits or not, so nothing
                // bundled after the `v` ever reaches the flag loop: the
                // oracle takes `-verbose`, `-vfoo` and even `-vZ` as verbose
                // with rc 0. `Options.verbose` is a `bool`, so an attached
                // level (`-v2`) folds into it.
                return Ok(());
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
                return Ok(());
            }
            'L' => {
                // fdp tuning flags are consumed wholesale by upstream's
                // pre-pass (lib/common/args.c:197-220); the values land with
                // the fdp layout task.
                return Ok(());
            }
            'y' | 'x' | 'O' | 'c' | 'P' => {
                // Recognized upstream, no `Options` field yet: `-y` inverts
                // the output y axis, `-x` reduces the graph, `-O` generates
                // output file names, `-c` reconfigures plugins, `-P` emits
                // the plugin graph. All land with later M0 tasks.
            }
            _ => return Err(unrecognized_option_error(argv0, Some(c))),
        }
    }
    Ok(())
}

/// Upstream's config pre-pass (`lib/common/args.c:81-119`) strips `-v…`
/// arguments from argv *before* the main flag loop, so `-v` takes effect even
/// when the loop stops early (`dot -V -v` prints the banner twice, `dot -v
/// -Z` still prints the `-v` banner before failing). Only the pure `-v` /
/// `-v<digits>` forms are consumed there, which is what the banner depends
/// on; bundled forms keep flowing through the main loop.
fn verbose_pre_pass(args: &[String]) -> bool {
    args.iter()
        .take_while(|a| a.as_str() != "--")
        .any(|a| a.strip_prefix('-').is_some_and(|b| b.starts_with('v')))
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
            apply_flags(body, args, &mut i, &mut opts, argv0, warnings)?;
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

/// Runs the `dot` CLI over `argv` (including `argv[0]`) and returns the exit code.
pub fn run(argv: Vec<String>) -> i32 {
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
    for warning in &warnings {
        eprint!("{warning}");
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
        None => {}
    }

    // No input file: upstream reads stdin (input.c:522-527,
    // `input_filenames[0] == NULL` → `fp = stdin`). Parsing/rendering land
    // with the cgraph and render tasks, and until they are wired in there is
    // nothing to report: the oracle prints nothing and exits 0 for an empty
    // stream (`dot < /dev/null`, a lone `\n`, spaces or a comment), and a
    // real parse error (`Error: <stdin>: syntax error in line 1`, exit 1,
    // via the cgraph error path) belongs to the parser task.
    if opts.files.is_empty() {
        // Drain stdin to EOF so a writer is never left blocked on us.
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
    }
    0
}
