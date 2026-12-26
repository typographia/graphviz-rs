#![cfg(feature = "text-d2")]
//! Regression tests for the opt-in D2 text2ir frontend (G-T2I-06).

use drawing_ir::{
    Attr, FrontendOptions, FrontendRegistry, Module, Operation, TextFrontend, decode_bitcode,
    encode_bitcode, parse_generic, print_generic, semantic_hash, verify_module,
};
use graphviz::frontends::d2::{
    D2Frontend, FRONTEND_ALIASES, FRONTEND_DIALECT, FRONTEND_ID, LAYOUT_PROFILE,
    d2_module_to_graph, d2_registry, layout_d2_module_with_engine, materialize_draw_module,
    parse_and_render_svg, parse_d2_to_draw_module, parse_d2_to_module,
    parse_d2_to_module_with_options, register_d2, render_diagram_module_svg,
};
use std::collections::BTreeMap;

fn parse_ok(src: &str) -> Module {
    match parse_d2_to_module(src) {
        Ok(module) => {
            verify_module(&module).unwrap_or_else(|e| panic!("IR must verify: {e:?}"));
            module
        }
        Err(err) => panic!("D2 parse failed: {err}"),
    }
}

fn document(module: &Module) -> &Operation {
    module
        .ops
        .iter()
        .find(|op| op.name == "diagram.document")
        .expect("diagram.document root")
}

fn body_ops(module: &Module) -> &[Operation] {
    document(module)
        .regions
        .first()
        .expect("document body region")
        .ops
        .as_slice()
}

fn named<'a>(module: &'a Module, name: &str) -> Vec<&'a Operation> {
    body_ops(module)
        .iter()
        .filter(|op| op.name == name)
        .collect()
}

fn op_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn endpoint_id(module: &Module, edge: &Operation, index: usize) -> Option<String> {
    let ids = drawing_ir::semantics::value_id_map(module);
    drawing_ir::semantics::edge_endpoint_id(edge, index, &ids).map(str::to_string)
}

fn dict_str<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn op_dict<'a>(op: &'a Operation, key: &str) -> &'a BTreeMap<String, Attr> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => map,
        other => panic!("{} missing dict '{key}': {other:?}", op.name),
    }
}

fn body_dict<'a>(op: &'a Operation) -> &'a BTreeMap<String, Attr> {
    let attr = match op.name.as_str() {
        "diagram.cluster" => "d2_cluster",
        "diagram.node" => "d2_node",
        "diagram.edge" => "d2_edge",
        _ => "body",
    };
    op_dict(op, attr)
}

fn node_by_key<'a>(module: &'a Module, key: &str) -> &'a Operation {
    named(module, "diagram.node")
        .into_iter()
        .find(|op| dict_str(body_dict(op), "key") == Some(key))
        .unwrap_or_else(|| panic!("node with d2_key '{key}' not found"))
}

fn cluster_by_key<'a>(module: &'a Module, key: &str) -> &'a Operation {
    named(module, "diagram.cluster")
        .into_iter()
        .find(|op| dict_str(body_dict(op), "key") == Some(key))
        .unwrap_or_else(|| panic!("cluster with d2_key '{key}' not found"))
}

fn operand_ids(module: &Module, op: &Operation) -> Vec<String> {
    let ids = drawing_ir::semantics::value_id_map(module);
    op.operands
        .iter()
        .map(|value| ids.get(value).cloned().unwrap_or_default())
        .collect()
}

