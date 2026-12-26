//! DOT TextFrontend (dot/graphviz/gv) and Graph <-> Drawing IR bridge tests.
use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, TextFrontend,
    print_generic, semantic_hash, text_to_ir, verify_module,
};
use graphviz::cgraph::model::{AttrList, Graph, GraphKind};
use graphviz::cgraph::parser::parse_dot;
use graphviz::cgraph::write::agwrite;
use graphviz::ir_frontend::{DotFrontend, graph_to_module, module_to_graph, register_dot_frontend};

fn registry() -> FrontendRegistry {
    let mut reg = FrontendRegistry::new();
    register_dot_frontend(&mut reg).expect("register dot");
    reg
}

fn parse_module(name: &str, source: &str) -> Module {
    let reg = registry();
    let module = reg
        .parse(name, source, &FrontendOptions::default())
        .expect("dot parse");
    verify_module(&module).expect("verified module");
    module
}

fn dot_module(source: &str) -> Module {
    parse_module("dot", source)
}

fn document(module: &Module) -> &Operation {
    module
        .ops
        .iter()
        .find(|op| op.name == "diagram.document")
        .expect("diagram.document")
}

fn body_ops(module: &Module) -> &[Operation] {
    &document(module).regions[0].ops
}

fn ops_named<'a>(module: &'a Module, name: &'a str) -> Vec<&'a Operation> {
    body_ops(module)
        .iter()
        .filter(|op| op.name == name)
        .collect()
}

fn body<'a>(op: &'a Operation) -> &'a std::collections::BTreeMap<String, Attr> {
    let attr = match op.name.as_str() {
        "diagram.cluster" => "dot_graph",
        "diagram.node" => "dot_node",
        "diagram.edge" => "dot_edge",
        _ => "body",
    };
    match op.attrs.get(attr) {
        Some(Attr::Dict(map)) => map,
        other => panic!("{} missing {attr} dict: {other:?}", op.name),
    }
}

fn dot_key(key: &str) -> &str {
    match key {
        "dot_name" => "name",
        "dot_label_kind" => "label_kind",
        "dot_label_html" => "label_html",
        "dot_memberships" => "memberships",
        "dot_scope" => "scope",
        "dot_ports" => "ports",
        "dot_node_attributes" => "node_attributes",
        "dot_own_attributes" => "own_attributes",
        other => other,
    }
}

fn body_str<'a>(op: &'a Operation, key: &str) -> &'a str {
    match body(op).get(dot_key(key)) {
        Some(Attr::Str(value)) => value,
        other => panic!("{} body.{key} not str: {other:?}", op.name),
    }
}

fn dot_attr<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    let map = body(op);
    let Attr::Array(items) = map.get("attributes")? else {
        return None;
    };
    for item in items {
        let Attr::Dict(entry) = item else {
            continue;
        };
        if matches!(entry.get("name"), Some(Attr::Str(name)) if name == key) {
            return match entry.get("value") {
                Some(Attr::Str(value)) => Some(value),
                _ => None,
            };
        }
    }
    None
}

fn dot_graph_attr<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    let map = body(op);
    for bucket in ["own_attributes", "graph_attributes"] {
        let Attr::Array(items) = map.get(bucket)? else {
            continue;
        };
        for item in items {
            let Attr::Dict(entry) = item else {
                continue;
            };
            if matches!(entry.get("name"), Some(Attr::Str(name)) if name == key) {
                return match entry.get("value") {
                    Some(Attr::Str(value)) => Some(value),
                    _ => None,
                };
            }
        }
    }
    None
}

fn attr_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value),
        _ => None,
    }
}

fn attr_dict<'a>(op: &'a Operation, key: &str) -> &'a std::collections::BTreeMap<String, Attr> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => map,
        other => panic!("{} attr {key} not dict: {other:?}", op.name),
    }
}

fn node_by_name<'a>(module: &'a Module, name: &str) -> &'a Operation {
    ops_named(module, "diagram.node")
        .into_iter()
        .find(|op| body_str(op, "dot_name") == name)
        .unwrap_or_else(|| panic!("node {name} not found"))
}

fn cluster_by_id<'a>(module: &'a Module, id: &str) -> &'a Operation {
    ops_named(module, "diagram.cluster")
        .into_iter()
        .find(|op| attr_str(op, "id") == Some(id))
        .unwrap_or_else(|| panic!("cluster {id} not found"))
}

