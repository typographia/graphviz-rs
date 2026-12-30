//! Deterministic DrawIR/SceneIR -> SVG renderer (zero external dependencies).
//!
//! `render_svg` / `render_svg_str` first run the Drawing IR verifier
//! (fail-closed) and then serialize a draw.scene / draw.page / draw.group tree
//! to self-contained SVG bytes.
//!
//! Supported drawing ops:
//! - scene, page, group (z-order, transforms, clips, layer attribution)
//! - shape (rect/roundRect/ellipse/circle/diamond/triangle/hexagon/octagon/
//!   polygon/polyline/line/path geometry; solid/gradient fill; stroke)
//! - path (SVG path data with validation)
//! - text (lines/runs via tspan, font stack, anchors, decoration, hyperlink)
//! - image (href/data URI from embedded bytes, placeholder, crop/aspect,
//!   shape_clip)
//! - connector (spline/points/anchors as SVG path)
//! - metadata (semantic only; intentionally produces no visual output)
//!
//! Known-schema ops that are not implemented (draw.table, draw.chart,
//! draw.formula, draw.media) return a structured UnsupportedOp error instead
//! of being skipped silently.  Semantic metadata never affects the output.
//!
//! Current limitations: effect (shadow/glow/blur/reflection) and pattern fills
//! are not emitted as SVG filters/patterns; connector arrowheads are not
//! drawn; a module with no scene/page/group container is accepted as an
//! implicit scene with the default 640x480 canvas.

use crate::ir::{ContainerView, StorageModule};
use crate::model::{Attr, Module, Operation};
use crate::schema_gen::{OpKind, op_kind};
use crate::verify::{VerifiedModule, VerifyError};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SvgRenderError {
    /// The module failed Drawing IR verification before rendering.
    Verify(Vec<VerifyError>),
    /// The module is not a renderable single-root scene tree.
    InvalidModule { detail: String },
    /// A drawing op that is not supported by this renderer was encountered.
    UnsupportedOp {
        op: String,
        id: String,
        detail: String,
    },
    /// Required geometry is absent.
    MissingGeometry {
        op: String,
        id: String,
        detail: String,
    },
    /// Geometry is present but malformed or non-finite.
    InvalidGeometry {
        op: String,
        id: String,
        detail: String,
    },
    /// Geometry names a shape that the SVG backend cannot render.
    UnsupportedGeometry {
        op: String,
        id: String,
        detail: String,
    },
    /// A structured attribute has an invalid or unsupported value.
    InvalidAttribute {
        op: String,
        id: String,
        attribute: String,
        detail: String,
    },
}

impl fmt::Display for SvgRenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SvgRenderError::Verify(errors) => {
                write!(f, "Drawing IR verification failed:")?;
                for e in errors {
                    write!(f, " [{e}]")?;
                }
                Ok(())
            }
            SvgRenderError::InvalidModule { detail } => write!(f, "invalid scene module: {detail}"),
            SvgRenderError::UnsupportedOp { op, id, detail } => {
                write!(f, "unsupported draw op '{op}' (id '{id}'): {detail}")
            }
            SvgRenderError::MissingGeometry { op, id, detail } => {
                write!(f, "missing geometry in {op} (id '{id}'): {detail}")
            }
            SvgRenderError::InvalidGeometry { op, id, detail } => {
                write!(f, "invalid geometry in {op} (id '{id}'): {detail}")
            }
            SvgRenderError::UnsupportedGeometry { op, id, detail } => {
                write!(f, "unsupported geometry in {op} (id '{id}'): {detail}")
            }
            SvgRenderError::InvalidAttribute {
                op,
                id,
                attribute,
                detail,
            } => write!(
                f,
                "invalid attribute '{attribute}' in {op} (id '{id}'): {detail}"
            ),
        }
    }
}

impl std::error::Error for SvgRenderError {}

const DEFAULT_WIDTH: f64 = 640.0;
const DEFAULT_HEIGHT: f64 = 480.0;
const D2_DOTS_PATTERN_ID: &str = "d2-dots-pattern";
const D2_DOTS_PATTERN: &str = r##"<pattern id="d2-dots-pattern" x="0" y="0" width="15" height="15" patternUnits="userSpaceOnUse"><g style="mix-blend-mode:multiply" opacity="0.1"><rect x="2" y="2" width="1" height="1" fill="#0A0F25"/></g><g style="mix-blend-mode:multiply" opacity="0.1"><rect x="12" y="2" width="1" height="1" fill="#0A0F25"/></g><g style="mix-blend-mode:multiply" opacity="0.1"><rect x="12" y="12" width="1" height="1" fill="#0A0F25"/></g><g style="mix-blend-mode:multiply" opacity="0.1"><rect x="2" y="12" width="1" height="1" fill="#0A0F25"/></g><g style="mix-blend-mode:multiply" opacity="0.1"><rect x="2" y="7" width="1" height="1" fill="#0A0F25"/></g><g style="mix-blend-mode:multiply" opacity="0.1"><rect x="12" y="7" width="1" height="1" fill="#0A0F25"/></g><g style="mix-blend-mode:multiply" opacity="0.1"><rect x="7" y="2" width="1" height="1" fill="#0A0F25"/></g><g style="mix-blend-mode:multiply" opacity="0.1"><rect x="7" y="12" width="1" height="1" fill="#0A0F25"/></g><g style="mix-blend-mode:multiply" opacity="0.1"><rect x="7" y="7" width="1" height="1" fill="#0A0F25"/></g></pattern>"##;

#[cfg(not(feature = "d2-patterns"))]
fn d2_pattern_definition(kind: &str) -> Option<(&'static str, String)> {
    if kind.trim().eq_ignore_ascii_case("dots") {
        Some((D2_DOTS_PATTERN_ID, D2_DOTS_PATTERN.to_string()))
    } else {
        None
    }
}

#[cfg(feature = "d2-patterns")]
fn d2_pattern_definition(kind: &str) -> Option<(&'static str, String)> {
    let lower = kind.trim().to_ascii_lowercase();
    let suffix = "d2pat";
    let (id, template): (&'static str, &'static str) = match lower.as_str() {
        "dots" => return Some((D2_DOTS_PATTERN_ID, D2_DOTS_PATTERN.to_string())),
        "lines" => ("lines-d2pat", include_str!("d2_patterns/lines.txt")),
        "grain" => ("grain-d2pat", include_str!("d2_patterns/grain.txt")),
        "paper" => ("paper-d2pat", include_str!("d2_patterns/paper.txt")),
        _ => return None,
    };
    let rendered = template.replace("%[1]s", suffix).replace("%s", suffix);
    Some((id, rendered))
}

fn is_draw_canvas(name: &str) -> bool {
    matches!(op_kind(name), Some(OpKind::DrawScene | OpKind::DrawPage))
}

/// Render a DrawIR module to deterministic SVG bytes after boundary
/// verification.
pub fn render_svg(module: &Module) -> Result<Vec<u8>, SvgRenderError> {
    Ok(render_svg_str(module)?.into_bytes())
}

/// Render a DrawIR module to a deterministic SVG string after boundary
/// verification.
pub fn render_svg_str(module: &Module) -> Result<String, SvgRenderError> {
    let verified = VerifiedModule::verify_ref(module).map_err(SvgRenderError::Verify)?;
    render_svg_str_verified(&verified)
}

/// Render an already verified DrawIR module without repeating the boundary
/// verifier.
pub fn render_svg_verified(module: &VerifiedModule<'_>) -> Result<Vec<u8>, SvgRenderError> {
    Ok(render_svg_str_verified(module)?.into_bytes())
}

/// Render an already verified DrawIR module to a deterministic SVG string
/// without repeating the boundary verifier.
pub fn render_svg_str_verified(module: &VerifiedModule<'_>) -> Result<String, SvgRenderError> {
    render_svg_str_inner(module.as_module())
}

/// Render chunk-backed DrawIR storage at a trust boundary: verification uses
/// the generated chunk verifier directly, then the decoded module is rendered
/// without re-running the owned verifier.
pub fn render_svg_storage_str(storage: &StorageModule) -> Result<String, SvgRenderError> {
    let verified = VerifiedModule::from_storage(storage)
        .map_err(|e| SvgRenderError::Verify(e.into_verify_errors()))?;
    render_svg_str_verified(&verified)
}

/// Bytes variant of [`render_svg_storage_str`].
pub fn render_svg_storage(storage: &StorageModule) -> Result<Vec<u8>, SvgRenderError> {
    Ok(render_svg_storage_str(storage)?.into_bytes())
}

/// Render a borrowed chunk container at a trust boundary using the generated
/// chunk verifier, then render the decoded module without re-verifying it.
pub fn render_svg_container_str(container: &ContainerView<'_>) -> Result<String, SvgRenderError> {
    let verified = VerifiedModule::from_container(container)
        .map_err(|e| SvgRenderError::Verify(e.into_verify_errors()))?;
    render_svg_str_verified(&verified)
}

/// Bytes variant of [`render_svg_container_str`].
pub fn render_svg_container(container: &ContainerView<'_>) -> Result<Vec<u8>, SvgRenderError> {
    Ok(render_svg_container_str(container)?.into_bytes())
}

fn render_svg_str_inner(module: &Module) -> Result<String, SvgRenderError> {
    let mut roots: Vec<&Operation> = Vec::new();
    let mut loose: Vec<&Operation> = Vec::new();
    for op in &module.ops {
        match op_kind(&op.name) {
            Some(OpKind::DrawMetadata) => {}
            Some(OpKind::DrawScene | OpKind::DrawPage | OpKind::DrawGroup) => roots.push(op),
            _ if crate::schema_gen::lookup(&op.name).is_some_and(|info| info.dialect == "draw") => {
                loose.push(op)
            }
            _ => {
                return Err(SvgRenderError::UnsupportedOp {
                    op: op.name.clone(),
                    id: op_id_raw(op),
                    detail: "top-level operation is not a draw scene/page/group root".into(),
                });
            }
        }
    }
    if roots.len() > 1 {
        return Err(SvgRenderError::InvalidModule {
            detail: format!(
                "module has {} top-level draw roots; expected exactly one",
                roots.len()
            ),
        });
    }
    if roots.len() == 1 && !loose.is_empty() {
        return Err(SvgRenderError::InvalidModule {
            detail: "module mixes a draw root container with top-level draw primitives".into(),
        });
    }
    if roots.is_empty() && loose.is_empty() {
        return Err(SvgRenderError::InvalidModule {
            detail: "module has no draw.scene, draw.page, draw.group or draw primitives".into(),
        });
    }
    let root = roots.first().copied();
    let precision = root
        .map(root_number_precision)
        .unwrap_or(NumberPrecision::Default);
    let mut renderer = Renderer::new(precision);
    let canvas = match root {
        Some(r) if is_draw_canvas(&r.name) => resolve_root_canvas(r, precision)?,
        _ => default_canvas(precision),
    };

    let mut svg_attrs: Vec<(String, String)> =
        vec![("xmlns".into(), "http://www.w3.org/2000/svg".into())];
    if let Some(root) = root
        && is_draw_canvas(&root.name)
    {
        let raw_id = op_id(root)?;
        let elem_id = renderer.ids.fresh(raw_id);
        svg_attrs.push(("id".into(), elem_id));
        svg_attrs.push((
            "class".into(),
            if matches!(op_kind(&root.name), Some(OpKind::DrawScene)) {
                "draw-scene".into()
            } else {
                "draw-page".into()
            },
        ));
    }
    if !(canvas.width_str == "0" && canvas.height_str == "0") {
        svg_attrs.push(("width".into(), canvas.width_str.clone()));
        svg_attrs.push(("height".into(), canvas.height_str.clone()));
    }
    svg_attrs.push(("viewBox".into(), canvas.viewbox.clone()));

    let mut body = String::new();
    if let Some(root) = root {
        match op_kind(&root.name) {
            Some(OpKind::DrawScene | OpKind::DrawPage) => {
                let children = root
                    .regions
                    .first()
                    .map(|r| r.ops.as_slice())
                    .unwrap_or(&[]);
                renderer.render_ops(children, 1, &mut body)?;
            }
            Some(OpKind::DrawGroup) => renderer.render_group(root, 1, &mut body)?,
            _ => {}
        }
    } else {
        renderer.render_ops(&module.ops, 1, &mut body)?;
    }

    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    write_open_tag(&mut out, "svg", &svg_attrs);
    out.push('\n');
    if !renderer.defs.is_empty() {
        out.push_str("  <defs>\n");
        for def in &renderer.defs {
            out.push_str("    ");
            out.push_str(def);
            out.push('\n');
        }
        out.push_str("  </defs>\n");
    }
    out.push_str(&body);
    out.push_str("</svg>\n");
    Ok(out)
}

// ---------------------------------------------------------------------------
// formatting / escaping / ids
// ---------------------------------------------------------------------------

fn err_attr(
    op: &Operation,
    id: &str,
    attribute: &str,
    detail: impl Into<String>,
) -> SvgRenderError {
    SvgRenderError::InvalidAttribute {
        op: op.name.clone(),
        id: id.to_string(),
        attribute: attribute.to_string(),
        detail: detail.into(),
    }
}

fn err_geom(op: &Operation, id: &str, detail: impl Into<String>) -> SvgRenderError {
    SvgRenderError::InvalidGeometry {
        op: op.name.clone(),
        id: id.to_string(),
        detail: detail.into(),
    }
}

fn err_missing_geom(op: &Operation, id: &str, detail: impl Into<String>) -> SvgRenderError {
    SvgRenderError::MissingGeometry {
        op: op.name.clone(),
        id: id.to_string(),
        detail: detail.into(),
    }
}

fn err_unsupported_geom(op: &Operation, id: &str, detail: impl Into<String>) -> SvgRenderError {
    SvgRenderError::UnsupportedGeometry {
        op: op.name.clone(),
        id: id.to_string(),
        detail: detail.into(),
    }
}

fn op_id(op: &Operation) -> Result<&str, SvgRenderError> {
    match op.attrs.get("id") {
        Some(Attr::Str(s)) => Ok(s),
        _ => Err(err_attr(op, "", "id", "expected string id")),
    }
}

fn op_id_raw(op: &Operation) -> String {
    match op.attrs.get("id") {
        Some(Attr::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

fn attr_number(value: &Attr) -> Option<f64> {
    match value {
        Attr::Float(v) => Some(*v),
        Attr::Int(i) => Some(*i as f64),
        _ => None,
    }
}

/// Format a finite number deterministically without exponent or trailing zeros.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NumberPrecision {
    Default,
    SixDecimals,
    FourDecimals,
}

impl NumberPrecision {
    fn finite(self, v: f64) -> String {
        match self {
            NumberPrecision::Default => crate::emit::format_double(v),
            NumberPrecision::SixDecimals => {
                crate::emit::format_number(v, crate::emit::DRAWIR_NUMBER)
            }
            NumberPrecision::FourDecimals => format_finite_four(v),
        }
    }

    fn number(
        self,
        v: f64,
        op: &Operation,
        id: &str,
        attr: &str,
    ) -> Result<String, SvgRenderError> {
        if !v.is_finite() {
            return Err(err_attr(op, id, attr, "non-finite number"));
        }
        Ok(self.finite(v))
    }
}

fn format_number(
    v: f64,
    op: &Operation,
    id: &str,
    attr: &str,
    precision: NumberPrecision,
) -> Result<String, SvgRenderError> {
    precision.number(v, op, id, attr)
}

fn format_finite_unchecked(precision: NumberPrecision, v: f64) -> String {
    precision.finite(v)
}

fn format_finite_four(v: f64) -> String {
    if !v.is_finite() {
        return crate::emit::format_number(v, crate::emit::DRAWIR_NUMBER);
    }
    let scaled = if v >= 0.0 {
        (v * 10000.0 + 0.5).floor()
    } else {
        -((-v * 10000.0 + 0.5).floor())
    };
    if !scaled.is_finite() || scaled.abs() >= 9.0e15 {
        return crate::emit::format_number(
            v,
            crate::emit::FixedFormat {
                precision: 4,
                trim_trailing_zeros: true,
                zero_epsilon: 0.0,
                max_len: None,
            },
        );
    }
    let negative = scaled < 0.0;
    let abs = scaled.abs() as u128;
    let int = abs / 10000;
    let frac = abs % 10000;
    let sign = if negative && abs != 0 { "-" } else { "" };
    if frac == 0 {
        return format!("{sign}{int}");
    }
    let mut frac_text = format!("{frac:04}");
    while frac_text.ends_with('0') {
        frac_text.pop();
    }
    format!("{sign}{int}.{frac_text}")
}

fn root_number_precision(root: &Operation) -> NumberPrecision {
    let Some(Attr::Dict(metadata)) = root.attrs.get("metadata") else {
        return NumberPrecision::Default;
    };
    match metadata.get("source_frontend") {
        Some(Attr::Str(frontend)) if frontend == "plantuml" => NumberPrecision::FourDecimals,
        Some(Attr::Str(frontend)) if frontend == "d2" || frontend == "mermaid" => {
            NumberPrecision::SixDecimals
        }
        _ => NumberPrecision::Default,
    }
}

fn number_from_str(
    raw: &str,
    op: &Operation,
    id: &str,
    attr: &str,
    what: &str,
) -> Result<f64, SvgRenderError> {
    let v: f64 = raw
        .trim()
        .parse()
        .map_err(|_| err_attr(op, id, attr, format!("invalid number for {what}: '{raw}'")))?;
    if !v.is_finite() {
        return Err(err_attr(
            op,
            id,
            attr,
            format!("non-finite number for {what}: '{raw}'"),
        ));
    }
    Ok(v)
}

fn escape_text(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    crate::emit::escape_xml(&mut out, s, crate::emit::XmlEscapeOptions::drawing_text());
    String::from_utf8(out).expect("escaped text is valid UTF-8")
}

fn escape_attr(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    crate::emit::escape_xml(&mut out, s, crate::emit::XmlEscapeOptions::drawing_attr());
    String::from_utf8(out).expect("escaped attribute is valid UTF-8")
}

fn write_open_tag(out: &mut String, tag: &str, attrs: &[(String, String)]) {
    out.push('<');
    out.push_str(tag);
    for (k, v) in attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(&escape_attr(v));
        out.push('"');
    }
    out.push('>');
}

fn write_empty_tag(out: &mut String, tag: &str, attrs: &[(String, String)]) {
    write_open_tag(out, tag, attrs);
    let len = out.len();
    out.replace_range(len - 1..len, "/>");
}

fn indent_str(level: usize) -> String {
    "  ".repeat(level)
}

fn push_attr(attrs: &mut Vec<(String, String)>, name: &str, value: impl Into<String>) {
    attrs.push((name.to_string(), value.into()));
}

fn normalize_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Injective, deterministic SVG id sanitizer.  Underscores are doubled so
/// escape sequences cannot collide with literal text.
fn sanitize_id(raw: &str) -> String {
    if raw.is_empty() {
        return "id".to_string();
    }
    let mut out = String::new();
    for c in raw.chars() {
        match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '.' => out.push(c),
            '_' => out.push_str("__"),
            other => {
                out.push_str("_u");
                out.push_str(&format!("{:X}", other as u32));
                out.push('_');
            }
        }
    }
    if out.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
        out.insert(0, '_');
    }
    out
}

