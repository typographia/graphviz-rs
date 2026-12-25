//! ELK 0.12.0 SPOrE overlap removal and compaction engines.
//!
//! Faithful port of the reference ELK provider structure: Delaunay
//! triangulation, spanning tree construction with selectable cost functions,
//! scanline overlap detection, tree-based growth and depth-first compaction.
#![cfg_attr(not(feature = "layout-elk-pack"), allow(dead_code, unused_imports))]
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::neato::elk_common::{
    self, Mulberry32, Rect, V2, edge_attr_f64, fail, node_sizes_pt, opt_bool, opt_enum,
    opt_f64_min, opt_i64, opt_i64_min, padding, supply_routes,
};

const ANCHOR: &str = "layout/elk-spore";
const FUZZINESS: f64 = 0.0001;
const DOUBLE_EPSILON: f64 = 0.00001;
const SUPER_WIGGLE_ROOM: f64 = 50.0;

fn fuzzy_compare(a: f64, b: f64, tol: f64) -> std::cmp::Ordering {
    if a == b || (a - b).abs() <= tol || (a.is_nan() && b.is_nan()) {
        return std::cmp::Ordering::Equal;
    }
    if a < b {
        std::cmp::Ordering::Less
    } else {
        std::cmp::Ordering::Greater
    }
}

fn java_double_compare(a: f64, b: f64) -> std::cmp::Ordering {
    if a < b {
        std::cmp::Ordering::Less
    } else if a > b {
        std::cmp::Ordering::Greater
    } else if a.is_nan() && b.is_nan() {
        std::cmp::Ordering::Equal
    } else if a.is_nan() {
        std::cmp::Ordering::Greater
    } else if b.is_nan() {
        std::cmp::Ordering::Less
    } else {
        let ab = a.to_bits();
        let bb = b.to_bits();
        if ab == bb {
            std::cmp::Ordering::Equal
        } else if (ab >> 63) != 0 {
            std::cmp::Ordering::Less
        } else if (bb >> 63) == 0 {
            std::cmp::Ordering::Greater
        } else {
            // one positive one negative
            if (ab >> 63) == 0 {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Less
            }
        }
    }
}

struct SporeNode {
    original_point: V2,
    vertex: V2,
    rect: Rect,
}

impl SporeNode {
    fn translate(&mut self, offset: V2) {
        self.vertex = self.vertex.add(offset);
        self.rect = self.rect.move_by(offset);
    }
    fn set_center_position(&mut self, position: V2) {
        self.translate(position.sub(self.vertex));
    }
    fn underlap(&self, other: &SporeNode) -> f64 {
        let hcd = (self.rect.center().x - other.rect.center().x).abs();
        let vcd = (self.rect.center().y - other.rect.center().y).abs();
        let h_scale = if hcd > self.rect.width / 2.0 + other.rect.width / 2.0 {
            let horizontal_underlap = (self.rect.x - (other.rect.x + other.rect.width))
                .abs()
                .min((self.rect.x + self.rect.width - other.rect.x).abs());
            1.0 - horizontal_underlap / hcd
        } else {
            1.0
        };
        let v_scale = if vcd > self.rect.height / 2.0 + other.rect.height / 2.0 {
            let vertical_underlap = (self.rect.y - (other.rect.y + other.rect.height))
                .abs()
                .min((self.rect.y + self.rect.height - other.rect.y).abs());
            1.0 - vertical_underlap / vcd
        } else {
            1.0
        };
        let scale = h_scale.min(v_scale);
        let distance = spore_vector_length(V2::new(hcd, vcd));
        (1.0 - scale) * distance
    }
    fn touches(&self, other: &SporeNode) -> bool {
        fuzzy_compare(self.rect.x, other.rect.x + other.rect.width, FUZZINESS)
            != std::cmp::Ordering::Greater
            && fuzzy_compare(other.rect.x, self.rect.x + self.rect.width, FUZZINESS)
                != std::cmp::Ordering::Greater
            && fuzzy_compare(self.rect.y, other.rect.y + other.rect.height, FUZZINESS)
                != std::cmp::Ordering::Greater
            && fuzzy_compare(other.rect.y, self.rect.y + self.rect.height, FUZZINESS)
                != std::cmp::Ordering::Greater
    }
}

fn spore_vector_length(v: V2) -> f64 {
    let xs = v.x * v.x;
    let ys = v.y * v.y;
    (xs + ys).sqrt()
}

fn spore_scale_to_length(mut v: V2, target: f64) -> V2 {
    let len = spore_vector_length(v);
    if len > 0.0 {
        v.x /= len;
        v.y /= len;
    }
    v.x *= target;
    v.y *= target;
    v
}

