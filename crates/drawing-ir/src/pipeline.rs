//! Executable pipeline layer over the TableGen-defined `pipeline.*` dialect.
//!
//! The builder constructs a deterministic, verified `pipeline.document` whose
//! `stages` region contains the concrete stage ops (`pipeline.normalize`,
//! `lower`, `layout`, `layerize`, `materialize`, `render`, `package`) and
//! optional `pipeline.artifact` metadata carriers.  Lowering rules are
//! resolved through a validated registry; layout engines and options are
//! checked against the generated algorithm schema; SSA ids, op ids and
//! provenance are assigned deterministically.
//!
//! The builder only emits ops that pass `verify_module`; failures are
//! structured values ([PipelineError]), never panics.

use crate::layout_bridge::LayoutEngineOptions;
use crate::model::{Attr, Module, Operation, Span, Type, ValueId};
use crate::schema_gen;
use crate::verify::{VerifyError, verify_module};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

/// Default tool marker recorded in pipeline provenance.
pub const PIPELINE_TOOL: &str = "drawing-ir 0.1";

/// Pipeline stages matching the `pipeline.artifact.artifact_kind` vocabulary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PipelineStage {
    Parse,
    Normalize,
    Lower,
    Layout,
    Layerize,
    Materialize,
    Render,
    Package,
}

impl PipelineStage {
    pub fn as_str(self) -> &'static str {
        match self {
            PipelineStage::Parse => "parse",
            PipelineStage::Normalize => "normalize",
            PipelineStage::Lower => "lower",
            PipelineStage::Layout => "layout",
            PipelineStage::Layerize => "layerize",
            PipelineStage::Materialize => "materialize",
            PipelineStage::Render => "render",
            PipelineStage::Package => "package",
        }
    }

    fn stage_op(self) -> Option<&'static str> {
        match self {
            PipelineStage::Parse => None,
            PipelineStage::Normalize => Some("pipeline.normalize"),
            PipelineStage::Lower => Some("pipeline.lower"),
            PipelineStage::Layout => Some("pipeline.layout"),
            PipelineStage::Layerize => Some("pipeline.layerize"),
            PipelineStage::Materialize => Some("pipeline.materialize"),
            PipelineStage::Render => Some("pipeline.render"),
            PipelineStage::Package => Some("pipeline.package"),
        }
    }

    fn result_type(self) -> &'static str {
        match self {
            PipelineStage::Parse => "pipeline.document",
            PipelineStage::Normalize
            | PipelineStage::Lower
            | PipelineStage::Layout
            | PipelineStage::Render
            | PipelineStage::Package => "pipeline.artifact",
            PipelineStage::Layerize => "pipeline.layer_stack",
            PipelineStage::Materialize => "draw.scene",
        }
    }

    fn default_dialect(self) -> Option<&'static str> {
        match self {
            PipelineStage::Parse => None,
            PipelineStage::Normalize => Some("diagram"),
            PipelineStage::Lower => None,
            PipelineStage::Layout => Some("layout"),
            PipelineStage::Layerize => Some("layer"),
            PipelineStage::Materialize => Some("draw"),
            PipelineStage::Render => None,
            PipelineStage::Package => None,
        }
    }
}

impl fmt::Display for PipelineStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PipelineStage {
    type Err = PipelineError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "parse" => Ok(PipelineStage::Parse),
            "normalize" => Ok(PipelineStage::Normalize),
            "lower" => Ok(PipelineStage::Lower),
            "layout" => Ok(PipelineStage::Layout),
            "layerize" => Ok(PipelineStage::Layerize),
            "materialize" => Ok(PipelineStage::Materialize),
            "render" => Ok(PipelineStage::Render),
            "package" => Ok(PipelineStage::Package),
            _ => Err(PipelineError::UnknownStage {
                stage: s.to_string(),
            }),
        }
    }
}

/// Structured pipeline/lowering/layout-bridge failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipelineError {
    UnknownStage { stage: String },
    UnknownRule { name: String },
    DuplicateRule { name: String },
    InvalidRule { rule: String, message: String },
    UnknownEngine { engine: String },
    UnknownEngineOption { engine: String, option: String },
    InvalidArtifact { message: String },
    InvalidFrontend { message: String },
    InvalidOption { option: String, message: String },
    Verification(Vec<VerifyError>),
}

impl fmt::Display for PipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PipelineError::UnknownStage { stage } => write!(f, "unknown pipeline stage '{stage}'"),
            PipelineError::UnknownRule { name } => write!(f, "unknown lowering rule '{name}'"),
            PipelineError::DuplicateRule { name } => {
                write!(f, "lowering rule '{name}' is already registered")
            }
            PipelineError::InvalidRule { rule, message } => {
                write!(f, "invalid lowering rule '{rule}': {message}")
            }
            PipelineError::UnknownEngine { engine } => {
                write!(f, "unknown layout engine '{engine}'")
            }
            PipelineError::UnknownEngineOption { engine, option } => {
                write!(f, "layout engine '{engine}' has no option '{option}'")
            }
            PipelineError::InvalidArtifact { message } => {
                write!(f, "invalid pipeline artifact: {message}")
            }
            PipelineError::InvalidFrontend { message } => {
                write!(f, "invalid pipeline frontend: {message}")
            }
            PipelineError::InvalidOption { option, message } => {
                write!(f, "invalid option '{option}': {message}")
            }
            PipelineError::Verification(errors) => {
                write!(f, "pipeline emitted invalid Drawing IR: ")?;
                for (i, err) in errors.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{err}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for PipelineError {}

/// Frontend declaration recorded on `pipeline.document` and `normalize`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontendDecl {
    pub id: String,
    pub aliases: Vec<String>,
}

