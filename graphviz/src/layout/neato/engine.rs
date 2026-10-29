//! The `-Kneato` engine — `neato_layout`'s Nop = 0 arm (neatoinit.c:1341-1440)
//! behind the P25 [`LayoutEngine`] trait, plus the solver dispatch
//! (`neatoLayout`), the MODE_MAJOR wrapper (`majorization`), `kkNeato` and
//! the attribute resolutions (`neatoMode`/`neatoModel`/`checkStart`/
//! `checkExp`/`initRegular`/`setSeed`).
//!
//! # The DIGCOLA modes
//!
//! `mode=hier` (DIGCOLA) and `mode=ipsep` (IPSEPCOLA) both run end to
//! end: the prologue (checkStart/checkExp/makeGraphData) plus
//! `stress_majorization_with_hierarchy` and
//! `stress_majorization_cola`.  The DEV-009 aborts that remain are
//! the solvers' own crash corners (`Cycle Error!`,
//! `Unsatisfied constraint`, the empty block, a cluster outside the
//! component), each a loud named abort citing its C anchor.  The overlap
//! solvers live in [`crate::layout::neato::adjust`].
//!
//! # RNG (W5RandDrawOrder / W5Drand48DrawOrder / W5Mt19937DrawOrder)
//!
//! The streams are C PROCESS state: `drand48` starts zero-init (X=0), is
//! consumed by the init-time jitters BEFORE any checkStart reseed, and is
//! reseeded by every `checkStart` exit; `rand()` is never reseeded by neato
//! and accumulates ACROSS components (and across graphs of one invocation);
//! `rk_seed(0)` re-runs per sgd call (per component).  The engine works on
//! LOCAL copies of the two process streams and writes them back at every
//! exit ([`ProcessStreams`]'s drop), so a later graph continues the state —
//! the multi-graph semantics of C.  (The nop path keeps W1's own fresh
//! unseeded stream: it never seeds, and on every gated single-graph run the
//! two spellings coincide.)
//!
//! # The KK AGSEQ corners (probed 2026-10-04)
//!
//! `circuit_model`/`mds_model` (neatoinit.c:1223-1270) index their matrices
//! by `AGSEQ(node)` — the 1-BASED global creation sequence — while the
//! tables are `nG × nG` over the component's ND_id space.  Any edge whose
//! endpoint is the LAST-created node (AGSEQ == nG) writes one row past the
//! matrix and the reference SEGFAULTS (gdb: circuit.c:51, rc 139, zero
//! stdout).  The port transcribes the 1-based indexing verbatim (the safe
//! shapes shift the matrix by one row/col and are byte-gated through the
//! solver) and raises the crash-for-crash named abort at the OOB shape —
//! the ledger #37 A6 class (the reference's silent rc 139 is the missing
//! byte oracle).

use crate::cgraph::model::{AttrCat, Graph};
use crate::common::rng::{GlibcRand, Lcg48};
use crate::common::strconv::c_strtol;
use crate::layout::neato::adjust::{
    graph_adjust_mode, remove_overlap_with, sep_factor, AdjustAttrs, AdjustData, AdjustMode,
    AdjustNode, DFLT_MARGIN,
};
use crate::layout::neato::kk::{self, KkTables};
use crate::common::rng::RkState;
use crate::layout::neato::state::{
    self, graph_name, is_fixed, make_graph_data_scoped, scan_graph_mode_scoped,
    scope_graph_display_name, InitKind, NeatoState, Scope, MODE_HIER, MODE_IPSEP, MODE_KK,
    MODE_MAJOR, MODE_SGD, MODEL_CIRCUIT, MODEL_MDS, MODEL_SHORTPATH, MODEL_SUBSET,
};
use crate::layout::neato::stress::{
    stress_majorization_kd_mkernel, NodeView, OPT_SMART_INIT,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

type Pt = (f64, f64);

/// neatoinit.c:58 — `cc_pfx`.
const CC_PFX: &str = "_neato_cc";
/// const.h:142 — `CL_OFFSET`.
const CL_OFFSET: i32 = 8;

/// The two process streams as local copies, written back at the exit — the
/// engine's C-globals discipline (see the module docs).  Every `?` return
/// path funnels through [`neato_layout`]'s single `store()`.
pub(crate) struct ProcessStreams {
    drand48: Lcg48,
    rand: GlibcRand,
}

impl ProcessStreams {
    fn take() -> Self {
        let (drand48, rand) = crate::common::rng::take_process_streams();
        ProcessStreams { drand48, rand }
    }

    fn store(&self) {
        crate::common::rng::store_process_streams(&self.drand48, &self.rand);
    }
}

// ---------------------------------------------------------------------------
// the entry
// ---------------------------------------------------------------------------

/// `neato_layout`'s Nop = 0 arm (neatoinit.c:1361-1439).
pub(crate) fn neato_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut streams = ProcessStreams::take();
    let r = neato_layout_inner(g, ctx, &mut streams);
    streams.store();
    r
}

fn neato_layout_inner(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
) -> Result<(), LayoutFailure> {
    // `do_graph_label` (input.c:711, :830-874) runs in `graph_init`, before the
    // engine's node sizing, so the ROOT label's font-metrics notice precedes
    // every node label's.  The render pass builds the real label later; the
    // once-flag keeps this probe's text and only restores the order on stderr.
    crate::common::shape::text::note_graph_label_metrics(g);
    // :1362 — noTranslate = mapbool(agget(g, "notranslate"))
    let no_translate = match g.attr(&[], AttrCat::Graph, "notranslate") {
        Some(v) => crate::common::map_bool(v),
        None => false,
    };
    // :1363 — PSinputscale = get_inputscale(g)
    let psi = state::get_inputscale(g);
    // :1364 — neato_init_graph(g): setEdgeType + the Ndim half +
    // neato_init_node_edge (the per-node user_pos parse + ED_factor)
    let (ndim, _odim, edge_type) = state::neato_init_graph(g);
    g.layout.ndim = ndim;
    let (st0, bad_pos) = init_node_edge(g, ndim, psi, streams);
    // the router's shape tables (`ND_shape_info` + `gv_nodesize` + chkPort's
    // ports) — the common_init_node slice runs here, where C's
    // neato_init_node_edge runs it
    let mut router_tables = crate::layout::neato::router::RouterTables::build(g, &mut ctx.diagnostics);
    // the node loop's `user_pos` errors print before the edge walk
    // (neato_init_node_edge: the node loop, then the edge loop)
    for (name, raw) in bad_pos {
        record_diag(
            ctx,
            DiagLevel::Err,
            format!("node {name}, position {raw}, expected two doubles\n"),
        );
    }
    // `neato_init_node_edge`'s edge half (neatoinit.c:142-146):
    // `common_init_edge`'s four label records, the `GD_has_labels` bits and
    // the `chkPort` warnings, in C's per-edge interleave — the warnings
    // print at raise time, so they fall between the label errors exactly as
    // in C (agerror.c:86-125)
    router_tables.init_edge_records(g, &mut ctx.diagnostics);
    // the ND_coord table (points, ROOT-indexed): neato_set_aspect's copy
    let mut coords: Vec<Pt> = (0..g.iter_nodes().count()).map(|_| (0.0, 0.0)).collect();

    // :1365-1367 — the mode/model/adjust resolutions (ORDER AS WRITTEN)
    let layout_mode = neato_mode(g, ctx);
    // graphAdjustMode(g, &am, 0) — the landed family's resolver; its
    // diagnostics ride the ctx sink in raise order
    let mut sink: Vec<(DiagLevel, String)> = Vec::new();
    let am = graph_adjust_mode(
        g.attr(&[], AttrCat::Graph, "overlap").filter(|v| !v.is_empty()),
        None,
        &mut sink,
    );
    for (level, text) in sink {
        record_diag(ctx, level, text);
    }
    let model = neato_model(g, ctx);

    // :1368-1379 — the pack resolution (PackModeRule)
    let mut pinfo = crate::layout::support::pack::PackInfo::default();
    let pmode = get_pack_mode_info(g, &mut pinfo);
    let mut pack = get_pack(g);
    if pmode == crate::layout::support::pack::PackMode::Undef {
        // If the user has not indicated packing but we are using the new
        // neato, turn packing on — `layoutMode` is the numeric MODE_*, and
        // MODE_KK == 0 is FALSY: a mode=KK graph with no pack attrs never
        // turns default packing on (PackModeRule, pin 8)
        if pack < 0 && layout_mode != MODE_KK {
            pack = CL_OFFSET;
        }
        pinfo.mode = crate::layout::support::pack::PackMode::Node;
    } else if pack < 0 {
        pack = CL_OFFSET;
    }

    // :1380-1436 — the Pack >= 0 path or the Pack < 0 path; the entry's
    // :1364 neato_init_graph already resolved the edge type (EDGE_TYPE(g))
    let mut outcomes: Vec<GeometryOutcome> = Vec::new();
    // :1428's addCluster runs on the Pack >= 0 path ONLY (neatoinit.c:1380
    // vs :1430) — the Pack < 0 path registers no clusters, so nothing
    // renders (is_a_cluster gates on the attach, not the name alone)
    let mut pos_inches: Vec<Vec<f64>> = Vec::new();
    let cluster_paths: Vec<Vec<usize>> = if pack >= 0 {
        pack_path(g, ctx, streams, layout_mode, model, &am, &mut pinfo, pack, no_translate, ndim, st0, &mut router_tables, &mut coords, edge_type, &mut outcomes, &mut pos_inches)?
    } else {
        single_path(g, ctx, streams, layout_mode, model, &am, no_translate, ndim, st0, &mut router_tables, &mut coords, edge_type, &mut outcomes)?;
        Vec::new()
    };
    let single_outcome = outcomes.first().cloned();

    // :1437 — gv_postprocess(g, !noTranslate); :1439 — PSinputscale restored
    // (the global is unchanged in the port — the engine never writes it)
    postprocess(g, ctx, !no_translate, edge_type, single_outcome, &coords, &router_tables, &outcomes, &cluster_paths, &pos_inches)?;
    let _ = &outcomes;
    Ok(())
}

/// One node's surviving init state (`neato_init_node_edge`'s products).
pub(crate) struct NodeInit {
    /// `ND_pos` rows (inches — the raw attribute values after the
    /// PSinputscale division and the jitter draws).
    pub pos: Vec<Vec<f64>>,
    /// `ND_pos[n][2]` for addZ (post-harvest).
    pub z: Vec<f64>,
    /// `ND_pinned` (P_SET / P_PIN).
    pub pins: Vec<u8>,
}

/// `neato_init_node_edge` (neatoinit.c:128-146): the per-node `user_pos`
/// parse (creation order — the draws ride the PRE-checkStart process
/// drand48 state) and the per-edge `ED_factor` (a dead read on this path —
/// see [`state::edge_factor`]'s docs).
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
    // `user_pos` consumes the LOCAL stream copy (the process state at
    // engine entry — zero-init X=0 on a fresh run)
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
                // `agerrorf("node %s, position %s, expected two doubles\n")`
                // — CONTINUE class on the engine path (the layout finishes);
                // recorded in raise order, drained by the CLI
                bad_pos.push((name, raw));
            }
        }
    }
    (NodeInit { pos, z, pins }, bad_pos)
}

