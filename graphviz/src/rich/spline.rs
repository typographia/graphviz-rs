//! Edge geometry — port of `lib/common/splines.c` (`clip_and_install`,
//! `bezier_clip`, `shape_clip`, `edgeMidpoint`, `polylineMidpoint`,
//! `selfRight`), `lib/common/routespl.c`'s `makeStraightEdges`,
//! `lib/common/arrows.c` (`arrow_flags`, `arrow_length`, the arrow clips and
//! `arrow_type_normal`), and `lib/common/emit.c`'s `update_bb_bz`.
//!
//! The nop engines route with `EDGETYPE_LINE` (`neato_init_graph`'s
//! `setEdgeType`), so every non-self edge is a straight 4-point Bézier clipped
//! to the endpoint shapes; the arrow clips then trim the curve and the arrow
//! is drawn at the node boundary.  Only the `normal` arrow type is ported (the
//! corpus' default head); the other types need `arrow_match_name`'s attribute
//! grammar and are an M0 boundary.

use super::shape::{NodeDims, PolyInfo};

pub type Pt = (f64, f64);

pub const ARR_TYPE_NONE: u32 = 0;
/// C: `ARR_TYPE_NORM` — the one arrow shape this port draws.
pub const ARR_TYPE_NORM: u32 = 1;
/// arrows.c:39-46 — the remaining arrow types (recognized by the name grammar
/// so the guard can name what it refuses).
const ARR_TYPE_CROW: u32 = 2;
const ARR_TYPE_TEE: u32 = 3;
const ARR_TYPE_BOX: u32 = 4;
const ARR_TYPE_DIAMOND: u32 = 5;
const ARR_TYPE_DOT: u32 = 6;
const ARR_TYPE_CURVE: u32 = 7;
const ARR_TYPE_GAP: u32 = 8;
const ARR_MOD_OPEN: u32 = 1 << 4;
const ARR_MOD_INV: u32 = 1 << 5;
const ARR_MOD_LEFT: u32 = 1 << 6;
const ARR_MOD_RIGHT: u32 = 1 << 7;

/// C: `ARROW_LENGTH` (arrows.c).
pub const ARROW_LENGTH: f64 = 10.0;
/// C: `EPSILON` (arrows.c:26) — keeps the arrow geometry stable as the length
/// of the direction vector approaches 0.
pub const ARROW_EPSILON: f64 = 0.0001;
/// C: `MILLIPOINT` (geom.h) — the `APPROXEQPT` tolerance.
pub const MILLIPOINT: f64 = 0.001;
/// C: `nodesep`'s default (`GD_nodesep`, `late_double(g, G_nodesep, NODESSEP,
/// MIN_NODESEP)` with `NODESSEP = 14` in const.h).
pub const NODESSEP: f64 = 14.0;

/// C: `arrow_flags` (arrows.c:225-250) — the `dir` attribute, the graph's
/// directedness, then the `arrowhead`/`arrowtail` name grammar (each consulted
/// only when its side would draw an arrow at all, exactly like C's
/// `if (*eflag == ARR_TYPE_NORM)` gates).
pub fn arrow_flags(
    directed: bool,
    dir_attr: Option<&str>,
    head_attr: Option<&str>,
    tail_attr: Option<&str>,
) -> (u32, u32) {
    let mut sflag = ARR_TYPE_NONE;
    let mut eflag = if directed {
        ARR_TYPE_NORM
    } else {
        ARR_TYPE_NONE
    };
    if let Some(dir) = dir_attr
        && !dir.is_empty()
    {
        match dir {
            "forward" => {
                sflag = ARR_TYPE_NONE;
                eflag = ARR_TYPE_NORM;
            }
            "back" => {
                sflag = ARR_TYPE_NORM;
                eflag = ARR_TYPE_NONE;
            }
            "both" => {
                sflag = ARR_TYPE_NORM;
                eflag = ARR_TYPE_NORM;
            }
            "none" => {
                sflag = ARR_TYPE_NONE;
                eflag = ARR_TYPE_NONE;
            }
            _ => {}
        }
    }
    if eflag == ARR_TYPE_NORM
        && let Some(head) = head_attr
        && !head.is_empty()
    {
        eflag = arrow_match_name(head);
    }
    if sflag == ARR_TYPE_NORM
        && let Some(tail) = tail_attr
        && !tail.is_empty()
    {
        sflag = arrow_match_name(tail);
    }
    (sflag, eflag)
}

/// C: `Arrowsynonyms`/`Arrowmods`/`Arrownames` (arrows.c:78-110).
const ARROW_SYNONYMS: &[(&str, u32)] = &[("invempty", ARR_TYPE_NORM | ARR_MOD_INV | ARR_MOD_OPEN)];
const ARROW_MODS: &[(&str, u32)] = &[
    ("o", ARR_MOD_OPEN),
    ("r", ARR_MOD_RIGHT),
    ("l", ARR_MOD_LEFT),
    ("e", ARR_MOD_OPEN),
    ("half", ARR_MOD_LEFT),
];
const ARROW_NAMES: &[(&str, u32)] = &[
    ("normal", ARR_TYPE_NORM),
    ("crow", ARR_TYPE_CROW),
    ("tee", ARR_TYPE_TEE),
    ("box", ARR_TYPE_BOX),
    ("diamond", ARR_TYPE_DIAMOND),
    ("dot", ARR_TYPE_DOT),
    ("none", ARR_TYPE_GAP),
    ("inv", ARR_TYPE_NORM | ARR_MOD_INV),
    ("vee", ARR_TYPE_CROW | ARR_MOD_INV),
    ("pen", ARR_TYPE_CROW | ARR_MOD_INV),
    ("mpty", ARR_TYPE_NORM),
    ("curve", ARR_TYPE_CURVE),
    ("icurve", ARR_TYPE_CURVE | ARR_MOD_INV),
];

/// C: `arrow_match_name_frag` (arrows.c:160-172) — the first table entry that
/// prefixes `name`, returning the rest.
fn arrow_match_name_frag<'a>(
    name: &'a str,
    names: &[(&str, u32)],
    flag: &mut u32,
) -> Option<&'a str> {
    for (n, t) in names {
        if let Some(rest) = name.strip_prefix(*n) {
            *flag |= *t;
            return Some(rest);
        }
    }
    None
}

/// C: `arrow_match_shape` (arrows.c:167-182) — one arrow name with its mods,
/// returning the rest and the shape bits; a shape-only name with no type bits
/// promotes to `normal` (`o` alone is `onormal`).
fn arrow_match_shape(name: &str) -> (&str, u32) {
    let mut f: u32 = 0;
    let mut rest = name;
    let mut matched = false;
    if let Some(r) = arrow_match_name_frag(name, ARROW_SYNONYMS, &mut f) {
        rest = r;
        matched = true;
    }
    if !matched {
        // C's `if (rest == name)`: the synonyms shadow the mods/names
        while let Some(r) = arrow_match_name_frag(rest, ARROW_MODS, &mut f) {
            rest = r;
        }
        if let Some(r) = arrow_match_name_frag(rest, ARROW_NAMES, &mut f) {
            rest = r;
        }
    }
    if f != 0 && f & 0x0F == 0 {
        f |= ARR_TYPE_NORM;
    }
    (rest, f)
}

