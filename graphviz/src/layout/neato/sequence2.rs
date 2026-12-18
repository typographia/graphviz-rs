//! Extended sequence diagram layout, aligned with d2 \`d2layouts/d2sequence2\`
//! (MPL-2.0; derivative work).  This is a compact, deterministic port of the
//! feature passes rather than a line-for-line copy of the 6.6k-line Go
//! source.
//!
//! Input model (DOT attributes):
//! - Graph options: \`actor_gap\`/\`sequence-actor-gap\` (default 16),
//!   \`message_gap\`/\`sequence-message-gap\` (default 12),
//!   \`lane_step\`/\`sequence-lane-step\` (default 122),
//!   \`row_step\`/\`sequence-row-step\` (default 46),
//!   \`sequence-inward\`/\`inward\` (inward loops on the last lane),
//!   \`sequence-concurrent\`/\`concurrent\` (all messages async),
//!   \`sequence-balance\` (default true, lane solver balancing),
//!   \`sequence-width\`/\`sequence2-width\`/\`max-width\` (target canvas width).
//! - Node roles: \`sequence-role=actor|note|span\` (default actor; a note
//!   shape or \`sequence-note\` also marks notes).
//! - Edge options: \`sequence-kind\`/\`sequence-type\` = message|async|
//!   concurrent|inflight|slanted|create|delete|interval|bracket; booleans
//!   \`sequence-async\`, \`sequence-concurrent\`, \`sequence-inflight\`,
//!   \`sequence-slanted\`, \`sequence-shared-row\`/\`shared-row\`,
//!   \`sequence-inward\`/\`loop-left\`, \`sequence-caption-below\`,
//!   \`sequence-orthogonal\`; numeric \`sequence-drop\` (dispatch to receipt),
//!   \`sequence-row\` (explicit shared row), \`sequence-caption-gap\`,
//!   \`sequence-label-offset\`, \`sequence-label-offset-y\`; strings
//!   \`sequence-caption-position\`/\`sequence-caption-side\` =
//!   center|above|below|left|right, \`sequence-routing\` = straight|orthogonal,
//!   \`sequence-loop-side\` = left|right.  Interval/bracket edges may set
//!   \`sequence-start-row\`/\`sequence-end-row\` (also \`sequence-start\`/
//!   \`sequence-end\`) and \`sequence-bracket-side\`.
//!
//! Geometry is emitted through \`supply_routes\`: orthogonal self loops and
//! brackets, horizontal normal messages and straight slanted async/in-flight
//! messages, with caption positions published via \`edge_label_pos\`/\`set\`.
//! Resolved geometry is also written to nodes/edges as \`sequence-*\`
//! attributes (lifeline extents, row indexes, flight/route metadata).
//!
//! Deviations from d2 d2sequence2:
//! - Text wrapping for width fitting is not reimplemented.  \`sequence-width\`
//!   tries reduced preferred lane steps (down to header clearance) and then
//!   inward loops on the last lane; if the canvas still exceeds the target
//!   the natural layout is kept and \`sequence-width-exceeded=true\` is set.
//! - Dot graph labels/icons, frames/checkpoints, actor groups, branch
//!   lifetimes, pipeline caption packing and pixel-precise activation
//!   clearance are simplified: activation reservations reserve the actor or
//!   marker height, and caption collision handling is a deterministic
//!   interval/AABB pass instead of Go's pixel raster iteration.
//! - Intervals/brackets and lifetime create/delete use explicit DOT attrs
//!   rather than d2's source-line ordering / nested graph objects.
use crate::cgraph::model::{AttrCat, Bezier, Graph, Spline};
use crate::common::shape::POINTS_PER_INCH;
use crate::layout::neato::router::RouterTables;
use crate::layout::{LayoutFailure, SuppliedRoutes};
use std::collections::HashMap;

const DEFAULT_LANE_STEP: f64 = 122.0;
const DEFAULT_HGAP: f64 = 16.0;
const DEFAULT_VGAP: f64 = 12.0;
const DEFAULT_ROW_STEP: f64 = 46.0;
const PADDING: f64 = 24.0;
const MIN_ACTOR_WIDTH: f64 = 100.0;
const LABEL_PADDING: f64 = 4.0;
const LABEL_HORIZONTAL_PAD: f64 = 60.0;
const SELF_LOOP_TRAVEL: f64 = 80.0;
const MIN_MESSAGE_DISTANCE: f64 = 30.0;
const SPAN_WIDTH: f64 = 10.0;
const SPAN_PADDING: f64 = 10.0;
const DELETE_SIZE: f64 = 16.0;
const BRACKET_TICK: f64 = 8.0;

fn fail(reason: impl Into<String>) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: reason.into().into(),
        anchor: "layout/sequence2",
    }
}

fn to_f64(raw: &str) -> Option<f64> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    crate::common::strconv::c_strtod(raw)
        .map(|(v, _)| v)
        .or_else(|| raw.parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

fn to_usize(raw: &str) -> Option<usize> {
    let raw = raw.trim();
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
    for name in names {
        for cand in attr_candidates(name) {
            if let Some(v) = g.attr(&[], AttrCat::Edge, &cand).filter(|v| !v.is_empty()) {
                return Some(v);
            }
        }
    }
    None
}

fn graph_attr<'a>(g: &'a Graph, names: &[&str]) -> Option<&'a str> {
    for name in names {
        for cand in attr_candidates(name) {
            if let Some(v) = g.attr(&[], AttrCat::Graph, &cand).filter(|v| !v.is_empty()) {
                return Some(v);
            }
        }
    }
    None
}

fn graph_f64(g: &Graph, names: &[&str], default: f64) -> f64 {
    graph_attr(g, names).and_then(to_f64).unwrap_or(default)
}

fn graph_bool(g: &Graph, names: &[&str], default: bool) -> bool {
    graph_attr(g, names)
        .map(crate::common::map_bool)
        .unwrap_or(default)
}

fn edge_f64(g: &Graph, ei: usize, names: &[&str], default: f64) -> Option<f64> {
    edge_attr(g, ei, names)
        .and_then(to_f64)
        .or(Some(default))
        .filter(|_| edge_attr(g, ei, names).is_some())
}

fn edge_bool(g: &Graph, ei: usize, names: &[&str]) -> Option<bool> {
    edge_attr(g, ei, names).map(crate::common::map_bool)
}

fn node_bool(g: &Graph, id: usize, names: &[&str]) -> bool {
    node_attr(g, id, names).is_some_and(crate::common::map_bool)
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
    Interval,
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
            "interval" | "bracket" | "brace" => return Role::Interval,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Message,
    Create,
    Delete,
    Interval,
    Bracket,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Center,
    Above,
    Below,
    Left,
    Right,
}

fn parse_side(raw: &str) -> Option<Side> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "center" | "middle" | "on" => Some(Side::Center),
        "above" | "top" => Some(Side::Above),
        "below" | "bottom" => Some(Side::Below),
        "left" => Some(Side::Left),
        "right" => Some(Side::Right),
        _ => None,
    }
}

