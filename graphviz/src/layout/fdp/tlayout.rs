//! tlayout.c — the point-node force phase: the parameter block
//! (`parms_t` :58-94, a FILE static the port keeps on [`super::Fdp`]),
//! `fdp_initParams` (:153-188 — the K family + setSeed + the dead
//! start=self store), `init_params` (:115-150 — the T0 recompute and the
//! loop split), the force vocabulary (`doRep` :190-211 with the rand()
//! coincidence jitter, `applyRep`, `applyAttr` :286-309, `updatePos`
//! :311-354), the two pair enumerations (`gAdjust` :358-381 over the
//! grid, `adjust` :383-406 all-pairs), `initPositions` (:413-567 — the
//! srand48 seeding, the ellipse boundary, the 0.98/0.9 quirk) and
//! `fdp_tLayout` (:573-601).

use super::grid::Grid;
use super::layout::{DerivedGraph, XParams};
use super::{Fdp, Port, ProcessStreams, P_FIX, P_SET};
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::rng::Lcg48;
use crate::layout::{DiagLevel, LayoutCtx};

/// tlayout.c:96 — `EXPFACTOR`.
const EXPFACTOR: f64 = 1.2;
/// tlayout.c:97 — `DFLT_maxIters`.
pub(crate) const DFLT_MAX_ITERS: i32 = 600;
/// tlayout.c:98 — `DFLT_K`.
pub(crate) const DFLT_K: f64 = 0.3;
/// tlayout.c:99 — `DFLT_Cell`.
const DFLT_CELL: f64 = 0.0;
/// tlayout.c:100 — `DFLT_seed`.
const DFLT_SEED: i64 = 1;
/// neato.h:27-30 — the INIT_* numbers; DFLT_smode = INIT_RANDOM = 2.
const INIT_RANDOM: i32 = 2;
/// neato.h:27-30 — INIT_SELF = 0.
const INIT_SELF: i32 = 0;

/// parms_t (tlayout.c:58-75) — the FILE static; the port keeps it on the
/// engine record (C re-inits it per run at fdp_initParams).
#[derive(Clone, Debug)]
pub(crate) struct TParm {
    pub use_grid: bool,
    pub use_new: bool,
    pub seed: i64,
    pub num_iters: i32,
    pub max_iters: i32,
    pub unscaled: i32,
    pub c: f64,
    pub tfact: f64,
    pub k: f64,
    pub t0: f64,
    /// the StartKind (tlayout.c:169's setSeed result).
    pub smode: i32,
    pub cell: f64,
    /// `T_Wd`/`T_Ht` — the boundary half-extents initPositions sets.
    pub wd: f64,
    pub ht: f64,
    pub pass1: i32,
    pub loopcnt: i32,
}

impl Default for TParm {
    fn default() -> Self {
        TParm {
            use_grid: true,
            use_new: true,
            seed: 0,
            num_iters: -1,
            max_iters: 0,
            unscaled: 50,
            c: 0.0,
            tfact: 1.0,
            k: 0.3,
            t0: -1.0,
            smode: INIT_RANDOM,
            cell: 0.0,
            wd: 0.0,
            ht: 0.0,
            pass1: 0,
            loopcnt: 0,
        }
    }
}

/// The Python-repr-style formatter for the op dumps ({:+e} minus the sign
/// convention difference is close enough for the textual diff).
fn fmt_e(v: f64) -> String {
    format!("{v:+e}")
}

/// tlayout.c:103 — `cool(t)`.
fn cool(p: &TParm, t: i32) -> f64 {
    p.t0 * (p.max_iters - t) as f64 / p.max_iters as f64
}

/// tlayout.c:105 — `reset_params`: T_T0 = -1 AFTER the component, so the
/// next level recomputes its own T0.
fn reset_params(p: &mut TParm) {
    p.t0 = -1.0;
}