/// C: `arrow_match_name` (arrows.c:195-214) — up to four 8-bit arrow slots
/// concatenated with *no* separator (a blank or junk tail is simply the next
/// slot's name and fails to match).  An unknown shape warns in C
/// (`Arrow type "%s" unknown - ignoring`) and returns leaving `*flag` holding
/// every slot accumulated so far — so `"normal junk"` is one normal arrow
/// while `"dot normal"` keeps its DOT slot for the caller's guard.  A
/// trailing `none` slot drops out.
pub fn arrow_match_name(name: &str) -> u32 {
    let mut flag: u32 = 0;
    let mut rest = name;
    let mut i = 0usize;
    while !rest.is_empty() && i < 4 {
        let (r, mut f) = arrow_match_shape(rest);
        rest = r;
        if f == ARR_TYPE_NONE {
            // C: warn + `return` — the accumulated slots survive
            return flag;
        }
        if f == ARR_TYPE_GAP && i == 3 {
            f = ARR_TYPE_NONE;
        }
        if f == ARR_TYPE_GAP && i == 0 && rest.is_empty() {
            f = ARR_TYPE_NONE;
        }
        if f != ARR_TYPE_NONE {
            flag |= f << (i * 8);
            i += 1;
        }
    }
    flag
}

/// C: `arrow_bb` (arrows.c:1107-1144) — the bounding box of the arrowhead
/// drawn at `p` pointing along `u` (from `u` toward `p`), at the standard
/// length factor.
pub fn arrow_bb(p: Pt, u: Pt, arrowsize: f64) -> (Pt, Pt) {
    let mut u = (u.0 - p.0, u.1 - p.1);
    let eps = ARROW_EPSILON;
    let s = ARROW_LENGTH * arrowsize / (u.0.hypot(u.1) + eps);
    u.0 += if u.0 >= 0.0 { eps } else { -eps };
    u.1 += if u.1 >= 0.0 { eps } else { -eps };
    u.0 *= s;
    u.1 *= s;
    // the 4 corners of the rotated arrowhead box
    let ux2 = u.0 / 2.0;
    let uy2 = u.1 / 2.0;
    let ax = p.0 - uy2;
    let ay = p.1 - ux2;
    let bx = p.0 + uy2;
    let by = p.1 + ux2;
    let cx = ax + u.0;
    let cy = ay + u.1;
    let dx = bx + u.0;
    let dy = by + u.1;
    (
        (ax.min(bx.min(cx.min(dx))), ay.min(by.min(cy.min(dy)))),
        (ax.max(bx.max(cx.max(dx))), ay.max(by.max(cy.max(dy)))),
    )
}

/// C `gv_isspace` — the byte set `numFields` and the spline scan skip.
fn gv_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}

/// `sscanf(s + at, "%lf,%lf%n")`: two comma-separated doubles, where the
/// literal comma matches exactly that byte (whitespace may surround the
/// numbers, `%lf` skips it itself).  Returns the point and the index past it.
fn scan_xy_at(s: &str, at: usize) -> Option<(Pt, usize)> {
    let (x, n1) = crate::gvc::c_strtod(&s[at..])?;
    if s.as_bytes().get(at + n1) != Some(&b',') {
        return None;
    }
    let (y, n2) = crate::gvc::c_strtod(&s[at + n1 + 1..])?;
    Some(((x, y), at + n1 + 1 + n2))
}

/// C: `numFields` (neatoinit.c:163-178) — the whitespace/`;`-delimited token
/// count.  A `;` ends the scan, after counting the (empty) token it
/// terminates: `c = *pos` there is non-NUL, so the token counts.
fn num_fields(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut cnt = 0usize;
    loop {
        while i < b.len() && gv_isspace(b[i]) {
            i += 1;
        }
        // C reads `*pos`, so an embedded NUL ends the string too
        let c = b.get(i).copied().unwrap_or(0);
        if c == 0 {
            return cnt;
        }
        cnt += 1;
        while i < b.len() && b[i] != 0 && !gv_isspace(b[i]) && b[i] != b';' {
            i += 1;
        }
        let c = b.get(i).copied().unwrap_or(0);
        if !gv_isspace(c) {
            return cnt;
        }
    }
}

/// C: `user_spline` (neatoinit.c:263-347) — an edge `pos` value reused as the
/// edge's spline, verbatim, when `Nop >= 2`.  The value is one or more
/// `;`-separated groups of 3n+1 points, each group optionally preceded by
/// `s,x,y` (tail anchor) and/or `e,x,y` (head anchor); an anchor seen anywhere
/// arms its side's arrow (`sflag`/`eflag`, the edge's resolved arrow types) on
/// every group.  `None` when the value is empty or malformed — C warns once
/// and the edge is routed instead.  Nothing is clipped here: the points are
/// installed as given and the arrows draw at the anchors.
pub fn parse_user_spline(pos: &str, sflag: u32, eflag: u32) -> Option<Vec<Bezier>> {
    if pos.is_empty() {
        return None;
    }
    let mut out: Vec<Bezier> = Vec::new();
    let mut rest = pos;
    // C keeps the anchors and their flags across groups
    let mut s_anchor = false;
    let mut e_anchor = false;
    let mut sp = (0.0, 0.0);
    let mut ep = (0.0, 0.0);
    loop {
        // `sscanf(pos, "s,%lf,%lf%n")` — the literal `s,` matches exactly
        // those bytes, so no whitespace may precede or follow them
        if rest.as_bytes().first() == Some(&b's')
            && rest.as_bytes().get(1) == Some(&b',')
            && let Some((xy, used)) = scan_xy_at(rest, 2)
        {
            s_anchor = true;
            sp = xy;
            rest = &rest[used..];
        }
        // `sscanf(pos, " e,%lf,%lf%n")` — the format's leading space matches
        // any amount of whitespace, the `e,` again matches exactly
        let mut i = 0;
        let b = rest.as_bytes();
        while i < b.len() && gv_isspace(b[i]) {
            i += 1;
        }
        if b.get(i) == Some(&b'e')
            && b.get(i + 1) == Some(&b',')
            && let Some((xy, used)) = scan_xy_at(rest, i + 2)
        {
            e_anchor = true;
            ep = xy;
            rest = &rest[used..];
        }

        let npts = num_fields(rest);
        if npts < 4 || npts % 3 != 1 {
            // C: `pos attribute for edge (%s,%s) doesn't have 3n+1 points`
            return None;
        }
        let mut list: Vec<Pt> = Vec::with_capacity(npts);
        let mut at = 0usize;
        for _ in 0..npts {
            let Some((xy, used)) = scan_xy_at(rest, at) else {
                // C: `syntax error in pos attribute for edge (%s,%s)`
                return None;
            };
            list.push(xy);
            at = used;
        }
        let b = rest.as_bytes();
        while at < b.len() && gv_isspace(b[at]) {
            at += 1;
        }
        let more = !matches!(b.get(at), None | Some(0));
        if more {
            rest = &rest[at + 1..];
        }
        let mut newspl = Bezier {
            list,
            sflag: 0,
            eflag: 0,
            sp: (0.0, 0.0),
            ep: (0.0, 0.0),
        };
        if s_anchor {
            newspl.sflag = sflag;
            newspl.sp = sp;
        }
        if e_anchor {
            newspl.eflag = eflag;
            newspl.ep = ep;
        }
        out.push(newspl);
        if !more {
            return Some(out);
        }
    }
}

