//! Pass manager, analysis manager, change log and IR mapping (T-070).
//!
//! This module is the executable skeleton for the MLIR-style pass
//! infrastructure described by GOAL.md D-02/I12 and PLAN.md §8:
//!
//! * [`Schedule`] is data, not IR.  An entry is either an atomic [`Pass`]
//!   (name + deterministic option map) or a [`Nested`](Entry::Nested)
//!   sub-schedule plus a scope [`Anchor`] (module / page / cluster /
//!   connected component).
//! * [`PassManager`] is generic over the executed scope type.  Two levels are
//!   instantiated from the same machinery, never distinguished by an
//!   `if level == …` branch:
//!     - [`IrPassManager`](PassManager<Module>) executes [`IrModulePass`]es
//!       over a whole [`Module`].  A pass must walk every op it is given and
//!       leave ops it does not recognize byte-for-byte unchanged (I11).
//!     - [`LayoutPassManager`](PassManager<LayoutScope>) executes
//!       [`LayoutPass`]es over an explicit [`LayoutScope`].  A layout scope
//!       is the complete `LayoutProblem` + `LayoutState` pair (the LLVM
//!       `MachineFunction` analogue), not a walk over IR ops.
//! * [`AnalysisManager`] stores typed analyses by deterministic name.  Passes
//!   declare required and preserved analyses; a pass whose execution changes
//!   the scope content hash invalidates every analysis it did not preserve.
//! * [`ChangeLog`] records the executed schedule as a provenance tree: pass
//!   name, options, scope anchor and before/after content hashes.
//! * [`IRMapping`] is the old-id → new-id remapping helper used by lowering
//!   and rewrites.
//!
//! `LayoutProblem` / `LayoutState` are intentionally minimal placeholders
//! until T-050 lands the shared layout representation.  They exist only so
//! that the layout pass level can be typed and exercised; they do not model a
//! layout engine.
//!
//! Determinism: schedules, option maps and analyses are ordered by
//! `BTreeMap`; hashes come from [`text::semantic_hash`] for IR modules and
//! from a documented FNV-1a over the layout scope fields below.  No time or
//! thread randomness is used.

use crate::model::{Attr, Module, Operation, ValueId};
use crate::text::semantic_hash;
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Errors produced by scheduling or pass execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PassError {
    /// A schedule entry named a pass that is not registered.
    UnknownPass { pass: String },
    /// A pass ran before one of the analyses it declared as required existed.
    MissingAnalysis { pass: String, analysis: String },
    /// A declared trust boundary failed verification.
    Verification { pass: String, errors: Vec<String> },
    /// A pass reported a domain-specific failure.
    Failed { pass: String, message: String },
    /// A scope could not enter the requested anchor.
    AnchorUnavailable { anchor: Anchor },
}

impl fmt::Display for PassError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PassError::UnknownPass { pass } => write!(f, "unknown pass '{pass}'"),
            PassError::MissingAnalysis { pass, analysis } => {
                write!(f, "pass '{pass}' requires missing analysis '{analysis}'")
            }
            PassError::Verification { pass, errors } => {
                write!(f, "verification failed after pass '{pass}': ")?;
                for (i, error) in errors.iter().enumerate() {
                    if i > 0 {
                        f.write_str("; ")?;
                    }
                    f.write_str(error)?;
                }
                Ok(())
            }
            PassError::Failed { pass, message } => write!(f, "pass '{pass}' failed: {message}"),
            PassError::AnchorUnavailable { anchor } => {
                write!(f, "anchor {anchor:?} is not available in this scope")
            }
        }
    }
}

impl std::error::Error for PassError {}

/// Deterministic pass option map.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PassOptions(BTreeMap<String, String>);

impl PassOptions {
    pub fn new() -> PassOptions {
        PassOptions(BTreeMap::new())
    }

    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.0.insert(key.into(), value.into());
    }

    pub fn with(mut self, key: impl Into<String>, value: impl Into<String>) -> PassOptions {
        self.insert(key, value);
        self
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<(String, String)> for PassOptions {
    fn from_iter<T: IntoIterator<Item = (String, String)>>(iter: T) -> Self {
        PassOptions(iter.into_iter().collect())
    }
}

/// One atomic pass entry: a name resolved against a manager's registry plus
/// its deterministic options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    pub name: String,
    pub options: PassOptions,
}

impl Pass {
    pub fn new(name: impl Into<String>) -> Pass {
        Pass {
            name: name.into(),
            options: PassOptions::new(),
        }
    }

    pub fn with_option(mut self, key: impl Into<String>, value: impl Into<String>) -> Pass {
        self.options.insert(key, value);
        self
    }
}

/// Scope anchor kind.  Anchors are scheduling data, never IR ops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AnchorKind {
    Module,
    Page,
    Cluster,
    Component,
}

impl AnchorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AnchorKind::Module => "module",
            AnchorKind::Page => "page",
            AnchorKind::Cluster => "cluster",
            AnchorKind::Component => "component",
        }
    }
}

/// A concrete anchor value.  `Page`, `Cluster` and `Component` carry the
/// stable textual identity supplied by the scope provider; they are not SSA
/// values.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Anchor {
    Module,
    Page(String),
    Cluster(String),
    Component(String),
}

impl Anchor {
    pub fn page(id: impl Into<String>) -> Anchor {
        Anchor::Page(id.into())
    }

    pub fn cluster(id: impl Into<String>) -> Anchor {
        Anchor::Cluster(id.into())
    }

    pub fn component(id: impl Into<String>) -> Anchor {
        Anchor::Component(id.into())
    }

    pub fn kind(&self) -> AnchorKind {
        match self {
            Anchor::Module => AnchorKind::Module,
            Anchor::Page(_) => AnchorKind::Page,
            Anchor::Cluster(_) => AnchorKind::Cluster,
            Anchor::Component(_) => AnchorKind::Component,
        }
    }
}

/// One schedule entry.  Nesting is unbounded; an atomic pass is simply a
/// sub-schedule that has not been split yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Pass(Pass),
    Nested { anchor: Anchor, schedule: Schedule },
}

/// A recursive, ordered pass schedule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Schedule {
    pub entries: Vec<Entry>,
}

impl Schedule {
    pub fn new() -> Schedule {
        Schedule {
            entries: Vec::new(),
        }
    }

    pub fn with_pass(mut self, pass: Pass) -> Schedule {
        self.entries.push(Entry::Pass(pass));
        self
    }

    pub fn with_nested(mut self, anchor: Anchor, schedule: Schedule) -> Schedule {
        self.entries.push(Entry::Nested { anchor, schedule });
        self
    }

