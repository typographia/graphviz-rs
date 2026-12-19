//! `lib/dotgen/sameport.c` (189 lines) — `dot_sameports` (dotinit.c:333):
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::shape::{self, text};
use crate::layout::dot::state::{
    self, DotState, EdgeIx, GraphIx, VNodeId, graph_in_edges, graph_out_edges, members_of,
};
use crate::layout::{LayoutCtx, LayoutFailure};
const MC_SCALE: f64 = 256.0;
type InsideFn = Box<dyn Fn((f64, f64)) -> bool>;
struct SameGroup {
    id: String,
    edges: Vec<EdgeIx>,
}
pub fn dot_sameports(
    _ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    let shape_memo = shape::memo::ShapeGeometryMemo::new();
    let samehead_declared = g.attr_def(&[], AttrCat::Edge, "samehead").is_some();
    let sametail_declared = g.attr_def(&[], AttrCat::Edge, "sametail").is_some();
    if !(samehead_declared || sametail_declared) {
        return Ok(());
    }
    for n in members_of(st, g, gi) {
        let mut samehead: Vec<SameGroup> = Vec::new();
        let mut sametail: Vec<SameGroup> = Vec::new();
        let mut edges = graph_out_edges(st, g, gi, n);
        edges.extend(
            graph_in_edges(st, g, gi, n)
                .into_iter()
                .filter(|&e| st.edge[e].tail != n),
        );
        for e in edges {
            if st.edge[e].head == st.edge[e].tail {
                continue;
            }
            if st.edge[e].head == n && samehead_declared {
                let id = g.edges[e]
                    .attrs
                    .get("samehead")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                if !id.is_empty() {
                    sameedge(&mut samehead, e, id);
                    continue;
                }
            } else if st.edge[e].tail == n && sametail_declared {
                let id = g.edges[e]
                    .attrs
                    .get("sametail")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                if !id.is_empty() {
                    sameedge(&mut sametail, e, id);
                    continue;
                }
            }
        }
        for group in &samehead {
            if group.edges.len() > 1 {
                sameport(g, st, gi, n, &group.edges, &shape_memo)?;
            }
        }
        for group in &sametail {
            if group.edges.len() > 1 {
                sameport(g, st, gi, n, &group.edges, &shape_memo)?;
            }
        }
    }
    Ok(())
}
fn sameedge(same: &mut Vec<SameGroup>, e: EdgeIx, id: String) {
    for group in same.iter_mut() {
        if group.id == id {
            group.edges.push(e);
            return;
        }
    }
    same.push(SameGroup { id, edges: vec![e] });
}
fn node_inside_fn(
    g: &Graph,
    st: &DotState,
    gi: GraphIx,
    u: VNodeId,
    shape_memo: &shape::memo::ShapeGeometryMemo,
) -> Result<Option<InsideFn>, LayoutFailure> {
    let _ = gi;
    let id = u;
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    let label = st.node[u]
        .label
        .clone()
        .expect("sameport: a real dot node carries its label");
    let penwidth = text::late_double_node(g, id, "penwidth", shape::DEFAULT_NODE_PENWIDTH, 0.0);
    let width = text::late_double_node(
        g,
        id,
        "width",
        shape::DEFAULT_NODE_WIDTH,
        shape::MIN_NODE_WIDTH,
    );
    let height = text::late_double_node(
        g,
        id,
        "height",
        shape::DEFAULT_NODE_HEIGHT,
        shape::MIN_NODE_HEIGHT,
    );
    match shape::bind_shape(&shape_name) {
        None => {
            let (_w, _h, root, _bad) =
                shape::memo::init_record_memoized(shape_memo, g, id, &label, &label.text);
            Ok(Some(Box::new(move |p| {
                shape::record_inside(&root, None, penwidth, p)
            })))
        }
        Some(shape::ShapeBind::GeometryOnly("point", _t, _d)) => {
            let info = shape::point_init(g, id);
            Ok(Some(Box::new(move |p| {
                shape::point_inside(&info, penwidth, 0, p)
            })))
        }
        Some(shape::ShapeBind::GeometryOnly("star", t, d)) => {
            let (info, _space) = shape::memo::poly_init_desc_quiet_memoized(
                shape_memo, g, id, &t, d, &label, width, height,
            );
            Ok(Some(Box::new(move |p| {
                shape::star_inside(&info, penwidth, 0, p)
            })))
        }
        Some(shape::ShapeBind::GeometryOnly(_name, t, d)) => {
            let (info, _space) = shape::memo::poly_init_desc_quiet_memoized(
                shape_memo, g, id, &t, d, &label, width, height,
            );
            let dims = shape::NodeDims {
                width: info.final_width,
                height: info.final_height,
                outline_width: info.outline.0 / shape::POINTS_PER_INCH,
                outline_height: info.outline.1 / shape::POINTS_PER_INCH,
                lw: st.node[u].lw,
                rw: st.node[u].rw,
                ht: st.node[u].ht,
                penwidth,
                flipped: false,
            };
            Ok(Some(Box::new(move |p| {
                shape::poly_inside(&info, &dims, None, p)
            })))
        }
        Some(shape::ShapeBind::Matched(_, template)) => {
            let (info, _space) = shape::memo::poly_init_quiet_memoized(
                shape_memo, g, id, &template, &label, width, height,
            );
            let dims = shape::NodeDims {
                width: info.final_width,
                height: info.final_height,
                outline_width: info.outline.0 / shape::POINTS_PER_INCH,
                outline_height: info.outline.1 / shape::POINTS_PER_INCH,
                lw: st.node[u].lw,
                rw: st.node[u].rw,
                ht: st.node[u].ht,
                penwidth,
                flipped: false,
            };
            Ok(Some(Box::new(move |p| {
                shape::poly_inside(&info, &dims, None, p)
            })))
        }
        Some(shape::ShapeBind::Unknown) => {
            let template = shape::bind_box_template();
            let (info, _space) = shape::memo::poly_init_quiet_memoized(
                shape_memo, g, id, &template, &label, width, height,
            );
            let dims = shape::NodeDims {
                width: info.final_width,
                height: info.final_height,
                outline_width: info.outline.0 / shape::POINTS_PER_INCH,
                outline_height: info.outline.1 / shape::POINTS_PER_INCH,
                lw: st.node[u].lw,
                rw: st.node[u].rw,
                ht: st.node[u].ht,
                penwidth,
                flipped: false,
            };
            Ok(Some(Box::new(move |p| {
                shape::poly_inside(&info, &dims, None, p)
            })))
        }
        Some(shape::ShapeBind::Epsf) => {
            let dims = shape::NodeDims {
                width: 0.0,
                height: 0.0,
                outline_width: 0.0,
                outline_height: 0.0,
                lw: st.node[u].lw,
                rw: st.node[u].rw,
                ht: st.node[u].ht,
                penwidth,
                flipped: false,
            };
            Ok(Some(Box::new(move |p| {
                shape::epsf_inside_rankdir(&dims, p, 0)
            })))
        }
    }
}
fn sameport(
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    u: VNodeId,
    l: &[EdgeIx],
    shape_memo: &shape::memo::ShapeGeometryMemo,
) -> Result<(), LayoutFailure> {
    let _ = gi;
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    for &e in l {
        let v = if st.edge[e].head == u {
            st.edge[e].tail
        } else {
            st.edge[e].head
        };
        let x1 = st.node[v].coord.0 - st.node[u].coord.0;
        let y1 = st.node[v].coord.1 - st.node[u].coord.1;
        let r = x1.hypot(y1);
        x += x1 / r;
        y += y1 / r;
    }
    let r = x.hypot(y);
    x /= r;
    y /= r;
    let mut x1 = st.node[u].coord.0;
    let mut y1 = st.node[u].coord.1;
    let r = (st.node[u].lw + st.node[u].rw).max(st.node[u].ht + st.graph(gi).ranksep as f64);
    let x2 = x * r + st.node[u].coord.0;
    let y2 = y * r + st.node[u].coord.1;
    {
        let mut curve = [
            (x1, y1),
            ((2.0 * x1 + x2) / 3.0, (2.0 * y1 + y2) / 3.0),
            ((2.0 * x2 + x1) / 3.0, (2.0 * y2 + y1) / 3.0),
            (x2, y2),
        ];
        let inside = node_inside_fn(g, st, gi, u, shape_memo)?;
        shape::bezier::shape_clip(inside.as_deref(), st.node[u].coord, &mut curve);
        x1 = curve[0].0 - st.node[u].coord.0;
        y1 = curve[0].1 - st.node[u].coord.1;
    }
    let lw = st.node[u].lw;
    let rw = st.node[u].rw;
    let mut prt = crate::common::shape::Port {
        p: (c_round(x1) as f64, c_round(y1) as f64),
        theta: 0.0,
        bp: None,
        side: 0,
        clip: false,
        defined: true,
        dyna: false,
        constrained: false,
        order: 0,
        name: None,
    };
    let order_v = (MC_SCALE * (lw + prt.p.0)) / (lw + rw);
    prt.order = (order_v as i64 & 0xFF) as u8;
    for &e0 in l {
        let mut e = Some(e0);
        while let Some(cur) = e {
            let mut f = Some(cur);
            while let Some(fe) = f {
                let next = if st.edge[fe].edge_type == state::VIRTUAL
                    && st.node[st.edge[fe].head].node_type == state::VIRTUAL
                    && st.node[st.edge[fe].head].out.len() == 1
                {
                    Some(st.node[st.edge[fe].head].out[0])
                } else {
                    None
                };
                if st.edge[fe].head == u {
                    st.edge[fe].head_port = prt.clone();
                }
                if st.edge[fe].tail == u {
                    st.edge[fe].tail_port = prt.clone();
                }
                f = next;
            }
            let mut f = Some(cur);
            while let Some(fe) = f {
                let next = if st.edge[fe].edge_type == state::VIRTUAL
                    && st.node[st.edge[fe].tail].node_type == state::VIRTUAL
                    && st.node[st.edge[fe].tail].inn.len() == 1
                {
                    Some(st.node[st.edge[fe].tail].inn[0])
                } else {
                    None
                };
                if st.edge[fe].head == u {
                    st.edge[fe].head_port = prt.clone();
                }
                if st.edge[fe].tail == u {
                    st.edge[fe].tail_port = prt.clone();
                }
                f = next;
            }
            e = st.edge[cur].to_virt;
        }
    }
    st.node[u].has_port = true;
    Ok(())
}
fn c_round(f: f64) -> i64 {
    f.round() as i64
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::parser::parse_dot;
    use crate::layout::dot::dotinit;
    use crate::layout::dot::state::DOT_ROOT;
    #[test]
    fn sameedge_groups_by_id_in_first_encounter_order() {
        let mut same: Vec<SameGroup> = Vec::new();
        sameedge(&mut same, 10, "x".into());
        sameedge(&mut same, 11, "y".into());
        sameedge(&mut same, 12, "x".into());
        sameedge(&mut same, 13, "x".into());
        assert_eq!(same.len(), 2);
        assert_eq!(
            (same[0].id.as_str(), same[0].edges.clone()),
            ("x", vec![10, 12, 13])
        );
        assert_eq!(
            (same[1].id.as_str(), same[1].edges.clone()),
            ("y", vec![11])
        );
    }
    #[test]
    fn sameport_places_the_shared_port_on_the_boundary() {
        let src = "digraph{a -> b [samehead=x]; c -> b [samehead=x];}";
        let mut g = parse_dot(src).expect("parse");
        let mut st = DotState::new();
        let mut ctx = LayoutCtx::default();
        dotinit::dot_init_subg(&g, &mut st, &mut ctx);
        dotinit::dot_init_node_edge(&mut g, &mut st, &mut Default::default());
        st.node[1].coord = (0.0, 0.0);
        st.node[0].coord = (-100.0, 0.0);
        st.node[2].coord = (0.0, -100.0);
        dot_sameports(&mut ctx, &g, &mut st, DOT_ROOT).expect("sameports");
        let prt = st.edge[0].head_port.clone();
        assert!(prt.defined);
        assert!(!prt.clip);
        assert_eq!(prt.theta, 0.0);
        assert_eq!(prt.side, 0);
        assert!(prt.bp.is_none());
        assert!(prt.name.is_none());
        assert_eq!(st.edge[1].head_port.p, prt.p);
        assert!(!st.edge[0].tail_port.defined);
        assert!(!st.edge[1].tail_port.defined);
        assert_eq!(prt.p.0, prt.p.1);
        let (lw, ht) = (st.node[1].lw, st.node[1].ht);
        let v = (prt.p.0 / lw).powi(2) + (prt.p.1 / (ht / 2.0)).powi(2);
        assert!(
            (v - 1.0).abs() <= 0.15,
            "port not on the boundary: p=({},{}) (lw {lw}, ht {ht})",
            prt.p.0,
            prt.p.1
        );
        let expect = ((MC_SCALE * (lw + prt.p.0)) / (lw + st.node[1].rw)) as i64 & 0xFF;
        assert_eq!(prt.order as i64, expect);
        assert!(st.node[1].has_port);
    }
}
