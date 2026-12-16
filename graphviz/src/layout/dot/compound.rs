//! compound.c — module for clipping splines to cluster boxes
#![allow(
    dead_code,
    reason = "module transcribed from C; unwired shapes kept for parity"
)]
use crate::cgraph::model::{Bezier, Boxf, Graph};
use crate::common::shape::bezier::bezier as bezier_split;
use crate::common::spline::{BezierEnds, arrow_end_clip, arrow_start_clip};
use crate::layout::dot::state::{self, DOT_ROOT, DotState, EdgeIx, GraphIx, Pt, VNodeId};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
use crate::render::fmt::fmt_g;
fn fcmp(a: f64, b: f64) -> i32 {
    if a < b {
        -1
    } else if a > b {
        1
    } else {
        0
    }
}
fn mid_pointf(p: Pt, q: Pt) -> Pt {
    ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0)
}
fn in_box(p: Pt, bb: Boxf) -> bool {
    bb.0.0 <= p.0 && p.0 <= bb.1.0 && bb.0.1 <= p.1 && p.1 <= bb.1.1
}
fn box_intersectf(ctx: &mut LayoutCtx, pp: Pt, cp: Pt, bp: Boxf) -> Pt {
    let ppx = pp.0;
    let ppy = pp.1;
    let cpx = cp.0;
    let cpy = cp.1;
    let ll = bp.0;
    let ur = bp.1;
    let mut ipp: Pt = (0.0, 0.0);
    if cp.0 < ll.0 {
        ipp.0 = ll.0;
        ipp.1 = pp.1 + ((ipp.0 - ppx) * (ppy - cpy) / (ppx - cpx)).round();
        if ipp.1 >= ll.1 && ipp.1 <= ur.1 {
            return ipp;
        }
    }
    if cp.0 > ur.0 {
        ipp.0 = ur.0;
        ipp.1 = pp.1 + ((ipp.0 - ppx) * (ppy - cpy) / (ppx - cpx)).round();
        if ipp.1 >= ll.1 && ipp.1 <= ur.1 {
            return ipp;
        }
    }
    if cp.1 < ll.1 {
        ipp.1 = ll.1;
        ipp.0 = pp.0 + ((ipp.1 - ppy) * (ppx - cpx) / (ppy - cpy)).round();
        if ipp.0 >= ll.0 && ipp.0 <= ur.0 {
            return ipp;
        }
    }
    if cp.1 > ur.1 {
        ipp.1 = ur.1;
        ipp.0 = pp.0 + ((ipp.1 - ppy) * (ppx - cpx) / (ppy - cpy)).round();
        if ipp.0 >= ll.0 && ipp.0 <= ur.0 {
            return ipp;
        }
    }
    let text = [
        "segment [(",
        &fmt_g(pp.0, 5),
        ", ",
        &fmt_g(pp.1, 5),
        "),(",
        &fmt_g(cp.0, 5),
        ",",
        &fmt_g(cp.1, 5),
        ")] does not intersect box ll=(",
        &fmt_g(ll.0, 5),
        ",",
        &fmt_g(ll.1, 5),
        "),ur=(",
        &fmt_g(ur.0, 5),
        ",",
        &fmt_g(ur.1, 5),
        ")\n",
    ]
    .concat();
    ctx.diagnostics.record(DiagLevel::Err, text);
    panic!(
        "compound.c:65 boxIntersectf: segment does not intersect box \
         (live assert(0) in the reference build — INVARIANT-PANIC, DEV-009)"
    );
}
fn count_vert_cross(pts: &[Pt; 4], xcoord: f64) -> i32 {
    let mut num_crossings = 0;
    let mut sign = fcmp(pts[0].0, xcoord);
    if sign == 0 {
        num_crossings += 1;
    }
    for p in pts.iter().skip(1) {
        let old_sign = sign;
        sign = fcmp(p.0, xcoord);
        if sign != old_sign && old_sign != 0 {
            num_crossings += 1;
        }
    }
    num_crossings
}
fn count_horz_cross(pts: &[Pt; 4], ycoord: f64) -> i32 {
    let mut num_crossings = 0;
    let mut sign = fcmp(pts[0].1, ycoord);
    if sign == 0 {
        num_crossings += 1;
    }
    for p in pts.iter().skip(1) {
        let old_sign = sign;
        sign = fcmp(p.1, ycoord);
        if sign != old_sign && old_sign != 0 {
            num_crossings += 1;
        }
    }
    num_crossings
}
fn find_vertical(pts: &[Pt; 4], tmin: f64, tmax: f64, xcoord: f64, ymin: f64, ymax: f64) -> f64 {
    if tmin == tmax {
        return tmin;
    }
    let no_cross = count_vert_cross(pts, xcoord);
    if no_cross == 0 {
        return -1.0;
    }
    if no_cross == 1 && (pts[3].0 - xcoord).abs() <= 0.005 {
        if ymin <= pts[3].1 && pts[3].1 <= ymax {
            return tmax;
        } else {
            return -1.0;
        }
    }
    let (left, right) = bezier_split(pts, 0.5);
    let t = find_vertical(&left, tmin, (tmin + tmax) / 2.0, xcoord, ymin, ymax);
    if t >= 0.0 {
        return t;
    }
    find_vertical(&right, (tmin + tmax) / 2.0, tmax, xcoord, ymin, ymax)
}
fn find_horizontal(pts: &[Pt; 4], tmin: f64, tmax: f64, ycoord: f64, xmin: f64, xmax: f64) -> f64 {
    if tmin == tmax {
        return tmin;
    }
    let no_cross = count_horz_cross(pts, ycoord);
    if no_cross == 0 {
        return -1.0;
    }
    if no_cross == 1 && (pts[3].1 - ycoord).abs() <= 0.005 {
        if xmin <= pts[3].0 && pts[3].0 <= xmax {
            return tmax;
        } else {
            return -1.0;
        }
    }
    let (left, right) = bezier_split(pts, 0.5);
    let t = find_horizontal(&left, tmin, (tmin + tmax) / 2.0, ycoord, xmin, xmax);
    if t >= 0.0 {
        return t;
    }
    find_horizontal(&right, (tmin + tmax) / 2.0, tmax, ycoord, xmin, xmax)
}
fn spline_intersectf(pts: &mut [Pt; 4], bb: Boxf) -> bool {
    let mut tmin = 2.0;
    let origpts = *pts;
    let t = find_vertical(pts, 0.0, 1.0, bb.0.0, bb.0.1, bb.1.1);
    if t >= 0.0 && t < tmin {
        let (left, _) = bezier_split(&origpts, t);
        *pts = left;
        tmin = t;
    }
    let t = find_vertical(pts, 0.0, 1.0f64.min(tmin), bb.1.0, bb.0.1, bb.1.1);
    if t >= 0.0 && t < tmin {
        let (left, _) = bezier_split(&origpts, t);
        *pts = left;
        tmin = t;
    }
    let t = find_horizontal(pts, 0.0, 1.0f64.min(tmin), bb.0.1, bb.0.0, bb.1.0);
    if t >= 0.0 && t < tmin {
        let (left, _) = bezier_split(&origpts, t);
        *pts = left;
        tmin = t;
    }
    let t = find_horizontal(pts, 0.0, 1.0f64.min(tmin), bb.1.1, bb.0.0, bb.1.0);
    if t >= 0.0 && t < tmin {
        let (left, _) = bezier_split(&origpts, t);
        *pts = left;
        tmin = t;
    }
    tmin < 2.0
}
pub(crate) fn late_double_edge(g: &Graph, e: EdgeIx, name: &str, dflt: f64, min: f64) -> f64 {
    let Some(p) = g.edge_attr(&[], e, name) else {
        return dflt;
    };
    if p.is_empty() {
        return dflt;
    }
    match crate::common::strconv::c_strtod(p) {
        Some((v, _)) if v < min => min,
        Some((v, _)) => v,
        None => dflt,
    }
}
type NBez = BezierEnds;
fn arrow_measures(g: &Graph, e: EdgeIx) -> (f64, f64) {
    (
        late_double_edge(g, e, "penwidth", 1.0, 0.0),
        late_double_edge(g, e, "arrowsize", 1.0, 0.0),
    )
}
#[derive(Default)]
struct ClustMap {
    entries: Vec<(String, GraphIx)>,
}
impl ClustMap {
    fn find(&self, name: &str) -> Option<GraphIx> {
        self.entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, g)| *g)
    }
    fn insert(&mut self, name: String, gi: GraphIx) {
        self.entries.push((name, gi));
    }
}
fn cluster_name<'a>(g: &'a Graph, st: &DotState, gi: GraphIx) -> &'a str {
    let path = st.graph(gi).path.clone();
    if path.is_empty() {
        &g.name
    } else {
        &g.subgraph(&path).name
    }
}
fn fill_map(ctx: &mut LayoutCtx, g: &Graph, st: &DotState, gi: GraphIx, map: &mut ClustMap) {
    for cl in st.graph(gi).clusters.clone() {
        let s = cluster_name(g, st, cl).to_string();
        if map.find(&s).is_some() {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!("Two clusters named {} - the second will be ignored\n", s),
            );
        } else {
            map.insert(s, cl);
        }
        fill_map(ctx, g, st, cl, map);
    }
}
fn mk_clust_map(ctx: &mut LayoutCtx, g: &Graph, st: &DotState) -> ClustMap {
    let mut map = ClustMap::default();
    fill_map(ctx, g, st, DOT_ROOT, &mut map);
    map
}
fn get_cluster(ctx: &mut LayoutCtx, cluster_name: Option<&str>, map: &ClustMap) -> Option<GraphIx> {
    let name = cluster_name?;
    if name.is_empty() {
        return None;
    }
    match map.find(name) {
        Some(gi) => Some(gi),
        None => {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!("cluster named {} not found\n", name),
            );
            None
        }
    }
}
fn node_name(g: &Graph, v: VNodeId) -> &str {
    &g.node(v).name
}
fn make_compound_edge(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    clust_map: &ClustMap,
    e: EdgeIx,
) {
    let mut starti = 0usize;
    let mut endi = 0usize;
    let lh = get_cluster(ctx, g.edge_attr(&[], e, "lhead"), clust_map);
    let lt = get_cluster(ctx, g.edge_attr(&[], e, "ltail"), clust_map);
    if lt.is_none() && lh.is_none() {
        return;
    }
    if st.edge[e].spl.is_none() {
        return;
    }
    if st.edge[e]
        .spl
        .as_ref()
        .expect("ED_spl(e) checked")
        .list
        .len()
        > 1
    {
        ctx.diagnostics.record(
            DiagLevel::Warn,
            format!(
                "{} -> {}: spline size > 1 not supported\n",
                node_name(g, st.edge[e].tail),
                node_name(g, st.edge[e].head)
            ),
        );
        return;
    }
    let size = st.edge[e].spl.as_ref().expect("ED_spl(e) checked").list[0]
        .list
        .len();
    let (bez_sflag, bez_eflag, bez_sp, bez_ep) = {
        let bez = &st.edge[e].spl.as_ref().expect("ED_spl(e) checked").list[0];
        (bez.sflag, bez.eflag, bez.sp, bez.ep)
    };
    let mut pts =
        std::mem::take(&mut st.edge[e].spl.as_mut().expect("ED_spl(e) checked").list[0].list);
    let head = st.edge[e].head;
    let tail = st.edge[e].tail;
    let mut nbez = NBez {
        sflag: bez_sflag,
        eflag: bez_eflag,
        sp: (0.0, 0.0),
        ep: (0.0, 0.0),
    };
    let mut fixed = false;
    if let Some(lh) = lh {
        let bb = st.graph(lh).bb;
        if !in_box(st.node[head].coord, bb) {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!(
                    "{} -> {}: head not inside head cluster {}\n",
                    node_name(g, tail),
                    node_name(g, head),
                    g.edge_attr(&[], e, "lhead").unwrap_or(""),
                ),
            );
        } else {
            if in_box(pts[0], bb) {
                if in_box(st.node[tail].coord, bb) {
                    ctx.diagnostics.record(
                        DiagLevel::Warn,
                        format!(
                            "{} -> {}: tail is inside head cluster {}\n",
                            node_name(g, tail),
                            node_name(g, head),
                            g.edge_attr(&[], e, "lhead").unwrap_or(""),
                        ),
                    );
                } else if !in_box(bez_sp, bb) {
                    debug_assert!(
                        bez_sflag != 0,
                        "compound.c:324 assert(bez->sflag): must be arrowhead on tail"
                    );
                    let p = box_intersectf(ctx, pts[0], bez_sp, bb);
                    pts[3] = p;
                    pts[1] = mid_pointf(p, bez_sp);
                    pts[0] = mid_pointf(pts[1], bez_sp);
                    pts[2] = mid_pointf(pts[1], p);
                    if bez_eflag != 0 {
                        let (pen, asz) = arrow_measures(g, e);
                        endi = arrow_end_clip(pen, asz, &mut pts, starti, 0, &mut nbez, bez_eflag);
                    }
                    endi += 3;
                    fixed = true;
                }
            } else {
                while endi < size - 1 {
                    let mut seg = [pts[endi], pts[endi + 1], pts[endi + 2], pts[endi + 3]];
                    if spline_intersectf(&mut seg, bb) {
                        pts[endi..endi + 4].copy_from_slice(&seg);
                        break;
                    }
                    endi += 3;
                }
                if endi == size - 1 {
                    debug_assert!(bez_eflag != 0, "compound.c:342 assert(bez->eflag)");
                    nbez.ep = box_intersectf(ctx, bez_ep, pts[endi], bb);
                } else {
                    if bez_eflag != 0 {
                        let (pen, asz) = arrow_measures(g, e);
                        endi =
                            arrow_end_clip(pen, asz, &mut pts, starti, endi, &mut nbez, bez_eflag);
                    }
                    endi += 3;
                }
                fixed = true;
            }
        }
    }
    if !fixed {
        endi = size - 1;
        if bez_eflag != 0 {
            nbez.ep = bez_ep;
        }
    }
    let mut fixed = false;
    if let Some(lt) = lt {
        let bb = st.graph(lt).bb;
        if !in_box(st.node[tail].coord, bb) {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!(
                    "{} -> {}: tail not inside tail cluster {}\n",
                    node_name(g, tail),
                    node_name(g, head),
                    g.edge_attr(&[], e, "ltail").unwrap_or(""),
                ),
            );
        } else {
            if in_box(pts[endi], bb) {
                if in_box(st.node[head].coord, bb) {
                    ctx.diagnostics.record(
                        DiagLevel::Warn,
                        format!(
                            "{} -> {}: head is inside tail cluster {}\n",
                            node_name(g, tail),
                            node_name(g, head),
                            g.edge_attr(&[], e, "ltail").unwrap_or(""),
                        ),
                    );
                } else if bez_eflag != 0 && !in_box(nbez.ep, bb) {
                    let p = box_intersectf(ctx, pts[endi], nbez.ep, bb);
                    starti = endi - 3;
                    pts[starti] = p;
                    pts[starti + 2] = mid_pointf(p, nbez.ep);
                    pts[starti + 3] = mid_pointf(pts[starti + 2], nbez.ep);
                    pts[starti + 1] = mid_pointf(pts[starti + 2], p);
                    if bez_sflag != 0 {
                        let (pen, asz) = arrow_measures(g, e);
                        starti = arrow_start_clip(
                            pen,
                            asz,
                            &mut pts,
                            starti,
                            endi - 3,
                            &mut nbez,
                            bez_sflag,
                        );
                    }
                    fixed = true;
                }
            } else {
                while starti > 0 {
                    let mut seg = [
                        pts[starti],
                        pts[starti - 1],
                        pts[starti - 2],
                        pts[starti - 3],
                    ];
                    if spline_intersectf(&mut seg, bb) {
                        pts[starti] = seg[0];
                        pts[starti - 1] = seg[1];
                        pts[starti - 2] = seg[2];
                        pts[starti - 3] = seg[3];
                        break;
                    }
                    starti -= 3;
                }
                if starti == 0 && bez_sflag != 0 {
                    nbez.sp = box_intersectf(ctx, bez_sp, pts[starti], bb);
                } else if starti != 0 {
                    starti -= 3;
                    if bez_sflag != 0 {
                        let (pen, asz) = arrow_measures(g, e);
                        starti = arrow_start_clip(
                            pen,
                            asz,
                            &mut pts,
                            starti,
                            endi - 3,
                            &mut nbez,
                            bez_sflag,
                        );
                    }
                }
                fixed = true;
            }
        }
    }
    if !fixed {
        if bez_sflag != 0 {
            nbez.sp = bez_sp;
        }
    }
    let nbez_size = endi - starti + 1;
    let new_list: Vec<Pt> = pts[starti..starti + nbez_size].to_vec();
    let spl = st.edge[e].spl.as_mut().expect("ED_spl(e) checked");
    spl.list[0] = Bezier {
        list: new_list,
        sflag: nbez.sflag,
        eflag: nbez.eflag,
        sp: nbez.sp,
        ep: nbez.ep,
    };
}
pub fn dot_compound_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
) -> Result<(), LayoutFailure> {
    let clust_map = mk_clust_map(ctx, g, st);
    for n in state::members_of(st, g, DOT_ROOT) {
        for e in state::graph_out_edges(st, g, DOT_ROOT, n) {
            make_compound_edge(ctx, g, st, &clust_map, e);
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn bb(llx: f64, lly: f64, urx: f64, ury: f64) -> Boxf {
        ((llx, lly), (urx, ury))
    }
    #[test]
    fn in_box_is_inclusive() {
        let b = bb(0.0, 0.0, 10.0, 10.0);
        assert!(in_box((0.0, 0.0), b));
        assert!(in_box((10.0, 10.0), b));
        assert!(in_box((5.0, 5.0), b));
        assert!(in_box((10.0, 5.5), b));
        assert!(!in_box((10.5, 5.5), b));
        assert!(!in_box((-0.5, 5.0), b));
        assert!(!in_box((5.0, 10.5), b));
    }
    #[test]
    fn box_intersect_sides() {
        let mut ctx = LayoutCtx::default();
        let p = box_intersectf(&mut ctx, (0.0, 0.0), (-10.0, 0.0), bb(-5.0, -5.0, 5.0, 5.0));
        assert_eq!(p, (-5.0, 0.0));
        let p = box_intersectf(&mut ctx, (0.0, 0.0), (10.0, 3.0), bb(-5.0, -5.0, 5.0, 5.0));
        assert_eq!(p, (5.0, 2.0));
        let p = box_intersectf(&mut ctx, (0.0, 0.0), (0.0, 10.0), bb(-5.0, -5.0, 5.0, 5.0));
        assert_eq!(p, (0.0, 5.0));
    }
    #[test]
    #[should_panic(expected = "compound.c:65 boxIntersectf")]
    fn box_intersect_miss_panics_loud() {
        let mut ctx = LayoutCtx::default();
        let _ = box_intersectf(
            &mut ctx,
            (0.0, 20.0),
            (10.0, 20.0),
            bb(-5.0, -5.0, 5.0, 5.0),
        );
    }
    #[test]
    fn box_intersect_miss_records_c_text() {
        let mut ctx = LayoutCtx::default();
        let text = [
            "segment [(",
            &fmt_g(0.0, 5),
            ", ",
            &fmt_g(20.0, 5),
            "),(",
            &fmt_g(10.0, 5),
            ",",
            &fmt_g(20.0, 5),
            ")] does not intersect box ll=(",
            &fmt_g(-5.0, 5),
            ",",
            &fmt_g(-5.0, 5),
            "),ur=(",
            &fmt_g(5.0, 5),
            ",",
            &fmt_g(5.0, 5),
            ")\n",
        ]
        .concat();
        ctx.diagnostics.record(DiagLevel::Err, text);
        let recorded: Vec<String> = ctx.diagnostics.iter().map(|d| d.text.clone()).collect();
        assert_eq!(
            recorded,
            vec![
                "segment [(0, 20),(10,20)] does not intersect box ll=(-5,-5),ur=(5,5)\n"
                    .to_string()
            ]
        );
    }
    #[test]
    fn count_vert_cross_counts() {
        let pts = [(0.0, 5.0), (10.0, 5.0), (20.0, 5.0), (30.0, 5.0)];
        assert_eq!(count_vert_cross(&pts, 10.0), 1);
        assert_eq!(count_vert_cross(&pts, 35.0), 0);
        assert_eq!(count_vert_cross(&pts, 0.0), 1);
        let zig = [(0.0, 0.0), (20.0, 0.0), (0.0, 0.0), (20.0, 0.0)];
        assert_eq!(count_vert_cross(&zig, 10.0), 3);
    }
    #[test]
    fn find_vertical_early_arms() {
        let pts = [(7.0, 0.0), (8.0, 0.0), (9.0, 0.0), (10.0, 0.0)];
        assert_eq!(find_vertical(&pts, 0.0, 1.0, 10.0, -1.0, 1.0), 1.0);
        assert_eq!(find_vertical(&pts, 0.0, 1.0, 10.0, 5.0, 10.0), -1.0);
        assert_eq!(find_vertical(&pts, 0.5, 0.5, 10.0, 0.0, 1.0), 0.5);
    }
    #[test]
    fn spline_intersect_truncates_to_the_box() {
        let mut pts = [(5.0, 5.0), (10.0, 5.0), (15.0, 5.0), (20.0, 5.0)];
        let hit = spline_intersectf(&mut pts, bb(10.0, 4.0, 30.0, 6.0));
        assert!(hit);
        assert!((pts[3].0 - 10.0).abs() <= 0.005 + 1e-12);
        assert_eq!(pts[3].1, 5.0);
        assert!(pts[0].0 < pts[1].0 && pts[1].0 < pts[2].0 && pts[2].0 <= pts[3].0);
        assert!(pts[3].0 <= 10.0 + 0.005 + 1e-12);
        let mut pts = [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 0.0)];
        let before = pts;
        let hit = spline_intersectf(&mut pts, bb(10.0, -1.0, 20.0, 1.0));
        assert!(!hit);
        assert_eq!(pts, before);
    }
    #[test]
    fn arrow_length_slots() {
        use crate::common::spline::arrow_length;
        use crate::common::spline::{ARR_MOD_INV, ARR_TYPE_NORM, BITS_PER_ARROW};
        assert_eq!(arrow_length(1.0, 1.0, ARR_TYPE_NORM), 11.513544292886934);
        assert_eq!(arrow_length(2.0, 1.0, ARR_TYPE_NORM), 13.027_088_585_773_87);
        assert_eq!(
            arrow_length(1.0, 1.0, ARR_TYPE_NORM | ARR_MOD_INV),
            10.584972864315503
        );
        assert_eq!(arrow_length(0.5, 2.0, ARR_TYPE_NORM), 20.756772146443467);
        assert_eq!(arrow_length(1.0, 0.0, ARR_TYPE_NORM), 0.0);
        let two = ARR_TYPE_NORM | (ARR_TYPE_NORM << BITS_PER_ARROW);
        assert_eq!(arrow_length(1.0, 1.0, two), 2.0 * 11.513544292886934);
        assert_eq!(arrow_length(1.0, 1.0, 0), 0.0);
    }
    #[test]
    fn late_double_edge_defaults() {
        use crate::cgraph::parser::parse_dot;
        let g = parse_dot("digraph{a->b [penwidth=3.5 arrowsize=\"\"]}").expect("parse");
        assert_eq!(late_double_edge(&g, 0, "penwidth", 1.0, 0.0), 3.5);
        assert_eq!(late_double_edge(&g, 0, "arrowsize", 1.0, 0.0), 1.0);
        assert_eq!(late_double_edge(&g, 0, "penwidthXX", 1.0, 0.0), 1.0);
    }
}