    pub fn push(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Trait implemented by any scope a generic [`PassManager`] can execute over.
pub trait ExecutionScope: Sized {
    /// Deterministic content hash used by the change log and analysis
    /// invalidation.
    fn content_hash(&self) -> u64;

    /// Anchors of `kind` visible in this scope.  The default [`PassManager::run`]
    /// uses this method; callers can override it with an explicit callback via
    /// [`PassManager::run_with_anchor_source`].
    fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor>;

    /// Enter `anchor` and run `f` on the sub-scope.  Returns `false` when the
    /// anchor is not present.  Implementations must not expose a partial
    /// scope: `f` receives the complete IR / layout scope for that anchor.
    fn with_anchor(
        &mut self,
        anchor: &Anchor,
        f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
    ) -> Result<bool, PassError>;
}

/// Typed analysis storage keyed by deterministic names.
#[derive(Default)]
pub struct AnalysisManager {
    entries: BTreeMap<String, StoredAnalysis>,
}

struct StoredAnalysis {
    hash: u64,
    value: Box<dyn Any>,
}

impl AnalysisManager {
    pub fn new() -> AnalysisManager {
        AnalysisManager::default()
    }

    /// Insert or replace an analysis together with the content hash it was
    /// computed from.
    pub fn insert<T: Any>(&mut self, name: impl Into<String>, hash: u64, value: T) {
        self.entries.insert(
            name.into(),
            StoredAnalysis {
                hash,
                value: Box::new(value),
            },
        );
    }

    /// Look up an analysis without checking its content hash.  Scheduler
    /// invalidation guarantees that a present analysis was computed for the
    /// current scope unless a pass explicitly preserved it across a change.
    pub fn get<T: Any>(&self, name: &str) -> Option<&T> {
        self.entries
            .get(name)
            .and_then(|entry| entry.value.downcast_ref::<T>())
    }

    /// Look up an analysis only when it was computed from `hash`.
    pub fn get_at<T: Any>(&self, name: &str, hash: u64) -> Option<&T> {
        match self.entries.get(name) {
            Some(entry) if entry.hash == hash => entry.value.downcast_ref::<T>(),
            _ => None,
        }
    }

    /// Return the cached analysis if it is valid for `hash`; otherwise compute
    /// and store a fresh one.  This is the deterministic recomputation entry
    /// point used after invalidation.
    pub fn get_or_insert_with<T: Any>(
        &mut self,
        name: impl Into<String>,
        hash: u64,
        compute: impl FnOnce() -> T,
    ) -> &T {
        let name = name.into();
        let valid = matches!(
            self.entries.get(&name),
            Some(entry) if entry.hash == hash && entry.value.is::<T>()
        );
        if !valid {
            self.entries.insert(
                name.clone(),
                StoredAnalysis {
                    hash,
                    value: Box::new(compute()),
                },
            );
        }
        self.entries
            .get(&name)
            .and_then(|entry| entry.value.downcast_ref::<T>())
            .expect("analysis was just inserted with the requested type")
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    pub fn hash_of(&self, name: &str) -> Option<u64> {
        self.entries.get(name).map(|entry| entry.hash)
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.entries.keys()
    }

    pub fn invalidate(&mut self, name: &str) -> bool {
        self.entries.remove(name).is_some()
    }

    pub fn invalidate_all(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl fmt::Debug for AnalysisManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnalysisManager")
            .field("names", &self.entries.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Per-pass execution context.
pub struct PassContext<'a> {
    /// Options from the schedule entry that invoked the pass.
    pub options: &'a PassOptions,
    /// Analysis manager shared by the whole schedule execution.
    pub analyses: &'a mut AnalysisManager,
    /// Anchor of the scope currently being executed.
    pub anchor: &'a Anchor,
    /// Content hash captured immediately before the pass ran.
    pub scope_hash: u64,
}

/// A pass over a complete IR module.  It must visit the whole module and
/// preserve every op it does not recognize (GOAL.md I11).
pub trait IrModulePass {
    fn name(&self) -> &str;

    fn required_analyses(&self) -> &'static [&'static str] {
        &[]
    }

    fn preserved_analyses(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&mut self, module: &mut Module, ctx: &mut PassContext<'_>) -> Result<(), PassError>;
}

/// A pass over a complete layout scope.  Layout passes do not walk IR ops.
///
/// The scope type defaults to the placeholder [`LayoutScope`]; engines that
/// carry their own layout working set instantiate `LayoutPass<S>` with that
/// scope and register it through the same generic [`PassManager::register_layout`].
pub trait LayoutPass<S = LayoutScope> {
    fn name(&self) -> &str;

    fn required_analyses(&self) -> &'static [&'static str] {
        &[]
    }

    fn preserved_analyses(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&mut self, scope: &mut S, ctx: &mut PassContext<'_>) -> Result<(), PassError>;
}

/// Generic atomic pass used by [`PassManager`].  IR and layout levels are
/// installed through the adapters for [`IrModulePass`] / [`LayoutPass`];
/// custom scope types can implement this trait directly.
pub trait AtomicPass<S> {
    fn name(&self) -> &str;

    fn required_analyses(&self) -> &'static [&'static str] {
        &[]
    }

    fn preserved_analyses(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&mut self, scope: &mut S, ctx: &mut PassContext<'_>) -> Result<(), PassError>;
}

struct IrAdapter<P>(P);

impl<P: IrModulePass> AtomicPass<Module> for IrAdapter<P> {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn required_analyses(&self) -> &'static [&'static str] {
        self.0.required_analyses()
    }

    fn preserved_analyses(&self) -> &'static [&'static str] {
        self.0.preserved_analyses()
    }

    fn run(&mut self, module: &mut Module, ctx: &mut PassContext<'_>) -> Result<(), PassError> {
        self.0.run(module, ctx)
    }
}

struct LayoutAdapter<P>(P);

impl<P: LayoutPass<S>, S> AtomicPass<S> for LayoutAdapter<P> {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn required_analyses(&self) -> &'static [&'static str] {
        self.0.required_analyses()
    }

    fn preserved_analyses(&self) -> &'static [&'static str] {
        self.0.preserved_analyses()
    }

    fn run(&mut self, scope: &mut S, ctx: &mut PassContext<'_>) -> Result<(), PassError> {
        self.0.run(scope, ctx)
    }
}

/// Provenance tree node recorded by the change log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceKind {
    /// An atomic pass execution.
    Pass,
    /// One expansion of a nested sub-schedule over a concrete anchor.
    Scope,
}

