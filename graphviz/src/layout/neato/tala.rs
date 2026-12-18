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
//! 4. Placement optimizer (feature scope): a deterministic per-seed
//!    Freivalds-Glagolev annealing + compaction pass adapted to the layered
//!    rank bands.  Passes, temperature schedule, compaction cadence/factor,
//!    sized-phase work cap, quiet-pass stop, independent Lcg48 streams and the
//!    collision-free move set (cross-axis shifts, sibling reposition between
//!    existing neighbours, sibling swaps and adjacent-rank transposes) follow
//!    d2 placement/tuning.go + stages.go.  The placement objective uses TALA
//!    placementcost-inspired terms (boundary edge length, direction penalty,
//!    bent-edge proxy, straight-line crossing proxy, mirror-symmetry and
//!    alignment rewards).  Rank separation is preserved using the gap constants
//!    above plus a MinRouteNodeClearance/2 collision margin; the final route,
//!    label and candidate score are still computed after optimization and a
//!    seed never publishes a candidate worse than its unoptimized baseline.
//!
//! Optimizer schedule (d2 placement/tuning.go + stages.go): integer-ceil
//! 90*sqrt(n) passes, initial temperature 2*sqrt(n) cooled exponentially to
//! 0.2 (cooling factor (0.2/temp)^(1/passes)), compaction every 9th pass with
//! factor 3 (sizeless phase factor 3, then horizontal/vertical transition
//! inflation, then a sized-phase factor schedule from 3 down to 1), sized-phase
//! work cap 48000/(2*edges) passes, early stop after 20 consecutive quiet
//! sized passes, and up to 10 temperature-0 improving polish passes.  The
//! objective (evaluated with delta updates) sums boundary edge length,
//! 1.5*compassDelta*0.25 direction penalty, a turnCost=0.125*E*maxEdgeLength
//! bent-edge proxy, crossing proxies 0.110592*E*maxEdgeLength per crossing, a
//! mirror-symmetry reward (cellSize per mirrored neighbour pair) and an
//! aligned-edge reward (0.25*cellSize); cellSize follows TALA's
//! ComputeCellSize.  Optimized positions are accepted only when improving or
//! by Metropolis acceptance at the current temperature.
//!
//! 5. Connected-component bin packing and cleanup (P3): the graph is split into
//!    weakly connected components in deterministic input order (self loops do
//!    not connect nodes).  A single-component graph keeps the existing
//!    single-frame path.  Multi-component graphs lay out each component with
//!    the same per-seed pipeline, then pack component content bounding boxes
//!    with shelves using TALA's `IdealGapSize = 150` gap and
//!    `ContainerPadding = 60` outer padding.  Several deterministic orderings
//!    (height/width/area descending, input order) and width limits derived from
//!    aspect-ratio targets around 1.0 are tried; the best near-square footprint
//!    under a TALA-style footprint score wins, then the unified frame is
//!    recentered and normalized.  A deterministic swap/transpose pass traverses
//!    same-rank sibling pairs and adjacent-rank edge pairs, validates rank
//!    spacing/no overlaps, re-routes/scoring, and only commits strictly
//!    improving candidates (ties roll back like the polish passes).
//!
//! Honest deviations from full TALA (documented scope): the free 2D point-grid
//! annealing optimizer is adapted to rank bands (nodes move along the cross
//! axis; rank bands shift along flow axis during compaction), prescale/side-port
//! spreading (multiple edges from one side share a centre port), component
//! packing uses deterministic shelf layouts with aspect-target sweeps rather
//! than TALA's full corner-candidate 2D packer, swap/transpose is a conservative
//! single-node sibling/corner pass without full subtree relocation, labels'
//! padding/collision repair optimizer, OVG port grids with 3 ports/side,
//! slingshot/quick-route accelerators, crossing-aware routing cost, curve/spline
//! post-processing, containers/clusters/sequences/grids/tables/icons, loops
//! beyond a simple right-side rectangular loop, and exact D2 pixel parity are
//! not ported.
//! Rendering goes through the neato scaffold with supplied splines/labels and
//! \`overlap=true\` so graphviz does not move the TALA coordinates.
use crate::cgraph::model::{AttrCat, Bezier, Graph, Spline};
use crate::common::rng::Lcg48;
use crate::common::shape::POINTS_PER_INCH;
use crate::layout::neato::router::RouterTables;
use crate::layout::{LayoutFailure, SuppliedRoutes};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

const NODE_GAP: f64 = 20.0;
const CONNECTED_NODE_GAP: f64 = 60.0;
const CONTAINER_PADDING: f64 = 60.0;
const MIN_PORT_CLEARANCE: f64 = 20.0;
const SIDE_EDGE_SPACING: f64 = 40.0;
const POLISH_SNAP_TOLERANCE: f64 = 4.0;
const MIN_ROUTE_NODE_CLEARANCE: f64 = 20.0;
const IDEAL_GAP_SIZE: f64 = 150.0;
const MAX_SEEDS: usize = 16;
const MAX_SEED_ENTRIES: usize = 64;
const DEFAULT_SEEDS: &str = "1,2,3";
const EPS: f64 = 1e-7;

// Placement optimizer tuning constants mirror d2 placement/tuning.go.
const OPT_NODE_PLACEMENT_ITERATIONS: f64 = 90.0;
const OPT_COMPACTION_FACTOR: f64 = 3.0;
const OPT_COMPACTION_ITERATION: usize = 9;
const OPT_MAX_SIZED_PHASE_WORK: usize = 48_000;
const OPT_MAX_QUIET_SIZED_PASSES: usize = 20;
const OPT_FINAL_TEMPERATURE: f64 = 0.2;
const OPT_SWAP_NEIGHBOURHOOD: usize = 6;
const OPT_FINAL_POLISH_PASSES: usize = 10;
const OPT_MAX_COORD: f64 = 1.0e6;
const OPT_ALIGN_EPS: f64 = 0.5;
// placementcost weights (d2 internal/placementcost/geometry.go, graph.go).
const OPT_CROSSING_COST_WEIGHT: f64 = 0.110592;
const OPT_TURN_COST_FACTOR: f64 = 0.125;
const OPT_DIRECTION_FACTOR: f64 = 1.5;
const OPT_DIRECTION_DELTA_FACTOR: f64 = 0.25;
const OPT_ALIGNMENT_REWARD_FACTOR: f64 = 0.25;
const OPT_SYMMETRY_REWARD_FACTOR: f64 = 1.0;
const OPT_BENT_EDGE_WEIGHT: f64 = 1.0;
// Independent per-seed Lcg48 stream domain tags.
const STREAM_PLACEMENT: u64 = 0x5441_4c41_0000_0001;
const STREAM_COMPACTION: u64 = 0x5441_4c41_0000_0002;
const STREAM_JITTER: u64 = 0x5441_4c41_0000_0003;
// Packing / swap footprint tuning (P3).
const PACK_ASPECT_TARGETS: [f64; 5] = [0.65, 0.8, 1.0, 1.25, 1.6];
const PACK_WIDTH_FACTORS: [f64; 3] = [0.85, 1.0, 1.15];
const PACK_FOOTPRINT_TARGET: f64 = 1.0;
const PACK_FREE_ASPECT: f64 = 1.25;
const PACK_GENTLE_SLOPE: f64 = 0.08;
const PACK_EXCESS_WEIGHT: f64 = 0.50;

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

#[derive(Clone)]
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

    let components = connected_components(n_nodes, &edges);
    let mut best: Option<Candidate> = None;
    for &seed in &seeds {
        let candidate = layout_attempt(&node_specs, &edges, direction, seed, &components);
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
    normalize_boxes(&mut boxes);

    let baseline_boxes = boxes.clone();
    let optimized_boxes =
        optimize_placement(&baseline_boxes, node_specs, edges, direction, &rank, seed);
    let mut optimized_boxes = optimized_boxes;
    normalize_boxes(&mut optimized_boxes);
    // P2 geometry polish runs after the P1 placement optimizer and before the
    // final routing/scoring pass.  Every pass is deterministic and accepted
    // only when the TALA candidate objective does not worsen; otherwise the
    // best snapshot is kept (rollback).
    let polished = polish_geometry(&optimized_boxes, edges, direction, &rank);
    let baseline = finish_candidate(baseline_boxes, edges, direction);
    // Keep the candidate score contract (hard defects, soft penalty, balanced
    // area): only publish the polished placement when it beats the unoptimized
    // baseline for this seed (ties keep the baseline deterministically).
    let chosen = if compare_scores(&polished.score, &baseline.score) == Ordering::Less {
        polished
    } else {
        baseline
    };
    // P3 swap/transpose cleanup runs after optimization/polish.  Every trial is
    // re-routed and validated for rank spacing/no overlaps; only strictly
    // improving candidates are published, otherwise the input is kept.
    apply_swap_transpose(chosen, edges, direction, &rank)
}

fn connected_components(n: usize, edges: &[EdgeSpec]) -> Vec<Vec<usize>> {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if edge.u != edge.v {
            adj[edge.u].push(edge.v);
            adj[edge.v].push(edge.u);
        }
    }
    let mut seen = vec![false; n];
    let mut components = Vec::new();
    for start in 0..n {
        if seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let mut comp = Vec::new();
        while let Some(u) = stack.pop() {
            comp.push(u);
            for &v in &adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    stack.push(v);
                }
            }
        }
        comp.sort_unstable();
        components.push(comp);
    }
    components
}

struct ComponentLayout {
    nodes: Vec<usize>,
    edge_slots: Vec<usize>,
    candidate: Candidate,
    bounds: Rect,
}

fn layout_attempt(
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
    direction: Direction,
    seed: i64,
    components: &[Vec<usize>],
) -> Candidate {
    if components.len() <= 1 {
        return layout_seed(node_specs, edges, direction, seed);
    }
    let n = node_specs.len();
    let mut remap = vec![usize::MAX; n];
    let mut layouts = Vec::with_capacity(components.len());
    for comp in components {
        for (li, &global) in comp.iter().enumerate() {
            remap[global] = li;
        }
        let comp_specs: Vec<NodeSpec> = comp.iter().map(|&global| node_specs[global]).collect();
        let mut comp_edges = Vec::new();
        let mut edge_slots = Vec::new();
        for (slot, edge) in edges.iter().enumerate() {
            if remap[edge.u] != usize::MAX && remap[edge.v] != usize::MAX {
                comp_edges.push(EdgeSpec {
                    global: edge.global,
                    u: remap[edge.u],
                    v: remap[edge.v],
                    label: edge.label,
                });
                edge_slots.push(slot);
            }
        }
        let candidate = layout_seed(&comp_specs, &comp_edges, direction, seed);
        let bounds = candidate_content_bounds(&candidate);
        layouts.push(ComponentLayout {
            nodes: comp.clone(),
            edge_slots,
            candidate,
            bounds,
        });
        for &global in comp {
            remap[global] = usize::MAX;
        }
    }
    pack_component_layouts(layouts, edges)
}

