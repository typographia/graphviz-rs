//! Near layout engine, ported from d2's `d2layouts/d2near` (d2lang/d2
//! `internal/d2layouts/d2near/layout.go`, MPL-2.0; this file is a derivative
//! and stays under MPL-2.0 terms).
//!
//! d2near is a last-stage pass that places shapes tagged with a constant
//! `near` keyword around the bounding box of the already laid out graph.
//! graphviz-rs exposes it as a standalone engine (`-Knear`, feature
//! `layout-near`, registry algorithm `near`):
//!
//! - nodes with `near="top-left" | "top-center" | "top-right" |
//!   "center-left" | "center-right" | "bottom-left" | "bottom-center" |
//!   "bottom-right"` are the constant-near shapes;
//! - the remaining nodes form the main graph.  If every main node declares a
//!   finite `pos="x,y"` (graphviz points, y up), those positions are used as
//!   the already-laid-out base; otherwise main nodes are placed deterministically
//!   in a centered grid (40pt gaps) before the near pass;
//! - placement follows d2 exactly: `pad = 20`, vertical-center nears
//!   (top/bottom-center) first, then horizontal-center nears, then the four
//!   corners.  All nears in one group use the same bounding box because they
//!   are appended after the group is placed.  In the bounding box,
//!   top/bottom-center nears contribute only x extents, center-left/right
//!   nears only y extents, and corner nears contribute nothing, so the main
//!   shapes define the true center;
//! - a node's outside label (`xlabel`, positioned by `labelposition`, e.g.
//!   `outside-top-center`) shifts the placement by its measured dimensions
//!   when it would face the diagram, matching d2's `place` label adjustment;
//! - edge routes are not available before layout, so the bounding box is
//!   computed from shapes and outside labels (d2 also unions existing edge
//!   routes).  Final positions are finite, deterministic and centered on the
//!   combined bounding box.
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::shape::POINTS_PER_INCH;
use crate::common::strconv::c_strtod;
use crate::layout::LayoutFailure;
use crate::layout::neato::router::RouterTables;

const PAD: f64 = 20.0;
const BASE_GAP: f64 = 40.0;
const LABEL_PADDING: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NearPos {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl NearPos {
    fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "top-left" => Some(Self::TopLeft),
            "top-center" => Some(Self::TopCenter),
            "top-right" => Some(Self::TopRight),
            "center-left" => Some(Self::CenterLeft),
            "center-right" => Some(Self::CenterRight),
            "bottom-left" => Some(Self::BottomLeft),
            "bottom-center" => Some(Self::BottomCenter),
            "bottom-right" => Some(Self::BottomRight),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopCenter => "top-center",
            Self::TopRight => "top-right",
            Self::CenterLeft => "center-left",
            Self::CenterRight => "center-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomCenter => "bottom-center",
            Self::BottomRight => "bottom-right",
        }
    }

    fn group(self) -> u8 {
        match self {
            Self::TopCenter | Self::BottomCenter => 0,
            Self::CenterLeft | Self::CenterRight => 1,
            _ => 2,
        }
    }
}

#[derive(Clone)]
struct NearNode {
    global: usize,
    local: usize,
    w: f64,
    h: f64,
    near: Option<NearPos>,
    label_w: f64,
    label_h: f64,
    label_pos: Option<String>,
    pinned: bool,
    x: f64,
    y: f64,
}