struct Msg {
    ei: usize,
    src_node: usize,
    dst_node: usize,
    src_lane: usize,
    dst_lane: usize,
    lw: f64,
    lh: f64,
    has_label: bool,
    kind: Kind,
    async_: bool,
    slanted: bool,
    inflight: bool,
    concurrent: bool,
    has_drop_attr: bool,
    drop: f64,
    row: usize,
    explicit_row: Option<usize>,
    shared_row: bool,
    caption_side: Side,
    caption_gap: f64,
    label_shift: f64,
    label_shift_y: f64,
    ortho: bool,
    loop_left_attr: bool,
    overtaking: bool,
}

struct IntervalSpec {
    ei: usize,
    src_lane: usize,
    dst_lane: usize,
    start_row: Option<usize>,
    end_row: Option<usize>,
    tick_left: bool,
    lw: f64,
    lh: f64,
    has_label: bool,
    label_shift: f64,
}

struct SpanSpec {
    id: usize,
    lane: usize,
    width: f64,
    start_row: Option<usize>,
    end_row: Option<usize>,
}

struct NoteSpec {
    id: usize,
    lane: usize,
    w: f64,
    h: f64,
    slot: Option<usize>,
    side: Side,
}

struct IntervalNodeSpec {
    id: usize,
    lane: usize,
    start_row: Option<usize>,
    end_row: Option<usize>,
    tick_left: bool,
}

struct Route {
    ei: usize,
    pts: Vec<(f64, f64)>,
    label: Option<(f64, f64)>,
    kind: &'static str,
    label_lw: f64,
    label_lh: f64,
    overtaking: bool,
    inflight: bool,
    concurrent: bool,
    async_: bool,
    row: usize,
    interval_rows: Option<(usize, usize)>,
    delete_at: Option<(f64, f64)>,
}

struct LayoutAttempt {
    pos_by_id: Vec<Vec<f64>>,
    splines: Vec<Option<Spline>>,
    edge_label_pos: Vec<Option<(f64, f64)>>,
    edge_label_set: Vec<bool>,
    node_attrs: Vec<(usize, Vec<(String, String)>)>,
    edge_attrs: Vec<(usize, Vec<(String, String)>)>,
    graph_attrs: Vec<(String, String)>,
    width: f64,
}

fn lane_earliest(
    i: usize,
    centers: &[f64],
    incoming: &[Vec<(usize, f64)>],
    left: &[f64],
    right: &[f64],
    gap: f64,
    step: f64,
) -> f64 {
    let mut x = centers[i - 1] + (right[i - 1] + left[i] + gap).max(step);
    for &(from, dist) in &incoming[i] {
        x = x.max(centers[from] + dist);
    }
    x
}

fn lane_centers(
    left: &[f64],
    right: &[f64],
    incoming: &[Vec<(usize, f64)>],
    gap: f64,
    step: f64,
    balance: bool,
) -> Vec<f64> {
    let n = left.len();
    if n == 0 {
        return Vec::new();
    }
    let mut centers = vec![0.0; n];
    centers[0] = left[0];
    for i in 1..n {
        centers[i] = lane_earliest(i, &centers, incoming, left, right, gap, step);
    }
    if !balance || n < 3 {
        return centers;
    }
    let mut latest = vec![f64::INFINITY; n];
    latest[n - 1] = centers[n - 1];
    for i in (2..n).rev() {
        let d = (right[i - 1] + left[i] + gap).max(step);
        latest[i - 1] = latest[i - 1].min(latest[i] - d);
        for &(from, dist) in &incoming[i] {
            latest[from] = latest[from].min(latest[i] - dist);
        }
    }
    let mut start = 0usize;
    for end in 1..n {
        if latest[end] - centers[end] > 1e-6 {
            continue;
        }
        for i in (start + 1)..end {
            let want = centers[i]
                + ((latest[i] - centers[i]) * (i - start) as f64 / (end - start) as f64).round();
            let e = lane_earliest(i, &centers, incoming, left, right, gap, step);
            centers[i] = e.max(latest[i].min(want));
        }
        start = end;
    }
    centers
}

fn resolve_lane(g: &Graph, actor_ids: &[usize], id: usize, names: &[&str]) -> Option<usize> {
    let raw = node_attr(g, id, names)?;
    if let Some(idx) = to_usize(raw) {
        if idx < actor_ids.len() {
            return Some(idx);
        }
    }
    let idx = actor_ids
        .iter()
        .position(|&aid| g.node(aid).name == raw.trim())?;
    Some(idx)
}

fn label_side(g: &Graph, ei: usize) -> Side {
    if let Some(raw) = edge_attr(
        g,
        ei,
        &[
            "sequence-caption-position",
            "sequence-caption-side",
            "sequence-label-position",
            "label_position",
            "caption-position",
        ],
    ) {
        if let Some(s) = parse_side(raw) {
            return s;
        }
    }
    if edge_bool(g, ei, &["sequence-caption-below", "caption-below"]).unwrap_or(false) {
        return Side::Below;
    }
    if edge_bool(g, ei, &["sequence-caption-above", "caption-above"]).unwrap_or(false) {
        return Side::Above;
    }
    Side::Center
}