fn segment_intersection(p: V2, r: V2, q: V2, s: V2) -> Option<V2> {
    let pq = q.sub(p);
    let pq_cross_r = pq.cross(r);
    let r_cross_s = r.cross(s);
    let t = pq.cross(s) / r_cross_s;
    let u = pq_cross_r / r_cross_s;
    if r_cross_s == 0.0 {
        if pq_cross_r != 0.0 {
            return None;
        }
        let center = q.add(s.scale(0.5));
        let d1 = p.dist(center);
        let d2 = p.add(r).dist(center);
        let length = s.len() * 0.5;
        if d1 < d2 && d1 <= length {
            return Some(p);
        }
        if d2 <= length {
            return Some(p.add(r));
        }
        return None;
    }
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        return Some(p.add(r.scale(t)));
    }
    None
}

fn fuzzy_point_equal(a: V2, b: V2) -> bool {
    (a.x - b.x).abs() <= 0.05 && (a.y - b.y).abs() <= 0.05
}

fn trace_rays(a1: V2, a2: V2, b1: V2, b2: V2, direction: V2) -> f64 {
    let mut result = f64::INFINITY;
    let edge_case = match segment_intersection(a1, a2.sub(a1), b1.add(direction), b2.sub(b1)) {
        Some(p) => !fuzzy_point_equal(p, a1) && !fuzzy_point_equal(p, a2),
        None => false,
    };
    let mut endpoint_hit = false;
    if let Some(intersection) = segment_intersection(a1, a2.sub(a1), b1, direction)
        && (fuzzy_point_equal(intersection, a1) == fuzzy_point_equal(intersection, a2) || edge_case)
    {
        result = result.min(intersection.sub(b1).len());
    } else if segment_intersection(a1, a2.sub(a1), b1, direction).is_some() {
        endpoint_hit = true;
    }
    if let Some(intersection) = segment_intersection(a1, a2.sub(a1), b2, direction)
        && (endpoint_hit
            || fuzzy_point_equal(intersection, a1) == fuzzy_point_equal(intersection, a2)
            || edge_case)
    {
        result = result.min(intersection.sub(b2).len());
    }
    result
}

fn segment_distance(a1: V2, a2: V2, b1: V2, b2: V2, direction: V2) -> f64 {
    trace_rays(a1, a2, b1, b2, direction).min(trace_rays(b1, b2, a1, a2, direction.neg()))
}

fn rect_edges(rect: Rect) -> [(V2, V2); 4] {
    let tl = rect.position();
    let tr = V2::new(rect.x + rect.width, rect.y);
    let bl = V2::new(rect.x, rect.y + rect.height);
    let br = V2::new(rect.x + rect.width, rect.y + rect.height);
    [(tl, tr), (tl, bl), (br, tr), (br, bl)]
}

fn node_distance(a: &SporeNode, b: &SporeNode, direction: V2) -> f64 {
    let mut result = f64::INFINITY;
    for (a1, a2) in rect_edges(a.rect) {
        for (b1, b2) in rect_edges(b.rect) {
            result = result.min(segment_distance(a1, a2, b1, b2, direction));
        }
    }
    result
}

fn spore_overlap(first: Rect, second: Rect) -> f64 {
    let horizontal_overlap = (first.x - (second.x + second.width))
        .abs()
        .min((first.x + first.width - second.x).abs());
    let vertical_overlap = (first.y - (second.y + second.height))
        .abs()
        .min((first.y + first.height - second.y).abs());
    let hcd = (first.center().x - second.center().x).abs();
    if hcd > first.width / 2.0 + second.width / 2.0 {
        return 1.0;
    }
    let vcd = (first.center().y - second.center().y).abs();
    if vcd > first.height / 2.0 + second.height / 2.0 {
        return 1.0;
    }
    if hcd == 0.0 && vcd == 0.0 {
        return 0.0;
    }
    if hcd == 0.0 {
        return vertical_overlap / vcd + 1.0;
    }
    if vcd == 0.0 {
        return horizontal_overlap / hcd + 1.0;
    }
    (horizontal_overlap / hcd).min(vertical_overlap / vcd) + 1.0
}

fn shortest_distance(first: Rect, second: Rect) -> f64 {
    let right = second.x - (first.x + first.width);
    let left = first.x - (second.x + second.width);
    let top = first.y - (second.y + second.height);
    let bottom = second.y - (first.y + first.height);
    let horizontal = left.max(right);
    let vertical = top.max(bottom);
    let h_positive = fuzzy_compare(horizontal, 0.0, DOUBLE_EPSILON) != std::cmp::Ordering::Less;
    let v_positive = fuzzy_compare(vertical, 0.0, DOUBLE_EPSILON) != std::cmp::Ordering::Less;
    if h_positive != v_positive {
        return vertical.max(horizontal);
    }
    if fuzzy_compare(horizontal, 0.0, DOUBLE_EPSILON) == std::cmp::Ordering::Greater {
        return vertical.hypot(horizontal);
    }
    -(vertical.hypot(horizontal))
}

