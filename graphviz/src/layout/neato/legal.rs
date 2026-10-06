//! `Plegal_arrangement` (neatogen/legal.c) — the pairwise-obstacle legality
//! gate `spline_edges_` (neatosplines.c:617-630) runs before any routing:
//! the obstacle polygons must be pairwise non-intersecting — no side
//! crossings (`find_ints`' x-sorted sweep) and no containment
//! (`findInside`) — or the neato family warns and falls back to
//! straight-line edges.
//!
//! The C walks raw `vertex*` with `after`/`prior` ring arithmetic; this
//! transcription keeps the walk over arena indices (each polygon's
//! vertices are contiguous, so the ring is `start..=finish` with the
//! finish→start wrap), preserving the sweep order and the exact float
//! comparisons.  `find_ints`' intersection point is computed only to feed
//! `realIntersect`'s shared-point guards — the same algebra in the same
//! order, so degenerate-touch verdicts match bit for bit.

use crate::common::shape::Pt;

/// C `vertex` (legal.c:44-49): the position, the owning polygon, and the
/// sweep's `active` slot (`usize::MAX` = C's NULL).
#[derive(Clone, Copy)]
struct Vertex {
    pos: Pt,
    poly: usize,
    active: usize,
}

/// C `polygon` (legal.c:50-54): the contiguous vertex-arena range plus the
/// bounding box.
struct Polygon {
    start: usize,
    finish: usize,
    bb: (Pt, Pt),
}

/// `after(v)` (legal.c:32): the ring successor — `finish` wraps to `start`.
#[inline]
fn after(v: usize, verts: &[Vertex], polys: &[Polygon]) -> usize {
    let p = &polys[verts[v].poly];
    if v == p.finish {
        p.start
    } else {
        v + 1
    }
}

/// `prior(v)` (legal.c:33): the ring predecessor — `start` wraps to
/// `finish`.
#[inline]
fn prior(v: usize, verts: &[Vertex], polys: &[Polygon]) -> usize {
    let p = &polys[verts[v].poly];
    if v == p.start {
        p.finish
    } else {
        v - 1
    }
}

/// `sign` (legal.c:57-64).
#[inline]
fn sign(v: f64) -> i32 {
    if v < 0.0 {
        -1
    } else if v > 0.0 {
        1
    } else {
        0
    }
}

/// `sgnarea` (legal.c:67-87): the signs of the areas of the triangles
/// `after(l)` makes with `m`'s two ends, and their product.
fn sgnarea(l: usize, m: usize, i: &mut [i32; 3], verts: &[Vertex], polys: &[Polygon]) {
    let a = verts[l].pos.0;
    let b = verts[l].pos.1;
    let lc = after(l, verts, polys);
    let c = verts[lc].pos.0 - a;
    let d = verts[lc].pos.1 - b;
    let e = verts[m].pos.0 - a;
    let f = verts[m].pos.1 - b;
    let mc = after(m, verts, polys);
    let g = verts[mc].pos.0 - a;
    let h = verts[mc].pos.1 - b;
    let mut t = c * f - d * e;
    i[0] = sign(t);
    t = c * h - d * g;
    i[1] = sign(t);
    i[2] = i[0] * i[1];
}

/// `between` (legal.c:104-125): where `g` sits in the un-ordered interval
/// `(f, h)` — 1 inside, -1 outside, 0 on a boundary.
#[inline]
fn between(f: f64, g: f64, h: f64) -> i32 {
    if f < g {
        if g < h {
            return 1;
        }
        if g > h {
            return -1;
        }
        return 0;
    }
    if f > g {
        if g > h {
            return 1;
        }
        if g < h {
            return -1;
        }
        return 0;
    }
    0
}

/// `online` (legal.c:131-143): is vertex `i` (0 = `pos`, else the ring
/// successor) of `m` on line `l`?
fn online(l: usize, m: usize, i: i32, verts: &[Vertex], polys: &[Polygon]) -> i32 {
    let a = verts[l].pos;
    let b = verts[after(l, verts, polys)].pos;
    let c = if i == 0 {
        verts[m].pos
    } else {
        verts[after(m, verts, polys)].pos
    };
    if a.0 == b.0 {
        if a.0 == c.0 && -1 != between(a.1, c.1, b.1) {
            1
        } else {
            0
        }
    } else {
        between(a.0, c.0, b.0)
    }
}