fn column_names(op: &Operation) -> Vec<(String, String, Vec<String>)> {
    let body = body_dict(op);
    let Some(Attr::Array(cols)) = body.get("columns") else {
        return Vec::new();
    };
    cols.iter()
        .map(|col| match col {
            Attr::Dict(map) => {
                let name = dict_str(map, "name").unwrap_or("").to_string();
                let ty = dict_str(map, "type").unwrap_or("").to_string();
                let constraints = match map.get("constraints") {
                    Some(Attr::Array(items)) => items
                        .iter()
                        .filter_map(|v| match v {
                            Attr::Str(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                (name, ty, constraints)
            }
            other => panic!("bad column: {other:?}"),
        })
        .collect()
}

#[test]
fn registry_id_aliases_dialect_and_duplicate_rejection() {
    let mut reg = FrontendRegistry::new();
    register_d2(&mut reg).expect("register d2");
    for name in ["d2", "D2", " d2lang ", "d2-lang"] {
        let frontend = reg
            .resolve(name)
            .unwrap_or_else(|| panic!("resolve {name}"));
        assert_eq!(frontend.id(), FRONTEND_ID);
        assert_eq!(frontend.id(), "d2");
        assert_eq!(frontend.dialect(), FRONTEND_DIALECT);
        assert_eq!(frontend.dialect(), "diagram");
        assert_eq!(frontend.aliases(), FRONTEND_ALIASES);
        assert!(frontend.aliases().contains(&"d2lang"));
    }
    let err = register_d2(&mut reg).expect_err("duplicate registration");
    assert_eq!(err.frontend, "d2");
    assert!(
        err.message.contains("already registered"),
        "{}",
        err.message
    );
    assert_eq!(reg.len(), 1);

    let direct = D2Frontend;
    assert_eq!(direct.id(), "d2");
    let module = reg
        .parse("d2lang", "a -> b", &FrontendOptions::default())
        .expect("registry parse through alias");
    verify_module(&module).expect("verified");
    assert_eq!(op_str(document(&module), "kind"), Some("d2"));
    assert_eq!(op_str(document(&module), "source_frontend"), Some("d2"));
    assert_eq!(named(&module, "diagram.page").len(), 1);
    assert_eq!(
        op_str(named(&module, "diagram.page")[0], "id"),
        Some("page:0")
    );

    let fresh = d2_registry();
    assert_eq!(fresh.canonical_ids(), vec!["d2"]);
    let options = FrontendOptions {
        deterministic: true,
        strict: false,
    };
    let module = parse_d2_to_module_with_options("x: X", &options).expect("options parse");
    verify_module(&module).expect("verified");
}

#[test]
fn flow_direction_labels_shapes_styles_icons_and_sizes() {
    let src = r##"direction: right

a: Alpha {
  shape: circle
  style: {fill: "#ffcc00"; stroke: "#112233"; opacity: 0.5}
  icon: "icon.svg"
  width: 120
  height: 60
  tooltip: "alpha tip"
  link: "https://example.test/alpha"
}
b: Beta
a -> b: go {style.stroke-dash: 3; style.stroke: "#ff0000"}
"##;
    let module = parse_ok(src);
    assert_eq!(op_str(document(&module), "kind"), Some("d2"));
    let nodes = named(&module, "diagram.node");
    assert_eq!(nodes.len(), 2, "two flow nodes");
    let a = node_by_key(&module, "a");
    assert_eq!(op_str(a, "label"), Some("Alpha"));
    assert_eq!(op_str(a, "shape"), Some("circle"));
    assert_eq!(op_str(a, "icon"), Some("icon.svg"));
    let style = op_dict(a, "style");
    assert_eq!(dict_str(style, "fill"), Some("#ffcc00"));
    assert_eq!(dict_str(style, "stroke"), Some("#112233"));
    assert_eq!(style.get("opacity"), Some(&Attr::Float(0.5)));
    let size = op_dict(a, "size");
    assert_eq!(size.get("width"), Some(&Attr::Float(120.0)));
    assert_eq!(size.get("height"), Some(&Attr::Float(60.0)));
    let meta = op_dict(a, "metadata");
    assert_eq!(dict_str(meta, "tooltip"), Some("alpha tip"));
    assert_eq!(dict_str(meta, "URL"), Some("https://example.test/alpha"));
    let b = node_by_key(&module, "b");
    assert_eq!(op_str(b, "label"), Some("Beta"));

    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 1);
    let edge = edges[0];
    assert_eq!(op_str(edge, "label"), Some("go"));
    assert_eq!(op_str(edge, "edge_kind"), Some("directed"));
    assert_eq!(op_str(edge, "relation_kind"), Some("dependency"));
    assert_eq!(endpoint_id(&module, edge, 0).as_deref(), op_str(a, "id"));
    assert_eq!(endpoint_id(&module, edge, 1).as_deref(), op_str(b, "id"));
    assert_eq!(edge.operands.len(), 2, "node endpoints carry operands");
    assert!(
        op_str(edge, "style")
            .unwrap_or("")
            .contains("stroke-dash=3")
    );
    let edge_body = body_dict(edge);
    assert_eq!(dict_str(edge_body, "arrow"), Some("->"));
    let Some(Attr::Dict(props)) = edge_body.get("props") else {
        panic!("edge props missing");
    };
    assert_eq!(dict_str(props, "style.stroke-dash"), Some("3"));

    let meta_ext = named(&module, "d2.metadata");
    assert_eq!(meta_ext.len(), 1);
    let meta = op_dict(meta_ext[0], "metadata");
    assert_eq!(dict_str(meta, "direction"), Some("right"));
    let images = named(&module, "d2.image");
    assert_eq!(images.len(), 1);
    assert_eq!(
        dict_str(op_dict(images[0], "image"), "href"),
        Some("icon.svg")
    );
    assert_eq!(
        operand_ids(&module, images[0]),
        vec![op_str(a, "id").unwrap().to_string()]
    );
}

#[test]
fn nested_containers_dotted_paths_and_cross_container_connections() {
    let src = r##"outer: Outer {
  inner: Inner {
    a
    b
    a -> b: inside
  }
  c
}
outer.inner.a -> outer.c: cross
x.y: Leaf
"##;
    let module = parse_ok(src);
    let clusters = named(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 3, "outer, inner, implicit x");
    let outer = cluster_by_key(&module, "outer");
    let inner = cluster_by_key(&module, "outer.inner");
    let implicit = cluster_by_key(&module, "x");
    assert_eq!(op_str(outer, "label"), Some("Outer"));
    assert_eq!(op_str(outer, "cluster_kind"), Some("container"));
    assert_eq!(op_str(inner, "label"), Some("Inner"));
    assert_eq!(op_str(inner, "parent_id"), op_str(outer, "id"));

    let a = node_by_key(&module, "outer.inner.a");
    let b = node_by_key(&module, "outer.inner.b");
    let c = node_by_key(&module, "outer.c");
    let leaf = node_by_key(&module, "x.y");
    assert_eq!(op_str(a, "label"), Some("a"));
    assert_eq!(op_str(a, "parent_id"), op_str(inner, "id"));
    assert_eq!(op_str(b, "parent_id"), op_str(inner, "id"));
    assert_eq!(op_str(c, "parent_id"), op_str(outer, "id"));
    assert_eq!(op_str(leaf, "label"), Some("Leaf"));
    assert_eq!(op_str(leaf, "parent_id"), op_str(implicit, "id"));

    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 2);
    let inside = edges
        .iter()
        .find(|e| op_str(e, "label") == Some("inside"))
        .expect("inside edge");
    assert_eq!(endpoint_id(&module, inside, 0).as_deref(), op_str(a, "id"));
    assert_eq!(endpoint_id(&module, inside, 1).as_deref(), op_str(b, "id"));
    let cross = edges
        .iter()
        .find(|e| op_str(e, "label") == Some("cross"))
        .expect("cross edge");
    assert_eq!(endpoint_id(&module, cross, 0).as_deref(), op_str(a, "id"));
    assert_eq!(endpoint_id(&module, cross, 1).as_deref(), op_str(c, "id"));
    assert_eq!(cross.operands.len(), 2);
}

#[test]
fn undirected_bidirected_self_loop_and_multi_edges() {
    let src = r##"a
b
a -- b
a <-> b
a -> a: loop
a -> b: first
a -> b: second
"##;
    let module = parse_ok(src);
    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 5);
    let kinds: Vec<&str> = edges
        .iter()
        .map(|e| op_str(e, "edge_kind").unwrap_or(""))
        .collect();
    assert_eq!(
        kinds,
        vec![
            "undirected",
            "bidirected",
            "directed",
            "directed",
            "directed"
        ]
    );
    assert_eq!(op_str(edges[0], "relation_kind"), Some("association"));
    assert_eq!(op_str(edges[1], "relation_kind"), Some("association"));
    let a = node_by_key(&module, "a");
    let b = node_by_key(&module, "b");
    assert_eq!(
        endpoint_id(&module, edges[2], 0).as_deref(),
        op_str(a, "id")
    );
    assert_eq!(
        endpoint_id(&module, edges[2], 1).as_deref(),
        op_str(a, "id")
    );
    assert_eq!(op_str(edges[3], "label"), Some("first"));
    assert_eq!(op_str(edges[4], "label"), Some("second"));
    assert_eq!(
        endpoint_id(&module, edges[3], 0).as_deref(),
        op_str(a, "id")
    );
    assert_eq!(
        endpoint_id(&module, edges[3], 1).as_deref(),
        op_str(b, "id")
    );
    assert_eq!(
        endpoint_id(&module, edges[4], 0).as_deref(),
        op_str(a, "id")
    );
    assert_eq!(
        endpoint_id(&module, edges[4], 1).as_deref(),
        op_str(b, "id")
    );
}

