//! TALA layout engine for plain directed graphs (d2 \`d2talalayout\` core).
//!
//! This is a focused alignment of terrastruct/TALA's deterministic
//! multi-seed pipeline for plain leaf-node graphs, built on graphviz-rs's
//! measured node tables and the neato geometry scaffold:
//!
//! 1. Seed parsing (\`tala-seeds\` option / graph attribute): comma-separated
//!    signed 64-bit integers, capped at 64 raw entries and 16 unique seeds,
//!    de-duplicated first-seen; absent uses \`1,2,3\`.
//! 2. One independent attempt per seed with a per-seed \`Lcg48\` that jitters
//!    in-level ordering tie breaks.  Attempts compute ranks (input-order DFS
//!    back-edge breaking + stable longest-path/network-simplex-like ranking),
//!    deterministic layered placement, orthogonal visibility-grid routing and
//!    simple edge-label placement.
//! 3. Each attempt is scored like TALA: hard defects (node overlaps + route
//!    obstructions), soft penalty (0.5 per extra bend, 3 per diagonal segment,
//!    1 per route crossing, label overlaps with node/edge/label weights
//!    1/0.5/2), then BalancedArea = w*h*(1 + 0.04*(1-min/max)).  Lower wins;
//!    exact ties favour the later configured seed index.
//!
//! Spacing constants follow TALA's geometry policy: \`NodeGap = 20\` between
//! siblings, \`ConnectedNodeGap = 60\` between ranks and for disconnected
//! packing fallback, \`MinPortClearance = 20\` for the first/last route stub,
//! \`MinRouteNodeClearance = 20\` for inflating node obstacles in the routing
//! grid, and \`ContainerPadding = 60\` / \`IdealGapSize = 150\` are defined for
//! alignment (\`IdealGapSize\` is used as the outer grid detour margin);
//! containers are outside this plain-graph scope.  Routing uses Dijkstra on
//! a (point, arrival-axis) state space with cost = Manhattan length +
//! \`turnCost\` per turn, \`turnCost = 0.125 * E * maxEdgeLength\`, facing node
//! sides with centre ports, and axis-aligned L fallbacks if no visibility
//! path exists.
//!
//! Honest deviations from full TALA (documented scope): the annealing/free
//! placement optimizer, prescale/side-port spreading (multiple edges from one
//! side share a centre port), gap normalization, alignment/symmetry/equidistance
//! passes, bin packing of disconnected components, labels' padding/collision
//! repair optimizer, OVG port grids with 3 ports/side, slingshot/quick-route
//! accelerators, crossing-aware routing cost, curve/spline post-processing,
//! containers/clusters/sequences/grids/tables/icons, loops beyond a simple
//! right-side rectangular loop, and exact D2 pixel parity are not ported.
//! Rendering goes through the neato scaffold with supplied splines/labels and
//! \`overlap=true\` so graphviz does not move the TALA coordinates.
use crate::cgraph::model::{AttrCat, Bezier, Graph, Spline};
use crate::common::rng::Lcg48;
use crate::common::shape::POINTS_PER_INCH;
use crate::layout::neato::router::RouterTables;
use crate::layout::{LayoutFailure, SuppliedRoutes};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

const NODE_GAP: f64 = 20.0;
const CONNECTED_NODE_GAP: f64 = 60.0;
#[allow(dead_code, reason = "TALA geometry policy constant kept for alignment")]
const CONTAINER_PADDING: f64 = 60.0;
const MIN_PORT_CLEARANCE: f64 = 20.0;
const MIN_ROUTE_NODE_CLEARANCE: f64 = 20.0;
const IDEAL_GAP_SIZE: f64 = 150.0;
const MAX_SEEDS: usize = 16;
const MAX_SEED_ENTRIES: usize = 64;
const DEFAULT_SEEDS: &str = "1,2,3";
const EPS: f64 = 1e-7;

type Pt = (f64, f64);

fn fail(message: impl Into<String>) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: message.into().into(),
        anchor: "layout/tala",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Down,
    Up,
    Right,
    Left,
}

impl Direction {
    fn from_graph(g: &Graph) -> Self {
        match g
            .attr(&[], AttrCat::Graph, "direction")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "up" => Direction::Up,
            "right" => Direction::Right,
            "left" => Direction::Left,
            _ => Direction::Down,
        }
    }

    fn vertical(self) -> bool {
        matches!(self, Direction::Down | Direction::Up)
    }
}

