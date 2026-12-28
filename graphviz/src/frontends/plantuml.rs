//! Real PlantUML TextFrontend (feature \`text-plantuml\`).
//!
//! Parses PlantUML/fence source text into a verified Drawing IR
//! (\`diagram.*\`) module.  The frontend is pure, zero-dependency and
//! deterministic: the same source always produces the same operation order,
//! ids and attributes.
//!
//! # Encoded diagram kinds
//!
//! Priority kinds are lowered to semantic diagram ops:
//! - class (fields, methods, members, relations, inheritance, packages)
//! - sequence (participants, messages, activations, notes, fragments)
//! - activity (start/stop, actions, branches, loops, partitions, notes)
//! - state (states, composite states, transitions, initial/final, notes)
//! - component/deployment (components, nodes, interfaces, dependencies,
//!   artifacts, databases, folders, queues, stacks, frames)
//! - usecase (actors, use cases, associations, include/extend, rectangles)
//! - object (instances, attributes, maps, links)
//! - er/entity (Chen entity/relationship and crow-foot ER entities/fields)
//! - archimate (archimate nodes/relations preserved in architecture/body)
//! - chart/pie (diagram.chart with categories/series)
//! - json/yaml/creole/def/math/latex (diagram.text)
//! - salt/packet tables (diagram.table)
//!
//! Every other recognized PlantUML diagram kind (the complete 29-kind matrix)
//! is still accepted and encoded as a verified \`plantuml.extension\` carrying
//! the canonical kind name, title/direction metadata and raw body.  The three
//! passthrough start tags (ditaa, jcckit, project) are preserved as
//! verified diagram extension payloads; unknown start tags return a structured
//! FrontendError.
//! with line/column span.
//!
//! # IR convention
//!
//! One root \`diagram.document\` (\`kind="plantuml"\`,
//! \`source_frontend="plantuml"\`) with a single body region containing
//! deterministic ops in this order: \`diagram.page\` (id \`page:0\`), clusters,
//! nodes, edges, tables, charts, texts, extensions.  Element ids are stable
//! positional ids (\`node:<n>\`, \`edge:<n>\`, \`cluster:<n>\`, ...), source
//! lines/columns are carried both in each op \`span\` and in its \`provenance\`
//! attribute, and rich kind-specific data lives in the schema's open
//! \`body\`/\`payload\` dicts plus typed semantic attrs (\`member\`, \`state\`,
//! \`activity\`, \`sequence\`, \`entity\`, \`architecture\`, \`note\`).
//!
//! A lightweight shared visual path is provided by
//! [\`materialize_draw_module\`]: it lowers any parsed PlantUML module into a
//! verified DrawIR \`draw.scene\` through the shared diagram -> layout -> draw
//! pipeline with the PlantUML profile and
//! connectors, which \`drawing_ir::render_svg\` renders to SVG.  This is a
//! semantic smoke/fallback materializer, not a replacement for the dedicated
//! Graphviz/sequence layout engines.

use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span, TextFrontend,
    Type, ValueId, VerifiedModule,
};
use std::collections::BTreeMap;

/// Canonical frontend id.
pub const FRONTEND_ID: &str = "plantuml";
/// Frontend aliases (fence/spelling variants).
pub const FRONTEND_ALIASES: &[&str] = &["puml"];
/// IR dialect family.
pub const FRONTEND_DIALECT: &str = "diagram";

/// The complete PlantUML 29-kind matrix covered by this frontend (priority
/// kinds are semantically lowered; the rest are preserved as verified
/// text/table/chart/extension IR).
pub const PLANTUML_KINDS: &[&str] = &[
    "class",
    "sequence",
    "activity",
    "state",
    "component",
    "usecase",
    "object",
    "timing",
    "erd",
    "gantt",
    "json",
    "yaml",
    "mindmap",
    "wbs",
    "nwdiag",
    "salt",
    "dot",
    "ebnf",
    "regex",
    "bpm",
    "board",
    "chronology",
    "chart",
    "pie",
    "hcl",
    "flow",
    "wire",
    "archimate",
    "packet",
];

/// PlantUML text -> Drawing IR frontend.
#[derive(Debug, Default, Clone, Copy)]
pub struct PlantUmlFrontend;

impl TextFrontend for PlantUmlFrontend {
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
        parse_source(source, options)
    }
}

/// Register the PlantUML frontend in an existing registry (atomic; returns a
/// structured error on id/alias conflict).
pub fn register_plantuml(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    registry.register(Box::new(PlantUmlFrontend))
}

/// Convenience: a fresh registry containing only the PlantUML frontend.
pub fn plantuml_registry() -> FrontendRegistry {
    let mut reg = FrontendRegistry::new();
    let _ = reg.register(Box::new(PlantUmlFrontend));
    reg
}

/// Parse PlantUML source with default options into a verified Drawing IR
/// module.
pub fn parse_plantuml_to_module(source: &str) -> Result<Module, FrontendError> {
    parse_source(source, &FrontendOptions::default()).map(VerifiedModule::into_module)
}

/// Parse PlantUML source with explicit options into a verified Drawing IR
/// module.
pub fn parse_plantuml_to_module_with_options(
    source: &str,
    options: &FrontendOptions,
) -> Result<Module, FrontendError> {
    parse_source(source, options).map(VerifiedModule::into_module)
}

fn parse_source(
    source: &str,
    _options: &FrontendOptions,
) -> Result<VerifiedModule<'static>, FrontendError> {
    let src = preprocess(source)?;
    let mut diagram = Diagram::new(src.kind.canonical());
    diagram.title = src.title.clone();
    diagram.direction = src.direction.clone();
    diagram.name = src.start_name.clone();
    diagram.monochrome = src.monochrome;
    diagram.skinparams = src.skinparams.clone();
    match src.kind {
        Kind::Class => parse_class(&src, &mut diagram)?,
        Kind::Sequence => parse_sequence(&src, &mut diagram)?,
        Kind::Activity => parse_activity(&src, &mut diagram)?,
        Kind::State => parse_state(&src, &mut diagram)?,
        Kind::Component => parse_component(&src, &mut diagram)?,
        Kind::UseCase => parse_usecase(&src, &mut diagram)?,
        Kind::Object => parse_object(&src, &mut diagram)?,
        Kind::ErdChen => parse_erd_chen(&src, &mut diagram)?,
        Kind::Erd => parse_erd(&src, &mut diagram)?,
        Kind::Archimate => parse_archimate(&src, &mut diagram)?,
        Kind::Chart => parse_chart(&src, &mut diagram, false)?,
        Kind::Pie => parse_chart(&src, &mut diagram, true)?,
        Kind::Json => add_text(
            &mut diagram,
            "json",
            src.raw_body.trim_end(),
            Some("json"),
            1,
        ),
        Kind::Yaml => add_text(
            &mut diagram,
            "yaml",
            src.raw_body.trim_end(),
            Some("yaml"),
            1,
        ),
        Kind::Creole => add_text(&mut diagram, "creole", src.raw_body.trim_end(), None, 1),
        Kind::Def => add_text(&mut diagram, "Def", &src.start_line_text, None, 1),
        Kind::Math => add_text(
            &mut diagram,
            "math",
            src.raw_body.trim_end(),
            Some("math"),
            1,
        ),
        Kind::Latex => add_text(
            &mut diagram,
            "latex",
            src.raw_body.trim_end(),
            Some("latex"),
            1,
        ),
        Kind::Salt => parse_salt_table(&src, &mut diagram)?,
        Kind::Packet => parse_packet_table(&src, &mut diagram)?,
        other => add_extension(
            &mut diagram,
            format!("plantuml.{}", other.canonical()),
            extension_payload(&src, other.canonical()),
        ),
    }
    let mut module = build_module(&diagram, &src);
    migrate_plantuml_payloads(&mut module.ops);
    VerifiedModule::verify(module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("plantuml frontend produced invalid Drawing IR: {details}"),
        )
    })
}

fn migrate_plantuml_payloads(ops: &mut [Operation]) {
    for op in ops {
        if let Some(Attr::Dict(mut body)) = op.attrs.remove("body") {
            let mut plantuml = BTreeMap::new();
            for (source, target) in [
                ("plantuml_key", "key"),
                ("plantuml_line", "line"),
                ("plantuml_from", "from"),
                ("plantuml_to", "to"),
                ("plantuml_kind", "kind"),
            ] {
                if let Some(value) = body.remove(source) {
                    plantuml.insert(target.to_string(), value);
                }
            }
            if !plantuml.is_empty() {
                op.attrs
                    .insert("plantuml".to_string(), Attr::Dict(plantuml));
            }
            if !body.is_empty() {
                op.attrs.insert("body".to_string(), Attr::Dict(body));
            }
        }
        for region in &mut op.regions {
            migrate_plantuml_payloads(&mut region.ops);
        }
    }
}

// ---------------------------------------------------------------------------
// Source preprocessing and kind inference
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Class,
    Sequence,
    Activity,
    State,
    Component,
    UseCase,
    Object,
    Timing,
    ErdChen,
    Erd,
    Gantt,
    Json,
    Yaml,
    Mindmap,
    Wbs,
    Nwdiag,
    Salt,
    Dot,
    Ebnf,
    Regex,
    Bpm,
    Board,
    Chronology,
    Chart,
    Pie,
    Hcl,
    Flow,
    Wire,
    Archimate,
    Packet,
    Creole,
    Def,
    Math,
    Latex,
    Git,
    Files,
    Ditaa,
    Jcckit,
    Project,
}

impl Kind {
    fn canonical(self) -> &'static str {
        match self {
            Kind::Class => "class",
            Kind::Sequence => "sequence",
            Kind::Activity => "activity",
            Kind::State => "state",
            Kind::Component => "component",
            Kind::UseCase => "usecase",
            Kind::Object => "object",
            Kind::Timing => "timing",
            Kind::ErdChen | Kind::Erd => "erd",
            Kind::Gantt => "gantt",
            Kind::Json => "json",
            Kind::Yaml => "yaml",
            Kind::Mindmap => "mindmap",
            Kind::Wbs => "wbs",
            Kind::Nwdiag => "nwdiag",
            Kind::Salt => "salt",
            Kind::Dot => "dot",
            Kind::Ebnf => "ebnf",
            Kind::Regex => "regex",
            Kind::Bpm => "bpm",
            Kind::Board => "board",
            Kind::Chronology => "chronology",
            Kind::Chart => "chart",
            Kind::Pie => "pie",
            Kind::Hcl => "hcl",
            Kind::Flow => "flow",
            Kind::Wire => "wire",
            Kind::Archimate => "archimate",
            Kind::Packet => "packet",
            Kind::Creole => "creole",
            Kind::Def => "def",
            Kind::Math => "math",
            Kind::Latex => "latex",
            Kind::Git => "git",
            Kind::Files => "files",
            Kind::Ditaa => "ditaa",
            Kind::Jcckit => "jcckit",
            Kind::Project => "project",
        }
    }
}

#[derive(Clone, Debug)]
struct Line {
    no: u32,
    text: String,
    parallel: bool,
}

impl Line {
    fn trimmed(&self) -> &str {
        self.text.trim()
    }

    fn col(&self) -> u32 {
        self.text.chars().take_while(|c| c.is_whitespace()).count() as u32 + 1
    }
}

struct Source {
    lines: Vec<Line>,
    raw_body: String,
    title: Option<String>,
    direction: Option<String>,
    start_name: Option<String>,
    start_line_text: String,
    kind: Kind,
    start_line: u32,
    monochrome: bool,
    skinparams: BTreeMap<String, String>,
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let chars: Vec<char> = css.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if i + 1 < chars.len() && chars[i] == '/' && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(chars.len());
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn flush_style_declaration(
    buf: &str,
    stack: &[String],
    skinparams: &mut BTreeMap<String, String>,
) {
    let decl = buf.trim();
    if decl.is_empty() || stack.is_empty() {
        return;
    }
    let (key, value) = if let Some((key, value)) = decl.split_once(':') {
        (key.trim(), value.trim())
    } else if let Some((key, value)) = decl.split_once(char::is_whitespace) {
        (key.trim(), value.trim())
    } else {
        return;
    };
    if key.is_empty() || value.is_empty() {
        return;
    }
    let path = stack.join("/");
    skinparams.insert(
        format!("__style:{path}:{}", key.to_ascii_lowercase()),
        value.to_string(),
    );
}

fn parse_style_block(css: &str, skinparams: &mut BTreeMap<String, String>) {
    let cleaned = strip_css_comments(css);
    let mut stack: Vec<String> = Vec::new();
    let mut buf = String::new();
    for ch in cleaned.chars() {
        match ch {
            '{' => {
                let selector = buf.trim().to_ascii_lowercase();
                buf.clear();
                stack.push(selector);
            }
            '}' => {
                flush_style_declaration(&buf, &stack, skinparams);
                buf.clear();
                stack.pop();
            }
            ';' | '\n' | '\r' => {
                flush_style_declaration(&buf, &stack, skinparams);
                buf.clear();
            }
            _ => buf.push(ch),
        }
    }
    flush_style_declaration(&buf, &stack, skinparams);
}

fn line_err(line: &Line, message: impl Into<String>) -> FrontendError {
    FrontendError::at(
        FRONTEND_ID,
        message,
        Span {
            file: None,
            line: line.no,
            column: line.col(),
        },
    )
}

fn pos_err(line: u32, column: u32, message: impl Into<String>) -> FrontendError {
    FrontendError::at(
        FRONTEND_ID,
        message,
        Span {
            file: None,
            line,
            column,
        },
    )
}

fn classify_start_tag(tag: &str) -> Option<Option<Kind>> {
    let lower = tag.to_ascii_lowercase();
    let kind = match lower.as_str() {
        "@startuml" => None,
        "@startchen" => Some(Kind::ErdChen),
        "@startmindmap" => Some(Kind::Mindmap),
        "@startwbs" => Some(Kind::Wbs),
        "@startgantt" => Some(Kind::Gantt),
        "@startjson" => Some(Kind::Json),
        "@startyaml" => Some(Kind::Yaml),
        "@startsalt" => Some(Kind::Salt),
        "@startdot" => Some(Kind::Dot),
        "@startebnf" => Some(Kind::Ebnf),
        "@startregex" => Some(Kind::Regex),
        "@startbpm" => Some(Kind::Bpm),
        "@startboard" => Some(Kind::Board),
        "@startchronology" => Some(Kind::Chronology),
        "@startchart" => Some(Kind::Chart),
        "@startpie" => Some(Kind::Pie),
        "@starthcl" => Some(Kind::Hcl),
        "@startflow" => Some(Kind::Flow),
        "@startwire" => Some(Kind::Wire),
        "@startpacket" => Some(Kind::Packet),
        "@startnwdiag" => Some(Kind::Nwdiag),
        "@starttiming" => Some(Kind::Timing),
        "@startarchimate" => Some(Kind::Archimate),
        "@startcreole" => Some(Kind::Creole),
        "@startdef" => Some(Kind::Def),
        "@startmath" => Some(Kind::Math),
        "@startlatex" => Some(Kind::Latex),
        "@startgit" => Some(Kind::Git),
        "@startfiles" => Some(Kind::Files),
        "@startditaa" => Some(Kind::Ditaa),
        "@startjcckit" => Some(Kind::Jcckit),
        "@startproject" => Some(Kind::Project),
        _ => return None,
    };
    Some(kind)
}

struct SimpleMacro {
    params: Vec<String>,
    body: Vec<String>,
}

fn macro_definition_header(trimmed: &str) -> Option<(String, Vec<String>)> {
    let lower = trimmed.to_ascii_lowercase();
    let prefix = [
        "!unquoted procedure ",
        "!procedure ",
        "!function ",
        "!definelong ",
    ]
    .into_iter()
    .find(|prefix| lower.starts_with(prefix))?;
    let rest = trimmed[prefix.len()..].trim();
    let name_end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))
        .unwrap_or(rest.len());
    if name_end == 0 {
        return None;
    }
    let name = rest[..name_end].to_string();
    let after = rest[name_end..].trim_start();
    let params = if let Some(open) = after.strip_prefix('(') {
        let close = open.find(')')?;
        open[..close]
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    Some((name, params))
}

fn is_macro_end(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    [
        "!endfunction",
        "!endprocedure",
        "!enddefinelong",
        "!end function",
        "!end procedure",
        "!end definelong",
    ]
    .iter()
    .any(|end| lower.starts_with(end))
}

fn macro_param_reference(rest: &str, params: &[String]) -> Option<usize> {
    for (index, param) in params.iter().enumerate() {
        if let Some(tail) = rest.strip_prefix(param.as_str()) {
            if !tail
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Some(index);
            }
        }
    }
    None
}

fn macro_body_is_simple(params: &[String], body: &[String]) -> bool {
    if body.is_empty() {
        return false;
    }
    for line in body {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('!') || trimmed.contains('%') {
            return false;
        }
        let mut rest = trimmed;
        while let Some(pos) = rest.find('$') {
            rest = &rest[pos..];
            if macro_param_reference(rest, params).is_none() {
                return false;
            }
            let param_len = params
                .iter()
                .enumerate()
                .find_map(|(index, param)| {
                    let tail = rest.strip_prefix(param.as_str())?;
                    (!tail
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_'))
                    .then_some((index, param.len()))
                })
                .map(|(_, len)| len)
                .unwrap_or(1);
            rest = &rest[param_len..];
        }
    }
    true
}

fn split_macro_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut depth = 0i32;
    for ch in text.chars() {
        if let Some(q) = quote {
            current.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                quote = Some(ch);
                current.push(ch);
            }
            '(' | '[' | '{' => {
                depth += 1;
                current.push(ch);
            }
            ')' | ']' | '}' => {
                depth -= 1;
                current.push(ch);
            }
            ',' if depth == 0 => {
                args.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() || !args.is_empty() {
        args.push(current.trim().to_string());
    }
    args
}

fn substitute_macro_line(line: &str, params: &[String], args: &[String]) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(pos) = rest.find('$') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        if let Some(index) = macro_param_reference(rest, params) {
            out.push_str(&args[index]);
            rest = &rest[params[index].len()..];
        } else {
            out.push('$');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn expand_macro_call(
    raw_lines: &[String],
    idx: usize,
    body_end: usize,
    macros: &BTreeMap<String, SimpleMacro>,
) -> Option<(usize, Vec<String>)> {
    let trimmed = raw_lines[idx].trim();
    if !trimmed.starts_with('$') || macros.is_empty() {
        return None;
    }
    let ident_end = trimmed
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))
        .unwrap_or(trimmed.len());
    let name = trimmed[..ident_end].to_string();
    let macro_def = macros.get(&name)?;
    let mut joined = trimmed.to_string();
    let mut next = idx + 1;
    while joined.trim_end().ends_with('\\') && next < body_end {
        let prefix = joined.trim_end().trim_end_matches('\\');
        joined = format!("{}{}", prefix, raw_lines[next].trim());
        next += 1;
    }
    let after_name = &joined[ident_end..];
    let after_trim = after_name.trim();
    let raw_args = if let Some(inner) = after_trim.strip_prefix('(') {
        let close = inner.rfind(')')?;
        &inner[..close]
    } else if after_name.trim().is_empty() && macro_def.params.is_empty() {
        ""
    } else {
        return None;
    };
    let args = if raw_args.trim().is_empty() {
        Vec::new()
    } else {
        split_macro_args(raw_args)
    };
    if args.len() != macro_def.params.len() {
        return None;
    }
    let expanded = macro_def
        .body
        .iter()
        .map(|line| substitute_macro_line(line, &macro_def.params, &args))
        .collect();
    Some((next, expanded))
}

fn parse_bare_preproc_var(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix('!')?.trim_start();
    let (name, value) = rest.split_once('=')?;
    let name = name.trim();
    if name.is_empty()
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || name.chars().next().is_some_and(|c| c.is_ascii_digit())
    {
        return None;
    }
    let value = value.trim();
    let value = if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        &value[1..value.len() - 1]
    } else {
        value
    };
    Some((name.to_string(), value.to_string()))
}

