//! The twopi layout engine (M2 W4) — `lib/twopigen` behind the P25
//! [`LayoutEngine`] trait: `twopiinit.c` (186 lines) here, `circle.c`
//! (343 lines) in [`circle`], the init half in [`init`].  The root-centered
//! radial layout: BFS ranks from a chosen center, subtree-proportional
//! spans, `ranksep` ring radii.  No RNG anywhere in lib/twopigen (grep over
//! the C; spec `NoRngNoSolverNoSortv`) — the rng.rs streams are untouched.
//!
//! Pipeline (twopiinit.c:71-153): the empty-graph guard BEFORE init
//! (`if (agnnodes(g) == 0) return;` :78-79 — the run's only effect is the
//! shared pre-stage, so empty `-Tcanon` prints the `node [label="\N"]`
//! default alone; probed), `twopi_init_graph` (setEdgeType, Ndim = 2, the
//! node/edge init), root resolution (:82-96), the component dispatch
//! (:98-149 — ccomps on the ORIGINAL graph, `circleLayout` per component,
//! `adjustNodes`, the multi-CC pack, `spline_edges`), the two root
//! writebacks (:112/:134 `agxset(c, rootattr, "1")`, :150-151
//! `agset(g, "root", agnameof(ctr))` — THE ONLY canon-visible mutations of
//! either engine, spec `TwopiRootWriteback`), and `dotneato_postprocess`
//! (:152) which runs UNCONDITIONALLY on non-empty graphs — including after
//! the weight=0 error path.
//!
//! The probed single-node crash (`graph { root="x"; a; }` → reference rc
//! 139 SIGSEGV, `agnameof(NULL)` at twopiinit.c:151 via id.c:145) is the
//! crash-for-crash class (spec Controller ruling 4): a loud named abort,
//! rc 101, naming both anchors, with the test-only pin asserting the
//! reference's rc 139 as the missing byte oracle.  Never a silent fallback.
//!
//! The `-v` traces (circle.c:292-297/:327-329, pack.c:1289-1291) are the
//! unported Verbose channel (the adjust spec's ruling-5 class; ledger #33
//! debt).  The component subgraphs `ccomps` creates are deleted again
//! before the writeback (twopiinit.c:145-147) — model-side engine subgraphs
//! dropped with the layout, canon-invisible.
//!
//! `gvc::TwopiEngine` — the plugin object — stays in `gvc.rs` and calls
//! [`twopi_layout`] across the module boundary (the nop precedent).

pub(crate) mod circle;
pub(crate) mod init;
mod pack;
pub(crate) mod splines;

use crate::cgraph::model::{AttrCat, Boxf, Graph, NodeId, Spline};
use crate::common::shape::text;
use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
use crate::layout::neato::postproc::{self as neato_post, EdgePost, NodePost, PostState};
use crate::layout::support::ccomps::{self, MarkStore};
use crate::layout::{LayoutCtx, LayoutFailure};

use circle::{Comp, Radial};
use init::Tables;