fn parse_seeds(raw: Option<&str>) -> Result<Vec<i64>, LayoutFailure> {
    let raw = raw.unwrap_or(DEFAULT_SEEDS);
    let entries: Vec<&str> = raw.split(',').collect();
    if entries.len() > MAX_SEED_ENTRIES {
        return Err(fail(format!(
            "tala accepts at most {MAX_SEED_ENTRIES} seed entries"
        )));
    }
    let mut unique: Vec<i64> = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let trimmed = entry.trim();
        let seed: i64 = trimmed.parse().map_err(|_| {
            fail(format!(
                "invalid tala seed at index {i} ({entry:?}): must be a signed 64-bit integer"
            ))
        })?;
        if unique.contains(&seed) {
            continue;
        }
        if unique.len() >= MAX_SEEDS {
            return Err(fail(format!(
                "tala supports at most {MAX_SEEDS} unique seeds"
            )));
        }
        unique.push(seed);
    }
    if unique.is_empty() {
        return Err(fail("tala requires at least one seed"));
    }
    Ok(unique)
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn right(self) -> f64 {
        self.x + self.w
    }
    fn bottom(self) -> f64 {
        self.y + self.h
    }
    fn cx(self) -> f64 {
        self.x + self.w / 2.0
    }
    fn cy(self) -> f64 {
        self.y + self.h / 2.0
    }
    fn inflated(self, by: f64) -> Rect {
        Rect {
            x: self.x - by,
            y: self.y - by,
            w: self.w + 2.0 * by,
            h: self.h + 2.0 * by,
        }
    }
    fn overlaps(self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

#[derive(Clone, Copy)]
struct NodeSpec {
    w: f64,
    h: f64,
}

struct EdgeSpec {
    global: usize,
    u: usize,
    v: usize,
    label: Option<(f64, f64)>,
}

struct Candidate {
    boxes: Vec<Rect>,
    routes: Vec<Vec<Pt>>,
    labels: Vec<Option<Rect>>,
    score: Score,
}

#[derive(Clone, Copy)]
struct Score {
    hard: i64,
    penalty: f64,
    area: f64,
    skew: f64,
}

fn balanced_area(score: &Score) -> f64 {
    score.area * (1.0 + 0.04 * score.skew)
}

fn compare_scores(a: &Score, b: &Score) -> Ordering {
    let a_finite = a.penalty.is_finite();
    let b_finite = b.penalty.is_finite();
    if a_finite != b_finite {
        return if a_finite {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    if a_finite {
        let c = a
            .hard
            .cmp(&b.hard)
            .then_with(|| a.penalty.partial_cmp(&b.penalty).unwrap_or(Ordering::Equal));
        if c != Ordering::Equal {
            return c;
        }
    }
    balanced_area(a)
        .partial_cmp(&balanced_area(b))
        .unwrap_or(Ordering::Equal)
}

/// Entry point called by the neato scaffold for \`-Ktala\`.
pub(crate) fn tala_solve(
    g: &Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let seeds = parse_seeds(g.attr(&[], AttrCat::Graph, "tala-seeds"))?;
    let n_nodes = nlist.len();
    if n_nodes == 0 {
        return Ok(());
    }
    let direction = Direction::from_graph(g);

    let n_all = g.iter_nodes().count();
    let mut local_of = vec![usize::MAX; n_all];
    for (i, &global) in nlist.iter().enumerate() {
        if global < n_all {
            local_of[global] = i;
        }
    }

    let node_specs: Vec<NodeSpec> = nlist
        .iter()
        .map(|&global| {
            let info = &tables.nodes[global];
            NodeSpec {
                w: info.dims.width * POINTS_PER_INCH,
                h: info.dims.height * POINTS_PER_INCH,
            }
        })
        .collect();

    let mut edges: Vec<EdgeSpec> = Vec::new();
    for (ei, edge) in g.edges.iter().enumerate() {
        let (Some(&u), Some(&v)) = (local_of.get(edge.tail), local_of.get(edge.head)) else {
            continue;
        };
        if u == usize::MAX || v == usize::MAX {
            continue;
        }
        let label = tables
            .edge_labels
            .get(ei)
            .and_then(|rec| rec.label.as_ref())
            .filter(|l| !l.text.is_empty())
            .map(|l| (l.dimen.0, l.dimen.1));
        edges.push(EdgeSpec {
            global: ei,
            u,
            v,
            label,
        });
    }

    let mut best: Option<Candidate> = None;
    for &seed in &seeds {
        let candidate = layout_seed(&node_specs, &edges, direction, seed);
        let replace = match &best {
            None => true,
            Some(current) => compare_scores(&candidate.score, &current.score) != Ordering::Greater,
        };
        if replace {
            best = Some(candidate);
        }
    }
    let best = best.expect("parse_seeds returns a non-empty seed list");

    // Convert d2's y-down point frame to graphviz's y-up point frame, centred
    // on the placed node bounding box; positions are published in inches.
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for b in &best.boxes {
        min_x = min_x.min(b.x);
        max_x = max_x.max(b.right());
        min_y = min_y.min(b.y);
        max_y = max_y.max(b.bottom());
    }
    let shift_x = (min_x + max_x) / 2.0;
    let shift_y = (min_y + max_y) / 2.0;
    let to_gv = |p: Pt| -> Pt { (p.0 - shift_x, shift_y - p.1) };

    for (i, b) in best.boxes.iter().enumerate() {
        let center = to_gv((b.cx(), b.cy()));
        pos_by_id[i][0] = center.0 / POINTS_PER_INCH;
        pos_by_id[i][1] = center.1 / POINTS_PER_INCH;
    }

    let n_edges_all = g.edges.len();
    let mut splines: Vec<Option<Spline>> = (0..n_edges_all).map(|_| None).collect();
    let mut edge_label_pos: Vec<Option<Pt>> = (0..n_edges_all).map(|_| None).collect();
    let mut edge_label_set: Vec<bool> = vec![false; n_edges_all];
    for (li, edge) in edges.iter().enumerate() {
        let route = &best.routes[li];
        if route.len() >= 2 {
            let pts: Vec<Pt> = route.iter().map(|&p| to_gv(p)).collect();
            let mut lo = (f64::MAX, f64::MAX);
            let mut hi = (f64::MIN, f64::MIN);
            for &p in &pts {
                lo = (lo.0.min(p.0), lo.1.min(p.1));
                hi = (hi.0.max(p.0), hi.1.max(p.1));
            }
            let mut cubic: Vec<Pt> = vec![pts[0]];
            for seg in pts.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                cubic.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
                cubic.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
                cubic.push(b);
            }
            splines[edge.global] = Some(Spline {
                list: vec![Bezier {
                    list: cubic,
                    sflag: 0,
                    eflag: 0,
                    sp: (0.0, 0.0),
                    ep: (0.0, 0.0),
                }],
                bb: (lo, hi),
            });
        }
        if let Some(label) = best.labels[li] {
            let center = to_gv((label.cx(), label.cy()));
            edge_label_pos[edge.global] = Some(center);
            edge_label_set[edge.global] = true;
        }
    }
    crate::layout::supply_routes(SuppliedRoutes {
        splines,
        edge_label_pos,
        edge_label_set,
    });
    Ok(())
}

fn layout_seed(
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
    direction: Direction,
    seed: i64,
) -> Candidate {
    let n = node_specs.len();
    let mut rng = Lcg48::new(seed);
    let jitter: Vec<f64> = (0..n).map(|_| rng.next_f64()).collect();

    // Deterministic DFS in node/edge input order marks cycle back edges.
    let mut out_edges: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u != edge.v {
            out_edges[edge.u].push((edge.v, ei));
        }
    }
    let mut state = vec![0u8; n];
    let mut back = vec![false; edges.len()];
    fn dfs(u: usize, out_edges: &[Vec<(usize, usize)>], state: &mut [u8], back: &mut [bool]) {
        state[u] = 1;
        for &(v, ei) in &out_edges[u] {
            match state[v] {
                0 => dfs(v, out_edges, state, back),
                1 => back[ei] = true,
                _ => {}
            }
        }
        state[u] = 2;
    }
    for u in 0..n {
        if state[u] == 0 {
            dfs(u, &out_edges, &mut state, &mut back);
        }
    }

    // Stable longest-path ranks over the DAG left after back-edge removal
    // (network-simplex-like ordering tie-broken by input node id).
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u != edge.v && !back[ei] {
            adj[edge.u].push(edge.v);
            indeg[edge.v] += 1;
        }
    }
    let mut ready: BinaryHeap<std::cmp::Reverse<usize>> = BinaryHeap::new();
    for (u, &d) in indeg.iter().enumerate() {
        if d == 0 {
            ready.push(std::cmp::Reverse(u));
        }
    }
    let mut rank = vec![0usize; n];
    while let Some(std::cmp::Reverse(u)) = ready.pop() {
        for &v in &adj[u] {
            if rank[v] < rank[u] + 1 {
                rank[v] = rank[u] + 1;
            }
            indeg[v] -= 1;
            if indeg[v] == 0 {
                ready.push(std::cmp::Reverse(v));
            }
        }
    }
    let max_rank = rank.iter().copied().max().unwrap_or(0);

    let mut levels: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
    for (u, &r) in rank.iter().enumerate() {
        levels[r].push(u);
    }

    let mut nbrs: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if edge.u != edge.v {
            nbrs[edge.u].push(edge.v);
            nbrs[edge.v].push(edge.u);
        }
    }
    for _ in 0..2 {
        for r in 1..levels.len() {
            let (left, right) = levels.split_at_mut(r);
            reorder_level(&mut right[0], &left[r - 1], &nbrs, &jitter, n);
        }
        for r in (0..levels.len().saturating_sub(1)).rev() {
            let (left, right) = levels.split_at_mut(r + 1);
            reorder_level(&mut left[r], &right[0], &nbrs, &jitter, n);
        }
    }

    let mut cross_center = vec![0.0f64; n];
    let mut flow_center = vec![0.0f64; n];
    let mut flow_cursor = 0.0f64;
    for level in &levels {
        if level.is_empty() {
            continue;
        }
        let mut cursor = 0.0f64;
        for &u in level {
            let extent = if direction.vertical() {
                node_specs[u].w
            } else {
                node_specs[u].h
            };
            cross_center[u] = cursor + extent / 2.0;
            cursor += extent + NODE_GAP;
        }
        let total = cursor - NODE_GAP;
        for &u in level {
            cross_center[u] -= total / 2.0;
        }
        let band = level
            .iter()
            .map(|&u| {
                if direction.vertical() {
                    node_specs[u].h
                } else {
                    node_specs[u].w
                }
            })
            .fold(0.0f64, f64::max);
        let fc = flow_cursor + band / 2.0;
        for &u in level {
            flow_center[u] = fc;
        }
        flow_cursor += band + CONNECTED_NODE_GAP;
    }

    let mut boxes: Vec<Rect> = (0..n)
        .map(|u| {
            let (cx, cy) = match direction {
                Direction::Down => (cross_center[u], flow_center[u]),
                Direction::Up => (cross_center[u], -flow_center[u]),
                Direction::Right => (flow_center[u], cross_center[u]),
                Direction::Left => (-flow_center[u], cross_center[u]),
            };
            Rect {
                x: cx - node_specs[u].w / 2.0,
                y: cy - node_specs[u].h / 2.0,
                w: node_specs[u].w,
                h: node_specs[u].h,
            }
        })
        .collect();
    let bx = boxes.iter().map(|b| b.x).fold(f64::INFINITY, f64::min);
    let by = boxes.iter().map(|b| b.y).fold(f64::INFINITY, f64::min);
    for b in &mut boxes {
        b.x -= bx;
        b.y -= by;
    }

    let max_edge_len = max_edge_length(&boxes, edges);
    let turn_cost = 0.125 * edges.len() as f64 * max_edge_len;
    let routes: Vec<Vec<Pt>> = edges
        .iter()
        .map(|edge| route_edge(&boxes, edge, direction, turn_cost))
        .collect();
    let labels = place_labels(&boxes, &routes, edges);
    let score = score_candidate(&boxes, &routes, &labels, edges);
    Candidate {
        boxes,
        routes,
        labels,
        score,
    }
}

