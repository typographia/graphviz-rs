//! T-030: full graphviz Layout working columns round-trip through the
//! fixed-column layout-state chunk with every field preserved.

use drawing_ir::layout_state::LayoutStateChunk;
use graphviz::cgraph::model::{
    Bezier, Charset, ClusterGeom, LabelAnchor, Layout, NodeGeom, PolyEmit, RenderChannel, Spline,
};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use graphviz::layout_storage::{layout_from_state, layout_to_state, publish_layout_state_chunk};

fn assert_roundtrip(layout: &Layout) {
    let state = layout_to_state(layout);
    let chunk = LayoutStateChunk::encode(&state).expect("encode state");
    let published = publish_layout_state_chunk(layout).expect("stream publish");
    assert!(published.equivalent(&chunk));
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
        dagre_height: None,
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

#[test]
fn layout_state_chunk_view_reads_the_published_columns() {
    let mut graph = parse_dot(
        "digraph { a -> b [label=\"e\", headlabel=\"h\", taillabel=\"t\"]; subgraph cluster_x { label=\"X\"; c -> d; } c -> a; }",
    )
    .expect("parse");
    gvc::layout(&mut graph, Engine::Dot).expect("layout");
    let chunk = publish_layout_state_chunk(&graph.layout).expect("publish");
    let view = chunk.view();
    assert_eq!(view.nop_level(), graph.layout.nop_level);
    assert_eq!(view.geometry_published(), graph.layout.geometry_published);
    assert_eq!(view.bb().x0, graph.layout.bb.0.0);
    assert_eq!(view.bb().y1, graph.layout.bb.1.1);
    assert_eq!(
        view.root_label_pos().map(|p| (p.x, p.y)),
        graph.layout.root_label_pos
    );
    assert_eq!(
        view.root_label_dimen().map(|p| (p.x, p.y)),
        graph.layout.root_label_dimen
    );
    assert_eq!(view.ndim(), graph.layout.ndim);
    assert_eq!(view.charset(), graph.layout.charset as u8);
    assert_eq!(view.cluster_label_side(), graph.layout.cluster_label_side);
    assert_eq!(view.has_labels(), graph.layout.has_labels);
    assert_eq!(view.state_gvsplines(), graph.layout.state_gvsplines);
    assert_eq!(view.has_clust_edge(), graph.layout.has_clust_edge);
    for i in 0..graph.iter_nodes().count() {
        assert_eq!(
            view.pos(i as u32).map(|p| (p.x, p.y)),
            graph.layout.pos.get(i).copied().flatten()
        );
        assert_eq!(
            view.pos_attr(i as u32),
            graph.layout.pos_attr.get(i).copied().flatten()
        );
        assert_eq!(
            view.node_geom(i as u32)
                .map(|g| { ((g.bb.x0, g.bb.y0, g.bb.x1, g.bb.y1), g.ht, g.lw, g.rw,) }),
            graph
                .layout
                .node_geom
                .get(i)
                .copied()
                .flatten()
                .map(|g| { ((g.bb.0.0, g.bb.0.1, g.bb.1.0, g.bb.1.1), g.ht, g.lw, g.rw) })
        );
    }
    for i in 0..graph.edges.len() {
        assert_eq!(
            view.spline_has(i as u32),
            graph.layout.splines.get(i).is_some_and(|s| s.is_some())
        );
        let direct = graph.layout.splines.get(i).and_then(|s| s.as_ref());
        let decoded = view.spline(i as u32).map(|s| {
            let mut state = drawing_ir::layout_state::LayoutStateData::default();
            state.splines = vec![Some(s)];
            layout_from_state(&state)
                .expect("decode spline")
                .splines
                .into_iter()
                .next()
                .flatten()
                .expect("spline")
        });
        assert_eq!(decoded, direct.cloned());
    }
    let paths: Vec<Vec<usize>> = (0..view.cluster_paths_len() as u32)
        .map(|row| view.cluster_path(row))
        .collect();
    let direct_paths: Vec<Vec<usize>> = graph.layout.cluster_paths.iter().cloned().collect();
    assert_eq!(paths, direct_paths);
    for i in 0..view.clusters_len() as u32 {
        assert_eq!(
            view.cluster(i)
                .map(|c| (c.bb.x0, c.bb.y0, c.bb.x1, c.bb.y1)),
            graph
                .layout
                .clusters
                .get(i as usize)
                .map(|c| (c.bb.0.0, c.bb.0.1, c.bb.1.0, c.bb.1.1))
        );
        assert_eq!(
            view.cluster_paths_len() > 0,
            !graph.layout.cluster_paths.is_empty()
        );
    }
    let columns = graphviz::layout_storage::LayoutView::from_columns(&graph.layout);
    let chunk_view = graphviz::layout_storage::LayoutView::from_chunk(view);
    assert_eq!(columns.ndim(), chunk_view.ndim());
    assert_eq!(columns.charset(), chunk_view.charset());
    assert_eq!(
        columns.cluster_label_side(),
        chunk_view.cluster_label_side()
    );
    assert_eq!(columns.has_labels(), chunk_view.has_labels());
    assert_eq!(columns.state_gvsplines(), chunk_view.state_gvsplines());
    assert_eq!(columns.has_clust_edge(), chunk_view.has_clust_edge());
    for i in 0..graph.iter_nodes().count() {
        assert_eq!(columns.record_rects(i), chunk_view.record_rects(i));
        assert_eq!(columns.polygon(i), chunk_view.polygon(i));
        assert_eq!(columns.clust_node(i), chunk_view.clust_node(i));
        assert_eq!(columns.clust_compound(i), chunk_view.clust_compound(i));
    }
}