/// One execution record in the provenance tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceNode {
    pub kind: TraceKind,
    /// Pass name for [`TraceKind::Pass`], anchor kind for
    /// [`TraceKind::Scope`].
    pub name: String,
    pub options: PassOptions,
    pub anchor: Anchor,
    pub before_hash: u64,
    pub after_hash: u64,
    pub children: Vec<TraceNode>,
}

/// Provenance trace of all executions performed by a manager.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeLog {
    pub nodes: Vec<TraceNode>,
}

impl ChangeLog {
    pub fn new() -> ChangeLog {
        ChangeLog::default()
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Total number of atomic pass executions in the tree.
    pub fn pass_count(&self) -> usize {
        fn count(nodes: &[TraceNode]) -> usize {
            nodes
                .iter()
                .map(|node| usize::from(node.kind == TraceKind::Pass) + count(&node.children))
                .sum()
        }
        count(&self.nodes)
    }
}

/// Verifier invoked at declared trust boundaries.
pub type Verifier<S> = Box<dyn FnMut(&S) -> Result<(), Vec<String>>>;

struct Runtime<'a, S> {
    passes: &'a mut BTreeMap<String, Box<dyn AtomicPass<S>>>,
    analyses: &'a mut AnalysisManager,
    trust_boundaries: &'a BTreeSet<String>,
    verifier: &'a mut Option<Verifier<S>>,
}

/// Generic pass manager.  The IR level is `PassManager<Module>` and the
/// layout level is `PassManager<LayoutScope>`; both share this
/// implementation.
pub struct PassManager<S> {
    passes: BTreeMap<String, Box<dyn AtomicPass<S>>>,
    analyses: AnalysisManager,
    log: ChangeLog,
    verifier: Option<Verifier<S>>,
    trust_boundaries: BTreeSet<String>,
}

impl<S> Default for PassManager<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> PassManager<S> {
    pub fn new() -> PassManager<S> {
        PassManager {
            passes: BTreeMap::new(),
            analyses: AnalysisManager::new(),
            log: ChangeLog::new(),
            verifier: None,
            trust_boundaries: BTreeSet::new(),
        }
    }

    /// Register (or replace) an atomic pass.  Registration order never affects
    /// execution; the schedule is the only source of ordering.
    pub fn register<P: AtomicPass<S> + 'static>(&mut self, pass: P) {
        self.passes.insert(pass.name().to_string(), Box::new(pass));
    }

    pub fn has_pass(&self, name: &str) -> bool {
        self.passes.contains_key(name)
    }

    /// Register a layout-level pass over scope type `S` (convenience for
    /// `register`).  The default `S = LayoutScope` keeps the existing
    /// placeholder-scope call sites unchanged.
    pub fn register_layout<P: LayoutPass<S> + 'static>(&mut self, pass: P) {
        self.register(LayoutAdapter(pass));
    }

    pub fn analyses(&self) -> &AnalysisManager {
        &self.analyses
    }

    pub fn analyses_mut(&mut self) -> &mut AnalysisManager {
        &mut self.analyses
    }

    pub fn change_log(&self) -> &ChangeLog {
        &self.log
    }

    pub fn take_change_log(&mut self) -> ChangeLog {
        std::mem::take(&mut self.log)
    }

    pub fn clear_change_log(&mut self) {
        self.log.clear();
    }

    /// Declare a trust boundary.  Verification runs immediately after the
    /// named pass executes; no other point is verified implicitly.
    pub fn declare_trust_boundary(&mut self, pass_name: impl Into<String>) {
        self.trust_boundaries.insert(pass_name.into());
    }

    pub fn clear_trust_boundaries(&mut self) {
        self.trust_boundaries.clear();
    }

    pub fn set_verifier(&mut self, verifier: Verifier<S>) {
        self.verifier = Some(verifier);
    }
}

impl<S: ExecutionScope> PassManager<S> {
    /// Execute `schedule` over `scope` using the default anchor provider
    /// ([`ExecutionScope::anchor_children`]).
    pub fn run(&mut self, scope: &mut S, schedule: &Schedule) -> Result<(), PassError> {
        let mut source = |scope: &S, kind: &AnchorKind| scope.anchor_children(*kind);
        self.run_with_anchor_source(scope, schedule, &mut source)
    }

    /// Execute `schedule`, asking `anchor_source` which concrete anchors a
    /// nested entry expands over.  The resulting trace is appended to the
    /// change log.
    pub fn run_with_anchor_source(
        &mut self,
        scope: &mut S,
        schedule: &Schedule,
        anchor_source: &mut dyn FnMut(&S, &AnchorKind) -> Vec<Anchor>,
    ) -> Result<(), PassError> {
        let mut runtime = Runtime {
            passes: &mut self.passes,
            analyses: &mut self.analyses,
            trust_boundaries: &self.trust_boundaries,
            verifier: &mut self.verifier,
        };
        let nodes = execute_schedule(
            scope,
            schedule,
            &Anchor::Module,
            &mut runtime,
            anchor_source,
        )?;
        self.log.nodes.extend(nodes);
        Ok(())
    }
}

impl PassManager<Module> {
    /// Register an IR-module pass (convenience for `register`).
    pub fn register_ir<P: IrModulePass + 'static>(&mut self, pass: P) {
        self.register(IrAdapter(pass));
    }

    /// Install a verifier that maps the structural verifier into the generic
    /// trust-boundary callback.
    pub fn set_module_verifier(&mut self) {
        self.set_verifier(Box::new(|module| {
            crate::verify::verify_at_boundary(module)
                .map_err(|errors| errors.into_iter().map(|error| error.to_string()).collect())
        }));
    }
}

/// IR-module pass manager.
pub type IrPassManager = PassManager<Module>;

/// Layout-level pass manager.
pub type LayoutPassManager = PassManager<LayoutScope>;

