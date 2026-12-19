//! Pipeline scheduling data and lowering-rule registry.
//!
//! The `pipeline.*` dialect used to be an IR-level log of executed stages.
//! T-071 removes that role: the executed pipeline is now the recursive,
//! executable [`Schedule`] from [`crate::pass`] plus its [`ChangeLog`]
//! provenance trace.  Schedules are data, never IR ops, and are never fed to
//! the verifier.
//!
//! What remains here is deliberately small:
//!
//! * [`PipelineStage`] / [`ArtifactMetadata`] / [`StageCallback`] — stage
//!   identity and callback metadata for callers that instrument the pipeline.
//! * [`LoweringRule`] / [`LoweringRuleRegistry`] — the executable lowering
//!   registry T-072 builds on.
//! * [`LayoutOptions`] / [`FidelityLevel`] — validated stage options.
//! * [`dot_default_schedule`] — the built-in Rust-table default schedule for
//!   the DOT rich-parity route.
//!
//! [`Schedule`]: crate::pass::Schedule
//! [`ChangeLog`]: crate::pass::ChangeLog

use crate::layout_bridge::LayoutEngineOptions;
use crate::model::Attr;
use crate::pass::{Anchor, ChangeLog, Entry, Pass, PassOptions, Schedule, TraceKind, TraceNode};
use crate::schema_gen;
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

/// Pipeline stages matching the `pipeline.artifact.artifact_kind` vocabulary.
///
/// This is scheduling metadata, not an IR op.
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
    Verification(Vec<crate::verify::VerifyError>),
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

/// Layout stage options (keyed map).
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

    /// Deterministic single-line rendering used for schedule pass options.
    ///
    /// Keys come from the `BTreeMap` and therefore serialize in sorted order.
    pub fn to_option_string(&self) -> String {
        self.entries
            .iter()
            .map(|(key, value)| format!("{key}={}", attr_option_string(value)))
            .collect::<Vec<_>>()
            .join(",")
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

/// Validate layout options against a registered algorithm schema.
pub fn validate_layout_options(engine: &str, options: &LayoutOptions) -> Result<(), PipelineError> {
    let algorithm =
        schema_gen::algorithm(engine.trim()).ok_or_else(|| PipelineError::UnknownEngine {
            engine: engine.to_string(),
        })?;
    options.validate_for_algorithm(algorithm)
}

fn attr_option_string(value: &Attr) -> String {
    match value {
        Attr::Str(value) => value.clone(),
        Attr::Int(value) => value.to_string(),
        Attr::Float(value) => value.to_string(),
        Attr::Bool(value) => value.to_string(),
        Attr::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(attr_option_string)
                .collect::<Vec<_>>()
                .join(",")
        ),
        Attr::Dict(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(key, value)| format!("{key}:{}", attr_option_string(value)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Attr::Unit => "unit".to_string(),
        Attr::Bytes(bytes) => {
            let mut out = String::from("bytes[");
            for (i, byte) in bytes.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&format!("{byte:02x}"));
            }
            out.push(']');
            out
        }
        Attr::Type(ty) => format!("type:{}", ty.name()),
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

/// Metadata describing an artifact produced by a stage.
///
/// Artifacts are no longer SSA values in a `pipeline.document`; this is the
/// callback-facing description returned alongside the real IR modules.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtifactMetadata {
    pub id: String,
    pub kind: PipelineStage,
    pub result_type: String,
    pub dialect: Option<String>,
    pub payload: Option<Attr>,
}

impl ArtifactMetadata {
    pub fn new(kind: PipelineStage, id: impl Into<String>, dialect: Option<String>) -> Self {
        ArtifactMetadata {
            id: id.into(),
            kind,
            result_type: kind.result_type().to_string(),
            dialect,
            payload: None,
        }
    }
}

/// Minimal stage callback for instrumentation.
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

/// Built-in Rust-table default schedule for the DOT rich-parity route.
///
/// The executed sequence is the data equivalent of the previous recorded
/// `pipeline.document`:
///
/// ```text
/// module(
///   normalize(dot -> diagram),
///   lower(diagram -> layout),
///   layout(<engine>{<options>}),
///   materialize(),
///   render(<renderer>, svg)?)
/// ```
///
/// The layout entry remains an atomic pass; T-074 expands it into the
/// layout-level phase sub-schedule.  `record_render` appends the render stage
/// so the shape matches the previous IR log.
pub fn dot_default_schedule(
    algorithm: &str,
    engine_version: &str,
    layout_options: &LayoutOptions,
    record_render: bool,
    renderer: &str,
) -> Schedule {
    let mut entries = vec![
        Entry::Pass(
            Pass::new("normalize")
                .with_option("frontend", "dot")
                .with_option("aliases", "graphviz,gv")
                .with_option("rule", "dot-to-diagram"),
        ),
        Entry::Pass(Pass::new("lower").with_option("rule", "diagram-to-layout")),
        Entry::Pass(
            Pass::new("layout")
                .with_option("engine", algorithm)
                .with_option("engine_version", engine_version)
                .with_option("options", layout_options.to_option_string()),
        ),
        Entry::Pass(Pass::new("materialize").with_option("dialect", "draw")),
    ];
    if record_render {
        entries.push(Entry::Pass(
            Pass::new("render")
                .with_option("renderer", renderer)
                .with_option("format", "svg")
                .with_option("fidelity", FidelityLevel::NativeStable.as_str()),
        ));
    }
    Schedule { entries }
}

/// Stage content hashes collected by the pipeline driver.
///
/// One entry per executed atomic pass, in execution order.  Used to build the
/// [`ChangeLog`] provenance trace deterministically without re-running any
/// stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageHashes {
    pub stage: PipelineStage,
    pub before_hash: u64,
    pub after_hash: u64,
}

/// Build a provenance trace for `schedule` from the actual stage hashes.
///
/// The schedule and the hash list must describe the same passes in the same
/// order (the driver builds them together).  Nested entries are supported and
/// recorded as [`TraceKind::Scope`] nodes without children of their own.
pub fn trace_schedule(schedule: &Schedule, hashes: &[StageHashes]) -> ChangeLog {
    let mut cursor = 0;
    ChangeLog {
        nodes: trace_entries(&schedule.entries, hashes, &mut cursor, &Anchor::Module),
    }
}

fn trace_entries(
    entries: &[Entry],
    hashes: &[StageHashes],
    cursor: &mut usize,
    anchor: &Anchor,
) -> Vec<TraceNode> {
    let mut nodes = Vec::new();
    for entry in entries {
        match entry {
            Entry::Pass(pass) => {
                let Some(stage_hashes) = hashes.get(*cursor) else {
                    break;
                };
                *cursor += 1;
                nodes.push(TraceNode {
                    kind: TraceKind::Pass,
                    name: pass.name.clone(),
                    options: pass.options.clone(),
                    anchor: anchor.clone(),
                    before_hash: stage_hashes.before_hash,
                    after_hash: stage_hashes.after_hash,
                    children: Vec::new(),
                });
            }
            Entry::Nested {
                anchor: nested,
                schedule: child,
            } => {
                let children = trace_entries(&child.entries, hashes, cursor, nested);
                nodes.push(TraceNode {
                    kind: TraceKind::Scope,
                    name: nested.kind().as_str().to_string(),
                    options: PassOptions::new(),
                    anchor: nested.clone(),
                    before_hash: 0,
                    after_hash: 0,
                    children,
                });
            }
        }
    }
    nodes
}
