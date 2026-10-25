//! The spline primitives the nop engine and the renderers share: C's
//! `lib/common/arrows.c` arrow-name grammar (`arrow_flags` and its tables),
//! `lib/neatogen/neatoinit.c`'s edge-`pos` grammar (`user_spline` plus
//! its `numFields`/`sscanf` helpers) and — since M1 T7 — arrows.c's
//! arrow-**length** half (`arrow_length` and its `Arrowtypes` table plus the
//! three generators the lengths need).
//!
//! M1 T2 (design §3.2's `splines` row): the nop2 user-spline capture moved
//! engine-side (`crate::layout::nop` fills `cgraph::model::Layout::splines`),
//! so the parser and the arrow-flag resolution it needs had to drop below the
//! engines — the once-rule (RULEBOOK §4) moves them here instead of
//! duplicating them into `layout/`.  `rich` consumes the same functions for
//! emit; the arrow *drawing* half (clips, `arrow_type_normal`) stays in
//! `rich::spline`, which imports from here.
//!
//! # The T7 arrow-length section (arrows.c:253-337, 449-966, 1182-1361)
//!
//! `lib/dotgen/compound.c` reaches arrows.c through `arrowEndClip`/
//! `arrowStartClip` (compound.c:331/:346/:391/:411), and `lib/dotgen/
//! dotsplines.c` reaches the same two through `arrow_clip` (splines.c:94-96)
//! — so the *length* machinery is engine-reachable shared geometry and lands
//! here, below the engines (the T2 ledger item 9 cut, again).  Transcribed
//! verbatim, glibc `hypot`/`acos`/`cos`/`tan`/`sin` calls included (the
//! RULEBOOK numeric rule: C `double` arithmetic verbatim).  `rich::spline`'s
//! M0 emit-side copies of `miter_shape`/`arrow_type_normal0`/`arrow_length`
//! stay until the T6 flip: they are the M0-pinned render path (rich's
//! `arrow_length` is the single-normal-arrow reduction, and its `miter_shape`
//! uses `sqrt(dx²+dy²)` where C says `hypot` — a reviewed M0 divergence that
//! the corpus gates green); the dedup target for both is this module, and the
//! byte gates re-run at that flip (the T1.5 relocation pattern).

use crate::cgraph::model::{Bezier, Pt};

// the side bits the self-arc dispatch reads (shapes.rs's consts; the C
// spellings are types.h BOTTOM|RIGHT|TOP|LEFT)
use crate::common::shape::{SIDE_BOTTOM, SIDE_LEFT, SIDE_RIGHT, SIDE_TOP};

/// C `gv_isspace` — the byte set `numFields` and the spline scan skip.
pub(crate) fn gv_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}

/// C: `ARR_TYPE_*`/`ARR_MOD_*` (arrows.c:31-50).
/// const.h:234-240 — the `GD_flags` edge-type bits (`EDGE_TYPE(g)`'s
/// vocabulary, macros.h:25).  Defined once here (the shared engine-reachable
/// home); `layout::dot::state` and `layout::neato::state` re-export them.
pub const EDGETYPE_NONE: u16 = 0 << 1;
pub const EDGETYPE_LINE: u16 = 1 << 1;
pub const EDGETYPE_CURVED: u16 = 2 << 1;
pub const EDGETYPE_PLINE: u16 = 3 << 1;
pub const EDGETYPE_ORTHO: u16 = 4 << 1;
pub const EDGETYPE_SPLINE: u16 = 5 << 1;
pub const EDGETYPE_COMPOUND: u16 = 6 << 1;

pub const ARR_TYPE_NONE: u32 = 0;
/// C: `ARR_TYPE_NORM` — the one arrow shape this port draws.
pub const ARR_TYPE_NORM: u32 = 1;
/// arrows.c:39-46 — the remaining arrow types (recognized by the name grammar
/// so the boundary guard can name what it refuses).
pub const ARR_TYPE_CROW: u32 = 2;
pub const ARR_TYPE_TEE: u32 = 3;
pub const ARR_TYPE_BOX: u32 = 4;
pub const ARR_TYPE_DIAMOND: u32 = 5;
pub const ARR_TYPE_DOT: u32 = 6;
pub const ARR_TYPE_CURVE: u32 = 7;
pub const ARR_TYPE_GAP: u32 = 8;
pub const ARR_MOD_OPEN: u32 = 1 << 4;
pub const ARR_MOD_INV: u32 = 1 << 5;
pub const ARR_MOD_LEFT: u32 = 1 << 6;
pub const ARR_MOD_RIGHT: u32 = 1 << 7;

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
/// prefixes `name`, OR-ing its bits into `*flag` and returning the rest.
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
    arrow_match_name_warned(name).0
}