/// `agerr`/`agwarningf` — the record-only shape (DEV-009: the CLI's single
/// drain prints with the prefixes in raise order; nothing prints here).
fn record_diag(ctx: &mut LayoutCtx, level: DiagLevel, text: String) {
    ctx.diagnostics.record(level, text);
}

/// `agerr(AGPREV, …)` — the continuation (appends to the previous record's
/// text; the drain prints the pair as one line).
fn record_prev_diag(ctx: &mut LayoutCtx, text: &str) {
    ctx.diagnostics.record_prev(text);
}

/// `neatoMode` (neatoinit.c:632-660).
pub(crate) fn neato_mode(g: &Graph, ctx: &mut LayoutCtx) -> i32 {
    let mut mode = MODE_MAJOR; // default mode
    if let Some(str) = g.attr(&[], AttrCat::Graph, "mode") {
        if !str.is_empty() {
            mode = match str {
                "KK" => MODE_KK,
                "major" => MODE_MAJOR,
                "sgd" => MODE_SGD,
                // the DIGCOLA/IPSEPCOLA arms compile in (build truth)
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

/// `neatoModel` (neatoinit.c:604-630).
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
                record_prev_diag(ctx, "is inappropriate. Reverting to the shortest path model.\n");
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

/// `getPackModeInfo` (pack.c:1256-1258) — the neato engine's own `agget`
/// read (no GD defaults on this path).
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

/// `getPack(g, -1, CL_OFFSET)` (pack.c:1269-1282).
fn get_pack(g: &Graph) -> i32 {
    let Some(p) = g.attr(&[], AttrCat::Graph, "pack") else {
        return -1;
    };
    crate::layout::support::pack::get_pack_from_attr(Some(p), -1, CL_OFFSET)
}

// ---------------------------------------------------------------------------
// the start/seed family
// ---------------------------------------------------------------------------

/// `setSeed` (neatoinit.c:918-952).  `dflt` is the caller's INIT_*; returns
/// (init, seed) — the seed is written ONLY in the INIT_RANDOM arm (C's
/// `seed = 1` in checkStart stands for every other exit: absent/empty,
/// start=self/regular, or an unrecognized letter-head — neatoinit.c:983/989
/// run `srand48(1)` there).  The INIT_RANDOM arm without a parseable seed
/// reads the CLOCK (neatoinit.c:946-947: `seed = (unsigned) time(NULL)`,
/// written back through `agset(G, "start", ITOS(seed))` — the canon-leaking
/// corner, rng-contract.allium NeatoStartRandomUnseededCorner; the port
/// writes the same epoch shape, never byte-pinned).
pub(crate) fn set_seed(g: &mut Graph, dflt: InitKind) -> (InitKind, i64, bool) {
    let raw = g.attr(&[], AttrCat::Graph, "start");
    let Some(p) = raw else { return (dflt, 1, false) };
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
        // Check for seed value: `!gv_isdigit(*p) || sscanf(p, "%ld", &seed) < 1`
        let head_digit = rest.as_bytes().first().is_some_and(|c| c.is_ascii_digit());
        let parsed = head_digit.then(|| c_strtol(rest)).flatten();
        match parsed {
            Some(v) => seed = v,
            None => {
                // seed = (unsigned) time(NULL); agset(G, "start", ITOS(seed))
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

/// `checkExp` (neatoinit.c:959-967): the `stresswt` attribute through
/// late_int(dflt 2, min 0); 0 or > 2 warns and becomes 2.  The survivor is
/// the `exp` flag slot.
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

/// `late_int(g, sym, dflt, min)` (utils.c:88-96): an undeclared attribute
/// takes the default; else `atoi`-with-min-clamp — the landed
/// `neato_init_graph` shape (strtol LONG-saturating, the `<= i32::MAX`
/// guard, the min clamp after).
pub(crate) fn late_int_graph(g: &Graph, name: &str, dflt: i32, min: i32) -> i32 {
    let raw = match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => raw,
        _ => return dflt,
    };
    match c_strtol(&raw) {
        Some(v) => {
            let v = if v > i32::MAX as i64 { i32::MAX } else { v as i32 };
            if v < min {
                min
            } else {
                v
            }
        }
        None => dflt,
    }
}

/// `initRegular` (neatoinit.c:888-903): the circle of `nG * Spring_coeff`,
/// P_SET pins, Ndim > 2 adds jitter3d (drand48 draws BEFORE the srand48).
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
        pins_by_id[i] = state::P_SET; // ND_pinned(np) = P_SET (neatoinit.c:898)
        if ndim > 2 {
            kk::jitter3d(&mut pos_by_id[i], n_g, ndim, &mut streams.drand48);
        }
        a += da;
    }
}

/// `checkStart` (neatoinit.c:978-991): setSeed, the pos-ignored warning
/// (N_pos is the FIND-ONLY declaration test), initRegular, and srand48 on
/// EVERY exit (the drand48 reseed per component).
pub(crate) struct StartOut {
    pub init: InitKind,
    /// the clock corner fired (the deterministic-writeback deviation) —
    /// read by the oracle pins' shape record
    #[allow(dead_code)]
    pub time_seeded: bool,
}

#[allow(clippy::too_many_arguments)]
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
    streams.drand48 = Lcg48::new(seed); // srand48(seed) on every exit
    StartOut { init, time_seeded }
}

// ---------------------------------------------------------------------------
// the solver dispatch
// ---------------------------------------------------------------------------

/// `neatoLayout` (neatoinit.c:1273-1298): the maxiter resolution, the scan,
/// the nG < 2 / MaxIter < 0 guards, and the dispatch.
///
/// The solvers index by ND_id (the per-component creation-order id); the
/// engine mirrors the positions into `pos_by_id` (nlist order) for the call
/// and writes them back per node afterwards.
#[allow(clippy::too_many_arguments)]
pub(crate) fn neato_layout_component(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    scope: Scope,
    layout_mode: i32,
    model: i32,
    #[allow(unused_variables)] // the W5b dispatch arm's adjust view (dead under the boundary)
    am: &AdjustData,
    ndim: usize,
    st0: &mut NodeInit,
    st: &mut NeatoState,
) -> Result<(), LayoutFailure> {
    // maxiter first (:1280-1287): the `maxiter` attr through atoi (a
    // non-numeric value is 0, a LEGAL MaxIter — it disables iteration)
    let maxiter = match g.attr(&[], AttrCat::Graph, "maxiter") {
        Some(s) => atoi(&s),
        None => match layout_mode {
            MODE_MAJOR => state::DFLT_ITERATIONS,
            MODE_SGD => 30,
            _ => 100 * g.iter_local_nodes(&scope.path).count() as i32,
        },
    };

    // :1289 — scan_graph_mode(g, layoutMode) per COMPONENT
    let mut scope = scope;
    let scan = scan_graph_mode_scoped(g, &mut scope, st, layout_mode, ndim, &mut ctx.diagnostics);
    let n_g = scan.n_v;
    let nlist = scan.nlist;
    st.edge_dist = scan.edge_dist;

    if n_g < 2 || maxiter < 0 {
        return Ok(()); // the component's nodes keep their pre-scan ND_pos
    }

    // the solvers' ND_id-indexed position view
    let mut pos_by_id: Vec<Vec<f64>> = nlist.iter().map(|&n| st0.pos[n].clone()).collect();
    let mut pins_by_id: Vec<u8> = nlist.iter().map(|&n| st0.pins[n]).collect();

    match layout_mode {
        MODE_KK => kk_neato(
            g, ctx, streams, &scope, model, maxiter, ndim, n_g, &nlist, scan.kk,
            &mut pos_by_id, &mut pins_by_id, st,
        )?,
        MODE_SGD => sgd_layout(
            g, ctx, streams, &scope, model, maxiter, n_g, &nlist,
            &mut pos_by_id, &mut pins_by_id, st,
        )?,
        _ => majorization(
            g, ctx, streams, &scope, layout_mode, model, maxiter, ndim, n_g, &nlist,
            &mut pos_by_id, &mut pins_by_id, am, st0, st,
        )?,
    }

    // write the positions back per node
    for (i, &n) in nlist.iter().enumerate() {
        st0.pos[n] = pos_by_id[i].clone();
    }
    Ok(())
}

/// C `atoi` (the maxiter read): the strtol prefix, i32-truncated.
fn atoi(s: &str) -> i32 {
    match c_strtol(s) {
        Some(v) => v as i32,
        None => 0,
    }
}

/// `majorization` (neatoinit.c:1076-1201).
#[allow(clippy::too_many_arguments)]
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
    #[allow(unused_variables)] // the AGSEQ corners' walk lives in the model helpers
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &mut [u8],
    am: &AdjustData,
    #[allow(unused_variables)] // initRegular writes the solver view; st0 carries z
    st0: &mut NodeInit,
    st: &mut NeatoState,
) -> Result<(), LayoutFailure> {
    // neatoinit.c:1089 — `checkStart(g, nv, mode == MODE_HIER ? INIT_SELF :
    // INIT_RANDOM)`: the hier arm's default differs (its W5b solver reads
    // it; the port still runs checkStart for its RNG/warning effects)
    let dflt = if layout_mode == MODE_HIER { InitKind::Self_ } else { InitKind::Random };
    let start = check_start(g, scope, n_g, ndim, dflt, pos_by_id, pins_by_id, streams, ctx);
    let mut opts = check_exp(g, ctx);
    if start.init == InitKind::Self_ {
        opts |= OPT_SMART_INIT;
    }

    // :1107 — makeGraphData BEFORE the dispatch (the boundary shares the
    // prologue — W5bBoundary)
    let mut graph = make_graph_data_scoped(g, scope, st, layout_mode, model).0;

    // :1186 — the dense solver (NodeView reads the ORIGINAL parse states —
    // C's initLayout reads ND_pos while writing d_coords, two arrays here
    // too)
    let orig_pos: Vec<Vec<f64>> = pos_by_id.to_vec();
    let nodes = NodeView { pins: pins_by_id, pos: &orig_pos };
    // the C solver's d_coords is AXIS-major (`coords[k][i]`, k = axis) and
    // starts as `gv_calloc(nv*dim)` — ALL ZERO (neatoinit.c:1094-1098).  The
    // `pos` values are only read by `initLayout` (stress.c:131-162) in the
    // non-smart branch; the smart paths write y themselves and leave x at
    // zero, which is observable for `mode=hier dim=3`.
    let mut d_coords: Vec<Vec<f64>> = vec![vec![0.0f64; n_g]; ndim];
    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        for (i, row) in graph.iter().enumerate() {
            eprintln!("  vtx[{i}] edges={:?} ewgts={:?}", row.edges, row.ewgts);
        }
    }
    // :1114-1183 — the DIGCOLA arm reads `levelsgap` off the graph; the
    // `mode=hier` solver is C's `stress_majorization_with_hierarchy`, whose
    // smart-init default (INIT_SELF) is what put OPT_SMART_INIT in `opts`.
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
        // :1114-1183 — the IPSEPCOLA option block: the edge gap is
        // `levelsgap`, the direction arm `diredgeconstraints`, the overlap arm
        // the `overlap` mode, and the gap twice the separation factor
        let lgap =
            crate::layout::neato::state::late_double_graph(g, "levelsgap", 0.0, -f64::MAX);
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
            g.attr(&[], AttrCat::Graph, "esep").filter(|v| !v.is_empty()),
        );
        let gap = if margin.do_add {
            (2.0 * ps2inch(margin.x), 2.0 * ps2inch(margin.y))
        } else {
            let d = 2.0 * ps2inch(DFLT_MARGIN);
            (d, d)
        };
        // `nsize[i] = ND_width/ND_height` — only the non-overlap generators
        // read it, and the port sizes nodes lazily, so build it on demand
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

    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        eprintln!("solver rv={rv} n={n_g} maxi={maxiter} eps={:e}", st.epsilon);
        for (k, row) in d_coords.iter().enumerate().take(ndim) {
            eprintln!("  out d_coords[{k}]: {:?}", row);
        }
    }
    // :1188-1196 — rv < 0 records "layout aborted" (CONTINUE class) and the
    // coords hold whatever the aborted solver left; otherwise the store-back
    // (`ND_pos(v)[i] = coords[i][ND_id(v)]`) transposes into the node view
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

