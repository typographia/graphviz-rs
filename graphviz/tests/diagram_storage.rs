//! T-014/T-031: parser output is backed by the diagram chunk; the Graph reads
//! attribute tables through the chunk façade and writes go to an overlay, and
//! the chunk round-trips topology, attribute flags/order, events and headers.

use graphviz::cgraph::parser::parse_dot;
use graphviz::cgraph::write::{Mode, agwrite_mode};
use graphviz::diagram_storage::{
    attach_diagram_chunk, graph_from_diagram_chunk, graph_to_diagram_chunk,
};
use std::sync::Arc;

const SRC: &str = r#"digraph G {
  graph [rankdir=LR, bgcolor="white"];
  node [shape=box];
  edge [color=blue];
  subgraph cluster_c {
    label="C";
    a [label="A", URL="a.html", tooltip="tip"];
    b [label=<<b>html</b>>];
    a -> b [label="ab", headlabel="h", taillabel="t"];
  }
  c -> a [style=dashed];
}"#;

fn canonical(graph: &graphviz::cgraph::model::Graph) -> String {
    let mut out = Vec::new();
    agwrite_mode(graph, &mut out, Mode::Canon).expect("write canon");
    String::from_utf8(out).expect("utf8")
}

#[test]
fn parsed_graph_reads_chunk_and_preserves_canonical_bytes() {
    let graph = parse_dot(SRC).expect("parse");
    assert!(graph.has_diagram_chunk());
    assert!(graph.is_chunk_backed());
    assert_eq!(
        graph.node_attr(0, "label"),
        Some("A"),
        "base attribute reads come from the chunk table"
    );
    assert_eq!(
        graph.attr(&[], graphviz::cgraph::model::AttrCat::Graph, "bgcolor"),
        Some("white")
    );
    let roundtrip =
        graph_from_diagram_chunk(&Arc::new(graph_to_diagram_chunk(&graph).expect("encode")))
            .expect("decode");
    assert!(roundtrip.has_diagram_chunk());
    assert!(roundtrip.is_chunk_backed());
    assert_eq!(canonical(&graph), canonical(&roundtrip));
    assert_eq!(
        graph.nodes.iter().map(|(k, v)| (k, *v)).collect::<Vec<_>>(),
        roundtrip
            .nodes
            .iter()
            .map(|(k, v)| (k, *v))
            .collect::<Vec<_>>()
    );
    assert_eq!(graph.parse_events(), roundtrip.parse_events());
    assert_eq!(graph.cmd_graph_attrs(), roundtrip.cmd_graph_attrs());
}

#[test]
fn graph_read_facade_uses_overlay_and_republishes_it() {
    let mut graph = parse_dot(SRC).expect("parse");
    assert!(graph.has_diagram_chunk());
    graph.set_node_attr(0, "label", "changed");
    assert_eq!(graph.node_attr(0, "label"), Some("changed"));
    graph.set_attr(
        &[],
        graphviz::cgraph::model::AttrCat::Graph,
        "custom",
        "new",
    );
    assert_eq!(
        graph.attr(&[], graphviz::cgraph::model::AttrCat::Graph, "custom"),
        Some("new")
    );
    assert_eq!(
        graph.attr(&[], graphviz::cgraph::model::AttrCat::Graph, "bgcolor"),
        Some("white")
    );
    let chunk = Arc::new(graph_to_diagram_chunk(&graph).expect("republish"));
    let rebuilt = graph_from_diagram_chunk(&chunk).expect("decode");
    assert_eq!(rebuilt.node_attr(0, "label"), Some("changed"));
    assert_eq!(
        rebuilt.attr(&[], graphviz::cgraph::model::AttrCat::Graph, "custom"),
        Some("new")
    );
    assert_eq!(canonical(&graph), canonical(&rebuilt));
    let mut target = parse_dot(SRC).expect("parse target");
    attach_diagram_chunk(&mut target, chunk).expect("reattach");
    assert!(target.has_diagram_chunk());
    assert!(target.is_chunk_backed());
}

