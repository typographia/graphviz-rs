//! Unit pins for [`graphviz::layout::neato::state`] — the W1 work item 3
//! port of neatogen's init half (`neato_init_graph` neatoinit.c:592-602,
//! `user_pos` :76-140, `scan_graph_mode` stuff.c:203-276, `makeGraphData`
//! neatoinit.c:747-887).  Every expectation was traced through the C text
//! before being written down; the nop-path relocation is separately proved
//! byte-identical by the existing suites (nop_c/canon_c/svg_c/plain_c/
//! cross_validate).

use graphviz::cgraph::model::Graph;
use graphviz::common::rng::Lcg48;
use graphviz::layout::neato::state::{
    edge_factor, make_graph_data, neato_init_graph, scan_graph_mode,
    set_edge_type, user_pos, NeatoState, UserPos, EDGETYPE_LINE, EDGETYPE_NONE, EDGETYPE_SPLINE,
    MODEL_SHORTPATH, MODEL_SUBSET, MODE_KK, MODE_MAJOR, MODE_SGD, DFLT_TOLERANCE, P_PIN, P_SET,
};

/// C's nop path: `PSinputscale = POINTS_PER_INCH`, nG = agnnodes, and the
/// UNSEED drand48 state (X = 0).
fn user_pos_nop(g: &Graph, id: usize, ndim: usize) -> UserPos {
    let mut rng = Lcg48::unseeded();
    user_pos(g, id, ndim, 72.0, g.iter_nodes().count(), &mut rng)
}

fn graph(src: &str) -> Graph {
    graphviz::cgraph::parser::parse_dot(src).expect("input should parse")
}

/// `neato_init_graph` (neatoinit.c:592-602): `dim`/`dimen` → `(Ndim, odim)`
/// and `setEdgeType(g, EDGETYPE_LINE)`'s `splines` resolution.
#[test]
fn neato_init_graph_dims_and_edge_type() {
    let g = graph("digraph{}");
    assert_eq!(neato_init_graph(&g), (2, 2, EDGETYPE_LINE));

    let g = graph("digraph{ dim=3 }");
    assert_eq!(neato_init_graph(&g), (3, 2, EDGETYPE_LINE));

    let g = graph("digraph{ dimen=4 dim=3 }");
    // outdim = 4, Ndim = 3, odim = MIN(4, 3) = 3
    assert_eq!(neato_init_graph(&g), (3, 3, EDGETYPE_LINE));

    let g = graph("digraph{ dim=1 }"); // late_int's min clamp is 2
    assert_eq!(neato_init_graph(&g).0, 2);

    let g = graph("digraph{ dim=99 }"); // MIN(…, MAXDIM=10)
    assert_eq!(neato_init_graph(&g).0, 10);
}