#[test]
fn vars_classes_and_substitution() {
    let src = r##"vars: {
  accent: "#eeeeff"
  title: "Hello"
}
classes: {
  highlight: {
    shape: rectangle
    style.fill: "#eeeeff"
    style.stroke: "#123456"
  }
}

card: ${title} {
  class: highlight
  shape: circle
}
card.style.fill: "#abcdef"
"##;
    let module = parse_ok(src);
    let top = node_by_key(&module, "card");
    assert_eq!(op_str(top, "label"), Some("Hello"));
    assert_eq!(op_str(top, "shape"), Some("circle"));
    let style = op_dict(top, "style");
    assert_eq!(dict_str(style, "fill"), Some("#abcdef"));
    assert_eq!(dict_str(style, "stroke"), Some("#123456"));
    let body = body_dict(top);
    match body.get("classes") {
        Some(Attr::Array(items)) => {
            assert_eq!(items, &vec![Attr::str("highlight")]);
        }
        other => panic!("missing d2_classes: {other:?}"),
    }
    let meta = named(&module, "d2.metadata");
    assert_eq!(meta.len(), 1);
    let metadata = op_dict(meta[0], "metadata");
    assert_eq!(dict_str(metadata, "title"), None);
    let Some(Attr::Dict(var_map)) = metadata.get("vars") else {
        panic!("vars metadata missing");
    };
    assert_eq!(dict_str(var_map, "title"), Some("Hello"));
    assert_eq!(dict_str(var_map, "accent"), Some("#eeeeff"));
    let Some(Attr::Dict(classes)) = metadata.get("classes") else {
        panic!("classes metadata missing");
    };
    let Some(Attr::Dict(highlight)) = classes.get("highlight") else {
        panic!("highlight class missing");
    };
    assert_eq!(dict_str(highlight, "style.fill"), Some("#eeeeff"));
}

