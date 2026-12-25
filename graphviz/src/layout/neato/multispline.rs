//! `lib/neatogen/multispline.c` — the GTS-enabled multi-edge/boundary-port
//! router, using our pure-Rust constrained Delaunay surface.
use crate::cgraph::model::Graph;
use crate::layout::Diagnostics;
use crate::layout::neato::overlap::mk_surface;
use crate::layout::support::pathplan::{self, PEdge, PPoly};

type Pt = (f64, f64);

struct TNode {
    edges: Vec<usize>,
    ctr: Pt,
}
struct TEdge {
    t: usize,
    h: usize,
    seg: (i32, i32),
    dist: f64,
}
struct TGraph {
    nodes: Vec<TNode>,
    edges: Vec<TEdge>,
}
pub(crate) struct Router {
    ps: Vec<Pt>,
    obs: Vec<usize>,
    trimap: crate::common::ordered::OrderedMap<(usize, usize), usize>,
    tn: usize,
    tg: TGraph,
}

fn pair_key(a: i32, b: i32) -> (usize, usize) {
    let (a, b) = (a as usize, b as usize);
    if a < b { (a, b) } else { (b, a) }
}
fn shared_edge(p: [i32; 3], q: [i32; 3]) -> (i32, i32) {
    let mut p1 = p[0];
    let mut p2 = p[1];
    if p1 == q[0] {
        if p2 != q[1] && p2 != q[2] {
            p2 = p[2];
        }
    } else if p1 == q[1] {
        if p2 != q[0] && p2 != q[2] {
            p2 = p[2];
        }
    } else if p1 == q[2] {
        if p2 != q[0] && p2 != q[1] {
            p2 = p[2];
        }
    } else {
        p1 = p[2];
    }
    if p1 > p2 { (p2, p1) } else { (p1, p2) }
}
fn add_tri_edge(g: &mut TGraph, t: usize, h: usize, seg: (i32, i32)) {
    let (a, b) = (g.nodes[t].ctr, g.nodes[h].ctr);
    let dist = ((a.0 - b.0) * (a.0 - b.0) + (a.1 - b.1) * (a.1 - b.1)).sqrt();
    let eid = g.edges.len();
    g.edges.push(TEdge { t, h, seg, dist });
    g.nodes[t].edges.push(eid);
    g.nodes[h].edges.push(eid);
}
fn mk_tri_graph(faces: &[[i32; 3]], neigh: &[[i32; 3]], pts: &[Pt]) -> TGraph {
    let nf = faces.len();
    let mut nodes: Vec<TNode> = Vec::with_capacity(nf + 2);
    for f in faces {
        let a = pts[f[0] as usize];
        let b = pts[f[1] as usize];
        let c = pts[f[2] as usize];
        nodes.push(TNode {
            edges: Vec::new(),
            ctr: ((a.0 + b.0 + c.0) / 3.0, (a.1 + b.1 + c.1) / 3.0),
        });
    }
    nodes.push(TNode {
        edges: Vec::new(),
        ctr: (0.0, 0.0),
    });
    nodes.push(TNode {
        edges: Vec::new(),
        ctr: (0.0, 0.0),
    });
    let mut g = TGraph {
        nodes,
        edges: Vec::new(),
    };
    for i in 0..nf {
        for k in 0..3 {
            let j = neigh[i][k];
            if j == -1 {
                break;
            }
            let j = j as usize;
            if i < j {
                let seg = shared_edge(faces[i], faces[j]);
                add_tri_edge(&mut g, i, j, seg);
            }
        }
    }
    g
}
pub(crate) fn mk_router(obs: &[PPoly]) -> Router {
    let mut npts = 0usize;
    for o in obs {
        npts += o.ps.len();
    }
    const MARGIN: f64 = 32.0;
    let (mut llx, mut lly, mut urx, mut ury) = (f64::MAX, f64::MAX, -f64::MAX, -f64::MAX);
    for o in obs {
        for &p in &o.ps {
            llx = llx.min(p.0);
            urx = urx.max(p.0);
            lly = lly.min(p.1);
            ury = ury.max(p.1);
        }
    }
    llx -= MARGIN;
    lly -= MARGIN;
    urx += MARGIN;
    ury += MARGIN;
    npts += 4;
    let mut pts: Vec<Pt> = Vec::with_capacity(npts);
    pts.push((llx, lly));
    pts.push((urx, lly));
    pts.push((urx, ury));
    pts.push((llx, ury));
    let mut segs: Vec<(usize, usize)> = Vec::with_capacity(npts);
    segs.push((0, 1));
    segs.push((1, 2));
    segs.push((2, 3));
    segs.push((3, 0));
    let mut obsi: Vec<usize> = Vec::with_capacity(obs.len() + 1);
    let mut ix = 4usize;
    for o in obs {
        let start = ix;
        obsi.push(ix);
        let pn = o.ps.len();
        for j in 0..pn {
            segs.push((ix, if j + 1 < pn { ix + 1 } else { start }));
            pts.push(o.ps[j]);
            ix += 1;
        }
    }
    obsi.push(ix);
    let xs: Vec<f64> = pts.iter().map_collect(|p| p.0);
    let ys: Vec<f64> = pts.iter().map_collect(|p| p.1);
    let (faces, neigh) = mk_surface(&xs, &ys, &segs);
    let mut trimap = crate::common::ordered::OrderedMap::new();
    for (ti, f) in faces.iter().enumerate() {
        for k in 0..3 {
            let a = f[k];
            let b = f[(k + 1) % 3];
            trimap.entry(pair_key(a, b)).or_insert(ti);
        }
    }
    let tn = faces.len();
    let tg = mk_tri_graph(&faces, &neigh, &pts);
    Router {
        ps: pts,
        obs: obsi,
        trimap,
        tn,
        tg,
    }
}
fn find_map(rt: &Router, a: usize, b: usize) -> usize {
    *rt.trimap
        .get(&if a < b { (a, b) } else { (b, a) })
        .expect("router segment map")
}
fn bisect(pp: Pt, cp: Pt, np: Pt) -> f64 {
    let theta = (np.1 - cp.1).atan2(np.0 - cp.0);
    let phi = (pp.1 - cp.1).atan2(pp.0 - cp.0);
    (theta + phi) / 2.0
}
fn ray_seg(v: Pt, w: Pt, a: Pt, b: Pt) -> bool {
    let wa = pathplan::wind(v, w, a);
    let wb = pathplan::wind(v, w, b);
    if wa == wb {
        return false;
    }
    if wa == 0 {
        pathplan::wind(v, b, w) * pathplan::wind(v, b, a) >= 0
    } else {
        pathplan::wind(v, a, w) * pathplan::wind(v, a, b) >= 0
    }
}
fn line_intersect(a: Pt, b: Pt, c: Pt, d: Pt) -> Option<Pt> {
    let mv = (b.0 - a.0, b.1 - a.1);
    let lv = (d.0 - c.0, d.1 - c.1);
    let ln = (-lv.1, lv.0);
    let lc = -(ln.0 * c.0 + ln.1 * c.1);
    let dt = ln.0 * mv.0 + ln.1 * mv.1;
    if dt.abs() < 1.0e-10 {
        return None;
    }
    let scale = (ln.0 * a.0 + ln.1 * a.1 + lc) / dt;
    Some((a.0 - scale * mv.0, a.1 - scale * mv.1))
}
fn ray_seg_intersect(v: Pt, w: Pt, a: Pt, b: Pt) -> Option<Pt> {
    if ray_seg(v, w, a, b) {
        line_intersect(v, w, a, b)
    } else {
        None
    }
}
struct Tripoly {
    poly: Vec<Pt>,
    tri_map: Vec<Vec<(i32, i32)>>,
}
fn tri_point(trip: &Tripoly, vx: usize, v: Pt, w: Pt) -> Option<Pt> {
    for &(i, j) in &trip.tri_map[vx] {
        if let Some(ip) = ray_seg_intersect(v, w, trip.poly[i as usize], trip.poly[j as usize]) {
            return Some(ip);
        }
    }
    None
}
fn ctrl_pt_idx(v: Pt, poly: &[Pt]) -> i32 {
    for (i, &w) in poly.iter().enumerate().skip(1) {
        if w.0 == v.0 && w.1 == v.1 {
            return i as i32;
        }
    }
    -1
}
const SEP: f64 = 15.0;
fn mk_ctrl_pts(s: usize, mult: usize, prev: Pt, v: Pt, nxt: Pt, trip: &Tripoly) -> Option<Vec<Pt>> {
    let idx = ctrl_pt_idx(v, &trip.poly);
    if idx < 0 {
        return None;
    }
    let idx = idx as usize;
    let theta = bisect(prev, v, nxt);
    let mut sin_theta = theta.sin();
    let mut cos_theta = theta.cos();
    let mut w = (v.0 + 100.0 * cos_theta, v.1 + 100.0 * sin_theta);
    if idx > s {
        if pathplan::wind(prev, v, w) != 1 {
            sin_theta *= -1.0;
            cos_theta *= -1.0;
            w = (v.0 + 100.0 * cos_theta, v.1 + 100.0 * sin_theta);
        }
    } else if pathplan::wind(prev, v, w) != -1 {
        sin_theta *= -1.0;
        cos_theta *= -1.0;
        w = (v.0 + 100.0 * cos_theta, v.1 + 100.0 * sin_theta);
    }
    let q = tri_point(trip, idx, v, w)?;
    let d = ((q.0 - v.0) * (q.0 - v.0) + (q.1 - v.1) * (q.1 - v.1)).sqrt();
    let sep = if d >= mult as f64 * SEP {
        SEP
    } else {
        d / mult as f64
    };
    let mut ps = vec![(0.0, 0.0); mult];
    if idx < s {
        for i in 0..mult {
            ps[i] = (
                v.0 + i as f64 * sep * cos_theta,
                v.1 + i as f64 * sep * sin_theta,
            );
        }
    } else {
        for i in 0..mult {
            ps[mult - i - 1] = (
                v.0 + i as f64 * sep * cos_theta,
                v.1 + i as f64 * sep * sin_theta,
            );
        }
    }
    Some(ps)
}
fn add_tri_front(list: &mut Vec<(i32, i32)>, i: i32, j: i32) {
    list.insert(0, (i, j));
}
struct Side {
    v: i32,
    ts: Vec<(i32, i32)>,
}
fn edge_to_seg(tg: &TGraph, i: usize, j: usize) -> (i32, i32) {
    for &eid in &tg.nodes[i].edges {
        let e = &tg.edges[eid];
        if e.t == j || e.h == j {
            return e.seg;
        }
    }
    panic!("router edgeToSeg assert failed");
}
fn map_tri(vmap: &crate::common::ordered::OrderedMap<i32, i32>, tp: &mut [(i32, i32)]) {
    for v in tp.iter_mut() {
        *v = (vmap[&v.0], vmap[&v.1]);
    }
}
fn mk_poly(rtr: &Router, dad: &[i32], s: usize, t: usize, p_s: Pt, p_t: Pt) -> (Tripoly, usize) {
    let mut nt = 0usize;
    let mut nxt = dad[t];
    while nxt as usize != s {
        nt += 1;
        let nn = dad[nxt as usize];
        assert!(nxt != nn, "mkPoly infinite loop");
        nxt = nn;
    }
    let mut side1: Vec<Side> = Vec::with_capacity(nt + 4);
    let mut side2: Vec<Side> = Vec::with_capacity(nt + 4);
    let nxt = dad[t];
    let p = edge_to_seg(&rtr.tg, nxt as usize, t);
    side1.push(Side {
        v: p.0,
        ts: vec![(-1, p.1)],
    });
    side2.push(Side {
        v: p.1,
        ts: vec![(-1, p.0)],
    });
    let mut tcur = nxt;
    let mut nxt = dad[tcur as usize];
    while nxt >= 0 {
        let p = edge_to_seg(&rtr.tg, tcur as usize, nxt as usize);
        let (s1l, s2l) = (side1.last().unwrap().v, side2.last().unwrap().v);
        let s1_1 = side1.len();
        let s2_1 = side2.len();
        if p.0 == s1l {
            let _ = s1_1;
            let old = std::mem::take(&mut side1[s1_1 - 1].ts);
            let mut v = vec![(side2[s2_1 - 1].v, p.1)];
            v.extend(old);
            side1[s1_1 - 1].ts = v;
            let old = std::mem::take(&mut side2[s2_1 - 1].ts);
            let mut v = vec![(side1[s1_1 - 1].v, p.1)];
            v.extend(old);
            side2[s2_1 - 1].ts = v;
            let nv = side2[s2_1 - 1].v;
            let lv = side1[s1_1 - 1].v;
            side2.push(Side {
                v: p.1,
                ts: vec![(nv, lv)],
            });
        } else if p.0 == s2l {
            let old = std::mem::take(&mut side1[s1_1 - 1].ts);
            let mut v = vec![(side2[s2_1 - 1].v, p.1)];
            v.extend(old);
            side1[s1_1 - 1].ts = v;
            let old = std::mem::take(&mut side2[s2_1 - 1].ts);
            let mut v = vec![(side1[s1_1 - 1].v, p.1)];
            v.extend(old);
            side2[s2_1 - 1].ts = v;
            let nv = side2[s2_1 - 1].v;
            let lv = side1[s1_1 - 1].v;
            side1.push(Side {
                v: p.1,
                ts: vec![(nv, lv)],
            });
        } else if p.1 == s1l {
            let old = std::mem::take(&mut side1[s1_1 - 1].ts);
            let mut v = vec![(side2[s2_1 - 1].v, p.0)];
            v.extend(old);
            side1[s1_1 - 1].ts = v;
            let old = std::mem::take(&mut side2[s2_1 - 1].ts);
            let mut v = vec![(side1[s1_1 - 1].v, p.0)];
            v.extend(old);
            side2[s2_1 - 1].ts = v;
            let nv = side2[s2_1 - 1].v;
            let lv = side1[s1_1 - 1].v;
            side2.push(Side {
                v: p.0,
                ts: vec![(nv, lv)],
            });
        } else {
            let old = std::mem::take(&mut side1[s1_1 - 1].ts);
            let mut v = vec![(side2[s2_1 - 1].v, p.0)];
            v.extend(old);
            side1[s1_1 - 1].ts = v;
            let old = std::mem::take(&mut side2[s2_1 - 1].ts);
            let mut v = vec![(side1[s1_1 - 1].v, p.0)];
            v.extend(old);
            side2[s2_1 - 1].ts = v;
            let nv = side2[s2_1 - 1].v;
            let lv = side1[s1_1 - 1].v;
            side1.push(Side {
                v: p.0,
                ts: vec![(nv, lv)],
            });
        }
        tcur = nxt;
        nxt = dad[tcur as usize];
    }
    let c1l = side1.len();
    let c2l = side2.len();
    add_tri_front(&mut side1[c1l - 1].ts, -2, side2[c2l - 1].v);
    add_tri_front(&mut side2[c2l - 1].ts, -2, side1[c1l - 1].v);
    let cnt1 = c1l;
    let cnt2 = c2l;
    let mut vmap: crate::common::ordered::OrderedMap<i32, i32> =
        crate::common::ordered::OrderedMap::new();
    vmap.insert(-1, 0);
    vmap.insert(-2, (cnt1 + 1) as i32);
    let mut pts: Vec<Pt> = Vec::with_capacity(nt + 4);
    let mut trim: Vec<Vec<(i32, i32)>> = vec![Vec::new(); nt + 4];
    pts.push(p_t);
    let mut idx = 1usize;
    for i in 0..cnt1 {
        vmap.insert(side1[i].v, idx as i32);
        pts.push(rtr.ps[side1[i].v as usize]);
        trim[idx].clone_from(&side1[i].ts);
        idx += 1;
    }
    pts.push(p_s);
    idx += 1;
    for i in (0..cnt2).rev() {
        vmap.insert(side2[i].v, idx as i32);
        pts.push(rtr.ps[side2[i].v as usize]);
        trim[idx].clone_from(&side2[i].ts);
        idx += 1;
    }
    for i in 0..nt + 4 {
        map_tri(&vmap, &mut trim[i]);
    }
    (
        Tripoly {
            poly: pts,
            tri_map: trim,
        },
        cnt1 + 1,
    )
}

