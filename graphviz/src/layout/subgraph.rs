//! Optional runtime feature: per-subgraph layout engine selection.
//!
//! Enabled only when the caller explicitly opts in at Graphviz instance
//! initialization.  The reference Graphviz 16.1.3 behaviour (a subgraph
//! `layout=` attribute is invalid / ignored) stays byte-identical when the
//! option is off.
use crate::cgraph::model::{
    AttrCat, Bezier, Boxf, ExtractedGraph, Graph, Layout, NodeId, Pt, Spline,
};
use crate::gvc::{Engine, plugin_for};
use crate::layout::{Diagnostics, LayoutCtx, LayoutFailure};
use std::borrow::Cow;

pub(crate) fn layout_with_overrides(
    g: &mut Graph,
    engine: Engine,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let effective = crate::layout::profile::effective_engine(g, engine)?;
    let overrides = collect_overrides(g, engine)?;
    let mut plans: Vec<(Vec<usize>, Engine, ExtractedGraph)> = Vec::with_capacity(overrides.len());
    for (path, sub_engine) in overrides {
        plans.push((path.clone(), sub_engine, g.extract_subgraph(&path)));
    }
    prepare_engine(g, engine, ctx);
    let Some(plugin) = plugin_for(effective) else {
        return Err(LayoutFailure::Unimplemented(effective.name()));
    };
    plugin.layout(g, ctx)?;
    for (path, sub_engine, mut extracted) in plans {
        let mut sub_ctx = LayoutCtx::default();
        layout_with_overrides(&mut extracted.graph, sub_engine, &mut sub_ctx)?;
        append_diagnostics(&mut ctx.diagnostics, &sub_ctx.diagnostics);
        apply_sub_layout(g, &path, &extracted);
    }
    Ok(())
}

