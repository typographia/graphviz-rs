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
use std::collections::HashMap;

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

fn graph_own_attr<'a>(g: &'a Graph, path: &[usize], name: &str) -> Option<&'a str> {
    g.subgraph(path)
        .attrs
        .own
        .get(name)
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
}

fn parse_graph_dim(g: &Graph, path: &[usize], names: &[&str]) -> Option<f64> {
    for name in names {
        if let Some(raw) = graph_own_attr(g, path, name)
            && let Ok(v) = raw.parse::<f64>()
            && v.is_finite()
            && v > 0.0
        {
            return Some(v);
        }
    }
    None
}

fn collect_subtree_nodes(
    g: &Graph,
    path: &[usize],
    global_to_local: &HashMap<usize, usize>,
    out: &mut Vec<usize>,
) {
    for (id, _) in g.iter_local_nodes(path) {
        if let Some(&local) = global_to_local.get(&id) {
            out.push(local);
        }
    }
    for j in 0..g.subgraph(path).subgraphs.len() {
        let mut child = path.to_vec();
        child.push(j);
        collect_subtree_nodes(g, &child, global_to_local, out);
    }
}

fn walk_near_subgraphs(
    g: &Graph,
    path: &[usize],
    global_to_local: &HashMap<usize, usize>,
    out: &mut Vec<(Vec<usize>, NearPos)>,
) -> Result<(), LayoutFailure> {
    let subs = g.subgraph(path).subgraphs.len();
    for i in 0..subs {
        let mut child = path.to_vec();
        child.push(i);
        if let Some(raw) = graph_own_attr(g, &child, "near") {
            let pos = NearPos::parse(raw).ok_or_else(|| {
                fail(format!(
                    "subgraph {}: invalid near value \"{raw}\" (expected top-left, top-center, top-right, center-left, center-right, bottom-left, bottom-center or bottom-right)",
                    g.subgraph(&child).name()
                ))
            })?;
            out.push((child.clone(), pos));
        }
        walk_near_subgraphs(g, &child, global_to_local, out)?;
    }
    Ok(())
}

#[derive(Clone)]
struct NearGroup {
    near: NearPos,
    members: Vec<usize>,
    host: Option<usize>,
    label_w: f64,
    label_h: f64,
    label_pos: Option<String>,
    pinned_target: Option<(f64, f64)>,
    sort_key: usize,
}

struct NearUnit {
    near: NearPos,
    members: Vec<usize>,
    fx: f64,
    fy: f64,
    fw: f64,
    fh: f64,
    label_w: f64,
    label_h: f64,
    label_pos: Option<String>,
    pinned_target: Option<(f64, f64)>,
    sort_key: usize,
    group_host: Option<usize>,
    is_group: bool,
}

