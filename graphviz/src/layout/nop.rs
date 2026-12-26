//! The nop layout body — `neato_layout`'s `Nop` branch (neatoinit.c:1349-1361)
use crate::cgraph::model::Graph;
use crate::common::rng::Lcg48;
use crate::common::shape::collect_unrecognized_ports;
use crate::layout::LayoutFailure;
use crate::layout::neato::state::{self, UserPos};
pub(crate) struct NopPrep {
    pre: Vec<(crate::layout::DiagLevel, String)>,
    port_warnings: Vec<String>,
    bad_pos: Vec<(String, String)>,
    no_pos: Option<(String, String)>,
    node_len: usize,
    pub(crate) positions: Vec<Option<[f64; 2]>>,
}
pub(crate) fn nop_prepare(
    g: &mut Graph,
    diag: &mut crate::layout::Diagnostics,
) -> Result<NopPrep, LayoutFailure> {
    crate::common::shape::text::note_graph_label_metrics(g);
    let (ndim, _odim, _edge_type) = state::neato_init_graph(g);
    g.layout.ndim = ndim;
    let node_len = g.iter_nodes().count();
    let n_g = node_len;
    let psinputscale = 72.0;
    let mut rng = Lcg48::unseeded();
    let mut pos: Vec<Option<[f64; 2]>> = vec![None; node_len];
    let mut z_points: Vec<f64> = vec![0.0; node_len];
    let mut bad_pos: Vec<(String, String)> = Vec::new();
    let mut pre: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let mut index = 0;
    while index < node_len {
        let mut node_diag = crate::layout::Diagnostics::default();
        let _init = crate::layout::support::nodeinit::common_init_node(
            g,
            index,
            &mut node_diag,
            None,
            false,
        );
        pre.extend(node_diag.iter().map(|d| (d.level, d.text.clone())));
        match state::user_pos(g, index, ndim, psinputscale, n_g, &mut rng) {
            UserPos::Absent => {}
            UserPos::Parsed { pos: p, z, pin: _ } => {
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
    g.layout.pos_attr.assign_vec(pos.clone());
    state::add_z(g, ndim, &z_points);
    {
        let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); node_len];
        for (i, e) in g.edges.iter().enumerate() {
            out_edges[e.tail].push(i);
        }
        for list in out_edges.iter_mut() {
            crate::common::sort::sort_by_key(&mut *list, &mut |&i| (g.edges[i].head, i));
        }
        for list in &out_edges {
            for &i in list {
                let _ = crate::layout::support::nodeinit::common_init_edge_records(g, i, diag);
            }
        }
    }
    let port_warnings = collect_unrecognized_ports(g);
    let graph = g.name().to_string();
    let mut no_pos = None;
    for (id, _node) in g.iter_nodes() {
        if pos[id].is_none() && !g.node_name(id).as_bytes().starts_with(b"cluster") {
            no_pos = Some((g.node_name(id).to_string(), graph.clone()));
            break;
        }
    }
    Ok(NopPrep {
        pre,
        port_warnings,
        bad_pos,
        no_pos,
        node_len,
        positions: pos,
    })
}
pub(crate) fn nop_layout_phase(
    g: &mut Graph,
    diag: &mut crate::layout::Diagnostics,
    prep: &mut NopPrep,
) -> Result<(), LayoutFailure> {
    if prep.no_pos.is_some() || !prep.bad_pos.is_empty() {
        g.layout.pos_attr.assign_filled(prep.node_len, None);
        return Err(LayoutFailure::Nop(Box::new(
            crate::layout::NopDiagnostics {
                bad_pos: std::mem::take(&mut prep.bad_pos),
                port_warnings: std::mem::take(&mut prep.port_warnings),
                no_pos: prep.no_pos.take(),
                pre: std::mem::take(&mut prep.pre),
            },
        )));
    }
    let mut pre = std::mem::take(&mut prep.pre);
    pre.extend(
        prep.port_warnings
            .iter()
            .map(|text| (crate::layout::DiagLevel::Warn, format!("{text}\n"))),
    );
    for (level, text) in pre {
        diag.record(level, text);
    }
    for (path, _) in crate::common::cluster::registered(g) {
        if let Some(text) = crate::common::shape::text::note_cluster_label_metrics(g, &path) {
            diag.record(crate::layout::DiagLevel::Warn, text);
        }
    }
    Ok(())
}
#[cfg(test)]
pub(crate) fn nop_publish_phase(g: &mut Graph, diag: &mut crate::layout::Diagnostics) {
    if let Some(splines) = nop_parse_user_splines(g, diag) {
        nop_write_user_splines(g, splines);
    }
}

pub(crate) fn nop_write_user_splines(
    g: &mut Graph,
    splines: Vec<Option<crate::cgraph::model::Spline>>,
) {
    g.layout.splines.assign_vec(splines);
    g.layout.user_splines.assign_vec(g.layout.splines.to_vec());
}
#[cfg(test)]
#[allow(
    dead_code,
    reason = "atomic nop entry used by the schedule equivalence gate"
)]
pub(crate) fn nop(
    g: &mut Graph,
    diag: &mut crate::layout::Diagnostics,
) -> Result<(), LayoutFailure> {
    let mut prep = nop_prepare(g, diag)?;
    nop_layout_phase(g, diag, &mut prep)?;
    nop_publish_phase(g, diag);
    Ok(())
}
pub(crate) fn nop_parse_user_splines(
    g: &Graph,
    diag: &mut crate::layout::Diagnostics,
) -> Option<Vec<Option<crate::cgraph::model::Spline>>> {
    use crate::common::spline::UserSplineError;
    if g.edges.is_empty() {
        return None;
    }
    if g.layout.nop_level < 2
        || g.attr_def(&[], crate::cgraph::model::AttrCat::Edge, "pos")
            .is_none()
    {
        return None;
    }
    let directed = matches!(g.kind(), crate::cgraph::model::GraphKind::Digraph);
    Some((0..g.edges.len()).map_collect(|i| {
        let e = &g.edges[i];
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
                bb: ((0.0, 0.0), (0.0, 0.0)),
            }),
            Err(UserSplineError::Empty) => None,
            Err(kind) => {
                if crate::common::once("nop2 user_spline pos") {
                    let tail = g.node_name(e.tail);
                    let head = g.node_name(e.head);
                    let text = match kind {
                        UserSplineError::PointCount => format!(
                            "pos attribute for edge ({tail},{head}) doesn't have 3n+1 points\n"
                        ),
                        _ => {
                            format!("syntax error in pos attribute for edge ({tail},{head})\n")
                        }
                    };
                    diag.record(crate::layout::DiagLevel::Warn, text);
                }
                None
            }
        }
    }))
}
#[cold]
fn push_bad_pos_err(pre: &mut Vec<(crate::layout::DiagLevel, String)>, name: &str, raw: &str) {
    pre.push((
        crate::layout::DiagLevel::Err,
        format!("node {name}, position {raw}, expected two doubles\n"),
    ));
}
use crate::common::iter::IteratorExt as _;