/// `edgeType` (utils.c:1372-1418) — the `splines` spellings, digit booleans
/// and the empty-value NONE.  The unknown-spelling warn-and-default
/// fallthrough is pinned in `splines_unknown_warns_and_defaults` (it prints).
#[test]
fn set_edge_type_spellings() {
    let dflt = EDGETYPE_LINE;
    for (src, want) in [
        ("digraph{}", dflt),                        // absent → default
        ("digraph{ splines=\"\" }", EDGETYPE_NONE), // empty → NONE
        ("digraph{ splines=0 }", EDGETYPE_LINE),    // digit false
        ("digraph{ splines=1 }", EDGETYPE_SPLINE),  // digit true
        ("digraph{ splines=9 }", EDGETYPE_SPLINE),
        ("digraph{ splines=line }", EDGETYPE_LINE),
        ("digraph{ splines=LINE }", EDGETYPE_LINE), // case-insensitive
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

/// `user_pos` (neatoinit.c:76-140): the two/three double forms, the `!` pin
/// upgrade (the `%c` capture — the byte RIGHT AFTER the second double), the
/// `pin` attribute, the z harvest and the error shape.
#[test]
fn user_pos_parses_and_pins() {
    let g = graph("digraph{ a[pos=\"1,2\"] b[pos=\"3,4!\"] c[pos=\"5,6,7\"] d[pos=\"junk\"] e[pin=true,pos=\"8,9\"] f }");
    let mut ids: Vec<(String, usize)> = g
        .iter_nodes()
        .map(|(id, n)| (n.name.clone(), id))
        .collect();
    ids.sort_by(|a, b| a.0.cmp(&b.0));
    let id = |name: &str| ids.iter().find(|(n, _)| n == name).expect("node").1;

    let UserPos::Parsed { pos, z, pin } = user_pos_nop(&g, id("a"), 2) else {
        panic!("a: expected Parsed");
    };
    assert_eq!((pos, z, pin), ([1.0, 2.0], 0.0, P_SET));

    // the trailing `!` is P_PIN (neatoinit.c:118-119)
    let UserPos::Parsed { pos, pin, .. } = user_pos_nop(&g, id("b"), 2) else {
        panic!("b: expected Parsed");
    };
    assert_eq!(pos, [3.0, 4.0]);
    assert_eq!(pin, P_PIN);

    // the Ndim >= 3 arm: the third value is the addZ feed
    let UserPos::Parsed { pos, z, pin } = user_pos_nop(&g, id("c"), 3) else {
        panic!("c: expected Parsed");
    };
    // the parsed 3rd double divides by PSinputscale (= 72 on the nop path)
    assert_eq!((pos, z, pin), ([5.0, 6.0], 7.0 / 72.0, P_SET));

    // unparseable: the `expected two doubles` error shape
    let UserPos::Error { name, raw } = user_pos_nop(&g, id("d"), 2) else {
        panic!("d: expected Error");
    };
    assert_eq!((name.as_str(), raw.as_str()), ("d", "junk"));

    // the `pin` attribute upgrade (mapBool, neatoinit.c:119)
    let UserPos::Parsed { pin, .. } = user_pos_nop(&g, id("e"), 2) else {
        panic!("e: expected Parsed");
    };
    assert_eq!(pin, P_PIN);

    // no pos at all: Absent
    assert!(matches!(user_pos_nop(&g, id("f"), 2), UserPos::Absent));
}

/// `scan_graph_mode` (stuff.c:203-276): the per-mode Epsilon defaults, the
/// `epsilon` override and `setEdgeLen`'s per-edge dists with the bad-len
/// warning pair (the no-newline `agwarningf` + the AGPREV continuation).
#[test]
fn scan_graph_mode_epsilon_and_lens() {
    let mut g = graph("digraph{ a -> b [len=3] b -> c [len=-1] }");
    let mut st = NeatoState::default();
    let mut diag = graphviz::layout::Diagnostics::default();

    let (nv, total) = scan_graph_mode(&mut g, &mut st, MODE_MAJOR, &mut diag);
    assert_eq!(nv, 3);
    assert_eq!(st.epsilon, DFLT_TOLERANCE);
    // len=3 parses; len=-1 is bad (err 2) → warning + default 1
    assert_eq!(st.edge_dist, vec![3.0, 1.0]);
    assert_eq!(total, 4.0);
    // Initial_dist = total / max(nE,1) * sqrt(nV) + 1 (stuff.c:263-270)
    let want = 4.0 / 2.0 * (3.0f64).sqrt() + 1.0;
    assert_eq!(st.initial_dist, want);
    // the diagnostic pair forms ONE record: C's `agwarningf("bad edge len
    // \"%s\"", s)` has NO trailing newline and the following
    // `agerr(AGPREV, " in %s - setting to %.02f\n")` continues the line
    // (agnameof of the anonymous graph is the %1 spelling, the A11 class)
    let texts: Vec<String> = diag.iter().map(|d| d.text.clone()).collect();
    assert_eq!(
        texts,
        vec!["bad edge len \"-1\" in %1 - setting to 1.00\n".to_string()]
    );

    // per-mode epsilon + Damping + the attribute override
    let mut g = graph("digraph{}");
    let mut st = NeatoState::default();
    scan_graph_mode(&mut g, &mut st, MODE_KK, &mut diag);
    assert_eq!(st.epsilon, 0.0001 * 0.0); // .0001 * nV (stuff.c:234)
    assert_eq!(st.damping, 0.99); // stuff.c:241
    let mut st = NeatoState::default();
    scan_graph_mode(&mut g, &mut st, MODE_SGD, &mut diag);
    assert_eq!(st.epsilon, 0.01); // stuff.c:248
    let mut g = graph("digraph{ epsilon=0.5 }");
    let mut st = NeatoState::default();
    scan_graph_mode(&mut g, &mut st, MODE_MAJOR, &mut diag);
    assert_eq!(st.epsilon, 0.5);
}

/// `makeGraphData` (neatoinit.c:747-887): self-loops skipped, multiedges
/// collapse (weights ADD, lengths MAX), `edges[0] == i`, and the undirected
/// edge count halves.
#[test]
fn make_graph_data_rows() {
    // a-b (two parallel edges), a self loop on b, and the isolated c
    let mut g =
        graph("digraph{ a -> b [weight=2, len=4] a -> b [weight=3, len=1] b -> b [len=2] c }");
    // ED_dist comes from scan_graph_mode's setEdgeLen pass
    let mut st = NeatoState::default();
    let mut diag = graphviz::layout::Diagnostics::default();
    let (_, _) = scan_graph_mode(&mut g, &mut st, MODE_MAJOR, &mut diag);

    let (rows, ne) = make_graph_data(&g, &st, MODE_MAJOR, MODEL_SHORTPATH);
    assert_eq!(ne, 1, "one undirected a-b edge (loop skipped, pair halved)");
    assert_eq!(rows.len(), 3);
    // row a (id 0): self + b; row b (id 1): self + a; row c: self only
    assert_eq!(rows[0].edges, vec![0, 1]);
    assert_eq!(rows[1].edges, vec![1, 0]);
    assert_eq!(rows[2].edges, vec![2]);
    // with len/weight declared, the multiedge takes the MAX length (4 vs 1)
    // and the weights ADD (2 + 3)
    let mut g2 = graph("digraph{ a -> b [weight=2, len=4] a -> b [weight=3, len=1] }");
    let mut st2 = NeatoState::default();
    scan_graph_mode(&mut g2, &mut st2, MODE_MAJOR, &mut diag);
    let (rows2, _) = make_graph_data(&g2, &st2, MODE_MAJOR, MODEL_SHORTPATH);
    let ewgts = rows2[0].ewgts.as_ref().expect("haveLen");
    assert_eq!(ewgts[0], 0.0, "the self slot is undefined in C (zeroed)");
    assert_eq!(ewgts[1], 4.0, "max(4, 1)");
    let eweights = rows2[0].eweights.as_ref().expect("haveWt");
    assert_eq!(eweights[1], 5.0);

    // MODEL_SUBSET drops both optional rows (neatoinit.c:762-766)
    let (rows3, _) = make_graph_data(&g2, &st2, MODE_MAJOR, MODEL_SUBSET);
    assert!(rows3[0].ewgts.is_none() && rows3[0].eweights.is_none());
}

/// `neato_init_edge`'s `ED_factor` (neatoinit.c:71-74): `late_double(E_weight,
/// 1.0, 1.0)` — the 1.0 floor and the declared-only read.
#[test]
fn edge_factor_reads_weight_with_the_one_floor() {
    let g = graph("digraph{ a -> b [weight=0.5] a -> c [weight=7] a -> d }");
    assert_eq!(edge_factor(&g, 0), 1.0, "the min clamp");
    assert_eq!(edge_factor(&g, 1), 7.0);
    assert_eq!(edge_factor(&g, 2), 1.0, "undeclared/absent value → default");
}