fn reorder_level(
    level: &mut [usize],
    adjacent: &[usize],
    nbrs: &[Vec<usize>],
    jitter: &[f64],
    n: usize,
) {
    let mut adj_pos = vec![f64::NAN; n];
    for (i, &u) in adjacent.iter().enumerate() {
        adj_pos[u] = i as f64;
    }
    let current: Vec<(usize, f64)> = level
        .iter()
        .enumerate()
        .map(|(i, &u)| (u, i as f64))
        .collect();
    let current_pos = |u: usize| {
        current
            .iter()
            .find(|(v, _)| *v == u)
            .map(|(_, p)| *p)
            .unwrap_or(0.0)
    };
    let mut keyed: Vec<(usize, f64, f64)> = level
        .iter()
        .map(|&u| {
            let mut sum = 0.0;
            let mut count = 0usize;
            for &w in &nbrs[u] {
                if adj_pos[w].is_finite() {
                    sum += adj_pos[w];
                    count += 1;
                }
            }
            let bary = if count > 0 {
                sum / count as f64
            } else {
                current_pos(u)
            };
            (u, bary, jitter[u])
        })
        .collect();
    keyed.sort_by(|a, b| {
        a.1.total_cmp(&b.1)
            .then_with(|| a.2.total_cmp(&b.2))
            .then_with(|| a.0.cmp(&b.0))
    });
    for (slot, item) in level.iter_mut().zip(keyed) {
        *slot = item.0;
    }
}

