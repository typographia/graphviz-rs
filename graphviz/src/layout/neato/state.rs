//! The neato family's state tables + the init half of `lib/neatogen`
//! (design §5 item 3; W1).  The nop path is the first consumer under the
//! once-rule — its `neato_init_graph`'s Ndim slice, `user_pos` parse and
//! `addZ` moved here from `layout::nop` verbatim (behavior identity proved by
//! the existing suites: nop_c/canon_c/svg_c/plain_c/cross_validate), and W5's
//! neato engine builds on the same functions.
//!
//! # What lives here (C anchor → item)
//!
//! * `neato_init_graph` (neatoinit.c:592-602): `setEdgeType(EDGETYPE_LINE)`
//!   ([`set_edge_type`]), `dim`/`dimen` → `Ndim`/`GD_odim`
//!   ([`neato_init_graph`]);
//! * `user_pos` (neatoinit.c:76-140): the per-node `pos` parse with the
//!   `ND_pinned` states ([`user_pos`], [`P_SET`]/[`P_FIX`]/[`P_PIN`]);
//! * `addZ` (neatoinit.c:1303-1315) ([`add_z`]);
//! * `scan_graph_mode` (stuff.c:203-276): the per-mode `Epsilon`/`Damping`
//!   slice, `ND_id` in creation order (identity here — design §3.8), and
//!   `setEdgeLen`'s per-edge `ED_dist` ([`scan_graph_mode`], [`len_attr`]);
//! * `makeGraphData` (neatoinit.c:747-887): the `vtx_data` adjacency build
//!   with `checkEdge`'s PointMap dedup ([`make_graph_data`]);
//! * `neato_init_edge`'s `ED_factor` (neatoinit.c:71-74,
//!   `late_double(E_weight, 1.0, 1.0)`) ([`edge_factor`]).
//!
//! # Not in W1
//!
//! * The Reduce branch of `scan_graph_mode` (stuff.c:216-225) — it deletes
//!   nodes from the root graph (`agdelete`, `degreeKind`/`prune`), which only
//!   runs under `-x` with a live neato engine; W5 lands it with the engine
//!   (the flag itself is parsed since W1, `cli::Options::reduce`).
//! * `checkStart`/`setSeed` (neatoinit.c:941-991) — the solver-entry seed
//!   sites (rng-contract.allium Cluster B); W5, with the clock corners as
//!   deviation shapes (probe pins only, controller ruling 7).
//! * The solver half of neatogen (stress/KK/SGD) — W5.
//!
//! The DIGCOLA `acyclic`/`dfsCycle` pre-pass (neatoinit.c:676-741) lives
//! here: it is part of `makeGraphData`'s `haveDir` arm, not of the solvers.

use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::strconv::{c_strtod, c_strtol};
use crate::layout::neato::kk::KkTables;
use crate::layout::{DiagLevel, Diagnostics};

/// const.h:160 — `MAXDIM`.
pub const MAXDIM: i64 = 10;
/// const.h:160 as the array-length form the solver stack indexes with.
pub const MAXDIM_USIZE: usize = 10;
/// const.h:158 — `Spring_coeff`.
pub const SPRING_COEFF: f64 = 1.0;

// ---------------------------------------------------------------------------
// C's process globals the neato family reads (globals.h:53-70).  The carrier
// is the RENDER_ERROR/GRAPH_ONCE precedent (C globals → thread-local Cell,
// never `static mut`, RULEBOOK §1); the CLI sets them from `-s`/`-x` and the
// engine reads them at entry.  One invocation = one process.
// ---------------------------------------------------------------------------

use std::cell::Cell;

thread_local! {
    /// C `PSinputscale` (globals.h:58) — the `-s` store (72 for a bare
    /// `-s`/`-s0`, input.c:405-410) or 0 (the zero-init global, the default).
    static PSINPUTSCALE: Cell<f64> = const { Cell::new(0.0) };
    /// C `Reduce` (globals.h:54) — the `-x` flag (input.c:412-414).
    static REDUCE: Cell<bool> = const { Cell::new(false) };
}

/// C `PSinputscale`'s value (read by [`get_inputscale`]).
pub fn psinputscale() -> f64 {
    PSINPUTSCALE.with(|c| c.get())
}

/// The `-s` store (cli's parse arm; input.c:405-410).
pub fn set_psinputscale(v: f64) {
    PSINPUTSCALE.with(|c| c.set(v));
}

/// C `Reduce` (the `-x` flag; read by [`scan_graph_mode`]).
pub fn reduce() -> bool {
    REDUCE.with(|c| c.get())
}

/// The `-x` store (cli's parse arm).
pub fn set_reduce(v: bool) {
    REDUCE.with(|c| c.set(v));
}

/// `get_inputscale` (utils.c:74-84): the -s value wins when positive;
/// otherwise the `inputscale` attribute through `late_double(dflt -1, min 0)`,
/// an EXACTLY-zero read meaning 72.
pub fn get_inputscale(g: &Graph) -> f64 {
    let ps = psinputscale();
    if ps > 0.0 {
        return ps; // command line flag prevails
    }
    let d = late_double_graph(g, "inputscale", -1.0, 0.0);
    if d == 0.0 {
        crate::common::shape::POINTS_PER_INCH
    } else {
        d
    }
}

/// `late_double(g, attr, dflt, min)` (utils.c:56-70) — the GRAPH form.
pub fn late_double_graph(g: &Graph, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return dflt;
    }
    match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
/// stress.h:23 — `DFLT_ITERATIONS` (mode=major's default iteration budget).
pub const DFLT_ITERATIONS: i32 = 200;
/// stress.h:25 — `DFLT_TOLERANCE` (mode=major's default `Epsilon`).
pub const DFLT_TOLERANCE: f64 = 1e-4;

/// const.h:247-249 — `ND_pinned(n)` values.  P_PIN is earned only through
/// the `pos` attribute (user_pos neatoinit.c:95-96/:118-119: a trailing `!`
/// or a true `pin` attribute upgrades [`P_SET`] to [`P_PIN`]); fdp's bbox
/// parse has the same shape with `?` → [`P_FIX`] (fdpgen/layout.c:326-331).
pub const P_SET: u8 = 1;
pub const P_FIX: u8 = 2;
pub const P_PIN: u8 = 3;

