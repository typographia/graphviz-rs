//! Neato-family layout-level schedule (T-065).
//!
//! `layout(neato)` is split into four phase passes with the same
//! `Graph`/`LayoutCtx` scope as the atomic driver:
//!
//! ```text
//! neato.prepare   option/model/pack resolution, node + edge tables
//! neato.layout    placement + overlap adjustment + geometry routing
//! neato.postproc  graph/cluster/edge label postprocessing
//! neato.publish   write the finished rows back to `Graph::layout`
//! ```
//!
//! The atomic `neato_layout` path stays available and byte-equivalent; the
//! phase bodies are the same helpers used by both entries.  Engines that run
//! on the neato scaffold (dagre, ELK layered, TALA, grid, sequence, sequence2,
//! near) reuse the same four passes through [`run_schedule_with`].

use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::neato::engine::{
    NeatoLayoutData, NeatoPostState, ProcessStreams, neato_layout_core, neato_postprocess_phase,
    neato_prepare, neato_publish,
};
use crate::layout::neato::state;
use crate::layout::schedule::{ScopeHasher, module_anchor_children, with_module_anchor};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::pass::{
    Anchor, AnchorKind, ExecutionScope, LayoutPass, PassContext, PassError, PassManager, Schedule,
};

pub fn neato_layout_schedule() -> Schedule {
    drawing_ir::pass::algorithm_layout_schedule("neato")
        .expect("neato layout schedule is declared in algorithms.td")
}

pub(crate) fn neato_pack_component_schedule() -> Schedule {
    Schedule::new().with_nested(
        Anchor::component("components"),
        Schedule::new().with_pass(drawing_ir::pass::Pass::new("neato.pack.component")),
    )
}

struct NeatoScheduleScope<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    streams: ProcessStreams,
    forced_mode: Option<i32>,
    overlap_default: Option<&'static str>,
    force_notranslate: bool,
    data: Option<NeatoLayoutData>,
    post: Option<NeatoPostState>,
    failure: Option<LayoutFailure>,
}

fn scope_hash(scope: &NeatoScheduleScope<'_>) -> u64 {
    let mut hash = ScopeHasher::new(b"neato-layout");
    hash.u64(scope.graph.iter_nodes().count() as u64);
    hash.u64(scope.graph.edges.len() as u64);
    if let Some(data) = &scope.data {
        hash.u64(data.outcomes.len() as u64);
        for &(x, y) in &data.coords {
            hash.u64(x.to_bits());
            hash.u64(y.to_bits());
        }
    }
    hash.bool(scope.post.is_some());
    hash.finish()
}

impl ExecutionScope for NeatoScheduleScope<'_> {
    fn content_hash(&self) -> u64 {
        scope_hash(self)
    }

    fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
        module_anchor_children(kind)
    }

    fn with_anchor(
        &mut self,
        anchor: &Anchor,
        f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
    ) -> Result<bool, PassError> {
        with_module_anchor(self, anchor, f)
    }
}

fn record_failure(
    scope: &mut NeatoScheduleScope<'_>,
    pass: &str,
    failure: LayoutFailure,
) -> Result<(), PassError> {
    crate::layout::schedule::record_failure(&mut scope.failure, pass, failure)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Prepare,
    Layout,
    Postproc,
    Publish,
}

impl Phase {
    fn suffix(self) -> &'static str {
        match self {
            Phase::Prepare => "prepare",
            Phase::Layout => "layout",
            Phase::Postproc => "postproc",
            Phase::Publish => "publish",
        }
    }
}

struct NamedPhasePass {
    name: String,
    phase: Phase,
}

