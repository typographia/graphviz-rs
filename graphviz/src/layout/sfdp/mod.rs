//! The sfdp layout engine (M2 W8) — `lib/sfdpgen` behind the P25
//! [`LayoutEngine`](crate::layout::LayoutEngine) trait.  One Rust file per
//! C file: [`sparse`] = the `lib/sparse` slices (SparseMatrix.c + general.c)
//! sfdp alone drives, [`quadtree`] = QuadTree.c, [`multilevel`] =
//! Multilevel.c, [`spring_electrical`] = spring_electrical.c,
//! [`postprocess`] = post_process.c + sparse_solve.c, and this file =
//! sfdpinit.c (318 lines).  Everything else — setSeed, graphAdjustMode,
//! ccomps, the adjust family, the spline router, pack, the post pass — is
//! the LANDED shared stack consumed at sfdp's call shape, never a fork
//! (the AD-4 law); the neato engine's `geometry_stage`/`run_adjust`/
//! `scope_from_path`/`engine_node_shape` are reused verbatim.
//!
//! # The central contract: the always-on DEV-009 CONTINUE site
//!
//! `remove_overlap` is compiled to a stub in this HAVE_GTS-undef build
//! (lib/neatogen/overlap.c:588-616): a `static atomic_flag once` guards a
//! single `agerrorf("remove_overlap: Graphviz not built with triangulation
//! library\n")` (:606), and the body does NOTHING — every argument is
//! ignored, including the `label_sizes`/`ntry` short-circuits the real
//! body carries.  Every non-empty layout reaches it
//! (spring_electrical.c:1181), so every graph with >= 1 node exits rc 1
//! with that one stderr line AND complete output; the empty graph
//! (`agnnodes(g) == 0`, sfdpinit.c:232) skips the solver body and exits 0
//! (probed 2026-10-08, the P1/P2 shape).
//!
//! The once-scope is the PROCESS (oracle-probed: two graphs in one
//! invocation print the line once — the first graph's solver; the second
//! renders clean; rc 1), so the port's flag is a thread-local reset at
//! `cli::run` start — one invocation, one C process.  NOT engine-static,
//! NOT per-layout: a fresh process (or a fresh API invocation) fires it
//! again.  The stub is a CONTINUE record ([`Diagnostics::record_count_only`]
//! Err — the exit-code counter) plus the immediate stderr text at C's
//! raise point; layout continues and the render is complete.
//!
//! # Rankdir is INERT end to end
//!
//! sfdp registers with plugin flags 0 (gvlayout_neato_layout.c:115), so
//! `GD_flip = 0` — the same shape as fdp/twopi/circo; no rankdir surface
//! exists here (the W8 brief's non-scope note).
//!
//! `gvc::SfdpEngine` — the plugin object — stays in `gvc.rs` and calls
//! [`sfdp_layout`] across the module boundary (the nop precedent).

pub(crate) mod multilevel;
pub(crate) mod postprocess;
pub(crate) mod quadtree;
pub(crate) mod sparse;
pub(crate) mod spring_electrical;

use crate::cgraph::model::{AttrCat, Graph};
use crate::common::rng::{store_process_streams, take_process_streams, GlibcRand};
use crate::layout::neato::adjust::{self, AdjustData};
use crate::layout::neato::engine::{
    compute_bb_at, edge_key_map, geometry_stage, get_pack_mode_info, grow_bb_by_set_edge_labels,
    run_adjust, scope_from_key_map, scope_from_path, GeometryOutcome, NodeInit,
};
use crate::layout::neato::postproc::{self as neato_post, EdgePost, NodePost, PostState};
use crate::layout::neato::router::RouterTables;
use crate::layout::neato::state::{self, Scope, EDGETYPE_LINE};
use crate::layout::support::ccomps::{self, MarkStore};
use crate::layout::support::pack::{NodePackGraph, PackInfo};
use crate::layout::sfdp::sparse::Matrix;
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

use spring_electrical::Ctrl;

type Pt = (f64, f64);
/// const.h:142 — `CL_OFFSET`.
const CL_OFFSET: i32 = 8;

// ---------------------------------------------------------------------------
// the remove_overlap stub (overlap.c:588-616) — the once-per-process flag
// ---------------------------------------------------------------------------

thread_local! {
    /// `static atomic_flag once` (overlap.c:591) — process state, reset at
    /// `cli::run` start (one invocation = one C process).
    static OVERLAP_STUB_FIRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The process-start reset (the `reset_process_streams` precedent) — once
/// per CLI invocation.
pub fn reset_overlap_stub() {
    OVERLAP_STUB_FIRED.with(|f| f.set(false));
}

/// `remove_overlap` (overlap.c:588-616), the compiled stub: fire the error
/// ONCE per process, ignore every argument, do nothing.  CONTINUE class —
/// the layout finishes and the render is complete; the exit rides the
/// recorded Err level.
fn remove_overlap_stub(ctx: &mut LayoutCtx) {
    let fired = OVERLAP_STUB_FIRED.with(|f| f.replace(true));
    if !fired {
        // agerrorf (overlap.c:606) prints at raise time with the `Error: `
        // prefix; the count-only record drives the exit through the
        // recorded-error counter (DEV-009 CONTINUE).
        //
        // C has already printed every warning raised before this point —
        // the node init (`epsf_init`'s file warnings) runs before the
        // solver.  The port's channel is deferred to the CLI drain, so
        // flush it here first or the interleaving inverts (the failed-epsf
        // -Ksfdp leg: the warning must precede this line).
        ctx.diagnostics.flush_stderr_keep_level();
        crate::common::err_stderr(
            "remove_overlap: Graphviz not built with triangulation library\n",
        );
        ctx.diagnostics.record_count_only(DiagLevel::Err);
    }
}

// ---------------------------------------------------------------------------
// sfdpinit.c
// ---------------------------------------------------------------------------

/// `late_int` (utils.c:40-52) over the ROOT graph attributes — the exact
/// transcription: UNDECLARED → dflt; empty → dflt; no conversion or
/// rv > INT_MAX → dflt (NOT the min, NOT a clamp); rv < min → min.
fn late_int_attr(g: &Graph, name: &str, dflt: i32, min: i32) -> i32 {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return dflt;
    }
    let p = g.attr(&[], AttrCat::Graph, name).unwrap_or("");
    if p.is_empty() {
        return dflt;
    }
    match crate::common::strconv::c_strtol(p) {
        Some(rv) => {
            if rv > i32::MAX as i64 {
                return dflt;
            }
            if rv < min as i64 {
                return min;
            }
            rv as i32
        }
        None => dflt,
    }
}

