//! T-014 transitional check: a parsed graph projects into chunk storage and
//! decodes back to the verified diagram module exactly.

use drawing_ir::StorageModule;
use graphviz::cgraph::parser::parse_dot;
use graphviz::ir_frontend::{graph_to_module, graph_to_storage};

#[test]
fn parsed_graph_projects_to_chunk_storage() {
    let graph =
        parse_dot("digraph G { a -> b [label=\"x\"]; subgraph cluster_c { c; } }").expect("parse");
    let direct = graph_to_module(&graph);
    let storage = graph_to_storage(&graph).expect("storage");
    let decoded = storage.to_model().expect("decode");
    assert_eq!(decoded, direct);
    assert_eq!(
        drawing_ir::print_generic(&decoded),
        drawing_ir::print_generic(&direct)
    );
    assert!(storage.dir.total_bytes() > 0);
}
