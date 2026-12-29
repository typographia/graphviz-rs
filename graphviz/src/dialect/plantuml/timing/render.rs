use super::layout::{
    TimingConstraintLayout, TimingLayout, TimingMsgLayout, TimingNoteLayout, TimingTimeAxis,
    TimingTrackLayout,
};
use super::TimingStyle;
use crate::frontends::common::DrawBuilder;
use drawing_ir::Attr;
use std::collections::{BTreeMap, HashMap};

const TIMING_LINE_COLOR: &str = crate::dialect::style::PLANTUML_TIMING_LINE;
const TIMING_FILL_COLOR: &str = crate::dialect::style::PLANTUML_PROFILE_LIFELINE;
const ARROW_COLOR: &str = crate::dialect::style::PLANTUML_TIMING_ARROW;
const CONSTRAINT_COLOR: &str = crate::dialect::style::PLANTUML_TIMING_CONSTRAINT;
const AXIS_LINE_COLOR: &str = crate::dialect::style::PLANTUML_TIMING_AXIS;
const GRID_LINE_COLOR: &str = crate::dialect::style::PLANTUML_TIMING_AXIS;
const TIMING_FONT_COLOR: &str = crate::dialect::style::PLANTUML_TIMING_FONT;
const NOTE_BG: &str = crate::dialect::style::PLANTUML_PROFILE_NOTE;
const NOTE_BORDER: &str = crate::dialect::style::PLANTUML_PROFILE_INK;
const NOTE_FOLD: f64 = 8.0;
const CONCISE_RIBBON_HEIGHT: f64 = 24.0;
const CONCISE_SHAPE_DELTA: f64 = 12.0;

fn color_or(value: Option<&str>, default: &str) -> String {
    match value {
        Some(v) if v.starts_with('#') => v.to_string(),
        Some(v) => crate::dialect::style::plantuml_named_color(v)
            .map(str::to_string)
            .unwrap_or_else(|| default.to_string()),
        None => default.to_string(),
    }
}

struct Canvas<'a> {
    builder: &'a mut DrawBuilder,
    n: usize,
}

impl Canvas<'_> {
    fn next_id(&mut self, kind: &str) -> String {
        let id = format!("tm-{kind}-{}", self.n);
        self.n += 1;
        id
    }
    fn line(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        color: &str,
        width: f64,
        dash: Option<&str>,
    ) {
        let mut g = BTreeMap::new();
        g.insert("shape".to_string(), Attr::str("line"));
        g.insert(
            "points".to_string(),
            Attr::Array(vec![
                Attr::float(x1),
                Attr::float(y1),
                Attr::float(x2),
                Attr::float(y2),
            ]),
        );
        let extra: Vec<(&str, &str)> = match dash {
            Some(d) => vec![("dash", d)],
            None => Vec::new(),
        };
        let id = self.next_id("line");
        self.builder
            .shape_geometry_styled(id, g, "none", color, width, &extra);
    }
    fn rect(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        fill: &str,
        stroke: &str,
        width: f64,
        rx: f64,
    ) {
        let mut g = BTreeMap::new();
        g.insert("shape".to_string(), Attr::str("rect"));
        g.insert("x".to_string(), Attr::float(x));
        g.insert("y".to_string(), Attr::float(y));
        g.insert("width".to_string(), Attr::float(w));
        g.insert("height".to_string(), Attr::float(h));
        if rx > 0.0 {
            g.insert("rx".to_string(), Attr::float(rx));
            g.insert("ry".to_string(), Attr::float(rx));
        }
        let id = self.next_id("rect");
        self.builder
            .shape_geometry_styled(id, g, fill, stroke, width, &[]);
    }
    fn polygon(&mut self, points: &[(f64, f64)], fill: &str, stroke: &str, width: f64) {
        let flat: Vec<Attr> = points
            .iter()
            .flat_map(|(x, y)| [Attr::float(*x), Attr::float(*y)])
            .collect();
        let mut g = BTreeMap::new();
        g.insert("shape".to_string(), Attr::str("polygon"));
        g.insert("points".to_string(), Attr::Array(flat));
        let id = self.next_id("poly");
        self.builder
            .shape_geometry_styled(id, g, fill, stroke, width, &[]);
    }
    fn path(&mut self, d: String, fill: &str, stroke: &str, width: f64) {
        let mut g = BTreeMap::new();
        g.insert("shape".to_string(), Attr::str("path"));
        g.insert("d".to_string(), Attr::str(d));
        let id = self.next_id("path");
        self.builder
            .shape_geometry_styled(id, g, fill, stroke, width, &[]);
    }
    fn text(
        &mut self,
        x: f64,
        y: f64,
        text: &str,
        size: f64,
        color: &str,
        bold: bool,
    ) {
        let id = self.next_id("text");
        let _ = self.builder.text_styled(
            id,
            x,
            y,
            std::slice::from_ref(&text.to_string()),
            "start",
            size,
            color,
            Some("sans-serif"),
            bold,
        );
    }
}