/// `late_double` (utils.c:55-69) over the ROOT graph attributes.
fn late_double_attr(g: &Graph, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return dflt;
    }
    let p = g.attr(&[], AttrCat::Graph, name).unwrap_or("");
    if p.is_empty() {
        return dflt;
    }
    match crate::common::strconv::c_strtod(p) {
        Some((v, used)) if used >= 1 => {
            if v < min {
                min
            } else {
                v
            }
        }
        _ => dflt,
    }
}

/// `sfdp_init_graph` (sfdpinit.c:50-60): setEdgeType(EDGETYPE_LINE), the
/// `dimen`/`dim` reads (both FIND-ONLY, min 2), the MAXDIM clamp.  Returns
/// (Ndim, odim, edge_type).
fn sfdp_init_graph(g: &Graph) -> (usize, usize, u16) {
    // :54
    let edge_type = state::set_edge_type(g, EDGETYPE_LINE);
    // :55
    let outdim = late_int_attr(g, "dimen", 2, 2);
    // :56-57 — late_int(dim, outdim, 2), then the MAXDIM 10 clamp
    let ndim = late_int_attr(g, "dim", outdim, 2).min(state::MAXDIM as i32) as usize;
    // :58
    let odim = outdim.min(ndim as i32) as usize;
    (ndim, odim, edge_type)
}

/// `makeMatrix` (adjust.c:542-584) — the sfdp-only slice of adjust.c (the
/// clustmap precedent: the transcription lives with its only caller).
/// ND_id is the member index in creation order; `weight` parses through
/// sscanf's `%lf` (any successful conversion wins, else 1; FIND-ONLY via
/// the attr declaration).
fn make_matrix(
    g: &Graph,
    members: &[usize],
    out_edges: &[Vec<usize>],
) -> Matrix {
    let nnodes = members.len();
    let mut irn: Vec<i32> = Vec::new();
    let mut jcn: Vec<i32> = Vec::new();
    let mut val: Vec<f64> = Vec::new();
    // the row index of each member — the `position` scan hoisted out of the
    // edge loop (the members slice is immutable here, so the map is
    // value-identical to the per-edge scan it replaces)
    let row_of: std::collections::HashMap<usize, usize> =
        members.iter().enumerate().map(|(i, &m)| (m, i)).collect();
    // :557 — agfindedgeattr(g, "weight"): FIND-ONLY
    let weight_declared = g.attr_def(&[], AttrCat::Edge, "weight").is_some();
    for (row, _n) in members.iter().enumerate() {
        for &e in &out_edges[row] {
            irn.push(row as i32);
            let head = g.edges[e].head;
            jcn.push(
                *row_of
                    .get(&head)
                    .expect("a component edge's head is a member") as i32,
            );
            // :566-568 — sscanf("%lf") != 1 falls to 1
            let v = if weight_declared {
                let raw = g.edge_attr(&[], e, "weight").unwrap_or("");
                crate::common::strconv::c_strtod(raw)
                    .filter(|(_, used)| *used >= 1)
                    .map(|(v, _)| v)
                    .unwrap_or(1.0)
            } else {
                1.0
            };
            val.push(v);
        }
    }
    // :575-578 — from_coordinate_arrays, MATRIX_TYPE_REAL, sum-repeated
    Matrix::from_coordinate_arrays(&irn, &jcn, &val, nnodes, nnodes as i32)
}

/// `late_smooth` (sfdpinit.c:119-163) — digits gated <= SMOOTHING_SPRING
/// (4) in this build; the alpha names drop `rng`/`triangle`.
fn late_smooth(g: &Graph, dflt: i32) -> i32 {
    use spring_electrical::{
        SMOOTHING_NONE, SMOOTHING_SPRING, SMOOTHING_STRESS_MAJORIZATION_AVG_DIST,
        SMOOTHING_STRESS_MAJORIZATION_GRAPH_DIST, SMOOTHING_STRESS_MAJORIZATION_POWER_DIST,
    };
    let Some(s) = g.attr(&[], AttrCat::Graph, "smoothing") else {
        return dflt;
    };
    let b = s.as_bytes();
    if b.first().is_some_and(|c| c.is_ascii_digit()) {
        // atoi
        let v = crate::common::strconv::c_strtol(s).unwrap_or(0);
        if v <= SMOOTHING_SPRING as i64 {
            v as i32
        } else {
            dflt
        }
    } else if b.first().is_some_and(u8::is_ascii_alphabetic) {
        if s.eq_ignore_ascii_case("avg_dist") {
            SMOOTHING_STRESS_MAJORIZATION_AVG_DIST
        } else if s.eq_ignore_ascii_case("graph_dist") {
            SMOOTHING_STRESS_MAJORIZATION_GRAPH_DIST
        } else if s.eq_ignore_ascii_case("none") {
            SMOOTHING_NONE
        } else if s.eq_ignore_ascii_case("power_dist") {
            SMOOTHING_STRESS_MAJORIZATION_POWER_DIST
        } else if s.eq_ignore_ascii_case("spring") {
            SMOOTHING_SPRING
        } else {
            dflt
        }
    } else {
        dflt
    }
}

