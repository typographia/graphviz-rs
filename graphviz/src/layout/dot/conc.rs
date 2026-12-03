//! `lib/dotgen/conc.c` (248 lines) — `dot_concentrate`, the `concentrate`
//! post-position pass (position.c:133): merge chains of parallel virtual
//! nodes into one concentrator per rank (the downward and upward scans),
//! then `rebuild_vlists` re-derives every cluster's rank windows from the
//! root's arrays.
//!
//! # Port notes
//!
//! * Fully ported — every callee is in-closure ([`state`]'s fast-graph
//!   primitives, [`super::rank::dot_scan_ranks`], [`super::dotsplines::portcmp`]).
//!   Wired at the T6 integration: [`super::position::dot_position`] calls
//!   [`dot_concentrate`] at position.c:133 behind `ctx.concentrate`.
//! * `GD_rank(g)[r].v = GD_rank(dot_root(g))[r].v + ND_order(lead)`
//!   (conc.c:168) is C's pointer alias into the root's array.  The port
//!   materializes the aliased slice ([`RankVec`][super::state::RankVec]
//!   rows are owned); within `dot_concentrate` nothing mutates the root's
//!   arrays afterward, and the wired consumers downstream of position read
//!   the materialized cluster Vecs — the same equivalence
//!   `mincross::rec_reset_vlists`'s window install records (mincross.c:765).
//! * conc.c:125's `GD_rank(g)[r].v[k] = NULL` sentinel is the live-prefix
//!   convention ([`super::flat`]'s make_vn_slot note): the port truncates
//!   the Vec and carries the count in `rank[r].n`.
//! * `agnameof` on a virtual node (conc.c:164's rank-lead diagnostic):
//!   C's virtual nodes never registered a name, so `%s` prints glibc's
//!   `(null)`; the port's [`arena_node_name`] reproduces that spelling.
//!   Both `rebuild_vlists` error paths are ABORT-class (DEV-009): C's
//!   `agerrorf` prints and `-1` propagates — dotinit.c:323-325, then doDot's
//!   `if (rc != 0) return rc` (dotinit.c:449-452) fails the job before any
//!   output.  (The handback's "dot_layout void" premise was wrong; corrected
//!   at the T6 integration.)  The port carries the rendered message on
//!   [`LayoutFailure::Aborted`]; the cluster loop's `agerr(AGPREV, …)`
//!   (conc.c:243) appends to that message exactly once per failed layout —
//!   the intermediate `rebuild_vlists` levels propagate `ret` without
//!   appending (conc.c:190-196).

use std::borrow::Cow;
use std::cmp::Ordering;

