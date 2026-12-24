//! Shared `diagram -> layout -> draw` lowering (T-080).
//!
//! Every text frontend parses into `diagram.*` (plus dialect feature ops),
//! then uses this single lowering: the shared layout-engine contract turns
//! the diagram module into a `LayoutResult`/`layout.*` module, and the shared
//! materializer emits a verified `draw.scene` from the semantic module plus
//! layout geometry.  Label sizes go through the shared `TextMetrics` service.

use crate::common::text_metrics::measure_label_lines;
use crate::dialect_profile::{DialectProfile, DialectTextMetrics};
use crate::frontends::common::DrawBuilder;
use crate::gvc::Engine;
use crate::layout_algorithm::GraphvizAlgorithm;
use drawing_ir::layout_engine::layout_diagram_module;
use drawing_ir::path::PathSegment;
use drawing_ir::semantics::{chart_info, table_info};
use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};
use drawing_ir::{Attr, FrontendError, Module, Operation, Type, render_svg_str};
use drawing_ir::{LayoutEngineOptions, LayoutResult, Point};
use std::collections::BTreeMap;
use std::fmt;

/// Structured failure from the shared diagram lowering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagramLoweringError {
    Layout(String),
    Draw(String),
    Render(String),
}

impl fmt::Display for DiagramLoweringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiagramLoweringError::Layout(message) => write!(f, "layout failed: {message}"),
            DiagramLoweringError::Draw(message) => {
                write!(f, "draw materialization failed: {message}")
            }
            DiagramLoweringError::Render(message) => write!(f, "SVG render failed: {message}"),
        }
    }
}

impl std::error::Error for DiagramLoweringError {}

impl DiagramLoweringError {
    pub fn into_frontend_error(self, frontend: &str) -> FrontendError {
        FrontendError::new(frontend, self.to_string())
    }
}

/// Artifacts produced by the shared lowering.
#[derive(Clone, Debug, PartialEq)]
pub struct LoweredDiagram {
    pub layout: LayoutResult,
    pub layout_module: Module,
    pub draw_module: Module,
}

/// Default engine for a compiled feature set: prefer the layered engines that
/// match the frontend profiles, then fall back to the Graphviz core engines.
pub fn default_layout_engine() -> Option<Engine> {
    for name in [
        "dagre",
        "tala",
        "dot",
        "neato",
        "fdp",
        "sfdp",
        "twopi",
        "circo",
        "osage",
        "patchwork",
        "layered",
        "elk-layered",
    ] {
        if let Some(engine) = Engine::parse(name) {
            return Some(engine);
        }
    }
    None
}

fn sanitize_attr(attr: &Attr) -> (Attr, bool) {
    match attr {
        Attr::Str(value) => {
            if value.chars().all(|ch| ch as u32 <= 0xFF) {
                (attr.clone(), false)
            } else {
                let sanitized: String = value
                    .chars()
                    .map(|ch| if ch as u32 <= 0xFF { ch } else { '?' })
                    .collect();
                (Attr::Str(sanitized), true)
            }
        }
        Attr::Array(items) => {
            let mut changed = false;
            let out = items
                .iter()
                .map(|item| {
                    let (value, did) = sanitize_attr(item);
                    changed |= did;
                    value
                })
                .collect();
            (Attr::Array(out), changed)
        }
        Attr::Dict(map) => {
            let mut changed = false;
            let out = map
                .iter()
                .map(|(key, value)| {
                    let (value, did) = sanitize_attr(value);
                    changed |= did;
                    (key.clone(), value)
                })
                .collect();
            (Attr::Dict(out), changed)
        }
        other => (other.clone(), false),
    }
}

fn sanitize_ops(ops: &[Operation]) -> (Vec<Operation>, bool) {
    let mut changed = false;
    let out = ops
        .iter()
        .map(|op| {
            let mut next = op.clone();
            let mut op_changed = false;
            next.attrs = next
                .attrs
                .iter()
                .map(|(key, value)| {
                    let (value, did) = sanitize_attr(value);
                    op_changed |= did;
                    (key.clone(), value)
                })
                .collect();
            changed |= op_changed;
            next.regions = next
                .regions
                .iter()
                .map(|region| {
                    let (ops, did) = sanitize_ops(&region.ops);
                    changed |= did;
                    drawing_ir::Region { ops }
                })
                .collect();
            next
        })
        .collect();
    (out, changed)
}

fn layout_input_module(module: &Module) -> Option<Module> {
    let (ops, changed) = sanitize_ops(&module.ops);
    changed.then(|| Module::new(ops))
}

/// Dialect rendering profile inferred from the verified document header.
pub fn profile_for_module(module: &Module) -> DialectProfile {
    let Some(document) = module.ops.iter().find(|op| op.name == "diagram.document") else {
        return DialectProfile::Graphviz;
    };
    let id = attr_str_opt(document, "source_frontend")
        .or_else(|| attr_str_opt(document, "kind"))
        .unwrap_or("");
    DialectProfile::for_frontend(id)
}