/// `late_quadtree_scheme` (sfdpinit.c:165-194) — digits gated
/// [NONE..FAST]; the names none/false, normal/true/yes, fast.
fn late_quadtree_scheme(g: &Graph, dflt: i32) -> i32 {
    use spring_electrical::{QUAD_TREE_FAST, QUAD_TREE_NONE, QUAD_TREE_NORMAL};
    let Some(s) = g.attr(&[], AttrCat::Graph, "quadtree") else {
        return dflt;
    };
    let b = s.as_bytes();
    if b.first().is_some_and(|c| c.is_ascii_digit()) {
        let v = crate::common::strconv::c_strtol(s).unwrap_or(0);
        if v <= QUAD_TREE_FAST as i64 && v >= QUAD_TREE_NONE as i64 {
            v as i32
        } else {
            dflt
        }
    } else if b.first().is_some_and(u8::is_ascii_alphabetic) {
        if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("false") {
            QUAD_TREE_NONE
        } else if s.eq_ignore_ascii_case("normal")
            || s.eq_ignore_ascii_case("true")
            || s.eq_ignore_ascii_case("yes")
        {
            QUAD_TREE_NORMAL
        } else if s.eq_ignore_ascii_case("fast") {
            QUAD_TREE_FAST
        } else {
            dflt
        }
    } else {
        dflt
    }
}

/// `tuneControl` (sfdpinit.c:200-224), IN ORDER.  The setSeed call is the
/// landed neato scanner with sfdp's seed default: C writes `*seedp` only
/// when a `start` attr resolved a numeric/clock seed, so the write is
/// gated on the attribute's presence (the landed helper returns 1 for the
/// no-write exits, which would clobber sfdp's 123).
fn tune_control(g: &mut Graph, ctrl: &mut Ctrl, ctx: &mut LayoutCtx) {
    // :204-209 — seed = ctrl->random_seed; setSeed(g, INIT_RANDOM, &seed)
    let mut seed = ctrl.random_seed as i64;
    let has_start = g
        .attr(&[], AttrCat::Graph, "start")
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let (init, seed_resolved, _time_seeded) =
        crate::layout::neato::engine::set_seed(g, state::InitKind::Random);
    if init == state::InitKind::Random && has_start {
        seed = seed_resolved;
    }
    if init != state::InitKind::Random {
        // :206-207
        ctx.diagnostics
            .record(DiagLevel::Warn, "sfdp only supports start=random\n".to_string());
    }
    ctrl.random_seed = seed as i32;

    // :210
    ctrl.k = late_double_attr(g, "K", -1.0, 0.0);
    // :211 — p = -1.0 * late_double(repulsiveforce, -AUTOP, 0.0): the
    // default resolves to +AUTOP, which the solver's `p >= 0` flip sees
    ctrl.p =
        -1.0 * late_double_attr(g, "repulsiveforce", -spring_electrical::AUTOP, 0.0);
    // :212
    ctrl.multilevels = late_int_attr(g, "levels", i32::MAX, 0);
    // :213
    ctrl.smoothing = late_smooth(g, spring_electrical::SMOOTHING_NONE);
    // :214 — NORMAL overrides control_new's HYBRID
    ctrl.tscheme = late_quadtree_scheme(g, spring_electrical::QUAD_TREE_NORMAL);
    // :216 — mapbool(agget("beautify"))
    ctrl.beautify_leaves =
        crate::common::map_bool(g.attr(&[], AttrCat::Graph, "beautify").unwrap_or(""));
    // :217 — mapBool(agget("overlap_shrink"), true)
    ctrl.do_shrinking = map_bool_dflt(
        g.attr(&[], AttrCat::Graph, "overlap_shrink").unwrap_or(""),
        true,
    );
    // :218 — min -DBL_MAX: the clamp can never fire
    ctrl.rotation = late_double_attr(g, "rotation", 0.0, f64::MIN);
    // :219-223
    ctrl.edge_labeling_scheme = late_int_attr(g, "label_scheme", 0, 0);
    if ctrl.edge_labeling_scheme > 4 {
        ctx.diagnostics.record(
            DiagLevel::Warn,
            format!("label_scheme = {} > 4 : ignoring\n", ctrl.edge_labeling_scheme),
        );
        ctrl.edge_labeling_scheme = 0;
    }
}

/// `mapBool` (utils.c:325-339) — the exact-default reader with the
/// caller's default (the adjust.rs transcription's spelling; that copy is
/// private to adjust.rs and this is sfdp's only read).
fn map_bool_dflt(p: &str, dflt: bool) -> bool {
    if p.is_empty() {
        return dflt;
    }
    if p.eq_ignore_ascii_case("false") || p.eq_ignore_ascii_case("no") {
        return false;
    }
    if p.eq_ignore_ascii_case("true") || p.eq_ignore_ascii_case("yes") {
        return true;
    }
    if p.as_bytes()[0].is_ascii_digit() {
        let digits = &p[..p.bytes().take_while(u8::is_ascii_digit).count()];
        return digits.parse::<i64>().map(|v| v != 0).unwrap_or(true);
    }
    dflt
}