fn box_gap_distance(a: &Rect, b: &Rect) -> f64 {
    let dx = if a.right() < b.x {
        b.x - a.right()
    } else if b.right() < a.x {
        a.x - b.right()
    } else {
        0.0
    };
    let dy = if a.bottom() < b.y {
        b.y - a.bottom()
    } else if b.bottom() < a.y {
        a.y - b.bottom()
    } else {
        0.0
    };
    if dx == 0.0 {
        dy
    } else if dy == 0.0 {
        dx
    } else {
        (dx * dx + dy * dy).sqrt()
    }
}

fn max_edge_length(boxes: &[Rect], edges: &[EdgeSpec]) -> f64 {
    if edges.is_empty() {
        return 0.0;
    }
    let mut max_len = 0.0f64;
    for edge in edges {
        let d = if edge.u == edge.v {
            0.0
        } else {
            box_gap_distance(&boxes[edge.u], &boxes[edge.v])
        };
        max_len = max_len.max(d);
    }
    max_len.max(CONNECTED_NODE_GAP)
}

#[derive(Clone, Copy)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    fn point(self, r: &Rect) -> Pt {
        match self {
            Side::Top => (r.x + r.w / 2.0, r.y),
            Side::Right => (r.right(), r.y + r.h / 2.0),
            Side::Bottom => (r.x + r.w / 2.0, r.bottom()),
            Side::Left => (r.x, r.y + r.h / 2.0),
        }
    }
    fn normal(self) -> Pt {
        match self {
            Side::Top => (0.0, -1.0),
            Side::Right => (1.0, 0.0),
            Side::Bottom => (0.0, 1.0),
            Side::Left => (-1.0, 0.0),
        }
    }
    fn axis(self) -> u8 {
        match self {
            Side::Left | Side::Right => 0,
            Side::Top | Side::Bottom => 1,
        }
    }
}