/// `kkNeato` (neatoinit.c:1241-1270): the four model tables (with the
/// circuit three-pair fallback), then initial_positions → diffeq_model →
/// solve_model.
#[allow(clippy::too_many_arguments)]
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
        // scan_graph_mode allocates the KK tables under !Nop && mode == KK —
        // this dispatch cannot run without them
        return Ok(());
    };
    let mut tab = tab;
    match model {
        MODEL_SUBSET => subset_model(g, scope, st, &mut tab, n_g),
        MODEL_CIRCUIT => {
            if !circuit_model_kk(g, scope, n_g, &mut tab, st) {
                // the THREE-PAIR fallback (:1247-1254)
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
                kk::shortest_path(&mut tab, n_g, ndim, st.initial_dist, &edist_walk(g, scope, st));
            }
        }
        MODEL_MDS => {
            kk::shortest_path(&mut tab, n_g, ndim, st.initial_dist, &edist_walk(g, scope, st));
            mds_model(g, scope, n_g, &mut tab, st);
        }
        _ => {
            kk::shortest_path(&mut tab, n_g, ndim, st.initial_dist, &edist_walk(g, scope, st));
        }
    }

    // :1262 — initial_positions: checkStart AGAIN (the srand48 reseed), the
    // once-per-process start=self warning, then randompos per pos-less node
    kk_initial_positions(g, scope, n_g, ndim, pos_by_id, pins_by_id, streams, ctx);

    // :1263 — diffeq_model (the DIRECTED agfindedge factor lookup)
    let factor_of = |i: usize, j: usize| -> Option<f64> {
        directed_edge_factor(g, scope, nlist, i, j)
    };
    kk::diffeq_model(&mut tab, n_g, ndim, pos_by_id, &factor_of);

    // :1269 — solve_model (the MaxIter warning is ALWAYS-ON)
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

/// `initial_positions`' engine shape (stuff.c:318-339): the re-seeded
/// checkStart, the ONCE warning, the randompos loop.
#[allow(clippy::too_many_arguments)]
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
    let start = check_start(g, scope, n_g, ndim, InitKind::Random, pos_by_id, pins_by_id, streams, ctx);
    if start.init == InitKind::Regular {
        return; // initRegular already placed on the circle
    }
    if start.init == InitKind::Self_ && crate::common::once("sgd-kk start=self once") {
        // the text's "0" is the stale spelling of INIT_SELF (stuff.c:331);
        // the flag is once PER PROCESS (C's static atomic_flag)
        record_diag(
            ctx,
            DiagLevel::Warn,
            "start=0 not supported with mode=self - ignored\n".to_string(),
        );
    }
    for i in 0..n_g {
        if pins_by_id[i] > 0 {
            continue; // hasPos
        }
        kk::randompos(&mut pos_by_id[i], 1, ndim, &mut streams.drand48);
    }
}

/// `subset_model` (neatoinit.c:1203-1218).
fn subset_model(g: &Graph, scope: &Scope, st: &NeatoState, tab: &mut KkTables, n_g: usize) {
    let (mut graph, _ne) = make_graph_data_scoped(g, scope, st, MODE_KK, MODEL_SUBSET);
    let dij = crate::layout::neato::kkutils::compute_apsp_artificial_weights(&mut graph, n_g);
    for i in 0..n_g {
        for j in 0..n_g {
            tab.dist[i][j] = dij[i][j] as f64;
        }
    }
}

/// `circuit_model` (circuit.c:38-64) — the KK path's AGSEQ-indexed form (see
/// the module docs' probed corners).  `false` = singular (the fallback).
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
            // the AGSEQ corner: an index == nG is the probed OOB crash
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

/// `mds_model` (neatoinit.c:1223-1238) — the AGSEQ-indexed form.
fn mds_model(
    g: &Graph,
    scope: &Scope,
    n_g: usize,
    tab: &mut KkTables,
    st: &NeatoState,
) {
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

/// `AGSEQ(n)` — the 1-based global creation sequence (gdb-pinned: the second
/// node of a fresh graph has AGSEQ 2).
pub(crate) fn agseq(n: usize) -> i64 {
    n as i64 + 1
}

/// The KK AGSEQ corner's crash-for-crash abort (the ledger #37 A6 class,
/// probed 2026-10-04): the reference writes one matrix row past the
/// allocation and SEGVs (rc 139, zero stdout, empty stderr — no byte
/// oracle); the port's deliberate abort names the C site, exits 101 with
/// zero stdout.  Never a silently invented value.
fn record_oob_abort(anchor: &'static str) -> ! {
    panic!(
        "neato: the KK model's AGSEQ-indexed matrix write is out of bounds ({anchor}); the reference build segfaults here"
    );
}

/// The per-node `agfstedge` walk as `(ND_id, ED_dist)` pairs —
/// `shortest_path`'s relaxation input.
fn edist_walk<'a>(
    g: &'a Graph,
    scope: &'a Scope,
    st: &'a NeatoState,
) -> impl Fn(usize) -> Vec<(usize, f64)> + 'a {
    let ids: Vec<usize> = {
        let nodes = scope.nodes(g);
        nodes
            .iter()
            .map(|&n| {
                nodes
                    .iter()
                    .position(|&x| x == n)
                    .expect("node in scope")
            })
            .collect()
    };
    move |v: usize| {
        let nodes = scope.nodes(g);
        let Some(&n) = nodes.get(v) else { return Vec::new() };
        scope
            .edges_of(g, n)
            .into_iter()
            .filter_map(|ei| {
                let e = &g.edges[ei];
                if e.tail == e.head {
                    return None; // ignore loops
                }
                let other = if e.tail == n { e.head } else { e.tail };
                // the other endpoint's ND_id (its position in creation order)
                let pos = nodes.iter().position(|&x| x == other)?;
                Some((ids[pos], st.edge_dist.get(ei).copied().unwrap_or(1.0)))
            })
            .collect()
    }
}

/// `diffeq_model`'s DIRECTED `agfindedge(G, nlist[i], nlist[j])` lookup —
/// Some(ED_factor) when an edge with TAIL nlist[i] and HEAD nlist[j] exists
/// (KkDiffeqRule: the reversed storage gets NO weight).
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

/// the run's Ndim (`GD_ndim(g->root)`) — randompos's jitter test reads the
/// global, not the caller's notion.
fn st0_ndim(g: &Graph) -> usize {
    g.layout.ndim.max(2)
}

