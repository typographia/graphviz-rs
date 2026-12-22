//! TextUSM indented-text TextFrontend (id 'textusm', aliases 'usm', 'text-usm')
//! -- G-T2I-09.
//!
//! Zero-dependency pure parser that accepts TextUSM-style indentation trees
//! (4-column levels, tabs count as 4 columns) optionally wrapped in a Markdown
//! fence (textusm/usm/text-usm) and optionally introduced by a diagram-kind
//! header such as '#userstorymap', '#mindmap', '#sequence', '#table', '#er',
//! '#kanban' or '#freeform'.  TextUSM '#' comments are preserved as raw
//! metadata; '# key: value' comments become document properties.
//!
//! Supported diagram kinds (all parsed into verified Drawing IR):
//! - userstorymap: indented activity/task/story tree with clusters, nodes and
//!   parent-child edges.
//! - mindmap: indented topic tree with branch clusters and parent-child edges.
//! - sequence: participant block, sync/async/reply/found/lost messages and
//!   loop/opt/alt/par/... combined fragments lowered to lifeline nodes,
//!   message edges (with sequence metadata) and fragment clusters.
//! - table: header row (first item plus children) and item rows lowered to
//!   diagram.table with deterministic columns/rows.
//! - er: 'relations' and 'tables' sections lowered to entity table nodes with
//!   parsed columns plus typed relationship edges and section clusters.
//! - kanban: top-level lanes and indented cards lowered to column clusters,
//!   card nodes and diagram.board.
//! - freeform / tree: generic indented tree lowering (also the fallback when
//!   no explicit '#kind' header is present and no sequence/ER syntax matches).
//!
//! Every element carries provenance and source line/raw metadata; the raw
//! source, fence-stripped body, comments and properties are preserved in the
//! final diagram.extension payload.  Syntax, indentation, unknown-kind and
//! unclosed-fragment/fence errors return structured FrontendError values with
//! line/column spans (never panics).  Output is deterministic.
//!
//! Shared SVG preview: render_preview_svg / materialize_draw_module lower the
//! parsed nodes/edges or table into a deterministic grid DrawIR/SceneIR and
//! render it through drawing_ir::render_svg.  Limitations: this is a parsing
//! and IR frontend, not a port of the TextUSM Elm layout/renderer (card sizes,
//! colors, lanes, sequence fragments and exact coordinates are semantic IR
//! and metadata here; preview positions are deterministic grid smoke geometry).

use crate::common::text_metrics::{
    DEFAULT_FONT_FAMILY, GraphvizTextMetrics, LabelExtent, measure_label_lines,
};
use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};
use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span, TextFrontend,
    Type, ValueId, render_svg_str, verify_module,
};
use std::collections::{BTreeMap, BTreeSet};

pub const FRONTEND_ID: &str = "textusm";
pub const FRONTEND_ALIASES: &[&str] = &["usm", "text-usm"];
pub const FRONTEND_DIALECT: &str = "diagram";
pub const TEXTUSM_KINDS: &[&str] = &[
    "userstorymap",
    "mindmap",
    "sequence",
    "table",
    "er",
    "kanban",
    "freeform",
];

const DOCUMENT_KIND: &str = "textusm";
const PAGE_ID: &str = "page:0";
const CANVAS_WIDTH: f64 = 1280.0;
const CANVAS_HEIGHT: f64 = 720.0;
const INDENT_WIDTH: usize = 4;
const MAX_INDENT_LEVEL: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    UserStoryMap,
    MindMap,
    Sequence,
    Table,
    Er,
    Kanban,
    Freeform,
}

impl Kind {
    fn canonical(self) -> &'static str {
        match self {
            Kind::UserStoryMap => "userstorymap",
            Kind::MindMap => "mindmap",
            Kind::Sequence => "sequence",
            Kind::Table => "table",
            Kind::Er => "er",
            Kind::Kanban => "kanban",
            Kind::Freeform => "freeform",
        }
    }
}

fn kind_from_header(token: &str) -> Option<Kind> {
    let key = token.trim().to_ascii_lowercase();
    match key.as_str() {
        "userstorymap" | "user-story-map" | "user_story_map" | "usm" => Some(Kind::UserStoryMap),
        "mindmap" | "mind-map" | "mind_map" => Some(Kind::MindMap),
        "sequence" | "sequencediagram" | "sequence-diagram" | "sequence_diagram" => {
            Some(Kind::Sequence)
        }
        "table" => Some(Kind::Table),
        "er" | "erd" | "erdiagram" | "er-diagram" | "er_diagram" => Some(Kind::Er),
        "kanban" => Some(Kind::Kanban),
        "freeform" | "free-form" | "free_form" | "tree" => Some(Kind::Freeform),
        _ => None,
    }
}

/// The TextUSM indented-text frontend.
#[derive(Clone, Copy, Debug, Default)]
pub struct TextUsmFrontend;

impl TextFrontend for TextUsmFrontend {
    fn id(&self) -> &'static str {
        FRONTEND_ID
    }

    fn aliases(&self) -> &'static [&'static str] {
        FRONTEND_ALIASES
    }

    fn dialect(&self) -> &'static str {
        FRONTEND_DIALECT
    }

    fn parse(&self, source: &str, _options: &FrontendOptions) -> Result<Module, FrontendError> {
        let parsed = parse_document(source)?;
        let kind = parsed
            .declared_kind
            .unwrap_or_else(|| infer_kind(&parsed.roots));
        let (origin_line, origin_col) = parsed
            .declared_line
            .or_else(|| parsed.roots.first().map(|r| (r.no, r.col)))
            .unwrap_or((1, 1));
        let mut module = build_module(&parsed, kind, origin_line, origin_col)?;
        migrate_textusm_payloads(&mut module.ops);
        if let Err(errors) = verify_module(&module) {
            let details = errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            return Err(FrontendError::new(
                FRONTEND_ID,
                format!("textusm frontend produced invalid Drawing IR: {details}"),
            ));
        }
        Ok(module)
    }
}

/// Register the TextUSM frontend (canonical id 'textusm', aliases 'usm', 'text-usm').
pub fn register_textusm_frontend(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    registry.register(Box::new(TextUsmFrontend))
}

/// Parse TextUSM source and return a verified Drawing IR module.
pub fn parse_textusm_to_module(source: &str) -> Result<Module, FrontendError> {
    TextUsmFrontend.parse(source, &FrontendOptions::default())
}

/// Parse TextUSM source and render the shared SVG preview in one step.
pub fn parse_and_render_svg(source: &str) -> Result<String, FrontendError> {
    let module = parse_textusm_to_module(source)?;
    render_preview_svg(&module)
}

fn migrate_textusm_payloads(ops: &mut [Operation]) {
    for op in ops {
        if let Some(Attr::Dict(mut body)) = op.attrs.remove("body") {
            let mut textusm = BTreeMap::new();
            for (source, target) in [
                ("textusm_kind", "kind"),
                ("textusm_role", "role"),
                ("textusm_attributes", "attributes"),
            ] {
                if let Some(value) = body.remove(source) {
                    textusm.insert(target.to_string(), value);
                }
            }
            if !textusm.is_empty() {
                op.attrs.insert("textusm".to_string(), Attr::Dict(textusm));
            }
            if !body.is_empty() {
                op.attrs.insert("body".to_string(), Attr::Dict(body));
            }
        }
        for region in &mut op.regions {
            migrate_textusm_payloads(&mut region.ops);
        }
    }
}

fn parse_error(line: u32, col: u32, message: impl Into<String>) -> FrontendError {
    FrontendError::at(
        FRONTEND_ID,
        message,
        Span {
            file: None,
            line,
            column: col,
        },
    )
}

fn provenance(line: u32, col: u32) -> Attr {
    dict_from([
        ("frontend", Attr::str(FRONTEND_ID)),
        ("line", Attr::int(line as i64)),
        ("col", Attr::int(col as i64)),
    ])
}

fn op_span(line: u32, col: u32) -> Option<Span> {
    Some(Span {
        file: None,
        line,
        column: col,
    })
}

fn dict_from<const N: usize>(entries: [(&str, Attr); N]) -> Attr {
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    Attr::Dict(map)
}

fn canvas_attr() -> Attr {
    dict_from([
        ("width", Attr::float(CANVAS_WIDTH)),
        ("height", Attr::float(CANVAS_HEIGHT)),
        ("unit", Attr::str("px")),
        (
            "viewBox",
            Attr::str(format!(
                "0 0 {} {}",
                CANVAS_WIDTH as i64, CANVAS_HEIGHT as i64
            )),
        ),
    ])
}

struct ModuleBuilder {
    ops: Vec<Operation>,
    next: ValueId,
}

impl ModuleBuilder {
    fn new() -> Self {
        ModuleBuilder {
            ops: Vec::new(),
            next: 0,
        }
    }

    fn emit(&mut self, mut op: Operation, ty: &str) -> ValueId {
        let id = self.next;
        self.next += 1;
        op.results.push((id, Type::new(ty)));
        self.ops.push(op);
        id
    }
}

// ---------------------------------------------------------------------------
// Source preparation, indentation tree and line attribute parsing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct TreeNode {
    no: u32,
    col: u32,
    level: usize,
    raw: String,
    label: String,
    attrs: Option<Attr>,
    children: Vec<TreeNode>,
}

struct ParsedDocument {
    declared_kind: Option<Kind>,
    declared_line: Option<(u32, u32)>,
    properties: BTreeMap<String, String>,
    comments: Vec<String>,
    roots: Vec<TreeNode>,
    raw_source: String,
    body_raw: String,
    line_count: usize,
}

struct ContentLine {
    no: u32,
    col: u32,
    level: usize,
    raw: String,
    label: String,
    attrs: Option<Attr>,
}

struct FlatItem {
    line: ContentLine,
    children: Vec<usize>,
}

fn leading_ws(line: &str) -> (usize, usize) {
    let mut width = 0usize;
    let mut chars = 0usize;
    for ch in line.chars() {
        match ch {
            ' ' => {
                width += 1;
                chars += 1;
            }
            '\t' => {
                width += INDENT_WIDTH;
                chars += 1;
            }
            _ => break,
        }
    }
    (width, chars)
}

fn strip_indent_chars(line: &str, count: usize) -> &str {
    let mut removed = 0usize;
    let mut offset = 0usize;
    for ch in line.chars() {
        if removed >= count || (ch != ' ' && ch != '\t') {
            break;
        }
        removed += 1;
        offset += ch.len_utf8();
    }
    &line[offset..]
}

