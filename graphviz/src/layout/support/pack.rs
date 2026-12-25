//! pack.c — module for packing disconnected graphs together
#![allow(
    dead_code,
    reason = "module transcribed from C; unwired shapes kept for parity"
)]
use crate::cgraph::model::{AttrCat, Boxf, Graph, Layout as ModelLayout, Pt, Spline};
use crate::common::iter::IteratorExt as _;
use crate::common::postproc::add_label_bb;
use crate::common::shape::POINTS_PER_INCH;
use crate::layout::dot::state::{self, DotState, EdgeIx, GraphIx, VNodeId, c_round};
pub const PK_COL_MAJOR: u32 = 1 << 0;
pub const PK_USER_VALS: u32 = 1 << 1;
pub const PK_LEFT_ALIGN: u32 = 1 << 2;
pub const PK_RIGHT_ALIGN: u32 = 1 << 3;
pub const PK_TOP_ALIGN: u32 = 1 << 4;
pub const PK_BOT_ALIGN: u32 = 1 << 5;
pub const PK_INPUT_ORDER: u32 = 1 << 6;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum PackMode {
    #[default]
    Undef = 0,
    Clust,
    Node,
    Graph,
    Array,
    Aspect,
}
pub type PackVal = u32;
#[derive(Clone, Debug, Default)]
pub struct PackInfo {
    pub aspect: f32,
    pub sz: i32,
    pub margin: u32,
    pub do_splines: bool,
    pub mode: PackMode,
    pub fixed: Option<Vec<bool>>,
    pub vals: Option<Vec<PackVal>>,
    pub flags: u32,
}
const CL_OFFSET: i32 = 8;
const C100: f64 = 100.0;
#[derive(Clone, Default)]
struct PointSet {
    pts: Vec<Pt>,
}
fn cmppair(a: Pt, b: Pt) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.0 > b.0 {
        return Ordering::Greater;
    }
    if a.0 < b.0 {
        return Ordering::Less;
    }
    if a.1 > b.1 {
        return Ordering::Greater;
    }
    if a.1 < b.1 {
        return Ordering::Less;
    }
    Ordering::Equal
}
impl PointSet {
    fn new() -> PointSet {
        PointSet { pts: Vec::new() }
    }
    fn position(&self, pt: Pt) -> Result<usize, usize> {
        self.pts.binary_search_by(|&probe| cmppair(probe, pt))
    }
    fn insert(&mut self, pt: Pt) {
        match self.position(pt) {
            Ok(_) => {}
            Err(at) => self.pts.insert(at, pt),
        }
    }
    fn add(&mut self, x: f64, y: f64) {
        self.insert((x, y));
    }
    fn contains(&self, pt: Pt) -> bool {
        self.position(pt).is_ok()
    }
    fn len(&self) -> usize {
        self.pts.len()
    }
    fn points(&self) -> Vec<Pt> {
        self.pts.clone()
    }
}
fn grid(x: f64, s: i32) -> i32 {
    let required = (x / s as f64).ceil();
    required as i32
}
fn cval(v: f64, s: i32) -> f64 {
    if v >= 0.0 {
        v / s as f64
    } else {
        (v + 1.0) / s as f64 - 1.0
    }
}
fn cell_of(p: &mut Pt, s: i32) {
    p.0 = cval(p.0, s);
    p.1 = cval(p.1, s);
}
fn move_pt(p: &mut Pt, dx: f64, dy: f64) {
    p.0 += dx;
    p.1 += dy;
}
#[derive(Clone, Default)]
struct GInfo {
    perim: i32,
    cells: Vec<Pt>,
    index: usize,
}
#[derive(Clone, Copy)]
struct AInfo {
    width: f64,
    height: f64,
    index: usize,
}
fn compute_step(ng: usize, bbs: &[Boxf], margin: u32) -> i32 {
    let a = C100 * ng as f64 - 1.0;
    let mut b = 0.0f64;
    let mut c = 0.0f64;
    for &bb in bbs {
        let w = bb.1.0 - bb.0.0 + 2.0 * margin as f64;
        let h = bb.1.1 - bb.0.1 + 2.0 * margin as f64;
        b -= w + h;
        c -= w * h;
    }
    let d = b * b - 4.0 * a * c;
    debug_assert!(d >= 0.0, "pack.c:82 assert(d >= 0)");
    let r = d.sqrt();
    let l1 = (-b + r) / (2.0 * a);
    let mut root = l1 as i32;
    if root == 0 {
        root = 1;
    }
    root
}
fn cmpf(x: &GInfo, y: &GInfo) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if y.perim < x.perim {
        return Ordering::Less;
    }
    if y.perim > x.perim {
        return Ordering::Greater;
    }
    Ordering::Equal
}
fn fill_line(p: Pt, q: Pt, ps: &mut PointSet) {
    let x1 = c_round(p.0);
    let y1 = c_round(p.1);
    let x2 = c_round(q.0);
    let y2 = c_round(q.1);
    let dx = x2 - x1;
    let ax = dx.abs() << 1;
    let sx = if dx > 0 { 1 } else { -1 };
    let dy = y2 - y1;
    let ay = dy.abs() << 1;
    let sy = if dy > 0 { 1 } else { -1 };
    let mut x = x1;
    let mut y = y1;
    if ax > ay {
        let mut d = ay - (ax >> 1);
        loop {
            ps.add(x as f64, y as f64);
            if x == x2 {
                return;
            }
            if d >= 0 {
                y += sy;
                d -= ax;
            }
            x += sx;
            d += ay;
        }
    } else {
        let mut d = ax - (ay >> 1);
        loop {
            ps.add(x as f64, y as f64);
            if y == y2 {
                return;
            }
            if d >= 0 {
                x += sx;
                d -= ay;
            }
            y += sy;
            d += ax;
        }
    }
}
fn fill_edge(
    spl: Option<&Spline>,
    head_coord: Pt,
    p: Pt,
    ps: &mut PointSet,
    dx: f64,
    dy: f64,
    ssize: i32,
    do_s: bool,
) {
    let pt = p;
    let spl = if do_s { spl } else { None };
    let Some(spl) = spl else {
        let mut hpt = head_coord;
        move_pt(&mut hpt, dx, dy);
        cell_of(&mut hpt, ssize);
        fill_line(pt, hpt, ps);
        return;
    };
    for bz in &spl.list {
        let (mut pt, mut hpt, mut k) = if bz.sflag != 0 {
            (bz.sp, bz.list[0], 1usize)
        } else {
            (bz.list[0], bz.list[1], 2usize)
        };
        move_pt(&mut pt, dx, dy);
        cell_of(&mut pt, ssize);
        move_pt(&mut hpt, dx, dy);
        cell_of(&mut hpt, ssize);
        fill_line(pt, hpt, ps);
        while k < bz.list.len() {
            pt = hpt;
            hpt = bz.list[k];
            move_pt(&mut hpt, dx, dy);
            cell_of(&mut hpt, ssize);
            fill_line(pt, hpt, ps);
            k += 1;
        }
        if bz.eflag != 0 {
            pt = hpt;
            hpt = bz.ep;
            move_pt(&mut hpt, dx, dy);
            cell_of(&mut hpt, ssize);
            fill_line(pt, hpt, ps);
        }
    }
}
fn gen_box(bb0: Boxf, info: &mut GInfo, ssize: i32, margin: u32, center: Pt) {
    let bb = (
        (bb0.0.0.round(), bb0.0.1.round()),
        (bb0.1.0.round(), bb0.1.1.round()),
    );
    let mut ps = PointSet::new();
    let mut ll = (center.0 - margin as f64, center.1 - margin as f64);
    let mut ur = (
        center.0 + bb.1.0 - bb.0.0 + margin as f64,
        center.1 + bb.1.1 - bb.0.1 + margin as f64,
    );
    cell_of(&mut ll, ssize);
    ll = (ll.0.round(), ll.1.round());
    cell_of(&mut ur, ssize);
    ur = (ur.0.round(), ur.1.round());
    let mut x = ll.0;
    while x <= ur.0 {
        let mut y = ll.1;
        while y <= ur.1 {
            ps.add(x, y);
            y += 1.0;
        }
        x += 1.0;
    }
    info.cells = ps.points();
    let w = grid(bb0.1.0 - bb0.0.0 + 2.0 * margin as f64, ssize);
    let h = grid(bb0.1.1 - bb0.0.1 + 2.0 * margin as f64, ssize);
    info.perim = w + h;
}
fn nd_xsize(st: &DotState, n: usize) -> f64 {
    st.node[n].lw + st.node[n].rw
}
fn nd_ysize(st: &DotState, n: usize) -> f64 {
    st.node[n].ht
}
fn gen_poly(
    st: &mut DotState,
    g: &Graph,
    gi: GraphIx,
    root: Option<GraphIx>,
    info: &mut GInfo,
    ssize: i32,
    pinfo: &PackInfo,
    center: Pt,
    layout: &ModelLayout,
) -> i32 {
    let eg = root.unwrap_or(gi);
    let margin = pinfo.margin;
    let do_splines = pinfo.do_splines;
    let mut ps = PointSet::new();
    let dx = center.0 - st.graph(gi).bb.0.0.round();
    let dy = center.1 - st.graph(gi).bb.0.1.round();
    if pinfo.mode == PackMode::Clust {
        let nodes = state::members_of(st, g, gi);
        let alg_backup: Vec<Option<EdgeIx>> = nodes.iter().map_collect(|&n| st.node[n].alg);
        for &n in &nodes {
            st.node[n].alg = None;
        }
        for i in 0..st.graph(gi).n_cluster {
            let subg = st.graph(gi).clusters[i];
            let gbb = st.graph(subg).bb;
            let mut bb = (
                (gbb.0.0.round(), gbb.0.1.round()),
                (gbb.1.0.round(), gbb.1.1.round()),
            );
            if bb.1.0 > bb.0.0 && bb.1.1 > bb.0.1 {
                move_pt(&mut bb.0, dx, dy);
                move_pt(&mut bb.1, dx, dy);
                bb.0.0 -= margin as f64;
                bb.0.1 -= margin as f64;
                bb.1.0 += margin as f64;
                bb.1.1 += margin as f64;
                cell_of(&mut bb.0, ssize);
                bb.0 = (bb.0.0.round(), bb.0.1.round());
                cell_of(&mut bb.1, ssize);
                bb.1 = (bb.1.0.round(), bb.1.1.round());
                let mut x = bb.0.0;
                while x <= bb.1.0 {
                    let mut y = bb.0.1;
                    while y <= bb.1.1 {
                        ps.add(x, y);
                        y += 1.0;
                    }
                    x += 1.0;
                }
                for n in state::members_of(st, g, subg) {
                    st.node[n].clust = Some(subg);
                }
            }
        }
        for &n in &nodes {
            let ptf = st.node[n].coord;
            let mut pt = (ptf.0.round(), ptf.1.round());
            move_pt(&mut pt, dx, dy);
            if st.node[n].clust.is_none() {
                let s2 = (
                    (margin as f64 + nd_xsize(st, n) / 2.0).round(),
                    (margin as f64 + nd_ysize(st, n) / 2.0).round(),
                );
                let mut ll = (pt.0 - s2.0, pt.1 - s2.1);
                let mut ur = (pt.0 + s2.0, pt.1 + s2.1);
                cell_of(&mut ll, ssize);
                ll = (ll.0.round(), ll.1.round());
                cell_of(&mut ur, ssize);
                ur = (ur.0.round(), ur.1.round());
                let mut x = ll.0;
                while x <= ur.0 {
                    let mut y = ll.1;
                    while y <= ur.1 {
                        ps.add(x, y);
                        y += 1.0;
                    }
                    x += 1.0;
                }
                cell_of(&mut pt, ssize);
                pt = (pt.0.round(), pt.1.round());
                for e in state::graph_out_edges(st, g, eg, n) {
                    let spl = layout.splines[e].as_ref();
                    let head_coord = st.node[st.edge[e].head].coord;
                    fill_edge(spl, head_coord, pt, &mut ps, dx, dy, ssize, do_splines);
                }
            } else {
                cell_of(&mut pt, ssize);
                pt = (pt.0.round(), pt.1.round());
                for e in state::graph_out_edges(st, g, eg, n) {
                    if st.node[n].clust == st.node[st.edge[e].head].clust {
                        continue;
                    }
                    let spl = layout.splines[e].as_ref();
                    let head_coord = st.node[st.edge[e].head].coord;
                    fill_edge(spl, head_coord, pt, &mut ps, dx, dy, ssize, do_splines);
                }
            }
        }
        for (i, &n) in nodes.iter().enumerate() {
            st.node[n].alg = alg_backup[i];
        }
    } else {
        for n in state::members_of(st, g, gi) {
            let ptf = st.node[n].coord;
            let mut pt = (ptf.0.round(), ptf.1.round());
            move_pt(&mut pt, dx, dy);
            let s2 = (
                (margin as f64 + nd_xsize(st, n) / 2.0).round(),
                (margin as f64 + nd_ysize(st, n) / 2.0).round(),
            );
            let mut ll = (pt.0 - s2.0, pt.1 - s2.1);
            let mut ur = (pt.0 + s2.0, pt.1 + s2.1);
            cell_of(&mut ll, ssize);
            ll = (ll.0.round(), ll.1.round());
            cell_of(&mut ur, ssize);
            ur = (ur.0.round(), ur.1.round());
            let mut x = ll.0;
            while x <= ur.0 {
                let mut y = ll.1;
                while y <= ur.1 {
                    ps.add(x, y);
                    y += 1.0;
                }
                x += 1.0;
            }
            cell_of(&mut pt, ssize);
            pt = (pt.0.round(), pt.1.round());
            for e in state::graph_out_edges(st, g, eg, n) {
                let spl = layout.splines.get(e).and_then(|s| s.as_ref());
                let head_coord = st.node[st.edge[e].head].coord;
                fill_edge(spl, head_coord, pt, &mut ps, dx, dy, ssize, do_splines);
            }
        }
    }
    info.cells = ps.points();
    let w = grid(
        st.graph(gi).bb.1.0 - st.graph(gi).bb.0.0 + 2.0 * margin as f64,
        ssize,
    );
    let h = grid(
        st.graph(gi).bb.1.1 - st.graph(gi).bb.0.1 + 2.0 * margin as f64,
        ssize,
    );
    info.perim = w + h;
    0
}
fn fits(x: i32, y: i32, info: &GInfo, ps: &mut PointSet, step: i32, bbs: &[Boxf]) -> Option<Pt> {
    for &c in &info.cells {
        let cell = (c.0 + x as f64, c.1 + y as f64);
        if ps.contains(cell) {
            return None;
        }
    }
    let ll = (bbs[info.index].0.0.round(), bbs[info.index].0.1.round());
    let place = ((step * x) as f64 - ll.0, (step * y) as f64 - ll.1);
    for &c in &info.cells {
        ps.insert((c.0 + x as f64, c.1 + y as f64));
    }
    Some(place)
}
fn place_fixed(info: &GInfo, ps: &mut PointSet, center: Pt) -> Pt {
    let place = (-center.0, -center.1);
    for &c in &info.cells {
        ps.insert(c);
    }
    place
}
fn place_graph(
    i: usize,
    info: &GInfo,
    ps: &mut PointSet,
    step: i32,
    margin: u32,
    bbs: &[Boxf],
) -> Pt {
    let bb = bbs[info.index];
    if i == 0 {
        let w = grid(bb.1.0 - bb.0.0 + 2.0 * margin as f64, step);
        let h = grid(bb.1.1 - bb.0.1 + 2.0 * margin as f64, step);
        if let Some(place) = fits(-w / 2, -h / 2, info, ps, step, bbs) {
            return place;
        }
    }
    if let Some(place) = fits(0, 0, info, ps, step, bbs) {
        return place;
    }
    let w = (bb.1.0 - bb.0.0).ceil();
    let h = (bb.1.1 - bb.0.1).ceil();
    if w >= h {
        let mut bnd = 1;
        loop {
            let mut x;
            let mut y;
            x = 0;
            y = -bnd;
            while x < bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x += 1;
            }
            while y < bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y += 1;
            }
            while x > -bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x -= 1;
            }
            while y > -bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y -= 1;
            }
            while x < 0 {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x += 1;
            }
            bnd += 1;
        }
    } else {
        let mut bnd = 1;
        loop {
            let mut x;
            let mut y;
            y = 0;
            x = -bnd;
            while y > -bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y -= 1;
            }
            while x < bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x += 1;
            }
            while y < bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y += 1;
            }
            while x > -bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x -= 1;
            }
            while y > 0 {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y -= 1;
            }
            bnd += 1;
        }
    }
}
fn ucmpf(x: &AInfo, y: &AInfo, user_vals: &[PackVal]) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let dx = user_vals[x.index];
    let dy = user_vals[y.index];
    if dx > dy {
        Ordering::Greater
    } else if dx < dy {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}
