//! `lib/ortho/ortho.c` — `orthoEdges`, the orthogonal edge router (ruling 1:
//! W3 owns the router; the reference build has ORTHO compiled,
//! config.h:292, so `splines=ortho` inputs route for real).  The pipeline:
//! `mkMaze` (the partition tiles + the search graph) → per edge the shortest
//! path through the maze (`shortPath` over the fPQ heap, shortest edges
//! first) → `convertSPtoRoute` (the segment list) → the channel extraction
//! and track assignment (`assignTracks`) → `attachOrthoEdges` (the polyline
//! through the channel tracks).
//!
//! # Pointer modeling
//!
//! C's `segment*` values are shared between `route_list[i].segs[j]`, the
//! channels' `seg_list`s and the `prev`/`next` route chains.  The port keeps
//! ONE flat segment arena ([`Routes::segs`]): `route_list` and the channels'
//! `seg_list`s hold arena indices, and `prev`/`next` are arena indices too.
//! `vtrack`/`htrack` re-run `chanSearch` on the segment's key exactly as C
//! does (ortho.c:1053/:1061), so no segment→channel back-pointer exists.
//!
//! The per-edge route order is the `qsort(es, edgecmp)` contract (ortho.c
//! :1240) — ascending `DIST2` length, ties in creation order through the
//! shared glibc-qsort transcription (osage.allium QsortTieSites site 4).
//! The caller installs each route through `clip_and_install`'s ORTHO arm
//! (`info->isOrtho` → `arrowOrthoClip`, splines.c:88-91).

pub(crate) mod maze;
pub(crate) mod partition;

use crate::common::glibc_qsort::glibc_qsort;
use crate::common::rng::Lcg48;

use maze::{update_wts_ref, ChanDict, Channel, Maze, Sgraph, M_BOTTOM, M_LEFT, M_RIGHT, M_TOP, NIL};
use partition::Pt;

/// ortho.c:44-47 — `epair_t` (`d` = DIST2, `e` = the edge index).
#[derive(Clone, Copy)]
struct Epair {
    d: f64,
    e: usize,
}

/// ortho.c:99-117 — `segment` (the arena form; `prev`/`next` are arena
/// indices, `ind_no`/`track_no` the OPTIONAL_SET slots).
#[derive(Clone, Debug, Default)]
struct Segment {
    /// the segment is vertical (a channel at fixed x).
    is_vert: bool,
    /// the fixed coordinate (x for vertical, y for horizontal).
    comm_coord: f64,
    /// the interval (p1 < p2 by setSeg's construction).
    p: (f64, f64),
    /// the bend labels (`B_*`).
    l1: i32,
    l2: i32,
    ind_no: Option<usize>,
    track_no: Option<usize>,
    prev: Option<usize>,
    next: Option<usize>,
}

/// ortho.h's bend labels.
const B_NODE: i32 = 0;
const B_UP: i32 = 1;
const B_LEFT: i32 = 2;
const B_DOWN: i32 = 3;
const B_RIGHT: i32 = 4;

/// The route arena: per edge (in `es` order), the segment indices.
#[derive(Default)]
struct Routes {
    segs: Vec<Segment>,
    per_edge: Vec<Vec<usize>>,
}

impl Routes {
    fn push_route(&mut self, segs: Vec<Segment>) {
        let mut ids = Vec::with_capacity(segs.len());
        let n = self.segs.len();
        let m = segs.len();
        for (k, mut seg) in segs.into_iter().enumerate() {
            seg.prev = if k > 0 { Some(n + k - 1) } else { None };
            seg.next = if k + 1 < m { Some(n + k + 1) } else { None };
            self.segs.push(seg);
            ids.push(n + k);
        }
        self.per_edge.push(ids);
    }
}

/// ortho.c:58-60 — `MID`.
fn mid(a: f64, b: f64) -> f64 {
    (a + b) / 2.0
}

/// ortho.c:73-75 — `midPt`.
fn mid_pt(mp: &Maze, cp: usize) -> Pt {
    let bb = mp.cell(cp).bb;
    (mid(bb.0.0, bb.1 .0), mid(bb.0.1, bb.1 .1))
}

/// ortho.c:81-92 — `sidePt` (the midpoint of the snode's side on `cp`).
fn side_pt(sg: &Sgraph, ptr: usize, cp: usize, mp: &Maze) -> Pt {
    let bb = mp.cell(cp).bb;
    let node = &sg.nodes[ptr];
    if node.cells[1] == Some(cp) {
        if node.is_vert {
            return (bb.0.0, mid(bb.0.1, bb.1 .1));
        }
        return (mid(bb.0.0, bb.1 .0), bb.0.1);
    }
    if node.is_vert {
        return (bb.1 .0, mid(bb.0.1, bb.1 .1));
    }
    (mid(bb.0.0, bb.1 .0), bb.1 .1)
}

/// ortho.c:99-117 — `setSeg` (`dir` = isVert; p1 stores the smaller value).
fn set_seg(dir: bool, fix: f64, b1: f64, b2: f64, l1: i32, l2: i32) -> Segment {
    let mut sp = Segment {
        is_vert: dir,
        comm_coord: fix,
        ..Segment::default()
    };
    if b1 < b2 {
        sp.p = (b1, b2);
        sp.l1 = l1;
        sp.l2 = l2;
    } else {
        sp.p = (b2, b1);
        sp.l2 = l1;
        sp.l1 = l2;
    }
    sp
}

/// ortho.c:65-71 — `cellOf` (the shared cell of two adjacent snodes).
fn cell_of(sg: &Sgraph, p: usize, q: usize) -> usize {
    let cp = sg.nodes[p].cells[0].expect("cells[0]");
    if sg.nodes[q].cells[0] == Some(cp) || sg.nodes[q].cells[1] == Some(cp) {
        return cp;
    }
    sg.nodes[p].cells[1].expect("cells[1]")
}

