//! The T7 pack library's rectangle-API unit pins: `put_rects`/`pack_rects`
//! (pack.h's `PACK_API` surface) against hand-run readings of pack.c's
//! algorithms.  These need no oracle — the rectangle half of pack.c is pure
//! geometry over `boxf` arrays — but every expectation below was traced
//! through the C text (pack.c:604-970), grid step and ring walks included,
//! so a transcription drift fails here.  The graph half (`poly_graphs`/
//! `pack_graph` …) is unwired at T7 and reaches its oracle through doDot's
//! pack branch when that lands.

use graphviz::cgraph::model::Boxf;
use graphviz::layout::support::pack::{
    pack_rects, put_rects, PackInfo, PackMode, PK_COL_MAJOR, PK_USER_VALS,
};

fn bb(llx: f64, lly: f64, urx: f64, ury: f64) -> Boxf {
    ((llx, lly), (urx, ury))
}

/// `putRects` pack.c:930-940 — the mode dispatch's refusals.
#[test]
fn put_rects_mode_dispatch() {
    let rects = [bb(0.0, 0.0, 10.0, 10.0), bb(0.0, 0.0, 10.0, 10.0)];
    // ng == 0 → NULL (pack.c:931-932)
    assert_eq!(put_rects(&[], &PackInfo::default()), None);
    // l_node/l_clust → NULL (pack.c:933-934): the polyomino needs graph
    // records, not bare rectangles
    let node = PackInfo {
        mode: PackMode::Node,
        ..PackInfo::default()
    };
    assert_eq!(put_rects(&rects, &node), None);
    let clust = PackInfo {
        mode: PackMode::Clust,
        ..PackInfo::default()
    };
    assert_eq!(put_rects(&rects, &clust), None);
    // l_undef/l_aspect fall through to NULL (pack.c:939) — l_aspect has no
    // pack.c implementation
    assert_eq!(put_rects(&rects, &PackInfo::default()), None);
    let aspect = PackInfo {
        mode: PackMode::Aspect,
        ..PackInfo::default()
    };
    assert_eq!(put_rects(&rects, &aspect), None);
}

/// `packRects` pack.c:951-970 — a single rectangle is left alone (pack.c:
/// 954-955 `if (ng <= 1) return 0`).
#[test]
fn pack_rects_single_rect_untouched() {
    let mut rects = [bb(3.0, 4.0, 13.0, 14.0)];
    let graph = PackInfo {
        mode: PackMode::Graph,
        ..PackInfo::default()
    };
    assert_eq!(pack_rects(&mut rects, &graph), 0);
    assert_eq!(rects[0], bb(3.0, 4.0, 13.0, 14.0));
    // zero rects also return 0 with nothing to do
    let mut none: [Boxf; 0] = [];
    assert_eq!(pack_rects(&mut none, &graph), 0);
}

/// `arrayRects` (pack.c:604-714) for two 10x10 boxes, row-major, margin 0:
/// nc = ceil(sqrt(2)) = 2, nr = 1; equal widths sort stably (acmpf ties),
/// the centered x/y placements are exactly 0 and 10 — hand-run through
/// pack.c:614-707.
#[test]
fn array_rects_row_major_two_squares() {
    let rects = [bb(0.0, 0.0, 10.0, 10.0), bb(0.0, 0.0, 10.0, 10.0)];
    let array = PackInfo {
        mode: PackMode::Array,
        ..PackInfo::default()
    };
    assert_eq!(
        put_rects(&rects, &array),
        Some(vec![(0.0, 0.0), (10.0, 0.0)])
    );
    // packRects translates the boxes by the same points (pack.c:961-967)
    let mut moved = rects;
    assert_eq!(pack_rects(&mut moved, &array), 0);
    assert_eq!(moved, [bb(0.0, 0.0, 10.0, 10.0), bb(10.0, 0.0, 20.0, 10.0)]);
}

/// The column-major variant (`PK_COL_MAJOR`, pack.c:616-624) of three
/// 10x10 boxes: nr = ceil(sqrt(3)) = 2, nc = 2; the stable acmpf tie keeps
/// creation order, so the walk fills (0,0), (0,1), (1,0) and the
/// placements come out column-major — hand-run through pack.c:661-707.
#[test]
fn array_rects_col_major_three_squares() {
    let rects = [
        bb(0.0, 0.0, 10.0, 10.0),
        bb(0.0, 0.0, 10.0, 10.0),
        bb(0.0, 0.0, 10.0, 10.0),
    ];
    let array = PackInfo {
        mode: PackMode::Array,
        flags: PK_COL_MAJOR,
        ..PackInfo::default()
    };
    assert_eq!(
        put_rects(&rects, &array),
        Some(vec![(0.0, 10.0), (0.0, 0.0), (10.0, 10.0)])
    );
}

/// `ucmpf` (pack.c:554-566): with PK_USER_VALS-style `vals`, the array
/// order is by user value ascending, and each box is placed at its own
/// sorted slot — vals [2, 0, 1] reorder [0, 1, 2] → [1, 2, 0].
#[test]
fn array_rects_user_vals_order() {
    let rects = [
        bb(0.0, 0.0, 10.0, 10.0),
        bb(0.0, 0.0, 10.0, 10.0),
        bb(0.0, 0.0, 10.0, 10.0),
    ];
    let array = PackInfo {
        mode: PackMode::Array,
        vals: Some(vec![2, 0, 1]),
        ..PackInfo::default()
    };
    assert_eq!(
        put_rects(&rects, &array),
        Some(vec![(0.0, 0.0), (0.0, 10.0), (10.0, 10.0)])
    );
}

/// `polyRects` (pack.c:716-759) for two 10x10 boxes, margin 0: computeStep
/// gives 1 (a = 199, b = −40, c = −200, d = 160800, root = ⌊1.108…⌋); each
/// polyomino is the 11×11 cell square (perim 20); graph 0 centers at
/// fits(−5, −5), graph 1's ring walk first escapes the occupied 11×11
/// block at bnd = 6, candidate (6, −6) — hand-run through pack.c:481-539.
#[test]
fn poly_rects_two_squares_grid_step_one() {
    let rects = [bb(0.0, 0.0, 10.0, 10.0), bb(0.0, 0.0, 10.0, 10.0)];
    let graph = PackInfo {
        mode: PackMode::Graph,
        ..PackInfo::default()
    };
    assert_eq!(
        put_rects(&rects, &graph),
        Some(vec![(-5.0, -5.0), (6.0, -6.0)])
    );
}

/// `PK_USER_VALS` round-trip through `putGraphs`' contract: the flag makes
/// `arrayRects` sort by vals even when the field arrived from the caller
/// (pack.c:655-656 sorts by vals whenever the pointer is non-NULL).
#[test]
fn array_rects_vals_flag_bit() {
    let rects = [
        bb(0.0, 0.0, 10.0, 10.0),
        bb(0.0, 0.0, 10.0, 10.0),
        bb(0.0, 0.0, 10.0, 10.0),
    ];
    let array = PackInfo {
        mode: PackMode::Array,
        flags: PK_USER_VALS,
        vals: Some(vec![1, 1, 0]),
        ..PackInfo::default()
    };
    // stable ucmpf ties keep [0, 1] in creation order after index 2 — the
    // walk fills (0,0), (1,0), (0,1) with boxes 2, 0, 1 respectively
    assert_eq!(
        put_rects(&rects, &array),
        Some(vec![(10.0, 10.0), (0.0, 0.0), (0.0, 10.0)])
    );
}
