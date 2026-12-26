//! Sequence diagram layout, ported from d2's \`d2layouts/d2sequence\`
//! (d2lang/d2 commit \`01bc7ecdbdd04c13d6fe5df1967d2d9aa14ae579\`, MPL-2.0;
//! this file is a derivative and stays under MPL-2.0 terms).
//!
//! Input subset: actors stand in one row bottom-aligned, messages stack down.
//! Extended gaps aligned with d2 d2sequence:
//! - note nodes (\`sequence-role=note\`, \`shape=note\`, \`sequence-note=true\`):
//!   placed on a lane beside/at an actor using \`sequence-actor\`/\`sequence-lane\`
//!   and \`sequence-row\`/\`sequence-before\`/\`sequence-after\` slots;
//! - span nodes (\`sequence-role=span\`, \`sequence-span=true\`): activation bars
//!   on their actor lane (\`sequence-actor\`), from \`sequence-start\` to
//!   \`sequence-end\` message indexes (inferred from edges touching the span);
//! - activation/self-message spans on edges via \`sequence-activation=true\`
//!   (geometry published as \`sequence-span-*\` attributes);
//! - groups: DOT cluster subgraphs positioned around their member nodes and
//!   contained messages via \`SuppliedRoutes.clusters\`;
//! - lifelines: geometry published on actor nodes (\`sequence-lifeline-*\`,
//!   \`sequence-life-*\`); d2's synthetic lifeline edges are represented as node
//!   geometry attributes rather than extra DOT edges.
//!
//! Placement follows d2: actors use the horizontal step \`max(half widths +
//! HORIZONTAL_PAD, MIN_ACTOR_DISTANCE)\` widened by distributed message labels;
//! message labels sit on the wire midpoint; self messages loop right.  Routes
//! and label positions are handed to the neato geometry stage via
//! \`supply_routes\`.
#![cfg_attr(not(feature = "layout-structured"), allow(dead_code, unused_imports))]
use crate::cgraph::model::{AttrCat, Bezier, Graph, Spline};
use crate::layout::neato::router::RouterTables;
use crate::layout::{LayoutFailure, SuppliedCluster, SuppliedRoutes};
use std::collections::{HashMap, HashSet};

const HORIZONTAL_PAD: f64 = 40.0;
const LABEL_HORIZONTAL_PAD: f64 = 60.0;
const VERTICAL_PAD: f64 = 40.0;
const MIN_ACTOR_DISTANCE: f64 = 150.0;
const MIN_ACTOR_WIDTH: f64 = 100.0;
const SELF_MESSAGE_HORIZONTAL_TRAVEL: f64 = 80.0;
const MIN_MESSAGE_DISTANCE: f64 = 30.0;
const LABEL_PADDING: f64 = 4.0;
const GROUP_CONTAINER_PADDING: f64 = 12.0;
const GROUP_LABEL_PADDING: f64 = 10.0;
const SPAN_BASE_WIDTH: f64 = 12.0;
const SPAN_DEPTH_GROWTH_FACTOR: f64 = 8.0;
const MIN_SPAN_HEIGHT: f64 = 30.0;
const SPAN_MESSAGE_PAD: f64 = 10.0;

fn to_usize(raw: &str) -> Option<usize> {
    raw.trim()
        .parse::<i64>()
        .ok()
        .filter(|v| *v >= 0)
        .map(|v| v as usize)
}

fn attr_candidates(name: &str) -> Vec<String> {
    let mut out = vec![name.to_string()];
    let underscore = name.replace('-', "_");
    if !out.contains(&underscore) {
        out.push(underscore);
    }
    let hyphen = name.replace('_', "-");
    if !out.contains(&hyphen) {
        out.push(hyphen);
    }
    out
}

fn node_attr<'a>(g: &'a Graph, id: usize, names: &[&str]) -> Option<&'a str> {
    for name in names {
        for cand in attr_candidates(name) {
            if let Some(v) = g.node(id).attrs.get(&cand).filter(|v| !v.is_empty()) {
                return Some(v);
            }
        }
    }
    for name in names {
        for cand in attr_candidates(name) {
            if let Some(v) = g.attr(&[], AttrCat::Node, &cand).filter(|v| !v.is_empty()) {
                return Some(v);
            }
        }
    }
    None
}

fn edge_attr<'a>(g: &'a Graph, ei: usize, names: &[&str]) -> Option<&'a str> {
    for name in names {
        for cand in attr_candidates(name) {
            if let Some(v) = g.edges[ei].attrs.get(&cand).filter(|v| !v.is_empty()) {
                return Some(v);
            }
        }
    }
    None
}

fn node_bool(g: &Graph, id: usize, names: &[&str]) -> bool {
    node_attr(g, id, names).is_some_and(crate::common::map_bool)
}

fn order_key(raw: Option<&str>) -> Option<usize> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    raw.parse::<i64>()
        .ok()
        .filter(|v| *v >= 0)
        .map(|v| v as usize)
        .or_else(|| {
            crate::common::strconv::c_strtol(raw)
                .filter(|v| *v >= 0)
                .map(|v| v as usize)
        })
}

