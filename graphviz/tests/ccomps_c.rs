//! Unit pins for [`graphviz::layout::support::ccomps`] — the W1 work item 2
//! port of `lib/pack/ccomps.c` (`ccomps`/`pccomps` + `graphviz_node_induce`),
//! against the distilled spec `docs/specs/allium/ccomps-pack.allium`.  Every
//! expectation below was traced through the C text (the spec's file:line
//! anchors) before being written down, so a transcription drift fails here.
//!
//! Per the controller ruling of 2026-10-03: `isConnected` is NOT ported (no
//! engine path reaches it) and `cccomps`/`mapClust` stay with dot's landed
//! surface — nothing here pins them.

use graphviz::cgraph::model::{Graph, GraphKind, NodeId};
use graphviz::layout::support::ccomps::{ccomps, node_induce, pccomps, MarkStore};

/// Builds `digraph { a->b; c->d; }` shape graphs programmatically (the
/// tests/cgraph_model.rs convention).
fn chain_graph(pairs: &[(&str, &str)]) -> (Graph, Vec<NodeId>) {
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let mut ids: Vec<NodeId> = Vec::new();
    for (t, h) in pairs {
        for name in [*t, *h] {
            if g.lookup_node(&[], name).is_none() {
                ids.push(g.add_node(&[], name));
            }
        }
        let tail = g.lookup_node(&[], t).expect("tail");
        let head = g.lookup_node(&[], h).expect("head");
        g.add_edge(&[], tail, head, None);
    }
    (g, ids)
}

fn member_names(g: &Graph, members: &[NodeId]) -> Vec<String> {
    members.iter().map(|&m| g.node(m).name.clone()).collect()
}

/// EmptyGraphYieldsNoComponents: the empty-graph exit precedes every other
/// effect — no components, and (pccomps ruling 2) `pinned = false` where C
/// leaves the caller's stack bool unwritten (documented deviation).
#[test]
fn empty_graph_yields_no_components() {
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let a = g.add_node(&[], "a"); // the NODE TABLE is non-empty…
    let mut marks = MarkStore::new();
    // …but a decomposition of an EMPTY SCOPE (a memberless subgraph) is the
    // agnnodes(g) == 0 guard: create a subgraph and decompose that.
    let sub = g.open_subgraph(&[], Some("empty"));
    let got = ccomps(&mut g, &[sub], None, &mut marks);
    assert!(got.is_empty());

    let (got, pinned) = pccomps(&mut g, &[sub], None, &mut marks, |_| true);
    assert!(got.is_empty());
    assert!(!pinned, "ruling 2: pinned=false on the empty early return");
    let _ = a;
}

/// ComponentsDiscoveredInCreationOrder: two disjoint pairs decompose into two
/// components in discovery order — the creation order of the seeds — with
/// names prefix + decimal discovery index.
#[test]
fn two_components_in_discovery_order() {
    let (mut g, ids) = chain_graph(&[("a", "b"), ("c", "d")]);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 2);
    assert_eq!(member_names(&g, &comps[0].members), ["a", "b"]);
    assert_eq!(member_names(&g, &comps[1].members), ["c", "d"]);
    assert_eq!(g.subgraph(&comps[0].path).name, "_cc_0");
    assert_eq!(g.subgraph(&comps[1].path).name, "_cc_1");
    let _ = ids;
}

/// Creation order decides discovery, and the IN-edge half of the undirected
/// scan connects: creation order a, b, c with the edge c->a — the scan opens
/// the walk at `a` (first in creation order) and `c` arrives through a's
/// in-edge half; `b` is its own component.
#[test]
fn discovery_follows_creation_not_edge_direction() {
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let a = g.add_node(&[], "a");
    g.add_node(&[], "b");
    let c = g.add_node(&[], "c");
    g.add_edge(&[], c, a, None);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 2);
    assert_eq!(member_names(&g, &comps[0].members), ["a", "c"]);
    assert_eq!(member_names(&g, &comps[1].members), ["b"]);
}