/// ortho.c:126-220 — `convertSPtoRoute`.
fn convert_sp_to_route(sg: &mut Sgraph, mp: &Maze, fst: usize, lst: usize) -> Vec<Segment> {
    let mut rte: Vec<Segment> = Vec::new();

    let mut ptr = sg.nodes[fst].n_dad.expect("N_DAD(fst)");
    let mut prev = ptr;
    let mut next = match sg.nodes[ptr].n_dad {
        Some(n) => n,
        None => panic!("ortho.c:141 N_DAD(ptr): the shortest path is degenerate"),
    };
    let cp0 = if mp.is_node(sg.nodes[ptr].cells[0].expect("cells[0]")) {
        sg.nodes[ptr].cells[1].expect("cells[1]")
    } else {
        sg.nodes[ptr].cells[0].expect("cells[0]")
    };
    let mut cp = cp0;
    let mut bp1 = side_pt(sg, ptr, cp, mp);
    let mut prevbp = (0.0, 0.0);

    while sg.nodes[next].n_dad.is_some() {
        let ncp = cell_of(sg, prev, next);
        // updateWts(g, ncp, N_EDGE(ptr)) — the maze's cell and the route's
        // traversed edge feed the LATER routes' weights
        let cell = mp.cell(ncp).clone();
        update_wts_ref(sg, &cell, sg.nodes[ptr].n_edge);

        // add seg if path bends or at end
        if sg.nodes[ptr].is_vert != sg.nodes[next].is_vert || sg.nodes[next].n_dad == Some(lst) {
            let bp2 = if sg.nodes[ptr].is_vert != sg.nodes[next].is_vert {
                mid_pt(mp, ncp)
            } else {
                side_pt(sg, next, ncp, mp)
            };
            let l1;
            let l2;
            let (fix, b1, b2);
            if sg.nodes[ptr].is_vert {
                // horizontal segment
                l1 = if ptr == sg.nodes[fst].n_dad.expect("N_DAD(fst)") {
                    B_NODE
                } else if prevbp.1 > bp1.1 {
                    B_UP
                } else {
                    B_DOWN
                };
                if sg.nodes[ptr].is_vert != sg.nodes[next].is_vert {
                    l2 = if sg.nodes[next].cells[0] == Some(ncp) { B_UP } else { B_DOWN };
                } else {
                    l2 = B_NODE;
                }
                fix = mp.cell(cp).bb.0.1;
                b1 = mp.cell(cp).bb.0.0;
                b2 = mp.cell(ncp).bb.0.0;
            } else {
                // vertical segment
                l1 = if ptr == sg.nodes[fst].n_dad.expect("N_DAD(fst)") {
                    B_NODE
                } else if prevbp.0 > bp1.0 {
                    B_RIGHT
                } else {
                    B_LEFT
                };
                if sg.nodes[ptr].is_vert != sg.nodes[next].is_vert {
                    l2 = if sg.nodes[next].cells[0] == Some(ncp) { B_RIGHT } else { B_LEFT };
                } else {
                    l2 = B_NODE;
                }
                fix = mp.cell(cp).bb.0.0;
                b1 = mp.cell(cp).bb.0.1;
                b2 = mp.cell(ncp).bb.0.1;
            }
            let seg = set_seg(!sg.nodes[ptr].is_vert, fix, b1, b2, l1, l2);
            rte.push(seg);
            cp = ncp;
            prevbp = bp1;
            bp1 = bp2;
            if sg.nodes[ptr].is_vert != sg.nodes[next].is_vert && sg.nodes[next].n_dad == Some(lst) {
                let l1b;
                let (fix, b1, b2);
                if sg.nodes[next].is_vert {
                    // horizontal segment
                    l1b = if prevbp.1 > bp1.1 { B_UP } else { B_DOWN };
                    fix = mp.cell(cp).bb.0.1;
                    b1 = mp.cell(cp).bb.0.0;
                    b2 = mp.cell(ncp).bb.0.0;
                } else {
                    l1b = if prevbp.0 > bp1.0 { B_RIGHT } else { B_LEFT };
                    fix = mp.cell(cp).bb.0.0;
                    b1 = mp.cell(cp).bb.0.1;
                    b2 = mp.cell(ncp).bb.0.1;
                }
                let s = set_seg(!sg.nodes[next].is_vert, fix, b1, b2, l1b, B_NODE);
                rte.push(s);
            }
            ptr = next;
        }
        prev = next;
        match sg.nodes[next].n_dad {
            Some(n) => next = n,
            None => break,
        }
    }
    rte
}

/// ortho.c:304-338 — `extractHChans`.
fn extract_hchans(mp: &mut Maze) -> ChanDict {
    let mut hchans = ChanDict::new();
    let ncells = mp.cells.len();
    for i in 0..ncells {
        if mp.is_hscan(i) {
            continue;
        }
        // move left
        let mut cp = i;
        loop {
            let np = mp.cell(cp).sides.get(M_LEFT).copied().flatten();
            let Some(np) = np else { break };
            let Some(nextcp) = mp.sg.nodes[np].cells[0] else { break };
            if mp.is_node(nextcp) {
                break;
            }
            cp = nextcp;
        }
        let p1 = mp.cell(cp).bb.0.0;
        // `chp->cp = cp` — the anchor is the LEFTMOST cell, saved BEFORE the
        // right walk: the track interpolation (vtrack) and the addChan key
        // (`chp->cp->bb.LL.y`) both read it
        let anchor = cp;
        mp.set_hscan(cp);
        // move right
        loop {
            let np = mp.cell(cp).sides.get(M_RIGHT).copied().flatten();
            let Some(np) = np else { break };
            let Some(nextcp) = mp.sg.nodes[np].cells[1] else { break };
            if mp.is_node(nextcp) {
                break;
            }
            cp = nextcp;
            mp.set_hscan(cp);
        }
        let p2 = mp.cell(cp).bb.1 .0;
        let y = mp.cell(anchor).bb.0.1;
        hchans.add_chan(Channel { cp: anchor, p: (p1, p2), seg_list: Vec::new(), g: None }, y);
    }
    hchans
}

/// ortho.c:340-374 — `extractVChans`.
fn extract_vchans(mp: &mut Maze) -> ChanDict {
    let mut vchans = ChanDict::new();
    let ncells = mp.cells.len();
    for i in 0..ncells {
        if mp.is_vscan(i) {
            continue;
        }
        // move down
        let mut cp = i;
        loop {
            let np = mp.cell(cp).sides.get(M_BOTTOM).copied().flatten();
            let Some(np) = np else { break };
            let Some(nextcp) = mp.sg.nodes[np].cells[0] else { break };
            if mp.is_node(nextcp) {
                break;
            }
            cp = nextcp;
        }
        let p1 = mp.cell(cp).bb.0.1;
        // `chp->cp = cp` — the anchor is the LOWEST cell, saved BEFORE the up
        // walk: the track interpolation (htrack) and the addChan key
        // (`chp->cp->bb.LL.x`) both read it
        let anchor = cp;
        mp.set_vscan(cp);
        // move up
        loop {
            let np = mp.cell(cp).sides.get(M_TOP).copied().flatten();
            let Some(np) = np else { break };
            let Some(nextcp) = mp.sg.nodes[np].cells[1] else { break };
            if mp.is_node(nextcp) {
                break;
            }
            cp = nextcp;
            mp.set_vscan(cp);
        }
        let p2 = mp.cell(cp).bb.1 .1;
        let x = mp.cell(anchor).bb.0.0;
        vchans.add_chan(Channel { cp: anchor, p: (p1, p2), seg_list: Vec::new(), g: None }, x);
    }
    vchans
}

