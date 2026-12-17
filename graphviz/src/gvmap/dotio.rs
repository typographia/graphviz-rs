//! `lib/sparse/DotIO.c` — DOT graph <-> sparse matrix conversion for gvmap.
use super::clustering::{modularity_clustering, mq_clustering};
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::edgepaint::palette::scheme_palette;
use crate::edgepaint::{parse_one_double, parse_two_doubles_comma};
use crate::layout::sfdp::sparse::{CoordMatrix, MatType, Matrix};
use crate::rich::color::{ColorScheme, GvColor, colorxlate};
pub(crate) const CLUSTERING_MQ: i32 = 1;
pub(crate) const GRP_RANDOM: i32 = -2;
pub(crate) const GRP_BBOX: i32 = -3;
#[cold]
fn warn_multiple_cluster(node: &str) {
    crate::common::warn_stderr(&format!("node {node} appears in multiple clusters.\n"));
}
#[cold]
fn warn_negative_cluster() {
    crate::common::raw_stderr("WARNING: ignoring \"cluster\" attributes due to negative value\n");
}
#[cold]
fn warn_missing_pos(index: usize) {
    crate::common::raw_stderr(&format!(
        "WARNING: pos field missing for node {index}, set to origin\n"
    ));
}
pub(crate) fn hex2int(h: u8) -> u32 {
    if h.is_ascii_digit() {
        (h - b'0') as u32
    } else if (b'a'..=b'f').contains(&h) {
        10 + (h - b'a') as u32
    } else if (b'A'..=b'F').contains(&h) {
        10 + (h - b'A') as u32
    } else {
        0
    }
}
pub(crate) fn hexcol2rgb(h: &str) -> f32 {
    let b = h.as_bytes();
    if b.len() < 6 {
        return 0.0;
    }
    let v = (hex2int(b[0]) * 16 + hex2int(b[1])) as f32;
    v / 255.0
}
pub(crate) fn r2i(r: f32) -> i32 {
    (255.0 * r + 0.5) as i32
}
pub(crate) fn rgb2hex(r: f32, g: f32, b: f32, opacity: Option<&str>) -> String {
    let mut s = format!("#{:02x}{:02x}{:02x}", r2i(r), r2i(g), r2i(b));
    if let Some(op) = opacity
        && op.len() >= 2
    {
        s.push_str(&op[..2]);
    }
    s
}
pub(crate) struct Imported {
    pub nodes: Vec<NodeId>,
    pub graph: Matrix,
    pub label_sizes: Vec<f64>,
    pub x: Option<Vec<f64>>,
    pub clusters: Vec<i32>,
    pub rgb_r: Option<Vec<f32>>,
    pub rgb_g: Option<Vec<f32>>,
    pub rgb_b: Option<Vec<f32>>,
}
pub(crate) fn ordered_root_edges(g: &Graph, nodes: &[NodeId]) -> Vec<usize> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); g.n_nodes()];
    for (ei, e) in g.edges.iter().enumerate() {
        if e.tail < out.len() {
            out[e.tail].push(ei);
        }
    }
    let mut order = Vec::with_capacity(g.edges.len());
    for &id in nodes {
        order.extend_from_slice(&out[id]);
    }
    order
}
pub(crate) fn parse_loop_int(s: &str) -> Option<i32> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let digits = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits {
        return None;
    }
    s[start..i].parse::<i32>().ok()
}
fn node_attr<'a>(g: &'a Graph, id: NodeId, name: &str) -> Option<&'a str> {
    g.node(id).attrs.get(name)
}
pub(crate) fn import_coord_clusters_from_dot(
    g: &mut Graph,
    maxcluster: i32,
    default_color_scheme: i32,
    clustering_scheme: i32,
    use_clusters: bool,
) -> Imported {
    let nodes: Vec<NodeId> = g.iter_live_nodes().map_collect(|(id, _)| id);
    let n = nodes.len();
    let mut node_index: Vec<Option<usize>> = vec![None; g.n_nodes()];
    for (i, &id) in nodes.iter().enumerate() {
        node_index[id] = Some(i);
    }
    let order = ordered_root_edges(g, &nodes);
    let has_weight = g.attrs.edge.def("weight").is_some();
    let mut mat = CoordMatrix::new(n, n as i32, MatType::Real);
    for &ei in &order {
        let e = &g.edges[ei];
        let (Some(&u), Some(&v)) = (
            node_index.get(e.tail).and_then(|v| v.as_ref()),
            node_index.get(e.head).and_then(|v| v.as_ref()),
        ) else {
            continue;
        };
        let w = if has_weight {
            e.attrs
                .get("weight")
                .and_then(parse_one_double)
                .unwrap_or(1.0)
        } else {
            1.0
        };
        mat.add_real(u as i32, v as i32, w);
    }
    let graph = mat.into_csr(true);
    let mut clusters = vec![0i32; n];
    let mut nc = 1i32;
    let mut min_grps = 0i32;
    let mut noclusterinfo = false;
    let has_cluster_attr = g.attrs.node.def("cluster").is_some();
    let has_clustercolor_attr = g.attrs.node.def("clustercolor").is_some();
    if use_clusters {
        let mut gid = 1i32;
        for si in 0..g.subgraphs.len() {
            let name = g.subgraphs[si].name.clone();
            if !name.starts_with("cluster") {
                continue;
            }
            gid += 1;
            for (id, _) in g.iter_local_nodes(&[si]) {
                let i = node_index[id].unwrap_or(0);
                if clusters[i] != 0 {
                    warn_multiple_cluster(&g.node(id).name);
                } else {
                    clusters[i] = gid;
                }
            }
        }
        for c in clusters.iter_mut() {
            if *c == 0 {
                *c = 1;
            }
        }
        min_grps = 1;
        nc = gid;
    } else if has_cluster_attr {
        let mut first = true;
        for (i, &id) in nodes.iter().enumerate() {
            let value = node_attr(g, id, "cluster").unwrap_or("");
            if let Some(ic) = parse_loop_int(value) {
                if ic < 0 {
                    warn_negative_cluster();
                    noclusterinfo = true;
                    break;
                }
                clusters[i] = ic;
                nc = nc.max(ic);
                if first {
                    min_grps = ic;
                    first = false;
                } else {
                    min_grps = min_grps.min(ic);
                }
            } else {
                noclusterinfo = true;
                break;
            }
        }
    } else {
        noclusterinfo = true;
    }
    let mut max_grps = nc;
    if noclusterinfo {
        if !has_cluster_attr {
            g.set_attr(&[], AttrCat::Node, "cluster", "-1");
        }
        let (nclusters, assignment, _modularity) = if clustering_scheme == CLUSTERING_MQ {
            mq_clustering(&graph, maxcluster)
        } else {
            modularity_clustering(&graph, false, maxcluster)
        };
        for i in 0..n {
            clusters[i] = assignment.get(i).copied().unwrap_or(0) + 1;
        }
        if g.attrs.node.def("cluster").is_none() {
            g.declare_attr(&[], AttrCat::Node, "cluster");
        }
        for (i, &id) in nodes.iter().enumerate() {
            let v = clusters[i].to_string();
            g.node_mut(id).attrs.set("cluster", &v);
        }
        min_grps = 1;
        max_grps = nclusters;
    }
    let scheme_pal = scheme_palette(default_color_scheme);
    let max_color = scheme_pal.map_or(1001, |(_, m)| m as i32);
    let pal = scheme_pal.map(|(p, _)| p);
    let want_rgb = pal.is_some() || (!noclusterinfo && has_clustercolor_attr);
    let mut rgb_r = if want_rgb {
        Some(vec![0.0f32; (max_grps + 1) as usize])
    } else {
        None
    };
    let mut rgb_g = rgb_r
        .as_ref()
        .map(|_| vec![0.0f32; (max_grps + 1) as usize]);
    let mut rgb_b = rgb_r
        .as_ref()
        .map(|_| vec![0.0f32; (max_grps + 1) as usize]);
    let mut label_sizes = vec![0.0f64; 2 * n];
    let mut x = if n > 0 {
        Some(vec![0.0f64; 2 * n])
    } else {
        Some(Vec::new())
    };
    let scheme = ColorScheme::default();
    for (i, &id) in nodes.iter().enumerate() {
        let size =
            if let (Some(ws), Some(hs)) = (node_attr(g, id, "width"), node_attr(g, id, "height")) {
                let w = parse_one_double(ws).unwrap_or(0.0);
                let h = parse_one_double(hs).unwrap_or(0.0);
                (72.0 * (w * 0.5), 72.0 * (h * 0.5))
            } else {
                (72.0 * (0.75 / 2.0), 72.0 * (0.5 * 2.0))
            };
        label_sizes[i * 2] = size.0;
        label_sizes[i * 2 + 1] = size.1;
        let ci = clusters[i];
        let mut j = ci;
        if max_grps - min_grps < max_color {
            let factor = (max_color - 1) / (max_grps - min_grps).max(1);
            j = (j - min_grps) * factor;
        } else {
            j = (j - min_grps) % max_color;
        }
        if let Some(palette) = pal
            && ci >= 0
            && (ci as usize) < rgb_r.as_ref().map_or(0, Vec::len)
        {
            let idx = 3 * j as usize;
            if let Some(rr) = rgb_r.as_mut() {
                rr[ci as usize] = palette[idx];
            }
            if let Some(rg) = rgb_g.as_mut() {
                rg[ci as usize] = palette[idx + 1];
            }
            if let Some(rb) = rgb_b.as_mut() {
                rb[ci as usize] = palette[idx + 2];
            }
        }
        if !noclusterinfo && has_clustercolor_attr {
            let value = node_attr(g, id, "clustercolor").unwrap_or("");
            let (color, ok) = colorxlate(&scheme, value);
            if ok {
                if let GvColor::Rgba(c) = color {
                    if let Some(rr) = rgb_r.as_mut() {
                        rr[ci as usize] = (c[0] as f64 / 255.0) as f32;
                    }
                    if let Some(rg) = rgb_g.as_mut() {
                        rg[ci as usize] = (c[1] as f64 / 255.0) as f32;
                    }
                    if let Some(rb) = rgb_b.as_mut() {
                        rb[ci as usize] = (c[2] as f64 / 255.0) as f32;
                    }
                }
            }
        }
        let cc = node_attr(g, id, "clustercolor").unwrap_or("");
        if !noclusterinfo && node_attr(g, id, "cluster").is_some() && cc.len() >= 7 && pal.is_some()
        {
            let (r, gg, b) = (
                hexcol2rgb(&cc[1..3]),
                hexcol2rgb(&cc[3..5]),
                hexcol2rgb(&cc[5..7]),
            );
            if let Some(rr) = rgb_r.as_mut() {
                rr[ci as usize] = r;
            }
            if let Some(rg) = rgb_g.as_mut() {
                rg[ci as usize] = gg;
            }
            if let Some(rb) = rgb_b.as_mut() {
                rb[ci as usize] = b;
            }
        }
    }
    let mut has_position = false;
    for (i, &id) in nodes.iter().enumerate() {
        if let Some(pos) = node_attr(g, id, "pos") {
            has_position = true;
            let (xx, yy) = parse_two_doubles_comma(pos).unwrap_or((0.0, 0.0));
            if let Some(xs) = x.as_mut() {
                xs[i * 2] = xx;
                xs[i * 2 + 1] = yy;
            }
        } else {
            warn_missing_pos(i);
            if let Some(xs) = x.as_mut() {
                xs[i * 2] = 0.0;
                xs[i * 2 + 1] = 0.0;
            }
        }
    }
    if !has_position {
        x = None;
    }
    Imported {
        nodes,
        graph,
        label_sizes,
        x,
        clusters,
        rgb_r,
        rgb_g,
        rgb_b,
    }
}
pub(crate) fn dot_set_cluster_color(g: &mut Graph, imported: &Imported) {
    let has = g.attrs.node.def("clustercolor").is_some();
    if !has {
        g.set_attr(&[], AttrCat::Node, "clustercolor", "-1");
    }
    let n = imported.nodes.len();
    let mut colors: Vec<String> = vec![String::new(); n];
    if let (Some(rr), Some(rg), Some(rb)) = (
        imported.rgb_r.as_ref(),
        imported.rgb_g.as_ref(),
        imported.rgb_b.as_ref(),
    ) {
        for i in 0..n {
            let c = imported.clusters[i] as usize;
            if c < rr.len() {
                colors[i] = rgb2hex(rr[c], rg[c], rb[c], None);
            }
        }
    }
    for (i, &id) in imported.nodes.iter().enumerate() {
        g.node_mut(id).attrs.set("clustercolor", &colors[i]);
    }
}
use crate::common::iter::IteratorExt as _;