pub(super) fn render_timing(layout: &TimingLayout, style: &TimingStyle, builder: &mut DrawBuilder) {
    let timing_font = color_or(
        style
            .timing_font_color
            .as_deref()
            .or(style.default_font_color.as_deref()),
        TIMING_FONT_COLOR,
    );
    let timing_line = color_or(style.timing_line_color.as_deref(), TIMING_LINE_COLOR);
    let timing_fill = color_or(style.timing_fill_color.as_deref(), TIMING_FILL_COLOR);
    let arrow_font = color_or(
        style
            .arrow_font_color
            .as_deref()
            .or(style.default_font_color.as_deref())
            .or(style.timing_font_color.as_deref()),
        timing_font.as_str(),
    );
    let arrow_color = color_or(style.arrow_line_color.as_deref(), ARROW_COLOR);
    let constraint_color = CONSTRAINT_COLOR.to_string();
    let constraint_font = constraint_color.clone();
    let axis_font = timing_font.clone();
    let mut cv = Canvas { builder, n: 0 };
    let name_fs = layout.name_font_size;
    let state_fs = layout.state_font_size;
    let arrow_fs = layout.arrow_font_size;
    let constraint_fs = layout.constraint_font_size;
    let axis_fs = layout.axis_font_size;
    render_chart_borders(&mut cv, layout);
    render_tick_grid(&mut cv, layout);
    render_top_border(&mut cv, layout);
    for track in &layout.tracks {
        render_track(
            &mut cv,
            track,
            &timing_fill,
            &timing_line,
            &timing_font,
            name_fs,
            state_fs,
            layout.chart_left,
            layout.chart_right,
            layout.chart_top,
        );
    }
    for msg in &layout.messages {
        render_message(&mut cv, msg, &arrow_color, &arrow_font, arrow_fs);
    }
    for c in &layout.constraints {
        render_constraint(&mut cv, c, &constraint_color, &constraint_font, constraint_fs);
    }
    for note in &layout.notes {
        render_note(&mut cv, note, &timing_font, state_fs);
    }
    render_time_axis(&mut cv, &layout.time_axis, &axis_font, axis_fs);
}