/// ortho.c:394-410 — `assignSegs` (`insertChan` sets `ind_no` before the
/// append).
fn assign_segs(routes: &mut Routes, mp: &mut Maze) {
    let n_rtes = routes.per_edge.len();
    for i in 0..n_rtes {
        let ids = routes.per_edge[i].clone();
        for &id in &ids {
            let (is_vert, comm_coord, p) = {
                let seg = &routes.segs[id];
                (seg.is_vert, seg.comm_coord, seg.p)
            };
            let found = if is_vert {
                mp.vchans.search(comm_coord, p)
            } else {
                mp.hchans.search(comm_coord, p)
            };
            let (item_ix, chan_ix) = match found {
                Ok(v) => v,
                // chanSearch's asserts (ortho.c:388-390): the reference dies
                // by SIGABRT at the failing assert
                Err(expr) => crate::common::c_assert_fail(
                    "ortho.c",
                    if expr == "chani" { 389 } else { 390 },
                    "chanSearch",
                    expr,
                ),
            };
            let chans = if is_vert {
                &mut mp.vchans.arena[item_ix].chans
            } else {
                &mut mp.hchans.arena[item_ix].chans
            };
            let chan = &mut chans.arena[chan_ix];
            routes.segs[id].ind_no = Some(chan.seg_list.len());
            chan.seg_list.push(id);
        }
    }
}

/// ortho.c:412-448 — `addLoop`/`addNodeEdges` (the temporary route nodes and
/// their zero-weight edges).
fn add_loop(sg: &mut Sgraph, cp: usize, dp: usize, sp: usize, sides: &[Option<usize>]) {
    for onp in sides.iter().flatten().copied() {
        if sg.nodes[onp].is_vert {
            continue;
        }
        let on_top = sg.nodes[onp].cells[0] == Some(cp);
        if on_top {
            temp_sedge(sg, sp, onp);
        } else {
            temp_sedge(sg, dp, onp);
        }
    }
    sg.live_nodes += 2;
}

fn add_node_edges(sg: &mut Sgraph, np: usize, sides: &[Option<usize>]) {
    for onp in sides.iter().flatten().copied() {
        temp_sedge(sg, np, onp);
    }
    sg.live_nodes += 1;
    // the `#ifdef DEBUG` cells write (ortho.c:445-447; DEBUG is defined) —
    // the dummies' cells are read nowhere on the route (the walk stops at
    // the boundary nodes), so the port leaves them unset and any read panics
    // loudly instead
}

/// `createSEdge` with the maze-owned graph.
fn temp_sedge(sg: &mut Sgraph, v1: usize, v2: usize) {
    let idx = sg.edges.len();
    let (i1, i2) = (sg.nodes[v1].index, sg.nodes[v2].index);
    sg.edges.push(maze::Sedge { v1: i1, v2: i2, weight: 0.0, cnt: 0 });
    // the flat-arena aliasing: see maze::adj_set
    let n_adj1 = sg.nodes[v1].n_adj;
    maze::adj_set(sg, v1, n_adj1, idx);
    sg.nodes[v1].n_adj += 1;
    let n_adj2 = sg.nodes[v2].n_adj;
    maze::adj_set(sg, v2, n_adj2, idx);
    sg.nodes[v2].n_adj += 1;
}

/// `shortPath` (rawgraph.c:25-77) — the Dijkstra over the fPQ heap.
fn short_path(pq: &mut maze::Pq, sg: &mut Sgraph, from: usize, to: usize) -> Result<(), ()> {
    const UNSEEN: i32 = i32::MIN;
    for node in sg.nodes.iter_mut() {
        node.n_val = UNSEEN;
    }
    pq.init();
    pq.insert(from, sg.nodes_mut())?;
    sg.nodes[from].n_dad = None;
    sg.nodes[from].n_val = 0;

    while let Some(n) = pq.remove(sg.nodes_mut()) {
        sg.nodes[n].n_val = -sg.nodes[n].n_val;
        if n == to {
            break;
        }
        let n_adj = sg.nodes[n].n_adj;
        for y in 0..n_adj {
            let e = maze::adj_get(sg, n, y);
            let (v1, v2, wt) = {
                let edge = &sg.edges[e];
                (edge.v1, edge.v2, edge.weight)
            };
            // adjacentNode (rawgraph.c:32-37): the endpoint that is not n —
            // the snode with `.index == other` (the arena layout puts every
            // node at its own index slot)
            let other = if v1 == sg.nodes[n].index { v2 } else { v1 };
            if sg.nodes[other].n_val < 0 {
                let d = -(sg.nodes[n].n_val + wt as i32);
                if sg.nodes[other].n_val == UNSEEN {
                    sg.nodes[other].n_val = d;
                    pq.insert(other, sg.nodes_mut())?;
                    sg.nodes[other].n_dad = Some(n);
                    sg.nodes[other].n_edge = Some(e);
                } else if sg.nodes[other].n_val < d {
                    pq.pq_update(other, d, sg.nodes_mut());
                    sg.nodes[other].n_dad = Some(n);
                    sg.nodes[other].n_edge = Some(e);
                }
            }
        }
    }
    Ok(())
}

/// ortho.c:518-533 — `create_graphs`.
fn create_graphs(chans: &mut ChanDict) {
    for item in chans.arena.iter_mut() {
        for chan in item.chans.arena.iter_mut() {
            let n = chan.seg_list.len();
            chan.g = Some(maze::make_graph(n));
        }
    }
}

/// ortho.c:535-542 — `eqEndSeg`.
fn eq_end_seg(s1l2: i32, s2l2: i32, t1: i32, t2: i32) -> i32 {
    if (s1l2 == t2 && s2l2 != t2) || (s1l2 == B_NODE && s2l2 == t1) {
        0
    } else {
        -1
    }
}

