//! Mermaid sequence materialization (T-153/T-155 migration slice).
//!
//! This module owns the legacy sequenceDiagram geometry and direct DrawIR
//! emission extracted from `ir_lowering`; style colors come exclusively from
//! `DialectStyleResolver`.  The scene-layout migration replaces the internal
//! geometry incrementally without changing rendered bytes.

use crate::dialect::emit::ContentLayout;
use crate::dialect::style::{DialectStyleResolver, MermaidSequenceStyle};
use crate::dialect_profile::{
    DialectProfile, mermaid_browser_text_width, mermaid_calculate_text_width,
};
use crate::frontends::common::DrawBuilder;
use drawing_ir::path::PathSegment;
use drawing_ir::{Attr, Operation};
use std::collections::BTreeMap;

fn attr_str_opt<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn attr_dict<'a>(op: &'a Operation, key: &str) -> Option<&'a BTreeMap<String, Attr>> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

fn attr_dict_from<'a>(
    map: &'a BTreeMap<String, Attr>,
    key: &str,
) -> Option<&'a BTreeMap<String, Attr>> {
    match map.get(key) {
        Some(Attr::Dict(inner)) => Some(inner),
        _ => None,
    }
}

fn attr_str_opt_from<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn mermaid_emit_line(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    width: f64,
) {
    let segments = [
        PathSegment::new('M', vec![x1, y1]),
        PathSegment::new('L', vec![x2, y2]),
    ];
    let _ = builder.path_styled(id, &segments, stroke, width, &[]);
}

fn mermaid_emit_rect(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
) {
    let _ = builder.shape_typed_styled(
        id,
        "rect",
        x,
        y,
        width,
        height,
        fill,
        stroke,
        stroke_width,
        &[],
    );
}

fn mermaid_emit_round_rect(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
    radius: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("rect"));
    geometry.insert("x".to_string(), Attr::float(x));
    geometry.insert("y".to_string(), Attr::float(y));
    geometry.insert("width".to_string(), Attr::float(width));
    geometry.insert("height".to_string(), Attr::float(height));
    geometry.insert("rx".to_string(), Attr::float(radius));
    geometry.insert("ry".to_string(), Attr::float(radius));
    builder.shape_geometry_styled(id, geometry, fill, stroke, stroke_width, &[]);
}

fn mermaid_emit_styled_path(
    builder: &mut DrawBuilder,
    id: String,
    segments: &[PathSegment],
    fill: Option<&str>,
    stroke: &str,
    width: f64,
    dash: Option<&str>,
) {
    let mut op = Operation::new("draw.path")
        .with_attr("id", Attr::str(id))
        .with_attr("d", drawing_ir::path::encode(segments));
    if let Some(fill) = fill {
        op = op.with_attr(
            "fill",
            Attr::dict([("kind", Attr::str("solid")), ("color", Attr::str(fill))]),
        );
    }
    let mut stroke_map = BTreeMap::new();
    stroke_map.insert("color".to_string(), Attr::str(stroke));
    stroke_map.insert("width".to_string(), Attr::float(width));
    if let Some(dash) = dash {
        stroke_map.insert("dash".to_string(), Attr::str(dash));
    }
    op = op.with_attr("stroke", Attr::Dict(stroke_map));
    op.span = None;
    builder.push(op, "draw.path");
}

fn mermaid_sequence_text_height(text: &str) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let descender = text
        .chars()
        .any(|c| matches!(c, 'g' | 'j' | 'p' | 'q' | 'y' | 'Q'));
    if descender { 18.0 } else { 17.0 }
}

fn mermaid_sequence_participant_width(_label: &str) -> f64 {
    150.0
}

fn mermaid_sequence_marker_end(style: &MermaidSequenceStyle) -> Attr {
    Attr::dict([(
        "end",
        Attr::dict([
            ("width", Attr::float(12.0)),
            ("height", Attr::float(12.0)),
            ("ref_x", Attr::float(7.9)),
            ("ref_y", Attr::float(5.0)),
            ("orient", Attr::str("auto-start-reverse")),
            ("marker_units", Attr::str("userSpaceOnUse")),
            (
                "body",
                Attr::str(format!(
                    "<path d=\"M -1 0 L 10 5 L 0 10 z\" fill=\"{}\" stroke=\"{}\" />",
                    style.signal, style.signal
                )),
            ),
        ]),
    )])
}

