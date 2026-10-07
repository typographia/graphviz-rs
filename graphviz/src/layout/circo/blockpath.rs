//! The block layout (blockpath.c, 643 lines): `block_graph`'s induced edge
//! set (:372-384), `remove_pair_edges`' skeleton construction (:182-222 —
//! the clone/xclone pair, the degree list under glibc qsort, the
//! count-once pair matching), the spanning forest (:344-369) and longest
//! path (:263-318) with the four-slot measure_distance protocol (:224-260),
//! `place_residual_nodes`' neighbor-anchored insertion (:510-566), the
//! crossing reduction (:386-492) and the circle geometry (:588-628).
//!
//! Order carriers pinned by the joint spec (`BlockInduceAndClone`,
//! `PairEdgeRemovalLoop`, `DegreeListOrder`, `PairEdgeCountAndFill`,
//! `SpanningForestAndLongestPath`, `ResidualPlacement`, `CrossingReduction`,
//! `CircleGeometry`):
//! * the xclone's edges are created in the block's per-tail walk order
//!   (`clone_graph`'s second loop); `DEGREE` starts at the cloned valency.
//! * blocks with < 4 members never enter the removal loop (`counter <
//!   nodeCount - 3`).
//! * the degree list re-sorts after EVERY round — the glibc-qsort tie
//!   permutation is load-bearing on every iteration
//!   ([`crate::common::glibc_qsort`], the patchwork ruling 1a contract).
//! * `(uintptr_t)n1 < (uintptr_t)n2` is the symmetric count-once guard —
//!   edge_cnt and the single skeleton delete are address-order INDEPENDENT
//!   (controller ruling 3); the port counts once per unordered pair with a
//!   deterministic order of its own.
//! * every fill edge is created on the xclone ONLY — the returned skeleton
//!   lacks them (the spanning stage may see a forest, its own header says
//!   so, blockpath.c:341).
//! * `insertNodelist` removes curnode FIRST and reinserts only when the
//!   neighbor is found — a miss leaves the node OUT (the pinned gap).
//! * crossing moves keep STRICT improvements only; at most CROSS_ITER = 10
//!   rounds.
//! * the geometry's operand orders: `(double)N * (min_dist + largest) /
//!   (2 * M_PI)` and `k * (2.0 * M_PI / (double)N)` — division first.

use super::blocktree::Block;
use super::{CompView, Derived, PATH_F, VISITED_F, NEIGHBOR_F};
use crate::common::glibc_qsort;
use crate::layout::twopi::init::Tables;

/// CROSS_ITER (blockpath.c:433).
const CROSS_ITER: i32 = 10;

/// The per-node sorted adjacency view of ONE edge set (the block
/// subgraph's, the skeleton's or the spanning tree's) — `agfstout`/
/// `agfstin`/`agfstedge` over that subgraph's dicts, `(AGSEQ(other),
/// AGSEQ(edge))` order per dict (edge.c:388-402), `agfstedge` = out then
/// in (edge.c:89-115; no self-loops exist in the derived family).
pub(crate) struct ScopeAdj {
    /// `out[dn]` — `(edge, head)` sorted by `(head, edge)`.
    pub out: Vec<Vec<(u32, u32)>>,
    /// `in[dn]` — `(edge, tail)` sorted by `(tail, edge)`.
    pub inn: Vec<Vec<(u32, u32)>>,
}

impl ScopeAdj {
    /// Build over the derived edges selected by `edges`.
    pub(crate) fn new(n: usize, dg: &Derived, edges: impl Iterator<Item = u32>) -> Self {
        let mut out: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
        let mut inn: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
        for e in edges {
            let de = &dg.edges[e as usize];
            out[de.tail as usize].push((e, de.head));
            inn[de.head as usize].push((e, de.tail));
        }
        for l in out.iter_mut() {
            l.sort_unstable_by_key(|&(e, other)| (other, e));
        }
        for l in inn.iter_mut() {
            l.sort_unstable_by_key(|&(e, other)| (other, e));
        }
        ScopeAdj { out, inn }
    }

    pub(crate) fn out_of(&self, n: u32) -> &[(u32, u32)] {
        &self.out[n as usize]
    }

    pub(crate) fn in_of(&self, n: u32) -> &[(u32, u32)] {
        &self.inn[n as usize]
    }

    /// `agfstedge`/`agnxtedge` — out walk then in walk.
    pub(crate) fn fst_edge(&self, n: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.out[n as usize]
            .iter()
            .copied()
            .chain(self.inn[n as usize].iter().copied())
    }
}

