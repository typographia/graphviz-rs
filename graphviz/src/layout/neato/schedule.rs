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
//! phase bodies are the same helpers used by both entries.

use crate::cgraph::model::Graph;
use crate::layout::neato::engine::{
    NeatoLayoutData, NeatoPostState, ProcessStreams, neato_layout_core, neato_postprocess_phase,
    neato_prepare, neato_publish,
};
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
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut hash = OFFSET;
    let mut write = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(PRIME);
        }
    };
    write(b"neato-layout");
    write(&(scope.graph.iter_nodes().count() as u64).to_le_bytes());
    write(&(scope.graph.edges.len() as u64).to_le_bytes());
    if let Some(data) = &scope.data {
        write(&(data.outcomes.len() as u64).to_le_bytes());
        for &(x, y) in &data.coords {
            write(&x.to_bits().to_le_bytes());
            write(&y.to_bits().to_le_bytes());
        }
    }
    write(&[u8::from(scope.post.is_some())]);
    hash
}

impl ExecutionScope for NeatoScheduleScope<'_> {
    fn content_hash(&self) -> u64 {
        scope_hash(self)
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
    scope: &mut NeatoScheduleScope<'_>,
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

impl LayoutPass<NeatoScheduleScope<'_>> for PreparePass {
    fn name(&self) -> &str {
        "neato.prepare"
    }

    fn run(
        &mut self,
        scope: &mut NeatoScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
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
            Err(failure) => record_failure(scope, "neato.prepare", failure),
        }
    }
}

struct LayoutPassPhase;

impl LayoutPass<NeatoScheduleScope<'_>> for LayoutPassPhase {
    fn name(&self) -> &str {
        "neato.layout"
    }

    fn run(
        &mut self,
        scope: &mut NeatoScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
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
                    pass: "neato.layout".to_string(),
                    message: "neato.prepare did not run".to_string(),
                });
            };
            neato_layout_core(graph, ctx, streams, data)
        };
        if let Err(failure) = result {
            return record_failure(scope, "neato.layout", failure);
        }
        Ok(())
    }
}

struct PostprocPass;

impl LayoutPass<NeatoScheduleScope<'_>> for PostprocPass {
    fn name(&self) -> &str {
        "neato.postproc"
    }

    fn run(
        &mut self,
        scope: &mut NeatoScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let result = {
            let NeatoScheduleScope {
                graph, ctx, data, ..
            } = scope;
            let Some(data) = data.as_ref() else {
                return Err(PassError::Failed {
                    pass: "neato.postproc".to_string(),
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
            Err(failure) => record_failure(scope, "neato.postproc", failure),
        }
    }
}

struct PublishPass;

impl LayoutPass<NeatoScheduleScope<'_>> for PublishPass {
    fn name(&self) -> &str {
        "neato.publish"
    }

    fn run(
        &mut self,
        scope: &mut NeatoScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let Some(data) = scope.data.as_ref() else {
            return Err(PassError::Failed {
                pass: "neato.publish".to_string(),
                message: "neato.prepare did not run".to_string(),
            });
        };
        let Some(post) = scope.post.as_ref() else {
            return Err(PassError::Failed {
                pass: "neato.publish".to_string(),
                message: "neato.postproc did not run".to_string(),
            });
        };
        neato_publish(scope.graph, data, post);
        Ok(())
    }
}

fn run_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    forced_mode: Option<i32>,
    overlap_default: Option<&'static str>,
    force_notranslate: bool,
) -> Result<(), LayoutFailure> {
    let streams = ProcessStreams::take();
    let mut manager: PassManager<NeatoScheduleScope<'_>> = PassManager::new();
    manager.register_layout(PreparePass);
    manager.register_layout(LayoutPassPhase);
    manager.register_layout(PostprocPass);
    manager.register_layout(PublishPass);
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
    let result = manager.run(&mut scope, &neato_layout_schedule());
    scope.streams.store();
    if let Some(failure) = scope.failure.take() {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/neato/schedule",
    })
}

/// Scheduled equivalent of [`crate::layout::neato::engine::neato_layout`].
pub fn neato_layout_via_schedule(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    run_schedule(g, ctx, None, None, false)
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
        manager.register_layout(PreparePass);
        manager.register_layout(LayoutPassPhase);
        manager.register_layout(PostprocPass);
        manager.register_layout(PublishPass);
        for entry in neato_layout_schedule().entries {
            if let drawing_ir::pass::Entry::Pass(pass) = entry {
                assert!(manager.has_pass(&pass.name), "missing {}", pass.name);
            }
        }
    }
}