thread_local! {
    // Suppresses the name grammar's warning.  The `-Tplain` writer runs the
    // emit walk and then the plain model build, which replays the same
    // grammar; that caller keeps the routing-time notice single.  (The walk
    // itself no longer warns: C's notice comes from arrow_clip at routing
    // time, so each router raises it - DEV-028.)
    static SUPPRESS_ARROW_WARNINGS: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Selects whether [`arrow_match_name_warned`] returns its message; returns
/// the previous setting.
pub fn suppress_arrow_warnings(v: bool) -> bool {
    SUPPRESS_ARROW_WARNINGS.with(|c| c.replace(v))
}

/// [`arrow_match_name`] with C's `agwarningf` surfacing
/// (arrows.c:206: `Arrow type "%s" unknown - ignoring\n`) — the accumulated
/// slots survive, exactly like C's early return.
pub fn arrow_match_name_warned(name: &str) -> (u32, Option<String>) {
    let quiet = SUPPRESS_ARROW_WARNINGS.with(|c| c.get());
    let mut flag: u32 = 0;
    let mut rest = name;
    let mut i = 0usize;
    while !rest.is_empty() && i < 4 {
        let (r, mut f) = arrow_match_shape(rest);
        rest = r;
        if f == ARR_TYPE_NONE {
            // C: warn + `return` — the accumulated slots survive
            return (
                flag,
                (!quiet).then(|| format!("Arrow type \"{rest}\" unknown - ignoring\n")),
            );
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
    (flag, None)
}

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
    arrow_flags_warned(directed, dir_attr, head_attr, tail_attr).0
}

/// [`arrow_flags`] with the name grammar's `agwarningf` surfaced
/// (arrows.c:206).
pub fn arrow_flags_warned(
    directed: bool,
    dir_attr: Option<&str>,
    head_attr: Option<&str>,
    tail_attr: Option<&str>,
) -> ((u32, u32), Option<String>) {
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
    let mut warn: Option<String> = None;
    if eflag == ARR_TYPE_NORM
        && let Some(head) = head_attr
        && !head.is_empty()
    {
        let (f, w) = arrow_match_name_warned(head);
        eflag = f;
        warn = w;
    }
    if sflag == ARR_TYPE_NORM
        && let Some(tail) = tail_attr
        && !tail.is_empty()
    {
        let (f, w) = arrow_match_name_warned(tail);
        sflag = f;
        if warn.is_none() {
            warn = w;
        }
    }
    ((sflag, eflag), warn)
}

/// `sscanf(s + at, "%lf,%lf%n")`: two comma-separated doubles, where the
/// literal comma matches exactly that byte (whitespace may surround the
/// numbers, `%lf` skips it itself).  Returns the point and the index past it.
fn scan_xy_at(s: &str, at: usize) -> Option<((f64, f64), usize)> {
    let (x, n1) = crate::common::strconv::c_strtod(&s[at..])?;
    if s.as_bytes().get(at + n1) != Some(&b',') {
        return None;
    }
    let (y, n2) = crate::common::strconv::c_strtod(&s[at + n1 + 1..])?;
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

/// Why `user_spline` refused a `pos` value — C's two once-per-process
/// `agwarningf`s and the quiet empty-attribute case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserSplineError {
    /// `*pos == '\0'` (neatoinit.c:274-275) — no warning, the edge routes.
    Empty,
    /// `npts < 4 || npts % 3 != 1` (neatoinit.c:295-301).
    PointCount,
    /// A token the `%lf,%lf` scan could not read (neatoinit.c:305-312).
    Syntax,
}

/// C: `user_spline` (neatoinit.c:263-347) — an edge `pos` value reused as the
/// edge's spline, verbatim, when `Nop >= 2`.  The value is one or more
/// `;`-separated groups of 3n+1 points, each group optionally preceded by
/// `s,x,y` (tail anchor) and/or `e,x,y` (head anchor); an anchor seen anywhere
/// arms its side's arrow (`sflag`/`eflag`, the edge's resolved arrow types) on
/// every group.  `Err` when the value is empty or malformed — C warns once
/// (`pos attribute for edge (%s,%s) doesn't have 3n+1 points` / `syntax error
/// in pos attribute for edge (%s,%s)`) and the edge is routed instead; the
/// caller owns the once-per-process gate and the node names.  The spline's
/// own `bb` stays at C's zeroed `new_spline` value; nothing is clipped here:
/// the points are installed as given and the arrows draw at the anchors.
pub fn parse_user_spline(
    pos: &str,
    sflag: u32,
    eflag: u32,
) -> Result<Vec<Bezier>, UserSplineError> {
    if pos.is_empty() {
        return Err(UserSplineError::Empty);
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
            return Err(UserSplineError::PointCount);
        }
        let mut list: Vec<(f64, f64)> = Vec::with_capacity(npts);
        let mut at = 0usize;
        for _ in 0..npts {
            let Some((xy, used)) = scan_xy_at(rest, at) else {
                // C: `syntax error in pos attribute for edge (%s,%s)`
                return Err(UserSplineError::Syntax);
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
            return Ok(out);
        }
    }
}

// ---------------------------------------------------------------------------
// the arrow-length half (arrows.c:253-337, 449-966, 1182-1361) — T7, the
// module-docs "T7 arrow-length section" anchor record
// ---------------------------------------------------------------------------

/// arrows.c:29.
pub(crate) const ARROW_LENGTH: f64 = 10.0;
/// arrows.c:31 — the four 8-bit arrow slots in one flag word.
pub const NUMB_OF_ARROW_HEADS: usize = 4;
/// arrows.c:34.
pub const BITS_PER_ARROW: u32 = 8;
/// arrows.c:36.
pub const BITS_PER_ARROW_TYPE: u32 = 4;

/// C `triangle` (arrows.c:445-447) — the line-join shape's three points.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Triangle {
    pub points: [Pt; 3],
}

/// C `miter_shape` (arrows.c:449-514) — the SVG line-join triangle at the
/// arrow tip: bevel fallback past the miter limit (arrows.c:484, the SVG
/// stroke-miterlimit 4).  glibc `hypot`/`acos`/`sin`/`tan` verbatim; the
/// `theta` assert is live in the reference build (arrows.c:480,
/// INVARIANT-PANIC, DEV-009).
pub(crate) fn miter_shape(base_left: Pt, p: Pt, base_right: Pt, penwidth: f64) -> Triangle {
    if (base_left.0 == p.0 && base_left.1 == p.1) || (base_right.0 == p.0 && base_right.1 == p.1) {
        // the stroke shape is really a point so we just return this point
        // without extending it with penwidth in any direction, which seems to
        // be the way SVG renderers render this.
        return Triangle { points: [p, p, p] };
    }
    let a = [base_left, p];
    let dxa = a[1].0 - a[0].0;
    let dya = a[1].1 - a[0].1;
    let hypota = f64::hypot(dxa, dya);
    let cos_alpha = dxa / hypota;
    let sin_alpha = dya / hypota;
    let alpha = if dya > 0.0 {
        cos_alpha.acos()
    } else {
        -cos_alpha.acos()
    };

    let p1 = (p.0 - penwidth / 2.0 * sin_alpha, p.1 + penwidth / 2.0 * cos_alpha);

    let b = [p, base_right];
    let dxb = b[1].0 - b[0].0;
    let dyb = b[1].1 - b[0].1;
    let hypotb = f64::hypot(dxb, dyb);
    let cos_beta = dxb / hypotb;
    let beta = if dyb > 0.0 {
        cos_beta.acos()
    } else {
        -cos_beta.acos()
    };

    // angle between the A segment and the B segment in the reverse direction
    let beta_rev = beta - std::f64::consts::PI;
    let theta = beta_rev - alpha
        + if beta_rev - alpha <= -std::f64::consts::PI {
            2.0 * std::f64::consts::PI
        } else {
            0.0
        };
    debug_assert!(
        (0.0..=std::f64::consts::PI).contains(&theta),
        "theta out of range"
    );

    // check if the miter limit is exceeded according to
    // https://www.w3.org/TR/SVG2/painting.html#StrokeMiterlimitProperty
    let stroke_miterlimit = 4.0;
    let normalized_miter_length = 1.0 / (theta / 2.0).sin();

    let sin_beta = dyb / hypotb;
    let sin_beta_minus_pi = -sin_beta;
    let cos_beta_minus_pi = -cos_beta;
    let p2 = (
        p.0 + penwidth / 2.0 * sin_beta_minus_pi,
        p.1 - penwidth / 2.0 * cos_beta_minus_pi,
    );

    if normalized_miter_length > stroke_miterlimit {
        // fall back to bevel — the bevel is the triangle formed from the
        // three points P, P1 and P2, so a good enough approximation of the
        // miter point in this case is the crossing of P-P3 with P1-P2, which
        // is the same as the midpoint between P1 and P2.
        let pbevel = ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0);
        return Triangle { points: [pbevel, p1, p2] };
    }

    // length between P1 and P3 (and between P2 and P3)
    let l = penwidth / 2.0 / (theta / 2.0).tan();
    let p3 = (p1.0 + l * cos_alpha, p1.1 + l * sin_alpha);
    Triangle { points: [p3, p1, p2] }
}