#[test]
fn malformed_diagram_chunks_fail_closed() {
    let graph = parse_dot(SRC).expect("parse");
    let chunk = graph_to_diagram_chunk(&graph).expect("encode");
    let bytes = drawing_ir::diagram_chunk::encode_diagram_chunk_bytes(&chunk);
    assert!(drawing_ir::diagram_chunk::decode_diagram_chunk_bytes(&bytes).is_ok());
    let mut truncated = bytes.clone();
    truncated.truncate(bytes.len() - 1);
    assert!(drawing_ir::diagram_chunk::decode_diagram_chunk_bytes(&truncated).is_err());
    let mut bad_column = bytes;
    bad_column[8 + 20] = 0xff;
    assert!(drawing_ir::diagram_chunk::decode_diagram_chunk_bytes(&bad_column).is_err());
}

#[test]
fn overlay_preserves_flags_and_attribute_order_across_republish() {
    use graphviz::cgraph::model::AttrCat;
    let mut graph = parse_dot(SRC).expect("parse");
    assert!(graph.set_attr_html(&[], AttrCat::Graph, "bgcolor", "black", true));
    graph.set_attr(&[], AttrCat::Graph, "custom", "new");
    assert_eq!(graph.attrs.graph.get("bgcolor"), Some("black"));
    assert!(graph.attrs.graph.is_html("bgcolor"));
    assert_eq!(graph.attrs.graph.get("custom"), Some("new"));
    assert!(
        graph
            .attrs
            .graph
            .def("custom")
            .expect("custom overlay")
            .print
    );
    let encoded: Vec<_> = graph
        .attrs
        .graph
        .iter()
        .map(|d| (d.name.to_string(), d.defval.to_string(), d.print, d.html))
        .collect();
    let chunk = Arc::new(graph_to_diagram_chunk(&graph).expect("republish"));
    let rebuilt = graph_from_diagram_chunk(&chunk).expect("decode");
    let decoded: Vec<_> = rebuilt
        .attrs
        .graph
        .iter()
        .map(|d| (d.name.to_string(), d.defval.to_string(), d.print, d.html))
        .collect();
    assert_eq!(decoded, encoded);
    assert_eq!(canonical(&graph), canonical(&rebuilt));
}

#[test]
fn attach_diagram_chunk_rejects_mismatched_graphs() {
    let source = parse_dot(SRC).expect("parse");
    let chunk = Arc::new(graph_to_diagram_chunk(&source).expect("encode"));
    let mut target = parse_dot("digraph { x -> y; }").expect("parse target");
    assert!(matches!(
        attach_diagram_chunk(&mut target, chunk.clone()),
        Err(drawing_ir::diagram_chunk::DiagramChunkError::CountMismatch { .. })
    ));
    let mut same_count = parse_dot("digraph { p; q; r; s; }").expect("parse same count");
    assert!(matches!(
        attach_diagram_chunk(&mut same_count, chunk),
        Err(drawing_ir::diagram_chunk::DiagramChunkError::CountMismatch { .. })
    ));
}

#[test]
fn diagram_chunk_roundtrips_anonymous_subgraphs_events_and_headers() {
    let fixtures = [
        r#"digraph H {
            rankdir=LR; bgcolor="white";
            { rank=same; a; b; }
            subgraph cluster_z { label="z"; c -> d [key="k1"]; }
            a -> b [key="k1"]; a -> b [key="k2"];
            "html name" [label=<<b>x</b>>];
        }"#,
        r#"strict graph G {
            a -- b;
            a -- b;
            subgraph { node [shape=box]; b -- c; }
            a [label="{<p1>one|<p2>two}"];
        }"#,
    ];
    for source in fixtures {
        let graph = parse_dot(source).expect("parse fixture");
        assert!(graph.has_diagram_chunk(), "parser attaches chunk facade");
        let chunk = Arc::new(graph_to_diagram_chunk(&graph).expect("encode"));
        let decoded = graph_from_diagram_chunk(&chunk).expect("decode");
        assert_eq!(canonical(&graph), canonical(&decoded));
        assert_eq!(graph.parse_events(), decoded.parse_events());
        assert_eq!(graph.cmd_graph_attrs(), decoded.cmd_graph_attrs());
        assert_eq!(graph.seq(), decoded.seq());
        assert_eq!(graph.strict(), decoded.strict());
        assert_eq!(graph.kind(), decoded.kind());
        assert_eq!(graph.name(), decoded.name());
        assert_eq!(graph.name_html(), decoded.name_html());
        assert_eq!(graph.n_nodes(), decoded.n_nodes());
        assert_eq!(graph.edges.len(), decoded.edges.len());
        assert_eq!(graph.subgraphs.len(), decoded.subgraphs.len());
    }
}

