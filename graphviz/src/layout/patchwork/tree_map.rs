//! `lib/patchwork/tree_map.c` (116 lines) — the squarified treemap of one
//! level, transcribed 1:1 with C's operation order (the RULEBOOK float law:
//! every division/`sqrt` operand order kept; `fmin`/`fmax` are
//! [`f64::min`]/[`f64::max`], identical to C's for non-NaN operands and the
//! NaN-taking-the-other-operand semantics).
//!
//! `rectangle` (tree_map.h:16-19) is center-plus-total-size, indexed
//! `[x, y]`.  The one C defect is preserved as a loud abort per the A6
//! crash-for-crash ruling (allium patchwork.allium ruling 2): the overflow
//! check's NULL return (tree_map.c:110-111) is dereferenced UNCHECKED at
//! patchwork.c:177-178 — C segfaults there, this port names the site and
//! aborts.

/// tree_map.h:16-19 — `double x[2]` centers, `double size[2]` total
/// width/height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rectangle {
    pub x: [f64; 2],
    pub size: [f64; 2],
}

/// `squarify` (tree_map.c:19-95).  Parameters mirror the C recursion
/// verbatim: `nadded`/`maxarea`/`minarea`/`totalarea`/`asp` are the running
/// segment state, `fillrec` is the remaining space (by value — C recurses
/// with a mutated local copy).
///
/// The five `if (Verbose)` traces (tree_map.c:34-37, :60-62) are the
/// documented-unported trace channel (allium DiagnosticsVerboseOnly —
/// patchwork's only diagnostics are Verbose stderr lines).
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
    // tree_map.c:30 — w = fmin(fillrec.size[0], fillrec.size[1])
    let w = fillrec.size[0].min(fillrec.size[1]);

    if n == 0 {
        return; // tree_map.c:32
    }

    if nadded == 0 {
        // tree_map.c:39-44 — bootstrap the segment from its first item
        nadded = 1;
        maxarea = area[0];
        minarea = area[0];
        asp = f64::max(area[0] / (w * w), w * w / area[0]);
        totalarea = area[0];
        squarify(n, area, recs, nadded, maxarea, minarea, totalarea, asp, fillrec);
    } else {
        // tree_map.c:46-55 — the candidate aspect (only while nadded < n)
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
            // tree_map.c:57 — aspect improved, keep adding
            squarify(
                n,
                area,
                recs,
                nadded + 1, // C's `++nadded`
                newmaxarea,
                newminarea,
                s,
                newasp,
                fillrec,
            );
        } else {
            // tree_map.c:59-91 — fix the already-added items
            if fillrec.size[0] <= fillrec.size[1] {
                // tree_map.c:63-76 — tall rec: fix along x, left to right,
                // at top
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
                fillrec.x[1] -= hh / 2.0; // the new empty space is below
                fillrec.size[1] -= hh;
            } else {
                // tree_map.c:77-90 — short rec: fix along y, top to bottom,
                // at left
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
                fillrec.x[0] += ww / 2.0; // the new empty space is right
                fillrec.size[0] -= ww;
            }
            // tree_map.c:91 — recurse over the remainder; the segment
            // constants (0., 0., 0., 1.) are decorative (nadded == 0
            // re-bootstraps)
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

/// `tree_map` (tree_map.c:104-116) — `None` is C's NULL return (the overflow
/// check fired), which `layoutTree` dereferences unchecked: the caller turns
/// it into the loud abort (see the module docs).
pub(crate) fn tree_map(n: usize, area: &[f64], fillrec: Rectangle) -> Option<Vec<Rectangle>> {
    // tree_map.c:106-108 — total = ascending-index sum of the (sorted) areas
    let mut total = 0.0f64;
    let minarea = 1.0f64;
    let maxarea = 0.0f64;
    let asp = 1.0f64;
    let totalarea = 0.0f64;
    for i in 0..n {
        total += area[i];
    }
    // tree_map.c:110-111 — product first, then + tolerance, then compare
    if total > fillrec.size[0] * fillrec.size[1] + 0.001 {
        return None;
    }
    let mut recs = vec![Rectangle::default(); n]; // gv_calloc zero-fill
    squarify(
        n, area, &mut recs, 0, maxarea, minarea, totalarea, asp, fillrec,
    );
    Some(recs)
}
