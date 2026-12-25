//! `lib/dotgen/conc.c` (248 lines) — `dot_concentrate`, the `concentrate`
use crate::cgraph::model::Graph;
use crate::layout::dot::rank::dot_scan_ranks;
use crate::layout::dot::state::{
    self, DOT_ROOT, DotState, EdgeIx, GraphIx, VNodeId, delete_fast_edge, delete_fast_node,
    graph_out_edges, members_of, merge_oneway, virtual_edge,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
use std::borrow::Cow;
use std::cmp::Ordering;
const UP: i32 = 0;
const DOWN: i32 = 1;
fn samedir(st: &DotState, e: EdgeIx, f: EdgeIx) -> bool {
    let resolve = |mut e0: EdgeIx| -> Option<EdgeIx> {
        loop {
            if st.edge[e0].edge_type == crate::layout::dot::state::NORMAL {
                return Some(e0);
            }
            e0 = st.edge[e0].to_orig?;
        }
    };
    let Some(e0) = resolve(e) else {
        return false;
    };
    let Some(f0) = resolve(f) else {
        return false;
    };
    if st.edge[e0].conc_opp_flag || st.edge[f0].conc_opp_flag {
        return false;
    }
    (st.node[st.edge[f0].tail].rank - st.node[st.edge[f0].head].rank)
        * (st.node[st.edge[e0].tail].rank - st.node[st.edge[e0].head].rank)
        > 0
}
fn downcandidate(st: &DotState, v: VNodeId) -> bool {
    st.node[v].node_type == state::VIRTUAL
        && st.node[v].inn.len() == 1
        && st.node[v].out.len() == 1
        && st.node[v].label.is_none()
}
fn bothdowncandidates(st: &DotState, u: VNodeId, v: VNodeId) -> bool {
    let Some(e) = st.node[u].inn.first().copied() else {
        return false;
    };
    let Some(f) = st.node[v].inn.first().copied() else {
        return false;
    };
    if downcandidate(st, v) && st.edge[e].tail == st.edge[f].tail {
        return samedir(st, e, f)
            && portcmp(&st.edge[e].tail_port, &st.edge[f].tail_port) == Ordering::Equal;
    }
    false
}
fn upcandidate(st: &DotState, v: VNodeId) -> bool {
    st.node[v].node_type == state::VIRTUAL
        && st.node[v].out.len() == 1
        && st.node[v].inn.len() == 1
        && st.node[v].label.is_none()
}
fn bothupcandidates(st: &DotState, u: VNodeId, v: VNodeId) -> bool {
    let Some(e) = st.node[u].out.first().copied() else {
        return false;
    };
    let Some(f) = st.node[v].out.first().copied() else {
        return false;
    };
    if upcandidate(st, v) && st.edge[e].head == st.edge[f].head {
        return samedir(st, e, f)
            && portcmp(&st.edge[e].head_port, &st.edge[f].head_port) == Ordering::Equal;
    }
    false
}
use super::dotsplines::portcmp;
fn mergevirtual(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    gi: GraphIx,
    r: i32,
    lpos: i32,
    rpos: i32,
    dir: i32,
) {
    let left = st.graph(gi).rank[r].v[lpos as usize];
    for i in lpos + 1..=rpos {
        let right = st.graph(gi).rank[r].v[i as usize];
        if dir == DOWN {
            while let Some(&e) = st.node[right].out.first() {
                let mut found: Option<EdgeIx> = None;
                for &f in &st.node[left].out {
                    if st.edge[f].head == st.edge[e].head {
                        found = Some(f);
                        break;
                    }
                }
                let f = match found {
                    Some(f) => f,
                    None => virtual_edge(st, left, st.edge[e].head, Some(e)),
                };
                while let Some(&e0) = st.node[right].inn.first() {
                    merge_oneway(ctx, st, e0, f);
                    delete_fast_edge(st, e0);
                }
                delete_fast_edge(st, e);
            }
        } else {
            while let Some(&e) = st.node[right].inn.first() {
                let mut found: Option<EdgeIx> = None;
                for &f in &st.node[left].inn {
                    if st.edge[f].tail == st.edge[e].tail {
                        found = Some(f);
                        break;
                    }
                }
                let f = match found {
                    Some(f) => f,
                    None => virtual_edge(st, st.edge[e].tail, left, Some(e)),
                };
                while let Some(&e0) = st.node[right].out.first() {
                    merge_oneway(ctx, st, e0, f);
                    delete_fast_edge(st, e0);
                }
                delete_fast_edge(st, e);
            }
        }
        debug_assert_eq!(
            st.node[right].inn.len() + st.node[right].out.len(),
            0,
            "conc.c:115 assert(ND_in(right).size + ND_out(right).size == 0)"
        );
        delete_fast_node(st, gi, right);
    }
    let n = st.graph(gi).rank[r].n.max(0) as usize;
    let mut live: Vec<VNodeId> = st.graph(gi).rank[r].v[..n].to_vec();
    let mut k = (lpos + 1) as usize;
    for i in (rpos as usize + 1)..live.len() {
        live[k] = live[i];
        st.node[live[k]].order = k as i32;
        k += 1;
    }
    live.truncate(k);
    let rk = &mut st.graph_mut(gi).rank[r];
    rk.n = k as i32;
    rk.v = live;
}
fn infuse(st: &mut DotState, g: GraphIx, n: VNodeId) {
    let r = st.node[n].rank;
    let replace = match st.graph(g).rankleader[r.max(0) as usize] {
        None => true,
        Some(lead) => st.node[lead].order > st.node[n].order,
    };
    if replace {
        st.graph_mut(g).rankleader[r.max(0) as usize] = Some(n);
    }
}
fn arena_node_name(g: &Graph, st: &DotState, v: VNodeId) -> String {
    if v < st.n_real_nodes {
        g.node_name(v).to_string()
    } else {
        "(null)".to_string()
    }
}
fn agcontains(g: &Graph, st: &DotState, gi: GraphIx, n: VNodeId) -> bool {
    if n >= g.n_nodes() {
        return false;
    }
    let sub = g.subgraph(&st.graph(gi).path);
    sub.nodes.contains_key(&g.node_key(n))
}
fn rebuild_vlists(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    let minrank_pre = st.graph(gi).minrank;
    let maxrank_pre = st.graph(gi).maxrank;
    for r in minrank_pre..=maxrank_pre {
        let ri = r.max(0) as usize;
        if ri < st.graph(gi).rankleader.len() {
            st.graph_mut(gi).rankleader[ri] = None;
        }
    }
    dot_scan_ranks(st, g, gi);
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for n in members_of(st, g, gi) {
        infuse(st, gi, n);
        for e in graph_out_edges(st, g, gi, n) {
            let mut rep = e;
            while let Some(next) = st.edge[rep].to_virt {
                rep = next;
            }
            let head_e = st.edge[e].head;
            while st.node[st.edge[rep].head].rank < st.node[head_e].rank {
                let rep_head = st.edge[rep].head;
                infuse(st, gi, rep_head);
                match st.node[rep_head].out.first().copied() {
                    Some(next) => rep = next,
                    None => break,
                }
            }
        }
    }
    let gname = g.subgraph(&st.graph(gi).path).name.clone();
    for r in minrank..=maxrank {
        let ri = r.max(0) as usize;
        let lead = match st.graph(gi).rankleader.get(ri).copied().flatten() {
            Some(l) => l,
            None => {
                return Err(LayoutFailure::Aborted {
                    message: Cow::Owned(format!("rebuild_vlists: lead is null for rank {r}\n")),
                    anchor: "conc.c:160",
                });
            }
        };
        let lead_order = st.node[lead].order;
        let root_slot = st.graph(DOT_ROOT).rank[r]
            .v
            .get(lead_order.max(0) as usize)
            .copied();
        if root_slot != Some(lead) {
            return Err(LayoutFailure::Aborted {
                message: Cow::Owned(format!(
                    "rebuild_vlists: rank lead {} not in order {} of rank {}\n",
                    arena_node_name(g, st, lead),
                    lead_order,
                    r
                )),
                anchor: "conc.c:164",
            });
        }
        let start = lead_order.max(0) as usize;
        let n = st.graph(gi).rank[r].n.max(0) as usize;
        let mut alias: Vec<VNodeId> = st.graph(DOT_ROOT).rank[r].v[start..].to_vec();
        if alias.len() < n {
            alias.resize(n, usize::MAX);
        }
        st.graph_mut(gi).rank[r].v = alias;
        let mut maxi: i32 = -1;
        for i in 0..n {
            let vn = st.graph(gi).rank[r].v[i];
            if vn == usize::MAX {
                break;
            }
            if st.node[vn].node_type == state::NORMAL {
                if agcontains(g, st, gi, vn) {
                    maxi = i as i32;
                } else {
                    break;
                }
            } else {
                let mut e = st.node[vn].inn[0];
                while let Some(o) = st.edge[e].to_orig {
                    e = o;
                }
                if agcontains(g, st, gi, st.edge[e].tail) && agcontains(g, st, gi, st.edge[e].head)
                {
                    maxi = i as i32;
                }
            }
        }
        if maxi == -1 {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!("degenerate concentrated rank {gname},{r}\n"),
            );
        }
        st.graph_mut(gi).rank[r].n = maxi + 1;
    }
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        rebuild_vlists(ctx, g, st, c)?;
    }
    Ok(())
}
pub fn dot_concentrate(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<i32, LayoutFailure> {
    if st.graph(gi).maxrank - st.graph(gi).minrank <= 1 {
        return Ok(0);
    }
    let mut r: i32 = 1;
    while st.graph(gi).rank[r + 1].n != 0 {
        let mut leftpos = 0;
        while leftpos < st.graph(gi).rank[r].n {
            let left = st.graph(gi).rank[r].v[leftpos as usize];
            if !downcandidate(st, left) {
                leftpos += 1;
                continue;
            }
            let mut rightpos = leftpos + 1;
            while rightpos < st.graph(gi).rank[r].n {
                let right = st.graph(gi).rank[r].v[rightpos as usize];
                if !bothdowncandidates(st, left, right) {
                    break;
                }
                rightpos += 1;
            }
            if rightpos - leftpos > 1 {
                mergevirtual(ctx, st, gi, r, leftpos, rightpos - 1, DOWN);
            }
            leftpos += 1;
        }
        r += 1;
    }
    while r > 0 {
        let mut leftpos = 0;
        while leftpos < st.graph(gi).rank[r].n {
            let left = st.graph(gi).rank[r].v[leftpos as usize];
            if !upcandidate(st, left) {
                leftpos += 1;
                continue;
            }
            let mut rightpos = leftpos + 1;
            while rightpos < st.graph(gi).rank[r].n {
                let right = st.graph(gi).rank[r].v[rightpos as usize];
                if !bothupcandidates(st, left, right) {
                    break;
                }
                rightpos += 1;
            }
            if rightpos - leftpos > 1 {
                mergevirtual(ctx, st, gi, r, leftpos, rightpos - 1, UP);
            }
            leftpos += 1;
        }
        r -= 1;
    }
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        match rebuild_vlists(ctx, g, st, c) {
            Ok(()) => {}
            Err(LayoutFailure::Aborted { message, .. }) => {
                let mut m = message.into_owned();
                m.push_str("concentrate=true may not work correctly.\n");
                return Err(LayoutFailure::Aborted {
                    message: Cow::Owned(m),
                    anchor: "conc.c:243",
                });
            }
            Err(e) => return Err(e),
        }
    }
    Ok(0)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::dot::state::{GraphInfo, NORMAL, NodeInfo, RankInfo, RankVec};
    #[test]
    fn mergevirtual_folds_right_nodes_down() {
        let mut st = DotState::new();
        st.graphs.push(GraphInfo::default());
        for _ in 0..6 {
            st.node.push(NodeInfo {
                node_type: state::VIRTUAL,
                ..NodeInfo::default()
            });
        }
        let e_pl = virtual_edge(&mut st, 3, 0, None);
        let e_pa = virtual_edge(&mut st, 3, 1, None);
        let e_pb = virtual_edge(&mut st, 3, 2, None);
        let e_lh = virtual_edge(&mut st, 0, 5, None);
        let e_ah = virtual_edge(&mut st, 1, 5, None);
        let e_bh = virtual_edge(&mut st, 2, 5, None);
        let row0 = RankInfo {
            n: 3,
            v: vec![0, 1, 2],
            ..RankInfo::default()
        };
        st.graph_mut(0).rank = RankVec::from_rows(vec![row0]);
        st.node[0].order = 0;
        st.node[1].order = 1;
        st.node[2].order = 2;
        let mut ctx = LayoutCtx::default();
        mergevirtual(&mut ctx, &mut st, 0, 0, 0, 2, DOWN);
        assert_eq!(st.edge[e_lh].count, 3);
        assert_eq!(st.edge[e_lh].weight, 3);
        assert!(st.node[1].out.is_empty() && st.node[1].inn.is_empty());
        assert!(st.node[2].out.is_empty() && st.node[2].inn.is_empty());
        assert_eq!(st.node[3].out, vec![e_pl]);
        assert_eq!(st.node[5].inn, vec![e_lh]);
        let rk = st.graph(0).rank[0].clone();
        assert_eq!((rk.n, rk.v.clone()), (1, vec![0]));
        assert_eq!(st.node[0].order, 0);
        assert_eq!(st.edge[e_pa].to_virt, Some(e_lh));
        assert_eq!(st.edge[e_pb].to_virt, Some(e_lh));
        assert_eq!(st.edge[e_pl].to_virt, None);
        let _ = (e_ah, e_bh);
    }
    #[test]
    fn candidate_predicates() {
        let mut st = DotState::new();
        st.node.push(NodeInfo {
            node_type: state::VIRTUAL,
            ..NodeInfo::default()
        });
        st.node.push(NodeInfo {
            node_type: NORMAL,
            ..NodeInfo::default()
        });
        st.node[0].out = vec![0];
        st.node[0].inn = vec![1];
        st.edge.push(state::EdgeInfo::default());
        st.edge.push(state::EdgeInfo::default());
        assert!(downcandidate(&st, 0));
        assert!(upcandidate(&st, 0));
        assert!(!downcandidate(&st, 1));
        st.node[0].label = Some(Box::new(crate::layout::dot::state::Label::default()));
        assert!(!downcandidate(&st, 0));
    }
}
