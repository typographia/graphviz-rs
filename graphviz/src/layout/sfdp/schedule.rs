//! SFDP layout-level schedule (T-065).
//!
//! Mirrors the shared four-phase layout shape:
//! `sfdp.prepare -> sfdp.layout -> sfdp.postproc -> sfdp.publish`.
//! The atomic `sfdp_layout` path remains byte-equivalent and uses the same
//! phase helpers.

use crate::cgraph::model::Graph;
use crate::layout::neato::postproc::PostState;
use crate::layout::sfdp::{
    SfdpPrep, sfdp_layout_core, sfdp_postprocess_phase, sfdp_prepare, sfdp_publish_phase,
};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::pass::{
    Anchor, AnchorKind, ExecutionScope, LayoutPass, PassContext, PassError, PassManager, Schedule,
};

#[allow(dead_code, reason = "exercised by the sfdp schedule equivalence gate")]
pub fn sfdp_layout_schedule() -> Schedule {
    drawing_ir::pass::algorithm_layout_schedule("sfdp")
        .expect("sfdp layout schedule is declared in algorithms.td")
}

struct SfdpScheduleScope<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    data: Option<SfdpPrep>,
    post: Option<PostState>,
    failure: Option<LayoutFailure>,
}

fn scope_hash(scope: &SfdpScheduleScope<'_>) -> u64 {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut hash = OFFSET;
    let mut write = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(PRIME);
        }
    };
    write(b"sfdp-layout");
    write(&(scope.graph.iter_nodes().count() as u64).to_le_bytes());
    write(&(scope.graph.edges.len() as u64).to_le_bytes());
    write(&[
        u8::from(scope.data.is_some()),
        u8::from(scope.post.is_some()),
    ]);
    hash
}

impl ExecutionScope for SfdpScheduleScope<'_> {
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
    scope: &mut SfdpScheduleScope<'_>,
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

impl LayoutPass<SfdpScheduleScope<'_>> for PreparePass {
    fn name(&self) -> &str {
        "sfdp.prepare"
    }

    fn run(
        &mut self,
        scope: &mut SfdpScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let data = {
            let SfdpScheduleScope { graph, ctx, .. } = scope;
            sfdp_prepare(graph, ctx)
        };
        scope.data = Some(data);
        Ok(())
    }
}

struct LayoutPhase;

impl LayoutPass<SfdpScheduleScope<'_>> for LayoutPhase {
    fn name(&self) -> &str {
        "sfdp.layout"
    }

    fn run(
        &mut self,
        scope: &mut SfdpScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let result = {
            let SfdpScheduleScope {
                graph, ctx, data, ..
            } = scope;
            let Some(data) = data.as_mut() else {
                return Err(PassError::Failed {
                    pass: "sfdp.layout".to_string(),
                    message: "sfdp.prepare did not run".to_string(),
                });
            };
            sfdp_layout_core(graph, ctx, data)
        };
        if let Err(failure) = result {
            return record_failure(scope, "sfdp.layout", failure);
        }
        Ok(())
    }
}

struct PostprocPhase;

impl LayoutPass<SfdpScheduleScope<'_>> for PostprocPhase {
    fn name(&self) -> &str {
        "sfdp.postproc"
    }

    fn run(
        &mut self,
        scope: &mut SfdpScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let result = {
            let SfdpScheduleScope {
                graph, ctx, data, ..
            } = scope;
            let Some(data) = data.as_ref() else {
                return Err(PassError::Failed {
                    pass: "sfdp.postproc".to_string(),
                    message: "sfdp.prepare did not run".to_string(),
                });
            };
            sfdp_postprocess_phase(graph, ctx, data)
        };
        match result {
            Ok(post) => {
                scope.post = Some(post);
                Ok(())
            }
            Err(failure) => record_failure(scope, "sfdp.postproc", failure),
        }
    }
}

struct PublishPhase;

impl LayoutPass<SfdpScheduleScope<'_>> for PublishPhase {
    fn name(&self) -> &str {
        "sfdp.publish"
    }

    fn run(
        &mut self,
        scope: &mut SfdpScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let Some(data) = scope.data.as_ref() else {
            return Err(PassError::Failed {
                pass: "sfdp.publish".to_string(),
                message: "sfdp.prepare did not run".to_string(),
            });
        };
        let Some(post) = scope.post.as_ref() else {
            return Err(PassError::Failed {
                pass: "sfdp.publish".to_string(),
                message: "sfdp.postproc did not run".to_string(),
            });
        };
        sfdp_publish_phase(scope.graph, data, post);
        Ok(())
    }
}

/// Scheduled equivalent of [`crate::layout::sfdp::sfdp_layout`].
#[allow(dead_code, reason = "exercised by the sfdp schedule equivalence gate")]
pub fn sfdp_layout_via_schedule(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut manager: PassManager<SfdpScheduleScope<'_>> = PassManager::new();
    manager.register_layout(PreparePass);
    manager.register_layout(LayoutPhase);
    manager.register_layout(PostprocPhase);
    manager.register_layout(PublishPhase);
    let mut scope = SfdpScheduleScope {
        graph: g,
        ctx,
        data: None,
        post: None,
        failure: None,
    };
    let result = manager.run(&mut scope, &sfdp_layout_schedule());
    if let Some(failure) = scope.failure.take() {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/sfdp/schedule",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
                r#"digraph G { start=1; overlap=true; a -> b [label="edge"]; }"#,
            ),
            (
                "disconnected",
                r#"digraph G { start=1; overlap=true; a -> b; c -> d; }"#,
            ),
        ]
    }

    #[test]
    fn sfdp_schedule_matches_atomic_layout() {
        for (name, source) in fixtures() {
            let mut atomic_g = parse(source);
            let mut atomic_ctx = ctx_for(&atomic_g);
            crate::layout::sfdp::sfdp_layout(&mut atomic_g, &mut atomic_ctx)
                .unwrap_or_else(|e| panic!("{name}: atomic sfdp failed: {e:?}"));

            let mut sched_g = parse(source);
            let mut sched_ctx = ctx_for(&sched_g);
            sfdp_layout_via_schedule(&mut sched_g, &mut sched_ctx)
                .unwrap_or_else(|e| panic!("{name}: scheduled sfdp failed: {e:?}"));

            assert_eq!(
                atomic_g.layout, sched_g.layout,
                "{name}: sfdp layout rows differ between atomic and scheduled paths"
            );
        }
    }

    #[test]
    fn sfdp_schedule_lists_the_phase_passes_in_order() {
        let schedule = sfdp_layout_schedule();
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
                "sfdp.prepare",
                "sfdp.layout",
                "sfdp.postproc",
                "sfdp.publish"
            ]
        );
    }
}