/// Preferred layout engine for a dialect profile.
pub fn layout_engine_for(profile: DialectProfile) -> Option<Engine> {
    profile.engine()
}

/// Run the shared `diagram -> layout -> draw` lowering.
pub fn lower_diagram_module(
    module: &Module,
    engine: Engine,
    options: &LayoutEngineOptions,
) -> Result<LoweredDiagram, DiagramLoweringError> {
    lower_diagram_module_with_profile(module, engine, options, profile_for_module(module))
}

/// Run the shared `diagram -> layout -> draw` lowering with an explicit
/// dialect profile (font metrics, theme defaults and shape vocabulary).
pub fn lower_diagram_module_with_profile(
    module: &Module,
    engine: Engine,
    options: &LayoutEngineOptions,
    profile: DialectProfile,
) -> Result<LoweredDiagram, DiagramLoweringError> {
    let driver = GraphvizAlgorithm::new(engine);
    let layout_input = layout_input_module(module);
    let layout_module_source = layout_input.as_ref().unwrap_or(module);
    let output = layout_diagram_module(&driver, layout_module_source, options, None)
        .map_err(|err| DiagramLoweringError::Layout(err.to_string()))?;
    let draw_module = materialize_diagram_draw_with_profile(module, &output.result, profile)?;
    Ok(LoweredDiagram {
        layout: output.result,
        layout_module: output.layout_module,
        draw_module,
    })
}

/// Lower and render a verified diagram module to SVG through the shared
/// DrawIR renderer.
pub fn render_diagram_svg(module: &Module, engine: Engine) -> Result<String, DiagramLoweringError> {
    let lowered = lower_diagram_module(module, engine, &LayoutEngineOptions::default())?;
    render_svg_str(&lowered.draw_module)
        .map_err(|err| DiagramLoweringError::Render(err.to_string()))
}

fn collect_ops<'a>(ops: &'a [Operation], out: &mut Vec<&'a Operation>) {
    for op in ops {
        out.push(op);
        for region in &op.regions {
            collect_ops(&region.ops, out);
        }
    }
}

fn attr_str_opt<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn op_style<'a>(op: &'a Operation, key: &str) -> Option<&'a Attr> {
    let Attr::Dict(style) = op.attrs.get("style")? else {
        return None;
    };
    style.get(key)
}

fn style_color_cow<'a>(op: &'a Operation, key: &str) -> Option<std::borrow::Cow<'a, str>> {
    op_style(op, key).and_then(|value| match value {
        Attr::Str(text) if !text.is_empty() => Some(std::borrow::Cow::Borrowed(text.as_str())),
        Attr::Float(n) if n.is_finite() => Some(std::borrow::Cow::Owned(format_f64(*n))),
        Attr::Int(n) => Some(std::borrow::Cow::Owned(n.to_string())),
        _ => None,
    })
}

fn style_f64(op: &Operation, key: &str) -> Option<f64> {
    match op_style(op, key)? {
        Attr::Float(n) if n.is_finite() => Some(*n),
        Attr::Int(n) => Some(*n as f64),
        Attr::Str(text) => {
            let trimmed = text.trim().trim_end_matches("px").trim();
            trimmed.parse::<f64>().ok().filter(|n| n.is_finite())
        }
        _ => None,
    }
}

fn style_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op_style(op, key)? {
        Attr::Str(text) => Some(text.as_str()),
        _ => None,
    }
}

fn style_bold(op: &Operation, default: bool) -> bool {
    match op_style(op, "font-weight") {
        Some(Attr::Str(v)) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "bold" | "700" | "800" | "900"
        ),
        Some(Attr::Int(v)) => *v >= 600,
        _ => default,
    }
}

fn format_f64(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn attr_dict<'a>(op: &'a Operation, key: &str) -> Option<&'a BTreeMap<String, Attr>> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

fn geom_f64(geom: &BTreeMap<String, Attr>, key: &str) -> Option<f64> {
    match geom.get(key) {
        Some(Attr::Float(n)) if n.is_finite() => Some(*n),
        Some(Attr::Int(n)) => Some(*n as f64),
        _ => None,
    }
}

fn label_lines(op: &Operation) -> Vec<String> {
    let label = attr_str_opt(op, "label").unwrap_or("");
    let mut lines: Vec<String> = if label.is_empty() {
        Vec::new()
    } else {
        label.split('\n').map(str::to_string).collect()
    };
    for field in drawing_ir::semantics::entity_fields(op) {
        lines.push(match (&field.ty, &field.raw) {
            (Some(ty), _) if !ty.is_empty() => format!("{}: {ty}", field.name),
            _ => field.name.clone(),
        });
    }
    for member in drawing_ir::semantics::class_members(op) {
        if let Some(raw) = &member.raw {
            lines.push(raw.clone());
        } else if let Some(name) = &member.name {
            match &member.ty {
                Some(ty) if !ty.is_empty() => lines.push(format!("{name}: {ty}")),
                _ => lines.push(name.clone()),
            }
        }
    }
    lines
}