fn attrlist_defs(list: &AttrList) -> Vec<(String, String, bool, bool)> {
    list.iter()
        .map(|d| (d.name.to_string(), d.defval.to_string(), d.print, d.html))
        .collect()
}

fn compare_attrlist(a: &AttrList, b: &AttrList, where_: &str) {
    assert_eq!(
        attrlist_defs(a),
        attrlist_defs(b),
        "attrlist differs at {where_}"
    );
}

fn membership(g: &Graph) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = g
        .nodes
        .iter()
        .map(|(key, id)| (key.to_string(), *id))
        .collect();
    out.sort();
    out
}

fn compare_graphs(a: &Graph, b: &Graph, where_: &str) {
    assert_eq!(a.kind(), b.kind(), "kind at {where_}");
    assert_eq!(a.name(), b.name(), "name at {where_}");
    assert_eq!(a.name_html(), b.name_html(), "name_html at {where_}");
    assert_eq!(a.strict(), b.strict(), "strict at {where_}");
    assert_eq!(a.seq(), b.seq(), "seq at {where_}");
    assert_eq!(
        a.parse_events(),
        b.parse_events(),
        "parse_events at {where_}"
    );
    assert_eq!(
        a.cmd_graph_attrs(),
        b.cmd_graph_attrs(),
        "cmd attrs at {where_}"
    );
    compare_attrlist(&a.attrs.graph, &b.attrs.graph, &format!("{where_}.graph"));
    compare_attrlist(&a.attrs.node, &b.attrs.node, &format!("{where_}.node"));
    compare_attrlist(&a.attrs.edge, &b.attrs.edge, &format!("{where_}.edge"));
    compare_attrlist(&a.attrs.own, &b.attrs.own, &format!("{where_}.own"));
    assert_eq!(membership(a), membership(b), "nodes dict at {where_}");
    let an: Vec<_> = a.iter_nodes().collect();
    let bn: Vec<_> = b.iter_nodes().collect();
    assert_eq!(an.len(), bn.len(), "node count at {where_}");
    for ((aid, anode), (bid, bnode)) in an.iter().zip(bn.iter()) {
        assert_eq!(aid, bid, "node id at {where_}");
        assert_eq!(
            a.node_name(*aid),
            b.node_name(*bid),
            "node name at {where_}"
        );
        assert_eq!(
            a.node_html(*aid),
            b.node_html(*bid),
            "node html at {where_}"
        );
        compare_attrlist(
            &anode.attrs,
            &bnode.attrs,
            &format!("{where_}.node[{}]", a.node_name(*aid)),
        );
    }
    assert_eq!(a.edges.len(), b.edges.len(), "edge count at {where_}");
    for (i, (ae, be)) in a.edges.iter().zip(b.edges.iter()).enumerate() {
        assert_eq!(ae.tail, be.tail, "edge.tail[{i}] at {where_}");
        assert_eq!(ae.head, be.head, "edge.head[{i}] at {where_}");
        assert_eq!(ae.key, be.key, "edge.key[{i}] at {where_}");
        compare_attrlist(&ae.attrs, &be.attrs, &format!("{where_}.edge[{i}]"));
    }
    assert_eq!(
        a.subgraphs.len(),
        b.subgraphs.len(),
        "subgraph count at {where_}"
    );
    for (i, (asub, bsub)) in a.subgraphs.iter().zip(b.subgraphs.iter()).enumerate() {
        compare_graphs(asub, bsub, &format!("{where_}.subgraph[{i}]"));
    }
}

fn roundtrip(source: &str) -> (Graph, Module, Graph) {
    let original = parse_dot(source).expect("reference parse");
    let module = dot_module(source);
    let restored = module_to_graph(&module).expect("reconstruct graph");
    compare_graphs(&original, &restored, source);
    // Canonical DOT writer must produce the same bytes.
    let mut a = Vec::new();
    agwrite(&original, &mut a).expect("write original");
    let mut b = Vec::new();
    agwrite(&restored, &mut b).expect("write restored");
    assert_eq!(String::from_utf8(a).unwrap(), String::from_utf8(b).unwrap());
    (original, module, restored)
}

