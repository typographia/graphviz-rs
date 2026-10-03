//! Unit pins for [`graphviz::layout::neato::postproc`] — the W1 work item 4
//! neato-family flavor of `lib/common/postproc.c` over [`PostState`].  The
//! shared arithmetic ([`graphviz::common::postproc`]) is dot-proven
//! byte-identical by the M0/M1 suites (dot's flavor consumes the same
//! copy); these pins cover the neato flavor's own pass mechanics — the
//! per-rankdir rotation table, the root-label pad, the cluster-label
//! placement and the translate — against hand-traced C values
//! (postproc.c:599-694).

use graphviz::cgraph::model::Bezier;
use graphviz::layout::neato::postproc::{
    dotneato_postprocess, gv_postprocess, place_graph_label, EdgePost, GraphPost, LabelPost,
    NodePost, PostState,
};
use graphviz::layout::DiagLevel;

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

/// The rankdir rotation table (postproc.c:657-672 + map_point :90-96): the
/// drawing's lower-left lands at the origin under every rankdir.
#[test]
fn translate_moves_ll_to_origin_per_rankdir() {
    // a drawing with LL = (4, 6), UR = (10, 26), one node at (5, 8); the
    // expectations are hand-traced through ccwrotatepf (90 -> (-y, x)) and
    // the per-rankdir Offset table (postproc.c:657-672); the LR/BT arm of
    // translate_bb swaps the mapped corners (postproc.c:133-138)
    for (rankdir, want_ur, want_node) in [
        (0u8, (6.0, 20.0), (1.0, 2.0)),   // TB: translate only
        (1, (20.0, 6.0), (18.0, 1.0)),    // LR
        (2, (6.0, 20.0), (1.0, 18.0)),    // BT
        (3, (20.0, 6.0), (2.0, 1.0)),     // RL
    ] {
        let mut st = root(((4.0, 6.0), (10.0, 26.0)));
        st.rankdir = rankdir;
        st.nodes.push(NodePost { coord: (5.0, 8.0), ..NodePost::default() });
        let mut diag = Vec::new();
        gv_postprocess(&mut diag, &mut st, true);
        assert_eq!(st.graphs[0].bb.0, (0.0, 0.0), "rankdir {rankdir}");
        assert_eq!(st.graphs[0].bb.1, want_ur, "rankdir {rankdir}");
        assert_eq!(st.nodes[0].coord, want_node, "rankdir {rankdir} node");
        assert!(diag.is_empty());
    }
}

/// `allowTranslation = 0` (the nop path's `gv_postprocess(g, 0)`,
/// neatoinit.c:1360) skips the translate AND keeps the un-translated bb.
#[test]
fn no_translation_leaves_the_drawing_alone() {
    let mut st = root(((4.0, 6.0), (10.0, 26.0)));
    st.nodes.push(NodePost { coord: (5.0, 8.0), ..NodePost::default() });
    let mut diag = Vec::new();
    gv_postprocess(&mut diag, &mut st, false);
    assert_eq!(st.graphs[0].bb.0, (4.0, 6.0));
    assert_eq!(st.nodes[0].coord, (5.0, 8.0));
}

/// The root-label bb growth (postproc.c:619-656): PAD(dimen) = (+4GAP,
/// +2GAP) wide/high, the TB placement grows the TOP edge, and the label is
/// then placed inside the grown box (place_root_label, postproc.c:180-200).
#[test]
fn root_label_grows_bb_and_places() {
    let mut st = root(((0.0, 0.0), (100.0, 40.0)));
    // the label is 30x10 unset
    st.graphs[0].label = Some(LabelPost { text: String::new(), pos: (0.0, 0.0), dimen: (30.0, 10.0), set: false });
    let mut diag = Vec::new();
    dotneato_postprocess(&mut diag, &mut st);
    // PAD: dimen = (30 + 4*4, 10 + 2*4) = (46, 18); label_pos &1 == 0 (bottom
    // default), rankdir TB → bb grows DOWN by dimen.1 (postproc.c:642-646);
    // then the translate moves the GROWN LL to the origin (postproc.c:673)
    assert_eq!(st.graphs[0].bb.0, (0.0, 0.0));
    assert_eq!(st.graphs[0].bb.1, (100.0, 40.0 + 18.0));
    // place_root_label runs AFTER the translate (postproc.c:675-676): x is
    // the final box's center, y = LL.y + d.y/2
    let label = st.graphs[0].label.as_ref().expect("set");
    assert!(label.set);
    assert_eq!(label.pos, (50.0, 18.0 / 2.0));
    assert!(diag.is_empty());
}