fn line_segments(points: &[Point]) -> Vec<PathSegment> {
    let mut segments = Vec::new();
    for (index, point) in points.iter().enumerate() {
        if index == 0 {
            segments.push(PathSegment::new('M', vec![point.x, point.y]));
        } else {
            segments.push(PathSegment::new('L', vec![point.x, point.y]));
        }
    }
    segments
}

fn content_frame(
    builder: &mut DrawBuilder,
    index: usize,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    lines: &[String],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font: &FontSpec,
    theme: &crate::dialect_profile::DialectTheme,
) {
    builder.shape(
        format!("content-shape-{index}"),
        x,
        y,
        width,
        height,
        theme.fill,
        theme.stroke,
    );
    let extent = measure_label_lines(metrics, font, lines);
    let _ = builder.text_styled(
        format!("content-text-{index}"),
        x + 8.0,
        y + 4.0 + extent.ascent,
        lines,
        "start",
        theme.font_size,
        theme.text_color,
        Some(theme.font_family),
        theme.text_bold,
    );
}

#[allow(clippy::too_many_arguments)]
fn materialize_table(
    op: &Operation,
    index: &mut usize,
    cursor_y: &mut f64,
    start_x: f64,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font: &FontSpec,
    builder: &mut DrawBuilder,
    theme: &crate::dialect_profile::DialectTheme,
) -> f64 {
    let Some(info) = table_info(op) else {
        return start_x;
    };
    let table_id = attr_str_opt(op, "id").unwrap_or("table").to_string();
    let ncols = info
        .columns
        .len()
        .max(info.rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);
    if let Some(caption) = info.caption.filter(|c| !c.is_empty()) {
        let extent = measure_label_lines(metrics, font, std::slice::from_ref(&caption));
        let _ = builder.text_styled(
            format!("table-caption:{}", table_id),
            start_x,
            *cursor_y + extent.ascent,
            &[caption],
            "start",
            theme.font_size,
            theme.text_color,
            Some(theme.font_family),
            theme.text_bold,
        );
        *cursor_y += extent.height + 4.0;
    }
    let mut rows: Vec<(Vec<String>, bool)> = Vec::new();
    if info.header && !info.columns.is_empty() {
        rows.push((info.columns.iter().map(|c| c.name.clone()).collect(), true));
    }
    for row in &info.rows {
        let mut padded = row.clone();
        padded.resize(ncols, String::new());
        rows.push((padded, false));
    }
    if rows.is_empty() && !info.columns.is_empty() {
        rows.push((info.columns.iter().map(|c| c.name.clone()).collect(), true));
    }
    let mut col_w = vec![60.0f64; ncols];
    for (cells, _) in &rows {
        for (c, cell) in cells.iter().enumerate().take(ncols) {
            let extent = measure_label_lines(metrics, font, std::slice::from_ref(cell));
            col_w[c] = col_w[c].max((extent.width + 16.0).max(60.0));
        }
    }
    let row_h = measure_label_lines(metrics, font, &["Mg".to_string()]).height + 8.0;
    let table_top = *cursor_y;
    for (r, (cells, header)) in rows.iter().enumerate() {
        let y = table_top + r as f64 * row_h;
        let mut x = start_x;
        for (c, cell) in cells.iter().enumerate() {
            let w = col_w[c];
            let fill = if *header { "#eef2f7" } else { "#ffffff" };
            builder.shape(
                format!("table-cell:{}:{r}:{c}", table_id),
                x,
                y,
                w,
                row_h,
                fill,
                theme.stroke,
            );
            if !cell.is_empty() {
                let extent = measure_label_lines(metrics, font, std::slice::from_ref(cell));
                let _ = builder.text_styled(
                    format!("table-text:{}:{r}:{c}", table_id),
                    x + w / 2.0,
                    y + (row_h - extent.height) / 2.0 + extent.ascent,
                    std::slice::from_ref(cell),
                    "middle",
                    theme.font_size,
                    theme.text_color,
                    Some(theme.font_family),
                    theme.text_bold,
                );
            }
            x += w;
        }
    }
    let total_w: f64 = col_w.iter().sum();
    *cursor_y = table_top + rows.len() as f64 * row_h;
    if let Some(notes) = info.notes.filter(|n| !n.is_empty()) {
        let extent = measure_label_lines(metrics, font, std::slice::from_ref(&notes));
        let _ = builder.text_styled(
            format!("table-notes:{}", table_id),
            start_x,
            *cursor_y + extent.ascent + 4.0,
            &[notes],
            "start",
            (theme.font_size - 2.0).max(1.0),
            theme.text_color,
            Some(theme.font_family),
            theme.text_bold,
        );
        *cursor_y += extent.height + 4.0;
    }
    *index += 1;
    start_x + total_w
}

