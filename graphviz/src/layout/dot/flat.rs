//! flat.c — flat-edge processing at position time (position.c:139-140).
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::dot::mincross::{self, Mcc};
use crate::layout::dot::state::{
    DOT_ROOT, DotState, EdgeIx, FLATORDER, GraphIx, NORMAL, VIRTUAL, VNodeId, virtual_edge,
    virtual_node,
};
const HLB: usize = 0;
const HRB: usize = 1;
const SLB: usize = 2;
const SRB: usize = 3;
fn make_vn_slot(st: &mut DotState, gi: GraphIx, r: i32, pos: i32) -> VNodeId {
    debug_assert_eq!(
        st.graph(gi).rank[r].av,
        st.graph(gi).rank[r].v,
        "flat.c:25 assert(GD_rank(g)[r].av == GD_rank(g)[r].v)"
    );
    let vn = virtual_node(st, gi);
    let (shifted, av) = {
        let rk = &mut st.graph_mut(gi).rank[r];
        rk.v.insert(pos as usize, vn);
        (rk.v[pos as usize + 1..].to_vec(), rk.v.clone())
    };
    for v in shifted {
        if v != usize::MAX {
            st.node[v].order += 1;
        }
    }
    st.node[vn].order = pos;
    st.node[vn].rank = r;
    let rk = &mut st.graph_mut(gi).rank[r];
    rk.n += 1;
    rk.av = av;
    vn
}
fn findlr(st: &DotState, u: VNodeId, v: VNodeId) -> (i32, i32) {
    let (mut l, mut r) = (st.node[u].order, st.node[v].order);
    if l > r {
        std::mem::swap(&mut l, &mut r);
    }
    (l, r)
}
fn setbounds(st: &DotState, v: VNodeId, bounds: &mut [i32; 4], lpos: i32, rpos: i32) {
    if st.node[v].node_type != VIRTUAL {
        return;
    }
    let ord = st.node[v].order;
    if st.node[v].inn.is_empty() {
        debug_assert_eq!(
            st.node[v].out.len(),
            2,
            "flat.c:66 assert(ND_out(v).size == 2)"
        );
        let e0 = st.node[v].out[0];
        let e1 = st.node[v].out[1];
        let (l, r) = findlr(st, st.edge[e0].head, st.edge[e1].head);
        if r <= lpos {
            bounds[SLB] = ord;
            bounds[HLB] = ord;
        } else if l >= rpos {
            bounds[SRB] = ord;
            bounds[HRB] = ord;
        } else if !(l < lpos && r > rpos) {
            if l < lpos || (l == lpos && r < rpos) {
                bounds[SLB] = ord;
            }
            if r > rpos || (r == rpos && l > lpos) {
                bounds[SRB] = ord;
            }
        }
    } else {
        let mut onleft = false;
        let mut onright = false;
        let out = st.node[v].out.clone();
        for f in out {
            let hord = st.node[st.edge[f].head].order;
            if hord <= lpos {
                onleft = true;
                continue;
            }
            if hord >= rpos {
                onright = true;
            }
        }
        if onleft && !onright {
            bounds[HLB] = ord + 1;
        }
        if onright && !onleft {
            bounds[HRB] = ord - 1;
        }
    }
}
fn flat_limits(st: &DotState, gi: GraphIx, e: EdgeIx) -> i32 {
    let r = st.node[st.edge[e].tail].rank - 1;
    if r < st.graph(gi).minrank {
        panic!(
            "flat.c:110 flat_limits reads GD_rank(g)[{r}].v (rank-0 flat edge, abomination never fired): C segfaults here, the port aborts"
        );
    }
    let rank = st.graph(gi).rank[r].v.clone();
    let mut lnode = 0;
    let mut rnode = st.graph(gi).rank[r].n - 1;
    let mut bounds = [0i32; 4];
    bounds[HLB] = lnode - 1;
    bounds[SLB] = lnode - 1;
    bounds[HRB] = rnode + 1;
    bounds[SRB] = rnode + 1;
    let (lpos, rpos) = findlr(st, st.edge[e].tail, st.edge[e].head);
    while lnode <= rnode {
        setbounds(st, rank[lnode as usize], &mut bounds, lpos, rpos);
        if lnode != rnode {
            setbounds(st, rank[rnode as usize], &mut bounds, lpos, rpos);
        }
        lnode += 1;
        rnode -= 1;
        if bounds[HRB] - bounds[HLB] <= 1 {
            break;
        }
    }
    if bounds[HLB] <= bounds[HRB] {
        (bounds[HLB] + bounds[HRB] + 1) / 2
    } else {
        (bounds[SLB] + bounds[SRB] + 1) / 2
    }
}
fn abomination(st: &mut DotState, gi: GraphIx) {
    debug_assert_eq!(
        st.graph(gi).minrank,
        0,
        "flat.c:188 assert(GD_minrank(g) == 0)"
    );
    st.graph_mut(gi).rank.prepend_fresh_row();
    st.graph_mut(gi).minrank -= 1;
}
fn flat_node(st: &mut DotState, gi: GraphIx, e: EdgeIx) -> Result<(), LayoutFailure> {
    if st.edge[e].label.is_none() {
        return Ok(());
    }
    let r = st.node[st.edge[e].tail].rank;
    let place = flat_limits(st, gi, e);
    let prev = r - 1;
    let ypos = match st.graph(gi).rank[prev].v.first().copied() {
        Some(n0) => st.node[n0].coord.1 - st.graph(gi).rank[prev].ht1,
        None => {
            let n0 = st.graph(gi).rank[r].v[0];
            st.node[n0].coord.1 + st.graph(gi).rank[r].ht2 + st.graph(gi).ranksep as f64
        }
    };
    let vn = make_vn_slot(st, gi, r - 1, place);
    let mut dimen = st.edge[e]
        .label
        .as_ref()
        .expect("flat.c:147 label checked")
        .dimen;
    if st.graph(gi).flip() {
        std::mem::swap(&mut dimen.0, &mut dimen.1);
    }
    st.node[vn].ht = dimen.1;
    let h2 = st.node[vn].ht / 2.0;
    st.node[vn].lw = dimen.0 / 2.0;
    st.node[vn].rw = dimen.0 / 2.0;
    st.node[vn].label = st.edge[e].label.clone();
    st.node[vn].label_alias = Some(st.label_owner(e));
    st.node[vn].coord.1 = ypos + h2;
    let tail = st.edge[e].tail;
    let head = st.edge[e].head;
    let ve = virtual_edge(st, vn, tail, Some(e));
    st.edge[ve].tail_port.p.0 = -st.node[vn].lw;
    st.edge[ve].head_port.p.0 = st.node[tail].rw;
    st.edge[ve].edge_type = FLATORDER;
    let ve = virtual_edge(st, vn, head, Some(e));
    st.edge[ve].tail_port.p.0 = st.node[vn].rw;
    st.edge[ve].head_port.p.0 = st.node[head].lw;
    st.edge[ve].edge_type = FLATORDER;
    let rk = &mut st.graph_mut(gi).rank[prev];
    if rk.ht1 < h2 {
        rk.ht1 = h2;
    }
    if rk.ht2 < h2 {
        rk.ht2 = h2;
    }
    st.node[vn].alg = Some(e);
    Ok(())
}
fn check_flat_adjacent(st: &mut DotState, e: EdgeIx) {
    let tn = st.edge[e].tail;
    let hn = st.edge[e].head;
    let (lo, hi) = if st.node[tn].order < st.node[hn].order {
        (st.node[tn].order, st.node[hn].order)
    } else {
        (st.node[hn].order, st.node[tn].order)
    };
    let rank_row = st.node[tn].rank;
    let rank = &st.graph(DOT_ROOT).rank[rank_row].v;
    let mut i = lo + 1;
    while i < hi {
        let n = rank[i as usize];
        if (st.node[n].node_type == VIRTUAL && st.node[n].label.is_some())
            || st.node[n].node_type == NORMAL
        {
            break;
        }
        i += 1;
    }
    if i == hi {
        let mut e = e;
        loop {
            st.edge[e].adjacent = true;
            match st.edge[e].to_virt {
                Some(next) => e = next,
                None => break,
            }
        }
    }
}
pub fn flat_edges(st: &mut DotState, g: &Graph, gi: GraphIx) -> Result<bool, LayoutFailure> {
    let mut reset = false;
    let mut n = st.graph(gi).nlist;
    while let Some(cur) = n {
        n = st.node[cur].next;
        let mut j = 0;
        while j < st.node[cur].flat_out.len() {
            let e = st.node[cur].flat_out[j];
            check_flat_adjacent(st, e);
            j += 1;
        }
        let mut j = 0;
        while j < st.node[cur].other.len() {
            let e = st.node[cur].other[j];
            if st.node[st.edge[e].head].rank == st.node[st.edge[e].tail].rank {
                check_flat_adjacent(st, e);
            }
            j += 1;
        }
    }
    if st.graph(gi).rank[0].flat_allocated || st.graph(gi).n_cluster > 0 {
        let mut found = false;
        let rank0: Vec<VNodeId> = st.graph(gi).rank[0]
            .v
            .iter()
            .take(st.graph(gi).rank[0].n.max(0) as usize)
            .copied()
            .collect();
        for v in rank0 {
            for e in st.node[v].flat_in.clone() {
                if st.edge[e].label.is_some() && !st.edge[e].adjacent {
                    abomination(st, gi);
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
    }
    let mut mcc = Mcc::with_identity_windows(st);
    mincross::rec_save_vlists(&mut mcc, g, st, gi);
    let mut n = st.graph(gi).nlist;
    while let Some(cur) = n {
        n = st.node[cur].next;
        if !st.node[cur].flat_out_list {
            continue;
        }
        let mut j = 0;
        while j < st.node[cur].flat_out.len() {
            let e = st.node[cur].flat_out[j];
            if st.edge[e].label.is_some() {
                if st.edge[e].adjacent {
                    let dimen = st.edge[e].label.as_ref().expect("label checked").dimen;
                    st.edge[e].dist = if st.graph(gi).flip() {
                        dimen.1
                    } else {
                        dimen.0
                    };
                } else {
                    reset = true;
                    flat_node(st, gi, e)?;
                }
            }
            j += 1;
        }
        let mut j = 0;
        while j < st.node[cur].other.len() {
            let e = st.node[cur].other[j];
            j += 1;
            let t = st.edge[e].tail;
            let h = st.edge[e].head;
            if st.node[t].rank != st.node[h].rank {
                continue;
            }
            if t == h {
                continue;
            }
            let mut le = e;
            while let Some(next) = st.edge[le].to_virt {
                le = next;
            }
            st.edge[e].adjacent = st.edge[le].adjacent;
            if st.edge[e].label.is_some() {
                if st.edge[e].adjacent {
                    let dimen = st.edge[e].label.as_ref().expect("label checked").dimen;
                    let lw = if st.graph(gi).flip() {
                        dimen.1
                    } else {
                        dimen.0
                    };
                    st.edge[le].dist = lw.max(st.edge[le].dist);
                } else {
                    reset = true;
                    flat_node(st, gi, e)?;
                }
            }
        }
    }
    if reset {
        mincross::check_label_order(&mut mcc, st, g, gi, &|st, u| st.node[u].alg.is_some());
        mincross::rec_reset_vlists(&mut mcc, g, st, gi);
    }
    Ok(reset)
}