fn acmpf(x: &AInfo, y: &AInfo) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let dx = x.height + x.width;
    let dy = y.height + y.width;
    if dx < dy {
        Ordering::Greater
    } else if dx > dy {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}
fn inc(m: bool, c: &mut usize, r: &mut usize, nc: usize, nr: usize) {
    if m {
        *c += 1;
        if *c == nc {
            *c = 0;
            *r += 1;
        }
    } else {
        *r += 1;
        if *r == nr {
            *r = 0;
            *c += 1;
        }
    }
}
fn array_rects(gs: &[Boxf], pinfo: &PackInfo) -> Option<Vec<Pt>> {
    let ng = gs.len();
    let mut places = vec![(0.0, 0.0); ng];
    let sz = pinfo.sz;
    let row_major;
    let nr;
    let nc;
    if pinfo.flags & PK_COL_MAJOR != 0 {
        row_major = false;
        if sz > 0 {
            nr = sz as usize;
            nc = ng.div_ceil(nr);
        } else {
            nr = (ng as f64).sqrt().ceil() as usize;
            nc = ng.div_ceil(nr);
        }
    } else {
        row_major = true;
        if sz > 0 {
            nc = sz as usize;
            nr = ng.div_ceil(nc);
        } else {
            nc = (ng as f64).sqrt().ceil() as usize;
            nr = ng.div_ceil(nc);
        }
    }
    let mut widths = vec![0.0f64; nc + 1];
    let mut heights = vec![0.0f64; nr + 1];
    let info: Vec<AInfo> = (0..ng).map_collect(|i| AInfo {
        width: gs[i].1.0 - gs[i].0.0 + pinfo.margin as f64,
        height: gs[i].1.1 - gs[i].0.1 + pinfo.margin as f64,
        index: i,
    });
    let mut sinfo: Vec<usize> = (0..ng).collect_vec();
    if let Some(vals) = &pinfo.vals {
        crate::common::sort::sort_by(&mut sinfo, &mut |&a, &b| ucmpf(&info[a], &info[b], vals));
    } else if pinfo.flags & PK_INPUT_ORDER == 0 {
        crate::common::sort::sort_by(&mut sinfo, &mut |&a, &b| acmpf(&info[a], &info[b]));
    }
    let mut r = 0usize;
    let mut c = 0usize;
    for i in 0..ng {
        let ip = &info[sinfo[i]];
        widths[c] = widths[c].max(ip.width);
        heights[r] = heights[r].max(ip.height);
        inc(row_major, &mut c, &mut r, nc, nr);
    }
    let mut wd = 0.0;
    for slot in widths.iter_mut().take(nc + 1) {
        let v = *slot;
        *slot = wd;
        wd += v;
    }
    let mut ht = 0.0;
    for i in (1..=nr).rev() {
        let v = heights[i - 1];
        heights[i] = ht;
        ht += v;
    }
    heights[0] = ht;
    let mut r = 0usize;
    let mut c = 0usize;
    for i in 0..ng {
        let ip = &info[sinfo[i]];
        let idx = ip.index;
        let bb = gs[idx];
        if pinfo.flags & PK_LEFT_ALIGN != 0 {
            places[idx].0 = widths[c].round();
        } else if pinfo.flags & PK_RIGHT_ALIGN != 0 {
            places[idx].0 = (widths[c + 1] - (bb.1.0 - bb.0.0)).round();
        } else {
            places[idx].0 = ((widths[c] + widths[c + 1] - bb.1.0 - bb.0.0) / 2.0).round();
        }
        if pinfo.flags & PK_TOP_ALIGN != 0 {
            places[idx].1 = (heights[r] - (bb.1.1 - bb.0.1)).round();
        } else if pinfo.flags & PK_BOT_ALIGN != 0 {
            places[idx].1 = heights[r + 1].round();
        } else {
            places[idx].1 = ((heights[r] + heights[r + 1] - bb.1.1 - bb.0.1) / 2.0).round();
        }
        inc(row_major, &mut c, &mut r, nc, nr);
    }
    Some(places)
}
fn poly_rects(gs: &[Boxf], pinfo: &PackInfo) -> Option<Vec<Pt>> {
    let ng = gs.len();
    let step_size = compute_step(ng, gs, pinfo.margin);
    if step_size <= 0 {
        unreachable!("pack.c:724-725: computeStep's clamp (pack.c:87-88) makes stepSize >= 1");
    }
    let mut infos: Vec<GInfo> = Vec::with_capacity(ng);
    for (i, &gbb) in gs.iter().enumerate() {
        let mut info = GInfo {
            index: i,
            ..GInfo::default()
        };
        gen_box(gbb, &mut info, step_size, pinfo.margin, (0.0, 0.0));
        infos.push(info);
    }
    let mut order: Vec<usize> = (0..ng).collect_vec();
    crate::common::sort::sort_by(&mut order, &mut |&a, &b| cmpf(&infos[a], &infos[b]));
    let mut ps = PointSet::new();
    let mut places = vec![(0.0, 0.0); ng];
    for (i, &si) in order.iter().enumerate() {
        let info = &infos[si];
        let place = place_graph(i, info, &mut ps, step_size, pinfo.margin, gs);
        places[info.index] = place;
    }
    Some(places)
}
fn compute_bb(st: &mut DotState, g: &Graph, gi: GraphIx, layout: &ModelLayout) {
    let members: Vec<VNodeId> = state::members_of(st, g, gi);
    let clusters = st.graph(gi).clusters.clone();
    let n_cluster = st.graph(gi).n_cluster;
    if members.is_empty() && n_cluster == 0 {
        st.graph_mut(gi).bb = ((0.0, 0.0), (0.0, 0.0));
        return;
    }
    let mut bb: Boxf = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for &n in &members {
        let ni = n as usize;
        let ptf = match st.node[ni].pos {
            Some(p) => (
                p.0 * crate::common::shape::POINTS_PER_INCH,
                p.1 * crate::common::shape::POINTS_PER_INCH,
            ),
            None => st.node[ni].coord,
        };
        let s2 = (
            (st.node[ni].lw + st.node[ni].rw) / 2.0,
            st.node[ni].ht / 2.0,
        );
        expand_bb(
            &mut bb,
            ((ptf.0 - s2.0, ptf.1 - s2.1), (ptf.0 + s2.0, ptf.1 + s2.1)),
        );
        if st.node[ni].xlabel.is_some()
            && let Some(Some(pos)) = layout.node_xlabel_pos.get(ni)
        {
            if let Some(l) = &st.node[ni].xlabel {
                bb = add_label_bb(bb, *pos, l.dimen, false);
            }
        }
        for e in state::graph_out_edges(st, g, gi, n) {
            let list = st
                .edge
                .get(e)
                .and_then(|x| x.spl.as_ref())
                .map(|s| &s.list)
                .or_else(|| {
                    layout
                        .splines
                        .get(e)
                        .and_then(|s| s.as_ref())
                        .map(|s| &s.list)
                });
            let Some(list) = list else {
                continue;
            };
            for b in list {
                for &p in &b.list {
                    expand_bp(&mut bb, p);
                }
            }
            for (lab, row) in [
                (&st.edge[e].label, &layout.edge_label_pos),
                (&st.edge[e].head_label, &layout.head_label_pos),
                (&st.edge[e].tail_label, &layout.tail_label_pos),
                (&st.edge[e].xlabel, &layout.edge_xlabel_pos),
            ] {
                let pos = match lab {
                    Some(l) if l.set => Some(l.pos),
                    _ => row.get(e).copied().flatten(),
                };
                if let (Some(pos), Some(l)) = (pos, lab) {
                    bb = add_label_bb(bb, pos, l.dimen, false);
                }
            }
        }
    }
    for c in &clusters {
        expand_bb(&mut bb, st.graph(*c).bb);
    }
    if let Some(l) = &st.graph(gi).label {
        if l.set {
            bb = add_label_bb(bb, l.pos, l.dimen, false);
        }
    }
    st.graph_mut(gi).bb = bb;
}
fn expand_bp(bb: &mut Boxf, p: (f64, f64)) {
    bb.0.0 = bb.0.0.min(p.0);
    bb.0.1 = bb.0.1.min(p.1);
    bb.1.0 = bb.1.0.max(p.0);
    bb.1.1 = bb.1.1.max(p.1);
}
fn graph_attr<'a>(st: &DotState, g: &'a Graph, gi: GraphIx, name: &str) -> Option<&'a str> {
    g.attr(&st.graph(gi).path, AttrCat::Graph, name)
}
fn sscanf_int(p: &str) -> Option<i32> {
    crate::common::strconv::c_strtol(p).map(|v| v as i32)
}
fn poly_graphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: Option<GraphIx>,
    pinfo: &PackInfo,
    layout: &ModelLayout,
) -> Option<Vec<Pt>> {
    let ng = gis.len();
    if ng == 0 {
        return None;
    }
    let fixed = pinfo.fixed.as_deref();
    let mut fixed_cnt = 0;
    let mut fixed_bb: Boxf = ((0.0, 0.0), (0.0, 0.0));
    for (i, &gi) in gis.iter().enumerate() {
        compute_bb(st, g, gi, layout);
        if let Some(fixed) = fixed
            && fixed[i]
        {
            let gbb = st.graph(gi).bb;
            let bb = (
                (gbb.0.0.round(), gbb.0.1.round()),
                (gbb.1.0.round(), gbb.1.1.round()),
            );
            if fixed_cnt > 0 {
                fixed_bb.0.0 = fixed_bb.0.0.min(bb.0.0);
                fixed_bb.0.1 = fixed_bb.0.1.min(bb.0.1);
                fixed_bb.1.0 = fixed_bb.1.0.max(bb.1.0);
                fixed_bb.1.1 = fixed_bb.1.1.max(bb.1.1);
            } else {
                fixed_bb = bb;
            }
            fixed_cnt += 1;
        }
    }
    let bbs: Vec<Boxf> = gis.iter().map_collect(|&gi| st.graph(gi).bb);
    let step_size = compute_step(ng, &bbs, pinfo.margin);
    if step_size <= 0 {
        return None;
    }
    let mut center = (0.0, 0.0);
    if fixed.is_some() {
        center.0 = ((fixed_bb.0.0 + fixed_bb.1.0) / 2.0).round();
        center.1 = ((fixed_bb.0.1 + fixed_bb.1.1) / 2.0).round();
    }
    let mut infos: Vec<GInfo> = Vec::with_capacity(ng);
    for (i, &gi) in gis.iter().enumerate() {
        let mut info = GInfo {
            index: i,
            ..GInfo::default()
        };
        if pinfo.mode == PackMode::Graph {
            gen_box(st.graph(gi).bb, &mut info, step_size, pinfo.margin, center);
        } else {
            let rc = gen_poly(st, g, gi, root, &mut info, step_size, pinfo, center, layout);
            if rc != 0 {
                return None;
            }
        }
        infos.push(info);
    }
    let mut order: Vec<usize> = (0..ng).collect_vec();
    crate::common::sort::sort_by(&mut order, &mut |&a, &b| cmpf(&infos[a], &infos[b]));
    let mut ps = PointSet::new();
    let mut places = vec![(0.0, 0.0); ng];
    match fixed {
        Some(fixed) => {
            for (i, &si) in order.iter().enumerate() {
                let info = &infos[si];
                if fixed[i] {
                    let place = place_fixed(info, &mut ps, center);
                    places[info.index] = place;
                }
            }
            for (i, &si) in order.iter().enumerate() {
                let info = &infos[si];
                if !fixed[i] {
                    let place = place_graph(i, info, &mut ps, step_size, pinfo.margin, &bbs);
                    places[info.index] = place;
                }
            }
        }
        None => {
            for (i, &si) in order.iter().enumerate() {
                let info = &infos[si];
                let place = place_graph(i, info, &mut ps, step_size, pinfo.margin, &bbs);
                places[info.index] = place;
            }
        }
    }
    Some(places)
}
pub fn put_graphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: Option<GraphIx>,
    pinfo: &mut PackInfo,
    layout: &ModelLayout,
) -> Option<Vec<Pt>> {
    if gis.is_empty() {
        return None;
    }
    if pinfo.mode <= PackMode::Graph {
        return poly_graphs(st, g, gis, root, pinfo, layout);
    }
    let ng = gis.len();
    let mut bbs: Vec<Boxf> = Vec::with_capacity(ng);
    for &gi in gis {
        compute_bb(st, g, gi, layout);
        bbs.push(st.graph(gi).bb);
    }
    let mut pts = None;
    if pinfo.mode == PackMode::Array {
        if pinfo.flags & PK_USER_VALS != 0 {
            let mut vals = vec![0 as PackVal; ng];
            for (i, &gi) in gis.iter().enumerate() {
                let s = graph_attr(st, g, gi, "sortv");
                if let Some(s) = s
                    && let Some(v) = sscanf_int(s)
                    && v >= 0
                {
                    vals[i] = v as PackVal;
                }
            }
            pinfo.vals = Some(vals);
        }
        pts = array_rects(&bbs, pinfo);
        if pinfo.flags & PK_USER_VALS != 0 {
            pinfo.vals = None;
        }
    }
    pts
}
pub fn put_rects(bbs: &[Boxf], pinfo: &PackInfo) -> Option<Vec<Pt>> {
    let ng = bbs.len();
    if ng == 0 {
        return None;
    }
    if pinfo.mode == PackMode::Node || pinfo.mode == PackMode::Clust {
        return None;
    }
    if pinfo.mode == PackMode::Graph {
        return poly_rects(bbs, pinfo);
    }
    if pinfo.mode == PackMode::Array {
        return array_rects(bbs, pinfo);
    }
    None
}
pub fn pack_rects(bbs: &mut [Boxf], pinfo: &PackInfo) -> i32 {
    let ng = bbs.len();
    if ng <= 1 {
        return 0;
    }
    let Some(pp) = put_rects(bbs, pinfo) else {
        return 1;
    };
    for i in 0..ng {
        let p = pp[i];
        bbs[i].0.0 += p.0;
        bbs[i].0.1 += p.1;
        bbs[i].1.0 += p.0;
        bbs[i].1.1 += p.1;
    }
    0
}
fn shift_edge(layout: &mut ModelLayout, e: EdgeIx, dx: f64, dy: f64) {
    for row in [
        &mut layout.edge_label_pos,
        &mut layout.edge_xlabel_pos,
        &mut layout.head_label_pos,
        &mut layout.tail_label_pos,
    ] {
        if let Some(Some(p)) = row.get_mut(e) {
            p.0 += dx;
            p.1 += dy;
        }
    }
    let Some(spl) = layout.splines.get_mut(e).and_then(|s| s.as_mut()) else {
        return;
    };
    for bz in &mut spl.list {
        for k in 0..bz.list.len() {
            bz.list[k].0 += dx;
            bz.list[k].1 += dy;
        }
        if bz.sflag != 0 {
            bz.sp.0 += dx;
            bz.sp.1 += dy;
        }
        if bz.eflag != 0 {
            bz.ep.0 += dx;
            bz.ep.1 += dy;
        }
    }
}
fn shift_edge_state(st: &mut DotState, e: EdgeIx, dx: f64, dy: f64) {
    let edge = &mut st.edge[e];
    for l in [
        &mut edge.label,
        &mut edge.xlabel,
        &mut edge.head_label,
        &mut edge.tail_label,
    ]
    .into_iter()
    .flatten()
    {
        l.pos.0 += dx;
        l.pos.1 += dy;
    }
    let Some(spl) = &mut edge.spl else {
        return;
    };
    for bz in &mut spl.list {
        for k in 0..bz.list.len() {
            bz.list[k].0 += dx;
            bz.list[k].1 += dy;
        }
        if bz.sflag != 0 {
            bz.sp.0 += dx;
            bz.sp.1 += dy;
        }
        if bz.eflag != 0 {
            bz.ep.0 += dx;
            bz.ep.1 += dy;
        }
    }
}
fn shift_graph(st: &mut DotState, gi: GraphIx, dx: f64, dy: f64) {
    let bb = st.graph(gi).bb;
    st.graph_mut(gi).bb = ((bb.0.0 + dx, bb.0.1 + dy), (bb.1.0 + dx, bb.1.1 + dy));
    if let Some(l) = &mut st.graph_mut(gi).label
        && l.set
    {
        l.pos.0 += dx;
        l.pos.1 += dy;
    }
    let clusters = st.graph(gi).clusters.clone();
    for &subg in clusters.iter().take(st.graph(gi).n_cluster) {
        shift_graph(st, subg, dx, dy);
    }
}
pub fn shift_graphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    pp: &[Pt],
    root: Option<GraphIx>,
    layout: &mut ModelLayout,
    do_splines: bool,
) -> i32 {
    if gis.is_empty() {
        return 0;
    }
    for (i, &gi) in gis.iter().enumerate() {
        let eg = root.unwrap_or(gi);
        let p = pp[i];
        let dx = p.0;
        let dy = p.1;
        let fx = dx / POINTS_PER_INCH;
        let fy = dy / POINTS_PER_INCH;
        for n in state::members_of(st, g, gi) {
            let pos = st.node[n]
                .pos
                .expect("ND_pos(n) allocated (attachPos, dotinit.c:367-369)");
            st.node[n].pos = Some((pos.0 + fx, pos.1 + fy));
            st.node[n].coord.0 += dx;
            st.node[n].coord.1 += dy;
            if let Some(Some(xp)) = layout.node_xlabel_pos.get_mut(n) {
                xp.0 += dx;
                xp.1 += dy;
            }
            if do_splines {
                for e in state::graph_out_edges(st, g, eg, n) {
                    shift_edge(layout, e, dx, dy);
                    shift_edge_state(st, e, dx, dy);
                }
            }
        }
        shift_graph(st, gi, dx, dy);
    }
    0
}
pub fn pack_graphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: Option<GraphIx>,
    layout: &mut ModelLayout,
    pinfo: &mut PackInfo,
) -> i32 {
    let Some(pp) = put_graphs(st, g, gis, root, pinfo, layout) else {
        return 1;
    };
    shift_graphs(st, g, gis, &pp, root, layout, pinfo.do_splines)
}
fn expand_bb(b0: &mut Boxf, b1: Boxf) {
    b0.0.0 = b0.0.0.min(b1.0.0);
    b0.0.1 = b0.0.1.min(b1.0.1);
    b0.1.0 = b0.1.0.max(b1.1.0);
    b0.1.1 = b0.1.1.max(b1.1.1);
}
pub fn pack_subgraphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: GraphIx,
    layout: &mut ModelLayout,
    pinfo: &mut PackInfo,
) -> i32 {
    let ret = pack_graphs(st, g, gis, Some(root), layout, pinfo);
    if ret == 0 {
        compute_bb(st, g, root, layout);
        let mut bb = st.graph(root).bb;
        for &gi in gis {
            for j in 0..st.graph(gi).n_cluster {
                let cb = st.graph(st.graph(gi).clusters[j]).bb;
                expand_bb(&mut bb, cb);
            }
        }
        st.graph_mut(root).bb = bb;
    }
    ret
}
pub fn pack_graph(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: GraphIx,
    layout: &mut ModelLayout,
    fixed: Option<Vec<bool>>,
) -> i32 {
    let mut info = PackInfo::default();
    get_pack_info(st, g, root, PackMode::Graph, CL_OFFSET, &mut info);
    info.do_splines = true;
    info.fixed = fixed;
    let ret = pack_subgraphs(st, g, gis, root, layout, &mut info);
    if ret == 0 {
        unimplemented!(
            "dotneato_postprocess (postproc.c) — reached from pack_graph \
             (pack.c:1139); the attach pass is T7a"
        );
    }
    ret
}
fn chk_flags<'a>(p: &'a str, pinfo: &mut PackInfo) -> &'a str {
    let mut p = p;
    if p.as_bytes().first() != Some(&b'_') {
        return p;
    }
    p = &p[1..];
    loop {
        match p.as_bytes().first() {
            Some(b'c') => {
                pinfo.flags |= PK_COL_MAJOR;
                p = &p[1..];
            }
            Some(b'i') => {
                pinfo.flags |= PK_INPUT_ORDER;
                p = &p[1..];
            }
            Some(b'u') => {
                pinfo.flags |= PK_USER_VALS;
                p = &p[1..];
            }
            Some(b't') => {
                pinfo.flags |= PK_TOP_ALIGN;
                p = &p[1..];
            }
            Some(b'b') => {
                pinfo.flags |= PK_BOT_ALIGN;
                p = &p[1..];
            }
            Some(b'l') => {
                pinfo.flags |= PK_LEFT_ALIGN;
                p = &p[1..];
            }
            Some(b'r') => {
                pinfo.flags |= PK_RIGHT_ALIGN;
                p = &p[1..];
            }
            _ => break,
        }
    }
    p
}
pub fn parse_pack_mode_info(p: Option<&str>, dflt: PackMode, pinfo: &mut PackInfo) -> PackMode {
    pinfo.flags = 0;
    pinfo.mode = dflt;
    pinfo.sz = 0;
    pinfo.vals = None;
    if let Some(p) = p {
        if let Some(p) = p.strip_prefix("array") {
            pinfo.mode = PackMode::Array;
            let p = chk_flags(p, pinfo);
            if let Some(i) = sscanf_int(p)
                && i > 0
            {
                pinfo.sz = i;
            }
        } else if let Some(rest) = p.strip_prefix("aspect") {
            pinfo.mode = PackMode::Aspect;
            match crate::common::strconv::c_strtod(rest) {
                Some((v, _)) if (v as f32) > 0.0 => pinfo.aspect = v as f32,
                _ => pinfo.aspect = 1.0,
            }
        } else if p == "cluster" {
            pinfo.mode = PackMode::Clust;
        } else if p == "graph" {
            pinfo.mode = PackMode::Graph;
        } else if p == "node" {
            pinfo.mode = PackMode::Node;
        }
    }
    pinfo.mode
}
pub fn get_pack_mode_info(
    st: &DotState,
    g: &Graph,
    gi: GraphIx,
    dflt: PackMode,
    pinfo: &mut PackInfo,
) -> PackMode {
    parse_pack_mode_info(graph_attr(st, g, gi, "packmode"), dflt, pinfo)
}
pub fn get_pack_mode(st: &DotState, g: &Graph, gi: GraphIx, dflt: PackMode) -> PackMode {
    let mut info = PackInfo::default();
    get_pack_mode_info(st, g, gi, dflt, &mut info)
}
pub fn get_pack_from_attr(p: Option<&str>, not_def: i32, dflt: i32) -> i32 {
    let mut v = not_def;
    if let Some(p) = p {
        let matched_nonneg = match sscanf_int(p) {
            Some(i) if i >= 0 => {
                v = i;
                true
            }
            _ => false,
        };
        if !matched_nonneg
            && (p.as_bytes().first() == Some(&b't') || p.as_bytes().first() == Some(&b'T'))
        {
            v = dflt;
        }
    }
    v
}
pub fn get_pack(st: &DotState, g: &Graph, gi: GraphIx, not_def: i32, dflt: i32) -> i32 {
    get_pack_from_attr(graph_attr(st, g, gi, "pack"), not_def, dflt)
}
pub fn get_pack_info(
    st: &DotState,
    g: &Graph,
    gi: GraphIx,
    dflt: PackMode,
    dflt_margin: i32,
    pinfo: &mut PackInfo,
) -> PackMode {
    pinfo.margin = get_pack(st, g, gi, dflt_margin, dflt_margin) as u32;
    pinfo.do_splines = false;
    pinfo.fixed = None;
    get_pack_mode_info(st, g, gi, dflt, pinfo)
}
/// Plain-graph variant of [`get_pack_info`] for engines that have no
/// `DotState` wrapper (circo/twopi pack glue).
pub fn get_pack_info_graph(
    g: &Graph,
    path: &[usize],
    dflt: PackMode,
    dflt_margin: i32,
    pinfo: &mut PackInfo,
) -> PackMode {
    pinfo.margin = get_pack_from_attr(
        g.attr(path, AttrCat::Graph, "pack"),
        dflt_margin,
        dflt_margin,
    ) as u32;
    pinfo.do_splines = false;
    pinfo.fixed = None;
    parse_pack_mode_info(g.attr(path, AttrCat::Graph, "packmode"), dflt, pinfo)
}
pub struct NodePackGraph {
    pub bb: Boxf,
    pub nodes: Vec<(Pt, f64, f64)>,
    pub out_edges: Vec<Vec<(Option<Spline>, Pt)>>,
}

