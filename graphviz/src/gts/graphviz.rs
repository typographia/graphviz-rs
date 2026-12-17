//! Graphviz `lib/neatogen/delaunay.c` wrappers over the GTS port:
//! `tri()`, `delaunay_tri()`, `get_triangles()`, `mkSurface()`,
//! `delaunay_triangulation()` and `UG_graph()`.
use std::collections::BTreeMap;

use super::core::{Gts, SId, TId, VId};
use crate::common::glibc_qsort::glibc_qsort;

fn vertex_idx(g: &Gts, v: VId) -> i32 {
    g.vertices[v].idx
}

fn collinear_fallback(x: &[f64], y: &[f64]) -> Vec<(i32, i32)> {
    let n = x.len();
    if n < 2 {
        return Vec::new();
    }
    let mut vs: Vec<i32> = (0..n as i32).collect();
    let by_y = x[0] == x[1];
    let vals = if by_y { y } else { x };
    glibc_qsort(&mut vs, |a, b| {
        let va = vals[*a as usize];
        let vb = vals[*b as usize];
        if va < vb {
            -1
        } else if va > vb {
            1
        } else {
            0
        }
    });
    let mut out = Vec::with_capacity(n - 1);
    let mut tl = vs[0];
    for &hd in vs.iter().skip(1) {
        out.push((tl, hd));
        tl = hd;
    }
    out
}

/// Graphviz `tri()`: build the Delaunay (optionally constrained) surface.
/// `x`/`y` are separate coordinate arrays (`sepArr != 0` in C).
fn tri(x: &[f64], y: &[f64], segs: &[(usize, usize)]) -> Option<(Gts, SId)> {
    let npt = x.len();
    if npt == 0 {
        return None;
    }
    let mut g = Gts::new();
    let vertices: Vec<VId> = (0..npt)
        .map(|i| g.vertex_new(x[i], y[i], i as i32))
        .collect();

    // Constraint edges are created before the vertices are inserted.
    let mut constraint_edges = Vec::with_capacity(segs.len());
    for &(a, b) in segs {
        // GTS's gts_segment_new() returns NULL for v1 == v2; Graphviz's
        // gts_delaunay_add_constraint(NULL) then ignores the degenerate
        // segment, so skip it here.
        if a == b {
            continue;
        }
        constraint_edges.push(g.edge_new(vertices[a], vertices[b], true));
    }

    // gts_triangle_enclosing() over the prepended GSList (reverse input order).
    let mut xmin = x[npt - 1];
    let mut xmax = xmin;
    let mut ymin = y[npt - 1];
    let mut ymax = ymin;
    for i in (0..npt - 1).rev() {
        let px = x[i];
        let py = y[i];
        if px > xmax {
            xmax = px;
        } else if px < xmin {
            xmin = px;
        }
        if py > ymax {
            ymax = py;
        } else if py < ymin {
            ymin = py;
        }
    }
    let xo = (xmax + xmin) / 2.0;
    let yo = (ymax + ymin) / 2.0;
    let mut r = 100.0 * ((xmax - xo) * (xmax - xo) + (ymax - yo) * (ymax - yo)).sqrt();
    if r == 0.0 {
        r = 100.0;
    }
    const SQRT3: f64 = 1.73205080757;
    let v1 = g.vertex_new(xo + r * SQRT3, yo - r, -1);
    let v2 = g.vertex_new(xo, yo + 2.0 * r, -1);
    let v3 = g.vertex_new(xo - r * SQRT3, yo - r, -1);
    let e1 = g.edge_new(v1, v2, false);
    let e2 = g.edge_new(v2, v3, false);
    let e3 = g.edge_new(v3, v1, false);
    let _enclosing = g.triangle_new(e1, e2, e3);

    let surface = g.surface_new();
    let initial = g.face_new(e1, e2, e3);
    g.surface_add_face(surface, initial);

    for &v4 in &vertices {
        if let Some(v) = g.delaunay_add_vertex(surface, v4, None) {
            if v4 != v {
                g.vertex_replace(v4, v);
            }
        }
    }
    for &c in &constraint_edges {
        g.delaunay_add_constraint(surface, c);
    }

    // Graphviz's destroy(): destroy all segments of each enclosing vertex,
    // then the vertex itself, with floating flags allowing the cascade.
    g.allow_floating_vertices = true;
    g.allow_floating_edges = true;
    g.graphviz_destroy_vertex(v1);
    g.graphviz_destroy_vertex(v2);
    g.graphviz_destroy_vertex(v3);
    g.allow_floating_edges = false;
    g.allow_floating_vertices = false;

    if !constraint_edges.is_empty() {
        g.surface_foreach_face_remove(surface, |g, f| {
            let ([v1, v2, v3], [e1, e2, e3]) = g.triangle_vertices_edges(f, None);
            (g.edges[e1].constraint && g.edges[e1].v1 != v1)
                || (g.edges[e2].constraint && g.edges[e2].v1 != v2)
                || (g.edges[e3].constraint && g.edges[e3].v1 != v3)
        });
    }
    Some((g, surface))
}