#[test]
fn chunk_facade_streams_rows_and_isolates_overlay_writes() {
    let graph = parse_dot(SRC).expect("parse");
    assert!(graph.is_chunk_backed());
    let before: Vec<(String, String, bool, bool)> = graph
        .attrs
        .graph
        .iter()
        .map(|d| (d.name.to_string(), d.defval.to_string(), d.print, d.html))
        .collect();
    let def = graph
        .attrs
        .graph
        .def("bgcolor")
        .expect("bgcolor comes from the chunk table");
    assert_eq!(def.defval, "white");
    assert!(def.print);
    assert!(!def.html);
    assert!(graph.attrs.graph.contains("bgcolor"));
    assert!(!graph.attrs.graph.contains("missing"));

    let chunk_before = Arc::clone(graph.diagram_chunk().expect("chunk facade"));
    let mut clone = graph.clone();
    assert!(clone.is_chunk_backed());
    assert!(Arc::ptr_eq(
        &chunk_before,
        clone.diagram_chunk().expect("shared chunk")
    ));
    assert!(clone.set_node_attr(0, "label", "clone-only"));
    assert!(Arc::ptr_eq(
        &chunk_before,
        clone.diagram_chunk().expect("overlay keeps chunk")
    ));
    assert!(Arc::ptr_eq(
        &chunk_before,
        graph.diagram_chunk().expect("origin keeps chunk")
    ));
    assert_eq!(graph.node_attr(0, "label"), Some("A"));
    assert_eq!(clone.node_attr(0, "label"), Some("clone-only"));
    clone.set_attr(&[], graphviz::cgraph::model::AttrCat::Graph, "extra", "v");
    assert_eq!(
        graph.attr(&[], graphviz::cgraph::model::AttrCat::Graph, "extra"),
        None
    );
    assert_eq!(
        clone.attr(&[], graphviz::cgraph::model::AttrCat::Graph, "extra"),
        Some("v")
    );
    assert_eq!(graph.attrs.graph.len(), before.len());
    assert_eq!(clone.attrs.graph.len(), before.len() + 1);
    let after: Vec<(String, String, bool, bool)> = clone
        .attrs
        .graph
        .iter()
        .map(|d| (d.name.to_string(), d.defval.to_string(), d.print, d.html))
        .collect();
    assert_eq!(after.len(), before.len() + 1);
    assert!(after.windows(2).all(|w| w[0].0 < w[1].0));
    assert!(
        after
            .iter()
            .any(|(name, val, _, _)| name == "extra" && val == "v")
    );
}
#[test]
fn parse_writes_attributes_into_chunk_builder_without_final_walk() {
    graphviz::ir_path::reset();
    let graph = parse_dot(SRC).expect("parse");
    let snap = graphviz::ir_path::snapshot();
    assert_eq!(snap.diagram_chunk_exports, 0, "{snap:?}");
    assert_eq!(snap.diagram_attr_table_walks, 0, "{snap:?}");
    assert_eq!(snap.diagram_dict_walks, 0, "{snap:?}");
    assert!(graph.is_chunk_backed());
    assert!(!graph.attrs.graph.is_parser_backed());
    assert!(!graph.attrs.node.is_parser_backed());
    assert!(!graph.attrs.edge.is_parser_backed());
    assert!(!graph.attrs.own.is_parser_backed());
    let chunk = graph.diagram_chunk().expect("diagram chunk");
    fn total_edges(graph: &graphviz::cgraph::model::Graph) -> usize {
        graph.edges.len() + graph.subgraphs.iter().map(total_edges).sum::<usize>()
    }
    assert_eq!(chunk.node_count().expect("nodes") as usize, graph.n_nodes());
    assert_eq!(
        chunk.edge_count().expect("edges") as usize,
        total_edges(&graph)
    );
    let _ = graph_to_diagram_chunk(&graph).expect("explicit export");
    let explicit = graphviz::ir_path::snapshot();
    assert!(explicit.diagram_attr_table_walks > 0, "{explicit:?}");
    assert!(explicit.diagram_dict_walks > 0, "{explicit:?}");
}