struct Tri {
    a: usize,
    b: usize,
    c: usize,
    edges: [(usize, usize); 3],
    center: V2,
}

fn new_triangle(a: usize, b: usize, c: usize, pts: &[V2]) -> Tri {
    let pa = pts[a];
    let pb = pts[b];
    let pc = pts[c];
    let ab = pb.sub(pa);
    let ac = pc.sub(pa);
    let bc = pc.sub(pb);
    let e = ab.x * (pa.x + pb.x) + ab.y * (pa.y + pb.y);
    let f = ac.x * (pa.x + pc.x) + ac.y * (pa.y + pc.y);
    let g = 2.0 * (ab.x * bc.y - ab.y * bc.x);
    let center = V2::new((ac.y * e - ab.y * f) / g, (ab.x * f - ac.x * e) / g);
    Tri {
        a,
        b,
        c,
        edges: [(a, b), (b, c), (c, a)],
        center,
    }
}

fn same_edge(e: (usize, usize), f: (usize, usize)) -> bool {
    (e.0 == f.0 && e.1 == f.1) || (e.0 == f.1 && e.1 == f.0)
}

impl Tri {
    fn contains_vertex(&self, v: usize) -> bool {
        self.a == v || self.b == v || self.c == v
    }
    fn contains_edge(&self, edge: (usize, usize)) -> bool {
        self.edges.iter().any(|&e| same_edge(e, edge))
    }
    fn in_circumcircle(&self, candidate: usize, pts: &[V2]) -> bool {
        let dc = self.center.dist(pts[candidate]);
        let da = self.center.dist(pts[self.a]);
        fuzzy_compare(dc, da, FUZZINESS) == std::cmp::Ordering::Less
    }
}

fn add_undirected_edge(edges: &mut Vec<(usize, usize)>, edge: (usize, usize)) {
    if !edges.iter().any(|&e| same_edge(e, edge)) {
        edges.push(edge);
    }
}

fn triangulate(points: &[V2]) -> Vec<(usize, usize)> {
    let m = points.len();
    let mut top_left = V2::new(f64::INFINITY, f64::INFINITY);
    let mut bottom_right = V2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in points {
        top_left.x = top_left.x.min(p.x);
        top_left.y = top_left.y.min(p.y);
        bottom_right.x = bottom_right.x.max(p.x);
        bottom_right.y = bottom_right.y.max(p.y);
    }
    let size = bottom_right.sub(top_left);
    let sa = V2::new(
        top_left.x - SUPER_WIGGLE_ROOM,
        top_left.y - size.x - SUPER_WIGGLE_ROOM,
    );
    let sb = V2::new(
        top_left.x - SUPER_WIGGLE_ROOM,
        bottom_right.y + size.x + SUPER_WIGGLE_ROOM,
    );
    let sc = V2::new(
        bottom_right.x + size.y / 2.0 + SUPER_WIGGLE_ROOM,
        top_left.y + size.y / 2.0,
    );
    let sa_id = m;
    let sb_id = m + 1;
    let sc_id = m + 2;
    let mut pts = points.to_vec();
    pts.push(sa);
    pts.push(sb);
    pts.push(sc);
    let super_tri = new_triangle(sa_id, sb_id, sc_id, &pts);
    let mut triangles: Vec<Tri> = vec![new_triangle(sa_id, sb_id, sc_id, &pts)];
    for added in 0..m {
        let mut invalid: Vec<usize> = Vec::new();
        for (ti, cand) in triangles.iter().enumerate() {
            if cand.in_circumcircle(added, &pts) {
                invalid.push(ti);
            }
        }
        let mut boundary: Vec<(usize, usize)> = Vec::new();
        for &ii in &invalid {
            let cand = &triangles[ii];
            for &edge in &cand.edges {
                let mut on_boundary = true;
                for &oi in &invalid {
                    if oi != ii && triangles[oi].contains_edge(edge) {
                        on_boundary = false;
                        break;
                    }
                }
                if on_boundary {
                    boundary.push(edge);
                }
            }
        }
        let mut remaining: Vec<Tri> = Vec::new();
        for (ti, cand) in triangles.into_iter().enumerate() {
            if !invalid.contains(&ti) {
                remaining.push(cand);
            }
        }
        triangles = remaining;
        for edge in boundary {
            let cand = new_triangle(added, edge.0, edge.1, &pts);
            let equal = triangles.iter().any(|t| {
                t.contains_vertex(cand.a) && t.contains_vertex(cand.b) && t.contains_vertex(cand.c)
            });
            if !equal {
                triangles.push(cand);
            }
        }
    }
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for cand in &triangles {
        for &edge in &cand.edges {
            add_undirected_edge(&mut edges, edge);
        }
    }
    edges
        .into_iter()
        .filter(|&(u, v)| !super_tri.contains_vertex(u) && !super_tri.contains_vertex(v))
        .collect()
}