/// `fdp_initParams` (tlayout.c:153-188) — runs ONCE, on the ROOT graph,
/// BEFORE fdp_init_node_edge (the K order is load-bearing).
pub(crate) fn fdp_init_params(g: &mut Graph, st: &mut Fdp, ctx: &mut LayoutCtx) {
    let d = &st.parms;
    let p = &mut st.t;
    // :154-160 — the CLI-parm copies
    p.use_grid = d.use_grid;
    p.use_new = d.use_new;
    p.num_iters = d.num_iters;
    p.unscaled = d.unscaled;
    // :158 — T_Cell = DFLT_Cell (0.0)
    p.cell = DFLT_CELL;
    p.c = d.c;
    p.tfact = d.tfact;
    // :161-162 — maxiter = late_int("maxiter", 600, min 0)
    p.max_iters = super::layout::late_int_graph(g, "maxiter", DFLT_MAX_ITERS as i64, 0) as i32;
    // :163 — THE K FAMILY: D_K = T_K = late_double("K", 0.3, min 0)
    p.k = late_double_graph_attr(g, "K", DFLT_K, 0.0);
    st.k_spring = p.k;
    // :164-167 — T_T0: the -1 sentinel reads the attr
    if d.t0 == -1.0 {
        p.t0 = late_double_graph_attr(g, "T0", -1.0, 0.0);
    } else {
        p.t0 = d.t0;
    }
    // :168-169 — T_seed = 1; T_smode = setSeed(g, INIT_RANDOM, &T_seed)
    p.seed = DFLT_SEED;
    let (smode, seed, _time_seeded) =
        crate::layout::neato::engine::set_seed(g, crate::layout::neato::state::InitKind::Random);
    p.smode = match smode {
        crate::layout::neato::state::InitKind::Self_ => 0,
        crate::layout::neato::state::InitKind::Regular => 1,
        crate::layout::neato::state::InitKind::Random => 2,
    };
    p.seed = seed;
    // :170-173 — the start=self warning + the DEAD store (T_seed =
    // DFLT_smode — the NUMBER 2, never read under self; ruling R4 keeps
    // it transcribed with the note)
    if p.smode == INIT_SELF {
        ctx.diagnostics.record(
            DiagLevel::Warn,
            "fdp does not support start=self - ignoring\n".to_string(),
        );
        p.seed = INIT_RANDOM as i64;
    }
    // :175 — T_pass1 = T_unscaled * T_maxIters / 100 (integer arithmetic)
    p.pass1 = p.unscaled * p.max_iters / 100;
    // :177-180 — useGrid: T_Cell <= 0 becomes 3 * T_K
    if p.use_grid && p.cell <= 0.0 {
        p.cell = 3.0 * p.k;
    }
}

/// `late_double(g, attr, dflt, min)` (utils.c:56-70), the GRAPH form —
/// the fdp-local spell (the landed twin bakes neato's call sites).
pub(crate) fn late_double_graph_attr(g: &Graph, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return dflt;
    }
    match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}

/// `init_params` (tlayout.c:115-150) — the phase-2 handoff values.
fn init_params(members: &[usize], p: &mut TParm, xpms: &mut XParams) -> bool {
    let mut ret = false;
    if p.t0 == -1.0 {
        let nnodes = members.len() as f64;
        // :121 — the multiply chain is left-assoc: ((T_Tfact * T_K) *
        // sqrt(nnodes)) / 5
        p.t0 = (p.tfact * p.k) * nnodes.sqrt() / 5.0;
        ret = true;
    }
    xpms.t0 = cool(p, p.pass1);
    xpms.k = p.k;
    xpms.c = p.c;
    xpms.num_iters = p.max_iters - p.pass1;
    // :137-148 — THE LOOP SPLIT: numIters > maxIters keeps the PREVIOUS
    // counts (zero at the first call) — transcribed garbage-in (ruling R3)
    if p.num_iters >= 0 {
        if p.num_iters <= p.pass1 {
            p.loopcnt = p.num_iters;
            xpms.loopcnt = 0;
        } else if p.num_iters <= p.max_iters {
            p.loopcnt = p.pass1;
            xpms.loopcnt = p.num_iters - p.pass1;
        }
    } else {
        p.loopcnt = p.pass1;
        xpms.loopcnt = xpms.num_iters;
    }
    ret
}