/// `block_graph` (blockpath.c:372-384): per member in creation order, per
/// `agfstout(component, member)` edge with `BLOCK(aghead(e)) == sn` — the
/// induced block edge set, accumulated in that walk order.
pub(crate) fn block_graph(dg: &Derived, view: &CompView, blocks: &mut [Block], sn: u32) {
    let members = blocks[sn as usize].members.clone();
    for &m in &members {
        for &(e, head) in view.out_of(m) {
            if dg.nodes[head as usize].block == Some(sn) {
                blocks[sn as usize].edges.push(e);
            }
        }
    }
}

/// `layout_block` (blockpath.c:569-629) — lay one block out on its circle;
/// returns the circle list.
#[allow(clippy::too_many_lines)]
pub(crate) fn layout_block(
    dg: &mut Derived,
    view: &CompView,
    blocks: &mut [Block],
    sn: u32,
    min_dist: f64,
    state: &mut super::blocktree::CircState,
    rows: &Tables,
) -> Vec<u32> {
    // :576 — block_graph(g, sn): add induced edges
    block_graph(dg, view, blocks, sn);
    let block_edges: Vec<u32> = blocks[sn as usize].edges.clone();
    let members: Vec<u32> = blocks[sn as usize].members.clone();
    let n_all = dg.nodes.len();

    // :578 — remove_pair_edges(subg, state)
    let skeleton_edges = remove_pair_edges(dg, &members, &block_edges);

    // :580 — spanning_tree(copyG, state): the forest over the skeleton
    let tree_edges = {
        let skel = ScopeAdj::new(n_all, dg, skeleton_edges.iter().copied());
        spanning_tree(dg, &members, &skel, state)
    };
    // :581 — find_longest_path(tree)
    let tree = ScopeAdj::new(n_all, dg, tree_edges.iter().copied());
    let mut longest_path = find_longest_path(dg, &members, &tree);
    // :582 — place_residual_nodes(subg, &longest_path) — the FULL block
    let block_scope = ScopeAdj::new(n_all, dg, block_edges.iter().copied());
    place_residual_nodes(dg, &members, &block_scope, &mut longest_path);
    // :586 — reduce_edge_crossings(longest_path, subg)
    longest_path = reduce_edge_crossings(dg, &members, &block_scope, &block_edges, longest_path);

    // :588-627 — the circle geometry
    let n_len = longest_path.len();
    let largest_node = largest_nodesize(dg, rows, &longest_path);
    // :591-594 — the circumference rule, the C operand order
    let radius: f64 = if n_len == 1 {
        0.0
    } else {
        (n_len as f64) * (min_dist + largest_node) / (2.0 * std::f64::consts::PI)
    };

    // :596-603 — the FIRST ISPARENT node rotates to the front
    for item in 0..longest_path.len() {
        let dn = longest_path[item];
        if dg.nodes[dn as usize].flags & super::PARENT_F != 0 {
            realign_nodelist(&mut longest_path, item);
            break;
        }
    }

    // :605-616 — the circle walk
    let mut k: i32 = 0;
    for item in 0..longest_path.len() {
        let dn = longest_path[item];
        let node = &mut dg.nodes[dn as usize];
        node.position = k;
        node.psi = 0.0;
        let theta = (k as f64) * (2.0 * std::f64::consts::PI / (n_len as f64));
        node.pos = (
            radius * theta.cos(),
            radius * theta.sin(),
        );
        k += 1;
    }

    // :618-625 — the block's radii and the parent_pos sentinel
    let b = &mut blocks[sn as usize];
    b.radius = if n_len == 1 {
        largest_node / 2.0
    } else {
        radius
    };
    b.rad0 = b.radius;
    b.parent_pos = -1.0;
    // :627 — agclose(copyG): the skeleton/xclone drop with the call
    longest_path
}

/// `largest_nodesize` (blockpath.c:495-507): the max `ND_width`/`ND_height`
/// over the ORIGN nodes — the attribute-fitted INCH values.
fn largest_nodesize(dg: &Derived, rows: &Tables, list: &[u32]) -> f64 {
    let mut size = 0.0f64;
    for &dn in list {
        let orig = dg.nodes[dn as usize].orig;
        let w = rows.nodes[orig].width_in;
        if w > size {
            size = w;
        }
        let h = rows.nodes[orig].height_in;
        if h > size {
            size = h;
        }
    }
    size
}