fn prepare_body(source: &str) -> Result<(Vec<(u32, String)>, String, String), FrontendError> {
    let src = source.strip_prefix('\u{feff}').unwrap_or(source);
    let raw_source = source.to_string();
    let numbered: Vec<(u32, String)> = src
        .split('\n')
        .enumerate()
        .map(|(idx, line)| {
            (
                (idx + 1) as u32,
                line.strip_suffix('\r').unwrap_or(line).to_string(),
            )
        })
        .collect();
    let first_nonblank = numbered
        .iter()
        .position(|(_, line)| !line.trim().is_empty());
    let Some(first_nonblank) = first_nonblank else {
        return Ok((numbered, raw_source, String::new()));
    };
    let first_line = numbered
        .get(first_nonblank)
        .map(|(_, line)| line.as_str())
        .unwrap_or("");
    let trimmed_first = first_line.trim_start();
    let fence_open = trimmed_first.starts_with("\x60\x60\x60") || trimmed_first.starts_with("~~~");
    if !fence_open {
        let body_raw = numbered
            .iter()
            .map(|(_, line)| line.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        return Ok((numbered, raw_source, body_raw));
    }
    let fence_char = trimmed_first.chars().next().unwrap_or('\x60');
    let run_len = trimmed_first
        .chars()
        .take_while(|&ch| ch == fence_char)
        .count();
    let info = trimmed_first.get(run_len..).unwrap_or("").trim();
    let language = info
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let open_col = first_line
        .chars()
        .take_while(|ch| *ch == ' ' || *ch == '\t')
        .count() as u32
        + 1;
    let open_no = (first_nonblank + 1) as u32;
    if language != "textusm" && language != "usm" && language != "text-usm" {
        return Err(parse_error(
            open_no,
            open_col,
            format!("unsupported code fence language '{language}' (expected textusm or usm)"),
        ));
    }
    let mut close_idx: Option<usize> = None;
    for (idx, (_, line)) in numbered.iter().enumerate().skip(first_nonblank + 1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let run = trimmed.chars().take_while(|ch| *ch == fence_char).count();
        let rest = trimmed.get(run..).unwrap_or("").trim();
        if run >= run_len && rest.is_empty() {
            close_idx = Some(idx);
            break;
        }
    }
    let Some(close_idx) = close_idx else {
        return Err(parse_error(
            open_no,
            open_col,
            "unterminated textusm code fence",
        ));
    };
    let open_indent = first_line
        .chars()
        .take_while(|ch| *ch == ' ' || *ch == '\t')
        .count();
    let mut body_lines = Vec::new();
    for (no, line) in numbered.iter().take(close_idx).skip(first_nonblank + 1) {
        body_lines.push((*no, strip_indent_chars(line, open_indent).to_string()));
    }
    let body_raw = body_lines
        .iter()
        .map(|(_, line)| line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    Ok((body_lines, raw_source, body_raw))
}

fn property_comment(trimmed: &str) -> Option<(String, String)> {
    let body = trimmed.strip_prefix('#')?.trim();
    let idx = body.find(':')?;
    let key = body.get(..idx)?.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return None;
    }
    let value = body.get(idx + 1..)?.trim();
    if value.is_empty() {
        return None;
    }
    Some((key.to_ascii_lowercase(), value.to_string()))
}

fn parse_document(source: &str) -> Result<ParsedDocument, FrontendError> {
    let (body_lines, raw_source, body_raw) = prepare_body(source)?;
    let line_count = body_lines.len();
    let mut declared_kind: Option<Kind> = None;
    let mut declared_line: Option<(u32, u32)> = None;
    let mut properties: BTreeMap<String, String> = BTreeMap::new();
    let mut comments: Vec<String> = Vec::new();
    let mut flat: Vec<FlatItem> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut prev_level: Option<usize> = None;
    let mut seen_content = false;
    let mut first_content_span: Option<(u32, u32)> = None;
    for (no, line) in &body_lines {
        let (indent_width, leading_chars) = leading_ws(line);
        let rest = line.get(leading_chars..).unwrap_or("");
        let trimmed = rest.trim();
        if trimmed.is_empty() {
            continue;
        }
        let col = leading_chars as u32 + 1;
        if indent_width == 0
            && !seen_content
            && trimmed.starts_with('#')
            && trimmed.chars().nth(1).is_some_and(|ch| !ch.is_whitespace())
        {
            let token = trimmed
                .get(1..)
                .unwrap_or("")
                .split_whitespace()
                .next()
                .unwrap_or("");
            if let Some(kind) = kind_from_header(token) {
                if declared_kind.is_some() {
                    return Err(parse_error(*no, col, "duplicate TextUSM diagram header"));
                }
                declared_kind = Some(kind);
                declared_line = Some((*no, col));
                continue;
            }
            if !token.is_empty() {
                return Err(parse_error(
                    *no,
                    col,
                    format!("unknown TextUSM diagram kind '{token}'"),
                ));
            }
        }
        if trimmed.starts_with('#') {
            comments.push(trimmed.to_string());
            if let Some((key, value)) = property_comment(trimmed) {
                properties.entry(key).or_insert(value);
            }
            continue;
        }
        if indent_width % INDENT_WIDTH != 0 {
            return Err(parse_error(
                *no,
                col,
                "invalid indentation: expected a multiple of 4 columns (spaces; tabs count as 4)",
            ));
        }
        let level = indent_width / INDENT_WIDTH;
        if level > MAX_INDENT_LEVEL {
            return Err(parse_error(
                *no,
                col,
                format!("invalid indentation: maximum nesting depth is {MAX_INDENT_LEVEL}"),
            ));
        }
        match prev_level {
            None => {
                if level != 0 {
                    return Err(parse_error(
                        *no,
                        col,
                        "invalid indentation: first content line must not be indented",
                    ));
                }
            }
            Some(previous) => {
                if level > previous + 1 {
                    return Err(parse_error(
                        *no,
                        col,
                        format!(
                            "invalid indentation: expected at most level {}, got level {level}",
                            previous + 1
                        ),
                    ));
                }
            }
        }
        let (label, attrs) = parse_line_settings(trimmed, *no, col)?;
        if label.trim().is_empty() {
            return Err(parse_error(*no, col, "empty TextUSM item label"));
        }
        let raw = line.clone();
        let content = ContentLine {
            no: *no,
            col,
            level,
            raw,
            label: label.trim().to_string(),
            attrs,
        };
        if first_content_span.is_none() {
            first_content_span = Some((*no, col));
        }
        seen_content = true;
        let idx = flat.len();
        let parent = if level == 0 {
            None
        } else {
            match stack.get(level - 1) {
                Some(&parent) => Some(parent),
                None => {
                    return Err(parse_error(
                        *no,
                        col,
                        format!("invalid indentation: no parent at level {}", level - 1),
                    ));
                }
            }
        };
        if let Some(parent_idx) = parent {
            if let Some(item) = flat.get_mut(parent_idx) {
                item.children.push(idx);
            }
        } else {
            roots.push(idx);
        }
        stack.truncate(level);
        stack.push(idx);
        prev_level = Some(level);
        flat.push(FlatItem {
            line: content,
            children: Vec::new(),
        });
    }
    if flat.is_empty() {
        let (line, col) = declared_line.or(first_content_span).unwrap_or((1, 1));
        return Err(parse_error(
            line,
            col,
            "empty TextUSM input (no content lines)",
        ));
    }
    let root_nodes = roots
        .iter()
        .map(|&idx| build_tree_node(&flat, idx))
        .collect::<Vec<_>>();
    Ok(ParsedDocument {
        declared_kind,
        declared_line,
        properties,
        comments,
        roots: root_nodes,
        raw_source,
        body_raw,
        line_count,
    })
}

fn build_tree_node(flat: &[FlatItem], idx: usize) -> TreeNode {
    let item = &flat[idx];
    let children = item
        .children
        .iter()
        .map(|&child| build_tree_node(flat, child))
        .collect();
    TreeNode {
        no: item.line.no,
        col: item.line.col,
        level: item.line.level,
        raw: item.line.raw.clone(),
        label: item.line.label.clone(),
        attrs: item.line.attrs.clone(),
        children,
    }
}

fn parse_line_settings(
    text: &str,
    line: u32,
    base_col: u32,
) -> Result<(String, Option<Attr>), FrontendError> {
    if let Some(pos) = text.rfind(": |") {
        let rest = text.get(pos + 3..).unwrap_or("").trim();
        let label = text.get(..pos).unwrap_or("").trim_end().to_string();
        let span_col = base_col + text.get(..pos).unwrap_or("").chars().count() as u32;
        let map = parse_settings_object(rest).map_err(|msg| {
            parse_error(
                line,
                span_col,
                format!("invalid TextUSM attribute settings: {msg}"),
            )
        })?;
        return Ok((label, Some(Attr::Dict(map))));
    }
    if let Some(pos) = text.rfind('|') {
        let rest = text.get(pos + 1..).unwrap_or("").trim();
        if rest.starts_with('{') {
            let label = text.get(..pos).unwrap_or("").trim_end().to_string();
            let span_col = base_col + text.get(..pos).unwrap_or("").chars().count() as u32;
            let map = parse_settings_object(rest).map_err(|msg| {
                parse_error(
                    line,
                    span_col,
                    format!("invalid TextUSM attribute settings: {msg}"),
                )
            })?;
            return Ok((label, Some(Attr::Dict(map))));
        }
    }
    Ok((text.to_string(), None))
}

fn parse_settings_object(text: &str) -> Result<BTreeMap<String, Attr>, String> {
    let mut parser = JsonParser { src: text, pos: 0 };
    parser.skip_ws();
    let value = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.src.len() {
        return Err("trailing characters after settings object".to_string());
    }
    match value {
        Attr::Dict(map) => Ok(map),
        _ => Err("settings must be a JSON object".to_string()),
    }
}

struct JsonParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while let Some(byte) = self.src.as_bytes().get(self.pos)
            && (*byte == b' ' || *byte == b'\t' || *byte == b'\n' || *byte == b'\r')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    fn expect_literal(&mut self, literal: &str) -> Result<(), String> {
        let end = self.pos.saturating_add(literal.len());
        if self.src.get(self.pos..end) == Some(literal) {
            self.pos = end;
            Ok(())
        } else {
            Err(format!("expected '{literal}'"))
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<Attr, String> {
        if depth > 32 {
            return Err("settings nesting is too deep".to_string());
        }
        self.skip_ws();
        match self.peek() {
            None => Err("unexpected end of settings".to_string()),
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string().map(Attr::Str),
            Some(b't') => {
                self.expect_literal("true")?;
                Ok(Attr::bool(true))
            }
            Some(b'f') => {
                self.expect_literal("false")?;
                Ok(Attr::bool(false))
            }
            Some(b'n') => {
                self.expect_literal("null")?;
                Ok(Attr::Unit)
            }
            Some(b'-') | Some(b'0'..=b'9') => self.parse_number(),
            Some(other) => Err(format!("unexpected character '{}'", other as char)),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Attr, String> {
        if self.bump() != Some(b'{') {
            return Err("expected '{'".to_string());
        }
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.bump();
            return Ok(Attr::Dict(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err("expected object key string".to_string());
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bump() != Some(b':') {
                return Err("expected ':' after object key".to_string());
            }
            let value = self.parse_value(depth)?;
            map.insert(key, value);
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b'}') => break,
                _ => return Err("expected ',' or '}' in object".to_string()),
            }
        }
        Ok(Attr::Dict(map))
    }

    fn parse_array(&mut self, depth: usize) -> Result<Attr, String> {
        if self.bump() != Some(b'[') {
            return Err("expected '['".to_string());
        }
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.bump();
            return Ok(Attr::Array(items));
        }
        loop {
            let value = self.parse_value(depth)?;
            items.push(value);
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b']') => break,
                _ => return Err("expected ',' or ']' in array".to_string()),
            }
        }
        Ok(Attr::Array(items))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.bump() != Some(b'"') {
            return Err("expected string".to_string());
        }
        let mut out = String::new();
        loop {
            let byte = self
                .bump()
                .ok_or_else(|| "unterminated string".to_string())?;
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self
                        .bump()
                        .ok_or_else(|| "unterminated string escape".to_string())?;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            let ch = char::from_u32(code)
                                .ok_or_else(|| "invalid unicode escape".to_string())?;
                            out.push(ch);
                        }
                        other => {
                            return Err(format!("invalid escape '\\{}'", other as char));
                        }
                    }
                }
                0x00..=0x1f => return Err("control character in string".to_string()),
                _ => {
                    let start = self.pos - 1;
                    let ch = self
                        .src
                        .get(start..)
                        .and_then(|rest| rest.chars().next())
                        .ok_or_else(|| "invalid UTF-8 in string".to_string())?;
                    out.push(ch);
                    self.pos = start + ch.len_utf8();
                }
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u32, String> {
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = self
                .bump()
                .ok_or_else(|| "incomplete unicode escape".to_string())?;
            let digit = match byte {
                b'0'..=b'9' => (byte - b'0') as u32,
                b'a'..=b'f' => (byte - b'a' + 10) as u32,
                b'A'..=b'F' => (byte - b'A' + 10) as u32,
                _ => return Err("invalid unicode escape digit".to_string()),
            };
            value = value * 16 + digit;
        }
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<Attr, String> {
        let start = self.pos;
        while let Some(byte) = self.peek() {
            if byte.is_ascii_digit()
                || byte == b'-'
                || byte == b'+'
                || byte == b'.'
                || byte == b'e'
                || byte == b'E'
            {
                self.pos += 1;
            } else {
                break;
            }
        }
        let token = self.src.get(start..self.pos).unwrap_or("");
        if token.is_empty() {
            return Err("expected number".to_string());
        }
        let is_float = token.contains('.') || token.contains('e') || token.contains('E');
        if !is_float && let Ok(value) = token.parse::<i64>() {
            return Ok(Attr::int(value));
        }
        let value = token
            .parse::<f64>()
            .map_err(|_| format!("invalid number '{token}'"))?;
        if !value.is_finite() {
            return Err(format!("non-finite number '{token}'"));
        }
        Ok(Attr::float(value))
    }
}