fn assert_all_attrs_chunk_backed(graph: &graphviz::cgraph::model::Graph) {
    for list in [
        &graph.attrs.graph,
        &graph.attrs.node,
        &graph.attrs.edge,
        &graph.attrs.own,
    ] {
        assert!(list.is_chunk_backed(), "graph table not chunk-backed");
        assert!(!list.is_parser_backed(), "parser table survived publish");
    }
    for (_, node) in graph.iter_nodes() {
        assert!(node.attrs.is_chunk_backed());
        assert!(!node.attrs.is_parser_backed());
    }
    for edge in &graph.edges {
        assert!(edge.attrs.is_chunk_backed());
        assert!(!edge.attrs.is_parser_backed());
    }
    for subgraph in &graph.subgraphs {
        assert_all_attrs_chunk_backed(subgraph);
    }
}

#[test]
fn node_names_and_html_live_in_chunk_rows_without_owned_copies() {
    let graph = parse_dot(SRC).expect("parse");
    assert_eq!(graph.node_name(0), "a");
    assert_eq!(graph.node_name(1), "b");
    let rebuilt =
        graph_from_diagram_chunk(&Arc::new(graph_to_diagram_chunk(&graph).expect("encode")))
            .expect("decode");
    assert!(rebuilt.is_chunk_backed());
    for (id, _) in graph.iter_nodes() {
        assert_eq!(rebuilt.node_name(id), graph.node_name(id));
        assert_eq!(rebuilt.node_html(id), graph.node_html(id));
    }
    let source = parse_dot("digraph G { x; y; }").expect("parse source");
    let chunk = Arc::new(graph_to_diagram_chunk(&source).expect("encode source"));
    let mut owned = {
        use graphviz::cgraph::model::{Graph, GraphKind};
        let mut g = Graph::new(GraphKind::Digraph, "G", false);
        assert_eq!(g.add_node(&[], "x"), 0);
        assert_eq!(g.add_node(&[], "y"), 1);
        g
    };
    assert!(!owned.is_chunk_backed(), "fresh graph owns its node names");
    attach_diagram_chunk(&mut owned, chunk).expect("attach converts node metadata");
    assert!(owned.is_chunk_backed());
    assert_eq!(owned.node_name(0), "x");
    assert_eq!(owned.node_name(1), "y");
}