/// The per-component walk tables: the members (creation order) and each
/// member's out-edges (derived edge idx, agfstout order, component-only).
pub(crate) struct CompView {
    pub members: Vec<usize>,
    pub out: std::collections::HashMap<usize, Vec<usize>>,
}

impl CompView {
    pub fn build(dg: &DerivedGraph, members: &[usize]) -> Self {
        let set: std::collections::HashSet<usize> = members.iter().copied().collect();
        let mut out: std::collections::HashMap<usize, Vec<usize>> =
            std::collections::HashMap::new();
        for &n in members {
            let mut v: Vec<usize> = dg
                .out_edges(n)
                .into_iter()
                .filter(|&e| set.contains(&dg.g.edges[e].head))
                .collect();
            v.sort_by_key(|&e| (dg.g.edges[e].head, e));
            out.insert(n, v);
        }
        CompView {
            members: members.to_vec(),
            out,
        }
    }
}

use super::layout::disp_pair;

/// tlayout.c:190-211 — `doRep`: the rand() coincidence jitter, the
/// Mlimit zero, the useNew cube, the port-pair ×10, the DISP signs.
#[allow(clippy::too_many_arguments)]
fn do_rep(
    dg: &mut DerivedGraph,
    st: &Fdp,
    streams: &mut ProcessStreams,
    p: usize,
    q: usize,
    mut xdelta: f64,
    mut ydelta: f64,
    mut dist: f64,
) {
    let parm = &st.t;
    // :194-198 — while (!(dist > 0)) { jitter }
    while !(dist > 0.0) {
        xdelta = 5.0 - (streams.rand.rand() % 10) as f64;
        ydelta = 5.0 - (streams.rand.rand() % 10) as f64;
        dist = xdelta.hypot(ydelta);
    }
    let mut force = if dist > st.parms.mlimit {
        0.0
    } else if parm.use_new {
        parm.k * parm.k / (dist * dist * dist)
    } else {
        parm.k * parm.k / (dist * dist)
    };
    // :205-206 — IS_PORT(p) && IS_PORT(q) → force *= 10.0
    if dg.is_port(p) && dg.is_port(q) {
        force *= 10.0;
    }
    let (dp_, dq_) = disp_pair(dg, p, q);
    dq_[0] += xdelta * force;
    dq_[1] += ydelta * force;
    dp_[0] -= xdelta * force;
    dp_[1] -= ydelta * force;
}

/// `applyRep` (tlayout.c:214-220).
fn apply_rep(dg: &mut DerivedGraph, st: &Fdp, streams: &mut ProcessStreams, p: usize, q: usize) {
    let xdelta = dg.dn[q].pos[0] - dg.dn[p].pos[0];
    let ydelta = dg.dn[q].pos[1] - dg.dn[p].pos[1];
    let dist = xdelta.hypot(ydelta);
    if std::env::var("W7_DEBUG_OPS").is_ok() && GADJ_COUNT.with(|c| c.get()) == 10 {
        let pid = dg.dn[p].id;
        let qid = dg.dn[q].id;
        if pid == 0 || qid == 0 {
            eprintln!("OP|rep|{}|{}|xd {} yd {} dist {}", pid, qid, fmt_e(xdelta), fmt_e(ydelta), fmt_e(dist));
        }
    }
    do_rep(dg, st, streams, p, q, xdelta, ydelta, dist);
}

