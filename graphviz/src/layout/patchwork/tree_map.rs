//! `lib/patchwork/tree_map.c` (116 lines) — the squarified treemap of one
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rectangle {
    pub x: [f64; 2],
    pub size: [f64; 2],
}
fn squarify(
    n: usize,
    area: &[f64],
    recs: &mut [Rectangle],
    mut nadded: usize,
    mut maxarea: f64,
    mut minarea: f64,
    mut totalarea: f64,
    mut asp: f64,
    mut fillrec: Rectangle,
) {
    let w = fillrec.size[0].min(fillrec.size[1]);
    if n == 0 {
        return;
    }
    if nadded == 0 {
        nadded = 1;
        maxarea = area[0];
        minarea = area[0];
        asp = f64::max(area[0] / (w * w), w * w / area[0]);
        totalarea = area[0];
        squarify(
            n, area, recs, nadded, maxarea, minarea, totalarea, asp, fillrec,
        );
    } else {
        let mut newmaxarea = 0.0f64;
        let mut newminarea = 0.0f64;
        let mut s = 0.0f64;
        let mut newasp = 0.0f64;
        let h;
        let maxw;
        let minw;
        if nadded < n {
            newmaxarea = f64::max(maxarea, area[nadded]);
            newminarea = f64::min(minarea, area[nadded]);
            s = totalarea + area[nadded];
            h = s / w;
            maxw = newmaxarea / h;
            minw = newminarea / h;
            newasp = f64::max(h / minw, maxw / h);
        } else {
            h = 0.0;
            maxw = 0.0;
            minw = 0.0;
        }
        let _ = (h, maxw, minw);
        if nadded < n && newasp <= asp {
            squarify(
                n,
                area,
                recs,
                nadded + 1,
                newmaxarea,
                newminarea,
                s,
                newasp,
                fillrec,
            );
        } else {
            if fillrec.size[0] <= fillrec.size[1] {
                let hh = totalarea / w;
                let mut xx = fillrec.x[0] - fillrec.size[0] / 2.0;
                for i in 0..nadded {
                    recs[i].size[1] = hh;
                    let ww = area[i] / hh;
                    recs[i].size[0] = ww;
                    recs[i].x[1] = fillrec.x[1] + 0.5 * (fillrec.size[1]) - hh / 2.0;
                    recs[i].x[0] = xx + ww / 2.0;
                    xx += ww;
                }
                fillrec.x[1] -= hh / 2.0;
                fillrec.size[1] -= hh;
            } else {
                let ww = totalarea / w;
                let mut yy = fillrec.x[1] + fillrec.size[1] / 2.0;
                for i in 0..nadded {
                    recs[i].size[0] = ww;
                    let hh = area[i] / ww;
                    recs[i].size[1] = hh;
                    recs[i].x[0] = fillrec.x[0] - 0.5 * (fillrec.size[0]) + ww / 2.0;
                    recs[i].x[1] = yy - hh / 2.0;
                    yy -= hh;
                }
                fillrec.x[0] += ww / 2.0;
                fillrec.size[0] -= ww;
            }
            squarify(
                n - nadded,
                &area[nadded..],
                &mut recs[nadded..],
                0,
                0.0,
                0.0,
                0.0,
                1.0,
                fillrec,
            );
        }
    }
}
pub(crate) fn tree_map(n: usize, area: &[f64], fillrec: Rectangle) -> Option<Vec<Rectangle>> {
    let mut total = 0.0f64;
    let minarea = 1.0f64;
    let maxarea = 0.0f64;
    let asp = 1.0f64;
    let totalarea = 0.0f64;
    for i in 0..n {
        total += area[i];
    }
    if total > fillrec.size[0] * fillrec.size[1] + 0.001 {
        return None;
    }
    let mut recs = vec![Rectangle::default(); n];
    squarify(
        n, area, &mut recs, 0, maxarea, minarea, totalarea, asp, fillrec,
    );
    Some(recs)
}
