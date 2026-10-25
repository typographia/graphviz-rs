//! `lib/patchwork/patchwork.c` (282 lines) — the tree build, the level
//! layout and the writeback, transcribed 1:1.  Every function cites its C
//! anchor; the arithmetic keeps C's evaluation order (RULEBOOK float law).
//!
//! C's `treenode_t` (patchwork.c:22-34) becomes [`TreeNode`] with the
//! sibling chain (`leftchild`/`rightsib`) modeled as [`TreeNode::children`]
//! in INSERT order — `mkTree`'s `INSERT` macro (patchwork.c:85) appends
//! exactly in that order, and both consumers that walk the chain
//! (`layoutTree`'s gather :156-160 and its recursion walk :190-195,
//! `walkTree` :221-222) read it in insertion order.
//!
//! Not ported (no output surface, allium DiagnosticsVerboseOnly): the five
//! `if (Verbose)` traces (patchwork.c:175-176, :179-183, :244-246) and the
//! DEBUG `dumpTree` (:40-49); `freeTree`/`patchwork_cleanup` (memory only);
//! `ND_alg`'s rdata array and `GD_neato_nlist` (allocated at
//! patchworkinit.c:91-97, never read anywhere in lib/patchwork).

use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::glibc_qsort::glibc_qsort;
use crate::common::shape::{self, text};
use crate::render::fmt::fmt_f;
use crate::layout::{DiagLevel, Diagnostics, LayoutFailure};

use super::tree_map::{tree_map, Rectangle};

/// patchwork.c:36 — `#define DFLT_SZ 1.0`.
const DFLT_SZ: f64 = 1.0;
/// patchwork.c:37 — `#define SCALE 1000.0` ("scale up so that 1 is a
/// reasonable default size").
const SCALE: f64 = 1000.0;

/// `gv_math.h:60-70` — `is_exactly_zero`: a memcmp BIT compare with +0.0,
/// so `-0.0` escapes (the allium AreaValueRule float-special corner).
fn is_exactly_zero(v: f64) -> bool {
    v.to_bits() == 0.0f64.to_bits()
}

/// The tree node's two payloads (patchwork.c:79/:102 — `kind = AGNODE`
/// from `mkTreeNode`, `kind = AGRAPH` from `mkTree`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// patchwork.c:79 — a leaf holding one node.
    Node,
    /// patchwork.c:102 — a level holding the cluster arena graph `gi`.
    Graph,
}

/// C `treenode_t` (patchwork.c:22-34).
pub(crate) struct TreeNode {
    pub kind: Kind,
    /// `p->area` — the computed scaled area (leaf: getArea; level with
    /// children: fullArea; childless level: getArea on the graph attr).
    pub area: f64,
    /// `p->child_area` — the insertion-order child sum (patchwork.c
    /// :110/:119), set only when children exist (:126).
    pub child_area: f64,
    /// `p->r` — assigned by the root-rectangle step / [`layout_tree`].
    pub r: Rectangle,
    /// The sibling chain in INSERT order (patchwork.c:85/:106-121/:132).
    pub children: Vec<usize>,
    /// `u.n` when `kind == Node` (the NodeId), `u.subg` when `kind ==
    /// Graph` (the cluster-arena index).
    pub payload: usize,
    /// `n_children` (patchwork.c:124) — a real 0 for leaves (gv_alloc
    /// zero-fills, alloc.h:11-13/:47).
    pub n_children: usize,
}

impl TreeNode {
    fn new(kind: Kind, payload: usize) -> Self {
        TreeNode {
            kind,
            area: 0.0,
            child_area: 0.0,
            r: Rectangle::default(),
            children: Vec::new(),
            payload,
            n_children: 0,
        }
    }
}