fn candidate_content_bounds(candidate: &Candidate) -> Rect {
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
    for b in &candidate.boxes {
        include((b.x, b.y));
        include((b.right(), b.bottom()));
    }
    for route in &candidate.routes {
        for &p in route {
            include(p);
        }
    }
    for label in candidate.labels.iter().flatten() {
        include((label.x, label.y));
        include((label.right(), label.bottom()));
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
    }
    Rect {
        x: min_x,
        y: min_y,
        w: (max_x - min_x).max(0.0),
        h: (max_y - min_y).max(0.0),
    }
}

fn component_orderings(layouts: &[ComponentLayout]) -> Vec<Vec<usize>> {
    let count = layouts.len();
    let mut orders = Vec::new();
    let mut push = |order: Vec<usize>| {
        if !orders.contains(&order) {
            orders.push(order);
        }
    };
    let mut by_height: Vec<usize> = (0..count).collect();
    by_height.sort_by(|&a, &b| {
        layouts[b]
            .bounds
            .h
            .total_cmp(&layouts[a].bounds.h)
            .then_with(|| a.cmp(&b))
    });
    push(by_height);
    let mut by_width: Vec<usize> = (0..count).collect();
    by_width.sort_by(|&a, &b| {
        layouts[b]
            .bounds
            .w
            .total_cmp(&layouts[a].bounds.w)
            .then_with(|| a.cmp(&b))
    });
    push(by_width);
    let mut by_area: Vec<usize> = (0..count).collect();
    by_area.sort_by(|&a, &b| {
        let area_a = layouts[a].bounds.w * layouts[a].bounds.h;
        let area_b = layouts[b].bounds.w * layouts[b].bounds.h;
        area_b.total_cmp(&area_a).then_with(|| a.cmp(&b))
    });
    push(by_area);
    push((0..count).collect());
    orders
}

fn shelf_pack(
    order: &[usize],
    layouts: &[ComponentLayout],
    width_limit: f64,
) -> (Vec<(f64, f64)>, f64, f64) {
    let count = layouts.len();
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut row_widths: Vec<f64> = Vec::new();
    for &idx in order {
        let w = layouts[idx].bounds.w;
        let mut placed = false;
        for r in 0..rows.len() {
            let needed = if rows[r].is_empty() {
                w
            } else {
                row_widths[r] + IDEAL_GAP_SIZE + w
            };
            if needed <= width_limit + EPS {
                rows[r].push(idx);
                row_widths[r] = needed;
                placed = true;
                break;
            }
        }
        if !placed {
            rows.push(vec![idx]);
            row_widths.push(w);
        }
    }
    let max_row_w = row_widths.iter().copied().fold(0.0f64, f64::max);
    let mut positions = vec![(0.0, 0.0); count];
    let mut y = CONTAINER_PADDING;
    for (r, row) in rows.iter().enumerate() {
        let row_h = row
            .iter()
            .map(|&idx| layouts[idx].bounds.h)
            .fold(0.0f64, f64::max);
        let mut x = CONTAINER_PADDING;
        for &idx in row {
            positions[idx] = (x, y);
            x += layouts[idx].bounds.w + IDEAL_GAP_SIZE;
        }
        y += row_h;
        if r + 1 < rows.len() {
            y += IDEAL_GAP_SIZE;
        }
    }
    let frame_w = max_row_w + 2.0 * CONTAINER_PADDING;
    let frame_h = y + CONTAINER_PADDING;
    (positions, frame_w, frame_h)
}

/// TALA-style footprint score with an aspect target near 1.0: area is primary
/// and extreme landscape/portrait ratios get a smooth log-slope plus squared
/// excess penalty so disconnected packing prefers compact near-square frames.
fn packing_footprint_score(w: f64, h: f64) -> f64 {
    if !w.is_finite() || !h.is_finite() || w < 0.0 || h < 0.0 {
        return f64::INFINITY;
    }
    if w == 0.0 || h == 0.0 {
        return w + h;
    }
    let area = w * h;
    let ratio = w / h;
    let d = (ratio / PACK_FOOTPRINT_TARGET).ln();
    let extreme = ratio.max(1.0 / ratio);
    let excess = (extreme - PACK_FREE_ASPECT).max(0.0);
    area * (1.0 + PACK_GENTLE_SLOPE * d.abs() + PACK_EXCESS_WEIGHT * excess * excess)
}

fn rescale_packed_geometry(
    boxes: &mut [Rect],
    routes: &mut [Vec<Pt>],
    labels: &mut [Option<Rect>],
) {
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
    for b in boxes.iter() {
        include((b.x, b.y));
        include((b.right(), b.bottom()));
    }
    for route in routes.iter() {
        for &p in route {
            include(p);
        }
    }
    for label in labels.iter().flatten() {
        include((label.x, label.y));
        include((label.right(), label.bottom()));
    }
    if !min_x.is_finite() {
        return;
    }
    let dx = -(min_x + max_x) / 2.0;
    let dy = -(min_y + max_y) / 2.0;
    for b in boxes.iter_mut() {
        b.x += dx;
        b.y += dy;
    }
    for route in routes.iter_mut() {
        for p in route.iter_mut() {
            p.0 += dx;
            p.1 += dy;
        }
    }
    for label in labels.iter_mut().flatten() {
        label.x += dx;
        label.y += dy;
    }
}

fn pack_component_layouts(layouts: Vec<ComponentLayout>, edges: &[EdgeSpec]) -> Candidate {
    let count = layouts.len();
    let orders = component_orderings(&layouts);
    let total_area: f64 = layouts
        .iter()
        .map(|l| (l.bounds.w + IDEAL_GAP_SIZE) * (l.bounds.h + IDEAL_GAP_SIZE))
        .sum::<f64>()
        .max(1.0);
    let base = total_area.sqrt();
    let mut best: Option<(f64, Vec<(f64, f64)>)> = None;
    for order in &orders {
        for &aspect in &PACK_ASPECT_TARGETS {
            for &factor in &PACK_WIDTH_FACTORS {
                let limit = base * aspect.sqrt() * factor;
                let (positions, frame_w, frame_h) = shelf_pack(order, &layouts, limit);
                let footprint = packing_footprint_score(frame_w, frame_h);
                let better = match &best {
                    None => true,
                    Some((current, _)) => footprint < *current - 1e-9,
                };
                if better {
                    best = Some((footprint, positions));
                }
            }
        }
    }
    let positions = best
        .map(|(_, positions)| positions)
        .unwrap_or_else(|| vec![(0.0, 0.0); count]);
    let n_nodes: usize = layouts.iter().map(|l| l.nodes.len()).sum();
    let mut boxes = vec![
        Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        n_nodes
    ];
    let mut routes: Vec<Vec<Pt>> = vec![Vec::new(); edges.len()];
    let mut labels: Vec<Option<Rect>> = vec![None; edges.len()];
    for (ci, layout) in layouts.iter().enumerate() {
        let (target_x, target_y) = positions[ci];
        let dx = target_x - layout.bounds.x;
        let dy = target_y - layout.bounds.y;
        for (li, &global) in layout.nodes.iter().enumerate() {
            let b = layout.candidate.boxes[li];
            boxes[global] = Rect {
                x: b.x + dx,
                y: b.y + dy,
                w: b.w,
                h: b.h,
            };
        }
        for (k, &slot) in layout.edge_slots.iter().enumerate() {
            routes[slot] = layout.candidate.routes[k]
                .iter()
                .map(|&(x, y)| (x + dx, y + dy))
                .collect();
            labels[slot] = layout.candidate.labels[k].map(|l| Rect {
                x: l.x + dx,
                y: l.y + dy,
                w: l.w,
                h: l.h,
            });
        }
    }
    rescale_packed_geometry(&mut boxes, &mut routes, &mut labels);
    let score = score_candidate(&boxes, &routes, &labels, edges);
    Candidate {
        boxes,
        routes,
        labels,
        score,
    }
}

fn normalize_boxes(boxes: &mut [Rect]) {
    if boxes.is_empty() {
        return;
    }
    let bx = boxes.iter().map(|b| b.x).fold(f64::INFINITY, f64::min);
    let by = boxes.iter().map(|b| b.y).fold(f64::INFINITY, f64::min);
    for b in boxes {
        b.x -= bx;
        b.y -= by;
    }
}

fn finish_candidate(boxes: Vec<Rect>, edges: &[EdgeSpec], direction: Direction) -> Candidate {
    let max_edge_len = max_edge_length(&boxes, edges);
    let turn_cost = 0.125 * edges.len() as f64 * max_edge_len;
    let edge_ports = assign_edge_ports(&boxes, edges, direction);
    let routes: Vec<Vec<Pt>> = edges
        .iter()
        .enumerate()
        .map(|(ei, edge)| route_edge(&boxes, edge, &edge_ports[ei], direction, turn_cost))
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

fn flow_start(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.y } else { b.x }
}

fn flow_end(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.bottom() } else { b.right() }
}

fn cross_start(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.x } else { b.y }
}

fn cross_end(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.right() } else { b.bottom() }
}

fn cross_center(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.cx() } else { b.cy() }
}

fn cross_extent(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.w } else { b.h }
}

fn set_cross_center(b: &mut Rect, vertical: bool, center: f64) {
    if vertical {
        b.x = center - b.w / 2.0;
    } else {
        b.y = center - b.h / 2.0;
    }
}

fn shift_box_flow(b: &mut Rect, vertical: bool, delta: f64) {
    if vertical {
        b.y += delta;
    } else {
        b.x += delta;
    }
}

fn shift_box_cross(b: &mut Rect, vertical: bool, delta: f64) {
    if vertical {
        b.x += delta;
    } else {
        b.y += delta;
    }
}

fn box_sane(r: &Rect) -> bool {
    r.x.is_finite()
        && r.y.is_finite()
        && r.w.is_finite()
        && r.h.is_finite()
        && r.w >= 0.0
        && r.h >= 0.0
}

/// Validate that boxes keep at least the TALA target gaps and preserve the
/// sibling order of the input placement, rank bands staying separated along
/// the flow axis.
fn boxes_valid_in_order(old: &[Rect], new: &[Rect], ranks: &[usize], vertical: bool) -> bool {
    let n = new.len();
    if old.len() != n || ranks.len() != n {
        return false;
    }
    for b in new {
        if !box_sane(b) {
            return false;
        }
    }
    for i in 0..n {
        for j in i + 1..n {
            if ranks[i] == ranks[j] {
                let i_first = {
                    let (ci, cj) = (
                        cross_center(&old[i], vertical),
                        cross_center(&old[j], vertical),
                    );
                    ci < cj - EPS || ((ci - cj).abs() <= EPS && i < j)
                };
                let separated = if i_first {
                    cross_end(&new[i], vertical) + NODE_GAP <= cross_start(&new[j], vertical) + EPS
                } else {
                    cross_end(&new[j], vertical) + NODE_GAP <= cross_start(&new[i], vertical) + EPS
                };
                if !separated {
                    return false;
                }
            } else {
                let separated = flow_end(&new[i], vertical) + CONNECTED_NODE_GAP
                    <= flow_start(&new[j], vertical) + EPS
                    || flow_end(&new[j], vertical) + CONNECTED_NODE_GAP
                        <= flow_start(&new[i], vertical) + EPS;
                if !separated {
                    return false;
                }
            }
        }
    }
    true
}