/// `doNeighbor` (tlayout.c:222-248) — the dist < T_Cell gate.
fn do_neighbor(
    grid: &Grid,
    dg: &mut DerivedGraph,
    st: &Fdp,
    streams: &mut ProcessStreams,
    i: i32,
    j: i32,
    nodes: &[usize],
) {
    if let Some(cellp) = grid.find(i, j) {
        let qs: Vec<usize> = cellp.nodes.clone();
        for &p in nodes {
            for &q in qs.iter() {
                let xdelta = dg.dn[q].pos[0] - dg.dn[p].pos[0];
                let ydelta = dg.dn[q].pos[1] - dg.dn[p].pos[1];
                let dist = xdelta.hypot(ydelta);
                if dist < st.t.cell {
                    do_rep(dg, st, streams, p, q, xdelta, ydelta, dist);
                }
            }
        }
    }
}

/// `gridRepulse` (tlayout.c:250-281) — intra-cell pairs BOTH directions,
/// then the eight neighbors in the fixed order, ONE direction each.
fn grid_repulse(
    grid: &Grid,
    dg: &mut DerivedGraph,
    st: &Fdp,
    streams: &mut ProcessStreams,
    key: (i32, i32),
    nodes: &[usize],
) {
    let (i, j) = key;
    for (ai, &p) in nodes.iter().enumerate() {
        for (bi, &q) in nodes.iter().enumerate() {
            if ai != bi {
                apply_rep(dg, st, streams, p, q);
            }
        }
    }
    do_neighbor(grid, dg, st, streams, i - 1, j - 1, nodes);
    do_neighbor(grid, dg, st, streams, i - 1, j, nodes);
    do_neighbor(grid, dg, st, streams, i - 1, j + 1, nodes);
    do_neighbor(grid, dg, st, streams, i, j - 1, nodes);
    do_neighbor(grid, dg, st, streams, i, j + 1, nodes);
    do_neighbor(grid, dg, st, streams, i + 1, j - 1, nodes);
    do_neighbor(grid, dg, st, streams, i + 1, j, nodes);
    do_neighbor(grid, dg, st, streams, i + 1, j + 1, nodes);
}

/// `applyAttr` (tlayout.c:286-309) — the SAME rand() jitter; the signs
/// are DISP(q) -= / DISP(p) +=.
fn apply_attr(
    dg: &mut DerivedGraph,
    st: &Fdp,
    streams: &mut ProcessStreams,
    p: usize,
    q: usize,
    e: usize,
) {
    let mut xdelta = dg.dn[q].pos[0] - dg.dn[p].pos[0];
    let mut ydelta = dg.dn[q].pos[1] - dg.dn[p].pos[1];
    let mut dist2 = xdelta * xdelta + ydelta * ydelta;
    while dist2 == 0.0 {
        xdelta = 5.0 - (streams.rand.rand() % 10) as f64;
        ydelta = 5.0 - (streams.rand.rand() % 10) as f64;
        dist2 = xdelta * xdelta + ydelta * ydelta;
    }
    if std::env::var("W7_DEBUG_OPS").is_ok() {
        let pid = dg.dn[p].id;
        let qid = dg.dn[q].id;
        if pid == 0 || qid == 0 {
            let dist0 = dist2.sqrt();
            eprintln!("OP|attr|{}|{}|xd {} yd {} dist {}", pid, qid, fmt_e(xdelta), fmt_e(ydelta), fmt_e(dist0));
        }
    }
    let dist = dist2.sqrt();
    let force = if st.t.use_new {
        dg.de_factor[e] * (dist - dg.de_dist[e]) / dist
    } else {
        dg.de_factor[e] * dist / dg.de_dist[e]
    };
    let (dp_, dq_) = disp_pair(dg, p, q);
    dq_[0] -= xdelta * force;
    dq_[1] -= ydelta * force;
    dp_[0] += xdelta * force;
    dp_[1] += ydelta * force;
}