/// `common_init_node`'s (utils.c:427-454) engine-visible products for one
/// node: what the renderers read off the emit rows and the `vertices`
/// attach consumes.
pub(crate) struct NodeInit {
    /// `ND_xlabel(n)` — the record `make_label` built (utils.c:443-447);
    /// `None` when `N_xlabel` is unbound or the value is empty.  Its `dimen`
    /// feeds the xlabel solver; `pos`/`set` stay the zero/false defaults
    /// until addXLabels fills them.
    pub xlabel: Option<text::TextLabel>,
    /// `ND_width`/`ND_height` after poly_init's rewrite (shapes.c
    /// :2377-2380), inches — what C's fields hold from here on.
    pub poly_w: f64,
    pub poly_h: f64,
    /// `ND_shape_info(n)` — the box polygon (only when the `vertices`
    /// attribute is declared, the attach gate at output.c:320).
    pub poly: Option<shape::PolyInfo>,
}

/// `late_double` for a GRAPH-level attribute (utils.c:55-69) against the
/// ROOT-declared symbol — C resolves `gp`/`mp` once at patchworkLayout
/// (patchwork.c:272-273, `agfind*`, never creating) and `agxget`s every
/// level through it, so an attribute declared only on a subgraph is NOT seen
/// (the symbol would be NULL) and the default wins.
pub(crate) fn late_double_graph(
    g: &Graph,
    path: &[usize],
    name: &str,
    declared: bool,
    dflt: f64,
    min: f64,
) -> f64 {
    if !declared {
        return dflt; // utils.c:57-58 — attr == NULL
    }
    match g.attr(path, AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            // utils.c:64-65 — `p == endp` (no conversion) → the default; the
            // FULL strtod grammar (nan/inf/hex, B2): utils.c:64's strtod
            // accepts the specials and so must this read
            Some((v, _used)) if v < min => min, // utils.c:66-67 — clamps UP
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt, // utils.c:59-60 — empty value
    }
}

/// `getArea` (patchwork.c:64-70): `late_double(obj, ap, DFLT_SZ, 0)`, the
/// bit-exact zero test, then `*= SCALE`.  `declared` is the `agfind*`
/// verdict for the symbol (node `area` for leaves, graph `area` for
/// childless levels); `value` is the effective attribute text.
fn get_area(declared: bool, value: Option<&str>) -> f64 {
    let area = match value {
        _ if !declared => DFLT_SZ,
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            // the full strtod grammar (nan/inf/hex — B2); "3abc" still parses
            // 3.0 (the prefix scan), no-conversion takes the default
            Some((v, _used)) if v < 0.0 => 0.0, // late_double's clamp-up-to-minimum
            Some((v, _)) => v,
            None => DFLT_SZ,
        },
        _ => DFLT_SZ,
    };
    let area = if is_exactly_zero(area) { DFLT_SZ } else { area };
    area * SCALE
}

/// `getArea` for a NODE (patchwork.c:66 — `late_double(n, ap, …)`): the
/// `agfind*` verdict plus the node's effective attribute text.
fn get_node_area(g: &Graph, id: NodeId) -> (bool, Option<&str>) {
    let declared = g.attr_def(&[], AttrCat::Node, "area").is_some();
    // late_double reads `agxget(n, ap)` — the node's effective value; the
    // model seeds every node's own value from the default at declaration, so
    // node_attr is the effective string (empty when unset).
    (declared, g.node_attr(id, "area"))
}

/// `fullArea` (patchwork.c:57-62) — `m = late_double(subg, mp, 0, 0)`;
/// `wid = 2.0 * m + sqrt(child_area)` in exactly that operand order;
/// `return wid * wid`.
fn full_area(g: &Graph, path: &[usize], inset_declared: bool, child_area: f64) -> f64 {
    let m = late_double_graph(g, path, "inset", inset_declared, 0.0, 0.0);
    let wid = 2.0 * m + child_area.sqrt();
    wid * wid
}

/// `mkTreeNode` (patchwork.c:74-83) — a leaf with `area = getArea(n, ap)`.
fn mk_tree_node(arena: &mut Vec<TreeNode>, id: NodeId, area: f64) -> usize {
    let ix = arena.len();
    let mut p = TreeNode::new(Kind::Node, id);
    p.area = area;
    arena.push(p);
    ix
}

