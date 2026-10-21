//! Unit pins for [`graphviz::layout::neato::splines`] — the W1 work item 6
//! port of neatosplines.c's drivers + the straight-segment router
//! (routespl.c:975-1048) + the aspect/translate family
//! (neatosplines.c:790-1124).  Expectations hand-traced through the C text;
//! the obstacle path (splines=true) is W5's continuation (module docs).

use graphviz::layout::neato::splines::{
    make_self_arcs, make_straight_edges, neato_set_aspect_factors, scale_edge, translate_e,
    warn_cluster_edge, warn_margin_touch, AspectState, RouteEdge, RouterState,
};

/// makeStraightEdges' single-edge arm (routespl.c:988-992): the spline is
/// the two endpoint pairs, degenerate first/second and third/fourth.
#[test]
fn straight_edge_single() {
    let st = RouterState {
        edges: vec![RouteEdge {
            tail_coord: (10.0, 20.0),
            head_coord: (30.0, 40.0),
            count: 1,
            same_direction: true,
            ..RouteEdge::default()
        }],
        nodesep: 14.0,
        ..RouterState::default()
    };
    let mut clipped: Vec<(usize, [(f64, f64); 4])> = Vec::new();
    make_straight_edges(&st, &[0], None, &mut |e, pts| {
        clipped.push((e, [pts[0], pts[1], pts[2], pts[3]]));
    });
    assert_eq!(clipped.len(), 1);
    assert_eq!(clipped[0].1, [(10.0, 20.0), (10.0, 20.0), (30.0, 40.0), (30.0, 40.0)]);
}

/// The multi-edge fan (routespl.c:1003-1046): the perpendicular offset is
/// nodesep*(cnt-1)/2 at the first edge, stepping back by nodesep each edge;
/// a reversed edge gets the flipped control order.
#[test]
fn straight_edge_fan() {
    let st = RouterState {
        edges: vec![
            RouteEdge { tail_coord: (0.0, 0.0), head_coord: (100.0, 0.0), count: 1, same_direction: true, ..RouteEdge::default() },
            RouteEdge { tail_coord: (0.0, 0.0), head_coord: (100.0, 0.0), count: 1, same_direction: false, ..RouteEdge::default() },
            RouteEdge { tail_coord: (0.0, 0.0), head_coord: (100.0, 0.0), count: 1, same_direction: true, ..RouteEdge::default() },
        ],
        nodesep: 14.0,
        ..RouterState::default()
    };
    let mut clipped: Vec<[(f64, f64); 4]> = Vec::new();
    make_straight_edges(&st, &[0, 1, 2], None, &mut |_e, pts| {
        clipped.push([pts[0], pts[1], pts[2], pts[3]]);
    });
    assert_eq!(clipped.len(), 3);
    // perp = (0-0, 100-0) = (0, 100); l = 100; dx = 14*2/2 = 14 → control
    // points offset +14 in y on the first edge, stepping back by 14
    assert_eq!(clipped[0][1], (0.0, 14.0));
    assert_eq!(clipped[0][2], (100.0, 14.0));
    // the second edge steps BACK by del = (-0, -14): y = 14 - 14 = 0, and it
    // is the REVERSED edge — dumber[3-j] = dumb[j] flips the control order:
    // dumber = [dumb[3], dumb[2], dumb[1], dumb[0]] = [(100,0), (100,0),
    // (0,0), (0,0)]
    assert_eq!(clipped[1][0], (100.0, 0.0));
    assert_eq!(clipped[1][1], (100.0, 0.0));
    assert_eq!(clipped[1][2], (0.0, 0.0));
    assert_eq!(clipped[1][3], (0.0, 0.0));
    // the third edge: y = 0 - 14 = -14
    assert_eq!(clipped[2][1], (0.0, -14.0));
    assert_eq!(clipped[2][2], (100.0, -14.0));
}

