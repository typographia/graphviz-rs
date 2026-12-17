//! Source-faithful port of the GTS core used by Graphviz 16.1.3's
//! `lib/neatogen/delaunay.c` (GTS 0.7.6+darcs121130: `object.c`, `point.c`,
//! `vertex.c`, `segment.c`, `edge.c`, `triangle.c`, `face.c`, `surface.c`,
//! `cdt.c` and the 2-D predicates `orient2d`/`incircle`).
//!
//! Object lifetime and intrusive-list ordering mirror GTS exactly:
//! segments/triangles are prepended (`g_slist_prepend`), removal preserves
//! the remaining order (`g_slist_remove`), and destruction cascades through
//! the same `vertex`/`segment`/`edge`/`triangle`/`face`/`surface` paths
//! (including `gts_allow_floating_{vertices,edges,faces}`).
//!
//! GTS stores surface faces in a pointer-keyed GLib `GHashTable`; its
//! iteration order follows heap addresses and is ASLR-dependent (the C
//! reference produces different triangle orders across runs on larger
//! inputs). This port iterates faces deterministically in face-creation
//! order (`OrderedSet<FaceId>`), keeping GTS's algorithm and list semantics
//! deterministic without changing geometry.
use crate::common::ordered::OrderedSet;

use crate::layout::neato::overlap::{incircle_sign, orient_sign};

pub(super) type VId = usize;
pub(super) type EId = usize;
pub(super) type TId = usize;
pub(super) type SId = usize;

pub(super) struct Vertex {
    pub x: f64,
    pub y: f64,
    /// `GVertex.idx` in Graphviz's derived vertex class.
    pub idx: i32,
    /// Head-first GSList of incident segments/edges.
    pub segments: Vec<EId>,
    pub destroyed: bool,
}

pub(super) struct Edge {
    pub v1: VId,
    pub v2: VId,
    /// Head-first GSList of incident triangles (faces and plain triangles).
    pub triangles: Vec<TId>,
    pub destroyed: bool,
    /// `GTS_IS_CONSTRAINT`: true for GtsConstraint edges.
    pub constraint: bool,
}

pub(super) struct Tri {
    pub e1: EId,
    pub e2: EId,
    pub e3: EId,
    /// Head-first GSList of parent surfaces (GtsFace only).
    pub surfaces: Vec<SId>,
    pub destroyed: bool,
    /// GtsFace (derived from GtsTriangle) vs plain GtsTriangle.
    pub is_face: bool,
}

pub(super) struct Surface {
    /// Deterministic stand-in for `GHashTable *faces` (see module docs).
    pub faces: OrderedSet<TId>,
    /// Mirrors `s->keep_faces` guards used by GTS foreach helpers.
    pub keep_faces: bool,
}

fn remove_first<T: PartialEq>(list: &mut Vec<T>, value: &T) {
    if let Some(pos) = list.iter().position(|item| item == value) {
        list.remove(pos);
    }
}

pub(super) struct Gts {
    pub vertices: Vec<Vertex>,
    pub edges: Vec<Edge>,
    pub tris: Vec<Tri>,
    pub surfaces: Vec<Surface>,
    pub allow_floating_vertices: bool,
    pub allow_floating_edges: bool,
    pub allow_floating_faces: bool,
}

impl Gts {
    pub(super) fn new() -> Self {
        Gts {
            vertices: Vec::new(),
            edges: Vec::new(),
            tris: Vec::new(),
            surfaces: Vec::new(),
            allow_floating_vertices: false,
            allow_floating_edges: false,
            allow_floating_faces: false,
        }
    }

    pub(super) fn vertex_new(&mut self, x: f64, y: f64, idx: i32) -> VId {
        let id = self.vertices.len();
        self.vertices.push(Vertex {
            x,
            y,
            idx,
            segments: Vec::new(),
            destroyed: false,
        });
        id
    }

    /// `gts_segment_new` + `gts_edge_new`: prepends the new segment to both
    /// endpoints' segment lists.
    pub(super) fn edge_new(&mut self, v1: VId, v2: VId, constraint: bool) -> EId {
        debug_assert_ne!(v1, v2);
        let id = self.edges.len();
        self.edges.push(Edge {
            v1,
            v2,
            triangles: Vec::new(),
            destroyed: false,
            constraint,
        });
        self.vertices[v1].segments.insert(0, id);
        self.vertices[v2].segments.insert(0, id);
        id
    }

    /// `gts_triangle_set`: stores the edges and prepends the triangle to
    /// each edge's triangle list.
    fn triangle_set(&mut self, t: TId, e1: EId, e2: EId, e3: EId) {
        debug_assert!(e1 != e2 && e1 != e3 && e2 != e3);
        self.tris[t].e1 = e1;
        self.tris[t].e2 = e2;
        self.tris[t].e3 = e3;
        self.edges[e1].triangles.insert(0, t);
        self.edges[e2].triangles.insert(0, t);
        self.edges[e3].triangles.insert(0, t);
    }

