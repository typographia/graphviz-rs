//! `lib/dotgen/rank.c` (1113 lines) — the rank phase, wholly: the dot1
//! pipeline (`collapse_sets` → `class1` → `minmax_edges` → `decompose` →
//! `acyclic` → `minmax_edges2` → `rank1` → `expand_ranksets` → `cleanup1`),
//! the dot2 `newrank` machinery over the synthetic constraint graph `Xg`,
//! and the §3.3 structure mutation with `CL_type` honored (design §3.3).
//!
//! # Wiring truth (T3)
//!
//! [`dot_rank`] is the real call at dotinit.c:306 (see
//! [`super::dotinit::dot_layout`]); this module superseded and DELETED
//! `collapse.rs` (controller pre-ruling T3-R2 — its reduced §3.3 mutation
//! would have applied twice now that `class1`'s full `mark_clusters`
//! runs).  The re-homed primitives: `node_induce`'s model eviction
//! ([`delete_node`]) and edge installation ([`install_edge_up`]) live here;
//! the shared model walks went to [`state::members_of`],
//! [`state::root_out_edges`], [`state::graph_out_edges`].
//!
//! # Unported trace channel (the dotinit.rs T2-R1 ruling class)
//!
//! rank.c:535-536 — `if (Verbose) fprintf(stderr, "Maxrank = %d, minrank =
//! %d\n", …)`: a plain `fprintf` under Verbose, **not** `agerr`
//! (controller pre-ruling T3-R1).  Like dotinit.c's `GV_INFO` lines, the
//! port does not emit it; this paragraph is the record.  The `#ifdef DEBUG`
//! `fprintf` bodies (rank.c:664-667, :1109-1111) are not compiled into the
//! reference build.
//!
//! # C bug-compat notes
//!
//! * `compile_edges` swaps its LOCALS `Xt`/`Xh` on a reversed internal
//!   edge (rank.c:836) and never restores them — subsequent edges of the
//!   same node see the swapped roles.  Reproduced ([`compile_edges`]).
//! * `cluster_leader`'s `UF_union(n, leader)` makes `n` (the first
//!   argument) the new root, so `GD_leader` is a *member* of the UF set,
//!   not its root; `mark_clusters`' `UF_setname` then hangs members
//!   directly under the leader.  Transcribed via [`state::uf_union`]'s
//!   exact semantics (the `ND_id` tie-break analysis there).
//! * `weak`'s `static int id` counter (rank.c:788) is process state in C;
//!   [`DotState::weak_id`] carries it.

