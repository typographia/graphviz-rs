//! PlantUML activity diagram materializer (T-154 family split).

use super::*;

enum ActivityBody {
    Text(Vec<String>),
    Table {
        leading_blank: usize,
        rows: Vec<Vec<String>>,
        col_widths: Vec<f64>,
        row_heights: Vec<f64>,
        table_width: f64,
        table_height: f64,
    },
}

fn activity_skinparams(ops: &[&Operation]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for op in ops {
        if op.name != "diagram.document" {
            continue;
        }
        let Some(metadata) = op_dict(op, "metadata") else {
            continue;
        };
        let Some(Attr::Dict(skinparams)) = metadata.get("skinparams") else {
            continue;
        };
        for (key, value) in skinparams {
            if let Attr::Str(value) = value {
                out.insert(key.to_ascii_lowercase(), value.clone());
            }
        }
    }
    out
}

fn activity_sprite_line(line: &str) -> Option<(String, f64, f64)> {
    let trimmed = line.trim();
    if !trimmed.starts_with("<$") || !trimmed.ends_with('>') {
        return None;
    }
    let inner = &trimmed[2..trimmed.len() - 1];
    let name = inner.split(',').next().unwrap_or(inner).trim();
    if name.is_empty() {
        return None;
    }
    let (_, vb_w, vb_h) = crate::dialect::plantuml::sprite::active_sprite_dimensions(name)?;
    Some((name.to_string(), vb_w, vb_h))
}

pub(crate) fn split_activity_cell_lines(cell: &str) -> Vec<String> {
    let normalized = cell
        .replace("%newline()", "\n")
        .replace("%chr(10)", "\n")
        .replace("%n()", "\n");
    normalized
        .split('\n')
        .flat_map(|part| part.split("\\n"))
        .map(str::to_string)
        .collect()
}

fn parse_activity_table(lines: &[String]) -> Option<(usize, Vec<Vec<String>>)> {
    let leading_blank = lines.iter().take_while(|l| l.trim().is_empty()).count();
    let table_lines = &lines[leading_blank..];
    if table_lines.is_empty() {
        return None;
    }
    if leading_blank == 0 && lines.iter().any(|l| l.trim().is_empty()) {
        return None;
    }
    let mut rows = Vec::new();
    for line in table_lines {
        let trimmed = line.trim();
        if trimmed.len() < 2 || !trimmed.starts_with('|') || !trimmed.ends_with('|') {
            return None;
        }
        let inner = &trimmed[1..trimmed.len() - 1];
        let cells: Vec<String> = inner.split('|').map(str::to_string).collect();
        rows.push(cells);
    }
    Some((leading_blank, rows))
}

pub(crate) fn materialize_activity_actions(
    ops: &[&Operation],
    nodes: &[&Operation],
    edge_count: usize,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if nodes.is_empty() {
        return None;
    }
    let skinparams = activity_skinparams(ops);
    let _sprite_guard = crate::dialect::plantuml::sprite::activate_sprites(&skinparams);
    let line_height = metrics
        .inner()
        .measure_with_family("", "SansSerif", 12.0, false, false)
        .height;
    let ascent = font_ascent(metrics, "SansSerif", 12.0, false, false);
    let mut bodies: Vec<ActivityBody> = Vec::new();
    for op in nodes {
        let activity = op_dict(op, "activity")?;
        if dict_str(activity, "kind") != Some("action") {
            return None;
        }
        let label = op_str(op, "label").unwrap_or("");
        let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
        if let Some((leading_blank, rows)) = parse_activity_table(&lines) {
            let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
            if cols == 0 {
                return None;
            }
            let mut col_widths = vec![0.0f64; cols];
            let mut row_heights = Vec::with_capacity(rows.len());
            for row in &rows {
                let mut row_lines = 1usize;
                for (ci, cell) in row.iter().enumerate() {
                    let cell_lines = split_activity_cell_lines(cell);
                    for line in &cell_lines {
                        let raw_width = text_width(metrics, line, "SansSerif", 12.0, false, false);
                        if raw_width > col_widths[ci] {
                            col_widths[ci] = raw_width;
                        }
                    }
                    if cell_lines.len() > row_lines {
                        row_lines = cell_lines.len();
                    }
                }
                row_heights.push(row_lines as f64 * line_height);
            }
            let table_width: f64 = col_widths.iter().sum();
            let table_height: f64 = row_heights.iter().sum();
            bodies.push(ActivityBody::Table {
                leading_blank,
                rows,
                col_widths,
                row_heights,
                table_width,
                table_height,
            });
        } else {
            bodies.push(ActivityBody::Text(lines));
        }
    }
    if edge_count != nodes.len().saturating_sub(1) {
        return None;
    }
    let mut widths: Vec<f64> = Vec::new();
    let mut heights: Vec<f64> = Vec::new();
    for body in &bodies {
        match body {
            ActivityBody::Text(lines) => {
                let sprite_scale = 12.0 / 13.0;
                let mut max_width = 0.0f64;
                let mut content_height = 0.0f64;
                for line in lines {
                    if let Some((_, vb_w, vb_h)) = activity_sprite_line(line) {
                        max_width = max_width.max(vb_w * sprite_scale);
                        content_height += vb_h * sprite_scale;
                    } else {
                        max_width = max_width.max(text_width(
                            metrics,
                            line,
                            "SansSerif",
                            12.0,
                            false,
                            false,
                        ));
                        content_height += line_height;
                    }
                }
                widths.push(max_width + 20.0);
                heights.push(content_height.max(line_height) + 20.0);
            }
            ActivityBody::Table {
                leading_blank,
                table_width,
                table_height,
                ..
            } => {
                widths.push(*table_width + 20.0);
                heights.push(*leading_blank as f64 * line_height + *table_height + 24.0);
            }
        }
    }
    let max_width = widths.iter().copied().fold(0.0f64, f64::max);
    let mut title_offset_y = 0.0f64;
    let title = ops
        .iter()
        .find(|op| op.name == "plantuml.metadata")
        .and_then(|op| op_dict(op, "metadata"))
        .and_then(|metadata| dict_str(metadata, "title"))
        .map(str::to_string);
    if let Some(title) = title {
        let lines: Vec<String> = title.split('\n').map(str::to_string).collect();
        let mut text_w = 0.0f64;
        let mut line_h = 0.0f64;
        for line in &lines {
            let measured = metrics.inner().measure_with_family(line, "SansSerif", 14.0, true, false);
            text_w = text_w.max(measured.width);
            line_h = measured.height;
        }
        let text_h = line_h * lines.len().max(1) as f64;
        let title_dim_w = text_w + 21.0;
        let title_dim_h = text_h + 21.0;
        title_offset_y = title_dim_h;
        let body_w = max_width + 21.0;
        let after_title_w = body_w.max(title_dim_w);
        let title_x = ((after_title_w - 1.0 - title_dim_w) / 2.0).max(0.0) + 10.0;
        let ascent14 = font_ascent(metrics, "SansSerif", 14.0, true, false);
        let _ = builder.text_styled(
            "plantuml-title".to_string(),
            title_x,
            10.0 + 5.0 + 5.0 + ascent14,
            &lines,
            "start",
            14.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            true,
        );
    }
    let center_x = 11.0 + max_width / 2.0;
    let mut placements: Vec<(f64, f64)> = Vec::new();
    let mut y = 11.0f64 + title_offset_y;
    for (index, (width, height)) in widths.iter().zip(heights.iter()).enumerate() {
        let x = center_x - width / 2.0;
        placements.push((x, y));
        rounded_rect(
            builder,
            format!("activity-node:{index}"),
            x,
            y,
            *width,
            *height,
            12.5,
            12.5,
            PLANTUML_PROFILE_PANEL,
            PLANTUML_PROFILE_INK,
            0.5,
        );
        match &bodies[index] {
            ActivityBody::Text(lines) => {
                let sprite_scale = 12.0 / 13.0;
                let mut y_cursor = 0.0f64;
                for (line_index, line) in lines.iter().enumerate() {
                    let content = line.trim();
                    if content.is_empty() {
                        y_cursor += line_height;
                        continue;
                    }
                    if let Some((name, _, vb_h)) = activity_sprite_line(line) {
                        if let Some(svg) = crate::dialect::plantuml::sprite::active_sprite_svg(&name)
                        {
                            crate::dialect::plantuml::sprite::set_default_stroke_width(0.5);
                            let converted =
                                crate::dialect::plantuml::sprite::convert_svg_elements_scaled_with_options(
                                    &svg,
                                    x + 10.0,
                                    y + 10.0 + y_cursor,
                                    sprite_scale,
                                    None,
                                );
                            crate::dialect::plantuml::sprite::draw_converted_svg(
                                builder,
                                &format!("activity-sprite:{index}:{line_index}"),
                                &converted,
                            );
                            crate::dialect::plantuml::sprite::set_default_stroke_width(1.0);
                            y_cursor += vb_h * sprite_scale;
                            continue;
                        }
                    }
                    let leading_len = line.len() - line.trim_start().len();
                    let leading = &line[..leading_len];
                    let x_offset = if leading.is_empty() {
                        0.0
                    } else {
                        text_width(metrics, leading, "SansSerif", 12.0, false, false)
                    };
                    let _ = builder.text_styled(
                        format!("activity-text:{index}:{line_index}"),
                        x + 10.0 + x_offset,
                        y + 10.0 + ascent + y_cursor,
                        &[content.to_string()],
                        "start",
                        12.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("sans-serif"),
                        false,
                    );
                    y_cursor += line_height;
                }
            }
            ActivityBody::Table {
                leading_blank,
                rows,
                col_widths,
                row_heights,
                table_width,
                table_height,
            } => {
                let left = x + 10.0;
                let top = y + 12.0 + *leading_blank as f64 * line_height;
                for blank in 0..*leading_blank {
                    let _ = builder.text_styled(
                        format!("activity-table-blank:{index}:{blank}"),
                        left,
                        y + 10.0 + ascent + blank as f64 * line_height,
                        &["\u{00a0}".to_string()],
                        "start",
                        12.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("sans-serif"),
                        false,
                    );
                }
                let mut row_top = top;
                for (ri, row) in rows.iter().enumerate() {
                    let mut col_left = left;
                    for (ci, cell) in row.iter().enumerate() {
                        let content_lines = split_activity_cell_lines(cell);
                        for (li, line) in content_lines.iter().enumerate() {
                            let consumed = line.len() - line.trim_start().len();
                            let leading = &line[..consumed];
                            let x_offset =
                                text_width(metrics, leading, "SansSerif", 12.0, false, false);
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                let _ = builder.text_styled(
                                    format!("activity-table-text:{index}:{ri}:{ci}:{li}"),
                                    col_left + x_offset,
                                    row_top + ascent + li as f64 * line_height,
                                    &[trimmed.to_string()],
                                    "start",
                                    12.0,
                                    PLANTUML_PROFILE_BLACK,
                                    Some("sans-serif"),
                                    false,
                                );
                            }
                        }
                        col_left += col_widths[ci];
                    }
                    row_top += row_heights[ri];
                }
                let mut line_top = top;
                line_geometry(
                    builder,
                    format!("activity-table-line:{index}:h0"),
                    left,
                    line_top,
                    left + table_width,
                    line_top,
                    PLANTUML_PROFILE_BLACK,
                    0.5,
                );
                for rh in row_heights {
                    line_top += rh;
                    line_geometry(
                        builder,
                        format!("activity-table-line:{index}:h{}", line_top),
                        left,
                        line_top,
                        left + table_width,
                        line_top,
                        PLANTUML_PROFILE_BLACK,
                        0.5,
                    );
                }
                let mut col_x = left;
                line_geometry(
                    builder,
                    format!("activity-table-line:{index}:v0"),
                    col_x,
                    top,
                    col_x,
                    top + table_height,
                    PLANTUML_PROFILE_BLACK,
                    0.5,
                );
                for cw in col_widths {
                    col_x += cw;
                    line_geometry(
                        builder,
                        format!("activity-table-line:{index}:v{}", col_x),
                        col_x,
                        top,
                        col_x,
                        top + table_height,
                        PLANTUML_PROFILE_BLACK,
                        0.5,
                    );
                }
            }
        }
        y += height + if index + 1 < nodes.len() { 20.0 } else { 0.0 };
    }
    for index in 0..nodes.len().saturating_sub(1) {
        let (_, node_y) = placements[index];
        let next_y = placements[index + 1].1;
        let bottom = node_y + heights[index];
        line_geometry(
            builder,
            format!("activity-arrow-line:{index}"),
            center_x,
            bottom,
            center_x,
            next_y,
            PLANTUML_PROFILE_INK,
            1.0,
        );
        let points = [
            (center_x - 4.0, next_y - 10.0),
            (center_x, next_y),
            (center_x + 4.0, next_y - 10.0),
            (center_x, next_y - 6.0),
        ];
        let mut geometry = BTreeMap::new();
        geometry.insert("shape".to_string(), Attr::str("polygon"));
        geometry.insert("points".to_string(), points_attr(&points));
        builder.shape_geometry_styled(
            format!("activity-arrow:{index}"),
            geometry,
            PLANTUML_PROFILE_INK,
            PLANTUML_PROFILE_INK,
            1.0,
            &[],
        );
    }
    let canvas_w = (max_width + 21.0).ceil().max(10.0);
    let canvas_h = (y + 10.0).ceil().max(10.0);
    Some((canvas_w, canvas_h))
}