impl FrontendDecl {
    pub fn new(id: impl Into<String>) -> Self {
        FrontendDecl {
            id: id.into(),
            aliases: Vec::new(),
        }
    }

    pub fn with_alias(mut self, alias: impl Into<String>) -> Self {
        self.aliases.push(alias.into());
        self
    }

    pub fn with_aliases<I, S>(mut self, aliases: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.aliases.extend(aliases.into_iter().map(Into::into));
        self
    }

    pub fn validate(&self) -> Result<(), PipelineError> {
        if self.id.trim().is_empty() {
            return Err(PipelineError::InvalidFrontend {
                message: "frontend id must not be empty".to_string(),
            });
        }
        if self.aliases.iter().any(|alias| alias.trim().is_empty()) {
            return Err(PipelineError::InvalidFrontend {
                message: "frontend aliases must not be empty".to_string(),
            });
        }
        Ok(())
    }

    pub fn to_attr(&self) -> Attr {
        let mut map = BTreeMap::new();
        map.insert("id".to_string(), Attr::str(self.id.clone()));
        if !self.aliases.is_empty() {
            map.insert(
                "aliases".to_string(),
                Attr::Array(
                    self.aliases
                        .iter()
                        .map(|alias| Attr::str(alias.clone()))
                        .collect(),
                ),
            );
        }
        Attr::Dict(map)
    }
}

/// Pipeline stage options (`pipeline_options` struct attr).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PipelineOptions {
    pub deterministic: bool,
    pub diagnostics: Option<String>,
}

impl Default for PipelineOptions {
    fn default() -> Self {
        PipelineOptions {
            deterministic: true,
            diagnostics: Some("fail-closed".to_string()),
        }
    }
}

impl PipelineOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn deterministic(mut self, deterministic: bool) -> Self {
        self.deterministic = deterministic;
        self
    }

    pub fn diagnostics(mut self, diagnostics: impl Into<String>) -> Self {
        self.diagnostics = Some(diagnostics.into());
        self
    }

    pub fn validate(&self) -> Result<(), PipelineError> {
        if let Some(diagnostics) = &self.diagnostics
            && diagnostics.trim().is_empty()
        {
            return Err(PipelineError::InvalidOption {
                option: "diagnostics".to_string(),
                message: "diagnostics policy must not be empty".to_string(),
            });
        }
        Ok(())
    }

    pub fn to_attr(&self) -> Attr {
        let mut map = BTreeMap::new();
        map.insert("deterministic".to_string(), Attr::bool(self.deterministic));
        if let Some(diagnostics) = &self.diagnostics {
            map.insert("diagnostics".to_string(), Attr::str(diagnostics.clone()));
        }
        Attr::Dict(map)
    }
}

/// Provenance metadata (source span and/or pipeline stage origin).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Provenance {
    pub file: Option<String>,
    pub line: Option<u32>,
    pub col: Option<u32>,
    pub frontend: Option<String>,
    pub input: Option<String>,
    pub command: Option<String>,
    pub tool: Option<String>,
}

impl Provenance {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_span(span: &Span) -> Self {
        Provenance {
            file: span.file.clone(),
            line: Some(span.line),
            col: Some(span.column),
            ..Provenance::default()
        }
    }

    pub fn with_tool(mut self, tool: impl Into<String>) -> Self {
        self.tool = Some(tool.into());
        self
    }

    pub fn with_frontend(mut self, frontend: impl Into<String>) -> Self {
        self.frontend = Some(frontend.into());
        self
    }

    pub fn with_input(mut self, input: impl Into<String>) -> Self {
        self.input = Some(input.into());
        self
    }

    pub fn with_command(mut self, command: impl Into<String>) -> Self {
        self.command = Some(command.into());
        self
    }

    pub fn with_location(mut self, file: Option<String>, line: u32, col: u32) -> Self {
        self.file = file;
        self.line = Some(line);
        self.col = Some(col);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.file.is_none()
            && self.line.is_none()
            && self.col.is_none()
            && self.frontend.is_none()
            && self.input.is_none()
            && self.command.is_none()
            && self.tool.is_none()
    }

    pub fn to_span(&self) -> Option<Span> {
        match (self.line, self.col) {
            (None, None) => None,
            (line, col) => Some(Span {
                file: self.file.clone(),
                line: line.unwrap_or(1),
                column: col.unwrap_or(1),
            }),
        }
    }