/// `sgd` (sgd.c:139-255) — the MODE_SGD dispatch.
#[allow(clippy::too_many_arguments)]
fn sgd_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    scope: &Scope,
    model: i32,
    maxiter: i32,
    n_g: usize,
    #[allow(unused_variables)] // the CSR walk goes through the scope
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &mut [u8],
    st: &mut NeatoState,
) -> Result<(), LayoutFailure> {
    // the CSR adjacency (extract_adjacency's agfstedge walk per node,
    // loops skipped, multiedges kept, weights = ED_dist)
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
    let fixed: Vec<bool> = pins_by_id.iter().map(|&p| is_fixed(p)).collect();

    // initial_positions runs BEFORE rk_seed (sgd.c:196 → :213) — the
    // drand48 draws + the checkStart reseed; randompos tests the GLOBAL
    // Ndim (stuff.c:314), so a dim>2 graph jitters here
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

// ---------------------------------------------------------------------------
// the pack decision paths + the post pipeline
// ---------------------------------------------------------------------------

/// The engine's per-node shape record for the adjust family's `makeInfo`
/// (wired through [`run_adjust`]).
/// (the `shapeOf` + `poly_init` resolution, common's shape stack).
/// `shapeOf` + `ND_shape_info` for the adjust family's poly builders, from
/// the init-time tables (the `common_init_node` run that sized the node).
/// The `width_in`/`height_in` AdjustNode feeds ride `dims` — C's adjust
/// family reads the poly_init-sized `ND_width`/`ND_height` (shapes.c:2372-
/// 2378 write the sized bb back in inches), not the raw attributes.
pub(crate) fn engine_node_shape(
    g: &Graph,
    id: usize,
    info: &crate::layout::neato::router::NodeShapeInfo,
) -> crate::layout::neato::poly::NodeShape {
    let samplepoints = samplepoints_attr(g, id);
    if let Some(poly) = &info.poly {
        if poly.sides < 3 {
            // the genRound family: the sized dims drive genRound, and the
            // CIRCLE kind needs `poly->regular` (poly.c:140/:236)
            return crate::layout::neato::poly::NodeShape::Round {
                width_in: info.dims.width,
                height_in: info.dims.height,
                samplepoints,
                regular: poly.regular,
            };
        }
        let shape_name =
            crate::common::shape::text::late_nnstring_node(g, id, "shape", "ellipse");
        return crate::layout::neato::poly::NodeShape::Polygon {
            // C reads poly->vertices[0..sides] — ring 0 of the
            // periphery-major table (poly.c:153/:225)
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
        // SH_RECORD — field_t::b (shapes.c:245-249/:176-180)
        return crate::layout::neato::poly::NodeShape::Record { b: record.b };
    }
    // no init-time shape info (the unbound fallback): the sized dims with
    // no periphery ring
    crate::layout::neato::poly::NodeShape::Round {
        width_in: info.dims.width,
        height_in: info.dims.height,
        samplepoints,
        regular: false,
    }
}

/// genRound's `samplepoints` read (poly.c:94-98): `agget` then `atoi`; an
/// absent attribute is 0 (→ DFLT_SAMPLE).
fn samplepoints_attr(g: &Graph, id: usize) -> Option<i64> {
    g.node_attr(id, "samplepoints").map(|v| atoi(v) as i64)
}

/// `adjustNodes`' engine slice — `removeOverlapWith(gc, &am)` per layout
/// unit: the AdjustNode rows (creation order, ND_pos inches) + the
/// positions.
///
/// The `pos_by_id` index rebuild per walk is O(n²) over the scope — the
/// solver path's own positions ride the same rows, so the shape mirrors C's
/// ND_pos indirection; PERF(port): a per-scope id table if this ever shows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_adjust(
    g: &Graph,
    scope: &Scope,
    #[allow(unused_variables)] // the solver state's ED_dist/Epsilon ride the rows
    st: &NeatoState,
    am: &AdjustData,
    pos_by_id: &mut [Vec<f64>],
    nlist: &[usize],
    ctx: &mut LayoutCtx,
    tables: &crate::layout::neato::router::RouterTables,
) -> Result<bool, LayoutFailure> {
    // the ND_id map, computed ONCE: `scope_id` is a pure function of
    // (scope, g, n) and g is immutable here, so hoisting the O(nlist × N)
    // `nodes().position()` scans (one full `Scope::nodes` dict walk per
    // node, three times over) to a single walk is value-identical by
    // construction (the T9-C1/ledger #34 cache class).
    let order = scope.nodes(g);
    let id_of: std::collections::HashMap<usize, usize> =
        order.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    let nodes_rows: Vec<AdjustNode> = nlist
        .iter()
        .map(|&n| {
            // the shape view + the poly_init-sized ND_width/ND_height
            // (shapes.c:2372-2378 write the sized bb back in inches) —
            // both from the init-time tables, C's ND_shape_info reads
            let id = id_of[&n];
            AdjustNode {
                pos: (pos_by_id[id][0], pos_by_id[id][1]),
                width_in: tables.nodes[n].dims.width,
                height_in: tables.nodes[n].dims.height,
                shape: engine_node_shape(g, n, &tables.nodes[n]),
                is_cluster: false,
                is_lnode: false,
            }
        })
        .collect();
    let mut positions: Vec<(f64, f64)> = nlist
        .iter()
        .map(|&n| {
            let id = id_of[&n];
            (pos_by_id[id][0], pos_by_id[id][1])
        })
        .collect();
    let attr = AdjustAttrs {
        normalize: g.attr(&[], AttrCat::Graph, "normalize").filter(|v| !v.is_empty()),
        scale: g.attr(&[], AttrCat::Graph, "scale").filter(|v| !v.is_empty()),
        sep: g.attr(&[], AttrCat::Graph, "sep").filter(|v| !v.is_empty()),
        esep: g.attr(&[], AttrCat::Graph, "esep").filter(|v| !v.is_empty()),
        voro_margin: g.attr(&[], AttrCat::Graph, "voro_margin").filter(|v| !v.is_empty()),
        // normalize's reference edge (adjust.c:739-742): the first node in
        // agfstnode order carrying an agfstout edge; its (tail, head) as
        // indices into the nlist view normalize() rotates
        first_out_edge: nlist.iter().enumerate().find_map(|(i, &n)| {
            let e = *scope.out_edges(g, n).first()?;
            let h = nlist
                .iter()
                .position(|&m| m == g.edges[e].head)
                .expect("scope out-edge head outside the scope's node list");
            Some((i, h))
        }),
        // `agfindedge(g, p->np, nxp->np)` (constraint.c:242) over the ROW
        // indices: an undirected root matches either direction
        has_edge: Some(&|a: usize, b: usize| {
            let (na, nb) = (nlist[a], nlist[b]);
            g.find_edge(&[], na, nb, None).is_some()
                || (matches!(g.kind, crate::cgraph::model::GraphKind::Graph)
                    && g.find_edge(&[], nb, na, None).is_some())
        }),
    };
    let mut sink: Vec<(DiagLevel, String)> = Vec::new();
    let ret = remove_overlap_with(&nodes_rows, &mut positions, am, &attr, &mut sink)?;
    for (level, text) in sink {
        record_diag(ctx, level, text);
    }
    // the adjusted positions land back in the ND_id view (the hoisted map)
    for (i, &n) in nlist.iter().enumerate() {
        let id = id_of[&n];
        pos_by_id[id][0] = positions[i].0;
        pos_by_id[id][1] = positions[i].1;
    }
    Ok(ret)
}

/// `addZ` (neatoinit.c:1303-1315) — the LANDED add_z over the engine's
/// ND_pos[n][2] harvest.
fn add_z_engine(g: &mut Graph, ndim: usize, st0: &NodeInit) {
    state::add_z(g, ndim, &st0.z);
}

/// ND_pos's third axis IS the z harvest after any solver ran (the solvers
/// write ND_pos in place); the parse-time z stands only where nothing
/// wrote.
fn sync_z(st0: &mut NodeInit) {
    for (z, pos) in st0.z.iter_mut().zip(st0.pos.iter()) {
        if pos.len() > 2 {
            *z = pos[2];
        }
    }
}

/// `is_a_cluster` (utils.c:695-699) for a ROOT subgraph: the name starts
/// "cluster" CASE-INSENSITIVELY or the `cluster` attribute is mapBool-true.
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

/// `cluster_map` (neatoinit.c:198-245) — the IPSEPCOLA cluster membership.
/// Every ROOT subgraph whose name starts `cluster` contributes its nodes (in
/// `agfstnode` order, i.e. the model's local walk); the remaining nodes are
/// the "top level".  C runs this on the COMPONENT graph `g`: the member scan
/// compares `AGSEQ` against `agfstnode(g)`, so a cluster node outside the
/// component leaves `ind == agnnodes(g)` and `bitarray_set` (neatoinit.c:230)
/// trips `util/bitarray.h:81` — every multi-component graph with a cluster
/// aborts in the reference.  The indices C stores are component-local, which
/// is also what the VPSC variable set expects.  A node claimed by two
/// clusters makes the `ntoplevel` bookkeeping underflow, so the port keeps
/// that guard as a loud named abort too.
fn cluster_map(g: &Graph, scope: &Scope) -> crate::layout::neato::quad_prog_vpsc::ClusterData {
    use crate::layout::neato::quad_prog_vpsc::ClusterData;
    let nodes = scope.nodes(g);
    let n = nodes.len();
    let id_of: std::collections::BTreeMap<usize, usize> =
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
        let members: Vec<usize> = g
            .iter_local_nodes(&path)
            .map(|(id, _)| {
                // C scans agfstnode(g) for the cluster node's AGSEQ and falls
                // through with ind == agnnodes(g); bitarray_set then trips the
                // bounds assert.  A cluster node outside this component is
                // therefore a reference abort, not a layout.
                *id_of.get(&id).unwrap_or_else(|| {
                    panic!(
                        concat!(
                            "neato: cluster_map: bitarray_set: out of bounds access ",
                            "(neatoinit.c:230; util/bitarray.h:81) — a cluster node is ",
                            "not in this component; the reference build SIGABRTs here"
                        )
                    )
                })
            })
            .collect();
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
    let toplevel: Vec<usize> = (0..n).filter(|&i| !assigned[i]).collect();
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

/// `ND_width`/`ND_height` per node (inches) for the IPSEPCOLA non-overlap
/// constraints.  C sizes every node in `neato_init_node_edge`; the port
/// defers that to the router tables, so the constraint pass builds the two
/// values it needs through the same `common_init_node` call (the once-per-
/// font notices keep their single print).
fn ipsep_node_sizes(g: &mut Graph, diag: &mut crate::layout::Diagnostics) -> Vec<(f64, f64)> {
    let ids: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
    ids.into_iter()
        .map(|id| {
            let init = crate::layout::support::nodeinit::common_init_node(g, id, diag, None);
            (init.poly_w, init.poly_h)
        })
        .collect()
}

/// `add_cluster` (neatoinit.c:434-442) + `addCluster` (:1317-1330): per ROOT
/// subgraph in creation order — attach, do_graph_label, compute_bb.  The
/// canon trace rides the engine's own bookkeeping (the clusters enter the
/// post state's graph list).
fn add_cluster(g: &Graph, clusters: &mut Vec<Vec<usize>>) {
    clusters.clear();
    for i in 0..g.subgraphs.len() {
        let path = vec![i];
        if is_a_cluster(g, &path) {
            clusters.push(path);
        }
    }
}

/// The node's TextLabel record for the shape sizing — the same make_label
/// slice `common_init_node` runs (the font + the raw text; the html split is
/// make_label's).
/// `compute_bb` (utils.c:633-691) over the engine's tables: nodes
/// (wired by the svg increment's caller).
/// (ND_coord ± xsize/2), routed splines, labels, clusters.  Returns
/// `(LL, UR)`.
#[allow(dead_code)] // the W5 svg increment's caller
pub(crate) fn compute_bb_engine(
    coords: &[crate::layout::neato::splines::Pt],
    node_hw: &[(f64, f64)],
    splines: &[Option<crate::cgraph::model::Spline>],
    cluster_bbs: &[(crate::layout::neato::splines::Pt, crate::layout::neato::splines::Pt)],
    live: &[bool],
) -> (crate::layout::neato::splines::Pt, crate::layout::neato::splines::Pt) {
    use crate::layout::neato::splines::Pt;
    // `live` is `agfstnode`'s view over the arena (`Graph::node_live`):
    // an empty slice means no node was ever deleted (the sfdp caller), so
    // every row counts.  utils.c:641-646 counts `agnnodes(g)`, not the
    // arena — neato's `-x` Reduce (stuff.c:216-227) leaves dead records behind.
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
        bb.0 .0 = bb.0 .0.min(ll.0);
        bb.0 .1 = bb.0 .1.min(ll.1);
        bb.1 .0 = bb.1 .0.max(ur.0);
        bb.1 .1 = bb.1 .1.max(ur.1);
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
                bb.0 .0 = bb.0 .0.min(p.0);
                bb.0 .1 = bb.0 .1.min(p.1);
                bb.1 .0 = bb.1 .0.max(p.0);
                bb.1 .1 = bb.1 .1.max(p.1);
            }
        }
    }
    for (ll, ur) in cluster_bbs {
        expand(&mut bb, *ll, *ur);
    }
    bb
}

/// `spline_edges` (neatosplines.c:836-855): compute_bb, translate ND_pos to
/// the origin by the bb's LL (PS2INCH), shift the cluster bbs, then
/// spline_edges0(g, true).  THE W5 SVG INCREMENT wires the caller (the
/// router hand-off is the W1 seam's completion); until then the placed
/// geometry surfaces stop at the aspect pass.
/// the origin by the bb's LL (PS2INCH), shift the cluster bbs, then
/// spline_edges0(g, true).
#[allow(dead_code)] // the W5 svg increment's caller
fn spline_edges(
    coords: &mut [crate::layout::neato::splines::Pt],
    bb: &mut (crate::layout::neato::splines::Pt, crate::layout::neato::splines::Pt),
) {
    // compute_bb ran at the caller
    let offset = (ps2inch(bb.0 .0), ps2inch(bb.0 .1));
    for c in coords.iter_mut() {
        c.0 -= offset.0;
        c.1 -= offset.1;
    }
    bb.0 .0 -= offset.0;
    bb.0 .1 -= offset.1;
    bb.1 .0 -= offset.0;
    bb.1 .1 -= offset.1;
    // spline_edges0(g, true) — the aspect pass + the router (the W1 seam's
    // completion is this wave's router increment)
}