/// C `arrow_type_normal0` (arrows.c:516-611) — the 5-point outline of one
/// normal arrow head, plus the returned visual start point `q`.
pub(crate) fn arrow_type_normal0(p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, [Pt; 5]) {
    let mut arrowwidth = 0.35;
    if penwidth > 4.0 {
        arrowwidth *= penwidth / 4.0;
    }

    let v = (-u.1 * arrowwidth, u.0 * arrowwidth);
    let mut q = (p.0 + u.0, p.1 + u.1);

    let mut delta_base = (0.0, 0.0);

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
    let big_p = if flag & ARR_MOD_INV != 0 { inv_tip } else { normal_tip };

    let mut delta_tip = (0.0, 0.0);

    if u.0 != 0.0 || u.1 != 0.0 {
        // phi = angle of arrow
        let cos_phi = big_p.0 / f64::hypot(big_p.0, big_p.1);
        let sin_phi = big_p.1 / f64::hypot(big_p.0, big_p.1);
        let phi = if big_p.1 > 0.0 {
            cos_phi.acos()
        } else {
            -cos_phi.acos()
        };

        if flag & ARR_MOD_LEFT != 0 {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p1 = line_join_shape.points[1];
            // alpha = angle of P -> P1
            let dx_p_p1 = p1.0 - big_p.0;
            let dy_p_p1 = p1.1 - big_p.1;
            let hypot_p_p1 = f64::hypot(dx_p_p1, dy_p_p1);
            let cos_alpha = dx_p_p1 / hypot_p_p1;
            let alpha = if dy_p_p1 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = hypot_p_p1 * gamma.cos();
            delta_tip = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        } else if flag & ARR_MOD_RIGHT != 0 {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p2 = line_join_shape.points[2];
            // alpha = angle of P -> P2
            let dx_p_p2 = p2.0 - big_p.0;
            let dy_p_p2 = p2.1 - big_p.1;
            let hypot_p_p2 = f64::hypot(dx_p_p2, dy_p_p2);
            let cos_alpha = dx_p_p2 / hypot_p_p2;
            let alpha = if dy_p_p2 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = hypot_p_p2 * gamma.cos();
            delta_tip = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        } else {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p3 = line_join_shape.points[0];
            delta_tip = (p3.0 - big_p.0, p3.1 - big_p.1);
        }
        delta_base = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
    }

    let mut a = [(0.0, 0.0); 5];
    let mut p = p;
    if flag & ARR_MOD_INV != 0 {
        p = (p.0 + delta_base.0, p.1 + delta_base.1);
        q = (q.0 + delta_base.0, q.1 + delta_base.1);
        a[0] = p;
        a[4] = p;
        a[1] = (p.0 - v.0, p.1 - v.1);
        a[2] = q;
        a[3] = (p.0 + v.0, p.1 + v.1);
        q.0 += delta_tip.0;
        q.1 += delta_tip.1;
    } else {
        p = (p.0 - delta_tip.0, p.1 - delta_tip.1);
        q = (q.0 - delta_tip.0, q.1 - delta_tip.1);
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

/// C `arrow_type_crow0` (arrows.c:632-772) — the 9-point outline of one crow
/// (or its inverted `vee` form), plus the returned visual start point `q`.
pub(crate) fn arrow_type_crow0(
    p: Pt,
    u: Pt,
    arrowsize: f64,
    penwidth: f64,
    flag: u32,
) -> (Pt, [Pt; 9]) {
    let mut arrowwidth = 0.45;
    if penwidth > 4.0 * arrowsize && (flag & ARR_MOD_INV) != 0 {
        arrowwidth *= penwidth / (4.0 * arrowsize);
    }

    let mut shaftwidth = 0.0;
    if penwidth > 1.0 && (flag & ARR_MOD_INV) != 0 {
        // the `arrowsize` divisor cancels the arrowsize term already in `u`
        shaftwidth = 0.05 * (penwidth - 1.0) / arrowsize;
    }

    let v = (-u.1 * arrowwidth, u.0 * arrowwidth);
    let w = (-u.1 * shaftwidth, u.0 * shaftwidth);
    let mut q = (p.0 + u.0, p.1 + u.1);
    let m = (p.0 + u.0 * 0.5, p.1 + u.1 * 0.5);

    let mut delta_base = (0.0, 0.0);

    let origin = (0.0, 0.0);
    let v_inv = (-v.0, -v.1);
    let normal_left = if flag & ARR_MOD_RIGHT != 0 { origin } else { v };
    let normal_right = if flag & ARR_MOD_LEFT != 0 { origin } else { v_inv };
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
    let normal_tip = u;
    let inv_tip = (-u.0, -u.1);
    let big_p = if flag & ARR_MOD_INV != 0 { inv_tip } else { normal_tip };

    let mut delta_tip = (0.0, 0.0);

    if u.0 != 0.0 || u.1 != 0.0 {
        // phi = angle of arrow
        let cos_phi = big_p.0 / f64::hypot(big_p.0, big_p.1);
        let sin_phi = big_p.1 / f64::hypot(big_p.0, big_p.1);
        let phi = if big_p.1 > 0.0 {
            cos_phi.acos()
        } else {
            -cos_phi.acos()
        };

        if (flag & ARR_MOD_LEFT != 0 && flag & ARR_MOD_INV != 0)
            || (flag & ARR_MOD_RIGHT != 0 && flag & ARR_MOD_INV == 0)
        {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p2 = line_join_shape.points[2];
            // alpha = angle of P -> P2
            let dx_p_p2 = p2.0 - big_p.0;
            let dy_p_p2 = p2.1 - big_p.1;
            let hypot_p_p2 = f64::hypot(dx_p_p2, dy_p_p2);
            let cos_alpha = dx_p_p2 / hypot_p_p2;
            let alpha = if dy_p_p2 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = hypot_p_p2 * gamma.cos();
            delta_tip = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        } else if (flag & ARR_MOD_LEFT != 0 && flag & ARR_MOD_INV == 0)
            || (flag & ARR_MOD_RIGHT != 0 && flag & ARR_MOD_INV != 0)
        {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p1 = line_join_shape.points[1];
            // alpha = angle of P -> P1
            let dx_p_p1 = p1.0 - big_p.0;
            let dy_p_p1 = p1.1 - big_p.1;
            let hypot_p_p1 = f64::hypot(dx_p_p1, dy_p_p1);
            let cos_alpha = dx_p_p1 / hypot_p_p1;
            let alpha = if dy_p_p1 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = hypot_p_p1 * gamma.cos();
            delta_tip = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        } else {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p3 = line_join_shape.points[0];
            delta_tip = (p3.0 - big_p.0, p3.1 - big_p.1);
        }
        if flag & ARR_MOD_INV != 0 {
            // vee
            delta_base = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
        } else {
            // the left and right "toes" of the crow extend in the direction
            // of the arrow by the same amount. Their shape is not affected by
            // the 'l' or 'r' modifiers. Here we use the right "toe" to
            // calculate the extension. This is ok even if it's not actually
            // rendered when the 'l' modifier is used.
            let toe_base_left = (m.0 - q.0 + w.0, m.1 - q.1 + w.1);
            let toe_base_right = origin;
            let toe_p = (v.0 - u.0, v.1 - u.1);
            let toe_line_join_shape = miter_shape(toe_base_left, toe_p, toe_base_right, penwidth);
            let p1 = toe_line_join_shape.points[1];
            // alpha = angle of toe_P -> P1
            let dx_p_p1 = p1.0 - toe_p.0;
            let dy_p_p1 = p1.1 - toe_p.1;
            let hypot_p_p1 = f64::hypot(dx_p_p1, dy_p_p1);
            let cos_alpha = dx_p_p1 / hypot_p_p1;
            let alpha = if dy_p_p1 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = -hypot_p_p1 * gamma.cos();
            delta_base = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        }
    }

    let mut a = [(0.0, 0.0); 9];
    let mut p = p;
    if flag & ARR_MOD_INV != 0 {
        // vee
        p = (p.0 - delta_tip.0, p.1 - delta_tip.1);
        q = (q.0 - delta_tip.0, q.1 - delta_tip.1);
        a[0] = p;
        a[8] = p;
        a[1] = (q.0 - v.0, q.1 - v.1);
        a[2] = (m.0 - w.0, m.1 - w.1);
        a[3] = (q.0 - w.0, q.1 - w.1);
        a[4] = q;
        a[5] = (q.0 + w.0, q.1 + w.1);
        a[6] = (m.0 + w.0, m.1 + w.1);
        a[7] = (q.0 + v.0, q.1 + v.1);
        q.0 -= delta_base.0;
        q.1 -= delta_base.1;
    } else {
        // crow
        p = (p.0 + delta_base.0, p.1 + delta_base.1);
        q = (q.0 + delta_base.0, q.1 + delta_base.1);
        a[0] = q;
        a[8] = q;
        a[1] = (p.0 - v.0, p.1 - v.1);
        a[2] = (m.0 - w.0, m.1 - w.1);
        a[3] = (p.0 + delta_base.0, p.1 + delta_base.1);
        a[4] = (p.0 + delta_base.0, p.1 + delta_base.1);
        a[5] = (p.0 + delta_base.0, p.1 + delta_base.1);
        a[6] = (m.0 + w.0, m.1 + w.1);
        a[7] = (p.0 + v.0, p.1 + v.1);
        q.0 += delta_tip.0;
        q.1 += delta_tip.1;
    }
    (q, a)
}

/// C `arrow_type_diamond0` (arrows.c:926-966) — the 5-point outline of one
/// diamond arrow head, plus the returned visual start point `q`.
pub(crate) fn arrow_type_diamond0(p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, [Pt; 5]) {
    let v = (-u.1 / 3.0, u.0 / 3.0);
    let mut r = (p.0 + u.0 / 2.0, p.1 + u.1 / 2.0);
    let mut q = (p.0 + u.0, p.1 + u.1);

    let origin = (0.0, 0.0);
    let unmod_left = (-0.5 * u.0 - v.0, -0.5 * u.1 - v.1);
    let unmod_right = (-0.5 * u.0 + v.0, -0.5 * u.1 + v.1);
    let base_left = if flag & ARR_MOD_RIGHT != 0 {
        origin
    } else {
        unmod_left
    };
    let base_right = if flag & ARR_MOD_LEFT != 0 {
        origin
    } else {
        unmod_right
    };
    let tip = (-u.0, -u.1);
    let big_p = tip;

    let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
    let p3 = line_join_shape.points[0];

    let delta = (p3.0 - big_p.0, p3.1 - big_p.1);

    // move the arrow backwards to not visually overlap the node
    let p = (p.0 - delta.0, p.1 - delta.1);
    r = (r.0 - delta.0, r.1 - delta.1);
    q = (q.0 - delta.0, q.1 - delta.1);

    let mut a = [(0.0, 0.0); 5];
    a[0] = q;
    a[4] = q;
    a[1] = (r.0 + v.0, r.1 + v.1);
    a[2] = p;
    a[3] = (r.0 - v.0, r.1 - v.1);

    // return the visual starting point of the arrow outline
    q = (q.0 - delta.0, q.1 - delta.1);

    (q, a)
}

/// arrows.c:1182-1188.
fn arrow_length_generic(lenfact: f64, arrowsize: f64, _penwidth: f64, _flag: u32) -> f64 {
    lenfact * arrowsize * ARROW_LENGTH
}

/// arrows.c:1190-1227.  The asserts (full length, nominal base width) are
/// live in the reference build (INVARIANT-PANIC, DEV-009).
fn arrow_length_normal(lenfact: f64, arrowsize: f64, penwidth: f64, flag: u32) -> f64 {
    // set arrow end point at origin; generate an arrowhead vector along the
    // x-axis
    let p = (0.0, 0.0);
    let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);

    // arrow start point
    let (q, a) = arrow_type_normal0(p, u, penwidth, flag);

    let base1 = a[1];
    let base2 = a[3];
    let tip = a[2];
    let full_length = q.0;
    debug_assert!(full_length > 0.0, "non-positive full length");
    let nominal_length = (base1.0 - tip.0).abs();
    let nominal_base_width = base2.1 - base1.1;
    debug_assert!(nominal_base_width > 0.0, "non-positive nominal base width");
    // the full base width is proportionally scaled with the length
    let full_base_width = nominal_base_width * full_length / nominal_length;
    debug_assert!(full_base_width > 0.0, "non-positive full base width");

    // we want a small overlap between the edge path (stem) and the arrow to
    // avoid gaps between them in case the arrow has a corner towards the edge
    // path
    let overlap_at_base = penwidth / 2.0;
    // overlap the tip to a point where its width is equal to the penwidth.
    let length_where_width_is_penwidth = full_length * penwidth / full_base_width;
    let overlap_at_tip = length_where_width_is_penwidth;

    let overlap = if flag & ARR_MOD_INV != 0 {
        overlap_at_tip
    } else {
        overlap_at_base
    };

    // arrow length is the x value of the start point since the arrow points
    // along the positive x axis and ends at origin
    full_length - overlap
}

/// arrows.c:1229-1254 — the `tee` begins and ends with a polyline which does
/// not extend visually beyond its starting point, so penwidth only matters
/// where the polygon part extends the polyline at the start or end points
/// (the second `if` tests the *start* extension, exactly like C — arrows.c:
/// 1249, BUG(port) not reproduced as a fix).
fn arrow_length_tee(lenfact: f64, arrowsize: f64, penwidth: f64, _flag: u32) -> f64 {
    let nominal_length = lenfact * arrowsize * ARROW_LENGTH;
    let mut length = nominal_length;

    // see the 'arrow_type_tee' function for the magical constants used below
    let polygon_extend_over_polyline_at_start = penwidth / 2.0 - (1.0 - 0.6) * nominal_length;
    if polygon_extend_over_polyline_at_start > 0.0 {
        length += polygon_extend_over_polyline_at_start;
    }

    let polygon_extend_over_polyline_at_end = penwidth / 2.0 - 0.2 * nominal_length;
    if polygon_extend_over_polyline_at_start > 0.0 {
        length += polygon_extend_over_polyline_at_end;
    }

    length
}

/// arrows.c:1256-1265.
fn arrow_length_box(lenfact: f64, arrowsize: f64, penwidth: f64, _flag: u32) -> f64 {
    // The `box` arrow shape begins with a polyline which doesn't extend
    // visually beyond its starting point, so we only have to take penwidth
    // into account at the end point.
    lenfact * arrowsize * ARROW_LENGTH + penwidth / 2.0
}

/// arrows.c:1267-1306.  Asserts live in the reference build (DEV-009).
fn arrow_length_diamond(lenfact: f64, arrowsize: f64, penwidth: f64, flag: u32) -> f64 {
    // set arrow end point at origin; generate an arrowhead vector along the
    // x-axis
    let p = (0.0, 0.0);
    let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);

    // arrow start point
    let (q, a) = arrow_type_diamond0(p, u, penwidth, flag);

    // calculate overlap using a triangle with its base at the left and right
    // corners of the diamond and its tip at the end point
    let base1 = a[3];
    let base2 = a[1];
    let tip = a[2];
    let full_length = q.0 / 2.0;
    debug_assert!(full_length > 0.0, "non-positive full length");
    let nominal_length = (base1.0 - tip.0).abs();
    let nominal_base_width = base2.1 - base1.1;
    debug_assert!(nominal_base_width > 0.0, "non-positive nominal base width");
    // the full base width is proportionally scaled with the length
    let full_base_width = nominal_base_width * full_length / nominal_length;
    debug_assert!(full_base_width > 0.0, "non-positive full base width");

    // we want a small overlap between the edge path (stem) and the arrow to
    // avoid gaps between them in case the arrow has a corner towards the edge
    // path
    //
    // overlap the tip to a point where its width is equal to the penwidth
    let length_where_width_is_penwidth = full_length * penwidth / full_base_width;
    let overlap_at_tip = length_where_width_is_penwidth;

    let overlap = overlap_at_tip;

    // arrow length is the x value of the start point since the arrow points
    // along the positive x axis and ends at origin
    2.0 * full_length - overlap
}