impl NearUnit {
    fn as_node(&self) -> NearNode {
        NearNode {
            global: usize::MAX,
            local: self.sort_key,
            w: self.fw,
            h: self.fh,
            near: Some(self.near),
            label_w: self.label_w,
            label_h: self.label_h,
            label_pos: self.label_pos.clone(),
            pinned: self.pinned_target.is_some(),
            x: self.fx,
            y: self.fy,
        }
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
                    g.node_name(global)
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

    let global_to_local: HashMap<usize, usize> = nlist
        .iter()
        .enumerate()
        .map(|(local, &global)| (global, local))
        .collect();
    let name_to_local: HashMap<String, usize> = nlist
        .iter()
        .enumerate()
        .map(|(local, &global)| (g.node_name(global).to_string(), local))
        .collect();

    // Gather near units declared on cluster subgraphs and on container hosts
    // whose members carry `container="<host>"`.  Members move with their
    // near unit and do not participate in the main graph bounding box.
    let mut claimed = vec![false; nodes.len()];
    let mut groups: Vec<NearGroup> = Vec::new();
    let mut near_paths: Vec<(Vec<usize>, NearPos)> = Vec::new();
    walk_near_subgraphs(g, &[], &global_to_local, &mut near_paths)?;
    for (path, near) in near_paths {
        let mut members = Vec::new();
        collect_subtree_nodes(g, &path, &global_to_local, &mut members);
        members.sort_unstable();
        members.dedup();
        members.retain(|&m| !claimed[m]);
        if members.is_empty() {
            continue;
        }
        for &m in &members {
            claimed[m] = true;
        }
        let hint_w = parse_graph_dim(g, &path, &["tala-hint-width", "hint-width"]);
        let hint_h = parse_graph_dim(g, &path, &["tala-hint-height", "hint-height"]);
        let mut group = NearGroup {
            near,
            sort_key: members.iter().copied().min().unwrap_or(0),
            members,
            host: None,
            label_w: 0.0,
            label_h: 0.0,
            label_pos: None,
            pinned_target: None,
        };
        // Hint dimensions are applied as a minimum footprint during layout.
        // Store them by extending a synthetic label?  Use members' hint
        // dimensions below via a dedicated field on the unit.
        group.label_w = hint_w.unwrap_or(0.0);
        group.label_h = hint_h.unwrap_or(0.0);
        groups.push(group);
    }

    // Container membership graph: member -> host near node.
    let mut container_members: HashMap<usize, Vec<usize>> = HashMap::new();
    for (local, &global) in nlist.iter().enumerate() {
        if claimed[local] {
            continue;
        }
        let raw = ["container", "tala-container"]
            .iter()
            .find_map(|name| g.node_attr(global, name))
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let Some(host_name) = raw else { continue };
        let Some(&host_local) = name_to_local.get(host_name) else {
            continue;
        };
        if host_local == local {
            continue;
        }
        container_members.entry(host_local).or_default().push(local);
    }
    for (&host_local, direct) in &container_members {
        if claimed[host_local] {
            continue;
        }
        let Some(near) = nodes[host_local].near else {
            continue;
        };
        let mut members = vec![host_local];
        let mut stack: Vec<usize> = direct.clone();
        while let Some(m) = stack.pop() {
            if claimed[m] || members.contains(&m) {
                continue;
            }
            if nodes[m].near.is_some() {
                // Nested near children remain independent near units.
                continue;
            }
            members.push(m);
            if let Some(children) = container_members.get(&m) {
                stack.extend(children.iter().copied());
            }
        }
        if members.len() <= 1 {
            continue;
        }
        for &m in &members {
            claimed[m] = true;
        }
        let host = host_local;
        let pinned_target = if nodes[host].pinned {
            parse_node_pos(nodes[host].global).map(|(gx, gy)| {
                let hx = gx - nodes[host].w / 2.0;
                let hy = -gy - nodes[host].h / 2.0;
                (hx, hy)
            })
        } else {
            None
        };
        groups.push(NearGroup {
            near,
            sort_key: host,
            members,
            host: Some(host),
            label_w: nodes[host].label_w,
            label_h: nodes[host].label_h,
            label_pos: nodes[host].label_pos.clone(),
            pinned_target,
        });
    }

    // Initial geometry for each group before near placement.
    let mut group_units: Vec<NearUnit> = Vec::with_capacity(groups.len());
    for grp in &groups {
        let host = grp.host;
        let all_explicit = grp
            .members
            .iter()
            .all(|&m| parse_node_pos(nodes[m].global).is_some());
        let any_explicit = grp
            .members
            .iter()
            .any(|&m| parse_node_pos(nodes[m].global).is_some());
        if let Some(h) = host {
            let host_explicit = parse_node_pos(nodes[h].global).is_some();
            if !any_explicit {
                // Host at the top-left of the unit; members stack below it.
                nodes[h].x = 0.0;
                nodes[h].y = 0.0;
                let mut y = nodes[h].h + BASE_GAP;
                let mut others: Vec<usize> =
                    grp.members.iter().copied().filter(|&m| m != h).collect();
                others.sort_unstable();
                for m in others {
                    nodes[m].x = (nodes[h].w - nodes[m].w) / 2.0;
                    nodes[m].y = y;
                    y += nodes[m].h + BASE_GAP;
                }
            } else {
                if let Some((gx, gy)) = parse_node_pos(nodes[h].global) {
                    nodes[h].x = gx - nodes[h].w / 2.0;
                    nodes[h].y = -gy - nodes[h].h / 2.0;
                } else if !host_explicit {
                    nodes[h].x = 0.0;
                    nodes[h].y = 0.0;
                }
                let loose: Vec<usize> = grp
                    .members
                    .iter()
                    .copied()
                    .filter(|&m| m != h && parse_node_pos(nodes[m].global).is_none())
                    .collect();
                if !loose.is_empty() {
                    let mut y = nodes[h].y + nodes[h].h + BASE_GAP;
                    for m in loose {
                        nodes[m].x = nodes[h].x + (nodes[h].w - nodes[m].w) / 2.0;
                        nodes[m].y = y;
                        y += nodes[m].h + BASE_GAP;
                    }
                }
            }
        } else if all_explicit {
            for &m in &grp.members {
                if let Some((gx, gy)) = parse_node_pos(nodes[m].global) {
                    nodes[m].x = gx - nodes[m].w / 2.0;
                    nodes[m].y = -gy - nodes[m].h / 2.0;
                }
            }
        } else {
            let mut rest: Vec<usize> = Vec::new();
            let mut right = f64::NEG_INFINITY;
            for &m in &grp.members {
                if let Some((gx, gy)) = parse_node_pos(nodes[m].global) {
                    nodes[m].x = gx - nodes[m].w / 2.0;
                    nodes[m].y = -gy - nodes[m].h / 2.0;
                    right = right.max(nodes[m].x + nodes[m].w);
                } else {
                    rest.push(m);
                }
            }
            if !rest.is_empty() {
                grid_base(&mut nodes, &rest);
                let shift = if right.is_finite() {
                    let min_x = rest
                        .iter()
                        .map(|&m| nodes[m].x)
                        .fold(f64::INFINITY, f64::min);
                    right + BASE_GAP - min_x
                } else {
                    0.0
                };
                for m in rest {
                    nodes[m].x += shift;
                }
            }
        }
        let mut x0 = f64::INFINITY;
        let mut y0 = f64::INFINITY;
        let mut x1 = f64::NEG_INFINITY;
        let mut y1 = f64::NEG_INFINITY;
        for &m in &grp.members {
            x0 = x0.min(nodes[m].x);
            y0 = y0.min(nodes[m].y);
            x1 = x1.max(nodes[m].x + nodes[m].w);
            y1 = y1.max(nodes[m].y + nodes[m].h);
        }
        let mut fw = (x1 - x0).max(0.0);
        let mut fh = (y1 - y0).max(0.0);
        if grp.host.is_none() {
            // Cluster hints reserve a minimum rigid footprint (nested hints).
            fw = fw.max(grp.label_w);
            fh = fh.max(grp.label_h);
        }
        let mut pinned_target = grp.pinned_target;
        if let (Some(h), Some((hx, hy))) = (grp.host, pinned_target) {
            let dx = hx - nodes[h].x;
            let dy = hy - nodes[h].y;
            pinned_target = Some((x0 + dx, y0 + dy));
        }
        group_units.push(NearUnit {
            near: grp.near,
            members: grp.members.clone(),
            fx: x0,
            fy: y0,
            fw,
            fh,
            label_w: if grp.host.is_some() { grp.label_w } else { 0.0 },
            label_h: if grp.host.is_some() { grp.label_h } else { 0.0 },
            label_pos: grp.label_pos.clone(),
            pinned_target,
            sort_key: grp.sort_key,
            group_host: grp.host,
            is_group: true,
        });
    }

    // Base main-graph nodes exclude all near units (single near nodes and
    // group members).
    let base: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(i, n)| n.near.is_none() && !claimed[*i])
        .map(|(i, _)| i)
        .collect();
    let parsed: Vec<Option<(f64, f64)>> = base
        .iter()
        .map(|&i| parse_node_pos(nodes[i].global))
        .collect();
    let all_explicit = !base.is_empty() && parsed.iter().all(|p| p.is_some());
    let any_explicit = parsed.iter().any(|p| p.is_some());
    if all_explicit {
        for (k, &i) in base.iter().enumerate() {
            let (gx, gy) = parsed[k].expect("explicit pos");
            let cy = -gy;
            nodes[i].x = gx - nodes[i].w / 2.0;
            nodes[i].y = cy - nodes[i].h / 2.0;
        }
    } else if any_explicit {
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

    // Build layout units: one per near node not in a group, plus each group.
    let mut units: Vec<NearUnit> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if claimed[i] {
            continue;
        }
        if let Some(near) = n.near {
            let pinned_target = if n.pinned {
                parse_node_pos(n.global).map(|(gx, gy)| (gx - n.w / 2.0, -gy - n.h / 2.0))
            } else {
                None
            };
            units.push(NearUnit {
                near,
                members: vec![i],
                fx: n.x,
                fy: n.y,
                fw: n.w,
                fh: n.h,
                label_w: n.label_w,
                label_h: n.label_h,
                label_pos: n.label_pos.clone(),
                pinned_target,
                sort_key: i,
                group_host: None,
                is_group: false,
            });
        }
    }
    units.extend(group_units);
    units.sort_by_key(|u| u.sort_key);