#[test]
fn registry_registers_dot_and_aliases() {
    let mut reg = FrontendRegistry::new();
    register_dot_frontend(&mut reg).expect("register");
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.canonical_ids(), vec!["dot"]);
    for name in ["dot", "graphviz", "gv", "GRAPHVIZ", " dot "] {
        let frontend = reg.resolve(name).expect("resolve alias");
        assert_eq!(frontend.id(), "dot");
        assert_eq!(frontend.dialect(), "diagram");
        assert_eq!(frontend.aliases(), &["graphviz", "gv"]);
        let module = reg
            .parse(name, "digraph { a -> b }", &FrontendOptions::default())
            .expect("parse alias");
        verify_module(&module).expect("verified");
    }
    let module = text_to_ir(&reg, "gv", "digraph { a -> b }").expect("text_to_ir gv");
    assert_eq!(document(&module).attrs.get("kind"), Some(&Attr::str("dot")));
}

#[test]
fn registry_rejects_duplicate_registration() {
    let mut reg = registry();
    let err = register_dot_frontend(&mut reg).expect_err("duplicate must fail");
    assert_eq!(err.frontend, "dot");
}

#[test]
fn minimal_graph_projects_document_page_node_edge() {
    let module = dot_module("digraph G { a -> b }");
    let doc = document(&module);
    assert_eq!(doc.attrs.get("kind"), Some(&Attr::str("dot")));
    assert_eq!(doc.attrs.get("name"), Some(&Attr::str("G")));
    assert_eq!(doc.attrs.get("source_frontend"), Some(&Attr::str("dot")));
    assert_eq!(doc.regions.len(), 1);
    let ops = body_ops(&module);
    assert_eq!(ops[0].name, "diagram.page");
    assert_eq!(ops[0].attrs.get("id"), Some(&Attr::str("page:0")));
    assert_eq!(ops_named(&module, "diagram.cluster").len(), 1);
    assert_eq!(ops_named(&module, "diagram.node").len(), 2);
    let edges = ops_named(&module, "diagram.edge");
    assert_eq!(edges.len(), 1);
    let edge = edges[0];
    assert_eq!(attr_str(edge, "edge_kind"), Some("directed"));
    assert_eq!(edge.operands.len(), 2);
    let ids = drawing_ir::semantics::value_id_map(&module);
    assert_eq!(
        drawing_ir::semantics::edge_endpoint_id(edge, 0, &ids),
        Some("node:0")
    );
    assert_eq!(
        drawing_ir::semantics::edge_endpoint_id(edge, 1, &ids),
        Some("node:1")
    );
    assert_eq!(attr_str(edge, "name"), Some("%1"));
    let a = node_by_name(&module, "a");
    assert_eq!(dot_attr(a, "label"), Some("\\N"));
    assert_eq!(body_str(a, "dot_name"), "a");
    assert_eq!(a.attrs.get("parent_id"), Some(&Attr::str("graph:root")));
}

#[test]
fn attrs_defaults_and_print_flags_roundtrip() {
    let source = r#"digraph G {
        rankdir=LR;
        node [shape=box, color=red];
        edge [color=blue];
        a;
        b;
        a -> b [label="e", weight=2];
    }"#;
    let (original, module, _) = roundtrip(source);
    let root = cluster_by_id(&module, "graph:root");
    let root_body = body(root);
    assert_eq!(body_str(root, "dot_name"), "G");
    assert_eq!(body_str(root, "kind"), "digraph");
    assert_eq!(root.attrs.get("label"), None); // no graph label in this source
    assert_eq!(
        root.attrs.get("layout_options"),
        Some(&Attr::Dict({
            let mut m = std::collections::BTreeMap::new();
            m.insert("rankdir".to_string(), Attr::str("LR"));
            m
        }))
    );
    let node_defaults = match root_body.get("node_attributes") {
        Some(Attr::Array(items)) => items.clone(),
        other => panic!("node defaults: {other:?}"),
    };
    let names: Vec<_> = node_defaults
        .iter()
        .map(|item| match item {
            Attr::Dict(m) => match m.get("name") {
                Some(Attr::Str(s)) => s.clone(),
                _ => String::new(),
            },
            _ => String::new(),
        })
        .collect();
    assert!(names.contains(&"shape".to_string()));
    assert!(names.contains(&"color".to_string()));
    let a = node_by_name(&module, "a");
    assert_eq!(dot_attr(a, "shape"), Some("box"));
    assert_eq!(
        a.attrs.get("style"),
        Some(&Attr::Dict({
            let mut m = std::collections::BTreeMap::new();
            m.insert("stroke".to_string(), Attr::str("red"));
            m
        }))
    );
    let b = node_by_name(&module, "b");
    assert_eq!(dot_attr(b, "shape"), Some("box"));
    let edge = ops_named(&module, "diagram.edge")[0];
    assert_eq!(dot_attr(edge, "label"), Some("e"));
    assert_eq!(dot_attr(edge, "weight"), Some("2"));
    // Verify the parse-produced graph default tables carry print flags.
    let shape = original.attrs.node.def("shape").expect("shape default def");
    assert!(shape.print);
    let label = original.attrs.node.def("label").unwrap();
    assert_eq!(label.defval, "\\N");
    assert!(!label.print);
}