struct IdAllocator {
    used: BTreeSet<String>,
}

impl IdAllocator {
    fn new() -> IdAllocator {
        IdAllocator {
            used: BTreeSet::new(),
        }
    }

    fn fresh(&mut self, raw: &str) -> String {
        let base = sanitize_id(raw);
        if self.used.insert(base.clone()) {
            return base;
        }
        let mut n = 2usize;
        loop {
            let candidate = format!("{base}-{n}");
            if self.used.insert(candidate.clone()) {
                return candidate;
            }
            n += 1;
        }
    }
}

// ---------------------------------------------------------------------------
// canvas
// ---------------------------------------------------------------------------

struct Canvas {
    height: f64,
    width_str: String,
    height_str: String,
    viewbox: String,
}

fn default_canvas(precision: NumberPrecision) -> Canvas {
    Canvas {
        height: DEFAULT_HEIGHT,
        width_str: format_finite_unchecked(precision, DEFAULT_WIDTH),
        height_str: format_finite_unchecked(precision, DEFAULT_HEIGHT),
        viewbox: format!(
            "0 0 {} {}",
            format_finite_unchecked(precision, DEFAULT_WIDTH),
            format_finite_unchecked(precision, DEFAULT_HEIGHT)
        ),
    }
}

fn parse_canvas_attr(
    op: &Operation,
    id: &str,
    precision: NumberPrecision,
) -> Result<Option<Canvas>, SvgRenderError> {
    let Some(value) = op.attrs.get("canvas") else {
        return Ok(None);
    };
    let Attr::Dict(map) = value else {
        return Err(err_attr(op, id, "canvas", "expected dictionary"));
    };
    let width = match map.get("width") {
        Some(v) => {
            attr_number(v).ok_or_else(|| err_attr(op, id, "canvas.width", "expected f64"))?
        }
        None => return Err(err_attr(op, id, "canvas.width", "missing required width")),
    };
    let height = match map.get("height") {
        Some(v) => {
            attr_number(v).ok_or_else(|| err_attr(op, id, "canvas.height", "expected f64"))?
        }
        None => return Err(err_attr(op, id, "canvas.height", "missing required height")),
    };
    if !width.is_finite() || !height.is_finite() {
        return Err(err_attr(op, id, "canvas", "non-finite canvas dimension"));
    }
    if width < 0.0 || height < 0.0 {
        return Err(err_attr(
            op,
            id,
            "canvas",
            "canvas width and height must be non-negative",
        ));
    }
    let width_str = format_number(width, op, id, "canvas.width", precision)?;
    let height_str = format_number(height, op, id, "canvas.height", precision)?;
    let viewbox = match map.get("viewBox") {
        Some(Attr::Str(s)) => parse_viewbox(s, op, id, precision)?,
        Some(_) => return Err(err_attr(op, id, "canvas.viewBox", "expected string")),
        None => format!("0 0 {width_str} {height_str}"),
    };
    Ok(Some(Canvas {
        height,
        width_str,
        height_str,
        viewbox,
    }))
}

fn parse_viewbox(
    s: &str,
    op: &Operation,
    id: &str,
    precision: NumberPrecision,
) -> Result<String, SvgRenderError> {
    let parts: Vec<&str> = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() != 4 {
        return Err(err_attr(
            op,
            id,
            "canvas.viewBox",
            "viewBox must contain four numbers",
        ));
    }
    let mut nums = [0.0f64; 4];
    for (i, part) in parts.iter().enumerate() {
        nums[i] = number_from_str(part, op, id, "canvas.viewBox", "viewBox")?;
    }
    if nums[2] < 0.0 || nums[3] < 0.0 {
        return Err(err_attr(
            op,
            id,
            "canvas.viewBox",
            "viewBox width and height must be non-negative",
        ));
    }
    Ok(format!(
        "{} {} {} {}",
        format_finite_unchecked(precision, nums[0]),
        format_finite_unchecked(precision, nums[1]),
        format_finite_unchecked(precision, nums[2]),
        format_finite_unchecked(precision, nums[3])
    ))
}

fn find_first_canvas_op(ops: &[Operation]) -> Option<&Operation> {
    for op in ops {
        if matches!(op_kind(&op.name), Some(OpKind::DrawPage)) && op.attrs.contains_key("canvas") {
            return Some(op);
        }
        for region in &op.regions {
            if let Some(found) = find_first_canvas_op(&region.ops) {
                return Some(found);
            }
        }
    }
    None
}

fn resolve_root_canvas(
    root: &Operation,
    precision: NumberPrecision,
) -> Result<Canvas, SvgRenderError> {
    let root_id = op_id(root)?;
    if let Some(canvas) = parse_canvas_attr(root, root_id, precision)? {
        return Ok(canvas);
    }
    let children = root
        .regions
        .first()
        .map(|r| r.ops.as_slice())
        .unwrap_or(&[]);
    if let Some(page) = find_first_canvas_op(children) {
        let page_id = op_id(page)?;
        if let Some(canvas) = parse_canvas_attr(page, page_id, precision)? {
            return Ok(canvas);
        }
    }
    Ok(default_canvas(precision))
}

// ---------------------------------------------------------------------------
// geometry helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Bbox {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn parse_bbox_dict(
    map: &BTreeMap<String, Attr>,
    op: &Operation,
    id: &str,
    attr: &str,
) -> Result<Bbox, SvgRenderError> {
    let mut values = [0.0f64; 4];
    for (i, key) in ["x", "y", "w", "h"].iter().enumerate() {
        let Some(v) = map.get(*key) else {
            return Err(err_missing_geom(
                op,
                id,
                format!("{attr} is missing required key '{key}'"),
            ));
        };
        let n = attr_number(v)
            .ok_or_else(|| err_geom(op, id, format!("{attr}.{key} must be a number")))?;
        if !n.is_finite() {
            return Err(err_geom(op, id, format!("{attr}.{key} is non-finite")));
        }
        values[i] = n;
    }
    if values[2] < 0.0 || values[3] < 0.0 {
        return Err(err_geom(
            op,
            id,
            format!("{attr} width and height must be non-negative"),
        ));
    }
    Ok(Bbox {
        x: values[0],
        y: values[1],
        w: values[2],
        h: values[3],
    })
}

fn geom_optional_number(
    geom: &BTreeMap<String, Attr>,
    key: &str,
    op: &Operation,
    id: &str,
) -> Result<Option<f64>, SvgRenderError> {
    match geom.get(key) {
        None => Ok(None),
        Some(v) => match attr_number(v) {
            Some(n) if n.is_finite() => Ok(Some(n)),
            Some(_) => Err(err_geom(op, id, format!("geometry.{key} is non-finite"))),
            None => Err(err_geom(op, id, format!("geometry.{key} must be a number"))),
        },
    }
}

fn require_geom_bbox(
    geom: &BTreeMap<String, Attr>,
    op: &Operation,
    id: &str,
) -> Result<Bbox, SvgRenderError> {
    let x = geom_optional_number(geom, "x", op, id)?
        .ok_or_else(|| err_missing_geom(op, id, "geometry requires x"))?;
    let y = geom_optional_number(geom, "y", op, id)?
        .ok_or_else(|| err_missing_geom(op, id, "geometry requires y"))?;
    let w = geom_optional_number(geom, "width", op, id)?
        .or(geom_optional_number(geom, "w", op, id)?)
        .ok_or_else(|| err_missing_geom(op, id, "geometry requires width"))?;
    let h = geom_optional_number(geom, "height", op, id)?
        .or(geom_optional_number(geom, "h", op, id)?)
        .ok_or_else(|| err_missing_geom(op, id, "geometry requires height"))?;
    if w < 0.0 || h < 0.0 {
        return Err(err_geom(
            op,
            id,
            "geometry width and height must be non-negative",
        ));
    }
    Ok(Bbox { x, y, w, h })
}

fn marker_number(
    op: &Operation,
    id: &str,
    map: &BTreeMap<String, Attr>,
    key: &str,
) -> Result<Option<f64>, SvgRenderError> {
    let Some(value) = map.get(key) else {
        return Ok(None);
    };
    let n = attr_number(value)
        .filter(|n| n.is_finite())
        .ok_or_else(|| err_attr(op, id, &format!("markers.{key}"), "expected finite number"))?;
    Ok(Some(n))
}

fn marker_definition(
    op: &Operation,
    id: &str,
    marker_id: &str,
    spec: &BTreeMap<String, Attr>,
    precision: NumberPrecision,
) -> Result<String, SvgRenderError> {
    let width = marker_number(op, id, spec, "width")?.unwrap_or(0.0);
    let height = marker_number(op, id, spec, "height")?.unwrap_or(0.0);
    let ref_x = marker_number(op, id, spec, "ref_x")?.unwrap_or(width / 2.0);
    let ref_y = marker_number(op, id, spec, "ref_y")?.unwrap_or(height / 2.0);
    let view_box = match spec.get("view_box") {
        Some(Attr::Str(s)) => s.clone(),
        Some(_) => return Err(err_attr(op, id, "markers.view_box", "expected string")),
        None => format!(
            "0 0 {} {}",
            format_finite_unchecked(precision, width),
            format_finite_unchecked(precision, height)
        ),
    };
    let orient = match spec.get("orient") {
        Some(Attr::Str(s)) => s.clone(),
        Some(_) => return Err(err_attr(op, id, "markers.orient", "expected string")),
        None => "auto".to_string(),
    };
    let units = match spec.get("marker_units") {
        Some(Attr::Str(s)) => s.clone(),
        Some(_) => return Err(err_attr(op, id, "markers.marker_units", "expected string")),
        None => "userSpaceOnUse".to_string(),
    };
    let fill = match spec.get("fill") {
        Some(Attr::Str(s)) => s.clone(),
        Some(_) => return Err(err_attr(op, id, "markers.fill", "expected string")),
        None => "#000000".to_string(),
    };
    let shape = match spec.get("shape") {
        Some(Attr::Str(s)) => s.as_str(),
        Some(_) => return Err(err_attr(op, id, "markers.shape", "expected string")),
        None => "polygon",
    };
    let mut body = String::new();
    if let Some(Attr::Str(raw)) = spec.get("body") {
        body.push_str(raw);
        if !raw.trim_end().ends_with('>') {
            body.push_str(" />");
        }
        return Ok(format!(
            "<marker id=\"{}\" markerWidth=\"{}\" markerHeight=\"{}\" refX=\"{}\" refY=\"{}\" viewBox=\"{}\" orient=\"{}\" markerUnits=\"{}\">{} </marker>",
            escape_attr(marker_id),
            format_finite_unchecked(precision, width),
            format_finite_unchecked(precision, height),
            format_finite_unchecked(precision, ref_x),
            format_finite_unchecked(precision, ref_y),
            escape_attr(&view_box),
            escape_attr(&orient),
            escape_attr(&units),
            body,
        ));
    }
    match shape {
        "circle" => {
            let cx = marker_number(op, id, spec, "cx")?.unwrap_or(width / 2.0);
            let cy = marker_number(op, id, spec, "cy")?.unwrap_or(height / 2.0);
            let r = marker_number(op, id, spec, "r")?.unwrap_or(width.min(height) / 2.0);
            body.push_str(&format!(
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\"",
                format_finite_unchecked(precision, cx),
                format_finite_unchecked(precision, cy),
                format_finite_unchecked(precision, r),
                escape_attr(&fill),
            ));
        }
        _ => {
            let points = match spec.get("points") {
                Some(value) => parse_points_attr(value, op, id, "markers.points")?,
                None => return Err(err_attr(op, id, "markers.points", "missing marker points")),
            };
            body.push_str(&format!(
                "<polygon points=\"{}\" fill=\"{}\"",
                points_attr_string(&points, precision),
                escape_attr(&fill),
            ));
        }
    }
    if let Some(Attr::Str(stroke)) = spec.get("stroke") {
        body.push_str(&format!(" stroke=\"{}\"", escape_attr(stroke)));
    }
    if let Some(sw) = marker_number(op, id, spec, "stroke_width")? {
        body.push_str(&format!(
            " stroke-width=\"{}\"",
            format_finite_unchecked(precision, sw)
        ));
    }
    if let Some(Attr::Str(dash)) = spec.get("stroke_dasharray") {
        body.push_str(&format!(" stroke-dasharray=\"{}\"", escape_attr(dash)));
    }
    body.push_str(" />");
    Ok(format!(
        "<marker id=\"{}\" markerWidth=\"{}\" markerHeight=\"{}\" refX=\"{}\" refY=\"{}\" viewBox=\"{}\" orient=\"{}\" markerUnits=\"{}\">{} </marker>",
        escape_attr(marker_id),
        format_finite_unchecked(precision, width),
        format_finite_unchecked(precision, height),
        format_finite_unchecked(precision, ref_x),
        format_finite_unchecked(precision, ref_y),
        escape_attr(&view_box),
        escape_attr(&orient),
        escape_attr(&units),
        body,
    ))
}

fn mask_definition(
    op: &Operation,
    id: &str,
    mask_id: &str,
    mask: &BTreeMap<String, Attr>,
    precision: NumberPrecision,
) -> Result<String, SvgRenderError> {
    let x = match mask.get("x") {
        Some(v) => attr_number(v)
            .filter(|n| n.is_finite())
            .ok_or_else(|| err_attr(op, id, "mask.x", "expected finite number"))?,
        None => 0.0,
    };
    let y = match mask.get("y") {
        Some(v) => attr_number(v)
            .filter(|n| n.is_finite())
            .ok_or_else(|| err_attr(op, id, "mask.y", "expected finite number"))?,
        None => 0.0,
    };
    let width = match mask.get("width") {
        Some(v) => attr_number(v)
            .filter(|n| n.is_finite())
            .ok_or_else(|| err_attr(op, id, "mask.width", "expected finite number"))?,
        None => return Err(err_attr(op, id, "mask.width", "missing width")),
    };
    let height = match mask.get("height") {
        Some(v) => attr_number(v)
            .filter(|n| n.is_finite())
            .ok_or_else(|| err_attr(op, id, "mask.height", "expected finite number"))?,
        None => return Err(err_attr(op, id, "mask.height", "missing height")),
    };
    let mut out = format!(
        "<mask id=\"{}\" maskUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"white\"></rect>",
        escape_attr(mask_id),
        format_finite_unchecked(precision, x),
        format_finite_unchecked(precision, y),
        format_finite_unchecked(precision, width),
        format_finite_unchecked(precision, height),
        format_finite_unchecked(precision, x),
        format_finite_unchecked(precision, y),
        format_finite_unchecked(precision, width),
        format_finite_unchecked(precision, height),
    );
    if let Some(rects) = mask.get("rects") {
        let Attr::Array(items) = rects else {
            return Err(err_attr(op, id, "mask.rects", "expected list"));
        };
        for item in items {
            let (rx, ry, rw, rh) = match item {
                Attr::Array(vals) if vals.len() >= 4 => {
                    let num = |idx: usize| -> Result<f64, SvgRenderError> {
                        attr_number(&vals[idx])
                            .filter(|n| n.is_finite())
                            .ok_or_else(|| {
                                err_attr(
                                    op,
                                    id,
                                    "mask.rects",
                                    "rect entries must be finite numbers",
                                )
                            })
                    };
                    (num(0)?, num(1)?, num(2)?, num(3)?)
                }
                Attr::Dict(map) => {
                    let num = |key: &str| -> Result<f64, SvgRenderError> {
                        map.get(key)
                            .and_then(attr_number)
                            .filter(|n| n.is_finite())
                            .ok_or_else(|| {
                                err_attr(
                                    op,
                                    id,
                                    &format!("mask.rects.{key}"),
                                    "expected finite number",
                                )
                            })
                    };
                    (num("x")?, num("y")?, num("width")?, num("height")?)
                }
                _ => {
                    return Err(err_attr(
                        op,
                        id,
                        "mask.rects",
                        "rect must be [x, y, w, h] or {x, y, width, height}",
                    ));
                }
            };
            out.push_str(&format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"black\"></rect>",
                format_finite_unchecked(precision, rx),
                format_finite_unchecked(precision, ry),
                format_finite_unchecked(precision, rw),
                format_finite_unchecked(precision, rh),
            ));
        }
    }
    if let Some(paths) = mask.get("paths") {
        let Attr::Array(items) = paths else {
            return Err(err_attr(op, id, "mask.paths", "expected list"));
        };
        for item in items {
            let Attr::Dict(map) = item else {
                return Err(err_attr(
                    op,
                    id,
                    "mask.paths",
                    "path must be {d, stroke_width, dash}",
                ));
            };
            let Attr::Str(d) = map
                .get("d")
                .ok_or_else(|| err_attr(op, id, "mask.paths.d", "missing d"))?
            else {
                return Err(err_attr(op, id, "mask.paths.d", "expected string"));
            };
            let width = map.get("stroke_width").and_then(attr_number).unwrap_or(1.0);
            if !width.is_finite() || width < 0.0 {
                return Err(err_attr(
                    op,
                    id,
                    "mask.paths.stroke_width",
                    "expected non-negative finite number",
                ));
            }
            let dash = match map.get("dash") {
                Some(Attr::Str(dash)) if !dash.trim().is_empty() => {
                    format!("stroke-dasharray:{};", escape_attr(dash))
                }
                Some(Attr::Str(_)) | None => String::new(),
                Some(_) => return Err(err_attr(op, id, "mask.paths.dash", "expected string")),
            };
            let linejoin = match map.get("linejoin") {
                Some(Attr::Str(join)) if !join.trim().is_empty() => {
                    format!("stroke-linejoin:{};", escape_attr(join))
                }
                Some(Attr::Str(_)) | None => String::new(),
                Some(_) => return Err(err_attr(op, id, "mask.paths.linejoin", "expected string")),
            };
            out.push_str(&format!(
                "<path d=\"{}\" style=\"stroke-width:{};{}{}stroke:#000;fill:none;opacity:1;\"/>",
                escape_attr(d),
                format_finite_unchecked(precision, width),
                dash,
                linejoin,
            ));
        }
    }
    out.push_str("</mask>");
    Ok(out)
}

