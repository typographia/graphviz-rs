//! The gvc dispatch: layout engines, output devices, and the one layout M0
//! ports — the neato family's *nop* path.
//!
//! Sources and what they pin:
//!
//! * **Engine selection** — `lib/common/input.c` validates `-K` at its own
//!   argument position (`gvlayout_select`, `lib/gvc/gvlayout.c:35-48`), with
//!   `There is no layout engine support for "…"` and the installed plugin
//!   list (probed verbatim: `circo dot fdp neato nop nop1 nop2 osage
//!   patchwork sfdp twopi`). Without `-K` the engine is the command name, so
//!   the `dot` binary defaults to `dot`. At layout time the **`layout` graph
//!   attribute** overrides the selection (`gvLayoutJobs`,
//!   `lib/gvc/gvlayout.c:76-85`, `agget(g, "layout")`), and an unknown value
//!   there fails with `Layout type: "…" not recognized. Use one of: …` plus
//!   emit.c:4211's `Layout was not done.  Missing layout plugins? ` — the
//!   NO_SUPPORT path returns before `graph_init`, so nothing renders at all.
//! * **The `-n` flag does not select an engine.** It sets the global `Nop`
//!   level (`lib/common/args.c:49-59`), which only the neato-family layout
//!   functions read; the dot engine ignores it. Probed: `dot -n -Tcanon` on a
//!   pos-less graph exits 0 (the dot layout runs), `dot -Knop -Tcanon` on the
//!   same graph exits 1. The `nop`/`nop1`/`nop2` *engines* set `Nop` for
//!   their own run and restore it (`gvlayout_neato_layout.c:59-70`), which is
//!   why `-Knop1 -n2` still behaves as nop1.
//! * **The nop layout** — `plugin/neato_layout/gvlayout_neato_layout.c`
//!   maps `nop` and `nop1` to `Nop = 1` and `nop2` to `Nop = 2`, all three
//!   into `neato_layout` (`lib/neatogen/neatoinit.c:1349-1361`): set
//!   `PSinputscale = 72`, then `neato_init_graph` (`dim`/`dimen` → `Ndim`),
//!   `addZ`, and `init_nop`. Every node needs a `pos` (`init_nop`,
//!   neatoinit.c:526-534) except nodes whose *name* starts with `cluster`;
//!   the failure appends `as required by the -n flag` through `agerr(AGPREV)`
//!   and returns normally, so — unlike an engine-selection failure — the
//!   graph **still renders** (probed: canon bytes on stdout with exit 1).
//! * **What the nop layout does to the model**: `addZ` (neatoinit.c:1304-1316)
//!   rewrites every node's declared `z` attribute once `dim` >= 3, and
//!   `init_nop` declares an empty `bb` graph attribute (invisible to the
//!   canonical writer, which skips empty unprinted defaults). Everything else
//!   — cluster bounding boxes, label positions, nop2's edge-spline reuse
//!   (`nop_init_edges`, the P10 edge `pos` consumer) — feeds the *rendering*
//!   geometry and lands with Tasks 14/15.
//!
//! M0 boundary: the remaining engines (`neato`, `fdp`, `sfdp`, `twopi`,
//! `circo`, `osage`, `patchwork`) run real layouts upstream — `-Kneato
//! -Tcanon` on a pos-less graph *succeeds* there — and [`layout`] reports
//! them as [`LayoutFailure::Unimplemented`] instead of faking that output.
//! The same holds for `layout` on `Engine::Dot`: M0's dot-engine canon path
//! never calls it, because the dot layout's only canon-visible effect is the
//! ranking-phase structure the writer models in `cgraph::write`.

use std::io;

use crate::cgraph::model::{AttrCat, Graph};
use crate::cgraph::write::{self, Mode, Prefix};
use crate::render::fmt::fmt_f;

/// The layout engines `gvlayout_select` resolves. `nop` and `nop1` are the
/// same engine (`gvlayout_neato_layout.c` installs `LAYOUT_NOP1` under both
/// spellings); matching is case sensitive (`-KNOP1` is rejected, probed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Dot,
    Neato,
    Fdp,
    Sfdp,
    Twopi,
    Circo,
    Osage,
    Patchwork,
    Nop1,
    Nop2,
}