#[derive(Clone)]
struct NetEdge {
    u: usize,
    v: usize,
}

fn scanline_overlaps(nodes: &[SporeNode]) -> Vec<NetEdge> {
    #[derive(Clone, Copy)]
    struct Timestamp {
        node: usize,
        low: bool,
        idx: usize,
    }
    let mut tss = Vec::with_capacity(nodes.len() * 2);
    for (i, _) in nodes.iter().enumerate() {
        tss.push(Timestamp {
            node: i,
            low: true,
            idx: 0,
        });
        tss.push(Timestamp {
            node: i,
            low: false,
            idx: 0,
        });
    }
    for (i, t) in tss.iter_mut().enumerate() {
        t.idx = i;
    }
    tss.sort_by(|a, b| {
        let ya = nodes[a.node].rect.y
            + if a.low {
                0.0
            } else {
                nodes[a.node].rect.height
            };
        let yb = nodes[b.node].rect.y
            + if b.low {
                0.0
            } else {
                nodes[b.node].rect.height
            };
        let c = java_double_compare(ya, yb);
        if c != std::cmp::Ordering::Equal {
            return c;
        }
        // ending border before beginning border
        let ka = if a.low { 1 } else { 0 };
        let kb = if b.low { 1 } else { 0 };
        ka.cmp(&kb).then_with(|| a.idx.cmp(&b.idx))
    });
    let compare_nodes = |a: usize, b: usize| -> std::cmp::Ordering {
        let c = java_double_compare(nodes[a].rect.x, nodes[b].rect.x);
        if c != std::cmp::Ordering::Equal {
            return c;
        }
        let c = java_double_compare(nodes[a].original_point.x, nodes[b].original_point.x);
        if c != std::cmp::Ordering::Equal {
            return c;
        }
        java_double_compare(nodes[a].original_point.y, nodes[b].original_point.y)
    };
    let mut active: Vec<usize> = Vec::new();
    let mut edges: Vec<NetEdge> = Vec::new();
    for event in tss {
        if !event.low {
            if let Some(pos) = active.iter().position(|&n| n == event.node) {
                active.remove(pos);
            }
            continue;
        }
        let insert = active
            .iter()
            .position(|&a| compare_nodes(a, event.node) != std::cmp::Ordering::Less)
            .unwrap_or(active.len());
        active.insert(insert, event.node);
        let mut overlaps_found = false;
        for &other in &active {
            let first = &nodes[event.node];
            let second = &nodes[other];
            let overlaps = event.node != other
                && fuzzy_compare(first.rect.x, second.rect.x + second.rect.width, FUZZINESS)
                    == std::cmp::Ordering::Less
                && fuzzy_compare(second.rect.x, first.rect.x + first.rect.width, FUZZINESS)
                    == std::cmp::Ordering::Less;
            if overlaps {
                let edge = NetEdge {
                    u: event.node,
                    v: other,
                };
                if !edges
                    .iter()
                    .any(|e| same_edge((e.u, e.v), (edge.u, edge.v)))
                {
                    edges.push(edge);
                }
                overlaps_found = true;
            } else if overlaps_found {
                break;
            }
        }
    }
    edges
}

#[derive(Clone)]
struct TreeRec {
    node: usize,
    children: Vec<usize>,
}

#[derive(Clone, Copy)]
enum TreeCostKind {
    CenterDistance,
    CircleUnderlap,
    RectangleUnderlap,
    InvertedOverlap,
    MinimumRootDistance,
}

struct SporeGraph {
    vertices: Vec<SporeNode>,
    edges: Vec<NetEdge>,
    tree: Vec<TreeRec>,
    root_id: usize,
    preferred_root: usize,
    tree_construction: String,
    cost: TreeCostKind,
    orthogonal: bool,
}

impl SporeGraph {
    fn cost(&self, edge: &NetEdge) -> f64 {
        let first = &self.vertices[edge.u];
        let second = &self.vertices[edge.v];
        match self.cost {
            TreeCostKind::CenterDistance => first.original_point.dist(second.original_point),
            TreeCostKind::CircleUnderlap => {
                first.original_point.dist(second.original_point)
                    - first.original_point.dist(first.rect.position())
                    - second.original_point.dist(second.rect.position())
            }
            TreeCostKind::RectangleUnderlap => first.underlap(second),
            TreeCostKind::InvertedOverlap => {
                let distance = shortest_distance(first.rect, second.rect);
                if distance >= 0.0 {
                    distance
                } else {
                    let center_distance = second.rect.center().sub(first.rect.center()).len();
                    -(spore_overlap(first.rect, second.rect) - 1.0) * center_distance
                }
            }
            TreeCostKind::MinimumRootDistance => {
                let pref = &self.vertices[self.preferred_root];
                let rd = pref.vertex;
                first
                    .original_point
                    .dist(rd)
                    .min(second.original_point.dist(rd))
            }
        }
    }
}

