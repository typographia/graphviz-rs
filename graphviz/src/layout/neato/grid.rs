//! Grid layout engine, ported from d2's `d2layouts/d2grid`
//! (d2lang/d2 commit `3c8f51c`, MPL-2.0; this file is a derivative and
//! stays under MPL-2.0 terms).
//!
//! Children of the graph (direct nodes plus nested panel subgraphs) are
//! arranged in a 2D grid:
//!
//! - both `grid-rows` and `grid-columns`: *evenly* layout, rows share one
//!   height and columns share one width; extra children grow the grid
//!   naturally (d2: rows grown for a row-directed grid, columns otherwise);
//! - only `grid-rows` (row-directed) or only `grid-columns` (column-directed):
//!   *dynamic* layout: a bounded search picks the row (column) cuts whose
//!   total size is closest to the target size (`total / count`), with the
//!   same threshold schedule and attempt/skip limits as d2;
//! - neither: error at the root (d2 only runs grid layout on containers that
//!   set one); nested panel subgraphs default to one row.
//!
//! Difference from d2 (which resizes objects so every row has the same
//! width): graphviz node sizes come from the rendered labels and are kept,
//! so the leftover width of shorter rows is distributed into the gaps of
//! that row instead.  Object order and row grouping are identical.
//!
//! Latest d2grid capabilities exposed as DOT attributes:
//!
//! Graph attributes:
//! - `gap`, `grid-gap`, `horizontal-gap`, `vertical-gap`: cell gaps in
//!   points (default 40).
//! - `grid-bar-routes` (bool, default true): in a dynamic grid a cell alone in
//!   its row (row-directed) or column (column-directed) spans that track and
//!   simple connections to its immediate neighbours are reserved as straight
//!   bar routes aligned to the neighbour's centre, matching d2 `bar_routes.go`.
//! - `grid-blocked-routes` (bool, default true): straight links that would
//!   cross another cell are rerouted orthogonally around the obstruction with
//!   `grid-clearance` padding and a 32pt bend penalty (d2 `blocked_routes.go`).
//! - `grid-captions` (bool, default true): edge `label` captions reserve
//!   clearance in the facing gap and are placed along their route avoiding
//!   cells and other captions (d2 `caption.go`, `caption_space.go`).
//! - `grid-cell-labels` (bool, default true): node `xlabel` outside labels are
//!   planned onto a free face and reserve margins/gutters (d2
//!   `cell_labels.go`).
//! - `grid-clearance` (f64, default 5): clearance in points used for captions
//!   and blocked-route lanes (d2 `label.PADDING = 5`).
//! - `grid-hints` (bool, default true): nested panel hosts are rigid cells
//!   sized by their own layout and cross-panel edges are projected as proxy
//!   edges for parent spacing (d2 `nestedhints` RigidHosts / ProxyEdge).
//!
//! Node attributes:
//! - `xlabel`: text of the cell's outside label; its measured box drives
//!   margin reservation.
//! - `cell-label-pos`: `auto` (default), `top`, `bottom`, `left`, `right`,
//!   `top-left`, `top-right`, `bottom-left`, `bottom-right`, `left-top`,
//!   `left-bottom`, `right-top`, `right-bottom`; explicit faces never enter
//!   auto planning.
//!
//! Edge attributes:
//! - `label`: caption text and measured dimensions.
//! - `grid-route`: `auto` (default; avoid blocking cells), `straight` (keep
//!   the direct segment), `ortho`/`avoid` (force an orthogonal route search).
//!
//! Parallel/reciprocal links between facing cells reserve shared face space
//! with d2 `gridspacing.Face` (16pt pitch, staggered captions for >2 lanes),
//! growing the affected cell footprints without resizing the rendered nodes.
//! Self loops, touching faces and parallel lanes follow d2 `routeEdge`.
//!
//! Nested panels: cluster subgraphs (name starting `cluster`, or
//! `cluster=true`, or `grid-panel=true`) are laid out recursively with their
//! own grid attributes and become single cells of the parent grid.  Cluster
//! bounding boxes and labels are supplied to the geometry stage through
//! `SuppliedRoutes.clusters`; routes are computed after all nested placement
//! so cross-panel edges use their real endpoint boxes.  As in d2, node sizes
//! stay natural rather than being stretched to their track.
#![cfg_attr(not(feature = "layout-structured"), allow(dead_code, unused_imports))]
use crate::cgraph::model::{AttrCat, Bezier, Graph, Spline};
use crate::common::shape::POINTS_PER_INCH;
use crate::common::shape::text::late_double_node;
use crate::common::strconv::{c_strtod, c_strtol};
use crate::layout::LayoutFailure;
use crate::layout::SuppliedCluster;
use crate::layout::SuppliedRoutes;
use crate::layout::neato::router::RouterTables;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

const DEFAULT_GAP: f64 = 40.0;
const CONTAINER_PADDING: f64 = 60.0;
const LABEL_PADDING: f64 = 5.0;
const DEFAULT_CLEARANCE: f64 = LABEL_PADDING;
const STARTING_THRESHOLD: f64 = 1.2;
const THRESHOLD_STEP_SIZE: f64 = 0.25;
const MIN_THRESHOLD_ATTEMPTS: i32 = 1;
const MAX_THRESHOLD_ATTEMPTS: i32 = 3;
const ATTEMPT_LIMIT: usize = 100_000;
const SKIP_LIMIT: usize = 10_000_000;
const MAX_GRID_DIMENSION: i64 = 100;
const MAX_GRID_CELLS: i64 = 10_000;
const DEFAULT_PITCH: f64 = 16.0;
const MINIMUM_BEND_OFFSET: f64 = 32.0;
const CLUSTER_LABEL_PADDING: f64 = 5.0;
const DEFAULT_MARKER_WIDTH: f64 = 7.0;
const MAX_DETOUR_OBSTACLES: usize = 128;
const MAX_DETOUR_LINES: usize = 320;
const MAX_DETOUR_STATES: usize = 250_000;
const MAX_MAP_DIMENSION: usize = 100;
const EPS: f64 = 1e-6;

fn fail(reason: String) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: reason.into(),
        anchor: "layout/grid",
    }
}

fn local_graph_attr<'a>(g: &'a Graph, path: &[usize], name: &str) -> Option<&'a str> {
    if path.is_empty() {
        g.attr(path, AttrCat::Graph, name)
    } else {
        g.subgraph(path).attrs.own.get(name)
    }
}

fn int_attr(g: &Graph, path: &[usize], name: &str) -> Option<i64> {
    let raw = local_graph_attr(g, path, name)?;
    if raw.is_empty() {
        return None;
    }
    c_strtol(&raw)
}

fn f64_attr(g: &Graph, path: &[usize], name: &str) -> Option<f64> {
    let raw = local_graph_attr(g, path, name)?;
    if raw.is_empty() {
        return None;
    }
    c_strtod(raw).map(|(v, _)| v).filter(|v| v.is_finite())
}

fn bool_attr(g: &Graph, path: &[usize], name: &str, dflt: bool) -> bool {
    match local_graph_attr(g, path, name) {
        Some(raw) if !raw.is_empty() => crate::layout::mapbool(raw),
        _ => dflt,
    }
}

fn divide_round_up(numerator: usize, denominator: usize) -> usize {
    numerator.div_ceil(denominator)
}

fn grid_capacity(rows: i64, columns: i64) -> Result<i64, LayoutFailure> {
    if rows > MAX_GRID_DIMENSION {
        return Err(fail(format!(
            "grid-rows {rows} exceeds the maximum of {MAX_GRID_DIMENSION}"
        )));
    }
    if columns > MAX_GRID_DIMENSION {
        return Err(fail(format!(
            "grid-columns {columns} exceeds the maximum of {MAX_GRID_DIMENSION}"
        )));
    }
    let cap = rows.saturating_mul(columns);
    if cap > MAX_GRID_CELLS {
        return Err(fail(format!(
            "grid capacity {cap} exceeds the limit of {MAX_GRID_CELLS} cells"
        )));
    }
    Ok(cap)
}

