//! `lib/ortho/partition.c` + `trapezoid.c` (+ `trap.h`) — Seidel's
use crate::common::rng::Lcg48;
pub(crate) const C_EPS: f64 = 1.0e-7;
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Segment {
    pub v0: Pt,
    pub v1: Pt,
    pub is_inserted: bool,
    pub root0: usize,
    pub root1: usize,
    pub next: i32,
    pub prev: i32,
}
pub(crate) type Pt = (f64, f64);
#[derive(Clone, Debug, Default)]
pub(crate) struct Trap {
    pub lseg: i32,
    pub rseg: i32,
    pub hi: Pt,
    pub lo: Pt,
    pub u0: usize,
    pub u1: usize,
    pub d0: usize,
    pub d1: usize,
    pub sink: usize,
    pub usave: usize,
    pub uside: i32,
    pub is_valid: bool,
}
#[inline]
pub(crate) fn is_valid_trap(index: usize) -> bool {
    index != 0 && index != usize::MAX
}
#[inline]
fn fp_equal(s: f64, t: f64) -> bool {
    (s - t).abs() <= C_EPS
}
fn equal_to(v0: Pt, v1: Pt) -> bool {
    fp_equal(v0.1, v1.1) && fp_equal(v0.0, v1.0)
}
fn greater_than(v0: Pt, v1: Pt) -> bool {
    if v0.1 > v1.1 + C_EPS {
        true
    } else if v0.1 < v1.1 - C_EPS {
        false
    } else {
        v0.0 > v1.0
    }
}
fn greater_than_equal_to(v0: Pt, v1: Pt) -> bool {
    greater_than(v0, v1) || equal_to(v0, v1)
}
fn less_than(v0: Pt, v1: Pt) -> bool {
    !greater_than_equal_to(v0, v1)
}
fn cross(v0: Pt, v1: Pt, v2: Pt) -> f64 {
    (v1.0 - v0.0) * (v2.1 - v0.1) - (v1.1 - v0.1) * (v2.0 - v0.0)
}
fn max_(v0: Pt, v1: Pt) -> Pt {
    if v0.1 > v1.1 + C_EPS {
        return v0;
    }
    if fp_equal(v0.1, v1.1) {
        if v0.0 > v1.0 + C_EPS {
            return v0;
        }
        return v1;
    }
    v1
}
fn min_(v0: Pt, v1: Pt) -> Pt {
    if v0.1 < v1.1 - C_EPS {
        return v0;
    }
    if fp_equal(v0.1, v1.1) {
        if v0.0 < v1.0 {
            return v0;
        }
        return v1;
    }
    v1
}
#[derive(Clone, Copy, Default)]
struct MonChain {
    vnum: i32,
    next: i32,
    prev: i32,
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    marked: i32,
}
#[derive(Clone, Debug, Default)]
struct VertexChain {
    pt: Pt,
    /// Port of C's `LIST(vertex_t) vertex`: each entry is `(next, pos)`.
    vertex: Vec<(i32, i32)>,
}
fn dot(v0: Pt, v1: Pt) -> f64 {
    v0.0 * v1.0 + v0.1 * v1.1
}
fn cross_sine(v0: Pt, v1: Pt) -> f64 {
    v0.0 * v1.1 - v1.0 * v0.1
}
fn length(v0: Pt) -> f64 {
    v0.0.hypot(v0.1)
}
fn sub_pointf(p: Pt, q: Pt) -> Pt {
    (p.0 - q.0, p.1 - q.1)
}
fn perp(p: Pt) -> Pt {
    (-p.1, p.0)
}
fn get_angle(vp0: Pt, vpnext: Pt, vp1: Pt) -> f64 {
    let v0 = sub_pointf(vpnext, vp0);
    let v1 = sub_pointf(vp1, vp0);
    if cross_sine(v0, v1) >= 0.0 {
        dot(v0, v1) / length(v0) / length(v1)
    } else {
        -1.0 * dot(v0, v1) / length(v0) / length(v1) - 2.0
    }
}
struct MonoState {
    chain: Vec<MonChain>,
    mon: Vec<usize>,
    chain_idx: i32,
    mon_idx: usize,
}
impl MonoState {
    fn new_chain_element(&mut self) -> usize {
        self.chain_idx += 1;
        let i = self.chain_idx as usize;
        if i >= self.chain.len() {
            self.chain.resize(i + 1, MonChain::default());
        }
        i
    }
    fn newmon(&mut self) -> usize {
        self.mon_idx += 1;
        let i = self.mon_idx;
        if i >= self.mon.len() {
            self.mon.resize(i + 1, 0);
        }
        i
    }
}
fn convert(bb: ((f64, f64), (f64, f64)), flip: bool, ccw: bool, pts: &mut [Pt; 4]) {
    pts[0] = bb.0;
    pts[2] = bb.1;
    if ccw {
        pts[1] = (bb.1.0, bb.0.1);
        pts[3] = (bb.0.0, bb.1.1);
    } else {
        pts[1] = (bb.0.0, bb.1.1);
        pts[3] = (bb.1.0, bb.0.1);
    }
    if flip {
        for p in pts.iter_mut() {
            *p = perp(*p);
        }
    }
}
fn store(seg: &mut [Segment], first: usize, pts: &[Pt; 4]) -> usize {
    let last = first + 4 - 1;
    for (j, i) in (first..=last).enumerate() {
        if i == first {
            seg[i].next = (first + 1) as i32;
            seg[i].prev = last as i32;
        } else if i == last {
            seg[i].next = first as i32;
            seg[i].prev = (last - 1) as i32;
        } else {
            seg[i].next = i as i32 + 1;
            seg[i].prev = i as i32 - 1;
        }
        seg[i].is_inserted = false;
        let prev = seg[i].prev as usize;
        seg[prev].v1 = pts[j];
        seg[i].v0 = pts[j];
    }
    last + 1
}
fn gen_segments(
    cells: &[((f64, f64), (f64, f64))],
    bb: ((f64, f64), (f64, f64)),
    seg: &mut [Segment],
    flip: bool,
) {
    let mut pts = [(0.0, 0.0); 4];
    convert(bb, flip, true, &mut pts);
    let mut i = store(seg, 1, &pts);
    for cell in cells {
        convert(*cell, flip, false, &mut pts);
        i = store(seg, i, &pts);
    }
}
fn generate_random_ordering(n: usize, permute: &mut [usize], rng: &mut Lcg48) {
    for (i, p) in permute.iter_mut().enumerate().take(n) {
        *p = i + 1;
    }
    for i in 0..n {
        let j = (i as f64 + rng.next_f64() * (n - i) as f64) as usize;
        if j != i {
            permute.swap(i, j);
        }
    }
}
fn inside_polygon(t: &Trap, seg: &[Segment]) -> bool {
    if !t.is_valid {
        return false;
    }
    if t.lseg <= 0 || t.rseg <= 0 {
        return false;
    }
    let rseg = t.rseg as usize;
    if (!is_valid_trap(t.u0) && !is_valid_trap(t.u1))
        || (!is_valid_trap(t.d0) && !is_valid_trap(t.d1))
    {
        return greater_than(seg[rseg].v1, seg[rseg].v0);
    }
    false
}
fn get_vertex_positions(vert: &[VertexChain], v0: usize, v1: usize) -> (usize, usize) {
    let vp0 = &vert[v0];
    let vp1 = &vert[v1];
    let mut angle = -4.0f64;
    let mut tp = 0usize;
    for (i, &(next, _)) in vp0.vertex.iter().enumerate() {
        if next <= 0 {
            continue;
        }
        let temp = get_angle(vp0.pt, vert[next as usize].pt, vp1.pt);
        if temp > angle {
            angle = temp;
            tp = i;
        }
    }
    let mut angle = -4.0f64;
    let mut tq = 0usize;
    for (i, &(next, _)) in vp1.vertex.iter().enumerate() {
        if next <= 0 {
            continue;
        }
        let temp = get_angle(vp1.pt, vert[next as usize].pt, vp0.pt);
        if temp > angle {
            angle = temp;
            tq = i;
        }
    }
    (tp, tq)
}
fn make_new_monotone_poly(
    ms: &mut MonoState,
    vert: &mut [VertexChain],
    mcur: usize,
    v0: usize,
    v1: usize,
) -> usize {
    let mnew = ms.newmon();
    let (ip, iq) = get_vertex_positions(vert, v0, v1);
    if ip == 0 && vert[v0].vertex.is_empty() {
        vert[v0].vertex.push((0, 0));
    }
    if iq == 0 && vert[v1].vertex.is_empty() {
        vert[v1].vertex.push((0, 0));
    }
    let p = vert[v0].vertex[ip].1 as usize;
    let q = vert[v1].vertex[iq].1 as usize;
    let i = ms.new_chain_element();
    let j = ms.new_chain_element();
    ms.chain[i].vnum = v0 as i32;
    ms.chain[j].vnum = v1 as i32;
    let chain = &mut ms.chain;
    let pn = chain[p].next;
    let qprev = chain[q].prev;
    chain[i].next = pn;
    chain[pn as usize].prev = i as i32;
    chain[i].prev = j as i32;
    chain[j].next = i as i32;
    chain[j].prev = qprev;
    chain[qprev as usize].next = j as i32;
    chain[p].next = q as i32;
    chain[q].prev = p as i32;
    vert[v0].vertex[ip].0 = v1 as i32;
    let next_vnum = chain[chain[i].next as usize].vnum;
    vert[v0].vertex.push((next_vnum, i as i32));
    vert[v1].vertex.push((v0 as i32, j as i32));
    ms.mon[mcur] = p;
    ms.mon[mnew] = i;
    mnew
}
fn traverse_polygon(
    ms: &mut MonoState,
    vert: &mut [VertexChain],
    visited: &mut [bool],
    decomp: &mut Vec<((f64, f64), (f64, f64))>,
    seg: &[Segment],
    tr: &[Trap],
    mcur: usize,
    trnum: usize,
    from: usize,
    flip: bool,
    dir: i32,
) {
    if !is_valid_trap(trnum) || visited[trnum] {
        return;
    }
    let t = tr[trnum].clone();
    visited[trnum] = true;
    if t.hi.1 > t.lo.1 + C_EPS
        && fp_equal(seg[t.lseg as usize].v0.0, seg[t.lseg as usize].v1.0)
        && fp_equal(seg[t.rseg as usize].v0.0, seg[t.rseg as usize].v1.0)
    {
        let newbox = if flip {
            (
                (t.lo.1, -seg[t.rseg as usize].v0.0),
                (t.hi.1, -seg[t.lseg as usize].v0.0),
            )
        } else {
            (
                (seg[t.lseg as usize].v0.0, t.lo.1),
                (seg[t.rseg as usize].v0.0, t.hi.1),
            )
        };
        decomp.push(newbox);
    }
    if !is_valid_trap(t.u0) && !is_valid_trap(t.u1) {
        if is_valid_trap(t.d0) && is_valid_trap(t.d1) {
            let v0 = tr[t.d1 as usize].lseg as usize;
            let v1 = t.lseg as usize;
            if from == t.d1 {
                let mnew = make_new_monotone_poly(ms, vert, mcur, v1, v0);
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mnew, t.d0, trnum, flip, TR_FROM_UP,
                );
            } else {
                let mnew = make_new_monotone_poly(ms, vert, mcur, v0, v1);
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mnew, t.d1, trnum, flip, TR_FROM_UP,
                );
            }
        } else {
            traverse_polygon(
                ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
            );
            traverse_polygon(
                ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
            );
            traverse_polygon(
                ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
            );
            traverse_polygon(
                ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
            );
        }
    } else if !is_valid_trap(t.d0) && !is_valid_trap(t.d1) {
        if is_valid_trap(t.u0) && is_valid_trap(t.u1) {
            let v0 = t.rseg as usize;
            let v1 = tr[t.u0 as usize].rseg as usize;
            if from == t.u1 {
                let mnew = make_new_monotone_poly(ms, vert, mcur, v1, v0);
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mnew, t.u0, trnum, flip, TR_FROM_DN,
                );
            } else {
                let mnew = make_new_monotone_poly(ms, vert, mcur, v0, v1);
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mnew, t.u1, trnum, flip, TR_FROM_DN,
                );
            }
        } else {
            traverse_polygon(
                ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
            );
            traverse_polygon(
                ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
            );
            traverse_polygon(
                ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
            );
            traverse_polygon(
                ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
            );
        }
    } else if is_valid_trap(t.u0) && is_valid_trap(t.u1) {
        if is_valid_trap(t.d0) && is_valid_trap(t.d1) {
            let v0 = tr[t.d1 as usize].lseg as usize;
            let v1 = tr[t.u0 as usize].rseg as usize;
            if (dir == TR_FROM_DN && t.d1 == from) || (dir == TR_FROM_UP && t.u1 == from) {
                let mnew = make_new_monotone_poly(ms, vert, mcur, v1, v0);
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mnew, t.u0, trnum, flip, TR_FROM_DN,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mnew, t.d0, trnum, flip, TR_FROM_UP,
                );
            } else {
                let mnew = make_new_monotone_poly(ms, vert, mcur, v0, v1);
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mnew, t.u1, trnum, flip, TR_FROM_DN,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mnew, t.d1, trnum, flip, TR_FROM_UP,
                );
            }
        } else {
            if equal_to(t.lo, seg[t.lseg as usize].v1) {
                let v0 = tr[t.u0 as usize].rseg as usize;
                let v1 = seg[t.lseg as usize].next as usize;
                if dir == TR_FROM_UP && t.u0 == from {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v1, v0);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d0, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u1, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d1, trnum, flip, TR_FROM_UP,
                    );
                } else {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v0, v1);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u0, trnum, flip, TR_FROM_DN,
                    );
                }
            } else {
                let v0 = t.rseg as usize;
                let v1 = tr[t.u0 as usize].rseg as usize;
                if dir == TR_FROM_UP && t.u1 == from {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v1, v0);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d1, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d0, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u0, trnum, flip, TR_FROM_DN,
                    );
                } else {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v0, v1);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u1, trnum, flip, TR_FROM_DN,
                    );
                }
            }
        }
    } else if is_valid_trap(t.u0) || is_valid_trap(t.u1) {
        if is_valid_trap(t.d0) && is_valid_trap(t.d1) {
            if equal_to(t.hi, seg[t.lseg as usize].v0) {
                let v0 = tr[t.d1 as usize].lseg as usize;
                let v1 = t.lseg as usize;
                if !(dir == TR_FROM_DN && t.d0 == from) {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v1, v0);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d0, trnum, flip, TR_FROM_UP,
                    );
                } else {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v0, v1);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u1, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d1, trnum, flip, TR_FROM_UP,
                    );
                }
            } else {
                let v0 = tr[t.d1 as usize].lseg as usize;
                let v1 = seg[t.rseg as usize].next as usize;
                if dir == TR_FROM_DN && t.d1 == from {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v1, v0);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u1, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d0, trnum, flip, TR_FROM_UP,
                    );
                } else {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v0, v1);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d1, trnum, flip, TR_FROM_UP,
                    );
                }
            }
        } else {
            if equal_to(t.hi, seg[t.lseg as usize].v0) && equal_to(t.lo, seg[t.rseg as usize].v0) {
                let v0 = t.rseg as usize;
                let v1 = t.lseg as usize;
                if dir == TR_FROM_UP {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v1, v0);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d1, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d0, trnum, flip, TR_FROM_UP,
                    );
                } else {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v0, v1);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u1, trnum, flip, TR_FROM_DN,
                    );
                }
            } else if equal_to(t.hi, seg[t.rseg as usize].v1)
                && equal_to(t.lo, seg[t.lseg as usize].v1)
            {
                let v0 = seg[t.rseg as usize].next as usize;
                let v1 = seg[t.lseg as usize].next as usize;
                if dir == TR_FROM_UP {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v1, v0);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d1, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.d0, trnum, flip, TR_FROM_UP,
                    );
                } else {
                    let mnew = make_new_monotone_poly(ms, vert, mcur, v0, v1);
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u0, trnum, flip, TR_FROM_DN,
                    );
                    traverse_polygon(
                        ms, vert, visited, decomp, seg, tr, mnew, t.u1, trnum, flip, TR_FROM_DN,
                    );
                }
            } else {
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.u0, trnum, flip, TR_FROM_DN,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.d0, trnum, flip, TR_FROM_UP,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.u1, trnum, flip, TR_FROM_DN,
                );
                traverse_polygon(
                    ms, vert, visited, decomp, seg, tr, mcur, t.d1, trnum, flip, TR_FROM_UP,
                );
            }
        }
    }
}
const TR_FROM_UP: i32 = 1;
const TR_FROM_DN: i32 = 2;
fn monotonate_trapezoids(
    nsegs: usize,
    seg: &[Segment],
    tr: &[Trap],
    flip: bool,
) -> Vec<((f64, f64), (f64, f64))> {
    let mut decomp = Vec::new();
    let mut visited = vec![false; tr.len()];
    let chain = vec![MonChain::default(); tr.len()];
    let mut vert = vec![VertexChain::default(); nsegs + 1];
    let mon = vec![0usize; nsegs];
    let mut ms = MonoState {
        chain,
        mon,
        chain_idx: 0,
        mon_idx: 0,
    };
    let mut tr_start = tr.len();
    for (j, t) in tr.iter().enumerate() {
        if inside_polygon(t, seg) {
            tr_start = j;
            break;
        }
    }
    for i in 1..=nsegs {
        ms.chain[i] = MonChain {
            prev: seg[i].prev,
            next: seg[i].next,
            vnum: i as i32,
            marked: 0,
        };
        vert[i].pt = seg[i].v0;
        vert[i].vertex = vec![(seg[i].next, i as i32)];
    }
    ms.chain_idx = nsegs as i32;
    ms.mon_idx = 0;
    ms.mon[0] = 1;
    if tr_start < tr.len() {
        let start = tr[tr_start].clone();
        if is_valid_trap(start.u0) {
            traverse_polygon(
                &mut ms,
                &mut vert,
                &mut visited,
                &mut decomp,
                seg,
                tr,
                0,
                tr_start,
                start.u0,
                flip,
                TR_FROM_UP,
            );
        } else if is_valid_trap(start.d0) {
            traverse_polygon(
                &mut ms,
                &mut vert,
                &mut visited,
                &mut decomp,
                seg,
                tr,
                0,
                tr_start,
                start.d0,
                flip,
                TR_FROM_DN,
            );
        }
    }
    decomp
}
fn rect_intersect(
    d: &mut ((f64, f64), (f64, f64)),
    r0: ((f64, f64), (f64, f64)),
    r1: ((f64, f64), (f64, f64)),
) -> bool {
    d.1.0 = r0.1.0.min(r1.1.0);
    d.0.0 = r0.0.0.max(r1.0.0);
    d.1.1 = r0.1.1.min(r1.1.1);
    d.0.1 = r0.0.1.max(r1.0.1);
    !(d.0.0 >= d.1.0 || d.0.1 >= d.1.1)
}
pub(crate) fn partition(
    cells: &[((f64, f64), (f64, f64))],
    bb: ((f64, f64), (f64, f64)),
    rng: &mut Lcg48,
) -> Option<Vec<((f64, f64), (f64, f64))>> {
    let ncells = cells.len();
    let nsegs = 4 * (ncells + 1);
    let mut segs = vec![Segment::default(); nsegs + 1];
    let mut permute = vec![0usize; nsegs];
    gen_segments(cells, bb, &mut segs, false);
    generate_random_ordering(nsegs, &mut permute, rng);
    let hor_traps = construct_trapezoids(&mut segs, &permute);
    if hor_traps.is_empty() {
        crate::common::raw_stderr("horizontal trapezoid construction failed\n");
        return None;
    }
    let hor_decomp = monotonate_trapezoids(nsegs, &segs, &hor_traps, false);
    gen_segments(cells, bb, &mut segs, true);
    generate_random_ordering(nsegs, &mut permute, rng);
    let ver_traps = construct_trapezoids(&mut segs, &permute);
    if ver_traps.is_empty() {
        crate::common::raw_stderr("vertical trapezoid construction failed\n");
        return None;
    }
    let vert_decomp = monotonate_trapezoids(nsegs, &segs, &ver_traps, true);
    let mut rs = Vec::new();
    for v in &vert_decomp {
        for h in &hor_decomp {
            let mut newbox = ((0.0, 0.0), (0.0, 0.0));
            if rect_intersect(&mut newbox, *v, *h) {
                rs.push(newbox);
            }
        }
    }
    Some(rs)
}
const T_X: i32 = 1;
const T_Y: i32 = 2;
const T_SINK: i32 = 3;
const FIRSTPT: i32 = 1;
const LASTPT: i32 = 2;
const S_LEFT: i32 = 1;
const S_RIGHT: i32 = 2;
#[derive(Clone, Copy, Debug, Default)]
struct QNode {
    nodetype: i32,
    segnum: i32,
    yval: Pt,
    trnum: usize,
    parent: usize,
    left: usize,
    right: usize,
}
struct Seidel {
    qs: Vec<QNode>,
    tr: Vec<Trap>,
}
impl Seidel {
    fn newnode(&mut self) -> usize {
        self.qs.push(QNode::default());
        self.qs.len() - 1
    }
    fn newtrap(&mut self) -> usize {
        self.tr.push(Trap::default());
        self.tr.len() - 1
    }
}
fn init_query_structure(seidel: &mut Seidel, segnum: usize, seg: &mut [Segment]) -> usize {
    let s = &mut seg[segnum];
    let (sv0, sv1) = (s.v0, s.v1);
    let i1 = seidel.newnode();
    seidel.qs[i1].nodetype = T_Y;
    seidel.qs[i1].yval = max_(sv0, sv1);
    let root = i1;
    let i2 = seidel.newnode();
    seidel.qs[i1].right = i2;
    seidel.qs[i2].nodetype = T_SINK;
    seidel.qs[i2].parent = i1;
    let i3 = seidel.newnode();
    seidel.qs[i1].left = i3;
    seidel.qs[i3].nodetype = T_Y;
    seidel.qs[i3].yval = min_(sv0, sv1);
    seidel.qs[i3].parent = i1;
    let i4 = seidel.newnode();
    seidel.qs[i3].left = i4;
    seidel.qs[i4].nodetype = T_SINK;
    seidel.qs[i4].parent = i3;
    let i5 = seidel.newnode();
    seidel.qs[i3].right = i5;
    seidel.qs[i5].nodetype = T_X;
    seidel.qs[i5].segnum = segnum as i32;
    seidel.qs[i5].parent = i3;
    let i6 = seidel.newnode();
    seidel.qs[i5].left = i6;
    seidel.qs[i6].nodetype = T_SINK;
    seidel.qs[i6].parent = i5;
    let i7 = seidel.newnode();
    seidel.qs[i5].right = i7;
    seidel.qs[i7].nodetype = T_SINK;
    seidel.qs[i7].parent = i5;
    let t1 = seidel.newtrap();
    let t2 = seidel.newtrap();
    let t3 = seidel.newtrap();
    let t4 = seidel.newtrap();
    let y1 = seidel.qs[i1].yval;
    let y3 = seidel.qs[i3].yval;
    let tr = &mut seidel.tr;
    tr[t1].hi = y1;
    tr[t2].hi = y1;
    tr[t4].lo = y1;
    tr[t1].lo = y3;
    tr[t2].lo = y3;
    tr[t3].hi = y3;
    tr[t4].hi = (f64::MAX, f64::MAX);
    tr[t3].lo = (f64::MIN, f64::MIN);
    tr[t1].rseg = segnum as i32;
    tr[t2].lseg = segnum as i32;
    tr[t1].u0 = t4;
    tr[t2].u0 = t4;
    tr[t1].d0 = t3;
    tr[t2].d0 = t3;
    tr[t4].d0 = t1;
    tr[t3].u0 = t1;
    tr[t4].d1 = t2;
    tr[t3].u1 = t2;
    tr[t1].sink = i6;
    tr[t2].sink = i7;
    tr[t3].sink = i4;
    tr[t4].sink = i2;
    tr[t1].is_valid = true;
    tr[t2].is_valid = true;
    tr[t3].is_valid = true;
    tr[t4].is_valid = true;
    seidel.qs[i2].trnum = t4;
    seidel.qs[i4].trnum = t3;
    seidel.qs[i6].trnum = t1;
    seidel.qs[i7].trnum = t2;
    seg[segnum].is_inserted = true;
    root
}
fn is_left_of(seg: &[Segment], segnum: usize, v: Pt) -> bool {
    let s = &seg[segnum];
    let area;
    if greater_than(s.v1, s.v0) {
        if fp_equal(s.v1.1, v.1) {
            area = if v.0 < s.v1.0 { 1.0 } else { -1.0 };
        } else if fp_equal(s.v0.1, v.1) {
            area = if v.0 < s.v0.0 { 1.0 } else { -1.0 };
        } else {
            area = cross(s.v0, s.v1, v);
        }
    } else {
        if fp_equal(s.v1.1, v.1) {
            area = if v.0 < s.v1.0 { 1.0 } else { -1.0 };
        } else if fp_equal(s.v0.1, v.1) {
            area = if v.0 < s.v0.0 { 1.0 } else { -1.0 };
        } else {
            area = cross(s.v1, s.v0, v);
        }
    }
    area > 0.0
}
fn inserted(seg: &[Segment], segnum: usize, whichpt: i32) -> bool {
    if whichpt == FIRSTPT {
        seg[seg[segnum].prev as usize].is_inserted
    } else {
        seg[seg[segnum].next as usize].is_inserted
    }
}
fn locate_endpoint(seidel: &Seidel, seg: &[Segment], v: Pt, vo: Pt, r: usize) -> usize {
    let rptr = seidel.qs[r];
    match rptr.nodetype {
        T_SINK => rptr.trnum,
        T_Y => {
            if greater_than(v, rptr.yval) {
                return locate_endpoint(seidel, seg, v, vo, rptr.right);
            }
            if equal_to(v, rptr.yval) {
                if greater_than(vo, rptr.yval) {
                    return locate_endpoint(seidel, seg, v, vo, rptr.right);
                }
                return locate_endpoint(seidel, seg, v, vo, rptr.left);
            }
            locate_endpoint(seidel, seg, v, vo, rptr.left)
        }
        T_X => {
            if equal_to(v, seg[rptr.segnum as usize].v0)
                || equal_to(v, seg[rptr.segnum as usize].v1)
            {
                if fp_equal(v.1, vo.1) {
                    if vo.0 < v.0 {
                        return locate_endpoint(seidel, seg, v, vo, rptr.left);
                    }
                    return locate_endpoint(seidel, seg, v, vo, rptr.right);
                }
                if is_left_of(seg, rptr.segnum as usize, vo) {
                    return locate_endpoint(seidel, seg, v, vo, rptr.left);
                }
                return locate_endpoint(seidel, seg, v, vo, rptr.right);
            }
            if is_left_of(seg, rptr.segnum as usize, v) {
                return locate_endpoint(seidel, seg, v, vo, rptr.left);
            }
            locate_endpoint(seidel, seg, v, vo, rptr.right)
        }
        _ => unreachable!("trapezoid.c:308 UNREACHABLE()"),
    }
}
fn merge_trapezoids(seidel: &mut Seidel, segnum: usize, tfirst: usize, tlast: usize, side: i32) {
    let mut t = tfirst;
    while is_valid_trap(t) && greater_than_equal_to(seidel.tr[t].lo, seidel.tr[tlast].lo) {
        let d0 = seidel.tr[t].d0;
        let d1 = seidel.tr[t].d1;
        let first_holds = is_valid_trap(d0)
            && if side == S_LEFT {
                seidel.tr[d0].rseg == segnum as i32
            } else {
                seidel.tr[d0].lseg == segnum as i32
            };
        let tnext = if first_holds { d0 } else { d1 };
        let cond = if first_holds {
            true
        } else {
            is_valid_trap(tnext)
                && if side == S_LEFT {
                    seidel.tr[tnext].rseg == segnum as i32
                } else {
                    seidel.tr[tnext].lseg == segnum as i32
                }
        };
        if cond {
            if seidel.tr[t].lseg == seidel.tr[tnext].lseg
                && seidel.tr[t].rseg == seidel.tr[tnext].rseg
            {
                let ptnext = seidel.qs[seidel.tr[tnext].sink].parent;
                if seidel.qs[ptnext].left == seidel.tr[tnext].sink {
                    seidel.qs[ptnext].left = seidel.tr[t].sink;
                } else {
                    seidel.qs[ptnext].right = seidel.tr[t].sink;
                }
                let d0n = seidel.tr[tnext].d0;
                seidel.tr[t].d0 = d0n;
                if is_valid_trap(d0n) {
                    if seidel.tr[d0n].u0 == tnext {
                        seidel.tr[d0n].u0 = t;
                    } else if seidel.tr[d0n].u1 == tnext {
                        seidel.tr[d0n].u1 = t;
                    }
                }
                let d1n = seidel.tr[tnext].d1;
                seidel.tr[t].d1 = d1n;
                if is_valid_trap(d1n) {
                    if seidel.tr[d1n].u0 == tnext {
                        seidel.tr[d1n].u0 = t;
                    } else if seidel.tr[d1n].u1 == tnext {
                        seidel.tr[d1n].u1 = t;
                    }
                }
                seidel.tr[t].lo = seidel.tr[tnext].lo;
                seidel.tr[tnext].is_valid = false;
            } else {
                t = tnext;
            }
        } else {
            t = tnext;
        }
    }
}
fn update_trapezoid(seidel: &mut Seidel, seg: &[Segment], s: &Segment, t: usize, tn: usize) {
    if is_valid_trap(seidel.tr[t].u0) && is_valid_trap(seidel.tr[t].u1) {
        if is_valid_trap(seidel.tr[t].usave) {
            if seidel.tr[t].uside == S_LEFT {
                seidel.tr[tn].u0 = seidel.tr[t].u1;
                seidel.tr[t].u1 = usize::MAX;
                seidel.tr[tn].u1 = seidel.tr[t].usave;
                let u0 = seidel.tr[t].u0;
                seidel.tr[u0].d0 = t;
                let tnu0 = seidel.tr[tn].u0;
                seidel.tr[tnu0].d0 = tn;
                let tnu1 = seidel.tr[tn].u1;
                seidel.tr[tnu1].d0 = tn;
            } else {
                seidel.tr[tn].u1 = usize::MAX;
                seidel.tr[tn].u0 = seidel.tr[t].u1;
                seidel.tr[t].u1 = seidel.tr[t].u0;
                seidel.tr[t].u0 = seidel.tr[t].usave;
                let tu0 = seidel.tr[t].u0;
                seidel.tr[tu0].d0 = t;
                let tu1 = seidel.tr[t].u1;
                seidel.tr[tu1].d0 = t;
                let tnu0 = seidel.tr[tn].u0;
                seidel.tr[tnu0].d0 = tn;
            }
            seidel.tr[t].usave = 0;
            seidel.tr[tn].usave = 0;
        } else {
            seidel.tr[tn].u0 = seidel.tr[t].u1;
            seidel.tr[t].u1 = usize::MAX;
            seidel.tr[tn].u1 = usize::MAX;
            let tnu0 = seidel.tr[tn].u0;
            seidel.tr[tnu0].d0 = tn;
        }
    } else {
        let tmp_u = seidel.tr[t].u0;
        let td0 = seidel.tr[tmp_u].d0;
        if is_valid_trap(td0) && is_valid_trap(seidel.tr[tmp_u].d1) {
            if seidel.tr[td0].rseg > 0 && !is_left_of(seg, seidel.tr[td0].rseg as usize, s.v1) {
                seidel.tr[t].u0 = usize::MAX;
                seidel.tr[t].u1 = usize::MAX;
                seidel.tr[tn].u1 = usize::MAX;
                let tnu0 = seidel.tr[tn].u0;
                seidel.tr[tnu0].d1 = tn;
            } else {
                seidel.tr[tn].u0 = usize::MAX;
                seidel.tr[tn].u1 = usize::MAX;
                seidel.tr[t].u1 = usize::MAX;
                let tu0 = seidel.tr[t].u0;
                seidel.tr[tu0].d0 = t;
            }
        } else {
            let tu0 = seidel.tr[t].u0;
            seidel.tr[tu0].d0 = t;
            seidel.tr[tu0].d1 = tn;
        }
    }
}
fn add_segment(seidel: &mut Seidel, seg: &mut [Segment], segnum: usize) -> i32 {
    let mut s = seg[segnum];
    let is_swapped;
    if greater_than(s.v1, s.v0) {
        std::mem::swap(&mut s.v0, &mut s.v1);
        std::mem::swap(&mut s.root0, &mut s.root1);
        is_swapped = true;
    } else {
        is_swapped = false;
    }
    let tfirst;
    let tlast;
    let mut tfirstr = 0usize;
    let mut tlastr = 0usize;
    let mut tribot = false;
    if !inserted(seg, segnum, if is_swapped { LASTPT } else { FIRSTPT }) {
        let tu = locate_endpoint(seidel, seg, s.v0, s.v1, s.root0);
        let tl = seidel.newtrap();
        seidel.tr[tl] = seidel.tr[tu].clone();
        seidel.tr[tu].lo = s.v0;
        seidel.tr[tl].hi = s.v0;
        seidel.tr[tu].d0 = tl;
        seidel.tr[tu].d1 = 0;
        seidel.tr[tl].u0 = tu;
        seidel.tr[tl].u1 = 0;
        let tmp_d0 = seidel.tr[tl].d0;
        if is_valid_trap(tmp_d0) && seidel.tr[tmp_d0].u0 == tu {
            seidel.tr[tmp_d0].u0 = tl;
        }
        let tmp_d0 = seidel.tr[tl].d0;
        if is_valid_trap(tmp_d0) && seidel.tr[tmp_d0].u1 == tu {
            seidel.tr[tmp_d0].u1 = tl;
        }
        let tmp_d1 = seidel.tr[tl].d1;
        if is_valid_trap(tmp_d1) && seidel.tr[tmp_d1].u0 == tu {
            seidel.tr[tmp_d1].u0 = tl;
        }
        let tmp_d1 = seidel.tr[tl].d1;
        if is_valid_trap(tmp_d1) && seidel.tr[tmp_d1].u1 == tu {
            seidel.tr[tmp_d1].u1 = tl;
        }
        let i1 = seidel.newnode();
        let i2 = seidel.newnode();
        let sk = seidel.tr[tu].sink;
        seidel.qs[sk].nodetype = T_Y;
        seidel.qs[sk].yval = s.v0;
        seidel.qs[sk].segnum = segnum as i32;
        seidel.qs[sk].left = i2;
        seidel.qs[sk].right = i1;
        seidel.qs[i1].nodetype = T_SINK;
        seidel.qs[i1].trnum = tu;
        seidel.qs[i1].parent = sk;
        seidel.qs[i2].nodetype = T_SINK;
        seidel.qs[i2].trnum = tl;
        seidel.qs[i2].parent = sk;
        seidel.tr[tu].sink = i1;
        seidel.tr[tl].sink = i2;
        tfirst = tl;
    } else {
        tfirst = locate_endpoint(seidel, seg, s.v0, s.v1, s.root0);
    }
    if !inserted(seg, segnum, if is_swapped { FIRSTPT } else { LASTPT }) {
        let tu = locate_endpoint(seidel, seg, s.v1, s.v0, s.root1);
        let tl = seidel.newtrap();
        seidel.tr[tl] = seidel.tr[tu].clone();
        seidel.tr[tu].lo = s.v1;
        seidel.tr[tl].hi = s.v1;
        seidel.tr[tu].d0 = tl;
        seidel.tr[tu].d1 = 0;
        seidel.tr[tl].u0 = tu;
        seidel.tr[tl].u1 = 0;
        let tmp_d0 = seidel.tr[tl].d0;
        if is_valid_trap(tmp_d0) && seidel.tr[tmp_d0].u0 == tu {
            seidel.tr[tmp_d0].u0 = tl;
        }
        let tmp_d0 = seidel.tr[tl].d0;
        if is_valid_trap(tmp_d0) && seidel.tr[tmp_d0].u1 == tu {
            seidel.tr[tmp_d0].u1 = tl;
        }
        let tmp_d1 = seidel.tr[tl].d1;
        if is_valid_trap(tmp_d1) && seidel.tr[tmp_d1].u0 == tu {
            seidel.tr[tmp_d1].u0 = tl;
        }
        let tmp_d1 = seidel.tr[tl].d1;
        if is_valid_trap(tmp_d1) && seidel.tr[tmp_d1].u1 == tu {
            seidel.tr[tmp_d1].u1 = tl;
        }
        let i1 = seidel.newnode();
        let i2 = seidel.newnode();
        let sk = seidel.tr[tu].sink;
        seidel.qs[sk].nodetype = T_Y;
        seidel.qs[sk].yval = s.v1;
        seidel.qs[sk].segnum = segnum as i32;
        seidel.qs[sk].left = i2;
        seidel.qs[sk].right = i1;
        seidel.qs[i1].nodetype = T_SINK;
        seidel.qs[i1].trnum = tu;
        seidel.qs[i1].parent = sk;
        seidel.qs[i2].nodetype = T_SINK;
        seidel.qs[i2].trnum = tl;
        seidel.qs[i2].parent = sk;
        seidel.tr[tu].sink = i1;
        seidel.tr[tl].sink = i2;
        tlast = tu;
    } else {
        tlast = locate_endpoint(seidel, seg, s.v1, s.v0, s.root1);
        tribot = true;
    }
    let mut t = tfirst;
    while is_valid_trap(t) && greater_than_equal_to(seidel.tr[t].lo, seidel.tr[tlast].lo) {
        let sk = seidel.tr[t].sink;
        let i1 = seidel.newnode();
        let i2 = seidel.newnode();
        seidel.qs[sk].nodetype = T_X;
        seidel.qs[sk].segnum = segnum as i32;
        seidel.qs[sk].left = i1;
        seidel.qs[sk].right = i2;
        seidel.qs[i1].nodetype = T_SINK;
        seidel.qs[i1].trnum = t;
        seidel.qs[i1].parent = sk;
        seidel.qs[i2].nodetype = T_SINK;
        let tn = seidel.newtrap();
        seidel.qs[i2].trnum = tn;
        seidel.tr[tn].is_valid = true;
        seidel.qs[i2].parent = sk;
        if t == tfirst {
            tfirstr = tn;
        }
        if equal_to(seidel.tr[t].lo, seidel.tr[tlast].lo) {
            tlastr = tn;
        }
        seidel.tr[tn] = seidel.tr[t].clone();
        seidel.tr[t].sink = i1;
        seidel.tr[tn].sink = i2;
        let t_sav = t;
        let tn_sav = tn;
        if !is_valid_trap(seidel.tr[t].d0) && !is_valid_trap(seidel.tr[t].d1) {
            crate::common::raw_stderr("trapezoid segment construction failed\n");
            return -1;
        } else if is_valid_trap(seidel.tr[t].d0) && !is_valid_trap(seidel.tr[t].d1) {
            let sv0 = s.v0;
            update_trapezoid(seidel, seg, &s, t, tn);
            if fp_equal(seidel.tr[t].lo.1, seidel.tr[tlast].lo.1)
                && fp_equal(seidel.tr[t].lo.0, seidel.tr[tlast].lo.0)
                && tribot
            {
                let tmptriseg = if is_swapped {
                    seg[segnum].prev
                } else {
                    seg[segnum].next
                };
                if tmptriseg > 0 && is_left_of(seg, tmptriseg as usize, sv0) {
                    let td0 = seidel.tr[t].d0;
                    seidel.tr[td0].u0 = t;
                    seidel.tr[tn].d0 = usize::MAX;
                    seidel.tr[tn].d1 = usize::MAX;
                } else {
                    let tnd0 = seidel.tr[tn].d0;
                    seidel.tr[tnd0].u1 = tn;
                    seidel.tr[t].d0 = usize::MAX;
                    seidel.tr[t].d1 = usize::MAX;
                }
            } else {
                let td0 = seidel.tr[t].d0;
                if is_valid_trap(seidel.tr[td0].u0) && is_valid_trap(seidel.tr[td0].u1) {
                    if seidel.tr[td0].u0 == t {
                        seidel.tr[td0].usave = seidel.tr[td0].u1;
                        seidel.tr[td0].uside = S_LEFT;
                    } else {
                        seidel.tr[td0].usave = seidel.tr[td0].u0;
                        seidel.tr[td0].uside = S_RIGHT;
                    }
                }
                seidel.tr[td0].u0 = t;
                seidel.tr[td0].u1 = tn;
            }
            t = seidel.tr[t].d0;
        } else if !is_valid_trap(seidel.tr[t].d0) && is_valid_trap(seidel.tr[t].d1) {
            let sv0 = s.v0;
            update_trapezoid(seidel, seg, &s, t, tn);
            if fp_equal(seidel.tr[t].lo.1, seidel.tr[tlast].lo.1)
                && fp_equal(seidel.tr[t].lo.0, seidel.tr[tlast].lo.0)
                && tribot
            {
                let tmptriseg = if is_swapped {
                    seg[segnum].prev
                } else {
                    seg[segnum].next
                };
                if tmptriseg > 0 && is_left_of(seg, tmptriseg as usize, sv0) {
                    let td1 = seidel.tr[t].d1;
                    seidel.tr[td1].u0 = t;
                    seidel.tr[tn].d0 = usize::MAX;
                    seidel.tr[tn].d1 = usize::MAX;
                } else {
                    let tnd1 = seidel.tr[tn].d1;
                    seidel.tr[tnd1].u1 = tn;
                    seidel.tr[t].d0 = usize::MAX;
                    seidel.tr[t].d1 = usize::MAX;
                }
            } else {
                let td1 = seidel.tr[t].d1;
                if is_valid_trap(seidel.tr[td1].u0) && is_valid_trap(seidel.tr[td1].u1) {
                    if seidel.tr[td1].u0 == t {
                        seidel.tr[td1].usave = seidel.tr[td1].u1;
                        seidel.tr[td1].uside = S_LEFT;
                    } else {
                        seidel.tr[td1].usave = seidel.tr[td1].u0;
                        seidel.tr[td1].uside = S_RIGHT;
                    }
                }
                seidel.tr[td1].u0 = t;
                seidel.tr[td1].u1 = tn;
            }
            t = seidel.tr[t].d1;
        } else {
            let mut i_d0 = false;
            if fp_equal(seidel.tr[t].lo.1, s.v0.1) {
                if seidel.tr[t].lo.0 > s.v0.0 {
                    i_d0 = true;
                }
            } else {
                let y0 = seidel.tr[t].lo.1;
                let yt = (y0 - s.v0.1) / (s.v1.1 - s.v0.1);
                let tmppt = (s.v0.0 + yt * (s.v1.0 - s.v0.0), y0);
                if less_than(tmppt, seidel.tr[t].lo) {
                    i_d0 = true;
                }
            }
            update_trapezoid(seidel, seg, &s, t, tn);
            let tnext;
            if fp_equal(seidel.tr[t].lo.1, seidel.tr[tlast].lo.1)
                && fp_equal(seidel.tr[t].lo.0, seidel.tr[tlast].lo.0)
                && tribot
            {
                let td0 = seidel.tr[t].d0;
                seidel.tr[td0].u0 = t;
                seidel.tr[td0].u1 = usize::MAX;
                let td1 = seidel.tr[t].d1;
                seidel.tr[td1].u0 = tn;
                seidel.tr[td1].u1 = usize::MAX;
                seidel.tr[tn].d0 = seidel.tr[t].d1;
                seidel.tr[t].d1 = usize::MAX;
                seidel.tr[tn].d1 = usize::MAX;
                tnext = seidel.tr[t].d1;
            } else if i_d0 {
                let td0 = seidel.tr[t].d0;
                seidel.tr[td0].u0 = t;
                seidel.tr[td0].u1 = tn;
                let td1 = seidel.tr[t].d1;
                seidel.tr[td1].u0 = tn;
                seidel.tr[td1].u1 = usize::MAX;
                seidel.tr[t].d1 = usize::MAX;
                tnext = seidel.tr[t].d0;
            } else {
                let td0 = seidel.tr[t].d0;
                seidel.tr[td0].u0 = t;
                seidel.tr[td0].u1 = usize::MAX;
                let td1 = seidel.tr[t].d1;
                seidel.tr[td1].u0 = t;
                seidel.tr[td1].u1 = tn;
                seidel.tr[tn].d0 = seidel.tr[t].d1;
                seidel.tr[tn].d1 = usize::MAX;
                tnext = seidel.tr[t].d1;
            }
            t = tnext;
        }
        seidel.tr[t_sav].rseg = segnum as i32;
        seidel.tr[tn_sav].lseg = segnum as i32;
    }
    merge_trapezoids(seidel, segnum, tfirst, tlast, S_LEFT);
    merge_trapezoids(seidel, segnum, tfirstr, tlastr, S_RIGHT);
    seg[segnum].is_inserted = true;
    0
}
fn find_new_roots(seidel: &Seidel, seg: &mut [Segment], segnum: usize) {
    if seg[segnum].is_inserted {
        return;
    }
    let (v0, v1, r0, r1) = (
        seg[segnum].v0,
        seg[segnum].v1,
        seg[segnum].root0,
        seg[segnum].root1,
    );
    let n0 = locate_endpoint(seidel, seg, v0, v1, r0);
    seg[segnum].root0 = seidel.tr[n0].sink;
    let n1 = locate_endpoint(seidel, seg, v1, v0, r1);
    seg[segnum].root1 = seidel.tr[n1].sink;
}
fn math_logstar_n(n: usize) -> i32 {
    let mut i = 0;
    let mut v = n as f64;
    while v >= 1.0 {
        v = v.log2();
        i += 1;
    }
    i - 1
}
fn math_n(n: usize, h: i32) -> usize {
    let mut v = n as f64;
    for _ in 0..h {
        v = v.log2();
    }
    (n as f64 / v).ceil() as usize
}
pub(crate) fn construct_trapezoids(seg: &mut [Segment], permute: &[usize]) -> Vec<Trap> {
    let nseg = permute.len();
    let mut seidel = Seidel {
        qs: Vec::new(),
        tr: Vec::new(),
    };
    seidel.tr.push(Trap::default());
    let mut segi = 0usize;
    let root = init_query_structure(&mut seidel, permute[segi] as usize, seg);
    segi += 1;
    for s in seg.iter_mut().take(nseg + 1).skip(1) {
        s.root0 = root;
        s.root1 = root;
    }
    let logstar = math_logstar_n(nseg);
    let mut failed = false;
    'outer: for h in 1..=logstar {
        let from = math_n(nseg, h - 1) + 1;
        let to = math_n(nseg, h);
        for _i in from..=to {
            if add_segment(&mut seidel, seg, permute[segi] as usize) != 0 {
                failed = true;
                break 'outer;
            }
            segi += 1;
        }
        for i in 1..=nseg {
            find_new_roots(&seidel, seg, i);
        }
    }
    if !failed {
        for _i in (math_n(nseg, logstar) + 1)..=nseg {
            if add_segment(&mut seidel, seg, permute[segi] as usize) != 0 {
                failed = true;
                break;
            }
            segi += 1;
        }
    }
    if failed {
        return Vec::new();
    }
    seidel.tr
}
