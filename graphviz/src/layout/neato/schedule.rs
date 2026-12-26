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
#[allow(unused_imports, reason = "used by opt-in layout engine schedule gates")]
use crate::layout::neato::state;
use crate::layout::schedule::{ScopeHasher, module_anchor_children, with_module_anchor};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::layout_bridge::LayoutEngineOptions;
use drawing_ir::layout_problem::{LayoutProblem, LayoutState};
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
        Schedule::new()
            .with_pass(drawing_ir::pass::Pass::new("neato.pack.component.layout"))
            .with_pass(drawing_ir::pass::Pass::new("neato.pack.component.geometry")),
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
    problem: Option<&'a LayoutProblem>,
    layout_state: Option<&'a mut LayoutState>,
    edge_slots: &'a [Option<usize>],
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
                if scope.problem.is_some() && scope.layout_state.is_some() {
                    let result = {
                        let NeatoScheduleScope {
                            graph,
                            ctx,
                            data,
                            post,
                            problem,
                            layout_state,
                            edge_slots,
                            ..
                        } = scope;
                        let Some(data) = data.as_mut() else {
                            return Err(PassError::Failed {
                                pass: pass_name,
                                message: "neato.prepare did not run".to_string(),
                            });
                        };
                        let Some(post) = post.as_ref() else {
                            return Err(PassError::Failed {
                                pass: pass_name,
                                message: "neato.postproc did not run".to_string(),
                            });
                        };
                        crate::layout::neato::engine::restore_scaffold_hooks(graph, ctx, data);
                        let state = crate::layout::adapter::neato_post_to_layout_state(
                            problem.expect("checked"),
                            &data.router_tables,
                            post,
                            edge_slots,
                        );
                        *layout_state.as_deref_mut().expect("checked") = state;
                        Ok::<(), LayoutFailure>(())
                    };
                    return match result {
                        Ok(()) => Ok(()),
                        Err(failure) => record_failure(scope, &pass_name, failure),
                    };
                }
                let result = {
                    let NeatoScheduleScope {
                        graph,
                        ctx,
                        data,
                        post,
                        ..
                    } = scope;
                    let Some(data) = data.as_mut() else {
                        return Err(PassError::Failed {
                            pass: pass_name,
                            message: "neato.prepare did not run".to_string(),
                        });
                    };
                    let Some(post) = post.as_ref() else {
                        return Err(PassError::Failed {
                            pass: pass_name,
                            message: "neato.postproc did not run".to_string(),
                        });
                    };
                    neato_publish(graph, ctx, data, post)
                };
                match result {
                    Ok(()) => Ok(()),
                    Err(failure) => record_failure(scope, &pass_name, failure),
                }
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
    run_schedule_with_state(
        g,
        ctx,
        schedule,
        prefix,
        forced_mode,
        overlap_default,
        force_notranslate,
        None,
        None,
        &[],
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "shared schedule driver accepts optional LayoutProblem/LayoutState publication"
)]
fn run_schedule_with_state(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    schedule: &Schedule,
    prefix: &str,
    forced_mode: Option<i32>,
    overlap_default: Option<&'static str>,
    force_notranslate: bool,
    problem: Option<&LayoutProblem>,
    layout_state: Option<&mut LayoutState>,
    edge_slots: &[Option<usize>],
) -> Result<(), LayoutFailure> {
    let streams = ProcessStreams::take_from(&mut ctx.process_streams);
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
        problem,
        layout_state,
        edge_slots,
    };
    let result = manager.run(&mut scope, schedule);
    scope.streams.store_to(&mut scope.ctx.process_streams);
    let failed = scope.failure.is_some() || result.is_err();
    if failed && let Some(data) = scope.data.as_mut() {
        crate::layout::neato::engine::cleanup_scaffold_failure(
            scope.graph,
            scope.ctx,
            forced_mode,
            data,
        );
    }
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

