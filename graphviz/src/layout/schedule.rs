//! Shared layout-schedule scope helpers (T-065).
use crate::layout::LayoutFailure;
use drawing_ir::layout_problem::{LayoutProblem, LayoutSize, LayoutState, Point};
use drawing_ir::pass::{
    Anchor, AnchorKind, ExecutionScope, LayoutPass, PassContext, PassError, PassManager, Schedule,
};

pub(crate) struct ScopeHasher {
    hash: u64,
}

impl ScopeHasher {
    pub(crate) fn new(tag: &[u8]) -> Self {
        let mut out = ScopeHasher {
            hash: 0xcbf29ce484222325,
        };
        out.bytes(tag);
        out
    }

    pub(crate) fn bytes(&mut self, bytes: &[u8]) {
        const PRIME: u64 = 0x100000001b3;
        for &byte in bytes {
            self.hash ^= u64::from(byte);
            self.hash = self.hash.wrapping_mul(PRIME);
        }
    }

    pub(crate) fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    #[cfg_attr(
        not(feature = "layout-dot"),
        allow(dead_code, reason = "used by dot schedule hash")
    )]
    pub(crate) fn i32(&mut self, value: i32) {
        self.bytes(&value.to_le_bytes());
    }

    pub(crate) fn bool(&mut self, value: bool) {
        self.bytes(&[u8::from(value)]);
    }

    pub(crate) fn finish(&self) -> u64 {
        self.hash
    }
}

fn hash_f64(hash: &mut ScopeHasher, value: f64) {
    hash.u64(value.to_bits());
}

fn hash_point(hash: &mut ScopeHasher, point: Point) {
    hash_f64(hash, point.x);
    hash_f64(hash, point.y);
}

fn hash_opt_point(hash: &mut ScopeHasher, point: Option<Point>) {
    match point {
        Some(point) => {
            hash.bool(true);
            hash_point(hash, point);
        }
        None => hash.bool(false),
    }
}

fn hash_opt_size(hash: &mut ScopeHasher, size: Option<LayoutSize>) {
    match size {
        Some(size) => {
            hash.bool(true);
            hash_f64(hash, size.width);
            hash_f64(hash, size.height);
        }
        None => hash.bool(false),
    }
}

/// Deterministic FNV-1a digest of a complete [`LayoutState`].
///
/// Used by the direct-vs-published and atomic-vs-scheduled equivalence gates;
/// it never feeds rendering.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "exercised by layout equivalence gates")
)]
pub(crate) fn typed_layout_state_hash(state: &LayoutState) -> u64 {
    let mut hash = ScopeHasher::new(b"layout-state");
    for &value in &state.node_x {
        hash_f64(&mut hash, value);
    }
    hash.u64(state.node_x.len() as u64);
    for &value in &state.node_y {
        hash_f64(&mut hash, value);
    }
    for &value in &state.node_width {
        hash_f64(&mut hash, value);
    }
    for &value in &state.node_height {
        hash_f64(&mut hash, value);
    }
    for &pos in &state.node_xlabel_pos {
        hash_opt_point(&mut hash, pos);
    }
    hash.u64(state.edge_points.len() as u64);
    for range in &state.edge_points {
        hash.u64(range.start as u64);
        hash.u64(range.count as u64);
    }
    hash.u64(state.points.len() as u64);
    for &point in &state.points {
        hash_point(&mut hash, point);
    }
    for &pos in &state.edge_label_pos {
        hash_opt_point(&mut hash, pos);
    }
    for &pos in &state.edge_head_label_pos {
        hash_opt_point(&mut hash, pos);
    }
    for &pos in &state.edge_tail_label_pos {
        hash_opt_point(&mut hash, pos);
    }
    for &pos in &state.edge_xlabel_pos {
        hash_opt_point(&mut hash, pos);
    }
    for &value in &state.cluster_x {
        hash_f64(&mut hash, value);
    }
    hash.u64(state.cluster_x.len() as u64);
    for &value in &state.cluster_y {
        hash_f64(&mut hash, value);
    }
    for &value in &state.cluster_width {
        hash_f64(&mut hash, value);
    }
    for &value in &state.cluster_height {
        hash_f64(&mut hash, value);
    }
    for &placed in &state.cluster_placed {
        hash.bool(placed);
    }
    for path in &state.cluster_path {
        match path {
            Some(path) => {
                hash.bool(true);
                hash.bytes(path.as_bytes());
            }
            None => hash.bool(false),
        }
    }
    for &pos in &state.cluster_label_pos {
        hash_opt_point(&mut hash, pos);
    }
    for &size in &state.cluster_label_size {
        hash_opt_size(&mut hash, size);
    }
    hash_f64(&mut hash, state.graph_width);
    hash_f64(&mut hash, state.graph_height);
    hash.u64(state.scratch.len() as u64);
    for (key, value) in &state.scratch {
        hash.bytes(key.as_bytes());
        hash.u64(*value as u64);
    }
    hash.finish()
}

pub(crate) fn module_anchor_children(kind: AnchorKind) -> Vec<Anchor> {
    match kind {
        AnchorKind::Module => vec![Anchor::Module],
        _ => Vec::new(),
    }
}