struct Pq {
    pq: Vec<i32>,
    cnt: usize,
    size: usize,
    vals: Vec<f64>,
    idxs: Vec<i32>,
}
impl Pq {
    fn new(sz: usize, guard: i32) -> Self {
        let mut pq = vec![-1i32; sz + 1];
        pq[0] = guard;
        Pq {
            pq,
            cnt: 0,
            size: sz,
            vals: vec![f64::NEG_INFINITY; sz],
            idxs: vec![-1; sz],
        }
    }
    fn val(&self, n: i32) -> f64 {
        if n < 0 { 0.0 } else { self.vals[n as usize] }
    }
    fn set_val(&mut self, n: i32, v: f64) {
        if n >= 0 {
            self.vals[n as usize] = v;
        }
    }
    fn upheap(&mut self, mut k: usize) {
        let x = self.pq[k];
        let v = self.val(x);
        let mut next = k / 2;
        while self.val(self.pq[next]) < v {
            let n = self.pq[next];
            self.pq[k] = n;
            if n >= 0 {
                self.idxs[n as usize] = k as i32;
            }
            k = next;
            next /= 2;
        }
        self.pq[k] = x;
        if x >= 0 {
            self.idxs[x as usize] = k as i32;
        }
    }
    fn insert(&mut self, np: i32) -> bool {
        if self.cnt == self.size {
            return true;
        }
        self.cnt += 1;
        self.pq[self.cnt] = np;
        let k = self.cnt;
        self.upheap(k);
        false
    }
    fn downheap(&mut self, mut k: usize) {
        let x = self.pq[k];
        let v = self.val(x);
        let lim = self.cnt / 2;
        while k <= lim {
            let mut j = k + k;
            let mut n = self.pq[j];
            if j < self.cnt {
                if self.val(n) < self.val(self.pq[j + 1]) {
                    j += 1;
                    n = self.pq[j];
                }
            }
            if v >= self.val(n) {
                break;
            }
            self.pq[k] = n;
            if n >= 0 {
                self.idxs[n as usize] = k as i32;
            }
            k = j;
        }
        self.pq[k] = x;
        if x >= 0 {
            self.idxs[x as usize] = k as i32;
        }
    }
    fn remove(&mut self) -> i32 {
        if self.cnt > 0 {
            let n = self.pq[1];
            self.pq[1] = self.pq[self.cnt];
            self.cnt -= 1;
            if self.cnt > 0 {
                self.downheap(1);
            }
            n
        } else {
            self.pq[0]
        }
    }
    fn update(&mut self, n: i32, d: f64) {
        self.set_val(n, d);
        let k = self.idxs[n as usize] as usize;
        self.upheap(k);
    }
}
fn tri_path(tg: &TGraph, n: usize, v0: i32, v1: i32) -> Option<Vec<i32>> {
    let mut pq = Pq::new(n, -1);
    let unseen = -(f32::MAX as f64);
    for i in 0..n {
        pq.vals[i] = unseen;
    }
    let mut dad = vec![0i32; n];
    pq.cnt = 0;
    dad[v0 as usize] = -1;
    pq.vals[v0 as usize] = 0.0;
    if pq.insert(v0) {
        return None;
    }
    loop {
        let i = pq.remove();
        if i < 0 {
            break;
        }
        pq.vals[i as usize] *= -1.0;
        if i == v1 {
            break;
        }
        let node = &tg.nodes[i as usize];
        for &eid in &node.edges {
            let e = &tg.edges[eid];
            let adjn = if e.t == i as usize { e.h } else { e.t } as i32;
            if pq.val(adjn) < 0.0 {
                let d = -(pq.val(i) + e.dist);
                if pq.val(adjn).to_bits() == unseen.to_bits() {
                    pq.set_val(adjn, d);
                    dad[adjn as usize] = i;
                    if pq.insert(adjn) {
                        return None;
                    }
                } else if pq.val(adjn) < d {
                    pq.update(adjn, d);
                    dad[adjn as usize] = i;
                }
            }
        }
    }
    Some(dad)
}