/// `twopi_layout` (twopiinit.c:71-153) — the engine entry behind
/// [`LayoutEngine`].
#[allow(clippy::too_many_lines)]
pub fn twopi_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // graph_init's Concentrate slice (input.c:700-701): `p = agget(g,
    // "concentrate"); Concentrate = mapbool(p);` — the process global the
    // post pass's `lost %s %s edge` gate (postproc.c:104) reads, set
    // before the engine like the rest of graph_init.
    ctx.concentrate =
        crate::common::map_bool(g.attr(&[], AttrCat::Graph, "concentrate").unwrap_or(""));
    // graph_init's do_graph_label slice (input.c:709, :830-905) — C runs it
    // BEFORE the engine (the patchwork twin's placement), so even the
    // early-return graph carries the root label record.
    let (root_label, mut label_sink) = root_graph_label(g);
    for (level, text) in label_sink.drain(..) {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }

    // twopiinit.c:78-79 — the empty guard BEFORE init: no setEdgeType, no
    // Ndim write, no node/edge init, no post pass.  The init-time label
    // record rides the early return (the patchwork twin).
    if g.iter_nodes().next().is_none() {
        g.layout.has_labels |= root_label.has_labels_bit;
        if let Some(l) = &root_label.label {
            g.layout.root_label_pos = Some(l.pos);
            g.layout.root_label_dimen = Some(l.dimen);
        }
        return Ok(());
    }

    // ---- twopi_init_graph (twopiinit.c:55-59) ----
    // :56 — setEdgeType(g, EDGETYPE_LINE) (utils.c:1423-1437); the store is
    // consumed by the shared spline stage's EDGE_TYPE read.
    let edge_type = crate::layout::neato::state::set_edge_type(g, crate::common::spline::EDGETYPE_LINE);
    // :57 — `Ndim = GD_ndim(agroot(g)) = 2` ("The algorithm only makes
    // sense in 2D") — the late_int "dim" alternative is COMMENTED OUT in C
    // (circularinit.c:61); no attribute is read.
    g.layout.ndim = 2;
    // :58 — twopi_init_node_edge
    let mut diag = std::mem::take(&mut ctx.diagnostics);
    let (mut rows, port_warnings) = init::twopi_init_node_edge(g, &mut diag)?;
    for text in port_warnings {
        // C prints at raise time (chkPort inside common_init_edge); the
        // engine's collected shape prints in the same order
        crate::common::warn_stderr(&format!("{text}\n"));
    }

    // ---- root resolution (twopiinit.c:82-96) ----
    // :82 — `s = agget(g, "root")`: None when undeclared.
    let s = g.attr(&[], AttrCat::Graph, "root").map(str::to_string);
    let mut ctr: Option<NodeId> = None;
    let mut set_root = false;
    if let Some(s) = &s {
        if !s.is_empty() {
            // :84 — ctr = agfindnode(g, s)
            ctr = g.lookup_node(&[], s);
            if ctr.is_none() {
                // :86-87 — the two messages CONCATENATE on stderr (the
                // first has NO trailing newline; AGPREV continues it)
                diag.record(
                    crate::layout::DiagLevel::Warn,
                    format!("specified root node \"{s}\" was not found."),
                );
                diag.record_prev("Using default calculation for root node\n");
                set_root = true;
            }
        } else {
            // :90-92 — declared EMPTY: setRoot = true
            set_root = true;
        }
    }
    // :94-96 — `rootattr = agattr_text(g, AGNODE, "root", 0)`: FIND-ONLY
    // (attr.c:326-329); setLocalRoot = rootattr != NULL.
    let rootattr_declared = g.attr_def(&[], AttrCat::Node, "root").is_some();
    let set_local_root = rootattr_declared;

    // ---- the component dispatch (twopiinit.c:98-149) ----
    // :98 — `if (agnnodes(g))` — tautological after the :78 guard (kept
    // for the shape).
    let node_len = g.iter_nodes().count();
    let mut rad: Vec<Radial> = (0..node_len).map(|_| Radial::default()).collect();
    let mut marks = MarkStore::new();
    let mut diag_sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();

    // :102 — `ccs = ccomps(g, &ncc, 0)` — directly on the ORIGINAL graph;
    // the components are plain subgraphs holding the same node objects.
    let comps = ccomps::ccomps(g, &[], None, &mut marks);
    let ncc = comps.len();
    // per-component state the dispatch threads
    let mut comp_views: Vec<Comp> = Vec::with_capacity(ncc);
    let mut comp_nodes: Vec<Vec<NodeId>> = Vec::with_capacity(ncc);
    if ncc > 1 {
        // :119-121 — getPackInfo(g, l_node, CL_OFFSET, &pinfo);
        // pinfo.doSplines = false (the Verbose "  margin %u\n" trace is
        // the unported channel)
        // (built below, after the per-component layout)
    }
    for cc in &comps {
        // `agfstnode(sg)` walks the subgraph's n_seq — ordered by the
        // node's GLOBAL AGSEQ (node.c:283-288, agsubnodeseqcmpf), i.e.
        // creation order, NOT the ccomps dfs pop order the port's
        // `Component.members` records.  Every C walk below the ccomps
        // call (node_induce's agfstnode(sg), findRootNode, circleLayout)
        // is this creation order; the sort is the walk.
        let mut members = cc.members.clone();
        members.sort_unstable();
        // :129 — `graphviz_node_induce(sg, NULL)` (multi-CC only; the
        // single-component run never builds the subgraph's edge set).
        // The ccomps subgraphs hold nodes only — "these must be obtained
        // from the root graph" (ccomps.c:199).
        if ncc > 1 {
            ccomps::node_induce(g, &cc.path.clone(), &members, None);
        }
        // the induced edge list, in the subgraph's own AGSEQ order
        // (graphviz_node_induce's per-member agfstout walk), but keyed by
        // ROOT arena index — the `weight` gate reads the root edge's
        // attributes (circle.c:120-128)
        let member_set: std::collections::HashSet<NodeId> = members.iter().copied().collect();
        let induced: Vec<(usize, NodeId, NodeId)> = if ncc > 1 {
            // the per-member agfstout walk at O(N+E): one sweep buckets the
            // root edges by tail in arena order, then each member consumes
            // its bucket in member order — the exact candidate sequence the
            // retired per-member whole-list rescan produced (O(members x
            // edges); it was the last scan-class hotspot in the wideflat
            // profile)
            let mut by_tail: Vec<Vec<(usize, NodeId)>> = vec![Vec::new(); node_len];
            for (i, e) in g.edges.iter().enumerate() {
                by_tail[e.tail].push((i, e.head));
            }
            let mut list = Vec::new();
            for &n in &members {
                for &(i, head) in &by_tail[n] {
                    if member_set.contains(&head) {
                        list.push((i, n, head));
                    }
                }
            }
            list
        } else {
            g.edges.iter().enumerate().map(|(i, e)| (i, e.tail, e.head)).collect()
        };
        let comp = Comp::new(&members, &induced);
        // :104-107 (ncc == 1: `if (ctr) lctr = ctr; else if (!rootattr ||
        // !(lctr = findRootNode(g, rootattr))) lctr = 0;`) / :125-128
        // (ncc > 1: the same with `ctr && agcontains(sg, ctr)` first).
        let lctr: Option<NodeId> = match ctr {
            Some(c) if ncc == 1 || comp.idx_opt(c).is_some() => Some(c),
            _ => {
                if !rootattr_declared {
                    None
                } else {
                    find_root_node(g, &comp)
                }
            }
        };
        let lctr_pos = lctr.map(|c| comp.idx(c));
        // :108 / :130 — circleLayout(sg, lctr); `None` is C's NULL return
        // (the single-node arm).
        let c = circle::circle_layout(g, &comp, &mut rad, lctr_pos, &mut diag_sink)?;
        let c_id = c.map(|cp| comp.nodes[cp]);
        // :109-110 / :131-132 — `if (setRoot && !ctr) ctr = c;` — the
        // auto-chosen center becomes THE root for the writeback (and for
        // later components' agcontains probes).
        if set_root && ctr.is_none() {
            ctr = c_id;
        }
        // :111-112 (ncc == 1: `if (setLocalRoot && !lctr)`) / :133-134
        // (ncc > 1: `if (setLocalRoot && (!lctr || (lctr == ctr)))`) —
        // `agxset(c, rootattr, "1")`: the auto-chosen center node is
        // marked (canon-visible; an explicit `ctr` is marked in the
        // multi-CC branch when it is the component's local root).  `c`
        // can be C's NULL here exactly when a component is a single node
        // with no resolvable local root: C dereferences it inside agxset
        // and segfaults (rc 139, probed `graph { node [root=x]; a; }`)
        // — the crash-for-crash abort cites the reached site.
        let mark = if ncc == 1 {
            set_local_root && lctr.is_none()
        } else {
            set_local_root && (lctr.is_none() || lctr == ctr)
        };
        if mark {
            let Some(cn) = c_id else {
                // crash-for-crash (the A6 ruling's shape): C dereferences
                // NULL inside agxset and segfaults deterministically —
                // probed `graph { node [root=x]; a; }`: reference rc 139
                // the ref stderr carries the warning pair C printed before
                // the crash; flush the buffered diag records (same prefixes
                // the CLI drain adds)
                for d in diag.iter() {
                    if d.text.is_empty() {
                        continue;
                    }
                    if d.level == crate::layout::DiagLevel::Err {
                        crate::common::err_stderr(&d.text);
                    } else {
                        crate::common::warn_stderr(&d.text);
                    }
                }
                panic!(
                    "twopiinit.c:{} agxset(c, rootattr, \"1\") on the NULL circleLayout return (single-node component, no local root; reference exits SIGSEGV, rc 139)",
                    if ncc == 1 { "112" } else { "134" }
                );
            };
            let _ = g.set_node_attr(cn, "root", "1");
        }
        // :116 / :135 — adjustNodes(sg) — the overlap family on the
        // component's nodes
        adjust_component(g, &rows, &comp, &mut rad, &mut diag)?;
        comp_views.push(comp);
        comp_nodes.push(members);
    }
    for (level, text) in diag_sink.drain(..) {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }

    // ---- the multi-CC pack (twopiinit.c:142) ----
    if ncc > 1 {
        pack_components(g, &rows, &comp_nodes, &comps, &mut rad)?;
    }

    // ---- spline_edges (twopiinit.c:117 / :143) ----
    let splines = splines::spline_edges(g, &mut rows, &mut rad, edge_type, &mut diag_sink)?;

    // ---- the component-subgraph deletion (twopiinit.c:145-147) ----
    // `for (i) agdelete(g, ccs[i]);` — the components are the root's LAST
    // subgraphs in creation order, so the descending removal keeps every
    // earlier path stable (the remove_fill precedent).
    let mut cc_ixs: Vec<usize> = comps.iter().map(|c| c.path[0]).collect();
    cc_ixs.sort_unstable();
    for i in cc_ixs.into_iter().rev() {
        g.subgraphs.remove(i);
    }

    // ---- the root GRAPH writeback (twopiinit.c:150-151) ----
    // `if (setRoot) agset(g, "root", agnameof(ctr));` — ctr is STILL NULL
    // exactly when every component took the single-node arm (which returns
    // its argument) with no root resolvable: C dereferences NULL through
    // agnameof (id.c:145) and segfaults (rc 139, probed).  Crash-for-crash:
    // the loud named abort, citing both anchors (spec ruling 4).
    if set_root {
        let Some(c) = ctr else {
            // crash-for-crash (the A6 ruling's shape): C's
            // `agnameof(ctr)` dereferences NULL through agraphof
            // (id.c:145-170) and segfaults deterministically — probed
            // `graph { root="x"; a; }`: reference rc 139
            // the ref stderr carries the warning pair C printed before
            // the crash; flush the buffered diag records
            for d in diag.iter() {
                if d.text.is_empty() {
                    continue;
                }
                if d.level == crate::layout::DiagLevel::Err {
                    crate::common::err_stderr(&d.text);
                } else {
                    crate::common::warn_stderr(&d.text);
                }
            }
panic!(
                "twopiinit.c:151 + id.c:145 agnameof(ctr) on the NULL center (setRoot with every component single-node and no resolvable root; reference exits SIGSEGV, rc 139)"
            );
        };
        let name = g.node(c).name.clone();
        g.set_attr(&[], AttrCat::Graph, "root", &name);
    }

    // ---- dotneato_postprocess (twopiinit.c:152) ----
    let mut st = build_post_state(g, &rows, &splines, edge_type, ctx.concentrate)?;
    st.graphs[0].label = root_label.label;
    st.graphs[0].label_pos = root_label.label_pos;
    st.has_labels |= root_label.has_labels_bit;
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_post::gv_postprocess(&mut sink, &mut st, true);
    for (level, text) in sink {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    ctx.diagnostics = diag;
    attach_rows(g, &st, &rows, &splines);
    Ok(())
}

