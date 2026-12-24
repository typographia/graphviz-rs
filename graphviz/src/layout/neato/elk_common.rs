//! Shared helpers for the ELK 0.12.0 engines (force/stress/radial/mrtree and
//! the packing family).
//!
//! ELK layouts are defined in points with a y-down coordinate system and
//! top-left node boxes.  graphviz-rs' neato scaffold stores node centres in
//! inches with y up, so this module centralises the conversions, option
//! parsing, padding parsing, deterministic java.util.Random and supplied-route
//! publication used by the ELK engines.
#![cfg_attr(
    not(any(feature = "layout-elk-graph", feature = "layout-elk-pack")),
    allow(dead_code, unused_imports)
)]
use crate::cgraph::model::{AttrCat, Graph, Pt, Spline};
use crate::common::shape::{
    DEFAULT_NODE_HEIGHT, DEFAULT_NODE_WIDTH, MIN_NODE_HEIGHT, MIN_NODE_WIDTH, POINTS_PER_INCH,
    text::late_double_node,
};
use crate::common::strconv::{c_strtod, c_strtol};
use crate::layout::{LayoutFailure, SuppliedRoutes};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct V2 {
    pub x: f64,
    pub y: f64,
}

impl V2 {
    pub(crate) fn new(x: f64, y: f64) -> Self {
        V2 { x, y }
    }
    pub(crate) fn add(self, o: V2) -> V2 {
        V2 {
            x: self.x + o.x,
            y: self.y + o.y,
        }
    }
    pub(crate) fn sub(self, o: V2) -> V2 {
        V2 {
            x: self.x - o.x,
            y: self.y - o.y,
        }
    }
    pub(crate) fn scale(self, s: f64) -> V2 {
        V2 {
            x: self.x * s,
            y: self.y * s,
        }
    }
    pub(crate) fn neg(self) -> V2 {
        V2 {
            x: -self.x,
            y: -self.y,
        }
    }
    pub(crate) fn len(self) -> f64 {
        // Match KVector.length: each product evaluates before the sum.
        let xs = self.x * self.x;
        let ys = self.y * self.y;
        (xs + ys).sqrt()
    }
    pub(crate) fn dist(self, o: V2) -> f64 {
        self.sub(o).len()
    }
    pub(crate) fn cross(self, o: V2) -> f64 {
        self.x * o.y - self.y * o.x
    }
    pub(crate) fn dot(self, o: V2) -> f64 {
        self.x * o.x + self.y * o.y
    }
}

pub(crate) struct ComponentBox {
    pub min: V2,
    pub max: V2,
    pub priority: i64,
}

pub(crate) fn shelf_pack_positions(
    sizes: &[V2],
    order: &[usize],
    max_row_width: f64,
    spacing: f64,
    origin: V2,
) -> Vec<V2> {
    let mut positions = vec![V2::default(); sizes.len()];
    let mut x = origin.x;
    let mut y = origin.y;
    let mut highest = 0.0f64;
    for &idx in order {
        let size = sizes[idx];
        if x + size.x > max_row_width {
            x = origin.x;
            y += highest + spacing;
            highest = 0.0;
        }
        positions[idx] = V2::new(x, y);
        highest = highest.max(size.y);
        x += size.x + spacing;
    }
    positions
}

