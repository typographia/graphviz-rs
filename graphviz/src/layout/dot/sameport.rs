//! `lib/dotgen/sameport.c` (189 lines) — `dot_sameports` (dotinit.c:333):
//! merge edges carrying the same `samehead`/`sametail` id onto one port of
//! the shared endpoint, placed on the node boundary along the average
//! direction of the group.
//!
//! # Port notes
//!
//! * Wired at the T6 integration: [`dot_sameports`] runs at dotinit.c:333
//!   (`dot_layout`'s tail, after removeFill).  Its port writes are consumed
//!   by dot_splines — canon-invisible until the router lands (T6b).
//! * `shape_clip` (splines.c:193) reads the node's LIVE shape record; the
//!   dot engine keeps only `ND_lw/rw/ht`, so [`node_inside_fn`]
//!   re-derives the inside test from the model attributes through the same
//!   `bind_shape`/`poly_init`/`init_record` calls `dot_init_node` made
//!   (deterministic, attribute-only — the same values C's record carries).
//!   `poly_inside`/`record_inside`/`bezier_clip` are the T1.5-relocated
//!   `common::shape` stack — never `render/plain.rs`'s M0-era twins
//!   (design §7, T6 row).  `epsf` carries no polygon, so its inside test is
//!   `epsf_inside`'s `ND_lw`/`ND_rw`/`ND_ht` box (shapes.c:3992).
//! * `MC_SCALE` (const.h:99) is 256.  `prt.order`'s
//!   `(MC_SCALE * (ND_lw(u) + p.x)) / (ND_lw(u) + ND_rw(u))` lands in C's
//!   `unsigned char` — in-range by construction (p.x ∈ [−lw, +rw] gives
//!   [0, 256]), and the exact-256 endpoint wraps to 0 the way C's
//!   int-truncate-then-byte-truncate does; the port reproduces that with a
//!   `& 0xFF` (the conversion is C-UB at 256, DEV-009's documented corner).
//! * `agfstedge`/`agnxtedge` (cgraph edge.c:89-115) walk the out-edges then
//!   the in-edges, skipping loops in the in-half — [`state::graph_out_edges`]
//!   + [`state::graph_in_edges`] with the loop filter.
//! * C's `if (!(E_samehead || E_sametail)) return;` DOES fire when neither
//!   attribute is declared — `agattr_text(..., NULL)` is a lookup and
//!   returns NULL for an undeclared name (the `if (!E_weight)` fallback at
//!   dotsplines.c:736-737 is the proof pattern), it does not declare them.
//!   The port's declared-ness gate models exactly that — with neither
//!   attribute declared no value can exist, so no group forms and nothing
//!   is written.

use crate::cgraph::model::{AttrCat, Graph};
use crate::common::shape::{self, text};
use crate::layout::dot::state::{
    self, graph_in_edges, graph_out_edges, members_of, DotState, EdgeIx, GraphIx, VNodeId,
};
use crate::layout::{LayoutCtx, LayoutFailure};

/// const.h:99 — "for mincross".
const MC_SCALE: f64 = 256.0;

/// The shape's inside test as [`shape::bezier::shape_clip`] consumes it —
/// the node-relative predicate (`insidefn` with the port box bound).
type InsideFn = Box<dyn Fn((f64, f64)) -> bool>;

/// One `same_t` group (sameport.c:27-30): the id and its edges, in
/// first-encounter order.
struct SameGroup {
    id: String,
    edges: Vec<EdgeIx>,
}

/// `dot_sameports` (sameport.c:41-78) — merge edge ports in g.
pub fn dot_sameports(
    _ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    // E_samehead/E_sametail declared?  C's lookup-with-NULL returns NULL
    // for an undeclared name, so C's gate fires when neither is declared
    // (module docs) — the declared-ness test is that gate.
    let samehead_declared = g.attr_def(&[], AttrCat::Edge, "samehead").is_some();
    let sametail_declared = g.attr_def(&[], AttrCat::Edge, "sametail").is_some();
    if !(samehead_declared || sametail_declared) {
        return Ok(());
    }
    for n in members_of(st, g, gi) {
        let mut samehead: Vec<SameGroup> = Vec::new();
        let mut sametail: Vec<SameGroup> = Vec::new();
        // for (e = agfstedge(g, n); e; e = agnxtedge(g, e, n)) — out-edges
        // then in-edges, loops only once (module docs)
        let mut edges = graph_out_edges(st, g, gi, n);
        edges.extend(
            graph_in_edges(st, g, gi, n)
                .into_iter()
                .filter(|&e| st.edge[e].tail != n),
        );
        for e in edges {
            if st.edge[e].head == st.edge[e].tail {
                continue; // Don't support same* for loops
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
                sameport(g, st, gi, n, &group.edges)?;
            }
        }
        for group in &sametail {
            if group.edges.len() > 1 {
                sameport(g, st, gi, n, &group.edges)?;
            }
        }
    }
    Ok(())
}

