//! The engine contract (RULEBOOK §6, Ruling P25): one pluggable trait every
pub(crate) mod adapter;
#[cfg(feature = "layout-circo")]
pub(crate) mod circo;
pub mod conventions;
#[cfg(feature = "layout-dagre")]
pub(crate) mod dagre;
pub mod dot;
#[cfg(feature = "layout-fdp")]
pub(crate) mod fdp;
pub(crate) mod schedule;
// neato + sfdp shared machinery is used by nop/render (adjust/poly/state),
// so it stays in the core base for Phase 1; the neato/sfdp *plugins* are
// still gated by their features in gvc.rs.
pub mod neato;
pub mod nop;
pub(crate) mod nop_schedule;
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
/// One node's solver coordinates at a sampled force-layout iteration
/// (T-097 trace channel).  Coordinates are in points, pre-translation, matching
/// the `pos * POINTS_PER_INCH` frame the geometry stage consumes.
#[derive(Clone, Debug, PartialEq)]
pub struct CoordinateSample {
    pub id: String,
    pub x: f64,
    pub y: f64,
}

/// Sampled coordinate snapshot for one force-layout iteration.
#[derive(Clone, Debug, PartialEq)]
pub struct CoordinateFrame {
    pub iteration: usize,
    pub nodes: Vec<CoordinateSample>,
}

/// Deterministic, bounded per-iteration coordinate trace for force engines.
///
/// This channel is opt-in and stored outside the normal layout output: the
/// default `gvc::layout` path never allocates it.  Frame order and node order
/// are deterministic, so two runs of the same input produce the same trace.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoordinateTrace {
    pub frames: Vec<CoordinateFrame>,
}

/// Precomputed edge geometry an engine hands to the neato scaffold's
/// `geometry_stage` so it does not route those edges itself.
///
/// Coordinates are in points, in the same space as `pos * POINTS_PER_INCH`
/// before the geometry stage's translation; supplied splines and label
/// positions are translated together with the node positions.  Aspect
/// scaling (`ratio`/`size`) is rejected while routes are supplied.
#[derive(Default)]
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
    // Publishing channels (G-INF-02), same point frame for fixed anchors;
    // percent anchors resolve along the final (supplied or routed) spline.
    pub node_channels: Option<Vec<Option<crate::cgraph::model::RenderChannel>>>,
    pub edge_channels: Option<Vec<Option<crate::cgraph::model::RenderChannel>>>,
    pub node_label_channels: Option<Vec<Option<crate::cgraph::model::RenderChannel>>>,
    pub edge_label_channels: Option<Vec<Option<crate::cgraph::model::RenderChannel>>>,
    pub node_label_anchors: Option<Vec<Option<crate::cgraph::model::LabelAnchor>>>,
    pub node_xlabel_anchors: Option<Vec<Option<crate::cgraph::model::LabelAnchor>>>,
    pub edge_label_anchors: Option<Vec<Option<crate::cgraph::model::LabelAnchor>>>,
    pub edge_xlabel_anchors: Option<Vec<Option<crate::cgraph::model::LabelAnchor>>>,
    pub head_label_anchors: Option<Vec<Option<crate::cgraph::model::LabelAnchor>>>,
    pub tail_label_anchors: Option<Vec<Option<crate::cgraph::model::LabelAnchor>>>,
    pub root_label_anchor: Option<crate::cgraph::model::LabelAnchor>,
    pub root_label_channel: Option<crate::cgraph::model::RenderChannel>,
    pub cluster_label_anchors: Option<Vec<Option<crate::cgraph::model::LabelAnchor>>>,
    pub cluster_label_channels: Option<Vec<Option<crate::cgraph::model::RenderChannel>>>,
}