fn boxes_changed(a: &[Rect], b: &[Rect]) -> bool {
    a.iter()
        .zip(b)
        .any(|(x, y)| (x.x - y.x).abs() > 1e-9 || (x.y - y.y).abs() > 1e-9)
}

/// Collapse excessive empty gaps toward the TALA targets: `ConnectedNodeGap`
/// between adjacent rank bands along the flow axis and `NodeGap` between
/// siblings within each rank, each without changing sibling order or
/// introducing overlaps.  Rank rows are recentered after cross compaction so
/// their original symmetry/alignment axis is preserved.
fn polish_gap_normalization(boxes: &[Rect], ranks: &[usize], vertical: bool) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n == 0 {
        return next;
    }
    let rank_max = ranks.iter().copied().max().unwrap_or(0);
    let mut rank_groups: Vec<Vec<usize>> = vec![Vec::new(); rank_max + 1];
    for (u, &r) in ranks.iter().enumerate() {
        if r < rank_groups.len() {
            rank_groups[r].push(u);
        }
    }
    // Flow-axis rank bands: collapse excessive gaps to ConnectedNodeGap.
    let mut bands: Vec<(usize, f64, f64)> = Vec::new();
    for (r, group) in rank_groups.iter().enumerate() {
        if group.is_empty() {
            continue;
        }
        let start = group
            .iter()
            .map(|&u| flow_start(&next[u], vertical))
            .fold(f64::INFINITY, f64::min);
        let end = group
            .iter()
            .map(|&u| flow_end(&next[u], vertical))
            .fold(f64::NEG_INFINITY, f64::max);
        bands.push((r, start, end));
    }
    bands.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let mut prev_end: Option<f64> = None;
    for (r, start, mut end) in bands {
        if let Some(prev) = prev_end {
            let target = prev + CONNECTED_NODE_GAP;
            if start > target + EPS {
                let delta = target - start;
                for &u in &rank_groups[r] {
                    shift_box_flow(&mut next[u], vertical, delta);
                }
                end += delta;
            }
        }
        prev_end = Some(end);
    }
    // Cross-axis sibling gaps: collapse excessive gaps to NodeGap and keep
    // the rank centred around its prior cross bounding-box centre.
    for group in &rank_groups {
        if group.len() < 2 {
            continue;
        }
        let old_center = {
            let lo = group
                .iter()
                .map(|&u| cross_start(&next[u], vertical))
                .fold(f64::INFINITY, f64::min);
            let hi = group
                .iter()
                .map(|&u| cross_end(&next[u], vertical))
                .fold(f64::NEG_INFINITY, f64::max);
            (lo + hi) / 2.0
        };
        let mut ordered = group.clone();
        ordered.sort_by(|&a, &b| {
            cross_start(&next[a], vertical)
                .total_cmp(&cross_start(&next[b], vertical))
                .then_with(|| {
                    cross_center(&next[a], vertical).total_cmp(&cross_center(&next[b], vertical))
                })
                .then_with(|| a.cmp(&b))
        });
        let mut prev_edge: Option<f64> = None;
        for &u in &ordered {
            let start = cross_start(&next[u], vertical);
            if let Some(prev) = prev_edge {
                let desired = prev + NODE_GAP;
                if start > desired + EPS {
                    shift_box_cross(&mut next[u], vertical, desired - start);
                }
            }
            prev_edge = Some(cross_end(&next[u], vertical));
        }
        let new_center = {
            let lo = group
                .iter()
                .map(|&u| cross_start(&next[u], vertical))
                .fold(f64::INFINITY, f64::min);
            let hi = group
                .iter()
                .map(|&u| cross_end(&next[u], vertical))
                .fold(f64::NEG_INFINITY, f64::max);
            (lo + hi) / 2.0
        };
        let shift = old_center - new_center;
        if shift.abs() > EPS {
            for &u in group {
                shift_box_cross(&mut next[u], vertical, shift);
            }
        }
    }
    next
}

/// Normalize spacing between consecutive non-empty rank bands (parallel bands)
/// and collapse empty-rank slack; skipped rank indices or empty bands cannot
/// leave oversized empty spacing behind.
fn polish_parallel_bands(boxes: &[Rect], ranks: &[usize], vertical: bool) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n == 0 {
        return next;
    }
    let mut indices: Vec<usize> = (0..n).collect();
    indices.sort_by(|&a, &b| {
        flow_start(&next[a], vertical)
            .total_cmp(&flow_start(&next[b], vertical))
            .then_with(|| ranks[a].cmp(&ranks[b]))
            .then_with(|| a.cmp(&b))
    });
    struct Band {
        rank: usize,
        members: Vec<usize>,
        start: f64,
        end: f64,
    }
    let mut bands: Vec<Band> = Vec::new();
    for u in indices {
        let r = ranks[u];
        let start = flow_start(&next[u], vertical);
        let end = flow_end(&next[u], vertical);
        if let Some(last) = bands.last_mut() {
            if last.rank == r && (start - last.end).abs() <= EPS * 100.0 + 1e-6 {
                last.members.push(u);
                last.end = last.end.max(end);
                last.start = last.start.min(start);
                continue;
            }
        }
        bands.push(Band {
            rank: r,
            members: vec![u],
            start,
            end,
        });
    }
    let mut prev_end: Option<f64> = None;
    for band in bands {
        let mut start = band.start;
        let mut end = band.end;
        if let Some(prev) = prev_end {
            let target = prev + CONNECTED_NODE_GAP;
            if start > target + EPS {
                let delta = target - start;
                for &u in &band.members {
                    shift_box_flow(&mut next[u], vertical, delta);
                }
                start += delta;
                end += delta;
            }
        }
        let _ = start;
        prev_end = Some(end);
    }
    next
}

/// Center each parent over its direct children along the perpendicular axis
/// (bottom-up so single-child chains propagate to their root).
fn polish_axis_alignment(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    ranks: &[usize],
    vertical: bool,
) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n == 0 {
        return next;
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if edge.u == edge.v {
            continue;
        }
        if ranks[edge.v] == ranks[edge.u] + 1 && !children[edge.u].contains(&edge.v) {
            children[edge.u].push(edge.v);
        }
    }
    let max_rank = ranks.iter().copied().max().unwrap_or(0);
    for r in (0..max_rank).rev() {
        let mut rank_nodes: Vec<usize> = (0..n).filter(|&u| ranks[u] == r).collect();
        rank_nodes.sort_unstable();
        for u in rank_nodes {
            let kids = &children[u];
            if kids.is_empty() {
                continue;
            }
            let lo = kids
                .iter()
                .map(|&v| cross_start(&next[v], vertical))
                .fold(f64::INFINITY, f64::min);
            let hi = kids
                .iter()
                .map(|&v| cross_end(&next[v], vertical))
                .fold(f64::NEG_INFINITY, f64::max);
            let target = (lo + hi) / 2.0;
            if (cross_center(&next[u], vertical) - target).abs() <= EPS {
                continue;
            }
            let mut candidate = next.clone();
            set_cross_center(&mut candidate[u], vertical, target);
            if boxes_valid_in_order(&next, &candidate, ranks, vertical) {
                next = candidate;
            }
        }
    }
    next
}

/// Make sibling edge-to-edge gaps equal within each rank, preserving order,
/// rank band and the outer span of the row.
fn polish_equidistance(boxes: &[Rect], ranks: &[usize], vertical: bool) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n < 3 {
        return next;
    }
    let rank_max = ranks.iter().copied().max().unwrap_or(0);
    for r in 0..=rank_max {
        let mut group: Vec<usize> = (0..n).filter(|&u| ranks[u] == r).collect();
        if group.len() < 3 {
            continue;
        }
        group.sort_by(|&a, &b| {
            cross_start(&next[a], vertical)
                .total_cmp(&cross_start(&next[b], vertical))
                .then_with(|| a.cmp(&b))
        });
        let first_start = cross_start(&next[group[0]], vertical);
        let last_end = cross_end(&next[*group.last().unwrap()], vertical);
        let widths: f64 = group
            .iter()
            .map(|&u| cross_extent(&next[u], vertical))
            .sum();
        let gap = ((last_end - first_start - widths) / (group.len() - 1) as f64).max(NODE_GAP);
        let mut cursor = first_start;
        let mut candidate = next.clone();
        for &u in &group {
            let w = cross_extent(&candidate[u], vertical);
            set_cross_center(&mut candidate[u], vertical, cursor + w / 2.0);
            cursor += w + gap;
        }
        if boxes_valid_in_order(&next, &candidate, ranks, vertical) {
            next = candidate;
        }
    }
    next
}

/// Snap near-aligned cross coordinates within a small tolerance (clusters of
/// cross centres up to `POLISH_SNAP_TOLERANCE` apart collapse to their mean).
fn polish_snap_alignment(boxes: &[Rect], ranks: &[usize], vertical: bool) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n < 2 {
        return next;
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        cross_center(&next[a], vertical)
            .total_cmp(&cross_center(&next[b], vertical))
            .then_with(|| a.cmp(&b))
    });
    let mut i = 0usize;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len()
            && cross_center(&next[order[j]], vertical) - cross_center(&next[order[j - 1]], vertical)
                <= POLISH_SNAP_TOLERANCE + EPS
        {
            j += 1;
        }
        if j - i >= 2 {
            let sum: f64 = order[i..j]
                .iter()
                .map(|&u| cross_center(&next[u], vertical))
                .sum();
            let target = sum / (j - i) as f64;
            let mut candidate = next.clone();
            let mut moved = false;
            for &u in &order[i..j] {
                if (cross_center(&candidate[u], vertical) - target).abs() > EPS {
                    set_cross_center(&mut candidate[u], vertical, target);
                    moved = true;
                }
            }
            if moved && boxes_valid_in_order(&next, &candidate, ranks, vertical) {
                next = candidate;
            }
        }
        i = j;
    }
    next
}