/// Build one packer input graph from engine geometry closures: node centre
/// and outline size plus each node's outgoing spline/head-coordinate rows.
/// The bounding box is derived from the node boxes, matching every engine's
/// pre-pack box before splines and labels widen it.
pub fn node_pack_graph(
    members: &[usize],
    mut node: impl FnMut(usize) -> (Pt, f64, f64),
    mut out_edges: impl FnMut(usize) -> Vec<(Option<Spline>, Pt)>,
) -> NodePackGraph {
    let mut nodes = Vec::with_capacity(members.len());
    let mut out = Vec::with_capacity(members.len());
    let mut bb: Boxf = if members.is_empty() {
        ((0.0, 0.0), (0.0, 0.0))
    } else {
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN))
    };
    for &member in members {
        let (coord, xsize, ysize) = node(member);
        if !members.is_empty() {
            bb.0.0 = bb.0.0.min(coord.0 - xsize / 2.0);
            bb.0.1 = bb.0.1.min(coord.1 - ysize / 2.0);
            bb.1.0 = bb.1.0.max(coord.0 + xsize / 2.0);
            bb.1.1 = bb.1.1.max(coord.1 + ysize / 2.0);
        }
        nodes.push((coord, xsize, ysize));
        out.push(out_edges(member));
    }
    NodePackGraph {
        bb,
        nodes,
        out_edges: out,
    }
}