/// ortho.c:544-557 — `overlapSeg`.
fn overlap_seg(s1: &Segment, s2: &Segment, t1: i32, t2: i32) -> i32 {
    if s1.p.1 < s2.p.1 {
        if s1.l2 == t1 && s2.l1 == t2 {
            return -1;
        }
        if s1.l2 == t2 && s2.l1 == t1 {
            return 1;
        }
        return 0;
    }
    if s1.p.1 > s2.p.1 {
        if s2.l1 == t2 && s2.l2 == t2 {
            return -1;
        }
        if s2.l1 == t1 && s2.l2 == t1 {
            return 1;
        }
        return 0;
    }
    if s2.l1 == t2 {
        return eq_end_seg(s1.l2, s2.l2, t1, t2);
    }
    -1 * eq_end_seg(s2.l2, s1.l2, t1, t2)
}

/// ortho.c:559-567 — `ellSeg`.
fn ell_seg(s1l1: i32, s1l2: i32, t: i32) -> i32 {
    if s1l1 == t {
        if s1l2 == t {
            return -1;
        }
        return 0;
    }
    1
}

/// ortho.c:569-629 — `segCmp`.
fn segcmp(s1: &Segment, s2: &Segment, t1: i32, t2: i32) -> i32 {
    // no overlap
    if s1.p.1 < s2.p.0 || s1.p.0 > s2.p.1 {
        return 0;
    }
    // left endpoint of S2 inside S1
    if s1.p.0 < s2.p.0 && s2.p.0 < s1.p.1 {
        return overlap_seg(s1, s2, t1, t2);
    }
    // left endpoint of S1 inside S2
    if s2.p.0 < s1.p.0 && s1.p.0 < s2.p.1 {
        return -1 * overlap_seg(s2, s1, t1, t2);
    }
    if s1.p.0 == s2.p.0 {
        if s1.p.1 < s2.p.1 {
            if s1.l2 == t1 {
                return eq_end_seg(s2.l1, s1.l1, t1, t2);
            }
            return -1 * eq_end_seg(s2.l1, s1.l1, t1, t2);
        }
        if s1.p.1 > s2.p.1 {
            if s2.l2 == t2 {
                return eq_end_seg(s1.l1, s2.l1, t1, t2);
            }
            return -1 * eq_end_seg(s1.l1, s2.l1, t1, t2);
        }
        if s1.l1 == s2.l1 && s1.l2 == s2.l2 {
            return 0;
        }
        if s2.l1 == s2.l2 {
            if s2.l1 == t1 {
                return 1;
            }
            if s2.l1 == t2 {
                return -1;
            }
            if s1.l1 != t1 && s1.l2 != t1 {
                return 1;
            }
            if s1.l1 != t2 && s1.l2 != t2 {
                return -1;
            }
            return 0;
        }
        if s2.l1 == t1 && s2.l2 == t2 {
            if s1.l1 != t1 && s1.l2 == t2 {
                return 1;
            }
            if s1.l1 == t1 && s1.l2 != t2 {
                return -1;
            }
            return 0;
        }
        if s2.l2 == t1 && s2.l1 == t2 {
            if s1.l2 != t1 && s1.l1 == t2 {
                return 1;
            }
            if s1.l2 == t1 && s1.l1 != t2 {
                return -1;
            }
            return 0;
        }
        if s2.l1 == B_NODE && s2.l2 == t1 {
            return ell_seg(s1.l1, s1.l2, t1);
        }
        if s2.l1 == B_NODE && s2.l2 == t2 {
            return -1 * ell_seg(s1.l1, s1.l2, t2);
        }
        if s2.l1 == t1 && s2.l2 == B_NODE {
            return ell_seg(s1.l2, s1.l1, t1);
        }
        // S2.l1 == T2 && S2.l2 == B_NODE
        return -1 * ell_seg(s1.l2, s1.l1, t2);
    }
    if s1.p.1 == s2.p.0 {
        if s1.l2 == s2.l1 {
            return 0;
        }
        if s1.l2 == t2 {
            return 1;
        }
        return -1;
    }
    // S1.p.p1 == S2.p.p2
    if s1.l1 == s2.l2 {
        return 0;
    }
    if s1.l1 == t2 {
        return 1;
    }
    -1
}

/// ortho.c:646-654 — `seg_cmp` (`-2` is the incomparable agerrorf arm).
fn seg_cmp(s1: &Segment, s2: &Segment) -> i32 {
    if s1.is_vert != s2.is_vert || s1.comm_coord != s2.comm_coord {
        crate::common::err_stderr("incomparable segments !! -- Aborting\n");
        return -2;
    }
    if s1.is_vert {
        segcmp(s1, s2, B_RIGHT, B_LEFT)
    } else {
        segcmp(s1, s2, B_DOWN, B_UP)
    }
}

/// ortho.c:656-677 — `add_edges_in_G`.
fn add_edges_in_g(chan: &mut Channel, segs: &[Segment]) -> i32 {
    let size = chan.seg_list.len();
    let g = chan.g.as_mut().expect("create_graphs ran");
    let seg_at = |k: usize| &segs[chan.seg_list[k]];
    for x in 0..size {
        if x + 1 >= size {
            break;
        }
        for y in (x + 1)..size {
            let cmp = seg_cmp(seg_at(x), seg_at(y));
            if cmp == -2 {
                return -1;
            } else if cmp > 0 {
                g.insert_edge(x, y);
            } else if cmp == -1 {
                g.insert_edge(y, x);
            }
        }
    }
    0
}

/// ortho.c:1005-1048 — `assignTracks`.
fn assign_tracks(mp: &mut Maze, segs: &mut [Segment]) -> i32 {
    // create the graphs for each channel (ortho.c:518-533)
    create_graphs(&mut mp.hchans);
    create_graphs(&mut mp.vchans);

    // add edges between non-parallel segments (ortho.c:679-694)
    if add_np_edges(&mut mp.hchans, segs) != 0 {
        return -1;
    }
    if add_np_edges(&mut mp.vchans, segs) != 0 {
        return -1;
    }
    

    // add edges between parallel segments + remove appropriate edges
    if add_p_edges_dict(mp, false, segs) != 0 {
        return -1;
    }
    if add_p_edges_dict(mp, true, segs) != 0 {
        return -1;
    }

    
    // assign the tracks after a top sort (ortho.c:505-516)
    assign_track_no(&mut mp.hchans, segs);
    assign_track_no(&mut mp.vchans, segs);
    0
}