/// `sameedge` (sameport.c:81-91) — register `e` in the group of `id`.
fn sameedge(same: &mut Vec<SameGroup>, e: EdgeIx, id: String) {
    for group in same.iter_mut() {
        if group.id == id {
            group.edges.push(e);
            return;
        }
    }
    same.push(SameGroup {
        id,
        edges: vec![e],
    });
}

/// The shape's inside test for [`shape::bezier::shape_clip`], re-derived
/// from the model attributes (module docs).  `None` is C's
/// `ND_shape(n) == NULL || insidefn == NULL` early return — not reachable
/// for a real dot node (every node binds a shape).
fn node_inside_fn(
    g: &Graph,
    st: &DotState,
    gi: GraphIx,
    u: VNodeId,
) -> Result<Option<InsideFn>, LayoutFailure> {
    let _ = gi;
    let id = u; // arena index == NodeId for real nodes
    let shape_name =
        text::late_nnstring_node(g, id, "shape", "ellipse");
    let label = st.node[u]
        .label
        .clone()
        .expect("sameport: a real dot node carries its label");
    let penwidth = text::late_double_node(g, id, "penwidth", shape::DEFAULT_NODE_PENWIDTH, 0.0);
    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
    match shape::bind_shape(&shape_name) {
        // record/Mrecord — the field tree, re-run deterministically
        None => {
            // re-derivation of the tree dot_init_node already parsed (C reads
            // the stored ND_shape_info); the bad-label error was raised there
            let (_w, _h, root, _bad) = shape::init_record(g, id, &label, &label.text);
            Ok(Some(Box::new(move |p| {
                shape::record_inside(&root, None, penwidth, p)
            })))
        }
        // point_fns.insidefn = point_inside (shapes.c:255); the sizing is
        // point_init's (shapes.c:3103)
        Some(shape::ShapeBind::GeometryOnly("point", _t, _d)) => {
            let info = shape::point_init(g, id);
            Ok(Some(Box::new(move |p| {
                shape::point_inside(&info, penwidth, 0, p)
            })))
        }
        // star_fns.insidefn = star_inside (shapes.c:279)
        Some(shape::ShapeBind::GeometryOnly("star", t, d)) => {
            let (info, _space) = shape::poly_init_desc_quiet(g, id, &t, d, &label, width, height);
            Ok(Some(Box::new(move |p| {
                shape::star_inside(&info, penwidth, 0, p)
            })))
        }
        // cylinder_fns.insidefn = poly_inside (shapes.c:287)
        Some(shape::ShapeBind::GeometryOnly(_name, t, d)) => {
            let (info, _space) = shape::poly_init_desc_quiet(g, id, &t, d, &label, width, height);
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
            let (info, _space) = shape::poly_init_quiet(g, id, &template, &label, width, height);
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
            Ok(Some(Box::new(move |p| shape::poly_inside(&info, &dims, None, p))))
        }
        Some(shape::ShapeBind::Unknown) => {
            // C: `user_shape` binds Shapes[0] (box)
            let template = shape::bind_box_template();
            let (info, _space) = shape::poly_init_quiet(g, id, &template, &label, width, height);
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
            Ok(Some(Box::new(move |p| shape::poly_inside(&info, &dims, None, p))))
        }
        // epsf_fns.insidefn = epsf_inside (shapes.c:271): the lw/rw/ht box,
        // no polygon and no outline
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
            Ok(Some(Box::new(move |p| shape::epsf_inside_rankdir(&dims, p, 0))))
        }
    }
}