// ---------------------------------------------------------------------------
// Kind inference and module building
// ---------------------------------------------------------------------------

fn is_fragment_keyword(label: &str) -> bool {
    matches!(
        label.trim().to_ascii_lowercase().as_str(),
        "alt"
            | "opt"
            | "par"
            | "loop"
            | "break"
            | "critical"
            | "assert"
            | "neg"
            | "ignore"
            | "consider"
    )
}

fn label_looks_like_seq_message(label: &str) -> bool {
    let tokens: Vec<&str> = label.split_whitespace().collect();
    (tokens.len() == 2 && (tokens[0] == "o->" || tokens[1] == "->o"))
        || (tokens.len() == 3
            && matches!(
                tokens[1],
                "->" | "->>" | "-->" | "<-" | "<--" | "<<-" | "->o" | "o->" | "o<-" | "<-o"
            ))
}

fn infer_kind(roots: &[TreeNode]) -> Kind {
    let has_relations = roots
        .iter()
        .any(|root| root.label.trim().eq_ignore_ascii_case("relations"));
    let has_tables = roots
        .iter()
        .any(|root| root.label.trim().eq_ignore_ascii_case("tables"));
    if has_relations || has_tables {
        return Kind::Er;
    }
    let has_participant = roots
        .iter()
        .any(|root| root.label.trim().eq_ignore_ascii_case("participant"));
    if has_participant
        || roots.iter().any(|root| {
            label_looks_like_seq_message(&root.label) || is_fragment_keyword(&root.label)
        })
    {
        return Kind::Sequence;
    }
    Kind::Freeform
}

fn build_module(
    parsed: &ParsedDocument,
    kind: Kind,
    origin_line: u32,
    origin_col: u32,
) -> Result<Module, FrontendError> {
    let mut builder = ModuleBuilder::new();
    let mut page = Operation::new("diagram.page")
        .with_attr("id", Attr::str(PAGE_ID))
        .with_attr("canvas", canvas_attr())
        .with_attr("provenance", provenance(origin_line, origin_col));
    page.span = op_span(origin_line, origin_col);
    let _ = builder.emit(page, "diagram.page");

    match kind {
        Kind::UserStoryMap | Kind::MindMap | Kind::Freeform => {
            emit_tree_kind(&mut builder, kind, &parsed.roots)?;
        }
        Kind::Sequence => {
            emit_sequence(&mut builder, parsed, origin_line, origin_col)?;
        }
        Kind::Table => {
            emit_table(&mut builder, &parsed.roots)?;
        }
        Kind::Er => {
            emit_er(&mut builder, parsed, origin_line, origin_col)?;
        }
        Kind::Kanban => {
            emit_kanban(&mut builder, &parsed.roots)?;
        }
    }

    emit_extension(&mut builder, parsed, kind, origin_line, origin_col);
    let doc_name = parsed
        .properties
        .get("title")
        .or_else(|| parsed.properties.get("name"))
        .cloned()
        .unwrap_or_else(|| kind.canonical().to_string());
    let doc_id = builder.next;
    let mut document = Operation::new("diagram.document")
        .with_attr("kind", Attr::str(DOCUMENT_KIND))
        .with_attr("name", Attr::str(doc_name))
        .with_attr("source_frontend", Attr::str(FRONTEND_ID))
        .with_attr("canvas", canvas_attr())
        .with_attr("provenance", provenance(origin_line, origin_col))
        .with_region(builder.ops)
        .with_result(doc_id, Type::new("diagram.document"));
    document.span = op_span(origin_line, origin_col);
    Ok(Module::new(vec![document]))
}

fn emit_extension(
    builder: &mut ModuleBuilder,
    parsed: &ParsedDocument,
    kind: Kind,
    origin_line: u32,
    origin_col: u32,
) {
    let mut payload = BTreeMap::new();
    payload.insert("kind".to_string(), Attr::str(kind.canonical()));
    payload.insert("raw".to_string(), Attr::str(parsed.raw_source.clone()));
    payload.insert("body".to_string(), Attr::str(parsed.body_raw.clone()));
    payload.insert("lines".to_string(), Attr::int(parsed.line_count as i64));
    if let Some((line, _)) = parsed.declared_line {
        payload.insert("header_line".to_string(), Attr::int(line as i64));
    }
    if !parsed.comments.is_empty() {
        payload.insert(
            "comments".to_string(),
            Attr::Array(
                parsed
                    .comments
                    .iter()
                    .map(|c| Attr::str(c.clone()))
                    .collect(),
            ),
        );
    }
    if !parsed.properties.is_empty() {
        let mut props = BTreeMap::new();
        for (key, value) in &parsed.properties {
            props.insert(key.clone(), Attr::str(value.clone()));
        }
        payload.insert("properties".to_string(), Attr::Dict(props));
    }
    let mut ext = Operation::new("diagram.extension")
        .with_attr("kind", Attr::str(format!("textusm.{}", kind.canonical())))
        .with_attr("payload", Attr::Dict(payload))
        .with_attr("provenance", provenance(origin_line, origin_col));
    ext.span = op_span(origin_line, origin_col);
    builder.emit(ext, "diagram.extension");
}

// ---------------------------------------------------------------------------
// Tree kinds: User Story Map, Mind Map, Freeform/Tree
// ---------------------------------------------------------------------------

fn tree_role(kind: Kind, level: usize) -> &'static str {
    match kind {
        Kind::UserStoryMap => match level {
            0 => "activity",
            1 => "task",
            _ => "story",
        },
        Kind::MindMap => "topic",
        _ => "item",
    }
}

struct TreeClusterSpec {
    id: String,
    parent_id: Option<String>,
    label: String,
    cluster_kind: &'static str,
    body: BTreeMap<String, Attr>,
    line: u32,
    col: u32,
}

struct TreeEdgeSpec {
    from_path: String,
    to_path: String,
    body: BTreeMap<String, Attr>,
    line: u32,
    col: u32,
}

fn tree_join(parent: &str, index: usize) -> String {
    if parent.is_empty() {
        index.to_string()
    } else {
        format!("{parent}.{index}")
    }
}

fn collect_tree_clusters(
    nodes: &[TreeNode],
    parent_path: &str,
    parent_cluster: Option<&str>,
    kind: Kind,
    out: &mut Vec<TreeClusterSpec>,
) {
    for (index, node) in nodes.iter().enumerate() {
        if node.children.is_empty() {
            continue;
        }
        let path = tree_join(parent_path, index);
        let cluster_id = format!("cluster:{path}");
        let role = tree_role(kind, node.level);
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-cluster"));
        body.insert("textusm_kind".to_string(), Attr::str(kind.canonical()));
        body.insert("textusm_role".to_string(), Attr::str(role));
        body.insert("depth".to_string(), Attr::int(node.level as i64));
        body.insert("path".to_string(), Attr::str(path.clone()));
        body.insert("line".to_string(), Attr::int(node.no as i64));
        body.insert("raw".to_string(), Attr::str(node.raw.clone()));
        if let Some(attrs) = &node.attrs {
            body.insert("textusm_attributes".to_string(), attrs.clone());
        }
        out.push(TreeClusterSpec {
            id: cluster_id.clone(),
            parent_id: parent_cluster.map(str::to_string),
            label: node.label.clone(),
            cluster_kind: role,
            body,
            line: node.no,
            col: node.col,
        });
        collect_tree_clusters(&node.children, &path, Some(&cluster_id), kind, out);
    }
}

