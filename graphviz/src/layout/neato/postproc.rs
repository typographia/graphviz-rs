//! The neato family's post-layout pass — `lib/common/postproc.c`'s
//! `gv_postprocess`/`dotneato_postprocess`/`translate_drawing`/
//! `place_graph_label`/`addXLabels` over neato-family state (design §5 item
//! 4).  The shared arithmetic lives once in [`crate::common::postproc`] (this
//! wave's extraction; dot's flavor consumes the same copy, proved
//! behavior-identical by the M0/M1 suites).
//!
//! # W1 shape (and what W2 completes)
//!
//! C's postproc pass reads one record set — `ND_coord`/`ND_xlabel`,
//! `ED_spl`/`ED_*label`, `GD_bb`/`GD_label`/`GD_border`/`GD_clust` — that
//! every engine fills.  The port's neato family has no dot-style state
//! arena; its rows land on the emit surface ([`Layout`]) plus the engine's
//! own tables, and the design (§7 W2) has the *first consumer* — patchwork —
//! force the cluster-bb/label plumbing to completion.  W1 therefore lands:
//!
//! * the whole pass machinery parameterized over [`PostState`], the module's
//!   local view of exactly the records postproc reads (graph bb/label/border
//!   tree, node coord/xlabel/dims, edge splines + labels) — the shape W2
//!   extends, not a fork of dot's ([`crate::layout::dot::postproc`]);
//! * `gv_postprocess`/`dotneato_postprocess` over it: cluster labels, the
//!   root-label bb growth, the per-rankdir offset + `translate_drawing`,
//!   `place_root_label` — every arithmetic site shared;
//! * unit pins on the rotation/pad/placement tables (the translation is the
//!   byte-visible half of every M2 page).
//!
//! `addXLabels`' driver loop (postproc.c:405-587) stays with the first
//! consumer wave (W2): its object order is the per-node out-edge walk over
//! that wave's state; the solver ([`crate::common::xlabel::place_labels`])
//! and every bb/object primitive it needs are already shared here and in
//! [`crate::common::xlabel`].

#![allow(clippy::disallowed_macros, reason = "verbose (-v) tracing is C-parity output, transcribed verbatim")]

use crate::cgraph::model::{Bezier, Graph};
use crate::common::postproc::{
    self, place_flip_graph_label_pos, place_graph_label_pos, place_root_label_pos, Pt,
};
use crate::common::xlabel::{Obj, XLabel};
use crate::layout::DiagLevel;

/// One label record's postproc-visible fields (C `textlabel_t`'s
/// `pos`/`dimen`/`set`, types.h:110-118).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelPost {
    /// `lp->text` — the processed label text (the `no position for edge
    /// with label %s` diagnostics quote it, postproc.c:521/:531/:544/:557).
    pub text: String,
    pub pos: Pt,
    pub dimen: Pt,
    pub set: bool,
}

/// One graph record's postproc-visible fields (`GD_bb`, `GD_label`,
/// `GD_label_pos`, `GD_border`, `GD_clust`; types.h:279-290).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphPost {
    /// Preorder indices of the child clusters (`GD_clust(g)[1..=n_cluster]`).
    pub children: Vec<usize>,
    pub bb: (Pt, Pt),
    pub label: Option<LabelPost>,
    /// `GD_label_pos(g)` (types.h:289) — the LABEL_AT_* bits (`&1` top,
    /// `&2` left, `&4` right; const.h:150-153).
    pub label_pos: u8,
    /// `GD_border(g)` (types.h:288) in const.h:111-114's index order
    /// (BOTTOM, RIGHT, TOP, LEFT) — the per-side label allowance
    /// `do_graph_label` sized.
    pub border: [(f64, f64); 4],
}

/// One node's postproc-visible fields (`ND_coord`, `ND_xlabel`,
/// `ND_width`/`ND_height`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodePost {
    pub coord: Pt,
    pub xlabel: Option<LabelPost>,
    /// `ND_width`/`ND_height` in inches (the shape-final pair).
    pub width_in: f64,
    pub height_in: f64,
}