// ---------------------------------------------------------------------------
// the skeleton construction (remove_pair_edges + clone_graph +
// find_pair_edges)
// ---------------------------------------------------------------------------

/// The xclone — `agopen("_clone_%d", ing->desc, NULL)` (blockpath.c:49-50):
/// the working copy with its OWN node/edge identity.  Node `k` is created
/// for the block's k-th member (creation order = `xclone`'s AGSEQ order);
/// edges are created in the block's per-tail walk order, then the fill
/// edges append (their `AGSEQ`s continue the counter).
struct CloneWork {
    /// `DEGREE(xn)` — the ND_order scratch (blockpath.c:67-68).
    deg: Vec<i32>,
    /// alive flags (`agdelete(g, currnode)`).
    alive: Vec<bool>,
    /// the edge list in creation order — `(tail k, head k)`.
    edges: Vec<(u32, u32)>,
    /// `ORIGE(xe)` — the skeleton's derived edge (None for fill edges and
    /// after the single delete).
    orige: Vec<Option<u32>>,
    /// the sorted adjacency (`out[k]` = `(edge, other)` by `(other, edge)`).
    out: Vec<Vec<(u32, u32)>>,
    inn: Vec<Vec<(u32, u32)>>,
}

impl CloneWork {
    /// `clone_graph` (blockpath.c:36-73): the xclone half.  `block_edges`
    /// arrive in `block_graph`'s accumulation order — the per-tail walk the
    /// C second loop runs — so xclone edge k ↔ block edge k.
    fn new(dg: &Derived, members: &[u32], block_edges: &[u32]) -> Self {
        // the CLONE(n) map (derived node → xclone index) is construction-local
        let mut clone_of = vec![0u32; dg.nodes.len()];
        for (k, &m) in members.iter().enumerate() {
            clone_of[m as usize] = k as u32;
        }
        let mut deg = vec![0i32; members.len()];
        let mut edges = Vec::with_capacity(block_edges.len());
        let mut orige = Vec::with_capacity(block_edges.len());
        let mut out: Vec<Vec<(u32, u32)>> = vec![Vec::new(); members.len()];
        let mut inn: Vec<Vec<(u32, u32)>> = vec![Vec::new(); members.len()];
        for (i, &e) in block_edges.iter().enumerate() {
            let de = &dg.edges[e as usize];
            let t = clone_of[de.tail as usize];
            let h = clone_of[de.head as usize];
            // :64 — `xe = agedge(xclone, xn, xh, NULL, 1)` — always a fresh
            // edge (the block's induced set is simple)
            edges.push((t, h));
            orige.push(Some(e));
            deg[t as usize] += 1;
            deg[h as usize] += 1;
            out[t as usize].push((i as u32, h));
            inn[h as usize].push((i as u32, t));
        }
        // the dict sort: (AGSEQ(other), AGSEQ(edge)) — the edge AGSEQ is
        // the creation index
        for l in out.iter_mut() {
            l.sort_unstable_by_key(|&(e, other)| (other, e));
        }
        for l in inn.iter_mut() {
            l.sort_unstable_by_key(|&(e, other)| (other, e));
        }
        CloneWork {
            deg,
            alive: vec![true; members.len()],
            edges,
            orige,
            out,
            inn,
        }
    }

    /// `agfstedge(g, n)` — out walk then in walk over the live edges.
    fn fst_edge(&self, k: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.out[k as usize]
            .iter()
            .copied()
            .chain(self.inn[k as usize].iter().copied())
    }

    /// `agfindedge(g, n1, n2)` — the undirected probe (edge.c's
    /// find-both-ways); the derived family is simple, so at most one.
    fn find_edge(&self, a: u32, b: u32) -> Option<u32> {
        self.out[a as usize]
            .iter()
            .find(|&&(_, other)| other == b)
            .map(|&(e, _)| e)
            .or_else(|| {
                self.inn[a as usize]
                    .iter()
                    .find(|&&(_, other)| other == b)
                    .map(|&(e, _)| e)
            })
    }

