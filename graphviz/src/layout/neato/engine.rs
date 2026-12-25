//! The `-Kneato` engine — `neato_layout`'s Nop = 0 arm (neatoinit.c:1341-1440)
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::rng::RkState;
use crate::common::rng::{GlibcRand, Lcg48};
use crate::common::strconv::c_strtol;
use crate::layout::neato::adjust::{
    AdjustAttrs, AdjustData, AdjustMode, AdjustNode, DFLT_MARGIN, graph_adjust_mode, sep_factor,
};
#[cfg(feature = "layout-elk-graph")]
use crate::layout::neato::elk_graph;
#[cfg(feature = "layout-elk-layered")]
use crate::layout::neato::elk_layered;
#[cfg(feature = "layout-elk-pack")]
use crate::layout::neato::elk_pack;
#[cfg(feature = "layout-fm3")]
use crate::layout::neato::fm3;
#[cfg(feature = "layout-force")]
use crate::layout::neato::force;
#[cfg(feature = "layout-structured")]
use crate::layout::neato::grid;
use crate::layout::neato::kk::{self, KkTables};
#[cfg(feature = "layout-stress-extra")]
use crate::layout::neato::maxent_stress;
#[cfg(feature = "layout-near")]
use crate::layout::neato::near;
#[cfg(feature = "layout-stress-extra")]
use crate::layout::neato::pivot_mds;
#[cfg(feature = "layout-d2-ports")]
use crate::layout::neato::ports;
#[cfg(feature = "layout-elk-graph")]
use crate::layout::neato::radial;
#[cfg(feature = "layout-tree-extra")]
use crate::layout::neato::radial_tree;
#[cfg(feature = "layout-structured")]
use crate::layout::neato::sequence;
#[cfg(feature = "layout-sequence2")]
use crate::layout::neato::sequence2;
use crate::layout::neato::state::{
    self, InitKind, MODE_D2_PORTS, MODE_DAGRE, MODE_ELK_BOX, MODE_ELK_FIXED, MODE_ELK_FORCE,
    MODE_ELK_LAYERED, MODE_ELK_MRTREE, MODE_ELK_RADIAL, MODE_ELK_RANDOM,
    MODE_ELK_RECTANGLE_PACKING, MODE_ELK_SPORE_COMPACTION, MODE_ELK_SPORE_OVERLAP, MODE_ELK_STRESS,
    MODE_FM3, MODE_FORCEATLAS2, MODE_GRID, MODE_HIER, MODE_IPSEP, MODE_KK, MODE_LINLOG, MODE_MAJOR,
    MODE_MAXENT_STRESS, MODE_NEAR, MODE_PIVOT_MDS, MODE_RADIAL_TREE, MODE_SEQUENCE, MODE_SEQUENCE2,
    MODE_SGD, MODE_STRIP_TREEMAP, MODE_TALA, MODE_TREE, MODEL_CIRCUIT, MODEL_MDS, MODEL_SHORTPATH,
    MODEL_SUBSET, NeatoState, Scope, graph_name, is_fixed, make_graph_data_scoped,
    scan_graph_mode_scoped, scope_graph_display_name,
};
use crate::layout::neato::stress::{NodeView, OPT_SMART_INIT, stress_majorization_kd_mkernel};
#[cfg(feature = "layout-treemap-extra")]
use crate::layout::neato::strip_treemap;
#[cfg(feature = "layout-tala")]
use crate::layout::neato::tala;
#[cfg(feature = "layout-tree")]
use crate::layout::neato::tree;
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
type Pt = (f64, f64);
const CC_PFX: &str = "_neato_cc";
const CL_OFFSET: i32 = 8;
pub(crate) use crate::common::rng::ProcessStreams;
#[allow(
    clippy::too_many_arguments,
    reason = "direct scaffold entry mirrors the scheduled phase arguments"
)]
fn scaffold_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    forced_mode: Option<i32>,
    overlap_default: Option<&'static str>,
    force_notranslate: bool,
) -> Result<(), LayoutFailure> {
    let mut streams = ProcessStreams::take_from(&mut ctx.process_streams);
    let r = neato_layout_inner(
        g,
        ctx,
        &mut streams,
        forced_mode,
        overlap_default,
        force_notranslate,
    );
    streams.store_to(&mut ctx.process_streams);
    r
}
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn neato_layout_direct(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    scaffold_direct(g, ctx, None, None, false)
}
pub(crate) fn neato_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::neato_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        neato_layout_direct(g, ctx)
    }
}
/// ForceAtlas2 engine: the neato scaffold with the ForceAtlas2 force model.
#[cfg(feature = "layout-force")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn forceatlas2_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    force_layout(g, ctx, MODE_FORCEATLAS2)
}
#[cfg(feature = "layout-force")]
pub(crate) fn forceatlas2_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::forceatlas2_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        forceatlas2_layout_direct(g, ctx)
    }
}
/// LinLog engine: the neato scaffold with the LinLog force model.
#[cfg(feature = "layout-force")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn linlog_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    force_layout(g, ctx, MODE_LINLOG)
}
#[cfg(feature = "layout-force")]
pub(crate) fn linlog_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::linlog_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        linlog_layout_direct(g, ctx)
    }
}
/// Grid engine: children are placed in a grid (d2 `d2grid` semantics).
#[cfg(feature = "layout-structured")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn grid_layout_direct(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // Grid cells are separated by the configured gaps already.
    let overlap_default = match g.attr(&[], AttrCat::Graph, "overlap") {
        Some(_) => None,
        None => Some("true"),
    };
    scaffold_direct(g, ctx, Some(MODE_GRID), overlap_default, false)
}
#[cfg(feature = "layout-structured")]
pub(crate) fn grid_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::grid_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        grid_layout_direct(g, ctx)
    }
}
/// ELK packing engines (box, fixed, random, SPOrE overlap/compaction,
/// rectangle packing): deterministic placement in the neato scaffold without
/// component splitting.
#[cfg(feature = "layout-elk-pack")]
fn elk_pack_layout(g: &mut Graph, ctx: &mut LayoutCtx, mode: i32) -> Result<(), LayoutFailure> {
    let overlap_default = match g.attr(&[], AttrCat::Graph, "overlap") {
        Some(_) => None,
        None => Some("true"),
    };
    scaffold_direct(g, ctx, Some(mode), overlap_default, false)
}
#[cfg(feature = "layout-elk-pack")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_box_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_layout(g, ctx, MODE_ELK_BOX)
}
#[cfg(feature = "layout-elk-pack")]
pub(crate) fn elk_box_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_box_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_box_layout_direct(g, ctx)
    }
}
#[cfg(feature = "layout-elk-pack")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_fixed_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_layout(g, ctx, MODE_ELK_FIXED)
}
#[cfg(feature = "layout-elk-pack")]
pub(crate) fn elk_fixed_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_fixed_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_fixed_layout_direct(g, ctx)
    }
}
#[cfg(feature = "layout-elk-pack")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_random_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_layout(g, ctx, MODE_ELK_RANDOM)
}
#[cfg(feature = "layout-elk-pack")]
pub(crate) fn elk_random_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_random_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_random_layout_direct(g, ctx)
    }
}
#[cfg(feature = "layout-elk-pack")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_spore_overlap_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_layout(g, ctx, MODE_ELK_SPORE_OVERLAP)
}
#[cfg(feature = "layout-elk-pack")]
pub(crate) fn elk_spore_overlap_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_spore_overlap_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_spore_overlap_layout_direct(g, ctx)
    }
}
#[cfg(feature = "layout-elk-pack")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_spore_compaction_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_layout(g, ctx, MODE_ELK_SPORE_COMPACTION)
}
#[cfg(feature = "layout-elk-pack")]
pub(crate) fn elk_spore_compaction_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_spore_compaction_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_spore_compaction_layout_direct(g, ctx)
    }
}
#[cfg(feature = "layout-elk-pack")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_rectangle_packing_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_pack_layout(g, ctx, MODE_ELK_RECTANGLE_PACKING)
}
#[cfg(feature = "layout-elk-pack")]
pub(crate) fn elk_rectangle_packing_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_rectangle_packing_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_rectangle_packing_layout_direct(g, ctx)
    }
}
/// Layered engine (ELK-style): milestone 1 maps direction and spacing onto
/// the dot layered pipeline; implemented in the dot module.
#[cfg(feature = "layout-layered")]
pub(crate) fn layered_engine(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::dot::schedule::layered_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::layout::dot::dotinit::layered_layout(g, ctx)
    }
}
/// Sequence engine: actors left to right, messages stacked downward
/// (d2 `d2sequence` subset); routes are supplied to the geometry stage.
#[cfg(feature = "layout-structured")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn sequence_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    // Supplied message routes replace the router; no overlap adjustment.
    let overlap_default = match g.attr(&[], AttrCat::Graph, "overlap") {
        Some(_) => None,
        None => Some("true"),
    };
    scaffold_direct(g, ctx, Some(MODE_SEQUENCE), overlap_default, false)
}
#[cfg(feature = "layout-structured")]
pub(crate) fn sequence_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::sequence_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        sequence_layout_direct(g, ctx)
    }
}
/// Extended sequence engine (d2 `d2sequence2` feature subset): concurrent
/// in-flight messages, interval brackets, inward lanes, lifetimes, overtaking,
/// captions, slanted edges, shared rows and width fitting.
#[cfg(feature = "layout-sequence2")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn sequence2_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap_default = match g.attr(&[], AttrCat::Graph, "overlap") {
        Some(_) => None,
        None => Some("true"),
    };
    scaffold_direct(g, ctx, Some(MODE_SEQUENCE2), overlap_default, false)
}
#[cfg(feature = "layout-sequence2")]
pub(crate) fn sequence2_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::sequence2_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        sequence2_layout_direct(g, ctx)
    }
}
/// Deterministic Fruchterman-Reingold force layout (elk.force).
#[cfg(feature = "layout-elk-graph")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_force_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_graph_layout(g, ctx, MODE_ELK_FORCE)
}
#[cfg(feature = "layout-elk-graph")]
pub(crate) fn elk_force_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_force_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_force_layout_direct(g, ctx)
    }
}
/// Stress majorization layout (elk.stress) on the neato MODE_MAJOR path.
#[cfg(feature = "layout-elk-graph")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_stress_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_graph_layout(g, ctx, MODE_ELK_STRESS)
}
#[cfg(feature = "layout-elk-graph")]
pub(crate) fn elk_stress_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_stress_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_stress_layout_direct(g, ctx)
    }
}
/// Radial BFS-ring layout around a root (elk.radial).
#[cfg(feature = "layout-elk-graph")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_radial_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_graph_layout(g, ctx, MODE_ELK_RADIAL)
}
#[cfg(feature = "layout-elk-graph")]
pub(crate) fn elk_radial_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_radial_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_radial_layout_direct(g, ctx)
    }
}
/// Multi-rooted forest tidy layout (elk.mrtree).
#[cfg(feature = "layout-elk-graph")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_mrtree_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    elk_graph_layout(g, ctx, MODE_ELK_MRTREE)
}
#[cfg(feature = "layout-elk-graph")]
pub(crate) fn elk_mrtree_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_mrtree_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_mrtree_layout_direct(g, ctx)
    }
}
#[cfg(feature = "layout-elk-graph")]
fn elk_graph_layout(g: &mut Graph, ctx: &mut LayoutCtx, mode: i32) -> Result<(), LayoutFailure> {
    // The placement engines (force/radial/mrtree) compute complete finite
    // geometry themselves, so graphviz's overlap=true freezes those positions
    // (no overlap adjust).  ELK stress runs stress majorization, which does
    // not guarantee separation, so its default is overlap=false (run the
    // overlap adjust); an explicit graph `overlap` attribute still wins.
    scaffold_direct(g, ctx, Some(mode), Some("true"), false)
}
/// Near engine: constant-near placement around the main graph's bounds
/// (d2 `d2near`).  Positions are complete; overlap adjustment is skipped.
#[cfg(feature = "layout-near")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn near_layout_direct(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    scaffold_direct(g, ctx, Some(MODE_NEAR), Some("true"), false)
}
#[cfg(feature = "layout-near")]
pub(crate) fn near_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::near_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        near_layout_direct(g, ctx)
    }
}
/// TALA engine (terrastruct/TALA plain-graph core): deterministic
/// per-seed placement, orthogonal routing and seed scoring.
#[cfg(feature = "layout-tala")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn tala_layout_direct(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // TALA computes complete finite geometry and supplies its own splines;
    // graphviz overlap=true freezes the computed positions (no adjustment).
    scaffold_direct(g, ctx, Some(MODE_TALA), Some("true"), false)
}
#[cfg(feature = "layout-tala")]
pub(crate) fn tala_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::tala_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        tala_layout_direct(g, ctx)
    }
}
/// ELK Layered engine (elkjs 0.12.0 semantics): independent five-phase
/// layered pipeline with ELK options and port constraints.
#[cfg(feature = "layout-elk-layered")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn elk_layered_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    scaffold_direct(g, ctx, Some(MODE_ELK_LAYERED), Some("true"), false)
}
#[cfg(feature = "layout-elk-layered")]
pub(crate) fn elk_layered_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::elk_layered_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        elk_layered_layout_direct(g, ctx)
    }
}
/// Dagre 3.1.1 engine: complete geometry computed by the dagre pipeline;
/// routes and labels are supplied and graphviz's overlap adjustment is
/// disabled (overlap=true).
#[cfg(feature = "layout-dagre")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn dagre_layout_direct(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    scaffold_direct(g, ctx, Some(MODE_DAGRE), Some("true"), true)
}
#[cfg(feature = "layout-dagre")]
pub(crate) fn dagre_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::dagre_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        dagre_layout_direct(g, ctx)
    }
}