fn parse_points_attr(
    value: &Attr,
    op: &Operation,
    id: &str,
    attr: &str,
) -> Result<Vec<(f64, f64)>, SvgRenderError> {
    let Attr::Array(items) = value else {
        return Err(err_geom(op, id, format!("{attr} must be a list of points")));
    };
    let mut out: Vec<(f64, f64)> = Vec::new();
    // Flat numeric list: x0 y0 x1 y1 ...
    if !items.is_empty() && items.iter().all(|i| attr_number(i).is_some()) {
        if items.len() % 2 != 0 {
            return Err(err_geom(
                op,
                id,
                format!("{attr} flat point list must have even length"),
            ));
        }
        for pair in items.chunks(2) {
            let x = attr_number(&pair[0]).unwrap();
            let y = attr_number(&pair[1]).unwrap();
            if !x.is_finite() || !y.is_finite() {
                return Err(err_geom(
                    op,
                    id,
                    format!("{attr} contains non-finite point"),
                ));
            }
            out.push((x, y));
        }
        return Ok(out);
    }
    for item in items {
        match item {
            Attr::Array(pair) => {
                if pair.len() < 2 {
                    return Err(err_geom(
                        op,
                        id,
                        format!("{attr} point must have at least two coordinates"),
                    ));
                }
                let x = attr_number(&pair[0])
                    .ok_or_else(|| err_geom(op, id, format!("{attr} point x must be a number")))?;
                let y = attr_number(&pair[1])
                    .ok_or_else(|| err_geom(op, id, format!("{attr} point y must be a number")))?;
                if !x.is_finite() || !y.is_finite() {
                    return Err(err_geom(
                        op,
                        id,
                        format!("{attr} contains non-finite point"),
                    ));
                }
                out.push((x, y));
            }
            Attr::Dict(map) => {
                let x = map
                    .get("x")
                    .and_then(attr_number)
                    .ok_or_else(|| err_geom(op, id, format!("{attr} point requires x")))?;
                let y = map
                    .get("y")
                    .and_then(attr_number)
                    .ok_or_else(|| err_geom(op, id, format!("{attr} point requires y")))?;
                if !x.is_finite() || !y.is_finite() {
                    return Err(err_geom(
                        op,
                        id,
                        format!("{attr} contains non-finite point"),
                    ));
                }
                out.push((x, y));
            }
            _ => {
                return Err(err_geom(
                    op,
                    id,
                    format!("{attr} point must be [x, y] or {{x, y}}"),
                ));
            }
        }
    }
    if out.is_empty() {
        return Err(err_missing_geom(op, id, format!("{attr} is empty")));
    }
    Ok(out)
}

fn points_bbox(points: &[(f64, f64)]) -> Bbox {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in points {
        min_x = min_x.min(*x);
        min_y = min_y.min(*y);
        max_x = max_x.max(*x);
        max_y = max_y.max(*y);
    }
    Bbox {
        x: min_x,
        y: min_y,
        w: (max_x - min_x).max(0.0),
        h: (max_y - min_y).max(0.0),
    }
}

