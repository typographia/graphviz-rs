//! Tests for `graphviz::cgraph::model` — the cgraph object model (graphs,
//! nodes, edges, subgraphs, attributes) on top of the cdt `Dict`.
//!
//! Semantics are pinned against `lib/cgraph/{graph.c,node.c,edge.c,attr.c,
//! subg.c,imap.c}` (16.1.0); the behaviour cited in comments was confirmed
//! against the reference binary (`cross-validate/ref-root/bin/dot -Tcanon`)
//! with the probe input shown. Dedup/snapshot rules that only show up in
//! output ordering are the ones the canonical writer (and renderer) build on.

use graphviz::cdt::{Dict, dtstrhash};
use graphviz::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind, NodeId};

/// A pair of distinct names sharing a cdt hash bucket, so a `Dict` lookup of
/// the first-inserted one hits a non-head chain element (the move-to-front
/// case).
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

// ---------------------------------------------------------------------------
// edges: strict dedup, parallel edges, ordering
// ---------------------------------------------------------------------------

#[test]
fn strict_digraph_keeps_one_edge_per_direction() {
    // `strict digraph {a->b; a->b}` -> one `a -> b` (ref binary probe)
    let mut g = digraph("", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::Existing(0));
    assert_eq!(g.edges.len(), 1);

    // a strict self loop dedups the same way (`strict digraph {a->a; a->a}`)
    assert_eq!(g.add_edge(&[], a, a, None), EdgeSlot::New(1));
    assert_eq!(g.add_edge(&[], a, a, None), EdgeSlot::Existing(1));
    assert_eq!(g.edges.len(), 2);

    // the reverse direction is a different edge in a digraph
    assert_eq!(g.add_edge(&[], b, a, None), EdgeSlot::New(2));
    assert_eq!(g.edges.len(), 3);
}

#[test]
fn strict_undirected_dedup_is_symmetric() {
    // `strict graph {a--b; b--a}` -> one `a -- b`
    let mut g = Graph::new(GraphKind::Graph, "", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], b, a, None), EdgeSlot::Existing(0));
    assert_eq!(g.edges.len(), 1);
}

#[test]
fn strict_graph_refuses_named_edge_over_existing_pair() {
    // `strict digraph {a->b; a->b [key=e2]}` -> one anonymous `a -> b`; the
    // second statement creates nothing, so its attributes are never applied
    // (edge.c ok_to_make_edge refuses when any t->h edge exists).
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
    // `digraph m {a->b; a->b}` -> two `a -> b` lines, in order
    let mut g = digraph("m", false);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(1));
    assert_eq!(g.edges.len(), 2);
    assert_eq!((g.edges[0].tail, g.edges[0].head), (a, b));
    assert_eq!((g.edges[1].tail, g.edges[1].head), (a, b));

    // named (keyed) edges dedup by (tail, head, key) in non-strict graphs too
    // (`digraph m {a->b [key=e1,x=1]; a->b [key=e1,x=2]}` -> one edge)
    assert_eq!(g.add_edge(&[], a, b, Some("e1")), EdgeSlot::New(2));
    assert_eq!(g.add_edge(&[], a, b, Some("e1")), EdgeSlot::Existing(2));
    assert_eq!(g.edges.len(), 3);
    assert_eq!(g.edges[2].key, "e1");
    // ... while a different key is a different edge
    assert_eq!(g.add_edge(&[], a, b, Some("e2")), EdgeSlot::New(3));

    // reversed anonymous edges in a non-strict undirected graph stay distinct
    // (`graph m {a--b; b--a}` -> two edges)
    let mut u = Graph::new(GraphKind::Graph, "m", false);
    let a = u.add_node(&[], "a");
    let b = u.add_node(&[], "b");
    assert_eq!(u.add_edge(&[], a, b, None), EdgeSlot::New(0));
    assert_eq!(u.add_edge(&[], b, a, None), EdgeSlot::New(1));
    assert_eq!(u.edges.len(), 2);
}

