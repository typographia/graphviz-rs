#![cfg(feature = "text-textusm")]

use drawing_ir::{
    Attr, FrontendOptions, FrontendRegistry, Module, Operation, TextFrontend, decode_bitcode,
    encode_bitcode, parse_generic, print_generic, semantic_hash, text_to_ir, verify_module,
};
use graphviz::frontends::textusm::{
    FRONTEND_ALIASES, FRONTEND_DIALECT, FRONTEND_ID, TEXTUSM_KINDS, TextUsmFrontend,
    materialize_draw_module, parse_and_render_svg, parse_textusm_to_module,
    register_textusm_frontend, render_diagram_module_svg, render_preview_svg,
};
use graphviz::text2ir::{Text2IrOptions, parse_text_with_registry};
use std::collections::BTreeMap;

fn endpoint_id(module: &Module, op: &Operation, index: usize) -> Option<String> {
    let ids = drawing_ir::semantics::value_id_map(module);
    drawing_ir::semantics::edge_endpoint_id(op, index, &ids).map(str::to_string)
}

const USER_STORY_MAP: &str = r#"#userstorymap
# title: Checkout Story Map
TextUSM
    Online tool for making user story mapping
        Press Tab to indent lines
        Press Shift + Tab to unindent lines
    Export diagrams
        SVG
        PNG
"#;

const MINDMAP: &str = r##"#mindmap
# theme: colorful
TextUSM
    WORK QUICKLY
        Draw diagrams without leaving the keyboard.: |{"bg":"#CEE5F2","font_size":9}
    SAVE TIME
        Instantly visualize your ideas.
"##;

const SEQUENCE: &str = r#"#sequence
participant
    object1
    object2
    object3
object1 -> object2
    Sync Message
object1 ->> object2
    Async Message
object2 --> object1
    Reply Message
o-> object1
    Found Message
object1 ->o
    Stop Message
loop
    loop message
        object1 -> object2
            Sync Message
Par
    par message1
        object2 -> object3
            Sync Message
    par message2
        object1 -> object2
            Sync Message
"#;

const TABLE: &str = r#"#table
Column1
    Column2
    Column3
Row1
    a1
    a2
Row2
    b1
    b2
"#;

const ER: &str = r#"#er
relations
    # One To Many
    User < Comment
    Diagram < Comment
    User - Diagram
    DiagramDetail = Diagram
tables
    Diagram
        diagram_id int pk
        name varchar(255) not null
        type enum(userstorymap,mindmap)
        is_bookmark boolean default false
    Comment
        comment_id int pk
        comment text not null
        diagram_id int not null
    User
        user_id int pk
        name varchar(255)
    DiagramDetail
        diagram_id int pk
        is_bookmark boolean default false
"#;

const KANBAN: &str = r#"#kanban
TODO
    task1
    task2: |{"priority":"high"}
DOING
    task3
DONE
    task4
    task5
"#;

const FREEFORM: &str = r#"Home
    Download
        TextUSM
    Privacy
        Policy
"#;

fn parse_ok(src: &str) -> Module {
    let module = parse_textusm_to_module(src)
        .unwrap_or_else(|err| panic!("parse failed for source:\n{src}\nerror: {err}"));
    verify_module(&module).unwrap_or_else(|err| panic!("verify failed: {err:?}"));
    module
}

fn document(module: &Module) -> &Operation {
    assert_eq!(module.ops.len(), 1, "expected single document op");
    let doc = &module.ops[0];
    assert_eq!(doc.name, "diagram.document");
    assert_eq!(attr_str(doc, "kind"), Some("textusm"));
    assert_eq!(attr_str(doc, "source_frontend"), Some("textusm"));
    doc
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

fn attr_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn attr_dict<'a>(op: &'a Operation, key: &str) -> &'a BTreeMap<String, Attr> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => map,
        other => panic!("{} missing dict '{key}': {other:?}", op.name),
    }
}

fn body_dict<'a>(op: &'a Operation) -> &'a BTreeMap<String, Attr> {
    attr_dict(op, "body")
}

fn textusm_dict<'a>(op: &'a Operation) -> &'a BTreeMap<String, Attr> {
    attr_dict(op, "textusm")
}

fn map_dict<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> &'a BTreeMap<String, Attr> {
    match map.get(key) {
        Some(Attr::Dict(inner)) => inner,
        other => panic!("missing nested dict '{key}': {other:?}"),
    }
}