/// `mkTree` (patchwork.c:91-135) — build one level.  Children, in order:
/// the clusters (discovery order, recursing FIRST so their nodes claim
/// before this level's node loop) then the unclaimed nodes in agfstnode
/// order (C's `n_seq` is a Dttree ordered by AGSEQ, node.c:43-56/:283-291 —
/// global creation order, which [`Graph::iter_local_nodes`] reproduces).
/// `sparent` is C's `SPARENT(n)` claim store.
#[allow(clippy::too_many_arguments)]
pub(crate) fn mk_tree(
    g: &Graph,
    arena: &mut Vec<TreeNode>,
    graphs: &super::GraphTree,
    gi: usize,
    sparent: &mut Vec<Option<usize>>,
    area_node_declared: bool,
    area_graph_declared: bool,
    inset_declared: bool,
) -> usize {
    let ix = arena.len();
    arena.push(TreeNode::new(Kind::Graph, gi));
    let path = graphs.paths[gi].clone();
    let mut child_area = 0.0f64;

    // patchwork.c:106-112 — clusters first, each recursed into its own
    // mkTree; `area += cp->area` in insertion order
    for &ci in &graphs.children[gi] {
        let cp = mk_tree(
            g,
            arena,
            graphs,
            ci,
            sparent,
            area_node_declared,
            area_graph_declared,
            inset_declared,
        );
        arena[ix].children.push(cp);
        arena[ix].n_children += 1;
        child_area += arena[cp].area;
    }

    // patchwork.c:114-122 — the unclaimed nodes, agfstnode order; SPARENT
    // set AFTER insertion
    for (id, _node) in g.iter_local_nodes(&path) {
        if sparent[id].is_some() {
            continue; // patchwork.c:115-116
        }
        let av = get_node_area(g, id);
        let cp = mk_tree_node(arena, id, get_area(av.0, av.1));
        arena[ix].children.push(cp);
        arena[ix].n_children += 1;
        child_area += arena[cp].area;
        sparent[id] = Some(gi); // patchwork.c:121
    }

    // patchwork.c:124-131
    if arena[ix].n_children > 0 {
        arena[ix].child_area = child_area;
        arena[ix].area = full_area(g, &path, inset_declared, child_area);
    } else {
        // a childless level is itself a leaf, sized by the graph's `area`
        let gp_value = g.attr(&path, AttrCat::Graph, "area");
        arena[ix].area = get_area(area_graph_declared, gp_value);
    }
    ix
}

/// `nodecmp` (patchwork.c:137-147) verbatim — descending by the computed
/// area, 0 on ties (NaN keys take the equal arm on both sides).  The SORT
/// itself is glibc qsort ([`glibc_qsort`], allium ruling 1).
fn nodecmp(arena: &Vec<TreeNode>) -> impl Fn(&usize, &usize) -> i32 + '_ {
    move |x, y| {
        let (a, b) = (&arena[*x].area, &arena[*y].area);
        if a < b {
            1
        } else if a > b {
            -1
        } else {
            0
        }
    }
}

/// `layoutTree` (patchwork.c:149-196), recursive over the arena from the
/// root — sort each level's children, shrink the rectangle to exactly the
/// children's area and tile them.
pub(crate) fn layout_tree(arena: &mut Vec<TreeNode>) -> Result<(), LayoutFailure> {
    layout_tree_rec(arena, 0)
}

