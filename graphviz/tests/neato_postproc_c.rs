//! Unit pins for [`graphviz::layout::neato::postproc`] — the W1 work item 4
use graphviz::cgraph::model::Bezier;
use graphviz::layout::DiagLevel;
use graphviz::layout::neato::postproc::{
    EdgePost, GraphPost, LabelPost, NodePost, PostState, dotneato_postprocess, gv_postprocess,
    place_graph_label,
};
fn root(bb: ((f64, f64), (f64, f64))) -> PostState {
    PostState {
        graphs: vec![GraphPost {
            children: vec![],
            bb,
            label: None,
            label_pos: 0,
            border: [(0.0, 0.0); 4],
        }],
        nodes: vec![],
        edges: vec![],
        rankdir: 0,
        state_gvsplines: false,
        concentrate: false,
        ..Default::default()
    }
}
#[test]
fn translate_moves_ll_to_origin_per_rankdir() {
    for (rankdir, want_ur, want_node) in [
        (0u8, (6.0, 20.0), (1.0, 2.0)),
        (1, (20.0, 6.0), (18.0, 1.0)),
        (2, (6.0, 20.0), (1.0, 18.0)),
        (3, (20.0, 6.0), (2.0, 1.0)),
    ] {
        let mut st = root(((4.0, 6.0), (10.0, 26.0)));
        st.rankdir = rankdir;
        st.nodes.push(NodePost {
            coord: (5.0, 8.0),
            ..NodePost::default()
        });
        let mut diag = Vec::new();
        gv_postprocess(&mut diag, &mut st, true);
        assert_eq!(st.graphs[0].bb.0, (0.0, 0.0), "rankdir {rankdir}");
        assert_eq!(st.graphs[0].bb.1, want_ur, "rankdir {rankdir}");
        assert_eq!(st.nodes[0].coord, want_node, "rankdir {rankdir} node");
        assert!(diag.is_empty());
    }
}
#[test]
fn no_translation_leaves_the_drawing_alone() {
    let mut st = root(((4.0, 6.0), (10.0, 26.0)));
    st.nodes.push(NodePost {
        coord: (5.0, 8.0),
        ..NodePost::default()
    });
    let mut diag = Vec::new();
    gv_postprocess(&mut diag, &mut st, false);
    assert_eq!(st.graphs[0].bb.0, (4.0, 6.0));
    assert_eq!(st.nodes[0].coord, (5.0, 8.0));
}
#[test]
fn root_label_grows_bb_and_places() {
    let mut st = root(((0.0, 0.0), (100.0, 40.0)));
    st.graphs[0].label = Some(LabelPost {
        text: String::new(),
        pos: (0.0, 0.0),
        dimen: (30.0, 10.0),
        set: false,
    });
    let mut diag = Vec::new();
    dotneato_postprocess(&mut diag, &mut st);
    assert_eq!(st.graphs[0].bb.0, (0.0, 0.0));
    assert_eq!(st.graphs[0].bb.1, (100.0, 40.0 + 18.0));
    let label = st.graphs[0].label.as_ref().expect("set");
    assert!(label.set);
    assert_eq!(label.pos, (50.0, 18.0 / 2.0));
    assert!(diag.is_empty());
}
#[test]
fn root_label_widens_narrow_graph() {
    let mut st = root(((0.0, 0.0), (20.0, 40.0)));
    st.graphs[0].label = Some(LabelPost {
        text: String::new(),
        pos: (0.0, 0.0),
        dimen: (60.0, 2.0),
        set: false,
    });
    let mut diag = Vec::new();
    gv_postprocess(&mut diag, &mut st, false);
    let diff = (76.0 - 20.0) / 2.0;
    assert_eq!(st.graphs[0].bb.0, (0.0 - diff, -10.0));
    assert_eq!(st.graphs[0].bb.1, (20.0 + diff, 40.0));
    let _ = diag;
}
#[test]
fn cluster_label_placement() {
    let mut st = root(((0.0, 0.0), (40.0, 30.0)));
    st.graphs[0].children = vec![1];
    st.graphs.push(GraphPost {
        children: vec![],
        bb: ((0.0, 0.0), (40.0, 30.0)),
        label: Some(LabelPost {
            text: String::new(),
            pos: (0.0, 0.0),
            dimen: (10.0, 6.0),
            set: false,
        }),
        label_pos: 0,
        border: [(2.0, 4.0), (0.0, 0.0), (6.0, 0.0), (0.0, 0.0)],
    });
    place_graph_label(&mut st, 0);
    let label = st.graphs[1].label.as_ref().expect("set");
    assert_eq!(label.pos, (20.0, 2.0));
}
#[test]
fn b2_translate_maps_each_edge_once_per_tail() {
    let mut st = PostState {
        graphs: vec![GraphPost {
            children: vec![],
            bb: ((0.0, 0.0), (30.0, 40.0)),
            label: None,
            label_pos: 0,
            border: [(0.0, 0.0); 4],
        }],
        nodes: vec![
            NodePost {
                coord: (5.0, 6.0),
                width_in: 1.0,
                height_in: 0.5,
                xlabel: None,
                lw: 36.0,
                rw: 36.0,
                ht: 36.0,
            },
            NodePost {
                coord: (25.0, 36.0),
                width_in: 1.0,
                height_in: 0.5,
                xlabel: None,
                lw: 36.0,
                rw: 36.0,
                ht: 36.0,
            },
        ],
        edges: vec![EdgePost {
            spl: Some(vec![Bezier {
                list: vec![(5.0, 6.0), (11.0, 16.0), (19.0, 26.0), (25.0, 36.0)],
                sflag: 0,
                eflag: 0,
                sp: (5.0, 6.0),
                ep: (25.0, 36.0),
            }]),
            tail_name: "a".to_string(),
            head_name: "b".to_string(),
            tail_node: 0,
            head_node: 1,
            ..EdgePost::default()
        }],
        rankdir: 1,
        state_gvsplines: true,
        concentrate: false,
        ..Default::default()
    };
    let mut diag = Vec::new();
    gv_postprocess(&mut diag, &mut st, true);
    let pts = &st.edges[0].spl.as_ref().expect("spl")[0].list;
    assert_eq!(pts[0], (34.0, 5.0), "tail mapped ONCE");
    assert_eq!(pts[3], (4.0, 25.0), "head mapped ONCE");
}
#[test]
fn translate_edges_and_lost_edge_diagnostic() {
    let mut st = root(((2.0, 0.0), (10.0, 10.0)));
    st.state_gvsplines = true;
    st.nodes.push(NodePost {
        coord: (3.0, 5.0),
        ..NodePost::default()
    });
    st.edges.push(graphviz::layout::neato::postproc::EdgePost {
        spl: Some(vec![Bezier {
            list: vec![(1.0, 1.0), (2.0, 2.0), (3.0, 3.0), (4.0, 4.0)],
            sflag: 1,
            eflag: 1,
            sp: (1.0, 1.0),
            ep: (4.0, 4.0),
        }]),
        label: Some(LabelPost {
            text: String::new(),
            pos: (2.0, 2.0),
            dimen: (1.0, 1.0),
            set: true,
        }),
        ..graphviz::layout::neato::postproc::EdgePost::default()
    });
    st.edges.push(graphviz::layout::neato::postproc::EdgePost {
        spl: None,
        tail_name: "a".to_string(),
        head_name: "b".to_string(),
        ignored: false,
        ..graphviz::layout::neato::postproc::EdgePost::default()
    });
    let mut diag = Vec::new();
    gv_postprocess(&mut diag, &mut st, true);
    assert_eq!(
        diag,
        vec![(DiagLevel::Err, "lost a b edge\n".to_string())],
        "postproc.c:101-105, the CONTINUE record"
    );
    assert_eq!(
        st.edges[0].spl.as_ref().expect("spl")[0].list[0],
        (-1.0, 1.0)
    );
    assert_eq!(st.edges[0].label.as_ref().expect("label").pos, (0.0, 2.0));
}
