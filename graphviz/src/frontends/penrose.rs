//! Penrose TextFrontend (id `penrose`) — G-T2I-07.
//!
//! Parses a single-source Penrose trio bundle into a verified Drawing IR
//! `penrose.*` module and lowers basic Penrose shapes/labels to shared
//! DrawIR + SVG.  Zero external dependencies, no filesystem/network access,
//! deterministic output for the same source and options, and all syntax
//! failures are returned as `FrontendError` with line/column spans.
//!
//! # Bundle format
//!
//! Penrose programs are three separate DSL files (Domain, Substance, Style).
//! This frontend accepts them concatenated with exact section header lines
//! (leading/trailing whitespace on the header line is ignored; names are
//! case-insensitive; section order is free; each section must appear once):
//!
//! ```text
//! --- domain ---
//! type Set
//! predicate Subset(Set s1, Set s2)
//! --- substance ---
//! Set A, B
//! Subset(B, A)
//! AutoLabel All
//! --- style ---
//! canvas { width = 800 height = 700 }
//! forall Set x {
//!   shape x.icon = Circle { }
//!   ensure contains(x.icon, x.text)
//!   encourage norm(x.text.center - x.icon.center) == 0
//! }
//! --- variation ---       (optional)
//! name = "MonsoonCaterpillar95943"
//! seed = 1
//! ```
//!
//! The `variation` section is optional and accepts `name = ...` (string or
//! bare identifier) and `seed = <i64>` lines.  The raw text of every section
//! is preserved verbatim: Domain/Substance raw text in
//! `provenance.raw_program`, Style raw text in both `program.raw` and
//! `provenance.raw_program`.  The schema's `penrose_domain_program` and
//! `penrose_substance_program` structs are closed, so constructors,
//! namespaces and signatures are additionally recorded in the open
//! `provenance` dictionary.
//!
//! # Encoded IR
//!
//! One verified module with deterministic operations:
//! `penrose.domain` -> `penrose.substance` -> `penrose.style` (body region
//! holds `penrose.style_rule` ops for every forall/where block) ->
//! `penrose.optimize` (accumulated `ensure` constraints / `encourage`
//! objectives) -> `penrose.render` (result `draw.scene`).  Domain program
//! arrays hold type/predicate/callable names (functions and constructors in
//! declaration order; provenance splits the kinds).  Substance program arrays
//! hold canonical declaration/call strings, `autolabel`, and resolved labels
//! in the optional `labels` attribute.  Style program holds `canvas`,
//! `selectors`, `shape_kinds`, raw text and open extension keys
//! (`namespaces`, `namespace_assignments`, `assignments`, `warnings`).
//! Every style rule's `selector` records its pattern, where clause, bindings
//! and predicate alias; its `block` records `ensure`, `encourage`, layer
//! strings, shape assignments (kind + parsed literal/expression properties)
//! and path assignments.
//!
//! Lexically valid but unimplemented constructs (for example Style `collect`)
//! are rejected with a structured error in strict mode (the default).  In
//! non-strict mode they are preserved in raw payloads with explicit entries
//! in `warnings` / `unsupported`.
//!
//! # Lowering / SVG bridge
//!
//! `lower_penrose_to_draw` projects the parsed `penrose.*` module onto a
//! verified DrawIR `draw.scene` module (`draw.shape` for Circle, Ellipse,
//! Rectangle, Polygon, Polyline, Line, Path; `draw.text` for Text/Equation
//! labels).  Shape targets are instantiated per declared object or per
//! substance predicate call matching a `where` rule; static/constant
//! expressions (canvas/const/num/color namespaces) are evaluated and
//! unresolved object coordinates are placed by the shared layout engine
//! (`diagram -> layout -> draw`).
//! `ensure`/`encourage` strings are recorded on the scene metadata (and in
//! the Penrose module style blocks + optimize op).
//!
//! **Limitations:** this is a deterministic IR/SVG bridge, not a port of the
//! Penrose type checker, renderer or energy optimizer (LBFGS).  There is no
//! real constraint solving, priority/stage optimization, glyph/LaTeX
//! rasterization or arbitrary style-expression evaluation; unsupported shape
//! kinds are skipped and listed in scene metadata.  The reference program is
//! github.com/penrose/penrose @ `d46d92b7b` (MIT license); example trios used
//! by tests are from `packages/examples/src/{set-theory-domain,graph-domain,`
//! `shape-spec}`.

use crate::common::text_metrics::{DEFAULT_FONT_FAMILY, GraphvizTextMetrics, measure_label_lines};
use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};
use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span, TextFrontend,
    Type, VerifiedModule,
};
use std::collections::{BTreeMap, BTreeSet};

/// Canonical frontend id.
pub const FRONTEND_ID: &str = "penrose";
/// Frontend aliases (fence/spelling variants).
pub const FRONTEND_ALIASES: &[&str] = &["pen", "penrose-dsl"];
/// Target Drawing IR dialect family.
pub const FRONTEND_DIALECT: &str = "penrose";

/// Penrose text -> Drawing IR frontend.
#[derive(Debug, Default, Clone, Copy)]
pub struct PenroseFrontend;

impl TextFrontend for PenroseFrontend {
    fn id(&self) -> &'static str {
        FRONTEND_ID
    }

    fn aliases(&self) -> &'static [&'static str] {
        FRONTEND_ALIASES
    }

    fn dialect(&self) -> &'static str {
        FRONTEND_DIALECT
    }

    fn parse(&self, source: &str, options: &FrontendOptions) -> Result<Module, FrontendError> {
        self.parse_verified(source, options)
            .map(VerifiedModule::into_module)
    }

    fn parse_verified(
        &self,
        source: &str,
        options: &FrontendOptions,
    ) -> Result<VerifiedModule<'static>, FrontendError> {
        parse_penrose_bundle_verified_with_options(source, options)
    }
}

/// Register the Penrose frontend in an existing registry (atomic).
pub fn register_penrose(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    registry.register(Box::new(PenroseFrontend))
}

/// Alias for `register_penrose` matching the other frontend naming style.
pub fn register_penrose_frontend(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    register_penrose(registry)
}

/// Fresh registry containing only the Penrose frontend.
pub fn penrose_registry() -> FrontendRegistry {
    let mut registry = FrontendRegistry::new();
    let _ = registry.register(Box::new(PenroseFrontend));
    registry
}

/// Parse a Penrose bundle with default (strict, deterministic) options.
pub fn parse_penrose_bundle_to_module(source: &str) -> Result<Module, FrontendError> {
    parse_penrose_bundle_to_module_with_options(source, &FrontendOptions::default())
}

/// Parse a Penrose bundle with explicit frontend options, returning the
/// verification proof token.
fn parse_penrose_bundle_verified_with_options(
    source: &str,
    options: &FrontendOptions,
) -> Result<VerifiedModule<'static>, FrontendError> {
    let bundle = parse_bundle(source)?;
    let domain = parse_domain(&bundle.domain, options)?;
    let substance = parse_substance(&bundle.substance, options)?;
    let style = parse_style(&bundle.style, options)?;
    let module = build_penrose_module(
        &bundle,
        &domain,
        &substance,
        &style,
        bundle.variation.as_ref(),
    );
    VerifiedModule::verify(module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("frontend produced invalid Drawing IR: {details}"),
        )
    })
}

/// Parse a Penrose bundle with explicit frontend options.
pub fn parse_penrose_bundle_to_module_with_options(
    source: &str,
    options: &FrontendOptions,
) -> Result<Module, FrontendError> {
    parse_penrose_bundle_verified_with_options(source, options).map(VerifiedModule::into_module)
}

/// Parse a bundle and immediately lower it to a verified DrawIR scene.
pub fn parse_penrose_to_draw_module(source: &str) -> Result<Module, FrontendError> {
    let module = parse_penrose_bundle_verified_with_options(source, &FrontendOptions::default())?;
    lower_penrose_to_draw_verified(&module).map(VerifiedModule::into_module)
}

fn verify_penrose_input(module: &Module) -> Result<VerifiedModule<'_>, FrontendError> {
    VerifiedModule::verify_ref(module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("cannot lower invalid Drawing IR: {details}"),
        )
    })
}

/// Lower a verified `penrose.*` module to a verified DrawIR `draw.scene`.
pub fn lower_penrose_to_draw(module: &Module) -> Result<Module, FrontendError> {
    let verified = verify_penrose_input(module)?;
    lower_penrose_to_draw_verified(&verified).map(VerifiedModule::into_module)
}

/// Lower an already verified `penrose.*` module to a verified DrawIR token.
pub fn lower_penrose_to_draw_verified(
    module: &VerifiedModule<'_>,
) -> Result<VerifiedModule<'static>, FrontendError> {
    lower_penrose_module(module)
}

/// Render a parsed Penrose module to SVG through the shared DrawIR backend.
pub fn render_penrose_module_svg(module: &Module) -> Result<String, FrontendError> {
    let verified = verify_penrose_input(module)?;
    render_penrose_module_svg_verified(&verified)
}

/// Verified-module render without repeating boundary verification.
pub fn render_penrose_module_svg_verified(
    module: &VerifiedModule<'_>,
) -> Result<String, FrontendError> {
    let draw = lower_penrose_to_draw_verified(module)?;
    drawing_ir::render_svg_str_verified(&draw)
        .map_err(|e| FrontendError::new(FRONTEND_ID, format!("shared SVG render failed: {e}")))
}

/// Convenience: parse a bundle and render it to SVG.
pub fn parse_and_render_penrose_svg(source: &str) -> Result<String, FrontendError> {
    let module = parse_penrose_bundle_verified_with_options(source, &FrontendOptions::default())?;
    render_penrose_module_svg_verified(&module)
}

// ---------------------------------------------------------------------------
// Errors and small helpers
// ---------------------------------------------------------------------------

fn err_at(msg: impl Into<String>, line: u32, col: u32) -> FrontendError {
    FrontendError::at(
        FRONTEND_ID,
        msg,
        Span {
            file: None,
            line,
            column: col,
        },
    )
}

fn tok_err(msg: impl Into<String>, tok: &Token) -> FrontendError {
    err_at(msg, tok.line, tok.col)
}

fn str_inner(raw: &str) -> String {
    let s = raw.strip_prefix('"').unwrap_or(raw);
    let s = s.strip_suffix('"').unwrap_or(s);
    s.to_string()
}

fn dict_attr(entries: impl IntoIterator<Item = (String, Attr)>) -> Attr {
    let mut map = BTreeMap::new();
    for (k, v) in entries {
        map.insert(k, v);
    }
    Attr::Dict(map)
}

fn dict_pairs(entries: &[(&str, Attr)]) -> Attr {
    let mut map = BTreeMap::new();
    for (k, v) in entries {
        map.insert((*k).to_string(), v.clone());
    }
    Attr::Dict(map)
}

fn opt_span(line: u32, col: u32) -> Option<Span> {
    Some(Span {
        file: None,
        line,
        column: col,
    })
}

fn op_attr_dict<'a>(op: &'a Operation, key: &str) -> Option<&'a BTreeMap<String, Attr>> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

fn map_str<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn map_array<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a [Attr]> {
    match map.get(key) {
        Some(Attr::Array(items)) => Some(items.as_slice()),
        _ => None,
    }
}

fn attr_f64(value: &Attr) -> Option<f64> {
    match value {
        Attr::Float(n) if n.is_finite() => Some(*n),
        Attr::Int(i) => Some(*i as f64),
        _ => None,
    }
}

fn string_array(items: &[Attr]) -> Vec<String> {
    items
        .iter()
        .filter_map(|v| match v {
            Attr::Str(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum TokKind {
    Ident,
    Number,
    Str,
    Color,
    TeX,
    Newline,
    Sym,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokKind,
    text: String,
    line: u32,
    col: u32,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn lex(src: &str, base_line: u32) -> Result<Vec<Token>, FrontendError> {
    let chars: Vec<char> = src.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    let mut line = base_line;
    let mut col = 1u32;
    while i < chars.len() {
        let c = chars[i];
        if c == ' ' || c == '\t' {
            i += 1;
            col += 1;
            continue;
        }
        if c == '\r' || c == '\n' {
            let start_col = col;
            if c == '\r' && i + 1 < chars.len() && chars[i + 1] == '\n' {
                i += 2;
            } else {
                i += 1;
            }
            tokens.push(Token {
                kind: TokKind::Newline,
                text: "\n".to_string(),
                line,
                col: start_col,
            });
            line += 1;
            col = 1;
            continue;
        }
        if c == '-' && i + 1 < chars.len() && chars[i + 1] == '-' {
            while i < chars.len() && chars[i] != '\n' && chars[i] != '\r' {
                i += 1;
                col += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            let start_line = line;
            let start_col = col;
            i += 2;
            col += 2;
            let mut closed = false;
            while i + 1 < chars.len() {
                if chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    col += 2;
                    closed = true;
                    break;
                }
                if chars[i] == '\n' {
                    i += 1;
                    line += 1;
                    col = 1;
                } else if chars[i] == '\r' {
                    if i + 1 < chars.len() && chars[i + 1] == '\n' {
                        i += 2;
                    } else {
                        i += 1;
                    }
                    line += 1;
                    col = 1;
                } else {
                    i += 1;
                    col += 1;
                }
            }
            if !closed {
                return Err(err_at("unterminated block comment", start_line, start_col));
            }
            continue;
        }
        if c == '"' {
            let start_line = line;
            let start_col = col;
            i += 1;
            col += 1;
            let mut inner = String::new();
            let mut closed = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\n' || ch == '\r' {
                    break;
                }
                if ch == '\\' && i + 1 < chars.len() {
                    inner.push(ch);
                    inner.push(chars[i + 1]);
                    i += 2;
                    col += 2;
                    continue;
                }
                if ch == '"' {
                    i += 1;
                    col += 1;
                    closed = true;
                    break;
                }
                inner.push(ch);
                i += 1;
                col += 1;
            }
            if !closed {
                return Err(err_at("unterminated string literal", start_line, start_col));
            }
            tokens.push(Token {
                kind: TokKind::Str,
                text: format!("\"{inner}\""),
                line: start_line,
                col: start_col,
            });
            continue;
        }
        if c == '$' {
            let start_line = line;
            let start_col = col;
            let mut text = String::from("$");
            i += 1;
            col += 1;
            let mut closed = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\n' || ch == '\r' {
                    break;
                }
                text.push(ch);
                i += 1;
                col += 1;
                if ch == '$' {
                    closed = true;
                    break;
                }
            }
            if !closed {
                return Err(err_at("unterminated TeX literal", start_line, start_col));
            }
            tokens.push(Token {
                kind: TokKind::TeX,
                text,
                line: start_line,
                col: start_col,
            });
            continue;
        }
        if c == '#' {
            let start_line = line;
            let start_col = col;
            let mut end = i + 1;
            while end < chars.len() && chars[end].is_ascii_hexdigit() {
                end += 1;
            }
            if end > i + 1 {
                let text: String = chars[i..end].iter().collect();
                tokens.push(Token {
                    kind: TokKind::Color,
                    text,
                    line: start_line,
                    col: start_col,
                });
                col += (end - i) as u32;
                i = end;
            } else {
                tokens.push(Token {
                    kind: TokKind::Sym,
                    text: "#".to_string(),
                    line: start_line,
                    col: start_col,
                });
                i += 1;
                col += 1;
            }
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())
        {
            let start_line = line;
            let start_col = col;
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
                col += 1;
            }
            if i < chars.len() && chars[i] == '.' {
                i += 1;
                col += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                    col += 1;
                }
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let save_i = i;
                let save_col = col;
                i += 1;
                col += 1;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    i += 1;
                    col += 1;
                }
                let digit_start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                    col += 1;
                }
                if i == digit_start {
                    i = save_i;
                    col = save_col;
                }
            }
            let text: String = chars[start..i].iter().collect();
            tokens.push(Token {
                kind: TokKind::Number,
                text,
                line: start_line,
                col: start_col,
            });
            continue;
        }
        if is_ident_start(c) {
            let start_line = line;
            let start_col = col;
            let start = i;
            i += 1;
            col += 1;
            while i < chars.len() && is_ident_continue(chars[i]) {
                i += 1;
                col += 1;
            }
            let text: String = chars[start..i].iter().collect();
            tokens.push(Token {
                kind: TokKind::Ident,
                text,
                line: start_line,
                col: start_col,
            });
            continue;
        }
        let two = if i + 1 < chars.len() {
            Some((chars[i], chars[i + 1]))
        } else {
            None
        };
        let multi = match two {
            Some(('<', ':')) => Some("<:"),
            Some((':', '=')) => Some(":="),
            Some(('-', '>')) => Some("->"),
            Some(('=', '=')) => Some("=="),
            Some(('!', '=')) => Some("!="),
            Some(('<', '=')) => Some("<="),
            Some(('>', '=')) => Some(">="),
            Some(('&', '&')) => Some("&&"),
            Some(('|', '|')) => Some("||"),
            Some(('.', '*')) => Some(".*"),
            Some(('.', '/')) => Some("./"),
            _ => None,
        };
        if let Some(sym) = multi {
            tokens.push(Token {
                kind: TokKind::Sym,
                text: sym.to_string(),
                line,
                col,
            });
            i += 2;
            col += 2;
            continue;
        }
        tokens.push(Token {
            kind: TokKind::Sym,
            text: c.to_string(),
            line,
            col,
        });
        i += 1;
        col += 1;
    }
    Ok(tokens)
}

fn canonical_tokens(tokens: &[Token]) -> String {
    let mut out = String::new();
    let mut prev: Option<&Token> = None;
    for tok in tokens {
        if tok.kind == TokKind::Newline {
            continue;
        }
        let text = tok.text.as_str();
        if let Some(p) = prev {
            let no_space = matches!(text, ")" | "]" | "}" | "," | ";" | "." | ":" | "'")
                || matches!(p.text.as_str(), "(" | "[" | "{" | "." | "`")
                || (text == "(" && p.kind == TokKind::Ident)
                || (text == "[" && p.kind == TokKind::Ident);
            if !no_space && !out.is_empty() {
                out.push(' ');
            }
        }
        out.push_str(text);
        prev = Some(tok);
    }
    out
}

fn significant(tokens: &[Token]) -> Vec<Token> {
    tokens
        .iter()
        .filter(|t| t.kind != TokKind::Newline)
        .cloned()
        .collect()
}

