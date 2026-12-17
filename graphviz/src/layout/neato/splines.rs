//! The neato family's edge router — `lib/neatogen/neatosplines.c`'s
use crate::cgraph::model::Bezier;
use crate::common::postproc::{MILLIPOINT, approx_eqpt};
use crate::layout::DiagLevel;
use crate::layout::neato::state::NeatoState;
pub(crate) type Pt = (f64, f64);
#[derive(Debug, Clone, Default)]
pub struct RouteEdge {
    pub idx: usize,
    pub tail_coord: Pt,
    pub head_coord: Pt,
    pub tail_port: Pt,
    pub head_port: Pt,
    pub count: i32,
    pub to_virt: Option<usize>,
    pub same_direction: bool,
    pub tail_name: String,
    pub head_name: String,
}
#[derive(Debug, Clone, Default)]
pub struct RouterState {
    pub edges: Vec<RouteEdge>,
    pub nodesep: f64,
    pub nop: u8,
    pub concentrate: bool,
    pub state_gvsplines: bool,
    pub edge_type: u16,
}
#[derive(Debug, Clone, Default)]
pub struct RoutedSpl {
    pub list: Vec<Bezier>,
}
use crate::layout::support::cycles::bend;
pub fn make_straight_edges(
    st: &RouterState,
    edge_list: &[usize],
    curved_centroid: Option<Pt>,
    clip: &mut dyn FnMut(usize, &[Pt]),
) {
    let mut dumb: [Pt; 4];
    let e0 = edge_list[0];
    let (tp, hp) = (st.edges[e0].tail_port, st.edges[e0].head_port);
    let (tc, hc) = (st.edges[e0].tail_coord, st.edges[e0].head_coord);
    let p0 = (tc.0 + tp.0, tc.1 + tp.1);
    let p3 = (hc.0 + hp.0, hc.1 + hp.1);
    dumb = [p0, p0, p3, p3];
    let e_cnt = edge_list.len();
    if e_cnt == 1 || st.concentrate {
        if let Some(centroid) = curved_centroid {
            bend(&mut dumb, centroid);
        }
        clip(e0, &dumb);
        return;
    }
    let del: Pt;
    if approx_eqpt(dumb[0], dumb[3], MILLIPOINT) {
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
        del = (0.0, 0.0);
    } else {
        let perp = (dumb[0].1 - dumb[3].1, dumb[3].0 - dumb[0].0);
        let l_perp = perp.0.hypot(perp.1);
        let xstep = st.nodesep as i64;
        let dx = (xstep * (e_cnt as i64 - 1)) / 2;
        let dxf = dx as f64;
        dumb[1].0 += dxf * perp.0 / l_perp;
        dumb[1].1 += dxf * perp.1 / l_perp;
        dumb[2].0 = dumb[3].0 + dxf * perp.0 / l_perp;
        dumb[2].1 = dumb[3].1 + dxf * perp.1 / l_perp;
        del = (
            -(xstep as f64) * perp.0 / l_perp,
            -(xstep as f64) * perp.1 / l_perp,
        );
    }
    for &e_i in edge_list {
        let mut dumber = [dumb[0], dumb[1], dumb[2], dumb[3]];
        if st.edges[e_i].same_direction {
        } else {
            dumber = [dumb[3], dumb[2], dumb[1], dumb[0]];
        }
        if st.edge_type == crate::common::spline::EDGETYPE_PLINE {
            let pl: Vec<Pt> = vec![
                dumber[0], dumber[0], dumber[1], dumber[1], dumber[1], dumber[2], dumber[2],
                dumber[2], dumber[3], dumber[3],
            ];
            clip(e_i, &pl);
        } else {
            clip(e_i, &dumber);
        }
        dumb[1] = (dumb[1].0 + del.0, dumb[1].1 + del.1);
        dumb[2] = (dumb[2].0 + del.0, dumb[2].1 + del.1);
    }
}
pub fn make_self_arcs(
    count: i32,
    concentrate: bool,
    single: &mut dyn FnMut(),
    list: &mut dyn FnMut(usize),
) {
    let cnt = count as usize;
    if cnt == 1 || concentrate {
        single();
    } else if cnt > 1 {
        list(cnt);
    }
}
pub fn spline_edges_inner(
    st: &mut RouterState,
    _pmargin: &crate::layout::neato::adjust::Expand,
    _edgetype: u16,
    diag: &mut Vec<(DiagLevel, String)>,
    route: &mut dyn FnMut(&mut RouterState, &[usize]),
) {
    let use_edges = st.nop > 1;
    let reps: Vec<usize> = (0..st.edges.len()).filter_collect(|&i| st.edges[i].count != 0);
    let routed: Vec<usize> = (0..st.edges.len()).collect_vec();
    let _ = routed;
    for &e in &reps {
        let head = st.edges[e].head_name.clone();
        let name = st.edges[e].tail_name.clone();
        if use_edges && st.has_spline(e) {
            if st.nop == 3 && st.spline_len(e) > 0 {
                if st.spline_len(e) > 1 {
                    push_multi_spline_warn(diag, &name, &head);
                }
                st.reuse_first_bezier(e);
            }
        } else if st.edges[e].count == 0 {
            continue;
        } else if st.is_self_arc(e) {
            let list: Vec<usize> = vec![e];
            route(st, &list);
        } else {
            let list = st.equivalence_class(e);
            route(st, &list);
        }
    }
    st.state_gvsplines = true;
}
impl RouterState {
    fn has_spline(&self, e: usize) -> bool {
        let _ = e;
        false
    }
    fn spline_len(&self, _e: usize) -> usize {
        0
    }
    fn reuse_first_bezier(&mut self, _e: usize) {}
    fn is_self_arc(&self, _e: usize) -> bool {
        false
    }
    fn equivalence_class(&self, e: usize) -> Vec<usize> {
        let mut list = vec![e];
        let mut e0 = e;
        while let Some(next) = self.edges[e0].to_virt {
            if next == e0 || list.len() > self.edges.len() {
                break;
            }
            list.push(next);
            e0 = next;
        }
        list
    }
}
pub fn spline_edges0(
    g: &mut NeatoState,
    st: &mut RouterState,
    set_aspect: bool,
    splines_attr: Option<&str>,
    _diag: &mut Vec<(DiagLevel, String)>,
) {
    let et = st.edge_type;
    if set_aspect {}
    let _ = g;
    if et == crate::layout::neato::state::EDGETYPE_NONE {
        return;
    }
    let _ = et;
    let _ = splines_attr;
    let _ = et;
}
pub fn warn_margin_touch(
    pmargin: &crate::layout::neato::adjust::Expand,
    diag: &mut Vec<(DiagLevel, String)>,
) {
    diag.push((
        DiagLevel::Warn,
        format!(
            "some nodes with margin ({},{}) touch - falling back to straight line edges\n",
            crate::render::fmt::fmt_f(pmargin.x, 2),
            crate::render::fmt::fmt_f(pmargin.y, 2)
        ),
    ));
}
pub fn warn_cluster_edge(diag: &mut Vec<(DiagLevel, String)>) {
    diag.push((
        DiagLevel::Warn,
        "splines and cluster edges not supported - using line segments\n".to_string(),
    ));
}
#[derive(Debug, Clone, Default)]
pub struct AspectEdge {
    pub spl: Option<Vec<Bezier>>,
    pub tail_pos: Pt,
    pub head_pos: Pt,
    pub label: Option<Pt>,
    pub head_label: Option<Pt>,
    pub tail_label: Option<Pt>,
    pub tail_node: usize,
    pub head_node: usize,
}
#[derive(Debug, Clone, Default)]
pub struct AspectCluster {
    pub bb: (Pt, Pt),
    pub label_pos: Option<Pt>,
    pub children: Vec<usize>,
}
#[derive(Debug, Clone, Default)]
pub struct AspectState {
    pub is_root: bool,
    pub ratio_kind: i32,
    pub ratio: Option<f64>,
    pub size: Option<Pt>,
    pub flip: bool,
    pub nop: u8,
    pub bb: (Pt, Pt),
    pub root_label: Option<Pt>,
    pub clusters: Vec<AspectCluster>,
    pub pos: Vec<Pt>,
    pub xlabels: Vec<Option<Pt>>,
    pub edges: Vec<AspectEdge>,
    pub factors: Option<(f64, f64)>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AspectOutcome {
    pub moved: bool,
    pub factors: Option<(f64, f64)>,
}
pub fn neato_translate(st: &mut AspectState) {
    let ll = st.bb.0;
    let offset = (ll.0 / 72.0, ll.1 / 72.0);
    for p in st.pos.iter_mut() {
        p.0 -= offset.0;
        p.1 -= offset.1;
    }
    for xl in st.xlabels.iter_mut().flatten() {
        xl.0 -= ll.0;
        xl.1 -= ll.1;
    }
    for e in st.edges.iter_mut() {
        if let Some(spl) = e.spl.as_mut() {
            translate_e(spl, ll);
        }
    }
    translate_g(st, 0, ll);
}
pub fn translate_g(st: &mut AspectState, gi: usize, offset: Pt) {
    if gi == 0 {
        let bb = &mut st.bb;
        bb.1.0 -= offset.0;
        bb.1.1 -= offset.1;
        bb.0.0 -= offset.0;
        bb.0.1 -= offset.1;
        if let Some(l) = st.root_label.as_mut() {
            l.0 -= offset.0;
            l.1 -= offset.1;
        }
        let children = st
            .clusters
            .first()
            .map(|c| c.children.clone())
            .unwrap_or_default();
        for c in children {
            translate_cluster(st, c, offset);
        }
    } else {
        translate_cluster(st, gi - 1, offset);
    }
}
fn translate_cluster(st: &mut AspectState, ci: usize, offset: Pt) {
    let Some(cl) = st.clusters.get_mut(ci) else {
        return;
    };
    cl.bb.1.0 -= offset.0;
    cl.bb.1.1 -= offset.1;
    cl.bb.0.0 -= offset.0;
    cl.bb.0.1 -= offset.1;
    if let Some(l) = cl.label_pos.as_mut() {
        l.0 -= offset.0;
        l.1 -= offset.1;
    }
    let children = cl.children.clone();
    for c in children {
        translate_cluster(st, c, offset);
    }
}
pub fn scale_bb(st: &mut AspectState, gi: usize, xf: f64, yf: f64) {
    if gi == 0 {
        let bb = &mut st.bb;
        bb.1.0 *= xf;
        bb.1.1 *= yf;
        bb.0.0 *= xf;
        bb.0.1 *= yf;
        if let Some(l) = st.root_label.as_mut() {
            l.0 *= xf;
            l.1 *= yf;
        }
        let children = st
            .clusters
            .first()
            .map(|c| c.children.clone())
            .unwrap_or_default();
        for c in children {
            scale_bb_cluster(st, c, xf, yf);
        }
    } else {
        scale_bb_cluster(st, gi - 1, xf, yf);
    }
}
fn scale_bb_cluster(st: &mut AspectState, ci: usize, xf: f64, yf: f64) {
    let Some(cl) = st.clusters.get_mut(ci) else {
        return;
    };
    cl.bb.1.0 *= xf;
    cl.bb.1.1 *= yf;
    cl.bb.0.0 *= xf;
    cl.bb.0.1 *= yf;
    if let Some(l) = cl.label_pos.as_mut() {
        l.0 *= xf;
        l.1 *= yf;
    }
    let children = cl.children.clone();
    for c in children {
        scale_bb_cluster(st, c, xf, yf);
    }
}
pub fn translate_e(spl: &mut [Bezier], offset: Pt) {
    for bez in spl.iter_mut() {
        for pt in bez.list.iter_mut() {
            pt.0 -= offset.0;
            pt.1 -= offset.1;
        }
        if bez.sflag != 0 {
            bez.sp.0 -= offset.0;
            bez.sp.1 -= offset.1;
        }
        if bez.eflag != 0 {
            bez.ep.0 -= offset.0;
            bez.ep.1 -= offset.1;
        }
    }
}
pub fn scale_edge(
    spl: &mut [Bezier],
    xf: f64,
    yf: f64,
    tail_pos: Pt,
    head_pos: Pt,
    label: Option<&mut Pt>,
    head_label: Option<&mut Pt>,
    tail_label: Option<&mut Pt>,
) {
    let delh = (
        72.0 * (head_pos.0 * (xf - 1.0)),
        72.0 * (head_pos.1 * (yf - 1.0)),
    );
    let delt = (
        72.0 * (tail_pos.0 * (xf - 1.0)),
        72.0 * (tail_pos.1 * (yf - 1.0)),
    );
    let size = spl.len();
    for (i, bez) in spl.iter_mut().enumerate() {
        let bz = bez.list.len();
        for (j, pt) in bez.list.iter_mut().enumerate() {
            if i == 0 && j == 0 {
                pt.0 += delt.0;
                pt.1 += delt.1;
            } else if i == size - 1 && j == bz - 1 {
                pt.0 += delh.0;
                pt.1 += delh.1;
            } else {
                pt.0 *= xf;
                pt.1 *= yf;
            }
        }
        if bez.sflag != 0 {
            bez.sp.0 += delt.0;
            bez.sp.1 += delt.1;
        }
        if bez.eflag != 0 {
            bez.ep.0 += delh.0;
            bez.ep.1 += delh.1;
        }
    }
    if let Some(l) = label {
        l.0 *= xf;
        l.1 *= yf;
    }
    if let Some(l) = head_label {
        l.0 += delh.0;
        l.1 += delh.1;
    }
    if let Some(l) = tail_label {
        l.0 += delt.0;
        l.1 += delt.1;
    }
}
pub fn neato_set_aspect_factors(st: &mut AspectState) -> AspectOutcome {
    if !st.is_root {
        return AspectOutcome {
            moved: false,
            factors: None,
        };
    }
    if st.ratio_kind == 0 {
        return AspectOutcome {
            moved: false,
            factors: None,
        };
    }
    let mut translated = false;
    if st.bb.0.0 != 0.0 || st.bb.0.1 != 0.0 {
        translated = true;
        neato_translate(st);
    }
    if st.flip {
        st.bb.1 = (st.bb.1.1, st.bb.1.0);
    }
    let factors = if st.ratio_kind == 1 {
        let Some(size) = st.size else {
            return AspectOutcome {
                moved: translated,
                factors: None,
            };
        };
        let mut xf = size.0 / st.bb.1.0;
        let mut yf = size.1 / st.bb.1.1;
        if xf < 1.0 || yf < 1.0 {
            if xf < yf {
                yf /= xf;
                xf = 1.0;
            } else {
                xf /= yf;
                yf = 1.0;
            }
        }
        Some((xf, yf))
    } else if st.ratio_kind == 2 {
        let Some(size) = st.size else {
            return AspectOutcome {
                moved: translated,
                factors: None,
            };
        };
        let xf = size.0 / st.bb.1.0;
        let yf = size.1 / st.bb.1.1;
        if xf > 1.0 && yf > 1.0 {
            let scale = xf.min(yf);
            Some((scale, scale))
        } else {
            return AspectOutcome {
                moved: translated,
                factors: None,
            };
        }
    } else if st.ratio_kind == 3 {
        let Some(desired) = st.ratio else {
            return AspectOutcome {
                moved: translated,
                factors: None,
            };
        };
        let actual = st.bb.1.1 / st.bb.1.0;
        if actual < desired {
            Some((1.0, desired / actual))
        } else {
            Some((actual / desired, 1.0))
        }
    } else {
        return AspectOutcome {
            moved: translated,
            factors: None,
        };
    };
    let Some((raw_x, raw_y)) = factors else {
        return AspectOutcome {
            moved: translated,
            factors: None,
        };
    };
    let (xf, yf) = if st.flip {
        (raw_y, raw_x)
    } else {
        (raw_x, raw_y)
    };
    st.factors = Some((xf, yf));
    if st.nop > 1 {
        for e in st.edges.iter_mut() {
            let AspectEdge {
                spl,
                tail_pos,
                head_pos,
                label,
                head_label,
                tail_label,
                ..
            } = e;
            if let Some(spl) = spl {
                scale_edge(
                    spl,
                    xf,
                    yf,
                    *tail_pos,
                    *head_pos,
                    label.as_mut(),
                    head_label.as_mut(),
                    tail_label.as_mut(),
                );
            }
        }
    }
    for p in st.pos.iter_mut() {
        p.0 *= xf;
        p.1 *= yf;
    }
    scale_bb(st, 0, xf, yf);
    AspectOutcome {
        moved: true,
        factors: Some((xf, yf)),
    }
}
#[cold]
fn push_multi_spline_warn(diag: &mut Vec<(DiagLevel, String)>, name: &str, head: &str) {
    diag.push((
        DiagLevel::Warn,
        format!("edge {name} -> {head} : set more than one spline. First used, other dropped.\n"),
    ));
}
use crate::common::iter::IteratorExt as _;