    pub(super) fn triangle_new(&mut self, e1: EId, e2: EId, e3: EId) -> TId {
        let t = self.tris.len();
        self.tris.push(Tri {
            e1: 0,
            e2: 0,
            e3: 0,
            surfaces: Vec::new(),
            destroyed: false,
            is_face: false,
        });
        self.triangle_set(t, e1, e2, e3);
        t
    }

    pub(super) fn face_new(&mut self, e1: EId, e2: EId, e3: EId) -> TId {
        let t = self.tris.len();
        self.tris.push(Tri {
            e1: 0,
            e2: 0,
            e3: 0,
            surfaces: Vec::new(),
            destroyed: false,
            is_face: true,
        });
        self.triangle_set(t, e1, e2, e3);
        t
    }

    pub(super) fn surface_new(&mut self) -> SId {
        let id = self.surfaces.len();
        self.surfaces.push(Surface {
            faces: OrderedSet::new(),
            keep_faces: false,
        });
        id
    }

    pub(super) fn surface_add_face(&mut self, s: SId, f: TId) {
        debug_assert!(!self.surfaces[s].keep_faces);
        if self.surfaces[s].faces.insert(f) {
            self.tris[f].surfaces.insert(0, s);
        }
    }

    pub(super) fn surface_remove_face(&mut self, s: SId, f: TId) {
        debug_assert!(!self.surfaces[s].keep_faces);
        self.surfaces[s].faces.remove(&f);
        remove_first(&mut self.tris[f].surfaces, &s);
        if !self.tris[f].destroyed && !self.allow_floating_faces && self.tris[f].surfaces.is_empty()
        {
            self.destroy_tri(f);
        }
    }

    pub(super) fn face_has_parent_surface(&self, f: TId, s: SId) -> bool {
        self.tris[f].surfaces.contains(&s)
    }

    // --- Destruction (GTS object.c + per-class destroy methods) ---

    pub(super) fn destroy_vertex(&mut self, v: VId) {
        self.vertices[v].destroyed = true;
        let segments = self.vertices[v].segments.clone();
        for &e in &segments {
            self.edges[e].destroyed = true;
        }
        for e in segments {
            self.destroy_edge(e);
        }
        debug_assert!(self.vertices[v].segments.is_empty());
    }

    pub(super) fn destroy_edge(&mut self, e: EId) {
        self.edges[e].destroyed = true;
        let triangles = self.edges[e].triangles.clone();
        for t in triangles {
            // The GTS object graph guarantees each listed triangle is still
            // live here; the guard only protects against re-entrant cascades.
            if !self.tris[t].destroyed {
                self.destroy_tri(t);
            } else {
                remove_first(&mut self.edges[e].triangles, &t);
            }
        }
        debug_assert!(self.edges[e].triangles.is_empty());
        let v1 = self.edges[e].v1;
        let v2 = self.edges[e].v2;
        remove_first(&mut self.vertices[v1].segments, &e);
        if !self.vertices[v1].destroyed
            && !self.allow_floating_vertices
            && self.vertices[v1].segments.is_empty()
        {
            self.destroy_vertex(v1);
        }
        remove_first(&mut self.vertices[v2].segments, &e);
        if !self.vertices[v2].destroyed
            && !self.allow_floating_vertices
            && self.vertices[v2].segments.is_empty()
        {
            self.destroy_vertex(v2);
        }
    }

    pub(super) fn destroy_tri(&mut self, t: TId) {
        if self.tris[t].destroyed {
            return;
        }
        self.tris[t].destroyed = true;
        if self.tris[t].is_face {
            // face_destroy: detach from every parent surface.
            let surfaces = self.tris[t].surfaces.clone();
            for s in surfaces {
                self.surface_remove_face(s, t);
            }
        }
        let e1 = self.tris[t].e1;
        let e2 = self.tris[t].e2;
        let e3 = self.tris[t].e3;
        for e in [e1, e2, e3] {
            remove_first(&mut self.edges[e].triangles, &t);
            if !self.edges[e].destroyed
                && !self.allow_floating_edges
                && self.edges[e].triangles.is_empty()
            {
                self.destroy_edge(e);
            }
        }
    }

    pub(super) fn destroy_surface(&mut self, s: SId) {
        // surface_destroy -> gts_surface_foreach_face(destroy_foreach_face)
        self.surfaces[s].keep_faces = true;
        let faces: Vec<TId> = self.surfaces[s].faces.iter().copied_collect();
        for f in faces {
            remove_first(&mut self.tris[f].surfaces, &s);
            if !self.tris[f].destroyed
                && !self.allow_floating_faces
                && self.tris[f].surfaces.is_empty()
            {
                self.destroy_tri(f);
            }
        }
        self.surfaces[s].faces.clear();
        self.surfaces[s].keep_faces = false;
    }