/// ortho.c:679-694 — `add_np_edges`.
fn add_np_edges(chans: &mut ChanDict, segs: &[Segment]) -> i32 {
    let items: Vec<usize> = chans.flatten();
    for item_ix in items {
        let n_chans = chans.arena[item_ix].chans.arena.len();
        for ci in 0..n_chans {
            let empty = chans.arena[item_ix].chans.arena[ci].seg_list.is_empty();
            if empty {
                continue;
            }
            let verdict = add_edges_in_g(&mut chans.arena[item_ix].chans.arena[ci], segs);
            if verdict != 0 {
                return -1;
            }
        }
    }
    0
}

/// ortho.c:505-516 — `assignTrackNo`.
fn assign_track_no(chans: &mut ChanDict, segs: &mut [Segment]) {
    let items: Vec<usize> = chans.flatten();
    for item_ix in items {
        let n_chans = chans.arena[item_ix].chans.arena.len();
        for ci in 0..n_chans {
            let (ids, orders) = {
                let chan = &mut chans.arena[item_ix].chans.arena[ci];
                if chan.seg_list.is_empty() {
                    continue;
                }
                let g = chan.g.as_mut().expect("graph");
                g.top_sort();
                let ids = chan.seg_list.clone();
                let orders: Vec<usize> = (0..ids.len()).map(|k| g.order(k) + 1).collect();
                (ids, orders)
            };
            for (k, &id) in ids.iter().enumerate() {
                segs[id].track_no = Some(orders[k]);
            }
        }
    }
}

/// ortho.c:696-700 — `next_seg` (the arena index form).
fn next_seg_ix(segs: &[Segment], ix: usize, dir: i32) -> Option<usize> {
    let seg = &segs[ix];
    if dir == 0 {
        seg.prev
    } else {
        seg.next
    }
}

/// ortho.c:702-731 — `propagate_prec`.
fn propagate_prec(segs: &[Segment], seg: &Segment, mut prec: i32, hops: i32, dir: i32) -> i32 {
    let mut cur_ix = arena_index(segs, seg);
    for _x in 1..=hops {
        let current = &segs[cur_ix];
        let next_ix = next_seg_ix(segs, cur_ix, dir).expect("next_seg");
        let next = &segs[next_ix];
        if !current.is_vert {
            if next.comm_coord == current.p.0 {
                if current.l1 == B_UP {
                    prec *= -1;
                }
            } else if current.l2 == B_DOWN {
                prec *= -1;
            }
        } else if next.comm_coord == current.p.0 {
            if current.l1 == B_RIGHT {
                prec *= -1;
            }
        } else if current.l2 == B_LEFT {
            prec *= -1;
        }
        cur_ix = next_ix;
    }
    prec
}

/// [`propagate_prec`] in arena-index form.
fn propagate_prec_ix(segs: &[Segment], seg_ix: usize, prec: i32, hops: i32, dir: i32) -> i32 {
    propagate_prec(segs, &segs[seg_ix], prec, hops, dir)
}


/// ortho.c:733-739 — `is_parallel`.
fn is_parallel(s1: &Segment, s2: &Segment) -> bool {
    debug_assert!(s1.comm_coord == s2.comm_coord);
    s1.p == s2.p && s1.l1 == s2.l1 && s1.l2 == s2.l2
}

/// ortho.c:746-772 — `decide_point` (`Err` = the seg_cmp incomparable arm).
fn decide_point(segs: &[Segment], si_ix: usize, sj_ix: usize, dir1: i32, dir2: i32) -> Result<(i32, i32), ()> {
    let mut ans = 0i32;
    let (mut a, mut b) = (si_ix, sj_ix);
    loop {
        let (np1, np2) = (next_seg_ix(segs, a, dir1), next_seg_ix(segs, b, dir2));
        match (np1, np2) {
            (Some(n1), Some(n2)) if is_parallel(&segs[n1], &segs[n2]) => {
                ans += 1;
                a = n1;
                b = n2;
            }
            (np1, np2) => {
                let Some(n1) = np1 else {
                    return Ok((ans, 0)); // `if (!np1) prec = 0`
                };
                if np2.is_none() {
                    // C: `assert(0); /* FIXME */` — the ref build would abort
                    panic!("ortho.c:760 decide_point assert(0) (the C FIXME)");
                }
                let temp = seg_cmp(&segs[n1], &segs[np2.unwrap()]);
                if temp == -2 {
                    return Err(());
                }
                let prec = propagate_prec_ix(segs, n1, temp, ans + 1, 1 - dir1);
                return Ok((ans, prec));
            }
        }
    }
}

/// The channel (dict item ix, channel arena ix) a segment lives in.
type ChanRef = (usize, usize);

fn seg_channel(mp: &mut Maze, seg: &Segment) -> ChanRef {
    if seg.is_vert {
        mp.vchans
            .search(seg.comm_coord, seg.p)
            .expect("chanSearch (seg_channel)")
    } else {
        mp.hchans
            .search(seg.comm_coord, seg.p)
            .expect("chanSearch (seg_channel)")
    }
}