#[test]
fn anonymous_edge_keys_are_unique_named_keys_are_verbatim() {
    // cgraph gives every anonymous edge its own id (idmap odd counter), so two
    // anonymous a->b edges never collide; named edges share the id of their
    // name. The model encodes that in `Edge::key`.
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

// ---------------------------------------------------------------------------
// nodes: enumeration order
// ---------------------------------------------------------------------------

#[test]
fn node_enumeration_order_is_dict_order() {
    // the brief pins node enumeration to the Dict's (cdt bucket) order, which
    // is not the creation order; both views are available and both are
    // deterministic.
    let mut g = digraph("", false);
    let names = ["n0", "n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8", "n9"];
    for n in names {
        g.add_node(&[], n);
    }

    // an independent Dict fed the same inserts must enumerate identically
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

    // creation order is the cgraph `n_seq` (AGSEQ) analogue
    let creation: Vec<&str> = g.iter_nodes().map(|(_, n)| n.name.as_str()).collect();
    assert_eq!(creation, names.to_vec());
}

#[test]
fn node_lookup_uses_move_to_front_so_dict_order_follows_c() {
    // cgraph probes its node table on every node statement (dtsearch), and
    // that reorders the chains the enumeration walks; the model's lookups must
    // be visible in `nodes`' iteration order.
    let (x, y) = colliding_name_pair();
    let mut g = digraph("", false);
    g.add_node(&[], &x); // x first, so the prepended y is the chain head ...
    g.add_node(&[], &y); // ... and x is the non-head element
    let before: Vec<&str> = g.nodes.iter().map(|(k, _)| k).collect();
    assert_eq!(before, [y.as_str(), x.as_str()]);

    // a node statement for x moves it to the front of its bucket
    let id = g.lookup_node(&[], &x).expect("x exists");
    assert_eq!(g.node(id).name, x);
    let after: Vec<&str> = g.nodes.iter().map(|(k, _)| k).collect();
    assert_eq!(after, [x.as_str(), y.as_str()]);
}

// ---------------------------------------------------------------------------
// attributes: default merge order and snapshots
// ---------------------------------------------------------------------------

#[test]
fn attr_default_order_is_graph_then_subgraph_then_object() {
    let mut g = digraph("", false);
    g.set_attr(&[], AttrCat::Node, "color", "red");
    let s = g.open_subgraph(&[], Some("s"));
    g.set_attr(&[s], AttrCat::Node, "color", "blue");

    // a node created in the subgraph snapshots the subgraph default, a node
    // created at the root the root default
    let x = g.add_node(&[s], "x");
    let y = g.add_node(&[], "y");
    assert_eq!(g.node_attr(x, "color"), Some("blue"));
    assert_eq!(g.node_attr(y, "color"), Some("red"));

    // the object's own value beats every default
    assert!(g.set_node_attr(x, "color", "pink"));
    assert_eq!(g.node_attr(x, "color"), Some("pink"));

    // graph-kind: the root default, then the subgraph's own value over it
    g.set_attr(&[], AttrCat::Graph, "rankdir", "LR");
    g.set_attr(&[s], AttrCat::Graph, "rankdir", "TB");
    assert_eq!(g.attr(&[], AttrCat::Graph, "rankdir"), Some("LR"));
    assert_eq!(g.attr(&[s], AttrCat::Graph, "rankdir"), Some("TB"));

    // an undeclared name is None everywhere (agget returns NULL)
    assert_eq!(g.attr(&[], AttrCat::Graph, "nope"), None);
    assert_eq!(g.node_attr(x, "nope"), None);
}

#[test]
fn node_default_snapshot_survives_later_redeclaration() {
    // `digraph {node [color=red]; a; node [color=blue]; b}` writes
    // `a [color=red]` and nothing for b: an object's value is fixed when it is
    // created, re-declaring a default only affects objects created after it.
    let mut g = digraph("", false);
    g.set_attr(&[], AttrCat::Node, "color", "red");
    let a = g.add_node(&[], "a");
    g.set_attr(&[], AttrCat::Node, "color", "blue");
    let b = g.add_node(&[], "b");
    assert_eq!(g.node_attr(a, "color"), Some("red"));
    assert_eq!(g.node_attr(b, "color"), Some("blue"));

    // objects that already exist when an attribute is first declared receive
    // the declared value (attr.c addattr)
    let c = g.add_node(&[], "c");
    g.set_attr(&[], AttrCat::Node, "shape", "box");
    assert_eq!(g.node_attr(c, "shape"), Some("box"));
    assert_eq!(g.node_attr(a, "shape"), Some("box"));

    // the parser declares every attribute with an empty default first
    // (grammar.y bindattrs), so `a; node [color=red]` leaves a with ""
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
    // attr.c/attrstmt: `sym->print` is set only for declarations made at the
    // root graph, and write.c uses it to decide whether a default is emitted.
    // The parser declares every attribute twice (grammar.y: bindattrs with an
    // empty default, then attrstmt with the value); a single declaration in a
    // subgraph becomes a root-level one, like C's one-call `agattr_text`.
    let mut g = digraph("", false);
    let s = g.open_subgraph(&[], Some("s"));
    g.set_attr(&[s], AttrCat::Node, "color", "");
    g.set_attr(&[s], AttrCat::Node, "color", "blue");
    assert!(!g.attr_def(&[s], AttrCat::Node, "color").unwrap().print);
    g.set_attr(&[], AttrCat::Node, "color", "red");
    assert!(g.attr_def(&[], AttrCat::Node, "color").unwrap().print);

    // subgraph defaults shadow the root's for lookups through the subgraph
    assert_eq!(
        g.attr_def(&[s], AttrCat::Node, "color").unwrap().defval,
        "blue"
    );
    assert_eq!(
        g.attr_def(&[], AttrCat::Node, "color").unwrap().defval,
        "red"
    );

    // merged view: locals shadow ancestors, name-sorted (the writer's dict
    // order)
    let merged = g.default_attrs(&[s], AttrCat::Node);
    assert_eq!(
        merged,
        vec![("color", "blue")],
        "subgraph local default must win"
    );

    // a single subgraph declaration of an unknown name is a root-level one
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

// ---------------------------------------------------------------------------
// subgraphs: node scoping, merging, anonymity
// ---------------------------------------------------------------------------

#[test]
fn subgraph_node_lookup_is_local_first_then_parent() {
    let mut g = digraph("", false);
    let a = g.add_node(&[], "a");
    let s = g.open_subgraph(&[], Some("s"));

    // `a` lives at the root; asking the subgraph finds it through the parent
    // chain (agsubnode) and installs the subgraph's image of it
    assert_eq!(g.lookup_node(&[s], "a"), Some(a));
    assert_eq!(g.subgraph(&[s]).nodes.get("a"), Some(&a));
    assert_eq!(g.subgraph(&[s]).nodes.len(), 1);

    // a node created in the subgraph is installed up to the root
    // (installnodetoroot), so the root sees it too
    let x = g.add_node(&[s], "x");
    assert_eq!(g.lookup_node(&[], "x"), Some(x));
    assert!(g.nodes.contains_key("x"));
    assert_eq!(g.subgraph(&[s]).nodes.get("x"), Some(&x));
}

#[test]
fn named_subgraphs_merge_and_anonymous_ones_do_not() {
    // `digraph {subgraph s {a}; subgraph s {b}}` -> one subgraph s with a, b
    let mut g = digraph("", false);
    let s1 = g.open_subgraph(&[], Some("s"));
    g.add_node(&[s1], "a");
    let s2 = g.open_subgraph(&[], Some("s"));
    assert_eq!(s1, s2, "same-named subgraphs are the same object");
    g.add_node(&[s2], "b");
    assert_eq!(g.subgraph(&[s1]).nodes.len(), 2);

    // `digraph {subgraph {a}; subgraph {a}}` -> two distinct anonymous
    // subgraphs (each with its own local name)
    let u1 = g.open_subgraph(&[], None);
    let u2 = g.open_subgraph(&[], None);
    assert_ne!(u1, u2);
    assert!(g.subgraph(&[u1]).is_anonymous());
    assert!(g.subgraph(&[u2]).is_anonymous());
    assert!(!g.subgraph(&[s1]).is_anonymous());
    assert_eq!(g.subgraphs.len(), 3);

    // subgraphs inherit the enclosing descriptor and keep creation order
    let mut strict_g = digraph("", true);
    let s = strict_g.open_subgraph(&[], Some("s"));
    assert!(strict_g.subgraph(&[s]).strict);
    assert!(matches!(strict_g.subgraph(&[s]).kind, GraphKind::Digraph));

    // nested paths address deeper subgraphs
    let inner = strict_g.open_subgraph(&[s], Some("inner"));
    assert_eq!(strict_g.subgraph(&[s, inner]).name, "inner");
}

// ---------------------------------------------------------------------------
// edges in subgraphs: installation up the ancestor chain
// ---------------------------------------------------------------------------

#[test]
fn edge_created_in_subgraph_is_installed_up_to_root() {
    // installedge() walks from the creating graph to the root, stopping at the
    // first graph that already holds the edge
    let mut g = digraph("m", false);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    let s = g.open_subgraph(&[], Some("s"));
    assert_eq!(g.add_edge(&[s], a, b, None), EdgeSlot::New(0));
    assert_eq!(g.subgraph(&[s]).edges.len(), 1);
    assert_eq!(g.edges.len(), 1, "root receives the subgraph's edge");
    assert_eq!(g.edges[0].key, g.subgraph(&[s]).edges[0].key);

    // the same statement at the root is a *different* anonymous edge (its own
    // id), so the root now holds two and the subgraph still one
    assert_eq!(g.add_edge(&[], a, b, None), EdgeSlot::New(1));
    assert_eq!(g.edges.len(), 2);
    assert_eq!(g.subgraph(&[s]).edges.len(), 1);
}

#[test]
fn strict_subgraph_edge_statement_reuses_the_root_edge() {
    // `strict digraph {a->b; subgraph s {a->b}}` -> a single edge, present in
    // both graphs (the subgraph's wildcard probe hits the root's edge)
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
    // one logical edge, several Vec images: attribute writes go through the
    // model so every image stays in sync
    let mut g = digraph("m", false);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    let s = g.open_subgraph(&[], Some("s"));
    assert_eq!(g.add_edge(&[s], a, b, Some("e1")), EdgeSlot::New(0));

    assert!(!g.set_edge_attr(&[s], 0, "color", "red"), "undeclared name");
    g.set_attr(&[], AttrCat::Edge, "color", "blue");
    assert!(g.set_edge_attr(&[s], 0, "color", "red"));
    assert_eq!(g.edge_attr(&[s], 0, "color"), Some("red"));
    // the root's image of the same edge sees the write
    assert_eq!(g.edge_attr(&[], 0, "color"), Some("red"));
}

#[test]
fn edge_attr_write_reaches_sibling_subgraph_images() {
    // one logical edge can be installed in several *sibling* subgraphs via the
    // root probe:
    //   digraph m {a; b; a->b [key=e1];
    //              subgraph s1 {a->b [key=e1, color=red]};
    //              subgraph s2 {a->b [key=e1, shape=oval]}}
    // writes `color=red` and `shape=oval` on the *same* edge (ref binary
    // probe: canon emits both together on one `a -> b`), so a write through
    // one image must be visible from the root and both siblings.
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

    // write through s1's image, then through s2's
    assert!(g.set_edge_attr(&[s1], 0, "color", "red"));
    assert!(g.set_edge_attr(&[s2], 0, "shape", "oval"));

    for (path, who) in [(&[][..], "root"), (&[s1][..], "s1"), (&[s2][..], "s2")] {
        assert_eq!(g.edge_attr(path, 0, "color"), Some("red"), "{who} image");
        assert_eq!(g.edge_attr(path, 0, "shape"), Some("oval"), "{who} image");
    }
}

#[test]
fn graph_attrs_of_subgraph_are_snapshotted_from_parent() {
    // `digraph {rankdir=LR; subgraph s {}; rankdir=TB}` writes
    // `graph [rankdir=LR]` inside s: a subgraph's own values are fixed at
    // creation, and re-declaring the parent default does not touch them
    let mut g = digraph("", false);
    g.set_attr(&[], AttrCat::Graph, "rankdir", "LR");
    let s = g.open_subgraph(&[], Some("s"));
    g.set_attr(&[], AttrCat::Graph, "rankdir", "TB");
    assert_eq!(g.attr(&[s], AttrCat::Graph, "rankdir"), Some("LR"));
    assert_eq!(g.attr(&[], AttrCat::Graph, "rankdir"), Some("TB"));

    // re-declaring a graph default pins existing child subgraphs to their own
    // value (attr.c unviewsubgraphsattr)
    let mut g2 = digraph("", false);
    let s = g2.open_subgraph(&[], Some("s"));
    g2.set_attr(&[], AttrCat::Graph, "rankdir", "");
    g2.set_attr(&[], AttrCat::Graph, "rankdir", "LR");
    assert_eq!(g2.attr(&[s], AttrCat::Graph, "rankdir"), Some(""));
}

// ---------------------------------------------------------------------------
// T9-C F4: the edge probe index (Graph::find_edge / push_edge / retain_edges)
// ---------------------------------------------------------------------------

/// The pre-F4 linear scan `edge_position` replaced — the reference answer
/// every probe must reproduce, whatever the index's state.
fn scan_edge(g: &Graph, path: &[usize], tail: NodeId, head: NodeId, key: Option<&str>) -> Option<usize> {
    g.subgraph(path)
        .edges
        .iter()
        .position(|e| e.tail == tail && e.head == head && key.is_none_or(|k| e.key == k))
}

#[test]
fn edge_probe_matches_the_linear_scan_across_pushes_and_retains() {
    // parallels + named keys + reverse orientations, probed through pushes,
    // subgraph installs, a retain (positions shift) and a post-retain push
    // (the index is invalid until the next probe).
    let mut g = digraph("", false);
    let mk = |g: &mut Graph, name: &str| g.add_node(&[], name);
    let (a, b, c) = (mk(&mut g, "a"), mk(&mut g, "b"), mk(&mut g, "c"));

    let mut slots = Vec::new();
    let stmts: [(NodeId, NodeId, Option<&str>); 9] = [
        (a, b, None),
        (a, b, None),            // parallel, distinct anon key
        (b, a, None),
        (a, b, Some("k")),       // named edge over the same pair
        (a, b, Some("k2")),
        (b, c, None),
        (c, a, Some("back")),
        (a, c, None),
        (c, a, None),            // parallel to a named edge, anon key
    ];
    for (t, h, k) in stmts {
        slots.push(g.add_edge(&[], t, h, k));
    }
    let s = g.open_subgraph(&[], Some("s"));
    // the first root statement's edge installed into a subgraph (subedge)
    assert!(matches!(g.add_edge(&[s], a, b, Some("k")), EdgeSlot::Existing(_)));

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
            // the reversed-pair probes add_edge issues (undirected shapes)
            assert_eq!(
                g.find_edge(path, h, t, k),
                scan_edge(&g, path, h, t, k),
                "reverse probe {h}->{t} key {k:?}"
            );
        }
    }
    assert!(slots.iter().all(|s| matches!(s, EdgeSlot::New(_))));

    // retain: every edge over (a, b) drops, positions shift, and the index
    // must answer identically afterwards — including a push that lands
    // while the index is still invalid
    g.retain_edges(|e| !(e.tail == a && e.head == b));
    let fresh = g.add_edge(&[], b, c, None);
    assert!(matches!(fresh, EdgeSlot::New(_)));
    let keys = [(a, b, None), (a, b, Some("k")), (b, a, None), (b, c, None),
        (b, c, Some("zz")), (c, a, Some("back")), (c, a, None), (a, c, None)];
    for (t, h, k) in keys {
        assert_eq!(
            g.find_edge(&[], t, h, k),
            scan_edge(&g, &[], t, h, k),
            "post-retain probe {t}->{h} key {k:?}"
        );
    }
    // the subgraph's images shifted with it
    assert_eq!(
        g.find_edge(&[s], c, a, Some("back")),
        scan_edge(&g, &[s], c, a, Some("back"))
    );
}