#[derive(Clone, Debug)]
enum ActivityBlockKind {
    Node {
        index: usize,
    },
    Sequence {
        children: Vec<ActivityBlock>,
    },
    Fork {
        branches: Vec<ActivityBlock>,
        branch_offsets: Vec<f64>,
        bar_width: f64,
    },
    Partition {
        content: Box<ActivityBlock>,
        title: String,
        title_width: f64,
    },
    If {
        index: usize,
        branches: Vec<ActivityBlock>,
        offsets: Vec<f64>,
        guards: Vec<Option<String>>,
        diamond_width: f64,
        branch_goto: Vec<Option<String>>,
        branch_break: Vec<bool>,
        branch_top_offset: f64,
        merge_diamond: bool,
    },
    While {
        index: usize,
        body: Option<Box<ActivityBlock>>,
        diamond_width: f64,
        is_label: Option<String>,
        endwhile_label: Option<String>,
        has_exit: bool,
    },
    Switch {
        index: usize,
        branches: Vec<ActivityBlock>,
        offsets: Vec<f64>,
        guards: Vec<Option<String>>,
        diamond_width: f64,
        case_top_offset: f64,
        merge_top_offset: f64,
    },
    Repeat {
        index: usize,
        hex_index: usize,
        body: Option<Box<ActivityBlock>>,
        hex_width: f64,
        hex_height: f64,
        hex_top_offset: f64,
        south_extra: f64,
        is_label: Option<String>,
        not_label: Option<String>,
        backward: Option<Box<ActivityBlock>>,
        backward_top_offset: f64,
        has_if: bool,
        has_break: bool,
        exit_top_offset: f64,
        up_arrow_offset: f64,
    },
}

#[derive(Clone, Debug)]
struct ActivityBlock {
    width: f64,
    height: f64,
    entry_offset: f64,
    exit_offset: f64,
    anchor_shift: f64,
    gap_after: f64,
    kind: ActivityBlockKind,
}

struct ActivityNode {
    kind: String,
    label: String,
    parent: Option<String>,
    children: Vec<usize>,
    guards: Vec<Option<String>>,
    loop_kind: Option<String>,
    is_label: Option<String>,
    endwhile_label: Option<String>,
    body_start: Option<usize>,
    is_switch: bool,
    switch_merge: Option<usize>,
    repeat_end: Option<usize>,
    backward: Option<usize>,
    not_label: Option<String>,
    label_after: Option<String>,
    goto_target: Option<String>,
    is_break: bool,
}

fn activity_block_node(
    index: usize,
    nodes: &[ActivityNode],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
) -> ActivityBlock {
    let node = &nodes[index];
    let (width, height) = match node.kind.as_str() {
        "start" => (20.0, 20.0),
        "stop" => (22.0, 22.0),
        "action" | "backward" => {
            let line_height = metrics
                .inner()
                .measure_with_family("", "SansSerif", 12.0, false, false)
                .height;
            let lines: Vec<&str> = node.label.split('\n').collect();
            let sprite_scale = 12.0 / 13.0;
            let mut max_width = 0.0f64;
            let mut content_height = 0.0f64;
            for line in &lines {
                if let Some((_, vb_w, vb_h)) = activity_sprite_line(line) {
                    max_width = max_width.max(vb_w * sprite_scale);
                    content_height += vb_h * sprite_scale;
                } else {
                    max_width = max_width.max(activity_action_line_width(metrics, line, 12.0));
                    content_height += line_height;
                }
            }
            (max_width + 20.0, content_height + 20.0)
        }
        _ => (0.0, 0.0),
    };
    ActivityBlock {
        width,
        height,
        entry_offset: 0.0,
        exit_offset: height,
        anchor_shift: 0.0,
        gap_after: 0.0,
        kind: ActivityBlockKind::Node { index },
    }
}

fn activity_sequence(mut children: Vec<ActivityBlock>) -> ActivityBlock {
    if children.len() == 1 {
        return children.pop().unwrap();
    }
    let (width, anchor_shift) = children
        .iter()
        .fold((0.0f64, 0.0f64), |(best_w, shift), child| {
            if child.width > best_w {
                (child.width, child.anchor_shift)
            } else {
                (best_w, shift)
            }
        });
    let height = children
        .iter()
        .enumerate()
        .map(|(i, c)| {
            c.height
                + if i + 1 < children.len() {
                    20.0 + c.gap_after
                } else {
                    0.0
                }
        })
        .sum::<f64>();
    ActivityBlock {
        width,
        height,
        entry_offset: 0.0,
        exit_offset: height,
        anchor_shift,
        gap_after: 0.0,
        kind: ActivityBlockKind::Sequence { children },
    }
}

fn activity_fork(branches: Vec<ActivityBlock>, left_margin: f64) -> ActivityBlock {
    let gap = if branches.len() == 2 { 28.0 } else { 10.0 };
    let mut offsets = Vec::with_capacity(branches.len());
    let mut x = left_margin;
    for branch in &branches {
        offsets.push(x);
        x += branch.width + gap;
    }
    let bar_width = if branches.is_empty() {
        0.0
    } else {
        x - gap + 12.0
    };
    let max_branch_height = branches.iter().map(|b| b.height).fold(0.0f64, f64::max);
    let height = 6.0 + 20.0 + max_branch_height + 20.0 + 6.0;
    ActivityBlock {
        width: bar_width,
        height,
        entry_offset: 0.0,
        exit_offset: height,
        anchor_shift: 0.0,
        gap_after: 0.0,
        kind: ActivityBlockKind::Fork {
            branches,
            branch_offsets: offsets,
            bar_width,
        },
    }
}

fn activity_collect_merges(
    start: usize,
    nodes: &[ActivityNode],
    seen: &mut Vec<usize>,
    out: &mut Vec<usize>,
) {
    if seen.contains(&start) {
        return;
    }
    seen.push(start);
    if nodes[start].kind == "merge" {
        out.push(start);
        return;
    }
    for &child in &nodes[start].children {
        activity_collect_merges(child, nodes, seen, out);
    }
}

fn activity_decision_merge(decision: usize, nodes: &[ActivityNode]) -> Option<usize> {
    let children = &nodes[decision].children;
    if children.is_empty() {
        return None;
    }
    let mut common: Option<Vec<usize>> = None;
    for &child in children {
        if child == decision {
            continue;
        }
        let mut seen = Vec::new();
        let mut merges = Vec::new();
        activity_collect_merges(child, nodes, &mut seen, &mut merges);
        common = Some(match common {
            None => merges,
            Some(prev) => prev.into_iter().filter(|m| merges.contains(m)).collect(),
        });
    }
    common?.into_iter().min()
}

fn activity_action_line_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    line: &str,
    size: f64,
) -> f64 {
    let trimmed = line.trim();
    if crate::dialect::plantuml::creole::line_has_markup_or_styled(trimmed) {
        let spans = crate::dialect::plantuml::creole::parse_inline(trimmed);
        crate::dialect::plantuml::creole::measure_line_width(
            metrics,
            &spans,
            "SansSerif",
            size,
            false,
            false,
        )
    } else {
        text_width(metrics, trimmed, "SansSerif", size, false, false)
    }
}

fn activity_block_goto_target(block: &ActivityBlock, nodes: &[ActivityNode]) -> Option<String> {
    match &block.kind {
        ActivityBlockKind::Node { index } => nodes[*index].goto_target.clone(),
        ActivityBlockKind::Sequence { children } => children
            .iter()
            .rev()
            .find_map(|child| activity_block_goto_target(child, nodes)),
        _ => None,
    }
}

fn activity_block_has_break(block: &ActivityBlock, nodes: &[ActivityNode]) -> bool {
    match &block.kind {
        ActivityBlockKind::Node { index } => nodes[*index].is_break,
        ActivityBlockKind::Sequence { children } => children
            .iter()
            .any(|child| activity_block_has_break(child, nodes)),
        ActivityBlockKind::Fork { branches, .. } => branches
            .iter()
            .any(|branch| activity_block_has_break(branch, nodes)),
        ActivityBlockKind::Partition { content, .. } => {
            activity_block_has_break(content, nodes)
        }
        ActivityBlockKind::While { body, .. } => body
            .as_deref()
            .is_some_and(|body| activity_block_has_break(body, nodes)),
        ActivityBlockKind::Repeat { body, .. } => body
            .as_deref()
            .is_some_and(|body| activity_block_has_break(body, nodes)),
        ActivityBlockKind::If { branches, .. } | ActivityBlockKind::Switch { branches, .. } => {
            branches
                .iter()
                .any(|branch| activity_block_has_break(branch, nodes))
        }
    }
}

fn activity_collect_break_points(
    block: &ActivityBlock,
    cx: f64,
    top: f64,
    nodes: &[ActivityNode],
    out: &mut Vec<(f64, f64)>,
) {
    match &block.kind {
        ActivityBlockKind::Node { index } => {
            if nodes[*index].is_break {
                out.push((cx, top + block.height));
            }
        }
        ActivityBlockKind::Sequence { children } => {
            let mut y = top;
            for child in children {
                activity_collect_break_points(child, cx, y, nodes, out);
                y += child.height + 20.0 + child.gap_after;
            }
        }
        ActivityBlockKind::Fork {
            branches,
            branch_offsets,
            bar_width,
        } => {
            let left = cx - bar_width / 2.0;
            let branch_top = top + 26.0;
            for (i, branch) in branches.iter().enumerate() {
                let branch_cx = left + branch_offsets[i] + branch.width / 2.0;
                activity_collect_break_points(branch, branch_cx, branch_top, nodes, out);
            }
        }
        ActivityBlockKind::Partition { content, .. } => {
            activity_collect_break_points(
                content,
                cx - block.anchor_shift,
                top - 10.0 + 36.296875,
                nodes,
                out,
            );
        }
        ActivityBlockKind::If {
            branches,
            offsets,
            branch_top_offset,
            ..
        } => {
            let block_left = cx - block.width / 2.0 - block.anchor_shift;
            let branch_top = top + branch_top_offset;
            for (i, branch) in branches.iter().enumerate() {
                let branch_cx = block_left + offsets[i] + branch.width / 2.0;
                activity_collect_break_points(branch, branch_cx, branch_top, nodes, out);
            }
        }
        ActivityBlockKind::Switch {
            branches,
            offsets,
            case_top_offset,
            ..
        } => {
            let case_top = top + case_top_offset;
            for (i, branch) in branches.iter().enumerate() {
                activity_collect_break_points(
                    branch,
                    cx + offsets[i],
                    case_top,
                    nodes,
                    out,
                );
            }
        }
        ActivityBlockKind::While { body, .. } => {
            if let Some(body) = body {
                activity_collect_break_points(body, cx, top + 54.0, nodes, out);
            }
        }
        ActivityBlockKind::Repeat { body, .. } => {
            if let Some(body) = body {
                activity_collect_break_points(body, cx, top + 44.0, nodes, out);
            }
        }
    }
}

fn activity_if_block(
    decision: usize,
    nodes: &[ActivityNode],
    clusters: &BTreeMap<String, (String, String)>,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    ignore_parent: Option<&str>,
) -> Option<ActivityBlock> {
    let merge = activity_decision_merge(decision, nodes)?;
    let mut branches = Vec::new();
    let mut guards = Vec::new();
    for (i, &child) in nodes[decision].children.iter().enumerate() {
        let branch = if child == merge {
            ActivityBlock {
                width: 0.0,
                height: 0.0,
                entry_offset: 0.0,
                exit_offset: 0.0,
                anchor_shift: 0.0,
                gap_after: 0.0,
                kind: ActivityBlockKind::Sequence { children: Vec::new() },
            }
        } else {
            activity_layout_sequence(
                child,
                Some(merge),
                nodes,
                clusters,
                metrics,
                ignore_parent,
            )?
        };
        branches.push(branch);
        guards.push(nodes[decision].guards.get(i).cloned().flatten());
    }
    let branch_goto: Vec<Option<String>> = branches
        .iter()
        .map(|branch| activity_block_goto_target(branch, nodes))
        .collect();
    let branch_break: Vec<bool> = branches
        .iter()
        .map(|branch| activity_block_has_break(branch, nodes))
        .collect();
    let cond = nodes[decision].label.trim();
    let cond_w = activity_action_line_width(metrics, cond, 11.0).max(24.0);
    let diamond_width = cond_w + 24.0;
    let mut offsets = Vec::new();
    let width;
    if branches.len() == 2 {
        let b0 = branches[0].width;
        let b1 = branches[1].width;
        let width_inner = b0 / 2.0 + b1 / 2.0 + 20.0;
        let inner_margin = width_inner.max(diamond_width + 20.0);
        let gap = inner_margin - b0 / 2.0 - b1 / 2.0;
        offsets.push(0.0);
        offsets.push(b0 + gap);
        width = b0 + gap + b1;
    } else if branches.len() == 1 {
        let width_inner = branches[0].width;
        width = width_inner.max(diamond_width);
        offsets.push((width - branches[0].width) / 2.0);
    } else {
        let gap = 20.0f64;
        let mut x = 0.0f64;
        for branch in &branches {
            offsets.push(x);
            x += branch.width + gap;
        }
        width = if branches.is_empty() {
            0.0
        } else {
            x - gap
        };
    }
    let max_h = branches.iter().map(|b| b.height).fold(0.0f64, f64::max);
    let has_goto = branch_goto.iter().any(Option::is_some);
    let has_break = branch_break.iter().any(|b| *b);
    let branch_top_offset = if branches.len() == 1 { 48.40234375 } else { 34.0 };
    let merge_diamond = if branches.len() == 2 {
        !(has_goto || has_break)
    } else if branches.len() == 1 {
        !has_break
    } else {
        true
    };
    let height = if branches.len() == 1 && has_break {
        branch_top_offset + max_h + 23.515625
    } else if !merge_diamond {
        34.0 + max_h + 20.0
    } else if branches.len() == 1 {
        branch_top_offset + max_h + 20.0
    } else {
        24.0 + 10.0 + max_h + 6.0 + 24.0
    };
    let exit_offset = if merge_diamond {
        height
    } else {
        height + 20.0
    };
    let center_anchor = if branches.is_empty() {
        width / 2.0
    } else {
        let first = offsets[0] + branches[0].width / 2.0;
        let last = offsets[branches.len() - 1] + branches[branches.len() - 1].width / 2.0;
        (first + last) / 2.0
    };
    let anchor_shift = center_anchor - width / 2.0;
    Some(ActivityBlock {
        width,
        height,
        entry_offset: 0.0,
        exit_offset,
        anchor_shift,
        gap_after: 0.0,
        kind: ActivityBlockKind::If {
            index: decision,
            branches,
            offsets,
            guards,
            diamond_width,
            branch_goto,
            branch_break,
            branch_top_offset,
            merge_diamond,
        },
    })
}