impl Engine {
    /// The spellings the reference build accepts, probed one by one.
    pub fn parse(name: &str) -> Option<Engine> {
        match name {
            "dot" => Some(Engine::Dot),
            "neato" => Some(Engine::Neato),
            "fdp" => Some(Engine::Fdp),
            "sfdp" => Some(Engine::Sfdp),
            "twopi" => Some(Engine::Twopi),
            "circo" => Some(Engine::Circo),
            "osage" => Some(Engine::Osage),
            "patchwork" => Some(Engine::Patchwork),
            "nop" | "nop1" => Some(Engine::Nop1),
            "nop2" => Some(Engine::Nop2),
            _ => None,
        }
    }

    /// The canonical spelling, as `gvplugin_list` prints it.
    pub fn name(self) -> &'static str {
        match self {
            Engine::Dot => "dot",
            Engine::Neato => "neato",
            Engine::Fdp => "fdp",
            Engine::Sfdp => "sfdp",
            Engine::Twopi => "twopi",
            Engine::Circo => "circo",
            Engine::Osage => "osage",
            Engine::Patchwork => "patchwork",
            Engine::Nop1 => "nop1",
            Engine::Nop2 => "nop2",
        }
    }
}

impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The installed layout list `gvplugin_list(gvc, API_layout, …)` prints, in
/// its exact order, leading space included — the tail of both
/// `There is no layout engine support for "…"` (input.c:346-352) and
/// `Layout type: "…" not recognized` (gvlayout.c:79-82).
pub const LAYOUT_PLUGIN_LIST: &str =
    " circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi";

/// The output devices M0 distinguishes. `canon`, `dot` and `gv` render through
/// the canonical writer; `svg` and `plain` dispatch to their renderer modules
/// (stubs until Tasks 14/15); the rest of the reference build's device list is
/// accepted at argument time (the CLI validates against it) and reports the
/// same boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Canon,
    Dot,
    Gv,
    Svg,
    Plain,
    /// A recognized device whose renderer is not ported yet, carrying its
    /// spelling for the boundary diagnostic (`-Tps` names "ps").
    Other(&'static str),
}

impl Format {
    /// The device names, mapped exactly like `gvrender_select` picks a core:
    /// `dot` and `gv` share the dot core (`gvrender_core_dot.c:470-472`),
    /// `canon` marks layout not required, everything else has its own core.
    pub fn parse(name: &str) -> Option<Format> {
        match name {
            "canon" => Some(Format::Canon),
            "dot" => Some(Format::Dot),
            "gv" => Some(Format::Gv),
            "svg" => Some(Format::Svg),
            "plain" => Some(Format::Plain),
            // the rest of the reference build's device list (probed via
            // `Format: "x" not recognized`), rendered by no M0 core yet
            "cmap" => Some(Format::Other("cmap")),
            "cmapx" => Some(Format::Other("cmapx")),
            "cmapx_np" => Some(Format::Other("cmapx_np")),
            "dot_json" => Some(Format::Other("dot_json")),
            "eps" => Some(Format::Other("eps")),
            "fig" => Some(Format::Other("fig")),
            "imap" => Some(Format::Other("imap")),
            "imap_np" => Some(Format::Other("imap_np")),
            "ismap" => Some(Format::Other("ismap")),
            "json" => Some(Format::Other("json")),
            "json0" => Some(Format::Other("json0")),
            "pic" => Some(Format::Other("pic")),
            "plain-ext" => Some(Format::Other("plain-ext")),
            "pov" => Some(Format::Other("pov")),
            "ps" => Some(Format::Other("ps")),
            "ps2" => Some(Format::Other("ps2")),
            "svg_inline" => Some(Format::Other("svg_inline")),
            "svgz" => Some(Format::Other("svgz")),
            "tk" => Some(Format::Other("tk")),
            "vt" => Some(Format::Other("vt")),
            "vt-24bit" => Some(Format::Other("vt-24bit")),
            "vt-4up" => Some(Format::Other("vt-4up")),
            "vt-6up" => Some(Format::Other("vt-6up")),
            "vt-8up" => Some(Format::Other("vt-8up")),
            "vt-8up2" => Some(Format::Other("vt-8up2")),
            "xdot" => Some(Format::Other("xdot")),
            "xdot1.2" => Some(Format::Other("xdot1.2")),
            "xdot1.4" => Some(Format::Other("xdot1.4")),
            "xdot_json" => Some(Format::Other("xdot_json")),
            _ => None,
        }
    }