fn substitute_bare_preproc_vars(line: &str, vars: &BTreeMap<String, String>) -> String {
    if vars.is_empty() {
        return line.to_string();
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_alphanumeric() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            if let Some(value) = vars.get(&ident) {
                out.push_str(value);
            } else {
                out.push_str(&ident);
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn extract_sprite_definitions(
    raw_lines: &mut [String],
    body_start: usize,
    body_end: usize,
) -> BTreeMap<String, String> {
    let mut sprites = BTreeMap::new();
    let start = body_start.min(raw_lines.len());
    let end = body_end.min(raw_lines.len());
    let mut i = start;
    while i < end {
        let trimmed = raw_lines[i].trim();
        if trimmed.starts_with('\'') || trimmed.starts_with("/'") {
            i += 1;
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if !lower.starts_with("sprite ") {
            i += 1;
            continue;
        }
        let rest = trimmed["sprite ".len()..].trim();
        let rest = rest.strip_prefix('$').unwrap_or(rest);
        let Some(svg_start) = rest.find("<svg") else {
            i += 1;
            continue;
        };
        let name = rest[..svg_start].trim().to_ascii_lowercase();
        if name.is_empty() {
            i += 1;
            continue;
        }
        let mut svg = rest[svg_start..].to_string();
        let first = i;
        while !svg.contains("</svg>") && i + 1 < end {
            i += 1;
            svg.push('\n');
            svg.push_str(&raw_lines[i]);
        }
        if let Some(end_pos) = svg.find("</svg>") {
            svg.truncate(end_pos + "</svg>".len());
        }
        for line in &mut raw_lines[first..=i] {
            line.clear();
        }
        sprites.insert(name, svg);
        i += 1;
    }
    sprites
}

fn expand_simple_macros(raw_lines: &[String], body_start: usize, body_end: usize) -> Vec<String> {
    let mut macros: BTreeMap<String, SimpleMacro> = BTreeMap::new();
    let mut out = Vec::with_capacity(raw_lines.len());
    let start = body_start.min(raw_lines.len());
    out.extend_from_slice(&raw_lines[..start]);
    let end = body_end.min(raw_lines.len());
    let mut i = start;
    let mut vars: BTreeMap<String, String> = BTreeMap::new();
    while i < end {
        let trimmed = raw_lines[i].trim();
        if trimmed.starts_with('!')
            && let Some((name, value)) = parse_bare_preproc_var(trimmed)
        {
            vars.insert(name, value);
            out.push(raw_lines[i].clone());
            i += 1;
            continue;
        }
        if let Some((name, params)) = macro_definition_header(trimmed) {
            let mut j = i + 1;
            let mut body = Vec::new();
            while j < end && !is_macro_end(raw_lines[j].trim()) {
                body.push(raw_lines[j].clone());
                j += 1;
            }
            if j < end && macro_body_is_simple(&params, &body) {
                macros.insert(name, SimpleMacro { params, body });
                i = j + 1;
                continue;
            }
        }
        if let Some((consumed, expanded)) = expand_macro_call(raw_lines, i, end, &macros) {
            out.extend(expanded);
            i = consumed;
            continue;
        }
        out.push(substitute_bare_preproc_vars(&raw_lines[i], &vars));
        i += 1;
    }
    out.extend_from_slice(&raw_lines[end..]);
    out
}

fn preprocess(source: &str) -> Result<Source, FrontendError> {
    let mut raw_lines: Vec<String> = source
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    let mut first_line = String::new();
    let mut first_idx = 0usize;
    let mut in_comment = false;
    for (idx, raw) in raw_lines.iter().enumerate() {
        let mut text = raw.as_str();
        if idx == 0 {
            text = text.strip_prefix('\u{feff}').unwrap_or(text);
            first_line = text.to_string();
        }
        let t = text.trim();
        if in_comment {
            if t.contains("'/") {
                in_comment = false;
            }
            continue;
        }
        if t.contains("/'") && !t.contains("'/") {
            in_comment = true;
            continue;
        }
        if t.is_empty() || t.starts_with('\'') || t.contains("/'") {
            continue;
        }
        first_idx = idx;
        break;
    }
    let _ = &first_line;
    let mut body_start = 0usize;
    let mut body_end = raw_lines.len();
    let mut kind: Option<Kind> = None;
    let mut start_name: Option<String> = None;
    let mut start_line = 1u32;
    let mut start_line_text = String::new();

    if let Some(raw_first) = raw_lines.get(first_idx) {
        let text = if first_idx == 0 {
            raw_first.strip_prefix('\u{feff}').unwrap_or(raw_first)
        } else {
            raw_first
        };
        let t = text.trim();
        let lower_t = t.to_ascii_lowercase();
        if lower_t.starts_with("@start") {
            start_line = (first_idx + 1) as u32;
            start_line_text = t.trim().to_string();
            let mut parts = t.splitn(2, char::is_whitespace);
            let tag = parts.next().unwrap_or("").to_string();
            let rest = parts.next().unwrap_or("").trim();
            if !rest.is_empty() {
                start_name = Some(unquote(rest));
            }
            let lower_tag = tag.to_ascii_lowercase();
            let base_tag = lower_tag
                .split('(')
                .next()
                .unwrap_or(&lower_tag)
                .to_string();
            let Some(classified) = classify_start_tag(&base_tag) else {
                return Err(pos_err(
                    start_line,
                    line_col(text),
                    format!("unknown PlantUML start tag '{tag}'"),
                ));
            };
            kind = classified;
            body_start = first_idx + 1;
            let mut j = body_start;
            while j < raw_lines.len() {
                let lt = raw_lines[j].trim().to_ascii_lowercase();
                if lt.starts_with("@end") {
                    body_end = j;
                    break;
                }
                j += 1;
            }
        } else if lower_t.starts_with("@end") {
            return Err(pos_err(
                (first_idx + 1) as u32,
                line_col(text),
                format!(
                    "unexpected PlantUML end directive '{}'",
                    t.split_whitespace().next().unwrap_or(t)
                ),
            ));
        }
    }

    let tail_len = raw_lines.len().saturating_sub(body_end);
    raw_lines = expand_simple_macros(&raw_lines, body_start, body_end);
    body_end = raw_lines.len().saturating_sub(tail_len);
    let sprite_defs = extract_sprite_definitions(&mut raw_lines, body_start, body_end);
    let raw_body =
        raw_lines[body_start.min(raw_lines.len())..body_end.min(raw_lines.len())].join("\n");
    let mut lines: Vec<Line> = Vec::new();
    let mut title: Option<String> = None;
    let mut direction: Option<String> = None;
    let mut monochrome = false;
    let mut skinparams: BTreeMap<String, String> = BTreeMap::new();
    let mut i = body_start;
    let mut in_block_comment = false;
    let mut in_style = false;
    let mut style_css = String::new();
    let mut in_skinparam_block = false;
    let mut skinparam_block_prefix = String::new();
    let mut skip_until: Option<String> = None;
    while i < body_end {
        let raw_stripped: Option<String> = {
            let t0 = raw_lines[i].trim_start();
            if t0.starts_with('&') {
                let amp = raw_lines[i].find('&').unwrap_or(0);
                let mut tmp = raw_lines[i].clone();
                tmp.remove(amp);
                Some(tmp)
            } else {
                None
            }
        };
        let parallel_line = raw_stripped.is_some();
        let raw = raw_stripped.as_ref().unwrap_or(&raw_lines[i]);
        let no = (i + 1) as u32;
        let trim_all = raw.trim();
        let lower = trim_all.to_ascii_lowercase();
        if let Some(end_token) = skip_until.clone() {
            let normalized = if end_token == "}" {
                lower.starts_with('}')
            } else {
                lower.starts_with(&end_token)
            };
            if normalized {
                skip_until = None;
            }
            i += 1;
            continue;
        }
        if in_block_comment {
            if trim_all.contains("'/") {
                in_block_comment = false;
            }
            i += 1;
            continue;
        }
        if trim_all.contains("/'") {
            if !trim_all.contains("'/") {
                in_block_comment = true;
            }
            i += 1;
            continue;
        }
        if in_style {
            if let Some(close) = lower.find("</style>") {
                style_css.push_str(&raw[..close.min(raw.len())]);
                parse_style_block(&style_css, &mut skinparams);
                style_css.clear();
                in_style = false;
            } else {
                style_css.push_str(raw);
                style_css.push('\n');
            }
            i += 1;
            continue;
        }
        if let Some(open) = lower.find("<style") {
            let after_open = lower[open..]
                .find('>')
                .map(|offset| open + offset + 1)
                .unwrap_or(raw.len());
            if let Some(close) = lower[after_open..].find("</style>") {
                style_css.push_str(&raw[after_open..after_open + close]);
                parse_style_block(&style_css, &mut skinparams);
                style_css.clear();
            } else {
                style_css.push_str(&raw[after_open..]);
                style_css.push('\n');
                in_style = true;
            }
            i += 1;
            continue;
        }
        if trim_all.is_empty() || trim_all.starts_with('\'') {
            i += 1;
            continue;
        }
        if lower.starts_with("@startboard") {
            kind = Some(Kind::Board);
            i += 1;
            continue;
        }
        if lower.starts_with("@start") || lower.starts_with("@end") {
            i += 1;
            continue;
        }
        if trim_all.starts_with('!') {
            if lower.starts_with("!pragma teoz") && lower.contains("true") {
                skinparams.insert("__teoz".to_string(), "true".to_string());
            }
            if lower.starts_with("!theme") {
                let name = trim_all["!theme".len()..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if name == "plain" {
                    for (key, value) in [
                        ("backgroundcolor", "white"),
                        ("defaultfontname", "Verdana"),
                        ("defaultmonospacedfontname", "Courier"),
                        ("linethickness", "1"),
                        ("linecolor", "black"),
                        ("root.margin", "5"),
                        ("participantpadding", "10"),
                        ("sequencelifelinebordercolor", "black"),
                        ("sequencearrowcolor", "black"),
                        ("shadowing", "false"),
                        ("useBetaStyle", "true"),
                    ] {
                        skinparams
                            .entry(key.to_string())
                            .or_insert_with(|| value.to_string());
                    }
                }
            }
            if lower.starts_with("!function") {
                skip_until = Some("!endfunction".to_string());
            } else if lower.starts_with("!procedure") {
                skip_until = Some("!endprocedure".to_string());
            } else if lower.starts_with("!definelong") {
                skip_until = Some("!enddefinelong".to_string());
            }
            i += 1;
            continue;
        }
        if in_skinparam_block {
            if trim_all.starts_with('}') {
                in_skinparam_block = false;
                skinparam_block_prefix.clear();
                i += 1;
                continue;
            }
            if let Some((key, value)) = trim_all.split_once(char::is_whitespace) {
                let key = key.trim();
                let value = value.trim();
                if !key.is_empty() && !value.is_empty() && !key.starts_with('\'') {
                    let full_key = if skinparam_block_prefix.is_empty() {
                        key.to_string()
                    } else {
                        format!("{}{}", skinparam_block_prefix, key)
                    };
                    skinparams.insert(full_key, value.to_string());
                }
            }
            i += 1;
            continue;
        }
        if lower.starts_with("skinparam") {
            if let Some(value) = lower.strip_prefix("skinparam monochrome") {
                let value = value.trim();
                monochrome = value == "true";
            }
            let rest = trim_all["skinparam".len()..].trim();
            if rest.contains('{') {
                if !rest.contains('}') {
                    skinparam_block_prefix = rest
                        .split('{')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    in_skinparam_block = true;
                }
            } else if !rest.is_empty()
                && let Some((key, value)) = rest.split_once(char::is_whitespace)
                && !value.trim().is_empty()
            {
                skinparams.insert(key.trim().to_string(), value.trim().to_string());
            }
            i += 1;
            continue;
        }
        if lower.starts_with("sprite ") {
            if lower.contains("<svg") && !lower.contains("</svg>") {
                skip_until = Some("</svg>".to_string());
            } else if trim_all.contains('{') && !trim_all.contains('}') {
                skip_until = Some("}".to_string());
            }
            i += 1;
            continue;
        }
        if lower == "hide footbox" || lower.starts_with("hide footbox ") {
            skinparams.insert("__hide_footbox".to_string(), "true".to_string());
            i += 1;
            continue;
        }
        if lower == "show footbox" || lower.starts_with("show footbox ") {
            skinparams.insert("__hide_footbox".to_string(), "false".to_string());
            i += 1;
            continue;
        }
        if let Some(rest) = lower.strip_prefix("skin ") {
            if rest.trim() == "rose" {
                for (key, value) in [
                    ("sequencelifelinebordercolor", "#A80036"),
                    ("participant.bordercolor", "#A80036"),
                    ("participantbordercolor", "#A80036"),
                    ("sequence.bordercolor", "#A80036"),
                    ("notebordercolor", "#A80036"),
                    ("sequencegroupbordercolor", "#A80036"),
                    ("participantbackgroundcolor", "#FEFECE"),
                    ("participant.backgroundcolor", "#FEFECE"),
                    ("notebackgroundcolor", "#FBFB77"),
                    ("root.linethickness", "1"),
                    ("participant.linethickness", "1.5"),
                    ("_skin_rose", "true"),
                    ("__delta_shadow", "4"),
                ] {
                    skinparams.insert(key.to_string(), value.to_string());
                }
            }
            i += 1;
            continue;
        }
        if lower == "hide"
            || lower.starts_with("hide ")
            || lower == "show"
            || lower.starts_with("show ")
            || lower == "scale"
            || lower.starts_with("scale ")
            || lower == "allowmixing"
            || lower.starts_with("set separator")
            || lower.starts_with("pragma ")
            || lower.starts_with("skin ")
            || lower.starts_with("printscale ")
        {
            i += 1;
            continue;
        }
        if trim_all.starts_with('$') {
            let mut balance = 0i32;
            let mut j = i;
            let mut opened = false;
            while j < body_end {
                let lt = raw_lines[j].trim();
                for ch in lt.chars() {
                    if ch == '(' {
                        balance += 1;
                        opened = true;
                    } else if ch == ')' {
                        balance -= 1;
                    }
                }
                let cont = lt.ends_with('\\');
                if !opened || (balance <= 0 && !cont) {
                    break;
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        if lower == "left to right direction" {
            direction = Some("LR".to_string());
            i += 1;
            continue;
        }
        if lower == "top to bottom direction" {
            direction = Some("TB".to_string());
            i += 1;
            continue;
        }
        if lower.starts_with("title") && (lower == "title" || trim_all.starts_with("title ")) {
            let rest = trim_all[5..].trim();
            if !rest.is_empty() {
                title = Some(rest.trim_matches('"').to_string());
            } else if let Some(end_idx) =
                find_end_directive(&raw_lines, i + 1, body_end, &["end title"])
            {
                title = Some(
                    raw_lines[i + 1..end_idx]
                        .iter()
                        .map(|s| s.trim())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                i = end_idx + 1;
                continue;
            }
            i += 1;
            continue;
        }
        if lower.starts_with("caption") && (lower == "caption" || trim_all.starts_with("caption "))
        {
            let rest = trim_all["caption".len()..].trim();
            if !rest.is_empty() {
                skinparams.insert(
                    "__meta:caption".to_string(),
                    rest.trim_matches('"').to_string(),
                );
            } else if let Some(end_idx) =
                find_end_directive(&raw_lines, i + 1, body_end, &["end caption", "endcaption"])
            {
                let content = raw_lines[i + 1..end_idx]
                    .iter()
                    .map(|line| line.trim())
                    .collect::<Vec<_>>()
                    .join("\n");
                if !content.is_empty() {
                    skinparams.insert("__meta:caption".to_string(), content);
                }
                i = end_idx + 1;
                continue;
            }
            i += 1;
            continue;
        }
        if (lower.starts_with("legend") && (lower == "legend" || trim_all.starts_with("legend ")))
            || (lower.starts_with("header")
                && (lower == "header" || trim_all.starts_with("header ")))
            || (lower.starts_with("footer")
                && (lower == "footer" || trim_all.starts_with("footer ")))
        {
            let kw = if lower.starts_with("legend") {
                "legend"
            } else if lower.starts_with("header") {
                "header"
            } else {
                "footer"
            };
            let rest_trim = trim_all[kw.len()..].trim();
            let rest = rest_trim.to_ascii_lowercase();
            let positional = rest.is_empty()
                || matches!(
                    rest.as_str(),
                    "left" | "right" | "center" | "top" | "bottom"
                )
                || rest == "{";
            if positional {
                if rest == "{" {
                    if let Some(end_idx) = find_matching_brace_line(&raw_lines, i + 1, body_end) {
                        let content = raw_lines[i + 1..end_idx]
                            .iter()
                            .map(|line| line.trim())
                            .collect::<Vec<_>>()
                            .join("\n");
                        if !content.is_empty() {
                            skinparams.insert(format!("__meta:{kw}"), content);
                        }
                        i = end_idx + 1;
                        continue;
                    }
                } else {
                    let ends = [format!("end{kw}"), format!("end {kw}")];
                    let refs: Vec<&str> = ends.iter().map(String::as_str).collect();
                    if let Some(end_idx) = find_end_directive(&raw_lines, i + 1, body_end, &refs) {
                        let content = raw_lines[i + 1..end_idx]
                            .iter()
                            .map(|line| line.trim())
                            .collect::<Vec<_>>()
                            .join("\n");
                        if !content.is_empty() {
                            skinparams.insert(format!("__meta:{kw}"), content);
                        }
                        i = end_idx + 1;
                        continue;
                    }
                }
            } else {
                skinparams.insert(
                    format!("__meta:{kw}"),
                    rest_trim.trim_matches('"').to_string(),
                );
            }
            i += 1;
            continue;
        }
        if let Some(open) = trim_all.find('(') {
            let head = trim_all.get(..open).unwrap_or("").trim();
            if !head.is_empty()
                && head.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                && head.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && trim_all.trim_end().ends_with(')')
                || (trim_all.trim_end().ends_with('{')
                    && !head.is_empty()
                    && head.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    && head.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            {
                if trim_all.trim_end().ends_with('{') && !trim_all.trim_end().ends_with('}') {
                    skip_until = Some("}".to_string());
                }
                i += 1;
                continue;
            }
        }
        let mut combined = raw.clone();
        let mut balance = bracket_balance(trim_all);
        let mut j = i + 1;
        while balance > 0 && j < body_end {
            combined.push('\n');
            combined.push_str(&raw_lines[j]);
            balance += bracket_balance(raw_lines[j].trim());
            j += 1;
        }
        lines.push(Line {
            no,
            text: combined,
            parallel: parallel_line,
        });
        i = if balance > 0 { j } else { j };
    }

    let final_kind = match kind {
        Some(k) => k,
        None => infer_uml_kind(&lines),
    };
    for (name, svg) in sprite_defs {
        skinparams.insert(format!("__sprite:{name}"), svg);
    }
    Ok(Source {
        lines,
        raw_body,
        title,
        direction,
        start_name,
        start_line_text,
        kind: final_kind,
        start_line,
        monochrome,
        skinparams,
    })
}

fn sequence_arrow_bracket_open(chars: &[char], index: usize) -> bool {
    let mut j = index + 1;
    if matches!(chars.get(j), Some('o' | 'x' | 'X')) {
        j += 1;
    }
    matches!(chars.get(j), Some('-' | '<' | '>' | '/' | '\\' | '?'))
}

fn sequence_arrow_bracket_close(chars: &[char], index: usize) -> bool {
    if index == 0 {
        return false;
    }
    let mut j = index - 1;
    if matches!(chars[j], 'o' | 'x' | 'X') && j > 0 {
        j -= 1;
    }
    matches!(chars[j], '-' | '<' | '>' | '/' | '\\' | '?')
}

fn bracket_balance(text: &str) -> i32 {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escape = false;
    let chars: Vec<char> = text.chars().collect();
    for (index, &ch) in chars.iter().enumerate() {
        if escape {
            escape = false;
            continue;
        }
        if let Some(q) = quote {
            if ch == '\\' {
                escape = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '[' if !sequence_arrow_bracket_open(&chars, index) => depth += 1,
            ']' if !sequence_arrow_bracket_close(&chars, index) => depth -= 1,
            _ => {}
        }
    }
    depth
}

fn line_col(text: &str) -> u32 {
    text.chars().take_while(|c| c.is_whitespace()).count() as u32 + 1
}

fn find_end_directive(
    lines: &[String],
    start: usize,
    end: usize,
    tokens: &[&str],
) -> Option<usize> {
    for (offset, line) in lines[start..end].iter().enumerate() {
        let lower = line.trim().to_ascii_lowercase();
        if tokens.iter().any(|tok| lower.starts_with(tok)) {
            return Some(start + offset);
        }
    }
    None
}

fn find_matching_brace_line(lines: &[String], start: usize, end: usize) -> Option<usize> {
    for (offset, line) in lines[start..end].iter().enumerate() {
        if line.trim().starts_with('}') {
            return Some(start + offset);
        }
    }
    None
}

fn infer_uml_kind(lines: &[Line]) -> Kind {
    let mut has_er_arrow = false;
    let mut has_activity_action = false;
    let mut has_usecase = false;
    let mut has_state = false;
    let mut has_object = false;
    let mut has_class = false;
    let mut has_component = false;
    let mut has_sequence_decl = false;
    let mut has_sequence_message = false;
    let mut has_timing = false;
    let mut has_archimate = false;
    let mut has_erd_entity_field = false;
    for line in lines {
        let t = line.trimmed();
        let lower = t.to_ascii_lowercase();
        if lower.starts_with("archimate ") {
            has_archimate = true;
        }
        if lower.starts_with("robust ")
            || lower.starts_with("concise ")
            || lower.starts_with("clock ")
            || lower.starts_with("binary ")
            || lower.starts_with("analog ")
        {
            has_timing = true;
        }
        if (t.starts_with('@') && lower.contains(" is "))
            || lower.contains(" <-> ") && lower.starts_with('@')
        {
            has_timing = true;
        }
        if contains_er_arrow(t) {
            has_er_arrow = true;
        }
        if t.starts_with(':') && t.ends_with(';') {
            has_activity_action = true;
        }
        if (t.starts_with("(*)") || t.starts_with('"'))
            && (t.contains("-->") || t.contains("->"))
            && split_label_quoted(t).1.is_none()
        {
            has_activity_action = true;
        }
        if matches!(
            lower.as_str(),
            "start" | "stop" | "fork" | "split" | "detach" | "kill"
        ) || lower.starts_with("fork ")
            || lower.starts_with("split ")
            || lower.starts_with("partition ")
            || lower.starts_with("if (")
            || lower.starts_with("if(")
            || lower.starts_with("while (")
            || lower.starts_with("while(")
        {
            has_activity_action = true;
        }
        if lower.starts_with("usecase ")
            || lower.starts_with("usecase\"")
            || lower.starts_with("((")
        {
            has_usecase = true;
        }
        if t.starts_with(':') && t.ends_with(':') && t.len() > 2 {
            has_usecase = true;
        }
        if (t.starts_with('(') && !t.starts_with("()"))
            && t.contains(')')
            && !contains_relation_arrow(t)
        {
            has_usecase = true;
        }
        if lower.starts_with("state ") || t.contains("[*]") {
            has_state = true;
        }
        if lower.starts_with("object ")
            || (lower.starts_with("map ") && !contains_relation_arrow(t))
            || lower.starts_with("map\"")
        {
            has_object = true;
        }
        let first = lower.split_whitespace().next().unwrap_or("");
        if matches!(
            first,
            "class"
                | "interface"
                | "enum"
                | "annotation"
                | "struct"
                | "exception"
                | "metaclass"
                | "entity"
        ) || lower.starts_with("abstract class")
            || lower.starts_with("abstract ")
            || lower.starts_with("abstract\t")
        {
            has_class = true;
        }
        if (matches!(
            first,
            "component"
                | "node"
                | "database"
                | "folder"
                | "frame"
                | "artifact"
                | "agent"
                | "queue"
                | "stack"
                | "cloud"
                | "rectangle"
                | "storage"
                | "file"
                | "card"
                | "port"
                | "collections"
        ) || lower.starts_with("() "))
            && find_arrow_span(t).is_none()
        {
            has_component = true;
        }
        if matches!(
            first,
            "participant"
                | "actor"
                | "boundary"
                | "control"
                | "activate"
                | "deactivate"
                | "autonumber"
                | "create"
                | "destroy"
                | "box"
        ) {
            has_sequence_decl = true;
        }
        if lower.starts_with("alt ")
            || lower == "alt"
            || lower.starts_with("opt ")
            || lower.starts_with("loop ")
            || lower.starts_with("par ")
            || lower.starts_with("break ")
            || lower.starts_with("critical ")
            || lower == "critical"
            || lower == "opt"
            || lower == "par"
            || lower == "loop"
            || lower == "break"
            || lower == "group"
            || lower.starts_with("group ")
            || lower.starts_with("ref over")
            || lower.starts_with("note over")
            || lower.starts_with("note left of")
            || lower.starts_with("note right of")
            || lower == "autonumber"
        {
            has_sequence_decl = true;
        }
        if find_arrow_span(t).is_some() {
            has_sequence_message = true;
        }
        if lower.starts_with("entity ") && t.ends_with('{') {
            has_erd_entity_field = true;
        }
        if t.starts_with('*') && t.contains(':') {
            has_erd_entity_field = true;
        }
    }
    if has_archimate {
        return Kind::Archimate;
    }
    if has_timing {
        return Kind::Timing;
    }
    if has_er_arrow {
        return Kind::Erd;
    }
    if has_activity_action {
        return Kind::Activity;
    }
    if has_usecase {
        return Kind::UseCase;
    }
    if has_state {
        return Kind::State;
    }
    if has_object {
        return Kind::Object;
    }
    if has_sequence_decl {
        return Kind::Sequence;
    }
    if has_erd_entity_field && !has_class {
        return Kind::Erd;
    }
    if has_class && !has_component {
        return Kind::Class;
    }
    if has_component {
        return Kind::Component;
    }
    if has_sequence_decl || has_sequence_message {
        return Kind::Sequence;
    }
    if has_class {
        return Kind::Class;
    }
    Kind::Class
}

fn contains_relation_arrow(line: &str) -> bool {
    find_arrow_span(line).is_some()
}

fn contains_er_arrow(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_quote = false;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c == '"' {
            in_quote = !in_quote;
            i += 1;
            continue;
        }
        if !in_quote && c == '-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
            let before = line[..i].trim_end();
            let before_ch = before.chars().last();
            let after = line[i + 2..].trim_start();
            let after_ch = after.chars().next();
            if matches!(before_ch, Some('|' | 'o' | '}' | '{'))
                && matches!(after_ch, Some('|' | 'o' | '}' | '{'))
            {
                return true;
            }
        }
        if !in_quote && c == '.' && i + 1 < bytes.len() && bytes[i + 1] == b'.' {
            let before = line[..i].trim_end();
            let before_ch = before.chars().last();
            let after = line[i + 2..].trim_start();
            let after_ch = after.chars().next();
            if matches!(before_ch, Some('|' | 'o' | '}' | '{'))
                && matches!(after_ch, Some('|' | 'o' | '}' | '{'))
            {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        let inner = &t[1..t.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                if let Some(next) = chars.next() {
                    if next == 'n' {
                        out.push('\n');
                    } else {
                        out.push(next);
                    }
                } else {
                    out.push(ch);
                }
            } else {
                out.push(ch);
            }
        }
        out
    } else {
        t.to_string()
    }
}

fn normalize_endpoint(s: &str) -> String {
    let mut t = unquote(s);
    for _ in 0..2 {
        let trimmed = t.trim();
        if trimmed.len() >= 2 && trimmed.starts_with(':') && trimmed.ends_with(':') {
            t = trimmed[1..trimmed.len() - 1].trim().to_string();
        } else if trimmed.len() >= 2 && trimmed.starts_with('(') && trimmed.ends_with(')') {
            t = trimmed[1..trimmed.len() - 1].trim().to_string();
        } else {
            t = trimmed.to_string();
            break;
        }
    }
    t
}

fn tokenize_quoted(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut escaped = false;
    for ch in s.chars() {
        if in_quote {
            cur.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        if ch == '"' {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            in_quote = true;
            cur.push(ch);
            continue;
        }
        if ch.is_whitespace() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if ch == '{' || ch == '}' {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            out.push(ch.to_string());
            continue;
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn split_label_quoted(line: &str) -> (String, Option<String>) {
    let trimmed_start = line.trim_start();
    let leading_ws = line.len() - trimmed_start.len();
    let mut offset = 0usize;
    if trimmed_start.starts_with(':') {
        if let Some(rel) = trimmed_start[1..].find(':') {
            offset = leading_ws + 1 + rel + 1;
        }
    }
    let scan = &line[offset..];
    let mut in_quote = false;
    let mut escaped = false;
    let mut bracket_depth = 0usize;
    let scan_chars: Vec<char> = scan.chars().collect();
    for (i, ch) in scan.char_indices() {
        if in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        let char_pos = scan[..i].chars().count();
        match ch {
            '"' => in_quote = true,
            '[' => {
                if !sequence_arrow_bracket_open(&scan_chars, char_pos) {
                    bracket_depth += 1;
                }
            }
            ']' => {
                if !sequence_arrow_bracket_close(&scan_chars, char_pos) {
                    bracket_depth = bracket_depth.saturating_sub(1);
                }
            }
            ':' if bracket_depth == 0 => {
                let abs = offset + i;
                let head = line[..abs].trim().to_string();
                let rest = line[abs + 1..].trim();
                let label = if rest.is_empty() {
                    None
                } else {
                    Some(rest.to_string())
                };
                return (head, label);
            }
            _ => {}
        }
    }
    (line.trim().to_string(), None)
}

fn split_brace_block(line: &str) -> BlockSplit {
    let mut in_quote = false;
    let mut escaped = false;
    let mut open_at = None;
    for (i, ch) in line.char_indices() {
        if in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        match ch {
            '"' => in_quote = true,
            '{' => {
                open_at = Some(i);
                break;
            }
            _ => {}
        }
    }
    let Some(open_at) = open_at else {
        return BlockSplit {
            header: line.trim().to_string(),
            inline: None,
            opens: false,
        };
    };
    let header = line[..open_at].trim().to_string();
    let after = &line[open_at + 1..];
    let mut in_q = false;
    let mut esc = false;
    let mut close_at = None;
    for (i, ch) in after.char_indices() {
        if in_q {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_q = false;
            }
            continue;
        }
        match ch {
            '"' => in_q = true,
            '}' => {
                close_at = Some(i);
                break;
            }
            _ => {}
        }
    }
    if let Some(close_at) = close_at {
        BlockSplit {
            header,
            inline: Some(after[..close_at].trim().to_string()),
            opens: false,
        }
    } else {
        BlockSplit {
            header,
            inline: Some(after.trim().to_string()),
            opens: true,
        }
    }
}

struct BlockSplit {
    header: String,
    inline: Option<String>,
    opens: bool,
}

fn split_leading_fragment_colors(text: &str) -> (Option<String>, String) {
    let mut rest = text.trim();
    let mut color: Option<String> = None;
    while rest.starts_with('#') {
        let token_end = rest[1..]
            .find(char::is_whitespace)
            .map(|offset| offset + 1)
            .unwrap_or(rest.len());
        if color.is_none() {
            color = Some(rest[..token_end].to_string());
        }
        rest = rest[token_end..].trim_start();
    }
    (color, rest.to_string())
}

fn strip_keyword<'a>(s: &'a str, kw: &str) -> Option<&'a str> {
    let t = s.trim_start();
    if t.len() < kw.len() || !t.is_char_boundary(kw.len()) {
        return None;
    }
    let (head, rest) = t.split_at(kw.len());
    if !head.eq_ignore_ascii_case(kw) {
        return None;
    }
    if rest.is_empty() {
        return Some("");
    }
    let first = rest.chars().next().unwrap_or(' ');
    if first.is_whitespace()
        || first == '"'
        || first == '#'
        || first == '<'
        || first == '{'
        || first == '('
        || first == ':'
    {
        Some(rest.trim_start())
    } else {
        None
    }
}

struct Decl {
    label: String,
    key: String,
    stereotype: Option<String>,
    stereotypes: Vec<String>,
    color: Option<String>,
}

fn parse_decl(rest: &str, line: &Line) -> Result<Decl, FrontendError> {
    let tokens = tokenize_quoted(rest);
    let mut label_tokens: Vec<String> = Vec::new();
    let mut alias: Option<String> = None;
    let mut stereo: Option<String> = None;
    let mut stereotypes: Vec<String> = Vec::new();
    let mut color: Option<String> = None;
    let mut i = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok.eq_ignore_ascii_case("as") {
            if i + 1 >= tokens.len() {
                return Err(line_err(line, "expected alias after 'as'"));
            }
            alias = Some(unquote(&tokens[i + 1]));
            i += 2;
            continue;
        }
        if tok.starts_with("<<") {
            let mut combined = tok.clone();
            while !combined.ends_with(">>") && i + 1 < tokens.len() {
                i += 1;
                combined.push(' ');
                combined.push_str(&tokens[i]);
            }
            let parsed = if combined.ends_with(">>") && combined.len() >= 4 {
                combined[2..combined.len() - 2].trim().to_string()
            } else {
                combined
            };
            if stereo.is_none() {
                stereo = Some(parsed.clone());
            }
            stereotypes.push(parsed);
            i += 1;
            continue;
        }
        if tok.starts_with('#') {
            color = Some(tok.clone());
            i += 1;
            continue;
        }
        if tok == "{" || tok == "}" {
            i += 1;
            continue;
        }
        label_tokens.push(tok.clone());
        i += 1;
    }
    if label_tokens.is_empty() {
        return Err(line_err(line, "missing element name"));
    }
    let raw_label = if label_tokens.len() == 1 {
        label_tokens[0].clone()
    } else {
        label_tokens.join(" ")
    };
    let label = unquote(&raw_label);
    let key = alias.unwrap_or_else(|| label.clone());
    Ok(Decl {
        label,
        key,
        stereotype: stereo,
        stereotypes,
        color,
    })
}

fn expand_embedded_newlines(text: &str) -> String {
    text.replace("%newline()", "\n")
        .replace("%chr(10)", "\n")
        .replace("%n()", "\n")
}

fn expand_activity_backslash_n(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'n' => out.push('\n'),
                '\\' => out.push('\\'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
            i += 2;
        } else if chars[i] == '\u{E100}' {
            out.push('\n');
            i += 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn parse_decl_with_bracket_label(rest: &str, line: &Line) -> Result<Decl, FrontendError> {
    let trimmed = rest.trim();
    if let Some(open) = trimmed.find('[')
        && let Some(close) = trimmed.rfind(']')
        && close > open
        && trimmed[close + 1..].trim().is_empty()
    {
        let prefix = trimmed[..open].trim();
        if !prefix.is_empty() {
            let mut decl = parse_decl(prefix, line)?;
            let content = trimmed[open + 1..close].trim();
            let expanded = expand_embedded_newlines(content);
            decl.label = expanded
                .split('\n')
                .map(str::trim)
                .collect::<Vec<_>>()
                .join("\n");
            return Ok(decl);
        }
    }
    parse_decl(rest, line)
}

fn style_for_color(color: &str) -> Attr {
    let base = color.split([';', '/']).next().unwrap_or(color).trim();
    let fill = if base.starts_with('#') {
        base.to_string()
    } else {
        format!("#{base}")
    };
    Attr::dict([("fill", Attr::str(fill))])
}

fn relation_kind_for_arrow(arrow: &str) -> &'static str {
    let t = arrow.to_ascii_lowercase();
    if t.contains('|') && (t.contains('.') || t.contains("..")) {
        "realize"
    } else if t.contains('|') {
        "generalization"
    } else if t.starts_with('*') || t.ends_with('*') {
        "composition"
    } else if t.starts_with('o') || t.ends_with('o') {
        "aggregation"
    } else if t.contains('.') && (t.contains('>') || t.contains('<')) {
        "dependency"
    } else {
        "association"
    }
}

fn relation_edge_kind(arrow: &str) -> &'static str {
    if arrow.contains('>') || arrow.contains('<') {
        "directed"
    } else {
        "undirected"
    }
}

struct RelationSplit {
    from: String,
    to: String,
    arrow: String,
    from_mult: Option<String>,
    to_mult: Option<String>,
    label: Option<String>,
    reversed: bool,
}

fn split_relation(line: &str) -> Option<RelationSplit> {
    let (head, label) = split_label_quoted(line);
    let (start, end) = find_arrow_span(&head)?;
    let arrow = head[start..end].trim().to_string();
    let left_raw = head[..start].trim();
    let right_raw = head[end..].trim();
    if left_raw.is_empty() || right_raw.is_empty() {
        return None;
    }
    let (left_ep, left_mult) = split_endpoint_mult(left_raw, true);
    let (right_ep, right_mult) = split_endpoint_mult(right_raw, false);
    let mut from = left_ep;
    let mut to = right_ep;
    let mut from_mult = left_mult;
    let mut to_mult = right_mult;
    let points_left = arrow.starts_with('<') && !arrow.ends_with('>') && arrow.len() >= 2;
    if points_left {
        std::mem::swap(&mut from, &mut to);
        std::mem::swap(&mut from_mult, &mut to_mult);
    }
    Some(RelationSplit {
        from: normalize_endpoint(&from),
        to: normalize_endpoint(&to),
        arrow,
        from_mult,
        to_mult,
        label,
        reversed: points_left,
    })
}

fn strip_endpoint_qualifier(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    loop {
        if let Some(close) = s.rfind(']') {
            if let Some(open) = s.get(..close).and_then(|p| p.rfind('[')) {
                let candidate = s.get(..open).unwrap_or("").trim().to_string();
                if !candidate.is_empty() {
                    s = candidate;
                    continue;
                }
            }
        }
        break;
    }
    s
}

fn split_endpoint_mult(side: &str, is_left: bool) -> (String, Option<String>) {
    let tokens = tokenize_quoted(side);
    if tokens.len() >= 2 {
        if is_left {
            if let Some(last) = tokens.last()
                && is_quoted_token(last)
            {
                let mult = unquote(last);
                let ep = strip_endpoint_qualifier(&tokens[..tokens.len() - 1].join(" "));
                return (ep, Some(mult));
            }
        } else if let Some(first) = tokens.first()
            && is_quoted_token(first)
        {
            let mult = unquote(first);
            let ep = strip_endpoint_qualifier(&tokens[1..].join(" "));
            return (ep, Some(mult));
        }
    }
    (strip_endpoint_qualifier(side), None)
}

fn is_quoted_token(s: &str) -> bool {
    let t = s.trim();
    t.len() >= 2 && t.starts_with('"') && t.ends_with('"')
}

fn find_top_level_char(s: &str, target: char) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut quote: Option<u8> = None;
    let mut escape = false;
    for (i, ch) in s.char_indices() {
        let b = bytes[i];
        if escape {
            escape = false;
            continue;
        }
        if let Some(q) = quote {
            if b == 92 {
                escape = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(b);
            continue;
        }
        if ch == target {
            return Some(i);
        }
    }
    None
}

fn find_arrow_span(s: &str) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    let mut in_quote = false;
    let mut escaped = false;
    for (i, ch) in s.char_indices() {
        if in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        if ch == '"' {
            in_quote = true;
            continue;
        }
        let b = ch as u8;
        if !matches!(b, b'<' | b'>' | b'-' | b'.' | b'*' | b'o' | b'|') {
            continue;
        }
        if matches!(b, b'*' | b'o' | b'|') {
            let prev = s[..i].chars().last();
            if let Some(p) = prev
                && !p.is_whitespace()
                && p != '"'
                && p != ')'
                && p != '}'
            {
                continue;
            }
            if i + 1 >= bytes.len() || !matches!(bytes[i + 1], b'-' | b'.') {
                continue;
            }
        }
        if let Some(end) = match_arrow_at(bytes, i)
            && end <= bytes.len()
        {
            let left = s[..i].trim();
            let right = s[end..].trim();
            if !left.is_empty() && !right.is_empty() {
                return Some((i, end));
            }
        }
    }
    None
}

fn match_arrow_at(bytes: &[u8], start: usize) -> Option<usize> {
    let b = *bytes.get(start)?;
    match b {
        b'-' => {
            if let Some(end) = match_dash_start(bytes, start) {
                return Some(end);
            }
            if let Some(end) = consume_arrow_body(bytes, start) {
                return Some(end);
            }
            let prev_ws = start > 0
                && bytes
                    .get(start - 1)
                    .is_some_and(|b| b.is_ascii_whitespace());
            let next_ws = bytes
                .get(start + 1)
                .is_some_and(|b| b.is_ascii_whitespace());
            if prev_ws && next_ws {
                Some(start + 1)
            } else {
                None
            }
        }
        b'.' => consume_arrow_body(bytes, start),
        b'<' => {
            let mut j = start + 1;
            if bytes.get(j) == Some(&b'<') {
                j += 1;
            }
            if bytes.get(j) == Some(&b'|') {
                j += 1;
            }
            consume_arrow_body(bytes, j)
        }
        b'*' | b'o' | b'|' => {
            let j = start + 1;
            consume_arrow_body(bytes, j).or_else(|| {
                if matches!(bytes.get(j), Some(b'-' | b'.'))
                    && !matches!(bytes.get(j + 1), Some(b'-' | b'.' | b'>' | b'<' | b'*'))
                {
                    Some(j + 1)
                } else {
                    None
                }
            })
        }
        _ => None,
    }
}

fn match_dash_start(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'-') {
        return None;
    }
    if bytes.get(start + 1) == Some(&b'[') {
        let mut j = start + 2;
        while j < bytes.len() && bytes[j] != b']' {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b']' {
            j += 1;
            if matches!(bytes.get(j), Some(b'-' | b'.')) {
                return consume_arrow_body(bytes, j);
            }
        }
        return None;
    }
    let rest = &bytes[start + 1..];
    for word in [
        b"up".as_slice(),
        b"down".as_slice(),
        b"left".as_slice(),
        b"right".as_slice(),
    ] {
        if rest.len() > word.len()
            && rest[..word.len()].eq_ignore_ascii_case(word)
            && rest[word.len()] == b'-'
        {
            let mut j = start + 1 + word.len() + 1;
            if matches!(bytes.get(j), Some(b'>')) {
                j += 1;
            }
            if j > start + 1 {
                return Some(j);
            }
        }
    }
    None
}

fn consume_arrow_body(bytes: &[u8], start: usize) -> Option<usize> {
    let b = *bytes.get(start)?;
    if b != b'-' && b != b'.' {
        return None;
    }
    let mut j = start;
    while j < bytes.len() && bytes[j] == b {
        j += 1;
    }
    let run = j - start;
    if let Some(&next) = bytes.get(j) {
        if next == b'|' {
            j += 1;
            if matches!(bytes.get(j), Some(b'>' | b'<')) {
                j += 1;
            }
            return Some(j);
        }
        if next == b'>' {
            j += 1;
            if bytes.get(j) == Some(&b'>') {
                j += 1;
            }
            return Some(j);
        }
        if next == b'<' {
            j += 1;
            if bytes.get(j) == Some(&b'<') {
                j += 1;
            }
            return Some(j);
        }
        if next == b'*' || next == b'o' {
            if (next == b'*' || next == b'o')
                && (j + 1 >= bytes.len() || bytes[j + 1].is_ascii_whitespace())
            {
                j += 1;
                return Some(j);
            }
            j += 1;
            return Some(j);
        }
    }
    if run >= 2 {
        return Some(j);
    }
    None
}

// ---------------------------------------------------------------------------
// Internal diagram model
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct NodeRec {
    key: String,
    label: String,
    element_kind: String,
    shape: Option<String>,
    body: BTreeMap<String, Attr>,
    semantic: BTreeMap<String, Attr>,
    style: Option<Attr>,
    parent: Option<String>,
    declared: bool,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct EdgeRec {
    from: String,
    to: String,
    label: Option<String>,
    relation_kind: Option<String>,
    edge_kind: String,
    semantic: BTreeMap<String, Attr>,
    body: BTreeMap<String, Attr>,
    fragment: Option<String>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct ClusterRec {
    key: String,
    label: String,
    kind: String,
    fragment: Option<Attr>,
    body: BTreeMap<String, Attr>,
    style: Option<Attr>,
    parent: Option<String>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct TableRec {
    table_kind: Option<String>,
    table: BTreeMap<String, Attr>,
    style: Option<String>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct ChartRec {
    chart_kind: String,
    chart: BTreeMap<String, Attr>,
    title: Option<String>,
    style: Option<String>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct TextRec {
    text_kind: String,
    content: String,
    language: Option<String>,
    style: Option<String>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct ExtensionRec {
    kind: String,
    payload: BTreeMap<String, Attr>,
    line: u32,
    col: u32,
}

struct Diagram {
    kind: String,
    name: Option<String>,
    title: Option<String>,
    direction: Option<String>,
    nodes: Vec<NodeRec>,
    node_index: BTreeMap<String, usize>,
    aliases: BTreeMap<String, String>,
    edges: Vec<EdgeRec>,
    clusters: Vec<ClusterRec>,
    cluster_index: BTreeMap<String, usize>,
    tables: Vec<TableRec>,
    charts: Vec<ChartRec>,
    texts: Vec<TextRec>,
    extensions: Vec<ExtensionRec>,
    monochrome: bool,
    skinparams: BTreeMap<String, String>,
}

impl Diagram {
    fn new(kind: &str) -> Self {
        Diagram {
            kind: kind.to_string(),
            name: None,
            title: None,
            direction: None,
            nodes: Vec::new(),
            node_index: BTreeMap::new(),
            aliases: BTreeMap::new(),
            edges: Vec::new(),
            clusters: Vec::new(),
            cluster_index: BTreeMap::new(),
            tables: Vec::new(),
            charts: Vec::new(),
            texts: Vec::new(),
            extensions: Vec::new(),
            monochrome: false,
            skinparams: BTreeMap::new(),
        }
    }

    fn resolve_key(&self, raw: &str) -> String {
        let cleaned = normalize_endpoint(raw);
        if let Some(mapped) = self.aliases.get(&cleaned) {
            mapped.clone()
        } else {
            cleaned
        }
    }

    fn register_alias(&mut self, alias: &str, key: &str) {
        let a = normalize_endpoint(alias);
        if !a.is_empty() && a != key {
            self.aliases.insert(a, key.to_string());
        }
    }

    fn endpoint_node(&mut self, raw: &str, default_kind: &str, line: &Line) -> String {
        let key = self.resolve_key(raw);
        if !self.node_index.contains_key(&key) {
            let idx = self.nodes.len();
            self.nodes.push(NodeRec {
                key: key.clone(),
                label: key.clone(),
                element_kind: default_kind.to_string(),
                shape: None,
                body: BTreeMap::new(),
                semantic: BTreeMap::new(),
                style: None,
                parent: None,
                declared: false,
                line: line.no,
                col: line.col(),
            });
            self.node_index.insert(key.clone(), idx);
        }
        key
    }

    fn declare_node(
        &mut self,
        key: &str,
        label: &str,
        element_kind: &str,
        shape: Option<&str>,
        line: &Line,
    ) -> usize {
        let key = self.resolve_key(key);
        if let Some(&idx) = self.node_index.get(&key) {
            let node = &mut self.nodes[idx];
            node.label = label.to_string();
            node.element_kind = element_kind.to_string();
            if let Some(s) = shape {
                node.shape = Some(s.to_string());
            }
            node.declared = true;
            node.line = line.no;
            node.col = line.col();
            idx
        } else {
            let idx = self.nodes.len();
            self.nodes.push(NodeRec {
                key: key.clone(),
                label: label.to_string(),
                element_kind: element_kind.to_string(),
                shape: shape.map(str::to_string),
                body: BTreeMap::new(),
                semantic: BTreeMap::new(),
                style: None,
                parent: None,
                declared: true,
                line: line.no,
                col: line.col(),
            });
            self.node_index.insert(key.clone(), idx);
            idx
        }
    }

    fn declare_cluster(
        &mut self,
        key: &str,
        label: &str,
        kind: &str,
        parent: Option<&str>,
        line: &Line,
    ) -> usize {
        let key = self.resolve_key(key);
        if let Some(&idx) = self.cluster_index.get(&key) {
            let cluster = &mut self.clusters[idx];
            cluster.label = label.to_string();
            cluster.kind = kind.to_string();
            if parent.is_some() {
                cluster.parent = parent.map(str::to_string);
            }
            cluster.line = line.no;
            cluster.col = line.col();
            idx
        } else {
            let idx = self.clusters.len();
            self.clusters.push(ClusterRec {
                key: key.clone(),
                label: label.to_string(),
                kind: kind.to_string(),
                fragment: None,
                body: BTreeMap::new(),
                style: None,
                parent: parent.map(str::to_string),
                line: line.no,
                col: line.col(),
            });
            self.cluster_index.insert(key, idx);
            idx
        }
    }

    fn node_parent(&mut self, node_idx: usize, parent: Option<&str>) {
        if let Some(p) = parent
            && let Some(node) = self.nodes.get_mut(node_idx)
            && node.parent.is_none()
        {
            node.parent = Some(p.to_string());
        }
    }

    fn add_edge(
        &mut self,
        from: String,
        to: String,
        label: Option<String>,
        relation_kind: Option<&str>,
        edge_kind: &str,
        line: &Line,
    ) {
        self.edges.push(EdgeRec {
            from,
            to,
            label,
            relation_kind: relation_kind.map(str::to_string),
            edge_kind: edge_kind.to_string(),
            semantic: BTreeMap::new(),
            body: BTreeMap::new(),
            fragment: None,
            line: line.no,
            col: line.col(),
        });
    }
}

fn ensure_dict_attr<'a>(
    map: &'a mut BTreeMap<String, Attr>,
    key: &str,
) -> &'a mut BTreeMap<String, Attr> {
    if !matches!(map.get(key), Some(Attr::Dict(_))) {
        map.insert(key.to_string(), Attr::Dict(BTreeMap::new()));
    }
    match map.get_mut(key) {
        Some(Attr::Dict(inner)) => inner,
        _ => unreachable!(),
    }
}

fn push_dict_array(d: &mut Diagram, node_idx: usize, attr_key: &str, item: BTreeMap<String, Attr>) {
    let semantic = &mut d.nodes[node_idx].semantic;
    if !matches!(semantic.get(attr_key), Some(Attr::Array(_))) {
        semantic.insert(attr_key.to_string(), Attr::Array(Vec::new()));
    }
    if let Some(Attr::Array(items)) = semantic.get_mut(attr_key) {
        items.push(Attr::Dict(item));
    }
}

use crate::frontends::common::{ModuleBuilder, provenance as shared_provenance};

fn provenance(line: u32, col: u32) -> Attr {
    shared_provenance(FRONTEND_ID, line, col)
}

fn default_canvas() -> Attr {
    Attr::dict([
        ("width", Attr::float(800.0)),
        ("height", Attr::float(600.0)),
        ("unit", Attr::str("px")),
        ("viewBox", Attr::str("0 0 800 600")),
    ])
}

fn add_text(d: &mut Diagram, text_kind: &str, content: &str, language: Option<&str>, line: u32) {
    d.texts.push(TextRec {
        text_kind: text_kind.to_string(),
        content: content.to_string(),
        language: language.map(str::to_string),
        style: None,
        line,
        col: 1,
    });
}

fn add_extension(d: &mut Diagram, kind: String, payload: BTreeMap<String, Attr>) {
    d.extensions.push(ExtensionRec {
        kind,
        payload,
        line: 1,
        col: 1,
    });
}

fn extension_payload(src: &Source, kind: &str) -> BTreeMap<String, Attr> {
    let mut payload = BTreeMap::new();
    payload.insert("diagram_kind".to_string(), Attr::str(kind));
    payload.insert("source".to_string(), Attr::str(src.raw_body.clone()));
    if let Some(title) = &src.title {
        payload.insert("title".to_string(), Attr::str(title.clone()));
    }
    if let Some(direction) = &src.direction {
        payload.insert("direction".to_string(), Attr::str(direction.clone()));
    }
    payload
}

fn with_span(mut op: Operation, line: u32, col: u32) -> Operation {
    op.span = Some(Span {
        file: None,
        line,
        column: col,
    });
    op
}

fn build_module(d: &Diagram, src: &Source) -> Module {
    let page_id = "page:0";
    let canvas = default_canvas();
    let page_line = src.start_line.max(1);
    let mut em = ModuleBuilder::new(1);

    let page = with_span(
        Operation::new("diagram.page")
            .with_attr("id", Attr::str(page_id))
            .with_attr("canvas", canvas.clone())
            .with_attr("provenance", provenance(page_line, 1)),
        page_line,
        1,
    );
    em.push(page, "diagram.page");

    let mut cluster_ssa: BTreeMap<String, String> = BTreeMap::new();
    for (idx, cluster) in d.clusters.iter().enumerate() {
        let id = format!("cluster:{idx}");
        let mut body = cluster.body.clone();
        body.insert("plantuml_key".to_string(), Attr::str(cluster.key.clone()));
        body.insert("plantuml_line".to_string(), Attr::int(cluster.line as i64));
        let mut op = Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("cluster_kind", Attr::str(cluster.kind.clone()))
            .with_attr("label", Attr::str(cluster.label.clone()))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(cluster.line, cluster.col));
        if let Some(parent) = &cluster.parent
            && let Some(parent_id) = cluster_ssa.get(parent)
        {
            op = op.with_attr("parent_id", Attr::str(parent_id.clone()));
        }
        if let Some(fragment) = &cluster.fragment {
            op = op.with_attr("fragment", fragment.clone());
        }
        if let Some(style) = &cluster.style {
            op = op.with_attr("style", style.clone());
        }
        let op = with_span(op, cluster.line, cluster.col);
        em.push(op, "diagram.cluster");
        cluster_ssa.insert(cluster.key.clone(), id);
    }

    let mut node_ssa: BTreeMap<String, (String, ValueId)> = BTreeMap::new();
    for (idx, node) in d.nodes.iter().enumerate() {
        let id = format!("node:{idx}");
        let mut body = node.body.clone();
        body.insert("plantuml_key".to_string(), Attr::str(node.key.clone()));
        body.insert("plantuml_line".to_string(), Attr::int(node.line as i64));
        let mut op = Operation::new("diagram.node")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("label", Attr::str(node.label.clone()))
            .with_attr("element_kind", Attr::str(node.element_kind.clone()))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(node.line, node.col));
        if let Some(shape) = &node.shape {
            op = op.with_attr("shape", Attr::str(shape.clone()));
        }
        if let Some(parent) = &node.parent
            && let Some(parent_id) = cluster_ssa.get(parent)
        {
            op = op.with_attr("parent_id", Attr::str(parent_id.clone()));
        }
        if let Some(style) = &node.style {
            op = op.with_attr("style", style.clone());
        }
        for (key, value) in &node.semantic {
            if !matches!(key.as_str(), "note" | "architecture") {
                op = op.with_attr(key.clone(), value.clone());
            }
        }
        let op = with_span(op, node.line, node.col);
        let ssa = em.push(op, "diagram.node");
        node_ssa.insert(node.key.clone(), (id, ssa));
    }

    for node in &d.nodes {
        let Some(&(_, target_ssa)) = node_ssa.get(&node.key) else {
            continue;
        };
        if let Some(Attr::Dict(note_map)) = node.semantic.get("note") {
            let mut note = BTreeMap::new();
            for (k, v) in note_map {
                if matches!(
                    k.as_str(),
                    "kind" | "text" | "position" | "floating" | "color" | "line" | "parallel"
                ) {
                    note.insert(k.clone(), v.clone());
                }
            }
            if !note.contains_key("text") {
                note.insert("text".to_string(), Attr::str(node.label.clone()));
            }
            let mut op = Operation::new("plantuml.note")
                .with_operand(target_ssa, Type::new("diagram.node"))
                .with_attr("note", Attr::Dict(note))
                .with_attr("provenance", provenance(node.line, node.col));
            if let Some(Attr::Array(items)) = note_map.get("targets") {
                for item in items {
                    let Some(Attr::Str(raw)) = Some(item) else {
                        continue;
                    };
                    let key = d.resolve_key(raw);
                    if let Some(&(_, ssa)) = node_ssa.get(&key) {
                        op = op.with_operand(ssa, Type::new("diagram.node"));
                    }
                }
            }
            let op = with_span(op, node.line, node.col);
            em.push(op, "plantuml.note");
        }
        if let Some(Attr::Dict(arch_map)) = node.semantic.get("architecture") {
            let mut architecture = BTreeMap::new();
            for (k, v) in arch_map {
                if matches!(k.as_str(), "kind" | "layer" | "stereotype") {
                    architecture.insert(k.clone(), v.clone());
                }
            }
            if !architecture.contains_key("kind") {
                architecture.insert("kind".to_string(), Attr::str("archimate"));
            }
            let op = with_span(
                Operation::new("plantuml.architecture")
                    .with_operand(target_ssa, Type::new("diagram.node"))
                    .with_attr("architecture", Attr::Dict(architecture))
                    .with_attr("provenance", provenance(node.line, node.col)),
                node.line,
                node.col,
            );
            em.push(op, "plantuml.architecture");
        }
    }

    for (idx, edge) in d.edges.iter().enumerate() {
        let Some((_, from_ssa)) = node_ssa.get(&edge.from) else {
            continue;
        };
        let Some((_, to_ssa)) = node_ssa.get(&edge.to) else {
            continue;
        };
        let id = format!("edge:{idx}");
        let mut body = edge.body.clone();
        body.insert("plantuml_from".to_string(), Attr::str(edge.from.clone()));
        body.insert("plantuml_to".to_string(), Attr::str(edge.to.clone()));
        body.insert("plantuml_line".to_string(), Attr::int(edge.line as i64));
        if let Some(fragment) = &edge.fragment
            && let Some(&cluster_idx) = d.cluster_index.get(fragment)
        {
            body.insert(
                "fragment_id".to_string(),
                Attr::str(format!("cluster:{cluster_idx}")),
            );
        }
        let mut op = Operation::new("diagram.edge")
            .with_attr("page_id", Attr::str(page_id))
            .with_operand(*from_ssa, Type::new("diagram.node"))
            .with_operand(*to_ssa, Type::new("diagram.node"))
            .with_attr("id", Attr::str(id))
            .with_attr("edge_kind", Attr::str(edge.edge_kind.clone()))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(edge.line, edge.col));
        if let Some(label) = &edge.label {
            op = op.with_attr("label", Attr::str(label.clone()));
        }
        if let Some(relation) = &edge.relation_kind {
            op = op.with_attr("relation_kind", Attr::str(relation.clone()));
        }
        let source_card = edge
            .body
            .get("source_multiplicity")
            .or_else(|| edge.body.get("source_cardinality"));
        if let Some(Attr::Str(card)) = source_card {
            op = op.with_attr("source_multiplicity", Attr::str(card.clone()));
        }
        let target_card = edge
            .body
            .get("target_multiplicity")
            .or_else(|| edge.body.get("target_cardinality"));
        if let Some(Attr::Str(card)) = target_card {
            op = op.with_attr("target_multiplicity", Attr::str(card.clone()));
        }
        if let Some(Attr::Bool(identifying)) = edge.body.get("identifying") {
            op = op.with_attr("identifying", Attr::bool(*identifying));
        }
        if let Some(Attr::Str(notation)) = edge.body.get("erd_flavor") {
            op = op.with_attr("notation", Attr::str(notation.clone()));
        }
        if let Some(Attr::Str(fragment)) = edge.body.get("fragment_id") {
            op = op.with_attr("fragment_id", Attr::str(fragment.clone()));
        }
        for (key, value) in &edge.semantic {
            op = op.with_attr(key.clone(), value.clone());
        }
        let op = with_span(op, edge.line, edge.col);
        em.push(op, "diagram.edge");
    }

    for (idx, table) in d.tables.iter().enumerate() {
        let id = format!("table:{idx}");
        let mut op = Operation::new("diagram.table")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(id))
            .with_attr("table", Attr::Dict(table.table.clone()))
            .with_attr("provenance", provenance(table.line, table.col));
        if let Some(kind) = &table.table_kind {
            op = op.with_attr("table_kind", Attr::str(kind.clone()));
        }
        if let Some(style) = &table.style {
            op = op.with_attr("style", Attr::str(style.clone()));
        }
        let op = with_span(op, table.line, table.col);
        em.push(op, "diagram.table");
    }

    for (idx, chart) in d.charts.iter().enumerate() {
        let id = format!("chart:{idx}");
        let mut op = Operation::new("diagram.chart")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(id))
            .with_attr("chart_kind", Attr::str(chart.chart_kind.clone()))
            .with_attr("chart", Attr::Dict(chart.chart.clone()))
            .with_attr("provenance", provenance(chart.line, chart.col));
        if let Some(title) = &chart.title {
            op = op.with_attr("title", Attr::str(title.clone()));
        }
        if let Some(style) = &chart.style {
            op = op.with_attr("style", Attr::str(style.clone()));
        }
        let op = with_span(op, chart.line, chart.col);
        em.push(op, "diagram.chart");
    }

    for (idx, text) in d.texts.iter().enumerate() {
        let id = format!("text:{idx}");
        let mut op = Operation::new("diagram.text")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(id))
            .with_attr("text_kind", Attr::str(text.text_kind.clone()))
            .with_attr("content", Attr::str(text.content.clone()))
            .with_attr("provenance", provenance(text.line, text.col));
        if let Some(language) = &text.language {
            op = op.with_attr("language", Attr::str(language.clone()));
        }
        if let Some(style) = &text.style {
            op = op.with_attr("style", Attr::str(style.clone()));
        }
        let op = with_span(op, text.line, text.col);
        em.push(op, "diagram.text");
    }

    for ext in &d.extensions {
        let kind = ext
            .kind
            .strip_prefix("plantuml.")
            .unwrap_or(&ext.kind)
            .to_string();
        let mut extension = BTreeMap::new();
        extension.insert("kind".to_string(), Attr::str(kind));
        for (k, v) in &ext.payload {
            if matches!(
                k.as_str(),
                "source" | "diagram_kind" | "title" | "direction" | "separator" | "text" | "line"
            ) {
                extension.insert(k.clone(), v.clone());
            }
        }
        let op = Operation::new("plantuml.extension")
            .with_attr("extension", Attr::Dict(extension))
            .with_attr("provenance", provenance(ext.line, ext.col));
        let op = with_span(op, ext.line, ext.col);
        em.push(op, "plantuml.extension");
    }

    if d.direction.is_some() || d.title.is_some() {
        let mut metadata = BTreeMap::new();
        metadata.insert("diagram_kind".to_string(), Attr::str(d.kind.clone()));
        if let Some(direction) = &d.direction {
            metadata.insert("direction".to_string(), Attr::str(direction.clone()));
        }
        if let Some(title) = &d.title {
            metadata.insert("title".to_string(), Attr::str(title.clone()));
        }
        let op = Operation::new("plantuml.metadata")
            .with_attr("metadata", Attr::Dict(metadata))
            .with_attr("provenance", provenance(page_line, 1));
        em.push(op, "plantuml.metadata");
    }

    let doc_result = em.next;
    let doc_name = src
        .start_name
        .clone()
        .or_else(|| d.title.clone())
        .or_else(|| Some(d.kind.clone()))
        .unwrap_or_else(|| "plantuml".to_string());
    let mut document = Operation::new("diagram.document")
        .with_attr("kind", Attr::str("plantuml"))
        .with_attr("name", Attr::str(doc_name))
        .with_attr("source_frontend", Attr::str(FRONTEND_ID))
        .with_attr("canvas", canvas)
        .with_attr("provenance", provenance(page_line, 1))
        .with_region(em.ops)
        .with_result(doc_result, Type::new("diagram.document"));
    if !d.skinparams.is_empty() {
        let mut metadata = BTreeMap::new();
        let skinparams = d
            .skinparams
            .iter()
            .map(|(key, value)| (key.clone(), Attr::str(value.clone())))
            .collect();
        metadata.insert("skinparams".to_string(), Attr::Dict(skinparams));
        document = document.with_attr("metadata", Attr::Dict(metadata));
    }
    Module::new(vec![document])
}

// ---------------------------------------------------------------------------
// Shared DrawIR/SceneIR materializer + SVG render path
// ---------------------------------------------------------------------------

fn plantuml_engine() -> Result<crate::gvc::Engine, FrontendError> {
    crate::ir_lowering::layout_engine_for(crate::dialect_profile::DialectProfile::PlantUml)
        .ok_or_else(|| {
            FrontendError::new(
                FRONTEND_ID,
                "no layout engine compiled into this build for PlantUML lowering",
            )
        })
}

/// Lower a verified PlantUML (or diagram.*) Drawing IR module to a verified
/// DrawIR scene through the shared lowering (T-080).
pub fn materialize_draw_module(module: &Module) -> Result<Module, FrontendError> {
    let engine = plantuml_engine()?;
    crate::ir_lowering::lower_diagram_module(
        module,
        engine,
        &drawing_ir::layout_bridge::LayoutEngineOptions::default(),
    )
    .map(|lowered| lowered.draw_module)
    .map_err(|err| err.into_frontend_error(FRONTEND_ID))
}

/// Verified-module lowering without repeating input verification.
pub fn materialize_draw_module_verified(
    module: &VerifiedModule<'_>,
) -> Result<VerifiedModule<'static>, FrontendError> {
    let engine = plantuml_engine()?;
    crate::ir_lowering::lower_verified_diagram_module(
        module,
        engine,
        &drawing_ir::layout_bridge::LayoutEngineOptions::default(),
    )
    .map(|lowered| lowered.draw_module)
    .map_err(|err| err.into_frontend_error(FRONTEND_ID))
}

pub fn parse_plantuml_to_draw_module(source: &str) -> Result<Module, FrontendError> {
    let diagram = parse_source(source, &FrontendOptions::default())?;
    materialize_draw_module_verified(&diagram).map(VerifiedModule::into_module)
}

/// Lower a parsed PlantUML module to DrawIR and render SVG through the shared
/// \`drawing_ir::render_svg\` backend.
pub fn render_diagram_module_svg(module: &Module) -> Result<String, FrontendError> {
    let _engine = plantuml_engine()?;
    let verified = VerifiedModule::verify_ref(module).map_err(|errors| {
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
    render_diagram_module_svg_verified(&verified)
}

/// Verified-module render without repeating boundary verification.
pub fn render_diagram_module_svg_verified(
    module: &VerifiedModule<'_>,
) -> Result<String, FrontendError> {
    crate::ir_lowering::render_plantuml_scene_plugin_svg(module.as_module())
        .map_err(|err| err.into_frontend_error(FRONTEND_ID))
}

/// Parse PlantUML source and render SVG via the shared DrawIR/SVG path.
pub fn parse_and_render_svg(source: &str) -> Result<String, FrontendError> {
    let module = parse_source(source, &FrontendOptions::default())?;
    render_diagram_module_svg_verified(&module)
}

struct ParsedNote {
    position: Option<String>,
    targets: Vec<String>,
    text: String,
    alias: Option<String>,
    floating: bool,
    color: Option<String>,
    parallel: bool,
}

fn parse_note_command(lines: &[Line], i: &mut usize) -> Result<Option<ParsedNote>, FrontendError> {
    let line = &lines[*i];
    let t = line.trimmed();
    let lower = t.to_ascii_lowercase();
    let floating = lower.starts_with("floating note");
    if !(lower == "note" || lower.starts_with("note ") || floating) {
        return Ok(None);
    }
    let after_kw = if floating {
        t["floating note".len()..].trim()
    } else {
        t["note".len()..].trim()
    };
    let (head, label) = split_label_quoted(after_kw);
    let tokens = tokenize_quoted(&head);
    let mut position: Option<String> = None;
    let mut targets: Vec<String> = Vec::new();
    let mut alias: Option<String> = None;
    let mut standalone_label: Option<String> = None;
    let mut color: Option<String> = None;
    let mut idx = 0usize;
    let mut force_block = false;
    if idx < tokens.len() && tokens[idx].eq_ignore_ascii_case("as") && tokens.len() > idx + 1 {
        alias = Some(unquote(&tokens[idx + 1]));
        position = Some("floating".to_string());
        force_block = true;
        idx = tokens.len();
    }
    if idx < tokens.len() {
        let low = tokens[idx].to_ascii_lowercase();
        if matches!(low.as_str(), "left" | "right" | "over" | "top" | "bottom") {
            position = Some(low);
            idx += 1;
            if idx < tokens.len() && tokens[idx].eq_ignore_ascii_case("of") {
                idx += 1;
            }
            while idx < tokens.len() {
                let tok = &tokens[idx];
                if tok.eq_ignore_ascii_case("as") {
                    if idx + 1 < tokens.len() {
                        alias = Some(unquote(&tokens[idx + 1]));
                    }
                    break;
                }
                let cleaned = tok.trim_matches(',').trim();
                if cleaned.starts_with('#') && cleaned.len() > 1 {
                    color = Some(cleaned.to_string());
                    idx += 1;
                    continue;
                }
                if !cleaned.is_empty() {
                    targets.push(normalize_endpoint(cleaned));
                }
                idx += 1;
            }
        } else if is_quoted_token(&tokens[0]) {
            standalone_label = Some(unquote(&tokens[0]));
            idx = 1;
            if idx < tokens.len()
                && tokens[idx].eq_ignore_ascii_case("as")
                && idx + 1 < tokens.len()
            {
                alias = Some(unquote(&tokens[idx + 1]));
            }
        } else {
            standalone_label = Some(unquote(&tokens[0]));
            if idx + 2 < tokens.len() && tokens[idx + 1].eq_ignore_ascii_case("as") {
                alias = Some(unquote(&tokens[idx + 2]));
            }
        }
    }
    if let Some(text) = label {
        *i += 1;
        return Ok(Some(ParsedNote {
            position,
            targets,
            text,
            alias,
            floating,
            color,
            parallel: line.parallel,
        }));
    }
    if let Some(text) = standalone_label {
        *i += 1;
        return Ok(Some(ParsedNote {
            position,
            targets,
            text,
            alias,
            floating,
            color,
            parallel: line.parallel,
        }));
    }
    if position.is_some() || floating || force_block {
        let mut buf = Vec::new();
        let mut j = *i + 1;
        while j < lines.len() {
            let lt = lines[j].trimmed().to_ascii_lowercase();
            if lt == "end note" || lt == "endnote" {
                *i = j + 1;
                return Ok(Some(ParsedNote {
                    position,
                    targets,
                    text: buf.join("\n"),
                    alias,
                    floating,
                    color,
                    parallel: line.parallel,
                }));
            }
            buf.push(
                lines[j]
                    .text
                    .trim_start()
                    .trim_end_matches('\r')
                    .to_string(),
            );
            j += 1;
        }
        return Err(line_err(
            line,
            "unterminated note block (expected 'end note')",
        ));
    }
    Err(line_err(line, "malformed note directive"))
}

fn add_note_node(
    d: &mut Diagram,
    note: ParsedNote,
    parent: Option<&str>,
    line: &Line,
    flavor: &str,
) -> String {
    let raw_key = note
        .alias
        .clone()
        .unwrap_or_else(|| format!("__note_{}", d.nodes.len()));
    let key = d.resolve_key(&raw_key);
    let idx = d.declare_node(&key, &note.text, "note", Some("note"), line);
    d.node_parent(idx, parent);
    let mut dict = BTreeMap::new();
    dict.insert("kind".to_string(), Attr::str(flavor));
    dict.insert("text".to_string(), Attr::str(note.text.clone()));
    if let Some(pos) = &note.position {
        dict.insert("position".to_string(), Attr::str(pos.clone()));
    }
    if !note.targets.is_empty() {
        dict.insert(
            "targets".to_string(),
            Attr::Array(note.targets.iter().map(|s| Attr::str(s.clone())).collect()),
        );
    }
    if note.floating {
        dict.insert("floating".to_string(), Attr::bool(true));
    }
    if let Some(color) = &note.color {
        dict.insert("color".to_string(), Attr::str(color.clone()));
    }
    if note.parallel {
        dict.insert("parallel".to_string(), Attr::bool(true));
    }
    dict.insert("line".to_string(), Attr::int(line.no as i64));
    d.nodes[idx]
        .semantic
        .insert("note".to_string(), Attr::Dict(dict));
    key
}

fn push_class_member(d: &mut Diagram, node_idx: usize, text: &str) {
    let t = text.trim();
    if t.is_empty() {
        return;
    }
    let mut dict = BTreeMap::new();
    dict.insert("raw".to_string(), Attr::str(t.to_string()));
    if t.starts_with("--") || t.starts_with("..") || t.starts_with("==") || t.starts_with("__") {
        dict.insert("kind".to_string(), Attr::str("separator"));
        push_dict_array(d, node_idx, "member", dict);
        return;
    }
    if t.starts_with("<<") && t.ends_with(">>") && t.len() >= 4 {
        dict.insert("kind".to_string(), Attr::str("stereotype"));
        dict.insert(
            "name".to_string(),
            Attr::str(t[2..t.len() - 2].trim().to_string()),
        );
        push_dict_array(d, node_idx, "member", dict);
        return;
    }
    let mut rest = t;
    let mut visibility: Option<&'static str> = None;
    let mut is_static = false;
    let mut is_abstract = false;
    loop {
        if let Some(r) = rest.strip_prefix("{static}") {
            is_static = true;
            rest = r.trim_start();
            continue;
        }
        if let Some(r) = rest.strip_prefix("{abstract}") {
            is_abstract = true;
            rest = r.trim_start();
            continue;
        }
        if let Some(r) = rest.strip_prefix("{classifier}") {
            is_static = true;
            rest = r.trim_start();
            continue;
        }
        if visibility.is_none() {
            if let Some(ch) = rest.chars().next() {
                match ch {
                    '+' => {
                        visibility = Some("public");
                        rest = rest[ch.len_utf8()..].trim_start();
                        continue;
                    }
                    '-' => {
                        visibility = Some("private");
                        rest = rest[ch.len_utf8()..].trim_start();
                        continue;
                    }
                    '#' => {
                        visibility = Some("protected");
                        rest = rest[ch.len_utf8()..].trim_start();
                        continue;
                    }
                    '~' => {
                        visibility = Some("package");
                        rest = rest[ch.len_utf8()..].trim_start();
                        continue;
                    }
                    _ => {}
                }
            }
        }
        break;
    }
    if is_static {
        dict.insert("static".to_string(), Attr::bool(true));
    }
    if is_abstract {
        dict.insert("abstract".to_string(), Attr::bool(true));
    }
    dict.insert("display".to_string(), Attr::str(rest.trim().to_string()));
    if let Some(vis) = visibility {
        dict.insert("visibility".to_string(), Attr::str(vis));
    }
    let method_open = rest.find('(').filter(|&open| {
        rest[open + 1..]
            .find(')')
            .map(|rel| {
                let close = open + 1 + rel;
                let tail = rest[close + 1..].trim();
                tail.is_empty() || tail.starts_with(':') || tail.trim_end_matches(';').is_empty()
            })
            .unwrap_or(false)
    });
    if let Some(open) = method_open {
        let name = rest[..open].trim().to_string();
        let close = rest[open + 1..]
            .find(')')
            .map(|p| open + 1 + p)
            .unwrap_or(rest.len());
        let params = rest[open + 1..close].trim().to_string();
        let tail = rest[close.saturating_add(1)..].trim();
        let return_type = tail
            .strip_prefix(':')
            .map(|s| s.trim().to_string())
            .or_else(|| {
                if tail.is_empty() {
                    None
                } else {
                    Some(tail.to_string())
                }
            });
        dict.insert("kind".to_string(), Attr::str("method"));
        dict.insert("name".to_string(), Attr::str(name));
        dict.insert("params".to_string(), Attr::str(params));
        if let Some(ret) = return_type {
            dict.insert("return_type".to_string(), Attr::str(ret));
        }
    } else {
        let (name, ty) = if let Some((n, ty)) = rest.split_once(':') {
            (n.trim().to_string(), Some(ty.trim().to_string()))
        } else if let Some((n, value)) = rest.split_once('=') {
            dict.insert("value".to_string(), Attr::str(value.trim().to_string()));
            (n.trim().to_string(), None)
        } else {
            (rest.trim().to_string(), None)
        };
        dict.insert("kind".to_string(), Attr::str("field"));
        dict.insert("name".to_string(), Attr::str(name));
        if let Some(ty) = ty
            && !ty.is_empty()
        {
            dict.insert("type".to_string(), Attr::str(ty));
        }
    }
    push_dict_array(d, node_idx, "member", dict);
}

fn process_class_inline(d: &mut Diagram, node_idx: usize, inline: &str) {
    let trimmed = inline.trim();
    if trimmed.is_empty() {
        return;
    }
    if trimmed.contains(';') {
        for part in trimmed.split(';') {
            push_class_member(d, node_idx, part);
        }
    } else {
        push_class_member(d, node_idx, trimmed);
    }
}

enum ClassFrameKind {
    Members(usize),
    Group(String),
}

struct ClassFrame {
    kind: ClassFrameKind,
    open_line: u32,
    open_col: u32,
    what: String,
}

fn current_class_group(stack: &[ClassFrame]) -> Option<String> {
    for frame in stack.iter().rev() {
        if let ClassFrameKind::Group(key) = &frame.kind {
            return Some(key.clone());
        }
    }
    None
}

fn class_keyword_rest(header: &str) -> Option<(&'static str, &str)> {
    let mut h = header.trim();
    if let Some(rest) = h.strip_prefix(['-', '+', '#', '~']) {
        h = rest.trim_start();
    }
    if let Some(rest) = strip_keyword(h, "static class") {
        return Some(("class", rest));
    }
    if let Some(rest) = strip_keyword(h, "static") {
        if let Some(inner) = strip_keyword(rest, "class") {
            return Some(("class", inner));
        }
    }
    if let Some(rest) = strip_keyword(h, "abstract class") {
        return Some(("class", rest));
    }
    let header = h;
    if let Some(rest) = strip_keyword(header, "abstract") {
        if let Some(inner) = strip_keyword(rest, "class") {
            return Some(("class", inner));
        }
        return Some(("abstract", rest));
    }
    for kw in [
        "class",
        "interface",
        "enum",
        "annotation",
        "entity",
        "struct",
        "exception",
        "metaclass",
        "protocol",
    ] {
        if let Some(rest) = strip_keyword(header, kw) {
            return Some((kw, rest));
        }
    }
    None
}

fn parse_class(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut stack: Vec<ClassFrame> = Vec::new();
    let mut hide_all_stereotypes = false;
    let mut hidden_stereotypes: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if t == "}" {
            if stack.pop().is_none() {
                return Err(line_err(line, "unmatched '}' in class diagram"));
            }
            i += 1;
            continue;
        }
        if let Some(ClassFrame {
            kind: ClassFrameKind::Members(node_idx),
            ..
        }) = stack.last()
        {
            let idx = *node_idx;
            let mut joined = t.to_string();
            while joined.ends_with('\\') {
                joined.pop();
                i += 1;
                if i >= src.lines.len() {
                    break;
                }
                joined.push_str(&src.lines[i].text);
            }
            push_class_member(d, idx, &joined);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(t, "hide") {
            if rest.contains("stereotype") {
                if let Some(start) = rest.find("<<") {
                    if let Some(end_rel) = rest[start + 2..].find(">>") {
                        hidden_stereotypes.push(rest[start + 2..start + 2 + end_rel].trim().to_string());
                    }
                } else {
                    hide_all_stereotypes = true;
                }
            }
            i += 1;
            continue;
        }
        if strip_keyword(t, "show").is_some() {
            i += 1;
            continue;
        }
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            let parent = current_class_group(&stack);
            add_note_node(d, note, parent.as_deref(), line, "class_note");
            continue;
        }
        let parent_group = current_class_group(&stack);
        let bs = split_brace_block(t);
        let header = bs.header.as_str();
        let mut parsed_group = false;
        for group_kw in ["package", "namespace", "rectangle", "together"] {
            if let Some(rest) = strip_keyword(header, group_kw) {
                let (label, key) = if rest.is_empty() {
                    let label = group_kw.to_string();
                    let key = format!("__{group_kw}_{}", d.clusters.len());
                    (label, key)
                } else {
                    let decl = parse_decl(rest, line)?;
                    if decl.label != decl.key {
                        d.register_alias(&decl.label, &decl.key);
                    }
                    (decl.label, decl.key)
                };
                let kind = if group_kw == "together" {
                    "group"
                } else {
                    group_kw
                };
                let cidx = d.declare_cluster(&key, &label, kind, parent_group.as_deref(), line);
                d.clusters[cidx]
                    .body
                    .insert("plantuml_kind".to_string(), Attr::str(kind));
                if bs.opens {
                    stack.push(ClassFrame {
                        kind: ClassFrameKind::Group(key),
                        open_line: line.no,
                        open_col: line.col(),
                        what: format!("{group_kw} block"),
                    });
                }
                parsed_group = true;
                break;
            }
        }
        if parsed_group {
            i += 1;
            continue;
        }
        if let Some((uml_kind, rest)) = class_keyword_rest(header) {
            let class_visibility = match header.trim_start().chars().next() {
                Some('+') => Some("public"),
                Some('-') => Some("private"),
                Some('#') => Some("protected"),
                Some('~') => Some("package"),
                _ => None,
            };
            let decl = parse_decl(rest, line)?;
            let idx = d.declare_node(&decl.key, &decl.label, "class", Some("rect"), line);
            d.node_parent(idx, parent_group.as_deref());
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            d.nodes[idx]
                .body
                .insert("uml_kind".to_string(), Attr::str(uml_kind));
            if let Some(vis) = class_visibility {
                d.nodes[idx]
                    .body
                    .insert("visibility".to_string(), Attr::str(vis));
            }
            let visible_stereo = if hide_all_stereotypes {
                None
            } else {
                decl.stereotypes
                    .iter()
                    .find(|st| !hidden_stereotypes.contains(st))
                    .cloned()
            };
            if let Some(stereo) = visible_stereo {
                d.nodes[idx]
                    .body
                    .insert("stereotype".to_string(), Attr::str(stereo));
            }
            if let Some(color) = &decl.color {
                d.nodes[idx]
                    .body
                    .insert("color".to_string(), Attr::str(color.clone()));
                d.nodes[idx].style = Some(style_for_color(color));
            }
            if let Some(inline) = &bs.inline {
                process_class_inline(d, idx, inline);
            }
            if bs.opens {
                stack.push(ClassFrame {
                    kind: ClassFrameKind::Members(idx),
                    open_line: line.no,
                    open_col: line.col(),
                    what: format!("class '{0}' body", decl.key),
                });
            }
            i += 1;
            continue;
        }
        if let Some(rel) = split_relation(t) {
            let from = d.endpoint_node(&rel.from, "class", line);
            let to = d.endpoint_node(&rel.to, "class", line);
            let relation = relation_kind_for_arrow(&rel.arrow);
            let edge_kind = relation_edge_kind(&rel.arrow);
            d.add_edge(from, to, rel.label.clone(), Some(relation), edge_kind, line);
            if let Some(edge) = d.edges.last_mut() {
                edge.body
                    .insert("arrow".to_string(), Attr::str(rel.arrow.clone()));
                if let Some(m) = &rel.from_mult {
                    edge.body
                        .insert("source_multiplicity".to_string(), Attr::str(m.clone()));
                }
                if let Some(m) = &rel.to_mult {
                    edge.body
                        .insert("target_multiplicity".to_string(), Attr::str(m.clone()));
                }
                if rel.reversed {
                    edge.body.insert("reversed".to_string(), Attr::bool(true));
                }
            }
            i += 1;
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in class diagram: {t}"),
        ));
    }
    if let Some(frame) = stack.last() {
        return Err(pos_err(
            frame.open_line,
            frame.open_col,
            format!("unterminated {}", frame.what),
        ));
    }
    Ok(())
}

struct SeqFrame {
    cluster_idx: usize,
    fragment: bool,
    keyword: String,
    open_line: u32,
    open_col: u32,
}

fn find_sequence_arrow(line: &str) -> Option<(usize, usize, String)> {
    let bytes = line.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == 92 {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            i += 1;
            continue;
        }
        let candidate = matches!(
            b,
            b'-' | b'<' | b'>' | b'/' | 92 | b'[' | b'o' | b'x' | b'X'
        );
        if !candidate {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        let mut in_bracket = false;
        let mut has_dash = false;
        while j < bytes.len() {
            let c = bytes[j];
            if in_bracket {
                if c == b']' {
                    in_bracket = false;
                }
                j += 1;
                continue;
            }
            if c == b'[' {
                in_bracket = true;
                j += 1;
                continue;
            }
            if c == b']' {
                j += 1;
                continue;
            }
            if matches!(c, b'-' | b'<' | b'>' | b'/' | 92 | b'|') {
                if c == b'-' {
                    has_dash = true;
                }
                j += 1;
                continue;
            }
            if c == b'o' || c == b'x' || c == b'X' {
                if j > start {
                    let prev = bytes[j - 1];
                    let next = bytes.get(j + 1).copied();
                    if matches!(
                        prev,
                        b'-' | b'<' | b'>' | b'/' | 92 | b'|' | b'o' | b'x' | b'X'
                    ) || matches!(next, Some(b'-' | b'<' | b'>' | b'/' | b'\\'))
                    {
                        j += 1;
                        continue;
                    }
                } else if matches!(
                    bytes.get(j + 1),
                    Some(b'-' | b'<' | b'>' | b'/' | b'\\' | b'|')
                ) {
                    j += 1;
                    continue;
                }
            }
            break;
        }
        let token = line.get(start..j).unwrap_or("");
        let left = line.get(..start).unwrap_or("").trim();
        let right = line.get(j..).unwrap_or("").trim();
        if has_dash
            && token.len() >= 2
            && (token.starts_with('[') || !left.is_empty())
            && (!right.is_empty() || token.ends_with(']'))
        {
            return Some((start, j, token.to_string()));
        }
        i += 1;
    }
    None
}

fn current_seq_frame_cluster(d: &Diagram, frames: &[SeqFrame]) -> Option<String> {
    frames
        .last()
        .and_then(|f| d.clusters.get(f.cluster_idx).map(|c| c.key.clone()))
}

fn current_seq_fragment_key(d: &Diagram, frames: &[SeqFrame]) -> Option<String> {
    for frame in frames.iter().rev() {
        if frame.fragment {
            return d.clusters.get(frame.cluster_idx).map(|c| c.key.clone());
        }
    }
    None
}

fn sequence_node_dict<'a>(d: &'a mut Diagram, idx: usize) -> &'a mut BTreeMap<String, Attr> {
    ensure_dict_attr(&mut d.nodes[idx].semantic, "sequence")
}

fn push_participant_event(
    d: &mut Diagram,
    idx: usize,
    action: &str,
    line: &Line,
    color: Option<&str>,
) {
    let seq = sequence_node_dict(d, idx);
    if !matches!(seq.get("activation"), Some(Attr::Array(_))) {
        seq.insert("activation".to_string(), Attr::Array(Vec::new()));
    }
    let mut event = BTreeMap::new();
    event.insert("action".to_string(), Attr::str(action));
    event.insert("line".to_string(), Attr::int(line.no as i64));
    if let Some(c) = color {
        event.insert("color".to_string(), Attr::str(c));
    }
    if let Some(Attr::Array(items)) = seq.get_mut("activation") {
        items.push(Attr::Dict(event));
    }
}

fn apply_sequence_monochrome(d: &mut Diagram, key: &str) {
    if !d.monochrome {
        return;
    }
    let Some(&idx) = d.node_index.get(key) else {
        return;
    };
    if !d.nodes[idx].body.contains_key("color") {
        d.nodes[idx]
            .body
            .insert("color".to_string(), Attr::str("#E3E3E3"));
    }
}

fn declare_sequence_participant(
    d: &mut Diagram,
    keyword: &str,
    rest: &str,
    line: &Line,
    parent: Option<&str>,
    frames: &[SeqFrame],
) -> Result<String, FrontendError> {
    let mut decl = parse_decl(rest, line)?;
    let has_percent_newline = decl.label.contains("%n()")
        || decl.label.contains("%newline()")
        || decl.label.contains("%chr(10)");
    decl.label = expand_embedded_newlines(&decl.label);
    let mut is_link = false;
    let trimmed_label = decl.label.trim();
    if !has_percent_newline
        && trimmed_label.starts_with("[[")
        && trimmed_label.ends_with("]]")
        && trimmed_label.len() >= 4
    {
        let inner = &trimmed_label[2..trimmed_label.len() - 2];
        if let Some(pos) = inner.find(char::is_whitespace) {
            let text = inner[pos..].trim_start();
            if !text.is_empty() {
                decl.label = text.to_string();
                is_link = true;
            }
        }
    }
    let (element_kind, shape) = match keyword {
        "participant" => ("lifeline", "lifeline"),
        "actor" => ("actor", "actor"),
        "boundary" => ("boundary", "boundary"),
        "control" => ("control", "control"),
        "entity" => ("entity", "entity"),
        "database" => ("database", "database"),
        "collections" => ("collections", "collections"),
        "queue" => ("queue", "queue"),
        other => (other, other),
    };
    let idx = d.declare_node(&decl.key, &decl.label, element_kind, Some(shape), line);
    let parent_key = parent.map(str::to_string).or_else(|| {
        frames.iter().rev().find_map(|f| {
            if f.fragment {
                None
            } else {
                d.clusters.get(f.cluster_idx).map(|c| c.key.clone())
            }
        })
    });
    d.node_parent(idx, parent_key.as_deref());
    if decl.label != decl.key {
        d.register_alias(&decl.label, &decl.key);
    }
    if let Some(stereo) = &decl.stereotype {
        d.nodes[idx]
            .body
            .insert("stereotype".to_string(), Attr::str(stereo.clone()));
    }
    if let Some(color) = &decl.color {
        d.nodes[idx]
            .body
            .insert("color".to_string(), Attr::str(color.clone()));
        d.nodes[idx].style = Some(style_for_color(color));
    } else if d.monochrome {
        d.nodes[idx]
            .body
            .insert("color".to_string(), Attr::str("#E3E3E3"));
    }
    d.nodes[idx]
        .body
        .insert("participant_kind".to_string(), Attr::str(keyword));
    let seq = sequence_node_dict(d, idx);
    seq.insert("kind".to_string(), Attr::str("participant"));
    seq.insert("participant".to_string(), Attr::str(keyword));
    if is_link {
        seq.insert("link".to_string(), Attr::bool(true));
    }
    Ok(decl.key)
}

fn parse_sequence(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut frames: Vec<SeqFrame> = Vec::new();
    let mut auto_next: Option<i64> = None;
    let mut i = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            let parent = current_seq_frame_cluster(d, &frames);
            add_note_node(d, note, parent.as_deref(), line, "sequence_note");
            continue;
        }
        if lower == "end box" || lower.starts_with("end box ") {
            match frames.last() {
                Some(f) if !f.fragment => {
                    frames.pop();
                }
                _ => return Err(line_err(line, "unmatched 'end box' in sequence diagram")),
            }
            i += 1;
            continue;
        }
        if lower == "end" || lower.starts_with("end ") {
            let Some(frame) = frames.pop() else {
                return Err(line_err(line, "unmatched 'end' in sequence diagram"));
            };
            if frame.fragment {
                d.clusters[frame.cluster_idx]
                    .body
                    .insert("end_line".to_string(), Attr::int(line.no as i64));
            }
            i += 1;
            continue;
        }
        if lower == "else" || lower.starts_with("else ") {
            let guard = t[4..].trim().to_string();
            let Some(frame) = frames.last_mut() else {
                return Err(line_err(line, "unmatched 'else' in sequence diagram"));
            };
            if !frame.fragment {
                return Err(line_err(line, "'else' outside combined fragment"));
            }
            let cluster_idx = frame.cluster_idx;
            let cluster = &mut d.clusters[cluster_idx];
            if let Some(Attr::Dict(frag)) = cluster.fragment.as_mut() {
                if !matches!(frag.get("guards"), Some(Attr::Array(_))) {
                    frag.insert("guards".to_string(), Attr::Array(Vec::new()));
                }
                if let Some(Attr::Array(guards)) = frag.get_mut("guards") {
                    guards.push(Attr::str(guard.clone()));
                }
                let count = match frag.get("operands") {
                    Some(Attr::Int(v)) => *v + 1,
                    _ => 2,
                };
                frag.insert("operands".to_string(), Attr::int(count));
                if !matches!(frag.get("separators"), Some(Attr::Array(_))) {
                    frag.insert("separators".to_string(), Attr::Array(Vec::new()));
                }
                let mut separator = BTreeMap::new();
                separator.insert("line".to_string(), Attr::int(line.no as i64));
                separator.insert("label".to_string(), Attr::str(guard.clone()));
                if let Some(Attr::Array(items)) = frag.get_mut("separators") {
                    items.push(Attr::Dict(separator));
                }
            }
            i += 1;
            continue;
        }
        if lower == "autonumber" || lower.starts_with("autonumber ") {
            let rest = t[10..].trim();
            let low_rest = rest.to_ascii_lowercase();
            if low_rest.is_empty() {
                auto_next = Some(1);
            } else if low_rest.starts_with("stop") {
                auto_next = None;
            } else if low_rest.starts_with("resume") {
                auto_next = Some(1);
            } else {
                let first = rest.split_whitespace().next().unwrap_or("");
                auto_next = Some(first.parse::<i64>().unwrap_or(1));
            }
            i += 1;
            continue;
        }
        if lower.starts_with("box") && strip_keyword(t, "box").is_some() {
            let rest = strip_keyword(t, "box").unwrap_or("").trim();
            let label = if rest.is_empty() {
                "box".to_string()
            } else {
                parse_decl(rest, line)
                    .map(|d| d.label)
                    .unwrap_or_else(|_| unquote(rest))
            };
            let key = format!("__box_{}", d.clusters.len());
            let parent = current_seq_fragment_key(d, &frames);
            let cluster_idx = d.declare_cluster(&key, &label, "group", parent.as_deref(), line);
            frames.push(SeqFrame {
                cluster_idx,
                fragment: false,
                keyword: "box".to_string(),
                open_line: line.no,
                open_col: line.col(),
            });
            i += 1;
            continue;
        }
        let first = lower.split_whitespace().next().unwrap_or("");
        if matches!(
            first,
            "alt" | "opt" | "loop" | "par" | "break" | "critical" | "group"
        ) && find_sequence_arrow(t).is_none()
        {
            let after_keyword = t[first.len()..].trim();
            let (fragment_color, cond) = split_leading_fragment_colors(after_keyword);
            let label = if cond.is_empty() {
                first.to_string()
            } else {
                format!("{first} {cond}")
            };
            let key = format!("__frag_{}", d.clusters.len());
            let parent = current_seq_fragment_key(d, &frames);
            let cluster_idx =
                d.declare_cluster(&key, &label, "combined_fragment", parent.as_deref(), line);
            let mut frag = BTreeMap::new();
            frag.insert("kind".to_string(), Attr::str(first));
            if line.parallel {
                frag.insert("parallel".to_string(), Attr::bool(true));
            }
            if let Some(color) = fragment_color {
                frag.insert("color".to_string(), Attr::str(color));
            }
            frag.insert("guards".to_string(), Attr::Array(vec![Attr::str(cond)]));
            frag.insert("operands".to_string(), Attr::int(1));
            d.clusters[cluster_idx].fragment = Some(Attr::Dict(frag));
            d.clusters[cluster_idx]
                .body
                .insert("plantuml_kind".to_string(), Attr::str("combined_fragment"));
            frames.push(SeqFrame {
                cluster_idx,
                fragment: true,
                keyword: first.to_string(),
                open_line: line.no,
                open_col: line.col(),
            });
            i += 1;
            continue;
        }
        if find_sequence_arrow(t).is_none()
            && let Some(rest) = strip_keyword(t, "participant")
                .or_else(|| strip_keyword(t, "actor"))
                .or_else(|| strip_keyword(t, "boundary"))
                .or_else(|| strip_keyword(t, "control"))
                .or_else(|| strip_keyword(t, "entity"))
                .or_else(|| strip_keyword(t, "database"))
                .or_else(|| strip_keyword(t, "collections"))
                .or_else(|| strip_keyword(t, "queue"))
        {
            let kw = first;
            let parent = current_seq_frame_cluster(d, &frames);
            let parent = parent.filter(|_| frames.last().map(|f| !f.fragment).unwrap_or(false));
            declare_sequence_participant(d, kw, rest, line, parent.as_deref(), &frames)?;
            i += 1;
            continue;
        }
        if lower.starts_with("activate ") || lower.starts_with("deactivate ") {
            let is_activate = lower.starts_with("activate ");
            let rest = if is_activate {
                t["activate".len()..].trim()
            } else {
                t["deactivate".len()..].trim()
            };
            let tokens = tokenize_quoted(rest);
            let Some(raw_target) = tokens.first() else {
                return Err(line_err(
                    line,
                    "expected participant after activate/deactivate",
                ));
            };
            let key = d.endpoint_node(raw_target, "lifeline", line);
            let idx = d.node_index[&key];
            let color = tokens.get(1).map(String::as_str);
            push_participant_event(
                d,
                idx,
                if is_activate {
                    "activate"
                } else {
                    "deactivate"
                },
                line,
                color,
            );
            i += 1;
            continue;
        }
        if lower.starts_with("create ") || lower.starts_with("destroy ") {
            let is_create = lower.starts_with("create ");
            let rest = if is_create {
                t["create".len()..].trim()
            } else {
                t["destroy".len()..].trim()
            };
            let rest = strip_keyword(rest, "participant").unwrap_or(rest);
            let decl = parse_decl(rest, line)?;
            let idx = d.declare_node(&decl.key, &decl.label, "lifeline", Some("lifeline"), line);
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            let flag = if is_create { "created" } else { "destroyed" };
            d.nodes[idx].body.insert(flag.to_string(), Attr::bool(true));
            if !is_create {
                sequence_node_dict(d, idx).insert("destroy".to_string(), Attr::int(line.no as i64));
            }
            push_participant_event(
                d,
                idx,
                if is_create { "create" } else { "destroy" },
                line,
                None,
            );
            i += 1;
            continue;
        }
        if lower.starts_with("ref over") || lower == "ref" {
            let (head, label) = split_label_quoted(t);
            let rest = head.strip_prefix("ref").unwrap_or(&head).trim();
            let rest = if rest
                .get(..4)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("over"))
            {
                rest[4..].trim()
            } else {
                rest
            };
            let targets: Vec<String> = tokenize_quoted(rest)
                .iter()
                .map(|tok| normalize_endpoint(tok.trim_matches(',')))
                .filter(|s| !s.is_empty())
                .collect();
            let text = label.unwrap_or_else(|| "ref".to_string());
            let note = ParsedNote {
                position: None,
                targets,
                text: text.clone(),
                alias: None,
                floating: false,
                color: None,
                parallel: false,
            };
            let parent = current_seq_frame_cluster(d, &frames);
            let key = add_note_node(d, note, parent.as_deref(), line, "sequence_ref");
            if let Some(idx) = d.node_index.get(&key).copied() {
                d.nodes[idx].label = format!("ref over: {text}");
            }
            i += 1;
            continue;
        }
        if (t.starts_with("==") && t.ends_with("==") && t.len() >= 4)
            || (t.starts_with("||") && t.ends_with("||") && t.len() >= 4)
            || (t.starts_with("...") && t.ends_with("...") && t.len() >= 6)
        {
            let mut payload = BTreeMap::new();
            payload.insert("text".to_string(), Attr::str(t.to_string()));
            payload.insert("line".to_string(), Attr::int(line.no as i64));
            d.extensions.push(ExtensionRec {
                kind: "plantuml.sequence.divider".to_string(),
                payload,
                line: line.no,
                col: line.col(),
            });
            i += 1;
            continue;
        }
        let (head, label) = split_label_quoted(t);
        if let Some((start, end, raw_arrow)) = find_sequence_arrow(&head) {
            let mut hidden_message = false;
            let arrow = {
                let lower_arrow = raw_arrow.to_ascii_lowercase();
                if let Some(hpos) = lower_arrow.find("[hidden]") {
                    hidden_message = true;
                    let mut cleaned = raw_arrow.clone();
                    cleaned.replace_range(hpos..hpos + "[hidden]".len(), "");
                    cleaned
                } else {
                    raw_arrow
                }
            };
            let left_raw = head[..start].trim();
            let mut right_raw = head[end..].trim().to_string();
            let mut activation_color: Option<String> = None;
            let trimmed_right = right_raw.trim_end();
            if let Some(space) = trimmed_right.rfind(char::is_whitespace) {
                let token = trimmed_right[space..].trim();
                if token.starts_with('#') && token.len() > 1 {
                    activation_color = Some(token.to_string());
                    right_raw = trimmed_right[..space].trim_end().to_string();
                }
            }
            let mut activate_target = false;
            let mut deactivate_source = false;
            let mut deactivate_first = true;
            let mut destroy_target = false;
            {
                let trimmed = right_raw.trim_end();
                if let Some(rest) = trimmed.strip_suffix("!!") {
                    destroy_target = true;
                    right_raw = rest.trim_end().to_string();
                }
            }
            {
                let trimmed = right_raw.trim_end();
                if let Some(rest) = trimmed.strip_suffix("--++") {
                    deactivate_source = true;
                    activate_target = true;
                    deactivate_first = true;
                    right_raw = rest.trim_end().to_string();
                } else if let Some(rest) = trimmed.strip_suffix("++--") {
                    activate_target = true;
                    deactivate_source = true;
                    deactivate_first = false;
                    right_raw = rest.trim_end().to_string();
                } else if let Some(rest) = trimmed.strip_suffix("++") {
                    activate_target = true;
                    right_raw = rest.trim_end().to_string();
                } else if trimmed.len() > 2
                    && let Some(rest) = trimmed.strip_suffix("--")
                {
                    deactivate_source = true;
                    right_raw = rest.trim_end().to_string();
                }
            }
            let mut message_color: Option<String> = None;
            if let Some(open) = arrow.find('[') {
                let rest = &arrow[open + 1..];
                let end = rest.find(']').unwrap_or(rest.len());
                let token = &rest[..end];
                if token.starts_with('#') && token.len() > 1 {
                    message_color = Some(token.to_string());
                }
            }
            let arrow_tail = arrow.trim_start_matches(['o', 'x']);
            let arrow_reversed = !arrow.contains('>')
                && (arrow.contains('<')
                    || arrow_tail.starts_with('/')
                    || arrow_tail.starts_with('\\'));
            let mut arrow_clean = arrow.clone();
            let mut gate: Option<&'static str> = None;
            let mut source_gate = false;
            let left_trimmed = left_raw.trim();
            let right_trimmed = right_raw.trim();
            let real_endpoint_raw;
            if left_trimmed == "[" || left_trimmed == "?" {
                real_endpoint_raw = normalize_endpoint(right_trimmed);
                gate = Some(if left_trimmed == "?" {
                    "short_left"
                } else {
                    "left_border"
                });
                source_gate = true;
            } else if right_trimmed == "?" {
                real_endpoint_raw = normalize_endpoint(left_trimmed);
                gate = Some(if arrow_reversed {
                    "short_right_rtl"
                } else {
                    "short_right"
                });
            } else if arrow_clean.ends_with(']') {
                arrow_clean.pop();
                real_endpoint_raw = normalize_endpoint(left_trimmed);
                gate = Some("right_border");
            } else {
                real_endpoint_raw = String::new();
            }
            let mut from_raw;
            let mut to_raw;
            let mut reversed = false;
            if gate.is_some() {
                from_raw = real_endpoint_raw.clone();
                to_raw = real_endpoint_raw;
            } else {
                from_raw = if left_raw.is_empty() {
                    "__outside__".to_string()
                } else {
                    normalize_endpoint(left_raw)
                };
                to_raw = if right_raw.is_empty() {
                    "__outside__".to_string()
                } else {
                    normalize_endpoint(right_raw.trim())
                };
                reversed = arrow_reversed;
                if reversed {
                    std::mem::swap(&mut from_raw, &mut to_raw);
                }
            }
            let from = d.endpoint_node(&from_raw, "lifeline", line);
            let to = d.endpoint_node(&to_raw, "lifeline", line);
            apply_sequence_monochrome(d, &from);
            apply_sequence_monochrome(d, &to);
            let label_clean = label.as_ref().map(|s| s.trim().to_string());
            d.add_edge(from.clone(), to.clone(), label_clean, None, "message", line);
            let edge_idx = d.edges.len() - 1;
            let activation_suffix = if activate_target {
                Some("activate")
            } else if deactivate_source {
                Some("deactivate")
            } else {
                None
            };
            let mut seq = drawing_ir::features::sequence_message(
                "message",
                Some(arrow_clean.as_str()),
                arrow_clean.contains("--"),
                auto_next,
                activation_suffix,
                None,
            );
            if line.parallel
                && let Attr::Dict(map) = &mut seq
            {
                map.insert("parallel".to_string(), Attr::bool(true));
            }
            if hidden_message && let Attr::Dict(map) = &mut seq {
                map.insert("hidden".to_string(), Attr::bool(true));
            }
            if let Some(gate_kind) = gate
                && let Attr::Dict(map) = &mut seq
            {
                map.insert("gate".to_string(), Attr::str(gate_kind));
            }
            if let Some(n) = auto_next {
                auto_next = Some(n + 1);
            }
            d.edges[edge_idx]
                .semantic
                .insert("sequence".to_string(), seq);
            let mut body = BTreeMap::new();
            if reversed {
                body.insert("reversed".to_string(), Attr::bool(true));
            }
            if let Some(color) = message_color {
                body.insert("color".to_string(), Attr::str(color));
            }
            body.insert("arrow".to_string(), Attr::str(arrow_clean));
            if let Some(action) = activation_suffix {
                body.insert("activation".to_string(), Attr::str(action));
            }
            d.edges[edge_idx].body = body;
            d.edges[edge_idx].fragment = current_seq_fragment_key(d, &frames);
            let emit_deactivate = |d: &mut Diagram| {
                if deactivate_source
                    && !source_gate
                    && let Some(&source_idx) = d.node_index.get(&from)
                {
                    push_participant_event(d, source_idx, "deactivate", line, None);
                }
            };
            let emit_activate = |d: &mut Diagram| {
                if activate_target && let Some(&target_idx) = d.node_index.get(&to) {
                    push_participant_event(
                        d,
                        target_idx,
                        "activate",
                        line,
                        activation_color.as_deref(),
                    );
                }
            };
            if deactivate_source && activate_target && !deactivate_first {
                emit_activate(d);
                emit_deactivate(d);
            } else {
                emit_deactivate(d);
                emit_activate(d);
            }
            if destroy_target && let Some(&target_idx) = d.node_index.get(&to) {
                push_participant_event(d, target_idx, "destroy", line, None);
            }
            i += 1;
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in sequence diagram: {t}"),
        ));
    }
    if let Some(frame) = frames.last() {
        return Err(pos_err(
            frame.open_line,
            frame.open_col,
            format!("unterminated sequence {} block", frame.keyword),
        ));
    }
    Ok(())
}