fn prepare_engine(g: &mut Graph, engine: Engine, ctx: &mut LayoutCtx) {
    g.layout.charset = crate::common::shape::html::find_charset(g);
    if engine != Engine::Dot {
        g.layout.nop_level = match engine {
            Engine::Nop1 => 1,
            Engine::Nop2 => 2,
            _ => 0,
        };
    }
    ctx.concentrate = crate::common::map_bool(
        g.attr(&[], AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
}

fn append_diagnostics(dst: &mut Diagnostics, src: &Diagnostics) {
    for d in src.iter() {
        if d.text.is_empty() {
            dst.record_count_only(d.level);
        } else {
            dst.record(d.level, d.text.clone());
        }
    }
}

fn collect_overrides(
    g: &Graph,
    root_engine: Engine,
) -> Result<Vec<(Vec<usize>, Engine)>, LayoutFailure> {
    fn walk(
        g: &Graph,
        prefix: &mut Vec<usize>,
        parent: Engine,
        out: &mut Vec<(Vec<usize>, Engine)>,
    ) -> Result<(), LayoutFailure> {
        let n = g.subgraph(prefix).subgraphs.len();
        for i in 0..n {
            prefix.push(i);
            let child = g.subgraph(prefix);
            let declared = child
                .attrs
                .own
                .get("layout")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let effective = if let Some(raw) = declared {
                let Some(e) = Engine::parse(&raw) else {
                    return Err(LayoutFailure::Aborted {
                        message: Cow::Owned(format!(
                            "Layout type: \"{raw}\" not recognized. Use one of:{}\n",
                            crate::gvc::layout_plugin_list()
                        )),
                        anchor: "subgraph layout",
                    });
                };
                if e != parent {
                    out.push((prefix.clone(), e));
                    prefix.pop();
                    continue;
                }
                e
            } else {
                parent
            };
            walk(g, prefix, effective, out)?;
            prefix.pop();
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(g, &mut Vec::new(), root_engine, &mut out)?;
    Ok(out)
}

fn apply_sub_layout(root: &mut Graph, path: &[usize], ex: &ExtractedGraph) {
    let sub = &ex.graph;
    let sub_layout = &sub.layout;
    let members = &ex.node_map;
    let mut member_set = vec![false; root.n_nodes()];
    for &id in members {
        if id < member_set.len() {
            member_set[id] = true;
        }
    }
    let sub_bb = effective_bb(sub_layout, sub.n_nodes());
    let cluster_ix = root.layout.cluster_paths.iter().position(|p| p == path);
    let base_bb = cluster_ix
        .map(|ix| root.layout.clusters[ix].bb)
        .or_else(|| baseline_nodes_region(root, members))
        .unwrap_or(sub_bb);
    let bw = base_bb.1.0 - base_bb.0.0;
    let bh = base_bb.1.1 - base_bb.0.1;
    let sw = sub_bb.1.0 - sub_bb.0.0;
    let sh = sub_bb.1.1 - sub_bb.0.1;
    let mut scale = 1.0;
    if sw > 1e-9 && sh > 1e-9 && bw > 1e-9 && bh > 1e-9 {
        let pad = if cluster_ix.is_some() { 0.82 } else { 0.95 };
        scale = ((bw * pad) / sw).min((bh * pad) / sh).min(1.0);
        if !scale.is_finite() || scale < 0.01 {
            scale = 0.01;
        }
    }
    let fit = Fit {
        sub_c: (
            (sub_bb.0.0 + sub_bb.1.0) * 0.5,
            (sub_bb.0.1 + sub_bb.1.1) * 0.5,
        ),
        base_c: (
            (base_bb.0.0 + base_bb.1.0) * 0.5,
            (base_bb.0.1 + base_bb.1.1) * 0.5,
        ),
        scale,
    };
    ensure_layout_lens(root);
    for (li, &orig) in members.iter().enumerate() {
        let old_c = sub_layout.pos.get(li).copied().flatten();
        let new_c = old_c.map(|p| fit.point(p));
        if let Some(p) = new_c {
            root.layout.pos[orig] = Some(p);
        }
        if let Some(Some(geom)) = sub_layout.node_geom.get(li) {
            let mut ng = *geom;
            let delta = match (old_c, new_c) {
                (Some(o), Some(n)) => (n.0 - o.0, n.1 - o.1),
                _ => {
                    let c = (
                        (geom.bb.0.0 + geom.bb.1.0) * 0.5,
                        (geom.bb.0.1 + geom.bb.1.1) * 0.5,
                    );
                    let nc = fit.point(c);
                    (nc.0 - c.0, nc.1 - c.1)
                }
            };
            ng.bb = shift_box(ng.bb, delta);
            root.layout.node_geom[orig] = Some(ng);
        }
        if let Some(Some(poly)) = sub_layout.polygon.get(li) {
            let mut p = poly.clone();
            let delta = match (old_c, new_c) {
                (Some(o), Some(n)) => (n.0 - o.0, n.1 - o.1),
                _ => (0.0, 0.0),
            };
            for v in &mut p.vertices {
                *v = (v.0 + delta.0, v.1 + delta.1);
            }
            root.layout.polygon[orig] = Some(p);
        }
        if let Some(Some(rects)) = sub_layout.record_rects.get(li) {
            let delta = match (old_c, new_c) {
                (Some(o), Some(n)) => (n.0 - o.0, n.1 - o.1),
                _ => (0.0, 0.0),
            };
            root.layout.record_rects[orig] =
                Some(rects.iter().map(|b| shift_box(*b, delta)).collect());
        }
        if let Some(p) = sub_layout.node_xlabel_pos.get(li).copied().flatten() {
            root.layout.node_xlabel_pos[orig] = Some(fit.point(p));
        }
    }
    for (li, &orig_ei) in ex.edge_map.iter().enumerate() {
        if orig_ei >= root.layout.splines.len() {
            continue;
        }
        if let Some(spl) = sub_layout.splines.get(li).and_then(|s| s.as_ref()) {
            root.layout.splines[orig_ei] = Some(fit.spline(spl));
        }
        copy_pos_row(
            &sub_layout.edge_label_pos,
            li,
            &mut root.layout.edge_label_pos,
            orig_ei,
            &fit,
        );
        copy_set_row(
            &sub_layout.edge_label_set,
            li,
            &mut root.layout.edge_label_set,
            orig_ei,
        );
        copy_pos_row(
            &sub_layout.head_label_pos,
            li,
            &mut root.layout.head_label_pos,
            orig_ei,
            &fit,
        );
        copy_set_row(
            &sub_layout.head_label_set,
            li,
            &mut root.layout.head_label_set,
            orig_ei,
        );
        copy_pos_row(
            &sub_layout.tail_label_pos,
            li,
            &mut root.layout.tail_label_pos,
            orig_ei,
            &fit,
        );
        copy_set_row(
            &sub_layout.tail_label_set,
            li,
            &mut root.layout.tail_label_set,
            orig_ei,
        );
        copy_pos_row(
            &sub_layout.edge_xlabel_pos,
            li,
            &mut root.layout.edge_xlabel_pos,
            orig_ei,
            &fit,
        );
    }
    for (ix, rel_path) in sub_layout.cluster_paths.iter().enumerate() {
        let Some(geom) = sub_layout.clusters.get(ix) else {
            continue;
        };
        let mut full = path.to_vec();
        full.extend(rel_path.iter().copied());
        let mut g = geom.clone();
        g.bb = fit.bx(g.bb);
        if let Some(p) = g.label_pos {
            g.label_pos = Some(fit.point(p));
        }
        if let Some(root_ix) = root.layout.cluster_paths.iter().position(|p| p == &full) {
            root.layout.clusters[root_ix] = g;
        } else {
            root.layout.cluster_paths.push(full);
            root.layout.clusters.push(g);
        }
    }
    if let Some(ix) = cluster_ix {
        let _ = &mut root.layout.clusters[ix];
    }
    root.layout.has_labels |= sub_layout.has_labels;
    repair_external_edges(root, &member_set);
}

fn ensure_layout_lens(g: &mut Graph) {
    let n = g.n_nodes();
    let e = g.edges.len();
    let l = &mut g.layout;
    if l.pos.len() < n {
        l.pos.resize(n, None);
    }
    if l.node_xlabel_pos.len() < n {
        l.node_xlabel_pos.resize(n, None);
    }
    if l.node_geom.len() < n {
        l.node_geom.resize(n, None);
    }
    if l.polygon.len() < n {
        l.polygon.resize(n, None);
    }
    if l.record_rects.len() < n {
        l.record_rects.resize(n, None);
    }
    if l.splines.len() < e {
        l.splines.resize(e, None);
    }
    if l.edge_label_pos.len() < e {
        l.edge_label_pos.resize(e, None);
    }
    if l.head_label_pos.len() < e {
        l.head_label_pos.resize(e, None);
    }
    if l.tail_label_pos.len() < e {
        l.tail_label_pos.resize(e, None);
    }
    if l.edge_label_set.len() < e {
        l.edge_label_set.resize(e, false);
    }
    if l.head_label_set.len() < e {
        l.head_label_set.resize(e, false);
    }
    if l.tail_label_set.len() < e {
        l.tail_label_set.resize(e, false);
    }
    if l.edge_xlabel_pos.len() < e {
        l.edge_xlabel_pos.resize(e, None);
    }
}

fn copy_pos_row(src: &[Option<Pt>], li: usize, dst: &mut [Option<Pt>], oi: usize, fit: &Fit) {
    if oi >= dst.len() {
        return;
    }
    dst[oi] = src.get(li).copied().flatten().map(|p| fit.point(p));
}
fn copy_set_row(src: &[bool], li: usize, dst: &mut [bool], oi: usize) {
    if oi < dst.len() && li < src.len() {
        dst[oi] = src[li];
    }
}

fn baseline_nodes_region(g: &Graph, members: &[NodeId]) -> Option<Boxf> {
    let mut out: Option<Boxf> = None;
    for &id in members {
        if let Some(p) = g.layout.pos.get(id).copied().flatten() {
            let b = node_box(g, id, p);
            out = Some(match out {
                None => b,
                Some(o) => (
                    (o.0.0.min(b.0.0), o.0.1.min(b.0.1)),
                    (o.1.0.max(b.1.0), o.1.1.max(b.1.1)),
                ),
            });
        }
    }
    out
}

fn effective_bb(l: &Layout, n_nodes: usize) -> Boxf {
    let bb = l.bb;
    if bb.1.0.is_finite()
        && bb.1.1.is_finite()
        && bb.0.0.is_finite()
        && bb.0.1.is_finite()
        && (bb.1.0 > bb.0.0 || bb.1.1 > bb.0.1)
    {
        return bb;
    }
    let mut out: Option<Boxf> = None;
    for i in 0..n_nodes {
        if let Some(p) = l.pos.get(i).copied().flatten() {
            let b = ((p.0, p.1), (p.0, p.1));
            out = Some(match out {
                None => b,
                Some(o) => (
                    (o.0.0.min(p.0), o.0.1.min(p.1)),
                    (o.1.0.max(p.0), o.1.1.max(p.1)),
                ),
            });
        }
    }
    out.unwrap_or(((0.0, 0.0), (0.0, 0.0)))
}

fn node_box(g: &Graph, id: NodeId, center: Pt) -> Boxf {
    if let Some(geom) = g.layout.node_geom.get(id).copied().flatten() {
        return geom.bb;
    }
    let w = g
        .node(id)
        .attrs
        .get("width")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.75)
        * 72.0;
    let h = g
        .node(id)
        .attrs
        .get("height")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.5)
        * 72.0;
    (
        (center.0 - w * 0.5, center.1 - h * 0.5),
        (center.0 + w * 0.5, center.1 + h * 0.5),
    )
}

fn repair_external_edges(g: &mut Graph, member_set: &[bool]) {
    for ei in 0..g.edges.len() {
        let t = g.edges[ei].tail;
        let h = g.edges[ei].head;
        let ti = t < member_set.len() && member_set[t];
        let hi = h < member_set.len() && member_set[h];
        if ti == hi {
            continue;
        }
        let Some(tp) = g.layout.pos.get(t).copied().flatten() else {
            continue;
        };
        let Some(hp) = g.layout.pos.get(h).copied().flatten() else {
            continue;
        };
        let tb = node_box(g, t, tp);
        let hb = node_box(g, h, hp);
        let p0 = clip_to_box(tp, hp, tb);
        let p3 = clip_to_box(hp, tp, hb);
        let c1 = (p0.0 + (p3.0 - p0.0) / 3.0, p0.1 + (p3.1 - p0.1) / 3.0);
        let c2 = (
            p0.0 + 2.0 * (p3.0 - p0.0) / 3.0,
            p0.1 + 2.0 * (p3.1 - p0.1) / 3.0,
        );
        let list = vec![p0, c1, c2, p3];
        let bb = points_bb(&list);
        g.layout.splines[ei] = Some(Spline {
            list: vec![Bezier {
                list,
                sflag: 0,
                eflag: 0,
                sp: p0,
                ep: p3,
            }],
            bb,
        });
        if let Some(Some(pos)) = g.layout.edge_label_pos.get_mut(ei) {
            *pos = ((p0.0 + p3.0) * 0.5, (p0.1 + p3.1) * 0.5);
        }
    }
}

fn clip_to_box(center: Pt, toward: Pt, bb: Boxf) -> Pt {
    let dx = toward.0 - center.0;
    let dy = toward.1 - center.1;
    if dx.abs() < 1e-12 && dy.abs() < 1e-12 {
        return center;
    }
    let hx = (bb.1.0 - bb.0.0) * 0.5;
    let hy = (bb.1.1 - bb.0.1) * 0.5;
    let tx = if dx.abs() > 1e-12 {
        hx / dx.abs()
    } else {
        f64::INFINITY
    };
    let ty = if dy.abs() > 1e-12 {
        hy / dy.abs()
    } else {
        f64::INFINITY
    };
    let t = tx.min(ty);
    if !t.is_finite() {
        center
    } else {
        (center.0 + dx * t, center.1 + dy * t)
    }
}

fn shift_box(b: Boxf, d: Pt) -> Boxf {
    ((b.0.0 + d.0, b.0.1 + d.1), (b.1.0 + d.0, b.1.1 + d.1))
}

fn points_bb(pts: &[Pt]) -> Boxf {
    let mut ll = (f64::INFINITY, f64::INFINITY);
    let mut ur = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(x, y) in pts {
        if x < ll.0 {
            ll.0 = x;
        }
        if y < ll.1 {
            ll.1 = y;
        }
        if x > ur.0 {
            ur.0 = x;
        }
        if y > ur.1 {
            ur.1 = y;
        }
    }
    if !ll.0.is_finite() {
        ((0.0, 0.0), (0.0, 0.0))
    } else {
        (ll, ur)
    }
}

#[derive(Clone, Copy)]
struct Fit {
    sub_c: Pt,
    base_c: Pt,
    scale: f64,
}
impl Fit {
    fn point(&self, p: Pt) -> Pt {
        (
            self.base_c.0 + (p.0 - self.sub_c.0) * self.scale,
            self.base_c.1 + (p.1 - self.sub_c.1) * self.scale,
        )
    }
    fn bx(&self, b: Boxf) -> Boxf {
        let a = self.point(b.0);
        let c = self.point(b.1);
        ((a.0.min(c.0), a.1.min(c.1)), (a.0.max(c.0), a.1.max(c.1)))
    }
    fn spline(&self, s: &Spline) -> Spline {
        let list = s
            .list
            .iter()
            .map(|b| {
                let mut nb = b.clone();
                nb.list = b.list.iter().map(|&p| self.point(p)).collect();
                if nb.sflag != 0 {
                    nb.sp = self.point(nb.sp);
                }
                if nb.eflag != 0 {
                    nb.ep = self.point(nb.ep);
                }
                nb
            })
            .collect();
        let mut out = Spline { list, bb: s.bb };
        if s.bb != ((0.0, 0.0), (0.0, 0.0)) {
            out.bb = self.bx(s.bb);
        }
        out
    }
}