fn activity_while_block(
    index: usize,
    nodes: &[ActivityNode],
    clusters: &BTreeMap<String, (String, String)>,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    ignore_parent: Option<&str>,
) -> Option<ActivityBlock> {
    let node = &nodes[index];
    let body = match node.body_start {
        Some(start) => Some(Box::new(activity_layout_sequence(
            start,
            Some(index),
            nodes,
            clusters,
            metrics,
            ignore_parent,
        )?)),
        None => None,
    };
    let cond = node.label.trim();
    let cond_w = activity_action_line_width(metrics, cond, 11.0).max(24.0);
    let diamond_width = cond_w + 24.0;
    let body_w = body.as_ref().map(|b| b.width).unwrap_or(0.0);
    let content_w = body_w.max(diamond_width);
    let end_w = node
        .endwhile_label
        .as_deref()
        .filter(|label| !label.is_empty())
        .map(|label| text_width(metrics, label, "SansSerif", 11.0, false, false))
        .unwrap_or(0.0);
    let ext = end_w.max(12.0);
    let max_half = content_w / 2.0 + ext + 12.0;
    let width = max_half + content_w / 2.0 + 27.0;
    let anchor_shift = max_half - width / 2.0;
    let height = match &body {
        Some(body) => 54.0 + body.height + 20.0,
        None => 44.0,
    };
    let has_exit = node
        .children
        .iter()
        .any(|&child| Some(child) != node.body_start);
    Some(ActivityBlock {
        width,
        height,
        entry_offset: 0.0,
        exit_offset: height,
        anchor_shift,
        gap_after: 0.0,
        kind: ActivityBlockKind::While {
            index,
            body,
            diamond_width,
            is_label: node.is_label.clone(),
            endwhile_label: node.endwhile_label.clone(),
            has_exit,
        },
    })
}

fn activity_switch_case_layout(
    tiles: &[(f64, f64, f64)],
    diamond_width: f64,
) -> (Vec<f64>, f64) {
    let n = tiles.len();
    if n == 0 {
        return (Vec::new(), 0.0);
    }
    let w13 = diamond_width - tiles[0].2 - tiles[n - 1].1;
    let w9: f64 = (1..n.saturating_sub(1)).map(|i| tiles[i].0).sum();
    let is_big = w13 > w9;
    if is_big {
        let suppx = if n > 1 {
            (w13 - w9) / (n as f64 - 1.0)
        } else {
            0.0
        };
        let mut rel = vec![0.0f64; n];
        for i in 1..n {
            rel[i] = rel[i - 1] + tiles[i - 1].0 + suppx;
        }
        if n > 1 {
            rel[n - 1] = tiles[0].0 + w13 + 30.0;
        }
        let total_w = tiles[0].0 + 15.0 + w13 + 15.0 + tiles[n - 1].0;
        let diamond_cx = tiles[0].1 + 15.0 + diamond_width / 2.0;
        let offsets = (0..n)
            .map(|i| rel[i] + tiles[i].0 / 2.0 - diamond_cx)
            .collect();
        (offsets, total_w / 2.0)
    } else {
        let x_sep = 20.0;
        let mut rel = vec![0.0f64; n];
        for i in 1..n {
            rel[i] = rel[i - 1] + tiles[i - 1].0 + x_sep;
        }
        let nude_w: f64 = tiles.iter().map(|t| t.0).sum::<f64>() + x_sep * (n - 1) as f64;
        let nude_cx = nude_w / 2.0;
        let offsets = (0..n)
            .map(|i| rel[i] + tiles[i].1 - nude_cx)
            .collect();
        (offsets, nude_w / 2.0)
    }
}

fn activity_switch_block(
    decision: usize,
    nodes: &[ActivityNode],
    clusters: &BTreeMap<String, (String, String)>,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    ignore_parent: Option<&str>,
) -> Option<ActivityBlock> {
    let node = &nodes[decision];
    let merge = node.switch_merge?;
    let mut branches = Vec::new();
    let mut guards = Vec::new();
    let mut tiles = Vec::new();
    for (i, &child) in node.children.iter().enumerate() {
        let guard = node.guards.get(i).cloned().flatten();
        let mut branch = if child == merge {
            ActivityBlock {
                width: 0.0,
                height: 0.0,
                entry_offset: 0.0,
                exit_offset: 0.0,
                anchor_shift: 0.0,
                gap_after: 0.0,
                kind: ActivityBlockKind::Sequence {
                    children: Vec::new(),
                },
            }
        } else {
            activity_layout_sequence(
                child,
                Some(merge),
                nodes,
                clusters,
                metrics,
                ignore_parent,
            )?
        };
        let (raw_left, raw_right, new_width, new_anchor) = if let ActivityBlockKind::If {
            branches: nested,
            diamond_width,
            offsets,
            ..
        } = &mut branch.kind
        {
            let mut new_width = branch.width;
            let mut new_anchor = branch.anchor_shift;
            if nested.len() == 2 {
                let b0 = nested[0].width;
                let b1 = nested[1].width;
                let width_inner = b0 / 2.0 + b1 / 2.0;
                let inner_margin = width_inner.max(*diamond_width + 20.0);
                let gap = inner_margin - b0 / 2.0 - b1 / 2.0;
                let width = b0 + gap + b1;
                let first = b0 / 2.0;
                let last = b0 + gap + b1 / 2.0;
                offsets[0] = 0.0;
                offsets[1] = b0 + gap;
                new_width = width;
                new_anchor = (first + last) / 2.0 - width / 2.0;
            }
            let nude_w = match nested.len() {
                2 => nested[0].width + 20.0 + nested[1].width,
                1 => nested[0].width,
                _ => branch.width,
            };
            let w = nude_w.max(*diamond_width).max(24.0);
            (w / 2.0, w / 2.0, new_width, new_anchor)
        } else if branch.width <= 0.0 {
            (20.0, 20.0, branch.width, branch.anchor_shift)
        } else {
            (
                branch.width / 2.0,
                branch.width / 2.0,
                branch.width,
                branch.anchor_shift,
            )
        };
        branch.width = new_width;
        branch.anchor_shift = new_anchor;
        let label_w = guard
            .as_deref()
            .filter(|label| !label.is_empty())
            .map(|label| text_width(metrics, label, "SansSerif", 11.0, false, false))
            .unwrap_or(0.0);
        let tile_right = raw_right.max(label_w);
        tiles.push((raw_left + tile_right, raw_left, tile_right));
        branches.push(branch);
        guards.push(guard);
    }
    let cond = node.label.trim();
    let cond_w = activity_action_line_width(metrics, cond, 11.0).max(24.0);
    let diamond_width = cond_w + 24.0;
    let (offsets, group_half) = activity_switch_case_layout(&tiles, diamond_width);
    let line_h = metrics
        .inner()
        .measure_with_family("", "SansSerif", 11.0, false, false)
        .height;
    let case_top_offset = 24.0 + 2.0 * line_h + 10.0;
    let max_h = branches.iter().map(|b| b.height).fold(0.0f64, f64::max);
    let merge_top_offset = case_top_offset + max_h + 20.0;
    Some(ActivityBlock {
        width: group_half * 2.0,
        height: merge_top_offset + 24.0,
        entry_offset: 0.0,
        exit_offset: merge_top_offset + 24.0,
        anchor_shift: 0.0,
        gap_after: 0.0,
        kind: ActivityBlockKind::Switch {
            index: decision,
            branches,
            offsets,
            guards,
            diamond_width,
            case_top_offset,
            merge_top_offset,
        },
    })
}

fn activity_block_has_if(block: &ActivityBlock) -> bool {
    match &block.kind {
        ActivityBlockKind::If { .. } | ActivityBlockKind::Switch { .. } => true,
        ActivityBlockKind::Sequence { children } => {
            children.iter().any(activity_block_has_if)
        }
        ActivityBlockKind::Fork { branches, .. } => branches.iter().any(activity_block_has_if),
        ActivityBlockKind::Partition { content, .. } => activity_block_has_if(content),
        ActivityBlockKind::While { body, .. } => {
            body.as_deref().is_some_and(activity_block_has_if)
        }
        ActivityBlockKind::Repeat { body, .. } => {
            body.as_deref().is_some_and(activity_block_has_if)
        }
        ActivityBlockKind::Node { .. } => false,
    }
}

