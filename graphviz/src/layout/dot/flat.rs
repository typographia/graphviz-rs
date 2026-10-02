//! flat.c — flat-edge processing at position time (position.c:139-140).
//!
//! C's `flat_edges` runs three passes over the position graph: (1)
//! `checkFlatAdjacent` marks which flat edges have adjacent endpoints, (2)
//! the abomination scan prepends an empty rank −1 when a labeled
//! non-adjacent flat edge sits on rank 0, (3) the label pass creates a
//! virtual label vnode one rank below each labeled non-adjacent flat edge
//! (`flat_node` → `make_vn_slot`) or stores the label width on adjacent
//! ones (`ED_dist`).  A non-adjacent label forces `reset = true`, and the
//! caller re-runs `set_ycoords` after `checkLabelOrder` +
//! `rec_reset_vlists` repair the rank arrays (flat.c:331-334).
//!
//! # Port boundaries (the P24 loud-refusal class)
//!
//! * None — flat.c is fully ported as of the T5 gate.  The last one,
//!   `abomination` (flat.c:186-204), landed when the 900-seed differential
//!   fuzz reached it: C rebases `GD_rank(g)` one slot *below* the
//!   allocation so `GD_rank(g)[-1]` addresses a fresh empty rank while
//!   every existing row keeps its index; the port's
//!   [`super::state::RankVec`] carries the same base explicitly and
//!   [`abomination`] is a row prepend plus `GD_minrank--`.  (The
//!   "unreachable in corpus" ruling that preceded this was wrong in
//!   general — the fuzz generator's `rank=same` + label pool hits it on
//!   seeds 0x5EED600D+239/+240/+823/+824; all byte-exact after the port,
//!   RULEBOOK §10.)
//!
//! # C bug-compat and invariant notes
//!
//! * C's `free_matrix` (mincross.c:416-421) takes the matrix *by value* —
//!   cleanup2 leaves `GD_rank(g)[r].flat` holding a dangling, non-NULL
//!   pointer, so flat.c:279's test reads "rank 0 had flat edges at
//!   init_mincross", not "has them now".  The port frees to `None`
//!   (state.rs's `Option<AdjMatrix>`); the residual gate plus the only
//!   observable divergence are documented at the scan below (§10 item 13).
//! * flat.c:25's `assert(av == v)` and flat.c:66's
//!   `assert(ND_out(v).size == 2)` are live in the reference build —
//!   INVARIANT-PANIC (DEV-009), translated as `debug_assert`s.
//! * `ND_alg(vn) = ED_label(e)`'s aliasing: C's `ND_label(vn)` *is* the
//!   edge's label record; the port clones it (the owned `Label` carries no
//!   identity).  No reader between here and the render path distinguishes
//!   alias from equal copy — revisit at T6 if dotsplines grows a
//!   label-pointer comparison (ledger note, T5 integration).

use crate::cgraph::model::Graph;
use crate::layout::dot::mincross::{self, Mcc};
use crate::layout::dot::state::{
    virtual_edge, virtual_node, DotState, EdgeIx, GraphIx, VNodeId, DOT_ROOT, FLATORDER, NORMAL,
    VIRTUAL,
};
use crate::layout::LayoutFailure;

/// flat.c:41-44 — the `bounds` slots of [`setbounds`]/[`flat_limits`].
const HLB: usize = 0; /* hard left bound */
const HRB: usize = 1; /* hard right bound */
const SLB: usize = 2; /* soft left bound */
const SRB: usize = 3; /* soft right bound */

