//! Mermaid TextFrontend (id `mermaid`, alias `mmd`) — G-T2I-04.
//!
//! Source text (optionally wrapped in a ```mermaid / ```mmd Markdown fence
//! and optional YAML frontmatter) is parsed into a verified Drawing IR
//! `Module`:
//! - one `diagram.document` (`kind="mermaid"`, `source_frontend="mermaid"`,
//!   `canvas=1280x720 px`) whose body region holds, in deterministic order:
//!   one `diagram.page`, explicit `diagram.cluster` groups, `diagram.node`
//!   constructs in first-appearance order, `diagram.edge` constructs in source
//!   order, semantic `diagram.chart` payloads for chart-like diagrams, and a
//!   final `mermaid.source` op carrying the raw body,
//!   directives and header metadata for lossless provenance.
//! - all 23 Mermaid diagram kinds detected by the reference mmdr family are
//!   recognized: flowchart/graph, classDiagram, stateDiagram(-v2),
//!   sequenceDiagram, erDiagram, pie, mindmap, journey, timeline, gantt,
//!   requirementDiagram, gitGraph, C4Context/Container/Component/Dynamic/
//!   Deployment, sankey-beta, quadrantChart, zenuml, block-beta, packet-beta,
//!   kanban, architecture-beta, radar-beta, treemap-beta, xychart-beta.
//!   The five priority graph kinds and seven lightweight kinds produce
//!   structured semantic nodes/edges/clusters/charts; the remaining kinds are
//!   encoded as verified chart/node/extension IR (documented limitations in
//!   each parser module).
//! - constructs carry source spans: every op has `span` and a `provenance`
//!   dict `{frontend:"mermaid", line, col}`; syntax failures return
//!   `FrontendError` with line/column and never panic.
//!
//! Shared SVG preview: `render_preview_svg` materializes the parsed diagram's
//! nodes/edges into a deterministic DrawIR/SceneIR (`draw.scene` + shapes +
//! text + connectors) and renders it with `drawing_ir::render_svg`, exercising
//! the shared rendering path (no Graphviz rich-SVG dependency).

mod core_kinds;
mod extra_kinds;

use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span, TextFrontend,
    Type, ValueId, VerifiedModule,
};
use std::collections::BTreeMap;

pub(crate) const FRONTEND_ID: &str = "mermaid";
pub(crate) const FRONTEND_ALIASES: &[&str] = &["mmd"];
pub(crate) const FRONTEND_DIALECT: &str = "diagram";
const PAGE_ID: &str = "page:0";
const CANVAS_WIDTH: f64 = 1280.0;
const CANVAS_HEIGHT: f64 = 720.0;

/// The Mermaid text2ir frontend.
#[derive(Clone, Copy, Debug, Default)]
pub struct MermaidFrontend;

impl TextFrontend for MermaidFrontend {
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
        _options: &FrontendOptions,
    ) -> Result<VerifiedModule<'static>, FrontendError> {
        let (lines, raw_body) = prepare_lines(source)?;
        let Some(header) = lines.first() else {
            return Err(parse_error(1, 1, "empty Mermaid input"));
        };
        let Some((kind, rest)) = classify_header(&header.text) else {
            return Err(parse_error(
                header.no,
                header.col,
                format!("unrecognized Mermaid diagram header '{}'", header.text),
            ));
        };
        let mut diagram = SemanticDiagram::new(kind, header.no, header.col, rest.clone());
        if let Some(name) = frontmatter_value(&raw_body, "mainBranchName") {
            diagram
                .metadata
                .insert("mainBranchName".to_string(), Attr::str(name));
        }
        if kind == MermaidKind::Flowchart {
            let first = rest.split_whitespace().next().unwrap_or("");
            if matches!(
                first.to_ascii_uppercase().as_str(),
                "TD" | "TB" | "BT" | "RL" | "LR"
            ) {
                diagram.direction = Some(first.to_ascii_uppercase());
            }
        }
        let body = &lines[1..];
        match kind {
            MermaidKind::Flowchart => core_kinds::parse_flowchart(&mut diagram, body)?,
            MermaidKind::Class => core_kinds::parse_class(&mut diagram, body)?,
            MermaidKind::State => core_kinds::parse_state(&mut diagram, body)?,
            MermaidKind::Sequence => core_kinds::parse_sequence(&mut diagram, body)?,
            MermaidKind::Er => core_kinds::parse_er(&mut diagram, body)?,
            MermaidKind::Pie
            | MermaidKind::Gantt
            | MermaidKind::Timeline
            | MermaidKind::Mindmap
            | MermaidKind::Journey
            | MermaidKind::GitGraph
            | MermaidKind::Requirement
            | MermaidKind::C4
            | MermaidKind::Sankey
            | MermaidKind::Quadrant
            | MermaidKind::ZenUml
            | MermaidKind::Block
            | MermaidKind::Packet
            | MermaidKind::Kanban
            | MermaidKind::Architecture
            | MermaidKind::Radar
            | MermaidKind::Treemap
            | MermaidKind::XYChart
            | MermaidKind::Venn
            | MermaidKind::Ishikawa
            | MermaidKind::Wardley
            | MermaidKind::Info => extra_kinds::parse_extra(&mut diagram, body)?,
        }
        let mut module = encode_diagram(&diagram, &raw_body)?;
        migrate_mermaid_payloads(&mut module.ops);
        VerifiedModule::verify(module).map_err(|errors| {
            let details = errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            FrontendError::new(
                FRONTEND_ID,
                format!("mermaid frontend produced invalid Drawing IR: {details}"),
            )
        })
    }
}

/// Register the Mermaid frontend (canonical id `mermaid`, alias `mmd`).
pub fn register_mermaid_frontend(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    registry.register(Box::new(MermaidFrontend))
}

/// Parse Mermaid source and return a verified Drawing IR module.
pub fn parse_mermaid_to_module(source: &str) -> Result<Module, FrontendError> {
    MermaidFrontend.parse(source, &FrontendOptions::default())
}