/// `updatePos` (tlayout.c:311-354).
fn update_pos(dg: &mut DerivedGraph, members: &[usize], st: &Fdp, temp: f64, has_ports: bool) {
    let temp2 = temp * temp;
    for &n in members {
        // :320-321 — the BITWISE P_FIX skip (P_SET moves, P_FIX/P_PIN do not)
        if dg.dn[n].pinned & P_FIX != 0 {
            continue;
        }
        let dx = dg.dn[n].disp[0];
        let dy = dg.dn[n].disp[1];
        let len2 = dx * dx + dy * dy;
        // :327-334 — the temperature clamp
        let (x, y) = if len2 < temp2 {
            (dg.dn[n].pos[0] + dx, dg.dn[n].pos[1] + dy)
        } else {
            let fact = temp / len2.sqrt();
            (dg.dn[n].pos[0] + dx * fact, dg.dn[n].pos[1] + dy * fact)
        };
        // :337-348 — the port boundary arm
        if has_ports {
            let d = (x * x / (st.t.wd * st.t.wd) + y * y / (st.t.ht * st.t.ht)).sqrt();
            if dg.is_port(n) {
                dg.dn[n].pos[0] = x / d;
                dg.dn[n].pos[1] = y / d;
            } else if d >= 1.0 {
                dg.dn[n].pos[0] = 0.95 * x / d;
                dg.dn[n].pos[1] = 0.95 * y / d;
            } else {
                dg.dn[n].pos[0] = x;
                dg.dn[n].pos[1] = y;
            }
        } else {
            dg.dn[n].pos[0] = x;
            dg.dn[n].pos[1] = y;
        }
    }
}