/// One edge's postproc-visible fields (`ED_spl`, `ED_label`, `ED_xlabel`,
/// `ED_head_label`, `ED_tail_label`) plus the endpoint NAMES the
/// `lost %s %s edge` diagnostic quotes (postproc.c:104-105).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgePost {
    pub spl: Option<Vec<Bezier>>,
    pub label: Option<LabelPost>,
    pub xlabel: Option<LabelPost>,
    pub head_label: Option<LabelPost>,
    pub tail_label: Option<LabelPost>,
    /// `agnameof(agtail(e))` / `agnameof(aghead(e))`.
    pub tail_name: String,
    pub head_name: String,
    /// `agtail(e)` / `aghead(e)` — the node rows the per-node out-edge walk
    /// groups by (postproc.c:168's `for (e = agfstout(g, v); …)`).
    pub tail_node: usize,
    pub head_node: usize,
    /// `ED_edge_type(e) == IGNORED` (the diagnostic's other gate).
    pub ignored: bool,
}

/// The neato family's postproc view (C's `graph_t` records, one arena,
/// preorder graphs with `graphs[0]` the root).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PostState {
    pub graphs: Vec<GraphPost>,
    pub nodes: Vec<NodePost>,
    pub edges: Vec<EdgePost>,
    /// `GD_rankdir(g)` — 0 TB, 1 LR, 2 BT, 3 RL.
    pub rankdir: u8,
    /// `State == GVSPLINES` (postproc.c:167) — the splines phase ran, so
    /// `translate_drawing` maps the edge geometry too.
    pub state_gvsplines: bool,
    /// `Concentrate` + `ED_edge_type(e) != IGNORED` (postproc.c:103) — the
    /// `lost %s %s edge` diagnostic's gate; recorded through the caller's
    /// sink when an edge has no spline.
    pub concentrate: bool,
    /// `EDGE_TYPE(g)` = `GD_flags(g) & EDGETYPE_MASK` (types.h) — the
    /// `HAVE_EDGE` gate's first clause in `addXLabels`
    /// (postproc.c:399/:435).  W2 (patchwork carries EDGETYPE_LINE from
    /// `setEdgeType`, patchworkinit.c:109); engines that never set flags
    /// read EDGETYPE_NONE.
    pub et: u16,
    /// `GD_has_labels(root)` (types.h:286) — the `addXLabels` early-out gate
    /// (postproc.c:425-430) and the attach pass's declaration gates.
    pub has_labels: u8,
    /// C's postproc.c file static `EdgeLabelsDone` (globals.h) — dot's label
    /// phase sets it (input.c:703 `EdgeLabelsDone = 0`, reset per graph); the
    /// neato family never sets it, so `false` is the C zero-init.  It feeds
    /// the `addXLabels` gate's `|| EdgeLabelsDone` clause (postproc.c:430).
    pub edge_labels_done: bool,
    /// `late_bool(gp, force, true)` (postproc.c:568) — the `forcelabels`
    /// attribute read.  C reads it inside `addXLabels` right before
    /// `placeLabels`; the port hoists the (pure) attribute read to state
    /// build time so this module stays `&Graph`-free like the rest of the W1
    /// pass.  `true` is C's default when the attribute is absent.
    pub force: bool,
    /// `agfstnode`'s view over the node arena (`Graph::node_live`): false for
    /// a node neato's `-x` Reduce deleted (stuff.c:216-227).  `addXLabels`'
    /// two walks are `for (n = agfstnode(g); …)` (postproc.c:428, :477), so a
    /// dead row contributes neither an object nor a label — and its xlabel
    /// must not grow the page.  EMPTY = no deletions (every other engine).
    pub live: Vec<bool>,
}

impl PostState {
    /// `flip = GD_flip(g)` — graph_init sets it from the rankdir's low pair
    /// (LR = 1, RL = 3; input.c:592-594).
    pub fn flip(&self) -> bool {
        self.rankdir == 1 || self.rankdir == 3
    }

    pub fn rankdir_i32(&self) -> i32 {
        self.rankdir as i32
    }
}

/// `dotneato_postprocess` (postproc.c:691-694) — `gv_postprocess(g, 1)`.
pub fn dotneato_postprocess(diag: &mut DiagSink, st: &mut PostState) {
    gv_postprocess(diag, st, true);
}

/// The diagnostics the pass can raise (the `lost %s %s edge` CONTINUE site).
pub type DiagSink = Vec<(DiagLevel, String)>;