#[cfg(feature = "layout-dagre")]
pub(crate) fn dagre_post_fixups(g: &mut Graph, ctx: &mut LayoutCtx) {
    if let Some(pending) = ctx.take_pending_edge_labels() {
        for (ei, pos) in pending.into_iter().enumerate() {
            let Some(pos) = pos else { continue };
            if ei >= g.layout.edge_label_pos.len() {
                continue;
            }
            if g.layout.edge_label_pos[ei].is_none() {
                g.layout.edge_label_pos[ei] = Some(pos);
            }
            if ei < g.layout.edge_label_set.len() {
                g.layout.edge_label_set[ei] = true;
            }
        }
    }
    // The neato scaffold publishes supplied splines with an empty bbox; keep
    // the spline bounding box in sync with its points.
    for spline in g.layout.splines.iter_mut().flatten() {
        let mut lo = (f64::MAX, f64::MAX);
        let mut hi = (f64::MIN, f64::MIN);
        for bez in &spline.list {
            for p in &bez.list {
                lo = (lo.0.min(p.0), lo.1.min(p.1));
                hi = (hi.0.max(p.0), hi.1.max(p.1));
            }
        }
        if lo.0 <= hi.0 {
            spline.bb = (lo, hi);
        }
    }
}
/// d2 port-aware layout/routing engine (d2ports + talapaint helpers):
/// computes complete geometry and supplies splines/labels itself.
#[cfg(feature = "layout-d2-ports")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn d2_ports_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    scaffold_direct(g, ctx, Some(MODE_D2_PORTS), Some("true"), false)
}
#[cfg(feature = "layout-d2-ports")]
pub(crate) fn d2_ports_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::d2_ports_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        d2_ports_layout_direct(g, ctx)
    }
}
/// Tidy tree engine (Buchheim-Juenger-Leipert): requires a tree input.
#[cfg(feature = "layout-tree")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn tree_layout_direct(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // The tidy placement already separates subtrees by their contours;
    // graphviz's `overlap=true` means no adjustment, so that is the default.
    let overlap_default = match g.attr(&[], AttrCat::Graph, "overlap") {
        Some(_) => None,
        None => Some("true"),
    };
    scaffold_direct(g, ctx, Some(MODE_TREE), overlap_default, false)
}
#[cfg(feature = "layout-tree")]
pub(crate) fn tree_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::tree_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        tree_layout_direct(g, ctx)
    }
}
#[cfg(feature = "layout-force")]
fn force_layout(g: &mut Graph, ctx: &mut LayoutCtx, mode: i32) -> Result<(), LayoutFailure> {
    // `prevent_overlap` is the registry option; overlap=false turns off the
    // engine's post-layout overlap removal, matching the neato `overlap`
    // attribute the rest of the scaffold reads.
    // `prevent_overlap` defaults to true, which is graphviz's `overlap=false`
    // (run overlap removal); an explicit `overlap` graph attribute wins.
    let overlap_default = prevent_overlap_default(g);
    scaffold_direct(g, ctx, Some(mode), Some(overlap_default), false)
}
/// Shared overlap default for the extra force/stress engines: the registry
/// option `prevent_overlap` defaults to true, which corresponds to running
/// the overlap adjustment (graphviz `overlap=false`); an explicit graph
/// `overlap` attribute still wins.
#[cfg(any(
    feature = "layout-force",
    feature = "layout-stress-extra",
    feature = "layout-fm3"
))]
pub(crate) fn prevent_overlap_default(g: &Graph) -> &'static str {
    let prevent_overlap = match g.attr(&[], AttrCat::Graph, "prevent_overlap") {
        Some(v) => crate::common::map_bool(v),
        None => true,
    };
    if prevent_overlap { "false" } else { "true" }
}
/// PivotMDS stress-MDS engine (landmark distance embedding).
#[cfg(feature = "layout-stress-extra")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn pivot_mds_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap = prevent_overlap_default(g);
    scaffold_direct(g, ctx, Some(MODE_PIVOT_MDS), Some(overlap), false)
}
#[cfg(feature = "layout-stress-extra")]
pub(crate) fn pivot_mds_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::pivot_mds_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        pivot_mds_layout_direct(g, ctx)
    }
}
/// Maxent-stress engine (stress majorization + entropy repulsion).
#[cfg(feature = "layout-stress-extra")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn maxent_stress_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap = prevent_overlap_default(g);
    scaffold_direct(g, ctx, Some(MODE_MAXENT_STRESS), Some(overlap), false)
}
#[cfg(feature = "layout-stress-extra")]
pub(crate) fn maxent_stress_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::maxent_stress_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        maxent_stress_layout_direct(g, ctx)
    }
}
/// Polar tidy radial tree engine; requires a tree per component.
#[cfg(feature = "layout-tree-extra")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn radial_tree_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let overlap_default = match g.attr(&[], AttrCat::Graph, "overlap") {
        Some(_) => None,
        None => Some("true"),
    };
    scaffold_direct(g, ctx, Some(MODE_RADIAL_TREE), overlap_default, false)
}
#[cfg(feature = "layout-tree-extra")]
pub(crate) fn radial_tree_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::radial_tree_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        radial_tree_layout_direct(g, ctx)
    }
}
/// Strip treemap engine: precomputes cell boxes, publishes them as node
/// width/height (fixed size) before the scaffold measures nodes, and places
/// node centres in the neato pass.
#[cfg(feature = "layout-treemap-extra")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn strip_treemap_layout_direct(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    scaffold_direct(g, ctx, Some(MODE_STRIP_TREEMAP), Some("true"), false)
}
#[cfg(feature = "layout-treemap-extra")]
pub(crate) fn strip_treemap_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::strip_treemap_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        strip_treemap_layout_direct(g, ctx)
    }
}
/// FM3 multilevel force-directed engine.
#[cfg(feature = "layout-fm3")]
#[allow(
    dead_code,
    reason = "direct phase entry used by the wasm path and schedule equivalence gates"
)]
pub(crate) fn fm3_layout_direct(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let overlap = prevent_overlap_default(g);
    scaffold_direct(g, ctx, Some(MODE_FM3), Some(overlap), false)
}
#[cfg(feature = "layout-fm3")]
pub(crate) fn fm3_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::layout::neato::schedule::fm3_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        fm3_layout_direct(g, ctx)
    }
}
#[derive(Default)]
pub(crate) struct PortEndHooks {
    old_ctx: Option<Option<Vec<(String, String)>>>,
    restore_attrs: Option<Vec<(String, String)>>,
}
impl PortEndHooks {
    #[cfg(feature = "layout-elk-layered")]
    fn strip_elk_layered(&mut self, g: &mut Graph, ctx: &mut LayoutCtx) {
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
        self.old_ctx = Some(ctx.port_ends.replace(ends.clone()));
        self.restore_attrs = Some(ends);
    }
    #[cfg(feature = "layout-d2-ports")]
    fn strip_d2_ports(&mut self, g: &mut Graph, ctx: &mut LayoutCtx) {
        let ends: Vec<(String, String)> = g
            .edges
            .iter()
            .map(|e| {
                (
                    e.attrs.get("tailport").unwrap_or("").to_string(),
                    e.attrs.get("headport").unwrap_or("").to_string(),
                )
            })
            .collect();
        let has_any = ends.iter().any(|(t, h)| !t.is_empty() || !h.is_empty());
        if has_any {
            for ei in 0..g.edges.len() {
                g.set_edge_attr(&[], ei, "tailport", "");
                g.set_edge_attr(&[], ei, "headport", "");
            }
            self.old_ctx = Some(ctx.port_ends.replace(ends.clone()));
            self.restore_attrs = Some(ends);
        } else {
            self.old_ctx = Some(ctx.port_ends.take());
        }
    }
    pub(crate) fn restore(&mut self, g: &mut Graph, ctx: &mut LayoutCtx) {
        if let Some(old) = self.old_ctx.take() {
            ctx.port_ends = old;
        }
        if let Some(ends) = self.restore_attrs.take() {
            for (ei, (t, h)) in ends.into_iter().enumerate() {
                g.set_edge_attr(&[], ei, "tailport", &t);
                g.set_edge_attr(&[], ei, "headport", &h);
            }
        }
    }
    fn is_active(&self) -> bool {
        self.old_ctx.is_some() || self.restore_attrs.is_some()
    }
}

pub(crate) struct ScaffoldPreHooks {
    pub port_ends: PortEndHooks,
    auto_notranslate: bool,
    #[cfg(feature = "layout-tala")]
    tala_tween: Option<(tala::TweenRequest, Option<tala::PrevGeometry>)>,
}

impl ScaffoldPreHooks {
    fn empty() -> Self {
        ScaffoldPreHooks {
            port_ends: PortEndHooks::default(),
            auto_notranslate: false,
            #[cfg(feature = "layout-tala")]
            tala_tween: None,
        }
    }
}

#[allow(
    unused_mut,
    unused_variables,
    reason = "the pre-hook body is gated by optional engine features"
)]
pub(crate) fn scaffold_pre_hooks(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    forced_mode: Option<i32>,
) -> Result<ScaffoldPreHooks, LayoutFailure> {
    let mut hooks = ScaffoldPreHooks::empty();
    #[cfg(feature = "layout-tala")]
    if forced_mode == Some(MODE_TALA) {
        tala::prepare_tala_shapes(g);
        let tween = tala::tween_request(g)?;
        let prev = match tween {
            Some(_) => Some(tala::capture_previous_geometry(g)?),
            None => None,
        };
        hooks.auto_notranslate = tala::continuity_notranslate(g);
        hooks.tala_tween = tween.map(|req| (req, prev));
    }
    #[cfg(feature = "layout-treemap-extra")]
    if forced_mode == Some(MODE_STRIP_TREEMAP) {
        strip_treemap::prepare_cells(g)?;
    }
    #[cfg(feature = "layout-elk-layered")]
    if forced_mode == Some(MODE_ELK_LAYERED) {
        hooks.port_ends.strip_elk_layered(g, ctx);
    }
    #[cfg(feature = "layout-d2-ports")]
    if forced_mode == Some(MODE_D2_PORTS) {
        hooks.port_ends.strip_d2_ports(g, ctx);
    }
    Ok(hooks)
}

pub(crate) fn restore_scaffold_hooks(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    data: &mut NeatoLayoutData,
) {
    if data.pre_hooks.port_ends.is_active() {
        data.pre_hooks.port_ends.restore(g, ctx);
    }
}

pub(crate) struct NeatoLayoutData {
    pub no_translate: bool,
    pub ndim: usize,
    pub edge_type: u16,
    st0: Option<NodeInit>,
    pub router_tables: crate::layout::neato::router::RouterTables,
    pub coords: Vec<Pt>,
    pub layout_mode: i32,
    pub model: i32,
    am: Option<AdjustData>,
    pub pack: i32,
    pub pinfo: crate::layout::support::pack::PackInfo,
    pub outcomes: Vec<GeometryOutcome>,
    pub pos_inches: Vec<Vec<f64>>,
    pub cluster_paths: Vec<Vec<usize>>,
    pub(crate) pre_hooks: ScaffoldPreHooks,
}

pub(crate) fn neato_prepare(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    forced_mode: Option<i32>,
    overlap_default: Option<&'static str>,
    force_notranslate: bool,
) -> Result<NeatoLayoutData, LayoutFailure> {
    let mut hooks = scaffold_pre_hooks(g, ctx, forced_mode)?;
    match neato_prepare_body(
        g,
        ctx,
        streams,
        forced_mode,
        overlap_default,
        force_notranslate,
        &hooks,
    ) {
        Ok(mut data) => {
            data.pre_hooks = hooks;
            Ok(data)
        }
        Err(err) => {
            hooks.port_ends.restore(g, ctx);
            Err(err)
        }
    }
}

fn neato_prepare_body(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    forced_mode: Option<i32>,
    overlap_default: Option<&'static str>,
    force_notranslate: bool,
    pre_hooks: &ScaffoldPreHooks,
) -> Result<NeatoLayoutData, LayoutFailure> {
    crate::common::shape::text::note_graph_label_metrics(g);
    let no_translate = force_notranslate
        || pre_hooks.auto_notranslate
        || match g.attr(&[], AttrCat::Graph, "notranslate") {
            Some(v) => crate::common::map_bool(v),
            None => false,
        };
    let psi = state::get_inputscale(g, ctx.psinputscale);
    let (ndim, _odim, edge_type) = state::neato_init_graph(g);
    g.layout.ndim = ndim;
    let (st0, bad_pos) = init_node_edge(g, ndim, psi, streams);
    let mut router_tables =
        crate::layout::neato::router::RouterTables::build(g, &mut ctx.diagnostics);
    for (name, raw) in bad_pos {
        record_diag(
            ctx,
            DiagLevel::Err,
            format!("node {name}, position {raw}, expected two doubles\n"),
        );
    }
    router_tables.init_edge_records(g, &mut ctx.diagnostics);
    let coords: Vec<Pt> = (0..g.iter_nodes().count()).map_collect(|_| (0.0, 0.0));
    // A stale hand-off from an aborted previous layout must not leak in.
    let _ = ctx.take_supplied_routes();
    let layout_mode = forced_mode.unwrap_or_else(|| neato_mode(g, ctx));
    let mut sink: Vec<(DiagLevel, String)> = Vec::new();
    let am = graph_adjust_mode(
        g,
        g.attr(&[], AttrCat::Graph, "overlap"),
        overlap_default,
        &mut sink,
    );
    for (level, text) in sink {
        record_diag(ctx, level, text);
    }
    let model = neato_model(g, ctx);
    let mut pinfo = crate::layout::support::pack::PackInfo::default();
    let pmode = get_pack_mode_info(g, &mut pinfo);
    let mut pack = get_pack(g);
    if pmode == crate::layout::support::pack::PackMode::Undef {
        // Grid layout arranges the graph's children as one grid; splitting
        // into connected components (and packing them) would break it.
        if pack < 0
            && layout_mode != MODE_KK
            && !matches!(
                layout_mode,
                MODE_GRID
                    | MODE_SEQUENCE
                    | MODE_SEQUENCE2
                    | MODE_TALA
                    | MODE_ELK_LAYERED
                    | MODE_DAGRE
                    | MODE_D2_PORTS
                    | MODE_NEAR
                    | MODE_ELK_MRTREE
                    | MODE_ELK_FORCE
                    | MODE_ELK_STRESS
                    | MODE_ELK_RADIAL
                    | MODE_ELK_BOX
                    | MODE_ELK_FIXED
                    | MODE_ELK_RANDOM
                    | MODE_ELK_SPORE_OVERLAP
                    | MODE_ELK_SPORE_COMPACTION
                    | MODE_ELK_RECTANGLE_PACKING
                    | MODE_STRIP_TREEMAP
            )
        {
            pack = CL_OFFSET;
        }
        pinfo.mode = crate::layout::support::pack::PackMode::Node;
    } else if pack < 0 {
        pack = CL_OFFSET;
    }
    Ok(NeatoLayoutData {
        no_translate,
        ndim,
        edge_type,
        st0: Some(st0),
        router_tables,
        coords,
        layout_mode,
        model,
        am: Some(am),
        pack,
        pinfo,
        outcomes: Vec::new(),
        pos_inches: Vec::new(),
        cluster_paths: Vec::new(),
        pre_hooks: ScaffoldPreHooks::empty(),
    })
}

pub(crate) fn neato_layout_core(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    data: &mut NeatoLayoutData,
) -> Result<(), LayoutFailure> {
    let st0 = data.st0.take().expect("neato prepare ran before layout");
    let am = data.am.take().expect("neato prepare ran before layout");
    let NeatoLayoutData {
        no_translate,
        ndim,
        edge_type,
        router_tables,
        coords,
        layout_mode,
        model,
        pack,
        pinfo,
        outcomes,
        pos_inches,
        cluster_paths,
        ..
    } = data;
    let paths = if *pack >= 0 {
        pack_path(
            g,
            ctx,
            streams,
            *layout_mode,
            *model,
            &am,
            pinfo,
            *pack,
            *no_translate,
            *ndim,
            st0,
            router_tables,
            coords,
            *edge_type,
            outcomes,
            pos_inches,
        )?
    } else {
        single_path(
            g,
            ctx,
            streams,
            *layout_mode,
            *model,
            &am,
            *no_translate,
            *ndim,
            st0,
            router_tables,
            coords,
            *edge_type,
            outcomes,
        )?;
        Vec::new()
    };
    cluster_paths.clone_from(&paths);
    Ok(())
}

pub(crate) fn neato_postprocess_phase(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    data: &NeatoLayoutData,
) -> Result<NeatoPostState, LayoutFailure> {
    let single_outcome = data.outcomes.first().cloned();
    postprocess_state(
        g,
        ctx,
        !data.no_translate,
        data.edge_type,
        single_outcome.as_ref(),
        &data.coords,
        &data.router_tables,
        &data.outcomes,
        &data.cluster_paths,
        &data.pos_inches,
    )
}

pub(crate) fn neato_publish(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    data: &mut NeatoLayoutData,
    post: &NeatoPostState,
) -> Result<(), LayoutFailure> {
    publish_post_state(g, &data.router_tables, post);
    #[cfg(feature = "layout-d2-ports")]
    crate::layout::neato::ports::clear_paint_hidden_layout(g);
    data.pre_hooks.port_ends.restore(g, ctx);
    #[cfg(feature = "layout-dagre")]
    if data.layout_mode == MODE_DAGRE {
        dagre_post_fixups(g, ctx);
    }
    #[cfg(feature = "layout-tala")]
    if data.layout_mode == MODE_TALA {
        if let Some((req, prev)) = data.pre_hooks.tala_tween.take()
            && let Some(prev) = prev.as_ref()
        {
            tala::apply_saved_tween(g, prev, req)?;
        }
        tala::publish_tala_geometry(g);
    }
    Ok(())
}

pub(crate) fn cleanup_scaffold_failure(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    forced_mode: Option<i32>,
    data: &mut NeatoLayoutData,
) {
    restore_scaffold_hooks(g, ctx, data);
    #[cfg(feature = "layout-dagre")]
    if forced_mode == Some(MODE_DAGRE) {
        let _ = ctx.take_pending_edge_labels();
    }
}

