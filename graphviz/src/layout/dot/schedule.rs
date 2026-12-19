//! DOT layout-level sub-schedule (T-074a).
//!
//! `layout(dot)` has two equivalent entry points:
//!
//! * [`dotinit::dot_layout_entry`] — the atomic algorithm, unchanged and still
//!   the default path;
//! * [`dot_layout_entry_via_schedule`] — executes the same phase functions as
//!   ordered, data-driven [`LayoutPass`] entries.
//!
//! The phase sequence is the one the driver in `dotinit.rs` really calls:
//!
//! ```text
//! dot.prepare   init subgraphs, edge type, aspect, node/edge tables
//! dot.rank      rank::dot_rank  (cycle breaking lives *inside* this phase)
//! dot.order     mincross
//! dot.position  position
//! dot.route     sameports + splines (+ compound), or a `phase=N` cutoff
//! dot.postproc  dotneato_postprocess
//! dot.publish   attach layout rows
//! ```
//!
//! `acyclic` is not a standalone driver call in this port: `dot1_rank`
//! interleaves cycle breaking with the rank-set/network-simplex state that is
//! local to `dot_rank`.  The schedule therefore records it on the rank entry
//! (`includes=acyclic`) instead of inventing a separate no-op phase.  Splitting
//! it out honestly is T-060/T-065 work.
//!
//! Inputs that take `do_dot`'s component-packing branch (or a graph with no
//! nodes) fall back to the atomic entry: per-component scheduling is the
//! anchored sub-schedule of T-074(c), not part of the flat `layout(dot)` phase
//! list.  The fallback keeps the entry point total without changing output.

use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::dot::dotinit::{self, CL_OFFSET};
use crate::layout::dot::state::{self, DOT_ROOT, DotState, EDGETYPE_SPLINE, NEW_RANK};
use crate::layout::dot::{
    aspect, compound, dotsplines, mincross, position, postproc, rank, sameport,
};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::pass::{
    Anchor, AnchorKind, Entry, ExecutionScope, LayoutPass, Pass, PassContext, PassError,
    PassManager, Schedule,
};

/// The complete layout-level phase schedule for `layout(dot)`.
///
/// This is data: the executor looks each name up in its pass registry, so the
/// driver never hard-codes the call order.
pub fn dot_layout_schedule() -> Schedule {
    Schedule {
        entries: vec![
            Entry::Pass(Pass::new("dot.prepare")),
            Entry::Pass(Pass::new("dot.rank").with_option("includes", "acyclic")),
            Entry::Pass(Pass::new("dot.order").with_option("algorithm", "mincross")),
            Entry::Pass(Pass::new("dot.position")),
            Entry::Pass(Pass::new("dot.route").with_option("router", "splines")),
            Entry::Pass(Pass::new("dot.postproc")),
            Entry::Pass(Pass::new("dot.publish")),
        ],
    }
}

/// Run the DOT layout entry through the data-driven phase schedule.
///
/// Callers must prepare `ctx` exactly as they would for
/// [`dotinit::dot_layout_entry`] (`charset`, `concentrate`, …).  The output is
/// byte-identical to the atomic entry for every input on which the phase
/// schedule is executed; packing/no-node inputs delegate to the atomic entry.
pub fn dot_layout_entry_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    if !schedule_applicable(g) {
        return dotinit::dot_layout_entry(g, ctx);
    }
    run_dot_layout_schedule(g, ctx, &[])
}

fn schedule_applicable(g: &Graph) -> bool {
    if state::agnnodes(g) == 0 {
        return false;
    }
    let pack = dotinit::get_pack(g, -1, CL_OFFSET);
    let mode_undef = dotinit::pack_mode_undef(g);
    if mode_undef && pack < 0 {
        return true;
    }
    if crate::render::plain::ratio_kind(g).is_some() {
        return true;
    }
    let mut warn = |_message: String| {};
    crate::layout::support::ccomps::cccomps(g, &mut warn).len() <= 1
}