/// `gv_postprocess` (postproc.c:599-687), the neato-family flavor: C's
/// `Rankdir`/`Flip`/`Offset` file statics are locals here.  The caller
/// attaches the emit rows from `st` afterwards (W2's step, the dot engine's
/// `attach_layout_rows` twin).
pub fn gv_postprocess(diag: &mut DiagSink, st: &mut PostState, allow_translation: bool) {
    let rankdir = st.rankdir_i32();
    let flip = st.flip();

    // Handle cluster labels (postproc.c:605-611)
    if flip {
        place_flip_graph_label(st, 0);
    } else {
        place_graph_label(st, 0);
    }

    // addXLabels(g) (postproc.c:616) — the W2 driver ([`add_xlabels`]);
    // the solver and every primitive are shared (module docs).
    add_xlabels(diag, st);

    // Add space for graph label if necessary (postproc.c:619-656)
    let mut dimen = (0.0f64, 0.0f64);
    let label_unset = matches!(&st.graphs[0].label, Some(l) if !l.set);
    if label_unset {
        dimen = st.graphs[0].label.as_ref().expect("checked").dimen;
        // PAD(dimen) (macros.h:29)
        dimen.0 += 4.0 * crate::common::shape::GAP;
        dimen.1 += 2.0 * crate::common::shape::GAP;
        let pos_flag = st.graphs[0].label_pos;
        let bb = &mut st.graphs[0].bb;
        if flip {
            if pos_flag & 1 != 0 {
                bb.1.0 += dimen.1;
            } else {
                bb.0.0 -= dimen.1;
            }
            if dimen.0 > bb.1.1 - bb.0.1 {
                let diff = (dimen.0 - (bb.1.1 - bb.0.1)) / 2.0;
                bb.0.1 -= diff;
                bb.1.1 += diff;
            }
        } else if pos_flag & 1 != 0 {
            if rankdir == 0 {
                // RANKDIR_TB
                bb.1.1 += dimen.1;
            } else {
                bb.0.1 -= dimen.1;
            }
            if dimen.0 > bb.1.0 - bb.0.0 {
                let diff = (dimen.0 - (bb.1.0 - bb.0.0)) / 2.0;
                bb.0.0 -= diff;
                bb.1.0 += diff;
            }
        } else if rankdir == 0 {
            bb.0.1 -= dimen.1;
            if dimen.0 > bb.1.0 - bb.0.0 {
                let diff = (dimen.0 - (bb.1.0 - bb.0.0)) / 2.0;
                bb.0.0 -= diff;
                bb.1.0 += diff;
            }
        } else {
            bb.1.1 += dimen.1;
            if dimen.0 > bb.1.0 - bb.0.0 {
                let diff = (dimen.0 - (bb.1.0 - bb.0.0)) / 2.0;
                bb.0.0 -= diff;
                bb.1.0 += diff;
            }
        }
    }
    if allow_translation {
        let bb = st.graphs[0].bb;
        // postproc.c:657-672 — the per-rankdir offset
        let offset: Pt = match rankdir {
            0 => bb.0,                // TB: Offset = GD_bb.LL
            1 => (-bb.1.1, bb.0.0),   // LR
            2 => (bb.0.0, -bb.1.1),   // BT
            3 => (bb.0.1, bb.0.0),    // RL
            _ => unreachable!("rankdir is two bits"),
        };
        translate_drawing(diag, st, rankdir, offset);
    }
    if label_unset {
        place_root_label(st, dimen);
    }
}

/// `place_flip_graph_label` (postproc.c:699-726) — the cluster labels in the
/// flipped frame, recursive over `GD_clust`.
pub fn place_flip_graph_label(st: &mut PostState, gi: usize) {
    let children = st.graphs[gi].children.clone();
    let label_unset = matches!(&st.graphs[gi].label, Some(l) if !l.set);
    if gi != 0 && label_unset {
        let pos_flag = st.graphs[gi].label_pos;
        let bb = st.graphs[gi].bb;
        let p = place_flip_graph_label_pos(
            pos_flag,
            bb,
            st.graphs[gi].border[postproc::RIGHT_IX],
            st.graphs[gi].border[postproc::LEFT_IX],
        );
        let label = st.graphs[gi].label.as_mut().expect("checked");
        label.pos = p;
        label.set = true;
    }
    for c in children {
        place_flip_graph_label(st, c);
    }
}

