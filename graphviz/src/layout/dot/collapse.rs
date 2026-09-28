//! The rank phase's structure mutation — M0's canon replication
//! (`cgraph::write`'s `Structure` block, write.rs:205-569) moved engine-side
//! (design §3.3): `dot1_rank` reduced to its canon-visible slice,
//! `collapse_sets` + `mark_clusters`' rankset eviction.
//!
//! # What changed moving here
//!
//! * **The mutations are physical.**  M0 kept a *virtual* graph table next to
//!   the writer (membership bools, per-graph root-edge index sets) because
//!   the writer is engine-blind and the model was never mutated; with
//!   `Prefix::DotRank` gone the writer reads the model itself, so the
//!   eviction (`agdelete`) and the induction (`agsubedge`) now edit the model
//!   — node removal from the subgraph `nodes` dict (and every descendant
//!   holding the node, `apply.c rec_apply`), incident-edge removal from the
//!   same graphs' edge lists, and edge-image installation walking up to the
//!   first graph that already holds the edge.  The root graph is never
//!   mutated (only clusters lose members), so the writer's root-edge table —
//!   its `EdgeId` keying — is stable.  Byte-identity obligation: the walks,
//!   conditions and order below are M0's, oracle-proven by the 87/87 canon
//!   gate.
//! * **The rank-set marks land on the real `ND_ranktype`** —
//!   [`NodeInfo::ranktype`](crate::layout::dot::state::NodeInfo::ranktype) —
//!   instead of a private table; `class1`/`class2` read the same field
//!   (cluster.c:307-309, class2.c:127).
//! * **The cluster registration lands on `GD_clust`** —
//!   `GraphInfo::clusters`/`n_cluster` — where `class2`'s `build_skeleton`
//!   walk (class2.c:164-165) reads it.
//!
//! # Scope (controller pre-ruling T2-R3)
//!
//! `CL_type` stays M0-envelope: `collapse_cluster` always takes the
//! `CLUSTER == LOCAL` branch (input.c:699's default).  T3's `rank.rs`
//! supersedes this module — full `collapse_sets`/`CL_type` plus `dot2_rank`
//! (`newrank`), with `node_induce`/`make_new_cluster`/`cluster_leader` at
//! their rank.c homes.  Nothing wired here survives T3 except the byte
//! behavior.  The reduced `mark_clusters` here does not carry cluster.c's
//! `agwarningf` (`%s was already in a rankset…`, cluster.c:318-320): M0's
//! envelope never printed it either (DEV-005's stderr subset); cluster.rs's
//! full 1:1 port does.
//!
//! The mutation runs on the model *before* any render; the canonical writer
//! then reads the mutated tree (`-Tcanon`'s 5 cluster corpus files move their
//! induced edges exactly as M0's virtual prefix did).

use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::layout::dot::state::{DotState, GraphIx, MAXRANK, MINRANK, SAMERANK, SINKRANK,
    SOURCERANK};

/// `rank_set_class`'s classification (write.rs's `Class` enum flattened):
/// `0` is `Plain`, [`SAMERANK`]..=[`SINKRANK`] are the rank sets, and
/// [`CLASS_CLUSTER`] marks a cluster.
const CLASS_CLUSTER: u8 = 8;

/// The mutation's working tables.  Registration (`GraphInfo::clusters`) and
/// the rank marks (`NodeInfo::ranktype`) live on [`DotState`]; what stays
/// private is the bookkeeping M0 kept private: the collapsed flags, the
/// per-graph *direct* rank-set marks (`local_ranktype`), and the root-edge
/// identity lookups.
struct Collapse<'a> {
    root: &'a mut Graph,
    /// root out-edges per tail node, in `(head AGSEQ, edge AGSEQ)` order —
    /// `agfstout(root, n)`'s walk order (`agedgeseqcmpf`, edge.c:388)
    root_out: Vec<Vec<usize>>,
    /// `ND_ranktype(n)` marks made so far (write.rs's `ranktype` table; the
    /// same values mirror onto
    /// [`crate::layout::dot::state::NodeInfo::ranktype`] for the later
    /// phases)
    ranktype: Vec<u8>,
    /// per-graph (preorder-indexed) marks made by this graph's *direct*
    /// rank-set children (`collapse_sets(rg=g, g)`); only these evict `g`'s
    /// registered clusters in the eviction pass (see `mark_clusters`)
    local_ranktype: Vec<Vec<u8>>,
    /// the cluster each graph has collapsed as (`rank.c:336`'s
    /// `GD_parent(subg) != NULL` guard — one collapse per cluster)
    collapsed: Vec<bool>,
}