fn emit_tree_nodes(
    builder: &mut ModuleBuilder,
    nodes: &[TreeNode],
    parent_path: &str,
    parent_cluster: Option<&str>,
    kind: Kind,
    node_ssa: &mut BTreeMap<String, ValueId>,
) {
    for (index, node) in nodes.iter().enumerate() {
        let path = tree_join(parent_path, index);
        let role = tree_role(kind, node.level);
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-node"));
        body.insert("textusm_kind".to_string(), Attr::str(kind.canonical()));
        body.insert("textusm_role".to_string(), Attr::str(role));
        body.insert("depth".to_string(), Attr::int(node.level as i64));
        body.insert("path".to_string(), Attr::str(path.clone()));
        body.insert("line".to_string(), Attr::int(node.no as i64));
        body.insert("raw".to_string(), Attr::str(node.raw.clone()));
        if let Some(attrs) = &node.attrs {
            body.insert("textusm_attributes".to_string(), attrs.clone());
        }
        let mut op = Operation::new("diagram.node")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr("id", Attr::str(format!("node:{path}")))
            .with_attr("label", Attr::str(node.label.clone()))
            .with_attr("element_kind", Attr::str(role))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(node.no, node.col));
        if let Some(parent) = parent_cluster {
            op = op.with_attr("parent_id", Attr::str(parent.to_string()));
        }
        op.span = op_span(node.no, node.col);
        let ssa = builder.emit(op, "diagram.node");
        node_ssa.insert(path.clone(), ssa);
        if !node.children.is_empty() {
            let cluster_id = format!("cluster:{path}");
            emit_tree_nodes(
                builder,
                &node.children,
                &path,
                Some(&cluster_id),
                kind,
                node_ssa,
            );
        }
    }
}

fn push_descendant_edges(
    node: &TreeNode,
    node_path: &str,
    kind: Kind,
    edges: &mut Vec<TreeEdgeSpec>,
) {
    for (index, child) in node.children.iter().enumerate() {
        let child_path = format!("{node_path}.{index}");
        let child_role = tree_role(kind, child.level);
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-tree-edge"));
        body.insert("textusm_kind".to_string(), Attr::str(kind.canonical()));
        body.insert("parent_path".to_string(), Attr::str(node_path.to_string()));
        body.insert("child_path".to_string(), Attr::str(child_path.clone()));
        body.insert("child_role".to_string(), Attr::str(child_role));
        body.insert("line".to_string(), Attr::int(child.no as i64));
        body.insert("raw".to_string(), Attr::str(child.raw.clone()));
        edges.push(TreeEdgeSpec {
            from_path: node_path.to_string(),
            to_path: child_path.clone(),
            body,
            line: child.no,
            col: child.col,
        });
        push_descendant_edges(child, &child_path, kind, edges);
    }
}