fn run_dot_layout_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    path: &[usize],
) -> Result<(), LayoutFailure> {
    let maxphase = state::late_int_graph_at(g, path, "phase", -1, 1) as i32;
    let mut st = DotState::new();
    let mut manager: PassManager<DotScheduleScope<'_>> = PassManager::new();
    manager.register_layout(PreparePass);
    manager.register_layout(RankPass);
    manager.register_layout(OrderPass);
    manager.register_layout(PositionPass);
    manager.register_layout(RoutePass);
    manager.register_layout(PostprocPass);
    manager.register_layout(PublishPass);

    let mut scope = DotScheduleScope {
        graph: g,
        ctx,
        state: &mut st,
        path,
        maxphase,
        failure: None,
    };
    let result = manager.run(&mut scope, &dot_layout_schedule());
    if let Some(failure) = scope.failure.take() {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/dot/schedule",
    })
}

/// The layout working set one phase operates on: the complete graph, layout
/// context and DOT state.  It is the layout-level scope analogue of the
/// `LayoutProblem`/`LayoutState` pair used by `drawing_ir::pass`.
struct DotScheduleScope<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    state: &'a mut DotState,
    path: &'a [usize],
    maxphase: i32,
    failure: Option<LayoutFailure>,
}

impl ExecutionScope for DotScheduleScope<'_> {
    fn content_hash(&self) -> u64 {
        layout_state_hash(self.state)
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

fn record_failure(
    scope: &mut DotScheduleScope<'_>,
    pass: &str,
    failure: LayoutFailure,
) -> Result<(), PassError> {
    let message = format!("{failure:?}");
    scope.failure = Some(failure);
    Err(PassError::Failed {
        pass: pass.to_string(),
        message,
    })
}

struct PreparePass;

impl LayoutPass<DotScheduleScope<'_>> for PreparePass {
    fn name(&self) -> &str {
        "dot.prepare"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let DotScheduleScope {
            graph,
            ctx,
            state: st,
            path,
            ..
        } = scope;
        dotinit::dot_init_subg_at(graph, st, ctx, path);
        dotinit::set_edge_type(ctx, graph, st, EDGETYPE_SPLINE);
        aspect::set_aspect(ctx, graph);
        dotinit::dot_init_node_edge_at(graph, st, &mut ctx.diagnostics, path);
        Ok(())
    }
}

struct RankPass;

impl LayoutPass<DotScheduleScope<'_>> for RankPass {
    fn name(&self) -> &str {
        "dot.rank"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        if let Err(failure) = rank::dot_rank(scope.ctx, scope.graph, scope.state) {
            return record_failure(scope, "dot.rank", failure);
        }
        Ok(())
    }
}

struct OrderPass;

impl LayoutPass<DotScheduleScope<'_>> for OrderPass {
    fn name(&self) -> &str {
        "dot.order"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        if scope.maxphase == 1 {
            return Ok(());
        }
        if let Err(failure) = mincross::dot_mincross(scope.ctx, scope.graph, scope.state) {
            return record_failure(scope, "dot.order", failure);
        }
        Ok(())
    }
}

struct PositionPass;

impl LayoutPass<DotScheduleScope<'_>> for PositionPass {
    fn name(&self) -> &str {
        "dot.position"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        if matches!(scope.maxphase, 1 | 2) {
            return Ok(());
        }
        match position::dot_position(scope.ctx, scope.graph, scope.state) {
            Ok(0) => Ok(()),
            Ok(_) => record_failure(
                scope,
                "dot.position",
                LayoutFailure::Aborted {
                    message: std::borrow::Cow::Borrowed("dot_position failed\n"),
                    anchor: "dotinit.c:323",
                },
            ),
            Err(failure) => record_failure(scope, "dot.position", failure),
        }
    }
}

struct RoutePass;

