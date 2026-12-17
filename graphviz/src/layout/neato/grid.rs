//! Grid layout engine, ported from d2's `d2layouts/d2grid`
//! (d2lang/d2 commit `01bc7ecdbdd04c13d6fe5df1967d2d9aa14ae579`,
//! MPL-2.0; this file is a derivative and stays under MPL-2.0 terms).
//!
//! Children of the graph are arranged in a 2D grid:
//!
//! - both `grid-rows` and `grid-columns`: *evenly* layout, rows share one
//!   height and columns share one width; extra children grow the grid
//!   naturally (d2: rows grown for a row-directed grid, columns otherwise);
//! - only `grid-rows` (row-directed) or only `grid-columns` (column-directed):
//!   *dynamic* layout: a bounded search picks the row (column) cuts whose
//!   total size is closest to the target size (`total / count`), with the
//!   same threshold schedule and attempt/skip limits as d2;
//! - neither: error (d2 only runs grid layout on containers that set one).
//!
//! Difference from d2 (which resizes objects so every row has the same
//! width): graphviz node sizes come from the rendered labels and are kept,
//! so the leftover width of shorter rows is distributed into the gaps of
//! that row instead.  Object order and row grouping are identical.
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::strconv::c_strtol;
use crate::layout::LayoutFailure;
use crate::layout::neato::state::Scope;
use std::collections::HashMap;

const DEFAULT_GAP: f64 = 40.0;
const CONTAINER_PADDING: f64 = 60.0;
const STARTING_THRESHOLD: f64 = 1.2;
const THRESHOLD_STEP_SIZE: f64 = 0.25;
const MIN_THRESHOLD_ATTEMPTS: i32 = 1;
const MAX_THRESHOLD_ATTEMPTS: i32 = 3;
const ATTEMPT_LIMIT: usize = 100_000;
const SKIP_LIMIT: usize = 10_000_000;
const MAX_GRID_DIMENSION: i64 = 100;
const MAX_GRID_CELLS: i64 = 10_000;

fn fail(reason: String) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: reason.into(),
        anchor: "layout/grid",
    }
}

fn int_attr(g: &Graph, name: &str) -> Option<i64> {
    let raw = g.attr(&[], AttrCat::Graph, name)?;
    if raw.is_empty() {
        return None;
    }
    c_strtol(&raw)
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

struct Grid {
    w: Vec<f64>,
    h: Vec<f64>,
    rows: usize,
    columns: usize,
    row_directed: bool,
    hgap: f64,
    vgap: f64,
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
}

/// Port of d2 `newGridDiagram`: resolve rows/columns/gaps.
fn new_grid(g: &Graph, n: usize, w: Vec<f64>, h: Vec<f64>) -> Result<Grid, LayoutFailure> {
    let parse_dim = |name: &str| -> Result<i64, LayoutFailure> {
        match g.attr(&[], AttrCat::Graph, name) {
            None => Ok(0),
            Some(raw) => match c_strtol(raw) {
                Some(v) if v > 0 => Ok(v),
                _ => Err(fail(format!("invalid {name} \"{raw}\""))),
            },
        }
    };
    let mut rows = parse_dim("grid-rows")?;
    let mut columns = parse_dim("grid-columns")?;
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
    let gap = int_attr(g, "gap")
        .or_else(|| int_attr(g, "grid-gap"))
        .map(|v| v.max(0) as f64)
        .unwrap_or(DEFAULT_GAP);
    let hgap = int_attr(g, "horizontal-gap")
        .map(|v| v.max(0) as f64)
        .unwrap_or(gap);
    let vgap = int_attr(g, "vertical-gap")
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
    })
}

/// Layout of one object: top-left corner in the unshifted d2 coordinate
/// system (y down), plus the box it occupies.
#[derive(Clone, Copy)]
struct Placed {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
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
                cx += cw + grid.hgap;
            }
            cx = 0.0;
            cy += rh + grid.vgap;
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
                cy += rh + grid.vgap;
            }
            cx += cw + grid.hgap;
            cy = 0.0;
        }
    }
    let total_w = col_widths.iter().sum::<f64>() + grid.hgap * (occ_cols.max(1) - 1) as f64;
    let total_h = row_heights.iter().sum::<f64>() + grid.vgap * (occ_rows.max(1) - 1) as f64;
    (placed, total_w, total_h)
}

fn sum(values: &[f64]) -> f64 {
    values.iter().sum()
}

