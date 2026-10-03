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

use crate::cgraph::model::Bezier;
use crate::common::postproc::{
    self, place_flip_graph_label_pos, place_graph_label_pos, place_root_label_pos, Pt,
};
use crate::layout::DiagLevel;

/// One label record's postproc-visible fields (C `textlabel_t`'s
/// `pos`/`dimen`/`set`, types.h:110-118).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelPost {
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

    // addXLabels(g) (postproc.c:616) — the driver lands with the first
    // consumer wave (module docs); the solver and every primitive are shared.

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
            let out: Vec<usize> = (0..st.edges.len())
                .filter(|&e| st.edges[e].tail_node == id)
                .collect();
            for e in out {
                map_edge(diag, st, e, rankdir, offset);
            }
        }
    }
    translate_bb(st, 0, rankdir, offset);
}