    /// Graphviz's local `destroy(GtsVertex *)` in `delaunay.c` (used for
    /// the enclosing triangle vertices): destroy every incident segment in
    /// list order, then the vertex itself.
    pub(super) fn graphviz_destroy_vertex(&mut self, v: VId) {
        let segments = self.vertices[v].segments.clone();
        for e in segments {
            self.destroy_edge(e);
        }
        debug_assert!(self.vertices[v].segments.is_empty());
        self.destroy_vertex(v);
    }

    // --- Lists / adjacency helpers ---

    pub(super) fn vertex_replace(&mut self, v: VId, with: VId) {
        debug_assert_ne!(v, with);
        let segments = self.vertices[v].segments.clone();
        for e in segments {
            if self.edges[e].v1 != with && self.edges[e].v2 != with {
                self.vertices[with].segments.insert(0, e);
            }
            if self.edges[e].v1 == v {
                self.edges[e].v1 = with;
            }
            if self.edges[e].v2 == v {
                self.edges[e].v2 = with;
            }
        }
        self.vertices[v].segments.clear();
    }

    /// `gts_vertices_are_connected`: first matching segment in `v1`'s list.
    pub(super) fn vertices_are_connected(&self, v1: VId, v2: VId) -> Option<EId> {
        for &e in &self.vertices[v1].segments {
            if self.edges[e].v1 == v2 || self.edges[e].v2 == v2 {
                return Some(e);
            }
        }
        None
    }

    /// `gts_vertex_triangles(v, NULL)`: GSList-prepend accumulation order.
    fn vertex_triangles(&self, v: VId) -> Vec<TId> {
        let mut list: Vec<TId> = Vec::new();
        for &e in &self.vertices[v].segments {
            for &t in &self.edges[e].triangles {
                if !list.contains(&t) {
                    list.insert(0, t);
                }
            }
        }
        list
    }

    // --- Triangle accessors (triangle.c) ---

    /// `gts_triangle_vertices_edges`.  `e` may select the starting edge.
    pub(super) fn triangle_vertices_edges(&self, t: TId, e: Option<EId>) -> ([VId; 3], [EId; 3]) {
        let tri = &self.tris[t];
        let (ee1, ee2, ee3) = match e {
            None => (tri.e1, tri.e2, tri.e3),
            Some(x) if x == tri.e1 => (tri.e1, tri.e2, tri.e3),
            Some(x) if x == tri.e2 => (tri.e2, tri.e3, tri.e1),
            Some(x) if x == tri.e3 => (tri.e3, tri.e1, tri.e2),
            Some(_) => {
                debug_assert!(false, "edge is not part of triangle");
                (tri.e1, tri.e2, tri.e3)
            }
        };
        let a = &self.edges[ee1];
        let b = &self.edges[ee2];
        let (v1, v2, v3) = if a.v2 == b.v1 {
            (a.v1, a.v2, b.v2)
        } else if a.v2 == b.v2 {
            (a.v1, a.v2, b.v1)
        } else if a.v1 == b.v1 {
            (a.v2, a.v1, b.v2)
        } else {
            debug_assert_eq!(a.v1, b.v2);
            (a.v2, a.v1, b.v1)
        };
        ([v1, v2, v3], [ee1, ee2, ee3])
    }

    /// `gts_triangle_vertices`.
    pub(super) fn triangle_vertices(&self, t: TId) -> [VId; 3] {
        let tri = &self.tris[t];
        let a = &self.edges[tri.e1];
        let b = &self.edges[tri.e2];
        if a.v2 == b.v1 {
            [a.v1, a.v2, b.v2]
        } else if a.v2 == b.v2 {
            [a.v1, a.v2, b.v1]
        } else if a.v1 == b.v1 {
            [a.v2, a.v1, b.v2]
        } else {
            [a.v2, a.v1, b.v1]
        }
    }

    /// `gts_triangle_edge_opposite`.
    pub(super) fn triangle_edge_opposite(&self, t: TId, v: VId) -> Option<EId> {
        let tri = &self.tris[t];
        let s1 = &self.edges[tri.e1];
        let s2 = &self.edges[tri.e2];
        if s1.v1 != v && s1.v2 != v {
            if s2.v1 != v && s2.v2 != v {
                return None;
            }
            return Some(tri.e1);
        }
        if s2.v1 != v && s2.v2 != v {
            return Some(tri.e2);
        }
        Some(tri.e3)
    }