    /// The spelling this format was parsed from (`Engine::name`'s twin).
    pub fn name(&self) -> &'static str {
        match self {
            Format::Canon => "canon",
            Format::Dot => "dot",
            Format::Gv => "gv",
            Format::Svg => "svg",
            Format::Plain => "plain",
            Format::Other(name) => name,
        }
    }
}

/// One render job — the `-K`/`-T` pair as C's `GVJ_t` carries it (minus the
/// device state M0 does not model): which engine lays out and which format
/// renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub engine: Engine,
    pub format: Format,
}

impl Job {
    /// The writer prefix this job implies: only the dot engine's ranking
    /// phase mutates graph structure before a write (see
    /// `cgraph::write`'s module docs and [`Prefix`]).
    pub fn prefix(&self) -> Prefix {
        if self.engine == Engine::Dot {
            Prefix::DotRank
        } else {
            Prefix::None
        }
    }

    /// `gvLayoutJobs`: lays out the graph with this job's engine. The dot
    /// engine skips the layout step — M0 ships no dot layout, and its
    /// canon-visible effect is this job's [`Prefix::DotRank`] (see the module
    /// docs) — every other engine runs (or, unported, reports
    /// [`LayoutFailure::Unimplemented`]).
    pub fn layout(&self, g: &mut Graph) -> Result<(), LayoutFailure> {
        if self.engine == Engine::Dot {
            // `dot_init_node_edge` still runs C's per-edge port
            // initialization (`common_init_edge` → `chkPort`), whose
            // `unrecognized()` warnings reach stderr before anything this
            // build writes (probed: `-Tcanon` under the dot engine).
            crate::rich::shape::warn_unrecognized_ports(g);
            return Ok(());
        }
        layout(g, self.engine)
    }

    /// `gvRenderJobs`: renders the (already laid-out) graph into `w`. The
    /// canonical-writer formats dispatch on [`Prefix`]; every other device
    /// reports the M0 boundary through its (stub) renderer until Tasks 14/15
    /// fill it in.
    ///
    /// Note for the CLI: for a stub format the caller still opens the `-o`
    /// file and consumes the first-graph output slot (gvdevice.c:318-330
    /// semantics are kept), but nothing is written — so the file exists
    /// **empty** where C's render would have filled it. Documented deviation.
    pub fn render(&self, g: &Graph, w: &mut dyn io::Write) -> io::Result<()> {
        let mode = match self.format {
            Format::Canon => Mode::Canon,
            Format::Dot | Format::Gv => Mode::Dot,
            Format::Svg => return crate::render::svg::render_svg(g, w),
            Format::Plain => return crate::render::plain::render_plain(g, w),
            Format::Other(_) => {
                return Err(io::Error::other(format!(
                    "output format \"{}\" is not implemented in this build (M0 renders canon, dot and gv)",
                    self.format.name()
                )));
            }
        };
        write::agwrite_prefix(g, w, mode, self.prefix())
    }
}

/// Why [`layout`] failed. Every variant carries the pieces of C's message so
/// the CLI can reproduce the exact wording, order and exit codes.
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutFailure {
    /// The nop path's failure (`neato_layout` → `init_nop`). `bad_pos` holds
    /// one `(node, pos)` pair per unparseable non-empty `pos` value, in node
    /// creation order (`user_pos`, neatoinit.c:135-137) — these print even
    /// when every node is otherwise exempt from the position check (probed: a
    /// `cluster`-prefixed node with a malformed `pos` errors here, still
    /// renders, and the run exits 1 through `agerrors`). At most one `no_pos`
    /// follows: the first node without a position, with the graph name for
    /// `node %s in graph %s has no position` + `as required by the -n flag`
    /// (neatoinit.c:529, 1357). `port_warnings` holds the edge
    /// initialization's `chkPort` diagnostics (neatoinit.c:142-145, texts
    /// without the `Warning: ` prefix) — C prints them *between* the two:
    /// `user_pos` runs first, the edge walk second, `init_nop`'s scan last.
    Nop {
        bad_pos: Vec<(String, String)>,
        port_warnings: Vec<String>,
        no_pos: Option<(String, String)>,
    },
    /// A real layout engine: unported in M0 (documented boundary; upstream
    /// runs a real layout here — probed `-Kneato -Tcanon` succeeds).
    Unimplemented(Engine),
}