fn facing_sides(a: &Rect, b: &Rect, direction: Direction) -> (Side, Side) {
    match direction {
        Direction::Down => {
            if b.cy() >= a.cy() {
                (Side::Bottom, Side::Top)
            } else {
                (Side::Top, Side::Bottom)
            }
        }
        Direction::Up => {
            if b.cy() <= a.cy() {
                (Side::Top, Side::Bottom)
            } else {
                (Side::Bottom, Side::Top)
            }
        }
        Direction::Right => {
            if b.cx() >= a.cx() {
                (Side::Right, Side::Left)
            } else {
                (Side::Left, Side::Right)
            }
        }
        Direction::Left => {
            if b.cx() <= a.cx() {
                (Side::Left, Side::Right)
            } else {
                (Side::Right, Side::Left)
            }
        }
    }
}

fn route_edge(boxes: &[Rect], edge: &EdgeSpec, direction: Direction, turn_cost: f64) -> Vec<Pt> {
    let src = &boxes[edge.u];
    let dst = &boxes[edge.v];
    if edge.u == edge.v {
        return simplify_polyline(self_loop_route(src));
    }
    let (src_side, dst_side) = facing_sides(src, dst, direction);
    let port_s = src_side.point(src);
    let port_t = dst_side.point(dst);
    let normal_s = src_side.normal();
    let normal_t = dst_side.normal();
    let stub = MIN_PORT_CLEARANCE;
    let off_s = (port_s.0 + normal_s.0 * stub, port_s.1 + normal_s.1 * stub);
    let off_t = (port_t.0 + normal_t.0 * stub, port_t.1 + normal_t.1 * stub);
    let inflated: Vec<Rect> = boxes
        .iter()
        .map(|b| b.inflated(MIN_ROUTE_NODE_CLEARANCE))
        .collect();
    if let Some(route) = visibility_route(
        &inflated, port_s, off_s, port_t, off_t, src_side, dst_side, turn_cost,
    ) {
        return simplify_polyline(route);
    }
    let mid = if direction.vertical() {
        (port_s.0, port_t.1)
    } else {
        (port_t.0, port_s.1)
    };
    simplify_polyline(vec![port_s, mid, port_t])
}

fn self_loop_route(r: &Rect) -> Vec<Pt> {
    let y0 = r.y + r.h * 0.35;
    let y1 = r.y + r.h * 0.65;
    let x = r.right();
    let out = x + MIN_PORT_CLEARANCE + 40.0;
    vec![(x, y0), (out, y0), (out, y1), (x, y1)]
}