/// Graphviz `delaunay_tri()`.
pub(crate) fn delaunay_edges(x: &[f64], y: &[f64]) -> Vec<(i32, i32)> {
    let Some((mut g, surface)) = tri(x, y, &[]) else {
        return collinear_fallback(x, y);
    };
    let edges = g.edges_in_order(surface);
    let mut out: Vec<(i32, i32)> = edges
        .iter()
        .map(|&e| (vertex_idx(&g, g.edges[e].v1), vertex_idx(&g, g.edges[e].v2)))
        .collect();
    if out.is_empty() {
        out = collinear_fallback(x, y);
    }
    g.destroy_surface(surface);
    out
}

/// Graphviz `get_triangles()`: returns triangles as original vertex indices.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn delaunay_triangles(x: &[f64], y: &[f64]) -> Vec<[i32; 3]> {
    let n = x.len();
    if n <= 2 {
        return Vec::new();
    }
    let Some((mut g, surface)) = tri(x, y, &[]) else {
        return Vec::new();
    };
    let faces = g.faces_in_order(surface);
    let mut out = Vec::with_capacity(faces.len());
    for f in faces {
        let [v1, v2, v3] = g.triangle_vertices(f);
        out.push([vertex_idx(&g, v1), vertex_idx(&g, v2), vertex_idx(&g, v3)]);
    }
    g.destroy_surface(surface);
    out
}

/// Graphviz `mkSurface()`: constrained Delaunay faces and neighbour ids.
pub(crate) fn mk_surface(
    x: &[f64],
    y: &[f64],
    segs: &[(usize, usize)],
) -> (Vec<[i32; 3]>, Vec<[i32; 3]>) {
    let Some((mut g, surface)) = tri(x, y, segs) else {
        return (Vec::new(), Vec::new());
    };
    let face_order = g.faces_in_order(surface);
    let mut index: BTreeMap<TId, i32> = BTreeMap::new();
    for (i, &f) in face_order.iter().enumerate() {
        index.insert(f, i as i32);
    }
    let mut faces = Vec::with_capacity(face_order.len());
    let mut neigh = Vec::with_capacity(face_order.len());
    for &f in &face_order {
        let [v1, v2, v3] = g.triangle_vertices(f);
        faces.push([vertex_idx(&g, v1), vertex_idx(&g, v2), vertex_idx(&g, v3)]);
        let mut row = [-1i32; 3];
        let mut n = 0usize;
        for nf in g.face_foreach_neighbor(f, surface) {
            if let Some(&idx) = index.get(&nf) {
                if n < 3 {
                    row[n] = idx;
                    n += 1;
                }
            }
        }
        neigh.push(row);
    }
    g.destroy_surface(surface);
    (faces, neigh)
}

#[cfg(not(target_family = "wasm"))]
fn remove_edge(graph: &mut [Vec<usize>], source: usize, dest: usize) {
    let mut i = 1usize;
    while i < graph[source].len() {
        if graph[source][i] == dest {
            let last = graph[source].pop().unwrap();
            let len = graph[source].len();
            if i < len {
                graph[source][i] = last;
            }
            break;
        }
        i += 1;
    }
}

/// Graphviz `UG_graph()` (using GTS `delaunay_triangulation()` edges).
#[cfg(not(target_family = "wasm"))]
pub(crate) fn ug_graph(x: &[f64], y: &[f64]) -> Vec<Vec<usize>> {
    let n = x.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![vec![0]];
    }
    if n == 2 {
        return vec![vec![0, 1], vec![1, 0]];
    }
    let Some((mut g, surface)) = tri(x, y, &[]) else {
        return (0..n).map(|i| vec![i]).collect();
    };
    let order = g.edges_in_order(surface);
    let mut adj: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
    for &e in &order {
        let a = vertex_idx(&g, g.edges[e].v1);
        let b = vertex_idx(&g, g.edges[e].v2);
        if a >= 0 && b >= 0 && (a as usize) < n && (b as usize) < n {
            adj[a as usize].push(b as usize);
            adj[b as usize].push(a as usize);
        }
    }
    g.destroy_surface(surface);

    // Remove all edges v-u if there is w, neighbor of u or v, that is
    // closer to both u and v than dist(u,v).
    for i in 0..n {
        let (x_i, y_i) = (x[i], y[i]);
        let mut j = 1usize;
        while j < adj[i].len() {
            let neighbor_j = adj[i][j];
            let (x_j, y_j) = (x[neighbor_j], y[neighbor_j]);
            let dist_ij = (x_j - x_i) * (x_j - x_i) + (y_j - y_i) * (y_j - y_i);
            let mut removed = false;
            let mut k = 1usize;
            while k < adj[i].len() && !removed {
                let neighbor_k = adj[i][k];
                let dist_ik = (x[neighbor_k] - x_i) * (x[neighbor_k] - x_i)
                    + (y[neighbor_k] - y_i) * (y[neighbor_k] - y_i);
                if dist_ik < dist_ij {
                    let dist_jk = (x[neighbor_k] - x_j) * (x[neighbor_k] - x_j)
                        + (y[neighbor_k] - y_j) * (y[neighbor_k] - y_j);
                    if dist_jk < dist_ij {
                        let last = adj[i].pop().unwrap();
                        let len_i = adj[i].len();
                        if j < len_i {
                            adj[i][j] = last;
                        }
                        remove_edge(&mut adj, neighbor_j, i);
                        removed = true;
                    }
                }
                k += 1;
            }
            if !removed {
                j += 1;
            }
        }
    }
    adj
}