fn activity_repeat_block(
    index: usize,
    nodes: &[ActivityNode],
    clusters: &BTreeMap<String, (String, String)>,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    ignore_parent: Option<&str>,
) -> Option<ActivityBlock> {
    let node = &nodes[index];
    let hex_idx = node.repeat_end?;
    let hex_node = &nodes[hex_idx];
    let body_start = node
        .children
        .iter()
        .copied()
        .find(|&child| child != hex_idx);
    let mut body = match body_start {
        Some(start) => Some(Box::new(activity_layout_sequence(
            start,
            Some(hex_idx),
            nodes,
            clusters,
            metrics,
            ignore_parent,
        )?)),
        None => None,
    };
    let backward = node
        .backward
        .map(|backward_idx| Box::new(activity_block_node(backward_idx, nodes, metrics)));
    if let Some(body_block) = body.as_deref_mut()
        && let ActivityBlockKind::Sequence { children } = &mut body_block.kind
        && children.len() >= 2
    {
        let is_action = |child: &ActivityBlock| {
            matches!(
                &child.kind,
                ActivityBlockKind::Node { index }
                    if matches!(nodes[*index].kind.as_str(), "action" | "backward")
            )
        };
        let extra = if is_action(&children[0]) && is_action(&children[1]) {
            if let Some(backward_block) = &backward {
                Some((backward_block.height.ceil() + 1.0 - 20.0).max(0.0))
            } else {
                Some(7.5)
            }
        } else {
            None
        };
        if let Some(extra) = extra {
            children[0].gap_after = extra;
            body_block.height = children
                .iter()
                .enumerate()
                .map(|(i, child)| {
                    child.height
                        + if i + 1 < children.len() {
                            20.0 + child.gap_after
                        } else {
                            0.0
                        }
                })
                .sum();
            body_block.exit_offset = body_block.height;
        }
    }
    let cond = hex_node.label.trim();
    let cond_w = if cond.is_empty() {
        0.0
    } else {
        text_width(metrics, cond, "SansSerif", 11.0, false, false)
    };
    let cond_h = metrics
        .inner()
        .measure_with_family("", "SansSerif", 11.0, false, false)
        .height;
    let (hex_width, hex_height) = if cond.is_empty() {
        (24.0, 24.0)
    } else {
        (cond_w.max(24.0) + 24.0, cond_h.max(24.0))
    };
    let not_lines = hex_node
        .not_label
        .as_deref()
        .filter(|label| !label.is_empty())
        .map(|label| label.split('\n').count())
        .unwrap_or(0);
    let ascent = metrics
        .inner()
        .measure_with_family("", "SansSerif", 11.0, false, false)
        .ascent;
    let south_extra = if not_lines > 0 {
        ascent * 1.1469 * not_lines as f64
    } else {
        0.0
    };
    let east_lines: Vec<String> = hex_node
        .is_label
        .as_deref()
        .filter(|label| !label.is_empty())
        .map(|label| {
            label
                .replace("\\n", "\n")
                .split('\n')
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let east_h = cond_h * east_lines.len() as f64;
    let east_extra_gap = if !east_lines.is_empty() && (east_h - hex_height) / 2.0 > 6.0 {
        28.0
    } else {
        0.0
    };
    let body_top = 44.0;
    let hex_top_offset = match &body {
        Some(body) => body_top + body.height + 20.0 + east_extra_gap,
        None => 44.0 + east_extra_gap,
    };
    let backward_top_offset = backward
        .as_ref()
        .map(|b| (12.0 + hex_top_offset + 12.0) / 2.0 - b.height / 2.0)
        .unwrap_or(0.0);
    let has_if = body.as_deref().is_some_and(activity_block_has_if);
    let has_break = body
        .as_deref()
        .is_some_and(|body| activity_block_has_break(body, nodes));
    let exit_top_offset = hex_top_offset + hex_height + south_extra + 20.0;
    let up_arrow_offset = if has_if {
        body.as_deref()
            .and_then(|body| match &body.kind {
                ActivityBlockKind::Sequence { children } => {
                    let mut y = body_top;
                    let mut if_bottom = None;
                    for child in children {
                        if matches!(child.kind, ActivityBlockKind::If { .. }) {
                            if_bottom = Some(y + child.height);
                        }
                        y += child.height + 20.0 + child.gap_after;
                    }
                    if_bottom
                }
                _ => None,
            })
            .map(|bottom| bottom - 32.0)
            .unwrap_or((12.0 + hex_top_offset + 12.0) / 2.0)
    } else {
        body.as_deref()
            .and_then(|body| match &body.kind {
                ActivityBlockKind::Sequence { children } => children.first(),
                _ => None,
            })
            .map(|first| body_top + first.height + 10.0)
            .unwrap_or((12.0 + hex_top_offset + 12.0) / 2.0)
    };
    let left_extent = match &body {
        Some(body) => (body.width / 2.0 + body.anchor_shift).max(12.0).max(hex_width / 2.0),
        None => 12.0f64.max(hex_width / 2.0),
    };
    let body_right_rel = body
        .as_ref()
        .map(|b| (b.width / 2.0 - b.anchor_shift).max(0.0))
        .unwrap_or(0.0)
        .max(hex_width / 2.0);
    let (mut width, mut anchor_shift) = if let Some(backward_block) = &backward {
        let right_extent = body_right_rel + 10.0 + backward_block.width;
        let width = left_extent + right_extent;
        (width, left_extent - width / 2.0)
    } else {
        let cx_rel = left_extent.max(12.0) + if has_break { 9.0 } else { 0.0 };
        let extra = if has_if { 12.0 } else { 0.0 };
        let width = cx_rel + body_right_rel + 27.0 + extra;
        (width, cx_rel - width / 2.0)
    };
    if !east_lines.is_empty() {
        let max_east_w = east_lines
            .iter()
            .map(|line| text_width(metrics, line, "SansSerif", 11.0, false, false))
            .fold(0.0f64, f64::max);
        let cx_rel = width / 2.0 + anchor_shift;
        let required = cx_rel + hex_width / 2.0 + max_east_w + 1.0;
        if required > width {
            width = required;
            anchor_shift = cx_rel - width / 2.0;
        }
    }
    let (height, exit_offset) = if has_break {
        (exit_top_offset + 24.0, exit_top_offset + 24.0)
    } else {
        (
            hex_top_offset + hex_height + south_extra,
            hex_top_offset + hex_height,
        )
    };
    Some(ActivityBlock {
        width,
        height,
        entry_offset: 0.0,
        exit_offset,
        anchor_shift,
        gap_after: 0.0,
        kind: ActivityBlockKind::Repeat {
            index,
            hex_index: hex_idx,
            body,
            hex_width,
            hex_height,
            hex_top_offset,
            south_extra,
            is_label: hex_node.is_label.clone(),
            not_label: hex_node.not_label.clone(),
            backward,
            backward_top_offset,
            has_if,
            has_break,
            exit_top_offset,
            up_arrow_offset,
        },
    })
}

fn activity_first_join(start: usize, nodes: &[ActivityNode]) -> Option<usize> {
    let mut current = start;
    let mut guard = 0usize;
    loop {
        guard += 1;
        if guard > 10000 {
            return None;
        }
        if nodes[current].kind == "join" {
            return Some(current);
        }
        if nodes[current].kind == "fork" || nodes[current].children.len() != 1 {
            return None;
        }
        current = nodes[current].children[0];
    }
}

fn activity_exit_after(start: usize, parent: &str, nodes: &[ActivityNode]) -> Option<usize> {
    let mut current = start;
    let mut guard = 0usize;
    loop {
        guard += 1;
        if guard > 20000 {
            return None;
        }
        if nodes[current].parent.as_deref() != Some(parent) {
            return Some(current);
        }
        if nodes[current].kind == "fork" {
            let mut join = None;
            for &child in &nodes[current].children {
                let candidate = activity_first_join(child, nodes)?;
                if let Some(existing) = join {
                    if existing != candidate {
                        return None;
                    }
                } else {
                    join = Some(candidate);
                }
            }
            current = join?;
        } else if nodes[current].children.len() == 1 {
            current = nodes[current].children[0];
        } else {
            return None;
        }
    }
}

fn activity_layout_sequence(
    start: usize,
    stop: Option<usize>,
    nodes: &[ActivityNode],
    clusters: &BTreeMap<String, (String, String)>,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    ignore_parent: Option<&str>,
) -> Option<ActivityBlock> {
    let mut blocks = Vec::new();
    let mut current = Some(start);
    let mut guard = 0usize;
    while let Some(index) = current {
        guard += 1;
        if guard > 20000 || Some(index) == stop {
            break;
        }
        if let Some(parent) = nodes[index].parent.as_deref()
            && ignore_parent != Some(parent)
        {
            let exit = activity_exit_after(index, parent, nodes)?;
            let content = activity_layout_sequence(
                index,
                Some(exit),
                nodes,
                clusters,
                metrics,
                Some(parent),
            )?;
            let (_, title) = clusters.get(parent)?;
            let title_width = text_width(metrics, title, "SansSerif", 14.0, false, false);
            let (content, anchor_shift) =
                if let ActivityBlockKind::Fork { branches, .. } = &content.kind {
                    let left_margin = 4.0 + title_width;
                    (
                        activity_fork(branches.clone(), left_margin),
                        left_margin / 2.0 - 6.0,
                    )
                } else {
                    (content, 0.0)
                };
            let box_height = 36.296875 + content.height + 12.0;
            let width = content.width + 20.0;
            blocks.push(ActivityBlock {
                width,
                height: box_height - 10.0,
                entry_offset: 26.296875,
                exit_offset: box_height - 22.0,
                anchor_shift,
                gap_after: 0.0,
                kind: ActivityBlockKind::Partition {
                    content: Box::new(content),
                    title: title.clone(),
                    title_width,
                },
            });
            current = Some(exit);
            continue;
        }
        let node = &nodes[index];
        match node.kind.as_str() {
            "start" | "action" | "stop" => {
                blocks.push(activity_block_node(index, nodes, metrics));
                current = node.children.first().copied();
            }
            "decision" => {
                let (block, merge) = if node.is_switch {
                    let block =
                        activity_switch_block(index, nodes, clusters, metrics, ignore_parent)?;
                    (block, node.switch_merge?)
                } else {
                    let block =
                        activity_if_block(index, nodes, clusters, metrics, ignore_parent)?;
                    (block, activity_decision_merge(index, nodes)?)
                };
                blocks.push(block);
                current = nodes[merge].children.first().copied();
            }
            "loop" if node.loop_kind.as_deref() == Some("repeat_start") => {
                let exit_child = node
                    .repeat_end
                    .and_then(|hex| nodes[hex].children.first().copied());
                blocks.push(activity_repeat_block(
                    index,
                    nodes,
                    clusters,
                    metrics,
                    ignore_parent,
                )?);
                current = exit_child;
            }
            "loop" if node.loop_kind.as_deref() == Some("while") => {
                let exit_child = node
                    .children
                    .iter()
                    .copied()
                    .find(|&child| Some(child) != node.body_start);
                blocks.push(activity_while_block(
                    index,
                    nodes,
                    clusters,
                    metrics,
                    ignore_parent,
                )?);
                current = exit_child;
            }
            "fork" => {
                if node.children.is_empty() {
                    return None;
                }
                let mut join: Option<usize> = None;
                for &child in &node.children {
                    let candidate = activity_first_join(child, nodes)?;
                    if let Some(existing) = join {
                        if existing != candidate {
                            return None;
                        }
                    } else {
                        join = Some(candidate);
                    }
                }
                let join_index = join?;
                let mut branches = Vec::new();
                for &child in &node.children {
                    branches.push(activity_layout_sequence(
                        child,
                        Some(join_index),
                        nodes,
                        clusters,
                        metrics,
                        ignore_parent,
                    )?);
                }
                blocks.push(activity_fork(branches, 12.0));
                current = nodes[join_index].children.first().copied();
            }
            _ => return None,
        }
    }
    if blocks.is_empty() {
        None
    } else {
        Some(activity_sequence(blocks))
    }
}

fn activity_arrow(builder: &mut DrawBuilder, id: &str, x: f64, y1: f64, y2: f64) {
    line_geometry(
        builder,
        format!("{id}:line"),
        x,
        y1,
        x,
        y2,
        PLANTUML_PROFILE_INK,
        1.0,
    );
    activity_arrowhead_at(
        builder,
        format!("{id}:head"),
        x,
        y1,
        x,
        y2,
    );
}

fn activity_arrowhead_at(
    builder: &mut DrawBuilder,
    id: String,
    fx: f64,
    fy: f64,
    tx: f64,
    ty: f64,
) {
    let dx = tx - fx;
    let dy = ty - fy;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.001 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let px = if uy.abs() > 0.5 { -1.0 } else { 0.0 };
    let py = if ux.abs() > 0.5 { -1.0 } else { 0.0 };
    let points = [
        (tx - ux * 10.0 + px * 4.0, ty - uy * 10.0 + py * 4.0),
        (tx, ty),
        (tx - ux * 10.0 - px * 4.0, ty - uy * 10.0 - py * 4.0),
        (tx - ux * 6.0, ty - uy * 6.0),
    ];
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("polygon"));
    geometry.insert("points".to_string(), points_attr(&points));
    builder.shape_geometry_styled(
        id,
        geometry,
        PLANTUML_PROFILE_INK,
        PLANTUML_PROFILE_INK,
        1.0,
        &[],
    );
}

fn activity_render_block(
    block: &ActivityBlock,
    cx: f64,
    top: f64,
    nodes: &[ActivityNode],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
    ids: &mut usize,
    arrows: &mut Vec<(String, f64, f64, f64)>,
    labels: &mut BTreeMap<String, f64>,
) {
    match &block.kind {
        ActivityBlockKind::Node { index } => {
            let node = &nodes[*index];
            let id = *ids;
            *ids += 1;
            match node.kind.as_str() {
                "start" => {
                    builder.shape_typed(
                        format!("activity-node:{id}"),
                        "ellipse",
                        cx - 10.0,
                        top,
                        20.0,
                        20.0,
                        PLANTUML_PROFILE_DARK,
                        PLANTUML_PROFILE_DARK,
                        1.0,
                    );
                }
                "stop" => {
                    builder.shape_typed(
                        format!("activity-node:{id}"),
                        "ellipse",
                        cx - 11.0,
                        top,
                        22.0,
                        22.0,
                        "none",
                        PLANTUML_PROFILE_DARK,
                        1.0,
                    );
                    builder.shape_typed(
                        format!("activity-node:{id}:inner"),
                        "ellipse",
                        cx - 6.0,
                        top + 5.0,
                        12.0,
                        12.0,
                        PLANTUML_PROFILE_DARK,
                        PLANTUML_PROFILE_DARK,
                        1.0,
                    );
                }
                "action" | "backward" => {
                    let line_height = metrics
                        .inner()
                        .measure_with_family("", "SansSerif", 12.0, false, false)
                        .height;
                    let ascent = font_ascent(metrics, "SansSerif", 12.0, false, false);
                    let x = cx - block.width / 2.0;
                    rounded_rect(
                        builder,
                        format!("activity-node:{id}"),
                        x,
                        top,
                        block.width,
                        block.height,
                        12.5,
                        12.5,
                        PLANTUML_PROFILE_PANEL,
                        PLANTUML_PROFILE_INK,
                        0.5,
                    );
                    let sprite_scale = 12.0 / 13.0;
                    let mut y_cursor = 0.0f64;
                    for (line_index, line) in node.label.split('\n').enumerate() {
                        let content = line.trim();
                        if content.is_empty() {
                            y_cursor += line_height;
                            continue;
                        }
                        if let Some((name, _, vb_h)) = activity_sprite_line(line) {
                            if let Some(svg) = crate::dialect::plantuml::sprite::active_sprite_svg(&name) {
                                crate::dialect::plantuml::sprite::set_default_stroke_width(0.5);
                                let converted = crate::dialect::plantuml::sprite::convert_svg_elements_scaled_with_options(
                                    &svg,
                                    x + 10.0,
                                    top + 10.0 + y_cursor,
                                    sprite_scale,
                                    None,
                                );
                                crate::dialect::plantuml::sprite::draw_converted_svg(
                                    builder,
                                    &format!("activity-sprite:{id}:{line_index}"),
                                    &converted,
                                );
                                crate::dialect::plantuml::sprite::set_default_stroke_width(1.0);
                                y_cursor += vb_h * sprite_scale;
                                continue;
                            }
                        }
                        let leading_len = line.len() - line.trim_start().len();
                        let leading = &line[..leading_len];
                        let x_offset = if leading.is_empty() {
                            0.0
                        } else {
                            text_width(metrics, leading, "SansSerif", 12.0, false, false)
                        };
                        let text_x = x + 10.0 + x_offset;
                        let text_y = top + 10.0 + ascent + y_cursor;
                        if crate::dialect::plantuml::creole::line_has_markup_or_styled(content) {
                            let spans = crate::dialect::plantuml::creole::parse_inline(content);
                            let runs = crate::dialect::plantuml::creole::flatten_runs(&spans);
                            let mut cursor_x = text_x;
                            for (run_index, run) in runs.iter().enumerate() {
                                let run_w = text_width(
                                    metrics,
                                    &run.text,
                                    "SansSerif",
                                    12.0,
                                    run.style.bold,
                                    run.style.italic,
                                );
                                let _ = builder.text_styled_full(
                                    format!("activity-text:{id}:{line_index}:{run_index}"),
                                    cursor_x,
                                    text_y,
                                    std::slice::from_ref(&run.text),
                                    "start",
                                    12.0,
                                    run.style.color.as_deref().unwrap_or(PLANTUML_PROFILE_BLACK),
                                    Some("sans-serif"),
                                    run.style.bold,
                                    run.style.italic,
                                    run.style.underline,
                                    None,
                                    None,
                                );
                                cursor_x += run_w;
                            }
                        } else {
                            let _ = builder.text_styled(
                                format!("activity-text:{id}:{line_index}"),
                                text_x,
                                text_y,
                                &[content.to_string()],
                                "start",
                                12.0,
                                PLANTUML_PROFILE_BLACK,
                                Some("sans-serif"),
                                false,
                            );
                        }
                        y_cursor += line_height;
                    }
                    if let Some(name) = &node.label_after {
                        labels.insert(name.clone(), top + block.height + 5.0);
                    }
                }
                _ => {}
            }
        }
        ActivityBlockKind::Sequence { children } => {
            let mut y = top;
            for (i, child) in children.iter().enumerate() {
                activity_render_block(child, cx, y, nodes, metrics, builder, ids, arrows, labels,
            );
                if i + 1 < children.len() {
                    let next = &children[i + 1];
                    let start_y = y + child.exit_offset;
                    let end_y = y + child.height + 20.0 + child.gap_after + next.entry_offset;
                    if start_y + 0.001 < end_y {
                        let id = *ids;
                        *ids += 1;
                        arrows.push((
                            format!("activity-arrow:{id}"),
                            cx,
                            start_y,
                            end_y,
                        ));
                    }
                    y += child.height + 20.0 + child.gap_after;
                }
            }
        }
        ActivityBlockKind::Fork {
            branches,
            branch_offsets,
            bar_width,
        } => {
            let left = cx - bar_width / 2.0;
            let id = *ids;
            *ids += 1;
            rounded_rect(
                builder,
                format!("activity-fork:{id}"),
                left,
                top,
                *bar_width,
                6.0,
                2.5,
                2.5,
                PLANTUML_PROFILE_GRAY,
                PLANTUML_PROFILE_GRAY,
                1.0,
            );
            let branch_top = top + 26.0;
            let max_branch_height = branches.iter().map(|b| b.height).fold(0.0f64, f64::max);
            let join_top = branch_top + max_branch_height + 20.0;
            for (i, branch) in branches.iter().enumerate() {
                let branch_center = left + branch_offsets[i] + branch.width / 2.0;
                let arrow_id = *ids;
                *ids += 1;
                arrows.push((
                    format!("activity-fork-arrow:{arrow_id}"),
                    branch_center,
                    top + 6.0,
                    branch_top + branch.entry_offset,
                ));
                activity_render_block(
                    branch,
                    branch_center,
                    branch_top,
                    nodes,
                    metrics,
                    builder,
                    ids,
                    arrows, labels,
            );
                let out_id = *ids;
                *ids += 1;
                arrows.push((
                    format!("activity-join-arrow:{out_id}"),
                    branch_center,
                    branch_top + branch.exit_offset,
                    join_top,
                ));
            }
            let join_id = *ids;
            *ids += 1;
            rounded_rect(
                builder,
                format!("activity-join:{join_id}"),
                left,
                join_top,
                *bar_width,
                6.0,
                2.5,
                2.5,
                PLANTUML_PROFILE_GRAY,
                PLANTUML_PROFILE_GRAY,
                1.0,
            );
        }
        ActivityBlockKind::Partition {
            content,
            title,
            title_width,
        } => {
            let id = *ids;
            *ids += 1;
            let box_top = top - 10.0;
            let inner_cx = cx - block.anchor_shift;
            let left = inner_cx - block.width / 2.0;
            let box_height = block.height + 10.0;
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("rect"));
            geometry.insert("x".to_string(), Attr::float(left));
            geometry.insert("y".to_string(), Attr::float(box_top));
            geometry.insert("width".to_string(), Attr::float(block.width));
            geometry.insert("height".to_string(), Attr::float(box_height));
            builder.shape_geometry_styled(
                format!("activity-partition:{id}"),
                geometry,
                "none",
                PLANTUML_PROFILE_BLACK,
                1.5,
                &[],
            );
            let tab_x = left + title_width + 10.0;
            let mut d = String::new();
            d.push_str(&format!("M {tab_x} {box_top} "));
            d.push_str(&format!("L {tab_x} {} ", box_top + 9.296875));
            d.push_str(&format!("L {} {} ", tab_x - 10.0, box_top + 19.296875));
            d.push_str(&format!("L {left} {}", box_top + 19.296875));
            path_geometry(
                builder,
                format!("activity-partition-fold:{id}"),
                d,
                PLANTUML_PROFILE_BLACK,
                1.5,
            );
            let _ = builder.text_styled(
                format!("activity-partition-title:{id}"),
                left + 3.0,
                box_top + 13.9951171875,
                std::slice::from_ref(title),
                "start",
                14.0,
                PLANTUML_PROFILE_BLACK,
                Some("sans-serif"),
                false,
            );
            activity_render_block(
                content,
                inner_cx,
                box_top + 36.296875,
                nodes,
                metrics,
                builder,
                ids,
                arrows, labels,
            );
        }
        ActivityBlockKind::If {
            index,
            branches,
            offsets,
            guards,
            diamond_width,
            branch_goto,
            branch_break,
            branch_top_offset,
            merge_diamond,
        } => {
            let block_left = cx - block.width / 2.0 - block.anchor_shift;
            let half = diamond_width / 2.0;
            let diamond_top = top;
            let diamond_mid = top + 12.0;
            let diamond_bottom = top + 24.0;
            let points = [
                (cx - half + 12.0, diamond_top),
                (cx + half - 12.0, diamond_top),
                (cx + half, diamond_mid),
                (cx + half - 12.0, diamond_bottom),
                (cx - half + 12.0, diamond_bottom),
                (cx - half, diamond_mid),
            ];
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("polygon"));
            geometry.insert("points".to_string(), points_attr(&points));
            builder.shape_geometry_styled(
                format!("activity-if-diamond:{}", *ids),
                geometry,
                PLANTUML_PROFILE_PANEL,
                PLANTUML_PROFILE_INK,
                0.5,
                &[],
            );
            let cond = nodes[*index].label.trim();
            let cond_w = activity_action_line_width(metrics, cond, 11.0);
            let cond_m = metrics
                .inner()
                .measure_with_family("", "SansSerif", 11.0, false, false);
            let cond_line_h = cond_m.height;
            let cond_ascent = cond_m.ascent;
            let _ = builder.text_styled(
                format!("activity-if-cond:{}", *ids),
                cx - cond_w / 2.0,
                diamond_top + (24.0 - cond_line_h) / 2.0 + cond_ascent,
                &[cond.to_string()],
                "start",
                11.0,
                PLANTUML_PROFILE_BLACK,
                Some("sans-serif"),
                false,
            );
            let branch_top = top + *branch_top_offset;
            let max_h = branches.iter().map(|b| b.height).fold(0.0f64, f64::max);
            let merge_top = branch_top + max_h + 6.0;
            let merge_mid = merge_top + 12.0;
            let merge_x = cx;
            let merge_points = [
                (merge_x, merge_top),
                (merge_x + 12.0, merge_mid),
                (merge_x, merge_top + 24.0),
                (merge_x - 12.0, merge_mid),
            ];
            if *merge_diamond {
                let mut merge_geom = BTreeMap::new();
                merge_geom.insert("shape".to_string(), Attr::str("polygon"));
                merge_geom.insert("points".to_string(), points_attr(&merge_points));
                builder.shape_geometry_styled(
                    format!("activity-merge-diamond:{}", *ids),
                    merge_geom,
                    PLANTUML_PROFILE_PANEL,
                    PLANTUML_PROFILE_INK,
                    0.5,
                    &[],
                );
            }
            let _ = index;
            let label_id = *ids;
            *ids += 1;
            for (i, branch) in branches.iter().enumerate() {
                let branch_left = block_left + offsets[i];
                let branch_center = branch_left + branch.width / 2.0;
                activity_render_block(
                    branch,
                    branch_center,
                    branch_top,
                    nodes,
                    metrics,
                    builder,
                    ids,
                    arrows, labels,
            );
                let side_x = if branch_center < cx {
                    cx - half
                } else {
                    cx + half
                };
                if branches.len() == 1 {
                    line_geometry(
                        builder,
                        format!("activity-if-line:{label_id}:{i}:v"),
                        cx,
                        diamond_bottom,
                        branch_center,
                        branch_top,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                    activity_arrowhead_at(
                        builder,
                        format!("activity-if-head:{label_id}:{i}"),
                        cx,
                        diamond_bottom,
                        branch_center,
                        branch_top,
                    );
                } else {
                    line_geometry(
                        builder,
                        format!("activity-if-line:{label_id}:{i}:h"),
                        side_x,
                        diamond_mid,
                        branch_center,
                        diamond_mid,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                    line_geometry(
                        builder,
                        format!("activity-if-line:{label_id}:{i}:v"),
                        branch_center,
                        diamond_mid,
                        branch_center,
                        branch_top,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                    let head = [
                        (branch_center - 4.0, branch_top - 10.0),
                        (branch_center, branch_top),
                        (branch_center + 4.0, branch_top - 10.0),
                        (branch_center, branch_top - 6.0),
                    ];
                    let mut hg = BTreeMap::new();
                    hg.insert("shape".to_string(), Attr::str("polygon"));
                    hg.insert("points".to_string(), points_attr(&head));
                    builder.shape_geometry_styled(
                        format!("activity-if-head:{label_id}:{i}"),
                        hg,
                        PLANTUML_PROFILE_INK,
                        PLANTUML_PROFILE_INK,
                        1.0,
                        &[],
                    );
                }
                if let Some(Some(guard)) = guards.get(i)
                    && !guard.is_empty()
                {
                    let guard_m = metrics
                        .inner()
                        .measure_with_family("", "SansSerif", 11.0, false, false);
                    if branches.len() == 1 {
                        let _ = builder.text_styled(
                            format!("activity-if-guard:{label_id}:{i}"),
                            cx + 4.0,
                            diamond_bottom + guard_m.ascent,
                            std::slice::from_ref(guard),
                            "start",
                            11.0,
                            PLANTUML_PROFILE_BLACK,
                            Some("sans-serif"),
                            false,
                        );
                    } else {
                        let guard_w =
                            text_width(metrics, guard, "SansSerif", 11.0, false, false);
                        let guard_x = if branch_center < cx {
                            side_x - guard_w
                        } else {
                            side_x
                        };
                        let _ = builder.text_styled(
                            format!("activity-if-guard:{label_id}:{i}"),
                            guard_x,
                            diamond_mid - (guard_m.height - guard_m.ascent),
                            std::slice::from_ref(guard),
                            "start",
                            11.0,
                            PLANTUML_PROFILE_BLACK,
                            Some("sans-serif"),
                            false,
                        );
                    }
                }
                let branch_bottom = branch_top + branch.height;
                if *merge_diamond {
                    line_geometry(
                        builder,
                        format!("activity-if-out:{label_id}:{i}:v"),
                        branch_center,
                        branch_bottom,
                        branch_center,
                        merge_mid,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                    let merge_tip = if branch_center < cx {
                        cx - 12.0
                    } else {
                        cx + 12.0
                    };
                    line_geometry(
                        builder,
                        format!("activity-if-out:{label_id}:{i}:h"),
                        branch_center,
                        merge_mid,
                        merge_tip,
                        merge_mid,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                    let head_pts = if branch_center < cx {
                        vec![
                            (merge_tip - 10.0, merge_mid - 4.0),
                            (merge_tip, merge_mid),
                            (merge_tip - 10.0, merge_mid + 4.0),
                            (merge_tip - 6.0, merge_mid),
                        ]
                    } else {
                        vec![
                            (merge_tip + 10.0, merge_mid - 4.0),
                            (merge_tip, merge_mid),
                            (merge_tip + 10.0, merge_mid + 4.0),
                            (merge_tip + 6.0, merge_mid),
                        ]
                    };
                    let mut hg2 = BTreeMap::new();
                    hg2.insert("shape".to_string(), Attr::str("polygon"));
                    hg2.insert("points".to_string(), points_attr(&head_pts));
                    builder.shape_geometry_styled(
                        format!("activity-if-out-head:{label_id}:{i}"),
                        hg2,
                        PLANTUML_PROFILE_INK,
                        PLANTUML_PROFILE_INK,
                        1.0,
                        &[],
                    );
                } else if let Some(goto_name) = branch_goto.get(i).and_then(|g| g.as_deref()) {
                    let goto_y = top + block.height;
                    line_geometry(
                        builder,
                        format!("activity-if-goto:{label_id}:{i}:h"),
                        branch_center,
                        goto_y,
                        cx,
                        goto_y,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                    if let Some(&label_y) = labels.get(goto_name) {
                        line_geometry(
                            builder,
                            format!("activity-if-goto:{label_id}:{i}:up"),
                            cx,
                            label_y,
                            cx,
                            goto_y,
                            PLANTUML_PROFILE_INK,
                            1.0,
                        );
                    }
                    line_geometry(
                        builder,
                        format!("activity-if-goto:{label_id}:{i}:v"),
                        branch_center,
                        branch_bottom,
                        branch_center,
                        goto_y,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                    activity_arrowhead_at(
                        builder,
                        format!("activity-if-goto:{label_id}:{i}:head"),
                        branch_center,
                        branch_bottom,
                        branch_center,
                        goto_y,
                    );
                } else if branch_break.get(i).copied().unwrap_or(false) {
                } else {
                    let merge_mid_y = top + block.height + 5.0;
                    let next_top = top + block.height + 20.0;
                    line_geometry(
                        builder,
                        format!("activity-if-clean:{label_id}:{i}:v0"),
                        branch_center,
                        branch_bottom,
                        branch_center,
                        merge_mid_y,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                    line_geometry(
                        builder,
                        format!("activity-if-clean:{label_id}:{i}:h"),
                        branch_center,
                        merge_mid_y,
                        cx,
                        merge_mid_y,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                    let exit_id = *ids;
                    *ids += 1;
                    arrows.push((
                        format!("activity-if-clean-exit:{exit_id}"),
                        cx,
                        merge_mid_y,
                        next_top,
                    ));
                }
            }
            if !*merge_diamond && branches.len() == 1 {
                let else_x = cx + half + 12.0;
                let merge_y = top + block.height;
                let next_top = top + block.height + 20.0;
                line_geometry(
                    builder,
                    format!("activity-if-impl-else:{label_id}:0"),
                    cx + half,
                    diamond_mid,
                    else_x,
                    diamond_mid,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                let tip = merge_y - 26.0;
                let em_points = [
                    (else_x - 4.0, tip - 10.0),
                    (else_x, tip),
                    (else_x + 4.0, tip - 10.0),
                    (else_x, tip - 6.0),
                ];
                let mut em_geometry = BTreeMap::new();
                em_geometry.insert("shape".to_string(), Attr::str("polygon"));
                em_geometry.insert("points".to_string(), points_attr(&em_points));
                builder.shape_geometry_styled(
                    format!("activity-if-impl-else:{label_id}:em"),
                    em_geometry,
                    PLANTUML_PROFILE_INK,
                    PLANTUML_PROFILE_INK,
                    1.0,
                    &[],
                );
                line_geometry(
                    builder,
                    format!("activity-if-impl-else:{label_id}:1"),
                    else_x,
                    diamond_mid,
                    else_x,
                    merge_y,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                line_geometry(
                    builder,
                    format!("activity-if-impl-else:{label_id}:2"),
                    else_x,
                    merge_y,
                    cx,
                    merge_y,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                let exit_id = *ids;
                *ids += 1;
                arrows.push((
                    format!("activity-if-impl-exit:{exit_id}"),
                    cx,
                    merge_y,
                    next_top,
                ));
            }
        }
        ActivityBlockKind::While {
            index,
            body,
            diamond_width,
            is_label,
            endwhile_label,
            has_exit,
        } => {
            let half = diamond_width / 2.0;
            let diamond_top = top;
            let diamond_mid = top + 12.0;
            let diamond_bottom = top + 24.0;
            let points = [
                (cx - half + 12.0, diamond_top),
                (cx + half - 12.0, diamond_top),
                (cx + half, diamond_mid),
                (cx + half - 12.0, diamond_bottom),
                (cx - half + 12.0, diamond_bottom),
                (cx - half, diamond_mid),
            ];
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("polygon"));
            geometry.insert("points".to_string(), points_attr(&points));
            builder.shape_geometry_styled(
                format!("activity-while-diamond:{}", *ids),
                geometry,
                PLANTUML_PROFILE_PANEL,
                PLANTUML_PROFILE_INK,
                0.5,
                &[],
            );
            let cond = nodes[*index].label.trim();
            let cond_w = activity_action_line_width(metrics, cond, 11.0).max(24.0);
            let cond_m = metrics
                .inner()
                .measure_with_family("", "SansSerif", 11.0, false, false);
            let cond_line_h = cond_m.height;
            let cond_ascent = cond_m.ascent;
            let _ = builder.text_styled(
                format!("activity-while-cond:{}", *ids),
                cx - cond_w / 2.0,
                diamond_top + (24.0 - cond_line_h) / 2.0 + cond_ascent,
                &[cond.to_string()],
                "start",
                11.0,
                PLANTUML_PROFILE_BLACK,
                Some("sans-serif"),
                false,
            );
            let body_top = top + 54.0;
            let body_bottom = match body {
                Some(body) => {
                    activity_render_block(
                        body,
                        cx,
                        body_top,
                        nodes,
                        metrics,
                        builder,
                        ids,
                        arrows, labels,
            );
                    let arrow_id = *ids;
                    *ids += 1;
                    arrows.push((
                        format!("activity-while-down:{arrow_id}"),
                        cx,
                        diamond_bottom,
                        body_top + body.entry_offset,
                    ));
                    body_top + body.height
                }
                None => diamond_bottom,
            };
            let label_m = metrics
                .inner()
                .measure_with_family("", "SansSerif", 11.0, false, false);
            let label_shift = label_m.ascent - label_m.height / 2.0;
            if let Some(label) = is_label
                && !label.is_empty()
            {
                let _ = builder.text_styled(
                    format!("activity-while-is-label:{}", *ids),
                    cx + 4.0,
                    diamond_bottom + 6.8 + label_shift,
                    std::slice::from_ref(label),
                    "start",
                    11.0,
                    PLANTUML_PROFILE_BLACK,
                    Some("sans-serif"),
                    false,
                );
            }
            if let Some(body) = body {
                let while_cy = diamond_mid;
                let while_right = cx + half;
                let body_right_rel = body.width / 2.0 - body.anchor_shift;
                let max_right = while_right.max(cx + body_right_rel);
                let loop_x = max_right + 12.0;
                line_geometry(
                    builder,
                    format!("activity-while-loop:{}:0", *ids),
                    cx,
                    body_bottom,
                    cx,
                    body_bottom + 10.0,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                line_geometry(
                    builder,
                    format!("activity-while-loop:{}:1", *ids),
                    cx,
                    body_bottom + 10.0,
                    loop_x,
                    body_bottom + 10.0,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                line_geometry(
                    builder,
                    format!("activity-while-loop:{}:2", *ids),
                    loop_x,
                    body_bottom + 10.0,
                    loop_x,
                    while_cy,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                line_geometry(
                    builder,
                    format!("activity-while-loop:{}:3", *ids),
                    loop_x,
                    while_cy,
                    while_right,
                    while_cy,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                let up_y = (body_bottom + 10.0 + while_cy) / 2.0;
                let up_points = [
                    (loop_x - 4.0, up_y + 10.0),
                    (loop_x, up_y),
                    (loop_x + 4.0, up_y + 10.0),
                    (loop_x, up_y + 6.0),
                ];
                let mut up_geometry = BTreeMap::new();
                up_geometry.insert("shape".to_string(), Attr::str("polygon"));
                up_geometry.insert("points".to_string(), points_attr(&up_points));
                builder.shape_geometry_styled(
                    format!("activity-while-loop:{}:up", *ids),
                    up_geometry,
                    PLANTUML_PROFILE_INK,
                    PLANTUML_PROFILE_INK,
                    1.0,
                    &[],
                );
                activity_arrowhead_at(
                    builder,
                    format!("activity-while-loop:{}:end", *ids),
                    loop_x,
                    while_cy,
                    while_right,
                    while_cy,
                );
            }
            if *has_exit {
                let while_left = cx - half;
                let exit_left_x = (while_left - 12.0).max(10.0);
                let merge_y = body_bottom + 20.0;
                line_geometry(
                    builder,
                    format!("activity-while-exit:{}:0", *ids),
                    while_left,
                    diamond_mid,
                    exit_left_x,
                    diamond_mid,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                let arrow_tip_y = merge_y - 26.0;
                let emphasize = [
                    (exit_left_x - 4.0, arrow_tip_y - 10.0),
                    (exit_left_x, arrow_tip_y),
                    (exit_left_x + 4.0, arrow_tip_y - 10.0),
                    (exit_left_x, arrow_tip_y - 4.0),
                ];
                let mut em_geometry = BTreeMap::new();
                em_geometry.insert("shape".to_string(), Attr::str("polygon"));
                em_geometry.insert("points".to_string(), points_attr(&emphasize));
                builder.shape_geometry_styled(
                    format!("activity-while-exit:{}:em", *ids),
                    em_geometry,
                    PLANTUML_PROFILE_INK,
                    PLANTUML_PROFILE_INK,
                    1.0,
                    &[],
                );
                line_geometry(
                    builder,
                    format!("activity-while-exit:{}:1", *ids),
                    exit_left_x,
                    diamond_mid,
                    exit_left_x,
                    merge_y,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                line_geometry(
                    builder,
                    format!("activity-while-exit:{}:2", *ids),
                    exit_left_x,
                    merge_y,
                    cx,
                    merge_y,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                if let Some(label) = endwhile_label
                    && !label.is_empty()
                {
                    let label_w = text_width(metrics, label, "SansSerif", 11.0, false, false);
                    let _ = builder.text_styled(
                        format!("activity-while-exit-label:{}", *ids),
                        while_left - label_w,
                        diamond_mid - 6.1 + label_shift,
                        std::slice::from_ref(label),
                        "start",
                        11.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("sans-serif"),
                        false,
                    );
                }
            }
        }
        ActivityBlockKind::Switch {
            index,
            branches,
            offsets,
            guards,
            diamond_width,
            case_top_offset,
            merge_top_offset,
        } => {
            let half = diamond_width / 2.0;
            let diamond_top = top;
            let diamond_mid = top + 12.0;
            let diamond_bottom = top + 24.0;
            let points = [
                (cx - half + 12.0, diamond_top),
                (cx + half - 12.0, diamond_top),
                (cx + half, diamond_mid),
                (cx + half - 12.0, diamond_bottom),
                (cx - half + 12.0, diamond_bottom),
                (cx - half, diamond_mid),
            ];
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("polygon"));
            geometry.insert("points".to_string(), points_attr(&points));
            builder.shape_geometry_styled(
                format!("activity-switch-diamond:{}", *ids),
                geometry,
                PLANTUML_PROFILE_PANEL,
                PLANTUML_PROFILE_INK,
                0.5,
                &[],
            );
            let cond = nodes[*index].label.trim();
            let cond_w = activity_action_line_width(metrics, cond, 11.0).max(24.0);
            let cond_m = metrics
                .inner()
                .measure_with_family("", "SansSerif", 11.0, false, false);
            let _ = builder.text_styled(
                format!("activity-switch-cond:{}", *ids),
                cx - cond_w / 2.0,
                diamond_top + (24.0 - cond_m.height) / 2.0 + cond_m.ascent,
                &[cond.to_string()],
                "start",
                11.0,
                PLANTUML_PROFILE_BLACK,
                Some("sans-serif"),
                false,
            );
            let case_top = top + case_top_offset;
            let merge_top = top + merge_top_offset;
            let merge_mid = merge_top + 12.0;
            for (i, branch) in branches.iter().enumerate() {
                let branch_cx = cx + offsets[i];
                activity_render_block(
                    branch,
                    branch_cx,
                    case_top,
                    nodes,
                    metrics,
                    builder,
                    ids,
                    arrows, labels,
            );
            }
            let merge_points = [
                (cx, merge_top),
                (cx + 12.0, merge_mid),
                (cx, merge_top + 24.0),
                (cx - 12.0, merge_mid),
            ];
            let mut merge_geometry = BTreeMap::new();
            merge_geometry.insert("shape".to_string(), Attr::str("polygon"));
            merge_geometry.insert("points".to_string(), points_attr(&merge_points));
            builder.shape_geometry_styled(
                format!("activity-switch-merge:{}", *ids),
                merge_geometry,
                PLANTUML_PROFILE_PANEL,
                PLANTUML_PROFILE_INK,
                0.5,
                &[],
            );
            let label_m = metrics
                .inner()
                .measure_with_family("", "SansSerif", 11.0, false, false);
            let label_shift = label_m.ascent - label_m.height / 2.0;
            let n = branches.len();
            for (i, branch) in branches.iter().enumerate() {
                let branch_cx = cx + offsets[i];
                let is_middle = !(n > 1 && (i == 0 || i == n - 1));
                let (start_x, start_y) = if n > 1 && i == 0 {
                    (cx - half, diamond_mid)
                } else if n > 1 && i == n - 1 {
                    (cx + half, diamond_mid)
                } else {
                    (cx, diamond_bottom)
                };
                let entry_points = if is_middle && n > 2 {
                    let stub_y = start_y + 12.0;
                    vec![
                        (start_x, start_y),
                        (start_x, stub_y),
                        (branch_cx, stub_y),
                        (branch_cx, case_top),
                    ]
                } else {
                    vec![
                        (start_x, start_y),
                        (branch_cx, start_y),
                        (branch_cx, case_top),
                    ]
                };
                for (j, pair) in entry_points.windows(2).enumerate() {
                    line_geometry(
                        builder,
                        format!("activity-switch-entry:{}:{i}:{j}", *ids),
                        pair[0].0,
                        pair[0].1,
                        pair[1].0,
                        pair[1].1,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                }
                if entry_points.len() >= 2 {
                    let a = entry_points[entry_points.len() - 2];
                    let b = entry_points[entry_points.len() - 1];
                    activity_arrowhead_at(
                        builder,
                        format!("activity-switch-entry-head:{}:{i}", *ids),
                        a.0,
                        a.1,
                        b.0,
                        b.1,
                    );
                }
                if let Some(Some(label)) = guards.get(i)
                    && !label.is_empty()
                {
                    let _ = builder.text_styled(
                        format!("activity-switch-case-label:{}:{i}", *ids),
                        branch_cx,
                        case_top - 24.0 + label_shift,
                        std::slice::from_ref(label),
                        "start",
                        11.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("sans-serif"),
                        false,
                    );
                }
                let origin_y = case_top + branch.height;
                let (md_x, md_y) = if n > 1 && i == 0 {
                    (cx - 12.0, merge_mid)
                } else if n > 1 && i == n - 1 {
                    (cx + 12.0, merge_mid)
                } else {
                    (cx, merge_top)
                };
                let merge_edge_points = if is_middle {
                    let stub_y = origin_y + 5.0;
                    vec![
                        (branch_cx, origin_y),
                        (branch_cx, stub_y),
                        (md_x, stub_y),
                        (md_x, md_y),
                    ]
                } else {
                    vec![
                        (branch_cx, origin_y),
                        (branch_cx, md_y),
                        (md_x, md_y),
                    ]
                };
                for (j, pair) in merge_edge_points.windows(2).enumerate() {
                    line_geometry(
                        builder,
                        format!("activity-switch-merge-line:{}:{i}:{j}", *ids),
                        pair[0].0,
                        pair[0].1,
                        pair[1].0,
                        pair[1].1,
                        PLANTUML_PROFILE_INK,
                        1.0,
                    );
                }
                if merge_edge_points.len() >= 2 {
                    let a = merge_edge_points[merge_edge_points.len() - 2];
                    let b = merge_edge_points[merge_edge_points.len() - 1];
                    activity_arrowhead_at(
                        builder,
                        format!("activity-switch-merge-head:{}:{i}", *ids),
                        a.0,
                        a.1,
                        b.0,
                        b.1,
                    );
                }
            }
        }
        ActivityBlockKind::Repeat {
            index,
            hex_index,
            body,
            hex_width,
            hex_height,
            hex_top_offset,
            south_extra,
            is_label,
            not_label,
            backward,
            backward_top_offset,
            has_if,
            has_break,
            exit_top_offset,
            up_arrow_offset,
        } => {
            let _ = index;
            let diamond_mid = top + 12.0;
            let diamond_points = [
                (cx, top),
                (cx + 12.0, diamond_mid),
                (cx, top + 24.0),
                (cx - 12.0, diamond_mid),
            ];
            let mut diamond_geometry = BTreeMap::new();
            diamond_geometry.insert("shape".to_string(), Attr::str("polygon"));
            diamond_geometry.insert("points".to_string(), points_attr(&diamond_points));
            builder.shape_geometry_styled(
                format!("activity-repeat-diamond:{}", *ids),
                diamond_geometry,
                PLANTUML_PROFILE_PANEL,
                PLANTUML_PROFILE_INK,
                0.5,
                &[],
            );
            let mut body_bottom = None;
            if let Some(body) = body {
                let body_top = top + 44.0;
                activity_render_block(
                    body,
                    cx,
                    body_top,
                    nodes,
                    metrics,
                    builder,
                    ids,
                    arrows, labels,
            );
                let arrow_id = *ids;
                *ids += 1;
                arrows.push((
                    format!("activity-repeat-first:{arrow_id}"),
                    cx,
                    top + 24.0,
                    body_top + body.entry_offset,
                ));
                body_bottom = Some(body_top + body.exit_offset);
            }
            let hex = &nodes[*hex_index];
            let half = hex_width / 2.0;
            let hex_top = top + hex_top_offset;
            let hex_mid = hex_top + hex_height / 2.0;
            let hex_bottom = hex_top + hex_height;
            if let Some(body_bottom) = body_bottom {
                let arrow_id = *ids;
                *ids += 1;
                arrows.push((
                    format!("activity-repeat-to-hex:{arrow_id}"),
                    cx,
                    body_bottom,
                    hex_top,
                ));
            }
            let hex_points = [
                (cx - half + 12.0, hex_top),
                (cx + half - 12.0, hex_top),
                (cx + half, hex_mid),
                (cx + half - 12.0, hex_bottom),
                (cx - half + 12.0, hex_bottom),
                (cx - half, hex_mid),
            ];
            let mut hex_geometry = BTreeMap::new();
            hex_geometry.insert("shape".to_string(), Attr::str("polygon"));
            hex_geometry.insert("points".to_string(), points_attr(&hex_points));
            builder.shape_geometry_styled(
                format!("activity-repeat-hex:{}", *ids),
                hex_geometry,
                PLANTUML_PROFILE_PANEL,
                PLANTUML_PROFILE_INK,
                0.5,
                &[],
            );
            let cond = hex.label.trim();
            let cond_w = if cond.is_empty() {
                0.0
            } else {
                text_width(metrics, cond, "SansSerif", 11.0, false, false)
            };
            let label_m = metrics
                .inner()
                .measure_with_family("", "SansSerif", 11.0, false, false);
            if !cond.is_empty() {
                let _ = builder.text_styled(
                    format!("activity-repeat-cond:{}", *ids),
                    cx - cond_w / 2.0,
                    hex_top + (hex_height - label_m.height) / 2.0 + label_m.ascent,
                    &[cond.to_string()],
                    "start",
                    11.0,
                    PLANTUML_PROFILE_BLACK,
                    Some("sans-serif"),
                    false,
                );
            }
            if let Some(label) = is_label
                && !label.is_empty()
            {
                let normalized = label.replace("\\n", "\n");
                let lines: Vec<&str> = normalized.split('\n').collect();
                let total_h = label_m.height * lines.len() as f64;
                let east_top = hex_mid - total_h;
                for (li, line) in lines.iter().enumerate() {
                    let baseline = east_top + label_m.ascent + label_m.height * li as f64;
                    let display = if line.is_empty() { "\u{00a0}" } else { *line };
                    let _ = builder.text_styled(
                        format!("activity-repeat-east:{}:{li}", *ids),
                        cx + half,
                        baseline,
                        &[display.to_string()],
                        "start",
                        11.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("sans-serif"),
                        false,
                    );
                }
            }
            if let Some(label) = not_label
                && !label.is_empty()
            {
                for (li, line) in label.split('\n').enumerate() {
                    let _ = builder.text_styled(
                        format!("activity-repeat-south:{}:{li}", *ids),
                        cx + 4.0,
                        hex_bottom + label_m.ascent + label_m.height * li as f64,
                        &[line.to_string()],
                        "start",
                        11.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("sans-serif"),
                        false,
                    );
                }
            }
            let _ = south_extra;
            let body_right_rel = body
                .as_ref()
                .map(|b| (b.width / 2.0 - b.anchor_shift).max(0.0))
                .unwrap_or(0.0)
                .max(hex_width / 2.0);
            if let Some(backward_block) = backward {
                let box_left = cx + body_right_rel + 10.0;
                let box_cx = box_left + backward_block.width / 2.0;
                let box_top = top + backward_top_offset;
                activity_render_block(
                    backward_block,
                    box_cx,
                    box_top,
                    nodes,
                    metrics,
                    builder,
                    ids,
                    arrows, labels,
            );
                let hex_right = cx + half;
                let p0 = (hex_right, hex_mid);
                let p1 = (box_cx, hex_mid);
                let p2 = (box_cx, box_top + backward_block.height);
                line_geometry(
                    builder,
                    format!("activity-repeat-back1:{}:0", *ids),
                    p0.0,
                    p0.1,
                    p1.0,
                    p1.1,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                line_geometry(
                    builder,
                    format!("activity-repeat-back1:{}:1", *ids),
                    p1.0,
                    p1.1,
                    p2.0,
                    p2.1,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                activity_arrowhead_at(
                    builder,
                    format!("activity-repeat-back1:{}:head", *ids),
                    p1.0,
                    p1.1,
                    p2.0,
                    p2.1,
                );
                let q0 = (box_cx, box_top);
                let q1 = (box_cx, top + 12.0);
                let q2 = (cx + 12.0, top + 12.0);
                line_geometry(
                    builder,
                    format!("activity-repeat-back2:{}:0", *ids),
                    q0.0,
                    q0.1,
                    q1.0,
                    q1.1,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                line_geometry(
                    builder,
                    format!("activity-repeat-back2:{}:1", *ids),
                    q1.0,
                    q1.1,
                    q2.0,
                    q2.1,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                activity_arrowhead_at(
                    builder,
                    format!("activity-repeat-back2:{}:head", *ids),
                    q1.0,
                    q1.1,
                    q2.0,
                    q2.1,
                );
            } else {
                let extra = if *has_if { 12.0 } else { 0.0 };
                let loop_x = cx + body_right_rel + 12.0 + extra;
                let hex_right = cx + half;
                line_geometry(
                    builder,
                    format!("activity-repeat-loop:{}:0", *ids),
                    hex_right,
                    hex_mid,
                    loop_x,
                    hex_mid,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                let up_y = top + up_arrow_offset;
                let up_points = [
                    (loop_x - 4.0, up_y + 10.0),
                    (loop_x, up_y),
                    (loop_x + 4.0, up_y + 10.0),
                    (loop_x, up_y + 6.0),
                ];
                let mut up_geometry = BTreeMap::new();
                up_geometry.insert("shape".to_string(), Attr::str("polygon"));
                up_geometry.insert("points".to_string(), points_attr(&up_points));
                builder.shape_geometry_styled(
                    format!("activity-repeat-loop:{}:up", *ids),
                    up_geometry,
                    PLANTUML_PROFILE_INK,
                    PLANTUML_PROFILE_INK,
                    1.0,
                    &[],
                );
                line_geometry(
                    builder,
                    format!("activity-repeat-loop:{}:1", *ids),
                    loop_x,
                    hex_mid,
                    loop_x,
                    top + 12.0,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                line_geometry(
                    builder,
                    format!("activity-repeat-loop:{}:2", *ids),
                    loop_x,
                    top + 12.0,
                    cx + 12.0,
                    top + 12.0,
                    PLANTUML_PROFILE_INK,
                    1.0,
                );
                activity_arrowhead_at(
                    builder,
                    format!("activity-repeat-loop:{}:head", *ids),
                    loop_x,
                    top + 12.0,
                    cx + 12.0,
                    top + 12.0,
                );
            }
            if *has_break {
                let exit_top = top + exit_top_offset;
                let exit_mid = exit_top + 12.0;
                let exit_points = [
                    (cx, exit_top),
                    (cx + 12.0, exit_mid),
                    (cx, exit_top + 24.0),
                    (cx - 12.0, exit_mid),
                ];
                let mut exit_geometry = BTreeMap::new();
                exit_geometry.insert("shape".to_string(), Attr::str("polygon"));
                exit_geometry.insert("points".to_string(), points_attr(&exit_points));
                builder.shape_geometry_styled(
                    format!("activity-repeat-exit:{}", *ids),
                    exit_geometry,
                    PLANTUML_PROFILE_PANEL,
                    PLANTUML_PROFILE_INK,
                    0.5,
                    &[],
                );
                let exit_arrow_id = *ids;
                *ids += 1;
                arrows.push((
                    format!("activity-repeat-to-exit:{exit_arrow_id}"),
                    cx,
                    hex_bottom,
                    exit_top,
                ));
                let mut points = Vec::new();
                if let Some(body) = body {
                    activity_collect_break_points(
                        body,
                        cx,
                        top + 44.0,
                        nodes,
                        &mut points,
                    );
                }
                for (bi, (from_cx, from_bottom)) in points.iter().enumerate() {
                    let break_y = from_bottom + 6.515625;
                    let left_x = 10.0;
                    let exit_left = cx - 12.0;
                    let path = [
                        (*from_cx, *from_bottom),
                        (*from_cx, break_y),
                        (left_x, break_y),
                        (left_x, exit_mid),
                        (exit_left, exit_mid),
                    ];
                    for (j, pair) in path.windows(2).enumerate() {
                        line_geometry(
                            builder,
                            format!("activity-repeat-break:{}:{bi}:{j}", *ids),
                            pair[0].0,
                            pair[0].1,
                            pair[1].0,
                            pair[1].1,
                            PLANTUML_PROFILE_INK,
                            1.0,
                        );
                    }
                    activity_arrowhead_at(
                        builder,
                        format!("activity-repeat-break:{}:{bi}:head", *ids),
                        left_x,
                        exit_mid,
                        exit_left,
                        exit_mid,
                    );
                }
            }
        }
    }
}


fn materialize_activity_swimlanes(
    nodes: &[ActivityNode],
    start: usize,
    swimlanes: &[(String, String)],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if swimlanes.is_empty() {
        return None;
    }
    let mut flow: Vec<usize> = Vec::new();
    let mut current = Some(start);
    while let Some(index) = current {
        if flow.len() > nodes.len() {
            return None;
        }
        flow.push(index);
        let node = &nodes[index];
        if !matches!(node.kind.as_str(), "start" | "stop" | "action") {
            return None;
        }
        if node.children.len() > 1 {
            return None;
        }
        current = node.children.first().copied();
    }
    if flow.len() != nodes.len() {
        return None;
    }
    let lane_index: BTreeMap<&str, usize> = swimlanes
        .iter()
        .enumerate()
        .map(|(index, (id, _))| (id.as_str(), index))
        .collect();
    let mut node_lanes = Vec::with_capacity(nodes.len());
    for node in nodes {
        let lane = node
            .parent
            .as_deref()
            .and_then(|parent| lane_index.get(parent).copied())
            .unwrap_or(0);
        node_lanes.push(lane);
    }

    const SWIMLANE_FONT: f64 = 18.0;
    let header_asc = font_ascent(metrics, "SansSerif", SWIMLANE_FONT, false, false);
    let header_box_h = metrics
        .inner()
        .measure_with_family("", "SansSerif", SWIMLANE_FONT, false, false)
        .height;
    let header_desc = header_box_h - header_asc;
    let header_top_layout = 2019.0 / 2048.0 * SWIMLANE_FONT;
    let header_height = header_top_layout + header_asc + header_desc;
    let title_widths: Vec<f64> = swimlanes
        .iter()
        .map(|(_, title)| text_width(metrics, title, "SansSerif", SWIMLANE_FONT, false, false))
        .collect();
    let blocks: Vec<ActivityBlock> = (0..nodes.len())
        .map(|index| activity_block_node(index, nodes, metrics))
        .collect();
    let mut lane_content_w = vec![0.0_f64; swimlanes.len()];
    for (node_index, block) in blocks.iter().enumerate() {
        let lane = node_lanes[node_index].min(swimlanes.len() - 1);
        lane_content_w[lane] = lane_content_w[lane].max(block.width);
    }
    let mut lane_widths = Vec::with_capacity(swimlanes.len());
    for (index, title_w) in title_widths.iter().enumerate() {
        let header_w = title_w + 10.0;
        let content_w = lane_content_w[index];
        let content_with_div = if content_w > header_w {
            content_w + 10.0
        } else {
            content_w
        };
        lane_widths.push(header_w.max(content_with_div));
    }
    let mut lane_x = Vec::with_capacity(swimlanes.len());
    let mut x = 15.0_f64;
    for width in &lane_widths {
        lane_x.push(x);
        x += *width;
    }
    let lane_centers: Vec<f64> = lane_x
        .iter()
        .zip(lane_widths.iter())
        .map(|(left, width)| left + width / 2.0 + 1.0)
        .collect();

    let mut ids = 0usize;
    let mut arrows = Vec::new();
    let mut labels: BTreeMap<String, f64> = BTreeMap::new();
    let mut placements: Vec<(f64, f64)> = Vec::with_capacity(flow.len());
    let mut y = header_height;
    for &node_index in &flow {
        let block = &blocks[node_index];
        let lane = node_lanes[node_index].min(lane_centers.len() - 1);
        let cx = lane_centers[lane];
        placements.push((cx, y));
        activity_render_block(
            block,
            cx,
            y,
            nodes,
            metrics,
            builder,
            &mut ids,
            &mut arrows,
            &mut labels,
        );
        y += block.height + 20.0;
    }
    let mut content_bottom = 0.0_f64;
    for (&node_index, &(cx, top)) in flow.iter().zip(placements.iter()) {
        content_bottom = content_bottom.max(top + blocks[node_index].height);
        let _ = cx;
    }

    let header_top = header_top_layout - 5.0;
    let titles_height = header_asc + header_desc;
    if let (Some(first_x), Some(last_x), Some(last_width)) =
        (lane_x.first(), lane_x.last(), lane_widths.last())
    {
        builder.shape_typed_styled(
            "activity-swimlane-title-bg".to_string(),
            "rect",
            *first_x,
            header_top,
            last_x + last_width - first_x + 1.86083984375,
            titles_height,
            "none",
            "none",
            1.0,
            &[],
        );
    }
    for (index, _) in swimlanes.iter().enumerate() {
        let left = lane_x[index];
        let right = left + lane_widths[index];
        line_geometry(
            builder,
            format!("activity-swimlane-divider:{index}"),
            left,
            header_top,
            left,
            content_bottom,
            PLANTUML_PROFILE_BLACK,
            1.5,
        );
        if index + 1 == swimlanes.len() {
            line_geometry(
                builder,
                "activity-swimlane-divider:right".to_string(),
                right,
                header_top,
                right,
                content_bottom,
                PLANTUML_PROFILE_BLACK,
                1.5,
            );
        }
    }
    for (step, pair) in flow.windows(2).enumerate() {
        let from_node = pair[0];
        let to_node = pair[1];
        let (from_cx, from_y) = placements[step];
        let (to_cx, to_y) = placements[step + 1];
        let from_bottom = from_y + blocks[from_node].height;
        let arrow_id = format!("activity-arrow:swimlane:{step}");
        if (from_cx - to_cx).abs() < 1e-6 {
            activity_arrow(builder, &arrow_id, from_cx, from_bottom, to_y);
            let _ = to_node;
        } else {
            let mid_y = from_bottom + 5.0;
            line_geometry(
                builder,
                format!("{arrow_id}:v1"),
                from_cx,
                from_bottom,
                from_cx,
                mid_y,
                PLANTUML_PROFILE_INK,
                1.0,
            );
            line_geometry(
                builder,
                format!("{arrow_id}:h"),
                from_cx,
                mid_y,
                to_cx,
                mid_y,
                PLANTUML_PROFILE_INK,
                1.0,
            );
            line_geometry(
                builder,
                format!("{arrow_id}:v2"),
                to_cx,
                mid_y,
                to_cx,
                to_y,
                PLANTUML_PROFILE_INK,
                1.0,
            );
            let points = [
                (to_cx - 4.0, to_y - 10.0),
                (to_cx, to_y),
                (to_cx + 4.0, to_y - 10.0),
                (to_cx, to_y - 6.0),
            ];
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("polygon"));
            geometry.insert("points".to_string(), points_attr(&points));
            builder.shape_geometry_styled(
                format!("{arrow_id}:head"),
                geometry,
                PLANTUML_PROFILE_INK,
                PLANTUML_PROFILE_INK,
                1.0,
                &[],
            );
        }
    }

    for (index, (_, title)) in swimlanes.iter().enumerate() {
        let left = lane_x[index];
        let title_w = title_widths[index];
        let label_x = left + 5.0 + ((lane_widths[index] - 10.0) - title_w) / 2.0;
        let _ = builder.text_styled(
            format!("activity-swimlane-title:{index}"),
            label_x,
            header_top + header_asc,
            std::slice::from_ref(title),
            "start",
            SWIMLANE_FONT,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }

    let mut max_x = 0.0_f64;
    for (index, left) in lane_x.iter().enumerate() {
        max_x = max_x.max(*left + lane_widths[index]);
    }
    for (&node_index, &(cx, top)) in flow.iter().zip(placements.iter()) {
        let block = &blocks[node_index];
        max_x = max_x.max(cx + block.width / 2.0);
        content_bottom = content_bottom.max(top + block.height);
    }
    let total_w = max_x + 7.0 + 12.0;
    let total_h = content_bottom + 7.0 + 4.0;
    Some((canvas_dim(total_w), canvas_dim(total_h)))
}

pub(crate) fn materialize_activity_profile(
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let mut clusters: BTreeMap<String, (String, String)> = BTreeMap::new();
    for op in ops {
        if op.name != "diagram.cluster" {
            continue;
        }
        let Some(id) = op_str(op, "id") else {
            continue;
        };
        let kind = op_dict(op, "plantuml")
            .and_then(|map| dict_str(map, "kind"))
            .unwrap_or("");
        if kind != "partition" && kind != "swimlane" {
            return None;
        }
        clusters.insert(
            id.to_string(),
            (
                kind.to_string(),
                op_str(op, "label").unwrap_or("").to_string(),
            ),
        );
    }
    let mut nodes: Vec<ActivityNode> = Vec::new();
    let mut value_to_index: BTreeMap<drawing_ir::ValueId, usize> = BTreeMap::new();
    for op in ops {
        if op.name != "diagram.node" {
            continue;
        }
        let Some(activity) = op_dict(op, "activity") else {
            return None;
        };
        let Some(kind) = dict_str(activity, "kind") else {
            return None;
        };
        if !matches!(
            kind,
            "start" | "stop" | "action" | "backward" | "fork" | "join" | "decision" | "merge"
                | "loop"
        ) {
            return None;
        }
        let index = nodes.len();
        nodes.push(ActivityNode {
            kind: kind.to_string(),
            label: op_str(op, "label").unwrap_or("").to_string(),
            parent: op_str(op, "parent_id").map(str::to_string),
            children: Vec::new(),
            guards: Vec::new(),
            loop_kind: dict_str(activity, "loop_kind").map(str::to_string),
            is_label: dict_str(activity, "is_label").map(str::to_string),
            endwhile_label: dict_str(activity, "endwhile_label").map(str::to_string),
            body_start: match activity.get("body_start") {
                Some(Attr::Int(index)) if *index >= 0 => usize::try_from(*index).ok(),
                _ => None,
            },
            is_switch: dict_str(activity, "decision_kind") == Some("switch"),
            switch_merge: match activity.get("switch_merge") {
                Some(Attr::Int(index)) if *index >= 0 => usize::try_from(*index).ok(),
                _ => None,
            },
            repeat_end: match activity.get("repeat_end") {
                Some(Attr::Int(index)) if *index >= 0 => usize::try_from(*index).ok(),
                _ => None,
            },
            backward: match activity.get("backward") {
                Some(Attr::Int(index)) if *index >= 0 => usize::try_from(*index).ok(),
                _ => None,
            },
            not_label: dict_str(activity, "not_label").map(str::to_string),
            label_after: dict_str(activity, "label_after").map(str::to_string),
            goto_target: dict_str(activity, "goto_target").map(str::to_string),
            is_break: matches!(activity.get("break_target"), Some(Attr::Bool(true))),
        });
        if let Some((value, _)) = op.results.first() {
            value_to_index.insert(*value, index);
        }
    }
    if nodes.is_empty() {
        return None;
    }
    let mut starts = Vec::new();
    for op in ops {
        if op.name != "diagram.edge" {
            continue;
        }
        let activity = op_dict(op, "activity")?;
        if dict_str(activity, "kind") != Some("flow") {
            return None;
        }
        let from = value_to_index.get(op.operands.first()?)?;
        let to = value_to_index.get(op.operands.get(1)?)?;
        let guard = dict_str(activity, "guard").map(str::to_string);
        if !nodes[*from].children.contains(to) {
            nodes[*from].children.push(*to);
            nodes[*from].guards.push(guard);
        }
        if nodes[*from].kind == "start" {
            starts.push(*from);
        }
    }
    let mut has_incoming = vec![false; nodes.len()];
    for node in &nodes {
        for &child in &node.children {
            if let Some(slot) = has_incoming.get_mut(child) {
                *slot = true;
            }
        }
    }
    let start = nodes
        .iter()
        .position(|n| n.kind == "start")
        .or_else(|| starts.first().copied())
        .or_else(|| {
            if nodes.iter().all(|n| n.kind == "action") {
                None
            } else {
                (0..nodes.len()).find(|&i| !has_incoming[i])
            }
        })?;
    let skinparams = activity_skinparams(ops);
    let _sprite_guard = crate::dialect::plantuml::sprite::activate_sprites(&skinparams);
    let mut swimlanes: Vec<(String, String)> = Vec::new();
    for op in ops {
        if op.name != "diagram.cluster" {
            continue;
        }
        let kind = op_dict(op, "plantuml")
            .and_then(|map| dict_str(map, "kind"))
            .unwrap_or("");
        if kind != "swimlane" {
            continue;
        }
        let Some(id) = op_str(op, "id") else {
            continue;
        };
        swimlanes.push((
            id.to_string(),
            op_str(op, "label").unwrap_or("").to_string(),
        ));
    }
    if !swimlanes.is_empty() {
        if let Some(result) = materialize_activity_swimlanes(
            &nodes,
            start,
            &swimlanes,
            metrics,
            builder,
        ) {
            return Some(result);
        }
    }
    let block = activity_layout_sequence(start, None, &nodes, &clusters, metrics, None)?;
    let mut title_offset_y = 0.0f64;
    let title = ops
        .iter()
        .find(|op| op.name == "plantuml.metadata")
        .and_then(|op| op_dict(op, "metadata"))
        .and_then(|metadata| dict_str(metadata, "title"))
        .map(str::to_string);
    if let Some(title) = title {
        let lines: Vec<String> = title.split('\n').map(str::to_string).collect();
        let mut text_w = 0.0f64;
        let mut line_h = 0.0f64;
        for line in &lines {
            let measured = metrics.inner().measure_with_family(line, "SansSerif", 14.0, true, false);
            text_w = text_w.max(measured.width);
            line_h = measured.height;
        }
        let text_h = line_h * lines.len().max(1) as f64;
        let title_dim_w = text_w + 21.0;
        let title_dim_h = text_h + 21.0;
        title_offset_y = title_dim_h;
        let body_w = block.width + 21.0;
        let after_title_w = body_w.max(title_dim_w);
        let title_x = ((after_title_w - 1.0 - title_dim_w) / 2.0).max(0.0) + 10.0;
        let ascent = font_ascent(metrics, "SansSerif", 14.0, true, false);
        let _ = builder.text_styled(
            "plantuml-title".to_string(),
            title_x,
            10.0 + 5.0 + 5.0 + ascent,
            &lines,
            "start",
            14.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            true,
        );
    }
    let left = 11.0;
    let top = 10.0 + title_offset_y;
    let cx = left + block.width / 2.0 + block.anchor_shift;
    let mut ids = 0usize;
    let mut arrows = Vec::new();
    let mut labels: BTreeMap<String, f64> = BTreeMap::new();
    activity_render_block(
        &block,
        cx,
        top,
        &nodes,
        metrics,
        builder,
        &mut ids,
        &mut arrows,
        &mut labels,
    );
    for (id, x, y1, y2) in arrows {
        activity_arrow(builder, &id, x, y1, y2);
    }
    Some((
        (block.width + 21.0).ceil().max(10.0),
        (block.height + 20.0 + title_offset_y).ceil().max(10.0),
    ))
}