#[test]
fn sequence_diagram_root_and_nested_containers() {
    let root_src = r##"shape: sequence_diagram
client: Client
server: Server
client -> server: request
server -> client: response
"##;
    let module = parse_ok(root_src);
    let client = node_by_key(&module, "client");
    let server = node_by_key(&module, "server");
    assert_eq!(op_str(client, "element_kind"), Some("actor"));
    assert_eq!(op_str(server, "element_kind"), Some("actor"));
    let seq_client = op_dict(client, "sequence");
    assert_eq!(dict_str(seq_client, "kind"), Some("participant"));
    assert_eq!(dict_str(seq_client, "participant"), Some("Client"));

    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 2);
    for (i, edge) in edges.iter().enumerate() {
        assert_eq!(op_str(edge, "edge_kind"), Some("message"));
        let seq = op_dict(edge, "sequence");
        assert_eq!(dict_str(seq, "kind"), Some("message"));
        assert_eq!(seq.get("number"), Some(&Attr::Int((i + 1) as i64)));
        assert_eq!(seq.get("reply"), Some(&Attr::Bool(false)));
    }
    let seq_exts = named(&module, "d2.sequence");
    assert_eq!(seq_exts.len(), 1);
    let sequence = op_dict(seq_exts[0], "sequence");
    assert_eq!(dict_str(sequence, "shape"), Some("sequence_diagram"));
    assert_eq!(
        seq_exts[0].operands.len(),
        4,
        "two participants + two messages"
    );
    assert_eq!(
        operand_ids(&module, seq_exts[0]),
        vec![
            op_str(client, "id").unwrap().to_string(),
            op_str(server, "id").unwrap().to_string(),
            op_str(edges[0], "id").unwrap().to_string(),
            op_str(edges[1], "id").unwrap().to_string(),
        ]
    );

    let nested_src = r##"s: Session {
  shape: sequence_diagram
  alice: Alice
  bob: Bob
  alice -> bob: ping
}
"##;
    let nested = parse_ok(nested_src);
    let cluster = cluster_by_key(&nested, "s");
    assert_eq!(op_str(cluster, "cluster_kind"), Some("group"));
    assert_eq!(
        dict_str(body_dict(cluster), "shape"),
        Some("sequence_diagram")
    );
    let alice = node_by_key(&nested, "s.alice");
    let bob = node_by_key(&nested, "s.bob");
    assert_eq!(op_str(alice, "element_kind"), Some("actor"));
    assert_eq!(op_str(alice, "parent_id"), op_str(cluster, "id"));
    let ping = named(&nested, "diagram.edge")[0];
    assert_eq!(op_str(ping, "edge_kind"), Some("message"));
    assert_eq!(op_str(ping, "label"), Some("ping"));
    let ext = named(&nested, "d2.sequence");
    assert_eq!(ext.len(), 1);
    let nested_sequence = op_dict(ext[0], "sequence");
    assert_eq!(dict_str(nested_sequence, "key"), Some("s"));
    assert_eq!(
        operand_ids(&nested, ext[0]),
        vec![
            op_str(alice, "id").unwrap().to_string(),
            op_str(bob, "id").unwrap().to_string(),
            op_str(ping, "id").unwrap().to_string(),
            op_str(cluster, "id").unwrap().to_string(),
        ]
    );
}