/// DepthFirstWalkProtocol: LIFO with mark-on-push — the expansion is always
/// the most recently discovered node, so the component's member list (C's
/// subgraph node list, agsubnode appends) is POP order, not creation order.
/// `a->b; a->c` (creation a,b,c): pop a, push b then c, pop c, pop b.
#[test]
fn member_list_is_pop_order() {
    let (mut g, _) = chain_graph(&[("a", "b"), ("a", "c")]);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 1);
    assert_eq!(member_names(&g, &comps[0].members), ["a", "c", "b"]);
}

/// The undirected walk: an edge is traversable in BOTH directions (out-edge
/// half first, then the in-edge half), and a self-loop resolves to its own
/// node — no re-push, no loop.
#[test]
fn self_loop_and_reverse_reach() {
    // creation order a, b with the edge b->a: walk from a reaches b through
    // the in-edge half
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    g.add_edge(&[], b, a, None);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 1);
    assert_eq!(member_names(&g, &comps[0].members), ["a", "b"]);

    // a bare self-loop
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let a = g.add_node(&[], "a");
    g.add_edge(&[], a, a, None);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 1);
    assert_eq!(member_names(&g, &comps[0].members), ["a"]);
}

/// ComponentNamingRule: the prefix is used only when it is non-NULL and
/// every character is alphanumeric or `_`; the EMPTY prefix IS legal and
/// yields bare-index names; names carry the decimal discovery index.
#[test]
fn prefix_rules() {
    let (mut g, _) = chain_graph(&[("a", "b"), ("c", "d")]);

    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], Some("neato_cc"), &mut marks);
    assert_eq!(g.subgraph(&comps[0].path).name, "neato_cc0");
    assert_eq!(g.subgraph(&comps[1].path).name, "neato_cc1");

    // illegal (the '-' is neither alphanumeric nor '_') → "_cc_"
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], Some("a-b"), &mut marks);
    assert_eq!(g.subgraph(&comps[0].path).name, "_cc_0");

    // empty is legal → bare index
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], Some(""), &mut marks);
    assert_eq!(g.subgraph(&comps[0].path).name, "0");
    assert_eq!(g.subgraph(&comps[1].path).name, "1");
}

/// MarkProtocolSharedStore: the mark is real observable state — every node
/// is marked after a run, and a second call is safe (the entry unmark loop
/// re-clears), reproducing the identical decomposition.
#[test]
fn marks_persist_and_repeats_are_safe() {
    let (mut g, _) = chain_graph(&[("a", "b"), ("c", "d")]);
    let mut marks = MarkStore::new();
    let first = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(first.len(), 2);
    for id in 0..g.iter_nodes().count() {
        assert!(marks.is_marked(id), "node {id} must be marked");
    }
    let second = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(second.len(), first.len());
    for (f, s) in first.iter().zip(second.iter()) {
        assert_eq!(member_names(&g, &f.members), member_names(&g, &s.members));
    }
}

/// PinnedNodesShareOneComponent + PinnedComponentIsFirst: all pinned nodes
/// land in ONE component and it is components[0]; the flag reports whether
/// any pinned node was found.
#[test]
fn pccomps_pinned_component_is_first_and_single() {
    // creation: a,b,c,d,e; edges a->b, d->e; pin a and d (disconnected
    // pinned regions merge into the one pinned component)
    let (mut g, ids) = chain_graph(&[("a", "b"), ("d", "e")]);
    g.add_node(&[], "c");
    let pinned: Vec<NodeId> = vec![ids[0], ids[2]]; // a, d
    let mut marks = MarkStore::new();
    let (comps, pin) = pccomps(&mut g, &[], None, &mut marks, |n| pinned.contains(&n));
    assert!(pin);
    assert_eq!(comps.len(), 2);
    // components[0] = the pinned component holding BOTH a-region and d-region
    let mut zero = member_names(&g, &comps[0].members);
    zero.sort();
    assert_eq!(zero, ["a", "b", "d", "e"]);
    assert_eq!(member_names(&g, &comps[1].members), ["c"]);

    // no pinned node: pccomps degenerates to ccomps, flag false
    let mut marks = MarkStore::new();
    let (comps, pin) = pccomps(&mut g, &[], None, &mut marks, |_| false);
    assert!(!pin);
    assert_eq!(comps.len(), 3);
}