/// arrows.c:1308-1313.
fn arrow_length_dot(lenfact: f64, arrowsize: f64, penwidth: f64, _flag: u32) -> f64 {
    lenfact * arrowsize * ARROW_LENGTH + penwidth
}

/// arrows.c:1315-1320.
fn arrow_length_curve(lenfact: f64, arrowsize: f64, penwidth: f64, _flag: u32) -> f64 {
    lenfact * arrowsize * ARROW_LENGTH + penwidth / 2.0
}

/// arrows.c:1322-1361.  Asserts live in the reference build (DEV-009).
fn arrow_length_crow(lenfact: f64, arrowsize: f64, penwidth: f64, flag: u32) -> f64 {
    // set arrow end point at origin; generate an arrowhead vector along the
    // x-axis
    let p = (0.0, 0.0);
    let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);

    // arrow start point
    let (q, a) = arrow_type_crow0(p, u, arrowsize, penwidth, flag);

    let base1 = a[1];
    let base2 = a[7];
    let tip = a[0];
    let shaft1 = a[3];
    let full_length = q.0;
    debug_assert!(full_length > 0.0, "non-positive full length");
    let full_length_without_shaft = full_length - (base1.0 - shaft1.0);
    debug_assert!(
        full_length_without_shaft > 0.0,
        "non-positive full length without shaft"
    );
    let nominal_length = (base1.0 - tip.0).abs();
    let nominal_base_width = base2.1 - base1.1;
    debug_assert!(nominal_base_width > 0.0, "non-positive nominal base width");
    // the full base width is proportionally scaled with the length
    let full_base_width = nominal_base_width * full_length_without_shaft / nominal_length;
    debug_assert!(full_base_width > 0.0, "non-positive full base width");

    // we want a small overlap between the edge path (stem) and the arrow to
    // avoid gaps between them in case the arrow has a corner towards the edge
    // path
    let overlap_at_base = penwidth / 2.0;
    // overlap the tip to a point where its width is equal to the penwidth.
    let length_where_width_is_penwidth =
        full_length_without_shaft * penwidth / full_base_width;
    let overlap_at_tip = length_where_width_is_penwidth;

    let overlap = if flag & ARR_MOD_INV != 0 {
        overlap_at_base
    } else {
        overlap_at_tip
    };
    // arrow length is the x value of the start point since the arrow points
    // along the positive x axis and ends at origin
    full_length - overlap
}