impl LayoutPass<DotScheduleScope<'_>> for RoutePass {
    fn name(&self) -> &str {
        "dot.route"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        match scope.maxphase {
            1 => {
                dotinit::attach_phase_attrs(scope.graph, scope.state, scope.path, 1);
                return Ok(());
            }
            2 | 3 => {
                dotinit::attach_phase_attrs(scope.graph, scope.state, scope.path, 2);
                return Ok(());
            }
            _ => {}
        }
        if (scope.state.graph(DOT_ROOT).flags & NEW_RANK) != 0
            && let Err(failure) = dotinit::remove_fill(scope.graph, scope.state)
        {
            return record_failure(scope, "dot.route", failure);
        }
        if let Err(failure) = sameport::dot_sameports(scope.ctx, scope.graph, scope.state, DOT_ROOT)
        {
            return record_failure(scope, "dot.route", failure);
        }
        match dotsplines::dot_splines(scope.ctx, scope.graph, scope.state, DOT_ROOT) {
            Ok(0) => {}
            Ok(_) => debug_assert_eq!(
                0, 1,
                "dotsplines.c:335 — nonzero dot_splines rc (ortho/aux-graph abort paths)"
            ),
            Err(failure) => return record_failure(scope, "dot.route", failure),
        }
        if crate::layout::mapbool(
            scope
                .graph
                .attr(&[], AttrCat::Graph, "compound")
                .unwrap_or(""),
        ) && let Err(failure) = compound::dot_compound_edges(scope.ctx, scope.graph, scope.state)
        {
            return record_failure(scope, "dot.route", failure);
        }
        Ok(())
    }
}

struct PostprocPass;

impl LayoutPass<DotScheduleScope<'_>> for PostprocPass {
    fn name(&self) -> &str {
        "dot.postproc"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        if let Err(failure) = postproc::dotneato_postprocess(scope.ctx, scope.graph, scope.state) {
            return record_failure(scope, "dot.postproc", failure);
        }
        Ok(())
    }
}

struct PublishPass;

impl LayoutPass<DotScheduleScope<'_>> for PublishPass {
    fn name(&self) -> &str {
        "dot.publish"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        if let Err(failure) = dotinit::attach_layout_rows(scope.graph, scope.state) {
            return record_failure(scope, "dot.publish", failure);
        }
        Ok(())
    }
}

/// Documented deterministic FNV-1a hash over the DOT working state.
///
/// It exists for analysis invalidation and provenance only; it never feeds the
/// rendered output.
fn layout_state_hash(st: &DotState) -> u64 {
    const OFFSET: u64 = 0xcbf29ce484222325;
    let mut hash = OFFSET;
    fn write(hash: &mut u64, bytes: &[u8]) {
        const PRIME: u64 = 0x100000001b3;
        for &byte in bytes {
            *hash ^= u64::from(byte);
            *hash = hash.wrapping_mul(PRIME);
        }
    }
    write(&mut hash, b"dot-layout");
    write(&mut hash, &(st.n_real_nodes as u64).to_le_bytes());
    write(&mut hash, &(st.n_real_edges as u64).to_le_bytes());
    write(&mut hash, &(st.graphs.len() as u64).to_le_bytes());
    for node in &st.node {
        write(&mut hash, &node.rank.to_le_bytes());
        write(&mut hash, &node.order.to_le_bytes());
        write(&mut hash, &node.coord.0.to_bits().to_le_bytes());
        write(&mut hash, &node.coord.1.to_bits().to_le_bytes());
    }
    for edge in &st.edge {
        write(&mut hash, &(edge.tail as u64).to_le_bytes());
        write(&mut hash, &(edge.head as u64).to_le_bytes());
        write(&mut hash, &edge.weight.to_le_bytes());
        write(&mut hash, &edge.minlen.to_le_bytes());
        if let Some(splines) = &edge.spl {
            write(&mut hash, &(splines.list.len() as u64).to_le_bytes());
            for bezier in &splines.list {
                write(&mut hash, &(bezier.list.len() as u64).to_le_bytes());
                for point in &bezier.list {
                    write(&mut hash, &point.0.to_bits().to_le_bytes());
                    write(&mut hash, &point.1.to_bits().to_le_bytes());
                }
            }
        }
    }
    for graph in &st.graphs {
        write(&mut hash, &(graph.minrank as u64).to_le_bytes());
        write(&mut hash, &(graph.maxrank as u64).to_le_bytes());
        write(&mut hash, &graph.bb.0.0.to_bits().to_le_bytes());
        write(&mut hash, &graph.bb.0.1.to_bits().to_le_bytes());
        write(&mut hash, &graph.bb.1.0.to_bits().to_le_bytes());
        write(&mut hash, &graph.bb.1.1.to_bits().to_le_bytes());
    }
    hash
}