fn dict_str<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn dict_int(map: &BTreeMap<String, Attr>, key: &str) -> Option<i64> {
    match map.get(key) {
        Some(Attr::Int(value)) => Some(*value),
        _ => None,
    }
}

fn dict_array<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> &'a [Attr] {
    match map.get(key) {
        Some(Attr::Array(items)) => items.as_slice(),
        other => panic!("missing array '{key}': {other:?}"),
    }
}

fn document_ops<'a>(module: &'a Module, name: &'a str) -> Vec<&'a Operation> {
    named(module, name)
}

fn find_op<'a>(module: &'a Module, name: &str, id: &str) -> &'a Operation {
    named(module, name)
        .into_iter()
        .find(|op| attr_str(op, "id") == Some(id))
        .unwrap_or_else(|| panic!("{name} with id {id} not found"))
}

fn node_labels(module: &Module) -> Vec<String> {
    named(module, "diagram.node")
        .into_iter()
        .map(|node| attr_str(node, "label").unwrap_or("").to_string())
        .collect()
}

fn extension_payload(module: &Module) -> &BTreeMap<String, Attr> {
    let ext = document_ops(module, "diagram.extension")
        .into_iter()
        .next()
        .expect("extension op");
    assert!(
        attr_str(ext, "kind").unwrap_or("").starts_with("textusm."),
        "extension kind must be namespaced"
    );
    attr_dict(ext, "payload")
}

#[test]
fn registry_id_aliases_dialect_and_duplicates() {
    assert_eq!(FRONTEND_ID, "textusm");
    assert_eq!(FRONTEND_DIALECT, "diagram");
    assert!(FRONTEND_ALIASES.contains(&"usm"));
    assert_eq!(TEXTUSM_KINDS.len(), 7);
    for kind in [
        "userstorymap",
        "mindmap",
        "sequence",
        "table",
        "er",
        "kanban",
        "freeform",
    ] {
        assert!(TEXTUSM_KINDS.contains(&kind), "missing kind {kind}");
    }

    let mut reg = FrontendRegistry::new();
    register_textusm_frontend(&mut reg).expect("register textusm");
    assert_eq!(reg.canonical_ids(), vec!["textusm"]);
    for name in ["textusm", "TextUSM", " USM ", "text-usm"] {
        let frontend = reg
            .resolve(name)
            .unwrap_or_else(|| panic!("resolve {name}"));
        assert_eq!(frontend.id(), "textusm");
        assert_eq!(frontend.dialect(), "diagram");
        assert_eq!(frontend.aliases(), FRONTEND_ALIASES);
        let module = text_to_ir(&reg, name, TABLE).expect("parse via alias");
        verify_module(&module).expect("verified");
        assert_eq!(named(&module, "diagram.table").len(), 1);
    }
    let err = register_textusm_frontend(&mut reg).expect_err("duplicate registration");
    assert_eq!(err.frontend, "textusm");
    assert!(err.message.contains("already registered"));
    assert_eq!(reg.len(), 1);
    direct_frontend_metadata();
}

fn direct_frontend_metadata() {
    let frontend = TextUsmFrontend;
    assert_eq!(frontend.id(), "textusm");
    assert_eq!(frontend.aliases(), FRONTEND_ALIASES);
    assert_eq!(frontend.dialect(), "diagram");
    let module = frontend
        .parse(
            TABLE,
            &FrontendOptions {
                deterministic: true,
                strict: true,
            },
        )
        .expect("direct parse");
    verify_module(&module).expect("verified");
}