#[test]
fn parsed_graph_records_are_written_directly_and_read_back_from_chunk() {
    let graph = parse_dot(SRC).expect("parse");
    assert_all_attrs_chunk_backed(&graph);
    assert!(graph.parse_events_are_chunk_backed());
    assert!(graph.cmd_graph_attrs_are_chunk_backed());
    let chunk = graph.diagram_chunk().expect("diagram chunk");
    let root = chunk.graph(0).expect("root graph");
    assert_eq!(root.name, "G");
    assert_eq!(root.seq, graph.seq());
    assert_eq!(root.edge_count as usize, graph.edges.len());
    assert_eq!(chunk.node_count().expect("nodes") as usize, graph.n_nodes());
    let root_edges = chunk.graph_edges(0).expect("root edges");
    assert_eq!(root_edges.len(), graph.edges.len());
    for (edge, record) in graph.edges.iter().zip(root_edges.iter()) {
        assert_eq!(record.tail as usize, edge.tail);
        assert_eq!(record.head as usize, edge.head);
        assert_eq!(record.key, edge.key);
    }
    let root_dict = chunk.graph_dict_entries(0).expect("root dict");
    assert_eq!(root_dict.len(), graph.nodes.iter().count());
    // Parse records dictionary membership as nodes join each scope, so the row
    // order is membership order rather than the live `Dict` bucket order.
    let mut live: Vec<(&str, usize)> = graph.nodes.iter().map(|(key, id)| (key, *id)).collect();
    let mut recorded: Vec<(&str, usize)> = root_dict
        .iter()
        .map(|(key, id)| (*key, *id as usize))
        .collect();
    live.sort_unstable();
    recorded.sort_unstable();
    assert_eq!(live, recorded);
    let events = chunk.graph_events(0).expect("events");
    assert_eq!(events.len(), graph.parse_events().len());
    assert_eq!(
        chunk.graph_cmd_attrs(0).expect("cmd attrs").len(),
        graph.cmd_graph_attrs().len()
    );
    let subgraph = chunk.graph(1).expect("subgraph");
    assert_eq!(subgraph.parent, Some(0));
    assert_eq!(subgraph.name, "cluster_c");
    assert_eq!(
        chunk.graph_edges(1).expect("subgraph edges").len(),
        graph.subgraphs[0].edges.len()
    );
}

#[test]
fn reconstructed_events_and_cmd_attrs_stay_chunk_backed() {
    let source = parse_dot(SRC).expect("parse");
    let rebuilt =
        graph_from_diagram_chunk(&Arc::new(graph_to_diagram_chunk(&source).expect("encode")))
            .expect("decode");
    assert!(rebuilt.parse_events_are_chunk_backed());
    assert!(rebuilt.cmd_graph_attrs_are_chunk_backed());
    assert_eq!(rebuilt.parse_events(), source.parse_events());
    assert_eq!(rebuilt.cmd_graph_attrs(), source.cmd_graph_attrs());
    let mut graph = rebuilt;
    graph.push_cmd_graph_attr("rankdir", "TB");
    assert_eq!(graph.proto_graph_attr("rankdir"), Some("TB"));
    let with_cmd = graph.cmd_graph_attrs();
    assert_eq!(
        with_cmd.last(),
        Some(&("rankdir".to_string(), "TB".to_string()))
    );
    graph.set_cmd_graph_attrs(vec![("only".to_string(), "1".to_string())]);
    assert_eq!(
        graph.cmd_graph_attrs(),
        vec![("only".to_string(), "1".to_string())]
    );
    assert_eq!(graph.proto_graph_attr("only"), Some("1"));
    assert_eq!(graph.proto_graph_attr("rankdir"), None);
    let events = vec![graphviz::cgraph::model::ParseEvent::GraphOpen];
    graph.set_parse_events(events.clone());
    assert_eq!(graph.parse_events(), events);
    let exported = graph_from_diagram_chunk(&Arc::new(
        graph_to_diagram_chunk(&graph).expect("republish overlay"),
    ))
    .expect("decode overlay");
    assert_eq!(exported.parse_events(), events);
    assert_eq!(
        exported.cmd_graph_attrs(),
        vec![("only".to_string(), "1".to_string())]
    );
}