#[derive(Clone, Copy, Debug, Default)]
struct Margin {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Margin {
    fn is_zero(self) -> bool {
        self.left == 0.0 && self.top == 0.0 && self.right == 0.0 && self.bottom == 0.0
    }
}

#[derive(Clone, Copy, Debug, Default)]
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
    fn inflate(self, d: f64) -> Rect {
        Rect {
            x: self.x - d,
            y: self.y - d,
            w: self.w + 2.0 * d,
            h: self.h + 2.0 * d,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CellPos {
    TopLeft,
    TopCenter,
    TopRight,
    LeftTop,
    LeftMiddle,
    LeftBottom,
    RightTop,
    RightMiddle,
    RightBottom,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl CellPos {
    fn parse(raw: &str) -> Option<Self> {
        let norm = raw.trim().to_ascii_lowercase().replace('_', "-");
        let norm = norm.strip_prefix("outside-").unwrap_or(&norm);
        match norm {
            "top" | "center-top" => Some(Self::TopCenter),
            "bottom" | "center-bottom" => Some(Self::BottomCenter),
            "left" | "center-left" => Some(Self::LeftMiddle),
            "right" | "center-right" => Some(Self::RightMiddle),
            "top-left" => Some(Self::TopLeft),
            "top-right" => Some(Self::TopRight),
            "bottom-left" => Some(Self::BottomLeft),
            "bottom-right" => Some(Self::BottomRight),
            "left-top" => Some(Self::LeftTop),
            "left-bottom" => Some(Self::LeftBottom),
            "right-top" => Some(Self::RightTop),
            "right-bottom" => Some(Self::RightBottom),
            _ => None,
        }
    }
    fn is_side(self) -> bool {
        matches!(
            self,
            Self::LeftTop
                | Self::LeftMiddle
                | Self::LeftBottom
                | Self::RightTop
                | Self::RightMiddle
                | Self::RightBottom
        )
    }
    fn is_left(self) -> bool {
        matches!(self, Self::LeftTop | Self::LeftMiddle | Self::LeftBottom)
    }
}

#[derive(Clone, Copy, Debug)]
struct BarHint {
    bar_is_src: bool,
    align_x: bool,
    /// Explicit alignment coordinate from a mapped grid (overlap midpoint).
    align_coord: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
struct MapArea {
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
}

#[derive(Clone)]
struct ClusterInfo {
    path: Vec<usize>,
    parent: Option<usize>,
    children: Vec<usize>,
    all_nodes: Vec<usize>,
    direct_nodes: Vec<usize>,
    label: Option<String>,
    label_dimen: Option<(f64, f64)>,
    /// Explicit container size (`width`/`height` props), in points.
    explicit: Option<(f64, f64)>,
}

#[derive(Clone, Copy, Debug)]
enum ItemKind {
    Node(usize),
    Cluster(usize),
}

#[derive(Clone, Copy, Debug)]
struct LevelEdge {
    ei: usize,
    a: usize,
    b: usize,
}

#[derive(Clone, Debug, Default)]
struct PanelOutcome {
    bbox: Rect,
    label_pos: Option<(f64, f64)>,
    total_w: f64,
    total_h: f64,
    node_centers: HashMap<usize, (f64, f64)>,
    node_sizes: HashMap<usize, (f64, f64)>,
    cluster_boxes: HashMap<usize, Rect>,
    cluster_labels: HashMap<usize, (f64, f64)>,
}

impl PanelOutcome {
    fn empty() -> Self {
        Self {
            bbox: Rect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
            ..Self::default()
        }
    }
}

struct GridCtx<'a> {
    g: &'a Graph,
    tables: &'a RouterTables,
    nlist: &'a [usize],
    node_w: Vec<f64>,
    node_h: Vec<f64>,
    node_xlabel: Vec<Option<(f64, f64)>>,
    node_plain: Vec<bool>,
    clusters: Vec<ClusterInfo>,
    edge_label: Vec<Option<(f64, f64)>>,
    bar_routes: bool,
    blocked_routes: bool,
    captions: bool,
    cell_labels: bool,
    hints: bool,
    d2_resize: bool,
    clearance: f64,
    bar_hints: HashMap<usize, BarHint>,
}

struct Grid {
    w: Vec<f64>,
    h: Vec<f64>,
    rows: usize,
    columns: usize,
    row_directed: bool,
    hgap: f64,
    vgap: f64,
    col_gap_extra: Vec<f64>,
    row_gap_extra: Vec<f64>,
    trailing_w: f64,
    trailing_h: f64,
}

impl Grid {
    fn n(&self) -> usize {
        self.w.len()
    }

    fn occupied_dimensions(&self) -> (usize, usize) {
        let n = self.n();
        if self.row_directed {
            (divide_round_up(n, self.columns), n.min(self.columns))
        } else {
            (n.min(self.rows), divide_round_up(n, self.rows))
        }
    }

    fn hgap_after(&self, col: usize) -> f64 {
        self.hgap + self.col_gap_extra.get(col).copied().unwrap_or(0.0)
    }

    fn vgap_after(&self, row: usize) -> f64 {
        self.vgap + self.row_gap_extra.get(row).copied().unwrap_or(0.0)
    }
}

/// Parse an explicit `grid-map` attribute.  Rows are separated by `;` or
/// newlines and cells by whitespace; `_` marks an empty cell and repeated
/// names denote one rectangular spanning area (d2 `gridmap`).
fn parse_grid_map(
    g: &Graph,
    path: &[usize],
) -> Result<Option<Vec<Vec<Option<String>>>>, LayoutFailure> {
    let Some(raw) = local_graph_attr(g, path, "grid-map") else {
        return Ok(None);
    };
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let mut rows: Vec<Vec<Option<String>>> = Vec::new();
    for line in raw.split([';', '\n', '\r']) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let cells: Vec<Option<String>> = t
            .split_whitespace()
            .map(|tok| {
                if tok == "_" {
                    None
                } else {
                    Some(tok.trim_matches(|c| c == '"' || c == '\'').to_string())
                }
            })
            .collect();
        rows.push(cells);
    }
    if rows.is_empty() {
        return Err(fail("grid-map contains no rows".to_string()));
    }
    let columns = rows[0].len();
    if columns == 0 {
        return Err(fail("grid-map contains no columns".to_string()));
    }
    for (r, line) in rows.iter().enumerate() {
        if line.len() != columns {
            return Err(fail(format!(
                "grid-map row {} has {} cells, expected {columns}",
                r + 1,
                line.len()
            )));
        }
    }
    if rows.len() > MAX_MAP_DIMENSION || columns > MAX_MAP_DIMENSION {
        return Err(fail(format!(
            "grid-map dimensions exceed the maximum of {MAX_MAP_DIMENSION}"
        )));
    }
    grid_capacity(rows.len() as i64, columns as i64)?;
    Ok(Some(rows))
}

fn item_map_keys(ctx: &GridCtx<'_>, item: ItemKind) -> Vec<String> {
    let mut keys = Vec::new();
    match item {
        ItemKind::Node(global) => keys.push(ctx.g.node_name(global).to_string()),
        ItemKind::Cluster(ci) => {
            let path = &ctx.clusters[ci].path;
            let name = ctx.g.subgraph(path).name().to_string();
            keys.push(name);
            let slash = path
                .iter()
                .map(|seg| ctx.g.subgraph(&path[..=*seg]).name())
                .collect::<Vec<_>>()
                .join("/");
            keys.push(slash);
            let dotted = path
                .iter()
                .map(|seg| ctx.g.subgraph(&path[..=*seg]).name())
                .collect::<Vec<_>>()
                .join(".");
            keys.push(dotted);
        }
    }
    keys
}

fn assign_grid_map(
    ctx: &GridCtx<'_>,
    items: &[ItemKind],
    matrix: &[Vec<Option<String>>],
) -> Result<Vec<MapArea>, LayoutFailure> {
    let mut key_to_item: HashMap<String, usize> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        for key in item_map_keys(ctx, *item) {
            key_to_item.entry(key).or_insert(i);
        }
    }
    let rows = matrix.len();
    let cols = matrix[0].len();
    let mut owners: Vec<Vec<Option<usize>>> = vec![vec![None; cols]; rows];
    for (r, line) in matrix.iter().enumerate() {
        for (c, cell) in line.iter().enumerate() {
            if let Some(name) = cell {
                let Some(&idx) = key_to_item.get(name) else {
                    return Err(fail(format!("grid-map names unknown child '{name}'")));
                };
                owners[r][c] = Some(idx);
            }
        }
    }
    let mut areas: Vec<Option<MapArea>> = vec![None; items.len()];
    for (r, line) in owners.iter().enumerate() {
        for (c, owner) in line.iter().enumerate() {
            let Some(idx) = *owner else { continue };
            if areas[idx].is_some() {
                // Bounds were computed on first occurrence; verify the cell is
                // inside and contiguous below.
                continue;
            }
            let mut min_r = r;
            let mut max_r = r;
            let mut min_c = c;
            let mut max_c = c;
            for (rr, l2) in owners.iter().enumerate() {
                for (cc, o2) in l2.iter().enumerate() {
                    if *o2 == Some(idx) {
                        min_r = min_r.min(rr);
                        max_r = max_r.max(rr);
                        min_c = min_c.min(cc);
                        max_c = max_c.max(cc);
                    }
                }
            }
            for rr in min_r..=max_r {
                for cc in min_c..=max_c {
                    if owners[rr][cc] != Some(idx) {
                        let label = item_map_keys(ctx, items[idx])
                            .into_iter()
                            .next()
                            .unwrap_or_default();
                        return Err(fail(format!(
                            "grid-map area {label} is not an axis-aligned rectangle"
                        )));
                    }
                }
            }
            areas[idx] = Some(MapArea {
                row: min_r,
                col: min_c,
                rows: max_r - min_r + 1,
                cols: max_c - min_c + 1,
            });
        }
    }
    let mut out = Vec::with_capacity(items.len());
    for (i, area) in areas.into_iter().enumerate() {
        let Some(area) = area else {
            let label = item_map_keys(ctx, items[i])
                .into_iter()
                .next()
                .unwrap_or_else(|| format!("child {i}"));
            return Err(fail(format!("grid-map has no area for {label}")));
        };
        out.push(area);
    }
    Ok(out)
}

/// Place objects in an explicit mapped grid.  Tracks are sized around the
/// mapped areas (spanning objects distribute their extra size across the
/// spanned tracks); objects are centered in their area rectangle.
fn layout_mapped(grid: &Grid, areas: &[MapArea]) -> (Vec<Placed>, f64, f64) {
    let rows = grid.rows.max(1);
    let cols = grid.columns.max(1);
    let mut col_w = vec![0.0f64; cols];
    let mut row_h = vec![0.0f64; rows];
    for (i, area) in areas.iter().enumerate() {
        if area.cols == 1 && area.col < cols {
            col_w[area.col] = col_w[area.col].max(grid.w[i]);
        }
        if area.rows == 1 && area.row < rows {
            row_h[area.row] = row_h[area.row].max(grid.h[i]);
        }
    }
    // Refit spanning rows/columns together with per-track gutter extras.
    // Deficits are shared across spanned tracks and iterated until stable so
    // gap gutters (caption/loop clearances) are included in the refit.
    for _ in 0..8 {
        let mut changed = false;
        for (i, area) in areas.iter().enumerate() {
            let c0 = area.col.min(cols.saturating_sub(1));
            let c1 = (area.col + area.cols).min(cols);
            let span = c1.saturating_sub(c0);
            if span > 1 {
                let gaps: f64 = (c0..c1.saturating_sub(1)).map(|c| grid.hgap_after(c)).sum();
                let have: f64 = col_w[c0..c1].iter().sum::<f64>() + gaps;
                let need = (grid.w[i] - have).max(0.0);
                if need > 1e-9 {
                    let share = need / span as f64;
                    for w in &mut col_w[c0..c1] {
                        *w += share;
                    }
                    changed = true;
                }
            }
            let r0 = area.row.min(rows.saturating_sub(1));
            let r1 = (area.row + area.rows).min(rows);
            let span = r1.saturating_sub(r0);
            if span > 1 {
                let gaps: f64 = (r0..r1.saturating_sub(1)).map(|r| grid.vgap_after(r)).sum();
                let have: f64 = row_h[r0..r1].iter().sum::<f64>() + gaps;
                let need = (grid.h[i] - have).max(0.0);
                if need > 1e-9 {
                    let share = need / span as f64;
                    for h in &mut row_h[r0..r1] {
                        *h += share;
                    }
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut xs = vec![0.0f64; cols];
    let mut x = 0.0;
    for c in 0..cols {
        xs[c] = x;
        x += col_w[c];
        if c + 1 < cols {
            x += grid.hgap_after(c);
        }
    }
    let total_w = (x + grid.trailing_w).max(0.0);
    let mut ys = vec![0.0f64; rows];
    let mut y = 0.0;
    for r in 0..rows {
        ys[r] = y;
        y += row_h[r];
        if r + 1 < rows {
            y += grid.vgap_after(r);
        }
    }
    let total_h = (y + grid.trailing_h).max(0.0);
    let mut placed = Vec::with_capacity(areas.len());
    for (i, area) in areas.iter().enumerate() {
        let c0 = area.col.min(cols.saturating_sub(1));
        let c1 = (area.col + area.cols).min(cols);
        let ax = xs[c0];
        let aw = (col_w[c0..c1].iter().sum::<f64>()
            + (c0..c1.saturating_sub(1))
                .map(|c| grid.hgap_after(c))
                .sum::<f64>())
        .max(grid.w[i]);
        let r0 = area.row.min(rows.saturating_sub(1));
        let r1 = (area.row + area.rows).min(rows);
        let ay = ys[r0];
        let ah = (row_h[r0..r1].iter().sum::<f64>()
            + (r0..r1.saturating_sub(1))
                .map(|r| grid.vgap_after(r))
                .sum::<f64>())
        .max(grid.h[i]);
        placed.push(Placed {
            x: ax + (aw - grid.w[i]) / 2.0,
            y: ay + (ah - grid.h[i]) / 2.0,
            w: grid.w[i],
            h: grid.h[i],
        });
    }
    (placed, total_w, total_h)
}

/// Port of d2 `gridspacing.Face`: shared length needed on two facing sides.
fn face_spacing(horizontal: bool, count: usize, pitch: f64, caption: f64) -> f64 {
    let n = count as f64;
    if horizontal {
        n * pitch.max(caption + 3.0 * LABEL_PADDING)
    } else {
        let mut span = n * pitch;
        if count > 2 && caption > 0.0 {
            span = span.max(pitch.max(24.0) + (caption / 2.0 + 2.0 * LABEL_PADDING) * (n - 1.0));
        }
        span
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Placed {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Port of d2 `newGridDiagram`: resolve rows/columns/gaps.
fn new_grid(
    g: &Graph,
    path: &[usize],
    required: bool,
    map_dims: Option<(i64, i64)>,
    w: Vec<f64>,
    h: Vec<f64>,
) -> Result<Grid, LayoutFailure> {
    let n = w.len();
    let parse_dim = |name: &str| -> Result<i64, LayoutFailure> {
        match local_graph_attr(g, path, name) {
            None => Ok(0),
            Some(raw) => match c_strtol(raw) {
                Some(v) if v > 0 => Ok(v),
                _ => Err(fail(format!("invalid {name} \"{raw}\""))),
            },
        }
    };
    let mut rows = parse_dim("grid-rows")?;
    let mut columns = parse_dim("grid-columns")?;
    if let Some((map_rows, map_cols)) = map_dims {
        if rows == 0 {
            rows = map_rows;
        }
        if columns == 0 {
            columns = map_cols;
        }
        if map_rows > rows || map_cols > columns {
            return Err(fail(format!(
                "grid-map area is outside the grid ({rows}x{columns})"
            )));
        }
    }
    if rows > MAX_GRID_DIMENSION {
        return Err(fail(format!(
            "grid-rows {rows} exceeds the maximum of {MAX_GRID_DIMENSION}"
        )));
    }
    if columns > MAX_GRID_DIMENSION {
        return Err(fail(format!(
            "grid-columns {columns} exceeds the maximum of {MAX_GRID_DIMENSION}"
        )));
    }
    if n as i64 > MAX_GRID_CELLS {
        return Err(fail(format!(
            "grid object count {n} exceeds the limit of {MAX_GRID_CELLS} cells"
        )));
    }
    if rows == 0 && columns == 0 && !required {
        rows = 1;
    }
    let mut row_directed = false;
    if rows != 0 && columns != 0 {
        grid_capacity(rows, columns)?;
        // d2 orders by which keyword appears first; graphviz attributes are
        // unordered here, so a fully specified grid is row-directed.
        row_directed = true;
        let capacity = rows * columns;
        if capacity < n as i64 {
            if row_directed {
                rows = divide_round_up(n, columns as usize) as i64;
            } else {
                columns = divide_round_up(n, rows as usize) as i64;
            }
            grid_capacity(rows, columns)?;
        }
    } else if columns == 0 {
        row_directed = true;
        if (n as i64) < rows {
            rows = n as i64;
        }
    } else if (n as i64) < columns {
        columns = n as i64;
    }
    if rows == 0 && columns == 0 {
        return Err(fail(
            "grid layout requires grid-rows or grid-columns".to_string(),
        ));
    }
    let gap = int_attr(g, path, "gap")
        .or_else(|| int_attr(g, path, "grid-gap"))
        .map(|v| v.max(0) as f64)
        .unwrap_or(DEFAULT_GAP);
    let hgap = int_attr(g, path, "horizontal-gap")
        .map(|v| v.max(0) as f64)
        .unwrap_or(gap);
    let vgap = int_attr(g, path, "vertical-gap")
        .map(|v| v.max(0) as f64)
        .unwrap_or(gap);
    Ok(Grid {
        w,
        h,
        rows: rows as usize,
        columns: columns as usize,
        row_directed,
        hgap,
        vgap,
        col_gap_extra: vec![0.0; columns.max(1) as usize],
        row_gap_extra: vec![0.0; rows.max(1) as usize],
        trailing_w: 0.0,
        trailing_h: 0.0,
    })
}

fn layout_evenly(grid: &Grid) -> (Vec<Placed>, f64, f64) {
    let (occ_rows, occ_cols) = grid.occupied_dimensions();
    let get = |r: usize, c: usize| -> Option<usize> {
        let index = if grid.row_directed {
            r * grid.columns + c
        } else {
            c * grid.rows + r
        };
        (index < grid.n()).then_some(index)
    };
    let mut row_heights = vec![0.0f64; occ_rows];
    let mut col_widths = vec![0.0f64; occ_cols];
    for r in 0..occ_rows {
        for c in 0..occ_cols {
            if let Some(o) = get(r, c) {
                row_heights[r] = row_heights[r].max(grid.h[o]);
                col_widths[c] = col_widths[c].max(grid.w[o]);
            }
        }
    }
    let mut placed = vec![
        Placed {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0
        };
        grid.n()
    ];
    let (mut cx, mut cy) = (0.0, 0.0);
    if grid.row_directed {
        for (r, rh) in row_heights.iter().enumerate() {
            for (c, cw) in col_widths.iter().enumerate() {
                let Some(o) = get(r, c) else { break };
                placed[o] = Placed {
                    x: cx,
                    y: cy,
                    w: *cw,
                    h: *rh,
                };
                cx += cw + grid.hgap_after(c);
            }
            cx = 0.0;
            cy += rh + grid.vgap_after(r);
        }
    } else {
        for (c, cw) in col_widths.iter().enumerate() {
            for (r, rh) in row_heights.iter().enumerate() {
                let Some(o) = get(r, c) else { break };
                placed[o] = Placed {
                    x: cx,
                    y: cy,
                    w: *cw,
                    h: *rh,
                };
                cy += rh + grid.vgap_after(r);
            }
            cx += cw + grid.hgap_after(c);
            cy = 0.0;
        }
    }
    let mut total_w = col_widths.iter().sum::<f64>();
    for c in 0..occ_cols.saturating_sub(1) {
        total_w += grid.hgap_after(c);
    }
    total_w += grid.trailing_w;
    let mut total_h = row_heights.iter().sum::<f64>();
    for r in 0..occ_rows.saturating_sub(1) {
        total_h += grid.vgap_after(r);
    }
    total_h += grid.trailing_h;
    (placed, total_w, total_h)
}

fn sum(values: &[f64]) -> f64 {
    values.iter().sum()
}

fn stddev(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mean = sum(values) / values.len() as f64;
    let total: f64 = values.iter().map(|v| (mean - v).powi(2)).sum();
    (total / values.len() as f64).sqrt()
}

fn gen_layout(objects: usize, cuts: &[usize]) -> Vec<Vec<usize>> {
    let mut layout = Vec::with_capacity(cuts.len() + 1);
    let mut index = 0usize;
    for i in 0..=cuts.len() {
        let stop = if i < cuts.len() { cuts[i] } else { objects - 1 };
        let mut row = Vec::new();
        while index <= stop {
            row.push(index);
            index += 1;
        }
        layout.push(row);
    }
    layout
}

fn dist_to_target(layout: &[Vec<usize>], sizes: &[f64], gap: f64, target: f64) -> f64 {
    layout
        .iter()
        .map(|row| {
            let mut s: f64 = row.iter().map(|&o| sizes[o] + gap).sum();
            if !row.is_empty() {
                s -= gap;
            }
            (s - target).abs()
        })
        .sum()
}

fn fast_layout(
    grid: &Grid,
    sizes: &[f64],
    gap: f64,
    target: f64,
    n_cuts: usize,
) -> Option<Vec<Vec<usize>>> {
    let mut debt = 0.0f64;
    let mut cuts: Vec<usize> = Vec::with_capacity(n_cuts);
    let mut row_size = 0.0f64;
    for (i, &size) in sizes.iter().enumerate() {
        if row_size == 0.0 {
            if size > target - debt {
                cuts.push(i);
                debt += size - target;
            } else {
                row_size += size;
            }
            continue;
        }
        if row_size + gap + size / 2.0 > target - debt {
            cuts.push(i.saturating_sub(1));
            debt += row_size - target;
            row_size = size;
        } else {
            row_size += gap + size;
        }
    }
    (cuts.len() == n_cuts).then(|| gen_layout(grid.n(), &cuts))
}

struct Search<'a> {
    sizes: &'a [f64],
    gap: f64,
    target: f64,
    ok_threshold: f64,
    best_layout: Option<Vec<Vec<usize>>>,
    best_dist: f64,
    fast_is_best: bool,
    count: usize,
    skip_count: usize,
    starting_cache: HashMap<usize, bool>,
}

impl Search<'_> {
    fn measure(&self, start: usize, end: usize) -> (f64, f64) {
        let mut size = 0.0;
        let mut with_gap = 0.0;
        for &v in &self.sizes[start..end] {
            size += v;
            with_gap += v + self.gap;
        }
        if start < end {
            with_gap -= self.gap;
        }
        (size, with_gap)
    }

    fn row_ok(&mut self, start: usize, end: usize, starting: bool) -> bool {
        let n = end - start;
        if starting && let Some(&ok) = self.starting_cache.get(&n) {
            return ok;
        }
        let ok = self.row_ok_uncached(start, end);
        if starting {
            self.starting_cache.insert(n, ok);
        }
        ok
    }

    fn row_ok_uncached(&mut self, start: usize, end: usize) -> bool {
        let n = end - start;
        let (size, _) = self.measure(start, end);
        let mut row_size = size;
        if n > 1 {
            row_size += self.gap * (n - 1) as f64;
            if row_size > self.ok_threshold * self.target {
                self.skip_count += 1;
                return self.skip_count >= SKIP_LIMIT;
            }
        }
        if row_size < self.target / self.ok_threshold {
            self.skip_count += 1;
            return self.skip_count >= SKIP_LIMIT;
        }
        true
    }

    fn try_division(&mut self, division: &[usize], n_objects: usize) -> bool {
        let mut dist = 0.0;
        let mut start = 0usize;
        for i in 0..=division.len() {
            let end = if i < division.len() {
                division[i] + 1
            } else {
                n_objects
            };
            let (_, with_gap) = self.measure(start, end);
            dist += (with_gap - self.target).abs();
            start = end;
        }
        if dist < self.best_dist || (self.fast_is_best && dist == self.best_dist) {
            self.best_layout = Some(gen_layout(n_objects, division));
            self.best_dist = dist;
            self.fast_is_best = false;
        }
        self.count += 1;
        self.count >= ATTEMPT_LIMIT || self.skip_count >= SKIP_LIMIT
    }

    fn visit(
        &mut self,
        end: usize,
        remaining: usize,
        cuts: &mut [usize],
        n_objects: usize,
    ) -> bool {
        let mut index = end as isize - 1;
        while index >= remaining as isize {
            let index_u = index as usize;
            if !self.row_ok(index_u, end, false) {
                index -= 1;
                continue;
            }
            cuts[remaining - 1] = index_u - 1;
            if remaining > 1 {
                if self.visit(index_u, remaining - 1, cuts, n_objects) {
                    return true;
                }
            } else if self.row_ok(0, index_u, true) && self.try_division(cuts, n_objects) {
                return true;
            }
            index -= 1;
        }
        false
    }
}

fn get_best_layout(grid: &Grid, target: f64, columns: bool) -> Vec<Vec<usize>> {
    let n = grid.n();
    let n_cuts = if columns {
        grid.columns.saturating_sub(1)
    } else {
        grid.rows.saturating_sub(1)
    };
    if n_cuts == 0 {
        return gen_layout(n, &[]);
    }
    let sizes: Vec<f64> = (0..n)
        .map(|o| if columns { grid.h[o] } else { grid.w[o] })
        .collect();
    let gap = if columns { grid.vgap } else { grid.hgap };
    let mut search = Search {
        sizes: &sizes,
        gap,
        target,
        ok_threshold: STARTING_THRESHOLD,
        best_layout: None,
        best_dist: f64::MAX,
        fast_is_best: false,
        count: 0,
        skip_count: 0,
        starting_cache: HashMap::new(),
    };
    if let Some(fast) = fast_layout(grid, &sizes, gap, target, n_cuts) {
        let dist = dist_to_target(&fast, &sizes, gap, target);
        if dist == 0.0 {
            return fast;
        }
        search.best_dist = dist;
        search.best_layout = Some(fast);
        search.fast_is_best = true;
    }
    let sd = stddev(&sizes);
    let mut threshold_attempts =
        (sd.ceil() as i32).clamp(MIN_THRESHOLD_ATTEMPTS, MAX_THRESHOLD_ATTEMPTS);
    let mut attempt = 0i32;
    while attempt < threshold_attempts || search.best_layout.is_none() {
        search.count = 0;
        search.skip_count = 0;
        let mut cuts = vec![0usize; n_cuts];
        search.visit(n, n_cuts, &mut cuts, n);
        search.ok_threshold += THRESHOLD_STEP_SIZE;
        search.starting_cache.clear();
        if search.skip_count == 0 {
            break;
        }
        if search.count == 0 && threshold_attempts < MAX_THRESHOLD_ATTEMPTS {
            threshold_attempts += 1;
        }
        attempt += 1;
        if attempt > 64 {
            break;
        }
    }
    search.best_layout.unwrap_or_else(|| gen_layout(n, &[]))
}

fn dynamic_groups(grid: &Grid) -> Vec<Vec<usize>> {
    let n = grid.n();
    let total_w = sum(&grid.w) + grid.hgap * (n as f64 - grid.rows as f64);
    let total_h = sum(&grid.h) + grid.vgap * (n as f64 - grid.columns as f64);
    if grid.row_directed {
        let target = total_w / grid.rows as f64;
        get_best_layout(grid, target, false)
    } else {
        let target = total_h / grid.columns as f64;
        get_best_layout(grid, target, true)
    }
}

fn place_dynamic(
    grid: &Grid,
    layout: &[Vec<usize>],
    track_gap: &[f64],
    track_cross: &[f64],
    d2_resize: bool,
) -> (Vec<Placed>, f64, f64) {
    let n = grid.n();
    let mut placed = vec![
        Placed {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0
        };
        n
    ];
    let mut max_x = 0.0f64;
    let mut max_y: f64;
    if grid.row_directed {
        let row_widths: Vec<f64> = layout
            .iter()
            .enumerate()
            .map(|(r, row)| {
                let gap = grid.hgap + track_gap.get(r).copied().unwrap_or(0.0);
                let s: f64 = row.iter().map(|&o| grid.w[o] + gap).sum();
                s - gap
            })
            .collect();
        max_x = row_widths.iter().copied().fold(0.0, f64::max);
        if d2_resize {
            let mut widths = grid.w.clone();
            for (r, row) in layout.iter().enumerate() {
                let rw = row_widths[r];
                if rw >= max_x {
                    continue;
                }
                let delta = max_x - rw;
                let widest = row
                    .iter()
                    .map(|&o| widths[o])
                    .fold(0.0f64, f64::max);
                let diffs: Vec<f64> = row.iter().map(|&o| widest - widths[o]).collect();
                let total_diff: f64 = diffs.iter().sum();
                if total_diff > 0.0 {
                    let growth = delta.min(total_diff);
                    for (j, &o) in row.iter().enumerate() {
                        widths[o] += diffs[j] / total_diff * growth;
                    }
                }
                if delta > total_diff {
                    let growth = (delta - total_diff) / row.len() as f64;
                    for &o in row {
                        widths[o] += growth;
                    }
                }
            }
            let mut cy = 0.0;
            for (r, row) in layout.iter().enumerate() {
                let hgap = grid.hgap + track_gap.get(r).copied().unwrap_or(0.0);
                let row_height = row.iter().map(|&o| grid.h[o]).fold(0.0, f64::max);
                let mut cx = 0.0f64;
                for &o in row {
                    placed[o] = Placed {
                        x: cx.floor(),
                        y: cy,
                        w: widths[o].floor(),
                        h: row_height.floor(),
                    };
                    cx += widths[o] + hgap;
                }
                let after = if r + 1 < layout.len() {
                    grid.vgap + track_cross.get(r).copied().unwrap_or(0.0)
                } else {
                    grid.vgap
                };
                cy += row_height + after;
            }
            max_y = cy - if layout.is_empty() { 0.0 } else { grid.vgap };
        } else {
            let mut cy = 0.0;
            for (r, row) in layout.iter().enumerate() {
                let k = row.len();
                if k == 0 {
                    continue;
                }
                let hgap = grid.hgap + track_gap.get(r).copied().unwrap_or(0.0);
                let row_height = row.iter().map(|&o| grid.h[o]).fold(0.0, f64::max);
                let scale = if k == 1 {
                    if grid.w[row[0]] > 0.0 {
                        max_x / grid.w[row[0]]
                    } else {
                        1.0
                    }
                } else {
                    let natural: f64 = row.iter().map(|&o| grid.w[o]).sum();
                    if natural > 0.0 {
                        (max_x - hgap * (k - 1) as f64) / natural
                    } else {
                        1.0
                    }
                };
                let mut cx = 0.0;
                for &o in row {
                    placed[o] = Placed {
                        x: cx,
                        y: cy,
                        w: grid.w[o] * scale,
                        h: row_height,
                    };
                    cx += placed[o].w + hgap;
                }
                let after = if r + 1 < layout.len() {
                    grid.vgap + track_cross.get(r).copied().unwrap_or(0.0)
                } else {
                    grid.vgap
                };
                cy += row_height + after;
            }
            max_y = cy - if layout.is_empty() { 0.0 } else { grid.vgap };
        }
        max_x += grid.trailing_w;
        max_y += grid.trailing_h;
    } else {
        let col_heights: Vec<f64> = layout
            .iter()
            .enumerate()
            .map(|(c, col)| {
                let gap = grid.vgap + track_gap.get(c).copied().unwrap_or(0.0);
                let s: f64 = col.iter().map(|&o| grid.h[o] + gap).sum();
                s - gap
            })
            .collect();
        max_y = col_heights.iter().copied().fold(0.0, f64::max);
        if d2_resize {
            let mut heights = grid.h.clone();
            for (c, col) in layout.iter().enumerate() {
                let ch = col_heights[c];
                if ch >= max_y {
                    continue;
                }
                let delta = max_y - ch;
                let tallest = col
                    .iter()
                    .map(|&o| heights[o])
                    .fold(0.0f64, f64::max);
                let diffs: Vec<f64> = col.iter().map(|&o| tallest - heights[o]).collect();
                let total_diff: f64 = diffs.iter().sum();
                if total_diff > 0.0 {
                    let growth = delta.min(total_diff);
                    for (j, &o) in col.iter().enumerate() {
                        heights[o] += diffs[j] / total_diff * growth;
                    }
                }
                if delta > total_diff {
                    let growth = (delta - total_diff) / col.len() as f64;
                    for &o in col {
                        heights[o] += growth;
                    }
                }
            }
            let mut cx = 0.0;
            for (c, col) in layout.iter().enumerate() {
                let col_width = col.iter().map(|&o| grid.w[o]).fold(0.0, f64::max);
                let vgap = grid.vgap + track_gap.get(c).copied().unwrap_or(0.0);
                let mut cy = 0.0;
                for &o in col {
                    placed[o] = Placed {
                        x: cx,
                        y: cy,
                        w: col_width.floor(),
                        h: heights[o].floor(),
                    };
                    cy += heights[o] + vgap;
                }
                let after = if c + 1 < layout.len() {
                    grid.hgap + track_cross.get(c).copied().unwrap_or(0.0)
                } else {
                    grid.hgap
                };
                cx += col_width + after;
                max_x = cx - after;
            }
            max_y = col_heights.iter().copied().fold(0.0, f64::max);
        } else {
            let mut cx = 0.0;
            for (c, col) in layout.iter().enumerate() {
                let k = col.len();
                if k == 0 {
                    continue;
                }
                let vgap = grid.vgap + track_gap.get(c).copied().unwrap_or(0.0);
                let col_width = col.iter().map(|&o| grid.w[o]).fold(0.0, f64::max);
                let scale = if k == 1 {
                    if grid.h[col[0]] > 0.0 {
                        max_y / grid.h[col[0]]
                    } else {
                        1.0
                    }
                } else {
                    let natural: f64 = col.iter().map(|&o| grid.h[o]).sum();
                    if natural > 0.0 {
                        (max_y - vgap * (k - 1) as f64) / natural
                    } else {
                        1.0
                    }
                };
                let mut cy = 0.0;
                for &o in col {
                    placed[o] = Placed {
                        x: cx,
                        y: cy,
                        w: col_width,
                        h: grid.h[o] * scale,
                    };
                    cy += placed[o].h + vgap;
                }
                let after = if c + 1 < layout.len() {
                    grid.hgap + track_cross.get(c).copied().unwrap_or(0.0)
                } else {
                    grid.hgap
                };
                cx += col_width + after;
                max_x = cx - after;
            }
            max_y = col_heights.iter().copied().fold(0.0, f64::max);
        }
        max_x += grid.trailing_w;
        max_y += grid.trailing_h;
    }
    (placed, max_x, max_y)
}

fn area_of(grid: &Grid, idx: usize) -> (usize, usize) {
    if grid.row_directed {
        (idx / grid.columns, idx % grid.columns)
    } else {
        (idx % grid.rows, idx / grid.rows)
    }
}

fn is_plain_shape(g: &Graph, id: usize) -> bool {
    match g.node_attr(id, "shape") {
        None => true,
        Some(raw) if raw.trim().is_empty() => true,
        Some(raw) => matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "box" | "rect" | "rectangle"
        ),
    }
}

fn edge_label_dims(tables: &RouterTables, ei: usize) -> Option<(f64, f64)> {
    let rec = tables.edge_labels.get(ei)?;
    let label = rec.label.as_ref()?;
    if label.text.is_empty() {
        return None;
    }
    Some((label.dimen.0, label.dimen.1))
}

fn edge_stroke(g: &Graph, ei: usize) -> f64 {
    g.edges[ei]
        .attrs
        .get("penwidth")
        .and_then(|s| c_strtod(s).map(|(v, _)| v))
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(1.0)
}

fn edge_arrowheads(g: &Graph, ei: usize) -> (bool, bool) {
    let e = &g.edges[ei];
    let dir = e.attrs.get("dir").unwrap_or("forward").to_ascii_lowercase();
    let directed = matches!(g.kind(), crate::cgraph::model::GraphKind::Digraph);
    let has_head_attr = e.attrs.get("arrowhead").is_some();
    let has_tail_attr = e.attrs.get("arrowtail").is_some();
    let head_on = e
        .attrs
        .get("arrowhead")
        .is_none_or(|v| !v.eq_ignore_ascii_case("none") && !v.is_empty());
    let tail_on = e
        .attrs
        .get("arrowtail")
        .is_none_or(|v| !v.eq_ignore_ascii_case("none") && !v.is_empty());
    let (mut src, mut dst) = match dir.as_str() {
        "none" => (false, false),
        "back" => (true, false),
        "both" => (true, true),
        _ => (false, directed || has_head_attr || has_tail_attr),
    };
    if !head_on {
        dst = false;
    }
    if !tail_on {
        src = false;
    }
    if dir == "back" || dir == "both" {
        src = has_tail_attr && tail_on || dir == "back" || dir == "both";
    }
    (src, dst)
}

fn edge_marker_height(g: &Graph, ei: usize) -> f64 {
    let e = &g.edges[ei];
    let custom = e.attrs.get("penwidth").is_some()
        || e.attrs.get("arrowhead").is_some()
        || e.attrs.get("arrowtail").is_some();
    if !custom {
        return 0.0;
    }
    let stroke = edge_stroke(g, ei).max(1.0);
    4.0 + 4.0 * stroke
}

fn edge_has_custom_arrow(g: &Graph, ei: usize) -> bool {
    let e = &g.edges[ei];
    e.attrs.get("headlabel").is_some_and(|v| !v.is_empty())
        || e.attrs.get("taillabel").is_some_and(|v| !v.is_empty())
}

fn minimum_link_gap(
    g: &Graph,
    ei: usize,
    lw: f64,
    lh: f64,
    horizontal: bool,
    centered: bool,
) -> f64 {
    let (src_arrow, dst_arrow) = edge_arrowheads(g, ei);
    let left = if src_arrow { DEFAULT_MARKER_WIDTH } else { 0.0 };
    let right = if dst_arrow { DEFAULT_MARKER_WIDTH } else { 0.0 };
    let stroke = edge_stroke(g, ei);
    let shaft = 4.0_f64.max(2.0 * stroke);
    let a = 1.0;
    let b = 1.0;
    let mut need = left + right + (a + b) / 2.0 + shaft;
    let caption = if horizontal { lw } else { lh };
    if caption > 0.0 {
        let mut space = caption + 4.0 * LABEL_PADDING;
        if centered {
            space += 2.0 * left.max(right);
        }
        let reach = (left + a / 2.0).max(right + b / 2.0).ceil();
        space = space.max(caption + 2.0 * (LABEL_PADDING + reach + 1.0));
        need = need.max(space);
    }
    need.ceil()
}

fn compute_margin(pos: CellPos, node_w: f64, node_h: f64, lw: f64, lh: f64) -> Margin {
    let label_w = lw + LABEL_PADDING;
    let label_h = lh + LABEL_PADDING;
    let mut m = Margin::default();
    match pos {
        CellPos::TopLeft | CellPos::TopCenter | CellPos::TopRight => m.top = label_h,
        CellPos::BottomLeft | CellPos::BottomCenter | CellPos::BottomRight => m.bottom = label_h,
        CellPos::LeftTop | CellPos::LeftMiddle | CellPos::LeftBottom => m.left = label_w,
        CellPos::RightTop | CellPos::RightMiddle | CellPos::RightBottom => m.right = label_w,
    }
    if label_w > node_w {
        let dx = label_w - node_w;
        match pos {
            CellPos::TopLeft | CellPos::BottomLeft => m.right = dx,
            CellPos::TopCenter | CellPos::BottomCenter => {
                m.left = (dx / 2.0).ceil();
                m.right = (dx / 2.0).ceil();
            }
            CellPos::TopRight | CellPos::BottomRight => m.left = dx,
            _ => {}
        }
    }
    if label_h > node_h {
        let dy = label_h - node_h;
        match pos {
            CellPos::LeftTop | CellPos::RightTop => m.bottom = dy,
            CellPos::LeftMiddle | CellPos::RightMiddle => {
                m.top = (dy / 2.0).ceil();
                m.bottom = (dy / 2.0).ceil();
            }
            CellPos::LeftBottom | CellPos::RightBottom => m.top = dy,
            _ => {}
        }
    }
    m
}

fn plan_cell_position(
    ctx: &GridCtx<'_>,
    grid: &Grid,
    item_kinds: &[ItemKind],
    item: usize,
    level_edges: &[LevelEdge],
    dynamic_groups: Option<&[Vec<usize>]>,
    map_areas: Option<&[MapArea]>,
) -> Result<Option<CellPos>, LayoutFailure> {
    let ItemKind::Node(global) = item_kinds[item] else {
        return Ok(None);
    };
    let Some((lw, lh)) = ctx.node_xlabel.get(global).copied().flatten() else {
        return Ok(None);
    };
    if lw <= 0.0 && lh <= 0.0 {
        return Ok(None);
    }
    let raw = ctx.g.node_attr(global, "cell-label-pos").unwrap_or("");
    let trimmed = raw.trim();
    if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("auto") {
        let pos = CellPos::parse(trimmed).ok_or_else(|| {
            fail(format!(
                "node {}: invalid cell-label-pos \"{raw}\"",
                ctx.g.node_name(global)
            ))
        })?;
        return Ok(Some(pos));
    }
    let coords = |idx: usize| -> (usize, usize) {
        if let Some(areas) = map_areas {
            if let Some(a) = areas.get(idx) {
                return (a.row, a.col);
            }
        }
        if let Some(groups) = dynamic_groups {
            if grid.row_directed {
                for (r, row) in groups.iter().enumerate() {
                    if let Some(c) = row.iter().position(|&x| x == idx) {
                        return (r, c);
                    }
                }
            } else {
                for (c, col) in groups.iter().enumerate() {
                    if let Some(r) = col.iter().position(|&x| x == idx) {
                        return (r, c);
                    }
                }
            }
        }
        if grid.rows == 0 || grid.columns == 0 {
            return (0, 0);
        }
        area_of(grid, idx)
    };
    let (a_row, a_col) = coords(item);
    let mut sides = Sides::default();
    for e in level_edges {
        let other = if e.a == item {
            e.b
        } else if e.b == item {
            e.a
        } else {
            continue;
        };
        let (b_row, b_col) = coords(other);
        sides.calls += 1;
        if b_row < a_row {
            sides.top = true;
        }
        if b_row > a_row {
            sides.bottom = true;
        }
        if b_col < a_col {
            sides.left = true;
        }
        if b_col > a_col {
            sides.right = true;
        }
    }
    if sides.calls == 0 {
        return Ok(Some(CellPos::BottomCenter));
    }
    let horizontal_only = !sides.top && !sides.bottom && (sides.left || sides.right);
    let vertical_only = !sides.left && !sides.right && (sides.top || sides.bottom);
    let pos = if horizontal_only {
        if sides.left && !sides.right {
            CellPos::RightMiddle
        } else if sides.right && !sides.left {
            CellPos::LeftMiddle
        } else {
            CellPos::BottomCenter
        }
    } else if vertical_only {
        if sides.top && !sides.bottom {
            CellPos::BottomCenter
        } else if sides.bottom && !sides.top {
            CellPos::TopCenter
        } else {
            CellPos::RightMiddle
        }
    } else if sides.top && !sides.bottom && sides.right != sides.left {
        if sides.right {
            CellPos::LeftMiddle
        } else {
            CellPos::RightMiddle
        }
    } else if !sides.bottom {
        CellPos::BottomCenter
    } else if !sides.top {
        CellPos::TopCenter
    } else if sides.left && sides.right {
        CellPos::LeftTop
    } else if sides.left || (!sides.right && sides.bias > 0) {
        CellPos::RightMiddle
    } else {
        CellPos::LeftMiddle
    };
    let _ = (lw, lh);
    Ok(Some(pos))
}

#[derive(Default)]
struct Sides {
    top: bool,
    bottom: bool,
    left: bool,
    right: bool,
    calls: usize,
    bias: i32,
}

fn is_cluster_path(g: &Graph, path: &[usize]) -> bool {
    let name = g.subgraph(path).name().as_bytes();
    (name.len() >= 7 && name[..7].eq_ignore_ascii_case(b"cluster"))
        || g.attr(path, AttrCat::Graph, "cluster")
            .is_some_and(crate::layout::mapbool)
        || g.attr(path, AttrCat::Graph, "grid-panel")
            .is_some_and(crate::layout::mapbool)
}

fn discover_clusters(g: &Graph, nlist: &[usize], local_of: &[usize]) -> Vec<ClusterInfo> {
    fn walk(g: &Graph, path: &[usize], parent: Option<usize>, out: &mut Vec<ClusterInfo>) {
        for i in 0..g.subgraph(path).subgraphs.len() {
            let mut child = path.to_vec();
            child.push(i);
            if is_cluster_path(g, &child) {
                let idx = out.len();
                out.push(ClusterInfo {
                    path: child.clone(),
                    parent,
                    children: Vec::new(),
                    all_nodes: Vec::new(),
                    direct_nodes: Vec::new(),
                    label: None,
                    label_dimen: None,
                    explicit: None,
                });
                if let Some(p) = parent {
                    out[p].children.push(idx);
                }
                walk(g, &child, Some(idx), out);
            } else {
                walk(g, &child, parent, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(g, &[], None, &mut out);
    if out.is_empty() {
        return out;
    }
    let n_nodes = local_of.len();
    let mut raw: Vec<Vec<usize>> = vec![Vec::new(); out.len()];
    for (ci, c) in out.iter().enumerate() {
        let mut nodes = Vec::new();
        for (id, _) in g.iter_local_nodes(&c.path) {
            if let Some(&li) = local_of.get(id)
                && li != usize::MAX
                && li < nlist.len()
            {
                nodes.push(id);
            }
        }
        nodes.sort_unstable();
        nodes.dedup();
        raw[ci] = nodes;
    }
    for ci in 0..out.len() {
        out[ci].all_nodes.clone_from(&raw[ci]);
    }
    let mut direct: Vec<Vec<usize>> = Vec::with_capacity(out.len());
    for ci in 0..out.len() {
        let mut excluded = vec![false; n_nodes];
        for &ch in &out[ci].children {
            for &n in &out[ch].all_nodes {
                if n < n_nodes {
                    excluded[n] = true;
                }
            }
        }
        let mut d: Vec<usize> = out[ci]
            .all_nodes
            .iter()
            .copied()
            .filter(|&n| n < n_nodes && !excluded[n])
            .collect();
        d.sort_unstable();
        d.dedup();
        direct.push(d);
    }
    for ci in 0..out.len() {
        out[ci].direct_nodes.clone_from(&direct[ci]);
        if let Some((raw_label, mut dimen)) =
            crate::common::shape::text::bootstrap_cluster_label(g, &out[ci].path)
        {
            if let (Some(w), Some(h)) = (
                local_graph_attr(g, &out[ci].path, "label-width")
                    .and_then(|raw| c_strtod(raw).map(|(v, _)| v)),
                local_graph_attr(g, &out[ci].path, "label-height")
                    .and_then(|raw| c_strtod(raw).map(|(v, _)| v)),
            ) {
                dimen = (w, h);
            }
            out[ci].label = Some(raw_label);
            out[ci].label_dimen = Some(dimen);
        }
        let width = local_graph_attr(g, &out[ci].path, "width")
            .and_then(|raw| c_strtod(raw).map(|(v, _)| v))
            .filter(|v| v.is_finite() && *v > 0.0);
        let height = local_graph_attr(g, &out[ci].path, "height")
            .and_then(|raw| c_strtod(raw).map(|(v, _)| v))
            .filter(|v| v.is_finite() && *v > 0.0);
        if width.is_some() || height.is_some() {
            out[ci].explicit = Some((width.unwrap_or(0.0), height.unwrap_or(0.0)));
        }
    }
    out
}

fn root_direct_nodes(nlist: &[usize], clusters: &[ClusterInfo]) -> Vec<usize> {
    let mut in_cluster = HashSet::new();
    for c in clusters.iter().filter(|c| c.parent.is_none()) {
        for &n in &c.all_nodes {
            in_cluster.insert(n);
        }
    }
    let mut nodes: Vec<usize> = nlist
        .iter()
        .copied()
        .filter(|n| !in_cluster.contains(n))
        .collect();
    nodes.sort_unstable();
    nodes.dedup();
    nodes
}

fn panel_padding(g: &Graph, path: &[usize], hgap: f64, vgap: f64) -> (f64, f64) {
    if !path.is_empty()
        && local_graph_attr(g, path, "grid-rows").is_none()
        && local_graph_attr(g, path, "grid-columns").is_none()
    {
        return (30.0, 30.0);
    }
    let layout_grid = local_graph_attr(g, path, "layout")
        .is_some_and(|v| v.eq_ignore_ascii_case("grid"));
    if layout_grid {
        return (hgap, vgap);
    }
    let has_grid_gap = local_graph_attr(g, path, "grid-gap").is_some_and(|v| !v.is_empty());
    let has_hgap = local_graph_attr(g, path, "horizontal-gap").is_some_and(|v| !v.is_empty());
    let has_vgap = local_graph_attr(g, path, "vertical-gap").is_some_and(|v| !v.is_empty());
    let mut px = CONTAINER_PADDING;
    let mut py = CONTAINER_PADDING;
    if has_grid_gap || has_hgap {
        px = hgap;
    }
    if has_grid_gap || has_vgap {
        py = vgap;
    }
    (px, py)
}

fn panel_items(ctx: &GridCtx<'_>, panel: Option<usize>) -> Vec<ItemKind> {
    let (direct, children): (Vec<usize>, Vec<usize>) = match panel {
        None => (
            root_direct_nodes(ctx.nlist, &ctx.clusters),
            ctx.clusters
                .iter()
                .enumerate()
                .filter(|(_, c)| c.parent.is_none())
                .map(|(i, _)| i)
                .collect(),
        ),
        Some(ci) => (
            ctx.clusters[ci].direct_nodes.clone(),
            ctx.clusters[ci].children.clone(),
        ),
    };
    let mut keyed: Vec<(usize, u8, usize, ItemKind)> = Vec::new();
    for &n in &direct {
        keyed.push((n, 0, n, ItemKind::Node(n)));
    }
    for &ci in &children {
        let key = ctx.clusters[ci]
            .all_nodes
            .first()
            .copied()
            .unwrap_or(usize::MAX);
        keyed.push((key, 1, ci, ItemKind::Cluster(ci)));
    }
    keyed.sort_by_key(|(k, t, i, _)| (*k, *t, *i));
    keyed.into_iter().map(|(_, _, _, kind)| kind).collect()
}

fn item_node_map(items: &[ItemKind], clusters: &[ClusterInfo]) -> HashMap<usize, usize> {
    let mut map = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        match *item {
            ItemKind::Node(global) => {
                map.insert(global, i);
            }
            ItemKind::Cluster(ci) => {
                for &n in &clusters[ci].all_nodes {
                    map.entry(n).or_insert(i);
                }
            }
        }
    }
    map
}

fn build_level_edges(ctx: &GridCtx<'_>, items: &[ItemKind]) -> Vec<LevelEdge> {
    let map = item_node_map(items, &ctx.clusters);
    let mut out = Vec::new();
    for (ei, e) in ctx.g.edges.iter().enumerate() {
        let (Some(&a), Some(&b)) = (map.get(&e.tail), map.get(&e.head)) else {
            continue;
        };
        if a == b {
            continue;
        }
        if !ctx.hints
            && (matches!(items[a], ItemKind::Cluster(_))
                || matches!(items[b], ItemKind::Cluster(_)))
        {
            continue;
        }
        out.push(LevelEdge { ei, a, b });
    }
    out
}

fn item_plain(items: &[ItemKind], margins: &[Margin], ctx: &GridCtx<'_>, item: usize) -> bool {
    match items[item] {
        ItemKind::Node(global) => margins[item].is_zero() && is_plain_shape(ctx.g, global),
        ItemKind::Cluster(_) => false,
    }
}

fn pair_key(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

#[derive(Default)]
struct PairInfo {
    count: usize,
    max_lw: f64,
    max_lh: f64,
    marker_h: f64,
}

fn build_pairs(
    ctx: &GridCtx<'_>,
    level_edges: &[LevelEdge],
    item_count: usize,
) -> (HashMap<(usize, usize), PairInfo>, Vec<usize>) {
    let mut pairs: HashMap<(usize, usize), PairInfo> = HashMap::new();
    let mut neighbor_pairs: HashSet<(usize, usize)> = HashSet::new();
    for le in level_edges {
        let key = pair_key(le.a, le.b);
        neighbor_pairs.insert(key);
        let info = pairs.entry(key).or_default();
        info.count += 1;
        info.marker_h = info.marker_h.max(edge_marker_height(ctx.g, le.ei));
        if let Some((lw, lh)) = ctx.edge_label.get(le.ei).copied().flatten() {
            info.max_lw = info.max_lw.max(lw);
            info.max_lh = info.max_lh.max(lh);
        }
    }
    let mut neighbor_count = vec![0usize; item_count];
    for &(a, b) in &neighbor_pairs {
        neighbor_count[a] += 1;
        neighbor_count[b] += 1;
    }
    (pairs, neighbor_count)
}

fn apply_face_spacing(
    ctx: &GridCtx<'_>,
    grid: &mut Grid,
    pairs: &HashMap<(usize, usize), PairInfo>,
    neighbor_count: &[usize],
) {
    if grid.rows == 0 || grid.columns == 0 {
        return;
    }
    for (&(a, b), info) in pairs {
        if info.count < 2 {
            continue;
        }
        let (ar, ac) = area_of(grid, a);
        let (br, bc) = area_of(grid, b);
        let busy = neighbor_count[a] > 1 || neighbor_count[b] > 1;
        let count = info.count.min(6);
        let pitch = DEFAULT_PITCH.max(info.marker_h + 4.0);
        let mut width = 0.0f64;
        let mut height = 0.0f64;
        if (ac + 1 == bc || bc + 1 == ac) && ar == br {
            height = face_spacing(true, count, pitch, info.max_lh);
            if busy {
                height += 2.0 * pitch;
            }
        } else if (ar + 1 == br || br + 1 == ar) && ac == bc {
            width = face_spacing(false, count, pitch, info.max_lw);
            if busy {
                width = width.max(info.max_lw + 24.0) + 2.0 * pitch + info.max_lw / 2.0;
            }
        } else if count <= 4 && (ar + 1 == br || br + 1 == ar) {
            width = (count - 1) as f64 * pitch + 24.0;
        } else if count <= 4 && (ac + 1 == bc || bc + 1 == ac) {
            height = (count - 1) as f64 * pitch + 24.0;
        } else {
            continue;
        }
        if width > 0.0 {
            grid.w[a] = grid.w[a].max(width);
            grid.w[b] = grid.w[b].max(width);
        }
        if height > 0.0 {
            grid.h[a] = grid.h[a].max(height);
            grid.h[b] = grid.h[b].max(height);
        }
    }
    let _ = ctx;
}

fn apply_evenly_caption_extras(
    ctx: &GridCtx<'_>,
    grid: &mut Grid,
    items: &[ItemKind],
    margins: &[Margin],
    level_edges: &[LevelEdge],
    pairs: &HashMap<(usize, usize), PairInfo>,
) {
    if !ctx.captions || grid.rows == 0 || grid.columns == 0 {
        return;
    }
    for le in level_edges {
        let Some((lw, lh)) = ctx.edge_label.get(le.ei).copied().flatten() else {
            continue;
        };
        let (ar, ac) = area_of(grid, le.a);
        let (br, bc) = area_of(grid, le.b);
        let count = pairs
            .get(&pair_key(le.a, le.b))
            .map(|p| p.count)
            .unwrap_or(1);
        let simple = count < 2
            && item_plain(items, margins, ctx, le.a)
            && item_plain(items, margins, ctx, le.b);
        if ar == br && (ac + 1 == bc || bc + 1 == ac) {
            let left = ac.min(bc);
            let need = minimum_link_gap(ctx.g, le.ei, lw, lh, true, !simple);
            if need > grid.hgap && left < grid.col_gap_extra.len() {
                grid.col_gap_extra[left] = grid.col_gap_extra[left].max(need - grid.hgap);
            }
        } else if ac == bc && (ar + 1 == br || br + 1 == ar) {
            let top = ar.min(br);
            let need = minimum_link_gap(ctx.g, le.ei, lw, lh, false, true);
            if need > grid.vgap && top < grid.row_gap_extra.len() {
                grid.row_gap_extra[top] = grid.row_gap_extra[top].max(need - grid.vgap);
            }
        }
    }
}

/// Horizontal clearance needed to the right of an item for its self loops.
fn loop_overhang(ctx: &GridCtx<'_>, items: &[ItemKind], item: usize) -> f64 {
    let ItemKind::Node(global) = items[item] else {
        return 0.0;
    };
    let mut ordinal = 0usize;
    let mut best = 0.0f64;
    for (ei, e) in ctx.g.edges.iter().enumerate() {
        if e.tail != global || e.head != global {
            continue;
        }
        let reach = 24.0 + 16.0 * ordinal as f64;
        let mut over = reach + ctx.clearance;
        if let Some((lw, _)) = ctx.edge_label.get(ei).copied().flatten() {
            // Self-loop captions are placed along the loop; keep half a
            // caption clear of a following cell as well.
            over = over.max(reach + lw / 2.0 + ctx.clearance);
        }
        best = best.max(over);
        ordinal += 1;
    }
    best
}

/// Reserve self-loop gutters in fixed/even and grid-map layouts before
/// tracks are placed.  Spanning areas refit against the expanded gaps.
fn apply_loop_gutters(
    ctx: &GridCtx<'_>,
    grid: &mut Grid,
    items: &[ItemKind],
    map_areas: Option<&[MapArea]>,
) {
    let n = items.len();
    if n == 0 {
        return;
    }
    if let Some(areas) = map_areas {
        let cols = grid.columns.max(1);
        for (i, area) in areas.iter().enumerate() {
            let over = loop_overhang(ctx, items, i);
            if over <= 0.0 {
                continue;
            }
            let c_end = (area.col + area.cols.saturating_sub(1)).min(cols - 1);
            if c_end + 1 < cols {
                if c_end < grid.col_gap_extra.len() {
                    let need = (over - grid.hgap).max(0.0);
                    grid.col_gap_extra[c_end] = grid.col_gap_extra[c_end].max(need);
                }
            } else {
                grid.trailing_w = grid.trailing_w.max(over);
            }
        }
        return;
    }
    if grid.rows == 0 || grid.columns == 0 {
        return;
    }
    let (occ_rows, occ_cols) = grid.occupied_dimensions();
    let mut col_over = vec![0.0f64; occ_cols];
    for i in 0..n {
        let over = loop_overhang(ctx, items, i);
        if over <= 0.0 {
            continue;
        }
        let col = if grid.row_directed {
            if grid.columns == 0 {
                continue;
            }
            i % grid.columns
        } else {
            if grid.rows == 0 {
                continue;
            }
            i / grid.rows
        };
        if col < occ_cols {
            col_over[col] = col_over[col].max(over);
        }
    }
    let _ = occ_rows;
    for (c, over) in col_over.into_iter().enumerate() {
        if over <= 0.0 {
            continue;
        }
        if c + 1 < occ_cols {
            if c < grid.col_gap_extra.len() {
                let need = (over - grid.hgap).max(0.0);
                grid.col_gap_extra[c] = grid.col_gap_extra[c].max(need);
            }
        } else {
            grid.trailing_w = grid.trailing_w.max(over);
        }
    }
}

fn dynamic_caption_extras(
    ctx: &GridCtx<'_>,
    grid: &Grid,
    items: &[ItemKind],
    margins: &[Margin],
    level_edges: &[LevelEdge],
    pairs: &HashMap<(usize, usize), PairInfo>,
    groups: &[Vec<usize>],
) -> (Vec<f64>, Vec<f64>) {
    let mut track_gap = vec![0.0f64; groups.len()];
    let mut track_cross = vec![0.0f64; groups.len()];
    if !ctx.captions {
        return (track_gap, track_cross);
    }
    let item_count = items.len();
    let mut track_of = vec![usize::MAX; item_count];
    let mut pos_in = vec![0usize; item_count];
    for (ti, track) in groups.iter().enumerate() {
        for (pi, &it) in track.iter().enumerate() {
            track_of[it] = ti;
            pos_in[it] = pi;
        }
    }
    for le in level_edges {
        let Some((lw, lh)) = ctx.edge_label.get(le.ei).copied().flatten() else {
            continue;
        };
        let ta = track_of[le.a];
        let tb = track_of[le.b];
        if ta == usize::MAX || tb == usize::MAX {
            continue;
        }
        let count = pairs
            .get(&pair_key(le.a, le.b))
            .map(|p| p.count)
            .unwrap_or(1);
        let simple = count < 2
            && item_plain(items, margins, ctx, le.a)
            && item_plain(items, margins, ctx, le.b);
        if grid.row_directed {
            if ta == tb {
                if pos_in[le.a].abs_diff(pos_in[le.b]) != 1 {
                    continue;
                }
                let need = minimum_link_gap(ctx.g, le.ei, lw, lh, true, !simple);
                if need > grid.hgap {
                    track_gap[ta] = track_gap[ta].max(need - grid.hgap);
                }
            } else if ta.abs_diff(tb) == 1 {
                let t = ta.min(tb);
                let need = minimum_link_gap(ctx.g, le.ei, lw, lh, false, true);
                if need > grid.vgap {
                    track_cross[t] = track_cross[t].max(need - grid.vgap);
                }
            }
        } else if ta == tb {
            if pos_in[le.a].abs_diff(pos_in[le.b]) != 1 {
                continue;
            }
            let need = minimum_link_gap(ctx.g, le.ei, lw, lh, false, true);
            if need > grid.vgap {
                track_gap[ta] = track_gap[ta].max(need - grid.vgap);
            }
        } else if ta.abs_diff(tb) == 1 {
            let t = ta.min(tb);
            let need = minimum_link_gap(ctx.g, le.ei, lw, lh, true, !simple);
            if need > grid.hgap {
                track_cross[t] = track_cross[t].max(need - grid.hgap);
            }
        }
    }
    (track_gap, track_cross)
}

fn layout_panel(
    ctx: &mut GridCtx<'_>,
    panel: Option<usize>,
) -> Result<PanelOutcome, LayoutFailure> {
    let items = panel_items(ctx, panel);
    let item_count = items.len();
    let path: Vec<usize> = match panel {
        None => Vec::new(),
        Some(ci) => ctx.clusters[ci].path.clone(),
    };
    let nested_cluster_panel = panel.is_some()
        && path.len() <= 3
        && items.iter().any(|it| matches!(it, ItemKind::Cluster(_)))
        && local_graph_attr(ctx.g, &path, "grid-rows").is_none()
        && local_graph_attr(ctx.g, &path, "grid-columns").is_none();
    let map_matrix = parse_grid_map(ctx.g, &path)?;
    let map_areas: Option<Vec<MapArea>> = match map_matrix.as_ref() {
        Some(m) => Some(assign_grid_map(ctx, &items, m)?),
        None => None,
    };
    let mut child_outcomes: HashMap<usize, PanelOutcome> = HashMap::new();
    for item in &items {
        if let ItemKind::Cluster(ci) = *item {
            let out = layout_panel(ctx, Some(ci))?;
            child_outcomes.insert(ci, out);
        }
    }
    if item_count == 0 {
        if let Some(ci) = panel {
            let is_grid_panel = local_graph_attr(ctx.g, &path, "grid-rows").is_some()
                || local_graph_attr(ctx.g, &path, "grid-columns").is_some();
            let (px, py) = if is_grid_panel {
                (20.0, 20.0)
            } else {
                panel_padding(ctx.g, &path, DEFAULT_GAP, DEFAULT_GAP)
            };
            let label_dimen = ctx.clusters[ci].label_dimen;
            let pad_top = py
                + label_dimen
                    .map(|(_, lh)| lh + CLUSTER_LABEL_PADDING)
                    .unwrap_or(0.0);
            let mut bbox = Rect {
                x: -px,
                y: -pad_top,
                w: 2.0 * px,
                h: pad_top + py,
            };
            if let Some((lw, _)) = label_dimen
                && lw + 2.0 * LABEL_PADDING > bbox.w
            {
                let extra = (lw + 2.0 * LABEL_PADDING - bbox.w) / 2.0;
                bbox.x -= extra;
                bbox.w += 2.0 * extra;
            }
            if is_grid_panel
                && let Some((lw, _)) = label_dimen
                && lw + 48.0 > bbox.w
            {
                let extra = (lw + 48.0 - bbox.w) / 2.0;
                bbox.x -= extra;
                bbox.w += 2.0 * extra;
            }
            let label_pos = label_dimen.map(|_| {
                if is_grid_panel {
                    (0.0, bbox.y + bbox.h / 2.0 + 7.5)
                } else {
                    (0.0, -pad_top / 2.0)
                }
            });
            return Ok(PanelOutcome {
                bbox,
                label_pos,
                total_w: 0.0,
                total_h: 0.0,
                ..PanelOutcome::default()
            });
        }
        return Ok(PanelOutcome::empty());
    }
    let mut init_w = Vec::with_capacity(item_count);
    let mut init_h = Vec::with_capacity(item_count);
    for item in &items {
        match *item {
            ItemKind::Node(global) => {
                init_w.push(ctx.node_w[global]);
                init_h.push(ctx.node_h[global]);
            }
            ItemKind::Cluster(ci) => {
                let bbox = child_outcomes.get(&ci).map(|o| o.bbox).unwrap_or(Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                });
                init_w.push(bbox.w);
                init_h.push(bbox.h);
            }
        }
    }
    let required = panel.is_none();
    let map_dims = map_matrix
        .as_ref()
        .map(|m| (m.len() as i64, m[0].len() as i64));
    let mut grid = new_grid(ctx.g, &path, required, map_dims, init_w, init_h)?;
    if nested_cluster_panel {
        grid.hgap = 20.0;
        grid.vgap = 20.0;
    }
    let level_edges = build_level_edges(ctx, &items);
    let (pairs, neighbor_count) = build_pairs(ctx, &level_edges, item_count);
    let early_groups = if map_areas.is_none() && (grid.rows == 0 || grid.columns == 0) {
        Some(dynamic_groups(&grid))
    } else {
        None
    };

    let mut margins = vec![Margin::default(); item_count];
    let mut label_pos = vec![None; item_count];
    if ctx.cell_labels {
        for (i, item) in items.iter().enumerate() {
            if let ItemKind::Node(global) = *item {
                if let Some(pos) = plan_cell_position(
                    ctx,
                    &grid,
                    &items,
                    i,
                    &level_edges,
                    early_groups.as_deref(),
                    map_areas.as_deref(),
                )? {
                    if let Some((lw, lh)) = ctx.node_xlabel.get(global).copied().flatten() {
                        margins[i] =
                            compute_margin(pos, ctx.node_w[global], ctx.node_h[global], lw, lh);
                        label_pos[i] = Some(pos);
                    }
                }
            }
        }
    }
    let parent_is_grid = local_graph_attr(ctx.g, &path, "grid-rows").is_some()
        || local_graph_attr(ctx.g, &path, "grid-columns").is_some();
    for (i, item) in items.iter().enumerate() {
        match *item {
            ItemKind::Node(global) => {
                ctx.node_plain[global] = is_plain_shape(ctx.g, global) && margins[i].is_zero();
            }
            ItemKind::Cluster(ci) => {
                let path = &ctx.clusters[ci].path;
                let is_grid = local_graph_attr(ctx.g, path, "grid-rows").is_some()
                    || local_graph_attr(ctx.g, path, "grid-columns").is_some();
                if parent_is_grid
                    && !is_grid
                    && let Some((_, lh)) = ctx.clusters[ci].label_dimen
                {
                    let (_, py) = panel_padding(ctx.g, path, DEFAULT_GAP, DEFAULT_GAP);
                    let extra = (lh + 2.0 * LABEL_PADDING).max(py) - py;
                    let label_margin = lh + LABEL_PADDING;
                    let has_icon = local_graph_attr(ctx.g, path, "icon").is_some();
                    let desired = if has_icon { 69.0_f64.max(label_margin) } else { label_margin };
                    margins[i].top = margins[i].top.max((desired - extra).max(0.0));
                }
            }
        }
    }
    for i in 0..item_count {
        let m = margins[i];
        grid.w[i] += m.left + m.right;
        grid.h[i] += m.top + m.bottom;
    }
    // Facing side labels share a gutter (d2 spaceNames).
    if ctx.cell_labels && grid.rows != 0 && grid.columns != 0 {
        let mut left_ext = vec![0.0f64; grid.columns];
        let mut right_ext = vec![0.0f64; grid.columns];
        for (i, item) in items.iter().enumerate() {
            let (ItemKind::Node(global), Some(pos)) = (*item, label_pos[i]) else {
                continue;
            };
            if !pos.is_side() {
                continue;
            }
            let Some((lw, _)) = ctx.node_xlabel.get(global).copied().flatten() else {
                continue;
            };
            let ext = lw + 2.0 * LABEL_PADDING;
            let (_, col) = area_of(&grid, i);
            if col < grid.columns {
                if pos.is_left() {
                    left_ext[col] = left_ext[col].max(ext);
                } else {
                    right_ext[col] = right_ext[col].max(ext);
                }
            }
        }
        for c in 0..grid.columns.saturating_sub(1) {
            let required = right_ext[c] + left_ext[c + 1];
            if required > grid.hgap && c < grid.col_gap_extra.len() {
                let extra = required - grid.hgap;
                grid.col_gap_extra[c] = grid.col_gap_extra[c].max(extra);
            }
        }
    }
    apply_face_spacing(ctx, &mut grid, &pairs, &neighbor_count);
    apply_evenly_caption_extras(ctx, &mut grid, &items, &margins, &level_edges, &pairs);

    apply_loop_gutters(ctx, &mut grid, &items, map_areas.as_deref());
    let (placed, total_w, total_h, tracks) = if let Some(areas) = map_areas.as_ref() {
        let (placed, total_w, total_h) = layout_mapped(&grid, areas);
        (placed, total_w, total_h, None)
    } else if grid.rows != 0 && grid.columns != 0 {
        let (placed, total_w, total_h) = layout_evenly(&grid);
        (placed, total_w, total_h, None)
    } else {
        let groups = dynamic_groups(&grid);
        let (mut track_gap, mut track_cross) =
            dynamic_caption_extras(ctx, &grid, &items, &margins, &level_edges, &pairs, &groups);
        if grid.row_directed {
            for (r, row) in groups.iter().enumerate() {
                for (pos, &it) in row.iter().enumerate() {
                    let over = loop_overhang(ctx, &items, it);
                    if over <= 0.0 {
                        continue;
                    }
                    if pos + 1 < row.len() {
                        if r < track_gap.len() {
                            let need = (over - grid.hgap).max(0.0);
                            track_gap[r] = track_gap[r].max(need);
                        }
                    } else {
                        grid.trailing_w = grid.trailing_w.max(over);
                    }
                }
            }
        } else {
            for (c, col) in groups.iter().enumerate() {
                let over = col
                    .iter()
                    .map(|&it| loop_overhang(ctx, &items, it))
                    .fold(0.0f64, f64::max);
                if over <= 0.0 {
                    continue;
                }
                if c + 1 < groups.len() {
                    if c < track_cross.len() {
                        let need = (over - grid.hgap).max(0.0);
                        track_cross[c] = track_cross[c].max(need);
                    }
                } else {
                    grid.trailing_w = grid.trailing_w.max(over);
                }
            }
        }
        let (placed, total_w, total_h) =
            place_dynamic(&grid, &groups, &track_gap, &track_cross, ctx.d2_resize);
        (placed, total_w, total_h, Some(groups))
    };

    let mut node_centers: HashMap<usize, (f64, f64)> = HashMap::new();
    let mut node_sizes: HashMap<usize, (f64, f64)> = HashMap::new();
    let mut cluster_boxes: HashMap<usize, Rect> = HashMap::new();
    let mut cluster_labels: HashMap<usize, (f64, f64)> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        let p = placed[i];
        match *item {
            ItemKind::Node(global) => {
                let m = margins[i];
                let inner_w = (p.w - m.left - m.right).max(0.0);
                let inner_h = (p.h - m.top - m.bottom).max(0.0);
                let cx = p.x + m.left + inner_w / 2.0;
                let cy = p.y + m.top + inner_h / 2.0;
                node_centers.insert(global, (cx, cy));
                node_sizes.insert(global, (inner_w, inner_h));
            }
            ItemKind::Cluster(ci) => {
                let Some(child) = child_outcomes.get(&ci) else {
                    continue;
                };
                let bbox = child.bbox;
                let m = margins[i];
                let inner_w = (p.w - m.left - m.right).max(0.0);
                let inner_h = (p.h - m.top - m.bottom).max(0.0);
                let new_x = p.x + m.left + (inner_w - bbox.w) / 2.0;
                let new_y = p.y + m.top + (inner_h - bbox.h) / 2.0;
                let shift_x = new_x - bbox.x;
                let shift_y = new_y - bbox.y;
                for (&n, &(cx, cy)) in &child.node_centers {
                    node_centers.insert(n, (cx + shift_x, cy + shift_y));
                }
                for (&n, &(w, h)) in &child.node_sizes {
                    node_sizes.insert(n, (w, h));
                }
                for (&cj, r) in &child.cluster_boxes {
                    cluster_boxes.insert(
                        cj,
                        Rect {
                            x: r.x + shift_x,
                            y: r.y + shift_y,
                            w: r.w,
                            h: r.h,
                        },
                    );
                }
                for (&cj, &(lx, ly)) in &child.cluster_labels {
                    cluster_labels.insert(cj, (lx + shift_x, ly + shift_y));
                }
                cluster_boxes.insert(
                    ci,
                    Rect {
                        x: new_x,
                        y: new_y,
                        w: bbox.w,
                        h: bbox.h,
                    },
                );
                if let Some(lp) = child.label_pos {
                    cluster_labels.insert(ci, (lp.0 + shift_x, lp.1 + shift_y));
                }
            }
        }
    }

    // Bar-route hints for dynamic grids (d2 barNeighbors / barRoutes).
    if ctx.bar_routes
        && let Some(groups) = tracks.as_ref()
    {
        let mut bars: HashSet<(usize, usize)> = HashSet::new();
        for (ti, track) in groups.iter().enumerate() {
            if track.len() != 1 {
                continue;
            }
            let bar = track[0];
            if ti > 0 && groups[ti - 1].len() >= 2 {
                for &cell in &groups[ti - 1] {
                    bars.insert((bar, cell));
                }
            }
            if ti + 1 < groups.len() && groups[ti + 1].len() >= 2 {
                for &cell in &groups[ti + 1] {
                    bars.insert((bar, cell));
                }
            }
        }
        if !bars.is_empty() {
            let mut counts: HashMap<(usize, usize), usize> = HashMap::new();
            for le in &level_edges {
                if matches!(items[le.a], ItemKind::Node(_))
                    && matches!(items[le.b], ItemKind::Node(_))
                {
                    *counts.entry(pair_key(le.a, le.b)).or_default() += 1;
                }
            }
            for le in &level_edges {
                let (ItemKind::Node(ga), ItemKind::Node(gb)) = (items[le.a], items[le.b]) else {
                    continue;
                };
                if counts.get(&pair_key(le.a, le.b)).copied().unwrap_or(0) != 1 {
                    continue;
                }
                if ctx.edge_label.get(le.ei).copied().flatten().is_some()
                    || edge_has_custom_arrow(ctx.g, le.ei)
                {
                    continue;
                }
                if !item_plain(&items, &margins, ctx, le.a)
                    || !item_plain(&items, &margins, ctx, le.b)
                {
                    continue;
                }
                let _ = (ga, gb);
                let bar_is_src = if bars.contains(&(le.b, le.a)) {
                    false
                } else if bars.contains(&(le.a, le.b)) {
                    true
                } else {
                    continue;
                };
                ctx.bar_hints.insert(
                    le.ei,
                    BarHint {
                        bar_is_src,
                        align_x: grid.row_directed,
                        align_coord: None,
                    },
                );
            }
        }
    }

    // Mapped-grid bar routes (d2 `alignMapEdge`): adjacent spanned areas
    // align a straight shaft on the natural box overlap midpoint.
    if ctx.bar_routes
        && let Some(areas) = map_areas.as_ref()
    {
        let mut counts: HashMap<(usize, usize), usize> = HashMap::new();
        for le in &level_edges {
            if matches!(items[le.a], ItemKind::Node(_)) && matches!(items[le.b], ItemKind::Node(_))
            {
                *counts.entry(pair_key(le.a, le.b)).or_default() += 1;
            }
        }
        for le in &level_edges {
            let (ItemKind::Node(ga), ItemKind::Node(gb)) = (items[le.a], items[le.b]) else {
                continue;
            };
            if counts.get(&pair_key(le.a, le.b)).copied().unwrap_or(0) != 1 {
                continue;
            }
            if ctx.edge_label.get(le.ei).copied().flatten().is_some()
                || edge_has_custom_arrow(ctx.g, le.ei)
            {
                continue;
            }
            if !item_plain(&items, &margins, ctx, le.a) || !item_plain(&items, &margins, ctx, le.b)
            {
                continue;
            }
            let (Some(&ac), Some(&bc)) = (node_centers.get(&ga), node_centers.get(&gb)) else {
                continue;
            };
            let sa = areas[le.a];
            let sb = areas[le.b];
            let ax1 = ac.0 - ctx.node_w[ga] / 2.0;
            let ax2 = ac.0 + ctx.node_w[ga] / 2.0;
            let bx1 = bc.0 - ctx.node_w[gb] / 2.0;
            let bx2 = bc.0 + ctx.node_w[gb] / 2.0;
            let ay1 = ac.1 - ctx.node_h[ga] / 2.0;
            let ay2 = ac.1 + ctx.node_h[ga] / 2.0;
            let by1 = bc.1 - ctx.node_h[gb] / 2.0;
            let by2 = bc.1 + ctx.node_h[gb] / 2.0;
            let vertical_touch = (sa.cols > 1 || sb.cols > 1)
                && (sa.row + sa.rows == sb.row || sb.row + sb.rows == sa.row);
            let horizontal_touch = (sa.rows > 1 || sb.rows > 1)
                && (sa.col + sa.cols == sb.col || sb.col + sb.cols == sa.col);
            if vertical_touch {
                let left = ax1.max(bx1);
                let right = ax2.min(bx2);
                if left + EPS < right {
                    ctx.bar_hints.insert(
                        le.ei,
                        BarHint {
                            bar_is_src: true,
                            align_x: true,
                            align_coord: Some((left + right) / 2.0),
                        },
                    );
                }
            } else if horizontal_touch {
                let top = ay1.max(by1);
                let bottom = ay2.min(by2);
                if top + EPS < bottom {
                    ctx.bar_hints.insert(
                        le.ei,
                        BarHint {
                            bar_is_src: true,
                            align_x: false,
                            align_coord: Some((top + bottom) / 2.0),
                        },
                    );
                }
            }
        }
    }

    let mut bbox = Rect {
        x: 0.0,
        y: 0.0,
        w: total_w,
        h: total_h,
    };
    let mut label_pos_out = None;
    if let Some(ci) = panel {
        let (mut px, py) = panel_padding(ctx.g, &path, grid.hgap, grid.vgap);
        if nested_cluster_panel {
            px = 20.0;
        }
        let label_dimen = ctx.clusters[ci].label_dimen;
        let label_w = label_dimen
            .map(|(lw, _)| lw + 2.0 * LABEL_PADDING)
            .unwrap_or(0.0);
        let label_h = label_dimen
            .map(|(_, lh)| lh + 2.0 * LABEL_PADDING)
            .unwrap_or(0.0);
        let mut top_pad = py.max(label_h);
        let bottom_pad = py;
        let mut side_pad = px;
        if label_w > total_w {
            side_pad = side_pad.max((label_w - total_w) / 2.0);
        }
        let is_grid_panel = local_graph_attr(ctx.g, &path, "grid-rows").is_some()
            || local_graph_attr(ctx.g, &path, "grid-columns").is_some();
        if is_grid_panel && local_graph_attr(ctx.g, &path, "icon").is_some() {
            const GRID_ICON_SIZE: f64 = 74.0;
            top_pad = top_pad.max(GRID_ICON_SIZE);
            if let Some((lw, _)) = label_dimen {
                side_pad = side_pad.max(GRID_ICON_SIZE);
                let min_w = 2.0 * GRID_ICON_SIZE + lw + 2.0 * LABEL_PADDING;
                let overflow = min_w - total_w;
                if overflow > 0.0 {
                    side_pad = side_pad.max(overflow / 2.0);
                }
            }
        }
        if let Some((ew, eh)) = ctx.clusters[ci].explicit {
            let w = ew.max(total_w + 2.0 * side_pad);
            let h = eh.max(total_h + top_pad + bottom_pad);
            let dx = ((w - total_w) / 2.0).floor();
            let dy = top_pad + (h - top_pad - bottom_pad - total_h) / 2.0;
            for center in node_centers.values_mut() {
                center.0 += dx;
                center.1 += dy;
            }
            for rect in cluster_boxes.values_mut() {
                rect.x += dx;
                rect.y += dy;
            }
            for pos in cluster_labels.values_mut() {
                pos.0 += dx;
                pos.1 += dy;
            }
            label_pos_out = label_dimen.map(|(_, lh)| (w / 2.0, lh / 2.0 + LABEL_PADDING));
            bbox = Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            };
        } else {
            bbox = Rect {
                x: -side_pad.floor(),
                y: -top_pad,
                w: total_w + 2.0 * side_pad,
                h: total_h + top_pad + bottom_pad,
            };
            label_pos_out = label_dimen.map(|_| (total_w / 2.0, -top_pad / 2.0));
        }
    }
    Ok(PanelOutcome {
        bbox,
        label_pos: label_pos_out,
        total_w,
        total_h,
        node_centers,
        node_sizes,
        cluster_boxes,
        cluster_labels,
    })
}

fn to_gv(p: (f64, f64), total_w: f64, total_h: f64) -> (f64, f64) {
    (p.0 - total_w / 2.0, total_h / 2.0 - p.1)
}

fn make_spline(pts: &[(f64, f64)]) -> Option<Spline> {
    if pts.len() < 2 {
        return None;
    }
    let mut lo = (f64::MAX, f64::MAX);
    let mut hi = (f64::MIN, f64::MIN);
    for &p in pts {
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    let mut cubic: Vec<(f64, f64)> = vec![pts[0]];
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        cubic.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
        cubic.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
        cubic.push(b);
    }
    Some(Spline {
        list: vec![Bezier {
            list: cubic,
            sflag: 0,
            eflag: 0,
            sp: (0.0, 0.0),
            ep: (0.0, 0.0),
        }],
        bb: (lo, hi),
    })
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.right() - EPS
        && b.x < a.right() - EPS
        && a.y < b.bottom() - EPS
        && b.y < a.bottom() - EPS
}

fn seg_rect_intersect(a: (f64, f64), b: (f64, f64), r: Rect) -> bool {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let clip = |p: f64, q: f64, t0: &mut f64, t1: &mut f64| -> bool {
        if p == 0.0 {
            return q >= 0.0;
        }
        let t = q / p;
        if p < 0.0 {
            if t > *t1 {
                return false;
            }
            if t > *t0 {
                *t0 = t;
            }
        } else {
            if t < *t0 {
                return false;
            }
            if t < *t1 {
                *t1 = t;
            }
        }
        true
    };
    if !clip(-dx, a.0 - r.x, &mut t0, &mut t1)
        || !clip(dx, r.right() - a.0, &mut t0, &mut t1)
        || !clip(-dy, a.1 - r.y, &mut t0, &mut t1)
        || !clip(dy, r.bottom() - a.1, &mut t0, &mut t1)
    {
        return false;
    }
    t0 <= t1
}

fn seg_hits_rect_open(a: (f64, f64), b: (f64, f64), r: Rect) -> bool {
    if r.w <= 2.0 * EPS || r.h <= 2.0 * EPS {
        return false;
    }
    let inner = Rect {
        x: r.x + EPS,
        y: r.y + EPS,
        w: r.w - 2.0 * EPS,
        h: r.h - 2.0 * EPS,
    };
    seg_rect_intersect(a, b, inner)
}

fn through_cell(points: &[(f64, f64)], r: Rect) -> bool {
    if r.w <= 2.0 || r.h <= 2.0 {
        return false;
    }
    let inner = Rect {
        x: r.x + 1.0,
        y: r.y + 1.0,
        w: r.w - 2.0,
        h: r.h - 2.0,
    };
    points
        .windows(2)
        .any(|w| seg_rect_intersect(w[0], w[1], inner))
}

fn clip_from_inside(p0: (f64, f64), toward: (f64, f64), r: Rect) -> (f64, f64) {
    let dx = toward.0 - p0.0;
    let dy = toward.1 - p0.1;
    if dx == 0.0 && dy == 0.0 {
        return p0;
    }
    let mut t = f64::INFINITY;
    if dx > 0.0 {
        t = t.min((r.right() - p0.0) / dx);
    } else if dx < 0.0 {
        t = t.min((r.x - p0.0) / dx);
    }
    if dy > 0.0 {
        t = t.min((r.bottom() - p0.1) / dy);
    } else if dy < 0.0 {
        t = t.min((r.y - p0.1) / dy);
    }
    if t.is_finite() && t > 0.0 {
        (p0.0 + dx * t, p0.1 + dy * t)
    } else {
        p0
    }
}

fn simplify_route(points: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for p in points {
        if out
            .last()
            .is_some_and(|l| (l.0 - p.0).abs() < EPS && (l.1 - p.1).abs() < EPS)
        {
            continue;
        }
        out.push(p);
    }
    let mut i = 1usize;
    while out.len() >= 3 && i + 1 < out.len() {
        let a = out[i - 1];
        let b = out[i];
        let c = out[i + 1];
        let cross = (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0);
        let dot = (b.0 - a.0) * (c.0 - b.0) + (b.1 - a.1) * (c.1 - b.1);
        if cross.abs() < 1e-4 && dot >= -EPS {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    out
}

fn clip_route(route: Vec<(f64, f64)>, src: Rect, dst: Rect) -> Vec<(f64, f64)> {
    let mut pts = simplify_route(route);
    if pts.len() < 2 {
        return pts;
    }
    let last = pts.len() - 1;
    let start = clip_from_inside(pts[0], pts[1], src);
    let end = clip_from_inside(pts[last], pts[last - 1], dst);
    pts[0] = start;
    pts[last] = end;
    simplify_route(pts)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

fn touching_faces(a: Rect, b: Rect) -> bool {
    ((close(a.right(), b.x) || close(b.right(), a.x))
        && a.y <= b.bottom() + EPS
        && b.y <= a.bottom() + EPS)
        || ((close(a.bottom(), b.y) || close(b.bottom(), a.y))
            && a.x <= b.right() + EPS
            && b.x <= a.right() + EPS)
}

fn route_anchor(route: &[(f64, f64)], fraction: f64) -> ((f64, f64), (f64, f64)) {
    if route.is_empty() {
        return ((0.0, 0.0), (1.0, 0.0));
    }
    if route.len() == 1 {
        return (route[0], (1.0, 0.0));
    }
    let mut total = 0.0;
    for w in route.windows(2) {
        total += ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
    }
    if total <= EPS {
        return (route[0], (1.0, 0.0));
    }
    let target = (total * fraction).clamp(0.0, total);
    let mut acc = 0.0;
    for (i, w) in route.windows(2).enumerate() {
        let dx = w[1].0 - w[0].0;
        let dy = w[1].1 - w[0].1;
        let len = (dx * dx + dy * dy).sqrt();
        if len <= EPS {
            continue;
        }
        let is_last = i + 2 == route.len();
        if target <= acc + len + EPS || is_last {
            let t = ((target - acc) / len).clamp(0.0, 1.0);
            return ((w[0].0 + dx * t, w[0].1 + dy * t), (dx / len, dy / len));
        }
        acc += len;
    }
    let last = route[route.len() - 1];
    (last, (1.0, 0.0))
}

fn place_caption(
    route: &[(f64, f64)],
    lw: f64,
    lh: f64,
    enabled: bool,
    clearance: f64,
    cell_boxes: &[Rect],
    placed: &[Rect],
    prior_routes: &[Vec<(f64, f64)>],
) -> (f64, f64) {
    let (mid, _) = route_anchor(route, 0.5);
    if !enabled {
        return mid;
    }
    let fractions = [0.5, 0.4, 0.6, 0.3, 0.7, 0.25, 0.75, 0.2, 0.8, 0.15, 0.85];
    let offsets = [0.0, 1.0, -1.0, 2.0, -2.0];
    let check =
        |anchor: (f64, f64), tangent: (f64, f64), off: f64, step: f64| -> Option<(f64, f64)> {
            let nx = -tangent.1;
            let ny = tangent.0;
            let cx = anchor.0 + nx * off * step;
            let cy = anchor.1 + ny * off * step;
            let cand = Rect {
                x: cx - lw / 2.0,
                y: cy - lh / 2.0,
                w: lw,
                h: lh,
            };
            if cell_boxes
                .iter()
                .any(|c| rects_overlap(cand, c.inflate(clearance)))
            {
                return None;
            }
            if placed.iter().any(|p| rects_overlap(cand, p.inflate(1.0))) {
                return None;
            }
            let wire_clear = cand.inflate(2.0);
            if prior_routes.iter().any(|r| {
                r.windows(2)
                    .any(|w| seg_rect_intersect(w[0], w[1], wire_clear))
            }) {
                return None;
            }
            Some((cx, cy))
        };
    for &f in &fractions {
        let (anchor, tangent) = route_anchor(route, f);
        let step = if tangent.1.abs() <= EPS {
            lh / 2.0 + clearance + 2.0
        } else if tangent.0.abs() <= EPS {
            lw / 2.0 + clearance + 2.0
        } else {
            lw.min(lh) / 2.0 + clearance + 2.0
        };
        for &off in &offsets {
            if let Some(p) = check(anchor, tangent, off, step) {
                return p;
            }
        }
    }
    // Global fallback: wider deterministic offsets along the whole route.
    for &f in &fractions {
        let (anchor, tangent) = route_anchor(route, f);
        let base = if tangent.1.abs() <= EPS {
            lh / 2.0 + clearance + 2.0
        } else if tangent.0.abs() <= EPS {
            lw / 2.0 + clearance + 2.0
        } else {
            lw.min(lh) / 2.0 + clearance + 2.0
        };
        for k in 3..=8 {
            for &sign in &[1.0, -1.0] {
                if let Some(p) = check(anchor, tangent, sign * k as f64, base) {
                    return p;
                }
            }
        }
    }
    mid
}

struct HeapState {
    cost: f64,
    state: usize,
    seq: u64,
}
impl PartialEq for HeapState {
    fn eq(&self, other: &Self) -> bool {
        self.cost.total_cmp(&other.cost) == Ordering::Equal && self.seq == other.seq
    }
}
impl Eq for HeapState {}
impl Ord for HeapState {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}
impl PartialOrd for HeapState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn sort_dedup_coords(v: &mut Vec<f64>) {
    v.sort_by(|a, b| a.total_cmp(b));
    v.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
}

fn coord_index(v: &[f64], target: f64) -> Option<usize> {
    v.iter().position(|x| (x - target).abs() < 1e-3)
}

fn point_in_rect_open(p: (f64, f64), r: Rect) -> bool {
    p.0 > r.x + EPS && p.0 < r.right() - EPS && p.1 > r.y + EPS && p.1 < r.bottom() - EPS
}

fn detour_route(
    src_rect: Rect,
    dst_rect: Rect,
    src_center: (f64, f64),
    dst_center: (f64, f64),
    obstacles: &[Rect],
    clearance: f64,
    inner: Option<Rect>,
) -> Option<Vec<(f64, f64)>> {
    let bx1 = src_center.0.min(dst_center.0) - 100.0 - clearance * 4.0;
    let bx2 = src_center.0.max(dst_center.0) + 100.0 + clearance * 4.0;
    let by1 = src_center.1.min(dst_center.1) - 100.0 - clearance * 4.0;
    let by2 = src_center.1.max(dst_center.1) + 100.0 + clearance * 4.0;
    let bbox = Rect {
        x: bx1,
        y: by1,
        w: bx2 - bx1,
        h: by2 - by1,
    };
    let bcx = bbox.x + bbox.w / 2.0;
    let bcy = bbox.y + bbox.h / 2.0;
    let mut rel: Vec<Rect> = obstacles
        .iter()
        .copied()
        .filter(|r| rects_overlap(*r, bbox))
        .collect();
    if rel.len() > MAX_DETOUR_OBSTACLES {
        // Bounded adaptive search: keep the obstacles closest to the route
        // bounding box instead of rejecting the whole detour.
        rel.sort_by(|a, b| {
            let da = (a.x + a.w / 2.0 - bcx).powi(2) + (a.y + a.h / 2.0 - bcy).powi(2);
            let db = (b.x + b.w / 2.0 - bcx).powi(2) + (b.y + b.h / 2.0 - bcy).powi(2);
            da.total_cmp(&db)
                .then_with(|| a.x.total_cmp(&b.x))
                .then_with(|| a.y.total_cmp(&b.y))
                .then_with(|| a.w.total_cmp(&b.w))
                .then_with(|| a.h.total_cmp(&b.h))
        });
        rel.truncate(MAX_DETOUR_OBSTACLES);
    }
    rel.sort_by(|a, b| {
        a.x.total_cmp(&b.x)
            .then_with(|| a.y.total_cmp(&b.y))
            .then_with(|| a.w.total_cmp(&b.w))
            .then_with(|| a.h.total_cmp(&b.h))
    });
    let inflated: Vec<Rect> = rel.iter().map(|r| r.inflate(clearance)).collect();
    let mut xs = vec![src_center.0, dst_center.0];
    let mut ys = vec![src_center.1, dst_center.1];
    for r in &inflated {
        xs.push(r.x);
        xs.push(r.right());
        ys.push(r.y);
        ys.push(r.bottom());
    }
    if let Some(inner) = inner {
        xs.push(inner.x);
        xs.push(inner.right());
        ys.push(inner.y);
        ys.push(inner.bottom());
    }
    if let Some(inner) = inner {
        xs.retain(|x| *x >= inner.x - EPS && *x <= inner.right() + EPS);
        ys.retain(|y| *y >= inner.y - EPS && *y <= inner.bottom() + EPS);
    }
    sort_dedup_coords(&mut xs);
    sort_dedup_coords(&mut ys);
    if xs.len() > MAX_DETOUR_LINES || ys.len() > MAX_DETOUR_LINES {
        return None;
    }
    let nx = xs.len();
    let ny = ys.len();
    let Some(sxi) = coord_index(&xs, src_center.0) else {
        return None;
    };
    let Some(syi) = coord_index(&ys, src_center.1) else {
        return None;
    };
    let Some(dxi) = coord_index(&xs, dst_center.0) else {
        return None;
    };
    let Some(dyi) = coord_index(&ys, dst_center.1) else {
        return None;
    };
    let start_node = syi * nx + sxi;
    let goal_node = dyi * nx + dxi;
    let mut valid = vec![false; nx * ny];
    for yi in 0..ny {
        for xi in 0..nx {
            let node = yi * nx + xi;
            let p = (xs[xi], ys[yi]);
            let blocked = inflated.iter().any(|r| point_in_rect_open(p, *r));
            let in_src = node != start_node && point_in_rect_open(p, src_rect);
            let in_dst = node != goal_node && point_in_rect_open(p, dst_rect);
            valid[node] = !blocked && !in_src && !in_dst;
        }
    }
    if !valid[start_node] || !valid[goal_node] {
        return None;
    }
    let clear = |a: (f64, f64), b: (f64, f64)| -> bool {
        !inflated.iter().any(|r| seg_hits_rect_open(a, b, *r))
    };
    let total_states = nx * ny * 3;
    let mut dist = vec![f64::INFINITY; total_states];
    let mut prev = vec![usize::MAX; total_states];
    let start_state = start_node * 3;
    dist[start_state] = 0.0;
    let mut heap: BinaryHeap<HeapState> = BinaryHeap::new();
    let mut seq = 0u64;
    heap.push(HeapState {
        cost: 0.0,
        state: start_state,
        seq,
    });
    let mut goal_state = None;
    let mut expanded = 0usize;
    while let Some(hs) = heap.pop() {
        expanded += 1;
        if expanded > MAX_DETOUR_STATES {
            break;
        }
        if hs.cost > dist[hs.state] + 1e-9 {
            continue;
        }
        let node = hs.state / 3;
        let dir = hs.state % 3;
        if node == goal_node {
            goal_state = Some(hs.state);
            break;
        }
        let xi = node % nx;
        let yi = node / nx;
        let p = (xs[xi], ys[yi]);
        let mut relax = |n2: usize, newdir: u8, add: f64| {
            if !valid[n2] {
                return;
            }
            let q = (xs[n2 % nx], ys[n2 / nx]);
            if !clear(p, q) {
                return;
            }
            let turn = if dir != 0 && dir != newdir as usize {
                MINIMUM_BEND_OFFSET
            } else {
                0.0
            };
            let nstate = n2 * 3 + newdir as usize;
            let nd = hs.cost + add + turn;
            if nd < dist[nstate] - 1e-9 {
                dist[nstate] = nd;
                prev[nstate] = hs.state;
                seq += 1;
                heap.push(HeapState {
                    cost: nd,
                    state: nstate,
                    seq,
                });
            }
        };
        if xi > 0 {
            relax(yi * nx + (xi - 1), 1, xs[xi] - xs[xi - 1]);
        }
        if xi + 1 < nx {
            relax(yi * nx + (xi + 1), 1, xs[xi + 1] - xs[xi]);
        }
        if yi > 0 {
            relax((yi - 1) * nx + xi, 2, ys[yi] - ys[yi - 1]);
        }
        if yi + 1 < ny {
            relax((yi + 1) * nx + xi, 2, ys[yi + 1] - ys[yi]);
        }
    }
    if let Some(gs) = goal_state {
        let mut states = Vec::new();
        let mut s = gs;
        while s != usize::MAX {
            states.push(s);
            if s == start_state {
                break;
            }
            s = prev[s];
        }
        if states.last() == Some(&start_state) {
            states.reverse();
            let mut pts: Vec<(f64, f64)> = states
                .iter()
                .map(|st| {
                    let node = st / 3;
                    (xs[node % nx], ys[node / nx])
                })
                .collect();
            pts[0] = src_center;
            let last = pts.len() - 1;
            pts[last] = dst_center;
            let route = clip_route(pts, src_rect, dst_rect);
            if route.len() >= 2 {
                return Some(route);
            }
        }
    }
    // Fallback: one-bend L routes checked against the unobstructed cells.
    let candidates = [
        vec![src_center, (dst_center.0, src_center.1), dst_center],
        vec![src_center, (src_center.0, dst_center.1), dst_center],
    ];
    for cand in candidates {
        let route = clip_route(cand, src_rect, dst_rect);
        if route.len() < 2 {
            continue;
        }
        let blocked = route
            .windows(2)
            .any(|w| obstacles.iter().any(|r| through_cell(&[w[0], w[1]], *r)));
        if !blocked {
            return Some(route);
        }
    }
    None
}

fn cluster_depth(clusters: &[ClusterInfo], mut ci: usize) -> usize {
    let mut d = 0;
    while let Some(p) = clusters[ci].parent {
        d += 1;
        ci = p;
    }
    d
}

fn common_cluster_inner(
    ctx: &GridCtx<'_>,
    tail: usize,
    head: usize,
    cluster_boxes: &HashMap<usize, Rect>,
) -> Option<Rect> {
    let mut best: Option<(usize, usize)> = None;
    for (ci, c) in ctx.clusters.iter().enumerate() {
        if c.all_nodes.binary_search(&tail).is_ok() && c.all_nodes.binary_search(&head).is_ok() {
            let depth = cluster_depth(&ctx.clusters, ci);
            if best.is_none_or(|(_, d)| depth > d) {
                best = Some((ci, depth));
            }
        }
    }
    best.and_then(|(ci, _)| cluster_boxes.get(&ci).copied())
}

fn text_dims(l: &Option<crate::common::shape::text::TextLabel>) -> Option<(f64, f64)> {
    l.as_ref()
        .filter(|l| !l.text.is_empty())
        .map(|l| (l.dimen.0, l.dimen.1))
}

struct RouteOutput {
    routes: SuppliedRoutes,
    supplied_any: bool,
}

// Cluster endpoint pseudo-ids sit above node ids; keep the sentinel within
// 32-bit usize on wasm32 while preserving the 64-bit value/mask layout.
#[cfg(target_pointer_width = "64")]
const CLUSTER_ENDPOINT_KEY: usize = 1 << 60;
#[cfg(not(target_pointer_width = "64"))]
const CLUSTER_ENDPOINT_KEY: usize = 1 << 30;

fn cluster_attr_name(e: &crate::cgraph::model::Edge, tail: bool) -> Option<String> {
    let base = if tail { "tail" } else { "head" };
    let names = [
        format!("{base}-cluster"),
        format!("{base}_cluster"),
        format!("{base}-container"),
        format!("{base}_container"),
    ];
    for name in names {
        if let Some(v) = e.attrs.get(&name) {
            let t = v.trim().trim_matches(|c| c == '"' || c == '\'');
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

fn resolve_cluster_name(ctx: &GridCtx<'_>, name: &str) -> Option<usize> {
    for (ci, c) in ctx.clusters.iter().enumerate() {
        let short = ctx.g.subgraph(&c.path).name();
        if short == name {
            return Some(ci);
        }
        let joined_slash = c
            .path
            .iter()
            .map(|seg| ctx.g.subgraph(&c.path[..=*seg]).name())
            .collect::<Vec<_>>()
            .join("/");
        if joined_slash == name {
            return Some(ci);
        }
        let joined_dot = c
            .path
            .iter()
            .map(|seg| ctx.g.subgraph(&c.path[..=*seg]).name())
            .collect::<Vec<_>>()
            .join(".");
        if joined_dot == name {
            return Some(ci);
        }
    }
    None
}

fn insert_cluster_crossings(route: &mut Vec<(f64, f64)>, clusters: &[Rect]) {
    if clusters.is_empty() || route.len() < 2 {
        return;
    }
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(route.len());
    out.push(route[0]);
    for seg in route.windows(2) {
        let a = seg[0];
        let b = seg[1];
        let mut hits: Vec<(f64, f64, f64)> = Vec::new();
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len = dx.abs() + dy.abs();
        if len > EPS {
            for r in clusters {
                // Segment intersections with the four frame edges.
                let edges = [
                    ((r.x, r.y), (r.right(), r.y)),
                    ((r.right(), r.y), (r.right(), r.bottom())),
                    ((r.right(), r.bottom()), (r.x, r.bottom())),
                    ((r.x, r.bottom()), (r.x, r.y)),
                ];
                for (p, q) in edges {
                    let ex = q.0 - p.0;
                    let ey = q.1 - p.1;
                    let denom = dx * ey - dy * ex;
                    if denom.abs() <= EPS {
                        continue;
                    }
                    let t = ((p.0 - a.0) * ey - (p.1 - a.1) * ex) / denom;
                    let u = ((p.0 - a.0) * dy - (p.1 - a.1) * dx) / denom;
                    if t > EPS && t < 1.0 - EPS && u >= -EPS && u <= 1.0 + EPS {
                        let pt = (a.0 + t * dx, a.1 + t * dy);
                        if hits
                            .iter()
                            .all(|h| (h.0 - pt.0).abs() > EPS || (h.1 - pt.1).abs() > EPS)
                        {
                            hits.push((pt.0, pt.1, t));
                        }
                    }
                }
            }
        }
        hits.sort_by(|x, y| x.2.total_cmp(&y.2));
        for (x, y, _) in hits {
            out.push((x, y));
        }
        out.push(b);
    }
    *route = out;
}

fn route_edges(ctx: &GridCtx<'_>, root: &PanelOutcome) -> Result<RouteOutput, LayoutFailure> {
    let n_edges = ctx.g.edges.len();
    let total_w = root.total_w;
    let total_h = root.total_h;
    let mut splines: Vec<Option<Spline>> = vec![None; n_edges];
    let mut edge_label_pos: Vec<Option<(f64, f64)>> = vec![None; n_edges];
    let mut edge_label_set: Vec<bool> = vec![false; n_edges];
    let mut edge_xlabel_pos: Vec<Option<(f64, f64)>> = vec![None; n_edges];
    let mut edge_xlabel_set: Vec<bool> = vec![false; n_edges];
    let mut head_label_pos: Vec<Option<(f64, f64)>> = vec![None; n_edges];
    let mut head_label_set: Vec<bool> = vec![false; n_edges];
    let mut tail_label_pos: Vec<Option<(f64, f64)>> = vec![None; n_edges];
    let mut tail_label_set: Vec<bool> = vec![false; n_edges];

    let mut boxes: Vec<(usize, Rect)> = root
        .node_centers
        .iter()
        .map(|(&g, &(cx, cy))| {
            let (w, h) = root
                .node_sizes
                .get(&g)
                .copied()
                .unwrap_or((ctx.node_w[g], ctx.node_h[g]));
            (
                g,
                Rect {
                    x: cx - w / 2.0,
                    y: cy - h / 2.0,
                    w,
                    h,
                },
            )
        })
        .collect();
    boxes.sort_by_key(|(g, _)| *g);
    let all_rects: Vec<Rect> = boxes.iter().map(|(_, r)| *r).collect();
    let rect_of: HashMap<usize, Rect> = boxes.iter().copied().collect();
    let mut cluster_rects: Vec<(usize, Rect)> =
        root.cluster_boxes.iter().map(|(&ci, &r)| (ci, r)).collect();
    cluster_rects.sort_by_key(|(ci, _)| *ci);

    #[derive(Clone, Copy)]
    struct EdgeEnds {
        tail_key: usize,
        head_key: usize,
        src_rect: Rect,
        src_c: (f64, f64),
        dst_rect: Rect,
        dst_c: (f64, f64),
    }
    let mut resolved: Vec<Option<EdgeEnds>> = Vec::with_capacity(n_edges);
    for e in &ctx.g.edges {
        let resolve =
            |node: usize, tail: bool| -> Result<Option<(usize, Rect, (f64, f64))>, LayoutFailure> {
                if let Some(name) = cluster_attr_name(e, tail) {
                    let ci = resolve_cluster_name(ctx, &name)
                        .ok_or_else(|| fail(format!("grid: unknown container cluster '{name}'")))?;
                    let r = root.cluster_boxes.get(&ci).copied().ok_or_else(|| {
                        fail(format!("grid: container cluster '{name}' has no geometry"))
                    })?;
                    return Ok(Some((
                        CLUSTER_ENDPOINT_KEY + ci,
                        r,
                        (r.x + r.w / 2.0, r.y + r.h / 2.0),
                    )));
                }
                if let Some(&c) = root.node_centers.get(&node)
                    && let Some(&r) = rect_of.get(&node)
                {
                    return Ok(Some((node, r, c)));
                }
                Ok(None)
            };
        let tail = resolve(e.tail, true)?;
        let head = resolve(e.head, false)?;
        resolved.push(match (tail, head) {
            (Some((tk, tr, tc)), Some((hk, hr, hc))) => Some(EdgeEnds {
                tail_key: tk,
                head_key: hk,
                src_rect: tr,
                src_c: tc,
                dst_rect: hr,
                dst_c: hc,
            }),
            _ => None,
        });
    }

    #[derive(Default)]
    struct RouteGroup {
        count: usize,
        max_lw: f64,
        max_lh: f64,
    }
    let mut groups: HashMap<(usize, usize), RouteGroup> = HashMap::new();
    let mut group_index = vec![0usize; n_edges];
    for (ei, ends) in resolved.iter().enumerate() {
        let Some(ends) = ends else { continue };
        let key = pair_key(ends.tail_key, ends.head_key);
        let info = groups.entry(key).or_default();
        group_index[ei] = info.count;
        info.count += 1;
        if let Some((lw, lh)) = ctx.edge_label.get(ei).copied().flatten() {
            info.max_lw = info.max_lw.max(lw);
            info.max_lh = info.max_lh.max(lh);
        }
    }

    let mut placed_captions: Vec<Rect> = Vec::new();
    let mut completed_routes: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut any_spline = false;
    for (ei, e) in ctx.g.edges.iter().enumerate() {
        let (tail, head) = (e.tail, e.head);
        let Some(ends) = resolved[ei].as_ref() else {
            continue;
        };
        let src_c = ends.src_c;
        let dst_c = ends.dst_c;
        let src_rect = ends.src_rect;
        let dst_rect = ends.dst_rect;
        let key = pair_key(ends.tail_key, ends.head_key);
        let same_endpoint = ends.tail_key == ends.head_key;
        let (count, max_lw, max_lh) = groups
            .get(&key)
            .map(|g| (g.count, g.max_lw, g.max_lh))
            .unwrap_or((1, 0.0, 0.0));
        let index = group_index[ei];
        let mode = e
            .attrs
            .get("grid-route")
            .unwrap_or("auto")
            .trim()
            .to_ascii_lowercase();
        let straight_only = mode == "straight";
        let force_ortho = mode == "ortho" || mode == "avoid";
        let mut route: Vec<(f64, f64)> = Vec::new();
        let mut bar_routed = false;
        if !same_endpoint
            && ctx.bar_routes
            && count == 1
            && !straight_only
            && !touching_faces(src_rect, dst_rect)
            && let Some(hint) = ctx.bar_hints.get(&ei)
        {
            let (bar_rect, bar_center, cell_rect, cell_center) = if hint.bar_is_src {
                (src_rect, src_c, dst_rect, dst_c)
            } else {
                (dst_rect, dst_c, src_rect, src_c)
            };
            if hint.align_x {
                let x = hint.align_coord.unwrap_or(cell_center.0);
                if x >= bar_rect.x - EPS
                    && x <= bar_rect.right() + EPS
                    && (cell_center.1 - bar_center.1).abs() > EPS
                {
                    let (sy, ey) = if cell_center.1 > bar_center.1 {
                        (bar_rect.bottom(), cell_rect.y)
                    } else {
                        (bar_rect.y, cell_rect.bottom())
                    };
                    route = vec![(x, sy), (x, ey)];
                    bar_routed = true;
                }
            } else {
                let y = hint.align_coord.unwrap_or(cell_center.1);
                if y >= bar_rect.y - EPS
                    && y <= bar_rect.bottom() + EPS
                    && (cell_center.0 - bar_center.0).abs() > EPS
                {
                    let (sx, ex) = if cell_center.0 > bar_center.0 {
                        (bar_rect.right(), cell_rect.x)
                    } else {
                        (bar_rect.x, cell_rect.right())
                    };
                    route = vec![(sx, y), (ex, y)];
                    bar_routed = true;
                }
            }
        }
        if !bar_routed {
            if same_endpoint {
                let reach = 24.0 + 16.0 * index as f64;
                let y1 = src_c.1 - src_rect.h / 4.0;
                let y2 = src_c.1 + src_rect.h / 4.0;
                let right = src_rect.right() + reach;
                route = vec![
                    (src_rect.right(), y1),
                    (right, y1),
                    (right, y2),
                    (src_rect.right(), y2),
                ];
            } else if touching_faces(src_rect, dst_rect) {
                let horizontal =
                    close(src_rect.right(), dst_rect.x) || close(dst_rect.right(), src_rect.x);
                let raw = if horizontal {
                    let label_dim = max_lh;
                    let gap = 24.0
                        + (DEFAULT_PITCH.max(label_dim + 2.0 * LABEL_PADDING)) * (index / 2) as f64;
                    let y = if index % 2 == 0 {
                        src_rect.y.min(dst_rect.y) - gap
                    } else {
                        src_rect.bottom().max(dst_rect.bottom()) + gap
                    };
                    vec![src_c, (src_c.0, y), (dst_c.0, y), dst_c]
                } else {
                    let label_dim = max_lw;
                    let gap = 24.0
                        + (DEFAULT_PITCH.max(label_dim + 2.0 * LABEL_PADDING)) * (index / 2) as f64;
                    let x = if index % 2 == 0 {
                        src_rect.right().max(dst_rect.right()) + gap
                    } else {
                        src_rect.x.min(dst_rect.x) - gap
                    };
                    vec![src_c, (x, src_c.1), (x, dst_c.1), dst_c]
                };
                route = clip_route(raw, src_rect, dst_rect);
            } else if count > 1 {
                let horizontal = (src_c.0 - dst_c.0).abs() >= (src_c.1 - dst_c.1).abs();
                let span = if horizontal {
                    src_rect.h.min(dst_rect.h)
                } else {
                    src_rect.w.min(dst_rect.w)
                };
                let lane = index as f64 - (count as f64 - 1.0) / 2.0;
                let offset = lane * 30.0_f64.min(0.7 * span / (count - 1) as f64);
                let mut a = src_c;
                let mut b = dst_c;
                if horizontal {
                    a.1 += offset;
                    b.1 += offset;
                } else {
                    a.0 += offset;
                    b.0 += offset;
                }
                route = clip_route(vec![a, b], src_rect, dst_rect);
            } else {
                route = clip_route(vec![src_c, dst_c], src_rect, dst_rect);
            }
            if ctx.blocked_routes && !same_endpoint && !straight_only && route.len() >= 2 {
                let obstacles: Vec<(usize, Rect)> = boxes
                    .iter()
                    .filter(|(g, _)| *g != tail && *g != head)
                    .copied()
                    .collect();
                let contains = |r: Rect, p: (f64, f64)| {
                    p.0 >= r.x - EPS
                        && p.0 <= r.right() + EPS
                        && p.1 >= r.y - EPS
                        && p.1 <= r.bottom() + EPS
                };
                let mut obs: Vec<Rect> = obstacles.iter().map(|(_, r)| *r).collect();
                for (_, r) in &cluster_rects {
                    if contains(*r, src_c) || contains(*r, dst_c) {
                        continue;
                    }
                    obs.push(*r);
                }
                if ctx.captions {
                    for c in &placed_captions {
                        obs.push(c.inflate(2.0));
                    }
                }
                let blocked = route
                    .windows(2)
                    .any(|w| obs.iter().any(|r| through_cell(&[w[0], w[1]], *r)));
                if blocked || force_ortho {
                    let inner = common_cluster_inner(ctx, tail, head, &root.cluster_boxes);
                    if let Some(detour) =
                        detour_route(src_rect, dst_rect, src_c, dst_c, &obs, ctx.clearance, inner)
                    {
                        route = detour;
                    }
                }
            }
            route = simplify_route(route);
        }
        let point_in_cluster = |p: (f64, f64)| {
            cluster_rects.iter().any(|(_, r)| {
                p.0 > r.x + EPS && p.0 < r.right() - EPS && p.1 > r.y + EPS && p.1 < r.bottom() - EPS
            })
        };
        let crosses_cluster = point_in_cluster(src_c) != point_in_cluster(dst_c);
        if crosses_cluster {
            route = vec![(src_c.0 - 0.5, src_c.1), (dst_c.0 - 0.5, dst_c.1)];
        }
        if !cluster_rects.is_empty() && !crosses_cluster {
            let rects: Vec<Rect> = cluster_rects.iter().map(|(_, r)| *r).collect();
            insert_cluster_crossings(&mut route, &rects);
        }
        if route.len() < 2 {
            continue;
        }
        any_spline = true;
        let gv_pts: Vec<(f64, f64)> = route.iter().map(|&p| to_gv(p, total_w, total_h)).collect();
        splines[ei] = make_spline(&gv_pts);
        // Captions and auxiliary labels.
        if let Some((lw, lh)) = ctx.edge_label.get(ei).copied().flatten() {
            let (cx, cy) = place_caption(
                &route,
                lw,
                lh,
                ctx.captions,
                ctx.clearance,
                &all_rects,
                &placed_captions,
                &completed_routes,
            );
            placed_captions.push(Rect {
                x: cx - lw / 2.0,
                y: cy - lh / 2.0,
                w: lw,
                h: lh,
            });
            let p = to_gv((cx, cy), total_w, total_h);
            edge_label_pos[ei] = Some(p);
            edge_label_set[ei] = true;
        }
        if let Some(rec) = ctx.tables.edge_labels.get(ei) {
            if let Some((lw, lh)) = text_dims(&rec.head) {
                let (p, _) = route_anchor(&route, 0.85);
                let g = to_gv(p, total_w, total_h);
                head_label_pos[ei] = Some(g);
                head_label_set[ei] = true;
                let _ = (lw, lh);
            }
            if let Some(_dims) = text_dims(&rec.tail) {
                let (p, _) = route_anchor(&route, 0.15);
                let g = to_gv(p, total_w, total_h);
                tail_label_pos[ei] = Some(g);
                tail_label_set[ei] = true;
            }
            if let Some((lw, lh)) = text_dims(&rec.xlabel) {
                let (p, tangent) = route_anchor(&route, 0.5);
                let nx = -tangent.1;
                let ny = tangent.0;
                let off = if tangent.1.abs() <= EPS {
                    lh / 2.0 + ctx.clearance + 2.0
                } else {
                    lw / 2.0 + ctx.clearance + 2.0
                };
                let c = (p.0 + nx * off, p.1 + ny * off);
                let g = to_gv(c, total_w, total_h);
                edge_xlabel_pos[ei] = Some(g);
                edge_xlabel_set[ei] = true;
            }
        }
        completed_routes.push(route);
    }

    let clusters = if ctx.clusters.is_empty() {
        None
    } else {
        let mut out = Vec::with_capacity(ctx.clusters.len());
        for (ci, c) in ctx.clusters.iter().enumerate() {
            let Some(rect) = root.cluster_boxes.get(&ci).copied() else {
                continue;
            };
            let x1 = rect.x - total_w / 2.0;
            let x2 = rect.right() - total_w / 2.0;
            let y1 = total_h / 2.0 - rect.bottom();
            let y2 = total_h / 2.0 - rect.y;
            let (label_pos, label_dimen) =
                match (c.label_dimen, root.cluster_labels.get(&ci).copied()) {
                    (Some(d), Some(lp)) => {
                        (Some((lp.0 - total_w / 2.0, total_h / 2.0 - lp.1)), Some(d))
                    }
                    _ => (None, None),
                };
            out.push(SuppliedCluster {
                path: c.path.clone(),
                bb: ((x1, y1), (x2, y2)),
                label_pos,
                label_dimen,
            });
        }
        Some(out)
    };
    let supplied_any = any_spline || clusters.is_some();
    Ok(RouteOutput {
        routes: SuppliedRoutes {
            splines,
            edge_label_pos,
            edge_label_set,
            edge_xlabel_pos: Some(edge_xlabel_pos),
            edge_xlabel_set: Some(edge_xlabel_set),
            head_label_pos: Some(head_label_pos),
            head_label_set: Some(head_label_set),
            tail_label_pos: Some(tail_label_pos),
            tail_label_set: Some(tail_label_set),
            clusters,
            ..crate::layout::SuppliedRoutes::default()
        },
        supplied_any,
    })
}

pub(crate) fn grid_solve(
    g: &Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    layout_ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    if nlist.is_empty()
        && local_graph_attr(g, &[], "grid-rows").is_none()
        && local_graph_attr(g, &[], "grid-columns").is_none()
    {
        return Ok(());
    }
    let n_nodes = g.iter_nodes().count();
    let mut local_of = vec![usize::MAX; n_nodes];
    for (i, &global) in nlist.iter().enumerate() {
        if global < n_nodes {
            local_of[global] = i;
        }
    }
    let pt = POINTS_PER_INCH;
    let mut node_w = vec![0.0f64; n_nodes];
    let mut node_h = vec![0.0f64; n_nodes];
    let mut node_xlabel: Vec<Option<(f64, f64)>> = vec![None; n_nodes];
    for &global in nlist {
        if global >= n_nodes {
            continue;
        }
        node_w[global] = late_double_node(
            g,
            global,
            "width",
            crate::common::shape::DEFAULT_NODE_WIDTH,
            crate::common::shape::MIN_NODE_WIDTH,
        ) * pt;
        node_h[global] = late_double_node(
            g,
            global,
            "height",
            crate::common::shape::DEFAULT_NODE_HEIGHT,
            crate::common::shape::MIN_NODE_HEIGHT,
        ) * pt;
        if let Some(info) = tables.nodes.get(global)
            && let Some(label) = info.xlabel.as_ref()
            && !label.text.is_empty()
        {
            node_xlabel[global] = Some((label.dimen.0, label.dimen.1));
        }
    }
    let edge_label: Vec<Option<(f64, f64)>> = (0..g.edges.len())
        .map(|ei| edge_label_dims(tables, ei))
        .collect();
    let clusters = discover_clusters(g, nlist, &local_of);
    let bar_routes = bool_attr(g, &[], "grid-bar-routes", true);
    let blocked_routes = bool_attr(g, &[], "grid-blocked-routes", true);
    let captions = bool_attr(g, &[], "grid-captions", true);
    let cell_labels = bool_attr(g, &[], "grid-cell-labels", true);
    let hints = bool_attr(g, &[], "grid-hints", true);
    let clearance = f64_attr(g, &[], "grid-clearance")
        .unwrap_or(DEFAULT_CLEARANCE)
        .max(0.0);
    let mut ctx = GridCtx {
        g,
        tables,
        nlist,
        node_w,
        node_h,
        node_xlabel,
        node_plain: vec![true; n_nodes],
        clusters,
        edge_label,
        bar_routes,
        blocked_routes,
        captions,
        cell_labels,
        hints,
        d2_resize: bool_attr(g, &[], "d2-grid-resize", false),
        clearance,
        bar_hints: HashMap::new(),
    };
    let root = layout_panel(&mut ctx, None)?;
    layout_ctx.grid_cell_sizes = root
        .node_sizes
        .iter()
        .map(|(&global, &(w, h))| (global, w, h))
        .collect();
    for (local, &global) in nlist.iter().enumerate() {
        if let Some(&(cx, cy)) = root.node_centers.get(&global) {
            let gx = cx - root.total_w / 2.0;
            let gy = root.total_h / 2.0 - cy;
            if local < pos_by_id.len() {
                pos_by_id[local][0] = gx / pt;
                pos_by_id[local][1] = gy / pt;
            }
        }
    }
    let out = route_edges(&ctx, &root)?;
    if out.supplied_any {
        layout_ctx.supply_routes(out.routes);
    }
    Ok(())
}