fn layout_tree_rec(arena: &mut Vec<TreeNode>, ti: usize) -> Result<(), LayoutFailure> {
    // patchwork.c:151 — leaves return (n_children is a real 0)
    if arena[ti].n_children == 0 {
        return Ok(());
    }
    let nc = arena[ti].n_children;

    // patchwork.c:154-160 — gather the sibling chain (insertion order)
    let mut order: Vec<usize> = arena[ti].children.clone();
    debug_assert_eq!(order.len(), nc);

    // patchwork.c:162 — LIST_SORT(nodecmp) = glibc qsort (the tie
    // permutation is the toolchain contract; allium ruling 1)
    let cmp = nodecmp(arena);
    glibc_qsort(&mut order, cmp);

    // patchwork.c:163-166 — areas_sorted[i] = sorted child i's area
    let areas_sorted: Vec<f64> = order.iter().map(|&ix| arena[ix].area).collect();

    // patchwork.c:167-173 — the shrink arithmetic, operands as written
    let h = arena[ti].r.size[1];
    let w = arena[ti].r.size[0];
    let delta = h - w;
    let disc = (delta * delta + 4.0 * arena[ti].child_area).sqrt();
    let m = (h + w - disc) / 2.0;
    let crec = Rectangle {
        x: [arena[ti].r.x[0], arena[ti].r.x[1]],
        size: [w - m, h - m],
    };

    // patchwork.c:174-178 — tree_map + the UNCHECKED deref.  C segfaults on
    // the NULL here (tree_map.c:110-111 → patchwork.c:177-178); the port
    // aborts loudly instead — the A6 crash-for-crash class (intentional
    // named abort, rc 101, reference rc 139; allium ruling 2, pinned at
    // tests/patchwork_c.rs `treemap_overflow_is_a_loud_defined_abort`).
    let recs = tree_map(nc, &areas_sorted, crec).unwrap_or_else(|| {
        panic!(
            "patchwork.c:177-178 dereferences tree_map's NULL (tree_map.c:110-111 overflow, sorted child area sum exceeds the crec): C segfaults here, the port aborts"
        )
    });

    // patchwork.c:177-178 — sorted child i takes recs[i]
    for (i, &ix) in order.iter().enumerate() {
        arena[ix].r = recs[i];
    }

    // patchwork.c:190-195 — recursion walks the ORIGINAL sibling chain
    // (insertion order), AGRAPH children only
    let children = arena[ti].children.clone();
    for &cp in &children {
        if arena[cp].kind == Kind::Graph {
            layout_tree_rec(arena, cp)?;
        }
    }
    Ok(())
}

/// `walkTree` (patchwork.c:211-248) — the writeback.  Levels recurse
/// children FIRST then write `GD_bb`; leaves write the node's coordinate,
/// the gv_nodesize pair and run `finishNode`, collecting each node's
/// [`NodeInit`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn walk_tree(
    g: &mut Graph,
    arena: &[TreeNode],
    ti: usize,
    graphs: &super::GraphTree,
    bbs: &mut Vec<Option<crate::cgraph::model::Boxf>>,
    geo: &mut [super::NodeGeo],
    inits: &mut Vec<Option<NodeInit>>,
    diag: &mut Diagnostics,
    vertices_declared: bool,
) -> Result<(), LayoutFailure> {
    match arena[ti].kind {
        Kind::Graph => {
            // patchwork.c:221-222 — children first
            for &cp in &arena[ti].children {
                walk_tree(
                    g, arena, cp, graphs, bbs, geo, inits, diag, vertices_declared,
                )?;
            }
            // patchwork.c:223-231 — GD_bb(subg) from the rectangle
            let x0 = arena[ti].r.x[0];
            let y0 = arena[ti].r.x[1];
            let wd = arena[ti].r.size[0];
            let ht = arena[ti].r.size[1];
            let ll = (x0 - wd / 2.0, y0 - ht / 2.0);
            let ur = (ll.0 + wd, ll.1 + ht);
            bbs[arena[ti].payload] = Some((ll, ur));
        }
        Kind::Node => {
            let id = arena[ti].payload;
            // patchwork.c:234-239 — ND_coord = the cell center
            geo[id].coord = (arena[ti].r.x[0], arena[ti].r.x[1]);
            // patchwork.c:240-241 — ND_width/ND_height = PS2INCH(cell)…
            let width_in = arena[ti].r.size[0] / 72.0; // PS2INCH (geom.h:63)
            let height_in = arena[ti].r.size[1] / 72.0;
            // …then gv_nodesize (utils.c:1536-1547) — flip is always false
            // for patchwork (allium GraphInitPreStage: the low rankdir bits
            // stay 0), so lw = rw = INCH2PS(width)/2, ht = INCH2PS(height).
            // The /72-then-*72 round trip is kept bit-exact.
            let w = width_in * 72.0; // INCH2PS(ND_width)
            geo[id].lw = w / 2.0;
            geo[id].rw = w / 2.0;
            geo[id].ht = height_in * 72.0; // INCH2PS(ND_height)
            // patchwork.c:243 — finishNode
            let init = finish_node(g, id, geo[id].ht, diag, vertices_declared)?;
            inits[id] = Some(init);
        }
    }
    Ok(())
}