pub(crate) fn with_module_anchor<S>(
    scope: &mut S,
    anchor: &Anchor,
    f: &mut dyn FnMut(&mut S) -> Result<(), PassError>,
) -> Result<bool, PassError> {
    match anchor {
        Anchor::Module => {
            f(scope)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

pub(crate) fn record_failure<T: std::fmt::Debug>(
    slot: &mut Option<T>,
    pass: &str,
    failure: T,
) -> Result<(), PassError> {
    let message = format!("{failure:?}");
    *slot = Some(failure);
    Err(PassError::Failed {
        pass: pass.to_string(),
        message,
    })
}

pub(crate) trait FourPhaseEngine {
    type Prep;
    type Post;
    const NAME: &'static str;

    fn prepare(&mut self) -> Result<Self::Prep, LayoutFailure>;
    fn layout(&mut self, prep: &mut Self::Prep) -> Result<(), LayoutFailure>;
    fn postproc(&mut self, prep: &mut Self::Prep) -> Result<Self::Post, LayoutFailure>;
    fn publish(
        &mut self,
        prep: &mut Self::Prep,
        post: &Self::Post,
        problem: Option<&LayoutProblem>,
        state: Option<&mut LayoutState>,
    ) -> Result<(), LayoutFailure>;
    fn counts(&self) -> (usize, usize);
    fn finish(&mut self, _prep: Option<&mut Self::Prep>) {}
}

#[derive(Clone, Copy)]
enum SharedPhase {
    Prepare,
    Layout,
    Postproc,
    Publish,
}

impl SharedPhase {
    fn suffix(self) -> &'static str {
        match self {
            SharedPhase::Prepare => "prepare",
            SharedPhase::Layout => "layout",
            SharedPhase::Postproc => "postproc",
            SharedPhase::Publish => "publish",
        }
    }
}

struct SharedPhasePass {
    name: String,
    phase: SharedPhase,
}

impl<E: FourPhaseEngine> LayoutPass<SharedPhaseScope<'_, E>> for SharedPhasePass {
    fn name(&self) -> &str {
        &self.name
    }

    fn run(
        &mut self,
        scope: &mut SharedPhaseScope<'_, E>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let pass_name = self.name.clone();
        let SharedPhaseScope {
            engine,
            prep,
            post,
            layout_state,
            problem,
            failure,
            ..
        } = scope;
        match self.phase {
            SharedPhase::Prepare => match engine.prepare() {
                Ok(data) => {
                    *prep = Some(data);
                    Ok(())
                }
                Err(err) => record_failure(failure, &pass_name, err),
            },
            SharedPhase::Layout => {
                let Some(data) = prep.as_mut() else {
                    return Err(PassError::Failed {
                        pass: pass_name,
                        message: format!("{}.prepare did not run", E::NAME),
                    });
                };
                match engine.layout(data) {
                    Ok(()) => Ok(()),
                    Err(err) => record_failure(failure, &pass_name, err),
                }
            }
            SharedPhase::Postproc => {
                let Some(data) = prep.as_mut() else {
                    return Err(PassError::Failed {
                        pass: pass_name,
                        message: format!("{}.prepare did not run", E::NAME),
                    });
                };
                match engine.postproc(data) {
                    Ok(result) => {
                        *post = Some(result);
                        Ok(())
                    }
                    Err(err) => record_failure(failure, &pass_name, err),
                }
            }
            SharedPhase::Publish => {
                let Some(data) = prep.as_mut() else {
                    return Err(PassError::Failed {
                        pass: pass_name,
                        message: format!("{}.prepare did not run", E::NAME),
                    });
                };
                let Some(result) = post.as_ref() else {
                    return Err(PassError::Failed {
                        pass: pass_name,
                        message: format!("{}.postproc did not run", E::NAME),
                    });
                };
                match engine.publish(data, result, *problem, layout_state.as_deref_mut()) {
                    Ok(()) => Ok(()),
                    Err(err) => record_failure(failure, &pass_name, err),
                }
            }
        }
    }
}

struct SharedPhaseScope<'a, E: FourPhaseEngine> {
    engine: &'a mut E,
    prep: Option<E::Prep>,
    post: Option<E::Post>,
    problem: Option<&'a LayoutProblem>,
    layout_state: Option<&'a mut LayoutState>,
    failure: Option<LayoutFailure>,
}

impl<E: FourPhaseEngine> ExecutionScope for SharedPhaseScope<'_, E> {
    fn content_hash(&self) -> u64 {
        let mut hash = ScopeHasher::new(E::NAME.as_bytes());
        let (nodes, edges) = self.engine.counts();
        hash.u64(nodes as u64);
        hash.u64(edges as u64);
        hash.bool(self.prep.is_some());
        hash.bool(self.post.is_some());
        hash.finish()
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

pub(crate) fn run_four_phase<E: FourPhaseEngine>(
    engine: &mut E,
    schedule: &Schedule,
    problem: Option<&LayoutProblem>,
    layout_state: Option<&mut LayoutState>,
) -> Result<(), LayoutFailure> {
    let mut manager: PassManager<SharedPhaseScope<'_, E>> = PassManager::new();
    for phase in [
        SharedPhase::Prepare,
        SharedPhase::Layout,
        SharedPhase::Postproc,
        SharedPhase::Publish,
    ] {
        manager.register_layout(SharedPhasePass {
            name: format!("{}.{}", E::NAME, phase.suffix()),
            phase,
        });
    }
    let mut scope = SharedPhaseScope {
        engine,
        prep: None,
        post: None,
        problem,
        layout_state,
        failure: None,
    };
    let result = manager.run(&mut scope, schedule);
    let failure = scope.failure.take();
    scope.engine.finish(scope.prep.as_mut());
    if let Some(failure) = failure {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/schedule",
    })
}