/// ortho.c:774-888 — `set_parallel_edges` (the lattice's edge setter along a
/// parallel run; the per-hop branch pairs are C's, verbatim).
fn set_parallel_edges(
    segs: &[Segment],
    seg1_ix: usize,
    seg2_ix: usize,
    dir1: i32,
    dir2: i32,
    hops: i32,
    mp: &mut Maze,
) {
    let mut s1 = seg1_ix;
    let mut s2 = seg2_ix;
    // insert_edge(chan->G, seg1->ind_no, seg2->ind_no)
    {
        let (a, b) = (segs[s1].ind_no.expect("ind_no"), segs[s2].ind_no.expect("ind_no"));
        let chan = seg_channel(mp, &segs[s1]);
        insert_into(mp, &segs[s1], chan, a, b);
    }
    for _x in 1..=hops {
        let prev1_ix = match next_seg_ix(segs, s1, dir1) {
            Some(p) => p,
            None => break,
        };
        let prev2_ix = match next_seg_ix(segs, s2, dir2) {
            Some(p) => p,
            None => break,
        };
        let seg1 = &segs[s1];
        let prev1 = &segs[prev1_ix];
        let exists = {
            let chan = seg_channel(mp, seg1);
            if seg1.is_vert {
                let (item_ix, chan_ix) = chan;
                mp.vchans.arena[item_ix].chans.arena[chan_ix]
                    .g
                    .as_ref()
                    .expect("graph")
                    .edge_exists(
                        seg1.ind_no.expect("ind_no"),
                        segs[s2].ind_no.expect("ind_no"),
                    )
            } else {
                let (item_ix, chan_ix) = chan;
                mp.hchans.arena[item_ix].chans.arena[chan_ix]
                    .g
                    .as_ref()
                    .expect("graph")
                    .edge_exists(
                        seg1.ind_no.expect("ind_no"),
                        segs[s2].ind_no.expect("ind_no"),
                    )
            }
        };
        // nchan = chanSearch(mp->{v,h}chans, prev1) — the OTHER dict
        let nchan = if !seg1.is_vert {
            mp.vchans
                .search(prev1.comm_coord, prev1.p)
                .expect("chanSearch (set_parallel_edges)")
        } else {
            mp.hchans
                .search(prev1.comm_coord, prev1.p)
                .expect("chanSearch (set_parallel_edges)")
        };
        let (a, b) = if !seg1.is_vert {
            let l1 = seg1.l1;
            let l2 = seg1.l2;
            let c1 = prev1.comm_coord == seg1.p.0;
            if c1 {
                if l1 == B_UP {
                    if exists {
                        (prev2_ix, prev1_ix)
                    } else {
                        (prev1_ix, prev2_ix)
                    }
                } else if exists {
                    (prev1_ix, prev2_ix)
                } else {
                    (prev2_ix, prev1_ix)
                }
            } else if l2 == B_UP {
                if exists {
                    (prev1_ix, prev2_ix)
                } else {
                    (prev2_ix, prev1_ix)
                }
            } else if exists {
                (prev2_ix, prev1_ix)
            } else {
                (prev1_ix, prev2_ix)
            }
        } else {
            let l1 = seg1.l1;
            let l2 = seg1.l2;
            let c1 = prev1.comm_coord == seg1.p.0;
            if c1 {
                if l1 == B_LEFT {
                    if exists {
                        (prev1_ix, prev2_ix)
                    } else {
                        (prev2_ix, prev1_ix)
                    }
                } else if exists {
                    (prev2_ix, prev1_ix)
                } else {
                    (prev1_ix, prev2_ix)
                }
            } else if l2 == B_LEFT {
                if exists {
                    (prev2_ix, prev1_ix)
                } else {
                    (prev1_ix, prev2_ix)
                }
            } else if exists {
                (prev1_ix, prev2_ix)
            } else {
                (prev2_ix, prev1_ix)
            }
        };
        let (a, b) = (
            segs[a].ind_no.expect("ind_no"),
            segs[b].ind_no.expect("ind_no"),
        );
        insert_into(mp, &segs[prev1_ix], nchan, a, b);
        s1 = prev1_ix;
        s2 = prev2_ix;
    }
}

/// The arena index of a slice element (the pointer subtraction stand-in).
fn arena_index(segs: &[Segment], seg: &Segment) -> usize {
    let base = segs.as_ptr() as usize;
    let at = seg as *const Segment as usize;
    (at - base) / std::mem::size_of::<Segment>()
}

/// `insert_edge(chan->G, a, b)` through the dicts (the segment's orientation
/// picks the dict, exactly like `chanSearch`).
fn insert_into(mp: &mut Maze, seg: &Segment, chan: ChanRef, a: usize, b: usize) {
    let (item_ix, chan_ix) = chan;
    let chans = if seg.is_vert {
        &mut mp.vchans.arena[item_ix].chans
    } else {
        &mut mp.hchans.arena[item_ix].chans
    };
    let g = chans.arena[chan_ix].g.as_mut().expect("graph");
    g.insert_edge(a, b);
}

/// ortho.c:890-911 — `removeEdge`.
fn remove_edge(segs: &[Segment], seg1_ix: usize, seg2_ix: usize, dir: i32, mp: &mut Maze) {
    let mut ptr1 = seg1_ix;
    let mut ptr2 = seg2_ix;
    loop {
        let (n1, n2) = (next_seg_ix(segs, ptr1, 1), next_seg_ix(segs, ptr2, dir));
        match (n1, n2) {
            (Some(a), Some(b)) if is_parallel(&segs[a], &segs[b]) => {
                ptr1 = a;
                ptr2 = b;
            }
            _ => break,
        }
    }
    let found = seg_channel(mp, &segs[ptr1]);
    let (item_ix, chan_ix) = found;
    let chans = if segs[ptr1].is_vert {
        &mut mp.vchans.arena[item_ix].chans
    } else {
        &mut mp.hchans.arena[item_ix].chans
    };
    let chan = &mut chans.arena[chan_ix];
    let g = chan.g.as_mut().expect("graph");
    g.remove_redge(
        segs[ptr1].ind_no.expect("ind_no"),
        segs[ptr2].ind_no.expect("ind_no"),
    );
}

