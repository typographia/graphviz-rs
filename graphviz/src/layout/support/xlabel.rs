//! Shared exterior-label collection and writeback driver (T-063).
//!
//! Dot and the neato family keep different working rows (`DotState` vs
//! `PostState`), but `postproc.c`'s xlabel pass over those rows is the same.
//! The host adapters below expose the rows as reads/writes; placement itself
//! stays in [`crate::common::postproc`].
use crate::cgraph::model::has_labels;
use crate::common::postproc;
use crate::common::xlabel::{Obj, XLabel};

type Pt = (f64, f64);

#[derive(Clone)]
pub(crate) struct LabelView {
    pub pos: Pt,
    pub dimen: Pt,
    pub set: bool,
    pub text: String,
}

pub(crate) trait XLabelHost {
    fn node_count(&self) -> usize;
    fn node_live(&self, _node: usize) -> bool {
        true
    }
    fn node_size_pts(&self, node: usize) -> Pt;
    fn node_coord(&self, node: usize) -> Pt;
    fn node_xlabel(&self, node: usize) -> Option<LabelView>;
    fn out_edges(&self, node: usize) -> Vec<usize>;
    fn have_edge(&self, edge: usize) -> bool;
    fn edge_midpoint(&self, edge: usize) -> Pt;
    fn edge_tailpoint(&self, edge: usize) -> Pt;
    fn edge_headpoint(&self, edge: usize) -> Pt;
    fn edge_label(&self, edge: usize, kind: u8) -> Option<LabelView>;
    fn label_bits(&self) -> u8;
    fn edge_labels_done(&self) -> bool;
    fn cluster_label_count(&self) -> usize;
    fn cluster_objects(&self) -> Vec<LabelView>;
    fn flip(&self) -> bool;
    fn force_labels(&self) -> bool;
    fn warn(&mut self, text: String);
    fn place_label(&mut self, kind: u8, idx: usize, center: Pt, xl_sz: Pt);
}

pub(crate) fn place_all_xlabels<H: XLabelHost>(host: &mut H) -> Result<(), String> {
    let has = host.label_bits();
    if has & has_labels::NODE_XLABEL == 0
        && has & has_labels::EDGE_XLABEL == 0
        && has & has_labels::TAIL_LABEL == 0
        && has & has_labels::HEAD_LABEL == 0
        && (has & has_labels::EDGE_LABEL == 0 || host.edge_labels_done())
    {
        return Ok(());
    }
    let mut n_nlbls = 0usize;
    let mut n_elbls = 0usize;
    let mut n_set_lbls = 0usize;
    let mut n_clbls = 0usize;
    let node_count = host.node_count();
    for id in 0..node_count {
        if !host.node_live(id) {
            continue;
        }
        if let Some(l) = host.node_xlabel(id) {
            if l.set {
                n_set_lbls += 1;
            } else {
                n_nlbls += 1;
            }
        }
        for e in host.out_edges(id) {
            for kind in [3u8, 2, 1, 0] {
                if let Some(l) = host.edge_label(e, kind) {
                    if l.set {
                        n_set_lbls += 1;
                    } else if host.have_edge(e) {
                        n_elbls += 1;
                    }
                }
            }
        }
    }
    if has & has_labels::GRAPH_LABEL != 0 {
        n_clbls = host.cluster_label_count();
    }
    let n_lbls = n_nlbls + n_elbls;
    if n_lbls == 0 {
        return Ok(());
    }
    let flip = host.flip();
    let mut objs: Vec<Obj> = Vec::with_capacity(node_count + n_set_lbls + n_clbls + n_elbls);
    let mut lbls: Vec<XLabel> = Vec::new();
    let mut placer_bb: (Pt, Pt) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    let mut slot_owner: Vec<(u8, usize)> = Vec::new();
    for id in 0..node_count {
        if !host.node_live(id) {
            continue;
        }
        let sz = host.node_size_pts(id);
        let coord = host.node_coord(id);
        let pos = (coord.0 - sz.0 / 2.0, coord.1 - sz.1 / 2.0);
        objs.push(Obj { pos, sz, lbl: None });
        postproc::adjust_bb(&mut placer_bb, objs.last().expect("pushed"));
        if let Some(l) = host.node_xlabel(id) {
            if l.set {
                objs.push(Obj {
                    pos: (0.0, 0.0),
                    sz: (0.0, 0.0),
                    lbl: None,
                });
                let o = objs.last_mut().expect("pushed");
                placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
            } else {
                postproc::add_x_label(l.dimen, &mut objs, &mut lbls, false, (0.0, 0.0), flip);
                slot_owner.push((4, id));
            }
        }
        for e in host.out_edges(id) {
            if let Some(l) = host.edge_label(e, 0) {
                if l.set {
                    objs.push(Obj {
                        pos: (0.0, 0.0),
                        sz: (0.0, 0.0),
                        lbl: None,
                    });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if host.have_edge(e) {
                    let seed = host.edge_midpoint(e);
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((0, e));
                } else {
                    host.warn(format!("no position for edge with label {}\n", l.text));
                    continue;
                }
            }
            if let Some(l) = host.edge_label(e, 1) {
                if l.set {
                    objs.push(Obj {
                        pos: (0.0, 0.0),
                        sz: (0.0, 0.0),
                        lbl: None,
                    });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if host.have_edge(e) {
                    let seed = host.edge_tailpoint(e);
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((1, e));
                } else {
                    host.warn(format!("no position for edge with tail label {}\n", l.text));
                    continue;
                }
            }
            if let Some(l) = host.edge_label(e, 2) {
                if l.set {
                    objs.push(Obj {
                        pos: (0.0, 0.0),
                        sz: (0.0, 0.0),
                        lbl: None,
                    });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if host.have_edge(e) {
                    let seed = host.edge_headpoint(e);
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((2, e));
                } else {
                    host.warn(format!("no position for edge with head label {}\n", l.text));
                    continue;
                }
            }
            if let Some(l) = host.edge_label(e, 3) {
                if l.set {
                    objs.push(Obj {
                        pos: (0.0, 0.0),
                        sz: (0.0, 0.0),
                        lbl: None,
                    });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if host.have_edge(e) {
                    let seed = host.edge_midpoint(e);
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((3, e));
                } else {
                    host.warn(format!("no position for edge with xlabel {}\n", l.text));
                    continue;
                }
            }
        }
    }
    if n_clbls != 0 {
        for l in host.cluster_objects() {
            let mut o = Obj {
                pos: (0.0, 0.0),
                sz: (0.0, 0.0),
                lbl: None,
            };
            placer_bb = postproc::add_label_obj(l.pos, l.dimen, &mut o, placer_bb, false);
            objs.push(o);
        }
    }
    let force = host.force_labels();
    postproc::place_xlabels(&mut objs, &mut lbls, placer_bb, force)?;
    let mut cnt = 0usize;
    for (slot, &(kind, idx)) in slot_owner.iter().enumerate() {
        let xl = &lbls[slot];
        if !xl.set {
            continue;
        }
        cnt += 1;
        let center = postproc::center_pt(xl);
        host.place_label(kind, idx, center, xl.sz);
    }
    if cnt != n_lbls {
        host.warn(format!(
            "{cnt} out of {n_lbls} exterior labels positioned.\n"
        ));
    }
    Ok(())
}
