//! The engine contract (RULEBOOK §6, Ruling P25): one pluggable trait every
#[cfg(feature = "layout-circo")]
pub(crate) mod circo;
#[cfg(feature = "layout-dagre")]
pub(crate) mod dagre;
pub mod dot;
#[cfg(feature = "layout-fdp")]
pub(crate) mod fdp;
// neato + sfdp shared machinery is used by nop/render (adjust/poly/state),
// so it stays in the core base for Phase 1; the neato/sfdp *plugins* are
// still gated by their features in gvc.rs.
pub mod neato;
pub mod nop;
#[cfg(feature = "layout-osage")]
pub(crate) mod osage;
#[cfg(feature = "layout-patchwork")]
pub(crate) mod patchwork;
pub(crate) mod profile;
pub(crate) mod sfdp;
pub(crate) mod subgraph;
pub mod support;
#[cfg(feature = "layout-twopi")]
pub(crate) mod twopi;
/// Precomputed edge geometry an engine hands to the neato scaffold's
/// `geometry_stage` so it does not route those edges itself.
///
/// Coordinates are in points, in the same space as `pos * POINTS_PER_INCH`
/// before the geometry stage's translation; supplied splines and label
/// positions are translated together with the node positions.  Aspect
/// scaling (`ratio`/`size`) is rejected while routes are supplied.
pub(crate) struct SuppliedRoutes {
    pub splines: Vec<Option<crate::cgraph::model::Spline>>,
    pub edge_label_pos: Vec<Option<(f64, f64)>>,
    pub edge_label_set: Vec<bool>,
    // Optional extra edge-label positions (P5). A None entry keeps the
    // scaffold's own label pass for engines that only supply main labels.
    pub edge_xlabel_pos: Option<Vec<Option<(f64, f64)>>>,
    pub edge_xlabel_set: Option<Vec<bool>>,
    pub head_label_pos: Option<Vec<Option<(f64, f64)>>>,
    pub head_label_set: Option<Vec<bool>>,
    pub tail_label_pos: Option<Vec<Option<(f64, f64)>>>,
    pub tail_label_set: Option<Vec<bool>>,
    // Optional cluster geometry (P6) in the same point frame as the
    // supplied node positions/routes before the scaffold's translation.
    pub clusters: Option<Vec<SuppliedCluster>>,
}
/// Precomputed cluster geometry an engine hands to the neato scaffold.
/// Paths follow the renderer's preorder (`g.layout.cluster_paths` order).
#[derive(Clone)]
pub(crate) struct SuppliedCluster {
    pub path: Vec<usize>,
    pub bb: ((f64, f64), (f64, f64)),
    pub label_pos: Option<(f64, f64)>,
    pub label_dimen: Option<(f64, f64)>,
}
thread_local! {
    static SUPPLIED_ROUTES: RefCell<Option<SuppliedRoutes>> = const { RefCell::new(None) };
}
pub(crate) fn supply_routes(routes: SuppliedRoutes) {
    SUPPLIED_ROUTES.with(|slot| *slot.borrow_mut() = Some(routes));
}
pub(crate) fn take_supplied_routes() -> Option<SuppliedRoutes> {
    SUPPLIED_ROUTES.with(|slot| slot.borrow_mut().take())
}

/// Shared dot boolean-attribute parser (also used by neato and dot state).
pub(crate) fn mapbool(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s.eq_ignore_ascii_case("false") || s.eq_ignore_ascii_case("no") {
        return false;
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("yes") {
        return true;
    }
    if s.as_bytes()[0].is_ascii_digit() {
        let digits = &s[..s.bytes().take_while(u8::is_ascii_digit).count()];
        return digits.parse::<i64>().map(|v| v != 0).unwrap_or(true);
    }
    false
}
use crate::cgraph::model::Graph;
use std::borrow::Cow;
use std::cell::RefCell;
pub trait LayoutEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure>;
    fn cleanup(&self, g: &mut Graph);
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub level: DiagLevel,
    pub text: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagLevel {
    Warn = 0,
    Err = 1,
    Raw = 2,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnostics {
    records: Vec<Diag>,
}
impl Diagnostics {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Diag> {
        self.records.iter()
    }
    pub fn max_level(&self) -> Option<DiagLevel> {
        self.records
            .iter()
            .map(|d| d.level)
            .filter(|l| *l != DiagLevel::Raw)
            .max()
    }
    pub fn record(&mut self, level: DiagLevel, text: impl Into<String>) {
        self.records.push(Diag {
            level,
            text: text.into(),
        });
    }
    pub fn record_count_only(&mut self, level: DiagLevel) {
        self.records.push(Diag {
            level,
            text: String::new(),
        });
    }
    pub fn record_prev(&mut self, text: &str) {
        match self.records.last_mut() {
            Some(diag) => diag.text.push_str(text),
            None => self.record(DiagLevel::Warn, text),
        }
    }
    pub fn flush_stderr(&mut self) -> Option<DiagLevel> {
        for d in &self.records {
            if d.text.is_empty() {
                continue;
            }
            match d.level {
                DiagLevel::Err => crate::common::err_stderr(&d.text),
                DiagLevel::Warn => crate::common::warn_stderr(&d.text),
                DiagLevel::Raw => crate::common::raw_stderr(&d.text),
            }
        }
        let max = self.max_level();
        self.records.clear();
        max
    }
    pub fn flush_stderr_keep_level(&mut self) {
        if let Some(level) = self.flush_stderr() {
            self.record_count_only(level);
        }
    }
    pub fn reset(&mut self) -> Option<DiagLevel> {
        let max = self.max_level();
        self.records.clear();
        max
    }
}
#[derive(Default)]
pub struct LayoutCtx {
    pub verbose: i32,
    pub diagnostics: Diagnostics,
    pub concentrate: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct NopDiagnostics {
    pub bad_pos: Vec<(String, String)>,
    pub port_warnings: Vec<String>,
    pub no_pos: Option<(String, String)>,
    pub pre: Vec<(crate::layout::DiagLevel, String)>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutFailure {
    Nop(Box<NopDiagnostics>),
    Unimplemented(&'static str),
    UnimplementedFeature {
        feature: &'static str,
        anchor: &'static str,
    },
    Aborted {
        message: Cow<'static, str>,
        anchor: &'static str,
    },
}