/// The `Arrowtypes` `len` slot's C signature: `double (*)(double lenfact,
/// double arrowsize, double penwidth, uint32_t flag)`.
type ArrowLenFn = fn(f64, f64, f64, u32) -> f64;

/// The `Arrowtypes` `len` slots (arrows.c:146-160), as the `(type, lenfact,
/// len)` triples the walk below dispatches on; the `gen` slots are the
/// renderer's (`rich::spline`) and have no engine-side consumer.
const ARROWTYPES: &[(u32, f64, ArrowLenFn)] = &[
    (ARR_TYPE_NORM, 1.0, arrow_length_normal),
    (ARR_TYPE_CROW, 1.0, arrow_length_crow),
    (ARR_TYPE_TEE, 0.5, arrow_length_tee),
    (ARR_TYPE_BOX, 1.0, arrow_length_box),
    (ARR_TYPE_DIAMOND, 1.2, arrow_length_diamond),
    (ARR_TYPE_DOT, 0.8, arrow_length_dot),
    (ARR_TYPE_CURVE, 1.0, arrow_length_curve),
    (ARR_TYPE_GAP, 0.5, arrow_length_generic),
];

/// C `arrow_length(e, flag)` (arrows.c:253-283) — the per-slot table walk;
/// the caller resolves the edge's `penwidth` (`late_double(e, E_penwidth,
/// 1.0, 0.0)`) and `arrowsize` (`late_double(e, E_arrowsz, 1.0, 0.0)`),
/// which the C signature reads off the edge itself.  Zero `arrowsize`
/// disables arrows.
pub(crate) fn arrow_length(penwidth: f64, arrowsize: f64, flag: u32) -> f64 {
    let mut length = 0.0;

    if arrowsize == 0.0 {
        return 0.0;
    }

    for i in 0..NUMB_OF_ARROW_HEADS {
        // we don't simply index with flag because arrowtypes are not
        // necessarily sorted
        let f = (flag >> (i as u32 * BITS_PER_ARROW)) & ((1 << BITS_PER_ARROW_TYPE) - 1);
        for arrowtype in ARROWTYPES {
            if f == arrowtype.0 {
                let arrow_flag =
                    (flag >> (i as u32 * BITS_PER_ARROW)) & ((1 << BITS_PER_ARROW) - 1);
                length += (arrowtype.2)(arrowtype.1, arrowsize, penwidth, arrow_flag);
                break;
            }
        }
    }
    length
}

// ---------------------------------------------------------------------------
// The clip_and_install section (splines.c:234-313, arrows.c:285-337) — the
// T6b promotion of `rich::spline`'s M0 transcription into `common` (the
// once-rule, RULEBOOK §4): the dot router (dotsplines.c:1418/:2165's
// clip_and_install) and the rich (nop) router share the one implementation.
// The dot-side half — `new_spline`'s ED_spl install, the reversed-flat swap,
// the arrow_flags/merge resolution — stays in `layout::dot::dotsplines`,
// which calls this for the pure clip+arrow geometry.
//
// `arrow_length` above is C's per-slot table walk (arrows.c:253-283), so
// the clip lengths here are exact for every arrow type, not just the
// single-normal-arrow corpus the M0 reduction covered (verified
// value-identical for that corpus: one ARR_TYPE_NORM slot with no mods
// walks to the same `arrow_length_normal` call).
// ---------------------------------------------------------------------------

/// C: `MILLIPOINT` (geom.h) — the `APPROXEQPT` tolerance.
pub const MILLIPOINT: f64 = 0.001;

/// C: `DIST(p, q)` (geom.h:55-56 — `sqrt` of the plain sum of squares).
fn dist(p: Pt, q: Pt) -> f64 {
    let dx = p.0 - q.0;
    let dy = p.1 - q.1;
    (dx * dx + dy * dy).sqrt()
}

/// C: `APPROXEQPT(p, q, eps)` (geom.h).
fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    dist(p, q) <= eps
}

/// The shape a spline end is clipped against (`ND_shape` + `insidefn`).
/// `None` is C's `ND_shape(n) == NULL` (virtual nodes) — no clip.  The
/// trailing `rankdir` is C's `GD_rankdir2` low bits, which both inside
/// functions rotate the point by (`90 * GD_rankdir`, shapes.c:2416/:3771);
/// the M0 TB-only callers pass 0.
pub enum EndShape<'a> {
    /// a `poly_fns` shape: the resolved polygon plus the node's measured
    /// dims (`poly_inside`, shapes.c:2401).
    Poly(
        &'a crate::common::shape::PolyInfo,
        &'a crate::common::shape::NodeDims,
        u8,
    ),
    /// the record's root field plus the node's `penwidth` attribute
    /// (`record_inside`, shapes.c:3762), and the rankdir.
    Record(&'a crate::common::shape::Field, f64, u8),
    /// `epsf_inside` (shapes.c:3992): the `ND_lw`/`ND_rw`/`ND_ht` box, and
    /// the rankdir.
    Epsf(&'a crate::common::shape::NodeDims, u8),
    /// C's `ND_shape(n) == NULL || insidefn == NULL`.
    None,
}

/// The inside test for a spline end (`ND_shape`'s `insidefn` with the port
/// box, if any).
fn has_shape(shape: &EndShape<'_>) -> bool {
    !matches!(shape, EndShape::None)
}

fn inside_test(shape: &EndShape<'_>, bp: Option<&(Pt, Pt)>, p: Pt) -> bool {
    match shape {
        EndShape::Poly(info, nd, rankdir) => {
            crate::common::shape::poly_inside_rankdir(info, nd, bp, p, *rankdir)
        }
        EndShape::Record(root, pw, rankdir) => {
            crate::common::shape::record_inside_rankdir(root, bp.copied(), *pw, p, *rankdir)
        }
        EndShape::Epsf(dims, rankdir) => crate::common::shape::epsf_inside_rankdir(dims, p, *rankdir),
        EndShape::None => false,
    }
}

/// The `bezier` header fields the arrow clips write (C mutates the caller's
/// record in place; the two callers — the promoted [`clip_and_install`] and
/// `compound.c`'s `nbez` — carry this sub-record).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BezierEnds {
    pub sflag: u32,
    pub eflag: u32,
    pub sp: Pt,
    pub ep: Pt,
}