fn split_statements(tokens: &[Token], split_semicolon: bool) -> Vec<Vec<Token>> {
    let mut out = Vec::new();
    let mut cur: Vec<Token> = Vec::new();
    let mut par = 0i32;
    let mut br = 0i32;
    let mut brc = 0i32;
    for tok in tokens {
        if tok.kind == TokKind::Newline && par == 0 && br == 0 && brc == 0 {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if split_semicolon && tok.text == ";" && par == 0 && br == 0 && brc == 0 {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        match tok.text.as_str() {
            "(" => par += 1,
            ")" => par -= 1,
            "[" => br += 1,
            "]" => br -= 1,
            "{" => brc += 1,
            "}" => brc -= 1,
            _ => {}
        }
        cur.push(tok.clone());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.into_iter()
        .filter(|stmt| stmt.iter().any(|t| t.kind != TokKind::Newline))
        .collect()
}

fn find_matching(
    tokens: &[Token],
    open_idx: usize,
    open: &str,
    close: &str,
) -> Result<usize, FrontendError> {
    if tokens.get(open_idx).map(|t| t.text.as_str()) != Some(open) {
        let tok = tokens.get(open_idx).cloned().unwrap_or(Token {
            kind: TokKind::Sym,
            text: open.to_string(),
            line: 1,
            col: 1,
        });
        return Err(tok_err(format!("expected '{open}'"), &tok));
    }
    let mut depth = 0i32;
    for (idx, tok) in tokens.iter().enumerate().skip(open_idx) {
        if tok.text == open {
            depth += 1;
        } else if tok.text == close {
            depth -= 1;
            if depth == 0 {
                return Ok(idx);
            }
        }
    }
    Err(tok_err(
        format!("unclosed '{open}' (missing '{close}')"),
        &tokens[open_idx],
    ))
}

// ---------------------------------------------------------------------------
// Bundle parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Section {
    raw: String,
    start_line: u32,
    header_line: u32,
}

#[derive(Clone, Debug)]
struct VariationData {
    name: Option<String>,
    seed: Option<i64>,
}

#[derive(Clone, Debug)]
struct Bundle {
    domain: Section,
    substance: Section,
    style: Section,
    variation: Option<VariationData>,
}

struct LineInfo {
    no: u32,
    start: usize,
    content_end: usize,
    full_end: usize,
}

fn parse_bundle(source: &str) -> Result<Bundle, FrontendError> {
    if source.trim().is_empty() {
        return Err(err_at(
            "empty Penrose bundle: expected --- domain ---, --- substance --- and --- style --- sections",
            1,
            1,
        ));
    }
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut no = 1u32;
    for (idx, ch) in source.char_indices() {
        if ch == '\n' {
            let mut content_end = idx;
            if content_end > start && source.as_bytes().get(content_end - 1) == Some(&b'\r') {
                content_end -= 1;
            }
            lines.push(LineInfo {
                no,
                start,
                content_end,
                full_end: idx + 1,
            });
            start = idx + 1;
            no += 1;
        }
    }
    if start < source.len() {
        let mut content_end = source.len();
        if content_end > start && source.as_bytes().get(content_end - 1) == Some(&b'\r') {
            content_end -= 1;
        }
        lines.push(LineInfo {
            no,
            start,
            content_end,
            full_end: source.len(),
        });
    }
    struct HeaderInfo {
        name: String,
        line_idx: usize,
        line: u32,
    }
    let mut headers: Vec<HeaderInfo> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, li) in lines.iter().enumerate() {
        let text = &source[li.start..li.content_end];
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("---") {
            let leading = text.len() - text.trim_start().len();
            let col = (text[..leading].chars().count() + 1) as u32;
            if !trimmed.ends_with("---") || trimmed.len() < 6 {
                return Err(err_at(
                    format!("malformed Penrose bundle section header '{trimmed}'"),
                    li.no,
                    col,
                ));
            }
            let name = trimmed[3..trimmed.len() - 3].trim().to_ascii_lowercase();
            if !matches!(
                name.as_str(),
                "domain" | "substance" | "style" | "variation"
            ) {
                return Err(err_at(
                    format!(
                        "unknown Penrose bundle section '{name}' (expected domain, substance, style or variation)"
                    ),
                    li.no,
                    col,
                ));
            }
            if seen.contains_key(&name) {
                return Err(err_at(
                    format!("duplicate Penrose bundle section '{name}'"),
                    li.no,
                    col,
                ));
            }
            seen.insert(name.clone(), idx);
            headers.push(HeaderInfo {
                name,
                line_idx: idx,
                line: li.no,
            });
        } else if headers.is_empty() {
            let leading = text.len() - text.trim_start().len();
            let col = (text[..leading].chars().count() + 1) as u32;
            return Err(err_at(
                "content before first Penrose bundle section header",
                li.no,
                col,
            ));
        }
    }
    if headers.is_empty() {
        return Err(err_at(
            "empty Penrose bundle: expected --- domain ---, --- substance --- and --- style --- sections",
            1,
            1,
        ));
    }
    let mut sections: BTreeMap<String, Section> = BTreeMap::new();
    for (h_idx, header) in headers.iter().enumerate() {
        let li = &lines[header.line_idx];
        let content_start = li.full_end.min(source.len());
        let content_end = if let Some(next) = headers.get(h_idx + 1) {
            lines[next.line_idx].start
        } else {
            source.len()
        };
        let raw = if content_start <= content_end && content_end <= source.len() {
            source[content_start..content_end].to_string()
        } else {
            String::new()
        };
        sections.insert(
            header.name.clone(),
            Section {
                raw,
                start_line: li.no + 1,
                header_line: header.line,
            },
        );
    }
    for required in ["domain", "substance", "style"] {
        if !sections.contains_key(required) {
            return Err(err_at(
                format!(
                    "Penrose bundle is missing required '{required}' section (expected --- domain ---, --- substance ---, --- style ---)"
                ),
                1,
                1,
            ));
        }
    }
    let variation = match sections.get("variation") {
        Some(sec) => Some(parse_variation(sec)?),
        None => None,
    };
    let domain = sections.remove("domain").unwrap_or(Section {
        raw: String::new(),
        start_line: 1,
        header_line: 1,
    });
    let substance = sections.remove("substance").unwrap_or(Section {
        raw: String::new(),
        start_line: 1,
        header_line: 1,
    });
    let style = sections.remove("style").unwrap_or(Section {
        raw: String::new(),
        start_line: 1,
        header_line: 1,
    });
    Ok(Bundle {
        domain,
        substance,
        style,
        variation,
    })
}

fn parse_variation(section: &Section) -> Result<VariationData, FrontendError> {
    let mut data = VariationData {
        name: None,
        seed: None,
    };
    let mut line_no = section.start_line;
    let mut saw = false;
    for raw_line in section.raw.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("--") || trimmed.starts_with('#') {
            line_no += 1;
            continue;
        }
        let Some(eq) = trimmed.find('=') else {
            let col = (line.len() - line.trim_start().len() + 1) as u32;
            return Err(err_at(
                format!(
                    "expected 'name = ...' or 'seed = ...' in variation section, got '{trimmed}'"
                ),
                line_no,
                col,
            ));
        };
        let key = trimmed[..eq].trim().to_ascii_lowercase();
        let value = trimmed[eq + 1..].trim();
        let col = (line.len() - line.trim_start().len() + 1) as u32;
        if value.is_empty() {
            return Err(err_at(
                format!("missing value for variation '{key}'"),
                line_no,
                col,
            ));
        }
        match key.as_str() {
            "name" => {
                if data.name.is_some() {
                    return Err(err_at("duplicate variation 'name'", line_no, col));
                }
                let unquoted = if value.len() >= 2 && value.starts_with('"') && value.ends_with('"')
                {
                    value[1..value.len() - 1].to_string()
                } else {
                    value.to_string()
                };
                if unquoted.is_empty() {
                    return Err(err_at("variation 'name' must not be empty", line_no, col));
                }
                data.name = Some(unquoted);
                saw = true;
            }
            "seed" => {
                if data.seed.is_some() {
                    return Err(err_at("duplicate variation 'seed'", line_no, col));
                }
                let seed = value.parse::<i64>().map_err(|_| {
                    err_at(
                        format!("variation 'seed' must be an integer, got '{value}'"),
                        line_no,
                        col,
                    )
                })?;
                data.seed = Some(seed);
                saw = true;
            }
            other => {
                return Err(err_at(
                    format!("unknown variation key '{other}' (expected name or seed)"),
                    line_no,
                    col,
                ));
            }
        }
        line_no += 1;
    }
    if !saw {
        return Err(err_at(
            "empty variation section: expected 'name' and/or 'seed'",
            section.start_line,
            1,
        ));
    }
    Ok(data)
}

// ---------------------------------------------------------------------------
// Domain parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct PredicateSig {
    name: String,
    symmetric: bool,
    canonical: String,
}

#[derive(Clone, Debug)]
struct CallableSig {
    name: String,
    canonical: String,
}

#[derive(Clone, Debug, Default)]
struct DomainData {
    raw: String,
    header_line: u32,
    types: Vec<String>,
    type_hierarchy: BTreeMap<String, Vec<String>>,
    predicates: Vec<PredicateSig>,
    functions: Vec<CallableSig>,
    constructors: Vec<CallableSig>,
    callables: Vec<String>,
    namespaces: Vec<String>,
    warnings: Vec<String>,
}

fn validate_arg_list(tokens: &[Token], allow_empty: bool) -> Result<(), Token> {
    let groups = split_top_level_groups(tokens, ",");
    if groups.is_empty() || (groups.len() == 1 && groups[0].is_empty()) {
        if allow_empty {
            return Ok(());
        }
        return Err(tokens.first().cloned().unwrap_or(Token {
            kind: TokKind::Sym,
            text: "(".into(),
            line: 1,
            col: 1,
        }));
    }
    for group in groups {
        let sig: Vec<Token> = group
            .into_iter()
            .filter(|t| t.kind != TokKind::Newline)
            .collect();
        if sig.is_empty() || sig.len() > 2 || !sig.iter().all(|t| t.kind == TokKind::Ident) {
            return Err(sig.first().cloned().unwrap_or(Token {
                kind: TokKind::Sym,
                text: ",".into(),
                line: 1,
                col: 1,
            }));
        }
    }
    Ok(())
}

fn split_top_level_groups(tokens: &[Token], sep: &str) -> Vec<Vec<Token>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    let mut par = 0i32;
    let mut br = 0i32;
    let mut brc = 0i32;
    for tok in tokens {
        if tok.text == sep && par == 0 && br == 0 && brc == 0 {
            out.push(std::mem::take(&mut cur));
            continue;
        }
        match tok.text.as_str() {
            "(" => par += 1,
            ")" => par -= 1,
            "[" => br += 1,
            "]" => br -= 1,
            "{" => brc += 1,
            "}" => brc -= 1,
            _ => {}
        }
        cur.push(tok.clone());
    }
    if !cur.is_empty() || !out.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_domain(
    section: &Section,
    _options: &FrontendOptions,
) -> Result<DomainData, FrontendError> {
    let tokens = lex(&section.raw, section.start_line)?;
    let mut data = DomainData {
        raw: section.raw.clone(),
        header_line: section.header_line,
        ..DomainData::default()
    };
    parse_domain_tokens(&tokens, &mut data)?;
    Ok(data)
}