#[test]
fn sql_table_columns_constraints_and_extension() {
    let src = r##"users: Users {
  shape: sql_table
  id: int {constraint: primary_key}
  email: varchar {constraint: [UNQ; NOT NULL]}
}
orders: Orders {
  shape: sql_table
  id: int {constraint: primary_key}
  user_id: int {constraint: foreign_key}
}
users -> orders: owns
"##;
    let module = parse_ok(src);
    let users = node_by_key(&module, "users");
    assert_eq!(op_str(users, "shape"), Some("sql_table"));
    assert_eq!(op_str(users, "label"), Some("Users"));
    let cols = column_names(users);
    assert_eq!(cols.len(), 2);
    assert_eq!(cols[0].0, "id");
    assert_eq!(cols[0].1, "int");
    assert_eq!(cols[0].2, vec!["primary_key".to_string()]);
    assert_eq!(cols[1].0, "email");
    assert_eq!(cols[1].1, "varchar");
    assert_eq!(cols[1].2, vec!["UNQ".to_string(), "NOT NULL".to_string()]);
    let tables = named(&module, "d2.sql_table");
    assert_eq!(tables.len(), 2);
    let table = op_dict(tables[0], "table");
    assert_eq!(
        operand_ids(&module, tables[0]),
        vec![op_str(users, "id").unwrap().to_string()]
    );
    assert_eq!(dict_str(table, "name"), Some("Users"));
    assert!(matches!(table.get("columns"), Some(Attr::Array(items)) if items.len() == 2));
    let edge = named(&module, "diagram.edge")[0];
    assert_eq!(op_str(edge, "label"), Some("owns"));
    let orders = node_by_key(&module, "orders");
    assert_eq!(
        endpoint_id(&module, edge, 0).as_deref(),
        op_str(users, "id")
    );
    assert_eq!(
        endpoint_id(&module, edge, 1).as_deref(),
        op_str(orders, "id")
    );
}

