//! The overlap-adjustment family — `lib/neatogen/adjust.c` as THIS build
//! compiles it (HAVE_GTS undef, config.h:123, so `overlap=false` is
//! AM_VOR — probe A8/A9) plus `scAdjust` from `lib/neatogen/constraint.c`.
//! Design §5 item 5; spec `docs/specs/allium/adjust-overlap.allium` (the
//! review-time contract) and its controller rulings of 2026-10-03.
//!
//! Rulings honored here:
//! * the AM_PRISM row is print-NULL in this build, so a prism match takes
//!   the warning branch and REBINDS the row to `adjustMode[1]` (am_vor)
//!   before mode/print are copied (adjust.c:826-832) — the prism suffix
//!   parsing and the AM_PRISM dispatch case are dead code and NOT ported
//!   (ruling 4); the warn+fallthrough-to-AM_VOR is;
//! * `overlap=vpsc`/`overlap=ipsep` and the eight ortho/portho modes are
//!   LIVE dispatch targets in C (IPSEPCOLA defined, config.h:258).  The
//!   ortho family runs the constraint solver (`constraint.rs`), `vpsc` runs
//!   the block solver (`vpsc.rs`), and `ipsep` keeps W1 ruling 6's faithful
//!   no-solver arm — its constraint pass lives in the layout (`mode=ipsep`),
//!   which is still a boundary; a corpus pin proves no accepted file reaches
//!   those;
//! * the Verbose traces are the documented-unported channel (ruling 5);
//! * simpleScale's defined-but-unparseable `scale` (adjust.c:878/:880 read
//!   uninitialized stack doubles) is a NO-OP here — PROBED (ruling 4's
//!   decision procedure, 2026-10-03): `scale=banana`, `scale=` and no
//!   attribute produce byte-identical pages on neato and twopi across runs
//!   (and scale=0/scale=1 take the same no-op returns), so the sanctioned
//!   reading reproduces the observed bytes exactly.
//!
//! The oracle is `cross-validate/c_harness/adjust_probe.c` (links the
//! reference build's own adjust.o/voronoi.o/poly.o/constraint.o and prints
//! the post-adjust positions); `graphviz/tests/adjust_c.rs` bit-compares
//! this module against it.

use crate::layout::neato::poly::{make_add_poly, make_poly, poly_overlap, NodeShape, Poly};
use crate::layout::neato::voronoi::{voronoi, Site, VoronoiGeom, Vstate};

pub(crate) type Pt = (f64, f64);

/// adjust.h:24 — `DFLT_MARGIN` (points).
pub const DFLT_MARGIN: f64 = 4.0;
/// adjust.c:45 — the default esep/sep factor.
const SEPFACT: f64 = 0.8;
/// adjust.c:47-49 — the bounding-box growth per stalled pass.
const INCR: f64 = 0.05;
/// adjust.c:868 — `ISZERO`.
fn iszero(d: f64) -> bool {
    d.abs() < 0.000000001
}

/// adjust.h:26-32 — `adjust_mode`.  THE ENUM ORDER IS LOAD-BEARING:
/// `removeOverlapWith` gates its dispatch on `mode > AM_SCALE`
/// (adjust.c:915); numeric values in order 0..=16.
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

/// adjust.h:34-39 — `adjust_data`.
#[derive(Debug, Clone)]
pub struct AdjustData {
    pub mode: AdjustMode,
    /// the human label (getAdjustMode's `print`).
    pub print: &'static str,
    /// the prism iteration budget (dead in this build — see the module docs).
    pub value: i32,
    /// the prism overlap_scaling (dead here).
    pub scaling: f64,
}

impl Default for AdjustData {
    fn default() -> Self {
        AdjustData { mode: AdjustMode::None, print: "", value: 0, scaling: 0.0 }
    }
}

/// adjust.h:41-44 — `expand_t`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Expand {
    pub x: f64,
    pub y: f64,
    /// true = x/y are points (inches after the PS2INCH at the call sites).
    pub do_add: bool,
}

/// The node view the family reads (ND_pos/ND_width/ND_height/ND_clust/
/// shapeOf/ND_id/agnameof's "|edgelabel|" test) — creation order IS ND_id.
#[derive(Debug, Clone)]
pub struct AdjustNode {
    /// ND_pos (inches; the caller performed the PSinputscale division).
    pub pos: Pt,
    pub width_in: f64,
    pub height_in: f64,
    pub shape: NodeShape,
    pub is_cluster: bool,
    /// the "|edgelabel|" stand-in test (adjust.c:507-509).
    pub is_lnode: bool,
}