    /// `gts_triangle_orientation` (returns the predicate sign).
    pub(super) fn triangle_orientation(&self, t: TId) -> i8 {
        let tri = &self.tris[t];
        let s1 = &self.edges[tri.e1];
        let s2 = &self.edges[tri.e2];
        let (v1, v2, v3) = if s1.v1 == s2.v1 {
            (s1.v1, s2.v2, s1.v2)
        } else if s1.v2 == s2.v2 {
            (s1.v1, s1.v2, s2.v1)
        } else if s1.v1 == s2.v2 {
            (s1.v1, s2.v1, s1.v2)
        } else {
            (s1.v1, s1.v2, s2.v2)
        };
        self.orient_vertices(v1, v2, v3)
    }

    // --- Predicates (point.c calling orient2d/incircle) ---

    fn orient_vertices(&self, a: VId, b: VId, c: VId) -> i8 {
        let pa = &self.vertices[a];
        let pb = &self.vertices[b];
        let pc = &self.vertices[c];
        orient_sign(pa.x, pa.y, pb.x, pb.y, pc.x, pc.y)
    }

    fn orient_o_v_p(&self, o: (f64, f64), b: VId, p: (f64, f64)) -> i8 {
        let pb = &self.vertices[b];
        orient_sign(o.0, o.1, pb.x, pb.y, p.0, p.1)
    }

    fn orient_v_v_p(&self, a: VId, b: VId, p: (f64, f64)) -> i8 {
        let pa = &self.vertices[a];
        let pb = &self.vertices[b];
        orient_sign(pa.x, pa.y, pb.x, pb.y, p.0, p.1)
    }

    /// `gts_point_in_circle(p, p1, p2, p3)` sign.
    fn point_in_circle(&self, p: VId, p1: VId, p2: VId, p3: VId) -> i8 {
        let vp = &self.vertices[p];
        let a = &self.vertices[p1];
        let b = &self.vertices[p2];
        let c = &self.vertices[p3];
        incircle_sign(a.x, a.y, b.x, b.y, c.x, c.y, vp.x, vp.y)
    }

    // --- Surface iteration helpers ---

    pub(super) fn faces_in_order(&self, s: SId) -> Vec<TId> {
        self.surfaces[s].faces.iter().copied_collect()
    }

    /// `gts_face_foreach_neighbor`: faces adjacent across e1, e2, e3, in
    /// each edge's head-first triangle-list order.
    pub(super) fn face_foreach_neighbor(&self, f: TId, s: SId) -> Vec<TId> {
        let tri = &self.tris[f];
        let mut out = Vec::new();
        for e in [tri.e1, tri.e2, tri.e3] {
            for &t in &self.edges[e].triangles {
                if t != f && self.tris[t].is_face && self.face_has_parent_surface(t, s) {
                    out.push(t);
                }
            }
        }
        out
    }

    fn neighbor(&self, f: TId, e: EId, surface: SId) -> Option<TId> {
        for &t in &self.edges[e].triangles {
            if t != f && self.tris[t].is_face && self.face_has_parent_surface(t, surface) {
                return Some(t);
            }
        }
        None
    }

    /// `gts_surface_foreach_edge`: face order, and within each face e1, e2,
    /// e3, emitting each edge on first encounter.
    pub(super) fn edges_in_order(&self, s: SId) -> Vec<EId> {
        let mut seen: OrderedSet<EId> = OrderedSet::new();
        let mut out = Vec::new();
        for f in self.faces_in_order(s) {
            let tri = &self.tris[f];
            for e in [tri.e1, tri.e2, tri.e3] {
                if seen.insert(e) {
                    out.push(e);
                }
            }
        }
        out
    }

    /// `gts_surface_foreach_face_remove`.
    pub(super) fn surface_foreach_face_remove<F>(&mut self, s: SId, mut func: F) -> usize
    where
        F: FnMut(&Gts, TId) -> bool,
    {
        self.surfaces[s].keep_faces = true;
        let faces = self.faces_in_order(s);
        let mut removed = 0usize;
        for f in faces {
            if func(self, f) {
                remove_first(&mut self.tris[f].surfaces, &s);
                if !self.tris[f].destroyed
                    && !self.allow_floating_faces
                    && self.tris[f].surfaces.is_empty()
                {
                    self.destroy_tri(f);
                }
                self.surfaces[s].faces.remove(&f);
                removed += 1;
            }
        }
        self.surfaces[s].keep_faces = false;
        removed
    }

    // --- cdt.c ---

    /// `closest_face`: inspect at most `exp(log(n)/3)` hash entries in
    /// deterministic face order, keeping the closest positively oriented
    /// face measured from the first vertex of edge e1.
    fn closest_face(&self, s: SId, p: (f64, f64)) -> Option<TId> {
        let faces = &self.surfaces[s].faces;
        let nt = faces.len();
        if nt == 0 {
            return None;
        }
        let mut stop = ((nt as f64).ln() / 3.0).exp() as i32;
        let mut dmin = f64::MAX;
        let mut closest = None;
        for &f in faces {
            if self.triangle_orientation(f) > 0 {
                let tri = &self.tris[f];
                let v = self.edges[tri.e1].v1;
                let pv = &self.vertices[v];
                let dx = p.0 - pv.x;
                let dy = p.1 - pv.y;
                let d = dx * dx + dy * dy;
                if d < dmin {
                    dmin = d;
                    closest = Some(f);
                }
            }
            stop -= 1;
            if stop <= 0 {
                break;
            }
        }
        closest
    }