/// One layout unit's solve (sfdpinit.c:85-117's core): makeMatrix →
/// (getSizes never — overlap < 0) → getPos (the all-zero array; see
/// `get_pos_zeros`) → the multilevel solve → the ND_pos writeback.
fn sfdp_layout_scoped(
    g: &mut Graph,
    scope: &Scope,
    ctrl: &mut Ctrl,
    ndim: usize,
    pos: &mut [Vec<f64>],
    rand: &mut GlibcRand,
    ctx: &mut LayoutCtx,
) {
    let members = scope.nodes(g);
    let n = members.len();
    // :92 — makeMatrix (ND_id = the member index in creation order).
    // The adjacency is bucketed ONCE (the T9-C1 cache class): `out_edges`
    // scans the whole root-edge arena per node — O(N·E) — so the rows are
    // precomputed here instead.  By construction each row equals
    // `scope.out_edges(g, n)`: the same root_edges filtered to `tail ==
    // n` in arena order, stable-sorted by (head, edge index) — the exact
    // key list `out_edges` sorts on.
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    let row_of: std::collections::HashMap<usize, usize> =
        members.iter().enumerate().map(|(i, &m)| (m, i)).collect();
    for &e in &scope.root_edges {
        let tail = g.edges[e].tail;
        if let Some(&row) = row_of.get(&tail) {
            out_edges[row].push(e);
        }
    }
    for row in out_edges.iter_mut() {
        row.sort_unstable_by_key(|&e| (g.edges[e].head, e));
    }
    let a = make_matrix(g, &members, &out_edges);
    // :94-101 — getSizes is dead-by-build (ctrl.overlap always -1)
    // :102 — getPos: the calloc'd zero array.  The copy loop is gated on
    // hasPos(n) = ND_pinned > 0, and ND_pinned is set ONLY by user_pos
    // (neatoinit.c:75) whose only caller is the neato engine's init — no
    // sfdp node ever has a pin, so nothing is ever copied (the P11 probe's
    // "pinned node lands at the solver position" holds by this route).
    let mut x = vec![0.0f64; ndim * n];
    // :104 — the solver
    let mut flag = 0i32;
    spring_electrical::multilevel_spring_electrical_embedding(
        ndim, &a, ctrl, &mut x, &mut flag, rand, ctx,
    );
    // :106-111 — the ND_pos writeback, all Ndim components
    for (i, &node) in members.iter().enumerate() {
        for k in 0..ndim {
            pos[node][k] = x[ndim * i + k];
        }
    }
}