/// C: `DIST(p, q)`.
pub fn dist(p: Pt, q: Pt) -> f64 {
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
}

/// C: `APPROXEQPT(p, q, eps)`.
fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    dist(p, q) <= eps
}

/// C: `Bezier` (utils.c, Glassner) — evaluate and split at `t`.
pub fn bezier(v: &[Pt; 4], t: f64) -> ([Pt; 4], [Pt; 4]) {
    let mut vtemp = [[(0.0, 0.0); 4]; 4];
    for j in 0..4 {
        vtemp[0][j] = v[j];
    }
    for i in 1..4 {
        for j in 0..4 - i {
            vtemp[i][j] = (
                (1.0 - t) * vtemp[i - 1][j].0 + t * vtemp[i - 1][j + 1].0,
                (1.0 - t) * vtemp[i - 1][j].1 + t * vtemp[i - 1][j + 1].1,
            );
        }
    }
    let mut left = [(0.0, 0.0); 4];
    let mut right = [(0.0, 0.0); 4];
    for j in 0..4 {
        left[j] = vtemp[j][0];
        right[j] = vtemp[3 - j][j];
    }
    (left, right)
}

/// C: `check_control_points` + `ptToLine2` (`HW = 2`).
fn check_control_points(cp: &[Pt; 4]) -> bool {
    const HW: f64 = 2.0;
    let pt_to_line2 = |p: Pt, q: Pt, pt: Pt| -> f64 {
        let x = q.0 - p.0;
        let y = q.1 - p.1;
        let a = x * (p.1 - pt.1) - y * (p.0 - pt.0);
        a * a / (x * x + y * y + f64::MIN_POSITIVE)
    };
    let dis1 = pt_to_line2(cp[0], cp[3], cp[1]);
    let dis2 = pt_to_line2(cp[0], cp[3], cp[2]);
    dis1 < HW * HW && dis2 < HW * HW
}

/// C: `update_bb_bz` — expand the box for a Bézier segment, subdividing until
/// the control points are near the chord.
pub fn update_bb_bz(bb: &mut (Pt, Pt), cp: &[Pt; 4]) {
    let outside = cp
        .iter()
        .any(|p| p.0 > bb.1.0 || p.0 < bb.0.0 || p.1 > bb.1.1 || p.1 < bb.0.1);
    if !outside {
        return;
    }
    if check_control_points(cp) {
        for p in cp {
            if p.0 > bb.1.0 {
                bb.1.0 = p.0;
            } else if p.0 < bb.0.0 {
                bb.0.0 = p.0;
            }
            if p.1 > bb.1.1 {
                bb.1.1 = p.1;
            } else if p.1 < bb.0.1 {
                bb.0.1 = p.1;
            }
        }
    } else {
        let (left, right) = bezier(cp, 0.5);
        update_bb_bz(bb, &left);
        update_bb_bz(bb, &right);
    }
}

/// The shape a spline end is clipped against (`ND_shape` + `insidefn`).
pub enum EndShape<'a> {
    Poly(&'a PolyInfo, &'a NodeDims),
    /// the record's root field plus the node's `penwidth` attribute
    Record(&'a super::shape::Field, f64),
    None,
}

/// The inside test for a spline end (`ND_shape`'s `insidefn` with the port
/// box, if any).
fn has_shape(shape: &EndShape<'_>) -> bool {
    !matches!(shape, EndShape::None)
}

fn inside_test(shape: &EndShape<'_>, bp: Option<&(Pt, Pt)>, p: Pt) -> bool {
    match shape {
        EndShape::Poly(info, nd) => super::shape::poly_inside(info, nd, bp, p),
        EndShape::Record(root, pw) => super::shape::record_inside(root, bp.copied(), *pw, p),
        EndShape::None => false,
    }
}

/// C: `bezier_clip(inside, sp, left_inside)` — binary search for the boundary.
pub(crate) fn bezier_clip(inside: &dyn Fn(Pt) -> bool, sp: &mut [Pt; 4], left_inside: bool) {
    let mut seg;
    let mut best = *sp;
    let mut low = 0.0f64;
    let mut high = 1.0f64;
    let mut found = false;
    let mut pt = if left_inside { sp[0] } else { sp[3] };
    loop {
        let opt = pt;
        let t = (high + low) / 2.0;
        let (left, right) = bezier(sp, t);
        if left_inside {
            // C: `Right[j] = Vtemp[degree - j][j]`, so the evaluated point is
            // Right[0] and the kept half is [t, 1]
            pt = right[0];
            seg = right;
        } else {
            pt = left[3];
            seg = left;
        }
        if inside(pt) {
            if left_inside {
                low = t;
            } else {
                high = t;
            }
            best = seg;
            found = true;
        } else if left_inside {
            high = t;
        } else {
            low = t;
        }
        if !((opt.0 - pt.0).abs() > 0.5 || (opt.1 - pt.1).abs() > 0.5) {
            break;
        }
    }
    *sp = if found { best } else { seg };
}

/// C: `shape_clip0` — clip the (node-relative) curve to the shape.
fn shape_clip0(inside: &dyn Fn(Pt) -> bool, coord: Pt, curve: &mut [Pt; 4], left_inside: bool) {
    let mut c = *curve;
    for p in &mut c {
        *p = (p.0 - coord.0, p.1 - coord.1);
    }
    bezier_clip(inside, &mut c, left_inside);
    for p in &mut c {
        *p = (p.0 + coord.0, p.1 + coord.1);
    }
    *curve = c;
}

/// One bezier of a spline: the clipped points plus the arrow flags/points.
#[derive(Clone, Debug)]
pub struct Bezier {
    pub list: Vec<Pt>,
    pub sflag: u32,
    pub eflag: u32,
    pub sp: Pt,
    pub ep: Pt,
}