fn migrate_mermaid_payloads(ops: &mut [Operation]) {
    for op in ops {
        let mut mermaid = BTreeMap::new();
        for attr_name in ["body", "payload"] {
            if let Some(Attr::Dict(mut map)) = op.attrs.remove(attr_name) {
                let keys: Vec<String> = map
                    .keys()
                    .filter(|key| key.starts_with("mermaid_"))
                    .cloned()
                    .collect();
                for key in keys {
                    if let Some(value) = map.remove(&key) {
                        let target = key.strip_prefix("mermaid_").unwrap_or(&key);
                        mermaid.insert(target.to_string(), value);
                    }
                }
                if !map.is_empty() {
                    op.attrs.insert(attr_name.to_string(), Attr::Dict(map));
                }
            }
        }
        if !mermaid.is_empty() {
            op.attrs.insert("mermaid".to_string(), Attr::Dict(mermaid));
        }
        for region in &mut op.regions {
            migrate_mermaid_payloads(&mut region.ops);
        }
    }
}

// ---------------------------------------------------------------------------
// Shared document model
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MermaidKind {
    Flowchart,
    Class,
    State,
    Sequence,
    Er,
    Pie,
    Mindmap,
    Journey,
    Timeline,
    Gantt,
    Requirement,
    GitGraph,
    C4,
    Sankey,
    Quadrant,
    ZenUml,
    Block,
    Packet,
    Kanban,
    Architecture,
    Radar,
    Treemap,
    XYChart,
    Venn,
    Ishikawa,
    Wardley,
    Info,
}