pub(crate) fn shelf_pack_component_offsets(
    bounds: &[ComponentBox],
    spacing: f64,
    aspect: f64,
) -> Vec<V2> {
    let sizes: Vec<V2> = bounds.iter().map(|b| b.max.sub(b.min)).collect();
    let mut order: Vec<usize> = (0..bounds.len()).collect();
    order.sort_by(|&a, &b| {
        if bounds[a].priority != bounds[b].priority {
            return bounds[b].priority.cmp(&bounds[a].priority);
        }
        let aa = sizes[a].x * sizes[a].y;
        let ab = sizes[b].x * sizes[b].y;
        if aa < ab {
            std::cmp::Ordering::Less
        } else if aa > ab {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    let mut max_row_width = 0.0f64;
    let mut total_area = 0.0f64;
    for b in bounds {
        let size = b.max.sub(b.min);
        max_row_width = max_row_width.max(size.x);
        total_area += size.x * size.y;
    }
    max_row_width = max_row_width.max((total_area.sqrt() as f32) as f64 * aspect);
    let positions = shelf_pack_positions(&sizes, &order, max_row_width, spacing, V2::default());
    positions
        .iter()
        .zip(bounds)
        .map(|(p, b)| p.sub(b.min))
        .collect()
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Spacing {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Spacing {
    pub(crate) fn uniform(v: f64) -> Self {
        Spacing {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }
    pub(crate) fn horizontal(self) -> f64 {
        self.left + self.right
    }
    pub(crate) fn vertical(self) -> f64 {
        self.top + self.bottom
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub(crate) fn center(self) -> V2 {
        V2::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
    pub(crate) fn position(self) -> V2 {
        V2::new(self.x, self.y)
    }
    pub(crate) fn move_by(self, d: V2) -> Rect {
        Rect {
            x: self.x + d.x,
            y: self.y + d.y,
            ..self
        }
    }
}

pub(crate) fn fail(anchor: &'static str, msg: impl Into<String>) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: format!("{anchor}: {}", msg.into()).into(),
        anchor,
    }
}

fn raw_graph_attr<'a>(g: &'a Graph, name: &str) -> Option<&'a str> {
    g.attr(&[], AttrCat::Graph, name).filter(|s| !s.is_empty())
}

pub(crate) fn opt_f64(
    g: &Graph,
    name: &str,
    dflt: f64,
    anchor: &'static str,
) -> Result<f64, LayoutFailure> {
    let Some(raw) = raw_graph_attr(g, name) else {
        return Ok(dflt);
    };
    match c_strtod(raw) {
        Some((v, used)) if used == raw.len() && v.is_finite() => Ok(v),
        _ => Err(fail(
            anchor,
            format!("option {name} must be a finite number, got '{raw}'"),
        )),
    }
}

pub(crate) fn opt_f64_min(
    g: &Graph,
    name: &str,
    dflt: f64,
    min: f64,
    anchor: &'static str,
) -> Result<f64, LayoutFailure> {
    let v = opt_f64(g, name, dflt, anchor)?;
    if v < min {
        return Err(fail(
            anchor,
            format!("option {name} must be >= {min}, got {v}"),
        ));
    }
    Ok(v)
}

pub(crate) fn opt_i64(
    g: &Graph,
    name: &str,
    dflt: i64,
    anchor: &'static str,
) -> Result<i64, LayoutFailure> {
    let Some(raw) = raw_graph_attr(g, name) else {
        return Ok(dflt);
    };
    match c_strtol(raw) {
        Some(v)
            if raw.trim()
                == raw.trim_start_matches(|c: char| c.is_ascii_digit() || c == '+' || c == '-')
                || raw.trim().parse::<i64>().is_ok() =>
        {
            Ok(v)
        }
        Some(v) => {
            // c_strtol accepts a prefix; require the complete token to parse.
            if raw.trim().parse::<i64>().is_ok() {
                Ok(v)
            } else {
                Err(fail(
                    anchor,
                    format!("option {name} must be an integer, got '{raw}'"),
                ))
            }
        }
        None => Err(fail(
            anchor,
            format!("option {name} must be an integer, got '{raw}'"),
        )),
    }
}

pub(crate) fn opt_i64_min(
    g: &Graph,
    name: &str,
    dflt: i64,
    min: i64,
    anchor: &'static str,
) -> Result<i64, LayoutFailure> {
    let v = opt_i64(g, name, dflt, anchor)?;
    if v < min {
        return Err(fail(
            anchor,
            format!("option {name} must be >= {min}, got {v}"),
        ));
    }
    Ok(v)
}

pub(crate) fn opt_bool(
    g: &Graph,
    name: &str,
    dflt: bool,
    anchor: &'static str,
) -> Result<bool, LayoutFailure> {
    let Some(raw) = raw_graph_attr(g, name) else {
        return Ok(dflt);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" => Ok(true),
        "false" | "no" | "0" => Ok(false),
        _ => Err(fail(
            anchor,
            format!("option {name} must be a boolean, got '{raw}'"),
        )),
    }
}

pub(crate) fn opt_enum(
    g: &Graph,
    name: &str,
    dflt: &str,
    allowed: &[&str],
    anchor: &'static str,
) -> Result<String, LayoutFailure> {
    let Some(raw) = raw_graph_attr(g, name) else {
        return Ok(dflt.to_string());
    };
    let norm = raw.trim().to_ascii_uppercase();
    if allowed.iter().any(|a| *a == norm) {
        Ok(norm)
    } else {
        Err(fail(
            anchor,
            format!("option {name} '{raw}' is not one of {}", allowed.join(", ")),
        ))
    }
}

pub(crate) fn graph_str<'a>(g: &'a Graph, name: &str) -> Option<&'a str> {
    raw_graph_attr(g, name)
}

pub(crate) fn parse_spacing(raw: &str) -> Result<Spacing, String> {
    let trimmed = raw.trim_matches(|c: char| {
        matches!(
            c,
            '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | ' ' | '\t' | '\r' | '\n'
        )
    });
    let mut out = Spacing::default();
    if trimmed.is_empty() {
        return Ok(out);
    }
    for comp in trimmed.split([',', ';']) {
        let comp = comp.trim();
        if comp.is_empty() {
            continue;
        }
        let Some((k, v)) = comp.split_once('=') else {
            return Err(format!("expecting a list of key-value pairs in '{raw}'"));
        };
        let val = v
            .trim()
            .parse::<f64>()
            .map_err(|_| format!("spacing contains a value that is not a number: '{v}'"))?;
        if !val.is_finite() {
            return Err(format!("spacing value must be finite: '{v}'"));
        }
        match k.trim() {
            "top" => out.top = val,
            "right" => out.right = val,
            "bottom" => out.bottom = val,
            "left" => out.left = val,
            _ => {}
        }
    }
    Ok(out)
}

pub(crate) fn padding(
    g: &Graph,
    uniform_default: f64,
    anchor: &'static str,
) -> Result<Spacing, LayoutFailure> {
    match raw_graph_attr(g, "elk.padding") {
        Some(raw) => parse_spacing(raw).map_err(|e| {
            fail(
                anchor,
                format!("option elk.padding '{raw}' is invalid: {e}"),
            )
        }),
        None => Ok(Spacing::uniform(uniform_default)),
    }
}

pub(crate) fn node_sizes_pt(g: &Graph, nlist: &[usize]) -> (Vec<f64>, Vec<f64>) {
    let mut w = Vec::with_capacity(nlist.len());
    let mut h = Vec::with_capacity(nlist.len());
    for &id in nlist {
        let width = late_double_node(g, id, "width", DEFAULT_NODE_WIDTH, MIN_NODE_WIDTH);
        let height = late_double_node(g, id, "height", DEFAULT_NODE_HEIGHT, MIN_NODE_HEIGHT);
        w.push(width.max(0.0) * POINTS_PER_INCH);
        h.push(height.max(0.0) * POINTS_PER_INCH);
    }
    (w, h)
}

pub(crate) fn parse_two_doubles(raw: &str) -> Option<(f64, f64)> {
    let mut rest = raw.trim();
    let (x, used) = c_strtod(rest)?;
    rest = rest[used..].trim_start();
    rest = rest.strip_prefix(',')?;
    rest = rest.trim_start();
    let (y, _) = c_strtod(rest)?;
    if x.is_finite() && y.is_finite() {
        Some((x, y))
    } else {
        None
    }
}

/// ELK input convention used by the layout oracle: a node's graphviz pos
/// attribute is the node centre in ELK points (y-down).  Returns the top-left
/// box corner in ELK point space.
pub(crate) fn input_top_left_pt(
    g: &Graph,
    id: usize,
    i: usize,
    w: &[f64],
    h: &[f64],
) -> (f64, f64) {
    if let Some(raw) = g.node(id).attrs.get("pos").filter(|s| !s.is_empty()) {
        if let Some((cx, cy)) = parse_two_doubles(raw) {
            return (cx - w[i] / 2.0, cy - h[i] / 2.0);
        }
    }
    (0.0, 0.0)
}

pub(crate) fn write_center_pt(pos_by_id: &mut [Vec<f64>], i: usize, cx: f64, cy: f64) {
    if i >= pos_by_id.len() {
        return;
    }
    if pos_by_id[i].len() < 2 {
        pos_by_id[i] = vec![0.0; 2];
    }
    pos_by_id[i][0] = if cx.is_finite() {
        cx / POINTS_PER_INCH
    } else {
        0.0
    };
    pos_by_id[i][1] = if cy.is_finite() {
        -cy / POINTS_PER_INCH
    } else {
        0.0
    };
}

pub(crate) fn node_attr_i64(g: &Graph, id: usize, name: &str, dflt: i64) -> i64 {
    g.node(id)
        .attrs
        .get(name)
        .and_then(c_strtol)
        .unwrap_or(dflt)
}

pub(crate) fn node_attr_bool(g: &Graph, id: usize, name: &str, dflt: bool) -> bool {
    match g.node(id).attrs.get(name) {
        Some(raw) if !raw.is_empty() => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => true,
            "false" | "no" | "0" => false,
            _ => dflt,
        },
        _ => dflt,
    }
}

pub(crate) fn edge_attr_f64(g: &Graph, ei: usize, name: &str, dflt: f64) -> f64 {
    g.edges
        .get(ei)
        .and_then(|e| e.attrs.get(name))
        .and_then(c_strtod)
        .map(|(v, _)| v)
        .filter(|v| v.is_finite())
        .unwrap_or(dflt)
}

#[cfg(feature = "layout-elk-graph")]
pub(crate) fn edge_attr_i64(g: &Graph, ei: usize, name: &str, dflt: i64) -> i64 {
    g.edges
        .get(ei)
        .and_then(|e| e.attrs.get(name))
        .and_then(c_strtol)
        .unwrap_or(dflt)
}

#[cfg(feature = "layout-elk-graph")]
pub(crate) fn edge_attr_bool(g: &Graph, ei: usize, name: &str, dflt: bool) -> bool {
    match g.edges.get(ei).and_then(|e| e.attrs.get(name)) {
        Some(raw) if !raw.is_empty() => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => true,
            "false" | "no" | "0" => false,
            _ => dflt,
        },
        _ => dflt,
    }
}

#[cfg(feature = "layout-elk-graph")]
pub(crate) fn edge_label_text(g: &Graph, ei: usize) -> Option<String> {
    g.edges
        .get(ei)
        .and_then(|e| e.attrs.get("label"))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// The oracle normalizes edge-label dimensions to max(16, chars*7) x 16.
#[cfg(feature = "layout-elk-graph")]
pub(crate) fn edge_label_dims(text: &str) -> (f64, f64) {
    ((text.len() as f64 * 7.0).max(16.0), 16.0)
}

/// Bit-exact java.util.Random (48-bit LCG).
pub(crate) struct JavaRandom {
    seed: u64,
}

impl JavaRandom {
    pub(crate) fn new(seed: i64) -> Self {
        let mut r = JavaRandom { seed: 0 };
        r.set_seed(seed);
        r
    }
    pub(crate) fn set_seed(&mut self, seed: i64) {
        self.seed = ((seed as u64) ^ 0x5DEECE66D) & ((1u64 << 48) - 1);
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.seed = self.seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & ((1u64 << 48) - 1);
        (self.seed >> (48 - bits)) as i32
    }
    pub(crate) fn next_int_n(&mut self, bound: i32) -> i32 {
        debug_assert!(bound > 0);
        if bound > 0 && (bound & (bound - 1)) == 0 {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits - value + (bound - 1) >= 0 {
                return value;
            }
        }
    }
    pub(crate) fn next_float(&mut self) -> f64 {
        (self.next(24) as f64) / ((1u64 << 24) as f64)
    }
    pub(crate) fn next_double(&mut self) -> f64 {
        let high = (self.next(26) as i64) << 27;
        let low = self.next(27) as i64;
        (high + low) as f64 / ((1i64 << 53) as f64)
    }
}

/// Mulberry32 PRNG matching tools/layout-oracle/scripts/elk_oracle.js' seeded
/// Math.random for SPOrE's coincident-point perturbation.
pub(crate) struct Mulberry32 {
    a: u32,
}

impl Mulberry32 {
    pub(crate) fn new(seed: i64) -> Self {
        let s = seed as u32;
        Mulberry32 {
            a: if s == 0 { 1 } else { s },
        }
    }
    pub(crate) fn next(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6d2b79f5);
        let mut t = (self.a ^ (self.a >> 15)).wrapping_mul(1 | self.a);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t));
        ((t ^ (t >> 14)) as u32) as f64 / 4294967296.0
    }
}