fn neato_layout_inner(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    forced_mode: Option<i32>,
    overlap_default: Option<&'static str>,
    force_notranslate: bool,
) -> Result<(), LayoutFailure> {
    let mut data = neato_prepare(
        g,
        ctx,
        streams,
        forced_mode,
        overlap_default,
        force_notranslate,
    )?;
    if let Err(err) = neato_layout_core(g, ctx, streams, &mut data) {
        cleanup_scaffold_failure(g, ctx, forced_mode, &mut data);
        return Err(err);
    }
    let post = match neato_postprocess_phase(g, ctx, &data) {
        Ok(post) => post,
        Err(err) => {
            cleanup_scaffold_failure(g, ctx, forced_mode, &mut data);
            return Err(err);
        }
    };
    if let Err(err) = neato_publish(g, ctx, &mut data, &post) {
        cleanup_scaffold_failure(g, ctx, forced_mode, &mut data);
        return Err(err);
    }
    let _ = &data.outcomes;
    Ok(())
}
pub(crate) struct NodeInit {
    pub pos: Vec<Vec<f64>>,
    pub z: Vec<f64>,
    pub pins: Vec<u8>,
}
fn init_node_edge(
    g: &mut Graph,
    ndim: usize,
    psi: f64,
    streams: &mut ProcessStreams,
) -> (NodeInit, Vec<(String, String)>) {
    let n_pos_declared = g.attr_def(&[], AttrCat::Node, "pos").is_some();
    let n_pin_declared = g.attr_def(&[], AttrCat::Node, "pin").is_some();
    let _ = (n_pos_declared, n_pin_declared);
    let n_g = g.iter_nodes().count();
    let mut pos = vec![vec![0.0f64; ndim.max(2)]; n_g];
    let mut z = vec![0.0f64; n_g];
    let mut pins = vec![0u8; n_g];
    let mut bad_pos: Vec<(String, String)> = Vec::new();
    for id in 0..n_g {
        match state::user_pos(g, id, ndim, psi, n_g, &mut streams.drand48) {
            state::UserPos::Absent => {}
            state::UserPos::Parsed { pos: p, z: zv, pin } => {
                pos[id][0] = p[0];
                pos[id][1] = p[1];
                if ndim > 2 {
                    pos[id][2] = zv;
                }
                z[id] = zv;
                pins[id] = pin;
            }
            state::UserPos::Error { name, raw } => {
                bad_pos.push((name, raw));
            }
        }
    }
    (NodeInit { pos, z, pins }, bad_pos)
}
fn record_diag(ctx: &mut LayoutCtx, level: DiagLevel, text: String) {
    ctx.diagnostics.record(level, text);
}
fn record_prev_diag(ctx: &mut LayoutCtx, text: &str) {
    ctx.diagnostics.record_prev(text);
}
pub(crate) fn neato_mode(g: &Graph, ctx: &mut LayoutCtx) -> i32 {
    let mut mode = MODE_MAJOR;
    if let Some(str) = g.attr(&[], AttrCat::Graph, "mode") {
        if !str.is_empty() {
            mode = match str {
                "KK" => MODE_KK,
                "major" => MODE_MAJOR,
                "sgd" => MODE_SGD,
                "hier" => MODE_HIER,
                "ipsep" => MODE_IPSEP,
                _ => {
                    record_diag(
                        ctx,
                        DiagLevel::Warn,
                        format!(
                            "Illegal value {str} for attribute \"mode\" in graph {} - ignored\n",
                            graph_name(g)
                        ),
                    );
                    MODE_MAJOR
                }
            };
        }
    }
    mode
}
pub(crate) fn neato_model(g: &Graph, ctx: &mut LayoutCtx) -> i32 {
    let p = g.attr(&[], AttrCat::Graph, "model");
    let Some(p) = p else { return MODEL_SHORTPATH };
    if p.is_empty() {
        return MODEL_SHORTPATH;
    }
    match p {
        "circuit" => MODEL_CIRCUIT,
        "subset" => MODEL_SUBSET,
        "shortpath" => MODEL_SHORTPATH,
        "mds" => {
            if g.attr_def(&[], AttrCat::Edge, "len").is_some() {
                MODEL_MDS
            } else {
                record_diag(
                    ctx,
                    DiagLevel::Warn,
                    format!(
                        "edges in graph {} have no len attribute. Hence, the mds model\n",
                        graph_name(g)
                    ),
                );
                record_prev_diag(
                    ctx,
                    "is inappropriate. Reverting to the shortest path model.\n",
                );
                MODEL_SHORTPATH
            }
        }
        _ => {
            record_diag(
                ctx,
                DiagLevel::Warn,
                format!(
                    "Unknown value {p} for attribute \"model\" in graph {} - ignored\n",
                    graph_name(g)
                ),
            );
            MODEL_SHORTPATH
        }
    }
}
pub(crate) fn get_pack_mode_info(
    g: &Graph,
    pinfo: &mut crate::layout::support::pack::PackInfo,
) -> crate::layout::support::pack::PackMode {
    crate::layout::support::pack::parse_pack_mode_info(
        g.attr(&[], AttrCat::Graph, "packmode"),
        crate::layout::support::pack::PackMode::Undef,
        pinfo,
    )
}
fn get_pack(g: &Graph) -> i32 {
    let Some(p) = g.attr(&[], AttrCat::Graph, "pack") else {
        return -1;
    };
    crate::layout::support::pack::get_pack_from_attr(Some(p), -1, CL_OFFSET)
}
pub(crate) fn set_seed(g: &mut Graph, dflt: InitKind) -> (InitKind, i64, bool) {
    let raw = g.attr(&[], AttrCat::Graph, "start");
    let Some(p) = raw else {
        return (dflt, 1, false);
    };
    if p.is_empty() {
        return (dflt, 1, false);
    }
    let mut init = dflt;
    let mut rest: &str = &p;
    let b = rest.as_bytes();
    if b[0].is_ascii_alphabetic() {
        if rest.starts_with("self") {
            init = InitKind::Self_;
            rest = &rest[4..];
        } else if rest.starts_with("regular") {
            init = InitKind::Regular;
            rest = &rest[7..];
        } else if rest.starts_with("random") {
            init = InitKind::Random;
            rest = &rest[6..];
        } else {
            init = dflt;
        }
    } else if b[0].is_ascii_digit() {
        init = InitKind::Random;
    }
    let mut seed = 1i64;
    let mut time_seeded = false;
    if init == InitKind::Random {
        let head_digit = rest.as_bytes().first().is_some_and(|c| c.is_ascii_digit());
        let parsed = head_digit.then(|| c_strtol(rest)).flatten();
        match parsed {
            Some(v) => seed = v,
            None => {
                seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                g.set_attr(&[], AttrCat::Graph, "start", &seed.to_string());
                time_seeded = true;
            }
        }
    }
    (init, seed, time_seeded)
}
pub(crate) fn check_exp(g: &Graph, ctx: &mut LayoutCtx) -> i32 {
    let mut exp = late_int_graph(g, "stresswt", 2, 0);
    if exp == 0 || exp > 2 {
        record_diag(
            ctx,
            DiagLevel::Warn,
            "stresswt attribute value must be 1 or 2 - ignoring\n".to_string(),
        );
        exp = 2;
    }
    exp
}
pub(crate) fn late_int_graph(g: &Graph, name: &str, dflt: i32, min: i32) -> i32 {
    let raw = match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => raw,
        _ => return dflt,
    };
    match c_strtol(&raw) {
        Some(v) => {
            let v = if v > i32::MAX as i64 {
                i32::MAX
            } else {
                v as i32
            };
            if v < min { min } else { v }
        }
        None => dflt,
    }
}
pub(crate) fn init_regular(
    g: &Graph,
    scope: &Scope,
    n_g: usize,
    ndim: usize,
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &mut [u8],
    streams: &mut ProcessStreams,
) {
    let mut a = 0.0f64;
    let da = 2.0 * std::f64::consts::PI / n_g as f64;
    for (i, _) in scope.nodes(g).iter().enumerate() {
        pos_by_id[i][0] = n_g as f64 * state::SPRING_COEFF * a.cos();
        pos_by_id[i][1] = n_g as f64 * state::SPRING_COEFF * a.sin();
        pins_by_id[i] = state::P_SET;
        if ndim > 2 {
            kk::jitter3d(&mut pos_by_id[i], n_g, ndim, &mut streams.drand48);
        }
        a += da;
    }
}
pub(crate) struct StartOut {
    pub init: InitKind,
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub time_seeded: bool,
}
pub(crate) fn check_start(
    g: &mut Graph,
    scope: &Scope,
    n_g: usize,
    ndim: usize,
    dflt: InitKind,
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &mut [u8],
    streams: &mut ProcessStreams,
    ctx: &mut LayoutCtx,
) -> StartOut {
    let (init, seed, time_seeded) = set_seed(g, dflt);
    if g.attr_def(&[], AttrCat::Node, "pos").is_some() && init != InitKind::Random {
        record_diag(
            ctx,
            DiagLevel::Warn,
            "node positions are ignored unless start=random\n".to_string(),
        );
    }
    if init == InitKind::Regular {
        init_regular(g, scope, n_g, ndim, pos_by_id, pins_by_id, streams);
    }
    streams.drand48 = Lcg48::new(seed);
    StartOut { init, time_seeded }
}
pub(crate) fn neato_layout_component(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    scope: Scope,
    layout_mode: i32,
    model: i32,
    #[allow(
        unused_variables,
        reason = "the W5b dispatch arm's adjust view (dead under the boundary)"
    )]
    am: &AdjustData,
    ndim: usize,
    st0: &mut NodeInit,
    st: &mut NeatoState,
    #[allow(
        unused_variables,
        reason = "only opt-in structured/ELK modes use the router tables"
    )]
    tables: &crate::layout::neato::router::RouterTables,
) -> Result<(), LayoutFailure> {
    let maxiter = match g.attr(&[], AttrCat::Graph, "maxiter") {
        Some(s) => atoi(&s),
        None => match layout_mode {
            MODE_MAJOR => {
                if g.attr_def(&[], AttrCat::Graph, "elk.stress.iterations")
                    .is_some()
                {
                    late_int_graph(g, "elk.stress.iterations", state::DFLT_ITERATIONS, 0)
                } else {
                    state::DFLT_ITERATIONS
                }
            }
            MODE_SGD => 30,
            MODE_FORCEATLAS2 | MODE_LINLOG => late_int_graph(g, "iterations", 300, 0),
            MODE_ELK_FORCE => {
                if g.attr_def(&[], AttrCat::Graph, "iterations").is_some() {
                    late_int_graph(g, "iterations", 300, 0)
                } else {
                    late_int_graph(g, "elk.force.iterations", 300, 0)
                }
            }
            MODE_ELK_STRESS
            | MODE_TREE
            | MODE_GRID
            | MODE_SEQUENCE
            | MODE_SEQUENCE2
            | MODE_TALA
            | MODE_ELK_LAYERED
            | MODE_DAGRE
            | MODE_D2_PORTS
            | MODE_NEAR
            | MODE_ELK_RADIAL
            | MODE_ELK_MRTREE
            | MODE_ELK_BOX
            | MODE_ELK_FIXED
            | MODE_ELK_RANDOM
            | MODE_ELK_SPORE_OVERLAP
            | MODE_ELK_SPORE_COMPACTION
            | MODE_ELK_RECTANGLE_PACKING
            | MODE_PIVOT_MDS
            | MODE_MAXENT_STRESS
            | MODE_RADIAL_TREE
            | MODE_STRIP_TREEMAP
            | MODE_FM3 => 1,
            _ => 100 * g.iter_local_nodes(&scope.path).count() as i32,
        },
    };
    let mut scope = scope;
    let scan = scan_graph_mode_scoped(
        g,
        &mut scope,
        st,
        layout_mode,
        ndim,
        ctx.reduce,
        &mut ctx.diagnostics,
    );
    let n_g = scan.n_v;
    let nlist = scan.nlist;
    st.edge_dist = scan.edge_dist;
    if maxiter < 0
        || (n_g < 2
            && !matches!(
                layout_mode,
                MODE_TREE
                    | MODE_GRID
                    | MODE_SEQUENCE
                    | MODE_SEQUENCE2
                    | MODE_TALA
                    | MODE_ELK_LAYERED
                    | MODE_DAGRE
                    | MODE_D2_PORTS
                    | MODE_NEAR
                    | MODE_ELK_RADIAL
                    | MODE_ELK_MRTREE
                    | MODE_ELK_STRESS
                    | MODE_ELK_BOX
                    | MODE_ELK_FIXED
                    | MODE_ELK_RANDOM
                    | MODE_ELK_SPORE_OVERLAP
                    | MODE_ELK_SPORE_COMPACTION
                    | MODE_ELK_RECTANGLE_PACKING
                    | MODE_PIVOT_MDS
                    | MODE_MAXENT_STRESS
                    | MODE_RADIAL_TREE
                    | MODE_STRIP_TREEMAP
                    | MODE_FM3
            ))
    {
        return Ok(());
    }
    let mut pos_by_id: Vec<Vec<f64>> = nlist.iter().map_collect(|&n| st0.pos[n].clone());
    let mut pins_by_id: Vec<u8> = nlist.iter().map_collect(|&n| st0.pins[n]);
    match layout_mode {
        MODE_KK => kk_neato(
            g,
            ctx,
            streams,
            &scope,
            model,
            maxiter,
            ndim,
            n_g,
            &nlist,
            scan.kk,
            &mut pos_by_id,
            &mut pins_by_id,
            st,
        )?,
        MODE_SGD => sgd_layout(
            g,
            ctx,
            streams,
            &scope,
            model,
            maxiter,
            n_g,
            &nlist,
            &mut pos_by_id,
            &mut pins_by_id,
            st,
        )?,
        #[cfg(feature = "layout-tree")]
        MODE_TREE => tree::tidy_tree(g, &scope, &nlist, &mut pos_by_id)?,
        #[cfg(feature = "layout-structured")]
        MODE_GRID => grid::grid_solve(g, tables, &nlist, &mut pos_by_id, ctx)?,
        #[cfg(feature = "layout-structured")]
        MODE_SEQUENCE => sequence::sequence_solve(g, tables, &nlist, &mut pos_by_id, ctx)?,
        #[cfg(feature = "layout-sequence2")]
        MODE_SEQUENCE2 => sequence2::sequence2_solve(g, tables, &nlist, &mut pos_by_id, ctx)?,
        #[cfg(feature = "layout-tala")]
        MODE_TALA => tala::tala_solve(g, tables, &nlist, &mut pos_by_id, ctx)?,
        #[cfg(feature = "layout-elk-layered")]
        MODE_ELK_LAYERED => {
            let port_ends = ctx.port_ends.clone();
            elk_layered::solve(g, tables, &nlist, &mut pos_by_id, port_ends.as_deref(), ctx)?
        }
        #[cfg(feature = "layout-dagre")]
        MODE_DAGRE => crate::layout::dagre::dagre_solve(g, tables, &nlist, &mut pos_by_id, ctx)?,
        #[cfg(feature = "layout-d2-ports")]
        MODE_D2_PORTS => {
            let port_ends = ctx.port_ends.clone();
            ports::d2_ports_solve(g, tables, &nlist, &mut pos_by_id, port_ends.as_deref(), ctx)?
        }
        #[cfg(feature = "layout-near")]
        MODE_NEAR => near::near_solve(g, tables, &nlist, &mut pos_by_id)?,
        #[cfg(feature = "layout-elk-pack")]
        MODE_ELK_BOX
        | MODE_ELK_FIXED
        | MODE_ELK_RANDOM
        | MODE_ELK_SPORE_OVERLAP
        | MODE_ELK_SPORE_COMPACTION
        | MODE_ELK_RECTANGLE_PACKING => {
            elk_pack::solve(g, &scope, layout_mode, &nlist, &mut pos_by_id, ctx)?
        }
        #[cfg(feature = "layout-elk-graph")]
        MODE_ELK_RADIAL => radial::radial_layout(g, &scope, &nlist, &mut pos_by_id, ctx)?,
        #[cfg(feature = "layout-elk-graph")]
        MODE_ELK_MRTREE => crate::layout::neato::elk_mrtree::solve(g, &nlist, &mut pos_by_id, ctx)?,
        #[cfg(feature = "layout-elk-graph")]
        MODE_ELK_FORCE => elk_graph::solve_force(g, &nlist, &mut pos_by_id, ctx)?,
        #[cfg(feature = "layout-elk-graph")]
        MODE_ELK_STRESS => elk_graph::solve_stress(g, &nlist, &mut pos_by_id, ctx)?,
        #[cfg(feature = "layout-stress-extra")]
        MODE_PIVOT_MDS => pivot_mds::pivot_mds_solve(g, &scope, &nlist, &mut pos_by_id)?,
        #[cfg(feature = "layout-stress-extra")]
        MODE_MAXENT_STRESS => {
            maxent_stress::maxent_stress_solve(g, &scope, &nlist, &mut pos_by_id)?
        }
        #[cfg(feature = "layout-tree-extra")]
        MODE_RADIAL_TREE => radial_tree::radial_tree_solve(g, &scope, &nlist, &mut pos_by_id)?,
        #[cfg(feature = "layout-treemap-extra")]
        MODE_STRIP_TREEMAP => {
            strip_treemap::strip_treemap_solve(g, &scope, &nlist, &mut pos_by_id)?
        }
        #[cfg(feature = "layout-fm3")]
        MODE_FM3 => fm3::fm3_solve(g, &scope, &nlist, &mut pos_by_id)?,
        #[cfg(feature = "layout-force")]
        MODE_FORCEATLAS2 | MODE_LINLOG => force::solve(
            g,
            ctx,
            &scope,
            layout_mode,
            maxiter,
            n_g,
            &nlist,
            &mut pos_by_id,
            &mut pins_by_id,
            streams,
        )?,
        _ => majorization(
            g,
            ctx,
            streams,
            &scope,
            layout_mode,
            model,
            maxiter,
            ndim,
            n_g,
            &nlist,
            &mut pos_by_id,
            &mut pins_by_id,
            am,
            st0,
            st,
        )?,
    }
    for (i, &n) in nlist.iter().enumerate() {
        st0.pos[n].clone_from(&pos_by_id[i]);
    }
    Ok(())
}
fn atoi(s: &str) -> i32 {
    match c_strtol(s) {
        Some(v) => v as i32,
        None => 0,
    }
}
fn majorization(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    scope: &Scope,
    layout_mode: i32,
    model: i32,
    maxiter: i32,
    ndim: usize,
    n_g: usize,
    #[allow(
        unused_variables,
        reason = "the AGSEQ corners' walk lives in the model helpers"
    )]
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &mut [u8],
    am: &AdjustData,
    #[allow(
        unused_variables,
        reason = "initRegular writes the solver view; st0 carries z"
    )]
    st0: &mut NodeInit,
    st: &mut NeatoState,
) -> Result<(), LayoutFailure> {
    let dflt = if layout_mode == MODE_HIER {
        InitKind::Self_
    } else {
        InitKind::Random
    };
    let start = check_start(
        g, scope, n_g, ndim, dflt, pos_by_id, pins_by_id, streams, ctx,
    );
    let mut opts = check_exp(g, ctx);
    if start.init == InitKind::Self_ {
        opts |= OPT_SMART_INIT;
    }
    let mut graph = make_graph_data_scoped(g, scope, st, layout_mode, model).0;
    let orig_pos: Vec<Vec<f64>> = pos_by_id.to_vec();
    let nodes = NodeView {
        pins: pins_by_id,
        pos: &orig_pos,
    };
    let mut d_coords: Vec<Vec<f64>> = vec![vec![0.0f64; n_g]; ndim];
    let rv = if layout_mode == MODE_HIER {
        let lgap = crate::layout::neato::state::late_double_graph(g, "levelsgap", 0.0, -f64::MAX);
        crate::layout::neato::constrained_majorization::stress_majorization_with_hierarchy(
            &mut graph,
            n_g,
            &mut d_coords,
            &nodes,
            ndim,
            opts,
            model,
            maxiter,
            lgap,
            st.epsilon,
            &mut streams.drand48,
            &mut streams.rand,
            &mut ctx.diagnostics,
        )
    } else if layout_mode == MODE_IPSEP {
        let lgap = crate::layout::neato::state::late_double_graph(g, "levelsgap", 0.0, -f64::MAX);
        let diredges = match g.attr(&[], AttrCat::Graph, "diredgeconstraints") {
            Some(s) if crate::common::map_bool(&s) => 1,
            Some(s) if s.len() >= 4 && s.as_bytes()[..4].eq_ignore_ascii_case(b"hier") => 2,
            _ => 0,
        };
        let noverlap = match am.mode {
            AdjustMode::Ipsep => 1,
            AdjustMode::Vpsc => 2,
            _ => 0,
        };
        let margin = sep_factor(
            g.attr(&[], AttrCat::Graph, "sep").filter(|v| !v.is_empty()),
            g.attr(&[], AttrCat::Graph, "esep")
                .filter(|v| !v.is_empty()),
        );
        let gap = if margin.do_add {
            (2.0 * ps2inch(margin.x), 2.0 * ps2inch(margin.y))
        } else {
            let d = 2.0 * ps2inch(DFLT_MARGIN);
            (d, d)
        };
        let nsize = if noverlap != 0 {
            ipsep_node_sizes(g, &mut ctx.diagnostics)
        } else {
            vec![(0.0, 0.0); n_g]
        };
        let mut opt = crate::layout::neato::quad_prog_vpsc::IpsSepOptions {
            diredges,
            edge_gap: lgap,
            noverlap,
            gap,
            nsize,
            clusters: cluster_map(g, &scope),
        };
        crate::layout::neato::constrained_majorization_ipsep::stress_majorization_cola(
            &mut graph,
            n_g,
            &mut d_coords,
            &nodes,
            ndim,
            model,
            maxiter,
            &mut opt,
            st.epsilon,
            &mut streams.drand48,
            &mut streams.rand,
            &mut ctx.diagnostics,
        )
    } else {
        stress_majorization_kd_mkernel(
            &mut graph,
            n_g,
            &mut d_coords,
            &nodes,
            ndim,
            opts,
            model,
            maxiter,
            st.epsilon,
            &mut streams.drand48,
            &mut streams.rand,
            &mut ctx.diagnostics,
        )
    };
    if rv < 0 {
        record_prev_diag(ctx, "layout aborted\n");
    } else {
        for (i, row) in pos_by_id.iter_mut().enumerate().take(n_g) {
            for (k, v) in row.iter_mut().enumerate().take(ndim) {
                *v = d_coords[k][i];
            }
        }
    }
    Ok(())
}
fn kk_neato(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    scope: &Scope,
    model: i32,
    maxiter: i32,
    ndim: usize,
    n_g: usize,
    nlist: &[usize],
    tables: Option<KkTables>,
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &mut [u8],
    st: &mut NeatoState,
) -> Result<(), LayoutFailure> {
    let Some(tab) = tables else {
        return Ok(());
    };
    let mut tab = tab;
    match model {
        MODEL_SUBSET => subset_model(g, scope, st, &mut tab, n_g),
        MODEL_CIRCUIT => {
            if !circuit_model_kk(g, scope, n_g, &mut tab, st) {
                record_diag(
                    ctx,
                    DiagLevel::Warn,
                    format!(
                        "graph {} is disconnected. Hence, the circuit model\n",
                        scope_graph_display_name(g, scope)
                    ),
                );
                record_prev_diag(ctx, "is undefined. Reverting to the shortest path model.\n");
                record_prev_diag(
                    ctx,
                    "Alternatively, consider running neato using -Gpack=true or decomposing\n",
                );
                record_prev_diag(ctx, "the graph into connected components.\n");
                kk::shortest_path(
                    &mut tab,
                    n_g,
                    ndim,
                    st.initial_dist,
                    &edist_walk(g, scope, st),
                );
            }
        }
        MODEL_MDS => {
            kk::shortest_path(
                &mut tab,
                n_g,
                ndim,
                st.initial_dist,
                &edist_walk(g, scope, st),
            );
            mds_model(g, scope, n_g, &mut tab, st);
        }
        _ => {
            kk::shortest_path(
                &mut tab,
                n_g,
                ndim,
                st.initial_dist,
                &edist_walk(g, scope, st),
            );
        }
    }
    kk_initial_positions(g, scope, n_g, ndim, pos_by_id, pins_by_id, streams, ctx);
    let factor_of =
        |i: usize, j: usize| -> Option<f64> { directed_edge_factor(g, scope, nlist, i, j) };
    kk::diffeq_model(&mut tab, n_g, ndim, pos_by_id, &factor_of);
    kk::solve_model(
        &mut tab,
        n_g,
        ndim,
        pos_by_id,
        pins_by_id,
        maxiter,
        st.epsilon,
        st.damping,
        &mut streams.drand48,
        &factor_of,
        &scope_graph_display_name(g, scope),
        &mut ctx.diagnostics,
    );
    Ok(())
}
fn kk_initial_positions(
    g: &mut Graph,
    scope: &Scope,
    n_g: usize,
    ndim: usize,
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &mut [u8],
    streams: &mut ProcessStreams,
    ctx: &mut LayoutCtx,
) {
    let start = check_start(
        g,
        scope,
        n_g,
        ndim,
        InitKind::Random,
        pos_by_id,
        pins_by_id,
        streams,
        ctx,
    );
    if start.init == InitKind::Regular {
        return;
    }
    if start.init == InitKind::Self_ && crate::common::once("sgd-kk start=self once") {
        record_diag(
            ctx,
            DiagLevel::Warn,
            "start=0 not supported with mode=self - ignored\n".to_string(),
        );
    }
    for i in 0..n_g {
        if pins_by_id[i] > 0 {
            continue;
        }
        kk::randompos(&mut pos_by_id[i], 1, ndim, &mut streams.drand48);
    }
}
fn subset_model(g: &Graph, scope: &Scope, st: &NeatoState, tab: &mut KkTables, n_g: usize) {
    let (mut graph, _ne) = make_graph_data_scoped(g, scope, st, MODE_KK, MODEL_SUBSET);
    let dij = crate::layout::neato::kkutils::compute_apsp_artificial_weights(&mut graph, n_g);
    for i in 0..n_g {
        for j in 0..n_g {
            tab.dist[i][j] = dij[i][j] as f64;
        }
    }
}
fn circuit_model_kk(
    g: &Graph,
    scope: &Scope,
    n_g: usize,
    tab: &mut KkTables,
    st: &NeatoState,
) -> bool {
    let mut gm = vec![vec![0.0f64; n_g]; n_g];
    let mut gm_inv = vec![vec![0.0f64; n_g]; n_g];
    for &n in &scope.nodes(g) {
        for ei in scope.edges_of(g, n) {
            let e = &g.edges[ei];
            let (i, j) = (agseq(e.tail), agseq(e.head));
            if i == j {
                continue;
            }
            if i as usize >= n_g || j as usize >= n_g {
                record_oob_abort("circuit.c:51");
            }
            let dist = st.edge_dist.get(ei).copied().unwrap_or(1.0);
            let v = -1.0 / dist;
            gm[i as usize][j as usize] = v;
            gm[j as usize][i as usize] = v;
        }
    }
    let rv = crate::layout::neato::stress::solve_circuit(n_g, &mut gm, &mut gm_inv);
    if rv {
        for i in 0..n_g {
            for j in 0..n_g {
                tab.dist[i][j] = gm_inv[i][i] + gm_inv[j][j] - 2.0 * gm_inv[i][j];
            }
        }
    }
    rv
}
fn mds_model(g: &Graph, scope: &Scope, n_g: usize, tab: &mut KkTables, st: &NeatoState) {
    for &n in &scope.nodes(g) {
        for ei in scope.out_edges(g, n) {
            let e = &g.edges[ei];
            let (i, j) = (agseq(e.tail), agseq(e.head));
            if i == j {
                continue;
            }
            if i as usize >= n_g || j as usize >= n_g {
                record_oob_abort("neatoinit.c:1235 (circuit.c:51 class)");
            }
            let dist = st.edge_dist.get(ei).copied().unwrap_or(1.0);
            tab.dist[i as usize][j as usize] = dist;
            tab.dist[j as usize][i as usize] = dist;
        }
    }
}
pub(crate) fn agseq(n: usize) -> i64 {
    n as i64 + 1
}
fn record_oob_abort(anchor: &'static str) -> ! {
    panic!(
        "neato: the KK model's AGSEQ-indexed matrix write is out of bounds ({anchor}); the reference build segfaults here"
    );
}
fn edist_walk<'a>(
    g: &'a Graph,
    scope: &'a Scope,
    st: &'a NeatoState,
) -> impl Fn(usize) -> Vec<(usize, f64)> + 'a {
    let ids: Vec<usize> = {
        let nodes = scope.nodes(g);
        nodes
            .iter()
            .map_collect(|&n| nodes.iter().position(|&x| x == n).expect("node in scope"))
    };
    move |v: usize| {
        let nodes = scope.nodes(g);
        let Some(&n) = nodes.get(v) else {
            return Vec::new();
        };
        scope.edges_of(g, n).into_iter().filter_map_collect(|ei| {
            let e = &g.edges[ei];
            if e.tail == e.head {
                return None;
            }
            let other = if e.tail == n { e.head } else { e.tail };
            let pos = nodes.iter().position(|&x| x == other)?;
            Some((ids[pos], st.edge_dist.get(ei).copied().unwrap_or(1.0)))
        })
    }
}
fn directed_edge_factor(
    g: &Graph,
    scope: &Scope,
    nlist: &[usize],
    i: usize,
    j: usize,
) -> Option<f64> {
    let (a, b) = (nlist.get(i).copied()?, nlist.get(j).copied()?);
    for ei in scope.out_edges(g, a) {
        if g.edges[ei].head == b {
            return Some(state::edge_factor(g, ei));
        }
    }
    None
}
fn st0_ndim(g: &Graph) -> usize {
    g.layout.ndim.max(2)
}
fn sgd_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    scope: &Scope,
    model: i32,
    maxiter: i32,
    n_g: usize,
    #[allow(unused_variables, reason = "the CSR walk goes through the scope")] nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &mut [u8],
    st: &mut NeatoState,
) -> Result<(), LayoutFailure> {
    let nodes = scope.nodes(g);
    let mut rows: Vec<Vec<(usize, f32)>> = Vec::with_capacity(n_g);
    for &n in &nodes {
        let mut row = Vec::new();
        for ei in scope.edges_of(g, n) {
            let e = &g.edges[ei];
            if e.tail == e.head {
                continue;
            }
            let other = if e.tail == n { e.head } else { e.tail };
            let pos = nodes.iter().position(|&x| x == other).expect("in scope");
            row.push((pos, st.edge_dist.get(ei).copied().unwrap_or(1.0) as f32));
        }
        rows.push(row);
    }
    let input = crate::layout::neato::sgd::AdjacencyInput { rows };
    let fixed: Vec<bool> = pins_by_id.iter().map_collect(|&p| is_fixed(p));
    let ndim = st0_ndim(g);
    kk_initial_positions(g, scope, n_g, ndim, pos_by_id, pins_by_id, streams, ctx);
    let mut rstate = RkState::new(0);
    crate::layout::neato::sgd::sgd(
        st,
        &input,
        &fixed,
        model,
        maxiter,
        pos_by_id,
        &mut rstate,
        &mut ctx.diagnostics,
    );
    Ok(())
}
pub(crate) fn engine_node_shape(
    g: &Graph,
    id: usize,
    info: &crate::layout::neato::router::NodeShapeInfo,
) -> crate::layout::neato::poly::NodeShape {
    let samplepoints = samplepoints_attr(g, id);
    if let Some(poly) = &info.poly {
        if poly.sides < 3 {
            return crate::layout::neato::poly::NodeShape::Round {
                width_in: info.dims.width,
                height_in: info.dims.height,
                samplepoints,
                regular: poly.regular,
            };
        }
        let shape_name = crate::common::shape::text::late_nnstring_node(g, id, "shape", "ellipse");
        return crate::layout::neato::poly::NodeShape::Polygon {
            vertices: poly.vertices[..poly.sides].to_vec(),
            regular: poly.regular,
            is_box_name: shape_name.eq_ignore_ascii_case("box")
                || shape_name.eq_ignore_ascii_case("rect")
                || shape_name.eq_ignore_ascii_case("rectangle")
                || shape_name.eq_ignore_ascii_case("square"),
            is_polygon_name: shape_name.eq_ignore_ascii_case("polygon"),
            samplepoints,
        };
    }
    if let Some(record) = &info.record {
        return crate::layout::neato::poly::NodeShape::Record { b: record.b };
    }
    crate::layout::neato::poly::NodeShape::Round {
        width_in: info.dims.width,
        height_in: info.dims.height,
        samplepoints,
        regular: false,
    }
}
fn samplepoints_attr(g: &Graph, id: usize) -> Option<i64> {
    g.node_attr(id, "samplepoints").map(|v| atoi(v) as i64)
}
pub(crate) fn run_adjust(
    g: &Graph,
    scope: &Scope,
    #[allow(
        unused_variables,
        reason = "the solver state's ED_dist/Epsilon ride the rows"
    )]
    st: &NeatoState,
    am: &AdjustData,
    pos_by_id: &mut [Vec<f64>],
    nlist: &[usize],
    ctx: &mut LayoutCtx,
    tables: &crate::layout::neato::router::RouterTables,
    rng: &mut GlibcRand,
) -> Result<bool, LayoutFailure> {
    let order = scope.nodes(g);
    let id_of: crate::common::fxhash::FxHashMap<usize, usize> =
        order.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    let mut prism_edges: Vec<(usize, usize, f64)> = Vec::new();
    if am.mode == AdjustMode::Prism {
        for (row, &n) in order.iter().enumerate() {
            for e in scope.out_edges(g, n) {
                let head = g.edges[e].head;
                if let Some(&hr) = id_of.get(&head) {
                    prism_edges.push((
                        row,
                        hr,
                        crate::layout::neato::adjust::prism_edge_weight(g, e),
                    ));
                }
            }
        }
    }
    let overlap_shrink = crate::layout::neato::adjust::map_bool(
        g.attr(&scope.path, AttrCat::Graph, "overlap_shrink")
            .unwrap_or(""),
        true,
    );
    let nodes_rows: Vec<AdjustNode> = nlist.iter().map_collect(|&n| {
        let id = id_of[&n];
        AdjustNode {
            pos: (pos_by_id[id][0], pos_by_id[id][1]),
            width_in: tables.nodes[n].dims.width,
            height_in: tables.nodes[n].dims.height,
            shape: engine_node_shape(g, n, &tables.nodes[n]),
            is_cluster: false,
            is_lnode: false,
        }
    });
    let mut positions: Vec<(f64, f64)> = nlist.iter().map_collect(|&n| {
        let id = id_of[&n];
        (pos_by_id[id][0], pos_by_id[id][1])
    });
    let attr = AdjustAttrs {
        normalize: g
            .attr(&[], AttrCat::Graph, "normalize")
            .filter(|v| !v.is_empty()),
        scale: g
            .attr(&[], AttrCat::Graph, "scale")
            .filter(|v| !v.is_empty()),
        sep: g.attr(&[], AttrCat::Graph, "sep").filter(|v| !v.is_empty()),
        esep: g
            .attr(&[], AttrCat::Graph, "esep")
            .filter(|v| !v.is_empty()),
        voro_margin: g
            .attr(&[], AttrCat::Graph, "voro_margin")
            .filter(|v| !v.is_empty()),
        first_out_edge: nlist.iter().enumerate().find_map(|(i, &n)| {
            let e = *scope.out_edges(g, n).first()?;
            let h = nlist
                .iter()
                .position(|&m| m == g.edges[e].head)
                .expect("scope out-edge head outside the scope's node list");
            Some((i, h))
        }),
        has_edge: Some(&|a: usize, b: usize| {
            let (na, nb) = (nlist[a], nlist[b]);
            g.find_edge(&[], na, nb, None).is_some()
                || (matches!(g.kind, crate::cgraph::model::GraphKind::Graph)
                    && g.find_edge(&[], nb, na, None).is_some())
        }),
        prism: Some(crate::layout::neato::adjust::PrismInput {
            edges: &prism_edges,
            overlap_shrink,
        }),
    };
    let mut sink: Vec<(DiagLevel, String)> = Vec::new();
    let ret = crate::layout::neato::adjust::remove_overlap_with_rng(
        &nodes_rows,
        &mut positions,
        am,
        &attr,
        rng,
        &mut sink,
    )?;
    for (level, text) in sink {
        record_diag(ctx, level, text);
    }
    for (i, &n) in nlist.iter().enumerate() {
        let id = id_of[&n];
        pos_by_id[id][0] = positions[i].0;
        pos_by_id[id][1] = positions[i].1;
    }
    Ok(ret)
}
fn add_z_engine(g: &mut Graph, ndim: usize, st0: &NodeInit) {
    state::add_z(g, ndim, &st0.z);
}
fn sync_z(st0: &mut NodeInit) {
    for (z, pos) in st0.z.iter_mut().zip(st0.pos.iter()) {
        if pos.len() > 2 {
            *z = pos[2];
        }
    }
}
fn is_a_cluster(g: &Graph, path: &[usize]) -> bool {
    let name = g.subgraph(path).name.clone();
    if name.len() >= 7 && name.as_bytes()[..7].eq_ignore_ascii_case(b"cluster") {
        return true;
    }
    match g.attr(path, AttrCat::Graph, "cluster") {
        Some(v) => crate::common::map_bool(v),
        None => false,
    }
}
fn cluster_map(g: &Graph, scope: &Scope) -> crate::layout::neato::quad_prog_vpsc::ClusterData {
    use crate::layout::neato::quad_prog_vpsc::ClusterData;
    let nodes = scope.nodes(g);
    let n = nodes.len();
    let id_of: crate::common::ordered::OrderedMap<usize, usize> =
        nodes.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut assigned = vec![false; n];
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    let mut clustersizes: Vec<usize> = Vec::new();
    let mut nvars = 0usize;
    for i in 0..g.subgraphs.len() {
        let path = vec![i];
        if !is_a_cluster(g, &path) {
            continue;
        }
        let members: Vec<usize> = g.iter_local_nodes(&path).map_collect(|(id, _)| {
            *id_of.get(&id).unwrap_or_else(|| {
                panic!(concat!(
                    "neato: cluster_map: bitarray_set: out of bounds access ",
                    "(neatoinit.c:230; util/bitarray.h:81) — a cluster node is ",
                    "not in this component; the reference build SIGABRTs here"
                ))
            })
        });
        nvars += members.len();
        clustersizes.push(members.len());
        for &m in &members {
            assigned[m] = true;
        }
        clusters.push(members);
    }
    if nvars > n {
        panic!(
            "neato: cluster_map: Assertion 'cdata.ntoplevel == agnnodes_z(g) - cdata.nvars' failed (neatoinit.c:241; a node is claimed by two clusters — the reference build SIGABRTs here)"
        );
    }
    let toplevel: Vec<usize> = (0..n).filter_collect(|&i| !assigned[i]);
    let nclusters = clusters.len();
    ClusterData {
        nvars,
        nclusters,
        clusters,
        clustersizes,
        ntoplevel: n - nvars,
        toplevel,
        bb: vec![Default::default(); nclusters],
    }
}
fn ipsep_node_sizes(g: &mut Graph, diag: &mut crate::layout::Diagnostics) -> Vec<(f64, f64)> {
    let n = g.iter_nodes().count();
    (0..n).map_collect(|id| {
        let init = crate::layout::support::nodeinit::common_init_node(g, id, diag, None, false);
        (init.poly_w, init.poly_h)
    })
}
fn add_cluster(g: &Graph, clusters: &mut Vec<Vec<usize>>) {
    clusters.clear();
    for i in 0..g.subgraphs.len() {
        let path = vec![i];
        if is_a_cluster(g, &path) {
            clusters.push(path);
        }
    }
}
#[allow(dead_code, reason = "the W5 svg increment's caller")]
pub(crate) fn compute_bb_engine(
    coords: &[crate::layout::neato::splines::Pt],
    node_hw: &[(f64, f64)],
    splines: &[Option<crate::cgraph::model::Spline>],
    cluster_bbs: &[(
        crate::layout::neato::splines::Pt,
        crate::layout::neato::splines::Pt,
    )],
    live: &[bool],
) -> (
    crate::layout::neato::splines::Pt,
    crate::layout::neato::splines::Pt,
) {
    use crate::layout::neato::splines::Pt;
    let is_live = |i: usize| live.is_empty() || live.get(i).copied().unwrap_or(false);
    let any_live = if live.is_empty() {
        !coords.is_empty()
    } else {
        live.iter().any(|&l| l)
    };
    if !any_live && cluster_bbs.is_empty() {
        return ((0.0, 0.0), (0.0, 0.0));
    }
    let mut bb: (Pt, Pt) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    fn expand(bb: &mut (Pt, Pt), ll: Pt, ur: Pt) {
        bb.0.0 = bb.0.0.min(ll.0);
        bb.0.1 = bb.0.1.min(ll.1);
        bb.1.0 = bb.1.0.max(ur.0);
        bb.1.1 = bb.1.1.max(ur.1);
    }
    for (i, c) in coords.iter().enumerate() {
        if !is_live(i) {
            continue;
        }
        let (lw_rw, ht) = node_hw[i];
        expand(
            &mut bb,
            (c.0 - lw_rw / 2.0, c.1 - ht / 2.0),
            (c.0 + lw_rw / 2.0, c.1 + ht / 2.0),
        );
    }
    for spl in splines.iter().flatten() {
        for bez in &spl.list {
            for p in &bez.list {
                bb.0.0 = bb.0.0.min(p.0);
                bb.0.1 = bb.0.1.min(p.1);
                bb.1.0 = bb.1.0.max(p.0);
                bb.1.1 = bb.1.1.max(p.1);
            }
        }
    }
    for (ll, ur) in cluster_bbs {
        expand(&mut bb, *ll, *ur);
    }
    bb
}
#[allow(dead_code, reason = "the W5 svg increment's caller")]
fn spline_edges(
    coords: &mut [crate::layout::neato::splines::Pt],
    bb: &mut (
        crate::layout::neato::splines::Pt,
        crate::layout::neato::splines::Pt,
    ),
) {
    let offset = (ps2inch(bb.0.0), ps2inch(bb.0.1));
    for c in coords.iter_mut() {
        c.0 -= offset.0;
        c.1 -= offset.1;
    }
    bb.0.0 -= offset.0;
    bb.0.1 -= offset.1;
    bb.1.0 -= offset.0;
    bb.1.1 -= offset.1;
}
#[allow(dead_code, reason = "the W5 svg increment's caller")]
fn do_edges(
    coords: &mut [crate::layout::neato::splines::Pt],
    #[allow(
        unused_variables,
        reason = "C parity: the binding exists in C's control flow"
    )]
    bb: &mut (
        crate::layout::neato::splines::Pt,
        crate::layout::neato::splines::Pt,
    ),
) {
    for c in coords.iter_mut() {
        *c = (
            crate::common::shape::POINTS_PER_INCH * c.0,
            crate::common::shape::POINTS_PER_INCH * c.1,
        );
    }
}
#[allow(dead_code, reason = "the W5 svg increment's caller")]
fn ps2inch(v: f64) -> f64 {
    v / crate::common::shape::POINTS_PER_INCH
}
fn layout_and_adjust(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    scope: &Scope,
    layout_mode: i32,
    model: i32,
    am: &AdjustData,
    ndim: usize,
    st0: &mut NodeInit,
    tables: &crate::layout::neato::router::RouterTables,
) -> Result<(), LayoutFailure> {
    let mut st = NeatoState::default();
    neato_layout_component(
        g,
        ctx,
        streams,
        scope.clone(),
        layout_mode,
        model,
        am,
        ndim,
        st0,
        &mut st,
        tables,
    )?;
    let nlist = scope.nodes(g);
    let mut pos_by_id: Vec<Vec<f64>> = nlist.iter().map_collect(|&n| st0.pos[n].clone());
    run_adjust(
        g,
        scope,
        &st,
        am,
        &mut pos_by_id,
        &nlist,
        ctx,
        tables,
        &mut streams.rand,
    )?;
    for (i, &n) in nlist.iter().enumerate() {
        st0.pos[n].clone_from(&pos_by_id[i]);
    }
    Ok(())
}
fn neato_pack_component_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    comp: &crate::layout::support::ccomps::Component,
    layout_mode: i32,
    model: i32,
    am: &AdjustData,
    ndim: usize,
    st0: &mut NodeInit,
    router_tables: &mut crate::layout::neato::router::RouterTables,
) -> Result<(), LayoutFailure> {
    crate::layout::support::ccomps::node_induce(g, &comp.path, &comp.members, None);
    let scope = scope_from_path(g, &comp.path);
    layout_and_adjust(
        g,
        ctx,
        streams,
        &scope,
        layout_mode,
        model,
        am,
        ndim,
        st0,
        router_tables,
    )?;
    if router_tables.edge_labels.len() != g.edges.len() {
        router_tables.init_edge_records(g, &mut ctx.diagnostics);
        while router_tables.ports.len() < g.edges.len() {
            router_tables.ports.push((
                crate::common::shape::Port::center(),
                crate::common::shape::Port::center(),
            ));
        }
    }
    let _et = state::set_edge_type(g, state::EDGETYPE_LINE);
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "component geometry pass threads the scaffold state without repacking"
)]
fn neato_pack_component_geometry(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    comp: &crate::layout::support::ccomps::Component,
    no_translate: bool,
    edge_type: u16,
    st0: &mut NodeInit,
    router_tables: &mut crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
) -> Result<GeometryOutcome, LayoutFailure> {
    let scope = scope_from_path(g, &comp.path);
    geometry_stage(
        g,
        &scope,
        router_tables,
        coords,
        no_translate,
        edge_type,
        st0,
        ctx,
    )
}