/// C: `arrowStartClip` (arrows.c:313-337) — trim the spline's tail to the
/// arrow length, writing the trimmed window back into `ps` and the record's
/// `sflag`/`sp`.
#[allow(clippy::too_many_arguments)]
pub fn arrow_start_clip(
    penwidth: f64,
    arrowsize: f64,
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut BezierEnds,
    sflag: u32,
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
        let sp0 = spl.sp;
        crate::common::shape::bezier::bezier_clip(&|p| dist(p, sp0) <= slen, &mut sp, false);
    }
    ps[startp] = sp[3];
    ps[startp + 1] = sp[2];
    ps[startp + 2] = sp[1];
    ps[startp + 3] = sp[0];
    startp
}

/// C: `arrowEndClip` (arrows.c:285-312) — the head-end twin.
#[allow(clippy::too_many_arguments)]
pub fn arrow_end_clip(
    penwidth: f64,
    arrowsize: f64,
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut BezierEnds,
    eflag: u32,
) -> usize {
    let elen = arrow_length(penwidth, arrowsize, eflag);
    spl.eflag = eflag;
    spl.ep = ps[endp + 3];
    let mut endp = endp;
    if endp > startp && dist(ps[endp], ps[endp + 3]) < elen {
        endp -= 3;
    }
    // C reverses the window so sp[0] (the boundary point) is the head end
    let mut sp = [spl.ep, ps[endp + 2], ps[endp + 1], ps[endp]];
    if elen > 0.0 {
        let ep = spl.ep;
        crate::common::shape::bezier::bezier_clip(&|p| dist(p, ep) <= elen, &mut sp, true);
    }
    ps[endp] = sp[3];
    ps[endp + 1] = sp[2];
    ps[endp + 2] = sp[1];
    ps[endp + 3] = sp[0];
    endp
}

/// C: `shape_clip0` (splines.c:159-180) — the shared primitive is
/// [`crate::common::shape::bezier::shape_clip0`], the once-rule home.
fn shape_clip0(inside: &dyn Fn(Pt) -> bool, coord: Pt, curve: &mut [Pt; 4], left_inside: bool) {
    crate::common::shape::bezier::shape_clip0(inside, coord, curve, left_inside)
}

/// C: `clip_and_install`'s pure clip half (splines.c:266-311): clip both
/// ends to the node shapes, clip the arrows, and grow `bb` per three-point
/// segment (`update_bb_bz`, emit.c:754).  The caller does the ED_spl
/// install and the reversed-flat node swap around it — this fn's `tail_*`/
/// `head_*` arguments are the (possibly swapped) clip sides, and its
/// `sflag0`/`eflag0` the post-`arrow_clip` resolution.
#[allow(clippy::too_many_arguments)] // C's parameter list, transcribed
pub fn clip_and_install(
    ps: &[Pt],
    tail_shape: &EndShape<'_>,
    head_shape: &EndShape<'_>,
    tail_coord: Pt,
    head_coord: Pt,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    sflag0: u32,
    eflag0: u32,
    tail_penwidth: f64,
    head_penwidth: f64,
    tail_arrowsize: f64,
    head_arrowsize: f64,
    bb: &mut (Pt, Pt),
    ortho: bool,
) -> Bezier {
    let pn = ps.len();
    let mut ps = ps.to_vec();
    let mut ends = BezierEnds::default();

    // spline may be interior to node
    let start;
    let end;
    if tail_port.clip && has_shape(tail_shape) {
        let bp = tail_port.bp.as_ref();
        let test = |p: Pt| inside_test(tail_shape, bp, p);
        let mut s = 0usize;
        while s < pn.saturating_sub(4) {
            let p2 = (ps[s + 3].0 - tail_coord.0, ps[s + 3].1 - tail_coord.1);
            if !test(p2) {
                break;
            }
            s += 3;
        }
        let mut seg = [ps[s], ps[s + 1], ps[s + 2], ps[s + 3]];
        shape_clip0(&test, tail_coord, &mut seg, true);
        ps[s..s + 4].copy_from_slice(&seg);
        start = s;
    } else {
        start = 0;
    }
    if head_port.clip && has_shape(head_shape) {
        let bp = head_port.bp.as_ref();
        let test = |p: Pt| inside_test(head_shape, bp, p);
        let mut e = pn.saturating_sub(4);
        while e > 0 {
            let p2 = (ps[e].0 - head_coord.0, ps[e].1 - head_coord.1);
            if !test(p2) {
                break;
            }
            e -= 3;
        }
        let mut seg = [ps[e], ps[e + 1], ps[e + 2], ps[e + 3]];
        shape_clip0(&test, head_coord, &mut seg, false);
        ps[e..e + 4].copy_from_slice(&seg);
        end = e;
    } else {
        end = pn.saturating_sub(4);
    }
    let mut start = start;
    let mut end = end;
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
    // arrow_clip's two halves (splines.c:88-97): `info->isOrtho` runs
    // arrowOrthoClip (one call, both flags); the plain arm runs the
    // start/end clips in order
    if ortho {
        arrow_ortho_clip(
            tail_penwidth.max(head_penwidth),
            tail_arrowsize.max(head_arrowsize),
            &mut ps,
            start,
            end,
            &mut ends,
            sflag0,
            eflag0,
        );
    } else {
        if sflag0 != 0 {
            start = arrow_start_clip(
                tail_penwidth,
                tail_arrowsize,
                &mut ps,
                start,
                end,
                &mut ends,
                sflag0,
            );
        }
        if eflag0 != 0 {
            end = arrow_end_clip(
                head_penwidth,
                head_arrowsize,
                &mut ps,
                start,
                end,
                &mut ends,
                eflag0,
            );
        }
    }
    // install: the list carries every point from `start` through `end + 3`,
    // and the box grows per three-point segment
    let mut list: Vec<Pt> = Vec::new();
    let mut i = start;
    while i < end + 4 {
        list.push(ps[i]);
        let j = i + 1;
        if j >= end + 4 {
            break;
        }
        list.push(ps[j]);
        list.push(ps[j + 1]);
        let cp = [ps[i], ps[j], ps[j + 1], ps[j + 2]];
        crate::common::shape::bezier::update_bb_bz(bb, &cp);
        i = j + 2;
    }
    Bezier {
        list,
        sflag: ends.sflag,
        eflag: ends.eflag,
        sp: ends.sp,
        ep: ends.ep,
    }
}

// ---------------------------------------------------------------------------
// the self-edge router — lib/common/splines.c's `makeSelfEdge` family
// (convert_sides_to_points :772-805, selfBottom :807, selfTop :877, selfRight
// :984, selfLeft :1055, makeSelfEdge :1162-1197), shared by dot and the
// neato family; the neato-family caller is `makeSelfArcs`
// (neatosplines.c:202-218).
// ---------------------------------------------------------------------------

/// `SELF_EDGE_SIZE` (splines.c:26) — the default self-arc clearance.
pub const SELF_EDGE_SIZE: f64 = 18.0;