/// `make_vn_slot` (flat.c:20-39): splice a fresh vnode into rank `r` at
/// `pos`, shifting the right-hand tail right one slot with `ND_order`
/// bumped, and grow `av`/`v` in lockstep (C's `gv_recalloc`).
fn make_vn_slot(st: &mut DotState, gi: GraphIx, r: i32, pos: i32) -> VNodeId {
    // flat.c:25 — assert(GD_rank(g)[r].av == GD_rank(g)[r].v); the port
    // keeps both slots in sync (build_ranks' `av = v`, mincross.rs:2351).
    debug_assert_eq!(
        st.graph(gi).rank[r].av,
        st.graph(gi).rank[r].v,
        "flat.c:25 assert(GD_rank(g)[r].av == GD_rank(g)[r].v)"
    );
    let vn = virtual_node(st, gi);
    // C shifts v[pos+1..=n] right one slot first, then writes the vnode at
    // v[pos]; Vec::insert is the same splice.  `v[++n] = NULL` is C's
    // sentinel past the live entries — the port's Vec ends at them.
    let (shifted, av) = {
        let rk = &mut st.graph_mut(gi).rank[r];
        rk.v.insert(pos as usize, vn);
        (rk.v[pos as usize + 1..].to_vec(), rk.v.clone())
    };
    for v in shifted {
        // C's shift loop writes v[i] = v[i-1] for i = n..pos, so the NULL
        // sentinel AT v[n] is overwritten, never dereferenced; Vec::insert
        // slides it to the end instead, and the order walk must skip it
        // (cluster.rs's make_slots plants usize::MAX sentinels in v).
        if v != usize::MAX {
            st.node[v].order += 1;
        }
    }
    st.node[vn].order = pos;
    st.node[vn].rank = r;
    let rk = &mut st.graph_mut(gi).rank[r];
    rk.n += 1;
    rk.av = av; // flat.c:26-28 — the recalloc'd av == v
    vn
}

/// `findlr` (flat.c:51-60): the two orders, left one first.
fn findlr(st: &DotState, u: VNodeId, v: VNodeId) -> (i32, i32) {
    let (mut l, mut r) = (st.node[u].order, st.node[v].order);
    if l > r {
        std::mem::swap(&mut l, &mut r);
    }
    (l, r)
}