fn points_attr_string(points: &[(f64, f64)], precision: NumberPrecision) -> String {
    points
        .iter()
        .map(|(x, y)| {
            format!(
                "{},{}",
                format_finite_unchecked(precision, *x),
                format_finite_unchecked(precision, *y)
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn path_from_points(points: &[(f64, f64)], precision: NumberPrecision) -> String {
    let mut d = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        let xs = format_finite_unchecked(precision, *x);
        let ys = format_finite_unchecked(precision, *y);
        if i == 0 {
            d.push_str(&format!("M{xs} {ys}"));
        } else {
            d.push_str(&format!(" L{xs} {ys}"));
        }
    }
    d
}

/// Validate SVG path data enough to reject empty/invalid/non-finite input.
fn validate_path_data(d: &str, op: &Operation, id: &str) -> Result<(), SvgRenderError> {
    let trimmed = d.trim();
    if trimmed.is_empty() {
        return Err(err_missing_geom(op, id, "path data is empty"));
    }
    let first = trimmed.chars().next().unwrap();
    if !matches!(first, 'M' | 'm') {
        return Err(err_geom(
            op,
            id,
            "path data must start with a moveto (M/m) command",
        ));
    }
    let allowed_cmds = "MmLlHhVvCcSsQqTtAaZz";
    let mut chars = trimmed.chars().peekable();
    let mut number_tokens = 0usize;
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || c == ',' {
            chars.next();
            continue;
        }
        if c.is_ascii_alphabetic() {
            if !allowed_cmds.contains(c) {
                return Err(err_geom(
                    op,
                    id,
                    format!("path data contains unsupported token '{c}'"),
                ));
            }
            chars.next();
            continue;
        }
        if c.is_ascii_digit() || matches!(c, '+' | '-' | '.') {
            let mut token = String::new();
            while let Some(&nc) = chars.peek() {
                if nc.is_ascii_digit() || matches!(nc, '+' | '-' | '.' | 'e' | 'E') {
                    token.push(nc);
                    chars.next();
                } else {
                    break;
                }
            }
            let value: f64 = token
                .parse()
                .map_err(|_| err_geom(op, id, format!("invalid path number '{token}'")))?;
            if !value.is_finite() {
                return Err(err_geom(
                    op,
                    id,
                    format!("non-finite path number '{token}'"),
                ));
            }
            number_tokens += 1;
            continue;
        }
        return Err(err_geom(
            op,
            id,
            format!("path data contains invalid character '{c}'"),
        ));
    }
    if number_tokens == 0 {
        return Err(err_geom(op, id, "path data contains no coordinates"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// paint helpers
// ---------------------------------------------------------------------------

struct StopSpec {
    offset: f64,
    color: String,
    opacity: Option<f64>,
}

fn parse_stop_color(value: &Attr) -> Option<String> {
    match value {
        Attr::Str(s) => {
            let color = s.split(':').next().unwrap_or(s);
            if color.is_empty() {
                None
            } else {
                Some(color.to_string())
            }
        }
        Attr::Dict(m) => match m.get("color").or_else(|| m.get("stop_color")) {
            Some(Attr::Str(s)) => Some(s.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn parse_stop(value: &Attr, index: usize, count: usize) -> Result<StopSpec, SvgRenderError> {
    let default_offset = if count <= 1 {
        0.0
    } else {
        index as f64 / (count - 1) as f64
    };
    match value {
        Attr::Str(s) => {
            let mut parts = s.split(':');
            let color = parts.next().unwrap_or("").trim().to_string();
            if color.is_empty() {
                return Err(SvgRenderError::InvalidAttribute {
                    op: String::new(),
                    id: String::new(),
                    attribute: "fill.stops".into(),
                    detail: "gradient stop has empty color".into(),
                });
            }
            let mut offset = default_offset;
            let mut opacity = None;
            if let Some(second) = parts.next() {
                let parsed: f64 =
                    second
                        .trim()
                        .parse()
                        .map_err(|_| SvgRenderError::InvalidAttribute {
                            op: String::new(),
                            id: String::new(),
                            attribute: "fill.stops".into(),
                            detail: format!("invalid gradient stop value '{}'", second.trim()),
                        })?;
                if !parsed.is_finite() {
                    return Err(SvgRenderError::InvalidAttribute {
                        op: String::new(),
                        id: String::new(),
                        attribute: "fill.stops".into(),
                        detail: "non-finite gradient stop value".into(),
                    });
                }
                if count > 1 {
                    offset = parsed;
                } else {
                    opacity = Some(parsed);
                }
            }
            if let Some(third) = parts.next() {
                let parsed: f64 =
                    third
                        .trim()
                        .parse()
                        .map_err(|_| SvgRenderError::InvalidAttribute {
                            op: String::new(),
                            id: String::new(),
                            attribute: "fill.stops".into(),
                            detail: format!("invalid gradient stop opacity '{}'", third.trim()),
                        })?;
                if !parsed.is_finite() {
                    return Err(SvgRenderError::InvalidAttribute {
                        op: String::new(),
                        id: String::new(),
                        attribute: "fill.stops".into(),
                        detail: "non-finite gradient stop opacity".into(),
                    });
                }
                opacity = Some(parsed);
            }
            Ok(StopSpec {
                offset,
                color,
                opacity,
            })
        }
        Attr::Dict(m) => {
            let color =
                parse_stop_color(value).ok_or_else(|| SvgRenderError::InvalidAttribute {
                    op: String::new(),
                    id: String::new(),
                    attribute: "fill.stops".into(),
                    detail: "gradient stop requires color".into(),
                })?;
            let offset = match m.get("offset") {
                Some(v) => attr_number(v).ok_or_else(|| SvgRenderError::InvalidAttribute {
                    op: String::new(),
                    id: String::new(),
                    attribute: "fill.stops".into(),
                    detail: "gradient stop offset must be a number".into(),
                })?,
                None => default_offset,
            };
            if !offset.is_finite() {
                return Err(SvgRenderError::InvalidAttribute {
                    op: String::new(),
                    id: String::new(),
                    attribute: "fill.stops".into(),
                    detail: "non-finite gradient stop offset".into(),
                });
            }
            let opacity = match m.get("opacity").or_else(|| m.get("stop_opacity")) {
                Some(v) => {
                    let n = attr_number(v).ok_or_else(|| SvgRenderError::InvalidAttribute {
                        op: String::new(),
                        id: String::new(),
                        attribute: "fill.stops".into(),
                        detail: "gradient stop opacity must be a number".into(),
                    })?;
                    if !n.is_finite() {
                        return Err(SvgRenderError::InvalidAttribute {
                            op: String::new(),
                            id: String::new(),
                            attribute: "fill.stops".into(),
                            detail: "non-finite gradient stop opacity".into(),
                        });
                    }
                    Some(n)
                }
                None => None,
            };
            Ok(StopSpec {
                offset,
                color,
                opacity,
            })
        }
        _ => Err(SvgRenderError::InvalidAttribute {
            op: String::new(),
            id: String::new(),
            attribute: "fill.stops".into(),
            detail: "gradient stop must be a string or dictionary".into(),
        }),
    }
}

fn simple_fill_color(map: &BTreeMap<String, Attr>) -> Option<String> {
    if let Some(Attr::Str(s)) = map
        .get("color")
        .or_else(|| map.get("value"))
        .or_else(|| map.get("paint"))
    {
        return Some(s.clone());
    }
    if let Some(Attr::Array(stops)) = map.get("stops")
        && let Some(first) = stops.first()
    {
        return parse_stop_color(first);
    }
    None
}

fn color_from_attr(value: &Attr) -> Option<String> {
    match value {
        Attr::Str(s) => {
            if s.is_empty() {
                None
            } else {
                Some(s.clone())
            }
        }
        Attr::Dict(map) => simple_fill_color(map),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// transform / layer / clip
// ---------------------------------------------------------------------------

fn transform_string(
    op: &Operation,
    raw_id: &str,
    precision: NumberPrecision,
) -> Result<Option<String>, SvgRenderError> {
    let Some(value) = op.attrs.get("transform") else {
        return Ok(None);
    };
    let Attr::Dict(map) = value else {
        return Err(err_attr(op, raw_id, "transform", "expected dictionary"));
    };
    let mut parts: Vec<String> = Vec::new();

    let mut tx = 0.0f64;
    let mut ty = 0.0f64;
    let mut has_translate = false;
    let set_translate_pair = |x: f64, y: f64, tx: &mut f64, ty: &mut f64, has: &mut bool| {
        *tx = x;
        *ty = y;
        *has = true;
    };
    if let Some(v) = map.get("translate") {
        let (x, y) = parse_pair_value(v, op, raw_id, "transform.translate")?;
        set_translate_pair(x, y, &mut tx, &mut ty, &mut has_translate);
    }
    if let Some(v) = map.get("translate_x").or_else(|| map.get("tx")) {
        tx = style_number_attr(v, op, raw_id, "transform.translate_x")?;
        has_translate = true;
    }
    if let Some(v) = map.get("translate_y").or_else(|| map.get("ty")) {
        ty = style_number_attr(v, op, raw_id, "transform.translate_y")?;
        has_translate = true;
    }
    if has_translate && (tx != 0.0 || ty != 0.0) {
        parts.push(format!(
            "translate({} {})",
            format_finite_unchecked(precision, tx),
            format_finite_unchecked(precision, ty)
        ));
    }

    if let Some(v) = map.get("rotate") {
        let angle = style_number_attr(v, op, raw_id, "transform.rotate")?;
        if angle != 0.0 {
            if let (Some(cx), Some(cy)) = (
                map.get("cx").or_else(|| map.get("center_x")),
                map.get("cy").or_else(|| map.get("center_y")),
            ) {
                let cx = style_number_attr(cx, op, raw_id, "transform.cx")?;
                let cy = style_number_attr(cy, op, raw_id, "transform.cy")?;
                parts.push(format!(
                    "rotate({} {} {})",
                    format_finite_unchecked(precision, angle),
                    format_finite_unchecked(precision, cx),
                    format_finite_unchecked(precision, cy)
                ));
            } else {
                parts.push(format!(
                    "rotate({})",
                    format_finite_unchecked(precision, angle)
                ));
            }
        }
    }

    let mut sx = 1.0f64;
    let mut sy = 1.0f64;
    let mut has_scale = false;
    if let Some(v) = map.get("scale") {
        let (x, y) = parse_scale_value(v, op, raw_id, "transform.scale")?;
        sx = x;
        sy = y;
        has_scale = true;
    }
    if let Some(v) = map.get("scale_x").or_else(|| map.get("sx")) {
        sx = style_number_attr(v, op, raw_id, "transform.scale_x")?;
        has_scale = true;
    }
    if let Some(v) = map.get("scale_y").or_else(|| map.get("sy")) {
        sy = style_number_attr(v, op, raw_id, "transform.scale_y")?;
        has_scale = true;
    }
    let mirror = match map.get("mirror") {
        Some(Attr::Bool(b)) => *b,
        Some(_) => return Err(err_attr(op, raw_id, "transform.mirror", "expected bool")),
        None => false,
    };
    if mirror {
        sx = -sx;
        has_scale = true;
    }
    if has_scale && (sx != 1.0 || sy != 1.0) {
        parts.push(format!(
            "scale({} {})",
            format_finite_unchecked(precision, sx),
            format_finite_unchecked(precision, sy)
        ));
    }

    if let Some(v) = map.get("skew_x").or_else(|| map.get("skewx")) {
        let angle = style_number_attr(v, op, raw_id, "transform.skew_x")?;
        if angle != 0.0 {
            parts.push(format!(
                "skewX({})",
                format_finite_unchecked(precision, angle)
            ));
        }
    }
    if let Some(v) = map.get("skew_y").or_else(|| map.get("skewy")) {
        let angle = style_number_attr(v, op, raw_id, "transform.skew_y")?;
        if angle != 0.0 {
            parts.push(format!(
                "skewY({})",
                format_finite_unchecked(precision, angle)
            ));
        }
    }
    if let Some(v) = map.get("matrix") {
        let vals = match v {
            Attr::Array(items) if items.len() == 6 => {
                let mut vals = [0.0f64; 6];
                for (i, item) in items.iter().enumerate() {
                    vals[i] = attr_number(item).ok_or_else(|| {
                        err_attr(
                            op,
                            raw_id,
                            "transform.matrix",
                            "matrix entries must be numbers",
                        )
                    })?;
                    if !vals[i].is_finite() {
                        return Err(err_attr(
                            op,
                            raw_id,
                            "transform.matrix",
                            "matrix entry is non-finite",
                        ));
                    }
                }
                vals
            }
            Attr::Str(s) => {
                let toks: Vec<&str> = s
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|p| !p.is_empty())
                    .collect();
                if toks.len() != 6 {
                    return Err(err_attr(
                        op,
                        raw_id,
                        "transform.matrix",
                        "matrix string must contain six numbers",
                    ));
                }
                let mut vals = [0.0f64; 6];
                for (i, tok) in toks.iter().enumerate() {
                    vals[i] = number_from_str(tok, op, raw_id, "transform.matrix", "matrix")?;
                }
                vals
            }
            _ => {
                return Err(err_attr(
                    op,
                    raw_id,
                    "transform.matrix",
                    "expected six-number list or string",
                ));
            }
        };
        parts.push(format!(
            "matrix({} {} {} {} {} {})",
            format_finite_unchecked(precision, vals[0]),
            format_finite_unchecked(precision, vals[1]),
            format_finite_unchecked(precision, vals[2]),
            format_finite_unchecked(precision, vals[3]),
            format_finite_unchecked(precision, vals[4]),
            format_finite_unchecked(precision, vals[5])
        ));
    }

    if parts.is_empty() {
        Ok(None)
    } else {
        Ok(Some(parts.join(" ")))
    }
}

fn parse_pair_value(
    value: &Attr,
    op: &Operation,
    id: &str,
    attr: &str,
) -> Result<(f64, f64), SvgRenderError> {
    match value {
        Attr::Array(items) => {
            if items.is_empty() || items.len() > 2 {
                return Err(err_attr(op, id, attr, "expected one or two numbers"));
            }
            let x =
                attr_number(&items[0]).ok_or_else(|| err_attr(op, id, attr, "expected number"))?;
            let y = if items.len() == 2 {
                attr_number(&items[1]).ok_or_else(|| err_attr(op, id, attr, "expected number"))?
            } else {
                x
            };
            if !x.is_finite() || !y.is_finite() {
                return Err(err_attr(op, id, attr, "non-finite transform value"));
            }
            Ok((x, y))
        }
        Attr::Dict(map) => {
            let x = map
                .get("x")
                .and_then(attr_number)
                .ok_or_else(|| err_attr(op, id, attr, "dictionary requires x"))?;
            let y = map.get("y").and_then(attr_number).unwrap_or(x);
            if !x.is_finite() || !y.is_finite() {
                return Err(err_attr(op, id, attr, "non-finite transform value"));
            }
            Ok((x, y))
        }
        Attr::Str(s) => {
            let toks: Vec<&str> = s
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|p| !p.is_empty())
                .collect();
            if toks.is_empty() || toks.len() > 2 {
                return Err(err_attr(op, id, attr, "expected one or two numbers"));
            }
            let x = number_from_str(toks[0], op, id, attr, "transform")?;
            let y = if toks.len() == 2 {
                number_from_str(toks[1], op, id, attr, "transform")?
            } else {
                x
            };
            Ok((x, y))
        }
        _ => Err(err_attr(
            op,
            id,
            attr,
            "expected pair/list/dictionary/string",
        )),
    }
}

fn parse_scale_value(
    value: &Attr,
    op: &Operation,
    id: &str,
    attr: &str,
) -> Result<(f64, f64), SvgRenderError> {
    match value {
        Attr::Float(_) | Attr::Int(_) => {
            let v = attr_number(value).unwrap();
            if !v.is_finite() {
                return Err(err_attr(op, id, attr, "non-finite scale"));
            }
            Ok((v, v))
        }
        _ => parse_pair_value(value, op, id, attr),
    }
}

fn style_number_attr(
    value: &Attr,
    op: &Operation,
    id: &str,
    attr: &str,
) -> Result<f64, SvgRenderError> {
    match attr_number(value) {
        Some(n) if n.is_finite() => Ok(n),
        Some(_) => Err(err_attr(op, id, attr, "non-finite number")),
        None => Err(err_attr(op, id, attr, "expected number")),
    }
}

fn push_layer_attrs(
    op: &Operation,
    raw_id: &str,
    attrs: &mut Vec<(String, String)>,
) -> Result<(), SvgRenderError> {
    let Some(value) = op.attrs.get("layer") else {
        return Ok(());
    };
    let Attr::Dict(map) = value else {
        return Err(err_attr(op, raw_id, "layer", "expected dictionary"));
    };
    for (key, attr_name) in [
        ("stack", "data-layer-stack"),
        ("group", "data-layer-group"),
        ("role", "data-layer-role"),
    ] {
        if let Some(v) = map.get(key) {
            match v {
                Attr::Str(s) => push_attr(attrs, attr_name, s.clone()),
                _ => {
                    return Err(err_attr(
                        op,
                        raw_id,
                        &format!("layer.{key}"),
                        "expected string",
                    ));
                }
            }
        }
    }
    if let Some(v) = map.get("z") {
        match v {
            Attr::Int(z) => push_attr(attrs, "data-layer-z", z.to_string()),
            _ => return Err(err_attr(op, raw_id, "layer.z", "expected integer")),
        }
    }
    Ok(())
}

fn clip_shape_element(
    shape: &str,
    bbox: Bbox,
    op: &Operation,
    raw_id: &str,
    attr: &str,
    precision: NumberPrecision,
) -> Result<String, SvgRenderError> {
    let token = normalize_token(shape);
    let x = format_finite_unchecked(precision, bbox.x);
    let y = format_finite_unchecked(precision, bbox.y);
    let w = format_finite_unchecked(precision, bbox.w);
    let h = format_finite_unchecked(precision, bbox.h);
    let tag = match token.as_str() {
        "" | "rect" | "rectangle" | "box" | "square" => "rect",
        "roundrect" | "roundrectangle" | "rounded" | "roundedrect" => "roundrect",
        "ellipse" | "oval" => "ellipse",
        "circle" => "circle",
        _ => {
            return Err(err_unsupported_geom(
                op,
                raw_id,
                format!("{attr} uses unsupported clip shape '{shape}'"),
            ));
        }
    };
    Ok(match tag {
        "rect" => format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"/>"),
        "roundrect" => {
            let r = format_finite_unchecked(precision, (bbox.w.min(bbox.h) * 0.1).max(0.0));
            format!(
                "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{r}\" ry=\"{r}\"/>"
            )
        }
        "ellipse" => {
            let cx = format_finite_unchecked(precision, bbox.x + bbox.w / 2.0);
            let cy = format_finite_unchecked(precision, bbox.y + bbox.h / 2.0);
            let rx = format_finite_unchecked(precision, bbox.w / 2.0);
            let ry = format_finite_unchecked(precision, bbox.h / 2.0);
            format!("<ellipse cx=\"{cx}\" cy=\"{cy}\" rx=\"{rx}\" ry=\"{ry}\"/>")
        }
        "circle" => {
            let cx = format_finite_unchecked(precision, bbox.x + bbox.w / 2.0);
            let cy = format_finite_unchecked(precision, bbox.y + bbox.h / 2.0);
            let r = format_finite_unchecked(precision, bbox.w.min(bbox.h) / 2.0);
            format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\"/>")
        }
        _ => unreachable!(),
    })
}

// ---------------------------------------------------------------------------
// renderer
// ---------------------------------------------------------------------------

struct Renderer {
    ids: IdAllocator,
    defs: Vec<String>,
    page_cursor_y: f64,
    precision: NumberPrecision,
}

fn z_key(op: &Operation) -> i64 {
    if let Some(Attr::Int(z)) = op.attrs.get("z") {
        return *z;
    }
    if let Some(Attr::Dict(layer)) = op.attrs.get("layer")
        && let Some(Attr::Int(z)) = layer.get("z")
    {
        return *z;
    }
    0
}

impl Renderer {
    fn new(precision: NumberPrecision) -> Renderer {
        Renderer {
            ids: IdAllocator::new(),
            defs: Vec::new(),
            page_cursor_y: 0.0,
            precision,
        }
    }

    fn render_ops(
        &mut self,
        ops: &[Operation],
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        let mut ordered: Vec<&Operation> = ops.iter().collect();
        ordered.sort_by_key(|op| z_key(op));
        for op in ordered {
            self.render_op(op, indent, out)?;
        }
        Ok(())
    }

    fn render_op(
        &mut self,
        op: &Operation,
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        match op_kind(&op.name) {
            Some(OpKind::DrawScene) => self.render_scene_nested(op, indent, out),
            Some(OpKind::DrawPage) => self.render_page(op, indent, out),
            Some(OpKind::DrawGroup) => self.render_group(op, indent, out),
            Some(OpKind::DrawShape) => self.render_shape(op, indent, out),
            Some(OpKind::DrawPath) => self.render_path(op, indent, out),
            Some(OpKind::DrawText) => self.render_text(op, indent, out),
            Some(OpKind::DrawImage) => self.render_image(op, indent, out),
            Some(OpKind::DrawConnector) => self.render_connector(op, indent, out),
            // Semantic metadata never affects visuals.
            Some(OpKind::DrawMetadata) => Ok(()),
            _ => Err(SvgRenderError::UnsupportedOp {
                op: op.name.clone(),
                id: op_id_raw(op),
                detail: "operation is not supported by the SVG renderer".into(),
            }),
        }
    }

    fn clip_attr(
        &mut self,
        op: &Operation,
        raw_id: &str,
        elem_id: &str,
        owner_bbox: Option<Bbox>,
    ) -> Result<Option<String>, SvgRenderError> {
        let Some(value) = op.attrs.get("clip") else {
            return Ok(None);
        };
        let Attr::Dict(map) = value else {
            return Err(err_attr(op, raw_id, "clip", "expected dictionary"));
        };
        let bbox = match map.get("bounds") {
            Some(Attr::Str(s)) => parse_clip_bounds(s, op, raw_id)?,
            Some(_) => return Err(err_attr(op, raw_id, "clip.bounds", "expected string")),
            None => owner_bbox.ok_or_else(|| {
                err_attr(
                    op,
                    raw_id,
                    "clip",
                    "clip requires bounds unless the element has a bounding box",
                )
            })?,
        };
        if bbox.w <= 0.0 || bbox.h <= 0.0 {
            return Err(err_attr(
                op,
                raw_id,
                "clip",
                "clip bounds width and height must be positive",
            ));
        }
        let shape = match map.get("shape") {
            Some(Attr::Str(s)) => s.clone(),
            Some(_) => return Err(err_attr(op, raw_id, "clip.shape", "expected string")),
            None => "rect".to_string(),
        };
        let clip_id = self.ids.fresh(&format!("{elem_id}-clip"));
        let shape_xml = clip_shape_element(&shape, bbox, op, raw_id, "clip.shape", self.precision)?;
        self.defs
            .push(format!("<clipPath id=\"{clip_id}\">{shape_xml}</clipPath>"));
        Ok(Some(format!("url(#{clip_id})")))
    }

    fn shape_clip_attr(
        &mut self,
        op: &Operation,
        raw_id: &str,
        elem_id: &str,
        bbox: Bbox,
    ) -> Result<Option<String>, SvgRenderError> {
        let Some(value) = op.attrs.get("shape_clip") else {
            return Ok(None);
        };
        let Attr::Str(shape) = value else {
            return Err(err_attr(op, raw_id, "shape_clip", "expected string"));
        };
        if shape.trim().is_empty() {
            return Ok(None);
        }
        let clip_id = self.ids.fresh(&format!("{elem_id}-shape-clip"));
        let shape_xml = clip_shape_element(shape, bbox, op, raw_id, "shape_clip", self.precision)?;
        self.defs
            .push(format!("<clipPath id=\"{clip_id}\">{shape_xml}</clipPath>"));
        Ok(Some(format!("url(#{clip_id})")))
    }

    fn fill_attrs(
        &mut self,
        op: &Operation,
        raw_id: &str,
        elem_id: &str,
        value: &Attr,
    ) -> Result<Vec<(String, String)>, SvgRenderError> {
        let Attr::Dict(map) = value else {
            return Err(err_attr(op, raw_id, "fill", "expected dictionary"));
        };
        let mut attrs: Vec<(String, String)> = Vec::new();
        let kind = match map.get("kind") {
            Some(Attr::Str(s)) => s.clone(),
            Some(_) => return Err(err_attr(op, raw_id, "fill.kind", "expected string")),
            None => String::new(),
        };
        let kind_token = normalize_token(&kind);
        let opacity = match map.get("opacity").or_else(|| map.get("alpha")) {
            Some(v) => {
                let n = style_number_attr(v, op, raw_id, "fill.opacity")?;
                Some(format_finite_unchecked(self.precision, n))
            }
            None => None,
        };
        if kind_token == "none" {
            push_attr(&mut attrs, "fill", "none");
            return Ok(attrs);
        }
        let is_radial = kind_token.contains("radial");
        let is_gradient =
            is_radial || kind_token.contains("gradient") || kind_token.contains("linear");
        if is_gradient {
            let stops = match map.get("stops") {
                Some(Attr::Array(items)) if !items.is_empty() => items,
                Some(Attr::Array(_)) | None => {
                    let color = simple_fill_color(map).unwrap_or_else(|| "#000000".into());
                    push_attr(&mut attrs, "fill", color);
                    if let Some(o) = opacity {
                        push_attr(&mut attrs, "fill-opacity", o);
                    }
                    return Ok(attrs);
                }
                Some(_) => return Err(err_attr(op, raw_id, "fill.stops", "expected list")),
            };
            let mut parsed_stops: Vec<StopSpec> = Vec::new();
            for (i, stop) in stops.iter().enumerate() {
                let parsed = parse_stop(stop, i, stops.len()).map_err(|e| match e {
                    SvgRenderError::InvalidAttribute {
                        attribute, detail, ..
                    } => err_attr(op, raw_id, &attribute, detail),
                    other => other,
                })?;
                parsed_stops.push(parsed);
            }
            let grad_id = self.ids.fresh(&format!("{elem_id}-fill"));
            let mut def = String::new();
            if is_radial {
                def.push_str(&format!(
                    "<radialGradient id=\"{grad_id}\" cx=\"50%\" cy=\"50%\" r=\"50%\">"
                ));
            } else {
                let coord = |key: &str, default: &'static str| -> String {
                    match map.get(key) {
                        Some(Attr::Str(value)) if !value.is_empty() => value.clone(),
                        _ => default.to_string(),
                    }
                };
                def.push_str(&format!(
                    "<linearGradient id=\"{grad_id}\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">",
                    escape_attr(&coord("x1", "0%")),
                    escape_attr(&coord("y1", "0%")),
                    escape_attr(&coord("x2", "100%")),
                    escape_attr(&coord("y2", "0%")),
                ));
            }
            for stop in &parsed_stops {
                def.push_str(&format!(
                    "<stop offset=\"{}\" stop-color=\"{}\"",
                    format_finite_unchecked(self.precision, stop.offset),
                    escape_attr(&stop.color)
                ));
                if let Some(o) = stop.opacity {
                    def.push_str(&format!(
                        " stop-opacity=\"{}\"",
                        format_finite_unchecked(self.precision, o)
                    ));
                }
                def.push_str("/>");
            }
            def.push_str(if is_radial {
                "</radialGradient>"
            } else {
                "</linearGradient>"
            });
            self.defs.push(def);
            push_attr(&mut attrs, "fill", format!("url(#{grad_id})"));
            if let Some(o) = opacity {
                push_attr(&mut attrs, "fill-opacity", o);
            }
            return Ok(attrs);
        }
        let color = simple_fill_color(map).unwrap_or_else(|| "#000000".into());
        if kind_token == "pattern" && map.get("color").is_none() && map.get("stops").is_none() {
            push_attr(&mut attrs, "fill", "none");
            return Ok(attrs);
        }
        push_attr(&mut attrs, "fill", color);
        if let Some(o) = opacity {
            push_attr(&mut attrs, "fill-opacity", o);
        }
        Ok(attrs)
    }

    fn stroke_attrs(
        &mut self,
        op: &Operation,
        raw_id: &str,
        value: Option<&Attr>,
        default_line: bool,
    ) -> Result<Vec<(String, String)>, SvgRenderError> {
        let Some(value) = value else {
            if default_line {
                return Ok(vec![
                    ("stroke".into(), "#000000".into()),
                    ("stroke-width".into(), "1".into()),
                ]);
            }
            return Ok(Vec::new());
        };
        let Attr::Dict(map) = value else {
            return Err(err_attr(op, raw_id, "stroke", "expected dictionary"));
        };
        let mut attrs: Vec<(String, String)> = Vec::new();
        let color = match map
            .get("color")
            .or_else(|| map.get("value"))
            .or_else(|| map.get("paint"))
        {
            Some(Attr::Str(s)) => s.clone(),
            Some(_) => return Err(err_attr(op, raw_id, "stroke.color", "expected string")),
            None => "#000000".to_string(),
        };
        let width = match map.get("width") {
            Some(v) => {
                let n = style_number_attr(v, op, raw_id, "stroke.width")?;
                if n < 0.0 {
                    return Err(err_attr(
                        op,
                        raw_id,
                        "stroke.width",
                        "stroke width must be non-negative",
                    ));
                }
                n
            }
            None => 1.0,
        };
        let kind_token = match map.get("kind") {
            Some(Attr::Str(kind)) => normalize_token(kind),
            Some(_) => return Err(err_attr(op, raw_id, "stroke.kind", "expected string")),
            None => String::new(),
        };
        let is_radial = kind_token.contains("radial");
        let is_gradient = is_radial
            || kind_token.contains("gradient")
            || kind_token.contains("linear")
            || map.get("stops").is_some();
        let paint = if is_gradient {
            let stops: &[Attr] = match map.get("stops") {
                Some(Attr::Array(items)) if !items.is_empty() => items,
                Some(Attr::Array(_)) | None => &[],
                Some(_) => return Err(err_attr(op, raw_id, "stroke.stops", "expected list")),
            };
            if stops.is_empty() {
                color
            } else {
                let mut parsed_stops: Vec<StopSpec> = Vec::new();
                for (i, stop) in stops.iter().enumerate() {
                    let parsed = parse_stop(stop, i, stops.len()).map_err(|e| match e {
                        SvgRenderError::InvalidAttribute {
                            attribute, detail, ..
                        } => err_attr(op, raw_id, &attribute, detail),
                        other => other,
                    })?;
                    parsed_stops.push(parsed);
                }
                let grad_id = self.ids.fresh(&format!("{raw_id}-stroke"));
                let mut def = String::new();
                if is_radial {
                    def.push_str(&format!(
                        "<radialGradient id=\"{grad_id}\" cx=\"50%\" cy=\"50%\" r=\"50%\">"
                    ));
                } else {
                    let coord = |key: &str, default: &'static str| -> String {
                        match map.get(key) {
                            Some(Attr::Str(value)) if !value.is_empty() => value.clone(),
                            _ => default.to_string(),
                        }
                    };
                    def.push_str(&format!(
                        "<linearGradient id=\"{grad_id}\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">",
                        escape_attr(&coord("x1", "0%")),
                        escape_attr(&coord("y1", "0%")),
                        escape_attr(&coord("x2", "100%")),
                        escape_attr(&coord("y2", "0%")),
                    ));
                }
                for stop in &parsed_stops {
                    def.push_str(&format!(
                        "<stop offset=\"{}\" stop-color=\"{}\"",
                        format_finite_unchecked(self.precision, stop.offset),
                        escape_attr(&stop.color)
                    ));
                    if let Some(o) = stop.opacity {
                        def.push_str(&format!(
                            " stop-opacity=\"{}\"",
                            format_finite_unchecked(self.precision, o)
                        ));
                    }
                    def.push_str("/>");
                }
                def.push_str(if is_radial {
                    "</radialGradient>"
                } else {
                    "</linearGradient>"
                });
                self.defs.push(def);
                format!("url(#{grad_id})")
            }
        } else {
            color
        };
        push_attr(&mut attrs, "stroke", paint);
        push_attr(
            &mut attrs,
            "stroke-width",
            format_finite_unchecked(self.precision, width),
        );
        if let Some(v) = map.get("opacity").or_else(|| map.get("alpha")) {
            let n = style_number_attr(v, op, raw_id, "stroke.opacity")?;
            push_attr(
                &mut attrs,
                "stroke-opacity",
                format_finite_unchecked(self.precision, n),
            );
        }
        if let Some(v) = map
            .get("dash")
            .or_else(|| map.get("dasharray"))
            .or_else(|| map.get("dash_array"))
        {
            let dash = match v {
                Attr::Str(s) => s.clone(),
                Attr::Array(items) => {
                    let mut parts = Vec::new();
                    for item in items {
                        let n = attr_number(item).ok_or_else(|| {
                            err_attr(op, raw_id, "stroke.dash", "dash entries must be numbers")
                        })?;
                        if !n.is_finite() || n < 0.0 {
                            return Err(err_attr(
                                op,
                                raw_id,
                                "stroke.dash",
                                "dash entries must be finite and non-negative",
                            ));
                        }
                        parts.push(format_finite_unchecked(self.precision, n));
                    }
                    parts.join(" ")
                }
                _ => {
                    return Err(err_attr(
                        op,
                        raw_id,
                        "stroke.dash",
                        "expected string or list",
                    ));
                }
            };
            if !dash.trim().is_empty() {
                push_attr(&mut attrs, "stroke-dasharray", dash);
            }
        }
        if let Some(v) = map.get("dash_offset").or_else(|| map.get("dashoffset")) {
            let Attr::Str(s) = v else {
                return Err(err_attr(op, raw_id, "stroke.dash_offset", "expected string"));
            };
            if !s.trim().is_empty() {
                push_attr(&mut attrs, "stroke-dashoffset", s.clone());
            }
        }
        if let Some(v) = map
            .get("cap")
            .or_else(|| map.get("linecap"))
            .or_else(|| map.get("line_cap"))
        {
            let Attr::Str(s) = v else {
                return Err(err_attr(op, raw_id, "stroke.cap", "expected string"));
            };
            push_attr(&mut attrs, "stroke-linecap", s.clone());
        }
        if let Some(v) = map
            .get("join")
            .or_else(|| map.get("linejoin"))
            .or_else(|| map.get("line_join"))
        {
            let Attr::Str(s) = v else {
                return Err(err_attr(op, raw_id, "stroke.join", "expected string"));
            };
            push_attr(&mut attrs, "stroke-linejoin", s.clone());
        }
        if let Some(v) = map.get("miterlimit") {
            let n = style_number_attr(v, op, raw_id, "stroke.miterlimit")?;
            push_attr(
                &mut attrs,
                "stroke-miterlimit",
                format_finite_unchecked(self.precision, n),
            );
        }
        Ok(attrs)
    }

    fn emit_leaf(
        &self,
        indent: usize,
        tag: &str,
        attrs: Vec<(String, String)>,
        content: Option<&str>,
        link: Option<String>,
        out: &mut String,
    ) {
        let inner_indent = if link.is_some() { indent + 1 } else { indent };
        let pfx = indent_str(inner_indent);
        if let Some(target) = link {
            out.push_str(&indent_str(indent));
            out.push_str(&format!("<a href=\"{}\">\n", escape_attr(&target)));
            out.push_str(&pfx);
            match content {
                Some(c) => {
                    write_open_tag(out, tag, &attrs);
                    out.push_str(c);
                    out.push_str(&format!("</{tag}>"));
                }
                None => write_empty_tag(out, tag, &attrs),
            }
            out.push('\n');
            out.push_str(&indent_str(indent));
            out.push_str("</a>\n");
        } else {
            out.push_str(&pfx);
            match content {
                Some(c) => {
                    write_open_tag(out, tag, &attrs);
                    out.push_str(c);
                    out.push_str(&format!("</{tag}>"));
                }
                None => write_empty_tag(out, tag, &attrs),
            }
            out.push('\n');
        }
    }

    fn render_scene_nested(
        &mut self,
        op: &Operation,
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        let raw_id = op_id(op)?.to_string();
        let elem_id = self.ids.fresh(&raw_id);
        let mut attrs = vec![
            ("id".into(), elem_id),
            ("class".into(), "draw-scene".into()),
        ];
        push_layer_attrs(op, &raw_id, &mut attrs)?;
        let children = op.regions.first().map(|r| r.ops.as_slice()).unwrap_or(&[]);
        let mut child_buf = String::new();
        self.render_ops(children, indent + 1, &mut child_buf)?;
        let pfx = indent_str(indent);
        if child_buf.is_empty() {
            out.push_str(&pfx);
            write_empty_tag(out, "g", &attrs);
            out.push('\n');
        } else {
            out.push_str(&pfx);
            write_open_tag(out, "g", &attrs);
            out.push('\n');
            out.push_str(&child_buf);
            out.push_str(&pfx);
            out.push_str("</g>\n");
        }
        Ok(())
    }

    fn push_effect_attrs(
        &mut self,
        op: &Operation,
        _raw_id: &str,
        attrs: &mut Vec<(String, String)>,
    ) {
        if let Some(Attr::Dict(eff)) = op.attrs.get("effect")
            && let Some(brightness) = eff.get("brightness").and_then(attr_number)
            && brightness.is_finite()
            && brightness >= 0.0
        {
            push_attr(
                attrs,
                "style",
                format!(
                    "filter: brightness({})",
                    format_finite_unchecked(self.precision, brightness)
                ),
            );
        }
        if let Some(Attr::Dict(eff)) = op.attrs.get("effect")
            && let Some(Attr::Str(shadow)) = eff.get("shadow")
            && let Some(color) = shadow.trim().strip_prefix("flood:")
        {
            let hex = if color.starts_with('#') {
                color.to_ascii_uppercase()
            } else {
                format!("#{}", color.to_ascii_uppercase())
            };
            let id = format!("flood-filter-{}", hex.trim_start_matches('#'));
            let def = format!(
                r##"<filter height="1" id="{id}" width="1" x="0" y="0"><feFlood flood-color="{hex}" result="flood"/><feComposite in="SourceGraphic" in2="flood" operator="over"/></filter>"##
            );
            if !self
                .defs
                .iter()
                .any(|d| d.contains(&format!("id=\"{id}\"")))
            {
                self.defs.push(def);
            }
            push_attr(attrs, "filter", format!("url(#{id})"));
        }
        if let Some(Attr::Dict(eff)) = op.attrs.get("effect")
            && let Some(Attr::Str(shadow)) = eff.get("shadow")
            && let Some(delta) = shadow.trim().strip_prefix("delta:")
            && let Ok(delta) = delta.trim().parse::<f64>()
            && delta.is_finite()
            && delta > 0.0
        {
            let ds = format_finite_unchecked(self.precision, delta);
            let id = format!("delta-shadow-filter-{}", ds.replace('.', "_"));
            if !self.defs.iter().any(|d| d.contains(&format!("id=\"{id}\""))) {
                let def = format!(
                    concat!(
                        "<filter height=\"300%\" id=\"{id}\" width=\"300%\" x=\"-1\" y=\"-1\">",
                        "<feGaussianBlur result=\"blurOut\" stdDeviation=\"2\"/>",
                        "<feColorMatrix in=\"blurOut\" result=\"blurOut2\" type=\"matrix\" values=\"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 .4 0\"/>",
                        "<feOffset dx=\"{ds}\" dy=\"{ds}\" in=\"blurOut2\" result=\"blurOut3\"/>",
                        "<feBlend in=\"SourceGraphic\" in2=\"blurOut3\" mode=\"normal\"/>",
                        "</filter>"
                    ),
                    id = id,
                    ds = ds
                );
                self.defs.push(def);
            }
            push_attr(attrs, "filter", format!("url(#{id})"));
        }
        if let Some(Attr::Dict(eff)) = op.attrs.get("effect")
            && let Some(Attr::Str(shadow)) = eff.get("shadow")
            && matches!(
                shadow.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )
        {
            if !self.defs.iter().any(|d| d.contains("id=\"shadow-filter\"")) {
                self.defs.push(concat!(
                    "<filter id=\"shadow-filter\" width=\"200%\" height=\"200%\" x=\"-50%\" y=\"-50%\">",
                    "<feGaussianBlur stdDeviation=\"1.7 \" in=\"SourceGraphic\"></feGaussianBlur>",
                    "<feFlood flood-color=\"#3d4574\" flood-opacity=\"0.4\" result=\"ShadowFeFlood\" in=\"SourceGraphic\"></feFlood>",
                    "<feComposite in=\"ShadowFeFlood\" in2=\"SourceAlpha\" operator=\"in\" result=\"ShadowFeComposite\"></feComposite>",
                    "<feOffset dx=\"3\" dy=\"5\" result=\"ShadowFeOffset\" in=\"ShadowFeComposite\"></feOffset>",
                    "<feBlend in=\"SourceGraphic\" in2=\"ShadowFeOffset\" mode=\"normal\" result=\"ShadowFeBlend\"></feBlend>",
                    "</filter>"
                ).to_string());
            }
            push_attr(attrs, "filter", "url(#shadow-filter)");
        }
    }

    fn render_group(
        &mut self,
        op: &Operation,
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        let raw_id = op_id(op)?.to_string();
        let elem_id = self.ids.fresh(&raw_id);
        let mut attrs = vec![
            ("id".into(), elem_id.clone()),
            ("class".into(), "draw-group".into()),
        ];
        push_layer_attrs(op, &raw_id, &mut attrs)?;
        if let Some(t) = transform_string(op, &raw_id, self.precision)? {
            push_attr(&mut attrs, "transform", t);
        }
        if let Some(clip) = self.clip_attr(op, &raw_id, &elem_id, None)? {
            push_attr(&mut attrs, "clip-path", clip);
        }
        if let Some(value) = op.attrs.get("opacity") {
            let number = style_number_attr(value, op, &raw_id, "opacity")?;
            push_attr(
                &mut attrs,
                "opacity",
                format_finite_unchecked(self.precision, number),
            );
        }
        self.push_effect_attrs(op, &raw_id, &mut attrs);
        let children = op.regions.first().map(|r| r.ops.as_slice()).unwrap_or(&[]);
        let mut child_buf = String::new();
        self.render_ops(children, indent + 1, &mut child_buf)?;
        let pfx = indent_str(indent);
        if child_buf.is_empty() {
            out.push_str(&pfx);
            write_empty_tag(out, "g", &attrs);
            out.push('\n');
        } else {
            out.push_str(&pfx);
            write_open_tag(out, "g", &attrs);
            out.push('\n');
            out.push_str(&child_buf);
            out.push_str(&pfx);
            out.push_str("</g>\n");
        }
        Ok(())
    }

    fn render_page(
        &mut self,
        op: &Operation,
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        let raw_id = op_id(op)?.to_string();
        let elem_id = self.ids.fresh(&raw_id);
        let canvas = parse_canvas_attr(op, &raw_id, self.precision)?;
        let children = op.regions.first().map(|r| r.ops.as_slice()).unwrap_or(&[]);
        let mut child_buf = String::new();
        self.render_ops(children, indent + 1, &mut child_buf)?;
        let pfx = indent_str(indent);
        if let Some(c) = canvas {
            let y = self.page_cursor_y;
            let y_str = format_number(y, op, &raw_id, "canvas", self.precision)?;
            let next_y = y + c.height;
            if !next_y.is_finite() {
                return Err(err_attr(
                    op,
                    &raw_id,
                    "canvas",
                    "page canvas offset overflowed",
                ));
            }
            self.page_cursor_y = next_y;
            let attrs = vec![
                ("id".into(), elem_id),
                ("class".into(), "draw-page".into()),
                ("x".into(), "0".into()),
                ("y".into(), y_str),
                ("width".into(), c.width_str),
                ("height".into(), c.height_str),
                ("viewBox".into(), c.viewbox),
            ];
            if child_buf.is_empty() {
                out.push_str(&pfx);
                write_empty_tag(out, "svg", &attrs);
                out.push('\n');
            } else {
                out.push_str(&pfx);
                write_open_tag(out, "svg", &attrs);
                out.push('\n');
                out.push_str(&child_buf);
                out.push_str(&pfx);
                out.push_str("</svg>\n");
            }
        } else {
            let attrs = vec![("id".into(), elem_id), ("class".into(), "draw-page".into())];
            if child_buf.is_empty() {
                out.push_str(&pfx);
                write_empty_tag(out, "g", &attrs);
                out.push('\n');
            } else {
                out.push_str(&pfx);
                write_open_tag(out, "g", &attrs);
                out.push('\n');
                out.push_str(&child_buf);
                out.push_str(&pfx);
                out.push_str("</g>\n");
            }
        }
        Ok(())
    }

    fn render_shape(
        &mut self,
        op: &Operation,
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        let raw_id = op_id(op)?.to_string();
        let elem_id = self.ids.fresh(&raw_id);
        let Some(Attr::Dict(geom)) = op.attrs.get("geometry") else {
            return Err(err_missing_geom(
                op,
                &raw_id,
                "geometry dictionary is missing",
            ));
        };
        let shape_raw = match geom.get("shape").or_else(|| geom.get("preset")) {
            Some(Attr::Str(s)) => s.clone(),
            Some(_) => {
                return Err(err_geom(
                    op,
                    &raw_id,
                    "geometry shape/preset must be a string",
                ));
            }
            None => {
                return Err(err_missing_geom(
                    op,
                    &raw_id,
                    "geometry requires shape or preset",
                ));
            }
        };
        let token = normalize_token(&shape_raw);
        let mut attrs: Vec<(String, String)> = vec![
            ("id".into(), elem_id.clone()),
            ("class".into(), "draw-shape".into()),
        ];
        let tag: &str;
        let mut owner_bbox: Option<Bbox> = None;

        match token.as_str() {
            "rect" | "rectangle" | "box" | "square" | "frame" | "rect2" | "roundrect"
            | "roundrectangle" | "rounded" | "roundedrect" => {
                let b = require_geom_bbox(geom, op, &raw_id)?;
                owner_bbox = Some(b);
                tag = "rect";
                push_attr(
                    &mut attrs,
                    "x",
                    format_finite_unchecked(self.precision, b.x),
                );
                push_attr(
                    &mut attrs,
                    "y",
                    format_finite_unchecked(self.precision, b.y),
                );
                push_attr(
                    &mut attrs,
                    "width",
                    format_finite_unchecked(self.precision, b.w),
                );
                push_attr(
                    &mut attrs,
                    "height",
                    format_finite_unchecked(self.precision, b.h),
                );
                let is_round = matches!(
                    token.as_str(),
                    "roundrect" | "roundrectangle" | "rounded" | "roundedrect"
                );
                let explicit_rx = geom
                    .get("rx")
                    .or_else(|| geom.get("radius"))
                    .or_else(|| geom.get("corner_radius"));
                if is_round || explicit_rx.is_some() {
                    let default_r = (b.w.min(b.h) * 0.1).max(0.0);
                    let rx = match explicit_rx {
                        Some(v) => {
                            let n = attr_number(v).filter(|n| n.is_finite()).ok_or_else(|| {
                                err_geom(op, &raw_id, "geometry.rx must be a finite number")
                            })?;
                            if n < 0.0 {
                                return Err(err_geom(
                                    op,
                                    &raw_id,
                                    "geometry.rx must be non-negative",
                                ));
                            }
                            n
                        }
                        None => default_r,
                    };
                    let ry = match geom.get("ry") {
                        Some(v) => {
                            let n = attr_number(v).filter(|n| n.is_finite()).ok_or_else(|| {
                                err_geom(op, &raw_id, "geometry.ry must be a finite number")
                            })?;
                            if n < 0.0 {
                                return Err(err_geom(
                                    op,
                                    &raw_id,
                                    "geometry.ry must be non-negative",
                                ));
                            }
                            n
                        }
                        None => rx,
                    };
                    push_attr(
                        &mut attrs,
                        "rx",
                        format_finite_unchecked(self.precision, rx),
                    );
                    push_attr(
                        &mut attrs,
                        "ry",
                        format_finite_unchecked(self.precision, ry),
                    );
                }
            }
            "ellipse" | "oval" => {
                let b = require_geom_bbox(geom, op, &raw_id)?;
                owner_bbox = Some(b);
                tag = "ellipse";
                push_attr(
                    &mut attrs,
                    "cx",
                    format_finite_unchecked(self.precision, b.x + b.w / 2.0),
                );
                push_attr(
                    &mut attrs,
                    "cy",
                    format_finite_unchecked(self.precision, b.y + b.h / 2.0),
                );
                push_attr(
                    &mut attrs,
                    "rx",
                    format_finite_unchecked(self.precision, b.w / 2.0),
                );
                push_attr(
                    &mut attrs,
                    "ry",
                    format_finite_unchecked(self.precision, b.h / 2.0),
                );
            }
            "circle" => {
                let b = require_geom_bbox(geom, op, &raw_id)?;
                owner_bbox = Some(b);
                tag = "circle";
                push_attr(
                    &mut attrs,
                    "cx",
                    format_finite_unchecked(self.precision, b.x + b.w / 2.0),
                );
                push_attr(
                    &mut attrs,
                    "cy",
                    format_finite_unchecked(self.precision, b.y + b.h / 2.0),
                );
                push_attr(
                    &mut attrs,
                    "r",
                    format_finite_unchecked(self.precision, b.w.min(b.h) / 2.0),
                );
            }
            "diamond" | "rhombus" => {
                let b = require_geom_bbox(geom, op, &raw_id)?;
                owner_bbox = Some(b);
                tag = "polygon";
                let pts = [
                    (b.x + b.w / 2.0, b.y),
                    (b.x + b.w, b.y + b.h / 2.0),
                    (b.x + b.w / 2.0, b.y + b.h),
                    (b.x, b.y + b.h / 2.0),
                ];
                push_attr(
                    &mut attrs,
                    "points",
                    points_attr_string(&pts, self.precision),
                );
            }
            "triangle" => {
                let b = require_geom_bbox(geom, op, &raw_id)?;
                owner_bbox = Some(b);
                tag = "polygon";
                let pts = [
                    (b.x + b.w / 2.0, b.y),
                    (b.x + b.w, b.y + b.h),
                    (b.x, b.y + b.h),
                ];
                push_attr(
                    &mut attrs,
                    "points",
                    points_attr_string(&pts, self.precision),
                );
            }
            "invtriangle" => {
                let b = require_geom_bbox(geom, op, &raw_id)?;
                owner_bbox = Some(b);
                tag = "polygon";
                let pts = [(b.x, b.y), (b.x + b.w, b.y), (b.x + b.w / 2.0, b.y + b.h)];
                push_attr(
                    &mut attrs,
                    "points",
                    points_attr_string(&pts, self.precision),
                );
            }
            "hexagon" => {
                let b = require_geom_bbox(geom, op, &raw_id)?;
                owner_bbox = Some(b);
                tag = "polygon";
                let pts = [
                    (b.x + b.w * 0.25, b.y),
                    (b.x + b.w * 0.75, b.y),
                    (b.x + b.w, b.y + b.h / 2.0),
                    (b.x + b.w * 0.75, b.y + b.h),
                    (b.x + b.w * 0.25, b.y + b.h),
                    (b.x, b.y + b.h / 2.0),
                ];
                push_attr(
                    &mut attrs,
                    "points",
                    points_attr_string(&pts, self.precision),
                );
            }
            "octagon" => {
                let b = require_geom_bbox(geom, op, &raw_id)?;
                owner_bbox = Some(b);
                tag = "polygon";
                let pts = [
                    (b.x + b.w * 0.25, b.y),
                    (b.x + b.w * 0.75, b.y),
                    (b.x + b.w, b.y + b.h * 0.25),
                    (b.x + b.w, b.y + b.h * 0.75),
                    (b.x + b.w * 0.75, b.y + b.h),
                    (b.x + b.w * 0.25, b.y + b.h),
                    (b.x, b.y + b.h * 0.75),
                    (b.x, b.y + b.h * 0.25),
                ];
                push_attr(
                    &mut attrs,
                    "points",
                    points_attr_string(&pts, self.precision),
                );
            }
            "line" => {
                if let Some(points_attr) = geom
                    .get("points")
                    .or_else(|| geom.get("vertices"))
                    .or_else(|| geom.get("polygon"))
                {
                    let pts = parse_points_attr(points_attr, op, &raw_id, "geometry.points")?;
                    owner_bbox = Some(points_bbox(&pts));
                    if pts.len() == 2 {
                        tag = "line";
                        push_attr(
                            &mut attrs,
                            "x1",
                            format_finite_unchecked(self.precision, pts[0].0),
                        );
                        push_attr(
                            &mut attrs,
                            "y1",
                            format_finite_unchecked(self.precision, pts[0].1),
                        );
                        push_attr(
                            &mut attrs,
                            "x2",
                            format_finite_unchecked(self.precision, pts[1].0),
                        );
                        push_attr(
                            &mut attrs,
                            "y2",
                            format_finite_unchecked(self.precision, pts[1].1),
                        );
                    } else {
                        tag = "polyline";
                        push_attr(
                            &mut attrs,
                            "points",
                            points_attr_string(&pts, self.precision),
                        );
                    }
                } else {
                    let b = require_geom_bbox(geom, op, &raw_id)?;
                    owner_bbox = Some(b);
                    tag = "line";
                    push_attr(
                        &mut attrs,
                        "x1",
                        format_finite_unchecked(self.precision, b.x),
                    );
                    push_attr(
                        &mut attrs,
                        "y1",
                        format_finite_unchecked(self.precision, b.y),
                    );
                    push_attr(
                        &mut attrs,
                        "x2",
                        format_finite_unchecked(self.precision, b.x + b.w),
                    );
                    push_attr(
                        &mut attrs,
                        "y2",
                        format_finite_unchecked(self.precision, b.y + b.h),
                    );
                }
            }
            "polygon" | "polyline" => {
                let points_attr = geom
                    .get("points")
                    .or_else(|| geom.get("vertices"))
                    .or_else(|| geom.get("polygon"))
                    .ok_or_else(|| {
                        err_missing_geom(
                            op,
                            &raw_id,
                            format!("geometry shape '{shape_raw}' requires points"),
                        )
                    })?;
                let pts = parse_points_attr(points_attr, op, &raw_id, "geometry.points")?;
                owner_bbox = Some(points_bbox(&pts));
                tag = if token == "polyline" {
                    "polyline"
                } else {
                    "polygon"
                };
                push_attr(
                    &mut attrs,
                    "points",
                    points_attr_string(&pts, self.precision),
                );
            }
            "path" | "custom" | "freeform" => {
                let d = match geom.get("d").or_else(|| geom.get("path")) {
                    Some(Attr::Str(s)) => s.clone(),
                    Some(_) => return Err(err_geom(op, &raw_id, "geometry.d must be a string")),
                    None => {
                        if let Some(points_attr) = geom
                            .get("points")
                            .or_else(|| geom.get("vertices"))
                            .or_else(|| geom.get("polygon"))
                        {
                            let pts =
                                parse_points_attr(points_attr, op, &raw_id, "geometry.points")?;
                            owner_bbox = Some(points_bbox(&pts));
                            path_from_points(&pts, self.precision)
                        } else {
                            return Err(err_missing_geom(
                                op,
                                &raw_id,
                                format!("geometry shape '{shape_raw}' requires d or points"),
                            ));
                        }
                    }
                };
                if d.trim().is_empty() {
                    return Err(err_missing_geom(op, &raw_id, "geometry path data is empty"));
                }
                validate_path_data(&d, op, &raw_id)?;
                tag = "path";
                push_attr(&mut attrs, "d", d);
                if owner_bbox.is_none()
                    && geom.contains_key("x")
                    && geom.contains_key("y")
                    && geom.contains_key("width")
                    && geom.contains_key("height")
                {
                    owner_bbox = Some(require_geom_bbox(geom, op, &raw_id)?);
                }
            }
            _ => {
                return Err(err_unsupported_geom(
                    op,
                    &raw_id,
                    format!("unsupported shape geometry '{shape_raw}'"),
                ));
            }
        }
        let owner_bbox = owner_bbox;

        match op.attrs.get("fill") {
            Some(fill_value) => {
                let fill = self.fill_attrs(op, &raw_id, &elem_id, fill_value)?;
                attrs.extend(fill);
            }
            None => {
                if let Some(Attr::Str(color)) = geom.get("fillcolor")
                    && !color.is_empty()
                {
                    push_attr(&mut attrs, "fill", color.clone());
                } else {
                    push_attr(&mut attrs, "fill", "none");
                }
            }
        }
        let stroke = self.stroke_attrs(op, &raw_id, op.attrs.get("stroke"), false)?;
        attrs.extend(stroke);
        self.push_effect_attrs(op, &raw_id, &mut attrs);
        if let Some(t) = transform_string(op, &raw_id, self.precision)? {
            push_attr(&mut attrs, "transform", t);
        }
        if let Some(clip) = self.clip_attr(op, &raw_id, &elem_id, owner_bbox)? {
            push_attr(&mut attrs, "clip-path", clip);
        }
        if let Some(mask_attr) = op.attrs.get("mask") {
            let Attr::Dict(mask) = mask_attr else {
                return Err(err_attr(op, &raw_id, "mask", "expected dictionary"));
            };
            let mask_id = self.ids.fresh(&format!("{elem_id}-mask"));
            let def = mask_definition(op, &raw_id, &mask_id, mask, self.precision)?;
            self.defs.push(def);
            push_attr(&mut attrs, "mask", format!("url(#{mask_id})"));
        }
        push_layer_attrs(op, &raw_id, &mut attrs)?;
        let pattern_overlay = match op.attrs.get("pattern") {
            Some(Attr::Dict(map)) => match map.get("kind") {
                Some(Attr::Str(kind)) => match d2_pattern_definition(kind) {
                    Some((pattern_id, def)) => {
                        if !self
                            .defs
                            .iter()
                            .any(|existing| existing.contains(&format!("id=\"{pattern_id}\"")))
                        {
                            self.defs.push(def);
                        }
                        let mut overlay: Vec<(String, String)> = attrs
                            .iter()
                            .filter(|(key, _)| {
                                !matches!(
                                    key.as_str(),
                                    "id" | "fill"
                                        | "fill-opacity"
                                        | "opacity"
                                        | "stroke"
                                        | "stroke-width"
                                        | "stroke-opacity"
                                        | "stroke-dasharray"
                                        | "stroke-linecap"
                                        | "stroke-linejoin"
                                        | "stroke-miterlimit"
                                        | "filter"
                                        | "marker-start"
                                        | "marker-end"
                                        | "href"
                                        | "xlink:href"
                                        | "class"
                                )
                            })
                            .cloned()
                            .collect();
                        overlay.push(("class".into(), "pattern-overlay".into()));
                        overlay.push(("fill".into(), format!("url(#{pattern_id})")));
                        overlay.push(("stroke".into(), "none".into()));
                        overlay.push(("style".into(), "mix-blend-mode:multiply".into()));
                        Some(overlay)
                    }
                    None => None,
                },
                _ => None,
            },
            _ => None,
        };
        let link = hyperlink_target(op, &raw_id)?;
        self.emit_leaf(indent, tag, attrs, None, link, out);
        if let Some(overlay) = pattern_overlay {
            self.emit_leaf(indent, tag, overlay, None, None, out);
        }
        Ok(())
    }

    fn render_path(
        &mut self,
        op: &Operation,
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        let raw_id = op_id(op)?.to_string();
        let elem_id = self.ids.fresh(&raw_id);
        let segments = match op.attrs.get("d") {
            Some(attr) => crate::path::decode(attr)
                .map_err(|msg| err_geom(op, &raw_id, format!("path data: {msg}")))?,
            None => return Err(err_missing_geom(op, &raw_id, "draw.path requires d")),
        };
        if segments.is_empty() {
            return Err(err_missing_geom(op, &raw_id, "draw.path d is empty"));
        }
        let d = crate::path::to_svg_d(&segments)
            .map_err(|msg| err_geom(op, &raw_id, format!("path data: {msg}")))?;
        let mut attrs = vec![
            ("id".into(), elem_id.clone()),
            ("class".into(), "draw-path".into()),
            ("d".into(), d),
        ];
        match op.attrs.get("fill") {
            Some(fill_value) => {
                let fill = self.fill_attrs(op, &raw_id, &elem_id, fill_value)?;
                attrs.extend(fill);
            }
            None => push_attr(&mut attrs, "fill", "none"),
        }
        let stroke = self.stroke_attrs(op, &raw_id, op.attrs.get("stroke"), false)?;
        attrs.extend(stroke);
        if let Some(Attr::Str(mode)) = op.attrs.get("blend_mode") {
            push_attr(&mut attrs, "style", format!("mix-blend-mode: {}", mode));
        }
        if let Some(markers_attr) = op.attrs.get("markers") {
            let Attr::Dict(markers) = markers_attr else {
                return Err(err_attr(op, &raw_id, "markers", "expected dictionary"));
            };
            for (key, suffix) in [("start", "marker-start"), ("end", "marker-end")] {
                if let Some(value) = markers.get(key) {
                    let Attr::Dict(spec) = value else {
                        return Err(err_attr(
                            op,
                            &raw_id,
                            &format!("markers.{key}"),
                            "expected dictionary",
                        ));
                    };
                    let marker_id = self.ids.fresh(&format!("{elem_id}-{suffix}"));
                    let def = marker_definition(op, &raw_id, &marker_id, spec, self.precision)?;
                    self.defs.push(def);
                    push_attr(&mut attrs, suffix, format!("url(#{marker_id})"));
                }
            }
        }
        if let Some(mask_attr) = op.attrs.get("mask") {
            let Attr::Dict(mask) = mask_attr else {
                return Err(err_attr(op, &raw_id, "mask", "expected dictionary"));
            };
            let mask_id = self.ids.fresh(&format!("{elem_id}-mask"));
            let def = mask_definition(op, &raw_id, &mask_id, mask, self.precision)?;
            self.defs.push(def);
            push_attr(&mut attrs, "mask", format!("url(#{mask_id})"));
        }
        if let Some(t) = transform_string(op, &raw_id, self.precision)? {
            push_attr(&mut attrs, "transform", t);
        }
        push_layer_attrs(op, &raw_id, &mut attrs)?;
        self.emit_leaf(indent, "path", attrs, None, None, out);
        Ok(())
    }

    fn render_image(
        &mut self,
        op: &Operation,
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        let raw_id = op_id(op)?.to_string();
        let elem_id = self.ids.fresh(&raw_id);
        let Some(Attr::Dict(bbox_map)) = op.attrs.get("bbox") else {
            return Err(err_missing_geom(op, &raw_id, "draw.image requires bbox"));
        };
        let bbox = parse_bbox_dict(bbox_map, op, &raw_id, "bbox")?;
        let source = match op.attrs.get("source") {
            Some(Attr::Str(s)) => s.clone(),
            Some(_) => return Err(err_attr(op, &raw_id, "source", "expected string")),
            None => return Err(err_attr(op, &raw_id, "source", "missing source")),
        };
        let embedded = match op.attrs.get("embedded") {
            Some(Attr::Bytes(bytes)) => Some(bytes.clone()),
            Some(_) => return Err(err_attr(op, &raw_id, "embedded", "expected bytes")),
            None => None,
        };
        let mut attrs = vec![
            ("id".into(), elem_id.clone()),
            ("class".into(), "draw-image".into()),
            ("x".into(), format_finite_unchecked(self.precision, bbox.x)),
            ("y".into(), format_finite_unchecked(self.precision, bbox.y)),
            (
                "width".into(),
                format_finite_unchecked(self.precision, bbox.w),
            ),
            (
                "height".into(),
                format_finite_unchecked(self.precision, bbox.h),
            ),
        ];
        let mut tag = "image";
        if let Some(bytes) = embedded.filter(|b| !b.is_empty()) {
            let mime = mime_for_source(&source);
            let uri = format!("data:{mime};base64,{}", base64_encode(&bytes));
            push_attr(&mut attrs, "href", uri);
        } else if !source.is_empty() {
            push_attr(&mut attrs, "href", source.clone());
        } else {
            tag = "rect";
            push_attr(&mut attrs, "fill", "#f2f2f2");
            push_attr(&mut attrs, "stroke", "#999999");
            push_attr(&mut attrs, "stroke-width", "1");
            push_attr(&mut attrs, "data-placeholder", "image");
        }
        if tag == "image"
            && let Some(par) = image_preserve_aspect_ratio(op, &raw_id)?
        {
            push_attr(&mut attrs, "preserveAspectRatio", par);
        }
        if let Some(t) = transform_string(op, &raw_id, self.precision)? {
            push_attr(&mut attrs, "transform", t);
        }
        let shape_clip = self.shape_clip_attr(op, &raw_id, &elem_id, bbox)?;
        let clip = self.clip_attr(op, &raw_id, &elem_id, Some(bbox))?;
        match (shape_clip, clip) {
            (Some(_), Some(_)) => {
                return Err(err_attr(
                    op,
                    &raw_id,
                    "clip",
                    "combining clip and shape_clip on draw.image is not supported",
                ));
            }
            (Some(c), None) | (None, Some(c)) => push_attr(&mut attrs, "clip-path", c),
            (None, None) => {}
        }
        push_layer_attrs(op, &raw_id, &mut attrs)?;
        let link = hyperlink_target(op, &raw_id)?;
        self.emit_leaf(indent, tag, attrs, None, link, out);
        Ok(())
    }

    fn render_connector(
        &mut self,
        op: &Operation,
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        let raw_id = op_id(op)?.to_string();
        let elem_id = self.ids.fresh(&raw_id);
        let mut d: Option<String> = None;
        if let Some(spline_value) = op.attrs.get("spline") {
            let Attr::Dict(spline) = spline_value else {
                return Err(err_attr(op, &raw_id, "spline", "expected dictionary"));
            };
            if let Some(beziers) = spline.get("beziers") {
                let Attr::Array(items) = beziers else {
                    return Err(err_attr(op, &raw_id, "spline.beziers", "expected list"));
                };
                let mut segs: Vec<String> = Vec::new();
                for item in items {
                    match item {
                        Attr::Str(s) => segs.push(s.trim().to_string()),
                        _ => {
                            return Err(err_geom(
                                op,
                                &raw_id,
                                "spline.beziers entries must be path strings",
                            ));
                        }
                    }
                }
                segs.retain(|s| !s.is_empty());
                if !segs.is_empty() {
                    let joined = segs.join(" ");
                    validate_path_data(&joined, op, &raw_id)?;
                    d = Some(joined);
                }
            }
            if d.is_none()
                && let Some(points_attr) = spline.get("points")
            {
                let pts = parse_points_attr(points_attr, op, &raw_id, "spline.points")?;
                d = Some(path_from_points(&pts, self.precision));
            }
            if d.is_none()
                && let Some(Attr::Str(s)) = spline.get("d")
            {
                validate_path_data(s, op, &raw_id)?;
                d = Some(s.clone());
            }
        }
        if d.is_none() {
            let source = match op.attrs.get("source_anchor") {
                Some(Attr::Dict(m)) => Some(parse_point_dict(m, op, &raw_id, "source_anchor")?),
                Some(_) => return Err(err_geom(op, &raw_id, "source_anchor must be a dictionary")),
                None => None,
            };
            let target = match op.attrs.get("target_anchor") {
                Some(Attr::Dict(m)) => Some(parse_point_dict(m, op, &raw_id, "target_anchor")?),
                Some(_) => return Err(err_geom(op, &raw_id, "target_anchor must be a dictionary")),
                None => None,
            };
            match (source, target) {
                (Some((sx, sy)), Some((tx, ty))) => {
                    d = Some(format!(
                        "M{} {} L{} {}",
                        format_finite_unchecked(self.precision, sx),
                        format_finite_unchecked(self.precision, sy),
                        format_finite_unchecked(self.precision, tx),
                        format_finite_unchecked(self.precision, ty)
                    ));
                }
                (None, None) => {
                    return Err(err_missing_geom(
                        op,
                        &raw_id,
                        "draw.connector requires spline or both source_anchor and target_anchor",
                    ));
                }
                _ => {
                    return Err(err_missing_geom(
                        op,
                        &raw_id,
                        "draw.connector requires both source_anchor and target_anchor",
                    ));
                }
            }
        }
        let d = d.unwrap();
        if d.trim().is_empty() {
            return Err(err_missing_geom(
                op,
                &raw_id,
                "connector path data is empty",
            ));
        }
        validate_path_data(&d, op, &raw_id)?;
        let mut attrs = vec![
            ("id".into(), elem_id),
            ("class".into(), "draw-connector".into()),
            ("d".into(), d),
            ("fill".into(), "none".into()),
        ];
        let stroke = self.stroke_attrs(op, &raw_id, op.attrs.get("stroke"), true)?;
        attrs.extend(stroke);
        push_layer_attrs(op, &raw_id, &mut attrs)?;
        self.emit_leaf(indent, "path", attrs, None, None, out);
        Ok(())
    }

    fn render_text(
        &mut self,
        op: &Operation,
        indent: usize,
        out: &mut String,
    ) -> Result<(), SvgRenderError> {
        let raw_id = op_id(op)?.to_string();
        let elem_id = self.ids.fresh(&raw_id);
        let Some(Attr::Dict(layout)) = op.attrs.get("text_layout") else {
            return Err(err_missing_geom(
                op,
                &raw_id,
                "draw.text requires text_layout dictionary",
            ));
        };
        let mut base = TextStyle::default();
        apply_style_map(&mut base, layout, op, &raw_id, "text_layout")?;
        if let Some(font_value) = op.attrs.get("font") {
            match font_value {
                Attr::Dict(map) => apply_style_map(&mut base, map, op, &raw_id, "font")?,
                _ => return Err(err_attr(op, &raw_id, "font", "expected dictionary")),
            }
        }
        let run_style_map: Option<&BTreeMap<String, Attr>> = match op.attrs.get("run_style") {
            Some(Attr::Dict(map)) => Some(map),
            Some(_) => return Err(err_attr(op, &raw_id, "run_style", "expected dictionary")),
            None => None,
        };
        if let Some(map) = run_style_map {
            apply_style_map(&mut base, map, op, &raw_id, "run_style")?;
        }

        // Collect raw line values.
        let lines_value = match layout.get("lines") {
            Some(Attr::Array(items)) if !items.is_empty() => Some(items.as_slice()),
            Some(Attr::Array(_)) | None => None,
            Some(_) => return Err(err_attr(op, &raw_id, "text_layout.lines", "expected list")),
        };
        let mut line_items: Vec<Attr> = Vec::new();
        if let Some(items) = lines_value {
            line_items.extend(items.iter().cloned());
        } else if let Some(map) = run_style_map {
            if let Some(Attr::Array(items)) = map
                .get("lines")
                .or_else(|| map.get("line"))
                .filter(|v| matches!(v, Attr::Array(_)))
            {
                line_items.extend(items.iter().cloned());
            } else if let Some(Attr::Str(text)) = map
                .get("text")
                .or_else(|| map.get("value"))
                .or_else(|| map.get("content"))
            {
                line_items.push(Attr::Str(text.clone()));
            }
        }
        if line_items.is_empty() {
            return Err(err_missing_geom(
                op,
                &raw_id,
                "text_layout.lines is empty (text has no lines)",
            ));
        }
        let mut lines: Vec<LineSpec> = Vec::new();
        for item in &line_items {
            match item {
                Attr::Str(s) => lines.push(LineSpec {
                    style: TextStyle::default(),
                    runs: vec![RunSpec {
                        text: s.clone(),
                        style: TextStyle::default(),
                    }],
                }),
                Attr::Array(items) => {
                    let runs = parse_run_list(items, op, &raw_id, "text_layout.lines")?;
                    lines.push(LineSpec {
                        style: TextStyle::default(),
                        runs,
                    });
                }
                Attr::Dict(map) => {
                    let mut style = TextStyle::default();
                    apply_style_map(&mut style, map, op, &raw_id, "text_layout.lines")?;
                    let runs = if let Some(v) = map.get("runs").or_else(|| map.get("spans")) {
                        let Attr::Array(items) = v else {
                            return Err(err_attr(
                                op,
                                &raw_id,
                                "text_layout.lines.runs",
                                "expected list",
                            ));
                        };
                        parse_run_list(items, op, &raw_id, "text_layout.lines.runs")?
                    } else if let Some(text) =
                        first_string_in(map, &["text", "value", "content", "label"])
                    {
                        vec![RunSpec {
                            text: text.to_string(),
                            style: TextStyle::default(),
                        }]
                    } else {
                        return Err(err_attr(
                            op,
                            &raw_id,
                            "text_layout.lines",
                            "line dictionary requires text or runs",
                        ));
                    };
                    lines.push(LineSpec { style, runs });
                }
                _ => {
                    return Err(err_attr(
                        op,
                        &raw_id,
                        "text_layout.lines",
                        "line entry must be a string, list of runs or dictionary",
                    ));
                }
            }
        }

        let default_size = 16.0;
        let font_size = base.size.unwrap_or(default_size);
        let line_height = base.line_height.unwrap_or(font_size * 1.2);
        let base_x = base.x.unwrap_or(0.0) + base.dx.unwrap_or(0.0);
        let base_y = base.y.unwrap_or(0.0) + base.dy.unwrap_or(0.0);
        let mut computed: Vec<ComputedLine<'_>> = Vec::new();
        let mut prev_y = base_y;
        for (i, line) in lines.iter().enumerate() {
            let mut effective = base.clone();
            effective.merge_from(&line.style);
            let default_y = if i == 0 { base_y } else { prev_y + line_height };
            let y = line.style.y.unwrap_or(default_y) + line.style.dy.unwrap_or(0.0);
            let x = line.style.x.unwrap_or(base_x) + line.style.dx.unwrap_or(0.0);
            if !x.is_finite() || !y.is_finite() {
                return Err(err_attr(
                    op,
                    &raw_id,
                    "text_layout",
                    "computed text position is non-finite",
                ));
            }
            prev_y = y;
            computed.push(ComputedLine {
                line,
                x,
                y,
                effective,
            });
        }
        let first = &computed[0];
        let mut attrs: Vec<(String, String)> = vec![
            ("id".into(), elem_id.clone()),
            ("class".into(), "draw-text".into()),
            ("x".into(), format_finite_unchecked(self.precision, first.x)),
            ("y".into(), format_finite_unchecked(self.precision, first.y)),
        ];
        attrs.extend(full_text_attrs(&base, self.precision));
        if let Some(t) = transform_string(op, &raw_id, self.precision)? {
            push_attr(&mut attrs, "transform", t);
        }
        if let Some(clip) = self.clip_attr(op, &raw_id, &elem_id, None)? {
            push_attr(&mut attrs, "clip-path", clip);
        }
        push_layer_attrs(op, &raw_id, &mut attrs)?;

        let single_plain = computed.len() == 1
            && first.line.runs.len() == 1
            && first.line.runs[0].style == TextStyle::default()
            && diff_text_attrs(&base, &first.effective, self.precision).is_empty();
        let content = if single_plain {
            escape_text(&first.line.runs[0].text)
        } else {
            let mut buf = String::new();
            for cl in &computed {
                let mut line_attrs: Vec<(String, String)> = vec![
                    ("x".into(), format_finite_unchecked(self.precision, cl.x)),
                    ("y".into(), format_finite_unchecked(self.precision, cl.y)),
                ];
                line_attrs.extend(diff_text_attrs(&base, &cl.effective, self.precision));
                write_open_tag(&mut buf, "tspan", &line_attrs);
                if cl.line.runs.len() == 1 && cl.line.runs[0].style == TextStyle::default() {
                    buf.push_str(&escape_text(&cl.line.runs[0].text));
                } else {
                    for run in &cl.line.runs {
                        let mut run_eff = cl.effective.clone();
                        run_eff.merge_from(&run.style);
                        let mut run_attrs =
                            run_coord_attrs(&run.style, op, &raw_id, self.precision)?;
                        run_attrs.extend(diff_text_attrs(&cl.effective, &run_eff, self.precision));
                        if run_attrs.is_empty() {
                            buf.push_str(&escape_text(&run.text));
                        } else {
                            write_open_tag(&mut buf, "tspan", &run_attrs);
                            buf.push_str(&escape_text(&run.text));
                            buf.push_str("</tspan>");
                        }
                    }
                }
                buf.push_str("</tspan>");
            }
            buf
        };
        let link = hyperlink_target(op, &raw_id)?;
        self.emit_leaf(indent, "text", attrs, Some(&content), link, out);
        Ok(())
    }
}

struct ComputedLine<'a> {
    line: &'a LineSpec,
    x: f64,
    y: f64,
    effective: TextStyle,
}

fn parse_clip_bounds(s: &str, op: &Operation, id: &str) -> Result<Bbox, SvgRenderError> {
    let parts: Vec<&str> = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() != 4 {
        return Err(err_attr(
            op,
            id,
            "clip.bounds",
            "clip bounds must contain four numbers (x y w h)",
        ));
    }
    let mut nums = [0.0f64; 4];
    for (i, part) in parts.iter().enumerate() {
        nums[i] = number_from_str(part, op, id, "clip.bounds", "clip bounds")?;
    }
    Ok(Bbox {
        x: nums[0],
        y: nums[1],
        w: nums[2],
        h: nums[3],
    })
}

fn parse_point_dict(
    map: &BTreeMap<String, Attr>,
    op: &Operation,
    id: &str,
    attr: &str,
) -> Result<(f64, f64), SvgRenderError> {
    let x = map
        .get("x")
        .and_then(attr_number)
        .ok_or_else(|| err_geom(op, id, format!("{attr}.x must be a number")))?;
    let y = map
        .get("y")
        .and_then(attr_number)
        .ok_or_else(|| err_geom(op, id, format!("{attr}.y must be a number")))?;
    if !x.is_finite() || !y.is_finite() {
        return Err(err_geom(op, id, format!("{attr} is non-finite")));
    }
    Ok((x, y))
}

fn hyperlink_target(op: &Operation, raw_id: &str) -> Result<Option<String>, SvgRenderError> {
    let Some(value) = op.attrs.get("hyperlink") else {
        return Ok(None);
    };
    let Attr::Dict(map) = value else {
        return Err(err_attr(op, raw_id, "hyperlink", "expected dictionary"));
    };
    match map.get("target") {
        Some(Attr::Str(s)) => Ok(Some(s.clone())),
        Some(_) => Err(err_attr(op, raw_id, "hyperlink.target", "expected string")),
        None => Err(err_attr(op, raw_id, "hyperlink", "missing required target")),
    }
}

fn image_preserve_aspect_ratio(
    op: &Operation,
    raw_id: &str,
) -> Result<Option<String>, SvgRenderError> {
    if let Some(v) = op.attrs.get("image_fit") {
        let Attr::Str(s) = v else {
            return Err(err_attr(op, raw_id, "image_fit", "expected string"));
        };
        let token = normalize_token(s);
        let mapped = match token.as_str() {
            "cover" => Some("xMidYMid slice"),
            "contain" => Some("xMidYMid meet"),
            "fill" | "stretch" | "none" => Some("none"),
            _ => None,
        };
        if mapped.is_some() {
            return Ok(mapped.map(str::to_string));
        }
        if s.contains("xMid") || s.contains("xMin") || s.contains("xMax") || s == "none" {
            return Ok(Some(s.clone()));
        }
    }
    if let Some(v) = op.attrs.get("crop_policy") {
        match v {
            Attr::Dict(map) => {
                if let Some(Attr::Str(policy)) = map.get("policy") {
                    let token = normalize_token(policy);
                    return Ok(match token.as_str() {
                        "adaptive" => Some("xMidYMid slice".to_string()),
                        "nocrop" | "none" => Some("xMidYMid meet".to_string()),
                        _ => None,
                    });
                }
            }
            _ => return Err(err_attr(op, raw_id, "crop_policy", "expected dictionary")),
        }
    }
    if let Some(Attr::Str(scale)) = op.attrs.get("image_scale") {
        let token = normalize_token(scale);
        return Ok(match token.as_str() {
            "slice" => Some("xMidYMid slice".to_string()),
            "meet" => Some("xMidYMid meet".to_string()),
            _ => None,
        });
    }
    Ok(None)
}

fn mime_for_source(source: &str) -> &'static str {
    let path = source.split(['?', '#']).next().unwrap_or(source);
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    }
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// ---------------------------------------------------------------------------
// text style model
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
struct TextStyle {
    x: Option<f64>,
    y: Option<f64>,
    dx: Option<f64>,
    dy: Option<f64>,
    anchor: Option<String>,
    family: Option<String>,
    size: Option<f64>,
    weight: Option<String>,
    font_style: Option<String>,
    color: Option<String>,
    opacity: Option<f64>,
    decoration: Option<String>,
    underline: Option<bool>,
    strike: Option<bool>,
    letter_spacing: Option<f64>,
    line_height: Option<f64>,
    baseline_shift: Option<String>,
    text_length: Option<f64>,
    length_adjust: Option<String>,
}

impl TextStyle {
    fn merge_from(&mut self, other: &TextStyle) {
        if other.x.is_some() {
            self.x = other.x;
        }
        if other.y.is_some() {
            self.y = other.y;
        }
        if other.dx.is_some() {
            self.dx = other.dx;
        }
        if other.dy.is_some() {
            self.dy = other.dy;
        }
        if other.anchor.is_some() {
            self.anchor = other.anchor.clone();
        }
        if other.family.is_some() {
            self.family = other.family.clone();
        }
        if other.size.is_some() {
            self.size = other.size;
        }
        if other.weight.is_some() {
            self.weight = other.weight.clone();
        }
        if other.font_style.is_some() {
            self.font_style = other.font_style.clone();
        }
        if other.color.is_some() {
            self.color = other.color.clone();
        }
        if other.opacity.is_some() {
            self.opacity = other.opacity;
        }
        if other.decoration.is_some() {
            self.decoration = other.decoration.clone();
        }
        if other.underline.is_some() {
            self.underline = other.underline;
        }
        if other.strike.is_some() {
            self.strike = other.strike;
        }
        if other.letter_spacing.is_some() {
            self.letter_spacing = other.letter_spacing;
        }
        if other.line_height.is_some() {
            self.line_height = other.line_height;
        }
        if other.baseline_shift.is_some() {
            self.baseline_shift = other.baseline_shift.clone();
        }
        if other.text_length.is_some() {
            self.text_length = other.text_length;
        }
        if other.length_adjust.is_some() {
            self.length_adjust = other.length_adjust.clone();
        }
    }
}

struct RunSpec {
    text: String,
    style: TextStyle,
}

struct LineSpec {
    style: TextStyle,
    runs: Vec<RunSpec>,
}

fn first_key<'a>(
    map: &'a BTreeMap<String, Attr>,
    keys: &[&str],
) -> Option<(&'static str, &'a Attr)> {
    for key in keys {
        if let Some(v) = map.get(*key) {
            // Leak-free static key is one of the literal list entries.
            let static_key: &'static str = match *key {
                "x" => "x",
                "y" => "y",
                "dx" => "dx",
                "dy" => "dy",
                "anchor" => "anchor",
                "text_anchor" => "text_anchor",
                "align" => "align",
                "family" => "family",
                "font_family" => "font_family",
                "font-family" => "font-family",
                "fallback" => "fallback",
                "font_fallback" => "font_fallback",
                "font-fallback" => "font-fallback",
                "size" => "size",
                "font_size" => "font_size",
                "font-size" => "font-size",
                "weight" => "weight",
                "font_weight" => "font_weight",
                "font-weight" => "font-weight",
                "style" => "style",
                "font_style" => "font_style",
                "font-style" => "font-style",
                "color" => "color",
                "fill" => "fill",
                "text_color" => "text_color",
                "opacity" => "opacity",
                "fill_opacity" => "fill_opacity",
                "fill-opacity" => "fill-opacity",
                "decoration" => "decoration",
                "text_decoration" => "text_decoration",
                "text-decoration" => "text-decoration",
                "underline" => "underline",
                "strike" => "strike",
                "strike_through" => "strike_through",
                "strikethrough" => "strikethrough",
                "letter_spacing" => "letter_spacing",
                "letter-spacing" => "letter-spacing",
                "tracking" => "tracking",
                "line_height" => "line_height",
                "line-height" => "line-height",
                "baseline_shift" => "baseline_shift",
                "baseline-shift" => "baseline-shift",
                "text" => "text",
                "value" => "value",
                "content" => "content",
                "label" => "label",
                "text_length" => "text_length",
                "length_adjust" => "length_adjust",
                _ => "other",
            };
            return Some((static_key, v));
        }
    }
    None
}

fn first_string_in<'a>(map: &'a BTreeMap<String, Attr>, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        if let Some(Attr::Str(s)) = map.get(*key) {
            return Some(s.as_str());
        }
    }
    None
}

