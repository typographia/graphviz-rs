//! PlantUML sequence diagram materializer (T-154 family split).

use super::*;
use crate::dialect::style::{
    PLANTUML_PROFILE_DIVIDER, PLANTUML_PROFILE_HANDWRITTEN_BG, PLANTUML_PROFILE_HANDWRITTEN_BORDER,
    PLANTUML_PROFILE_LEGEND_BG,
};

struct SequenceParticipant {
    lines: Vec<String>,
    kind: String,
    link: bool,
    width: f64,
    height: f64,
    fill: String,
    fill_opacity: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SequenceGate {
    LeftBorder,
    RightBorder,
    ShortLeft,
    ShortRight,
    ShortRightRtl,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SequenceArrowHead {
    Filled,
    Open,
    HalfTop,
    HalfBottom,
    FilledHalfTop,
    FilledHalfBottom,
}

impl SequenceArrowHead {
    fn has_open_head(self) -> bool {
        matches!(self, Self::Open | Self::HalfTop | Self::HalfBottom)
    }

    fn is_half_filled(self) -> bool {
        matches!(self, Self::FilledHalfTop | Self::FilledHalfBottom)
    }
}

fn sequence_arrow_decorations(arrow: &str) -> (bool, bool, bool, bool, bool, SequenceArrowHead) {
    let mut cleaned = String::with_capacity(arrow.len());
    let chars: Vec<char> = arrow.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(close) = chars[i + 1..].iter().position(|&c| c == ']') {
                i += close + 2;
                continue;
            }
        }
        cleaned.push(chars[i]);
        i += 1;
    }
    let token = cleaned.trim();
    let has_left_circle = token.starts_with('o');
    let has_right_circle = token.ends_with('o');
    let has_left_cross = token.starts_with(['x', 'X']);
    let has_right_cross = token.ends_with(['x', 'X']);
    let stripped = token
        .trim_start_matches(['o', 'x', 'X'])
        .trim_end_matches(['o', 'x', 'X']);
    let direction_left =
        stripped.starts_with('<') || stripped.starts_with('/') || stripped.starts_with('\\');
    let left_arrow = direction_left;
    let right_arrow =
        stripped.ends_with('>') || stripped.ends_with('/') || stripped.ends_with('\\');
    let bidirectional = left_arrow && right_arrow;
    let arrow_head = if stripped.starts_with("<<") || stripped.ends_with(">>") {
        SequenceArrowHead::Open
    } else if stripped.starts_with("//") || stripped.ends_with("//") {
        SequenceArrowHead::HalfTop
    } else if stripped.starts_with("\\\\") || stripped.ends_with("\\\\") {
        SequenceArrowHead::HalfBottom
    } else if stripped.ends_with('\\') || stripped.starts_with('/') {
        SequenceArrowHead::FilledHalfTop
    } else if stripped.ends_with('/') || stripped.starts_with('\\') {
        SequenceArrowHead::FilledHalfBottom
    } else {
        SequenceArrowHead::Filled
    };
    let (circle_from, circle_to) = if direction_left {
        (has_right_circle, has_left_circle)
    } else {
        (has_left_circle, has_right_circle)
    };
    let (cross_from, cross_to) = if direction_left {
        (has_right_cross, has_left_cross)
    } else {
        (has_left_cross, has_right_cross)
    };
    (
        circle_from,
        circle_to,
        cross_from,
        cross_to,
        bidirectional,
        arrow_head,
    )
}

struct SequenceMessage {
    from: usize,
    to: usize,
    lines: Vec<String>,
    dashed: bool,
    leftward: bool,
    circle_from: bool,
    circle_to: bool,
    cross_from: bool,
    cross_to: bool,
    bidirectional: bool,
    arrow_head: SequenceArrowHead,
    color: Option<String>,
    number: Option<i64>,
    line: i64,
    parallel: bool,
    hidden: bool,
    gate: Option<SequenceGate>,
}

struct SequenceNote {
    target: usize,
    position: String,
    lines: Vec<String>,
    line: i64,
    on_message: bool,
    self_message: bool,
    self_leftward: bool,
    self_preferred: f64,
    self_live_adj: f64,
    parallel: bool,
    color: Option<String>,
}

struct SequenceActivationEvent {
    line: i64,
    participant: usize,
    action: String,
    color: Option<String>,
}

struct SequenceActivationBar {
    participant: usize,
    y_start: f64,
    y_end: f64,
    level: usize,
    color: Option<String>,
}

struct SequenceRef {
    targets: Vec<usize>,
    text: String,
    line: i64,
}

struct SequenceDivider {
    text: Option<String>,
    line: i64,
    top: f64,
    height: f64,
}

struct SequenceFragment {
    id: String,
    parent: Option<String>,
    kind: String,
    guard: String,
    color: Option<String>,
    parallel: bool,
    separators: Vec<(i64, String)>,
    separator_ys: Vec<f64>,
    start_line: i64,
    end_line: i64,
    min_participant: Option<usize>,
    max_participant: Option<usize>,
    msg_min_x: Option<f64>,
    msg_max_x: Option<f64>,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

fn sequence_participant_fill(color: Option<&str>) -> (String, Option<f64>) {
    let Some(color) = color else {
        return (PLANTUML_PROFILE_LIFELINE.to_string(), None);
    };
    if color.eq_ignore_ascii_case("#transparent") || color.eq_ignore_ascii_case("transparent") {
        return ("none".to_string(), None);
    }
    if let Some(hex) = color.strip_prefix('#')
        && hex.len() == 8
        && hex.chars().all(|c| c.is_ascii_hexdigit())
    {
        let rgb = &color[..7];
        let alpha = u8::from_str_radix(&hex[6..8], 16).unwrap_or(255);
        if alpha == 0 {
            return ("none".to_string(), None);
        }
        if alpha == 255 {
            return (rgb.to_string(), None);
        }
        return (rgb.to_string(), Some(alpha as f64 / 255.0));
    }
    (color.to_string(), None)
}

fn sequence_apply_fill(builder: &mut DrawBuilder, fill: &str, opacity: Option<f64>) {
    let Some(op) = builder.children.last_mut() else {
        return;
    };
    let Some(Attr::Dict(map)) = op.attrs.get_mut("fill") else {
        return;
    };
    map.insert("color".to_string(), Attr::str(fill));
    if let Some(opacity) = opacity {
        map.insert("opacity".to_string(), Attr::float(opacity));
    }
}

fn sequence_apply_delta_shadow(builder: &mut DrawBuilder, delta: f64) {
    if delta <= 0.0 {
        return;
    }
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert(
            "effect".to_string(),
            Attr::Dict(BTreeMap::from([(
                "shadow".to_string(),
                Attr::str(format!("delta:{delta}")),
            )])),
        );
    }
}