    pub fn to_attr(&self) -> Option<Attr> {
        if self.is_empty() {
            return None;
        }
        let mut map = BTreeMap::new();
        if let Some(file) = &self.file {
            map.insert("file".to_string(), Attr::str(file.clone()));
        }
        if let Some(line) = self.line {
            map.insert("line".to_string(), Attr::int(i64::from(line)));
        }
        if let Some(col) = self.col {
            map.insert("col".to_string(), Attr::int(i64::from(col)));
        }
        if let Some(frontend) = &self.frontend {
            map.insert("frontend".to_string(), Attr::str(frontend.clone()));
        }
        if let Some(input) = &self.input {
            map.insert("input".to_string(), Attr::str(input.clone()));
        }
        if let Some(command) = &self.command {
            map.insert("command".to_string(), Attr::str(command.clone()));
        }
        if let Some(tool) = &self.tool {
            map.insert("tool".to_string(), Attr::str(tool.clone()));
        }
        Some(Attr::Dict(map))
    }
}

/// Named lowering pass between dialects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoweringRule {
    pub name: String,
    pub source: String,
    pub target: String,
}

impl LoweringRule {
    pub fn new(
        name: impl Into<String>,
        source: impl Into<String>,
        target: impl Into<String>,
    ) -> Self {
        LoweringRule {
            name: name.into(),
            source: source.into(),
            target: target.into(),
        }
    }

    pub fn validate(&self) -> Result<(), PipelineError> {
        for (field, value) in [
            ("name", &self.name),
            ("source", &self.source),
            ("target", &self.target),
        ] {
            if value.trim().is_empty() {
                return Err(PipelineError::InvalidRule {
                    rule: self.name.clone(),
                    message: format!("{field} must not be empty"),
                });
            }
        }
        Ok(())
    }

    pub fn to_attr(&self) -> Attr {
        let mut map = BTreeMap::new();
        map.insert("name".to_string(), Attr::str(self.name.clone()));
        map.insert("source".to_string(), Attr::str(self.source.clone()));
        map.insert("target".to_string(), Attr::str(self.target.clone()));
        Attr::Dict(map)
    }
}

fn normalize_rule_name(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

/// Registry of named lowering rules with deterministic lookup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoweringRuleRegistry {
    rules: Vec<LoweringRule>,
    index: BTreeMap<String, usize>,
}

impl LoweringRuleRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registry preloaded with the built-in frontend->diagram and
    /// diagram->layout->draw rules.
    pub fn with_defaults() -> Self {
        let mut registry = Self::new();
        for rule in [
            LoweringRule::new("dot-to-diagram", "dot", "diagram"),
            LoweringRule::new("mermaid-to-diagram", "mermaid", "diagram"),
            LoweringRule::new("plantuml-to-diagram", "plantuml", "diagram"),
            LoweringRule::new("d2-to-diagram", "d2", "diagram"),
            LoweringRule::new("penrose-to-diagram", "penrose", "diagram"),
            LoweringRule::new("paperdraw-to-diagram", "paperdraw", "diagram"),
            LoweringRule::new("diagram-to-layout", "diagram", "layout"),
            LoweringRule::new("diagram-to-draw", "diagram", "draw"),
            LoweringRule::new("layout-to-draw", "layout", "draw"),
        ] {
            registry
                .register(rule)
                .expect("built-in lowering rules are valid and unique");
        }
        registry
    }

    /// Register a rule atomically.  Duplicate names (case-insensitive,
    /// trimmed) and invalid rules are rejected.
    pub fn register(&mut self, rule: LoweringRule) -> Result<(), PipelineError> {
        rule.validate()?;
        let key = normalize_rule_name(&rule.name);
        if self.index.contains_key(&key) {
            return Err(PipelineError::DuplicateRule { name: rule.name });
        }
        let pos = self.rules.len();
        self.index.insert(key, pos);
        self.rules.push(rule);
        Ok(())
    }

    /// Resolve a rule name (case-insensitive, trimmed).
    pub fn resolve(&self, name: &str) -> Result<&LoweringRule, PipelineError> {
        self.index
            .get(&normalize_rule_name(name))
            .and_then(|&pos| self.rules.get(pos))
            .ok_or_else(|| PipelineError::UnknownRule {
                name: name.to_string(),
            })
    }

    pub fn get(&self, name: &str) -> Option<&LoweringRule> {
        self.resolve(name).ok()
    }

    pub fn rules(&self) -> &[LoweringRule] {
        &self.rules
    }

    /// Revalidate all registered rules and the lookup index.
    pub fn validate(&self) -> Result<(), PipelineError> {
        let mut seen = BTreeMap::new();
        for (pos, rule) in self.rules.iter().enumerate() {
            rule.validate()?;
            let key = normalize_rule_name(&rule.name);
            if seen.insert(key.clone(), pos).is_some() {
                return Err(PipelineError::DuplicateRule {
                    name: rule.name.clone(),
                });
            }
            match self.index.get(&key) {
                Some(&indexed) if indexed == pos => {}
                _ => {
                    return Err(PipelineError::InvalidRule {
                        rule: rule.name.clone(),
                        message: "registry index is inconsistent".to_string(),
                    });
                }
            }
        }
        if seen.len() != self.index.len() {
            return Err(PipelineError::InvalidRule {
                rule: String::new(),
                message: "registry contains unknown indexed entries".to_string(),
            });
        }
        Ok(())
    }
}