thread_local! {
    static FIRST_GADJ: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static GADJ_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// tlayout.c:356 — `FLOOR(d)` = `(int)floor(d)`.
#[inline]
fn floor_i(d: f64) -> i32 {
    d.floor() as i32
}

/// `gAdjust` (tlayout.c:358-381) — the grid enumeration.
fn g_adjust(
    cv: &CompView,
    grid: &mut Grid,
    dg: &mut DerivedGraph,
    st: &Fdp,
    streams: &mut ProcessStreams,
    temp: f64,
    has_ports: bool,
) {
    if temp <= 0.0 {
        return;
    }
    GADJ_COUNT.with(|c| c.set(c.get() + 1));
    if let Ok(k) = std::env::var("W7_DEBUG_TK") {
        let k: usize = k.parse().unwrap_or(0);
        let n = GADJ_COUNT.with(|c| c.get());
        if n == k {
            let mut rows: Vec<(i32, u64, u64)> = cv
                .members
                .iter()
                .map(|&n| (dg.dn[n].id, dg.dn[n].pos[0].to_bits(), dg.dn[n].pos[1].to_bits()))
                .collect();
            rows.sort();
            let s: Vec<String> = rows
                .iter()
                .map(|(nid, xb, yb)| {
                    format!("{nid}:{:+e}:{:+e}", f64::from_bits(*xb), f64::from_bits(*yb))
                })
                .collect();
            eprintln!("MPOS|t{k}|{}", s.join(";"));
            std::process::exit(9);
        }
    }
    if std::env::var("W7_DEBUG_T0").is_ok() && temp == cool(&st.t.clone(), 0) && FIRST_GADJ.with(|c| !c.get()) {
        FIRST_GADJ.with(|c| c.set(true));
        let mut rows: Vec<(i32, u64, u64)> =
            cv.members.iter().map(|&n| (dg.dn[n].id, dg.dn[n].pos[0].to_bits(), dg.dn[n].pos[1].to_bits())).collect();
        rows.sort();
        let s: Vec<String> = rows
            .iter()
            .map(|(nid, xb, yb)| format!("{nid}:{:+e}:{:+e}", f64::from_bits(*xb), f64::from_bits(*yb)))
            .collect();
        eprintln!("MPOS|g0|{}", s.join(";"));
    }
    grid.clear();
    // :367-371 — DISP zeroed and addGrid per node in creation order
    for &n in cv.members.iter() {
        dg.dn[n].disp = [0.0, 0.0];
        let (i, j) = (
            floor_i(dg.dn[n].pos[0] / st.t.cell),
            floor_i(dg.dn[n].pos[1] / st.t.cell),
        );
        grid.add(i, j, n);
    }
    // :373-377 — applyAttr per node per OUT-edge, self-loops skipped
    for &n in cv.members.iter() {
        for &e in cv.out.get(&n).into_iter().flatten() {
            let head = dg.g.edges[e].head;
            if n != head {
                apply_attr(dg, st, streams, n, head, e);
            }
        }
    }
    // :378 — walkGrid(gridRepulse): dtwalk's ascending (i,j) order
    let cells = grid.snapshot();
    for (k, nodes) in cells {
        grid_repulse(grid, dg, st, streams, k, &nodes);
    }
    // :380 — updatePos
    if let Ok(k) = std::env::var("W7_DEBUG_DP") {
        let k: usize = k.parse().unwrap_or(0);
        if GADJ_COUNT.with(|c| c.get()) == k + 1 {
            for &n in cv.members.iter() {
                if dg.dn[n].id == 0 {
                    eprintln!(
                        "MDISP|0|{:+e}:{:+e}|{:+e}:{:+e}",
                        dg.dn[n].disp[0],
                        dg.dn[n].disp[1],
                        dg.dn[n].pos[0],
                        dg.dn[n].pos[1]
                    );
                    std::process::exit(9);
                }
            }
        }
    }
    update_pos(dg, cv.members.as_slice(), st, temp, has_ports);
}

/// `adjust` (tlayout.c:383-406) — the all-pairs enumeration.
fn adjust(
    cv: &CompView,
    dg: &mut DerivedGraph,
    st: &Fdp,
    streams: &mut ProcessStreams,
    temp: f64,
    has_ports: bool,
) {
    if temp <= 0.0 {
        return;
    }
    for &n in cv.members.iter() {
        dg.dn[n].disp = [0.0, 0.0];
    }
    for (idx, &n) in cv.members.iter().enumerate() {
        // :395-398 — every LATER node once
        for &n1 in cv.members.iter().skip(idx + 1) {
            apply_rep(dg, st, streams, n, n1);
        }
        for &e in cv.out.get(&n).into_iter().flatten() {
            let head = dg.g.edges[e].head;
            if n != head {
                apply_attr(dg, st, streams, n, head, e);
            }
        }
    }
    update_pos(dg, cv.members.as_slice(), st, temp, has_ports);
}

/// `initPositions` (tlayout.c:413-567) — the boundary, the seed, the
/// initial placement.  Returns ctr.
fn init_positions(
    cv: &CompView,
    dg: &mut DerivedGraph,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
    pp: &[Port],
) -> (f64, f64) {
    let n_g = cv.members.len() as i32 - pp.len() as i32;
    let mut n_pos = 0i32;
    let mut bb: ((f64, f64), (f64, f64)) = ((0.0, 0.0), (0.0, 0.0));
    // :423-436 — the pinned nodes' bbox
    for &np in cv.members.iter() {
        if dg.dn[np].pinned != 0 {
            if n_pos != 0 {
                bb.0 .0 = dg.dn[np].pos[0].min(bb.0 .0);
                bb.0 .1 = dg.dn[np].pos[1].min(bb.0 .1);
                bb.1 .0 = dg.dn[np].pos[0].max(bb.1 .0);
                bb.1 .1 = dg.dn[np].pos[1].max(bb.1 .1);
            } else {
                bb.1 .0 = dg.dn[np].pos[0];
                bb.0 .0 = dg.dn[np].pos[0];
                bb.1 .1 = dg.dn[np].pos[1];
                bb.0 .1 = dg.dn[np].pos[1];
            }
            n_pos += 1;
        }
    }
    // :438-439
    let size = st.t.k * ((n_g as f64).sqrt() + 1.0);
    st.t.wd = EXPFACTOR * (size / 2.0);
    st.t.ht = EXPFACTOR * (size / 2.0);
    let mut ctr;
    if n_pos == 1 {
        // :440-442
        ctr = (bb.0 .0, bb.0 .1);
    } else if n_pos > 1 {
        // :443-476
        ctr = ((bb.0 .0 + bb.1 .0) / 2.0, (bb.0 .1 + bb.1 .1) / 2.0);
        let mut width = EXPFACTOR * (bb.1 .0 - bb.0 .0);
        let mut height = EXPFACTOR * (bb.1 .1 - bb.0 .1);
        let area = 4.0 * st.t.wd * st.t.ht;
        let mut quot = width * height / area;
        if quot >= 1.0 {
            st.t.wd = width / 2.0;
            st.t.ht = height / 2.0;
        } else if quot > 0.0 {
            quot = 2.0 * quot.sqrt();
            st.t.wd = width / quot;
            st.t.ht = height / quot;
        } else {
            if width > 0.0 {
                height = area / width;
                st.t.wd = width / 2.0;
                st.t.ht = height / 2.0;
            } else if height > 0.0 {
                width = area / height;
                st.t.wd = width / 2.0;
                st.t.ht = height / 2.0;
            }
        }
        // :473-476 — the enclosing ellipse
        let alpha = st.t.ht.atan2(st.t.wd);
        st.t.wd /= alpha.cos();
        st.t.ht /= alpha.sin();
    } else {
        // :477-479
        ctr = (0.0, 0.0);
    }

    // :481-487 — THE SEED: the clock corners (self/regular — PROBES
    // P3/P4) read time(NULL); start=absent/digit seeds T_seed
    let local_seed: i64 = if st.t.smode == INIT_RANDOM {
        st.t.seed
    } else {
        st.time_seeded = true;
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    };
    streams.drand48 = Lcg48::new(local_seed);

    let pi_times_2 = std::f64::consts::PI * 2.0;
    if std::env::var("W7_DEBUG_NAN").is_ok() {
        eprintln!(
            "IP| members {:?} pp {} n_pos {} Wd {:e} Ht {:e} K {:e}",
            cv.members.iter().map(|&n| (n, dg.dn[n].id)).collect::<Vec<_>>(),
            pp.len(),
            n_pos,
            st.t.wd,
            st.t.ht,
            st.t.k
        );
    }
    if !pp.is_empty() {
        // :498-505 — the ports land ON the ellipse
        for p in pp {
            let np = p.n;
            dg.dn[np].pos[0] = st.t.wd * p.alpha.cos() + ctr.0;
            dg.dn[np].pos[1] = st.t.ht * p.alpha.sin() + ctr.1;
            dg.dn[np].pinned = P_SET;
        }
        // :506-546 — the others
        for &np in cv.members.iter() {
            if dg.is_port(np) {
                continue;
            }
            if dg.dn[np].pinned != 0 {
                dg.dn[np].pos[0] -= ctr.0;
                dg.dn[np].pos[1] -= ctr.1;
            } else {
                // the positioned-neighbor average
                let mut p = (0.0f64, 0.0f64);
                let mut cnt = 0i32;
                for e in dg.edges_of(np) {
                    let (t, h) = (dg.g.edges[e].tail, dg.g.edges[e].head);
                    if t == h {
                        continue;
                    }
                    let op = if h == np { t } else { h };
                    if dg.dn[op].pinned == 0 {
                        continue;
                    }
                    if cnt != 0 {
                        p.0 = (p.0 * cnt as f64 + dg.dn[op].pos[0]) / (cnt + 1) as f64;
                        p.1 = (p.1 * cnt as f64 + dg.dn[op].pos[1]) / (cnt + 1) as f64;
                    } else {
                        p.0 = dg.dn[op].pos[0];
                        p.1 = dg.dn[op].pos[1];
                    }
                    cnt += 1;
                }
                if cnt > 1 {
                    dg.dn[np].pos[0] = p.0;
                    dg.dn[np].pos[1] = p.1;
                } else if cnt == 1 {
                    // :535-537 — THE ASYMMETRIC COEFFICIENTS (0.98 / 0.9
                    // is a C quirk)
                    dg.dn[np].pos[0] = 0.98 * p.0 + 0.1 * ctr.0;
                    dg.dn[np].pos[1] = 0.9 * p.1 + 0.1 * ctr.1;
                } else {
                    // :538-543 — TWO drand48 draws: angle then radius
                    let angle = pi_times_2 * streams.drand48.next_f64();
                    let radius = 0.9 * streams.drand48.next_f64();
                    dg.dn[np].pos[0] = radius * st.t.wd * angle.cos();
                    dg.dn[np].pos[1] = radius * st.t.ht * angle.sin();
                }
                dg.dn[np].pinned = P_SET;
            }
        }
    } else if n_pos != 0 {
        // :547-557 — positioned: pinned translate, others draw
        for &np in cv.members.iter() {
            if dg.dn[np].pinned != 0 {
                dg.dn[np].pos[0] -= ctr.0;
                dg.dn[np].pos[1] -= ctr.1;
            } else {
                dg.dn[np].pos[0] = st.t.wd * (2.0 * streams.drand48.next_f64() - 1.0);
                dg.dn[np].pos[1] = st.t.ht * (2.0 * streams.drand48.next_f64() - 1.0);
            }
        }
    } else {
        // :558-563 — no ports or positions: all draw
        for &np in cv.members.iter() {
            dg.dn[np].pos[0] = st.t.wd * (2.0 * streams.drand48.next_f64() - 1.0);
            dg.dn[np].pos[1] = st.t.ht * (2.0 * streams.drand48.next_f64() - 1.0);
        }
    }
    ctr
}

/// `fdp_tLayout` (tlayout.c:573-601) — per component.  `first_component`
/// selects the port view: findCComp attaches PORTS(g) to the FIRST
/// component only (comp.c:79-80) — the later components' gdata reads as
/// port-less.
pub(crate) fn fdp_t_layout(
    dg: &mut DerivedGraph,
    members: &[usize],
    xpms: &mut XParams,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
    first_component: bool,
) {
    // :574 — pp = PORTS(g)
    let pp: Vec<Port> = if first_component {
        dg.ports.clone()
    } else {
        Vec::new()
    };
    // :575 — reset = init_params
    let reset = init_params(members, &mut st.t, xpms);
    // :576 — ctr = initPositions
    let cv = CompView::build(dg, members);
    let ctr = init_positions(&cv, dg, st, streams, &pp);
    if std::env::var("W7_DEBUG_NAN").is_ok() {
        for &n in cv.members.iter() {
            if dg.dn[n].pos[0].is_nan() || dg.dn[n].pos[1].is_nan() {
                eprintln!("NANIN|initPositions dn {n}");
            }
        }
    }
    // :578-591 — the grid or non-grid loop
    let has_ports = !pp.is_empty();
    if st.t.use_grid {
        let mut grid = Grid::new(cv.members.len());
        for i in 0..st.t.loopcnt {
            let temp = cool(&st.t, i);
            g_adjust(&cv, &mut grid, dg, st, streams, temp, has_ports);
        }
        grid.drop_grid();
    } else {
        for i in 0..st.t.loopcnt {
            let temp = cool(&st.t, i);
            adjust(&cv, dg, st, streams, temp, has_ports);
        }
    }
    if std::env::var("W7_DEBUG_NAN").is_ok() {
        for &n in cv.members.iter() {
            if dg.dn[n].pos[0].is_nan() || dg.dn[n].pos[1].is_nan() {
                eprintln!("NANIN|tLayout-end dn {n}");
            }
        }
    }
    // :593-598 — the ctr translation back
    if ctr.0 != 0.0 || ctr.1 != 0.0 {
        for &n in cv.members.iter() {
            dg.dn[n].pos[0] += ctr.0;
            dg.dn[n].pos[1] += ctr.1;
        }
    }
    // :599-600 — the per-component temperature reset
    if reset {
        reset_params(&mut st.t);
    }
}