/// `dot1_rank` (rank.c:509-522) reduced to its structural mutations: the
/// collapse walk, then the eviction pass.  (C's other steps —
/// `edgelabel_ranks`, `class1`, `minmax_edges`, `decompose`, `acyclic`,
/// `rank1`, `expand_ranksets`, `cleanup1` — work on the fast graph and never
/// touch cgraph objects; M0's corpus-wide verification is what bounds this
/// slice.)
pub fn dot1_rank(g: &mut Graph, st: &mut DotState) {
    let node_len = g.iter_nodes().count();
    let n_graphs = st.graphs.len();

    let mut root_out: Vec<Vec<usize>> = vec![Vec::new(); node_len];
    for (i, e) in g.edges.iter().enumerate() {
        root_out[e.tail].push(i);
    }
    for list in root_out.iter_mut() {
        list.sort_by_key(|i| (g.edges[*i].head, *i));
    }

    let mut c = Collapse {
        root: g,
        root_out,
        ranktype: vec![0; node_len],
        local_ranktype: (0..n_graphs).map(|_| vec![0; node_len]).collect(),
        collapsed: vec![false; n_graphs],
    };
    let root = crate::layout::dot::state::DOT_ROOT;
    c.collapse_sets(st, root, root);
    c.mark_clusters(st, root);
}

impl<'a> Collapse<'a> {
    /// `collapse_sets` (rank.c:352-368): classify each direct child, in
    /// creation order.
    fn collapse_sets(&mut self, st: &mut DotState, rg: GraphIx, g: GraphIx) {
        for i in 0..st.graph(g).children.len() {
            let child = st.graph(g).children[i];
            match self.rank_set_class(st, child) {
                CLASS_CLUSTER => self.collapse_cluster(st, rg, child),
                0 => self.collapse_sets(st, rg, child),
                kind => self.collapse_rankset(st, rg, child, kind),
            }
        }
    }

    /// `rank_set_class` (rank.c:224-237) with `is_a_cluster`
    /// (utils.c:695-699): a name starting with "cluster" (ASCII
    /// case-insensitive) or a true `cluster` attribute makes a cluster;
    /// otherwise the `rank` attribute names the rank set.
    fn rank_set_class(&self, st: &DotState, g: GraphIx) -> u8 {
        let path = st.graph(g).path.clone();
        let graph = self.root.subgraph(&path);
        // `agnameof` of an anonymous (compiler-local) graph is absent for the
        // writer's `is_anonymous` treatment, so it cannot start with
        // "cluster"
        let is_cluster_named = !graph.is_anonymous()
            && graph.name.len() >= 7
            && graph.name.as_bytes()[..7].eq_ignore_ascii_case(b"cluster");
        if is_cluster_named {
            return CLASS_CLUSTER;
        }
        // is_a_cluster: mapbool(agget(g, "cluster"))
        if self
            .root
            .attr(&path, AttrCat::Graph, "cluster")
            .is_some_and(mapbool)
        {
            return CLASS_CLUSTER;
        }
        let rank = self
            .root
            .attr(&path, AttrCat::Graph, "rank")
            .unwrap_or_default();
        match rank {
            "same" => SAMERANK,
            "min" => MINRANK,
            "source" => SOURCERANK,
            "max" => MAXRANK,
            "sink" => SINKRANK,
            _ => 0,
        }
    }

