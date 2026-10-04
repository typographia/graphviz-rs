//! `Plegal_arrangement` — `lib/neatogen/legal.c` (429 lines): the obstacle
//! overlap test the spline stage's obstacle path runs before opening the
//! visibility graph (`if ((legal = Plegal_arrangement(obs, npoly)))`,
//! neatosplines.c:618).  `false` falls back to straight-line edges with
//! the margin-touch warning; `true` lets `Pobsopen` build the router.
//!
//! Transcription shape: C sorts the vertex pointers with `gt`
//! (legal.c:309-322 — x-major, then y, ties 0) under plain glibc qsort and
//! walks the sweep with an active-edge LIST.  The boolean result is
//! order-invariant (a walk that would short-circuit on a found
//! intersection finds one under any tie permutation), so the port's stable
//! sort keeps C's tie order without a glibc transcription.  The `trying to
//! delete a non-line` error (legal.c:343) is the malformed-active-list
//! guard C never reaches on engine-built obstacles — a panic here is the
//! internally-constructed invariant class (RULEBOOK §2), not an oracle
//! surface.

use crate::layout::support::pathplan::{in_poly, PPoly};

type Pt = (f64, f64);

/// `polygon` (legal.c:38-42) over the flat vertex arena.
struct Polygon {
    start: usize,
    finish: usize,
    bb: (Pt, Pt),
}

/// `Plegal_arrangement` (legal.c:357-429): build the flat vertex list,
/// `find_ints` first, then `findInside` when clean; `true` = no overlaps.
pub(crate) fn legal_arrangement(polys: &[&PPoly]) -> bool {
    let mut polygon_list: Vec<Polygon> = Vec::with_capacity(polys.len());
    let mut verts: Vec<Pt> = Vec::new();
    let mut poly_of: Vec<usize> = Vec::new();
    for (i, p) in polys.iter().enumerate() {
        let start = verts.len();
        let mut bb: (Pt, Pt) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for &(x, y) in &p.ps {
            bb.0.0 = bb.0.0.min(x);
            bb.0.1 = bb.0.1.min(y);
            bb.1.0 = bb.1.0.max(x);
            bb.1.1 = bb.1.1.max(y);
            verts.push((x, y));
            poly_of.push(i);
        }
        polygon_list.push(Polygon {
            start,
            finish: verts.len() - 1,
            bb,
        });
    }
    // legal.c:386-393 — the per-polygon bb/finish fold happens inline
    // above; `found = find_ints(...)` at :394
    let found = find_ints(&verts, &poly_of, &polygon_list);
    if found < 0 {
        // legal.c:395-398 — the error return is `0` (no arrangement)
        return false;
    }
    let mut found = found > 0;
    if !found {
        // legal.c:399-401 — `if (!found) found = findInside(...)`
        found = find_inside(polys, &polygon_list);
    }
    // legal.c:404 — `return !found`
    !found
}

/// `sign` (legal.c:46-52).
fn sign(v: f64) -> i32 {
    if v < 0.0 {
        -1
    } else if v > 0.0 {
        1
    } else {
        0
    }
}

/// `after(v)` (legal.c:25) — the vertex's polygon's cyclic successor.
fn after(v: usize, poly_of: &[usize], polys: &[Polygon]) -> usize {
    let p = &polys[poly_of[v]];
    if v == p.finish {
        p.start
    } else {
        v + 1
    }
}

/// `sgnarea` (legal.c:47-64) — the three sign products of the triangles
/// the edges (l, after l) and (m, after m) make from vertex l.
fn sgnarea(
    verts: &[Pt],
    poly_of: &[usize],
    polys: &[Polygon],
    l: usize,
    m: usize,
    out: &mut [i32; 3],
) {
    let a = verts[l].0;
    let b = verts[l].1;
    let la = after(l, poly_of, polys);
    let c = verts[la].0 - a;
    let d = verts[la].1 - b;
    let e = verts[m].0 - a;
    let f = verts[m].1 - b;
    let ma = after(m, poly_of, polys);
    let g = verts[ma].0 - a;
    let h = verts[ma].1 - b;
    let mut t = c * f - d * e;
    out[0] = sign(t);
    t = c * h - d * g;
    out[1] = sign(t);
    out[2] = out[0] * out[1];
}

/// `between` (legal.c:70-92).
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

/// `online` (legal.c:99-108) — is vertex `i` of line m on line l?
fn online(
    verts: &[Pt],
    poly_of: &[usize],
    polys: &[Polygon],
    l: usize,
    m: usize,
    i: usize,
) -> i32 {
    let a = verts[l];
    let b = verts[after(l, poly_of, polys)];
    let c = if i == 0 {
        verts[m]
    } else {
        verts[after(m, poly_of, polys)]
    };
    if a.0 == b.0 {
        if a.0 == c.0 && -1 != between(a.1, c.1, b.1) {
            1
        } else {
            -1
        }
    } else {
        between(a.0, c.0, b.0)
    }
}

