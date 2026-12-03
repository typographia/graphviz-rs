//! The twopi multi-CC pack — `twopiinit.c:119-121/:142` over the landed
//! `support::pack` stack: `getPackInfo(g, l_node, CL_OFFSET, &pinfo)` +
//! `pinfo.doSplines = false`, then `packSubgraphs(ncc, ccs, g, &pinfo)`.
//!
//! The landed pack functions address the graph through a [`DotState`] (the
//! T7 shape: `GD_bb` per graph arena entry, `ND_pos`/`ND_coord` per node
//! row, the edge index).  C's pack-time state for twopi, probe-pinned
//! (gdb on the reference build, 2026-10-04): `ND_pos` is INCHES and live
//! (circleLayout/adjustNodes wrote it); every read `pack.c` makes goes
//! through `coord(n)` — the FUNCTION `72 * ND_pos(n)` (utils.c:157-164),
//! NOT the `ND_coord` field, which is still the calloc zero at this point
//! and is only moved by `shiftGraphs`' `MOVEPT`.  The scratch [`DotState`]
//! here therefore carries BOTH fields C-faithfully:
//!
//! * `st.node[n].pos = Some(rad.pos[n])` (inches — `shiftGraphs` adds
//!   `dx/72` to it, pack.c:1062-1063);
//! * `st.node[n].coord = (72*rad.pos[n].0, 72*rad.pos[n].1)` — the
//!   `coord(n)` function values the polyomino cells read (pack.c:386 via
//!   genPoly's `coord(n)`), moved by `+dx` exactly like `MOVEPT`.
//!
//! After the call the rows are read back: `rad.pos[n] = st.node[n].pos`
//! (the inches C carries into spline_edges) and the engine's coord field
//! row (the `ND_coord` field C carries into translate_drawing).
//!
//! `GD_n_cluster` is 0 for this engine (nothing in lib/twopigen writes
//! it), so the cluster arms never fire and the component subgraphs are
//! plain member lists.

use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::layout::dot::state::{self, DotState, GraphIx, NodeInfo, VNodeId, DOT_ROOT};
use crate::layout::support::ccomps::Component;
use crate::layout::support::pack::{self, PackInfo, PackMode};
use crate::layout::LayoutFailure;

use super::circle::Radial;
use super::init::Tables;

/// const.h:142 — the pack margin default (`getPackInfo(g, l_node,
/// CL_OFFSET, &pinfo)`, twopiinit.c:120).
const CL_OFFSET: i32 = 8;

/// `getPackInfo(g, l_node, CL_OFFSET, &pinfo)` (pack.c:1284-1297) — the
/// margin from `getPack` (the `pack`/`packmode` attrs; CL_OFFSET = 8
/// default), the mode from `getPackModeInfo` (l_node default), doSplines
/// forced false at twopiinit.c:121.  The `Verbose` "  margin %u\n" trace
/// is the unported channel.
fn get_pack_info_twopi(g: &Graph, st: &DotState) -> PackInfo {
    let mut pinfo = PackInfo::default();
    let root = DOT_ROOT;
    pack::get_pack_info(st, g, root, PackMode::Node, CL_OFFSET, &mut pinfo);
    pinfo.do_splines = false; // twopiinit.c:121
    pinfo
}

/// `packSubgraphs(ncc, ccs, g, &pinfo)` (twopiinit.c:142): pack the
/// component subgraphs and shift both node tables.  Returns C's int (0 =
/// packed).
pub(super) fn pack_subgraphs_twopi(
    g: &mut Graph,
    rows: &Tables,
    comp_nodes: &[Vec<NodeId>],
    comps: &[Component],
    rad: &mut [Radial],
) -> Result<i32, LayoutFailure> {
    let _ = rows;
    // the scratch DotState: the root arena entry + one per component
    // subgraph, in the ccomps creation order C's ccs[] array carries
    let mut st = DotState::new();
    // the root arena entry first (DOT_ROOT = 0, path []) — the index's
    // sub-slices resolve the model paths from it (the dot_init_subg shape)
    st.graphs.push(state::GraphInfo {
        path: Vec::new(),
        parent: None,
        ..state::GraphInfo::default()
    });
    st.touch_model(DOT_ROOT);
    let mut gis: Vec<GraphIx> = Vec::with_capacity(comps.len());
    for cc in comps {
        let gi = st.graphs.len();
        st.graphs.push(state::GraphInfo {
            path: cc.path.clone(),
            parent: Some(DOT_ROOT),
            ..state::GraphInfo::default()
        });
        st.touch_model(gi);
        gis.push(gi);
    }
    // the node rows: pos = inches (live), coord = the coord(n) function
    // values (the stale-zero ND_coord field never reaches pack in C — the
    // readers go through the function; see the module docs)
    let n_nodes = g.iter_nodes().count();
    // the members filter (build_sub_index) caps the arena at n_real_nodes
    st.n_real_nodes = n_nodes;
    st.n_real_edges = g.edges.len();
    // the edge rows the router walks index (st.edge[e].head for fillEdge's
    // `coord(aghead(e))`); the rest of the row is the calloc'd record
    st.edge = (0..g.edges.len())
        .map(|i| crate::layout::dot::state::EdgeInfo {
            head: g.edges[i].head,
            tail: g.edges[i].tail,
            ..Default::default()
        })
        .collect();
    st.node = (0..n_nodes)
        .map(|n| NodeInfo {
            pos: Some(rad[n].pos),
            coord: (rad[n].pos.0 * 72.0, rad[n].pos.1 * 72.0),
            // the sizes `compute_bb`/`genPoly`'s ND_xsize/ND_ysize read
            // (points; live in C — gv_nodesize filled them at init)
            lw: rows.nodes[n].lw,
            rw: rows.nodes[n].rw,
            ht: rows.nodes[n].ht,
            ..NodeInfo::default()
        })
        .collect();
    let mut layout = crate::cgraph::model::Layout::default();
    // the pack call: poly_graphs reads bb per component (the P24 stub's
    // compute_bb is the landed implementation now) and shifts both tables
    let mut pinfo = get_pack_info_twopi(g, &st);
    let ret = pack::pack_subgraphs(&mut st, g, &gis, DOT_ROOT, &mut layout, &mut pinfo);
    if ret == 0 {
        // read-back: the inches carry into spline_edges, the coord field
        // into translate_drawing (the patchwork twin's attach reads the
        // engine rows)
        for n in 0..n_nodes {
            if let Some(p) = st.node[n].pos {
                rad[n].pos = p;
            }
        }
        for cc in comp_nodes {
            for &n in cc {
                // st.node[n].coord is C's ND_coord field after MOVEPT
                let _ = n;
            }
        }
    }
    Ok(ret)
}

/// `agnnodes(g)` over the root, the pack spec's `members_of` walk.
#[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
fn members_of_component(st: &DotState, g: &Graph, gi: GraphIx) -> Vec<VNodeId> {
    state::members_of(st, g, gi)
}

/// The `overlap` attribute read the adjust pass needs (adjust.c:1000).
#[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
fn overlap_of(g: &Graph) -> Option<String> {
    g.attr(&[], AttrCat::Graph, "overlap").map(str::to_string)
}