#[test]
fn quoted_and_escaped_labels_roundtrip() {
    let source = r#"digraph { a [label="line1\nline2 \"q\""]; "b c" [label="plain"] }"#;
    let (original, module, _) = roundtrip(source);
    let node = node_by_name(&module, "a");
    let raw = original.node(0).attrs.get("label").unwrap().to_string();
    assert_eq!(dot_attr(node, "label"), Some(raw.as_str()));
    assert!(raw.contains("line1"));
    assert!(raw.contains("q"));
    assert_eq!(
        node.attrs.get("label"),
        None,
        "DOT label lives in the typed attribute table, not a duplicate top-level attr"
    );
}

#[test]
fn record_and_html_labels_preserve_flags_and_ports() {
    let record = r#"digraph { n [shape=record label="{<f0> left | <f1> right}"] }"#;
    let (original, module, _) = roundtrip(record);
    let n = node_by_name(&module, "n");
    assert_eq!(body_str(n, "dot_label_kind"), "record");
    assert_eq!(
        body(n).get("ports"),
        Some(&Attr::Array(vec![Attr::str("f0"), Attr::str("f1")]))
    );
    assert_eq!(
        n.attrs.get("metadata").and_then(|m| match m {
            Attr::Dict(map) => map.get("dot_label_kind"),
            _ => None,
        }),
        Some(&Attr::str("record"))
    );
    assert!(
        original
            .node(0)
            .attrs
            .get("label")
            .unwrap()
            .contains("<f0>")
    );

    let html = r#"digraph { h [label=<<B>bold</B>>] }"#;
    let (original, module, restored) = roundtrip(html);
    let h = node_by_name(&module, "h");
    assert_eq!(body_str(h, "dot_label_kind"), "html");
    assert_eq!(body(h).get("label_html"), Some(&Attr::Bool(true)));
    assert!(original.node(0).attrs.is_html("label"));
    assert!(restored.node(0).attrs.is_html("label"));
    assert_eq!(body(h).get("label_html"), Some(&Attr::Bool(true)));
}

#[test]
fn edge_ports_are_mapped_and_roundtrip() {
    let source = r#"digraph { a:p:n -> b:q [label="p"] }"#;
    let (_, module, _) = roundtrip(source);
    let edge = ops_named(&module, "diagram.edge")[0];
    assert_eq!(attr_str(edge, "source_port"), Some("p:n"));
    assert_eq!(attr_str(edge, "target_port"), Some("q"));
    assert_eq!(dot_attr(edge, "label"), Some("p"));
}