/// C's per-tail root walk `for (n = agfstnode(g); ...) for (e = agfstout(g,
/// n); ...)` — the edge order every twopi/neato-spline root loop uses
/// (twopiinit.c:48-52; neatosplines.c:638-641, :641-673, :749-751,
/// :755-771): per node in creation order, its out-edges in the out-dict's
/// `(AGSEQ(head), AGSEQ(edge))` order (edge.c:388-402).  Every edge
/// appears EXACTLY ONCE — `installedge` files the out image under the
/// declared tail only (edge.c:166-183); the in image lands in the head's
/// `in_seq`, which `agfstout` never reads.
pub(crate) fn per_tail_edge_walk(g: &Graph) -> Vec<usize> {
    let mut by_tail: Vec<Vec<usize>> = vec![Vec::new(); g.iter_nodes().count()];
    for (i, e) in g.edges.iter().enumerate() {
        by_tail[e.tail].push(i);
    }
    for list in by_tail.iter_mut() {
        list.sort_by_key(|&i| (g.edges[i].head, i));
    }
    by_tail.into_iter().flatten().collect()
}

/// `findRootNode` (twopiinit.c:61-69): the first member whose
/// `mapbool(agxget(n, rootattr))` is true, in creation order; `None` =
/// C's NULL.
fn find_root_node(g: &Graph, comp: &Comp) -> Option<NodeId> {
    // C's findRootNode returns the NODE (twopiinit.c:61-69, agnxtnode walk)
    for &n in comp.nodes.iter() {
        let v = g.node_attr(n, "root").unwrap_or("");
        if crate::common::map_bool(v) {
            return Some(n);
        }
    }
    None
}

