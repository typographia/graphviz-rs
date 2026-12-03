//! The circo multi-CC pack — `circularinit.c:206-221` over the landed
//! `support::pack` node-mode stack: `getPackInfo(g, l_node, CL_OFFSET,
//! &pinfo)` on the ORIGINAL graph (:208 — the attrs are the originals'),
//! then `packSubgraphs(ncc, ccs, dg, &pinfo)` (:219) — the packing runs
//! INSIDE the derived graph (the C fix comment at :215-218 records why:
//! splines were never calculated for dg), and `copyPosns` mirrors the
//! packed positions afterwards (:220-221).
//!
//! Units, probe-pinned for the family (twopi/pack.rs): `ND_pos` is INCHES
//! and live at pack time; every pack read goes through `coord(n)` — the
//! FUNCTION `72 * ND_pos(n)` (utils.c:157-164).  `shiftGraphs` adds
//! `PS2INCH(dx)` to `ND_pos` (pack.c:1062-1063) and `doSplines = false`
//! skips the edge shifts (pack.c:1070-1074) — so the port shifts the
//! derived positions by `place / 72` and nothing else.  `fillEdge`'s
//! `!doS || !ED_spl(e)` arm (pack.c:~430) walks the straight tail→head
//! line — the derived out-edges supply the head coords.
//!
//! The engine-own Verbose trace `  margin %u\n` (pack.c:1289-1291) is the
//! unported channel.

use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::support::pack::{self, NodePackGraph, PackInfo, PackMode};
use crate::layout::LayoutFailure;

use super::{CompView, Derived};

/// const.h:142 — the pack margin default (`getPackInfo(g, l_node,
/// CL_OFFSET, &pinfo)`, circularinit.c:208).
const CL_OFFSET: i32 = 8;

/// `getPackInfo(g, l_node, CL_OFFSET, &pinfo)` (pack.c:1284-1297) over the
/// ORIGINAL graph's attrs — the margin from `getPack` (dflt CL_OFFSET),
/// `doSplines = FALSE` (pack.c:1292), the mode from `getPackModeInfo`
/// (l_node default).
fn get_pack_info_circo(g: &Graph, pinfo: &mut PackInfo) -> PackMode {
    let margin = match g.attr(&[], AttrCat::Graph, "pack") {
        Some(p) => pack::get_pack_from_attr(Some(p), CL_OFFSET, CL_OFFSET),
        None => CL_OFFSET,
    };
    pinfo.margin = margin as u32;
    // pack.c:1289-1291 — the Verbose trace: unported channel
    pinfo.do_splines = false;
    pinfo.fixed = None;
    pack::parse_pack_mode_info(
        g.attr(&[], AttrCat::Graph, "packmode"),
        PackMode::Node,
        pinfo,
    )
}

/// `packSubgraphs(ncc, ccs, dg, &pinfo)` (circularinit.c:219 → pack.c
/// :1107-1127): the polyomino node-mode pack of the derived components,
/// then the placement shift.  C ignores the return (circularinit.c:219 has
/// no check) — a failed placement shifts nothing.
pub(crate) fn pack_subgraphs_circo(
    g: &Graph,
    dg: &mut Derived,
    views: &[CompView],
) -> Result<(), LayoutFailure> {
    // :208 — getPackInfo on the ORIGINAL
    let mut pinfo = PackInfo::default();
    let _mode = get_pack_info_circo(g, &mut pinfo);

    // per component: the node boxes at coord(n) = 72 * ND_pos (POINTS) with
    // the copied sizes, and the out-edge (spline, head coord) pairs the
    // fillEdge line arm walks (agfstout(sg, n), dict order)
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
            bb.0 .0 = bb.0 .0.min(coord.0 - s2.0);
            bb.0 .1 = bb.0 .1.min(coord.1 - s2.1);
            bb.1 .0 = bb.1 .0.max(coord.0 + s2.0);
            bb.1 .1 = bb.1 .1.max(coord.1 + s2.1);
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
    // :219 — packSubgraphs; the None arm is C's ignored FAILURE return
    if let Some(places) = pack::poly_graphs_nodes(&mut packs, &mut pinfo) {
        // shiftGraphs (pack.c:1049-1075): ND_pos += PS2INCH(dx) — the
        // derived positions shift by place/72; doSplines = false skips the
        // edge/label shifts (and the labels do not exist yet anyway)
        for (view, place) in views.iter().zip(places.iter()) {
            for &dn in &view.members {
                let node = &mut dg.nodes[dn as usize];
                node.pos.0 += place.0 / 72.0;
                node.pos.1 += place.1 / 72.0;
            }
        }
    }
    // (:219's tail — compute_bb(dg) — feeds nothing downstream: the spline
    // stage recomputes from the originals; no port surface.)
    Ok(())
}

/// The failure type import silencer (the pack call is infallible today).
#[allow(unused, reason = "C parity: kept from C's transcription")]
fn _lift(e: LayoutFailure) -> LayoutFailure {
    e
}