use crate::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind};
use crate::layout::dot::acyclic;
use crate::layout::dot::class1;
use crate::layout::dot::decomp;
use crate::layout::dot::dotinit::{mapbool, nonconstraint_edge};
use crate::layout::dot::ns;
use crate::layout::dot::state::{
    self, graph_out_edges, members_of, root_out_edges, uf_find, uf_singleton, uf_union,
    virtual_edge, DotState, EdgeInfo, EdgeIx, GraphIx, NodeInfo, VNodeId, CLUSTER, LEAFSET, LOCAL, MAXRANK,
    MINRANK, SAMERANK, SINKRANK, SLACKNODE, SOURCERANK, DOT_ROOT, NEW_RANK, NORMAL,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

/// rank.c:545 `#define BACKWARD_PENALTY 1000`.
const BACKWARD_PENALTY: i32 = 1000;
/// rank.c:546 `#define STRONG_CLUSTER_WEIGHT 1000`.
const STRONG_CLUSTER_WEIGHT: i32 = 1000;
/// rank.c:547 `#define NORANK 6` — `rankset_kind`'s "no rank set" value
/// (distinct from `NOCMD`, which the `ND_ranktype` space uses for 0).
const NORANK: u8 = 6;
/// rank.c:548 `#define ROOT "\177root"`.
const ROOT: &str = "\u{7f}root";
/// rank.c:549 `#define TOPNODE "\177top"`.
const TOPNODE: &str = "\u{7f}top";
/// rank.c:550 `#define BOTNODE "\177bot"`.
const BOTNODE: &str = "\u{7f}bot";

// ---------------------------------------------------------------------------
// dot1_rank's pipeline, in rank.c order
// ---------------------------------------------------------------------------

/// `dot_rank` (rank.c:528-537) — the phase entry (`dotinit.c:306`).
pub fn dot_rank(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState) -> Result<(), LayoutFailure> {
    // `if (mapbool(agget(g, "newrank")))`
    if mapbool(g.attr(&[], AttrCat::Graph, "newrank").unwrap_or("")) {
        st.graph_mut(DOT_ROOT).flags |= NEW_RANK;
        dot2_rank(ctx, g, st)?;
    } else {
        dot1_rank(ctx, g, st, DOT_ROOT)?;
    }
    // rank.c:535-536: `if (Verbose) fprintf(stderr, "Maxrank = %d, minrank
    // = %d\n", GD_maxrank(g), GD_minrank(g));` — the unported Verbose trace
    // (module docs).
    Ok(())
}

/// `dot1_rank` (rank.c:509-526) — the classic pipeline.  `gi` is the graph
/// being ranked (the root, or a cluster via `collapse_cluster`'s recursive
/// `dot1_rank(subg)`, rank.c:345).
fn dot1_rank(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, gi: GraphIx) -> Result<(), LayoutFailure> {
    edgelabel_ranks(g, st, gi);
    collapse_sets(ctx, g, st, gi, gi)?;
    class1::class1(ctx, g, st, gi);
    let p = minmax_edges(ctx, g, st, gi);
    decomp::decompose(ctx, g, st, gi, 0);
    acyclic::acyclic(ctx, st, gi);
    if minmax_edges2(g, st, gi, p) {
        decomp::decompose(ctx, g, st, gi, 0);
    }
    rank1(ctx, g, st, gi)?;
    expand_ranksets(ctx, g, st, gi)?;
    cleanup1(g, st, gi);
    Ok(())
}

/// `rank1` (rank.c:452-464): run the network simplex on each component.
fn rank1(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, gi: GraphIx) -> Result<(), LayoutFailure> {
    // `if ((s = agget(g, "nslimit1"))) maxiter = scale_clamp(agnnodes(g),
    // atof(s));` — `atof` is `strtod` (0.0 on failure, so a declared-empty
    // value pins maxiter at 0 and `rank2` returns right after
    // `feasible_tree`).
    let maxiter = match g.attr(&st.graph(gi).path, AttrCat::Graph, "nslimit1") {
        Some(s) => {
            let v = crate::common::strconv::c_strtod(s).map_or(0.0, |(v, _)| v);
            scale_clamp(members_of(st, g, gi).len() as i32, v)
        }
        None => i32::MAX,
    };
    let balance = if st.graph(gi).n_cluster == 0 { 1 } else { 0 };
    for c in 0..st.graph(gi).comp.len() {
        let head = st.graph(gi).comp[c];
        st.graph_mut(gi).nlist = head;
        // rank(g, GD_n_cluster(g) == 0 ? 1 : 0, maxiter); // TB balance
        ns::rank(ctx, g, st, gi, balance, maxiter)?;
    }
    Ok(())
}

/// `scale_clamp` (util/gv_math.h:79-92): scale a non-negative integer,
/// clamping to [0, INT_MAX] with C's double arithmetic.
pub(crate) fn scale_clamp(original: i32, scale: f64) -> i32 {
    debug_assert!(original >= 0, "gv_math.h:80 assert(original >= 0)");
    if scale < 0.0 {
        return 0;
    }
    // `if (scale > 1 && original > INT_MAX / scale)` — INT_MAX promotes to
    // double for the division
    if scale > 1.0 && (original as f64) > i32::MAX as f64 / scale {
        return i32::MAX;
    }
    (original as f64 * scale) as i32
}

/// `edgelabel_ranks` (rank.c:170-182): reserve ranks for edge-label virtual
/// nodes by doubling the input edge lengths and halving `GD_ranksep`.
fn edgelabel_ranks(g: &Graph, st: &mut DotState, gi: GraphIx) {
    if (st.graph(gi).has_labels & crate::cgraph::model::has_labels::EDGE_LABEL) != 0 {
        for n in members_of(st, g, gi) {
            for e in graph_out_edges(st, g, gi, n) {
                st.edge[e].minlen *= 2;
            }
        }
        let rs = st.graph(gi).ranksep;
        st.graph_mut(gi).ranksep = (rs + 1) / 2;
    }
}

/// `renewlist` (rank.c:45-53): null out `L`'s entries, recording the
/// non-null ones in `track` — C walks the slots from `size` down to 0
/// (reading the NULL sentinel slot first), so the track order is the
/// reverse of the list; the track feeds cleanup1's free set, whose
/// `edge_ptr_cmp` sort erases the order (see [`cleanup1`]).
fn renewlist(st: &mut DotState, track: Option<&mut Vec<EdgeIx>>, n: VNodeId, inn: bool) {
    let list = if inn { &mut st.node[n].inn } else { &mut st.node[n].out };
    if let Some(track) = track {
        for &e in list.iter().rev() {
            track.push(e);
        }
    }
    list.clear();
}

/// `cleanup1` (rank.c:80-164): tear the rank phase's fast graph down —
/// clear the per-component edge lists, excise the slack nodes, null the
/// `ED_to_virt` back-pointers, and free the component table.
fn cleanup1(g: &Graph, st: &mut DotState, gi: GraphIx) {
    let mut to_free: Vec<EdgeIx> = Vec::new();

    for c in 0..st.graph(gi).comp.len() {
        let head = st.graph(gi).comp[c];
        st.graph_mut(gi).nlist = head;
        let mut prev: Option<VNodeId> = None;
        let mut n = st.graph(gi).nlist;
        while let Some(v) = n {
            let next = st.node[v].next;
            // out edges are owning, so only track their removal
            renewlist(st, None, v, true);
            renewlist(st, Some(&mut to_free), v, false);
            st.node[v].mark = 0; // ND_mark(n) = false
            // If this is a slack node, it exists _only_ in the component
            // lists that we are about to drop (rank.c:95-111).
            if st.node[v].node_type == SLACKNODE {
                match prev {
                    None => {
                        st.graph_mut(gi).comp[c] = next;
                        st.graph_mut(gi).nlist = next;
                    }
                    Some(p) => st.node[p].next = next,
                }
                if let Some(nx) = next {
                    st.node[nx].prev = prev;
                }
                // free_list(ND_in/ND_out) + free(n): the arena entry drops
                // with the DotState (dotinit.rs's cleanup note); the node is
                // unlinked from the comp chain here.
            } else {
                prev = Some(v);
            }
            n = next;
        }
    }

    // rank.c:117-137 — the two `agfstnode`/`agfstout` passes over the
    // model's edges: null any `ED_to_virt` the edge does not own (parallel
    // multiedges share a virtual edge), then collect the ones it does.
    for pass in 0..2 {
        for n in members_of(st, g, gi) {
            for e in graph_out_edges(st, g, gi, n) {
                let owned = match st.edge[e].to_virt {
                    Some(f) => st.edge[f].to_orig == Some(e),
                    None => false,
                };
                if pass == 0 {
                    /* Null out any other references to f to make sure we
                     * don't handle it a second time. For example, parallel
                     * multiedges share a virtual edge. (rank.c:120-123) */
                    if st.edge[e].to_virt.is_some() && !owned {
                        st.edge[e].to_virt = None;
                    }
                } else if owned {
                    to_free.push(st.edge[e].to_virt.unwrap());
                    st.edge[e].to_virt = None;
                }
            }
        }
    }

    // free all the edges we removed (rank.c:139-159).  The free set is
    // sorted by `edge_ptr_cmp` purely so the dedup walk frees each distinct
    // record once (C's own XXX note calls this suboptimal); in the port the
    // "free" is the arena's drop with the DotState, so neither the sort key
    // nor the walk order is observable — see the order_analysis entry for
    // `edge_ptr_cmp`.
    to_free.sort_by(|&a, &b| edge_ptr_cmp(a, b));
    let mut previous: Option<EdgeIx> = None;
    for &current in &to_free {
        if Some(current) != previous {
            // free(previous->base.data); free(previous);
            previous = Some(current);
        }
    }
    // free(previous); LIST_FREE(&to_free) — the drops above.

    // free(GD_comp(g).list); GD_comp(g).list = NULL; GD_comp(g).size = 0;
    st.graph_mut(gi).comp.clear();
}

/// `edge_ptr_cmp` (rank.c:66-78) — "compare two edge pointers".  C sorts by
/// address; the port sorts by arena index (the one stable identity an edge
/// has here).  The consumer is cleanup1's dedup-free walk, whose only
/// effect is which records get freed — order-free in both.
fn edge_ptr_cmp(a: EdgeIx, b: EdgeIx) -> std::cmp::Ordering {
    a.cmp(&b)
}

/// `expand_ranksets` (rank.c:472-507): assign ranks of non-leader nodes,
/// expand the same/min/max rank sets, and set the min/max rank bounds.
fn expand_ranksets(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, gi: GraphIx) -> Result<(), LayoutFailure> {
    let members = members_of(st, g, gi);
    // C's `if ((n = agfstnode(g)))` (rank.c:479) binds n only as an
    // emptiness guard
    if !members.is_empty() {
        let mut minrank = i32::MAX;
        let mut maxrank = -1;
        for &n in &members {
            let leader = uf_find(st, n);
            /* The following works because ND_rank(n) == 0 if n is not in a
             * cluster, and ND_rank(n) = the local rank offset if n is in a
             * cluster. (rank.c:481-483) */
            if leader != n {
                let lr = st.node[leader].rank;
                st.node[n].rank += lr;
            }
            if maxrank < st.node[n].rank {
                maxrank = st.node[n].rank;
            }
            if minrank > st.node[n].rank {
                minrank = st.node[n].rank;
            }
            if st.node[n].ranktype != 0 && st.node[n].ranktype != LEAFSET {
                uf_singleton(st, n);
            }
        }
        st.graph_mut(gi).minrank = minrank;
        st.graph_mut(gi).maxrank = maxrank;
        if gi == DOT_ROOT {
            if st.graph(DOT_ROOT).cl_type == LOCAL {
                for c in st.graph(gi).clusters.clone() {
                    set_minmax(st, g, c);
                }
            } else {
                find_clusters(ctx, g, st, gi)?;
            }
        }
    } else {
        st.graph_mut(gi).minrank = 0;
        st.graph_mut(gi).maxrank = 0;
    }
    Ok(())
}

/// `set_minmax` (rank.c:381-390): offset a (locally ranked) cluster's rank
/// bounds by its leader's rank, recursively.
fn set_minmax(st: &mut DotState, g: &Graph, gi: GraphIx) {
    let leader = st.graph(gi).leader.expect("GD_leader(g) (rank.c:386)");
    let lr = st.node[leader].rank;
    st.graph_mut(gi).minrank += lr;
    st.graph_mut(gi).maxrank += lr;
    for c in st.graph(gi).clusters.clone() {
        set_minmax(st, g, c);
    }
}

/// `find_clusters` (rank.c:371-379): collapse the root's CLUSTER-classified
/// subgraphs (the `clusterrank != local` tail of `expand_ranksets`).
fn find_clusters(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, gi: GraphIx) -> Result<(), LayoutFailure> {
    for i in 0..st.graph(DOT_ROOT).children.len() {
        let subg = st.graph(DOT_ROOT).children[i];
        if st.graph(subg).set_type == CLUSTER {
            collapse_cluster(ctx, g, st, gi, subg)?;
        }
    }
    Ok(())
}

/// `minmax_edges` (rank.c:395-425): reverse any edge leaving the max set or
/// entering the min set, so those ranks stay as intended.  Returns C's
/// `point slen` (`x`, `y`).
// `g` is the model graph; minmax_edges reads only `GD_*`/`ND_*` fields
// (rank.c:396-427), i.e. DotState via `gi` here
fn minmax_edges(ctx: &mut LayoutCtx, _g: &Graph, st: &mut DotState, gi: GraphIx) -> (i32, i32) {
    let mut slen = (0i32, 0i32);
    if st.graph(gi).maxset.is_none() && st.graph(gi).minset.is_none() {
        return slen;
    }
    // (hoisted: the sets are copied out before the mutations below, so no
    // scrutinee temporary holds a borrow across them)
    let minset = st.graph(gi).minset;
    let maxset = st.graph(gi).maxset;
    if let Some(ms) = minset {
        let r = uf_find(st, ms);
        st.graph_mut(gi).minset = Some(r);
    }
    if let Some(ms) = maxset {
        let r = uf_find(st, ms);
        st.graph_mut(gi).maxset = Some(r);
    }

    let maxset = st.graph(gi).maxset;
    if let Some(n) = maxset {
        slen.1 = i32::from(st.node[n].ranktype == SINKRANK);
        // `while ((e = ND_out(n).list[0])) { assert(aghead(e) ==
        // UF_find(aghead(e))); reverse_edge(e); }`
        while let Some(e) = st.node[n].out.first().copied() {
            let h = st.edge[e].head;
            debug_assert_eq!(
                uf_find(st, h),
                h,
                "rank.c:413 assert(aghead(e) == UF_find(aghead(e)))"
            );
            acyclic::reverse_edge(ctx, st, e);
        }
    }
    let minset = st.graph(gi).minset;
    if let Some(n) = minset {
        slen.0 = i32::from(st.node[n].ranktype == SOURCERANK);
        while let Some(e) = st.node[n].inn.first().copied() {
            let t = st.edge[e].tail;
            debug_assert_eq!(
                uf_find(st, t),
                t,
                "rank.c:420 assert(agtail(e) == UF_find(agtail(e)))"
            );
            acyclic::reverse_edge(ctx, st, e);
        }
    }
    slen
}

/// `minmax_edges2` (rank.c:427-450): virtual edges pinning every other
/// source to the min set and every other sink to the max set.  Returns
/// `e != 0` — C's `e` is the LAST edge created, so true iff any were.
fn minmax_edges2(g: &Graph, st: &mut DotState, gi: GraphIx, slen: (i32, i32)) -> bool {
    let mut e: Option<EdgeIx> = None;
    if st.graph(gi).maxset.is_some() || st.graph(gi).minset.is_some() {
        for n in members_of(st, g, gi) {
            if uf_find(st, n) != n {
                continue;
            }
            let maxset = st.graph(gi).maxset;
            if st.node[n].out.is_empty() && maxset.is_some() && Some(n) != maxset {
                let ve = virtual_edge(st, n, maxset.unwrap(), None);
                st.edge[ve].minlen = slen.1;
                st.edge[ve].weight = 0;
                e = Some(ve);
            }
            let minset = st.graph(gi).minset;
            if st.node[n].inn.is_empty() && minset.is_some() && Some(n) != minset {
                let ve = virtual_edge(st, minset.unwrap(), n, None);
                st.edge[ve].minlen = slen.0;
                st.edge[ve].weight = 0;
                e = Some(ve);
            }
        }
    }
    e.is_some()
}

// ---------------------------------------------------------------------------
// the collapse machinery (rank.c:171-384) — the §3.3 mutation, full
// ---------------------------------------------------------------------------

/// `collapse_sets` (rank.c:352-369): execute union commands for "same
/// rank" subgraphs and clusters, walking each graph's direct children in
/// creation order.
fn collapse_sets(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, rg: GraphIx, gi: GraphIx) -> Result<(), LayoutFailure> {
    for i in 0..st.graph(gi).children.len() {
        let subg = st.graph(gi).children[i];
        let c = rank_set_class(g, st, subg);
        if c != 0 {
            if c == CLUSTER && st.graph(DOT_ROOT).cl_type == LOCAL {
                collapse_cluster(ctx, g, st, rg, subg)?;
            } else {
                collapse_rankset(g, st, rg, subg, c);
            }
        } else {
            collapse_sets(ctx, g, st, rg, subg)?;
        }
    }
    Ok(())
}

/// `rank_set_class` (rank.c:224-237): a cluster by name/attribute, else the
/// `rank` attribute's class (`maptoken`), recorded in `GD_set_type`.
fn rank_set_class(g: &Graph, st: &mut DotState, gi: GraphIx) -> u8 {
    if is_a_cluster(st, g, gi) {
        return CLUSTER;
    }
    // `maptoken(agget(g, "rank"), {"same","min","source","max","sink",NULL},
    // {SAMERANK, MINRANK, SOURCERANK, MAXRANK, SINKRANK, 0})`
    let val = match g.attr(&st.graph(gi).path, AttrCat::Graph, "rank") {
        Some("same") => SAMERANK,
        Some("min") => MINRANK,
        Some("source") => SOURCERANK,
        Some("max") => MAXRANK,
        Some("sink") => SINKRANK,
        _ => 0,
    };
    st.graph_mut(gi).set_type = val;
    val
}

/// `is_a_cluster` (utils.c:695-699): the root itself, a "cluster"-prefixed
/// name (`strncasecmp` — ASCII case-insensitive, a shorter name differs),
/// or a true `cluster` attribute.
fn is_a_cluster(st: &DotState, g: &Graph, gi: GraphIx) -> bool {
    if st.is_main_root(gi) {
        return true; // g == g->root
    }
    let name = g.subgraph(&st.graph(gi).path).name.as_bytes();
    if name.len() >= 7 && name[..7].eq_ignore_ascii_case(b"cluster") {
        return true;
    }
    mapbool(g.attr(&st.graph(gi).path, AttrCat::Graph, "cluster").unwrap_or(""))
}

/// `collapse_rankset` (rank.c:186-222): merge the nodes of a min, max, or
/// same rank set.
fn collapse_rankset(g: &Graph, st: &mut DotState, rg: GraphIx, subg: GraphIx, kind: u8) {
    let members = members_of(st, g, subg);
    if let Some(&u) = members.first() {
        st.node[u].ranktype = kind;
        for &v in members.iter().skip(1) {
            uf_union(st, u, v);
            st.node[v].ranktype = st.node[u].ranktype;
        }
        match kind {
            MINRANK | SOURCERANK => {
                let cur = st.graph(rg).minset;
                match cur {
                    None => st.graph_mut(rg).minset = Some(u),
                    Some(ms) => {
                        let r = uf_union(st, ms, u);
                        st.graph_mut(rg).minset = Some(r);
                    }
                }
            }
            MAXRANK | SINKRANK => {
                let cur = st.graph(rg).maxset;
                match cur {
                    None => st.graph_mut(rg).maxset = Some(u),
                    Some(ms) => {
                        let r = uf_union(st, ms, u);
                        st.graph_mut(rg).maxset = Some(r);
                    }
                }
            }
            _ => {}
        }
        match kind {
            SOURCERANK => {
                let ms = st.graph(rg).minset.expect("GD_minset (rank.c:215)");
                st.node[ms].ranktype = kind;
            }
            SINKRANK => {
                let ms = st.graph(rg).maxset.expect("GD_maxset (rank.c:218)");
                st.node[ms].ranktype = kind;
            }
            _ => {}
        }
    }
}

/// `make_new_cluster` (rank.c:239-249): register `subg` as `rg`'s next
/// cluster and return its one-based index (`cno`).
fn make_new_cluster(
    g: &Graph,
    st: &mut DotState,
    rg: GraphIx,
    subg: GraphIx,
    diag: &mut crate::layout::Diagnostics,
) -> i32 {
    st.graph_mut(rg).clusters.push(subg);
    let cno = st.graph(rg).clusters.len() as i32;
    st.graph_mut(rg).n_cluster = cno as usize;
    // rank.c:246 — `do_graph_label(subg)`: the cluster's label record,
    // label_pos and border allowance (wired at T7a)
    state::do_graph_label(g, st, subg, diag);
    cno
}

/// `node_induce` (rank.c:251-279): enforce that a node is in at most one
/// cluster at this level (evicting the rest), then install every root
/// out-edge whose head survived.
fn node_induce(g: &mut Graph, st: &mut DotState, par: GraphIx, gi: GraphIx) {
    let members = members_of(st, g, gi);
    let mut to_delete: Vec<VNodeId> = Vec::new();
    for n in &members {
        if st.node[*n].ranktype != 0 {
            to_delete.push(*n);
            continue; // C's continue skips the ND_clust(n) = NULL
        }
        let n_cluster = st.graph(par).n_cluster;
        let mut i = 1;
        while i < n_cluster {
            if is_member(st, g, st.graph(par).clusters[i - 1], *n) {
                break;
            }
            i += 1;
        }
        if i < n_cluster {
            to_delete.push(*n);
        }
        st.node[*n].clust = None; // ND_clust(n) = NULL
    }
    for id in to_delete {
        delete_node(g, st, gi, id); // agdelete(g, n)
    }

    // loop 2: `agfstout(dot_root(g), n)` — every root out-edge of a member
    // whose head is still a member is installed into the cluster
    // (`agsubedge(g, e, 1)`).
    let members = members_of(st, g, gi);
    for t in members {
        for e in root_out_edges(st, g, t) {
            let h = g.edges[e].head;
            if is_member(st, g, gi, h) {
                install_edge_up(g, st, gi, e);
            }
        }
    }
}

/// `collapse_cluster` (rank.c:333-349).  A cluster collapses once
/// (`GD_parent(subg)` guard); an empty one neither registers nor recurses.
fn collapse_cluster(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, rg: GraphIx, subg: GraphIx) -> Result<(), LayoutFailure> {
    if st.graph(subg).dot_parent.is_some() {
        return Ok(());
    }
    st.graph_mut(subg).dot_parent = Some(rg);
    node_induce(g, st, rg, subg);
    if members_of(st, g, subg).is_empty() {
        return Ok(()); // agfstnode(subg) == NULL
    }
    make_new_cluster(g, st, rg, subg, &mut ctx.diagnostics);
    if st.graph(DOT_ROOT).cl_type == LOCAL {
        dot1_rank(ctx, g, st, subg)?;
        cluster_leader(st, g, subg);
    } else {
        dot_scan_ranks(st, g, subg);
    }
    Ok(())
}

/// `dot_scan_ranks` (rank.c:281-300) — public (`dotprocs.h:39`;
/// `conc.c:145` is the T6 caller).
pub fn dot_scan_ranks(st: &mut DotState, g: &Graph, gi: GraphIx) {
    st.graph_mut(gi).minrank = i32::MAX;
    st.graph_mut(gi).maxrank = -1;
    let mut leader: Option<VNodeId> = None;
    for n in members_of(st, g, gi) {
        if st.graph(gi).maxrank < st.node[n].rank {
            let r = st.node[n].rank;
            st.graph_mut(gi).maxrank = r;
        }
        if st.graph(gi).minrank > st.node[n].rank {
            let r = st.node[n].rank;
            st.graph_mut(gi).minrank = r;
        }
        if leader.is_none() {
            leader = Some(n);
        } else if let Some(l) = leader {
            if st.node[n].rank < st.node[l].rank {
                leader = Some(n);
            }
        }
    }
    st.graph_mut(gi).leader = leader;
}

/// `cluster_leader` (rank.c:302-324).
fn cluster_leader(st: &mut DotState, g: &Graph, clust: GraphIx) {
    // find number of ranks and select a leader
    let mut leader: Option<VNodeId> = None;
    let mut maxrank = 0;
    let mut n = st.graph(clust).nlist;
    while let Some(v) = n {
        if st.node[v].rank == 0 && st.node[v].node_type == NORMAL {
            leader = Some(v);
        }
        if maxrank < st.node[v].rank {
            maxrank = st.node[v].rank;
        }
        n = st.node[v].next;
    }
    debug_assert!(leader.is_some(), "rank.c:316 assert(leader != NULL)");
    st.graph_mut(clust).leader = leader;
    let leader = leader.expect("leader (rank.c:316)");

    for n in members_of(st, g, clust) {
        debug_assert!(
            st.node[n].uf_size <= 1 || n == leader,
            "rank.c:320 assert(ND_UF_size(n) <= 1 || n == leader)"
        );
        uf_union(st, n, leader);
        st.node[n].ranktype = CLUSTER;
    }
}

/// `agdelete(g, n)` (node.c `agdelnode` + apply.c `rec_apply`): drop `n`
/// from `gi` and from every descendant where it is installed.  cgraph
/// hangs an edge's dict links on the (tail|head) subnodes, so the deletion
/// also removes `gi`'s edge images incident to `n`.
fn delete_node(g: &mut Graph, st: &mut DotState, gi: GraphIx, id: VNodeId) {
    let name = g.node(id).name.clone();
    for (d, p) in subtree_paths(st, gi) {
        st.touch_model(d); // the enumeration index (see DotState::touch_model)
        let sub = g.subgraph_mut(&p);
        sub.nodes.remove(&name);
        // T9-C F4: retain through the model so the edge probe index drops
        // with the positions it served (Graph::retain_edges).
        sub.retain_edges(|e| e.tail != id && e.head != id);
    }
}

/// `installedge` (edge.c:160-175) for an existing root edge: walk from
/// `gi` up the real ancestor chain, stopping at the first graph that
/// already contains the edge (`agsubedge(g, e, 1)`).
fn install_edge_up(g: &mut Graph, st: &mut DotState, gi: GraphIx, edge: EdgeIx) {
    let image = g.edges[edge].clone();
    let (tail, head, key) = (image.tail, image.head, image.key.clone());
    let mut cur = gi;
    loop {
        let path = st.graph(cur).path.clone();
        if holds_edge(g, &path, &tail, &head, &key) {
            return;
        }
        st.touch_model(cur); // the enumeration index
        g.subgraph_mut(&path).push_edge(image.clone()); // T9-C F4: keep the probe index current
        match st.graph(cur).parent {
            Some(p) => cur = p,
            None => return,
        }
    }
}

fn holds_edge(g: &Graph, path: &[usize], tail: &VNodeId, head: &VNodeId, key: &str) -> bool {
    g.subgraph(path)
        .edges
        .iter()
        .any(|e| e.tail == *tail && e.head == *head && e.key == key)
}

/// `agcontains(GD_clust(par)[i], n)` — the membership probe.
fn is_member(st: &DotState, g: &Graph, gi: GraphIx, id: VNodeId) -> bool {
    let path = st.graph(gi).path.clone();
    g.subgraph(&path).nodes.contains_key(&g.node(id).name)
}

/// `gi`'s arena index + path, and every descendant's (preorder) —
/// `rec_apply`'s walk.
fn subtree_paths(st: &DotState, gi: GraphIx) -> Vec<(GraphIx, Vec<usize>)> {
    let prefix = st.graph(gi).path.clone();
    let mut out = Vec::new();
    for i in 0..st.graphs.len() {
        let p = &st.graphs[i].path;
        if p.starts_with(&prefix) {
            out.push((i, p.clone()));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// dot2_rank (rank.c:539-1113) — the newrank constraint-graph path
// ---------------------------------------------------------------------------

/// `set_parent` (rank.c:557-562).
fn set_parent(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gsub: GraphIx,
    p: GraphIx,
) {
    st.graph_mut(gsub).dot_parent = Some(p);
    make_new_cluster(g, st, p, gsub, &mut ctx.diagnostics);
    node_induce(g, st, p, gsub);
}

/// `is_empty` (rank.c:564-566).
fn is_empty(st: &DotState, g: &Graph, gi: GraphIx) -> bool {
    members_of(st, g, gi).is_empty()
}

/// `is_a_strong_cluster` (rank.c:568-572).
fn is_a_strong_cluster(g: &Graph, st: &DotState, gi: GraphIx) -> bool {
    mapbool(g.attr(&st.graph(gi).path, AttrCat::Graph, "compact").unwrap_or(""))
}

/// `rankset_kind` (rank.c:574-591).
fn rankset_kind(g: &Graph, st: &DotState, gi: GraphIx) -> u8 {
    if let Some(s) = g.attr(&st.graph(gi).path, AttrCat::Graph, "rank") {
        if !s.is_empty() {
            if s == "min" {
                return MINRANK;
            }
            if s == "source" {
                return SOURCERANK;
            }
            if s == "max" {
                return MAXRANK;
            }
            if s == "sink" {
                return SINKRANK;
            }
            if s == "same" {
                return SAMERANK;
            }
        }
    }
    NORANK
}

/// `find` (rank.c:604-613) — dot2's `ND_set` union-find with C's
/// recursive path compression.  (C recurses; so does the port — chains
/// shrink by one hop per level.)
fn find(st: &mut DotState, n: VNodeId) -> VNodeId {
    let set = st.node[n].set;
    match set {
        Some(s) => {
            if s != n {
                let r = find(st, s);
                st.node[n].set = Some(r);
                r
            } else {
                n
            }
        }
        None => {
            st.node[n].set = Some(n);
            n
        }
    }
}

/// `union_one` (rank.c:615-621).
fn union_one(st: &mut DotState, leader: VNodeId, n: Option<VNodeId>) -> VNodeId {
    match n {
        Some(n) => {
            let f = find(st, n);
            let l = find(st, leader);
            st.node[f].set = Some(l);
            l
        }
        None => leader,
    }
}

/// `union_all` (rank.c:623-634): `leader` stays the first member's set;
/// `union_one`'s results are discarded, as in C.
fn union_all(st: &mut DotState, g: &Graph, gi: GraphIx) -> VNodeId {
    let members = members_of(st, g, gi);
    let leader = find(st, members[0]);
    for &n in members.iter().skip(1) {
        union_one(st, leader, Some(n));
    }
    leader
}

/// `compile_samerank` (rank.c:636-706).
fn compile_samerank(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    ug: GraphIx,
    parent_clust: Option<GraphIx>,
) -> Result<(), LayoutFailure> {
    if is_empty(st, g, ug) {
        return Ok(());
    }
    let clust;
    if is_a_cluster(st, g, ug) {
        clust = Some(ug);
        match parent_clust {
            Some(pc) => {
                let lvl = st.graph(pc).level + 1;
                st.graph_mut(ug).level = lvl;
                set_parent(ctx, g, st, ug, pc);
            }
            None => {
                st.graph_mut(ug).level = 0;
            }
        }
    } else {
        clust = parent_clust;
    }

    // process subgraphs of this subgraph
    for i in 0..st.graph(ug).children.len() {
        let s = st.graph(ug).children[i];
        compile_samerank(ctx, g, st, s, clust)?;
    }

    // process this subgraph as a cluster
    if is_a_cluster(st, g, ug) {
        for n in members_of(st, g, ug) {
            if st.node[n].clust.is_none() {
                st.node[n].clust = Some(ug);
            }
            // #ifdef DEBUG fprintf(stderr, "(%s) %s  %p\n", …) — not
            // compiled in the reference build
        }
    }

    // process this subgraph as a rankset
    match rankset_kind(g, st, ug) {
        SOURCERANK | MINRANK => {
            let leader = union_all(st, g, ug);
            if let Some(c) = clust {
                let mr = st.graph(c).minrep;
                let r = union_one(st, leader, mr);
                st.graph_mut(c).minrep = Some(r);
            }
        }
        SINKRANK | MAXRANK => {
            let leader = union_all(st, g, ug);
            if let Some(c) = clust {
                let mr = st.graph(c).maxrep;
                let r = union_one(st, leader, mr);
                st.graph_mut(c).maxrep = Some(r);
            }
        }
        SAMERANK => {
            let _leader = union_all(st, g, ug);
            // do we need to record these ranksets?
        }
        NORANK => {}
        _ => {
            // unrecognized - warn and do nothing.  C's literal has NO
            // trailing newline.
            let name = g.subgraph(&st.graph(ug).path).name.clone();
            let rank = g.attr(&st.graph(ug).path, AttrCat::Graph, "rank").unwrap_or("");
            ctx.diagnostics
                .record(DiagLevel::Warn, format!("{name} has unrecognized rank={rank}"));
        }
    }

    // a cluster may become degenerate
    if is_a_cluster(st, g, ug) && st.graph(ug).minrep.is_some() {
        if st.graph(ug).minrep == st.graph(ug).maxrep {
            let up = union_all(st, g, ug);
            st.graph_mut(ug).minrep = Some(up);
            st.graph_mut(ug).maxrep = Some(up);
        }
    }
    Ok(())
}

/// `dot_lca` (rank.c:708-717).
fn dot_lca(st: &DotState, mut c0: GraphIx, mut c1: GraphIx) -> GraphIx {
    while c0 != c1 {
        if st.graph(c0).level >= st.graph(c1).level {
            c0 = st.graph(c0).dot_parent.expect("GD_parent(c0) (rank.c:712)");
        } else {
            c1 = st.graph(c1).dot_parent.expect("GD_parent(c1) (rank.c:714)");
        }
    }
    c0
}

/// `is_internal_to_cluster` (rank.c:719-730).
fn is_internal_to_cluster(st: &DotState, t: VNodeId, h: VNodeId) -> bool {
    let ct = st.node[t].clust;
    let ch = st.node[h].clust;
    if ct == ch {
        return true;
    }
    // Both endpoints carry ND_clust (compile_samerank marked every root
    // node), so C's NULL dereference is unreachable here — the
    // unreachable-guard translation.
    let ctp = ct.expect("ND_clust(agtail(e)) (rank.c:726)");
    let chp = ch.expect("ND_clust(aghead(e)) (rank.c:726)");
    let par = dot_lca(st, ctp, chp);
    par == ctp || par == chp
}

/// `makeXnode` (rank.c:733-749): `agnode(Xg, name, 1)` (find-or-create — a
/// colliding name relinks the SAME node, as C does), the elist allocations,
/// and the append to `GD_nlist(Xg)` via the `Last_node` cursor.
fn make_xnode(g: &mut Graph, xst: &mut DotState, name: &str) -> VNodeId {
    let n = g.add_node(&[], name);
    // alloc_elist(4, ND_in(n)); alloc_elist(4, ND_out(n)) — capacity hints
    // (elist_append grows, types.h:261)
    if xst.node.len() <= n {
        debug_assert_eq!(xst.node.len(), n, "Xg arena mirrors Xg's node table");
        xst.node.push(NodeInfo::default());
    }
    match xst.last_node {
        Some(last) => {
            xst.node[n].prev = Some(last);
            xst.node[last].next = Some(n);
        }
        None => {
            xst.node[n].prev = None;
            xst.graph_mut(0).nlist = Some(n); // GD_nlist(G) = n
        }
    }
    xst.last_node = Some(n);
    xst.node[n].next = None;
    n
}

/// `agfindedge(Xg, t, h)` — the model probe.
fn xfind(g: &Graph, t: VNodeId, h: VNodeId) -> Option<EdgeIx> {
    g.find_edge(&[], t, h, None)
}

/// `agedge(Xg, t, h, 0, 1)` with the arena mirroring: every Xg model edge
/// gets an aligned [`EdgeInfo`] at the same index (created here or with the
/// first `New`), so `ED_minlen`/`ED_weight`/`ED_cutvalue` edits line up.
/// `None` = C's NULL edge (strict refusal — unreachable after both
/// `agfindedge` probes in [`strong`]).
fn xedge(g: &mut Graph, xst: &mut DotState, t: VNodeId, h: VNodeId) -> Option<EdgeIx> {
    match g.add_edge(&[], t, h, None) {
        EdgeSlot::Existing(i) => Some(i),
        EdgeSlot::New(i) => {
            debug_assert_eq!(i, xst.edge.len(), "Xg arena mirrors Xg's edge list");
            // C's fresh edge record is zero-filled: ED_minlen/ED_weight 0,
            // ED_tree_index 0 (init_graph's -1 sweep covers every Xg edge
            // before any TREE_EDGE read).
            xst.edge.push(EdgeInfo { tail: t, head: h, ..EdgeInfo::default() });
            Some(i)
        }
        EdgeSlot::Refused => None,
    }
}

/// `agdelete(Xg, e)` inside `reverse_edge2` (rank.c:886): remove the edge
/// image from Xg and drop the aligned arena entry, keeping the mirror
/// invariant (Xg is strict — one edge per ordered pair — so both retains
/// drop exactly the one slot).
fn xdelete_edge(g: &mut Graph, xst: &mut DotState, e: EdgeIx) {
    let (t, h, key) = (g.edges[e].tail, g.edges[e].head, g.edges[e].key.clone());
    g.retain_edges(|x| !(x.tail == t && x.head == h && x.key == key));
    xst.edge.retain(|x| !(x.tail == t && x.head == h));
}

/// `compile_nodes` (rank.c:751-765).
fn compile_nodes(g: &Graph, xg: &mut Graph, st: &mut DotState, xst: &mut DotState) {
    // build variables
    xst.last_node = None; // Last_node = NULL
    // `agfstnode(g)` — the LAYOUT graph's members, not the whole arena: a
    // pack component's `dotLayout(sg)` compiles only its own nodes (the
    // arena keeps every node so NodeIds stay global).
    let members = state::members_of(st, g, DOT_ROOT);
    for &id in &members {
        if find(st, id) == id {
            let name = g.node(id).name.clone();
            let xn = make_xnode(xg, xst, &name);
            st.node[id].rep = Some(xn);
        }
    }
    for &id in &members {
        if st.node[id].rep.is_none() {
            let r = find(st, id);
            let rep = st.node[r].rep;
            st.node[id].rep = rep;
        }
    }
}

/// `merge` (rank.c:767-771).
fn merge(xst: &mut DotState, e: EdgeIx, minlen: i32, weight: i32) {
    xst.edge[e].minlen = xst.edge[e].minlen.max(minlen);
    xst.edge[e].weight += weight;
}

/// `strong` (rank.c:773-782).  rank.c:780's `agerrorf` is the CONTINUE
/// class of design §6.4 — recorded here, layout continues.  `orig` is the
/// original graph's edge (its `ED_minlen`/`ED_weight` feed [`merge`]).
fn strong(
    ctx: &mut LayoutCtx,
    xg: &mut Graph,
    xst: &mut DotState,
    st: &DotState,
    t: VNodeId,
    h: VNodeId,
    orig: EdgeIx,
) -> Result<(), LayoutFailure> {
    let e = match xfind(xg, t, h) {
        Some(e) => Some(e),
        None => match xfind(xg, h, t) {
            Some(e) => Some(e),
            None => xedge(xg, xst, t, h),
        },
    };
    match e {
        Some(e) => {
            let (minlen, weight) = (st.edge[orig].minlen, st.edge[orig].weight);
            merge(xst, e, minlen, weight);
        }
        None => {
            // agerrorf("ranking: failure to create strong constraint edge
            // between nodes %s and %s\n", …) — C's literal including the
            // trailing newline
            let tn = xg.node(t).name.clone();
            let hn = xg.node(h).name.clone();
            ctx.diagnostics.record(
                DiagLevel::Err,
                format!("ranking: failure to create strong constraint edge between nodes {tn} and {hn}\n"),
            );
        }
    }
    Ok(())
}

/// `weak` (rank.c:784-808).  (No `agerr` site in C, so no ctx.)
fn weak(
    xg: &mut Graph,
    xst: &mut DotState,
    st: &DotState,
    t: VNodeId,
    h: VNodeId,
    orig: EdgeIx,
) -> Result<(), LayoutFailure> {
    // `for (e = agfstin(g, t); e; e = agnxtin(g, e))`: merge with an
    // existing weak edge (e, f)
    let mut in_edges: Vec<(VNodeId, EdgeIx)> = (0..xg.edges.len())
        .filter(|&i| xg.edges[i].head == t)
        .map(|i| (xg.edges[i].tail, i))
        .collect();
    in_edges.sort_by_key(|&(tail, i)| (tail, i)); // agnxtin: (tail AGSEQ, edge AGSEQ)
    for (v, _) in in_edges {
        // `if ((f = agfstout(g, v)) && aghead(f) == h) return;`
        let f = xg_first_out(xg, v);
        if let Some(f) = f {
            if xg.edges[f].head == h {
                return Ok(());
            }
        }
    }
    // if (!e) { … } — reached iff the loop completed (always here)
    let name = format!("_weak_{}", xst.weak_id);
    xst.weak_id += 1;
    let v = make_xnode(xg, xst, &name);
    let e = xedge(xg, xst, v, t).expect("agedge(v, t)");
    let f = xedge(xg, xst, v, h).expect("agedge(v, h)");
    xst.edge[e].minlen = xst.edge[e].minlen.max(0); // effectively a nop
    xst.edge[e].weight += st.edge[orig].weight * BACKWARD_PENALTY;
    xst.edge[f].minlen = xst.edge[f].minlen.max(st.edge[orig].minlen);
    xst.edge[f].weight += st.edge[orig].weight;
    Ok(())
}

/// `agfstout(g, v)` over Xg's model: the first out-edge in `(head AGSEQ,
/// edge AGSEQ)` order.
fn xg_first_out(g: &Graph, v: VNodeId) -> Option<EdgeIx> {
    let mut list: Vec<EdgeIx> = (0..g.edges.len()).filter(|&i| g.edges[i].tail == v).collect();
    list.sort_by_key(|&i| (g.edges[i].head, i));
    list.first().copied()
}

/// `compile_edges` (rank.c:810-847).
fn compile_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    xg: &mut Graph,
    xst: &mut DotState,
) -> Result<(), LayoutFailure> {
    // build edge constraints — `agfstnode(g)` over the layout graph
    let members = state::members_of(st, g, DOT_ROOT);
    for &n in &members {
        // C reads Xt once per node and its SWAP (rank.c:836) mutates the
        // local — subsequent edges of the same node see the swapped roles
        // (bug-for-bug, see the module docs).
        let mut xt = st.node[n].rep.expect("ND_rep(n) (rank.c:819)");
        for e in root_out_edges(st, g, n) {
            if nonconstraint_edge(g, e) {
                continue;
            }
            let head = g.edges[e].head;
            let head_set = find(st, head);
            let mut xh = st.node[head_set].rep.expect("ND_rep(find(aghead(e)))");
            if xt == xh {
                continue;
            }

            let tc = st.node[g.edges[e].tail].clust;
            let hc = st.node[head].clust;

                    if is_internal_to_cluster(st, g.edges[e].tail, head) {
                let clust_tail = st.node[g.edges[e].tail].clust;
                let clust_head = st.node[head].clust;
                // determine if graph requires reversed edge (C's NULL
                // `GD_maxrep`/`GD_minrep` compares false against a set
                // member)
                let et = g.edges[e].tail;
                let tail_rep = find(st, et);
                let head_rep = find(st, head);
                let reversed = clust_tail.is_some_and(|c| Some(tail_rep) == st.graph(c).maxrep)
                    || clust_head.is_some_and(|c| Some(head_rep) == st.graph(c).minrep);
                if reversed {
                    std::mem::swap(&mut xt, &mut xh);
                }
                strong(ctx, xg, xst, st, xt, xh, e)?;
            } else {
                let strongish = tc.is_some_and(|c| is_a_strong_cluster(g, st, c))
                    || hc.is_some_and(|c| is_a_strong_cluster(g, st, c));
                if strongish {
                    weak(xg, xst, st, xt, xh, e)?;
                } else {
                    strong(ctx, xg, xst, st, xt, xh, e)?;
                }
            }
        }
    }
    Ok(())
}

/// `compile_clusters` (rank.c:849-876).  `top`/`bot` pass by value like C's
/// parameters (a created sentinel propagates *down* only).
fn compile_clusters(
    g: &Graph,
    xg: &mut Graph,
    xst: &mut DotState,
    st: &mut DotState,
    gi: GraphIx,
    mut top: Option<VNodeId>,
    mut bot: Option<VNodeId>,
) -> Result<(), LayoutFailure> {
    if is_a_cluster(st, g, gi) && is_a_strong_cluster(g, st, gi) {
        for n in members_of(st, g, gi) {
            let has_in = graph_in_edges(st, g, gi, n).is_empty();
            if !has_in {
                let nset = find(st, n);
                let rep = st.node[nset].rep.expect("ND_rep(find(n))");
                if top.is_none() {
                    top = Some(make_xnode(xg, xst, TOPNODE));
                }
                xedge(xg, xst, top.unwrap(), rep);
            }
            if graph_out_edges(st, g, gi, n).is_empty() {
                let nset = find(st, n);
                let rep = st.node[nset].rep.expect("ND_rep(find(n))");
                if bot.is_none() {
                    bot = Some(make_xnode(xg, xst, BOTNODE));
                }
                xedge(xg, xst, rep, bot.unwrap());
            }
        }
        if let (Some(t), Some(b)) = (top, bot) {
            let e = xedge(xg, xst, t, b).expect("agedge(top, bot)");
            merge(xst, e, 0, STRONG_CLUSTER_WEIGHT);
        }
    }
    for i in 0..st.graph(gi).children.len() {
        let sub = st.graph(gi).children[i];
        compile_clusters(g, xg, xst, st, sub, top, bot)?;
    }
    Ok(())
}

/// `agfstin(g, n)` for the graph at `gi` — non-emptiness only is consumed.
/// The T3 wave carried its own transcription of the walk; it is the shared
/// [`state::graph_in_edges`] verbatim (same body, same order), so it reads
/// the one index.
fn graph_in_edges(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
    state::graph_in_edges(st, g, gi, n)
}

/// `reverse_edge2` (rank.c:878-887).
fn reverse_edge2(xg: &mut Graph, xst: &mut DotState, e: EdgeIx) {
    let (h, t) = (xst.edge[e].head, xst.edge[e].tail);
    let rev = match xfind(xg, h, t) {
        Some(rev) => Some(rev),
        None => xedge(xg, xst, h, t),
    };
    if let Some(rev) = rev {
        let (minlen, weight) = (xst.edge[e].minlen, xst.edge[e].weight);
        merge(xst, rev, minlen, weight);
    }
    xdelete_edge(xg, xst, e); // agdelete(g, e)
}

/// `dfs` (rank.c:889-909) over Xg.  C captures `f = agnxtout(g, e)` before
/// the possible `reverse_edge2`; the port snapshots the out-edges per node
/// and re-resolves each live index (deleted edges are gone from both walks,
/// and `reverse_edge2`'s new edges are in-edges of `v`, never out-edges).
fn dfs(xg: &mut Graph, xst: &mut DotState, v: VNodeId) {
    if xst.node[v].mark != 0 {
        return;
    }
    xst.node[v].mark = 1; // ND_mark(v) = true
    xst.node[v].onstack = true;
    let mut out: Vec<(VNodeId, usize)> = xg
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.tail == v)
        .map(|(i, e)| (e.head, i))
        .collect();
    out.sort_unstable(); // agfstout: (head AGSEQ, edge AGSEQ)
    for (h, _) in out {
        let Some(e) = xfind(xg, v, h) else {
            continue; // deleted by an earlier reverse_edge2 this level
        };
        let w = xst.edge[e].head;
        if xst.node[w].onstack {
            reverse_edge2(xg, xst, e);
        } else {
            if xst.node[w].mark == 0 {
                dfs(xg, xst, w);
            }
        }
    }
    xst.node[v].onstack = false;
}

/// `break_cycles` (rank.c:911-921).
fn break_cycles(xg: &mut Graph, xst: &mut DotState) {
    for i in 0..xst.node.len() {
        xst.node[i].mark = 0;
        xst.node[i].onstack = false;
    }
    for n in 0..xst.node.len() {
        dfs(xg, xst, n);
    }
}

/// `dfscc` (rank.c:1016-1026).  No edge mutates during this walk; the
/// snapshots are C's `agfstout`/`agfstin` orders.
fn dfscc(g: &Graph, xst: &mut DotState, n: VNodeId, cc: i32) {
    if xst.node[n].hops == 0 {
        xst.node[n].hops = cc;
        let mut out: Vec<VNodeId> = (0..g.edges.len())
            .filter(|&i| g.edges[i].tail == n)
            .map(|i| g.edges[i].head)
            .collect();
        out.sort_unstable();
        for w in out {
            dfscc(g, xst, w, cc);
        }
        let mut inn: Vec<VNodeId> = (0..g.edges.len())
            .filter(|&i| g.edges[i].head == n)
            .map(|i| g.edges[i].tail)
            .collect();
        inn.sort_unstable();
        for w in inn {
            dfscc(g, xst, w, cc);
        }
    }
}

/// `connect_components` (rank.c:1028-1049).
fn connect_components(g: &mut Graph, xst: &mut DotState) -> i32 {
    let mut cc = 0;

    for n in 0..xst.node.len() {
        xst.node[n].hops = 0;
    }
    let mut n = 0usize;
    while n < xst.node.len() {
        if xst.node[n].hops == 0 {
            cc += 1;
            dfscc(g, xst, n, cc);
        }
        n += 1;
    }
    if cc > 1 {
        let root = make_xnode(g, xst, ROOT);
        let mut ncc = 1;
        // C's agfstnode walk reaches the just-created root too (its record
        // is zero-filled, ND_comp == 0 ≠ ncc, so it is skipped).
        let mut n = 0usize;
        while n < xst.node.len() {
            if xst.node[n].hops == ncc {
                xedge(g, xst, root, n);
                ncc += 1;
            }
            n += 1;
        }
    }
    cc
}

/// `add_fast_edges` (rank.c:1051-1061): `elist_append` every model edge
/// into the fast lists, per tail in `agfstnode`/`agfstout` order.  The
/// per-tail lists come from one total sort over `root_out_edges`' key
/// (Xg's own model — a local bucket here because Xg's state index would go
/// stale across `xdelete_edge`, and the shared index is keyed to the main
/// model's state; see the pairing note at [`state`]'s shared walks).
fn add_fast_edges(g: &Graph, xst: &mut DotState) {
    let mut order: Vec<EdgeIx> = (0..g.edges.len()).collect();
    order.sort_unstable_by_key(|&i| (g.edges[i].tail, g.edges[i].head, i));
    let mut cursor = 0usize;
    for n in 0..xst.node.len() {
        while cursor < order.len() && g.edges[order[cursor]].tail == n {
            let i = order[cursor];
            let h = g.edges[i].head;
            xst.node[n].out.push(i);
            xst.node[h].inn.push(i);
            cursor += 1;
        }
    }
}

/// `readout_levels` (rank.c:960-1014): store the node ranks in the original
/// graph, set the rank bounds in graph and clusters, free the added data
/// structures.
fn readout_levels(st: &mut DotState, g: &Graph, xst: &DotState, ncc: i32) {
    st.graph_mut(DOT_ROOT).minrank = i32::MAX;
    st.graph_mut(DOT_ROOT).maxrank = -1;
    let mut minrk: Option<Vec<i32>> = None;
    let mut do_root = 0;
    if ncc > 1 {
        let mut v = vec![0i32; ncc as usize + 1];
        for i in 1..=ncc as usize {
            v[i] = i32::MAX;
        }
        minrk = Some(v);
    }
    let members = state::members_of(st, g, DOT_ROOT);
    for &id in &members {
        let leader = find(st, id);
        let xn = st.node[leader].rep.expect("ND_rep(find(n)) (rank.c:976)");
        st.node[id].rank = xst.node[xn].rank;
        if st.graph(DOT_ROOT).maxrank < st.node[id].rank {
            let r = st.node[id].rank;
            st.graph_mut(DOT_ROOT).maxrank = r;
        }
        if st.graph(DOT_ROOT).minrank > st.node[id].rank {
            let r = st.node[id].rank;
            st.graph_mut(DOT_ROOT).minrank = r;
        }
        if let Some(mr) = &mut minrk {
            st.node[id].hops = xst.node[xn].hops; // ND_comp(n) = ND_comp(xn)
            let c = st.node[id].hops as usize;
            let r = st.node[id].rank;
            mr[c] = mr[c].min(r);
        }
    }
    if let Some(mr) = &minrk {
        for &id in &members {
            st.node[id].rank -= mr[st.node[id].hops as usize];
        }
        /* Non-uniform shifting, so recompute maxrank/minrank of root graph */
        do_root = 1;
    } else if st.graph(DOT_ROOT).minrank > 0 {
        /* should never happen */
        let delta = st.graph(DOT_ROOT).minrank;
        for &id in &members {
            st.node[id].rank -= delta;
        }
        let (mut minr, mut maxr) = (st.graph(DOT_ROOT).minrank, st.graph(DOT_ROOT).maxrank);
        minr -= delta;
        maxr -= delta;
        st.graph_mut(DOT_ROOT).minrank = minr;
        st.graph_mut(DOT_ROOT).maxrank = maxr;
    }

    set_min_max(st, g, DOT_ROOT, do_root);

    /* release fastgraph memory from Xg (rank.c:1003-1007): free_list of the
     * Xg elists and the ND_alg level records — the port's arenas drop with
     * `xst`/`xg`; nothing to free here. */
}

/// `setMinMax` (rank.c:927-952).  Only called with the root graph or a
/// cluster (both guaranteed to contain nodes, so `leader` is set — C's own
/// comment).
fn set_min_max(st: &mut DotState, g: &Graph, gi: GraphIx, do_root: i32) {
    /* Do child clusters */
    for c in st.graph(gi).clusters.clone() {
        set_min_max(st, g, c, 0);
    }

    if st.graph(gi).dot_parent.is_none() && do_root == 0 {
        // root graph
        return;
    }

    st.graph_mut(gi).minrank = i32::MAX;
    st.graph_mut(gi).maxrank = -1;
    let mut leader: Option<VNodeId> = None;
    for n in members_of(st, g, gi) {
        let v = st.node[n].rank;
        if st.graph(gi).maxrank < v {
            st.graph_mut(gi).maxrank = v;
        }
        if st.graph(gi).minrank > v {
            let minr = v;
            st.graph_mut(gi).minrank = minr;
            leader = Some(n);
        }
    }
    st.graph_mut(gi).leader = leader;
}

/// `dot2_rank` (rank.c:1077-1113).
fn dot2_rank(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState) -> Result<(), LayoutFailure> {
    // `Xg = agopen("level assignment constraints", Agstrictdirected, 0);`
    // + agbindrec + agpushdisc(&mydisc, infosizes) (rank.c:1084-1086,
    // :1063-1075): the disc binds fresh records to every Xg object
    // (`my_init_graph`/`my_init_node`/`my_init_edge` are agbindrec calls
    // only) — the port's `xg`/`xst` pair is that binding.
    let mut xg = Graph::new(GraphKind::Digraph, "level assignment constraints", true);
    let mut xst = DotState::new();
    xst.graphs.push(state::GraphInfo::default());
    xst.last_node = None;

    edgelabel_ranks(g, st, DOT_ROOT);

    // `if ((s = agget(g, "nslimit1"))) maxiter = scale_clamp(agnnodes(g),
    // atof(s)); else maxiter = INT_MAX;`
    let maxiter = match g.attr(&[], AttrCat::Graph, "nslimit1") {
        Some(s) => {
            let v = crate::common::strconv::c_strtod(s).map_or(0.0, |(v, _)| v);
            scale_clamp(members_of(st, g, DOT_ROOT).len() as i32, v)
        }
        None => i32::MAX,
    };

    compile_samerank(ctx, g, st, DOT_ROOT, None)?;
    compile_nodes(g, &mut xg, st, &mut xst);
    compile_edges(ctx, g, st, &mut xg, &mut xst)?;
    compile_clusters(g, &mut xg, &mut xst, st, DOT_ROOT, None, None)?;
    break_cycles(&mut xg, &mut xst);
    let ncc = connect_components(&mut xg, &mut xst);
    add_fast_edges(&xg, &mut xst);

    // `if ((s = agget(g, "searchsize"))) ssize = atoi(s); else ssize = -1;`
    // (the -1 sends `rank2` to its SEARCHSIZE default)
    let ssize = match g.attr(&[], AttrCat::Graph, "searchsize") {
        Some(s) => crate::common::shape::text::c_atoi(s),
        None => -1,
    };
    // rank2(Xg, 1, maxiter, ssize) — balance 1 ensures minrank = 0
    ns::rank2(ctx, &xg, &mut xst, 0, 1, maxiter, ssize)?;
    readout_levels(st, g, &xst, ncc);
    // `#ifdef DEBUG fprintf(stderr, "Xg %d nodes %d edges\n", …)` — not
    // compiled.  `agclose(Xg)` — the xg/xst drops.
    Ok(())
}