/// `finishNode` (patchwork.c:198-209) — the fontsize auto-fill (when
/// `N_fontsize` is bound and the node's effective fontsize string is empty:
/// `snprintf("%.03f", ND_ht*0.7)` written back, whose ROUND-TRIPPED TEXT —
/// not the double — feeds the label metrics below), then `common_init_node`.
fn finish_node(
    g: &mut Graph,
    id: NodeId,
    nd_ht: f64,
    diag: &mut Diagnostics,
    vertices_declared: bool,
) -> Result<NodeInit, LayoutFailure> {
    // patchwork.c:201 — `if (N_fontsize)`: bound by graph_init's
    // agfindnodeattr (input.c:726), never by the engine
    if g.attr_def(&[], AttrCat::Node, "fontsize").is_some() {
        // patchwork.c:202-203 — `agxget(n, N_fontsize)`; `*str == '\0'`
        let effective = g
            .node_attr(id, "fontsize")
            .map(str::to_string)
            .unwrap_or_default();
        if effective.is_empty() {
            // patchwork.c:204-205 — "%.03f" of ND_ht * 0.7 via agxset
            let buf = fmt_f(nd_ht * 0.7, 3);
            g.set_node_attr(id, "fontsize", &buf);
        }
    }
    common_init_node_state(g, id, diag, vertices_declared)
}