#[test]
fn user_story_map_tree_clusters_nodes_edges_and_metadata() {
    let module = parse_ok(USER_STORY_MAP);
    let doc = document(&module);
    assert_eq!(attr_str(doc, "name"), Some("Checkout Story Map"));
    assert_eq!(attr_str(doc, "source_frontend"), Some("textusm"));
    let canvas = attr_dict(doc, "canvas");
    assert_eq!(dict_str(canvas, "unit"), Some("px"));
    assert_eq!(dict_int(canvas, "width"), None);
    assert!(matches!(canvas.get("width"), Some(Attr::Float(_))));
    assert!(matches!(canvas.get("height"), Some(Attr::Float(_))));

    let ops = body_ops(&module);
    assert_eq!(ops[0].name, "diagram.page");
    assert_eq!(attr_str(&ops[0], "id"), Some("page:0"));
    let clusters = document_ops(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 3);
    let root_cluster = find_op(&module, "diagram.cluster", "cluster:0");
    assert_eq!(attr_str(root_cluster, "cluster_kind"), Some("activity"));
    assert_eq!(attr_str(root_cluster, "label"), Some("TextUSM"));
    let online_cluster = find_op(&module, "diagram.cluster", "cluster:0.0");
    assert_eq!(attr_str(online_cluster, "cluster_kind"), Some("task"));
    assert_eq!(attr_str(online_cluster, "parent_id"), Some("cluster:0"));
    let export_cluster = find_op(&module, "diagram.cluster", "cluster:0.1");
    assert_eq!(attr_str(export_cluster, "parent_id"), Some("cluster:0"));

    let nodes = document_ops(&module, "diagram.node");
    assert_eq!(nodes.len(), 7);
    let root_node = find_op(&module, "diagram.node", "node:0");
    assert_eq!(attr_str(root_node, "element_kind"), Some("activity"));
    assert!(!root_node.attrs.contains_key("parent_id"));
    assert_eq!(body_dict(root_node).get("line"), Some(&Attr::int(3)));
    assert_eq!(body_dict(root_node).get("raw"), Some(&Attr::str("TextUSM")));
    assert_eq!(
        textusm_dict(root_node).get("role"),
        Some(&Attr::str("activity"))
    );
    let story = find_op(&module, "diagram.node", "node:0.0.0");
    assert_eq!(attr_str(story, "element_kind"), Some("story"));
    assert_eq!(attr_str(story, "parent_id"), Some("cluster:0.0"));
    assert_eq!(attr_str(story, "label"), Some("Press Tab to indent lines"));
    let story_prov = attr_dict(story, "provenance");
    assert_eq!(dict_str(story_prov, "frontend"), Some("textusm"));
    assert_eq!(dict_str(story_prov, "line"), None);
    assert_eq!(story_prov.get("line"), Some(&Attr::int(5)));
    assert_eq!(story_prov.get("col"), Some(&Attr::int(9)));
    assert!(story.span.is_some());

    let edges = document_ops(&module, "diagram.edge");
    assert_eq!(edges.len(), 6);
    let first = find_op(&module, "diagram.edge", "edge:0");
    assert_eq!(endpoint_id(&module, first, 0).as_deref(), Some("node:0"));
    assert_eq!(endpoint_id(&module, first, 1).as_deref(), Some("node:0.0"));
    assert_eq!(attr_str(first, "relation_kind"), Some("parent_child"));
    assert_eq!(attr_str(first, "edge_kind"), Some("directed"));
    assert_eq!(first.operands.len(), 2);
    assert_eq!(body_dict(first).get("parent_path"), Some(&Attr::str("0")));
    let payload = extension_payload(&module);
    assert_eq!(payload.get("kind"), Some(&Attr::str("userstorymap")));
    assert_eq!(payload.get("header_line"), Some(&Attr::int(1)));
    assert_eq!(payload.get("lines"), Some(&Attr::int(10)));
    let raw = dict_str(payload, "raw").expect("raw payload");
    assert!(raw.contains("#userstorymap"));
    let payload_map = attr_dict(document_ops(&module, "diagram.extension")[0], "payload");
    let properties = map_dict(payload_map, "properties");
    assert_eq!(dict_str(properties, "title"), Some("Checkout Story Map"));
}

#[test]
fn mindmap_attributes_and_branch_clusters() {
    let module = parse_ok(MINDMAP);
    let doc = document(&module);
    assert_eq!(attr_str(doc, "name"), Some("mindmap"));
    let clusters = document_ops(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 3);
    for cluster in &clusters {
        assert_eq!(attr_str(cluster, "cluster_kind"), Some("topic"));
    }
    let nodes = document_ops(&module, "diagram.node");
    assert_eq!(nodes.len(), 5);
    let leaf_id = "node:0.0.0";
    let leaf = find_op(&module, "diagram.node", leaf_id);
    assert_eq!(
        attr_str(leaf, "label"),
        Some("Draw diagrams without leaving the keyboard.")
    );
    let attrs = map_dict(textusm_dict(leaf), "attributes");
    assert_eq!(dict_str(attrs, "bg"), Some("#CEE5F2"));
    assert_eq!(attrs.get("font_size"), Some(&Attr::int(9)));
    let edges = document_ops(&module, "diagram.edge");
    assert_eq!(edges.len(), 4);
    let edge = edges
        .iter()
        .find(|edge| endpoint_id(&module, edge, 0).as_deref() == Some("node:0.0"))
        .expect("topic child edge");
    assert_eq!(endpoint_id(&module, edge, 1).as_deref(), Some(leaf_id));
    let payload = extension_payload(&module);
    let properties = payload
        .get("properties")
        .and_then(|a| match a {
            Attr::Dict(map) => Some(map),
            _ => None,
        })
        .expect("properties");
    assert_eq!(dict_str(properties, "theme"), Some("colorful"));
}