enum ActFrame {
    Partition {
        cluster_idx: usize,
        open_line: u32,
        open_col: u32,
    },
    If {
        decision_idx: usize,
        decision_key: String,
        guards: Vec<String>,
        tails: Vec<String>,
        open_line: u32,
        open_col: u32,
    },
    While {
        loop_key: String,
        condition: String,
        open_line: u32,
        open_col: u32,
    },
    Fork {
        fork_key: String,
        tails: Vec<String>,
        is_split: bool,
        open_line: u32,
        open_col: u32,
    },
    Repeat {
        loop_key: String,
        backward_idx: Option<usize>,
        open_line: u32,
        open_col: u32,
    },
    Switch {
        decision_idx: usize,
        decision_key: String,
        guards: Vec<String>,
        tails: Vec<String>,
        open_line: u32,
        open_col: u32,
    },
}

fn current_activity_parent(
    d: &Diagram,
    frames: &[ActFrame],
    swimlane: &Option<String>,
) -> Option<String> {
    for frame in frames.iter().rev() {
        if let ActFrame::Partition { cluster_idx, .. } = frame {
            return d.clusters.get(*cluster_idx).map(|c| c.key.clone());
        }
    }
    swimlane.clone()
}

fn add_activity_node(
    d: &mut Diagram,
    key: &str,
    label: &str,
    kind: &str,
    line: &Line,
    parent: Option<&str>,
) -> usize {
    let shape = match kind {
        "start" | "stop" => "circle",
        "decision" | "merge" => "diamond",
        "fork" | "join" => "bar",
        "note" => "note",
        _ => "rect",
    };
    let idx = d.declare_node(key, label, "task", Some(shape), line);
    d.node_parent(idx, parent);
    let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
    act.insert("kind".to_string(), Attr::str(kind));
    act.insert("line".to_string(), Attr::int(line.no as i64));
    idx
}