/// Render fidelity level (closed `fidelity_level` vocabulary).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FidelityLevel {
    NativeStable,
    NativeNormalized,
    Approximate,
    BakeRequired,
    SidecarPackage,
    DirectPreservation,
    Unsupported,
}

impl FidelityLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            FidelityLevel::NativeStable => "NativeStable",
            FidelityLevel::NativeNormalized => "NativeNormalized",
            FidelityLevel::Approximate => "Approximate",
            FidelityLevel::BakeRequired => "BakeRequired",
            FidelityLevel::SidecarPackage => "SidecarPackage",
            FidelityLevel::DirectPreservation => "DirectPreservation",
            FidelityLevel::Unsupported => "Unsupported",
        }
    }
}

impl FromStr for FidelityLevel {
    type Err = PipelineError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "NativeStable" => Ok(FidelityLevel::NativeStable),
            "NativeNormalized" => Ok(FidelityLevel::NativeNormalized),
            "Approximate" => Ok(FidelityLevel::Approximate),
            "BakeRequired" => Ok(FidelityLevel::BakeRequired),
            "SidecarPackage" => Ok(FidelityLevel::SidecarPackage),
            "DirectPreservation" => Ok(FidelityLevel::DirectPreservation),
            "Unsupported" => Ok(FidelityLevel::Unsupported),
            other => Err(PipelineError::InvalidOption {
                option: "fidelity".to_string(),
                message: format!("unknown fidelity level '{other}'"),
            }),
        }
    }
}

/// Stack specification for `pipeline.layerize`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerStackSpec {
    pub order: Vec<String>,
    pub default_visibility: Option<String>,
}

impl Default for LayerStackSpec {
    fn default() -> Self {
        LayerStackSpec {
            order: vec![
                "background".to_string(),
                "diagram".to_string(),
                "annotation".to_string(),
            ],
            default_visibility: None,
        }
    }
}

impl LayerStackSpec {
    pub fn new<I, S>(order: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        LayerStackSpec {
            order: order.into_iter().map(Into::into).collect(),
            default_visibility: None,
        }
    }

    /// Parse a comma-separated bottom-to-top order string.
    pub fn from_order(order: &str) -> Self {
        LayerStackSpec {
            order: order
                .split(',')
                .map(|part| part.trim().to_string())
                .filter(|part| !part.is_empty())
                .collect(),
            default_visibility: None,
        }
    }

    pub fn with_default_visibility(mut self, visibility: impl Into<String>) -> Self {
        self.default_visibility = Some(visibility.into());
        self
    }

    pub fn validate(&self) -> Result<(), PipelineError> {
        if self.order.is_empty() {
            return Err(PipelineError::InvalidOption {
                option: "stack.order".to_string(),
                message: "layer order must not be empty".to_string(),
            });
        }
        if self.order.iter().any(|layer| layer.trim().is_empty()) {
            return Err(PipelineError::InvalidOption {
                option: "stack.order".to_string(),
                message: "layer names must not be empty".to_string(),
            });
        }
        if let Some(visibility) = &self.default_visibility
            && visibility.trim().is_empty()
        {
            return Err(PipelineError::InvalidOption {
                option: "stack.default_visibility".to_string(),
                message: "default visibility must not be empty".to_string(),
            });
        }
        Ok(())
    }

    pub fn to_attr(&self) -> Attr {
        let mut map = BTreeMap::new();
        map.insert(
            "order".to_string(),
            Attr::str(
                self.order
                    .iter()
                    .map(|layer| layer.trim())
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        );
        if let Some(visibility) = &self.default_visibility {
            map.insert(
                "default_visibility".to_string(),
                Attr::str(visibility.clone()),
            );
        }
        Attr::Dict(map)
    }
}

/// Layout stage options (`layout_options` struct attr, keyed map).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutOptions {
    entries: BTreeMap<String, Attr>,
}