struct ContentLayout {
    width: f64,
    height: f64,
    exact_canvas: Option<(f64, f64)>,
}

fn plantuml_text_profile(
    op: &Operation,
    profile: DialectProfile,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    let kind = attr_str_opt(op, "text_kind")?.trim().to_ascii_lowercase();
    let id = attr_str_opt(op, "id").unwrap_or("text");
    let content = attr_str_opt(op, "content").unwrap_or("");
    let metrics = profile.metrics();
    match kind.as_str() {
        "math" | "latex" => {
            let display = content.trim().replace(' ', "\u{a0}");
            let measure = metrics.measure_with_family(&display, "Monospaced", 14.0, false, false);
            let layout_w = 5.0 + measure.width + 1.0;
            let layout_h = 5.0 + measure.height - 1.0;
            let _ = builder.text_styled(
                format!("plantuml-text:{id}"),
                5.0,
                5.0 + measure.ascent,
                &[display],
                "start",
                14.0,
                "#000000",
                Some("monospace"),
                false,
            );
            Some((
                ((layout_w + 1.0) as i32 as f64).max(10.0),
                ((layout_h + 1.0) as i32 as f64).max(10.0),
            ))
        }
        "def" => {
            let display = content.trim();
            let measure = metrics.measure_with_family(display, "SansSerif", 14.0, false, false);
            let layout_w = measure.width + 1.0;
            let layout_h = measure.height - 1.0;
            let _ = builder.text_styled(
                format!("plantuml-text:{id}"),
                0.0,
                measure.ascent,
                &[display.to_string()],
                "start",
                14.0,
                "#000000",
                Some("sans-serif"),
                false,
            );
            Some((
                ((layout_w + 1.0) as i32 as f64).max(10.0),
                ((layout_h + 1.0) as i32 as f64).max(10.0),
            ))
        }
        "creole" => {
            let bullet_radius = 2.5;
            let bullet_dim_w = 12.0;
            let bullet_dim_h = 5.0;
            let bullet_starting_altitude = -5.0;
            let bullet_dx = 3.0;
            let text_limit_footprint = 1.5;
            let mut y_top = 0.0f64;
            let mut max_x = 0.0f64;
            let mut max_y = 0.0f64;
            let mut index = 0usize;
            for line in content.lines() {
                let t = line.trim();
                if t.is_empty() {
                    continue;
                }
                let heading_level = t.chars().take_while(|&c| c == '=').count();
                if heading_level > 0 && heading_level <= 5 {
                    let text = t[heading_level..].trim();
                    if text.is_empty() {
                        continue;
                    }
                    let fs = match heading_level {
                        1 => 18.0,
                        2 => 16.0,
                        _ => 14.0,
                    };
                    let measure = metrics.measure_with_family(text, "Serif", fs, true, false);
                    let baseline = y_top + measure.ascent;
                    let _ = builder.text_styled(
                        format!("plantuml-creole:{id}:{index}"),
                        0.0,
                        baseline,
                        &[text.to_string()],
                        "start",
                        fs,
                        "#000000",
                        Some("Serif"),
                        true,
                    );
                    max_x = max_x.max(measure.width);
                    max_y = max_y.max(baseline + text_limit_footprint);
                    y_top += measure.height;
                    index += 1;
                    continue;
                }
                let bullet_level = t.chars().take_while(|&c| c == '*').count();
                if bullet_level > 0 {
                    let text = t[bullet_level..].trim();
                    let measure = metrics.measure_with_family(text, "Serif", 14.0, false, false);
                    let bullet_atom_y =
                        y_top + measure.height - (bullet_dim_h - bullet_starting_altitude);
                    let cx = bullet_dx + bullet_radius;
                    let cy = bullet_atom_y + bullet_radius;
                    let baseline = y_top + measure.ascent;
                    builder.shape_typed(
                        format!("plantuml-bullet:{id}:{index}"),
                        "ellipse",
                        cx - bullet_radius,
                        cy - bullet_radius,
                        bullet_radius * 2.0,
                        bullet_radius * 2.0,
                        "#000000",
                        "none",
                        0.0,
                    );
                    let _ = builder.text_styled(
                        format!("plantuml-creole:{id}:{index}"),
                        bullet_dim_w,
                        baseline,
                        &[text.to_string()],
                        "start",
                        14.0,
                        "#000000",
                        Some("Serif"),
                        false,
                    );
                    max_x = max_x.max(bullet_dim_w + measure.width);
                    max_y = max_y
                        .max(baseline + text_limit_footprint)
                        .max(bullet_atom_y + bullet_dim_h - 1.0);
                    y_top += measure.height;
                    index += 1;
                    continue;
                }
                let measure = metrics.measure_with_family(t, "Serif", 14.0, false, false);
                let baseline = y_top + measure.ascent;
                let _ = builder.text_styled(
                    format!("plantuml-creole:{id}:{index}"),
                    0.0,
                    baseline,
                    &[t.to_string()],
                    "start",
                    14.0,
                    "#000000",
                    Some("Serif"),
                    false,
                );
                max_x = max_x.max(measure.width);
                max_y = max_y.max(baseline + text_limit_footprint);
                y_top += measure.height;
                index += 1;
            }
            let layout_w = max_x + 1.0;
            let layout_h = max_y + 1.0;
            Some((
                ((layout_w + 1.0) as i32 as f64).max(10.0),
                ((layout_h + 1.0) as i32 as f64).max(10.0),
            ))
        }
        _ => None,
    }
}

