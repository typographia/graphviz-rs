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

fn stroke_dict(color: &str, width: f64, extra: &[(&str, &str)]) -> Attr {
    let mut map = BTreeMap::new();
    map.insert("color".to_string(), Attr::str(color));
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
        if fill != "none" {
            op = op.with_attr(
                "fill",
                Attr::dict([("kind", Attr::str("solid")), ("color", Attr::str(fill))]),
            );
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
        if fill != "none" {
            op = op.with_attr(
                "fill",
                Attr::dict([("kind", Attr::str("solid")), ("color", Attr::str(fill))]),
            );
        }
        self.push(op, "draw.shape")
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
            op = op.with_attr(
                "hyperlink",
                Attr::dict([("target", Attr::str(target))]),
            );
        }
        Some(self.push(op, "draw.text"))
    }
}