#[test]
fn parsed_overlay_writes_after_publish_keep_shared_chunk() {
    let mut graph = parse_dot(SRC).expect("parse");
    let chunk_before = Arc::clone(graph.diagram_chunk().expect("chunk"));
    assert_eq!(graph.node_attr(0, "label"), Some("A"));
    assert!(graph.set_node_attr_html(0, "label", "overlay", false));
    assert!(Arc::ptr_eq(
        &chunk_before,
        graph.diagram_chunk().expect("overlay keeps shared chunk")
    ));
    assert!(graph.is_chunk_backed());
    assert_all_attrs_chunk_backed(&graph);
    assert_eq!(graph.node_attr(0, "label"), Some("overlay"));
    assert_eq!(graph.node_attr(2, "label"), Some("\\N"));
    graph.push_cmd_graph_attr("rankdir", "TB");
    assert_eq!(
        graph.cmd_graph_attrs(),
        vec![("rankdir".to_string(), "TB".to_string())]
    );
    let explicit = graph_to_diagram_chunk(&graph).expect("explicit export");
    let rebuilt = graph_from_diagram_chunk(&Arc::new(explicit)).expect("reconstruct");
    assert_eq!(rebuilt.node_attr(0, "label"), Some("overlay"));
    assert_eq!(
        rebuilt.cmd_graph_attrs(),
        vec![("rankdir".to_string(), "TB".to_string())]
    );
}

#[test]
fn post_parse_defaults_keep_chunk_backed_facade_and_roundtrip() {
    let source = r#"digraph G {
        a -> b;
        node [shape=box, style=filled];
        edge [color=red];
        c -> d;
        subgraph cluster_x { e -> f; }
    }"#;
    let graph = parse_dot(source).expect("parse");
    assert!(graph.is_chunk_backed());
    assert_eq!(
        graph
            .diagram_chunk()
            .expect("diagram chunk")
            .node_count()
            .expect("node count"),
        6
    );
    assert!(graph.attrs.graph.is_chunk_backed());
    assert!(!graph.attrs.graph.is_owned_backed());
    assert_eq!(graph.attrs.node.get("shape"), Some("box"));
    assert_eq!(graph.attrs.edge.get("color"), Some("red"));
    assert_eq!(graph.node_attr(2, "shape"), Some("box"));
    assert_eq!(graph.edge_attr(&[], 1, "color"), Some("red"));
    assert_eq!(
        graph.subgraph(&[0]).edges[0].attrs.get("color"),
        Some("red")
    );
    let chunk = Arc::new(graph_to_diagram_chunk(&graph).expect("encode"));
    let decoded = graph_from_diagram_chunk(&chunk).expect("decode");
    assert!(decoded.is_chunk_backed());
    assert_eq!(canonical(&graph), canonical(&decoded));
}

#[test]
fn parsed_dict_rows_record_membership_per_scope_without_freeze_walk() {
    use graphviz::cgraph::model::Graph;
    fn sorted_membership(graph: &Graph) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = graph
            .nodes
            .iter()
            .map(|(key, id)| (key.to_string(), *id))
            .collect();
        out.sort_unstable();
        out
    }
    fn check_scope(
        graph: &Graph,
        chunk: &drawing_ir::diagram_chunk::DiagramChunk,
        index: &mut u32,
    ) {
        let dict = chunk.graph_dict_entries(*index).expect("dict rows");
        let mut recorded: Vec<(String, usize)> = dict
            .iter()
            .map(|(key, id)| (key.to_string(), *id as usize))
            .collect();
        recorded.sort_unstable();
        assert_eq!(recorded, sorted_membership(graph), "graph {index}");
        for subgraph in &graph.subgraphs {
            *index += 1;
            check_scope(subgraph, chunk, index);
        }
    }

    graphviz::ir_path::reset();
    let graph = parse_dot(SRC).expect("parse");
    let snap = graphviz::ir_path::snapshot();
    assert_eq!(snap.diagram_dict_walks, 0, "{snap:?}");
    let chunk = graph.diagram_chunk().expect("diagram chunk");
    assert_eq!(chunk.graph_count().expect("graphs"), 2);
    let mut index = 0;
    check_scope(&graph, chunk, &mut index);

    let exported = Arc::new(graph_to_diagram_chunk(&graph).expect("explicit export"));
    let rebuilt = graph_from_diagram_chunk(&exported).expect("decode exported chunk");
    assert_eq!(canonical(&rebuilt), canonical(&graph));
}