/// `adjustNodes(G)` (adjust.c:999-1002) = `removeOverlapAs(G,
/// agget(G, "overlap"))` over one component's nodes.  C passes the
/// COMPONENT subgraph (multi-CC) or the root graph (single-CC); the
/// attribute surface is the same graph either way (attrs live at the
/// root).  `IS_LNODE` (adjust.c:507-509) is always false here — twopi
/// never creates `|edgelabel|` nodes.
fn adjust_component(
    g: &mut Graph,
    rows: &Tables,
    comp: &Comp,
    rad: &mut [Radial],
    diag: &mut crate::layout::Diagnostics,
) -> Result<(), LayoutFailure> {
    let read = |name: &str| g.attr(&[], AttrCat::Graph, name).map(str::to_string);
    let overlap = read("overlap");
    // C's removeOverlapAs returns immediately when the mode is none
    // (am_none) — get_adjust_mode handles that; the node table is still
    // built the same way.
    let mut nodes: Vec<AdjustNode> = Vec::with_capacity(comp.nodes.len());
    let mut positions: Vec<(f64, f64)> = Vec::with_capacity(comp.nodes.len());
    for &n in comp.nodes.iter() {
        let row = &rows.nodes[n];
        nodes.push(AdjustNode {
            pos: rad[n].pos,
            width_in: row.width_in,
            height_in: row.height_in,
            shape: node_shape_of(g, n, row),
            is_cluster: false,
            is_lnode: false,
        });
        positions.push(rad[n].pos);
    }
    // normalize's reference edge (adjust.c:739-742): the first node in
    // creation order with an out-edge, taking its FIRST out-edge — over
    // this component's nodes.  Positions are member indices.  The
    // adjacency's out segment holds exactly the edges whose root tail is
    // n (agfstout order), so the first entry with `tail == n` is C's
    // agfstout.
    let mut first_out_edge = None;
    'outer: for (pos, &n) in comp.nodes.iter().enumerate() {
        for e in 0..comp.adj[pos].len() {
            let (_, root_edge) = comp.adj[pos][e];
            if g.edges[root_edge].tail == n {
                first_out_edge = Some((pos, comp.adj[pos][e].0));
                break 'outer;
            }
        }
    }
    // AdjustAttrs carries `&'static str` (the landed adjust API's fixture
    // shape); C's `agget` returns dict-owned pointers that live for the
    // process — the port's `Box::leak` is the same lifetime discipline
    // (safe Rust, a bounded handful of small strings per layout).
    let leak = |v: Option<String>| -> Option<&'static str> {
        v.map(|s| &*Box::leak(s.into_boxed_str()))
    };
    let attr = AdjustAttrs {
        normalize: leak(read("normalize")),
        scale: leak(read("scale")),
        sep: leak(read("sep")),
        esep: leak(read("esep")),
        voro_margin: leak(read("voro_margin")),
        first_out_edge,
        // `agfindedge(g, p->np, nxp->np)` (constraint.c:242) over the ROW
        // indices; an undirected graph matches either direction
        has_edge: Some(&|a: usize, b: usize| {
            let (na, nb) = (comp.nodes[a], comp.nodes[b]);
            g.find_edge(&[], na, nb, None).is_some()
                || (matches!(g.kind, crate::cgraph::model::GraphKind::Graph)
                    && g.find_edge(&[], nb, na, None).is_some())
        }),
    };
    let mut sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let moved = adjust::adjust_nodes(&nodes, &mut positions, overlap.as_deref(), &attr, &mut sink)?;
    let _ = moved;
    // agwarningf prints at raise time; the channel keeps the same order
    // (adjust.c:827-830's unsupported-prism notice)
    for (level, text) in sink {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    for (pos, &n) in comp.nodes.iter().enumerate() {
        rad[n].pos = positions[pos];
    }
    Ok(())
}