/// Point at arc-length fraction [0, 1] along a cubic Bezier spline.
pub(crate) fn spline_point_at_fraction(
    spline: &crate::cgraph::model::Spline,
    fraction: f64,
) -> Option<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = Vec::new();
    for bz in &spline.list {
        let n = bz.list.len();
        if n == 0 {
            continue;
        }
        if n <= 2 {
            for p in &bz.list {
                pts.push(*p);
            }
            continue;
        }
        let mut i = 0;
        while i + 3 < n {
            let (p0, p1, p2, p3) = (bz.list[i], bz.list[i + 1], bz.list[i + 2], bz.list[i + 3]);
            for step in 0..=12 {
                let t = step as f64 / 12.0;
                let u = 1.0 - t;
                let x = u * u * u * p0.0
                    + 3.0 * u * u * t * p1.0
                    + 3.0 * u * t * t * p2.0
                    + t * t * t * p3.0;
                let y = u * u * u * p0.1
                    + 3.0 * u * u * t * p1.1
                    + 3.0 * u * t * t * p2.1
                    + t * t * t * p3.1;
                if pts
                    .last()
                    .is_none_or(|q| (q.0 - x).abs() > 1e-9 || (q.1 - y).abs() > 1e-9)
                {
                    pts.push((x, y));
                }
            }
            i += 3;
        }
    }
    if pts.is_empty() {
        return None;
    }
    if pts.len() == 1 {
        return Some(pts[0]);
    }
    let mut total = 0.0;
    for w in pts.windows(2) {
        total += ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
    }
    if total <= 1e-12 {
        return Some(pts[0]);
    }
    let target = total * fraction.clamp(0.0, 1.0);
    let mut acc = 0.0;
    for w in pts.windows(2) {
        let len = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        if acc + len >= target - 1e-12 && len > 1e-12 {
            let t = ((target - acc) / len).clamp(0.0, 1.0);
            return Some((
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            ));
        }
        acc += len;
    }
    pts.last().copied()
}

/// Resolve a LabelAnchor: fixed position wins, otherwise percent along spline.
pub(crate) fn resolve_label_anchor(
    anchor: &crate::cgraph::model::LabelAnchor,
    spline: Option<&crate::cgraph::model::Spline>,
) -> Option<(f64, f64)> {
    if let Some(p) = anchor.fixed.filter(|p| p.0.is_finite() && p.1.is_finite()) {
        return Some(p);
    }
    let pct = anchor.percent.filter(|v| v.is_finite())?;
    let spline = spline?;
    spline_point_at_fraction(spline, pct).filter(|p| p.0.is_finite() && p.1.is_finite())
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

#[cfg_attr(
    not(feature = "layout-tala"),
    allow(dead_code, reason = "only called by the opt-in TALA layout feature")
)]
fn style_has_invis(raw: Option<&str>) -> bool {
    raw.is_some_and(|s| {
        s.split(',').any(|p| {
            matches!(
                p.trim().to_ascii_lowercase().as_str(),
                "invis" | "invisible" | "hidden"
            )
        })
    })
}

#[cfg_attr(
    not(feature = "layout-tala"),
    allow(dead_code, reason = "only called by the opt-in TALA layout feature")
)]
fn channel_from_attrs(
    opacity: Option<&str>,
    style: Option<&str>,
    visible: Option<&str>,
) -> Option<crate::cgraph::model::RenderChannel> {
    let opacity = opacity
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.0, 1.0));
    let hidden = style_has_invis(style)
        || visible
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .is_some_and(|v| !mapbool(v));
    if opacity.is_none() && !hidden {
        return None;
    }
    Some(crate::cgraph::model::RenderChannel {
        opacity,
        visible: hidden.then_some(false),
    })
}

