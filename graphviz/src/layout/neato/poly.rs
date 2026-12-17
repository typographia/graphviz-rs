//! `lib/neatogen/poly.c` — the node polygons the overlap family measures:
pub(crate) type Pt = (f64, f64);
#[derive(Debug, Clone, Default)]
pub struct Poly {
    pub origin: Pt,
    pub corner: Pt,
    pub nverts: i32,
    pub verts: Vec<Pt>,
    pub kind: i32,
}
const BOX: i32 = 1;
const CIRCLE: i32 = 2;
#[derive(Debug, Clone)]
pub enum NodeShape {
    Polygon {
        vertices: Vec<Pt>,
        regular: bool,
        is_box_name: bool,
        is_polygon_name: bool,
        samplepoints: Option<i64>,
    },
    Record {
        b: ((f64, f64), (f64, f64)),
    },
    Round {
        width_in: f64,
        height_in: f64,
        samplepoints: Option<i64>,
        regular: bool,
    },
}
const DFLT_SAMPLE: usize = 20;
pub fn break_poly(_pp: &mut Poly) {}
fn bbox(verts: &[Pt]) -> (Pt, Pt) {
    let mut o = verts[0];
    let mut c = verts[0];
    for v in &verts[1..] {
        o.0 = o.0.min(v.0);
        o.1 = o.1.min(v.1);
        c.0 = c.0.max(v.0);
        c.1 = c.1.max(v.1);
    }
    (o, c)
}
fn is_box(verts: &[Pt]) -> bool {
    if verts.len() != 4 {
        return false;
    }
    if verts[0].1 == verts[1].1 {
        verts[2].1 == verts[3].1 && verts[0].0 == verts[3].0 && verts[1].0 == verts[2].0
    } else {
        verts[0].0 == verts[1].0
            && verts[2].0 == verts[3].0
            && verts[0].1 == verts[3].1
            && verts[1].1 == verts[2].1
    }
}
fn gen_round(
    n_width_in: f64,
    n_height_in: f64,
    xm: f64,
    ym: f64,
    samplepoints: Option<i64>,
) -> (Vec<Pt>, usize) {
    let isides = samplepoints.unwrap_or(0);
    let sides = if isides < 3 {
        DFLT_SAMPLE
    } else {
        isides as usize
    };
    let mut verts = Vec::with_capacity(sides);
    for i in 0..sides {
        let i = i as f64;
        let s = sides as f64;
        verts.push((
            (n_width_in / 2.0 + xm) * (i / s * std::f64::consts::PI * 2.0).cos(),
            (n_height_in / 2.0 + ym) * (i / s * std::f64::consts::PI * 2.0).sin(),
        ));
    }
    (verts, sides)
}
fn ps2inch(v: f64) -> f64 {
    v / 72.0
}
pub fn make_add_poly(
    pp: &mut Poly,
    shape: &NodeShape,
    is_cluster: bool,
    width_in: f64,
    height_in: f64,
    xmargin: f64,
    ymargin: f64,
) -> Result<(), ()> {
    let verts: Vec<Pt>;
    #[allow(unused_mut, reason = "C parity: mutability mirrors C's shape")]
    let mut sides;
    if is_cluster {
        sides = 4;
        let b = (width_in / 2.0 + xmargin, height_in / 2.0 + ymargin);
        pp.kind = BOX;
        verts = vec![(b.0, b.1), (-b.0, b.1), (-b.0, -b.1), (b.0, -b.1)];
    } else {
        match shape {
            NodeShape::Polygon {
                vertices,
                is_box_name,
                is_polygon_name,
                samplepoints,
                regular,
            } => {
                sides = vertices.len();
                let _ = samplepoints;
                if *is_box_name {
                    pp.kind = BOX;
                } else if *is_polygon_name && is_box(vertices) {
                    pp.kind = BOX;
                } else if sides < 3 && *regular {
                    pp.kind = CIRCLE;
                } else {
                    pp.kind = 0;
                }
                if sides >= 3 {
                    let mut v = Vec::with_capacity(sides);
                    if pp.kind == BOX {
                        let signs = [
                            (xmargin, ymargin),
                            (-xmargin, ymargin),
                            (-xmargin, -ymargin),
                            (xmargin, -ymargin),
                        ];
                        for (i, s) in signs.iter().enumerate() {
                            v.push((ps2inch(vertices[i].0) + s.0, ps2inch(vertices[i].1) + s.1));
                        }
                    } else {
                        for p in vertices.iter() {
                            let h = p.0.hypot(p.1);
                            let vx = p.0 * (1.0 + xmargin / h);
                            let vy = p.1 * (1.0 + ymargin / h);
                            v.push((ps2inch(vx), ps2inch(vy)));
                        }
                    }
                    verts = v;
                } else {
                    let (gv, gs) = gen_round(width_in, height_in, xmargin, ymargin, *samplepoints);
                    verts = gv;
                    sides = gs;
                }
            }
            NodeShape::Record { b } => {
                sides = 4;
                verts = vec![
                    (ps2inch(b.0.0) - xmargin, ps2inch(b.0.1) - ymargin),
                    (ps2inch(b.1.0) + xmargin, ps2inch(b.0.1) - ymargin),
                    (ps2inch(b.1.0) + xmargin, ps2inch(b.1.1) + ymargin),
                    (ps2inch(b.0.0) - xmargin, ps2inch(b.1.1) + ymargin),
                ];
                pp.kind = BOX;
            }
            NodeShape::Round {
                samplepoints,
                regular,
                ..
            } => {
                pp.kind = if *regular { CIRCLE } else { 0 };
                let (gv, gs) = gen_round(width_in, height_in, xmargin, ymargin, *samplepoints);
                verts = gv;
                sides = gs;
            }
        }
    }
    pp.verts = verts;
    pp.nverts = sides as i32;
    let (o, c) = bbox(&pp.verts);
    pp.origin = o;
    pp.corner = c;
    Ok(())
}
pub fn make_poly(
    pp: &mut Poly,
    shape: &NodeShape,
    is_cluster: bool,
    width_in: f64,
    height_in: f64,
    xmargin: f64,
    ymargin: f64,
) -> Result<(), ()> {
    let verts: Vec<Pt>;
    #[allow(unused_mut, reason = "C parity: mutability mirrors C's shape")]
    let mut sides;
    if is_cluster {
        sides = 4;
        let b = (width_in / 2.0, height_in / 2.0);
        pp.kind = BOX;
        verts = vec![(b.0, b.1), (-b.0, b.1), (-b.0, -b.1), (b.0, -b.1)];
    } else {
        match shape {
            NodeShape::Polygon {
                vertices,
                is_box_name,
                is_polygon_name,
                regular,
                samplepoints,
            } => {
                if vertices.len() >= 3 {
                    verts = vertices
                        .iter()
                        .map_collect(|p| (ps2inch(p.0), ps2inch(p.1)));
                } else {
                    let (gv, _gs) = gen_round(width_in, height_in, 0.0, 0.0, *samplepoints);
                    verts = gv;
                }
                sides = verts.len();
                if *is_box_name {
                    pp.kind = BOX;
                } else if *is_polygon_name && is_box(&verts) {
                    pp.kind = BOX;
                } else if vertices.len() < 3 && *regular {
                    pp.kind = CIRCLE;
                } else {
                    pp.kind = 0;
                }
            }
            NodeShape::Record { b } => {
                sides = 4;
                verts = vec![
                    (ps2inch(b.0.0), ps2inch(b.0.1)),
                    (ps2inch(b.1.0), ps2inch(b.0.1)),
                    (ps2inch(b.1.0), ps2inch(b.1.1)),
                    (ps2inch(b.0.0), ps2inch(b.1.1)),
                ];
                pp.kind = BOX;
            }
            NodeShape::Round {
                samplepoints,
                regular,
                ..
            } => {
                pp.kind = if *regular { CIRCLE } else { 0 };
                let (gv, gs) = gen_round(width_in, height_in, 0.0, 0.0, *samplepoints);
                verts = gv;
                sides = gs;
            }
        }
    }
    #[allow(unused_mut, reason = "C parity: mutability mirrors C's shape")]
    let mut verts = verts;
    if xmargin != 1.0 || ymargin != 1.0 {
        for v in verts.iter_mut() {
            v.0 *= xmargin;
            v.1 *= ymargin;
        }
    }
    pp.verts = verts;
    pp.nverts = sides as i32;
    let (o, c) = bbox(&pp.verts);
    pp.origin = o;
    pp.corner = c;
    Ok(())
}
use crate::layout::neato::voronoi::{area_2, intersection, left_of};
fn pintersect(op: Pt, cp: Pt, oq: Pt, cq: Pt) -> bool {
    op.0 <= cq.0 && oq.0 <= cp.0 && op.1 <= cq.1 && oq.1 <= cp.1
}
fn edges_intersect(p: &[Pt], q: &[Pt]) -> bool {
    let n = p.len();
    let m = q.len();
    let (mut a, mut b) = (0usize, 0usize);
    let (mut aa, mut ba) = (0usize, 0usize);
    loop {
        let a1 = (a + n - 1) % n;
        let b1 = (b + m - 1) % m;
        let ax = p[a].0 - p[a1].0;
        let ay = p[a].1 - p[a1].1;
        let bx = q[b].0 - q[b1].0;
        let by = q[b].1 - q[b1].1;
        let cross = area_2((0.0, 0.0), (ax, ay), (bx, by));
        let bha = left_of(p[a1], p[a], q[b]);
        let ahb = left_of(q[b1], q[b], p[a]);
        if intersection(p[a1], p[a], q[b1], q[b]).is_some() {
            return true;
        }
        let advance_a = |a: &mut usize, aa: &mut usize| {
            *aa += 1;
            *a = (*a + 1) % n;
        };
        let advance_b = |b: &mut usize, ba: &mut usize| {
            *ba += 1;
            *b = (*b + 1) % m;
        };
        if cross == 0.0 && !bha && !ahb {
            advance_a(&mut a, &mut aa);
        } else if cross >= 0.0 {
            if bha {
                advance_a(&mut a, &mut aa);
            } else {
                advance_b(&mut b, &mut ba);
            }
        } else if ahb {
            advance_b(&mut b, &mut ba);
        } else {
            advance_a(&mut a, &mut aa);
        }
        if !((aa < n || ba < m) && aa < 2 * n && ba < 2 * m) {
            break;
        }
    }
    false
}
fn in_poly(vertex: &[Pt], q: Pt) -> bool {
    let n = vertex.len();
    let tp3: Vec<Pt> = vertex.iter().map_collect(|v| (v.0 - q.0, v.1 - q.1));
    let mut crossings = 0.0f64;
    for i in 0..n {
        let i1 = (i + n - 1) % n;
        if tp3[i].1 == 0.0 && tp3[i1].1 == 0.0 {
            if tp3[i].0 * tp3[i1].0 < 0.0 {
                return true;
            }
            continue;
        }
        if (tp3[i].1 >= 0.0 && tp3[i1].1 <= 0.0) || (tp3[i1].1 >= 0.0 && tp3[i].1 <= 0.0) {
            let x = (tp3[i].0 * tp3[i1].1 - tp3[i1].0 * tp3[i].1) / (tp3[i1].1 - tp3[i].1) as f64;
            if x == 0.0 {
                return true;
            }
            if x > 0.0 {
                if tp3[i].1 == 0.0 || tp3[i1].1 == 0.0 {
                    crossings += 0.5;
                } else {
                    crossings += 1.0;
                }
            }
        }
    }
    (crossings as i64) % 2 == 1
}
fn in_box(p: Pt, o: Pt, c: Pt) -> bool {
    p.0 <= c.0 && p.0 >= o.0 && p.1 <= c.1 && p.1 >= o.1
}
fn trans_copy(inp: &[Pt], off: Pt) -> Vec<Pt> {
    inp.iter().map_collect(|v| (v.0 + off.0, v.1 + off.1))
}
pub fn poly_overlap(p: Pt, pp: &Poly, q: Pt, qp: &Poly) -> bool {
    let op = (p.0 + pp.origin.0, p.1 + pp.origin.1);
    let cp = (p.0 + pp.corner.0, p.1 + pp.corner.1);
    let oq = (q.0 + qp.origin.0, q.1 + qp.origin.1);
    let cq = (q.0 + qp.corner.0, q.1 + qp.corner.1);
    if !pintersect(op, cp, oq, cq) {
        return false;
    }
    let is_box = |k: i32| k & BOX != 0;
    let is_circle = |k: i32| k & CIRCLE != 0;
    if is_box(pp.kind) && is_box(qp.kind) {
        return true;
    }
    if is_circle(pp.kind) && is_circle(qp.kind) {
        let d = pp.corner.0 - pp.origin.0 + qp.corner.0 - qp.origin.0;
        let dx = p.0 - q.0;
        let dy = p.1 - q.1;
        return dx * dx + dy * dy <= d * d / 4.0;
    }
    let tp1 = trans_copy(&pp.verts, p);
    let tp2 = trans_copy(&qp.verts, q);
    edges_intersect(&tp1, &tp2)
        || (in_box(tp1[0], oq, cq) && in_poly(&tp2, tp1[0]))
        || (in_box(tp2[0], op, cp) && in_poly(&tp1, tp2[0]))
}
use crate::common::iter::IteratorExt as _;