#[allow(
    dead_code,
    clippy::too_many_arguments,
    reason = "wasm atomic pack fallback mirrors the two scheduled component passes"
)]
fn layout_neato_pack_component(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    comp: &crate::layout::support::ccomps::Component,
    layout_mode: i32,
    model: i32,
    am: &AdjustData,
    no_translate: bool,
    ndim: usize,
    st0: &mut NodeInit,
    router_tables: &mut crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
    edge_type: u16,
) -> Result<GeometryOutcome, LayoutFailure> {
    neato_pack_component_layout(
        g,
        ctx,
        streams,
        comp,
        layout_mode,
        model,
        am,
        ndim,
        st0,
        router_tables,
    )?;
    neato_pack_component_geometry(
        g,
        ctx,
        comp,
        no_translate,
        edge_type,
        st0,
        router_tables,
        coords,
    )
}

#[cfg(not(target_arch = "wasm32"))]
struct NeatoPackScope<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    streams: &'a mut ProcessStreams,
    comps: &'a [crate::layout::support::ccomps::Component],
    layout_mode: i32,
    model: i32,
    am: &'a AdjustData,
    no_translate: bool,
    ndim: usize,
    edge_type: u16,
    st0: &'a mut NodeInit,
    router_tables: &'a mut crate::layout::neato::router::RouterTables,
    coords: &'a mut [Pt],
    outcomes: &'a mut Vec<GeometryOutcome>,
    current: Option<usize>,
    failure: Option<LayoutFailure>,
}