/// `common_init_node` (utils.c:427-454), the patchwork engine's slice: the
/// attribute widths, the label record (the fontsize writeback above already
/// landed, so its round-tripped text is what the metrics read), the
/// `ND_xlabel` record + the `NODE_XLABEL` bit, and the shape's initfn —
/// always the box here (the engine forced `shape=box` per node), whose
/// `poly_init` sizes `ND_width`/`ND_height` to the attribute+label-fit box
/// and produces the `vertices` attach rows.
fn common_init_node_state(
    g: &mut Graph,
    id: NodeId,
    diag: &mut Diagnostics,
    vertices_declared: bool,
) -> Result<NodeInit, LayoutFailure> {
    // utils.c:431-434 — the attribute widths (DEFAULT_NODEWIDTH 0.75/MIN
    // 0.01, DEFAULT_NODEHEIGHT 0.5/MIN 0.02, const.h:72-75)
    let width =
        text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
    let height = text::late_double_node(
        g,
        id,
        "height",
        shape::DEFAULT_NODE_HEIGHT,
        shape::MIN_NODE_HEIGHT,
    );
    // utils.c:435 — bind_shape(late_nnstring(n, N_shape, …)): the engine
    // wrote "box" on every node, so this binds the box template — unless a
    // resolvable `shapefile` rewrites the name to `custom` (shapes.c:3975-
    // 3979), which is the one case the usershape probe below fires on
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
    // utils.c:438-442 — make_label(str, aghtmlstr(str), shapeOf ==
    // SH_RECORD, fi…).  `shape=box` is never a record; the html/plain split
    // is make_label's.  The html parse errors count into the recorded exit
    // (DEV-009) exactly like the dot engine's wiring.
    let mut label = text::TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..text::TextLabel::default()
    };
    let is_html = g.node(id).attrs.is_html("label") && !raw_label.is_empty();
    if is_html {
        let mut html_diag = shape::html::HtmlDiag::new(true);
        match shape::html::parse(&raw_label, shape::html::charset_to_str(g), &mut html_diag) {
            Some(mut parsed) => {
                let env = shape::html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                    // ND_label is not yet assigned at make_label time, so
                    // `\L` keeps its literal
                    subst: shape::html::SubstCtx::node(&g.name, &g.node(id).name),
                };
                let dimen = match &mut parsed {
                    shape::html::Label::Txt(t) => {
                        shape::html::size_html_txt(t, &env);
                        shape::html::finish_txt_box(t)
                    }
                    shape::html::Label::Tbl(t) => {
                        shape::html::size_html_tbl(t, &env);
                        shape::html::finish_tbl_box(
                            t,
                            shape::html::get_pen_color(
                                g.node_attr(id, "pencolor"),
                                g.node_attr(id, "color"),
                            ),
                        )
                    }
                    // a whole-label image has no C production (htmlparse.y)
                    shape::html::Label::Img(_) => (0.0, 0.0),
                };
                label.html = true;
                label.html_label = Some(parsed);
                label.dimen = dimen;
                // labels.c:150-151 / htmltable.c:1936-1938
                label.text = raw_label.clone();
                if matches!(label.html_label, Some(shape::html::Label::Tbl(_))) {
                    label.text = "<TABLE>".to_string();
                }
                if html_diag.raised() {
                    html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
                }
            }
            None => {
                // the rv==3 fatal arm: raw text, html off, zero spans
                label.html = false;
                label.text = raw_label.clone();
                html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
            }
        }
        if html_diag.error {
            diag.record_count_only(DiagLevel::Err);
        }
    } else {
        label = text::make_plain_label(g, id, &font, &raw_label, true, None);
    }
    // utils.c:443-447 — the ND_xlabel record + the NODE_XLABEL bit
    let mut xlabel = None;
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        g.layout.has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
        // the plain arm only; an HTML-like xlabel keeps the raw text (the
        // documented engine-side shape, dotinit's module docs).  `\L` reads
        // the just-made main label (utils.c:441 assigns ND_label first).
        let raw_x = g.node_attr(id, "xlabel").unwrap_or("").to_string();
        let mut xl_diag = shape::html::HtmlDiag::new(false);
        xlabel = Some(text::make_node_xlabel(
            g,
            id,
            &font,
            &raw_x,
            Some(&label.text),
            &mut xl_diag,
        ));
    }
    // shapes.c:2016-2047 — poly_init's usershape arm (the warnings raise
    // inside poly_init in C; the shared port copy carries no diagnostics
    // channel): `custom`'s shapefile, then any shape's nonempty `image`
    if shape_name == "custom" {
        let sfile = g.node_attr(id, "shapefile");
        let probe = shape::probe_usershape(g, sfile);
        for w in &probe.warnings {
            diag.record(DiagLevel::Warn, w.clone());
        }
        if !probe.image {
            diag.record(
                DiagLevel::Warn,
                format!(
                    "No or improper shapefile=\"{}\" for node \"{}\"\n",
                    sfile.unwrap_or("<nil>"),
                    g.node(id).name
                ),
            );
        }
    } else if let Some(img) = g.node_attr(id, "image").filter(|s| !s.is_empty()) {
        let probe = shape::probe_usershape(g, Some(img));
        for w in &probe.warnings {
            diag.record(DiagLevel::Warn, w.clone());
        }
        if !probe.image {
            diag.record(
                DiagLevel::Warn,
                format!("No or improper image=\"{img}\" for node \"{}\"\n", g.node(id).name),
            );
        }
    }
    // utils.c:453 — ND_shape(n)->fns->initfn(n): poly_init on the box
    // template ("box" is a matched name, so the unknown-shape fallback is
    // unreachable)
    let template = match shape::bind_shape(&shape_name) {
        Some(shape::ShapeBind::Matched(_bound, template)) => template,
        // defensive: the engine forces `shape=box` on every node before this
        // runs, so neither the fallback nor any other arm can fire
        _ => shape::bind_box_template(),
    };
    let (info, _space) = shape::poly_init(g, id, &template, &label, width, height);
    Ok(NodeInit {
        xlabel,
        poly_w: info.final_width,
        poly_h: info.final_height,
        poly: vertices_declared.then_some(info),
    })
}