/// `place_graph_label` (postproc.c:734-762) — the cluster labels, recursive,
/// non-flip.
pub fn place_graph_label(st: &mut PostState, gi: usize) {
    let children = st.graphs[gi].children.clone();
    let label_unset = matches!(&st.graphs[gi].label, Some(l) if !l.set);
    if gi != 0 && label_unset {
        let pos_flag = st.graphs[gi].label_pos;
        let bb = st.graphs[gi].bb;
        let p = place_graph_label_pos(
            pos_flag,
            bb,
            st.graphs[gi].border[postproc::TOP_IX],
            st.graphs[gi].border[postproc::BOTTOM_IX],
        );
        let label = st.graphs[gi].label.as_mut().expect("checked");
        label.pos = p;
        label.set = true;
    }
    for c in children {
        place_graph_label(st, c);
    }
}

/// `place_root_label` (postproc.c:180-200) — the root label inside the grown
/// `GD_bb`.
pub fn place_root_label(st: &mut PostState, d: Pt) {
    let pos_flag = st.graphs[0].label_pos;
    let bb = st.graphs[0].bb;
    let p = place_root_label_pos(pos_flag, bb, d);
    let label = st.graphs[0].label.as_mut().expect("label set");
    label.pos = p;
    label.set = true;
}

/// `translate_bb` (postproc.c:127-146) — the graph's and every cluster's box.
pub fn translate_bb(st: &mut PostState, gi: usize, rankdir: i32, offset: Pt) {
    let bb = st.graphs[gi].bb;
    let new_bb = if rankdir == 1 || rankdir == 2 {
        // RANKDIR_LR or RANKDIR_BT
        (
            postproc::map_point((bb.0.0, bb.1.1), rankdir, offset),
            postproc::map_point((bb.1.0, bb.0.1), rankdir, offset),
        )
    } else {
        (
            postproc::map_point(bb.0, rankdir, offset),
            postproc::map_point(bb.1, rankdir, offset),
        )
    };
    st.graphs[gi].bb = new_bb;
    if let Some(l) = st.graphs[gi].label.as_mut() {
        l.pos = postproc::map_point(l.pos, rankdir, offset);
    }
    let children = st.graphs[gi].children.clone();
    for c in children {
        translate_bb(st, c, rankdir, offset);
    }
}

/// `map_edge` (postproc.c:98-125) — one edge's spline points, the arrow tips
/// and the label positions.
fn map_edge(diag: &mut DiagSink, st: &mut PostState, e: usize, rankdir: i32, offset: Pt) {
    let Some(spl) = st.edges[e].spl.as_mut() else {
        // postproc.c:101-105 — `if (!Concentrate && ED_edge_type(e) !=
        // IGNORED) agerrorf("lost %s %s edge\n", agnameof(agtail(e)),
        // agnameof(aghead(e)))`: C's return leaves the edge untransformed;
        // the record is what makes such a run exit 1 (DEV-009 CONTINUE).
        // Unreachable after the family's spline pass wired (every edge
        // routed or IGNORED) — the branch is the honest shape of C's.
        if !st.concentrate && !st.edges[e].ignored {
            diag.push((
                DiagLevel::Err,
                format!(
                    "lost {} {} edge\n",
                    st.edges[e].tail_name, st.edges[e].head_name
                ),
            ));
        }
        return;
    };
    for bz in spl.iter_mut() {
        for p in bz.list.iter_mut() {
            *p = postproc::map_point(*p, rankdir, offset);
        }
        if bz.sflag != 0 {
            bz.sp = postproc::map_point(bz.sp, rankdir, offset);
        }
        if bz.eflag != 0 {
            bz.ep = postproc::map_point(bz.ep, rankdir, offset);
        }
    }
    // the four label records, in C's map_edge order (:117-124)
    let edge = &mut st.edges[e];
    for l in [
        edge.label.as_mut(),
        edge.xlabel.as_mut(),
        edge.head_label.as_mut(),
        edge.tail_label.as_mut(),
    ]
    .into_iter()
    .flatten()
    {
        l.pos = postproc::map_point(l.pos, rankdir, offset);
    }
}