/// `intpoint` (legal.c:113-172) — the detected intersection's coordinates;
/// `None` = C's `return 0` (no point produced).
fn intpoint(
    verts: &[Pt],
    poly_of: &[usize],
    polys: &[Polygon],
    l: usize,
    m: usize,
    cond: i32,
) -> Option<(f64, f64)> {
    if cond <= 0 {
        return None;
    }
    let ls = verts[l];
    let le = verts[after(l, poly_of, polys)];
    let ms = verts[m];
    let me = verts[after(m, poly_of, polys)];
    // `SLOPE(p, q)` (legal.c:18): ((p.y - q.y) / (p.x - q.x))
    let slope = |p: Pt, q: Pt| (p.1 - q.1) / (p.0 - q.0);
    let x: f64;
    let y: f64;
    match cond {
        3 => {
            // a simple intersection
            if ls.0 == le.0 {
                x = ls.0;
                y = me.1 + slope(ms, me) * (x - me.0);
            } else if ms.0 == me.0 {
                x = ms.0;
                y = le.1 + slope(ls, le) * (x - le.0);
            } else {
                let m1 = slope(ms, me);
                let m2 = slope(ls, le);
                let c1 = ms.1 - m1 * ms.0;
                let c2 = ls.1 - m2 * ls.0;
                x = (c2 - c1) / (m1 - m2);
                y = (m1 * c2 - c1 * m2) / (m1 - m2);
            }
        }
        2 => {
            // the two lines have a common segment
            let (pt1, pt2);
            if online(verts, poly_of, polys, l, m, 0) == -1 {
                // ms between ls and le
                pt1 = ms;
                pt2 = if online(verts, poly_of, polys, m, l, 1) == -1 {
                    if online(verts, poly_of, polys, m, l, 0) == -1 {
                        le
                    } else {
                        ls
                    }
                } else {
                    me
                };
            } else if online(verts, poly_of, polys, l, m, 1) == -1 {
                // me between ls and le
                pt1 = me;
                pt2 = if online(verts, poly_of, polys, l, m, 0) == -1 {
                    if online(verts, poly_of, polys, m, l, 0) == -1 {
                        le
                    } else {
                        ls
                    }
                } else {
                    ms
                };
            } else {
                // may be degenerate?
                if online(verts, poly_of, polys, m, l, 0) != -1 {
                    return None;
                }
                pt1 = ls;
                pt2 = le;
            }
            x = (pt1.0 + pt2.0) / 2.0;
            y = (pt1.1 + pt2.1) / 2.0;
        }
        1 => {
            // a vertex of line m is on line l
            if (ls.0 - le.0) * (ms.1 - ls.1) == (ls.1 - le.1) * (ms.0 - ls.0) {
                x = ms.0;
                y = ms.1;
            } else {
                x = me.0;
                y = me.1;
            }
        }
        _ => return None,
    }
    Some((x, y))
}

/// `EQ_PT` (legal.c:21).
fn eq_pt(v: Pt, w: Pt) -> bool {
    v.0 == w.0 && v.1 == w.1
}

/// `find_intersection` (legal.c:293-307) — do segments l and m intersect?
fn find_intersection(
    verts: &[Pt],
    poly_of: &[usize],
    polys: &[Polygon],
    l: usize,
    m: usize,
) -> bool {
    let mut i = [0i32; 3];
    sgnarea(verts, poly_of, polys, l, m, &mut i);
    if i[2] > 0 {
        return false;
    }
    let x;
    let y;
    if i[2] < 0 {
        sgnarea(verts, poly_of, polys, m, l, &mut i);
        if i[2] > 0 {
            return false;
        }
        let cond = if i[2] < 0 {
            3
        } else {
            online(verts, poly_of, polys, m, l, i[0].unsigned_abs() as usize)
        };
        let Some(p) = intpoint(verts, poly_of, polys, l, m, cond) else {
            return false;
        };
        (x, y) = p;
    } else {
        let cond = if i[0] == i[1] {
            2 * online(verts, poly_of, polys, l, m, 0)
                .max(online(verts, poly_of, polys, l, m, 1))
        } else {
            online(verts, poly_of, polys, l, m, i[0].unsigned_abs() as usize)
        };
        let Some(p) = intpoint(verts, poly_of, polys, l, m, cond) else {
            return false;
        };
        (x, y) = p;
    }
    real_intersect_flat(verts, poly_of, polys, l, m, (x, y))
}