#[test]
fn sequence_diagram_messages_fragments_and_external_lifeline() {
    let module = parse_ok(SEQUENCE);
    let doc = document(&module);
    assert_eq!(attr_str(doc, "name"), Some("sequence"));
    let clusters = document_ops(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 3, "participants + loop + par clusters");
    let participants_cluster = find_op(&module, "diagram.cluster", "cluster:participants");
    assert_eq!(
        attr_str(participants_cluster, "cluster_kind"),
        Some("sequence-participants")
    );
    let loop_cluster = find_op(&module, "diagram.cluster", "cluster:fragment-0");
    assert_eq!(
        attr_str(loop_cluster, "cluster_kind"),
        Some("combined_fragment")
    );
    let loop_fragment = attr_dict(loop_cluster, "fragment");
    assert_eq!(dict_str(loop_fragment, "kind"), Some("loop"));
    assert_eq!(
        dict_array(loop_fragment, "guards"),
        &[Attr::str("loop message")]
    );
    let par_cluster = find_op(&module, "diagram.cluster", "cluster:fragment-1");
    assert_eq!(
        dict_array(attr_dict(par_cluster, "fragment"), "guards"),
        &[Attr::str("par message1"), Attr::str("par message2")]
    );

    let nodes = document_ops(&module, "diagram.node");
    let labels = node_labels(&module);
    assert_eq!(labels, vec!["object1", "object2", "object3", "external"]);
    assert_eq!(nodes.len(), 4);
    assert_eq!(attr_str(nodes[0], "id"), Some("node:participant-0"));
    assert_eq!(attr_str(nodes[0], "element_kind"), Some("lifeline"));
    assert_eq!(
        attr_str(nodes[0], "parent_id"),
        Some("cluster:participants")
    );
    assert_eq!(attr_str(nodes[3], "id"), Some("node:external"));
    assert_eq!(body_dict(nodes[0]).get("order"), Some(&Attr::int(0)));

    let edges = document_ops(&module, "diagram.edge");
    assert_eq!(edges.len(), 8);
    let sync = find_op(&module, "diagram.edge", "edge:0");
    assert_eq!(
        endpoint_id(&module, sync, 0).as_deref(),
        Some("node:participant-0")
    );
    assert_eq!(
        endpoint_id(&module, sync, 1).as_deref(),
        Some("node:participant-1")
    );
    assert_eq!(attr_str(sync, "edge_kind"), Some("message"));
    assert_eq!(attr_str(sync, "label"), Some("Sync Message"));
    let seq = attr_dict(sync, "sequence");
    assert_eq!(dict_str(seq, "kind"), Some("sync"));
    assert_eq!(dict_str(seq, "arrow"), Some("->"));
    assert_eq!(seq.get("number"), Some(&Attr::int(1)));
    assert_eq!(seq.get("reply"), Some(&Attr::bool(false)));
    let async_edge = find_op(&module, "diagram.edge", "edge:1");
    assert_eq!(
        dict_str(attr_dict(async_edge, "sequence"), "kind"),
        Some("async")
    );
    let reply = find_op(&module, "diagram.edge", "edge:2");
    assert_eq!(
        dict_str(attr_dict(reply, "sequence"), "kind"),
        Some("reply")
    );
    assert_eq!(
        attr_dict(reply, "sequence").get("reply"),
        Some(&Attr::bool(true))
    );
    assert_eq!(
        endpoint_id(&module, reply, 0).as_deref(),
        Some("node:participant-1")
    );
    assert_eq!(
        endpoint_id(&module, reply, 1).as_deref(),
        Some("node:participant-0")
    );
    let found = find_op(&module, "diagram.edge", "edge:3");
    assert_eq!(
        endpoint_id(&module, found, 0).as_deref(),
        Some("node:external")
    );
    assert_eq!(
        endpoint_id(&module, found, 1).as_deref(),
        Some("node:participant-0")
    );
    assert_eq!(
        dict_str(attr_dict(found, "sequence"), "kind"),
        Some("found")
    );
    let lost = find_op(&module, "diagram.edge", "edge:4");
    assert_eq!(
        endpoint_id(&module, lost, 0).as_deref(),
        Some("node:participant-0")
    );
    assert_eq!(
        endpoint_id(&module, lost, 1).as_deref(),
        Some("node:external")
    );
    assert_eq!(dict_str(attr_dict(lost, "sequence"), "kind"), Some("lost"));
    let loop_msg = find_op(&module, "diagram.edge", "edge:5");
    assert_eq!(
        body_dict(loop_msg).get("fragment_id"),
        Some(&Attr::str("cluster:fragment-0"))
    );
    assert_eq!(
        dict_str(attr_dict(loop_msg, "sequence"), "kind"),
        Some("sync")
    );
    let par1 = find_op(&module, "diagram.edge", "edge:6");
    let par2 = find_op(&module, "diagram.edge", "edge:7");
    assert_eq!(
        body_dict(par1).get("fragment_id"),
        Some(&Attr::str("cluster:fragment-1"))
    );
    assert_eq!(
        body_dict(par2).get("fragment_id"),
        Some(&Attr::str("cluster:fragment-1"))
    );
    assert_eq!(segment_label(&module, "edge:5"), Some("Sync Message"));
}