/// `doEdges` (neatoinit.c:1335-1339): compute_bb then spline_edges0(g, true).
#[allow(dead_code)] // the W5 svg increment's caller
fn do_edges(coords: &mut [crate::layout::neato::splines::Pt], #[allow(unused_variables)] bb: &mut (crate::layout::neato::splines::Pt, crate::layout::neato::splines::Pt)) {
    // compute_bb(g) ran at the caller (the bb is in); spline_edges0's aspect
    // pass copies ND_pos → ND_coord at POINTS_PER_INCH
    for c in coords.iter_mut() {
        *c = (crate::common::shape::POINTS_PER_INCH * c.0, crate::common::shape::POINTS_PER_INCH * c.1);
    }
}

/// `PS2INCH` (geom.h:64).
#[allow(dead_code)] // the W5 svg increment's caller
fn ps2inch(v: f64) -> f64 {
    v / crate::common::shape::POINTS_PER_INCH
}

/// The per-component driver `neatoLayout` + `removeOverlapWith` (the C
/// caller's :1393-1394/:1411-1412/:1431-1432 sequence).
#[allow(clippy::too_many_arguments)]
fn layout_and_adjust(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    streams: &mut ProcessStreams,
    scope: Scope,
    layout_mode: i32,
    model: i32,
    am: &AdjustData,
    ndim: usize,
    st0: &mut NodeInit,
    tables: &crate::layout::neato::router::RouterTables,
) -> Result<(), LayoutFailure> {
    let mut st = NeatoState::default();
    neato_layout_component(g, ctx, streams, scope.clone(), layout_mode, model, am, ndim, st0, &mut st)?;
    // removeOverlapWith(gc, &am) — the solver's positions (inches) feed the
    // adjust family; the ND_id view is rebuilt for the walk
    let nlist = scope.nodes(g);
    let mut pos_by_id: Vec<Vec<f64>> = nlist.iter().map(|&n| st0.pos[n].clone()).collect();
    run_adjust(g, &scope, &st, am, &mut pos_by_id, &nlist, ctx, tables)?;
    for (i, &n) in nlist.iter().enumerate() {
        st0.pos[n] = pos_by_id[i].clone();
    }
    Ok(())
}

/// The Pack >= 0 path (neatoinit.c:1380-1429).
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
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
    // :1386 — pccomps(g, &n_cc, cc_pfx, &pin) — the LANDED ccomps; the
    // pinned predicate is isPinned (macros.h:17) — `ND_pinned == P_PIN` —
    // NOT hasPos: a plain `pos` (P_SET) node is *not* pinned here, so with
    // a `!` node present it lands in pccomps' second loop and forms its own
    // component (probe: `a [pos="0,0!"]; b [pos="3,1"]` scans as two 1-node
    // ccs and rides the pack; the P_SET b must not merge into a's component)
    let mut marks = crate::layout::support::ccomps::MarkStore::new();
    let is_pinned = |n: usize| -> bool {
        // the pins are the parse states (root-indexed)
        n < st0.pins.len() && st0.pins[n] == state::P_PIN
    };
    let (components, pin) = crate::layout::support::ccomps::pccomps(g, &[], Some(CC_PFX), &mut marks, is_pinned);
    let n_cc = components.len();
    if n_cc > 1 {
        for comp in &components {
            // :1392 — graphviz_node_induce(gc, NULL) (the root's edges)
            crate::layout::support::ccomps::node_induce(g, &comp.path, &comp.members, None);
            let scope = scope_from_path(g, &comp.path);
            // :1393-1394 — neatoLayout(g, gc, …) + removeOverlapWith(gc, &am)
            layout_and_adjust(g, ctx, streams, scope.clone(), layout_mode, model, am, ndim, &mut st0, router_tables)?;
            // :1395 — setEdgeType(gc, EDGETYPE_LINE) — a SECOND store on the
            // component (the entry's ran on the root; C re-runs it here per
            // component, same args, same result)
            let _et = state::set_edge_type(g, state::EDGETYPE_LINE);
            // :1396/:1397 — doEdges(gc) / spline_edges(gc)
            let outcome = geometry_stage(g, &scope, &mut router_tables, &mut coords, no_translate, edge_type, &mut st0, &mut ctx.diagnostics)?;
            outcomes.push(outcome);
        }
        // :1399-1407 — the pack
        if pin {
            pinfo.fixed = Some({
                let mut v = vec![false; n_cc];
                v[0] = true;
                v
            });
        }
        pinfo.margin = pack as u32;
        pinfo.do_splines = true;
        // :1404-1407 — packGraphs(n_cc, cc, g, &pinfo): the polyomino pack
        // over per-component node boxes (genPoly's node arm), then the
        // placement shift per component (pack.c:1000-1054's shift loop).
        // The merged spline table is root-edge indexed — the components
        // partition the root's edges.
        let mut merged: Vec<Option<crate::cgraph::model::Spline>> =
            (0..g.edges.len()).map(|_| None).collect();
        for outcome in outcomes.iter() {
            for (ei, spl) in outcome.splines.iter().enumerate() {
                // the components partition the root's edges: only a routed
                // spline claims its slot (the postprocess merge's guard)
                if ei < merged.len() && merged[ei].is_none() {
                    merged[ei] = spl.clone();
                }
            }
        }
        let mut packs: Vec<crate::layout::support::pack::NodePackGraph> =
            Vec::with_capacity(n_cc);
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
            // the component bb (C's polyGraphs:801-824 — `compute_bb(g);
            // bbs[i] = GD_bb(g)` AFTER the per-component spline_edges): C
            // REBUILDS the box from the node boxes plus every RAW ED_spl
            // list point of the component's out-edges, so a control point
            // that update_bb_bz's refined-curve cover left out still enters
            // here (pgram's core bb LL.y = -64.9413 comes from one; the
            // router-grown box bottoms out higher, and the pack step/perim
            // arithmetic amplifies the difference into wrong placements).
            // The genPoly CELLS stay node-box based (pack.c's genPoly node
            // arm).  An empty graph is C's (0,0)-(0,0) early return
            // (utils.c:641-645).
            let bb: (Pt, Pt) = if nodes.is_empty() {
                ((0.0, 0.0), (0.0, 0.0))
            } else {
                let mut bb = compute_bb_at(&c_nodes, router_tables, &coords);
                for spl in outcomes[ci].splines.iter().flatten() {
                    for bez in &spl.list {
                        for p in &bez.list {
                            bb.0 .0 = bb.0 .0.min(p.0);
                            bb.0 .1 = bb.0 .1.min(p.1);
                            bb.1 .0 = bb.1 .0.max(p.0);
                            bb.1 .1 = bb.1 .1.max(p.1);
                        }
                    }
                }
                // C's compute_bb label arms (utils.c:669-682): a SET
                // ED_label (the self-arc members') and the SET head/tail
                // records makePortLabels placed enter via addLabelBB
                for ei in 0..outcomes[ci].label_pos.len() {
                    grow_bb_by_set_edge_labels(router_tables, &outcomes[ci], ei, &mut bb);
                }
                bb
            };
            packs.push(crate::layout::support::pack::NodePackGraph { bb, nodes, out_edges });
        }
        if let Some(places) = crate::layout::support::pack::poly_graphs_nodes(&mut packs, pinfo) {
            // shiftGraphs (pack.c:1049-1075) — each graph's ND_pos (inches,
            // not carried past the solver here), ND_coord, splines and label
            // records shift by the placement.  The only label records SET
            // at this point are the self-arc members' `ED_label` rows and
            // makePortLabels' head/tail rows (both set during routing), and
            // C's shiftEdge shifts those with the splines; everything else
            // (the exterior labels) is placed later by addXLabels.  The
            // solver's ND_pos third axis is harvested by addZ below.
            for (ci, (comp, place)) in components.iter().zip(places.iter()).enumerate() {
                let scope_c = scope_from_path(g, &comp.path);
                let members: Vec<usize> = scope_c.nodes(g);
                for &n in &members {
                    coords[n].0 += place.0;
                    coords[n].1 += place.1;
                    // pack.c:1060-1065 -- shiftGraphs moves ND_pos by
                    // PS2INCH(dx) and ND_coord by dx.  The two are NOT the
                    // same number: 72*(pos + dx/72) differs from 72*pos + dx
                    // by ~2^-47, and addCluster's compute_bb (utils.c:650)
                    // reads 72*ND_pos, so the inch copy is load-bearing.
                    st0.pos[n][0] += place.0 / crate::common::shape::POINTS_PER_INCH as f64;
                    st0.pos[n][1] += place.1 / crate::common::shape::POINTS_PER_INCH as f64;
                }
                for (ei, e) in g.edges.iter().enumerate() {
                    if members.contains(&e.tail) || members.contains(&e.head) {
                        // C's shiftEdge (pack.c:974-996): the label records
                        // ride doSplines — ED_label/xlabel/head_label/
                        // tail_label pos shift with the splines.  The shift
                        // is UNCONDITIONAL: a record still sitting at (0,0)
                        // (an exterior label addXLabels has not placed yet)
                        // ends up at -place, and -Tplain prints that raw pos.
                        let o = &mut outcomes[ci];
                        for (row, name) in [
                            (&mut o.label_pos, "label"),
                            (&mut o.head_label_pos, "headlabel"),
                            (&mut o.tail_label_pos, "taillabel"),
                        ] {
                            if row[ei].is_none()
                                && crate::layout::support::nodeinit::edge_has_label_record(
                                    g, ei, name,
                                )
                            {
                                row[ei] = Some((0.0, 0.0));
                            }
                            if let Some(p) = row[ei].as_mut() {
                                p.0 += place.0;
                                p.1 += place.1;
                            }
                        }
                        if let Some(sp) = &mut merged[ei] {
                            for bez in &mut sp.list {
                                bez.list = bez
                                    .list
                                    .iter()
                                    .map(|p| (p.0 + place.0, p.1 + place.1))
                                    .collect();
                                // C's ED_spl carries the arrow ends INSIDE
                                // the beziers (bz.sp = bz.list[0],
                                // bz.ep = bz.list[bz.size-1]), so the list
                                // shift moves them; this port's separate
                                // sp/ep fields must follow the same shift
                                // or the arrowheads (arrow_gen's p) stay at
                                // the pre-pack positions (the
                                // custom-selfloop 14pt arrow class)
                                bez.sp.0 += place.0;
                                bez.sp.1 += place.1;
                                bez.ep.0 += place.0;
                                bez.ep.1 += place.1;
                            }
                        }
                    }
                }
            }
        }
        // :1416 — compute_bb(g) (utils.c:633-691) over the PACKED geometry:
        // the root's nodes (coord ± xsize/2) and every routed spline point.
        // The merged table is the root's ED_spl state — C's per-component
        // edge records die with the component subgraphs at :1420-1426 — so
        // outcome[0] carries the root's post-pack geometry and the rest go
        // neutral (postprocess's merge then reads exactly these).
        let node_hw: Vec<(f64, f64)> = (0..coords.len())
            .map(|n| {
                let info = &router_tables.nodes[n];
                (info.lw + info.rw, info.ht)
            })
            .collect();
        // utils.c:650 -- coord(n) = POINTS_PER_INCH * ND_pos.  After the
        // pack shift ND_pos and ND_coord diverge by an ULP (see the
        // shiftGraphs note above); C rebuilds the root box from the INCH
        // copy.
        let inch_coords: Vec<Pt> = (0..coords.len())
            .map(|n| {
                (
                    crate::common::shape::POINTS_PER_INCH as f64 * st0.pos[n][0],
                    crate::common::shape::POINTS_PER_INCH as f64 * st0.pos[n][1],
                )
            })
            .collect();
        let mut packed_bb =
            compute_bb_engine(&inch_coords, &node_hw, &merged, &[], &g.node_live());
        // C's compute_bb label arms (utils.c:669-671): the root's SET
        // ED_label records — the self-arc members', shifted with the pack —
        // enter via addLabelBB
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
        // :1410-1415 — the whole graph, once, WITHOUT packing
        let root_scope = Scope::root(g);
        layout_and_adjust(g, ctx, streams, root_scope.clone(), layout_mode, model, am, ndim, &mut st0, router_tables)?;
        let outcome = geometry_stage(g, &root_scope, &mut router_tables, &mut coords, no_translate, edge_type, &mut st0, &mut ctx.diagnostics)?;
        // :1415 — compute_bb(g) (utils.c:633-691) over the routed geometry,
        // REPLACING the router's grown box: C rebuilds GD_bb from the node
        // boxes and every RAW ED_spl list point, and a multiedge bulge's
        // control point can stick out above update_bb_bz's refined-curve
        // cover (the custom-multiedge 1.7pt height class — ref bb UR.y
        // 53.31617 vs the curve cover's ~50.76, probed at addXLabels).
        // addCluster (:1428) has not run yet and no label record is set
        // (addXLabels runs in gv_postprocess), so the cluster and set-label
        // arms are empty here exactly as in C.
        let node_hw: Vec<(f64, f64)> = (0..coords.len())
            .map(|n| {
                let info = &router_tables.nodes[n];
                (info.lw + info.rw, info.ht)
            })
            .collect();
        let bb = compute_bb_engine(&coords, &node_hw, &outcome.splines, &[], &g.node_live());
        let mut bb = bb;
        // C's compute_bb label arm (utils.c:669-671): a SET ED_label (the
        // self-arc members') enters via addLabelBB
        for ei in 0..outcome.label_pos.len() {
            grow_bb_by_set_edge_labels(router_tables, &outcome, ei, &mut bb);
        }
        outcomes.push(GeometryOutcome {
            bb,
            ..outcome
        });
    }

    // :1416-1417 — compute_bb(g); addZ(g) (the z harvest reads the solver's
    // ND_pos third axis)
    sync_z(&mut st0);
    add_z_engine(g, ndim, &st0);

    // :1420-1426 — the component subgraphs are DELETED (engine-created:
    // net-zero canon)
    let mut paths: Vec<Vec<usize>> = components.iter().map(|c| c.path.clone()).collect();
    // deepest-last creation order: deleting by first index keeps the later
    // paths' first index valid only if we delete from the END — reverse
    // creation order makes each removal positional-safe
    paths.reverse();
    for p in paths {
        if p.len() == 1 {
            g.delete_subgraph_at(&p);
        }
    }

    // :1428 — addCluster(g) (IPSEPCOLA-gated = ALWAYS, any mode): the
    // top-level clusters attach in creation order; their compute_bb rides
    // postprocess (the raw coords it reads are the same data C's
    // compute_bb(subg) sees — the translate shifts the box with the graph)
    let mut clusters = Vec::new();
    add_cluster(g, &mut clusters);
    *pos_inches = std::mem::take(&mut st0.pos);
    Ok(clusters)
}

