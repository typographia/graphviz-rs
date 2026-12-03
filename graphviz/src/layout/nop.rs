//! The nop layout body — `neato_layout`'s `Nop` branch (neatoinit.c:1349-1361)
//! reduced to its model-visible effects: `neato_init_graph`'s `Ndim`,
//! `user_pos`'s per-node `pos` parse into the coordinate cache, `addZ`, and
//! `init_nop`'s position check.  M1 T1.5 relocation (RULEBOOK §6 ledger item
//! 5, design §4): moved verbatim from `gvc.rs` now that the shape stack and
//! the float-parse family it needs live in `common` — this module imports
//! only `common`/`cgraph` (plus `render::fmt`, the RULEBOOK §1 float→text
//! channel, for `addZ`'s `%lf`) and never `rich`/`gvc` (design §5 DAG).
//! `gvc::NopEngine` — the plugin object — stays in `gvc.rs` and calls
//! [`nop`] across the module boundary.
//!
//! W1 (design §5 item 3, the once-rule): the `Ndim` slice, the `user_pos`
//! parse and `addZ` are the neato family's init-half functions and moved to
//! [`crate::layout::neato::state`] — nop is their first consumer, and the
//! existing suites prove the relocation behavior-identical.  The `ND_pinned`
//! states `user_pos` computes are computed here too and dropped (nothing on
//! the nop path reads them, exactly as C's).

use crate::cgraph::model::Graph;
use crate::common::rng::Lcg48;
use crate::common::shape::collect_unrecognized_ports;
use crate::layout::neato::state::{self, UserPos};
use crate::layout::LayoutFailure;