    fn triangle_barycenter(&self, t: TId) -> (f64, f64) {
        // gts_triangle_vertex(t) macro plus e1 endpoints.
        let tri = &self.tris[t];
        let e1 = &self.edges[tri.e1];
        let e2 = &self.edges[tri.e2];
        let v = if e1.v1 == e2.v1 || e1.v2 == e2.v1 {
            e2.v2
        } else {
            e2.v1
        };
        let p = &self.vertices[v];
        let a = &self.vertices[e1.v1];
        let b = &self.vertices[e1.v2];
        ((p.x + a.x + b.x) / 3.0, (p.y + a.y + b.y) / 3.0)
    }

    /// `triangle_next_edge`, returning the crossed edge and `on_summit`.
    fn triangle_next_edge(&self, t: TId, o: (f64, f64), p: (f64, f64)) -> (Option<EId>, bool) {
        let ([v1, v2, v3], [e1, e2, e3]) = self.triangle_vertices_edges(t, None);
        let mut on_summit = false;
        let orient = self.orient_o_v_p(o, v1, p);
        if orient > 0 {
            let orient = self.orient_o_v_p(o, v2, p);
            if orient > 0 {
                if self.orient_v_v_p(v2, v3, p) >= 0 {
                    return (None, on_summit);
                }
                return (Some(e2), on_summit);
            }
            if orient < 0 {
                if self.orient_v_v_p(v1, v2, p) >= 0 {
                    return (None, on_summit);
                }
                return (Some(e1), on_summit);
            }
            if self.orient_v_v_p(v1, v2, p) < 0 {
                on_summit = true;
            }
            return (None, on_summit);
        }
        if orient < 0 {
            let orient = self.orient_o_v_p(o, v3, p);
            if orient > 0 {
                if self.orient_v_v_p(v3, v1, p) >= 0 {
                    return (None, on_summit);
                }
                return (Some(e3), on_summit);
            }
            if orient < 0 {
                if self.orient_v_v_p(v2, v3, p) >= 0 {
                    return (None, on_summit);
                }
                return (Some(e2), on_summit);
            }
            if self.orient_v_v_p(v3, v1, p) < 0 {
                on_summit = true;
            }
            return (None, on_summit);
        }
        if self.orient_v_v_p(v2, v3, p) < 0 {
            return (Some(e2), on_summit);
        }
        if self.orient_v_v_p(v1, v2, p) < 0 {
            on_summit = true;
        }
        (None, on_summit)
    }

    fn point_locate(&self, o: &mut (f64, f64), p: (f64, f64), f: TId, surface: SId) -> Option<TId> {
        let (prev, on_summit) = self.triangle_next_edge(f, *o, p);
        let Some(prev) = prev else {
            if !on_summit {
                return Some(f);
            }
            let tri = &self.tris[f];
            let f1 = self
                .neighbor(f, tri.e1, surface)
                .or_else(|| self.neighbor(f, tri.e2, surface))
                .or_else(|| self.neighbor(f, tri.e3, surface));
            if let Some(f1) = f1 {
                *o = self.triangle_barycenter(f1);
                return self.point_locate(o, p, f1, surface);
            }
            return None;
        };

        let mut prev = prev;
        let mut f = self.neighbor(f, prev, surface);
        let (mut v1, mut v2, mut v3, mut e2, mut e3) = if let Some(f0) = f {
            let ([a, b, c], [_, d, e]) = self.triangle_vertices_edges(f0, Some(prev));
            (a, b, c, d, e)
        } else {
            (0, 0, 0, 0, 0)
        };
        while let Some(fc) = f {
            let orient = self.orient_o_v_p(*o, v3, p);
            if orient < 0 {
                if self.orient_v_v_p(v2, v3, p) >= 0 {
                    return Some(fc);
                }
                f = self.neighbor(fc, e2, surface);
                prev = e2;
                v1 = v3;
            } else if orient > 0 {
                if self.orient_v_v_p(v3, v1, p) >= 0 {
                    return Some(fc);
                }
                f = self.neighbor(fc, e3, surface);
                prev = e3;
                v2 = v3;
            } else {
                if self.orient_v_v_p(v2, v3, p) >= 0 {
                    return Some(fc);
                }
                let f1 = self
                    .neighbor(fc, e2, surface)
                    .or_else(|| self.neighbor(fc, e3, surface));
                if let Some(f1) = f1 {
                    *o = self.triangle_barycenter(f1);
                    return self.point_locate(o, p, f1, surface);
                }
                return None;
            }
            if let Some(fn_) = f {
                let tri = &self.tris[fn_];
                if prev == tri.e1 {
                    e2 = tri.e2;
                    e3 = tri.e3;
                } else if prev == tri.e2 {
                    e2 = tri.e3;
                    e3 = tri.e1;
                } else {
                    e2 = tri.e1;
                    e3 = tri.e2;
                }
                let seg = &self.edges[e2];
                if seg.v1 == v1 || seg.v1 == v2 {
                    v3 = seg.v2;
                } else {
                    v3 = seg.v1;
                }
            }
        }
        None
    }

