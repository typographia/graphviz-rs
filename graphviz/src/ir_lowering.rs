//! Shared `diagram -> layout -> draw` lowering (T-080).
//!
//! Every text frontend parses into `diagram.*` (plus dialect feature ops),
//! then uses this single lowering: the shared layout-engine contract turns
//! the diagram module into a `LayoutResult`/`layout.*` module, and the shared
//! materializer emits a verified `draw.scene` from the semantic module plus
//! layout geometry.  Label sizes go through the shared `TextMetrics` service.

use crate::common::text_metrics::{DEFAULT_FONT_FAMILY, GraphvizTextMetrics, measure_label_lines};
use crate::frontends::common::DrawBuilder;
use crate::gvc::Engine;
use crate::layout_adapter::CgraphLayoutEngine;
use drawing_ir::layout_bridge::{LayoutEngineOptions, LayoutResult, Point};
use drawing_ir::layout_engine::layout_diagram_module;
use drawing_ir::path::PathSegment;
use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};
use drawing_ir::{Attr, FrontendError, Module, Operation, Type, render_svg_str};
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

/// Run the shared `diagram -> layout -> draw` lowering.
pub fn lower_diagram_module(
    module: &Module,
    engine: Engine,
    options: &LayoutEngineOptions,
) -> Result<LoweredDiagram, DiagramLoweringError> {
    let driver = CgraphLayoutEngine::new(engine);
    let layout_input = layout_input_module(module);
    let layout_module_source = layout_input.as_ref().unwrap_or(module);
    let output = layout_diagram_module(&driver, layout_module_source, options, None)
        .map_err(|err| DiagramLoweringError::Layout(err.to_string()))?;
    let draw_module = materialize_diagram_draw(module, &output.result)?;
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

fn draw_shape_name(raw: Option<&str>) -> &'static str {
    let Some(raw) = raw else {
        return "rect";
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "roundrect" | "roundrectangle" | "rounded" | "roundedrect" => "roundrect",
        "ellipse" | "oval" => "ellipse",
        "circle" => "circle",
        "diamond" | "rhombus" => "diamond",
        "hexagon" => "hexagon",
        "triangle" => "triangle",
        "octagon" => "octagon",
        "box" | "rectangle" | "rect" | "square" | "frame" | "plaintext" | "note" => "rect",
        "cylinder" | "database" | "stored_data" | "queue" => "rect",
        "parallelogram" | "trapezoid" | "asymmetric" => "rect",
        _ => "rect",
    }
}