#[test]
fn graph_headers_read_from_chunk_rows_without_owned_copies() {
    use graphviz::cgraph::model::GraphKind;
    let graph = parse_dot(SRC).expect("parse");
    assert!(graph.is_chunk_backed());
    graphviz::ir_path::reset();
    assert_eq!(graph.name(), "G");
    assert_eq!(graph.kind(), GraphKind::Digraph);
    assert!(!graph.strict());
    assert!(!graph.name_html());
    assert_eq!(graph.subgraph(&[0]).name(), "cluster_c");
    assert_eq!(graph.subgraph(&[0]).kind(), GraphKind::Digraph);
    let snap = graphviz::ir_path::snapshot();
    assert!(
        snap.graph_header_reads > 0,
        "header fields did not read the chunk row: {snap:?}"
    );
}

#[test]
fn graph_header_overlay_writes_republish_to_chunk() {
    let mut graph = parse_dot("digraph G { a -> b; }").expect("parse");
    assert!(graph.is_chunk_backed());
    let before = graph.graph_seq();
    let added = graph.open_subgraph(&[], Some("added"));
    assert_eq!(added, 0);
    assert_eq!(
        graph.graph_seq(),
        before + 1,
        "post-freeze mutation must update the header overlay"
    );
    let chunk = graph_to_diagram_chunk(&graph).expect("republish");
    let root = chunk.graph(0).expect("root header");
    assert_eq!(root.graph_seq, before + 1);
    assert_eq!(root.name, "G");
    let rebuilt = graph_from_diagram_chunk(&Arc::new(chunk)).expect("decode");
    assert_eq!(rebuilt.graph_seq(), before + 1);
    assert_eq!(rebuilt.name(), "G");
}

#[test]
fn attach_converts_owned_header_to_chunk_rows() {
    use graphviz::cgraph::model::{Graph, GraphKind};
    let source = parse_dot("digraph G { x; y; }").expect("parse source");
    let chunk = Arc::new(graph_to_diagram_chunk(&source).expect("encode source"));
    let mut owned = Graph::new(GraphKind::Digraph, "G", false);
    assert_eq!(owned.add_node(&[], "x"), 0);
    assert_eq!(owned.add_node(&[], "y"), 1);
    assert!(!owned.is_chunk_backed());
    attach_diagram_chunk(&mut owned, chunk).expect("attach");
    assert!(owned.is_chunk_backed());
    graphviz::ir_path::reset();
    assert_eq!(owned.name(), "G");
    assert_eq!(owned.kind(), GraphKind::Digraph);
    assert!(
        graphviz::ir_path::snapshot().graph_header_reads > 0,
        "attached header still read owned fields"
    );
}

#[test]
fn deep_nested_default_inheritance_matches_reconstruction() {
    let depth = 20usize;
    let mut src = String::from("digraph G {\n  node [shape=box];\n");
    for level in 0..depth {
        src.push_str(&format!("  subgraph cluster_d{level} {{\n"));
        if level == 5 {
            src.push_str("    node [shape=hexagon];\n");
        }
    }
    src.push_str("    deep [label=\"deep node\"];\n");
    for _ in 0..depth {
        src.push_str("  }\n");
    }
    src.push_str("}\n");

    let graph = parse_dot(&src).expect("parse deep graph");
    let mut path = Vec::new();
    for level in 0..depth {
        path.push(0);
        let scope = graph.subgraph(&path);
        assert_eq!(scope.subgraphs.len(), usize::from(level + 1 < depth));
    }
    let deep = graph
        .subgraph(&path)
        .nodes
        .iter()
        .next()
        .expect("deep node");
    assert_eq!(*deep.1, 0, "only one node in the deep scope");
    assert_eq!(graph.node_attr(0, "shape"), Some("hexagon"));
    assert_eq!(graph.node_attr(0, "label"), Some("deep node"));

    let exported = Arc::new(graph_to_diagram_chunk(&graph).expect("export"));
    let rebuilt = graph_from_diagram_chunk(&exported).expect("reconstruct");
    assert_eq!(canonical(&graph), canonical(&rebuilt));
    assert_eq!(rebuilt.node_attr(0, "shape"), Some("hexagon"));
}