/// ortho.c:913-1003 — `addPEdges` over ONE channel (the parallel-pair
/// lattice).
fn add_p_edges_chan(mp: &mut Maze, vert: bool, item_ix: usize, ci: usize, segs: &mut [Segment]) -> i32 {
    let size = if vert {
        mp.vchans.arena[item_ix].chans.arena[ci].seg_list.len()
    } else {
        mp.hchans.arena[item_ix].chans.arena[ci].seg_list.len()
    };
    if size == 0 {
        return 0;
    }
    for i in 0..size {
        if i + 1 >= size {
            break;
        }
        for j in (i + 1)..size {
            let (id_i, id_j) = if vert {
                (
                    mp.vchans.arena[item_ix].chans.arena[ci].seg_list[i],
                    mp.vchans.arena[item_ix].chans.arena[ci].seg_list[j],
                )
            } else {
                (
                    mp.hchans.arena[item_ix].chans.arena[ci].seg_list[i],
                    mp.hchans.arena[item_ix].chans.arena[ci].seg_list[j],
                )
            };
            // `if (!edge_exists(G,i,j) && !edge_exists(G,j,i))`
            {
                let g = if vert {
                    mp.vchans.arena[item_ix].chans.arena[ci].g.as_ref().expect("graph")
                } else {
                    mp.hchans.arena[item_ix].chans.arena[ci].g.as_ref().expect("graph")
                };
                if g.edge_exists(i, j) || g.edge_exists(j, i) {
                    continue;
                }
            }
            if !is_parallel(&segs[id_i], &segs[id_j]) {
                continue;
            }
            // get_directions (ortho.c:935-950)
            let dir = {
                let prev_i = segs[id_i].prev;
                let prev_j = segs[id_j].prev;
                if prev_i.is_none() {
                    if prev_j.is_none() {
                        0
                    } else {
                        1
                    }
                } else if prev_j.is_none() {
                    1
                } else if segs[prev_i.unwrap()].comm_coord == segs[prev_j.unwrap()].comm_coord {
                    0
                } else {
                    1
                }
            };
            let (hops_a, prec1) = match decide_point(segs, id_i, id_j, 0, dir) {
                Ok(v) => v,
                Err(()) => return -1,
            };
            let (hops_b, prec2) = match decide_point(segs, id_i, id_j, 1, 1 - dir) {
                Ok(v) => v,
                Err(()) => return -1,
            };

            // the precedence lattice (ortho.c:965-996)
            if prec1 == -1 {
                set_parallel_edges(segs, id_j, id_i, dir, 0, hops_a, mp);
                set_parallel_edges(segs, id_j, id_i, 1 - dir, 1, hops_b, mp);
                if prec2 == 1 {
                    remove_edge(segs, id_i, id_j, 1 - dir, mp);
                }
            } else if prec1 == 0 {
                if prec2 == -1 {
                    set_parallel_edges(segs, id_j, id_i, dir, 0, hops_a, mp);
                    set_parallel_edges(segs, id_j, id_i, 1 - dir, 1, hops_b, mp);
                } else if prec2 == 0 || prec2 == 1 {
                    set_parallel_edges(segs, id_i, id_j, 0, dir, hops_a, mp);
                    set_parallel_edges(segs, id_i, id_j, 1, 1 - dir, hops_b, mp);
                }
            } else if prec1 == 1 {
                set_parallel_edges(segs, id_i, id_j, 0, dir, hops_a, mp);
                set_parallel_edges(segs, id_i, id_j, 1, 1 - dir, hops_b, mp);
                if prec2 == -1 {
                    remove_edge(segs, id_i, id_j, 1 - dir, mp);
                }
            }
        }
    }
    0
}

/// ortho.c:1005-1018 — `add_p_edges`: the dtflatten walk over the LIVE
/// spine.  The walk's own chanSearch calls (inside set_parallel_edges/
/// removeEdge) dtmatch the same dicts, which UNFLATTENs and splays the tree
/// under the walk, rewriting the `right` links `dtlink` reads — so a
/// snapshot of the flatten order does NOT reproduce C: whole chanItems are
/// skipped (or revisited) exactly as the splay history dictates.  The
/// successor links are therefore RE-READ after every channel's processing.
fn add_p_edges_dict(mp: &mut Maze, vert: bool, segs: &mut [Segment]) -> i32 {
    // the walk must not hold borrows into the dict across the per-channel
    // work (which mutates both dicts through mp), so the spine is walked by
    // raw node indices with re-reads through short-lived borrows
    fn dict_of(mp: &Maze, vert: bool) -> &ChanDict {
        if vert {
            &mp.vchans
        } else {
            &mp.hchans
        }
    }
    dict_of_mut(mp, vert).flatten();
    let mut cur = dict_of(mp, vert).tree_root();
    while cur != NIL {
        let item_ix = dict_of(mp, vert).tree_item_of(cur);
        // `for (l2 = dtflatten(lp); ...)` — the inner spine at entry
        dict_of_mut(mp, vert).flatten_item(item_ix);
        let mut cur2 = dict_of(mp, vert).item_tree_root(item_ix);
        while cur2 != NIL {
            let ci = dict_of(mp, vert).item_channel_of(item_ix, cur2);
            if add_p_edges_chan(mp, vert, item_ix, ci, segs) != 0 {
                return -1;
            }
            // RE-READ: the splay history may have rewritten the link
            cur2 = dict_of(mp, vert).item_tree_next(item_ix, cur2);
        }
        cur = dict_of(mp, vert).tree_next(cur);
    }
    0
}

fn dict_of_mut(mp: &mut Maze, vert: bool) -> &mut ChanDict {
    if vert {
        &mut mp.vchans
    } else {
        &mut mp.hchans
    }
}

/// ortho.c:1050-1058 — `vtrack`.
fn vtrack(seg: &Segment, mp: &mut Maze) -> f64 {
    let (item_ix, chan_ix) = mp
        .vchans
        .search(seg.comm_coord, seg.p)
        .expect("chanSearch (vtrack)");
    let chan = &mp.vchans.arena[item_ix].chans.arena[chan_ix];
    let denom = chan.seg_list.len() as f64 + 1.0;
    let track_no = seg.track_no.expect("track_no assigned") as f64;
    let f = track_no / denom;
    let bb = mp.cells[chan.cp].bb;
    bb.0.0 + f * (bb.1 .0 - bb.0.0)
}

/// ortho.c:1060-1067 — `htrack`.
fn htrack(seg: &Segment, mp: &mut Maze) -> f64 {
    let (item_ix, chan_ix) = mp
        .hchans
        .search(seg.comm_coord, seg.p)
        .expect("chanSearch (htrack)");
    let chan = &mp.hchans.arena[item_ix].chans.arena[chan_ix];
    let denom = chan.seg_list.len() as f64 + 1.0;
    let track_no = seg.track_no.expect("track_no assigned") as f64;
    let f = 1.0 - track_no / denom;
    let bb = mp.cells[chan.cp].bb;
    (bb.0.1 + f * (bb.1 .1 - bb.0.1)).round()
}