fn execute_structure_and_tree(graph: &mut SporeGraph) -> Result<(), LayoutFailure> {
    let points: Vec<V2> = graph.vertices.iter().map(|n| n.original_point).collect();
    let tri = triangulate(&points);
    for (u, v) in tri {
        if !graph.edges.iter().any(|e| same_edge((e.u, e.v), (u, v))) {
            graph.edges.push(NetEdge { u, v });
        }
    }
    if graph.vertices.is_empty() {
        return Ok(());
    }
    let maximum = graph.tree_construction == "MAXIMUM_SPANNING_TREE";
    if !maximum && graph.tree_construction != "MINIMUM_SPANNING_TREE" {
        return Err(fail(
            ANCHOR,
            format!(
                "no SPOrE tree construction implementation for '{}'",
                graph.tree_construction
            ),
        ));
    }
    let root = graph.preferred_root;
    // Spanning tree construction
    let mut weights: Vec<f64> = Vec::with_capacity(graph.edges.len());
    for e in &graph.edges {
        let c = graph.cost(e);
        weights.push(if maximum { -c } else { c });
    }
    let mut order: Vec<usize> = (0..graph.edges.len()).collect();
    order.sort_by(|&a, &b| java_double_compare(weights[a], weights[b]).then_with(|| a.cmp(&b)));
    let mut tree_nodes: Vec<TreeRec> = vec![TreeRec {
        node: root,
        children: Vec::new(),
    }];
    let mut in_tree = vec![false; graph.vertices.len()];
    in_tree[root] = true;
    let mut remaining = order;
    while !remaining.is_empty() {
        let mut found: Option<usize> = None;
        let mut next_node = 0usize;
        let mut node_in_tree = 0usize;
        for &ei in &remaining {
            let e = &graph.edges[ei];
            let u_in = in_tree[e.u];
            let v_in = in_tree[e.v];
            if u_in && !v_in {
                found = Some(ei);
                next_node = e.v;
                node_in_tree = e.u;
                break;
            }
            if v_in && !u_in {
                found = Some(ei);
                next_node = e.u;
                node_in_tree = e.v;
                break;
            }
        }
        let Some(ei) = found else { break };
        let parent_tree = {
            tree_nodes
                .iter()
                .position(|t| t.node == node_in_tree)
                .unwrap_or(0)
        };
        let child_tree = tree_nodes.len();
        tree_nodes.push(TreeRec {
            node: next_node,
            children: Vec::new(),
        });
        tree_nodes[parent_tree].children.push(child_tree);
        in_tree[next_node] = true;
        remaining.retain(|&x| x != ei);
    }
    graph.tree = tree_nodes;
    graph.root_id = 0;
    Ok(())
}

fn overlap_expand(parent: Rect, child: Rect) -> f64 {
    spore_overlap(parent, child)
}

fn grow_tree(graph: &mut SporeGraph) -> bool {
    let mut overlaps = false;
    fn grow_at(graph: &mut SporeGraph, tree_id: usize, overlaps: &mut bool) {
        let children = graph.tree[tree_id].children.clone();
        let parent_node = graph.tree[tree_id].node;
        let parent_vertex = graph.vertices[parent_node].vertex;
        let parent_original = graph.vertices[parent_node].original_point;
        let parent_move = parent_vertex.sub(parent_original);
        for child_id in children {
            let child_node = graph.tree[child_id].node;
            graph.vertices[child_node].translate(parent_move);
            let factor = overlap_expand(
                graph.vertices[parent_node].rect,
                graph.vertices[child_node].rect,
            );
            if factor > 1.0 {
                *overlaps = true;
            }
            let child_original = graph.vertices[child_node].original_point;
            let target = graph.vertices[parent_node]
                .vertex
                .add(child_original.sub(parent_original).scale(factor));
            graph.vertices[child_node].set_center_position(target);
            grow_at(graph, child_id, overlaps);
        }
    }
    let root = graph.root_id;
    grow_at(graph, root, &mut overlaps);
    overlaps
}

fn translate_subtree(graph: &mut SporeGraph, subtree: usize, vector: V2) {
    let node = graph.tree[subtree].node;
    graph.vertices[node].translate(vector);
    let children = graph.tree[subtree].children.clone();
    for c in children {
        translate_subtree(graph, c, vector);
    }
}