fn add_activity_edge(d: &mut Diagram, from: &str, to: &str, label: Option<&str>, line: &Line) {
    if from == to {
        return;
    }
    d.add_edge(
        from.to_string(),
        to.to_string(),
        label.map(str::to_string),
        None,
        "activity_flow",
        line,
    );
    if let Some(edge) = d.edges.last_mut() {
        edge.body.insert("arrow".to_string(), Attr::str("-->"));
        let mut act = BTreeMap::new();
        act.insert("kind".to_string(), Attr::str("flow"));
        if let Some(l) = label {
            act.insert("guard".to_string(), Attr::str(l));
        }
        act.insert("line".to_string(), Attr::int(line.no as i64));
        edge.semantic
            .insert("activity".to_string(), Attr::Dict(act));
    }
}

fn activity_connect(
    d: &mut Diagram,
    current: &mut Option<String>,
    pending: &mut Option<String>,
    target: &str,
    line: &Line,
) {
    if let Some(from) = current.take()
        && from != target
    {
        add_activity_edge(d, &from, target, pending.as_deref(), line);
    }
    pending.take();
    *current = Some(target.to_string());
}

fn extract_parenthesized(s: &str) -> Option<(String, &str)> {
    let open = s.find('(')?;
    let mut depth = 0i32;
    for (i, ch) in s[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    let inside = s[open + 1..open + i].trim().to_string();
                    let rest = &s[open + i + 1..];
                    return Some((inside, rest));
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_activity_if_header(rest: &str) -> (String, Option<String>) {
    let (cond, after) = extract_parenthesized(rest).unwrap_or((rest.trim().to_string(), ""));
    let mut after = after.trim();
    if let Some(r) = strip_keyword(after, "then") {
        after = r.trim();
        if let Some((label, _)) = extract_parenthesized(after) {
            return (cond, Some(label));
        }
    }
    (cond, None)
}

fn parse_activity_trailing_label(after: &str, keyword: &str) -> Option<String> {
    let lower = after.to_ascii_lowercase();
    let keyword_lower = keyword.to_ascii_lowercase();
    let mut offset = 0usize;
    while let Some(pos) = lower[offset..].find(&keyword_lower) {
        let start = offset + pos;
        let before_ok = start == 0
            || after[..start]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace);
        let end = start + keyword_lower.len();
        let rest = &after[end..];
        let after_ok = rest
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || c == '(');
        if before_ok && after_ok {
            let trimmed = rest.trim_start();
            if let Some((label, _)) = extract_parenthesized(trimmed)
                && !label.is_empty()
            {
                return Some(label);
            }
        }
        offset = end;
    }
    None
}