/// `sfdp_layout` (sfdpinit.c:226-295) — the engine entry behind
/// [`LayoutEngine`](crate::layout::LayoutEngine).
#[allow(clippy::too_many_lines)]
pub fn sfdp_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // graph_init's Concentrate slice (input.c:700-701) — the post pass's
    // lost-edge gate reads it (the twopi twin).
    ctx.concentrate =
        crate::common::map_bool(g.attr(&[], AttrCat::Graph, "concentrate").unwrap_or(""));
    // graph_init's do_graph_label slice (input.c:709) — before the engine
    // (the twopi/fdp twin); the record transfers to the post state below.
    let root_label = {
        let mut st = PostState {
            graphs: vec![neato_post::GraphPost::default()],
            ..PostState::default()
        };
        let mut sink: neato_post::DiagSink = Vec::new();
        neato_post::do_graph_label(g, &mut st, &mut sink);
        for (level, text) in sink {
            if text.is_empty() {
                ctx.diagnostics.record_count_only(level);
            } else {
                // C's agwarningf prints AT RAISE TIME (agerror.c:86-125).
                // The sink keeps only the level: the reference's abort path
                // (splines.c:1277) still shows the warning that preceded it.
                match level {
                    DiagLevel::Warn => crate::common::warn_stderr(&text),
                    DiagLevel::Err => crate::common::err_stderr(&text),
                    DiagLevel::Raw => crate::common::raw_stderr(&text),
                }
                ctx.diagnostics.record_count_only(level);
            }
        }
        (st.graphs[0].label.clone(), st.graphs[0].label_pos, st.has_labels)
    };

    // :229 — sfdp_init_graph
    let (ndim, _odim, edge_type) = sfdp_init_graph(g);
    g.layout.ndim = ndim;
    // :59 — sfdp_init_node_edge: the common_init_node/common_init_edge
    // slice (the shape tables), then the edge walk's four label records,
    // `GD_has_labels` bits and `chkPort` warnings (sfdpinit.c:42-44's
    // `sfdp_init_edge` → `common_init_edge`)
    let mut tables = RouterTables::build(g, &mut ctx.diagnostics);
    tables.init_edge_records(g, &mut ctx.diagnostics);
    let n_total = g.iter_nodes().count();
    // ND_pos per node — neato_init_node's calloc zeros, inches
    let mut pos: Vec<Vec<f64>> = vec![vec![0.0; ndim.max(2)]; n_total];

    // :230 — doAdjust = Ndim == 2
    let do_adjust = ndim == 2;

    // the process streams: sfdp consumes the rand() stream (the R4
    // pre-srand shuffle + the srand(123) solver reseeds); drand48 is never
    // touched — taken and stored back unchanged (the fdp shape)
    let (drand48, mut rand) = take_process_streams();

    // :232 — THE EMPTY-GRAPH GUARD: zero nodes skips the whole solver
    // body; dotneato_postprocess still runs (P2: rc 0, no stub line)
    let non_empty = g.iter_nodes().next().is_some();

    let mut outcomes: Vec<GeometryOutcome> = Vec::new();
    let mut coords: Vec<Pt> = vec![(0.0, 0.0); n_total];

    if non_empty {
        // :237 — spring_electrical_control_new
        let mut ctrl = spring_electrical::ctrl_new();
        // :239 — tuneControl
        tune_control(g, &mut ctrl, ctx);
        // :243 — graphAdjustMode(g, &am, 0) — the GTS arm (:241 "prism0")
        // is compiled out; dflt NULL resolves AM_NONE absent `overlap`
        let mut sink: Vec<(DiagLevel, String)> = Vec::new();
        let am: AdjustData = adjust::graph_adjust_mode(
            g.attr(&[], AttrCat::Graph, "overlap").filter(|v| !v.is_empty()),
            None,
            &mut sink,
        );
        for (level, text) in sink {
            if text.is_empty() {
                ctx.diagnostics.record_count_only(level);
            } else {
                // C's agwarningf prints AT RAISE TIME (agerror.c:86-125).
                // The sink keeps only the level: the reference's abort path
                // (splines.c:1277) still shows the warning that preceded it.
                match level {
                    DiagLevel::Warn => crate::common::warn_stderr(&text),
                    DiagLevel::Err => crate::common::err_stderr(&text),
                    DiagLevel::Raw => crate::common::raw_stderr(&text),
                }
                ctx.diagnostics.record_count_only(level);
            }
        }
        // :246-247 — pad = PS2INCH(DFLT_MARGIN); consumed only by the dead
        // prism arm and the (dead) getSizes call — carried for the shape
        let _pad: Pt = (
            adjust::DFLT_MARGIN / crate::common::shape::POINTS_PER_INCH as f64,
            adjust::DFLT_MARGIN / crate::common::shape::POINTS_PER_INCH as f64,
        );
        // :249-262 — the AM_PRISM branch is DEAD in this build (the parser
        // rebinds prism to AM_VOR, adjust.c:822-830; the fdpAdjust body is
        // GTS-gated out); :261's ctrl.overlap = -1 is the ONLY arm.
        ctrl.overlap = -1;
        // :264 — `if (Verbose) spring_electrical_control_print(ctrl)` —
        // the unported Verbose channel (the W5 ruling-5 class).

        // :268 — ccomps(g, &ncc, 0) — no prefix
        let mut marks = MarkStore::new();
        let comps = ccomps::ccomps(g, &[], None, &mut marks);
        let ncc = comps.len();

        if ncc <= 1 {
            // :270-274 — the single-component path
            let scope = Scope::root(g);
            sfdp_layout_scoped(g, &scope, &mut ctrl, ndim, &mut pos, &mut rand, ctx);
            if do_adjust {
                adjust_unit(g, &scope, &am, &mut pos, &tables, ctx)?;
            }
            let mut nodeinit = NodeInit { pos, z: Vec::new(), pins: Vec::new() };
            let outcome = geometry_stage(
                g,
                &scope,
                &mut tables,
                &mut coords,
                false,
                edge_type,
                &mut nodeinit,
                &mut ctx.diagnostics,
            )?;
            outcomes.push(outcome);
        } else {
            // :274-287 — the multi-component path
            let mut pinfo = PackInfo::default();
            // :275 — getPackInfo(g, l_node, CL_OFFSET, &pinfo): the margin
            // from getPack(g, CL_OFFSET, CL_OFFSET), then the mode read
            pinfo.margin = get_pack_sfdp(g, CL_OFFSET) as u32;
            let _pmode = get_pack_mode_info(g, &mut pinfo);
            pinfo.do_splines = true; // :276
            for cc in &comps {
                let members = {
                    let mut m = cc.members.clone();
                    m.sort_unstable();
                    m
                };
                // :280 — graphviz_node_induce(sg, NULL)
                ccomps::node_induce(g, &cc.path, &members, None);
                let scope = scope_from_path(g, &cc.path);
                // :282
                sfdp_layout_scoped(g, &scope, &mut ctrl, ndim, &mut pos, &mut rand, ctx);
                // :283
                if do_adjust {
                    adjust_unit(g, &scope, &am, &mut pos, &tables, ctx)?;
                }
                // :284 — setEdgeType(sg, EDGETYPE_LINE) — the second store
                let _ = state::set_edge_type(g, EDGETYPE_LINE);
                // :285
                let mut nodeinit = NodeInit { pos: pos.clone(), z: Vec::new(), pins: Vec::new() };
                let outcome = geometry_stage(
                    g,
                    &scope,
                    &mut tables,
                    &mut coords,
                    false,
                    edge_type,
                    &mut nodeinit,
                    &mut ctx.diagnostics,
                )?;
                outcomes.push(outcome);
            }
            // :287 — packSubgraphs(ncc, ccs, g, &pinfo) = packGraphs plus
            // the root compute_bb (pack.c:1107-1126; no clusters here)
            pack_subgraphs(g, &comps, &tables, &mut coords, &mut pinfo, &mut outcomes);
        }
        // :288-291 — agdelete(g, ccs[i]) per component (engine-created:
        // net-zero canon); the descending removal keeps earlier paths
        // positionally stable (the twopi precedent)
        let mut cc_ixs: Vec<usize> = comps.iter().map(|c| c.path[0]).collect();
        cc_ixs.sort_unstable();
        for i in cc_ixs.into_iter().rev() {
            g.subgraphs.remove(i);
        }
    }

    // the rand stream continues across the graphs of one invocation,
    // exactly like C's process global
    store_process_streams(&drand48, &rand);

    // :294 — dotneato_postprocess(g) = gv_postprocess(g, 1): ALWAYS, on
    // the empty graph too
    let merged = merge_outcomes(g, &outcomes);
    build_post_and_attach(g, ctx, merged, edge_type, &tables, &coords, root_label)?;
    Ok(())
}

/// `getPack(g, CL_OFFSET, CL_OFFSET)` (pack.c:1269-1282) — the margin read
/// getPackInfo makes (:1286).
fn get_pack_sfdp(g: &Graph, dflt: i32) -> i32 {
    let Some(p) = g.attr(&[], AttrCat::Graph, "pack") else {
        return dflt;
    };
    crate::layout::support::pack::get_pack_from_attr(Some(p), dflt, dflt)
}

/// `removeOverlapWith(sg, &am)` — the landed adjust family over the unit's
/// nodes (the neato run_adjust shape over sfdp's position table).
fn adjust_unit(
    g: &Graph,
    scope: &Scope,
    am: &AdjustData,
    pos: &mut [Vec<f64>],
    tables: &RouterTables,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let nlist = scope.nodes(g);
    let mut pos_by_id: Vec<Vec<f64>> = nlist.iter().map(|&n| pos[n].clone()).collect();
    let st = state::NeatoState::default();
    run_adjust(g, scope, &st, am, &mut pos_by_id, &nlist, ctx, tables)?;
    for (i, &n) in nlist.iter().enumerate() {
        pos[n][0] = pos_by_id[i][0];
        pos[n][1] = pos_by_id[i][1];
    }
    Ok(())
}