/// `neato_layout`'s `Nop` branch (neatoinit.c:1349-1361), reduced to its
/// model-visible effects: `neato_init_graph`'s `Ndim`, `user_pos`'s per-node
/// `pos` parse into the coordinate cache, `addZ`, and `init_nop`'s position
/// check. Both nop levels share it — `Nop = 1` vs `Nop = 2` only changes the
/// rendering geometry (adjust, edge-spline reuse), which lands with Tasks
/// 14/15.
pub(crate) fn nop(g: &mut Graph, diag: &mut crate::layout::Diagnostics) -> Result<(), LayoutFailure> {
    // `do_graph_label` (input.c:711, :830-874) runs in `init_graph`, before
    // the engine: its font-metrics notice therefore precedes every node
    // label's.  The render pass builds the real label later; this probe only
    // restores the order on stderr.
    crate::common::shape::text::note_graph_label_metrics(g);
    // `neato_init_graph` (neatoinit.c:592-602) — the relocated slice; the
    // edge-type bits and `GD_odim` are read nowhere on the nop path.
    let (ndim, _odim, _edge_type) = state::neato_init_graph(g);
    g.layout.ndim = ndim;

    // `neato_init_node_edge` (neatoinit.c:136-145: `int nG = agnnodes(g)`)
    // → per node `neato_init_node` (the `common_init_node` run — its
    // warnings and label/html diagnostics raise here, neatoinit.c:57-70)
    // then `user_pos`, creation order (neatoinit.c:76-140). A missing
    // `pos` attribute (`posptr == NULL`) or an empty value returns quietly;
    // an unparseable non-empty value errors per node and leaves the node
    // without a position.  The process `drand48` stream rides an `Lcg48`
    // UNSEEDED (zero-init X=0 — first draw 11/2^48; probe-pinned at
    // [`crate::common::rng::Lcg48::unseeded`]) — the nop branch never seeds
    // (checkStart's srand48(1) default lives on the solver path), so the
    // z-jitter draws come from the zero-init stream.  The `CommonInit`
    // sizes are computed and dropped: the nop path's renderers re-derive
    // label/shape sizing from the attributes (the M0/T1.5 architecture),
    // and nothing on the nop path reads the engine's ND_ sizes.
    let node_len = g.iter_nodes().count();
    let n_g = node_len;
    let psinputscale = 72.0; // the nop branch's `PSinputscale = 72`
    let mut rng = Lcg48::unseeded();
    let mut pos: Vec<Option<[f64; 2]>> = vec![None; node_len];
    // `ND_pos(n)[2]` after C's harvest + jitter (inches) — addZ scales by
    // POINTS_PER_INCH
    let mut z_points: Vec<f64> = vec![0.0; node_len];
    let mut bad_pos: Vec<(String, String)> = Vec::new();
    // the per-node diagnostics in C's raise order (`agerr` prints at raise
    // time): each node's `common_init_node` records, then that node's
    // `user_pos` error
    let mut pre: Vec<(crate::layout::DiagLevel, String)> = Vec::new();

    let mut index = 0;
    while index < node_len {
        let mut node_diag = crate::layout::Diagnostics::default();
        let _init = crate::layout::support::nodeinit::common_init_node(g, index, &mut node_diag, None);
        pre.extend(node_diag.iter().map(|d| (d.level, d.text.clone())));
        match state::user_pos(g, index, ndim, psinputscale, n_g, &mut rng) {
            UserPos::Absent => {}
            UserPos::Parsed { pos: p, z, pin: _ } => {
                // the `ND_pinned` state is computed and dropped — no nop-path
                // reader (C's only)
                pos[index] = Some(p);
                z_points[index] = z;
            }
            UserPos::Error { name, raw } => {
                bad_pos.push((name.clone(), raw.clone()));
                push_bad_pos_err(&mut pre, &name, &raw);
            }
        }
        index += 1;
    }
    g.layout.pos_attr.clone_from(&pos);

    state::add_z(g, ndim, &z_points);

    // `neato_init_node_edge`'s second loop (neatoinit.c:142-145) -
    // `neato_init_edge` -> `common_init_edge`, whose four label records raise
    // their html diagnostics HERE, before `init_nop`'s position check.  The
    // records are dropped (the render pass re-derives them); only the bytes
    // and the recorded exit level survive.  `agfstout`/`agnxtout` order is
    // the port's (head AGSEQ, edge AGSEQ).
    {
        let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); node_len];
        for (i, e) in g.edges.iter().enumerate() {
            out_edges[e.tail].push(i);
        }
        for list in out_edges.iter_mut() {
            list.sort_by_key(|&i| (g.edges[i].head, i));
        }
        for list in &out_edges {
            for &i in list {
                let _ = crate::layout::support::nodeinit::common_init_edge_records(g, i, diag);
            }
        }
    }

    // The same edge loop's `chkPort`/`portfn` half (utils.c:556/:564), whose
    // `unrecognized()` warnings reach stderr here — after every node's
    // `user_pos` diagnostic and before `init_nop`'s position check (probed).
    // Collected rather than printed so a *failing* layout can report them in
    // C's order (user_pos errors first, port warnings second, the no-position
    // error last); a successful layout prints them right here, which is the
    // same position on stderr because nothing else prints before the render.
    let port_warnings = collect_unrecognized_ports(g);

    // `init_nop`'s scan (neatoinit.c:526-534): the first node without a
    // position — unless its *name* starts with `cluster` (case sensitive,
    // `startswith`) — fails the layout.
    let graph = g.name.clone();
    let mut no_pos = None;
    for (id, node) in g.iter_nodes() {
        if pos[id].is_none() && !node.name.as_bytes().starts_with(b"cluster") {
            no_pos = Some((node.name.clone(), graph));
            break;
        }
    }
    if no_pos.is_some() || !bad_pos.is_empty() {
        // `init_nop` returned before `neato_set_aspect` copied `ND_pos` into
        // `ND_coord`, so every node renders at the origin — including the
        // ones whose `pos` parsed. The cache stands for `ND_coord` downstream
        // (rich + plain both read it), so drop the parsed values here.
        g.layout.pos_attr = vec![None; node_len];
        return Err(LayoutFailure::Nop(Box::new(
            crate::layout::NopDiagnostics {
                bad_pos,
                port_warnings,
                no_pos,
                pre,
            },
        )));
    }
    // C's port-warning formats end in `\n` (shapes.c:364, 2894-2896); they
    // print after every node's records and before the render — flushed into
    // the diagnostics channel in raise order so one drain carries them.
    pre.extend(
        port_warnings
            .iter()
            .map(|text| (crate::layout::DiagLevel::Warn, format!("{text}\n"))),
    );
    for (level, text) in pre {
        diag.record(level, text);
    }
    // `nop_init_graphs` (neatoinit.c:489-495): each registered cluster's
    // `do_graph_label(subg)` builds its label — and prints its font-metrics
    // notice — after every node record and before `nop_init_edges`'s edges
    for (path, _) in crate::common::cluster::registered(g) {
        if let Some(text) = crate::common::shape::text::note_cluster_label_metrics(g, &path) {
            diag.record(crate::layout::DiagLevel::Warn, text);
        }
    }
    nop_init_edges(g, diag);
    Ok(())
}