/// One lookup_t row (adjust.c:766-800) for THIS build: no GTS prism row,
/// the fallback prism row is print-NULL.
struct Row {
    mode: AdjustMode,
    attrib: &'static str,
    print: Option<&'static str>,
}

const ADJUST_MODE: &[Row] = &[
    Row { mode: AdjustMode::None, attrib: "", print: Some("none") },
    Row { mode: AdjustMode::Vor, attrib: "voronoi", print: Some("Voronoi") },
    Row { mode: AdjustMode::NScale, attrib: "scale", print: Some("scaling") },
    Row { mode: AdjustMode::Compress, attrib: "compress", print: Some("compress") },
    Row { mode: AdjustMode::Vpsc, attrib: "vpsc", print: Some("vpsc") },
    Row { mode: AdjustMode::Ipsep, attrib: "ipsep", print: Some("ipsep") },
    Row { mode: AdjustMode::Scale, attrib: "oscale", print: Some("old scaling") },
    Row { mode: AdjustMode::ScaleXY, attrib: "scalexy", print: Some("x and y scaling") },
    Row { mode: AdjustMode::Ortho, attrib: "ortho", print: Some("orthogonal constraints") },
    Row { mode: AdjustMode::OrthoYx, attrib: "ortho_yx", print: Some("orthogonal constraints") },
    Row { mode: AdjustMode::Orthoxy, attrib: "orthoxy", print: Some("xy orthogonal constraints") },
    Row { mode: AdjustMode::Orthoyx, attrib: "orthoyx", print: Some("yx orthogonal constraints") },
    Row { mode: AdjustMode::POrtho, attrib: "portho", print: Some("pseudo-orthogonal constraints") },
    Row { mode: AdjustMode::POrthoYx, attrib: "portho_yx", print: Some("pseudo-orthogonal constraints") },
    Row { mode: AdjustMode::POrthoxy, attrib: "porthoxy", print: Some("xy pseudo-orthogonal constraints") },
    Row { mode: AdjustMode::POrthoyx, attrib: "porthoyx", print: Some("yx pseudo-orthogonal constraints") },
    // the #if !(HAVE_GTS && SFDP) row (adjust.c:796-798) — print-NULL
    Row { mode: AdjustMode::Prism, attrib: "prism", print: None },
];

/// C `strcasecmp` == 0 over ASCII.
fn eq_ci(s: &str, spelling: &str) -> bool {
    s.len() == spelling.len()
        && s.bytes()
            .zip(spelling.bytes())
            .all(|(a, b)| a.to_ascii_lowercase() == b)
}

/// `mapBool` (utils.c:325-339, the exact-default reader — the port's
/// `dotinit::mapbool` spelling lives under the dot engine; this is the same
/// transcription, kept here because adjust is engine-shared).
fn map_bool(p: &str, dflt: bool) -> bool {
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

/// `getAdjustMode` (adjust.c:814-861) over the attribute value `s`
/// (`None` = the attribute is ABSENT — the caller's dflt spelling runs
/// first).  Diagnostics ride `diag` (the (level, text) records, agerr
/// shape).  The `attributes` closure reads graph attributes
/// (`overlap_scaling` for the dead prism arm — never called here, ruling 4).
pub fn get_adjust_mode(
    s: Option<&str>,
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
    } else {
        // the scan starts at adjustMode + 1 (adjust.c:815)
        let mut i = 1usize;
        while i < ADJUST_MODE.len() && !ADJUST_MODE[i].attrib.is_empty() {
            let ap = &ADJUST_MODE[i];
            let mut matches = eq_ci(s, ap.attrib);
            // "prism" takes parameters, so needs to match "prism.*"
            matches |= ap.mode == AdjustMode::Prism
                && s.len() >= ap.attrib.len()
                && s[..ap.attrib.len()].eq_ignore_ascii_case(ap.attrib);
            if matches {
                if ap.print.is_none() {
                    // adjust.c:827-830 — the unsupported warning + the ROW
                    // REBIND to adjustMode[1] (am_vor) before the copy
                    warn(
                        diag,
                        format!("Overlap value \"{}\" unsupported - ignored\n", ap.attrib),
                    );
                }
                let bound = if ap.print.is_none() { &ADJUST_MODE[1] } else { ap };
                dp.mode = bound.mode;
                dp.print = bound.print.unwrap_or("");
                // adjust.c:833-834's `if (ap->mode == AM_PRISM)
                // setPrismValues(...)` tests the ORIGINAL row; the rebound
                // row is am_vor so it cannot fire in this build (ruling 4)
                break;
            }
            i += 1;
        }
        if i >= ADJUST_MODE.len() || ADJUST_MODE[i].attrib.is_empty() {
            // the boolean fallback (adjust.c:839-856)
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
                dp.print = ADJUST_MODE[1].print.expect("Voronoi");
            }
        }
    }
    dp
}