/// `intpoint` (legal.c:148-213): the detected intersection point of sides
/// `l` and `m`, by the `cond` classification (3 = proper crossing, 2 = a
/// common segment, 1 = a vertex of `m` on `l`).
#[allow(clippy::many_single_char_names)]
fn intpoint(
    l: usize,
    m: usize,
    x: &mut f64,
    y: &mut f64,
    cond: i32,
    verts: &[Vertex],
    polys: &[Polygon],
) -> bool {
    if cond <= 0 {
        return false;
    }
    let ls = verts[l].pos;
    let le = verts[after(l, verts, polys)].pos;
    let ms = verts[m].pos;
    let me = verts[after(m, verts, polys)].pos;

    // `SLOPE(p,q)` (legal.c:28)
    let slope = |p: Pt, q: Pt| (p.1 - q.1) / (p.0 - q.0);

    match cond {
        3 => {
            // a simple intersection
            if ls.0 == le.0 {
                *x = ls.0;
                *y = me.1 + slope(ms, me) * (*x - me.0);
            } else if ms.0 == me.0 {
                *x = ms.0;
                *y = le.1 + slope(ls, le) * (*x - le.0);
            } else {
                let m1 = slope(ms, me);
                let m2 = slope(ls, le);
                let c1 = ms.1 - m1 * ms.0;
                let c2 = ls.1 - m2 * ls.0;
                *x = (c2 - c1) / (m1 - m2);
                *y = (m1 * c2 - c1 * m2) / (m1 - m2);
            }
        }
        2 => {
            // the two lines have a common segment
            let pt1: Pt;
            let pt2: Pt;
            if online(l, m, 0, verts, polys) == -1 {
                // ms between ls and le
                pt1 = ms;
                pt2 = if online(m, l, 1, verts, polys) == -1 {
                    if online(m, l, 0, verts, polys) == -1 {
                        le
                    } else {
                        ls
                    }
                } else {
                    me
                };
            } else if online(l, m, 1, verts, polys) == -1 {
                // me between ls and le
                pt1 = me;
                pt2 = if online(l, m, 0, verts, polys) == -1 {
                    if online(m, l, 0, verts, polys) == -1 {
                        le
                    } else {
                        ls
                    }
                } else {
                    ms
                };
            } else {
                // may be degenerate?
                if online(m, l, 0, verts, polys) != -1 {
                    return false;
                }
                pt1 = ls;
                pt2 = le;
            }
            *x = (pt1.0 + pt2.0) / 2.0;
            *y = (pt1.1 + pt2.1) / 2.0;
        }
        1 => {
            // a vertex of line m is on line l
            if (ls.0 - le.0) * (ms.1 - ls.1) == (ls.1 - le.1) * (ms.0 - ls.0) {
                *x = ms.0;
                *y = ms.1;
            } else {
                *x = me.0;
                *y = me.1;
            }
        }
        _ => {}
    }
    true
}

/// `realIntersect` (legal.c:227-249): is this a REAL crossing (not the two
/// sides merely sharing an endpoint on a vertical side)?
fn real_intersect(l: usize, m: usize, p: Pt, verts: &[Vertex], polys: &[Polygon]) -> bool {
    let vft = verts[l].pos;
    let avft = verts[after(l, verts, polys)].pos;
    let vsd = verts[m].pos;
    let avsd = verts[after(m, verts, polys)].pos;
    let eq = |a: Pt, b: Pt| a.0 == b.0 && a.1 == b.1;

    (vft.0 != avft.0 && vsd.0 != avsd.0)
        || (vft.0 == avft.0 && !eq(vft, p) && !eq(avft, p))
        || (vsd.0 == avsd.0 && !eq(vsd, p) && !eq(avsd, p))
}

/// `findIntersection` (legal.c:252-284): do sides `l` and `m` intersect?
fn find_intersection(l: usize, m: usize, verts: &[Vertex], polys: &[Polygon]) -> bool {
    let mut i = [0i32; 3];
    sgnarea(l, m, &mut i, verts, polys);

    if i[2] > 0 {
        return false;
    }

    let (mut x, mut y) = (0.0f64, 0.0f64);
    if i[2] < 0 {
        sgnarea(m, l, &mut i, verts, polys);
        if i[2] > 0 {
            return false;
        }
        let cond = if i[2] < 0 {
            3
        } else {
            online(m, l, i[0].abs(), verts, polys)
        };
        if !intpoint(l, m, &mut x, &mut y, cond, verts, polys) {
            return false;
        }
    } else {
        let cond = if i[0] == i[1] {
            2 * online(l, m, 0, verts, polys).max(online(l, m, 1, verts, polys))
        } else {
            online(l, m, i[0].abs(), verts, polys)
        };
        if !intpoint(l, m, &mut x, &mut y, cond, verts, polys) {
            return false;
        }
    }

    real_intersect(l, m, (x, y), verts, polys)
}

/// `gt` (legal.c:286-300): the x-then-y order over vertex positions.
fn gt(a: Pt, b: Pt) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.0 > b.0 {
        Ordering::Greater
    } else if a.0 < b.0 {
        Ordering::Less
    } else if a.1 > b.1 {
        Ordering::Greater
    } else if a.1 < b.1 {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}