fn parse_domain_tokens(tokens: &[Token], data: &mut DomainData) -> Result<(), FrontendError> {
    for stmt in split_statements(tokens, true) {
        let toks = significant(&stmt);
        if toks.is_empty() {
            continue;
        }
        let first = &toks[0];
        if first.kind != TokKind::Ident {
            return Err(tok_err(
                format!("expected a domain declaration, got '{}'", first.text),
                first,
            ));
        }
        match first.text.as_str() {
            "namespace" => {
                if toks.len() < 2 || toks[1].kind != TokKind::Ident {
                    return Err(tok_err("expected namespace name", first));
                }
                data.namespaces.push(toks[1].text.clone());
                if toks.len() == 2 {
                    continue;
                }
                if toks[2].text != "{" {
                    return Err(tok_err(
                        format!("unexpected token '{}' after namespace name", toks[2].text),
                        &toks[2],
                    ));
                }
                let mut depth = 0i32;
                let mut found = None;
                for (idx, tok) in toks.iter().enumerate().skip(2) {
                    if tok.text == "{" {
                        depth += 1;
                    } else if tok.text == "}" {
                        depth -= 1;
                        if depth == 0 {
                            found = Some(idx);
                            break;
                        }
                    }
                }
                let inner_end =
                    found.ok_or_else(|| tok_err("unclosed namespace block", &toks[2]))?;
                if inner_end + 1 != toks.len() {
                    return Err(tok_err(
                        format!(
                            "unexpected token '{}' after namespace block",
                            toks[inner_end + 1].text
                        ),
                        &toks[inner_end + 1],
                    ));
                }
                parse_domain_tokens(&toks[3..inner_end], data)?;
            }
            "type" => {
                let mut i = 1;
                if i >= toks.len() || toks[i].kind != TokKind::Ident {
                    return Err(tok_err("expected type name after 'type'", first));
                }
                let name = toks[i].text.clone();
                i += 1;
                data.types.push(name.clone());
                if i < toks.len() {
                    if toks[i].text != "<:" {
                        return Err(tok_err(
                            format!("expected '<:' or end of declaration after type '{name}'"),
                            &toks[i],
                        ));
                    }
                    i += 1;
                    let mut supers = Vec::new();
                    let mut need_name = true;
                    while i < toks.len() {
                        let tok = &toks[i];
                        if need_name {
                            if tok.kind != TokKind::Ident {
                                return Err(tok_err("expected supertype name", tok));
                            }
                            supers.push(tok.text.clone());
                            need_name = false;
                        } else if tok.text == "," {
                            need_name = true;
                        } else {
                            return Err(tok_err(
                                format!("unexpected token '{}' in subtype declaration", tok.text),
                                tok,
                            ));
                        }
                        i += 1;
                    }
                    if need_name {
                        return Err(tok_err("expected supertype name after ','", &toks[i - 1]));
                    }
                    if !supers.is_empty() {
                        data.type_hierarchy.entry(name).or_default().extend(supers);
                    }
                }
            }
            "symmetric" | "predicate" => {
                let mut i = 0;
                let mut symmetric = false;
                if toks[0].text == "symmetric" {
                    symmetric = true;
                    i = 1;
                    if i >= toks.len() || toks[i].text != "predicate" {
                        return Err(tok_err("expected 'predicate' after 'symmetric'", first));
                    }
                }
                if toks.get(i).map(|t| t.text.as_str()) != Some("predicate") {
                    return Err(tok_err("expected 'predicate'", first));
                }
                i += 1;
                if i >= toks.len() || toks[i].kind != TokKind::Ident {
                    return Err(tok_err("expected predicate name", first));
                }
                let name = toks[i].text.clone();
                i += 1;
                if i >= toks.len() || toks[i].text != "(" {
                    return Err(tok_err(
                        format!("expected '(' after predicate name '{name}'"),
                        toks.get(i).unwrap_or(first),
                    ));
                }
                let close = find_matching(&toks, i, "(", ")")?;
                if close + 1 != toks.len() {
                    return Err(tok_err(
                        format!(
                            "unexpected token '{}' after predicate declaration",
                            toks[close + 1].text
                        ),
                        &toks[close + 1],
                    ));
                }
                validate_arg_list(&toks[i + 1..close], false)
                    .map_err(|t| tok_err("invalid predicate argument list", &t))?;
                data.predicates.push(PredicateSig {
                    name,
                    symmetric,
                    canonical: canonical_tokens(&toks),
                });
            }
            "function" => {
                let mut i = 1;
                if i >= toks.len() || toks[i].kind != TokKind::Ident {
                    return Err(tok_err("expected function name", first));
                }
                let name = toks[i].text.clone();
                i += 1;
                if i >= toks.len() || toks[i].text != "(" {
                    return Err(tok_err(
                        format!("expected '(' after function name '{name}'"),
                        toks.get(i).unwrap_or(first),
                    ));
                }
                let close = find_matching(&toks, i, "(", ")")?;
                validate_arg_list(&toks[i + 1..close], true)
                    .map_err(|t| tok_err("invalid function argument list", &t))?;
                i = close + 1;
                if i >= toks.len() || toks[i].text != "->" {
                    return Err(tok_err(
                        format!("expected '->' in function declaration '{name}'"),
                        toks.get(i).unwrap_or(first),
                    ));
                }
                i += 1;
                let out = &toks[i..];
                if out.is_empty() || out.len() > 2 || !out.iter().all(|t| t.kind == TokKind::Ident)
                {
                    return Err(tok_err(
                        format!("invalid output type in function declaration '{name}'"),
                        toks.get(i).unwrap_or(first),
                    ));
                }
                let canonical = canonical_tokens(&toks);
                data.functions.push(CallableSig {
                    name: name.clone(),
                    canonical,
                });
                data.callables.push(name);
            }
            "constructor" => {
                let mut i = 1;
                if i >= toks.len() || toks[i].kind != TokKind::Ident {
                    return Err(tok_err("expected constructor name", first));
                }
                let name = toks[i].text.clone();
                i += 1;
                if i >= toks.len() || toks[i].text != "(" {
                    return Err(tok_err(
                        format!("expected '(' after constructor name '{name}'"),
                        toks.get(i).unwrap_or(first),
                    ));
                }
                let close = find_matching(&toks, i, "(", ")")?;
                validate_arg_list(&toks[i + 1..close], true)
                    .map_err(|t| tok_err("invalid constructor argument list", &t))?;
                i = close + 1;
                if i < toks.len() {
                    if toks[i].text != "->" {
                        return Err(tok_err(
                            format!("expected '->' or end of constructor declaration '{name}'"),
                            &toks[i],
                        ));
                    }
                    i += 1;
                    let out = &toks[i..];
                    if out.is_empty()
                        || out.len() > 2
                        || !out.iter().all(|t| t.kind == TokKind::Ident)
                    {
                        return Err(tok_err(
                            format!("invalid output type in constructor declaration '{name}'"),
                            toks.get(i).unwrap_or(first),
                        ));
                    }
                }
                let canonical = canonical_tokens(&toks);
                data.constructors.push(CallableSig {
                    name: name.clone(),
                    canonical,
                });
                data.callables.push(name);
            }
            other => {
                return Err(tok_err(
                    format!("unsupported domain construct '{other}'"),
                    first,
                ));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Substance parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct SubDecl {
    type_name: String,
    names: Vec<String>,
}

#[derive(Clone, Debug)]
struct SubCall {
    name: String,
    args: Vec<String>,
    canonical: String,
}

#[derive(Clone, Debug, Default)]
struct SubstanceData {
    raw: String,
    header_line: u32,
    decls: Vec<SubDecl>,
    calls: Vec<SubCall>,
    bindings: Vec<String>,
    explicit_labels: BTreeMap<String, String>,
    label_kinds: BTreeMap<String, String>,
    auto_labels: Vec<String>,
    effective_autolabel: Option<String>,
    nolabel: Vec<String>,
    warnings: Vec<String>,
}

fn parse_ident_list(tokens: &[Token], what: &str) -> Result<Vec<String>, FrontendError> {
    let mut names = Vec::new();
    let mut expect = true;
    for tok in tokens {
        if tok.kind == TokKind::Newline {
            continue;
        }
        if expect {
            if tok.kind != TokKind::Ident {
                return Err(tok_err(format!("expected identifier in {what}"), tok));
            }
            names.push(tok.text.clone());
            expect = false;
        } else if tok.text == "," {
            expect = true;
        } else {
            return Err(tok_err(
                format!("unexpected token '{}' in {what}", tok.text),
                tok,
            ));
        }
    }
    if expect && !names.is_empty() {
        let tok = tokens.last().cloned().unwrap_or(Token {
            kind: TokKind::Sym,
            text: ",".into(),
            line: 1,
            col: 1,
        });
        return Err(tok_err(
            format!("expected identifier after ',' in {what}"),
            &tok,
        ));
    }
    if names.is_empty() {
        let tok = tokens.first().cloned().unwrap_or(Token {
            kind: TokKind::Sym,
            text: "".into(),
            line: 1,
            col: 1,
        });
        return Err(tok_err(format!("expected identifier in {what}"), &tok));
    }
    Ok(names)
}

fn parse_substance(
    section: &Section,
    _options: &FrontendOptions,
) -> Result<SubstanceData, FrontendError> {
    let tokens = lex(&section.raw, section.start_line)?;
    let mut data = SubstanceData {
        raw: section.raw.clone(),
        header_line: section.header_line,
        ..SubstanceData::default()
    };
    for stmt in split_statements(&tokens, true) {
        let toks = significant(&stmt);
        if toks.is_empty() {
            continue;
        }
        let first = &toks[0];
        if first.kind != TokKind::Ident {
            return Err(tok_err(
                format!("expected a substance statement, got '{}'", first.text),
                first,
            ));
        }
        match first.text.as_str() {
            "Label" => {
                if toks.len() != 3 || toks[1].kind != TokKind::Ident {
                    return Err(tok_err(
                        "expected 'Label <var> \"text\"' or 'Label <var> $math$'",
                        toks.get(1).unwrap_or(first),
                    ));
                }
                let var = toks[1].text.clone();
                let (value, kind) = match toks[2].kind {
                    TokKind::Str => (str_inner(&toks[2].text), "text"),
                    TokKind::TeX => (toks[2].text.clone(), "math"),
                    _ => {
                        return Err(tok_err(
                            "Label value must be a string or a TeX literal",
                            &toks[2],
                        ));
                    }
                };
                data.explicit_labels.insert(var.clone(), value);
                data.label_kinds.insert(var, kind.to_string());
            }
            "NoLabel" => {
                let vars = parse_ident_list(&toks[1..], "NoLabel list")?;
                for v in vars {
                    if !data.nolabel.contains(&v) {
                        data.nolabel.push(v);
                    }
                }
            }
            "AutoLabel" => {
                let rest = &toks[1..];
                if rest.is_empty() {
                    return Err(tok_err("expected AutoLabel option", first));
                }
                let option =
                    if rest.len() == 1 && rest[0].kind == TokKind::Ident && rest[0].text == "All" {
                        "All".to_string()
                    } else {
                        parse_ident_list(rest, "AutoLabel list")?.join(", ")
                    };
                data.auto_labels.push(option.clone());
                data.effective_autolabel = Some(option);
            }
            "Let" => {
                if toks.len() < 4 || toks[1].kind != TokKind::Ident || toks[2].text != ":=" {
                    return Err(tok_err(
                        "expected 'Let <var> := <expression>'",
                        toks.get(1).unwrap_or(first),
                    ));
                }
                data.bindings.push(canonical_tokens(&toks));
            }
            _ => {
                // Declaration binding: '<Type> <var> := <expr>'
                if let Some(def_idx) = toks.iter().position(|t| t.text == ":=") {
                    if def_idx >= 2 && def_idx + 1 < toks.len() {
                        let lhs = &toks[..def_idx];
                        let lhs_ok = lhs.iter().all(|t| t.kind == TokKind::Ident)
                            && (lhs.len() == 2
                                || (lhs.len() == 1 && lhs[0].kind == TokKind::Ident));
                        if lhs_ok {
                            if lhs.len() == 2 {
                                data.decls.push(SubDecl {
                                    type_name: lhs[0].text.clone(),
                                    names: vec![lhs[1].text.clone()],
                                });
                            }
                            data.bindings.push(canonical_tokens(&toks));
                            continue;
                        }
                    }
                }
                // Predicate / function call
                if toks.len() >= 2 && toks[1].text == "(" {
                    let close = find_matching(&toks, 1, "(", ")")?;
                    let mut end = close + 1;
                    // Optional Penrose index-set suffix: 'for ...' — preserved in raw
                    // program text; the call itself is still recorded.
                    if end < toks.len() && toks[end].text == "for" {
                        end = toks.len();
                    } else if end != toks.len() {
                        return Err(tok_err(
                            format!("unexpected token '{}' after substance call", toks[end].text),
                            &toks[end],
                        ));
                    }
                    let name = toks[0].text.clone();
                    let mut args = Vec::new();
                    if close > 2 {
                        for group in split_top_level_groups(&toks[2..close], ",") {
                            let g = significant(&group);
                            if g.is_empty() {
                                let tok = &toks[2];
                                return Err(tok_err("empty argument in substance call", tok));
                            }
                            args.push(canonical_tokens(&g));
                        }
                    }
                    let canonical = canonical_tokens(&toks[..close + 1]);
                    data.calls.push(SubCall {
                        name,
                        args,
                        canonical,
                    });
                    let _ = end;
                    continue;
                }
                // Declaration: '<Type> <name> [, <name>]*'
                if toks.len() >= 2 && toks[1].kind == TokKind::Ident {
                    let type_name = toks[0].text.clone();
                    let names = parse_ident_list(&toks[1..], "substance declaration")?;
                    data.decls.push(SubDecl { type_name, names });
                } else {
                    return Err(tok_err(
                        format!("unsupported substance statement '{}'", first.text),
                        first,
                    ));
                }
            }
        }
    }
    Ok(data)
}

fn effective_substance_labels(
    data: &SubstanceData,
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let mut labels = data.explicit_labels.clone();
    let mut kinds = data.label_kinds.clone();
    if let Some(auto) = &data.effective_autolabel {
        let wanted: Option<BTreeSet<String>> = if auto == "All" {
            None
        } else {
            Some(auto.split(',').map(|s| s.trim().to_string()).collect())
        };
        for decl in &data.decls {
            for var in &decl.names {
                if data.nolabel.contains(var) {
                    continue;
                }
                let should = match &wanted {
                    None => true,
                    Some(set) => set.contains(var),
                };
                if should && !labels.contains_key(var) {
                    labels.insert(var.clone(), var.clone());
                    kinds
                        .entry(var.clone())
                        .or_insert_with(|| "text".to_string());
                }
            }
        }
    }
    (labels, kinds)
}

// ---------------------------------------------------------------------------
// Expression evaluator (static / namespace / simple style expressions)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Val {
    Num(f64),
    Vec(Vec<f64>),
    Str(String),
}

struct Eval<'a> {
    toks: Vec<Token>,
    pos: usize,
    lookup: &'a mut dyn FnMut(&[String]) -> Option<Val>,
}

impl<'a> Eval<'a> {
    fn peek(&self) -> Option<&Token> {
        self.toks.get(self.pos)
    }

    fn bump(&mut self) -> Option<Token> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn parse_all(&mut self) -> Option<Val> {
        let v = self.expr()?;
        if self.pos == self.toks.len() {
            Some(v)
        } else {
            None
        }
    }

    fn expr(&mut self) -> Option<Val> {
        let mut left = self.term()?;
        loop {
            let op = match self.peek().map(|t| t.text.as_str()) {
                Some("+") => "+",
                Some("-") => "-",
                _ => break,
            };
            self.pos += 1;
            let right = self.term()?;
            left = apply_binop(op, &left, &right)?;
        }
        Some(left)
    }

    fn term(&mut self) -> Option<Val> {
        let mut left = self.unary()?;
        loop {
            let op = match self.peek().map(|t| t.text.as_str()) {
                Some("*") => "*",
                Some("/") => "/",
                _ => break,
            };
            self.pos += 1;
            let right = self.unary()?;
            left = apply_binop(op, &left, &right)?;
        }
        Some(left)
    }

    fn unary(&mut self) -> Option<Val> {
        if let Some(tok) = self.peek() {
            if tok.text == "-" {
                self.pos += 1;
                let v = self.unary()?;
                return match v {
                    Val::Num(n) => Some(Val::Num(-n)),
                    Val::Vec(vs) => Some(Val::Vec(vs.into_iter().map(|x| -x).collect())),
                    Val::Str(_) => None,
                };
            }
            if tok.text == "+" {
                self.pos += 1;
                return self.unary();
            }
        }
        self.power()
    }

    fn power(&mut self) -> Option<Val> {
        let base = self.primary()?;
        if self.peek().map(|t| t.text.as_str()) == Some("^") {
            self.pos += 1;
            let exp = self.unary()?;
            match (base, exp) {
                (Val::Num(a), Val::Num(b)) if a.is_finite() && b.is_finite() => {
                    let r = a.powf(b);
                    if r.is_finite() {
                        Some(Val::Num(r))
                    } else {
                        None
                    }
                }
                _ => None,
            }
        } else {
            Some(base)
        }
    }

    fn primary(&mut self) -> Option<Val> {
        let tok = self.bump()?;
        match tok.kind {
            TokKind::Number => {
                let n = tok.text.parse::<f64>().ok()?;
                if n.is_finite() {
                    Some(Val::Num(n))
                } else {
                    None
                }
            }
            TokKind::Str => Some(Val::Str(str_inner(&tok.text))),
            TokKind::Color | TokKind::TeX => Some(Val::Str(tok.text)),
            TokKind::Ident => {
                if self.peek().map(|t| t.text.as_str()) == Some("(") {
                    return None;
                }
                let mut path = vec![tok.text];
                while self.peek().map(|t| t.text.as_str()) == Some(".") {
                    if self.pos + 1 >= self.toks.len() {
                        return None;
                    }
                    self.pos += 1;
                    let seg = self.bump()?;
                    if seg.kind != TokKind::Ident {
                        return None;
                    }
                    path.push(seg.text);
                }
                (self.lookup)(&path)
            }
            TokKind::Sym if tok.text == "(" || tok.text == "[" || tok.text == "{" => {
                let close = match tok.text.as_str() {
                    "(" => ")",
                    "[" => "]",
                    _ => "}",
                };
                let mut items = Vec::new();
                if self.peek().map(|t| t.text.as_str()) == Some(close) {
                    self.pos += 1;
                    return Some(Val::Vec(Vec::new()));
                }
                loop {
                    let v = self.expr()?;
                    match v {
                        Val::Num(n) => items.push(n),
                        _ => return None,
                    }
                    match self.peek().map(|t| t.text.as_str()) {
                        Some(",") => {
                            self.pos += 1;
                        }
                        Some(s) if s == close => {
                            self.pos += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
                Some(Val::Vec(items))
            }
            _ => None,
        }
    }
}

fn apply_binop(op: &str, a: &Val, b: &Val) -> Option<Val> {
    match (op, a, b) {
        ("+", Val::Num(x), Val::Num(y)) => finite_num(x + y),
        ("-", Val::Num(x), Val::Num(y)) => finite_num(x - y),
        ("*", Val::Num(x), Val::Num(y)) => finite_num(x * y),
        ("/", Val::Num(x), Val::Num(y)) => {
            if *y == 0.0 {
                None
            } else {
                finite_num(x / y)
            }
        }
        ("+", Val::Vec(xs), Val::Vec(ys)) if xs.len() == ys.len() => {
            let out: Vec<f64> = xs.iter().zip(ys).map(|(x, y)| x + y).collect();
            finite_vec(out)
        }
        ("-", Val::Vec(xs), Val::Vec(ys)) if xs.len() == ys.len() => {
            let out: Vec<f64> = xs.iter().zip(ys).map(|(x, y)| x - y).collect();
            finite_vec(out)
        }
        ("*", Val::Num(s), Val::Vec(vs)) | ("*", Val::Vec(vs), Val::Num(s)) => {
            finite_vec(vs.iter().map(|v| v * s).collect())
        }
        ("/", Val::Vec(vs), Val::Num(s)) if *s != 0.0 => {
            finite_vec(vs.iter().map(|v| v / s).collect())
        }
        ("+", Val::Str(x), Val::Str(y)) => Some(Val::Str(format!("{x}{y}"))),
        _ => None,
    }
}

fn finite_num(n: f64) -> Option<Val> {
    if n.is_finite() {
        Some(Val::Num(n))
    } else {
        None
    }
}

fn finite_vec(vs: Vec<f64>) -> Option<Val> {
    if vs.iter().all(|v| v.is_finite()) {
        Some(Val::Vec(vs))
    } else {
        None
    }
}

fn eval_tokens(tokens: &[Token], lookup: &mut dyn FnMut(&[String]) -> Option<Val>) -> Option<Val> {
    let toks: Vec<Token> = tokens
        .iter()
        .filter(|t| t.kind != TokKind::Newline)
        .cloned()
        .collect();
    let mut eval = Eval {
        toks,
        pos: 0,
        lookup,
    };
    eval.parse_all()
}

fn eval_expr_str(expr: &str, lookup: &mut dyn FnMut(&[String]) -> Option<Val>) -> Option<Val> {
    let tokens = lex(expr, 1).ok()?;
    eval_tokens(&tokens, lookup)
}

fn eval_const_scalar(tokens: &[Token]) -> Option<f64> {
    let mut no_lookup = |_: &[String]| -> Option<Val> { None };
    match eval_tokens(tokens, &mut no_lookup)? {
        Val::Num(n) if n.is_finite() => Some(n),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Style parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct WherePred {
    name: String,
    args: Vec<String>,
    alias: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct ShapeAssignData {
    target: String,
    root: String,
    field: String,
    kind: String,
    properties: BTreeMap<String, Attr>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug, Default)]
struct PathAssignData {
    path: String,
    root: String,
    field: String,
    value: String,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug, Default)]
struct StyleBlockData {
    ensure: Vec<String>,
    encourage: Vec<String>,
    layers: Vec<String>,
    shapes: Vec<ShapeAssignData>,
    paths: Vec<PathAssignData>,
    assignments: Vec<String>,
    warnings: Vec<String>,
    unsupported: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct StyleRuleData {
    pattern: String,
    where_clause: String,
    with_clause: String,
    bindings: Vec<(String, String)>,
    where_pred: Option<WherePred>,
    repeatable: bool,
    block: StyleBlockData,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug, Default)]
struct StyleData {
    raw: String,
    header_line: u32,
    canvas_w: f64,
    canvas_h: f64,
    canvas_found: bool,
    selectors: Vec<String>,
    shape_kinds: Vec<String>,
    namespaces: BTreeMap<String, BTreeMap<String, String>>,
    namespace_order: Vec<String>,
    top_assignments: Vec<String>,
    rules: Vec<StyleRuleData>,
    warnings: Vec<String>,
    unsupported: Vec<String>,
}

fn trim_newlines(tokens: &[Token]) -> &[Token] {
    let mut start = 0usize;
    let mut end = tokens.len();
    while start < end && tokens[start].kind == TokKind::Newline {
        start += 1;
    }
    while end > start && tokens[end - 1].kind == TokKind::Newline {
        end -= 1;
    }
    &tokens[start..end]
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|v| v == value) {
        list.push(value.to_string());
    }
}

enum StyleStmt {
    Shape(ShapeAssignData),
    Ensure(String),
    Encourage(String),
    Layer(String),
    Path(PathAssignData, String),
}

fn parse_binding_var(tokens: &[Token]) -> Option<String> {
    let sig = significant(tokens);
    if sig.len() == 1 && sig[0].kind == TokKind::Ident {
        return Some(sig[0].text.clone());
    }
    if sig.len() == 3 && sig[0].text == "`" && sig[1].kind == TokKind::Ident && sig[2].text == "`" {
        return Some(sig[1].text.clone());
    }
    None
}

fn parse_path_lhs(tokens: &[Token]) -> Option<(String, String, String, Option<String>)> {
    let sig = significant(tokens);
    if sig.is_empty() {
        return None;
    }
    let mut type_name = None;
    let path_start = if sig[0].kind == TokKind::Ident && (sig.len() == 1 || sig[1].text == ".") {
        0
    } else if sig.len() >= 2
        && sig[0].kind == TokKind::Ident
        && sig[1].kind == TokKind::Ident
        && (sig.len() == 2 || sig[2].text == ".")
    {
        // Style type annotation: '<type> <path> = ...'
        type_name = Some(sig[0].text.clone());
        1
    } else {
        return None;
    };
    let mut segments = Vec::new();
    if sig[path_start].kind != TokKind::Ident {
        return None;
    }
    segments.push(sig[path_start].text.clone());
    let mut i = path_start + 1;
    while i < sig.len() {
        if sig[i].text != "." || i + 1 >= sig.len() || sig[i + 1].kind != TokKind::Ident {
            return None;
        }
        segments.push(sig[i + 1].text.clone());
        i += 2;
    }
    let path = segments.join(".");
    let root = segments[0].clone();
    let field = if segments.len() > 1 {
        segments[1..].join(".")
    } else {
        String::new()
    };
    Some((path, root, field, type_name))
}

fn parse_where_pred(tokens: &[Token]) -> Result<Option<WherePred>, FrontendError> {
    let sig = significant(tokens);
    if sig.len() >= 2 && sig[0].kind == TokKind::Ident && sig[1].text == "(" {
        let close = find_matching(&sig, 1, "(", ")")?;
        let name = sig[0].text.clone();
        let mut args = Vec::new();
        if close > 2 {
            for group in split_top_level_groups(&sig[2..close], ",") {
                let g = significant(&group);
                if g.is_empty() {
                    return Err(tok_err("empty relation argument in where clause", &sig[0]));
                }
                let arg = parse_binding_var(&g).unwrap_or_else(|| canonical_tokens(&g));
                args.push(arg);
            }
        }
        let mut alias = None;
        if close + 2 < sig.len()
            && sig[close + 1].kind == TokKind::Ident
            && sig[close + 1].text == "as"
            && sig[close + 2].kind == TokKind::Ident
        {
            alias = Some(sig[close + 2].text.clone());
        }
        Ok(Some(WherePred { name, args, alias }))
    } else {
        Ok(None)
    }
}

fn unsupported_style(
    strict: bool,
    message: String,
    tok: &Token,
    warnings: &mut Vec<String>,
    unsupported: &mut Vec<String>,
) -> Result<Option<StyleStmt>, FrontendError> {
    if strict {
        Err(tok_err(message, tok))
    } else {
        warnings.push(format!("line {} col {}: {}", tok.line, tok.col, message));
        unsupported.push(message);
        Ok(None)
    }
}

fn parse_static_value(tokens: &[Token]) -> Option<Attr> {
    let sig = significant(tokens);
    if sig.is_empty() {
        return None;
    }
    if sig.len() == 1 {
        return match sig[0].kind {
            TokKind::Number => sig[0]
                .text
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Attr::float),
            TokKind::Str => Some(Attr::str(str_inner(&sig[0].text))),
            TokKind::Color => Some(Attr::str(sig[0].text.clone())),
            TokKind::Ident if sig[0].text == "true" => Some(Attr::bool(true)),
            TokKind::Ident if sig[0].text == "false" => Some(Attr::bool(false)),
            _ => None,
        };
    }
    let (open, close) = match sig.first().map(|t| t.text.as_str()) {
        Some("[") => ("[", "]"),
        Some("(") => ("(", ")"),
        Some("{") => ("{", "}"),
        _ => return None,
    };
    if sig.last().map(|t| t.text.as_str()) != Some(close) {
        return None;
    }
    if open == "(" {
        let groups = split_top_level_groups(&sig[1..sig.len() - 1], ",");
        if groups.len() < 2 {
            return None;
        }
        let mut items = Vec::new();
        for group in groups {
            items.push(parse_static_value(&group)?);
        }
        return Some(Attr::Array(items));
    }
    let inner = &sig[1..sig.len() - 1];
    if inner.is_empty() {
        return Some(Attr::Array(Vec::new()));
    }
    let groups = split_top_level_groups(inner, ",");
    let mut items = Vec::new();
    for group in groups {
        if group.iter().all(|t| t.kind == TokKind::Newline) {
            continue;
        }
        items.push(parse_static_value(&group)?);
    }
    Some(Attr::Array(items))
}

fn value_attr_from_tokens(tokens: &[Token]) -> Attr {
    if let Some(v) = parse_static_value(tokens) {
        return v;
    }
    let expr = canonical_tokens(tokens);
    dict_pairs(&[("expr", Attr::str(expr))])
}

fn parse_shape_properties(inner: &[Token]) -> Result<BTreeMap<String, Attr>, FrontendError> {
    let mut props = BTreeMap::new();
    let mut cur = Vec::new();
    let mut par = 0i32;
    let mut br = 0i32;
    let mut brc = 0i32;
    let mut segments: Vec<Vec<Token>> = Vec::new();
    for tok in inner {
        if (tok.kind == TokKind::Newline || tok.text == "," || tok.text == ";")
            && par == 0
            && br == 0
            && brc == 0
        {
            if !cur.is_empty() {
                segments.push(std::mem::take(&mut cur));
            }
            continue;
        }
        match tok.text.as_str() {
            "(" => par += 1,
            ")" => par -= 1,
            "[" => br += 1,
            "]" => br -= 1,
            "{" => brc += 1,
            "}" => brc -= 1,
            _ => {}
        }
        cur.push(tok.clone());
    }
    if !cur.is_empty() {
        segments.push(cur);
    }
    for seg in segments {
        let sig = significant(&seg);
        if sig.is_empty() {
            continue;
        }
        if sig.len() < 3 || sig[0].kind != TokKind::Ident {
            return Err(tok_err(
                format!(
                    "expected '<property> : <value>' in shape literal, got '{}'",
                    canonical_tokens(&sig)
                ),
                &sig[0],
            ));
        }
        if sig[1].text != ":" && sig[1].text != "=" {
            return Err(tok_err(
                format!(
                    "expected ':' after shape property '{}', got '{}'",
                    sig[0].text, sig[1].text
                ),
                &sig[1],
            ));
        }
        let value = value_attr_from_tokens(&sig[2..]);
        props.insert(sig[0].text.clone(), value);
    }
    Ok(props)
}

fn parse_style_statement(
    raw: &[Token],
    strict: bool,
    warnings: &mut Vec<String>,
    unsupported: &mut Vec<String>,
) -> Result<Option<StyleStmt>, FrontendError> {
    let tokens = trim_newlines(raw);
    if tokens.is_empty() {
        return Ok(None);
    }
    let first = &tokens[0];
    if first.kind != TokKind::Ident {
        return match first.text.as_str() {
            "}" => Err(tok_err("unexpected '}'", first)),
            _ => unsupported_style(
                strict,
                format!("unsupported style statement starting with '{}'", first.text),
                first,
                warnings,
                unsupported,
            ),
        };
    }
    let mut start_idx = 0usize;
    let mut force_shape = false;
    if first.text == "shape" {
        force_shape = true;
        start_idx = 1;
        if tokens.len() <= start_idx {
            return Err(tok_err("expected shape assignment after 'shape'", first));
        }
    } else if first.text == "ensure" || first.text == "encourage" || first.text == "layer" {
        let rest = &tokens[1..];
        if significant(rest).is_empty() {
            return Err(tok_err(
                format!("expected expression after '{}'", first.text),
                first,
            ));
        }
        return Ok(Some(match first.text.as_str() {
            "ensure" => StyleStmt::Ensure(canonical_tokens(rest)),
            "encourage" => StyleStmt::Encourage(canonical_tokens(rest)),
            _ => StyleStmt::Layer(canonical_tokens(rest)),
        }));
    } else if matches!(
        first.text.as_str(),
        "collect" | "foreach" | "delete" | "override"
    ) {
        return unsupported_style(
            strict,
            format!("unsupported style construct '{}'", first.text),
            first,
            warnings,
            unsupported,
        );
    }

    let body = &tokens[start_idx..];
    if force_shape {
        let first_body = body.first().unwrap_or(first);
        let Some(op_idx) = find_top_level_assignment(body) else {
            return Err(tok_err("expected '=' in shape assignment", first_body));
        };
        let Some((path, root, field, _)) = parse_path_lhs(&body[..op_idx]) else {
            return Err(tok_err("invalid shape assignment target", first_body));
        };
        let rhs = trim_newlines(&body[op_idx + 1..]);
        let Some(sa) = parse_shape_literal(&path, root, field, rhs, first)? else {
            return Err(tok_err(
                "expected shape constructor after '=' (e.g. Circle { ... })",
                first_body,
            ));
        };
        return Ok(Some(StyleStmt::Shape(ShapeAssignData {
            line: first.line,
            col: first.col,
            ..sa
        })));
    }

    // Layering without 'layer': 'a above b' / 'a below b'
    if has_top_level_layering(tokens) {
        return Ok(Some(StyleStmt::Layer(canonical_tokens(tokens))));
    }

    let Some(op_idx) = find_top_level_assignment(body) else {
        return unsupported_style(
            strict,
            format!("unsupported style statement '{}'", canonical_tokens(tokens)),
            first,
            warnings,
            unsupported,
        );
    };
    let lhs = &body[..op_idx];
    let rhs = trim_newlines(&body[op_idx + 1..]);
    if significant(lhs).is_empty() || significant(rhs).is_empty() {
        return Err(tok_err(
            format!("incomplete assignment '{}'", canonical_tokens(tokens)),
            first,
        ));
    }
    let Some((path, root, field, _)) = parse_path_lhs(lhs) else {
        return unsupported_style(
            strict,
            format!(
                "unsupported style assignment target '{}'",
                canonical_tokens(lhs)
            ),
            first,
            warnings,
            unsupported,
        );
    };
    if let Some(sa) = parse_shape_literal(&path, root.clone(), field.clone(), rhs, first)? {
        return Ok(Some(StyleStmt::Shape(sa)));
    }
    let value = canonical_tokens(rhs);
    let full = canonical_tokens(tokens);
    Ok(Some(StyleStmt::Path(
        PathAssignData {
            path,
            root,
            field,
            value,
            line: first.line,
            col: first.col,
        },
        full,
    )))
}

fn find_top_level_assignment(tokens: &[Token]) -> Option<usize> {
    let mut par = 0i32;
    let mut br = 0i32;
    let mut brc = 0i32;
    for (idx, tok) in tokens.iter().enumerate() {
        if (tok.text == "=" || tok.text == ":=") && par == 0 && br == 0 && brc == 0 {
            return Some(idx);
        }
        match tok.text.as_str() {
            "(" => par += 1,
            ")" => par -= 1,
            "[" => br += 1,
            "]" => br -= 1,
            "{" => brc += 1,
            "}" => brc -= 1,
            _ => {}
        }
    }
    None
}

fn has_top_level_layering(tokens: &[Token]) -> bool {
    let mut par = 0i32;
    let mut br = 0i32;
    let mut brc = 0i32;
    for tok in tokens {
        if tok.kind == TokKind::Ident
            && (tok.text == "above" || tok.text == "below")
            && par == 0
            && br == 0
            && brc == 0
        {
            return true;
        }
        match tok.text.as_str() {
            "(" => par += 1,
            ")" => par -= 1,
            "[" => br += 1,
            "]" => br -= 1,
            "{" => brc += 1,
            "}" => brc -= 1,
            _ => {}
        }
    }
    false
}

fn parse_shape_literal(
    path: &str,
    root: String,
    field: String,
    rhs: &[Token],
    first: &Token,
) -> Result<Option<ShapeAssignData>, FrontendError> {
    let sig = significant(rhs);
    if sig.is_empty() || sig[0].kind != TokKind::Ident {
        return Ok(None);
    }
    let brace_pos = rhs.iter().position(|t| t.text == "{");
    let Some(brace_idx) = brace_pos else {
        return Ok(None);
    };
    let prefix = significant(&rhs[..brace_idx]);
    if prefix.len() != 1 || prefix[0].kind != TokKind::Ident {
        return Ok(None);
    }
    let kind = prefix[0].text.clone();
    let close = find_matching(rhs, brace_idx, "{", "}")?;
    let tail: Vec<Token> = rhs[close + 1..]
        .iter()
        .filter(|t| t.kind != TokKind::Newline)
        .cloned()
        .collect();
    if !tail.is_empty() {
        return Err(tok_err(
            format!("unexpected token '{}' after shape literal", tail[0].text),
            &tail[0],
        ));
    }
    let properties = parse_shape_properties(&rhs[brace_idx + 1..close])?;
    Ok(Some(ShapeAssignData {
        target: path.to_string(),
        root,
        field,
        kind,
        properties,
        line: first.line,
        col: first.col,
    }))
}

fn parse_block_statements(
    body: &[Token],
    strict: bool,
    warnings: &mut Vec<String>,
    unsupported: &mut Vec<String>,
    shape_kinds: &mut Vec<String>,
) -> Result<StyleBlockData, FrontendError> {
    let mut block = StyleBlockData::default();
    for stmt in split_statements(body, true) {
        match parse_style_statement(&stmt, strict, warnings, unsupported)? {
            Some(StyleStmt::Shape(sa)) => {
                push_unique(shape_kinds, &sa.kind);
                block.shapes.push(sa);
            }
            Some(StyleStmt::Ensure(expr)) => block.ensure.push(expr),
            Some(StyleStmt::Encourage(expr)) => block.encourage.push(expr),
            Some(StyleStmt::Layer(expr)) => block.layers.push(expr),
            Some(StyleStmt::Path(pa, raw)) => {
                block.assignments.push(raw);
                block.paths.push(pa);
            }
            None => {}
        }
    }
    Ok(block)
}

fn parse_style_rule(
    header: &[Token],
    body: &[Token],
    strict: bool,
    warnings: &mut Vec<String>,
    unsupported: &mut Vec<String>,
    shape_kinds: &mut Vec<String>,
) -> Result<StyleRuleData, FrontendError> {
    if header.is_empty() || header[0].kind != TokKind::Ident || header[0].text != "forall" {
        let fallback = Token {
            kind: TokKind::Ident,
            text: "forall".into(),
            line: 1,
            col: 1,
        };
        let tok = header.first().unwrap_or(&fallback);
        return Err(tok_err("expected 'forall' style selector", tok));
    }
    let mut where_idx = None;
    let mut with_idx = None;
    let mut par = 0i32;
    let mut br = 0i32;
    for (idx, tok) in header.iter().enumerate() {
        if par == 0 && br == 0 && tok.kind == TokKind::Ident {
            if tok.text == "where" && where_idx.is_none() {
                where_idx = Some(idx);
            } else if tok.text == "with" && with_idx.is_none() {
                with_idx = Some(idx);
            }
        }
        match tok.text.as_str() {
            "(" => par += 1,
            ")" => par -= 1,
            "[" => br += 1,
            "]" => br -= 1,
            _ => {}
        }
    }
    let first_split = match (where_idx, with_idx) {
        (Some(w), Some(t)) => w.min(t),
        (Some(w), None) => w,
        (None, Some(t)) => t,
        (None, None) => header.len(),
    };
    let mut decl_start = 1usize;
    let repeatable = header
        .get(decl_start)
        .is_some_and(|t| t.kind == TokKind::Ident && t.text == "repeatable");
    if repeatable {
        decl_start += 1;
    }
    if decl_start >= first_split {
        return Err(tok_err("forall selector has no declarations", &header[0]));
    }
    let mut bindings = Vec::new();
    for group in split_top_level_groups(&header[decl_start..first_split], ";") {
        let g = significant(&group);
        if g.is_empty() {
            continue;
        }
        if g[0].kind != TokKind::Ident {
            return Err(tok_err("expected type name in forall declaration", &g[0]));
        }
        let type_name = g[0].text.clone();
        let var_groups = split_top_level_groups(&g[1..], ",");
        if var_groups.is_empty() {
            return Err(tok_err(
                format!("expected at least one variable after selector type '{type_name}'"),
                &g[0],
            ));
        }
        for vg in var_groups {
            let sig = significant(&vg);
            if sig.is_empty() {
                return Err(tok_err("expected selector variable after ','", &g[0]));
            }
            let Some(var) = parse_binding_var(&sig) else {
                return Err(tok_err(
                    format!("invalid selector variable '{}'", canonical_tokens(&sig)),
                    &sig[0],
                ));
            };
            bindings.push((type_name.clone(), var));
        }
    }
    if bindings.is_empty() {
        return Err(tok_err("forall selector has no bindings", &header[0]));
    }
    let pattern = canonical_tokens(&header[..first_split]);
    let mut where_clause = String::new();
    let mut where_pred = None;
    if let Some(wi) = where_idx {
        let end = with_idx.filter(|&t| t > wi).unwrap_or(header.len());
        let where_toks = &header[wi + 1..end];
        let wsig = significant(where_toks);
        if wsig.is_empty() {
            return Err(tok_err("empty where clause", &header[wi]));
        }
        where_clause = canonical_tokens(&wsig);
        let first_relation = split_top_level_groups(&wsig, ";")
            .into_iter()
            .next()
            .unwrap_or_default();
        where_pred = parse_where_pred(&first_relation)?;
    }
    let mut with_clause = String::new();
    if let Some(ti) = with_idx {
        let end = where_idx.filter(|&w| w > ti).unwrap_or(header.len());
        let wsig = significant(&header[ti + 1..end]);
        if wsig.is_empty() {
            return Err(tok_err("empty with clause", &header[ti]));
        }
        with_clause = canonical_tokens(&wsig);
    }
    let block = parse_block_statements(body, strict, warnings, unsupported, shape_kinds)?;
    Ok(StyleRuleData {
        pattern,
        where_clause,
        with_clause,
        bindings,
        where_pred,
        repeatable,
        block,
        line: header[0].line,
        col: header[0].col,
    })
}

fn collect_style_statement(tokens: &[Token], start: usize) -> usize {
    let mut par = 0i32;
    let mut br = 0i32;
    let mut brc = 0i32;
    let mut i = start;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok.kind == TokKind::Newline && par == 0 && br == 0 && brc == 0 {
            return i;
        }
        if tok.text == ";" && par == 0 && br == 0 && brc == 0 {
            return i;
        }
        match tok.text.as_str() {
            "(" => par += 1,
            ")" => par -= 1,
            "[" => br += 1,
            "]" => br -= 1,
            "{" => brc += 1,
            "}" => brc -= 1,
            _ => {}
        }
        i += 1;
    }
    i
}

fn split_namespace_assignments(tokens: &[Token]) -> Vec<Vec<Token>> {
    let mut out = Vec::new();
    let mut cur: Vec<Token> = Vec::new();
    let mut par = 0i32;
    let mut br = 0i32;
    let mut brc = 0i32;
    let mut has_assign = false;
    let mut i = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];
        if (tok.kind == TokKind::Newline || tok.text == ";") && par == 0 && br == 0 && brc == 0 {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                has_assign = false;
            }
            i += 1;
            continue;
        }
        if par == 0 && br == 0 && brc == 0 && has_assign && tok.kind == TokKind::Ident {
            let mut k = i + 1;
            while k < tokens.len() && tokens[k].kind == TokKind::Newline {
                k += 1;
            }
            if k < tokens.len() && (tokens[k].text == "=" || tokens[k].text == ":=") {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                has_assign = false;
            }
        }
        if (tok.text == "=" || tok.text == ":=") && par == 0 && br == 0 && brc == 0 {
            has_assign = true;
        }
        match tok.text.as_str() {
            "(" => par += 1,
            ")" => par -= 1,
            "[" => br += 1,
            "]" => br -= 1,
            "{" => brc += 1,
            "}" => brc -= 1,
            _ => {}
        }
        cur.push(tok.clone());
        i += 1;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_namespace_block(
    name: &str,
    body: &[Token],
    data: &mut StyleData,
    strict: bool,
    header: &Token,
) -> Result<(), FrontendError> {
    if !data.namespace_order.iter().any(|n| n == name) {
        data.namespace_order.push(name.to_string());
    }
    for stmt in split_namespace_assignments(body) {
        let toks = trim_newlines(&stmt);
        if significant(toks).is_empty() {
            continue;
        }
        let Some(op_idx) = find_top_level_assignment(toks) else {
            if strict {
                return Err(tok_err(
                    format!(
                        "expected assignment in namespace '{name}', got '{}'",
                        canonical_tokens(toks)
                    ),
                    &toks[0],
                ));
            }
            data.warnings.push(format!(
                "line {} col {}: unsupported statement in namespace '{name}'",
                toks[0].line, toks[0].col
            ));
            continue;
        };
        let lhs = significant(&toks[..op_idx]);
        let rhs = &toks[op_idx + 1..];
        if lhs.len() != 1 || lhs[0].kind != TokKind::Ident || significant(rhs).is_empty() {
            return Err(tok_err(
                format!("expected '<key> = <expression>' in namespace '{name}'"),
                &toks[0],
            ));
        }
        let key = lhs[0].text.clone();
        let expr = canonical_tokens(rhs);
        if name == "canvas" {
            match key.as_str() {
                "width" | "height" => {
                    let Some(n) = eval_const_scalar(rhs) else {
                        return Err(tok_err(
                            format!("canvas.{key} must be a numeric constant expression"),
                            &lhs[0],
                        ));
                    };
                    if !n.is_finite() || n <= 0.0 {
                        return Err(tok_err(
                            format!("canvas.{key} must be a positive finite number"),
                            &lhs[0],
                        ));
                    }
                    if key == "width" {
                        data.canvas_w = n;
                    } else {
                        data.canvas_h = n;
                    }
                    data.canvas_found = true;
                    data.namespaces
                        .entry("canvas".to_string())
                        .or_default()
                        .insert(key, expr);
                }
                other => {
                    return Err(tok_err(
                        format!("unsupported canvas property '{other}' (expected width or height)"),
                        &lhs[0],
                    ));
                }
            }
        } else {
            data.namespaces
                .entry(name.to_string())
                .or_default()
                .insert(key, expr);
        }
    }
    let _ = header;
    Ok(())
}

fn parse_style(section: &Section, options: &FrontendOptions) -> Result<StyleData, FrontendError> {
    let strict = options.strict;
    let tokens = lex(&section.raw, section.start_line)?;
    let mut data = StyleData {
        raw: section.raw.clone(),
        header_line: section.header_line,
        canvas_w: 800.0,
        canvas_h: 700.0,
        ..StyleData::default()
    };
    let mut i = 0usize;
    while i < tokens.len() {
        while i < tokens.len() && (tokens[i].kind == TokKind::Newline || tokens[i].text == ";") {
            i += 1;
        }
        if i >= tokens.len() {
            break;
        }
        let first = &tokens[i];
        if first.text == "}" {
            return Err(tok_err("unexpected '}'", first));
        }
        if first.kind == TokKind::Ident && first.text == "forall" {
            let mut j = i + 1;
            let mut par = 0i32;
            let mut br = 0i32;
            let mut found = None;
            while j < tokens.len() {
                match tokens[j].text.as_str() {
                    "(" => par += 1,
                    ")" => par -= 1,
                    "[" => br += 1,
                    "]" => br -= 1,
                    "{" if par == 0 && br == 0 => {
                        found = Some(j);
                        break;
                    }
                    "}" => {
                        return Err(tok_err("unexpected '}' in forall header", &tokens[j]));
                    }
                    _ => {}
                }
                j += 1;
            }
            let Some(brace_idx) = found else {
                return Err(tok_err("unclosed forall header: expected '{'", first));
            };
            let close = find_matching(&tokens, brace_idx, "{", "}")?;
            let header = significant(&tokens[i..brace_idx]);
            let rule = parse_style_rule(
                &header,
                &tokens[brace_idx + 1..close],
                strict,
                &mut data.warnings,
                &mut data.unsupported,
                &mut data.shape_kinds,
            )?;
            data.selectors.push(canonical_tokens(&header));
            data.rules.push(rule);
            i = close + 1;
            continue;
        }
        if first.kind == TokKind::Ident
            && matches!(first.text.as_str(), "collect" | "foreach" | "repeatable")
        {
            if strict {
                return Err(tok_err(
                    format!("unsupported style selector '{}'", first.text),
                    first,
                ));
            }
            data.warnings.push(format!(
                "line {} col {}: unsupported style selector '{}'",
                first.line, first.col, first.text
            ));
            data.unsupported
                .push(format!("unsupported style selector '{}'", first.text));
            let mut j = i + 1;
            while j < tokens.len() && tokens[j].text != "{" && tokens[j].kind != TokKind::Newline {
                j += 1;
            }
            if j < tokens.len() && tokens[j].text == "{" {
                let close = find_matching(&tokens, j, "{", "}")?;
                i = close + 1;
            } else {
                i = j + 1;
            }
            continue;
        }
        if first.kind == TokKind::Ident {
            let mut k = i + 1;
            while k < tokens.len() && tokens[k].kind == TokKind::Newline {
                k += 1;
            }
            if k < tokens.len() && tokens[k].text == "{" {
                let name = first.text.clone();
                let close = find_matching(&tokens, k, "{", "}")?;
                parse_namespace_block(&name, &tokens[k + 1..close], &mut data, strict, first)?;
                i = close + 1;
                continue;
            }
        }
        let end = collect_style_statement(&tokens, i);
        let stmt = &tokens[i..end];
        let mut global_shapes = Vec::new();
        let mut global_ensure = Vec::new();
        let mut global_encourage = Vec::new();
        let mut global_layers = Vec::new();
        let mut global_paths = Vec::new();
        match parse_style_statement(stmt, strict, &mut data.warnings, &mut data.unsupported)? {
            Some(StyleStmt::Shape(sa)) => {
                push_unique(&mut data.shape_kinds, &sa.kind);
                global_shapes.push(sa);
            }
            Some(StyleStmt::Ensure(expr)) => global_ensure.push(expr),
            Some(StyleStmt::Encourage(expr)) => global_encourage.push(expr),
            Some(StyleStmt::Layer(expr)) => global_layers.push(expr),
            Some(StyleStmt::Path(pa, raw)) => {
                data.top_assignments.push(raw);
                global_paths.push(pa);
            }
            None => {}
        }
        if !global_shapes.is_empty()
            || !global_ensure.is_empty()
            || !global_encourage.is_empty()
            || !global_layers.is_empty()
            || !global_paths.is_empty()
        {
            data.rules.push(StyleRuleData {
                pattern: "global".to_string(),
                where_clause: String::new(),
                with_clause: String::new(),
                bindings: Vec::new(),
                where_pred: None,
                repeatable: false,
                block: StyleBlockData {
                    ensure: global_ensure,
                    encourage: global_encourage,
                    layers: global_layers,
                    shapes: global_shapes,
                    paths: global_paths,
                    assignments: Vec::new(),
                    warnings: Vec::new(),
                    unsupported: Vec::new(),
                },
                line: first.line,
                col: first.col,
            });
            let _ = first;
        }
        i = end;
    }
    Ok(data)
}

// ---------------------------------------------------------------------------
// Penrose IR builder
// ---------------------------------------------------------------------------

fn build_penrose_module(
    _bundle: &Bundle,
    domain: &DomainData,
    substance: &SubstanceData,
    style: &StyleData,
    variation: Option<&VariationData>,
) -> Module {
    let (labels, label_kinds) = effective_substance_labels(substance);
    let mut next: u32 = 0;
    let mut alloc = || {
        let id = next;
        next += 1;
        id
    };
    let mut ops: Vec<Operation> = Vec::new();

    // penrose.domain
    let domain_id = alloc();
    let domain_program = dict_pairs(&[
        (
            "types",
            Attr::Array(domain.types.iter().cloned().map(Attr::str).collect()),
        ),
        (
            "predicates",
            Attr::Array(
                domain
                    .predicates
                    .iter()
                    .map(|p| Attr::str(p.name.clone()))
                    .collect(),
            ),
        ),
        (
            "functions",
            Attr::Array(domain.callables.iter().cloned().map(Attr::str).collect()),
        ),
    ]);
    let hierarchy = dict_attr(domain.type_hierarchy.iter().map(|(k, v)| {
        (
            k.clone(),
            Attr::Array(v.iter().cloned().map(Attr::str).collect()),
        )
    }));
    let domain_prov = dict_attr(vec![
        ("frontend".to_string(), Attr::str(FRONTEND_ID)),
        ("source".to_string(), Attr::str("domain")),
        ("raw_program".to_string(), Attr::str(domain.raw.clone())),
        ("line".to_string(), Attr::int(domain.header_line as i64)),
        ("col".to_string(), Attr::int(1)),
        ("type_hierarchy".to_string(), hierarchy),
        (
            "predicate_signatures".to_string(),
            Attr::Array(
                domain
                    .predicates
                    .iter()
                    .map(|p| Attr::str(p.canonical.clone()))
                    .collect(),
            ),
        ),
        (
            "symmetric_predicates".to_string(),
            Attr::Array(
                domain
                    .predicates
                    .iter()
                    .filter(|p| p.symmetric)
                    .map(|p| Attr::str(p.name.clone()))
                    .collect(),
            ),
        ),
        (
            "function_signatures".to_string(),
            Attr::Array(
                domain
                    .functions
                    .iter()
                    .map(|f| Attr::str(f.canonical.clone()))
                    .collect(),
            ),
        ),
        (
            "constructor_signatures".to_string(),
            Attr::Array(
                domain
                    .constructors
                    .iter()
                    .map(|c| Attr::str(c.canonical.clone()))
                    .collect(),
            ),
        ),
        (
            "functions".to_string(),
            Attr::Array(
                domain
                    .functions
                    .iter()
                    .map(|f| Attr::str(f.name.clone()))
                    .collect(),
            ),
        ),
        (
            "constructors".to_string(),
            Attr::Array(
                domain
                    .constructors
                    .iter()
                    .map(|c| Attr::str(c.name.clone()))
                    .collect(),
            ),
        ),
        (
            "namespaces".to_string(),
            Attr::Array(domain.namespaces.iter().cloned().map(Attr::str).collect()),
        ),
        (
            "warnings".to_string(),
            Attr::Array(domain.warnings.iter().cloned().map(Attr::str).collect()),
        ),
    ]);
    let domain_op = Operation::new("penrose.domain")
        .with_attr("id", Attr::str("domain"))
        .with_attr("program", domain_program)
        .with_attr("provenance", domain_prov)
        .with_result(domain_id, Type::new("penrose.domain"))
        .with_span(opt_span(domain.header_line, 1));
    ops.push(domain_op);

    // penrose.substance
    let substance_id = alloc();
    let declarations = Attr::Array(
        substance
            .decls
            .iter()
            .map(|d| Attr::str(format!("{} {}", d.type_name, d.names.join(", "))))
            .collect(),
    );
    let predicates = Attr::Array(
        substance
            .calls
            .iter()
            .map(|c| Attr::str(c.canonical.clone()))
            .collect(),
    );
    let autolabel = substance.effective_autolabel.clone().unwrap_or_default();
    let substance_program = dict_pairs(&[
        ("declarations", declarations),
        ("predicates", predicates),
        ("autolabel", Attr::str(autolabel)),
    ]);
    let substance_prov = dict_attr(vec![
        ("frontend".to_string(), Attr::str(FRONTEND_ID)),
        ("source".to_string(), Attr::str("substance")),
        ("raw_program".to_string(), Attr::str(substance.raw.clone())),
        ("line".to_string(), Attr::int(substance.header_line as i64)),
        ("col".to_string(), Attr::int(1)),
        (
            "declarations".to_string(),
            Attr::Array(
                substance
                    .decls
                    .iter()
                    .map(|d| {
                        dict_pairs(&[
                            ("type", Attr::str(d.type_name.clone())),
                            (
                                "names",
                                Attr::Array(d.names.iter().cloned().map(Attr::str).collect()),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "calls".to_string(),
            Attr::Array(
                substance
                    .calls
                    .iter()
                    .map(|c| {
                        dict_pairs(&[
                            ("name", Attr::str(c.name.clone())),
                            (
                                "args",
                                Attr::Array(c.args.iter().cloned().map(Attr::str).collect()),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "bindings".to_string(),
            Attr::Array(substance.bindings.iter().cloned().map(Attr::str).collect()),
        ),
        (
            "auto_labels".to_string(),
            Attr::Array(
                substance
                    .auto_labels
                    .iter()
                    .cloned()
                    .map(Attr::str)
                    .collect(),
            ),
        ),
        (
            "nolabel".to_string(),
            Attr::Array(substance.nolabel.iter().cloned().map(Attr::str).collect()),
        ),
        (
            "label_kinds".to_string(),
            dict_attr(
                label_kinds
                    .iter()
                    .map(|(k, v)| (k.clone(), Attr::str(v.clone()))),
            ),
        ),
        (
            "warnings".to_string(),
            Attr::Array(substance.warnings.iter().cloned().map(Attr::str).collect()),
        ),
    ]);
    let mut substance_op = Operation::new("penrose.substance")
        .with_operand(domain_id, Type::new("penrose.domain"))
        .with_attr("id", Attr::str("substance"))
        .with_attr("program", substance_program)
        .with_attr("provenance", substance_prov)
        .with_result(substance_id, Type::new("penrose.substance"))
        .with_span(opt_span(substance.header_line, 1));
    if !labels.is_empty() {
        substance_op.attrs.insert(
            "labels".to_string(),
            dict_attr(
                labels
                    .iter()
                    .map(|(k, v)| (k.clone(), Attr::str(v.clone()))),
            ),
        );
    }
    ops.push(substance_op);

    // penrose.style
    let style_id = alloc();
    let canvas_program = dict_pairs(&[
        ("width", Attr::float(style.canvas_w)),
        ("height", Attr::float(style.canvas_h)),
    ]);
    let canvas_attr = dict_pairs(&[
        ("width", Attr::float(style.canvas_w)),
        ("height", Attr::float(style.canvas_h)),
        ("unit", Attr::str("px")),
    ]);
    let ns_assign = dict_attr(style.namespaces.iter().map(|(ns, map)| {
        (
            ns.clone(),
            dict_attr(map.iter().map(|(k, v)| (k.clone(), Attr::str(v.clone())))),
        )
    }));
    let style_program = dict_attr(vec![
        ("canvas".to_string(), canvas_program),
        (
            "selectors".to_string(),
            Attr::Array(style.selectors.iter().cloned().map(Attr::str).collect()),
        ),
        (
            "shape_kinds".to_string(),
            Attr::Array(style.shape_kinds.iter().cloned().map(Attr::str).collect()),
        ),
        ("raw".to_string(), Attr::str(style.raw.clone())),
        (
            "namespaces".to_string(),
            Attr::Array(
                style
                    .namespace_order
                    .iter()
                    .cloned()
                    .map(Attr::str)
                    .collect(),
            ),
        ),
        ("namespace_assignments".to_string(), ns_assign),
        (
            "assignments".to_string(),
            Attr::Array(
                style
                    .top_assignments
                    .iter()
                    .cloned()
                    .map(Attr::str)
                    .collect(),
            ),
        ),
        (
            "warnings".to_string(),
            Attr::Array(style.warnings.iter().cloned().map(Attr::str).collect()),
        ),
        (
            "unsupported".to_string(),
            Attr::Array(style.unsupported.iter().cloned().map(Attr::str).collect()),
        ),
    ]);
    let style_prov = dict_attr(vec![
        ("frontend".to_string(), Attr::str(FRONTEND_ID)),
        ("source".to_string(), Attr::str("style")),
        ("raw_program".to_string(), Attr::str(style.raw.clone())),
        ("line".to_string(), Attr::int(style.header_line as i64)),
        ("col".to_string(), Attr::int(1)),
        (
            "warnings".to_string(),
            Attr::Array(style.warnings.iter().cloned().map(Attr::str).collect()),
        ),
    ]);
    let variation_attr = variation.map(|v| {
        let mut entries = Vec::new();
        if let Some(name) = &v.name {
            entries.push(("name".to_string(), Attr::str(name.clone())));
        }
        if let Some(seed) = v.seed {
            entries.push(("seed".to_string(), Attr::int(seed)));
        }
        dict_attr(entries)
    });
    let mut rule_ops = Vec::new();
    let mut all_constraints: Vec<String> = Vec::new();
    let mut all_objectives: Vec<String> = Vec::new();
    for (idx, rule) in style.rules.iter().enumerate() {
        let rule_id = alloc();
        let selector = dict_attr(vec![
            ("pattern".to_string(), Attr::str(rule.pattern.clone())),
            ("where".to_string(), Attr::str(rule.where_clause.clone())),
            ("with".to_string(), Attr::str(rule.with_clause.clone())),
            ("repeatable".to_string(), Attr::bool(rule.repeatable)),
            (
                "bindings".to_string(),
                Attr::Array(
                    rule.bindings
                        .iter()
                        .map(|(ty, var)| {
                            dict_pairs(&[
                                ("type", Attr::str(ty.clone())),
                                ("var", Attr::str(var.clone())),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "where_predicate".to_string(),
                Attr::str(
                    rule.where_pred
                        .as_ref()
                        .map(|w| w.name.clone())
                        .unwrap_or_default(),
                ),
            ),
            (
                "where_args".to_string(),
                Attr::Array(
                    rule.where_pred
                        .as_ref()
                        .map(|w| w.args.iter().cloned().map(Attr::str).collect())
                        .unwrap_or_default(),
                ),
            ),
            (
                "where_alias".to_string(),
                Attr::str(
                    rule.where_pred
                        .as_ref()
                        .and_then(|w| w.alias.clone())
                        .unwrap_or_default(),
                ),
            ),
        ]);
        let shape_assignments = Attr::Array(
            rule.block
                .shapes
                .iter()
                .map(|sa| {
                    dict_attr(vec![
                        ("target".to_string(), Attr::str(sa.target.clone())),
                        ("root".to_string(), Attr::str(sa.root.clone())),
                        ("field".to_string(), Attr::str(sa.field.clone())),
                        ("kind".to_string(), Attr::str(sa.kind.clone())),
                        ("line".to_string(), Attr::int(sa.line as i64)),
                        ("col".to_string(), Attr::int(sa.col as i64)),
                        ("properties".to_string(), Attr::Dict(sa.properties.clone())),
                    ])
                })
                .collect(),
        );
        let path_assignments = Attr::Array(
            rule.block
                .paths
                .iter()
                .map(|pa| {
                    dict_attr(vec![
                        ("path".to_string(), Attr::str(pa.path.clone())),
                        ("root".to_string(), Attr::str(pa.root.clone())),
                        ("field".to_string(), Attr::str(pa.field.clone())),
                        ("value".to_string(), Attr::str(pa.value.clone())),
                        ("line".to_string(), Attr::int(pa.line as i64)),
                        ("col".to_string(), Attr::int(pa.col as i64)),
                    ])
                })
                .collect(),
        );
        let block = dict_attr(vec![
            (
                "ensure".to_string(),
                Attr::Array(rule.block.ensure.iter().cloned().map(Attr::str).collect()),
            ),
            (
                "encourage".to_string(),
                Attr::Array(
                    rule.block
                        .encourage
                        .iter()
                        .cloned()
                        .map(Attr::str)
                        .collect(),
                ),
            ),
            ("layer".to_string(), Attr::str(rule.block.layers.join("; "))),
            (
                "layers".to_string(),
                Attr::Array(rule.block.layers.iter().cloned().map(Attr::str).collect()),
            ),
            ("shape_assignments".to_string(), shape_assignments),
            ("path_assignments".to_string(), path_assignments),
            (
                "assignments".to_string(),
                Attr::Array(
                    rule.block
                        .assignments
                        .iter()
                        .cloned()
                        .map(Attr::str)
                        .collect(),
                ),
            ),
            (
                "warnings".to_string(),
                Attr::Array(rule.block.warnings.iter().cloned().map(Attr::str).collect()),
            ),
            (
                "unsupported".to_string(),
                Attr::Array(
                    rule.block
                        .unsupported
                        .iter()
                        .cloned()
                        .map(Attr::str)
                        .collect(),
                ),
            ),
        ]);
        all_constraints.extend(rule.block.ensure.iter().cloned());
        all_objectives.extend(rule.block.encourage.iter().cloned());
        rule_ops.push(
            Operation::new("penrose.style_rule")
                .with_operand(style_id, Type::new("penrose.style"))
                .with_attr("id", Attr::str(format!("rule:{idx}")))
                .with_attr("selector", selector)
                .with_attr("block", block)
                .with_result(rule_id, Type::new("penrose.style"))
                .with_span(opt_span(rule.line, rule.col)),
        );
    }
    let mut style_op = Operation::new("penrose.style")
        .with_operand(substance_id, Type::new("penrose.substance"))
        .with_attr("id", Attr::str("style"))
        .with_attr("program", style_program)
        .with_attr("canvas", canvas_attr.clone())
        .with_attr("provenance", style_prov)
        .with_region(rule_ops)
        .with_result(style_id, Type::new("penrose.style"))
        .with_span(opt_span(style.header_line, 1));
    if let Some(var) = &variation_attr {
        style_op.attrs.insert("variation".to_string(), var.clone());
    }
    ops.push(style_op);

    // penrose.optimize
    let optimize_id = alloc();
    let optimization = dict_pairs(&[
        (
            "constraints",
            Attr::Array(all_constraints.iter().cloned().map(Attr::str).collect()),
        ),
        ("method", Attr::str("LBFGS")),
        (
            "objectives",
            Attr::Array(all_objectives.iter().cloned().map(Attr::str).collect()),
        ),
    ]);
    let mut optimize_op = Operation::new("penrose.optimize")
        .with_operand(style_id, Type::new("penrose.style"))
        .with_attr("id", Attr::str("optimize"))
        .with_attr("optimization", optimization)
        .with_result(optimize_id, Type::new("penrose.optimization"))
        .with_span(opt_span(style.header_line, 1));
    if let Some(var) = &variation_attr {
        optimize_op
            .attrs
            .insert("variation".to_string(), var.clone());
    }
    ops.push(optimize_op);

    // penrose.render
    let render_id = alloc();
    let mut render_meta = vec![("frontend".to_string(), Attr::str(FRONTEND_ID))];
    if let Some(v) = variation.and_then(|v| v.name.clone()) {
        render_meta.push(("variation".to_string(), Attr::str(v)));
    }
    let render_op = Operation::new("penrose.render")
        .with_operand(optimize_id, Type::new("penrose.optimization"))
        .with_attr("id", Attr::str("render"))
        .with_attr("canvas", canvas_attr)
        .with_attr("renderer", Attr::str("svg"))
        .with_attr("metadata", dict_attr(render_meta))
        .with_region(Vec::new())
        .with_result(render_id, Type::new("draw.scene"))
        .with_span(opt_span(style.header_line, 1));
    ops.push(render_op);

    Module::new(ops)
}

// ---------------------------------------------------------------------------
// Lowering: penrose.* Module -> DrawIR draw.scene
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct ObjectInst {
    var: String,
    type_name: String,
    center: [f64; 2],
    fields: BTreeMap<String, Val>,
    label: String,
}

#[derive(Clone, Debug, Default)]
struct LowerShape {
    root: String,
    field: String,
    kind: String,
    properties: BTreeMap<String, Attr>,
    line: u32,
}

#[derive(Clone, Debug, Default)]
struct LowerPath {
    root: String,
    field: String,
    path: String,
    value: String,
}

#[derive(Clone, Debug, Default)]
struct LowerRule {
    bindings: Vec<(String, String)>,
    where_pred: Option<WherePred>,
    shapes: Vec<LowerShape>,
    paths: Vec<LowerPath>,
}

struct EvalScope<'a> {
    local: &'a BTreeMap<String, Val>,
    objects: &'a [ObjectInst],
    bindings: &'a BTreeMap<String, usize>,
    extra: &'a BTreeMap<String, BTreeMap<String, Val>>,
    namespaces: &'a BTreeMap<String, BTreeMap<String, Val>>,
}

fn scope_lookup(scope: &EvalScope, segs: &[String]) -> Option<Val> {
    if segs.is_empty() {
        return None;
    }
    let first = &segs[0];
    if let Some(v) = scope.local.get(first) {
        if segs.len() == 1 {
            return Some(v.clone());
        }
        let joined = segs.join(".");
        if let Some(v) = scope.local.get(&joined) {
            return Some(v.clone());
        }
    }
    if let Some(&idx) = scope.bindings.get(first) {
        let obj = scope.objects.get(idx)?;
        if segs.len() == 1 {
            return Some(Val::Vec(vec![obj.center[0], obj.center[1]]));
        }
        let key = segs[1..].join(".");
        if let Some(v) = obj.fields.get(&key) {
            return Some(v.clone());
        }
        if key == "label" {
            return Some(Val::Str(obj.label.clone()));
        }
        return None;
    }
    if let Some(fields) = scope.extra.get(first) {
        if segs.len() < 2 {
            return None;
        }
        let key = segs[1..].join(".");
        if let Some(v) = fields.get(&key) {
            return Some(v.clone());
        }
    }
    if segs.len() >= 2 {
        if let Some(ns) = scope.namespaces.get(&segs[0]) {
            if let Some(v) = ns.get(&segs[1]) {
                return Some(v.clone());
            }
        }
    }
    None
}

fn eval_scope_expr(expr: &str, scope: &EvalScope) -> Option<Val> {
    let mut lookup = |segs: &[String]| scope_lookup(scope, segs);
    eval_expr_str(expr, &mut lookup)
}

fn eval_namespaces(
    raw: &BTreeMap<String, BTreeMap<String, String>>,
    canvas_w: f64,
    canvas_h: f64,
) -> BTreeMap<String, BTreeMap<String, Val>> {
    let mut env: BTreeMap<String, BTreeMap<String, Val>> = BTreeMap::new();
    let mut canvas = BTreeMap::new();
    canvas.insert("width".to_string(), Val::Num(canvas_w));
    canvas.insert("height".to_string(), Val::Num(canvas_h));
    env.insert("canvas".to_string(), canvas);
    let total: usize = raw.values().map(|m| m.len()).sum();
    for _ in 0..=total {
        let mut progress = false;
        let entries: Vec<(String, String, String)> = raw
            .iter()
            .flat_map(|(ns, map)| {
                map.iter()
                    .map(move |(k, v)| (ns.clone(), k.clone(), v.clone()))
            })
            .collect();
        for (ns, key, expr) in entries {
            if env.get(&ns).is_some_and(|m| m.contains_key(&key)) {
                continue;
            }
            let val = {
                let mut lookup = |segs: &[String]| -> Option<Val> {
                    if segs.len() == 1 {
                        if let Some(m) = env.get(&ns) {
                            if let Some(v) = m.get(&segs[0]) {
                                return Some(v.clone());
                            }
                        }
                    } else if segs.len() == 2 {
                        if let Some(m) = env.get(&segs[0]) {
                            if let Some(v) = m.get(&segs[1]) {
                                return Some(v.clone());
                            }
                        }
                    }
                    None
                };
                eval_expr_str(&expr, &mut lookup)
            };
            if let Some(v) = val {
                env.entry(ns).or_default().insert(key, v);
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }
    env
}

fn is_subtype(actual: &str, expected: &str, hierarchy: &BTreeMap<String, Vec<String>>) -> bool {
    if actual == expected {
        return true;
    }
    let mut stack = vec![actual.to_string()];
    let mut seen = BTreeSet::new();
    while let Some(cur) = stack.pop() {
        if let Some(supers) = hierarchy.get(&cur) {
            for s in supers {
                if s == expected {
                    return true;
                }
                if seen.insert(s.clone()) {
                    stack.push(s.clone());
                }
            }
        }
    }
    false
}

fn val_to_point(v: &Val) -> Option<[f64; 2]> {
    match v {
        Val::Vec(vs) if vs.len() >= 2 && vs[0].is_finite() && vs[1].is_finite() => {
            Some([vs[0], vs[1]])
        }
        _ => None,
    }
}

fn prop_value(attr: &Attr, scope: &EvalScope) -> Option<Val> {
    match attr {
        Attr::Float(f) if f.is_finite() => Some(Val::Num(*f)),
        Attr::Int(i) => Some(Val::Num(*i as f64)),
        Attr::Bool(b) => Some(Val::Str(b.to_string())),
        Attr::Str(s) => Some(Val::Str(s.clone())),
        Attr::Array(items) => {
            let mut nums = Vec::new();
            for item in items {
                let n = attr_f64(item)?;
                if !n.is_finite() {
                    return None;
                }
                nums.push(n);
            }
            Some(Val::Vec(nums))
        }
        Attr::Dict(map) => {
            let expr = map_str(map, "expr")?;
            eval_scope_expr(expr, scope)
        }
        _ => None,
    }
}

fn prop_num(attr: Option<&Attr>, scope: &EvalScope) -> Option<f64> {
    let attr = attr?;
    match prop_value(attr, scope) {
        Some(Val::Num(n)) if n.is_finite() => Some(n),
        _ => None,
    }
}

fn prop_point(attr: Option<&Attr>, scope: &EvalScope) -> Option<[f64; 2]> {
    let attr = attr?;
    if let Attr::Array(items) = attr {
        if items.len() >= 2 {
            let x = attr_f64(&items[0])?;
            let y = attr_f64(&items[1])?;
            if x.is_finite() && y.is_finite() {
                return Some([x, y]);
            }
        }
    }
    prop_value(attr, scope).and_then(|v| val_to_point(&v))
}

fn prop_points(attr: Option<&Attr>, scope: &EvalScope) -> Option<Vec<[f64; 2]>> {
    let attr = attr?;
    let mut out = Vec::new();
    match attr {
        Attr::Array(items) => {
            if items.is_empty() {
                return None;
            }
            if items.iter().all(|i| attr_f64(i).is_some()) {
                if items.len() % 2 != 0 {
                    return None;
                }
                for pair in items.chunks(2) {
                    let x = attr_f64(&pair[0])?;
                    let y = attr_f64(&pair[1])?;
                    if !x.is_finite() || !y.is_finite() {
                        return None;
                    }
                    out.push([x, y]);
                }
                return Some(out);
            }
            for item in items {
                match item {
                    Attr::Array(pair) if pair.len() >= 2 => {
                        let x = attr_f64(&pair[0])?;
                        let y = attr_f64(&pair[1])?;
                        if !x.is_finite() || !y.is_finite() {
                            return None;
                        }
                        out.push([x, y]);
                    }
                    Attr::Dict(map) if map.contains_key("expr") => {
                        let v = prop_value(item, scope)?;
                        out.push(val_to_point(&v)?);
                    }
                    _ => return None,
                }
            }
            if out.is_empty() { None } else { Some(out) }
        }
        Attr::Dict(map) if map.contains_key("expr") => {
            let v = prop_value(attr, scope)?;
            match v {
                Val::Vec(vs) if vs.len() >= 2 && vs.len() % 2 == 0 => {
                    for pair in vs.chunks(2) {
                        out.push([pair[0], pair[1]]);
                    }
                    Some(out)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn resolve_color_string(attr: &Attr, scope: &EvalScope) -> Option<String> {
    match attr {
        Attr::Str(s) => {
            if s == "none" || s == "none()" {
                None
            } else {
                Some(s.clone())
            }
        }
        Attr::Dict(map) => {
            let expr = map_str(map, "expr")?;
            let trimmed = expr.trim();
            if trimmed == "none" || trimmed == "none()" {
                return None;
            }
            if let Some(Val::Str(s)) = eval_scope_expr(trimmed, scope) {
                if s == "none" || s == "none()" {
                    return None;
                }
                return Some(s);
            }
            if trimmed.starts_with('#')
                || trimmed.starts_with("rgba(")
                || trimmed.starts_with("rgb(")
            {
                return Some(trimmed.to_string());
            }
            None
        }
        _ => None,
    }
}

fn resolve_fill(attr: Option<&Attr>, scope: &EvalScope) -> Option<Attr> {
    let attr = attr?;
    if let Attr::Dict(map) = attr {
        if let Some(expr) = map_str(map, "expr") {
            let trimmed = expr.trim();
            if trimmed == "none" || trimmed == "none()" {
                return Some(dict_pairs(&[("kind", Attr::str("none"))]));
            }
        }
    }
    if let Attr::Str(s) = attr {
        if s == "none" || s == "none()" {
            return Some(dict_pairs(&[("kind", Attr::str("none"))]));
        }
        return Some(dict_pairs(&[
            ("kind", Attr::str("solid")),
            ("color", Attr::str(s.clone())),
        ]));
    }
    resolve_color_string(attr, scope)
        .map(|color| dict_pairs(&[("kind", Attr::str("solid")), ("color", Attr::str(color))]))
}

fn resolve_stroke(
    color_attr: Option<&Attr>,
    width_attr: Option<&Attr>,
    scope: &EvalScope,
) -> Option<Attr> {
    let color = color_attr.and_then(|a| resolve_color_string(a, scope));
    let width = width_attr.and_then(|a| prop_num(Some(a), scope));
    match (color, width) {
        (Some(c), w) => Some(dict_pairs(&[
            ("color", Attr::str(c)),
            ("width", Attr::float(w.unwrap_or(1.0).max(0.0))),
        ])),
        (None, Some(w)) if w > 0.0 => Some(dict_pairs(&[
            ("color", Attr::str("#000000")),
            ("width", Attr::float(w)),
        ])),
        _ => None,
    }
}

fn resolve_font_size(attr: Option<&Attr>, scope: &EvalScope) -> f64 {
    let Some(attr) = attr else {
        return 16.0;
    };
    if let Attr::Str(s) = attr {
        let trimmed = s.trim();
        let num = trimmed
            .strip_suffix("px")
            .unwrap_or(trimmed)
            .trim()
            .parse::<f64>()
            .ok();
        if let Some(n) = num {
            if n.is_finite() && n > 0.0 {
                return n;
            }
        }
    }
    match prop_num(Some(attr), scope) {
        Some(n) if n.is_finite() && n > 0.0 => n,
        _ => 16.0,
    }
}

fn resolve_label_text(attr: Option<&Attr>, scope: &EvalScope, fallback: &str) -> String {
    let Some(attr) = attr else {
        return fallback.to_string();
    };
    match attr {
        Attr::Str(s) => s.clone(),
        Attr::Dict(map) => {
            let Some(expr) = map_str(map, "expr") else {
                return fallback.to_string();
            };
            let trimmed = expr.trim();
            if let Some(rest) = trimmed.strip_suffix(".label") {
                let segs: Vec<String> = rest
                    .split('.')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect();
                if let Some(Val::Str(s)) = scope_lookup(scope, &segs) {
                    return s;
                }
                if let Some(first) = segs.first() {
                    if let Some(&idx) = scope.bindings.get(first) {
                        if let Some(obj) = scope.objects.get(idx) {
                            return obj.label.clone();
                        }
                    }
                }
            }
            if trimmed.contains(".label") {
                for (var, &idx) in scope.bindings {
                    if trimmed.contains(&format!("{var}.label")) {
                        if let Some(obj) = scope.objects.get(idx) {
                            return obj.label.clone();
                        }
                    }
                }
            }
            if let Some(Val::Str(s)) = eval_scope_expr(trimmed, scope) {
                return s;
            }
            fallback.to_string()
        }
        _ => fallback.to_string(),
    }
}

fn points_attr(points: &[[f64; 2]]) -> Attr {
    Attr::Array(
        points
            .iter()
            .map(|p| Attr::Array(vec![Attr::float(p[0]), Attr::float(p[1])]))
            .collect(),
    )
}

fn default_polygon_points(center: [f64; 2]) -> Vec<[f64; 2]> {
    let radius = 40.0;
    let mut pts = Vec::new();
    for i in 0..5 {
        let angle = -std::f64::consts::PI / 2.0 + 2.0 * std::f64::consts::PI * (i as f64) / 5.0;
        pts.push([
            center[0] + radius * angle.cos(),
            center[1] + radius * angle.sin(),
        ]);
    }
    pts
}

fn default_polyline_points(center: [f64; 2]) -> Vec<[f64; 2]> {
    vec![
        [center[0] - 40.0, center[1] + 20.0],
        [center[0] - 20.0, center[1] - 20.0],
        [center[0], center[1] + 10.0],
        [center[0] + 20.0, center[1] - 20.0],
        [center[0] + 40.0, center[1] + 20.0],
    ]
}

fn default_path_data(center: [f64; 2]) -> String {
    format!(
        "M {} {} L {} {} L {} {} Z",
        center[0] - 40.0,
        center[1] - 40.0,
        center[0] + 40.0,
        center[1] - 40.0,
        center[0],
        center[1] + 40.0
    )
}

enum ShapeOutcome {
    Center([f64; 2]),
    Skipped,
}

struct PendingDraw {
    name: &'static str,
    attrs: BTreeMap<String, Attr>,
    line: u32,
}

fn push_pending_shape(
    pending: &mut Vec<PendingDraw>,
    next_shape: &mut usize,
    geometry: Attr,
    fill: Option<Attr>,
    stroke: Option<Attr>,
    line: u32,
) {
    let id = format!("shape-{}", *next_shape);
    *next_shape += 1;
    let mut attrs = BTreeMap::new();
    attrs.insert("id".to_string(), Attr::str(id));
    attrs.insert("geometry".to_string(), geometry);
    if let Some(fill) = fill {
        attrs.insert("fill".to_string(), fill);
    }
    if let Some(stroke) = stroke {
        attrs.insert("stroke".to_string(), stroke);
    }
    pending.push(PendingDraw {
        name: "draw.shape",
        attrs,
        line,
    });
}

fn push_pending_text(
    pending: &mut Vec<PendingDraw>,
    next_text: &mut usize,
    label: String,
    x: f64,
    y: f64,
    size: f64,
    color: Option<String>,
    line: u32,
) {
    let id = format!("text-{}", *next_text);
    *next_text += 1;
    let mut layout_entries = vec![
        (
            "lines".to_string(),
            Attr::Array(vec![Attr::dict([("text", Attr::str(label))])]),
        ),
        ("x".to_string(), Attr::float(x)),
        ("y".to_string(), Attr::float(y)),
        ("anchor".to_string(), Attr::str("middle")),
        ("size".to_string(), Attr::float(size.max(1.0))),
    ];
    if let Some(c) = color {
        layout_entries.push(("color".to_string(), Attr::str(c)));
    }
    let mut attrs = BTreeMap::new();
    attrs.insert("id".to_string(), Attr::str(id));
    attrs.insert("text_layout".to_string(), dict_attr(layout_entries));
    pending.push(PendingDraw {
        name: "draw.text",
        attrs,
        line,
    });
}

fn instantiate_shape(
    pending: &mut Vec<PendingDraw>,
    next_shape: &mut usize,
    next_text: &mut usize,
    label_metrics: &MemoizedMetrics<GraphvizTextMetrics>,
    sa: &LowerShape,
    scope: &EvalScope,
    fallback_center: Option<[f64; 2]>,
    fallback_endpoints: Option<([f64; 2], [f64; 2])>,
    skipped: &mut BTreeSet<String>,
) -> Option<ShapeOutcome> {
    let explicit_center = prop_point(sa.properties.get("center"), scope);
    let center = explicit_center
        .or(fallback_center)
        .unwrap_or([400.0, 350.0]);
    if !center[0].is_finite() || !center[1].is_finite() {
        skipped.insert(sa.kind.clone());
        return Some(ShapeOutcome::Skipped);
    }
    let kind_lower = sa.kind.to_ascii_lowercase();
    let fill = match sa.properties.get("fillColor") {
        Some(a) => resolve_fill(Some(a), scope),
        None if matches!(kind_lower.as_str(), "line" | "polyline" | "path") => {
            Some(dict_pairs(&[("kind", Attr::str("none"))]))
        }
        None => None,
    };
    let stroke = resolve_stroke(
        sa.properties.get("strokeColor"),
        sa.properties.get("strokeWidth"),
        scope,
    )
    .or_else(|| {
        if matches!(kind_lower.as_str(), "line" | "polyline" | "path") {
            Some(dict_pairs(&[
                ("color", Attr::str("#000000")),
                ("width", Attr::float(1.0)),
            ]))
        } else {
            None
        }
    });
    match kind_lower.as_str() {
        "circle" => {
            let r = prop_num(sa.properties.get("r"), scope)
                .unwrap_or(30.0)
                .abs()
                .max(0.5);
            let geometry = dict_pairs(&[
                ("shape", Attr::str("circle")),
                ("x", Attr::float(center[0] - r)),
                ("y", Attr::float(center[1] - r)),
                ("width", Attr::float(2.0 * r)),
                ("height", Attr::float(2.0 * r)),
            ]);
            push_pending_shape(pending, next_shape, geometry, fill, stroke, sa.line);
            Some(ShapeOutcome::Center(center))
        }
        "ellipse" => {
            let rx = prop_num(sa.properties.get("rx"), scope)
                .unwrap_or(40.0)
                .abs()
                .max(0.5);
            let ry = prop_num(sa.properties.get("ry"), scope)
                .unwrap_or(25.0)
                .abs()
                .max(0.5);
            let geometry = dict_pairs(&[
                ("shape", Attr::str("ellipse")),
                ("x", Attr::float(center[0] - rx)),
                ("y", Attr::float(center[1] - ry)),
                ("width", Attr::float(2.0 * rx)),
                ("height", Attr::float(2.0 * ry)),
            ]);
            push_pending_shape(pending, next_shape, geometry, fill, stroke, sa.line);
            Some(ShapeOutcome::Center(center))
        }
        "rectangle" | "rect" | "roundrect" | "roundrectangle" => {
            let w = prop_num(sa.properties.get("width"), scope)
                .unwrap_or(80.0)
                .abs()
                .max(1.0);
            let h = prop_num(sa.properties.get("height"), scope)
                .unwrap_or(50.0)
                .abs()
                .max(1.0);
            let geometry = dict_pairs(&[
                ("shape", Attr::str("rect")),
                ("x", Attr::float(center[0] - w / 2.0)),
                ("y", Attr::float(center[1] - h / 2.0)),
                ("width", Attr::float(w)),
                ("height", Attr::float(h)),
            ]);
            push_pending_shape(pending, next_shape, geometry, fill, stroke, sa.line);
            Some(ShapeOutcome::Center(center))
        }
        "polygon" | "polyline" => {
            let mut pts = prop_points(sa.properties.get("points"), scope).unwrap_or_default();
            let min = if kind_lower == "polygon" { 3 } else { 2 };
            if pts.len() < min {
                pts = if kind_lower == "polygon" {
                    default_polygon_points(center)
                } else {
                    default_polyline_points(center)
                };
            }
            let geometry = dict_pairs(&[
                ("shape", Attr::str(kind_lower.clone())),
                ("points", points_attr(&pts)),
            ]);
            push_pending_shape(pending, next_shape, geometry, fill, stroke, sa.line);
            Some(ShapeOutcome::Center(center))
        }
        "line" => {
            let start = prop_point(sa.properties.get("start"), scope)
                .or_else(|| fallback_endpoints.map(|e| e.0))
                .unwrap_or([center[0] - 30.0, center[1]]);
            let end = prop_point(sa.properties.get("end"), scope)
                .or_else(|| fallback_endpoints.map(|e| e.1))
                .unwrap_or([center[0] + 30.0, center[1]]);
            let geometry = dict_pairs(&[
                ("shape", Attr::str("line")),
                ("points", points_attr(&[start, end])),
            ]);
            push_pending_shape(pending, next_shape, geometry, fill, stroke, sa.line);
            let mid = [(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0];
            Some(ShapeOutcome::Center(if explicit_center.is_some() {
                center
            } else {
                mid
            }))
        }
        "path" => {
            let d = sa.properties.get("d").and_then(|a| match a {
                Attr::Str(s) if !s.trim().is_empty() => Some(s.clone()),
                Attr::Dict(map) => map_str(map, "expr").and_then(|expr| {
                    match eval_scope_expr(expr.trim(), scope) {
                        Some(Val::Str(s)) if !s.trim().is_empty() => Some(s),
                        _ => None,
                    }
                }),
                _ => None,
            });
            let d = d.unwrap_or_else(|| default_path_data(center));
            let geometry = dict_pairs(&[
                ("shape", Attr::str("path")),
                ("d", Attr::str(d)),
                ("x", Attr::float(center[0] - 40.0)),
                ("y", Attr::float(center[1] - 40.0)),
                ("width", Attr::float(80.0)),
                ("height", Attr::float(80.0)),
            ]);
            push_pending_shape(pending, next_shape, geometry, fill, stroke, sa.line);
            Some(ShapeOutcome::Center(center))
        }
        "text" | "equation" => {
            let fallback_label = scope
                .bindings
                .get(&sa.root)
                .and_then(|&idx| scope.objects.get(idx))
                .map(|o| o.label.clone())
                .unwrap_or_else(|| sa.root.clone());
            let label = resolve_label_text(sa.properties.get("string"), scope, &fallback_label);
            let size = resolve_font_size(sa.properties.get("fontSize"), scope);
            let color = sa
                .properties
                .get("fillColor")
                .and_then(|a| resolve_color_string(a, scope));
            let mut baseline_y = center[1];
            if let Ok(font) = FontSpec::new(DEFAULT_FONT_FAMILY, size, false, false) {
                let extent =
                    measure_label_lines(label_metrics, &font, std::slice::from_ref(&label));
                baseline_y = center[1] - extent.height / 2.0 + extent.ascent;
            }
            push_pending_text(
                pending, next_text, label, center[0], baseline_y, size, color, sa.line,
            );
            Some(ShapeOutcome::Center(center))
        }
        _ => {
            skipped.insert(sa.kind.clone());
            Some(ShapeOutcome::Skipped)
        }
    }
}

fn collect_style_rule_ops<'a>(ops: &'a [Operation], out: &mut Vec<&'a Operation>) {
    for op in ops {
        if op.name == "penrose.style_rule" {
            out.push(op);
        }
        for region in &op.regions {
            collect_style_rule_ops(&region.ops, out);
        }
    }
}

fn decode_rules(style_op: &Operation) -> Vec<LowerRule> {
    let mut refs = Vec::new();
    for region in &style_op.regions {
        collect_style_rule_ops(&region.ops, &mut refs);
    }
    let mut rules = Vec::new();
    for op in refs {
        let Some(selector) = op_attr_dict(op, "selector") else {
            continue;
        };
        let mut bindings = Vec::new();
        if let Some(items) = map_array(selector, "bindings") {
            for item in items {
                if let Attr::Dict(map) = item {
                    let ty = map_str(map, "type").unwrap_or("").to_string();
                    let var = map_str(map, "var").unwrap_or("").to_string();
                    if !ty.is_empty() && !var.is_empty() {
                        bindings.push((ty, var));
                    }
                }
            }
        }
        let pred_name = map_str(selector, "where_predicate").unwrap_or("");
        let where_pred = if pred_name.is_empty() {
            None
        } else {
            let args = map_array(selector, "where_args")
                .map(string_array)
                .unwrap_or_default();
            let alias = map_str(selector, "where_alias")
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            Some(WherePred {
                name: pred_name.to_string(),
                args,
                alias,
            })
        };
        let mut shapes = Vec::new();
        let mut paths = Vec::new();
        if let Some(block) = op_attr_dict(op, "block") {
            if let Some(items) = map_array(block, "shape_assignments") {
                for item in items {
                    if let Attr::Dict(map) = item {
                        let mut properties = BTreeMap::new();
                        if let Some(Attr::Dict(props)) = map.get("properties") {
                            properties = props.clone();
                        }
                        shapes.push(LowerShape {
                            root: map_str(map, "root").unwrap_or("").to_string(),
                            field: map_str(map, "field").unwrap_or("").to_string(),
                            kind: map_str(map, "kind").unwrap_or("").to_string(),
                            properties,
                            line: match map.get("line") {
                                Some(Attr::Int(i)) => *i as u32,
                                _ => 1,
                            },
                        });
                    }
                }
            }
            if let Some(items) = map_array(block, "path_assignments") {
                for item in items {
                    if let Attr::Dict(map) = item {
                        paths.push(LowerPath {
                            root: map_str(map, "root").unwrap_or("").to_string(),
                            field: map_str(map, "field").unwrap_or("").to_string(),
                            path: map_str(map, "path").unwrap_or("").to_string(),
                            value: map_str(map, "value").unwrap_or("").to_string(),
                        });
                    }
                }
            }
        }
        rules.push(LowerRule {
            bindings,
            where_pred,
            shapes,
            paths,
        });
    }
    rules
}

fn point_pair_bbox(points: &Attr) -> Option<(f64, f64, f64, f64)> {
    let Attr::Array(items) = points else {
        return None;
    };
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for item in items {
        let Attr::Array(pair) = item else {
            return None;
        };
        let x = match pair.first()? {
            Attr::Float(v) if v.is_finite() => *v,
            _ => return None,
        };
        let y = match pair.get(1)? {
            Attr::Float(v) if v.is_finite() => *v,
            _ => return None,
        };
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    (min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite()).then_some((
        min_x,
        min_y,
        (max_x - min_x).max(1.0),
        (max_y - min_y).max(1.0),
    ))
}

fn shared_placement_centers(
    objects: &mut [ObjectInst],
    calls: &[(String, Vec<String>)],
    canvas_w: f64,
    canvas_h: f64,
    label_metrics: &MemoizedMetrics<GraphvizTextMetrics>,
) -> Result<(), FrontendError> {
    if objects.is_empty() {
        return Ok(());
    }
    let mut inner_ops: Vec<Operation> = Vec::new();
    let mut next: u32 = 1;
    let mut push_op = |mut op: Operation, ty: &str, next: &mut u32| -> u32 {
        let id = *next;
        *next += 1;
        op.results.push((id, Type::new(ty)));
        inner_ops.push(op);
        id
    };
    let page_op = Operation::new("diagram.page")
        .with_attr("id", Attr::str("page:0"))
        .with_attr("document_id", Attr::str("placement"));
    let _ = push_op(page_op, "diagram.page", &mut next);
    let font = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, false, false)
        .expect("penrose default font spec is valid");
    let mut obj_values: BTreeMap<String, u32> = BTreeMap::new();
    for obj in objects.iter() {
        let extent = measure_label_lines(label_metrics, &font, std::slice::from_ref(&obj.label));
        let size = dict_pairs(&[
            ("width", Attr::float((extent.width + 16.0).max(40.0))),
            ("height", Attr::float((extent.height + 8.0).max(24.0))),
        ]);
        let node = Operation::new("diagram.node")
            .with_attr("page_id", Attr::str("page:0"))
            .with_attr("id", Attr::str(obj.var.clone()))
            .with_attr("label", Attr::str(obj.label.clone()))
            .with_attr("size", size);
        let vid = push_op(node, "diagram.node", &mut next);
        obj_values.insert(obj.var.clone(), vid);
    }
    for (index, (name, args)) in calls.iter().enumerate() {
        if args.len() < 2 {
            continue;
        }
        let (Some(&tail), Some(&head)) = (obj_values.get(&args[0]), obj_values.get(&args[1]))
        else {
            continue;
        };
        let edge = Operation::new("diagram.edge")
            .with_attr("page_id", Attr::str("page:0"))
            .with_attr("id", Attr::str(format!("call-{index}")))
            .with_attr("label", Attr::str(name.clone()))
            .with_operand(tail, Type::new("diagram.node"))
            .with_operand(head, Type::new("diagram.node"));
        let _ = push_op(edge, "diagram.edge", &mut next);
    }
    let document = Operation::new("diagram.document")
        .with_attr("kind", Attr::str("generic"))
        .with_attr("name", Attr::str("penrose-placement"))
        .with_attr("source_frontend", Attr::str(FRONTEND_ID))
        .with_region(inner_ops)
        .with_result(0, Type::new("diagram.document"));
    let module = Module::new(vec![document]);
    let engine =
        crate::ir_lowering::layout_engine_for(crate::dialect_profile::DialectProfile::Graphviz)
            .ok_or_else(|| {
                FrontendError::new(
                    FRONTEND_ID,
                    "no layout engine compiled into this build for Penrose placement",
                )
            })?;
    let lowered = crate::ir_lowering::lower_diagram_module(
        &module,
        engine,
        &drawing_ir::layout_bridge::LayoutEngineOptions::default(),
    )
    .map_err(|err| err.into_frontend_error(FRONTEND_ID))?;
    let dx = ((canvas_w - lowered.layout.graph_size.x) / 2.0).max(0.0);
    let dy = ((canvas_h - lowered.layout.graph_size.y) / 2.0).max(0.0);
    let by_id: BTreeMap<&str, (f64, f64)> = lowered
        .layout
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), (node.x, node.y)))
        .collect();
    for obj in objects.iter_mut() {
        if let Some(&(x, y)) = by_id.get(obj.var.as_str()) {
            obj.center = [dx + x, dy + y];
        } else {
            obj.center = [canvas_w / 2.0, canvas_h / 2.0];
        }
        obj.fields.insert(
            "center".to_string(),
            Val::Vec(vec![obj.center[0], obj.center[1]]),
        );
    }
    Ok(())
}

fn pending_to_diagram_module(
    pending: Vec<PendingDraw>,
    canvas_w: f64,
    canvas_h: f64,
    metadata: Attr,
    style_op: &Operation,
    label_metrics: &MemoizedMetrics<GraphvizTextMetrics>,
) -> Result<Module, FrontendError> {
    let mut inner_ops = Vec::with_capacity(pending.len() + 1);
    let mut next: u32 = 1;
    let canvas_attr = dict_pairs(&[
        ("width", Attr::float(canvas_w)),
        ("height", Attr::float(canvas_h)),
        ("unit", Attr::str("px")),
    ]);
    let page = Operation::new("diagram.page")
        .with_attr("id", Attr::str("page:0"))
        .with_attr("document_id", Attr::str("penrose"))
        .with_attr("canvas", canvas_attr.clone());
    inner_ops.push(with_result(page, next, "diagram.page"));
    next += 1;
    for pending_op in pending {
        if pending_op.name == "draw.shape" {
            let Some(Attr::Dict(geometry)) = pending_op.attrs.get("geometry") else {
                continue;
            };
            let mut geometry = geometry.clone();
            let shape = match geometry.get("shape") {
                Some(Attr::Str(s)) => s.clone(),
                _ => "rect".to_string(),
            };
            if !geometry.contains_key("x") || !geometry.contains_key("y") {
                if let Some(points) = geometry.get("points") {
                    if let Some((x, y, w, h)) = point_pair_bbox(points) {
                        geometry.insert("x".to_string(), Attr::float(x));
                        geometry.insert("y".to_string(), Attr::float(y));
                        geometry.insert("width".to_string(), Attr::float(w));
                        geometry.insert("height".to_string(), Attr::float(h));
                    }
                } else {
                    geometry.insert("x".to_string(), Attr::float(0.0));
                    geometry.insert("y".to_string(), Attr::float(0.0));
                    geometry.insert("width".to_string(), Attr::float(1.0));
                    geometry.insert("height".to_string(), Attr::float(1.0));
                }
            }
            let mut style = BTreeMap::new();
            match pending_op.attrs.get("fill") {
                Some(Attr::Dict(fill)) => match fill.get("kind") {
                    Some(Attr::Str(kind)) if kind == "none" => {
                        style.insert("fill".to_string(), Attr::str("none"));
                    }
                    _ => {
                        let color = map_str(fill, "color").unwrap_or("none");
                        style.insert("fill".to_string(), Attr::str(color));
                    }
                },
                _ => {
                    style.insert("fill".to_string(), Attr::str("none"));
                }
            }
            match pending_op.attrs.get("stroke") {
                Some(Attr::Dict(stroke)) => {
                    let color = map_str(stroke, "color").unwrap_or("none");
                    style.insert("stroke".to_string(), Attr::str(color));
                    if let Some(width) = stroke.get("width").and_then(attr_f64) {
                        style.insert(
                            "stroke-width".to_string(),
                            Attr::str(format!("{}", width.max(0.0))),
                        );
                    }
                }
                _ => {
                    style.insert("stroke".to_string(), Attr::str("none"));
                }
            }
            let id = match pending_op.attrs.get("id") {
                Some(Attr::Str(id)) => id.clone(),
                _ => format!("shape-{}", next),
            };
            let mut op = Operation::new("diagram.node")
                .with_attr("page_id", Attr::str("page:0"))
                .with_attr("id", Attr::str(format!("penrose:{id}")))
                .with_attr("shape", Attr::str(shape))
                .with_attr("geometry", Attr::Dict(geometry))
                .with_attr("style", Attr::Dict(style));
            op.span = opt_span(pending_op.line, 1);
            inner_ops.push(with_result(op, next, "diagram.node"));
            next += 1;
        } else if pending_op.name == "draw.text" {
            let Some(Attr::Dict(layout)) = pending_op.attrs.get("text_layout") else {
                continue;
            };
            let mut lines = Vec::new();
            if let Some(Attr::Array(items)) = layout.get("lines") {
                for item in items {
                    if let Attr::Dict(map) = item
                        && let Some(Attr::Str(text)) = map.get("text")
                    {
                        lines.push(text.clone());
                    }
                }
            }
            let size = layout.get("size").and_then(attr_f64).unwrap_or(12.0);
            let x = layout.get("x").and_then(attr_f64).unwrap_or(0.0);
            let baseline_y = layout.get("y").and_then(attr_f64).unwrap_or(0.0);
            let color = match layout.get("color") {
                Some(Attr::Str(color)) => color.clone(),
                _ => "#111111".to_string(),
            };
            let font = FontSpec::new(DEFAULT_FONT_FAMILY, size.max(1.0), false, false)
                .map_err(|_| FrontendError::new(FRONTEND_ID, "invalid text font size"))?;
            let extent = measure_label_lines(label_metrics, &font, &lines);
            let center_y = baseline_y + extent.height / 2.0 - extent.ascent;
            let geometry = dict_pairs(&[
                ("shape", Attr::str("text")),
                ("x", Attr::float(x)),
                ("y", Attr::float(center_y)),
                ("width", Attr::float(extent.width.max(1.0))),
                ("height", Attr::float(extent.height.max(1.0))),
            ]);
            let style = dict_pairs(&[
                ("font-size", Attr::str(format!("{}", size.max(1.0)))),
                ("font-color", Attr::str(color)),
            ]);
            let id = match pending_op.attrs.get("id") {
                Some(Attr::Str(id)) => id.clone(),
                _ => format!("text-{}", next),
            };
            let mut op = Operation::new("diagram.node")
                .with_attr("page_id", Attr::str("page:0"))
                .with_attr("id", Attr::str(format!("penrose:{id}")))
                .with_attr("shape", Attr::str("text"))
                .with_attr("label", Attr::str(lines.join("\n")))
                .with_attr("geometry", geometry)
                .with_attr("style", style);
            op.span = opt_span(pending_op.line, 1);
            inner_ops.push(with_result(op, next, "diagram.node"));
            next += 1;
        }
    }
    let line = style_op.span.as_ref().map(|s| s.line).unwrap_or(1);
    let mut document = Operation::new("diagram.document")
        .with_attr("kind", Attr::str("generic"))
        .with_attr("name", Attr::str("penrose"))
        .with_attr("source_frontend", Attr::str(FRONTEND_ID))
        .with_attr("metadata", metadata)
        .with_attr("canvas", canvas_attr)
        .with_region(inner_ops)
        .with_result(0, Type::new("diagram.document"));
    document.span = opt_span(line, 1);
    Ok(Module::new(vec![document]))
}

fn with_result(mut op: Operation, id: u32, ty: &str) -> Operation {
    op.results.push((id, Type::new(ty)));
    op
}

fn lower_penrose_module(
    module: &VerifiedModule<'_>,
) -> Result<VerifiedModule<'static>, FrontendError> {
    let module = module.as_module();
    let mut domain_op = None;
    let mut substance_op = None;
    let mut style_op = None;
    let mut optimize_op = None;
    for op in &module.ops {
        match op.name.as_str() {
            "penrose.domain" => domain_op = Some(op),
            "penrose.substance" => substance_op = Some(op),
            "penrose.style" => style_op = Some(op),
            "penrose.optimize" => optimize_op = Some(op),
            _ => {}
        }
    }
    let domain_op = domain_op
        .ok_or_else(|| FrontendError::new(FRONTEND_ID, "module has no penrose.domain op"))?;
    let substance_op = substance_op
        .ok_or_else(|| FrontendError::new(FRONTEND_ID, "module has no penrose.substance op"))?;
    let style_op = style_op
        .ok_or_else(|| FrontendError::new(FRONTEND_ID, "module has no penrose.style op"))?;
    let label_metrics = MemoizedMetrics::new(GraphvizTextMetrics);

    let mut hierarchy: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Some(prov) = op_attr_dict(domain_op, "provenance") {
        if let Some(Attr::Dict(map)) = prov.get("type_hierarchy") {
            for (k, v) in map {
                if let Attr::Array(items) = v {
                    hierarchy.insert(k.clone(), string_array(items));
                }
            }
        }
    }

    let mut decls: Vec<(String, Vec<String>)> = Vec::new();
    if let Some(prov) = op_attr_dict(substance_op, "provenance") {
        if let Some(items) = map_array(prov, "declarations") {
            for item in items {
                if let Attr::Dict(map) = item {
                    let ty = map_str(map, "type").unwrap_or("").to_string();
                    let names = map_array(map, "names")
                        .map(string_array)
                        .unwrap_or_default();
                    if !ty.is_empty() {
                        decls.push((ty, names));
                    }
                }
            }
        }
    }
    if decls.is_empty() {
        if let Some(program) = op_attr_dict(substance_op, "program") {
            if let Some(items) = map_array(program, "declarations") {
                for s in string_array(items) {
                    let mut parts = s.splitn(2, ' ');
                    let ty = parts.next().unwrap_or("").to_string();
                    let names: Vec<String> = parts
                        .next()
                        .unwrap_or("")
                        .split(',')
                        .map(|n| n.trim().to_string())
                        .filter(|n| !n.is_empty())
                        .collect();
                    if !ty.is_empty() {
                        decls.push((ty, names));
                    }
                }
            }
        }
    }

    let mut calls: Vec<(String, Vec<String>)> = Vec::new();
    if let Some(prov) = op_attr_dict(substance_op, "provenance") {
        if let Some(items) = map_array(prov, "calls") {
            for item in items {
                if let Attr::Dict(map) = item {
                    let name = map_str(map, "name").unwrap_or("").to_string();
                    let args = map_array(map, "args").map(string_array).unwrap_or_default();
                    if !name.is_empty() {
                        calls.push((name, args));
                    }
                }
            }
        }
    }
    if calls.is_empty() {
        if let Some(program) = op_attr_dict(substance_op, "program") {
            if let Some(items) = map_array(program, "predicates") {
                for s in string_array(items) {
                    if let Some(paren) = s.find('(') {
                        if let Some(close) = s.rfind(')') {
                            let name = s[..paren].trim().to_string();
                            let args = s[paren + 1..close]
                                .split(',')
                                .map(|a| a.trim().to_string())
                                .filter(|a| !a.is_empty())
                                .collect();
                            if !name.is_empty() {
                                calls.push((name, args));
                            }
                        }
                    }
                }
            }
        }
    }

    let mut labels: BTreeMap<String, String> = BTreeMap::new();
    if let Some(Attr::Dict(lmap)) = substance_op.attrs.get("labels") {
        for (k, v) in lmap {
            if let Attr::Str(s) = v {
                labels.insert(k.clone(), s.clone());
            }
        }
    }

    let mut canvas_w = 800.0;
    let mut canvas_h = 700.0;
    if let Some(canvas) = op_attr_dict(style_op, "canvas") {
        if let Some(w) = canvas.get("width").and_then(attr_f64) {
            if w.is_finite() && w > 0.0 {
                canvas_w = w;
            }
        }
        if let Some(h) = canvas.get("height").and_then(attr_f64) {
            if h.is_finite() && h > 0.0 {
                canvas_h = h;
            }
        }
    }
    let mut variation_name = None;
    if let Some(var) = op_attr_dict(style_op, "variation") {
        variation_name = map_str(var, "name").map(str::to_string);
    }

    let mut raw_ns: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    if let Some(program) = op_attr_dict(style_op, "program") {
        if let Some(Attr::Dict(ns_map)) = program.get("namespace_assignments") {
            for (ns, val) in ns_map {
                if let Attr::Dict(entries) = val {
                    let mut map = BTreeMap::new();
                    for (k, v) in entries {
                        if let Attr::Str(s) = v {
                            map.insert(k.clone(), s.clone());
                        }
                    }
                    raw_ns.insert(ns.clone(), map);
                }
            }
        }
    }
    let namespaces = eval_namespaces(&raw_ns, canvas_w, canvas_h);
    let rules = decode_rules(style_op);

    let mut constraints: Vec<String> = Vec::new();
    let mut objectives: Vec<String> = Vec::new();
    if let Some(opt) = optimize_op {
        if let Some(optimization) = op_attr_dict(opt, "optimization") {
            if let Some(arr) = map_array(optimization, "constraints") {
                constraints = string_array(arr);
            }
            if let Some(arr) = map_array(optimization, "objectives") {
                objectives = string_array(arr);
            }
        }
    }
    if constraints.is_empty() && objectives.is_empty() {
        for op in style_op
            .regions
            .iter()
            .flat_map(|r| r.ops.iter())
            .filter(|op| op.name == "penrose.style_rule")
        {
            if let Some(block) = op_attr_dict(op, "block") {
                if let Some(arr) = map_array(block, "ensure") {
                    constraints.extend(string_array(arr));
                }
                if let Some(arr) = map_array(block, "encourage") {
                    objectives.extend(string_array(arr));
                }
            }
        }
    }

    let mut objects: Vec<ObjectInst> = Vec::new();
    for (ty, names) in &decls {
        for name in names {
            let label = labels.get(name).cloned().unwrap_or_else(|| name.clone());
            objects.push(ObjectInst {
                var: name.clone(),
                type_name: ty.clone(),
                center: [0.0, 0.0],
                fields: BTreeMap::new(),
                label,
            });
        }
    }
    shared_placement_centers(&mut objects, &calls, canvas_w, canvas_h, &label_metrics)?;

    let mut pending: Vec<PendingDraw> = Vec::new();
    let mut next_shape = 0usize;
    let mut next_text = 0usize;
    let mut skipped: BTreeSet<String> = BTreeSet::new();

    // Phase 1: unconditional object rules.
    for obj_idx in 0..objects.len() {
        let obj_type = objects[obj_idx].type_name.clone();
        let matching: Vec<usize> = rules
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.where_pred.is_none()
                    && r.bindings.len() == 1
                    && is_subtype(&obj_type, &r.bindings[0].0, &hierarchy)
            })
            .map(|(i, _)| i)
            .collect();
        if matching.is_empty() {
            continue;
        }
        let mut locals: Vec<BTreeMap<String, Val>> = Vec::new();
        // Phase A: path assignments (centers/fields/local vars).
        for &ri in &matching {
            let rule = &rules[ri];
            let bind_var = rule.bindings[0].1.clone();
            let mut bindings = BTreeMap::new();
            bindings.insert(bind_var.clone(), obj_idx);
            let empty_extra: BTreeMap<String, BTreeMap<String, Val>> = BTreeMap::new();
            let mut local: BTreeMap<String, Val> = BTreeMap::new();
            for pa in &rule.paths {
                let value = {
                    let scope = EvalScope {
                        local: &local,
                        objects: &objects,
                        bindings: &bindings,
                        extra: &empty_extra,
                        namespaces: &namespaces,
                    };
                    eval_scope_expr(&pa.value, &scope)
                };
                let Some(v) = value else {
                    continue;
                };
                if pa.root == bind_var {
                    let key = if pa.field.is_empty() {
                        pa.root.clone()
                    } else {
                        pa.field.clone()
                    };
                    if key == "center" {
                        if let Some(pt) = val_to_point(&v) {
                            objects[obj_idx].center = pt;
                        }
                    }
                    objects[obj_idx].fields.insert(key, v);
                } else if pa.field.is_empty() {
                    local.insert(pa.root.clone(), v);
                } else {
                    local.insert(pa.root.clone(), v.clone());
                    local.insert(pa.path.clone(), v);
                }
            }
            let center_now = objects[obj_idx].center;
            objects[obj_idx].fields.insert(
                "center".to_string(),
                Val::Vec(vec![center_now[0], center_now[1]]),
            );
            locals.push(local);
        }
        // Phase B: shape instantiation with final object fields.
        for (mi, &ri) in matching.iter().enumerate() {
            let rule = &rules[ri];
            let bind_var = rule.bindings[0].1.clone();
            let mut bindings = BTreeMap::new();
            bindings.insert(bind_var.clone(), obj_idx);
            let empty_extra: BTreeMap<String, BTreeMap<String, Val>> = BTreeMap::new();
            let local = &locals[mi];
            let fallback_center = Some(objects[obj_idx].center);
            for sa in &rule.shapes {
                if sa.root != bind_var {
                    continue;
                }
                let outcome = {
                    let scope = EvalScope {
                        local,
                        objects: &objects,
                        bindings: &bindings,
                        extra: &empty_extra,
                        namespaces: &namespaces,
                    };
                    instantiate_shape(
                        &mut pending,
                        &mut next_shape,
                        &mut next_text,
                        &label_metrics,
                        sa,
                        &scope,
                        fallback_center,
                        None,
                        &mut skipped,
                    )
                };
                if let Some(ShapeOutcome::Center(pt)) = outcome {
                    if !sa.field.is_empty() {
                        objects[obj_idx]
                            .fields
                            .insert(format!("{}.center", sa.field), Val::Vec(vec![pt[0], pt[1]]));
                        objects[obj_idx]
                            .fields
                            .insert(sa.field.clone(), Val::Vec(vec![pt[0], pt[1]]));
                    }
                }
            }
        }
    }

    // Phase 2: conditional predicate rules (edges/relations).
    let obj_index_by_var: BTreeMap<String, usize> = objects
        .iter()
        .enumerate()
        .map(|(i, o)| (o.var.clone(), i))
        .collect();
    for (call_name, call_args) in &calls {
        for rule in &rules {
            let Some(wp) = &rule.where_pred else {
                continue;
            };
            if wp.name != *call_name || wp.args.len() != call_args.len() {
                continue;
            }
            let mut bindings = BTreeMap::new();
            let mut ok = true;
            for (j, actual) in call_args.iter().enumerate() {
                let param = &wp.args[j];
                let Some(binding_type) = rule
                    .bindings
                    .iter()
                    .find(|(_, var)| var == param)
                    .map(|(ty, _)| ty.clone())
                else {
                    ok = false;
                    break;
                };
                let Some(&obj_idx) = obj_index_by_var.get(actual) else {
                    ok = false;
                    break;
                };
                if !is_subtype(&objects[obj_idx].type_name, &binding_type, &hierarchy) {
                    ok = false;
                    break;
                }
                bindings.insert(param.clone(), obj_idx);
            }
            if !ok {
                continue;
            }
            if rule
                .bindings
                .iter()
                .any(|(_, var)| !bindings.contains_key(var))
            {
                continue;
            }
            let alias = wp.alias.clone();
            let mut extra: BTreeMap<String, BTreeMap<String, Val>> = BTreeMap::new();
            if let Some(a) = &alias {
                extra.insert(a.clone(), BTreeMap::new());
            }
            let mut local: BTreeMap<String, Val> = BTreeMap::new();
            let fallback_endpoints = if call_args.len() >= 2 {
                match (
                    obj_index_by_var.get(&call_args[0]),
                    obj_index_by_var.get(&call_args[1]),
                ) {
                    (Some(&a), Some(&b)) => Some((objects[a].center, objects[b].center)),
                    _ => None,
                }
            } else {
                None
            };
            for pa in &rule.paths {
                let value = {
                    let scope = EvalScope {
                        local: &local,
                        objects: &objects,
                        bindings: &bindings,
                        extra: &extra,
                        namespaces: &namespaces,
                    };
                    eval_scope_expr(&pa.value, &scope)
                };
                let Some(v) = value else {
                    continue;
                };
                if let Some(a) = &alias {
                    if &pa.root == a {
                        let key = if pa.field.is_empty() {
                            pa.root.clone()
                        } else {
                            pa.field.clone()
                        };
                        if let Some(fields) = extra.get_mut(a) {
                            fields.insert(key, v);
                        }
                        continue;
                    }
                }
                if let Some(&obj_idx) = bindings.get(&pa.root) {
                    let key = if pa.field.is_empty() {
                        pa.root.clone()
                    } else {
                        pa.field.clone()
                    };
                    if key == "center" {
                        if let Some(pt) = val_to_point(&v) {
                            objects[obj_idx].center = pt;
                        }
                    }
                    objects[obj_idx].fields.insert(key, v);
                } else if pa.field.is_empty() {
                    local.insert(pa.root.clone(), v);
                } else {
                    local.insert(pa.root.clone(), v.clone());
                    local.insert(pa.path.clone(), v);
                }
            }
            for sa in &rule.shapes {
                let valid_root = alias.as_ref().is_some_and(|a| &sa.root == a)
                    || bindings.contains_key(&sa.root);
                if !valid_root {
                    continue;
                }
                let fallback_center = bindings
                    .values()
                    .next()
                    .and_then(|&idx| objects.get(idx))
                    .map(|o| o.center);
                let outcome = {
                    let scope = EvalScope {
                        local: &local,
                        objects: &objects,
                        bindings: &bindings,
                        extra: &extra,
                        namespaces: &namespaces,
                    };
                    instantiate_shape(
                        &mut pending,
                        &mut next_shape,
                        &mut next_text,
                        &label_metrics,
                        sa,
                        &scope,
                        fallback_center,
                        fallback_endpoints,
                        &mut skipped,
                    )
                };
                if let Some(ShapeOutcome::Center(pt)) = outcome {
                    if let Some(a) = &alias {
                        if &sa.root == a && !sa.field.is_empty() {
                            if let Some(fields) = extra.get_mut(a) {
                                fields.insert(
                                    format!("{}.center", sa.field),
                                    Val::Vec(vec![pt[0], pt[1]]),
                                );
                            }
                        }
                    }
                    if let Some(&obj_idx) = bindings.get(&sa.root) {
                        if !sa.field.is_empty() {
                            objects[obj_idx].fields.insert(
                                format!("{}.center", sa.field),
                                Val::Vec(vec![pt[0], pt[1]]),
                            );
                        }
                    }
                }
            }
        }
    }

    let mut metadata_entries = vec![("frontend".to_string(), Attr::str(FRONTEND_ID))];
    if let Some(var) = variation_name {
        metadata_entries.push(("variation".to_string(), Attr::str(var)));
    }
    metadata_entries.push((
        "constraints".to_string(),
        Attr::Array(constraints.iter().cloned().map(Attr::str).collect()),
    ));
    metadata_entries.push((
        "objectives".to_string(),
        Attr::Array(objectives.iter().cloned().map(Attr::str).collect()),
    ));
    if !skipped.is_empty() {
        metadata_entries.push((
            "unsupported_shape_kinds".to_string(),
            Attr::Array(skipped.iter().cloned().map(Attr::str).collect()),
        ));
    }
    let metadata = dict_attr(metadata_entries);
    let diagram = pending_to_diagram_module(
        pending,
        canvas_w,
        canvas_h,
        metadata,
        style_op,
        &label_metrics,
    )?;
    let engine =
        crate::ir_lowering::layout_engine_for(crate::dialect_profile::DialectProfile::Graphviz)
            .ok_or_else(|| {
                FrontendError::new(
                    FRONTEND_ID,
                    "no layout engine compiled into this build for Penrose lowering",
                )
            })?;
    let diagram = VerifiedModule::verify(diagram).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("layout failed: invalid layout input: invalid diagram module: {details}"),
        )
    })?;
    crate::ir_lowering::lower_verified_diagram_module(
        &diagram,
        engine,
        &drawing_ir::layout_bridge::LayoutEngineOptions::default(),
    )
    .map(|lowered| lowered.draw_module)
    .map_err(|err| err.into_frontend_error(FRONTEND_ID))
}

trait OpSpanExt {
    fn with_span(self, span: Option<Span>) -> Self;
}

impl OpSpanExt for Operation {
    fn with_span(mut self, span: Option<Span>) -> Self {
        self.span = span;
        self
    }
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

    fn first_text_baseline(module: &Module) -> f64 {
        let scene = &module.ops[0];
        for op in &scene.regions[0].ops {
            if op.name == "draw.text"
                && let Some(Attr::Dict(layout)) = op.attrs.get("text_layout")
                && let Some(Attr::Float(y)) = layout.get("y")
            {
                return *y;
            }
        }
        panic!("no draw.text");
    }

    fn penrose_with_font_size(size: &str) -> Module {
        let src = format!(
            "--- domain ---\ntype T\n--- substance ---\nT x\n--- style ---\ncanvas {{ width = 200 height = 200 }}\nforall T x {{\n  shape x.t = Text {{\n    string: \"Hello\"\n    fontSize: \"{size}\"\n  }}\n}}\n"
        );
        let module = parse_penrose_bundle_to_module(&src).expect("penrose bundle");
        lower_penrose_to_draw(&module).expect("lower")
    }

    #[test]
    fn label_measurement_centers_text_by_font_size() {
        let small = penrose_with_font_size("12px");
        let big = penrose_with_font_size("40px");
        let small_y = first_text_baseline(&small);
        let big_y = first_text_baseline(&big);
        assert_ne!(small_y, big_y, "{small_y} == {big_y}");
    }
}