fn parse_activity_loop_header(rest: &str) -> (String, Option<String>) {
    let (cond, after) = extract_parenthesized(rest).unwrap_or((rest.trim().to_string(), ""));
    let is_label = parse_activity_trailing_label(after, "is");
    (cond, is_label)
}

fn parse_activity_endwhile_label(rest: &str) -> Option<String> {
    extract_parenthesized(rest).map(|(label, _)| label)
}

fn legacy_activity_node(
    d: &mut Diagram,
    side: &str,
    line: &Line,
    is_right: bool,
    frames: &[ActFrame],
    swimlane: &Option<String>,
) -> String {
    let s = side.trim();
    if s == "(*)" {
        let (key, label, kind) = if is_right {
            (format!("__legacy_stop_{}", d.nodes.len()), "stop", "stop")
        } else {
            (
                format!("__legacy_start_{}", d.nodes.len()),
                "start",
                "start",
            )
        };
        let parent = current_activity_parent(d, frames, swimlane);
        add_activity_node(d, &key, label, kind, line, parent.as_deref());
        return key;
    }
    let label = unquote(s);
    let key = label.clone();
    if !d.node_index.contains_key(&key) {
        let parent = current_activity_parent(d, frames, swimlane);
        add_activity_node(d, &key, &label, "action", line, parent.as_deref());
    }
    key
}

