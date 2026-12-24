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
        self.push(op, "draw.shape")
    }

    pub(crate) fn path(
        &mut self,
        id: String,
        segments: &[PathSegment],
        stroke: &str,
        width: f64,
    ) -> ValueId {
        let op = Operation::new("draw.path")
            .with_attr("id", Attr::str(id))
            .with_attr("d", drawing_ir::path::encode(segments))
            .with_attr(
                "stroke",
                Attr::dict([("color", Attr::str(stroke)), ("width", Attr::float(width))]),
            );
        self.push(op, "draw.path")
    }

    pub(crate) fn text(
        &mut self,
        id: String,
        x: f64,
        y: f64,
        lines: &[String],
        anchor: &str,
        size: f64,
        color: &str,
    ) -> Option<ValueId> {
        self.text_styled(id, x, y, lines, anchor, size, color, None, false)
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
        let op = Operation::new("draw.text")
            .with_attr("id", Attr::str(id))
            .with_attr("text_layout", Attr::Dict(layout.into_iter().collect()));
        Some(self.push(op, "draw.text"))
    }

    pub(crate) fn connector(&mut self, id: String, x1: f64, y1: f64, x2: f64, y2: f64) -> ValueId {
        let op = Operation::new("draw.connector")
            .with_attr("id", Attr::str(id))
            .with_attr(
                "source_anchor",
                Attr::dict([("x", Attr::float(x1)), ("y", Attr::float(y1))]),
            )
            .with_attr(
                "target_anchor",
                Attr::dict([("x", Attr::float(x2)), ("y", Attr::float(y2))]),
            )
            .with_attr(
                "stroke",
                Attr::dict([("color", Attr::str("#333333")), ("width", Attr::float(1.0))]),
            );
        self.push(op, "draw.connector")
    }
}