fn style_number_value(
    value: &Attr,
    op: &Operation,
    id: &str,
    attr: &str,
) -> Result<f64, SvgRenderError> {
    match attr_number(value) {
        Some(n) if n.is_finite() => Ok(n),
        Some(_) => Err(err_attr(op, id, attr, "non-finite number")),
        None => Err(err_attr(op, id, attr, "expected number")),
    }
}

fn normalize_anchor_value(s: &str) -> Option<String> {
    match s.to_ascii_lowercase().as_str() {
        "start" | "left" => Some("start".into()),
        "middle" | "center" => Some("middle".into()),
        "end" | "right" => Some("end".into()),
        _ => None,
    }
}

fn apply_style_map(
    style: &mut TextStyle,
    map: &BTreeMap<String, Attr>,
    op: &Operation,
    id: &str,
    attr_name: &str,
) -> Result<(), SvgRenderError> {
    if let Some(Attr::Dict(font_map)) = map.get("font") {
        apply_style_map(style, font_map, op, id, &format!("{attr_name}.font"))?;
    }
    if let Some(Attr::Dict(style_map)) = map.get("style") {
        apply_style_map(style, style_map, op, id, &format!("{attr_name}.style"))?;
    }
    if let Some((k, v)) = first_key(map, &["x"]) {
        style.x = Some(style_number_value(v, op, id, &format!("{attr_name}.{k}"))?);
    }
    if let Some((k, v)) = first_key(map, &["y"]) {
        style.y = Some(style_number_value(v, op, id, &format!("{attr_name}.{k}"))?);
    }
    if let Some((k, v)) = first_key(map, &["dx"]) {
        style.dx = Some(style_number_value(v, op, id, &format!("{attr_name}.{k}"))?);
    }
    if let Some((k, v)) = first_key(map, &["dy"]) {
        style.dy = Some(style_number_value(v, op, id, &format!("{attr_name}.{k}"))?);
    }
    if let Some((k, v)) = first_key(map, &["anchor", "text_anchor", "align"]) {
        let Attr::Str(s) = v else {
            return Err(err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "expected string",
            ));
        };
        let normalized = normalize_anchor_value(s).ok_or_else(|| {
            err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                format!("unsupported text anchor '{s}'"),
            )
        })?;
        style.anchor = Some(normalized);
    }
    let family = first_key(map, &["family", "font_family", "font-family"]);
    let fallback = first_key(map, &["fallback", "font_fallback", "font-fallback"]);
    if family.is_some() || fallback.is_some() {
        let mut parts: Vec<String> = Vec::new();
        if let Some((k, v)) = family {
            let Attr::Str(s) = v else {
                return Err(err_attr(
                    op,
                    id,
                    &format!("{attr_name}.{k}"),
                    "expected string",
                ));
            };
            if !s.trim().is_empty() {
                parts.push(s.trim().to_string());
            }
        }
        if let Some((k, v)) = fallback {
            let Attr::Str(s) = v else {
                return Err(err_attr(
                    op,
                    id,
                    &format!("{attr_name}.{k}"),
                    "expected string",
                ));
            };
            if !s.trim().is_empty() {
                parts.push(s.trim().to_string());
            }
        }
        if !parts.is_empty() {
            if family.is_none()
                && let Some(existing) = &style.family
                && !existing.is_empty()
            {
                let mut merged = existing.clone();
                for part in parts {
                    merged.push_str(", ");
                    merged.push_str(&part);
                }
                style.family = Some(merged);
            } else {
                style.family = Some(parts.join(", "));
            }
        }
    }
    if let Some((k, v)) = first_key(map, &["size", "font_size", "font-size"]) {
        let n = style_number_value(v, op, id, &format!("{attr_name}.{k}"))?;
        if n <= 0.0 {
            return Err(err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "font size must be positive",
            ));
        }
        style.size = Some(n);
    }
    if let Some((k, v)) = first_key(map, &["weight", "font_weight", "font-weight"]) {
        let text = match v {
            Attr::Str(s) => s.clone(),
            Attr::Int(i) => i.to_string(),
            _ => {
                return Err(err_attr(
                    op,
                    id,
                    &format!("{attr_name}.{k}"),
                    "expected string or integer",
                ));
            }
        };
        style.weight = Some(text);
    }
    if let Some((k, v)) = first_key(map, &["font_style", "font-style"]) {
        let Attr::Str(s) = v else {
            return Err(err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "expected string",
            ));
        };
        style.font_style = Some(s.clone());
    }
    if let Some(Attr::Str(s)) = map.get("style") {
        style.font_style = Some(s.clone());
    }
    if let Some((k, v)) = first_key(map, &["color", "fill", "text_color"]) {
        let color = color_from_attr(v).ok_or_else(|| {
            err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "expected color string or fill dictionary",
            )
        })?;
        style.color = Some(color);
    }
    if let Some((k, v)) = first_key(map, &["opacity", "fill_opacity", "fill-opacity"]) {
        let n = style_number_value(v, op, id, &format!("{attr_name}.{k}"))?;
        style.opacity = Some(n);
    }
    if let Some((k, v)) = first_key(map, &["decoration", "text_decoration", "text-decoration"]) {
        let Attr::Str(s) = v else {
            return Err(err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "expected string",
            ));
        };
        style.decoration = Some(s.clone());
    }
    if let Some((k, v)) = first_key(map, &["underline"]) {
        let Attr::Bool(b) = v else {
            return Err(err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "expected bool",
            ));
        };
        style.underline = Some(*b);
    }
    if let Some((k, v)) = first_key(map, &["strike", "strike_through", "strikethrough"]) {
        let Attr::Bool(b) = v else {
            return Err(err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "expected bool",
            ));
        };
        style.strike = Some(*b);
    }
    if let Some((k, v)) = first_key(map, &["letter_spacing", "letter-spacing", "tracking"]) {
        let n = style_number_value(v, op, id, &format!("{attr_name}.{k}"))?;
        style.letter_spacing = Some(n);
    }
    if let Some((k, v)) = first_key(map, &["line_height", "line-height"]) {
        let n = style_number_value(v, op, id, &format!("{attr_name}.{k}"))?;
        if n <= 0.0 {
            return Err(err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "line height must be positive",
            ));
        }
        style.line_height = Some(n);
    }
    if let Some((k, v)) = first_key(map, &["baseline_shift", "baseline-shift"]) {
        let Attr::Str(s) = v else {
            return Err(err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "expected string",
            ));
        };
        style.baseline_shift = Some(s.clone());
    }
    if let Some((k, v)) = first_key(map, &["text_length"]) {
        let n = style_number_value(v, op, id, &format!("{attr_name}.{k}"))?;
        style.text_length = Some(n);
    }
    if let Some((k, v)) = first_key(map, &["length_adjust"]) {
        let Attr::Str(s) = v else {
            return Err(err_attr(
                op,
                id,
                &format!("{attr_name}.{k}"),
                "expected string",
            ));
        };
        style.length_adjust = Some(s.clone());
    }
    Ok(())
}

