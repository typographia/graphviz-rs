//! T-013: a completed layout publishes to the shared layout chunk.

use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};

#[test]
fn completed_layout_publishes_roundtrippable_chunk() {
    let mut graph =
        parse_dot("digraph { a -> b; a -> c; subgraph cluster_x { c -> d; } }").expect("parse");
    gvc::layout(&mut graph, Engine::Dot).expect("layout");
    let chunk = graph.layout.publish_layout_chunk(&graph).expect("chunk");
    let decoded = chunk.decode().expect("decode");
    let direct = graph.layout.to_layout_result(&graph);
    assert_eq!(decoded.nodes.len(), direct.nodes.len());
    assert_eq!(decoded.edges.len(), direct.edges.len());
    assert_eq!(decoded.clusters.len(), direct.clusters.len());
    assert_eq!(decoded.graph_size, direct.graph_size);
    for (a, b) in decoded.nodes.iter().zip(&direct.nodes) {
        assert_eq!(a.id, b.id);
        assert_eq!((a.x, a.y), (b.x, b.y));
    }
    assert!(chunk.byte_len() > 0);
}