fn stddev(values: &[f64]) -> f64 {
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

fn layout_dynamic(grid: &Grid) -> (Vec<Placed>, f64, f64) {
    let n = grid.n();
    let total_w = sum(&grid.w) + grid.hgap * (n as f64 - grid.rows as f64);
    let total_h = sum(&grid.h) + grid.vgap * (n as f64 - grid.columns as f64);
    let layout = if grid.row_directed {
        let target = total_w / grid.rows as f64;
        get_best_layout(grid, target, false)
    } else {
        let target = total_h / grid.columns as f64;
        get_best_layout(grid, target, true)
    };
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
    let mut max_y = 0.0f64;
    if grid.row_directed {
        let row_widths: Vec<f64> = layout
            .iter()
            .map(|row| {
                let s: f64 = row.iter().map(|&o| grid.w[o] + grid.hgap).sum();
                let w = s - grid.hgap;
                w
            })
            .collect();
        max_x = row_widths.iter().copied().fold(0.0, f64::max);
        let mut cy = 0.0;
        for (i, row) in layout.iter().enumerate() {
            let k = row.len();
            if k == 0 {
                continue;
            }
            let extra = (max_x - row_widths[i]).max(0.0);
            let (lead, gap) = if k == 1 {
                (extra / 2.0, grid.hgap)
            } else {
                (0.0, grid.hgap + extra / (k - 1) as f64)
            };
            let row_height = row.iter().map(|&o| grid.h[o]).fold(0.0, f64::max);
            let mut cx = lead;
            for &o in row {
                placed[o] = Placed {
                    x: cx,
                    y: cy,
                    w: grid.w[o],
                    h: grid.h[o],
                };
                cx += grid.w[o] + gap;
            }
            cy += row_height + grid.vgap;
            max_y = cy - grid.vgap;
        }
    } else {
        let col_heights: Vec<f64> = layout
            .iter()
            .map(|col| {
                let s: f64 = col.iter().map(|&o| grid.h[o] + grid.vgap).sum();
                s - grid.vgap
            })
            .collect();
        max_y = col_heights.iter().copied().fold(0.0, f64::max);
        let mut cx = 0.0;
        for (i, col) in layout.iter().enumerate() {
            let k = col.len();
            if k == 0 {
                continue;
            }
            let extra = (max_y - col_heights[i]).max(0.0);
            let (lead, gap) = if k == 1 {
                (extra / 2.0, grid.vgap)
            } else {
                (0.0, grid.vgap + extra / (k - 1) as f64)
            };
            let col_width = col.iter().map(|&o| grid.w[o]).fold(0.0, f64::max);
            let mut cy = lead;
            for &o in col {
                placed[o] = Placed {
                    x: cx,
                    y: cy,
                    w: grid.w[o],
                    h: grid.h[o],
                };
                cy += grid.h[o] + gap;
            }
            cx += col_width + grid.hgap;
            max_x = cx - grid.hgap;
        }
    }
    (placed, max_x, max_y)
}

pub(crate) fn grid_solve(
    g: &Graph,
    _scope: &Scope,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    let pt = crate::common::shape::POINTS_PER_INCH;
    let mut w = Vec::with_capacity(n);
    let mut h = Vec::with_capacity(n);
    for &id in nlist {
        let width = crate::common::shape::text::late_double_node(
            g,
            id,
            "width",
            crate::common::shape::DEFAULT_NODE_WIDTH,
            crate::common::shape::MIN_NODE_WIDTH,
        );
        let height = crate::common::shape::text::late_double_node(
            g,
            id,
            "height",
            crate::common::shape::DEFAULT_NODE_HEIGHT,
            crate::common::shape::MIN_NODE_HEIGHT,
        );
        w.push(width * pt);
        h.push(height * pt);
    }
    let grid = new_grid(g, n, w, h)?;
    let (placed, total_w, total_h) = if grid.rows != 0 && grid.columns != 0 {
        layout_evenly(&grid)
    } else {
        layout_dynamic(&grid)
    };
    let _ = CONTAINER_PADDING;
    for (i, p) in placed.iter().enumerate() {
        if i >= pos_by_id.len() {
            break;
        }
        let cx = p.x + p.w / 2.0;
        let cy = p.y + p.h / 2.0;
        pos_by_id[i][0] = (cx - total_w / 2.0) / pt;
        pos_by_id[i][1] = (total_h / 2.0 - cy) / pt;
    }
    Ok(())
}
