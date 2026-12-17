//! tlayout.c — the point-node force phase: the parameter block
use super::grid::Grid;
use super::layout::{DerivedGraph, XParams};
use super::{Fdp, P_FIX, P_SET, Port, ProcessStreams};
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::rng::Lcg48;
use crate::layout::{DiagLevel, LayoutCtx};
const EXPFACTOR: f64 = 1.2;
pub(crate) const DFLT_MAX_ITERS: i32 = 600;
pub(crate) const DFLT_K: f64 = 0.3;
const DFLT_CELL: f64 = 0.0;
const DFLT_SEED: i64 = 1;
const INIT_RANDOM: i32 = 2;
const INIT_SELF: i32 = 0;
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
    pub smode: i32,
    pub cell: f64,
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
fn cool(p: &TParm, t: i32) -> f64 {
    p.t0 * (p.max_iters - t) as f64 / p.max_iters as f64
}
fn reset_params(p: &mut TParm) {
    p.t0 = -1.0;
}
pub(crate) fn fdp_init_params(g: &mut Graph, st: &mut Fdp, ctx: &mut LayoutCtx) {
    let d = &st.parms;
    let p = &mut st.t;
    p.use_grid = d.use_grid;
    p.use_new = d.use_new;
    p.num_iters = d.num_iters;
    p.unscaled = d.unscaled;
    p.cell = DFLT_CELL;
    p.c = d.c;
    p.tfact = d.tfact;
    p.max_iters = super::layout::late_int_graph(g, "maxiter", DFLT_MAX_ITERS as i64, 0) as i32;
    p.k = late_double_graph_attr(g, "K", DFLT_K, 0.0);
    st.k_spring = p.k;
    if d.t0 == -1.0 {
        p.t0 = late_double_graph_attr(g, "T0", -1.0, 0.0);
    } else {
        p.t0 = d.t0;
    }
    p.seed = DFLT_SEED;
    let (smode, seed, _time_seeded) =
        crate::layout::neato::engine::set_seed(g, crate::layout::neato::state::InitKind::Random);
    p.smode = match smode {
        crate::layout::neato::state::InitKind::Self_ => 0,
        crate::layout::neato::state::InitKind::Regular => 1,
        crate::layout::neato::state::InitKind::Random => 2,
    };
    p.seed = seed;
    if p.smode == INIT_SELF {
        ctx.diagnostics.record(
            DiagLevel::Warn,
            "fdp does not support start=self - ignoring\n".to_string(),
        );
        p.seed = INIT_RANDOM as i64;
    }
    p.pass1 = p.unscaled * p.max_iters / 100;
    if p.use_grid && p.cell <= 0.0 {
        p.cell = 3.0 * p.k;
    }
}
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
fn init_params(members: &[usize], p: &mut TParm, xpms: &mut XParams) -> bool {
    let mut ret = false;
    if p.t0 == -1.0 {
        let nnodes = members.len() as f64;
        p.t0 = (p.tfact * p.k) * nnodes.sqrt() / 5.0;
        ret = true;
    }
    xpms.t0 = cool(p, p.pass1);
    xpms.k = p.k;
    xpms.c = p.c;
    xpms.num_iters = p.max_iters - p.pass1;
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
pub(crate) struct CompView {
    pub members: Vec<usize>,
    pub out: crate::common::fxhash::FxHashMap<usize, Vec<usize>>,
}
impl CompView {
    pub fn build(dg: &DerivedGraph, members: &[usize]) -> Self {
        let set: crate::common::fxhash::FxHashSet<usize> = members.iter().copied().collect();
        let mut out: crate::common::fxhash::FxHashMap<usize, Vec<usize>> =
            crate::common::fxhash::FxHashMap::default();
        for &n in members {
            let mut v: Vec<usize> = dg
                .out_edges(n)
                .into_iter()
                .filter_collect(|&e| set.contains(&dg.g.edges[e].head));
            crate::common::sort::sort_by_key(&mut v, &mut |&e| (dg.g.edges[e].head, e));
            out.insert(n, v);
        }
        CompView {
            members: members.to_vec(),
            out,
        }
    }
}
use super::layout::disp_pair;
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
    if dg.is_port(p) && dg.is_port(q) {
        force *= 10.0;
    }
    let (dp_, dq_) = disp_pair(dg, p, q);
    dq_[0] += xdelta * force;
    dq_[1] += ydelta * force;
    dp_[0] -= xdelta * force;
    dp_[1] -= ydelta * force;
}
fn apply_rep(dg: &mut DerivedGraph, st: &Fdp, streams: &mut ProcessStreams, p: usize, q: usize) {
    let xdelta = dg.dn[q].pos[0] - dg.dn[p].pos[0];
    let ydelta = dg.dn[q].pos[1] - dg.dn[p].pos[1];
    let dist = xdelta.hypot(ydelta);
    do_rep(dg, st, streams, p, q, xdelta, ydelta, dist);
}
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
fn update_pos(dg: &mut DerivedGraph, members: &[usize], st: &Fdp, temp: f64, has_ports: bool) {
    let temp2 = temp * temp;
    for &n in members {
        if dg.dn[n].pinned & P_FIX != 0 {
            continue;
        }
        let dx = dg.dn[n].disp[0];
        let dy = dg.dn[n].disp[1];
        let len2 = dx * dx + dy * dy;
        let (x, y) = if len2 < temp2 {
            (dg.dn[n].pos[0] + dx, dg.dn[n].pos[1] + dy)
        } else {
            let fact = temp / len2.sqrt();
            (dg.dn[n].pos[0] + dx * fact, dg.dn[n].pos[1] + dy * fact)
        };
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
#[inline]
fn floor_i(d: f64) -> i32 {
    d.floor() as i32
}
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
    grid.clear();
    for &n in cv.members.iter() {
        dg.dn[n].disp = [0.0, 0.0];
        let (i, j) = (
            floor_i(dg.dn[n].pos[0] / st.t.cell),
            floor_i(dg.dn[n].pos[1] / st.t.cell),
        );
        grid.add(i, j, n);
    }
    for &n in cv.members.iter() {
        for &e in cv.out.get(&n).into_iter().flatten() {
            let head = dg.g.edges[e].head;
            if n != head {
                apply_attr(dg, st, streams, n, head, e);
            }
        }
    }
    let cells = grid.snapshot();
    for (k, nodes) in cells {
        grid_repulse(grid, dg, st, streams, k, &nodes);
    }
    update_pos(dg, cv.members.as_slice(), st, temp, has_ports);
}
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
    for &np in cv.members.iter() {
        if dg.dn[np].pinned != 0 {
            if n_pos != 0 {
                bb.0.0 = dg.dn[np].pos[0].min(bb.0.0);
                bb.0.1 = dg.dn[np].pos[1].min(bb.0.1);
                bb.1.0 = dg.dn[np].pos[0].max(bb.1.0);
                bb.1.1 = dg.dn[np].pos[1].max(bb.1.1);
            } else {
                bb.1.0 = dg.dn[np].pos[0];
                bb.0.0 = dg.dn[np].pos[0];
                bb.1.1 = dg.dn[np].pos[1];
                bb.0.1 = dg.dn[np].pos[1];
            }
            n_pos += 1;
        }
    }
    let size = st.t.k * ((n_g as f64).sqrt() + 1.0);
    st.t.wd = EXPFACTOR * (size / 2.0);
    st.t.ht = EXPFACTOR * (size / 2.0);
    let ctr;
    if n_pos == 1 {
        ctr = (bb.0.0, bb.0.1);
    } else if n_pos > 1 {
        ctr = ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0);
        let mut width = EXPFACTOR * (bb.1.0 - bb.0.0);
        let mut height = EXPFACTOR * (bb.1.1 - bb.0.1);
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
        let alpha = st.t.ht.atan2(st.t.wd);
        st.t.wd /= alpha.cos();
        st.t.ht /= alpha.sin();
    } else {
        ctr = (0.0, 0.0);
    }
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
    if !pp.is_empty() {
        for p in pp {
            let np = p.n;
            dg.dn[np].pos[0] = st.t.wd * p.alpha.cos() + ctr.0;
            dg.dn[np].pos[1] = st.t.ht * p.alpha.sin() + ctr.1;
            dg.dn[np].pinned = P_SET;
        }
        for &np in cv.members.iter() {
            if dg.is_port(np) {
                continue;
            }
            if dg.dn[np].pinned != 0 {
                dg.dn[np].pos[0] -= ctr.0;
                dg.dn[np].pos[1] -= ctr.1;
            } else {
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
                    dg.dn[np].pos[0] = 0.98 * p.0 + 0.1 * ctr.0;
                    dg.dn[np].pos[1] = 0.9 * p.1 + 0.1 * ctr.1;
                } else {
                    let angle = pi_times_2 * streams.drand48.next_f64();
                    let radius = 0.9 * streams.drand48.next_f64();
                    dg.dn[np].pos[0] = radius * st.t.wd * angle.cos();
                    dg.dn[np].pos[1] = radius * st.t.ht * angle.sin();
                }
                dg.dn[np].pinned = P_SET;
            }
        }
    } else if n_pos != 0 {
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
        for &np in cv.members.iter() {
            dg.dn[np].pos[0] = st.t.wd * (2.0 * streams.drand48.next_f64() - 1.0);
            dg.dn[np].pos[1] = st.t.ht * (2.0 * streams.drand48.next_f64() - 1.0);
        }
    }
    ctr
}
pub(crate) fn fdp_t_layout(
    dg: &mut DerivedGraph,
    members: &[usize],
    xpms: &mut XParams,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
    first_component: bool,
) {
    let pp: Vec<Port> = if first_component {
        dg.ports.clone()
    } else {
        Vec::new()
    };
    let reset = init_params(members, &mut st.t, xpms);
    let cv = CompView::build(dg, members);
    let ctr = init_positions(&cv, dg, st, streams, &pp);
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
    if ctr.0 != 0.0 || ctr.1 != 0.0 {
        for &n in cv.members.iter() {
            dg.dn[n].pos[0] += ctr.0;
            dg.dn[n].pos[1] += ctr.1;
        }
    }
    if reset {
        reset_params(&mut st.t);
    }
}
use crate::common::iter::IteratorExt as _;