/// `find_ints` (legal.c:303-355): the pairwise side-intersection sweep —
/// vertices sorted by x, each vertex's two ring edges tested against the
/// active set (forward edges enter, backward edges leave).  Returns 1 when
/// an intersection is found, 0 when not, -1 on the active-set corruption
/// error (C's `agerrorf("trying to delete a non-line")` arm).
fn find_ints(verts: &mut [Vertex], polys: &mut [Polygon]) -> i32 {
    let nverts = verts.len();
    let mut pvertex: Vec<usize> = (0..nverts).collect();

    // sort vertices by x coordinate (the `gt` order; ties on coincident
    // positions break by index so the sweep is deterministic — C's qsort is
    // not stable, but tied vertices compare equal in every later test, so
    // the verdict is order-independent)
    pvertex.sort_by(|&a, &b| gt(verts[a].pos, verts[b].pos).then(a.cmp(&b)));

    // the sweep's active list (C's `LIST(vertex*) all`): vertex indices
    // whose forward edge is still open
    let mut all: Vec<usize> = Vec::new();
    let mut found = 0i32;

    'outer: for i in 0..nverts {
        let pt1 = pvertex[i];
        let mut pt2 = prior(pt1, verts, polys);
        let mut templ = pt2;
        for _k in 0..2 {
            // each vertex has 2 edges
            match gt(verts[pt1].pos, verts[pt2].pos) {
                std::cmp::Ordering::Less => {
                    // forward edge: test and insert
                    for j in 0..all.len() {
                        let tempa = all[j];
                        found = find_intersection(tempa, templ, verts, polys) as i32;
                        if found != 0 {
                            break 'outer;
                        }
                    }
                    all.push(templ);
                    verts[templ].active = all.len() - 1;
                }
                std::cmp::Ordering::Greater => {
                    // backward edge: delete
                    let slot = verts[templ].active;
                    if slot == usize::MAX {
                        return -1;
                    }
                    // C's LIST_REMOVE puts the LAST list element into the
                    // freed slot (lib/util/list.h), so the displaced
                    // entry's active slot must follow
                    let last = all.len() - 1;
                    let moved = all[last];
                    all[slot] = moved;
                    verts[moved].active = slot;
                    all.truncate(last);
                    verts[templ].active = usize::MAX;
                }
                std::cmp::Ordering::Equal => {}
            }
            pt2 = after(pvertex[i], verts, polys);
            templ = pvertex[i];
        }
    }
    found
}

/// `Plegal_arrangement` (legal.c:357-407): build the per-polygon bbox
/// arena, sweep for side crossings, then containment.  `true` = the
/// arrangement is legal (routing may proceed).
pub fn plegal_arrangement(polys: &[&[Pt]]) -> bool {
    let n_polys = polys.len();
    let nverts: usize = polys.iter().map(|p| p.len()).sum();

    let mut verts: Vec<Vertex> = Vec::with_capacity(nverts);
    let mut plist: Vec<Polygon> = Vec::with_capacity(n_polys);
    let mut vno = 0usize;
    for (i, p) in polys.iter().enumerate() {
        let start = vno;
        let mut bb: (Pt, Pt) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for q in *p {
            bb.0 .0 = bb.0 .0.min(q.0);
            bb.0 .1 = bb.0 .1.min(q.1);
            bb.1 .0 = bb.1 .0.max(q.0);
            bb.1 .1 = bb.1 .1.max(q.1);
            verts.push(Vertex { pos: *q, poly: i, active: usize::MAX });
            vno += 1;
        }
        plist.push(Polygon { start, finish: vno - 1, bb });
    }

    let mut found = find_ints(&mut verts, &mut plist);
    if found < 0 {
        return false;
    }
    if found == 0 {
        // findInside (legal.c:332-355): containment — for each bbox-nested
        // pair, the outer's FIRST vertex inside the inner
        let inbox = |p: Pt, bb: &(Pt, Pt)| {
            p.0 <= bb.1 .0 && p.0 >= bb.0 .0 && p.1 <= bb.1 .1 && p.1 >= bb.0 .1
        };
        'outer: for i in 0..n_polys {
            for j in (i + 1)..n_polys {
                let nested_i_in_j =
                    inbox(plist[i].bb.0, &plist[j].bb) && inbox(plist[i].bb.1, &plist[j].bb);
                let nested_j_in_i =
                    inbox(plist[j].bb.0, &plist[i].bb) && inbox(plist[j].bb.1, &plist[i].bb);
                if nested_i_in_j {
                    if crate::layout::support::pathplan::in_poly(polys[j], polys[i][0]) {
                        found = 1;
                        break 'outer;
                    }
                } else if nested_j_in_i
                    && crate::layout::support::pathplan::in_poly(polys[i], polys[j][0])
                {
                    found = 1;
                    break 'outer;
                }
            }
        }
    }
    found == 0
}