/// `packSubgraphs`' body (pack.c:1107-1126): the polyomino pack over the
/// per-component node boxes + raw spline points (genPoly's node arm),
/// then shiftGraphs, then the root's compute_bb — the neato pack_path's
/// inline shape over sfdp's tables.
fn pack_subgraphs(
    g: &Graph,
    comps: &[ccomps::Component],
    tables: &RouterTables,
    coords: &mut [Pt],
    pinfo: &mut PackInfo,
    outcomes: &mut [GeometryOutcome],
) {
    // the (tail, head, key) identity table, built ONCE for the pack pass
    // (each scope_from_path rebuilt it over every root edge)
    let by_key = edge_key_map(g);
    // the merged spline table (the components partition the root's edges)
    let mut merged: Vec<Option<crate::cgraph::model::Spline>> =
        (0..g.edges.len()).map(|_| None).collect();
    for outcome in outcomes.iter() {
        for (ei, spl) in outcome.splines.iter().enumerate() {
            if ei < merged.len() && merged[ei].is_none() {
                merged[ei] = spl.clone();
            }
        }
    }
    let mut packs: Vec<NodePackGraph> = Vec::with_capacity(comps.len());
    for (ci, comp) in comps.iter().enumerate() {
        let scope = scope_from_key_map(g, &comp.path, &by_key);
        let c_nodes = scope.nodes(g);
        let mut nodes = Vec::with_capacity(c_nodes.len());
        let mut out_edges = Vec::with_capacity(c_nodes.len());
        for &n in &c_nodes {
            let info = &tables.nodes[n];
            nodes.push((coords[n], info.lw + info.rw, info.ht));
            let mut oe = Vec::new();
            for ei in scope.out_edges(g, n) {
                let head = g.edges[ei].head;
                oe.push((merged[ei].clone(), coords[head]));
            }
            out_edges.push(oe);
        }
        // the component bb (pack.c:801-824's per-graph compute_bb — node
        // boxes plus every RAW ED_spl list point)
        let bb: Pt2 = if c_nodes.is_empty() {
            ((0.0, 0.0), (0.0, 0.0))
        } else {
            let mut bb = compute_bb_at(&c_nodes, tables, coords);
            for spl in outcomes[ci].splines.iter().flatten() {
                for bez in &spl.list {
                    for p in &bez.list {
                        bb.0 .0 = bb.0 .0.min(p.0);
                        bb.0 .1 = bb.0 .1.min(p.1);
                        bb.1 .0 = bb.1 .0.max(p.0);
                        bb.1 .1 = bb.1 .1.max(p.1);
                    }
                }
            }
            // the SET ED_label/head/tail members' addLabelBB
            // (utils.c:669-682)
            for ei in 0..outcomes[ci].label_pos.len() {
                grow_bb_by_set_edge_labels(tables, &outcomes[ci], ei, &mut bb);
            }
            bb
        };
        packs.push(NodePackGraph { bb, nodes, out_edges });
    }
    if let Some(places) = crate::layout::support::pack::poly_graphs_nodes(&mut packs, pinfo) {
        // shiftGraphs (pack.c:1049-1075): the coords, the splines and the
        // SET label records shift by the placement
        for (ci, (comp, place)) in comps.iter().zip(places.iter()).enumerate() {
            let scope = scope_from_key_map(g, &comp.path, &by_key);
            let members = scope.nodes(g);
            let member_set: std::collections::HashSet<usize> = members.iter().copied().collect();
            for &n in &members {
                coords[n].0 += place.0;
                coords[n].1 += place.1;
            }
            for (ei, e) in g.edges.iter().enumerate() {
                if member_set.contains(&e.tail) || member_set.contains(&e.head) {
                    // pack.c:974-982 shifts every EXISTING record, set or
                    // not: an exterior label still at (0,0) ends at -place
                    // and -Tplain prints that raw pos
                    let o = &mut outcomes[ci];
                    for (row, name) in [
                        (&mut o.label_pos, "label"),
                        (&mut o.head_label_pos, "headlabel"),
                        (&mut o.tail_label_pos, "taillabel"),
                    ] {
                        if row[ei].is_none()
                            && crate::layout::support::nodeinit::edge_has_label_record(
                                g, ei, name,
                            )
                        {
                            row[ei] = Some((0.0, 0.0));
                        }
                        if let Some(p) = row[ei].as_mut() {
                            p.0 += place.0;
                            p.1 += place.1;
                        }
                    }
                    if let Some(sp) = &mut merged[ei] {
                        for bez in &mut sp.list {
                            bez.list = bez
                                .list
                                .iter()
                                .map(|p| (p.0 + place.0, p.1 + place.1))
                                .collect();
                            bez.sp.0 += place.0;
                            bez.sp.1 += place.1;
                            bez.ep.0 += place.0;
                            bez.ep.1 += place.1;
                        }
                    }
                }
            }
        }
    }
    // :1109-1126 — packGraphs' tail: compute_bb(root) over the packed
    // geometry (node boxes + every raw spline point), REPLACING the
    // outcome bbs — outcome[0] carries the root's post-pack state (the
    // merge in build_post_and_attach reads exactly these)
    let node_hw: Vec<(f64, f64)> = (0..coords.len())
        .map(|n| {
            let info = &tables.nodes[n];
            (info.lw + info.rw, info.ht)
        })
        .collect();
    let mut packed_bb =
        // sfdp never deletes a node, so the live mask stays empty (all live)
        crate::layout::neato::engine::compute_bb_engine(coords, &node_hw, &merged, &[], &[]);
    for o in outcomes.iter() {
        for ei in 0..o.label_pos.len() {
            grow_bb_by_set_edge_labels(tables, o, ei, &mut packed_bb);
        }
    }
    let first = outcomes.first_mut();
    if let Some(o) = first {
        o.splines = merged;
        o.bb = packed_bb;
    }
    for o in outcomes.iter_mut().skip(1) {
        o.splines = Vec::new();
        o.bb = packed_bb;
    }
}