impl LayoutOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(mut self, key: impl Into<String>, value: Attr) -> Self {
        self.entries.insert(key.into(), value);
        self
    }

    pub fn insert(&mut self, key: impl Into<String>, value: Attr) {
        self.entries.insert(key.into(), value);
    }

    pub fn entries(&self) -> &BTreeMap<String, Attr> {
        &self.entries
    }

    pub fn rankdir(self, rankdir: impl Into<String>) -> Self {
        self.set("rankdir", Attr::str(rankdir))
    }

    pub fn nodesep(self, value: f64) -> Self {
        self.set("nodesep", Attr::float(value))
    }

    pub fn ranksep(self, value: f64) -> Self {
        self.set("ranksep", Attr::float(value))
    }

    pub fn splines(self, splines: impl Into<String>) -> Self {
        self.set("splines", Attr::str(splines))
    }

    pub fn overlap(self, overlap: impl Into<String>) -> Self {
        self.set("overlap", Attr::str(overlap))
    }

    pub fn profile(self, profile: impl Into<String>) -> Self {
        self.set("profile", Attr::str(profile))
    }

    pub fn from_engine_options(options: &LayoutEngineOptions) -> Self {
        let mut out = Self::new();
        out.insert("rankdir", Attr::str(options.rankdir.as_str()));
        out.insert("nodesep", Attr::float(options.nodesep));
        out.insert("edgesep", Attr::float(options.edgesep));
        out.insert("ranksep", Attr::float(options.ranksep));
        for (key, value) in &options.engine_specific {
            out.insert(key.clone(), value.to_attr());
        }
        out
    }

    pub fn from_attr(attr: &Attr) -> Result<Self, PipelineError> {
        match attr {
            Attr::Dict(map) => Ok(LayoutOptions {
                entries: map.clone(),
            }),
            _ => Err(PipelineError::InvalidOption {
                option: "options".to_string(),
                message: "layout options must be a dictionary".to_string(),
            }),
        }
    }

    pub fn to_attr(&self) -> Attr {
        Attr::Dict(self.entries.clone())
    }

    fn validate_for_algorithm(
        &self,
        algorithm: &schema_gen::AlgorithmInfo,
    ) -> Result<(), PipelineError> {
        for (key, value) in &self.entries {
            if key.trim().is_empty() {
                return Err(PipelineError::InvalidOption {
                    option: "options".to_string(),
                    message: "layout option names must not be empty".to_string(),
                });
            }
            ensure_finite_attr(value, &format!("options.{key}"))?;
            let declared = algorithm.options.iter().any(|opt| opt.name == key.as_str());
            if !declared && !algorithm.open {
                return Err(PipelineError::UnknownEngineOption {
                    engine: algorithm.name.to_string(),
                    option: key.clone(),
                });
            }
        }
        Ok(())
    }
}