/// One self-arc's router view plus its label write-back: everything the C
/// family reads off `edges[i]`/`agtail(e)` (`ED_tail_port.p` already
/// translated by `ND_coord`, the side bits, the node's `gv_nodesize` pair,
/// `GD_flip`) and everything it writes back (`ED_label(e)->pos`/`->set`).
pub struct SelfArc {
    /// `add_pointf(ND_coord(n), ED_tail_port(e).p)`.
    pub tp: Pt,
    /// `add_pointf(ND_coord(n), ED_head_port(e).p)`.
    pub hp: Pt,
    /// `ND_coord(n)`.
    pub np: Pt,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    /// `ED_tail_port(e).side`.
    pub tail_side: u8,
    /// `ED_head_port(e).side`.
    pub head_side: u8,
    /// `GD_flip(agraphof(agtail(e)))`.
    pub flip: bool,
    /// `ED_label(e)->dimen` when the record exists (the plain `label`
    /// attribute — not the head/tail labels).
    pub label_dimen: Option<Pt>,
    /// the `ED_label(e)->pos`/`->set` write-back (`None` keeps `set` false).
    pub label_pos: Option<Pt>,
}

/// `convert_sides_to_points` (splines.c:772-805) — the cumulative side-value
/// pair code (`0` when either side is not a single compass side).
fn convert_sides_to_points(tail_side: u8, head_side: u8) -> i32 {
    const VERTICES: [u8; 8] = [12, 4, 6, 2, 3, 1, 9, 8];
    let head_i = VERTICES.iter().position(|&v| v == head_side);
    let tail_i = VERTICES.iter().position(|&v| v == tail_side);
    match (tail_i, head_i) {
        (Some(t), Some(h)) => ((t + 1) * 10 + (h + 1)) as i32,
        _ => 0,
    }
}

/// `makeSelfEdge` (splines.c:1162-1197) — the routing dispatch, biased right
/// (dot's convention), then the four direction routers.  `clip(i, points)`
/// is the caller's `clip_and_install(e, aghead(e), points, 7, sinfo)` per
/// arc, in `edges` order (the label height feedback flows through
/// [`SelfArc`]'s mutable state, exactly like C's local `dy`/`dx` carries).
pub fn make_self_edge(arcs: &mut [SelfArc], sizex: f64, sizey: f64, clip: &mut dyn FnMut(usize, [Pt; 7])) {
    let cnt = arcs.len();
    let e0_side_t = arcs[0].tail_side;
    let e0_side_h = arcs[0].head_side;
    // `(!ED_tail_port(e).defined && !ED_head_port(e).defined)` — the
    // port-free arc is the shape whose side bits are 0 (the caller passes
    // ED_tail_port(e).side / ED_head_port(e).side verbatim; a portless arc
    // has both at 0).
    let portless = e0_side_t == 0 && e0_side_h == 0;
    if portless
        || (e0_side_t & SIDE_LEFT == 0
            && e0_side_h & SIDE_LEFT == 0
            && (e0_side_t != e0_side_h || e0_side_t & (SIDE_TOP | SIDE_BOTTOM) == 0))
    {
        self_right(arcs, cnt, sizex, sizey, clip);
    } else if e0_side_t & SIDE_LEFT != 0 || e0_side_h & SIDE_LEFT != 0 {
        if e0_side_t & SIDE_RIGHT != 0 || e0_side_h & SIDE_RIGHT != 0 {
            self_top(arcs, cnt, sizex, sizey, clip);
        } else {
            self_left(arcs, cnt, sizex, sizey, clip);
        }
    } else if e0_side_t & SIDE_TOP != 0 {
        self_top(arcs, cnt, sizex, sizey, clip);
    } else if e0_side_t & SIDE_BOTTOM != 0 {
        self_bottom(arcs, cnt, sizex, sizey, clip);
    } else {
        // C's `else assert(0)` — the dispatch above is exhaustive over the
        // side bits, so this arm is dead by construction
        unreachable!("makeSelfEdge dispatch (splines.c:1195 assert(0))");
    }
}

/// `selfRight` (splines.c:984-1053).
fn self_right(arcs: &mut [SelfArc], cnt: usize, stepx: f64, sizey: f64, clip: &mut dyn FnMut(usize, [Pt; 7])) {
    let (a0_np, a0_tp, a0_hp, a0_rw, a0_tp_s, a0_hp_s) = (
        arcs[0].np, arcs[0].tp, arcs[0].hp, arcs[0].rw,
        arcs[0].tail_side, arcs[0].head_side,
    );
    let stepy = (sizey / 2.0 / cnt as f64).max(2.0);
    let np = a0_np;
    let (tp, hp) = (a0_tp, a0_hp);
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let mut dx = a0_rw;
    let mut dy = 0.0f64;
    // the point_pair adjustment (splines.c:1005-1010): the top-right/
    // bottom-right corner pairs — exact box corners share the other port's
    // y — run the arc the other way
    let pair = convert_sides_to_points(a0_tp_s, a0_hp_s);
    if (pair == 32 || pair == 65) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = dx.min(3.0 * (np.0 + dx - tp.0));
    let mut hx = dx.min(3.0 * (np.0 + dx - hp.0));
    for (i, arc) in arcs.iter_mut().enumerate() {
        let (tp, hp) = (arc.tp, arc.hp);
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points: [Pt; 7] = [
            tp,
            (tp.0 + tx / 3.0, tp.1 + dy),
            (np.0 + dx, tp.1 + dy),
            (np.0 + dx, (tp.1 + hp.1) / 2.0),
            (np.0 + dx, hp.1 - dy),
            (hp.0 + hx / 3.0, hp.1 - dy),
            hp,
        ];
        if let Some(dim) = arc.label_dimen {
            let width = if arc.flip { dim.1 } else { dim.0 };
            arc.label_pos = Some((np.0 + dx + width / 2.0, np.1));
            if width > stepx {
                dx += width - stepx;
            }
        }
        clip(i, points);
    }
}

/// `selfLeft` (splines.c:1055-1128).
fn self_left(arcs: &mut [SelfArc], cnt: usize, stepx: f64, sizey: f64, clip: &mut dyn FnMut(usize, [Pt; 7])) {
    let a0 = &arcs[0];
    let stepy = (sizey / 2.0 / cnt as f64).max(2.0);
    let np = a0.np;
    let (tp, hp) = (a0.tp, a0.hp);
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let mut dx = a0.lw;
    let mut dy = 0.0f64;
    let pair = convert_sides_to_points(a0.tail_side, a0.head_side);
    if (pair == 12 || pair == 67) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = dx.min(3.0 * (tp.0 + dx - np.0));
    let mut hx = dx.min(3.0 * (hp.0 + dx - np.0));
    for (i, arc) in arcs.iter_mut().enumerate() {
        let (tp, hp) = (arc.tp, arc.hp);
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points: [Pt; 7] = [
            tp,
            (tp.0 - tx / 3.0, tp.1 + dy),
            (np.0 - dx, tp.1 + dy),
            (np.0 - dx, (tp.1 + hp.1) / 2.0),
            (np.0 - dx, hp.1 - dy),
            (hp.0 - hx / 3.0, hp.1 - dy),
            hp,
        ];
        if let Some(dim) = arc.label_dimen {
            let width = if arc.flip { dim.1 } else { dim.0 };
            arc.label_pos = Some((np.0 - dx - width / 2.0, np.1));
            if width > stepx {
                dx += width - stepx;
            }
        }
        clip(i, points);
    }
}