/// C `poly.c`'s `shapeOf`-keyed view ([`NodeShape`]) from the engine row —
/// the polygon vertices (points, CCW), the record box, or the genRound
/// circle's stored-back pair.
pub(crate) fn node_shape_of(
    g: &Graph,
    id: NodeId,
    row: &crate::layout::twopi::init::NodeRow,
) -> crate::layout::neato::poly::NodeShape {
    use crate::layout::neato::poly::NodeShape;
    let samplepoints = g
        .attr_def(&[], AttrCat::Node, "samplepoints")
        .and_then(|_| g.node_attr(id, "samplepoints"))
        .and_then(|raw| crate::common::strconv::c_strtol(raw))
        .map(|v| v as i64);
    match (row.shape_kind, &row.poly, &row.record) {
        (Some(init::ShapeKind::Record), _, Some(f)) => NodeShape::Record { b: f.b },
        (Some(init::ShapeKind::Poly), Some(p), _) if p.sides >= 3 => NodeShape::Polygon {
            // C reads poly->vertices[0..sides] — ring 0 (poly.c:153)
            vertices: p.vertices[..p.sides].to_vec(),
            regular: p.regular,
            is_box_name: {
                let name = text::late_nnstring_node(g, id, "shape", "ellipse");
                name == "box"
            },
            is_polygon_name: {
                let name = text::late_nnstring_node(g, id, "shape", "ellipse");
                name == "polygon"
            },
            samplepoints,
        },
        // the Round arm's `regular` is `poly->regular` (shapes.c:1953:
        // template || the `regular` attribute — PolyInfo::regular carries
        // the fold); a default ellipse is FALSE ⇒ polyOverlap kind 0
        _ => NodeShape::Round {
            width_in: row.width_in,
            height_in: row.height_in,
            samplepoints,
            regular: row.poly.as_ref().map(|p| p.regular).unwrap_or(false),
        },
    }
}