#[cfg(not(target_arch = "wasm32"))]
impl drawing_ir::pass::ExecutionScope for NeatoPackScope<'_> {
    fn content_hash(&self) -> u64 {
        let mut hash = 0xcbf29ce484222325u64;
        for byte in b"neato-pack" {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for byte in (self.comps.len() as u64).to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for byte in (self.outcomes.len() as u64).to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash
    }

    fn anchor_children(&self, kind: drawing_ir::pass::AnchorKind) -> Vec<drawing_ir::pass::Anchor> {
        match kind {
            drawing_ir::pass::AnchorKind::Component => (0..self.comps.len())
                .map(|i| drawing_ir::pass::Anchor::component(i.to_string()))
                .collect(),
            drawing_ir::pass::AnchorKind::Module => vec![drawing_ir::pass::Anchor::Module],
            _ => Vec::new(),
        }
    }

    fn with_anchor(
        &mut self,
        anchor: &drawing_ir::pass::Anchor,
        f: &mut dyn FnMut(&mut Self) -> Result<(), drawing_ir::pass::PassError>,
    ) -> Result<bool, drawing_ir::pass::PassError> {
        match anchor {
            drawing_ir::pass::Anchor::Component(id) => {
                let Ok(idx) = id.parse::<usize>() else {
                    return Ok(false);
                };
                if idx >= self.comps.len() {
                    return Ok(false);
                }
                self.current = Some(idx);
                f(self)?;
                Ok(true)
            }
            drawing_ir::pass::Anchor::Module => {
                f(self)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct NeatoPackComponentLayoutPass;

#[cfg(not(target_arch = "wasm32"))]
impl drawing_ir::pass::LayoutPass<NeatoPackScope<'_>> for NeatoPackComponentLayoutPass {
    fn name(&self) -> &str {
        "neato.pack.component.layout"
    }

    fn run(
        &mut self,
        scope: &mut NeatoPackScope<'_>,
        _ctx: &mut drawing_ir::pass::PassContext<'_>,
    ) -> Result<(), drawing_ir::pass::PassError> {
        let idx = scope
            .current
            .ok_or_else(|| drawing_ir::pass::PassError::Failed {
                pass: "neato.pack.component.layout".to_string(),
                message: "component anchor missing".to_string(),
            })?;
        let result = {
            let NeatoPackScope {
                graph,
                ctx,
                streams,
                comps,
                layout_mode,
                model,
                am,
                ndim,
                st0,
                router_tables,
                ..
            } = scope;
            neato_pack_component_layout(
                graph,
                ctx,
                streams,
                &comps[idx],
                *layout_mode,
                *model,
                am,
                *ndim,
                st0,
                router_tables,
            )
        };
        match result {
            Ok(()) => Ok(()),
            Err(failure) => {
                let message = format!("{failure:?}");
                scope.failure = Some(failure);
                Err(drawing_ir::pass::PassError::Failed {
                    pass: "neato.pack.component.layout".to_string(),
                    message,
                })
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct NeatoPackComponentGeometryPass;

#[cfg(not(target_arch = "wasm32"))]
impl drawing_ir::pass::LayoutPass<NeatoPackScope<'_>> for NeatoPackComponentGeometryPass {
    fn name(&self) -> &str {
        "neato.pack.component.geometry"
    }

    fn run(
        &mut self,
        scope: &mut NeatoPackScope<'_>,
        _ctx: &mut drawing_ir::pass::PassContext<'_>,
    ) -> Result<(), drawing_ir::pass::PassError> {
        let idx = scope
            .current
            .ok_or_else(|| drawing_ir::pass::PassError::Failed {
                pass: "neato.pack.component.geometry".to_string(),
                message: "component anchor missing".to_string(),
            })?;
        let result = {
            let NeatoPackScope {
                graph,
                ctx,
                comps,
                no_translate,
                edge_type,
                st0,
                router_tables,
                coords,
                ..
            } = scope;
            neato_pack_component_geometry(
                graph,
                ctx,
                &comps[idx],
                *no_translate,
                *edge_type,
                st0,
                router_tables,
                coords,
            )
        };
        match result {
            Ok(outcome) => {
                scope.outcomes.push(outcome);
                Ok(())
            }
            Err(failure) => {
                let message = format!("{failure:?}");
                scope.failure = Some(failure);
                Err(drawing_ir::pass::PassError::Failed {
                    pass: "neato.pack.component.geometry".to_string(),
                    message,
                })
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn run_neato_pack_component_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    comps: &[crate::layout::support::ccomps::Component],
    layout_mode: i32,
    model: i32,
    am: &AdjustData,
    no_translate: bool,
    ndim: usize,
    st0: &mut NodeInit,
    router_tables: &mut crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
    edge_type: u16,
    outcomes: &mut Vec<GeometryOutcome>,
) -> Result<(), LayoutFailure> {
    let schedule = crate::layout::neato::schedule::neato_pack_component_schedule();
    let mut manager: drawing_ir::pass::PassManager<NeatoPackScope<'_>> =
        drawing_ir::pass::PassManager::new();
    manager.register_layout(NeatoPackComponentLayoutPass);
    manager.register_layout(NeatoPackComponentGeometryPass);
    let mut scope = NeatoPackScope {
        graph: g,
        ctx,
        streams,
        comps,
        layout_mode,
        model,
        am,
        no_translate,
        ndim,
        edge_type,
        st0,
        router_tables,
        coords,
        outcomes,
        current: None,
        failure: None,
    };
    let result = manager.run(&mut scope, &schedule);
    if let Some(failure) = scope.failure.take() {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/neato/pack-schedule",
    })
}

fn pack_path(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    layout_mode: i32,
    model: i32,
    am: &AdjustData,
    pinfo: &mut crate::layout::support::pack::PackInfo,
    pack: i32,
    no_translate: bool,
    ndim: usize,
    mut st0: NodeInit,
    mut router_tables: &mut crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
    edge_type: u16,
    outcomes: &mut Vec<GeometryOutcome>,
    pos_inches: &mut Vec<Vec<f64>>,
) -> Result<Vec<Vec<usize>>, LayoutFailure> {
    let mut coords = coords;
    let mut marks = crate::layout::support::ccomps::MarkStore::new();
    let is_pinned = |n: usize| -> bool { n < st0.pins.len() && st0.pins[n] == state::P_PIN };
    let (components, pin) =
        crate::layout::support::ccomps::pccomps(g, &[], Some(CC_PFX), &mut marks, is_pinned);
    let n_cc = components.len();
    if n_cc > 1 {
        #[cfg(not(target_arch = "wasm32"))]
        run_neato_pack_component_schedule(
            g,
            ctx,
            streams,
            &components,
            layout_mode,
            model,
            am,
            no_translate,
            ndim,
            &mut st0,
            &mut *router_tables,
            coords,
            edge_type,
            outcomes,
        )?;
        #[cfg(target_arch = "wasm32")]
        for comp in &components {
            let outcome = layout_neato_pack_component(
                g,
                ctx,
                streams,
                comp,
                layout_mode,
                model,
                am,
                no_translate,
                ndim,
                &mut st0,
                &mut *router_tables,
                coords,
                edge_type,
            )?;
            outcomes.push(outcome);
        }
        if pin {
            pinfo.fixed = Some({
                let mut v = vec![false; n_cc];
                v[0] = true;
                v
            });
        }
        pinfo.margin = pack as u32;
        pinfo.do_splines = true;
        let mut merged: Vec<Option<crate::cgraph::model::Spline>> =
            (0..g.edges.len()).map_collect(|_| None);
        for outcome in outcomes.iter() {
            for (ei, spl) in outcome.splines.iter().enumerate() {
                if ei < merged.len() && merged[ei].is_none() {
                    merged[ei].clone_from(&spl);
                }
            }
        }
        let mut packs: Vec<crate::layout::support::pack::NodePackGraph> = Vec::with_capacity(n_cc);
        for (ci, comp) in components.iter().enumerate() {
            let scope_c = scope_from_path(g, &comp.path);
            let c_nodes = scope_c.nodes(g);
            let mut nodes = Vec::with_capacity(c_nodes.len());
            let mut out_edges = Vec::with_capacity(c_nodes.len());
            for &n in &c_nodes {
                let info = &router_tables.nodes[n];
                nodes.push((coords[n], info.lw + info.rw, info.ht));
                let mut oe = Vec::new();
                for ei in scope_c.out_edges(g, n) {
                    let head = g.edges[ei].head;
                    oe.push((merged[ei].clone(), coords[head]));
                }
                out_edges.push(oe);
            }
            let bb: (Pt, Pt) = if nodes.is_empty() {
                ((0.0, 0.0), (0.0, 0.0))
            } else {
                let mut bb = compute_bb_at(&c_nodes, router_tables, &coords);
                for spl in outcomes[ci].splines.iter().flatten() {
                    for bez in &spl.list {
                        for p in &bez.list {
                            bb.0.0 = bb.0.0.min(p.0);
                            bb.0.1 = bb.0.1.min(p.1);
                            bb.1.0 = bb.1.0.max(p.0);
                            bb.1.1 = bb.1.1.max(p.1);
                        }
                    }
                }
                for ei in 0..outcomes[ci].label_pos.len() {
                    grow_bb_by_set_edge_labels(router_tables, &outcomes[ci], ei, &mut bb);
                }
                bb
            };
            packs.push(crate::layout::support::pack::NodePackGraph {
                bb,
                nodes,
                out_edges,
            });
        }
        if let Some(places) = crate::layout::support::pack::poly_graphs_nodes(&mut packs, pinfo) {
            for (ci, (comp, place)) in components.iter().zip(places.iter()).enumerate() {
                let scope_c = scope_from_path(g, &comp.path);
                let members: Vec<usize> = scope_c.nodes(g);
                crate::layout::support::pack::shift_node_coords(coords, &members, *place);
                for &n in &members {
                    st0.pos[n][0] += place.0 / crate::common::shape::POINTS_PER_INCH as f64;
                    st0.pos[n][1] += place.1 / crate::common::shape::POINTS_PER_INCH as f64;
                }
                for (ei, e) in g.edges.iter().enumerate() {
                    if members.contains(&e.tail) || members.contains(&e.head) {
                        let o = &mut outcomes[ci];
                        crate::layout::support::pack::shift_edge_artifact(
                            g,
                            ei,
                            *place,
                            &mut merged[ei],
                            crate::layout::support::pack::EdgeShiftRows {
                                label: &mut o.label_pos,
                                head_label: &mut o.head_label_pos,
                                tail_label: &mut o.tail_label_pos,
                                xlabel: Some(&mut o.xlabel_pos),
                            },
                        );
                    }
                }
            }
        }
        let node_hw: Vec<(f64, f64)> = (0..coords.len()).map_collect(|n| {
            let info = &router_tables.nodes[n];
            (info.lw + info.rw, info.ht)
        });
        let inch_coords: Vec<Pt> = (0..coords.len()).map_collect(|n| {
            (
                crate::common::shape::POINTS_PER_INCH as f64 * st0.pos[n][0],
                crate::common::shape::POINTS_PER_INCH as f64 * st0.pos[n][1],
            )
        });
        let mut packed_bb = compute_bb_engine(&inch_coords, &node_hw, &merged, &[], &g.node_live());
        for o in outcomes.iter() {
            for ei in 0..o.label_pos.len() {
                grow_bb_by_set_edge_labels(router_tables, o, ei, &mut packed_bb);
            }
        }
        outcomes[0].splines = merged;
        outcomes[0].bb = packed_bb;
        for o in outcomes.iter_mut().skip(1) {
            o.splines = Vec::new();
            o.bb = packed_bb;
        }
    } else {
        let root_scope = Scope::root(g);
        layout_and_adjust(
            g,
            ctx,
            streams,
            &root_scope,
            layout_mode,
            model,
            am,
            ndim,
            &mut st0,
            router_tables,
        )?;
        let outcome = geometry_stage(
            g,
            &root_scope,
            &mut router_tables,
            &mut coords,
            no_translate,
            edge_type,
            &mut st0,
            ctx,
        )?;
        let node_hw: Vec<(f64, f64)> = (0..coords.len()).map_collect(|n| {
            let info = &router_tables.nodes[n];
            (info.lw + info.rw, info.ht)
        });
        let cluster_bbs: Vec<(Pt, Pt)> = outcome.clusters.iter().map(|c| c.bb).collect();
        let bb = compute_bb_engine(
            &coords,
            &node_hw,
            &outcome.splines,
            &cluster_bbs,
            &g.node_live(),
        );
        let mut bb = bb;
        for ei in 0..outcome.label_pos.len() {
            grow_bb_by_set_edge_labels(router_tables, &outcome, ei, &mut bb);
        }
        outcomes.push(GeometryOutcome { bb, ..outcome });
    }
    sync_z(&mut st0);
    add_z_engine(g, ndim, &st0);
    let mut paths: Vec<Vec<usize>> = components.iter().map_collect(|c| c.path.clone());
    paths.reverse();
    for p in paths {
        if p.len() == 1 {
            g.delete_subgraph_at(&p);
        }
    }
    let mut clusters = Vec::new();
    add_cluster(g, &mut clusters);
    *pos_inches = std::mem::take(&mut st0.pos);
    Ok(clusters)
}
fn single_path(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    layout_mode: i32,
    model: i32,
    am: &AdjustData,
    no_translate: bool,
    ndim: usize,
    mut st0: NodeInit,
    router_tables: &mut crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
    edge_type: u16,
    outcomes: &mut Vec<crate::layout::neato::engine::GeometryOutcome>,
) -> Result<(), LayoutFailure> {
    let scope = Scope::root(g);
    layout_and_adjust(
        g,
        ctx,
        streams,
        &scope,
        layout_mode,
        model,
        am,
        ndim,
        &mut st0,
        router_tables,
    )?;
    if router_tables.edge_labels.len() != g.edges.len() {
        router_tables.init_edge_records(g, &mut ctx.diagnostics);
        while router_tables.ports.len() < g.edges.len() {
            router_tables.ports.push((
                crate::common::shape::Port::center(),
                crate::common::shape::Port::center(),
            ));
        }
    }
    sync_z(&mut st0);
    add_z_engine(g, ndim, &st0);
    let outcome = geometry_stage(
        g,
        &scope,
        router_tables,
        coords,
        no_translate,
        edge_type,
        &mut st0,
        ctx,
    )?;
    outcomes.push(outcome);
    Ok(())
}
pub(crate) fn scope_from_path(g: &Graph, path: &[usize]) -> Scope {
    if path.is_empty() {
        return Scope::root(g);
    }
    let by_key = edge_key_map(g);
    scope_from_key_map(g, path, &by_key)
}
pub(crate) fn edge_key_map(
    g: &Graph,
) -> crate::common::fxhash::FxHashMap<(usize, usize, &str), usize> {
    let mut by_key: crate::common::fxhash::FxHashMap<(usize, usize, &str), usize> =
        crate::common::fxhash::FxHashMap::with_capacity_and_hasher(
            g.edges.len(),
            Default::default(),
        );
    for (i, e) in g.edges.iter().enumerate() {
        by_key.insert((e.tail, e.head, e.key.as_str()), i);
    }
    by_key
}
pub(crate) fn scope_from_key_map(
    g: &Graph,
    path: &[usize],
    by_key: &crate::common::fxhash::FxHashMap<(usize, usize, &str), usize>,
) -> Scope {
    if path.is_empty() {
        return Scope::root(g);
    }
    let root_edges = g
        .subgraph(path)
        .edges
        .iter()
        .filter_map_collect(|e| by_key.get(&(e.tail, e.head, e.key.as_str())).copied());
    Scope {
        path: path.to_vec(),
        root_edges,
    }
}
pub(crate) struct NeatoPostState {
    pub st: crate::layout::neato::postproc::PostState,
    pub effective_cluster_paths: Vec<Vec<usize>>,
    pub cluster_slots: Vec<(usize, (Pt, Pt))>,
}

fn postprocess_state(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    allow_translation: bool,
    edge_type: u16,
    outcome: Option<&GeometryOutcome>,
    coords: &[Pt],
    tables: &crate::layout::neato::router::RouterTables,
    all_outcomes: &[GeometryOutcome],
    cluster_paths: &[Vec<usize>],
    pos_inches: &[Vec<f64>],
) -> Result<NeatoPostState, LayoutFailure> {
    let mut st_has_labels = g.layout.has_labels;
    let n_nodes = g.iter_nodes().count();
    let n_edges = g.edges.len();
    let mut splines: Vec<Option<crate::cgraph::model::Spline>> = (0..n_edges).map_collect(|_| None);
    #[allow(
        unused_assignments,
        reason = "C parity: the store is kept from C's control flow"
    )]
    let mut root_bb: ((f64, f64), (f64, f64)) = ((0.0, 0.0), (0.0, 0.0));
    root_bb = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    let mut head_label_pos: Vec<Option<Pt>> = (0..n_edges).map_collect(|_| None);
    let mut tail_label_pos: Vec<Option<Pt>> = (0..n_edges).map_collect(|_| None);
    let mut head_label_set: Vec<bool> = vec![false; n_edges];
    let mut tail_label_set: Vec<bool> = vec![false; n_edges];
    let mut label_pos: Vec<Option<Pt>> = (0..n_edges).map_collect(|_| None);
    let mut label_set: Vec<bool> = vec![false; n_edges];
    let mut xlabel_pos: Vec<Option<Pt>> = (0..n_edges).map_collect(|_| None);
    let mut xlabel_set: Vec<bool> = vec![false; n_edges];
    for outcome in all_outcomes.iter().chain(outcome) {
        for (ei, spl) in outcome.splines.iter().enumerate() {
            if ei < splines.len() && splines[ei].is_none() {
                splines[ei].clone_from(&spl);
            }
        }
        for (ei, pos) in outcome.head_label_pos.iter().enumerate() {
            if ei < head_label_pos.len() && head_label_pos[ei].is_none() {
                head_label_pos[ei] = *pos;
                head_label_set[ei] = outcome.head_label_set[ei];
            }
        }
        for (ei, pos) in outcome.tail_label_pos.iter().enumerate() {
            if ei < tail_label_pos.len() && tail_label_pos[ei].is_none() {
                tail_label_pos[ei] = *pos;
                tail_label_set[ei] = outcome.tail_label_set[ei];
            }
        }
        for (ei, pos) in outcome.label_pos.iter().enumerate() {
            if ei < label_pos.len() && label_pos[ei].is_none() {
                label_pos[ei] = *pos;
                label_set[ei] = outcome.label_set[ei];
            }
        }
        for (ei, pos) in outcome.xlabel_pos.iter().enumerate() {
            if ei < xlabel_pos.len() && xlabel_pos[ei].is_none() {
                xlabel_pos[ei] = *pos;
                xlabel_set[ei] = outcome.xlabel_set.get(ei).copied().unwrap_or(false);
            }
        }
        root_bb.0.0 = root_bb.0.0.min(outcome.bb.0.0);
        root_bb.0.1 = root_bb.0.1.min(outcome.bb.0.1);
        root_bb.1.0 = root_bb.1.0.max(outcome.bb.1.0);
        root_bb.1.1 = root_bb.1.1.max(outcome.bb.1.1);
    }
    if root_bb.1.0 < root_bb.0.0 {
        root_bb = ((0.0, 0.0), (0.0, 0.0));
    }
    if tables.nodes.iter().any(|n| n.xlabel.is_some()) {
        st_has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
    }
    let mut supplied_clusters: Vec<crate::layout::SuppliedCluster> = Vec::new();
    for outcome in all_outcomes.iter().chain(outcome) {
        if !outcome.clusters.is_empty() {
            supplied_clusters.clone_from(&outcome.clusters);
            break;
        }
    }
    let effective_cluster_paths: Vec<Vec<usize>> = if supplied_clusters.is_empty() {
        cluster_paths.to_vec()
    } else {
        supplied_clusters.iter().map(|c| c.path.clone()).collect()
    };
    let mut paths: Vec<Vec<usize>> = Vec::new();
    let mut children: Vec<Vec<usize>> = Vec::new();
    fn preorder(
        g: &Graph,
        path: &mut Vec<usize>,
        paths: &mut Vec<Vec<usize>>,
        children: &mut Vec<Vec<usize>>,
    ) -> usize {
        let gi = paths.len();
        paths.push(path.clone());
        children.push(Vec::new());
        for i in 0..g.subgraph(path).subgraphs.len() {
            path.push(i);
            let child = preorder(g, path, paths, children);
            children[gi].push(child);
            path.pop();
        }
        gi
    }
    let _root = preorder(g, &mut Vec::new(), &mut paths, &mut children);
    debug_assert_eq!(_root, 0);
    let cluster_slots: Vec<(usize, (Pt, Pt))> = effective_cluster_paths
        .iter()
        .enumerate()
        .map_collect(|(ci, path)| {
            let slot = paths
                .iter()
                .position(|p| p == path)
                .unwrap_or_else(|| panic!("addCluster path {path:?} missing from the preorder"));
            if let Some(sup) = supplied_clusters.get(ci) {
                return (slot, sup.bb);
            }
            let scope = scope_from_path(g, path);
            let members = scope.nodes(g);
            let mut bb: (Pt, Pt) = if members.is_empty() {
                ((0.0, 0.0), (0.0, 0.0))
            } else {
                ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN))
            };
            for &n in &members {
                let info = &tables.nodes[n];
                let xsize = info.lw + info.rw;
                let c = if pos_inches.is_empty() {
                    coords[n]
                } else {
                    (
                        crate::common::shape::POINTS_PER_INCH as f64 * pos_inches[n][0],
                        crate::common::shape::POINTS_PER_INCH as f64 * pos_inches[n][1],
                    )
                };
                bb.0.0 = bb.0.0.min(c.0 - xsize / 2.0);
                bb.0.1 = bb.0.1.min(c.1 - info.ht / 2.0);
                bb.1.0 = bb.1.0.max(c.0 + xsize / 2.0);
                bb.1.1 = bb.1.1.max(c.1 + info.ht / 2.0);
            }
            for &n in &members {
                for ei in scope.out_edges(g, n) {
                    if let Some(sp) = &splines[ei] {
                        for bez in &sp.list {
                            for p in &bez.list {
                                bb.0.0 = bb.0.0.min(p.0);
                                bb.0.1 = bb.0.1.min(p.1);
                                bb.1.0 = bb.1.0.max(p.0);
                                bb.1.1 = bb.1.1.max(p.1);
                            }
                        }
                    }
                }
            }
            (slot, bb)
        });
    let st = crate::layout::neato::postproc::PostState {
        graphs: paths.iter().enumerate().map_collect(|(gi, _)| {
            crate::layout::neato::postproc::GraphPost {
                children: Vec::new(),
                bb: if gi == 0 {
                    root_bb
                } else {
                    cluster_slots
                        .iter()
                        .find(|(s, _)| *s == gi)
                        .map_or(((0.0, 0.0), (0.0, 0.0)), |(_, b)| *b)
                },
                label: None,
                label_pos: 0,
                border: [(0.0, 0.0); 4],
            }
        }),
        nodes: (0..n_nodes).map_collect(|id| crate::layout::neato::postproc::NodePost {
            coord: coords.get(id).copied().unwrap_or((0.0, 0.0)),
            xlabel: tables.nodes[id].xlabel.as_ref().map(|xl| {
                crate::layout::neato::postproc::LabelPost {
                    text: xl.text.clone(),
                    pos: (0.0, 0.0),
                    dimen: xl.dimen,
                    set: false,
                }
            }),
            width_in: tables.nodes[id].dims.width,
            height_in: tables.nodes[id].dims.height,
            lw: tables.nodes[id].lw,
            rw: tables.nodes[id].rw,
            ht: tables.nodes[id].ht,
        }),
        edges: (0..n_edges).map_collect(|i| {
            let e = &g.edges[i];
            let rec = &tables.edge_labels[i];
            st_has_labels |= rec.bits;
            let mut ep = crate::layout::neato::postproc::EdgePost {
                spl: splines[i].as_ref().map(|s| s.list.clone()),
                tail_name: g.node_name(e.tail).to_string(),
                head_name: g.node_name(e.head).to_string(),
                tail_node: e.tail,
                head_node: e.head,
                ..crate::layout::neato::postproc::EdgePost::default()
            };
            if let Some(l) = &rec.label {
                let (pos, set) = match label_pos.get(i).copied().flatten() {
                    Some(p) => (p, label_set[i]),
                    None => ((0.0, 0.0), false),
                };
                ep.label = Some(crate::layout::neato::postproc::LabelPost {
                    text: l.text.clone(),
                    pos,
                    dimen: l.dimen,
                    set,
                });
            }
            if let Some(xl) = &rec.xlabel {
                let (pos, set) = match xlabel_pos.get(i).copied().flatten() {
                    Some(p) => (p, xlabel_set.get(i).copied().unwrap_or(false)),
                    None => ((0.0, 0.0), false),
                };
                ep.xlabel = Some(crate::layout::neato::postproc::LabelPost {
                    text: xl.text.clone(),
                    pos,
                    dimen: xl.dimen,
                    set,
                });
            }
            if let Some(h) = &rec.head {
                let (pos, set) = match head_label_pos.get(i).copied().flatten() {
                    Some(p) => (p, head_label_set[i]),
                    None => ((0.0, 0.0), false),
                };
                ep.head_label = Some(crate::layout::neato::postproc::LabelPost {
                    text: h.text.clone(),
                    pos,
                    dimen: h.dimen,
                    set,
                });
            }
            if let Some(t) = &rec.tail {
                let (pos, set) = match tail_label_pos.get(i).copied().flatten() {
                    Some(p) => (p, tail_label_set[i]),
                    None => ((0.0, 0.0), false),
                };
                ep.tail_label = Some(crate::layout::neato::postproc::LabelPost {
                    text: t.text.clone(),
                    pos,
                    dimen: t.dimen,
                    set,
                });
            }
            ep
        }),
        rankdir: 0,
        state_gvsplines: edge_type != crate::layout::neato::state::EDGETYPE_NONE,
        concentrate: crate::common::map_bool(
            g.attr(&[], AttrCat::Graph, "concentrate")
                .unwrap_or_default(),
        ),
        et: edge_type,
        has_labels: st_has_labels,
        edge_labels_done: false,
        force: crate::layout::neato::postproc::force_labels(g),
        live: g.node_live(),
    };
    let mut st = st;
    for (gi, ch) in children.into_iter().enumerate() {
        st.graphs[gi].children = ch;
    }
    if let Some(raw) = g
        .attr(&[], AttrCat::Graph, "label")
        .filter(|l| !l.is_empty())
    {
        let font = crate::common::shape::text::graph_font(g);
        let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
        let label = crate::common::shape::text::make_graph_label(g, &font, raw, &mut quiet);
        st.graphs[0].label = Some(crate::layout::neato::postproc::LabelPost {
            text: label.text,
            pos: (0.0, 0.0),
            dimen: label.dimen,
            set: false,
        });
        st_has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
        st.has_labels = st_has_labels;
    }
    for (ci, path) in effective_cluster_paths.iter().enumerate() {
        let slot = cluster_slots[ci].0;
        if let Some(sup) = supplied_clusters.get(ci) {
            if let (Some(pos), Some(dimen)) = (sup.label_pos, sup.label_dimen) {
                st.graphs[slot].label = Some(crate::layout::neato::postproc::LabelPost {
                    text: String::new(),
                    pos,
                    dimen,
                    set: true,
                });
                st.graphs[slot].label_pos = 1;
                st.graphs[slot].border[crate::common::postproc::TOP_IX] = (
                    dimen.0 + 4.0 * crate::common::shape::GAP,
                    dimen.1 + 2.0 * crate::common::shape::GAP,
                );
                st_has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
                st.has_labels = st_has_labels;
            }
            continue;
        }
        if let Some(raw) = g
            .attr(path, AttrCat::Graph, "label")
            .filter(|l| !l.is_empty())
        {
            let font = crate::common::shape::text::graph_font_at(g, path);
            let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
            let label =
                crate::common::shape::text::make_graph_label_at(g, path, raw, &font, &mut quiet);
            let pos_flag: u8 = {
                let mut f = if matches!(g.attr(path, AttrCat::Graph, "labelloc"), Some("b")) {
                    0u8
                } else {
                    1
                };
                match g.attr(path, AttrCat::Graph, "labeljust") {
                    Some("l") => f |= 2,
                    Some("r") => f |= 4,
                    _ => {}
                }
                f
            };
            let dimen = label.dimen;
            let border_ix = if pos_flag & 1 != 0 {
                crate::common::postproc::TOP_IX
            } else {
                crate::common::postproc::BOTTOM_IX
            };
            st.graphs[slot].label = Some(crate::layout::neato::postproc::LabelPost {
                text: label.text,
                pos: (0.0, 0.0),
                dimen,
                set: false,
            });
            st.graphs[slot].label_pos = pos_flag;
            st.graphs[slot].border[border_ix] = (
                dimen.0 + 4.0 * crate::common::shape::GAP,
                dimen.1 + 2.0 * crate::common::shape::GAP,
            );
            st_has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
            st.has_labels = st_has_labels;
        }
    }
    let mut sink: crate::layout::neato::postproc::DiagSink = Vec::new();
    crate::layout::neato::postproc::gv_postprocess(&mut sink, &mut st, allow_translation);
    for (level, text) in sink {
        record_diag(ctx, level, text);
    }
    Ok(NeatoPostState {
        st,
        effective_cluster_paths,
        cluster_slots,
    })
}

pub(crate) fn publish_post_state(
    g: &mut Graph,
    tables: &crate::layout::neato::router::RouterTables,
    post: &NeatoPostState,
) {
    use crate::layout::neato::postproc as np;
    let NeatoPostState {
        st,
        effective_cluster_paths,
        cluster_slots,
    } = post;
    let n_nodes = st.nodes.len();
    let n_edges = st.edges.len();
    np::publish_post_rows(
        g,
        st,
        &np::PostRowPublish {
            reset_splines: true,
            root_label_requires_text: true,
            root_label_requires_set: true,
            node_dims: &|id| {
                let info = &tables.nodes[id];
                (info.lw, info.rw, info.ht)
            },
        },
    );
    #[cfg(feature = "layout-d2-ports")]
    crate::layout::neato::ports::apply_host_geometry(g);
    g.layout.splines.assign_vec((0..n_edges).map_collect(|i| {
        st.edges[i]
            .spl
            .as_ref()
            .map(|list| crate::cgraph::model::Spline {
                list: list.clone(),
                bb: ((0.0, 0.0), (0.0, 0.0)),
            })
    }));
    let vertices_declared = g.attr_def(&[], AttrCat::Node, "vertices").is_some();
    for id in 0..n_nodes {
        let info = &tables.nodes[id];
        let (width, height) = if vertices_declared && info.record.is_none() && info.poly.is_some() {
            (
                crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                ),
                crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                ),
            )
        } else {
            (0.0, 0.0)
        };
        np::publish_resolved_shape(
            g,
            id,
            info.record.as_ref(),
            if vertices_declared {
                info.poly.as_ref()
            } else {
                None
            },
            width,
            height,
        );
    }
    let slots: Vec<usize> = cluster_slots.iter().map(|(slot, _)| *slot).collect();
    np::publish_post_clusters_slots(g, st, effective_cluster_paths, &slots, false, true);
}
#[derive(Clone)]
pub(crate) struct GeometryOutcome {
    pub bb: (Pt, Pt),
    pub splines: Vec<Option<crate::cgraph::model::Spline>>,
    pub head_label_pos: Vec<Option<Pt>>,
    pub tail_label_pos: Vec<Option<Pt>>,
    pub head_label_set: Vec<bool>,
    pub tail_label_set: Vec<bool>,
    pub label_pos: Vec<Option<Pt>>,
    pub label_set: Vec<bool>,
    pub xlabel_pos: Vec<Option<Pt>>,
    pub xlabel_set: Vec<bool>,
    pub clusters: Vec<crate::layout::SuppliedCluster>,
}
fn apply_supplied_label_anchors(
    anchors: Vec<Option<crate::cgraph::model::LabelAnchor>>,
    splines: &[Option<crate::cgraph::model::Spline>],
    pos: &mut [Option<Pt>],
    set: &mut [bool],
    dims: impl Fn(usize) -> Option<Pt>,
    mk: impl Fn(Pt) -> Pt,
    bb: &mut (Pt, Pt),
) {
    for (ei, anchor) in anchors.into_iter().enumerate() {
        if ei >= pos.len() {
            break;
        }
        let Some(anchor) = anchor else { continue };
        if pos[ei].is_some() {
            // Explicit supplied positions keep precedence over anchors.
            continue;
        }
        let resolved = if let Some(fixed) = anchor.fixed {
            Some(mk(fixed))
        } else if let Some(percent) = anchor.percent {
            splines
                .get(ei)
                .and_then(|s| s.as_ref())
                .and_then(|s| crate::layout::spline_point_at_fraction(s, percent))
        } else {
            None
        };
        let Some(p) = resolved else { continue };
        pos[ei] = Some(p);
        if ei < set.len() {
            set[ei] = true;
        }
        if let Some(dimen) = dims(ei) {
            *bb = crate::common::postproc::add_label_bb(*bb, p, dimen, false);
        }
    }
}

pub(crate) fn geometry_stage(
    g: &mut Graph,
    scope: &Scope,
    tables: &mut crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
    no_translate: bool,
    edge_type: u16,
    positions: &mut NodeInit,
    ctx: &mut LayoutCtx,
) -> Result<GeometryOutcome, LayoutFailure> {
    let concentrate = crate::common::map_bool(
        g.attr(&[], AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
    let nodes = scope.nodes(g);
    for &n in &nodes {
        coords[n] = (
            crate::common::shape::POINTS_PER_INCH * positions.pos[n][0],
            crate::common::shape::POINTS_PER_INCH * positions.pos[n][1],
        );
    }
    let supplied = ctx.take_supplied_routes();
    let mut bb = compute_bb_at(&nodes, tables, coords);
    let mut translate = (0.0, 0.0);
    if !no_translate {
        let (ox, oy) = (
            bb.0.0 / crate::common::shape::POINTS_PER_INCH as f64,
            bb.0.1 / crate::common::shape::POINTS_PER_INCH as f64,
        );
        translate = (bb.0.0, bb.0.1);
        for &n in &nodes {
            positions.pos[n][0] -= ox;
            positions.pos[n][1] -= oy;
        }
        for &n in &nodes {
            coords[n] = (
                crate::common::shape::POINTS_PER_INCH as f64 * positions.pos[n][0],
                crate::common::shape::POINTS_PER_INCH as f64 * positions.pos[n][1],
            );
        }
        let (ox, oy) = (bb.0.0, bb.0.1);
        bb.0.0 -= ox;
        bb.0.1 -= oy;
        bb.1.0 -= ox;
        bb.1.1 -= oy;
    }
    let aspect_changed = neato_set_aspect_engine(g, scope, tables, coords, &mut bb);
    if aspect_changed && supplied.is_some() {
        return Err(LayoutFailure::Aborted {
            message: "supplied edge routes cannot be combined with ratio/size aspect scaling"
                .into(),
            anchor: "layout/supplied-routes",
        });
    }
    let mut outcome = crate::layout::neato::router::spline_edges_engine(
        g,
        scope,
        tables,
        coords,
        &mut bb,
        edge_type,
        matches!(g.kind, crate::cgraph::model::GraphKind::Digraph),
        concentrate,
        &mut ctx.diagnostics,
    );
    let mut supplied_clusters: Vec<crate::layout::SuppliedCluster> = Vec::new();
    if let Some(sup) = supplied {
        let mk = |p: (f64, f64)| (p.0 - translate.0, p.1 - translate.1);
        if let Some(clusters) = sup.clusters {
            for mut c in clusters {
                let ll = mk(c.bb.0);
                let ur = mk(c.bb.1);
                c.bb = (
                    (ll.0.min(ur.0), ll.1.min(ur.1)),
                    (ll.0.max(ur.0), ll.1.max(ur.1)),
                );
                c.label_pos = c.label_pos.map(mk);
                let obb = &mut outcome.bb;
                obb.0.0 = obb.0.0.min(c.bb.0.0);
                obb.0.1 = obb.0.1.min(c.bb.0.1);
                obb.1.0 = obb.1.0.max(c.bb.1.0);
                obb.1.1 = obb.1.1.max(c.bb.1.1);
                supplied_clusters.push(c);
            }
        }
        for (ei, spl) in sup.splines.into_iter().enumerate() {
            if ei >= outcome.splines.len() {
                break;
            }
            let Some(mut spline) = spl else { continue };
            let mut lo = (f64::MAX, f64::MAX);
            let mut hi = (f64::MIN, f64::MIN);
            for bz in &mut spline.list {
                for pt in &mut bz.list {
                    *pt = mk(*pt);
                    lo = (lo.0.min(pt.0), lo.1.min(pt.1));
                    hi = (hi.0.max(pt.0), hi.1.max(pt.1));
                }
            }
            if lo.0 <= hi.0 {
                spline.bb = (lo, hi);
                let obb = &mut outcome.bb;
                obb.0.0 = obb.0.0.min(lo.0);
                obb.0.1 = obb.0.1.min(lo.1);
                obb.1.0 = obb.1.0.max(hi.0);
                obb.1.1 = obb.1.1.max(hi.1);
            }
            outcome.splines[ei] = Some(spline);
        }
        for (ei, pos) in sup.edge_label_pos.into_iter().enumerate() {
            if ei >= outcome.label_pos.len() {
                break;
            }
            let Some(pos) = pos else { continue };
            let pos = mk(pos);
            outcome.label_pos[ei] = Some(pos);
            outcome.label_set[ei] = sup.edge_label_set.get(ei).copied().unwrap_or(true);
            if let Some(dimen) = tables
                .edge_labels
                .get(ei)
                .and_then(|r| r.label.as_ref())
                .map(|l| l.dimen)
            {
                outcome.bb = crate::common::postproc::add_label_bb(outcome.bb, pos, dimen, false);
            }
        }
        let apply_extra = |outcome: &mut crate::layout::neato::router::RouteOutcome,
                           positions: Option<Vec<Option<(f64, f64)>>>,
                           sets: Option<Vec<bool>>,
                           which: u8| {
            let Some(positions) = positions else { return };
            let len = outcome.xlabel_pos.len().max(outcome.head_label_pos.len());
            for (ei, pos) in positions.into_iter().enumerate() {
                if ei >= len {
                    break;
                }
                let Some(pos) = pos else { continue };
                let pos = mk(pos);
                let is_set = sets
                    .as_ref()
                    .and_then(|s| s.get(ei).copied())
                    .unwrap_or(true);
                let (slot, dims) = match which {
                    0 => (
                        &mut outcome.xlabel_pos,
                        tables
                            .edge_labels
                            .get(ei)
                            .and_then(|r| r.xlabel.as_ref())
                            .map(|l| l.dimen),
                    ),
                    1 => (
                        &mut outcome.head_label_pos,
                        tables
                            .edge_labels
                            .get(ei)
                            .and_then(|r| r.head.as_ref())
                            .map(|l| l.dimen),
                    ),
                    _ => (
                        &mut outcome.tail_label_pos,
                        tables
                            .edge_labels
                            .get(ei)
                            .and_then(|r| r.tail.as_ref())
                            .map(|l| l.dimen),
                    ),
                };
                if ei >= slot.len() {
                    continue;
                }
                slot[ei] = Some(pos);
                match which {
                    0 => {
                        if ei < outcome.xlabel_set.len() {
                            outcome.xlabel_set[ei] = is_set;
                        }
                    }
                    1 => {
                        if ei < outcome.head_label_set.len() {
                            outcome.head_label_set[ei] = is_set;
                        }
                    }
                    _ => {
                        if ei < outcome.tail_label_set.len() {
                            outcome.tail_label_set[ei] = is_set;
                        }
                    }
                }
                if let Some(dimen) = dims {
                    outcome.bb =
                        crate::common::postproc::add_label_bb(outcome.bb, pos, dimen, false);
                }
            }
        };
        apply_extra(&mut outcome, sup.edge_xlabel_pos, sup.edge_xlabel_set, 0);
        apply_extra(&mut outcome, sup.head_label_pos, sup.head_label_set, 1);
        apply_extra(&mut outcome, sup.tail_label_pos, sup.tail_label_set, 2);
        // Publishing channels and label anchors (G-INF-02).  Absent fields
        // leave the layout defaults (None/empty) untouched.
        let translate_anchor =
            |a: crate::cgraph::model::LabelAnchor| crate::cgraph::model::LabelAnchor {
                percent: a.percent,
                fixed: a.fixed.map(mk),
            };
        if let Some(v) = sup.node_channels {
            g.layout.node_channel.assign_vec(v);
        }
        if let Some(v) = sup.edge_channels {
            g.layout.edge_channel.assign_vec(v);
        }
        if let Some(v) = sup.node_label_channels {
            g.layout.node_label_channel.assign_vec(v);
        }
        if let Some(v) = sup.edge_label_channels {
            g.layout.edge_label_channel.assign_vec(v);
        }
        if let Some(v) = sup.node_label_anchors {
            g.layout
                .node_label_anchor
                .assign_vec(v.into_iter().map(|a| a.map(translate_anchor)).collect());
        }
        if let Some(v) = sup.node_xlabel_anchors {
            g.layout
                .node_xlabel_anchor
                .assign_vec(v.into_iter().map(|a| a.map(translate_anchor)).collect());
        }
        if let Some(v) = sup.edge_label_anchors {
            g.layout
                .edge_label_anchor
                .assign_vec(v.iter().map(|a| a.map(translate_anchor)).collect());
            apply_supplied_label_anchors(
                v,
                &outcome.splines,
                &mut outcome.label_pos,
                &mut outcome.label_set,
                |ei| {
                    tables
                        .edge_labels
                        .get(ei)
                        .and_then(|r| r.label.as_ref())
                        .map(|l| l.dimen)
                },
                mk,
                &mut outcome.bb,
            );
        }
        if let Some(v) = sup.edge_xlabel_anchors {
            g.layout
                .edge_xlabel_anchor
                .assign_vec(v.iter().map(|a| a.map(translate_anchor)).collect());
            apply_supplied_label_anchors(
                v,
                &outcome.splines,
                &mut outcome.xlabel_pos,
                &mut outcome.xlabel_set,
                |ei| {
                    tables
                        .edge_labels
                        .get(ei)
                        .and_then(|r| r.xlabel.as_ref())
                        .map(|l| l.dimen)
                },
                mk,
                &mut outcome.bb,
            );
        }
        if let Some(v) = sup.head_label_anchors {
            g.layout
                .head_label_anchor
                .assign_vec(v.iter().map(|a| a.map(translate_anchor)).collect());
            apply_supplied_label_anchors(
                v,
                &outcome.splines,
                &mut outcome.head_label_pos,
                &mut outcome.head_label_set,
                |ei| {
                    tables
                        .edge_labels
                        .get(ei)
                        .and_then(|r| r.head.as_ref())
                        .map(|l| l.dimen)
                },
                mk,
                &mut outcome.bb,
            );
        }
        if let Some(v) = sup.tail_label_anchors {
            g.layout
                .tail_label_anchor
                .assign_vec(v.iter().map(|a| a.map(translate_anchor)).collect());
            apply_supplied_label_anchors(
                v,
                &outcome.splines,
                &mut outcome.tail_label_pos,
                &mut outcome.tail_label_set,
                |ei| {
                    tables
                        .edge_labels
                        .get(ei)
                        .and_then(|r| r.tail.as_ref())
                        .map(|l| l.dimen)
                },
                mk,
                &mut outcome.bb,
            );
        }
        if let Some(a) = sup.root_label_anchor {
            g.layout.root_label_anchor = Some(translate_anchor(a));
        }
        if let Some(ch) = sup.root_label_channel {
            g.layout.root_label_channel = Some(ch);
        }
        if let Some(v) = sup.cluster_label_anchors {
            g.layout
                .cluster_label_anchors
                .assign_vec(v.iter().map(|a| a.map(translate_anchor)).collect());
        }
        if let Some(v) = sup.cluster_label_channels {
            g.layout.cluster_label_channels.assign_vec(v);
        }
    }
    #[cfg(feature = "layout-d2-ports")]
    {
        crate::layout::neato::ports::translate_published_geometry(g, translate.0, translate.1);
        for (ei, edge) in g.edges.iter().enumerate() {
            let hidden_route = edge
                .attrs
                .get("ports-paint-hidden")
                .is_some_and(crate::common::map_bool);
            let hidden_label = hidden_route
                || edge
                    .attrs
                    .get("ports-paint-label-hidden")
                    .is_some_and(crate::common::map_bool);
            if hidden_route && let Some(slot) = outcome.splines.get_mut(ei) {
                *slot = None;
            }
            if hidden_label {
                if let Some(slot) = outcome.label_pos.get_mut(ei) {
                    *slot = None;
                }
                if let Some(slot) = outcome.label_set.get_mut(ei) {
                    *slot = false;
                }
                if let Some(slot) = outcome.xlabel_pos.get_mut(ei) {
                    *slot = None;
                }
                if let Some(slot) = outcome.xlabel_set.get_mut(ei) {
                    *slot = false;
                }
                if let Some(slot) = outcome.head_label_pos.get_mut(ei) {
                    *slot = None;
                }
                if let Some(slot) = outcome.head_label_set.get_mut(ei) {
                    *slot = false;
                }
                if let Some(slot) = outcome.tail_label_pos.get_mut(ei) {
                    *slot = None;
                }
                if let Some(slot) = outcome.tail_label_set.get_mut(ei) {
                    *slot = false;
                }
            }
        }
    }
    Ok(GeometryOutcome {
        bb: outcome.bb,
        splines: outcome.splines,
        head_label_pos: outcome.head_label_pos,
        tail_label_pos: outcome.tail_label_pos,
        head_label_set: outcome.head_label_set,
        tail_label_set: outcome.tail_label_set,
        label_pos: outcome.label_pos,
        label_set: outcome.label_set,
        xlabel_pos: outcome.xlabel_pos,
        xlabel_set: outcome.xlabel_set,
        clusters: supplied_clusters,
    })
}
pub(crate) fn grow_bb_by_set_edge_labels(
    tables: &crate::layout::neato::router::RouterTables,
    outcome: &GeometryOutcome,
    ei: usize,
    bb: &mut (Pt, Pt),
) {
    let rec = &tables.edge_labels[ei];
    for (set, pos, dimen) in [
        (
            outcome.label_set[ei],
            outcome.label_pos[ei],
            rec.label.as_ref().map(|l| l.dimen),
        ),
        (
            outcome.head_label_set[ei],
            outcome.head_label_pos[ei],
            rec.head.as_ref().map(|l| l.dimen),
        ),
        (
            outcome.tail_label_set[ei],
            outcome.tail_label_pos[ei],
            rec.tail.as_ref().map(|l| l.dimen),
        ),
        (
            outcome.xlabel_set.get(ei).copied().unwrap_or(false),
            outcome.xlabel_pos.get(ei).copied().flatten(),
            rec.xlabel.as_ref().map(|l| l.dimen),
        ),
    ] {
        if !set {
            continue;
        }
        if let (Some(pos), Some(dimen)) = (pos, dimen) {
            *bb = crate::common::postproc::add_label_bb(*bb, pos, dimen, false);
        }
    }
}
pub(crate) fn compute_bb_at(
    nodes: &[usize],
    tables: &crate::layout::neato::router::RouterTables,
    coords: &[Pt],
) -> (Pt, Pt) {
    if nodes.is_empty() {
        return ((0.0, 0.0), (0.0, 0.0));
    }
    let mut bb: (Pt, Pt) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for &n in nodes {
        let info = &tables.nodes[n];
        let (ptf, s2) = (coords[n], (info.lw + info.rw, info.ht));
        bb.0.0 = bb.0.0.min(ptf.0 - s2.0 / 2.0);
        bb.0.1 = bb.0.1.min(ptf.1 - s2.1 / 2.0);
        bb.1.0 = bb.1.0.max(ptf.0 + s2.0 / 2.0);
        bb.1.1 = bb.1.1.max(ptf.1 + s2.1 / 2.0);
    }
    bb
}
pub(crate) fn neato_set_aspect_engine(
    g: &Graph,
    scope: &Scope,
    _tables: &crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
    bb: &mut (Pt, Pt),
) -> bool {
    if !scope.path.is_empty() {
        return false;
    }
    #[derive(PartialEq, Clone, Copy)]
    enum RatioKind {
        None,
        Value,
        Fill,
        Compress,
        Auto,
        Expand,
    }
    let (ratio_kind, ratio_v) = match g.attr(&[], AttrCat::Graph, "ratio") {
        Some("auto") => (RatioKind::Auto, 0.0),
        Some("compress") => (RatioKind::Compress, 0.0),
        Some("expand") => (RatioKind::Expand, 0.0),
        Some("fill") => (RatioKind::Fill, 0.0),
        Some(other) => {
            let r = crate::common::strconv::c_strtod(other)
                .map(|(v, _)| v)
                .unwrap_or(0.0);
            if r > 0.0 {
                (RatioKind::Value, r)
            } else {
                (RatioKind::None, 0.0)
            }
        }
        None => (RatioKind::None, 0.0),
    };
    if ratio_kind == RatioKind::None {
        return false;
    }
    let size: Option<(f64, f64)> = g.attr(&[], AttrCat::Graph, "size").and_then(|p| {
        let (x, used) = crate::common::strconv::c_strtod(p)?;
        let rest = &p[used..];
        if let Some(r) = rest.strip_prefix(',') {
            let (y, _) = crate::common::strconv::c_strtod(r)?;
            if x > 0.0 && y > 0.0 {
                return Some((x * 72.0, y * 72.0));
            }
            None
        } else if x > 0.0 {
            Some((x * 72.0, x * 72.0))
        } else {
            None
        }
    });
    let (xf, yf) = match ratio_kind {
        RatioKind::Fill => {
            let Some((sx, sy)) = size else { return false };
            let xf = sx / bb.1.0;
            let yf = sy / bb.1.1;
            if xf < 1.0 || yf < 1.0 {
                if xf < yf {
                    (1.0, yf / xf)
                } else {
                    (xf / yf, 1.0)
                }
            } else {
                (xf, yf)
            }
        }
        RatioKind::Expand => {
            let Some((sx, sy)) = size else { return false };
            let xf = sx / bb.1.0;
            let yf = sy / bb.1.1;
            if xf > 1.0 && yf > 1.0 {
                let scale = xf.min(yf);
                (scale, scale)
            } else {
                return false;
            }
        }
        RatioKind::Value => {
            let desired = ratio_v;
            let actual = bb.1.1 / bb.1.0;
            if actual < desired {
                (1.0, desired / actual)
            } else {
                (actual / desired, 1.0)
            }
        }
        _ => return false,
    };
    for c in coords.iter_mut() {
        c.0 *= xf;
        c.1 *= yf;
    }
    bb.0.0 *= xf;
    bb.0.1 *= yf;
    bb.1.0 *= xf;
    bb.1.1 *= yf;
    true
}
use crate::common::iter::IteratorExt as _;