/// The degenerate case (routespl.c:995-1002): coincident endpoints keep the
/// flat spine for every edge of the class.
#[test]
fn straight_edge_degenerate() {
    let st = RouterState {
        edges: vec![
            RouteEdge { tail_coord: (5.0, 5.0), head_coord: (5.0, 5.0), count: 1, same_direction: true, ..RouteEdge::default() },
            RouteEdge { tail_coord: (5.0, 5.0), head_coord: (5.0, 5.0), count: 1, same_direction: true, ..RouteEdge::default() },
        ],
        nodesep: 14.0,
        ..RouterState::default()
    };
    let mut clipped: Vec<[(f64, f64); 4]> = Vec::new();
    make_straight_edges(&st, &[0, 1], None, &mut |_e, pts| {
        clipped.push([pts[0], pts[1], pts[2], pts[3]]);
    });
    for pts in &clipped {
        assert_eq!(pts[1], pts[0]);
        assert_eq!(pts[2], pts[3]);
    }
}

/// makeSelfArcs' count-split (neatosplines.c:202-218).
#[test]
fn self_arcs_split() {
    let mut single = 0;
    let mut list = 0;
    make_self_arcs(1, false, &mut || single += 1, &mut |_| list += 1);
    make_self_arcs(3, false, &mut || single += 1, &mut |_| list += 1);
    make_self_arcs(2, true, &mut || single += 1, &mut |_| list += 1);
    assert_eq!((single, list), (2, 1), "cnt==1 or Concentrate → single; cnt>1 → the list");
}

/// The two neato-family router warnings, verbatim (neatosplines.c:625;
/// fdpgen/layout.c:1050).
#[test]
fn router_warnings_are_verbatim() {
    let mut diag = Vec::new();
    warn_margin_touch(&graphviz::layout::neato::adjust::Expand { x: 4.0, y: 2.5, do_add: true }, &mut diag);
    assert_eq!(
        diag[0].1,
        "some nodes with margin (4.00,2.50) touch - falling back to straight line edges\n"
    );
    let mut diag = Vec::new();
    warn_cluster_edge(&mut diag);
    assert_eq!(
        diag[0].1,
        "splines and cluster edges not supported - using line segments\n"
    );
}

/// scaleEdge (neatosplines.c:815-862): interior points scale, the tail
/// control point follows the tail, the head control point follows the head;
/// the ED_label arm scales, the head/tail label arms shift.
#[test]
fn scale_edge_anchors() {
    use graphviz::cgraph::model::Bezier;
    let mut spl = vec![Bezier {
        list: vec![(0.0, 0.0), (10.0, 10.0), (20.0, 20.0), (30.0, 30.0)],
        sflag: 0,
        eflag: 0,
        sp: (0.0, 0.0),
        ep: (30.0, 30.0),
    }];
    let mut label = Some((5.0, 5.0));
    let mut head_label = Some((1.0, 1.0));
    let mut tail_label = Some((1.0, 1.0));
    scale_edge(
        &mut spl,
        2.0,
        3.0,
        (1.0, 1.0),
        (2.0, 2.0),
        label.as_mut(),
        head_label.as_mut(),
        tail_label.as_mut(),
    );
    let l = &spl[0].list;
    // first point: + delt = 72*(1*(2-1)), 72*(1*(3-1))
    assert_eq!(l[0], (72.0, 144.0));
    // interior: *2, *3
    assert_eq!(l[1], (20.0, 30.0));
    assert_eq!(l[2], (40.0, 60.0));
    // last: + delh = 72*(2*1), 72*(2*2)
    assert_eq!(l[3], (30.0 + 144.0, 30.0 + 288.0));
    // the ED_label arm scales; head/tail shift by the endpoint deltas
    assert_eq!(label, Some((10.0, 15.0)));
    assert_eq!(head_label, Some((1.0 + 144.0, 1.0 + 288.0)));
    assert_eq!(tail_label, Some((1.0 + 72.0, 1.0 + 144.0)));
}

/// translateE (neatosplines.c:895-932).
#[test]
fn translate_e_moves_points() {
    use graphviz::cgraph::model::Bezier;
    let mut spl = vec![Bezier {
        list: vec![(10.0, 10.0)],
        sflag: 0,
        eflag: 0,
        sp: (0.0, 0.0),
        ep: (0.0, 0.0),
    }];
    translate_e(&mut spl, (3.0, 4.0));
    assert_eq!(spl[0].list[0], (7.0, 6.0));
}