fn node_truthy(g: &Graph, id: usize, name: &str) -> bool {
    g.node_attr(id, name).is_some_and(|raw| {
        matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn estimate_label_dims(raw: &str) -> (f64, f64) {
    let mut lines = 0usize;
    let mut max_chars = 0usize;
    for line in raw
        .replace("\\n", "\n")
        .replace("\\l", "\n")
        .replace("\\r", "\n")
        .split('\n')
    {
        lines += 1;
        max_chars = max_chars.max(line.chars().count());
    }
    if lines == 0 || max_chars == 0 {
        return (0.0, 0.0);
    }
    (
        max_chars as f64 * 7.0 + 2.0 * LABEL_PADDING,
        lines as f64 * 16.0 + 2.0 * LABEL_PADDING,
    )
}

fn icon_dims(g: &Graph, id: usize) -> (f64, f64) {
    let has_icon = ["icon", "image"]
        .iter()
        .any(|a| g.node_attr(id, a).is_some_and(|v| !v.trim().is_empty()));
    if !has_icon {
        return (0.0, 0.0);
    }
    let parse_dim = |name: &str| -> Option<f64> {
        g.node_attr(id, name)
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
    };
    let w = parse_dim("icon-width")
        .or_else(|| parse_dim("icon_width"))
        .or_else(|| {
            g.node_attr(id, "icon-size").and_then(|v| {
                let mut it = v.split([',', 'x']);
                it.next().and_then(|s| s.trim().parse::<f64>().ok())
            })
        })
        .unwrap_or(24.0);
    let h = parse_dim("icon-height")
        .or_else(|| parse_dim("icon_height"))
        .or_else(|| {
            g.node_attr(id, "icon-size").and_then(|v| {
                let mut it = v.split([',', 'x']);
                it.next();
                it.next().and_then(|s| s.trim().parse::<f64>().ok())
            })
        })
        .unwrap_or(24.0);
    (w, h)
}

fn fail(message: String) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: message.into(),
        anchor: "layout/near",
    }
}

fn parse_pos(raw: &str) -> Option<(f64, f64)> {
    let raw = raw.trim().trim_end_matches('!');
    let (x, used) = c_strtod(raw)?;
    let rest = raw[used..].strip_prefix(',')?;
    let (y, _) = c_strtod(rest)?;
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

fn normalize_label_pos(raw: &str) -> String {
    let mut s = raw.trim().to_ascii_uppercase().replace('-', "_");
    if !s.starts_with('_') {
        s.insert(0, '_');
    }
    if !s.ends_with('_') {
        s.push('_');
    }
    s
}

fn is_outside_label(pos: &str) -> bool {
    let norm = normalize_label_pos(pos);
    !norm.contains("_INSIDE_")
}

/// Top-left of an outside label placed on a box (d2 `label.GetPointOnBox`
/// with `label.PADDING`).
fn label_box_on_box(bx: f64, by: f64, bw: f64, bh: f64, lw: f64, lh: f64, pos: &str) -> (f64, f64) {
    let norm = normalize_label_pos(pos);
    let has = |needle: &str| norm.contains(needle);
    let side = has("_LEFT_") || has("_RIGHT_");
    let vertical = has("_TOP_") || has("_BOTTOM_");
    let x = if side && !vertical {
        if has("_LEFT_") {
            bx - lw - LABEL_PADDING
        } else {
            bx + bw + LABEL_PADDING
        }
    } else if has("_LEFT_") {
        bx
    } else if has("_RIGHT_") {
        bx + bw - lw
    } else {
        bx + (bw - lw) / 2.0
    };
    let y = if vertical && !side {
        if has("_TOP_") {
            by - lh - LABEL_PADDING
        } else {
            by + bh + LABEL_PADDING
        }
    } else if has("_TOP_") {
        by - lh - LABEL_PADDING
    } else if has("_BOTTOM_") {
        by + bh + LABEL_PADDING
    } else {
        by + (bh - lh) / 2.0
    };
    (x, y)
}

fn place(obj: &NearNode, objects: &[NearNode]) -> (f64, f64) {
    let near = obj.near.expect("near object");
    let (tl_x, tl_y, br_x, br_y) = bounding_box(objects);
    let w = br_x - tl_x;
    let h = br_y - tl_y;
    let (mut x, mut y) = match near {
        NearPos::TopLeft => (tl_x - obj.w - PAD, tl_y - obj.h - PAD),
        NearPos::TopCenter => (tl_x + w / 2.0 - obj.w / 2.0, tl_y - obj.h - PAD),
        NearPos::TopRight => (br_x + PAD, tl_y - obj.h - PAD),
        NearPos::CenterLeft => (tl_x - obj.w - PAD, tl_y + h / 2.0 - obj.h / 2.0),
        NearPos::CenterRight => (br_x + PAD, tl_y + h / 2.0 - obj.h / 2.0),
        NearPos::BottomLeft => (tl_x - obj.w - PAD, br_y + PAD),
        NearPos::BottomCenter => (br_x - w / 2.0 - obj.w / 2.0, br_y + PAD),
        NearPos::BottomRight => (br_x + PAD, br_y + PAD),
    };
    if let Some(pos) = obj.label_pos.as_deref() {
        if is_outside_label(pos) && (obj.label_w > 0.0 || obj.label_h > 0.0) {
            let norm = normalize_label_pos(pos);
            let key = near.key();
            if norm.contains("_TOP_") {
                if key.contains("bottom") {
                    y += obj.label_h;
                }
            } else if norm.contains("_LEFT_") {
                if key.contains("right") {
                    x += obj.label_w;
                }
            } else if norm.contains("_RIGHT_") {
                if key.contains("left") {
                    x -= obj.label_w;
                }
            } else if norm.contains("_BOTTOM_") && key.contains("top") {
                y -= obj.label_h;
            }
        }
    }
    (x, y)
}

/// Port of d2near `boundingBox`: only shapes (and outside labels) define the
/// main bounds.  Near objects contribute partial extents per their group.
fn bounding_box(objects: &[NearNode]) -> (f64, f64, f64, f64) {
    if objects.is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let mut x1 = f64::INFINITY;
    let mut y1 = f64::INFINITY;
    let mut x2 = f64::NEG_INFINITY;
    let mut y2 = f64::NEG_INFINITY;
    for obj in objects {
        if let Some(near) = obj.near {
            match near {
                NearPos::TopCenter | NearPos::BottomCenter => {
                    x1 = x1.min(obj.x);
                    x2 = x2.max(obj.x + obj.w);
                }
                NearPos::CenterLeft | NearPos::CenterRight => {
                    y1 = y1.min(obj.y);
                    y2 = y2.max(obj.y + obj.h);
                }
                _ => {}
            }
        } else {
            x1 = x1.min(obj.x);
            y1 = y1.min(obj.y);
            x2 = x2.max(obj.x + obj.w);
            y2 = y2.max(obj.y + obj.h);
            if let Some(pos) = obj.label_pos.as_deref() {
                if is_outside_label(pos) && (obj.label_w > 0.0 || obj.label_h > 0.0) {
                    let (lx, ly) =
                        label_box_on_box(obj.x, obj.y, obj.w, obj.h, obj.label_w, obj.label_h, pos);
                    x1 = x1.min(lx);
                    y1 = y1.min(ly);
                    x2 = x2.max(lx + obj.label_w);
                    y2 = y2.max(ly + obj.label_h);
                }
            }
        }
    }
    if x1.is_infinite() && x2.is_infinite() {
        x1 = 0.0;
        x2 = 0.0;
    }
    if y1.is_infinite() && y2.is_infinite() {
        y1 = 0.0;
        y2 = 0.0;
    }
    (x1, y1, x2, y2)
}

fn grid_base(nodes: &mut [NearNode], indices: &[usize]) {
    let n = indices.len();
    if n == 0 {
        return;
    }
    let cols = (n as f64).sqrt().ceil().max(1.0) as usize;
    let rows = n.div_ceil(cols);
    let mut col_w = vec![0.0f64; cols];
    let mut row_h = vec![0.0f64; rows];
    for (k, &i) in indices.iter().enumerate() {
        let r = k / cols;
        let c = k % cols;
        col_w[c] = col_w[c].max(nodes[i].w);
        row_h[r] = row_h[r].max(nodes[i].h);
    }
    let mut y = 0.0;
    for r in 0..rows {
        let mut x = 0.0;
        for c in 0..cols {
            let k = r * cols + c;
            if k >= n {
                break;
            }
            let i = indices[k];
            nodes[i].x = x + (col_w[c] - nodes[i].w) / 2.0;
            nodes[i].y = y + (row_h[r] - nodes[i].h) / 2.0;
            x += col_w[c] + BASE_GAP;
        }
        y += row_h[r] + BASE_GAP;
    }
}

pub(crate) fn near_solve(
    g: &Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let mut nodes: Vec<NearNode> = Vec::with_capacity(nlist.len());
    for (local, &global) in nlist.iter().enumerate() {
        let info = tables.nodes.get(global).ok_or_else(|| {
            fail(format!(
                "near layout: missing node geometry for id {global}"
            ))
        })?;
        let near_raw = g.node_attr(global, "near").unwrap_or("");
        let near = if near_raw.trim().is_empty() {
            None
        } else {
            Some(NearPos::parse(near_raw.trim()).ok_or_else(|| {
                fail(format!(
                    "node {}: invalid near value \"{near_raw}\" (expected top-left, top-center, top-right, center-left, center-right, bottom-left, bottom-center or bottom-right)",
                    g.node(global).name
                ))
            })?)
        };
        let mut label_w = 0.0;
        let mut label_h = 0.0;
        if let Some(l) = info.xlabel.as_ref().filter(|l| !l.text.is_empty()) {
            label_w = l.dimen.0;
            label_h = l.dimen.1;
        }
        let label_pos = g
            .node_attr(global, "labelposition")
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        // Outside main labels also shift a near object even when no xlabel is
        // measured (d2 places `obj.LabelDimensions` here).
        if label_w <= 0.0 && label_h <= 0.0 && label_pos.as_deref().is_some_and(is_outside_label) {
            if let Some(raw) = g.node_attr(global, "label").filter(|s| !s.is_empty()) {
                let (w, h) = estimate_label_dims(raw);
                label_w = w;
                label_h = h;
            }
        }
        let (icon_w, icon_h) = icon_dims(g, global);
        let mut w = info.dims.width * POINTS_PER_INCH;
        let mut h = info.dims.height * POINTS_PER_INCH;
        if icon_w > 0.0 || icon_h > 0.0 {
            w = w.max(icon_w);
            h = h.max(icon_h);
        }
        let pinned = (node_truthy(g, global, "near-pin")
            || node_truthy(g, global, "tala-pin")
            || node_truthy(g, global, "pin"))
            && g.node_attr(global, "pos").and_then(parse_pos).is_some();
        nodes.push(NearNode {
            global,
            local,
            w,
            h,
            near,
            label_w,
            label_h,
            label_pos,
            pinned,
            x: 0.0,
            y: 0.0,
        });
    }
    let base: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.near.is_none())
        .map(|(i, _)| i)
        .collect();
    let continuity = ["near-continuity", "tala-continuity"].iter().any(|name| {
        g.attr(&[], AttrCat::Graph, name).is_some_and(|raw| {
            matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
    });
    let parse_node_pos = |id: usize| -> Option<(f64, f64)> {
        g.node_attr(id, "pos").and_then(parse_pos).or_else(|| {
            continuity
                .then(|| g.node_attr(id, "tala-prev-pos").and_then(parse_pos))
                .flatten()
        })
    };
    let parsed: Vec<Option<(f64, f64)>> = base
        .iter()
        .map(|&i| parse_node_pos(nodes[i].global))
        .collect();
    let all_explicit = !base.is_empty() && parsed.iter().all(|p| p.is_some());
    let any_explicit = parsed.iter().any(|p| p.is_some());
    if all_explicit {
        for (k, &i) in base.iter().enumerate() {
            let (gx, gy) = parsed[k].expect("explicit pos");
            // graphviz pos is y-up points; internal d2 frame is y-down.
            let cx = gx;
            let cy = -gy;
            nodes[i].x = cx - nodes[i].w / 2.0;
            nodes[i].y = cy - nodes[i].h / 2.0;
        }
    } else if any_explicit {
        // Mixed input: keep every explicit position and fall back to the
        // deterministic base grid for the remaining nodes, placed to the
        // right of the explicit group so nothing overlaps.
        let mut explicit_right = f64::NEG_INFINITY;
        let mut loose: Vec<usize> = Vec::new();
        for (k, &i) in base.iter().enumerate() {
            if let Some((gx, gy)) = parsed[k] {
                let cy = -gy;
                nodes[i].x = gx - nodes[i].w / 2.0;
                nodes[i].y = cy - nodes[i].h / 2.0;
                explicit_right = explicit_right.max(nodes[i].x + nodes[i].w);
            } else {
                loose.push(i);
            }
        }
        if !loose.is_empty() {
            grid_base(&mut nodes, &loose);
            let min_x = loose
                .iter()
                .map(|&i| nodes[i].x)
                .fold(f64::INFINITY, f64::min);
            let shift = if explicit_right.is_finite() {
                explicit_right + BASE_GAP - min_x
            } else {
                0.0
            };
            for &i in &loose {
                nodes[i].x += shift;
            }
        }
    } else {
        grid_base(&mut nodes, &base);
    }

    // d2near appends each near group only after placing the whole group, so
    // every near in one group sees the same bounding box.
    let mut active: Vec<NearNode> = base.iter().map(|&i| nodes[i].clone()).collect();
    let mut near_order: Vec<usize> = (0..nodes.len())
        .filter(|&i| nodes[i].near.is_some())
        .collect();
    near_order.sort_by_key(|&i| nodes[i].local);
    for &i in &near_order {
        if nodes[i].pinned
            && let Some((gx, gy)) = parse_node_pos(nodes[i].global)
        {
            nodes[i].x = gx - nodes[i].w / 2.0;
            nodes[i].y = -gy - nodes[i].h / 2.0;
            active.push(nodes[i].clone());
        }
    }
    near_order.retain(|&i| !nodes[i].pinned);
    for group in 0..3u8 {
        let group_indices: Vec<usize> = near_order
            .iter()
            .copied()
            .filter(|&i| nodes[i].near.is_some_and(|n| n.group() == group))
            .collect();
        if group_indices.is_empty() {
            continue;
        }
        let mut placed: Vec<(usize, f64, f64)> = Vec::with_capacity(group_indices.len());
        for &i in &group_indices {
            let (x, y) = place(&nodes[i], &active);
            placed.push((i, x, y));
        }
        for (i, x, y) in placed {
            nodes[i].x = x;
            nodes[i].y = y;
            active.push(nodes[i].clone());
        }
    }

    // Center the combined node bounding box and flip d2's y-down frame to
    // graphviz's y-up frame.
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for n in &nodes {
        min_x = min_x.min(n.x);
        max_x = max_x.max(n.x + n.w);
        min_y = min_y.min(n.y);
        max_y = max_y.max(n.y + n.h);
    }
    if nodes.is_empty() {
        return Ok(());
    }
    let mid_x = (min_x + max_x) / 2.0;
    let mid_y = (min_y + max_y) / 2.0;
    for n in &nodes {
        let cx = n.x + n.w / 2.0 - mid_x;
        let cy = mid_y - (n.y + n.h / 2.0);
        if n.local < pos_by_id.len() {
            pos_by_id[n.local][0] = cx / POINTS_PER_INCH;
            pos_by_id[n.local][1] = cy / POINTS_PER_INCH;
        }
    }
    Ok(())
}