fn execute_schedule<S: ExecutionScope>(
    scope: &mut S,
    schedule: &Schedule,
    current_anchor: &Anchor,
    runtime: &mut Runtime<'_, S>,
    anchor_source: &mut dyn FnMut(&S, &AnchorKind) -> Vec<Anchor>,
) -> Result<Vec<TraceNode>, PassError> {
    let mut nodes = Vec::new();
    for entry in &schedule.entries {
        match entry {
            Entry::Pass(request) => {
                let before = scope.content_hash();
                let pass = runtime.passes.get_mut(&request.name).ok_or_else(|| {
                    PassError::UnknownPass {
                        pass: request.name.clone(),
                    }
                })?;
                for required in pass.required_analyses() {
                    if !runtime.analyses.contains(required) {
                        return Err(PassError::MissingAnalysis {
                            pass: request.name.clone(),
                            analysis: (*required).to_string(),
                        });
                    }
                }
                let preserved: Vec<&'static str> = pass.preserved_analyses().to_vec();
                {
                    let mut ctx = PassContext {
                        options: &request.options,
                        analyses: &mut *runtime.analyses,
                        anchor: current_anchor,
                        scope_hash: before,
                    };
                    pass.run(scope, &mut ctx)?;
                }
                let after = scope.content_hash();
                if after != before {
                    let names: Vec<String> = runtime.analyses.names().cloned().collect();
                    for name in names {
                        if !preserved.contains(&name.as_str()) {
                            runtime.analyses.invalidate(&name);
                        }
                    }
                }
                if runtime.trust_boundaries.contains(&request.name)
                    && let Some(verifier) = runtime.verifier.as_mut()
                {
                    verifier(scope).map_err(|errors| PassError::Verification {
                        pass: request.name.clone(),
                        errors,
                    })?;
                }
                nodes.push(TraceNode {
                    kind: TraceKind::Pass,
                    name: request.name.clone(),
                    options: request.options.clone(),
                    anchor: current_anchor.clone(),
                    before_hash: before,
                    after_hash: after,
                    children: Vec::new(),
                });
            }
            Entry::Nested {
                anchor,
                schedule: child_schedule,
            } => {
                let kind = anchor.kind();
                let anchors = anchor_source(scope, &kind);
                for resolved in anchors {
                    let before = scope.content_hash();
                    let mut children = Vec::new();
                    let mut run_child = |sub: &mut S| {
                        children = execute_schedule(
                            sub,
                            child_schedule,
                            &resolved,
                            runtime,
                            anchor_source,
                        )?;
                        Ok(())
                    };
                    let entered = scope.with_anchor(&resolved, &mut run_child)?;
                    drop(run_child);
                    if !entered {
                        continue;
                    }
                    let after = scope.content_hash();
                    nodes.push(TraceNode {
                        kind: TraceKind::Scope,
                        name: kind.as_str().to_string(),
                        options: PassOptions::new(),
                        anchor: resolved,
                        before_hash: before,
                        after_hash: after,
                        children,
                    });
                }
            }
        }
    }
    Ok(nodes)
}

// ---------------------------------------------------------------------------
// Layout-level scope (T-050 canonical problem/state)
// ---------------------------------------------------------------------------

pub use crate::layout_problem::{LayoutProblem, LayoutState};

/// The complete input and mutable output of one layout-level pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutScope {
    pub problem: LayoutProblem,
    pub state: LayoutState,
}


fn endpoint_code(endpoint: crate::LayoutEndpoint) -> u64 {
    match endpoint {
        crate::LayoutEndpoint::Node(i) => u64::from(i) << 1,
        crate::LayoutEndpoint::Cluster(i) => (u64::from(i) << 1) | 1,
    }
}

fn constraint_target_code(target: crate::ConstraintTarget) -> u64 {
    match target {
        crate::ConstraintTarget::Node(i) => u64::from(i) << 2,
        crate::ConstraintTarget::Edge(i) => (u64::from(i) << 2) | 1,
        crate::ConstraintTarget::Cluster(i) => (u64::from(i) << 2) | 2,
    }
}

/// Documented FNV-1a content hash over the layout scope.
pub fn layout_scope_hash(scope: &LayoutScope) -> u64 {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut hash = OFFSET;
    let mut write = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(PRIME);
        }
    };
    let write_u64 = |hash: &mut u64, value: u64| {
        for byte in value.to_le_bytes() {
            *hash ^= u64::from(byte);
            *hash = hash.wrapping_mul(PRIME);
        }
    };
    let write_f64 = |hash: &mut u64, value: f64| write_u64(hash, value.to_bits());
    let write_str = |hash: &mut u64, value: &str| {
        write_u64(hash, value.len() as u64);
        for byte in value.as_bytes() {
            *hash ^= u64::from(*byte);
            *hash = hash.wrapping_mul(PRIME);
        }
    };
    write(b"layout");
    write_u64(&mut hash, scope.problem.nodes.len() as u64);
    for node in &scope.problem.nodes {
        write_str(&mut hash, &node.id);
        write_u64(
            &mut hash,
            node.parent.map_or(u32::MAX as u64, |v| v as u64),
        );
        write_u64(
            &mut hash,
            node.parent_node.map_or(u32::MAX as u64, |v| v as u64),
        );
        write_f64(&mut hash, node.width);
        write_f64(&mut hash, node.height);
        write_u64(&mut hash, node.ports.start as u64);
        write_u64(&mut hash, node.ports.count as u64);
        if let Some(label) = &node.label {
            write_u64(&mut hash, 1);
            write_str(&mut hash, &label.text);
            write_f64(&mut hash, label.width);
            write_f64(&mut hash, label.height);
        } else {
            write_u64(&mut hash, 0);
        }
    }
    write_u64(&mut hash, scope.problem.edges.len() as u64);
    for edge in &scope.problem.edges {
        write_str(&mut hash, &edge.id);
        write_u64(&mut hash, endpoint_code(edge.source));
        write_u64(&mut hash, endpoint_code(edge.target));
    }
    write_u64(&mut hash, scope.problem.clusters.len() as u64);
    for cluster in &scope.problem.clusters {
        write_str(&mut hash, &cluster.id);
        write_u64(
            &mut hash,
            cluster.parent.map_or(u32::MAX as u64, |v| v as u64),
        );
    }
    write_u64(&mut hash, scope.problem.ports.len() as u64);
    for port in &scope.problem.ports {
        write_str(&mut hash, &port.name);
    }
    write_u64(&mut hash, scope.problem.constraints.len() as u64);
    for constraint in &scope.problem.constraints {
        write_u64(&mut hash, constraint_target_code(constraint.target));
        write_str(&mut hash, &constraint.name);
    }
    write_u64(&mut hash, scope.state.node_x.len() as u64);
    for i in 0..scope.state.node_x.len() {
        write_f64(&mut hash, scope.state.node_x[i]);
        write_f64(&mut hash, scope.state.node_y[i]);
        write_f64(&mut hash, scope.state.node_width[i]);
        write_f64(&mut hash, scope.state.node_height[i]);
    }
    write_u64(&mut hash, scope.state.points.len() as u64);
    for point in &scope.state.points {
        write_f64(&mut hash, point.x);
        write_f64(&mut hash, point.y);
    }
    write_f64(&mut hash, scope.state.graph_width);
    write_f64(&mut hash, scope.state.graph_height);
    write_u64(&mut hash, scope.state.scratch.len() as u64);
    for (key, value) in &scope.state.scratch {
        write_u64(&mut hash, key.len() as u64);
        write_str(&mut hash, key);
        write_u64(&mut hash, *value as u64);
    }
    hash
}
impl ExecutionScope for LayoutScope {
    fn content_hash(&self) -> u64 {
        layout_scope_hash(self)
    }

    fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
        match kind {
            AnchorKind::Module => vec![Anchor::Module],
            _ => Vec::new(),
        }
    }

    fn with_anchor(
        &mut self,
        anchor: &Anchor,
        f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
    ) -> Result<bool, PassError> {
        match anchor {
            Anchor::Module => {
                f(self)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

// The IR module is itself the module scope and a single expansion anchor.
impl ExecutionScope for Module {
    fn content_hash(&self) -> u64 {
        semantic_hash(self)
    }

    fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
        match kind {
            AnchorKind::Module => vec![Anchor::Module],
            _ => Vec::new(),
        }
    }

    fn with_anchor(
        &mut self,
        anchor: &Anchor,
        f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
    ) -> Result<bool, PassError> {
        match anchor {
            Anchor::Module => {
                f(self)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

// ---------------------------------------------------------------------------
// IR mapping
// ---------------------------------------------------------------------------

/// Old-id → new-id remapping helper for lowering and rewrites.
///
/// `values` remaps SSA [`ValueId`]s (operands and result ids).  `operations`
/// remaps operation identities carried by the conventional `id` string
/// attribute.  A missing entry means "keep the original id".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IRMapping {
    values: BTreeMap<ValueId, ValueId>,
    operations: BTreeMap<String, String>,
}

impl IRMapping {
    pub fn new() -> IRMapping {
        IRMapping::default()
    }

    pub fn map_value(&mut self, old: ValueId, new: ValueId) -> &mut Self {
        self.values.insert(old, new);
        self
    }

    pub fn map_operation(&mut self, old: impl Into<String>, new: impl Into<String>) -> &mut Self {
        self.operations.insert(old.into(), new.into());
        self
    }

    pub fn value(&self, old: ValueId) -> Option<ValueId> {
        self.values.get(&old).copied()
    }

    pub fn operation(&self, old: &str) -> Option<&str> {
        self.operations.get(old).map(String::as_str)
    }

    /// Resolve a value id, defaulting to the original id when unmapped.
    pub fn resolve_value(&self, old: ValueId) -> ValueId {
        self.values.get(&old).copied().unwrap_or(old)
    }

    /// Resolve an operation identity, defaulting to the original.
    pub fn resolve_operation<'a>(&'a self, old: &'a str) -> &'a str {
        self.operations.get(old).map(String::as_str).unwrap_or(old)
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.operations.is_empty()
    }

    pub fn value_count(&self) -> usize {
        self.values.len()
    }

    pub fn operation_count(&self) -> usize {
        self.operations.len()
    }

    /// Apply this mapping in place to a module: operands, result ids and the
    /// `id` attribute are rewritten recursively through nested regions.
    pub fn apply(&self, module: &mut Module) {
        apply_ops(&mut module.ops, self);
    }

    /// Convenience: clone `module` and return the mapped copy.
    pub fn remapped(&self, module: &Module) -> Module {
        let mut module = module.clone();
        self.apply(&mut module);
        module
    }
}

fn apply_ops(ops: &mut [Operation], mapping: &IRMapping) {
    for op in ops {
        for operand in &mut op.operands {
            *operand = mapping.resolve_value(*operand);
        }
        for (id, _) in &mut op.results {
            *id = mapping.resolve_value(*id);
        }
        if let Some(Attr::Str(id)) = op.attrs.get("id")
            && let Some(new_id) = mapping.operation(id)
        {
            let new_id = new_id.to_string();
            op.attrs.insert("id".to_string(), Attr::Str(new_id));
        }
        for region in &mut op.regions {
            apply_ops(&mut region.ops, mapping);
        }
    }
}

/// Build a component-anchored sub-flow: run `layout` then `pack` once per
/// connected component (T-074c).
///
/// The anchor value is a stable textual placeholder; the actual component
/// list is supplied by the scope's anchor provider, so the schedule stays
/// data and depth-limited only by the nesting.
pub fn component_schedule(layout: Schedule, pack: Pass) -> Schedule {
    Schedule::new().with_nested(Anchor::component("components"), layout.with_pass(pack))
}

/// Convert a generated algorithm schedule declaration into an executable
/// layout-level [`Schedule`] (T-064).  Nested entries use the same
/// placeholder anchors as [`component_schedule`]; the scope's anchor
/// provider supplies the concrete anchors.
pub fn schedule_from_algorithm_entries(
    entries: &[crate::schema_gen::AlgorithmScheduleEntry],
) -> Schedule {
    use crate::schema_gen::AlgorithmScheduleEntry;
    let mut schedule = Schedule::new();
    for entry in entries {
        match entry {
            AlgorithmScheduleEntry::Pass { name, options } => {
                let mut pass = Pass::new(*name);
                for (key, value) in *options {
                    pass.options.insert(*key, *value);
                }
                schedule.push(Entry::Pass(pass));
            }
            AlgorithmScheduleEntry::Nested { anchor, entries } => {
                let anchor = match *anchor {
                    "module" => Anchor::Module,
                    "page" => Anchor::page("pages"),
                    "cluster" => Anchor::cluster("clusters"),
                    "component" => Anchor::component("components"),
                    other => unreachable!("tblgen validates schedule anchors: {other}"),
                };
                schedule.push(Entry::Nested {
                    anchor,
                    schedule: schedule_from_algorithm_entries(entries),
                });
            }
        }
    }
    schedule
}

/// Expanded layout sub-schedule declared by `algorithms.td` for `name`
/// (T-064).  `None` means the algorithm is a single atomic pass.
pub fn algorithm_layout_schedule(name: &str) -> Option<Schedule> {
    let info = crate::schema_gen::algorithm(name)?;
    if info.schedule.is_empty() {
        None
    } else {
        Some(schedule_from_algorithm_entries(info.schedule))
    }
}

/// Expand a `layout(<engine>{...})` pass entry when its algorithm declares a
/// sub-schedule; otherwise return the atomic pass unchanged as a one-entry
/// schedule.
pub fn expand_layout_entry(pass: &Pass) -> Schedule {
    if pass.name == "layout"
        && let Some(engine) = pass.options.get("engine")
        && let Some(schedule) = algorithm_layout_schedule(engine)
    {
        return schedule;
    }
    Schedule::new().with_pass(pass.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Operation, Type};
    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(Default)]
    struct VecScope {
        hash: u64,
        log: Vec<String>,
    }

    impl ExecutionScope for VecScope {
        fn content_hash(&self) -> u64 {
            self.hash
        }

        fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
            match kind {
                AnchorKind::Module => vec![Anchor::Module],
                _ => Vec::new(),
            }
        }

        fn with_anchor(
            &mut self,
            anchor: &Anchor,
            f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
        ) -> Result<bool, PassError> {
            if *anchor == Anchor::Module {
                f(self)?;
                Ok(true)
            } else {
                Ok(false)
            }
        }
    }

    struct RecordPass {
        name: &'static str,
        word: &'static str,
    }

    impl AtomicPass<VecScope> for RecordPass {
        fn name(&self) -> &str {
            self.name
        }

        fn run(
            &mut self,
            scope: &mut VecScope,
            _ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            scope.log.push(self.word.to_string());
            scope.hash = scope.hash.wrapping_add(1);
            Ok(())
        }
    }

    fn recording_schedule() -> Schedule {
        Schedule::new()
            .with_pass(Pass::new("first"))
            .with_pass(Pass::new("second").with_option("k", "v"))
            .with_pass(Pass::new("third"))
    }

    #[test]
    fn atomic_passes_run_in_schedule_order() {
        let mut manager = PassManager::<VecScope>::new();
        manager.register(RecordPass {
            name: "first",
            word: "one",
        });
        manager.register(RecordPass {
            name: "second",
            word: "two",
        });
        manager.register(RecordPass {
            name: "third",
            word: "three",
        });
        let mut scope = VecScope::default();
        manager.run(&mut scope, &recording_schedule()).unwrap();
        assert_eq!(scope.log, ["one", "two", "three"]);
        let log = manager.change_log();
        assert_eq!(log.nodes.len(), 3);
        assert_eq!(log.pass_count(), 3);
        assert_eq!(log.nodes[1].options.get("k"), Some("v"));
    }

    struct TreeScope {
        id: String,
        touched: Vec<String>,
        children: Vec<TreeScope>,
    }

    impl TreeScope {
        fn leaf(id: &str) -> TreeScope {
            TreeScope {
                id: id.to_string(),
                touched: Vec::new(),
                children: Vec::new(),
            }
        }

        fn with_children(id: &str, children: Vec<TreeScope>) -> TreeScope {
            TreeScope {
                id: id.to_string(),
                touched: Vec::new(),
                children,
            }
        }
    }

    impl ExecutionScope for TreeScope {
        fn content_hash(&self) -> u64 {
            let mut hash = 0xcbf29ce484222325u64;
            for byte in self
                .id
                .bytes()
                .chain(self.touched.iter().flat_map(|s| s.bytes()))
            {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
            for child in &self.children {
                hash ^= child.content_hash();
                hash = hash.wrapping_mul(0x100000001b3);
            }
            hash
        }

        fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
            match kind {
                AnchorKind::Page => self
                    .children
                    .iter()
                    .map(|child| Anchor::page(child.id.clone()))
                    .collect(),
                AnchorKind::Module => vec![Anchor::Module],
                _ => Vec::new(),
            }
        }

        fn with_anchor(
            &mut self,
            anchor: &Anchor,
            f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
        ) -> Result<bool, PassError> {
            match anchor {
                Anchor::Module => {
                    f(self)?;
                    Ok(true)
                }
                Anchor::Page(id) => match self.children.iter_mut().find(|child| child.id == *id) {
                    Some(child) => {
                        f(child)?;
                        Ok(true)
                    }
                    None => Ok(false),
                },
                _ => Ok(false),
            }
        }
    }

    struct TouchAnchor;

    impl AtomicPass<TreeScope> for TouchAnchor {
        fn name(&self) -> &str {
            "touch"
        }

        fn run(
            &mut self,
            scope: &mut TreeScope,
            ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            let label = match ctx.anchor {
                Anchor::Page(id) => id.clone(),
                Anchor::Module => "module".to_string(),
                other => format!("{other:?}"),
            };
            scope.touched.push(label);
            Ok(())
        }
    }

    #[test]
    fn nested_schedule_expands_over_anchors() {
        let mut manager = PassManager::<TreeScope>::new();
        manager.register(TouchAnchor);
        let schedule = Schedule::new().with_pass(Pass::new("touch")).with_nested(
            Anchor::page("*"),
            Schedule::new().with_pass(Pass::new("touch")),
        );
        let mut scope =
            TreeScope::with_children("root", vec![TreeScope::leaf("a"), TreeScope::leaf("b")]);
        manager.run(&mut scope, &schedule).unwrap();
        assert_eq!(scope.touched, ["module"]);
        assert_eq!(scope.children[0].touched, ["a"]);
        assert_eq!(scope.children[1].touched, ["b"]);

        let log = manager.change_log();
        assert_eq!(log.nodes.len(), 3);
        assert_eq!(log.nodes[0].kind, TraceKind::Pass);
        assert_eq!(log.nodes[1].kind, TraceKind::Scope);
        assert_eq!(log.nodes[1].name, "page");
        assert_eq!(log.nodes[1].anchor, Anchor::page("a"));
        assert_eq!(log.nodes[1].children.len(), 1);
        assert_eq!(log.nodes[1].children[0].anchor, Anchor::page("a"));
        assert_eq!(log.nodes[2].anchor, Anchor::page("b"));
        assert_eq!(log.pass_count(), 3);
    }

    struct RecognizeNodePass;

    impl IrModulePass for RecognizeNodePass {
        fn name(&self) -> &str {
            "recognize-node"
        }

        fn run(
            &mut self,
            module: &mut Module,
            _ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            fn walk(ops: &mut [Operation]) {
                for op in ops {
                    if op.name == "diagram.node" {
                        op.attrs.insert("seen".to_string(), Attr::bool(true));
                    }
                    for region in &mut op.regions {
                        walk(&mut region.ops);
                    }
                }
            }
            walk(&mut module.ops);
            Ok(())
        }
    }

    fn unknown_module(index: usize) -> (Module, Vec<Operation>) {
        let mut unknown = Vec::new();
        for dialect in ["mermaid", "d2", "plantuml", "textusm", "paperdraw"] {
            let name = format!("{dialect}.unknown{index}");
            let mut op = Operation::new(name)
                .with_attr("payload", Attr::int(index as i64))
                .with_result(100 + index as ValueId, Type::new("custom.value"));
            if index.is_multiple_of(2) {
                op = op.with_region(vec![
                    Operation::new(format!("{dialect}.inner{index}"))
                        .with_operand(100 + index as ValueId, Type::new("custom.value")),
                ]);
            }
            unknown.push(op);
        }
        let mut ops = vec![
            Operation::new("diagram.node")
                .with_attr("id", Attr::str(format!("n{index}")))
                .with_result(index as ValueId, Type::new("diagram.node")),
        ];
        ops.extend(unknown.iter().cloned());
        (Module::new(ops), unknown)
    }

    #[test]
    fn unknown_ops_are_preserved_by_recognizing_passes() {
        let mut manager = IrPassManager::new();
        manager.register_ir(RecognizeNodePass);
        let schedule = Schedule::new().with_pass(Pass::new("recognize-node"));
        for index in 0..32 {
            let (mut module, unknown) = unknown_module(index);
            manager.run(&mut module, &schedule).unwrap();
            assert_eq!(module.ops[0].attrs.get("seen"), Some(&Attr::bool(true)));
            assert_eq!(&module.ops[1..], unknown.as_slice());
            for op in &module.ops[1..] {
                assert!(!op.attrs.contains_key("seen"));
            }
        }
    }

    fn module_with_marker(marker: &str) -> Module {
        Module::new(vec![
            Operation::new("test.root").with_attr("marker", Attr::str(marker)),
        ])
    }

    struct Producer {
        computations: Rc<Cell<u32>>,
    }

    impl IrModulePass for Producer {
        fn name(&self) -> &str {
            "producer"
        }

        fn preserved_analyses(&self) -> &'static [&'static str] {
            &["points"]
        }

        fn run(
            &mut self,
            _module: &mut Module,
            ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            self.computations.set(self.computations.get() + 1);
            ctx.analyses.insert("points", ctx.scope_hash, 42u64);
            Ok(())
        }
    }

    struct Consumer {
        reads: Rc<Cell<u32>>,
        last: Rc<Cell<u64>>,
    }

    impl IrModulePass for Consumer {
        fn name(&self) -> &str {
            "consumer"
        }

        fn required_analyses(&self) -> &'static [&'static str] {
            &["points"]
        }

        fn run(
            &mut self,
            _module: &mut Module,
            ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            let value = *ctx
                .analyses
                .get::<u64>("points")
                .ok_or_else(|| PassError::Failed {
                    pass: "consumer".to_string(),
                    message: "points missing".to_string(),
                })?;
            self.reads.set(self.reads.get() + 1);
            self.last.set(value);
            Ok(())
        }
    }

    struct Mutate {
        name: &'static str,
        preserve: bool,
    }

    impl IrModulePass for Mutate {
        fn name(&self) -> &str {
            self.name
        }

        fn preserved_analyses(&self) -> &'static [&'static str] {
            if self.preserve { &["points"] } else { &[] }
        }

        fn run(
            &mut self,
            module: &mut Module,
            _ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            if let Some(op) = module.ops.first_mut() {
                let next = match op.attrs.get("marker") {
                    Some(Attr::Str(marker)) => format!("{marker}x"),
                    _ => "x".to_string(),
                };
                op.attrs.insert("marker".to_string(), Attr::str(next));
            }
            Ok(())
        }
    }

    #[test]
    fn analyses_are_reused_when_preserved_and_recomputed_when_invalidated() {
        let computed = Rc::new(Cell::new(0));
        let reads = Rc::new(Cell::new(0));
        let last = Rc::new(Cell::new(0));
        let mut manager = IrPassManager::new();
        manager.register_ir(Producer {
            computations: computed.clone(),
        });
        manager.register_ir(Consumer {
            reads: reads.clone(),
            last: last.clone(),
        });
        manager.register_ir(Mutate {
            name: "preserving-mutate",
            preserve: true,
        });
        manager.register_ir(Mutate {
            name: "invalidating-mutate",
            preserve: false,
        });
        let mut module = module_with_marker("m");

        manager
            .run(
                &mut module,
                &Schedule::new()
                    .with_pass(Pass::new("producer"))
                    .with_pass(Pass::new("consumer")),
            )
            .unwrap();
        assert_eq!(computed.get(), 1);
        assert_eq!(reads.get(), 1);
        assert_eq!(last.get(), 42);
        assert!(manager.analyses().contains("points"));

        manager
            .run(
                &mut module,
                &Schedule::new()
                    .with_pass(Pass::new("preserving-mutate"))
                    .with_pass(Pass::new("consumer")),
            )
            .unwrap();
        assert_eq!(reads.get(), 2);
        assert!(manager.analyses().contains("points"));

        manager
            .run(
                &mut module,
                &Schedule::new().with_pass(Pass::new("invalidating-mutate")),
            )
            .unwrap();
        assert!(!manager.analyses().contains("points"));

        let mut recomputed = 0;
        let hash = semantic_hash(&module);
        let value = *manager
            .analyses_mut()
            .get_or_insert_with("points", hash, || {
                recomputed += 1;
                99u64
            });
        assert_eq!(value, 99);
        assert_eq!(recomputed, 1);
        let value = *manager
            .analyses_mut()
            .get_or_insert_with("points", hash, || {
                recomputed += 1;
                0u64
            });
        assert_eq!(value, 99);
        assert_eq!(recomputed, 1);
    }

    #[test]
    fn missing_required_analysis_is_reported() {
        let mut manager = IrPassManager::new();
        manager.register_ir(Consumer {
            reads: Rc::new(Cell::new(0)),
            last: Rc::new(Cell::new(0)),
        });
        let mut module = module_with_marker("m");
        let error = manager
            .run(
                &mut module,
                &Schedule::new().with_pass(Pass::new("consumer")),
            )
            .unwrap_err();
        assert_eq!(
            error,
            PassError::MissingAnalysis {
                pass: "consumer".to_string(),
                analysis: "points".to_string(),
            }
        );
    }

    struct VerifyBoundaryPass;

    impl IrModulePass for VerifyBoundaryPass {
        fn name(&self) -> &str {
            "boundary"
        }

        fn run(
            &mut self,
            module: &mut Module,
            _ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            if let Some(op) = module.ops.first_mut() {
                op.attrs.insert("checked".to_string(), Attr::bool(true));
            }
            Ok(())
        }
    }

    #[test]
    fn verifier_runs_only_at_declared_boundaries() {
        let calls = Rc::new(Cell::new(0));
        let mut manager = IrPassManager::new();
        manager.register_ir(RecognizeNodePass);
        manager.register_ir(VerifyBoundaryPass);
        manager.declare_trust_boundary("boundary");
        let seen = calls.clone();
        manager.set_verifier(Box::new(move |_module| {
            seen.set(seen.get() + 1);
            Ok(())
        }));
        let mut module = module_with_marker("m");
        manager
            .run(
                &mut module,
                &Schedule::new()
                    .with_pass(Pass::new("recognize-node"))
                    .with_pass(Pass::new("boundary")),
            )
            .unwrap();
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn changelog_records_before_and_after_hashes() {
        let mut manager = IrPassManager::new();
        manager.register_ir(RecognizeNodePass);
        let mut module = module_with_marker("m");
        let before = semantic_hash(&module);
        manager
            .run(
                &mut module,
                &Schedule::new().with_pass(Pass::new("recognize-node")),
            )
            .unwrap();
        let after = semantic_hash(&module);
        let node = &manager.change_log().nodes[0];
        assert_eq!(node.before_hash, before);
        assert_eq!(node.after_hash, after);
        assert_eq!(node.kind, TraceKind::Pass);
        assert_eq!(node.anchor, Anchor::Module);
    }

    #[test]
    fn traces_are_deterministic_across_repeated_runs() {
        let schedule = Schedule::new()
            .with_pass(Pass::new("recognize-node"))
            .with_nested(
                Anchor::Module,
                Schedule::new().with_pass(Pass::new("recognize-node")),
            );
        let mut first = IrPassManager::new();
        first.register_ir(RecognizeNodePass);
        let mut second = IrPassManager::new();
        second.register_ir(RecognizeNodePass);
        let mut module_a = unknown_module(1).0;
        let mut module_b = module_a.clone();
        first.run(&mut module_a, &schedule).unwrap();
        second.run(&mut module_b, &schedule).unwrap();
        assert_eq!(module_a, module_b);
        assert_eq!(first.change_log(), second.change_log());
        assert_eq!(first.change_log().nodes[1].kind, TraceKind::Scope);
        assert_eq!(first.change_log().nodes[1].children.len(), 1);
    }

    #[test]
    fn ir_mapping_rewrites_values_and_operation_ids_recursively() {
        let mut module = Module::new(vec![
            Operation::new("lower.old")
                .with_attr("id", Attr::str("old@0"))
                .with_operand(7, Type::new("ir.value"))
                .with_result(8, Type::new("ir.value"))
                .with_region(vec![
                    Operation::new("lower.inner")
                        .with_attr("id", Attr::str("inner@0"))
                        .with_operand(8, Type::new("ir.value"))
                        .with_result(9, Type::new("ir.value")),
                ]),
        ]);
        let mut mapping = IRMapping::new();
        mapping
            .map_value(7, 107)
            .map_value(8, 108)
            .map_value(9, 109)
            .map_operation("old@0", "new@0")
            .map_operation("inner@0", "inner@1");
        mapping.apply(&mut module);
        let op = &module.ops[0];
        assert_eq!(op.attrs.get("id"), Some(&Attr::str("new@0")));
        assert_eq!(op.operands, [107]);
        assert_eq!(op.results[0].0, 108);
        let inner = &op.regions[0].ops[0];
        assert_eq!(inner.attrs.get("id"), Some(&Attr::str("inner@1")));
        assert_eq!(inner.operands, [108]);
        assert_eq!(inner.results[0].0, 109);
        assert_eq!(mapping.resolve_value(999), 999);
        assert_eq!(mapping.resolve_operation("unmapped"), "unmapped");
    }

    struct LayoutShift;

    impl LayoutPass for LayoutShift {
        fn name(&self) -> &str {
            "layout-shift"
        }

        fn run(
            &mut self,
            scope: &mut LayoutScope,
            ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            let dx = ctx.options.get("dx").unwrap_or("0").parse::<f64>().unwrap();
            for x in &mut scope.state.node_x {
                *x += dx;
            }
            scope.state.scratch.insert("shifted".to_string(), 1);
            Ok(())
        }
    }

    #[test]
    fn layout_level_passes_share_the_same_machinery() {
        let mut manager = LayoutPassManager::new();
        manager.register_layout(LayoutShift);
        let problem = LayoutProblem {
            nodes: vec![crate::ProblemNode {
                id: "a".into(),
                width: 10.0,
                height: 10.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        let state = LayoutState::for_problem(&problem);
        let mut state = state;
        state.node_x[0] = 1.0;
        state.node_y[0] = 2.0;
        let mut scope = LayoutScope { problem, state };
        let before = scope.content_hash();
        manager
            .run(
                &mut scope,
                &Schedule::new().with_pass(Pass::new("layout-shift").with_option("dx", "2.5")),
            )
            .unwrap();
        assert_eq!(scope.state.node_x, [3.5]);
        assert_eq!(scope.state.node_y, [2.0]);
        let node = &manager.change_log().nodes[0];
        assert_eq!(node.before_hash, before);
        assert_eq!(node.after_hash, scope.content_hash());
        assert_ne!(node.before_hash, node.after_hash);
    }
    #[test]
    fn component_schedule_expands_per_component_anchor() {
        #[derive(Clone, Default)]
        struct Scope {
            runs: Vec<String>,
        }

        impl ExecutionScope for Scope {
            fn content_hash(&self) -> u64 {
                0
            }

            fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
                match kind {
                    AnchorKind::Component => {
                        vec![Anchor::component("c0"), Anchor::component("c1")]
                    }
                    _ => Vec::new(),
                }
            }

            fn with_anchor(
                &mut self,
                anchor: &Anchor,
                f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
            ) -> Result<bool, PassError> {
                self.runs.push(anchor_name(anchor));
                f(self)?;
                Ok(true)
            }
        }

        fn anchor_name(anchor: &Anchor) -> String {
            match anchor {
                Anchor::Component(id) => id.clone(),
                other => format!("{other:?}"),
            }
        }

        struct Rec(&'static str);

        impl AtomicPass<Scope> for Rec {
            fn name(&self) -> &str {
                self.0
            }

            fn run(
                &mut self,
                scope: &mut Scope,
                _ctx: &mut PassContext<'_>,
            ) -> Result<(), PassError> {
                scope.runs.push(self.0.to_string());
                Ok(())
            }
        }

        let mut manager = PassManager::<Scope>::new();
        manager.register(Rec("layout"));
        manager.register(Rec("pack"));
        let schedule = component_schedule(
            Schedule::new().with_pass(Pass::new("layout")),
            Pass::new("pack"),
        );
        let mut scope = Scope::default();
        manager.run(&mut scope, &schedule).expect("components run");
        assert_eq!(
            scope.runs,
            vec!["c0", "layout", "pack", "c1", "layout", "pack"]
        );
        let scopes = manager
            .change_log()
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, TraceKind::Scope))
            .count();
        assert_eq!(scopes, 2, "one scope per component");
    }
}