/// neato.h:21-25 — `MODE_*` (the `mode` attribute's resolution, W5).
pub const MODE_KK: i32 = 0;
pub const MODE_MAJOR: i32 = 1;
pub const MODE_HIER: i32 = 2;
pub const MODE_IPSEP: i32 = 3;
pub const MODE_SGD: i32 = 4;

/// neato.h:27-30 — `INIT_*`, `setSeed`'s outcome.  `Error` (INIT_ERROR = -1)
/// is never produced by setSeed in 16.1.0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitKind {
    Self_,
    Regular,
    Random,
}

/// `isFixed` (macros.h:19) — `ND_pinned > P_SET`.
pub fn is_fixed(pinned: u8) -> bool {
    pinned > P_SET
}

/// neato.h:16-19 — `MODEL_*` (the `model` attribute's resolution, W5).
pub const MODEL_SHORTPATH: i32 = 0;
pub const MODEL_CIRCUIT: i32 = 1;
pub const MODEL_SUBSET: i32 = 2;
pub const MODEL_MDS: i32 = 3;

/// const.h:234-240 — the `GD_flags` edge-type bits; defined once in
/// `common::spline` (the W1 once-rule extraction), re-exported here for the
/// neato-family readers (`setEdgeType(g, EDGETYPE_LINE)` ORs the resolved
/// value in, utils.c:1423-1437).
pub use crate::common::spline::{
    EDGETYPE_COMPOUND, EDGETYPE_CURVED, EDGETYPE_LINE, EDGETYPE_NONE, EDGETYPE_ORTHO,
    EDGETYPE_PLINE, EDGETYPE_SPLINE,
};

/// `neato_init_graph` (neatoinit.c:592-602) minus `neato_init_node_edge`
/// (the shape stack, wired per engine): `(Ndim, GD_odim)`.  `setEdgeType`
/// rides [`set_edge_type`].  The relocated `layout::nop` slice (M1's
/// `neato_init_graph_ndim`) is the `Ndim` half, byte-identical: `dimen`'s
/// `late_int(dflt 2, min 2)`, `dim`'s `late_int(dflt dimen, min 2)`, then
/// `MIN(…, MAXDIM)`; `odim = MIN(outdim, Ndim)` (neatoinit.c:600).
pub fn neato_init_graph(g: &Graph) -> (usize, usize, u16) {
    let edge_type = set_edge_type(g, EDGETYPE_LINE);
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
    let ndim = late_int("dim", outdim).min(MAXDIM) as usize;
    let odim = outdim.min(ndim as i64) as usize;
    (ndim, odim, edge_type)
}

/// `edgeType` (utils.c:1372-1418) + `setEdgeType` (:1423-1437): the
/// `splines` attribute's resolution against `defaultValue`; an absent
/// attribute takes the default, an EMPTY one is `EDGETYPE_NONE`, a digit-led
/// value is boolean (`0` → line, `1`-`9` → spline), the spellings match
/// ASCII-case-insensitively, anything else warns and takes the default.
pub fn set_edge_type(g: &Graph, default_value: u16) -> u16 {
    let Some(s) = g.attr(&[], AttrCat::Graph, "splines") else {
        return default_value;
    };
    let et = if s.is_empty() {
        EDGETYPE_NONE
    } else if s.as_bytes()[0] == b'0' {
        EDGETYPE_LINE
    } else if s.as_bytes()[0].is_ascii_digit() {
        EDGETYPE_SPLINE
    } else if eq_ignore_ascii_case(s, "curved") {
        EDGETYPE_CURVED
    } else if eq_ignore_ascii_case(s, "compound") {
        EDGETYPE_COMPOUND
    } else if eq_ignore_ascii_case(s, "false") {
        EDGETYPE_LINE
    } else if eq_ignore_ascii_case(s, "line") {
        EDGETYPE_LINE
    } else if eq_ignore_ascii_case(s, "none") {
        EDGETYPE_NONE
    } else if eq_ignore_ascii_case(s, "no") {
        EDGETYPE_LINE
    } else if eq_ignore_ascii_case(s, "ortho") {
        EDGETYPE_ORTHO
    } else if eq_ignore_ascii_case(s, "polyline") {
        EDGETYPE_PLINE
    } else if eq_ignore_ascii_case(s, "spline") {
        EDGETYPE_SPLINE
    } else if eq_ignore_ascii_case(s, "true") {
        EDGETYPE_SPLINE
    } else if eq_ignore_ascii_case(s, "yes") {
        EDGETYPE_SPLINE
    } else {
        crate::common::warn_stderr(&format!(
            "Unknown \"splines\" value: \"{s}\" - ignored\n"
        ));
        default_value
    };
    et
}

/// C `strcasecmp` == 0 over ASCII.
fn eq_ignore_ascii_case(s: &str, spelling: &str) -> bool {
    s.len() == spelling.len()
        && s.bytes()
            .zip(spelling.bytes())
            .all(|(a, b)| a.to_ascii_lowercase() == b)
}

/// `user_pos`'s outcome (neatoinit.c:76-140).
pub enum UserPos {
    /// No `pos` attribute declared, or an empty value — the quiet return
    /// (`posptr == NULL` / `p[0] == '\0'`).
    Absent,
    /// The parse succeeded: `ND_pos[n][0..2]` (the raw attribute values, the
    /// nop path's cache units — C divides by `PSinputscale` when positive,
    /// which is the engine's division, applied at W5's call site), the
    /// `ND_pos[n][2]` value AFTER C's z harvest + jitter (see [`user_pos`]),
    /// and the `ND_pinned` state (`P_SET`, or `P_PIN` on the trailing
    /// `!`/`pin` upgrade; read by W5's pccomps predicate, dropped by the nop
    /// path).
    Parsed {
        pos: [f64; 2],
        z: f64,
        #[allow(dead_code)] // W5's pin store producer; nop drops it today
        pin: u8,
    },
    /// The unparseable-value `agerrorf` (neatoinit.c:135-137):
    /// `node %s, position %s, expected two doubles\n`.
    Error { name: String, raw: String },
}