/// Optional graph-attribute visual channels for opt-in engines (G-INF-02):
/// reads node/edge opacity, visible and style=invis.  Engines publish these
/// only when they opt in, so default Graphviz byte output is unchanged.
#[cfg_attr(
    not(feature = "layout-tala"),
    allow(dead_code, reason = "only called by the opt-in TALA layout feature")
)]
pub(crate) fn attr_visual_channels(
    g: &Graph,
) -> (
    Vec<Option<crate::cgraph::model::RenderChannel>>,
    Vec<Option<crate::cgraph::model::RenderChannel>>,
) {
    let n_nodes = g.iter_nodes().count();
    let mut nodes = Vec::with_capacity(n_nodes);
    for id in 0..n_nodes {
        let ch = channel_from_attrs(
            g.node_attr(id, "opacity"),
            g.node_attr(id, "style"),
            g.node_attr(id, "visible"),
        );
        nodes.push(ch);
    }
    let mut edges = Vec::with_capacity(g.edges.len());
    for ei in 0..g.edges.len() {
        let ch = channel_from_attrs(
            g.edge_attr(&[], ei, "opacity"),
            g.edge_attr(&[], ei, "style"),
            g.edge_attr(&[], ei, "visible"),
        );
        edges.push(ch);
    }
    (nodes, edges)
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
pub trait LayoutPlugin {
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
    /// Edge endpoint attributes (`tailport`, `headport`) snapshotted before an
    /// engine strips them from the graph.  Carried explicitly through the
    /// per-run context instead of a `thread_local!` so parallel layout calls
    /// cannot see each other's endpoints (T-141; the remaining cross-engine
    /// parameters wait for the T-054 `LayoutCtx` migration).
    #[cfg_attr(
        not(any(feature = "layout-elk-layered", feature = "layout-d2-ports")),
        allow(
            dead_code,
            reason = "only the opt-in port-aware layout engines carry endpoint snapshots"
        )
    )]
    pub(crate) port_ends: Option<Vec<(String, String)>>,
    /// Opt-in force-layout coordinate trace (T-097).  `None` on the default
    /// path so ordinary layout allocates nothing extra.
    pub force_trace: Option<CoordinateTrace>,
    /// Precomputed edge routes an opt-in engine hands to the neato scaffold.
    /// Carried explicitly per layout run instead of a thread-local (T-054).
    pub(crate) supplied_routes: Option<SuppliedRoutes>,
    /// `--fdpparams` options (`-L...`), set by the CLI per run (T-054).
    pub fdp_parms: crate::cli::FdpParams,
    /// `-s` input-scale override; `0.0` means "use the graph's inputscale
    /// attribute" (T-054).
    pub psinputscale: f64,
    /// `-x` reduce pass requested by the CLI (T-054).
    pub reduce: bool,
    pub(crate) process_streams: crate::common::rng::ProcessStreams,
    /// Dagre edge-label anchors consumed by the neato scaffold wrapper
    /// (T-054).
    #[cfg_attr(
        not(feature = "layout-dagre"),
        allow(
            dead_code,
            reason = "only the opt-in dagre engine produces edge-label anchors"
        )
    )]
    pub(crate) pending_edge_labels: Option<Vec<Option<(f64, f64)>>>,
    /// Cell sizes chosen by the grid engine, so the shared postprocess can
    /// resize objects to their grid tracks like d2grid (indexed by graph node,
    /// sizes in points).
    #[cfg_attr(
        not(feature = "layout-structured"),
        allow(
            dead_code,
            reason = "only the opt-in grid engine publishes grid cell sizes"
        )
    )]
    pub(crate) grid_cell_sizes: Vec<(usize, f64, f64)>,
}
impl LayoutCtx {
    pub(crate) fn supply_routes(&mut self, routes: SuppliedRoutes) {
        self.supplied_routes = Some(routes);
    }

    pub(crate) fn take_supplied_routes(&mut self) -> Option<SuppliedRoutes> {
        self.supplied_routes.take()
    }

    #[cfg_attr(
        not(feature = "layout-dagre"),
        allow(
            dead_code,
            reason = "only the opt-in dagre engine produces edge-label anchors"
        )
    )]
    pub(crate) fn take_pending_edge_labels(&mut self) -> Option<Vec<Option<(f64, f64)>>> {
        self.pending_edge_labels.take()
    }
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