/// Probe simple mirror-symmetric sibling subtrees: siblings whose node sizes
/// and descendant subtrees match pairwise are laid out with equal edge gaps
/// mirrored around the parent's perpendicular axis.
fn polish_symmetry_probe(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    ranks: &[usize],
    vertical: bool,
) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n == 0 {
        return next;
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if edge.u == edge.v {
            continue;
        }
        if ranks[edge.v] == ranks[edge.u] + 1 && !children[edge.u].contains(&edge.v) {
            children[edge.u].push(edge.v);
        }
    }
    // Bottom-up subtree signatures: node dimensions + ordered-multiset of
    // child signature ids.
    let mut sig = vec![0usize; n];
    let mut sig_keys: Vec<(i64, i64, Vec<usize>)> = Vec::new();
    let max_rank = ranks.iter().copied().max().unwrap_or(0);
    for r in (0..=max_rank).rev() {
        let mut rank_nodes: Vec<usize> = (0..n).filter(|&u| ranks[u] == r).collect();
        rank_nodes.sort_unstable();
        for u in rank_nodes {
            let mut kid_sigs: Vec<usize> = children[u].iter().map(|&v| sig[v]).collect();
            kid_sigs.sort_unstable();
            let key = (
                (next[u].w * 1000.0).round() as i64,
                (next[u].h * 1000.0).round() as i64,
                kid_sigs,
            );
            let id = sig_keys.iter().position(|k| *k == key).unwrap_or_else(|| {
                sig_keys.push(key.clone());
                sig_keys.len() - 1
            });
            sig[u] = id;
        }
    }
    for u in 0..n {
        let kids = &children[u];
        if kids.len() < 2 {
            continue;
        }
        let mut ordered = kids.clone();
        ordered.sort_by(|&a, &b| {
            cross_start(&next[a], vertical)
                .total_cmp(&cross_start(&next[b], vertical))
                .then_with(|| a.cmp(&b))
        });
        let k = ordered.len();
        let symmetric = (0..k / 2).all(|i| {
            let a = ordered[i];
            let b = ordered[k - 1 - i];
            sig[a] == sig[b]
                && (next[a].w - next[b].w).abs() <= EPS
                && (next[a].h - next[b].h).abs() <= EPS
        });
        if !symmetric {
            continue;
        }
        let axis = cross_center(&next[u], vertical);
        let first_start = cross_start(&next[ordered[0]], vertical);
        let last_end = cross_end(&next[ordered[k - 1]], vertical);
        let widths: f64 = ordered
            .iter()
            .map(|&v| cross_extent(&next[v], vertical))
            .sum();
        let gap = ((last_end - first_start - widths) / (k - 1) as f64).max(NODE_GAP);
        let total = widths + gap * (k - 1) as f64;
        let mut cursor = axis - total / 2.0;
        let mut candidate = next.clone();
        for &v in &ordered {
            let w = cross_extent(&candidate[v], vertical);
            set_cross_center(&mut candidate[v], vertical, cursor + w / 2.0);
            cursor += w + gap;
        }
        if boxes_valid_in_order(&next, &candidate, ranks, vertical) {
            next = candidate;
        }
    }
    next
}

fn consider_polish_candidate(
    current: &mut Vec<Rect>,
    best: &mut Candidate,
    candidate: Vec<Rect>,
    edges: &[EdgeSpec],
    direction: Direction,
    ranks: &[usize],
    vertical: bool,
) {
    if candidate.len() != current.len() || !boxes_changed(current, &candidate) {
        return;
    }
    if !boxes_valid_in_order(current, &candidate, ranks, vertical) {
        return;
    }
    let scored = finish_candidate(candidate.clone(), edges, direction);
    if compare_scores(&scored.score, &best.score) != Ordering::Greater {
        *current = candidate;
        *best = scored;
    }
}

/// Deterministic per-seed geometry polish chain.  Runs after P1 placement
/// optimization, before final routing/scoring, and accepts each pass only when
/// the candidate score does not worsen (otherwise rolls back to the best
/// snapshot kept so far).
fn polish_geometry(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    direction: Direction,
    ranks: &[usize],
) -> Candidate {
    let vertical = direction.vertical();
    let mut current = boxes.to_vec();
    let mut best = finish_candidate(current.clone(), edges, direction);
    let passes: [fn(&[Rect], &[EdgeSpec], &[usize], bool) -> Vec<Rect>; 7] = [
        |b, _e, r, v| polish_gap_normalization(b, r, v),
        |b, _e, r, v| polish_parallel_bands(b, r, v),
        polish_symmetry_probe,
        |b, _e, r, v| polish_equidistance(b, r, v),
        polish_axis_alignment,
        |b, _e, r, v| polish_snap_alignment(b, r, v),
        |b, _e, r, v| polish_gap_normalization(b, r, v),
    ];
    for pass in passes {
        let candidate = pass(&current, edges, ranks, vertical);
        consider_polish_candidate(
            &mut current,
            &mut best,
            candidate,
            edges,
            direction,
            ranks,
            vertical,
        );
    }
    best
}

fn route_total_length(routes: &[Vec<Pt>]) -> f64 {
    let mut total = 0.0;
    for route in routes {
        for seg in route.windows(2) {
            total += (seg[1].0 - seg[0].0).abs() + (seg[1].1 - seg[0].1).abs();
        }
    }
    total
}

/// Unordered TALA spacing validation for swap/transpose trials: rank siblings
/// keep at least NodeGap on the cross axis and distinct ranks keep at least
/// ConnectedNodeGap on the flow axis (which also guarantees no node overlap).
fn boxes_valid_spacing(boxes: &[Rect], ranks: &[usize], vertical: bool) -> bool {
    if boxes.len() != ranks.len() {
        return false;
    }
    for b in boxes {
        if !box_sane(b) {
            return false;
        }
    }
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            let separated = if ranks[i] == ranks[j] {
                cross_end(&boxes[i], vertical) + NODE_GAP <= cross_start(&boxes[j], vertical) + EPS
                    || cross_end(&boxes[j], vertical) + NODE_GAP
                        <= cross_start(&boxes[i], vertical) + EPS
            } else {
                flow_end(&boxes[i], vertical) + CONNECTED_NODE_GAP
                    <= flow_start(&boxes[j], vertical) + EPS
                    || flow_end(&boxes[j], vertical) + CONNECTED_NODE_GAP
                        <= flow_start(&boxes[i], vertical) + EPS
            };
            if !separated {
                return false;
            }
        }
    }
    true
}

fn swap_cross_centers(boxes: &mut [Rect], a: usize, b: usize, vertical: bool) {
    let ca = cross_center(&boxes[a], vertical);
    let cb = cross_center(&boxes[b], vertical);
    set_cross_center(&mut boxes[a], vertical, cb);
    set_cross_center(&mut boxes[b], vertical, ca);
}

fn swap_top_left(boxes: &mut [Rect], a: usize, b: usize) {
    let (xa, ya) = (boxes[a].x, boxes[a].y);
    let (xb, yb) = (boxes[b].x, boxes[b].y);
    boxes[a].x = xb;
    boxes[a].y = yb;
    boxes[b].x = xa;
    boxes[b].y = ya;
}

fn improves_without_worsening(trial: &Candidate, best: &Candidate) -> bool {
    match compare_scores(&trial.score, &best.score) {
        Ordering::Less => true,
        Ordering::Equal => {
            route_total_length(&trial.routes) + EPS < route_total_length(&best.routes)
        }
        Ordering::Greater => false,
    }
}

/// Deterministic swap/transpose cleanup (P3):
/// - same-rank sibling swaps try each node's nearest same-rank neighbours (up
///   to OPT_SWAP_NEIGHBOURHOOD) with both a cross-centre exchange and a plain
///   top-left exchange, accepting only spacing-valid strictly improving trials;
/// - adjacent-rank transpose tries the parent/child pair of each edge whose
///   ranks differ by one, exchanging cross positions while preserving flow
///   band coordinates (rank-preserving corner transpose) under the same gate.
/// Trials are re-routed/scored; rejected or tied moves roll back to the last
/// published candidate.
fn apply_swap_transpose(
    candidate: Candidate,
    edges: &[EdgeSpec],
    direction: Direction,
    ranks: &[usize],
) -> Candidate {
    let n = candidate.boxes.len();
    if n <= 1 || edges.is_empty() {
        return candidate;
    }
    let vertical = direction.vertical();
    let mut current = candidate.boxes.clone();
    let mut best = candidate;
    let mut seen_pairs: Vec<(usize, usize)> = Vec::new();
    for i in 0..n {
        let mut candidates: Vec<(f64, usize)> = (0..n)
            .filter(|&j| j != i && ranks[j] == ranks[i])
            .map(|j| {
                let dx = current[j].cx() - current[i].cx();
                let dy = current[j].cy() - current[i].cy();
                (dx * dx + dy * dy, j)
            })
            .collect();
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, j) in candidates.into_iter().take(OPT_SWAP_NEIGHBOURHOOD) {
            let pair = (i.min(j), i.max(j));
            if seen_pairs.contains(&pair) {
                continue;
            }
            seen_pairs.push(pair);
            for variant in 0..2 {
                let mut trial_boxes = current.clone();
                if variant == 0 {
                    swap_cross_centers(&mut trial_boxes, i, j, vertical);
                } else {
                    swap_top_left(&mut trial_boxes, i, j);
                }
                if !boxes_changed(&current, &trial_boxes)
                    || !boxes_valid_spacing(&trial_boxes, ranks, vertical)
                {
                    continue;
                }
                let trial = finish_candidate(trial_boxes.clone(), edges, direction);
                if improves_without_worsening(&trial, &best) {
                    current = trial_boxes;
                    best = trial;
                }
            }
        }
    }
    let mut seen_transpose: Vec<(usize, usize)> = Vec::new();
    for edge in edges {
        if edge.u == edge.v {
            continue;
        }
        if ranks[edge.u].abs_diff(ranks[edge.v]) != 1 {
            continue;
        }
        let pair = (edge.u.min(edge.v), edge.u.max(edge.v));
        if seen_transpose.contains(&pair) {
            continue;
        }
        seen_transpose.push(pair);
        let mut trial_boxes = current.clone();
        swap_cross_centers(&mut trial_boxes, edge.u, edge.v, vertical);
        if !boxes_changed(&current, &trial_boxes)
            || !boxes_valid_spacing(&trial_boxes, ranks, vertical)
        {
            continue;
        }
        let trial = finish_candidate(trial_boxes.clone(), edges, direction);
        if improves_without_worsening(&trial, &best) {
            current = trial_boxes;
            best = trial;
        }
    }
    best
}

fn derive_stream_seed(seed: i64, tag: u64) -> i64 {
    let mut z = (seed as u64) ^ tag.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31)) as i64
}

fn shuffle_fisher_yates<T>(values: &mut [T], rng: &mut Lcg48) {
    for i in (1..values.len()).rev() {
        let j = ((rng.next_f64() * (i + 1) as f64).floor() as usize).min(i);
        values.swap(i, j);
    }
}

fn median_of(values: &mut [f64]) -> f64 {
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}

fn compass_delta(first: i32, second: i32) -> i32 {
    let mut delta = second - first;
    if delta > 4 {
        delta -= 8;
    } else if delta < -4 {
        delta += 8;
    }
    delta
}

fn opposite_signs(a: f64, b: f64) -> bool {
    (a > EPS && b < -EPS) || (a < -EPS && b > EPS)
}

fn proper_cross(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let o1 = orientation(a, b, c);
    let o2 = orientation(a, b, d);
    if !opposite_signs(o1, o2) {
        return false;
    }
    let o3 = orientation(c, d, a);
    let o4 = orientation(c, d, b);
    opposite_signs(o3, o4)
}