/// `selfTop` (splines.c:877-975) — C's `stepy` parameter (the caller's
/// `sizey`) is the per-arc rise; only the horizontal separation computes
/// from `sizex`.
fn self_top(arcs: &mut [SelfArc], cnt: usize, sizex: f64, stepy: f64, clip: &mut dyn FnMut(usize, [Pt; 7])) {
    let a0 = &arcs[0];
    let stepx = (sizex / 2.0 / cnt as f64).max(2.0);
    let np = a0.np;
    let (tp, hp) = (a0.tp, a0.hp);
    let sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = a0.ht / 2.0;
    let mut dx = 0.0f64;
    let pair = convert_sides_to_points(a0.tail_side, a0.head_side);
    match pair {
        15 => dx = sgn * (a0.rw - (hp.0 - np.0) + stepx),
        38 => dx = sgn * (a0.lw - (np.0 - hp.0) + stepx),
        41 | 48 => dx = sgn * (a0.rw - (tp.0 - np.0) + stepx),
        14 | 37 | 47 | 51 | 57 | 58 => {
            dx = sgn * ((a0.lw - (np.0 - tp.0) + (a0.rw - (hp.0 - np.0))) / 3.0)
        }
        73 => dx = sgn * (a0.lw - (np.0 - tp.0) + stepx),
        83 => dx = sgn * (a0.lw - (np.0 - tp.0)),
        84 => dx = sgn * ((a0.lw - (np.0 - tp.0) + (a0.rw - (hp.0 - np.0))) / 2.0 + stepx),
        74 | 75 | 85 => {
            dx = sgn * ((a0.lw - (np.0 - tp.0) + (a0.rw - (hp.0 - np.0))) / 2.0 + 2.0 * stepx)
        }
        _ => {}
    }
    let mut ty = dy.min(3.0 * (np.1 + dy - tp.1));
    let mut hy = dy.min(3.0 * (np.1 + dy - hp.1));
    for (i, arc) in arcs.iter_mut().enumerate() {
        let (tp, hp) = (arc.tp, arc.hp);
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * stepx;
        let points: [Pt; 7] = [
            tp,
            (tp.0 + dx, tp.1 + ty / 3.0),
            (tp.0 + dx, np.1 + dy),
            ((tp.0 + hp.0) / 2.0, np.1 + dy),
            (hp.0 - dx, np.1 + dy),
            (hp.0 - dx, hp.1 + hy / 3.0),
            hp,
        ];
        if let Some(dim) = arc.label_dimen {
            let height = if arc.flip { dim.0 } else { dim.1 };
            arc.label_pos = Some((np.0, np.1 + dy + height / 2.0));
            if height > stepy {
                dy += height - stepy;
            }
        }
        clip(i, points);
    }
}

/// `selfBottom` (splines.c:807-875) — the [`self_top`] parameter shape.
fn self_bottom(arcs: &mut [SelfArc], cnt: usize, sizex: f64, stepy: f64, clip: &mut dyn FnMut(usize, [Pt; 7])) {
    let a0 = &arcs[0];
    let stepx = (sizex / 2.0 / cnt as f64).max(2.0);
    let np = a0.np;
    let (tp, hp) = (a0.tp, a0.hp);
    let mut sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = a0.ht / 2.0;
    let mut dx = 0.0f64;
    let pair = convert_sides_to_points(a0.tail_side, a0.head_side);
    if pair == 67 {
        sgn = -sgn;
    }
    let mut ty = dy.min(3.0 * (tp.1 + dy - np.1));
    let mut hy = dy.min(3.0 * (hp.1 + dy - np.1));
    for (i, arc) in arcs.iter_mut().enumerate() {
        let (tp, hp) = (arc.tp, arc.hp);
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * stepx;
        let points: [Pt; 7] = [
            tp,
            (tp.0 + dx, tp.1 - ty / 3.0),
            (tp.0 + dx, np.1 - dy),
            ((tp.0 + hp.0) / 2.0, np.1 - dy),
            (hp.0 - dx, np.1 - dy),
            (hp.0 - dx, hp.1 - hy / 3.0),
            hp,
        ];
        if let Some(dim) = arc.label_dimen {
            let height = if arc.flip { dim.0 } else { dim.1 };
            arc.label_pos = Some((np.0, np.1 - dy - height / 2.0));
            if height > stepy {
                dy += height - stepy;
            }
        }
        clip(i, points);
    }
}


/// C: `arrowOrthoClip` (arrows.c:350-437) — the ORTHO arm of `arrowClip`:
/// the axis-aligned polyline shrinks the ARROW (not the spline) to fit the
/// last segment at either end.  The two arrow lengths read the same edge
/// attributes `arrow_length(e, flag)` does (the penwidth/arrowsize pair).
#[allow(clippy::too_many_arguments)]
pub fn arrow_ortho_clip(
    penwidth: f64,
    arrowsize: f64,
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut BezierEnds,
    sflag: u32,
    eflag: u32,
) {
    let dist = |p: Pt, q: Pt| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
    if sflag != 0 && eflag != 0 && endp == startp {
        // the special case of two arrows on a single segment
        let p = ps[endp];
        let q = ps[endp + 3];
        let mut tlen = arrow_length(penwidth, arrowsize, sflag);
        let mut hlen = arrow_length(penwidth, arrowsize, eflag);
        let d = dist(p, q);
        if hlen + tlen >= d {
            hlen = d / 3.0;
            tlen = d / 3.0;
        }
        let s;
        let t;
        if p.1 == q.1 {
            // horizontal segment
            if p.0 < q.0 {
                t = (q.0 - hlen, p.1);
                s = (p.0 + tlen, p.1);
            } else {
                t = (q.0 + hlen, p.1);
                s = (p.0 - tlen, p.1);
            }
        } else {
            // vertical segment
            if p.1 < q.1 {
                t = (p.0, q.1 - hlen);
                s = (p.0, p.1 + tlen);
            } else {
                t = (p.0, q.1 + hlen);
                s = (p.0, p.1 - tlen);
            }
        }
        ps[endp] = s;
        ps[endp + 1] = s;
        ps[endp + 2] = t;
        ps[endp + 3] = t;
        spl.sflag = sflag;
        spl.sp = p;
        spl.eflag = eflag;
        spl.ep = q;
        return;
    }
    if eflag != 0 {
        let mut hlen = arrow_length(penwidth, arrowsize, eflag);
        let p = ps[endp];
        let q = ps[endp + 3];
        let d = dist(p, q);
        let maxd = 0.9 * d;
        if hlen >= maxd {
            // arrow too long
            hlen = maxd;
        }
        let r = if p.1 == q.1 {
            // horizontal segment
            if p.0 < q.0 {
                (q.0 - hlen, p.1)
            } else {
                (q.0 + hlen, p.1)
            }
        } else {
            // vertical segment
            if p.1 < q.1 {
                (p.0, q.1 - hlen)
            } else {
                (p.0, q.1 + hlen)
            }
        };
        ps[endp + 1] = p;
        ps[endp + 2] = r;
        ps[endp + 3] = r;
        spl.eflag = eflag;
        spl.ep = q;
    }
    if sflag != 0 {
        let mut tlen = arrow_length(penwidth, arrowsize, sflag);
        let p = ps[startp];
        let q = ps[startp + 3];
        let d = dist(p, q);
        let maxd = 0.9 * d;
        if tlen >= maxd {
            // arrow too long
            tlen = maxd;
        }
        let r = if p.1 == q.1 {
            // horizontal segment
            if p.0 < q.0 {
                (p.0 + tlen, p.1)
            } else {
                (p.0 - tlen, p.1)
            }
        } else {
            // vertical segment
            if p.1 < q.1 {
                (p.0, p.1 + tlen)
            } else {
                (p.0, p.1 - tlen)
            }
        };
        ps[startp] = r;
        ps[startp + 1] = r;
        ps[startp + 2] = q;
        spl.sflag = sflag;
        spl.sp = p;
    }
}