#[test]
fn edge_refusal_and_existing_slots_survive_the_index() {
    // strict graphs probe the wildcard both ways and refuse the second
    // edge over a pair (ok_to_make_edge) — the refusal ORDER (local,
    // reversed, root, then the strict guard) decides which slot a
    // statement binds to, so the index must serve it verbatim.
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let (a, b) = (g.add_node(&[], "a"), g.add_node(&[], "b"));
    let first = g.add_edge(&[], a, b, None);
    let again = g.add_edge(&[], a, b, None);
    let (EdgeSlot::New(i), EdgeSlot::Existing(j)) = (first, again) else {
        panic!("strict dedup broke: {first:?} {again:?}");
    };
    assert_eq!(i, j);
    assert!(matches!(g.add_edge(&[], a, b, Some("named")), EdgeSlot::Refused));

    // an undirected graph adopts the reverse statement's edge
    let mut u = Graph::new(GraphKind::Graph, "", false);
    let (a, b) = (u.add_node(&[], "a"), u.add_node(&[], "b"));
    let fwd = u.add_edge(&[], a, b, Some("k"));
    let rev = u.add_edge(&[], b, a, Some("k"));
    let (EdgeSlot::New(i), EdgeSlot::Existing(j)) = (fwd, rev) else {
        panic!("undirected merge broke: {fwd:?} {rev:?}");
    };
    assert_eq!(i, j);
}

// ---------------------------------------------------------------------------
// deletion vs the live view (neato's -x Reduce)
// ---------------------------------------------------------------------------

/// `agdelete(G_root, n)` leaves the arena slot behind (engines index side
/// tables by `NodeId`), so the two enumerations must disagree afterwards:
/// `iter_nodes` keeps creation order over the arena, `iter_live_nodes`
/// is `agfstnode`'s view.  Probed against `dot -Kneato -x`, where the
/// deletion comes from `scan_graph_mode` (stuff.c:216-227).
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

    // a's image lives in the cluster too; the deletion clears every level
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
    // the incident edges left every level's list
    assert!(g.edges.is_empty());
    assert!(g.subgraph(&[sub]).edges.is_empty());
}