#[test]
fn clusters_and_nested_subgraphs_preserve_tree_and_membership() {
    let source = r#"digraph G {
        subgraph cluster_0 {
            label="outer";
            a;
            subgraph cluster_1 { label="inner"; b }
        }
        c;
        a -> b;
    }"#;
    let (_, module, restored) = roundtrip(source);
    let clusters = ops_named(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 3);
    assert_eq!(attr_str(clusters[0], "id"), Some("graph:root"));
    assert_eq!(attr_str(clusters[1], "id"), Some("graph:0"));
    assert_eq!(attr_str(clusters[1], "parent_id"), Some("graph:root"));
    assert_eq!(dot_graph_attr(clusters[1], "label"), Some("outer"));
    assert_eq!(attr_str(clusters[1], "cluster_kind"), Some("group"));
    assert_eq!(attr_str(clusters[2], "id"), Some("graph:0.0"));
    assert_eq!(attr_str(clusters[2], "parent_id"), Some("graph:0"));
    assert_eq!(dot_graph_attr(clusters[2], "label"), Some("inner"));
    let a = node_by_name(&module, "a");
    let b = node_by_name(&module, "b");
    let c = node_by_name(&module, "c");
    assert_eq!(attr_str(a, "parent_id"), Some("graph:0"));
    assert_eq!(attr_str(b, "parent_id"), Some("graph:0.0"));
    assert_eq!(attr_str(c, "parent_id"), Some("graph:root"));
    assert_eq!(
        body(a).get("memberships"),
        Some(&Attr::Array(vec![
            Attr::str("graph:root"),
            Attr::str("graph:0")
        ]))
    );
    let edge = ops_named(&module, "diagram.edge")[0];
    assert_eq!(body_str(edge, "dot_scope"), "graph:root");
    assert_eq!(restored.subgraphs.len(), 1);
    assert_eq!(restored.subgraphs[0].subgraphs.len(), 1);
    assert_eq!(restored.subgraphs[0].name(), "cluster_0");
    assert_eq!(restored.subgraphs[0].subgraphs[0].name(), "cluster_1");
    assert_eq!(
        restored.subgraph(&[0, 0]).attrs.own.get("label"),
        Some("inner")
    );
}

#[test]
fn rank_constraints_minlen_weight_and_edge_labels() {
    let source = r#"digraph {
        { rank=same; a; b }
        a -> b [constraint=false, minlen=2, weight=3, label="rel", headlabel="h", taillabel="t", xlabel="x"];
    }"#;
    let (_, module, _) = roundtrip(source);
    let clusters = ops_named(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 2);
    let sub_body = body(clusters[1]);
    let own = match sub_body.get("own_attributes") {
        Some(Attr::Array(items)) => items.clone(),
        other => panic!("own attrs: {other:?}"),
    };
    assert!(own.iter().any(|item| matches!(item, Attr::Dict(m) if m.get("name") == Some(&Attr::str("rank")) && m.get("value") == Some(&Attr::str("same")))));
    let edge = ops_named(&module, "diagram.edge")[0];
    assert_eq!(dot_attr(edge, "constraint"), Some("false"));
    assert_eq!(dot_attr(edge, "minlen"), Some("2"));
    assert_eq!(dot_attr(edge, "weight"), Some("3"));
    assert_eq!(dot_attr(edge, "label"), Some("rel"));
    let md = attr_dict(edge, "metadata");
    assert_eq!(md.get("headlabel"), Some(&Attr::str("h")));
    assert_eq!(md.get("taillabel"), Some(&Attr::str("t")));
    assert_eq!(md.get("xlabel"), Some(&Attr::str("x")));
}