/// NodeInduceContract: the component subgraphs carry NO edges; induce pulls
/// exactly the internal edges (head must be a member); self-loops induce;
/// the default edge set is the root graph; a target that IS the edge set is
/// a no-op 0.
#[test]
fn node_induce_pulls_internal_edges_only() {
    // component 1: a->b, b->a; component 2: c->d, c->c
    let (mut g, _) = chain_graph(&[("a", "b"), ("c", "d")]);
    let b = g.lookup_node(&[], "b").expect("b");
    let c = g.lookup_node(&[], "c").expect("c");
    let a = g.lookup_node(&[], "a").expect("a");
    g.add_edge(&[], b, a, None);
    g.add_edge(&[], c, c, None);

    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 2);
    // no edges before the induce
    assert!(g.subgraph(&comps[0].path).edges.is_empty());
    assert!(g.subgraph(&comps[1].path).edges.is_empty());

    let n0 = node_induce(&mut g, &comps[0].path, &comps[0].members, None);
    assert_eq!(n0, 2, "a->b and b->a induce");
    let n1 = node_induce(&mut g, &comps[1].path, &comps[1].members, None);
    assert_eq!(n1, 2, "c->d and the c->c self-loop induce");
    assert_eq!(g.subgraph(&comps[0].path).edges.len(), 2);
    assert_eq!(g.subgraph(&comps[1].path).edges.len(), 2);
    // every induced edge's endpoints are members
    for comp in &comps {
        let names = member_names(&g, &comp.members);
        for e in &g.subgraph(&comp.path).edges {
            assert!(names.contains(&g.node(e.tail).name));
            assert!(names.contains(&g.node(e.head).name));
        }
    }

    // target == edgeset: the no-op arm
    assert_eq!(node_induce(&mut g, &[], &[], Some(&[])), 0);
}

/// The head-membership probe: an edge whose head is outside the target does
/// not induce (node_induce.c:30-33).
#[test]
fn node_induce_refuses_head_outside() {
    let (mut g, ids) = chain_graph(&[("a", "b"), ("a", "c")]);
    let a = ids[0];
    let b = g.lookup_node(&[], "b").expect("b");
    // target {a, b}: the a->b edge induces, the a->c edge's head is outside
    let tgt = g.open_subgraph(&[], Some("tgt"));
    g.subgraph_mut(&[tgt]).nodes.insert("a", a);
    g.subgraph_mut(&[tgt]).nodes.insert("b", b);
    assert_eq!(node_induce(&mut g, &[tgt], &[a, b], None), 1);
    assert_eq!(g.subgraph(&[tgt]).edges.len(), 1);
    assert_eq!(g.subgraph(&[tgt]).edges[0].head, b);
}

/// An explicit (non-root) edge set: induce pulls from THAT graph's list, not
/// the root's — `edgeset = NULL` is what defaults to the root.
#[test]
fn node_induce_explicit_edgeset() {
    // root edges: a->b and b->a; the subgraph `es` holds only a->b
    let (mut g, ids) = chain_graph(&[("a", "b")]);
    let a = ids[0];
    let b = g.lookup_node(&[], "b").expect("b");
    g.add_edge(&[], b, a, None);
    let es = g.open_subgraph(&[], Some("es"));
    g.add_edge(&[es], a, b, None);
    assert_eq!(g.subgraph(&[es]).edges.len(), 1);
    assert_eq!(g.edges.len(), 2);

    // a target holding both endpoints
    let tgt = g.open_subgraph(&[], Some("tgt"));
    let tpath = [tgt];
    g.subgraph_mut(&tpath).nodes.insert("a", a);
    g.subgraph_mut(&tpath).nodes.insert("b", b);

    // from `es`: only a->b
    assert_eq!(node_induce(&mut g, &tpath, &[a, b], Some(&[es])), 1);
    // from the root (the None default's explicit twin): both
    assert_eq!(node_induce(&mut g, &tpath, &[a, b], Some(&[])), 2);
}