fn parse_activity(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut frames: Vec<ActFrame> = Vec::new();
    let mut current: Option<String> = None;
    let mut pending: Option<String> = None;
    let mut swimlane: Option<String> = None;
    let mut swimlanes: BTreeMap<String, String> = BTreeMap::new();
    let mut i = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            let parent = current_activity_parent(d, &frames, &swimlane);
            add_note_node(d, note, parent.as_deref(), line, "activity_note");
            continue;
        }
        if t == "}" {
            match frames.pop() {
                Some(ActFrame::Partition { .. }) => {}
                _ => return Err(line_err(line, "unmatched '}' in activity diagram")),
            }
            i += 1;
            continue;
        }
        if lower.starts_with('|') && lower.ends_with('|') && t.len() >= 2 {
            let name = t[1..t.len() - 1].trim().to_string();
            let key = if let Some(existing) = swimlanes.get(&name) {
                existing.clone()
            } else {
                let key = format!("__swimlane_{}", d.clusters.len());
                let cidx = d.declare_cluster(&key, &name, "group", None, line);
                d.clusters[cidx]
                    .body
                    .insert("plantuml_kind".to_string(), Attr::str("swimlane"));
                swimlanes.insert(name, key.clone());
                key
            };
            swimlane = Some(key);
            i += 1;
            continue;
        }
        if t == "start" || lower.starts_with("start ") || t == "(*)" {
            let key = format!("__start_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            add_activity_node(d, &key, "start", "start", line, parent.as_deref());
            activity_connect(d, &mut current, &mut pending, &key, line);
            i += 1;
            continue;
        }
        if t == "stop" || t == "end" || lower.starts_with("stop ") || t == "detach" || t == "kill" {
            let kind = if t == "detach" || t == "kill" {
                "detach"
            } else {
                "stop"
            };
            let key = format!("__stop_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            add_activity_node(d, &key, "stop", kind, line, parent.as_deref());
            activity_connect(d, &mut current, &mut pending, &key, line);
            i += 1;
            continue;
        }
        if lower == "if" || lower.starts_with("if ") || lower.starts_with("if(") {
            let rest = t[2..].trim();
            let (cond, label) = parse_activity_if_header(rest);
            let guard = label.unwrap_or_else(|| cond.clone());
            let key = format!("__decision_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            let idx = add_activity_node(d, &key, &cond, "decision", line, parent.as_deref());
            activity_connect(d, &mut current, &mut pending, &key, line);
            pending = Some(guard.clone());
            {
                let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
                act.insert("condition".to_string(), Attr::str(cond));
                act.insert(
                    "branches".to_string(),
                    Attr::Array(vec![Attr::str(guard.clone())]),
                );
            }
            frames.push(ActFrame::If {
                decision_idx: idx,
                decision_key: key,
                guards: vec![guard],
                tails: Vec::new(),
                open_line: line.no,
                open_col: line.col(),
            });
            i += 1;
            continue;
        }
        if lower == "else"
            || lower.starts_with("else ")
            || lower == "elseif"
            || lower.starts_with("elseif ")
            || lower.starts_with("else if ")
        {
            let is_elseif = lower.starts_with("elseif") || lower.starts_with("else if");
            let rest = if lower.starts_with("else if") {
                t["else if".len()..].trim()
            } else if lower.starts_with("elseif") {
                t["elseif".len()..].trim()
            } else {
                t["else".len()..].trim()
            };
            let guard = if is_elseif {
                let (cond, label) = parse_activity_if_header(rest);
                label.unwrap_or(cond)
            } else if rest.is_empty() {
                "else".to_string()
            } else {
                rest.trim_matches(|c| c == '(' || c == ')').to_string()
            };
            let Some(ActFrame::If {
                decision_idx,
                decision_key,
                guards,
                tails,
                ..
            }) = frames.last_mut()
            else {
                return Err(line_err(
                    line,
                    "unmatched 'else/elseif' in activity diagram",
                ));
            };
            if let Some(tail) = current.take()
                && tail != *decision_key
            {
                tails.push(tail);
            }
            guards.push(guard.clone());
            let decision_idx = *decision_idx;
            let decision_key = decision_key.clone();
            let guards_clone = guards.clone();
            let act = ensure_dict_attr(&mut d.nodes[decision_idx].semantic, "activity");
            act.insert(
                "branches".to_string(),
                Attr::Array(guards_clone.iter().map(|s| Attr::str(s.clone())).collect()),
            );
            current = Some(decision_key);
            pending = Some(guard);
            i += 1;
            continue;
        }
        if lower == "endif" || lower.starts_with("endif ") {
            let Some(ActFrame::If {
                decision_idx,
                decision_key,
                guards,
                mut tails,
                ..
            }) = frames.pop()
            else {
                return Err(line_err(line, "unmatched 'endif' in activity diagram"));
            };
            if let Some(tail) = current.take()
                && tail != decision_key
            {
                tails.push(tail);
            }
            {
                let act = ensure_dict_attr(&mut d.nodes[decision_idx].semantic, "activity");
                act.insert(
                    "branches".to_string(),
                    Attr::Array(guards.iter().map(|s| Attr::str(s.clone())).collect()),
                );
            }
            let merge_key = format!("__merge_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            add_activity_node(d, &merge_key, "merge", "merge", line, parent.as_deref());
            if tails.is_empty() {
                add_activity_edge(d, &decision_key, &merge_key, None, line);
            } else {
                for tail in &tails {
                    add_activity_edge(d, tail, &merge_key, None, line);
                }
            }
            current = Some(merge_key);
            pending = None;
            i += 1;
            continue;
        }
        if lower.starts_with("repeat while") {
            let rest = t["repeat while".len()..].trim();
            let (cond, after) =
                extract_parenthesized(rest).unwrap_or((rest.trim().to_string(), ""));
            let is_label = parse_activity_trailing_label(after, "is");
            let not_label = parse_activity_trailing_label(after, "not");
            let Some(ActFrame::Repeat {
                loop_key,
                backward_idx,
                ..
            }) = frames.pop()
            else {
                return Err(line_err(line, "repeat while without matching repeat"));
            };
            let hex_key = format!("__loop_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            let hex_idx = add_activity_node(
                d,
                &hex_key,
                &cond,
                "loop",
                line,
                parent.as_deref(),
            );
            let start_idx = d.node_index.get(&loop_key).copied();
            {
                let act = ensure_dict_attr(&mut d.nodes[hex_idx].semantic, "activity");
                act.insert("condition".to_string(), Attr::str(cond.clone()));
                act.insert("loop_kind".to_string(), Attr::str("repeat_end"));
                if let Some(label) = &is_label {
                    act.insert("is_label".to_string(), Attr::str(label.clone()));
                }
                if let Some(label) = &not_label {
                    act.insert("not_label".to_string(), Attr::str(label.clone()));
                }
                if let Some(start_idx) = start_idx {
                    act.insert("repeat_start".to_string(), Attr::int(start_idx as i64));
                }
            }
            if let Some(&idx) = d.node_index.get(&loop_key) {
                let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
                act.insert("condition".to_string(), Attr::str(cond.clone()));
                act.insert("loop_kind".to_string(), Attr::str("repeat_start"));
                act.insert("repeat_end".to_string(), Attr::int(hex_idx as i64));
                if let Some(backward_idx) = backward_idx {
                    act.insert("backward".to_string(), Attr::int(backward_idx as i64));
                }
            }
            if let Some(tail) = current.take()
                && tail != hex_key
            {
                add_activity_edge(d, &tail, &hex_key, Some(&cond), line);
            }
            current = Some(hex_key);
            pending = None;
            i += 1;
            continue;
        }
        if lower == "repeat" || lower.starts_with("repeat ") {
            let label = t.get("repeat".len()..).unwrap_or("").trim();
            let key = format!("__loop_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            let label = if label.is_empty() { "repeat" } else { label };
            let idx = add_activity_node(d, &key, label, "loop", line, parent.as_deref());
            {
                let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
                act.insert("loop_kind".to_string(), Attr::str("repeat_start"));
            }
            activity_connect(d, &mut current, &mut pending, &key, line);
            frames.push(ActFrame::Repeat {
                loop_key: key,
                backward_idx: None,
                open_line: line.no,
                open_col: line.col(),
            });
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(t, "backward") {
            let label = rest
                .trim()
                .trim_start_matches(':')
                .trim()
                .trim_end_matches(';')
                .trim();
            let label = if label.is_empty() { "backward" } else { label };
            let repeat_pos = frames
                .iter()
                .rposition(|frame| matches!(frame, ActFrame::Repeat { .. }));
            if let Some(pos) = repeat_pos {
                let key = format!("__backward_{}", d.nodes.len());
                let parent = current_activity_parent(d, &frames, &swimlane);
                let idx =
                    add_activity_node(d, &key, label, "backward", line, parent.as_deref());
                if let Some(ActFrame::Repeat { backward_idx, .. }) = frames.get_mut(pos) {
                    *backward_idx = Some(idx);
                }
            } else {
                let key = format!("__action_{}", d.nodes.len());
                let parent = current_activity_parent(d, &frames, &swimlane);
                add_activity_node(d, &key, label, "action", line, parent.as_deref());
                activity_connect(d, &mut current, &mut pending, &key, line);
            }
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(t, "label") {
            let name = unquote(rest.trim());
            if let Some(from) = current.as_deref()
                && let Some(&idx) = d.node_index.get(from)
            {
                let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
                act.insert("label_after".to_string(), Attr::str(name));
            }
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(t, "goto") {
            let name = unquote(rest.trim());
            if let Some(from) = current.as_deref()
                && let Some(&idx) = d.node_index.get(from)
            {
                let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
                act.insert("goto_target".to_string(), Attr::str(name));
            }
            i += 1;
            continue;
        }
        if lower == "break" || lower.starts_with("break ") {
            if let Some(from) = current.as_deref()
                && let Some(&idx) = d.node_index.get(from)
            {
                let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
                act.insert("break_target".to_string(), Attr::Bool(true));
            }
            i += 1;
            continue;
        }
        if lower == "switch" || lower.starts_with("switch ") || lower.starts_with("switch(") {
            let rest = t["switch".len()..].trim();
            let (cond, _) = parse_activity_if_header(rest);
            let key = format!("__decision_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            let idx = add_activity_node(d, &key, &cond, "decision", line, parent.as_deref());
            activity_connect(d, &mut current, &mut pending, &key, line);
            {
                let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
                act.insert("condition".to_string(), Attr::str(cond));
                act.insert("branches".to_string(), Attr::Array(Vec::new()));
                act.insert("decision_kind".to_string(), Attr::str("switch"));
            }
            frames.push(ActFrame::Switch {
                decision_idx: idx,
                decision_key: key,
                guards: Vec::new(),
                tails: Vec::new(),
                open_line: line.no,
                open_col: line.col(),
            });
            i += 1;
            continue;
        }
        if lower == "case" || lower.starts_with("case ") || lower.starts_with("case(") {
            let rest = t["case".len()..].trim();
            let (guard, _) = parse_activity_if_header(rest);
            let Some(ActFrame::Switch {
                decision_idx,
                decision_key,
                guards,
                tails,
                ..
            }) = frames.last_mut()
            else {
                return Err(line_err(line, "unmatched 'case' in activity diagram"));
            };
            if let Some(tail) = current.take()
                && tail != *decision_key
            {
                tails.push(tail);
            }
            guards.push(guard.clone());
            let decision_idx = *decision_idx;
            let decision_key = decision_key.clone();
            let guards_clone = guards.clone();
            let act = ensure_dict_attr(&mut d.nodes[decision_idx].semantic, "activity");
            act.insert(
                "branches".to_string(),
                Attr::Array(guards_clone.iter().map(|s| Attr::str(s.clone())).collect()),
            );
            current = Some(decision_key);
            pending = Some(guard);
            i += 1;
            continue;
        }
        if lower == "endswitch" || lower.starts_with("endswitch ") {
            let Some(ActFrame::Switch {
                decision_idx,
                decision_key,
                guards,
                mut tails,
                ..
            }) = frames.pop()
            else {
                return Err(line_err(line, "unmatched 'endswitch' in activity diagram"));
            };
            if let Some(tail) = current.take()
                && tail != decision_key
            {
                tails.push(tail);
            }
            {
                let act = ensure_dict_attr(&mut d.nodes[decision_idx].semantic, "activity");
                act.insert(
                    "branches".to_string(),
                    Attr::Array(guards.iter().map(|s| Attr::str(s.clone())).collect()),
                );
            }
            let merge_key = format!("__merge_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            let merge_idx = add_activity_node(d, &merge_key, "merge", "merge", line, parent.as_deref());
            {
                let act = ensure_dict_attr(&mut d.nodes[decision_idx].semantic, "activity");
                act.insert("switch_merge".to_string(), Attr::int(merge_idx as i64));
            }
            for tail in &tails {
                add_activity_edge(d, tail, &merge_key, None, line);
            }
            current = Some(merge_key);
            pending = None;
            i += 1;
            continue;
        }
        if lower == "while" || lower.starts_with("while ") || lower.starts_with("while(") {
            let rest = t["while".len()..].trim();
            let (cond, is_label) = parse_activity_loop_header(rest);
            let key = format!("__loop_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            let idx = add_activity_node(d, &key, &cond, "loop", line, parent.as_deref());
            {
                let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
                act.insert("condition".to_string(), Attr::str(cond.clone()));
                act.insert("loop_kind".to_string(), Attr::str("while"));
                if let Some(label) = &is_label {
                    act.insert("is_label".to_string(), Attr::str(label.clone()));
                }
            }
            activity_connect(d, &mut current, &mut pending, &key, line);
            pending = is_label;
            frames.push(ActFrame::While {
                loop_key: key,
                condition: cond,
                open_line: line.no,
                open_col: line.col(),
            });
            i += 1;
            continue;
        }
        if lower == "endwhile" || lower.starts_with("endwhile ") {
            let rest = t["endwhile".len()..].trim();
            let end_label = parse_activity_endwhile_label(rest);
            let Some(ActFrame::While {
                loop_key,
                condition,
                ..
            }) = frames.pop()
            else {
                return Err(line_err(line, "unmatched 'endwhile' in activity diagram"));
            };
            let body_start = d
                .edges
                .iter()
                .find(|e| e.from == loop_key && e.to != loop_key)
                .map(|e| e.to.clone());
            if let Some(&idx) = d.node_index.get(&loop_key) {
                let act = ensure_dict_attr(&mut d.nodes[idx].semantic, "activity");
                if let Some(label) = &end_label {
                    act.insert("endwhile_label".to_string(), Attr::str(label.clone()));
                }
                if let Some(body_idx) = body_start
                    .as_ref()
                    .and_then(|key| d.node_index.get(key).copied())
                {
                    act.insert("body_start".to_string(), Attr::int(body_idx as i64));
                }
            }
            if let Some(tail) = current.take()
                && tail != loop_key
            {
                add_activity_edge(d, &tail, &loop_key, Some(&condition), line);
            }
            current = Some(loop_key);
            pending = end_label;
            i += 1;
            continue;
        }
        if (lower == "fork"
            || lower.starts_with("fork ")
            || lower == "split"
            || lower.starts_with("split "))
            && lower != "fork again"
            && lower != "split again"
        {
            let is_split = lower.starts_with("split");
            let key = format!("__fork_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            add_activity_node(
                d,
                &key,
                if is_split { "split" } else { "fork" },
                if is_split { "fork" } else { "fork" },
                line,
                parent.as_deref(),
            );
            activity_connect(d, &mut current, &mut pending, &key, line);
            frames.push(ActFrame::Fork {
                fork_key: key,
                tails: Vec::new(),
                is_split,
                open_line: line.no,
                open_col: line.col(),
            });
            i += 1;
            continue;
        }
        if lower == "fork again" || lower == "split again" {
            let Some(ActFrame::Fork {
                fork_key, tails, ..
            }) = frames.last_mut()
            else {
                return Err(line_err(
                    line,
                    "unmatched 'fork again/split again' in activity diagram",
                ));
            };
            if let Some(tail) = current.take()
                && tail != *fork_key
            {
                tails.push(tail);
            }
            current = Some(fork_key.clone());
            pending = None;
            i += 1;
            continue;
        }
        if lower == "end fork"
            || lower == "end split"
            || lower.starts_with("end fork ")
            || lower.starts_with("end split ")
        {
            let Some(ActFrame::Fork {
                fork_key,
                mut tails,
                ..
            }) = frames.pop()
            else {
                return Err(line_err(
                    line,
                    "unmatched 'end fork/end split' in activity diagram",
                ));
            };
            if let Some(tail) = current.take()
                && tail != fork_key
            {
                tails.push(tail);
            }
            let join_key = format!("__join_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            add_activity_node(d, &join_key, "join", "join", line, parent.as_deref());
            if tails.is_empty() {
                add_activity_edge(d, &fork_key, &join_key, None, line);
            } else {
                for tail in &tails {
                    add_activity_edge(d, tail, &join_key, None, line);
                }
            }
            current = Some(join_key);
            pending = None;
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(t, "partition") {
            let bs = split_brace_block(t);
            let header_rest = strip_keyword(&bs.header, "partition")
                .unwrap_or(rest)
                .trim();
            let (label, key) = if header_rest.is_empty() {
                (
                    "partition".to_string(),
                    format!("__partition_{}", d.clusters.len()),
                )
            } else {
                let decl = parse_decl(header_rest, line)?;
                (decl.label, decl.key)
            };
            let parent = current_activity_parent(d, &frames, &swimlane);
            let cidx = d.declare_cluster(&key, &label, "partition", parent.as_deref(), line);
            d.clusters[cidx]
                .body
                .insert("plantuml_kind".to_string(), Attr::str("partition"));
            if bs.opens {
                frames.push(ActFrame::Partition {
                    cluster_idx: cidx,
                    open_line: line.no,
                    open_col: line.col(),
                });
            }
            i += 1;
            continue;
        }
        if t.starts_with(':') {
            let start_line = line.clone();
            let mut text = t[1..].to_string();
            let mut j = i + 1;
            let complete_inline = if let Some(stripped) = text.strip_suffix(';') {
                text = expand_activity_backslash_n(&expand_embedded_newlines(stripped));
                true
            } else {
                false
            };
            if !complete_inline {
                let mut leading_blank_line = text.is_empty();
                loop {
                    if j >= src.lines.len() {
                        return Err(pos_err(
                            start_line.no,
                            start_line.col(),
                            "unterminated activity action (expected ';')",
                        ));
                    }
                    let raw = src.lines[j].text.as_str();
                    if let Some(suffix) = raw.strip_suffix(';') {
                        if !text.is_empty() || leading_blank_line {
                            text.push('\n');
                            leading_blank_line = false;
                        }
                        text.push_str(suffix);
                        j += 1;
                        break;
                    }
                    if !text.is_empty() || leading_blank_line {
                        text.push('\n');
                        leading_blank_line = false;
                    }
                    text.push_str(raw);
                    j += 1;
                }
            }
            let label = text;
            let key = format!("__action_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            let idx = add_activity_node(d, &key, &label, "action", line, parent.as_deref());
            d.nodes[idx]
                .body
                .insert("text".to_string(), Attr::str(label.clone()));
            activity_connect(d, &mut current, &mut pending, &key, line);
            i = j;
            continue;
        }
        if (t.contains("-->") || t.contains("->")) && !t.starts_with(':') {
            let (head, label) = split_label_quoted(t);
            if let Some((start, end)) = find_arrow_span(&head) {
                let left_side = head[..start].trim();
                let right_side = head[end..].trim();
                if !left_side.is_empty() && !right_side.is_empty() {
                    let left_key =
                        legacy_activity_node(d, left_side, line, false, &frames, &swimlane);
                    let right_key =
                        legacy_activity_node(d, right_side, line, true, &frames, &swimlane);
                    add_activity_edge(d, &left_key, &right_key, label.as_deref(), line);
                    current = Some(right_key);
                    pending = None;
                    i += 1;
                    continue;
                }
            }
        }
        if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 {
            let label = unquote(t);
            let key = format!("__legacy_{}", d.nodes.len());
            let parent = current_activity_parent(d, &frames, &swimlane);
            add_activity_node(d, &key, &label, "action", line, parent.as_deref());
            d.register_alias(&label, &key);
            activity_connect(d, &mut current, &mut pending, &key, line);
            i += 1;
            continue;
        }
        if t.starts_with("-->") || t.starts_with("->") {
            let rest = t.trim_start_matches('-').trim_start_matches('>').trim();
            let (head, _) = split_label_quoted(rest);
            let label = unquote(head.trim());
            if label.is_empty() {
                i += 1;
                continue;
            }
            let key = d.resolve_key(&label);
            if !d.node_index.contains_key(&key) {
                let parent = current_activity_parent(d, &frames, &swimlane);
                add_activity_node(d, &key, &label, "action", line, parent.as_deref());
                d.register_alias(&label, &key);
            }
            activity_connect(d, &mut current, &mut pending, &key, line);
            i += 1;
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in activity diagram: {t}"),
        ));
    }
    if let Some(frame) = frames.last() {
        let (open_line, open_col, what) = match frame {
            ActFrame::Partition {
                open_line,
                open_col,
                ..
            } => (*open_line, *open_col, "partition"),
            ActFrame::If {
                open_line,
                open_col,
                ..
            } => (*open_line, *open_col, "if"),
            ActFrame::While {
                open_line,
                open_col,
                ..
            } => (*open_line, *open_col, "while"),
            ActFrame::Fork {
                open_line,
                open_col,
                is_split,
                ..
            } => (
                *open_line,
                *open_col,
                if *is_split { "split" } else { "fork" },
            ),
            ActFrame::Repeat {
                open_line,
                open_col,
                ..
            } => (*open_line, *open_col, "repeat"),
            ActFrame::Switch {
                open_line,
                open_col,
                ..
            } => (*open_line, *open_col, "switch"),
        };
        return Err(pos_err(
            open_line,
            open_col,
            format!("unterminated {what} block in activity diagram"),
        ));
    }
    Ok(())
}

struct StateFrame {
    cluster_key: String,
    open_line: u32,
    open_col: u32,
}

fn add_state_special_node(
    d: &mut Diagram,
    key: &str,
    kind: &str,
    line: &Line,
    parent: Option<&str>,
) -> String {
    let key = d.resolve_key(key);
    if !d.node_index.contains_key(&key) {
        let idx = d.declare_node(&key, "*", "state", Some("circle"), line);
        d.node_parent(idx, parent);
        let st = ensure_dict_attr(&mut d.nodes[idx].semantic, "state");
        st.insert("kind".to_string(), Attr::str(kind));
    }
    key
}

fn parse_state(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut frames: Vec<StateFrame> = Vec::new();
    let mut i = 0usize;
    let mut special_counter = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if t == "}" {
            if frames.pop().is_none() {
                return Err(line_err(line, "unmatched '}' in state diagram"));
            }
            i += 1;
            continue;
        }
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            let parent = frames.last().map(|f| f.cluster_key.as_str());
            add_note_node(d, note, parent, line, "state_note");
            continue;
        }
        let parent_cluster = frames.last().map(|f| f.cluster_key.clone());
        let scope = parent_cluster
            .clone()
            .unwrap_or_else(|| "__root__".to_string());
        if let Some(rest0) = strip_keyword(t, "state") {
            let bs = split_brace_block(t);
            let header = bs.header.as_str();
            let rest = strip_keyword(header, "state").unwrap_or(rest0).trim();
            if rest.is_empty() {
                return Err(line_err(line, "missing state name"));
            }
            let (decl_part, description) = split_label_quoted(rest);
            let decl = parse_decl(&decl_part, line)?;
            let stereo = decl
                .stereotype
                .clone()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let state_kind = if stereo.contains("choice") {
                "choice"
            } else if stereo.contains("fork") {
                "fork"
            } else if stereo.contains("join") {
                "join"
            } else if stereo.contains("history") {
                "history"
            } else if stereo.contains("end") {
                "end"
            } else if bs.opens {
                "composite"
            } else {
                "state"
            };
            let shape = match state_kind {
                "choice" => "diamond",
                "fork" | "join" => "bar",
                "end" => "circle",
                "history" => "circle",
                _ => "roundRect",
            };
            let idx = d.declare_node(&decl.key, &decl.label, "state", Some(shape), line);
            d.node_parent(idx, parent_cluster.as_deref());
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            if let Some(stereo) = &decl.stereotype {
                d.nodes[idx]
                    .body
                    .insert("stereotype".to_string(), Attr::str(stereo.clone()));
            }
            if let Some(color) = &decl.color {
                d.nodes[idx]
                    .body
                    .insert("color".to_string(), Attr::str(color.clone()));
                d.nodes[idx].style = Some(style_for_color(color));
            }
            {
                let st = ensure_dict_attr(&mut d.nodes[idx].semantic, "state");
                st.insert("kind".to_string(), Attr::str(state_kind));
                if let Some(stereo) = &decl.stereotype {
                    st.insert("stereotype".to_string(), Attr::str(stereo.clone()));
                }
                if let Some(desc) = &description {
                    st.insert("description".to_string(), Attr::str(desc.clone()));
                    d.nodes[idx]
                        .body
                        .insert("description".to_string(), Attr::str(desc.clone()));
                }
            }
            if bs.opens {
                let cidx = d.declare_cluster(
                    &decl.key,
                    &decl.label,
                    "state",
                    parent_cluster.as_deref(),
                    line,
                );
                d.clusters[cidx]
                    .body
                    .insert("plantuml_kind".to_string(), Attr::str("state"));
                if let Some(stereo) = &decl.stereotype {
                    d.clusters[cidx]
                        .body
                        .insert("stereotype".to_string(), Attr::str(stereo.clone()));
                }
                if let Some(color) = &decl.color {
                    d.clusters[cidx].style = Some(style_for_color(color));
                }
                d.nodes[idx]
                    .body
                    .insert("composite".to_string(), Attr::bool(true));
                frames.push(StateFrame {
                    cluster_key: decl.key,
                    open_line: line.no,
                    open_col: line.col(),
                });
            }
            i += 1;
            continue;
        }
        if t == "--" || t == "---" || t == "||" {
            let mut payload = BTreeMap::new();
            payload.insert("diagram_kind".to_string(), Attr::str("state"));
            payload.insert("separator".to_string(), Attr::str(t.to_string()));
            payload.insert("line".to_string(), Attr::int(line.no as i64));
            d.extensions.push(ExtensionRec {
                kind: "plantuml.state.concurrent".to_string(),
                payload,
                line: line.no,
                col: line.col(),
            });
            i += 1;
            continue;
        }
        if let Some(rel) = split_relation(t) {
            let from_key = if rel.from == "[*]" {
                special_counter += 1;
                let key = format!("__start_{scope}_{special_counter}");
                add_state_special_node(d, &key, "initial", line, parent_cluster.as_deref())
            } else {
                d.endpoint_node(&rel.from, "state", line)
            };
            let to_key = if rel.to == "[*]" {
                special_counter += 1;
                let key = format!("__end_{scope}_{special_counter}");
                add_state_special_node(d, &key, "final", line, parent_cluster.as_deref())
            } else {
                d.endpoint_node(&rel.to, "state", line)
            };
            let label = rel.label.clone();
            d.add_edge(from_key, to_key, label.clone(), None, "transition", line);
            if let Some(edge) = d.edges.last_mut() {
                let mut st = BTreeMap::new();
                st.insert("kind".to_string(), Attr::str("transition"));
                if let Some(l) = &label {
                    st.insert("guard".to_string(), Attr::str(l.clone()));
                }
                edge.semantic.insert("state".to_string(), Attr::Dict(st));
                edge.body
                    .insert("arrow".to_string(), Attr::str(rel.arrow.clone()));
                if rel.reversed {
                    edge.body.insert("reversed".to_string(), Attr::bool(true));
                }
            }
            i += 1;
            continue;
        }
        if let Some(colon) = find_top_level_char(t, ':') {
            let left = t.get(..colon).unwrap_or("").trim();
            let right = t.get(colon + 1..).unwrap_or("").trim();
            if !left.is_empty() && !right.is_empty() {
                let name = normalize_endpoint(left);
                let key = d.endpoint_node(&name, "state", line);
                let mut description = right.to_string();
                let mut j = i + 1;
                let mut prev = line.text.trim_end().to_string();
                while prev.ends_with('\\') && j < src.lines.len() {
                    let next = src.lines[j].trimmed().to_string();
                    description.push('\n');
                    description.push_str(&next);
                    prev = next;
                    j += 1;
                }
                if let Some(&idx) = d.node_index.get(&key) {
                    let existing = d.nodes[idx].body.get("description").and_then(|a| match a {
                        Attr::Str(s) => Some(s.clone()),
                        _ => None,
                    });
                    let combined = match existing {
                        Some(old) if !old.is_empty() => format!("{}\n{}", old, description),
                        _ => description.clone(),
                    };
                    d.nodes[idx]
                        .body
                        .insert("description".to_string(), Attr::str(combined.clone()));
                    let st = ensure_dict_attr(&mut d.nodes[idx].semantic, "state");
                    st.insert("description".to_string(), Attr::str(combined));
                }
                i = j;
                continue;
            }
        }
        return Err(line_err(
            line,
            format!("unexpected line in state diagram: {t}"),
        ));
    }
    if let Some(frame) = frames.last() {
        return Err(pos_err(
            frame.open_line,
            frame.open_col,
            format!("unterminated state block '{}'", frame.cluster_key),
        ));
    }
    Ok(())
}

struct ClusterFrame {
    cluster_key: String,
    open_line: u32,
    open_col: u32,
    what: String,
}

fn parse_component(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut frames: Vec<ClusterFrame> = Vec::new();
    let mut i = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if t == "}" {
            if frames.pop().is_none() {
                return Err(line_err(
                    line,
                    "unmatched '}' in component/deployment diagram",
                ));
            }
            i += 1;
            continue;
        }
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            let parent = frames.last().map(|f| f.cluster_key.as_str());
            add_note_node(d, note, parent, line, "component_note");
            continue;
        }
        let parent_cluster = frames.last().map(|f| f.cluster_key.clone());
        let bs = split_brace_block(t);
        let header = bs.header.as_str();
        let mut declaration_handled = false;
        if let Some(rest) = strip_keyword(header, "()") {
            declaration_handled = true;
            let decl = parse_decl(rest, line)?;
            let idx = d.declare_node(&decl.key, &decl.label, "interface", Some("circle"), line);
            d.node_parent(idx, parent_cluster.as_deref());
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            d.nodes[idx]
                .body
                .insert("uml_kind".to_string(), Attr::str("interface"));
            if let Some(stereo) = &decl.stereotype {
                d.nodes[idx]
                    .body
                    .insert("stereotype".to_string(), Attr::str(stereo.clone()));
            }
            if let Some(color) = &decl.color {
                d.nodes[idx]
                    .body
                    .insert("color".to_string(), Attr::str(color.clone()));
                d.nodes[idx].style = Some(style_for_color(color));
            }
        }
        if !declaration_handled && (header.starts_with("()") || header.starts_with("( )")) {
            let rest = header
                .trim_start_matches('(')
                .trim_start()
                .trim_start_matches(')')
                .trim();
            if rest.is_empty() {
                return Err(line_err(line, "missing interface name"));
            }
            declaration_handled = true;
            let decl = parse_decl(rest, line)?;
            let idx = d.declare_node(&decl.key, &decl.label, "interface", Some("circle"), line);
            d.node_parent(idx, parent_cluster.as_deref());
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            d.nodes[idx]
                .body
                .insert("uml_kind".to_string(), Attr::str("interface"));
        }
        if !declaration_handled {
            for kw in [
                "component",
                "node",
                "database",
                "folder",
                "frame",
                "artifact",
                "agent",
                "queue",
                "stack",
                "cloud",
                "rectangle",
                "storage",
                "file",
                "card",
                "circle",
                "port",
                "collections",
                "interface",
                "class",
                "package",
                "namespace",
            ] {
                if let Some(rest) = strip_keyword(header, kw) {
                    declaration_handled = true;
                    let decl = parse_decl_with_bracket_label(rest, line)?;
                    let shape = match kw {
                        "component" => "component",
                        "node" => "box3d",
                        "database" => "cylinder",
                        "folder" => "folder",
                        "queue" => "queue",
                        "cloud" => "cloud",
                        "interface" => "circle",
                        "artifact" => "artifact",
                        "agent" => "actor",
                        _ => "rect",
                    };
                    let idx = d.declare_node(&decl.key, &decl.label, kw, Some(shape), line);
                    d.node_parent(idx, parent_cluster.as_deref());
                    if decl.label != decl.key {
                        d.register_alias(&decl.label, &decl.key);
                    }
                    d.nodes[idx]
                        .body
                        .insert("uml_kind".to_string(), Attr::str(kw));
                    if let Some(stereo) = &decl.stereotype {
                        d.nodes[idx]
                            .body
                            .insert("stereotype".to_string(), Attr::str(stereo.clone()));
                    }
                    if let Some(color) = &decl.color {
                        d.nodes[idx]
                            .body
                            .insert("color".to_string(), Attr::str(color.clone()));
                        d.nodes[idx].style = Some(style_for_color(color));
                    }
                    if bs.opens {
                        let cidx = d.declare_cluster(
                            &decl.key,
                            &decl.label,
                            kw,
                            parent_cluster.as_deref(),
                            line,
                        );
                        d.clusters[cidx]
                            .body
                            .insert("plantuml_kind".to_string(), Attr::str(kw));
                        if let Some(color) = &decl.color {
                            d.clusters[cidx].style = Some(style_for_color(color));
                        }
                        d.nodes[idx]
                            .body
                            .insert("composite".to_string(), Attr::bool(true));
                        frames.push(ClusterFrame {
                            cluster_key: decl.key,
                            open_line: line.no,
                            open_col: line.col(),
                            what: format!("{kw} block"),
                        });
                    }
                    break;
                }
            }
        }
        if declaration_handled {
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(t, "portout").or_else(|| strip_keyword(t, "portin")) {
            let name = unquote(rest.trim());
            if !name.is_empty() {
                let key = d.endpoint_node(&name, "port", line);
                if let Some(&idx) = d.node_index.get(&key) {
                    d.nodes[idx].body.insert(
                        "port_kind".to_string(),
                        Attr::str(if t.to_ascii_lowercase().starts_with("portout") {
                            "portout"
                        } else {
                            "portin"
                        }),
                    );
                    d.node_parent(idx, parent_cluster.as_deref());
                }
            }
            i += 1;
            continue;
        }
        if let Some(rel) = split_relation(t) {
            let from = d.endpoint_node(&rel.from, "component", line);
            let to = d.endpoint_node(&rel.to, "component", line);
            let relation = relation_kind_for_arrow(&rel.arrow);
            let edge_kind = relation_edge_kind(&rel.arrow);
            d.add_edge(from, to, rel.label.clone(), Some(relation), edge_kind, line);
            if let Some(edge) = d.edges.last_mut() {
                edge.body
                    .insert("arrow".to_string(), Attr::str(rel.arrow.clone()));
                if let Some(m) = &rel.from_mult {
                    edge.body
                        .insert("source_multiplicity".to_string(), Attr::str(m.clone()));
                }
                if let Some(m) = &rel.to_mult {
                    edge.body
                        .insert("target_multiplicity".to_string(), Attr::str(m.clone()));
                }
                if rel.reversed {
                    edge.body.insert("reversed".to_string(), Attr::bool(true));
                }
            }
            i += 1;
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in component/deployment diagram: {t}"),
        ));
    }
    if let Some(frame) = frames.last() {
        return Err(pos_err(
            frame.open_line,
            frame.open_col,
            format!("unterminated {}", frame.what),
        ));
    }
    Ok(())
}

struct UseCaseFrame {
    cluster_key: String,
    open_line: u32,
    open_col: u32,
    what: String,
}

fn parse_alias_suffix(rest: &str) -> Option<String> {
    let trimmed = rest.trim();
    if let Some(after) = strip_keyword(trimmed, "as") {
        let tok = tokenize_quoted(after).into_iter().next()?;
        return Some(unquote(&tok));
    }
    None
}

fn parse_usecase(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut frames: Vec<UseCaseFrame> = Vec::new();
    let mut i = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if t == "}" {
            if frames.pop().is_none() {
                return Err(line_err(line, "unmatched '}' in usecase diagram"));
            }
            i += 1;
            continue;
        }
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            let parent = frames.last().map(|f| f.cluster_key.as_str());
            add_note_node(d, note, parent, line, "usecase_note");
            continue;
        }
        if let Some(rel) = split_relation(t) {
            let from = d.endpoint_node(&rel.from, "usecase", line);
            let to = d.endpoint_node(&rel.to, "usecase", line);
            let mut relation = relation_kind_for_arrow(&rel.arrow).to_string();
            if let Some(label) = &rel.label {
                let low = label.to_ascii_lowercase();
                if low.contains("include") {
                    relation = "include".to_string();
                } else if low.contains("extend") {
                    relation = "extend".to_string();
                }
            }
            let edge_kind = relation_edge_kind(&rel.arrow);
            d.add_edge(
                from,
                to,
                rel.label.clone(),
                Some(&relation),
                edge_kind,
                line,
            );
            if let Some(edge) = d.edges.last_mut() {
                edge.body
                    .insert("arrow".to_string(), Attr::str(rel.arrow.clone()));
                if rel.reversed {
                    edge.body.insert("reversed".to_string(), Attr::bool(true));
                }
            }
            i += 1;
            continue;
        }
        let parent_cluster = frames.last().map(|f| f.cluster_key.clone());
        let bs = split_brace_block(t);
        let header = bs.header.as_str();
        let mut handled = false;
        if let Some(rest) = strip_keyword(header, "actor") {
            handled = true;
            let decl = parse_decl(rest, line)?;
            let idx = d.declare_node(&decl.key, &decl.label, "actor", Some("actor"), line);
            d.node_parent(idx, parent_cluster.as_deref());
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            d.nodes[idx]
                .body
                .insert("uml_kind".to_string(), Attr::str("actor"));
            if let Some(color) = &decl.color {
                d.nodes[idx].style = Some(style_for_color(color));
            }
        }
        if !handled && let Some(rest) = strip_keyword(header, "usecase") {
            handled = true;
            let decl = parse_decl(rest, line)?;
            let idx = d.declare_node(&decl.key, &decl.label, "usecase", Some("ellipse"), line);
            d.node_parent(idx, parent_cluster.as_deref());
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            d.nodes[idx]
                .body
                .insert("uml_kind".to_string(), Attr::str("usecase"));
            if let Some(color) = &decl.color {
                d.nodes[idx].style = Some(style_for_color(color));
            }
        }
        if !handled && t.starts_with(':') && t.len() > 2 {
            if let Some(close_rel) = t[1..].find(':') {
                handled = true;
                let label = t[1..1 + close_rel].trim().to_string();
                let after = t[1 + close_rel + 1..].trim();
                let alias = parse_alias_suffix(after);
                let key = alias.unwrap_or_else(|| label.clone());
                let idx = d.declare_node(&key, &label, "actor", Some("actor"), line);
                d.node_parent(idx, parent_cluster.as_deref());
                if key != label {
                    d.register_alias(&label, &key);
                }
                d.nodes[idx]
                    .body
                    .insert("uml_kind".to_string(), Attr::str("actor"));
            }
        }
        if !handled && t.starts_with('(') && !t.starts_with("()") {
            if let Some(close) = t[1..].find(')') {
                handled = true;
                let raw_label = t[1..1 + close].trim().to_string();
                let label = unquote(&raw_label);
                let after = t[1 + close + 1..].trim();
                let alias = parse_alias_suffix(after);
                let key = alias.unwrap_or_else(|| label.clone());
                let idx = d.declare_node(&key, &label, "usecase", Some("ellipse"), line);
                d.node_parent(idx, parent_cluster.as_deref());
                if key != label {
                    d.register_alias(&label, &key);
                }
                d.nodes[idx]
                    .body
                    .insert("uml_kind".to_string(), Attr::str("usecase"));
            }
        }
        if !handled {
            for kw in ["rectangle", "package", "frame"] {
                if let Some(rest) = strip_keyword(header, kw) {
                    handled = true;
                    let decl = parse_decl(rest, line)?;
                    if decl.label != decl.key {
                        d.register_alias(&decl.label, &decl.key);
                    }
                    let cidx = d.declare_cluster(
                        &decl.key,
                        &decl.label,
                        kw,
                        parent_cluster.as_deref(),
                        line,
                    );
                    d.clusters[cidx]
                        .body
                        .insert("plantuml_kind".to_string(), Attr::str(kw));
                    if let Some(color) = &decl.color {
                        d.clusters[cidx].style = Some(style_for_color(color));
                    }
                    if bs.opens {
                        frames.push(UseCaseFrame {
                            cluster_key: decl.key,
                            open_line: line.no,
                            open_col: line.col(),
                            what: format!("{kw} block"),
                        });
                    }
                    break;
                }
            }
        }
        if handled {
            i += 1;
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in usecase diagram: {t}"),
        ));
    }
    if let Some(frame) = frames.last() {
        return Err(pos_err(
            frame.open_line,
            frame.open_col,
            format!("unterminated {}", frame.what),
        ));
    }
    Ok(())
}

struct ObjectFrame {
    node_idx: usize,
    is_map: bool,
    open_line: u32,
    open_col: u32,
}

fn parse_object_field(d: &mut Diagram, node_idx: usize, text: &str, is_map: bool) {
    let t = text.trim();
    if t.is_empty() {
        return;
    }
    let mut dict = BTreeMap::new();
    dict.insert("raw".to_string(), Attr::str(t.to_string()));
    if is_map {
        if let Some((k, v)) = t.split_once("=>") {
            dict.insert("kind".to_string(), Attr::str("entry"));
            dict.insert("key".to_string(), Attr::str(unquote(k.trim())));
            dict.insert("value".to_string(), Attr::str(unquote(v.trim())));
        } else {
            dict.insert("kind".to_string(), Attr::str("entry"));
            dict.insert("value".to_string(), Attr::str(t.to_string()));
        }
    } else if let Some((k, v)) = t.split_once('=') {
        dict.insert("kind".to_string(), Attr::str("field"));
        dict.insert("name".to_string(), Attr::str(k.trim().to_string()));
        dict.insert("value".to_string(), Attr::str(unquote(v.trim())));
    } else {
        dict.insert("kind".to_string(), Attr::str("field"));
        dict.insert("name".to_string(), Attr::str(t.to_string()));
    }
    push_dict_array(d, node_idx, "member", dict);
}

fn parse_object(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut frames: Vec<ObjectFrame> = Vec::new();
    let mut i = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if t == "}" {
            if frames.pop().is_none() {
                return Err(line_err(line, "unmatched '}' in object diagram"));
            }
            i += 1;
            continue;
        }
        if let Some(frame) = frames.last() {
            let node_idx = frame.node_idx;
            let is_map = frame.is_map;
            if t.contains(';') {
                for part in t.split(';') {
                    parse_object_field(d, node_idx, part, is_map);
                }
            } else {
                parse_object_field(d, node_idx, t, is_map);
            }
            i += 1;
            continue;
        }
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            add_note_node(d, note, None, line, "object_note");
            continue;
        }
        if let Some(rel) = split_relation(t) {
            let from = d.endpoint_node(&rel.from, "object", line);
            let to = d.endpoint_node(&rel.to, "object", line);
            let relation = relation_kind_for_arrow(&rel.arrow);
            let edge_kind = relation_edge_kind(&rel.arrow);
            d.add_edge(from, to, rel.label.clone(), Some(relation), edge_kind, line);
            if let Some(edge) = d.edges.last_mut() {
                edge.body
                    .insert("arrow".to_string(), Attr::str(rel.arrow.clone()));
                if let Some(m) = &rel.from_mult {
                    edge.body
                        .insert("source_multiplicity".to_string(), Attr::str(m.clone()));
                }
                if let Some(m) = &rel.to_mult {
                    edge.body
                        .insert("target_multiplicity".to_string(), Attr::str(m.clone()));
                }
                if rel.reversed {
                    edge.body.insert("reversed".to_string(), Attr::bool(true));
                }
            }
            i += 1;
            continue;
        }
        let is_map = strip_keyword(t, "map").is_some();
        let is_object = strip_keyword(t, "object").is_some();
        if is_map || is_object {
            let kw = if is_map { "map" } else { "object" };
            let bs = split_brace_block(t);
            let header = bs.header.as_str();
            let rest = strip_keyword(header, kw).unwrap_or("").trim();
            if rest.is_empty() {
                return Err(line_err(line, format!("missing {kw} name")));
            }
            let decl = parse_decl(rest, line)?;
            let idx = d.declare_node(&decl.key, &decl.label, kw, Some("rect"), line);
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            d.nodes[idx]
                .body
                .insert("uml_kind".to_string(), Attr::str(kw));
            if let Some(stereo) = &decl.stereotype {
                d.nodes[idx]
                    .body
                    .insert("stereotype".to_string(), Attr::str(stereo.clone()));
            }
            if let Some(color) = &decl.color {
                d.nodes[idx]
                    .body
                    .insert("color".to_string(), Attr::str(color.clone()));
                d.nodes[idx].style = Some(style_for_color(color));
            }
            if let Some(inline) = &bs.inline
                && !inline.trim().is_empty()
            {
                parse_object_field(d, idx, inline, is_map);
            }
            if bs.opens {
                frames.push(ObjectFrame {
                    node_idx: idx,
                    is_map,
                    open_line: line.no,
                    open_col: line.col(),
                });
            }
            i += 1;
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in object diagram: {t}"),
        ));
    }
    if let Some(frame) = frames.last() {
        return Err(pos_err(
            frame.open_line,
            frame.open_col,
            format!("unterminated object block (expected '}}')"),
        ));
    }
    Ok(())
}

fn parse_archimate(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut i = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(t, "archimate") {
            let decl = parse_decl(rest, line)?;
            let shape = if decl
                .stereotype
                .as_deref()
                .map(|s| s.to_ascii_lowercase().contains("actor"))
                .unwrap_or(false)
            {
                "actor"
            } else {
                "rect"
            };
            let idx = d.declare_node(&decl.key, &decl.label, "archimate", Some(shape), line);
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            d.nodes[idx]
                .body
                .insert("uml_kind".to_string(), Attr::str("archimate"));
            let layer = decl
                .color
                .as_deref()
                .map(|c| c.trim_start_matches('#').to_string());
            if let Some(color) = &decl.color {
                d.nodes[idx]
                    .body
                    .insert("color".to_string(), Attr::str(color.clone()));
                d.nodes[idx].style = Some(style_for_color(color));
            }
            let mut arch = BTreeMap::new();
            arch.insert("kind".to_string(), Attr::str("archimate"));
            if let Some(layer) = &layer {
                arch.insert("layer".to_string(), Attr::str(layer.clone()));
            }
            if let Some(stereo) = &decl.stereotype {
                arch.insert("stereotype".to_string(), Attr::str(stereo.clone()));
                d.nodes[idx]
                    .body
                    .insert("stereotype".to_string(), Attr::str(stereo.clone()));
            }
            d.nodes[idx]
                .semantic
                .insert("architecture".to_string(), Attr::Dict(arch));
            i += 1;
            continue;
        }
        if let Some(rel) = split_relation(t) {
            let from = d.endpoint_node(&rel.from, "archimate", line);
            let to = d.endpoint_node(&rel.to, "archimate", line);
            let relation = relation_kind_for_arrow(&rel.arrow);
            let edge_kind = relation_edge_kind(&rel.arrow);
            d.add_edge(from, to, rel.label.clone(), Some(relation), edge_kind, line);
            if let Some(edge) = d.edges.last_mut() {
                edge.body
                    .insert("arrow".to_string(), Attr::str(rel.arrow.clone()));
            }
            i += 1;
            continue;
        }
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            add_note_node(d, note, None, line, "archimate_note");
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in archimate diagram: {t}"),
        ));
    }
    Ok(())
}

