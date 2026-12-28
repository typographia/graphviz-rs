//! Shared frontend adapter utilities (T-082).
//!
//! Frontends are parsers/adapters: builder bookkeeping, provenance, attribute
//! access and DrawIR scaffolding live here instead of being duplicated in
//! every dialect module.

use drawing_ir::path::PathSegment;
use drawing_ir::{Attr, Operation, Span, Type, ValueId};
use std::collections::BTreeMap;

/// Borrow a string attribute value.
pub(crate) fn attr_str(attr: Option<&Attr>) -> Option<&str> {
    match attr {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

/// Borrow a string key from an attribute dictionary.
pub(crate) fn attr_map_str<'a>(attrs: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    attr_str(attrs.get(key))
}

/// Build a dictionary attribute from a fixed list of entries.
pub(crate) fn dict_from<const N: usize>(entries: [(&str, Attr); N]) -> Attr {
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    Attr::Dict(map)
}

/// Canonical frontend provenance dictionary.
pub(crate) fn provenance(frontend: &str, line: u32, col: u32) -> Attr {
    dict_from([
        ("frontend", Attr::str(frontend)),
        ("line", Attr::int(line as i64)),
        ("col", Attr::int(col as i64)),
    ])
}

/// Source span for an operation emitted by a frontend.
pub(crate) fn op_span(line: u32, col: u32) -> Option<Span> {
    Some(Span {
        file: None,
        line,
        column: col,
    })
}

/// Sequential SSA emitter shared by frontend adapters.
///
/// `start` selects the first value id (frontends that reserve id 0 for the
/// document result start at 0; adapters with an explicit page root start at 1).
pub(crate) struct ModuleBuilder {
    pub(crate) ops: Vec<Operation>,
    pub(crate) next: ValueId,
}

impl ModuleBuilder {
    pub(crate) fn new(start: ValueId) -> Self {
        ModuleBuilder {
            ops: Vec::new(),
            next: start,
        }
    }

    pub(crate) fn emit(&mut self, mut op: Operation, ty: &str) -> ValueId {
        let id = self.next;
        self.next += 1;
        op.results.push((id, Type::new(ty)));
        self.ops.push(op);
        id
    }

    /// Alias kept for adapters that used a `push` method on the old local
    /// emitters.
    pub(crate) fn push(&mut self, op: Operation, ty: &str) -> ValueId {
        self.emit(op, ty)
    }
}

struct ParsedGradient {
    kind: &'static str,
    stops: Vec<(String, f64)>,
    coords: [(&'static str, String); 4],
}

fn parse_gradient_params(params: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut buf = String::new();
    let mut nesting = 0i32;
    for ch in params.chars() {
        match ch {
            ',' if nesting == 0 => {
                parts.push(buf.clone());
                buf.clear();
                continue;
            }
            '(' => nesting += 1,
            ')' if nesting > 0 => nesting -= 1,
            _ => {}
        }
        buf.push(ch);
    }
    if !buf.is_empty() {
        parts.push(buf);
    }
    parts
}

fn parse_gradient_stops(params: &[String]) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    let mut positions: Vec<(String, Option<f64>)> = Vec::new();
    for p in params {
        let parts: Vec<&str> = p.split_whitespace().collect();
        match parts.len() {
            1 => positions.push((parts[0].to_string(), None)),
            2 => {
                let pos = parts[1].trim().strip_suffix('%');
                let value = pos
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .map(|v| v / 100.0)
                    .unwrap_or(0.0);
                positions.push((parts[0].to_string(), Some(value)));
            }
            _ => continue,
        }
    }
    let count = positions.len();
    for (idx, (color, pos)) in positions.into_iter().enumerate() {
        let offset = pos.unwrap_or_else(|| {
            if count <= 1 {
                0.0
            } else {
                idx as f64 / (count - 1) as f64
            }
        });
        out.push((color, offset));
    }
    out
}

fn parse_linear_gradient_coords(direction: &str) -> [(&'static str, String); 4] {
    let direction = direction.trim();
    if let Some(dir) = direction.strip_prefix("to ") {
        let parts: Vec<&str> = dir.split_whitespace().collect();
        let (mut x_start, mut y_start) = ("50%".to_string(), "50%".to_string());
        let (mut x_end, mut y_end) = ("50%".to_string(), "50%".to_string());
        let mut x_set = false;
        let mut y_set = false;
        for part in &parts {
            match *part {
                "left" => {
                    x_start = "100%".to_string();
                    x_end = "0%".to_string();
                    x_set = true;
                }
                "right" => {
                    x_start = "0%".to_string();
                    x_end = "100%".to_string();
                    x_set = true;
                }
                "top" => {
                    y_start = "100%".to_string();
                    y_end = "0%".to_string();
                    y_set = true;
                }
                "bottom" => {
                    y_start = "0%".to_string();
                    y_end = "100%".to_string();
                    y_set = true;
                }
                _ => {}
            }
        }
        if !x_set {
            x_start = "50%".to_string();
            x_end = "50%".to_string();
        }
        if !y_set {
            y_start = "50%".to_string();
            y_end = "50%".to_string();
        }
        return [
            ("x1", x_start),
            ("y1", y_start),
            ("x2", x_end),
            ("y2", y_end),
        ];
    }
    let angle = direction
        .strip_suffix("deg")
        .and_then(|v| v.trim().parse::<f64>().ok());
    if let Some(angle) = angle {
        let svg_angle = (90.0 - angle) * (std::f64::consts::PI / 180.0);
        let x1 = 50.0;
        let y1 = 50.0;
        let x2 = x1 + 50.0 * svg_angle.cos();
        let y2 = y1 + 50.0 * svg_angle.sin();
        return [
            ("x1", format!("{x1:.2}%")),
            ("y1", format!("{y1:.2}%")),
            ("x2", format!("{x2:.2}%")),
            ("y2", format!("{y2:.2}%")),
        ];
    }
    [
        ("x1", "0%".to_string()),
        ("y1", "0%".to_string()),
        ("x2", "0%".to_string()),
        ("y2", "100%".to_string()),
    ]
}

fn parse_gradient(css: &str) -> Option<ParsedGradient> {
    let css = css.trim();
    let (kind, params) = if let Some(rest) = css.strip_prefix("linear-gradient(") {
        ("linear", rest.strip_suffix(')')?)
    } else if let Some(rest) = css.strip_prefix("radial-gradient(") {
        ("radial", rest.strip_suffix(')')?)
    } else {
        return None;
    };
    let list = parse_gradient_params(params);
    if list.is_empty() {
        return None;
    }
    let first = list[0].trim();
    let has_direction = (kind == "linear" && (first.ends_with("deg") || first.starts_with("to ")))
        || (kind == "radial" && (first == "circle" || first == "ellipse"));
    let (direction, stops_raw) = if has_direction {
        (first, &list[1..])
    } else {
        ("", &list[..])
    };
    if stops_raw.is_empty() {
        return None;
    }
    let stops = parse_gradient_stops(stops_raw);
    if stops.is_empty() {
        return None;
    }
    let coords = if kind == "linear" {
        parse_linear_gradient_coords(direction)
    } else {
        [
            ("x1", String::new()),
            ("y1", String::new()),
            ("x2", String::new()),
            ("y2", String::new()),
        ]
    };
    Some(ParsedGradient {
        kind,
        stops,
        coords,
    })
}

fn gradient_attr(css: &str) -> Option<Attr> {
    let grad = parse_gradient(css)?;
    let mut map = BTreeMap::new();
    map.insert("kind".to_string(), Attr::str(grad.kind));
    map.insert(
        "stops".to_string(),
        Attr::Array(
            grad.stops
                .into_iter()
                .map(|(color, offset)| {
                    Attr::dict([("color", Attr::str(color)), ("offset", Attr::float(offset))])
                })
                .collect(),
        ),
    );
    if grad.kind == "linear" {
        for (key, value) in grad.coords {
            map.insert(key.to_string(), Attr::str(value));
        }
    }
    Some(Attr::Dict(map))
}

fn fill_attr(color: &str) -> Option<Attr> {
    if color == "none" {
        return None;
    }
    if let Some(attr) = gradient_attr(color) {
        return Some(attr);
    }
    Some(Attr::dict([
        ("kind", Attr::str("solid")),
        ("color", Attr::str(color)),
    ]))
}

fn stroke_dict(color: &str, width: f64, extra: &[(&str, &str)]) -> Attr {
    let mut map = BTreeMap::new();
    if let Some(Attr::Dict(grad)) = gradient_attr(color) {
        map.extend(grad);
    } else {
        map.insert("color".to_string(), Attr::str(color));
    }
    map.insert("width".to_string(), Attr::float(width));
    for (key, value) in extra {
        map.insert((*key).to_string(), Attr::str(*value));
    }
    Attr::Dict(map)
}

/// DrawIR scene builder shared by frontend materializers.
pub(crate) struct DrawBuilder {
    pub(crate) next: ValueId,
    pub(crate) children: Vec<Operation>,
}

impl DrawBuilder {
    pub(crate) fn new(start: ValueId) -> Self {
        DrawBuilder {
            next: start,
            children: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, mut op: Operation, ty: &str) -> ValueId {
        let id = self.next;
        self.next += 1;
        op.results.push((id, Type::new(ty)));
        self.children.push(op);
        id
    }

    pub(crate) fn shape(
        &mut self,
        id: String,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        fill: &str,
        stroke: &str,
    ) -> ValueId {
        self.shape_typed(id, "rect", x, y, width, height, fill, stroke, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn shape_typed(
        &mut self,
        id: String,
        shape: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        fill: &str,
        stroke: &str,
        stroke_width: f64,
    ) -> ValueId {
        self.shape_typed_styled(
            id,
            shape,
            x,
            y,
            width,
            height,
            fill,
            stroke,
            stroke_width,
            &[],
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn shape_typed_styled(
        &mut self,
        id: String,
        shape: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        fill: &str,
        stroke: &str,
        stroke_width: f64,
        stroke_extra: &[(&str, &str)],
    ) -> ValueId {
        let mut op = Operation::new("draw.shape")
            .with_attr("id", Attr::str(id))
            .with_attr(
                "geometry",
                Attr::dict([
                    ("shape", Attr::str(shape)),
                    ("x", Attr::float(x)),
                    ("y", Attr::float(y)),
                    ("width", Attr::float(width)),
                    ("height", Attr::float(height)),
                ]),
            )
            .with_attr("stroke", stroke_dict(stroke, stroke_width, stroke_extra));
        if let Some(attr) = fill_attr(fill) {
            op = op.with_attr("fill", attr);
        }
        self.push(op, "draw.shape")
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn shape_geometry_styled(
        &mut self,
        id: String,
        geometry: BTreeMap<String, Attr>,
        fill: &str,
        stroke: &str,
        stroke_width: f64,
        stroke_extra: &[(&str, &str)],
    ) -> ValueId {
        let mut op = Operation::new("draw.shape")
            .with_attr("id", Attr::str(id))
            .with_attr("geometry", Attr::Dict(geometry))
            .with_attr("stroke", stroke_dict(stroke, stroke_width, stroke_extra));
        if let Some(attr) = fill_attr(fill) {
            op = op.with_attr("fill", attr);
        }
        self.push(op, "draw.shape")
    }

    pub(crate) fn group_since(
        &mut self,
        start: usize,
        id: String,
        opacity: Option<f64>,
        shadow: bool,
    ) -> Option<ValueId> {
        if start >= self.children.len() {
            return None;
        }
        let children: Vec<Operation> = self.children.drain(start..).collect();
        let mut op = Operation::new("draw.group")
            .with_attr("id", Attr::str(id))
            .with_region(children);
        if let Some(opacity) = opacity.filter(|value| *value < 1.0) {
            op = op.with_attr("opacity", Attr::float(opacity));
        }
        if shadow {
            let mut map = BTreeMap::new();
            map.insert("shadow".to_string(), Attr::str("true"));
            op = op.with_attr("effect", Attr::Dict(map));
        }
        Some(self.push(op, "draw.group"))
    }

    pub(crate) fn path_styled(
        &mut self,
        id: String,
        segments: &[PathSegment],
        stroke: &str,
        width: f64,
        stroke_extra: &[(&str, &str)],
    ) -> ValueId {
        self.path_styled_marked(id, segments, stroke, width, stroke_extra, None)
    }

    pub(crate) fn path_styled_marked(
        &mut self,
        id: String,
        segments: &[PathSegment],
        stroke: &str,
        width: f64,
        stroke_extra: &[(&str, &str)],
        markers: Option<Attr>,
    ) -> ValueId {
        let mut op = Operation::new("draw.path")
            .with_attr("id", Attr::str(id))
            .with_attr("d", drawing_ir::path::encode(segments))
            .with_attr("stroke", stroke_dict(stroke, width, stroke_extra));
        if let Some(markers) = markers {
            op = op.with_attr("markers", markers);
        }
        self.push(op, "draw.path")
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text_styled(
        &mut self,
        id: String,
        x: f64,
        y: f64,
        lines: &[String],
        anchor: &str,
        size: f64,
        color: &str,
        family: Option<&str>,
        bold: bool,
    ) -> Option<ValueId> {
        self.text_styled_italic(id, x, y, lines, anchor, size, color, family, bold, false)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text_styled_italic(
        &mut self,
        id: String,
        x: f64,
        y: f64,
        lines: &[String],
        anchor: &str,
        size: f64,
        color: &str,
        family: Option<&str>,
        bold: bool,
        italic: bool,
    ) -> Option<ValueId> {
        self.text_styled_full(
            id, x, y, lines, anchor, size, color, family, bold, italic, false, None, None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text_styled_measured(
        &mut self,
        id: String,
        x: f64,
        y: f64,
        lines: &[String],
        anchor: &str,
        size: f64,
        color: &str,
        family: Option<&str>,
        bold: bool,
        italic: bool,
        length_adjust: Option<&str>,
        text_length: Option<f64>,
    ) -> Option<ValueId> {
        let result = self.text_styled_full(
            id, x, y, lines, anchor, size, color, family, bold, italic, false, None, None,
        )?;
        if let Some(op) = self.children.last_mut()
            && let Some(Attr::Dict(layout)) = op.attrs.get_mut("text_layout")
        {
            if let Some(length_adjust) = length_adjust {
                layout.insert("length_adjust".to_string(), Attr::str(length_adjust));
            }
            if let Some(text_length) = text_length {
                layout.insert("text_length".to_string(), Attr::float(text_length));
            }
        }
        Some(result)
    }

    pub(crate) fn text_styled_full(
        &mut self,
        id: String,
        x: f64,
        y: f64,
        lines: &[String],
        anchor: &str,
        size: f64,
        color: &str,
        family: Option<&str>,
        bold: bool,
        italic: bool,
        underline: bool,
        hyperlink: Option<&str>,
        opacity: Option<f64>,
    ) -> Option<ValueId> {
        if lines.is_empty() {
            return None;
        }
        let mut layout = vec![
            (
                "lines".to_string(),
                Attr::Array(
                    lines
                        .iter()
                        .map(|l| Attr::dict([("text", Attr::str(l.clone()))]))
                        .collect(),
                ),
            ),
            ("x".to_string(), Attr::float(x)),
            ("y".to_string(), Attr::float(y)),
            ("size".to_string(), Attr::float(size)),
            ("anchor".to_string(), Attr::str(anchor)),
            ("color".to_string(), Attr::str(color)),
        ];
        if let Some(family) = family.filter(|f| !f.is_empty()) {
            layout.push(("font-family".to_string(), Attr::str(family)));
        }
        if bold {
            layout.push(("weight".to_string(), Attr::str("bold")));
        }
        if italic {
            layout.push(("font-style".to_string(), Attr::str("italic")));
        }
        if underline {
            layout.push(("decoration".to_string(), Attr::str("underline")));
        }
        if let Some(opacity) = opacity {
            layout.push(("opacity".to_string(), Attr::float(opacity)));
        }
        let mut op = Operation::new("draw.text")
            .with_attr("id", Attr::str(id))
            .with_attr("text_layout", Attr::Dict(layout.into_iter().collect()));
        if let Some(target) = hyperlink.filter(|t| !t.is_empty()) {
            op = op.with_attr("hyperlink", Attr::dict([("target", Attr::str(target))]));
        }
        Some(self.push(op, "draw.text"))
    }
}