fn layout_attempt(
    g: &Graph,
    tables: &RouterTables,
    nlist: &[usize],
    step: f64,
    force_inward_last: bool,
) -> Result<LayoutAttempt, LayoutFailure> {
    let n_edges = g.edges.len();
    let nlist_pos: HashMap<usize, usize> =
        nlist.iter().enumerate().map(|(i, &id)| (id, i)).collect();

    let mut actor_ids = Vec::new();
    let mut note_ids = Vec::new();
    let mut span_ids = Vec::new();
    let mut interval_ids = Vec::new();
    for &id in nlist {
        match node_role(g, id) {
            Role::Actor => actor_ids.push(id),
            Role::Note => note_ids.push(id),
            Role::Span => span_ids.push(id),
            Role::Interval => interval_ids.push(id),
        }
    }
    let n = actor_ids.len();
    if n == 0 {
        let pos_by_id = vec![vec![0.0, 0.0]; nlist.len()];
        return Ok(LayoutAttempt {
            pos_by_id,
            splines: vec![None; n_edges],
            edge_label_pos: vec![None; n_edges],
            edge_label_set: vec![false; n_edges],
            node_attrs: Vec::new(),
            edge_attrs: Vec::new(),
            graph_attrs: vec![("sequence-rows".to_string(), "0".to_string())],
            width: 0.0,
        });
    }
    let pt = POINTS_PER_INCH;
    let mut w = Vec::with_capacity(n);
    let mut h = Vec::with_capacity(n);
    let mut max_h = 0.0f64;
    for &id in &actor_ids {
        let dims = &tables.nodes[id].dims;
        let aw = (dims.width * pt).max(MIN_ACTOR_WIDTH);
        let ah = (dims.height * pt).max(30.0);
        w.push(aw);
        h.push(ah);
        max_h = max_h.max(ah);
    }
    let actor_lane: HashMap<usize, usize> = actor_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect();
    let mut node_lane = actor_lane.clone();

    let mut spans_spec: Vec<SpanSpec> = Vec::new();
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
        .unwrap_or(0);
        node_lane.insert(id, lane);
        let dims = &tables.nodes[id].dims;
        let sw = (dims.width * pt).max(SPAN_WIDTH);
        let start_row = node_attr(
            g,
            id,
            &[
                "sequence-start",
                "sequence-start-row",
                "sequence-span-start",
            ],
        )
        .and_then(to_usize);
        let end_row = node_attr(
            g,
            id,
            &["sequence-end", "sequence-end-row", "sequence-span-end"],
        )
        .and_then(to_usize);
        spans_spec.push(SpanSpec {
            id,
            lane,
            width: sw,
            start_row,
            end_row,
        });
    }

    let mut notes_spec: Vec<NoteSpec> = Vec::new();
    for &id in &note_ids {
        let lane = resolve_lane(
            g,
            &actor_ids,
            id,
            &["sequence-actor", "sequence-lane", "sequence-note-for"],
        )
        .unwrap_or(0);
        let dims = &tables.nodes[id].dims;
        let nw = (dims.width * pt).max(40.0);
        let nh = (dims.height * pt).max(24.0);
        let slot = node_attr(
            g,
            id,
            &[
                "sequence-row",
                "sequence-at",
                "sequence-note-row",
                "sequence-before",
            ],
        )
        .and_then(to_usize)
        .or_else(|| {
            node_attr(g, id, &["sequence-after"])
                .and_then(|raw| to_usize(raw).map(|v| v.saturating_add(1)))
        });
        let side = node_attr(g, id, &["sequence-side", "sequence-note-side"])
            .and_then(parse_side)
            .unwrap_or(Side::Center);
        notes_spec.push(NoteSpec {
            id,
            lane,
            w: nw,
            h: nh,
            slot,
            side,
        });
    }
    let mut interval_node_specs: Vec<IntervalNodeSpec> = Vec::new();
    for &id in &interval_ids {
        let lane = resolve_lane(
            g,
            &actor_ids,
            id,
            &["sequence-actor", "sequence-lane", "sequence-lane-index"],
        )
        .unwrap_or(0);
        let start_row = node_attr(
            g,
            id,
            &["sequence-start-row", "sequence-start", "sequence-from-row"],
        )
        .and_then(to_usize);
        let end_row = node_attr(
            g,
            id,
            &["sequence-end-row", "sequence-end", "sequence-to-row"],
        )
        .and_then(to_usize);
        let tick_left = node_attr(g, id, &["sequence-bracket-side"])
            .is_some_and(|v| v.eq_ignore_ascii_case("left"))
            || node_bool(g, id, &["sequence-bracket-left"]);
        interval_node_specs.push(IntervalNodeSpec {
            id,
            lane,
            start_row,
            end_row,
            tick_left,
        });
    }

    let hgap = graph_f64(
        g,
        &[
            "sequence-actor-gap",
            "sequence-hgap",
            "actor_gap",
            "hgap",
            "horizontal_gap",
        ],
        DEFAULT_HGAP,
    )
    .max(0.0);
    let vgap = graph_f64(
        g,
        &[
            "sequence-message-gap",
            "sequence-vgap",
            "message_gap",
            "vgap",
            "vertical_gap",
        ],
        DEFAULT_VGAP,
    )
    .max(0.0);
    let row_step = graph_f64(
        g,
        &["sequence-row-step", "row_step", "row-step"],
        DEFAULT_ROW_STEP,
    )
    .max(1.0);
    let graph_concurrent = graph_bool(g, &["sequence-concurrent", "concurrent"], false);
    let graph_inward = graph_bool(g, &["sequence-inward", "inward"], false);
    let balance = graph_bool(g, &["sequence-balance", "balance"], true);

    let mut msgs: Vec<Msg> = Vec::new();
    let mut intervals: Vec<IntervalSpec> = Vec::new();
    for (ei, e) in g.edges.iter().enumerate() {
        let (Some(&src_lane), Some(&dst_lane)) = (node_lane.get(&e.tail), node_lane.get(&e.head))
        else {
            continue;
        };
        let label = tables.edge_labels.get(ei).and_then(|r| r.label.as_ref());
        let (lw, lh) = label.map(|l| l.dimen).unwrap_or((0.0, 0.0));
        let has_label = label.is_some_and(|l| !l.text.is_empty());
        let kind_raw = edge_attr(
            g,
            ei,
            &[
                "sequence-kind",
                "sequence-kind",
                "sequence-type",
                "sequence-lifecycle",
                "sequence-lifetime",
                "lifetime",
            ],
        )
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
        let kind = match kind_raw.as_str() {
            "interval" => Kind::Interval,
            "bracket" | "brace" => Kind::Bracket,
            "create" | "birth" => Kind::Create,
            "delete" | "destroy" | "deletion" => Kind::Delete,
            _ => Kind::Message,
        };
        if matches!(kind, Kind::Interval | Kind::Bracket) {
            let start_row = edge_attr(
                g,
                ei,
                &[
                    "sequence-start-row",
                    "sequence-start",
                    "sequence-from-row",
                    "sequence-from",
                ],
            )
            .and_then(to_usize);
            let end_row = edge_attr(
                g,
                ei,
                &[
                    "sequence-end-row",
                    "sequence-end",
                    "sequence-to-row",
                    "sequence-to",
                ],
            )
            .and_then(to_usize);
            let tick_left = edge_attr(g, ei, &["sequence-bracket-side"])
                .is_some_and(|v| v.eq_ignore_ascii_case("left"))
                || edge_bool(g, ei, &["sequence-bracket-left"]).unwrap_or(false);
            let label_shift = edge_f64(
                g,
                ei,
                &[
                    "sequence-label-offset",
                    "sequence-caption-shift",
                    "caption-shift",
                ],
                0.0,
            )
            .unwrap_or(0.0);
            intervals.push(IntervalSpec {
                ei,
                src_lane,
                dst_lane,
                start_row,
                end_row,
                tick_left,
                lw,
                lh,
                has_label,
                label_shift,
            });
            continue;
        }
        let mut explicit_async = edge_bool(g, ei, &["sequence-async", "async"]).unwrap_or(false)
            || matches!(
                kind_raw.as_str(),
                "async" | "concurrent" | "flight" | "inflight" | "in-flight" | "slanted"
            );
        if graph_concurrent && !edge_bool(g, ei, &["sequence-async", "async"]).is_some_and(|v| !v) {
            explicit_async = true;
        }
        let mut explicit_slanted = edge_bool(g, ei, &["sequence-slanted", "slanted", "slant"])
            .unwrap_or(false)
            || matches!(
                kind_raw.as_str(),
                "async" | "concurrent" | "flight" | "inflight" | "in-flight" | "slanted"
            );
        let mut inflight = edge_bool(
            g,
            ei,
            &[
                "sequence-inflight",
                "sequence-in-flight",
                "inflight",
                "in-flight",
            ],
        )
        .unwrap_or(false)
            || matches!(
                kind_raw.as_str(),
                "async" | "flight" | "inflight" | "in-flight"
            );
        let mut concurrent = edge_bool(g, ei, &["sequence-concurrent", "concurrent"])
            .unwrap_or(false)
            || matches!(kind_raw.as_str(), "concurrent")
            || graph_concurrent;
        let drop_attr = edge_f64(
            g,
            ei,
            &["sequence-drop", "drop", "sequence-delay", "delay"],
            0.0,
        );
        let has_drop_attr = drop_attr.is_some();
        if has_drop_attr {
            explicit_async = true;
            explicit_slanted = true;
        }
        if explicit_async && !has_drop_attr {
            // Async messages are in flight during their descent.
            inflight = inflight || matches!(kind_raw.as_str(), "async" | "inflight" | "in-flight");
            concurrent = concurrent || matches!(kind_raw.as_str(), "concurrent");
        }
        let default_drop = (row_step + 2.0 * vgap).max(lh + 2.0 * LABEL_PADDING + vgap);
        let drop = if let Some(d) = drop_attr {
            d.max(0.0)
        } else if explicit_async || explicit_slanted || inflight {
            default_drop
        } else {
            0.0
        };
        let slanted = explicit_slanted || explicit_async || inflight || drop > 0.0;
        let ortho = edge_attr(g, ei, &["sequence-routing", "sequence-route"]).is_some_and(|v| {
            let v = v.to_ascii_lowercase();
            v == "orthogonal" || v == "ortho"
        }) || edge_bool(g, ei, &["sequence-orthogonal", "orthogonal"]).unwrap_or(false);
        let caption_side = label_side(g, ei);
        let caption_gap = edge_f64(
            g,
            ei,
            &["sequence-caption-gap", "caption-gap"],
            LABEL_PADDING,
        )
        .unwrap_or(LABEL_PADDING)
        .max(0.0);
        let label_shift = edge_f64(
            g,
            ei,
            &[
                "sequence-label-offset",
                "sequence-caption-shift",
                "caption-shift",
            ],
            0.0,
        )
        .unwrap_or(0.0);
        let label_shift_y = edge_f64(
            g,
            ei,
            &["sequence-label-offset-y", "sequence-caption-offset-y"],
            0.0,
        )
        .unwrap_or(0.0);
        let loop_side_left = edge_attr(g, ei, &["sequence-loop-side", "loop-side"])
            .is_some_and(|v| v.eq_ignore_ascii_case("left"))
            || edge_bool(
                g,
                ei,
                &[
                    "sequence-inward",
                    "sequence-loop-left",
                    "loop-left",
                    "inward",
                ],
            )
            .unwrap_or(false);
        let explicit_row = edge_attr(
            g,
            ei,
            &[
                "sequence-row",
                "shared-row-index",
                "sequence-shared-row-index",
            ],
        )
        .and_then(to_usize);
        let shared_row = edge_bool(
            g,
            ei,
            &["sequence-shared-row", "shared-row", "sequence-share-row"],
        )
        .unwrap_or(false);
        msgs.push(Msg {
            ei,
            src_node: e.tail,
            dst_node: e.head,
            src_lane,
            dst_lane,
            lw,
            lh,
            has_label,
            kind,
            async_: explicit_async,
            slanted,
            inflight,
            concurrent,
            has_drop_attr,
            drop,
            row: 0,
            explicit_row,
            shared_row,
            caption_side,
            caption_gap,
            label_shift,
            label_shift_y,
            ortho,
            loop_left_attr: loop_side_left,
            overtaking: false,
        });
    }

    // Row assignment: explicit rows, shared rows and consecutive concurrent
    // sends share a dispatch instant; shared rows reserve the tallest event.
    let mut next_row = 0usize;
    let mut prev_row: Option<usize> = None;
    for m in msgs.iter_mut() {
        if let Some(r) = m.explicit_row {
            m.row = r;
        } else if m.shared_row || (m.concurrent && prev_row.is_some()) {
            m.row = prev_row.unwrap_or(0);
        } else {
            m.row = next_row;
        }
        prev_row = Some(m.row);
        next_row = next_row.max(m.row + 1);
    }
    let nrows = msgs.iter().map(|m| m.row + 1).max().unwrap_or(0);
    let mut row_top = vec![0.0f64; nrows];
    let mut row_bot = vec![0.0f64; nrows];

    for m in &msgs {
        let is_self = m.src_lane == m.dst_lane;
        let gap = m.caption_gap;
        let (mut top, mut bot) = match m.caption_side {
            Side::Above => {
                if m.has_label {
                    (m.lh + gap, 0.0)
                } else {
                    (0.0, 0.0)
                }
            }
            Side::Below => {
                if m.has_label {
                    (0.0, m.lh + gap)
                } else {
                    (0.0, 0.0)
                }
            }
            Side::Left | Side::Right => {
                if m.has_label {
                    (m.lh / 2.0, m.lh / 2.0)
                } else {
                    (0.0, 0.0)
                }
            }
            Side::Center => {
                if m.has_label {
                    (m.lh / 2.0, m.lh / 2.0)
                } else {
                    (0.0, 0.0)
                }
            }
        };
        if m.kind == Kind::Create {
            let header = h[m.dst_lane] / 2.0;
            top = top.max(header);
            bot = bot.max(header);
        }
        if m.kind == Kind::Delete {
            top = top.max(DELETE_SIZE / 2.0);
            bot = bot.max(DELETE_SIZE / 2.0);
        }
        if is_self {
            let loop_h = if m.has_drop_attr && m.drop > 0.0 {
                m.drop
            } else {
                m.lh.max(MIN_MESSAGE_DISTANCE) * 1.5
            };
            match m.caption_side {
                Side::Above => {
                    top = top.max(loop_h + if m.has_label { m.lh + gap } else { 0.0 });
                }
                Side::Below => {
                    bot = bot.max(loop_h + if m.has_label { m.lh + gap } else { 0.0 });
                }
                _ => {
                    bot = bot.max(loop_h);
                }
            }
        }
        if m.row < nrows {
            row_top[m.row] = row_top[m.row].max(top);
            row_bot[m.row] = row_bot[m.row].max(bot);
        }
    }

    let mut row_y = vec![0.0f64; nrows];
    let mut prev_y = 0.0f64;
    for r in 0..nrows {
        let base = if r == 0 {
            max_h + PADDING.max(vgap * 2.0)
        } else {
            (prev_y + row_step).max(prev_y + row_bot[r - 1] + vgap)
        };
        row_y[r] = base + row_top[r];
        prev_y = row_y[r];
    }
    let content_bottom = if nrows > 0 {
        row_y[nrows - 1] + row_bot[nrows - 1] + vgap
    } else {
        max_h + vgap
    };

    // Creation and deletion events fix actor header / lifeline boundaries.
    let mut create_row_for_actor: Vec<Option<usize>> = vec![None; n];
    let mut delete_row_for_actor: Vec<Option<usize>> = vec![None; n];
    for m in &msgs {
        match m.kind {
            Kind::Create if create_row_for_actor[m.dst_lane].is_none() => {
                create_row_for_actor[m.dst_lane] = Some(m.row);
            }
            Kind::Delete if delete_row_for_actor[m.dst_lane].is_none() => {
                delete_row_for_actor[m.dst_lane] = Some(m.row);
            }
            _ => {}
        }
    }
    let mut actor_y = vec![0.0f64; n];
    for r in 0..n {
        actor_y[r] = if let Some(row) = create_row_for_actor[r] {
            row_y.get(row).copied().unwrap_or(max_h - h[r] / 2.0)
        } else {
            max_h - h[r] / 2.0
        };
    }

    // Determine loop side (inward on the last lane when requested).
    let inward_last = force_inward_last || graph_inward;
    let msg_loop_left: Vec<bool> = msgs
        .iter()
        .map(|m| {
            let node_inward = m.src_lane == m.dst_lane
                && node_bool(
                    g,
                    m.src_node,
                    &[
                        "sequence-inward",
                        "sequence-loop-left",
                        "loop-left",
                        "inward",
                    ],
                );
            m.loop_left_attr
                || node_inward
                || (inward_last && m.src_lane == m.dst_lane && m.src_lane == n - 1)
        })
        .collect();

    // Dispatch / receipt timing and overtaking detection.
    let disp_y: Vec<f64> = msgs
        .iter()
        .map(|m| row_y.get(m.row).copied().unwrap_or(0.0))
        .collect();
    let loop_height = |m: &Msg| -> f64 {
        if m.has_drop_attr && m.drop > 0.0 {
            m.drop
        } else {
            m.lh.max(MIN_MESSAGE_DISTANCE) * 1.5
        }
    };
    let rec_y: Vec<f64> = msgs
        .iter()
        .enumerate()
        .map(|(mi, m)| {
            if m.src_lane == m.dst_lane {
                disp_y[mi] + loop_height(m)
            } else if m.slanted || m.async_ {
                row_y.get(m.row).copied().unwrap_or(0.0) + m.drop.max(1.0)
            } else {
                row_y.get(m.row).copied().unwrap_or(0.0)
            }
        })
        .collect();
    let mut overtaking_flags = vec![false; msgs.len()];
    for i in 0..msgs.len() {
        if msgs[i].src_lane == msgs[i].dst_lane {
            continue;
        }
        for j in (i + 1)..msgs.len() {
            if msgs[j].src_lane == msgs[j].dst_lane {
                continue;
            }
            if msgs[i].src_node == msgs[j].src_node
                && msgs[i].dst_node == msgs[j].dst_node
                && disp_y[i] + 1e-6 < disp_y[j]
                && rec_y[i] > rec_y[j] + 1e-6
            {
                overtaking_flags[i] = true;
                overtaking_flags[j] = true;
            }
        }
    }
    for (i, m) in msgs.iter_mut().enumerate() {
        m.overtaking = overtaking_flags[i];
    }

    // Lane constraints from labels and self loops.
    let mut incoming: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    let add_constraint = |incoming: &mut Vec<Vec<(usize, f64)>>, a: usize, b: usize, dist: f64| {
        if a == b || dist <= 0.0 || !dist.is_finite() {
            return;
        }
        let (from, to) = if a < b { (a, b) } else { (b, a) };
        if to >= incoming.len() {
            return;
        }
        if let Some(slot) = incoming[to].iter_mut().find(|(f, _)| *f == from) {
            if dist > slot.1 {
                slot.1 = dist;
            }
        } else {
            incoming[to].push((from, dist));
        }
    };
    for (mi, m) in msgs.iter().enumerate() {
        if m.src_lane == m.dst_lane {
            let travel = SELF_LOOP_TRAVEL.max(m.lw / 2.0 + 2.0 * LABEL_PADDING);
            let need = (travel + 16.0).max(m.lw + 4.0 * LABEL_PADDING);
            if msg_loop_left[mi] {
                if m.src_lane > 0 {
                    add_constraint(&mut incoming, m.src_lane - 1, m.src_lane, need);
                }
            } else if m.src_lane + 1 < n {
                add_constraint(&mut incoming, m.src_lane, m.src_lane + 1, need);
            }
        } else {
            let lo = m.src_lane.min(m.dst_lane);
            let hi = m.src_lane.max(m.dst_lane);
            let diff = (hi - lo) as f64;
            let distributed = m.lw / diff;
            add_constraint(&mut incoming, lo, hi, distributed + LABEL_HORIZONTAL_PAD);
        }
    }
    for c in incoming.iter_mut() {
        c.sort_by_key(|&(from, _)| from);
    }

    let left: Vec<f64> = w.iter().map(|v| v / 2.0).collect();
    let right: Vec<f64> = w.iter().map(|v| v / 2.0).collect();
    let centers = lane_centers(&left, &right, &incoming, hgap, step.max(0.0), balance);

    // Build message routes.
    let mut routes: Vec<Route> = Vec::with_capacity(msgs.len());
    for (mi, m) in msgs.iter().enumerate() {
        let x1 = centers[m.src_lane];
        let x2 = centers[m.dst_lane];
        let y_disp = disp_y[mi];
        let is_self = m.src_lane == m.dst_lane;
        let gap = m.caption_gap;
        if is_self {
            let mut travel = SELF_LOOP_TRAVEL.max(m.lw / 2.0 + 2.0 * LABEL_PADDING);
            let leftward = msg_loop_left[mi];
            if leftward {
                if m.src_lane > 0 {
                    let avail = centers[m.src_lane] - centers[m.src_lane - 1] - 16.0;
                    if avail > 0.0 {
                        travel = travel.min(avail.max(20.0));
                    }
                }
            } else if m.dst_lane + 1 < n {
                let avail = centers[m.dst_lane + 1] - centers[m.dst_lane] - 16.0;
                if avail > 0.0 {
                    travel = travel.min(avail.max(20.0));
                }
            }
            let x_mid = if leftward { x1 - travel } else { x1 + travel };
            let y_end = y_disp + loop_height(m);
            let pts = vec![(x1, y_disp), (x_mid, y_disp), (x_mid, y_end), (x1, y_end)];
            let label = if m.has_label {
                let base_x = (x1 + x_mid) / 2.0;
                let base_y = (y_disp + y_end) / 2.0;
                let (lx, ly) = match m.caption_side {
                    Side::Above => (base_x, y_disp - m.lh / 2.0 - gap),
                    Side::Below => (base_x, y_end + m.lh / 2.0 + gap),
                    Side::Left => (base_x - m.lw / 2.0 - gap, base_y),
                    Side::Right => (base_x + m.lw / 2.0 + gap, base_y),
                    Side::Center => (base_x, base_y),
                };
                Some((lx + m.label_shift, ly + m.label_shift_y))
            } else {
                None
            };
            routes.push(Route {
                ei: m.ei,
                pts,
                label,
                kind: "self",
                label_lw: m.lw,
                label_lh: m.lh,
                overtaking: m.overtaking,
                inflight: m.inflight,
                concurrent: m.concurrent,
                async_: m.async_,
                row: m.row,
                interval_rows: None,
                delete_at: None,
            });
        } else {
            let mut y_rec = if (m.slanted || m.async_) && m.kind != Kind::Create {
                y_disp + m.drop.max(1.0)
            } else {
                y_disp
            };
            if m.kind == Kind::Delete {
                y_rec = y_disp;
            }
            let end_x = if m.kind == Kind::Create {
                let dx = x2 - x1;
                let side = if dx > 0.0 {
                    -1.0
                } else if dx < 0.0 {
                    1.0
                } else {
                    0.0
                };
                x2 + side * (w[m.dst_lane] / 2.0)
            } else {
                x2
            };
            let pts = if m.ortho && (y_disp - y_rec).abs() > 1e-9 {
                vec![(x1, y_disp), (end_x, y_disp), (end_x, y_rec)]
            } else {
                vec![(x1, y_disp), (end_x, y_rec)]
            };
            let kind_name = if m.kind == Kind::Delete {
                "delete"
            } else if m.kind == Kind::Create {
                "create"
            } else if m.ortho {
                "orthogonal"
            } else if (y_disp - y_rec).abs() > 1e-9 {
                "slanted"
            } else {
                "horizontal"
            };
            let label = if m.has_label {
                let base_x = (x1 + end_x) / 2.0;
                let base_y = (y_disp + y_rec) / 2.0;
                let (lx, ly) = match m.caption_side {
                    Side::Above => (base_x, base_y - m.lh / 2.0 - gap),
                    Side::Below => (base_x, base_y + m.lh / 2.0 + gap),
                    Side::Left => (base_x - m.lw / 2.0 - gap, base_y),
                    Side::Right => (base_x + m.lw / 2.0 + gap, base_y),
                    Side::Center => (base_x, base_y),
                };
                Some((lx + m.label_shift, ly + m.label_shift_y))
            } else {
                None
            };
            let delete_at = (m.kind == Kind::Delete).then_some((x2, y_disp));
            routes.push(Route {
                ei: m.ei,
                pts,
                label,
                kind: kind_name,
                label_lw: m.lw,
                label_lh: m.lh,
                overtaking: m.overtaking,
                inflight: m.inflight,
                concurrent: m.concurrent,
                async_: m.async_,
                row: m.row,
                interval_rows: None,
                delete_at,
            });
        }
    }

    // Interval / bracket routes.
    for iv in &intervals {
        let start = iv.start_row.unwrap_or(0).min(nrows.saturating_sub(1));
        let end = iv
            .end_row
            .unwrap_or(nrows.saturating_sub(1))
            .min(nrows.saturating_sub(1));
        let (r0, r1) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let mut y0 = row_y.get(r0).copied().unwrap_or(max_h + PADDING);
        let mut y1 = row_y.get(r1).copied().unwrap_or(y0 + row_step);
        if r0 == r1 {
            y1 = y0 + row_step;
        }
        if y1 < y0 {
            std::mem::swap(&mut y0, &mut y1);
        }
        let x = if iv.src_lane == iv.dst_lane {
            centers[iv.src_lane]
        } else {
            (centers[iv.src_lane] + centers[iv.dst_lane]) / 2.0
        };
        let sign = if iv.tick_left { -1.0 } else { 1.0 };
        let pts = vec![
            (x, y0),
            (x + sign * BRACKET_TICK, y0),
            (x + sign * BRACKET_TICK, y1),
            (x, y1),
        ];
        let label = if iv.has_label {
            Some((
                x + sign * (BRACKET_TICK / 2.0) + iv.label_shift,
                (y0 + y1) / 2.0,
            ))
        } else {
            None
        };
        routes.push(Route {
            ei: iv.ei,
            pts,
            label,
            kind: if iv.tick_left {
                "bracket-left"
            } else {
                "bracket"
            },
            label_lw: iv.lw,
            label_lh: iv.lh,
            overtaking: false,
            inflight: false,
            concurrent: false,
            async_: false,
            row: r0,
            interval_rows: Some((r0, r1)),
            delete_at: None,
        });
    }

    // Deterministic caption collision pass: move overlapping labels apart
    // along x, then below, keeping every position finite.
    let label_margin = 2.0;
    for i in 0..routes.len() {
        if routes[i].label.is_none() {
            continue;
        }
        let (lw, lh) = (routes[i].label_lw, routes[i].label_lh);
        if lw <= 0.0 && lh <= 0.0 {
            continue;
        }
        let (mut lx, ly) = routes[i].label.unwrap();
        let mut adjusted = false;
        for _ in 0..routes.len().min(16) {
            let mut conflict = false;
            for j in 0..i {
                let Some((ox, oy)) = routes[j].label else {
                    continue;
                };
                let (olw, olh) = (routes[j].label_lw, routes[j].label_lh);
                if (lx - ox).abs() < (lw + olw) / 2.0 + label_margin
                    && (ly - oy).abs() < (lh + olh) / 2.0 + label_margin
                {
                    conflict = true;
                    break;
                }
            }
            if !conflict {
                break;
            }
            adjusted = true;
            lx += lw / 2.0 + label_margin + 8.0;
        }
        if adjusted {
            routes[i].label = Some((lx, ly));
        }
    }

    // Place note and span role nodes around their lanes / rows.
    let mut extra_boxes: Vec<(f64, f64, f64, f64)> = Vec::new(); // x0,y0,x1,y1 internal
    let mut note_positions: Vec<(usize, (f64, f64))> = Vec::new();
    for note in &notes_spec {
        let slot = note.slot.unwrap_or(0);
        let y = if nrows > 0 {
            let row = slot.min(nrows - 1);
            if slot < nrows {
                row_y[row]
            } else {
                content_bottom + note.h / 2.0
            }
        } else {
            max_h + PADDING + note.h / 2.0
        };
        let x = match note.side {
            Side::Left => centers[note.lane] - w[note.lane] / 2.0 - note.w / 2.0 - 10.0,
            Side::Right => centers[note.lane] + w[note.lane] / 2.0 + note.w / 2.0 + 10.0,
            _ => centers[note.lane],
        };
        extra_boxes.push((
            x - note.w / 2.0,
            y - note.h / 2.0,
            x + note.w / 2.0,
            y + note.h / 2.0,
        ));
        note_positions.push((note.id, (x, y)));
    }
    let mut span_rects: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
    for span in &spans_spec {
        let r0 = span.start_row.unwrap_or(0).min(nrows.saturating_sub(1));
        let r1 = span
            .end_row
            .unwrap_or(nrows.saturating_sub(1))
            .min(nrows.saturating_sub(1));
        let (ra, rb) = if r0 <= r1 { (r0, r1) } else { (r1, r0) };
        let y0 = row_y.get(ra).copied().unwrap_or(max_h + PADDING) - SPAN_PADDING;
        let mut y1 = row_y.get(rb).copied().unwrap_or(max_h + PADDING) + SPAN_PADDING;
        if y1 <= y0 {
            y1 = y0 + 32.0;
        }
        let x = centers[span.lane];
        let x0 = x - span.width / 2.0;
        let x1 = x + span.width / 2.0;
        span_rects.push((span.id, x0, y0, x1, y1));
        extra_boxes.push((x0, y0, x1, y1));
    }
    let mut bracket_nodes: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
    for spec in &interval_node_specs {
        let r0 = spec.start_row.unwrap_or(0).min(nrows.saturating_sub(1));
        let r1 = spec
            .end_row
            .unwrap_or(nrows.saturating_sub(1))
            .min(nrows.saturating_sub(1));
        let (ra, rb) = if r0 <= r1 { (r0, r1) } else { (r1, r0) };
        let mut y0 = row_y.get(ra).copied().unwrap_or(max_h + PADDING);
        let mut y1 = row_y.get(rb).copied().unwrap_or(y0 + row_step);
        if r0 == r1 {
            y1 = y0 + row_step;
        }
        if y1 < y0 {
            std::mem::swap(&mut y0, &mut y1);
        }
        let x = centers[spec.lane];
        let sign = if spec.tick_left { -1.0 } else { 1.0 };
        let x0 = x.min(x + sign * BRACKET_TICK);
        let x1 = x.max(x + sign * BRACKET_TICK);
        bracket_nodes.push((spec.id, x0, y0, x1, y1));
        extra_boxes.push((x0, y0, x1, y1));
    }

    // Bounds, centering and y flip.
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include_box = |x0: f64, y0: f64, x1: f64, y1: f64| {
        min_x = min_x.min(x0);
        max_x = max_x.max(x1);
        min_y = min_y.min(y0);
        max_y = max_y.max(y1);
    };
    for r in 0..n {
        include_box(
            centers[r] - w[r] / 2.0,
            actor_y[r] - h[r] / 2.0,
            centers[r] + w[r] / 2.0,
            actor_y[r] + h[r] / 2.0,
        );
    }
    for &(x0, y0, x1, y1) in &extra_boxes {
        include_box(x0, y0, x1, y1);
    }
    for r in &routes {
        for &(x, y) in &r.pts {
            include_box(x, y, x, y);
        }
        if let Some((lx, ly)) = r.label {
            include_box(
                lx - r.label_lw / 2.0,
                ly - r.label_lh / 2.0,
                lx + r.label_lw / 2.0,
                ly + r.label_lh / 2.0,
            );
        }
    }
    if !min_x.is_finite() {
        min_x = 0.0;
        max_x = 0.0;
        min_y = 0.0;
        max_y = 0.0;
    }
    let content_min_x = min_x;
    let content_max_x = max_x;
    let content_min_y = min_y;
    let content_max_y = max_y;
    min_x -= PADDING;
    max_x += PADDING;
    min_y -= PADDING;
    max_y += PADDING;
    let width = max_x - min_x;
    let height = max_y - min_y;
    let mid_x = (min_x + max_x) / 2.0;
    let mid_y = (min_y + max_y) / 2.0;
    let to_gv = |p: (f64, f64)| -> (f64, f64) { (p.0 - mid_x, mid_y - p.1) };

    let mut pos_by_id = vec![vec![0.0f64; 2]; nlist.len()];
    let mut node_attrs: Vec<(usize, Vec<(String, String)>)> = Vec::new();
    for r in 0..n {
        let id = actor_ids[r];
        if let Some(&idx) = nlist_pos.get(&id) {
            let gv = to_gv((centers[r], actor_y[r]));
            pos_by_id[idx][0] = gv.0 / pt;
            pos_by_id[idx][1] = gv.1 / pt;
        }
        let gv_x = centers[r] - mid_x;
        let header_top = mid_y - (actor_y[r] - h[r] / 2.0);
        let header_bottom = mid_y - (actor_y[r] + h[r] / 2.0);
        let life_end_internal = if let Some(row) = delete_row_for_actor[r] {
            row_y.get(row).copied().unwrap_or(content_max_y)
        } else {
            content_max_y
        };
        let life_end = mid_y - life_end_internal;
        let mut attrs = vec![
            ("sequence-lane-index".to_string(), r.to_string()),
            ("sequence-lifeline-x".to_string(), num(gv_x)),
            ("sequence-lifeline-y0".to_string(), num(header_bottom)),
            ("sequence-lifeline-y1".to_string(), num(life_end)),
            ("sequence-lifeline-top".to_string(), num(header_bottom)),
            ("sequence-lifeline-bottom".to_string(), num(life_end)),
            ("sequence-life-top".to_string(), num(header_bottom)),
            ("sequence-life-bottom".to_string(), num(life_end)),
            ("sequence-header-top".to_string(), num(header_top)),
        ];
        if let Some(row) = create_row_for_actor[r] {
            attrs.push(("sequence-created".to_string(), "true".to_string()));
            attrs.push(("sequence-creation-row".to_string(), row.to_string()));
            attrs.push(("sequence-creation-y".to_string(), num(mid_y - actor_y[r])));
        }
        if let Some(row) = delete_row_for_actor[r] {
            attrs.push(("sequence-deleted".to_string(), "true".to_string()));
            attrs.push(("sequence-deletion-row".to_string(), row.to_string()));
            attrs.push((
                "sequence-deletion-y".to_string(),
                num(mid_y - row_y.get(row).copied().unwrap_or(life_end_internal)),
            ));
        }
        node_attrs.push((id, attrs));
    }
    for (id, (x, y)) in &note_positions {
        if let Some(&idx) = nlist_pos.get(id) {
            let gv = to_gv((*x, *y));
            pos_by_id[idx][0] = gv.0 / pt;
            pos_by_id[idx][1] = gv.1 / pt;
            node_attrs.push((
                *id,
                vec![
                    ("sequence-role-resolved".to_string(), "note".to_string()),
                    ("sequence-note-x".to_string(), num(gv.0)),
                    ("sequence-note-y".to_string(), num(gv.1)),
                ],
            ));
        }
    }
    for (id, x0, y0, x1, y1) in &span_rects {
        let center = ((*x0 + *x1) / 2.0, (*y0 + *y1) / 2.0);
        if let Some(&idx) = nlist_pos.get(id) {
            let gv = to_gv(center);
            pos_by_id[idx][0] = gv.0 / pt;
            pos_by_id[idx][1] = gv.1 / pt;
        }
        let ga = to_gv((*x0, *y1));
        let gb = to_gv((*x1, *y0));
        let (bx0, bx1) = (ga.0.min(gb.0), ga.0.max(gb.0));
        let (by0, by1) = (ga.1.min(gb.1), ga.1.max(gb.1));
        node_attrs.push((
            *id,
            vec![
                ("sequence-role-resolved".to_string(), "span".to_string()),
                ("sequence-span-x0".to_string(), num(bx0)),
                ("sequence-span-x1".to_string(), num(bx1)),
                ("sequence-span-y0".to_string(), num(by0)),
                ("sequence-span-y1".to_string(), num(by1)),
                ("sequence-span-x".to_string(), num((bx0 + bx1) / 2.0)),
                ("sequence-span-width".to_string(), num(bx1 - bx0)),
            ],
        ));
    }
    for (id, x0, y0, x1, y1) in &bracket_nodes {
        let center = ((*x0 + *x1) / 2.0, (*y0 + *y1) / 2.0);
        if let Some(&idx) = nlist_pos.get(id) {
            let gv = to_gv(center);
            pos_by_id[idx][0] = gv.0 / pt;
            pos_by_id[idx][1] = gv.1 / pt;
        }
        let ga = to_gv((*x0, *y1));
        let gb = to_gv((*x1, *y0));
        let (bx0, bx1) = (ga.0.min(gb.0), ga.0.max(gb.0));
        let (by0, by1) = (ga.1.min(gb.1), ga.1.max(gb.1));
        node_attrs.push((
            *id,
            vec![
                ("sequence-role-resolved".to_string(), "interval".to_string()),
                ("sequence-bracket-x0".to_string(), num(bx0)),
                ("sequence-bracket-x1".to_string(), num(bx1)),
                ("sequence-bracket-y0".to_string(), num(by0)),
                ("sequence-bracket-y1".to_string(), num(by1)),
                ("sequence-interval-y0".to_string(), num(by0)),
                ("sequence-interval-y1".to_string(), num(by1)),
            ],
        ));
    }

    let mut splines: Vec<Option<Spline>> = vec![None; n_edges];
    let mut edge_label_pos: Vec<Option<(f64, f64)>> = vec![None; n_edges];
    let mut edge_label_set: Vec<bool> = vec![false; n_edges];
    let mut edge_attrs: Vec<(usize, Vec<(String, String)>)> = Vec::new();
    for r in &routes {
        if r.pts.len() >= 2 {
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
        }
        if let Some(lp) = r.label {
            let gv = to_gv(lp);
            edge_label_pos[r.ei] = Some(gv);
            edge_label_set[r.ei] = true;
        }
        let start_gv = to_gv(r.pts[0]);
        let end_gv = to_gv(*r.pts.last().unwrap_or(&r.pts[0]));
        let mut attrs = vec![
            ("sequence-route-kind".to_string(), r.kind.to_string()),
            ("sequence-row-index".to_string(), r.row.to_string()),
            ("sequence-dispatch-y".to_string(), num(start_gv.1)),
            ("sequence-receipt-y".to_string(), num(end_gv.1)),
            (
                "sequence-flight-drop".to_string(),
                num((start_gv.1 - end_gv.1).abs()),
            ),
        ];
        if r.overtaking {
            attrs.push(("sequence-overtaking".to_string(), "true".to_string()));
        }
        if r.inflight {
            attrs.push(("sequence-inflight".to_string(), "true".to_string()));
        }
        if r.concurrent {
            attrs.push(("sequence-concurrent".to_string(), "true".to_string()));
        }
        if r.async_ {
            attrs.push(("sequence-async".to_string(), "true".to_string()));
        }
        let sy = r.pts[0].1;
        let ey = r.pts.last().map(|p| p.1).unwrap_or(sy);
        if (r.inflight || r.async_) && (ey - sy).abs() > 1e-6 {
            let lo = sy.min(ey) + 1e-6;
            let hi = sy.max(ey) - 1e-6;
            if routes
                .iter()
                .any(|o| o.ei != r.ei && o.pts[0].1 > lo && o.pts[0].1 < hi)
            {
                attrs.push(("sequence-inflight-active".to_string(), "true".to_string()));
            }
        }
        if r.pts.iter().any(|&(_, y)| (y - r.pts[0].1).abs() > 1e-9) && r.kind != "self" {
            attrs.push(("sequence-slanted".to_string(), "true".to_string()));
        }
        if let Some((r0, r1)) = r.interval_rows {
            attrs.push(("sequence-start-row".to_string(), r0.to_string()));
            attrs.push(("sequence-end-row".to_string(), r1.to_string()));
            attrs.push(("sequence-interval-y0".to_string(), num(to_gv(r.pts[0]).1)));
            attrs.push(("sequence-interval-y1".to_string(), num(to_gv(r.pts[2]).1)));
        }
        if let Some((dx, dy)) = r.delete_at {
            let gv = to_gv((dx, dy));
            attrs.push(("sequence-delete-x".to_string(), num(gv.0)));
            attrs.push(("sequence-delete-y".to_string(), num(gv.1)));
            attrs.push(("sequence-marker-size".to_string(), num(DELETE_SIZE)));
        }
        // Optional activation span around a message.
        let activation = g.edges[r.ei]
            .attrs
            .get("sequence-activation")
            .map(crate::common::map_bool)
            .unwrap_or(false)
            || g.edges[r.ei]
                .attrs
                .get("sequence-span")
                .map(crate::common::map_bool)
                .unwrap_or(false);
        if activation {
            let start_lane = msgs
                .iter()
                .find(|m| m.ei == r.ei)
                .map(|m| m.src_lane)
                .unwrap_or(0);
            let x = centers.get(start_lane).copied().unwrap_or(0.0);
            let ys: Vec<f64> = r.pts.iter().map(|p| p.1).collect();
            let min_y = ys.iter().cloned().fold(f64::INFINITY, f64::min) - SPAN_PADDING;
            let max_y = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max) + SPAN_PADDING;
            let a = to_gv((x - SPAN_WIDTH / 2.0, max_y));
            let b = to_gv((x + SPAN_WIDTH / 2.0, min_y));
            attrs.push(("sequence-span-x0".to_string(), num(a.0.min(b.0))));
            attrs.push(("sequence-span-x1".to_string(), num(a.0.max(b.0))));
            attrs.push(("sequence-span-y0".to_string(), num(a.1.min(b.1))));
            attrs.push(("sequence-span-y1".to_string(), num(a.1.max(b.1))));
        }
        edge_attrs.push((r.ei, attrs));
    }

    let graph_attrs = vec![
        ("sequence-rows".to_string(), nrows.to_string()),
        ("sequence-layout-width".to_string(), num(width)),
        ("sequence-layout-height".to_string(), num(height)),
        (
            "sequence-bounds".to_string(),
            format!(
                "{} {} {} {}",
                num(content_min_x - mid_x / 1.0),
                num(mid_y - content_max_y),
                num(content_max_x - mid_x),
                num(mid_y - content_min_y)
            ),
        ),
    ];

    Ok(LayoutAttempt {
        pos_by_id,
        splines,
        edge_label_pos,
        edge_label_set,
        node_attrs,
        edge_attrs,
        graph_attrs,
        width,
    })
}