fn wrap_text_lines(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(1);
    let mut out = Vec::new();
    let text = text
        .replace("\\n", "\n")
        .replace("\\l", "\n")
        .replace("\\r", "\n");
    for para in text.split('\n') {
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in para.split_whitespace() {
            if word.chars().count() > max_chars {
                if !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                }
                let mut cur = String::new();
                for ch in word.chars() {
                    cur.push(ch);
                    if cur.chars().count() >= max_chars {
                        out.push(std::mem::take(&mut cur));
                    }
                }
                line = cur;
                continue;
            }
            let extra = if line.is_empty() { 0 } else { 1 };
            if line.chars().count() + extra + word.chars().count() > max_chars {
                out.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn wrap_entity_text(
    g: &Graph,
    explicit_wrap: bool,
    explicit_width: Option<&str>,
    raw: &str,
) -> Option<Vec<String>> {
    let global_wrap = ["sequence-wrap", "wrap"].iter().any(|name| {
        g.attr(&[], AttrCat::Graph, name)
            .is_some_and(crate::common::map_bool)
    });
    let global_width = [
        "sequence-wrap-width",
        "wrap-width",
        "sequence-width",
        "max-width",
    ]
    .iter()
    .find_map(|name| {
        g.attr(&[], AttrCat::Graph, name)
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
    });
    let width = explicit_width
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .or(global_width);
    if raw.is_empty() || (!explicit_wrap && width.is_none() && !global_wrap) {
        return None;
    }
    let px = width.unwrap_or(24.0 * 7.0);
    let max_chars = ((px / 7.0).floor() as usize).max(1);
    let lines = wrap_text_lines(raw, max_chars);
    (lines.len() > 1 || lines.join(" ") != raw).then_some(lines)
}

fn edge_bool(g: &Graph, ei: usize, names: &[&str]) -> bool {
    edge_attr(g, ei, names).is_some_and(crate::common::map_bool)
}

fn num(v: f64) -> String {
    if v == 0.0 {
        "0".to_string()
    } else if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        format!("{v:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Actor,
    Note,
    Span,
    Caption,
}

fn node_role(g: &Graph, id: usize) -> Role {
    if let Some(role) = node_attr(
        g,
        id,
        &[
            "sequence-role",
            "sequence_role",
            "sequence2-role",
            "sequence2_role",
        ],
    ) {
        match role.trim().to_ascii_lowercase().as_str() {
            "note" => return Role::Note,
            "span" | "activation" => return Role::Span,
            "caption" | "group-caption" | "group_caption" | "group" => {
                return Role::Caption;
            }
            _ => return Role::Actor,
        }
    }
    if node_bool(g, id, &["sequence-note", "note"]) {
        return Role::Note;
    }
    if node_bool(g, id, &["sequence-span", "span"]) {
        return Role::Span;
    }
    if let Some(shape) = node_attr(g, id, &["shape"]) {
        if shape.eq_ignore_ascii_case("note") {
            return Role::Note;
        }
    }
    if let Some(class) = node_attr(g, id, &["class"]) {
        if class
            .split_whitespace()
            .any(|c| c.eq_ignore_ascii_case("note"))
        {
            return Role::Note;
        }
    }
    Role::Actor
}

fn resolve_lane(g: &Graph, actor_ids: &[usize], id: usize, names: &[&str]) -> Option<usize> {
    if let Some(raw) = node_attr(g, id, names) {
        if let Some(idx) = to_usize(raw) {
            if idx < actor_ids.len() {
                return Some(idx);
            }
        }
        if let Some(idx) = actor_ids
            .iter()
            .position(|&aid| g.node_name(aid) == raw.trim())
        {
            return Some(idx);
        }
    }
    None
}

fn infer_lane(g: &Graph, id: usize, actor_rank: &HashMap<usize, usize>) -> Option<usize> {
    for e in &g.edges {
        if e.tail == id {
            if let Some(&lane) = actor_rank.get(&e.head) {
                return Some(lane);
            }
        }
        if e.head == id {
            if let Some(&lane) = actor_rank.get(&e.tail) {
                return Some(lane);
            }
        }
    }
    None
}

struct NoteSpec {
    id: usize,
    lane: usize,
    w: f64,
    h: f64,
    slot: usize,
    side_left: bool,
    side_right: bool,
    wrapped: Option<Vec<String>>,
}

struct CaptionSpec {
    id: usize,
    lane0: usize,
    lane1: usize,
    w: f64,
    h: f64,
    slot: usize,
    wrapped: Option<Vec<String>>,
}

struct SpanSpec {
    id: usize,
    lane: usize,
    width: f64,
    start: Option<usize>,
    end: Option<usize>,
}

struct PlacedNote {
    id: usize,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

struct PlacedSpan {
    id: usize,
    cx: f64,
    width: f64,
    top: f64,
    bottom: f64,
}

#[derive(Clone)]
struct Msg {
    ei: usize,
    src_node: usize,
    dst_node: usize,
    src: usize,
    dst: usize,
    lw: f64,
    lh: f64,
    has_label: bool,
    src_span_w: f64,
    dst_span_w: f64,
    wrapped: Option<Vec<String>>,
}

struct Route {
    ei: usize,
    pts: Vec<(f64, f64)>,
    label: Option<(f64, f64)>,
    min_y: f64,
    max_y: f64,
    kind: &'static str,
}

struct GroupInfo {
    path: Vec<usize>,
    label: Option<(String, (f64, f64))>,
    members: Vec<usize>,
}

fn is_cluster_path(g: &Graph, path: &[usize]) -> bool {
    let name = g.subgraph(path).name().as_bytes();
    (name.len() >= 7 && name[..7].eq_ignore_ascii_case(b"cluster"))
        || g.attr(path, AttrCat::Graph, "cluster")
            .is_some_and(crate::common::map_bool)
        || g.attr(path, AttrCat::Graph, "sequence-group")
            .is_some_and(crate::common::map_bool)
}

fn discover_groups(g: &Graph, nlist_pos: &HashMap<usize, usize>) -> Vec<GroupInfo> {
    fn collect_members(
        g: &Graph,
        path: &[usize],
        out: &mut Vec<usize>,
        nlist_pos: &HashMap<usize, usize>,
    ) {
        for (id, _) in g.iter_local_nodes(path) {
            if nlist_pos.contains_key(&id) && !out.contains(&id) {
                out.push(id);
            }
        }
        for j in 0..g.subgraph(path).subgraphs.len() {
            let mut cp = path.to_vec();
            cp.push(j);
            collect_members(g, &cp, out, nlist_pos);
        }
    }
    fn walk(
        g: &Graph,
        path: &[usize],
        out: &mut Vec<GroupInfo>,
        nlist_pos: &HashMap<usize, usize>,
    ) {
        for i in 0..g.subgraph(path).subgraphs.len() {
            let mut child = path.to_vec();
            child.push(i);
            if is_cluster_path(g, &child) {
                let mut members = Vec::new();
                collect_members(g, &child, &mut members, nlist_pos);
                members.sort_unstable();
                members.dedup();
                let raw_label = g
                    .subgraph(&child)
                    .attrs
                    .own
                    .get("label")
                    .unwrap_or("")
                    .to_string();
                let label = if raw_label.is_empty() {
                    None
                } else {
                    let font = crate::common::shape::text::graph_font_at(g, &child);
                    let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
                    let lab = crate::common::shape::text::make_graph_label_at(
                        g, &child, &raw_label, &font, &mut quiet,
                    );
                    Some((raw_label, lab.dimen))
                };
                out.push(GroupInfo {
                    path: child.clone(),
                    label,
                    members,
                });
            }
            walk(g, &child, out, nlist_pos);
        }
    }
    let mut out = Vec::new();
    walk(g, &[], &mut out, nlist_pos);
    out
}

pub(crate) fn sequence_solve(
    g: &mut Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    if nlist.is_empty() {
        return Ok(());
    }
    let nlist_pos: HashMap<usize, usize> =
        nlist.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let pt = crate::common::shape::POINTS_PER_INCH;

    let mut actor_ids = Vec::new();
    let mut note_ids = Vec::new();
    let mut span_ids = Vec::new();
    let mut caption_ids = Vec::new();
    for &id in nlist {
        match node_role(g, id) {
            Role::Actor => actor_ids.push(id),
            Role::Note => note_ids.push(id),
            Role::Span => span_ids.push(id),
            Role::Caption => caption_ids.push(id),
        }
    }
    let order_names = [
        "source-line",
        "source-line-number",
        "sequence-line",
        "sequence-order",
        "source-order",
        "order",
    ];
    if actor_ids
        .iter()
        .any(|&id| order_key(node_attr(g, id, &order_names)).is_some())
    {
        let orig = actor_ids;
        let mut order: Vec<(usize, usize)> = orig
            .iter()
            .enumerate()
            .map(|(i, &id)| (order_key(node_attr(g, id, &order_names)).unwrap_or(i), i))
            .collect();
        order.sort_by_key(|&(k, i)| (k, i));
        actor_ids = order.into_iter().map(|(_, i)| orig[i]).collect();
    }
    let n = actor_ids.len();
    if n == 0 {
        return Ok(());
    }
    let actor_rank: HashMap<usize, usize> = actor_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect();

    let mut w = Vec::with_capacity(n);
    let mut h = Vec::with_capacity(n);
    let mut max_h = 0.0f64;
    let mut actor_wrapped: HashMap<usize, Vec<String>> = HashMap::new();
    let mut actor_icons: HashMap<usize, (f64, f64)> = HashMap::new();
    for &id in &actor_ids {
        let dims = &tables.nodes[id].dims;
        let mut aw = dims.width.max(MIN_ACTOR_WIDTH);
        let mut ah = dims.height;
        let raw_label = g.node(id).attrs.get("label").unwrap_or("");
        let wrap_width = node_attr(g, id, &["wrap-width", "sequence-wrap-width"]);
        if let Some(lines) = wrap_entity_text(
            g,
            node_bool(g, id, &["wrap", "sequence-wrap"]),
            wrap_width,
            raw_label,
        ) {
            let max_line = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
            aw = (max_line as f64 * 7.0 + 2.0 * LABEL_PADDING).max(MIN_ACTOR_WIDTH);
            ah = ah.max(lines.len() as f64 * 16.0 + 2.0 * LABEL_PADDING);
            actor_wrapped.insert(id, lines);
        }
        let has_icon = ["icon", "image", "avatar"]
            .iter()
            .any(|name| g.node_attr(id, name).is_some_and(|v| !v.trim().is_empty()));
        if has_icon {
            let parse_dim = |name: &str| {
                g.node_attr(id, name)
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite() && *v > 0.0)
            };
            let iw = parse_dim("icon-width").unwrap_or(28.0);
            let ih = parse_dim("icon-height").unwrap_or(28.0);
            aw = aw.max(iw);
            ah = ah.max(ih + 8.0);
            actor_icons.insert(id, (iw, ih));
        }
        w.push(aw);
        h.push(ah);
        max_h = max_h.max(ah);
    }

    let mut span_specs: Vec<SpanSpec> = Vec::new();
    let mut node_lane: HashMap<usize, usize> = actor_rank.clone();
    let mut span_width: HashMap<usize, f64> = HashMap::new();
    for &id in &span_ids {
        let lane = resolve_lane(
            g,
            &actor_ids,
            id,
            &[
                "sequence-actor",
                "sequence-lane",
                "sequence-span-for",
                "sequence-span-actor",
            ],
        )
        .or_else(|| infer_lane(g, id, &actor_rank))
        .unwrap_or(0);
        node_lane.insert(id, lane);
        let depth = node_attr(g, id, &["sequence-level", "sequence-depth"])
            .and_then(to_usize)
            .unwrap_or(0) as f64;
        let sw = SPAN_BASE_WIDTH + depth * SPAN_DEPTH_GROWTH_FACTOR;
        span_width.insert(id, sw);
        let start = node_attr(
            g,
            id,
            &[
                "sequence-start",
                "sequence-start-row",
                "sequence-span-start",
            ],
        )
        .and_then(to_usize);
        let end = node_attr(
            g,
            id,
            &["sequence-end", "sequence-end-row", "sequence-span-end"],
        )
        .and_then(to_usize);
        span_specs.push(SpanSpec {
            id,
            lane,
            width: sw,
            start,
            end,
        });
    }

    let mut msgs: Vec<Msg> = Vec::new();
    for (ei, e) in g.edges.iter().enumerate() {
        if e.attrs.get("sequence-lifeline") == Some("true") {
            continue;
        }
        let (Some(&src), Some(&dst)) = (node_lane.get(&e.tail), node_lane.get(&e.head)) else {
            continue;
        };
        let label = tables.edge_labels.get(ei).and_then(|r| r.label.as_ref());
        let (orig_lw, orig_lh) = label.map(|l| l.dimen).unwrap_or((0.0, 0.0));
        let has_label = label.is_some_and(|l| !l.text.is_empty());
        let mut lw = orig_lw;
        let mut lh = orig_lh;
        let mut wrapped = None;
        if let Some(lbl) = label.filter(|l| !l.text.is_empty()) {
            let wraw = edge_attr(g, ei, &["wrap-width", "sequence-wrap-width"]);
            if let Some(lines) = wrap_entity_text(
                g,
                edge_bool(g, ei, &["wrap", "sequence-wrap"]),
                wraw,
                &lbl.text,
            ) {
                let max_line = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
                lw = max_line as f64 * 7.0 + 2.0 * LABEL_PADDING;
                lh = lines.len() as f64 * 16.0 + 2.0 * LABEL_PADDING;
                wrapped = Some(lines);
            }
        }
        msgs.push(Msg {
            ei,
            src_node: e.tail,
            dst_node: e.head,
            src,
            dst,
            lw,
            lh,
            has_label,
            src_span_w: span_width.get(&e.tail).copied().unwrap_or(0.0),
            dst_span_w: span_width.get(&e.head).copied().unwrap_or(0.0),
            wrapped,
        });
    }
    if msgs
        .iter()
        .any(|m| order_key(edge_attr(g, m.ei, &order_names)).is_some())
    {
        let orig = msgs;
        let mut order: Vec<(usize, usize)> = orig
            .iter()
            .enumerate()
            .map(|(i, m)| (order_key(edge_attr(g, m.ei, &order_names)).unwrap_or(i), i))
            .collect();
        order.sort_by_key(|&(k, i)| (k, i));
        msgs = order.into_iter().map(|(_, i)| orig[i].clone()).collect();
    }

    let mut steps = vec![0.0f64; n.saturating_sub(1)];
    for r in 0..steps.len() {
        steps[r] = ((w[r] + w[r + 1]) / 2.0 + HORIZONTAL_PAD).max(MIN_ACTOR_DISTANCE);
    }
    for m in &msgs {
        let diff = m.src.abs_diff(m.dst);
        if diff != 0 {
            let distributed = m.lw / diff as f64;
            for step in steps
                .iter_mut()
                .take(m.src.max(m.dst))
                .skip(m.src.min(m.dst))
            {
                *step = step.max(distributed + LABEL_HORIZONTAL_PAD);
            }
        } else if m.src < steps.len() {
            steps[m.src] = steps[m.src].max(m.lw + LABEL_PADDING * 4.0);
        }
    }
    let mut cx = vec![0.0f64; n];
    cx[0] = w[0] / 2.0;
    for r in 0..steps.len() {
        cx[r + 1] = cx[r] + steps[r];
    }
    let actor_y = |r: usize| max_h - h[r] / 2.0;

    let mut note_specs: Vec<NoteSpec> = Vec::new();
    for &id in &note_ids {
        let lane = resolve_lane(
            g,
            &actor_ids,
            id,
            &["sequence-actor", "sequence-lane", "sequence-note-for"],
        )
        .or_else(|| infer_lane(g, id, &actor_rank))
        .unwrap_or(0);
        let dims = &tables.nodes[id].dims;
        let nw = (dims.width * pt).max(60.0);
        let nh = (dims.height * pt).max(30.0);
        let slot = node_attr(
            g,
            id,
            &[
                "sequence-row",
                "sequence-at",
                "sequence-before",
                "sequence-note-row",
            ],
        )
        .and_then(to_usize)
        .or_else(|| {
            node_attr(g, id, &["sequence-after"])
                .and_then(to_usize)
                .map(|v| v.saturating_add(1))
        })
        .unwrap_or(0)
        .min(msgs.len());
        let side = node_attr(g, id, &["sequence-side", "sequence-note-side"])
            .unwrap_or("")
            .to_ascii_lowercase();
        let raw_label = g.node(id).attrs.get("label").unwrap_or("");
        let wrap_width = node_attr(g, id, &["wrap-width", "sequence-wrap-width"]);
        let mut nw = nw;
        let mut nh = nh;
        let wrapped = wrap_entity_text(
            g,
            node_bool(g, id, &["wrap", "sequence-wrap"]),
            wrap_width,
            raw_label,
        );
        if let Some(lines) = wrapped.as_ref() {
            let max_line = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
            nw = (max_line as f64 * 7.0 + 2.0 * LABEL_PADDING).max(60.0);
            nh = (lines.len() as f64 * 16.0 + 2.0 * LABEL_PADDING).max(30.0);
        }
        note_specs.push(NoteSpec {
            id,
            lane,
            w: nw,
            h: nh,
            slot,
            side_left: side == "left",
            side_right: side == "right",
            wrapped,
        });
    }

    let mut caption_specs: Vec<CaptionSpec> = Vec::new();
    for &id in &caption_ids {
        let mut lane0 = 0usize;
        let mut lane1 = n.saturating_sub(1);
        let mut explicit = false;
        for name in ["sequence-lanes", "sequence-actors", "sequence-span-actors"] {
            if let Some(raw) = node_attr(g, id, &[name]) {
                let mut lanes: Vec<usize> = Vec::new();
                for tok in raw.split([',', ' ', ';']) {
                    let tok = tok.trim();
                    if tok.is_empty() {
                        continue;
                    }
                    if let Some(idx) = to_usize(tok).filter(|&i| i < n) {
                        lanes.push(idx);
                    } else if let Some(idx) =
                        actor_ids.iter().position(|&aid| g.node_name(aid) == tok)
                    {
                        lanes.push(idx);
                    }
                }
                if !lanes.is_empty() {
                    lane0 = *lanes.iter().min().unwrap_or(&0);
                    lane1 = *lanes.iter().max().unwrap_or(&lane0);
                    explicit = true;
                }
                break;
            }
        }
        if !explicit {
            if let Some(lane) = resolve_lane(
                g,
                &actor_ids,
                id,
                &["sequence-actor", "sequence-lane", "sequence-caption-for"],
            ) {
                lane0 = lane;
                lane1 = lane;
            }
        }
        if let Some(a) = node_attr(g, id, &["sequence-lane-start", "sequence-from-lane"])
            .and_then(to_usize)
            .filter(|&i| i < n)
        {
            lane0 = lane0.min(a);
        }
        if let Some(b) = node_attr(g, id, &["sequence-lane-end", "sequence-to-lane"])
            .and_then(to_usize)
            .filter(|&i| i < n)
        {
            lane1 = lane1.max(b);
        }
        let dims = &tables.nodes[id].dims;
        let mut cw = (dims.width * pt).max(80.0);
        let mut ch = (dims.height * pt).max(20.0);
        let raw_label = g.node(id).attrs.get("label").unwrap_or("");
        let wrap_width = node_attr(g, id, &["wrap-width", "sequence-wrap-width"]);
        let wrapped = wrap_entity_text(
            g,
            node_bool(g, id, &["wrap", "sequence-wrap"]),
            wrap_width,
            raw_label,
        );
        if let Some(lines) = wrapped.as_ref() {
            let max_line = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
            cw = (max_line as f64 * 7.0 + 2.0 * LABEL_PADDING).max(80.0);
            ch = (lines.len() as f64 * 16.0 + 2.0 * LABEL_PADDING).max(20.0);
        }
        let slot = node_attr(
            g,
            id,
            &["sequence-row", "sequence-at", "sequence-caption-row"],
        )
        .and_then(to_usize)
        .unwrap_or(0)
        .min(msgs.len());
        caption_specs.push(CaptionSpec {
            id,
            lane0,
            lane1,
            w: cw,
            h: ch,
            slot,
            wrapped,
        });
    }

    let y_step = MIN_MESSAGE_DISTANCE + VERTICAL_PAD;
    let mut offset = max_h + y_step;
    let mut placed_notes: Vec<PlacedNote> = Vec::new();
    let mut placed_captions: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
    let mut routes: Vec<Route> = Vec::with_capacity(msgs.len());
    let mut span_pending: HashMap<usize, Vec<usize>> = HashMap::new();

    let place_note = |note: &NoteSpec, top: f64, placed: &mut Vec<PlacedNote>| {
        let side_shift = if note.side_left {
            -(w[note.lane] / 2.0 + note.w / 2.0 + 10.0)
        } else if note.side_right {
            w[note.lane] / 2.0 + note.w / 2.0 + 10.0
        } else {
            0.0
        };
        let x = cx[note.lane] + side_shift;
        let y = top + note.h / 2.0;
        placed.push(PlacedNote {
            id: note.id,
            x,
            y,
            w: note.w,
            h: note.h,
        });
    };
    let place_caption =
        |cap: &CaptionSpec, top: f64, placed: &mut Vec<(usize, f64, f64, f64, f64)>| {
            let x = (cx[cap.lane0] + cx[cap.lane1]) / 2.0;
            let y = top + cap.h / 2.0;
            placed.push((cap.id, x, y, cap.w, cap.h));
        };

    for (mi, m) in msgs.iter().enumerate() {
        for cap in caption_specs.iter().filter(|cp| cp.slot == mi) {
            place_caption(cap, offset, &mut placed_captions);
            offset += cap.h + y_step;
        }
        for note in note_specs.iter().filter(|nt| nt.slot == mi) {
            place_note(note, offset, &mut placed_notes);
            offset += note.h + y_step;
        }
        let start_x = if m.src_span_w > 0.0 {
            if m.src <= m.dst {
                cx[m.src] + m.src_span_w / 2.0
            } else {
                cx[m.src] - m.src_span_w / 2.0
            }
        } else {
            cx[m.src]
        };
        let end_x = if m.dst_span_w > 0.0 {
            if m.src < m.dst {
                cx[m.dst] - m.dst_span_w / 2.0
            } else {
                cx[m.dst] + m.dst_span_w / 2.0
            }
        } else {
            cx[m.dst]
        };
        if m.src == m.dst && m.src_span_w == 0.0 && m.dst_span_w == 0.0 {
            let mid_x =
                start_x + SELF_MESSAGE_HORIZONTAL_TRAVEL.max(m.lw / 2.0 + LABEL_PADDING * 2.0);
            let start_y = offset;
            let end_y = start_y + m.lh.max(MIN_MESSAGE_DISTANCE) * 1.5;
            routes.push(Route {
                ei: m.ei,
                pts: vec![
                    (start_x, start_y),
                    (mid_x, start_y),
                    (mid_x, end_y),
                    (start_x, end_y),
                ],
                label: m
                    .has_label
                    .then(|| ((start_x + mid_x) / 2.0, (start_y + end_y) / 2.0)),
                min_y: start_y,
                max_y: end_y,
                kind: "self",
            });
            offset = end_y + y_step;
        } else {
            let y = offset + m.lh / 2.0;
            routes.push(Route {
                ei: m.ei,
                pts: vec![(start_x, y), (end_x, y)],
                label: m.has_label.then(|| ((start_x + end_x) / 2.0, y)),
                min_y: y,
                max_y: y,
                kind: if m.src_span_w > 0.0 || m.dst_span_w > 0.0 {
                    "span"
                } else {
                    "horizontal"
                },
            });
            offset = y + m.lh / 2.0 + y_step;
        }
        if span_width.contains_key(&m.src_node) {
            span_pending.entry(m.src_node).or_default().push(mi);
        }
        if span_width.contains_key(&m.dst_node) {
            span_pending.entry(m.dst_node).or_default().push(mi);
        }
    }
    for cap in caption_specs.iter().filter(|cp| cp.slot >= msgs.len()) {
        place_caption(cap, offset, &mut placed_captions);
        offset += cap.h + y_step;
    }
    for note in note_specs.iter().filter(|nt| nt.slot >= msgs.len()) {
        place_note(note, offset, &mut placed_notes);
        offset += note.h + y_step;
    }

    let mut placed_spans: Vec<PlacedSpan> = Vec::new();
    for span in &span_specs {
        let refs = span_pending.get(&span.id);
        let start = span
            .start
            .or_else(|| refs.and_then(|r| r.iter().copied().min()))
            .unwrap_or(0)
            .min(routes.len().saturating_sub(1));
        let end = span
            .end
            .or_else(|| refs.and_then(|r| r.iter().copied().max()))
            .unwrap_or(routes.len().saturating_sub(1))
            .min(routes.len().saturating_sub(1));
        let (ra, rb) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let (mut top, mut bottom) = if routes.is_empty() {
            (max_h + y_step, max_h + y_step + MIN_SPAN_HEIGHT)
        } else {
            (
                routes[ra].min_y - SPAN_MESSAGE_PAD,
                routes[rb].max_y + SPAN_MESSAGE_PAD,
            )
        };
        if bottom - top < MIN_SPAN_HEIGHT {
            let mid = (top + bottom) / 2.0;
            top = mid - MIN_SPAN_HEIGHT / 2.0;
            bottom = mid + MIN_SPAN_HEIGHT / 2.0;
        }
        placed_spans.push(PlacedSpan {
            id: span.id,
            cx: cx[span.lane],
            width: span.width,
            top,
            bottom,
        });
    }

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for r in 0..n {
        min_x = min_x.min(cx[r] - w[r] / 2.0);
        max_x = max_x.max(cx[r] + w[r] / 2.0);
        let top = max_h - h[r];
        min_y = min_y.min(top);
        max_y = max_y.max(top + h[r]);
    }
    for note in &placed_notes {
        min_x = min_x.min(note.x - note.w / 2.0);
        max_x = max_x.max(note.x + note.w / 2.0);
        min_y = min_y.min(note.y - note.h / 2.0);
        max_y = max_y.max(note.y + note.h / 2.0);
    }
    for (_, x, y, cw, ch) in &placed_captions {
        min_x = min_x.min(*x - *cw / 2.0);
        max_x = max_x.max(*x + *cw / 2.0);
        min_y = min_y.min(*y - *ch / 2.0);
        max_y = max_y.max(*y + *ch / 2.0);
    }
    for span in &placed_spans {
        min_x = min_x.min(span.cx - span.width / 2.0);
        max_x = max_x.max(span.cx + span.width / 2.0);
        min_y = min_y.min(span.top);
        max_y = max_y.max(span.bottom);
    }
    for r in &routes {
        for &(x, y) in &r.pts {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if let Some(last) = routes.last() {
        max_y = max_y.max(last.pts.last().map(|p| p.1).unwrap_or(max_y) + y_step);
    }
    if placed_notes.is_empty()
        && placed_captions.is_empty()
        && placed_spans.is_empty()
        && msgs.is_empty()
    {
        max_y = max_y.max(max_h + y_step);
    }
    let content_max_y = max_y;
    let mid_x = (min_x + max_x) / 2.0;
    let mid_y = (min_y + max_y) / 2.0;
    let to_gv = |p: (f64, f64)| (p.0 - mid_x, mid_y - p.1);

    for r in 0..n {
        let id = actor_ids[r];
        let idx = nlist_pos[&id];
        let p = to_gv((cx[r], actor_y(r)));
        pos_by_id[idx][0] = p.0 / pt;
        pos_by_id[idx][1] = p.1 / pt;
    }
    for note in &placed_notes {
        let idx = nlist_pos[&note.id];
        let p = to_gv((note.x, note.y));
        pos_by_id[idx][0] = p.0 / pt;
        pos_by_id[idx][1] = p.1 / pt;
    }
    for (id, x, y, _, _) in &placed_captions {
        let idx = nlist_pos[id];
        let p = to_gv((*x, *y));
        pos_by_id[idx][0] = p.0 / pt;
        pos_by_id[idx][1] = p.1 / pt;
    }
    for span in &placed_spans {
        let idx = nlist_pos[&span.id];
        let mid = (span.top + span.bottom) / 2.0;
        let p = to_gv((span.cx, mid));
        pos_by_id[idx][0] = p.0 / pt;
        pos_by_id[idx][1] = p.1 / pt;
    }

    // Synthetic lifeline edges: d2 appends a vertical lifeline edge per actor
    // from the actor bottom to the end of the sequence timeline.
    let mut lifeline_specs: Vec<(usize, (f64, f64), (f64, f64))> = Vec::new();
    for r in 0..n {
        let id = actor_ids[r];
        let name = g.node_name(id).to_string();
        let key = format!("__lifeline_{name}");
        if g.edges
            .iter()
            .any(|e| e.key == key && e.attrs.get("sequence-lifeline") == Some("true"))
        {
            continue;
        }
        let gv_x = cx[r] - mid_x;
        let y_top = mid_y - max_h;
        let y_bottom = mid_y - content_max_y;
        let mut attrs = crate::cgraph::model::AttrList::default();
        attrs.set("sequence-lifeline", "true");
        attrs.set("sequence-lifeline-actor", &name);
        attrs.set("sequence-role", "lifeline");
        attrs.set("dir", "none");
        attrs.set("arrowhead", "none");
        attrs.set("sequence-lifeline-x", &num(gv_x));
        attrs.set("sequence-lifeline-y0", &num(y_top));
        attrs.set("sequence-lifeline-y1", &num(y_bottom));
        let ei = g.edges.len();
        g.edges.push(crate::cgraph::model::Edge {
            tail: id,
            head: id,
            key,
            attrs,
        });
        lifeline_specs.push((ei, (gv_x, y_top), (gv_x, y_bottom)));
    }
    let n_edges = g.edges.len();
    let mut splines: Vec<Option<Spline>> = vec![None; n_edges];
    let mut label_pos: Vec<Option<(f64, f64)>> = vec![None; n_edges];
    let mut label_set = vec![false; n_edges];
    let mut edge_route_info: Vec<(usize, &'static str, (f64, f64), (f64, f64))> = Vec::new();
    for r in &routes {
        let pts: Vec<(f64, f64)> = r.pts.iter().map(|&p| to_gv(p)).collect();
        let mut lo = (f64::MAX, f64::MAX);
        let mut hi = (f64::MIN, f64::MIN);
        for &(x, y) in &pts {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        let mut cubic: Vec<(f64, f64)> = vec![pts[0]];
        for seg in pts.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            cubic.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
            cubic.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
            cubic.push(b);
        }
        splines[r.ei] = Some(Spline {
            list: vec![Bezier {
                list: cubic,
                sflag: 0,
                eflag: 0,
                sp: (0.0, 0.0),
                ep: (0.0, 0.0),
            }],
            bb: (lo, hi),
        });
        if let Some(lp) = r.label {
            let gv = to_gv(lp);
            label_pos[r.ei] = Some(gv);
            label_set[r.ei] = true;
        }
        let first = to_gv(r.pts[0]);
        let last = to_gv(*r.pts.last().unwrap_or(&r.pts[0]));
        edge_route_info.push((r.ei, r.kind, first, last));
    }
    for &(ei, a, b) in &lifeline_specs {
        let lo = (a.0.min(b.0), a.1.min(b.1));
        let hi = (a.0.max(b.0), a.1.max(b.1));
        splines[ei] = Some(Spline {
            list: vec![Bezier {
                list: vec![
                    a,
                    (a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0),
                    (a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0),
                    b,
                ],
                sflag: 0,
                eflag: 0,
                sp: (0.0, 0.0),
                ep: (0.0, 0.0),
            }],
            bb: (lo, hi),
        });
    }

    let groups = discover_groups(g, &nlist_pos);
    let mut supplied_clusters: Vec<SuppliedCluster> = Vec::new();
    if !groups.is_empty() {
        let actor_box = |r: usize| (cx[r] - w[r] / 2.0, max_h - h[r], cx[r] + w[r] / 2.0, max_h);
        let note_by_id: HashMap<usize, &PlacedNote> =
            placed_notes.iter().map(|p| (p.id, p)).collect();
        let caption_by_id: HashMap<usize, &(usize, f64, f64, f64, f64)> =
            placed_captions.iter().map(|p| (p.0, p)).collect();
        let span_by_id: HashMap<usize, &PlacedSpan> =
            placed_spans.iter().map(|p| (p.id, p)).collect();
        for grp in &groups {
            let mut gx0 = f64::INFINITY;
            let mut gy0 = f64::INFINITY;
            let mut gx1 = f64::NEG_INFINITY;
            let mut gy1 = f64::NEG_INFINITY;
            let mut include = |x0: f64, y0: f64, x1: f64, y1: f64| {
                gx0 = gx0.min(x0);
                gy0 = gy0.min(y0);
                gx1 = gx1.max(x1);
                gy1 = gy1.max(y1);
            };
            let member_set: HashSet<usize> = grp.members.iter().copied().collect();
            for &id in &grp.members {
                if let Some(&r) = actor_rank.get(&id) {
                    let (x0, y0, x1, y1) = actor_box(r);
                    include(x0, y0, x1, y1);
                } else if let Some(note) = note_by_id.get(&id) {
                    include(
                        note.x - note.w / 2.0,
                        note.y - note.h / 2.0,
                        note.x + note.w / 2.0,
                        note.y + note.h / 2.0,
                    );
                } else if let Some(span) = span_by_id.get(&id) {
                    include(
                        span.cx - span.width / 2.0,
                        span.top,
                        span.cx + span.width / 2.0,
                        span.bottom,
                    );
                } else if let Some((_, x, y, cw, ch)) = caption_by_id.get(&id) {
                    include(x - cw / 2.0, y - ch / 2.0, x + cw / 2.0, y + ch / 2.0);
                }
            }
            for m in &msgs {
                if member_set.contains(&m.src_node) && member_set.contains(&m.dst_node) {
                    if let Some(route) = routes.iter().find(|r| r.ei == m.ei) {
                        for &(x, y) in &route.pts {
                            include(x, y, x, y);
                        }
                        if let Some((lx, ly)) = route.label.filter(|_| m.has_label) {
                            include(
                                lx - m.lw / 2.0,
                                ly - m.lh / 2.0,
                                lx + m.lw / 2.0,
                                ly + m.lh / 2.0,
                            );
                        }
                    }
                }
            }
            let label_h = grp.label.as_ref().map(|l| l.1.1).unwrap_or(0.0);
            if !gx0.is_finite() {
                let wbox = grp.label.as_ref().map(|l| l.1.0).unwrap_or(60.0);
                gx0 = -wbox / 2.0;
                gx1 = wbox / 2.0;
                gy0 = max_h + y_step;
                gy1 = gy0 + label_h.max(20.0) + 2.0 * GROUP_CONTAINER_PADDING;
            } else {
                gx0 -= GROUP_CONTAINER_PADDING;
                gx1 += GROUP_CONTAINER_PADDING;
                gy0 -= GROUP_CONTAINER_PADDING + label_h + GROUP_LABEL_PADDING;
                gy1 += GROUP_CONTAINER_PADDING;
            }
            let a = to_gv((gx0, gy1));
            let b = to_gv((gx1, gy0));
            let bb = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
            let (label_pos, label_dimen) = if let Some((_, dimen)) = &grp.label {
                let d = *dimen;
                let lp = to_gv(((gx0 + gx1) / 2.0, gy0 + GROUP_CONTAINER_PADDING + d.1 / 2.0));
                (Some(lp), Some(d))
            } else {
                (None, None)
            };
            supplied_clusters.push(SuppliedCluster {
                path: grp.path.clone(),
                bb,
                label_pos,
                label_dimen,
            });
        }
    }

    let mut node_attr_updates: Vec<(usize, Vec<(&'static str, String)>)> = Vec::new();
    for r in 0..n {
        let id = actor_ids[r];
        let gv_x = cx[r] - mid_x;
        let header_bottom = mid_y - max_h;
        let life_bottom = mid_y - content_max_y;
        let mut attrs = vec![
            ("sequence-role-resolved", "actor".to_string()),
            ("sequence-lane-index", r.to_string()),
            ("sequence-lifeline-x", num(gv_x)),
            ("sequence-lifeline-y0", num(header_bottom)),
            ("sequence-lifeline-y1", num(life_bottom)),
            ("sequence-lifeline-top", num(header_bottom)),
            ("sequence-lifeline-bottom", num(life_bottom)),
            ("sequence-life-top", num(header_bottom)),
            ("sequence-life-bottom", num(life_bottom)),
        ];
        if let Some(lines) = actor_wrapped.get(&id) {
            attrs.push(("sequence-wrapped-label", lines.join("\\n")));
            attrs.push(("sequence-label-lines", lines.len().to_string()));
        }
        if let Some((iw, ih)) = actor_icons.get(&id) {
            attrs.push(("sequence-icon-width", num(*iw)));
            attrs.push(("sequence-icon-height", num(*ih)));
            attrs.push(("sequence-icon-reserved", "true".to_string()));
        }
        node_attr_updates.push((id, attrs));
    }
    for note in &placed_notes {
        let a = to_gv((note.x - note.w / 2.0, note.y + note.h / 2.0));
        let b = to_gv((note.x + note.w / 2.0, note.y - note.h / 2.0));
        let mut attrs = vec![
            ("sequence-role-resolved", "note".to_string()),
            ("sequence-note-x", num((a.0 + b.0) / 2.0)),
            ("sequence-note-y", num((a.1 + b.1) / 2.0)),
            ("sequence-note-x0", num(a.0.min(b.0))),
            ("sequence-note-x1", num(a.0.max(b.0))),
            ("sequence-note-y0", num(a.1.min(b.1))),
            ("sequence-note-y1", num(a.1.max(b.1))),
        ];
        if let Some(spec) = note_specs.iter().find(|s| s.id == note.id)
            && let Some(lines) = spec.wrapped.as_ref()
        {
            attrs.push(("sequence-wrapped-label", lines.join("\\n")));
            attrs.push(("sequence-label-lines", lines.len().to_string()));
        }
        node_attr_updates.push((note.id, attrs));
    }
    for span in &placed_spans {
        let a = to_gv((span.cx - span.width / 2.0, span.bottom));
        let b = to_gv((span.cx + span.width / 2.0, span.top));
        node_attr_updates.push((
            span.id,
            vec![
                ("sequence-role-resolved", "span".to_string()),
                ("sequence-span-x", num((a.0 + b.0) / 2.0)),
                ("sequence-span-width", num(span.width)),
                ("sequence-span-x0", num(a.0.min(b.0))),
                ("sequence-span-x1", num(a.0.max(b.0))),
                ("sequence-span-y0", num(a.1.min(b.1))),
                ("sequence-span-y1", num(a.1.max(b.1))),
            ],
        ));
    }
    for &(id, x, y, cw, ch) in &placed_captions {
        let a = to_gv((x - cw / 2.0, y + ch / 2.0));
        let b = to_gv((x + cw / 2.0, y - ch / 2.0));
        let center = to_gv((x, y));
        let mut attrs = vec![
            ("sequence-role-resolved", "caption".to_string()),
            ("sequence-caption-x", num(center.0)),
            ("sequence-caption-y", num(center.1)),
            ("sequence-caption-x0", num(a.0.min(b.0))),
            ("sequence-caption-x1", num(a.0.max(b.0))),
            ("sequence-caption-y0", num(a.1.min(b.1))),
            ("sequence-caption-y1", num(a.1.max(b.1))),
            ("sequence-caption-width", num(cw)),
            ("sequence-caption-height", num(ch)),
        ];
        if let Some(spec) = caption_specs.iter().find(|c| c.id == id)
            && let Some(lines) = spec.wrapped.as_ref()
        {
            attrs.push(("sequence-wrapped-label", lines.join("\n")));
            attrs.push(("sequence-label-lines", lines.len().to_string()));
        }
        node_attr_updates.push((id, attrs));
    }
    for (ei, kind, first, last) in &edge_route_info {
        if let Some(edge) = g.edges.get_mut(*ei) {
            edge.attrs.set("sequence-route-kind", kind);
            edge.attrs.set("sequence-dispatch-y", &num(first.1));
            edge.attrs.set("sequence-receipt-y", &num(last.1));
        }
    }
    for m in &msgs {
        if let Some(lines) = m.wrapped.as_ref()
            && let Some(edge) = g.edges.get_mut(m.ei)
        {
            edge.attrs.set("sequence-wrapped-label", &lines.join("\\n"));
            edge.attrs
                .set("sequence-label-lines", &lines.len().to_string());
            edge.attrs.set("sequence-label-width", &num(m.lw));
            edge.attrs.set("sequence-label-height", &num(m.lh));
        }
        if edge_bool(g, m.ei, &["sequence-activation", "sequence-span"]) {
            if let Some(route) = routes.iter().find(|r| r.ei == m.ei) {
                let lane_x = cx[m.src];
                let x0 = lane_x - SPAN_BASE_WIDTH / 2.0;
                let x1 = lane_x + SPAN_BASE_WIDTH / 2.0;
                let a = to_gv((x0, route.max_y + SPAN_MESSAGE_PAD));
                let b = to_gv((x1, route.min_y - SPAN_MESSAGE_PAD));
                if let Some(edge) = g.edges.get_mut(m.ei) {
                    edge.attrs.set("sequence-span-x0", &num(a.0.min(b.0)));
                    edge.attrs.set("sequence-span-x1", &num(a.0.max(b.0)));
                    edge.attrs.set("sequence-span-y0", &num(a.1.min(b.1)));
                    edge.attrs.set("sequence-span-y1", &num(a.1.max(b.1)));
                }
            }
        }
    }
    for (id, attrs) in node_attr_updates {
        if nlist_pos.contains_key(&id) {
            let node = g.node_mut(id);
            for (name, val) in attrs {
                node.attrs.set(name, &val);
            }
        }
    }

    let clusters = if groups.is_empty() {
        None
    } else {
        Some(supplied_clusters)
    };
    ctx.supply_routes(SuppliedRoutes {
        splines,
        edge_label_pos: label_pos,
        edge_label_set: label_set,
        edge_xlabel_pos: None,
        edge_xlabel_set: None,
        head_label_pos: None,
        head_label_set: None,
        tail_label_pos: None,
        tail_label_set: None,
        clusters,
        ..crate::layout::SuppliedRoutes::default()
    });
    Ok(())
}