use crate::cgraph::model::Graph;
use crate::layout::dot::rank::dot_scan_ranks;
use crate::layout::dot::state::{
    self, delete_fast_edge, delete_fast_node, members_of, graph_out_edges, merge_oneway,
    virtual_edge, DotState, EdgeIx, GraphIx, VNodeId, DOT_ROOT,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

/// conc.c:21 — the scan direction of [`mergevirtual`].
const UP: i32 = 0;
/// conc.c:22.
const DOWN: i32 = 1;

/// `samedir` (conc.c:24-40): both edges resolve to NORMAL originals, neither
/// carries the concentration opposite-direction flag, and the rank
/// differences point the same way.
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

/// `downcandidate` (conc.c:42-46).
fn downcandidate(st: &DotState, v: VNodeId) -> bool {
    st.node[v].node_type == state::VIRTUAL
        && st.node[v].inn.len() == 1
        && st.node[v].out.len() == 1
        && st.node[v].label.is_none()
}

/// `bothdowncandidates` (conc.c:48-58).
///
/// C reads `ND_in(u).list[0]`/`ND_in(v).list[0]` into locals BEFORE the
/// `downcandidate(v) &&` guard (conc.c:51-52) — defined there because the
/// elist buffer is always allocated (the slot may be NULL and is only
/// dereferenced once the guard passes).  The port therefore reads the
/// slots as `first()` (None = C's NULL slot) and keeps C's guard order;
/// an empty `u` list reaching the deref is C-UB (NULL agtail) — the port
/// returns false, the documented INVARIANT translation.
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

/// `upcandidate` (conc.c:60-64).
fn upcandidate(st: &DotState, v: VNodeId) -> bool {
    st.node[v].node_type == state::VIRTUAL
        && st.node[v].out.len() == 1
        && st.node[v].inn.len() == 1
        && st.node[v].label.is_none()
}

/// `bothupcandidates` (conc.c:66-76) — the `bothdowncandidates` reading
/// rules apply symmetrically (conc.c:69-70 slots before the guard).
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

/// `portcmp` (dotsplines.c:128-142) — the shared comparator; hosted with the
/// spline router and re-exported through [`super::dotsplines`].
use super::dotsplines::portcmp;

/// `mergevirtual` (conc.c:78-126): fold rank `r`'s nodes `lpos+1..=rpos`
/// into the leftmost one, direction `dir` deciding which end's chains are
/// spliced, then compact the rank array.
fn mergevirtual(ctx: &mut LayoutCtx, st: &mut DotState, gi: GraphIx, r: i32, lpos: i32, rpos: i32, dir: i32) {
    let left = st.graph(gi).rank[r].v[lpos as usize];
    // merge all right nodes into the leftmost one
    for i in lpos + 1..=rpos {
        let right = st.graph(gi).rank[r].v[i as usize];
        if dir == DOWN {
            while let Some(&e) = st.node[right].out.first() {
                // find left's out-edge with the same head, or create it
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
        // conc.c:115 — assert(ND_in(right).size + ND_out(right).size == 0),
        // live in the reference build (INVARIANT-PANIC, DEV-009).
        debug_assert_eq!(
            st.node[right].inn.len() + st.node[right].out.len(),
            0,
            "conc.c:115 assert(ND_in(right).size + ND_out(right).size == 0)"
        );
        delete_fast_node(st, gi, right);
    }
    // compact: v[k] = v[i]; ND_order(n) = k, over the live entries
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

/// `infuse` (conc.c:128-135).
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

/// `agnameof(lead)` for the diagnostics: real nodes carry the model name;
/// virtual nodes never registered one, and glibc's `%s` prints `(null)`
/// (module docs).
fn arena_node_name(g: &Graph, st: &DotState, v: VNodeId) -> String {
    if v < st.n_real_nodes {
        g.node(v).name.clone()
    } else {
        "(null)".to_string()
    }
}

/// `agcontains(g, n)` — the model-membership probe
/// ([`state::members_of`]'s predicate, pointwise).  The bound is the node
/// table's length, not `n_real_nodes`: a `realFillRanks` filler is a real
/// model node C's `agcontains` finds in the dict, and `dot_concentrate`
/// (position.c:59) runs before `removeFill`.  A virtual node is past the
/// table (it has no `AGID`, so C's probe fails too).
fn agcontains(g: &Graph, st: &DotState, gi: GraphIx, n: VNodeId) -> bool {
    if n >= g.n_nodes() {
        return false;
    }
    let sub = g.subgraph(&st.graph(gi).path);
    sub.nodes.contains_key(&g.node_key(n))
}

/// `rebuild_vlists` (conc.c:137-200) — re-derive the cluster's rank windows
/// and leaders after the merges.  The `agerrorf`/-1 pairs are ABORT-class:
/// they ride [`LayoutFailure::Aborted`] (module docs), so the C int rc is
/// subsumed — `Ok(())` is C's 0, `Err` is C's -1.
fn rebuild_vlists(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    // conc.c:143-144 — the rankleader clear reads the PRE-scan bounds.
    let minrank_pre = st.graph(gi).minrank;
    let maxrank_pre = st.graph(gi).maxrank;
    for r in minrank_pre..=maxrank_pre {
        let ri = r.max(0) as usize;
        if ri < st.graph(gi).rankleader.len() {
            st.graph_mut(gi).rankleader[ri] = None;
        }
    }
    dot_scan_ranks(st, g, gi);
    // conc.c:157 — the main loop re-reads the POST-scan bounds (equal
    // today — ranks/membership freeze before conc — but read where C
    // reads).
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for n in members_of(st, g, gi) {
        infuse(st, gi, n);
        for e in graph_out_edges(st, g, gi, n) {
            // rep = deepest ED_to_virt of e (conc.c:149)
            let mut rep = e;
            while let Some(next) = st.edge[rep].to_virt {
                rep = next;
            }
            let head_e = st.edge[e].head;
            while st.node[st.edge[rep].head].rank < st.node[head_e].rank {
                infuse(st, gi, st.edge[rep].head);
                // rep = ND_out(aghead(rep)).list[0] — unguarded in C
                // (conc.c:152); an empty list is the loud invariant panic.
                rep = st.node[st.edge[rep].head].out[0];
            }
        }
    }

    let gname = g.subgraph(&st.graph(gi).path).name.clone();
    for r in minrank..=maxrank {
        let ri = r.max(0) as usize;
        let lead = match st.graph(gi).rankleader.get(ri).copied().flatten() {
            Some(l) => l,
            None => {
                // conc.c:160-161 — agerrorf, then -1 (ABORT class, module
                // docs)
                return Err(LayoutFailure::Aborted {
                    message: Cow::Owned(format!(
                        "rebuild_vlists: lead is null for rank {r}\n"
                    )),
                    anchor: "conc.c:160",
                });
            }
        };
        let lead_order = st.node[lead].order;
        // GD_rank(dot_root(g))[r].v[ND_order(lead)] != lead — the root's
        // live array slot; C indexes it unguarded (conc.c:163).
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
        // conc.c:168 — the pointer alias GD_rank(g)[r].v = root.v + order;
        // the port materializes the aliased slice (module docs).
        let start = lead_order.max(0) as usize;
        let n = st.graph(gi).rank[r].n.max(0) as usize;
        let mut alias: Vec<VNodeId> = st.graph(DOT_ROOT).rank[r].v[start..].to_vec();
        // C's aliased pointer can run past the root's materialized tail; the
        // walk below stops on the rank array's NULL sentinel (conc.c:171),
        // so pad a short tail with NULLV rather than indexing out of bounds
        // (random-corpus finding, 2026-10-20: len 7 / index 7 panic where C
        // rendered).
        if alias.len() < n {
            alias.resize(n, usize::MAX);
        }
        st.graph_mut(gi).rank[r].av.clone_from(&alias);
        st.graph_mut(gi).rank[r].v = alias;
        let mut maxi: i32 = -1;
        for i in 0..n {
            // C breaks on the rank array's NULL sentinel (conc.c:171); the
            // port's Vec can carry NULLV slots (cluster.rs's make_slots).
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
                // walk ND_in(vn).list[0] to the edge without an original
                let mut e = st.node[vn].inn[0];
                while let Some(o) = st.edge[e].to_orig {
                    e = o;
                }
                if agcontains(g, st, gi, st.edge[e].tail)
                    && agcontains(g, st, gi, st.edge[e].head)
                {
                    maxi = i as i32;
                }
            }
        }
        if maxi == -1 {
            // conc.c:188 — agwarningf("degenerate concentrated rank %s,%d\n",
            // agnameof(g), r)
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!("degenerate concentrated rank {gname},{r}\n"),
            );
        }
        st.graph_mut(gi).rank[r].n = maxi + 1;
    }

    // for (c = 1; c <= GD_n_cluster(g); c++) — the port's clusters Vec is
    // C's one-indexed clust[1..=n_cluster] in registration order.  C
    // propagates a child's `ret` verbatim (conc.c:190-196) — no AGPREV
    // append at this level; the Err channel is that propagation.
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        rebuild_vlists(ctx, g, st, c)?;
    }
    Ok(())
}

/// `dot_concentrate` (conc.c:202-248) — position.c:133's call.  Returns C's
/// int rc, always 0: the `-1` paths ride the [`LayoutFailure::Aborted`]
/// channel (the cluster loop's AGPREV continuation included), so
/// position.c:134's `if (rc != 0)` sees a nonzero rc only where C has
/// already reported on stderr.
pub fn dot_concentrate(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<i32, LayoutFailure> {
    if st.graph(gi).maxrank - st.graph(gi).minrank <= 1 {
        return Ok(0);
    }
    // this is the downward looking pass. r is a candidate rank.
    // `for (r = 1; GD_rank(g)[r + 1].n; r++)` — allocate_ranks sized the
    // array maxrank+2 rows (mincross.c:1140), so rank[maxrank+1] is the
    // calloc'd zero that ends the loop; the port indexes the same row.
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
    // this is the corresponding upward pass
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
            // conc.c:242-246 — a child's -1 gets the `agerr(AGPREV, …)`
            // continuation appended to the same message before it
            // propagates (exactly once: rebuild_vlists's own recursion
            // returns `ret` without appending).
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

// ---------------------------------------------------------------------------
// unit pins — the DOWN merge fold on a hand-built fast graph (dot_concentrate
// is only observable through the wired position phase, so this pins the
// transcription directly)
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::dot::state::{GraphInfo, NodeInfo, RankInfo, RankVec, NORMAL};

    /// conc.c:78-126 — `mergevirtual(g, r, lpos, rpos, DOWN)` folds the
    /// right nodes into the leftmost: each right node's IN edge (from the
    /// rank above) merges into the left node's surviving OUT edge to the
    /// shared head, both chain edges are deleted, the folded nodes are
    /// excised, and the rank row compacts with orders rebuilt.
    #[test]
    fn mergevirtual_folds_right_nodes_down() {
        let mut st = DotState::new();
        st.graphs.push(GraphInfo::default());
        // nodes: 0 = left, 1 = a, 2 = b (rank r), 3 = p, 4 = q (rank r-1),
        // 5 = h (rank r+1) — all virtual
        for _ in 0..6 {
            st.node.push(NodeInfo {
                node_type: state::VIRTUAL,
                ..NodeInfo::default()
            });
        }
        // edges: p->left, p->a, p->b, left->h, a->h, b->h
        let e_pl = virtual_edge(&mut st, 3, 0, None);
        let e_pa = virtual_edge(&mut st, 3, 1, None);
        let e_pb = virtual_edge(&mut st, 3, 2, None);
        let e_lh = virtual_edge(&mut st, 0, 5, None);
        let e_ah = virtual_edge(&mut st, 1, 5, None);
        let e_bh = virtual_edge(&mut st, 2, 5, None);
        // rank 0 = [left, a, b]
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

        // the left node's out-edge to h carries every folded count
        // (conc.c:96's merge_oneway → basic_merge)
        assert_eq!(st.edge[e_lh].count, 3);
        assert_eq!(st.edge[e_lh].weight, 3);
        // the folded nodes are empty and excised from the rank row
        assert!(st.node[1].out.is_empty() && st.node[1].inn.is_empty());
        assert!(st.node[2].out.is_empty() && st.node[2].inn.is_empty());
        // p's edges to a and b are gone; p->left survives
        assert_eq!(st.node[3].out, vec![e_pl]);
        assert_eq!(st.node[5].inn, vec![e_lh]);
        let rk = st.graph(0).rank[0].clone();
        assert_eq!((rk.n, rk.v.clone()), (1, vec![0]));
        // the survivor keeps its order (conc.c:119-123)
        assert_eq!(st.node[0].order, 0);
        // the chain splice: each folded in-edge's ED_to_virt is the survivor
        assert_eq!(st.edge[e_pa].to_virt, Some(e_lh));
        assert_eq!(st.edge[e_pb].to_virt, Some(e_lh));
        assert_eq!(st.edge[e_pl].to_virt, None);
        let _ = (e_ah, e_bh);
    }

    /// conc.c:42-64 — the candidate predicates: single-in single-out
    /// unlabeled virtuals only.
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
        assert!(!downcandidate(&st, 1)); // NORMAL
        st.node[0].label = Some(crate::layout::dot::state::Label::default());
        assert!(!downcandidate(&st, 0)); // labeled
    }
}