    /// the fill edge — `agedge(g, tp, hp, NULL, 1)` + the DEGREE bumps
    /// (blockpath.c:146-148/:155-157/:166-170).  The adjacency inserts at
    /// the sorted position (the new edge's AGSEQ is the largest so far,
    /// which the `(other, edge)` key handles directly).
    fn create_edge(&mut self, t: u32, h: u32) {
        let e = self.edges.len() as u32;
        self.edges.push((t, h));
        self.orige.push(None);
        self.deg[t as usize] += 1;
        self.deg[h as usize] += 1;
        let pos_out = self.out[t as usize]
            .binary_search_by_key(&(h, e), |&(fe, other)| (other, fe))
            .unwrap_or_else(|p| p);
        self.out[t as usize].insert(pos_out, (e, h));
        let pos_in = self.inn[h as usize]
            .binary_search_by_key(&(t, e), |&(fe, other)| (other, fe))
            .unwrap_or_else(|p| p);
        self.inn[h as usize].insert(pos_in, (e, t));
    }

    /// `agdelete(g, currnode)` — the node and its incident edges leave the
    /// dicts.
    fn delete_node(&mut self, k: u32) {
        self.alive[k as usize] = false;
        let incident: Vec<(u32, u32, bool)> = self.out[k as usize]
            .iter()
            .map(|&(e, h)| (e, h, true))
            .chain(self.inn[k as usize].iter().map(|&(e, t)| (e, t, false)))
            .collect();
        for (e, other, is_out) in incident {
            if is_out {
                self.out[k as usize].clear();
                self.inn[other as usize].retain(|&(fe, _)| fe != e);
            } else {
                self.inn[k as usize].clear();
                self.out[other as usize].retain(|&(fe, _)| fe != e);
            }
        }
    }
}

/// `remove_pair_edges` (blockpath.c:182-222) — returns the SKELETON's
/// surviving derived edges (the clone subgraph minus the matched pair
/// edges).
fn remove_pair_edges(
    dg: &mut Derived,
    members: &[u32],
    block_edges: &[u32],
) -> Vec<u32> {
    // the skeleton's deletions, keyed by DERIVED edge id (the ORIGE value)
    let mut skel_deleted: std::collections::HashSet<u32> = std::collections::HashSet::new();
    // :189 — `outg = clone_graph(ing, &g, state)` — the clone subgraph
    // (the skeleton) + the xclone; :190 — nodeCount = agnnodes(g)
    let mut g = CloneWork::new(dg, members, block_edges);
    let node_count = members.len() as i32;

    // :191 — dl = getList(g): the nodes in creation order, then the
    // descending-degree glibc qsort
    let mut dl: Vec<u32> = (0..members.len() as u32).collect();
    sort_deglist(&mut dl, &g.deg);

    // :193 — `for (counter = 0; counter < nodeCount - 3; ++counter)` —
    // blocks with < 4 nodes never enter
    let mut counter = 0;
    while counter < node_count - 3 {
        counter += 1;
        // :194 — currnode = the BACK of dl (the SMALLEST degree); empty →
        // NULL → C would crash on the walks below: unreachable (dl shrinks
        // by exactly one per round from nodeCount)
        let currnode = dl
            .pop()
            .expect("the degree list holds every live node until its own round");
        // :197-202 — remove all adjacent nodes (they have to be reinserted)
        for (_, adj) in g.fst_edge(currnode).collect::<Vec<_>>() {
            list_remove(&mut dl, adj);
        }
        // :204
        find_pair_edges(dg, &mut g, currnode, &mut skel_deleted);
        // :206-213 — the reinsertion with the degree decrements
        for (_, adj) in g.fst_edge(currnode).collect::<Vec<_>>() {
            g.deg[adj as usize] -= 1;
            dl.push(adj);
        }
        // :214 — LIST_SORT(&dl, cmpDegree) AGAIN — the rebuilt list, the
        // glibc tie permutation load-bearing every round
        sort_deglist(&mut dl, &g.deg);
        // :216
        g.delete_node(currnode);
    }
    // :219-221 — agclose(g); LIST_FREE(&dl); return outg — the skeleton's
    // surviving derived edges
    block_edges
        .iter()
        .copied()
        .filter(|e| !skel_deleted.contains(e))
        .collect()
}

/// `getList`'s `LIST_SORT(&dl, cmpDegree)` (blockpath.c:98/:214) — the
/// shared `glibc_qsort` over the 8-byte element array (spec ruling 2: the
/// same contract as the patchwork transcription; the port reuses it
/// unchanged).
fn sort_deglist(dl: &mut [u32], deg: &[i32]) {
    glibc_qsort::glibc_qsort(dl, |a: &u32, b: &u32| {
        let (da, db) = (deg[*a as usize], deg[*b as usize]);
        if da < db {
            1
        } else if da > db {
            -1
        } else {
            0
        }
    });
}

