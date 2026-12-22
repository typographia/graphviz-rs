//! T-030: full graphviz Layout working columns round-trip through the
//! fixed-column layout-state chunk with every field preserved.

use drawing_ir::layout_state::LayoutStateChunk;
use graphviz::cgraph::model::{
    Bezier, Charset, ClusterGeom, LabelAnchor, Layout, NodeGeom, PolyEmit, RenderChannel, Spline,
};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use graphviz::layout_storage::{layout_from_state, layout_to_state};

fn assert_roundtrip(layout: &Layout) {
    let state = layout_to_state(layout);
    let chunk = LayoutStateChunk::encode(&state).expect("encode state");
    let decoded = chunk.decode().expect("decode state");
    assert_eq!(decoded, state);
    let restored = layout_from_state(&decoded).expect("restore layout");
    assert_eq!(&restored, layout);
}

#[test]
fn laid_out_graph_layout_round_trips_through_state_chunk() {
    for source in [
        "digraph { a -> b; a -> c; subgraph cluster_x { label=\"X\"; d -> e; } c -> d; }",
        "digraph { node [shape=record]; a [label=\"{<p> one|two}\"]; b [label=\"{x|y}\"]; a:p -> b; }",
        "graph { a -- b; b -- c [label=\"edge\", headlabel=\"h\", taillabel=\"t\"]; }",
    ] {
        let mut graph = parse_dot(source).expect("parse");
        gvc::layout(&mut graph, Engine::Dot).expect("layout");
        assert_roundtrip(&graph.layout);
    }
}

#[test]
fn channels_anchors_and_geometry_columns_round_trip() {
    let layout = Layout {
        pos_attr: vec![Some([1.5, 2.5]), None].into(),
        pos: vec![Some((3.0, 4.0)), None].into(),
        ndim: 2,
        nop_level: 1,
        splines: vec![
            Some(Spline {
                list: vec![Bezier {
                    list: vec![(0.0, 0.0), (1.0, 2.0)],
                    sflag: 1,
                    eflag: 2,
                    sp: (0.0, 0.0),
                    ep: (1.0, 2.0),
                }],
                bb: ((0.0, 0.0), (1.0, 2.0)),
            }),
            None,
        ]
        .into(),
        user_splines: vec![None].into(),
        geometry_published: true,
        edge_label_pos: vec![Some((5.0, 6.0))].into(),
        edge_label_set: vec![true].into(),
        head_label_set: vec![false].into(),
        tail_label_set: vec![true].into(),
        head_label_pos: vec![None].into(),
        tail_label_pos: vec![Some((7.0, 8.0))].into(),
        node_xlabel_pos: vec![Some((9.0, 10.0))].into(),
        edge_xlabel_pos: vec![None].into(),
        bb: ((-1.0, -2.0), (3.0, 4.0)),
        clusters: vec![ClusterGeom {
            bb: ((1.0, 2.0), (3.0, 4.0)),
            label_pos: Some((2.0, 3.0)),
            label_dimen: Some((11.0, 12.0)),
        }]
        .into(),
        root_label_pos: Some((1.0, 1.0)),
        root_label_dimen: Some((2.0, 2.0)),
        cluster_label_side: 2,
        has_labels: 3,
        node_geom: vec![
            Some(NodeGeom {
                bb: ((0.0, 0.0), (10.0, 20.0)),
                ht: 10.0,
                lw: 5.0,
                rw: 5.0,
            }),
            None,
        ]
        .into(),
        record_rects: vec![Some(vec![((0.0, 0.0), (1.0, 1.0))]), None].into(),
        polygon: vec![
            Some(PolyEmit {
                vertices: vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)],
                sides: 3,
                width: 2.0,
                height: 3.0,
            }),
            None,
        ]
        .into(),
        cluster_paths: vec![vec![], vec![0, 1]].into(),
        charset: Charset::Latin1,
        state_gvsplines: true,
        clust_node: vec![true, false].into(),
        has_clust_edge: true,
        clust_compound: vec![false, true].into(),
        node_channel: vec![
            Some(RenderChannel {
                opacity: Some(0.5),
                visible: Some(false),
            }),
            None,
        ]
        .into(),
        edge_channel: vec![Some(RenderChannel {
            opacity: None,
            visible: Some(true),
        })]
        .into(),
        node_label_channel: vec![None].into(),
        edge_label_channel: vec![Some(RenderChannel {
            opacity: Some(1.0),
            visible: None,
        })]
        .into(),
        root_label_channel: Some(RenderChannel {
            opacity: Some(0.25),
            visible: Some(true),
        }),
        cluster_label_channels: vec![
            None,
            Some(RenderChannel {
                opacity: None,
                visible: None,
            }),
        ]
        .into(),
        node_label_anchor: vec![Some(LabelAnchor {
            percent: Some(0.5),
            fixed: None,
        })]
        .into(),
        node_xlabel_anchor: vec![None].into(),
        edge_label_anchor: vec![Some(LabelAnchor {
            percent: Some(0.25),
            fixed: Some((11.0, 12.0)),
        })]
        .into(),
        edge_xlabel_anchor: vec![None].into(),
        head_label_anchor: vec![None].into(),
        tail_label_anchor: vec![Some(LabelAnchor {
            percent: None,
            fixed: Some((13.0, 14.0)),
        })]
        .into(),
        root_label_anchor: Some(LabelAnchor {
            percent: Some(0.75),
            fixed: None,
        }),
        cluster_label_anchors: vec![None].into(),
    };
    assert_roundtrip(&layout);
}