#[test]
fn comments_quotes_unicode_and_block_strings() {
    let src = r##"# leading comment
""" block comment
   with more text """
"hello world": "你好 # not a comment"
quoted: "say \"hi\""
single: 'it''s ok'
md: |md
  # Heading

  Body text
|
html_label: |html <b>Hi</b> |
"##;
    let module = parse_ok(src);
    let hello = node_by_key(&module, "hello world");
    assert_eq!(op_str(hello, "label"), Some("你好 # not a comment"));
    let quoted = node_by_key(&module, "quoted");
    assert_eq!(op_str(quoted, "label"), Some("say \"hi\""));
    let single = node_by_key(&module, "single");
    assert_eq!(op_str(single, "label"), Some("it's ok"));
    let md = node_by_key(&module, "md");
    assert_eq!(op_str(md, "label"), Some("# Heading\n\nBody text"));
    assert_eq!(dict_str(body_dict(md), "label_kind"), Some("markdown"));
    let html_node = node_by_key(&module, "html_label");
    assert_eq!(op_str(html_node, "label"), Some("<b>Hi</b>"));
    assert_eq!(
        dict_str(body_dict(html_node), "label_kind"),
        Some("block:html")
    );
    let texts = named(&module, "diagram.text");
    assert_eq!(texts.len(), 2, "markdown + html block text");
    let md_text = texts
        .iter()
        .find(|t| op_str(t, "text_kind") == Some("markdown"))
        .expect("markdown text");
    assert_eq!(op_str(md_text, "content"), Some("# Heading\n\nBody text"));
    assert_eq!(op_str(md_text, "language"), Some("md"));
}

#[test]
fn syntax_errors_carry_structured_spans_without_panics() {
    let cases: &[(&str, u32, u32, &str)] = &[
        ("a ->", 1, 5, "missing destination"),
        ("a: \"unterminated", 1, 4, "terminated"),
        ("a: {", 1, 4, "unterminated block"),
        ("}", 1, 1, "unmatched closing brace"),
        ("a: b\nc ->", 2, 5, "missing destination"),
        ("a: |md unclosed", 1, 4, "block string"),
        ("a:\n", 1, 3, "missing value"),
    ];
    for (src, line, col, needle) in cases {
        let err = parse_d2_to_module(src).expect_err(src);
        assert_eq!(err.frontend, "d2", "{src}");
        assert!(
            err.message.contains(needle),
            "source {src:?}: message {:?} missing {needle:?}",
            err.message
        );
        let span = err
            .span
            .unwrap_or_else(|| panic!("source {src:?} missing span"));
        assert_eq!(span.line, *line, "source {src:?}: {span:?}");
        assert_eq!(span.column, *col, "source {src:?}: {span:?}");
    }
    let spread = parse_d2_to_module("a: {\n  ...$vars\n}").expect_err("spread");
    assert!(
        spread.message.contains("unresolved D2 spread"),
        "{}",
        spread.message
    );
    assert!(spread.span.is_some());
    let comment = parse_d2_to_module("\"\"\" unterminated").expect_err("block comment");
    assert!(
        comment.message.contains("triple double quote"),
        "{}",
        comment.message
    );
    for weird in [
        ":::;{}",
        "\u{1f600}",
        "a: \"\\u{0}\"",
        "a -> b ->",
        "a: [1, 2",
    ] {
        let _ = parse_d2_to_module(weird);
        let _ = parse_and_render_svg(weird);
    }
}

#[test]
fn empty_and_comment_only_source_is_valid_ir_and_svg() {
    let module = parse_ok("# just a comment\n");
    assert_eq!(named(&module, "diagram.page").len(), 1);
    assert!(named(&module, "diagram.node").is_empty());
    let draw = materialize_draw_module(&module).expect("materialize empty");
    verify_module(&draw).expect("draw verifies");
    let svg = parse_and_render_svg("# only comment").expect("render empty");
    assert!(svg.contains("<svg"), "{svg}");
}

#[test]
fn deterministic_and_canonical_roundtrip() {
    let sources = [
        "a: Alpha -> b: Beta",
        "a -> b -> c: chain\ncontainer: { x; y; x -> y: xy }",
        "s: Session { shape: sequence_diagram; a: A; b: B; a -> b: ping }",
        "users: Users { shape: sql_table; id: int {constraint: primary_key} }",
        "vars: { c: \"#fff\" }; classes: { k: { style.fill: \"#fff\" } }; n: N { class: k }",
    ];
    for src in sources {
        let a = parse_ok(src);
        let b = parse_ok(src);
        assert_eq!(print_generic(&a), print_generic(&b));
        assert_eq!(semantic_hash(&a), semantic_hash(&b));
        let text = print_generic(&a);
        let parsed = parse_generic(&text).expect("canonical text parses");
        assert_eq!(print_generic(&parsed), text);
        assert_eq!(semantic_hash(&parsed), semantic_hash(&a));
        let bytes = encode_bitcode(&a).expect("encode bitcode");
        let decoded = decode_bitcode(&bytes).expect("decode bitcode");
        assert_eq!(semantic_hash(&decoded), semantic_hash(&a));
    }
}