/// Widen a packer input bounding box by every routed spline point.
pub fn expand_bb_by_splines(bb: &mut Boxf, splines: &[Option<Spline>]) {
    for spl in splines.iter().flatten() {
        for bez in &spl.list {
            for p in &bez.list {
                bb.0.0 = bb.0.0.min(p.0);
                bb.0.1 = bb.0.1.min(p.1);
                bb.1.0 = bb.1.0.max(p.0);
                bb.1.1 = bb.1.1.max(p.1);
            }
        }
    }
}
fn gen_poly_nodes(
    gi: usize,
    graphs: &[NodePackGraph],
    info: &mut GInfo,
    ssize: i32,
    pinfo: &PackInfo,
    center: Pt,
) {
    let g0 = &graphs[gi];
    let margin = pinfo.margin;
    let do_splines = pinfo.do_splines;
    let (bb_ll, bb_ur) = if g0.nodes.is_empty() {
        ((0.0, 0.0), (0.0, 0.0))
    } else {
        g0.bb
    };
    let dx = center.0 - bb_ll.0.round();
    let dy = center.1 - bb_ll.1.round();
    let mut ps = PointSet::new();
    for (ni, (ptf, xsize, ysize)) in g0.nodes.iter().enumerate() {
        let mut pt = (ptf.0.round(), ptf.1.round());
        move_pt(&mut pt, dx, dy);
        let s2 = (
            (margin as f64 + xsize / 2.0).round(),
            (margin as f64 + ysize / 2.0).round(),
        );
        let mut ll = (pt.0 - s2.0, pt.1 - s2.1);
        let mut ur = (pt.0 + s2.0, pt.1 + s2.1);
        cell_of(&mut ll, ssize);
        ll = (ll.0.round(), ll.1.round());
        cell_of(&mut ur, ssize);
        ur = (ur.0.round(), ur.1.round());
        let mut x = ll.0;
        while x <= ur.0 {
            let mut y = ll.1;
            while y <= ur.1 {
                ps.add(x, y);
                y += 1.0;
            }
            x += 1.0;
        }
        cell_of(&mut pt, ssize);
        pt = (pt.0.round(), pt.1.round());
        for (spl, head_coord) in &g0.out_edges[ni] {
            fill_edge(
                spl.as_ref(),
                *head_coord,
                pt,
                &mut ps,
                dx,
                dy,
                ssize,
                do_splines,
            );
        }
    }
    info.cells = ps.points();
    let w = grid(bb_ur.0 - bb_ll.0 + 2.0 * margin as f64, ssize);
    let h = grid(bb_ur.1 - bb_ll.1 + 2.0 * margin as f64, ssize);
    info.perim = w + h;
}
pub fn poly_graphs_nodes(graphs: &mut [NodePackGraph], pinfo: &mut PackInfo) -> Option<Vec<Pt>> {
    let ng = graphs.len();
    if ng == 0 {
        return None;
    }
    let fixed = pinfo.fixed.as_deref();
    let mut fixed_cnt = 0;
    let mut fixed_bb: Boxf = ((0.0, 0.0), (0.0, 0.0));
    for (i, g0) in graphs.iter().enumerate() {
        if let Some(fixed) = fixed
            && fixed[i]
        {
            let bb = (
                (g0.bb.0.0.round(), g0.bb.0.1.round()),
                (g0.bb.1.0.round(), g0.bb.1.1.round()),
            );
            if fixed_cnt > 0 {
                fixed_bb.0.0 = fixed_bb.0.0.min(bb.0.0);
                fixed_bb.0.1 = fixed_bb.0.1.min(bb.0.1);
                fixed_bb.1.0 = fixed_bb.1.0.max(bb.1.0);
                fixed_bb.1.1 = fixed_bb.1.1.max(bb.1.1);
            } else {
                fixed_bb = bb;
            }
            fixed_cnt += 1;
        }
    }
    let bbs: Vec<Boxf> = graphs.iter().map_collect(|g0| g0.bb);
    let step_size = compute_step(ng, &bbs, pinfo.margin);
    if step_size <= 0 {
        return None;
    }
    let mut center = (0.0, 0.0);
    if fixed.is_some() {
        center.0 = ((fixed_bb.0.0 + fixed_bb.1.0) / 2.0).round();
        center.1 = ((fixed_bb.0.1 + fixed_bb.1.1) / 2.0).round();
    }
    let mut infos: Vec<GInfo> = Vec::with_capacity(ng);
    for (i, _) in graphs.iter().enumerate() {
        let mut info = GInfo {
            index: i,
            ..GInfo::default()
        };
        gen_poly_nodes(i, graphs, &mut info, step_size, pinfo, center);
        infos.push(info);
    }
    let mut order: Vec<usize> = (0..ng).collect_vec();
    crate::common::sort::sort_by(&mut order, &mut |&a, &b| cmpf(&infos[a], &infos[b]));
    let mut ps = PointSet::new();
    let mut places = vec![(0.0, 0.0); ng];
    match fixed {
        Some(fixed) => {
            for (i, &si) in order.iter().enumerate() {
                if fixed[i] {
                    let place = place_fixed(&infos[si], &mut ps, center);
                    places[infos[si].index] = place;
                }
            }
            for (i, &si) in order.iter().enumerate() {
                if !fixed[i] {
                    let place = place_graph(i, &infos[si], &mut ps, step_size, pinfo.margin, &bbs);
                    places[infos[si].index] = place;
                }
            }
        }
        None => {
            for (i, &si) in order.iter().enumerate() {
                let place = place_graph(i, &infos[si], &mut ps, step_size, pinfo.margin, &bbs);
                places[infos[si].index] = place;
            }
        }
    }
    Some(places)
}
/// Shift one component's routed splines and label anchor rows by a pack
/// placement offset.  Missing label rows are materialized only when the edge
/// actually declares the corresponding label, matching the component pack
/// post-pass in neato/sfdp.
pub struct EdgeShiftRows<'a> {
    pub label: &'a mut [Option<Pt>],
    pub head_label: &'a mut [Option<Pt>],
    pub tail_label: &'a mut [Option<Pt>],
    pub xlabel: Option<&'a mut [Option<Pt>]>,
}