fn add_endpoint(rtr: &mut Router, p: Pt, obs_id: i32, v_id: usize, sides: u8) {
    let starti = rtr.obs[obs_id as usize];
    let endi = rtr.obs[obs_id as usize + 1];
    let north = (0.0, 1.0);
    let northeast = (1.0, 1.0);
    let east = (1.0, 0.0);
    let southeast = (1.0, -1.0);
    let south = (0.0, -1.0);
    let southwest = (-1.0, -1.0);
    let west = (-1.0, 0.0);
    let northwest = (-1.0, 1.0);
    let add = |a: Pt, b: Pt| (a.0 + b.0, a.1 + b.1);
    let (vr, v0, v1) = match sides {
        4 => (add(p, north), add(p, northwest), add(p, northeast)),
        6 => (add(p, northeast), add(p, north), add(p, east)),
        2 => (add(p, east), add(p, northeast), add(p, southeast)),
        3 => (add(p, southeast), add(p, east), add(p, south)),
        1 => (add(p, south), add(p, southeast), add(p, southwest)),
        9 => (add(p, southwest), add(p, south), add(p, west)),
        8 => (add(p, west), add(p, southwest), add(p, northwest)),
        12 => (add(p, northwest), add(p, west), add(p, north)),
        0 => ((0.0, 0.0), (0.0, 0.0), (0.0, 0.0)),
        _ => panic!("addEndpoint bad side {sides}"),
    };
    rtr.tg.nodes[v_id].edges.clear();
    rtr.tg.nodes[v_id].ctr = p;
    for i in starti..endi {
        let seg = (
            i as i32,
            if i < endi - 1 {
                (i + 1) as i32
            } else {
                starti as i32
            },
        );
        let t = find_map(rtr, seg.0 as usize, seg.1 as usize);
        let a = rtr.ps[seg.0 as usize];
        let b = rtr.ps[seg.1 as usize];
        let in_cone = |a: Pt, b: Pt, c: Pt, q: Pt| {
            pathplan::area2(q, a, b) >= -1.0e-10 && pathplan::area2(q, b, c) >= -1.0e-10
        };
        if sides != 0 && !in_cone(v0, p, v1, a) && !in_cone(v0, p, v1, b) && !ray_seg(p, vr, a, b) {
            continue;
        }
        add_tri_edge(&mut rtr.tg, v_id, t, seg);
    }
}
fn twist_path(poly: &[Pt], t: usize, pl: &mut [Pt]) {
    fn twist_end(poly: &[Pt], s: usize, q: Pt) -> Pt {
        if poly.is_empty() {
            return poly[0];
        }
        let mut p = poly[s];
        let nxt = poly[(s + 1) % poly.len()];
        let prv = if s == 0 {
            poly[poly.len() - 1]
        } else {
            poly[s - 1]
        };
        if (q.0 == nxt.0 && q.1 == nxt.1) || (q.0 == prv.0 && q.1 == prv.1) {
            let m = ((nxt.0 + prv.0) / 2.0 - p.0, (nxt.1 + prv.1) / 2.0 - p.1);
            let d = m.0.hypot(m.1);
            p.0 += 0.1 * m.0 / d;
            p.1 += 0.1 * m.1 / d;
        }
        p
    }
    if pl.len() >= 2 {
        pl[0] = twist_end(poly, 0, pl[1]);
        let last = pl.len() - 1;
        pl[last] = twist_end(poly, t, pl[last - 1]);
    }
}
fn genroute(
    trip: &Tripoly,
    t: usize,
    chain: &[usize],
    g: &Graph,
    ports: &[(crate::common::shape::Port, crate::common::shape::Port)],
    nodesep: f64,
    coords: &[Pt],
    edge_type: u16,
    do_polyline: bool,
    concentrate: bool,
    warn: &mut dyn FnMut(String),
    finish: &mut dyn FnMut(usize, &[Pt], bool),
) -> bool {
    let eps = [trip.poly[0], trip.poly[t]];
    let mut pd = Diagnostics::default();
    let mut pl = match pathplan::pshortestpath(&mut pd, &trip.poly, eps) {
        Ok(v) => v,
        Err(()) => {
            let (tn, hn) = (
                g.node_name(g.edges[chain[0]].tail).to_string(),
                g.node_name(g.edges[chain[0]].head).to_string(),
            );
            warn(format!(
                "Could not create control points for multiple spline for edge ({tn},{hn})\n"
            ));
            return false;
        }
    };
    let warn_bad = |warn: &mut dyn FnMut(String)| {
        let (tn, hn) = (
            g.node_name(g.edges[chain[0]].tail).to_string(),
            g.node_name(g.edges[chain[0]].head).to_string(),
        );
        warn(format!(
            "Could not create control points for multiple spline for edge ({tn},{hn})\n"
        ));
        false
    };
    if pl.len() == 2 {
        route_straight_chain(
            chain,
            g,
            ports,
            nodesep,
            coords,
            crate::common::spline::EDGETYPE_SPLINE,
            concentrate,
            finish,
        );
        return true;
    }
    let mult = chain.len();
    if mult == 1 || concentrate {
        let medges: Vec<PEdge> = (0..trip.poly.len()).map_collect(|j| PEdge {
            a: trip.poly[j],
            b: trip.poly[(j + 1) % trip.poly.len()],
        });
        twist_path(&trip.poly, t, &mut pl);
        let res = pathplan::proutespline(
            &medges,
            &pl,
            [(0.0, 0.0), (0.0, 0.0)],
            &mut pathplan::RouteScratch::default(),
        );
        match res {
            Ok(spl) => {
                finish(chain[0], &spl, false);
                true
            }
            Err(()) => warn_bad(warn),
        }
    } else {
        let n_pl = pl.len();
        let pn = 2 * (n_pl - 1);
        let mut cpts: Vec<Vec<Pt>> = Vec::with_capacity(n_pl.saturating_sub(2));
        for i in 0..n_pl - 2 {
            match mk_ctrl_pts(t, mult + 1, pl[i], pl[i + 1], pl[i + 2], trip) {
                Some(v) => cpts.push(v),
                None => return warn_bad(warn),
            }
        }
        let head = g.edges[chain[0]].head;
        for i in 0..mult {
            let mut poly = vec![(0.0, 0.0); pn];
            poly[0] = eps[0];
            for j in 1..n_pl - 1 {
                poly[j] = cpts[j - 1][i];
            }
            poly[n_pl - 1] = eps[1];
            for j in 1..n_pl - 1 {
                poly[pn - j] = cpts[j - 1][i + 1];
            }
            let mut pd2 = Diagnostics::default();
            let mut mmpl = match pathplan::pshortestpath(&mut pd2, &poly, eps) {
                Ok(v) => v,
                Err(()) => return warn_bad(warn),
            };
            let spl: Vec<Pt> = if do_polyline {
                pathplan::make_polyline(&mmpl)
            } else {
                let medges: Vec<PEdge> = (0..poly.len()).map_collect(|j| PEdge {
                    a: poly[j],
                    b: poly[(j + 1) % poly.len()],
                });
                twist_path(&poly, n_pl - 1, &mut mmpl);
                match pathplan::proutespline(
                    &medges,
                    &mmpl,
                    [(0.0, 0.0), (0.0, 0.0)],
                    &mut pathplan::RouteScratch::default(),
                ) {
                    Ok(v) => v,
                    Err(()) => return warn_bad(warn),
                }
            };
            let e0 = chain[i];
            finish(e0, &spl, g.edges[e0].head != head);
        }
        let _ = edge_type;
        true
    }
}