/// `user_pos` (neatoinit.c:76-140) — the per-node `pos` parse, relocated
/// verbatim from `layout::nop` (M1's inlined loop) with the `ND_pinned`
/// states it already drives in C.  The `%c` of C's `sscanf("%lf,%lf%c")`
/// captures the byte immediately after the second double (no whitespace
/// skip), so the trailing `!` test is exactly "the next byte is `!`".
///
/// `rng` is the process `drand48` stream: C's z harvest + jitter arms draw
/// from it here (stuff.c:298-307 `jitter_d`/`jitter3d` —
/// `ND_pos[np][k] = nG * drand48()` for k = n..Ndim, NOT gated on any
/// attribute; neatoinit.c:103-116):
///
/// * the 3-double arm (`Ndim >= 3`): `jitter_d(np, nG, 3)` runs when
///   `Ndim > 3` — `Ndim - 3` draws, all beyond `pvec[2]` (which keeps the
///   parsed value);
/// * the 2-double arm with a parseable `z` attr: `pvec[2] = z` (or
///   `z / PSinputscale`) then `jitter_d(np, nG, 3)` — the same draws,
///   `pvec[2]` preserved;
/// * the 2-double arm without: `jitter3d(np, nG, 2)` — `Ndim - 2` draws,
///   `pvec[2]` = the FIRST (`nG * drand48()`), `pvec[3..]` discarded.
///
/// `psinputscale` is C's `PSinputscale` (72 on the nop path): the parsed
/// x/y/z divide by it when positive.  `nG` is `agnnodes(g)`
/// (neatoinit.c:136-140).  The draws run in creation order — one call per
/// node — so the stream consumption matches C's.
pub fn user_pos(
    g: &Graph,
    id: NodeId,
    ndim: usize,
    psinputscale: f64,
    n_g: usize,
    rng: &mut crate::common::rng::Lcg48,
) -> UserPos {
    let node = g.node(id);
    let raw = node.attrs.get("pos").unwrap_or_default();
    if raw.is_empty() {
        return UserPos::Absent;
    }
    let divide = |v: f64| if psinputscale > 0.0 { v / psinputscale } else { v };
    // `if (Ndim >= 3 && sscanf(p, "%lf,%lf,%lf%c", …) >= 3)`, else the
    // two-double form; the literal `,` of a scanf format matches exactly
    // that byte, so whitespace may surround the numbers but not the comma
    // (probed: `" 1, 2"` parses, `" 3 , 4 "` does not).
    let parsed = if ndim >= 3 { sscanf_doubles(raw, 3) } else { None };
    let Some(values) = parsed.or_else(|| sscanf_doubles(raw, 2)) else {
        return UserPos::Error { name: node.name.clone(), raw: raw.to_string() };
    };
    // C's P_SET first (neatoinit.c:87/:100), the `!`/`pin` upgrade after
    // (:95-96/:118-119).
    let mut pin = P_SET;
    let trailing_bang = trailing_char_after_double(raw, values.len());
    if trailing_bang || mapbool_pin(g, id) {
        pin = P_PIN;
    }
    let mut z = 0.0;
    if values.len() > 2 {
        // the 3-double arm: pvec[0..3] divided; jitter_d(np, nG, 3) when
        // Ndim > 3 — draws beyond pvec[2]
        z = divide(values[2]);
        if ndim > 3 {
            for _ in 3..ndim {
                rng.next_f64();
            }
        }
    } else if ndim > 2 {
        // the 2-double arm: the z-attr harvest, else jitter3d
        let parsed_z = g
            .attr_def(&[], AttrCat::Node, "z")
            .and_then(|_| g.node(id).attrs.get("z"))
            .and_then(c_strtod)
            .map(|(v, _)| v);
        match parsed_z {
            Some(zv) => {
                z = divide(zv); // neatoinit.c:104-108
                if ndim > 3 {
                    for _ in 3..ndim {
                        rng.next_f64();
                    }
                }
            }
            None => {
                // jitter3d(np, nG, 2): pvec[k] = nG * drand48() for k = 2..Ndim
                z = n_g as f64 * rng.next_f64();
                for _ in 3..ndim {
                    rng.next_f64();
                }
            }
        }
    }
    UserPos::Parsed { pos: [values[0], values[1]], z, pin }
}

/// `%c` after the last consumed double: the byte at the parse position —
/// no whitespace skip (scanf's `%c` is raw).
fn trailing_char_after_double(s: &str, count: usize) -> bool {
    // Re-run the scan to the exact stop offset (the grammar is anchored to
    // the commas, so this is the same walk `sscanf_doubles` did).
    let mut rest = s;
    for i in 0..count {
        if i > 0 {
            match rest.strip_prefix(',') {
                Some(r) => rest = r,
                None => return false,
            }
        }
        let Some((_, used)) = c_strtod(rest) else {
            return false;
        };
        rest = &rest[used..];
    }
    rest.as_bytes().first() == Some(&b'!')
}

/// The `pin` attribute arm of the P_PIN upgrade (`mapbool(agxget(np,
/// pinptr))`, neatoinit.c:96/:119): a DECLARED node `pin` attribute read
/// through `mapBool(p, false)` (utils.c:325-344's exact default-false
/// reader).
fn mapbool_pin(g: &Graph, id: NodeId) -> bool {
    if g.attr_def(&[], AttrCat::Node, "pin").is_none() {
        return false;
    }
    let raw = g.node(id).attrs.get("pin").unwrap_or("");
    crate::layout::dot::dotinit::mapbool(raw)
}