fn parse_run_list(
    items: &[Attr],
    op: &Operation,
    id: &str,
    attr_name: &str,
) -> Result<Vec<RunSpec>, SvgRenderError> {
    let mut runs = Vec::new();
    for item in items {
        match item {
            Attr::Str(s) => runs.push(RunSpec {
                text: s.clone(),
                style: TextStyle::default(),
            }),
            Attr::Dict(map) => {
                let text = first_string_in(map, &["text", "value", "content", "label"])
                    .ok_or_else(|| {
                        err_attr(
                            op,
                            id,
                            attr_name,
                            "run dictionary requires a string text field",
                        )
                    })?
                    .to_string();
                let mut style = TextStyle::default();
                apply_style_map(&mut style, map, op, id, attr_name)?;
                runs.push(RunSpec { text, style });
            }
            _ => {
                return Err(err_attr(
                    op,
                    id,
                    attr_name,
                    "text run must be a string or dictionary",
                ));
            }
        }
    }
    if runs.is_empty() {
        return Err(err_missing_geom(op, id, "text line has no runs"));
    }
    Ok(runs)
}

fn decoration_string(style: &TextStyle) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(d) = &style.decoration {
        let trimmed = d.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_string());
        }
    }
    if style.underline == Some(true) && !parts.iter().any(|p| p.contains("underline")) {
        parts.push("underline".into());
    }
    if style.strike == Some(true) && !parts.iter().any(|p| p.contains("line-through")) {
        parts.push("line-through".into());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn full_text_attrs(style: &TextStyle, precision: NumberPrecision) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    if let Some(family) = &style.family {
        push_attr(&mut attrs, "font-family", family.clone());
    }
    if let Some(size) = style.size {
        push_attr(
            &mut attrs,
            "font-size",
            format_finite_unchecked(precision, size),
        );
    }
    if let Some(weight) = &style.weight {
        push_attr(&mut attrs, "font-weight", weight.clone());
    }
    if let Some(fs) = &style.font_style {
        push_attr(&mut attrs, "font-style", fs.clone());
    }
    if let Some(color) = &style.color {
        push_attr(&mut attrs, "fill", color.clone());
    }
    if let Some(opacity) = style.opacity {
        push_attr(
            &mut attrs,
            "opacity",
            format_finite_unchecked(precision, opacity),
        );
    }
    if let Some(anchor) = &style.anchor {
        push_attr(
            &mut attrs,
            "text-anchor",
            crate::emit::text_anchor_value(anchor).to_string(),
        );
    }
    if let Some(dec) = decoration_string(style) {
        push_attr(&mut attrs, "text-decoration", dec);
    }
    if let Some(ls) = style.letter_spacing {
        push_attr(
            &mut attrs,
            "letter-spacing",
            format_finite_unchecked(precision, ls),
        );
    }
    if let Some(bs) = &style.baseline_shift {
        push_attr(&mut attrs, "baseline-shift", bs.clone());
    }
    if let Some(la) = &style.length_adjust {
        push_attr(&mut attrs, "lengthAdjust", la.clone());
    }
    if let Some(tl) = style.text_length {
        push_attr(
            &mut attrs,
            "textLength",
            format_finite_unchecked(precision, tl),
        );
    }
    attrs
}