/// The multi-CC `packSubgraphs` (twopiinit.c:142).
fn pack_components(
    g: &mut Graph,
    rows: &Tables,
    comp_nodes: &[Vec<NodeId>],
    comps: &[ccomps::Component],
    rad: &mut [Radial],
) -> Result<(), LayoutFailure> {
    crate::layout::twopi::pack::pack_subgraphs_twopi(g, rows, comp_nodes, comps, rad)?;
    Ok(())
}

/// The engine's spline-stage output — the routed splines and label
/// positions the emit rows carry.
#[derive(Debug, Default)]
pub(crate) struct SplineOut {
    /// per root edge: the `ED_spl` row (None = unrouted).
    pub spl: Vec<Option<Spline>>,
    /// `GD_bb(g)` — `compute_bb`'s result, then the translate.
    pub bb: Boxf,
}

/// The post-stage `PostState` build (the patchwork twin): the node rows
/// (coord/dims/labels), the edge rows (splines + labels), the single graph
/// row (GD_bb; twopi writes no GD_clust — `GD_n_cluster` stays 0 for this
/// engine, so cluster boxes never render under it, probed).
pub(crate) fn build_post_state(
    g: &Graph,
    rows: &Tables,
    spl: &SplineOut,
    edge_type_used: u16,
    concentrate: bool,
) -> Result<PostState, LayoutFailure> {
    let n_nodes = rows.nodes.len();
    let n_edges = rows.edges.len();
    let mut nodes: Vec<NodePost> = Vec::with_capacity(n_nodes);
    for (id, _) in g.iter_nodes() {
        let r = &rows.nodes[id];
        // the ND_coord FIELD (synced by neato_set_aspect to 72*ND_pos,
        // then translated like C) — NOT the ND_pos inches
        nodes.push(NodePost {
            coord: r.coord,
            xlabel: r.xlabel.clone().map(|xl| neato_post::LabelPost {
                text: xl.text,
                pos: (0.0, 0.0),
                dimen: xl.dimen,
                set: false,
            }),
            width_in: r.width_in,
            height_in: r.height_in,
        });
    }
    let edges: Vec<EdgePost> = (0..n_edges)
        .map(|i| {
            let e = &g.edges[i];
            let r = &rows.edges[i];
            let to_lp = |l: &crate::common::shape::text::TextLabel| neato_post::LabelPost {
                text: l.text.clone(),
                pos: l.pos,
                dimen: l.dimen,
                set: l.set,
            };
            EdgePost {
                spl: spl.spl[i].as_ref().map(|s| s.list.clone()),
                label: r.label.as_ref().map(to_lp),
                xlabel: r.xlabel.as_ref().map(to_lp),
                head_label: r.head_label.as_ref().map(to_lp),
                tail_label: r.tail_label.as_ref().map(to_lp),
                tail_name: g.node(e.tail).name.clone(),
                head_name: g.node(e.head).name.clone(),
                tail_node: e.tail,
                head_node: e.head,
                ..EdgePost::default()
            }
        })
        .collect();
    let st = PostState {
        live: Vec::new(), // twopi never deletes a node
        graphs: vec![neato_post::GraphPost {
            children: Vec::new(),
            bb: spl.bb,
            label: None,
            label_pos: 0,
            border: [(0.0, 0.0); 4],
        }],
        nodes,
        edges,
        // GD_rankdir's low bits stay 0 (no LAYOUT_USES_RANKDIR), so flip is
        // false and the post translate offset is the root bb's LL however
        // `rankdir=` is set (the patchwork shape)
        rankdir: 0,
        // `State = GVSPLINES` is `spline_edges_`'s tail (neatosplines.c:775),
        // so `splines=none` returns at :805 before it and `map_edge` — with
        // its `lost %s %s edge` diagnostic — never runs
        state_gvsplines: edge_type_used != crate::layout::neato::state::EDGETYPE_NONE,
        // the process global `Concentrate` (input.c:700-701) — map_edge's
        // `lost %s %s edge` gate (postproc.c:104) reads it, so a
        // concentrate run with twin edges stays silent like C's
        concentrate,
        et: edge_type_used,
        has_labels: rows.has_labels | g.layout.has_labels,
        edge_labels_done: false,
        force: {
            // late_bool(gp, force, true) (postproc.c:568) — the patchwork
            // twin's reading
            if g.attr_def(&[], AttrCat::Graph, "forcelabels").is_none() {
                true
            } else {
                crate::common::map_bool(
                    g.attr(&[], AttrCat::Graph, "forcelabels").unwrap_or_default(),
                )
            }
        },
    };
    Ok(st)
}