/// `translate_drawing` (postproc.c:153-172).
pub fn translate_drawing(diag: &mut DiagSink, st: &mut PostState, rankdir: i32, offset: Pt) {
    let shift = offset != (0.0, 0.0);
    if !shift && rankdir == 0 {
        return;
    }
    let n_real = st.nodes.len();
    // the out-edge lists by tail (C walks agfstout/agnxtout adjacency; the
    // port's per-node full-edge filter inside the node loop is O(n·e)).
    // Ascending edge order per tail — exactly the filter's output order.
    let mut out_by_tail: Vec<Vec<usize>> = vec![Vec::new(); n_real];
    if st.state_gvsplines {
        for (e, ed) in st.edges.iter().enumerate() {
            if ed.tail_node < n_real {
                out_by_tail[ed.tail_node].push(e);
            }
        }
    }
    for id in 0..n_real {
        if rankdir != 0 {
            // gv_nodesize(v, false) (postproc.c:163) — the UNflipped pair
            // reset before the coordinate move
            let (w, h) = (st.nodes[id].width_in, st.nodes[id].height_in);
            let (lw, rw, ht) = crate::common::shape::gv_nodesize(w, h);
            // the lw/rw/ht reset is postproc-visible only through later
            // passes; PostState carries the pair the pass needs, so the
            // reset's effect here is documented-not-stored (W2 attaches the
            // emit rows from the engine's own NodeInfo, which keeps lw/rw/ht)
            let _ = (lw, rw, ht);
        }
        st.nodes[id].coord = postproc::map_point(st.nodes[id].coord, rankdir, offset);
        if let Some(l) = st.nodes[id].xlabel.as_mut() {
            l.pos = postproc::map_point(l.pos, rankdir, offset);
        }
        // `if (State == GVSPLINES)` (postproc.c:167-169): C maps the edge on
        // its TAIL's turn (agfstout(g, v)), so each edge is mapped exactly
        // once — map_point is not idempotent (rotation + offset)
        if st.state_gvsplines {
            for &e in &out_by_tail[id] {
                map_edge(diag, st, e, rankdir, offset);
            }
        }
    }
    translate_bb(st, 0, rankdir, offset);
}

// ---------------------------------------------------------------------------
// addXLabels (postproc.c:405-587) — the neato-family driver over PostState,
// landed with its first live consumer (W2 patchwork; the dot flavor's twin
// is `layout::dot::postproc::add_x_labels`, same C text over DotState)
// ---------------------------------------------------------------------------

/// `HAVE_EDGE(ep)` (postproc.c:399) — `et != EDGETYPE_NONE && ED_spl != NULL`.
fn have_edge(st: &PostState, e: usize) -> bool {
    st.et != crate::common::spline::EDGETYPE_NONE && st.edges[e].spl.is_some()
}

/// `countClusterLabels` (postproc.c:389-399).
fn count_cluster_labels(st: &PostState, gi: usize) -> usize {
    let mut i = 0usize;
    if gi != 0 && matches!(&st.graphs[gi].label, Some(l) if l.set) {
        i += 1;
    }
    for c in st.graphs[gi].children.clone() {
        i += count_cluster_labels(st, c);
    }
    i
}

/// `addClusterObj` (postproc.c:373-392) — the clusters' set labels, deepest
/// first (the recursion runs before the label at each level).
fn add_cluster_obj(st: &PostState, gi: usize, mut bb: (Pt, Pt), objs: &mut Vec<Obj>) -> (Pt, Pt) {
    for c in st.graphs[gi].children.clone() {
        bb = add_cluster_obj(st, c, bb, objs);
    }
    if gi != 0 {
        if let Some(l) = st.graphs[gi].label.as_ref() {
            if l.set {
                let mut o = Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None };
                bb = postproc::add_label_obj(l.pos, l.dimen, &mut o, bb, false);
                objs.push(o);
            }
        }
    }
    bb
}

/// `updateBB` (utils.c:624-628) — grow the ROOT graph's box by a placed
/// label (postproc.c:578-582).
fn update_bb(st: &mut PostState, pos: Pt, dimen: Pt, flip: bool) {
    let bb = &mut st.graphs[0].bb;
    *bb = postproc::add_label_bb(*bb, pos, dimen, flip);
}