fn visibility_route(
    obstacles: &[Rect],
    port_s: Pt,
    off_s: Pt,
    port_t: Pt,
    off_t: Pt,
    src_side: Side,
    dst_side: Side,
    turn_cost: f64,
) -> Option<Vec<Pt>> {
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for o in obstacles {
        xs.push(o.x);
        xs.push(o.right());
        ys.push(o.y);
        ys.push(o.bottom());
    }
    for p in [port_s, port_t, off_s, off_t] {
        xs.push(p.0);
        ys.push(p.1);
    }
    let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    xs.push(min_x - IDEAL_GAP_SIZE);
    xs.push(max_x + IDEAL_GAP_SIZE);
    ys.push(min_y - IDEAL_GAP_SIZE);
    ys.push(max_y + IDEAL_GAP_SIZE);
    sort_dedup(&mut xs);
    sort_dedup(&mut ys);

    let nx = xs.len();
    let ny = ys.len();
    let mut open = vec![true; nx * ny];
    for (ix, &x) in xs.iter().enumerate() {
        for (iy, &y) in ys.iter().enumerate() {
            let blocked = obstacles.iter().any(|o| {
                x > o.x + EPS && x < o.right() - EPS && y > o.y + EPS && y < o.bottom() - EPS
            });
            open[ix * ny + iy] = !blocked;
        }
    }
    let point_id = |p: Pt| -> Option<usize> {
        let ix = coord_index(&xs, p.0)?;
        let iy = coord_index(&ys, p.1)?;
        let id = ix * ny + iy;
        open[id].then_some(id)
    };
    let start_id = point_id(off_s)?;
    let goal_id = point_id(off_t)?;

    let mut adj: Vec<Vec<(usize, f64, u8)>> = vec![Vec::new(); nx * ny];
    for (iy, &y) in ys.iter().enumerate() {
        let mut prev: Option<(usize, f64)> = None;
        for (ix, &x) in xs.iter().enumerate() {
            let id = ix * ny + iy;
            if !open[id] {
                continue;
            }
            if let Some((pid, px)) = prev {
                if segment_clear((px, y), (x, y), obstacles) {
                    let len = x - px;
                    adj[pid].push((id, len, 0));
                    adj[id].push((pid, len, 0));
                }
            }
            prev = Some((id, x));
        }
    }
    for (ix, &x) in xs.iter().enumerate() {
        let mut prev: Option<(usize, f64)> = None;
        for (iy, &y) in ys.iter().enumerate() {
            let id = ix * ny + iy;
            if !open[id] {
                continue;
            }
            if let Some((pid, py)) = prev {
                if segment_clear((x, py), (x, y), obstacles) {
                    let len = y - py;
                    adj[pid].push((id, len, 1));
                    adj[id].push((pid, len, 1));
                }
            }
            prev = Some((id, y));
        }
    }

    let states = nx * ny * 2;
    let mut dist = vec![f64::INFINITY; states];
    let mut parent = vec![usize::MAX; states];
    let start_state = start_id * 2 + src_side.axis() as usize;
    let mut heap: BinaryHeap<HeapItem> = BinaryHeap::new();
    dist[start_state] = MIN_PORT_CLEARANCE;
    heap.push(HeapItem {
        cost: MIN_PORT_CLEARANCE,
        state: start_state,
    });
    while let Some(item) = heap.pop() {
        if item.cost > dist[item.state] + 1e-9 {
            continue;
        }
        let id = item.state / 2;
        let cur_axis = (item.state % 2) as u8;
        for &(next, len, axis) in &adj[id] {
            let turn = if axis == cur_axis { 0.0 } else { turn_cost };
            let nd = item.cost + len + turn;
            let ns = next * 2 + axis as usize;
            if nd + 1e-9 < dist[ns] {
                dist[ns] = nd;
                parent[ns] = item.state;
                heap.push(HeapItem {
                    cost: nd,
                    state: ns,
                });
            }
        }
    }
    let goal_axis = dst_side.axis();
    let mut best_total = f64::INFINITY;
    let mut best_state = usize::MAX;
    for axis in 0..2u8 {
        let st = goal_id * 2 + axis as usize;
        if !dist[st].is_finite() {
            continue;
        }
        let turn = if axis == goal_axis { 0.0 } else { turn_cost };
        let total = dist[st] + turn + MIN_PORT_CLEARANCE;
        if total + 1e-9 < best_total {
            best_total = total;
            best_state = st;
        }
    }
    if best_state == usize::MAX {
        return None;
    }
    let mut states_path = Vec::new();
    let mut cur = best_state;
    loop {
        states_path.push(cur);
        if cur == start_state {
            break;
        }
        cur = parent[cur];
        if cur == usize::MAX {
            return None;
        }
    }
    states_path.reverse();
    let mut pts = Vec::with_capacity(states_path.len() + 2);
    pts.push(port_s);
    for st in states_path {
        let id = st / 2;
        let ix = id / ny;
        let iy = id % ny;
        pts.push((xs[ix], ys[iy]));
    }
    pts.push(port_t);
    Some(pts)
}

#[derive(Clone, Copy)]
struct HeapItem {
    cost: f64,
    state: usize,
}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost && self.state == other.state
    }
}
impl Eq for HeapItem {}
impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.state.cmp(&self.state))
    }
}
impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn sort_dedup(values: &mut Vec<f64>) {
    values.sort_by(|a, b| a.total_cmp(b));
    values.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
}

fn coord_index(coords: &[f64], value: f64) -> Option<usize> {
    let mut best = None;
    let mut best_d = f64::INFINITY;
    for (i, &c) in coords.iter().enumerate() {
        let d = (c - value).abs();
        if d < best_d {
            best_d = d;
            best = Some(i);
        }
    }
    if best_d <= 1e-6 { best } else { None }
}

fn segment_clear(a: Pt, b: Pt, obstacles: &[Rect]) -> bool {
    if (a.0 - b.0).abs() < EPS {
        let x = a.0;
        let y0 = a.1.min(b.1);
        let y1 = a.1.max(b.1);
        for o in obstacles {
            if x > o.x + EPS && x < o.right() - EPS && y0 < o.bottom() - EPS && y1 > o.y + EPS {
                return false;
            }
        }
    } else {
        let y = a.1;
        let x0 = a.0.min(b.0);
        let x1 = a.0.max(b.0);
        for o in obstacles {
            if y > o.y + EPS && y < o.bottom() - EPS && x0 < o.right() - EPS && x1 > o.x + EPS {
                return false;
            }
        }
    }
    true
}