/// The emit-row fill (the dot engine's `attach_layout_rows` twin;
/// renderers stay engine-blind, P23).
pub(crate) fn attach_rows(g: &mut Graph, st: &PostState, rows: &Tables, spl: &SplineOut) {
    let n_nodes = rows.nodes.len();
    let n_edges = rows.edges.len();
    g.layout.pos = vec![None; n_nodes];
    g.layout.node_geom = vec![None; n_nodes];
    g.layout.polygon = vec![None; n_nodes];
    g.layout.node_xlabel_pos = vec![None; n_nodes];
    g.layout.splines = vec![None; n_edges];
    g.layout.edge_label_pos = vec![None; n_edges];
    g.layout.head_label_pos = vec![None; n_edges];
    g.layout.tail_label_pos = vec![None; n_edges];
    g.layout.edge_label_set = vec![false; n_edges];
    g.layout.head_label_set = vec![false; n_edges];
    g.layout.tail_label_set = vec![false; n_edges];
    g.layout.edge_xlabel_pos = vec![None; n_edges];
    g.layout.record_rects = vec![None; n_nodes];
    g.layout.bb = st.graphs[0].bb;
    g.layout.has_labels = st.has_labels;
    // the root label record's attach (output.c:239-247 — the record gates,
    // not the `set` bit; place_root_label ran only when the record was
    // unset, so an early-return graph's label attaches at its zero pos)
    if let Some(l) = &st.graphs[0].label {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    // twopi writes no GD_clust: `g.layout.clusters`/`cluster_paths` stay
    // empty (the probed `class="cluster"` absence under -Ktwopi)
    for id in 0..n_nodes {
        let r = &rows.nodes[id];
        g.layout.pos[id] = Some(st.nodes[id].coord);
        g.layout.node_xlabel_pos[id] = st.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
        let (lw, rw, ht) = (r.lw, r.rw, r.ht);
        let coord = st.nodes[id].coord;
        g.layout.node_geom[id] = Some(crate::cgraph::model::NodeGeom {
            bb: ((coord.0 - lw, coord.1 - ht / 2.0), (coord.0 + rw, coord.1 + ht / 2.0)),
            ht,
            lw,
            rw,
        });
        if let Some(rects) = &r.record_rects {
            g.layout.record_rects[id] = Some(rects.clone());
        }
        if let Some(verts) = &r.vertices {
            g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                vertices: verts.clone(),
                sides: r.poly.as_ref().map(|p| p.sides).unwrap_or(0),
                width: r.width_in,
                height: r.height_in,
            });
        }
    }
    // the label rows are the POST-pass state (addXLabels placed the unset
    // records after the routing); the dot attach's unconditional record
    // gate — output.c:180-190 prints the record's text+pos
    for i in 0..n_edges {
        // the POST-pass spline rows (translate_drawing moved the copies
        // the routing installed; the router's own output is the
        // pre-translate space)
        g.layout.splines[i] = st.edges[i].spl.as_ref().map(|list| Spline {
            list: list.clone(),
            bb: spl.bb,
        });
        g.layout.edge_label_pos[i] = st.edges[i].label.as_ref().map(|l| l.pos);
        g.layout.head_label_pos[i] = st.edges[i].head_label.as_ref().map(|l| l.pos);
        g.layout.tail_label_pos[i] = st.edges[i].tail_label.as_ref().map(|l| l.pos);
        g.layout.edge_label_set[i] = st.edges[i].label.as_ref().is_some_and(|l| l.set);
        g.layout.head_label_set[i] = st.edges[i].head_label.as_ref().is_some_and(|l| l.set);
        g.layout.tail_label_set[i] = st.edges[i].tail_label.as_ref().is_some_and(|l| l.set);
        g.layout.edge_xlabel_pos[i] =
            st.edges[i].xlabel.as_ref().filter(|l| l.set).map(|l| l.pos);
    }
}


/// `do_graph_label`'s root slice (input.c:830-905), computed at the point
/// C runs it — inside `graph_init`, before the engine (input.c:709).  The
/// caller transfers the fields onto the PostState it builds after the
/// layout (the patchwork twin).
pub(crate) fn root_graph_label(g: &Graph) -> (RootLabel, neato_post::DiagSink) {
    let mut st = PostState {
        graphs: vec![neato_post::GraphPost::default()],
        ..PostState::default()
    };
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_post::do_graph_label(g, &mut st, &mut sink);
    (
        RootLabel {
            label: st.graphs[0].label.clone(),
            label_pos: st.graphs[0].label_pos,
            has_labels_bit: st.has_labels,
        },
        sink,
    )
}

/// The init-time root label fields ([`root_graph_label`]).
pub(crate) struct RootLabel {
    pub(crate) label: Option<neato_post::LabelPost>,
    pub(crate) label_pos: u8,
    pub(crate) has_labels_bit: u8,
}