    fn point_locate_from_guess(
        &self,
        p: (f64, f64),
        surface: SId,
        guess: Option<TId>,
    ) -> Option<TId> {
        let guess = match guess {
            Some(g) => {
                if self.triangle_orientation(g) <= 0 {
                    return None;
                }
                Some(g)
            }
            None => self.closest_face(surface, p),
        };
        let guess = guess?;
        let mut o = self.triangle_barycenter(guess);
        self.point_locate(&mut o, p, guess, surface)
    }

    fn swap_if_in_circle(
        &mut self,
        f1: TId,
        v1: VId,
        v2: VId,
        v3: VId,
        e1: EId,
        e2: EId,
        e3: EId,
        surface: SId,
    ) {
        // @e1 is a constraint: cannot swap.
        if self.edges[e1].constraint {
            return;
        }
        let Some(f2) = self.neighbor(f1, e1, surface) else {
            return;
        };
        let t2 = &self.tris[f2];
        let (e4, e5) = if t2.e1 == e1 {
            (t2.e2, t2.e3)
        } else if t2.e2 == e1 {
            (t2.e3, t2.e1)
        } else {
            (t2.e1, t2.e2)
        };
        let e4_v1 = self.edges[e4].v1;
        let e4_v2 = self.edges[e4].v2;
        let e1_v1 = self.edges[e1].v1;
        let e1_v2 = self.edges[e1].v2;
        let v4 = if e4_v1 == e1_v1 || e4_v1 == e1_v2 {
            e4_v2
        } else {
            e4_v1
        };
        if self.point_in_circle(v4, v1, v2, v3) <= 0 {
            return;
        }
        let en = match self.vertices_are_connected(v3, v4) {
            Some(e) => e,
            None => self.edge_new(v3, v4, false),
        };
        let f3 = self.face_new(en, e5, e2);
        let f4 = self.face_new(en, e3, e4);
        self.surface_remove_face(surface, f1);
        self.surface_remove_face(surface, f2);
        self.surface_add_face(surface, f3);
        self.surface_add_face(surface, f4);
        self.swap_if_in_circle(f3, v4, v2, v3, e5, e2, en, surface);
        self.swap_if_in_circle(f4, v1, v4, v3, e4, en, e3, surface);
    }

    fn delaunay_add_vertex_to_face(&mut self, surface: SId, v: VId, f: TId) -> Option<VId> {
        let ([v1, v2, v3], [e1, e2, e3]) = self.triangle_vertices_edges(f, None);
        if v == v1 || v == v2 || v == v3 {
            return None;
        }
        let (vx, vy) = (self.vertices[v].x, self.vertices[v].y);
        for existing in [v1, v2, v3] {
            if vx == self.vertices[existing].x && vy == self.vertices[existing].y {
                return Some(existing);
            }
        }
        let e4 = match self.vertices_are_connected(v, v1) {
            Some(e) => e,
            None => self.edge_new(v, v1, false),
        };
        let e5 = match self.vertices_are_connected(v, v2) {
            Some(e) => e,
            None => self.edge_new(v, v2, false),
        };
        let e6 = match self.vertices_are_connected(v, v3) {
            Some(e) => e,
            None => self.edge_new(v, v3, false),
        };
        let nf0 = self.face_new(e4, e1, e5);
        let nf1 = self.face_new(e5, e2, e6);
        let nf2 = self.face_new(e6, e3, e4);
        self.surface_remove_face(surface, f);
        self.surface_add_face(surface, nf0);
        self.surface_add_face(surface, nf1);
        self.surface_add_face(surface, nf2);
        self.swap_if_in_circle(nf0, v1, v2, v, e1, e5, e4, surface);
        self.swap_if_in_circle(nf1, v2, v3, v, e2, e6, e5, surface);
        self.swap_if_in_circle(nf2, v3, v1, v, e3, e4, e6, surface);
        None
    }