/// A wide label widens the box symmetrically (postproc.c:648-653).
#[test]
fn root_label_widens_narrow_graph() {
    let mut st = root(((0.0, 0.0), (20.0, 40.0)));
    st.graphs[0].label = Some(LabelPost { text: String::new(), pos: (0.0, 0.0), dimen: (60.0, 2.0), set: false });
    let mut diag = Vec::new();
    gv_postprocess(&mut diag, &mut st, false); // no translate: isolate the growth
    // dimen = (60 + 16, 2 + 8) = (76, 10); 76 > 20 → the width diff splits
    // (postproc.c:648-653)
    let diff = (76.0 - 20.0) / 2.0;
    assert_eq!(st.graphs[0].bb.0, (0.0 - diff, -10.0));
    assert_eq!(st.graphs[0].bb.1, (20.0 + diff, 40.0));
    let _ = diag;
}

/// `place_graph_label` (postproc.c:734-757) over the cluster tree: an unset
/// cluster label is positioned from the TOP border allowance by default and
/// from the left/right per `label_pos`.
#[test]
fn cluster_label_placement() {
    let mut st = root(((0.0, 0.0), (40.0, 30.0)));
    st.graphs[0].children = vec![1];
    st.graphs.push(GraphPost {
        children: vec![],
        bb: ((0.0, 0.0), (40.0, 30.0)),
        label: Some(LabelPost { text: String::new(), pos: (0.0, 0.0), dimen: (10.0, 6.0), set: false }),
        label_pos: 0,
        border: [(2.0, 4.0), (0.0, 0.0), (6.0, 0.0), (0.0, 0.0)], // BOTTOM 4 tall, TOP 6 tall
    });
    place_graph_label(&mut st, 0);
    // default (label_pos & 1 == 0) reads the BOTTOM allowance (index 0,
    // (2, 4)): y = bb.LL.y + 4/2, x = the box center (postproc.c:744-754)
    let label = st.graphs[1].label.as_ref().expect("set");
    assert_eq!(label.pos, (20.0, 2.0));
}

/// B2 regression: `translate_drawing` maps each edge EXACTLY ONCE — on its
/// tail's turn (postproc.c:168 agfstout per node).  map_point is not
/// idempotent (rotation + offset), so mapping per NODE-in-the-edge-list
/// transforms a 2-node graph's edge twice.  This pin FAILS on the pre-fix
/// code (the edge was mapped n_nodes times).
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
            NodePost { coord: (5.0, 6.0), width_in: 1.0, height_in: 0.5, xlabel: None },
            NodePost { coord: (25.0, 36.0), width_in: 1.0, height_in: 0.5, xlabel: None },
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
        rankdir: 1, // LR: ccwrotatepf 90 + offset
        state_gvsplines: true,
        concentrate: false,
        ..Default::default()
    };
    let mut diag = Vec::new();
    gv_postprocess(&mut diag, &mut st, true);
    // LR: offset = (-UR.y, LL.x) = (-40, 0); ccwrotatepf 90 = (-y, x).
    // mapped once: (5,6) -> (-6,5) -> (34,5); (25,36) -> (-36,25) -> (4,25)
    let pts = &st.edges[0].spl.as_ref().expect("spl")[0].list;
    assert_eq!(pts[0], (34.0, 5.0), "tail mapped ONCE");
    assert_eq!(pts[3], (4.0, 25.0), "head mapped ONCE");
}

/// `translate_drawing`'s edge walk (postproc.c:167-169) runs only under
/// `State == GVSPLINES`, maps the Bézier points and the arrow tips, and the
/// missing-spline diagnostic is the `lost %s %s edge` CONTINUE record.
#[test]
fn translate_edges_and_lost_edge_diagnostic() {
    let mut st = root(((2.0, 0.0), (10.0, 10.0))); // LL.x != 0 → a real shift
    st.state_gvsplines = true;
    // C's edge walk rides the per-NODE loop (postproc.c:161-170), so the
    // graph carries one node
    st.nodes.push(NodePost { coord: (3.0, 5.0), ..NodePost::default() });
    st.edges.push(graphviz::layout::neato::postproc::EdgePost {
        spl: Some(vec![Bezier {
            list: vec![(1.0, 1.0), (2.0, 2.0), (3.0, 3.0), (4.0, 4.0)],
            sflag: 1,
            eflag: 1,
            sp: (1.0, 1.0),
            ep: (4.0, 4.0),
        }]),
        label: Some(LabelPost { text: String::new(), pos: (2.0, 2.0), dimen: (1.0, 1.0), set: true }),
        ..graphviz::layout::neato::postproc::EdgePost::default()
    });
    // a second edge without a spline and not IGNORED: the diagnostic fires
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
    // the splined edge's points moved by the LL offset (2, 0)
    assert_eq!(st.edges[0].spl.as_ref().expect("spl")[0].list[0], (-1.0, 1.0));
    assert_eq!(st.edges[0].label.as_ref().expect("label").pos, (0.0, 2.0));
}