/// `nop_init_edges` (neatoinit.c:365-392) + `user_spline`
/// (neatoinit.c:263-347): with `Nop >= 2` and a declared edge `pos`
/// attribute, an edge whose `pos` parses carries that spline verbatim and
/// `spline_edges_` skips re-routing it (`useEdges = Nop > 1`).  M1 T2 (design
/// §3.2's `splines` row): the splines land in
/// [`crate::cgraph::model::Layout::splines`] — the emit surface the
/// engine-blind renderers read — instead of a render-side channel; the
/// grammar lives once in [`crate::common::spline`].  Runs where C runs it,
/// after `init_nop`'s position check and before `compute_bb` (neatoinit.c:541,
/// 549), so a failed layout captures nothing.  C's malformed-`pos`
/// `agwarningf`s ride C's single `static atomic_flag warned`
/// (neatoinit.c:271): the FIRST malformed value in the process raises one
/// line — either `doesn't have 3n+1 points` (the field count) or `syntax
/// error` (a token the `%lf,%lf` scan cannot read) — and every later one is
/// silent.  A malformed value parses to `None` and the edge is routed,
/// byte-identically.  The values stay the attribute's own numbers (the
/// `pos_attr` precedent): the render pass translates its copies with the
/// geometry.
fn nop_init_edges(g: &mut Graph, diag: &mut crate::layout::Diagnostics) {
    use crate::common::spline::UserSplineError;
    if g.edges.is_empty() {
        return; // `agnedges(g) == 0` — AllEdges, nothing to capture
    }
    if g.layout.nop_level < 2 || g.attr_def(&[], crate::cgraph::model::AttrCat::Edge, "pos").is_none() {
        return; // `!E_pos || Nop < 2` — NoEdges
    }
    let directed = matches!(g.kind, crate::cgraph::model::GraphKind::Digraph);
    g.layout.splines = (0..g.edges.len())
        .map(|i| {
            let e = &g.edges[i];
            // arrow_flags(e, &stype, &etype) — user_spline's first act
            // (neatoinit.c:274); the flags ride every parsed group.  It
            // warns for an unknown spelling, but only after the empty-pos
            // return (neatoinit.c:271-274), so the notice needs a value
            let ((sflag, eflag), arrow_warn) = crate::common::spline::arrow_flags_warned(
                directed,
                e.attrs.get("dir").filter(|v| !v.is_empty()),
                e.attrs.get("arrowhead").filter(|v| !v.is_empty()),
                e.attrs.get("arrowtail").filter(|v| !v.is_empty()),
            );
            if !e.attrs.get("pos").unwrap_or_default().is_empty()
                && let Some(w) = arrow_warn
            {
                crate::common::warn_stderr(&w);
            }
            match crate::common::spline::parse_user_spline(
                e.attrs.get("pos").unwrap_or_default(),
                sflag,
                eflag,
            ) {
                Ok(list) => Some(crate::cgraph::model::Spline {
                    list,
                    // C: `new_spline` zero-fills `spl->bb`; nothing on this
                    // path computes it (splines.c sets it when routing)
                    bb: ((0.0, 0.0), (0.0, 0.0)),
                }),
                Err(UserSplineError::Empty) => None,
                Err(kind) => {
                    // one `warned` flag guards both messages (neatoinit.c:271,
                    // :297, :306): whichever malformed value comes first
                    // suppresses every later notice, of either kind
                    if crate::common::once("nop2 user_spline pos") {
                        let tail = g.node(e.tail).name.as_str();
                        let head = g.node(e.head).name.as_str();
                        let text = match kind {
                            UserSplineError::PointCount => format!(
                                "pos attribute for edge ({tail},{head}) doesn't have 3n+1 points\n"
                            ),
                            _ => format!(
                                "syntax error in pos attribute for edge ({tail},{head})\n"
                            ),
                        };
                        diag.record(crate::layout::DiagLevel::Warn, text);
                    }
                    None
                }
            }
        })
        .collect();
    // the same values again, untranslated: the emit walk translates its own
    // copy (see `Layout::user_splines`), and `publish_nop_geometry` later
    // replaces `splines` with the emitted copy
    g.layout.user_splines = g.layout.splines.clone();
}

#[cold]
fn push_bad_pos_err(pre: &mut Vec<(crate::layout::DiagLevel, String)>, name: &str, raw: &str) {
    pre.push((
        crate::layout::DiagLevel::Err,
        format!("node {name}, position {raw}, expected two doubles\n"),
    ));
}
