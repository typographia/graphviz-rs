//! Strip treemap layout for node-weighted trees.
//!
//! Nodes are weighted by their `area` attribute (falling back to `size` and
//! then `1.0`).  The target rectangle has the configured `aspect`
//! (width / height) and area `area` square inches (or one square inch per
//! unit of weight when `area == 0`).  Items are processed in input order
//! into strips: a strip spans the full width (horizontal) or height
//! (vertical) of the target and grows in thickness with each item; the
//! current strip is closed at the first prefix where adding another item
//! would worsen the average tile aspect ratio (isoceles max(l/w, w/l)).  The
//! strip thickness is proportional to its total weight, so the strips tile
//! the target exactly (with zero padding).
//!
//! Node boxes are published by the engine pre-pass via `width` / `height`
//! (`fixedsize=true`), and this module places each node at its cell centre.
//! With the default `padding = 0` the node boxes therefore cover the target
//! area without overlap, and each box area is proportional to its weight.
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::shape;
use crate::common::strconv::c_strtod;
use crate::layout::LayoutFailure;
use crate::layout::neato::state::{self, Scope};

const PT: f64 = shape::POINTS_PER_INCH;
const MIN_AREA: f64 = 1e-6;

fn fail(reason: &str) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: format!("strip-treemap layout: {reason}").into(),
        anchor: "layout/strip-treemap",
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TreemapOptions {
    pub(crate) horizontal: bool,
    pub(crate) aspect: f64,
    pub(crate) padding_in: f64,
    pub(crate) area: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct StripCell {
    pub(crate) x0: f64,
    pub(crate) y0: f64,
    pub(crate) x1: f64,
    pub(crate) y1: f64,
}

pub(crate) fn read_options(g: &Graph) -> Result<TreemapOptions, LayoutFailure> {
    let orientation = match g.attr(&[], AttrCat::Graph, "orientation") {
        Some(raw) if !raw.is_empty() => raw.trim().to_ascii_lowercase(),
        _ => "horizontal".to_string(),
    };
    let horizontal = match orientation.as_str() {
        "horizontal" => true,
        "vertical" => false,
        other => {
            return Err(fail(&format!(
                "orientation '{other}' is not one of horizontal, vertical"
            )));
        }
    };
    let aspect = match g.attr(&[], AttrCat::Graph, "aspect") {
        Some(raw) if !raw.is_empty() => match c_strtod(raw) {
            Some((v, _)) if v.is_finite() && v > 0.0 => v,
            _ => return Err(fail("aspect must be a positive number")),
        },
        _ => 1.0,
    };
    let padding = state::late_double_graph(g, "padding", 0.0, 0.0);
    let area = match g.attr(&[], AttrCat::Graph, "area") {
        Some(raw) if !raw.is_empty() => match c_strtod(raw) {
            Some((v, _)) if v.is_finite() && v >= 0.0 => v,
            _ => return Err(fail("area must be a non-negative number")),
        },
        _ => 0.0,
    };
    Ok(TreemapOptions {
        horizontal,
        aspect,
        padding_in: padding / PT,
        area,
    })
}

fn node_weight(g: &Graph, id: usize) -> f64 {
    for name in ["area", "size"] {
        if let Some(raw) = g.node_attr(id, name)
            && !raw.is_empty()
            && let Some((v, _)) = c_strtod(raw)
            && v.is_finite()
            && v > 0.0
        {
            return v;
        }
    }
    1.0
}

pub(crate) fn weights(g: &Graph, nlist: &[usize]) -> Vec<f64> {
    nlist.iter().map(|&id| node_weight(g, id)).collect()
}

fn strip_metric(
    weights: &[f64],
    start: usize,
    k: usize,
    horizontal: bool,
    w: f64,
    h: f64,
    total_w: f64,
) -> f64 {
    let sum_w: f64 = weights[start..start + k].iter().sum();
    if sum_w <= 0.0 {
        return f64::INFINITY;
    }
    let thickness = if horizontal {
        sum_w * h / total_w
    } else {
        sum_w * w / total_w
    };
    if thickness <= 0.0 {
        return f64::INFINITY;
    }
    let span = if horizontal { w } else { h };
    let mut sum_aspect = 0.0;
    for &wi in &weights[start..start + k] {
        let len = wi * span / sum_w;
        if len <= 0.0 {
            return f64::INFINITY;
        }
        let ratio = (len / thickness).max(thickness / len);
        sum_aspect += ratio;
    }
    sum_aspect / k as f64
}

fn compute_raw_cells(
    weights: &[f64],
    opts: &TreemapOptions,
    target_area: f64,
) -> (Vec<StripCell>, f64, f64) {
    let n = weights.len();
    let total_w: f64 = weights.iter().sum();
    let w = (target_area * opts.aspect).sqrt();
    let h = (target_area / opts.aspect).sqrt();
    let mut cells = Vec::with_capacity(n);
    let mut start = 0usize;
    let mut cursor = if opts.horizontal { h } else { w };
    while start < n {
        let mut best_k = 1usize;
        let mut best_metric = strip_metric(weights, start, 1, opts.horizontal, w, h, total_w);
        let mut k = 2usize;
        while start + k <= n {
            let metric = strip_metric(weights, start, k, opts.horizontal, w, h, total_w);
            if metric <= best_metric + 1e-12 {
                if metric < best_metric {
                    best_metric = metric;
                    best_k = k;
                }
                k += 1;
            } else {
                break;
            }
        }
        let sum_w: f64 = weights[start..start + best_k].iter().sum();
        let last_strip = start + best_k == n;
        if opts.horizontal {
            let strip_h = if last_strip {
                cursor
            } else {
                sum_w * h / total_w
            };
            let y_top = cursor;
            let y_bot = if last_strip { 0.0 } else { cursor - strip_h };
            let mut x = 0.0;
            for i in start..start + best_k {
                let is_last = i + 1 == start + best_k;
                let cw = weights[i] * w / sum_w;
                let x1 = if is_last { w } else { x + cw };
                cells.push(StripCell {
                    x0: x,
                    y0: y_bot,
                    x1,
                    y1: y_top,
                });
                x = x1;
            }
            cursor = y_bot;
        } else {
            let strip_w = if last_strip {
                cursor
            } else {
                sum_w * w / total_w
            };
            let x_right = cursor;
            let x_left = if last_strip { 0.0 } else { cursor - strip_w };
            let mut y = h;
            for i in start..start + best_k {
                let is_last = i + 1 == start + best_k;
                let ch = weights[i] * h / sum_w;
                let y0 = if is_last { 0.0 } else { y - ch };
                cells.push(StripCell {
                    x0: x_left,
                    y0,
                    x1: x_right,
                    y1: y,
                });
                y = y0;
            }
            cursor = x_left;
        }
        start += best_k;
    }
    (cells, w, h)
}

fn apply_padding(cells: &mut [StripCell], pad: f64) -> Result<(), LayoutFailure> {
    if pad <= 0.0 {
        return Ok(());
    }
    for cell in cells.iter_mut() {
        cell.x0 += pad;
        cell.y0 += pad;
        cell.x1 -= pad;
        cell.y1 -= pad;
        if cell.x1 <= cell.x0 || cell.y1 <= cell.y0 {
            return Err(fail("padding is larger than a treemap cell"));
        }
    }
    Ok(())
}

/// Compute padded node boxes (inches) and the target rectangle size.
pub(crate) fn compute_cells(
    g: &Graph,
    nlist: &[usize],
) -> Result<(Vec<StripCell>, f64, f64), LayoutFailure> {
    let opts = read_options(g)?;
    let weights = weights(g, nlist);
    if weights.is_empty() {
        return Ok((Vec::new(), 0.0, 0.0));
    }
    let total_w: f64 = weights.iter().sum();
    let mut target_area = if opts.area > 0.0 { opts.area } else { total_w }.max(MIN_AREA);
    for attempt in 0..4 {
        let (mut cells, w, h) = compute_raw_cells(&weights, &opts, target_area);
        apply_padding(&mut cells, opts.padding_in)?;
        let mut min_w = f64::INFINITY;
        let mut min_h = f64::INFINITY;
        for cell in &cells {
            min_w = min_w.min(cell.x1 - cell.x0);
            min_h = min_h.min(cell.y1 - cell.y0);
        }
        if min_w >= shape::MIN_NODE_WIDTH && min_h >= shape::MIN_NODE_HEIGHT {
            return Ok((cells, w, h));
        }
        if opts.area > 0.0 {
            return Err(fail(
                "target area is too small for the minimum node dimensions",
            ));
        }
        if attempt == 3 {
            break;
        }
        let f = (shape::MIN_NODE_WIDTH / min_w.max(1e-12))
            .max(shape::MIN_NODE_HEIGHT / min_h.max(1e-12))
            * 1.01;
        target_area *= f * f;
    }
    Err(fail(
        "unable to scale treemap cells above minimum node size",
    ))
}

pub(crate) fn prepare_cells(g: &mut Graph) -> Result<(), LayoutFailure> {
    let nlist: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
    let (cells, _w, _h) = compute_cells(g, &nlist)?;
    for name in ["width", "height", "fixedsize"] {
        g.declare_attr(&[], AttrCat::Node, name);
    }
    for (&id, cell) in nlist.iter().zip(cells.iter()) {
        let w = cell.x1 - cell.x0;
        let h = cell.y1 - cell.y0;
        g.set_node_attr(id, "width", &format!("{w:.9}"));
        g.set_node_attr(id, "height", &format!("{h:.9}"));
        g.set_node_attr(id, "fixedsize", "true");
    }
    Ok(())
}

pub(crate) fn strip_treemap_solve(
    g: &Graph,
    _scope: &Scope,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    if nlist.is_empty() {
        return Ok(());
    }
    let (cells, _w, _h) = compute_cells(g, nlist)?;
    for (i, cell) in cells.iter().enumerate() {
        pos_by_id[i][0] = (cell.x0 + cell.x1) * 0.5;
        pos_by_id[i][1] = (cell.y0 + cell.y1) * 0.5;
    }
    Ok(())
}