/// _neato_set_aspect's factor selection (neatosplines.c:1002-1094): the
/// root guard, the translate-FIRST box, the arms, and the post-arm flip
/// swap of the applied factors.
#[test]
fn aspect_factors() {
    // R_VALUE: actual = bb.UR.y / bb.UR.x (from the TRANSLATED box — LL
    // already at the origin here)
    let mut st = AspectState {
        is_root: true,
        ratio_kind: 3,
        ratio: Some(2.0),
        bb: ((0.0, 0.0), (100.0, 50.0)),
        ..AspectState::default()
    };
    let out = neato_set_aspect_factors(&mut st);
    assert!(out.moved);
    // actual = 50/100 = 0.5; desired = 2; yf = 2/0.5 = 4
    assert_eq!(out.factors, Some((1.0, 4.0)));

    // the translate-FIRST rule: a nonzero LL is translated away before the
    // factors divide (R_VALUE divides the TRANSLATED UR)
    let mut st = AspectState {
        is_root: true,
        ratio_kind: 3,
        ratio: Some(2.0),
        bb: ((10.0, 20.0), (110.0, 70.0)),
        ..AspectState::default()
    };
    let out = neato_set_aspect_factors(&mut st);
    assert!(out.moved);
    // translated UR = (100, 50) → the same factors as the origin case
    assert_eq!(out.factors, Some((1.0, 4.0)));
    assert_eq!(st.bb.0, (0.0, 0.0), "neato_translate moved LL to the origin");

    // the flip exchange runs BEFORE the arm (the arm reads the exchanged
    // box: UR (100,50) -> (50,100), actual = 2) and the post-arm SWAP
    // applies the factors swapped: desired 3 → (1.0, 1.5) raw → (1.5, 1.0)
    let mut st = AspectState {
        is_root: true,
        ratio_kind: 3,
        ratio: Some(3.0),
        flip: true,
        bb: ((0.0, 0.0), (100.0, 50.0)),
        ..AspectState::default()
    };
    let out = neato_set_aspect_factors(&mut st);
    assert_eq!(out.factors, Some((1.5, 1.0)));

    // R_EXPAND with both factors > 1 → the min
    let mut st = AspectState {
        is_root: true,
        ratio_kind: 2,
        size: Some((200.0, 300.0)),
        bb: ((0.0, 0.0), (100.0, 100.0)),
        ..AspectState::default()
    };
    let out = neato_set_aspect_factors(&mut st);
    assert_eq!(out.factors, Some((2.0, 2.0)));

    // R_EXPAND with a factor ≤ 1 → no transform (C returns `translated`)
    let mut st = AspectState {
        is_root: true,
        ratio_kind: 2,
        size: Some((50.0, 300.0)),
        bb: ((0.0, 0.0), (100.0, 100.0)),
        ..AspectState::default()
    };
    let out = neato_set_aspect_factors(&mut st);
    assert!(!out.moved && out.factors.is_none());

    // ratio_kind 0 → nothing
    let mut st = AspectState { is_root: true, ..AspectState::default() };
    let out = neato_set_aspect_factors(&mut st);
    assert!(!out.moved);

    // the root guard: a non-root graph never transforms
    let mut st = AspectState { is_root: false, ratio_kind: 3, ratio: Some(2.0), ..AspectState::default() };
    let out = neato_set_aspect_factors(&mut st);
    assert!(!out.moved);
}

/// `splines=curved`'s lone-edge bend (routespl.c:986-991 + bend :933-952):
/// the control points sit at the midpoint pulled AWAY from the centroid by
/// chord/5.  tail (0,0), head (100,0), centroid (50,-50) -> mid (50,0),
/// r = 100/5 = 20, v = (0,-50), |v| = 50 -> a = (50, 0 - (-1)*20) = (50,20).
#[test]
fn curved_edge_bends_away_from_the_centroid() {
    let st = RouterState {
        edges: vec![RouteEdge {
            tail_coord: (0.0, 0.0),
            head_coord: (100.0, 0.0),
            count: 1,
            same_direction: true,
            ..RouteEdge::default()
        }],
        nodesep: 14.0,
        ..RouterState::default()
    };
    let mut clipped: Vec<[(f64, f64); 4]> = Vec::new();
    make_straight_edges(&st, &[0], Some((50.0, -50.0)), &mut |_e, pts| {
        clipped.push([pts[0], pts[1], pts[2], pts[3]]);
    });
    assert_eq!(clipped[0], [(0.0, 0.0), (50.0, 20.0), (50.0, 20.0), (100.0, 0.0)]);
}