/// `setbounds` (flat.c:62-102): tighten `bounds` around the `lpos..rpos`
/// span from vnode `v`'s slot — labeled vnodes to the left/right nail the
/// hard bounds, forward-chain vnodes narrow one side.
fn setbounds(st: &DotState, v: VNodeId, bounds: &mut [i32; 4], lpos: i32, rpos: i32) {
    if st.node[v].node_type != VIRTUAL {
        return;
    }
    let ord = st.node[v].order;
    if st.node[v].inn.is_empty() {
        // flat — the vnode's two out edges are its flat pair
        debug_assert_eq!(
            st.node[v].out.len(),
            2,
            "flat.c:66 assert(ND_out(v).size == 2)"
        );
        let e0 = st.node[v].out[0];
        let e1 = st.node[v].out[1];
        let (l, r) = findlr(st, st.edge[e0].head, st.edge[e1].head);
        // the other flat edge could be to the left or right … could be
        // spanning this one (flat.c:75's empty arm); else the ranges
        // intersect and one soft bound moves in.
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
        // forward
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

/// `flat_limits` (flat.c:104-130): bisect the rank below the flat edge for
/// the label vnode's slot.
///
/// The `r = ND_rank(tail) - 1` read is C UB for a rank-0 flat edge whose
/// abomination never fired (flat.c:110 `rank = GD_rank(g)[r].v` at r == −1,
/// the same flat.c:154 family ledger item 29 records): the array
/// allocate_ranks built (mincross.c:1141-1145) covers minrank..=maxrank and
/// dot pins sources at rank 0, so C dereferences one slot BELOW it and
/// segfaults deterministically — probed on the weed-A fail-1038/fail-5092
/// shapes: reference rc 139, zero stdout, empty stderr, no byte oracle.
/// (Ledger item 29's "the port's default row lays out fine" description
/// does NOT hold: the port's [`RankVec`] index underflowed — an accidental
/// panic — until this became the intentional abort below.)  Crash-for-crash
/// class, the A6 ruling's shape: the port's loud defined failure names the
/// C site instead of reading out of bounds.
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

/// `abomination` (flat.c:186-204): prepend one empty rank below rank 0 so a
/// rank-0 label vnode has a rank −1 to live in.  C reallocates `GD_rank(g)`
/// one slot larger and reassigns the pointer one slot BELOW the allocation
/// (`GD_rank(g) = rptr + 1`), which addresses every existing row at its old
/// index and exposes the fresh calloc'd row (n=0, ht1=ht2=pht1=pht2=1) at
/// −1; then `GD_minrank(g)--`.  [`RankVec`]`::prepend_fresh_row` is the
/// same rebase with the base explicit.  Fires at most once per graph (the
/// scan `break`s on `found`), before any vn is placed — the vnode itself is
/// created by [`flat_node`] through the ordinary pass-3 path.
fn abomination(st: &mut DotState, gi: GraphIx) {
    // flat.c:188 `assert(GD_minrank(g) == 0)` — live assert in the
    // reference build (INVARIANT-PANIC, DEV-009).
    debug_assert_eq!(st.graph(gi).minrank, 0, "flat.c:188 assert(GD_minrank(g) == 0)");
    st.graph_mut(gi).rank.prepend_fresh_row();
    st.graph_mut(gi).minrank -= 1; // flat.c:203
}

/// `flat_node` (flat.c:138-184): create the label vnode one rank below the
/// labeled, non-adjacent flat edge `e`, wired to both endpoints with
/// FLATORDER chain edges.  For an edge on rank 0 the target is the rank −1
/// row [`abomination`] prepended (flat.c:186).
fn flat_node(st: &mut DotState, gi: GraphIx, e: EdgeIx) -> Result<(), LayoutFailure> {
    if st.edge[e].label.is_none() {
        return Ok(());
    }
    let r = st.node[st.edge[e].tail].rank;
    let place = flat_limits(st, gi, e);
    // grab ypos = LL.y of the label box before make_vn_slot()
    let prev = r - 1;
    let ypos = match st.graph(gi).rank[prev].v.first().copied() {
        // flat.c:154 `(n = GD_rank(g)[r-1].v[0])` — C's NULL test on the
        // calloc'd slot; the port's Vec ends at the live entries (and the
        // abomination row's is empty).
        Some(n0) => st.node[n0].coord.1 - st.graph(gi).rank[prev].ht1,
        None => {
            let n0 = st.graph(gi).rank[r].v[0];
            st.node[n0].coord.1 + st.graph(gi).rank[r].ht2 + st.graph(gi).ranksep as f64
        }
    };
    let vn = make_vn_slot(st, gi, r - 1, place);
    let mut dimen = st.edge[e].label.as_ref().expect("flat.c:147 label checked").dimen;
    if st.graph(gi).flip() {
        std::mem::swap(&mut dimen.0, &mut dimen.1);
    }
    st.node[vn].ht = dimen.1;
    let h2 = st.node[vn].ht / 2.0;
    st.node[vn].lw = dimen.0 / 2.0;
    st.node[vn].rw = dimen.0 / 2.0;
    // ND_label(vn) = ED_label(e) (flat.c:170) — one record: the clone
    // carries the values, `label_alias` routes the writes (module docs)
    st.node[vn].label = st.edge[e].label.clone();
    st.node[vn].label_alias = Some(st.label_owner(e));
    st.node[vn].coord.1 = ypos + h2;
    let tail = st.edge[e].tail;
    let head = st.edge[e].head;
    let ve = virtual_edge(st, vn, tail, Some(e)); /* was NULL? */
    st.edge[ve].tail_port.p.0 = -st.node[vn].lw;
    st.edge[ve].head_port.p.0 = st.node[tail].rw;
    st.edge[ve].edge_type = FLATORDER;
    let ve = virtual_edge(st, vn, head, Some(e));
    st.edge[ve].tail_port.p.0 = st.node[vn].rw;
    st.edge[ve].head_port.p.0 = st.node[head].lw;
    st.edge[ve].edge_type = FLATORDER;
    // another assumed symmetry of ht1/ht2 of a label node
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

/// `checkFlatAdjacent` (flat.c:211-240): when only unlabeled virtuals sit
/// between a flat edge's endpoints, mark the whole `ED_to_virt` chain
/// adjacent.
fn check_flat_adjacent(st: &mut DotState, e: EdgeIx) {
    let tn = st.edge[e].tail;
    let hn = st.edge[e].head;
    let (lo, hi) = if st.node[tn].order < st.node[hn].order {
        (st.node[tn].order, st.node[hn].order)
    } else {
        (st.node[hn].order, st.node[tn].order)
    };
    // rank = &GD_rank(dot_root(tn))[ND_rank(tn)] — the position graph is
    // the root.  C reads `rank->v[i]` live and this scan mutates nothing
    // it reads, so the row is walked through a borrow; nothing between
    // here and the last `rank[i]` read mutates `st`.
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
        // adjacent edge — mark e and every ED_to_virt step of the chain
        // (flat.c:235-238 do/while)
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

/// `flat_edges` (flat.c:259-336) — position.c:139.  Returns C's `reset`:
/// the caller re-runs `set_ycoords` when a label vnode was created
/// (position.c:140).
pub fn flat_edges(st: &mut DotState, g: &Graph, gi: GraphIx) -> Result<bool, LayoutFailure> {
    let mut reset = false;

    // Pass 1 (flat.c:266-277): mark adjacent / non-adjacent flat edges.
    let mut n = st.graph(gi).nlist;
    while let Some(cur) = n {
        // ND_next read at the loop increment; fast_node PREPENDS new
        // vnodes, so the walk never reaches them — same as C.
        n = st.node[cur].next;
        // C indexes the LIVE lists (`ND_flat_out(n).list[j]` /
        // `ND_other(n).list[j]`, flat.c:269-276); neither grows during the
        // walk (checkFlatAdjacent only sets ED_adjacent bits), so the
        // index walk over the live Vec is C's loop without the elist copy.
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

    // Pass 2 (flat.c:279-292): the abomination scan.  C's
    // `GD_rank(g)[0].flat` holds a DANGLING, non-NULL pointer after
    // cleanup2's by-value free_matrix (module docs), so the test reads
    // "rank 0 was allocated a flat matrix at flat_breakcycles"; the port's
    // `flat_allocated` bit preserves exactly that truth (§10 item 13).
    if st.graph(gi).rank[0].flat_allocated || st.graph(gi).n_cluster > 0 {
        // `for (i = 0; (n = GD_rank(g)[0].v[i]); i++)` — C stops at the
        // rank array's NULL sentinel; the port's Vec can carry NULLV
        // sentinels (cluster.rs's make_slots), so walk exactly the n live
        // slots.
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
                    // flat.c:190-193 — one prepend per graph, then both
                    // loops break on `found`; the vnode for this very edge
                    // is placed by pass 3's flat_node at rank −1.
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

    // flat.c:294 — the unconditional save (a flat-free graph's only effect
    // here; the module-docs TODO(T5 integration) of position.rs).
    let mut mcc = Mcc::with_identity_windows(st);
    mincross::rec_save_vlists(&mut mcc, g, st, gi);

    // Pass 3 (flat.c:295-330): label placement.  C's body gate `if
    // (ND_flat_out(n).list)` is the elist pointer's lifecycle bit — true
    // for every real node (dot_init_node, dotinit.c:53) and for virtual
    // nodes once a flat edge was appended (fastgr.c:217) — so the `other`
    // scan below runs for every node that ever held a flat edge, not just
    // ones currently holding one (flat.c:296's comment describes the
    // intent, not the behavior; §10 item 14).
    let mut n = st.graph(gi).nlist;
    while let Some(cur) = n {
        n = st.node[cur].next;
        if !st.node[cur].flat_out_list {
            continue;
        }
        // C walks the LIVE lists by index (flat.c:298/:313); flat_node's
        // edges attach to the fresh vnode's lists (fastgr.c fast_edge),
        // never to `cur`'s flat_out/other, so the live index walk is C's
        // loop without the elist copies.
        let mut j = 0;
        while j < st.node[cur].flat_out.len() {
            let e = st.node[cur].flat_out[j];
            if st.edge[e].label.is_some() {
                if st.edge[e].adjacent {
                    let dimen = st.edge[e].label.as_ref().expect("label checked").dimen;
                    st.edge[e].dist = if st.graph(gi).flip() { dimen.1 } else { dimen.0 };
                } else {
                    reset = true;
                    flat_node(st, gi, e)?;
                }
            }
            j += 1;
        }
        // look for other flat edges with labels (flat.c:309-328)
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
                continue; /* skip loops */
            }
            let mut le = e;
            while let Some(next) = st.edge[le].to_virt {
                le = next;
            }
            st.edge[e].adjacent = st.edge[le].adjacent;
            if st.edge[e].label.is_some() {
                if st.edge[e].adjacent {
                    let dimen = st.edge[e].label.as_ref().expect("label checked").dimen;
                    let lw = if st.graph(gi).flip() { dimen.1 } else { dimen.0 };
                    st.edge[le].dist = lw.max(st.edge[le].dist);
                } else {
                    reset = true;
                    flat_node(st, gi, e)?;
                }
            }
        }
    }

    if reset {
        // flat.c:331-334 — checkLabelOrder then rec_reset_vlists.  The
        // `alg` predicate is ND_alg(u) != NULL (types.h:484), set by
        // [`flat_node`] above; the identity-window [`Mcc`] reads the raw
        // rank arrays exactly as C does here.
        mincross::check_label_order(&mut mcc, st, g, gi, &|st, u| st.node[u].alg.is_some());
        mincross::rec_reset_vlists(&mut mcc, g, st, gi);
    }
    Ok(reset)
}