    /// `gts_delaunay_add_vertex`.  Returns `None` on success, `Some(v)` if
    /// the point lies outside the hull, or `Some(existing)` for duplicates.
    pub(super) fn delaunay_add_vertex(
        &mut self,
        surface: SId,
        v: VId,
        guess: Option<TId>,
    ) -> Option<VId> {
        let p = (self.vertices[v].x, self.vertices[v].y);
        let Some(f) = self.point_locate_from_guess(p, surface, guess) else {
            return Some(v);
        };
        self.delaunay_add_vertex_to_face(surface, v, f)
    }

    fn polygon_in_circle(&self, poly: &[EId], p1: VId, p2: VId, p3: VId) -> bool {
        let mut v1: Option<VId> = None;
        let mut v2: Option<VId> = None;
        for &s in poly {
            let a = self.edges[s].v1;
            if Some(a) != v1
                && Some(a) != v2
                && a != p1
                && a != p2
                && a != p3
                && self.point_in_circle(a, p1, p2, p3) > 0
            {
                return true;
            }
            let b = self.edges[s].v2;
            if Some(b) != v1
                && Some(b) != v2
                && b != p1
                && b != p2
                && b != p3
                && self.point_in_circle(b, p1, p2, p3) > 0
            {
                return true;
            }
            v1 = Some(a);
            v2 = Some(b);
        }
        false
    }

    fn triangulate_polygon(&mut self, poly: &[EId], surface: SId, _ref: Option<TId>) {
        if poly.len() <= 1 {
            return;
        }
        let s_edge = poly[0];
        let s1_edge = poly[1];
        let (s_v1, s_v2) = (self.edges[s_edge].v1, self.edges[s_edge].v2);
        let (s1_v1, s1_v2) = (self.edges[s1_edge].v1, self.edges[s1_edge].v2);
        let (v1, v2) = if s_v1 == s1_v1 || s_v1 == s1_v2 {
            (s_v2, s_v1)
        } else {
            debug_assert!(s_v2 == s1_v1 || s_v2 == s1_v2);
            (s_v1, s_v2)
        };
        let mut i_idx = 1usize;
        let mut v3 = v2;
        let mut found = false;
        while i_idx < poly.len() && !found {
            let e = poly[i_idx];
            let (a, b) = (self.edges[e].v1, self.edges[e].v2);
            if a == v3 {
                v3 = b;
            } else {
                debug_assert_eq!(b, v3);
                v3 = a;
            }
            if v3 != v1
                && self.orient_vertices(v1, v2, v3) >= 0
                && !self.polygon_in_circle(&poly, v1, v2, v3)
            {
                found = true;
            } else {
                i_idx += 1;
            }
        }
        if !found {
            return;
        }
        let e1 = match self.vertices_are_connected(v2, v3) {
            Some(e) => e,
            None => self.edge_new(v2, v3, false),
        };
        let e2 = match self.vertices_are_connected(v3, v1) {
            Some(e) => e,
            None => self.edge_new(v3, v1, false),
        };
        let f = self.face_new(s_edge, e1, e2);
        self.surface_add_face(surface, f);

        let old_tail = &poly[i_idx + 1..];
        let poly2 = if !old_tail.is_empty() && e2 != old_tail[0] {
            let mut p = Vec::with_capacity(old_tail.len() + 1);
            p.push(e2);
            p.extend_from_slice(old_tail);
            p
        } else {
            old_tail.to_vec()
        };
        let mut poly1 = poly[1..=i_idx].to_vec();
        if e1 != poly[i_idx] {
            poly1.push(e1);
        }
        self.triangulate_polygon(&poly1, surface, _ref);
        self.triangulate_polygon(&poly2, surface, _ref);
    }

    fn remove_triangles(&mut self, e: EId, surface: SId) {
        let triangles = self.edges[e].triangles.clone();
        for t in triangles {
            if self.tris[t].is_face && self.face_has_parent_surface(t, surface) {
                self.surface_remove_face(surface, t);
            }
        }
    }

    fn next_cut(
        &mut self,
        s: EId,
        current_e: EId,
        next_face: TId,
        edge: EId,
        edge1: EId,
        surface: SId,
        left: &mut Vec<EId>,
        right: &mut Vec<EId>,
        constraint: &mut Vec<EId>,
        list: bool,
    ) -> Vec<EId> {
        let next = self.neighbor(next_face, edge, surface);
        self.remove_triangles(current_e, surface);
        if constraint.is_empty() && self.edges[current_e].triangles.is_empty() {
            self.destroy_edge(current_e);
        }
        debug_assert!(next.is_some());
        let Some(next) = next else {
            return std::mem::take(constraint);
        };
        if list {
            left.insert(0, edge1);
        } else {
            right.insert(0, edge1);
        }
        let rest = self.remove_intersected_edge(s, edge, next, surface, left, right);
        let mut out = std::mem::take(constraint);
        out.extend(rest);
        out
    }