fn parse_erd_field(text: &str) -> BTreeMap<String, Attr> {
    let raw = text.trim();
    let mut dict = BTreeMap::new();
    dict.insert("raw".to_string(), Attr::str(raw.to_string()));
    let mut cleaned = raw.to_string();
    if let Some(a) = cleaned.find("<<")
        && let Some(b_rel) = cleaned[a + 2..].find(">>")
    {
        let b = a + 2 + b_rel;
        dict.insert(
            "stereotype".to_string(),
            Attr::str(cleaned[a + 2..b].trim().to_string()),
        );
        cleaned = format!("{}{}", &cleaned[..a], &cleaned[b + 2..]);
        cleaned = cleaned.trim().to_string();
    }
    let mut before = cleaned.clone();
    if let Some((left, right)) = before.clone().split_once(':') {
        before = left.trim().to_string();
        let ty = right.trim().to_string();
        if !ty.is_empty() {
            dict.insert("type".to_string(), Attr::str(ty));
        }
    }
    let mut name = before.trim().to_string();
    if let Some((left, right)) = before.split_once(" as ") {
        dict.insert("label".to_string(), Attr::str(unquote(left.trim())));
        name = unquote(right.trim());
    } else {
        name = unquote(&name);
    }
    let mut is_key = false;
    if name.starts_with('*') {
        is_key = true;
        name = name[1..].trim().to_string();
    }
    if name.starts_with('+') {
        name = name[1..].trim().to_string();
    }
    if name.starts_with('-') || name.starts_with('#') || name.starts_with('~') {
        name = name[1..].trim().to_string();
    }
    if let Some((l, r)) = name.split_once(" as ") {
        dict.insert("label".to_string(), Attr::str(unquote(l.trim())));
        name = unquote(r.trim());
    }
    if is_key {
        dict.insert("key".to_string(), Attr::bool(true));
    }
    dict.insert("name".to_string(), Attr::str(name));
    dict
}