/// `LIST_REMOVE(&dl, adjNode)` — find the FIRST matching element (by
/// value) and remove it; a miss is a no-op (list.h:222-240).
fn list_remove(dl: &mut Vec<u32>, v: u32) {
    if let Some(p) = dl.iter().position(|&x| x == v) {
        dl.remove(p);
    }
}

/// `find_pair_edges` (blockpath.c:102-177).  `skel_alive` mirrors
/// `agdelete(outg, ORIGE(ex))`.
fn find_pair_edges(
    dg: &Derived,
    g: &mut CloneWork,
    k: u32,
    skel_deleted: &mut std::collections::HashSet<u32>,
) {
    let _ = dg;
    let mut edge_cnt = 0i32;
    // :106 — node_degree read BEFORE the walk
    let node_degree = g.deg[k as usize];
    let mut neighbors_with: Vec<u32> = Vec::new();
    let mut neighbors_without: Vec<u32> = Vec::new();

    // :110 — for each edge at n (agfstedge order)
    for (e, n1) in g.fst_edge(k).collect::<Vec<_>>() {
        let mut has_pair_edge = false;
        // :115 — the inner walk over the OTHER edges at n
        for (ep, n2) in g.fst_edge(k).collect::<Vec<_>>() {
            if ep == e {
                continue;
            }
            // :121 — ex = agfindedge(g, n1, n2)
            if let Some(ex) = g.find_edge(n1, n2) {
                has_pair_edge = true;
                // :124 — the count-once guard: each unordered pair is
                // visited in both orientations and exactly one satisfies
                // any total order, so the count and the single skeleton
                // delete are order-INDEPENDENT (controller ruling 3); the
                // port's order is the xclone creation index
                if n1 < n2 {
                    edge_cnt += 1;
                    // :126-129 — delete only once
                    if let Some(oe) = g.orige[ex as usize] {
                        skel_deleted.insert(oe);
                        g.orige[ex as usize] = None;
                    }
                }
            }
        }
        if has_pair_edge {
            neighbors_with.push(n1);
        } else {
            neighbors_without.push(n1);
        }
    }

    // :140 — diff = node_degree - 1 - edge_cnt
    let diff = node_degree - 1 - edge_cnt;
    if diff > 0 {
        let nw_len = neighbors_without.len();
        if (diff as usize) < nw_len {
            // :142-150 — pair them (0,1) (2,3) ...
            let mut diff = diff;
            let mut mark = 0usize;
            while mark + 1 < nw_len {
                let tp = neighbors_without[mark];
                let hp = neighbors_without[mark + 1];
                g.create_edge(tp, hp);
                diff -= 1;
                mark += 2;
            }
            // :152-158 — link neighbors_without[0] to [2], [3], ... for the
            // remainder
            let mut mark = 2usize;
            while diff > 0 {
                let tp = neighbors_without[0];
                let hp = neighbors_without[mark];
                g.create_edge(tp, hp);
                mark += 1;
                diff -= 1;
            }
        } else if diff as usize == nw_len {
            // :161-172 — tp = neighbors_with[0] (or NULL) to every one of
            // them; the tp == NULL arm is UNREACHABLE (it would need
            // edge_cnt = -1 with an all-without neighbor set — spec
            // PairEdgeCountAndFill)
            let tp = neighbors_with.first().copied();
            for &hp in &neighbors_without {
                match tp {
                    Some(t) => g.create_edge(t, hp),
                    None => unreachable!(
                        "blockpath.c:166 the NULL-tp arm needs edge_cnt = -1"
                    ),
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// the spanning forest and the longest path
// ---------------------------------------------------------------------------

/// `spanning_tree` (blockpath.c:344-369): every node DISTONE = DISTTWO = 0
/// + UNSET_VISITED; per node in creation order, `!VISITED` → TPARENT = NULL
/// + the simple dfs.  Returns the TREE's edge set.
fn spanning_tree(
    dg: &mut Derived,
    members: &[u32],
    skel: &ScopeAdj,
    state: &mut super::blocktree::CircState,
) -> Vec<u32> {
    // :349-352 — `_span_%d` from state->spanningTreeCount++ (the name is
    // internal; the counter restarts per component)
    state.spanning_tree_count += 1;
    for &m in members {
        let node = &mut dg.nodes[m as usize];
        node.dist_one = 0;
        node.dist_two = 0;
        node.flags &= !VISITED_F;
    }
    let mut tree_edges: Vec<u32> = Vec::new();
    for &m in members {
        if dg.nodes[m as usize].flags & VISITED_F == 0 {
            dg.nodes[m as usize].tparent = None;
            dfs_span(dg, skel, m, &mut tree_edges);
        }
    }
    tree_edges
}

/// `dfs` (blockpath.c:321-339) — SET_VISITED, per agfstedge, the unvisited
/// neighbor gets the tree edge + TPARENT + recursion.
fn dfs_span(dg: &mut Derived, skel: &ScopeAdj, n: u32, tree_edges: &mut Vec<u32>) {
    dg.nodes[n as usize].flags |= VISITED_F;
    for (e, neighbor) in skel.fst_edge(n).collect::<Vec<_>>() {
        if dg.nodes[neighbor as usize].flags & VISITED_F == 0 {
            tree_edges.push(e);
            dg.nodes[neighbor as usize].tparent = Some(n);
            dfs_span(dg, skel, neighbor, tree_edges);
        }
    }
}

/// `measure_distance` (blockpath.c:224-260) — the walk up TPARENT with the
/// LEAFONE/LEAFTWO/DISTONE/DISTTWO four-slot protocol, arms verbatim
/// including the `change` swap.
fn measure_distance(
    dg: &mut Derived,
    n: u32,
    ancestor: u32,
    dist: i32,
    change: Option<u32>,
) {
    // :230-232
    let parent = match dg.nodes[ancestor as usize].tparent {
        Some(p) => p,
        None => return,
    };
    let dist = dist + 1;
    // C's `change` is the PARAMETER, updated in the dist > DISTONE arm and
    // read back by the recursive call below — one binding for the body.
    let mut change = change;
    // :240-257 — the arms, verbatim
    if dg.nodes[parent as usize].dist_one == 0 {
        dg.nodes[parent as usize].leaf_one = Some(n);
        dg.nodes[parent as usize].dist_one = dist;
    } else if dist > dg.nodes[parent as usize].dist_one {
        if dg.nodes[parent as usize].leaf_one != change {
            if dg.nodes[parent as usize].dist_two == 0
                || dg.nodes[parent as usize].leaf_two != change
            {
                change = dg.nodes[parent as usize].leaf_one;
            }
            dg.nodes[parent as usize].leaf_two = dg.nodes[parent as usize].leaf_one;
            dg.nodes[parent as usize].dist_two = dg.nodes[parent as usize].dist_one;
        }
        dg.nodes[parent as usize].leaf_one = Some(n);
        dg.nodes[parent as usize].dist_one = dist;
    } else if dist > dg.nodes[parent as usize].dist_two {
        dg.nodes[parent as usize].leaf_two = Some(n);
        dg.nodes[parent as usize].dist_two = dist;
        return;
    } else {
        return;
    }
    // :259
    measure_distance(dg, n, parent, dist, change);
}

/// `find_longest_path` (blockpath.c:263-318).
#[allow(clippy::too_many_lines)]
fn find_longest_path(dg: &mut Derived, members: &[u32], tree: &ScopeAdj) -> Vec<u32> {
    // :270-276 — the single-node tree returns [n] with ONPATH set
    if members.len() == 1 {
        let n = members[0];
        dg.nodes[n as usize].flags |= PATH_F;
        return vec![n];
    }
    // :278-285 — every leaf (agfstedge count == 1) in creation order
    for &m in members {
        let count = tree.fst_edge(m).count();
        if count == 1 {
            measure_distance(dg, m, m, 0, None);
        }
    }
    // :288-294 — the FIRST argmax of DISTONE + DISTTWO (strict >)
    let mut common: Option<u32> = None;
    let mut maxlength = 0i32;
    for &m in members {
        let length = dg.nodes[m as usize].dist_one + dg.nodes[m as usize].dist_two;
        if length > maxlength {
            common = Some(m);
            maxlength = length;
        }
    }
    // :296-298 — common == NULL → an EMPTY list (every node becomes
    // residual below)
    let Some(common) = common else {
        return Vec::new();
    };
    // :300-306 — the LEAFONE chain
    let mut begin_path: Vec<u32> = Vec::new();
    let mut cur = dg.nodes[common as usize].leaf_one;
    while let Some(n) = cur {
        if n == common {
            break;
        }
        begin_path.push(n);
        dg.nodes[n as usize].flags |= PATH_F;
        cur = dg.nodes[n as usize].tparent;
    }
    begin_path.push(common);
    dg.nodes[common as usize].flags |= PATH_F;
    // :308-315 — the reversed second path only if DISTTWO(common)
    if dg.nodes[common as usize].dist_two != 0 {
        let mut end_path: Vec<u32> = Vec::new();
        let mut cur = dg.nodes[common as usize].leaf_two;
        while let Some(n) = cur {
            if n == common {
                break;
            }
            end_path.push(n);
            dg.nodes[n as usize].flags |= PATH_F;
            cur = dg.nodes[n as usize].tparent;
        }
        // reverseAppend (nodelist.c:74-79): LIST_REVERSE + concat
        end_path.reverse();
        begin_path.extend(end_path);
    }
    begin_path
}

// ---------------------------------------------------------------------------
// the residual placement
// ---------------------------------------------------------------------------

/// `appendNodelist` (nodelist.c:21-36): expand by one and insert at `one`,
/// moving the tail (the LIVE assert `one <= LIST_SIZE` guards the caller).
fn append_nodelist(list: &mut Vec<u32>, one: usize, n: u32) {
    assert!(
        one <= list.len(),
        "nodelist.c:22 appendNodelist's live assert: one <= LIST_SIZE"
    );
    list.insert(one, n);
}

/// `realignNodelist` (nodelist.c:38-45): rotate left by `np` pop-front/
/// push-back steps (the LIVE assert `np < LIST_SIZE`).
pub(crate) fn realign_nodelist(list: &mut Vec<u32>, np: usize) {
    assert!(
        np < list.len(),
        "nodelist.c:39 realignNodelist's live assert: np < LIST_SIZE"
    );
    list.rotate_left(np);
}

/// `insertNodelist` (nodelist.c:47-64): REMOVE cn first, then insert
/// before/after the neighbor — a neighbor MISS leaves the node OUT (the
/// pinned gap).
fn insert_nodelist(list: &mut Vec<u32>, cn: u32, neighbor: u32, pos: i32) {
    if let Some(p) = list.iter().position(|&x| x == cn) {
        list.remove(p);
    }
    for i in 0..list.len() {
        if list[i] == neighbor {
            let at = if pos == 0 { i } else { i + 1 };
            append_nodelist(list, at, cn);
            break;
        }
    }
}

/// `place_node` (blockpath.c:510-555).
#[allow(clippy::too_many_lines)]
fn place_node(dg: &mut Derived, scope: &ScopeAdj, n: u32, list: &mut Vec<u32>) {
    let mut neighbors: Vec<u32> = Vec::new();
    // :516-519 — agfstout THEN
    for &(_, head) in scope.out_of(n) {
        neighbors.push(head);
        dg.nodes[head as usize].flags |= NEIGHBOR_F;
    }
    // :520-523 — agfstin
    for &(_, tail) in scope.in_of(n) {
        neighbors.push(tail);
        dg.nodes[tail as usize].flags |= NEIGHBOR_F;
    }
    let mut placed = false;
    // :526-536 — two neighbors consecutive on the list (cyclic scan)
    if neighbors.len() >= 2 {
        for one in 0..list.len() {
            let two = (one + 1) % list.len();
            let a = dg.nodes[list[one] as usize].flags & NEIGHBOR_F != 0;
            let b = dg.nodes[list[two] as usize].flags & NEIGHBOR_F != 0;
            if a && b {
                append_nodelist(list, one + 1, n);
                placed = true;
                break;
            }
        }
    }
    // :539-547 — any neighbor on the list
    if !placed && !neighbors.is_empty() {
        for one in 0..list.len() {
            if dg.nodes[list[one] as usize].flags & NEIGHBOR_F != 0 {
                append_nodelist(list, one + 1, n);
                placed = true;
                break;
            }
        }
    }
    // :549-550
    if !placed {
        list.push(n);
    }
    // :552-553 — clear the marks
    for &nb in &neighbors {
        dg.nodes[nb as usize].flags &= !NEIGHBOR_F;
    }
}

/// `place_residual_nodes` (blockpath.c:558-566): per node in creation
/// order, `!ONPATH` → place_node.
fn place_residual_nodes(dg: &mut Derived, members: &[u32], scope: &ScopeAdj, list: &mut Vec<u32>) {
    for &m in members {
        if dg.nodes[m as usize].flags & PATH_F == 0 {
            place_node(dg, scope, m, list);
        }
    }
}

// ---------------------------------------------------------------------------
// the crossing reduction
// ---------------------------------------------------------------------------

/// `count_all_crossings` (blockpath.c:386-431).  The open set is C's
/// pointer-keyed Dtoset — its iteration order cannot change the SUM (the
/// controller-ruled reading), so the port counts over a HashSet.
fn count_all_crossings(dg: &mut Derived, scope: &ScopeAdj, block_edges: &[u32], list: &[u32]) -> i32 {
    // :394-398 — every subg edge's EDGEORDER reset to 0
    for &e in block_edges {
        dg.edges[e as usize].order = 0;
    }
    let mut crossings = 0i32;
    let mut order: i32 = 1;
    let mut open: std::collections::HashSet<u32> = std::collections::HashSet::new();
    // :400 — per list item IN LIST ORDER
    for &n in list {
        // :403-418 — the open walk + removals
        for (e, _) in scope.fst_edge(n).collect::<Vec<_>>() {
            if dg.edges[e as usize].order > 0 {
                // :408-415 — count the open edges with greater order whose
                // neither endpoint is n
                for &ep in open.iter().copied().collect::<Vec<u32>>().iter() {
                    let epd = &dg.edges[ep as usize];
                    if epd.order > dg.edges[e as usize].order
                        && epd.head != n
                        && epd.tail != n
                    {
                        crossings += 1;
                    }
                }
                // :416 — remove_edge(openEdgeList, e): a NO-OP in this
                // build.  Probed on the reference (gdb, 2026-10-07,
                // Petersen.gv -Kcirco): dtsize(openEdgeList) never drops
                // after remove_edge (15 adds -> final dtsize 15), and every
                // per-event crossing count matches the never-forget model
                // exactly (2/5/13/16/22/35 across the ten list items).  The
                // cdt dtdelete on this dtopen(Dtoset) disc fails to unlink,
                // so the counting set is ADD-ONLY; the port transcribes
                // that behavior (the set keeps every edge ever added).
            }
        }
        // :420-426 — the fresh edges enter the open set
        for (e, _) in scope.fst_edge(n).collect::<Vec<_>>() {
            if dg.edges[e as usize].order == 0 {
                dg.edges[e as usize].order = order;
                open.insert(e);
            }
        }
        // :426
        order += 1;
    }
    crossings
}

/// `reduce` (blockpath.c:439-475) — per curnode in agfstnode order, per
/// edge, both insertion sides; STRICTLY better moves keep (and 0 returns
/// immediately), otherwise the copy restores.
fn reduce(
    dg: &mut Derived,
    members: &[u32],
    scope: &ScopeAdj,
    block_edges: &[u32],
    list: Vec<u32>,
    cnt: &mut i32,
) -> Vec<u32> {
    let mut crossings = *cnt;
    let mut list = list;
    // :446-447 — curnode in agfstnode(subg) order (creation order)
    for &curnode in members {
        // :449-453 — per edge at curnode; the probe is REVERSED here
        // (agtail first, aghead when the tail is curnode)
        let edges: Vec<u32> = scope.fst_edge(curnode).map(|(e, _)| e).collect();
        for e in edges {
            let ed = &dg.edges[e as usize];
            let neighbor = if ed.tail == curnode { ed.head } else { ed.tail };
            // :455-471 — both insertion sides, the copy/restore protocol
            for j in 0..2i32 {
                let list_copy = list.clone();
                insert_nodelist(&mut list, curnode, neighbor, j);
                let new_crossings = count_all_crossings(dg, scope, block_edges, &list);
                if new_crossings < crossings {
                    crossings = new_crossings;
                    drop(list_copy);
                    if crossings == 0 {
                        // :462-465
                        *cnt = 0;
                        return list;
                    }
                } else {
                    // :466-469 — restore
                    list = list_copy;
                }
            }
        }
    }
    *cnt = crossings;
    list
}

/// `reduce_edge_crossings` (blockpath.c:477-492).
fn reduce_edge_crossings(
    dg: &mut Derived,
    members: &[u32],
    scope: &ScopeAdj,
    block_edges: &[u32],
    list: Vec<u32>,
) -> Vec<u32> {
    let mut list = list;
    let mut crossings = count_all_crossings(dg, scope, block_edges, &list);
    // :481-482
    if crossings == 0 {
        return list;
    }
    // :484 — at most CROSS_ITER rounds
    for _ in 0..CROSS_ITER {
        let orig_crossings = crossings;
        list = reduce(dg, members, scope, block_edges, list, &mut crossings);
        // :488 — return if no crossings or no improvement
        if orig_crossings == crossings || crossings == 0 {
            return list;
        }
    }
    list
}