/// C `sscanf`'s `%lf`-`,`-`%lf…` grammar over `s`: each `%lf` skips C
/// whitespace and takes a `strtod` prefix; each literal `,` in the format
/// matches exactly that byte; `count` doubles must convert. Returns the
/// converted values (length `count`) when they do.  Relocated verbatim from
/// `layout::nop`.
pub(crate) fn sscanf_doubles(s: &str, count: usize) -> Option<Vec<f64>> {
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

/// `addZ` (neatoinit.c:1304-1316): with `Ndim >= 3` and a *declared* `z`
/// attribute, every node's `z` becomes `POINTS_PER_INCH * ND_pos(n)[2]`,
/// printed with `%lf` — including nodes the layout left unpositioned. With
/// the default `dim` nothing happens.  `z_points` holds `ND_pos(n)[2]` (the
/// post-division / post-jitter inches; see [`user_pos`]).
pub(crate) fn add_z(g: &mut Graph, ndim: usize, z_points: &[f64]) {
    if ndim < 3 || g.attr_def(&[], AttrCat::Node, "z").is_none() {
        return;
    }
    let ids: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
    for id in ids {
        // `%lf` is `%f` at its default precision of 6
        let z = crate::common::shape::POINTS_PER_INCH * z_points[id];
        g.node_mut(id).attrs.set("z", &crate::render::fmt::fmt_f(z, 6));
    }
}

/// `neato_init_edge`'s weight slice (neatoinit.c:71-74): `ED_factor(e) =
/// late_double(E_weight, 1.0, 1.0)` — utils.c's `late_double` with the
/// 1.0 floor.
pub fn edge_factor(g: &Graph, e: usize) -> f64 {
    late_double_edge(g, e, "weight", 1.0, 1.0)
}

/// `late_double(e, sym, dflt, min)` (utils.c:56-70): an undeclared attribute
/// takes the default; an empty value too; a parse below `min` clamps to
/// `min`; a non-parse keeps the default.
fn late_double_edge(g: &Graph, e: usize, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    match g.edges[e].attrs.get(name) {
        Some(raw) if !raw.is_empty() => match c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}

/// `lenattr` (stuff.c:98-112) — `setEdgeLen`'s per-edge read.  Returns
/// C's err code: 0 parsed, 1 no attribute/empty value (quiet default), 2 the
/// `bad edge len` warning (the text has NO trailing newline — C's
/// `agwarningf("bad edge len \"%s\"", s)` glues onto the following AGPREV
/// ` in %s - setting to %.02f\n`).  C's verdict is
/// `sscanf("%lf") < 1 || *val < 0 || (*val == 0 && !Nop)`: a parsed
/// `nan`/`inf` PASSES (NaN < 0 and NaN == 0 are both false — ED_dist keeps
/// the NaN; S8); `Nop` rides the caller (the nop paths never reach
/// setEdgeLen, so the port carries the `!Nop` reading and W5 threads `Nop`
/// when it wires the solver).
pub fn len_attr(g: &Graph, e: usize, lenx_present: bool) -> (f64, i32) {
    if !lenx_present {
        return (0.0, 1);
    }
    let s = g.edges[e].attrs.get("len").unwrap_or("");
    if s.is_empty() {
        return (0.0, 1);
    }
    match c_strtod(s) {
        // `v <= 0.0` is NaN-correct: NaN compares false, so a parsed `nan`
        // falls to the OK arm (S8)
        Some((v, _)) if v <= 0.0 => (v, 2),
        Some((v, _)) => (v, 0),
        None => (0.0, 2),
    }
}

/// `scan_graph_mode` (stuff.c:203-276), the non-Reduce body (the Reduce
/// branch is W5's — see the module docs): per-mode `Epsilon` (+`Damping`
/// under MODE_KK), `ND_id` in creation order (identity — design §3.8), and
/// `setEdgeLen`'s per-edge `ED_dist` + the total.  Returns `(nV, total_len)`.
/// `mode` is one of the [`MODE_KK`]/[`MODE_MAJOR`]/[`MODE_SGD`] family.
pub fn scan_graph_mode(
    g: &mut Graph,
    st: &mut NeatoState,
    mode: i32,
    diag: &mut Diagnostics,
) -> (usize, f64) {
    let n_v = g.iter_nodes().count();
    let lenx_present = g.attr_def(&[], AttrCat::Edge, "len").is_some();

    match mode {
        MODE_KK => {
            st.epsilon = 0.0001 * n_v as f64;
            getdouble(g, "epsilon", &mut st.epsilon);
            // stuff.c:237-241: `if ((str = agget(G->root, "Damping")))
            // Damping = atof(str); else Damping = .99` — DECLARED (any
            // value: empty/garbage → atof = 0.0) takes the atof arm; only
            // ABSENT gives .99
            st.damping = match g.attr(&[], AttrCat::Graph, "Damping") {
                Some(s) => c_strtod(s).map(|(v, _)| v).unwrap_or(0.0),
                None => 0.99,
            };
        }
        MODE_SGD => {
            st.epsilon = 0.01;
            getdouble(g, "epsilon", &mut st.epsilon);
        }
        _ => {
            st.epsilon = DFLT_TOLERANCE;
            getdouble(g, "epsilon", &mut st.epsilon);
        }
    }

    // setEdgeLen per node's out-edges, nodes in creation order
    // (stuff.c:239-259: `for (np = agfstnode; …) for (e = agfstout; …)
    // setEdgeLen(…)`) — the per-node walk fixes both the warning ORDER and
    // total_len's FP summation order (Initial_dist bits)
    let mut total_len = 0.0f64;
    let dfltlen = 1.0;
    st.edge_dist = vec![0.0; g.edges.len()];
    for (nid, _) in g.iter_nodes() {
        for ei in 0..g.edges.len() {
            if g.edges[ei].tail != nid {
                continue;
            }
            let (mut len, err) = len_attr(g, ei, lenx_present);
            if err == 2 {
                // stuff.c:186-189: `agwarningf("bad edge len \"%s\"", s)`
                // then `agerr(AGPREV, " in %s - setting to %.02f\n",
                // agnameof(G), dfltlen)` — the continuation carries no
                // prefix and the pair forms one line
                let raw = g.edges[ei].attrs.get("len").unwrap_or("");
                diag.record(DiagLevel::Warn, format!("bad edge len \"{raw}\""));
                diag.record_prev(&format!(
                    " in {} - setting to {dfltlen:.02}\n",
                    g.name
                ));
                len = dfltlen;
            } else if err == 1 {
                len = dfltlen;
            }
            st.edge_dist[ei] = len;
            total_len += len;
        }
    }

    // `defaultdist` / `Initial_dist` (stuff.c:263-270): the attribute value
    // through `fmax(Epsilon, atof(str))` (atof of garbage is 0), else
    // `total_len / max(nE, 1) * sqrt(nV) + 1`
    st.initial_dist = match g.attr(&[], AttrCat::Graph, "defaultdist") {
        Some(s) if !s.is_empty() => {
            let v = c_strtod(s).map(|(x, _)| x).unwrap_or(0.0);
            st.epsilon.max(v)
        }
        _ => {
            total_len / (if g.edges.is_empty() { 1.0 } else { g.edges.len() as f64 })
                * (n_v as f64).sqrt()
                + 1.0
        }
    };
    (n_v, total_len)
}

/// `getdouble` (utils.c:41-47): a declared, non-empty, parseable attribute
/// overwrites `into`.
fn getdouble(g: &Graph, name: &str, into: &mut f64) {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return;
    }
    if let Some(raw) = g.attr(&[], AttrCat::Graph, name) {
        if !raw.is_empty() {
            if let Some((v, _)) = c_strtod(raw) {
                *into = v;
            }
        }
    }
}

/// sparsegraph.h:26-33 — `vtx_data`, the solver adjacency row.  `edges[0]`
/// is the self loop; `ewgts` are the preferred edge LENGTHS (haveLen ||
/// haveDir), `eweights` the additive edge WEIGHTS (haveWt), `edists` the
/// DIGCOLA direction tags (+1 head / -1 tail / 0 `dir=none…`).
#[derive(Clone, Debug, Default)]
pub struct VtxData {
    pub edges: Vec<i32>,
    pub ewgts: Option<Vec<f32>>,
    pub eweights: Option<Vec<f32>>,
    pub edists: Option<Vec<i8>>,
}

/// `makeGraphData` (neatoinit.c:747-887): the sparse `vtx_data` graph.
/// Neighboring loops are skipped, multiedges collapse (weights ADD, lengths
/// take the MAX), `edges[0] == i` per row, and the returned edge count is
/// the undirected total (`ne /= 2`).  `mode`/`model` gate the optional rows
/// exactly as C's `haveLen`/`haveWt`/`haveDir` do, and `haveDir` ends with
/// the `acyclic` pass (:884-886).
pub fn make_graph_data(g: &Graph, st: &NeatoState, mode: i32, model: i32) -> (Vec<VtxData>, usize) {
    let nv = g.iter_nodes().count();
    // `haveLen`/`haveWt` (neatoinit.c:762-766): declared-attribute tests,
    // both false under the reweight model (MODEL_SUBSET).  `E_weight` is
    // graph_init's `agfindedgeattr(g, "weight")` (input.c:754), so the
    // declaration IS the gate.
    let have_len: bool;
    let have_wt: bool;
    if model != MODEL_SUBSET {
        have_len = g.attr_def(&[], AttrCat::Edge, "len").is_some();
        have_wt = g.attr_def(&[], AttrCat::Edge, "weight").is_some();
    } else {
        have_len = false;
        have_wt = false;
    }
    let have_dir = mode == MODE_HIER || mode == MODE_IPSEP;

    // C's PointMap is a Dtoset keyed by the (i, j) pair — a lookup-only map
    // (insertPM's stored value is the only read), so a BTreeMap keyed by the
    // same pair reproduces every verdict without a hash container
    // (RULEBOOK §1).
    let mut pm: std::collections::BTreeMap<(i32, i32), usize> = std::collections::BTreeMap::new();

    let mut graph: Vec<VtxData> = Vec::with_capacity(nv);
    let mut ne = 0usize;
    for (i, node_id) in g.iter_nodes().map(|(id, _)| id).enumerate() {
        let _ = node_id;
        pm.clear();
        let mut row = VtxData::default();
        row.edges = vec![0]; // the self slot, filled after the neighbor scan
        if have_len || have_dir {
            row.ewgts = Some(vec![0.0]); // the self slot (undefined in C)
        }
        if have_wt {
            row.eweights = Some(vec![0.0]);
        }
        if have_dir {
            row.edists = Some(vec![0]);
        }
        let mut j = 1usize; // index of neighbors (neatoinit.c:785)
        // agfstedge/agnxtedge: out-edges then in-edges, self-loops skipped
        let mut walked: Vec<(usize, bool)> = Vec::new(); // (edge idx, is_out)
        for (ei, e) in g.edges.iter().enumerate() {
            if e.tail == node_id {
                walked.push((ei, true));
            }
        }
        for (ei, e) in g.edges.iter().enumerate() {
            if e.head == node_id && e.tail != node_id {
                walked.push((ei, false));
            }
        }
        for (ei, is_out) in walked {
            let e = &g.edges[ei];
            if e.head == e.tail {
                continue; // ignore loops (neatoinit.c:798)
            }
            // checkEdge (neatoinit.c:665-674): the ordered id pair
            let (mut a, mut b) = (e.tail as i32, e.head as i32);
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            let idx = match pm.get(&(a, b)) {
                Some(seen) => *seen,
                None => {
                    pm.insert((a, b), j);
                    j
                }
            };
            let other = if is_out { e.head } else { e.tail };
            let factor = edge_factor(g, ei);
            let dist = st.edge_dist.get(ei).copied().unwrap_or(1.0);
            if idx != j {
                // seen before: weight ADDS, length takes the MAX
                if have_wt {
                    row.eweights.as_mut().expect("haveWt")[idx] += factor as f32;
                }
                if have_len {
                    let w = row.ewgts.as_mut().expect("haveLen");
                    w[idx] = w[idx].max(dist as f32);
                }
            } else {
                ne += 1;
                j += 1;
                row.edges.push(other as i32);
                if have_wt {
                    row.eweights.as_mut().expect("haveWt").push(factor as f32);
                }
                if have_len {
                    row.ewgts.as_mut().expect("haveLen").push(dist as f32);
                } else if have_dir {
                    row.ewgts.as_mut().expect("haveDir").push(1.0);
                }
                if have_dir {
                    // neatoinit.c:826-833: `dir=none…` → 0, else head +1 /
                    // tail -1
                    let d = g.edges[ei].attrs.get("dir").unwrap_or("");
                    let tag = if d.starts_with("none") {
                        0i8
                    } else if node_id == e.head {
                        1i8
                    } else {
                        -1i8
                    };
                    row.edists.as_mut().expect("haveDir").push(tag);
                }
            }
        }
        row.edges[0] = i as i32; // graph[i].edges[0] = i (neatoinit.c:841)
        graph.push(row);
    }
    if have_dir {
        acyclic(&mut graph, mode); // neatoinit.c:884-886
    }
    ne /= 2; // every edge is counted twice (neatoinit.c:859)
    (graph, ne)
}

/// The neato family's state tables (design §3.1).  W1 carries the init-half
/// fields; the solver waves extend them.
#[derive(Debug, Default)]
pub struct NeatoState {
    /// `Ndim` (`neato_init_graph`, neatoinit.c:597-599).
    pub ndim: usize,
    /// `GD_odim` (:600).
    pub odim: usize,
    /// `PSinputscale` (the `-s` flag / `neato_layout`'s
    /// `get_inputscale`, neatoinit.c:1363).
    pub psinputscale: f64,
    /// `Epsilon` (scan_graph_mode, stuff.c:231/:246/:255 + the `epsilon`
    /// attribute).
    pub epsilon: f64,
    /// `MaxIter` (the `maxiter` attribute over the mode default,
    /// neatoinit.c:1280-1287 — W5's read).
    pub maxiter: i32,
    /// `Reduce` (the `-x` flag; W5's scan_graph_mode branch).
    pub reduce: bool,
    /// `Damping` (MODE_KK's stuff.c:237-241).
    pub damping: f64,
    /// `Initial_dist` (stuff.c:263-270).
    pub initial_dist: f64,
    /// The resolved edge type (`setEdgeType(g, EDGETYPE_LINE)`).
    pub edge_type: u16,
    /// `ND_pinned` per node, indexed by `NodeId`.
    pub pins: Vec<u8>,
    /// `ED_dist` per root edge (`setEdgeLen`).
    pub edge_dist: Vec<f64>,
}

// ---------------------------------------------------------------------------
// W5: the component scope view + the engine-side scan/makeGraphData
// ---------------------------------------------------------------------------

/// One solve unit's graph view (`neatoLayout`'s `g` argument — the root or a
/// pccomps component subgraph).  The walks reproduce C's enumerators:
///
/// * `agfstnode`/`agnxtnode` = creation order restricted to the scope's dict
///   (Ruling P16; [`Graph::iter_local_nodes`]);
/// * `agfstout` = the scope's edges with tail n, ordered by
///   **(head AGSEQ, edge AGSEQ)** — the model's pinned `(head, root index)`
///   order (the writer's `visible_edges`, edge.c:381-396);
/// * `agfstin` = the mirror **(tail AGSEQ, edge AGSEQ)**;
/// * `agfstedge`/`agnxtedge` = out-edges then in-edges.
///
/// The scope's edges are ROOT arena indices: the component subgraph's
/// installed clones share the root images' identity (the model's
/// shared-edge convention), and every solver read (ED_dist side table,
/// attrs through the ancestor chain) goes through them.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    /// the subgraph path; empty = the root.
    pub path: Vec<usize>,
    /// the root arena indices of the scope's edge set (the induce result).
    pub root_edges: Vec<usize>,
}