/// Publish ELK edge sections (routes given in ELK points, y-down) to the
/// neato geometry stage.  Converts to graphviz internal y-up points.
pub(crate) fn supply_routes(
    g: &Graph,
    routes: &[Option<Vec<V2>>],
    label_centers: &[Option<V2>],
    ctx: &mut crate::layout::LayoutCtx,
) {
    let n_edges = g.edges.len();
    let mut splines: Vec<Option<Spline>> = vec![None; n_edges];
    let mut edge_label_pos: Vec<Option<Pt>> = vec![None; n_edges];
    let mut edge_label_set: Vec<bool> = vec![false; n_edges];
    let mut any_spline = false;
    let mut any_label = false;
    for (global, route) in routes.iter().enumerate() {
        if global >= n_edges {
            break;
        }
        let Some(route) = route else { continue };
        if route.len() < 2 {
            continue;
        }
        let pts: Vec<Pt> = route.iter().map(|p| (p.x, -p.y)).collect();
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
        splines[global] = Some(Spline {
            list: vec![crate::cgraph::model::Bezier {
                list: cubic,
                sflag: 0,
                eflag: 0,
                sp: (0.0, 0.0),
                ep: (0.0, 0.0),
            }],
            bb: (lo, hi),
        });
        any_spline = true;
    }
    for (global, label) in label_centers.iter().enumerate() {
        if global >= n_edges {
            break;
        }
        let Some(p) = label else { continue };
        if !p.x.is_finite() || !p.y.is_finite() {
            continue;
        }
        edge_label_pos[global] = Some((p.x, -p.y));
        edge_label_set[global] = true;
        any_label = true;
    }
    if !any_spline && !any_label {
        return;
    }
    ctx.supply_routes(SuppliedRoutes {
        splines,
        edge_label_pos,
        edge_label_set,
        ..SuppliedRoutes::default()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_pack_wraps_rows_and_offsets_component_bounds() {
        let sizes = vec![
            V2::new(10.0, 4.0),
            V2::new(10.0, 4.0),
            V2::new(10.0, 4.0),
        ];
        let pos = shelf_pack_positions(&sizes, &[0, 1, 2], 24.0, 2.0, V2::new(1.0, 1.0));
        assert_eq!(pos[0], V2::new(1.0, 1.0));
        assert_eq!(pos[1], V2::new(13.0, 1.0));
        assert_eq!(pos[2], V2::new(1.0, 7.0));

        let bounds = vec![
            ComponentBox {
                min: V2::new(0.0, 0.0),
                max: V2::new(10.0, 10.0),
                priority: 1,
            },
            ComponentBox {
                min: V2::new(5.0, 5.0),
                max: V2::new(15.0, 9.0),
                priority: 2,
            },
        ];
        let offsets = shelf_pack_component_offsets(&bounds, 2.0, 1.0);
        assert_eq!(offsets[1], V2::new(0.0 - 5.0, 0.0 - 5.0));
        assert_eq!(offsets[0].x, 0.0);
        assert!(offsets[0].y >= 6.0);
    }
}