#[test]
fn directed_undirected_multigraph_and_named_edges_roundtrip() {
    let (original, module, _) =
        roundtrip(r#"graph G { a -- b [key="edge1"]; a -- b [key="edge2"]; a -- b }"#);
    assert_eq!(original.kind(), GraphKind::Graph);
    let edges = ops_named(&module, "diagram.edge");
    assert_eq!(edges.len(), 3);
    for edge in &edges {
        assert_eq!(attr_str(edge, "edge_kind"), Some("undirected"));
    }
    let names: Vec<String> = edges
        .iter()
        .map(|e| attr_str(e, "name").unwrap().to_string())
        .collect();
    assert_eq!(names[0], "edge1");
    assert_eq!(names[1], "edge2");
    assert!(names[2].starts_with('%'));
    roundtrip("digraph { a -> b; a -> b [key=\"again\"]; b -> a }");
}

#[test]
fn malformed_dot_returns_error_with_span_no_panic() {
    let reg = registry();
    let cases = [
        "digraph { a -> }",
        "digraph {\n  a ->\n}",
        "digraph {",
        "not a graph",
        "digraph { a [label=\"unterminated }",
    ];
    for source in cases {
        let err = reg
            .parse("dot", source, &FrontendOptions::default())
            .expect_err("malformed DOT must fail");
        assert_eq!(err.frontend, "dot", "{source:?}");
        let span = err
            .span
            .unwrap_or_else(|| panic!("{source:?}: missing span"));
        assert!(span.line >= 1, "{source:?}: line {}", span.line);
        assert!(span.column >= 1, "{source:?}: col {}", span.column);
        assert!(!err.message.is_empty());
    }
    let multiline = reg
        .parse("dot", "digraph {\n  a ->\n}", &FrontendOptions::default())
        .expect_err("multiline error");
    assert_eq!(multiline.span.unwrap().line, 3);
    let empty = reg
        .parse("dot", "   \n\t", &FrontendOptions::default())
        .expect_err("empty source");
    assert_eq!(empty.span.unwrap().line, 1);
}

#[test]
fn graph_module_graph_semantic_roundtrip_is_lossless_for_mapped_fields() {
    let source = r#"strict digraph "title graph" {
        graph [bgcolor=white, rankdir=TB];
        node [shape=ellipse, fontsize=12];
        edge [color=gray, dir=both];
        subgraph cluster_a {
            label="A";
            color=blue;
            a1 [label="<b>x</b>", href="https://example.invalid"];
            subgraph cluster_b {
                b1 [shape=diamond, tooltip="tip"];
            }
        }
        c;
        a1:e -> c:w [key="k1", label="edge", style=dashed, weight=5];
        c -> b1 [constraint=false];
    }"#;
    // The source above uses an HTML-ish label without html flag; still legal string.
    let (original, module, restored) = roundtrip(source);
    // Explicitly check a few mapped fields.
    let c = node_by_name(&module, "c");
    assert_eq!(dot_attr(c, "shape"), Some("ellipse"));
    let node_defaults = body(cluster_by_id(&module, "graph:root"))
        .get("node_attributes")
        .cloned()
        .unwrap();
    assert!(matches!(node_defaults, Attr::Array(ref items) if !items.is_empty()));
    assert_eq!(original.strict(), restored.strict());
    assert!(original.strict());
}

#[test]
fn module_is_deterministic_across_runs_and_aliases() {
    let source = "digraph G { rankdir=LR; node [shape=box]; a -> b [label=one]; b -> c; subgraph cluster_x { d } }";
    let first = dot_module(source);
    let second = dot_module(source);
    let third = parse_module("graphviz", source);
    let fourth = parse_module("gv", source);
    assert_eq!(semantic_hash(&first), semantic_hash(&second));
    assert_eq!(print_generic(&first), print_generic(&second));
    assert_eq!(semantic_hash(&first), semantic_hash(&third));
    assert_eq!(semantic_hash(&first), semantic_hash(&fourth));
    assert_eq!(first, second);
    // Encoded text roundtrips and verifies.
    let text = print_generic(&first);
    let parsed = drawing_ir::parse_generic(&text).expect("generic parse");
    verify_module(&parsed).expect("generic verified");
    assert_eq!(semantic_hash(&parsed), semantic_hash(&first));
}

#[test]
fn graph_to_module_direct_matches_frontend_and_rejects_bad_modules() {
    let graph = parse_dot("digraph { a -> b }").unwrap();
    let direct = graph_to_module(&graph);
    verify_module(&direct).unwrap();
    assert_eq!(direct, dot_module("digraph { a -> b }"));
    let restored = module_to_graph(&direct).unwrap();
    compare_graphs(&graph, &restored, "direct");

    let frontend = DotFrontend;
    assert_eq!(frontend.id(), "dot");
    assert_eq!(frontend.dialect(), "diagram");

    // Wrong document kind and empty module are errors, not panics.
    let bad = Module::new(vec![
        Operation::new("diagram.document").with_attr("kind", Attr::str("mermaid")),
    ]);
    let err: FrontendError = match module_to_graph(&bad) {
        Ok(_) => panic!("wrong kind must fail"),
        Err(err) => err,
    };
    assert_eq!(err.frontend, "dot");
    assert!(module_to_graph(&Module::default()).is_err());

    // Corrupted verified-ish module with missing node is rejected.
    let mut broken = direct.clone();
    broken.ops[0].regions[0]
        .ops
        .retain(|op| op.name != "diagram.node");
    assert!(module_to_graph(&broken).is_err());
}
