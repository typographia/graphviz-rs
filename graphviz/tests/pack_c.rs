//! The T7 pack library's rectangle-API unit pins: `put_rects`/`pack_rects`
use graphviz::cgraph::model::Boxf;
use graphviz::layout::support::pack::{
    PK_COL_MAJOR, PK_USER_VALS, PackInfo, PackMode, pack_rects, put_rects,
};
fn bb(llx: f64, lly: f64, urx: f64, ury: f64) -> Boxf {
    ((llx, lly), (urx, ury))
}
#[test]
fn put_rects_mode_dispatch() {
    let rects = [bb(0.0, 0.0, 10.0, 10.0), bb(0.0, 0.0, 10.0, 10.0)];
    assert_eq!(put_rects(&[], &PackInfo::default()), None);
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
    assert_eq!(put_rects(&rects, &PackInfo::default()), None);
    let aspect = PackInfo {
        mode: PackMode::Aspect,
        ..PackInfo::default()
    };
    assert_eq!(put_rects(&rects, &aspect), None);
}
#[test]
fn pack_rects_single_rect_untouched() {
    let mut rects = [bb(3.0, 4.0, 13.0, 14.0)];
    let graph = PackInfo {
        mode: PackMode::Graph,
        ..PackInfo::default()
    };
    assert_eq!(pack_rects(&mut rects, &graph), 0);
    assert_eq!(rects[0], bb(3.0, 4.0, 13.0, 14.0));
    let mut none: [Boxf; 0] = [];
    assert_eq!(pack_rects(&mut none, &graph), 0);
}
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
    let mut moved = rects;
    assert_eq!(pack_rects(&mut moved, &array), 0);
    assert_eq!(moved, [bb(0.0, 0.0, 10.0, 10.0), bb(10.0, 0.0, 20.0, 10.0)]);
}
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
    assert_eq!(
        put_rects(&rects, &array),
        Some(vec![(10.0, 10.0), (0.0, 0.0), (0.0, 10.0)])
    );
}