/// C: `clip_and_install` — clip both ends to the node shapes, clip the arrows,
/// update the graph bounding box, and return the resulting bezier.
#[allow(clippy::too_many_arguments)]
pub fn clip_and_install(
    ps: &[Pt],
    tail_shape: &EndShape<'_>,
    head_shape: &EndShape<'_>,
    tail_coord: Pt,
    head_coord: Pt,
    tail_port: &super::shape::Port,
    head_port: &super::shape::Port,
    sflag0: u32,
    eflag0: u32,
    tail_penwidth: f64,
    head_penwidth: f64,
    tail_arrowsize: f64,
    head_arrowsize: f64,
    bb: &mut (Pt, Pt),
) -> Bezier {
    let pn = ps.len();
    let mut ps = ps.to_vec();
    let mut newspl = Bezier {
        list: Vec::new(),
        sflag: 0,
        eflag: 0,
        sp: (0.0, 0.0),
        ep: (0.0, 0.0),
    };

    let clip_tail = tail_port.clip;
    let clip_head = head_port.clip;
    let tbox = tail_port.bp;
    let hbox = head_port.bp;
    let mut start;
    let mut end;
    // spline may be interior to node
    if clip_tail && has_shape(tail_shape) {
        let bp = tbox.as_ref();
        let test = |p: Pt| inside_test(tail_shape, bp, p);
        start = 0;
        while start < pn.saturating_sub(4) {
            let p2 = (
                ps[start + 3].0 - tail_coord.0,
                ps[start + 3].1 - tail_coord.1,
            );
            if !test(p2) {
                break;
            }
            start += 3;
        }
        let mut seg = [ps[start], ps[start + 1], ps[start + 2], ps[start + 3]];
        shape_clip0(&test, tail_coord, &mut seg, true);
        ps[start..start + 4].copy_from_slice(&seg);
    } else {
        start = 0;
    }
    if clip_head && has_shape(head_shape) {
        let bp = hbox.as_ref();
        let test = |p: Pt| inside_test(head_shape, bp, p);
        end = pn.saturating_sub(4);
        while end > 0 {
            let p2 = (ps[end].0 - head_coord.0, ps[end].1 - head_coord.1);
            if !test(p2) {
                break;
            }
            end -= 3;
        }
        let mut seg = [ps[end], ps[end + 1], ps[end + 2], ps[end + 3]];
        shape_clip0(&test, head_coord, &mut seg, false);
        ps[end..end + 4].copy_from_slice(&seg);
    } else {
        end = pn.saturating_sub(4);
    }
    while start < pn.saturating_sub(4) {
        if !approx_eqpt(ps[start], ps[start + 3], MILLIPOINT) {
            break;
        }
        start += 3;
    }
    while end > 0 {
        if !approx_eqpt(ps[end], ps[end + 3], MILLIPOINT) {
            break;
        }
        end -= 3;
    }
    // arrow_clip: `swapEnds` and `splineMerge` are both false for neato
    let (sflag, eflag) = (sflag0, eflag0);
    if sflag != 0 {
        start = arrow_start_clip(
            &mut ps,
            start,
            end,
            &mut newspl,
            sflag,
            tail_penwidth,
            tail_arrowsize,
        );
    }
    if eflag != 0 {
        end = arrow_end_clip(
            &mut ps,
            start,
            end,
            &mut newspl,
            eflag,
            head_penwidth,
            head_arrowsize,
        );
    }
    // install: the list carries every point from `start` through `end + 3`,
    // and the box grows per three-point segment
    let mut i = start;
    while i < end + 4 {
        newspl.list.push(ps[i]);
        let j = i + 1;
        if j >= end + 4 {
            break;
        }
        newspl.list.push(ps[j]);
        newspl.list.push(ps[j + 1]);
        let cp = [ps[i], ps[j], ps[j + 1], ps[j + 2]];
        update_bb_bz(bb, &cp);
        i = j + 2;
    }
    newspl
}

/// C: `arrowStartClip`.
#[allow(clippy::too_many_arguments)]
fn arrow_start_clip(
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut Bezier,
    sflag: u32,
    penwidth: f64,
    arrowsize: f64,
) -> usize {
    let slen = arrow_length(penwidth, arrowsize, sflag);
    spl.sflag = sflag;
    spl.sp = ps[startp];
    let mut startp = startp;
    if endp > startp && dist(ps[startp], ps[startp + 3]) < slen {
        startp += 3;
    }
    let mut sp = [ps[startp + 3], ps[startp + 2], ps[startp + 1], spl.sp];
    if slen > 0.0 {
        let inside = |p: Pt| dist(p, spl.sp) <= slen;
        bezier_clip(&inside, &mut sp, false);
    }
    ps[startp] = sp[3];
    ps[startp + 1] = sp[2];
    ps[startp + 2] = sp[1];
    ps[startp + 3] = sp[0];
    startp
}

/// C: `arrowEndClip`.
fn arrow_end_clip(
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut Bezier,
    eflag: u32,
    penwidth: f64,
    arrowsize: f64,
) -> usize {
    let elen = arrow_length(penwidth, arrowsize, eflag);
    spl.eflag = eflag;
    spl.ep = ps[endp + 3];
    let mut endp = endp;
    if endp > startp && dist(ps[endp], ps[endp + 3]) < elen {
        endp -= 3;
    }
    // C reverses the window: sp[0] is the boundary point
    let mut sp = [spl.ep, ps[endp + 2], ps[endp + 1], ps[endp]];
    if elen > 0.0 {
        let inside = |p: Pt| dist(p, spl.ep) <= elen;
        bezier_clip(&inside, &mut sp, true);
    }
    ps[endp] = sp[3];
    ps[endp + 1] = sp[2];
    ps[endp + 2] = sp[1];
    ps[endp + 3] = sp[0];
    endp
}

/// C: `arrow_length(e, flag)` for the normal arrow: build the arrow at the
/// origin along the x axis and measure it.
fn arrow_length(penwidth: f64, arrowsize: f64, flag: u32) -> f64 {
    // C: `arrowsize = late_double(e, E_arrowsz, 1.0, 0.0)`; 0 disables arrows
    if arrowsize == 0.0 {
        return 0.0;
    }
    if flag & (ARR_TYPE_NORM | ARR_MOD_OPEN | ARR_MOD_INV | ARR_MOD_LEFT | ARR_MOD_RIGHT)
        == ARR_TYPE_NORM
        || (flag & 0x0f) == ARR_TYPE_NORM
    {
        let lenfact = 1.0;
        let p = (0.0, 0.0);
        let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);
        let (q, a) = arrow_type_normal0(p, u, penwidth, flag);
        let base1 = a[1];
        let base2 = a[3];
        let tip = a[2];
        let full_length = q.0;
        let nominal_length = (base1.0 - tip.0).abs();
        let nominal_base_width = base2.1 - base1.1;
        if !(nominal_length > 0.0) || !(nominal_base_width > 0.0) {
            return full_length;
        }
        let full_base_width = nominal_base_width * full_length / nominal_length;
        let overlap_at_base = penwidth / 2.0;
        let length_where_width_is_penwidth = full_length * penwidth / full_base_width;
        let overlap_at_tip = length_where_width_is_penwidth;
        let overlap = if flag & ARR_MOD_INV != 0 {
            overlap_at_tip
        } else {
            overlap_at_base
        };
        return full_length - overlap;
    }
    0.0
}