/// The Pack < 0 path (neatoinit.c:1430-1436).
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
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
    layout_and_adjust(g, ctx, streams, scope.clone(), layout_mode, model, am, ndim, &mut st0, router_tables)?;
    // :1433 — addZ(g); the solver wrote ND_pos, so the z harvest reads the
    // positions' third axis (addZ's own read)
    sync_z(&mut st0);
    add_z_engine(g, ndim, &st0);
    // :1434/:1435 — doEdges(g) / spline_edges(g) (the entry's :1364 already
    // resolved the edge type; no re-store on this path)
    let outcome = geometry_stage(g, &scope, router_tables, coords, no_translate, edge_type, &mut st0, &mut ctx.diagnostics)?;
    outcomes.push(outcome);
    Ok(())
}

/// The component scope from an induced subgraph path: the scope's edge set
/// is the root images of the installed clones (the (tail, head, key) map).
pub(crate) fn scope_from_path(g: &Graph, path: &[usize]) -> Scope {
    if path.is_empty() {
        return Scope::root(g);
    }
    let by_key = edge_key_map(g);
    scope_from_key_map(g, path, &by_key)
}

/// The (tail, head, key) → root-edge-index identity table `scope_from_path`
/// builds, hoisted out to a once-per-invocation build for callers that
/// resolve many component scopes against the same root.  The map is a pure
/// lookup structure — never iterated — so the choice of map is
/// unobservable; a hash map keeps each per-component resolve linear.
pub(crate) fn edge_key_map(g: &Graph) -> std::collections::HashMap<(usize, usize, &str), usize> {
    let mut by_key: std::collections::HashMap<(usize, usize, &str), usize> =
        std::collections::HashMap::with_capacity(g.edges.len());
    for (i, e) in g.edges.iter().enumerate() {
        by_key.insert((e.tail, e.head, e.key.as_str()), i);
    }
    by_key
}

/// `scope_from_path`'s body against a prebuilt identity table.
pub(crate) fn scope_from_key_map(
    g: &Graph,
    path: &[usize],
    by_key: &std::collections::HashMap<(usize, usize, &str), usize>,
) -> Scope {
    if path.is_empty() {
        return Scope::root(g);
    }
    let root_edges = g.subgraph(path)
        .edges
        .iter()
        .filter_map(|e| by_key.get(&(e.tail, e.head, e.key.as_str())).copied())
        .collect();
    Scope { path: path.to_vec(), root_edges }
}

