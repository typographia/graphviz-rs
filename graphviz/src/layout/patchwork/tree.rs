//! `lib/patchwork/patchwork.c` (282 lines) — the tree build, the level
use super::tree_map::{Rectangle, tree_map};
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::glibc_qsort::glibc_qsort;
use crate::common::shape::{self, text};
use crate::layout::{DiagLevel, Diagnostics, LayoutFailure};
use crate::render::fmt::fmt_f;
const DFLT_SZ: f64 = 1.0;
const SCALE: f64 = 1000.0;
fn is_exactly_zero(v: f64) -> bool {
    v.to_bits() == 0.0f64.to_bits()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Node,
    Graph,
}
pub(crate) struct TreeNode {
    pub kind: Kind,
    pub area: f64,
    pub child_area: f64,
    pub r: Rectangle,
    pub children: Vec<usize>,
    pub payload: usize,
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
pub(crate) struct NodeInit {
    pub xlabel: Option<text::TextLabel>,
    pub poly_w: f64,
    pub poly_h: f64,
    pub poly: Option<shape::PolyInfo>,
}
pub(crate) fn late_double_graph(
    g: &Graph,
    path: &[usize],
    name: &str,
    declared: bool,
    dflt: f64,
    min: f64,
) -> f64 {
    if !declared {
        return dflt;
    }
    match g.attr(path, AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _used)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
fn get_area(declared: bool, value: Option<&str>) -> f64 {
    let area = match value {
        _ if !declared => DFLT_SZ,
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _used)) if v < 0.0 => 0.0,
            Some((v, _)) => v,
            None => DFLT_SZ,
        },
        _ => DFLT_SZ,
    };
    let area = if is_exactly_zero(area) { DFLT_SZ } else { area };
    area * SCALE
}
fn get_node_area(g: &Graph, id: NodeId) -> (bool, Option<&str>) {
    let declared = g.attr_def(&[], AttrCat::Node, "area").is_some();
    (declared, g.node_attr(id, "area"))
}
fn full_area(g: &Graph, path: &[usize], inset_declared: bool, child_area: f64) -> f64 {
    let m = late_double_graph(g, path, "inset", inset_declared, 0.0, 0.0);
    let wid = 2.0 * m + child_area.sqrt();
    wid * wid
}
fn mk_tree_node(arena: &mut Vec<TreeNode>, id: NodeId, area: f64) -> usize {
    let ix = arena.len();
    let mut p = TreeNode::new(Kind::Node, id);
    p.area = area;
    arena.push(p);
    ix
}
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
    for (id, _node) in g.iter_local_nodes(&path) {
        if sparent[id].is_some() {
            continue;
        }
        let av = get_node_area(g, id);
        let cp = mk_tree_node(arena, id, get_area(av.0, av.1));
        arena[ix].children.push(cp);
        arena[ix].n_children += 1;
        child_area += arena[cp].area;
        sparent[id] = Some(gi);
    }
    if arena[ix].n_children > 0 {
        arena[ix].child_area = child_area;
        arena[ix].area = full_area(g, &path, inset_declared, child_area);
    } else {
        let gp_value = g.attr(&path, AttrCat::Graph, "area");
        arena[ix].area = get_area(area_graph_declared, gp_value);
    }
    ix
}
fn nodecmp(arena: &[TreeNode]) -> impl Fn(&usize, &usize) -> i32 + '_ {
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
pub(crate) fn layout_tree(arena: &mut Vec<TreeNode>) -> Result<(), LayoutFailure> {
    layout_tree_rec(arena, 0)
}
fn layout_tree_rec(arena: &mut Vec<TreeNode>, ti: usize) -> Result<(), LayoutFailure> {
    if arena[ti].n_children == 0 {
        return Ok(());
    }
    let nc = arena[ti].n_children;
    let mut order: Vec<usize> = arena[ti].children.clone();
    debug_assert_eq!(order.len(), nc);
    let cmp = nodecmp(arena);
    glibc_qsort(&mut order, cmp);
    let areas_sorted: Vec<f64> = order.iter().map_collect(|&ix| arena[ix].area);
    let h = arena[ti].r.size[1];
    let w = arena[ti].r.size[0];
    let delta = h - w;
    let disc = (delta * delta + 4.0 * arena[ti].child_area).sqrt();
    let m = (h + w - disc) / 2.0;
    let crec = Rectangle {
        x: [arena[ti].r.x[0], arena[ti].r.x[1]],
        size: [w - m, h - m],
    };
    let recs = tree_map(nc, &areas_sorted, crec).unwrap_or_else(|| panic!("patchwork.c:177-178 dereferences tree_map's NULL (tree_map.c:110-111 overflow, sorted child area sum exceeds the crec): C segfaults here, the port aborts"));
    for (i, &ix) in order.iter().enumerate() {
        arena[ix].r = recs[i];
    }
    let children = arena[ti].children.clone();
    for &cp in &children {
        if arena[cp].kind == Kind::Graph {
            layout_tree_rec(arena, cp)?;
        }
    }
    Ok(())
}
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
            for &cp in &arena[ti].children {
                walk_tree(
                    g,
                    arena,
                    cp,
                    graphs,
                    bbs,
                    geo,
                    inits,
                    diag,
                    vertices_declared,
                )?;
            }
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
            geo[id].coord = (arena[ti].r.x[0], arena[ti].r.x[1]);
            let width_in = arena[ti].r.size[0] / 72.0;
            let height_in = arena[ti].r.size[1] / 72.0;
            let w = width_in * 72.0;
            geo[id].lw = w / 2.0;
            geo[id].rw = w / 2.0;
            geo[id].ht = height_in * 72.0;
            let init = finish_node(g, id, geo[id].ht, diag, vertices_declared)?;
            inits[id] = Some(init);
        }
    }
    Ok(())
}
fn finish_node(
    g: &mut Graph,
    id: NodeId,
    nd_ht: f64,
    diag: &mut Diagnostics,
    vertices_declared: bool,
) -> Result<NodeInit, LayoutFailure> {
    if g.attr_def(&[], AttrCat::Node, "fontsize").is_some() {
        let effective = g
            .node_attr(id, "fontsize")
            .map(str::to_string)
            .unwrap_or_default();
        if effective.is_empty() {
            let buf = fmt_f(nd_ht * 0.7, 3);
            g.set_node_attr(id, "fontsize", &buf);
        }
    }
    common_init_node_state(g, id, diag, vertices_declared)
}
fn common_init_node_state(
    g: &mut Graph,
    id: NodeId,
    diag: &mut Diagnostics,
    vertices_declared: bool,
) -> Result<NodeInit, LayoutFailure> {
    let width = text::late_double_node(
        g,
        id,
        "width",
        shape::DEFAULT_NODE_WIDTH,
        shape::MIN_NODE_WIDTH,
    );
    let height = text::late_double_node(
        g,
        id,
        "height",
        shape::DEFAULT_NODE_HEIGHT,
        shape::MIN_NODE_HEIGHT,
    );
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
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
                    subst: shape::html::SubstCtx::node(&g.name, &g.node(id).name),
                    graph: g,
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
                    shape::html::Label::Img(img) => shape::html::size_image_cell(img, &env),
                };
                label.html = true;
                label.html_label = Some(parsed);
                label.dimen = dimen;
                label.text.clone_from(&raw_label);
                if matches!(label.html_label, Some(shape::html::Label::Tbl(_))) {
                    label.text = "<TABLE>".to_string();
                }
                if html_diag.raised() {
                    html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
                }
            }
            None => {
                label.html = false;
                label.text.clone_from(&raw_label);
                html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
            }
        }
        if html_diag.error {
            diag.record_count_only(DiagLevel::Err);
        }
    } else {
        label = text::make_plain_label(g, id, &font, &raw_label, true, None);
    }
    let mut xlabel = None;
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        g.layout.has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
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
                format!(
                    "No or improper image=\"{img}\" for node \"{}\"\n",
                    g.node(id).name
                ),
            );
        }
    }
    let template = match shape::bind_shape(&shape_name) {
        Some(shape::ShapeBind::Matched(_bound, template)) => template,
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
use crate::common::iter::IteratorExt as _;