/// Lays out `g` in place, engine by engine. The nop engines parse every
/// node's `pos` into [`crate::cgraph::model::Layout::pos`] (the `ND_pos`
/// equivalent the renderers read) and enforce `init_nop`'s position
/// requirement; the remaining engines are the M0 boundary.
pub fn layout(g: &mut Graph, engine: Engine) -> Result<(), LayoutFailure> {
    // the nop level rides on the layout for the renderers that read it
    // (`nop`/`nop1` → 1, `nop2` → 2; gvlayout_neato_layout.c:59-70)
    g.layout.nop_level = match engine {
        Engine::Nop1 => 1,
        Engine::Nop2 => 2,
        _ => 0,
    };
    match engine {
        Engine::Nop1 | Engine::Nop2 => nop(g),
        other => Err(LayoutFailure::Unimplemented(other)),
    }
}

/// `neato_layout`'s `Nop` branch (neatoinit.c:1349-1361), reduced to its
/// model-visible effects: `neato_init_graph`'s `Ndim`, `user_pos`'s per-node
/// `pos` parse into the coordinate cache, `addZ`, and `init_nop`'s position
/// check. Both nop levels share it — `Nop = 1` vs `Nop = 2` only changes the
/// rendering geometry (adjust, edge-spline reuse), which lands with Tasks
/// 14/15.
fn nop(g: &mut Graph) -> Result<(), LayoutFailure> {
    let ndim = neato_init_graph_ndim(g);
    g.layout.ndim = ndim;

    // `neato_init_node_edge` → `user_pos` per node, creation order
    // (neatoinit.c:76-140). A missing `pos` attribute (`posptr == NULL`) or
    // an empty value returns quietly; an unparseable non-empty value errors
    // per node and leaves the node without a position.
    let node_len = g.iter_nodes().count();
    let mut pos: Vec<Option<[f64; 2]>> = vec![None; node_len];
    // `ND_pos(n)[2]` scaled back to points, for addZ (see `z_points`)
    let mut z_points: Vec<f64> = vec![0.0; node_len];
    let mut bad_pos: Vec<(String, String)> = Vec::new();

    let mut index = 0;
    while index < node_len {
        let node = g.node(index);
        let raw = node.attrs.get("pos").unwrap_or_default();
        if raw.is_empty() {
            index += 1;
            continue;
        }
        // `if (Ndim >= 3 && sscanf(p, "%lf,%lf,%lf%c", …) >= 3)`, else the
        // two-double form; the literal `,` of a scanf format matches exactly
        // that byte, so whitespace may surround the numbers but not the comma
        // (probed: `" 1, 2"` parses, `" 3 , 4 "` does not).
        let parsed = if ndim >= 3 {
            sscanf_doubles(raw, 3)
        } else {
            None
        };
        match parsed.or_else(|| sscanf_doubles(raw, 2)) {
            Some(values) => {
                pos[index] = Some([values[0], values[1]]);
                // `PSinputscale = 72` divides every component into inches;
                // addZ multiplies the third back for the `z` rewrite, which
                // round-trips to the attribute's own number.
                if values.len() > 2 {
                    z_points[index] = values[2];
                } else if ndim > 2 {
                    // `if (N_z && … sscanf(p, "%lf", &z) == 1) pvec[2] = z /
                    // PSinputscale; else jitter3d(np, nG);` — with the default
                    // `Jitter = 0` the jitter is a no-op (probed: junk `z`
                    // yields `z=0.000000`), so the attribute value wins.
                    if let Some(z) = g
                        .attr_def(&[], AttrCat::Node, "z")
                        .and_then(|_| g.node(index).attrs.get("z"))
                        .and_then(c_strtod)
                        .map(|(v, _)| v)
                    {
                        z_points[index] = z;
                    }
                }
            }
            None => bad_pos.push((node.name.clone(), raw.to_string())),
        }
        index += 1;
    }
    g.layout.pos = pos.clone();

    add_z(g, ndim, &z_points);

    // `neato_init_node_edge`'s second loop (neatoinit.c:142-145):
    // `neato_init_edge` → `common_init_edge` → `chkPort`/`portfn`, whose
    // `unrecognized()` warnings reach stderr here — after every node's
    // `user_pos` diagnostic and before `init_nop`'s position check (probed).
    // Collected rather than printed so a *failing* layout can report them in
    // C's order (user_pos errors first, port warnings second, the no-position
    // error last); a successful layout prints them right here, which is the
    // same position on stderr because nothing else prints before the render.
    let port_warnings = crate::rich::shape::collect_unrecognized_ports(g);

    // `init_nop`'s scan (neatoinit.c:526-534): the first node without a
    // position — unless its *name* starts with `cluster` (case sensitive,
    // `startswith`) — fails the layout.
    let graph = g.name.clone();
    let mut no_pos = None;
    for (id, node) in g.iter_nodes() {
        if pos[id].is_none() && !node.name.as_bytes().starts_with(b"cluster") {
            no_pos = Some((node.name.clone(), graph));
            break;
        }
    }
    if no_pos.is_some() || !bad_pos.is_empty() {
        // `init_nop` returned before `neato_set_aspect` copied `ND_pos` into
        // `ND_coord`, so every node renders at the origin — including the
        // ones whose `pos` parsed. The cache stands for `ND_coord` downstream
        // (rich + plain both read it), so drop the parsed values here.
        g.layout.pos = vec![None; node_len];
        return Err(LayoutFailure::Nop {
            bad_pos,
            port_warnings,
            no_pos,
        });
    }
    for text in &port_warnings {
        crate::rich::warn_stderr(text);
    }
    Ok(())
}

