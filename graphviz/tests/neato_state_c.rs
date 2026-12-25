//! Unit pins for [`graphviz::layout::neato::state`] — the W1 work item 3
use graphviz::cgraph::model::Graph;
use graphviz::common::rng::Lcg48;
use graphviz::layout::neato::state::{
    DFLT_TOLERANCE, EDGETYPE_LINE, EDGETYPE_NONE, EDGETYPE_SPLINE, MODE_KK, MODE_MAJOR, MODE_SGD,
    MODEL_SHORTPATH, MODEL_SUBSET, NeatoState, P_PIN, P_SET, UserPos, edge_factor, make_graph_data,
    neato_init_graph, scan_graph_mode, set_edge_type, user_pos,
};
fn user_pos_nop(g: &Graph, id: usize, ndim: usize) -> UserPos {
    let mut rng = Lcg48::unseeded();
    user_pos(g, id, ndim, 72.0, g.iter_nodes().count(), &mut rng)
}
fn graph(src: &str) -> Graph {
    graphviz::cgraph::parser::parse_dot(src).expect("input should parse")
}
#[test]
fn neato_init_graph_dims_and_edge_type() {
    let g = graph("digraph{}");
    assert_eq!(neato_init_graph(&g), (2, 2, EDGETYPE_LINE));
    let g = graph("digraph{ dim=3 }");
    assert_eq!(neato_init_graph(&g), (3, 2, EDGETYPE_LINE));
    let g = graph("digraph{ dimen=4 dim=3 }");
    assert_eq!(neato_init_graph(&g), (3, 3, EDGETYPE_LINE));
    let g = graph("digraph{ dim=1 }");
    assert_eq!(neato_init_graph(&g).0, 2);
    let g = graph("digraph{ dim=99 }");
    assert_eq!(neato_init_graph(&g).0, 10);
}
#[test]
fn set_edge_type_spellings() {
    let dflt = EDGETYPE_LINE;
    for (src, want) in [
        ("digraph{}", dflt),
        ("digraph{ splines=\"\" }", EDGETYPE_NONE),
        ("digraph{ splines=0 }", EDGETYPE_LINE),
        ("digraph{ splines=1 }", EDGETYPE_SPLINE),
        ("digraph{ splines=9 }", EDGETYPE_SPLINE),
        ("digraph{ splines=line }", EDGETYPE_LINE),
        ("digraph{ splines=LINE }", EDGETYPE_LINE),
        ("digraph{ splines=true }", EDGETYPE_SPLINE),
        ("digraph{ splines=polyline }", 3 << 1),
        ("digraph{ splines=ortho }", 4 << 1),
        ("digraph{ splines=curved }", 2 << 1),
        ("digraph{ splines=compound }", 6 << 1),
    ] {
        let g = graph(src);
        assert_eq!(set_edge_type(&g, dflt), want, "{src}");
    }
}
#[test]
fn user_pos_parses_and_pins() {
    let g = graph(
        "digraph{ a[pos=\"1,2\"] b[pos=\"3,4!\"] c[pos=\"5,6,7\"] d[pos=\"junk\"] e[pin=true,pos=\"8,9\"] f }",
    );
    let mut ids: Vec<(String, usize)> = g
        .iter_nodes()
        .map(|(id, _)| (g.node_name(id).to_string(), id))
        .collect();
    ids.sort_by(|a, b| a.0.cmp(&b.0));
    let id = |name: &str| ids.iter().find(|(n, _)| n == name).expect("node").1;
    let UserPos::Parsed { pos, z, pin } = user_pos_nop(&g, id("a"), 2) else {
        panic!("a: expected Parsed");
    };
    assert_eq!((pos, z, pin), ([1.0, 2.0], 0.0, P_SET));
    let UserPos::Parsed { pos, pin, .. } = user_pos_nop(&g, id("b"), 2) else {
        panic!("b: expected Parsed");
    };
    assert_eq!(pos, [3.0, 4.0]);
    assert_eq!(pin, P_PIN);
    let UserPos::Parsed { pos, z, pin } = user_pos_nop(&g, id("c"), 3) else {
        panic!("c: expected Parsed");
    };
    assert_eq!((pos, z, pin), ([5.0, 6.0], 7.0 / 72.0, P_SET));
    let UserPos::Error { name, raw } = user_pos_nop(&g, id("d"), 2) else {
        panic!("d: expected Error");
    };
    assert_eq!((name.as_str(), raw.as_str()), ("d", "junk"));
    let UserPos::Parsed { pin, .. } = user_pos_nop(&g, id("e"), 2) else {
        panic!("e: expected Parsed");
    };
    assert_eq!(pin, P_PIN);
    assert!(matches!(user_pos_nop(&g, id("f"), 2), UserPos::Absent));
}
#[test]
fn scan_graph_mode_epsilon_and_lens() {
    let mut g = graph("digraph{ a -> b [len=3] b -> c [len=-1] }");
    let mut st = NeatoState::default();
    let mut diag = graphviz::layout::Diagnostics::default();
    let (nv, total) = scan_graph_mode(&mut g, &mut st, MODE_MAJOR, &mut diag);
    assert_eq!(nv, 3);
    assert_eq!(st.epsilon, DFLT_TOLERANCE);
    assert_eq!(st.edge_dist, vec![3.0, 1.0]);
    assert_eq!(total, 4.0);
    let want = 4.0 / 2.0 * (3.0f64).sqrt() + 1.0;
    assert_eq!(st.initial_dist, want);
    let texts: Vec<String> = diag.iter().map(|d| d.text.clone()).collect();
    assert_eq!(
        texts,
        vec!["bad edge len \"-1\" in %1 - setting to 1.00\n".to_string()]
    );
    let mut g = graph("digraph{}");
    let mut st = NeatoState::default();
    scan_graph_mode(&mut g, &mut st, MODE_KK, &mut diag);
    assert_eq!(st.epsilon, 0.0001 * 0.0);
    assert_eq!(st.damping, 0.99);
    let mut st = NeatoState::default();
    scan_graph_mode(&mut g, &mut st, MODE_SGD, &mut diag);
    assert_eq!(st.epsilon, 0.01);
    let mut g = graph("digraph{ epsilon=0.5 }");
    let mut st = NeatoState::default();
    scan_graph_mode(&mut g, &mut st, MODE_MAJOR, &mut diag);
    assert_eq!(st.epsilon, 0.5);
}
#[test]
fn make_graph_data_rows() {
    let mut g =
        graph("digraph{ a -> b [weight=2, len=4] a -> b [weight=3, len=1] b -> b [len=2] c }");
    let mut st = NeatoState::default();
    let mut diag = graphviz::layout::Diagnostics::default();
    let (_, _) = scan_graph_mode(&mut g, &mut st, MODE_MAJOR, &mut diag);
    let (rows, ne) = make_graph_data(&g, &st, MODE_MAJOR, MODEL_SHORTPATH);
    assert_eq!(ne, 1, "one undirected a-b edge (loop skipped, pair halved)");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].edges, vec![0, 1]);
    assert_eq!(rows[1].edges, vec![1, 0]);
    assert_eq!(rows[2].edges, vec![2]);
    let mut g2 = graph("digraph{ a -> b [weight=2, len=4] a -> b [weight=3, len=1] }");
    let mut st2 = NeatoState::default();
    scan_graph_mode(&mut g2, &mut st2, MODE_MAJOR, &mut diag);
    let (rows2, _) = make_graph_data(&g2, &st2, MODE_MAJOR, MODEL_SHORTPATH);
    let ewgts = rows2[0].ewgts.as_ref().expect("haveLen");
    assert_eq!(ewgts[0], 0.0, "the self slot is undefined in C (zeroed)");
    assert_eq!(ewgts[1], 4.0, "max(4, 1)");
    let eweights = rows2[0].eweights.as_ref().expect("haveWt");
    assert_eq!(eweights[1], 5.0);
    let (rows3, _) = make_graph_data(&g2, &st2, MODE_MAJOR, MODEL_SUBSET);
    assert!(rows3[0].ewgts.is_none() && rows3[0].eweights.is_none());
}
#[test]
fn edge_factor_reads_weight_with_the_one_floor() {
    let g = graph("digraph{ a -> b [weight=0.5] a -> c [weight=7] a -> d }");
    assert_eq!(edge_factor(&g, 0), 1.0, "the min clamp");
    assert_eq!(edge_factor(&g, 1), 7.0);
    assert_eq!(edge_factor(&g, 2), 1.0, "undeclared/absent value → default");
}