fn simplify_polyline(points: Vec<Pt>) -> Vec<Pt> {
    let mut pts: Vec<Pt> = Vec::with_capacity(points.len());
    for p in points {
        if pts
            .last()
            .is_none_or(|last| (last.0 - p.0).abs() > 1e-9 || (last.1 - p.1).abs() > 1e-9)
        {
            pts.push(p);
        }
    }
    let mut i = 1;
    while i + 1 < pts.len() {
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let collinear_x = (a.0 - b.0).abs() < 1e-9 && (b.0 - c.0).abs() < 1e-9;
        let collinear_y = (a.1 - b.1).abs() < 1e-9 && (b.1 - c.1).abs() < 1e-9;
        if collinear_x || collinear_y {
            pts.remove(i);
        } else {
            i += 1;
        }
    }
    pts
}

fn place_labels(boxes: &[Rect], routes: &[Vec<Pt>], edges: &[EdgeSpec]) -> Vec<Option<Rect>> {
    let mut labels: Vec<Option<Rect>> = vec![None; edges.len()];
    let mut placed: Vec<Rect> = Vec::new();
    for (ei, edge) in edges.iter().enumerate() {
        let Some((w, h)) = edge.label else {
            continue;
        };
        let route = &routes[ei];
        let (mid, horizontal) = route_midpoint(route);
        let gap = 4.0;
        let candidates: [Pt; 5] = if horizontal {
            [
                (mid.0 - w / 2.0, mid.1 - h - gap),
                (mid.0 - w / 2.0, mid.1 + gap),
                (mid.0 + gap, mid.1 - h / 2.0),
                (mid.0 - w - gap, mid.1 - h / 2.0),
                (mid.0 - w / 2.0, mid.1 - h / 2.0),
            ]
        } else {
            [
                (mid.0 + gap, mid.1 - h / 2.0),
                (mid.0 - w - gap, mid.1 - h / 2.0),
                (mid.0 - w / 2.0, mid.1 - h - gap),
                (mid.0 - w / 2.0, mid.1 + gap),
                (mid.0 - w / 2.0, mid.1 - h / 2.0),
            ]
        };
        let mut best: Option<(f64, Rect)> = None;
        for &(x, y) in &candidates {
            let cand = Rect { x, y, w, h };
            let node_overlaps = boxes.iter().filter(|b| b.overlaps(&cand)).count();
            let edge_overlaps = routes
                .iter()
                .enumerate()
                .filter(|&(oi, r)| oi != ei && route_enters_box(r, &cand))
                .count();
            let label_overlaps = placed.iter().filter(|b| b.overlaps(&cand)).count();
            let cost =
                node_overlaps as f64 + 0.5 * edge_overlaps as f64 + 2.0 * label_overlaps as f64;
            if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                best = Some((cost, cand));
                if cost == 0.0 {
                    break;
                }
            }
        }
        let chosen = best.map(|(_, r)| r).unwrap_or(Rect {
            x: mid.0,
            y: mid.1,
            w,
            h,
        });
        labels[ei] = Some(chosen);
        placed.push(chosen);
    }
    labels
}

fn route_midpoint(route: &[Pt]) -> (Pt, bool) {
    if route.is_empty() {
        return ((0.0, 0.0), true);
    }
    if route.len() == 1 {
        return (route[0], true);
    }
    let mut total = 0.0;
    for seg in route.windows(2) {
        total += (seg[1].0 - seg[0].0).abs() + (seg[1].1 - seg[0].1).abs();
    }
    let target = total / 2.0;
    let mut acc = 0.0;
    for seg in route.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = (b.0 - a.0).abs() + (b.1 - a.1).abs();
        let horizontal = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
        if acc + len >= target - 1e-9 && len > 0.0 {
            let t = ((target - acc) / len).clamp(0.0, 1.0);
            return ((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), horizontal);
        }
        acc += len;
    }
    (route[route.len() - 1], true)
}

fn route_enters_box(route: &[Pt], box_: &Rect) -> bool {
    route
        .windows(2)
        .any(|seg| segment_enters_box(seg[0], seg[1], box_))
}

fn point_strictly_inside(p: Pt, r: &Rect) -> bool {
    p.0 > r.x + EPS && p.0 < r.right() - EPS && p.1 > r.y + EPS && p.1 < r.bottom() - EPS
}

fn segment_enters_box(a: Pt, b: Pt, r: &Rect) -> bool {
    let x0 = r.x + EPS;
    let x1 = r.right() - EPS;
    let y0 = r.y + EPS;
    let y1 = r.bottom() - EPS;
    if x0 >= x1 || y0 >= y1 {
        return false;
    }
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut tmin = 0.0f64;
    let mut tmax = 1.0f64;
    for (p, q) in [
        (dx, x1 - a.0),
        (-dx, a.0 - x0),
        (dy, y1 - a.1),
        (-dy, a.1 - y0),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > tmax {
                    return false;
                }
                if t > tmin {
                    tmin = t;
                }
            } else {
                if t < tmin {
                    return false;
                }
                if t < tmax {
                    tmax = t;
                }
            }
        }
    }
    tmax >= tmin
}

