//! Tests for `graphviz::cgraph::model` — the cgraph object model (graphs,
use graphviz::cdt::{Dict, dtstrhash};
use graphviz::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind, NodeId};
fn colliding_name_pair() -> (String, String) {
    let mut first_in_bucket: std::collections::HashMap<u32, String> =
        std::collections::HashMap::new();
    for i in 0..500_000u32 {
        let key = format!("c{i:06}");
        let bucket = dtstrhash(key.as_bytes()) & 255;
        match first_in_bucket.remove(&bucket) {
            Some(first) => return (first, key),
            None => {
                first_in_bucket.insert(bucket, key);
            }
        }
    }
    panic!("no colliding name pair found");
}
fn digraph(name: &str, strict: bool) -> Graph {
    Graph::new(GraphKind::Digraph, name, strict)
}
#[test]
fn strict_digraph_keeps_one_edge_per_direction() {
    let mut g = digraph("", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::Existing(0));
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.add_edge(&[], a, a, None), EdgeSlot::New(1));
    assert_eq!(g.add_edge(&[], a, a, None), EdgeSlot::Existing(1));
    assert_eq!(g.edges.len(), 2);
    assert_eq!(g.add_edge(&[], b, a, None), EdgeSlot::New(2));
    assert_eq!(g.edges.len(), 3);
}
#[test]
fn strict_undirected_dedup_is_symmetric() {
    let mut g = Graph::new(GraphKind::Graph, "", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], b, a, None), EdgeSlot::Existing(0));
    assert_eq!(g.edges.len(), 1);
}
#[test]
fn strict_graph_refuses_named_edge_over_existing_pair() {
    let mut g = digraph("", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], a, b, Some("e2")), EdgeSlot::Refused);
    assert_eq!(g.edges.len(), 1);
    assert!(g.edges[0].attrs.is_empty());
}
#[test]
fn non_strict_keeps_parallel_edges_in_creation_order() {
    let mut g = digraph("m", false);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(1));
    assert_eq!(g.edges.len(), 2);
    assert_eq!((g.edges[0].tail, g.edges[0].head), (a, b));
    assert_eq!((g.edges[1].tail, g.edges[1].head), (a, b));
    assert_eq!(g.add_edge(&[], a, b, Some("e1")), EdgeSlot::New(2));
    assert_eq!(g.add_edge(&[], a, b, Some("e1")), EdgeSlot::Existing(2));
    assert_eq!(g.edges.len(), 3);
    assert_eq!(g.edges[2].key, "e1");
    assert_eq!(g.add_edge(&[], a, b, Some("e2")), EdgeSlot::New(3));
    let mut u = Graph::new(GraphKind::Graph, "m", false);
    let a = u.add_node(&[], "a");
    let b = u.add_node(&[], "b");
    assert_eq!(u.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(u.add_edge(&[], b, a, None), EdgeSlot::New(1));
    assert_eq!(u.edges.len(), 2);
}
#[test]
fn anonymous_edge_keys_are_unique_named_keys_are_verbatim() {
    let mut g = digraph("m", false);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(1));
    assert_ne!(g.edges[0].key, g.edges[1].key);
    assert!(!g.edges[0].is_named());
    assert!(!g.edges[1].is_named());
    assert_eq!(g.edges[0].name(), None);
    assert_eq!(g.add_edge(&[], a, b, Some("e1")), EdgeSlot::New(2));
    assert_eq!(g.edges[2].key, "e1");
    assert!(g.edges[2].is_named());
    assert_eq!(g.edges[2].name(), Some("e1"));
}
#[test]
fn node_enumeration_order_is_dict_order() {
    let mut g = digraph("", false);
    let names = ["n0", "n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8", "n9"];
    for n in names {
        g.add_node(&[], n);
    }
    let mut reference: Dict<NodeId> = Dict::new();
    for (i, n) in names.iter().enumerate() {
        reference.insert(n, i);
    }
    let from_graph: Vec<&str> = g.nodes.iter().map(|(k, _)| k).collect();
    let from_reference: Vec<&str> = reference.iter().map(|(k, _)| k).collect();
    assert_eq!(from_graph, from_reference);
    assert_ne!(
        from_graph,
        names.to_vec(),
        "cdt order happens to equal creation order; pick a set that differs"
    );
    let creation: Vec<&str> = g.iter_nodes().map(|(id, _)| g.node_name(id)).collect();
    assert_eq!(creation, names.to_vec());
}
#[test]
fn node_lookup_uses_move_to_front_so_dict_order_follows_c() {
    let (x, y) = colliding_name_pair();
    let mut g = digraph("", false);
    g.add_node(&[], &x);
    g.add_node(&[], &y);
    let before: Vec<&str> = g.nodes.iter().map(|(k, _)| k).collect();
    assert_eq!(before, [y.as_str(), x.as_str()]);
    let id = g.lookup_node(&[], &x).expect("x exists");
    assert_eq!(g.node_name(id), x);
    let after: Vec<&str> = g.nodes.iter().map(|(k, _)| k).collect();
    assert_eq!(after, [x.as_str(), y.as_str()]);
}
#[test]
fn attr_default_order_is_graph_then_subgraph_then_object() {
    let mut g = digraph("", false);
    g.set_attr(&[], AttrCat::Node, "color", "red");
    let s = g.open_subgraph(&[], Some("s"));
    g.set_attr(&[s], AttrCat::Node, "color", "blue");
    let x = g.add_node(&[s], "x");
    let y = g.add_node(&[], "y");
    assert_eq!(g.node_attr(x, "color"), Some("blue"));
    assert_eq!(g.node_attr(y, "color"), Some("red"));
    assert!(g.set_node_attr(x, "color", "pink"));
    assert_eq!(g.node_attr(x, "color"), Some("pink"));
    g.set_attr(&[], AttrCat::Graph, "rankdir", "LR");
    g.set_attr(&[s], AttrCat::Graph, "rankdir", "TB");
    assert_eq!(g.attr(&[], AttrCat::Graph, "rankdir"), Some("LR"));
    assert_eq!(g.attr(&[s], AttrCat::Graph, "rankdir"), Some("TB"));
    assert_eq!(g.attr(&[], AttrCat::Graph, "nope"), None);
    assert_eq!(g.node_attr(x, "nope"), None);
}
#[test]
fn node_default_snapshot_survives_later_redeclaration() {
    let mut g = digraph("", false);
    g.set_attr(&[], AttrCat::Node, "color", "red");
    let a = g.add_node(&[], "a");
    g.set_attr(&[], AttrCat::Node, "color", "blue");
    let b = g.add_node(&[], "b");
    assert_eq!(g.node_attr(a, "color"), Some("red"));
    assert_eq!(g.node_attr(b, "color"), Some("blue"));
    let c = g.add_node(&[], "c");
    g.set_attr(&[], AttrCat::Node, "shape", "box");
    assert_eq!(g.node_attr(c, "shape"), Some("box"));
    assert_eq!(g.node_attr(a, "shape"), Some("box"));
    let mut g2 = digraph("", false);
    let early = g2.add_node(&[], "early");
    g2.set_attr(&[], AttrCat::Node, "color", "");
    g2.set_attr(&[], AttrCat::Node, "color", "red");
    let late = g2.add_node(&[], "late");
    assert_eq!(g2.node_attr(early, "color"), Some(""));
    assert_eq!(g2.node_attr(late, "color"), Some("red"));
}
#[test]
fn graph_attr_declaration_flags_root_for_printing() {
    let mut g = digraph("", false);
    let s = g.open_subgraph(&[], Some("s"));
    g.set_attr(&[s], AttrCat::Node, "color", "");
    g.set_attr(&[s], AttrCat::Node, "color", "blue");
    assert!(!g.attr_def(&[s], AttrCat::Node, "color").unwrap().print);
    g.set_attr(&[], AttrCat::Node, "color", "red");
    assert!(g.attr_def(&[], AttrCat::Node, "color").unwrap().print);
    assert_eq!(
        g.attr_def(&[s], AttrCat::Node, "color").unwrap().defval,
        "blue"
    );
    assert_eq!(
        g.attr_def(&[], AttrCat::Node, "color").unwrap().defval,
        "red"
    );
    let merged = g.default_attrs(&[s], AttrCat::Node);
    assert_eq!(
        merged,
        vec![("color", "blue")],
        "subgraph local default must win"
    );
    let mut g2 = digraph("", false);
    let s = g2.open_subgraph(&[], Some("s"));
    g2.set_attr(&[s], AttrCat::Node, "color", "blue");
    assert_eq!(
        g2.attr_def(&[], AttrCat::Node, "color").unwrap().defval,
        "blue"
    );
    assert_eq!(
        g2.attr_def(&[s], AttrCat::Node, "color").unwrap().defval,
        "blue"
    );
}
#[test]
fn undeclared_attr_set_fails_like_agset() {
    let mut g = digraph("", false);
    let a = g.add_node(&[], "a");
    assert!(
        !g.set_node_attr(a, "color", "red"),
        "agset fails on an undeclared name"
    );
    g.set_attr(&[], AttrCat::Node, "color", "red");
    assert!(g.set_node_attr(a, "color", "red"));
    assert_eq!(g.node_attr(a, "color"), Some("red"));
}
#[test]
fn subgraph_node_lookup_is_local_first_then_parent() {
    let mut g = digraph("", false);
    let a = g.add_node(&[], "a");
    let s = g.open_subgraph(&[], Some("s"));
    assert_eq!(g.lookup_node(&[s], "a"), Some(a));
    assert_eq!(g.subgraph(&[s]).nodes.get("a"), Some(&a));
    assert_eq!(g.subgraph(&[s]).nodes.len(), 1);
    let x = g.add_node(&[s], "x");
    assert_eq!(g.lookup_node(&[], "x"), Some(x));
    assert!(g.nodes.contains_key("x"));
    assert_eq!(g.subgraph(&[s]).nodes.get("x"), Some(&x));
}
#[test]
fn named_subgraphs_merge_and_anonymous_ones_do_not() {
    let mut g = digraph("", false);
    let s1 = g.open_subgraph(&[], Some("s"));
    g.add_node(&[s1], "a");
    let s2 = g.open_subgraph(&[], Some("s"));
    assert_eq!(s1, s2, "same-named subgraphs are the same object");
    g.add_node(&[s2], "b");
    assert_eq!(g.subgraph(&[s1]).nodes.len(), 2);
    let u1 = g.open_subgraph(&[], None);
    let u2 = g.open_subgraph(&[], None);
    assert_ne!(u1, u2);
    assert!(g.subgraph(&[u1]).is_anonymous());
    assert!(g.subgraph(&[u2]).is_anonymous());
    assert!(!g.subgraph(&[s1]).is_anonymous());
    assert_eq!(g.subgraphs.len(), 3);
    let mut strict_g = digraph("", true);
    let s = strict_g.open_subgraph(&[], Some("s"));
    assert!(strict_g.subgraph(&[s]).strict());
    assert!(matches!(strict_g.subgraph(&[s]).kind(), GraphKind::Digraph));
    let inner = strict_g.open_subgraph(&[s], Some("inner"));
    assert_eq!(strict_g.subgraph(&[s, inner]).name(), "inner");
}
#[test]
fn edge_created_in_subgraph_is_installed_up_to_root() {
    let mut g = digraph("m", false);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    let s = g.open_subgraph(&[], Some("s"));
    assert_eq!(g.add_edge(&[s], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.subgraph(&[s]).edges.len(), 1);
    assert_eq!(g.edges.len(), 1, "root receives the subgraph's edge");
    assert_eq!(g.edges[0].key, g.subgraph(&[s]).edges[0].key);
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(1));
    assert_eq!(g.edges.len(), 2);
    assert_eq!(g.subgraph(&[s]).edges.len(), 1);
}
#[test]
fn strict_subgraph_edge_statement_reuses_the_root_edge() {
    let mut g = digraph("", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(0));
    let s = g.open_subgraph(&[], Some("s"));
    assert_eq!(g.add_edge(&[s], a, b, None), EdgeSlot::Existing(0));
    assert_eq!(g.subgraph(&[s]).edges.len(), 1);
    assert_eq!(g.edges.len(), 1);
    assert_eq!(
        g.subgraph(&[s]).edges[0].key,
        g.edges[0].key,
        "the very same edge object, not a copy"
    );
}
#[test]
fn edge_attrs_are_set_on_every_installed_image() {
    let mut g = digraph("m", false);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    let s = g.open_subgraph(&[], Some("s"));
    assert_eq!(g.add_edge(&[s], a, b, Some("e1")), EdgeSlot::New(0));
    assert!(!g.set_edge_attr(&[s], 0, "color", "red"), "undeclared name");
    g.set_attr(&[], AttrCat::Edge, "color", "blue");
    assert!(g.set_edge_attr(&[s], 0, "color", "red"));
    assert_eq!(g.edge_attr(&[s], 0, "color"), Some("red"));
    assert_eq!(g.edge_attr(&[], 0, "color"), Some("red"));
}
#[test]
fn edge_attr_write_reaches_sibling_subgraph_images() {
    let mut g = digraph("m", false);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, Some("e1")), EdgeSlot::New(0));
    let s1 = g.open_subgraph(&[], Some("s1"));
    assert_eq!(g.add_edge(&[s1], a, b, Some("e1")), EdgeSlot::Existing(0));
    let s2 = g.open_subgraph(&[], Some("s2"));
    assert_eq!(g.add_edge(&[s2], a, b, Some("e1")), EdgeSlot::Existing(0));
    assert_eq!(g.edges.len(), 1, "one logical edge in the root");
    assert_eq!(g.subgraph(&[s1]).edges.len(), 1);
    assert_eq!(g.subgraph(&[s2]).edges.len(), 1);
    assert_eq!(
        g.subgraph(&[s1]).edges[0].key,
        g.subgraph(&[s2]).edges[0].key
    );
    g.set_attr(&[], AttrCat::Edge, "color", "");
    g.set_attr(&[], AttrCat::Edge, "shape", "");
    assert!(g.set_edge_attr(&[s1], 0, "color", "red"));
    assert!(g.set_edge_attr(&[s2], 0, "shape", "oval"));
    for (path, who) in [(&[][..], "root"), (&[s1][..], "s1"), (&[s2][..], "s2")] {
        assert_eq!(g.edge_attr(path, 0, "color"), Some("red"), "{who} image");
        assert_eq!(g.edge_attr(path, 0, "shape"), Some("oval"), "{who} image");
    }
}
#[test]
fn graph_attrs_of_subgraph_are_snapshotted_from_parent() {
    let mut g = digraph("", false);
    g.set_attr(&[], AttrCat::Graph, "rankdir", "LR");
    let s = g.open_subgraph(&[], Some("s"));
    g.set_attr(&[], AttrCat::Graph, "rankdir", "TB");
    assert_eq!(g.attr(&[s], AttrCat::Graph, "rankdir"), Some("LR"));
    assert_eq!(g.attr(&[], AttrCat::Graph, "rankdir"), Some("TB"));
    let mut g2 = digraph("", false);
    let s = g2.open_subgraph(&[], Some("s"));
    g2.set_attr(&[], AttrCat::Graph, "rankdir", "");
    g2.set_attr(&[], AttrCat::Graph, "rankdir", "LR");
    assert_eq!(g2.attr(&[s], AttrCat::Graph, "rankdir"), Some(""));
}
fn scan_edge(
    g: &Graph,
    path: &[usize],
    tail: NodeId,
    head: NodeId,
    key: Option<&str>,
) -> Option<usize> {
    g.subgraph(path)
        .edges
        .iter()
        .position(|e| e.tail == tail && e.head == head && key.is_none_or(|k| e.key == k))
}
#[test]
fn edge_probe_matches_the_linear_scan_across_pushes_and_retains() {
    let mut g = digraph("", false);
    let mk = |g: &mut Graph, name: &str| g.add_node(&[], name);
    let (a, b, c) = (mk(&mut g, "a"), mk(&mut g, "b"), mk(&mut g, "c"));
    let mut slots = Vec::new();
    let stmts: [(NodeId, NodeId, Option<&str>); 9] = [
        (a, b, None),
        (a, b, None),
        (b, a, None),
        (a, b, Some("k")),
        (a, b, Some("k2")),
        (b, c, None),
        (c, a, Some("back")),
        (a, c, None),
        (c, a, None),
    ];
    for (t, h, k) in stmts {
        slots.push(g.add_edge(&[], t, h, k));
    }
    let s = g.open_subgraph(&[], Some("s"));
    assert!(matches!(
        g.add_edge(&[s], a, b, Some("k")),
        EdgeSlot::Existing(_)
    ));
    let paths: [&[usize]; 2] = [&[], &[s]];
    for path in paths {
        for (t, h, k) in stmts {
            for probe in [k, Some("zz"), None] {
                assert_eq!(
                    g.find_edge(path, t, h, probe),
                    scan_edge(&g, path, t, h, probe),
                    "probe {t}->{h} key {probe:?} at path {path:?}"
                );
            }
            assert_eq!(
                g.find_edge(path, h, t, k),
                scan_edge(&g, path, h, t, k),
                "reverse probe {h}->{t} key {k:?}"
            );
        }
    }
    assert!(slots.iter().all(|s| matches!(s, EdgeSlot::New(_))));
    g.retain_edges(|e| !(e.tail == a && e.head == b));
    let fresh = g.add_edge(&[], b, c, None);
    assert!(matches!(fresh, EdgeSlot::New(_)));
    let keys = [
        (a, b, None),
        (a, b, Some("k")),
        (b, a, None),
        (b, c, None),
        (b, c, Some("zz")),
        (c, a, Some("back")),
        (c, a, None),
        (a, c, None),
    ];
    for (t, h, k) in keys {
        assert_eq!(
            g.find_edge(&[], t, h, k),
            scan_edge(&g, &[], t, h, k),
            "post-retain probe {t}->{h} key {k:?}"
        );
    }
    assert_eq!(
        g.find_edge(&[s], c, a, Some("back")),
        scan_edge(&g, &[s], c, a, Some("back"))
    );
}
#[test]
fn edge_refusal_and_existing_slots_survive_the_index() {
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let (a, b) = (g.add_node(&[], "a"), g.add_node(&[], "b"));
    let first = g.add_edge(&[], a, b, None);
    let again = g.add_edge(&[], a, b, None);
    let (EdgeSlot::New(i), EdgeSlot::Existing(j)) = (first, again) else {
        panic!("strict dedup broke: {first:?} {again:?}");
    };
    assert_eq!(i, j);
    assert!(matches!(
        g.add_edge(&[], a, b, Some("named")),
        EdgeSlot::Refused
    ));
    let mut u = Graph::new(GraphKind::Graph, "", false);
    let (a, b) = (u.add_node(&[], "a"), u.add_node(&[], "b"));
    let fwd = u.add_edge(&[], a, b, Some("k"));
    let rev = u.add_edge(&[], b, a, Some("k"));
    let (EdgeSlot::New(i), EdgeSlot::Existing(j)) = (fwd, rev) else {
        panic!("undirected merge broke: {fwd:?} {rev:?}");
    };
    assert_eq!(i, j);
}
#[test]
fn delete_node_leaves_the_arena_but_not_the_live_view() {
    let mut g = digraph("G", false);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    let c = g.add_node(&[], "c");
    let sub = g.open_subgraph(&[], Some("cluster_x"));
    g.add_node(&[sub], "a");
    g.add_edge(&[], a, b, None);
    g.add_edge(&[], b, c, None);
    assert_eq!(g.node_live(), vec![true, true, true]);
    g.delete_node_everywhere(b);
    assert_eq!(g.n_nodes(), 3, "the arena keeps the record");
    assert_eq!(
        g.iter_nodes().map(|(i, _)| i).collect::<Vec<_>>(),
        vec![a, b, c]
    );
    assert_eq!(
        g.iter_live_nodes().map(|(i, _)| i).collect::<Vec<_>>(),
        vec![a, c],
        "agfstnode walks the root dict"
    );
    assert_eq!(g.node_live(), vec![true, false, true]);
    assert!(g.edges.is_empty());
    assert!(g.subgraph(&[sub]).edges.is_empty());
}