fn shift_label_row(g: &Graph, ei: usize, name: &str, offset: Pt, row: &mut [Option<Pt>]) {
    if ei >= row.len() {
        return;
    }
    if row[ei].is_none() && crate::layout::support::nodeinit::edge_has_label_record(g, ei, name) {
        row[ei] = Some((0.0, 0.0));
    }
    if let Some(p) = row[ei].as_mut() {
        p.0 += offset.0;
        p.1 += offset.1;
    }
}

pub fn shift_edge_artifact(
    g: &Graph,
    ei: usize,
    offset: Pt,
    spline: &mut Option<Spline>,
    rows: EdgeShiftRows<'_>,
) {
    shift_label_row(g, ei, "label", offset, rows.label);
    shift_label_row(g, ei, "headlabel", offset, rows.head_label);
    shift_label_row(g, ei, "taillabel", offset, rows.tail_label);
    if let Some(xlabel) = rows.xlabel {
        shift_label_row(g, ei, "xlabel", offset, xlabel);
    }
    if let Some(sp) = spline {
        for bez in &mut sp.list {
            for p in &mut bez.list {
                p.0 += offset.0;
                p.1 += offset.1;
            }
            bez.sp.0 += offset.0;
            bez.sp.1 += offset.1;
            bez.ep.0 += offset.0;
            bez.ep.1 += offset.1;
        }
    }
}