#[derive(Clone, Copy)]
#[allow(dead_code, reason = "variants selected by optional engine features")]
enum OverlapDefault {
    Fixed(Option<&'static str>),
    Attr,
    PreventOverlap,
}

#[derive(Clone, Copy)]
struct ScaffoldSpec {
    schedule: &'static str,
    prefix: &'static str,
    mode: Option<i32>,
    overlap: OverlapDefault,
    notranslate: bool,
}

fn scaffold_spec(engine: crate::gvc::Engine) -> Option<ScaffoldSpec> {
    let spec = match engine {
        #[cfg(feature = "layout-neato")]
        crate::gvc::Engine::Neato => ScaffoldSpec {
            schedule: "neato",
            prefix: "neato",
            mode: None,
            overlap: OverlapDefault::Fixed(None),
            notranslate: false,
        },
        #[cfg(feature = "layout-force")]
        crate::gvc::Engine::ForceAtlas2 => ScaffoldSpec {
            schedule: "forceatlas2",
            prefix: "forceatlas2",
            mode: Some(state::MODE_FORCEATLAS2),
            overlap: OverlapDefault::PreventOverlap,
            notranslate: false,
        },
        #[cfg(feature = "layout-force")]
        crate::gvc::Engine::LinLog => ScaffoldSpec {
            schedule: "linlog",
            prefix: "linlog",
            mode: Some(state::MODE_LINLOG),
            overlap: OverlapDefault::PreventOverlap,
            notranslate: false,
        },
        #[cfg(feature = "layout-tree")]
        crate::gvc::Engine::Tree => ScaffoldSpec {
            schedule: "tree",
            prefix: "tree",
            mode: Some(state::MODE_TREE),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-structured")]
        crate::gvc::Engine::Grid => ScaffoldSpec {
            schedule: "grid",
            prefix: "grid",
            mode: Some(state::MODE_GRID),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-structured")]
        crate::gvc::Engine::Sequence => ScaffoldSpec {
            schedule: "sequence",
            prefix: "sequence",
            mode: Some(state::MODE_SEQUENCE),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-sequence2")]
        crate::gvc::Engine::Sequence2 => ScaffoldSpec {
            schedule: "sequence2",
            prefix: "sequence2",
            mode: Some(state::MODE_SEQUENCE2),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-layered")]
        crate::gvc::Engine::ElkLayered => ScaffoldSpec {
            schedule: "elk.layered",
            prefix: "elk_layered",
            mode: Some(state::MODE_ELK_LAYERED),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: false,
        },
        #[cfg(feature = "layout-dagre")]
        crate::gvc::Engine::Dagre => ScaffoldSpec {
            schedule: "dagre",
            prefix: "dagre",
            mode: Some(state::MODE_DAGRE),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: true,
        },
        #[cfg(feature = "layout-elk-pack")]
        crate::gvc::Engine::ElkBox => ScaffoldSpec {
            schedule: "elk.box",
            prefix: "elk_box",
            mode: Some(state::MODE_ELK_BOX),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-pack")]
        crate::gvc::Engine::ElkFixed => ScaffoldSpec {
            schedule: "elk.fixed",
            prefix: "elk_fixed",
            mode: Some(state::MODE_ELK_FIXED),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-pack")]
        crate::gvc::Engine::ElkRandom => ScaffoldSpec {
            schedule: "elk.random",
            prefix: "elk_random",
            mode: Some(state::MODE_ELK_RANDOM),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-pack")]
        crate::gvc::Engine::ElkSporeOverlap => ScaffoldSpec {
            schedule: "elk.spore-overlap",
            prefix: "elk_spore_overlap",
            mode: Some(state::MODE_ELK_SPORE_OVERLAP),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-pack")]
        crate::gvc::Engine::ElkSporeCompaction => ScaffoldSpec {
            schedule: "elk.spore-compaction",
            prefix: "elk_spore_compaction",
            mode: Some(state::MODE_ELK_SPORE_COMPACTION),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-pack")]
        crate::gvc::Engine::ElkRectanglePacking => ScaffoldSpec {
            schedule: "elk.rectangle-packing",
            prefix: "elk_rectangle_packing",
            mode: Some(state::MODE_ELK_RECTANGLE_PACKING),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-graph")]
        crate::gvc::Engine::ElkForce => ScaffoldSpec {
            schedule: "elk.force",
            prefix: "elk_force",
            mode: Some(state::MODE_ELK_FORCE),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-graph")]
        crate::gvc::Engine::ElkStress => ScaffoldSpec {
            schedule: "elk.stress",
            prefix: "elk_stress",
            mode: Some(state::MODE_ELK_STRESS),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-graph")]
        crate::gvc::Engine::ElkRadial => ScaffoldSpec {
            schedule: "elk.radial",
            prefix: "elk_radial",
            mode: Some(state::MODE_ELK_RADIAL),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: false,
        },
        #[cfg(feature = "layout-elk-graph")]
        crate::gvc::Engine::ElkMrTree => ScaffoldSpec {
            schedule: "elk.mrtree",
            prefix: "elk_mrtree",
            mode: Some(state::MODE_ELK_MRTREE),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: false,
        },
        #[cfg(feature = "layout-tala")]
        crate::gvc::Engine::Tala => ScaffoldSpec {
            schedule: "tala",
            prefix: "tala",
            mode: Some(state::MODE_TALA),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: false,
        },
        #[cfg(feature = "layout-d2-ports")]
        crate::gvc::Engine::D2Ports => ScaffoldSpec {
            schedule: "d2.ports",
            prefix: "d2_ports",
            mode: Some(state::MODE_D2_PORTS),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: false,
        },
        #[cfg(feature = "layout-near")]
        crate::gvc::Engine::Near => ScaffoldSpec {
            schedule: "near",
            prefix: "near",
            mode: Some(state::MODE_NEAR),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: false,
        },
        #[cfg(feature = "layout-stress-extra")]
        crate::gvc::Engine::PivotMds => ScaffoldSpec {
            schedule: "pivot-mds",
            prefix: "pivot_mds",
            mode: Some(state::MODE_PIVOT_MDS),
            overlap: OverlapDefault::PreventOverlap,
            notranslate: false,
        },
        #[cfg(feature = "layout-stress-extra")]
        crate::gvc::Engine::MaxentStress => ScaffoldSpec {
            schedule: "maxent-stress",
            prefix: "maxent_stress",
            mode: Some(state::MODE_MAXENT_STRESS),
            overlap: OverlapDefault::PreventOverlap,
            notranslate: false,
        },
        #[cfg(feature = "layout-tree-extra")]
        crate::gvc::Engine::RadialTree => ScaffoldSpec {
            schedule: "radial-tree",
            prefix: "radial_tree",
            mode: Some(state::MODE_RADIAL_TREE),
            overlap: OverlapDefault::Attr,
            notranslate: false,
        },
        #[cfg(feature = "layout-treemap-extra")]
        crate::gvc::Engine::StripTreemap => ScaffoldSpec {
            schedule: "strip-treemap",
            prefix: "strip_treemap",
            mode: Some(state::MODE_STRIP_TREEMAP),
            overlap: OverlapDefault::Fixed(Some("true")),
            notranslate: false,
        },
        #[cfg(feature = "layout-fm3")]
        crate::gvc::Engine::Fm3 => ScaffoldSpec {
            schedule: "fm3",
            prefix: "fm3",
            mode: Some(state::MODE_FM3),
            overlap: OverlapDefault::PreventOverlap,
            notranslate: false,
        },
        _ => return None,
    };
    Some(spec)
}

#[allow(
    clippy::too_many_arguments,
    reason = "shared scaffold state driver mirrors the schedule phase arguments"
)]
fn run_scaffold_layout_state(
    engine: crate::gvc::Engine,
    spec: ScaffoldSpec,
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, LayoutFailure> {
    let effective = crate::layout::profile::effective_engine_for_options(engine, options)?;
    if effective != engine
        && let Some(direct) = crate::layout::adapter::profile_fallback_state(
            engine, effective, problem, options, previous,
        )
    {
        return direct;
    }
    let (mut graph, edge_slots) =
        crate::layout::adapter::prepare_cgraph(engine, problem, options, previous);
    graph.layout.charset = crate::common::shape::html::find_charset(&graph);
    let mut ctx = LayoutCtx::default();
    ctx.concentrate = crate::common::map_bool(
        graph
            .attr(&[], AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
    if effective != engine {
        crate::gvc::layout(&mut graph, engine)?;
        return Ok(crate::layout::adapter::publish_state(
            &graph,
            problem,
            &edge_slots,
        ));
    }
    let overlap = match spec.overlap {
        OverlapDefault::Fixed(value) => value,
        OverlapDefault::Attr => overlap_default_from_attr(&graph),
        OverlapDefault::PreventOverlap => Some(
            crate::layout::neato::engine::prevent_overlap_default(&graph),
        ),
    };
    let mut state = LayoutState::for_problem(problem);
    let schedule =
        drawing_ir::pass::algorithm_layout_schedule(spec.schedule).unwrap_or_else(|| {
            panic!(
                "{} layout schedule is declared in algorithms.td",
                spec.schedule
            )
        });
    run_schedule_with_state(
        &mut graph,
        &mut ctx,
        &schedule,
        spec.prefix,
        spec.mode,
        overlap,
        spec.notranslate,
        Some(problem),
        Some(&mut state),
        &edge_slots,
    )?;
    #[cfg(feature = "layout-dagre")]
    if engine == crate::gvc::Engine::Dagre
        && options
            .engine_specific
            .get("d2_cluster_order")
            .is_some_and(|value| matches!(value, drawing_ir::EngineValue::Bool(true)))
        && let Some(height) = graph.layout.dagre_height
        && height.is_finite()
    {
        state.graph_height = height;
    }
    Ok(state)
}

/// Direct `LayoutState` publication for the neato scaffold engines (T-053).
pub(crate) fn scaffold_layout_state_via_schedule(
    engine: crate::gvc::Engine,
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Option<Result<LayoutState, LayoutFailure>> {
    let spec = scaffold_spec(engine)?;
    Some(run_scaffold_layout_state(
        engine, spec, problem, options, previous,
    ))
}

#[cfg(feature = "layout-neato")]
#[allow(
    dead_code,
    reason = "exercised by the LayoutProblem/LayoutState phase equivalence gate"
)]
pub(crate) fn neato_layout_state_via_schedule(
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, LayoutFailure> {
    let spec = ScaffoldSpec {
        schedule: "neato",
        prefix: "neato",
        mode: None,
        overlap: OverlapDefault::Fixed(None),
        notranslate: false,
    };
    run_scaffold_layout_state(crate::gvc::Engine::Neato, spec, problem, options, previous)
}

#[allow(dead_code, reason = "used by opt-in scaffold engine schedules")]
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
    run_schedule_with(
        g,
        ctx,
        &schedule,
        "dagre",
        Some(state::MODE_DAGRE),
        Some("true"),
        true,
    )
}

#[cfg(feature = "layout-elk-layered")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_layered_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule("elk.layered")
        .expect("elk.layered layout schedule is declared in algorithms.td");
    run_schedule_with(
        g,
        ctx,
        &schedule,
        "elk_layered",
        Some(state::MODE_ELK_LAYERED),
        Some("true"),
        false,
    )
}

#[cfg(feature = "layout-tala")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn tala_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule("tala")
        .expect("tala layout schedule is declared in algorithms.td");
    run_schedule_with(
        g,
        ctx,
        &schedule,
        "tala",
        Some(state::MODE_TALA),
        Some("true"),
        false,
    )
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

#[allow(dead_code, reason = "used by opt-in scaffold engine schedules")]
fn run_scaffold_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    engine: &str,
    prefix: &str,
    forced_mode: Option<i32>,
    overlap_default: Option<&'static str>,
    force_notranslate: bool,
) -> Result<(), LayoutFailure> {
    let schedule = drawing_ir::pass::algorithm_layout_schedule(engine)
        .unwrap_or_else(|| panic!("{engine} layout schedule is declared in algorithms.td"));
    run_schedule_with(
        g,
        ctx,
        &schedule,
        prefix,
        forced_mode,
        overlap_default,
        force_notranslate,
    )
}

#[cfg(feature = "layout-force")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn forceatlas2_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap = crate::layout::neato::engine::prevent_overlap_default(g);
    run_scaffold_via_schedule(
        g,
        ctx,
        "forceatlas2",
        "forceatlas2",
        Some(state::MODE_FORCEATLAS2),
        Some(overlap),
        false,
    )
}

#[cfg(feature = "layout-force")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn linlog_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap = crate::layout::neato::engine::prevent_overlap_default(g);
    run_scaffold_via_schedule(
        g,
        ctx,
        "linlog",
        "linlog",
        Some(state::MODE_LINLOG),
        Some(overlap),
        false,
    )
}

#[cfg(feature = "layout-tree")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn tree_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap_default = overlap_default_from_attr(g);
    run_scaffold_via_schedule(
        g,
        ctx,
        "tree",
        "tree",
        Some(state::MODE_TREE),
        overlap_default,
        false,
    )
}

#[cfg(feature = "layout-tree-extra")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn radial_tree_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap_default = overlap_default_from_attr(g);
    run_scaffold_via_schedule(
        g,
        ctx,
        "radial-tree",
        "radial_tree",
        Some(state::MODE_RADIAL_TREE),
        overlap_default,
        false,
    )
}

#[cfg(feature = "layout-treemap-extra")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn strip_treemap_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    run_scaffold_via_schedule(
        g,
        ctx,
        "strip-treemap",
        "strip_treemap",
        Some(state::MODE_STRIP_TREEMAP),
        Some("true"),
        false,
    )
}

#[cfg(feature = "layout-stress-extra")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn pivot_mds_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap = crate::layout::neato::engine::prevent_overlap_default(g);
    run_scaffold_via_schedule(
        g,
        ctx,
        "pivot-mds",
        "pivot_mds",
        Some(state::MODE_PIVOT_MDS),
        Some(overlap),
        false,
    )
}

#[cfg(feature = "layout-stress-extra")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn maxent_stress_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap = crate::layout::neato::engine::prevent_overlap_default(g);
    run_scaffold_via_schedule(
        g,
        ctx,
        "maxent-stress",
        "maxent_stress",
        Some(state::MODE_MAXENT_STRESS),
        Some(overlap),
        false,
    )
}

#[cfg(feature = "layout-fm3")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn fm3_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap = crate::layout::neato::engine::prevent_overlap_default(g);
    run_scaffold_via_schedule(
        g,
        ctx,
        "fm3",
        "fm3",
        Some(state::MODE_FM3),
        Some(overlap),
        false,
    )
}

#[cfg(feature = "layout-elk-graph")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_force_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    run_scaffold_via_schedule(
        g,
        ctx,
        "elk.force",
        "elk_force",
        Some(state::MODE_ELK_FORCE),
        Some("true"),
        false,
    )
}