impl LayoutPass<NeatoScheduleScope<'_>> for NamedPhasePass {
    fn name(&self) -> &str {
        &self.name
    }

    fn run(
        &mut self,
        scope: &mut NeatoScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let pass_name = self.name.clone();
        match self.phase {
            Phase::Prepare => {
                let result = {
                    let NeatoScheduleScope {
                        graph,
                        ctx,
                        streams,
                        forced_mode,
                        overlap_default,
                        force_notranslate,
                        ..
                    } = scope;
                    neato_prepare(
                        graph,
                        ctx,
                        streams,
                        *forced_mode,
                        *overlap_default,
                        *force_notranslate,
                    )
                };
                match result {
                    Ok(data) => {
                        scope.data = Some(data);
                        Ok(())
                    }
                    Err(failure) => record_failure(scope, &pass_name, failure),
                }
            }
            Phase::Layout => {
                let result = {
                    let NeatoScheduleScope {
                        graph,
                        ctx,
                        streams,
                        data,
                        ..
                    } = scope;
                    let Some(data) = data.as_mut() else {
                        return Err(PassError::Failed {
                            pass: pass_name.clone(),
                            message: "neato.prepare did not run".to_string(),
                        });
                    };
                    neato_layout_core(graph, ctx, streams, data)
                };
                if let Err(failure) = result {
                    return record_failure(scope, &pass_name, failure);
                }
                Ok(())
            }
            Phase::Postproc => {
                let result = {
                    let NeatoScheduleScope {
                        graph, ctx, data, ..
                    } = scope;
                    let Some(data) = data.as_ref() else {
                        return Err(PassError::Failed {
                            pass: pass_name.clone(),
                            message: "neato.prepare did not run".to_string(),
                        });
                    };
                    neato_postprocess_phase(graph, ctx, data)
                };
                match result {
                    Ok(post) => {
                        scope.post = Some(post);
                        Ok(())
                    }
                    Err(failure) => record_failure(scope, &pass_name, failure),
                }
            }
            Phase::Publish => {
                let Some(data) = scope.data.as_ref() else {
                    return Err(PassError::Failed {
                        pass: pass_name,
                        message: "neato.prepare did not run".to_string(),
                    });
                };
                let Some(post) = scope.post.as_ref() else {
                    return Err(PassError::Failed {
                        pass: pass_name,
                        message: "neato.postproc did not run".to_string(),
                    });
                };
                neato_publish(scope.graph, data, post);
                Ok(())
            }
        }
    }
}

fn register_phase_passes<'a>(manager: &mut PassManager<NeatoScheduleScope<'a>>, prefix: &str) {
    for phase in [
        Phase::Prepare,
        Phase::Layout,
        Phase::Postproc,
        Phase::Publish,
    ] {
        manager.register_layout(NamedPhasePass {
            name: format!("{prefix}.{}", phase.suffix()),
            phase,
        });
    }
}

fn run_schedule_with(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    schedule: &Schedule,
    prefix: &str,
    forced_mode: Option<i32>,
    overlap_default: Option<&'static str>,
    force_notranslate: bool,
) -> Result<(), LayoutFailure> {
    let streams = ProcessStreams::take();
    let mut manager: PassManager<NeatoScheduleScope<'_>> = PassManager::new();
    register_phase_passes(&mut manager, prefix);
    let mut scope = NeatoScheduleScope {
        graph: g,
        ctx,
        streams,
        forced_mode,
        overlap_default,
        force_notranslate,
        data: None,
        post: None,
        failure: None,
    };
    let result = manager.run(&mut scope, schedule);
    scope.streams.store();
    if let Some(failure) = scope.failure.take() {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/neato/schedule",
    })
}

pub fn neato_layout_via_schedule(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let schedule = neato_layout_schedule();
    run_schedule_with(g, ctx, &schedule, "neato", None, None, false)
}

fn overlap_default_from_attr(g: &Graph) -> Option<&'static str> {
    match g.attr(&[], AttrCat::Graph, "overlap") {
        Some(_) => None,
        None => Some("true"),
    }
}

#[cfg(feature = "layout-dagre")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn dagre_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule("dagre")
        .expect("dagre layout schedule is declared in algorithms.td");
    let r = run_schedule_with(
        g,
        ctx,
        &schedule,
        "dagre",
        Some(state::MODE_DAGRE),
        Some("true"),
        true,
    );
    if let Err(err) = r {
        let _ = ctx.take_pending_edge_labels();
        return Err(err);
    }
    crate::layout::neato::engine::dagre_post_fixups(g, ctx);
    Ok(())
}

#[cfg(feature = "layout-elk-layered")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_layered_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule("elk.layered")
        .expect("elk.layered layout schedule is declared in algorithms.td");
    let ends: Vec<(String, String)> = g
        .edges
        .iter()
        .enumerate()
        .map(|(ei, _)| {
            (
                g.edge_attr(&[], ei, "tailport").unwrap_or("").to_string(),
                g.edge_attr(&[], ei, "headport").unwrap_or("").to_string(),
            )
        })
        .collect();
    for ei in 0..g.edges.len() {
        g.set_edge_attr(&[], ei, "tailport", "");
        g.set_edge_attr(&[], ei, "headport", "");
    }
    let saved_port_ends = ctx.port_ends.replace(ends.clone());
    let r = run_schedule_with(
        g,
        ctx,
        &schedule,
        "elk_layered",
        Some(state::MODE_ELK_LAYERED),
        Some("true"),
        false,
    );
    ctx.port_ends = saved_port_ends;
    for (ei, (t, h)) in ends.into_iter().enumerate() {
        g.set_edge_attr(&[], ei, "tailport", &t);
        g.set_edge_attr(&[], ei, "headport", &h);
    }
    r
}