fn segment_label<'a>(module: &'a Module, id: &str) -> Option<&'a str> {
    attr_str(find_op(module, "diagram.edge", id), "label")
}

#[test]
fn table_columns_rows_and_table_kind() {
    let module = parse_ok(TABLE);
    assert_eq!(named(&module, "diagram.node").len(), 0);
    let tables = document_ops(&module, "diagram.table");
    assert_eq!(tables.len(), 1);
    let table = tables[0];
    assert_eq!(attr_str(table, "id"), Some("table:0"));
    assert_eq!(attr_str(table, "table_kind"), Some("textusm-table"));
    let attrs = attr_dict(table, "table");
    assert_eq!(
        dict_array(attrs, "columns"),
        &[
            Attr::str("Column1"),
            Attr::str("Column2"),
            Attr::str("Column3")
        ]
    );
    let rows = dict_array(attrs, "rows");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        Attr::Array(vec![Attr::str("Row1"), Attr::str("a1"), Attr::str("a2")])
    );
    assert_eq!(
        rows[1],
        Attr::Array(vec![Attr::str("Row2"), Attr::str("b1"), Attr::str("b2")])
    );
    assert_eq!(
        extension_payload(&module).get("kind"),
        Some(&Attr::str("table"))
    );
}

#[test]
fn er_tables_columns_relations_and_sections() {
    let module = parse_ok(ER);
    let clusters = document_ops(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 2);
    assert!(
        clusters
            .iter()
            .all(|cluster| attr_str(cluster, "cluster_kind") == Some("er-section"))
    );
    let nodes = document_ops(&module, "diagram.node");
    assert_eq!(nodes.len(), 4);
    let diagram = find_op(&module, "diagram.node", "node:table-0");
    assert_eq!(attr_str(diagram, "label"), Some("Diagram"));
    assert_eq!(attr_str(diagram, "element_kind"), Some("entity"));
    assert_eq!(attr_str(diagram, "shape"), Some("table"));
    assert_eq!(attr_str(diagram, "parent_id"), Some("cluster:er-tables"));
    let columns = dict_array(body_dict(diagram), "columns");
    assert_eq!(columns.len(), 4);
    let first_col = match &columns[0] {
        Attr::Dict(map) => map,
        other => panic!("expected column dict, got {other:?}"),
    };
    assert_eq!(dict_str(first_col, "name"), Some("diagram_id"));
    assert_eq!(dict_str(first_col, "data_type"), Some("int"));
    assert_eq!(dict_array(first_col, "qualifiers"), &[Attr::str("pk")]);
    let enum_col = match &columns[2] {
        Attr::Dict(map) => map,
        other => panic!("expected column dict, got {other:?}"),
    };
    assert_eq!(
        dict_str(enum_col, "data_type"),
        Some("enum(userstorymap,mindmap)")
    );
    let bookmark_col = match &columns[3] {
        Attr::Dict(map) => map,
        other => panic!("expected column dict, got {other:?}"),
    };
    assert_eq!(
        dict_array(bookmark_col, "qualifiers"),
        &[Attr::str("default"), Attr::str("false")]
    );

    let edges = document_ops(&module, "diagram.edge");
    assert_eq!(edges.len(), 4);
    let one_to_many = edges
        .iter()
        .find(|edge| {
            endpoint_id(&module, edge, 0).as_deref() == Some("node:table-2")
                && endpoint_id(&module, edge, 1).as_deref() == Some("node:table-1")
        })
        .expect("User < Comment relation");
    assert_eq!(attr_str(one_to_many, "relation_kind"), Some("one_to_many"));
    assert_eq!(
        body_dict(one_to_many).get("left_cardinality"),
        Some(&Attr::str("1"))
    );
    assert_eq!(
        body_dict(one_to_many).get("right_cardinality"),
        Some(&Attr::str("*"))
    );
    let relations: Vec<&str> = edges
        .iter()
        .filter_map(|edge| attr_str(edge, "relation_kind"))
        .collect();
    assert_eq!(
        relations,
        vec!["one_to_many", "one_to_many", "one_to_one", "many_to_many"]
    );
    let payload = extension_payload(&module);
    assert_eq!(payload.get("kind"), Some(&Attr::str("er")));
    let comments = match payload.get("comments") {
        Some(Attr::Array(items)) => items.clone(),
        other => panic!("expected comments array, got {other:?}"),
    };
    assert!(
        comments
            .iter()
            .any(|c| matches!(c, Attr::Str(s) if s == "# One To Many"))
    );
}