#[cfg(feature = "layout-elk-graph")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_stress_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    run_scaffold_via_schedule(
        g,
        ctx,
        "elk.stress",
        "elk_stress",
        Some(state::MODE_ELK_STRESS),
        Some("true"),
        false,
    )
}

#[cfg(feature = "layout-elk-graph")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_radial_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    run_scaffold_via_schedule(
        g,
        ctx,
        "elk.radial",
        "elk_radial",
        Some(state::MODE_ELK_RADIAL),
        Some("true"),
        false,
    )
}

#[cfg(feature = "layout-elk-graph")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_mrtree_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    run_scaffold_via_schedule(
        g,
        ctx,
        "elk.mrtree",
        "elk_mrtree",
        Some(state::MODE_ELK_MRTREE),
        Some("true"),
        false,
    )
}

#[cfg(feature = "layout-elk-pack")]
fn elk_pack_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    engine: &str,
    prefix: &str,
    mode: i32,
) -> Result<(), LayoutFailure> {
    let overlap_default = overlap_default_from_attr(g);
    run_scaffold_via_schedule(g, ctx, engine, prefix, Some(mode), overlap_default, false)
}

#[cfg(feature = "layout-elk-pack")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_box_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_via_schedule(g, ctx, "elk.box", "elk_box", state::MODE_ELK_BOX)
}