/// `neato_init_graph` (neatoinit.c:1174-1184): `Ndim` is the `dim` graph
/// attribute, defaulting to the `dimen` attribute's value, defaulting to 2 —
/// each read through `late_int` (utils.c: strtol, invalid or `> INT_MAX` →
/// default, `< 2` → 2) — then clamped to `MAXDIM` (const.h:160, 10).
fn neato_init_graph_ndim(g: &Graph) -> usize {
    let late_int = |name: &str, default: i64| -> i64 {
        let raw = match g.attr(&[], AttrCat::Graph, name) {
            Some(raw) if !raw.is_empty() => raw,
            _ => return default,
        };
        match c_strtol(raw) {
            // strtol's LONG_MAX saturation is already `> INT_MAX`
            Some(value) if value <= i32::MAX as i64 => value.max(2),
            _ => default,
        }
    };
    let outdim = late_int("dimen", 2);
    let ndim = late_int("dim", outdim);
    const MAXDIM: i64 = 10;
    ndim.clamp(0, MAXDIM) as usize
}

/// `addZ` (neatoinit.c:1304-1316): with `Ndim >= 3` and a *declared* `z`
/// attribute, every node's `z` becomes `POINTS_PER_INCH * ND_pos(n)[2]`,
/// printed with `%lf` — including nodes the layout left unpositioned (their
/// `z` reads `0.000000`, probed). With the default `dim` nothing happens.
fn add_z(g: &mut Graph, ndim: usize, z_points: &[f64]) {
    if ndim < 3 || g.attr_def(&[], AttrCat::Node, "z").is_none() {
        return;
    }
    let ids: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
    for id in ids {
        // `%lf` is `%f` at its default precision of 6; the 72 * (v / 72)
        // round-trip mirrors C's arithmetic bit for bit
        let z = 72.0 * (z_points[id] / 72.0);
        g.node_mut(id).attrs.set("z", &fmt_f(z, 6));
    }
}

// ---------------------------------------------------------------- sscanf

/// C `sscanf`'s `%lf`-`,`-`%lf…` grammar over `s`: each `%lf` skips C
/// whitespace and takes a `strtod` prefix; each literal `,` in the format
/// matches exactly that byte; `count` doubles must convert. Returns the
/// converted values (length `count`) when they do.
fn sscanf_doubles(s: &str, count: usize) -> Option<Vec<f64>> {
    let mut values = Vec::with_capacity(count);
    let mut rest = s;
    for i in 0..count {
        if i > 0 {
            rest = rest.strip_prefix(',')?;
        }
        let (value, used) = c_strtod(rest)?;
        values.push(value);
        rest = &rest[used..];
    }
    Some(values)
}

/// C `isspace` (matches `\v`, unlike Rust's `is_ascii_whitespace`) followed
/// by `strtod`'s grammar: optional sign, then `inf`/`infinity`, `nan[(…)]`,
/// a hexadecimal float, or a decimal float. Returns the value and the
/// consumed byte length; `None` when no conversion happens (which is what
/// makes `sscanf`'s conversion count come up short).
/// C `strtod`'s prefix (the `pos` grammars of neatoinit.c read attribute
/// numbers through it).
pub(crate) fn c_strtod(s: &str) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut i = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .unwrap_or(bytes.len());
    let negative = match bytes.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let body = &s[i..];
    let (value, used) = strtod_body(body)?;
    let value = if negative { -value } else { value };
    Some((value, i + used))
}