fn plantuml_title_profile(
    ops: &[&Operation],
    profile: DialectProfile,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    if ops.iter().any(|op| {
        matches!(
            op.name.as_str(),
            "diagram.node"
                | "diagram.cluster"
                | "diagram.edge"
                | "diagram.text"
                | "diagram.table"
                | "diagram.chart"
        )
    }) {
        return None;
    }
    if let Some(extension) = ops.iter().find(|op| op.name == "plantuml.extension") {
        let map = attr_dict(extension, "extension")?;
        if attr_str_opt_from(map, "diagram_kind") == Some("dot") {
            return Some((100.0, 100.0));
        }
    }
    let metadata = ops
        .iter()
        .find(|op| op.name == "plantuml.metadata")
        .and_then(|op| attr_dict(op, "metadata"))?;
    let title = attr_str_opt_from(metadata, "title")?;
    let lines: Vec<String> = title.split('\n').map(str::to_string).collect();
    let metrics = profile.metrics();
    let mut max_w = 0.0f64;
    let mut line_h = 0.0f64;
    for line in &lines {
        let m = metrics.measure_with_family(line, "SansSerif", 14.0, true, false);
        max_w = max_w.max(m.width);
        line_h = m.height;
    }
    let text_h = line_h * lines.len().max(1) as f64;
    let bordered_w = max_w + 2.0 * 5.0 + 1.0;
    let bordered_h = text_h + 2.0 * 5.0 + 1.0;
    let title_w = bordered_w + 2.0 * 5.0;
    let title_h = bordered_h + 2.0 * 5.0;
    let canvas_w = ((title_w + 1.0 + 5.0) as i32 as f64 + 1.0).max(10.0);
    let canvas_h = ((title_h + 1.0 + 5.0) as i32 as f64 + 1.0).max(10.0);
    let ascent = metrics
        .measure_with_family("", "SansSerif", 14.0, true, false)
        .ascent;
    let _ = builder.text_styled(
        "plantuml-title".to_string(),
        10.0,
        5.0 + 5.0 + ascent,
        &lines,
        "start",
        14.0,
        "#000000",
        Some("sans-serif"),
        true,
    );
    Some((canvas_w, canvas_h))
}

fn attr_str_opt_from<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn materialize_non_graph(
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font: &FontSpec,
    builder: &mut DrawBuilder,
    start_y: f64,
    profile: DialectProfile,
) -> Option<ContentLayout> {
    let theme = profile.theme();
    if let Some((w, h)) = plantuml_title_profile(ops, profile, builder) {
        return Some(ContentLayout {
            width: w,
            height: h,
            exact_canvas: Some((w, h)),
        });
    }
    let mut cursor_y = start_y;
    let mut max_right = 1.0f64;
    let mut index = 0usize;
    let mut emitted = false;
    let mut exact_canvas: Option<(f64, f64)> = None;
    for op in ops {
        let mut lines: Vec<String> = Vec::new();
        let mut title: Option<String> = None;
        match op.name.as_str() {
            "diagram.table" => {
                let right = materialize_table(
                    op,
                    &mut index,
                    &mut cursor_y,
                    start_y,
                    metrics,
                    font,
                    builder,
                    &theme,
                );
                max_right = max_right.max(right);
                cursor_y += 8.0;
                emitted = true;
                continue;
            }
            "diagram.chart" => {
                if let Some(chart) = chart_info(op) {
                    title = Some(chart.title.unwrap_or_else(|| chart.kind.clone()));
                    if !chart.categories.is_empty() {
                        lines.push(chart.categories.join(", "));
                    }
                    for series in chart.series {
                        if let Some(name) = series.name {
                            lines.push(name);
                        }
                    }
                    for slice in chart.slices {
                        lines.push(slice.label);
                    }
                }
            }
            "diagram.text" => {
                if let Some((w, h)) = plantuml_text_profile(op, profile, builder) {
                    exact_canvas = Some(match exact_canvas {
                        Some((ew, eh)) => (ew.max(w), eh.max(h)),
                        None => (w, h),
                    });
                    max_right = max_right.max(w);
                    cursor_y = cursor_y.max(h);
                    emitted = true;
                    index += 1;
                    continue;
                }
                let content = attr_str_opt(op, "content").unwrap_or("");
                lines.extend(content.lines().take(16).map(str::to_string));
            }
            _ => continue,
        }
        if let Some(title) = title
            && !title.is_empty()
        {
            lines.insert(0, title);
        }
        if lines.is_empty() {
            continue;
        }
        let extent = measure_label_lines(metrics, font, &lines);
        let width = extent.width + 16.0;
        let height = extent.height + 8.0;
        let x = 8.0;
        let y = cursor_y;
        content_frame(
            builder, index, x, y, width, height, &lines, metrics, font, &theme,
        );
        max_right = max_right.max(x + width);
        cursor_y += height + 8.0;
        index += 1;
        emitted = true;
    }
    emitted.then_some(ContentLayout {
        width: if let Some((w, _)) = exact_canvas {
            w
        } else {
            max_right + 8.0
        },
        height: if let Some((_, h)) = exact_canvas {
            h
        } else {
            (cursor_y + 8.0).max(1.0)
        },
        exact_canvas,
    })
}