    /// `collapse_cluster` (rank.c:335-355).  A cluster collapses once; an
    /// empty one neither registers (`make_new_cluster`) nor recurses, so its
    /// own subgraphs are never collapsed either.
    fn collapse_cluster(&mut self, st: &mut DotState, rg: GraphIx, subg: GraphIx) {
        if self.collapsed[subg] {
            return;
        }
        self.collapsed[subg] = true;
        self.node_induce(st, rg, subg);
        if !self.has_members(st, subg) {
            return; // agfstnode(subg) == NULL
        }
        // make_new_cluster (rank.c:239-249): register and count
        st.graph_mut(rg).clusters.push(subg);
        let n = st.graph(rg).clusters.len();
        st.graph_mut(rg).n_cluster = n;
        // deferred: make_new_cluster's `do_graph_label(subg)` (rank.c:246;
        // input.c:711) — T7a, like graph_init's graph-label deferral
        // CL_type == LOCAL, the default (input.c:699): recurse into subg
        self.collapse_sets(st, subg, subg);
        self.mark_clusters(st, subg);
        // cluster_leader(subg): union-find bookkeeping only (rank.c, T3)
    }

    /// `collapse_rankset` (rank.c:186-223): mark the members' rank type.
    /// The minset/maxset bookkeeping has no structural effect.
    fn collapse_rankset(&mut self, st: &mut DotState, rg: GraphIx, subg: GraphIx, kind: u8) {
        let path = st.graph(subg).path.clone();
        let members: Vec<NodeId> = self
            .root
            .subgraph(&path)
            .nodes
            .iter()
            .map(|(_, id)| *id)
            .collect();
        for id in members {
            self.ranktype[id] = kind;
            st.node[id].ranktype = kind;
            self.local_ranktype[rg][id] = kind;
        }
    }

    /// `node_induce` (rank.c:251-284).
    fn node_induce(&mut self, st: &mut DotState, par: GraphIx, g: GraphIx) {
        // loop 1: a node lives in at most one cluster per level — evict
        // members carrying a rank-set rank type, or already belonging to a
        // cluster registered in `par`.  `agdelete` cascades to the cluster's
        // descendants (apply.c rec_apply).
        let evict: Vec<NodeId> = self
            .members(st, g)
            .into_iter()
            .filter(|id| {
                self.ranktype[*id] != 0
                    || st.graph(par)
                        .clusters
                        .iter()
                        .any(|c| self.is_member(st, *c, *id))
            })
            .collect();
        for id in evict {
            self.delete_node(st, g, id);
        }

        // loop 2: every root out-edge of a member whose head is still a
        // member is installed into the cluster (`agsubedge(g, e, 1)`, which
        // walks `installedge` up to the first graph that has the edge).
        let members = self.members(st, g);
        for tail in members {
            for e in self.root_out[tail].clone() {
                let head = self.root.edges[e].head;
                if self.is_member(st, g, head) {
                    self.install_edge_up(st, g, e);
                }
            }
        }
    }

    /// `installedge` (edge.c:160-175) for an existing root edge: walk from
    /// `g` up the real ancestor chain, stopping at the first graph that
    /// already contains it.
    fn install_edge_up(&mut self, st: &mut DotState, g: GraphIx, edge: usize) {
        let image = self.root.edges[edge].clone();
        let (tail, head, key) = (image.tail, image.head, image.key.clone());
        let mut cur = g;
        loop {
            let path = st.graph(cur).path.clone();
            if self.holds_edge(&path, &tail, &head, &key) {
                return;
            }
            self.root.subgraph_mut(&path).edges.push(image.clone());
            match st.graph(cur).parent {
                Some(p) => cur = p,
                None => return,
            }
        }
    }

    fn holds_edge(&self, path: &[usize], tail: &NodeId, head: &NodeId, key: &str) -> bool {
        self.root.subgraph(path).edges.iter().any(|e| {
            e.tail == *tail && e.head == *head && e.key == key
        })
    }