fn diff_text_attrs(
    parent: &TextStyle,
    child: &TextStyle,
    precision: NumberPrecision,
) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    if child.family != parent.family
        && let Some(family) = &child.family
    {
        push_attr(&mut attrs, "font-family", family.clone());
    }
    if child.size != parent.size
        && let Some(size) = child.size
    {
        push_attr(
            &mut attrs,
            "font-size",
            format_finite_unchecked(precision, size),
        );
    }
    if child.weight != parent.weight
        && let Some(weight) = &child.weight
    {
        push_attr(&mut attrs, "font-weight", weight.clone());
    }
    if child.font_style != parent.font_style
        && let Some(fs) = &child.font_style
    {
        push_attr(&mut attrs, "font-style", fs.clone());
    }
    if child.color != parent.color
        && let Some(color) = &child.color
    {
        push_attr(&mut attrs, "fill", color.clone());
    }
    if child.opacity != parent.opacity
        && let Some(opacity) = child.opacity
    {
        push_attr(
            &mut attrs,
            "opacity",
            format_finite_unchecked(precision, opacity),
        );
    }
    if child.anchor != parent.anchor
        && let Some(anchor) = &child.anchor
    {
        push_attr(
            &mut attrs,
            "text-anchor",
            crate::emit::text_anchor_value(anchor).to_string(),
        );
    }
    let parent_dec = decoration_string(parent);
    let child_dec = decoration_string(child);
    if child_dec != parent_dec {
        push_attr(
            &mut attrs,
            "text-decoration",
            child_dec.unwrap_or_else(|| "none".into()),
        );
    }
    if child.letter_spacing != parent.letter_spacing
        && let Some(ls) = child.letter_spacing
    {
        push_attr(
            &mut attrs,
            "letter-spacing",
            format_finite_unchecked(precision, ls),
        );
    }
    if child.baseline_shift != parent.baseline_shift
        && let Some(bs) = &child.baseline_shift
    {
        push_attr(&mut attrs, "baseline-shift", bs.clone());
    }
    if child.length_adjust != parent.length_adjust
        && let Some(la) = &child.length_adjust
    {
        push_attr(&mut attrs, "lengthAdjust", la.clone());
    }
    if child.text_length != parent.text_length
        && let Some(tl) = child.text_length
    {
        push_attr(
            &mut attrs,
            "textLength",
            format_finite_unchecked(precision, tl),
        );
    }
    attrs
}