fn style_color(op: &Operation, key: &str) -> Option<String> {
    let Attr::Dict(style) = op.attrs.get("style")? else {
        return None;
    };
    match style.get(key) {
        Some(Attr::Str(value)) if !value.is_empty() => Some(value.clone()),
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

fn text_op(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    lines: &[String],
    anchor: &str,
    size: f64,
    color: &str,
) {
    let _ = builder.text(id, x, y, lines, anchor, size, color);
}

fn materialize_non_graph(
    ops: &[&Operation],
    metrics: &MemoizedMetrics<GraphvizTextMetrics>,
    font: &FontSpec,
    builder: &mut DrawBuilder,
) -> (f64, f64) {
    let mut cursor_y = 8.0f64;
    let mut max_right = 1.0f64;
    let mut index = 0usize;
    for op in ops {
        let mut lines: Vec<String> = Vec::new();
        let mut title: Option<String> = None;
        match op.name.as_str() {
            "diagram.table" => {
                if let Some(Attr::Dict(table)) = op.attrs.get("table") {
                    if let Some(Attr::Array(columns)) = table.get("columns") {
                        let cells: Vec<String> = columns
                            .iter()
                            .map(|v| match v {
                                Attr::Str(s) => s.clone(),
                                Attr::Dict(m) => match m.get("name") {
                                    Some(Attr::Str(s)) => s.clone(),
                                    _ => String::new(),
                                },
                                _ => String::new(),
                            })
                            .collect();
                        if !cells.is_empty() {
                            lines.push(cells.join(" | "));
                        }
                    }
                    if let Some(Attr::Array(rows)) = table.get("rows") {
                        for row in rows {
                            if let Attr::Array(cells) = row {
                                let text: Vec<String> = cells
                                    .iter()
                                    .map(|v| match v {
                                        Attr::Str(s) => s.clone(),
                                        other => format!("{other:?}"),
                                    })
                                    .collect();
                                lines.push(text.join(" | "));
                            }
                        }
                    }
                }
            }
            "diagram.chart" => {
                let kind = attr_str_opt(op, "chart_kind").unwrap_or("chart");
                title = Some(kind.to_string());
                if let Some(Attr::Dict(chart)) = op.attrs.get("chart") {
                    if let Some(Attr::Array(categories)) = chart.get("categories") {
                        let cats: Vec<String> = categories
                            .iter()
                            .filter_map(|v| match v {
                                Attr::Str(s) => Some(s.clone()),
                                _ => None,
                            })
                            .collect();
                        if !cats.is_empty() {
                            lines.push(cats.join(", "));
                        }
                    }
                    if let Some(Attr::Array(series)) = chart.get("series") {
                        for series in series {
                            if let Attr::Dict(map) = series
                                && let Some(Attr::Str(name)) = map.get("name")
                            {
                                lines.push(name.clone());
                            }
                        }
                    }
                    if let Some(Attr::Array(slices)) = chart.get("slices") {
                        for slice in slices {
                            if let Attr::Dict(map) = slice
                                && let Some(Attr::Str(label)) = map.get("label")
                            {
                                lines.push(label.clone());
                            }
                        }
                    }
                }
            }
            "diagram.text" => {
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
        builder.shape(
            format!("content-shape-{index}"),
            x,
            y,
            width,
            height,
            "#ffffff",
            "#333333",
        );
        text_op(
            builder,
            format!("content-text-{index}"),
            x + 8.0,
            y + 4.0 + extent.ascent,
            &lines,
            "start",
            12.0,
            "#111111",
        );
        max_right = max_right.max(x + width);
        cursor_y += height + 8.0;
        index += 1;
    }
    (max_right + 8.0, (cursor_y + 8.0).max(1.0))
}

/// Materialize a verified DrawIR `draw.scene` from a diagram module and its
/// legal layout result.
pub fn materialize_diagram_draw(
    module: &Module,
    layout: &LayoutResult,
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

    let metrics = MemoizedMetrics::new(GraphvizTextMetrics);
    let font = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, false, false)
        .map_err(|err| DiagramLoweringError::Draw(err.to_string()))?;
    let mut builder = DrawBuilder::new(0);
    let mut max_x = 1.0f64;
    let mut max_y = 1.0f64;

    for cluster in &layout.clusters {
        let op = cluster_ops.get(&cluster.id).copied();
        let label = op.and_then(|op| attr_str_opt(op, "label"));
        let fill = op
            .and_then(|op| style_color(op, "fill"))
            .unwrap_or_else(|| "#f7f7f7".to_string());
        let stroke = op
            .and_then(|op| style_color(op, "stroke"))
            .unwrap_or_else(|| "#333333".to_string());
        builder.shape_typed(
            format!("cluster-shape:{}", cluster.id),
            "rect",
            cluster.x,
            cluster.y,
            cluster.width.max(1.0),
            cluster.height.max(1.0),
            &fill,
            &stroke,
            1.0,
        );
        max_x = max_x.max(cluster.x + cluster.width);
        max_y = max_y.max(cluster.y + cluster.height);
        if let Some(label) = label.filter(|l| !l.is_empty()) {
            let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
            let extent = measure_label_lines(&metrics, &font, &lines);
            let (lx, ly) = cluster
                .label_pos
                .map(|p| (p.x, p.y))
                .unwrap_or((cluster.x + 4.0, cluster.y + 4.0 + extent.ascent));
            text_op(
                &mut builder,
                format!("cluster-label:{}", cluster.id),
                lx,
                ly,
                &lines,
                "start",
                12.0,
                "#111111",
            );
        }
    }

    let mut node_boxes: BTreeMap<String, (f64, f64, f64, f64)> = BTreeMap::new();
    for node in &layout.nodes {
        let op = node_ops.get(&node.id).copied();
        let lines = op.map(label_lines).unwrap_or_default();
        let extent = measure_label_lines(&metrics, &font, &lines);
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
        let x = node.x - width / 2.0;
        let y = node.y - height / 2.0;
        node_boxes.insert(node.id.clone(), (x, y, width, height));
        let shape = draw_shape_name(op.and_then(|op| attr_str_opt(op, "shape")));
        let fill = op
            .and_then(|op| style_color(op, "fill"))
            .unwrap_or_else(|| "#ffffff".to_string());
        let stroke = op
            .and_then(|op| style_color(op, "stroke"))
            .unwrap_or_else(|| "#000000".to_string());
        let stroke_width = op
            .and_then(|op| style_color(op, "stroke-width"))
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(1.0);
        builder.shape_typed(
            format!("node-shape:{}", node.id),
            shape,
            x,
            y,
            width,
            height,
            &fill,
            &stroke,
            stroke_width,
        );
        max_x = max_x.max(x + width);
        max_y = max_y.max(y + height);
        if !lines.is_empty() {
            let tx = x + width / 2.0;
            let ty = y + (height - extent.height) / 2.0 + extent.ascent;
            text_op(
                &mut builder,
                format!("node-label:{}", node.id),
                tx,
                ty,
                &lines,
                "middle",
                12.0,
                "#111111",
            );
        }
    }

    for (index, edge) in layout.edges.iter().enumerate() {
        let op = edge_ops.get(&edge.id).copied();
        let mut points: Vec<Point> = edge.points.clone();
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
        let stroke = op
            .and_then(|op| style_color(op, "stroke"))
            .unwrap_or_else(|| "#333333".to_string());
        builder.path(
            format!("edge-path:{}", edge.id),
            &line_segments(&points),
            &stroke,
            1.0,
        );
        if let Some(op) = op
            && let Some(label) = attr_str_opt(op, "label").filter(|l| !l.is_empty())
        {
            let lines = vec![label.to_string()];
            let extent = measure_label_lines(&metrics, &font, &lines);
            let midpoint = edge
                .label_pos
                .unwrap_or_else(|| Point::new(points[0].x, points[0].y));
            text_op(
                &mut builder,
                format!("edge-label:{}", edge.id),
                midpoint.x,
                midpoint.y - extent.height / 2.0 + extent.ascent,
                &lines,
                "middle",
                10.0,
                "#333333",
            );
        }
        let _ = index;
    }

    if layout.nodes.is_empty() && layout.clusters.is_empty() {
        let (width, height) = materialize_non_graph(&ops, &metrics, &font, &mut builder);
        max_x = max_x.max(width);
        max_y = max_y.max(height);
    }

    let width = if layout.graph_size.x > 0.0 {
        layout.graph_size.x.max(max_x)
    } else {
        max_x
    };
    let height = if layout.graph_size.y > 0.0 {
        layout.graph_size.y.max(max_y)
    } else {
        max_y
    };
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
    let Some(engine) = engine.or_else(default_layout_engine) else {
        return Err(DiagramLoweringError::Layout(
            "no layout engine compiled into this build".to_string(),
        ));
    };
    render_diagram_svg(module, engine)
}