impl Scope {
    /// The root-graph scope.
    pub fn root(g: &Graph) -> Scope {
        Scope { path: Vec::new(), root_edges: (0..g.edges.len()).collect() }
    }

    /// Rebuild the scope's edge set after a MODEL MUTATION shifted the
    /// root's edge arena (the `-x` Reduce deletions): the root scope is the
    /// whole arena again; a component scope re-maps its installed clones
    /// through the (tail, head, key) identity.
    pub fn refresh(&mut self, g: &Graph) {
        if self.path.is_empty() {
            self.root_edges = (0..g.edges.len()).collect();
            return;
        }
        let mut by_key: std::collections::BTreeMap<(usize, usize, &str), usize> =
            std::collections::BTreeMap::new();
        for (i, e) in g.edges.iter().enumerate() {
            by_key.insert((e.tail, e.head, e.key.as_str()), i);
        }
        self.root_edges = g
            .subgraph(&self.path)
            .edges
            .iter()
            .filter_map(|e| by_key.get(&(e.tail, e.head, e.key.as_str())).copied())
            .collect();
    }

    /// `agfstnode`/`agnxtnode` over the scope, in creation order.
    pub fn nodes(&self, g: &Graph) -> Vec<NodeId> {
        g.iter_local_nodes(&self.path).map(|(id, _)| id).collect()
    }