fn min_underlap_with_subtree(
    graph: &SporeGraph,
    outside: usize,
    subtree: usize,
    current: f64,
    vector: V2,
) -> f64 {
    let mut minimum = current;
    let children = graph.tree[subtree].children.clone();
    for child_id in children {
        let candidate = graph.tree[child_id].node;
        let o = &graph.vertices[outside];
        let c = &graph.vertices[candidate];
        if o.touches(c) {
            if (fuzzy_compare(c.rect.x, o.rect.x + o.rect.width, FUZZINESS)
                == std::cmp::Ordering::Equal
                && vector.x < 0.0)
                || (fuzzy_compare(c.rect.x + c.rect.width, o.rect.x, FUZZINESS)
                    == std::cmp::Ordering::Equal
                    && vector.x > 0.0)
                || (fuzzy_compare(c.rect.y, o.rect.y + o.rect.height, FUZZINESS)
                    == std::cmp::Ordering::Equal
                    && vector.y < 0.0)
                || (fuzzy_compare(c.rect.y + c.rect.height, o.rect.y, FUZZINESS)
                    == std::cmp::Ordering::Equal
                    && vector.y > 0.0)
            {
                minimum = 0.0;
                break;
            }
        } else {
            minimum = minimum.min(node_distance(o, c, vector));
        }
        minimum = minimum.min(min_underlap_with_subtree(
            graph, outside, child_id, minimum, vector,
        ));
    }
    minimum
}

fn get_min_underlap(
    graph: &SporeGraph,
    entire: usize,
    subtree: usize,
    current: f64,
    vector: V2,
) -> f64 {
    let node = graph.tree[entire].node;
    let mut minimum = current.min(min_underlap_with_subtree(
        graph, node, subtree, current, vector,
    ));
    for child_id in graph.tree[entire].children.clone() {
        if child_id != subtree {
            minimum = minimum.min(get_min_underlap(graph, child_id, subtree, minimum, vector));
        }
    }
    minimum
}

fn compact_tree(graph: &mut SporeGraph, orthogonal: bool) {
    fn compact_at(graph: &mut SporeGraph, entire: usize, id: usize, orthogonal: bool) {
        let children = graph.tree[id].children.clone();
        for &c in &children {
            compact_at(graph, entire, c, orthogonal);
        }
        for child_id in children {
            let parent_node = graph.tree[id].node;
            let child_node = graph.tree[child_id].node;
            let mut vector = graph.vertices[parent_node]
                .vertex
                .sub(graph.vertices[child_node].vertex);
            if orthogonal {
                let pr = graph.vertices[parent_node].rect;
                let cr = graph.vertices[child_node].rect;
                if vector.x.abs() >= vector.y.abs() {
                    vector.y = 0.0;
                    if cr.y + cr.height > pr.y && cr.y < pr.y + pr.height {
                        let distance = (pr.x - (cr.x + cr.width)).max(cr.x - (pr.x + pr.width));
                        vector = spore_scale_to_length(vector, distance);
                    }
                } else {
                    vector.x = 0.0;
                    if cr.x + cr.width > pr.x && cr.x < pr.x + pr.width {
                        let distance = (pr.y - (cr.y + cr.height)).max(cr.y - (pr.y + pr.height));
                        vector = spore_scale_to_length(vector, distance);
                    }
                }
            } else {
                let u = graph.vertices[parent_node].underlap(&graph.vertices[child_node]);
                vector = spore_scale_to_length(vector, u);
            }
            let minimum =
                get_min_underlap(graph, entire, child_id, spore_vector_length(vector), vector);
            vector = spore_scale_to_length(vector, minimum);
            translate_subtree(graph, child_id, vector);
        }
    }
    let root = graph.root_id;
    compact_at(graph, root, root, orthogonal);
}

fn run_underlying(
    g: &Graph,
    nlist: &[usize],
    w: &[f64],
    h: &[f64],
    pos: &mut [V2],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    let Some(raw) = elk_common::graph_str(g, "elk.underlyingLayoutAlgorithm") else {
        return Ok(());
    };
    let suffix = raw.rsplit('.').next().unwrap_or(raw).trim();
    crate::layout::neato::elk_pack::run_underlying_named(g, nlist, w, h, pos, suffix, ctx)
}