/// C: `arrow_type_normal0` — the 5-point polygon of one normal arrow head,
/// plus the returned end point `q`.
pub fn arrow_type_normal0(p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, [Pt; 5]) {
    let mut arrowwidth = 0.35;
    if penwidth > 4.0 {
        arrowwidth *= penwidth / 4.0;
    }
    let v = (-u.1 * arrowwidth, u.0 * arrowwidth);
    let mut q = (p.0 + u.0, p.1 + u.1);
    let origin = (0.0, 0.0);
    let v_inv = (-v.0, -v.1);
    let normal_left = if flag & ARR_MOD_RIGHT != 0 {
        origin
    } else {
        v_inv
    };
    let normal_right = if flag & ARR_MOD_LEFT != 0 { origin } else { v };
    let base_left = if flag & ARR_MOD_INV != 0 {
        normal_right
    } else {
        normal_left
    };
    let base_right = if flag & ARR_MOD_INV != 0 {
        normal_left
    } else {
        normal_right
    };
    let normal_tip = (-u.0, -u.1);
    let inv_tip = u;
    let big_p = if flag & ARR_MOD_INV != 0 {
        inv_tip
    } else {
        normal_tip
    };

    let mut delta_base = (0.0, 0.0);
    let mut delta_tip = (0.0, 0.0);
    if u.0 != 0.0 || u.1 != 0.0 {
        let hyp = (big_p.0 * big_p.0 + big_p.1 * big_p.1).sqrt();
        let cos_phi = big_p.0 / hyp;
        let sin_phi = big_p.1 / hyp;
        let phi = if big_p.1 > 0.0 {
            cos_phi.acos()
        } else {
            -cos_phi.acos()
        };
        if flag & ARR_MOD_LEFT != 0 {
            let shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p1 = shape.1;
            let dx = p1.0 - big_p.0;
            let dy = p1.1 - big_p.1;
            let h = (dx * dx + dy * dy).sqrt();
            let cos_alpha = dx / h;
            let alpha = if dy > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let l = h * gamma.cos();
            delta_tip = (l * cos_phi, l * sin_phi);
        } else if flag & ARR_MOD_RIGHT != 0 {
            let shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p2 = shape.2;
            let dx = p2.0 - big_p.0;
            let dy = p2.1 - big_p.1;
            let h = (dx * dx + dy * dy).sqrt();
            let cos_alpha = dx / h;
            let alpha = if dy > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let l = h * gamma.cos();
            delta_tip = (l * cos_phi, l * sin_phi);
        } else {
            let shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p3 = shape.0;
            delta_tip = (p3.0 - big_p.0, p3.1 - big_p.1);
        }
        delta_base = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
    }

    let mut a = [(0.0, 0.0); 5];
    let mut p = p;
    if flag & ARR_MOD_INV != 0 {
        let np = (p.0 + delta_base.0, p.1 + delta_base.1);
        p = np;
        let nq = (q.0 + delta_base.0, q.1 + delta_base.1);
        q = nq;
        a[0] = p;
        a[4] = p;
        a[1] = (p.0 - v.0, p.1 - v.1);
        a[2] = q;
        a[3] = (p.0 + v.0, p.1 + v.1);
        q.0 += delta_tip.0;
        q.1 += delta_tip.1;
    } else {
        let np = (p.0 - delta_tip.0, p.1 - delta_tip.1);
        p = np;
        let nq = (q.0 - delta_tip.0, q.1 - delta_tip.1);
        q = nq;
        a[0] = q;
        a[4] = q;
        a[1] = (q.0 - v.0, q.1 - v.1);
        a[2] = p;
        a[3] = (q.0 + v.0, q.1 + v.1);
        q.0 -= delta_base.0;
        q.1 -= delta_base.1;
    }
    (q, a)
}

/// C: `miter_shape` — the line-join triangle at the arrow tip.
fn miter_shape(base_left: Pt, p: Pt, base_right: Pt, penwidth: f64) -> (Pt, Pt, Pt) {
    if (base_left == p) || (base_right == p) {
        return (p, p, p);
    }
    let dxa = p.0 - base_left.0;
    let dya = p.1 - base_left.1;
    let hypota = (dxa * dxa + dya * dya).sqrt();
    let cos_alpha = dxa / hypota;
    let sin_alpha = dya / hypota;
    let alpha = if dya > 0.0 {
        cos_alpha.acos()
    } else {
        -cos_alpha.acos()
    };

    let p1 = (
        p.0 - penwidth / 2.0 * sin_alpha,
        p.1 + penwidth / 2.0 * cos_alpha,
    );

    let dxb = base_right.0 - p.0;
    let dyb = base_right.1 - p.1;
    let hypotb = (dxb * dxb + dyb * dyb).sqrt();
    let cos_beta = dxb / hypotb;
    let beta = if dyb > 0.0 {
        cos_beta.acos()
    } else {
        -cos_beta.acos()
    };

    let beta_rev = beta - std::f64::consts::PI;
    let mut theta = beta_rev - alpha;
    if theta <= -std::f64::consts::PI {
        theta += 2.0 * std::f64::consts::PI;
    }

    let stroke_miterlimit = 4.0f64;
    let normalized_miter_length = 1.0 / (theta / 2.0).sin();

    let sin_beta = dyb / hypotb;
    let sin_beta_minus_pi = -sin_beta;
    let cos_beta_minus_pi = -cos_beta;
    let p2 = (
        p.0 + penwidth / 2.0 * sin_beta_minus_pi,
        p.1 - penwidth / 2.0 * cos_beta_minus_pi,
    );

    if normalized_miter_length > stroke_miterlimit {
        // bevel: midpoint of P1-P2 approximates the miter point
        let pbevel = ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0);
        return (pbevel, p1, p2);
    }

    let l = penwidth / 2.0 / (theta / 2.0).tan();
    let p3 = (p1.0 + l * cos_alpha, p1.1 + l * sin_alpha);
    (p3, p1, p2)
}

/// C: `arrow_gen`'s geometry for one head: the polygon points (`a[1..4]` for a
/// plain normal arrow) and the flags deciding fill.
/// `p` is the arrow tip, `u` the control point it points away from.
pub fn arrow_gen_normal(p: Pt, u: Pt, penwidth: f64, flag: u32) -> ([Pt; 3], bool) {
    let (_, a) = arrow_type_normal0(p, u, penwidth, flag);
    let filled = flag & ARR_MOD_OPEN == 0;
    if flag & ARR_MOD_LEFT != 0 {
        ([a[0], a[1], a[2]], filled)
    } else if flag & ARR_MOD_RIGHT != 0 {
        ([a[2], a[3], a[4]], filled)
    } else {
        ([a[1], a[2], a[3]], filled)
    }
}

/// C: `endPoints` — the spline's actual touch points on the nodes.
pub fn end_points(spl: &Bezier) -> (Pt, Pt) {
    // C: `endPoints` (splines.c:1259-1273) — each side prefers its anchor
    let last = spl.list[spl.list.len() - 1];
    let p = if spl.sflag != 0 { spl.sp } else { spl.list[0] };
    let q = if spl.eflag != 0 { spl.ep } else { last };
    (p, q)
}