#[test]
fn kanban_lanes_cards_and_board() {
    let module = parse_ok(KANBAN);
    let clusters = document_ops(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 3);
    for (idx, label) in ["TODO", "DOING", "DONE"].iter().enumerate() {
        let cluster = find_op(&module, "diagram.cluster", &format!("cluster:lane-{idx}"));
        assert_eq!(attr_str(cluster, "label"), Some(*label));
        assert_eq!(attr_str(cluster, "cluster_kind"), Some("kanban-column"));
    }
    let nodes = document_ops(&module, "diagram.node");
    assert_eq!(nodes.len(), 5);
    let prioritized = find_op(&module, "diagram.node", "node:card-0-1");
    assert_eq!(attr_str(prioritized, "label"), Some("task2"));
    assert_eq!(attr_str(prioritized, "parent_id"), Some("cluster:lane-0"));
    let attrs = map_dict(textusm_dict(prioritized), "attributes");
    assert_eq!(dict_str(attrs, "priority"), Some("high"));
    let boards = document_ops(&module, "diagram.board");
    assert_eq!(boards.len(), 1);
    let board = attr_dict(boards[0], "board");
    let columns = dict_array(board, "columns");
    assert_eq!(columns.len(), 3);
    let todo = match &columns[0] {
        Attr::Dict(map) => map,
        other => panic!("expected board column dict, got {other:?}"),
    };
    assert_eq!(dict_str(todo, "name"), Some("TODO"));
    assert_eq!(
        dict_array(todo, "cards"),
        &[Attr::str("task1"), Attr::str("task2")]
    );
    assert_eq!(document_ops(&module, "diagram.edge").len(), 0);
    assert_eq!(
        extension_payload(&module).get("kind"),
        Some(&Attr::str("kanban"))
    );
}

#[test]
fn freeform_fallback_tree_infers_generic_kind() {
    let module = parse_ok(FREEFORM);
    let doc = document(&module);
    assert_eq!(attr_str(doc, "name"), Some("freeform"));
    let clusters = document_ops(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 3);
    assert!(
        clusters
            .iter()
            .all(|c| attr_str(c, "cluster_kind") == Some("item"))
    );
    let labels = node_labels(&module);
    assert_eq!(
        labels,
        vec!["Home", "Download", "TextUSM", "Privacy", "Policy"]
    );
    let edges = document_ops(&module, "diagram.edge");
    assert_eq!(edges.len(), 4);
    assert_eq!(
        body_dict(edges[2]).get("kind"),
        Some(&Attr::str("textusm-tree-edge"))
    );
}