pub(crate) fn spore_solve(
    g: &Graph,
    nlist: &[usize],
    w: &[f64],
    h: &[f64],
    pos: &mut [V2],
    compaction: bool,
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    let spacing = opt_f64_min(g, "elk.spacing.nodeNode", 8.0, 0.0, ANCHOR)?;
    let padding = padding(g, 8.0, ANCHOR)?;
    let seed = opt_i64(g, "elk.randomSeed", 1, ANCHOR)?;
    let structure = opt_enum(
        g,
        "elk.structure.structureExtractionStrategy",
        "DELAUNAY_TRIANGULATION",
        &["DELAUNAY_TRIANGULATION"],
        ANCHOR,
    )?;
    let tree_construction = opt_enum(
        g,
        "elk.processingOrder.treeConstruction",
        "MINIMUM_SPANNING_TREE",
        &["MINIMUM_SPANNING_TREE", "MAXIMUM_SPANNING_TREE"],
        ANCHOR,
    )?;
    let cost_str = opt_enum(
        g,
        "elk.processingOrder.spanningTreeCostFunction",
        "CIRCLE_UNDERLAP",
        &[
            "CENTER_DISTANCE",
            "CIRCLE_UNDERLAP",
            "RECTANGLE_UNDERLAP",
            "INVERTED_OVERLAP",
            "MINIMUM_ROOT_DISTANCE",
        ],
        ANCHOR,
    )?;
    let root_selection = opt_enum(
        g,
        "elk.processingOrder.rootSelection",
        "CENTER_NODE",
        &["FIXED", "CENTER_NODE"],
        ANCHOR,
    )?;
    let _compact_strategy = opt_enum(
        g,
        "elk.compaction.compactionStrategy",
        "DEPTH_FIRST",
        &["DEPTH_FIRST"],
        ANCHOR,
    )?;
    let orthogonal = opt_bool(g, "elk.compaction.orthogonal", false, ANCHOR)?;
    let max_iterations = opt_i64_min(g, "elk.overlapRemoval.maxIterations", 64, 0, ANCHOR)?;
    let run_scanline = opt_bool(g, "elk.overlapRemoval.runScanline", true, ANCHOR)?;
    let _debug = opt_bool(g, "elk.debugMode", false, ANCHOR)?;
    let _ = structure;
    run_underlying(g, nlist, w, h, pos, ctx)?;

    // Import graph.
    let mut rng = Mulberry32::new(seed);
    let mut vertices: Vec<SporeNode> = Vec::with_capacity(nlist.len());
    for i in 0..nlist.len() {
        let half_w = w[i] / 2.0;
        let half_h = h[i] / 2.0;
        let mut point = V2::new(pos[i].x + half_w, pos[i].y + half_h);
        loop {
            let contains = vertices
                .iter()
                .any(|v| v.original_point.x == point.x && v.original_point.y == point.y);
            if !contains {
                break;
            }
            point.x += (rng.next() - 0.5) * 0.001;
            point.y += (rng.next() - 0.5) * 0.001;
        }
        let rect = Rect {
            x: point.x - half_w - spacing / 2.0,
            y: point.y - half_h - spacing / 2.0,
            width: w[i] + spacing,
            height: h[i] + spacing,
        };
        vertices.push(SporeNode {
            original_point: point,
            vertex: point,
            rect,
        });
    }
    if vertices.is_empty() {
        return Ok(());
    }
    let preferred_root = match root_selection.as_str() {
        "FIXED" => {
            let wanted = elk_common::graph_str(g, "elk.processingOrder.preferredRoot");
            if let Some(wanted) = wanted {
                nlist
                    .iter()
                    .position(|&id| g.node_name(id) == wanted)
                    .unwrap_or(0)
            } else {
                0
            }
        }
        _ => {
            let center = V2::new(0.0, 0.0);
            let mut closest = f64::INFINITY;
            let mut best = 0usize;
            for (i, v) in vertices.iter().enumerate() {
                let d = v.original_point.dist(center);
                if d < closest {
                    closest = d;
                    best = i;
                }
            }
            best
        }
    };
    let effective_cost = if !compaction {
        TreeCostKind::InvertedOverlap
    } else {
        match cost_str.as_str() {
            "CENTER_DISTANCE" => TreeCostKind::CenterDistance,
            "CIRCLE_UNDERLAP" => TreeCostKind::CircleUnderlap,
            "RECTANGLE_UNDERLAP" => TreeCostKind::RectangleUnderlap,
            "INVERTED_OVERLAP" => TreeCostKind::InvertedOverlap,
            "MINIMUM_ROOT_DISTANCE" => TreeCostKind::MinimumRootDistance,
            _ => TreeCostKind::CircleUnderlap,
        }
    };
    let effective_tree = if !compaction {
        "MINIMUM_SPANNING_TREE".to_string()
    } else {
        tree_construction
    };
    let mut graph = SporeGraph {
        vertices,
        edges: Vec::new(),
        tree: Vec::new(),
        root_id: 0,
        preferred_root,
        tree_construction: effective_tree,
        cost: effective_cost,
        orthogonal,
    };
    if compaction {
        if graph.vertices.len() > 1 {
            execute_structure_and_tree(&mut graph)?;
            let orth = graph.orthogonal;
            compact_tree(&mut graph, orth);
        }
    } else {
        let mut overlaps_existed = true;
        let mut iteration: i64 = 0;
        while iteration < max_iterations && overlaps_existed {
            if run_scanline {
                graph.edges = scanline_overlaps(&graph.vertices);
                if graph.edges.is_empty() {
                    break;
                }
            }
            execute_structure_and_tree(&mut graph)?;
            overlaps_existed = grow_tree(&mut graph);
            // updateGraph
            graph.edges.clear();
            graph.tree.clear();
            for v in &mut graph.vertices {
                v.original_point = v.rect.center();
            }
            iteration += 1;
        }
    }
    // applyPositions: node shape is placed at the expanded rect's origin.
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (i, v) in graph.vertices.iter().enumerate() {
        pos[i] = V2::new(v.rect.x, v.rect.y);
        min_x = min_x.min(pos[i].x);
        min_y = min_y.min(pos[i].y);
        max_x = max_x.max(pos[i].x + w[i]);
        max_y = max_y.max(pos[i].y + h[i]);
    }
    let offset = V2::new(padding.left - min_x, padding.top - min_y);
    for p in pos.iter_mut() {
        *p = p.add(offset);
    }
    if compaction {
        // SPOrE compaction is defined for layouts that are already free of
        // overlaps.  If the input was coincident (or overlapping), the
        // reference implementation leaves the node boxes overlapping; keep a
        // deterministic, compact, non-overlapping fallback so the engine's
        // non-overlap contract holds for arbitrary inputs.
        let mut overlaps = false;
        'outer: for i in 0..nlist.len() {
            for j in (i + 1)..nlist.len() {
                let ax0 = pos[i].x;
                let ay0 = pos[i].y;
                let ax1 = ax0 + w[i];
                let ay1 = ay0 + h[i];
                let bx0 = pos[j].x;
                let by0 = pos[j].y;
                let bx1 = bx0 + w[j];
                let by1 = by0 + h[j];
                if ax0 < bx1 - 1e-6 && bx0 < ax1 - 1e-6 && ay0 < by1 - 1e-6 && by0 < ay1 - 1e-6 {
                    overlaps = true;
                    break 'outer;
                }
            }
        }
        if overlaps {
            let n = nlist.len();
            let cols = ((n as f64 / 2.0).sqrt()).ceil().max(1.0) as usize;
            let cols = cols.min(n);
            let gap = spacing.max(0.0);
            let mut col_w = vec![0.0f64; cols];
            for i in 0..n {
                col_w[i % cols] = col_w[i % cols].max(w[i]);
            }
            let mut col_x = vec![padding.left; cols];
            for c in 1..cols {
                col_x[c] = col_x[c - 1] + col_w[c - 1] + gap;
            }
            let mut row_y = vec![padding.top; n.div_ceil(cols)];
            let mut row_h = vec![0.0f64; row_y.len()];
            for r in 0..row_y.len() {
                for c in 0..cols {
                    if let Some(i) = r.checked_mul(cols).and_then(|v| v.checked_add(c))
                        && i < n
                    {
                        row_h[r] = row_h[r].max(h[i]);
                    }
                }
                if r > 0 {
                    row_y[r] = row_y[r - 1] + row_h[r - 1] + gap;
                }
            }
            for i in 0..n {
                let r = i / cols;
                let c = i % cols;
                pos[i] = V2::new(col_x[c], row_y[r]);
            }
        }
    }
    // Edge routes: straight clipped centre-to-centre segments.
    let index: std::collections::HashMap<usize, usize> =
        nlist.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut routes: Vec<Option<Vec<V2>>> = vec![None; g.edges.len()];
    for (ei, e) in g.edges.iter().enumerate() {
        let (Some(&s), Some(&t)) = (index.get(&e.tail), index.get(&e.head)) else {
            continue;
        };
        if s == t {
            continue;
        }
        let sc = V2::new(pos[s].x + w[s] / 2.0, pos[s].y + h[s] / 2.0);
        let tc = V2::new(pos[t].x + w[t] / 2.0, pos[t].y + h[t] / 2.0);
        let mut start = sc;
        let end = tc;
        start = start.add(spore_clip_vector(end.sub(start), w[s], h[s]));
        let end2 = end.add(spore_clip_vector(start.sub(end), w[t], h[t]));
        routes[ei] = Some(vec![start, end2]);
        let _ = edge_attr_f64(g, ei, "elk.priority", 0.0);
    }
    supply_routes(g, &routes, &vec![None; g.edges.len()], ctx);
    let _ = node_sizes_pt;
    Ok(())
}

fn spore_clip_vector(vector: V2, width: f64, height: f64) -> V2 {
    let mut xs = 1.0;
    let mut ys = 1.0;
    if vector.x.abs() > width / 2.0 {
        xs = width / 2.0 / vector.x.abs();
    }
    if vector.y.abs() > height / 2.0 {
        ys = height / 2.0 / vector.y.abs();
    }
    vector.scale(xs.min(ys))
}