pub(crate) fn make_multi_spline(
    g: &Graph,
    ports: &[(crate::common::shape::Port, crate::common::shape::Port)],
    nodesep: f64,
    coords: &[Pt],
    ei: usize,
    chain: &[usize],
    path: &[Pt],
    lim: &[i32],
    rtr: &mut Router,
    do_polyline: bool,
    concentrate: bool,
    warn: &mut dyn FnMut(String),
    finish: &mut dyn FnMut(usize, &[Pt], bool),
) -> bool {
    let t_p = path[0];
    let h_p = path[path.len() - 1];
    let t_id = rtr.tn;
    let h_id = rtr.tn + 1;
    let ecnt = rtr.tg.edges.len();
    let orig: Vec<usize> = rtr.tg.nodes.iter().map_collect(|n| n.edges.len());
    add_endpoint(rtr, t_p, lim[g.edges[ei].tail], t_id, ports[ei].0.side);
    add_endpoint(rtr, h_p, lim[g.edges[ei].head], h_id, ports[ei].1.side);
    let sp = tri_path(&rtr.tg, rtr.tn + 2, h_id as i32, t_id as i32);
    let ok = if let Some(sp) = sp {
        let (trip, idx) = mk_poly(rtr, &sp, h_id, t_id, h_p, t_p);
        let ok = genroute(
            &trip,
            idx,
            chain,
            g,
            ports,
            nodesep,
            coords,
            0,
            do_polyline,
            concentrate,
            warn,
            finish,
        );
        ok
    } else {
        false
    };
    rtr.tg.edges.truncate(ecnt);
    for (i, n) in rtr.tg.nodes.iter_mut().enumerate() {
        if i < orig.len() {
            n.edges.truncate(orig[i]);
        }
    }
    ok
}