pub(crate) fn sequence2_solve(
    g: &mut Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let base_step = graph_f64(
        g,
        &["sequence-lane-step", "lane_step", "lane-step"],
        DEFAULT_LANE_STEP,
    )
    .max(0.0);
    let target_width = graph_f64(
        g,
        &[
            "sequence-width",
            "sequence2-width",
            "sequence-width-target",
            "max-width",
            "wrap-width",
        ],
        0.0,
    );
    let mut best = layout_attempt(g, tables, nlist, base_step, false)?;
    let mut best_step = base_step;
    if target_width > 0.0 && best.width > target_width + 1e-6 {
        for frac in [0.75, 0.5, 0.25, 0.0] {
            let att = layout_attempt(g, tables, nlist, base_step * frac, false)?;
            if att.width < best.width {
                best = att;
                best_step = base_step * frac;
            }
            if best.width <= target_width + 1e-6 {
                break;
            }
        }
        if best.width > target_width + 1e-6 {
            let att = layout_attempt(g, tables, nlist, best_step, true)?;
            if att.width < best.width {
                best = att;
            }
        }
        let exceeded = best.width > target_width + 1e-6;
        best.graph_attrs
            .push(("sequence-width-limited".to_string(), "true".to_string()));
        best.graph_attrs.push((
            "sequence-width-exceeded".to_string(),
            if exceeded { "true" } else { "false" }.to_string(),
        ));
    }

    if best.pos_by_id.len() != pos_by_id.len() {
        return Err(fail("sequence2 layout node table size mismatch"));
    }
    for (dst, src) in pos_by_id.iter_mut().zip(best.pos_by_id.iter()) {
        dst.clone_from(src);
    }
    for (id, attrs) in &best.node_attrs {
        if *id < g.iter_nodes().count() {
            let node = g.node_mut(*id);
            for (name, val) in attrs {
                node.attrs.set(name, val);
            }
        }
    }
    for (ei, attrs) in &best.edge_attrs {
        if let Some(edge) = g.edges.get_mut(*ei) {
            for (name, val) in attrs {
                edge.attrs.set(name, val);
            }
        }
    }
    for (name, val) in &best.graph_attrs {
        g.set_attr(&[], AttrCat::Graph, name, val);
    }
    crate::layout::supply_routes(SuppliedRoutes {
        splines: best.splines,
        edge_label_pos: best.edge_label_pos,
        edge_label_set: best.edge_label_set,
        edge_xlabel_pos: None,
        edge_xlabel_set: None,
        head_label_pos: None,
        head_label_set: None,
        tail_label_pos: None,
        tail_label_set: None,
        clusters: None,
        ..crate::layout::SuppliedRoutes::default()
    });
    Ok(())
}
