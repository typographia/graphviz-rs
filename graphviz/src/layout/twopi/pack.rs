//! The twopi multi-CC pack — `twopiinit.c:119-121/:142` over the landed
use super::circle::Radial;
use super::init::Tables;
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::layout::LayoutFailure;
use crate::layout::dot::state::{self, DOT_ROOT, DotState, GraphIx, NodeInfo, VNodeId};
use crate::layout::support::ccomps::Component;
use crate::layout::support::pack::{self, PackInfo, PackMode};
const CL_OFFSET: i32 = 8;
fn get_pack_info_twopi(g: &Graph, st: &DotState) -> PackInfo {
    let mut pinfo = PackInfo::default();
    let root = DOT_ROOT;
    pack::get_pack_info(st, g, root, PackMode::Node, CL_OFFSET, &mut pinfo);
    pinfo.do_splines = false;
    pinfo
}
pub(super) fn pack_subgraphs_twopi(
    g: &mut Graph,
    rows: &Tables,
    comp_nodes: &[Vec<NodeId>],
    comps: &[Component],
    rad: &mut [Radial],
) -> Result<i32, LayoutFailure> {
    let _ = rows;
    let mut st = DotState::new();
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
    let n_nodes = g.iter_nodes().count();
    st.n_real_nodes = n_nodes;
    st.n_real_edges = g.edges.len();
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
            lw: rows.nodes[n].lw,
            rw: rows.nodes[n].rw,
            ht: rows.nodes[n].ht,
            ..NodeInfo::default()
        })
        .collect();
    let mut layout = crate::cgraph::model::Layout::default();
    let mut pinfo = get_pack_info_twopi(g, &st);
    let ret = pack::pack_subgraphs(&mut st, g, &gis, DOT_ROOT, &mut layout, &mut pinfo);
    if ret == 0 {
        for n in 0..n_nodes {
            if let Some(p) = st.node[n].pos {
                rad[n].pos = p;
            }
        }
        for cc in comp_nodes {
            for &n in cc {
                let _ = n;
            }
        }
    }
    Ok(ret)
}
#[allow(
    dead_code,
    reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
)]
fn members_of_component(st: &DotState, g: &Graph, gi: GraphIx) -> Vec<VNodeId> {
    state::members_of(st, g, gi)
}
#[allow(
    dead_code,
    reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
)]
fn overlap_of(g: &Graph) -> Option<String> {
    g.attr(&[], AttrCat::Graph, "overlap").map(str::to_string)
}
