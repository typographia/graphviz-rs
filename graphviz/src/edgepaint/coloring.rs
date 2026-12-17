//! `lib/edgepaint/{node_distinct_coloring,edge_distinct_coloring}.c`.
use super::furtherest::{furtherest_point, furtherest_point_in_list};
use super::geometry::{intersection_angle, splines_intersect};
use super::lab::{
    ColorLab, ColorRgb, color_blend_rgb2lab, lab_gamut_quadtree, lab2rgb, lab2rgb_real_01, rgb2lab,
};
use super::palette::{color_palettes_get, known_color_scheme as palette_known};
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::rng::GlibcRand;
use crate::layout::sfdp::quadtree::{QuadTree, get_nearest};
use crate::layout::sfdp::sparse::{CoordMatrix, MatType, Matrix};
use std::f64::consts::LN_2;

pub const COLOR_RGB: i32 = 0;
pub const COLOR_GRAY: i32 = 1;
pub const COLOR_LAB: i32 = 2;
pub const ERROR_BAD_COLOR_SCHEME: i32 = -9;

pub struct Rng {
    inner: GlibcRand,
}
impl Rng {
    pub(crate) fn new(seed: u32) -> Self {
        Self {
            inner: GlibcRand::new(seed),
        }
    }
    pub(crate) fn srand(&mut self, seed: u32) {
        self.inner.srand(seed);
    }
    pub(crate) fn inner_mut(&mut self) -> &mut GlibcRand {
        &mut self.inner
    }
    pub(crate) fn rand(&mut self) -> i32 {
        self.inner.rand()
    }
    pub(crate) fn drand(&mut self) -> f64 {
        self.inner.drand()
    }
    pub(crate) fn random_small(&mut self, bound: i32) -> i32 {
        const RAND_MAX: i32 = 2147483647;
        let discard_threshold = RAND_MAX - ((RAND_MAX as u32 + 1) % bound as u32) as i32;
        loop {
            let r = self.rand();
            if r <= discard_threshold {
                return r % bound;
            }
        }
    }
    pub(crate) fn random_u64(&mut self, bound: u64) -> u64 {
        let discard_threshold = u64::MAX - (u64::MAX - bound + 1) % bound;
        loop {
            let mut r = 0u64;
            for i in 0..8u32 {
                let byte = self.random_small(256) as u8;
                r |= (byte as u64) << (i * 8);
            }
            if r <= discard_threshold {
                return r % bound;
            }
        }
    }
    pub(crate) fn gv_random(&mut self, bound: usize) -> usize {
        const RAND_MAX: usize = 2147483647;
        if bound > RAND_MAX {
            self.random_u64(bound as u64) as usize
        } else {
            self.random_small(bound as i32) as usize
        }
    }
}
#[allow(
    clippy::too_many_arguments,
    reason = "port of upstream node_distinct_coloring_internal2 parameter list"
)]
fn node_distinct_coloring_internal2(
    scheme: i32,
    mut qt: Option<&mut QuadTree>,
    weighted_q: bool,
    a: &Matrix,
    cdim: usize,
    accuracy: f64,
    seed: i32,
    colors: &mut [f64],
) -> (f64, f64) {
    let max_level = ((-accuracy.ln() / LN_2).max(1.0)).min(30.0) as i32;
    let red = {
        let rgb = ColorRgb {
            r: 255.0 * 0.5,
            g: 0.0,
            b: 0.0,
        };
        let lab = rgb2lab(rgb);
        [lab.l, lab.a, lab.b]
    };
    let black = [0.0f64; 3];
    let n = a.m;
    if n == 1 {
        if scheme == COLOR_LAB {
            let q = qt.expect("LAB coloring needs gamut quadtree");
            let (y, _, _) = get_nearest(q, &black);
            colors[..cdim].copy_from_slice(&y[..cdim]);
            lab2rgb_real_01(&mut colors[..3]);
            return (1000.0, 1000.0);
        }
        for v in colors[..cdim].iter_mut() {
            *v = 0.0;
        }
        let d = (cdim as f64).sqrt();
        return (d, d);
    } else if n == 2 {
        if scheme == COLOR_LAB {
            let q = qt.expect("LAB coloring needs gamut quadtree");
            let (y, _, _) = get_nearest(q, &black);
            colors[..cdim].copy_from_slice(&y[..cdim]);
            lab2rgb_real_01(&mut colors[..3]);
            let (y, _, _) = get_nearest(q, &red);
            colors[cdim..2 * cdim].copy_from_slice(&y[..cdim]);
            lab2rgb_real_01(&mut colors[cdim..cdim + 3]);
            return (1000.0, 1000.0);
        }
        for v in colors[..2 * cdim].iter_mut() {
            *v = 0.0;
        }
        colors[cdim] = 0.5;
        let d = (cdim as f64).sqrt();
        return (d, d);
    }
    let ia = &a.ia;
    let ja = &a.ja;
    let a_vals: Option<&[f64]> = if a.ty == MatType::Real {
        Some(&a.a)
    } else {
        None
    };
    let cspace_size = 0.7;
    let center = [cspace_size * 0.5; 3];
    let width = cspace_size * 0.5;
    let mut rng = Rng::new(seed as u32);
    for v in colors.iter_mut().take(n * cdim) {
        *v = cspace_size * rng.drand();
    }
    let mut x = vec![0.0f64; cdim * n];
    let mut wgt = if weighted_q {
        Some(vec![0.0f64; n])
    } else {
        None
    };
    let mut color_diff = 0.0f64;
    let mut color_diff_old = -1.0f64;
    let mut color_diff_sum = 0.0f64;
    let mut color_diff_sum_old = -1.0f64;
    let mut iter = 0;
    while iter < 100
        && (color_diff > color_diff_old
            || (color_diff == color_diff_old && color_diff_sum > color_diff_sum_old))
    {
        iter += 1;
        color_diff_old = color_diff;
        color_diff_sum_old = color_diff_sum;
        for i in 0..n {
            let mut k = 0usize;
            for j in ia[i]..ia[i + 1] {
                let jj = ja[j as usize];
                if jj == i as i32 {
                    continue;
                }
                let src = jj as usize * cdim;
                x[k * cdim..k * cdim + cdim].copy_from_slice(&colors[src..src + cdim]);
                if let (Some(w), Some(av)) = (wgt.as_mut(), a_vals) {
                    w[k] = av[j as usize];
                }
                k += 1;
            }
            let mut dist_max = 0.0f64;
            let dst = i * cdim;
            if scheme == COLOR_LAB {
                let q = qt
                    .as_deref_mut()
                    .expect("LAB coloring needs gamut quadtree");
                furtherest_point_in_list(
                    k,
                    cdim,
                    wgt.as_deref(),
                    &x,
                    q,
                    max_level,
                    &mut dist_max,
                    &mut colors[dst..dst + cdim],
                );
            } else {
                furtherest_point(
                    k,
                    cdim,
                    wgt.as_deref(),
                    &x,
                    &center[..cdim],
                    width,
                    max_level,
                    &mut dist_max,
                    &mut colors[dst..dst + cdim],
                );
            }
            if i == 0 {
                color_diff = dist_max;
                color_diff_sum = dist_max;
            } else {
                if dist_max < color_diff {
                    color_diff = dist_max;
                }
                color_diff_sum += dist_max;
            }
        }
    }
    if scheme == COLOR_LAB {
        for i in 0..n {
            let dst = i * cdim;
            let lab = ColorLab {
                l: colors[dst],
                a: colors[dst + 1],
                b: colors[dst + 2],
            };
            let rgb = lab2rgb(lab);
            colors[dst] = rgb.r / 255.0;
            colors[dst + 1] = rgb.g / 255.0;
            colors[dst + 2] = rgb.b / 255.0;
        }
    }
    (color_diff, color_diff_sum)
}
#[allow(
    clippy::too_many_arguments,
    reason = "port of upstream node_distinct_coloring_internal parameter list"
)]
fn node_distinct_coloring_internal(
    scheme: i32,
    qt: &mut Option<QuadTree>,
    weighted_q: bool,
    a: &Matrix,
    cdim: usize,
    accuracy: f64,
    seed: i32,
    colors: &mut [f64],
) {
    let mut seed = seed;
    if seed < 0 {
        let mut rng = Rng::new(123);
        let mut seed_max = -1;
        let mut color_diff_max = -1.0f64;
        let iter = -seed;
        for _ in 0..iter {
            let s = rng.gv_random(100000) as i32;
            let (color_diff, _) = node_distinct_coloring_internal2(
                scheme,
                qt.as_mut(),
                weighted_q,
                a,
                cdim,
                accuracy,
                s,
                colors,
            );
            if color_diff_max < color_diff {
                seed_max = s;
                color_diff_max = color_diff;
            }
        }
        seed = seed_max;
    }
    let _ = node_distinct_coloring_internal2(
        scheme,
        qt.as_mut(),
        weighted_q,
        a,
        cdim,
        accuracy,
        seed,
        colors,
    );
}
fn parse_double_prefix(bytes: &[u8]) -> Option<(f64, usize)> {
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let mut digits = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let save = i;
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let ed = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == ed {
            i = save;
        }
    }
    let text = std::str::from_utf8(&bytes[start..i]).ok()?;
    text.parse::<f64>().ok().map(|v| (v, i))
}
pub(crate) fn parse_two_doubles_comma(s: &str) -> Option<(f64, f64)> {
    let b = s.as_bytes();
    let (x, u1) = parse_double_prefix(b)?;
    if b.get(u1) != Some(&b',') {
        return None;
    }
    let (y, _) = parse_double_prefix(&b[u1 + 1..])?;
    Some((x, y))
}
pub(crate) fn parse_one_double(s: &str) -> Option<f64> {
    parse_double_prefix(s.as_bytes()).map(|(v, _)| v)
}
fn first_hex3(s: &str) -> Option<()> {
    let rest = s.strip_prefix('#')?;
    let b = rest.as_bytes();
    if b.len() < 6 {
        return None;
    }
    if b[..6].iter().all(u8::is_ascii_hexdigit) {
        Some(())
    } else {
        None
    }
}
pub fn known_color_scheme(name: &str) -> bool {
    palette_known(name)
}
/// Port of `lib/edgepaint/node_distinct_coloring.c:node_distinct_coloring`.
pub fn node_distinct_coloring(
    color_scheme: &str,
    lightness: [i32; 2],
    weighted_q: bool,
    a: &Matrix,
    accuracy: f64,
    seed: i32,
) -> Result<(usize, Vec<f64>), i32> {
    let scheme_str: String;
    let color_list = color_palettes_get(color_scheme);
    let color_scheme_name = if let Some(list) = color_list {
        scheme_str = list.to_string();
        scheme_str.as_str()
    } else {
        color_scheme
    };
    let mut scheme = COLOR_LAB;
    let mut cdim = 3usize;
    let maxcolors = 10000usize;
    let max_qtree_level = 10;
    let mut qt: Option<QuadTree> = None;
    if color_scheme_name == "lab" {
        qt = lab_gamut_quadtree(lightness, max_qtree_level);
        if qt.is_none() {
            return Err(-1);
        }
    } else if color_scheme_name == "rgb" {
        scheme = COLOR_RGB;
    } else if color_scheme_name == "gray" {
        scheme = COLOR_GRAY;
        cdim = 1;
    } else if first_hex3(color_scheme_name).is_some() {
        scheme = COLOR_LAB;
        let Some(color_points) = color_blend_rgb2lab(color_scheme_name, maxcolors as i32) else {
            return Err(-1);
        };
        qt = Some(QuadTree::new_from_point_list(
            3,
            &color_points,
            max_qtree_level,
        ));
    } else {
        return Err(ERROR_BAD_COLOR_SCHEME);
    }
    let accuracy = if accuracy > 0.0 { accuracy } else { 0.0001 };
    let n = a.m;
    if n != a.n as usize {
        return Err(-1);
    }
    let mut colors = vec![0.0f64; cdim * n];
    let mut ctmp = vec![0.0f64; cdim * n];
    let mut a_work = a.copy();
    let mut b = a_work.symmetrize(false);
    let (comps_ptr, comps) = b.weakly_connected_components();
    let ncomps = comps_ptr.len() - 1;
    for ci in 0..ncomps {
        let start = comps_ptr[ci] as usize;
        let end = comps_ptr[ci + 1] as usize;
        let nn = end - start;
        let idx = &comps[start..end];
        let Some(bsub) = b.get_submatrix(nn, nn as i32, Some(idx), Some(idx)) else {
            return Err(-1);
        };
        let work = &mut ctmp[..cdim * nn];
        node_distinct_coloring_internal(
            scheme, &mut qt, weighted_q, &bsub, cdim, accuracy, seed, work,
        );
        for jj in 0..nn {
            let dest = idx[jj] as usize * cdim;
            colors[dest..dest + cdim].copy_from_slice(&work[jj * cdim..jj * cdim + cdim]);
        }
    }
    Ok((cdim, colors))
}
fn live_nodes(g: &Graph) -> Vec<NodeId> {
    g.iter_live_nodes().map_collect(|(id, _)| id)
}
fn node_positions(g: &Graph) -> Result<(Vec<NodeId>, Vec<Option<usize>>, Vec<f64>), ()> {
    let has_pos = g.attrs.node.def("pos").is_some();
    if !has_pos {
        return Err(());
    }
    let nodes = live_nodes(g);
    let mut map = vec![None; g.n_nodes()];
    let mut coords = vec![0.0f64; nodes.len() * 2];
    for (i, &id) in nodes.iter().enumerate() {
        map[id] = Some(i);
        let pos = g.node(id).attrs.get("pos").unwrap_or("");
        let Some((x, y)) = parse_two_doubles_comma(pos) else {
            return Err(());
        };
        coords[i * 2] = x;
        coords[i * 2 + 1] = y;
    }
    Ok((nodes, map, coords))
}
fn ordered_root_edges(g: &Graph, nodes: &[NodeId]) -> Vec<usize> {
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
fn edge_attr<'a>(g: &'a Graph, ei: usize, name: &'a str) -> Option<&'a str> {
    let e = &g.edges[ei];
    e.attrs
        .get(name)
        .or_else(|| g.attrs.edge.def(name).map(|d| d.defval.as_str()))
}
fn color_string(dim: usize, color: &[f64]) -> String {
    let clamp = |v: f64| -> u32 {
        let t = (v * 255.0) as u32;
        if t > 255 { 255 } else { t }
    };
    match dim {
        3 => format!(
            "#{:02x}{:02x}{:02x}",
            clamp(color[0]),
            clamp(color[1]),
            clamp(color[2])
        ),
        1 => {
            let v = clamp(color[0]);
            format!("#{v:02x}{v:02x}{v:02x}")
        }
        2 => format!("#{:02x}00{:02x}", clamp(color[0]), clamp(color[1])),
        _ => String::new(),
    }
}
fn attach_edge_colors(g: &mut Graph, dim: usize, colors: &[f64]) {
    if g.attrs.edge.def("color").is_none() {
        g.declare_attr(&[], AttrCat::Edge, "color");
    }
    let nodes = live_nodes(g);
    let order = ordered_root_edges(g, &nodes);
    let mut ie = 0usize;
    for ei in order {
        let (tail, head) = {
            let e = &g.edges[ei];
            (e.tail, e.head)
        };
        if tail == head {
            continue;
        }
        if ie * dim + dim <= colors.len() {
            let s = color_string(dim, &colors[ie * dim..ie * dim + dim]);
            g.edges[ei].attrs.set("color", &s);
        }
        ie += 1;
    }
}
/// Port of `lib/edgepaint/edge_distinct_coloring.c:edge_distinct_coloring`.
#[allow(
    clippy::approx_constant,
    reason = "upstream edgepaint uses the literal 3.14159, not f64::consts::PI"
)]
pub fn edge_distinct_coloring(
    color_scheme: &str,
    lightness: [i32; 2],
    g: &mut Graph,
    angle: f64,
    accuracy: f64,
    check_edges_with_same_endpoint: bool,
    seed: i32,
) -> Result<(), ()> {
    let (nodes, map, x) = node_positions(g)?;
    if nodes.is_empty() {
        return Ok(());
    }
    let order = ordered_root_edges(g, &nodes);
    let has_weight = g.attrs.edge.def("weight").is_some();
    let mut edges: Vec<(usize, usize, usize)> = Vec::new(); // (u, v, ordered pos)
    let mut weights: Vec<f64> = Vec::new();
    for (pi, &ei) in order.iter().enumerate() {
        let e = &g.edges[ei];
        let Some(&u) = map.get(e.tail).and_then(Option::as_ref) else {
            continue;
        };
        let Some(&v) = map.get(e.head).and_then(Option::as_ref) else {
            continue;
        };
        let w = if has_weight {
            edge_attr(g, ei, "weight")
                .and_then(parse_one_double)
                .unwrap_or(1.0)
        } else {
            1.0
        };
        edges.push((u, v, pi));
        weights.push(w);
    }
    if edges.is_empty() {
        return Ok(());
    }
    // Remove self edges in place, preserving order.
    let mut filt_edges: Vec<(usize, usize, usize)> = Vec::new();
    for (idx, &(u, v, pi)) in edges.iter().enumerate() {
        if u != v {
            let _ = weights[idx];
            filt_edges.push((u, v, pi));
        }
    }
    let nz2 = filt_edges.len();
    let cos_critical = (angle / 180.0 * 3.14159).cos();
    let has_splines = g.attrs.edge.def("pos").is_some();
    let mut b = CoordMatrix::new(nz2, nz2 as i32, MatType::Real);
    if has_splines {
        let mut xsplines: Vec<String> = Vec::with_capacity(nz2);
        for &(_, _, pi) in &filt_edges {
            let ei = order[pi];
            let pos = edge_attr(g, ei, "pos").unwrap_or("");
            xsplines.push(pos.to_string());
        }
        for i in 0..nz2 {
            for j in i + 1..nz2 {
                if splines_intersect(
                    cos_critical,
                    check_edges_with_same_endpoint,
                    &xsplines[i],
                    &xsplines[j],
                ) {
                    b.add_real(i as i32, j as i32, 1.0);
                }
            }
        }
    } else {
        for i in 0..nz2 {
            let (u1, v1, _) = filt_edges[i];
            for j in i + 1..nz2 {
                let (u2, v2, _) = filt_edges[j];
                let mut cos_a = intersection_angle(
                    &x[u1 * 2..u1 * 2 + 2],
                    &x[v1 * 2..v1 * 2 + 2],
                    &x[u2 * 2..u2 * 2 + 2],
                    &x[v2 * 2..v2 * 2 + 2],
                );
                if !check_edges_with_same_endpoint && cos_a >= -1.0 {
                    cos_a = cos_a.abs();
                }
                if cos_a > cos_critical {
                    b.add_real(i as i32, j as i32, cos_a);
                }
            }
        }
    }
    let c = b.into_csr(true);
    let Ok((cdim, colors)) =
        node_distinct_coloring(color_scheme, lightness, false, &c, accuracy, seed)
    else {
        return Ok(());
    };
    attach_edge_colors(g, cdim, &colors);
    Ok(())
}
use crate::common::iter::IteratorExt as _;