/// ortho.c:1069-1122 — `attachOrthoEdges`' polyline build (the caller
/// installs through clip_and_install's ORTHO arm).
fn attach_points(route: &[usize], segs: &mut [Segment], mp: &mut Maze, p1: Pt, q1: Pt) -> Option<Vec<Pt>> {
    let Some(&first_ix) = route.first() else {
        return None; // `if (seg == NULL) continue` — the straight-shot case
    };
    let mut ispline: Vec<Pt> = Vec::with_capacity(1 + 3 * route.len());
    let mut p;
    if segs[first_ix].is_vert {
        p = (vtrack(&segs[first_ix], mp), p1.1);
    } else {
        p = (p1.0, htrack(&segs[first_ix], mp));
    }
    ispline.push(p);
    ispline.push(p);

    let mut last_ix = first_ix;
    for &ix in route.iter().skip(1) {
        last_ix = ix;
        if segs[ix].is_vert {
            p.0 = vtrack(&segs[ix], mp);
        } else {
            p.1 = htrack(&segs[ix], mp);
        }
        ispline.push(p);
        ispline.push(p);
        ispline.push(p);
    }

    {
        let seg = &segs[last_ix];
        if seg.is_vert {
            p = (vtrack(seg, mp), q1.1);
        } else {
            p = (q1.0, htrack(seg, mp));
        }
    }
    ispline.push(p);
    ispline.push(p);
    Some(ispline)
}

/// The ortho router's input (the caller's projection of the model state —
/// support stays below the engines, design §5).
pub(crate) struct OrthoInput<'a> {
    /// `ND_coord(n)` per node, creation order.
    pub coords: &'a [Pt],
    /// `(ND_xsize(n), ND_ysize(n))` per node.
    pub sizes: &'a [(f64, f64)],
    /// per edge: tail/head NODE indices.
    pub tails: &'a [usize],
    pub heads: &'a [usize],
    /// per edge: `ND_coord + ED_*_port.p`.
    pub tail_pt: &'a [Pt],
    pub head_pt: &'a [Pt],
    /// the `es` construction walk (ortho.c:1245-1252): edge indices ordered
    /// tail node order, then per-tail out-edge order — the array C sorts, so
    /// `edgecmp` ties keep THIS order (the epair sort is the stable glibc
    /// mergesort).
    pub edges: &'a [usize],
}

/// The ortho router's output: per edge (root-edge order), the routed
/// polyline (`None` = C's unrouted edge — the straight-shot empty route or
/// an abandoned pass).
pub(crate) struct OrthoRoutes {
    /// per es position: the routed polyline (`None` = C's unrouted edge).
    pub poly: Vec<Option<Vec<Pt>>>,
    /// per es position: the ROOT-EDGE index the route belongs to (the es
    /// sort permutes; the caller installs by THIS index).
    pub edge_of: Vec<usize>,
}

/// `orthoEdges` (ortho.c:1161-1291) reduced to the data seam: returns each
/// edge's polyline, or `None` when `mkMaze` failed (C's -1 — the caller
/// falls back to straight lines with NO diagnostic).
pub(crate) fn ortho_routes(input: &OrthoInput) -> Option<OrthoRoutes> {
    // osage's Concentrate is false — the PointSet pre-pass is dead (ortho.c
    // :1165-1231's concentrate arm), and so is the `Nop == 2` skip.
    let mut rng = Lcg48::new(173);
    let mut mp = maze::mk_maze(input.coords, input.sizes, &mut rng)?;
    

    // store the edges to be routed in es, along with their lengths — the
    // walk is `for n in agfstnode..: for e in agfstout..:` (ortho.c:1245),
    // so the array the sort sees is in `input.edges` order
    let mut es: Vec<Epair> = Vec::with_capacity(input.edges.len());
    for &i in input.edges {
        let tail = input.tails[i];
        let head = input.heads[i];
        let p = input.coords[tail];
        let q = input.coords[head];
        let d = (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2);
        es.push(Epair { d, e: i });
    }

    // qsort(es, n_edges, sizeof(epair_t), edgecmp) — the shared glibc
    // transcription (16-byte elements ride the same direct mergesort)
    glibc_qsort(&mut es, |a, b| {
        if a.d > b.d {
            1
        } else if a.d < b.d {
            -1
        } else {
            0
        }
    });

    
    let ncells = mp.cells.len();
    let gstart = mp.sg.nnodes();
    let mut pq = maze::pq_gen(mp.sg.nnodes() + 2);
    let sn = gstart;
    let dn = gstart + 1;

    // per edge (shortest first): the maze route
    let mut routes = Routes::default();
    let mut abandoned = false;
    for ep in es.iter() {
        let e = ep.e;
        let start = ncells + input.tails[e];
        let dest = ncells + input.heads[e];

        let (start_sides, dest_sides) = (mp.cell(start).sides.clone(), mp.cell(dest).sides.clone());
        if start == dest {
            add_loop(&mut mp.sg, start, dn, sn, &start_sides);
        } else {
            add_node_edges(&mut mp.sg, dn, &dest_sides);
            add_node_edges(&mut mp.sg, sn, &start_sides);
        }
        if short_path(&mut pq, &mut mp.sg, dn, sn).is_err() {
            // C: `PQfree(pq); goto orthofinish;` — the earlier routes keep
            // their splines, the rest fall back
            abandoned = true;
            break;
        }
        let route = {
            // the split borrow: convert reads `mp`'s cells through a shared
            // reborrow while mutating `mp.sg` (disjoint fields, but the
            // Maze::cell accessor hides the split — clone the arena first)
            let sg = std::mem::take(&mut mp.sg);
            let mut sg = sg;
            let r = convert_sp_to_route(&mut sg, &mp, sn, dn);
            mp.sg = sg;
            r
        };
        routes.push_route(route);
        maze::reset(&mut mp.sg);
    }
    if abandoned {
        while routes.per_edge.len() < es.len() {
            routes.per_edge.push(Vec::new());
        }
    }

    mp.hchans = extract_hchans(&mut mp);
    mp.vchans = extract_vchans(&mut mp);
    
    assign_segs(&mut routes, &mut mp);
    
    if assign_tracks(&mut mp, &mut routes.segs) != 0 {
        // C: `goto orthofinish` — no attach; every edge falls back
        return Some(OrthoRoutes {
            poly: vec![None; es.len()],
            edge_of: es.iter().map(|ep| ep.e).collect(),
        });
    }



    // attachOrthoEdges (the route index IS the es position — per_edge is in
    // es order)
    let mut poly: Vec<Option<Vec<Pt>>> = Vec::with_capacity(es.len());
    for (rte_ix, ep) in es.iter().enumerate() {
        let e = ep.e;
        let p1 = input.tail_pt[e];
        let q1 = input.head_pt[e];
        poly.push(attach_points(
            &routes.per_edge[rte_ix],
            &mut routes.segs,
            &mut mp,
            p1,
            q1,
        ));
    }
    Some(OrthoRoutes {
        poly,
        edge_of: es.iter().map(|ep| ep.e).collect(),
    })
}