struct ChenFrame {
    node_idx: usize,
    fields: Vec<Attr>,
    nested: Vec<(BTreeMap<String, Attr>, Vec<Attr>)>,
    open_line: u32,
    open_col: u32,
    what: String,
}

fn chen_finalize(d: &mut Diagram, frame: ChenFrame) {
    let entry = ensure_dict_attr(&mut d.nodes[frame.node_idx].semantic, "entity");
    entry.insert("fields".to_string(), Attr::Array(frame.fields));
}

fn split_chen_link(line: &str) -> Option<(String, String, String, String)> {
    let tokens = tokenize_quoted(line);
    if tokens.len() < 3 {
        return None;
    }
    for idx in 1..tokens.len() - 1 {
        let tok = &tokens[idx];
        if tok.starts_with('"') {
            continue;
        }
        let is_op = (tok.contains('-') || tok.contains('='))
            && tok.len() >= 3
            && !tok.chars().all(|c| c.is_ascii_alphabetic());
        if is_op {
            let left = tokens[..idx].join(" ");
            let right = tokens[idx + 1].clone();
            let extra = if idx + 2 < tokens.len() {
                tokens[idx + 2..].join(" ")
            } else {
                String::new()
            };
            return Some((unquote(&left), tok.clone(), unquote(&right), extra));
        }
    }
    None
}

fn parse_erd_chen(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut frames: Vec<ChenFrame> = Vec::new();
    let mut i = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if t == "}" {
            let Some(frame) = frames.last_mut() else {
                return Err(line_err(line, "unmatched '}' in ER diagram"));
            };
            if let Some((mut field, children)) = frame.nested.pop() {
                field.insert("children".to_string(), Attr::Array(children));
                if let Some((_, parent_children)) = frame.nested.last_mut() {
                    parent_children.push(Attr::Dict(field));
                } else {
                    frame.fields.push(Attr::Dict(field));
                }
            } else {
                let frame = frames.pop().unwrap();
                chen_finalize(d, frame);
            }
            i += 1;
            continue;
        }
        if let Some(frame) = frames.last_mut() {
            if t.ends_with('{') {
                let header = t[..t.len() - 1].trim();
                let field = parse_erd_field(header);
                frame.nested.push((field, Vec::new()));
            } else {
                let field = parse_erd_field(t);
                if let Some((_, children)) = frame.nested.last_mut() {
                    children.push(Attr::Dict(field));
                } else {
                    frame.fields.push(Attr::Dict(field));
                }
            }
            i += 1;
            continue;
        }
        let bs = split_brace_block(t);
        let header = bs.header.as_str();
        if let Some(rest) =
            strip_keyword(header, "entity").or_else(|| strip_keyword(header, "relationship"))
        {
            let is_rel = strip_keyword(header, "relationship").is_some();
            let kw = if is_rel { "relationship" } else { "entity" };
            let decl = parse_decl(rest, line)?;
            let shape = if is_rel { "diamond" } else { "rect" };
            let element_kind = if is_rel { "relation" } else { "entity" };
            let idx = d.declare_node(&decl.key, &decl.label, element_kind, Some(shape), line);
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            d.nodes[idx]
                .body
                .insert("uml_kind".to_string(), Attr::str(kw));
            d.nodes[idx]
                .body
                .insert("erd_flavor".to_string(), Attr::str("chen"));
            if let Some(stereo) = &decl.stereotype {
                d.nodes[idx]
                    .body
                    .insert("stereotype".to_string(), Attr::str(stereo.clone()));
            }
            if let Some(color) = &decl.color {
                d.nodes[idx]
                    .body
                    .insert("color".to_string(), Attr::str(color.clone()));
                d.nodes[idx].style = Some(style_for_color(color));
            }
            {
                let ent = ensure_dict_attr(&mut d.nodes[idx].semantic, "entity");
                ent.insert("kind".to_string(), Attr::str(kw));
                ent.insert("fields".to_string(), Attr::Array(Vec::new()));
                if let Some(stereo) = &decl.stereotype {
                    ent.insert("stereotype".to_string(), Attr::str(stereo.clone()));
                }
            }
            if bs.opens {
                frames.push(ChenFrame {
                    node_idx: idx,
                    fields: Vec::new(),
                    nested: Vec::new(),
                    open_line: line.no,
                    open_col: line.col(),
                    what: kw.to_string(),
                });
            }
            i += 1;
            continue;
        }
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            add_note_node(d, note, None, line, "erd_note");
            continue;
        }
        if let Some((left, op, right, extra)) = split_chen_link(t) {
            let from = d.endpoint_node(&left, "entity", line);
            let to = d.endpoint_node(&right, "entity", line);
            let edge_kind = if op.contains('>') || op.contains('<') {
                "directed"
            } else {
                "undirected"
            };
            d.add_edge(from, to, None, Some("association"), edge_kind, line);
            if let Some(edge) = d.edges.last_mut() {
                edge.body
                    .insert("chen_operator".to_string(), Attr::str(op.clone()));
                edge.body
                    .insert("erd_flavor".to_string(), Attr::str("chen"));
                let card: String = op.trim_matches('-').trim_matches('=').to_string();
                if !card.is_empty() {
                    edge.body.insert("cardinality".to_string(), Attr::str(card));
                }
                if !extra.is_empty() {
                    edge.body.insert("connected".to_string(), Attr::str(extra));
                }
            }
            i += 1;
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in Chen ER diagram: {t}"),
        ));
    }
    if let Some(frame) = frames.last() {
        return Err(pos_err(
            frame.open_line,
            frame.open_col,
            format!("unterminated {} block in ER diagram", frame.what),
        ));
    }
    Ok(())
}

struct ErdFrame {
    node_idx: usize,
    fields: Vec<Attr>,
    open_line: u32,
    open_col: u32,
}

fn split_crowfoot(head: &str) -> Option<(String, String, String)> {
    let mut in_quote = false;
    let mut escaped = false;
    let bytes = head.as_bytes();
    for (i, ch) in head.char_indices() {
        if in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        if ch == '"' {
            in_quote = true;
            continue;
        }
        if (ch == '-' || ch == '.') && i + 1 < bytes.len() && bytes[i + 1] == ch as u8 {
            let mut start = i;
            while start > 0 {
                let prev = head[..start].chars().last().unwrap();
                if matches!(prev, '|' | 'o' | '}' | '{') {
                    start -= prev.len_utf8();
                } else {
                    break;
                }
            }
            let mut end = i + 2;
            while end < head.len() {
                let next = head[end..].chars().next().unwrap();
                if matches!(next, '|' | 'o' | '}' | '{') {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            let left = head[..start].trim();
            let right = head[end..].trim();
            if !left.is_empty() && !right.is_empty() {
                return Some((
                    left.to_string(),
                    head[start..end].to_string(),
                    right.to_string(),
                ));
            }
        }
    }
    None
}

fn parse_erd(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let mut frames: Vec<ErdFrame> = Vec::new();
    let mut i = 0usize;
    while i < src.lines.len() {
        let line = &src.lines[i];
        let t = line.trimmed();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if t == "}" {
            let Some(frame) = frames.pop() else {
                return Err(line_err(line, "unmatched '}' in ER diagram"));
            };
            let ent = ensure_dict_attr(&mut d.nodes[frame.node_idx].semantic, "entity");
            ent.insert("fields".to_string(), Attr::Array(frame.fields));
            i += 1;
            continue;
        }
        if let Some(frame) = frames.last_mut() {
            let field = parse_erd_field(t);
            frame.fields.push(Attr::Dict(field));
            i += 1;
            continue;
        }
        if let Some(note) = parse_note_command(&src.lines, &mut i)? {
            add_note_node(d, note, None, line, "erd_note");
            continue;
        }
        let bs = split_brace_block(t);
        let header = bs.header.as_str();
        if let Some(rest) = strip_keyword(header, "entity") {
            let decl = parse_decl(rest, line)?;
            let idx = d.declare_node(&decl.key, &decl.label, "entity", Some("rect"), line);
            if decl.label != decl.key {
                d.register_alias(&decl.label, &decl.key);
            }
            d.nodes[idx]
                .body
                .insert("uml_kind".to_string(), Attr::str("entity"));
            d.nodes[idx]
                .body
                .insert("erd_flavor".to_string(), Attr::str("crowfoot"));
            if let Some(stereo) = &decl.stereotype {
                d.nodes[idx]
                    .body
                    .insert("stereotype".to_string(), Attr::str(stereo.clone()));
            }
            if let Some(color) = &decl.color {
                d.nodes[idx].style = Some(style_for_color(color));
            }
            {
                let ent = ensure_dict_attr(&mut d.nodes[idx].semantic, "entity");
                ent.insert("kind".to_string(), Attr::str("entity"));
                ent.insert("fields".to_string(), Attr::Array(Vec::new()));
                if let Some(stereo) = &decl.stereotype {
                    ent.insert("stereotype".to_string(), Attr::str(stereo.clone()));
                }
            }
            let mut fields = Vec::new();
            if let Some(inline) = &bs.inline
                && !inline.trim().is_empty()
            {
                for part in inline.split(';') {
                    if !part.trim().is_empty() {
                        fields.push(Attr::Dict(parse_erd_field(part)));
                    }
                }
            }
            if bs.opens {
                frames.push(ErdFrame {
                    node_idx: idx,
                    fields,
                    open_line: line.no,
                    open_col: line.col(),
                });
            } else if !fields.is_empty() {
                let ent = ensure_dict_attr(&mut d.nodes[idx].semantic, "entity");
                ent.insert("fields".to_string(), Attr::Array(fields));
            }
            i += 1;
            continue;
        }
        let (head, label) = split_label_quoted(t);
        if let Some((left, op, right)) = split_crowfoot(&head) {
            let left = normalize_endpoint(&left);
            let right = normalize_endpoint(&right);
            let from = d.endpoint_node(&left, "entity", line);
            let to = d.endpoint_node(&right, "entity", line);
            let marker = if let Some(pos) = op.find("--") {
                pos
            } else {
                op.find("..").unwrap_or(0)
            };
            let card_left = op[..marker].to_string();
            let card_right = op[marker + 2..].to_string();
            let edge_kind = if op.contains('>') || op.contains('<') {
                "directed"
            } else {
                "undirected"
            };
            d.add_edge(
                from,
                to,
                label.clone(),
                Some("association"),
                edge_kind,
                line,
            );
            if let Some(edge) = d.edges.last_mut() {
                edge.body.insert("arrow".to_string(), Attr::str(op.clone()));
                edge.body
                    .insert("erd_flavor".to_string(), Attr::str("crowfoot"));
                edge.body
                    .insert("source_cardinality".to_string(), Attr::str(card_left));
                edge.body
                    .insert("target_cardinality".to_string(), Attr::str(card_right));
                edge.body
                    .insert("identifying".to_string(), Attr::bool(!op.contains('.')));
            }
            i += 1;
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in ER diagram: {t}"),
        ));
    }
    if let Some(frame) = frames.last() {
        return Err(pos_err(
            frame.open_line,
            frame.open_col,
            "unterminated entity block in ER diagram",
        ));
    }
    Ok(())
}

fn split_csv_quoted(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut escaped = false;
    for ch in s.chars() {
        if in_quote {
            cur.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_quote = true;
                cur.push(ch);
            }
            ',' => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn parse_number_list(s: &str, line: &Line) -> Result<Vec<Attr>, FrontendError> {
    let mut out = Vec::new();
    for part in split_csv_quoted(s) {
        let cleaned = part.trim().trim_matches('"');
        let value: f64 = cleaned.parse().map_err(|_| {
            line_err(
                line,
                format!("invalid chart numeric value '{}'", part.trim()),
            )
        })?;
        if !value.is_finite() {
            return Err(line_err(line, "non-finite chart value"));
        }
        out.push(Attr::float(value));
    }
    Ok(out)
}

fn parse_chart(src: &Source, d: &mut Diagram, is_pie: bool) -> Result<(), FrontendError> {
    let first_line = src.lines.first().map(|l| (l.no, l.col())).unwrap_or((1, 1));
    if is_pie {
        let mut categories = Vec::new();
        let mut values = Vec::new();
        let mut data = Vec::new();
        for line in &src.lines {
            let t = line.trimmed();
            if t.is_empty() {
                continue;
            }
            let (head, label) = split_label_quoted(t);
            let Some(label) = label else {
                return Err(line_err(line, "pie chart line requires ': value'"));
            };
            let value: f64 = label.trim().trim_matches('"').parse().map_err(|_| {
                line_err(line, format!("invalid pie chart value '{}'", label.trim()))
            })?;
            if !value.is_finite() {
                return Err(line_err(line, "non-finite pie chart value"));
            }
            let category = unquote(head.trim());
            categories.push(Attr::str(category.clone()));
            values.push(Attr::float(value));
            let mut datum = BTreeMap::new();
            datum.insert("label".to_string(), Attr::str(category));
            datum.insert("value".to_string(), Attr::float(value));
            data.push(Attr::Dict(datum));
        }
        let mut series_item = BTreeMap::new();
        series_item.insert(
            "name".to_string(),
            Attr::str(src.title.clone().unwrap_or_else(|| "values".to_string())),
        );
        series_item.insert("values".to_string(), Attr::Array(values));
        let mut chart = BTreeMap::new();
        chart.insert("kind".to_string(), Attr::str("pie"));
        chart.insert("categories".to_string(), Attr::Array(categories));
        chart.insert(
            "series".to_string(),
            Attr::Array(vec![Attr::Dict(series_item)]),
        );
        chart.insert("data".to_string(), Attr::Array(data));
        d.charts.push(ChartRec {
            chart_kind: "pie".to_string(),
            chart,
            title: src.title.clone(),
            style: None,
            line: first_line.0,
            col: first_line.1,
        });
        return Ok(());
    }
    let mut categories: Vec<Attr> = Vec::new();
    let mut series: Vec<Attr> = Vec::new();
    let mut kind = "chart".to_string();
    let mut v_axes: Vec<Attr> = Vec::new();
    for line in &src.lines {
        let t = line.trimmed();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = strip_keyword(t, "h-axis") {
            categories = split_csv_quoted(rest)
                .into_iter()
                .map(|s| Attr::str(unquote(&s)))
                .collect();
            continue;
        }
        if let Some(rest) = strip_keyword(t, "v-axis") {
            v_axes.push(Attr::str(rest.trim().to_string()));
            continue;
        }
        let mut matched = false;
        for kw in ["bar", "line", "area", "plot"] {
            if let Some(rest) = strip_keyword(t, kw) {
                matched = true;
                let (head, label) = split_label_quoted(rest);
                let Some(label) = label else {
                    return Err(line_err(line, "chart series requires ': values'"));
                };
                let name = unquote(head.trim());
                let values = parse_number_list(&label, line)?;
                let mut item = BTreeMap::new();
                item.insert("name".to_string(), Attr::str(name));
                item.insert("kind".to_string(), Attr::str(kw));
                item.insert("values".to_string(), Attr::Array(values));
                series.push(Attr::Dict(item));
                if kw == "bar" {
                    kind = "bar".to_string();
                }
                break;
            }
        }
        if matched {
            continue;
        }
        return Err(line_err(
            line,
            format!("unexpected line in chart diagram: {t}"),
        ));
    }
    let mut chart = BTreeMap::new();
    chart.insert("kind".to_string(), Attr::str(kind.clone()));
    chart.insert("categories".to_string(), Attr::Array(categories));
    chart.insert("series".to_string(), Attr::Array(series));
    if !v_axes.is_empty() {
        chart.insert("v_axis".to_string(), Attr::Array(v_axes));
    }
    d.charts.push(ChartRec {
        chart_kind: kind,
        chart,
        title: src.title.clone(),
        style: None,
        line: first_line.0,
        col: first_line.1,
    });
    Ok(())
}

fn parse_salt_table(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let first_line = src.lines.first().map(|l| (l.no, l.col())).unwrap_or((1, 1));
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut non_table = false;
    for line in &src.lines {
        let t = line.trimmed();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('|') && t.ends_with('|') && t.len() >= 2 {
            let inner = &t[1..t.len() - 1];
            let cells: Vec<String> = inner.split('|').map(|c| c.trim().to_string()).collect();
            rows.push(cells);
        } else {
            non_table = true;
        }
    }
    if !rows.is_empty() {
        let columns: Vec<Attr> = rows[0].iter().map(|c| Attr::str(c.clone())).collect();
        let row_attrs: Vec<Attr> = rows[1..]
            .iter()
            .map(|row| Attr::Array(row.iter().map(|c| Attr::str(c.clone())).collect()))
            .collect();
        let mut table = BTreeMap::new();
        table.insert("columns".to_string(), Attr::Array(columns));
        table.insert("rows".to_string(), Attr::Array(row_attrs));
        table.insert("header".to_string(), Attr::bool(true));
        d.tables.push(TableRec {
            table_kind: Some("table".to_string()),
            table,
            style: None,
            line: first_line.0,
            col: first_line.1,
        });
    }
    if non_table {
        let payload = extension_payload(src, "salt");
        d.extensions.push(ExtensionRec {
            kind: "plantuml.salt".to_string(),
            payload,
            line: first_line.0,
            col: first_line.1,
        });
    }
    Ok(())
}

fn parse_packet_table(src: &Source, d: &mut Diagram) -> Result<(), FrontendError> {
    let first_line = src.lines.first().map(|l| (l.no, l.col())).unwrap_or((1, 1));
    let mut rows: Vec<Attr> = Vec::new();
    for line in &src.lines {
        let t = line.trimmed();
        if t.is_empty() {
            continue;
        }
        let (head, label) = split_label_quoted(t);
        let Some(label) = label else {
            return Err(line_err(line, "packet field requires 'bits: name'"));
        };
        rows.push(Attr::Array(vec![
            Attr::str(head.trim().to_string()),
            Attr::str(label.trim().to_string()),
        ]));
    }
    if rows.is_empty() {
        let payload = extension_payload(src, "packet");
        d.extensions.push(ExtensionRec {
            kind: "plantuml.packet".to_string(),
            payload,
            line: first_line.0,
            col: first_line.1,
        });
        return Ok(());
    }
    let mut table = BTreeMap::new();
    table.insert(
        "columns".to_string(),
        Attr::Array(vec![Attr::str("bits"), Attr::str("name")]),
    );
    table.insert("rows".to_string(), Attr::Array(rows));
    table.insert("header".to_string(), Attr::bool(true));
    d.tables.push(TableRec {
        table_kind: Some("packet".to_string()),
        table,
        style: None,
        line: first_line.0,
        col: first_line.1,
    });
    Ok(())
}

#[cfg(test)]
mod label_metrics_tests {
    use super::*;
    use crate::common::text_metrics::{
        DEFAULT_FONT_FAMILY, GraphvizTextMetrics, measure_label_lines,
    };
    use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};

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

    fn plantuml_box_width(module: &Module) -> f64 {
        let scene = &module.ops[0];
        for op in &scene.regions[0].ops {
            if op.name != "draw.shape" {
                continue;
            }
            if let (Some(Attr::Str(id)), Some(Attr::Dict(geom))) =
                (op.attrs.get("id"), op.attrs.get("geometry"))
                && id.starts_with("node-shape")
                && let Some(Attr::Float(width)) = geom.get("width")
            {
                return *width;
            }
        }
        panic!("no node shape");
    }

    #[test]
    fn materializer_sizes_boxes_from_measured_labels() {
        let short =
            parse_plantuml_to_draw_module("@startuml\nclass A\n@enduml").expect("short puml");
        let long_name = "W".repeat(80);
        let long_src = format!("@startuml\nclass {long_name}\n@enduml");
        let long = parse_plantuml_to_draw_module(&long_src).expect("long puml");
        let short_w = plantuml_box_width(&short);
        let long_w = plantuml_box_width(&long);
        assert!(long_w > short_w, "{long_w} <= {short_w}");
        assert!(long_w > 200.0, "long label box should grow: {long_w}");
    }
}
