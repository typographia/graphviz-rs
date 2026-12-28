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
}

#[derive(Clone, Debug)]
struct ActivityBlock {
    width: f64,
    height: f64,
    entry_offset: f64,
    exit_offset: f64,
    anchor_shift: f64,
    kind: ActivityBlockKind,
}

struct ActivityNode {
    kind: String,
    label: String,
    parent: Option<String>,
    children: Vec<usize>,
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
        "action" => {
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
                    max_width = max_width.max(text_width(
                        metrics,
                        line.trim(),
                        "SansSerif",
                        12.0,
                        false,
                        false,
                    ));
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
    let height = children.iter().map(|c| c.height).sum::<f64>()
        + 20.0 * children.len().saturating_sub(1) as f64;
    ActivityBlock {
        width,
        height,
        entry_offset: 0.0,
        exit_offset: height,
        anchor_shift,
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
        kind: ActivityBlockKind::Fork {
            branches,
            branch_offsets: offsets,
            bar_width,
        },
    }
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
    let points = [
        (x - 4.0, y2 - 10.0),
        (x, y2),
        (x + 4.0, y2 - 10.0),
        (x, y2 - 6.0),
    ];
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("polygon"));
    geometry.insert("points".to_string(), points_attr(&points));
    builder.shape_geometry_styled(
        format!("{id}:head"),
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
                "action" => {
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
                        let _ = builder.text_styled(
                            format!("activity-text:{id}:{line_index}"),
                            x + 10.0 + x_offset,
                            top + 10.0 + ascent + y_cursor,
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
                _ => {}
            }
        }
        ActivityBlockKind::Sequence { children } => {
            let mut y = top;
            for (i, child) in children.iter().enumerate() {
                activity_render_block(child, cx, y, nodes, metrics, builder, ids, arrows);
                if i + 1 < children.len() {
                    let next = &children[i + 1];
                    let id = *ids;
                    *ids += 1;
                    arrows.push((
                        format!("activity-arrow:{id}"),
                        cx,
                        y + child.exit_offset,
                        y + child.height + 20.0 + next.entry_offset,
                    ));
                    y += child.height + 20.0;
                    let _ = next;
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
                    arrows,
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
                arrows,
            );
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
    let mut node_ids: BTreeMap<String, usize> = BTreeMap::new();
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
        if !matches!(kind, "start" | "stop" | "action" | "fork" | "join") {
            return None;
        }
        let id = op_str(op, "id")?;
        let index = nodes.len();
        nodes.push(ActivityNode {
            kind: kind.to_string(),
            label: op_str(op, "label").unwrap_or("").to_string(),
            parent: op_str(op, "parent_id").map(str::to_string),
            children: Vec::new(),
        });
        node_ids.insert(id.to_string(), index);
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
        if !nodes[*from].children.contains(to) {
            nodes[*from].children.push(*to);
        }
        if nodes[*from].kind == "start" {
            starts.push(*from);
        }
    }
    let start = nodes
        .iter()
        .position(|n| n.kind == "start")
        .or_else(|| starts.first().copied())?;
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
    activity_render_block(
        &block,
        cx,
        top,
        &nodes,
        metrics,
        builder,
        &mut ids,
        &mut arrows,
    );
    for (id, x, y1, y2) in arrows {
        activity_arrow(builder, &id, x, y1, y2);
    }
    Some((
        (block.width + 21.0).ceil().max(10.0),
        (block.height + 20.0 + title_offset_y).ceil().max(10.0),
    ))
}