impl MermaidKind {
    pub(crate) fn canonical(self) -> &'static str {
        match self {
            MermaidKind::Flowchart => "flowchart",
            MermaidKind::Class => "classDiagram",
            MermaidKind::State => "stateDiagram",
            MermaidKind::Sequence => "sequenceDiagram",
            MermaidKind::Er => "erDiagram",
            MermaidKind::Pie => "pie",
            MermaidKind::Mindmap => "mindmap",
            MermaidKind::Journey => "journey",
            MermaidKind::Timeline => "timeline",
            MermaidKind::Gantt => "gantt",
            MermaidKind::Requirement => "requirementDiagram",
            MermaidKind::GitGraph => "gitGraph",
            MermaidKind::C4 => "C4Context",
            MermaidKind::Sankey => "sankey-beta",
            MermaidKind::Quadrant => "quadrantChart",
            MermaidKind::ZenUml => "zenuml",
            MermaidKind::Block => "block-beta",
            MermaidKind::Packet => "packet-beta",
            MermaidKind::Kanban => "kanban",
            MermaidKind::Architecture => "architecture-beta",
            MermaidKind::Radar => "radar-beta",
            MermaidKind::Treemap => "treemap-beta",
            MermaidKind::XYChart => "xychart-beta",
            MermaidKind::Venn => "venn-beta",
            MermaidKind::Ishikawa => "ishikawa-beta",
            MermaidKind::Wardley => "wardley-beta",
            MermaidKind::Info => "info",
        }
    }

    pub(crate) fn extension_token(self) -> &'static str {
        match self {
            MermaidKind::Flowchart => "flowchart",
            MermaidKind::Class => "class",
            MermaidKind::State => "state",
            MermaidKind::Sequence => "sequence",
            MermaidKind::Er => "er",
            MermaidKind::Pie => "pie",
            MermaidKind::Mindmap => "mindmap",
            MermaidKind::Journey => "journey",
            MermaidKind::Timeline => "timeline",
            MermaidKind::Gantt => "gantt",
            MermaidKind::Requirement => "requirement",
            MermaidKind::GitGraph => "gitgraph",
            MermaidKind::C4 => "c4",
            MermaidKind::Sankey => "sankey",
            MermaidKind::Quadrant => "quadrant",
            MermaidKind::ZenUml => "zenuml",
            MermaidKind::Block => "block",
            MermaidKind::Packet => "packet",
            MermaidKind::Kanban => "kanban",
            MermaidKind::Architecture => "architecture",
            MermaidKind::Radar => "radar",
            MermaidKind::Treemap => "treemap",
            MermaidKind::XYChart => "xychart",
            MermaidKind::Venn => "venn",
            MermaidKind::Ishikawa => "ishikawa",
            MermaidKind::Wardley => "wardley",
            MermaidKind::Info => "info",
        }
    }

    pub(crate) fn default_element_kind(self) -> &'static str {
        match self {
            MermaidKind::Class => "class",
            MermaidKind::State => "state",
            MermaidKind::Sequence => "lifeline",
            MermaidKind::Er => "entity",
            MermaidKind::Requirement => "element",
            MermaidKind::Packet => "packet",
            MermaidKind::Architecture => "architecture",
            _ => "task",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PrepLine {
    pub no: u32,
    pub indent: usize,
    pub col: u32,
    pub text: String,
}

impl PrepLine {
    pub(crate) fn col_at(&self, byte_idx: usize) -> u32 {
        column_offset(self.col, &self.text, byte_idx)
    }
}

pub(crate) fn column_offset(base_col: u32, text: &str, byte_idx: usize) -> u32 {
    let prefix_len = text.get(..byte_idx).map(|s| s.chars().count()).unwrap_or(0);
    base_col + prefix_len as u32
}

#[derive(Clone, Debug)]
pub(crate) struct NodeSpec {
    pub key: String,
    pub label: String,
    pub element_kind: String,
    pub shape: Option<String>,
    pub parent: Option<String>,
    pub body: BTreeMap<String, Attr>,
    pub extra_attrs: BTreeMap<String, Attr>,
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct ClusterSpec {
    pub key: String,
    pub label: Option<String>,
    pub kind: String,
    pub parent: Option<String>,
    pub fragment_kind: Option<String>,
    pub fragment_guards: Vec<String>,
    pub body: BTreeMap<String, Attr>,
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct EdgeSpec {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub edge_kind: String,
    pub relation_kind: String,
    pub source_port: Option<String>,
    pub target_port: Option<String>,
    pub style: Option<String>,
    pub body: BTreeMap<String, Attr>,
    pub extra_attrs: BTreeMap<String, Attr>,
    pub line: u32,
    pub col: u32,
}

impl EdgeSpec {
    pub(crate) fn new(from: String, to: String, line: u32, col: u32) -> Self {
        EdgeSpec {
            from,
            to,
            label: None,
            edge_kind: "directed".to_string(),
            relation_kind: "association".to_string(),
            source_port: None,
            target_port: None,
            style: None,
            body: BTreeMap::new(),
            extra_attrs: BTreeMap::new(),
            line,
            col,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum ExtraOp {
    Chart {
        chart_kind: String,
        chart: Attr,
        title: Option<String>,
        style: Option<String>,
        line: u32,
        col: u32,
    },
}

pub(crate) struct SemanticDiagram {
    pub kind: MermaidKind,
    pub title: Option<String>,
    pub header_line: u32,
    pub header_col: u32,
    pub direction: Option<String>,
    pub header_rest: String,
    pub nodes: Vec<NodeSpec>,
    pub node_index: BTreeMap<String, usize>,
    pub clusters: Vec<ClusterSpec>,
    pub cluster_index: BTreeMap<String, usize>,
    pub edges: Vec<EdgeSpec>,
    pub extras: Vec<ExtraOp>,
    pub directives: Vec<String>,
    pub metadata: BTreeMap<String, Attr>,
}

impl SemanticDiagram {
    pub(crate) fn new(
        kind: MermaidKind,
        header_line: u32,
        header_col: u32,
        header_rest: String,
    ) -> Self {
        SemanticDiagram {
            kind,
            title: None,
            header_line,
            header_col,
            direction: None,
            header_rest,
            nodes: Vec::new(),
            node_index: BTreeMap::new(),
            clusters: Vec::new(),
            cluster_index: BTreeMap::new(),
            edges: Vec::new(),
            extras: Vec::new(),
            directives: Vec::new(),
            metadata: BTreeMap::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_or_update_node(
        &mut self,
        key: &str,
        label: Option<String>,
        shape: Option<String>,
        element_kind: Option<&str>,
        parent: Option<&str>,
        line: u32,
        col: u32,
    ) -> usize {
        if let Some(&idx) = self.node_index.get(key) {
            let node = &mut self.nodes[idx];
            if let Some(label) = label
                && !label.is_empty()
            {
                node.label = label;
            }
            if let Some(shape) = shape {
                node.shape = Some(shape);
            }
            if let Some(kind) = element_kind {
                node.element_kind = kind.to_string();
            }
            if let Some(parent) = parent {
                node.parent = Some(parent.to_string());
            }
            return idx;
        }
        let idx = self.nodes.len();
        let mut body = BTreeMap::new();
        body.insert("mermaid_id".to_string(), Attr::str(key));
        let node = NodeSpec {
            key: key.to_string(),
            label: label
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| key.to_string()),
            element_kind: element_kind
                .unwrap_or_else(|| self.kind.default_element_kind())
                .to_string(),
            shape,
            parent: parent.map(str::to_string),
            body,
            extra_attrs: BTreeMap::new(),
            line,
            col,
        };
        self.nodes.push(node);
        self.node_index.insert(key.to_string(), idx);
        idx
    }

    pub(crate) fn ensure_node(&mut self, key: &str, line: u32, col: u32) -> usize {
        self.add_or_update_node(key, None, None, None, None, line, col)
    }

    pub(crate) fn node_mut(&mut self, key: &str) -> Option<&mut NodeSpec> {
        let &idx = self.node_index.get(key)?;
        self.nodes.get_mut(idx)
    }

    pub(crate) fn add_or_update_cluster(
        &mut self,
        key: &str,
        label: Option<String>,
        kind: Option<&str>,
        parent: Option<&str>,
        line: u32,
        col: u32,
    ) -> usize {
        if let Some(&idx) = self.cluster_index.get(key) {
            let cluster = &mut self.clusters[idx];
            if let Some(label) = label
                && !label.is_empty()
            {
                cluster.label = Some(label);
            }
            if let Some(kind) = kind {
                cluster.kind = kind.to_string();
            }
            if let Some(parent) = parent {
                cluster.parent = Some(parent.to_string());
            }
            return idx;
        }
        let idx = self.clusters.len();
        let mut body = BTreeMap::new();
        body.insert("mermaid_id".to_string(), Attr::str(key));
        let cluster = ClusterSpec {
            key: key.to_string(),
            label,
            kind: kind.unwrap_or("group").to_string(),
            parent: parent.map(str::to_string),
            fragment_kind: None,
            fragment_guards: Vec::new(),
            body,
            line,
            col,
        };
        self.clusters.push(cluster);
        self.cluster_index.insert(key.to_string(), idx);
        idx
    }

    pub(crate) fn cluster_mut(&mut self, key: &str) -> Option<&mut ClusterSpec> {
        let &idx = self.cluster_index.get(key)?;
        self.clusters.get_mut(idx)
    }
}

// ---------------------------------------------------------------------------
// Parsing primitives / fencing / comments
// ---------------------------------------------------------------------------

pub(crate) fn parse_error(line: u32, col: u32, message: impl Into<String>) -> FrontendError {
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

pub(crate) fn line_error(
    line: &PrepLine,
    byte_idx: usize,
    message: impl Into<String>,
) -> FrontendError {
    parse_error(line.no, line.col_at(byte_idx), message)
}

pub(crate) fn sub_error(
    line: &PrepLine,
    base_idx: usize,
    rel_idx: usize,
    message: impl Into<String>,
) -> FrontendError {
    parse_error(
        line.no,
        line.col_at(base_idx.saturating_add(rel_idx)),
        message,
    )
}

pub(crate) fn starts_quote(bytes: &[u8], i: usize) -> Option<u8> {
    let b = bytes.get(i).copied()?;
    if b == b'"' || b == b'`' {
        return Some(b);
    }
    if b == b'\'' && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
        return Some(b);
    }
    None
}

fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    let mut escape = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escape {
            escape = false;
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if b == b'\\' {
                escape = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if let Some(q) = starts_quote(bytes, i) {
            quote = Some(q);
            i += 1;
            continue;
        }
        if b == b'%' && i + 1 < bytes.len() && bytes[i + 1] == b'%' {
            return line.get(..i).unwrap_or("");
        }
        i += 1;
    }
    line
}

fn leading_whitespace_chars(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).count()
}

fn strip_indent_chars(line: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return line.to_string();
    }
    let mut count = 0;
    let mut byte_idx = 0;
    for (idx, ch) in line.char_indices() {
        if count >= max_chars || !ch.is_whitespace() {
            byte_idx = idx;
            return line.get(byte_idx..).unwrap_or("").to_string();
        }
        count += 1;
        byte_idx = idx + ch.len_utf8();
    }
    if count >= max_chars {
        line.get(byte_idx..).unwrap_or("").to_string()
    } else {
        String::new()
    }
}

fn prepare_lines(source: &str) -> Result<(Vec<PrepLine>, String), FrontendError> {
    let src = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut numbered: Vec<(u32, String)> = src
        .split('\n')
        .enumerate()
        .map(|(i, l)| {
            (
                (i + 1) as u32,
                l.strip_suffix('\r').unwrap_or(l).to_string(),
            )
        })
        .collect();
    if numbered.is_empty() {
        numbered.push((1, String::new()));
    }

    let first_nonblank = numbered
        .iter()
        .position(|(_, l)| !l.trim().is_empty())
        .unwrap_or(0);
    let first_line = numbered
        .get(first_nonblank)
        .map(|(_, l)| l.as_str())
        .unwrap_or("");
    let trimmed_first = first_line.trim_start();
    let mut body_lines: Vec<(u32, String)> = Vec::new();
    if trimmed_first.starts_with("```") || trimmed_first.starts_with("~~~") {
        let fence_char = trimmed_first.chars().next().unwrap_or('`');
        let run_len = trimmed_first
            .chars()
            .take_while(|&c| c == fence_char)
            .count();
        let info = trimmed_first
            .get(run_len..)
            .unwrap_or("")
            .trim()
            .to_string();
        let language = info
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if language != "mermaid" && language != "mmd" {
            let col = leading_whitespace_chars(first_line) as u32 + 1;
            return Err(parse_error(
                (first_nonblank + 1) as u32,
                col,
                format!("unsupported code fence language '{language}' (expected mermaid or mmd)"),
            ));
        }
        let open_indent = leading_whitespace_chars(first_line);
        let mut close_idx: Option<usize> = None;
        for (idx, (_, line)) in numbered.iter().enumerate().skip(first_nonblank + 1) {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            let run = t.chars().take_while(|&c| c == fence_char).count();
            let rest = t.get(run..).unwrap_or("").trim();
            if run >= run_len && rest.is_empty() {
                close_idx = Some(idx);
                break;
            }
        }
        let Some(close_idx) = close_idx else {
            let col = leading_whitespace_chars(first_line) as u32 + 1;
            return Err(parse_error(
                (first_nonblank + 1) as u32,
                col,
                "unterminated mermaid code fence",
            ));
        };
        for (no, line) in numbered.iter().take(close_idx).skip(first_nonblank + 1) {
            body_lines.push((*no, strip_indent_chars(line, open_indent)));
        }
    } else {
        body_lines = numbered;
    }

    let raw_body = body_lines
        .iter()
        .map(|(_, l)| l.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let mut lines = Vec::new();
    let mut in_frontmatter = false;
    let mut frontmatter_start: Option<(u32, u32)> = None;
    let mut in_directive = false;
    let mut seen_code = false;
    for (no, raw) in &body_lines {
        let trimmed_raw = raw.trim();
        if in_directive {
            if trimmed_raw.contains("}%%") {
                in_directive = false;
            }
            continue;
        }
        if trimmed_raw.starts_with("%%{") && !trimmed_raw.contains("}%%") {
            in_directive = true;
            continue;
        }
        if in_frontmatter {
            if trimmed_raw == "---" {
                in_frontmatter = false;
            }
            continue;
        }
        if !seen_code && trimmed_raw == "---" {
            in_frontmatter = true;
            frontmatter_start = Some((*no, leading_whitespace_chars(raw) as u32 + 1));
            continue;
        }
        let cleaned = strip_comment(raw);
        let cleaned = cleaned.trim_end();
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = leading_whitespace_chars(cleaned);
        let col = indent as u32 + 1;
        lines.push(PrepLine {
            no: *no,
            indent,
            col,
            text: trimmed.to_string(),
        });
        seen_code = true;
    }
    if in_frontmatter {
        let (no, col) = frontmatter_start.unwrap_or((1, 1));
        return Err(parse_error(no, col, "unterminated YAML frontmatter"));
    }
    if in_directive {
        return Err(parse_error(1, 1, "unterminated Mermaid directive block"));
    }
    // Join physical lines while a double-quoted or backtick-quoted string is
    // still open; Mermaid labels and class names may span multiple lines.
    let mut merged: Vec<PrepLine> = Vec::new();
    let mut open_quote: Option<char> = None;
    for ln in lines {
        if let Some(prev) = merged.last_mut()
            && open_quote.is_some()
        {
            prev.text.push('\n');
            prev.text.push_str(&ln.text);
            open_quote = scan_open_quote(&ln.text, open_quote);
            continue;
        }
        open_quote = scan_open_quote(&ln.text, None);
        merged.push(ln);
    }
    if let Some(quote) = open_quote {
        let line = merged.last().map(|l| l.no).unwrap_or(1);
        return Err(parse_error(
            line,
            1,
            format!("unterminated quoted string (expected closing {quote})"),
        ));
    }
    Ok((merged, raw_body))
}

fn frontmatter_value(raw_body: &str, key: &str) -> Option<String> {
    let mut in_frontmatter = false;
    let mut seen_start = false;
    for line in raw_body.lines() {
        let trimmed = line.trim();
        if trimmed == "---" {
            if !seen_start {
                in_frontmatter = true;
                seen_start = true;
                continue;
            }
            if in_frontmatter {
                break;
            }
        }
        if !in_frontmatter {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.trim() == key
        {
            let value = v.trim();
            if !value.is_empty() {
                return Some(value.trim_matches('"').trim_matches('\'').to_string());
            }
        }
    }
    None
}

fn scan_open_quote(text: &str, mut open: Option<char>) -> Option<char> {
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if let Some(q) = open {
            if q == '"' && ch == '\\' {
                let _ = chars.next();
                continue;
            }
            if ch == q {
                open = None;
            }
        } else if ch == '"' || ch == '`' {
            open = Some(ch);
        }
    }
    open
}

fn kind_from_header_rule(rule: &str) -> Option<MermaidKind> {
    match rule {
        "Requirement" => Some(MermaidKind::Requirement),
        "Quadrant" => Some(MermaidKind::Quadrant),
        "Sequence" => Some(MermaidKind::Sequence),
        "State" => Some(MermaidKind::State),
        "Class" => Some(MermaidKind::Class),
        "Er" => Some(MermaidKind::Er),
        "C4" => Some(MermaidKind::C4),
        "Architecture" => Some(MermaidKind::Architecture),
        "XYChart" => Some(MermaidKind::XYChart),
        "Treemap" => Some(MermaidKind::Treemap),
        "Flowchart" => Some(MermaidKind::Flowchart),
        "GitGraph" => Some(MermaidKind::GitGraph),
        "Sankey" => Some(MermaidKind::Sankey),
        "Mindmap" => Some(MermaidKind::Mindmap),
        "Timeline" => Some(MermaidKind::Timeline),
        "Journey" => Some(MermaidKind::Journey),
        "ZenUml" => Some(MermaidKind::ZenUml),
        "Packet" => Some(MermaidKind::Packet),
        "Kanban" => Some(MermaidKind::Kanban),
        "Radar" => Some(MermaidKind::Radar),
        "Gantt" => Some(MermaidKind::Gantt),
        "Block" => Some(MermaidKind::Block),
        "Pie" => Some(MermaidKind::Pie),
        "Venn" => Some(MermaidKind::Venn),
        "Ishikawa" => Some(MermaidKind::Ishikawa),
        "Wardley" => Some(MermaidKind::Wardley),
        "Info" => Some(MermaidKind::Info),
        _ => None,
    }
}

/// Classify a Mermaid header with the grammar-generated header parser
/// (`tools/parser-gen/grammars/mermaid.gram` -> `mermaid_syntax_gen.rs`);
/// only the semantic rule-to-kind lowering stays hand-written here.
fn classify_header(text: &str) -> Option<(MermaidKind, String)> {
    let parsed = crate::mermaid_syntax::parse_header(text).ok()?;
    let kind = kind_from_header_rule(parsed.keyword_rule)?;
    Some((kind, parsed.rest))
}

pub(crate) fn strip_keyword<'a>(text: &'a str, kw: &str) -> Option<&'a str> {
    let t = text.trim_start();
    if t.len() < kw.len() || !t.is_char_boundary(kw.len()) {
        return None;
    }
    let (head, rest) = t.split_at(kw.len());
    if !head.eq_ignore_ascii_case(kw) {
        return None;
    }
    if rest
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    Some(rest.trim_start())
}

pub(crate) fn unquote(raw: &str) -> String {
    let t = raw.trim();
    let bytes = t.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"')
            || (first == b'\'' && last == b'\'')
            || (first == b'`' && last == b'`')
        {
            let inner = t.get(1..t.len() - 1).unwrap_or("");
            return inner.replace("\\\"", "\"").replace("\\'", "'");
        }
    }
    t.to_string()
}

pub(crate) fn find_seq_outside_quotes(s: &str, from: usize, seq: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let seqb = seq.as_bytes();
    if seqb.is_empty() || from >= bytes.len() {
        return None;
    }
    let mut i = from;
    let mut quote: Option<u8> = None;
    let mut escape = false;
    while i + seqb.len() <= bytes.len() {
        let b = bytes[i];
        if escape {
            escape = false;
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if b == b'\\' {
                escape = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if let Some(q) = starts_quote(bytes, i) {
            quote = Some(q);
            i += 1;
            continue;
        }
        if bytes.get(i..i + seqb.len()) == Some(seqb) {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub(crate) fn find_char_outside_quotes(s: &str, from: usize, ch: char) -> Option<usize> {
    find_seq_outside_quotes(s, from, &ch.to_string())
}

pub(crate) fn split_top_level<'a>(s: &'a str, delim: char) -> Vec<(usize, &'a str)> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut quote: Option<u8> = None;
    let mut escape = false;
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if escape {
            escape = false;
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if b == b'\\' {
                escape = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if let Some(q) = starts_quote(bytes, i) {
            quote = Some(q);
            i += 1;
            continue;
        }
        match b {
            b'[' | b'(' | b'{' => depth += 1,
            b']' | b')' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && b == delim as u8 {
            out.push((start, s.get(start..i).unwrap_or("")));
            start = i + 1;
        }
        i += 1;
    }
    out.push((start, s.get(start..).unwrap_or("")));
    out
}

pub(crate) fn parse_f64_token(raw: &str) -> Option<f64> {
    let v: f64 = raw.trim().parse().ok()?;
    if v.is_finite() { Some(v) } else { None }
}

pub(crate) fn parse_i64_token(raw: &str) -> Option<i64> {
    raw.trim().parse().ok()
}

use crate::frontends::common::{ModuleBuilder, provenance as shared_provenance};
pub(crate) use crate::frontends::common::{dict_from, op_span};

pub(crate) fn provenance(line: u32, col: u32) -> Attr {
    shared_provenance(FRONTEND_ID, line, col)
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

fn is_mermaid_feature_attr(key: &str) -> bool {
    matches!(
        key,
        "gitgraph" | "packet" | "note" | "requirement" | "architecture"
    )
}

fn mermaid_feature_op(
    key: &str,
    value: &Attr,
    node: &NodeSpec,
    target: ValueId,
    node_ssa: &BTreeMap<String, ValueId>,
    cluster_ssa: &BTreeMap<String, ValueId>,
    kind: &MermaidKind,
) -> Option<Operation> {
    let Attr::Dict(map) = value else {
        return None;
    };
    let provenance_attr = provenance(node.line, node.col);
    match key {
        "gitgraph" => Some(
            Operation::new("mermaid.gitgraph")
                .with_operand(target, Type::new("diagram.node"))
                .with_attr("gitgraph", Attr::Dict(map.clone()))
                .with_attr("provenance", provenance_attr),
        ),
        "packet" => Some(
            Operation::new("mermaid.packet")
                .with_operand(target, Type::new("diagram.node"))
                .with_attr("packet", Attr::Dict(map.clone()))
                .with_attr("provenance", provenance_attr),
        ),
        "requirement" => {
            let mut requirement = BTreeMap::new();
            let mut fields = Vec::new();
            for (k, v) in map {
                if k != "kind" {
                    fields.push(dict_from([
                        ("key", Attr::str(k.clone())),
                        ("value", v.clone()),
                    ]));
                }
                if matches!(
                    k.as_str(),
                    "kind"
                        | "id"
                        | "text"
                        | "risk"
                        | "verify_method"
                        | "verifyMethod"
                        | "rationale"
                ) {
                    requirement.insert(k.clone(), v.clone());
                }
            }
            requirement.insert("fields".to_string(), Attr::Array(fields));
            // `kind` is required by the typed schema; the parser always emits it.
            requirement
                .entry("kind".to_string())
                .or_insert_with(|| Attr::str("requirement"));
            Some(
                Operation::new("mermaid.requirement")
                    .with_operand(target, Type::new("diagram.node"))
                    .with_attr("requirement", Attr::Dict(requirement))
                    .with_attr("provenance", provenance_attr),
            )
        }
        "architecture" => {
            let mut architecture = BTreeMap::new();
            for (k, v) in map {
                if matches!(k.as_str(), "c4_type" | "args" | "kind" | "icon") {
                    architecture.insert(k.clone(), v.clone());
                }
            }
            let mut op = Operation::new("mermaid.architecture")
                .with_operand(target, Type::new("diagram.node"))
                .with_attr("architecture", Attr::Dict(architecture))
                .with_attr("provenance", provenance_attr);
            if let Some(Attr::Str(group)) = map.get("group")
                && let Some(&ssa) = cluster_ssa.get(&format!("arch-group:{group}"))
            {
                op = op.with_operand(ssa, Type::new("diagram.cluster"));
            }
            Some(op)
        }
        "note" => {
            let mut note = BTreeMap::new();
            for (k, v) in map {
                if matches!(k.as_str(), "text" | "position" | "index") {
                    note.insert(k.clone(), v.clone());
                }
            }
            if !note.contains_key("text") {
                note.insert("text".to_string(), Attr::str(node.label.clone()));
            }
            let mut op = Operation::new("mermaid.note")
                .with_operand(target, Type::new("diagram.node"))
                .with_attr("note", Attr::Dict(note))
                .with_attr("provenance", provenance_attr);
            let mut targets: Vec<&str> = Vec::new();
            match map.get("target") {
                Some(Attr::Str(t)) if !t.is_empty() => targets.push(t),
                _ => {}
            }
            if let Some(Attr::Array(items)) = map.get("targets") {
                for item in items {
                    if let Attr::Str(t) = item
                        && !t.is_empty()
                    {
                        targets.push(t);
                    }
                }
            }
            for target_key in targets {
                let resolved = node_ssa
                    .get(target_key)
                    .or_else(|| node_ssa.get(&format!("{target_key}")));
                if let Some(&ssa) = resolved {
                    op = op.with_operand(ssa, Type::new("diagram.node"));
                }
            }
            Some(op)
        }
        _ => {
            let _ = kind;
            None
        }
    }
}

fn encode_diagram(diagram: &SemanticDiagram, raw_body: &str) -> Result<Module, FrontendError> {
    let mut builder = ModuleBuilder::new(0);
    let page_id = builder.emit(
        Operation::new("diagram.page")
            .with_attr("id", Attr::str(PAGE_ID))
            .with_attr("canvas", canvas_attr())
            .with_attr(
                "provenance",
                provenance(diagram.header_line, diagram.header_col),
            ),
        "diagram.page",
    );
    let _ = page_id;
    if let Some(op) = builder.ops.last_mut() {
        op.span = op_span(diagram.header_line, diagram.header_col);
    }

    let mut cluster_ssa: BTreeMap<String, ValueId> = BTreeMap::new();
    for cluster in &diagram.clusters {
        if let Some(parent) = &cluster.parent
            && !diagram.cluster_index.contains_key(parent)
        {
            return Err(parse_error(
                cluster.line,
                cluster.col,
                format!(
                    "cluster '{}' references unknown parent cluster '{parent}'",
                    cluster.key
                ),
            ));
        }
        let mut body = cluster.body.clone();
        body.entry("kind".to_string())
            .or_insert_with(|| Attr::str("mermaid-cluster"));
        if let Some(parent) = &cluster.parent {
            body.entry("mermaid_parent".to_string())
                .or_insert_with(|| Attr::str(parent.clone()));
        }
        let mut op = Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr("id", Attr::str(format!("cluster:{}", cluster.key)))
            .with_attr("cluster_kind", Attr::str(cluster.kind.clone()))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(cluster.line, cluster.col));
        if let Some(parent) = &cluster.parent {
            op = op.with_attr("parent_id", Attr::str(format!("cluster:{parent}")));
        }
        if let Some(label) = &cluster.label
            && !label.is_empty()
        {
            op = op.with_attr("label", Attr::str(label.clone()));
        }
        if let Some(fkind) = &cluster.fragment_kind {
            let operands = cluster.fragment_guards.len().max(1) as i64;
            op = op.with_attr(
                "fragment",
                drawing_ir::features::fragment(
                    fkind.clone(),
                    cluster.fragment_guards.clone(),
                    operands,
                ),
            );
        }
        op.span = op_span(cluster.line, cluster.col);
        let ssa = builder.emit(op, "diagram.cluster");
        cluster_ssa.insert(cluster.key.clone(), ssa);
    }

    let mut node_ssa: BTreeMap<String, ValueId> = BTreeMap::new();
    for node in &diagram.nodes {
        if let Some(parent) = &node.parent
            && !diagram.cluster_index.contains_key(parent)
        {
            return Err(parse_error(
                node.line,
                node.col,
                format!(
                    "node '{}' references unknown parent cluster '{parent}'",
                    node.key
                ),
            ));
        }
        let mut body = node.body.clone();
        body.entry("kind".to_string())
            .or_insert_with(|| Attr::str("mermaid-node"));
        body.entry("mermaid_kind".to_string())
            .or_insert_with(|| Attr::str(diagram.kind.canonical()));
        let mut op = Operation::new("diagram.node")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_attr("id", Attr::str(format!("node:{}", node.key)))
            .with_attr("label", Attr::str(node.label.clone()))
            .with_attr("element_kind", Attr::str(node.element_kind.clone()))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(node.line, node.col));
        if let Some(parent) = &node.parent {
            op = op.with_attr("parent_id", Attr::str(format!("cluster:{parent}")));
        }
        if let Some(shape) = &node.shape {
            op = op.with_attr("shape", Attr::str(shape.clone()));
        }
        for (key, value) in &node.extra_attrs {
            if !is_mermaid_feature_attr(key) {
                op = op.with_attr(key.clone(), value.clone());
            }
        }
        op.span = op_span(node.line, node.col);
        let ssa = builder.emit(op, "diagram.node");
        node_ssa.insert(node.key.clone(), ssa);
    }

    for node in &diagram.nodes {
        let Some(&target) = node_ssa.get(&node.key) else {
            continue;
        };
        for (key, value) in &node.extra_attrs {
            if !is_mermaid_feature_attr(key) {
                continue;
            }
            if let Some(op) = mermaid_feature_op(
                key,
                value,
                node,
                target,
                &node_ssa,
                &cluster_ssa,
                &diagram.kind,
            ) {
                let mut op = op;
                op.span = op_span(node.line, node.col);
                let ty = op.name.clone();
                builder.emit(op, &ty);
            }
        }
    }

    for (idx, edge) in diagram.edges.iter().enumerate() {
        let Some(&tail) = node_ssa.get(&edge.from) else {
            return Err(parse_error(
                edge.line,
                edge.col,
                format!("edge references unknown source node '{}'", edge.from),
            ));
        };
        let Some(&head) = node_ssa.get(&edge.to) else {
            return Err(parse_error(
                edge.line,
                edge.col,
                format!("edge references unknown target node '{}'", edge.to),
            ));
        };
        let mut body = edge.body.clone();
        body.entry("kind".to_string())
            .or_insert_with(|| Attr::str("mermaid-edge"));
        body.entry("mermaid_kind".to_string())
            .or_insert_with(|| Attr::str(diagram.kind.canonical()));
        body.entry("mermaid_from".to_string())
            .or_insert_with(|| Attr::str(edge.from.clone()));
        body.entry("mermaid_to".to_string())
            .or_insert_with(|| Attr::str(edge.to.clone()));
        let mut op = Operation::new("diagram.edge")
            .with_attr("page_id", Attr::str(PAGE_ID))
            .with_operand(tail, Type::new("diagram.node"))
            .with_operand(head, Type::new("diagram.node"))
            .with_attr("id", Attr::str(format!("edge:{idx}")))
            .with_attr("edge_kind", Attr::str(edge.edge_kind.clone()))
            .with_attr("relation_kind", Attr::str(edge.relation_kind.clone()))
            .with_attr("body", Attr::Dict(body))
            .with_attr("provenance", provenance(edge.line, edge.col));
        if let Some(label) = &edge.label
            && !label.is_empty()
        {
            op = op.with_attr("label", Attr::str(label.clone()));
        }
        if let Some(port) = &edge.source_port {
            op = op.with_attr("source_port", Attr::str(port.clone()));
        }
        if let Some(port) = &edge.target_port {
            op = op.with_attr("target_port", Attr::str(port.clone()));
        }
        let source_card = edge
            .body
            .get("raw_cardinality_from")
            .or_else(|| edge.body.get("cardinality_source"))
            .or_else(|| edge.body.get("cardinality_from"));
        if let Some(Attr::Str(card)) = source_card {
            op = op.with_attr("source_multiplicity", Attr::str(card.clone()));
        }
        let target_card = edge
            .body
            .get("raw_cardinality_to")
            .or_else(|| edge.body.get("cardinality_target"))
            .or_else(|| edge.body.get("cardinality_to"));
        if let Some(Attr::Str(card)) = target_card {
            op = op.with_attr("target_multiplicity", Attr::str(card.clone()));
        }
        if let Some(Attr::Bool(identifying)) = edge.body.get("identifying") {
            op = op.with_attr("identifying", Attr::bool(*identifying));
        }
        if let Some(Attr::Str(notation)) = edge.body.get("erd_flavor") {
            op = op.with_attr("notation", Attr::str(notation.clone()));
        }
        if let Some(Attr::Str(fragment)) = edge.body.get("mermaid_scope") {
            op = op.with_attr("fragment_id", Attr::str(fragment.clone()));
        }
        if let Some(style) = &edge.style {
            op = op.with_attr("style", Attr::str(style.clone()));
        }
        for (key, value) in &edge.extra_attrs {
            op = op.with_attr(key.clone(), value.clone());
        }
        op.span = op_span(edge.line, edge.col);
        builder.emit(op, "diagram.edge");
    }

    let mut chart_index = 0usize;
    for extra in &diagram.extras {
        match extra {
            ExtraOp::Chart {
                chart_kind,
                chart,
                title,
                style,
                line,
                col,
            } => {
                let mut op = Operation::new("diagram.chart")
                    .with_attr("page_id", Attr::str(PAGE_ID))
                    .with_attr("id", Attr::str(format!("chart:{chart_index}")))
                    .with_attr("chart_kind", Attr::str(chart_kind.clone()))
                    .with_attr("chart", chart.clone())
                    .with_attr("provenance", provenance(*line, *col));
                if let Some(title) = title
                    && !title.is_empty()
                {
                    op = op.with_attr("title", Attr::str(title.clone()));
                }
                if let Some(style) = style {
                    op = op.with_attr("style", Attr::str(style.clone()));
                }
                op.span = op_span(*line, *col);
                builder.emit(op, "diagram.chart");
                chart_index += 1;
            }
        }
    }

    // Lossless raw source / directives / header metadata (mermaid.source op).
    let mut source = BTreeMap::new();
    source.insert(
        "kind".to_string(),
        Attr::str(diagram.kind.extension_token()),
    );
    source.insert("raw_body".to_string(), Attr::str(raw_body));
    if let Some(title) = &diagram.title {
        source.insert("title".to_string(), Attr::str(title.clone()));
    }
    if let Some(direction) = &diagram.direction {
        source.insert("direction".to_string(), Attr::str(direction.clone()));
    }
    if !diagram.header_rest.is_empty() {
        source.insert(
            "header_rest".to_string(),
            Attr::str(diagram.header_rest.clone()),
        );
    }
    if !diagram.directives.is_empty() {
        source.insert(
            "attributes".to_string(),
            Attr::Array(
                diagram
                    .directives
                    .iter()
                    .map(|d| Attr::str(d.clone()))
                    .collect(),
            ),
        );
    }
    if !diagram.metadata.is_empty() {
        source.insert("metadata".to_string(), Attr::Dict(diagram.metadata.clone()));
    }
    let mut source_op = Operation::new("mermaid.source")
        .with_attr("source", Attr::Dict(source))
        .with_attr(
            "provenance",
            provenance(diagram.header_line, diagram.header_col),
        );
    source_op.span = op_span(diagram.header_line, diagram.header_col);
    builder.emit(source_op, "mermaid.source");

    let doc_id = builder.next;
    let doc_name = diagram
        .title
        .clone()
        .unwrap_or_else(|| diagram.kind.canonical().to_string());
    let mut document = Operation::new("diagram.document")
        .with_attr("kind", Attr::str(FRONTEND_ID))
        .with_attr("name", Attr::str(doc_name))
        .with_attr("source_frontend", Attr::str(FRONTEND_ID))
        .with_attr("canvas", canvas_attr())
        .with_attr(
            "provenance",
            provenance(diagram.header_line, diagram.header_col),
        )
        .with_region(builder.ops)
        .with_result(doc_id, Type::new("diagram.document"));
    document.span = op_span(diagram.header_line, diagram.header_col);
    Ok(Module::new(vec![document]))
}

// ---------------------------------------------------------------------------
// Shared preview: Diagram IR -> materialized DrawIR/SceneIR -> SVG
// ---------------------------------------------------------------------------

/// Render a parsed Mermaid module to SVG through the shared
/// `diagram -> layout -> draw` lowering (T-080).
pub fn render_preview_svg(module: &Module) -> Result<String, FrontendError> {
    crate::ir_lowering::render_diagram_svg_with_engine(module, None)
        .map_err(|err| err.into_frontend_error(FRONTEND_ID))
}

/// Render an already verified Mermaid module through the shared lowering
/// without repeating the boundary verifier.
pub fn render_preview_svg_verified(module: &VerifiedModule<'_>) -> Result<String, FrontendError> {
    crate::ir_lowering::render_verified_diagram_svg_with_engine(module, None)
        .map_err(|err| err.into_frontend_error(FRONTEND_ID))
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

    fn first_rect_width(svg: &str) -> f64 {
        let rect = svg.find("<rect").expect("rect element");
        let rest = &svg[rect..];
        let width_at = rest.find("width=\"").expect("rect width") + "width=\"".len();
        let tail = &rest[width_at..];
        let end = tail.find('"').expect("width end");
        tail[..end].parse().expect("numeric width")
    }

    #[test]
    fn preview_sizes_nodes_from_measured_labels() {
        let short = parse_mermaid_to_module("flowchart TD\n  A[Short]\n").expect("short");
        let long_label = "W".repeat(80);
        let long_src = format!("flowchart TD\n  A[{long_label}]\n");
        let long = parse_mermaid_to_module(&long_src).expect("long");
        let short_w = first_rect_width(&render_preview_svg(&short).expect("short svg"));
        let long_w = first_rect_width(&render_preview_svg(&long).expect("long svg"));
        assert!(long_w > short_w, "{long_w} <= {short_w}");
        assert!(long_w > 140.0, "long label node should grow: {long_w}");
    }
}