/// C: `polylineMidpoint` — the half-way point along the chord polyline.
pub fn polyline_midpoint(spl: &Bezier) -> Pt {
    let list = &spl.list;
    let mut total = 0.0f64;
    let (mut j, mut k) = (0usize, 3usize);
    while k < list.len() {
        total += dist(list[j], list[k]);
        j += 3;
        k += 3;
    }
    let mut remaining = total / 2.0;
    let (mut j, mut k) = (0usize, 3usize);
    while k < list.len() {
        let d = dist(list[j], list[k]);
        if d >= remaining {
            let f = remaining / d;
            return (
                list[k].0 * f + list[j].0 * (1.0 - f),
                list[k].1 * f + list[j].1 * (1.0 - f),
            );
        }
        remaining -= d;
        j += 3;
        k += 3;
    }
    list[0]
}

/// C: `edgeMidpoint` for `EDGETYPE_LINE` (the degenerate-spline and
/// spline/curved branches are not reachable here).
pub fn edge_midpoint(spl: &Bezier) -> Pt {
    let (p, q) = end_points(spl);
    if approx_eqpt(p, q, MILLIPOINT) {
        return p;
    }
    polyline_midpoint(spl)
}

/// C: `makeStraightEdges` — `e_cnt` parallel edges over one straight line.
/// `specs` carries each member's endpoints (which may be reversed relative to
/// the leader's, `equivEdge` classes unordered pairs), ports and shapes.
#[allow(clippy::too_many_arguments)]
pub fn make_straight_edges(
    tail_coord: Pt,
    head_coord: Pt,
    _leader_tail_port: &super::shape::Port,
    _leader_head_port: &super::shape::Port,
    nodesep: f64,
    penwidth: f64,
    #[allow(unused_variables)] arrowsize: f64,
    specs: &[(
        Pt,
        Pt,
        &super::shape::Port,
        &super::shape::Port,
        EndShape<'_>,
        EndShape<'_>,
        u32,
        u32,
        f64,
    )],
    bb: &mut (Pt, Pt),
) -> Vec<Bezier> {
    let e_cnt = specs.len();
    // C: `dumb[1] = dumb[0] = coord(tail) + tail_port.p`, with the *leader's*
    // ports (the class representative)
    let (leader_tp, leader_hp) = (specs[0].2.p, specs[0].3.p);
    let mut dumb = [
        (tail_coord.0 + leader_tp.0, tail_coord.1 + leader_tp.1),
        (tail_coord.0 + leader_tp.0, tail_coord.1 + leader_tp.1),
        (head_coord.0 + leader_hp.0, head_coord.1 + leader_hp.1),
        (head_coord.0 + leader_hp.0, head_coord.1 + leader_hp.1),
    ];
    let mut out = Vec::new();
    if e_cnt == 1 {
        let (tc, hc, tp, hp, ts, hs, sf, ef, arsz) = &specs[0];
        out.push(clip_and_install(
            &dumb, ts, hs, *tc, *hc, tp, hp, *sf, *ef, penwidth, penwidth, *arsz, *arsz, bb,
        ));
        return out;
    }
    let mut del = (0.0, 0.0);
    if approx_eqpt(dumb[0], dumb[3], MILLIPOINT) {
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
    } else {
        let perp = (dumb[0].1 - dumb[3].1, dumb[3].0 - dumb[0].0);
        let l_perp = perp.0.hypot(perp.1);
        let xstep = nodesep;
        let dx = xstep * (e_cnt as f64 - 1.0) / 2.0;
        dumb[1] = (
            dumb[0].0 + dx * perp.0 / l_perp,
            dumb[0].1 + dx * perp.1 / l_perp,
        );
        dumb[2] = (
            dumb[3].0 + dx * perp.0 / l_perp,
            dumb[3].1 + dx * perp.1 / l_perp,
        );
        del = (-xstep * perp.0 / l_perp, -xstep * perp.1 / l_perp);
    }
    let leader_head = head_coord;
    for spec in specs {
        let (tc, hc, tp, hp, ts, hs, sf, ef, arsz) = spec;
        let mut dumber = dumb;
        if *hc != leader_head {
            dumber.reverse();
        }
        out.push(clip_and_install(
            &dumber, ts, hs, *tc, *hc, tp, hp, *sf, *ef, penwidth, penwidth, *arsz, *arsz, bb,
        ));
        dumb[1] = (dumb[1].0 + del.0, dumb[1].1 + del.1);
        dumb[2] = (dumb[2].0 + del.0, dumb[2].1 + del.1);
    }
    out
}

/// C: `selfRight` — a self-loop on the node's right (the no-ports case).
/// Returns one bezier per parallel edge plus the label position, if any.
#[allow(clippy::too_many_arguments)]
/// C: `convert_sides_to_points` (splines.c:772-803) — the port sides mapped to
/// the two-digit node-point pair code the self-arc routers switch on
/// (`vertices` is the cumulative side value of each of the eight node points).
fn convert_sides_to_points(tail_side: u8, head_side: u8) -> i32 {
    const VERTICES: [u8; 8] = [12, 4, 6, 2, 3, 1, 9, 8];
    let mut tail_i = -1i32;
    let mut head_i = -1i32;
    for (i, v) in VERTICES.iter().enumerate() {
        if head_side == *v {
            head_i = i as i32;
            break;
        }
    }
    for (i, v) in VERTICES.iter().enumerate() {
        if tail_side == *v {
            tail_i = i as i32;
            break;
        }
    }
    if tail_i < 0 || head_i < 0 {
        return 0;
    }
    (tail_i + 1) * 10 + (head_i + 1)
}

/// C: `selfLeft` (splines.c:1055-1133) — the arc mirrored to the node's left.
#[allow(clippy::too_many_arguments)]
fn self_left(
    coord: Pt,
    lw: f64,
    shape: &EndShape<'_>,
    tail_port: &super::shape::Port,
    head_port: &super::shape::Port,
    sflag: u32,
    eflag: u32,
    cnt: usize,
    stepx: f64,
    penwidth: f64,
    arrowsize: f64,
    label_sizes: &[Option<(f64, f64)>],
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let np = coord;
    let tp = (tail_port.p.0 + np.0, tail_port.p.1 + np.1);
    let hp = (head_port.p.0 + np.0, head_port.p.1 + np.1);
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let stepy = f64::max(stepx / 2.0 / cnt as f64, 2.0);
    let mut dx = lw;
    let mut dy = 0.0f64;
    let point_pair = convert_sides_to_points(tail_port.side, head_port.side);
    if (point_pair == 12 || point_pair == 67) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = f64::min(dx, 3.0 * (tp.0 + dx - np.0));
    let mut hx = f64::min(dx, 3.0 * (hp.0 + dx - np.0));
    let mut out = Vec::new();
    let mut label_positions: Vec<Option<Pt>> = Vec::new();
    for i in 0..cnt {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            (tp.0 - tx / 3.0, tp.1 + dy),
            (np.0 - dx, tp.1 + dy),
            (np.0 - dx, (tp.1 + hp.1) / 2.0),
            (np.0 - dx, hp.1 - dy),
            (hp.0 - hx / 3.0, hp.1 - dy),
            hp,
        ];
        let mut label_pos = None;
        if let Some(width) = label_sizes.get(i).copied().flatten().map(|d| d.0) {
            label_pos = Some((np.0 - dx - width / 2.0, np.1));
            if width > stepx {
                dx += width - stepx;
            }
        }
        label_positions.push(label_pos);
        out.push(clip_and_install(
            &points, shape, shape, np, np, tail_port, head_port, sflag, eflag, penwidth, penwidth,
            arrowsize, arrowsize, bb,
        ));
    }
    (out, label_positions)
}