#[cfg(feature = "layout-tala")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn tala_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule("tala")
        .expect("tala layout schedule is declared in algorithms.td");
    crate::layout::neato::tala::prepare_tala_shapes(g);
    let tween = crate::layout::neato::tala::tween_request(g)?;
    let prev = match tween {
        Some(_) => Some(crate::layout::neato::tala::capture_previous_geometry(g)?),
        None => None,
    };
    let no_translate = crate::layout::neato::tala::continuity_notranslate(g);
    run_schedule_with(
        g,
        ctx,
        &schedule,
        "tala",
        Some(state::MODE_TALA),
        Some("true"),
        no_translate,
    )?;
    if let (Some(req), Some(prev)) = (tween, prev.as_ref()) {
        crate::layout::neato::tala::apply_saved_tween(g, prev, req)?;
    }
    crate::layout::neato::tala::publish_tala_geometry(g);
    Ok(())
}

#[cfg(feature = "layout-structured")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn grid_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule("grid")
        .expect("grid layout schedule is declared in algorithms.td");
    let overlap_default = overlap_default_from_attr(g);
    run_schedule_with(
        g,
        ctx,
        &schedule,
        "grid",
        Some(state::MODE_GRID),
        overlap_default,
        false,
    )
}

#[cfg(feature = "layout-structured")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn sequence_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule("sequence")
        .expect("sequence layout schedule is declared in algorithms.td");
    let overlap_default = overlap_default_from_attr(g);
    run_schedule_with(
        g,
        ctx,
        &schedule,
        "sequence",
        Some(state::MODE_SEQUENCE),
        overlap_default,
        false,
    )
}

#[cfg(feature = "layout-sequence2")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn sequence2_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule("sequence2")
        .expect("sequence2 layout schedule is declared in algorithms.td");
    let overlap_default = overlap_default_from_attr(g);
    run_schedule_with(
        g,
        ctx,
        &schedule,
        "sequence2",
        Some(state::MODE_SEQUENCE2),
        overlap_default,
        false,
    )
}