fn render_chart_borders(cv: &mut Canvas, layout: &TimingLayout) {
    let y_top = layout.chart_top;
    let y_bot = layout.time_axis.y;
    for x in [layout.chart_left, layout.chart_right] {
        cv.line(x, y_top, x, y_bot, GRID_LINE_COLOR, 0.5, None);
    }
}
fn render_tick_grid(cv: &mut Canvas, layout: &TimingLayout) {
    let y_top = layout.chart_top;
    let y_bot = layout.time_axis.y;
    for tick in &layout.time_axis.grid_ticks {
        cv.line(tick.x, y_top, tick.x, y_bot, GRID_LINE_COLOR, 0.5, Some("3,5"));
    }
}
fn render_top_border(cv: &mut Canvas, layout: &TimingLayout) {
    cv.line(
        layout.chart_left,
        layout.chart_top,
        layout.chart_right,
        layout.chart_top,
        GRID_LINE_COLOR,
        0.5,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_track(
    cv: &mut Canvas,
    track: &TimingTrackLayout,
    fill_color: &str,
    line_color: &str,
    font_color: &str,
    name_fs: f64,
    state_fs: f64,
    chart_left: f64,
    chart_right: f64,
    chart_top: f64,
) {
    if (track.y - chart_top).abs() > f64::EPSILON {
        cv.line(
            chart_left,
            track.y,
            chart_right,
            track.y,
            GRID_LINE_COLOR,
            0.5,
            None,
        );
    }
    let label_x = chart_left + 5.0;
    let label_y = track.y + super::font_metrics::ascent("SansSerif", name_fs, false, false);
    cv.text(label_x, label_y, &track.name, name_fs, font_color, true);
    let text_len = super::font_metrics::text_width(&track.name, "SansSerif", name_fs, true, false);
    let underline_y = track.y + track.header_height;
    let tab_end_x = label_x + text_len + 1.0;
    cv.line(
        chart_left,
        underline_y,
        tab_end_x,
        underline_y,
        GRID_LINE_COLOR,
        0.5,
        None,
    );
    cv.line(
        tab_end_x,
        underline_y,
        tab_end_x + 10.0,
        track.y,
        GRID_LINE_COLOR,
        0.5,
        None,
    );
    if track.is_robust {
        render_robust_track(cv, track, line_color, font_color, state_fs, chart_left);
    } else {
        render_concise_track(cv, track, fill_color, line_color, font_color, state_fs);
    }
}

fn robust_state_baseline(y: f64, state_fs: f64) -> f64 {
    let ascent = super::font_metrics::ascent("SansSerif", state_fs, false, false);
    let line_height = super::font_metrics::line_height("SansSerif", state_fs, false, false);
    y + ascent - line_height * 0.5 + 1.0
}

fn render_robust_track(
    cv: &mut Canvas,
    track: &TimingTrackLayout,
    line_color: &str,
    font_color: &str,
    state_fs: f64,
    chart_left: f64,
) {
    let mut state_y: HashMap<&str, f64> = HashMap::new();
    for seg in &track.segments {
        state_y.entry(seg.state.as_str()).or_insert(seg.y);
    }
    let labels: Vec<&str> = if track.state_labels.is_empty() {
        let mut labels = Vec::new();
        for seg in &track.segments {
            let state = seg.state.as_str();
            if !labels.contains(&state) {
                labels.push(state);
            }
        }
        labels
    } else {
        track.state_labels.iter().map(String::as_str).collect()
    };
    let state_label_x = chart_left + 5.0;
    for state in labels {
        if let Some(&y) = state_y.get(state) {
            cv.text(
                state_label_x,
                robust_state_baseline(y, state_fs),
                state,
                state_fs,
                font_color,
                false,
            );
        }
    }
    for seg in &track.segments {
        if seg.x_end > seg.x_start {
            cv.line(seg.x_start, seg.y, seg.x_end, seg.y, line_color, 2.0, None);
        }
    }
    for pair in track.segments.windows(2) {
        let prev = &pair[0];
        let curr = &pair[1];
        if (prev.y - curr.y).abs() < f64::EPSILON {
            continue;
        }
        cv.line(
            curr.x_start,
            prev.y.min(curr.y),
            curr.x_start,
            prev.y.max(curr.y),
            line_color,
            2.0,
            None,
        );
    }
}

fn concise_state_label_baseline(track: &TimingTrackLayout, state_fs: f64) -> f64 {
    let center_y = track.y + track.height - 22.0;
    let line_height = super::font_metrics::line_height("SansSerif", state_fs, true, false);
    let ascent = super::font_metrics::ascent("SansSerif", state_fs, true, false);
    center_y - line_height * 0.5 + ascent
}

fn render_concise_track(
    cv: &mut Canvas,
    track: &TimingTrackLayout,
    fill_color: &str,
    line_color: &str,
    font_color: &str,
    state_fs: f64,
) {
    let center_y = track.y + track.height - 22.0;
    let top = center_y - CONCISE_RIBBON_HEIGHT * 0.5;
    let bottom = center_y + CONCISE_RIBBON_HEIGHT * 0.5;
    let label_y = concise_state_label_baseline(track, state_fs);
    let mut label_positions: Vec<(String, f64)> = Vec::new();
    for (index, seg) in track.segments.iter().enumerate() {
        let len = seg.x_end - seg.x_start;
        if len <= 0.0 {
            continue;
        }
        if index == 0 && track.segments.len() == 1 {
            let d = format!(
                "M{} {} L{} {} L{} {} L{} {} Z",
                seg.x_start, top, seg.x_end, top, seg.x_end, bottom, seg.x_start, bottom
            );
            cv.path(d, fill_color, line_color, 1.5);
        } else if index == 0 {
            let pts = [
                (seg.x_start + CONCISE_SHAPE_DELTA, top),
                (seg.x_end - CONCISE_SHAPE_DELTA, top),
                (seg.x_end, center_y),
                (seg.x_end - CONCISE_SHAPE_DELTA, bottom),
                (seg.x_start + CONCISE_SHAPE_DELTA, bottom),
                (seg.x_start, center_y),
            ];
            cv.polygon(&pts, fill_color, line_color, 1.5);
        } else if index + 1 == track.segments.len() {
            let pts = [
                (seg.x_start + CONCISE_SHAPE_DELTA, top),
                (seg.x_end, top),
                (seg.x_end, bottom),
                (seg.x_start + CONCISE_SHAPE_DELTA, bottom),
                (seg.x_start, center_y),
            ];
            cv.polygon(&pts, fill_color, fill_color, 1.5);
            let d = format!(
                "M{},{} L{},{} L{},{} L{},{} L{},{}",
                seg.x_end,
                top,
                seg.x_start + CONCISE_SHAPE_DELTA,
                top,
                seg.x_start,
                center_y,
                seg.x_start + CONCISE_SHAPE_DELTA,
                bottom,
                seg.x_end,
                bottom
            );
            cv.path(d, fill_color, line_color, 1.5);
        } else {
            let pts = [
                (seg.x_start + CONCISE_SHAPE_DELTA, top),
                (seg.x_end - CONCISE_SHAPE_DELTA, top),
                (seg.x_end, center_y),
                (seg.x_end - CONCISE_SHAPE_DELTA, bottom),
                (seg.x_start + CONCISE_SHAPE_DELTA, bottom),
                (seg.x_start, center_y),
            ];
            cv.polygon(&pts, fill_color, line_color, 1.5);
        }
        let text_width =
            super::font_metrics::text_width(&seg.state, "SansSerif", state_fs, true, false);
        let text_x = if index + 1 == track.segments.len() {
            seg.x_start + CONCISE_SHAPE_DELTA
        } else {
            (seg.x_start + seg.x_end) * 0.5 - text_width * 0.5
        };
        label_positions.push((seg.state.clone(), text_x));
    }
    for (state, text_x) in label_positions {
        cv.text(text_x, label_y, &state, state_fs, font_color, true);
    }
}

fn arrow_head_points(from_x: f64, from_y: f64, to_x: f64, to_y: f64) -> Option<[(f64, f64); 3]> {
    let dx = to_x - from_x;
    let dy = to_y - from_y;
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 {
        return None;
    }
    let angle = dx.atan2(dy);
    let delta = 20.0_f64.to_radians();
    let radius = 8.0;
    let p1 = (
        to_x - (angle + delta).sin() * radius,
        to_y - (angle + delta).cos() * radius,
    );
    let p2 = (
        to_x - (angle - delta).sin() * radius,
        to_y - (angle - delta).cos() * radius,
    );
    Some([p1, p2, (to_x, to_y)])
}

fn render_message(
    cv: &mut Canvas,
    msg: &TimingMsgLayout,
    arrow_color: &str,
    font_color: &str,
    arrow_fs: f64,
) {
    cv.line(
        msg.from_x,
        msg.from_y,
        msg.to_x,
        msg.to_y,
        arrow_color,
        1.5,
        None,
    );
    let Some([p1, p2, p3]) = arrow_head_points(msg.from_x, msg.from_y, msg.to_x, msg.to_y) else {
        return;
    };
    cv.polygon(&[p1, p2, p3], arrow_color, arrow_color, 1.5);
    if !msg.label.is_empty() {
        let mut text_y = (p1.1 + p2.1) * 0.5;
        if msg.from_y < msg.to_y {
            text_y -= super::font_metrics::line_height("SansSerif", arrow_fs, false, false);
        }
        let text_x = (p1.0 + p2.0) * 0.5;
        let baseline =
            text_y + super::font_metrics::ascent("SansSerif", arrow_fs, false, false);
        cv.text(text_x, baseline, &msg.label, arrow_fs, font_color, false);
    }
}

fn render_constraint(
    cv: &mut Canvas,
    c: &TimingConstraintLayout,
    line_color: &str,
    font_color: &str,
    constraint_fs: f64,
) {
    cv.line(
        c.x_start, c.y, c.x_end, c.y, line_color, 1.5, None,
    );
    for (tip_x, dir) in [(c.x_start, 1.0_f64), (c.x_end, -1.0_f64)] {
        let pts = [
            (tip_x + dir * 8.0, c.y + 4.0),
            (tip_x + dir * 8.0, c.y - 4.0),
            (tip_x, c.y),
        ];
        cv.polygon(&pts, line_color, line_color, 1.0);
    }
    let text_width =
        super::font_metrics::text_width(&c.label, "SansSerif", constraint_fs, false, false);
    let text_x = c.x_start + (c.x_end - c.x_start - text_width) * 0.5;
    let baseline = c.y
        - (super::font_metrics::line_height("SansSerif", constraint_fs, false, false) + 5.0)
        + super::font_metrics::ascent("SansSerif", constraint_fs, false, false);
    cv.text(text_x, baseline, &c.label, constraint_fs, font_color, false);
}

fn render_time_axis(cv: &mut Canvas, axis: &TimingTimeAxis, font_color: &str, axis_fs: f64) {
    for tick in &axis.grid_ticks {
        cv.line(tick.x, axis.y, tick.x, axis.y + 5.0, AXIS_LINE_COLOR, 2.0, None);
    }
    if let (Some(first), Some(last)) = (axis.grid_ticks.first(), axis.grid_ticks.last()) {
        cv.line(first.x, axis.y, last.x, axis.y, AXIS_LINE_COLOR, 2.0, None);
    }
    for tick in &axis.ticks {
        let ly = axis.y + 6.0 + super::font_metrics::ascent("SansSerif", axis_fs, false, false);
        let text_width =
            super::font_metrics::text_width(&tick.label, "SansSerif", axis_fs, false, false);
        cv.text(
            tick.x - text_width * 0.5,
            ly,
            &tick.label,
            axis_fs,
            font_color,
            false,
        );
    }
}

fn render_note(cv: &mut Canvas, note: &TimingNoteLayout, font_color: &str, note_fs: f64) {
    if let Some((x1, y1, x2, y2)) = note.connector {
        cv.line(x1, y1, x2, y2, NOTE_BORDER, 0.5, Some("4,4"));
    }
    let fold_x = note.x + note.width - NOTE_FOLD;
    let fold_y = note.y + NOTE_FOLD;
    let x2 = note.x + note.width;
    let y2 = note.y + note.height;
    let pts = [
        (note.x, note.y),
        (fold_x, note.y),
        (x2, fold_y),
        (x2, y2),
        (note.x, y2),
    ];
    cv.polygon(&pts, NOTE_BG, NOTE_BORDER, 0.5);
    let d = format!(
        "M{},{} L{},{} L{},{}",
        fold_x, note.y, fold_x, fold_y, x2, fold_y
    );
    cv.path(d, "none", NOTE_BORDER, 0.5);
    let lc = note.text.lines().count().max(1) as f64;
    let sy = note.y + NOTE_FOLD + (note.height - lc * (note_fs + 4.0)).max(0.0) / 2.0 + note_fs;
    cv.text(note.x + 6.0, sy, &note.text, note_fs + 1.0, font_color, false);
}