/// C: `selfTop` (splines.c:877-983) — the arc over the node's top.
#[allow(clippy::too_many_arguments)]
fn self_top(
    coord: Pt,
    lw: f64,
    rw: f64,
    ht: f64,
    shape: &EndShape<'_>,
    tail_port: &super::shape::Port,
    head_port: &super::shape::Port,
    sflag: u32,
    eflag: u32,
    cnt: usize,
    stepx: f64,
    penwidth: f64,
    arrowsize: f64,
    label_sizes: &[Option<(f64, f64)>],
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let np = coord;
    let tp = (tail_port.p.0 + np.0, tail_port.p.1 + np.1);
    let hp = (head_port.p.0 + np.0, head_port.p.1 + np.1);
    let sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    // C's local `stepx` — the derived half-step — is what the pair switch and
    // the loop's `dx += sgn * stepx` both read (splines.c:894-920, 928-931)
    let step = f64::max(stepx / 2.0 / cnt as f64, 2.0);
    let mut dy = ht / 2.0;
    let mut dx = 0.0f64;
    let point_pair = convert_sides_to_points(tail_port.side, head_port.side);
    match point_pair {
        15 => dx = sgn * (rw - (hp.0 - np.0) + step),
        38 => dx = sgn * (lw - (np.0 - hp.0) + step),
        41 | 48 => dx = sgn * (rw - (tp.0 - np.0) + step),
        14 | 37 | 47 | 51 | 57 | 58 => {
            dx = sgn * ((lw - (np.0 - tp.0) + (rw - (hp.0 - np.0))) / 3.0)
        }
        73 => dx = sgn * (lw - (np.0 - tp.0) + step),
        83 => dx = sgn * (lw - (np.0 - tp.0)),
        84 => dx = sgn * ((lw - (np.0 - tp.0) + (rw - (hp.0 - np.0))) / 2.0 + step),
        74 | 75 | 85 => dx = sgn * ((lw - (np.0 - tp.0) + (rw - (hp.0 - np.0))) / 2.0 + 2.0 * step),
        _ => {}
    }
    let mut ty = f64::min(dy, 3.0 * (np.1 + dy - tp.1));
    let mut hy = f64::min(dy, 3.0 * (np.1 + dy - hp.1));
    let mut out = Vec::new();
    let mut label_positions: Vec<Option<Pt>> = Vec::new();
    for i in 0..cnt {
        dy += stepx;
        ty += stepx;
        hy += stepx;
        dx += sgn * step;
        let points = [
            tp,
            (tp.0 + dx, tp.1 + ty / 3.0),
            (tp.0 + dx, np.1 + dy),
            ((tp.0 + hp.0) / 2.0, np.1 + dy),
            (hp.0 - dx, np.1 + dy),
            (hp.0 - dx, hp.1 + hy / 3.0),
            hp,
        ];
        let mut label_pos = None;
        if let Some(height) = label_sizes.get(i).copied().flatten().map(|d| d.1) {
            label_pos = Some((np.0, np.1 + dy + height / 2.0));
            if height > stepx {
                dy += height - stepx;
            }
        }
        label_positions.push(label_pos);
        out.push(clip_and_install(
            &points, shape, shape, np, np, tail_port, head_port, sflag, eflag, penwidth, penwidth,
            arrowsize, arrowsize, bb,
        ));
    }
    (out, label_positions)
}

/// C: `selfBottom` (splines.c:807-876) — the arc under the node's bottom.
#[allow(clippy::too_many_arguments)]
fn self_bottom(
    coord: Pt,
    ht: f64,
    shape: &EndShape<'_>,
    tail_port: &super::shape::Port,
    head_port: &super::shape::Port,
    sflag: u32,
    eflag: u32,
    cnt: usize,
    stepx: f64,
    penwidth: f64,
    arrowsize: f64,
    label_sizes: &[Option<(f64, f64)>],
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let np = coord;
    let tp = (tail_port.p.0 + np.0, tail_port.p.1 + np.1);
    let hp = (head_port.p.0 + np.0, head_port.p.1 + np.1);
    let mut sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = ht / 2.0;
    let mut dx = 0.0f64;
    let point_pair = convert_sides_to_points(tail_port.side, head_port.side);
    if point_pair == 67 {
        sgn = -sgn;
    }
    let mut ty = f64::min(dy, 3.0 * (tp.1 + dy - np.1));
    let mut hy = f64::min(dy, 3.0 * (hp.1 + dy - np.1));
    let step = f64::max(stepx / 2.0 / cnt as f64, 2.0);
    let mut out = Vec::new();
    let mut label_positions: Vec<Option<Pt>> = Vec::new();
    for i in 0..cnt {
        dy += stepx;
        ty += stepx;
        hy += stepx;
        dx += sgn * step;
        let points = [
            tp,
            (tp.0 + dx, tp.1 - ty / 3.0),
            (tp.0 + dx, np.1 - dy),
            ((tp.0 + hp.0) / 2.0, np.1 - dy),
            (hp.0 - dx, np.1 - dy),
            (hp.0 - dx, hp.1 - hy / 3.0),
            hp,
        ];
        let mut label_pos = None;
        if let Some(height) = label_sizes.get(i).copied().flatten().map(|d| d.1) {
            label_pos = Some((np.0, np.1 - dy - height / 2.0));
            if height > stepx {
                dy += height - stepx;
            }
        }
        label_positions.push(label_pos);
        out.push(clip_and_install(
            &points, shape, shape, np, np, tail_port, head_port, sflag, eflag, penwidth, penwidth,
            arrowsize, arrowsize, bb,
        ));
    }
    (out, label_positions)
}

/// The per-edge values the self-arc routers read beyond the two ports.
pub struct SelfArcParams<'a> {
    /// `ND_coord(n)`.
    pub coord: Pt,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub shape: &'a EndShape<'a>,
    pub sflag: u32,
    pub eflag: u32,
    pub cnt: usize,
    /// `GD_nodesep` — `makeSelfArcs`' `stepx`/`sizey` pair.
    pub stepx: f64,
    pub penwidth: f64,
    pub arrowsize: f64,
    /// each member's own label (dimen.x, dimen.y), in chain order
    pub label_sizes: &'a [Option<(f64, f64)>],
}