/// [`c_strtod`] after the whitespace and sign.
fn strtod_body(s: &str) -> Option<(f64, usize)> {
    let lower = s.to_ascii_lowercase();
    // "infinity" must be tested first: strtod consumes the longest name
    if lower.starts_with("infinity") {
        return Some((f64::INFINITY, 8));
    }
    if lower.starts_with("inf") {
        return Some((f64::INFINITY, 3));
    }
    if let Some(rest) = lower.strip_prefix("nan") {
        // glibc also consumes a `(n-char-sequence)`
        let mut used = 3;
        if rest.as_bytes().first() == Some(&b'(')
            && let Some(close) = rest.bytes().position(|b| b == b')')
        {
            used += close + 1;
        }
        return Some((f64::NAN, used));
    }
    if lower.starts_with("0x") {
        // the sign was already peeled, so only the bare form can appear;
        // hex_float measures past the prefix, which belongs to the count
        return hex_float(&s[2..]).map(|(value, used)| (value, used + 2));
    }
    decimal_float(s)
}

/// A hexadecimal float after the `0x`: `hexdigits[.hexdigits][p[±]digits]`.
/// Long mantissas stop accumulating (with a matching binary exponent), so
/// extreme inputs lose low bits — the pos grammar's hex floats are a
/// curiosity, and glibc's exact rounding of those is not reproduced.
fn hex_float(s: &str) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut mantissa: u128 = 0;
    let mut exp2: i32 = 0;
    let mut i = 0;
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
        let digit = (bytes[i] as char).to_digit(16).expect("hexdigit") as u128;
        if mantissa >> 120 == 0 {
            mantissa = mantissa * 16 + digit;
        } else {
            exp2 += 4;
        }
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
            let digit = (bytes[i] as char).to_digit(16).expect("hexdigit") as u128;
            if mantissa >> 120 == 0 {
                mantissa = mantissa * 16 + digit;
                exp2 -= 4;
            }
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let rest = &s[i..];
    if rest.starts_with('p') || rest.starts_with('P') {
        let exp_bytes = &rest[1..];
        let (sign, magnitude) = match exp_bytes.as_bytes().first() {
            Some(b'-') => (-1, &exp_bytes[1..]),
            Some(b'+') => (1, &exp_bytes[1..]),
            _ => (1, exp_bytes),
        };
        let digits = magnitude.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            let parsed: i64 = magnitude[..digits].parse().ok()?;
            exp2 = exp2.saturating_add(sign * parsed.clamp(-1 << 20, 1 << 20) as i32);
            i += 1 + digits;
        }
    }
    Some((mantissa as f64 * 2f64.powi(exp2), i))
}

/// A decimal float: `digits[.digits]` or `.digits`, plus an optional
/// exponent. Parsed with `f64::from_str` (both it and glibc's `strtod` are
/// correctly rounded).
fn decimal_float(s: &str) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let mut end = i;
    if matches!(bytes.get(end), Some(b'e') | Some(b'E')) {
        let mut j = end + 1;
        if matches!(bytes.get(j), Some(b'+') | Some(b'-')) {
            j += 1;
        }
        let exp_digits = bytes[j..].iter().take_while(|b| b.is_ascii_digit()).count();
        if exp_digits > 0 {
            end = j + exp_digits;
        }
    }
    let value = s[..end].parse::<f64>().expect("validated float prefix");
    Some((value, end))
}

/// C `strtol(s, &endp, 10)`'s prefix: optional C whitespace and sign, then
/// base-10 digits, saturating at `LONG_MAX`/`LONG_MIN` (mirror of the CLI's
/// `atoi`, minus the int truncation `late_int` applies explicitly).
fn c_strtol(s: &str) -> Option<i64> {
    let bytes = s.as_bytes();
    let start = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .unwrap_or(bytes.len());
    let (negative, digits_at) = match bytes.get(start) {
        Some(b'-') => (true, start + 1),
        Some(b'+') => (false, start + 1),
        _ => (false, start),
    };
    let count = bytes[digits_at..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if count == 0 {
        return None;
    }
    let mut acc: i64 = 0;
    for b in &bytes[digits_at..digits_at + count] {
        acc = if negative {
            acc.saturating_mul(10).saturating_sub(i64::from(b - b'0'))
        } else {
            acc.saturating_mul(10).saturating_add(i64::from(b - b'0'))
        };
    }
    Some(acc)
}