/// Deterministic TALA-like placement optimizer for the layered boxes.
///
/// The optimizer runs inside each seed attempt before routing/scoring and
/// returns the best placement it visited (the unoptimized input when no
/// improving placement exists).  It preserves rank membership and the
/// TALA gap policy: siblings keep at least `NodeGap` (20, also the
/// `MinRouteNodeClearance` routing margin, tested as boxes expanded by half
/// the clearance) and different ranks keep at least `ConnectedNodeGap` (60)
/// along the flow axis.
struct PlacementOptimizer<'a> {
    edges: &'a [EdgeSpec],
    nbrs: Vec<Vec<usize>>,
    ranks: Vec<usize>,
    rank_cross_anchor: Vec<f64>,
    flow_vertical: bool,
    cell_unit: f64,
    pref_compass: i32,
    turn_unit: f64,
    crossing_unit: f64,
    alignment_reward: f64,
    symmetry_unit: f64,
}

impl<'a> PlacementOptimizer<'a> {
    fn new(
        specs: &'a [NodeSpec],
        edges: &'a [EdgeSpec],
        direction: Direction,
        ranks: &[usize],
        boxes: &[Rect],
    ) -> Self {
        let n = specs.len();
        let mut nbrs: Vec<Vec<usize>> = vec![Vec::new(); n];
        for edge in edges {
            if edge.u != edge.v {
                nbrs[edge.u].push(edge.v);
                nbrs[edge.v].push(edge.u);
            }
        }
        for list in &mut nbrs {
            list.sort_unstable();
            list.dedup();
        }
        let flow_vertical = direction.vertical();
        let min_len = specs
            .iter()
            .map(|s| s.w.min(s.h))
            .fold(f64::INFINITY, f64::min);
        let max_len = specs.iter().map(|s| s.w.max(s.h)).fold(0.0f64, f64::max);
        let cell_unit = if max_len < 3.0 * min_len {
            max_len.ceil()
        } else {
            (1.5 * min_len).ceil()
        }
        .max(10.0);
        let rank_count = ranks.iter().copied().max().map_or(0, |r| r + 1);
        let mut cross_sum = vec![0.0f64; rank_count];
        let mut cross_count = vec![0usize; rank_count];
        for (u, b) in boxes.iter().enumerate() {
            let r = ranks[u];
            let cross = if flow_vertical { b.cx() } else { b.cy() };
            cross_sum[r] += cross;
            cross_count[r] += 1;
        }
        let rank_cross_anchor: Vec<f64> = (0..rank_count)
            .map(|r| {
                if cross_count[r] > 0 {
                    cross_sum[r] / cross_count[r] as f64
                } else {
                    0.0
                }
            })
            .collect();
        let max_edge_len = max_edge_length(boxes, edges);
        let edge_count = edges.len() as f64;
        let turn_unit = OPT_TURN_COST_FACTOR * edge_count * max_edge_len;
        let crossing_unit = OPT_CROSSING_COST_WEIGHT * edge_count * max_edge_len;
        let pref_compass = match direction {
            Direction::Down => 4,
            Direction::Up => 0,
            Direction::Right => 2,
            Direction::Left => -2,
        };
        Self {
            edges,
            nbrs,
            ranks: ranks.to_vec(),
            rank_cross_anchor,
            flow_vertical,
            cell_unit,
            pref_compass,
            turn_unit,
            crossing_unit,
            alignment_reward: OPT_ALIGNMENT_REWARD_FACTOR * cell_unit,
            symmetry_unit: OPT_SYMMETRY_REWARD_FACTOR * cell_unit,
        }
    }

    fn cross_center(&self, b: &Rect) -> f64 {
        if self.flow_vertical { b.cx() } else { b.cy() }
    }

    fn cross_start(&self, b: &Rect) -> f64 {
        if self.flow_vertical { b.x } else { b.y }
    }

    fn cross_end(&self, b: &Rect) -> f64 {
        if self.flow_vertical {
            b.right()
        } else {
            b.bottom()
        }
    }

    fn cross_extent(&self, b: &Rect) -> f64 {
        if self.flow_vertical { b.w } else { b.h }
    }

    fn rect_with_cross(&self, old: &Rect, cross_center: f64) -> Rect {
        if self.flow_vertical {
            Rect {
                x: cross_center - old.w / 2.0,
                y: old.y,
                w: old.w,
                h: old.h,
            }
        } else {
            Rect {
                x: old.x,
                y: cross_center - old.h / 2.0,
                w: old.w,
                h: old.h,
            }
        }
    }

    fn rect_sane(r: &Rect) -> bool {
        r.x.is_finite()
            && r.y.is_finite()
            && r.w.is_finite()
            && r.h.is_finite()
            && r.w >= 0.0
            && r.h >= 0.0
            && r.x.abs() <= OPT_MAX_COORD
            && r.y.abs() <= OPT_MAX_COORD
            && r.right().abs() <= OPT_MAX_COORD
            && r.bottom().abs() <= OPT_MAX_COORD
    }

    fn same_rank_separated(&self, a: &Rect, b: &Rect) -> bool {
        // 20pt sibling gap == MinRouteNodeClearance; testing boxes expanded
        // by half the clearance is equivalent to requiring this boundary gap.
        if self.flow_vertical {
            a.right() + NODE_GAP <= b.x + EPS || b.right() + NODE_GAP <= a.x + EPS
        } else {
            a.bottom() + NODE_GAP <= b.y + EPS || b.bottom() + NODE_GAP <= a.y + EPS
        }
    }

    fn diff_rank_separated(&self, a: &Rect, b: &Rect) -> bool {
        if self.flow_vertical {
            a.bottom() + CONNECTED_NODE_GAP <= b.y + EPS
                || b.bottom() + CONNECTED_NODE_GAP <= a.y + EPS
        } else {
            a.right() + CONNECTED_NODE_GAP <= b.x + EPS
                || b.right() + CONNECTED_NODE_GAP <= a.x + EPS
        }
    }

    fn pair_separated(&self, i: usize, a: &Rect, j: usize, b: &Rect) -> bool {
        if self.ranks[i] == self.ranks[j] {
            self.same_rank_separated(a, b)
        } else {
            self.diff_rank_separated(a, b)
        }
    }

    fn node_valid(&self, boxes: &[Rect], i: usize, cand: Rect) -> bool {
        if !Self::rect_sane(&cand) {
            return false;
        }
        for (j, b) in boxes.iter().enumerate() {
            if j != i && !self.pair_separated(i, &cand, j, b) {
                return false;
            }
        }
        true
    }

    fn pair_valid(&self, boxes: &[Rect], changes: &[(usize, Rect)]) -> bool {
        for &(_, cand) in changes {
            if !Self::rect_sane(&cand) {
                return false;
            }
        }
        for &(i, a) in changes {
            for (j, b) in boxes.iter().enumerate() {
                if j == i {
                    continue;
                }
                let other = changes
                    .iter()
                    .find(|&&(idx, _)| idx == j)
                    .map_or(*b, |&(_, r)| r);
                if !self.pair_separated(i, &a, j, &other) {
                    return false;
                }
            }
        }
        true
    }

    fn all_valid(&self, boxes: &[Rect]) -> bool {
        for (i, a) in boxes.iter().enumerate() {
            if !Self::rect_sane(a) {
                return false;
            }
            for (j, b) in boxes.iter().enumerate().skip(i + 1) {
                if !self.pair_separated(i, a, j, b) {
                    return false;
                }
            }
        }
        true
    }

    fn edge_compass(&self, a: &Rect, b: &Rect) -> i32 {
        let dx = b.cx() - a.cx();
        let dy = b.cy() - a.cy();
        if dx.abs() <= EPS && dy.abs() <= EPS {
            return self.pref_compass;
        }
        let angle = dy.atan2(dx);
        let idx =
            ((angle + std::f64::consts::FRAC_PI_2) / std::f64::consts::FRAC_PI_4).round() as i32;
        let idx = idx.rem_euclid(8);
        if idx <= 4 { idx } else { idx - 8 }
    }

    fn edge_cost(&self, boxes: &[Rect], edge: &EdgeSpec) -> f64 {
        if edge.u == edge.v {
            return 0.0;
        }
        let a = &boxes[edge.u];
        let b = &boxes[edge.v];
        let gap = box_gap_distance(a, b);
        let compass = self.edge_compass(a, b);
        let dir_delta = compass_delta(self.pref_compass, compass).abs() as f64;
        let dir_cost = OPT_DIRECTION_FACTOR * dir_delta * OPT_DIRECTION_DELTA_FACTOR;
        let cross_diff = if self.flow_vertical {
            (a.cx() - b.cx()).abs()
        } else {
            (a.cy() - b.cy()).abs()
        };
        if cross_diff <= OPT_ALIGN_EPS {
            gap + dir_cost - self.alignment_reward
        } else {
            gap + dir_cost + self.turn_unit * OPT_BENT_EDGE_WEIGHT
        }
    }

    fn symmetry_node_cost(&self, boxes: &[Rect], u: usize) -> f64 {
        let neigh = &self.nbrs[u];
        if neigh.len() < 2 {
            return 0.0;
        }
        let origin = &boxes[u];
        let tol = NODE_GAP;
        let mut reward = 0.0;
        for ai in 0..neigh.len() {
            for bi in ai + 1..neigh.len() {
                let a = &boxes[neigh[ai]];
                let b = &boxes[neigh[bi]];
                let area_a = a.w * a.h;
                let area_b = b.w * b.h;
                if area_a > 2.0 * area_b || area_b > 2.0 * area_a {
                    continue;
                }
                let mirror_x = ((a.cx() + b.cx()) / 2.0 - origin.cx()).abs() <= tol
                    && (a.cy() - b.cy()).abs() <= tol;
                let mirror_y = ((a.cy() + b.cy()) / 2.0 - origin.cy()).abs() <= tol
                    && (a.cx() - b.cx()).abs() <= tol;
                if mirror_x || mirror_y {
                    reward += 2.0;
                }
            }
        }
        -reward * self.symmetry_unit
    }

    fn edge_segment(&self, boxes: &[Rect], edge: &EdgeSpec) -> (Pt, Pt) {
        let a = &boxes[edge.u];
        let b = &boxes[edge.v];
        ((a.cx(), a.cy()), (b.cx(), b.cy()))
    }

    fn edges_share_endpoint(a: &EdgeSpec, b: &EdgeSpec) -> bool {
        a.u == b.u || a.u == b.v || a.v == b.u || a.v == b.v
    }

    fn crossing_count_all(&self, boxes: &[Rect]) -> i64 {
        let mut count = 0i64;
        for i in 0..self.edges.len() {
            let ei = &self.edges[i];
            if ei.u == ei.v {
                continue;
            }
            let seg_i = self.edge_segment(boxes, ei);
            for j in i + 1..self.edges.len() {
                let ej = &self.edges[j];
                if ej.u == ej.v || Self::edges_share_endpoint(ei, ej) {
                    continue;
                }
                let seg_j = self.edge_segment(boxes, ej);
                if proper_cross(seg_i.0, seg_i.1, seg_j.0, seg_j.1) {
                    count += 1;
                }
            }
        }
        count
    }

