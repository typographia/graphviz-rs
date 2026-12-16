//! The circo multi-CC pack — `circularinit.c:206-221` over the landed
use super::{CompView, Derived};
use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::LayoutFailure;
use crate::layout::support::pack::{self, NodePackGraph, PackInfo, PackMode};
const CL_OFFSET: i32 = 8;
fn get_pack_info_circo(g: &Graph, pinfo: &mut PackInfo) -> PackMode {
    let margin = match g.attr(&[], AttrCat::Graph, "pack") {
        Some(p) => pack::get_pack_from_attr(Some(p), CL_OFFSET, CL_OFFSET),
        None => CL_OFFSET,
    };
    pinfo.margin = margin as u32;
    pinfo.do_splines = false;
    pinfo.fixed = None;
    pack::parse_pack_mode_info(
        g.attr(&[], AttrCat::Graph, "packmode"),
        PackMode::Node,
        pinfo,
    )
}
pub(crate) fn pack_subgraphs_circo(
    g: &Graph,
    dg: &mut Derived,
    views: &[CompView],
) -> Result<(), LayoutFailure> {
    let mut pinfo = PackInfo::default();
    let _mode = get_pack_info_circo(g, &mut pinfo);
    let mut packs: Vec<NodePackGraph> = Vec::with_capacity(views.len());
    for view in views {
        let mut bb = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        let mut nodes: Vec<((f64, f64), f64, f64)> = Vec::with_capacity(view.members.len());
        let mut out_edges: Vec<Vec<(Option<crate::cgraph::model::Spline>, (f64, f64))>> =
            Vec::with_capacity(view.members.len());
        for &dn in &view.members {
            let node = &dg.nodes[dn as usize];
            let coord = (node.pos.0 * 72.0, node.pos.1 * 72.0);
            let s2 = ((node.lw + node.rw) / 2.0, node.ht / 2.0);
            bb.0.0 = bb.0.0.min(coord.0 - s2.0);
            bb.0.1 = bb.0.1.min(coord.1 - s2.1);
            bb.1.0 = bb.1.0.max(coord.0 + s2.0);
            bb.1.1 = bb.1.1.max(coord.1 + s2.1);
            nodes.push((coord, node.lw + node.rw, node.ht));
            let mut oe = Vec::new();
            for &(_, head) in view.out_of(dn) {
                let h = &dg.nodes[head as usize];
                oe.push((None, (h.pos.0 * 72.0, h.pos.1 * 72.0)));
            }
            out_edges.push(oe);
        }
        packs.push(NodePackGraph {
            bb,
            nodes,
            out_edges,
        });
    }
    if let Some(places) = pack::poly_graphs_nodes(&mut packs, &mut pinfo) {
        for (view, place) in views.iter().zip(places.iter()) {
            for &dn in &view.members {
                let node = &mut dg.nodes[dn as usize];
                node.pos.0 += place.0 / 72.0;
                node.pos.1 += place.1 / 72.0;
            }
        }
    }
    Ok(())
}
#[allow(unused, reason = "C parity: kept from C's transcription")]
fn _lift(e: LayoutFailure) -> LayoutFailure {
    e
}