    fn remove_intersected_edge(
        &mut self,
        s: EId,
        e_in: EId,
        f: TId,
        surface: SId,
        left: &mut Vec<EId>,
        right: &mut Vec<EId>,
    ) -> Vec<EId> {
        let mut constraint = Vec::new();
        if self.edges[e_in].constraint {
            constraint.push(e_in);
        }
        let ([v1, v2, v3], [e, e1, e2]) = self.triangle_vertices_edges(f, Some(e_in));
        let s_v2 = self.edges[s].v2;
        let o1 = self.orient_vertices(v2, v3, s_v2);
        let o2 = self.orient_vertices(v3, v1, s_v2);
        if o1 == 0 {
            debug_assert_eq!(o2, 0);
            self.remove_triangles(e, surface);
            if constraint.is_empty() && self.edges[e].triangles.is_empty() {
                self.destroy_edge(e);
            }
            left.insert(0, e2);
            right.insert(0, e1);
        } else if o1 > 0 {
            debug_assert!(o2 <= 0);
            return self.next_cut(
                s,
                e,
                f,
                e2,
                e1,
                surface,
                left,
                right,
                &mut constraint,
                false,
            );
        } else if o2 >= 0 {
            return self.next_cut(s, e, f, e1, e2, surface, left, right, &mut constraint, true);
        } else {
            let s_v1 = self.edges[s].v1;
            let o3 = self.orient_vertices(s_v1, s_v2, v3);
            if o3 > 0 {
                return self.next_cut(s, e, f, e1, e2, surface, left, right, &mut constraint, true);
            }
            return self.next_cut(
                s,
                e,
                f,
                e2,
                e1,
                surface,
                left,
                right,
                &mut constraint,
                false,
            );
        }
        constraint
    }

    fn remove_intersected_vertex(
        &mut self,
        s: EId,
        v: VId,
        surface: SId,
        left: &mut Vec<EId>,
        right: &mut Vec<EId>,
        ref_face: &mut Option<TId>,
    ) -> Vec<EId> {
        let triangles = self.vertex_triangles(v);
        for t in triangles {
            if !self.tris[t].is_face || !self.face_has_parent_surface(t, surface) {
                continue;
            }
            let [v1, mut v2, mut v3] = self.triangle_vertices(t);
            if v == v2 {
                v2 = v3;
                v3 = v1;
            } else if v == v3 {
                v3 = v2;
                v2 = v1;
            } else {
                debug_assert_eq!(v, v1);
            }
            let s_v2 = self.edges[s].v2;
            let o1 = self.orient_vertices(v, v2, s_v2);
            let o2 = self.orient_vertices(v3, v, s_v2);
            if o1 >= 0 && o2 >= 0 {
                let o3 = self.orient_vertices(v2, v3, s_v2);
                let e_opp = self
                    .triangle_edge_opposite(t, v)
                    .expect("vertex belongs to triangle");
                let next = self.neighbor(t, e_opp, surface);
                *ref_face = Some(t);
                let (_, [oe1, oe2, oe3]) = self.triangle_vertices_edges(t, Some(e_opp));
                let (_, e2, e1) = (oe1, oe2, oe3);
                if o3 >= 0 {
                    return Vec::new();
                }
                self.allow_floating_faces = true;
                self.surface_remove_face(surface, t);
                self.allow_floating_faces = false;
                left.insert(0, e2);
                right.insert(0, e1);
                if let Some(next) = next {
                    return self.remove_intersected_edge(s, e_opp, next, surface, left, right);
                }
                return Vec::new();
            }
        }
        Vec::new()
    }

    /// `gts_delaunay_add_constraint` (returned conflicting-constraint list
    /// is not used by Graphviz, but the side effects are ported exactly).
    pub(super) fn delaunay_add_constraint(&mut self, surface: SId, c: EId) {
        let v1 = self.edges[c].v1;
        let mut left = Vec::new();
        let mut right = Vec::new();
        let mut ref_face: Option<TId> = None;
        self.allow_floating_edges = true;
        let _constraints =
            self.remove_intersected_vertex(c, v1, surface, &mut left, &mut right, &mut ref_face);
        self.allow_floating_edges = false;
        let mut poly_right = Vec::with_capacity(right.len() + 1);
        poly_right.push(c);
        poly_right.extend(right.into_iter().rev());
        self.triangulate_polygon(&poly_right, surface, ref_face);
        let mut poly_left = Vec::with_capacity(left.len() + 1);
        poly_left.push(c);
        poly_left.extend(left);
        self.triangulate_polygon(&poly_left, surface, ref_face);
        if let Some(rf) = ref_face {
            if self.tris[rf].surfaces.is_empty() {
                self.allow_floating_edges = true;
                self.destroy_tri(rf);
                self.allow_floating_edges = false;
            }
        }
    }
}
use crate::common::iter::IteratorExt as _;