fn emit_tree_kind(
    builder: &mut ModuleBuilder,
    kind: Kind,
    roots: &[TreeNode],
) -> Result<(), FrontendError> {
    let mut clusters = Vec::new();
    collect_tree_clusters(roots, "", None, kind, &mut clusters);
    for cluster in clusters {
        let mut op = Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr("id", Attr::str(cluster.id))
            .with_attr("label", Attr::str(cluster.label))
            .with_attr("cluster_kind", Attr::str(cluster.cluster_kind))
            .with_attr("body", Attr::Dict(cluster.body))
            .with_attr("provenance", provenance(cluster.line, cluster.col));
        if let Some(parent) = cluster.parent_id {
            op = op.with_attr("parent_id", Attr::str(parent));
        }
        op.span = op_span(cluster.line, cluster.col);
        builder.emit(op, "diagram.cluster");
    }
    let mut node_ssa = BTreeMap::new();
    emit_tree_nodes(builder, roots, "", None, kind, &mut node_ssa);
    let mut edges = Vec::new();
    for (index, root) in roots.iter().enumerate() {
        let path = index.to_string();
        push_descendant_edges(root, &path, kind, &mut edges);
    }
    for (index, edge) in edges.into_iter().enumerate() {
        let Some(&tail) = node_ssa.get(&edge.from_path) else {
            return Err(FrontendError::new(
                FRONTEND_ID,
                format!("internal error: missing tree node '{}'", edge.from_path),
            ));
        };
        let Some(&head) = node_ssa.get(&edge.to_path) else {
            return Err(FrontendError::new(
                FRONTEND_ID,
                format!("internal error: missing tree node '{}'", edge.to_path),
            ));
        };
        let mut op = Operation::new("diagram.edge")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_operand(tail, Type::new("diagram.node"))
            .with_operand(head, Type::new("diagram.node"))
            .with_attr("id", Attr::str(format!("edge:{index}")))
            .with_attr("edge_kind", Attr::str("directed"))
            .with_attr("relation_kind", Attr::str("parent_child"))
            .with_attr("body", Attr::Dict(edge.body))
            .with_attr("provenance", provenance(edge.line, edge.col));
        op.span = op_span(edge.line, edge.col);
        builder.emit(op, "diagram.edge");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Table kind
// ---------------------------------------------------------------------------

fn emit_table(builder: &mut ModuleBuilder, roots: &[TreeNode]) -> Result<(), FrontendError> {
    let Some(header) = roots.first() else {
        return Err(parse_error(1, 1, "table requires a header row"));
    };
    let mut columns = Vec::new();
    columns.push(Attr::str(header.label.clone()));
    for child in &header.children {
        columns.push(Attr::str(child.label.clone()));
    }
    let mut rows = Vec::new();
    for row in roots.iter().skip(1) {
        let mut cells = Vec::new();
        cells.push(Attr::str(row.label.clone()));
        for child in &row.children {
            cells.push(Attr::str(child.label.clone()));
        }
        rows.push(Attr::Array(cells));
    }
    let mut table = BTreeMap::new();
    table.insert("header".to_string(), Attr::bool(true));
    table.insert("columns".to_string(), Attr::Array(columns));
    table.insert("rows".to_string(), Attr::Array(rows));
    let mut op = Operation::new("diagram.table")
        .with_attr("page_id", Attr::str(PAGE_ID))
        .with_attr("id", Attr::str("table:0"))
        .with_attr("table", Attr::Dict(table))
        .with_attr("table_kind", Attr::str("textusm-table"))
        .with_attr("provenance", provenance(header.no, header.col));
    op.span = op_span(header.no, header.col);
    builder.emit(op, "diagram.table");
    Ok(())
}

// ---------------------------------------------------------------------------
// Kanban kind
// ---------------------------------------------------------------------------

fn emit_kanban(builder: &mut ModuleBuilder, roots: &[TreeNode]) -> Result<(), FrontendError> {
    for lane in roots {
        for card in &lane.children {
            if let Some(child) = card.children.first() {
                return Err(parse_error(
                    child.no,
                    child.col,
                    format!(
                        "unsupported nested content under kanban card '{}'",
                        card.label
                    ),
                ));
            }
        }
    }
    for (lane_index, lane) in roots.iter().enumerate() {
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-kanban-column"));
        body.insert("textusm_kind".to_string(), Attr::str("kanban"));
        body.insert("index".to_string(), Attr::int(lane_index as i64));
        body.insert("line".to_string(), Attr::int(lane.no as i64));
        body.insert("raw".to_string(), Attr::str(lane.raw.clone()));
        if let Some(attrs) = &lane.attrs {
            body.insert("textusm_attributes".to_string(), attrs.clone());
        }
        let mut op = Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr("id", Attr::str(format!("cluster:lane-{lane_index}")))
            .with_attr("label", Attr::str(lane.label.clone()))
            .with_attr("cluster_kind", Attr::str("kanban-column"))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(lane.no, lane.col));
        op.span = op_span(lane.no, lane.col);
        builder.emit(op, "diagram.cluster");
    }
    for (lane_index, lane) in roots.iter().enumerate() {
        for (card_index, card) in lane.children.iter().enumerate() {
            let mut body = BTreeMap::new();
            body.insert("kind".to_string(), Attr::str("textusm-kanban-card"));
            body.insert("textusm_kind".to_string(), Attr::str("kanban"));
            body.insert("column".to_string(), Attr::str(lane.label.clone()));
            body.insert("column_index".to_string(), Attr::int(lane_index as i64));
            body.insert("card_index".to_string(), Attr::int(card_index as i64));
            body.insert("line".to_string(), Attr::int(card.no as i64));
            body.insert("raw".to_string(), Attr::str(card.raw.clone()));
            if let Some(attrs) = &card.attrs {
                body.insert("textusm_attributes".to_string(), attrs.clone());
            }
            let mut op = Operation::new("diagram.node")
                .with_attr("page_id", Attr::str(PAGE_ID))
                .with_attr(
                    "id",
                    Attr::str(format!("node:card-{lane_index}-{card_index}")),
                )
                .with_attr("parent_id", Attr::str(format!("cluster:lane-{lane_index}")))
                .with_attr("label", Attr::str(card.label.clone()))
                .with_attr("element_kind", Attr::str("task"))
                .with_attr("body", Attr::Dict(body))
                .with_attr("provenance", provenance(card.no, card.col));
            op.span = op_span(card.no, card.col);
            builder.emit(op, "diagram.node");
        }
    }
    let mut columns = Vec::new();
    for lane in roots {
        let mut column = BTreeMap::new();
        column.insert("name".to_string(), Attr::str(lane.label.clone()));
        column.insert("line".to_string(), Attr::int(lane.no as i64));
        column.insert(
            "cards".to_string(),
            Attr::Array(
                lane.children
                    .iter()
                    .map(|card| Attr::str(card.label.clone()))
                    .collect(),
            ),
        );
        columns.push(Attr::Dict(column));
    }
    let mut board = BTreeMap::new();
    board.insert("columns".to_string(), Attr::Array(columns));
    let first = roots.first();
    let (line, col) = first.map(|n| (n.no, n.col)).unwrap_or((1, 1));
    let mut op = Operation::new("diagram.board")
        .with_attr("page_id", Attr::str(PAGE_ID))
        .with_attr("id", Attr::str("board:0"))
        .with_attr("board", Attr::Dict(board))
        .with_attr("provenance", provenance(line, col));
    op.span = op_span(line, col);
    builder.emit(op, "diagram.board");
    Ok(())
}

// ---------------------------------------------------------------------------
// ER Diagram kind
// ---------------------------------------------------------------------------

struct ErTableDef {
    id: String,
    name: String,
    node: TreeNode,
    columns: Vec<Attr>,
}

struct ErRelationDef {
    left: String,
    right: String,
    relation: &'static str,
    operator: String,
    left_cardinality: &'static str,
    right_cardinality: &'static str,
    node: TreeNode,
}

fn emit_er(
    builder: &mut ModuleBuilder,
    parsed: &ParsedDocument,
    origin_line: u32,
    origin_col: u32,
) -> Result<(), FrontendError> {
    let mut relations_section: Option<&TreeNode> = None;
    let mut tables_section: Option<&TreeNode> = None;
    for root in &parsed.roots {
        let key = root.label.trim().to_ascii_lowercase();
        match key.as_str() {
            "relations" => {
                if relations_section.is_some() {
                    return Err(parse_error(
                        root.no,
                        root.col,
                        "duplicate ER 'relations' section",
                    ));
                }
                relations_section = Some(root);
            }
            "tables" => {
                if tables_section.is_some() {
                    return Err(parse_error(
                        root.no,
                        root.col,
                        "duplicate ER 'tables' section",
                    ));
                }
                tables_section = Some(root);
            }
            _ => {
                return Err(parse_error(
                    root.no,
                    root.col,
                    format!(
                        "unexpected ER section '{}' (expected 'relations' or 'tables')",
                        root.label
                    ),
                ));
            }
        }
    }
    let Some(relations_section) = relations_section else {
        return Err(parse_error(
            origin_line,
            origin_col,
            "ER diagram requires a 'relations' section",
        ));
    };
    let Some(tables_section) = tables_section else {
        return Err(parse_error(
            origin_line,
            origin_col,
            "ER diagram requires a 'tables' section",
        ));
    };
    if tables_section.children.is_empty() {
        return Err(parse_error(
            tables_section.no,
            tables_section.col,
            "ER 'tables' section has no tables",
        ));
    }
    let mut tables: Vec<ErTableDef> = Vec::new();
    let mut table_index: BTreeMap<String, usize> = BTreeMap::new();
    for table_node in &tables_section.children {
        let label = table_node.label.trim();
        let (name_part, position) = match label.split_once('|') {
            Some((name, pos)) => (name.trim(), Some(pos.trim().to_string())),
            None => (label, None),
        };
        if name_part.is_empty() {
            return Err(parse_error(
                table_node.no,
                table_node.col,
                "ER table name must not be empty",
            ));
        }
        if table_index.contains_key(name_part) {
            return Err(parse_error(
                table_node.no,
                table_node.col,
                format!("duplicate ER table '{name_part}'"),
            ));
        }
        if table_node.children.is_empty() {
            return Err(parse_error(
                table_node.no,
                table_node.col,
                format!("ER table '{name_part}' has no columns"),
            ));
        }
        let mut columns = Vec::new();
        for column in &table_node.children {
            if let Some(child) = column.children.first() {
                return Err(parse_error(
                    child.no,
                    child.col,
                    format!(
                        "unexpected nested content under ER column '{}'",
                        column.label
                    ),
                ));
            }
            let tokens: Vec<&str> = column.label.split_whitespace().collect();
            if tokens.len() < 2 {
                return Err(parse_error(
                    column.no,
                    column.col,
                    format!(
                        "ER column must be '<name> <type> [attributes...]', got '{}'",
                        column.label
                    ),
                ));
            }
            let mut col = BTreeMap::new();
            col.insert("name".to_string(), Attr::str(tokens[0]));
            col.insert("data_type".to_string(), Attr::str(tokens[1]));
            col.insert(
                "qualifiers".to_string(),
                Attr::Array(tokens[2..].iter().map(|t| Attr::str(*t)).collect()),
            );
            col.insert("line".to_string(), Attr::int(column.no as i64));
            col.insert("raw".to_string(), Attr::str(column.raw.clone()));
            columns.push(Attr::Dict(col));
        }
        let idx = tables.len();
        table_index.insert(name_part.to_string(), idx);
        let id = format!("node:table-{idx}");
        tables.push(ErTableDef {
            id,
            name: name_part.to_string(),
            node: TreeNode {
                no: table_node.no,
                col: table_node.col,
                level: table_node.level,
                raw: table_node.raw.clone(),
                label: match position {
                    Some(pos) if !pos.is_empty() => format!("{name_part} | {pos}"),
                    _ => name_part.to_string(),
                },
                attrs: table_node.attrs.clone(),
                children: Vec::new(),
            },
            columns,
        });
    }
    let mut relations: Vec<ErRelationDef> = Vec::new();
    for relation_node in &relations_section.children {
        if let Some(child) = relation_node.children.first() {
            return Err(parse_error(
                child.no,
                child.col,
                format!(
                    "unexpected nested content under ER relation '{}'",
                    relation_node.label
                ),
            ));
        }
        let tokens: Vec<&str> = relation_node.label.split_whitespace().collect();
        if tokens.len() != 3 || !matches!(tokens[1], "-" | "<" | ">" | "=") {
            return Err(parse_error(
                relation_node.no,
                relation_node.col,
                format!(
                    "ER relation must be '<left> <op> <right>' with op one of -, <, >, =; got '{}'",
                    relation_node.label
                ),
            ));
        }
        let left = tokens[0];
        let operator = tokens[1];
        let right = tokens[2];
        if !table_index.contains_key(left) {
            return Err(parse_error(
                relation_node.no,
                relation_node.col,
                format!("ER relation references unknown table '{left}'"),
            ));
        }
        if !table_index.contains_key(right) {
            return Err(parse_error(
                relation_node.no,
                relation_node.col,
                format!("ER relation references unknown table '{right}'"),
            ));
        }
        let (relation, left_cardinality, right_cardinality) = match operator {
            "<" => ("one_to_many", "1", "*"),
            ">" => ("many_to_one", "*", "1"),
            "-" => ("one_to_one", "1", "1"),
            _ => ("many_to_many", "*", "*"),
        };
        relations.push(ErRelationDef {
            left: left.to_string(),
            right: right.to_string(),
            relation,
            operator: operator.to_string(),
            left_cardinality,
            right_cardinality,
            node: relation_node.clone(),
        });
    }

    for (section, section_id) in [
        (relations_section, "cluster:er-relations"),
        (tables_section, "cluster:er-tables"),
    ] {
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-er-section"));
        body.insert("textusm_kind".to_string(), Attr::str("er"));
        body.insert(
            "section".to_string(),
            Attr::str(section.label.trim().to_ascii_lowercase()),
        );
        body.insert("line".to_string(), Attr::int(section.no as i64));
        body.insert("raw".to_string(), Attr::str(section.raw.clone()));
        let mut op = Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr("id", Attr::str(section_id))
            .with_attr("label", Attr::str(section.label.clone()))
            .with_attr("cluster_kind", Attr::str("er-section"))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(section.no, section.col));
        op.span = op_span(section.no, section.col);
        builder.emit(op, "diagram.cluster");
    }
    let mut table_ssa: BTreeMap<String, ValueId> = BTreeMap::new();
    for table in &tables {
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-er-table"));
        body.insert("textusm_kind".to_string(), Attr::str("er"));
        body.insert("name".to_string(), Attr::str(table.name.clone()));
        body.insert("columns".to_string(), Attr::Array(table.columns.clone()));
        body.insert("line".to_string(), Attr::int(table.node.no as i64));
        body.insert("raw".to_string(), Attr::str(table.node.raw.clone()));
        if let Some(attrs) = &table.node.attrs {
            body.insert("textusm_attributes".to_string(), attrs.clone());
        }
        let mut op = Operation::new("diagram.node")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr("id", Attr::str(table.id.clone()))
            .with_attr("parent_id", Attr::str("cluster:er-tables"))
            .with_attr("label", Attr::str(table.name.clone()))
            .with_attr("element_kind", Attr::str("entity"))
            .with_attr("shape", Attr::str("table"))
            .with_attr(
                "entity",
                Attr::dict([
                    ("name", Attr::str(table.name.clone())),
                    ("fields", Attr::Array(table.columns.clone())),
                ]),
            )
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(table.node.no, table.node.col));
        op.span = op_span(table.node.no, table.node.col);
        let ssa = builder.emit(op, "diagram.node");
        table_ssa.insert(table.name.clone(), ssa);
    }
    for (index, relation) in relations.iter().enumerate() {
        let Some(&tail) = table_ssa.get(&relation.left) else {
            return Err(FrontendError::new(
                FRONTEND_ID,
                format!("internal error: missing ER table '{}'", relation.left),
            ));
        };
        let Some(&head) = table_ssa.get(&relation.right) else {
            return Err(FrontendError::new(
                FRONTEND_ID,
                format!("internal error: missing ER table '{}'", relation.right),
            ));
        };
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-er-relation"));
        body.insert("textusm_kind".to_string(), Attr::str("er"));
        body.insert("relation".to_string(), Attr::str(relation.relation));
        body.insert("operator".to_string(), Attr::str(relation.operator.clone()));
        body.insert(
            "left_cardinality".to_string(),
            Attr::str(relation.left_cardinality),
        );
        body.insert(
            "right_cardinality".to_string(),
            Attr::str(relation.right_cardinality),
        );
        body.insert("line".to_string(), Attr::int(relation.node.no as i64));
        body.insert("raw".to_string(), Attr::str(relation.node.raw.clone()));
        let mut op = Operation::new("diagram.edge")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_operand(tail, Type::new("diagram.node"))
            .with_operand(head, Type::new("diagram.node"))
            .with_attr("id", Attr::str(format!("edge:{index}")))
            .with_attr("edge_kind", Attr::str("relation"))
            .with_attr("relation_kind", Attr::str(relation.relation))
            .with_attr("source_multiplicity", Attr::str(relation.left_cardinality))
            .with_attr("target_multiplicity", Attr::str(relation.right_cardinality))
            .with_attr("body", Attr::Dict(body))
            .with_attr(
                "provenance",
                provenance(relation.node.no, relation.node.col),
            );
        op.span = op_span(relation.node.no, relation.node.col);
        builder.emit(op, "diagram.edge");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Sequence Diagram kind
// ---------------------------------------------------------------------------

struct SeqParticipant {
    name: String,
    node: TreeNode,
}

#[derive(Clone)]
struct SeqFragmentDef {
    index: usize,
    kind: String,
    guards: Vec<String>,
    branches: Vec<String>,
    parent: Option<usize>,
    node: TreeNode,
}

struct SeqMessageDef {
    from: Option<String>,
    to: Option<String>,
    arrow: String,
    sequence_kind: &'static str,
    reply: bool,
    label: Option<String>,
    fragment: Option<usize>,
    node: TreeNode,
    label_node: Option<TreeNode>,
}

fn sequence_arrow(op: &str) -> Option<(&'static str, bool, bool)> {
    match op {
        "->" => Some(("sync", false, false)),
        "->>" => Some(("async", false, false)),
        "-->" => Some(("reply", true, false)),
        "->o" => Some(("lost", false, false)),
        "o->" => Some(("found", false, false)),
        "<-" => Some(("sync", false, true)),
        "<--" => Some(("reply", true, true)),
        "<<-" => Some(("async", false, true)),
        "o<-" => Some(("lost", false, true)),
        "<-o" => Some(("found", false, true)),
        _ => None,
    }
}

fn parse_sequence_message(
    node: &TreeNode,
    participants: &BTreeSet<String>,
) -> Result<SeqMessageDef, FrontendError> {
    let tokens: Vec<&str> = node.label.split_whitespace().collect();
    let (from, to, arrow, sequence_kind, reply) = if tokens.len() == 2 && tokens[0] == "o->" {
        (
            None,
            Some(tokens[1].to_string()),
            "o->".to_string(),
            "found",
            false,
        )
    } else if tokens.len() == 2 && tokens[1] == "->o" {
        (
            Some(tokens[0].to_string()),
            None,
            "->o".to_string(),
            "lost",
            false,
        )
    } else if tokens.len() == 3
        && let Some((kind, is_reply, reverse)) = sequence_arrow(tokens[1])
    {
        let (from, to) = if reverse {
            (tokens[2].to_string(), tokens[0].to_string())
        } else {
            (tokens[0].to_string(), tokens[2].to_string())
        };
        (Some(from), Some(to), tokens[1].to_string(), kind, is_reply)
    } else if tokens.len() >= 2
        && tokens
            .iter()
            .any(|token| token.contains('-') || token.contains('>') || token.contains('<'))
    {
        return Err(parse_error(
            node.no,
            node.col,
            format!("unrecognized sequence message '{}'", node.label),
        ));
    } else {
        return Err(parse_error(
            node.no,
            node.col,
            format!("invalid sequence statement '{}'", node.label),
        ));
    };
    if let Some(name) = &from
        && !participants.contains(name)
    {
        return Err(parse_error(
            node.no,
            node.col,
            format!("sequence message references unknown participant '{name}'"),
        ));
    }
    if let Some(name) = &to
        && !participants.contains(name)
    {
        return Err(parse_error(
            node.no,
            node.col,
            format!("sequence message references unknown participant '{name}'"),
        ));
    }
    if node.children.len() > 1 {
        let extra = &node.children[1];
        return Err(parse_error(
            extra.no,
            extra.col,
            "sequence message accepts at most one label line",
        ));
    }
    let label_node = node.children.first().cloned();
    let label = if let Some(label_node) = &label_node {
        if let Some(child) = label_node.children.first() {
            return Err(parse_error(
                child.no,
                child.col,
                format!(
                    "unexpected nested content under sequence message label '{}'",
                    label_node.label
                ),
            ));
        }
        Some(label_node.label.clone())
    } else {
        None
    };
    Ok(SeqMessageDef {
        from,
        to,
        arrow,
        sequence_kind,
        reply,
        label,
        fragment: None,
        node: TreeNode {
            no: node.no,
            col: node.col,
            level: node.level,
            raw: node.raw.clone(),
            label: node.label.clone(),
            attrs: node.attrs.clone(),
            children: Vec::new(),
        },
        label_node,
    })
}

fn parse_sequence_statement(
    node: &TreeNode,
    parent_fragment: Option<usize>,
    participants: &BTreeSet<String>,
    fragments: &mut Vec<SeqFragmentDef>,
    messages: &mut Vec<SeqMessageDef>,
) -> Result<(), FrontendError> {
    let keyword = node.label.trim().to_ascii_lowercase();
    if is_fragment_keyword(&keyword) {
        let is_branch_kind = keyword == "par" || keyword == "alt";
        if node.children.is_empty() {
            return Err(parse_error(
                node.no,
                node.col,
                format!("unclosed sequence fragment '{keyword}': no branches or messages"),
            ));
        }
        let idx = fragments.len();
        let start_messages = messages.len();
        if is_branch_kind {
            let mut guards = Vec::new();
            let mut branches = Vec::new();
            for branch in &node.children {
                guards.push(branch.label.clone());
                branches.push(branch.label.clone());
            }
            let def = SeqFragmentDef {
                index: idx,
                kind: keyword.clone(),
                guards,
                branches,
                parent: parent_fragment,
                node: node.clone(),
            };
            fragments.push(def);
            for branch in &node.children {
                if keyword == "par" && branch.children.is_empty() {
                    return Err(parse_error(
                        branch.no,
                        branch.col,
                        format!(
                            "unclosed sequence fragment 'par' branch '{}': no nested messages",
                            branch.label
                        ),
                    ));
                }
                for child in &branch.children {
                    parse_sequence_statement(child, Some(idx), participants, fragments, messages)?;
                }
            }
        } else {
            let guard = &node.children[0];
            if node.children.len() > 1 {
                let extra = &node.children[1];
                return Err(parse_error(
                    extra.no,
                    extra.col,
                    format!(
                        "unexpected sibling under sequence fragment '{keyword}': nest messages under its guard line"
                    ),
                ));
            }
            let def = SeqFragmentDef {
                index: idx,
                kind: keyword.clone(),
                guards: vec![guard.label.clone()],
                branches: vec![guard.label.clone()],
                parent: parent_fragment,
                node: node.clone(),
            };
            fragments.push(def);
            if guard.children.is_empty() {
                return Err(parse_error(
                    node.no,
                    node.col,
                    format!("unclosed sequence fragment '{keyword}': no nested messages"),
                ));
            }
            for child in &guard.children {
                parse_sequence_statement(child, Some(idx), participants, fragments, messages)?;
            }
        }
        if messages.len() == start_messages {
            return Err(parse_error(
                node.no,
                node.col,
                format!("unclosed sequence fragment '{keyword}': no nested messages"),
            ));
        }
        return Ok(());
    }
    let mut message = parse_sequence_message(node, participants)?;
    message.fragment = parent_fragment;
    messages.push(message);
    Ok(())
}

fn emit_sequence(
    builder: &mut ModuleBuilder,
    parsed: &ParsedDocument,
    origin_line: u32,
    origin_col: u32,
) -> Result<(), FrontendError> {
    let mut participant_blocks = parsed
        .roots
        .iter()
        .filter(|root| root.label.trim().eq_ignore_ascii_case("participant"));
    let Some(participant_block) = participant_blocks.next() else {
        return Err(parse_error(
            origin_line,
            origin_col,
            "sequence diagram requires a 'participant' block",
        ));
    };
    if let Some(second) = participant_blocks.next() {
        return Err(parse_error(
            second.no,
            second.col,
            "duplicate sequence 'participant' block",
        ));
    }
    if participant_block.children.is_empty() {
        return Err(parse_error(
            participant_block.no,
            participant_block.col,
            "participant block must declare at least one participant",
        ));
    }
    let mut participants = Vec::new();
    let mut participant_names = BTreeSet::new();
    for child in &participant_block.children {
        if let Some(nested) = child.children.first() {
            return Err(parse_error(
                nested.no,
                nested.col,
                format!(
                    "unexpected nested content under participant '{}'",
                    child.label
                ),
            ));
        }
        if !participant_names.insert(child.label.clone()) {
            return Err(parse_error(
                child.no,
                child.col,
                format!("duplicate participant '{}'", child.label),
            ));
        }
        participants.push(SeqParticipant {
            name: child.label.clone(),
            node: child.clone(),
        });
    }
    let mut fragments: Vec<SeqFragmentDef> = Vec::new();
    let mut messages: Vec<SeqMessageDef> = Vec::new();
    for root in &parsed.roots {
        if std::ptr::eq(root, participant_block) {
            continue;
        }
        if root.label.trim().eq_ignore_ascii_case("participant") {
            continue;
        }
        parse_sequence_statement(
            root,
            None,
            &participant_names,
            &mut fragments,
            &mut messages,
        )?;
    }
    if messages.is_empty() {
        return Err(parse_error(
            participant_block.no,
            participant_block.col,
            "sequence diagram must contain at least one message",
        ));
    }
    let mut pbody = BTreeMap::new();
    pbody.insert(
        "kind".to_string(),
        Attr::str("textusm-sequence-participants"),
    );
    pbody.insert("textusm_kind".to_string(), Attr::str("sequence"));
    pbody.insert("count".to_string(), Attr::int(participants.len() as i64));
    pbody.insert("line".to_string(), Attr::int(participant_block.no as i64));
    pbody.insert("raw".to_string(), Attr::str(participant_block.raw.clone()));
    let mut pop = Operation::new("diagram.cluster")
        .with_attr("page_id", Attr::str(PAGE_ID))
        .with_attr("id", Attr::str("cluster:participants"))
        .with_attr("label", Attr::str("participant"))
        .with_attr("cluster_kind", Attr::str("sequence-participants"))
        .with_attr("body", Attr::Dict(pbody))
        .with_attr(
            "provenance",
            provenance(participant_block.no, participant_block.col),
        );
    pop.span = op_span(participant_block.no, participant_block.col);
    builder.emit(pop, "diagram.cluster");
    for fragment in &fragments {
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-sequence-fragment"));
        body.insert("textusm_kind".to_string(), Attr::str("sequence"));
        body.insert(
            "fragment_kind".to_string(),
            Attr::str(fragment.kind.clone()),
        );
        body.insert(
            "branches".to_string(),
            Attr::Array(
                fragment
                    .branches
                    .iter()
                    .map(|b| Attr::str(b.clone()))
                    .collect(),
            ),
        );
        body.insert("line".to_string(), Attr::int(fragment.node.no as i64));
        body.insert("raw".to_string(), Attr::str(fragment.node.raw.clone()));
        let label = if fragment.guards.len() == 1 && !fragment.guards[0].is_empty() {
            format!("{}: {}", fragment.kind, fragment.guards[0])
        } else {
            fragment.kind.clone()
        };
        let mut fragment_attr = BTreeMap::new();
        fragment_attr.insert("kind".to_string(), Attr::str(fragment.kind.clone()));
        fragment_attr.insert(
            "guards".to_string(),
            Attr::Array(
                fragment
                    .guards
                    .iter()
                    .map(|g| Attr::str(g.clone()))
                    .collect(),
            ),
        );
        fragment_attr.insert(
            "operands".to_string(),
            Attr::int(fragment.branches.len() as i64),
        );
        let mut op = Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr(
                "id",
                Attr::str(format!("cluster:fragment-{}", fragment.index)),
            )
            .with_attr("label", Attr::str(label))
            .with_attr("cluster_kind", Attr::str("combined_fragment"))
            .with_attr("fragment", Attr::Dict(fragment_attr))
            .with_attr("body", Attr::Dict(body))
            .with_attr(
                "provenance",
                provenance(fragment.node.no, fragment.node.col),
            );
        if let Some(parent) = fragment.parent {
            op = op.with_attr("parent_id", Attr::str(format!("cluster:fragment-{parent}")));
        }
        op.span = op_span(fragment.node.no, fragment.node.col);
        builder.emit(op, "diagram.cluster");
    }
    let mut participant_ssa: BTreeMap<String, (String, ValueId)> = BTreeMap::new();
    for (index, participant) in participants.iter().enumerate() {
        let id = format!("node:participant-{index}");
        let mut body = BTreeMap::new();
        body.insert(
            "kind".to_string(),
            Attr::str("textusm-sequence-participant"),
        );
        body.insert("textusm_kind".to_string(), Attr::str("sequence"));
        body.insert("role".to_string(), Attr::str("participant"));
        body.insert("order".to_string(), Attr::int(index as i64));
        body.insert("line".to_string(), Attr::int(participant.node.no as i64));
        body.insert("raw".to_string(), Attr::str(participant.node.raw.clone()));
        if let Some(attrs) = &participant.node.attrs {
            body.insert("textusm_attributes".to_string(), attrs.clone());
        }
        let mut op = Operation::new("diagram.node")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("parent_id", Attr::str("cluster:participants"))
            .with_attr("label", Attr::str(participant.name.clone()))
            .with_attr("element_kind", Attr::str("lifeline"))
            .with_attr(
                "sequence",
                Attr::dict([
                    ("kind", Attr::str("participant")),
                    ("participant", Attr::str("lifeline")),
                ]),
            )
            .with_attr("body", Attr::Dict(body))
            .with_attr(
                "provenance",
                provenance(participant.node.no, participant.node.col),
            );
        op.span = op_span(participant.node.no, participant.node.col);
        let ssa = builder.emit(op, "diagram.node");
        participant_ssa.insert(participant.name.clone(), (id, ssa));
    }
    let external_message = messages
        .iter()
        .find(|message| message.from.is_none() || message.to.is_none());
    let external = if let Some(message) = external_message {
        let id = "node:external".to_string();
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-sequence-external"));
        body.insert("textusm_kind".to_string(), Attr::str("sequence"));
        body.insert("role".to_string(), Attr::str("external"));
        body.insert("line".to_string(), Attr::int(message.node.no as i64));
        body.insert("raw".to_string(), Attr::str(message.node.raw.clone()));
        let mut op = Operation::new("diagram.node")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("label", Attr::str("external"))
            .with_attr("element_kind", Attr::str("lifeline"))
            .with_attr(
                "sequence",
                Attr::dict([
                    ("kind", Attr::str("participant")),
                    ("participant", Attr::str("lifeline")),
                ]),
            )
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(message.node.no, message.node.col));
        op.span = op_span(message.node.no, message.node.col);
        let ssa = builder.emit(op, "diagram.node");
        Some((id, ssa))
    } else {
        None
    };
    for (index, message) in messages.iter().enumerate() {
        let from = match &message.from {
            Some(name) => participant_ssa.get(name).cloned(),
            None => external.clone(),
        };
        let to = match &message.to {
            Some(name) => participant_ssa.get(name).cloned(),
            None => external.clone(),
        };
        let (Some((_, tail)), Some((_, head))) = (from, to) else {
            return Err(FrontendError::new(
                FRONTEND_ID,
                "internal error: sequence message endpoint is missing",
            ));
        };
        let mut body = BTreeMap::new();
        body.insert("kind".to_string(), Attr::str("textusm-sequence-message"));
        body.insert("textusm_kind".to_string(), Attr::str("sequence"));
        body.insert("arrow".to_string(), Attr::str(message.arrow.clone()));
        body.insert(
            "sequence_kind".to_string(),
            Attr::str(message.sequence_kind),
        );
        body.insert("number".to_string(), Attr::int((index + 1) as i64));
        body.insert("line".to_string(), Attr::int(message.node.no as i64));
        body.insert("raw".to_string(), Attr::str(message.node.raw.clone()));
        if let Some(fragment) = message.fragment {
            body.insert(
                "fragment_id".to_string(),
                Attr::str(format!("cluster:fragment-{fragment}")),
            );
        }
        if let Some(label_node) = &message.label_node {
            body.insert("label_line".to_string(), Attr::int(label_node.no as i64));
        }
        if let Some(attrs) = &message.node.attrs {
            body.insert("textusm_attributes".to_string(), attrs.clone());
        }
        let mut sequence = BTreeMap::new();
        sequence.insert("kind".to_string(), Attr::str(message.sequence_kind));
        sequence.insert("arrow".to_string(), Attr::str(message.arrow.clone()));
        sequence.insert("number".to_string(), Attr::int((index + 1) as i64));
        sequence.insert("reply".to_string(), Attr::bool(message.reply));
        let mut op = Operation::new("diagram.edge")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_operand(tail, Type::new("diagram.node"))
            .with_operand(head, Type::new("diagram.node"))
            .with_attr("id", Attr::str(format!("edge:{index}")))
            .with_attr("edge_kind", Attr::str("message"))
            .with_attr("relation_kind", Attr::str("message"))
            .with_attr("sequence", Attr::Dict(sequence))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(message.node.no, message.node.col));
        if let Some(fragment) = message.fragment {
            op = op.with_attr(
                "fragment_id",
                Attr::str(format!("cluster:fragment-{fragment}")),
            );
        }
        if let Some(label) = &message.label {
            op = op.with_attr("label", Attr::str(label.clone()));
        }
        op.span = op_span(message.node.no, message.node.col);
        builder.emit(op, "diagram.edge");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Shared DrawIR/SceneIR materialization and SVG preview
// ---------------------------------------------------------------------------

struct PreviewNode {
    id: String,
    label: String,
}

struct PreviewEdge {
    from: String,
    to: String,
}

struct PreviewTable {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
}

fn attr_str_value(attr: Option<&Attr>) -> Option<&str> {
    match attr {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn attr_string_array(attr: Option<&Attr>) -> Vec<String> {
    match attr {
        Some(Attr::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                Attr::Str(text) => Some(text.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn collect_preview_ops(
    ops: &[Operation],
    nodes: &mut Vec<PreviewNode>,
    edges: &mut Vec<PreviewEdge>,
    tables: &mut Vec<PreviewTable>,
    ids: &std::collections::BTreeMap<u32, String>,
) {
    for op in ops {
        match op.name.as_str() {
            "diagram.node" => {
                if let Some(id) = attr_str_value(op.attrs.get("id")) {
                    let label = attr_str_value(op.attrs.get("label"))
                        .unwrap_or(id)
                        .to_string();
                    nodes.push(PreviewNode {
                        id: id.to_string(),
                        label,
                    });
                }
            }
            "diagram.edge" => {
                if let (Some(from), Some(to)) = (
                    drawing_ir::semantics::edge_endpoint_id(op, 0, ids),
                    drawing_ir::semantics::edge_endpoint_id(op, 1, ids),
                ) {
                    edges.push(PreviewEdge {
                        from: from.to_string(),
                        to: to.to_string(),
                    });
                }
            }
            "diagram.table" => {
                if let Some(Attr::Dict(table)) = op.attrs.get("table") {
                    let columns = attr_string_array(table.get("columns"));
                    let rows = match table.get("rows") {
                        Some(Attr::Array(items)) => items
                            .iter()
                            .map(|row| match row {
                                Attr::Array(cells) => cells
                                    .iter()
                                    .filter_map(|cell| match cell {
                                        Attr::Str(text) => Some(text.clone()),
                                        _ => None,
                                    })
                                    .collect(),
                                Attr::Str(text) => vec![text.clone()],
                                _ => Vec::new(),
                            })
                            .collect(),
                        _ => Vec::new(),
                    };
                    tables.push(PreviewTable { columns, rows });
                }
            }
            _ => {}
        }
        for region in &op.regions {
            collect_preview_ops(&region.ops, nodes, edges, tables, ids);
        }
    }
}

fn format_num(value: f64) -> String {
    if (value - value.round()).abs() < 1e-9 {
        format!("{:.0}", value.round())
    } else {
        format!("{value}")
    }
}

fn preview_geom(id: &str, x: f64, y: f64, width: f64, height: f64) -> Operation {
    Operation::new("draw.shape")
        .with_attr("id", Attr::str(id))
        .with_attr(
            "geometry",
            dict_from([
                ("shape", Attr::str("rect")),
                ("x", Attr::float(x)),
                ("y", Attr::float(y)),
                ("width", Attr::float(width)),
                ("height", Attr::float(height)),
            ]),
        )
        .with_attr(
            "fill",
            dict_from([
                ("kind", Attr::str("solid")),
                ("color", Attr::str("#ffffff")),
            ]),
        )
        .with_attr(
            "stroke",
            dict_from([("color", Attr::str("#333333")), ("width", Attr::float(1.0))]),
        )
}

fn preview_text(id: &str, x: f64, y: f64, label: &str) -> Operation {
    Operation::new("draw.text")
        .with_attr("id", Attr::str(id))
        .with_attr(
            "text_layout",
            dict_from([
                (
                    "lines",
                    Attr::Array(
                        label
                            .lines()
                            .map(|line| Attr::dict([("text", Attr::str(line.to_string()))]))
                            .collect::<Vec<_>>(),
                    ),
                ),
                ("x", Attr::float(x)),
                ("y", Attr::float(y)),
                ("size", Attr::float(12.0)),
                ("anchor", Attr::str("middle")),
                ("color", Attr::str("#111111")),
            ]),
        )
}

fn preview_connector(id: &str, x1: f64, y1: f64, x2: f64, y2: f64) -> Operation {
    Operation::new("draw.connector")
        .with_attr("id", Attr::str(id))
        .with_attr(
            "source_anchor",
            dict_from([("x", Attr::float(x1)), ("y", Attr::float(y1))]),
        )
        .with_attr(
            "target_anchor",
            dict_from([("x", Attr::float(x2)), ("y", Attr::float(y2))]),
        )
        .with_attr(
            "stroke",
            dict_from([("color", Attr::str("#333333")), ("width", Attr::float(1.0))]),
        )
}

fn push_draw(children: &mut Vec<Operation>, next: &mut ValueId, mut op: Operation, ty: &str) {
    let id = *next;
    *next += 1;
    op.results.push((id, Type::new(ty)));
    children.push(op);
}

fn build_scene_module(module: &Module) -> Result<Module, FrontendError> {
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut tables = Vec::new();
    let mut ids = std::collections::BTreeMap::new();
    drawing_ir::semantics::collect_value_ids(&module.ops, &mut ids);
    collect_preview_ops(&module.ops, &mut nodes, &mut edges, &mut tables, &ids);
    let label_metrics = MemoizedMetrics::new(GraphvizTextMetrics);
    let label_font = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, false, false)
        .expect("textusm preview label font spec is valid");
    let mut children = Vec::new();
    let mut next: ValueId = 0;
    let (width, height) = if !nodes.is_empty() {
        let n = nodes.len();
        let cols = if n <= 4 {
            n
        } else {
            (n as f64).sqrt().ceil() as usize
        };
        let rows = n.div_ceil(cols.max(1));
        let margin = 24.0;
        let node_lines: Vec<Vec<String>> = nodes
            .iter()
            .map(|node| node.label.lines().map(str::to_string).collect())
            .collect();
        let extents: Vec<LabelExtent> = node_lines
            .iter()
            .map(|lines| measure_label_lines(&label_metrics, &label_font, lines))
            .collect();
        let max_label_w = extents
            .iter()
            .fold(0.0f64, |acc, extent| acc.max(extent.width));
        let max_label_h = extents
            .iter()
            .fold(0.0f64, |acc, extent| acc.max(extent.height));
        let node_w = (max_label_w + 24.0).max(140.0);
        let node_h = (max_label_h + 16.0).max(48.0);
        let gap_x = 50.0;
        let gap_y = 50.0;
        let width = (margin * 2.0 + cols as f64 * node_w + cols.saturating_sub(1) as f64 * gap_x)
            .max(640.0);
        let height = (margin * 2.0 + rows as f64 * node_h + rows.saturating_sub(1) as f64 * gap_y)
            .max(480.0);
        let mut positions: Vec<(f64, f64)> = Vec::with_capacity(n);
        for index in 0..n {
            let col = index % cols.max(1);
            let row = index / cols.max(1);
            positions.push((
                margin + col as f64 * (node_w + gap_x),
                margin + row as f64 * (node_h + gap_y),
            ));
        }
        for (index, (node, (x, y))) in nodes.iter().zip(positions.iter()).enumerate() {
            let shape = preview_geom(&format!("preview-shape-{index}"), *x, *y, node_w, node_h);
            push_draw(&mut children, &mut next, shape, "draw.shape");
            let extent = extents[index];
            let text = preview_text(
                &format!("preview-text-{index}"),
                *x + node_w / 2.0,
                *y + (node_h - extent.height) / 2.0 + extent.ascent,
                &node.label,
            );
            push_draw(&mut children, &mut next, text, "draw.text");
        }
        for (edge_index, edge) in edges.iter().enumerate() {
            let from_idx = nodes.iter().position(|node| node.id == edge.from);
            let to_idx = nodes.iter().position(|node| node.id == edge.to);
            if let (Some(fi), Some(ti)) = (from_idx, to_idx)
                && let (Some((fx, fy)), Some((tx, ty))) = (positions.get(fi), positions.get(ti))
            {
                let (x1, y1) = (fx + node_w / 2.0, fy + node_h / 2.0);
                let (x2, y2) = (tx + node_w / 2.0, ty + node_h / 2.0);
                let (x2, y2) = if fi == ti { (x2, y2 - 4.0) } else { (x2, y2) };
                let conn = preview_connector(&format!("preview-edge-{edge_index}"), x1, y1, x2, y2);
                push_draw(&mut children, &mut next, conn, "draw.connector");
            }
        }
        (width, height)
    } else if !tables.is_empty() {
        let table = &tables[0];
        let (columns, rows) = if table.columns.is_empty() {
            match table.rows.split_first() {
                Some((first, rest)) => (first.clone(), rest.to_vec()),
                None => (Vec::new(), Vec::new()),
            }
        } else {
            (table.columns.clone(), table.rows.clone())
        };
        if columns.is_empty() && rows.is_empty() {
            return Err(FrontendError::new(
                FRONTEND_ID,
                "preview SVG table has no cells",
            ));
        }
        let body_rows = rows.len();
        let total_rows = if columns.is_empty() {
            body_rows
        } else {
            1 + body_rows
        };
        let num_cols = rows
            .iter()
            .map(Vec::len)
            .chain(std::iter::once(columns.len()))
            .max()
            .unwrap_or(1)
            .max(1);
        let margin = 24.0;
        let cells_for = |row_index: usize| -> &[String] {
            if columns.is_empty() {
                rows.get(row_index).map(Vec::as_slice).unwrap_or(&[])
            } else if row_index == 0 {
                &columns
            } else {
                rows.get(row_index - 1).map(Vec::as_slice).unwrap_or(&[])
            }
        };
        let mut extents: Vec<LabelExtent> = Vec::with_capacity(total_rows * num_cols);
        let mut max_cell_w = 0.0f64;
        let mut max_cell_h = 0.0f64;
        for row_index in 0..total_rows {
            let cells = cells_for(row_index);
            for col_index in 0..num_cols {
                let label = cells.get(col_index).map(String::as_str).unwrap_or("");
                let extent = measure_label_lines(&label_metrics, &label_font, &[label.to_string()]);
                max_cell_w = max_cell_w.max(extent.width);
                max_cell_h = max_cell_h.max(extent.height);
                extents.push(extent);
            }
        }
        let cell_w = (max_cell_w + 24.0).max(140.0);
        let cell_h = (max_cell_h + 16.0).max(40.0);
        let width = (margin * 2.0 + num_cols as f64 * cell_w).max(640.0);
        let height = (margin * 2.0 + total_rows as f64 * cell_h).max(480.0);
        for row_index in 0..total_rows {
            let cells = cells_for(row_index);
            for col_index in 0..num_cols {
                let x = margin + col_index as f64 * cell_w;
                let y = margin + row_index as f64 * cell_h;
                let shape = preview_geom(
                    &format!("preview-cell-shape-{row_index}-{col_index}"),
                    x,
                    y,
                    cell_w,
                    cell_h,
                );
                push_draw(&mut children, &mut next, shape, "draw.shape");
                let label = cells.get(col_index).map(String::as_str).unwrap_or("");
                if !label.is_empty() {
                    let extent = extents[row_index * num_cols + col_index];
                    let text = preview_text(
                        &format!("preview-cell-text-{row_index}-{col_index}"),
                        x + cell_w / 2.0,
                        y + (cell_h - extent.height) / 2.0 + extent.ascent,
                        label,
                    );
                    push_draw(&mut children, &mut next, text, "draw.text");
                }
            }
        }
        (width, height)
    } else {
        return Err(FrontendError::new(
            FRONTEND_ID,
            "preview SVG requires at least one diagram node or table",
        ));
    };
    let mut scene = Operation::new("draw.scene")
        .with_attr("id", Attr::str("textusm-preview"))
        .with_attr(
            "canvas",
            dict_from([
                ("width", Attr::float(width)),
                ("height", Attr::float(height)),
                ("unit", Attr::str("px")),
                (
                    "viewBox",
                    Attr::str(format!("0 0 {} {}", format_num(width), format_num(height))),
                ),
            ]),
        )
        .with_region(children);
    scene.results.push((next, Type::new("draw.scene")));
    Ok(Module::new(vec![scene]))
}

/// Materialize a parsed TextUSM module into a deterministic DrawIR/SceneIR
/// module (grid geometry for nodes/edges or a cell grid for tables).
pub fn materialize_draw_module(module: &Module) -> Result<Module, FrontendError> {
    let scene = build_scene_module(module)?;
    if let Err(errors) = verify_module(&scene) {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(FrontendError::new(
            FRONTEND_ID,
            format!("materialized DrawIR scene failed verification: {details}"),
        ));
    }
    Ok(scene)
}

/// Render a parsed TextUSM module to SVG through the shared DrawIR renderer.
pub fn render_preview_svg(module: &Module) -> Result<String, FrontendError> {
    let scene = materialize_draw_module(module)?;
    render_svg_str(&scene)
        .map_err(|err| FrontendError::new(FRONTEND_ID, format!("shared SVG preview failed: {err}")))
}

/// Alias for render_preview_svg matching the shared diagram module helper.
pub fn render_diagram_module_svg(module: &Module) -> Result<String, FrontendError> {
    render_preview_svg(module)
}

#[cfg(test)]
mod label_metrics_tests {
    use super::*;

    #[test]
    fn preview_labels_measure_and_reuse_the_shared_memo() {
        let metrics = MemoizedMetrics::new(GraphvizTextMetrics);
        let font = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, false, false).expect("valid font");
        let short = vec!["ab".to_string()];
        let long = vec!["a much longer preview label".to_string()];
        let short_extent = measure_label_lines(&metrics, &font, &short);
        let long_extent = measure_label_lines(&metrics, &font, &long);
        assert!(long_extent.width > short_extent.width);
        let big = FontSpec::new(DEFAULT_FONT_FAMILY, 18.0, false, false).expect("valid font");
        let big_extent = measure_label_lines(&metrics, &big, &short);
        assert_ne!(short_extent, big_extent);
        let bold = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, true, false).expect("valid font");
        let bold_extent = measure_label_lines(&metrics, &bold, &short);
        assert_ne!(short_extent, bold_extent);
        let misses_before = metrics.misses();
        let again = measure_label_lines(&metrics, &font, &short);
        assert_eq!(short_extent, again);
        assert_eq!(metrics.misses(), misses_before);
        assert!(metrics.hits() >= 1);
    }

    fn textusm_box_width(module: &Module) -> f64 {
        let scene = &module.ops[0];
        for op in &scene.regions[0].ops {
            if op.name != "draw.shape" {
                continue;
            }
            if let (Some(Attr::Str(id)), Some(Attr::Dict(geom))) =
                (op.attrs.get("id"), op.attrs.get("geometry"))
                && id.starts_with("preview-shape-")
                && let Some(Attr::Float(width)) = geom.get("width")
            {
                return *width;
            }
        }
        panic!("no preview box shape");
    }

    #[test]
    fn materializer_sizes_boxes_from_measured_labels() {
        let short_src = "Short";
        let long_src = "W".repeat(80);
        let short = build_scene_module(&parse_textusm_to_module(short_src).expect("short"))
            .expect("short scene");
        let long = build_scene_module(&parse_textusm_to_module(&long_src).expect("long"))
            .expect("long scene");
        let short_w = textusm_box_width(&short);
        let long_w = textusm_box_width(&long);
        assert!(long_w > short_w, "{long_w} <= {short_w}");
        assert!(long_w > 140.0, "long label box should grow: {long_w}");
    }
}