    let mut active: Vec<NearNode> = base.iter().map(|&i| nodes[i].clone()).collect();

    // Pinned near units keep their authored position and seed the base
    // bounding box, matching prior single-node behavior.
    let mut unpinned: Vec<NearUnit> = Vec::new();
    for mut unit in units {
        if let Some((tx, ty)) = unit.pinned_target {
            let dx = tx - unit.fx;
            let dy = ty - unit.fy;
            for &m in &unit.members {
                nodes[m].x += dx;
                nodes[m].y += dy;
            }
            unit.fx = tx;
            unit.fy = ty;
            if unit.is_group {
                if let Some(h) = unit.group_host {
                    let mut host_node = unit.as_node();
                    host_node.x = nodes[h].x;
                    host_node.y = nodes[h].y;
                    host_node.w = nodes[h].w;
                    host_node.h = nodes[h].h;
                    host_node.label_w = nodes[h].label_w;
                    host_node.label_h = nodes[h].label_h;
                    host_node.label_pos = nodes[h].label_pos.clone();
                    host_node.near = Some(unit.near);
                    active.push(host_node);
                    for &m in &unit.members {
                        if m == h {
                            continue;
                        }
                        let mut mc = nodes[m].clone();
                        mc.near = None;
                        active.push(mc);
                    }
                } else {
                    for &m in &unit.members {
                        let mut mc = nodes[m].clone();
                        mc.near = None;
                        active.push(mc);
                    }
                }
            } else {
                let mut nc = nodes[unit.members[0]].clone();
                nc.near = Some(unit.near);
                active.push(nc);
            }
        } else {
            unpinned.push(unit);
        }
    }