fn ensure_finite_attr(value: &Attr, option: &str) -> Result<(), PipelineError> {
    match value {
        Attr::Float(v) if !v.is_finite() => Err(PipelineError::InvalidOption {
            option: option.to_string(),
            message: "non-finite float".to_string(),
        }),
        Attr::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                ensure_finite_attr(item, &format!("{option}[{i}]"))?;
            }
            Ok(())
        }
        Attr::Dict(map) => {
            for (key, item) in map {
                ensure_finite_attr(item, &format!("{option}.{key}"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Metadata describing an artifact produced by a stage or `pipeline.artifact`.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtifactMetadata {
    pub id: String,
    pub ssa_id: ValueId,
    pub kind: PipelineStage,
    pub result_type: String,
    pub dialect: Option<String>,
    pub payload: Option<Attr>,
}

/// Minimal stage callback for instrumentation or custom stage wiring.
pub trait StageCallback {
    fn on_stage(
        &mut self,
        stage: PipelineStage,
        artifact: &ArtifactMetadata,
    ) -> Result<(), PipelineError>;
}

impl<F> StageCallback for F
where
    F: FnMut(PipelineStage, &ArtifactMetadata) -> Result<(), PipelineError>,
{
    fn on_stage(
        &mut self,
        stage: PipelineStage,
        artifact: &ArtifactMetadata,
    ) -> Result<(), PipelineError> {
        self(stage, artifact)
    }
}

/// Verified module plus artifact metadata produced by [PipelineBuilder].
#[derive(Clone, Debug, PartialEq)]
pub struct PipelineBuild {
    pub module: Module,
    pub artifacts: Vec<ArtifactMetadata>,
}

/// Fluent builder for a verified `pipeline.document` module.
pub struct PipelineBuilder {
    frontend: FrontendDecl,
    options: PipelineOptions,
    document_id: String,
    provenance: Provenance,
    span: Option<Span>,
    rules: LoweringRuleRegistry,
    callbacks: Vec<Box<dyn StageCallback>>,
    next_ssa: ValueId,
    document_value: ValueId,
    current_value: ValueId,
    current_type: String,
    current_dialect: Option<String>,
    current_artifact: Option<ArtifactMetadata>,
    stages: Vec<Operation>,
    artifacts: Vec<ArtifactMetadata>,
    stage_ordinal: u32,
}

impl fmt::Debug for PipelineBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PipelineBuilder")
            .field("frontend", &self.frontend)
            .field("options", &self.options)
            .field("document_id", &self.document_id)
            .field("stages", &self.stages.len())
            .field("artifacts", &self.artifacts.len())
            .finish()
    }
}

impl PipelineBuilder {
    /// Start a pipeline for `frontend` with validated pipeline options and the
    /// built-in lowering rule registry.
    pub fn new(
        frontend: impl Into<String>,
        options: PipelineOptions,
    ) -> Result<Self, PipelineError> {
        let frontend = FrontendDecl::new(frontend);
        frontend.validate()?;
        options.validate()?;
        let document_value = 0;
        Ok(PipelineBuilder {
            current_dialect: Some(frontend.id.trim().to_string()),
            frontend,
            options,
            document_id: "pipeline-document".to_string(),
            provenance: Provenance::new().with_tool(PIPELINE_TOOL),
            span: None,
            rules: LoweringRuleRegistry::with_defaults(),
            callbacks: Vec::new(),
            next_ssa: document_value + 1,
            document_value,
            current_value: document_value,
            current_type: "pipeline.document".to_string(),
            current_artifact: None,
            stages: Vec::new(),
            artifacts: Vec::new(),
            stage_ordinal: 0,
        })
    }

    /// Alias for [PipelineBuilder::new]: creates the pipeline.document
    /// declaration.
    pub fn document(
        frontend: impl Into<String>,
        options: PipelineOptions,
    ) -> Result<Self, PipelineError> {
        Self::new(frontend, options)
    }

    pub fn with_aliases<I, S>(mut self, aliases: I) -> Result<Self, PipelineError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.frontend = self.frontend.with_aliases(aliases);
        self.frontend.validate()?;
        Ok(self)
    }

    pub fn with_frontend(mut self, frontend: FrontendDecl) -> Result<Self, PipelineError> {
        frontend.validate()?;
        self.current_dialect = Some(frontend.id.trim().to_string());
        self.frontend = frontend;
        Ok(self)
    }

    pub fn with_document_id(mut self, id: impl Into<String>) -> Result<Self, PipelineError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(PipelineError::InvalidOption {
                option: "document_id".to_string(),
                message: "document id must not be empty".to_string(),
            });
        }
        self.document_id = id;
        Ok(self)
    }

    pub fn with_options(mut self, options: PipelineOptions) -> Result<Self, PipelineError> {
        options.validate()?;
        self.options = options;
        Ok(self)
    }

    pub fn with_provenance(mut self, provenance: Provenance) -> Self {
        self.provenance = provenance;
        if self.span.is_none() {
            self.span = self.provenance.to_span();
        }
        self
    }

    pub fn with_span(mut self, span: Span) -> Self {
        self.provenance.file = span.file.clone();
        self.provenance.line = Some(span.line);
        self.provenance.col = Some(span.column);
        self.span = Some(span);
        self
    }

    pub fn with_rules(mut self, rules: LoweringRuleRegistry) -> Self {
        self.rules = rules;
        self
    }

    pub fn with_rule(mut self, rule: LoweringRule) -> Result<Self, PipelineError> {
        self.rules.register(rule)?;
        Ok(self)
    }

    pub fn with_callback<C>(mut self, callback: C) -> Self
    where
        C: StageCallback + 'static,
    {
        self.callbacks.push(Box::new(callback));
        self
    }

    pub fn current_artifact(&self) -> Option<&ArtifactMetadata> {
        self.current_artifact.as_ref()
    }

    pub fn artifacts(&self) -> &[ArtifactMetadata] {
        &self.artifacts
    }

    fn provenance_attr(&self) -> Option<Attr> {
        self.provenance.to_attr()
    }

    fn apply_provenance(&self, op: &mut Operation) {
        if let Some(provenance) = self.provenance_attr() {
            op.attrs.insert("provenance".to_string(), provenance);
        }
        op.span = self.span.clone();
    }

    fn next_op_id(&mut self, stage: PipelineStage) -> String {
        self.stage_ordinal += 1;
        format!("{}-{}", stage.as_str(), self.stage_ordinal)
    }

    fn ensure_source(&self, stage: PipelineStage) -> Result<&'static str, PipelineError> {
        let Some(op_name) = stage.stage_op() else {
            return Err(PipelineError::UnknownStage {
                stage: stage.as_str().to_string(),
            });
        };
        let info = schema_gen::lookup(op_name).ok_or_else(|| PipelineError::InvalidArtifact {
            message: format!("stage op '{op_name}' is missing from the schema"),
        })?;
        let allowed = info.operands.first().map(|port| port.types).unwrap_or(&[]);
        if !allowed.contains(&self.current_type.as_str()) {
            return Err(PipelineError::InvalidArtifact {
                message: format!(
                    "stage '{}' cannot consume artifact of type '{}'",
                    stage.as_str(),
                    self.current_type
                ),
            });
        }
        Ok(op_name)
    }

    fn resolve_rule(&self, name: &str) -> Result<LoweringRule, PipelineError> {
        let rule = self.rules.resolve(name)?.clone();
        rule.validate()?;
        if let Some(dialect) = &self.current_dialect
            && !dialect.trim().eq_ignore_ascii_case(rule.source.trim())
        {
            return Err(PipelineError::InvalidArtifact {
                message: format!(
                    "rule '{}' expects source dialect '{}', current artifact dialect is '{}'",
                    rule.name, rule.source, dialect
                ),
            });
        }
        Ok(rule)
    }

    fn finish_stage(
        &mut self,
        mut op: Operation,
        stage: PipelineStage,
        id: String,
        dialect: Option<String>,
    ) -> Result<(), PipelineError> {
        let ssa = self.next_ssa;
        self.next_ssa += 1;
        let result_type = stage.result_type();
        op = op.with_result(ssa, Type::new(result_type));
        self.apply_provenance(&mut op);
        let meta = ArtifactMetadata {
            id,
            ssa_id: ssa,
            kind: stage,
            result_type: result_type.to_string(),
            dialect,
            payload: None,
        };
        self.current_value = ssa;
        self.current_type = result_type.to_string();
        self.current_artifact = Some(meta.clone());
        self.stages.push(op);
        self.artifacts.push(meta.clone());
        for callback in &mut self.callbacks {
            callback.on_stage(stage, &meta)?;
        }
        Ok(())
    }

    /// Append `pipeline.normalize` consuming the document or previous stage.
    pub fn normalize(mut self, rule_name: &str) -> Result<Self, PipelineError> {
        let op_name = self.ensure_source(PipelineStage::Normalize)?;
        let rule = self.resolve_rule(rule_name)?;
        let id = self.next_op_id(PipelineStage::Normalize);
        let op = Operation::new(op_name)
            .with_operand(self.current_value, Type::new(self.current_type.clone()))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("frontend", self.frontend.to_attr())
            .with_attr("rule", rule.to_attr())
            .with_attr("options", self.options.to_attr());
        self.current_dialect = Some(rule.target.clone());
        self.finish_stage(op, PipelineStage::Normalize, id, Some(rule.target))?;
        Ok(self)
    }

    /// Append `pipeline.lower` consuming the previous stage.
    pub fn lower(mut self, rule_name: &str) -> Result<Self, PipelineError> {
        let op_name = self.ensure_source(PipelineStage::Lower)?;
        let rule = self.resolve_rule(rule_name)?;
        let id = self.next_op_id(PipelineStage::Lower);
        let op = Operation::new(op_name)
            .with_operand(self.current_value, Type::new(self.current_type.clone()))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("rule", rule.to_attr())
            .with_attr("options", self.options.to_attr());
        self.current_dialect = Some(rule.target.clone());
        self.finish_stage(op, PipelineStage::Lower, id, Some(rule.target))?;
        Ok(self)
    }

    /// Append `pipeline.layout` with a registered engine and validated options.
    pub fn layout(
        mut self,
        engine: &str,
        engine_version: impl Into<String>,
        options: LayoutOptions,
    ) -> Result<Self, PipelineError> {
        let op_name = self.ensure_source(PipelineStage::Layout)?;
        let algorithm =
            schema_gen::algorithm(engine.trim()).ok_or_else(|| PipelineError::UnknownEngine {
                engine: engine.to_string(),
            })?;
        options.validate_for_algorithm(algorithm)?;
        let engine_version = engine_version.into();
        if engine_version.trim().is_empty() {
            return Err(PipelineError::InvalidOption {
                option: "engine_version".to_string(),
                message: "engine version must not be empty".to_string(),
            });
        }
        let id = self.next_op_id(PipelineStage::Layout);
        let op = Operation::new(op_name)
            .with_operand(self.current_value, Type::new(self.current_type.clone()))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("engine", Attr::str(algorithm.name))
            .with_attr("engine_version", Attr::str(engine_version))
            .with_attr("options", options.to_attr())
            .with_attr("pipeline_options", self.options.to_attr());
        self.current_dialect = Some("layout".to_string());
        self.finish_stage(
            op,
            PipelineStage::Layout,
            id,
            PipelineStage::Layout.default_dialect().map(str::to_string),
        )?;
        Ok(self)
    }

    /// Append `pipeline.layerize` producing a `pipeline.layer_stack`.
    pub fn layerize(mut self, stack: LayerStackSpec) -> Result<Self, PipelineError> {
        let op_name = self.ensure_source(PipelineStage::Layerize)?;
        stack.validate()?;
        let id = self.next_op_id(PipelineStage::Layerize);
        let op = Operation::new(op_name)
            .with_operand(self.current_value, Type::new(self.current_type.clone()))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("stack", stack.to_attr())
            .with_attr("options", self.options.to_attr());
        self.current_dialect = Some("layer".to_string());
        self.finish_stage(
            op,
            PipelineStage::Layerize,
            id,
            PipelineStage::Layerize
                .default_dialect()
                .map(str::to_string),
        )?;
        Ok(self)
    }

    /// Append `pipeline.materialize` producing a `draw.scene`.
    pub fn materialize(mut self) -> Result<Self, PipelineError> {
        let op_name = self.ensure_source(PipelineStage::Materialize)?;
        let id = self.next_op_id(PipelineStage::Materialize);
        let op = Operation::new(op_name)
            .with_operand(self.current_value, Type::new(self.current_type.clone()))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("options", self.options.to_attr());
        self.current_dialect = Some("draw".to_string());
        self.finish_stage(
            op,
            PipelineStage::Materialize,
            id,
            PipelineStage::Materialize
                .default_dialect()
                .map(str::to_string),
        )?;
        Ok(self)
    }

    /// Append `pipeline.render` producing a rendered `pipeline.artifact`.
    pub fn render(
        mut self,
        renderer: impl Into<String>,
        format: impl Into<String>,
        fidelity: Option<FidelityLevel>,
    ) -> Result<Self, PipelineError> {
        let op_name = self.ensure_source(PipelineStage::Render)?;
        let renderer = renderer.into();
        let format = format.into();
        if renderer.trim().is_empty() {
            return Err(PipelineError::InvalidOption {
                option: "renderer".to_string(),
                message: "renderer must not be empty".to_string(),
            });
        }
        if format.trim().is_empty() {
            return Err(PipelineError::InvalidOption {
                option: "format".to_string(),
                message: "format must not be empty".to_string(),
            });
        }
        let id = self.next_op_id(PipelineStage::Render);
        let mut op = Operation::new(op_name)
            .with_operand(self.current_value, Type::new(self.current_type.clone()))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("renderer", Attr::str(renderer))
            .with_attr("format", Attr::str(format.clone()))
            .with_attr("options", self.options.to_attr());
        if let Some(level) = fidelity {
            let mut map = BTreeMap::new();
            map.insert("level".to_string(), Attr::str(level.as_str()));
            op = op.with_attr("fidelity", Attr::Dict(map));
        }
        self.current_dialect = Some(format.clone());
        self.finish_stage(op, PipelineStage::Render, id, Some(format))?;
        Ok(self)
    }

    /// Append `pipeline.package` producing a packaged `pipeline.artifact`.
    pub fn package(mut self, package_kind: impl Into<String>) -> Result<Self, PipelineError> {
        let op_name = self.ensure_source(PipelineStage::Package)?;
        let package_kind = package_kind.into();
        if package_kind.trim().is_empty() {
            return Err(PipelineError::InvalidOption {
                option: "package_kind".to_string(),
                message: "package kind must not be empty".to_string(),
            });
        }
        let id = self.next_op_id(PipelineStage::Package);
        let op = Operation::new(op_name)
            .with_operand(self.current_value, Type::new(self.current_type.clone()))
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("package_kind", Attr::str(package_kind.clone()))
            .with_attr("options", self.options.to_attr());
        self.current_dialect = Some(package_kind.clone());
        self.finish_stage(op, PipelineStage::Package, id, Some(package_kind))?;
        Ok(self)
    }

    /// Emit a `pipeline.artifact` metadata carrier without changing the
    /// current stage chain.
    pub fn artifact(
        mut self,
        kind: PipelineStage,
        payload: Option<Attr>,
    ) -> Result<Self, PipelineError> {
        self.stage_ordinal += 1;
        let id = format!("artifact-{}", self.stage_ordinal);
        let ssa = self.next_ssa;
        self.next_ssa += 1;
        let mut op = Operation::new("pipeline.artifact")
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("artifact_kind", Attr::str(kind.as_str()));
        if let Some(payload) = &payload {
            let Attr::Dict(map) = payload else {
                return Err(PipelineError::InvalidArtifact {
                    message: "pipeline.artifact payload must be a payload dictionary".to_string(),
                });
            };
            if let Some(schema) = schema_gen::attr_type("payload") {
                for key in map.keys() {
                    if !schema.keys.iter().any(|spec| spec.name == key.as_str()) {
                        return Err(PipelineError::InvalidArtifact {
                            message: format!(
                                "pipeline.artifact payload has undeclared key '{key}'"
                            ),
                        });
                    }
                }
            }
            ensure_finite_attr(payload, "payload")?;
            op = op.with_attr("payload", payload.clone());
        }
        op = op.with_result(ssa, Type::new("pipeline.artifact"));
        self.apply_provenance(&mut op);
        let meta = ArtifactMetadata {
            id,
            ssa_id: ssa,
            kind,
            result_type: "pipeline.artifact".to_string(),
            dialect: None,
            payload,
        };
        self.stages.push(op);
        self.artifacts.push(meta.clone());
        for callback in &mut self.callbacks {
            callback.on_stage(kind, &meta)?;
        }
        Ok(self)
    }

    /// Verify and return the built module.
    pub fn build(self) -> Result<Module, PipelineError> {
        Ok(self.build_with_artifacts()?.module)
    }

    /// Verify and return the module together with collected artifact metadata.
    pub fn build_with_artifacts(mut self) -> Result<PipelineBuild, PipelineError> {
        let stages = std::mem::take(&mut self.stages);
        let mut doc = Operation::new("pipeline.document")
            .with_attr("id", Attr::str(self.document_id.clone()))
            .with_attr("frontend", self.frontend.to_attr())
            .with_attr("options", self.options.to_attr())
            .with_region(stages)
            .with_result(self.document_value, Type::new("pipeline.document"));
        self.apply_provenance(&mut doc);
        let module = Module::new(vec![doc]);
        verify_module(&module).map_err(PipelineError::Verification)?;
        Ok(PipelineBuild {
            module,
            artifacts: std::mem::take(&mut self.artifacts),
        })
    }
}