/// `gv_postprocess(g, !noTranslate)` (:1437) — the LANDED postproc over the
/// engine's tables.  The canon surface observes nothing here (the canonical
/// writer attaches no geometry); the svg/plain surfaces consume the attach
/// rows this builds.
#[allow(clippy::too_many_arguments)]
fn postprocess(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    allow_translation: bool,
    edge_type: u16,
    outcome: Option<GeometryOutcome>,
    coords: &[Pt],
    tables: &crate::layout::neato::router::RouterTables,
    all_outcomes: &[GeometryOutcome],
    cluster_paths: &[Vec<usize>],
    pos_inches: &[Vec<f64>],
) -> Result<(), LayoutFailure> {
    let mut st_has_labels = g.layout.has_labels;
    let n_nodes = g.iter_nodes().count();
    let n_edges = g.edges.len();
    // the merged outcome: the single path's or the pack path's concatenated
    // per-component splines (root edge indexed — the components partition
    // the root's edges)
    let mut splines: Vec<Option<crate::cgraph::model::Spline>> =
        (0..n_edges).map(|_| None).collect();
    #[allow(unused_assignments)]
    let mut root_bb: ((f64, f64), (f64, f64)) = ((0.0, 0.0), (0.0, 0.0));
    // merge every component's splines (root edge indexed — the components
    // partition the root's edges); the Reduce deletions shrink the root
    // arena mid-run, so stale entries of since-deleted edges are dropped
    // (C's per-component ED_spl dies with the component subgraphs at
    // neatoinit.c:1420-1426)
    root_bb = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    let mut head_label_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut tail_label_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut head_label_set: Vec<bool> = vec![false; n_edges];
    let mut tail_label_set: Vec<bool> = vec![false; n_edges];
    let mut label_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut label_set: Vec<bool> = vec![false; n_edges];
    for outcome in all_outcomes.iter().chain(outcome.iter()) {
        for (ei, spl) in outcome.splines.iter().enumerate() {
            if ei < splines.len() && splines[ei].is_none() {
                splines[ei] = spl.clone();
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
        root_bb.0 .0 = root_bb.0 .0.min(outcome.bb.0 .0);
        root_bb.0 .1 = root_bb.0 .1.min(outcome.bb.0 .1);
        root_bb.1 .0 = root_bb.1 .0.max(outcome.bb.1 .0);
        root_bb.1 .1 = root_bb.1 .1.max(outcome.bb.1 .1);
    }
    // no outcome at all (an empty graph): C's (0,0)-(0,0) early return
    // (utils.c:641-645)
    if root_bb.1 .0 < root_bb.0 .0 {
        root_bb = ((0.0, 0.0), (0.0, 0.0));
    }
    // the GD_has_labels HEAD/TAIL bits ride the RECORDS' existence
    // (utils.c:537-548), folded by `init_edge_records` into the per-edge
    // rows the PostState build below ORs in — not the placed positions
    // GD_has_labels |= NODE_XLABEL for every node record common_init_node
    // built (utils.c:443-447) — the addXLabels early-out gate reads it.
    if tables.nodes.iter().any(|n| n.xlabel.is_some()) {
        st_has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
    }
    // the preorder graph list: paths[0] = the root, then every subgraph in
    // creation order, depth-first (the patchwork GraphTree's shape); the
    // children are the preorder indices of each graph's immediate subgraphs
    let mut paths: Vec<Vec<usize>> = Vec::new();
    let mut children: Vec<Vec<usize>> = Vec::new();
    fn preorder(g: &Graph, path: &mut Vec<usize>, paths: &mut Vec<Vec<usize>>, children: &mut Vec<Vec<usize>>) -> usize {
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
    // :1428 — addCluster's per-cluster compute_bb (utils.c:633-691) over the
    // RAW placed geometry: member nodes (coord ± xsize/2 — the symmetric
    // halving of ND_xsize = ND_lw+ND_rw), then the subgraph's own out-edges'
    // spline points, then member sub-clusters (none: addCluster registers
    // only top-level clusters, so GD_n_cluster(subg) is 0 in the neato
    // flow) and the graph label (unset — do_graph_label is not ported for
    // neato clusters; a labelled cluster is the next svg increment).  C's
    // addCluster runs BEFORE gv_postprocess, so this pre-translate position
    // is C's; translate_drawing's translate_bb recursion then shifts the
    // box with the graph exactly like ND_coord.
    let cluster_slots: Vec<(usize, (Pt, Pt))> = cluster_paths
        .iter()
        .map(|path| {
            let slot = paths
                .iter()
                .position(|p| p == path)
                .unwrap_or_else(|| panic!("addCluster path {path:?} missing from the preorder"));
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
                // utils.c:650 -- ptf = coord(n) = POINTS_PER_INCH * ND_pos,
                // NOT the ND_coord copy: after a pack shift the two differ by
                // an ULP and the cluster box carries the residue (g143's
                // 7.1054e-15 LL.x).
                let c = if pos_inches.is_empty() {
                    coords[n]
                } else {
                    (
                        crate::common::shape::POINTS_PER_INCH as f64 * pos_inches[n][0],
                        crate::common::shape::POINTS_PER_INCH as f64 * pos_inches[n][1],
                    )
                };
                bb.0 .0 = bb.0 .0.min(c.0 - xsize / 2.0);
                bb.0 .1 = bb.0 .1.min(c.1 - info.ht / 2.0);
                bb.1 .0 = bb.1 .0.max(c.0 + xsize / 2.0);
                bb.1 .1 = bb.1 .1.max(c.1 + info.ht / 2.0);
            }
            for &n in &members {
                for ei in scope.out_edges(g, n) {
                    if let Some(sp) = &splines[ei] {
                        for bez in &sp.list {
                            for p in &bez.list {
                                bb.0 .0 = bb.0 .0.min(p.0);
                                bb.0 .1 = bb.0 .1.min(p.1);
                                bb.1 .0 = bb.1 .0.max(p.0);
                                bb.1 .1 = bb.1 .1.max(p.1);
                            }
                        }
                    }
                }
            }
            (slot, bb)
        })
        .collect();
    let st = crate::layout::neato::postproc::PostState {
        graphs: paths
            .iter()
            .enumerate()
            .map(|(gi, _)| crate::layout::neato::postproc::GraphPost {
                children: Vec::new(),
                // GD_bb per graph: the root carries the merged bb; a
                // registered cluster carries its compute_bb box — in
                // preorder slot terms, the AddCluster attach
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
            })
            .collect(),
        nodes: (0..n_nodes)
            .map(|id| crate::layout::neato::postproc::NodePost {
                coord: coords.get(id).copied().unwrap_or((0.0, 0.0)),
                // ND_xlabel (utils.c:443-447): the record common_init_node
                // built — unplaced, so addXLabels collects it (postproc.c:485)
                xlabel: tables.nodes[id].xlabel.as_ref().map(|xl| {
                    crate::layout::neato::postproc::LabelPost {
                        text: xl.text.clone(),
                        pos: (0.0, 0.0),
                        dimen: xl.dimen,
                        set: false,
                    }
                }),
                // the shape-final inches (poly_init's rewrite) — the
                // addNodeObj/poly_inside sizing pair
                width_in: tables.nodes[id].dims.width,
                height_in: tables.nodes[id].dims.height,
            })
            .collect(),
        edges: (0..n_edges)
            .map(|i| {
                let e = &g.edges[i];
                // `common_init_edge`'s four label records (utils.c:509-543),
                // built ONCE at init ([RouterTables::init_edge_records]) — the
                // html errors printed there, in C's order; here they are read
                let rec = &tables.edge_labels[i];
                st_has_labels |= rec.bits;
                let mut ep = crate::layout::neato::postproc::EdgePost {
                    spl: splines[i].as_ref().map(|s| s.list.clone()),
                    tail_name: g.node(e.tail).name.clone(),
                    head_name: g.node(e.head).name.clone(),
                    tail_node: e.tail,
                    head_node: e.head,
                    ..crate::layout::neato::postproc::EdgePost::default()
                };
                if let Some(l) = &rec.label {
                    // a self-arc member's record arrives SET (the self fns'
                    // own label arm placed it during routing — C's
                    // ED_label(e)->set at splines.c:864/971/1042/1116), and
                    // addXLabels then treats it as a fixed obstacle
                    // the record's pos is a plain point (pack.c:974-982
                    // shifts it whether or not it is set); `set` is the
                    // separate placement flag addXLabels reads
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
                    ep.xlabel = Some(crate::layout::neato::postproc::LabelPost {
                        text: xl.text.clone(),
                        pos: (0.0, 0.0),
                        dimen: xl.dimen,
                        set: false,
                    });
                }
                // the {head,tail}label records: `makePortLabels` placed them
                // only when labelangle/labeldistance is set; otherwise they
                // stay unset for addXLabels' endpoint placement.  A record's
                // pos is shifted with the pack whether or not it is set.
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
            })
            .collect(),
        rankdir: 0,
        // splineEdges' tail (`State = GVSPLINES`, neatosplines.c:767) —
        // translate_drawing's edge-spline gate reads it.  spline_edges0
        // returns at neatosplines.c:806 before splineEdges when the graph
        // routes nothing (splines=none), leaving State at 0.
        state_gvsplines: edge_type != crate::layout::neato::state::EDGETYPE_NONE,
        concentrate: crate::common::map_bool(
            g.attr(&[], AttrCat::Graph, "concentrate").unwrap_or_default(),
        ),
        et: edge_type,
        has_labels: st_has_labels,
        edge_labels_done: false,
        force: g
            .attr_def(&[], AttrCat::Graph, "forcelabels")
            .map(|_| crate::common::map_bool(g.attr(&[], AttrCat::Graph, "forcelabels").unwrap_or_default()))
            .unwrap_or(true),
        live: g.node_live(),
    };
    let mut st = st;
    for (gi, ch) in children.into_iter().enumerate() {
        st.graphs[gi].children = ch;
    }
    // the root graph label's record (C's do_graph_label at graph init): its
    // dimen feeds gv_postprocess's label band (postproc.c:619-656 — ER's
    // 4-line top label grows the page by exactly dimen+PAD) and
    // place_root_label positions it; `set` stays false here
    if let Some(raw) = g.attr(&[], AttrCat::Graph, "label").filter(|l| !l.is_empty()) {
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
    // :1428's do_graph_label half (input.c:830-897) — per CLUSTER with a
    // non-empty label: the record (the render side's estimator), the
    // label_pos (clusters default TOP; labelloc=b flips; labeljust l/r),
    // and the PAD'd border slot place_graph_label reads.  GD_flip is false
    // on the neato family, so the allowance rides TOP/BOTTOM.
    for (ci, path) in cluster_paths.iter().enumerate() {
        let slot = cluster_slots[ci].0;
        if let Some(raw) = g.attr(path, AttrCat::Graph, "label").filter(|l| !l.is_empty()) {
            let font = crate::common::shape::text::graph_font_at(g, path);
            let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
            let label = crate::common::shape::text::make_graph_label_at(g, path, raw, &font, &mut quiet);
            let pos_flag: u8 = {
                let mut f = if matches!(g.attr(path, AttrCat::Graph, "labelloc"), Some("b")) {
                    0u8
                } else {
                    1 // clusters default LABEL_AT_TOP (input.c:858-861)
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
            st.graphs[slot].border[border_ix] =
                (dimen.0 + 4.0 * crate::common::shape::GAP, dimen.1 + 2.0 * crate::common::shape::GAP);
            st_has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
            st.has_labels = st_has_labels;
        }
    }
    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        eprintln!("pre-post: bb={:?}", root_bb);
        eprintln!("pre-post node0={:?} node1={:?}", st.nodes[0].coord, st.nodes[1].coord);
        if let Some(sp) = &st.edges[0].spl { eprintln!("pre-post spl0={:?}", sp[0]); }
    }
    let mut sink: crate::layout::neato::postproc::DiagSink = Vec::new();
    crate::layout::neato::postproc::gv_postprocess(&mut sink, &mut st, allow_translation);
    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        eprintln!("post-post node0={:?}", st.nodes[0].coord);
        if let Some(sp) = &st.edges[0].spl { eprintln!("post-post spl0={:?}", sp[0]); }
    }
    for (level, text) in sink {
        record_diag(ctx, level, text);
    }
    // the attach rows (the patchwork attach_rows twin): the placed geometry
    // moves onto `Layout` — the renderers' engine-blind input (P23)
    g.layout.pos = (0..n_nodes).map(|id| Some(st.nodes[id].coord)).collect();
    g.layout.node_xlabel_pos = (0..n_nodes)
        .map(|id| {
            st.nodes[id]
                .xlabel
                .as_ref()
                .filter(|l| l.set)
                .map(|l| l.pos)
        })
        .collect();
    g.layout.node_geom = (0..n_nodes)
        .map(|id| {
            let info = &tables.nodes[id];
            Some(crate::cgraph::model::NodeGeom {
                bb: (
                    (st.nodes[id].coord.0 - info.lw, st.nodes[id].coord.1 - info.ht / 2.0),
                    (st.nodes[id].coord.0 + info.rw, st.nodes[id].coord.1 + info.ht / 2.0),
                ),
                ht: info.ht,
                lw: info.lw,
                rw: info.rw,
            })
        })
        .collect();
    g.layout.splines = (0..n_edges)
        .map(|i| {
            st.edges[i].spl.as_ref().map(|list| crate::cgraph::model::Spline {
                list: list.clone(),
                bb: ((0.0, 0.0), (0.0, 0.0)),
            })
        })
        .collect();
    // output.c:377-381 prints `lp` from the ED_label RECORD — an existing but
    // unplaced label still carries pos (0,0) (the translate's map_edge skips
    // it: no spline, no map).  The `set` bit is the separate draw gate
    // (`edge_label_set`), and the -Tdot attach already gates on ED_spl.
    g.layout.edge_label_pos = (0..n_edges)
        .map(|i| st.edges[i].label.as_ref().map(|l| l.pos))
        .collect();
    g.layout.edge_label_set = (0..n_edges)
        .map(|i| st.edges[i].label.as_ref().is_some_and(|l| l.set))
        .collect();
    g.layout.edge_xlabel_pos = (0..n_edges)
        .map(|i| {
            st.edges[i]
                .xlabel
                .as_ref()
                .filter(|l| l.set)
                .map(|l| l.pos)
        })
        .collect();
    // the port-label rows (output.c:387-396's `head_lp`/`tail_lp`): the
    // RECORD's pos after `gv_postprocess` — `makePortLabels`' placed point
    // or `addXLabels`' endpoint placement, mapped by the translate.  A None
    // row (no record) emits no attribute.
    g.layout.head_label_pos = (0..n_edges)
        .map(|i| st.edges[i].head_label.as_ref().map(|l| l.pos))
        .collect();
    g.layout.head_label_set = (0..n_edges)
        .map(|i| st.edges[i].head_label.as_ref().is_some_and(|l| l.set))
        .collect();
    g.layout.tail_label_pos = (0..n_edges)
        .map(|i| st.edges[i].tail_label.as_ref().map(|l| l.pos))
        .collect();
    g.layout.tail_label_set = (0..n_edges)
        .map(|i| st.edges[i].tail_label.as_ref().is_some_and(|l| l.set))
        .collect();
    // the `rects`/`vertices` attach inputs — dot's dotinit.rs:1064-1130
    // pattern over the neato tables: the record leaf boxes node-relative
    // (output.c:213-224), the polygon row only under a DECLARED `vertices`
    // (output.c:320 reads the declared sym; point/epsf bind their own
    // initfn and attach nothing)
    let vertices_declared = g.attr_def(&[], AttrCat::Node, "vertices").is_some();
    g.layout.record_rects = vec![None; n_nodes];
    g.layout.polygon = vec![None; n_nodes];
    for id in 0..n_nodes {
        let info = &tables.nodes[id];
        if let Some(root) = &info.record {
            let mut leaves: Vec<crate::cgraph::model::Boxf> = Vec::new();
            fn collect(f: &crate::common::shape::Field, out: &mut Vec<crate::cgraph::model::Boxf>) {
                if f.n_flds == 0 {
                    out.push(f.b);
                }
                for i in 0..f.n_flds {
                    collect(&f.fld[i], out);
                }
            }
            collect(root, &mut leaves);
            g.layout.record_rects[id] = Some(leaves);
        } else if vertices_declared && info.poly.is_some() {
            let pi = info.poly.as_ref().unwrap();
            let width = crate::common::shape::text::late_double_node(
                g, id, "width", crate::common::shape::DEFAULT_NODE_WIDTH, crate::common::shape::MIN_NODE_WIDTH,
            );
            let height = crate::common::shape::text::late_double_node(
                g, id, "height", crate::common::shape::DEFAULT_NODE_HEIGHT, crate::common::shape::MIN_NODE_HEIGHT,
            );
            g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                vertices: pi.vertices.clone(),
                sides: pi.sides,
                width,
                height,
            });
        }
    }
    g.layout.bb = st.graphs[0].bb;
    // the root label rows (dot's dotinit:1323 pattern): pos only when
    // place_root_label set it
    if let Some(l) = st.graphs[0]
        .label
        .as_ref()
        .filter(|l| !l.text.is_empty() && l.set)
    {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    // :1428 — the GD_clust rows the emit walks: creation order, boxes
    // POST-translate (translate_bb shifted st.graphs with the graph), no
    // label rows yet (a labelled cluster is the next svg increment)
    g.layout.cluster_paths = cluster_paths.to_vec();
    g.layout.clusters = cluster_paths
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let slot = cluster_slots[i].0;
            let placed = st.graphs[slot]
                .label
                .as_ref()
                .filter(|l| l.set);
            crate::cgraph::model::ClusterGeom {
                bb: st.graphs[slot].bb,
                label_pos: placed.map(|l| l.pos),
                label_dimen: placed.map(|l| l.dimen),
            }
        })
        .collect();
    g.layout.has_labels = st.has_labels;
    Ok(())
}