    // Process near groups in d2 order: vertical center, horizontal center,
    // then corners.  Every unit in one group sees the same active bounding
    // box; placements are committed after the whole group is measured.
    for group in 0..3u8 {
        let mut placed: Vec<(PredictedUnit, f64, f64)> = Vec::new();
        for (ui, unit) in unpinned.iter().enumerate() {
            if unit.near.group() != group {
                continue;
            }
            let obj = unit.as_node();
            let (x, y) = place(&obj, &active);
            placed.push((PredictedUnit(ui), x, y));
        }
        if placed.is_empty() {
            continue;
        }
        for (PredictedUnit(ui), x, y) in placed {
            let unit = &mut unpinned[ui];
            let dx = x - unit.fx;
            let dy = y - unit.fy;
            for &m in &unit.members {
                nodes[m].x += dx;
                nodes[m].y += dy;
            }
            unit.fx = x;
            unit.fy = y;
            if unit.is_group {
                if let Some(h) = unit.group_host {
                    let mut host_node = unit.as_node();
                    host_node.x = nodes[h].x;
                    host_node.y = nodes[h].y;
                    host_node.w = nodes[h].w;
                    host_node.h = nodes[h].h;
                    host_node.label_w = nodes[h].label_w;
                    host_node.label_h = nodes[h].label_h;
                    host_node.label_pos = nodes[h].label_pos.clone();
                    active.push(host_node);
                    for &m in &unit.members {
                        if m == h {
                            continue;
                        }
                        let mut mc = nodes[m].clone();
                        mc.near = None;
                        active.push(mc);
                    }
                } else {
                    for &m in &unit.members {
                        let mut mc = nodes[m].clone();
                        mc.near = None;
                        active.push(mc);
                    }
                }
            } else {
                let mut nc = nodes[unit.members[0]].clone();
                nc.near = Some(unit.near);
                active.push(nc);
            }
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

/// Small newtype so the grouped placement loop can look up an unpinned unit
/// by index without cloning it before all same-group placements are known.
struct PredictedUnit(usize);