pub(crate) fn route_straight_chain(
    chain: &[usize],
    g: &Graph,
    ports: &[(crate::common::shape::Port, crate::common::shape::Port)],
    nodesep: f64,
    coords: &[Pt],
    edge_type: u16,
    concentrate: bool,
    finish: &mut dyn FnMut(usize, &[Pt], bool),
) {
    let e0 = chain[0];
    let (tp, hp) = &ports[e0];
    let tail_coord = coords[g.edges[e0].tail];
    let head_coord = coords[g.edges[e0].head];
    let p0 = (tail_coord.0 + tp.p.0, tail_coord.1 + tp.p.1);
    let p3 = (head_coord.0 + hp.p.0, head_coord.1 + hp.p.1);
    let mut dumb = [p0, p0, p3, p3];
    let e_cnt = chain.len();
    if e_cnt == 1 || concentrate {
        if edge_type == crate::common::spline::EDGETYPE_PLINE {
            let pl = pathplan::make_polyline(&dumb);
            finish(e0, &pl, false);
        } else {
            finish(e0, &dumb, false);
        }
        return;
    }
    let del: Pt;
    if crate::common::postproc::approx_eqpt(dumb[0], dumb[3], crate::common::postproc::MILLIPOINT) {
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
        del = (0.0, 0.0);
    } else {
        let perp = (dumb[0].1 - dumb[3].1, dumb[3].0 - dumb[0].0);
        let l_perp = perp.0.hypot(perp.1);
        let xstep = nodesep as i64;
        let dx = (xstep * (e_cnt as i64 - 1)) / 2;
        let dxf = dx as f64;
        dumb[1] = (
            dumb[0].0 + dxf * perp.0 / l_perp,
            dumb[0].1 + dxf * perp.1 / l_perp,
        );
        dumb[2] = (
            dumb[3].0 + dxf * perp.0 / l_perp,
            dumb[3].1 + dxf * perp.1 / l_perp,
        );
        del = (
            -(xstep as f64) * perp.0 / l_perp,
            -(xstep as f64) * perp.1 / l_perp,
        );
    }
    let head = g.edges[e0].head;
    for &ei in chain {
        let dumber: [Pt; 4] = if g.edges[ei].head == head {
            dumb
        } else {
            [dumb[3], dumb[2], dumb[1], dumb[0]]
        };
        if edge_type == crate::common::spline::EDGETYPE_PLINE {
            let pl = pathplan::make_polyline(&dumber);
            finish(ei, &pl, false);
        } else {
            finish(ei, &dumber, false);
        }
        dumb[1] = (dumb[1].0 + del.0, dumb[1].1 + del.1);
        dumb[2] = (dumb[2].0 + del.0, dumb[2].1 + del.1);
    }
    let _ = (g.edges[e0].tail, g.edges[e0].head);
}
use crate::common::iter::IteratorExt as _;