#[test]
fn shared_drawir_materializer_and_svg_smoke() {
    let fixtures = [
        (
            "flow",
            "a: Alpha -> b: Beta:\n  go",
            &["Alpha", "Beta", "go"][..],
        ),
        (
            "nested",
            "outer: Outer { inner: Inner { a; b; a -> b: inside }; c }\nouter.inner.a -> outer.c: cross",
            &["Outer", "Inner", "inside", "cross"][..],
        ),
        (
            "sequence",
            "shape: sequence_diagram\nclient: Client\nserver: Server\nclient -> server: request",
            &["Client", "Server", "request"][..],
        ),
        (
            "sql_table",
            "users: Users { shape: sql_table; id: int {constraint: primary_key}; email: varchar }",
            &["Users", "id", "int", "PK", "email", "varchar"][..],
        ),
    ];
    for (name, src, needles) in fixtures {
        let module = parse_ok(src);
        let draw = parse_d2_to_draw_module(src).expect(name);
        assert_eq!(draw.ops[0].name, "draw.scene", "{name}");
        verify_module(&materialize_draw_module(&module).expect("materialize")).expect("verify");
        assert!(
            draw.ops[0]
                .regions
                .first()
                .expect("scene body")
                .ops
                .iter()
                .any(|op| op.name == "draw.shape"),
            "{name}: draw shapes expected"
        );
        let svg = parse_and_render_svg(src).expect(name);
        assert!(svg.contains("<svg"), "{name}: {svg}");
        let again = render_diagram_module_svg(&module).expect("render again");
        assert_eq!(svg, again, "{name}: SVG output must be deterministic");
        for needle in needles {
            assert!(
                svg.contains(needle),
                "{name}: SVG missing {needle:?}: {svg}"
            );
        }
    }
}

#[test]
fn cgraph_bridge_sets_profile_and_fails_closed_for_unsupported_profile() {
    let src = "outer: Outer { a: Alpha; b: Beta; a -> b: go }\nouter.a -> outer.b: again";
    let module = parse_ok(src);
    let graph = d2_module_to_graph(&module).expect("cgraph bridge");
    assert_eq!(
        graph.attr(&[], graphviz::cgraph::model::AttrCat::Graph, "profile"),
        Some(LAYOUT_PROFILE)
    );
    assert_eq!(
        graph.attr(&[], graphviz::cgraph::model::AttrCat::Graph, "profile"),
        Some("d2")
    );
    assert_eq!(graph.iter_nodes().count(), 2);
    assert_eq!(graph.edges.len(), 2);
    assert_eq!(graph.subgraph(&[]).subgraphs.len(), 1);
    let outer = &graph.subgraph(&[]).subgraphs[0];
    assert!(outer.name().starts_with("cluster_"));
    assert_eq!(
        graph.attr(&[0], graphviz::cgraph::model::AttrCat::Graph, "label"),
        Some("Outer")
    );
    let err = match layout_d2_module_with_engine(&module, graphviz::gvc::Engine::Nop1) {
        Ok(_) => panic!("nop1 has no d2 profile counterpart"),
        Err(err) => err,
    };
    assert!(err.message.contains("profile"), "{}", err.message);
}