    /// `mark_clusters` (cluster.c:299-336), reduced to its structural
    /// effect: a member of an already-collapsed cluster carrying a *rank-set*
    /// rank type is evicted from it (cluster.c:317-321).  Empirically
    /// (oracle probes, KW91) only rank sets that are siblings of the
    /// collapsed cluster at the same walk level evict — rank sets nested
    /// inside a *descendant* cluster never do — so the eviction reads this
    /// graph's own marks (`local_ranktype`), not the global node marks.
    fn mark_clusters(&mut self, st: &mut DotState, g: GraphIx) {
        for c in st.graph(g).clusters.clone() {
            let evict: Vec<NodeId> = self
                .members(st, c)
                .into_iter()
                .filter(|id| {
                    (SAMERANK..=SINKRANK).contains(&self.local_ranktype[g][*id])
                })
                .collect();
            for id in evict {
                self.delete_node(st, c, id);
            }
        }
    }

    /// `agdelete(g, n)` (node.c `agdelnode` + apply.c `rec_apply`): drop `n`
    /// from `g` and from every descendant of `g` where it is installed.
    /// cgraph hangs an edge's dict links on the (tail|head) subnodes, so the
    /// deletion also makes `g`'s edges incident to `n` unreachable — the
    /// port removes those edge images from the same graphs' edge lists.
    fn delete_node(&mut self, st: &mut DotState, g: GraphIx, id: NodeId) {
        let name = self.root.node(id).name.clone();
        for p in self.subtree_paths(st, g) {
            let sub = self.root.subgraph_mut(&p);
            sub.nodes.remove(&name);
            sub.edges.retain(|e| e.tail != id && e.head != id);
        }
    }

    // -- model queries -------------------------------------------------------

    /// The members of `g` in creation order — M0's `member_ids()` (index
    /// order over the membership bitmap) re-derived from the live dict.
    /// `contains_key` is the non-reordering lookup: the dict's iteration
    /// order is never disturbed (the writer reads it after the mutation).
    fn members(&self, st: &DotState, g: GraphIx) -> Vec<NodeId> {
        let path = st.graph(g).path.clone();
        let sub = self.root.subgraph(&path);
        (0..self.n_real())
            .filter(|id| sub.nodes.contains_key(&self.root.node(*id).name))
            .collect()
    }

    fn is_member(&self, st: &DotState, g: GraphIx, id: NodeId) -> bool {
        let path = st.graph(g).path.clone();
        self.root
            .subgraph(&path)
            .nodes
            .contains_key(&self.root.node(id).name)
    }

    fn has_members(&self, st: &DotState, g: GraphIx) -> bool {
        let path = st.graph(g).path.clone();
        !self.root.subgraph(&path).nodes.is_empty()
    }

    fn n_real(&self) -> usize {
        self.ranktype.len()
    }

    /// `g`'s path and every descendant path (preorder) — `rec_apply`'s walk.
    fn subtree_paths(&self, st: &DotState, g: GraphIx) -> Vec<Vec<usize>> {
        let prefix = st.graph(g).path.clone();
        let mut out = Vec::new();
        for i in 0..st.graphs.len() {
            let p = &st.graphs[i].path;
            if p.starts_with(&prefix) {
                out.push(p.clone());
            }
        }
        out
    }
}

/// `mapbool` (utils.c:325-340): `false`/`no` → false, `true`/`yes` → true,
/// `atoi(p) != 0` **only when the first char is a digit**, else the default
/// (false).  So `"-1"` and `" 1"` are not true.
fn mapbool(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s.eq_ignore_ascii_case("false") || s.eq_ignore_ascii_case("no") {
        return false;
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("yes") {
        return true;
    }
    if s.as_bytes()[0].is_ascii_digit() {
        let digits = &s[..s.bytes().take_while(u8::is_ascii_digit).count()];
        // an all-digit prefix too long for i64 is nonzero in C's atoi
        return digits.parse::<i64>().map(|v| v != 0).unwrap_or(true);
    }
    false
}
