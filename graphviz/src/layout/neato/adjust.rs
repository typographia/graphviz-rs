//! The overlap-adjustment family — `lib/neatogen/adjust.c` as THIS build
use crate::common::rng::GlibcRand;
use crate::layout::neato::poly::{NodeShape, Poly, make_add_poly, make_poly, poly_overlap};
use crate::layout::neato::voronoi::{Site, VoronoiGeom, Vstate, voronoi};
pub(crate) type Pt = (f64, f64);
pub const DFLT_MARGIN: f64 = 4.0;
const SEPFACT: f64 = 0.8;
const INCR: f64 = 0.05;
fn iszero(d: f64) -> bool {
    d.abs() < 0.000000001
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AdjustMode {
    None,
    Vor,
    Scale,
    NScale,
    ScaleXY,
    Ortho,
    OrthoYx,
    Orthoxy,
    Orthoyx,
    POrtho,
    POrthoYx,
    POrthoxy,
    POrthoyx,
    Compress,
    Vpsc,
    Ipsep,
    Prism,
}
#[derive(Debug, Clone)]
pub struct AdjustData {
    pub mode: AdjustMode,
    pub print: &'static str,
    pub value: i32,
    pub scaling: f64,
}
impl Default for AdjustData {
    fn default() -> Self {
        AdjustData {
            mode: AdjustMode::None,
            print: "",
            value: 0,
            scaling: 0.0,
        }
    }
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Expand {
    pub x: f64,
    pub y: f64,
    pub do_add: bool,
}
#[derive(Debug, Clone)]
pub struct AdjustNode {
    pub pos: Pt,
    pub width_in: f64,
    pub height_in: f64,
    pub shape: NodeShape,
    pub is_cluster: bool,
    pub is_lnode: bool,
}
struct Row {
    mode: AdjustMode,
    attrib: &'static str,
    print: Option<&'static str>,
}
const ADJUST_MODE: &[Row] = &[
    Row {
        mode: AdjustMode::None,
        attrib: "",
        print: Some("none"),
    },
    Row {
        mode: AdjustMode::Prism,
        attrib: "prism",
        print: Some("prism"),
    },
    Row {
        mode: AdjustMode::Vor,
        attrib: "voronoi",
        print: Some("Voronoi"),
    },
    Row {
        mode: AdjustMode::NScale,
        attrib: "scale",
        print: Some("scaling"),
    },
    Row {
        mode: AdjustMode::Compress,
        attrib: "compress",
        print: Some("compress"),
    },
    Row {
        mode: AdjustMode::Vpsc,
        attrib: "vpsc",
        print: Some("vpsc"),
    },
    Row {
        mode: AdjustMode::Ipsep,
        attrib: "ipsep",
        print: Some("ipsep"),
    },
    Row {
        mode: AdjustMode::Scale,
        attrib: "oscale",
        print: Some("old scaling"),
    },
    Row {
        mode: AdjustMode::ScaleXY,
        attrib: "scalexy",
        print: Some("x and y scaling"),
    },
    Row {
        mode: AdjustMode::Ortho,
        attrib: "ortho",
        print: Some("orthogonal constraints"),
    },
    Row {
        mode: AdjustMode::OrthoYx,
        attrib: "ortho_yx",
        print: Some("orthogonal constraints"),
    },
    Row {
        mode: AdjustMode::Orthoxy,
        attrib: "orthoxy",
        print: Some("xy orthogonal constraints"),
    },
    Row {
        mode: AdjustMode::Orthoyx,
        attrib: "orthoyx",
        print: Some("yx orthogonal constraints"),
    },
    Row {
        mode: AdjustMode::POrtho,
        attrib: "portho",
        print: Some("pseudo-orthogonal constraints"),
    },
    Row {
        mode: AdjustMode::POrthoYx,
        attrib: "portho_yx",
        print: Some("pseudo-orthogonal constraints"),
    },
    Row {
        mode: AdjustMode::POrthoxy,
        attrib: "porthoxy",
        print: Some("xy pseudo-orthogonal constraints"),
    },
    Row {
        mode: AdjustMode::POrthoyx,
        attrib: "porthoyx",
        print: Some("yx pseudo-orthogonal constraints"),
    },
];
fn eq_ci(s: &str, spelling: &str) -> bool {
    s.eq_ignore_ascii_case(spelling)
}
pub(crate) fn map_bool(p: &str, dflt: bool) -> bool {
    if p.is_empty() {
        return dflt;
    }
    if eq_ci(p, "false") || eq_ci(p, "no") {
        return false;
    }
    if eq_ci(p, "true") || eq_ci(p, "yes") {
        return true;
    }
    if p.as_bytes()[0].is_ascii_digit() {
        let digits = &p[..p.bytes().take_while(u8::is_ascii_digit).count()];
        return digits.parse::<i64>().map(|v| v != 0).unwrap_or(true);
    }
    dflt
}
fn parse_prism_value(suffix: &str) -> i32 {
    let b = suffix.as_bytes();
    let mut i = 0usize;
    while i < b.len() && (b[i] as char).is_ascii_whitespace() {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut val: i64 = 0;
    let mut any = false;
    while i < b.len() && b[i].is_ascii_digit() {
        any = true;
        val = val.saturating_mul(10).saturating_add((b[i] - b'0') as i64);
        i += 1;
    }
    if !any {
        return 1000;
    }
    if neg {
        val = -val;
    }
    if val < 0 {
        1000
    } else if val > i32::MAX as i64 {
        i32::MAX
    } else {
        val as i32
    }
}
fn set_prism_values(suffix: &str, scaling: f64, dp: &mut AdjustData) {
    dp.value = parse_prism_value(suffix);
    dp.scaling = scaling;
}
fn adjust_mode_inner(
    s: Option<&str>,
    scaling: f64,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> AdjustData {
    let mut dp = AdjustData::default();
    let warn = |diag: &mut Vec<(crate::layout::DiagLevel, String)>, text: String| {
        diag.push((crate::layout::DiagLevel::Warn, text));
    };
    let Some(s) = s else {
        dp.mode = ADJUST_MODE[0].mode;
        dp.print = ADJUST_MODE[0].print.expect("none");
        return dp;
    };
    if s.is_empty() {
        dp.mode = ADJUST_MODE[0].mode;
        dp.print = ADJUST_MODE[0].print.expect("none");
        return dp;
    }
    let mut i = 1usize;
    let mut matched = false;
    while i < ADJUST_MODE.len() && !ADJUST_MODE[i].attrib.is_empty() {
        let ap = &ADJUST_MODE[i];
        let mut matches = eq_ci(s, ap.attrib);
        matches |= ap.mode == AdjustMode::Prism
            && s.len() >= ap.attrib.len()
            && s[..ap.attrib.len()].eq_ignore_ascii_case(ap.attrib);
        if matches {
            if ap.print.is_none() {
                warn(
                    diag,
                    format!("Overlap value \"{}\" unsupported - ignored\n", ap.attrib),
                );
            }
            dp.mode = ap.mode;
            dp.print = ap.print.unwrap_or("");
            if ap.mode == AdjustMode::Prism {
                set_prism_values(&s[ap.attrib.len()..], scaling, &mut dp);
            }
            matched = true;
            break;
        }
        i += 1;
    }
    if !matched {
        let mut v = map_bool(s, false);
        let unmappable = v != map_bool(s, true);
        if unmappable {
            warn(
                diag,
                format!("Unrecognized overlap value \"{s}\" - using false\n"),
            );
            v = false;
        }
        if v {
            dp.mode = ADJUST_MODE[0].mode;
            dp.print = ADJUST_MODE[0].print.expect("none");
        } else {
            dp.mode = ADJUST_MODE[1].mode;
            dp.print = ADJUST_MODE[1].print.expect("prism");
            if dp.mode == AdjustMode::Prism {
                set_prism_values("", scaling, &mut dp);
            }
        }
    }
    dp
}
fn overlap_scaling_attr(g: &crate::cgraph::model::Graph) -> f64 {
    crate::layout::neato::state::late_double_graph(g, "overlap_scaling", -4.0, -1.0e10)
}
pub fn get_adjust_mode(
    s: Option<&str>,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> AdjustData {
    adjust_mode_inner(s, -4.0, diag)
}
pub fn get_adjust_mode_scaled(
    g: &crate::cgraph::model::Graph,
    s: Option<&str>,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> AdjustData {
    adjust_mode_inner(s, overlap_scaling_attr(g), diag)
}
pub fn graph_adjust_mode(
    g: &crate::cgraph::model::Graph,
    overlap_attr: Option<&str>,
    dflt: Option<&str>,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> AdjustData {
    adjust_mode_inner(overlap_attr.or(dflt), overlap_scaling_attr(g), diag)
}
pub fn angle_set(normalize: Option<&str>) -> Option<f64> {
    let a = normalize?;
    if a.is_empty() {
        return None;
    }
    let parsed = crate::common::strconv::c_strtod(a);
    let ang = match parsed {
        Some((v, _)) => v,
        None => {
            if map_bool(a, false) {
                0.0
            } else {
                return None;
            }
        }
    };
    let mut ang = ang;
    while ang > 180.0 {
        ang -= 360.0;
    }
    while ang <= -180.0 {
        ang += 360.0;
    }
    Some(ang.to_radians())
}
pub fn normalize(positions: &mut [Pt], first_out_edge: Option<(usize, usize)>, phi: f64) -> bool {
    let Some(p0) = positions.first().copied() else {
        return false;
    };
    for p in positions.iter_mut() {
        *p = (p.0 - p0.0, p.1 - p0.1);
    }
    let ret = p0.0 != 0.0 || p0.1 != 0.0;
    let Some((t, h)) = first_out_edge else {
        return ret;
    };
    let phi = phi - (positions[h].1 - positions[t].1).atan2(positions[h].0 - positions[t].0);
    if phi != 0.0 {
        let orig = positions[t];
        let cosv = phi.cos();
        let sinv = phi.sin();
        for p in positions.iter_mut() {
            let px = p.0 - orig.0;
            let py = p.1 - orig.1;
            *p = (
                px * cosv - py * sinv + orig.0,
                px * sinv + py * cosv + orig.1,
            );
        }
        return true;
    }
    ret
}
pub fn simple_scale(positions: &mut [Pt], scale: Option<&str>) -> bool {
    let Some(p) = scale else {
        return false;
    };
    let parsed = sscanf_two(p);
    if let Some((x, y, count)) = parsed {
        if iszero(x) {
            return false;
        }
        let y = if count == 1 { x } else { y };
        if count > 1 && iszero(y) {
            return false;
        }
        if y == 1.0 && x == 1.0 {
            return false;
        }
        for p in positions.iter_mut() {
            *p = (p.0 * x, p.1 * y);
        }
        return true;
    }
    false
}
fn sscanf_two(s: &str) -> Option<(f64, f64, usize)> {
    let (x, used) = crate::common::strconv::c_strtod(s)?;
    let rest = &s[used..];
    if let Some(rest) = rest.strip_prefix(',') {
        if let Some((y, _)) = crate::common::strconv::c_strtod(rest) {
            return Some((x, y, 2));
        }
    }
    Some((x, 0.0, 1))
}
fn parse_factor(s: &str, sepfact: f64, dflt: f64) -> Option<Expand> {
    let mut pp = Expand::default();
    let mut rest = s;
    while rest.starts_with(char::is_whitespace) {
        rest = &rest[1..];
    }
    if let Some(r) = rest.strip_prefix('+') {
        rest = r;
        pp.do_add = true;
    } else {
        pp.do_add = false;
    }
    let (x, used) = crate::common::strconv::c_strtod(rest)?;
    let rest = &rest[used..];
    let y = match rest.strip_prefix(',') {
        Some(r) => match crate::common::strconv::c_strtod(r) {
            Some((y, _)) => y,
            None => x,
        },
        None => x,
    };
    if pp.do_add {
        if sepfact > 1.0 {
            pp.x = dflt.min(x / sepfact);
            pp.y = dflt.min(y / sepfact);
        } else if sepfact < 1.0 {
            pp.x = dflt.max(x / sepfact);
            pp.y = dflt.max(y / sepfact);
        } else {
            pp.x = x;
            pp.y = y;
        }
    } else {
        pp.x = 1.0 + x / sepfact;
        pp.y = 1.0 + y / sepfact;
    }
    Some(pp)
}
pub fn sep_factor(sep: Option<&str>, esep: Option<&str>) -> Expand {
    let pmargin = match sep {
        Some(m) => parse_factor(m, 1.0, 0.0),
        None => None,
    }
    .or_else(|| match esep {
        Some(m) => parse_factor(m, SEPFACT, DFLT_MARGIN),
        None => None,
    })
    .unwrap_or(Expand {
        x: DFLT_MARGIN,
        y: DFLT_MARGIN,
        do_add: true,
    });
    pmargin
}
pub fn esep_factor(sep: Option<&str>, esep: Option<&str>) -> Expand {
    match esep
        .and_then(|m| parse_factor(m, 1.0, 0.0))
        .or_else(|| sep.and_then(|m| parse_factor(m, 1.0 / SEPFACT, SEPFACT * DFLT_MARGIN)))
    {
        Some(p) => p,
        None => Expand {
            x: SEPFACT * DFLT_MARGIN,
            y: SEPFACT * DFLT_MARGIN,
            do_add: true,
        },
    }
}
pub fn get_sizes(nodes: &[AdjustNode], pad: Pt, want_elabels: bool) -> (Vec<f64>, Vec<usize>) {
    let mut sizes = Vec::with_capacity(nodes.len() * 2);
    for n in nodes {
        sizes.push(n.width_in * 0.5 + pad.0);
        sizes.push(n.height_in * 0.5 + pad.1);
    }
    let mut elabels = Vec::new();
    if want_elabels {
        for (i, n) in nodes.iter().enumerate() {
            if n.is_lnode {
                elabels.push(i);
            }
        }
    }
    (sizes, elabels)
}
fn make_info(nodes: &[AdjustNode], positions: &[Pt], pmargin: Expand) -> Result<Vec<InfoRow>, ()> {
    let mut infos = Vec::with_capacity(nodes.len());
    let poly_add = pmargin.do_add;
    let (mx, my) = if poly_add {
        (ps2inch(pmargin.x), ps2inch(pmargin.y))
    } else {
        (pmargin.x, pmargin.y)
    };
    for (i, n) in nodes.iter().enumerate() {
        let mut row = InfoRow::default();
        row.site.coord = positions[i];
        let ok = if poly_add {
            make_add_poly(
                &mut row.poly,
                &n.shape,
                n.is_cluster,
                n.width_in,
                n.height_in,
                mx,
                my,
            )
        } else {
            make_poly(
                &mut row.poly,
                &n.shape,
                n.is_cluster,
                n.width_in,
                n.height_in,
                mx,
                my,
            )
        };
        if ok.is_err() {
            return Err(());
        }
        infos.push(row);
    }
    for (i, info) in infos.iter_mut().enumerate() {
        info.site.sitenbr = i;
    }
    Ok(infos)
}
#[derive(Debug, Clone, Default)]
pub struct InfoRow {
    pub site: Site,
    pub poly: Poly,
    pub overlaps: bool,
    pub verts: Vec<Pt>,
}
fn ps2inch(v: f64) -> f64 {
    v / 72.0
}
fn chk_bound_box(geom: &mut VoronoiGeom, infos: &[InfoRow], voro_margin: Option<&str>) {
    let mut x_min = f64::MAX;
    let mut y_min = f64::MAX;
    let mut x_max = -f64::MAX;
    let mut y_max = -f64::MAX;
    for ip in infos {
        let x = ip.site.coord.0;
        let y = ip.site.coord.1;
        x_min = x_min.min(ip.poly.origin.0 + x);
        y_min = y_min.min(ip.poly.origin.1 + y);
        x_max = x_max.max(ip.poly.corner.0 + x);
        y_max = y_max.max(ip.poly.corner.1 + y);
    }
    let margin = match voro_margin {
        Some(m) if !m.is_empty() => crate::common::strconv::c_strtod(m)
            .map(|(v, _)| v)
            .unwrap_or(0.0),
        _ => 0.05,
    };
    let ydelta = margin * (y_max - y_min);
    let xdelta = margin * (x_max - x_min);
    geom.set_bound_box(
        (x_min - xdelta, y_min - ydelta),
        (x_max + xdelta, y_max + ydelta),
    );
}
fn scomp(a: Pt, b: Pt) -> std::cmp::Ordering {
    a.1.partial_cmp(&b.1)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then(a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
}
fn sort_sites(infos: &[InfoRow]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..infos.len()).collect_vec();
    crate::common::sort::sort_by(&mut order, &mut |&a, &b| {
        scomp(infos[a].site.coord, infos[b].site.coord)
    });
    order
}
fn rm_equality(infos: &mut [InfoRow], order: &[usize]) {
    let n = order.len();
    let mut ip = 0usize;
    while ip < n {
        let jp = ip + 1;
        if jp >= n
            || infos[order[jp]].site.coord.0 != infos[order[ip]].site.coord.0
            || infos[order[jp]].site.coord.1 != infos[order[ip]].site.coord.1
        {
            ip = jp;
            continue;
        }
        let mut cnt = 2;
        let mut kp = jp + 1;
        while kp < n
            && infos[order[kp]].site.coord.0 == infos[order[ip]].site.coord.0
            && infos[order[kp]].site.coord.1 == infos[order[ip]].site.coord.1
        {
            cnt += 1;
            kp += 1;
        }
        if kp < n && infos[order[kp]].site.coord.1 == infos[order[ip]].site.coord.1 {
            let xdel = (infos[order[kp]].site.coord.0 - infos[order[ip]].site.coord.0) / cnt as f64;
            let mut i = 1.0;
            let mut j = ip + 1;
            while j < kp {
                infos[order[j]].site.coord.0 += i * xdel;
                i += 1.0;
                j += 1;
            }
            let _ = jp;
        } else {
            let mut j = ip + 1;
            while j < kp {
                let xdel = infos[order[ip]].poly.corner.0 - infos[order[ip]].poly.origin.0
                    + infos[order[j]].poly.corner.0
                    - infos[order[j]].poly.origin.0;
                infos[order[j]].site.coord.0 = infos[order[ip]].site.coord.0 + xdel / 2.0;
                ip += 1;
                j += 1;
            }
        }
        ip = kp;
    }
}
fn count_overlap(infos: &mut [InfoRow]) -> u32 {
    let mut count = 0u32;
    for ip in infos.iter_mut() {
        ip.overlaps = false;
    }
    for i in 0..infos.len().saturating_sub(1) {
        for j in i + 1..infos.len() {
            let (a, b) = (infos[i].site.coord, infos[j].site.coord);
            let (pa, pb) = (&infos[i].poly, &infos[j].poly);
            if poly_overlap(a, pa, b, pb) {
                count += 1;
                infos[i].overlaps = true;
                infos[j].overlaps = true;
            }
        }
    }
    count
}
fn increase_bound_box(geom: &mut VoronoiGeom) {
    let ll = (geom.pxmin, geom.pymin);
    let ur = (geom.pxmax, geom.pymax);
    let ydelta = INCR * (ur.1 - ll.1);
    let xdelta = INCR * (ur.0 - ll.0);
    geom.set_bound_box(
        (ll.0 - xdelta, ll.1 - ydelta),
        (ur.0 + xdelta, ur.1 + ydelta),
    );
}
fn area_of(a: Pt, b: Pt, c: Pt) -> f64 {
    (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1)).abs() / 2.0
}
fn newpos(ip: &mut InfoRow) {
    if ip.verts.is_empty() {
        return;
    }
    let anchor = ip.verts[0];
    let mut total_area = 0.0f64;
    let mut cx = 0.0f64;
    let mut cy = 0.0f64;
    let n = ip.verts.len();
    for i in 1..n.saturating_sub(1) {
        let p = ip.verts[i];
        let q = ip.verts[i + 1];
        let area = area_of(anchor, p, q);
        let x = (anchor.0 + p.0 + q.0) / 3.0;
        let y = (anchor.1 + p.1 + q.1) / 3.0;
        cx += area * x;
        cy += area * y;
        total_area += area;
    }
    ip.site.coord.0 = cx / total_area;
    ip.site.coord.1 = cy / total_area;
}
fn add_corners(st: &mut Vstate, infos: &mut [InfoRow]) {
    let nw = (st.geom.pxmin, st.geom.pymax);
    let ne = (st.geom.pxmax, st.geom.pymax);
    let sw = (st.geom.pxmin, st.geom.pymin);
    let se = (st.geom.pxmax, st.geom.pymin);
    let mut sws = 0usize;
    let mut nws = 0usize;
    let mut ses = 0usize;
    let mut nes = 0usize;
    let mut swd = VoronoiGeom::dist_2(infos[0].site.coord, sw);
    let mut nwd = VoronoiGeom::dist_2(infos[0].site.coord, nw);
    let mut sed = VoronoiGeom::dist_2(infos[0].site.coord, se);
    let mut ned = VoronoiGeom::dist_2(infos[0].site.coord, ne);
    for (i, ip) in infos.iter().enumerate().skip(1) {
        let d = VoronoiGeom::dist_2(ip.site.coord, sw);
        if d < swd {
            swd = d;
            sws = i;
        }
        let d = VoronoiGeom::dist_2(ip.site.coord, se);
        if d < sed {
            sed = d;
            ses = i;
        }
        let d = VoronoiGeom::dist_2(ip.site.coord, nw);
        if d < nwd {
            nwd = d;
            nws = i;
        }
        let d = VoronoiGeom::dist_2(ip.site.coord, ne);
        if d < ned {
            ned = d;
            nes = i;
        }
    }
    let sw_site = infos[sws].site;
    let se_site = infos[ses].site;
    let nw_site = infos[nws].site;
    let ne_site = infos[nes].site;
    add_vertex_into(st, infos, sw_site, sw);
    add_vertex_into(st, infos, se_site, se);
    add_vertex_into(st, infos, nw_site, nw);
    add_vertex_into(st, infos, ne_site, ne);
}
fn add_vertex_into(_st: &mut Vstate, infos: &mut [InfoRow], s: Site, p: Pt) {
    let origin_point = s.coord;
    let verts = &mut infos[s.sitenbr].verts;
    let tmp = p;
    let mut at = verts.len();
    for (i, v) in verts.iter().enumerate() {
        match voro_compare(origin_point, tmp, *v) {
            0 => return,
            n if n < 0 => {
                at = i;
                break;
            }
            _ => {}
        }
    }
    verts.insert(at, tmp);
}
fn voro_compare(o: Pt, p: Pt, q: Pt) -> i32 {
    crate::layout::neato::voronoi::compare(o, p, q)
}
fn new_pos(st: &mut Vstate, infos: &mut [InfoRow], do_all: bool) {
    add_corners(st, infos);
    for ip in infos.iter_mut() {
        if do_all || ip.overlaps {
            newpos(ip);
        }
    }
}
fn re_pos(infos: &mut [InfoRow]) {
    let f = 1.0 + INCR;
    for ip in infos.iter_mut() {
        ip.site.coord.0 *= f;
        ip.site.coord.1 *= f;
    }
}
fn update_graph(infos: &[InfoRow], positions: &mut [Pt]) {
    for (i, ip) in infos.iter().enumerate() {
        positions[i] = ip.site.coord;
    }
}
fn run_voronoi(geom: &VoronoiGeom, infos: &mut [InfoRow], order: &[usize]) {
    let mut st = Vstate::default();
    st.geom = geom.clone();
    st.infos = infos
        .iter()
        .map_collect(|i| crate::layout::neato::voronoi::Info {
            site: i.site,
            overlaps: i.overlaps,
            verts: Vec::new(),
        });
    for &i in order {
        st.sites.push(Site {
            coord: infos[i].site.coord,
            sitenbr: i,
        });
    }
    st.geom.nsites = infos.len();
    st.geom.geominit();
    for info in infos.iter_mut() {
        info.verts.clear();
    }
    let mut idx = 0usize;
    {
        let len = order.len();
        let mut next_one = move || {
            if idx < len {
                idx += 1;
                Some(idx - 1)
            } else {
                None
            }
        };
        voronoi(&mut st, &mut next_one);
    }
    for (i, info) in infos.iter_mut().enumerate() {
        info.verts.clone_from(&st.infos[i].verts);
    }
}
fn v_adjust(geom: &mut VoronoiGeom, infos: &mut [InfoRow]) -> bool {
    let mut overlap_cnt = count_overlap(infos);
    if overlap_cnt == 0 {
        return false;
    }
    let order = sort_sites(infos);
    rm_equality(infos, &order);
    geom_update(geom, infos, &order);
    run_voronoi(geom, infos, &order);
    let mut bad_level = 0u32;
    let mut do_all = false;
    loop {
        new_pos(&mut mk_vstate(geom), infos, do_all);
        let cnt = count_overlap(infos);
        if cnt == 0 {
            break;
        }
        if cnt >= overlap_cnt {
            bad_level += 1;
        } else {
            bad_level = 0;
        }
        overlap_cnt = cnt;
        do_all = true;
        if bad_level != 0 {
            increase_bound_box(geom);
        }
        let order = sort_sites(infos);
        geom_update(geom, infos, &order);
        run_voronoi(geom, infos, &order);
    }
    true
}
fn s_adjust(infos: &mut [InfoRow]) -> bool {
    let overlap_cnt = count_overlap(infos);
    if overlap_cnt == 0 {
        return false;
    }
    let order = sort_sites(infos);
    rm_equality(infos, &order);
    loop {
        re_pos(infos);
        let cnt = count_overlap(infos);
        if cnt == 0 {
            break;
        }
    }
    true
}
fn geom_update(geom: &mut VoronoiGeom, infos: &[InfoRow], order: &[usize]) {
    geom.xmin = f64::MAX;
    geom.xmax = -f64::MAX;
    for &i in order {
        geom.xmin = geom.xmin.min(infos[i].site.coord.0);
        geom.xmax = geom.xmax.max(infos[i].site.coord.0);
    }
    geom.ymin = infos[order[0]].site.coord.1;
    geom.ymax = infos[order[order.len() - 1]].site.coord.1;
    geom.deltax = geom.xmax - geom.xmin;
}
fn mk_vstate(geom: &VoronoiGeom) -> Vstate {
    Vstate {
        geom: geom.clone(),
        ..Vstate::default()
    }
}
fn compress(nl: &[ScInfo]) -> f64 {
    let nn = nl.len();
    let mut sc = 0.0f64;
    for i in 0..nn {
        for j in i + 1..nn {
            let (p, q) = (&nl[i], &nl[j]);
            if overlap_bb(&p.bb, &q.bb) {
                return 0.0;
            }
            let pt = sc_pair(p, q);
            let s = if pt.1 < pt.0 { pt.1 } else { pt.0 };
            if s > sc {
                sc = s;
            }
        }
    }
    sc
}
fn sc_pair(p: &ScInfo, q: &ScInfo) -> (f64, f64) {
    let x = if p.pos.0 == q.pos.0 {
        f64::INFINITY
    } else {
        (p.wd2 + q.wd2) / (p.pos.0 - q.pos.0).abs()
    };
    let y = if p.pos.1 == q.pos.1 {
        f64::INFINITY
    } else {
        (p.ht2 + q.ht2) / (p.pos.1 - q.pos.1).abs()
    };
    (x, y)
}
fn overlap_bb(b0: &(Pt, Pt), b1: &(Pt, Pt)) -> bool {
    b0.1.0 >= b1.0.0 && b1.1.0 >= b0.0.0 && b0.1.1 >= b1.0.1 && b1.1.1 >= b0.0.1
}
struct ScInfo {
    pos: Pt,
    bb: (Pt, Pt),
    wd2: f64,
    ht2: f64,
}
fn mk_overlap_set(nl: &[ScInfo]) -> Vec<Pt> {
    let mut s = vec![(0.0, 0.0)];
    for i in 0..nl.len() {
        for j in i + 1..nl.len() {
            if overlap_bb(&nl[i].bb, &nl[j].bb) {
                let (x, y) = sc_pair(&nl[i], &nl[j]);
                let x = if x < 1.0 { 1.0 } else { x };
                let y = if y < 1.0 { 1.0 } else { y };
                s.push((x, y));
            }
        }
    }
    s
}
fn sortf(a: Pt, b: Pt) -> std::cmp::Ordering {
    a.0.partial_cmp(&b.0)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then(a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
}
fn compute_scale_xy(aarr: &mut [Pt]) -> Pt {
    let m = aarr.len();
    aarr[0] = (1.0, f64::INFINITY);
    if m > 1 {
        crate::common::sort::sort_by(&mut aarr[1..], &mut |a, b| sortf(*a, *b));
    }
    let mut barr = vec![(0.0f64, 0.0f64); m];
    barr[m - 1] = (aarr[m - 1].0, 1.0);
    if m > 1 {
        let mut k = m - 2;
        loop {
            barr[k] = (aarr[k].0, aarr[k + 1].1.max(barr[k + 1].1));
            if k == 0 {
                break;
            }
            if k == 0 {
                break;
            }
            k -= 1;
        }
    }
    let mut best = 0usize;
    let mut bestcost = f64::INFINITY;
    for k in 0..m {
        let cost = barr[k].0 * barr[k].1;
        if cost < bestcost {
            bestcost = cost;
            best = k;
        }
    }
    debug_assert!(bestcost < f64::INFINITY);
    barr[best]
}
fn compute_scale(aarr: &[Pt]) -> f64 {
    let mut sc = 0.0f64;
    for p in &aarr[1..] {
        let v = p.0.min(p.1);
        if v > sc {
            sc = v;
        }
    }
    sc
}
pub fn sc_adjust(nodes: &[AdjustNode], positions: &mut [Pt], margin: Expand, equal: i32) -> bool {
    let nnodes = nodes.len();
    let mut nlist: Vec<ScInfo> = Vec::with_capacity(nnodes);
    let margin = if margin.do_add {
        Expand {
            x: ps2inch(margin.x),
            y: ps2inch(margin.y),
            do_add: true,
        }
    } else {
        margin
    };
    for (n, p) in nodes.iter().zip(positions.iter()) {
        let (w2, h2) = if margin.do_add {
            (n.width_in / 2.0 + margin.x, n.height_in / 2.0 + margin.y)
        } else {
            (margin.x * n.width_in / 2.0, margin.y * n.height_in / 2.0)
        };
        let bb = ((p.0 - w2, p.1 - h2), (p.0 + w2, p.1 + h2));
        nlist.push(ScInfo {
            pos: *p,
            bb,
            wd2: w2,
            ht2: h2,
        });
    }
    let s: Pt;
    if equal < 0 {
        let c = compress(&nlist);
        if c == 0.0 {
            return false;
        }
        s = (c, c);
    } else {
        let mut aarr = mk_overlap_set(&nlist);
        if aarr.len() == 1 {
            return false;
        }
        if equal != 0 {
            let c = compute_scale(&aarr);
            s = (c, c);
        } else {
            s = compute_scale_xy(&mut aarr);
        }
    }
    for (i, p) in nlist.iter().enumerate() {
        positions[i] = (s.0 * p.pos.0, s.1 * p.pos.1);
    }
    true
}
#[derive(Clone, Copy, Default)]
pub struct PrismInput<'a> {
    pub edges: &'a [(usize, usize, f64)],
    pub overlap_shrink: bool,
}
pub(crate) fn prism_edge_weight(g: &crate::cgraph::model::Graph, e: usize) -> f64 {
    if g.attr_def(&[], crate::cgraph::model::AttrCat::Edge, "weight")
        .is_none()
    {
        return 1.0;
    }
    let raw = g.edge_attr(&[], e, "weight").unwrap_or("");
    crate::common::strconv::c_strtod(raw)
        .filter(|&(_, used)| used >= 1)
        .map(|(v, _)| v)
        .unwrap_or(1.0)
}
pub fn prism_adjust(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    am: &AdjustData,
    attr: &AdjustAttrs<'_>,
    edges: &[(usize, usize, f64)],
    overlap_shrink: bool,
    rng: &mut GlibcRand,
) {
    let n = nodes.len();
    if n == 0 {
        return;
    }
    let sep = sep_factor(attr.sep, attr.esep);
    let (px, py) = if sep.do_add {
        (ps2inch(sep.x), ps2inch(sep.y))
    } else {
        (ps2inch(DFLT_MARGIN), ps2inch(DFLT_MARGIN))
    };
    let mut sizes = Vec::with_capacity(n * 2);
    for node in nodes {
        sizes.push(node.width_in * 0.5 + px);
        sizes.push(node.height_in * 0.5 + py);
    }
    let mut pos = Vec::with_capacity(n * 2);
    for p in positions.iter() {
        pos.push(p.0);
        pos.push(p.1);
    }
    crate::layout::neato::overlap::prism_adjust(
        n,
        edges,
        &sizes,
        &mut pos,
        am.value,
        am.scaling,
        overlap_shrink,
        rng,
    );
    for i in 0..n {
        positions[i] = (pos[i * 2], pos[i * 2 + 1]);
    }
}
pub fn remove_overlap_with(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    am: &AdjustData,
    attr: &AdjustAttrs<'_>,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    let mut rng = GlibcRand::default();
    remove_overlap_with_rng(nodes, positions, am, attr, &mut rng, diag)
}
pub fn remove_overlap_with_rng(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    am: &AdjustData,
    attr: &AdjustAttrs<'_>,
    rng: &mut GlibcRand,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    if nodes.len() < 2 {
        return Ok(false);
    }
    let mut nret = 0;
    if let Some(phi) = angle_set(attr.normalize) {
        if normalize(positions, attr.first_out_edge, phi) {
            nret += 1;
        }
    }
    if simple_scale(positions, attr.scale) {
        nret += 1;
    }
    if am.mode == AdjustMode::None {
        return Ok(nret != 0);
    }
    if am.mode > AdjustMode::Scale {
        let ret = match am.mode {
            AdjustMode::NScale => sc_adjust(nodes, positions, sep_factor(attr.sep, attr.esep), 1),
            AdjustMode::ScaleXY => sc_adjust(nodes, positions, sep_factor(attr.sep, attr.esep), 0),
            AdjustMode::Compress => {
                sc_adjust(nodes, positions, sep_factor(attr.sep, attr.esep), -1)
            }
            AdjustMode::POrthoYx
            | AdjustMode::POrtho
            | AdjustMode::POrthoxy
            | AdjustMode::POrthoyx
            | AdjustMode::OrthoYx
            | AdjustMode::Ortho
            | AdjustMode::Orthoxy
            | AdjustMode::Orthoyx => {
                let no_edge = |_: usize, _: usize| false;
                let has_edge = attr.has_edge.unwrap_or(&no_edge);
                let mode = match am.mode {
                    AdjustMode::Ortho => super::constraint::Mode::Ortho,
                    AdjustMode::OrthoYx => super::constraint::Mode::OrthoYx,
                    AdjustMode::Orthoxy => super::constraint::Mode::Orthoxy,
                    AdjustMode::Orthoyx => super::constraint::Mode::Orthoyx,
                    AdjustMode::POrtho => super::constraint::Mode::POrtho,
                    AdjustMode::POrthoYx => super::constraint::Mode::POrthoYx,
                    AdjustMode::POrthoxy => super::constraint::Mode::POrthoxy,
                    _ => super::constraint::Mode::POrthoyx,
                };
                let margin = sep_factor(attr.sep, attr.esep);
                let mut lctx = crate::layout::LayoutCtx::default();
                super::constraint::c_adjust(nodes, positions, &margin, mode, has_edge, &mut lctx);
                for d in lctx.diagnostics.iter() {
                    diag.push((d.level, d.text.clone()));
                }
                false
            }
            AdjustMode::Vpsc => {
                super::vpsc::vpsc_adjust(nodes, positions, &sep_factor(attr.sep, attr.esep));
                false
            }
            AdjustMode::Ipsep => {
                return Ok(nret != 0);
            }
            AdjustMode::Prism => {
                if let Some(p) = attr.prism {
                    prism_adjust(nodes, positions, am, attr, p.edges, p.overlap_shrink, rng);
                }
                return Ok(nret != 0);
            }
            AdjustMode::None | AdjustMode::Vor | AdjustMode::Scale => {
                unreachable!("the > AM_SCALE gate excludes these")
            }
        };
        return Ok(nret != 0 || ret);
    }
    let mut infos = match make_info(nodes, positions, sep_factor(attr.sep, attr.esep)) {
        Ok(i) => i,
        Err(()) => return Ok(nret != 0),
    };
    let mut geom = VoronoiGeom {
        nsites: nodes.len(),
        ..VoronoiGeom::default()
    };
    geom.geominit();
    chk_bound_box(&mut geom, &infos, attr.voro_margin);
    let ret = if am.mode == AdjustMode::Scale {
        s_adjust(&mut infos)
    } else {
        v_adjust(&mut geom, &mut infos)
    };
    if ret {
        update_graph(&infos, positions);
    }
    Ok(ret || nret != 0)
}
pub fn remove_overlap_as(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    flag: Option<&str>,
    attr: &AdjustAttrs<'_>,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    let mut rng = GlibcRand::default();
    remove_overlap_as_rng(nodes, positions, flag, attr, &mut rng, diag)
}
pub fn remove_overlap_as_rng(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    flag: Option<&str>,
    attr: &AdjustAttrs<'_>,
    rng: &mut GlibcRand,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    if nodes.len() < 2 {
        return Ok(false);
    }
    let am = get_adjust_mode(flag, diag);
    remove_overlap_with_rng(nodes, positions, &am, attr, rng, diag)
}
pub fn adjust_nodes(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    overlap: Option<&str>,
    attr: &AdjustAttrs,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    let mut rng = GlibcRand::default();
    adjust_nodes_rng(nodes, positions, overlap, attr, &mut rng, diag)
}
pub fn adjust_nodes_scaled(
    g: &crate::cgraph::model::Graph,
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    overlap: Option<&str>,
    attr: &AdjustAttrs,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    if nodes.len() < 2 {
        return Ok(false);
    }
    let am = get_adjust_mode_scaled(g, overlap, diag);
    let mut rng = GlibcRand::default();
    remove_overlap_with_rng(nodes, positions, &am, attr, &mut rng, diag)
}
pub fn adjust_nodes_rng(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    overlap: Option<&str>,
    attr: &AdjustAttrs,
    rng: &mut GlibcRand,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    remove_overlap_as_rng(nodes, positions, overlap, attr, rng, diag)
}
#[derive(Clone, Default)]
pub struct AdjustAttrs<'a> {
    pub normalize: Option<&'a str>,
    pub scale: Option<&'a str>,
    pub sep: Option<&'a str>,
    pub esep: Option<&'a str>,
    pub voro_margin: Option<&'a str>,
    pub first_out_edge: Option<(usize, usize)>,
    pub has_edge: Option<&'a dyn Fn(usize, usize) -> bool>,
    pub prism: Option<PrismInput<'a>>,
}
use crate::common::iter::IteratorExt as _;