#[cfg(feature = "layout-tala")]
#[test]
fn layout_engine_tala_through_ir_path_renders_svg() {
    let src = "outer: Outer { a: Alpha; b: Beta; a -> b: inside }\nouter.a -> outer.b: again\nouter.b -> a: back";
    let module = parse_ok(src);
    let graph = layout_d2_module_with_engine(&module, graphviz::gvc::Engine::Tala)
        .expect("tala layout via D2 IR");
    for (id, _node) in graph.iter_nodes() {
        let p =
            graph.layout.pos[id].unwrap_or_else(|| panic!("node {} unplaced", graph.node_name(id)));
        assert!(
            p.0.is_finite() && p.1.is_finite(),
            "{}: {p:?}",
            graph.node_name(id)
        );
    }
    assert!(
        !graph.layout.cluster_paths.is_empty(),
        "container cluster recorded"
    );
    let svg =
        graphviz::frontends::d2::render_d2_module_with_engine(&module, graphviz::gvc::Engine::Tala)
            .expect("render tala svg");
    assert!(svg.contains("<svg"), "{svg}");
    assert!(svg.contains("Alpha"), "{svg}");
    assert!(svg.contains("Beta"), "{svg}");
    let again =
        graphviz::frontends::d2::render_d2_module_with_engine(&module, graphviz::gvc::Engine::Tala)
            .expect("render tala svg again");
    assert_eq!(svg, again);
}

#[cfg(feature = "layout-sequence2")]
#[test]
fn layout_engine_sequence2_through_ir_path_renders_svg() {
    let src = "shape: sequence_diagram\nclient: Client\nserver: Server\nclient -> server: request\nserver -> client: response";
    let module = parse_ok(src);
    let graph = layout_d2_module_with_engine(&module, graphviz::gvc::Engine::Sequence2)
        .expect("sequence2 layout via D2 IR");
    for (id, _node) in graph.iter_nodes() {
        let p = graph.layout.pos[id]
            .unwrap_or_else(|| panic!("actor {} unplaced", graph.node_name(id)));
        assert!(
            p.0.is_finite() && p.1.is_finite(),
            "{}: {p:?}",
            graph.node_name(id)
        );
    }
    let svg = graphviz::frontends::d2::render_d2_module_with_engine(
        &module,
        graphviz::gvc::Engine::Sequence2,
    )
    .expect("render sequence2 svg");
    assert!(svg.contains("<svg"), "{svg}");
    assert!(svg.contains("Client"), "{svg}");
    assert!(svg.contains("Server"), "{svg}");
    assert!(svg.contains("request"), "{svg}");
}

#[cfg(feature = "layout-d2-ports")]
#[test]
fn layout_engine_d2_ports_through_ir_path_renders_svg() {
    let src = "users: Users { shape: sql_table; id: int {constraint: primary_key}; email: varchar }\norders: Orders { shape: sql_table; id: int; user_id: int }\nusers -> orders: owns";
    let module = parse_ok(src);
    let graph = layout_d2_module_with_engine(&module, graphviz::gvc::Engine::D2Ports)
        .expect("d2-ports layout via D2 IR");
    for (id, _node) in graph.iter_nodes() {
        let p =
            graph.layout.pos[id].unwrap_or_else(|| panic!("node {} unplaced", graph.node_name(id)));
        assert!(
            p.0.is_finite() && p.1.is_finite(),
            "{}: {p:?}",
            graph.node_name(id)
        );
    }
    let svg = graphviz::frontends::d2::render_d2_module_with_engine(
        &module,
        graphviz::gvc::Engine::D2Ports,
    )
    .expect("render d2-ports svg");
    assert!(svg.contains("<svg"), "{svg}");
    assert!(svg.contains("Users"), "{svg}");
    assert!(svg.contains("Orders"), "{svg}");
}

#[test]
fn spread_edge_group_and_extended_keys_parse() {
    let src = r#"vars: {
  base: {
    grid-rows: 1
    a
    b
  }
  constraints: [PK; UNQ]
}
grid: {
  ...${base}
  columns: 2
}
data: {
  shape: sql_table
  id: int {constraint: [FK; ...${constraints}]}
}
manager: BatchManager {
  shape: class
  +getStatus(): Enum
  +setTimeout(seconds int)
}
Virtual\nMemory\nManager\n(VMM).width: 100
a -> b
(** -> **)[*].class: red
"#;
    let module = parse_d2_to_module(src).expect("extended d2 parses");
    assert!(named(&module, "diagram.node").len() >= 3);
    let edges = named(&module, "diagram.edge");
    assert!(!edges.is_empty());
    assert!(body_dict(edges[0]).contains_key("props"));
}