    fn global_cost(&self, boxes: &[Rect]) -> f64 {
        let mut cost = 0.0;
        for edge in self.edges {
            cost += self.edge_cost(boxes, edge);
        }
        for u in 0..boxes.len() {
            cost += self.symmetry_node_cost(boxes, u);
        }
        cost + self.crossing_count_all(boxes) as f64 * self.crossing_unit
    }

    fn incident_edges(&self, nodes: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        for (ei, edge) in self.edges.iter().enumerate() {
            if nodes.contains(&edge.u) || nodes.contains(&edge.v) {
                out.push(ei);
            }
        }
        out
    }

    fn affected_centers(&self, nodes: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        for &u in nodes {
            if !out.contains(&u) {
                out.push(u);
            }
            for &v in &self.nbrs[u] {
                if !out.contains(&v) {
                    out.push(v);
                }
            }
        }
        out.sort_unstable();
        out
    }

    fn local_cost(
        &self,
        boxes: &[Rect],
        affected_edges: &[usize],
        affected_centers: &[usize],
    ) -> f64 {
        let mut cost = 0.0;
        for &ei in affected_edges {
            cost += self.edge_cost(boxes, &self.edges[ei]);
        }
        for &u in affected_centers {
            cost += self.symmetry_node_cost(boxes, u);
        }
        let mut crossings = 0i64;
        for &ei in affected_edges {
            let edge_i = &self.edges[ei];
            if edge_i.u == edge_i.v {
                continue;
            }
            let seg_i = self.edge_segment(boxes, edge_i);
            for (ej, edge_j) in self.edges.iter().enumerate() {
                if ej == ei
                    || (affected_edges.binary_search(&ej).is_ok() && ej < ei)
                    || edge_j.u == edge_j.v
                    || Self::edges_share_endpoint(edge_i, edge_j)
                {
                    continue;
                }
                let seg_j = self.edge_segment(boxes, edge_j);
                if proper_cross(seg_i.0, seg_i.1, seg_j.0, seg_j.1) {
                    crossings += 1;
                }
            }
        }
        cost + crossings as f64 * self.crossing_unit
    }

    fn cross_candidates(
        &self,
        boxes: &[Rect],
        i: usize,
        temp: f64,
        sized: bool,
        jitter_rng: &mut Lcg48,
        placement_rng: &mut Lcg48,
    ) -> Vec<f64> {
        let neighbors = &self.nbrs[i];
        if neighbors.is_empty() {
            return Vec::new();
        }
        let old = boxes[i];
        let extent = self.cross_extent(&old);
        let old_cross = self.cross_center(&old);
        let mut neighbor_values: Vec<f64> = neighbors
            .iter()
            .map(|&w| self.cross_center(&boxes[w]))
            .collect();
        let median = median_of(&mut neighbor_values);
        let jitter_amp = temp * if sized { extent } else { self.cell_unit };
        let jitter = -jitter_amp + jitter_rng.next_f64() * (2.0 * jitter_amp);
        // Sibling order defines the rank gap in which i may reposition
        // without changing sibling order or overlapping existing neighbours.
        let mut siblings: Vec<usize> = (0..boxes.len())
            .filter(|&j| j != i && self.ranks[j] == self.ranks[i])
            .collect();
        siblings.sort_by(|&a, &b| {
            self.cross_center(&boxes[a])
                .total_cmp(&self.cross_center(&boxes[b]))
                .then_with(|| a.cmp(&b))
        });
        let slot = siblings.partition_point(|&j| {
            self.cross_center(&boxes[j]) < old_cross - EPS
                || ((self.cross_center(&boxes[j]) - old_cross).abs() <= EPS && j < i)
        });
        let prev_sib = slot
            .checked_sub(1)
            .and_then(|idx| siblings.get(idx).copied());
        let next_sib = siblings.get(slot).copied();
        let lo = prev_sib.map(|p| self.cross_end(&boxes[p]) + NODE_GAP + extent / 2.0);
        let hi = next_sib.map(|n| self.cross_start(&boxes[n]) - NODE_GAP - extent / 2.0);
        let clamp_slot = |x: f64| -> f64 {
            let mut v = x;
            if let Some(l) = lo {
                v = v.max(l);
            }
            if let Some(h) = hi {
                v = v.min(h);
            }
            v
        };
        let mut raw: Vec<f64> = vec![
            old_cross,
            median,
            median + jitter,
            median - self.cell_unit,
            median + self.cell_unit,
            old_cross - self.cell_unit,
            old_cross + self.cell_unit,
        ];
        for &w in neighbors {
            raw.push(self.cross_center(&boxes[w]));
        }
        if let (Some(l), Some(h)) = (lo, hi) {
            if l <= h + EPS {
                raw.push((l + h) / 2.0);
            }
        }
        let mut candidates: Vec<f64> = Vec::with_capacity(raw.len());
        for value in raw {
            let value = clamp_slot(value);
            if value.is_finite() && candidates.iter().all(|c| (c - value).abs() > 1e-6) {
                candidates.push(value);
            }
        }
        shuffle_fisher_yates(&mut candidates, placement_rng);
        candidates
    }
}

struct OptimizerRun<'a> {
    opt: PlacementOptimizer<'a>,
    boxes: Vec<Rect>,
    current_cost: f64,
    best_boxes: Vec<Rect>,
    best_cost: f64,
}

impl<'a> OptimizerRun<'a> {
    fn new(
        boxes: &[Rect],
        specs: &'a [NodeSpec],
        edges: &'a [EdgeSpec],
        direction: Direction,
        ranks: &[usize],
    ) -> Self {
        let opt = PlacementOptimizer::new(specs, edges, direction, ranks, boxes);
        let current_cost = opt.global_cost(boxes);
        Self {
            opt,
            boxes: boxes.to_vec(),
            current_cost,
            best_boxes: boxes.to_vec(),
            best_cost: current_cost,
        }
    }

    fn note_best(&mut self) {
        if self.current_cost + EPS < self.best_cost {
            self.best_cost = self.current_cost;
            self.best_boxes = self.boxes.clone();
        }
    }

    fn accept_delta(&self, delta: f64, temp: f64, rng: &mut Lcg48) -> bool {
        if delta < -EPS {
            return true;
        }
        if delta <= EPS || temp <= EPS {
            return false;
        }
        let energy = temp * self.opt.cell_unit;
        if energy <= EPS {
            return false;
        }
        let probability = (-delta / energy).exp();
        rng.next_f64() < probability
    }

    fn optimize_pass(
        &mut self,
        temp: f64,
        sized: bool,
        placement_rng: &mut Lcg48,
        jitter_rng: &mut Lcg48,
    ) -> bool {
        let n = self.boxes.len();
        let mut order: Vec<usize> = (0..n).collect();
        shuffle_fisher_yates(&mut order, placement_rng);
        let mut changed = false;
        for i in order {
            if self.opt.nbrs[i].is_empty() {
                continue;
            }
            let candidates =
                self.opt
                    .cross_candidates(&self.boxes, i, temp, sized, jitter_rng, placement_rng);
            if candidates.is_empty() {
                continue;
            }
            let affected_edges = self.opt.incident_edges(&[i]);
            let affected_centers = self.opt.affected_centers(&[i]);
            let old_local = self
                .opt
                .local_cost(&self.boxes, &affected_edges, &affected_centers);
            let old_box = self.boxes[i];
            let mut best: Option<(f64, Rect)> = None;
            for cross in candidates {
                let cand = self.opt.rect_with_cross(&old_box, cross);
                if !self.opt.node_valid(&self.boxes, i, cand) {
                    continue;
                }
                if (cand.x - old_box.x).abs() <= 1e-9 && (cand.y - old_box.y).abs() <= 1e-9 {
                    continue;
                }
                self.boxes[i] = cand;
                let new_local =
                    self.opt
                        .local_cost(&self.boxes, &affected_edges, &affected_centers);
                self.boxes[i] = old_box;
                if best.is_none_or(|(c, _)| new_local < c - EPS) {
                    best = Some((new_local, cand));
                }
            }
            let mut moved = false;
            if let Some((new_local, cand)) = best {
                let delta = new_local - old_local;
                if self.accept_delta(delta, temp, placement_rng) {
                    self.boxes[i] = cand;
                    self.current_cost += delta;
                    self.note_best();
                    changed = true;
                    moved = true;
                }
            }
            if !moved && self.try_swap(i, temp, placement_rng) {
                changed = true;
                moved = true;
            }
            if !moved && sized && self.try_transpose(i, temp, placement_rng) {
                changed = true;
            }
        }
        changed
    }

    fn try_swap(&mut self, i: usize, temp: f64, rng: &mut Lcg48) -> bool {
        let ci = self.opt.cross_center(&self.boxes[i]);
        let center = (self.boxes[i].cx(), self.boxes[i].cy());
        let mut candidates: Vec<usize> = (0..self.boxes.len())
            .filter(|&j| j != i && self.opt.ranks[j] == self.opt.ranks[i])
            .collect();
        candidates.sort_by(|&a, &b| {
            let da =
                (self.boxes[a].cx() - center.0).powi(2) + (self.boxes[a].cy() - center.1).powi(2);
            let db =
                (self.boxes[b].cx() - center.0).powi(2) + (self.boxes[b].cy() - center.1).powi(2);
            da.total_cmp(&db).then_with(|| a.cmp(&b))
        });
        candidates.truncate(OPT_SWAP_NEIGHBOURHOOD);
        let mut best: Option<(f64, usize, Rect, Rect)> = None;
        for j in candidates {
            let cj = self.opt.cross_center(&self.boxes[j]);
            let plain_i = self.opt.rect_with_cross(&self.boxes[i], cj);
            let plain_j = self.opt.rect_with_cross(&self.boxes[j], ci);
            let (ci_smart, cj_smart) = if ci <= cj {
                (
                    self.opt.cross_end(&self.boxes[j])
                        - self.opt.cross_extent(&self.boxes[i]) / 2.0,
                    self.opt.cross_start(&self.boxes[i])
                        + self.opt.cross_extent(&self.boxes[j]) / 2.0,
                )
            } else {
                (
                    self.opt.cross_start(&self.boxes[j])
                        + self.opt.cross_extent(&self.boxes[i]) / 2.0,
                    self.opt.cross_end(&self.boxes[i])
                        - self.opt.cross_extent(&self.boxes[j]) / 2.0,
                )
            };
            let smart_i = self.opt.rect_with_cross(&self.boxes[i], ci_smart);
            let smart_j = self.opt.rect_with_cross(&self.boxes[j], cj_smart);
            let affected_edges = self.opt.incident_edges(&[i, j]);
            let affected_centers = self.opt.affected_centers(&[i, j]);
            let old_local = self
                .opt
                .local_cost(&self.boxes, &affected_edges, &affected_centers);
            let old_i = self.boxes[i];
            let old_j = self.boxes[j];
            for (ni, nj) in [(plain_i, plain_j), (smart_i, smart_j)] {
                if !self.opt.pair_valid(&self.boxes, &[(i, ni), (j, nj)]) {
                    continue;
                }
                if (ni.x - old_i.x).abs() <= 1e-9
                    && (ni.y - old_i.y).abs() <= 1e-9
                    && (nj.x - old_j.x).abs() <= 1e-9
                    && (nj.y - old_j.y).abs() <= 1e-9
                {
                    continue;
                }
                self.boxes[i] = ni;
                self.boxes[j] = nj;
                let new_local =
                    self.opt
                        .local_cost(&self.boxes, &affected_edges, &affected_centers);
                self.boxes[i] = old_i;
                self.boxes[j] = old_j;
                let delta = new_local - old_local;
                if best.is_none_or(|(c, _, _, _)| delta < c - EPS) {
                    best = Some((delta, j, ni, nj));
                }
            }
        }
        if let Some((delta, j, ni, nj)) = best {
            if self.accept_delta(delta, temp, rng) {
                self.boxes[i] = ni;
                self.boxes[j] = nj;
                self.current_cost += delta;
                self.note_best();
                return true;
            }
        }
        false
    }