    /// `agfstout(g, n)` — out-edges in (head, root index) order.
    pub fn out_edges(&self, g: &Graph, n: NodeId) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .root_edges
            .iter()
            .copied()
            .filter(|&e| g.edges[e].tail == n)
            .collect();
        v.sort_unstable_by_key(|&e| (g.edges[e].head, e));
        v
    }

    /// `agfstin(g, n)` — in-edges in (tail, root index) order.
    pub fn in_edges(&self, g: &Graph, n: NodeId) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .root_edges
            .iter()
            .copied()
            .filter(|&e| g.edges[e].head == n && g.edges[e].tail != n)
            .collect();
        v.sort_unstable_by_key(|&e| (g.edges[e].tail, e));
        v
    }

    /// `agfstedge(g, n)` — out-edges then in-edges (loops never appear:
    /// C's agnxtedge walks the same two lists).
    pub fn edges_of(&self, g: &Graph, n: NodeId) -> Vec<usize> {
        let mut v = self.out_edges(g, n);
        v.extend(self.in_edges(g, n));
        v
    }
}

/// `degreeKind` (stuff.c:120-144): the degree ignoring loops and multiedges;
/// 0, 1 or 2, with the other endpoint for 1.
pub fn degree_kind(g: &Graph, scope: &Scope, n: NodeId) -> (i32, Option<NodeId>) {
    let mut deg = 0;
    let mut other: Option<NodeId> = None;
    for e in scope.edges_of(g, n) {
        let (t, h) = (g.edges[e].tail, g.edges[e].head);
        if t == h {
            continue; // ignore loops
        }
        if deg == 1 {
            // ignore multiedge
            if (t == n && Some(h) == other) || (Some(t) == other && h == n) {
                continue;
            }
            return (2, other);
        } else {
            // deg == 0
            other = Some(if t == n { h } else { t });
            deg += 1;
        }
    }
    (deg, other)
}

/// `prune` (stuff.c:154-176): np is at the end of a chain — degree 0 removes
/// it, degree 1 removes it and recurses, degree > 1 stops.  Deletions are
/// FROM THE ROOT GRAPH (the model's every-dict shape).  `next` is the outer
/// iteration cursor, fixed up when it points at a deleted node; returns the
/// fixed-up next.
pub fn prune(g: &mut Graph, scope: &mut Scope, mut np: Option<NodeId>, next: NodeId) -> NodeId {
    let mut next = next;
    while let Some(cur) = np {
        let (deg, other) = degree_kind(g, scope, cur);
        if deg == 0 {
            if next == cur {
                next = next_in_scope(g, scope, cur);
            }
            g.delete_node_everywhere(cur);
            scope.refresh(g);
            np = None;
        } else if deg == 1 {
            if next == cur {
                next = next_in_scope(g, scope, cur);
            }
            g.delete_node_everywhere(cur);
            scope.refresh(g);
            np = other;
        } else {
            np = None;
        }
    }
    next
}