/// `graphAdjustMode` (adjust.c:863-866): the attribute read once; an absent
/// attribute falls to the caller's dflt (None = NULL → "").
pub fn graph_adjust_mode(
    overlap_attr: Option<&str>,
    dflt: Option<&str>,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> AdjustData {
    get_adjust_mode(overlap_attr.or(dflt), diag)
}

/// `angleSet` (adjust.c:695-715): the `normalize` attribute's angle in
/// radians, `None` = not set (absent/empty/non-numeric-false).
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

/// `normalize` (adjust.c:722-764): move the first node to the origin, then
/// rotate so the first edge's direction matches `normalize`'s angle.
/// Mutates `positions`; returns whether anything moved.
pub fn normalize(positions: &mut [Pt], first_out_edge: Option<(usize, usize)>, phi: f64) -> bool {
    let Some(p0) = positions.first().copied() else {
        return false;
    };
    for p in positions.iter_mut() {
        *p = (p.0 - p0.0, p.1 - p0.1);
    }
    let ret = p0.0 != 0.0 || p0.1 != 0.0;
    // the first node (creation order) with an out-edge supplies the
    // reference edge (adjust.c:739-742); none → stop after the translation
    let Some((t, h)) = first_out_edge else {
        return ret;
    };
    // pos => ccw (adjust.c:746-748)
    let phi = phi
        - (positions[h].1 - positions[t].1).atan2(positions[h].0 - positions[t].0);
    if phi != 0.0 {
        let orig = positions[t];
        let cosv = phi.cos();
        let sinv = phi.sin();
        for p in positions.iter_mut() {
            let px = p.0 - orig.0;
            let py = p.1 - orig.1;
            *p = (px * cosv - py * sinv + orig.0, px * sinv + py * cosv + orig.1);
        }
        return true;
    }
    ret
}

/// `simpleScale` (adjust.c:870-892): the `scale` attribute's multiply.
/// PROBED (module docs): an unparseable/empty value is a no-op — C reads
/// uninitialized stack doubles there and every observed byte says no-op.
pub fn simple_scale(positions: &mut [Pt], scale: Option<&str>) -> bool {
    let Some(p) = scale else {
        return false;
    };
    // sscanf(p, "%lf,%lf", &sc.x, &sc.y) — the literal `,` grammar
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
    // sscanf matched nothing: C tests the untouched stack doubles — the
    // PROBED no-op (module docs)
    false
}

/// C `sscanf("%lf,%lf")`: the literal comma matches that exact byte;
/// returns (x, y, count) with count 1 or 2.
fn sscanf_two(s: &str) -> Option<(f64, f64, usize)> {
    let (x, used) = crate::common::strconv::c_strtod(s)?;
    let rest = &s[used..];
    // %lf,%lf: the comma must be the next byte for the second conversion
    if let Some(rest) = rest.strip_prefix(',') {
        if let Some((y, _)) = crate::common::strconv::c_strtod(rest) {
            return Some((x, y, 2));
        }
    }
    Some((x, 0.0, 1))
}

/// `parseFactor` (adjust.c:1009-1043).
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
    // sscanf(s, "%lf,%lf", &x, &y)
    let (x, used) = crate::common::strconv::c_strtod(rest)?;
    let rest = &rest[used..];
    let y = match rest.strip_prefix(',') {
        Some(r) => match crate::common::strconv::c_strtod(r) {
            Some((y, _)) => y,
            None => {
                // i == 1: y = x
                x
            }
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

/// `sepFactor` (adjust.c:1045-1063): `sep` first (sepfact 1, dflt 0), then
/// `esep` (sepfact SEPFACT, dflt DFLT_MARGIN), else the additive default.
pub fn sep_factor(sep: Option<&str>, esep: Option<&str>) -> Expand {
    let pmargin = match sep {
        Some(m) => parse_factor(m, 1.0, 0.0),
        None => None,
    }
    .or_else(|| match esep {
        Some(m) => parse_factor(m, SEPFACT, DFLT_MARGIN),
        None => None,
    })
    .unwrap_or(Expand { x: DFLT_MARGIN, y: DFLT_MARGIN, do_add: true });
    pmargin
}
/// `esepFactor` (adjust.c:1070-1089): the mirrored reader.
pub fn esep_factor(sep: Option<&str>, esep: Option<&str>) -> Expand {
    match esep
        .and_then(|m| parse_factor(m, 1.0, 0.0))
        .or_else(|| sep.and_then(|m| parse_factor(m, 1.0 / SEPFACT, SEPFACT * DFLT_MARGIN)))
    {
        Some(p) => p,
        None => Expand { x: SEPFACT * DFLT_MARGIN, y: SEPFACT * DFLT_MARGIN, do_add: true },
    }
}

/// `getSizes` (adjust.c:512-537): the per-node half sizes (inches) indexed
/// by ND_id * 2; `want_elabels` collects the "|edgelabel|" stand-ins in
/// creation order.  Returns (sizes, elabels).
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

// ------------------------------------------------------- the Voronoi path

/// `makeInfo` (adjust.c:122-161): the per-node site/polygon tables.
/// Returns Err on the unknown-shape makePoly failure (adjust.c:148-152).
fn make_info(
    nodes: &[AdjustNode],
    positions: &[Pt],
    pmargin: Expand,
) -> Result<Vec<InfoRow>, ()> {
    let mut infos = Vec::with_capacity(nodes.len());
    let poly_add = pmargin.do_add;
    // we need inches for makeAddPoly (adjust.c:137-139)
    let (mx, my) = if poly_add {
        (ps2inch(pmargin.x), ps2inch(pmargin.y))
    } else {
        (pmargin.x, pmargin.y)
    };
    for (i, n) in nodes.iter().enumerate() {
        let mut row = InfoRow::default();
        // ip->site.coord = ND_pos(node) (adjust.c:142-143): the CURRENT
        // position, after normalize/simpleScale have already written it
        row.site.coord = positions[i];
        let ok = if poly_add {
            make_add_poly(&mut row.poly, &n.shape, n.is_cluster, n.width_in, n.height_in, mx, my)
        } else {
            make_poly(&mut row.poly, &n.shape, n.is_cluster, n.width_in, n.height_in, mx, my)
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

/// The driver's per-node row: the C `Info_t` (`site` + `poly` + `overlaps`
/// + the voronoi `verts`).
#[derive(Debug, Clone, Default)]
pub struct InfoRow {
    pub site: Site,
    pub poly: Poly,
    pub overlaps: bool,
    /// the sorted voronoi polygon (C's `verts`/`n_verts`).
    pub verts: Vec<Pt>,
}

fn ps2inch(v: f64) -> f64 {
    v / 72.0
}

/// `chkBoundBox` (adjust.c:88-119).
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
    // adjust.c:109-110 — the voro_margin attribute, atof, default 0.05
    let margin = match voro_margin {
        Some(m) if !m.is_empty() => crate::common::strconv::c_strtod(m).map(|(v, _)| v).unwrap_or(0.0),
        _ => 0.05,
    };
    let ydelta = margin * (y_max - y_min);
    let xdelta = margin * (x_max - x_min);
    geom.set_bound_box((x_min - xdelta, y_min - ydelta), (x_max + xdelta, y_max + ydelta));
}

/// `scomp` (adjust.c:164-177) — the site sort key (y, then x).
fn scomp(a: Pt, b: Pt) -> std::cmp::Ordering {
    a.1.partial_cmp(&b.1)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then(a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
}

/// `sortSites` (adjust.c:180-198) + `geomUpdate`'s ranges (adjust.c:200-216).
/// Returns the site indices sorted by `scomp` (y, then x).  TIE ORDER under
/// equal (y, x) is a PORT CHOICE: C's `qsort` is an introsort (unstable
/// since glibc 2.37, order unspecified before that), so the port's stable
/// sort keeps creation order for ties; any observed tie is probe-pinned
/// before it gates bytes (S4).
fn sort_sites(infos: &[InfoRow]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..infos.len()).collect();
    order.sort_by(|&a, &b| scomp(infos[a].site.coord, infos[b].site.coord));
    order
}

/// `rmEquality` (adjust.c:227-270): perturb coincident positions apart.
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
        // find the first node kp with a position different from ip
        let mut cnt = 2;
        let mut kp = jp + 1;
        while kp < n
            && infos[order[kp]].site.coord.0 == infos[order[ip]].site.coord.0
            && infos[order[kp]].site.coord.1 == infos[order[ip]].site.coord.1
        {
            cnt += 1;
            kp += 1;
        }
        // If the next node exists and is on the same line (adjust.c:251-257)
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
            // nothing is to the right (adjust.c:258-267)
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

/// `countOverlap` (adjust.c:273-294): the pairwise polygon test count.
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

/// `increaseBoundBox` (adjust.c:296-309).
fn increase_bound_box(geom: &mut VoronoiGeom) {
    let ll = (geom.pxmin, geom.pymin);
    let ur = (geom.pxmax, geom.pymax);
    let ydelta = INCR * (ur.1 - ll.1);
    let xdelta = INCR * (ur.0 - ll.0);
    geom.set_bound_box((ll.0 - xdelta, ll.1 - ydelta), (ur.0 + xdelta, ur.1 + ydelta));
}

/// `areaOf` (adjust.c:312-315) + `centroidOf` (:320-324).
fn area_of(a: Pt, b: Pt, c: Pt) -> f64 {
    (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1)).abs() / 2.0
}

/// `newpos` (adjust.c:329-350): the voronoi polygon's area-weighted
/// centroid.
fn newpos(ip: &mut InfoRow) {
    if ip.verts.is_empty() {
        // C reads verts[0] unconditionally: a site with no vertices has no
        // polygon (its window corner went elsewhere).  C would read
        // verts[0] of the NULL array — unreachable for a windowed site
        // (addCorners guarantees the nearest site per corner); the port's
        // guard is the documented UB-corner translation (DEV-009 class).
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
        // C's centroidOf computes the centroid FIRST (centroidOf
        // adjust.c:320-324: *x = (a.x + b.x + c.x) / 3) and THEN scales —
        // (area * sum) / 3 is a different IEEE result; keep C's order
        let x = (anchor.0 + p.0 + q.0) / 3.0;
        let y = (anchor.1 + p.1 + q.1) / 3.0;
        cx += area * x;
        cy += area * y;
        total_area += area;
    }
    ip.site.coord.0 = cx / total_area;
    ip.site.coord.1 = cy / total_area;
}

/// `addCorners` (adjust.c:355-394).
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
    // addVertex(&sws->site, …) — the sitenbr routes into the info row
    let sw_site = infos[sws].site;
    let se_site = infos[ses].site;
    let nw_site = infos[nws].site;
    let ne_site = infos[nes].site;
    add_vertex_into(st, infos, sw_site, sw);
    add_vertex_into(st, infos, se_site, se);
    add_vertex_into(st, infos, nw_site, nw);
    add_vertex_into(st, infos, ne_site, ne);
}

/// `addVertex` (info.c:81-107) into the info row the SITE indexes.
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

/// info.c:32-79's `compare` — the voronoi module hosts the single copy and
/// the adjust driver's addVertex path reads it.
fn voro_compare(o: Pt, p: Pt, q: Pt) -> i32 {
    crate::layout::neato::voronoi::compare(o, p, q)
}

/// `newPos` (adjust.c:406-413).
fn new_pos(st: &mut Vstate, infos: &mut [InfoRow], do_all: bool) {
    add_corners(st, infos);
    for ip in infos.iter_mut() {
        if do_all || ip.overlaps {
            newpos(ip);
        }
    }
}

/// `rePos` (adjust.c:462-470).
fn re_pos(infos: &mut [InfoRow]) {
    let f = 1.0 + INCR;
    for ip in infos.iter_mut() {
        ip.site.coord.0 *= f;
        ip.site.coord.1 *= f;
    }
}

/// `updateGraph` (adjust.c:498-505).
fn update_graph(infos: &[InfoRow], positions: &mut [Pt]) {
    for (i, ip) in infos.iter().enumerate() {
        positions[i] = ip.site.coord;
    }
}

/// The sweep-bound voronoi call: builds the site arena from the infos and
/// writes the vertices back.
fn run_voronoi(geom: &VoronoiGeom, infos: &mut [InfoRow], order: &[usize]) {
    let mut st = Vstate::default();
    st.geom = geom.clone();
    st.infos = infos
        .iter()
        .map(|i| crate::layout::neato::voronoi::Info {
            site: i.site,
            overlaps: i.overlaps,
            verts: Vec::new(),
        })
        .collect();
    // the sites: node sites in SITED order (nextOne walks the sorted array)
    for &i in order {
        st.sites.push(Site { coord: infos[i].site.coord, sitenbr: i });
    }
    // BUT: the sweep's addVertex routes by s->sitenbr into nodeInfo[sitenbr]
    // and the sites are pushed in nextOne order — the C site array holds
    // POINTERS to the nodeInfo sites in sorted order, with sitenbr = the
    // node index.  Reproduce: sites in sorted order, each carrying its node
    // index as sitenbr.  Also geominit's nsites:
    st.geom.nsites = infos.len();
    st.geom.geominit();
    // the infos' verts reset (sortSites, adjust.c:188-190)
    for info in infos.iter_mut() {
        info.verts.clear();
    }
    let mut idx = 0usize;
    {
        // nextOne (adjust.c:218-224) walks the SORTED site array — the port's
        // arena positions are the walk order (sites were pushed in `order`)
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

/// `vAdjust` (adjust.c:415-460): the Voronoi overlap removal.  Mutates the
/// infos' sites; returns whether anything moved.
fn v_adjust(geom: &mut VoronoiGeom, infos: &mut [InfoRow]) -> bool {
    let mut overlap_cnt = count_overlap(infos);
    if overlap_cnt == 0 {
        return false; // adjust.c:422-423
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
            break; // adjust.c:432-434
        }
        if cnt >= overlap_cnt {
            bad_level += 1;
        } else {
            bad_level = 0;
        }
        overlap_cnt = cnt;
        // the switch (adjust.c:441-450): every pass moves ALL nodes; a
        // non-shrinking pass grows the window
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

/// `sAdjust` (adjust.c:472-495): the scale blow-up.
fn s_adjust(infos: &mut [InfoRow]) -> bool {
    let overlap_cnt = count_overlap(infos);
    if overlap_cnt == 0 {
        return false; // adjust.c:477-479
    }
    let order = sort_sites(infos);
    rm_equality(infos, &order);
    loop {
        re_pos(infos);
        let cnt = count_overlap(infos);
        if cnt == 0 {
            break; // adjust.c:485-488
        }
    }
    true
}

/// `geomUpdate` (adjust.c:200-216) — the ranges over the (already sorted)
/// site array.
fn geom_update(geom: &mut VoronoiGeom, infos: &[InfoRow], order: &[usize]) {
    geom.xmin = f64::MAX;
    geom.xmax = -f64::MAX;
    // the C: `ymin = st->sites[0]->coord.y; ymax = st->sites[n-1]->coord.y`
    // — the SORTED order's first/last (the y extremes by the sort), NOT a
    // min/max scan over y
    for &i in order {
        geom.xmin = geom.xmin.min(infos[i].site.coord.0);
        geom.xmax = geom.xmax.max(infos[i].site.coord.0);
    }
    geom.ymin = infos[order[0]].site.coord.1;
    geom.ymax = infos[order[order.len() - 1]].site.coord.1;
    geom.deltax = geom.xmax - geom.xmin;
}

/// A throwaway sweep state for `newPos`'s addCorners (the window rides the
/// geom; the arenas are not read by addCorners).
fn mk_vstate(geom: &VoronoiGeom) -> Vstate {
    Vstate { geom: geom.clone(), ..Vstate::default() }
}

// ------------------------------------------------------------- scAdjust

/// `compress` (constraint.c:628-660).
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

/// `OVERLAP` (geom.h:48).
fn overlap_bb(b0: &(Pt, Pt), b1: &(Pt, Pt)) -> bool {
    b0.1.0 >= b1.0.0 && b1.1.0 >= b0.0.0 && b0.1.1 >= b1.0.1 && b1.1.1 >= b0.0.1
}

/// constraint.c:605-611 — the scAdjust node record (`info`; bb is a plain
/// boxf — the POINTS/SCALE integer machinery belongs to cAdjust's nitem,
/// constraint.c:483-494).
struct ScInfo {
    pos: Pt,
    bb: (Pt, Pt),
    wd2: f64,
    ht2: f64,
}

/// `mkOverlapSet` (constraint.c:662-699): the overlap ratios, first entry
/// the {0, 0} seed.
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

/// `sortf` (constraint.c:613-626) — the pointf (x, y) order.
fn sortf(a: Pt, b: Pt) -> std::cmp::Ordering {
    a.0.partial_cmp(&b.0)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then(a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
}

/// `computeScaleXY` (constraint.c:701-738).  The `qsort(aarr+1, …, sortf)`
/// tie order under equal (x, y) is a PORT CHOICE (stable sort, creation
/// order) — C's introsort is unstable there (S4); the overlap ratios are
/// distinct for real layouts, so ties are probe-pinned before gating.
fn compute_scale_xy(aarr: &mut [Pt]) -> Pt {
    let m = aarr.len();
    aarr[0] = (1.0, f64::INFINITY);
    if m > 1 {
        aarr[1..].sort_by(|a, b| sortf(*a, *b));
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

/// `computeScale` (constraint.c:740-753).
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

/// `scAdjust` (constraint.c:764-838): the three scale regimes.
/// `equal` > 0 uniform remove-overlap, 0 per-axis remove-overlap, < 0
/// compress.  Mutates `positions`; returns whether anything moved.
pub fn sc_adjust(nodes: &[AdjustNode], positions: &mut [Pt], margin: Expand, equal: i32) -> bool {
    let nnodes = nodes.len();
    let mut nlist: Vec<ScInfo> = Vec::with_capacity(nnodes);
    // the margin conversion (constraint.c:773-778)
    let margin = if margin.do_add {
        Expand { x: ps2inch(margin.x), y: ps2inch(margin.y), do_add: true }
    } else {
        margin
    };
    for (n, p) in nodes.iter().zip(positions.iter()) {
        let (w2, h2) = if margin.do_add {
            (n.width_in / 2.0 + margin.x, n.height_in / 2.0 + margin.y)
        } else {
            (margin.x * n.width_in / 2.0, margin.y * n.height_in / 2.0)
        };
        // constraint.c:786-798 — plain boxf doubles around the position
        let bb = ((p.0 - w2, p.1 - h2), (p.0 + w2, p.1 + h2));
        nlist.push(ScInfo { pos: *p, bb, wd2: w2, ht2: h2 });
    }

    let s: Pt;
    if equal < 0 {
        let c = compress(&nlist);
        if c == 0.0 {
            return false; // overlaps exist (constraint.c:803-808)
        }
        s = (c, c);
    } else {
        let mut aarr = mk_overlap_set(&nlist);
        if aarr.len() == 1 {
            return false; // no overlaps (constraint.c:812-818)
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

/// `removeOverlapWith` (adjust.c:898-982): the dispatcher.
/// `nodes` is creation order; `positions` the ND_pos rows (mutated in
/// place); `attr` carries the graph attributes the arms read.  Diagnostics
/// ride `diag`.  The ortho family and `vpsc` solve; `ipsep` is the faithful
/// no-solver arm (its layout-time constraint pass is the boundary).
pub fn remove_overlap_with(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    am: &AdjustData,
    attr: &AdjustAttrs<'_>,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    // the dispatcher raises no diagnostics itself: the mode resolution
    // (get_adjust_mode/graphAdjustMode) owns the two warnings, and the
    // `Unhandled adjust option` default (adjust.c:951-954) is unreachable in
    // this build (spec DispatchGateAndArms)
    if nodes.len() < 2 {
        return Ok(false); // adjust.c:903-904
    }
    // normalize + simpleScale run before the mode is consulted (:905-907)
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
    // the Verbose trace (:912-913) is the documented-unported channel
    if am.mode > AdjustMode::Scale {
        let ret = match am.mode {
            AdjustMode::NScale => sc_adjust(nodes, positions, sep_factor(attr.sep, attr.esep), 1),
            AdjustMode::ScaleXY => sc_adjust(nodes, positions, sep_factor(attr.sep, attr.esep), 0),
            AdjustMode::Compress => sc_adjust(nodes, positions, sep_factor(attr.sep, attr.esep), -1),
            AdjustMode::POrthoYx
            | AdjustMode::POrtho
            | AdjustMode::POrthoxy
            | AdjustMode::POrthoyx
            | AdjustMode::OrthoYx
            | AdjustMode::Ortho
            | AdjustMode::Orthoxy
            | AdjustMode::Orthoyx => {
                // cAdjust (constraint.c:536-616): the constraint-graph
                // solver, `ret` hard-set 0 (adjust.c:923-932)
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
                // C hard-sets `ret = 0` here (adjust.c:923-932): the solver
                // reports movement through ND_pos only, so `didAdjust` — and
                // with it the root-label unset and `freeEdgeInfo` — stays 0
                // unless normalize/simpleScale moved something.
                false
            }
            AdjustMode::Vpsc => {
                // vpscAdjust (adjust.c:637-692): the VPSC block solver over
                // the float coordinate view; C's return value is 0
                super::vpsc::vpsc_adjust(nodes, positions, &sep_factor(attr.sep, attr.esep));
                false
            }
            AdjustMode::Ipsep => {
                // adjust.c:943-946 — the faithful `return nret` no-solver
                // arm ("handled during layout"): the layout-time handler is
                // the MODE_IPSEP majorization arm (W5b), and W5cBoundary-
                // Standing pins the arm's observable behavior — no solver,
                // no movement — exactly what the C does when the mode=
                // ipsep constraint pass is excluded.  NOT a boundary: the
                // run renders (the neato_c pin9 re-pin through the live
                // engine).
                return Ok(nret != 0);
            }
            AdjustMode::Prism => {
                // compiled out in this build (:937-942); unreachable (the
                // mode resolution redirects prism to am_vor)
                return Ok(nret != 0);
            }
            AdjustMode::None | AdjustMode::Vor | AdjustMode::Scale => {
                unreachable!("the > AM_SCALE gate excludes these")
            }
        };
        return Ok(nret != 0 || ret);
    }

    // the Voronoi-stack path (:960-981)
    let mut infos = match make_info(nodes, positions, sep_factor(attr.sep, attr.esep)) {
        Ok(i) => i,
        Err(()) => return Ok(nret != 0), // makeInfo failed (:961-964)
    };
    let mut geom = VoronoiGeom { nsites: nodes.len(), ..VoronoiGeom::default() };
    geom.geominit(); // makeInfo's call (adjust.c:127)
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

/// `removeOverlapAs` (adjust.c:985-994): resolve `flag` then dispatch.
pub fn remove_overlap_as(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    flag: Option<&str>,
    attr: &AdjustAttrs<'_>,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    if nodes.len() < 2 {
        return Ok(false);
    }
    let am = get_adjust_mode(flag, diag);
    remove_overlap_with(nodes, positions, &am, attr, diag)
}

/// `adjustNodes` (adjust.c:999-1002): the graph's `overlap` attribute.
pub fn adjust_nodes(
    nodes: &[AdjustNode],
    positions: &mut [Pt],
    overlap: Option<&str>,
    attr: &AdjustAttrs,
    diag: &mut Vec<(crate::layout::DiagLevel, String)>,
) -> Result<bool, crate::layout::LayoutFailure> {
    let _ = diag; // the mode resolution inside remove_overlap_as owns it
    remove_overlap_as(nodes, positions, overlap, attr, diag)
}

/// The graph attributes the family reads (adjust.c:699/:864/:876/:1051/
/// :1053/:810/:109 + the first out-edge normalize reads).
#[derive(Clone, Default)]
pub struct AdjustAttrs<'a> {
    pub normalize: Option<&'a str>,
    pub scale: Option<&'a str>,
    pub sep: Option<&'a str>,
    pub esep: Option<&'a str>,
    pub voro_margin: Option<&'a str>,
    /// the first node-with-out-edge's (tail, head) — normalize's reference
    /// edge (adjust.c:739-742).
    pub first_out_edge: Option<(usize, usize)>,
    /// `agfindedge(g, p->np, nxp->np)` for two ROW indices (constraint.c:242):
    /// the caller owns the row->node map, and an undirected graph matches
    /// either direction.  `None` = no real-edge boost (only the `portho*`
    /// modes read it).
    pub has_edge: Option<&'a dyn Fn(usize, usize) -> bool>,
}