fn run_coord_attrs(
    style: &TextStyle,
    op: &Operation,
    id: &str,
    precision: NumberPrecision,
) -> Result<Vec<(String, String)>, SvgRenderError> {
    let mut attrs = Vec::new();
    if let Some(x) = style.x {
        push_attr(
            &mut attrs,
            "x",
            format_number(x, op, id, "text.x", precision)?,
        );
    }
    if let Some(y) = style.y {
        push_attr(
            &mut attrs,
            "y",
            format_number(y, op, id, "text.y", precision)?,
        );
    }
    if let Some(dx) = style.dx {
        push_attr(
            &mut attrs,
            "dx",
            format_number(dx, op, id, "text.dx", precision)?,
        );
    }
    if let Some(dy) = style.dy {
        push_attr(
            &mut attrs,
            "dy",
            format_number(dy, op, id, "text.dy", precision)?,
        );
    }
    Ok(attrs)
}

#[cfg(test)]
mod format_tests {
    use super::{NumberPrecision, format_finite_unchecked};

    #[test]
    fn finite_number_format_half_up_four_decimals() {
        assert_eq!(
            format_finite_unchecked(NumberPrecision::FourDecimals, 12.34566),
            "12.3457"
        );
        assert_eq!(
            format_finite_unchecked(NumberPrecision::FourDecimals, -12.34566),
            "-12.3457"
        );
        assert_eq!(
            format_finite_unchecked(NumberPrecision::FourDecimals, 1.20001),
            "1.2"
        );
        assert_eq!(
            format_finite_unchecked(NumberPrecision::FourDecimals, 0.0),
            "0"
        );
        assert_eq!(
            format_finite_unchecked(NumberPrecision::FourDecimals, -0.00001),
            "0"
        );
        assert_eq!(
            format_finite_unchecked(NumberPrecision::FourDecimals, 46.1074375),
            "46.1074"
        );
    }
}
