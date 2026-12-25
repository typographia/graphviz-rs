//! The circo multi-CC pack — `circularinit.c:206-221` over the landed
use super::{CompView, Derived};
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::support::pack::{self, NodePackGraph, PackInfo, PackMode};
const CL_OFFSET: i32 = 8;
pub(crate) fn pack_subgraphs_circo(
    g: &Graph,
    dg: &mut Derived,
    views: &[CompView],
) -> Result<(), LayoutFailure> {
    let mut pinfo = PackInfo::default();
    let _mode = pack::get_pack_info_graph(g, &[], PackMode::Node, CL_OFFSET, &mut pinfo);
    let mut packs: Vec<NodePackGraph> = Vec::with_capacity(views.len());
    for view in views {
        let members: Vec<usize> = view.members.iter().map(|&dn| dn as usize).collect();
        packs.push(pack::node_pack_graph(
            &members,
            |dn| {
                let node = &dg.nodes[dn];
                (
                    (node.pos.0 * 72.0, node.pos.1 * 72.0),
                    node.lw + node.rw,
                    node.ht,
                )
            },
            |dn| {
                view.out_of(dn as u32)
                    .iter()
                    .map(|&(_, head)| {
                        let h = &dg.nodes[head as usize];
                        (None, (h.pos.0 * 72.0, h.pos.1 * 72.0))
                    })
                    .collect()
            },
        ));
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