/// `agnxtnode(G, np)` over the scope's creation order (None at the end).
fn next_in_scope(g: &Graph, scope: &Scope, cur: NodeId) -> NodeId {
    let nodes = scope.nodes(g);
    let pos = nodes.iter().position(|&x| x == cur).expect("cursor in scope");
    match nodes.get(pos + 1) {
        Some(&n) => n,
        None => cur, // C's NULL; the caller's loop ends on the equality test
    }
}

/// The engine-side `scan_graph_mode` (stuff.c:201-279): the Reduce branch
/// (the W1 gap), the per-mode Epsilon/Damping slice, `ND_id` in creation
/// order, `setEdgeLen`'s per-edge ED_dist + total, `Initial_dist`, and the
/// KK tables.  `ids` is the engine's ND_id table (indexed by NodeId, reset
/// here per component); the function is `&mut Graph` only for Reduce's
/// deletions.
pub struct ScanOut {
    /// `nV` (the function's return).
    pub n_v: usize,
    /// the per-node creation order (`GD_neato_nlist`).
    pub nlist: Vec<NodeId>,
    /// ED_dist per ROOT edge index (the scope's edges).
    pub edge_dist: Vec<f64>,
    /// `ND_pinned` (unchanged; carried for the caller's shape).
    pub pins: Vec<u8>,
    /// the KK tables under `!Nop && mode == MODE_KK`.
    pub kk: Option<KkTables>,
}

#[allow(clippy::too_many_arguments)]
pub fn scan_graph_mode_scoped(
    g: &mut Graph,
    scope: &mut Scope,
    st: &mut NeatoState,
    mode: i32,
    ndim: usize,
    diag: &mut Diagnostics,
) -> ScanOut {
    // "Scanning graph %s, %d nodes" (stuff.c:210-212) — the Verbose-gated
    // trace: the documented-unported channel (adjust-overlap.allium ruling 5,
    // ledger #33).

    // Eliminate singletons and trees (stuff.c:216-227) — deletions from the
    // root graph, the iteration cursor fixed up as C's does
    if reduce() {
        // C walks with `xp = agnxtnode(G, np)` computed before each delete
        // and lets `prune` fix the cursor up; over the scope's creation-order
        // snapshot that is the same set as "visit the survivors in creation
        // order", which is what the still_there test does here.
        let nodes = scope.nodes(g);
        for &np in &nodes {
            let still_there = g.subgraph(&scope.path).nodes.contains_key(&g.node(np).name);
            if !still_there {
                continue; // deleted by an earlier prune
            }
            let (deg, other) = degree_kind(g, scope, np);
            if deg == 0 {
                // singleton node
                g.delete_node_everywhere(np);
                scope.refresh(g);
            } else if deg == 1 {
                g.delete_node_everywhere(np);
                scope.refresh(g);
                let next = scope.nodes(g).iter().copied().find(|&x| x != np).unwrap_or(np);
                let _ = prune(g, scope, other, next);
            }
        }
        // the deletions shifted the root's edge arena — the scope's edge
        // set re-maps before any walk
        scope.refresh(g);
        // the nodes() list is re-derived too (deleted nodes left it)
        let _ = &nodes;
    }

    let n_v = g.iter_local_nodes(&scope.path).count();
    let nodes = scope.nodes(g);
    st.edge_dist = vec![0.0; g.edges.len()];
    let mut edge_dist = vec![0.0f64; g.edges.len()];

    // the per-mode Epsilon slice (stuff.c:233-263)
    match mode {
        MODE_KK => {
            st.epsilon = 0.0001 * n_v as f64;
            getdouble(g, "epsilon", &mut st.epsilon);
            st.damping = match g.attr(&[], AttrCat::Graph, "Damping") {
                Some(s) => c_strtod(s).map(|(v, _)| v).unwrap_or(0.0),
                None => 0.99,
            };
        }
        MODE_SGD => {
            st.epsilon = 0.01;
            getdouble(g, "epsilon", &mut st.epsilon);
        }
        _ => {
            st.epsilon = DFLT_TOLERANCE;
            getdouble(g, "epsilon", &mut st.epsilon);
        }
    }

    // ND_id in creation order + setEdgeLen per node's out-edges
    // (stuff.c:240-262: `GD_neato_nlist` = the creation order; ND_id = i)
    let lenx_present = g.attr_def(&[], AttrCat::Edge, "len").is_some();
    let mut total_len = 0.0f64;
    let dfltlen = 1.0;
    for (i, &np) in nodes.iter().enumerate() {
        for ei in scope.out_edges(g, np) {
            let (mut len, err) = len_attr(g, ei, lenx_present);
            if err == 2 {
                let raw = g.edges[ei].attrs.get("len").unwrap_or("");
                diag.record(DiagLevel::Warn, format!("bad edge len \"{raw}\""));
                // stuff.c:187 — `agnameof(G)`: the SCANNED graph (the
                // component subgraph on the pack path, `_neato_cc0`-style)
                diag.record_prev(&format!(
                    " in {} - setting to {dfltlen:.02}\n",
                    scope_graph_display_name(g, scope)
                ));
                len = dfltlen;
            } else if err == 1 {
                len = dfltlen;
            }
            edge_dist[ei] = len;
            total_len += len;
        }
        let _ = i;
    }

    // `defaultdist` / `Initial_dist` (stuff.c:265-269)
    let n_e = scope_root_edge_count(g, scope);
    st.initial_dist = match g.attr(&[], AttrCat::Graph, "defaultdist") {
        Some(s) if !s.is_empty() => {
            let v = c_strtod(s).map(|(x, _)| x).unwrap_or(0.0);
            st.epsilon.max(v)
        }
        _ => {
            total_len / (if n_e > 0 { n_e as f64 } else { 1.0 }) * (n_v as f64).sqrt() + 1.0
        }
    };

    let kk = if mode == MODE_KK {
        Some(KkTables::new(n_v, ndim, st.initial_dist))
    } else {
        None
    };

    ScanOut { n_v, nlist: nodes, edge_dist, pins: Vec::new(), kk }
}

/// `agnedges(G)` for the scope (the root's edge count restricted to it) —
/// `Initial_dist`'s nE.
fn scope_root_edge_count(_g: &Graph, scope: &Scope) -> usize {
    scope.root_edges.len()
}