    fn try_transpose(&mut self, i: usize, temp: f64, rng: &mut Lcg48) -> bool {
        let ci = self.opt.cross_center(&self.boxes[i]);
        let center = (self.boxes[i].cx(), self.boxes[i].cy());
        let mut candidates: Vec<usize> = self.opt.nbrs[i]
            .iter()
            .copied()
            .filter(|&j| j != i && self.opt.ranks[j].abs_diff(self.opt.ranks[i]) == 1)
            .collect();
        if candidates.is_empty() {
            return false;
        }
        candidates.sort_by(|&a, &b| {
            let da =
                (self.boxes[a].cx() - center.0).powi(2) + (self.boxes[a].cy() - center.1).powi(2);
            let db =
                (self.boxes[b].cx() - center.0).powi(2) + (self.boxes[b].cy() - center.1).powi(2);
            da.total_cmp(&db).then_with(|| a.cmp(&b))
        });
        candidates.truncate(OPT_SWAP_NEIGHBOURHOOD);
        let mut best: Option<(f64, usize, Rect, Rect)> = None;
        for j in candidates {
            let cj = self.opt.cross_center(&self.boxes[j]);
            let ni = self.opt.rect_with_cross(&self.boxes[i], cj);
            let nj = self.opt.rect_with_cross(&self.boxes[j], ci);
            if !self.opt.pair_valid(&self.boxes, &[(i, ni), (j, nj)]) {
                continue;
            }
            let old_i = self.boxes[i];
            let old_j = self.boxes[j];
            if (ni.x - old_i.x).abs() <= 1e-9
                && (ni.y - old_i.y).abs() <= 1e-9
                && (nj.x - old_j.x).abs() <= 1e-9
                && (nj.y - old_j.y).abs() <= 1e-9
            {
                continue;
            }
            let affected_edges = self.opt.incident_edges(&[i, j]);
            let affected_centers = self.opt.affected_centers(&[i, j]);
            let old_local = self
                .opt
                .local_cost(&self.boxes, &affected_edges, &affected_centers);
            self.boxes[i] = ni;
            self.boxes[j] = nj;
            let new_local = self
                .opt
                .local_cost(&self.boxes, &affected_edges, &affected_centers);
            self.boxes[i] = old_i;
            self.boxes[j] = old_j;
            let delta = new_local - old_local;
            if best.is_none_or(|(c, _, _, _)| delta < c - EPS) {
                best = Some((delta, j, ni, nj));
            }
        }
        if let Some((delta, j, ni, nj)) = best {
            if self.accept_delta(delta, temp, rng) {
                self.boxes[i] = ni;
                self.boxes[j] = nj;
                self.current_cost += delta;
                self.note_best();
                return true;
            }
        }
        false
    }

    fn compact(
        &mut self,
        axis_vertical: bool,
        factor: f64,
        include_sizes: bool,
        transition: bool,
        rng: &mut Lcg48,
    ) -> bool {
        let _ = include_sizes;
        if self.boxes.is_empty() || !factor.is_finite() || factor <= 0.0 {
            return false;
        }
        let factor = factor.max(1.0);
        // Consume the independent compaction stream for deterministic sweep
        // tie breaking (the geometric sweep below is otherwise order-stable).
        let _sweep_draw = rng.next_f64();
        let flow_axis = self.opt.flow_vertical == axis_vertical;
        let mut next = self.boxes.clone();
        let rank_count = self.opt.rank_cross_anchor.len();
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); rank_count];
        for (u, &r) in self.opt.ranks.iter().enumerate() {
            if r < rank_count {
                groups[r].push(u);
            }
        }
        if flow_axis {
            let axis_start = |b: &Rect| if axis_vertical { b.y } else { b.x };
            let axis_end = |b: &Rect| if axis_vertical { b.bottom() } else { b.right() };
            let mut bands: Vec<(usize, f64, f64)> = Vec::new();
            for (r, group) in groups.iter().enumerate() {
                if group.is_empty() {
                    continue;
                }
                let start = group
                    .iter()
                    .map(|&u| axis_start(&next[u]))
                    .fold(f64::INFINITY, f64::min);
                let end = group
                    .iter()
                    .map(|&u| axis_end(&next[u]))
                    .fold(f64::NEG_INFINITY, f64::max);
                bands.push((r, start, end));
            }
            bands.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            let min_gap = CONNECTED_NODE_GAP;
            let mut prev_end: Option<f64> = None;
            for (r, start, mut end) in bands {
                if let Some(prev) = prev_end {
                    let target = prev + min_gap * factor;
                    let shift = if transition {
                        if start < target - EPS {
                            target - start
                        } else {
                            0.0
                        }
                    } else if start > target + EPS {
                        target - start
                    } else {
                        0.0
                    };
                    if shift.abs() > EPS {
                        for &u in &groups[r] {
                            if axis_vertical {
                                next[u].y += shift;
                            } else {
                                next[u].x += shift;
                            }
                        }
                        end += shift;
                    }
                }
                prev_end = Some(end);
            }
        } else {
            let min_gap = NODE_GAP;
            let cross_coord = |b: &Rect| if axis_vertical { b.y } else { b.x };
            let cross_size = |b: &Rect| if axis_vertical { b.h } else { b.w };
            for group in &groups {
                if group.len() < 2 {
                    continue;
                }
                let mut ordered = group.clone();
                ordered.sort_by(|&a, &b| {
                    cross_coord(&next[a])
                        .total_cmp(&cross_coord(&next[b]))
                        .then_with(|| a.cmp(&b))
                });
                let mut prev_edge: Option<f64> = None;
                for &u in &ordered {
                    let old_start = cross_coord(&next[u]);
                    let size = cross_size(&next[u]);
                    let mut new_start = old_start;
                    if let Some(prev) = prev_edge {
                        if transition {
                            let desired = prev + min_gap * factor;
                            if old_start < desired - EPS {
                                new_start = desired;
                            }
                        } else {
                            let desired = prev + min_gap * factor;
                            if old_start > desired + EPS {
                                new_start = desired;
                            }
                        }
                    }
                    let delta = new_start - old_start;
                    if delta.abs() > EPS {
                        if axis_vertical {
                            next[u].y += delta;
                        } else {
                            next[u].x += delta;
                        }
                    }
                    prev_edge = Some(new_start + size);
                }
                // Recenter the rank around its original cross anchor so
                // compaction preserves sibling symmetry and centering.
                let r = self.opt.ranks[group[0]];
                let anchor = self.opt.rank_cross_anchor[r];
                let mean = group
                    .iter()
                    .map(|&u| {
                        if axis_vertical {
                            next[u].cy()
                        } else {
                            next[u].cx()
                        }
                    })
                    .sum::<f64>()
                    / group.len() as f64;
                let shift = anchor - mean;
                if shift.abs() > EPS {
                    for &u in group {
                        if axis_vertical {
                            next[u].y += shift;
                        } else {
                            next[u].x += shift;
                        }
                    }
                }
            }
        }
        if !self.opt.all_valid(&next) {
            return false;
        }
        let changed = next
            .iter()
            .zip(&self.boxes)
            .any(|(a, b)| (a.x - b.x).abs() > 1e-6 || (a.y - b.y).abs() > 1e-6);
        if !changed {
            return false;
        }
        self.boxes = next;
        self.current_cost = self.opt.global_cost(&self.boxes);
        self.note_best();
        true
    }

    fn run(&mut self, seed: i64) -> Vec<Rect> {
        let n = self.boxes.len();
        if n <= 1 || self.opt.edges.is_empty() {
            return self.best_boxes.clone();
        }
        let passes = (OPT_NODE_PLACEMENT_ITERATIONS * (n as f64).sqrt()).ceil() as usize;
        let passes = passes.max(2);
        let mut temp = 2.0 * (n as f64).sqrt();
        let mut cooling = (OPT_FINAL_TEMPERATURE / temp).powf(1.0 / passes as f64);
        let mut placement_rng = Lcg48::new(derive_stream_seed(seed, STREAM_PLACEMENT));
        let mut compaction_rng = Lcg48::new(derive_stream_seed(seed, STREAM_COMPACTION));
        let mut jitter_rng = Lcg48::new(derive_stream_seed(seed, STREAM_JITTER));
        let sizeless_passes = passes / 2;
        let mut axis_vertical = false;
        for i in 0..sizeless_passes {
            self.optimize_pass(temp, false, &mut placement_rng, &mut jitter_rng);
            if i % OPT_COMPACTION_ITERATION == 0 {
                self.compact(
                    axis_vertical,
                    OPT_COMPACTION_FACTOR,
                    false,
                    false,
                    &mut compaction_rng,
                );
                axis_vertical = !axis_vertical;
            }
            temp *= cooling;
        }
        // Transition compactions inflate along both axes before the sized
        // phase, exactly as placeNodesOrthogonally does.
        self.compact(
            false,
            OPT_COMPACTION_FACTOR,
            true,
            true,
            &mut compaction_rng,
        );
        self.compact(true, OPT_COMPACTION_FACTOR, true, true, &mut compaction_rng);
        let first_sized = passes / 2 + 1;
        let mut end_sized = passes;
        let edge_count = self.opt.edges.len();
        if edge_count > 0
            && end_sized.saturating_sub(first_sized) > OPT_MAX_SIZED_PHASE_WORK / (2 * edge_count)
        {
            let sized_passes = (OPT_MAX_SIZED_PHASE_WORK / (2 * edge_count)).max(1);
            end_sized = first_sized + sized_passes;
            cooling = (OPT_FINAL_TEMPERATURE / temp).powf(1.0 / sized_passes as f64);
        }
        let mut quiet_passes = 0usize;
        for i in first_sized..end_sized {
            let changed = self.optimize_pass(temp, true, &mut placement_rng, &mut jitter_rng);
            if changed {
                quiet_passes = 0;
            } else {
                quiet_passes += 1;
                if quiet_passes >= OPT_MAX_QUIET_SIZED_PASSES {
                    break;
                }
            }
            if i % OPT_COMPACTION_ITERATION == 0 {
                let vi = if end_sized < passes {
                    first_sized
                        + (i - first_sized) * (passes - first_sized) / (end_sized - first_sized)
                } else {
                    i
                };
                let factor = (1.0
                    + 2.0 * (passes as f64 - vi as f64 - 30.0) / (0.5 * passes as f64))
                    .max(1.0);
                self.compact(axis_vertical, factor, true, false, &mut compaction_rng);
                axis_vertical = !axis_vertical;
            }
            temp *= cooling;
        }
        self.compact(false, 1.0, true, false, &mut compaction_rng);
        self.compact(true, 1.0, true, false, &mut compaction_rng);
        for _ in 0..OPT_FINAL_POLISH_PASSES {
            if !self.optimize_pass(0.0, true, &mut placement_rng, &mut jitter_rng) {
                break;
            }
        }
        self.best_boxes.clone()
    }
}