fn emit_explicit_shape(
    builder: &mut DrawBuilder,
    id: String,
    geom: &BTreeMap<String, Attr>,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
    shape: &str,
) {
    let mut geometry = geom.clone();
    geometry.insert("shape".to_string(), Attr::str(shape));
    let mut op = Operation::new("draw.shape")
        .with_attr("id", Attr::str(id))
        .with_attr("geometry", Attr::Dict(geometry))
        .with_attr(
            "stroke",
            Attr::dict([
                ("color", Attr::str(stroke)),
                ("width", Attr::float(stroke_width)),
            ]),
        );
    if fill != "none" {
        op = op.with_attr(
            "fill",
            Attr::dict([("kind", Attr::str("solid")), ("color", Attr::str(fill))]),
        );
    }
    builder.push(op, "draw.shape");
}

/// Materialize a verified DrawIR `draw.scene` from a diagram module and its
/// legal layout result.
pub fn materialize_diagram_draw(
    module: &Module,
    layout: &LayoutResult,
) -> Result<Module, DiagramLoweringError> {
    materialize_diagram_draw_with_profile(module, layout, profile_for_module(module))
}

/// Materialize a verified DrawIR `draw.scene` using an explicit dialect
/// profile (theme defaults, font metrics and profile text lowering).
pub fn materialize_diagram_draw_with_profile(
    module: &Module,
    layout: &LayoutResult,
    profile: DialectProfile,
) -> Result<Module, DiagramLoweringError> {
    drawing_ir::verify_at_boundary(module).map_err(|errors| {
        DiagramLoweringError::Draw(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let mut node_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    let mut cluster_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    let mut edge_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    for op in &ops {
        let id = attr_str_opt(op, "id");
        match op.name.as_str() {
            "diagram.node" => {
                if let Some(id) = id {
                    node_ops.insert(id.to_string(), op);
                }
            }
            "diagram.cluster" => {
                if let Some(id) = id {
                    cluster_ops.insert(id.to_string(), op);
                }
            }
            "diagram.edge" => {
                if let Some(id) = id {
                    edge_ops.insert(id.to_string(), op);
                }
            }
            _ => {}
        }
    }

    let document = ops.iter().find(|op| op.name == "diagram.document").copied();
    let doc_metadata = document.and_then(|op| attr_dict(op, "metadata")).cloned();
    let theme = profile.theme();
    let metrics = MemoizedMetrics::new(profile.metrics());
    let font = FontSpec::new(theme.font_family, theme.font_size, theme.text_bold, false)
        .map_err(|err| DiagramLoweringError::Draw(err.to_string()))?;
    let mut builder = DrawBuilder::new(0);
    let mut max_x = 1.0f64;
    let mut max_y = 1.0f64;

    let content = materialize_non_graph(&ops, &metrics, &font, &mut builder, 8.0, profile);
    let exact_canvas = content.as_ref().and_then(|layout| layout.exact_canvas);
    if let Some(layout) = &content {
        max_x = max_x.max(layout.width);
        max_y = max_y.max(layout.height);
    }
    let graph_dy = content
        .as_ref()
        .map(|layout| layout.height + 8.0)
        .unwrap_or(0.0);

    for cluster in &layout.clusters {
        let op = cluster_ops.get(&cluster.id).copied();
        let label = op.and_then(|op| attr_str_opt(op, "label"));
        let y = cluster.y + graph_dy;
        let fill = op.and_then(|op| style_color_cow(op, "fill"));
        let fill = fill.as_deref().unwrap_or(theme.fill);
        let stroke = op.and_then(|op| style_color_cow(op, "stroke"));
        let stroke = stroke.as_deref().unwrap_or(theme.stroke);
        builder.shape_typed(
            format!("cluster-shape:{}", cluster.id),
            "rect",
            cluster.x,
            y,
            cluster.width.max(1.0),
            cluster.height.max(1.0),
            fill,
            stroke,
            1.0,
        );
        max_x = max_x.max(cluster.x + cluster.width);
        max_y = max_y.max(y + cluster.height);
        if let Some(label) = label.filter(|l| !l.is_empty()) {
            let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
            let extent = measure_label_lines(&metrics, &font, &lines);
            let (lx, ly) = cluster
                .label_pos
                .map(|p| (p.x, p.y + graph_dy))
                .unwrap_or((cluster.x + 4.0, y + 4.0 + extent.ascent));
            let _ = builder.text_styled(
                format!("cluster-label:{}", cluster.id),
                lx,
                ly,
                &lines,
                "start",
                theme.font_size,
                theme.text_color,
                Some(theme.font_family),
                theme.text_bold,
            );
        }
    }

    let mut node_boxes: BTreeMap<String, (f64, f64, f64, f64)> = BTreeMap::new();
    for node in &layout.nodes {
        let op = node_ops.get(&node.id).copied();
        let lines = op.map(label_lines).unwrap_or_default();
        let geom = op.and_then(|op| attr_dict(op, "geometry"));
        let raw_shape = op
            .and_then(|op| attr_str_opt(op, "shape"))
            .or_else(|| {
                geom.as_ref().and_then(|map| match map.get("shape") {
                    Some(Attr::Str(s)) => Some(s.as_str()),
                    _ => None,
                })
            })
            .unwrap_or("rect");
        let style_font_size = op.and_then(|op| style_f64(op, "font-size"));
        let font_size = style_font_size
            .filter(|v| *v > 0.0)
            .unwrap_or(theme.font_size);
        let font_family = op
            .and_then(|op| style_str(op, "font-family"))
            .unwrap_or(theme.font_family);
        let text_bold = op.map_or(theme.text_bold, |op| style_bold(op, theme.text_bold));
        let text_color = op.and_then(|op| {
            style_color_cow(op, "font-color").or_else(|| style_color_cow(op, "color"))
        });
        let text_color = text_color.as_deref().unwrap_or(theme.text_color);
        let text_font = FontSpec::new(font_family, font_size, text_bold, false)
            .map_err(|err| DiagramLoweringError::Draw(err.to_string()))?;

        if raw_shape.eq_ignore_ascii_case("text") {
            let center_x = geom
                .as_ref()
                .and_then(|map| geom_f64(map, "x"))
                .unwrap_or(node.x);
            let center_y = geom
                .as_ref()
                .and_then(|map| geom_f64(map, "y"))
                .unwrap_or(node.y);
            let extent = measure_label_lines(&metrics, &text_font, &lines);
            let width = geom
                .as_ref()
                .and_then(|map| geom_f64(map, "width"))
                .filter(|w| *w > 0.0)
                .unwrap_or(extent.width + 16.0);
            let height = geom
                .as_ref()
                .and_then(|map| geom_f64(map, "height"))
                .filter(|h| *h > 0.0)
                .unwrap_or(extent.height + 8.0);
            node_boxes.insert(
                node.id.clone(),
                (
                    center_x - width / 2.0,
                    center_y - height / 2.0,
                    width,
                    height,
                ),
            );
            if !lines.is_empty() {
                let _ = builder.text_styled(
                    format!("node-label:{}", node.id),
                    center_x,
                    center_y - extent.height / 2.0 + extent.ascent,
                    &lines,
                    "middle",
                    font_size,
                    text_color,
                    Some(font_family),
                    text_bold,
                );
            }
            max_x = max_x.max(center_x + width / 2.0);
            max_y = max_y.max(center_y + height / 2.0);
            continue;
        }

        let extent = measure_label_lines(&metrics, &text_font, &lines);
        let explicit = geom.as_ref().and_then(|map| {
            let x = geom_f64(map, "x")?;
            let y = geom_f64(map, "y")?;
            let width = geom_f64(map, "width").unwrap_or(0.0);
            let height = geom_f64(map, "height").unwrap_or(0.0);
            Some((x, y, width, height))
        });
        let (x, y, width, height) = if let Some((x, y, w, h)) = explicit {
            let width = if w > 0.0 { w } else { node.width.max(1.0) };
            let height = if h > 0.0 { h } else { node.height.max(1.0) };
            (x, y + graph_dy, width, height)
        } else {
            let width = if node.width > 0.0 {
                node.width
            } else {
                extent.width + 16.0
            };
            let height = if node.height > 0.0 {
                node.height
            } else {
                extent.height + 8.0
            };
            (
                node.x - width / 2.0,
                node.y - height / 2.0 + graph_dy,
                width,
                height,
            )
        };
        node_boxes.insert(node.id.clone(), (x, y, width, height));
        let shape = profile.node_shape(raw_shape);
        let fill = op.and_then(|op| style_color_cow(op, "fill"));
        let fill = fill.as_deref().unwrap_or(theme.fill);
        let stroke = op.and_then(|op| style_color_cow(op, "stroke"));
        let stroke = stroke.as_deref().unwrap_or(theme.stroke);
        let stroke_width = op
            .and_then(|op| style_f64(op, "stroke-width"))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(theme.stroke_width);
        let has_custom_geometry = geom
            .as_ref()
            .is_some_and(|map| map.contains_key("points") || map.contains_key("d"))
            && matches!(shape, "polygon" | "polyline" | "line" | "path");
        if has_custom_geometry {
            let geom = geom.as_ref().expect("explicit geometry present");
            emit_explicit_shape(
                &mut builder,
                format!("node-shape:{}", node.id),
                geom,
                fill,
                stroke,
                stroke_width,
                shape,
            );
        } else {
            builder.shape_typed(
                format!("node-shape:{}", node.id),
                shape,
                x,
                y,
                width,
                height,
                fill,
                stroke,
                stroke_width,
            );
        }
        max_x = max_x.max(x + width);
        max_y = max_y.max(y + height);
        if !lines.is_empty() {
            let tx = x + width / 2.0;
            let ty = y + (height - extent.height) / 2.0 + extent.ascent;
            let _ = builder.text_styled(
                format!("node-label:{}", node.id),
                tx,
                ty,
                &lines,
                "middle",
                font_size,
                text_color,
                Some(font_family),
                text_bold,
            );
        }
    }

    for edge in &layout.edges {
        let op = edge_ops.get(&edge.id).copied();
        let mut points: Vec<Point> = edge
            .points
            .iter()
            .map(|p| Point::new(p.x, p.y + graph_dy))
            .collect();
        if points.len() < 2
            && let Some(op) = op
        {
            let ids = drawing_ir::semantics::value_id_map(module);
            if let (Some(from), Some(to)) = (
                drawing_ir::semantics::edge_endpoint_id(op, 0, &ids),
                drawing_ir::semantics::edge_endpoint_id(op, 1, &ids),
            ) && let (Some(&(fx, fy, fw, fh)), Some(&(tx, ty, tw, th))) =
                (node_boxes.get(from), node_boxes.get(to))
            {
                points = vec![
                    Point::new(fx + fw / 2.0, fy + fh / 2.0),
                    Point::new(tx + tw / 2.0, ty + th / 2.0),
                ];
            }
        }
        if points.len() < 2 {
            continue;
        }
        let stroke = op.and_then(|op| style_color_cow(op, "stroke"));
        let stroke = stroke.as_deref().unwrap_or(theme.edge_color);
        builder.path(
            format!("edge-path:{}", edge.id),
            &line_segments(&points),
            stroke,
            theme.stroke_width,
        );
        if let Some(op) = op
            && let Some(label) = attr_str_opt(op, "label").filter(|l| !l.is_empty())
        {
            let lines = vec![label.to_string()];
            let extent = measure_label_lines(&metrics, &font, &lines);
            let midpoint = edge
                .label_pos
                .map(|p| Point::new(p.x, p.y + graph_dy))
                .unwrap_or_else(|| Point::new(points[0].x, points[0].y));
            let _ = builder.text_styled(
                format!("edge-label:{}", edge.id),
                midpoint.x,
                midpoint.y - extent.height / 2.0 + extent.ascent,
                &lines,
                "middle",
                (theme.font_size - 2.0).max(1.0),
                theme.text_color,
                Some(theme.font_family),
                theme.text_bold,
            );
        }
    }

    let mut width = if layout.graph_size.x > 0.0 {
        layout.graph_size.x.max(max_x)
    } else {
        max_x
    };
    let mut height = if layout.graph_size.y > 0.0 {
        layout.graph_size.y + graph_dy
    } else {
        max_y
    };
    height = height.max(max_y);
    if let Some((ew, eh)) = exact_canvas {
        width = ew;
        height = eh;
    }
    width = width.max(1.0);
    height = height.max(1.0);
    let canvas = Attr::dict([
        ("width", Attr::float(width)),
        ("height", Attr::float(height)),
        ("unit", Attr::str("px")),
        ("viewBox", Attr::str(format!("0 0 {width} {height}"))),
    ]);
    let scene_id = builder.next;
    builder.next += 1;
    let mut scene = Operation::new("draw.scene")
        .with_attr("id", Attr::str("shared-scene"))
        .with_attr("canvas", canvas)
        .with_attr("metadata", Attr::Dict(doc_metadata.unwrap_or_default()))
        .with_region(builder.children)
        .with_result(scene_id, Type::new("draw.scene"));
    scene.span = None;
    let module = Module::new(vec![scene]);
    drawing_ir::verify_at_boundary(&module).map_err(|errors| {
        DiagramLoweringError::Draw(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    Ok(module)
}

/// Build and render an SVG from a diagram module using a caller-chosen engine.
pub fn render_diagram_svg_with_engine(
    module: &Module,
    engine: Option<Engine>,
) -> Result<String, DiagramLoweringError> {
    let profile = profile_for_module(module);
    let Some(engine) = engine.or_else(|| layout_engine_for(profile)) else {
        return Err(DiagramLoweringError::Layout(
            "no layout engine compiled into this build".to_string(),
        ));
    };
    render_diagram_svg(module, engine)
}