/// `agnameof(G)` for the scope's graph — the component subgraph's engine
/// name on the pack path; the root's anonymous spelling is `%1`.
pub fn scope_graph_display_name(g: &Graph, scope: &Scope) -> String {
    if scope.path.is_empty() {
        graph_name(g)
    } else {
        g.subgraph(&scope.path).name.clone()
    }
}

/// `agnameof(the root graph)` — the engine diagnostics' graph spelling.
pub fn graph_name(g: &Graph) -> String {
    if g.name.is_empty() {
        "%1".to_string()
    } else {
        g.name.clone()
    }
}

/// `makeGraphData` (neatoinit.c:747-887) over a scope: the same rows as the
/// W1 root form, walked in `agfstedge` order and rooted at the scope's
/// edges.  Returns the sparse graph (rows in ND_id order) and the
/// undirected edge count.
pub fn make_graph_data_scoped(
    g: &Graph,
    scope: &Scope,
    st: &NeatoState,
    mode: i32,
    model: i32,
) -> (Vec<VtxData>, usize) {
    let nodes = scope.nodes(g);
    // the ND_id map — the vtx_data rows carry the PER-COMPONENT ids (C's
    // `ND_id(vp)`, scan_graph_mode's creation-order assignment)
    let id_of: std::collections::BTreeMap<usize, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, &n)| (n, i))
        .collect();
    let nv = nodes.len();
    let have_len: bool;
    let have_wt: bool;
    if model != MODEL_SUBSET {
        have_len = g.attr_def(&[], AttrCat::Edge, "len").is_some();
        have_wt = g.attr_def(&[], AttrCat::Edge, "weight").is_some();
    } else {
        have_len = false;
        have_wt = false;
    }
    let have_dir = mode == MODE_HIER || mode == MODE_IPSEP;

    let mut pm: std::collections::BTreeMap<(i32, i32), usize> = std::collections::BTreeMap::new();
    let mut graph: Vec<VtxData> = Vec::with_capacity(nv);
    let mut ne = 0usize;
    for (i, &node_id) in nodes.iter().enumerate() {
        pm.clear();
        let mut row = VtxData::default();
        row.edges = vec![0];
        if have_len || have_dir {
            row.ewgts = Some(vec![0.0]);
        }
        if have_dir {
            row.edists = Some(vec![0]);
        }
        let mut j = 1usize;
        for ei in scope.edges_of(g, node_id) {
            let e = &g.edges[ei];
            if e.head == e.tail {
                continue; // ignore loops
            }
            let (ta, ha) = (
                *id_of.get(&e.tail).expect("edge endpoint in scope"),
                *id_of.get(&e.head).expect("edge endpoint in scope"),
            );
            let (mut a, mut b) = (ta as i32, ha as i32);
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            let idx = match pm.get(&(a, b)) {
                Some(seen) => *seen,
                None => {
                    pm.insert((a, b), j);
                    j
                }
            };
            let other = if e.tail == node_id { ha } else { ta };
            // ED_factor feeds ONLY the eweights rows (dead in this build:
            // the sole reader is DEBUG_COLA's dump, neatoinit.c:1017) — not
            // read on the solver path
            let dist = st.edge_dist.get(ei).copied().unwrap_or(1.0);
            if idx != j {
                // seen before: weight ADDS, length takes the MAX
                if have_wt {
                    // (no eweights rows: the engine's vtx_data carries
                    // ewgts only — MODEL weights are ewgts in this build's
                    // dense/sparse readers)
                    let _ = 0;
                }
                if have_len {
                    let w = row.ewgts.as_mut().expect("haveLen");
                    w[idx] = w[idx].max(dist as f32);
                }
            } else {
                ne += 1;
                j += 1;
                row.edges.push(other as i32);
                if have_len {
                    row.ewgts.as_mut().expect("haveLen").push(dist as f32);
                } else if have_dir {
                    row.ewgts.as_mut().expect("haveDir").push(1.0);
                }
                if have_dir {
                    let d = g.edges[ei].attrs.get("dir").unwrap_or("");
                    let tag = if d.starts_with("none") {
                        0i8
                    } else if node_id == e.head {
                        1i8
                    } else {
                        -1i8
                    };
                    row.edists.as_mut().expect("haveDir").push(tag);
                }
            }
        }
        row.edges[0] = i as i32;
        graph.push(row);
    }
    if have_dir {
        acyclic(&mut graph, mode); // neatoinit.c:884-886
    }
    ne /= 2;
    (graph, ne)
}

/// neatoinit.c:676-741 — `dfsCycle` + `acyclic`: break every cycle in the
/// directed sparse graph by reversing its back edges, in place.  `ND_mark`/
/// `ND_onstack` are two per-row flags here (the row index IS `ND_id`).  A
/// back edge `i -> j` becomes `x` at `i`'s slot and `-1` at `j`'s mirror
/// slot; `x` is +1 for `mode=hier` (a real in-edge) and -1 for
/// `mode=ipsep`, whose comment says the -1 at both ends stops an edge
/// constraint from being generated.
fn acyclic(graph: &mut [VtxData], mode: i32) {
    let n = graph.len();
    let mut mark = vec![false; n];
    let mut onstack = vec![false; n];
    for i in 0..n {
        if mark[i] {
            continue;
        }
        dfs_cycle(graph, i, mode, &mut mark, &mut onstack);
    }
}

/// neatoinit.c:676-705 — `dfsCycle` (the recursive walk `acyclic` drives).
fn dfs_cycle(graph: &mut [VtxData], i: usize, mode: i32, mark: &mut [bool], onstack: &mut [bool]) {
    let x: i8 = if mode == MODE_IPSEP { -1 } else { 1 };
    mark[i] = true;
    onstack[i] = true;
    let mut e = 1usize;
    while e < graph[i].edges.len() {
        // an in-edge cannot close a cycle (neatoinit.c:688)
        if graph[i].edists.as_ref().expect("haveDir")[e] == 1 {
            e += 1;
            continue;
        }
        let j = graph[i].edges[e] as usize;
        if onstack[j] {
            // back edge: reverse it
            graph[i].edists.as_mut().expect("haveDir")[e] = x;
            let f = (1..graph[j].edges.len())
                .find(|&f| graph[j].edges[f] as usize == i)
                .expect("dfsCycle: mirror edge");
            graph[j].edists.as_mut().expect("haveDir")[f] = -1;
        } else if !mark[j] {
            dfs_cycle(graph, j, mode, mark, onstack);
        }
        e += 1;
    }
    onstack[i] = false;
}