fn mermaid_sequence_number_marker(style: &MermaidSequenceStyle) -> Attr {
    Attr::dict([(
        "start",
        Attr::dict([
            ("width", Attr::float(60.0)),
            ("height", Attr::float(40.0)),
            ("ref_x", Attr::float(15.0)),
            ("ref_y", Attr::float(15.0)),
            ("orient", Attr::str("auto")),
            ("marker_units", Attr::str("strokeWidth")),
            ("shape", Attr::str("circle")),
            ("cx", Attr::float(15.0)),
            ("cy", Attr::float(15.0)),
            ("r", Attr::float(6.0)),
            ("fill", Attr::str(style.signal)),
        ]),
    )])
}

pub(crate) fn materialize(ops: &[&Operation], builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let style = DialectStyleResolver::new(DialectProfile::Mermaid).mermaid_sequence_style();
    let document = ops
        .iter()
        .find(|op| op.name == "diagram.document")
        .copied()?;
    if attr_str_opt(document, "name") != Some("sequenceDiagram") {
        return None;
    }
    let mut fragment_defs: Vec<(String, String, Vec<String>)> = Vec::new();
    for op in ops
        .iter()
        .copied()
        .filter(|op| op.name == "diagram.cluster")
    {
        if attr_str_opt(op, "cluster_kind") != Some("combined_fragment") {
            return None;
        }
        let cluster_id = attr_dict(op, "mermaid")
            .and_then(|mermaid| attr_str_opt_from(mermaid, "id"))
            .or_else(|| attr_str_opt(op, "id"))
            .map(|id| id.strip_prefix("cluster:").unwrap_or(id))
            .map(str::to_string)?;
        let fragment = attr_dict(op, "fragment")?;
        let kind = attr_str_opt_from(fragment, "kind")?.to_string();
        let guards = match fragment.get("guards") {
            Some(Attr::Array(items)) => items
                .iter()
                .filter_map(|item| match item {
                    Attr::Str(text) => Some(text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        fragment_defs.push((cluster_id, kind, guards));
    }
    let autonumber = attr_dict(document, "metadata")
        .is_some_and(|meta| matches!(meta.get("autonumber"), Some(Attr::Bool(true))))
        || ops
            .iter()
            .find(|op| op.name == "mermaid.source")
            .and_then(|op| attr_dict(op, "source"))
            .and_then(|map| attr_dict_from(map, "metadata"))
            .is_some_and(|meta| matches!(meta.get("autonumber"), Some(Attr::Bool(true))));

    let mut node_id_by_value: BTreeMap<u32, String> = BTreeMap::new();
    for op in ops.iter().copied().filter(|op| op.name == "diagram.node") {
        if let (Some(id), Some((value, _))) = (attr_str_opt(op, "id"), op.results.first()) {
            node_id_by_value.insert(*value, id.to_string());
        }
    }

    struct SeqNote {
        node_id: String,
        text: String,
        position: String,
        target_ids: Vec<String>,
        line: u32,
        col: u32,
        x: f64,
        top: f64,
        width: f64,
        height: f64,
    }

    let mut notes: Vec<SeqNote> = Vec::new();
    for op in ops.iter().copied().filter(|op| op.name == "mermaid.note") {
        let note = attr_dict(op, "note")?;
        let node_id = op
            .operands
            .first()
            .and_then(|value| node_id_by_value.get(value))?
            .clone();
        let target_ids: Vec<String> = op
            .operands
            .iter()
            .skip(1)
            .filter_map(|value| node_id_by_value.get(value).cloned())
            .collect();
        if target_ids.is_empty() {
            return None;
        }
        let (line, col) = op
            .span
            .as_ref()
            .map(|span| (span.line, span.column))
            .unwrap_or((0, 0));
        notes.push(SeqNote {
            node_id,
            text: attr_str_opt_from(note, "text").unwrap_or("").to_string(),
            position: attr_str_opt_from(note, "position")
                .unwrap_or("over")
                .to_string(),
            target_ids,
            line,
            col,
            x: 0.0,
            top: 0.0,
            width: 0.0,
            height: 0.0,
        });
    }
    if notes.iter().any(|note| note.text.contains('\n')) {
        return None;
    }

    let mut participant_ids: Vec<String> = Vec::new();
    let mut participant_labels: Vec<String> = Vec::new();
    let mut participant_node_ids: Vec<String> = Vec::new();
    let mut raw_activations: Vec<(usize, usize, String, bool)> = Vec::new();
    for op in ops.iter().copied().filter(|op| op.name == "diagram.node") {
        let is_note = notes
            .iter()
            .any(|note| note.node_id == attr_str_opt(op, "id").unwrap_or(""));
        if is_note {
            continue;
        }
        let seq = attr_dict(op, "sequence")?;
        if attr_str_opt_from(seq, "kind") != Some("participant") {
            return None;
        }
        if attr_str_opt_from(seq, "participant") != Some("lifeline") {
            return None;
        }
        if let Some(Attr::Array(events)) = seq.get("activation") {
            for (order, event) in events.iter().enumerate() {
                let Attr::Dict(event) = event else {
                    return None;
                };
                let index = match event.get("index") {
                    Some(Attr::Int(value)) if *value >= 0 => *value as usize,
                    Some(Attr::Float(value)) if *value >= 0.0 => *value as usize,
                    _ => return None,
                };
                let action = attr_str_opt_from(event, "action")?;
                let participant = attr_str_opt(op, "id").unwrap_or("").to_string();
                raw_activations.push((index, order, participant, action == "activate"));
            }
        }
        if let Some(body) = attr_dict(op, "body") {
            for flag in ["created", "destroyed"] {
                if matches!(body.get(flag), Some(Attr::Bool(true))) {
                    return None;
                }
            }
        }
        let mermaid = attr_dict(op, "mermaid");
        let id = mermaid
            .and_then(|map| attr_str_opt_from(map, "id"))
            .or_else(|| attr_str_opt(op, "id"))?;
        let label = attr_str_opt(op, "label").unwrap_or(id);
        if label.contains('\n') {
            return None;
        }
        participant_ids.push(id.to_string());
        participant_labels.push(label.to_string());
        participant_node_ids.push(attr_str_opt(op, "id").unwrap_or("").to_string());
    }
    if participant_ids.is_empty() {
        return None;
    }
    let participant_count = ops
        .iter()
        .filter(|op| op.name == "diagram.node")
        .filter(|op| {
            let id = attr_str_opt(op, "id").unwrap_or("");
            !notes.iter().any(|note| note.node_id == id)
        })
        .count();
    if participant_ids.len() != participant_count {
        return None;
    }

    struct SeqMessage {
        from: usize,
        to: usize,
        label: String,
        reply: bool,
        fragment: Option<String>,
        fragment_section: usize,
        line: u32,
        col: u32,
        line_y: f64,
    }
    let mut messages: Vec<SeqMessage> = Vec::new();
    for op in ops.iter().copied().filter(|op| op.name == "diagram.edge") {
        if let Some(body) = attr_dict(op, "body") {
            for flag in [
                "mermaid_activation",
                "mermaid_source_circle",
                "mermaid_target_circle",
            ] {
                if body.contains_key(flag) {
                    return None;
                }
            }
        }
        let seq = attr_dict(op, "sequence")?;
        let kind = attr_str_opt_from(seq, "kind")?;
        if kind != "message" && kind != "reply" {
            return None;
        }
        if seq.contains_key("destroy") {
            return None;
        }
        let mermaid = attr_dict(op, "mermaid")?;
        let arrow = attr_str_opt_from(mermaid, "arrow").unwrap_or("");
        if arrow.contains(')') || arrow.contains('x') || arrow.contains('(') {
            return None;
        }
        let from_id = attr_str_opt_from(mermaid, "from")?;
        let to_id = attr_str_opt_from(mermaid, "to")?;
        let from = participant_ids.iter().position(|id| id == from_id)?;
        let to = participant_ids.iter().position(|id| id == to_id)?;
        let label = attr_str_opt(op, "label").unwrap_or("").to_string();
        if label.contains('\n') {
            return None;
        }
        let (line, col) = op
            .span
            .as_ref()
            .map(|span| (span.line, span.column))
            .unwrap_or((0, 0));
        let fragment_section = mermaid
            .get("metadata")
            .and_then(|value| match value {
                Attr::Dict(meta) => meta.get("fragment_section"),
                _ => None,
            })
            .and_then(|value| match value {
                Attr::Int(section) if *section >= 0 => Some(*section as usize),
                Attr::Float(section) if *section >= 0.0 => Some(*section as usize),
                _ => None,
            })
            .unwrap_or(0);
        messages.push(SeqMessage {
            from,
            to,
            label,
            reply: kind == "reply",
            fragment: attr_str_opt(op, "fragment_id").map(str::to_string),
            fragment_section,
            line,
            col,
            line_y: 0.0,
        });
    }

    let count = participant_ids.len();
    let widths: Vec<f64> = participant_labels
        .iter()
        .map(|label| mermaid_sequence_participant_width(label))
        .collect();
    let mut max_message_width = vec![0.0f64; count];
    for msg in &messages {
        let width = if msg.label.is_empty() {
            0.0
        } else {
            mermaid_calculate_text_width(&msg.label, 16.0) + 2.0 * 10.0
        };
        if msg.to == msg.from + 1 {
            max_message_width[msg.from] = max_message_width[msg.from].max(width);
        } else if msg.from == msg.to + 1 {
            max_message_width[msg.to] = max_message_width[msg.to].max(width);
        }
    }
    let note_width = |text: &str| mermaid_browser_text_width(text, 16.0) + 2.0 * 10.0;
    for note in &notes {
        let first = participant_node_ids
            .iter()
            .position(|id| id == note.target_ids.first().unwrap())?;
        let last = participant_node_ids
            .iter()
            .position(|id| id == note.target_ids.last().unwrap())?;
        let width = note_width(&note.text);
        match note.position.as_str() {
            "right" => {
                if last + 1 >= count {
                    continue;
                }
                max_message_width[first] = max_message_width[first].max(width);
            }
            "left" => {
                if first == 0 {
                    continue;
                }
                max_message_width[first - 1] = max_message_width[first - 1].max(width);
            }
            _ => {
                let actor = last;
                if actor > 0 {
                    max_message_width[actor - 1] = max_message_width[actor - 1].max(width / 2.0);
                }
                if actor + 1 < count {
                    max_message_width[first] = max_message_width[first].max(width / 2.0);
                }
            }
        }
    }
    let mut margins = vec![50.0f64; count];
    for i in 0..count {
        let message_width = max_message_width[i];
        if message_width <= 0.0 {
            continue;
        }
        let next_width = widths.get(i + 1).copied();
        let computed = match next_width {
            Some(next_width) => message_width + 50.0 - widths[i] / 2.0 - next_width / 2.0,
            None => message_width + 50.0 - widths[i] / 2.0,
        };
        margins[i] = computed.max(50.0);
    }
    let mut xs = Vec::with_capacity(count);
    let mut prev_width = 0.0f64;
    let mut prev_margin = 0.0f64;
    for i in 0..count {
        xs.push(prev_width + prev_margin);
        prev_width += widths[i] + prev_margin;
        prev_margin = margins[i];
    }
    let actor_height = 65.0f64;
    let centers: Vec<f64> = xs.iter().zip(&widths).map(|(x, w)| x + w / 2.0).collect();
    let mut content_min_x = 0.0f64;
    let mut content_max_x = xs
        .iter()
        .zip(&widths)
        .map(|(x, w)| x + w)
        .fold(0.0f64, f64::max);

    for note in &mut notes {
        let first = participant_node_ids
            .iter()
            .position(|id| id == note.target_ids.first().unwrap())?;
        let last = participant_node_ids
            .iter()
            .position(|id| id == note.target_ids.last().unwrap())?;
        let text_width = mermaid_browser_text_width(&note.text, 16.0);
        note.height = mermaid_sequence_text_height(&note.text) + 2.0 * 10.0;
        match note.position.as_str() {
            "right" => {
                note.width = widths[first].max(text_width + 2.0 * 10.0);
                note.x = xs[first] + (widths[first] + 50.0) / 2.0;
            }
            "left" => {
                note.width = widths[first].max(text_width + 2.0 * 10.0);
                note.x = xs[first] - note.width + (widths[first] - 50.0) / 2.0;
            }
            _ if first == last => {
                note.width = widths[first].max(150.0).max(text_width + 2.0 * 10.0);
                note.x = xs[first] + (widths[first] - note.width) / 2.0;
            }
            _ => {
                let from_center = centers[first];
                let to_center = centers[last];
                note.width = (from_center - to_center).abs() + 50.0;
                note.x = from_center.min(to_center) - 25.0;
            }
        }
        content_min_x = content_min_x.min(note.x);
        content_max_x = content_max_x.max(note.x + note.width);
    }

    let diagram_margin_x = 50.0f64;
    let diagram_margin_y = 10.0f64;
    let dx = diagram_margin_x - content_min_x;
    let dy = diagram_margin_y;
    let width = content_max_x - content_min_x + 2.0 * diagram_margin_x;

    struct RawFragment {
        id: String,
        kind: String,
        guards: Vec<String>,
        sections: Vec<Vec<usize>>,
    }
    let mut fragments: Vec<RawFragment> = fragment_defs
        .into_iter()
        .map(|(id, kind, guards)| RawFragment {
            id,
            sections: vec![Vec::new(); guards.len().max(1)],
            kind,
            guards,
        })
        .collect();
    for (message_index, msg) in messages.iter().enumerate() {
        if let Some(fragment_id) = &msg.fragment {
            let index = fragments
                .iter()
                .position(|fragment| &fragment.id == fragment_id)?;
            let section = msg.fragment_section;
            let sec = fragments[index].sections.get_mut(section)?;
            sec.push(message_index);
        }
    }
    let mut extra_before = vec![0.0f64; messages.len()];
    let mut trailing_frame_pad = 0.0f64;
    let mut fragment_last_messages = vec![false; messages.len()];
    for fragment in &fragments {
        let mut all_indices: Vec<usize> = fragment.sections.iter().flatten().copied().collect();
        all_indices.sort_unstable();
        let last = *all_indices.last()?;
        for section in &fragment.sections {
            if let Some(start) = section.first().copied() {
                extra_before[start] += 45.0;
            }
        }
        fragment_last_messages[last] = true;
        if last + 1 < messages.len() {
            extra_before[last + 1] += 10.0;
        } else {
            trailing_frame_pad += 10.0;
        }
    }

    let mut events: Vec<(u32, u32, bool, usize)> = Vec::with_capacity(messages.len() + notes.len());
    for (index, msg) in messages.iter().enumerate() {
        events.push((msg.line, msg.col, false, index));
    }
    for (index, note) in notes.iter().enumerate() {
        events.push((note.line, note.col, true, index));
    }
    events.sort_by_key(|(line, col, is_note, index)| (*line, *col, *is_note, *index));

    let mut vertical_pos = actor_height;
    for (_, _, is_note, index) in &events {
        if *is_note {
            let note = &mut notes[*index];
            let height = mermaid_sequence_text_height(&note.text);
            note.top = vertical_pos + 10.0;
            vertical_pos = note.top + height + 2.0 * 10.0;
        } else {
            let msg = &mut messages[*index];
            let height = mermaid_sequence_text_height(&msg.label);
            vertical_pos += 10.0 + 2.0 * height + extra_before[*index];
            msg.line_y = vertical_pos;
            if msg.from == msg.to {
                vertical_pos += 30.0;
            }
        }
    }
    let mut activation_events: Vec<(usize, usize, usize, bool)> = raw_activations
        .into_iter()
        .map(|(index, order, participant, activate)| {
            let pid = participant_node_ids
                .iter()
                .position(|node_id| node_id == &participant)?;
            Some((index, order, pid, activate))
        })
        .collect::<Option<Vec<_>>>()?;
    activation_events.sort_by_key(|(index, order, _, _)| (*index, *order));
    let mut activation_stacks: Vec<Vec<(f64, usize)>> = vec![Vec::new(); count];
    let mut activations: Vec<(usize, f64, f64, f64, usize)> = Vec::new();
    let mut active = vec![false; count];
    let mut message_activity = vec![(false, false); messages.len()];
    let mut event_cursor = 0usize;
    for (message_index, msg) in messages.iter().enumerate() {
        let message_y = msg.line_y;
        let source_active = active[msg.from];
        let target_active = active[msg.to];
        message_activity[message_index] = (source_active, target_active);
        while event_cursor < activation_events.len()
            && activation_events[event_cursor].0 == message_index
        {
            let (_, _, pid, activate) = activation_events[event_cursor];
            event_cursor += 1;
            if activate {
                let top = message_y + if source_active { 2.0 } else { 0.0 };
                let depth = activation_stacks[pid].len();
                activation_stacks[pid].push((top, depth));
                active[pid] = true;
            } else if let Some((start_y, depth)) = activation_stacks[pid].pop() {
                let end_y = if fragment_last_messages[message_index] {
                    message_y + 10.0
                } else {
                    message_y
                };
                let height = (end_y - start_y).max(1.0);
                activations.push((pid, start_y, height, depth as f64, message_index));
                active[pid] = !activation_stacks[pid].is_empty();
            }
        }
    }
    for (pid, stack) in activation_stacks.iter().enumerate() {
        for (start_y, depth) in stack {
            let end_y = messages.last().map(|msg| msg.line_y).unwrap_or(*start_y);
            activations.push((pid, *start_y, (end_y - *start_y).max(1.0), *depth as f64, 0));
        }
    }
    vertical_pos += trailing_frame_pad;
    let bottom_actor_y = vertical_pos + 2.0 * 10.0;
    let box_height = vertical_pos + 2.0 * 10.0 + actor_height + 10.0;
    let height = box_height + 11.0;

    struct FragmentLayout {
        kind: String,
        guards: Vec<String>,
        dividers: Vec<f64>,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }
    let mut fragment_layouts: Vec<FragmentLayout> = Vec::new();
    for fragment in &fragments {
        let sections: Vec<(usize, usize)> = fragment
            .sections
            .iter()
            .filter_map(|section| Some((*section.first()?, *section.last()?)))
            .collect();
        if sections.is_empty() {
            continue;
        }
        let first = sections.first()?.0;
        let last = sections.last()?.1;
        let first_height = mermaid_sequence_text_height(&messages[first].label);
        let y = messages[first].line_y - 45.0 - 2.0 * first_height;
        let bottom = messages[last].line_y + 10.0;
        let mut min_center = f64::INFINITY;
        let mut max_center = f64::NEG_INFINITY;
        for section in &fragment.sections {
            for message_index in section {
                let msg = &messages[*message_index];
                min_center = min_center.min(centers[msg.from]).min(centers[msg.to]);
                max_center = max_center.max(centers[msg.from]).max(centers[msg.to]);
            }
        }
        if !min_center.is_finite() || !max_center.is_finite() {
            return None;
        }
        let mut dividers = Vec::new();
        for pair in sections.windows(2) {
            let prev_last = pair[0].1;
            dividers.push(messages[prev_last].line_y + 15.0);
        }
        fragment_layouts.push(FragmentLayout {
            kind: fragment.kind.clone(),
            guards: fragment.guards.clone(),
            dividers,
            x: min_center - 11.0,
            y,
            width: (max_center - min_center)
                + 11.0
                + if fragment.kind == "alt" { 15.0 } else { 11.0 },
            height: bottom - y,
        });
    }

    for i in 0..count {
        let x = xs[i] + dx;
        let y = dy;
        mermaid_emit_round_rect(
            builder,
            format!("seq-actor-top-{i}"),
            x,
            y,
            widths[i],
            actor_height,
            style.actor_fill,
            style.actor_border,
            1.0,
            3.0,
        );
        let _ = builder.text_styled(
            format!("seq-actor-top-label-{i}"),
            centers[i] + dx,
            y + actor_height / 2.0,
            &[participant_labels[i].clone()],
            "middle",
            16.0,
            style.actor_text,
            Some("trebuchet ms"),
            false,
        );
        mermaid_emit_line(
            builder,
            format!("seq-actor-line-{i}"),
            centers[i] + dx,
            dy + actor_height,
            centers[i] + dx,
            dy + bottom_actor_y,
            style.actor_border,
            2.0,
        );
        let bottom_y = dy + bottom_actor_y;
        mermaid_emit_round_rect(
            builder,
            format!("seq-actor-bottom-{i}"),
            x,
            bottom_y,
            widths[i],
            actor_height,
            style.actor_fill,
            style.actor_border,
            1.0,
            3.0,
        );
        let _ = builder.text_styled(
            format!("seq-actor-bottom-label-{i}"),
            centers[i] + dx,
            bottom_y + actor_height / 2.0,
            &[participant_labels[i].clone()],
            "middle",
            16.0,
            style.actor_text,
            Some("trebuchet ms"),
            false,
        );
    }

    let activation_width = 10.0f64;
    let activation_offset = 6.0f64;
    for (index, (pid, start_y, height, depth, _)) in activations.iter().enumerate() {
        let x = centers[*pid] - activation_width / 2.0 + depth * activation_offset + dx;
        let y = dy + *start_y;
        mermaid_emit_rect(
            builder,
            format!("seq-activation-{index}"),
            x,
            y,
            activation_width,
            *height,
            style.activation_fill,
            style.activation_border,
            1.0,
        );
    }

    for (index, frame) in fragment_layouts.iter().enumerate() {
        let x = frame.x + dx;
        let y = frame.y + dy;
        let right = x + frame.width;
        let bottom = y + frame.height;
        let line = |builder: &mut DrawBuilder,
                    id: String,
                    x1: f64,
                    y1: f64,
                    x2: f64,
                    y2: f64,
                    dash: Option<&str>| {
            let segments = [
                PathSegment::new('M', vec![x1, y1]),
                PathSegment::new('L', vec![x2, y2]),
            ];
            mermaid_emit_styled_path(builder, id, &segments, None, style.actor_border, 2.0, dash);
        };
        line(
            builder,
            format!("seq-frame-{index}-top"),
            x,
            y,
            right,
            y,
            Some("2, 2"),
        );
        line(
            builder,
            format!("seq-frame-{index}-right"),
            right,
            y,
            right,
            bottom,
            Some("2, 2"),
        );
        line(
            builder,
            format!("seq-frame-{index}-bottom"),
            x,
            bottom,
            right,
            bottom,
            Some("2, 2"),
        );
        line(
            builder,
            format!("seq-frame-{index}-left"),
            x,
            y,
            x,
            bottom,
            Some("2, 2"),
        );
        for (divider_index, divider_y) in frame.dividers.iter().enumerate() {
            let divider_y = y + (*divider_y - frame.y);
            line(
                builder,
                format!("seq-frame-{index}-divider-{divider_index}"),
                x,
                divider_y,
                right,
                divider_y,
                Some("3, 3"),
            );
        }
        let label_box = [
            PathSegment::new('M', vec![x, y]),
            PathSegment::new('L', vec![x + 50.0, y]),
            PathSegment::new('L', vec![x + 50.0, y + 13.0]),
            PathSegment::new('L', vec![x + 41.6, y + 20.0]),
            PathSegment::new('L', vec![x, y + 20.0]),
            PathSegment::new('Z', Vec::new()),
        ];
        mermaid_emit_styled_path(
            builder,
            format!("seq-frame-{index}-label-box"),
            &label_box,
            Some(style.actor_fill),
            style.actor_border,
            1.0,
            None,
        );
        let _ = builder.text_styled(
            format!("seq-frame-{index}-kind"),
            x + 25.0,
            y + 13.0,
            std::slice::from_ref(&frame.kind),
            "middle",
            16.0,
            style.note_text,
            Some("trebuchet ms"),
            false,
        );
        let center_x = x + frame.width / 2.0;
        for (section_index, guard) in frame.guards.iter().enumerate() {
            let guard_x = if section_index == 0 {
                center_x + 25.0
            } else {
                center_x
            };
            let guard_y = if section_index == 0 {
                y + 18.0
            } else {
                y + (frame
                    .dividers
                    .get(section_index - 1)
                    .copied()
                    .unwrap_or(frame.y + 15.0)
                    - frame.y)
                    + 18.0
            };
            let _ = builder.text_styled(
                format!("seq-frame-{index}-guard-{section_index}"),
                guard_x,
                guard_y,
                &[format!("[{guard}]")],
                "middle",
                16.0,
                style.note_text,
                Some("trebuchet ms"),
                false,
            );
        }
    }

    for (index, note) in notes.iter().enumerate() {
        let x = note.x + dx;
        let y = note.top + dy;
        mermaid_emit_rect(
            builder,
            format!("seq-note-{index}"),
            x,
            y,
            note.width,
            note.height,
            style.note_fill,
            style.note_stroke,
            1.0,
        );
        let _ = builder.text_styled(
            format!("seq-note-label-{index}"),
            x + note.width / 2.0,
            y + 21.0,
            std::slice::from_ref(&note.text),
            "middle",
            16.0,
            style.note_text,
            Some("trebuchet ms"),
            false,
        );
    }

    for (index, msg) in messages.iter().enumerate() {
        let from_center = centers[msg.from];
        let to_center = centers[msg.to];
        let is_self = msg.from == msg.to;
        let dir = if to_center >= from_center { 1.0 } else { -1.0 };
        let y = dy + msg.line_y;
        let (x1, _x2, segments, label_x) = if is_self {
            let cx = from_center + dx;
            let x1 = cx + 1.0;
            let segments = [
                PathSegment::new('M', vec![x1, y]),
                PathSegment::new(
                    'C',
                    vec![cx + 61.0, y - 10.0, cx + 61.0, y + 30.0, cx + 1.0, y + 20.0],
                ),
            ];
            (x1, x1, segments, cx + 1.0)
        } else {
            let (source_active, target_active) = message_activity[index];
            let x1 = from_center + dir * if source_active { 5.0 } else { 1.0 } + dx;
            let x2 = to_center - dir * if target_active { 8.0 } else { 4.0 } + dx;
            (
                x1,
                x2,
                [
                    PathSegment::new('M', vec![x1, y]),
                    PathSegment::new('L', vec![x2, y]),
                ],
                ((x1 + x2) / 2.0).round(),
            )
        };
        let mut stroke_map = BTreeMap::new();
        stroke_map.insert("color".to_string(), Attr::str(style.signal));
        stroke_map.insert("width".to_string(), Attr::float(1.5));
        if msg.reply {
            stroke_map.insert("dash".to_string(), Attr::str("3, 3"));
        }
        let mut op = Operation::new("draw.path")
            .with_attr("id", Attr::str(format!("seq-message-{index}")))
            .with_attr("d", drawing_ir::path::encode(&segments))
            .with_attr("stroke", Attr::Dict(stroke_map))
            .with_attr("markers", mermaid_sequence_marker_end(&style));
        op.span = None;
        builder.push(op, "draw.path");
        if autonumber {
            let marker_segments = [
                PathSegment::new('M', vec![x1, y]),
                PathSegment::new('L', vec![x1, y]),
            ];
            let mut marker_stroke = BTreeMap::new();
            marker_stroke.insert("color".to_string(), Attr::str("none"));
            marker_stroke.insert("width".to_string(), Attr::float(2.0));
            let mut marker_op = Operation::new("draw.path")
                .with_attr("id", Attr::str(format!("seq-number-marker-{index}")))
                .with_attr("d", drawing_ir::path::encode(&marker_segments))
                .with_attr("stroke", Attr::Dict(marker_stroke))
                .with_attr("markers", mermaid_sequence_number_marker(&style));
            marker_op.span = None;
            builder.push(marker_op, "draw.path");
            let _ = builder.text_styled(
                format!("seq-number-{index}"),
                x1,
                y + 4.0,
                &[format!("{}", index + 1)],
                "middle",
                12.0,
                style.number,
                Some("sans-serif"),
                false,
            );
        }
        if !msg.label.is_empty() {
            let text_x = label_x;
            let _ = builder.text_styled(
                format!("seq-message-label-{index}"),
                text_x,
                y - 29.0 + 16.0,
                std::slice::from_ref(&msg.label),
                "middle",
                16.0,
                style.actor_text,
                Some("trebuchet ms"),
                false,
            );
        }
    }

    Some(ContentLayout {
        width,
        height,
        exact_canvas: Some((width, height)),
        view_box: None,
        suppress_background: false,
    })
}