/// `realIntersect` over the flat arena.
fn real_intersect_flat(
    verts: &[Pt],
    poly_of: &[usize],
    polys: &[Polygon],
    l: usize,
    m: usize,
    p: Pt,
) -> bool {
    let vft = verts[l];
    let avft = verts[after(l, poly_of, polys)];
    let vsd = verts[m];
    let avsd = verts[after(m, poly_of, polys)];
    (vft.0 != avft.0 && vsd.0 != avsd.0)
        || (vft.0 == avft.0 && !eq_pt(vft, p) && !eq_pt(avft, p))
        || (vsd.0 == avsd.0 && !eq_pt(vsd, p) && !eq_pt(avsd, p))
}

/// `find_ints` (legal.c:324-353) — the x-sweep with the active-edge list.
/// Returns 1 (an intersection), 0 (none), -1 (the malformed-list error).
fn find_ints(verts: &[Pt], poly_of: &[usize], polys: &[Polygon]) -> i32 {
    let nverts = verts.len();
    let mut order: Vec<usize> = (0..nverts).collect();
    // `gt` (legal.c:309-322): x-major, then y; ties keep C's original
    // order — glibc mergesort's stability (the ledger-18 dependency) is
    // the port's stable `sort_by` here.
    order.sort_by(|&a, &b| {
        let (pa, pb) = (verts[a], verts[b]);
        pa.0.partial_cmp(&pb.0).unwrap_or(std::cmp::Ordering::Equal).then(
            pa.1.partial_cmp(&pb.1).unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    let mut all: Vec<usize> = Vec::new();
    let mut active: Vec<bool> = vec![false; nverts];
    for &i in &order {
        let pt1 = i;
        let mut pt2 = prior_flat(pt1, poly_of, polys);
        let mut templ = pt2;
        for _k in 0..2 {
            match gt(pt1, pt2, verts) {
                -1 => {
                    // forward edge: test against the active list, then insert
                    for &j in &all {
                        if find_intersection(verts, poly_of, polys, j, templ) {
                            return 1;
                        }
                    }
                    all.push(templ);
                    active[templ] = true;
                }
                1 => {
                    // backward edge: delete from the active list
                    if !active[templ] {
                        // legal.c:343 — C's `agerrorf("trying to delete a
                        // non-line\n"); return -1;` — unreachable on
                        // engine-built obstacles
                        return -1;
                    }
                    all.retain(|&j| j != templ);
                    active[templ] = false;
                }
                _ => {}
            }
            // `pt2 = after(pt1); templ = pt1;` (legal.c:345-346)
            pt2 = after_flat(pt1, poly_of, polys);
            templ = pt1;
        }
    }
    0
}

/// `prior`/`after` for the sweep (the vertex's own polygon).
fn prior_flat(v: usize, poly_of: &[usize], polys: &[Polygon]) -> usize {
    let p = &polys[poly_of[v]];
    if v == p.start {
        p.finish
    } else {
        v - 1
    }
}

fn after_flat(v: usize, poly_of: &[usize], polys: &[Polygon]) -> usize {
    let p = &polys[poly_of[v]];
    if v == p.finish {
        p.start
    } else {
        v + 1
    }
}

/// `gt` (legal.c:309-322) on two vertices' positions.
fn gt(a: usize, b: usize, verts: &[Pt]) -> i32 {
    let (pa, pb) = (verts[a], verts[b]);
    if pa.0 > pb.0 {
        1
    } else if pa.0 < pb.0 {
        -1
    } else if pa.1 > pb.1 {
        1
    } else if pa.1 < pb.1 {
        -1
    } else {
        0
    }
}

/// `findInside` (legal.c:335-355) — the nesting test: one polygon's first
/// vertex inside another (each pair is disjoint or nested by
/// construction).
fn find_inside(polys: &[&PPoly], polygon_list: &[Polygon]) -> bool {
    for i in 0..polys.len() {
        let p1 = polys[i];
        let pt = p1.ps[0];
        for j in (i + 1)..polys.len() {
            let p2 = polys[j];
            if nested(polygon_list[i].bb, polygon_list[j].bb) {
                if in_poly(p2.ps.as_slice(), pt) {
                    return true;
                }
            } else if nested(polygon_list[j].bb, polygon_list[i].bb)
                && in_poly(p1.ps.as_slice(), p2.ps[0])
            {
                return true;
            }
        }
    }
    false
}

/// `NESTED(a, b)` (legal.c:333): a's box inside b's.
fn nested(a: (Pt, Pt), b: (Pt, Pt)) -> bool {
    inbox(a.0, b) && inbox(a.1, b)
}

/// `INBOX(p, bb)` (legal.c:332).
fn inbox(p: Pt, bb: (Pt, Pt)) -> bool {
    p.0 <= bb.1.0 && p.0 >= bb.0.0 && p.1 <= bb.1.1 && p.1 >= bb.0.0
}
