#![cfg_attr(
    not(all(feature = "layout-neato", feature = "tool-gvmap")),
    allow(dead_code, unused_imports)
)]
//! Pure-Rust port of the GTS triangulation core and Graphviz's GTS-backed
//! Delaunay wrappers (`lib/neatogen/delaunay.c`).
//!
//! Ported from GTS 0.7.6+darcs121130 (`gts_0.7.6+darcs121130.orig.tar.gz`,
//! Copyright (C) 1999 Stephane Popinet, LGPL-2.1-or-later).
mod core;
mod graphviz;

#[cfg(not(target_family = "wasm"))]
pub(crate) use graphviz::delaunay_triangles;
pub(crate) use graphviz::{delaunay_edges, mk_surface, ug_graph};

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use crate::common::iter::IteratorExt as _;

    use super::*;

    fn canon(a: i32, b: i32, c: i32) -> [i32; 3] {
        let m = a.min(b).min(c);
        if m == a {
            [a, b, c]
        } else if m == b {
            [b, c, a]
        } else {
            [c, a, b]
        }
    }

    #[test]
    fn unconstrained_triangulation_matches_gts() {
        let xs = [0.0, 3.0, 4.0, 1.0, -1.0, 2.0];
        let ys = [0.0, 0.0, 2.0, 3.0, 2.0, 1.0];
        let mut tris: Vec<[i32; 3]> = delaunay_triangles(&xs, &ys)
            .into_iter()
            .map_collect(|t| canon(t[0], t[1], t[2]));
        crate::common::sort::sort(&mut tris);
        assert_eq!(
            tris,
            vec![[0, 1, 5], [0, 3, 4], [0, 5, 3], [1, 2, 5], [2, 3, 5]]
        );
        let mut edges: Vec<(i32, i32)> = delaunay_edges(&xs, &ys)
            .into_iter()
            .map_collect(|(a, b)| if a < b { (a, b) } else { (b, a) });
        crate::common::sort::sort(&mut edges);
        assert_eq!(
            edges,
            vec![
                (0, 1),
                (0, 3),
                (0, 4),
                (0, 5),
                (1, 2),
                (1, 5),
                (2, 3),
                (2, 5),
                (3, 4),
                (3, 5),
            ]
        );
    }

    #[test]
    fn constrained_hole_surface_matches_gts() {
        let xs = [0.0, 10.0, 10.0, 0.0, 3.0, 7.0, 7.0, 3.0];
        let ys = [0.0, 0.0, 10.0, 10.0, 3.0, 3.0, 7.0, 7.0];
        let segs = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
        ];
        let (faces, neigh) = mk_surface(&xs, &ys, &segs);
        let ct: Vec<[i32; 3]> = faces.iter().map_collect(|t| canon(t[0], t[1], t[2]));
        let mut rows: Vec<([i32; 3], Vec<[i32; 3]>)> = Vec::new();
        for (i, face) in ct.iter().enumerate() {
            let mut ns: Vec<[i32; 3]> = neigh[i]
                .iter()
                .filter(|&&j| j >= 0)
                .map_collect(|&j| ct[j as usize]);
            crate::common::sort::sort(&mut ns);
            rows.push((*face, ns));
        }
        rows.sort();
        assert_eq!(
            rows,
            vec![
                ([0, 1, 4], vec![[0, 4, 3]]),
                ([0, 4, 3], vec![[0, 1, 4]]),
                ([1, 2, 5], vec![]),
                ([2, 3, 6], vec![]),
                ([4, 5, 6], vec![[4, 6, 7]]),
                ([4, 6, 7], vec![[4, 5, 6]]),
            ]
        );
    }

    #[test]
    fn collinear_fallback_sorts_like_graphviz() {
        let xs = [4.0, 1.0, 3.0, 0.0, 2.0];
        let ys = [0.0; 5];
        assert_eq!(
            delaunay_edges(&xs, &ys),
            vec![(3, 1), (1, 4), (4, 2), (2, 0)]
        );
    }
}
