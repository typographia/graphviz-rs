//! The spline primitives the nop engine and the renderers share: C's
//! `lib/common/arrows.c` arrow-name grammar (`arrow_flags` and its tables)
//! and `lib/neatogen/neatoinit.c`'s edge-`pos` grammar (`user_spline` plus
//! its `numFields`/`sscanf` helpers).
//!
//! M1 T2 (design §3.2's `splines` row): the nop2 user-spline capture moved
//! engine-side (`crate::layout::nop` fills `cgraph::model::Layout::splines`),
//! so the parser and the arrow-flag resolution it needs had to drop below the
//! engines — the once-rule (RULEBOOK §4) moves them here instead of
//! duplicating them into `layout/`.  `rich` consumes the same functions for
//! emit; the arrow *drawing* half (clips, `arrow_type_normal`) stays in
//! `rich::spline`, which imports from here.

use crate::cgraph::model::Bezier;

/// C `gv_isspace` — the byte set `numFields` and the spline scan skip.
pub(crate) fn gv_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}

/// C: `ARR_TYPE_*`/`ARR_MOD_*` (arrows.c:31-50).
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

/// C: `user_spline` (neatoinit.c:263-347) — an edge `pos` value reused as the
/// edge's spline, verbatim, when `Nop >= 2`.  The value is one or more
/// `;`-separated groups of 3n+1 points, each group optionally preceded by
/// `s,x,y` (tail anchor) and/or `e,x,y` (head anchor); an anchor seen anywhere
/// arms its side's arrow (`sflag`/`eflag`, the edge's resolved arrow types) on
/// every group.  `None` when the value is empty or malformed — C warns once
/// (`pos attribute for edge (%s,%s) doesn't have 3n+1 points` / `syntax error
/// in pos attribute for edge (%s,%s)`) and the edge is routed instead.  The
/// spline's own `bb` stays at C's zeroed `new_spline` value; nothing is
/// clipped here: the points are installed as given and the arrows draw at the
/// anchors.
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
        let mut list: Vec<(f64, f64)> = Vec::with_capacity(npts);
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