#[cfg(feature = "layout-elk-pack")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_fixed_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_via_schedule(g, ctx, "elk.fixed", "elk_fixed", state::MODE_ELK_FIXED)
}

#[cfg(feature = "layout-elk-pack")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_random_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_via_schedule(g, ctx, "elk.random", "elk_random", state::MODE_ELK_RANDOM)
}

#[cfg(feature = "layout-elk-pack")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_spore_overlap_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_via_schedule(
        g,
        ctx,
        "elk.spore-overlap",
        "elk_spore_overlap",
        state::MODE_ELK_SPORE_OVERLAP,
    )
}

#[cfg(feature = "layout-elk-pack")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_spore_compaction_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_via_schedule(
        g,
        ctx,
        "elk.spore-compaction",
        "elk_spore_compaction",
        state::MODE_ELK_SPORE_COMPACTION,
    )
}

#[cfg(feature = "layout-elk-pack")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn elk_rectangle_packing_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_via_schedule(
        g,
        ctx,
        "elk.rectangle-packing",
        "elk_rectangle_packing",
        state::MODE_ELK_RECTANGLE_PACKING,
    )
}

#[cfg(feature = "layout-d2-ports")]
#[allow(dead_code, reason = "exercised by the schedule equivalence gate")]
pub(crate) fn d2_ports_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    run_scaffold_via_schedule(
        g,
        ctx,
        "d2.ports",
        "d2_ports",
        Some(state::MODE_D2_PORTS),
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
            (
                "pack",
                r#"digraph G { start=1; overlap=true; pack=true; a -> b; c -> d; e; }"#,
            ),
        ]
    }

    #[test]
    fn neato_schedule_matches_atomic_layout() {
        for (name, source) in fixtures() {
            let mut atomic_g = parse(source);
            let mut atomic_ctx = ctx_for(&atomic_g);
            crate::layout::neato::engine::neato_layout_direct(&mut atomic_g, &mut atomic_ctx)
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
    fn pack_component_schedule_splits_layout_and_geometry() {
        let schedule = neato_pack_component_schedule();
        match &schedule.entries[0] {
            drawing_ir::pass::Entry::Nested { anchor, schedule } => {
                assert_eq!(anchor.kind(), drawing_ir::pass::AnchorKind::Component);
                let names: Vec<&str> = schedule
                    .entries
                    .iter()
                    .filter_map(|entry| match entry {
                        drawing_ir::pass::Entry::Pass(pass) => Some(pass.name.as_str()),
                        drawing_ir::pass::Entry::Nested { .. } => None,
                    })
                    .collect();
                assert_eq!(
                    names,
                    [
                        "neato.pack.component.layout",
                        "neato.pack.component.geometry"
                    ]
                );
            }
            other => panic!("unexpected schedule entry: {other:?}"),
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
            ("labels", r#"digraph G { a -> b [label="edge"]; b -> c; }"#),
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
        crate::layout::neato::engine::dagre_layout_direct,
        dagre_layout_via_schedule
    );
    family_equivalence_test!(
        elk_layered_schedule_matches_atomic_layout,
        "layout-elk-layered",
        family_fixtures(),
        crate::layout::neato::engine::elk_layered_layout_direct,
        elk_layered_layout_via_schedule
    );
    family_equivalence_test!(
        tala_schedule_matches_atomic_layout,
        "layout-tala",
        family_fixtures(),
        crate::layout::neato::engine::tala_layout_direct,
        tala_layout_via_schedule
    );
    family_equivalence_test!(
        grid_schedule_matches_atomic_layout,
        "layout-structured",
        grid_fixtures(),
        crate::layout::neato::engine::grid_layout_direct,
        grid_layout_via_schedule
    );
    family_equivalence_test!(
        sequence_schedule_matches_atomic_layout,
        "layout-structured",
        family_fixtures(),
        crate::layout::neato::engine::sequence_layout_direct,
        sequence_layout_via_schedule
    );
    family_equivalence_test!(
        sequence2_schedule_matches_atomic_layout,
        "layout-sequence2",
        family_fixtures(),
        crate::layout::neato::engine::sequence2_layout_direct,
        sequence2_layout_via_schedule
    );
    family_equivalence_test!(
        near_schedule_matches_atomic_layout,
        "layout-near",
        family_fixtures(),
        crate::layout::neato::engine::near_layout_direct,
        near_layout_via_schedule
    );
    #[test]
    fn scaffold_engine_state_via_schedule_matches_cgraph_state() {
        use crate::gvc::Engine;
        use crate::layout_algorithm::GraphvizAlgorithm;
        use drawing_ir::layout_engine::LayoutAlgorithm;
        use drawing_ir::layout_problem::{
            LayoutEndpoint, LayoutLabel, LayoutProblem, ProblemEdge, ProblemNode,
        };
        let node = |id: &str| ProblemNode {
            id: id.into(),
            width: 72.0,
            height: 36.0,
            label: Some(LayoutLabel {
                text: id.into(),
                width: 20.0,
                height: 12.0,
            }),
            ..ProblemNode::default()
        };
        let edge = |id: &str, source: u32, target: u32| ProblemEdge {
            id: id.into(),
            source: LayoutEndpoint::Node(source),
            target: LayoutEndpoint::Node(target),
            ..ProblemEdge::default()
        };
        let problem = LayoutProblem {
            nodes: vec![node("a"), node("b"), node("c")],
            edges: vec![edge("ab", 0, 1), edge("bc", 1, 2)],
            ..LayoutProblem::default()
        };
        let mut engines = Vec::new();
        #[cfg(feature = "layout-dagre")]
        engines.push(Engine::Dagre);
        #[cfg(feature = "layout-tala")]
        engines.push(Engine::Tala);
        #[cfg(feature = "layout-structured")]
        engines.push(Engine::Grid);
        #[cfg(feature = "layout-force")]
        engines.push(Engine::ForceAtlas2);
        #[cfg(feature = "layout-near")]
        engines.push(Engine::Near);
        #[cfg(feature = "layout-elk-layered")]
        engines.push(Engine::ElkLayered);
        #[cfg(feature = "layout-elk-pack")]
        engines.push(Engine::ElkBox);
        #[cfg(feature = "layout-elk-graph")]
        engines.push(Engine::ElkForce);
        #[cfg(feature = "layout-d2-ports")]
        engines.push(Engine::D2Ports);
        for engine in engines {
            #[allow(unused_mut)]
            let mut options = LayoutEngineOptions::default();
            #[cfg(feature = "layout-structured")]
            if engine == Engine::Grid {
                options.engine_specific.insert(
                    "grid-rows".into(),
                    drawing_ir::layout_bridge::EngineValue::Int(2),
                );
            }
            let expected =
                crate::layout::adapter::legacy_state_from_cgraph(engine, &problem, &options, None)
                    .unwrap_or_else(|e| panic!("{engine:?}: cgraph state failed: {e:?}"));
            let algorithm = GraphvizAlgorithm::new(engine);
            let mut public = LayoutState::for_problem(&problem);
            algorithm
                .layout(&problem, &options, &mut public, None)
                .unwrap_or_else(|e| panic!("{engine:?}: algorithm failed: {e:?}"));
            assert_eq!(expected, public, "{engine:?}: LayoutState mismatch");
        }
    }

    #[cfg(feature = "layout-neato")]
    #[test]
    fn direct_state_publish_matches_graphviz_algorithm_state() {
        use crate::gvc::Engine;
        use crate::layout_algorithm::GraphvizAlgorithm;
        use drawing_ir::CsrRange;
        use drawing_ir::layout_engine::LayoutAlgorithm;
        use drawing_ir::layout_problem::{
            LayoutEndpoint, LayoutLabel, LayoutPort, ProblemCluster, ProblemEdge, ProblemNode,
        };

        fn node(id: &str, width: f64, height: f64) -> ProblemNode {
            ProblemNode {
                id: id.into(),
                width,
                height,
                label: Some(LayoutLabel {
                    text: id.into(),
                    width: 20.0,
                    height: 12.0,
                }),
                ..ProblemNode::default()
            }
        }
        fn edge(id: &str, source: u32, target: u32) -> ProblemEdge {
            ProblemEdge {
                id: id.into(),
                source: LayoutEndpoint::Node(source),
                target: LayoutEndpoint::Node(target),
                ..ProblemEdge::default()
            }
        }

        let mut problems = Vec::new();
        problems.push(LayoutProblem {
            nodes: vec![
                node("a", 72.0, 36.0),
                node("b", 90.0, 40.0),
                node("c", 60.0, 30.0),
            ],
            edges: vec![edge("ab", 0, 1), edge("bc", 1, 2)],
            ..LayoutProblem::default()
        });
        let mut labelled = LayoutProblem {
            nodes: vec![node("a", 72.0, 36.0), node("b", 72.0, 36.0)],
            edges: vec![ProblemEdge {
                id: "ab".into(),
                source: LayoutEndpoint::Node(0),
                target: LayoutEndpoint::Node(1),
                label: Some(LayoutLabel {
                    text: "edge".into(),
                    width: 18.0,
                    height: 12.0,
                }),
                source_port: Some("p".into()),
                target_port: Some("q".into()),
                routing_kind: None,
                name: None,
            }],
            ports: vec![
                LayoutPort {
                    name: "p".into(),
                    compass: None,
                },
                LayoutPort {
                    name: "q".into(),
                    compass: None,
                },
            ],
            ..LayoutProblem::default()
        };
        labelled.nodes[0].ports = CsrRange::new(0, 1);
        labelled.nodes[1].ports = CsrRange::new(1, 1);
        problems.push(labelled);
        let mut cyclic = LayoutProblem {
            nodes: vec![node("a", 72.0, 36.0), node("b", 72.0, 36.0)],
            edges: vec![
                edge("ab", 0, 1),
                edge("ba", 1, 0),
                edge("self", 0, 0),
                edge("ab2", 0, 1),
            ],
            clusters: vec![ProblemCluster {
                attrs: Default::default(),
                id: "c0".into(),
                parent: None,
                label: Some(LayoutLabel {
                    text: "cluster".into(),
                    width: 30.0,
                    height: 14.0,
                }),
            }],
            ..LayoutProblem::default()
        };
        cyclic.nodes[0].parent = Some(0);
        cyclic.rebuild_indexes();
        problems.push(cyclic);
        problems.push(LayoutProblem {
            nodes: vec![
                node("a", 72.0, 36.0),
                node("b", 72.0, 36.0),
                node("c", 72.0, 36.0),
                node("d", 72.0, 36.0),
            ],
            edges: vec![edge("ab", 0, 1), edge("cd", 2, 3)],
            ..LayoutProblem::default()
        });

        for (i, problem) in problems.iter().enumerate() {
            let mut options = LayoutEngineOptions::default();
            options.rankdir = if i == 2 {
                drawing_ir::layout_bridge::RankDir::Lr
            } else {
                drawing_ir::layout_bridge::RankDir::Tb
            };
            options.engine_specific.insert(
                "overlap".into(),
                drawing_ir::layout_bridge::EngineValue::Str("true".into()),
            );
            let expected = crate::layout::adapter::legacy_state_from_cgraph(
                Engine::Neato,
                problem,
                &options,
                None,
            )
            .unwrap_or_else(|e| panic!("problem {i}: cgraph state failed: {e:?}"));
            let algorithm = GraphvizAlgorithm::new(Engine::Neato);
            let mut public = LayoutState::for_problem(problem);
            algorithm
                .layout(problem, &options, &mut public, None)
                .unwrap_or_else(|e| panic!("problem {i}: algorithm failed: {e:?}"));
            assert_eq!(
                expected, public,
                "problem {i}: GraphvizAlgorithm state mismatch"
            );
            let direct = neato_layout_state_via_schedule(problem, &options, None)
                .unwrap_or_else(|e| panic!("problem {i}: direct state failed: {e:?}"));
            assert_eq!(expected, direct, "problem {i}: LayoutState mismatch");
        }
    }

    fn tree_fixtures() -> Vec<(&'static str, &'static str)> {
        vec![
            ("chain", r#"digraph G { a -> b -> c; }"#),
            ("star", r#"digraph G { a -> b; a -> c; a -> d; }"#),
        ]
    }

    family_equivalence_test!(
        forceatlas2_schedule_matches_atomic_layout,
        "layout-force",
        family_fixtures(),
        crate::layout::neato::engine::forceatlas2_layout_direct,
        forceatlas2_layout_via_schedule
    );
    family_equivalence_test!(
        linlog_schedule_matches_atomic_layout,
        "layout-force",
        family_fixtures(),
        crate::layout::neato::engine::linlog_layout_direct,
        linlog_layout_via_schedule
    );
    family_equivalence_test!(
        tree_schedule_matches_atomic_layout,
        "layout-tree",
        tree_fixtures(),
        crate::layout::neato::engine::tree_layout_direct,
        tree_layout_via_schedule
    );
    family_equivalence_test!(
        radial_tree_schedule_matches_atomic_layout,
        "layout-tree-extra",
        tree_fixtures(),
        crate::layout::neato::engine::radial_tree_layout_direct,
        radial_tree_layout_via_schedule
    );
    family_equivalence_test!(
        strip_treemap_schedule_matches_atomic_layout,
        "layout-treemap-extra",
        family_fixtures(),
        crate::layout::neato::engine::strip_treemap_layout_direct,
        strip_treemap_layout_via_schedule
    );
    family_equivalence_test!(
        pivot_mds_schedule_matches_atomic_layout,
        "layout-stress-extra",
        family_fixtures(),
        crate::layout::neato::engine::pivot_mds_layout_direct,
        pivot_mds_layout_via_schedule
    );
    family_equivalence_test!(
        maxent_stress_schedule_matches_atomic_layout,
        "layout-stress-extra",
        family_fixtures(),
        crate::layout::neato::engine::maxent_stress_layout_direct,
        maxent_stress_layout_via_schedule
    );
    family_equivalence_test!(
        fm3_schedule_matches_atomic_layout,
        "layout-fm3",
        family_fixtures(),
        crate::layout::neato::engine::fm3_layout_direct,
        fm3_layout_via_schedule
    );
    family_equivalence_test!(
        elk_force_schedule_matches_atomic_layout,
        "layout-elk-graph",
        family_fixtures(),
        crate::layout::neato::engine::elk_force_layout_direct,
        elk_force_layout_via_schedule
    );
    family_equivalence_test!(
        elk_stress_schedule_matches_atomic_layout,
        "layout-elk-graph",
        family_fixtures(),
        crate::layout::neato::engine::elk_stress_layout_direct,
        elk_stress_layout_via_schedule
    );
    family_equivalence_test!(
        elk_radial_schedule_matches_atomic_layout,
        "layout-elk-graph",
        family_fixtures(),
        crate::layout::neato::engine::elk_radial_layout_direct,
        elk_radial_layout_via_schedule
    );
    family_equivalence_test!(
        elk_mrtree_schedule_matches_atomic_layout,
        "layout-elk-graph",
        family_fixtures(),
        crate::layout::neato::engine::elk_mrtree_layout_direct,
        elk_mrtree_layout_via_schedule
    );
    family_equivalence_test!(
        elk_box_schedule_matches_atomic_layout,
        "layout-elk-pack",
        family_fixtures(),
        crate::layout::neato::engine::elk_box_layout_direct,
        elk_box_layout_via_schedule
    );
    family_equivalence_test!(
        elk_fixed_schedule_matches_atomic_layout,
        "layout-elk-pack",
        family_fixtures(),
        crate::layout::neato::engine::elk_fixed_layout_direct,
        elk_fixed_layout_via_schedule
    );
    family_equivalence_test!(
        elk_random_schedule_matches_atomic_layout,
        "layout-elk-pack",
        family_fixtures(),
        crate::layout::neato::engine::elk_random_layout_direct,
        elk_random_layout_via_schedule
    );
    family_equivalence_test!(
        elk_spore_overlap_schedule_matches_atomic_layout,
        "layout-elk-pack",
        family_fixtures(),
        crate::layout::neato::engine::elk_spore_overlap_layout_direct,
        elk_spore_overlap_layout_via_schedule
    );
    family_equivalence_test!(
        elk_spore_compaction_schedule_matches_atomic_layout,
        "layout-elk-pack",
        family_fixtures(),
        crate::layout::neato::engine::elk_spore_compaction_layout_direct,
        elk_spore_compaction_layout_via_schedule
    );
    family_equivalence_test!(
        elk_rectangle_packing_schedule_matches_atomic_layout,
        "layout-elk-pack",
        family_fixtures(),
        crate::layout::neato::engine::elk_rectangle_packing_layout_direct,
        elk_rectangle_packing_layout_via_schedule
    );
    family_equivalence_test!(
        d2_ports_schedule_matches_atomic_layout,
        "layout-d2-ports",
        family_fixtures(),
        crate::layout::neato::engine::d2_ports_layout_direct,
        d2_ports_layout_via_schedule
    );
}