type Pt2 = ((f64, f64), (f64, f64));

/// The outcome merge (the neato postprocess merge's shape): one
/// root-edge-indexed spline table plus the label rows and the merged bb.
fn merge_outcomes(g: &Graph, outcomes: &[GeometryOutcome]) -> Merged {
    let n_edges = g.edges.len();
    let mut splines: Vec<Option<crate::cgraph::model::Spline>> =
        (0..n_edges).map(|_| None).collect();
    let mut head_label_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut tail_label_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut head_label_set = vec![false; n_edges];
    let mut tail_label_set = vec![false; n_edges];
    let mut label_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut label_set = vec![false; n_edges];
    let mut bb: Pt2 = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for outcome in outcomes {
        for (ei, spl) in outcome.splines.iter().enumerate() {
            if ei < splines.len() && splines[ei].is_none() {
                splines[ei] = spl.clone();
            }
        }
        for (ei, pos) in outcome.head_label_pos.iter().enumerate() {
            if ei < head_label_pos.len() && head_label_pos[ei].is_none() {
                head_label_pos[ei] = *pos;
                head_label_set[ei] = outcome.head_label_set[ei];
            }
        }
        for (ei, pos) in outcome.tail_label_pos.iter().enumerate() {
            if ei < tail_label_pos.len() && tail_label_pos[ei].is_none() {
                tail_label_pos[ei] = *pos;
                tail_label_set[ei] = outcome.tail_label_set[ei];
            }
        }
        for (ei, pos) in outcome.label_pos.iter().enumerate() {
            if ei < label_pos.len() && label_pos[ei].is_none() {
                label_pos[ei] = *pos;
                label_set[ei] = outcome.label_set[ei];
            }
        }
        bb.0 .0 = bb.0 .0.min(outcome.bb.0 .0);
        bb.0 .1 = bb.0 .1.min(outcome.bb.0 .1);
        bb.1 .0 = bb.1 .0.max(outcome.bb.1 .0);
        bb.1 .1 = bb.1 .1.max(outcome.bb.1 .1);
    }
    if bb.1 .0 < bb.0 .0 {
        bb = ((0.0, 0.0), (0.0, 0.0));
    }
    Merged {
        splines,
        head_label_pos,
        tail_label_pos,
        head_label_set,
        tail_label_set,
        label_pos,
        label_set,
        bb,
    }
}

/// The merged emit rows (see [`merge_outcomes`]).
struct Merged {
    splines: Vec<Option<crate::cgraph::model::Spline>>,
    head_label_pos: Vec<Option<Pt>>,
    tail_label_pos: Vec<Option<Pt>>,
    head_label_set: Vec<bool>,
    tail_label_set: Vec<bool>,
    label_pos: Vec<Option<Pt>>,
    label_set: Vec<bool>,
    bb: Pt2,
}