#[test]
fn deterministic_roundtrip_and_registry_fences() {
    let sources = [
        USER_STORY_MAP,
        MINDMAP,
        SEQUENCE,
        TABLE,
        ER,
        KANBAN,
        FREEFORM,
    ];
    for src in sources {
        let first = parse_ok(src);
        let second = parse_ok(src);
        assert_eq!(first, second, "parse determinism");
        assert_eq!(semantic_hash(&first), semantic_hash(&second));
        let text = print_generic(&first);
        let parsed = parse_generic(&text).expect("canonical text roundtrip");
        assert_eq!(print_generic(&parsed), text);
        assert_eq!(semantic_hash(&parsed), semantic_hash(&first));
        let bytes = encode_bitcode(&first).expect("bitcode encode");
        let decoded = decode_bitcode(&bytes).expect("bitcode decode");
        assert_eq!(semantic_hash(&decoded), semantic_hash(&first));
        let relaxed = TextUsmFrontend
            .parse(
                src,
                &FrontendOptions {
                    deterministic: false,
                    strict: false,
                },
            )
            .expect("relaxed options");
        assert_eq!(semantic_hash(&relaxed), semantic_hash(&first));
    }

    let fence = "\x60\x60\x60";
    let fenced_table = format!("{fence}textusm\n{TABLE}{fence}\n");
    let fenced_module = parse_ok(&fenced_table);
    assert_eq!(named(&fenced_module, "diagram.table").len(), 1);
    let tilde_fence = format!("~~~usm\n{KANBAN}~~~\n");
    let tilde_module = parse_ok(&tilde_fence);
    assert_eq!(named(&tilde_module, "diagram.board").len(), 1);
    let alias_direct = parse_ok(&format!("{fence}text-usm\n{FREEFORM}{fence}\n"));
    assert_eq!(named(&alias_direct, "diagram.node").len(), 5);

    let mut reg = FrontendRegistry::new();
    register_textusm_frontend(&mut reg).expect("register textusm");
    let routed = parse_text_with_registry(
        &reg,
        "textusm",
        &format!("{fence}usm\n{TABLE}{fence}\n"),
        &Text2IrOptions::default(),
    )
    .expect("text2ir fence routing through alias");
    verify_module(&routed).expect("routed module verifies");
    assert_eq!(named(&routed, "diagram.table").len(), 1);
    let routed_default = parse_text_with_registry(
        &reg,
        "textusm",
        &format!("{fence}textusm\n{FREEFORM}{fence}\n"),
        &Text2IrOptions::default(),
    )
    .expect("text2ir fence routing canonical");
    assert_eq!(named(&routed_default, "diagram.node").len(), 5);
}