/// C: `makeSelfEdge` (splines.c:1162-1200) — pick the self-arc router from the
/// leader's port sides.
pub fn make_self_edge(
    p: &SelfArcParams<'_>,
    tail_port: &super::shape::Port,
    head_port: &super::shape::Port,
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    use super::shape::{SIDE_BOTTOM, SIDE_LEFT, SIDE_RIGHT, SIDE_TOP};
    if (!tail_port.defined && !head_port.defined)
        || ((tail_port.side & SIDE_LEFT) == 0
            && (head_port.side & SIDE_LEFT) == 0
            && (tail_port.side != head_port.side
                || (tail_port.side & (SIDE_TOP | SIDE_BOTTOM)) == 0))
    {
        self_right(
            p.coord,
            p.rw,
            p.shape,
            tail_port,
            head_port,
            p.sflag,
            p.eflag,
            p.cnt,
            p.stepx,
            p.penwidth,
            p.arrowsize,
            p.label_sizes,
            bb,
        )
    } else if (tail_port.side & SIDE_LEFT) != 0 || (head_port.side & SIDE_LEFT) != 0 {
        if (tail_port.side & SIDE_RIGHT) != 0 || (head_port.side & SIDE_RIGHT) != 0 {
            self_top(
                p.coord,
                p.lw,
                p.rw,
                p.ht,
                p.shape,
                tail_port,
                head_port,
                p.sflag,
                p.eflag,
                p.cnt,
                p.stepx,
                p.penwidth,
                p.arrowsize,
                p.label_sizes,
                bb,
            )
        } else {
            self_left(
                p.coord,
                p.lw,
                p.shape,
                tail_port,
                head_port,
                p.sflag,
                p.eflag,
                p.cnt,
                p.stepx,
                p.penwidth,
                p.arrowsize,
                p.label_sizes,
                bb,
            )
        }
    } else if (tail_port.side & SIDE_TOP) != 0 {
        self_top(
            p.coord,
            p.lw,
            p.rw,
            p.ht,
            p.shape,
            tail_port,
            head_port,
            p.sflag,
            p.eflag,
            p.cnt,
            p.stepx,
            p.penwidth,
            p.arrowsize,
            p.label_sizes,
            bb,
        )
    } else {
        // C: `assert(0)` — the remaining case has the tail port on BOTTOM
        self_bottom(
            p.coord,
            p.ht,
            p.shape,
            tail_port,
            head_port,
            p.sflag,
            p.eflag,
            p.cnt,
            p.stepx,
            p.penwidth,
            p.arrowsize,
            p.label_sizes,
            bb,
        )
    }
}

/// C: `selfRight` (splines.c:984-1053).
#[allow(clippy::too_many_arguments)]
pub fn self_right(
    coord: Pt,
    rw: f64,
    shape: &EndShape<'_>,
    tail_port: &super::shape::Port,
    head_port: &super::shape::Port,
    sflag: u32,
    eflag: u32,
    #[allow(unused_variables)] cnt: usize,
    stepx: f64,
    penwidth: f64,
    arrowsize: f64,
    // each member's own label (dimen.x, dimen.y), in chain order
    label_sizes: &[Option<(f64, f64)>],
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let np = coord;
    let mut tp = tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    // C's `case 32: case 65:` adjustment (splines.c:1005-1010): the
    // top-right/bottom-right corner pairs — exact box corners share the other
    // port's y (`tailport=ne, headport=n`; `tailport=s, headport=se`) — and
    // the arc then runs the other way.
    let point_pair = convert_sides_to_points(tail_port.side, head_port.side);
    if (point_pair == 32 || point_pair == 65) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let stepy = f64::max(stepx / 2.0 / cnt as f64, 2.0);
    let mut dx = rw;
    let mut dy = 0.0f64;
    let mut tx = dx.min(3.0 * (np.0 + dx - tp.0));
    let mut hx = dx.min(3.0 * (np.0 + dx - hp.0));
    let mut out = Vec::new();
    let mut label_positions: Vec<Option<Pt>> = Vec::new();
    for i in 0..cnt {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            (tp.0 + tx / 3.0, tp.1 + dy),
            (np.0 + dx, tp.1 + dy),
            (np.0 + dx, (tp.1 + hp.1) / 2.0),
            (np.0 + dx, hp.1 - dy),
            (hp.0 + hx / 3.0, hp.1 - dy),
            hp,
        ];
        // C: each member's own label sits at its arc's right edge, and a
        // label wider than `stepx` pushes the arcs after it
        let mut label_pos = None;
        if let Some(width) = label_sizes.get(i).copied().flatten().map(|d| d.0) {
            label_pos = Some((np.0 + dx + width / 2.0, np.1));
            if width > stepx {
                dx += width - stepx;
            }
        }
        label_positions.push(label_pos);
        out.push(clip_and_install(
            &points, shape, shape, np, np, tail_port, head_port, sflag, eflag, penwidth, penwidth,
            arrowsize, arrowsize, bb,
        ));
    }
    (out, label_positions)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C: `arrow_bb` (arrows.c:1107-1144) with `p == u` — the degenerate
    /// direction a user spline can hand `arrow_gen`, where the EPSILON
    /// nudges decide the vector: (10.0001, 10.0001)·(10/(0+ε)) = (10.0001,
    /// 10.0001) scaled to 10.0001... i.e. the box sits past `p` along +x,+y.
    #[test]
    fn arrow_bb_of_a_degenerate_direction() {
        let p = (0.0, 0.0);
        let bb = arrow_bb(p, (0.0, 0.0), 1.0);
        // u = ((0+ε)·10/(0+ε), (0+ε)·10/(0+ε)) = (10.000001, 10.000001)
        assert!(bb.0.0 < 0.0 && bb.1.0 > 10.0, "{bb:?}");
        assert!(bb.0.1 < 0.0 && bb.1.1 > 10.0, "{bb:?}");
    }
}

#[cfg(test)]
mod user_spline_tests {
    use super::*;

    /// M-1: `%lf` reads `inf`/`nan` through `strtod`, so a spline with
    /// infinite control points *parses* (C's own rendering of it is its own
    /// UB regime — the port refuses the run on the non-finite extent instead
    /// of emitting it).  The grammar itself accepts it here.
    #[test]
    fn user_spline_parses_infinite_points() {
        let spl = parse_user_spline("inf,-inf 2,2 3,3 4,4", 0, 1).expect("parses");
        assert_eq!(spl.len(), 1);
        assert_eq!(spl[0].list[0], (f64::INFINITY, f64::NEG_INFINITY));
        // an arrow flag only rides on an explicit ` e,` anchor
        assert_eq!(spl[0].eflag, 0);
        assert!(
            parse_user_spline("nan,0 1,1 2,2 3,3", 0, 1).expect("nan parses")[0].list[0]
                .0
                .is_nan()
        );
    }

    /// C: `strtod`'s prefix — inf/nan and hex floats are part of `%lf`.
    #[test]
    fn c_strtod_prefixes() {
        assert_eq!(crate::gvc::c_strtod("inf"), Some((f64::INFINITY, 3)));
        // 2 whitespace + sign + 3 letters
        assert_eq!(
            crate::gvc::c_strtod("  -INFx"),
            Some((f64::NEG_INFINITY, 6))
        );
        // NaN != NaN, so compare the consumed length and the value separately
        let (v, used) = crate::gvc::c_strtod("nan(3)").expect("nan parses");
        assert_eq!(used, 6);
        assert!(v.is_nan());
        // "0x" + "10" + "p1" — the exponent counts toward the consumed length
        assert_eq!(crate::gvc::c_strtod("0x10p1"), Some((32.0, 6)));
    }
}