fn sequence_has_markup(text: &str) -> bool {
    [
        "<$", "[[", "{{", "<b>", "<i>", "<u>", "<color", "<back", "<size",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

fn unescape_sequence_backslash(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                '\\' => {
                    out.push('\\');
                    i += 2;
                }
                't' => {
                    out.push('\t');
                    i += 2;
                }
                _ => {
                    out.push(chars[i]);
                    out.push(chars[i + 1]);
                    i += 2;
                }
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn sequence_line_has_creole(text: &str) -> bool {
    creole::line_has_markup_or_styled(text)
}

fn sequence_line_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    family: &str,
    size: f64,
) -> f64 {
    if !sequence_line_has_creole(text) {
        return text_width(metrics, text, family, size, false, false);
    }
    let spans = creole::parse_inline(text);
    creole::measure_line_width(metrics, &spans, family, size, false, false)
}

fn sequence_font_descent(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    family: &str,
    size: f64,
) -> f64 {
    creole::font_descent(metrics, family, size, false, false)
}

#[allow(clippy::too_many_arguments)]
fn emit_sequence_rich_text(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    text: &str,
    svg_family: &str,
    size: f64,
    color: &str,
    bold: bool,
    italic: bool,
    decoration: Option<&str>,
    back_color: Option<&str>,
) {
    let before = builder.children.len();
    let _ = builder.text_styled_full(
        id,
        x,
        y,
        &[text.to_string()],
        "start",
        size,
        color,
        Some(svg_family),
        bold,
        italic,
        false,
        None,
        None,
    );
    let Some(op) = builder.children.get_mut(before) else {
        return;
    };
    if let Some(decoration) = decoration
        && let Some(Attr::Dict(layout)) = op.attrs.get_mut("text_layout")
    {
        layout.insert("decoration".to_string(), Attr::str(decoration));
    }
    if let Some(back_color) = back_color {
        op.attrs.insert(
            "effect".to_string(),
            Attr::Dict(BTreeMap::from([(
                "shadow".to_string(),
                Attr::str(format!("flood:{back_color}")),
            )])),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_rich_line(
    builder: &mut DrawBuilder,
    id_prefix: String,
    text: &str,
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
) {
    let spans = creole::parse_inline(text);
    draw_sequence_rich_spans(
        builder,
        id_prefix,
        &spans,
        x,
        baseline,
        svg_font,
        family,
        metrics,
        size,
        false,
        false,
        PLANTUML_PROFILE_BLACK,
        true,
    );
}

#[derive(Clone)]
struct NoteTableCell {
    lines: Vec<Vec<CreoleSpan>>,
    is_header: bool,
    leading_spaces: usize,
    trailing_spaces: usize,
}

struct NoteTableRow {
    cells: Vec<NoteTableCell>,
}

struct NoteTableLayout {
    col_widths: Vec<f64>,
    row_heights: Vec<f64>,
    width: f64,
    total_height: f64,
}

enum NoteBlock {
    Text(Vec<String>),
    Bullets(Vec<String>),
    Table(Vec<String>),
}

fn creole_note_raw_lines(text: &str) -> Vec<&str> {
    text.split('\u{E100}')
        .flat_map(|s| s.split('\n'))
        .flat_map(|s| s.split("\\n"))
        .collect()
}

fn is_note_block_separator(line: &str) -> bool {
    (line.starts_with("--") && line.ends_with("--"))
        || (line.starts_with("==") && line.ends_with("=="))
        || (line.starts_with("..") && line.ends_with("..") && line != "...")
        || (line.starts_with("__") && line.ends_with("__"))
}

fn parse_note_segment(lines: &[String]) -> Vec<NoteBlock> {
    let mut blocks = Vec::new();
    let mut text_lines: Vec<String> = Vec::new();
    let mut bullet_items: Vec<String> = Vec::new();
    let mut table_rows: Vec<String> = Vec::new();
    let flush_text = |blocks: &mut Vec<NoteBlock>, text_lines: &mut Vec<String>| {
        if !text_lines.is_empty() {
            blocks.push(NoteBlock::Text(std::mem::take(text_lines)));
        }
    };
    let flush_bullets = |blocks: &mut Vec<NoteBlock>, bullet_items: &mut Vec<String>| {
        if !bullet_items.is_empty() {
            blocks.push(NoteBlock::Bullets(std::mem::take(bullet_items)));
        }
    };
    let flush_table = |blocks: &mut Vec<NoteBlock>, table_rows: &mut Vec<String>| {
        if !table_rows.is_empty() {
            blocks.push(NoteBlock::Table(std::mem::take(table_rows)));
        }
    };
    for line in lines {
        let trimmed = line.trim();
        if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() > 2 {
            flush_text(&mut blocks, &mut text_lines);
            flush_bullets(&mut blocks, &mut bullet_items);
            table_rows.push(line.clone());
            continue;
        }
        flush_table(&mut blocks, &mut table_rows);
        if let Some(stripped) = trimmed.strip_prefix("* ") {
            flush_text(&mut blocks, &mut text_lines);
            bullet_items.push(stripped.to_string());
            continue;
        }
        flush_bullets(&mut blocks, &mut bullet_items);
        text_lines.push(line.trim_end().to_string());
    }
    flush_text(&mut blocks, &mut text_lines);
    flush_bullets(&mut blocks, &mut bullet_items);
    flush_table(&mut blocks, &mut table_rows);
    blocks
}

fn creole_note_text_height(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    font_size: f64,
) -> f64 {
    let lh = sequence_text_height(metrics, "SansSerif", font_size);
    let raw_lines = creole_note_raw_lines(text);
    let mut segments: Vec<Vec<String>> = Vec::new();
    let mut n_separators = 0usize;
    let mut current: Vec<String> = Vec::new();
    for line in &raw_lines {
        if is_note_block_separator(line.trim()) {
            segments.push(std::mem::take(&mut current));
            n_separators += 1;
        } else {
            current.push((*line).to_string());
        }
    }
    segments.push(current);
    let mut total = 0.0f64;
    for segment in &segments {
        for block in parse_note_segment(segment) {
            match block {
                NoteBlock::Text(lines) => {
                    for line in &lines {
                        let spans = creole::parse_inline(line);
                        total += creole::line_height(metrics, &spans, "SansSerif", font_size);
                    }
                }
                NoteBlock::Bullets(items) => {
                    for item in &items {
                        let spans = creole::parse_inline(item);
                        total += creole::line_height(metrics, &spans, "SansSerif", font_size);
                    }
                }
                NoteBlock::Table(rows) => total += rows.len() as f64 * lh + 4.0,
            }
        }
    }
    total + n_separators as f64 * 8.0
}

fn creole_note_width_estimate(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    teoz: bool,
) -> f64 {
    let mut max_line_w = 0.0f64;
    for line in creole_note_raw_lines(text) {
        let trimmed = line.trim();
        if trimmed == "----"
            || trimmed == "===="
            || trimmed.starts_with("----")
            || trimmed.starts_with("====")
        {
            continue;
        }
        if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() > 2 {
            let cells: Vec<&str> = trimmed[1..trimmed.len() - 1].split('|').collect();
            let mut row_w = 0.0f64;
            for cell in &cells {
                let cell_trimmed = cell.trim();
                let bold = cell_trimmed.starts_with('=');
                let cell_text = cell_trimmed.trim_start_matches('=').trim();
                let cw = text_width(metrics, cell_text, "SansSerif", 13.0, bold, false);
                if teoz {
                    row_w += cw + 10.0;
                } else {
                    let space_w = text_width(metrics, " ", "SansSerif", 13.0, bold, false);
                    row_w += cw + 2.0 * space_w;
                }
            }
            if teoz {
                row_w += (cells.len() as f64 + 1.0) * 1.0;
            }
            max_line_w = max_line_w.max(row_w);
        } else if trimmed.starts_with("* ") || trimmed.starts_with("# ") {
            let text_part = &trimmed[2..];
            let w = text_width(metrics, text_part, "SansSerif", 13.0, false, false);
            max_line_w = max_line_w.max(w + 12.0);
        } else if line.contains("<&") || line.contains("<img") {
            let spans = creole::parse_inline(line.trim_end_matches('\r'));
            let w = creole::measure_line_width(metrics, &spans, "SansSerif", 13.0, false, false);
            max_line_w = max_line_w.max(w);
        } else if line.contains("<$") {
            let raw = line.trim_end_matches('\r');
            let mut sprite_w = 0.0f64;
            let mut text_segments_w = 0.0f64;
            let mut pos = 0usize;
            while let Some(start) = raw[pos..].find("<$") {
                let abs_start = pos + start;
                if abs_start > pos {
                    let seg = &raw[pos..abs_start];
                    text_segments_w += text_width(metrics, seg, "SansSerif", 13.0, false, false);
                }
                let name_start = abs_start + 2;
                if let Some(end) = raw[name_start..].find('>') {
                    let name_part = &raw[name_start..name_start + end];
                    let name = name_part.split(',').next().unwrap_or(name_part).trim();
                    if let Some((sw, _)) = crate::dialect::plantuml::sprite::sprite_dimensions(name)
                    {
                        sprite_w += sw;
                    }
                    pos = name_start + end + 1;
                } else {
                    break;
                }
            }
            if pos < raw.len() {
                let seg = &raw[pos..];
                text_segments_w += text_width(metrics, seg, "SansSerif", 13.0, false, false);
            }
            max_line_w = max_line_w.max(sprite_w + text_segments_w);
        } else {
            let plain = creole::plain_text(trimmed);
            let w = text_width(metrics, &plain, "SansSerif", 13.0, false, false);
            max_line_w = max_line_w.max(w);
        }
    }
    (max_line_w + 21.0).max(30.0)
}

fn parse_note_table_rows(lines: &[String]) -> Vec<NoteTableRow> {
    let mut rows = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        let inner = trimmed
            .strip_prefix('|')
            .unwrap_or(trimmed)
            .strip_suffix('|')
            .unwrap_or(trimmed);
        let mut cells = Vec::new();
        for part in inner.split('|') {
            let leading = part.len() - part.trim_start().len();
            let trailing = part.len() - part.trim_end().len();
            let mut cell_text = part.trim();
            let is_header = cell_text.starts_with('=');
            let mut effective_leading = leading;
            if is_header {
                let stripped = cell_text.trim_start_matches('=');
                effective_leading += stripped.len() - stripped.trim_start().len();
                cell_text = stripped.trim();
            }
            let spans = creole::parse_inline(cell_text);
            cells.push(NoteTableCell {
                lines: vec![spans],
                is_header,
                leading_spaces: effective_leading,
                trailing_spaces: trailing,
            });
        }
        rows.push(NoteTableRow { cells });
    }
    rows
}

fn layout_note_table(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    rows: &[NoteTableRow],
    font_size: f64,
) -> NoteTableLayout {
    let col_count = rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
    let mut col_widths = vec![0.0f64; col_count];
    let mut row_heights = vec![0.0f64; rows.len()];
    for (row_idx, row) in rows.iter().enumerate() {
        let mut row_height = 0.0f64;
        for (col_idx, cell) in row.cells.iter().enumerate() {
            let bold = cell.is_header;
            let cell_line_h = sequence_text_height(metrics, "SansSerif", font_size);
            let lines = cell.lines.len().max(1) as f64;
            row_height = row_height.max(cell_line_h * lines);
            let nbsp_w = text_width(metrics, "\u{00a0}", "SansSerif", font_size, bold, false);
            let pad_left = cell.leading_spaces.max(1) as f64 * nbsp_w;
            let pad_right = cell.trailing_spaces.max(1) as f64 * nbsp_w;
            let mut cell_w = 0.0f64;
            for line in &cell.lines {
                let candidate = if creole::spans_plain_text(line).is_empty() {
                    nbsp_w
                } else {
                    creole::measure_line_width(metrics, line, "SansSerif", font_size, bold, false)
                        + pad_left
                        + pad_right
                };
                cell_w = cell_w.max(candidate);
            }
            col_widths[col_idx] = col_widths[col_idx].max(cell_w);
        }
        row_heights[row_idx] = row_height;
    }
    let width = col_widths.iter().sum();
    let total_height = row_heights.iter().sum::<f64>() + 4.0;
    NoteTableLayout {
        col_widths,
        row_heights,
        width,
        total_height,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_rich_runs_at(
    builder: &mut DrawBuilder,
    id_prefix: String,
    spans: &[CreoleSpan],
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
    base_bold: bool,
    base_italic: bool,
    fill_color: &str,
) -> f64 {
    let runs = creole::flatten_runs(spans);
    let mut cursor = x;
    for (run_index, run) in runs.iter().enumerate() {
        let style = &run.style;
        let run_family = style.font_family.as_deref().unwrap_or(family);
        let run_svg_family = match style.font_family.as_deref() {
            Some(value) => value,
            None => svg_font,
        };
        let run_bold = style.bold || base_bold;
        let run_italic = style.italic || base_italic;
        let run_size = creole::resolve_size(style.size, size);
        let run_color = style
            .color
            .as_deref()
            .map(|color| crate::dialect::style::resolve_plantuml_color_token(color, fill_color))
            .unwrap_or_else(|| fill_color.to_string());
        let back_color = style.back.as_deref().map(|color| {
            crate::dialect::style::resolve_plantuml_color_token(
                color,
                crate::dialect::style::PLANTUML_PROFILE_HIGHLIGHT,
            )
        });
        if !run.text.is_empty() && run.text.trim().is_empty() {
            let n_spaces = run.text.chars().count();
            let space_w = text_width(metrics, " ", run_family, run_size, run_bold, run_italic);
            let nbsp = "\u{00a0}".repeat(n_spaces);
            emit_sequence_rich_text(
                builder,
                format!("{id_prefix}-run:{run_index}"),
                cursor,
                baseline,
                &nbsp,
                run_svg_family,
                run_size,
                fill_color,
                run_bold,
                run_italic,
                None,
                None,
            );
            cursor += space_w * n_spaces as f64;
            continue;
        }
        let trimmed_start = run.text.trim_start();
        let n_leading = run.text.chars().count() - trimmed_start.chars().count();
        if n_leading > 0 {
            let space_w = text_width(metrics, " ", run_family, run_size, run_bold, run_italic);
            if run_index == 0 && run_family != "monospace" {
                let nbsp = "\u{00a0}".repeat(n_leading);
                emit_sequence_rich_text(
                    builder,
                    format!("{id_prefix}-space"),
                    cursor,
                    baseline,
                    &nbsp,
                    run_svg_family,
                    run_size,
                    fill_color,
                    run_bold,
                    run_italic,
                    None,
                    None,
                );
            }
            cursor += space_w * n_leading as f64;
        }
        let trimmed_both = trimmed_start.trim_end();
        let n_trailing = trimmed_start.chars().count() - trimmed_both.chars().count();
        if trimmed_both.is_empty() {
            continue;
        }
        let run_y = match style.size {
            Some(CreoleSize::Sub) => baseline + size * 0.2852,
            Some(CreoleSize::Sup) => baseline - size * 0.4071,
            Some(CreoleSize::Absolute(absolute)) if absolute > size => {
                let base_desc = sequence_font_descent(metrics, family, size);
                let large_desc = sequence_font_descent(metrics, family, absolute);
                baseline - (large_desc - base_desc)
            }
            _ => baseline,
        };
        let text_w = text_width(
            metrics,
            trimmed_both,
            run_family,
            run_size,
            run_bold,
            run_italic,
        );
        let decoration = if style.strike {
            Some("wavy underline")
        } else if style.underline && style.underline_color.is_none() {
            Some("underline")
        } else {
            None
        };
        emit_sequence_rich_text(
            builder,
            format!("{id_prefix}-run:{run_index}"),
            cursor,
            run_y,
            trimmed_both,
            run_svg_family,
            run_size,
            &run_color,
            run_bold,
            run_italic,
            decoration,
            back_color.as_deref(),
        );
        if let Some(underline_color) = style.underline_color.as_deref() {
            let underline_color =
                crate::dialect::style::resolve_plantuml_color_token(underline_color, &run_color);
            let line_y = run_y + 1.0;
            sequence_line_shape(
                builder,
                format!("{id_prefix}-underline:{run_index}"),
                cursor,
                line_y,
                cursor + text_w,
                line_y,
                &underline_color,
                0.5,
                false,
            );
        }
        cursor += text_w;
        if n_trailing > 0 {
            let space_w = text_width(metrics, " ", run_family, run_size, run_bold, run_italic);
            cursor += space_w * n_trailing as f64;
        }
    }
    cursor
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_rich_spans(
    builder: &mut DrawBuilder,
    id_prefix: String,
    spans: &[CreoleSpan],
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
    base_bold: bool,
    base_italic: bool,
    fill_color: &str,
    sprite_message_layout: bool,
) {
    let gap = text_width(metrics, " ", family, size, base_bold, base_italic);
    let ascent = font_ascent(metrics, family, size, base_bold, base_italic);
    let descent = sequence_font_descent(metrics, family, size);
    let mut cursor = x;
    let mut pending_gap = false;
    let mut text_buf: Vec<CreoleSpan> = Vec::new();
    let mut flush_index = 0usize;
    for span in spans {
        let is_inline = matches!(
            span,
            CreoleSpan::Icon { .. } | CreoleSpan::Image { .. } | CreoleSpan::Sprite { .. }
        );
        if is_inline {
            if let Some(CreoleSpan::Text { text, .. }) = text_buf.last_mut() {
                *text = text.trim_end().to_string();
            }
            let text_w = creole::measure_line_width(
                metrics,
                &text_buf,
                family,
                size,
                base_bold,
                base_italic,
            );
            if text_w > 0.0 {
                cursor = draw_sequence_rich_runs_at(
                    builder,
                    format!("{id_prefix}:f{flush_index}"),
                    &text_buf,
                    cursor,
                    baseline,
                    svg_font,
                    family,
                    metrics,
                    size,
                    base_bold,
                    base_italic,
                    fill_color,
                );
                pending_gap = true;
                flush_index += 1;
            }
            text_buf.clear();
        }
        match span {
            CreoleSpan::Icon {
                name, scale, color, ..
            } => {
                if let Some(icon) = crate::dialect::plantuml::openiconic::find_icon(name) {
                    let factor = *scale * size / 12.0;
                    if pending_gap {
                        cursor += gap;
                    }
                    let icon_x = cursor + 1.0;
                    let icon_h = icon.height as f64 * factor;
                    let text_h = (ascent + descent).max(10.0);
                    let icon_block_h = icon_h + 3.0 * factor;
                    let line_h = text_h.max(icon_block_h);
                    let icon_y = baseline - ascent + (line_h - icon_block_h);
                    let icon_fill = color.as_deref().unwrap_or(fill_color);
                    let path_svg = crate::dialect::plantuml::openiconic::render_icon_svg(
                        icon, icon_x, icon_y, factor, icon_fill,
                    );
                    if let Some(d_start) = path_svg.find("d=\"") {
                        let rest = &path_svg[d_start + 3..];
                        if let Some(d_end) = rest.find('"') {
                            let d = &rest[..d_end];
                            let mut geometry = BTreeMap::new();
                            geometry.insert("shape".to_string(), Attr::str("path"));
                            geometry.insert("d".to_string(), Attr::str(d));
                            builder.shape_geometry_styled(
                                format!("{id_prefix}:icon:{flush_index}"),
                                geometry,
                                icon_fill,
                                "none",
                                0.0,
                                &[],
                            );
                        }
                    }
                    let (w, _h) =
                        crate::dialect::plantuml::openiconic::icon_dimensions(icon, factor);
                    cursor += w;
                    pending_gap = true;
                    flush_index += 1;
                }
            }
            CreoleSpan::Text { text, style } => {
                if pending_gap && text_buf.is_empty() {
                    let trimmed = text.trim_start();
                    if trimmed.is_empty() {
                        continue;
                    }
                    cursor += gap;
                    pending_gap = false;
                    text_buf.push(CreoleSpan::Text {
                        text: trimmed.to_string(),
                        style: style.clone(),
                    });
                } else {
                    text_buf.push(CreoleSpan::Text {
                        text: text.clone(),
                        style: style.clone(),
                    });
                }
            }
            CreoleSpan::Sprite {
                name, scale, color, ..
            } => {
                if let Some((svg, vb_w, vb_h)) =
                    crate::dialect::plantuml::sprite::active_sprite_dimensions(name)
                {
                    if pending_gap {
                        cursor += gap;
                    }
                    let display_scale = *scale * size / 13.0;
                    let top = if sprite_message_layout {
                        baseline + 5.0659 - 2.0 - vb_h * display_scale
                    } else {
                        baseline - ascent
                    };
                    let snippet =
                        crate::dialect::plantuml::sprite::convert_svg_elements_scaled_with_options(
                            &svg,
                            cursor,
                            top,
                            display_scale,
                            color.as_deref(),
                        );
                    crate::dialect::plantuml::sprite::draw_converted_svg(
                        builder,
                        &format!("{id_prefix}:sprite:{flush_index}"),
                        &snippet,
                    );
                    cursor += vb_w * display_scale;
                    pending_gap = true;
                    flush_index += 1;
                }
            }
            CreoleSpan::Image { .. } => {}
        }
    }
    if !text_buf.is_empty() {
        draw_sequence_rich_runs_at(
            builder,
            format!("{id_prefix}:f{flush_index}"),
            &text_buf,
            cursor,
            baseline,
            svg_font,
            family,
            metrics,
            size,
            base_bold,
            base_italic,
            fill_color,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_note_rich_text(
    builder: &mut DrawBuilder,
    id_prefix: String,
    text: &str,
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
    base_bold: bool,
    base_italic: bool,
    fill_color: &str,
) {
    let spans = creole::parse_inline(text);
    draw_sequence_rich_spans(
        builder,
        id_prefix,
        &spans,
        x,
        baseline,
        svg_font,
        family,
        metrics,
        size,
        base_bold,
        base_italic,
        fill_color,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_sequence_note_content(
    builder: &mut DrawBuilder,
    index: usize,
    text: &str,
    note_x: f64,
    note_y: f64,
    note_width: f64,
    border_color: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    svg_font: &str,
) {
    let margin_x = 6.0;
    let margin_y = 5.0;
    let text_x = note_x + margin_x;
    let font_size = 13.0;
    let lh = sequence_text_height(metrics, "SansSerif", font_size);
    let ascent = font_ascent(metrics, "SansSerif", font_size, false, false);
    let descent = sequence_font_descent(metrics, "SansSerif", font_size);
    let raw_lines = creole_note_raw_lines(text);
    let mut segments: Vec<Vec<String>> = Vec::new();
    let mut separator_positions: Vec<usize> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in raw_lines {
        let trimmed = line.trim();
        if is_note_block_separator(trimmed) {
            segments.push(std::mem::take(&mut current));
            separator_positions.push(segments.len());
        } else {
            current.push(line.to_string());
        }
    }
    segments.push(current);
    let mut cursor_y = note_y + margin_y;
    for (seg_idx, segment) in segments.iter().enumerate() {
        if separator_positions.contains(&seg_idx) {
            sequence_line_shape(
                builder,
                format!("sequence-note-hr:{index}:{seg_idx}"),
                note_x + 1.0,
                cursor_y,
                note_x + note_width - 1.0,
                cursor_y,
                border_color,
                1.0,
                false,
            );
            cursor_y += 4.0;
        }
        let blocks = parse_note_segment(segment);
        for block in blocks {
            match block {
                NoteBlock::Text(lines) => {
                    for (sub_idx, line_text) in lines.iter().enumerate() {
                        let spans = creole::parse_inline(line_text);
                        let effective_lh =
                            creole::line_height(metrics, &spans, "SansSerif", font_size);
                        let baseline = cursor_y + effective_lh - descent;
                        draw_sequence_note_rich_text(
                            builder,
                            format!("sequence-note-label:{index}:t:{seg_idx}:{sub_idx}"),
                            line_text,
                            text_x,
                            baseline,
                            svg_font,
                            "SansSerif",
                            metrics,
                            font_size,
                            false,
                            false,
                            PLANTUML_PROFILE_BLACK,
                        );
                        cursor_y += effective_lh;
                    }
                }
                NoteBlock::Bullets(items) => {
                    for (sub_idx, item_text) in items.iter().enumerate() {
                        let baseline = cursor_y + ascent;
                        sequence_ellipse_shape(
                            builder,
                            format!("sequence-note-bullet:{index}:{seg_idx}:{sub_idx}"),
                            text_x + 5.5,
                            cursor_y + lh - 7.5,
                            2.5,
                            2.5,
                            PLANTUML_PROFILE_BLACK,
                            "none",
                            0.0,
                        );
                        draw_sequence_note_rich_text(
                            builder,
                            format!("sequence-note-label:{index}:b:{seg_idx}:{sub_idx}"),
                            item_text,
                            text_x + 12.0,
                            baseline,
                            svg_font,
                            "SansSerif",
                            metrics,
                            font_size,
                            false,
                            false,
                            PLANTUML_PROFILE_BLACK,
                        );
                        cursor_y += lh;
                    }
                }
                NoteBlock::Table(rows) => {
                    cursor_y += 2.0;
                    let parsed_rows = parse_note_table_rows(&rows);
                    let layout = layout_note_table(metrics, &parsed_rows, font_size);
                    let grid_top = cursor_y;
                    let grid_x = text_x;
                    let mut row_top = grid_top;
                    for (row_idx, row) in parsed_rows.iter().enumerate() {
                        let row_height = layout.row_heights[row_idx];
                        let mut col_x = grid_x;
                        for (col_idx, col_width) in layout.col_widths.iter().enumerate() {
                            if let Some(cell) = row.cells.get(col_idx) {
                                let cell_bold = cell.is_header;
                                let cell_line_h =
                                    sequence_text_height(metrics, "SansSerif", font_size);
                                let cell_ascent =
                                    font_ascent(metrics, "SansSerif", font_size, cell_bold, false);
                                let nbsp_w = text_width(
                                    metrics,
                                    "\u{00a0}",
                                    "SansSerif",
                                    font_size,
                                    cell_bold,
                                    false,
                                );
                                let lead_count = cell.leading_spaces.max(1);
                                let cell_pad_left = lead_count as f64 * nbsp_w;
                                for (line_idx, line) in cell.lines.iter().enumerate() {
                                    let baseline =
                                        row_top + cell_ascent + line_idx as f64 * cell_line_h;
                                    if creole::spans_plain_text(line).is_empty() {
                                        let _ = builder.text_styled_full(
                                            format!(
                                                "sequence-note-table-cell:{index}:{row_idx}:{col_idx}:{line_idx}"
                                            ),
                                            col_x,
                                            baseline,
                                            &["\u{00a0}".to_string()],
                                            "start",
                                            font_size,
                                            PLANTUML_PROFILE_BLACK,
                                            Some(svg_font),
                                            cell_bold,
                                            false,
                                            false,
                                            None,
                                            None,
                                        );
                                    } else {
                                        draw_sequence_rich_spans(
                                            builder,
                                            format!(
                                                "sequence-note-table-cell:{index}:{row_idx}:{col_idx}:{line_idx}"
                                            ),
                                            line,
                                            col_x + cell_pad_left,
                                            baseline,
                                            svg_font,
                                            "SansSerif",
                                            metrics,
                                            font_size,
                                            cell_bold,
                                            false,
                                            PLANTUML_PROFILE_BLACK,
                                            false,
                                        );
                                    }
                                }
                            }
                            col_x += col_width;
                        }
                        row_top += row_height;
                    }
                    let grid_bottom = grid_top + layout.row_heights.iter().sum::<f64>();
                    let mut y = grid_top;
                    sequence_line_shape(
                        builder,
                        format!("sequence-note-table-h:{index}:0"),
                        grid_x,
                        y,
                        grid_x + layout.width,
                        y,
                        PLANTUML_PROFILE_BLACK,
                        0.5,
                        false,
                    );
                    for (row_idx, row_height) in layout.row_heights.iter().enumerate() {
                        y += row_height;
                        sequence_line_shape(
                            builder,
                            format!("sequence-note-table-h:{index}:{}", row_idx + 1),
                            grid_x,
                            y,
                            grid_x + layout.width,
                            y,
                            PLANTUML_PROFILE_BLACK,
                            0.5,
                            false,
                        );
                    }
                    let mut vx = grid_x;
                    sequence_line_shape(
                        builder,
                        format!("sequence-note-table-v:{index}:0"),
                        vx,
                        grid_top,
                        vx,
                        grid_bottom,
                        PLANTUML_PROFILE_BLACK,
                        0.5,
                        false,
                    );
                    for (col_idx, col_width) in layout.col_widths.iter().enumerate() {
                        vx += col_width;
                        sequence_line_shape(
                            builder,
                            format!("sequence-note-table-v:{index}:{}", col_idx + 1),
                            vx,
                            grid_top,
                            vx,
                            grid_bottom,
                            PLANTUML_PROFILE_BLACK,
                            0.5,
                            false,
                        );
                    }
                    cursor_y += layout.total_height;
                }
            }
        }
        if separator_positions.contains(&seg_idx) {
            cursor_y += 4.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sequence_line_shape(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    width: f64,
    dashed: bool,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("line"));
    geometry.insert("points".to_string(), points_attr(&[(x1, y1), (x2, y2)]));
    let extras: &[(&str, &str)] = if dashed { &[("dash", "2,2")] } else { &[] };
    builder.shape_geometry_styled(id, geometry, "none", stroke, width, extras);
}

#[allow(clippy::too_many_arguments)]
fn sequence_ellipse_shape(
    builder: &mut DrawBuilder,
    id: String,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    fill: &str,
    stroke: &str,
    width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("ellipse"));
    geometry.insert("x".to_string(), Attr::float(cx - rx));
    geometry.insert("y".to_string(), Attr::float(cy - ry));
    geometry.insert("width".to_string(), Attr::float(rx * 2.0));
    geometry.insert("height".to_string(), Attr::float(ry * 2.0));
    builder.shape_geometry_styled(id, geometry, fill, stroke, width, &[]);
}

fn sequence_polygon_shape(
    builder: &mut DrawBuilder,
    id: String,
    points: &[(f64, f64)],
    fill: &str,
    stroke: &str,
    width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("polygon"));
    geometry.insert("points".to_string(), points_attr(points));
    builder.shape_geometry_styled(id, geometry, fill, stroke, width, &[]);
}

fn sequence_text_height(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    family: &str,
    size: f64,
) -> f64 {
    metrics
        .inner()
        .measure_with_family("", family, size, false, false)
        .height
}

fn sequence_skinparams(ops: &[&Operation]) -> BTreeMap<String, String> {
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

fn sequence_self_preferred_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    lines: &[String],
    family: &str,
    size: f64,
) -> f64 {
    let max_line = lines
        .iter()
        .map(|line| sequence_line_width(metrics, line, family, size))
        .fold(0.0_f64, f64::max);
    (max_line + 14.0).max(50.0)
}

fn wrap_sequence_text(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    max_width: f64,
    family: &str,
    size: f64,
) -> Vec<String> {
    let full_w = sequence_line_width(metrics, text, family, size);
    if full_w <= max_width {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        let width = sequence_line_width(metrics, &candidate, family, size);
        if width > max_width && !current.is_empty() {
            lines.push(current);
            current = word.to_string();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        vec![text.to_string()]
    } else {
        lines
    }
}

fn draw_sequence_word_by_word(
    builder: &mut DrawBuilder,
    id_prefix: String,
    text: &str,
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
) {
    let words: Vec<&str> = text.split(' ').collect();
    let mut cursor = x;
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            let space = "\u{00a0}";
            let _ = builder.text_styled(
                format!("{id_prefix}-space:{index}"),
                cursor,
                baseline,
                &[space.to_string()],
                "start",
                size,
                PLANTUML_PROFILE_BLACK,
                Some(svg_font),
                false,
            );
            cursor += text_width(metrics, space, family, size, false, false);
        }
        if word.is_empty() {
            continue;
        }
        let _ = builder.text_styled(
            format!("{id_prefix}-word:{index}"),
            cursor,
            baseline,
            &[(*word).to_string()],
            "start",
            size,
            PLANTUML_PROFILE_BLACK,
            Some(svg_font),
            false,
        );
        cursor += text_width(metrics, word, family, size, false, false);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_participant_at(
    builder: &mut DrawBuilder,
    suffix: &str,
    index: usize,
    center: f64,
    participant: &SequenceParticipant,
    top: f64,
    is_head: bool,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font_family: &str,
    svg_font_family: &str,
    font_size: f64,
    ascent: f64,
    line_h: f64,
    text_color: &str,
    italic: bool,
    stroke: &str,
    line_thickness: f64,
    participant_line_thickness: f64,
    participant_rounded: bool,
    delta_shadow: f64,
) {
    let fill = participant.fill.as_str();
    let text_color = if participant.link {
        PLANTUML_PROFILE_BLUE
    } else {
        text_color
    };
    let label = participant.lines.first().map(String::as_str).unwrap_or("");
    let tl = text_width(metrics, label, font_family, font_size, false, false);
    let draw_text = |builder: &mut DrawBuilder, x: f64, y: f64| {
        let _ = builder.text_styled_full(
            format!("sequence-{suffix}-label:{index}:0"),
            x,
            y,
            std::slice::from_ref(&label.to_string()),
            "start",
            font_size,
            text_color,
            Some(svg_font_family),
            false,
            italic,
            participant.link,
            None,
            None,
        );
    };
    match participant.kind.as_str() {
        "actor" => {
            let thickness = line_thickness;
            let head_diam = 16.0_f64;
            let head_r = head_diam / 2.0;
            let body_length = 27.0_f64;
            let arms_y = 8.0_f64;
            let arms_length = 13.0_f64;
            let legs_x = 13.0_f64;
            let legs_y = 15.0_f64;
            let stick_w = arms_length.max(legs_x) * 2.0 + 2.0 * thickness;
            let stick_h = head_diam + body_length + legs_y + 2.0 * thickness + 1.0;
            let start_x = arms_length.max(legs_x) - head_diam / 2.0 + thickness;
            let stick_center_x = start_x + head_r;
            let text_w = tl + 6.0;
            let pref_w = stick_w.max(text_w);
            let text_middle = (pref_w - text_w) / 2.0;
            let component_x = center - pref_w / 2.0;
            let text_x = component_x + text_middle;
            let text_y = if is_head {
                top + stick_h + ascent
            } else {
                top + ascent
            };
            draw_text(builder, text_x, text_y);
            let stick_y = if is_head { top } else { top + line_h };
            let delta = (pref_w - stick_w) / 2.0;
            let head_cx = component_x + delta + start_x + head_r;
            let head_cy = stick_y + thickness + head_r;
            builder.shape_typed_styled(
                format!("sequence-{suffix}-actor-head:{index}"),
                "ellipse",
                head_cx - head_r,
                head_cy - head_r,
                head_diam,
                head_diam,
                fill,
                stroke,
                thickness,
                &[],
            );
            let path_ox = component_x + delta + stick_center_x;
            let path_oy = stick_y + head_diam + thickness;
            let d = format!(
                "M{},{} L{},{} M{},{} L{},{} M{},{} L{},{} M{},{} L{},{}",
                fmt4(path_ox),
                fmt4(path_oy),
                fmt4(path_ox),
                fmt4(path_oy + body_length),
                fmt4(path_ox - arms_length),
                fmt4(path_oy + arms_y),
                fmt4(path_ox + arms_length),
                fmt4(path_oy + arms_y),
                fmt4(path_ox),
                fmt4(path_oy + body_length),
                fmt4(path_ox - legs_x),
                fmt4(path_oy + body_length + legs_y),
                fmt4(path_ox),
                fmt4(path_oy + body_length),
                fmt4(path_ox + legs_x),
                fmt4(path_oy + body_length + legs_y),
            );
            path_geometry(
                builder,
                format!("sequence-{suffix}-actor-body:{index}"),
                d,
                stroke,
                thickness,
            );
        }
        "boundary" | "control" | "entity" => {
            let margin = 4.0_f64;
            let radius = 12.0_f64;
            let (icon_w, icon_h, left) = if participant.kind == "boundary" {
                (49.0_f64, 32.0_f64, 17.0_f64)
            } else {
                (32.0_f64, 32.0_f64, 0.0_f64)
            };
            let text_w = tl + 6.0;
            let pref_w = icon_w.max(text_w);
            let text_middle = (pref_w - text_w) / 2.0;
            let component_x = center - pref_w / 2.0;
            let delta = (pref_w - icon_w) / 2.0;
            let text_x = component_x + text_middle;
            let text_y = if is_head {
                top + icon_h + ascent
            } else {
                top + ascent
            };
            draw_text(builder, text_x, text_y);
            let px = component_x + delta + margin;
            let py = if is_head {
                top + margin
            } else {
                top + line_h + margin
            };
            if participant.kind == "boundary" {
                let d = format!(
                    "M{},{} L{},{} M{},{} L{},{}",
                    fmt4(px),
                    fmt4(py),
                    fmt4(px),
                    fmt4(py + radius * 2.0),
                    fmt4(px),
                    fmt4(py + radius),
                    fmt4(px + left),
                    fmt4(py + radius),
                );
                path_geometry(
                    builder,
                    format!("sequence-{suffix}-boundary-path:{index}"),
                    d,
                    stroke,
                    0.5,
                );
                let ecx = px + left + radius;
                let ecy = py + radius;
                builder.shape_typed_styled(
                    format!("sequence-{suffix}-boundary-icon:{index}"),
                    "ellipse",
                    ecx - radius,
                    ecy - radius,
                    radius * 2.0,
                    radius * 2.0,
                    fill,
                    stroke,
                    0.5,
                    &[],
                );
            } else {
                let ecx = px + radius;
                let ecy = py + radius;
                builder.shape_typed_styled(
                    format!("sequence-{suffix}-icon:{index}"),
                    "ellipse",
                    ecx - radius,
                    ecy - radius,
                    radius * 2.0,
                    radius * 2.0,
                    fill,
                    stroke,
                    0.5,
                    &[],
                );
                if participant.kind == "entity" {
                    let line_y = py + 2.0 * radius + 2.0;
                    line_geometry(
                        builder,
                        format!("sequence-{suffix}-entity-line:{index}"),
                        px,
                        line_y,
                        px + 2.0 * radius,
                        line_y,
                        stroke,
                        0.5,
                    );
                } else {
                    let x_contact = 4.0_f64;
                    let x_wing = 6.0_f64;
                    let y_aperture = 5.0_f64;
                    let ax = px + radius - x_contact;
                    let points = [
                        (ax, py),
                        (ax + x_wing, py - y_aperture),
                        (ax + x_contact, py),
                        (ax + x_wing, py + y_aperture),
                        (ax, py),
                    ];
                    let mut geometry = BTreeMap::new();
                    geometry.insert("shape".to_string(), Attr::str("polygon"));
                    geometry.insert("points".to_string(), points_attr(&points));
                    builder.shape_geometry_styled(
                        format!("sequence-{suffix}-control-arrow:{index}"),
                        geometry,
                        stroke,
                        stroke,
                        1.0,
                        &[],
                    );
                }
            }
        }
        "database" => {
            let icon_w = 36.0_f64;
            let icon_h = 46.0_f64;
            let curve_h = 10.0_f64;
            let text_w = tl + 6.0;
            let pref_w = icon_w.max(text_w);
            let text_middle = (pref_w - text_w) / 2.0;
            let component_x = center - pref_w / 2.0;
            let delta = (pref_w - icon_w) / 2.0;
            let text_x = component_x + text_middle;
            let text_y = if is_head {
                top + icon_h + ascent
            } else {
                top + ascent
            };
            draw_text(builder, text_x, text_y);
            let x = component_x + delta;
            let y = if is_head { top } else { top + line_h };
            let mid = icon_w / 2.0;
            let x0 = fmt4(x);
            let xm = fmt4(x + mid);
            let xw = fmt4(x + icon_w);
            let yt = fmt4(y);
            let yc = fmt4(y + curve_h);
            let yb = fmt4(y + icon_h - curve_h);
            let yh = fmt4(y + icon_h);
            let body = format!(
                "M{x0},{yc} C{x0},{yt} {xm},{yt} {xm},{yt} C{xm},{yt} {xw},{yt} {xw},{yc} L{xw},{yb} C{xw},{yh} {xm},{yh} {xm},{yh} C{xm},{yh} {x0},{yh} {x0},{yb} L{x0},{yc}"
            );
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("path"));
            geometry.insert("d".to_string(), Attr::str(body));
            builder.shape_geometry_styled(
                format!("sequence-{suffix}-database-body:{index}"),
                geometry,
                fill,
                stroke,
                0.5,
                &[],
            );
            let yc2 = fmt4(y + curve_h * 2.0);
            let top_path = format!(
                "M{x0},{yc} C{x0},{yc2} {xm},{yc2} {xm},{yc2} C{xm},{yc2} {xw},{yc2} {xw},{yc}"
            );
            path_geometry(
                builder,
                format!("sequence-{suffix}-database-top:{index}"),
                top_path,
                stroke,
                0.5,
            );
        }
        "collections" => {
            let delta = 4.0_f64;
            let rect_w = tl + 14.0;
            let rect_h = participant.height - delta;
            let pref_w = rect_w + delta;
            let component_x = center - pref_w / 2.0;
            rounded_rect(
                builder,
                format!("sequence-{suffix}-collections-shadow:{index}"),
                component_x + delta,
                top,
                rect_w,
                rect_h,
                0.0,
                0.0,
                fill,
                stroke,
                0.5,
            );
            let main_y = top + delta;
            rounded_rect(
                builder,
                format!("sequence-{suffix}-collections-main:{index}"),
                component_x,
                main_y,
                rect_w,
                rect_h,
                0.0,
                0.0,
                fill,
                stroke,
                0.5,
            );
            draw_text(builder, component_x + 7.0, main_y + 7.0 + ascent);
        }
        "queue" => {
            let dx = 5.0_f64;
            let w = tl + 20.0;
            let h = line_h + 10.0;
            let component_x = center - w / 2.0;
            let y0 = top;
            let mid_y = h / 2.0;
            let x0s = fmt4(component_x + dx);
            let x1s = fmt4(component_x + w - dx);
            let xws = fmt4(component_x + w);
            let x0f = fmt4(component_x);
            let y0s = fmt4(y0);
            let yms = fmt4(y0 + mid_y);
            let yhs = fmt4(y0 + h);
            let body = format!(
                "M{x0s},{y0s} L{x1s},{y0s} C{xws},{y0s} {xws},{yms} {xws},{yms} C{xws},{yms} {xws},{yhs} {x1s},{yhs} L{x0s},{yhs} C{x0f},{yhs} {x0f},{yms} {x0f},{yms} C{x0f},{yms} {x0f},{y0s} {x0s},{y0s}"
            );
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("path"));
            geometry.insert("d".to_string(), Attr::str(body));
            builder.shape_geometry_styled(
                format!("sequence-{suffix}-queue-body:{index}"),
                geometry,
                fill,
                stroke,
                0.5,
                &[],
            );
            let x2s = fmt4(component_x + w - dx * 2.0);
            let closing = format!(
                "M{x1s},{y0s} C{x2s},{y0s} {x2s},{yms} {x2s},{yms} C{x2s},{yhs} {x1s},{yhs} {x1s},{yhs}"
            );
            path_geometry(
                builder,
                format!("sequence-{suffix}-queue-close:{index}"),
                closing,
                stroke,
                0.5,
            );
            draw_text(builder, component_x + dx, y0 + (h - line_h) / 2.0 + ascent);
        }
        _ => {
            let left = center - (participant.width + delta_shadow) / 2.0;
            let rx = if participant_rounded { 2.5 } else { 0.0 };
            rounded_rect(
                builder,
                format!("sequence-{suffix}:{index}"),
                left,
                top,
                participant.width,
                participant.height,
                rx,
                rx,
                fill,
                stroke,
                participant_line_thickness,
            );
            sequence_apply_fill(builder, &participant.fill, participant.fill_opacity);
            sequence_apply_delta_shadow(builder, delta_shadow);
            for (line_index, line) in participant.lines.iter().enumerate() {
                let _ = builder.text_styled_full(
                    format!("sequence-{suffix}-label:{index}:{line_index}"),
                    left + 7.0,
                    top + 7.0 + ascent + line_index as f64 * line_h,
                    std::slice::from_ref(line),
                    "start",
                    font_size,
                    text_color,
                    Some(svg_font_family),
                    false,
                    italic,
                    participant.link,
                    None,
                    None,
                );
            }
        }
    }
}

fn teoz_fragment_header_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    fragment: &SequenceFragment,
    font_family: &str,
    font_size: f64,
) -> f64 {
    if fragment.kind == "group" {
        let display = if fragment.guard.is_empty() {
            "group"
        } else {
            fragment.guard.as_str()
        };
        text_width(metrics, display, font_family, font_size, true, false) + 45.0
    } else {
        let kind_w = text_width(metrics, &fragment.kind, font_family, font_size, true, false);
        if fragment.guard.is_empty() {
            kind_w + 45.0
        } else {
            let bracket = format!("[{}]", fragment.guard);
            kind_w + 45.0 + 15.0 + text_width(metrics, &bracket, font_family, 11.0, true, false)
        }
    }
}

fn teoz_fragment_extent(
    index: usize,
    fragments: &[SequenceFragment],
    child_fragments: &[Vec<usize>],
    direct_messages: &[Vec<usize>],
    direct_notes: &[Vec<usize>],
    life_events: &[(i64, usize, usize)],
    messages: &[SequenceMessage],
    notes: &[SequenceNote],
    centers: &[f64],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font_family: &str,
    message_font_size: f64,
    delta_shadow: f64,
) -> (f64, f64) {
    let mut fmin = f64::MAX;
    let mut fmax = f64::MIN;
    let fragment = &fragments[index];
    for &(line, participant, level) in life_events {
        if line <= fragment.start_line || line >= fragment.end_line {
            continue;
        }
        let mut owner = index;
        let mut owner_span = fragment.end_line - fragment.start_line;
        for (fi, candidate) in fragments.iter().enumerate() {
            if candidate.start_line < line && line < candidate.end_line {
                let span = candidate.end_line - candidate.start_line;
                if span < owner_span {
                    owner = fi;
                    owner_span = span;
                }
            }
        }
        if owner != index {
            continue;
        }
        let center = centers[participant];
        let (min_adj, max_adj) = if level > 0 {
            (5.0, level as f64 * 5.0)
        } else {
            (0.0, 0.0)
        };
        fmin = fmin.min(center - min_adj);
        fmax = fmax.max(center + max_adj);
    }
    for &mi in &direct_messages[index] {
        let message = &messages[mi];
        let (tmin, tmax) = if message.from == message.to && message.gate.is_none() {
            let cx = centers[message.from];
            let comp_w = sequence_self_preferred_width(
                metrics,
                &message.lines,
                font_family,
                message_font_size,
            );
            if message.leftward {
                (cx - comp_w, cx)
            } else {
                (cx, cx + comp_w)
            }
        } else {
            let fx = centers[message.from];
            let tx = centers[message.to];
            (fx.min(tx), fx.max(tx))
        };
        fmin = fmin.min(tmin);
        fmax = fmax.max(tmax);
    }
    for &ni in &direct_notes[index] {
        let note = &notes[ni];
        let cx = centers[note.target];
        let max_line_w = note
            .lines
            .iter()
            .map(|line| text_width(metrics, line, "SansSerif", 13.0, false, false))
            .fold(0.0_f64, f64::max);
        let note_width = (max_line_w + 21.0).max(30.0);
        let extent_w = note_width + 10.0 + delta_shadow;
        let is_right = note.position == "right";
        let preceding_self = messages
            .iter()
            .filter(|m| m.line < note.line && m.from == m.to)
            .max_by_key(|m| m.line)
            .filter(|m| {
                !messages.iter().any(|other| {
                    other.line > m.line && other.line < note.line && other.from != other.to
                })
            });
        let (tmin, tmax) = if note.on_message
            && let Some(self_msg) = preceding_self
        {
            let comp_w = sequence_self_preferred_width(
                metrics,
                &self_msg.lines,
                font_family,
                message_font_size,
            );
            let (sm_min, sm_max) = if self_msg.leftward {
                (cx - comp_w, cx)
            } else {
                (cx, cx + comp_w)
            };
            if is_right {
                (sm_min, sm_max + extent_w)
            } else {
                (sm_min - extent_w, sm_max)
            }
        } else if is_right {
            (cx, cx + extent_w)
        } else {
            (cx - extent_w - 5.0, cx)
        };
        fmin = fmin.min(tmin);
        fmax = fmax.max(tmax);
    }
    for &child in &child_fragments[index] {
        let (child_min, child_max) = teoz_fragment_extent(
            child,
            fragments,
            child_fragments,
            direct_messages,
            direct_notes,
            life_events,
            messages,
            notes,
            centers,
            metrics,
            font_family,
            message_font_size,
            delta_shadow,
        );
        fmin = fmin.min(child_min - 3.0);
        fmax = fmax.max(child_max + 9.0);
        let header_w =
            teoz_fragment_header_width(metrics, &fragments[child], font_family, message_font_size);
        fmax = fmax.max(child_min + header_w + 16.0);
    }
    if fmin == f64::MAX {
        fmin = 0.0;
    }
    if fmax == f64::MIN {
        fmax = 0.0;
    }
    fmin -= 16.0;
    fmax += 16.0;
    for (_, label) in &fragments[index].separators {
        let bracket = format!("[{label}]");
        let pure_w = text_width(metrics, &bracket, "SansSerif", 11.0, true, false);
        fmax = fmax.max(fmin + pure_w + 10.0);
    }
    (fmin, fmax)
}

fn draw_sequence_fragment(
    builder: &mut DrawBuilder,
    index: usize,
    fragment: &SequenceFragment,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    message_text_h: f64,
    teoz: bool,
) {
    let left = fragment.left;
    let top = fragment.top;
    let width = fragment.width;
    let height = fragment.height;
    let tab_text = if fragment.kind == "group" && !fragment.guard.is_empty() {
        fragment.guard.clone()
    } else {
        fragment.kind.clone()
    };
    let tab_text_w = text_width(metrics, &tab_text, "SansSerif", 13.0, true, false);
    let tab_right = left + 15.0 + tab_text_w + 30.0;
    let tab_height = message_text_h + 2.0;
    let notch = 10.0;
    let mut d = String::new();
    d.push_str(&format!("M{},{} ", fmt4(left), fmt4(top)));
    d.push_str(&format!("L{},{} ", fmt4(tab_right), fmt4(top)));
    d.push_str(&format!(
        "L{},{} ",
        fmt4(tab_right),
        fmt4(top + tab_height - notch)
    ));
    d.push_str(&format!(
        "L{},{} ",
        fmt4(tab_right - notch),
        fmt4(top + tab_height)
    ));
    d.push_str(&format!("L{},{} ", fmt4(left), fmt4(top + tab_height)));
    d.push_str(&format!("L{},{}", fmt4(left), fmt4(top)));
    let mut tab = BTreeMap::new();
    tab.insert("shape".to_string(), Attr::str("path"));
    tab.insert("d".to_string(), Attr::str(d));
    builder.shape_geometry_styled(
        format!("sequence-fragment-tab:{index}"),
        tab,
        PLANTUML_PROFILE_GROUP,
        PLANTUML_PROFILE_BLACK,
        1.5,
        &[],
    );
    let mut frame = BTreeMap::new();
    frame.insert("shape".to_string(), Attr::str("rect"));
    frame.insert("x".to_string(), Attr::float(left));
    frame.insert("y".to_string(), Attr::float(top));
    frame.insert("width".to_string(), Attr::float(width));
    frame.insert("height".to_string(), Attr::float(height));
    builder.shape_geometry_styled(
        format!("sequence-fragment:{index}"),
        frame,
        "none",
        PLANTUML_PROFILE_BLACK,
        1.5,
        &[],
    );
    let _ = builder.text_styled(
        format!("sequence-fragment-kind:{index}"),
        left + 15.0,
        top + 13.0669,
        std::slice::from_ref(&tab_text),
        "start",
        13.0,
        PLANTUML_PROFILE_BLACK,
        Some("sans-serif"),
        true,
    );
    if fragment.kind != "group" && !fragment.guard.is_empty() {
        let guard_text = format!("[{}]", fragment.guard);
        let guard_ascent = font_ascent(metrics, "SansSerif", 11.0, true, false);
        let _ = builder.text_styled(
            format!("sequence-fragment-guard:{index}"),
            tab_right + 15.0,
            top + 2.0 + guard_ascent,
            std::slice::from_ref(&guard_text),
            "start",
            11.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            true,
        );
    }
    let sep_ascent = font_ascent(metrics, "SansSerif", 11.0, true, false);
    for (sep_index, sep_y) in fragment.separator_ys.iter().enumerate() {
        let line_y = if teoz { sep_y + 11.0 } else { *sep_y };
        let mut sep_line = BTreeMap::new();
        sep_line.insert("shape".to_string(), Attr::str("line"));
        sep_line.insert(
            "points".to_string(),
            points_attr(&[(left, line_y), (left + width, line_y)]),
        );
        builder.shape_geometry_styled(
            format!("sequence-fragment-sep:{index}:{sep_index}"),
            sep_line,
            "none",
            PLANTUML_PROFILE_BLACK,
            1.0,
            &[("dash", "2,2")],
        );
        let label = fragment
            .separators
            .get(sep_index)
            .map(|(_, label)| label.as_str())
            .unwrap_or("");
        if !label.is_empty() {
            let bracket_text = format!("[{label}]");
            let label_y = if teoz {
                sep_y + 13.0 + sep_ascent
            } else {
                *sep_y + sep_ascent
            };
            let _ = builder.text_styled(
                format!("sequence-fragment-sep-label:{index}:{sep_index}"),
                left + 5.0,
                label_y,
                std::slice::from_ref(&bracket_text),
                "start",
                11.0,
                PLANTUML_PROFILE_BLACK,
                Some("sans-serif"),
                true,
            );
        }
    }
}

fn draw_sequence_destroy_marks(
    builder: &mut DrawBuilder,
    centers: &[f64],
    destroy_marks: &[(usize, f64)],
) {
    for (mark_index, &(participant, cy)) in destroy_marks.iter().enumerate() {
        let cx = centers[participant];
        for (suffix, points) in [
            ("a", vec![(cx - 9.0, cy - 9.0), (cx + 9.0, cy + 9.0)]),
            ("b", vec![(cx - 9.0, cy + 9.0), (cx + 9.0, cy - 9.0)]),
        ] {
            let mut line = BTreeMap::new();
            line.insert("shape".to_string(), Attr::str("line"));
            line.insert("points".to_string(), points_attr(&points));
            builder.shape_geometry_styled(
                format!("sequence-destroy:{mark_index}:{suffix}"),
                line,
                "none",
                PLANTUML_PROFILE_MAROON,
                2.0,
                &[],
            );
        }
    }
}

pub(crate) fn materialize_sequence_profile(
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let is_sequence = ops.iter().any(|op| {
        (op.name == "diagram.document"
            && op_str(op, "name").is_some_and(|name| name.eq_ignore_ascii_case("sequence")))
            || (op.name == "plantuml.metadata"
                && op_dict(op, "metadata")
                    .and_then(|metadata| dict_str(metadata, "diagram_kind"))
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("sequence")))
    });
    if !is_sequence {
        return None;
    }
    let draw_start = builder.children.len();
    let skinparams = sequence_skinparams(ops);
    let _sprite_guard = crate::dialect::plantuml::sprite::activate_sprites(&skinparams);
    let teoz = skinparams
        .get("__teoz")
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"));
    let hide_footbox = skinparams
        .get("__hide_footbox")
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"));
    let sequence_style = crate::dialect::style::DialectStyleResolver::new(DialectProfile::PlantUml)
        .plantuml_sequence_style(&skinparams);
    let font_family = sequence_style.font_family.clone();
    let svg_font_family = if font_family == "SansSerif" {
        "sans-serif".to_string()
    } else {
        font_family.clone()
    };
    let default_font_size = sequence_style.font_size;
    let message_font_size = default_font_size;
    let participant_font_size = sequence_style.participant_font_size;
    let participant_font_family = sequence_style.participant_font_family.clone();
    let participant_svg_font_family = if participant_font_family == "SansSerif" {
        "sans-serif".to_string()
    } else {
        participant_font_family.clone()
    };
    let participant_font_color = sequence_style.participant_font_color.clone();
    let participant_font_italic = sequence_style.participant_font_italic;
    let participant_line_color = sequence_style.participant_line_color.clone();
    let handwritten = sequence_style.handwritten;
    let arrow_color = sequence_style.arrow_color.clone();
    let arrow_thickness = sequence_style.arrow_thickness;
    let line_thickness = sequence_style.line_thickness;
    let participant_background = sequence_style.participant_background.clone();
    let participant_padding = sequence_style.participant_padding;
    let root_margin = sequence_style.root_margin;
    let max_message_size = sequence_style.max_message_size;
    let lifeline_color = sequence_style.lifeline_color.clone();
    let participant_line_thickness = sequence_style.participant_line_thickness;
    let participant_rounded = sequence_style.participant_rounded;
    let note_background = sequence_style.note_background.clone();
    let note_line_color = sequence_style.note_line_color.clone();
    let note_line_thickness = sequence_style.note_line_thickness;
    let activation_background = sequence_style.activation_background.clone();
    let activation_line_color = sequence_style.activation_line_color.clone();
    let shadow_delta = sequence_style.shadow_delta;
    let mut fragments: Vec<SequenceFragment> = Vec::new();
    for op in ops {
        if op.name != "diagram.cluster" {
            continue;
        }
        let Some(frag) = op_dict(op, "fragment") else {
            return None;
        };
        let Some(kind) = dict_str(frag, "kind") else {
            return None;
        };
        let guard = match frag.get("guards") {
            Some(Attr::Array(items)) => items
                .first()
                .and_then(|item| match item {
                    Attr::Str(text) => Some(text.clone()),
                    _ => None,
                })
                .unwrap_or_default(),
            _ => String::new(),
        };
        let mut separators = Vec::new();
        if let Some(Attr::Array(items)) = frag.get("separators") {
            for item in items {
                let Attr::Dict(sep) = item else {
                    continue;
                };
                let line = match sep.get("line") {
                    Some(Attr::Int(value)) => *value,
                    _ => i64::MAX,
                };
                let label = match sep.get("label") {
                    Some(Attr::Str(value)) => value.clone(),
                    _ => String::new(),
                };
                separators.push((line, label));
            }
        }
        let body = op_dict(op, "body");
        let start_line = op_dict(op, "plantuml")
            .and_then(|plantuml| match plantuml.get("line") {
                Some(Attr::Int(value)) => Some(*value),
                _ => None,
            })
            .or_else(|| {
                body.and_then(|body| match body.get("plantuml_line") {
                    Some(Attr::Int(value)) => Some(*value),
                    _ => None,
                })
            })
            .unwrap_or(i64::MAX);
        let end_line = body
            .and_then(|body| match body.get("end_line") {
                Some(Attr::Int(value)) => Some(*value),
                _ => None,
            })
            .unwrap_or(start_line);
        let id = op_str(op, "id").unwrap_or("").to_string();
        let parent = op_str(op, "parent_id").map(str::to_string);
        fragments.push(SequenceFragment {
            id,
            parent,
            kind: kind.to_string(),
            guard,
            color: frag.get("color").and_then(|value| match value {
                Attr::Str(text) => Some(text.clone()),
                _ => None,
            }),
            parallel: frag
                .get("parallel")
                .is_some_and(|value| matches!(value, Attr::Bool(true))),
            separator_ys: vec![0.0; separators.len()],
            separators,
            start_line,
            end_line,
            min_participant: None,
            max_participant: None,
            msg_min_x: None,
            msg_max_x: None,
            left: 0.0,
            top: 0.0,
            width: 0.0,
            height: 0.0,
        });
    }
    let mut participant_ops: Vec<&Operation> = Vec::new();
    for op in ops {
        if op.name != "diagram.node" {
            continue;
        }
        match op_str(op, "element_kind") {
            Some("note") => continue,
            Some(
                "lifeline" | "actor" | "boundary" | "control" | "entity" | "database"
                | "collections" | "queue",
            ) => {}
            _ => return None,
        }
        let label = op_str(op, "label").unwrap_or("");
        if sequence_has_markup(label)
            && !(label.contains("[[") && !label.contains("<") && !label.contains('{'))
        {
            return None;
        }
        if let Some(seq) = op_dict(op, "sequence")
            && let Some(kind) = dict_str(seq, "kind")
            && kind != "participant"
        {
            return None;
        }
        participant_ops.push(op);
    }
    if participant_ops.is_empty() {
        return None;
    }
    let mut value_to_index: BTreeMap<drawing_ir::ValueId, usize> = BTreeMap::new();
    let mut participants: Vec<SequenceParticipant> = Vec::with_capacity(participant_ops.len());
    let mut activation_events: Vec<SequenceActivationEvent> = Vec::new();
    for (index, op) in participant_ops.iter().enumerate() {
        let label = op_str(op, "label").unwrap_or("").to_string();
        let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
        let link = op_dict(op, "sequence")
            .and_then(|seq| seq.get("link"))
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        let participant_text_h =
            sequence_text_height(metrics, &participant_font_family, participant_font_size);
        let max_line_w = lines
            .iter()
            .map(|line| {
                text_width(
                    metrics,
                    line,
                    &participant_font_family,
                    participant_font_size,
                    false,
                    false,
                )
            })
            .fold(0.0_f64, f64::max);
        let kind = op_dict(op, "body")
            .and_then(|body| dict_str(body, "participant_kind"))
            .unwrap_or("participant")
            .to_string();
        let width = match kind.as_str() {
            "actor" => (max_line_w + 6.0).max(29.0),
            "boundary" => (max_line_w + 6.0).max(49.0),
            "control" | "entity" => (max_line_w + 6.0).max(32.0),
            "database" => (max_line_w + 6.0).max(36.0),
            "collections" => max_line_w + 14.0 + 4.0,
            "queue" => max_line_w + 5.0 + 15.0,
            _ => max_line_w + 14.0,
        };
        let base_height =
            participant_text_h + 14.0 + (lines.len().saturating_sub(1)) as f64 * participant_text_h;
        let height = match kind.as_str() {
            "actor" => base_height + 45.0 + 2.0 * (line_thickness - 0.5),
            "boundary" | "control" | "entity" => base_height + 17.0,
            "database" => base_height + 31.0,
            "collections" => base_height + 4.0,
            "queue" => base_height - 5.0,
            _ => base_height,
        };
        let color = op_dict(op, "body").and_then(|body| dict_str(body, "color"));
        let (fill, fill_opacity) = sequence_participant_fill(color);
        let fill = if color.is_none() {
            participant_background.clone()
        } else {
            fill
        };
        participants.push(SequenceParticipant {
            height,
            lines,
            kind,
            link,
            width,
            fill,
            fill_opacity,
        });
        if let Some((value, _)) = op.results.first() {
            value_to_index.insert(*value, index);
        }
        if let Some(seq) = op_dict(op, "sequence")
            && let Some(Attr::Array(events)) = seq.get("activation")
        {
            for event in events {
                let Attr::Dict(event) = event else {
                    continue;
                };
                let Some(action) = dict_str(event, "action") else {
                    continue;
                };
                let line = match event.get("line") {
                    Some(Attr::Int(value)) => *value,
                    _ => i64::MAX,
                };
                activation_events.push(SequenceActivationEvent {
                    line,
                    participant: index,
                    action: action.to_string(),
                    color: dict_str(event, "color").map(str::to_string),
                });
            }
        }
    }
    activation_events.sort_by_key(|event| event.line);
    let mut messages: Vec<SequenceMessage> = Vec::new();
    for op in ops {
        if op.name != "diagram.edge" {
            continue;
        }
        if op_str(op, "edge_kind") != Some("message") {
            return None;
        }
        let from = value_to_index.get(op.operands.first()?)?;
        let to = value_to_index.get(op.operands.get(1)?)?;
        let label = op_str(op, "label").unwrap_or("");
        let mut lines = split_activity_cell_lines(label);
        if lines.is_empty() || lines.iter().any(|line| line.contains('\n')) {
            return None;
        }
        if teoz {
            lines = lines
                .into_iter()
                .flat_map(|line| {
                    line.split("\\n")
                        .flat_map(|part| part.split('\u{E100}'))
                        .map(unescape_sequence_backslash)
                        .map(|part| part.to_string())
                        .collect::<Vec<_>>()
                })
                .collect();
        }
        let arrow = op_dict(op, "body")
            .and_then(|body| dict_str(body, "arrow"))
            .or_else(|| op_dict(op, "sequence").and_then(|seq| dict_str(seq, "arrow")))
            .unwrap_or("");
        let dashed = arrow.contains("--")
            || op_dict(op, "sequence")
                .and_then(|seq| seq.get("reply"))
                .is_some_and(|reply| matches!(reply, Attr::Bool(true)));
        let number = op_dict(op, "sequence").and_then(|seq| match seq.get("number") {
            Some(Attr::Int(value)) => Some(*value),
            _ => None,
        });
        let leftward = op_dict(op, "body")
            .and_then(|body| body.get("reversed"))
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        let color = op_dict(op, "body")
            .and_then(|body| dict_str(body, "color"))
            .map(str::to_string);
        let (circle_from, circle_to, cross_from, cross_to, bidirectional, arrow_head) =
            sequence_arrow_decorations(arrow);
        let line = op_dict(op, "plantuml")
            .and_then(|plantuml| match plantuml.get("line") {
                Some(Attr::Int(value)) => Some(*value),
                _ => None,
            })
            .unwrap_or(i64::MAX);
        let parallel = op_dict(op, "sequence")
            .and_then(|seq| seq.get("parallel"))
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        let hidden = op_dict(op, "sequence")
            .and_then(|seq| seq.get("hidden"))
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        let gate = op_dict(op, "sequence")
            .and_then(|seq| dict_str(seq, "gate"))
            .and_then(|value| match value {
                "left_border" => Some(SequenceGate::LeftBorder),
                "right_border" => Some(SequenceGate::RightBorder),
                "short_left" => Some(SequenceGate::ShortLeft),
                "short_right" => Some(SequenceGate::ShortRight),
                "short_right_rtl" => Some(SequenceGate::ShortRightRtl),
                _ => None,
            });
        messages.push(SequenceMessage {
            from: *from,
            to: *to,
            lines,
            dashed,
            leftward,
            circle_from,
            circle_to,
            cross_from,
            cross_to,
            bidirectional,
            arrow_head,
            color,
            number,
            line,
            parallel,
            hidden,
            gate,
        });
    }
    if let Some(max_width) = max_message_size {
        for message in &mut messages {
            let mut wrapped = Vec::new();
            for line in &message.lines {
                wrapped.extend(wrap_sequence_text(
                    metrics,
                    line,
                    max_width,
                    &font_family,
                    message_font_size,
                ));
            }
            message.lines = wrapped;
        }
    }
    let mut row_max_lines = vec![0usize; messages.len()];
    let mut row_start_line = vec![0i64; messages.len()];
    let mut row_end_line = vec![0i64; messages.len()];
    let mut row_start = 0usize;
    while row_start < messages.len() {
        let mut row_end = row_start + 1;
        let mut max_lines = messages[row_start].lines.len().max(1);
        while row_end < messages.len() && messages[row_end].parallel {
            max_lines = max_lines.max(messages[row_end].lines.len().max(1));
            row_end += 1;
        }
        let first_line = messages[row_start].line;
        let last_line = messages[row_end - 1].line;
        for index in row_start..row_end {
            row_max_lines[index] = max_lines;
            row_start_line[index] = first_line;
            row_end_line[index] = last_line;
        }
        row_start = row_end;
    }
    let mut notes: Vec<SequenceNote> = Vec::new();
    for op in ops {
        if op.name != "plantuml.note" {
            continue;
        }
        let Some(note) = op_dict(op, "note") else {
            continue;
        };
        if dict_str(note, "kind") != Some("sequence_note") {
            continue;
        }
        let raw_text = dict_str(note, "text").unwrap_or("");
        let expanded = raw_text
            .replace("\\n", "\n")
            .replace("%newline()", "\n")
            .replace("%chr(10)", "\n")
            .replace("%n()", "\n");
        let lines: Vec<String> = expanded.split('\n').map(str::to_string).collect();
        let position = dict_str(note, "position").unwrap_or("over").to_string();
        let line = match note.get("line") {
            Some(Attr::Int(value)) => *value,
            _ => i64::MAX,
        };
        let on_message = op.operands.len() == 1;
        let target = match op.operands.len() {
            2 => *value_to_index.get(op.operands.get(1)?)?,
            1 => {
                let mut best: Option<(i64, usize, usize)> = None;
                for message in &messages {
                    if message.line < line
                        && best.is_none_or(|(best_line, _, _)| message.line >= best_line)
                    {
                        best = Some((message.line, message.from, message.to));
                    }
                }
                if let Some((_, from, to)) = best {
                    if position == "left" { from } else { to }
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        let color = note.get("color").and_then(|value| match value {
            Attr::Str(color) => Some(color.clone()),
            _ => None,
        });
        let parallel = note
            .get("parallel")
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        notes.push(SequenceNote {
            target,
            position,
            lines,
            line,
            on_message,
            self_message: false,
            self_leftward: false,
            self_preferred: 0.0,
            self_live_adj: 0.0,
            parallel,
            color,
        });
    }
    let mut dividers: Vec<SequenceDivider> = Vec::new();
    for op in ops {
        if op.name != "plantuml.extension" {
            continue;
        }
        let Some(Attr::Dict(extension)) = op.attrs.get("extension") else {
            continue;
        };
        if dict_str(extension, "kind") != Some("sequence.divider") {
            continue;
        }
        let raw = dict_str(extension, "text").unwrap_or("");
        let label = raw
            .strip_prefix("==")
            .and_then(|rest| rest.strip_suffix("=="))
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        let line = match extension.get("line") {
            Some(Attr::Int(value)) => *value,
            _ => i64::MAX,
        };
        dividers.push(SequenceDivider {
            text: label,
            line,
            top: 0.0,
            height: 28.0,
        });
    }
    let mut refs: Vec<SequenceRef> = Vec::new();
    for op in ops {
        if op.name != "plantuml.note" {
            continue;
        }
        let Some(note) = op_dict(op, "note") else {
            continue;
        };
        if dict_str(note, "kind") != Some("sequence_ref") {
            continue;
        }
        let text = dict_str(note, "text").unwrap_or("");
        if text.contains('\n') || sequence_has_markup(text) {
            return None;
        }
        let line = match note.get("line") {
            Some(Attr::Int(value)) => *value,
            _ => i64::MAX,
        };
        let mut targets = Vec::new();
        for operand in op.operands.iter().skip(1) {
            targets.push(*value_to_index.get(operand)?);
        }
        if targets.is_empty() {
            return None;
        }
        refs.push(SequenceRef {
            targets,
            text: text.to_string(),
            line,
        });
    }
    let message_text_h = sequence_text_height(metrics, &font_family, message_font_size);
    let participant_text_h =
            sequence_text_height(metrics, &participant_font_family, participant_font_size);
    let ref_height = message_text_h + participant_text_h + 5.0 + 2.0 + 0.671875;
    let ref_line_height = sequence_text_height(metrics, "SansSerif", 12.0);
    let ref_ascent = font_ascent(metrics, "SansSerif", 12.0, false, false);
    let participant_ascent = font_ascent(
        metrics,
        &participant_font_family,
        participant_font_size,
        false,
        false,
    );
    let message_ascent = font_ascent(metrics, &font_family, message_font_size, false, false);
    let note_line_h = sequence_text_height(metrics, "SansSerif", 13.0);
    let note_texts: Vec<String> = notes.iter().map(|note| note.lines.join("\n")).collect();
    let note_heights: Vec<f64> = note_texts
        .iter()
        .map(|text| {
            (creole_note_text_height(metrics, text, 13.0) + 10.0)
                .trunc()
                .max(25.0)
        })
        .collect();
    let layout_delta_shadow = if teoz { shadow_delta } else { 0.0 };
    let note_preferred_heights: Vec<f64> = note_texts
        .iter()
        .map(|text| creole_note_text_height(metrics, text, 13.0) + 20.0 + layout_delta_shadow)
        .collect();
    let count = participants.len();
    let mut req = vec![vec![0.0f64; count]; count];
    let mut self_gap_after = vec![0.0f64; count];
    let mut self_gap_before = vec![0.0f64; count];
    let mut first_min_center = 0.0f64;
    let mut events: Vec<(i64, u8, usize)> = Vec::with_capacity(
        messages.len()
            + notes.len()
            + refs.len()
            + dividers.len()
            + fragments.len() * 3
            + activation_events.len(),
    );
    for (index, message) in messages.iter().enumerate() {
        events.push((message.line, 0, index));
    }
    for (index, note) in notes.iter().enumerate() {
        events.push((note.line, 1, index));
    }
    for (index, reference) in refs.iter().enumerate() {
        events.push((reference.line, 2, index));
    }
    for (index, fragment) in fragments.iter().enumerate() {
        events.push((fragment.start_line, 3, index));
        for (sep_index, (line, _)) in fragment.separators.iter().enumerate() {
            events.push((*line, 4, index * 1000 + sep_index));
        }
        events.push((fragment.end_line, 5, index));
    }
    for (index, event) in activation_events.iter().enumerate() {
        events.push((event.line, 6, index));
    }
    for (index, divider) in dividers.iter().enumerate() {
        events.push((divider.line, 7, index));
    }
    events.sort_by_key(|event| (event.0, event.1));
    let mut message_teoz_levels: Vec<(usize, usize)> = vec![(0, 0); messages.len()];
    if teoz {
        let mut levels = vec![0usize; count];
        for (event_pos, &(_, kind, index)) in events.iter().enumerate() {
            if kind == 6 {
                let event = &activation_events[index];
                if event.action == "activate" {
                    levels[event.participant] += 1;
                } else if event.action == "deactivate" || event.action == "destroy" {
                    levels[event.participant] = levels[event.participant].saturating_sub(1);
                }
                continue;
            }
            if kind != 0 {
                continue;
            }
            let message = &messages[index];
            let mut from_future = levels[message.from];
            let mut to_future = levels[message.to];
            for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                if future_kind == 0 {
                    if messages[future_index].parallel {
                        continue;
                    }
                    break;
                }
                if future_kind == 1 {
                    continue;
                }
                if future_kind != 6 {
                    break;
                }
                let event = &activation_events[future_index];
                if event.action == "deactivate" {
                    continue;
                }
                if event.action != "activate" {
                    break;
                }
                if event.participant == message.from {
                    from_future += 1;
                }
                if event.participant == message.to {
                    to_future += 1;
                }
            }
            message_teoz_levels[index] = (from_future, to_future);
        }
    }
    let mut message_active_levels: Vec<(usize, usize)> = vec![(0, 0); messages.len()];
    for (message_index, message) in messages.iter().enumerate() {
        let mut levels = vec![0usize; count];
        for event in &activation_events {
            if event.line >= row_start_line[message_index] {
                break;
            }
            if event.action == "activate" {
                levels[event.participant] += 1;
            } else if event.action == "deactivate" || event.action == "destroy" {
                levels[event.participant] = levels[event.participant].saturating_sub(1);
            }
        }
        message_active_levels[message_index] = (levels[message.from], levels[message.to]);
    }
    let message_target_will_activate: Vec<bool> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            activation_events.iter().any(|event| {
                event.action == "activate"
                    && event.participant == message.to
                    && if teoz {
                        event.line >= row_start_line[index] && event.line <= row_end_line[index]
                    } else {
                        event.line == message.line
                    }
            })
        })
        .collect();
    let mut max_activation_levels = vec![0usize; count];
    {
        let mut levels = vec![0usize; count];
        for event in &activation_events {
            if event.action == "activate" {
                levels[event.participant] += 1;
                max_activation_levels[event.participant] =
                    max_activation_levels[event.participant].max(levels[event.participant]);
            } else if event.action == "deactivate" || event.action == "destroy" {
                levels[event.participant] = levels[event.participant].saturating_sub(1);
            }
        }
    }
    let mut message_size_extras = vec![0.0f64; messages.len()];
    let mut message_sub_extras = vec![0.0f64; messages.len()];
    if !teoz {
        for (message_index, message) in messages.iter().enumerate() {
            if let Some(first) = message.lines.first()
                && sequence_line_has_creole(first)
            {
                let spans = creole::parse_inline(first);
                let line_h = creole::line_height(metrics, &spans, &font_family, message_font_size);
                message_size_extras[message_index] = (line_h - message_text_h).max(0.0);
                message_sub_extras[message_index] =
                    creole::sub_extra_height(metrics, &spans, &font_family, message_font_size);
            }
        }
    }
    let mut message_text_widths = vec![0.0f64; messages.len()];
    let mut gate_floor = vec![0.0f64; count];
    for (message_index, message) in messages.iter().enumerate() {
        let prefix = message.number.map_or(0.0, |number| {
            text_width(
                metrics,
                &number.to_string(),
                &font_family,
                message_font_size,
                true,
                false,
            ) + 4.0
        });
        let mut text_w = 0.0f64;
        for (line_index, line) in message.lines.iter().enumerate() {
            let line_w = sequence_line_width(metrics, line, &font_family, message_font_size)
                + if line_index == 0 { prefix } else { 0.0 };
            text_w = text_w.max(line_w);
        }
        message_text_widths[message_index] = text_w;
        if message.from == message.to && message.gate.is_none() {
            let preferred = sequence_self_preferred_width(
                metrics,
                &message.lines,
                &font_family,
                message_font_size,
            );
            let idx = message.from;
            if teoz {
                if message.leftward {
                    if idx > 0 {
                        let delta = max_activation_levels[idx - 1] as f64 * 5.0;
                        self_gap_before[idx] = self_gap_before[idx].max(preferred + delta);
                    }
                } else if idx < count - 1 {
                    let delta = max_activation_levels[idx] as f64 * 5.0;
                    self_gap_after[idx] = self_gap_after[idx].max(preferred + delta);
                }
            } else {
                let level = message_active_levels[message_index].0;
                let live_thick = if level > 0 {
                    5.0 + level as f64 * 5.0
                } else {
                    0.0
                };
                let needed = preferred + live_thick + live_thick;
                if message.leftward {
                    if idx > 0 {
                        self_gap_before[idx] = self_gap_before[idx].max(needed);
                    } else {
                        first_min_center = first_min_center.max(needed);
                    }
                } else if idx < count - 1 {
                    self_gap_after[idx] = self_gap_after[idx].max(needed);
                }
            }
            continue;
        }
        if let Some(gate) = message.gate {
            if teoz && matches!(gate, SequenceGate::LeftBorder | SequenceGate::ShortLeft) {
                let needed = text_w + 24.0 + 5.0;
                gate_floor[message.from] = gate_floor[message.from].max(needed);
            }
            continue;
        }
        let (from_level, to_level) = message_active_levels[message_index];
        let mut width = text_w + 24.0;
        let create_event = activation_events.iter().any(|event| {
            event.action == "create"
                && event.participant == message.to
                && event.line < message.line
                && !messages.iter().any(|other| {
                    other.line > event.line && other.line < message.line && other.to == message.to
                })
        });
        if create_event {
            width += participants[message.to].width / 2.0;
        }
        let (a, b) = (message.from, message.to);
        if teoz {
            let (from_future, to_future) = message_teoz_levels[message_index];
            let (lo, hi, needed) = if a < b {
                let mut needed = width;
                if to_future > 0 || message_target_will_activate[message_index] {
                    needed += 5.0;
                }
                (a, b, needed)
            } else {
                let mut needed = width;
                if from_future > 0 {
                    needed += 5.0;
                }
                needed += to_future as f64 * 5.0;
                (b, a, needed)
            };
            if needed > req[lo][hi] {
                req[lo][hi] = needed;
            }
        } else {
            width += from_level as f64 * 5.0;
            if to_level > 0 {
                width += 5.0;
            }
            if width > req[a][b] {
                req[a][b] = width;
            }
            if width > req[b][a] {
                req[b][a] = width;
            }
        }
    }
    let effective_margin = 5.0 + root_margin;
    let effective_widths: Vec<f64> = participants
        .iter()
        .map(|participant| {
            let base = if participant.kind == "actor" {
                participant.width
            } else {
                participant.width + 2.0 * participant_padding
            };
            base + layout_delta_shadow
        })
        .collect();
    let mut centers = vec![0.0f64; count];
    centers[0] = (effective_margin + effective_widths[0] / 2.0)
        .max(first_min_center)
        .max(gate_floor[0]);
    for j in 1..count {
        let min_gap = (effective_widths[j - 1] / 2.0 + effective_widths[j] / 2.0 + 10.0)
            .max(self_gap_before[j])
            .max(self_gap_after[j - 1]);
        let mut best = centers[j - 1] + min_gap;
        for i in 0..j {
            if req[i][j] > 0.0 {
                best = best.max(centers[i] + req[i][j]);
            }
        }
        centers[j] = best.max(gate_floor[j]);
    }
    let mut border_left = participants
        .iter()
        .enumerate()
        .map(|(index, participant)| centers[index] - participant.width / 2.0)
        .fold(f64::INFINITY, f64::min);
    let mut border_right = participants
        .iter()
        .enumerate()
        .map(|(index, participant)| centers[index] + participant.width / 2.0)
        .fold(f64::NEG_INFINITY, f64::max);
    for (message_index, message) in messages.iter().enumerate() {
        let span = message_text_widths[message_index] + 24.0;
        match message.gate {
            Some(SequenceGate::LeftBorder) => {
                border_left = border_left.min(centers[message.from] - span);
            }
            Some(SequenceGate::RightBorder) => {
                border_right = border_right.max(centers[message.from] + span);
            }
            _ => {}
        }
    }
    let head_top = 5.0;
    let head_h = participants
        .iter()
        .map(|participant| participant.height)
        .fold(0.0_f64, f64::max);
    let life_top = head_top + head_h + 1.0 + layout_delta_shadow;
    let message_spacing = message_text_h + 14.0;
    let note_extra = if teoz {
        0.0
    } else if notes.iter().any(|note| {
        note.on_message
            && messages
                .iter()
                .filter(|message| message.line < note.line)
                .max_by_key(|message| message.line)
                .is_some_and(|message| message.from != message.to)
    }) {
        3.0
    } else {
        0.0
    };
    let frag_y_backoff = message_text_h - 1.0;
    let frag_after_header = 2.0 * message_text_h + 8.0;
    let frag_sep_backoff = message_text_h + 5.0;
    let frag_line_h11 = sequence_text_height(metrics, "SansSerif", 11.0);
    let frag_after_sep = message_text_h + frag_line_h11 + 7.0;
    let frag_end_backoff = message_text_h + 6.0;
    let frag_after_end = message_spacing - 1.0;
    let mut line_ys: Vec<f64> = vec![0.0; messages.len()];
    let mut message_from_x: Vec<f64> = vec![0.0; messages.len()];
    let mut message_to_x: Vec<f64> = vec![0.0; messages.len()];
    let mut message_text_delta: Vec<f64> = vec![0.0; messages.len()];
    let mut message_is_left: Vec<bool> = vec![false; messages.len()];
    let mut self_delta_x1: Vec<f64> = vec![0.0; messages.len()];
    let mut created_at: Vec<Option<(f64, f64)>> = vec![None; count];
    let mut destroy_marks: Vec<(usize, f64)> = Vec::new();
    let mut pending_create: Option<usize> = None;
    let mut last_msg_extra = 0.0f64;
    let mut last_msg_advance_y: Option<f64> = None;
    let mut last_self_return_y: Option<f64> = None;
    let mut last_msg_tile_top: Option<f64> = None;
    let mut last_msg_tile_height = 0.0f64;
    let mut last_msg_contact = 0.0f64;
    let mut last_msg_parallel = false;
    let mut last_msg_self_participant: Option<usize> = None;
    let mut last_msg_self_deactivate = false;
    let mut last_msg_extra_height = 0.0f64;
    let mut note_push_extra = 0.0f64;
    let mut self_from: Vec<Option<f64>> = vec![None; messages.len()];
    let mut self_to: Vec<Option<f64>> = vec![None; messages.len()];
    let mut self_return: Vec<Option<f64>> = vec![None; messages.len()];
    let mut self_leftward_flags: Vec<bool> = vec![false; messages.len()];
    let mut note_boxes: Vec<(f64, f64, f64)> = vec![(0.0, 0.0, 0.0); notes.len()];
    let mut ref_tops: Vec<f64> = vec![0.0; refs.len()];
    let mut active_stacks: Vec<Vec<(f64, f64, usize, Option<String>)>> =
        vec![Vec::new(); participants.len()];
    let mut le_msg_arrow: Vec<Option<f64>> = vec![None; count];
    let mut le_seen_act: Vec<bool> = vec![false; count];
    let mut le_seen_deact: Vec<bool> = vec![false; count];
    let mut claims_activate: Vec<Option<f64>> = vec![None; count];
    let mut last_step_y = life_top + 8.0;
    let mut last_msg_bottom_y = life_top + 8.0;
    let mut last_step_y_self_end: Option<f64> = None;
    let mut life_tile_ys = vec![0.0f64; activation_events.len()];
    let mut message_bottom_ys = vec![0.0f64; messages.len()];
    let mut message_self_end_ys: Vec<Option<f64>> = vec![None; messages.len()];
    let mut last_msg_line: Option<i64> = None;
    let mut activation_bars: Vec<SequenceActivationBar> = Vec::new();
    let mut last_msg_y: Option<f64> = None;
    let mut last_message_index: Option<usize> = None;
    let mut last_msg_lines = 0usize;
    let mut last_msg_self = false;
    let mut last_note_bottom: Option<f64> = None;
    let mut last_ref_bottom: Option<f64> = None;
    let mut forced_next_y: Option<f64> = None;
    let mut open_fragments: Vec<usize> = Vec::new();
    let mut content_bottom = life_top;
    let mut first_message = true;
    let mut last_msg_leftward = false;
    let mut last_msg_text_lines = 0usize;
    let mut last_msg_preferred = 0.0f64;
    let mut teoz_cursor = life_top + 8.0;
    let mut teoz_pending_cursor: Option<f64> = None;
    let mut teoz_frag_depth = 0usize;
    let mut teoz_block_start: Option<f64> = None;
    let mut teoz_block_max_h = 0.0f64;
    let mut teoz_msg_block_contact = 0.0f64;
    let mut teoz_frag_shift_block: Option<(f64, f64, i64, i64)> = None;
    let mut teoz_block_from_fragment = false;
    let mut teoz_parallel_frag: Option<(f64, f64, usize, usize)> = None;
    fn sequence_default_next_y(
        first_message: bool,
        life_top: f64,
        message_text_h: f64,
        last_msg_y: Option<f64>,
        last_msg_lines: usize,
        last_msg_self: bool,
        last_note_bottom: Option<f64>,
        last_ref_bottom: Option<f64>,
        note_extra: f64,
        last_msg_extra: f64,
    ) -> f64 {
        let self_extra = if last_msg_self { 13.0 } else { 0.0 };
        if first_message {
            life_top + message_text_h + 16.0 + note_extra
        } else if let Some(note_bottom) = last_note_bottom {
            note_bottom + 26.2656
        } else if let Some(ref_bottom) = last_ref_bottom {
            ref_bottom + message_text_h + 11.0
        } else {
            last_msg_y.unwrap_or(life_top)
                + last_msg_lines as f64 * message_text_h
                + 14.0
                + self_extra
                + note_extra
                + last_msg_extra
        }
    }
    for event_pos in 0..events.len() {
        let (_, kind, index) = events[event_pos];
        if kind == 0 {
            let message = &messages[index];
            let self_extra = if last_msg_self { 13.0 } else { 0.0 };
            let message_has_text = message.lines.iter().any(|line| !line.is_empty());
            let is_row_start = !message.parallel || index == 0;
            let row_lines = row_max_lines[index];
            let extra_lines = if is_row_start && row_lines > 1 {
                (row_lines - 1) as f64 * message_text_h
            } else {
                0.0
            };
            let mut teoz_post_cursor: Option<f64> = None;
            let mut y = if teoz && message.parallel && teoz_frag_shift_block.is_some() {
                forced_next_y = None;
                let (bs_y, block_max_h, start_line, end_line) =
                    teoz_frag_shift_block.take().unwrap();
                let contact = if message.from == message.to {
                    let text_height = message_text_h + 2.0;
                    (text_height + text_height + 13.0) / 2.0
                } else {
                    message_text_h + 6.0
                };
                for fragment in fragments.iter_mut() {
                    if fragment.start_line >= start_line && fragment.end_line <= end_line {
                        fragment.top += contact;
                        for sep in fragment.separator_ys.iter_mut() {
                            *sep += contact;
                        }
                    }
                }
                for (mi, other) in messages.iter().enumerate() {
                    if other.line >= start_line && other.line <= end_line {
                        line_ys[mi] += contact;
                    }
                }
                for (ni, note) in notes.iter().enumerate() {
                    if note.line >= start_line && note.line <= end_line {
                        note_boxes[ni].1 += contact;
                    }
                }
                for (ri, reference) in refs.iter().enumerate() {
                    if reference.line >= start_line && reference.line <= end_line {
                        ref_tops[ri] += contact;
                    }
                }
                let lines_h = if message_has_text {
                    row_lines as f64 * message_text_h
                } else {
                    0.0
                };
                teoz_post_cursor = Some(bs_y + contact + (block_max_h - 4.0));
                bs_y + lines_h + 6.0
            } else if teoz && message.parallel && teoz_block_from_fragment {
                let lines_h = if message_has_text {
                    row_lines as f64 * message_text_h
                } else {
                    0.0
                };
                let base = teoz_block_start.unwrap_or(life_top + 8.0);
                base + lines_h + 6.0
            } else if teoz && !message.parallel && teoz_pending_cursor.is_some() {
                let cursor = teoz_pending_cursor.take().unwrap_or(life_top);
                let lines_h = if message_has_text {
                    row_lines as f64 * message_text_h
                } else {
                    0.0
                };
                let is_self_msg = message.from == message.to && message.gate.is_none();
                let arrow_offset = if is_self_msg {
                    row_lines.max(1) as f64 * message_text_h + 6.0
                } else {
                    lines_h + 6.0
                };
                cursor + arrow_offset
            } else if message.parallel && index > 0 {
                line_ys[index - 1]
            } else if let Some(y) = forced_next_y.take() {
                y + extra_lines
            } else if first_message {
                let lines_h = if message_has_text {
                    row_lines as f64 * message_text_h
                } else {
                    0.0
                };
                life_top + lines_h + if teoz { 14.0 } else { 16.0 } + note_extra
            } else if let Some(note_bottom) = last_note_bottom.take() {
                note_bottom + 26.2656 + extra_lines
            } else if let Some(ref_bottom) = last_ref_bottom.take() {
                ref_bottom + message_text_h + 11.0 + extra_lines
            } else {
                last_msg_advance_y.or(last_msg_y).unwrap_or(life_top)
                    + last_msg_lines as f64 * message_text_h
                    + 14.0
                    + self_extra
                    + note_extra
                    + last_msg_extra
                    + extra_lines
                    + note_push_extra
            };
            note_push_extra = 0.0;
            if !teoz {
                y += message_size_extras[index];
            }
            last_msg_extra_height = extra_lines;
            line_ys[index] = y;
            let from_center = centers[message.from];
            let to_center = centers[message.to];
            let mut from_x = from_center;
            let mut to_x = to_center;
            let layout_y = y;
            let mut self_delta_y = 0.0f64;
            let mut self_is_activated = false;
            let mut self_will_activate = false;
            let mut self_will_deactivate = false;
            let is_self_message = message.from == message.to && message.gate.is_none();
            if is_self_message {
                self_is_activated = !active_stacks[message.from].is_empty();
                self_will_activate = events.get(event_pos + 1).is_some_and(|&(_, kind, idx)| {
                    kind == 6
                        && activation_events[idx].action == "activate"
                        && activation_events[idx].participant == message.from
                });
                self_will_deactivate = events[event_pos + 1..]
                    .iter()
                    .take_while(|&&(_, kind, _)| kind != 0)
                    .any(|&(_, kind, idx)| {
                        kind == 6
                            && activation_events[idx].action == "deactivate"
                            && activation_events[idx].participant == message.from
                    });
                if !teoz {
                    if self_will_activate && !self_is_activated {
                        self_delta_y -= 5.0;
                    }
                    if self_will_deactivate {
                        self_delta_y += 5.0;
                    }
                }
            }
            message_is_left[index] = if is_self_message {
                message.leftward
            } else if let Some(gate) = message.gate {
                matches!(gate, SequenceGate::ShortRightRtl)
            } else {
                to_center < from_center
            };
            if message.from != message.to && message.gate.is_none() {
                if teoz {
                    let (from_level, to_level) = message_teoz_levels[index];
                    if to_center < from_center {
                        let mut x1 = from_center;
                        if from_level == 1 {
                            x1 -= 5.0;
                        } else if from_level > 2 {
                            x1 += 5.0 * (from_level as f64 - 2.0);
                        }
                        let x2 = to_center + 5.0 * to_level as f64;
                        from_x = x1;
                        to_x = x2;
                    } else {
                        let x1 = from_center + 5.0 * from_level as f64;
                        let adjusted_tl = if to_level > 0 { to_level as i64 - 2 } else { 0 };
                        let x2 = to_center + 5.0 * adjusted_tl as f64;
                        from_x = x1;
                        to_x = x2;
                    }
                } else {
                    let from_active = !active_stacks[message.from].is_empty();
                    let to_active = !active_stacks[message.to].is_empty();
                    let mut to_will_activate = false;
                    let mut from_will_activate = false;
                    let mut from_will_deactivate = false;
                    let mut to_will_deactivate = false;
                    for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                        if future_kind == 0 {
                            break;
                        }
                        if future_kind != 6 {
                            continue;
                        }
                        let future = &activation_events[future_index];
                        if future.participant == message.to {
                            if future.action == "activate" {
                                to_will_activate = true;
                            } else if to_active
                                && future.action == "deactivate"
                                && future.line > message.line
                            {
                                to_will_deactivate = true;
                            }
                        }
                        if future.participant == message.from {
                            if future.action == "activate" {
                                from_will_activate = true;
                            } else if from_active
                                && future.action == "deactivate"
                                && future.line > message.line
                            {
                                from_will_deactivate = true;
                            }
                        }
                    }
                    let leftward = from_center > to_center;
                    if (from_active || from_will_activate) && !from_will_deactivate {
                        if leftward {
                            from_x -= 5.0;
                        } else {
                            from_x += 5.0;
                        }
                    }
                    if (to_active || to_will_activate) && !to_will_deactivate {
                        if leftward {
                            to_x += 5.0;
                        } else {
                            to_x -= 5.0;
                        }
                    }
                }
            }
            if let Some(gate) = message.gate {
                let span = message_text_widths[index] + 24.0;
                let cx = centers[message.from];
                match gate {
                    SequenceGate::LeftBorder => {
                        let (_, to_future) = message_teoz_levels[index];
                        let tx = if to_future > 0 {
                            cx + 5.0 * (to_future as f64 - 2.0)
                        } else {
                            cx
                        };
                        let computed_fx = tx - span;
                        message_text_delta[index] = computed_fx - border_left;
                        from_x = border_left;
                        if message.circle_from {
                            from_x += 6.0;
                        }
                        to_x = tx;
                    }
                    SequenceGate::RightBorder => {
                        let from_level = message_active_levels[index].0;
                        from_x = cx + 5.0 * from_level as f64;
                        to_x = border_right;
                        if message.circle_to {
                            to_x -= 6.0;
                        }
                    }
                    SequenceGate::ShortLeft => {
                        to_x = cx;
                        from_x = cx - span;
                    }
                    SequenceGate::ShortRight => {
                        from_x = cx;
                        to_x = cx + span;
                    }
                    SequenceGate::ShortRightRtl => {
                        let (_, to_future) = message_teoz_levels[index];
                        let tx = cx + 5.0 * to_future as f64;
                        from_x = cx + span;
                        if message.circle_from {
                            from_x -= 6.0;
                        }
                        to_x = tx;
                    }
                }
            }
            let is_create = pending_create == Some(message.to);
            pending_create = None;
            let mut extra_advance = 0.0f64;
            if is_create {
                let target = &participants[message.to];
                to_x = if from_center > to_center {
                    to_center + target.width / 2.0
                } else {
                    to_center - target.width / 2.0
                };
                let line_half = 10.0f64;
                let line_ph = 20.0f64;
                let create_tile_height =
                    (message_text_h + 14.0).max(target.height + line_half + 1.0);
                let arrow_y_point = message_text_h + 6.0;
                let create_tile_start = y - arrow_y_point - line_half;
                let create_head_y = create_tile_start + line_half;
                let create_lifeline_start = create_tile_start + create_tile_height / 2.0 + line_ph;
                created_at[message.to] = Some((create_head_y, create_lifeline_start));
                extra_advance = create_tile_height - (message_text_h + 14.0);
            }
            last_msg_extra = extra_advance;
            let rendered_y = layout_y + self_delta_y;
            if is_self_message {
                let level = if teoz {
                    message_active_levels[index].0
                } else {
                    0
                };
                let (sf, st, sr) = if teoz {
                    let has_bar = level > 0;
                    if message.leftward {
                        let act_left = if has_bar {
                            from_center - 5.0
                        } else {
                            from_center
                        };
                        let outgoing = if has_bar { act_left } else { from_center };
                        (outgoing, act_left - 42.0, act_left - 1.0)
                    } else {
                        let act_right = if has_bar {
                            from_center + level as f64 * 5.0
                        } else {
                            from_center
                        };
                        let outgoing = if has_bar { act_right } else { from_center };
                        (outgoing, act_right + 42.0, act_right + 1.0)
                    }
                } else {
                    let has_bar = self_is_activated || self_will_activate;
                    let has_bar_at_return = has_bar && !self_will_deactivate;
                    if message.leftward {
                        let act_left = if has_bar {
                            from_center - 5.0
                        } else {
                            from_center
                        };
                        let ret_edge = if has_bar_at_return {
                            act_left
                        } else {
                            from_center
                        };
                        let outgoing = if self_is_activated {
                            act_left
                        } else {
                            from_center
                        };
                        (outgoing, act_left - 42.0, ret_edge - 1.0)
                    } else {
                        let act_right = if has_bar {
                            from_center + 5.0
                        } else {
                            from_center
                        };
                        let ret_edge = if has_bar_at_return {
                            act_right
                        } else {
                            from_center
                        };
                        let outgoing = if self_is_activated {
                            act_right
                        } else {
                            from_center
                        };
                        (outgoing, act_right + 42.0, ret_edge + 1.0)
                    }
                };
                if teoz {
                    let mut level_considere = level as i32;
                    for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                        if future_kind == 6 {
                            let event = &activation_events[future_index];
                            if event.participant == message.from {
                                if event.action == "activate" {
                                    level_considere += 1;
                                } else if event.action == "deactivate" {
                                    level_considere = (level_considere - 1).max(0);
                                }
                            }
                            continue;
                        }
                        if future_kind == 0 {
                            if messages[future_index].parallel {
                                continue;
                            }
                            break;
                        }
                        if future_kind == 1 {
                            continue;
                        }
                        break;
                    }
                    self_delta_x1[index] = (level as f64 - level_considere as f64) * 5.0;
                }
                self_from[index] = Some(sf);
                self_to[index] = Some(st);
                self_return[index] = Some(sr);
                self_leftward_flags[index] = message.leftward;
                from_x = sf;
                to_x = st;
                last_self_return_y = Some(rendered_y + 13.0);
                last_msg_self_participant = Some(message.from);
                last_msg_self_deactivate = self_will_deactivate;
            } else {
                last_self_return_y = None;
                last_msg_self_participant = None;
                last_msg_self_deactivate = false;
            }
            message_from_x[index] = from_x;
            message_to_x[index] = to_x;
            line_ys[index] = rendered_y;
            last_msg_advance_y = Some(layout_y);
            if is_self_message {
                let preferred = sequence_self_preferred_width(
                    metrics,
                    &message.lines,
                    &font_family,
                    message_font_size,
                );
                let (min_x, max_x) = if message.leftward {
                    (from_x - preferred, from_x)
                } else {
                    (from_x, from_x + preferred)
                };
                for &fi in &open_fragments {
                    let frag = &mut fragments[fi];
                    frag.msg_min_x = Some(frag.msg_min_x.map_or(min_x, |v| v.min(min_x)));
                    frag.msg_max_x = Some(frag.msg_max_x.map_or(max_x, |v| v.max(max_x)));
                }
            }
            last_msg_y = Some(rendered_y);
            last_message_index = Some(index);
            last_msg_lines = if is_self_message {
                usize::from(message_has_text)
            } else {
                1
            };
            last_msg_self = is_self_message;
            last_msg_leftward = message.leftward;
            last_msg_text_lines = message.lines.len();
            last_msg_preferred = if last_msg_self {
                sequence_self_preferred_width(
                    metrics,
                    &message.lines,
                    &font_family,
                    message_font_size,
                )
            } else {
                0.0
            };
            first_message = false;
            content_bottom = if is_self_message {
                content_bottom.max(y + 13.0)
            } else {
                y
            };
            if teoz {
                for state in le_msg_arrow.iter_mut() {
                    *state = None;
                }
                for state in le_seen_act.iter_mut() {
                    *state = false;
                }
                for state in le_seen_deact.iter_mut() {
                    *state = false;
                }
                last_step_y = rendered_y;
                last_step_y_self_end = if is_self_message {
                    Some(rendered_y + 13.0)
                } else {
                    None
                };
                message_bottom_ys[index] = 0.0;
                message_self_end_ys[index] = if is_self_message {
                    Some(rendered_y + 13.0)
                } else {
                    None
                };
                last_msg_line = Some(message.line);
                le_msg_arrow[message.from] = Some(rendered_y);
                if !is_self_message {
                    le_msg_arrow[message.to] = Some(rendered_y);
                }
                let mut future_pos = event_pos + 1;
                while future_pos < events.len() {
                    let (_, future_kind, future_index) = events[future_pos];
                    if future_kind == 0 {
                        break;
                    }
                    if future_kind == 6 {
                        let future = &activation_events[future_index];
                        if future.action == "activate"
                            && future.line != message.line
                            && (future.participant == message.from
                                || future.participant == message.to)
                        {
                            claims_activate[future.participant] = Some(rendered_y);
                        }
                    }
                    future_pos += 1;
                }
                let lines_h = if message_has_text {
                    row_max_lines[index].max(1) as f64 * message_text_h
                } else {
                    0.0
                };
                let tile_top = if is_self_message {
                    y - (row_max_lines[index].max(1) as f64 * message_text_h + 6.0)
                } else {
                    y - (lines_h + 6.0)
                };
                let tile_h = lines_h + if is_self_message { 27.0 } else { 14.0 };
                last_msg_bottom_y = tile_top + tile_h;
                message_bottom_ys[index] = last_msg_bottom_y;
                if let Some(cursor) = teoz_post_cursor {
                    teoz_cursor = cursor;
                    teoz_block_start = Some(tile_top);
                    teoz_msg_block_contact = if is_self_message {
                        message_text_h + 8.5
                    } else {
                        message_text_h + 6.0
                    };
                } else if message.parallel {
                    let bs = match teoz_block_start {
                        Some(bs) => bs,
                        None => {
                            teoz_block_start = Some(tile_top);
                            tile_top
                        }
                    };
                    teoz_block_max_h = teoz_block_max_h.max(tile_h);
                    teoz_cursor = bs + teoz_block_max_h;
                    let contact = if is_self_message {
                        message_text_h + 8.5
                    } else {
                        message_text_h + 6.0
                    };
                    teoz_msg_block_contact = teoz_msg_block_contact.max(contact);
                } else {
                    teoz_cursor = tile_top + tile_h;
                    if teoz_frag_depth == 0 {
                        teoz_block_start = Some(tile_top);
                        teoz_block_max_h = tile_h;
                        teoz_msg_block_contact = if is_self_message {
                            message_text_h + 8.5
                        } else {
                            message_text_h + 6.0
                        };
                        if !message.parallel {
                            teoz_block_from_fragment = false;
                        }
                    }
                }
                let contact = if is_self_message {
                    message_text_h + 8.5
                } else {
                    message_text_h + 6.0
                };
                last_msg_tile_top = Some(tile_top);
                last_msg_tile_height = tile_h;
                last_msg_contact = contact;
                last_msg_parallel = message.parallel;
                teoz_pending_cursor = Some(teoz_cursor);
                forced_next_y = None;
            }
            for &fi in &open_fragments {
                let frag = &mut fragments[fi];
                frag.min_participant = Some(
                    frag.min_participant
                        .map_or(message.from.min(message.to), |v| {
                            v.min(message.from).min(message.to)
                        }),
                );
                frag.max_participant = Some(
                    frag.max_participant
                        .map_or(message.from.max(message.to), |v| {
                            v.max(message.from).max(message.to)
                        }),
                );
            }
        } else if kind == 1 {
            if teoz {
                for state in le_msg_arrow.iter_mut() {
                    *state = None;
                }
                for state in le_seen_act.iter_mut() {
                    *state = false;
                }
                for state in le_seen_deact.iter_mut() {
                    *state = false;
                }
            }
            let note = &notes[index];
            let note_line = note.line;
            let note_message_index = last_message_index.take();
            let target = &participants[note.target];
            let target_center = centers[note.target];
            let lifeline = target_center - target.width / 2.0 + (target.width / 2.0).floor();
            let text_w = note
                .lines
                .iter()
                .map(|line| text_width(metrics, line, "SansSerif", 13.0, false, false))
                .fold(0.0f64, f64::max);
            let width = creole_note_width_estimate(metrics, &note_texts[index], teoz);
            let height = note_heights[index];
            let note_preferred_h = note_preferred_heights[index];
            let self_extra = if last_msg_self { 13.0 } else { 0.0 };
            let is_right_note = note.position == "right";
            if teoz
                && note.parallel
                && !note.on_message
                && (is_right_note || note.position == "left")
                && let Some(msg_tile_top) = last_msg_tile_top
                && let Some(current_msg_y) = last_msg_y
            {
                let note_contact = note_preferred_h / 2.0;
                let msg_contact = last_msg_contact;
                let msg_zzz = last_msg_tile_height - msg_contact;
                let note_zzz = note_preferred_h - note_contact;
                let max_contact = msg_contact.max(note_contact);
                let (contact_delta, combined_h) = if last_msg_parallel {
                    (0.0, last_msg_tile_height.max(note_preferred_h))
                } else {
                    (
                        max_contact - note_contact,
                        max_contact + msg_zzz.max(note_zzz),
                    )
                };
                let tile_top = msg_tile_top + contact_delta;
                let top = tile_top + 5.0;
                let level_offset = active_stacks[note.target].len() as f64 * 5.0;
                let left = if is_right_note {
                    target_center + level_offset + 5.0
                } else {
                    target_center - level_offset - width - 5.0
                };
                note_boxes[index] = (left, top, width);
                for &fi in &open_fragments {
                    let frag = &mut fragments[fi];
                    frag.msg_min_x = Some(frag.msg_min_x.map_or(left, |v| v.min(left)));
                    frag.msg_max_x = Some(
                        frag.msg_max_x
                            .map_or(left + width + 5.0, |v| v.max(left + width + 5.0)),
                    );
                }
                let _ = current_msg_y;
                last_note_bottom = None;
                last_ref_bottom = None;
                forced_next_y = None;
                teoz_cursor = msg_tile_top + combined_h;
                if teoz_frag_depth == 0 {
                    teoz_block_max_h = teoz_block_max_h.max(combined_h);
                    if let Some(bs) = teoz_block_start {
                        teoz_cursor = bs + teoz_block_max_h;
                    }
                }
                teoz_pending_cursor = Some(teoz_cursor);
                if combined_h > last_msg_tile_height
                    && let (Some(msg_line), Some(msg_top)) = (last_msg_line, last_msg_tile_top)
                {
                    let new_y = msg_top + combined_h;
                    for ev_index in 0..activation_events.len() {
                        let ev_line = activation_events[ev_index].line;
                        if ev_line >= msg_line && ev_line < note_line {
                            life_tile_ys[ev_index] = new_y;
                        }
                    }
                }
                continue;
            }
            if note.on_message && last_msg_self && last_msg_y.is_some() {
                let layout_width = text_w + 31.0 + layout_delta_shadow;
                let self_text_h = last_msg_text_lines.max(1) as f64 * message_text_h + 2.0;
                let self_starting_y = last_msg_y.unwrap() - self_text_h - 4.0;
                let self_preferred_h = self_text_h + 4.0 + 13.0 + 8.0;
                let push = (self_preferred_h.max(note_preferred_h) - note_preferred_h) / 2.0;
                let top = if teoz {
                    self_starting_y + 5.0
                } else {
                    self_starting_y + push + 5.0
                };
                let active_shift = max_activation_levels[note.target] as f64 * 5.0;
                let self_active_level = active_stacks[note.target].len();
                let left = if is_right_note {
                    if teoz {
                        target_center
                            + active_shift
                            + if last_msg_leftward {
                                0.0
                            } else {
                                last_msg_preferred
                            }
                            + 5.0
                    } else {
                        let base_right = target_center.trunc();
                        if last_msg_leftward {
                            base_right + 5.0
                        } else {
                            base_right + last_msg_preferred + 5.0
                        }
                    }
                } else if teoz {
                    let base = target_center - layout_width;
                    let live_adj = if last_msg_leftward && self_active_level > 0 {
                        5.0
                    } else {
                        0.0
                    };
                    let starting_x = if last_msg_leftward {
                        base - last_msg_preferred - live_adj
                    } else {
                        base
                    };
                    starting_x + 5.0
                } else {
                    let base = (target_center - layout_width).trunc();
                    let starting_x = if last_msg_leftward {
                        base - last_msg_preferred
                    } else {
                        base
                    };
                    starting_x + 5.0
                };
                note_boxes[index] = (left, top, width);
                notes[index].self_message = true;
                notes[index].self_leftward = last_msg_leftward;
                notes[index].self_preferred = last_msg_preferred;
                notes[index].self_live_adj = if teoz && last_msg_leftward && self_active_level > 0 {
                    5.0
                } else {
                    0.0
                };
                let starting_x = left - 5.0;
                for &fi in &open_fragments {
                    let frag = &mut fragments[fi];
                    let (min_x, max_x) = if is_right_note {
                        let min_x = if last_msg_leftward {
                            (target_center - last_msg_preferred).min(starting_x)
                        } else {
                            starting_x
                        };
                        (min_x, target_center + layout_width + 5.0)
                    } else {
                        (starting_x, starting_x + layout_width + last_msg_preferred)
                    };
                    frag.msg_min_x = Some(frag.msg_min_x.map_or(min_x, |v| v.min(min_x)));
                    frag.msg_max_x = Some(frag.msg_max_x.map_or(max_x, |v| v.max(max_x)));
                }
                last_ref_bottom = None;
                forced_next_y = None;
                if teoz {
                    if let Some(msg_tile_top) = last_msg_tile_top {
                        let combined_h = last_msg_tile_height.max(note_preferred_h);
                        teoz_cursor = msg_tile_top + combined_h;
                        teoz_pending_cursor = Some(teoz_cursor);
                        if combined_h > last_msg_tile_height
                            && let Some(msg_line) = last_msg_line
                        {
                            let new_y = msg_tile_top + combined_h;
                            for ev_index in 0..activation_events.len() {
                                let ev_line = activation_events[ev_index].line;
                                if ev_line >= msg_line && ev_line < note_line {
                                    life_tile_ys[ev_index] = new_y;
                                }
                            }
                        }
                    }
                }
                continue;
            }
            if note.on_message {
                let active_level = active_stacks[note.target].len();
                let mut look_ahead_level = active_level;
                if last_msg_y.is_some() {
                    for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                        if future_kind == 0 {
                            break;
                        }
                        if future_kind == 6 {
                            let future = &activation_events[future_index];
                            if future.participant == note.target && future.action == "activate" {
                                look_ahead_level = active_level + 1;
                                break;
                            }
                        }
                    }
                }
                let back_offset = if teoz {
                    message_text_h + 1.0
                } else {
                    message_spacing - 10.0 + last_msg_extra_height
                };
                let top = last_msg_y.unwrap_or(life_top) - back_offset;
                let left = if is_right_note {
                    if teoz {
                        target_center + look_ahead_level as f64 * 5.0 + 5.0
                    } else {
                        let base = (target_center + look_ahead_level as f64 * 5.0).trunc();
                        base + 5.0
                    }
                } else {
                    let layout_width = text_w + 31.0;
                    (target_center - layout_width).trunc() + 5.0
                };
                note_boxes[index] = (left, top, width);
                let arrow_ph = if last_msg_extra_height > 0.0 {
                    message_spacing + last_msg_extra_height
                } else {
                    2.0 * message_spacing - 10.0
                };
                if note_preferred_h > arrow_ph {
                    let push = note_preferred_h - arrow_ph - note_extra;
                    if push > 0.0 {
                        note_push_extra = note_push_extra.max(push);
                    }
                }
                if !teoz && let Some(message_index) = note_message_index {
                    let center_arrow_ph = message_spacing + last_msg_extra_height;
                    if note_preferred_h > center_arrow_ph {
                        let arrow_push = (note_preferred_h - center_arrow_ph) / 2.0 - note_extra;
                        if arrow_push > 0.0 {
                            line_ys[message_index] += arrow_push;
                            if let Some(y) = last_msg_y.as_mut() {
                                *y += arrow_push;
                            }
                        }
                    }
                }
                content_bottom = content_bottom.max(top + note_preferred_h - 13.0);
                if teoz {
                    last_note_bottom = Some(top + note_heights[index]);
                    if let Some(msg_tile_top) = last_msg_tile_top {
                        let combined_h = if note.parallel && !last_msg_parallel {
                            let note_contact = note_preferred_h / 2.0;
                            let msg_contact = last_msg_contact;
                            let max_contact = msg_contact.max(note_contact);
                            max_contact
                                + (last_msg_tile_height - msg_contact)
                                    .max(note_preferred_h - note_contact)
                        } else {
                            last_msg_tile_height.max(note_preferred_h)
                        };
                        teoz_cursor = msg_tile_top + combined_h;
                        if teoz_frag_depth == 0 {
                            teoz_block_max_h = teoz_block_max_h.max(combined_h);
                            if let Some(bs) = teoz_block_start {
                                teoz_cursor = bs + teoz_block_max_h;
                            }
                        }
                        teoz_pending_cursor = Some(teoz_cursor);
                        if combined_h > last_msg_tile_height
                            && let Some(msg_line) = last_msg_line
                        {
                            let new_y = msg_tile_top + combined_h;
                            for ev_index in 0..activation_events.len() {
                                let ev_line = activation_events[ev_index].line;
                                if ev_line >= msg_line && ev_line < note_line {
                                    life_tile_ys[ev_index] = new_y;
                                }
                            }
                        }
                    }
                }
                for &fi in &open_fragments {
                    let frag = &mut fragments[fi];
                    frag.msg_min_x = Some(frag.msg_min_x.map_or(left, |v| v.min(left)));
                    frag.msg_max_x = Some(
                        frag.msg_max_x
                            .map_or(left + width + 5.0, |v| v.max(left + width + 5.0)),
                    );
                }
                last_ref_bottom = None;
                forced_next_y = None;
                continue;
            }
            let teoz_note_level = active_stacks[note.target].len() as f64 * 5.0;
            let left = if teoz {
                match note.position.as_str() {
                    "left" => target_center - teoz_note_level - width - 5.0,
                    "right" => target_center + teoz_note_level + 5.0,
                    _ => target_center - width / 2.0,
                }
            } else {
                match note.position.as_str() {
                    "left" => (lifeline - 4.5).floor() - width.trunc(),
                    "right" => (lifeline + 4.5).round(),
                    _ => target_center.round() - (width / 2.0).round(),
                }
            };
            let top = if teoz {
                teoz_cursor + 5.0
            } else {
                last_msg_y.unwrap_or(life_top) + 13.0 + self_extra
            };
            note_boxes[index] = (left, top, width);
            for &fi in &open_fragments {
                let frag = &mut fragments[fi];
                frag.msg_min_x = Some(frag.msg_min_x.map_or(left, |v| v.min(left)));
                frag.msg_max_x = Some(
                    frag.msg_max_x
                        .map_or(left + width + 5.0, |v| v.max(left + width + 5.0)),
                );
            }
            if teoz {
                let tile_top = top - 5.0;
                teoz_cursor = tile_top + note_preferred_h;
                teoz_pending_cursor = Some(teoz_cursor);
                last_note_bottom = None;
            } else {
                last_note_bottom = Some(top + height);
                content_bottom = content_bottom.max(top + note_preferred_h - 13.0);
            }
            last_ref_bottom = None;
            forced_next_y = None;
        } else if kind == 2 {
            let self_extra = if last_msg_self { 13.0 } else { 0.0 };
            let top = last_msg_y.unwrap_or(life_top) + 8.0 + self_extra;
            ref_tops[index] = top;
            let bottom = top + ref_height;
            last_ref_bottom = Some(bottom);
            last_note_bottom = None;
            forced_next_y = None;
            content_bottom = bottom;
        } else if kind == 3 {
            if teoz {
                let mut handled_parallel = false;
                if fragments[index].parallel {
                    if let Some(bs_y) = teoz_block_start {
                        let prev_effective = (teoz_block_max_h - 14.0).max(0.0);
                        let max_contact = teoz_msg_block_contact;
                        let frag_y = bs_y + max_contact;
                        fragments[index].top = frag_y;
                        open_fragments.push(index);
                        teoz_parallel_frag = Some((bs_y, prev_effective, 1, index));
                        teoz_frag_depth += 1;
                        teoz_cursor = frag_y + message_text_h + 12.0;
                        teoz_pending_cursor = Some(teoz_cursor);
                        forced_next_y = None;
                        handled_parallel = true;
                    }
                }
                if !handled_parallel {
                    teoz_cursor += 4.0;
                    fragments[index].top = teoz_cursor;
                    open_fragments.push(index);
                    teoz_frag_depth += 1;
                    if let Some((base_y, prev_h, depth, outer)) = teoz_parallel_frag {
                        teoz_parallel_frag = Some((base_y, prev_h, depth + 1, outer));
                    }
                    teoz_cursor += message_text_h + 12.0;
                    teoz_pending_cursor = Some(teoz_cursor);
                    forced_next_y = None;
                }
            } else {
                let base_y = forced_next_y.take().unwrap_or_else(|| {
                    sequence_default_next_y(
                        first_message,
                        life_top,
                        message_text_h,
                        last_msg_advance_y.or(last_msg_y),
                        last_msg_lines,
                        last_msg_self,
                        last_note_bottom,
                        last_ref_bottom,
                        note_extra,
                        last_msg_extra,
                    )
                });
                let frag_y = base_y - frag_y_backoff;
                let frag = &mut fragments[index];
                frag.top = frag_y;
                open_fragments.push(index);
                forced_next_y = Some(frag_y + frag_after_header);
            }
        } else if kind == 4 {
            let frag_index = index / 1000;
            let sep_index = index % 1000;
            if teoz {
                let sep_y = teoz_cursor;
                fragments[frag_index].separator_ys[sep_index] = sep_y;
                teoz_cursor += frag_line_h11 + 18.0;
                teoz_pending_cursor = Some(teoz_cursor);
                forced_next_y = None;
            } else {
                let base_y = forced_next_y.take().unwrap_or_else(|| {
                    sequence_default_next_y(
                        first_message,
                        life_top,
                        message_text_h,
                        last_msg_advance_y.or(last_msg_y),
                        last_msg_lines,
                        last_msg_self,
                        last_note_bottom,
                        last_ref_bottom,
                        note_extra,
                        last_msg_extra,
                    )
                });
                let sep_y = base_y - frag_sep_backoff;
                fragments[frag_index].separator_ys[sep_index] = sep_y;
                forced_next_y = Some(sep_y + frag_after_sep);
            }
        } else if kind == 5 {
            if teoz {
                let fi = open_fragments.pop().unwrap_or(index);
                let frag_bottom = teoz_cursor;
                let top = fragments[fi].top;
                fragments[fi].height = frag_bottom - top;
                let end_tile_y = frag_bottom + 10.0;
                teoz_cursor = end_tile_y + 4.0;
                teoz_frag_depth = teoz_frag_depth.saturating_sub(1);
                if let Some((base_y, prev_h, depth, outer)) = teoz_parallel_frag {
                    if depth > 1 {
                        teoz_parallel_frag = Some((base_y, prev_h, depth - 1, outer));
                    } else {
                        teoz_parallel_frag = None;
                        let this_effective = frag_bottom - base_y;
                        let max_h = prev_h.max(this_effective);
                        let end_y = base_y + max_h + 10.0;
                        let outer_frag = outer;
                        fragments[outer_frag].height = (base_y + max_h) - fragments[outer_frag].top;
                        teoz_cursor = end_y + 4.0;
                        teoz_block_start = Some(base_y);
                        teoz_block_max_h = max_h + 10.0;
                        teoz_block_from_fragment = true;
                    }
                } else if teoz_frag_depth == 0 {
                    teoz_block_start = Some(top);
                    teoz_block_max_h = fragments[fi].height + 14.0;
                    teoz_block_from_fragment = true;
                    teoz_frag_shift_block = Some((
                        top,
                        teoz_block_max_h,
                        fragments[fi].start_line,
                        fragments[fi].end_line,
                    ));
                }
                teoz_pending_cursor = Some(teoz_cursor);
                forced_next_y = None;
            } else {
                let base_y = forced_next_y.take().unwrap_or_else(|| {
                    sequence_default_next_y(
                        first_message,
                        life_top,
                        message_text_h,
                        last_msg_advance_y.or(last_msg_y),
                        if last_msg_self { 1 } else { last_msg_lines },
                        last_msg_self,
                        last_note_bottom,
                        last_ref_bottom,
                        note_extra,
                        last_msg_extra,
                    )
                });
                let end_y = base_y - frag_end_backoff;
                let fi = open_fragments.pop().unwrap_or(index);
                fragments[fi].height = end_y - fragments[fi].top;
                forced_next_y = Some(end_y + frag_after_end);
                content_bottom = end_y - 1.0;
            }
        } else if kind == 7 {
            if teoz {
                let tile_top = teoz_cursor;
                dividers[index].top = tile_top;
                dividers[index].height = 28.0;
                teoz_cursor = tile_top + 28.0;
                teoz_pending_cursor = Some(teoz_cursor);
                last_note_bottom = None;
                last_ref_bottom = None;
                forced_next_y = None;
                last_msg_y = None;
                last_msg_advance_y = None;
                last_msg_lines = 0;
                last_msg_self = false;
                last_msg_extra = 0.0;
                for state in le_msg_arrow.iter_mut() {
                    *state = None;
                }
                for state in le_seen_act.iter_mut() {
                    *state = false;
                }
                for state in le_seen_deact.iter_mut() {
                    *state = false;
                }
                content_bottom = content_bottom.max(teoz_cursor);
            }
        } else {
            let event = &activation_events[index];
            if teoz {
                life_tile_ys[index] = teoz_cursor;
            }
            if event.action == "create" {
                pending_create = Some(event.participant);
            } else if event.action == "destroy" {
                let inline_destroy = messages.iter().any(|m| m.line == event.line);
                let destroy_y = if teoz {
                    last_step_y
                } else if last_msg_self_participant == Some(event.participant) {
                    last_self_return_y
                        .take()
                        .unwrap_or(last_msg_y.unwrap_or(life_top))
                } else {
                    last_msg_y.unwrap_or(life_top)
                };
                let _ = inline_destroy;
                destroy_marks.push((event.participant, destroy_y));
                if teoz {
                    if let Some(stack) = active_stacks.get_mut(event.participant) {
                        while let Some((top, _y_addstep, level, color)) = stack.pop() {
                            activation_bars.push(SequenceActivationBar {
                                participant: event.participant,
                                y_start: top,
                                y_end: destroy_y,
                                level,
                                color,
                            });
                        }
                    }
                } else if let Some((top, _y_addstep, level, color)) =
                    active_stacks[event.participant].pop()
                {
                    let end = (destroy_y - 7.0).max(top + 13.0);
                    activation_bars.push(SequenceActivationBar {
                        participant: event.participant,
                        y_start: top,
                        y_end: end,
                        level,
                        color,
                    });
                }
                if !teoz {
                    forced_next_y = Some(destroy_y + message_text_h + 14.0);
                    last_msg_y = None;
                    last_msg_advance_y = None;
                    last_msg_lines = 0;
                    last_msg_self = false;
                    last_msg_self_participant = None;
                    last_msg_extra = 0.0;
                    last_note_bottom = None;
                    last_ref_bottom = None;
                }
            } else if event.action == "activate" {
                let is_inline = messages.iter().any(|m| m.line == event.line);
                let claimed = if teoz {
                    claims_activate[event.participant].take()
                } else {
                    None
                };
                if teoz {
                    let use_tile_y = le_seen_deact[event.participant]
                        || (le_msg_arrow[event.participant].is_none() && claimed.is_none());
                    let tile_y = teoz_cursor;
                    let top = if let Some(claim_y) = claimed {
                        claim_y
                    } else if is_inline {
                        if use_tile_y {
                            tile_y
                        } else {
                            last_step_y_self_end.unwrap_or(last_step_y)
                        }
                    } else if use_tile_y {
                        tile_y
                    } else if let Some(arrow_y) = le_msg_arrow[event.participant] {
                        arrow_y
                    } else {
                        tile_y
                    };
                    le_seen_act[event.participant] = true;
                    let y_addstep = last_msg_bottom_y;
                    let level = active_stacks[event.participant].len() + 1;
                    active_stacks[event.participant].push((
                        top,
                        y_addstep,
                        level,
                        event.color.clone(),
                    ));
                } else {
                    let top = if last_msg_self_participant == Some(event.participant) {
                        last_self_return_y
                            .take()
                            .unwrap_or(last_msg_y.unwrap_or(life_top))
                    } else if let Some(message_y) = last_msg_y {
                        if last_msg_self {
                            message_y + 8.0
                        } else {
                            message_y
                        }
                    } else {
                        life_top + 10.0
                    };
                    let level = active_stacks[event.participant].len() + 1;
                    active_stacks[event.participant].push((top, 0.0, level, event.color.clone()));
                }
            } else if event.action == "deactivate"
                && let Some((top, y_start_addstep, level, color)) =
                    active_stacks[event.participant].pop()
            {
                if teoz {
                    let deact_inline = messages.iter().any(|m| m.line == event.line);
                    let use_tile_y =
                        le_seen_act[event.participant] || le_msg_arrow[event.participant].is_none();
                    le_seen_deact[event.participant] = true;
                    let deact_tile_y = teoz_cursor;
                    let mut end = if use_tile_y {
                        deact_tile_y + 5.0
                    } else {
                        le_msg_arrow[event.participant].unwrap_or(last_step_y)
                    };
                    if (end - top).abs() < 0.001 {
                        if deact_inline {
                            let tile_y = deact_tile_y;
                            end = tile_y;
                            if (end - top).abs() < 0.001 {
                                end = top + 13.0;
                            } else {
                                end += 5.0;
                            }
                        } else if last_msg_bottom_y > top + 0.001 {
                            end = last_msg_bottom_y;
                            if (last_msg_bottom_y - y_start_addstep).abs() < 0.001 {
                                end += 5.0;
                            }
                        }
                    }
                    activation_bars.push(SequenceActivationBar {
                        participant: event.participant,
                        y_start: top,
                        y_end: end,
                        level,
                        color,
                    });
                } else {
                    let mut end = last_msg_y.unwrap_or(top);
                    if last_msg_self_participant == Some(event.participant)
                        && last_msg_self_deactivate
                    {
                        end += 1.0;
                    }
                    let inline_deactivate = messages.iter().any(|m| m.line == event.line);
                    let min_height = if inline_deactivate { 19.0 } else { 13.0 };
                    end = end.max(top + min_height);
                    activation_bars.push(SequenceActivationBar {
                        participant: event.participant,
                        y_start: top,
                        y_end: end,
                        level,
                        color,
                    });
                }
            } else if event.action == "deactivate" && teoz {
                le_seen_deact[event.participant] = true;
            }
        }
    }
    if teoz {
        activation_bars.clear();
        destroy_marks.clear();
        let mut inside_tile_parallel = vec![false; activation_events.len()];
        {
            let mut last_msg_seen = false;
            let mut inline_indices: Vec<usize> = Vec::new();
            for &(_, kind, index) in &events {
                match kind {
                    0 => {
                        if messages[index].parallel {
                            for &act_index in &inline_indices {
                                inside_tile_parallel[act_index] = true;
                            }
                        }
                        inline_indices.clear();
                        last_msg_seen = true;
                    }
                    6 => {
                        if last_msg_seen {
                            inline_indices.push(index);
                        }
                    }
                    _ => {
                        last_msg_seen = false;
                        inline_indices.clear();
                    }
                }
            }
        }
        let mut scope_msg_arrow: Vec<Option<f64>> = vec![None; count];
        let mut scope_seen_act = vec![false; count];
        let mut scope_seen_deact = vec![false; count];
        let mut post_claims: Vec<Option<f64>> = vec![None; count];
        let mut stacks: Vec<Vec<(f64, f64, usize, Option<String>)>> = vec![Vec::new(); count];
        let mut post_last_step_y = life_top + 8.0;
        let mut post_last_msg_bottom_y = life_top + 8.0;
        let mut post_last_self_end: Option<f64> = None;
        let mut new_bars: Vec<SequenceActivationBar> = Vec::new();
        let mut new_destroys: Vec<(usize, f64)> = Vec::new();
        for (event_pos, &(_, kind, index)) in events.iter().enumerate() {
            if kind == 0 {
                let message = &messages[index];
                let arrow_y = line_ys[index];
                post_last_step_y = arrow_y;
                post_last_msg_bottom_y = message_bottom_ys[index];
                post_last_self_end = message_self_end_ys[index];
                for slot in scope_msg_arrow.iter_mut() {
                    *slot = None;
                }
                for slot in scope_seen_act.iter_mut() {
                    *slot = false;
                }
                for slot in scope_seen_deact.iter_mut() {
                    *slot = false;
                }
                scope_msg_arrow[message.from] = Some(arrow_y);
                if message.from != message.to {
                    scope_msg_arrow[message.to] = Some(arrow_y);
                }
                for check_participant in [message.from, message.to] {
                    let mut found = false;
                    for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                        if future_kind == 0 {
                            break;
                        }
                        if future_kind == 6 {
                            let future = &activation_events[future_index];
                            if future.action == "activate"
                                && future.participant == check_participant
                                && future.line != message.line
                            {
                                found = true;
                                break;
                            }
                        }
                    }
                    if found {
                        post_claims[check_participant] = Some(post_last_step_y);
                    }
                }
            } else if kind == 1 {
                for slot in scope_msg_arrow.iter_mut() {
                    *slot = None;
                }
                for slot in scope_seen_act.iter_mut() {
                    *slot = false;
                }
                for slot in scope_seen_deact.iter_mut() {
                    *slot = false;
                }
            } else if kind == 6 {
                let event = &activation_events[index];
                let tile_y = life_tile_ys[index];
                let inline = messages.iter().any(|m| m.line == event.line);
                if event.action == "activate" {
                    let claimed = post_claims[event.participant].take();
                    let msg_arrow = scope_msg_arrow[event.participant];
                    let use_tile_y = scope_seen_deact[event.participant]
                        || (msg_arrow.is_none() && claimed.is_none());
                    let top = if let Some(claim_y) = claimed {
                        claim_y
                    } else if inline {
                        if use_tile_y {
                            tile_y
                        } else {
                            post_last_self_end.unwrap_or(post_last_step_y)
                        }
                    } else if use_tile_y {
                        tile_y
                    } else if let Some(arrow_y) = msg_arrow {
                        arrow_y
                    } else {
                        tile_y
                    };
                    scope_seen_act[event.participant] = true;
                    let y_addstep = if inside_tile_parallel[index] {
                        post_last_step_y
                    } else {
                        post_last_msg_bottom_y
                    };
                    let level = stacks[event.participant].len() + 1;
                    stacks[event.participant].push((top, y_addstep, level, event.color.clone()));
                } else if event.action == "deactivate" {
                    let msg_arrow = scope_msg_arrow[event.participant];
                    let use_tile_y = scope_seen_act[event.participant] || msg_arrow.is_none();
                    scope_seen_deact[event.participant] = true;
                    if let Some((top, y_addstep, level, color)) = stacks[event.participant].pop() {
                        let mut end = if use_tile_y {
                            tile_y + 5.0
                        } else {
                            msg_arrow.unwrap_or(post_last_step_y)
                        };
                        if (end - top).abs() < 0.001 {
                            if inline {
                                end = tile_y;
                                if (end - top).abs() < 0.001 {
                                    end = top + 13.0;
                                } else {
                                    end += 5.0;
                                }
                            } else if post_last_msg_bottom_y > top + 0.001 {
                                end = post_last_msg_bottom_y;
                                if (post_last_msg_bottom_y - y_addstep).abs() < 0.001 {
                                    end += 5.0;
                                }
                            }
                        }
                        new_bars.push(SequenceActivationBar {
                            participant: event.participant,
                            y_start: top,
                            y_end: end,
                            level,
                            color,
                        });
                    }
                } else if event.action == "destroy" {
                    let ty = post_last_step_y;
                    new_destroys.push((event.participant, ty));
                    if let Some(stack) = stacks.get_mut(event.participant) {
                        while let Some((top, _y_addstep, level, color)) = stack.pop() {
                            new_bars.push(SequenceActivationBar {
                                participant: event.participant,
                                y_start: top,
                                y_end: ty,
                                level,
                                color,
                            });
                        }
                    }
                }
            }
        }
        let open_end_base = content_bottom + 18.0;
        for (participant, stack) in stacks.iter_mut().enumerate() {
            for (top, _y_addstep, level, color) in stack.iter() {
                let y_end = (*top + 18.0).max(open_end_base).max(*top);
                new_bars.push(SequenceActivationBar {
                    participant,
                    y_start: *top,
                    y_end,
                    level: *level,
                    color: color.clone(),
                });
            }
        }
        activation_bars = new_bars;
        destroy_marks = new_destroys;
        activation_bars.sort_by(|a, b| {
            a.participant
                .cmp(&b.participant)
                .then(a.level.cmp(&b.level))
                .then(
                    a.y_start
                        .partial_cmp(&b.y_start)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
    } else {
        for (participant, stack) in active_stacks.iter_mut().enumerate() {
            for (top, _y_addstep, level, color) in stack.iter() {
                let open_end = content_bottom + 9.0;
                activation_bars.push(SequenceActivationBar {
                    participant,
                    y_start: *top,
                    y_end: open_end.max(*top),
                    level: *level,
                    color: color.clone(),
                });
            }
            stack.clear();
        }
    }
    let fragment_depths: Vec<usize> = fragments
        .iter()
        .map(|fragment| {
            let mut depth = 0usize;
            let mut parent = fragment.parent.as_deref();
            while let Some(parent_id) = parent {
                depth += 1;
                parent = fragments
                    .iter()
                    .find(|candidate| candidate.id == parent_id)
                    .and_then(|candidate| candidate.parent.as_deref());
            }
            depth
        })
        .collect();
    let max_fragment_depth = fragment_depths.iter().copied().max().unwrap_or(0) + 1;
    if teoz {
        let mut frag_index_by_id: BTreeMap<&str, usize> = BTreeMap::new();
        for (index, fragment) in fragments.iter().enumerate() {
            frag_index_by_id.insert(fragment.id.as_str(), index);
        }
        let mut child_fragments: Vec<Vec<usize>> = vec![Vec::new(); fragments.len()];
        for (index, fragment) in fragments.iter().enumerate() {
            if let Some(parent_idx) = fragment
                .parent
                .as_deref()
                .and_then(|parent| frag_index_by_id.get(parent))
                .copied()
            {
                child_fragments[parent_idx].push(index);
            }
        }
        let mut direct_messages: Vec<Vec<usize>> = vec![Vec::new(); fragments.len()];
        for (mi, message) in messages.iter().enumerate() {
            let mut best: Option<usize> = None;
            let mut best_span = i64::MAX;
            for (fi, fragment) in fragments.iter().enumerate() {
                if fragment.start_line < message.line && message.line < fragment.end_line {
                    let span = fragment.end_line - fragment.start_line;
                    if span < best_span {
                        best_span = span;
                        best = Some(fi);
                    }
                }
            }
            if let Some(fi) = best {
                direct_messages[fi].push(mi);
            }
        }
        let mut direct_notes: Vec<Vec<usize>> = vec![Vec::new(); fragments.len()];
        for (ni, note) in notes.iter().enumerate() {
            let mut best: Option<usize> = None;
            let mut best_span = i64::MAX;
            for (fi, fragment) in fragments.iter().enumerate() {
                if fragment.start_line < note.line && note.line < fragment.end_line {
                    let span = fragment.end_line - fragment.start_line;
                    if span < best_span {
                        best_span = span;
                        best = Some(fi);
                    }
                }
            }
            if let Some(fi) = best {
                direct_notes[fi].push(ni);
            }
        }
        let mut life_event_levels = vec![0usize; count];
        let mut life_events: Vec<(i64, usize, usize)> = Vec::new();
        for event in &activation_events {
            match event.action.as_str() {
                "activate" => {
                    life_event_levels[event.participant] += 1;
                    life_events.push((
                        event.line,
                        event.participant,
                        life_event_levels[event.participant],
                    ));
                }
                "deactivate" | "destroy" => {
                    life_event_levels[event.participant] =
                        life_event_levels[event.participant].saturating_sub(1);
                    life_events.push((
                        event.line,
                        event.participant,
                        life_event_levels[event.participant],
                    ));
                }
                _ => {}
            }
        }
        let mut extents = vec![(0.0, 0.0); fragments.len()];
        for index in 0..fragments.len() {
            extents[index] = teoz_fragment_extent(
                index,
                &fragments,
                &child_fragments,
                &direct_messages,
                &direct_notes,
                &life_events,
                &messages,
                &notes,
                &centers,
                metrics,
                &font_family,
                message_font_size,
                shadow_delta,
            );
        }
        for (index, fragment) in fragments.iter_mut().enumerate() {
            let (fmin, fmax) = extents[index];
            let header_w =
                teoz_fragment_header_width(metrics, fragment, &font_family, message_font_size);
            let effective_max = fmax.max(fmin + header_w + 16.0);
            fragment.left = fmin;
            fragment.width = effective_max - fmin;
        }
    } else {
        for (index, fragment) in fragments.iter_mut().enumerate() {
            let pad = 10.0 * (max_fragment_depth.saturating_sub(fragment_depths[index])) as f64;
            let (lo, hi) = match (fragment.min_participant, fragment.max_participant) {
                (Some(lo), Some(hi)) => (lo, hi),
                _ => (0, participants.len().saturating_sub(1)),
            };
            let mut left = centers[lo] - participants[lo].width / 2.0 - pad;
            let mut right = centers[hi] + participants[hi].width / 2.0 + pad;
            if let Some(min_x) = fragment.msg_min_x {
                left = left.min(min_x - 5.0);
            }
            if let Some(max_x) = fragment.msg_max_x {
                right = right.max(max_x + 5.0);
            }
            let label_min_w = if fragment.kind == "group" {
                let tab_text = if fragment.guard.is_empty() {
                    fragment.kind.clone()
                } else {
                    fragment.guard.clone()
                };
                text_width(metrics, &tab_text, "SansSerif", 13.0, true, false) + 50.0
            } else {
                let kind_w = text_width(metrics, &fragment.kind, "SansSerif", 13.0, true, false);
                let mut min_w = kind_w + 50.0;
                if !fragment.guard.is_empty() {
                    let guard_text = format!("[{}]", fragment.guard);
                    let guard_w = text_width(metrics, &guard_text, "SansSerif", 11.0, true, false);
                    min_w = min_w.max(kind_w + 45.0 + 15.0 + guard_w + 5.0);
                }
                min_w
            };
            fragment.left = left;
            fragment.width = (right - left).max(label_min_w);
        }
    }
    let fragment_first_msg: Vec<Option<usize>> = if teoz {
        fragments
            .iter()
            .map(|fragment| {
                messages.iter().position(|message| {
                    fragment.start_line < message.line && message.line < fragment.end_line
                })
            })
            .collect()
    } else {
        vec![None; fragments.len()]
    };
    let mut drawn_fragments = vec![false; fragments.len()];
    let footer_top = if teoz {
        (teoz_cursor + 10.0).max(if messages.is_empty() {
            0.0
        } else {
            content_bottom + 18.0
        })
    } else if messages.is_empty() {
        life_top + 19.0
    } else {
        content_bottom + 17.0
    };
    let mut max_right = 0.0f64;
    for (index, participant) in participants.iter().enumerate() {
        match participant.kind.as_str() {
            "actor" | "boundary" | "control" | "entity" | "database" | "queue" => {}
            _ => max_right = max_right.max(centers[index] + participant.width / 2.0),
        }
    }
    for message in &messages {
        if message.from == message.to && message.gate.is_none() {
            if message.leftward {
                max_right = max_right.max(centers[message.from]);
            } else {
                max_right = max_right.max(centers[message.from] + 43.0);
            }
        }
    }
    for reference in &refs {
        let hi = reference.targets.iter().copied().max().unwrap_or(0);
        max_right = max_right.max(centers[hi] + participants[hi].width / 2.0 + 3.0);
    }
    for fragment in &fragments {
        let separator_extra = if fragment.separators.is_empty() {
            0.0
        } else {
            1.0
        };
        max_right = max_right.max(fragment.left + fragment.width + separator_extra);
    }
    let min_note_left = note_boxes
        .iter()
        .enumerate()
        .map(|(index, (left, _, _))| {
            let note = &notes[index];
            if note.self_message && note.position != "right" {
                let text_w = note
                    .lines
                    .iter()
                    .map(|line| text_width(metrics, line, "SansSerif", 13.0, false, false))
                    .fold(0.0f64, f64::max);
                let center = centers[note.target];
                let raw_left = if teoz {
                    let layout_width = text_w + 31.0 + layout_delta_shadow;
                    if note.self_leftward {
                        center - layout_width - note.self_preferred - note.self_live_adj
                    } else {
                        center - layout_width
                    }
                } else {
                    let layout_width = (text_w + 21.0).trunc() + 10.0;
                    if note.self_leftward {
                        center - layout_width - note.self_preferred + 5.0
                    } else {
                        center - layout_width + 5.0
                    }
                };
                raw_left.min(*left)
            } else if teoz && note.position != "right" {
                *left - 5.0
            } else {
                *left
            }
        })
        .fold(f64::INFINITY, f64::min);
    let min_fragment_left = fragments
        .iter()
        .map(|fragment| fragment.left)
        .fold(f64::INFINITY, f64::min);
    let min_self_left = messages
        .iter()
        .enumerate()
        .filter(|(_, message)| message.from == message.to && message.leftward)
        .map(|(index, message)| {
            let preferred = sequence_self_preferred_width(
                metrics,
                &message.lines,
                &font_family,
                message_font_size,
            );
            message_from_x[index] - preferred
        })
        .fold(f64::INFINITY, f64::min);
    let mut x_shift = 0.0f64;
    if min_note_left.is_finite() {
        x_shift = x_shift.max(5.0 - min_note_left);
    }
    if min_fragment_left.is_finite() {
        let fragment_margin = if teoz { 8.0 } else { 10.0 };
        x_shift = x_shift.max(fragment_margin - min_fragment_left);
    }
    if min_self_left.is_finite() {
        x_shift = x_shift.max(5.0 - min_self_left);
    }
    let mut path_right = 0.0f64;
    let mut path_bottom = 0.0f64;
    for (index, participant) in participants.iter().enumerate() {
        let center = centers[index];
        let max_line_w = participant
            .lines
            .iter()
            .map(|line| {
                text_width(
                    metrics,
                    line,
                    &participant_font_family,
                    participant_font_size,
                    false,
                    false,
                )
            })
            .fold(0.0_f64, f64::max);
        let text_raw_right = center + max_line_w / 2.0 - 2.0;
        match participant.kind.as_str() {
            "actor" => {
                path_right = path_right.max(center + 14.0).max(text_raw_right);
                path_bottom = path_bottom.max(footer_top + participant_text_h + 59.5);
            }
            "boundary" => {
                path_right = path_right.max(center + 20.5).max(text_raw_right);
            }
            "control" | "entity" => {
                path_right = path_right.max(center + 16.0).max(text_raw_right);
            }
            "database" => {
                path_right = path_right.max(center + 19.0).max(text_raw_right);
                path_bottom = path_bottom.max(footer_top + participant_text_h + 47.0);
            }
            "queue" => {
                path_right = path_right.max(center + participant.width / 2.0 + 1.0);
                path_bottom = path_bottom.max(footer_top + participant_text_h + 11.0);
            }
            _ => {}
        }
    }
    max_right = max_right.max(path_right);
    let max_right = max_right + 2.0 * shadow_delta;
    let footer_bottom = if hide_footbox {
        path_bottom.max(if teoz {
            footer_top
        } else {
            footer_top + head_h
        })
    } else {
        (footer_top + head_h).max(path_bottom)
    };
    let footer_bottom = if hide_footbox && teoz {
        footer_bottom + 1.0
    } else {
        footer_bottom
    };
    let mut note_right = 0.0f64;
    let mut note_extent_right = 0.0f64;
    for (index, (left, _, width)) in note_boxes.iter().enumerate() {
        let note = &notes[index];
        if teoz && note.position == "left" {
            continue;
        }
        let drawn_width = width.trunc();
        note_right = note_right.max(left + drawn_width);
        let extent_width = if teoz { width + 5.0 + shadow_delta } else { *width };
        note_extent_right = note_extent_right.max(left + extent_width);
    }
    let note_margin = (if teoz { 6.0f64 } else { 7.0f64 }).max(2.0 * shadow_delta);
    let mut body_width_raw = (max_right + x_shift + 5.0)
        .max(note_right + x_shift + note_margin);
    let mut canvas_w = body_width_raw.ceil().max(10.0);
    let divider_right = max_right.max(note_extent_right) + x_shift;
    if teoz && !dividers.is_empty() {
        let divider_canvas = (divider_right + 7.0).floor().max(10.0);
        if divider_canvas > canvas_w {
            canvas_w = divider_canvas;
            body_width_raw = body_width_raw.max(divider_canvas - 1.0);
        }
    }
    let body_height_raw = footer_bottom + 2.0 * shadow_delta + 5.0;
    let canvas_h = body_height_raw.ceil().max(10.0);
    for center in centers.iter_mut() {
        *center += x_shift;
    }
    for value in message_from_x.iter_mut() {
        *value += x_shift;
    }
    for value in message_to_x.iter_mut() {
        *value += x_shift;
    }
    for value in self_from
        .iter_mut()
        .chain(self_to.iter_mut())
        .chain(self_return.iter_mut())
        .flatten()
    {
        *value += x_shift;
    }
    for (left, _, _) in note_boxes.iter_mut() {
        *left += x_shift;
    }
    for fragment in &mut fragments {
        fragment.left += x_shift;
    }
    for (index, note) in notes.iter().enumerate() {
        if !note.self_message {
            continue;
        }
        let target_center = centers[note.target];
        let text_w = note
            .lines
            .iter()
            .map(|line| text_width(metrics, line, "SansSerif", 13.0, false, false))
            .fold(0.0f64, f64::max);
        let layout_width = text_w + 31.0 + layout_delta_shadow;
        let active_shift = max_activation_levels[note.target] as f64 * 5.0;
        let new_left = if note.position == "right" {
            if teoz {
                target_center
                    + active_shift
                    + if note.self_leftward {
                        0.0
                    } else {
                        note.self_preferred
                    }
                    + 5.0
            } else if note.self_leftward {
                target_center.trunc() + 5.0
            } else {
                target_center.trunc() + note.self_preferred + 5.0
            }
        } else if teoz {
            let base = target_center - layout_width;
            let starting_x = if note.self_leftward {
                base - note.self_preferred - note.self_live_adj
            } else {
                base
            };
            starting_x + 5.0
        } else {
            let base = (target_center - layout_width).trunc();
            let starting_x = if note.self_leftward {
                base - note.self_preferred
            } else {
                base
            };
            starting_x + 5.0
        };
        note_boxes[index].0 = new_left;
        let starting_x = new_left - 5.0;
        let note_top = note_boxes[index].1;
        for fragment in &mut fragments {
            if fragment.top <= note_top && note_top <= fragment.top + fragment.height {
                let (min_x, max_x) = if note.position == "right" {
                    let min_x = if note.self_leftward {
                        (target_center - note.self_preferred).min(starting_x)
                    } else {
                        starting_x
                    };
                    (min_x, target_center + layout_width + 5.0)
                } else {
                    (starting_x, starting_x + layout_width + note.self_preferred)
                };
                let frag_min = min_x - 5.0;
                let frag_max = max_x + 5.0;
                if frag_min < fragment.left {
                    let expand = fragment.left - frag_min;
                    fragment.left = frag_min;
                    fragment.width += expand;
                }
                let frag_right = fragment.left + fragment.width;
                if frag_max > frag_right {
                    fragment.width = frag_max - fragment.left;
                }
            }
        }
    }

    if !teoz {
        for (index, bar) in activation_bars.iter().enumerate() {
            let x = centers[bar.participant] - 5.0 + (bar.level.saturating_sub(1)) as f64 * 5.0;
            let fill = bar
                .color
                .as_deref()
                .map(|color| {
                    crate::dialect::style::resolve_plantuml_color_token(
                        color,
                        &activation_background,
                    )
                })
                .unwrap_or_else(|| activation_background.clone());
            rounded_rect(
                builder,
                format!("sequence-activation:{index}"),
                x,
                bar.y_start,
                10.0,
                (bar.y_end - bar.y_start).max(0.0),
                0.0,
                0.0,
                &fill,
                &activation_line_color,
                1.0,
            );
            sequence_apply_delta_shadow(builder, shadow_delta);
        }
    }

    if !teoz {
        for (index, fragment) in fragments.iter().enumerate() {
            let mut frame = BTreeMap::new();
            frame.insert("shape".to_string(), Attr::str("rect"));
            frame.insert("x".to_string(), Attr::float(fragment.left));
            frame.insert("y".to_string(), Attr::float(fragment.top));
            frame.insert("width".to_string(), Attr::float(fragment.width));
            frame.insert("height".to_string(), Attr::float(fragment.height));
            builder.shape_geometry_styled(
                format!("sequence-fragment-bg:{index}"),
                frame,
                "none",
                PLANTUML_PROFILE_BLACK,
                1.5,
                &[],
            );
        }
    }
    for (index, fragment) in fragments.iter().enumerate() {
        if let Some(color) = fragment.color.as_deref() {
            let fill =
                crate::dialect::style::resolve_plantuml_color_token(color, PLANTUML_PROFILE_GROUP);
            let mut bg = BTreeMap::new();
            bg.insert("shape".to_string(), Attr::str("rect"));
            bg.insert("x".to_string(), Attr::float(fragment.left));
            bg.insert("y".to_string(), Attr::float(fragment.top));
            bg.insert("width".to_string(), Attr::float(fragment.width));
            bg.insert("height".to_string(), Attr::float(fragment.height));
            builder.shape_geometry_styled(
                format!("sequence-fragment-color:{index}"),
                bg,
                &fill,
                &fill,
                1.0,
                &[],
            );
        }
    }
    for (index, participant) in participants.iter().enumerate() {
        let left = centers[index] - participant.width / 2.0;
        let life_x = if teoz {
            centers[index]
        } else {
            left + (participant.width / 2.0).floor()
        };
        let life_start = created_at[index].map_or(life_top, |(_, start)| start);
        let mut geometry = BTreeMap::new();
        geometry.insert("shape".to_string(), Attr::str("line"));
        geometry.insert(
            "points".to_string(),
            points_attr(&[
                (life_x, life_start),
                (life_x, if teoz { footer_top } else { footer_top + 1.0 }),
            ]),
        );
        builder.shape_geometry_styled(
            format!("sequence-lifeline:{index}"),
            geometry,
            "none",
            &lifeline_color,
            line_thickness,
            &[("dash", "5,5")],
        );
    }
    if teoz {
        for (index, bar) in activation_bars.iter().enumerate() {
            let x = centers[bar.participant] - 5.0 + (bar.level.saturating_sub(1)) as f64 * 5.0;
            let fill = bar
                .color
                .as_deref()
                .map(|color| {
                    crate::dialect::style::resolve_plantuml_color_token(
                        color,
                        &activation_background,
                    )
                })
                .unwrap_or_else(|| activation_background.clone());
            rounded_rect(
                builder,
                format!("sequence-activation-front:{index}"),
                x,
                bar.y_start,
                10.0,
                (bar.y_end - bar.y_start).max(0.0),
                0.0,
                0.0,
                &fill,
                &activation_line_color,
                1.0,
            );
            sequence_apply_delta_shadow(builder, shadow_delta);
        }
    }
    for (index, participant) in participants.iter().enumerate() {
        let head_y = created_at[index]
            .map(|(head_y, _)| head_y)
            .unwrap_or(head_top + (head_h - participant.height));
        for (suffix, top, is_head) in [("head", head_y, true), ("tail", footer_top, false)] {
            if suffix == "tail" && hide_footbox {
                continue;
            }
            draw_sequence_participant_at(
                builder,
                suffix,
                index,
                centers[index],
                participant,
                top,
                is_head || teoz,
                metrics,
                &participant_font_family,
                &participant_svg_font_family,
                participant_font_size,
                participant_ascent,
                participant_text_h,
                &participant_font_color,
                participant_font_italic,
                participant_line_color.as_str(),
                line_thickness,
                participant_line_thickness,
                participant_rounded,
                shadow_delta,
            );
        }
    }
    for (index, note) in notes.iter().enumerate() {
        let (left, top, layout_width) = note_boxes[index];
        let width = layout_width.trunc();
        let right = left + width;
        let bottom = top + note_heights[index];
        let mut body = BTreeMap::new();
        body.insert("shape".to_string(), Attr::str("polygon"));
        body.insert(
            "points".to_string(),
            points_attr(&[
                (left, top),
                (left, bottom),
                (right, bottom),
                (right, top + 10.0),
                (right - 10.0, top),
            ]),
        );
        let note_fill = note
            .color
            .as_deref()
            .map(|color| {
                crate::dialect::style::resolve_plantuml_color_token(color, &note_background)
            })
            .unwrap_or_else(|| note_background.clone());
        builder.shape_geometry_styled(
            format!("sequence-note:{index}"),
            body,
            &note_fill,
            &note_line_color,
            note_line_thickness,
            &[],
        );
        sequence_apply_delta_shadow(builder, shadow_delta);
        let mut fold = BTreeMap::new();
        fold.insert("shape".to_string(), Attr::str("polygon"));
        fold.insert(
            "points".to_string(),
            points_attr(&[
                (right - 10.0, top),
                (right - 10.0, top + 10.0),
                (right, top + 10.0),
            ]),
        );
        builder.shape_geometry_styled(
            format!("sequence-note-fold:{index}"),
            fold,
            &note_fill,
            &note_line_color,
            note_line_thickness,
            &[],
        );
        let rich = note_texts[index].lines().any(|line| {
            sequence_line_has_creole(line)
                || line.trim().starts_with('|')
                || line.trim().starts_with("* ")
                || is_note_block_separator(line.trim())
                || line.contains("<&")
                || line.contains("<img")
                || line.contains("<$")
        });
        if rich {
            render_sequence_note_content(
                builder,
                index,
                &note_texts[index],
                left,
                top,
                layout_width,
                PLANTUML_PROFILE_INK,
                metrics,
                &svg_font_family,
            );
        } else {
            for (line_index, line) in note.lines.iter().enumerate() {
                let _ = builder.text_styled(
                    format!("sequence-note-label:{index}:{line_index}"),
                    left + 6.0,
                    top + 17.0669 + line_index as f64 * note_line_h,
                    std::slice::from_ref(line),
                    "start",
                    13.0,
                    PLANTUML_PROFILE_BLACK,
                    Some("sans-serif"),
                    false,
                );
            }
        }
    }
    for (index, reference) in refs.iter().enumerate() {
        let lo = reference.targets.iter().copied().min().unwrap_or(0);
        let hi = reference.targets.iter().copied().max().unwrap_or(0);
        let left = centers[lo] - participants[lo].width / 2.0 - 3.0;
        let right = centers[hi] + participants[hi].width / 2.0 + 3.0;
        let width = right - left;
        let top = ref_tops[index];
        let mut frame = BTreeMap::new();
        frame.insert("shape".to_string(), Attr::str("rect"));
        frame.insert("x".to_string(), Attr::float(left));
        frame.insert("y".to_string(), Attr::float(top));
        frame.insert("width".to_string(), Attr::float(width));
        frame.insert("height".to_string(), Attr::float(ref_height));
        builder.shape_geometry_styled(
            format!("sequence-ref:{index}"),
            frame,
            "none",
            PLANTUML_PROFILE_BLACK,
            1.5,
            &[],
        );
        let ref_text_w = text_width(metrics, "ref", "SansSerif", 13.0, true, false);
        let tab_right = left + 15.0 + ref_text_w.floor() + 30.0;
        let tab_bottom = top + 17.0;
        let notch = 10.0;
        let mut d = String::new();
        d.push_str(&format!("M{} {} ", fmt4(left), fmt4(top)));
        d.push_str(&format!("L{} {} ", fmt4(tab_right), fmt4(top)));
        d.push_str(&format!(
            "L{} {} ",
            fmt4(tab_right),
            fmt4(tab_bottom - notch)
        ));
        d.push_str(&format!(
            "L{} {} ",
            fmt4(tab_right - notch),
            fmt4(tab_bottom)
        ));
        d.push_str(&format!("L{} {} ", fmt4(left), fmt4(tab_bottom)));
        d.push_str(&format!("L{} {}", fmt4(left), fmt4(top)));
        let mut tab = BTreeMap::new();
        tab.insert("shape".to_string(), Attr::str("path"));
        tab.insert("d".to_string(), Attr::str(d));
        builder.shape_geometry_styled(
            format!("sequence-ref-tab:{index}"),
            tab,
            PLANTUML_PROFILE_GROUP,
            PLANTUML_PROFILE_BLACK,
            2.0,
            &[],
        );
        let _ = builder.text_styled(
            format!("sequence-ref-kind:{index}"),
            left + 13.0,
            top + 14.0669,
            &["ref".to_string()],
            "start",
            13.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            true,
        );
        let label_w = text_width(metrics, &reference.text, "SansSerif", 12.0, false, false);
        let label_x = left + width / 2.0 - label_w / 2.0;
        let body_top = top + 17.0;
        let body_height = ref_height - 17.0;
        let top_margin = ((body_height - ref_line_height) / 2.0).floor();
        let label_y = body_top + top_margin + ref_ascent;
        let _ = builder.text_styled(
            format!("sequence-ref-label:{index}"),
            label_x,
            label_y,
            std::slice::from_ref(&reference.text),
            "start",
            12.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }
    if !teoz {
        for (index, bar) in activation_bars.iter().enumerate() {
            let x = centers[bar.participant] - 5.0 + (bar.level.saturating_sub(1)) as f64 * 5.0;
            rounded_rect(
                builder,
                format!("sequence-activation-front:{index}"),
                x,
                bar.y_start,
                10.0,
                (bar.y_end - bar.y_start).max(0.0),
                0.0,
                0.0,
                &activation_background,
                &activation_line_color,
                1.0,
            );
            sequence_apply_delta_shadow(builder, shadow_delta);
        }
    }
    if !teoz {
        for (index, fragment) in fragments.iter().enumerate() {
            draw_sequence_fragment(builder, index, fragment, metrics, message_text_h, teoz);
        }
    }
    if teoz {
        draw_sequence_destroy_marks(builder, &centers, &destroy_marks);
    }
    for (index, message) in messages.iter().enumerate() {
        if teoz {
            for (fi, fragment) in fragments.iter().enumerate() {
                if fragment_first_msg[fi] == Some(index) {
                    draw_sequence_fragment(builder, fi, fragment, metrics, message_text_h, teoz);
                    drawn_fragments[fi] = true;
                }
            }
        }
        if message.hidden {
            continue;
        }
        let arrow_color = message
            .color
            .as_deref()
            .map(|color| crate::dialect::style::resolve_plantuml_color_token(color, &arrow_color))
            .unwrap_or_else(|| arrow_color.clone());
        let y = line_ys[index];
        let from_x = message_from_x[index];
        let to_x = message_to_x[index];
        let self_message = message.from == message.to && message.gate.is_none();
        let label_x;
        if self_message {
            let center = self_from[index].unwrap_or(from_x);
            let far = self_to[index].unwrap_or(to_x);
            let ret = self_return[index].unwrap_or(center);
            let y0 = y;
            let loop_height = 13.0;
            let is_left = self_leftward_flags[index];
            let level = if teoz {
                message_active_levels[index].0
            } else {
                0
            };
            let level_f = level as f64;
            let dx = self_delta_x1[index];
            let left_level_shift = if is_left && level > 1 {
                (level - 1) as f64 * 5.0
            } else {
                0.0
            };
            let from_x_decor = center + left_level_shift;
            if message.circle_from {
                sequence_ellipse_shape(
                    builder,
                    format!("sequence-message-circle-from:{index}"),
                    from_x_decor - 0.5,
                    y0 - 0.75,
                    4.0,
                    4.0,
                    PLANTUML_PROFILE_BLACK,
                    &arrow_color,
                    1.5,
                );
            }
            if message.circle_to {
                sequence_ellipse_shape(
                    builder,
                    format!("sequence-message-circle-to:{index}"),
                    from_x_decor - 0.5,
                    y0 + loop_height - 0.75,
                    4.0,
                    4.0,
                    PLANTUML_PROFILE_BLACK,
                    &arrow_color,
                    1.5,
                );
            }
            let cross_from_offset = if message.cross_from {
                if is_left {
                    6.0 + if level > 0 { level_f * 5.0 } else { 6.0 }
                } else {
                    12.0
                }
            } else {
                0.0
            };
            let cross_to_offset = if message.cross_to {
                if is_left {
                    6.0 + if level > 0 { level_f * 5.0 } else { 6.0 }
                } else {
                    12.0
                }
            } else {
                0.0
            };
            let circle_from_line_offset = if message.circle_from {
                if message.bidirectional { 5.5 } else { 4.0 }
            } else {
                0.0
            };
            let circle_to_line_offset = if message.circle_to { 5.5 } else { 0.0 };
            let (x1_adj, x2_adj) = if is_left {
                let delta_size = 5.0;
                let extra = level_f * delta_size;
                if dx < 0.0 {
                    let x2a = if level > 0 { -extra } else { delta_size };
                    (0.0, x2a)
                } else if dx > 0.0 {
                    let x1a = if level > 1 { delta_size - extra } else { 0.0 };
                    let x2a = if level == 1 { -delta_size } else { 0.0 };
                    (x1a, x2a)
                } else if level > 1 {
                    let shift = -(extra - delta_size);
                    (shift, shift)
                } else {
                    (0.0, 0.0)
                }
            } else {
                (0.0, 0.0)
            };
            let (line1_x1, line1_x2) = if is_left {
                let circle_from_outgoing_shift = if message.circle_from { 4.0 } else { 0.0 };
                (
                    far,
                    center - 1.0 - x1_adj - circle_from_outgoing_shift - cross_from_offset,
                )
            } else {
                let base = if message.bidirectional {
                    if message.circle_from {
                        ret + circle_to_line_offset
                    } else {
                        center
                    }
                } else {
                    center + circle_from_line_offset
                };
                (base + cross_from_offset, far)
            };
            sequence_line_shape(
                builder,
                format!("sequence-message-top:{index}"),
                line1_x1,
                y0,
                line1_x2,
                y0,
                &arrow_color,
                arrow_thickness,
                message.dashed,
            );
            sequence_line_shape(
                builder,
                format!("sequence-message-side:{index}"),
                far,
                y0,
                far,
                y0 + loop_height,
                &arrow_color,
                arrow_thickness,
                message.dashed,
            );
            let (line3_x1, line3_x2) = if is_left {
                let extraline = if message.arrow_head == SequenceArrowHead::Filled
                    && !message.arrow_head.has_open_head()
                    && !message.cross_to
                {
                    1.0
                } else {
                    0.0
                };
                (
                    far,
                    ret - x2_adj - extraline - cross_to_offset - circle_to_line_offset,
                )
            } else {
                let base_x1 = if message.cross_to {
                    ret + cross_to_offset
                } else {
                    let extraline = if message.arrow_head.has_open_head() {
                        1.0
                    } else {
                        0.0
                    };
                    ret - extraline + circle_to_line_offset
                };
                (base_x1, far)
            };
            sequence_line_shape(
                builder,
                format!("sequence-message-return:{index}"),
                line3_x1,
                y0 + loop_height,
                line3_x2,
                y0 + loop_height,
                &arrow_color,
                arrow_thickness,
                message.dashed,
            );
            if message.cross_from {
                let x0 = if is_left {
                    line1_x2 - 3.0
                } else {
                    center + 6.0
                };
                sequence_line_shape(
                    builder,
                    format!("sequence-message-cross-from:{index}:a"),
                    x0,
                    y0 - 5.0,
                    x0 + 10.0,
                    y0 + 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
                sequence_line_shape(
                    builder,
                    format!("sequence-message-cross-from:{index}:b"),
                    x0,
                    y0 + 5.0,
                    x0 + 10.0,
                    y0 - 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
            }
            if message.bidirectional && !message.cross_from {
                if is_left {
                    let tip = center - 1.0;
                    let arm = tip - 10.0;
                    let inner = tip - 6.0;
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head-from:{index}"),
                        &[(arm, y0 - 4.0), (tip, y0), (arm, y0 + 4.0), (inner, y0)],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                } else {
                    let tip = if message.circle_from {
                        ret + circle_to_line_offset
                    } else {
                        center
                    };
                    let arm = tip + 10.0;
                    let inner = tip + 6.0;
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head-from:{index}"),
                        &[(arm, y0 - 4.0), (tip, y0), (arm, y0 + 4.0), (inner, y0)],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                }
            }
            let ret_y = y0 + loop_height;
            if message.cross_to {
                let x0 = if is_left {
                    line3_x2 - 3.0
                } else {
                    center + 6.0
                };
                sequence_line_shape(
                    builder,
                    format!("sequence-message-cross-to:{index}:a"),
                    x0,
                    ret_y - 5.0,
                    x0 + 10.0,
                    ret_y + 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
                sequence_line_shape(
                    builder,
                    format!("sequence-message-cross-to:{index}:b"),
                    x0,
                    ret_y + 5.0,
                    x0 + 10.0,
                    ret_y - 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
            } else if is_left {
                let is_full_filled = message.arrow_head == SequenceArrowHead::Filled
                    && !message.arrow_head.has_open_head()
                    && !message.cross_to;
                let tip = if is_full_filled {
                    line3_x2
                } else {
                    line3_x2 - 1.0
                };
                if message.arrow_head.has_open_head() {
                    if message.arrow_head != SequenceArrowHead::HalfBottom {
                        sequence_line_shape(
                            builder,
                            format!("sequence-message-head:{index}:top"),
                            tip,
                            ret_y,
                            tip - 10.0,
                            ret_y - 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                    if message.arrow_head != SequenceArrowHead::HalfTop {
                        sequence_line_shape(
                            builder,
                            format!("sequence-message-head:{index}:bottom"),
                            tip,
                            ret_y,
                            tip - 10.0,
                            ret_y + 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                } else if message.arrow_head == SequenceArrowHead::FilledHalfTop {
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head:{index}"),
                        &[(tip - 10.0, ret_y - 4.0), (tip, ret_y), (tip - 10.0, ret_y)],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                } else if message.arrow_head == SequenceArrowHead::FilledHalfBottom {
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head:{index}"),
                        &[(tip - 10.0, ret_y), (tip, ret_y), (tip - 10.0, ret_y + 4.0)],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                } else {
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head:{index}"),
                        &[
                            (tip - 10.0, ret_y - 4.0),
                            (tip, ret_y),
                            (tip - 10.0, ret_y + 4.0),
                            (tip - 6.0, ret_y),
                        ],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                }
            } else {
                let is_half = matches!(
                    message.arrow_head,
                    SequenceArrowHead::HalfTop
                        | SequenceArrowHead::HalfBottom
                        | SequenceArrowHead::FilledHalfTop
                        | SequenceArrowHead::FilledHalfBottom
                );
                let tip = if matches!(
                    message.arrow_head,
                    SequenceArrowHead::FilledHalfTop | SequenceArrowHead::FilledHalfBottom
                ) {
                    ret - 1.0 + circle_to_line_offset
                } else {
                    ret + circle_to_line_offset
                };
                if message.arrow_head.has_open_head() {
                    let skip_top = if is_half {
                        message.arrow_head == SequenceArrowHead::HalfTop
                    } else {
                        false
                    };
                    let skip_bottom = if is_half {
                        message.arrow_head == SequenceArrowHead::HalfBottom
                    } else {
                        false
                    };
                    if !skip_top {
                        sequence_line_shape(
                            builder,
                            format!("sequence-message-head:{index}:top"),
                            tip,
                            ret_y,
                            tip + 10.0,
                            ret_y - 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                    if !skip_bottom {
                        sequence_line_shape(
                            builder,
                            format!("sequence-message-head:{index}:bottom"),
                            tip,
                            ret_y,
                            tip + 10.0,
                            ret_y + 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                } else {
                    let arm = tip + 10.0;
                    match message.arrow_head {
                        SequenceArrowHead::FilledHalfTop => {
                            sequence_polygon_shape(
                                builder,
                                format!("sequence-message-head:{index}"),
                                &[(arm, ret_y - 4.0), (tip, ret_y), (arm, ret_y)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                        SequenceArrowHead::FilledHalfBottom => {
                            sequence_polygon_shape(
                                builder,
                                format!("sequence-message-head:{index}"),
                                &[(arm, ret_y), (tip, ret_y), (arm, ret_y + 4.0)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                        _ => {
                            sequence_polygon_shape(
                                builder,
                                format!("sequence-message-head:{index}"),
                                &[
                                    (arm, ret_y - 4.0),
                                    (tip, ret_y),
                                    (arm, ret_y + 4.0),
                                    (tip + 6.0, ret_y),
                                ],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                    }
                }
            }
            label_x = if is_left {
                let preferred = sequence_self_preferred_width(
                    metrics,
                    &message.lines,
                    &font_family,
                    message_font_size,
                );
                center - preferred + 7.0
            } else {
                ret + 6.0
            };
        } else {
            let is_left = message_is_left[index];
            let circle_to_shift = if message.circle_to { 5.5 } else { 0.0 };
            let circle_from_shift = if message.circle_from {
                if message.bidirectional { 5.5 } else { 4.0 }
            } else {
                0.0
            };
            let (tip_x, line_x1) = if is_left {
                (
                    to_x + 1.0 + circle_to_shift,
                    from_x - 1.0 - circle_from_shift,
                )
            } else {
                (to_x - 2.0 - circle_to_shift, from_x + circle_from_shift)
            };
            let bidir_from_tip = if is_left {
                from_x - 2.0 - circle_from_shift
            } else {
                from_x + 1.0 + circle_from_shift
            };
            let (left_circle, right_circle) = if is_left {
                (message.circle_to, message.circle_from)
            } else {
                (message.circle_from, message.circle_to)
            };
            let (left_cross, right_cross) = if is_left {
                (message.cross_to, message.cross_from)
            } else {
                (message.cross_from, message.cross_to)
            };
            let (left_cx, right_cx) = if is_left {
                (to_x, from_x)
            } else {
                (from_x, to_x)
            };
            let draw_circle = |builder: &mut DrawBuilder, id: String, px: f64| {
                sequence_ellipse_shape(
                    builder,
                    id,
                    px - 0.5,
                    y - 0.75,
                    4.0,
                    4.0,
                    PLANTUML_PROFILE_BLACK,
                    &arrow_color,
                    1.5,
                );
            };
            let draw_cross = |builder: &mut DrawBuilder, id_prefix: String, x0: f64| {
                sequence_line_shape(
                    builder,
                    format!("{id_prefix}:a"),
                    x0,
                    y - 5.0,
                    x0 + 10.0,
                    y + 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
                sequence_line_shape(
                    builder,
                    format!("{id_prefix}:b"),
                    x0,
                    y + 5.0,
                    x0 + 10.0,
                    y - 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
            };
            let draw_arrowhead = |builder: &mut DrawBuilder, id_prefix: String| {
                if message.cross_to {
                    return;
                }
                if message.arrow_head.has_open_head() {
                    let arm_offset = if is_left { 10.0 } else { -10.0 };
                    let arm_x = tip_x + arm_offset;
                    let skip_top = if is_left {
                        message.arrow_head == SequenceArrowHead::HalfBottom
                    } else {
                        message.arrow_head == SequenceArrowHead::HalfTop
                    };
                    let skip_bottom = if is_left {
                        message.arrow_head == SequenceArrowHead::HalfTop
                    } else {
                        message.arrow_head == SequenceArrowHead::HalfBottom
                    };
                    if !skip_top {
                        sequence_line_shape(
                            builder,
                            format!("{id_prefix}:top"),
                            tip_x,
                            y,
                            arm_x,
                            y - 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                    if !skip_bottom {
                        sequence_line_shape(
                            builder,
                            format!("{id_prefix}:bottom"),
                            tip_x,
                            y,
                            arm_x,
                            y + 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                } else {
                    let arm_x = if is_left { tip_x + 10.0 } else { tip_x - 10.0 };
                    match message.arrow_head {
                        SequenceArrowHead::FilledHalfTop => {
                            sequence_polygon_shape(
                                builder,
                                id_prefix,
                                &[(arm_x, y - 4.0), (tip_x, y), (arm_x, y)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                        SequenceArrowHead::FilledHalfBottom => {
                            sequence_polygon_shape(
                                builder,
                                id_prefix,
                                &[(arm_x, y), (tip_x, y), (arm_x, y + 4.0)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                        _ => {
                            let inner_x = if is_left { tip_x + 6.0 } else { tip_x - 6.0 };
                            sequence_polygon_shape(
                                builder,
                                id_prefix,
                                &[(arm_x, y - 4.0), (tip_x, y), (arm_x, y + 4.0), (inner_x, y)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                    }
                }
            };
            if message.bidirectional {
                if left_circle {
                    draw_circle(
                        builder,
                        format!("sequence-message-circle-left:{index}"),
                        left_cx,
                    );
                }
                if left_cross {
                    let x0 = if is_left { tip_x + 6.0 } else { from_x + 7.0 };
                    draw_cross(builder, format!("sequence-message-cross-left:{index}"), x0);
                } else {
                    let left_tip = if is_left { tip_x } else { bidir_from_tip };
                    let arm_x = left_tip + 10.0;
                    let inner_x = left_tip + 6.0;
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head-left:{index}"),
                        &[
                            (arm_x, y - 4.0),
                            (left_tip, y),
                            (arm_x, y + 4.0),
                            (inner_x, y),
                        ],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                }
                if right_circle {
                    draw_circle(
                        builder,
                        format!("sequence-message-circle-right:{index}"),
                        right_cx,
                    );
                }
                if right_cross {
                    let x0 = if is_left { from_x - 18.0 } else { tip_x - 16.0 };
                    draw_cross(builder, format!("sequence-message-cross-right:{index}"), x0);
                } else {
                    let right_tip = if is_left { bidir_from_tip } else { tip_x };
                    let arm_x = right_tip - 10.0;
                    let inner_x = right_tip - 6.0;
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head-right:{index}"),
                        &[
                            (arm_x, y - 4.0),
                            (right_tip, y),
                            (arm_x, y + 4.0),
                            (inner_x, y),
                        ],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                }
            } else {
                let cross_from_x0 = if is_left { from_x - 18.0 } else { from_x + 7.0 };
                let cross_to_x0 = if is_left { tip_x + 6.0 } else { tip_x - 16.0 };
                if is_left {
                    if message.circle_to {
                        draw_circle(builder, format!("sequence-message-circle-to:{index}"), to_x);
                    }
                    if message.cross_to {
                        draw_cross(
                            builder,
                            format!("sequence-message-cross-to:{index}"),
                            cross_to_x0,
                        );
                    }
                    draw_arrowhead(builder, format!("sequence-message-head:{index}"));
                    if message.circle_from {
                        draw_circle(
                            builder,
                            format!("sequence-message-circle-from:{index}"),
                            from_x,
                        );
                    }
                    if message.cross_from {
                        draw_cross(
                            builder,
                            format!("sequence-message-cross-from:{index}"),
                            cross_from_x0,
                        );
                    }
                } else {
                    if message.circle_from {
                        draw_circle(
                            builder,
                            format!("sequence-message-circle-from:{index}"),
                            from_x,
                        );
                    }
                    if message.cross_from {
                        draw_cross(
                            builder,
                            format!("sequence-message-cross-from:{index}"),
                            cross_from_x0,
                        );
                    }
                    if message.circle_to {
                        draw_circle(builder, format!("sequence-message-circle-to:{index}"), to_x);
                    }
                    if message.cross_to {
                        draw_cross(
                            builder,
                            format!("sequence-message-cross-to:{index}"),
                            cross_to_x0,
                        );
                    }
                    draw_arrowhead(builder, format!("sequence-message-head:{index}"));
                }
            }
            let adjusted_x2 = if message.cross_to {
                if is_left {
                    tip_x + 6.0 + 5.0
                } else {
                    tip_x - 6.0 - 5.0
                }
            } else if message.arrow_head.has_open_head() || message.arrow_head.is_half_filled() {
                if is_left {
                    to_x + circle_to_shift
                } else {
                    tip_x + 1.0
                }
            } else if is_left {
                tip_x + 4.0
            } else {
                tip_x - 4.0
            };
            let adjusted_x1 = if message.cross_from {
                if is_left {
                    line_x1 - 12.0
                } else {
                    line_x1 + 12.0
                }
            } else if message.bidirectional && !message.cross_from {
                if is_left {
                    (from_x - 2.0 - circle_from_shift) - 4.0
                } else {
                    (from_x + 1.0 + circle_from_shift) + 4.0
                }
            } else {
                line_x1
            };
            let (lx1, lx2) = if is_left {
                (adjusted_x2, adjusted_x1)
            } else {
                (adjusted_x1, adjusted_x2)
            };
            sequence_line_shape(
                builder,
                format!("sequence-message-line:{index}"),
                lx1,
                y,
                lx2,
                y,
                &arrow_color,
                arrow_thickness,
                message.dashed,
            );
            let from_decoration_text_offset =
                if !is_left && (message.cross_from || message.bidirectional) {
                    10.0
                } else {
                    0.0
                };
            label_x = if is_left {
                to_x + 17.0
            } else {
                from_x + 7.0 + from_decoration_text_offset + message_text_delta[index].max(0.0)
            };
        }
        let last = message.lines.len() - 1;
        let message_descent = message_text_h - message_ascent;
        let last_baseline = y - (message_descent + 2.0) - message_sub_extras[index];
        let number_prefix = if let Some(number) = message.number {
            let number_text = number.to_string();
            let number_w = text_width(
                metrics,
                &number_text,
                &font_family,
                message_font_size,
                true,
                false,
            );
            let baseline = last_baseline - last as f64 * message_text_h;
            let _ = builder.text_styled(
                format!("sequence-message-number:{index}"),
                label_x,
                baseline,
                std::slice::from_ref(&number_text),
                "start",
                message_font_size,
                PLANTUML_PROFILE_BLACK,
                Some(&svg_font_family),
                true,
            );
            number_w + 4.0
        } else {
            0.0
        };
        for (line_index, line) in message.lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let baseline = last_baseline - (last - line_index) as f64 * message_text_h;
            if sequence_line_has_creole(line) {
                draw_sequence_rich_line(
                    builder,
                    format!("sequence-message-label:{index}:{line_index}"),
                    line,
                    label_x + number_prefix,
                    baseline,
                    &svg_font_family,
                    &font_family,
                    metrics,
                    message_font_size,
                );
            } else if max_message_size.is_some() {
                draw_sequence_word_by_word(
                    builder,
                    format!("sequence-message-label:{index}:{line_index}"),
                    line,
                    label_x + number_prefix,
                    baseline,
                    &svg_font_family,
                    &font_family,
                    metrics,
                    message_font_size,
                );
            } else {
                let _ = builder.text_styled(
                    format!("sequence-message-label:{index}:{line_index}"),
                    label_x + number_prefix,
                    baseline,
                    std::slice::from_ref(line),
                    "start",
                    message_font_size,
                    PLANTUML_PROFILE_BLACK,
                    Some(&svg_font_family),
                    false,
                );
            }
        }
    }
    if teoz {
        for (fi, fragment) in fragments.iter().enumerate() {
            if !drawn_fragments[fi] {
                draw_sequence_fragment(builder, fi, fragment, metrics, message_text_h, teoz);
            }
        }
    }
    if teoz && !dividers.is_empty() {
        let divider_x = 5.0;
        let divider_width = (divider_right - divider_x).max(0.0);
        for (index, divider) in dividers.iter().enumerate() {
            let center_y = divider.top + divider.height / 2.0;
            builder.shape_typed_styled(
                format!("sequence-divider-bg:{index}"),
                "rect",
                divider_x,
                center_y - 1.0,
                divider_width,
                3.0,
                PLANTUML_PROFILE_GROUP,
                PLANTUML_PROFILE_GROUP,
                1.0,
                &[],
            );
            sequence_line_shape(
                builder,
                format!("sequence-divider-top:{index}"),
                divider_x,
                center_y - 1.0,
                divider_x + divider_width,
                center_y - 1.0,
                PLANTUML_PROFILE_BLACK,
                1.0,
                false,
            );
            sequence_line_shape(
                builder,
                format!("sequence-divider-bottom:{index}"),
                divider_x,
                center_y + 2.0,
                divider_x + divider_width,
                center_y + 2.0,
                PLANTUML_PROFILE_BLACK,
                1.0,
                false,
            );
            if let Some(text) = &divider.text {
                let text_height = message_text_h + 8.0;
                let with_space = format!("{text} ");
                let text_block_w =
                    text_width(metrics, &with_space, &font_family, 13.0, true, false);
                let text_width = text_block_w + 8.0;
                let delta_x = 6.0;
                let rect_x = (divider_width - text_width - delta_x) / 2.0 + divider_x;
                let rect_y = divider.top + (divider.height - text_height) / 2.0;
                builder.shape_typed_styled(
                    format!("sequence-divider-label-bg:{index}"),
                    "rect",
                    rect_x,
                    rect_y,
                    text_width + delta_x,
                    text_height,
                    PLANTUML_PROFILE_GROUP,
                    PLANTUML_PROFILE_BLACK,
                    2.0,
                    &[],
                );
                let baseline = rect_y + 4.0 + font_ascent(metrics, &font_family, 13.0, true, false);
                let _ = builder.text_styled(
                    format!("sequence-divider-label:{index}"),
                    rect_x + delta_x,
                    baseline,
                    std::slice::from_ref(text),
                    "start",
                    13.0,
                    PLANTUML_PROFILE_BLACK,
                    Some(&svg_font_family),
                    true,
                );
            }
        }
    }
    if !teoz {
        draw_sequence_destroy_marks(builder, &centers, &destroy_marks);
    }
    let mut polygon_max_x = f64::MIN;
    for op in &builder.children[draw_start..] {
        if op.name != "draw.shape" {
            continue;
        }
        if let Some(Attr::Str(id)) = op.attrs.get("id")
            && (id.starts_with("sequence-note:") || id.starts_with("sequence-note-fold:"))
        {
            continue;
        }
        let Some(Attr::Dict(geometry)) = op.attrs.get("geometry") else {
            continue;
        };
        let polygon = matches!(
            geometry.get("shape"),
            Some(Attr::Str(shape)) if shape == "polygon" || shape == "polyline"
        );
        if !polygon {
            continue;
        }
        let Some(Attr::Array(points)) = geometry.get("points") else {
            continue;
        };
        for pair in points.as_chunks::<2>().0 {
            if let Attr::Float(x) = pair[0] {
                polygon_max_x = polygon_max_x.max(x as f64);
            }
        }
    }
    if polygon_max_x.is_finite() {
        let polygon_w = ((polygon_max_x + 17.0) as i32).max(10) as f64;
        if polygon_w > canvas_w {
            canvas_w = polygon_w;
            body_width_raw = body_width_raw.max(polygon_w - 1.0);
        }
    }
    if handwritten {
        return Some(sequence_apply_handwritten(
            builder,
            draw_start,
            metrics,
            body_width_raw,
            body_height_raw,
        ));
    }
    if let Some((meta_w, meta_h)) = sequence_meta_wrap(
        builder,
        draw_start,
        ops,
        &skinparams,
        metrics,
        body_width_raw,
        body_height_raw,
    ) {
        return Some((meta_w, meta_h));
    }
    Some((canvas_w, canvas_h))
}

fn hand_geometry_points(geometry: &BTreeMap<String, Attr>) -> Vec<(f64, f64)> {
    let Some(Attr::Array(points)) = geometry.get("points") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let (pairs, _) = points.as_chunks::<2>();
    for pair in pairs {
        let (Attr::Float(x), Attr::Float(y)) = (&pair[0], &pair[1]) else {
            return Vec::new();
        };
        out.push((*x, *y));
    }
    out
}

fn hand_geometry_float(geometry: &BTreeMap<String, Attr>, key: &str) -> f64 {
    match geometry.get(key) {
        Some(Attr::Float(value)) => *value,
        _ => 0.0,
    }
}

fn hand_points_attr(points: &[(f64, f64)]) -> Attr {
    Attr::Array(
        points
            .iter()
            .flat_map(|(x, y)| [Attr::float(*x), Attr::float(*y)])
            .collect(),
    )
}

fn hand_convert_ops(ops: &mut [Operation]) {
    for op in ops {
        if op.name != "draw.shape" {
            continue;
        }
        let Some(Attr::Dict(geometry)) = op.attrs.get("geometry").cloned() else {
            continue;
        };
        let shape = match geometry.get("shape") {
            Some(Attr::Str(value)) => value.clone(),
            _ => continue,
        };
        let points = match shape.as_str() {
            "rect" => {
                let x = hand_geometry_float(&geometry, "x");
                let y = hand_geometry_float(&geometry, "y");
                let width = hand_geometry_float(&geometry, "width");
                let height = hand_geometry_float(&geometry, "height");
                let rx = hand_geometry_float(&geometry, "rx") * 2.0;
                let ry = hand_geometry_float(&geometry, "ry") * 2.0;
                let points = super::hand::rect_to_hand_polygon(width, height, rx, ry)
                    .into_iter()
                    .map(|(px, py)| (px + x, py + y))
                    .collect::<Vec<_>>();
                let mut geometry = BTreeMap::new();
                geometry.insert("shape".to_string(), Attr::str("polygon"));
                geometry.insert("points".to_string(), hand_points_attr(&points));
                op.attrs.insert("geometry".to_string(), Attr::Dict(geometry));
                continue;
            }
            "line" => {
                let source = hand_geometry_points(&geometry);
                if source.len() < 2 {
                    continue;
                }
                let (x1, y1) = source[0];
                let (x2, y2) = source[1];
                let segments = super::hand::line_to_hand_path(x2 - x1, y2 - y1);
                let mut d = String::new();
                for segment in segments {
                    match segment {
                        super::hand::HandPathSegment::MoveTo(x, y) => {
                            d.push_str(&format!("M{},{}", fmt4(x + x1), fmt4(y + y1)));
                        }
                        super::hand::HandPathSegment::LineTo(x, y) => {
                            d.push_str(&format!(" L{},{}", fmt4(x + x1), fmt4(y + y1)));
                        }
                    }
                }
                let mut geometry = BTreeMap::new();
                geometry.insert("shape".to_string(), Attr::str("path"));
                geometry.insert("d".to_string(), Attr::str(d));
                op.attrs.insert("geometry".to_string(), Attr::Dict(geometry));
                continue;
            }
            "polygon" => {
                let source = hand_geometry_points(&geometry);
                if source.is_empty() {
                    continue;
                }
                super::hand::polygon_to_hand(&source)
            }
            _ => continue,
        };
        let mut geometry = BTreeMap::new();
        geometry.insert("shape".to_string(), Attr::str("polygon"));
        geometry.insert("points".to_string(), hand_points_attr(&points));
        op.attrs.insert("geometry".to_string(), Attr::Dict(geometry));
    }
}

fn shift_path_d_y(d: &str, dy: f64) -> String {
    let chars: Vec<char> = d.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut cmd = '\0';
    let mut index = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_ascii_alphabetic() {
            cmd = ch;
            index = 0;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch.is_ascii_whitespace() || ch == ',' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        let start = i;
        if ch == '-' || ch == '+' {
            i += 1;
        }
        let mut saw_dot = false;
        while i < chars.len() {
            let c = chars[i];
            if c.is_ascii_digit() {
                i += 1;
            } else if c == '.' && !saw_dot {
                saw_dot = true;
                i += 1;
            } else if (c == 'e' || c == 'E') && cmd != 'A' {
                i += 1;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    i += 1;
                }
            } else {
                break;
            }
        }
        let token: String = chars[start..i].iter().collect();
        let value = token.parse::<f64>().unwrap_or(0.0);
        let is_y = match cmd {
            'M' | 'L' | 'm' | 'l' => index % 2 == 1,
            'C' | 'c' => index % 2 == 1,
            'Q' | 'q' | 'S' | 's' | 'T' | 't' => index % 2 == 1,
            'A' | 'a' => index % 7 == 6,
            'V' | 'v' => true,
            _ => false,
        };
        let formatted = if is_y {
            fmt4(value + dy)
        } else {
            token
        };
        if !out.ends_with(' ') && !out.is_empty() && out.chars().last().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            out.push(' ');
        }
        out.push_str(&formatted);
        index += 1;
        if cmd == 'M' {
            cmd = 'L';
        } else if cmd == 'm' {
            cmd = 'l';
        }
    }
    out
}

fn hand_shift_ops_y(ops: &mut [Operation], dy: f64) {
    for op in ops {
        match op.name.as_str() {
            "draw.shape" => {
                let Some(Attr::Dict(geometry)) = op.attrs.get_mut("geometry") else {
                    continue;
                };
                if let Some(Attr::Array(points)) = geometry.get_mut("points") {
                    for (index, value) in points.iter_mut().enumerate() {
                        if index % 2 == 1 {
                            if let Attr::Float(y) = value {
                                *y += dy;
                            }
                        }
                    }
                }
                if let Some(Attr::Str(d)) = geometry.get("d") {
                    let shifted = shift_path_d_y(d, dy);
                    geometry.insert("d".to_string(), Attr::str(shifted));
                }
                for key in ["y", "cy"] {
                    if let Some(Attr::Float(value)) = geometry.get_mut(key) {
                        *value += dy;
                    }
                }
            }
            "draw.text" => {
                if let Some(Attr::Dict(layout)) = op.attrs.get_mut("text_layout") {
                    if let Some(Attr::Float(y)) = layout.get_mut("y") {
                        *y += dy;
                    }
                    if let Some(Attr::Array(lines)) = layout.get_mut("lines") {
                        for line in lines {
                            if let Attr::Dict(map) = line {
                                for key in ["y", "dy"] {
                                    if let Some(Attr::Float(value)) = map.get_mut(key) {
                                        *value += dy;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn sequence_apply_handwritten(
    builder: &mut DrawBuilder,
    draw_start: usize,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    raw_body_w: f64,
    raw_body_h: f64,
) -> (f64, f64) {
    const BANNER_TEXT: &str = "Please use '!option handwritten true' to enable handwritten";
    let line_h = metrics
        .inner()
        .measure_with_family("", "Monospaced", 10.0, false, false)
        .height;
    let char_w = text_width(metrics, " ", "Monospaced", 10.0, false, false);
    let dy = line_h + 25.0;
    let banner_rect_w_for_layout = 60.0 * char_w + 10.0;
    let banner_min_w = 3.0 + banner_rect_w_for_layout + 2.0 * 5.0 + 2.0;
    let total_width = raw_body_w.max(banner_min_w);
    let total_height = raw_body_h + dy;
    let canvas_w = canvas_dim(total_width);
    let canvas_h = canvas_dim(total_height);

    let mut body_ops = builder.children.split_off(draw_start);
    hand_shift_ops_y(&mut body_ops, dy);
    hand_convert_ops(&mut body_ops);

    let banner_w = total_width - 10.0;
    rounded_rect(
        builder,
        "handwritten-banner".to_string(),
        5.0,
        5.0,
        banner_w,
        line_h + 15.0,
        2.5,
        2.5,
        PLANTUML_PROFILE_HANDWRITTEN_BG,
        PLANTUML_PROFILE_HANDWRITTEN_BORDER,
        3.0,
    );
    let banner_text = BANNER_TEXT.replace(' ', "\u{00A0}");
    let text_w = text_width(metrics, BANNER_TEXT, "Monospaced", 10.0, false, false);
    let _ = builder.text_styled_measured(
        "handwritten-banner-text".to_string(),
        10.0,
        20.0,
        &[banner_text],
        "start",
        10.0,
        PLANTUML_PROFILE_BLACK,
        Some("monospace"),
        false,
        false,
        Some("spacing"),
        Some(text_w),
    );
    builder.children.extend(body_ops);
    (canvas_w, canvas_h)
}

fn meta_text_box_height(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
    bold: bool,
) -> f64 {
    metrics
        .inner()
        .measure_with_family("", "SansSerif", size, bold, false)
        .height
}

fn meta_text_lines_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    size: f64,
    bold: bool,
) -> f64 {
    text.split('\n')
        .map(|line| text_width(metrics, line, "SansSerif", size, bold, false))
        .fold(0.0_f64, f64::max)
}

fn meta_block_dim(text_w: f64, text_h: f64, padding: f64, margin: f64) -> (f64, f64) {
    (
        text_w + 2.0 * padding + 1.0 + 2.0 * margin,
        text_h + 2.0 * padding + 1.0 + 2.0 * margin,
    )
}

fn meta_style_color(
    skinparams: &BTreeMap<String, String>,
    section: &str,
    prop: &str,
    fallback: &str,
) -> Option<String> {
    crate::dialect::style::plantuml_meta_style_lookup(skinparams, section, prop)
        .map(|value| crate::dialect::style::resolve_plantuml_color_token(value, fallback))
}

fn meta_style_f64(
    skinparams: &BTreeMap<String, String>,
    section: &str,
    prop: &str,
) -> Option<f64> {
    crate::dialect::style::plantuml_meta_style_lookup(skinparams, section, prop)
        .and_then(|value| value.trim_end_matches("px").parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
}

#[allow(clippy::too_many_arguments)]
fn sequence_meta_wrap(
    builder: &mut DrawBuilder,
    draw_start: usize,
    ops: &[&Operation],
    skinparams: &BTreeMap<String, String>,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    raw_body_w: f64,
    raw_body_h: f64,
) -> Option<(f64, f64)> {
    const TITLE_PADDING: f64 = 5.0;
    const TITLE_MARGIN: f64 = 5.0;
    const CAPTION_PADDING: f64 = 0.0;
    const CAPTION_MARGIN: f64 = 1.0;
    const LEGEND_PADDING: f64 = 5.0;
    const LEGEND_MARGIN: f64 = 12.0;
    const DOC_MARGIN_TOP: f64 = 5.0;
    const DOC_MARGIN_RIGHT: f64 = 5.0;
    const DOC_MARGIN_BOTTOM: f64 = 5.0;

    let meta_text = |key: &str| skinparams.get(key).map(String::as_str);
    let title = ops
        .iter()
        .find(|op| op.name == "plantuml.metadata")
        .and_then(|op| op_dict(op, "metadata"))
        .and_then(|metadata| dict_str(metadata, "title"))
        .filter(|title| !title.is_empty())
        .map(str::to_string);
    let header = meta_text("__meta:header").map(str::to_string);
    let footer = meta_text("__meta:footer").map(str::to_string);
    let caption = meta_text("__meta:caption").map(str::to_string);
    let legend = meta_text("__meta:legend").map(str::to_string);
    let document_bg = meta_style_color(
        skinparams,
        "document",
        "backgroundcolor",
        PLANTUML_PROFILE_ACTIVATION,
    );
    if title.is_none()
        && header.is_none()
        && footer.is_none()
        && caption.is_none()
        && legend.is_none()
        && document_bg.is_none()
    {
        return None;
    }

    let hdr_font_size = meta_style_f64(skinparams, "header", "fontsize").unwrap_or(10.0);
    let hdr_font_color = meta_style_color(
        skinparams,
        "header",
        "fontcolor",
        PLANTUML_PROFILE_DIVIDER,
    )
    .unwrap_or_else(|| PLANTUML_PROFILE_DIVIDER.to_string());
    let hdr_bg_color = meta_style_color(skinparams, "header", "backgroundcolor", "none");

    let ftr_font_size = meta_style_f64(skinparams, "footer", "fontsize").unwrap_or(10.0);
    let ftr_font_color = meta_style_color(
        skinparams,
        "footer",
        "fontcolor",
        PLANTUML_PROFILE_DIVIDER,
    )
    .unwrap_or_else(|| PLANTUML_PROFILE_DIVIDER.to_string());
    let ftr_bg_color = meta_style_color(skinparams, "footer", "backgroundcolor", "none");

    let title_font_size = meta_style_f64(skinparams, "title", "fontsize").unwrap_or(14.0);
    let title_font_color = meta_style_color(
        skinparams,
        "title",
        "fontcolor",
        PLANTUML_PROFILE_BLACK,
    )
    .unwrap_or_else(|| PLANTUML_PROFILE_BLACK.to_string());
    let title_bg_color = meta_style_color(skinparams, "title", "backgroundcolor", "none");
    let title_bold = (title_font_size - 14.0).abs() < f64::EPSILON;

    let leg_font_size = meta_style_f64(skinparams, "legend", "fontsize").unwrap_or(14.0);
    let leg_font_color = meta_style_color(
        skinparams,
        "legend",
        "fontcolor",
        PLANTUML_PROFILE_BLACK,
    )
    .unwrap_or_else(|| PLANTUML_PROFILE_BLACK.to_string());
    let leg_bg_color = meta_style_color(skinparams, "legend", "backgroundcolor", "none");

    let cap_font_size = meta_style_f64(skinparams, "caption", "fontsize").unwrap_or(14.0);
    let cap_font_color = meta_style_color(
        skinparams,
        "caption",
        "fontcolor",
        PLANTUML_PROFILE_BLACK,
    )
    .unwrap_or_else(|| PLANTUML_PROFILE_BLACK.to_string());
    let cap_bg_color = meta_style_color(skinparams, "caption", "backgroundcolor", "none");

    let hdr_text_w = header
        .as_deref()
        .map(|text| meta_text_lines_width(metrics, text, hdr_font_size, false))
        .unwrap_or(0.0);
    let hdr_text_h = if header.is_some() {
        meta_text_box_height(metrics, hdr_font_size, false)
    } else {
        0.0
    };
    let hdr_dim = if header.is_some() {
        meta_block_dim(hdr_text_w, hdr_text_h, 0.0, 0.0)
    } else {
        (0.0, 0.0)
    };

    let ftr_text_w = footer
        .as_deref()
        .map(|text| meta_text_lines_width(metrics, text, ftr_font_size, false))
        .unwrap_or(0.0);
    let ftr_text_h = if footer.is_some() {
        meta_text_box_height(metrics, ftr_font_size, false)
    } else {
        0.0
    };
    let ftr_dim = if footer.is_some() {
        meta_block_dim(ftr_text_w, ftr_text_h, 0.0, 0.0)
    } else {
        (0.0, 0.0)
    };

    let title_text_w = title
        .as_deref()
        .map(|text| meta_text_lines_width(metrics, text, title_font_size, title_bold))
        .unwrap_or(0.0);
    let title_text_h = if let Some(title) = title.as_deref() {
        let lh = meta_text_box_height(metrics, title_font_size, title_bold);
        let line_count = title.split('\n').count().max(1);
        lh * line_count as f64
    } else {
        0.0
    };
    let title_dim = if title.is_some() {
        meta_block_dim(title_text_w, title_text_h, TITLE_PADDING, TITLE_MARGIN)
    } else {
        (0.0, 0.0)
    };

    let cap_text_w = caption
        .as_deref()
        .map(|text| meta_text_lines_width(metrics, text, cap_font_size, false))
        .unwrap_or(0.0);
    let cap_text_h = if caption.is_some() {
        meta_text_box_height(metrics, cap_font_size, false)
    } else {
        0.0
    };
    let cap_dim = if caption.is_some() {
        meta_block_dim(cap_text_w, cap_text_h, CAPTION_PADDING, CAPTION_MARGIN)
    } else {
        (0.0, 0.0)
    };

    let leg_text_w = legend
        .as_deref()
        .map(|text| meta_text_lines_width(metrics, text, leg_font_size, false))
        .unwrap_or(0.0);
    let leg_text_h = if let Some(legend) = legend.as_deref() {
        let lh = meta_text_box_height(metrics, leg_font_size, false);
        let line_count = legend.split('\n').count().max(1);
        lh * line_count as f64
    } else {
        0.0
    };
    let leg_dim = if legend.is_some() {
        meta_block_dim(leg_text_w, leg_text_h, LEGEND_PADDING, LEGEND_MARGIN)
    } else {
        (0.0, 0.0)
    };

    let sequence_width = raw_body_w;
    let sequence_height = raw_body_h - 8.0;
    let area_width = sequence_width
        .max(hdr_dim.0)
        .max(title_dim.0)
        .max(ftr_dim.0)
        .max(cap_dim.0);
    let title_y_area = hdr_dim.1;
    let sequence_area_y = title_y_area + title_dim.1;
    let legend_y_area = sequence_height + hdr_dim.1 + title_dim.1;
    let caption_y_area = legend_y_area + leg_dim.1;
    let footer_y_area = sequence_height + hdr_dim.1 + title_dim.1 + cap_dim.1 + leg_dim.1;
    let body_end_y =
        sequence_height + hdr_dim.1 + title_dim.1 + leg_dim.1 + cap_dim.1 + ftr_dim.1;
    let final_w = area_width + 1.0 + DOC_MARGIN_RIGHT;
    let final_h = body_end_y + 1.0 + DOC_MARGIN_TOP + DOC_MARGIN_BOTTOM;
    let canvas_w = canvas_dim(final_w);
    let canvas_h = canvas_dim(final_h);

    let body_ops = builder.children.split_off(draw_start);
    if let Some(bg) = document_bg.as_deref() {
        let _ = builder.shape_typed(
            "meta-background".to_string(),
            "rect",
            0.0,
            0.0,
            canvas_w,
            canvas_h,
            bg,
            "none",
            1.0,
        );
    }

    if let Some(title) = title.as_deref() {
        let rect_x = ((area_width - title_dim.0) / 2.0).max(0.0) + TITLE_MARGIN;
        let rect_y = DOC_MARGIN_TOP + title_y_area + TITLE_MARGIN;
        let rect_w = title_text_w + 2.0 * TITLE_PADDING;
        let rect_h = title_text_h + 2.0 * TITLE_PADDING;
        if let Some(fill) = title_bg_color.as_deref() {
            let _ = builder.shape_typed(
                "meta-title-bg".to_string(),
                "rect",
                rect_x,
                rect_y,
                rect_w,
                rect_h,
                fill,
                "none",
                1.0,
            );
        }
        let text_x = rect_x + TITLE_PADDING;
        let text_y = rect_y
            + TITLE_PADDING
            + font_ascent(metrics, "SansSerif", title_font_size, title_bold, false);
        let lines: Vec<String> = title.split('\n').map(str::to_string).collect();
        let _ = builder.text_styled(
            "meta-title-text".to_string(),
            text_x,
            text_y,
            &lines,
            "start",
            title_font_size,
            &title_font_color,
            Some("sans-serif"),
            title_bold,
        );
    }

    if let Some(caption) = caption.as_deref() {
        let rect_x = ((area_width - cap_dim.0) / 2.0).max(0.0) + CAPTION_MARGIN;
        let rect_y = DOC_MARGIN_TOP + caption_y_area + CAPTION_MARGIN;
        let rect_w = cap_text_w + 2.0 * CAPTION_PADDING;
        let rect_h = cap_text_h + 2.0 * CAPTION_PADDING;
        if let Some(fill) = cap_bg_color.as_deref() {
            let _ = builder.shape_typed(
                "meta-caption-bg".to_string(),
                "rect",
                rect_x,
                rect_y,
                rect_w,
                rect_h,
                fill,
                "none",
                1.0,
            );
        }
        let text_x = rect_x + CAPTION_PADDING;
        let text_y = rect_y
            + CAPTION_PADDING
            + font_ascent(metrics, "SansSerif", cap_font_size, false, false);
        let lines: Vec<String> = caption.split('\n').map(str::to_string).collect();
        let _ = builder.text_styled(
            "meta-caption-text".to_string(),
            text_x,
            text_y,
            &lines,
            "start",
            cap_font_size,
            &cap_font_color,
            Some("sans-serif"),
            false,
        );
    }

    let delta1 = (leg_dim.0 - area_width).max(0.0);
    let sequence_area_x = ((area_width - sequence_width) / 2.0).max(0.0);
    let body_abs_x = sequence_area_x + delta1 / 2.0;
    let body_abs_y = sequence_area_y;
    if !body_ops.is_empty() {
        let group = Operation::new("draw.group")
            .with_attr("id", Attr::str("sequence-body"))
            .with_attr(
                "transform",
                Attr::dict([
                    ("translate_x", Attr::float(body_abs_x)),
                    ("translate_y", Attr::float(body_abs_y)),
                ]),
            )
            .with_region(body_ops);
        builder.push(group, "draw.group");
    }

    if let Some(header) = header.as_deref() {
        let rect_x = area_width - hdr_dim.0;
        let rect_y = DOC_MARGIN_TOP;
        if let Some(fill) = hdr_bg_color.as_deref() {
            let _ = builder.shape_typed(
                "meta-header-bg".to_string(),
                "rect",
                rect_x,
                rect_y,
                hdr_text_w,
                hdr_text_h,
                fill,
                "none",
                1.0,
            );
        }
        let text_y =
            rect_y + font_ascent(metrics, "SansSerif", hdr_font_size, false, false);
        let lines: Vec<String> = header.split('\n').map(str::to_string).collect();
        let _ = builder.text_styled(
            "meta-header-text".to_string(),
            rect_x,
            text_y,
            &lines,
            "start",
            hdr_font_size,
            &hdr_font_color,
            Some("sans-serif"),
            false,
        );
    }

    if let Some(footer) = footer.as_deref() {
        let rect_x = ((area_width - ftr_dim.0) / 2.0).max(0.0);
        let rect_y = DOC_MARGIN_TOP + footer_y_area;
        if let Some(fill) = ftr_bg_color.as_deref() {
            let _ = builder.shape_typed(
                "meta-footer-bg".to_string(),
                "rect",
                rect_x,
                rect_y,
                ftr_text_w,
                ftr_text_h,
                fill,
                "none",
                1.0,
            );
        }
        let text_y =
            rect_y + font_ascent(metrics, "SansSerif", ftr_font_size, false, false);
        let lines: Vec<String> = footer.split('\n').map(str::to_string).collect();
        let _ = builder.text_styled(
            "meta-footer-text".to_string(),
            rect_x,
            text_y,
            &lines,
            "start",
            ftr_font_size,
            &ftr_font_color,
            Some("sans-serif"),
            false,
        );
    }

    if let Some(legend) = legend.as_deref() {
        let rect_x = ((area_width - leg_dim.0) / 2.0).max(0.0) + LEGEND_MARGIN;
        let rect_y = DOC_MARGIN_TOP + legend_y_area + LEGEND_MARGIN;
        let draw_w = leg_text_w + 2.0 * LEGEND_PADDING;
        let draw_h = leg_text_h + 2.0 * LEGEND_PADDING;
        let legend_fill = leg_bg_color
            .as_deref()
            .unwrap_or(PLANTUML_PROFILE_LEGEND_BG);
        rounded_rect(
            builder,
            "meta-legend-bg".to_string(),
            rect_x,
            rect_y,
            draw_w,
            draw_h,
            7.5,
            7.5,
            legend_fill,
            PLANTUML_PROFILE_BLACK,
            1.0,
        );
        let text_x = rect_x + LEGEND_PADDING;
        let text_y = rect_y
            + LEGEND_PADDING
            + font_ascent(metrics, "SansSerif", leg_font_size, false, false);
        let lines: Vec<String> = legend.split('\n').map(str::to_string).collect();
        let _ = builder.text_styled(
            "meta-legend-text".to_string(),
            text_x,
            text_y,
            &lines,
            "start",
            leg_font_size,
            &leg_font_color,
            Some("sans-serif"),
            false,
        );
    }

    Some((canvas_w, canvas_h))
}