fn optimize_placement(
    boxes: &[Rect],
    specs: &[NodeSpec],
    edges: &[EdgeSpec],
    direction: Direction,
    ranks: &[usize],
    seed: i64,
) -> Vec<Rect> {
    if boxes.len() <= 1 || edges.is_empty() {
        return boxes.to_vec();
    }
    let mut run = OptimizerRun::new(boxes, specs, edges, direction, ranks);
    let result = run.run(seed);
    if result.len() == boxes.len() && result.iter().all(PlacementOptimizer::rect_sane) {
        result
    } else {
        boxes.to_vec()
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
    fn along_start(self, r: &Rect) -> f64 {
        match self {
            Side::Top | Side::Bottom => r.x,
            Side::Left | Side::Right => r.y,
        }
    }
    fn along_len(self, r: &Rect) -> f64 {
        match self {
            Side::Top | Side::Bottom => r.w,
            Side::Left | Side::Right => r.h,
        }
    }
    fn point_at(self, r: &Rect, along: f64) -> Pt {
        match self {
            Side::Top => (along, r.y),
            Side::Right => (r.right(), along),
            Side::Bottom => (along, r.bottom()),
            Side::Left => (r.x, along),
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

#[derive(Clone, Copy)]
struct EdgePort {
    src_side: Side,
    dst_side: Side,
    src_port: Pt,
    dst_port: Pt,
}

/// Prescale multi-edge port spreading following TALA's side spacing rule:
/// `(edgesPerSide + 1) * SideEdgeSpacing` target length with ports pitched at
/// `SideEdgeSpacing` (40pt), constrained to the measured node side and keeping
/// `MinPortClearance` (20pt) corner clearance whenever the side allows it.
fn port_offsets(side_len: f64, count: usize) -> Vec<f64> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![side_len / 2.0];
    }
    let available = side_len - 2.0 * MIN_PORT_CLEARANCE;
    if available > EPS {
        let pitch = (available / (count - 1) as f64).min(SIDE_EDGE_SPACING);
        let span = pitch * (count - 1) as f64;
        let start = (side_len - span) / 2.0;
        (0..count).map(|i| start + pitch * i as f64).collect()
    } else {
        // Side shorter than two MinPortClearance margins: compress evenly
        // with equal corner margins so every port stays distinct and inset.
        (1..=count)
            .map(|i| side_len * i as f64 / (count + 1) as f64)
            .collect()
    }
}

fn assign_edge_ports(boxes: &[Rect], edges: &[EdgeSpec], direction: Direction) -> Vec<EdgePort> {
    let mut ports = vec![
        EdgePort {
            src_side: Side::Bottom,
            dst_side: Side::Top,
            src_port: (0.0, 0.0),
            dst_port: (0.0, 0.0),
        };
        edges.len()
    ];
    #[derive(Clone, Copy)]
    struct Slot {
        edge: usize,
        is_src: bool,
        other: usize,
        side: Side,
    }
    let mut groups: BTreeMap<(usize, u8), Vec<Slot>> = BTreeMap::new();
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u == edge.v {
            continue;
        }
        let (src_side, dst_side) = facing_sides(&boxes[edge.u], &boxes[edge.v], direction);
        ports[ei] = EdgePort {
            src_side,
            dst_side,
            src_port: src_side.point(&boxes[edge.u]),
            dst_port: dst_side.point(&boxes[edge.v]),
        };
        let side_key = |s: Side| -> u8 {
            match s {
                Side::Top => 0,
                Side::Right => 1,
                Side::Bottom => 2,
                Side::Left => 3,
            }
        };
        groups
            .entry((edge.u, side_key(src_side)))
            .or_default()
            .push(Slot {
                edge: ei,
                is_src: true,
                other: edge.v,
                side: src_side,
            });
        groups
            .entry((edge.v, side_key(dst_side)))
            .or_default()
            .push(Slot {
                edge: ei,
                is_src: false,
                other: edge.u,
                side: dst_side,
            });
    }
    for ((node, _), mut slots) in groups {
        let side = slots[0].side;
        let node_box = &boxes[node];
        slots.sort_by(|a, b| {
            let oa = &boxes[a.other];
            let ob = &boxes[b.other];
            let ca = match side {
                Side::Top | Side::Bottom => oa.cx(),
                Side::Left | Side::Right => oa.cy(),
            };
            let cb = match side {
                Side::Top | Side::Bottom => ob.cx(),
                Side::Left | Side::Right => ob.cy(),
            };
            ca.total_cmp(&cb)
                .then_with(|| a.other.cmp(&b.other))
                .then_with(|| a.edge.cmp(&b.edge))
                .then_with(|| a.is_src.cmp(&b.is_src))
        });
        let offsets = port_offsets(side.along_len(node_box), slots.len());
        let base = side.along_start(node_box);
        for (slot, off) in slots.iter().zip(offsets) {
            let p = side.point_at(node_box, base + off);
            if slot.is_src {
                ports[slot.edge].src_port = p;
            } else {
                ports[slot.edge].dst_port = p;
            }
        }
    }
    ports
}

fn route_edge(
    boxes: &[Rect],
    edge: &EdgeSpec,
    ports: &EdgePort,
    direction: Direction,
    turn_cost: f64,
) -> Vec<Pt> {
    let src = &boxes[edge.u];
    if edge.u == edge.v {
        return simplify_polyline(self_loop_route(src));
    }
    let src_side = ports.src_side;
    let dst_side = ports.dst_side;
    let port_s = ports.src_port;
    let port_t = ports.dst_port;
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

#[cfg(test)]
mod optimizer_tests {
    use super::*;

    #[test]
    fn compaction_preserves_sibling_order_rank_order_and_ranks() {
        let specs = vec![NodeSpec { w: 54.0, h: 36.0 }; 4];
        let edges: Vec<EdgeSpec> = Vec::new();
        let ranks = vec![0usize, 0, 1, 1];
        let boxes = vec![
            Rect {
                x: 0.0,
                y: 0.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 300.0,
                y: 0.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 0.0,
                y: 400.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 300.0,
                y: 400.0,
                w: 54.0,
                h: 36.0,
            },
        ];
        let mut rng = Lcg48::new(7);
        let mut run = OptimizerRun::new(&boxes, &specs, &edges, Direction::Down, &ranks);
        assert!(run.compact(false, 1.0, true, false, &mut rng));
        let after_cross = run.boxes.clone();
        for (left, right) in [(0, 1), (2, 3)] {
            assert!(after_cross[left].cx() < after_cross[right].cx());
            assert!(after_cross[left].right() + NODE_GAP <= after_cross[right].x + EPS);
            assert!((after_cross[left].cy() - after_cross[right].cy()).abs() < EPS);
        }
        assert!(run.compact(true, 1.0, true, false, &mut rng));
        let after_flow = run.boxes.clone();
        assert_eq!(after_flow[0].cy(), after_flow[1].cy());
        assert_eq!(after_flow[2].cy(), after_flow[3].cy());
        assert!(after_flow[0].cy() < after_flow[2].cy());
        assert!(after_flow[0].bottom() + CONNECTED_NODE_GAP <= after_flow[2].y + EPS);
        assert!(after_flow[0].cx() < after_flow[1].cx());
        assert!(after_flow[2].cx() < after_flow[3].cx());
    }

    #[test]
    fn optimizer_result_never_worsens_placement_objective_or_overlaps() {
        let specs = vec![NodeSpec { w: 54.0, h: 36.0 }; 5];
        let ranks = vec![0usize, 1, 1, 2, 3];
        let edges: Vec<EdgeSpec> = [(0, 1), (0, 2), (1, 3), (3, 4)]
            .into_iter()
            .enumerate()
            .map(|(i, (u, v))| EdgeSpec {
                global: i,
                u,
                v,
                label: None,
            })
            .collect();
        let boxes = vec![
            Rect {
                x: 37.0,
                y: 0.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 0.0,
                y: 96.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 74.0,
                y: 96.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 37.0,
                y: 192.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 37.0,
                y: 288.0,
                w: 54.0,
                h: 36.0,
            },
        ];
        let opt = PlacementOptimizer::new(&specs, &edges, Direction::Down, &ranks, &boxes);
        let before = opt.global_cost(&boxes);
        let result = optimize_placement(&boxes, &specs, &edges, Direction::Down, &ranks, 1);
        let after = opt.global_cost(&result);
        assert!(after <= before + EPS, "objective {after} > {before}");
        assert!(opt.all_valid(&result));
    }

    #[test]
    fn swap_transpose_phase_never_worsens_score_or_spacing() {
        let ranks = vec![0usize, 1, 1, 2];
        let edges: Vec<EdgeSpec> = [(0, 1), (0, 2), (1, 3), (2, 3)]
            .into_iter()
            .enumerate()
            .map(|(i, (u, v))| EdgeSpec {
                global: i,
                u,
                v,
                label: None,
            })
            .collect();
        let boxes = vec![
            Rect {
                x: 60.0,
                y: 0.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 0.0,
                y: 96.0,
                w: 90.0,
                h: 36.0,
            },
            Rect {
                x: 160.0,
                y: 96.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 40.0,
                y: 192.0,
                w: 54.0,
                h: 36.0,
            },
        ];
        let before = finish_candidate(boxes.clone(), &edges, Direction::Down);
        let after = apply_swap_transpose(before.clone(), &edges, Direction::Down, &ranks);
        assert_ne!(
            compare_scores(&after.score, &before.score),
            Ordering::Greater,
            "swap/transpose pass worsened candidate score"
        );
        assert!(boxes_valid_spacing(&after.boxes, &ranks, true));
        for i in 0..after.boxes.len() {
            for j in i + 1..after.boxes.len() {
                assert!(!after.boxes[i].overlaps(&after.boxes[j]));
            }
        }
        let again = apply_swap_transpose(before, &edges, Direction::Down, &ranks);
        assert_eq!(
            after.boxes.iter().map(|b| (b.x, b.y)).collect::<Vec<_>>(),
            again.boxes.iter().map(|b| (b.x, b.y)).collect::<Vec<_>>()
        );
    }
}