/// `gv_postprocess(g, 1)` + the emit attach (the twopi/neato twin: the
/// PostState build over the engine's tables, then the renderers' rows).
fn build_post_and_attach(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    merged: Merged,
    edge_type: u16,
    tables: &RouterTables,
    coords: &[Pt],
    root_label: (Option<neato_post::LabelPost>, u8, u8),
) -> Result<(), LayoutFailure> {
    let n_nodes = g.iter_nodes().count();
    let n_edges = g.edges.len();
    let mut st_has_labels = g.layout.has_labels | root_label.2;
    if tables.nodes.iter().any(|n| n.xlabel.is_some()) {
        st_has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
    }
    let nodes: Vec<NodePost> = (0..n_nodes)
        .map(|id| NodePost {
            coord: coords.get(id).copied().unwrap_or((0.0, 0.0)),
            // ND_xlabel (utils.c:443-447): the record common_init_node built
            xlabel: tables.nodes[id].xlabel.as_ref().map(|xl| neato_post::LabelPost {
                text: xl.text.clone(),
                pos: (0.0, 0.0),
                dimen: xl.dimen,
                set: false,
            }),
            width_in: tables.nodes[id].dims.width,
            height_in: tables.nodes[id].dims.height,
        })
        .collect();
    let edges: Vec<EdgePost> = (0..n_edges)
        .map(|i| {
            let e = &g.edges[i];
            // `common_init_edge`'s four label records, built ONCE at init
            // (`tables.init_edge_records`) — the html errors printed there
            let rec = &tables.edge_labels[i];
            st_has_labels |= rec.bits;
            let mut ep = EdgePost {
                spl: merged.splines[i].as_ref().map(|s| s.list.clone()),
                tail_name: g.node(e.tail).name.clone(),
                head_name: g.node(e.head).name.clone(),
                tail_node: e.tail,
                head_node: e.head,
                ..EdgePost::default()
            };
            if let Some(l) = &rec.label {
                // the record's pos is a plain point (pack.c:974-982 shifts
                // it whether or not it is set); `set` is the separate
                // placement flag addXLabels reads
                let (pos, set) = match merged.label_pos.get(i).copied().flatten() {
                    Some(p) => (p, merged.label_set[i]),
                    None => ((0.0, 0.0), false),
                };
                ep.label = Some(neato_post::LabelPost {
                    text: l.text.clone(),
                    pos,
                    dimen: l.dimen,
                    set,
                });
            }
            if let Some(xl) = &rec.xlabel {
                ep.xlabel = Some(neato_post::LabelPost {
                    text: xl.text.clone(),
                    pos: (0.0, 0.0),
                    dimen: xl.dimen,
                    set: false,
                });
            }
            // the {head,tail}label records: `makePortLabels` placed them only
            // under labelangle/labeldistance; otherwise addXLabels places
            // them at the edge's endpoints
            if let Some(h) = &rec.head {
                let (pos, set) = match merged.head_label_pos.get(i).copied().flatten() {
                    Some(p) => (p, merged.head_label_set[i]),
                    None => ((0.0, 0.0), false),
                };
                ep.head_label = Some(neato_post::LabelPost {
                    text: h.text.clone(),
                    pos,
                    dimen: h.dimen,
                    set,
                });
            }
            if let Some(t) = &rec.tail {
                let (pos, set) = match merged.tail_label_pos.get(i).copied().flatten() {
                    Some(p) => (p, merged.tail_label_set[i]),
                    None => ((0.0, 0.0), false),
                };
                ep.tail_label = Some(neato_post::LabelPost {
                    text: t.text.clone(),
                    pos,
                    dimen: t.dimen,
                    set,
                });
            }
            ep
        })
        .collect();
    let mut st = PostState {
        live: Vec::new(), // sfdp never deletes a node
        graphs: vec![neato_post::GraphPost {
            children: Vec::new(),
            bb: merged.bb,
            label: root_label.0,
            label_pos: root_label.1,
            border: [(0.0, 0.0); 4],
        }],
        nodes,
        edges,
        // flags 0 ⇒ GD_flip = 0 ⇒ the rankdir-INERT engine (P13's shape)
        rankdir: 0,
        state_gvsplines: true,
        concentrate: ctx.concentrate,
        et: edge_type,
        has_labels: st_has_labels,
        edge_labels_done: false,
        force: {
            if g.attr_def(&[], AttrCat::Graph, "forcelabels").is_none() {
                true
            } else {
                crate::common::map_bool(
                    g.attr(&[], AttrCat::Graph, "forcelabels").unwrap_or_default(),
                )
            }
        },
    };
    // the GD_has_labels HEAD/TAIL bits ride the RECORDS' existence
    // (utils.c:537-548), folded by `init_edge_records` into the rows above
    let mut sink: neato_post::DiagSink = Vec::new();
    // :294 — dotneato_postprocess = gv_postprocess(g, 1)
    neato_post::gv_postprocess(&mut sink, &mut st, true);
    for (level, text) in sink {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }

    // ---- the attach (the twopi attach_rows twin) ----
    g.layout.pos = vec![None; n_nodes];
    g.layout.node_geom = vec![None; n_nodes];
    g.layout.polygon = vec![None; n_nodes];
    g.layout.node_xlabel_pos = vec![None; n_nodes];
    g.layout.record_rects = vec![None; n_nodes];
    g.layout.splines = vec![None; n_edges];
    g.layout.edge_label_pos = vec![None; n_edges];
    g.layout.head_label_pos = vec![None; n_edges];
    g.layout.tail_label_pos = vec![None; n_edges];
    g.layout.edge_label_set = vec![false; n_edges];
    g.layout.head_label_set = vec![false; n_edges];
    g.layout.tail_label_set = vec![false; n_edges];
    g.layout.edge_xlabel_pos = vec![None; n_edges];
    g.layout.bb = st.graphs[0].bb;
    g.layout.has_labels = st.has_labels;
    if let Some(l) = &st.graphs[0].label {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    // no GD_clust: sfdp registers no clusters (the twopi probed absence)
    for i in 0..n_edges {
        g.layout.splines[i] = st.edges[i].spl.as_ref().map(|list| crate::cgraph::model::Spline {
            list: list.clone(),
            bb: st.graphs[0].bb,
        });
        g.layout.edge_label_pos[i] = st.edges[i].label.as_ref().map(|l| l.pos);
        // output.c:387-396: `head_lp`/`tail_lp` from the RECORD's pos after
        // `gv_postprocess` (makePortLabels' placed point or addXLabels'
        // endpoint placement, mapped by the translate)
        g.layout.head_label_pos[i] = st.edges[i].head_label.as_ref().map(|l| l.pos);
        g.layout.tail_label_pos[i] = st.edges[i].tail_label.as_ref().map(|l| l.pos);
        g.layout.edge_label_set[i] = st.edges[i].label.as_ref().is_some_and(|l| l.set);
        g.layout.head_label_set[i] = st.edges[i].head_label.as_ref().is_some_and(|l| l.set);
        g.layout.tail_label_set[i] = st.edges[i].tail_label.as_ref().is_some_and(|l| l.set);
        g.layout.edge_xlabel_pos[i] = st.edges[i]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
    }
    for id in 0..n_nodes {
        let coord = st.nodes[id].coord;
        g.layout.pos[id] = Some(coord);
        g.layout.node_xlabel_pos[id] = st.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
        let info = &tables.nodes[id];
        let (lw, rw, ht) = (info.lw, info.rw, info.ht);
        g.layout.node_geom[id] = Some(crate::cgraph::model::NodeGeom {
            bb: ((coord.0 - lw, coord.1 - ht / 2.0), (coord.0 + rw, coord.1 + ht / 2.0)),
            ht,
            lw,
            rw,
        });
        // the `rects`/`vertices` attach inputs — the neato postprocess
        // block (engine.rs:2040-2074): the record leaf boxes node-relative
        // (output.c:213-224), the polygon row only under a DECLARED
        // `vertices` (output.c:320)
        if let Some(root) = &info.record {
            let mut leaves: Vec<crate::cgraph::model::Boxf> = Vec::new();
            fn collect(f: &crate::common::shape::Field, out: &mut Vec<crate::cgraph::model::Boxf>) {
                if f.n_flds == 0 {
                    out.push(f.b);
                }
                for i in 0..f.n_flds {
                    collect(&f.fld[i], out);
                }
            }
            collect(root, &mut leaves);
            g.layout.record_rects[id] = Some(leaves);
        } else if g.attr_def(&[], AttrCat::Node, "vertices").is_some() {
            if let Some(pi) = &info.poly {
                let width = crate::common::shape::text::late_double_node(
                    g, id, "width", crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g, id, "height", crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                    vertices: pi.vertices.clone(),
                    sides: pi.sides,
                    width,
                    height,
                });
            }
        }
    }
    Ok(())
}
