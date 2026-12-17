//! `Plegal_arrangement` (neatogen/legal.c) — the pairwise-obstacle legality
use crate::common::shape::Pt;
#[derive(Clone, Copy)]
struct Vertex {
    pos: Pt,
    poly: usize,
    active: usize,
}
struct Polygon {
    start: usize,
    finish: usize,
    bb: (Pt, Pt),
}
#[inline]
fn after(v: usize, verts: &[Vertex], polys: &[Polygon]) -> usize {
    let p = &polys[verts[v].poly];
    if v == p.finish { p.start } else { v + 1 }
}
#[inline]
fn prior(v: usize, verts: &[Vertex], polys: &[Polygon]) -> usize {
    let p = &polys[verts[v].poly];
    if v == p.start { p.finish } else { v - 1 }
}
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
    let slope = |p: Pt, q: Pt| (p.1 - q.1) / (p.0 - q.0);
    match cond {
        3 => {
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
            let pt1: Pt;
            let pt2: Pt;
            if online(l, m, 0, verts, polys) == -1 {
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
fn find_ints(verts: &mut [Vertex], polys: &mut [Polygon]) -> i32 {
    let nverts = verts.len();
    let mut pvertex: Vec<usize> = (0..nverts).collect_vec();
    crate::common::sort::sort_by(&mut pvertex, &mut |&a, &b| {
        gt(verts[a].pos, verts[b].pos).then(a.cmp(&b))
    });
    let mut all: Vec<usize> = Vec::new();
    let mut found = 0i32;
    'outer: for i in 0..nverts {
        let pt1 = pvertex[i];
        let mut pt2 = prior(pt1, verts, polys);
        let mut templ = pt2;
        for _k in 0..2 {
            match gt(verts[pt1].pos, verts[pt2].pos) {
                std::cmp::Ordering::Less => {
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
                    let slot = verts[templ].active;
                    if slot == usize::MAX {
                        return -1;
                    }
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
            bb.0.0 = bb.0.0.min(q.0);
            bb.0.1 = bb.0.1.min(q.1);
            bb.1.0 = bb.1.0.max(q.0);
            bb.1.1 = bb.1.1.max(q.1);
            verts.push(Vertex {
                pos: *q,
                poly: i,
                active: usize::MAX,
            });
            vno += 1;
        }
        plist.push(Polygon {
            start,
            finish: vno - 1,
            bb,
        });
    }
    let mut found = find_ints(&mut verts, &mut plist);
    if found < 0 {
        return false;
    }
    if found == 0 {
        let inbox =
            |p: Pt, bb: &(Pt, Pt)| p.0 <= bb.1.0 && p.0 >= bb.0.0 && p.1 <= bb.1.1 && p.1 >= bb.0.1;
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
use crate::common::iter::IteratorExt as _;
