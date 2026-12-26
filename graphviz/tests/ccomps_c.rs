//! Unit pins for [`graphviz::layout::support::ccomps`] — the W1 work item 2
use graphviz::cgraph::model::{Graph, GraphKind, NodeId};
use graphviz::layout::support::ccomps::{MarkStore, ccomps, node_induce, pccomps};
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
    members
        .iter()
        .map(|&m| g.node_name(m).to_string())
        .collect()
}
#[test]
fn empty_graph_yields_no_components() {
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let a = g.add_node(&[], "a");
    let mut marks = MarkStore::new();
    let sub = g.open_subgraph(&[], Some("empty"));
    let got = ccomps(&mut g, &[sub], None, &mut marks);
    assert!(got.is_empty());
    let (got, pinned) = pccomps(&mut g, &[sub], None, &mut marks, |_| true);
    assert!(got.is_empty());
    assert!(!pinned, "ruling 2: pinned=false on the empty early return");
    let _ = a;
}
#[test]
fn two_components_in_discovery_order() {
    let (mut g, ids) = chain_graph(&[("a", "b"), ("c", "d")]);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 2);
    assert_eq!(member_names(&g, &comps[0].members), ["a", "b"]);
    assert_eq!(member_names(&g, &comps[1].members), ["c", "d"]);
    assert_eq!(g.subgraph(&comps[0].path).name(), "_cc_0");
    assert_eq!(g.subgraph(&comps[1].path).name(), "_cc_1");
    let _ = ids;
}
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
#[test]
fn member_list_is_pop_order() {
    let (mut g, _) = chain_graph(&[("a", "b"), ("a", "c")]);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 1);
    assert_eq!(member_names(&g, &comps[0].members), ["a", "c", "b"]);
}
#[test]
fn self_loop_and_reverse_reach() {
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    g.add_edge(&[], b, a, None);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 1);
    assert_eq!(member_names(&g, &comps[0].members), ["a", "b"]);
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let a = g.add_node(&[], "a");
    g.add_edge(&[], a, a, None);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 1);
    assert_eq!(member_names(&g, &comps[0].members), ["a"]);
}
#[test]
fn prefix_rules() {
    let (mut g, _) = chain_graph(&[("a", "b"), ("c", "d")]);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], Some("neato_cc"), &mut marks);
    assert_eq!(g.subgraph(&comps[0].path).name(), "neato_cc0");
    assert_eq!(g.subgraph(&comps[1].path).name(), "neato_cc1");
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], Some("a-b"), &mut marks);
    assert_eq!(g.subgraph(&comps[0].path).name(), "_cc_0");
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], Some(""), &mut marks);
    assert_eq!(g.subgraph(&comps[0].path).name(), "0");
    assert_eq!(g.subgraph(&comps[1].path).name(), "1");
}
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
#[test]
fn pccomps_pinned_component_is_first_and_single() {
    let (mut g, ids) = chain_graph(&[("a", "b"), ("d", "e")]);
    g.add_node(&[], "c");
    let pinned: Vec<NodeId> = vec![ids[0], ids[2]];
    let mut marks = MarkStore::new();
    let (comps, pin) = pccomps(&mut g, &[], None, &mut marks, |n| pinned.contains(&n));
    assert!(pin);
    assert_eq!(comps.len(), 2);
    let mut zero = member_names(&g, &comps[0].members);
    zero.sort();
    assert_eq!(zero, ["a", "b", "d", "e"]);
    assert_eq!(member_names(&g, &comps[1].members), ["c"]);
    let mut marks = MarkStore::new();
    let (comps, pin) = pccomps(&mut g, &[], None, &mut marks, |_| false);
    assert!(!pin);
    assert_eq!(comps.len(), 3);
}
#[test]
fn node_induce_pulls_internal_edges_only() {
    let (mut g, _) = chain_graph(&[("a", "b"), ("c", "d")]);
    let b = g.lookup_node(&[], "b").expect("b");
    let c = g.lookup_node(&[], "c").expect("c");
    let a = g.lookup_node(&[], "a").expect("a");
    g.add_edge(&[], b, a, None);
    g.add_edge(&[], c, c, None);
    let mut marks = MarkStore::new();
    let comps = ccomps(&mut g, &[], None, &mut marks);
    assert_eq!(comps.len(), 2);
    assert!(g.subgraph(&comps[0].path).edges.is_empty());
    assert!(g.subgraph(&comps[1].path).edges.is_empty());
    let n0 = node_induce(&mut g, &comps[0].path, &comps[0].members, None);
    assert_eq!(n0, 2, "a->b and b->a induce");
    let n1 = node_induce(&mut g, &comps[1].path, &comps[1].members, None);
    assert_eq!(n1, 2, "c->d and the c->c self-loop induce");
    assert_eq!(g.subgraph(&comps[0].path).edges.len(), 2);
    assert_eq!(g.subgraph(&comps[1].path).edges.len(), 2);
    for comp in &comps {
        let names = member_names(&g, &comp.members);
        for e in &g.subgraph(&comp.path).edges {
            assert!(names.iter().any(|n| n == g.node_name(e.tail)));
            assert!(names.iter().any(|n| n == g.node_name(e.head)));
        }
    }
    assert_eq!(node_induce(&mut g, &[], &[], Some(&[])), 0);
}
#[test]
fn node_induce_refuses_head_outside() {
    let (mut g, ids) = chain_graph(&[("a", "b"), ("a", "c")]);
    let a = ids[0];
    let b = g.lookup_node(&[], "b").expect("b");
    let tgt = g.open_subgraph(&[], Some("tgt"));
    g.subgraph_mut(&[tgt]).nodes.insert("a", a);
    g.subgraph_mut(&[tgt]).nodes.insert("b", b);
    assert_eq!(node_induce(&mut g, &[tgt], &[a, b], None), 1);
    assert_eq!(g.subgraph(&[tgt]).edges.len(), 1);
    assert_eq!(g.subgraph(&[tgt]).edges[0].head, b);
}
#[test]
fn node_induce_explicit_edgeset() {
    let (mut g, ids) = chain_graph(&[("a", "b")]);
    let a = ids[0];
    let b = g.lookup_node(&[], "b").expect("b");
    g.add_edge(&[], b, a, None);
    let es = g.open_subgraph(&[], Some("es"));
    g.add_edge(&[es], a, b, None);
    assert_eq!(g.subgraph(&[es]).edges.len(), 1);
    assert_eq!(g.edges.len(), 2);
    let tgt = g.open_subgraph(&[], Some("tgt"));
    let tpath = [tgt];
    g.subgraph_mut(&tpath).nodes.insert("a", a);
    g.subgraph_mut(&tpath).nodes.insert("b", b);
    assert_eq!(node_induce(&mut g, &tpath, &[a, b], Some(&[es])), 1);
    assert_eq!(node_induce(&mut g, &tpath, &[a, b], Some(&[])), 2);
}