#[cfg(feature = "layout-near")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn near_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule("near")
        .expect("near layout schedule is declared in algorithms.td");
    run_schedule_with(
        g,
        ctx,
        &schedule,
        "near",
        Some(state::MODE_NEAR),
        Some("true"),
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neato_schedule_lists_the_phase_passes_in_order() {
        let schedule = neato_layout_schedule();
        let names: Vec<String> = schedule
            .entries
            .iter()
            .map(|entry| match entry {
                drawing_ir::pass::Entry::Pass(pass) => pass.name.clone(),
                drawing_ir::pass::Entry::Nested { .. } => "<nested>".to_string(),
            })
            .collect();
        assert_eq!(
            names,
            [
                "neato.prepare",
                "neato.layout",
                "neato.postproc",
                "neato.publish"
            ]
        );
    }

    fn parse(source: &str) -> Graph {
        let mut g = crate::cgraph::parser::parse_dot(source).expect("parse dot");
        g.layout.charset = crate::common::shape::html::find_charset(&g);
        g
    }

    fn ctx_for(g: &Graph) -> LayoutCtx {
        let mut ctx = LayoutCtx::default();
        ctx.concentrate = crate::common::map_bool(
            g.attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
                .unwrap_or_default(),
        );
        ctx
    }

    fn fixtures() -> Vec<(&'static str, &'static str)> {
        vec![
            (
                "chain",
                r#"digraph G { start=1; overlap=true; a -> b -> c; }"#,
            ),
            (
                "diamond",
                r#"digraph G { start=1; overlap=true; a -> b; a -> c; b -> d; c -> d; }"#,
            ),
            (
                "labels",
                r#"digraph G { start=1; overlap=true; a -> b [label="edge"]; b -> c [taillabel="t", headlabel="h"]; }"#,
            ),
            (
                "cycles",
                r#"digraph G { start=1; overlap=true; a -> b; b -> a; c -> c; }"#,
            ),
            (
                "disconnected",
                r#"digraph G { start=1; overlap=true; a -> b; c -> d; e; }"#,
            ),
        ]
    }

    #[test]
    fn neato_schedule_matches_atomic_layout() {
        for (name, source) in fixtures() {
            let mut atomic_g = parse(source);
            let mut atomic_ctx = ctx_for(&atomic_g);
            crate::layout::neato::engine::neato_layout(&mut atomic_g, &mut atomic_ctx)
                .unwrap_or_else(|e| panic!("{name}: atomic neato failed: {e:?}"));
            let mut sched_g = parse(source);
            let mut sched_ctx = ctx_for(&sched_g);
            neato_layout_via_schedule(&mut sched_g, &mut sched_ctx)
                .unwrap_or_else(|e| panic!("{name}: scheduled neato failed: {e:?}"));
            assert_eq!(
                atomic_g.layout, sched_g.layout,
                "{name}: neato layout rows differ between atomic and scheduled paths"
            );
        }
    }

    #[test]
    fn phase_names_match_registered_passes() {
        let mut manager: PassManager<NeatoScheduleScope<'_>> = PassManager::new();
        register_phase_passes(&mut manager, "neato");
        for entry in neato_layout_schedule().entries {
            if let drawing_ir::pass::Entry::Pass(pass) = entry {
                assert!(manager.has_pass(&pass.name), "missing {}", pass.name);
            }
        }
    }

    fn family_fixtures() -> Vec<(&'static str, &'static str)> {
        vec![
            ("chain", r#"digraph G { a -> b -> c; }"#),
            (
                "diamond",
                r#"digraph G { a -> b; a -> c; b -> d; c -> d; }"#,
            ),
            (
                "labels",
                r#"digraph G { a -> b [label="edge"]; b -> c; }"#,
            ),
            (
                "cluster",
                r#"digraph G { subgraph cluster_a { label="A"; a -> b; } c -> a; }"#,
            ),
        ]
    }

    fn grid_fixtures() -> Vec<(&'static str, &'static str)> {
        vec![
            (
                "rows",
                r#"digraph G { "grid-rows"=2; a; b; c; d; a -> b; }"#,
            ),
            (
                "columns",
                r#"digraph G { "grid-columns"=2; a; b; c; d; a -> b; c -> d; }"#,
            ),
        ]
    }

    macro_rules! family_equivalence_test {
        ($test:ident, $feature:literal, $fixtures:expr, $atomic:path, $scheduled:path) => {
            #[cfg(feature = $feature)]
            #[test]
            fn $test() {
                for (name, source) in $fixtures {
                    let mut atomic_g = parse(source);
                    let mut atomic_ctx = ctx_for(&atomic_g);
                    $atomic(&mut atomic_g, &mut atomic_ctx)
                        .unwrap_or_else(|e| panic!("{name}: atomic failed: {e:?}"));

                    let mut sched_g = parse(source);
                    let mut sched_ctx = ctx_for(&sched_g);
                    $scheduled(&mut sched_g, &mut sched_ctx)
                        .unwrap_or_else(|e| panic!("{name}: scheduled failed: {e:?}"));

                    assert_eq!(
                        atomic_g.layout, sched_g.layout,
                        "{name}: layout rows differ between atomic and scheduled paths"
                    );
                }
            }
        };
    }

    family_equivalence_test!(
        dagre_schedule_matches_atomic_layout,
        "layout-dagre",
        family_fixtures(),
        crate::layout::neato::engine::dagre_layout,
        dagre_layout_via_schedule
    );
    family_equivalence_test!(
        elk_layered_schedule_matches_atomic_layout,
        "layout-elk-layered",
        family_fixtures(),
        crate::layout::neato::engine::elk_layered_layout,
        elk_layered_layout_via_schedule
    );
    family_equivalence_test!(
        tala_schedule_matches_atomic_layout,
        "layout-tala",
        family_fixtures(),
        crate::layout::neato::engine::tala_layout,
        tala_layout_via_schedule
    );
    family_equivalence_test!(
        grid_schedule_matches_atomic_layout,
        "layout-structured",
        grid_fixtures(),
        crate::layout::neato::engine::grid_layout,
        grid_layout_via_schedule
    );
    family_equivalence_test!(
        sequence_schedule_matches_atomic_layout,
        "layout-structured",
        family_fixtures(),
        crate::layout::neato::engine::sequence_layout,
        sequence_layout_via_schedule
    );
    family_equivalence_test!(
        sequence2_schedule_matches_atomic_layout,
        "layout-sequence2",
        family_fixtures(),
        crate::layout::neato::engine::sequence2_layout,
        sequence2_layout_via_schedule
    );
    family_equivalence_test!(
        near_schedule_matches_atomic_layout,
        "layout-near",
        family_fixtures(),
        crate::layout::neato::engine::near_layout,
        near_layout_via_schedule
    );
}
