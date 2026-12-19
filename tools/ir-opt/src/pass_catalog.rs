//! Built-in pass catalog.
//!
//! Passes live in one table so `ir-opt` can list, validate and register them
//! without a `match` at every call site.  Adding a pass means adding one
//! `IrPassSpec` / `LayoutPassSpec` entry here.
//!
//! The set is intentionally small: it exists to demonstrate the driver, not
//! to implement layout.  `stats` stores the op counts in the
//! [`drawing_ir::pass::AnalysisManager`] (the pass's ChangeLog node still
//! records the before/after content hashes).

use drawing_ir::model::Module;
use drawing_ir::pass::{IrModulePass, LayoutPass, LayoutScope, PassContext, PassError};

/// Deterministic op counts collected by `stats`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub ops: u64,
    pub operands: u64,
    pub results: u64,
    pub attrs: u64,
    pub regions: u64,
}

impl Stats {
    fn collect(module: &Module) -> Stats {
        let mut stats = Stats::default();
        module.visit(|op| {
            stats.ops += 1;
            stats.operands += op.operands.len() as u64;
            stats.results += op.results.len() as u64;
            stats.attrs += op.attrs.len() as u64;
            stats.regions += op.regions.len() as u64;
        });
        stats
    }
}

/// `noop`: visits nothing, changes nothing.
pub struct Noop;

impl IrModulePass for Noop {
    fn name(&self) -> &str {
        "noop"
    }

    fn run(&mut self, _module: &mut Module, _ctx: &mut PassContext<'_>) -> Result<(), PassError> {
        Ok(())
    }
}

/// `count`: stores the total op count as the `ir.count` analysis.
pub struct Count;

impl IrModulePass for Count {
    fn name(&self) -> &str {
        "count"
    }

    fn run(&mut self, module: &mut Module, ctx: &mut PassContext<'_>) -> Result<(), PassError> {
        let mut ops = 0u64;
        module.visit(|_| ops += 1);
        ctx.analyses.insert("ir.count", ctx.scope_hash, ops);
        Ok(())
    }
}

/// `stats`: stores recursively collected op/operand/result/attr/region counts
/// as the `ir.stats` analysis.
pub struct StatsPass;

impl IrModulePass for StatsPass {
    fn name(&self) -> &str {
        "stats"
    }

    fn run(&mut self, module: &mut Module, ctx: &mut PassContext<'_>) -> Result<(), PassError> {
        let stats = Stats::collect(module);
        ctx.analyses.insert("ir.stats", ctx.scope_hash, stats);
        Ok(())
    }
}

/// `layout-noop`: a layout-scope pass that changes nothing.
pub struct LayoutNoop;

impl LayoutPass for LayoutNoop {
    fn name(&self) -> &str {
        "layout-noop"
    }

    fn run(
        &mut self,
        _scope: &mut LayoutScope,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        Ok(())
    }
}

/// One named layout phase stub.  Phases are layout-level passes (T-070); the
/// driver only needs them to accept `--run-pass <phase>`.
pub struct LayoutPhase {
    name: &'static str,
}

impl LayoutPass for LayoutPhase {
    fn name(&self) -> &str {
        self.name
    }

    fn run(
        &mut self,
        scope: &mut LayoutScope,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let entry = scope
            .state
            .scratch
            .entry(self.name.to_string())
            .or_insert(0);
        *entry += 1;
        Ok(())
    }
}

type IrFactory = fn() -> Box<dyn IrModulePass>;
type LayoutFactory = fn() -> Box<dyn LayoutPass>;

/// One IR-module pass registration entry.
pub struct IrPassSpec {
    pub name: &'static str,
    pub summary: &'static str,
    pub make: IrFactory,
}

/// One layout-level pass registration entry.
pub struct LayoutPassSpec {
    pub name: &'static str,
    pub summary: &'static str,
    pub make: LayoutFactory,
}

pub static IR_PASSES: &[IrPassSpec] = &[
    IrPassSpec {
        name: "count",
        summary: "store the op count as the ir.count analysis",
        make: || Box::new(Count),
    },
    IrPassSpec {
        name: "noop",
        summary: "change nothing",
        make: || Box::new(Noop),
    },
    IrPassSpec {
        name: "stats",
        summary: "store op/operand/result/attr/region counts as ir.stats",
        make: || Box::new(StatsPass),
    },
];

pub static LAYOUT_PASSES: &[LayoutPassSpec] = &[
    LayoutPassSpec {
        name: "layout-noop",
        summary: "layout-level no-op",
        make: || Box::new(LayoutNoop),
    },
    LayoutPassSpec {
        name: "order",
        summary: "layout phase stub",
        make: || Box::new(LayoutPhase { name: "order" }),
    },
    LayoutPassSpec {
        name: "position",
        summary: "layout phase stub",
        make: || Box::new(LayoutPhase { name: "position" }),
    },
    LayoutPassSpec {
        name: "prepare",
        summary: "layout phase stub",
        make: || Box::new(LayoutPhase { name: "prepare" }),
    },
    LayoutPassSpec {
        name: "publish",
        summary: "layout phase stub",
        make: || Box::new(LayoutPhase { name: "publish" }),
    },
    LayoutPassSpec {
        name: "rank",
        summary: "layout phase stub",
        make: || Box::new(LayoutPhase { name: "rank" }),
    },
    LayoutPassSpec {
        name: "route",
        summary: "layout phase stub",
        make: || Box::new(LayoutPhase { name: "route" }),
    },
];

pub fn is_ir_pass(name: &str) -> bool {
    IR_PASSES.iter().any(|spec| spec.name == name)
}

pub fn is_layout_pass(name: &str) -> bool {
    LAYOUT_PASSES.iter().any(|spec| spec.name == name)
}

/// Deterministic name list used by error messages and `--help`.
pub fn ir_pass_names() -> Vec<&'static str> {
    IR_PASSES.iter().map(|spec| spec.name).collect()
}

pub fn layout_pass_names() -> Vec<&'static str> {
    LAYOUT_PASSES.iter().map(|spec| spec.name).collect()
}

/// Error text for an unknown pass, including the available names.
pub fn unknown_pass_message(name: &str) -> String {
    format!(
        "unknown pass '{name}'; available IR passes: {}; layout passes: {}",
        ir_pass_names().join(", "),
        layout_pass_names().join(", ")
    )
}

/// Adapter that lets a boxed IR pass be registered through the typed
/// convenience API.
struct DynIr(Box<dyn IrModulePass>);

impl IrModulePass for DynIr {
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

struct DynLayout(Box<dyn LayoutPass>);

impl LayoutPass for DynLayout {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn required_analyses(&self) -> &'static [&'static str] {
        self.0.required_analyses()
    }

    fn preserved_analyses(&self) -> &'static [&'static str] {
        self.0.preserved_analyses()
    }

    fn run(&mut self, scope: &mut LayoutScope, ctx: &mut PassContext<'_>) -> Result<(), PassError> {
        self.0.run(scope, ctx)
    }
}

/// Register every built-in IR pass in the manager.
pub fn register_ir_passes(manager: &mut drawing_ir::pass::IrPassManager) {
    for spec in IR_PASSES {
        manager.register_ir(DynIr((spec.make)()));
    }
}

/// Register every built-in layout pass in the manager.
pub fn register_layout_passes(manager: &mut drawing_ir::pass::LayoutPassManager) {
    for spec in LAYOUT_PASSES {
        manager.register_layout(DynLayout((spec.make)()));
    }
}
