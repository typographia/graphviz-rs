//! The Delaunay triangulation for `call_tri` (neatogen/call_tri.c:25-63
//! — `delaunay_tri(x, y, n, &pnedges)` via the GTS surface in the
//! reference build).  The Delaunay edge set of a non-degenerate point
//! set is unique, so the Bowyer-Watson incremental algorithm reproduces
//! the reference's edge set; the collinear fallback is call_tri's
//! n-1 chain (delaunay.c:346-358).

#![allow(dead_code)] // module 2/4 of the prism cone — landed ahead of the consumer

/// The edgelist in call_tri's shape: `pairs` of point indices, the same
/// count convention as the C's (the `pnedges` × 2 array).  The edges
/// exclude the super-triangle artifacts and exclude the point
/// duplicates' zero-length artifacts.
pub(crate) struct DelaunayEdges {
    pub pairs: Vec<(usize, usize)>,
}

struct Tri {
    a: usize,
    b: usize,
    c: usize,
    /// the circumcircle: (cx, cy, r²) — `None` for the collinear
    cc: Option<(f64, f64, f64)>,
}

fn circumcircle(pa: (f64, f64), pb: (f64, f64), pc: (f64, f64)) -> Option<(f64, f64, f64)> {
    let d = 2.0 * (pa.0 * (pb.1 - pc.1) + pb.0 * (pc.1 - pa.1) + pc.0 * (pa.1 - pb.1));
    if d == 0.0 {
        return None; // the collinear
    }
    let a2 = pa.0 * pa.0 + pa.1 * pa.1;
    let b2 = pb.0 * pb.0 + pb.1 * pb.1;
    let c2 = pc.0 * pc.0 + pc.1 * pc.1;
    let ux = (a2 * (pb.1 - pc.1) + b2 * (pc.1 - pa.1) + c2 * (pa.1 - pb.1)) / d;
    let uy = (a2 * (pc.0 - pb.0) + b2 * (pa.0 - pc.0) + c2 * (pb.0 - pa.0)) / d;
    let r2 = (pa.0 - ux) * (pa.0 - ux) + (pa.1 - uy) * (pa.1 - uy);
    Some((ux, uy, r2))
}

fn in_circumcircle(t: &Tri, pts: &[(f64, f64)], p: usize) -> bool {
    let Some((ux, uy, r2)) = t.cc else { return false };
    let (px, py) = pts[p];
    let dx = px - ux;
    let dy = py - uy;
    dx * dx + dy * dy <= r2
}

/// Bowyer-Watson: the Delaunay edges of the point set.
pub(crate) fn delaunay_edges(pts: &[(f64, f64)]) -> DelaunayEdges {
    let n = pts.len();
    if n < 2 {
        return DelaunayEdges { pairs: Vec::new() };
    }
    // the bounds for the super-triangle
    let mut minx = f64::INFINITY;
    let mut miny = f64::INFINITY;
    let mut maxx = f64::NEG_INFINITY;
    let mut maxy = f64::NEG_INFINITY;
    for (x, y) in pts {
        minx = minx.min(*x);
        miny = miny.min(*y);
        maxx = maxx.max(*x);
        maxy = maxy.max(*y);
    }
    let dx = maxx - minx;
    let dy = maxy - miny;
    let dmax = (dx.max(dy)).max(1e-12);
    let midx = (minx + maxx) / 2.0;
    let midy = (miny + maxy) / 2.0;

    // the super-triangle vertices: n, n+1, n+2
    let sup = [
        (midx - 20.0 * dmax, midy + 20.0 * dmax),
        (midx, midy - 20.0 * dmax),
        (midx + 20.0 * dmax, midy + 20.0 * dmax),
    ];
    let mut pts2: Vec<(f64, f64)> = pts.to_vec();
    pts2.extend_from_slice(&sup);

    let cc = |t: &[usize; 3]| -> Option<(f64, f64, f64)> {
        circumcircle(pts2[t[0]], pts2[t[1]], pts2[t[2]])
    };
    let mut tris: Vec<Tri> = vec![Tri {
        a: n,
        b: n + 1,
        c: n + 2,
        cc: cc(&[n, n + 1, n + 2]),
    }];

    for p in 0..n {
        // the triangles whose circumcircles contain the point
        let mut bad = Vec::new();
        tris.retain_mut(|t| {
            let inside = in_circumcircle(t, &pts2, p);
            if inside {
                bad.push((t.a, t.b, t.c));
            }
            !inside
        });
        // the cavity boundary: the edges that appear exactly once among
        // the bad triangles (the shared edges cancel)
        let mut count: std::collections::HashMap<(usize, usize), usize> =
            std::collections::HashMap::new();
        for &(a, b, c) in &bad {
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let key = if u < v { (u, v) } else { (v, u) };
                *count.entry(key).or_insert(0) += 1;
            }
        }
        let boundary: Vec<(usize, usize)> = count
            .into_iter()
            .filter(|&(_, n)| n == 1)
            .map(|(e, _)| e)
            .collect();
        // re-triangulate: each boundary edge + the new point
        for (u, v) in &boundary {
            let t = [*u, *v, p];
            tris.push(Tri { a: t[0], b: t[1], c: t[2], cc: cc(&t) });
        }
    }

    // the edge set: the triangles without the super-vertices, the
    // deduplicated undirected pairs
    let mut seen = std::collections::HashSet::new();
    let mut pairs = Vec::new();
    for t in &tris {
        if t.a >= n || t.b >= n || t.c >= n {
            continue;
        }
        for (u, v) in [(t.a, t.b), (t.b, t.c), (t.c, t.a)] {
            let key = if u < v { (u, v) } else { (v, u) };
            if seen.insert(key) {
                pairs.push(key);
            }
        }
    }
    DelaunayEdges { pairs }
}