// ---------------------------------------------------------------------------
// the placed-geometry stage (the W5 svg increment)
// ---------------------------------------------------------------------------

/// The geometry stage's products: the spline-grown bb and the splines per
/// root edge.
#[derive(Clone)]
pub(crate) struct GeometryOutcome {
    pub bb: (Pt, Pt),
    pub splines: Vec<Option<crate::cgraph::model::Spline>>,
    /// `makePortLabels`' placed `head_lp`/`tail_lp` rows (root-edge indexed)
    pub head_label_pos: Vec<Option<Pt>>,
    pub tail_label_pos: Vec<Option<Pt>>,
    pub head_label_set: Vec<bool>,
    pub tail_label_set: Vec<bool>,
    /// the self-arc members' placed `ED_label` rows (root-edge indexed —
    /// the self fns' own label arm)
    pub label_pos: Vec<Option<Pt>>,
    pub label_set: Vec<bool>,
}

/// `doEdges`/`spline_edges` for one layout unit (neatoinit.c:1335-1339 /
/// neatosplines.c:836-855):
///
/// * `doEdges`: `compute_bb(g)` then `spline_edges0(g, true)`;
/// * `spline_edges`: `compute_bb(g)`, translate ND_pos by `PS2INCH(bb.LL)`,
///   shift the cluster boxes, then `spline_edges0(g, true)`.
///
/// `spline_edges0`'s aspect pass (`neato_set_aspect`) copies
/// `ND_coord = POINTS_PER_INCH * ND_pos` after `_neato_set_aspect`'s
/// ratio/translate machinery (a no-op without a `ratio` attr — the port's
/// ratio wiring rides the follow-up iteration with the size parse); the
/// router then runs on those coords.  Returns the spline-grown bb.
#[allow(clippy::too_many_arguments)]
pub(crate) fn geometry_stage(
    g: &mut Graph,
    scope: &Scope,
    tables: &mut crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
    no_translate: bool,
    edge_type: u16,
    positions: &mut NodeInit,
    diag: &mut crate::layout::Diagnostics,
) -> Result<GeometryOutcome, LayoutFailure> {
    // `coord(n) = POINTS_PER_INCH * ND_pos(n)` (utils.c:161-168): the
    // solver's positions ARE the coords input — every bb/translate/router
    // read goes through this copy
    // `Concentrate = mapbool(agget(g, "concentrate"))` (input.c:701) —
    // the global the routing pass reads (routespl.c:986, neatosplines.c:692)
    let concentrate = crate::common::map_bool(
        g.attr(&[], AttrCat::Graph, "concentrate").unwrap_or_default(),
    );
    let nodes = scope.nodes(g);
    for &n in &nodes {
        coords[n] = (
            crate::common::shape::POINTS_PER_INCH * positions.pos[n][0],
            crate::common::shape::POINTS_PER_INCH * positions.pos[n][1],
        );
    }
    // compute_bb(g) (utils.c:633-691); no splines routed yet, no clusters
    // inside a component
    let mut bb = compute_bb_at(&nodes, tables, coords);

    // the noTranslate branch's translate (spline_edges only):
    // spline_edges (neatosplines.c:842-848) subtracts PS2INCH(bb.LL) —
    // bb.LL/72 — from the INCH ND_pos, and ND_coord is re-derived
    // afterwards (neato_set_aspect, neatosplines.c:1117-1120:
    // ND_coord = POINTS_PER_INCH * ND_pos).  The rounding of that
    // inch-space round-trip is LOAD-BEARING: 72*(pos − LL/72) differs
    // from 72*pos − LL by ~2^-47, which -Tdot/-Tgv's full-precision
    // record `rects` expose (the records.gv 7.1054e-15 leg).  The
    // translation therefore happens on positions.pos and the POINT
    // coords are recomputed from the translated inches.
    if !no_translate {
        // shiftClusters/translateG (neatosplines.c:827-830, :978-981): the
        // LL and UR both move by the offset (the width is preserved)
        let (ox, oy) = (bb.0 .0 / crate::common::shape::POINTS_PER_INCH as f64,
                        bb.0 .1 / crate::common::shape::POINTS_PER_INCH as f64);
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
        let (ox, oy) = (bb.0 .0, bb.0 .1);
        bb.0 .0 -= ox;
        bb.0 .1 -= oy;
        bb.1 .0 -= ox;
        bb.1 .1 -= oy;
    }

    // spline_edges0(g, true): the aspect pass (ND_coord = 72 * ND_pos after
    // _neato_set_aspect's ratio machinery — a no-op without `ratio`), then
    // the router
    let _moved = neato_set_aspect_engine(g, scope, tables, coords, &mut bb);
    let outcome = crate::layout::neato::router::spline_edges_engine(
        g,
        scope,
        tables,
        coords,
        &mut bb,
        edge_type,
        matches!(g.kind, crate::cgraph::model::GraphKind::Digraph),
        concentrate,
        diag,
    );
    Ok(GeometryOutcome {
        bb: outcome.bb,
        splines: outcome.splines,
        head_label_pos: outcome.head_label_pos,
        tail_label_pos: outcome.tail_label_pos,
        head_label_set: outcome.head_label_set,
        tail_label_set: outcome.tail_label_set,
        label_pos: outcome.label_pos,
        label_set: outcome.label_set,
    })
}

/// `compute_bb`'s three edge-label arms (utils.c:674-682): the SET
/// `ED_label`, `ED_head_label` and `ED_tail_label` boxes of one edge.  The
/// record's dimen comes from the init rows; the pos from the routing
/// outcome (`makePortLabels` or the self fns placed it) — an unset record
/// contributes nothing, exactly like C's `&& ->set` guards.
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
    ] {
        if !set {
            continue;
        }
        if let (Some(pos), Some(dimen)) = (pos, dimen) {
            *bb = crate::common::postproc::add_label_bb(*bb, pos, dimen, false);
        }
    }
}

/// `compute_bb` (utils.c:633-691) over the engine's tables: `coord(n)` =
/// 72 × ND_pos, the node boxes from ND_xsize/ND_ysize, routed splines, and
/// the cluster boxes (the root's final run, post-AddCluster).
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
        bb.0 .0 = bb.0 .0.min(ptf.0 - s2.0 / 2.0);
        bb.0 .1 = bb.0 .1.min(ptf.1 - s2.1 / 2.0);
        bb.1 .0 = bb.1 .0.max(ptf.0 + s2.0 / 2.0);
        bb.1 .1 = bb.1 .1.max(ptf.1 + s2.1 / 2.0);
    }
    bb
}

/// `neato_set_aspect` (neatosplines.c:1101-1124): `_neato_set_aspect`'s
/// ratio machinery (a no-op without `ratio` — the port's ratio wiring rides
/// the follow-up iteration), then `ND_coord = POINTS_PER_INCH * ND_pos`.
/// Returns whether some node moved (the C bool).
pub(crate) fn neato_set_aspect_engine(
    g: &Graph,
    scope: &Scope,
    _tables: &crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
    bb: &mut (Pt, Pt),
) -> bool {
    // `_neato_set_aspect` (neatosplines.c:1024-1102): root only; the ratio
    // kind from `setRatio` (input.c:578-598) and the `size` pair from
    // `getdoubles2ptf` (input.c:476-498, inches -> POINTS).  The in-aspect
    // translate is skipped (the caller translated; bb.LL sits at 0) and
    // GD_flip is false on the neato family.
    if !scope.path.is_empty() {
        return false;
    }
    // setRatio (input.c:578-598)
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
            // `ratio = atof(p); if (ratio > 0.0) R_VALUE`
            // `ratio = atof(p)` — strtod's full grammar; a non-number
            // converts 0 and falls to R_NONE
            let r = crate::common::strconv::c_strtod(other).map(|(v, _)| v).unwrap_or(0.0);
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
    // getdoubles2ptf(g, "size") (input.c:476-498): `%lf,%lf` (both > 0) or
    // a single `%lf` doubling to both axes, INCHES -> POINTS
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
    // the in-aspect translate: the caller already put bb.LL at the origin


    let (xf, yf) = match ratio_kind {
        RatioKind::Fill => {
            let Some((sx, sy)) = size else { return false };
            let xf = sx / bb.1.0;
            let yf = sy / bb.1.1;
            // handle case where one or more dimensions is too big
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

    // the Nop>1 scaleEdge arm dies (Nop is 0 on the solver path); the node
    // scale — ND_pos(n) *= (xf, yf) — is the caller's coords table, and
    // scaleBB (neatosplines.c:915-918) scales the graph bb by the same
    // factors — GD_bb rides the caller's bb in/out
    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        eprintln!("ASPECT| xf={:.6} yf={:.6} bb_in=({:.4},{:.4})-({:.4},{:.4})", xf, yf, bb.0.0, bb.0.1, bb.1.0, bb.1.1);
    }
    for c in coords.iter_mut() {
        c.0 *= xf;
        c.1 *= yf;
    }
    // :915-918 — scaleBB
    bb.0.0 *= xf;
    bb.0.1 *= yf;
    bb.1.0 *= xf;
    bb.1.1 *= yf;
    true
}