pub fn shift_node_coords(coords: &mut [Pt], members: &[usize], offset: Pt) {
    for &n in members {
        if let Some(c) = coords.get_mut(n) {
            c.0 += offset.0;
            c.1 += offset.1;
        }
    }
}
#[cfg(test)]
mod gate_tests {
    use super::{compute_step, expand_bb_by_splines, node_pack_graph};
    use crate::cgraph::model::{Bezier, Spline};
    #[test]
    fn compute_step_counts_the_margin_on_both_sides() {
        let bbs = [((0.0, 0.0), (3.0, 3.0)), ((0.0, 0.0), (3.0, 3.0))];
        assert_eq!(compute_step(2, &bbs, 8), 2);
        assert_eq!(compute_step(2, &bbs, 1), 1);
    }

    #[test]
    fn node_pack_graph_builds_rows_and_bbox_from_geometry() {
        let graph = node_pack_graph(
            &[1, 4],
            |n| ((10.0 * n as f64, 5.0), 4.0, 2.0),
            |n| vec![(None, (n as f64, 0.0))],
        );
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.out_edges.len(), 2);
        assert_eq!(graph.bb, ((8.0, 4.0), (42.0, 6.0)));
        let mut bb = graph.bb;
        let spline = Spline {
            list: vec![Bezier {
                list: vec![(-3.0, 1.0), (50.0, 9.0)],
                sflag: 0,
                eflag: 0,
                sp: (0.0, 0.0),
                ep: (0.0, 0.0),
            }],
            bb: ((0.0, 0.0), (0.0, 0.0)),
        };
        expand_bb_by_splines(&mut bb, &[Some(spline)]);
        assert_eq!(bb, ((-3.0, 1.0), (50.0, 9.0)));
        let empty = node_pack_graph(&[], |_| ((0.0, 0.0), 1.0, 1.0), |_| Vec::new());
        assert_eq!(empty.bb, ((0.0, 0.0), (0.0, 0.0)));
    }
}