/// `addXLabels` (postproc.c:405-587).  The walk reads only the PostState
/// rows: per node its `xlabel`, then each out-edge's four label records in
/// C's `agfstout` order (model edge order — `e_seq` is a Dttree on AGSEQ,
/// the creation order the model's edge Vec keeps).  Diagnostics ride the
/// caller's sink (the two `no position for …` agwarningf arms; under
/// patchwork they are unreachable — the engine creates no edge label
/// records).
fn add_xlabels(diag: &mut DiagSink, st: &mut PostState) {
    let has = st.has_labels;
    let et = st.et;
    let mut n_nlbls = 0usize; // # of unset node xlabels
    let mut n_elbls = 0usize; // # of unset edge labels or xlabels
    let mut n_set_lbls = 0usize; // # of set xlabels and edge labels
    let mut n_clbls = 0usize; // # of set cluster labels
    // postproc.c:425-430 — the early-out gate (EdgeLabelsDone rides
    // [`PostState::edge_labels_done`], the C static's per-state twin)
    if has & crate::cgraph::model::has_labels::NODE_XLABEL == 0
        && has & crate::cgraph::model::has_labels::EDGE_XLABEL == 0
        && has & crate::cgraph::model::has_labels::TAIL_LABEL == 0
        && has & crate::cgraph::model::has_labels::HEAD_LABEL == 0
        && (has & crate::cgraph::model::has_labels::EDGE_LABEL == 0 || st.edge_labels_done)
    {
        return;
    }

    let n_nodes = st.nodes.len();
    // The counts walk (postproc.c:428-464): xlabel, head, tail, label.
    // (`n_set_lbls`'s only C consumer is `n_objs`'s calloc size, postproc.c
    // :471-475 — mirrored as the objs capacity below.)
    for id in 0..n_nodes {
        if !st.live.get(id).copied().unwrap_or(true) {
            continue;
        }
        if let Some(l) = &st.nodes[id].xlabel {
            if l.set {
                n_set_lbls += 1;
            } else {
                n_nlbls += 1;
            }
        }
        // agfstout/agnxtout walk the node's out_seq Dttree ordered by
        // agedgeseqcmpf (edge.c:388-402): head AGSEQ, then edge AGSEQ — the
        // model's (head NodeId, edge ix) pair.  The walk order decides the
        // object indexes the solver's Hilbert ties break on.
        let mut out: Vec<usize> = (0..st.edges.len())
            .filter(|&e| st.edges[e].tail_node == id)
            .collect();
        out.sort_by_key(|&e| (st.edges[e].head_node, e));
        for e in out {
            if let Some(l) = &st.edges[e].xlabel {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, e) {
                    n_elbls += 1;
                }
            }
            if let Some(l) = &st.edges[e].head_label {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, e) {
                    n_elbls += 1;
                }
            }
            if let Some(l) = &st.edges[e].tail_label {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, e) {
                    n_elbls += 1;
                }
            }
            if let Some(l) = &st.edges[e].label {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, e) {
                    n_elbls += 1;
                }
            }
        }
    }
    if has & crate::cgraph::model::has_labels::GRAPH_LABEL != 0 {
        n_clbls = count_cluster_labels(st, 0);
    }

    // A label for each unpositioned external label (postproc.c:466-468)
    let n_lbls = n_nlbls + n_elbls;
    if n_lbls == 0 {
        return;
    }

    let flip = st.flip();
    // An object for each node, each positioned external label, any cluster
    // label, and all unset edge labels and xlabels (postproc.c:471-475).
    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        eprintln!("XL| counts nn={} ne={} set={} cl={} has={:#x}", n_nlbls, n_elbls, n_set_lbls, n_clbls, has);
    }
    let mut objs: Vec<Obj> = Vec::with_capacity(n_nodes + n_set_lbls + n_clbls + n_elbls);
    let mut lbls: Vec<XLabel> = Vec::new();
    // C's `bb.LL = (pointf){DBL_MAX, …}` — the placer's own box
    let mut placer_bb: (Pt, Pt) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    // Which record each lbls slot came from, for the pos write-back:
    // (kind, index) with kind 0 = edge label, 1 = tail, 2 = head, 3 = edge
    // xlabel; node xlabels are (4, node id).
    let mut slot_owner: Vec<(u8, usize)> = Vec::new();

    // The object walk (postproc.c:477-565): per node its object + xlabel,
    // then each out-edge's label, tail, head, xlabel.
    for id in 0..n_nodes {
        if !st.live.get(id).copied().unwrap_or(true) {
            continue;
        }
        // addNodeObj (postproc.c:351-371)
        let sz = (st.nodes[id].width_in * 72.0, st.nodes[id].height_in * 72.0);
        let pos = (
            st.nodes[id].coord.0 - sz.0 / 2.0,
            st.nodes[id].coord.1 - sz.1 / 2.0,
        );
        objs.push(Obj { pos, sz, lbl: None });
        postproc::adjust_bb(&mut placer_bb, objs.last().expect("pushed"));
        if let Some(l) = st.nodes[id].xlabel.as_ref() {
            if l.set {
                objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                let o = objs.last_mut().expect("pushed");
                placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
            } else {
                // postproc.c:485-489 — the UNSET node xlabel adds NO object
                // of its own (initObj = 0): it only hangs the label off the
                // node's object slot.
                postproc::add_x_label(
                    l.dimen,
                    &mut objs,
                    &mut lbls,
                    false,
                    (0.0, 0.0),
                    flip,
                );
                slot_owner.push((4, id));
            }
        }
        // the same out_seq order (see the counts walk above)
        let mut out: Vec<usize> = (0..st.edges.len())
            .filter(|&e| st.edges[e].tail_node == id)
            .collect();
        out.sort_by_key(|&e| (st.edges[e].head_node, e));
        for e in out {
            if let Some(l) = st.edges[e].label.clone() {
                if l.set {
                    objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if have_edge(st, e) {
                    let seed = {
                        let spl = st.edges[e].spl.as_ref().expect("HAVE_EDGE checked");
                        postproc::edge_midpoint(et, spl)
                    };
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((0, e));
                } else {
                    diag.push((DiagLevel::Warn, format!("no position for edge with label {}\n", l.text)));
                    continue;
                }
            }
            if let Some(l) = st.edges[e].tail_label.clone() {
                if l.set {
                    objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if have_edge(st, e) {
                    let seed = {
                        let spl = st.edges[e].spl.as_ref().expect("HAVE_EDGE checked");
                        postproc::edge_tailpoint(spl)
                    };
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((1, e));
                } else {
                    diag.push((DiagLevel::Warn, format!("no position for edge with tail label {}\n", l.text)));
                    continue;
                }
            }
            if let Some(l) = st.edges[e].head_label.clone() {
                if l.set {
                    objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if have_edge(st, e) {
                    let seed = {
                        let spl = st.edges[e].spl.as_ref().expect("HAVE_EDGE checked");
                        postproc::edge_headpoint(spl)
                    };
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((2, e));
                } else {
                    diag.push((DiagLevel::Warn, format!("no position for edge with head label {}\n", l.text)));
                    continue;
                }
            }
            if let Some(l) = st.edges[e].xlabel.clone() {
                if l.set {
                    objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if have_edge(st, e) {
                    let seed = {
                        let spl = st.edges[e].spl.as_ref().expect("HAVE_EDGE checked");
                        postproc::edge_midpoint(et, spl)
                    };
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((3, e));
                } else {
                    diag.push((DiagLevel::Warn, format!("no position for edge with xlabel {}\n", l.text)));
                    continue;
                }
            }
        }
    }
    if n_clbls != 0 {
        placer_bb = add_cluster_obj(st, 0, placer_bb, &mut objs);
    }

    // label_params_t params = {.bb = placer_bb, .force = …} (postproc.c
    // :568-572) — `force` rides [`PostState::force`] (the hoisted attribute
    // read; see the field docs).
    let force = st.force;

    // The verified candidate scan order chain turns the object boxes into
    // the candidate order (the same chain the dot flavor drives).
    let items: Vec<(Pt, Pt, Pt)> = objs
        .iter()
        .map(|o| {
            let lsz = match o.lbl {
                Some(l) => lbls[l].sz,
                None => (0.0, 0.0),
            };
            (o.pos, o.sz, lsz)
        })
        .collect();
    let candidate_order = match crate::common::xlabel::hilbert_candidate_order(&items, placer_bb)
    {
        Ok(o) => o,
        Err(e) => {
            diag.push((DiagLevel::Err, e.to_string()));
            return;
        }
    };
    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        eprintln!("XL| objs={} lbls={} slots={}", objs.len(), lbls.len(), slot_owner.len());
        for (i, l) in lbls.iter().enumerate() {
            eprintln!("XL| lbl[{}] set={} dimen=({:.4},{:.4})", i, l.set, l.sz.0, l.sz.1);
        }
    }
    crate::common::xlabel::place_labels(&mut objs, &mut lbls, &candidate_order, force);
    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        for (i, l) in lbls.iter().enumerate() {
            eprintln!("XL| placed[{}] set={} pos=({:.4},{:.4})", i, l.set, l.pos.0, l.pos.1);
        }
    }

    // postproc.c:572-583 — write the placed positions back and grow GD_bb
    let mut cnt = 0usize;
    for (slot, (kind, idx)) in slot_owner.iter().enumerate() {
        let xl = &lbls[slot];
        if !xl.set {
            continue;
        }
        cnt += 1;
        let pos = postproc::center_pt(xl);
        let dimen = xl.sz;
        let lp = match *kind {
            0 => st.edges[*idx].label.as_mut(),
            1 => st.edges[*idx].tail_label.as_mut(),
            2 => st.edges[*idx].head_label.as_mut(),
            3 => st.edges[*idx].xlabel.as_mut(),
            _ => st.nodes[*idx].xlabel.as_mut(),
        }
        .expect("the record the slot came from");
        lp.pos = pos;
        lp.set = true;
        // updateBB(gp, lp) (postproc.c:578) — the ROOT graph's box
        update_bb(st, pos, dimen, flip);
        if std::env::var("W5_DEBUG_SOLVER").is_ok() {
            let bb = st.graphs[0].bb;
            eprintln!("XL| placed kind={} idx={} pos=({:.4},{:.4}) dimen=({:.4},{:.4}) bb=({:.4},{:.4})-({:.4},{:.4})",
                kind, idx, pos.0, pos.1, dimen.0, dimen.1, bb.0.0, bb.0.1, bb.1.0, bb.1.1);
        }
    }

    // postproc.c:582-587: the Verbose arm is the documented-unported trace
    // channel; the non-verbose shortfall is a real agwarningf.
    if cnt != n_lbls {
        diag.push((
            DiagLevel::Warn,
            format!("{cnt} out of {n_lbls} exterior labels positioned.\n"),
        ));
    }
}

/// `do_graph_label` (input.c:830-905), the graph_init slice that runs per
/// TOP-LEVEL graph before any engine (input.c:709) — patchwork has no other
/// caller (its clusters never get labels: mkClusters binds no label, so the
/// SVG cluster group draws the box only).  Writes `GD_label(root)`, the
/// `label_pos` bits and the `GRAPH_LABEL` bit of `GD_has_labels(root)`.
pub fn do_graph_label(g: &Graph, st: &mut PostState, diag: &mut DiagSink) {
    let Some(str) = g.attr(&[], crate::cgraph::model::AttrCat::Graph, "label") else {
        return;
    };
    if str.is_empty() {
        return;
    }
    st.has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
    let font = crate::common::shape::text::graph_font_at(g, &[]);
    let mut html_diag = crate::common::shape::html::HtmlDiag::new(true);
    let label = crate::common::shape::text::make_graph_label_at(g, &[], &str, &font, &mut html_diag);
    if html_diag.error {
        // the html graph-label error counts into the recorded exit (DEV-009)
        diag.push((DiagLevel::Err, String::new()));
    }
    let label_pos = {
        let labelloc = g
            .attr(&[], crate::cgraph::model::AttrCat::Graph, "labelloc")
            .unwrap_or("");
        // the ROOT arm (input.c:863-871): labelloc 't' → AT_TOP, else
        // AT_BOTTOM; labeljust adds AT_LEFT/AT_RIGHT (input.c:872-879)
        let mut pos_flag = if labelloc.starts_with('t') { 1u8 } else { 0u8 };
        match g
            .attr(&[], crate::cgraph::model::AttrCat::Graph, "labeljust")
            .unwrap_or("")
            .as_bytes()
            .first()
        {
            Some(b'l') => pos_flag |= 2,
            Some(b'r') => pos_flag |= 4,
            _ => {}
        }
        pos_flag
    };
    st.graphs[0].label = Some(LabelPost {
        text: label.text.clone(),
        pos: (0.0, 0.0),
        dimen: label.dimen,
        set: false,
    });
    st.graphs[0].label_pos = label_pos;
}