fn orientation(p: Pt, q: Pt, r: Pt) -> f64 {
    (q.1 - p.1) * (r.0 - p.0) - (q.0 - p.0) * (r.1 - p.1)
}

fn equal_signs(a: f64, b: f64) -> bool {
    (a > 0.0 && b > 0.0) || (a == 0.0 && b == 0.0) || (a < 0.0 && b < 0.0)
}

fn classify_crossing(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let abc = orientation(a, b, c);
    let abd = orientation(a, b, d);
    if equal_signs(abc, abd) {
        return false;
    }
    let cda = orientation(c, d, a);
    let cdb = orientation(c, d, b);
    if equal_signs(cda, cdb) {
        return false;
    }
    if abc != 0.0 && abd != 0.0 && cda != 0.0 && cdb != 0.0 {
        return true;
    }
    if (a.0 == b.0 && (a.0 == c.0 || a.0 == d.0)) || (a.1 == b.1 && (a.1 == c.1 || a.1 == d.1)) {
        return false;
    }
    true
}

fn crossing_count(routes: &[Vec<Pt>]) -> i64 {
    let mut count = 0i64;
    for i in 0..routes.len() {
        for j in i + 1..routes.len() {
            let ra = &routes[i];
            let rb = &routes[j];
            for a in 1..ra.len() {
                for b in 1..rb.len() {
                    if classify_crossing(ra[a - 1], ra[a], rb[b - 1], rb[b]) {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

fn label_penalty(boxes: &[Rect], routes: &[Vec<Pt>], labels: &[Option<Rect>]) -> f64 {
    let mut penalty = 0.0;
    for (ei, label) in labels.iter().enumerate() {
        let Some(label_box) = label else {
            continue;
        };
        let node_overlaps = boxes.iter().filter(|b| b.overlaps(label_box)).count() as f64;
        let edge_overlaps = routes
            .iter()
            .enumerate()
            .filter(|&(oi, r)| oi != ei && route_enters_box(r, label_box))
            .count() as f64;
        let label_overlaps = labels
            .iter()
            .enumerate()
            .filter(|&(oi, other)| {
                oi != ei && oi < ei && other.as_ref().is_some_and(|b| b.overlaps(label_box))
            })
            .count() as f64;
        penalty += node_overlaps + 0.5 * edge_overlaps + 2.0 * label_overlaps;
    }
    penalty
}

fn score_candidate(
    boxes: &[Rect],
    routes: &[Vec<Pt>],
    labels: &[Option<Rect>],
    edges: &[EdgeSpec],
) -> Score {
    let mut hard = 0i64;
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            if boxes[i].overlaps(&boxes[j]) {
                hard += 1;
            }
        }
    }
    for (ei, route) in routes.iter().enumerate() {
        let edge = &edges[ei];
        for (ni, node) in boxes.iter().enumerate() {
            let mut obstructed = false;
            for j in 1..route.len() {
                if j == 1 && ni == edge.u && !point_strictly_inside(route[0], node) {
                    continue;
                }
                if j == route.len() - 1
                    && ni == edge.v
                    && !point_strictly_inside(route[route.len() - 1], node)
                {
                    continue;
                }
                if segment_enters_box(route[j - 1], route[j], node) {
                    obstructed = true;
                    break;
                }
            }
            if obstructed {
                hard += 1;
            }
        }
    }
    let mut penalty = 0.0;
    for route in routes {
        penalty += route.len().saturating_sub(2) as f64 * 0.5;
        for seg in route.windows(2) {
            if seg[0].0 != seg[1].0 && seg[0].1 != seg[1].1 {
                penalty += 3.0;
            }
        }
    }
    penalty += crossing_count(routes) as f64;
    penalty += label_penalty(boxes, routes, labels);

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include = |p: Pt| {
        min_x = min_x.min(p.0);
        max_x = max_x.max(p.0);
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    };
    for b in boxes {
        include((b.x, b.y));
        include((b.right(), b.bottom()));
    }
    for route in routes {
        for &p in route {
            include(p);
        }
    }
    for label in labels.iter().flatten() {
        include((label.x, label.y));
        include((label.right(), label.bottom()));
    }
    let (w, h) = if min_x.is_finite() {
        ((max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
    } else {
        (0.0, 0.0)
    };
    let area = w * h;
    let skew = if w == h || w.max(h) == 0.0 {
        0.0
    } else {
        1.0 - w.min(h) / w.max(h)
    };
    Score {
        hard,
        penalty,
        area,
        skew,
    }
}
