//! The circo layout engine (M2 W6) — `lib/circogen` behind the P25
pub(crate) mod blockpath;
pub(crate) mod blocktree;
pub(crate) mod circpos;
pub(crate) mod pack;
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::strconv;
use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
use crate::layout::neato::postproc::{self as neato_post};
use crate::layout::twopi::init::{self as neato_init, Tables};
use crate::layout::twopi::{attach_rows, build_post_state, root_graph_label};
use crate::layout::{LayoutCtx, LayoutFailure};
const MINDIST: f64 = 1.0;
pub(crate) struct DNode {
    pub orig: NodeId,
    pub pos: (f64, f64),
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub flags: u8,
    pub val: i32,
    pub low_val: i32,
    pub parent: Option<u32>,
    pub tparent: Option<u32>,
    pub leaf_one: Option<u32>,
    pub leaf_two: Option<u32>,
    pub dist_one: i32,
    pub dist_two: i32,
    pub position: i32,
    pub psi: f64,
    pub block: Option<u32>,
}
impl DNode {
    pub(crate) fn new(orig: NodeId, lw: f64, rw: f64, ht: f64) -> Self {
        DNode {
            orig,
            pos: (0.0, 0.0),
            lw,
            rw,
            ht,
            flags: 0,
            val: 0,
            low_val: 0,
            parent: None,
            tparent: None,
            leaf_one: None,
            leaf_two: None,
            dist_one: 0,
            dist_two: 0,
            position: 0,
            psi: 0.0,
            block: None,
        }
    }
}
pub(crate) const VISITED_F: u8 = 1 << 0;
#[allow(
    dead_code,
    reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
)]
pub(crate) const ONSTACK_F: u8 = 1 << 2;
pub(crate) const PARENT_F: u8 = 1 << 3;
pub(crate) const PATH_F: u8 = 1 << 4;
pub(crate) const NEIGHBOR_F: u8 = 1 << 5;
pub(crate) struct DEdge {
    pub tail: u32,
    pub head: u32,
    pub order: i32,
}
pub(crate) struct Derived {
    pub nodes: Vec<DNode>,
    pub edges: Vec<DEdge>,
}
fn dedge_find_or_create(
    dg: &mut Derived,
    pair: &mut crate::common::fxhash::FxHashMap<(u32, u32), u32>,
    t: u32,
    h: u32,
) -> u32 {
    if let Some(&e) = pair.get(&(t, h)) {
        return e;
    }
    if let Some(&e) = pair.get(&(h, t)) {
        return e;
    }
    let e = dg.edges.len() as u32;
    dg.edges.push(DEdge {
        tail: t,
        head: h,
        order: 0,
    });
    pair.insert((t, h), e);
    e
}
pub(crate) struct DComponent {
    pub members: Vec<u32>,
    pub edges: Vec<u32>,
}
pub(crate) struct CompView {
    pub members: Vec<u32>,
    pub out: Vec<Vec<(u32, u32)>>,
    pub inn: Vec<Vec<(u32, u32)>>,
}
impl CompView {
    pub(crate) fn new(members: Vec<u32>, dg: &Derived, comp_edges: &[u32]) -> Self {
        let n = dg.nodes.len();
        let mut out: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
        let mut inn: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
        for &e in comp_edges {
            let de = &dg.edges[e as usize];
            out[de.tail as usize].push((e, de.head));
            inn[de.head as usize].push((e, de.tail));
        }
        for l in out.iter_mut() {
            crate::common::sort::sort_by_key(&mut *l, &mut |&(e, other)| (other, e));
        }
        for l in inn.iter_mut() {
            crate::common::sort::sort_by_key(&mut *l, &mut |&(e, other)| (other, e));
        }
        CompView { members, out, inn }
    }
    pub(crate) fn out_of(&self, n: u32) -> &[(u32, u32)] {
        &self.out[n as usize]
    }
    pub(crate) fn fst_edge(&self, n: u32) -> Vec<(u32, u32)> {
        self.out[n as usize]
            .iter()
            .copied()
            .chain(self.inn[n as usize].iter().copied())
            .collect_vec()
    }
}
pub fn circo_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    ctx.concentrate =
        crate::common::map_bool(g.attr(&[], AttrCat::Graph, "concentrate").unwrap_or(""));
    let (root_label, mut label_sink) = root_graph_label(g);
    for (level, text) in label_sink.drain(..) {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
    if g.iter_nodes().next().is_none() {
        g.layout.has_labels |= root_label.has_labels_bit;
        if let Some(l) = &root_label.label {
            g.layout.root_label_pos = Some(l.pos);
            g.layout.root_label_dimen = Some(l.dimen);
        }
        return Ok(());
    }
    let edge_type =
        crate::layout::neato::state::set_edge_type(g, crate::common::spline::EDGETYPE_LINE);
    g.layout.ndim = 2;
    let mut diag = std::mem::take(&mut ctx.diagnostics);
    let (mut rows, port_warnings) = neato_init::twopi_init_node_edge(g, &mut diag)?;
    for text in port_warnings {
        crate::common::warn_stderr(&format!("{text}\n"));
    }
    let n_nodes = g.iter_nodes().count();
    let mut pos: Vec<(f64, f64)> = vec![(0.0, 0.0); n_nodes];
    circo_layout_components(g, &rows, &mut pos, &mut diag)?;
    let mut diag_sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let splines = crate::layout::twopi::splines::spline_edges_pos(
        g,
        &mut rows,
        &mut pos,
        edge_type,
        &mut diag_sink,
    )?;
    for (level, text) in diag_sink.drain(..) {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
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
fn circo_layout_components(
    g: &Graph,
    rows: &Tables,
    pos: &mut [(f64, f64)],
    diag: &mut crate::layout::Diagnostics,
) -> Result<(), LayoutFailure> {
    let (mut dg, comps) = circomps(g, rows);
    let ncc = comps.len();
    let views: Vec<CompView> = comps
        .iter()
        .map_collect(|c| CompView::new(c.members.clone(), &dg, &c.edges));
    let mut block_count: i32 = 0;
    if ncc == 1 {
        let view = &views[0];
        circular_layout(g, rows, &mut dg, view, &mut block_count, pos)?;
        for &dn in &view.members {
            pos[dg.nodes[dn as usize].orig] = dg.nodes[dn as usize].pos;
        }
        adjust_originals(g, rows, pos, diag)?;
    } else {
        for view in &views {
            circular_layout(g, rows, &mut dg, view, &mut block_count, pos)?;
            adjust_derived(g, &mut dg, view, diag)?;
        }
        pack::pack_subgraphs_circo(g, &mut dg, &views)?;
        for view in &views {
            for &dn in &view.members {
                pos[dg.nodes[dn as usize].orig] = dg.nodes[dn as usize].pos;
            }
        }
    }
    Ok(())
}
fn circomps(g: &Graph, rows: &Tables) -> (Derived, Vec<DComponent>) {
    let n = g.iter_nodes().count();
    let mut dn_of: Vec<u32> = vec![0; n];
    let mut by_name: crate::common::fxhash::FxHashMap<&str, u32> =
        crate::common::fxhash::FxHashMap::default();
    let mut nodes: Vec<DNode> = Vec::new();
    for (v, node) in g.iter_nodes() {
        let (lw, rw, ht) = (rows.nodes[v].lw, rows.nodes[v].rw, rows.nodes[v].ht);
        let name = node.name.as_str();
        if let Some(&d) = by_name.get(name) {
            dn_of[v] = d;
            nodes[d as usize] = DNode::new(v, lw, rw, ht);
        } else {
            let d = nodes.len() as u32;
            by_name.insert(name, d);
            dn_of[v] = d;
            nodes.push(DNode::new(v, lw, rw, ht));
        }
    }
    let mut dg = Derived {
        nodes,
        edges: Vec::new(),
    };
    let mut by_tail: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, e) in g.edges.iter().enumerate() {
        by_tail[e.tail].push(i);
    }
    for list in by_tail.iter_mut() {
        crate::common::sort::sort_by_key(&mut *list, &mut |&i| (g.edges[i].head, i));
    }
    let mut pair: crate::common::fxhash::FxHashMap<(u32, u32), u32> =
        crate::common::fxhash::FxHashMap::default();
    for list in &by_tail {
        for &i in list {
            let e = &g.edges[i];
            let (dt, dh) = (dn_of[e.tail], dn_of[e.head]);
            if dt != dh {
                dedge_find_or_create(&mut dg, &mut pair, dt, dh);
            }
        }
    }
    let mut comps = derived_ccomps(&dg);
    for comp in comps.iter_mut() {
        let mut seen = vec![false; dg.edges.len()];
        let mut edges = Vec::new();
        for &d in &comp.members {
            let p = dg.nodes[d as usize].orig;
            for &i in &by_tail[p] {
                let dh = dn_of[g.edges[i].head];
                if d == dh {
                    continue;
                }
                let e = *pair
                    .get(&(d, dh))
                    .or_else(|| pair.get(&(dh, d)))
                    .expect("pass 2 created every derived edge");
                if !seen[e as usize] {
                    seen[e as usize] = true;
                    edges.push(e);
                }
            }
        }
        crate::common::sort::sort(&mut edges);
        comp.edges = edges;
    }
    (dg, comps)
}
fn derived_ccomps(dg: &Derived) -> Vec<DComponent> {
    let n = dg.nodes.len();
    let mut out: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut inn: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (i, e) in dg.edges.iter().enumerate() {
        out[e.tail as usize].push(i as u32);
        inn[e.head as usize].push(i as u32);
    }
    for l in out.iter_mut() {
        crate::common::sort::sort_by_key(&mut *l, &mut |&e| (dg.edges[e as usize].head, e));
    }
    for l in inn.iter_mut() {
        crate::common::sort::sort_by_key(&mut *l, &mut |&e| (dg.edges[e as usize].tail, e));
    }
    let mut marked = vec![false; n];
    let mut comps: Vec<DComponent> = Vec::new();
    for start in 0..n as u32 {
        if marked[start as usize] {
            continue;
        }
        let mut stack = vec![start];
        marked[start as usize] = true;
        let mut members: Vec<u32> = Vec::new();
        while let Some(v) = stack.pop() {
            members.push(v);
            let outs = out[v as usize].iter().map(|&e| dg.edges[e as usize].head);
            let ins = inn[v as usize].iter().map(|&e| dg.edges[e as usize].tail);
            for other in outs.chain(ins) {
                if !marked[other as usize] {
                    marked[other as usize] = true;
                    stack.push(other);
                }
            }
        }
        crate::common::sort::sort(&mut members);
        let set: crate::common::fxhash::FxHashSet<u32> = members.iter().copied().collect();
        let edges = (0..dg.edges.len() as u32).filter_collect(|&e| {
            let de = &dg.edges[e as usize];
            set.contains(&de.tail) && set.contains(&de.head)
        });
        comps.push(DComponent { members, edges });
    }
    comps
}
fn circular_layout(
    g: &Graph,
    rows: &Tables,
    dg: &mut Derived,
    view: &CompView,
    block_count: &mut i32,
    _pos: &mut [(f64, f64)],
) -> Result<(), LayoutFailure> {
    if view.members.len() == 1 {
        dg.nodes[view.members[0] as usize].pos = (0.0, 0.0);
        return Ok(());
    }
    let mut state = blocktree::CircState {
        order_count: 0,
        block_count: *block_count,
        graph_copy_count: 0,
        spanning_tree_count: 0,
        min_dist: 0.0,
    };
    let _first = view.members[0] as usize;
    let mindist_declared = g.attr_def(&[], AttrCat::Graph, "mindist").is_some();
    let n_root_declared = g.attr_def(&[], AttrCat::Node, "root").is_some();
    let rootname = g.attr(&[], AttrCat::Graph, "root").map(str::to_string);
    state.order_count = 1;
    state.min_dist = late_double_graph(g, mindist_declared, "mindist", MINDIST, 0.0);
    let oneblock = crate::common::map_bool(g.attr(&[], AttrCat::Graph, "oneblock").unwrap_or(""));
    let (mut blocks, root_ix) = if oneblock {
        let b = blocktree::create_one_block(g, dg, view);
        state.block_count += 1;
        (vec![b], 0u32)
    } else {
        let (blocks, root_ix) = blocktree::create_blocktree(
            g,
            dg,
            view,
            &mut state,
            n_root_declared,
            rootname.as_deref(),
        );
        (blocks, root_ix)
    };
    circpos::circ_pos(dg, view, &mut blocks, root_ix, &mut state, rows)?;
    *block_count = state.block_count;
    Ok(())
}
fn late_double_graph(g: &Graph, declared: bool, name: &str, dflt: f64, min: f64) -> f64 {
    if !declared {
        return dflt;
    }
    match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
fn adjust_derived(
    g: &Graph,
    dg: &mut Derived,
    view: &CompView,
    diag: &mut crate::layout::Diagnostics,
) -> Result<(), LayoutFailure> {
    if view.members.len() < 2 {
        return Ok(());
    }
    let read = |name: &str| g.proto_graph_attr(name).map(str::to_string);
    let overlap = read("overlap");
    let mut sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let am = adjust::get_adjust_mode(overlap.as_deref(), &mut sink);
    for (level, text) in sink.drain(..) {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    if matches!(am.mode, adjust::AdjustMode::Vor | adjust::AdjustMode::Scale) {
        diag.flush_stderr();
        panic!(
            "circularinit.c:213 adjustNodes(sg) -> makeInfo -> makeAddPoly: the derived \
             image has no ND_shape (poly.c:189); reference exits SIGSEGV, rc 139"
        );
    }
    let mut nodes: Vec<adjust::AdjustNode> = Vec::with_capacity(view.members.len());
    let mut positions: Vec<(f64, f64)> = Vec::with_capacity(view.members.len());
    for &dn in &view.members {
        let d = &dg.nodes[dn as usize];
        nodes.push(adjust::AdjustNode {
            pos: d.pos,
            width_in: 0.0,
            height_in: 0.0,
            shape: crate::layout::neato::poly::NodeShape::Round {
                width_in: 0.0,
                height_in: 0.0,
                samplepoints: None,
                regular: false,
            },
            is_cluster: false,
            is_lnode: false,
        });
        positions.push(d.pos);
    }
    let mut first_out_edge = None;
    'outer: for (i, &dn) in view.members.iter().enumerate() {
        for &(_, head) in view.out_of(dn) {
            if let Some(j) = view.members.iter().position(|&m| m == head) {
                first_out_edge = Some((i, j));
                break 'outer;
            }
        }
    }
    let (normalize, scale, sep, esep, voro) = (
        read("normalize"),
        read("scale"),
        read("sep"),
        read("esep"),
        read("voro_margin"),
    );
    let has_edge = |a: usize, b: usize| {
        let (na, nb) = (view.members[a], view.members[b]);
        view.out_of(na).iter().any(|&(_, h)| h == nb)
            || view.out_of(nb).iter().any(|&(_, h)| h == na)
    };
    let mut prism_edges: Vec<(usize, usize, f64)> = Vec::new();
    if view.members.len() >= 2 {
        let row_of: crate::common::fxhash::FxHashMap<u32, usize> = view
            .members
            .iter()
            .enumerate()
            .map(|(i, &m)| (m, i))
            .collect();
        for (row, &dn) in view.members.iter().enumerate() {
            for &(_, head) in view.out_of(dn) {
                if let Some(&hr) = row_of.get(&head) {
                    prism_edges.push((row, hr, 1.0));
                }
            }
        }
    }
    let overlap_shrink = adjust::map_bool(
        g.attr(&[], AttrCat::Graph, "overlap_shrink").unwrap_or(""),
        true,
    );
    let attr = adjust::AdjustAttrs {
        normalize: normalize.as_deref(),
        scale: scale.as_deref(),
        sep: sep.as_deref(),
        esep: esep.as_deref(),
        voro_margin: voro.as_deref(),
        first_out_edge,
        has_edge: Some(&has_edge),
        prism: Some(adjust::PrismInput {
            edges: &prism_edges,
            overlap_shrink,
        }),
    };
    let mut sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let mut rng = crate::common::rng::GlibcRand::default();
    adjust::remove_overlap_with_rng(&nodes, &mut positions, &am, &attr, &mut rng, &mut sink)?;
    for (level, text) in sink {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    for (i, &dn) in view.members.iter().enumerate() {
        dg.nodes[dn as usize].pos = positions[i];
    }
    Ok(())
}
fn adjust_originals(
    g: &Graph,
    rows: &Tables,
    pos: &mut [(f64, f64)],
    diag: &mut crate::layout::Diagnostics,
) -> Result<(), LayoutFailure> {
    let read = |name: &str| g.attr(&[], AttrCat::Graph, name).map(str::to_string);
    let overlap = read("overlap");
    let n = g.iter_nodes().count();
    let mut nodes: Vec<AdjustNode> = Vec::with_capacity(n);
    for id in 0..n {
        let row = &rows.nodes[id];
        nodes.push(AdjustNode {
            pos: pos[id],
            width_in: row.width_in,
            height_in: row.height_in,
            shape: node_shape_of(g, id, row),
            is_cluster: false,
            is_lnode: false,
        });
    }
    let first_out_edge = crate::layout::twopi::per_tail_edge_walk(g)
        .first()
        .map(|&i| {
            let e = &g.edges[i];
            (e.tail, e.head)
        });
    let normalize = read("normalize");
    let scale = read("scale");
    let sep = read("sep");
    let esep = read("esep");
    let voro_margin = read("voro_margin");
    let mut prism_edges: Vec<(usize, usize, f64)> = Vec::new();
    if nodes.len() >= 2 {
        let mut by_tail: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, e) in g.edges.iter().enumerate() {
            if e.tail < n {
                by_tail[e.tail].push(i);
            }
        }
        for list in by_tail.iter_mut() {
            crate::common::sort::sort_by_key(&mut *list, &mut |&i| (g.edges[i].head, i));
        }
        for (row, list) in by_tail.iter().enumerate() {
            for &i in list {
                let head = g.edges[i].head;
                if head < n {
                    prism_edges.push((row, head, adjust::prism_edge_weight(g, i)));
                }
            }
        }
    }
    let overlap_shrink = adjust::map_bool(
        g.attr(&[], AttrCat::Graph, "overlap_shrink").unwrap_or(""),
        true,
    );
    let attr = AdjustAttrs {
        normalize: normalize.as_deref(),
        scale: scale.as_deref(),
        sep: sep.as_deref(),
        esep: esep.as_deref(),
        voro_margin: voro_margin.as_deref(),
        first_out_edge,
        has_edge: Some(&|a: usize, b: usize| {
            g.find_edge(&[], a, b, None).is_some()
                || (matches!(g.kind, crate::cgraph::model::GraphKind::Graph)
                    && g.find_edge(&[], b, a, None).is_some())
        }),
        prism: Some(adjust::PrismInput {
            edges: &prism_edges,
            overlap_shrink,
        }),
    };
    let mut sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let mut positions: Vec<(f64, f64)> = pos.to_vec();
    let mut rng = crate::common::rng::GlibcRand::default();
    let am = adjust::get_adjust_mode_scaled(g, overlap.as_deref(), &mut sink);
    let moved =
        adjust::remove_overlap_with_rng(&nodes, &mut positions, &am, &attr, &mut rng, &mut sink)?;
    let _ = moved;
    for (level, text) in sink {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    pos.copy_from_slice(&positions);
    Ok(())
}
fn node_shape_of(
    g: &Graph,
    id: NodeId,
    row: &neato_init::NodeRow,
) -> crate::layout::neato::poly::NodeShape {
    crate::layout::twopi::node_shape_of(g, id, row)
}
use crate::common::iter::IteratorExt as _;