/// `sameport` (sameport.c:93-189) — make all edges in `l` share one port on
/// `u`, on the boundary along the average direction.
fn sameport(
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    u: VNodeId,
    l: &[EdgeIx],
) -> Result<(), LayoutFailure> {
    let _ = gi;
    // Compute the direction vector (x,y) of the average direction; direction
    // vectors instead of angles because av(a,b) != av(a,b+2*PI)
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

    // (x1,y1),(x2,y2) is a segment that must cross the node boundary
    let mut x1 = st.node[u].coord.0; // center of node
    let mut y1 = st.node[u].coord.1;
    // r = fmax(ND_lw(u) + ND_rw(u), ND_ht(u) + GD_ranksep(agraphof(u)))
    let r = (st.node[u].lw + st.node[u].rw)
        .max(st.node[u].ht + st.graph(gi).ranksep as f64); // far away
    let x2 = x * r + st.node[u].coord.0;
    let y2 = y * r + st.node[u].coord.1;
    {
        // now move (x1,y1) to the node boundary — Bézier control points for
        // a straight line, clipped by shape_clip (splines.c:193)
        let mut curve = [
            (x1, y1),
            ((2.0 * x1 + x2) / 3.0, (2.0 * y1 + y2) / 3.0),
            ((2.0 * x2 + x1) / 3.0, (2.0 * y2 + y1) / 3.0),
            (x2, y2),
        ];
        let inside = node_inside_fn(g, st, gi, u)?;
        shape::bezier::shape_clip(inside.as_deref(), st.node[u].coord, &mut curve);
        x1 = curve[0].0 - st.node[u].coord.0;
        y1 = curve[0].1 - st.node[u].coord.1;
    }

    // compute PORT on the boundary
    let lw = st.node[u].lw;
    let rw = st.node[u].rw;
    let mut prt = crate::common::shape::Port {
        p: (c_round(x1) as f64, c_round(y1) as f64),
        // C's compound literal zeroes the rest; the explicit writes below
        // then set these:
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
    // C's `unsigned char` conversion (module docs)
    prt.order = (order_v as i64 & 0xFF) as u8;

    // assign one of the ports to every edge (to all virtual edges of each)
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

    st.node[u].has_port = true; // kinda pointless, because mincross is already done
    Ok(())
}

/// C `round(f)` (libm) on the port coordinates.
fn c_round(f: f64) -> i64 {
    f.round() as i64
}

// ---------------------------------------------------------------------------
// unit pins — sameedge's grouping and sameport's boundary geometry on a real
// parsed graph (sameport's effects only reach C's output through the routed
// splines, so there is no direct oracle surface; these pin the transcription)
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::parser::parse_dot;
    use crate::layout::dot::dotinit;
    use crate::layout::dot::state::DOT_ROOT;

    /// sameport.c:81-91 — first-encounter group order, ids byte-compared.
    #[test]
    fn sameedge_groups_by_id_in_first_encounter_order() {
        let mut same: Vec<SameGroup> = Vec::new();
        sameedge(&mut same, 10, "x".into());
        sameedge(&mut same, 11, "y".into());
        sameedge(&mut same, 12, "x".into());
        sameedge(&mut same, 13, "x".into());
        assert_eq!(same.len(), 2);
        assert_eq!((same[0].id.as_str(), same[0].edges.clone()), ("x", vec![10, 12, 13]));
        assert_eq!((same[1].id.as_str(), same[1].edges.clone()), ("y", vec![11]));
    }

    /// sameport.c:93-189 — the port lands on the node boundary along the
    /// average direction, every virtual chain of the group's edges carries
    /// it, and `ND_has_port(u)` is set.
    #[test]
    fn sameport_places_the_shared_port_on_the_boundary() {
        let src = "digraph{a -> b [samehead=x]; c -> b [samehead=x];}";
        let mut g = parse_dot(src).expect("parse");
        let mut st = DotState::new();
        let mut ctx = LayoutCtx::default();
        dotinit::dot_init_subg(&g, &mut st, &mut ctx);
        dotinit::dot_init_node_edge(&mut g, &mut st, &mut Default::default());
        // place b at the origin, a left, c below (b is node 1; a 0, c 2)
        st.node[1].coord = (0.0, 0.0);
        st.node[0].coord = (-100.0, 0.0);
        st.node[2].coord = (0.0, -100.0);
        dot_sameports(&mut ctx, &g, &mut st, DOT_ROOT).expect("sameports");

        // the average direction is the diagonal; the boundary point of the
        // default ellipse (54 x 36 points) sits on the ray
        let prt = st.edge[0].head_port.clone();
        assert!(prt.defined);
        assert!(!prt.clip);
        assert_eq!(prt.theta, 0.0);
        assert_eq!(prt.side, 0);
        assert!(prt.bp.is_none());
        assert!(prt.name.is_none());
        // both group edges carry it on u's side; the other side is untouched
        assert_eq!(st.edge[1].head_port.p, prt.p);
        assert!(!st.edge[0].tail_port.defined);
        assert!(!st.edge[1].tail_port.defined);
        // diagonal symmetry of the average direction
        assert_eq!(prt.p.0, prt.p.1);
        // on the ellipse boundary (within bezier_clip's 0.5pt bisection)
        let (lw, ht) = (st.node[1].lw, st.node[1].ht);
        let v = (prt.p.0 / lw).powi(2) + (prt.p.1 / (ht / 2.0)).powi(2);
        assert!(
            (v - 1.0).abs() <= 0.15,
            "port not on the boundary: p=({},{}) (lw {lw}, ht {ht})", prt.p.0, prt.p.1
        );
        // the mincross traversal order, from prt.order's C formula
        let expect = ((MC_SCALE * (lw + prt.p.0)) / (lw + st.node[1].rw)) as i64 & 0xFF;
        assert_eq!(prt.order as i64, expect);
        // ND_has_port(u) = true (sameport.c:188)
        assert!(st.node[1].has_port);
    }
}