#[test]
fn error_spans_for_indentation_kinds_unclosed_and_syntax() {
    let err = parse_textusm_to_module("#mindmap\nRoot\n  Child\n").expect_err("bad indent");
    let span = err.span.expect("bad indent span");
    assert_eq!((span.line, span.column), (3, 3));
    assert_eq!(err.frontend, "textusm");
    assert!(
        err.message.contains("invalid indentation"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module("#mindmap\nRoot\n        Child\n").expect_err("jump indent");
    let span = err.span.expect("jump span");
    assert_eq!((span.line, span.column), (3, 9));
    assert!(
        err.message.contains("expected at most level 1"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module("    Root\n").expect_err("first indented");
    let span = err.span.expect("first span");
    assert_eq!((span.line, span.column), (1, 5));
    assert!(
        err.message.contains("first content line"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module("#bogus\nRoot\n").expect_err("unknown kind");
    let span = err.span.expect("kind span");
    assert_eq!((span.line, span.column), (1, 1));
    assert!(
        err.message.contains("unknown TextUSM diagram kind 'bogus'"),
        "{}",
        err.message
    );

    let err =
        parse_textusm_to_module("#table\nHeader\n\tColumn1\n  Column2\n").expect_err("tab indent");
    let span = err.span.expect("tab span");
    assert_eq!((span.line, span.column), (4, 3));
    assert!(
        err.message.contains("invalid indentation"),
        "{}",
        err.message
    );

    let fence = "\x60\x60\x60";
    let err = parse_textusm_to_module(&format!("{fence}textusm\n#table\nA\n"))
        .expect_err("unterminated fence");
    let span = err.span.expect("fence span");
    assert_eq!((span.line, span.column), (1, 1));
    assert!(
        err.message.contains("unterminated textusm code fence"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module(&format!("{fence}python\nprint(1)\n{fence}\n"))
        .expect_err("bad fence language");
    let span = err.span.expect("language span");
    assert_eq!((span.line, span.column), (1, 1));
    assert!(
        err.message.contains("unsupported code fence language"),
        "{}",
        err.message
    );

    let unclosed = "#sequence\nparticipant\n    A\n    B\nloop\n    loop message\n";
    let err = parse_textusm_to_module(unclosed).expect_err("unclosed fragment");
    let span = err.span.expect("unclosed span");
    assert_eq!((span.line, span.column), (5, 1));
    assert!(
        err.message.contains("unclosed sequence fragment 'loop'"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module("#sequence\nparticipant\n    A\n    B\nA -> Ghost\n    Hi\n")
        .expect_err("unknown participant");
    let span = err.span.expect("participant span");
    assert_eq!(span.line, 5);
    assert!(
        err.message.contains("unknown participant 'Ghost'"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module("#sequence\nparticipant\n    A\n    B\nA ~> B\n    Oops\n")
        .expect_err("unknown arrow");
    assert!(
        err.message.contains("unrecognized sequence message"),
        "{}",
        err.message
    );
    let span = err.span.expect("arrow span");
    assert_eq!(span.line, 5);

    let err =
        parse_textusm_to_module("#er\nrelations\n    A < Missing\ntables\n    A\n        id int\n")
            .expect_err("unknown ER table");
    let span = err.span.expect("ER span");
    assert_eq!((span.line, span.column), (3, 5));
    assert!(
        err.message.contains("unknown table 'Missing'"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module("#er\nrelations\ntables\n").expect_err("ER missing tables");
    let span = err.span.expect("ER tables span");
    assert_eq!((span.line, span.column), (3, 1));
    assert!(
        err.message.contains("'tables' section has no tables"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module("#mindmap\nRoot\n    Child: |{\"bad\": }\n")
        .expect_err("bad settings");
    let span = err.span.expect("settings span");
    assert_eq!(span.line, 3);
    assert!(
        err.message.contains("invalid TextUSM attribute settings"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module("").expect_err("empty");
    let span = err.span.expect("empty span");
    assert_eq!((span.line, span.column), (1, 1));
    assert!(
        err.message.contains("empty TextUSM input"),
        "{}",
        err.message
    );

    let err = parse_textusm_to_module("#kanban\nTODO\n    card\n        nested\n")
        .expect_err("nested kanban card");
    let span = err.span.expect("kanban span");
    assert_eq!((span.line, span.column), (4, 9));
    assert!(
        err.message
            .contains("unsupported nested content under kanban card"),
        "{}",
        err.message
    );
}

fn assert_valid_svg(svg: &str, expected_label: &str) {
    assert!(
        svg.contains("<svg"),
        "SVG root missing: {}",
        &svg[..svg.len().min(120)]
    );
    assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(svg.contains("textusm-preview"));
    assert!(
        svg.contains(expected_label),
        "missing label {expected_label}"
    );
    assert!(svg.trim_end().ends_with("</svg>"));
}

#[test]
fn shared_drawir_materialization_and_svg_for_six_kinds() {
    let cases = [
        ("userstorymap", USER_STORY_MAP, "Press Tab to indent lines"),
        ("mindmap", MINDMAP, "WORK QUICKLY"),
        ("sequence", SEQUENCE, "object2"),
        ("table", TABLE, "Column1"),
        ("er", ER, "Diagram"),
        ("kanban", KANBAN, "task1"),
    ];
    for (kind, src, expected) in cases {
        let module = parse_ok(src);
        let draw = materialize_draw_module(&module)
            .unwrap_or_else(|err| panic!("{kind} materialize failed: {err}"));
        verify_module(&draw).unwrap_or_else(|err| panic!("{kind} draw verify failed: {err:?}"));
        assert_eq!(draw.ops.len(), 1);
        assert_eq!(draw.ops[0].name, "draw.scene");
        let scene_ops = &draw.ops[0].regions[0].ops;
        assert!(scene_ops.iter().any(|op| op.name == "draw.shape"));
        assert!(scene_ops.iter().any(|op| op.name == "draw.text"));
        let svg =
            render_preview_svg(&module).unwrap_or_else(|err| panic!("{kind} render failed: {err}"));
        assert_valid_svg(&svg, expected);
        let via_alias = render_diagram_module_svg(&module).expect("alias render");
        assert_eq!(svg, via_alias);
    }
    assert!(
        named(&parse_ok(SEQUENCE), "diagram.edge")
            .iter()
            .any(|e| attr_str(e, "edge_kind") == Some("message"))
    );
    let table_svg = parse_and_render_svg(TABLE).expect("parse and render table");
    assert_valid_svg(&table_svg, "Column1");

    let freeform = parse_ok(FREEFORM);
    let svg = render_preview_svg(&freeform).expect("freeform svg");
    assert_valid_svg(&svg, "TextUSM");
}
