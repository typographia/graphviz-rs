//! plain-text output (`-Tplain`) — the port of `write_plain`
//! (`lib/common/output.c:129-213`) together with the slice of the neato nop
//! pipeline whose numbers it prints.
//!
//! # The pipeline behind the bytes
//!
//! `dot -Knop1 -Tplain` prints the model state after `neato_layout`'s `Nop`
//! branch (neatoinit.c:1350-1361) plus `gv_postprocess(g, 0)`
//! (postproc.c:607-616). The numbers are reproduced in the same operation
//! order because they round through `%.5g`:
//!
//! 1. **Node/edge init** (`common_init_node`/`common_init_edge`,
//!    utils.c:427/505): `ND_width`/`ND_height` defaults, the label
//!    (`make_label`, labels.c:121 — object escapes, HTML entities, then the
//!    line split of `make_simple_label`) and the shape sizing
//!    (`poly_init`/`record_init`/`point_init`, shapes.c) that lifts the node
//!    size to fit the label.
//! 2. **Positions** (`user_pos`, neatoinit.c:75): the `pos` attribute's own
//!    numbers divided by `PSinputscale` (72) — cached by
//!    [`crate::gvc::layout`] in
//!    [`crate::cgraph::model::Layout::pos_attr`].
//! 3. **`init_nop(g, 1)`** (neatoinit.c:509): `adjustNodes`
//!    (adjust.c:999) - the shared `layout::neato::adjust` port, run after
//!    the edge scan; `normalize`/`scale` move the positions even for the
//!    default `overlap` (`adjustMode[0]` is `AM_NONE`, adjust.c:776), and
//!    the overlap solvers follow.  Then `compute_bb` (utils.c:633) over the
//!    node boxes;
//!    `neato_translate` (neatosplines.c:992) moves the bbox LL to the
//!    origin; `neato_set_aspect` (neatosplines.c:1111) assigns
//!    `ND_coord = 72 * ND_pos`; `spline_edges0` routes straight-line Béziers
//!    (`makeStraightEdges`, routespl.c:975) clipped to the node shapes
//!    (`clip_and_install` + `bezier_clip`'s 0.5pt bisection, splines.c:107),
//!    trimmed by the arrowhead (`arrowEndClip`, arrows.c:285), offset
//!    perpendicularly for parallel edges and routed by `makeSelfEdge`'s
//!    self-arc router family (splines.c:1162-1200) for self arcs.  A nop2
//!    run whose edge carries a 3n+1 `pos` skips all of that for that edge:
//!    `user_spline` (neatoinit.c:263-347) installs the value as `ED_spl`
//!    before `compute_bb`, `translateE` moves it with the drawing, and
//!    `spline_edges_`' `useEdges` arm (neatosplines.c:592, :655) leaves it
//!    alone.
//! 4. **`gv_postprocess(g, 0)`**: `place_graph_label` (postproc.c:734) puts
//!    every cluster label inside its own box (an `lp`-positioned one is
//!    already set), then `addXLabels` (postproc.c:404) runs the xlabel
//!    placement solver (`lib/label/xlabels.c`) over every unset edge label,
//!    anchored at the edge midpoint (`edgeMidpoint`), with the SET cluster
//!    labels as obstacles, and grows the bbox with each placed label.
//!
//! A layout that *failed* (`init_nop` returned -1) never reaches steps 3-4:
//! `ND_coord` and `GD_bb` stay zero and edges have no splines, but
//! `write_plain` still prints the edge's label block (`<label> 0 0`) — the
//! probed failure form. The node lines keep their full label-driven sizes,
//! because `neato_init_graph` ran before the position check. The same form is
//! what `-Tplain` prints under the dot engine in this build: M0 computes no
//! dot geometry, so the graph has no cached positions at all (upstream runs
//! the real dot layout there; its numbers land in M1).
//!
//! # M0 boundaries (each fails loudly rather than faking numbers)
//!
//! `overlap=vpsc` and the `ortho*`/`portho*` modes (the W5c solvers),
//! `splines` values other than the neato straight line, and `shapefile`
//! images. Cluster registration is ported in full: a declared cluster `bb`
//! folds into `compute_bb` (utils.c:694-697) and its `do_graph_label` record
//! is placed and attached (neatoinit.c:435-495, postproc.c:734-759) — the
//! boxes and labels themselves are emit-side, so this page prints none of
//! them. Port labels (`headlabel`/`taillabel` with
//! `labelangle`/`labeldistance`) are not ported; neither affects any accepted
//! byte.
//!
//! # Byte projection (P13)
//!
//! The model holds one `char` per input byte (the CLI's Latin-1 projection),
//! so the C byte loops here walk `char`s: text measurement counts one byte
//! per char, `htmlEntityUTF8`'s UTF-8 validation runs on `char`s as bytes,
//! and the writer emits `c as u8`. A `char` above U+00FF in the model is a
//! bug and trips a `debug_assert!`, exactly like `cgraph::write`.

// The renderer transcribes C control flow literally in a few places (the
// `parse_reclbl`/`makeStraightEdges` loops, the miter bisector offsets);
// these lints flag exactly those mirrors.
#![allow(
    clippy::while_let_loop,
    clippy::unnecessary_wraps,
    clippy::needless_range_loop,
    reason = "renderer transcribes C control flow literally (parse_reclbl / makeStraightEdges loops, miter bisector offsets)"
)]

use std::io;

use crate::cgraph::model::{AttrCat, Graph, GraphKind, NodeId};
use crate::common::textspan::{HTML_BF, HTML_IF, LINESPACING, estimate_text_width_1pt};
use crate::render::fmt::fmt_g;
use std::fmt::Write;

const POINTS_PER_INCH: f64 = 72.0;
/// const.h:251 — whitespace in points around labels and between peripheries.
const GAP: f64 = 4.0;
const SQRT2: f64 = std::f64::consts::SQRT_2;
const PI: f64 = std::f64::consts::PI;
/// const.h:48/69/61/63/65/67/72-77 — the default spellings and bounds.
const DEFAULT_COLOR: &str = "black";
const DEFAULT_FILL: &str = "lightgrey";
const DEFAULT_NODEWIDTH: f64 = 0.75;
const DEFAULT_NODEHEIGHT: f64 = 0.5;
const MIN_NODEWIDTH: f64 = 0.01;
const MIN_NODEHEIGHT: f64 = 0.01;
const DEFAULT_FONTSIZE: f64 = 14.0;
const MIN_FONTSIZE: f64 = 1.0;
/// const.h:67 — the non-`_WIN32` spelling.
const DEFAULT_FONTNAME: &str = "Times-Roman";
const DEFAULT_NODESHAPE: &str = "ellipse";
const DEFAULT_NODEPENWIDTH: f64 = 1.0;
/// const.h:78.
const MIN_NODEPENWIDTH: f64 = 0.0;
/// shapes.c:42/47 — `point` shape defaults.
const DEF_POINT: f64 = 0.05;
const MIN_POINT: f64 = 0.0003;
/// htmltable.c:56-58 — HTML table defaults.
const DEFAULT_BORDER: f64 = 1.0;
const DEFAULT_CELLPADDING: f64 = 2.0;
const DEFAULT_CELLSPACING: f64 = 2.0;
/// geom.h:74 — the APPROXEQPT tolerance of the spline degeneracy checks.
const MILLIPOINT: f64 = 0.001;
/// emit.c:739 — `check_control_points`' maximum distance from the line.
const HW: f64 = 2.0;
/// `graph_init`'s `GD_nodesep = POINTS(nodesep)` (input.c:658-659) with the
/// `DEFAULT_NODESEP`/`MIN_NODESEP` of const.h:85-86.
const DEFAULT_NODESEP: f64 = 0.25;
const MIN_NODESEP: f64 = 0.02;
/// `INT_MAX` as the `compute_bb` seed (utils.c:646-647).
const IN_MAX: f64 = 2147483647.0;

// ---------------------------------------------------------------- small lib

/// lib/common `pointf`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pt {
    x: f64,
    y: f64,
}

impl Pt {
    fn new(x: f64, y: f64) -> Pt {
        Pt { x, y }
    }
    fn add(self, o: Pt) -> Pt {
        Pt::new(self.x + o.x, self.y + o.y)
    }
    fn sub(self, o: Pt) -> Pt {
        Pt::new(self.x - o.x, self.y - o.y)
    }
    fn dist(self, o: Pt) -> f64 {
        let dx = self.x - o.x;
        let dy = self.y - o.y;
        (dx * dx + dy * dy).sqrt()
    }
}

/// `PS2INCH`/`INCH2PS` (convert.h).
fn ps2inch(v: f64) -> f64 {
    v / POINTS_PER_INCH
}

fn inch2ps(v: f64) -> f64 {
    v * POINTS_PER_INCH
}

/// `DIST2` (geom.h).
fn dist2(p: Pt, q: Pt) -> f64 {
    let dx = p.x - q.x;
    let dy = p.y - q.y;
    dx * dx + dy * dy
}

/// `mapbool` (utils.c:325): "false"/"no" → false, "true"/"yes" → true, a
/// leading digit runs `atoi`, anything else (including empty) → false.
fn mapbool(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s.eq_ignore_ascii_case("false") || s.eq_ignore_ascii_case("no") {
        return false;
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("yes") {
        return true;
    }
    if s.as_bytes()[0].is_ascii_digit() {
        let digits = &s[..s.bytes().take_while(u8::is_ascii_digit).count()];
        return digits.parse::<i64>().map(|v| v != 0).unwrap_or(true);
    }
    false
}

/// C `strtod`'s numeric prefix; `None` when no conversion happens.
fn strtod_prefix(s: &str) -> Option<f64> {
    let bytes = s.as_bytes();
    let mut i = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .unwrap_or(bytes.len());
    if matches!(bytes.get(i), Some(b'+') | Some(b'-')) {
        i += 1;
    }
    let mut digits = 0;
    while bytes.get(i).is_some_and(|b| b.is_ascii_digit()) {
        i += 1;
        digits += 1;
    }
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        while bytes.get(i).is_some_and(|b| b.is_ascii_digit()) {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let mut end = i;
    if matches!(bytes.get(i), Some(b'e') | Some(b'E')) {
        let mut j = end + 1;
        if matches!(bytes.get(j), Some(b'+') | Some(b'-')) {
            j += 1;
        }
        let exp = bytes[j..].iter().take_while(|b| b.is_ascii_digit()).count();
        if exp > 0 {
            end = j + exp;
        }
    }
    // trim back to the longest Rust-parseable prefix of the C float literal
    let mut text = &s[..end];
    while matches!(
        text.as_bytes().last(),
        Some(b'.' | b'e' | b'E' | b'+' | b'-')
    ) {
        text = &text[..text.len() - 1];
    }
    text.parse::<f64>().ok()
}

/// `late_double` (utils.c:55): `strtod` prefix, the default when the value
/// is empty or unparsable, clamped to `minimum`.
fn late_double(value: Option<&str>, default: f64, minimum: f64) -> f64 {
    let Some(raw) = value else { return default };
    if raw.is_empty() {
        return default;
    }
    match strtod_prefix(raw) {
        Some(v) if v < minimum => minimum,
        Some(v) => v,
        None => default,
    }
}

/// C `strtol`'s base-10 prefix.
fn strtol_prefix(s: &str) -> Option<i64> {
    let bytes = s.as_bytes();
    let start = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .unwrap_or(bytes.len());
    let (negative, digits_at) = match bytes.get(start) {
        Some(b'-') => (true, start + 1),
        Some(b'+') => (false, start + 1),
        _ => (false, start),
    };
    let count = bytes[digits_at..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if count == 0 {
        return None;
    }
    let mut acc: i64 = 0;
    for b in &bytes[digits_at..digits_at + count] {
        acc = if negative {
            acc.saturating_mul(10).saturating_sub(i64::from(b - b'0'))
        } else {
            acc.saturating_mul(10).saturating_add(i64::from(b - b'0'))
        };
    }
    Some(acc)
}

/// `late_int` (utils.c:30).
fn late_int(value: Option<&str>, default: i64, minimum: i64) -> i64 {
    let Some(raw) = value else { return default };
    if raw.is_empty() {
        return default;
    }
    match strtol_prefix(raw) {
        Some(v) if v < minimum => minimum,
        Some(v) => v,
        None => default,
    }
}

/// `late_nnstring` (utils.c:91): empty or missing falls back to the default.
fn late_nnstring<'a>(value: Option<&'a str>, default: &'a str) -> &'a str {
    match value {
        Some(v) if !v.is_empty() => v,
        _ => default,
    }
}

// ------------------------------------------------------- string canonical

/// `agstrcanon` for an object's NAME: an HTML-spelled id prints as `<name>`
/// (write.c:209-213, output.c:146-148).
fn canon_name(name: &str, html: bool) -> String {
    if html {
        format!("<{name}>")
    } else {
        agstrcanon(name)
    }
}

/// `_agstrcanon` (write.c:113-204): the exact text `write_plain` emits for a
/// name or label; HTML-like values print as `<...>` (handled by callers via
/// `agcanonhtmlstr`, write.c:209).
fn agstrcanon(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string(); // EMPTY(arg)
    }
    let chars: Vec<char> = arg.chars().collect();
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut needs_quotes = false;
    let mut part_of_escape = false;
    let mut maybe_num = {
        let c = chars[0];
        c.is_ascii_digit() || c == '.' || c == '-'
    };
    let mut dotcnt = 0usize;
    let mut cnt = 0usize;
    for (i, &uc) in chars.iter().enumerate() {
        if uc == '"' && !part_of_escape {
            out.push('\\');
            needs_quotes = true;
        } else if !part_of_escape && is_escape(&chars, i) {
            needs_quotes = true;
            part_of_escape = true;
        } else if maybe_num {
            if uc == '-' {
                if cnt != 0 {
                    maybe_num = false;
                    needs_quotes = true;
                }
            } else if uc == '.' {
                let prev = dotcnt;
                dotcnt += 1;
                if prev != 0 {
                    maybe_num = false;
                    needs_quotes = true;
                }
            } else if !uc.is_ascii_digit() {
                maybe_num = false;
                needs_quotes = true;
            }
            part_of_escape = false;
        } else if !(uc.is_ascii_alphanumeric() || uc == '_' || !uc.is_ascii()) {
            needs_quotes = true;
            part_of_escape = false;
        } else {
            part_of_escape = false;
        }
        out.push(uc);
        cnt += 1;
        // Max_outputline is 0 in this build: write.c:174-191 never folds
    }
    out.push('"');
    if needs_quotes || (cnt == 1 && (chars[0] == '.' || chars[0] == '-')) {
        return out;
    }
    // the scan.l token protection (write.c:196-202)
    for tok in ["node", "edge", "strict", "graph", "digraph", "subgraph"] {
        if tok.eq_ignore_ascii_case(arg) {
            return out;
        }
    }
    arg.to_string()
}

/// `is_escape` (write.c:75), as `cgraph::write` ports it.
fn is_escape(chars: &[char], i: usize) -> bool {
    if chars[i] != '\\' {
        return false;
    }
    matches!(
        chars.get(i + 1),
        Some('E' | 'G' | 'H' | 'L' | 'N' | 'T' | 'l' | 'n' | 'r' | '\\' | '"')
    )
}

/// P13 projection: one output byte per model char.
fn put(w: &mut dyn io::Write, s: &str) -> io::Result<()> {
    if s.is_ascii() {
        return w.write_all(s.as_bytes());
    }
    let mut buf = Vec::with_capacity(s.len());
    for c in s.chars() {
        debug_assert!(
            c as u32 <= 0xFF,
            "model holds a char above U+00FF: non-Latin-1 projection"
        );
        buf.push(c as u8);
    }
    w.write_all(&buf)
}

/// `printdouble` (output.c:66-74): `%.5g`.
fn printdouble(v: f64) -> String {
    fmt_g(v, 5)
}

/// `printint` (output.c:56-64): `%zu`.
fn printint(v: usize) -> String {
    v.to_string()
}

// --------------------------------------------------------------- textlabel

/// C `textlabel_t` (types.h) reduced to what plain prints and the geometry
/// reads: the processed text, the dimension, and the position the edge line
/// reports.
#[derive(Clone, Debug)]
struct Label {
    text: String,
    /// the label carries the HTML-like bit (`write_plain` prints those as
    /// `<…>`; only node labels reach that path, output.c:153-159)
    html: bool,
    fontname: String,
    fontsize: f64,
    fontcolor: String,
    dimen: Pt,
    space: Pt,
    pos: Pt,
    set: bool,
    valign: char,
}

impl Label {
    fn new(fontname: &str, fontsize: f64, fontcolor: &str) -> Label {
        Label {
            text: String::new(),
            html: false,
            fontname: fontname.to_string(),
            fontsize,
            fontcolor: fontcolor.to_string(),
            dimen: Pt::default(),
            space: Pt::default(),
            pos: Pt::default(),
            set: false,
            valign: 'c',
        }
    }
}

/// `estimate_text_width_1pt` (textspan.c:129) over the *projected* model
/// string: C sums the widths of the raw input bytes, and the model holds one
/// char per byte, so each char contributes exactly one byte's width
/// (non-ASCII bytes share the space's width, unknown ASCII chars zero).
fn text_width_1pt(fontname: &str, text: &str, bold: bool, italic: bool) -> f64 {
    let space = estimate_text_width_1pt(fontname, " ", bold, italic);
    let mut total = 0.0;
    for c in text.chars() {
        if c.is_ascii() && c != '\0' {
            total += estimate_text_width_1pt(fontname, &c.to_string(), bold, italic);
        } else {
            total += space;
        }
    }
    total
}

/// The estimator path of `textspan_size` (textspan.c:151-176): span width
/// from the per-byte sum, height `fontsize * LINESPACING`, and the
/// estimator's fixed offsets (yoffset_layout = fontsize,
/// yoffset_centerline = 0.1 * fontsize).
fn textspan_size(fontname: &str, text: &str, fontsize: f64, flags: u32) -> (Pt, f64, f64) {
    let bold = flags & HTML_BF != 0;
    let italic = flags & HTML_IF != 0;
    let width = fontsize * text_width_1pt(fontname, text, bold, italic);
    (
        Pt::new(width, fontsize * LINESPACING),
        fontsize,
        0.1 * fontsize,
    )
}

/// `make_simple_label` (labels.c:59-104): split the text on `\n`/`\l`/`\r`
/// and real newlines, measuring each line into `dimen`. The processed text
/// keeps its escapes (`write_plain` prints `ND_label->text` verbatim).
fn make_simple_label(lbl: &mut Label) {
    lbl.dimen = Pt::default();
    if lbl.text.is_empty() {
        lbl.space = lbl.dimen;
        return;
    }
    let chars: Vec<char> = lbl.text.chars().collect();
    let mut line: Vec<char> = Vec::new();
    let mut i = 0usize;
    let store = |line: &[char], lbl: &mut Label| {
        let text: String = line.iter().collect();
        if !text.is_empty() {
            let (size, _, _) = textspan_size(&lbl.fontname, &text, lbl.fontsize, 0);
            lbl.dimen.x = lbl.dimen.x.max(size.x);
            lbl.dimen.y += size.y;
        } else {
            // labels.c:49-51: `(int)(fontsize * LINESPACING)`
            let y = (lbl.fontsize * LINESPACING) as i32;
            lbl.dimen.y += f64::from(y);
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            match chars.get(i + 1) {
                Some('n') | Some('l') | Some('r') => {
                    store(&line, lbl);
                    line.clear();
                }
                // labels.c:85-86: `default: agxbputc(&line, *p)` — the
                // character *after* the backslash is kept, the backslash is
                // dropped (`\\` collapses to one, `\b` to `b`, `\ ` to a
                // plain space; there is no space collapsing here).
                Some(&t) => line.push(t),
                None => {}
            }
            if i + 1 < chars.len() {
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == '\n' {
            // labels.c:104-107: tcldot can enter real newline characters
            store(&line, lbl);
            line.clear();
            i += 1;
            continue;
        }
        line.push(c);
        i += 1;
    }
    if !line.is_empty() {
        store(&line, lbl);
    }
    lbl.space = lbl.dimen;
}


struct EdgeObjRef {
    graph: String,
    tail: String,
    head: String,
    tail_port: String,
    head_port: String,
    directed: bool,
}

/// The object a label is made for — the pieces `strdup_and_subst_obj0`
/// substitutes from (labels.c:483-516).
enum ObjRef {
    /// the ROOT graph itself (do_graph_label's make_label(sg, ...))
    Graph {
        name: String,
    },
    Node {
        graph: String,
        name: String,
    },
    Edge(Box<EdgeObjRef>),
}

impl ObjRef {
    /// The ROOT graph's name — the `agnameof(g)` the charset switch's entity
    /// arm quotes in its diagnostics (labels.c:172-179).
    fn graph_name(&self) -> &str {
        match self {
            ObjRef::Graph { name } => name,
            ObjRef::Node { graph, .. } => graph,
            ObjRef::Edge(e) => &e.graph,
        }
    }
}

/// `strdup_and_subst_obj0` (labels.c:282-380).  `l_text` is the object's
/// already-made main label text — C's `l_str` default is the literal `\L`
/// and only a non-NULL `GD_label`/`ND_label`/`ED_label` replaces it.  A label
/// being made for the object itself passes `None` (the record does not exist
/// yet); the edge's `xlabel`/`headlabel`/`taillabel` are made *after*
/// `ED_label`, so they pass its text (labels.c:519 vs 524-545).
fn strdup_and_subst_obj0(text: &str, obj: &ObjRef, l_text: Option<&str>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            let next = chars[i + 1];
            if let Some(s) = substitute(next, obj, l_text) {
                out.push_str(&s);
                i += 2;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn substitute(esc: char, obj: &ObjRef, l_text: Option<&str>) -> Option<String> {
    Some(match esc {
        'G' => match obj {
            ObjRef::Graph { name } => name.clone(),
            ObjRef::Node { graph, .. } => graph.clone(),
            ObjRef::Edge(e) => e.graph.clone(),
        },
        'E' => match obj {
            ObjRef::Edge(e) => {
                let arrow = if e.directed { "->" } else { "--" };
                let tp = if e.tail_port.is_empty() {
                    String::new()
                } else {
                    format!(":{}", e.tail_port)
                };
                let hp = if e.head_port.is_empty() {
                    String::new()
                } else {
                    format!(":{}", e.head_port)
                };
                format!("{}{tp}{arrow}{}{hp}", e.tail, e.head)
            }
            // labels.c:531-540: guarded by `isEdge`, so a node label gets
            // nothing at all
            ObjRef::Graph { .. } | ObjRef::Node { .. } => String::new(),
        },
        'T' => match obj {
            ObjRef::Edge(e) => e.tail.clone(),
            ObjRef::Graph { .. } | ObjRef::Node { .. } => "\\T".to_string(),
        },
        'H' => match obj {
            ObjRef::Edge(e) => e.head.clone(),
            ObjRef::Graph { .. } | ObjRef::Node { .. } => "\\H".to_string(),
        },
        'N' => match obj {
            ObjRef::Node { name, .. } => name.clone(),
            ObjRef::Graph { .. } | ObjRef::Edge(_) => "\\N".to_string(),
        },
        'L' => l_text.unwrap_or("\\L").to_string(),
        // escBackslash=0 falls through to `agxbprint("\\%c", c)`, so `\\`
        // re-emits *two* backslashes here; `make_simple_label` collapses them
        // to one afterwards, and `-Tplain` prints the pre-collapse `label->text`
        // (write_plain: `canon(ED_label(e)->text)`).
        '\\' => "\\\\".to_string(),
        other => format!("\\{other}"),
    })
}

/// `do_graph_label` (input.c:830-874) for the ROOT graph: the `label`
/// attribute through `make_label`, plus the `labelloc`/`labeljust` bits
/// (`const.h:175-178`).  A cluster's label goes through
/// [`make_cluster_label`], whose defaults differ (TOP for a non-root graph).
fn make_graph_label(g: &Graph, latin1: bool) -> Option<(Label, u8)> {
    const LABEL_AT_TOP: u8 = 1;
    const LABEL_AT_LEFT: u8 = 2;
    const LABEL_AT_RIGHT: u8 = 4;
    let raw = g.attr(&[], AttrCat::Graph, "label")?;
    if raw.is_empty() {
        return None;
    }
    let fontsize = late_double(
        g.attr(&[], AttrCat::Graph, "fontsize"),
        DEFAULT_FONTSIZE,
        MIN_FONTSIZE,
    );
    let fontname =
        late_nnstring(g.attr(&[], AttrCat::Graph, "fontname"), DEFAULT_FONTNAME).to_string();
    let fontcolor =
        late_nnstring(g.attr(&[], AttrCat::Graph, "fontcolor"), DEFAULT_COLOR).to_string();
    let html = g.subgraph(&[]).attrs.own.is_html("label");
    let obj = ObjRef::Graph {
        name: g.name.clone(),
    };
    let label = make_label(raw, html, false, fontsize, &fontname, &fontcolor, &obj, latin1);
    // the ROOT graph defaults to BOTTOM (`sg != agroot(sg)` takes TOP)
    let mut bits = match g.attr(&[], AttrCat::Graph, "labelloc") {
        Some(p) if p.starts_with('t') => LABEL_AT_TOP,
        _ => 0,
    };
    if let Some(just) = g.attr(&[], AttrCat::Graph, "labeljust") {
        if just.starts_with('l') {
            bits |= LABEL_AT_LEFT;
        } else if just.starts_with('r') {
            bits |= LABEL_AT_RIGHT;
        }
    }
    Some((label, bits))
}

/// `do_graph_label` for a REGISTERED CLUSTER (`add_cluster`,
/// neatoinit.c:435-444): the label text is the subgraph's OWN value
/// (`agget(sg, "label")`, the creation snapshot — a root `label` set after
/// the subgraph is created does not reach it), and the placement defaults to
/// TOP for a non-root graph (`input.c:843-850`: only a `labelloc` starting
/// with `b` selects BOTTOM).
fn make_cluster_label(g: &Graph, path: &[usize], latin1: bool) -> Option<(Label, u8)> {
    const LABEL_AT_TOP: u8 = 1;
    const LABEL_AT_LEFT: u8 = 2;
    const LABEL_AT_RIGHT: u8 = 4;
    let sg = g.subgraph(path);
    let raw = sg.attrs.own.get("label")?;
    if raw.is_empty() {
        return None;
    }
    let font = crate::common::shape::text::graph_font_at(g, path);
    let html = sg.attrs.own.is_html("label");
    let obj = ObjRef::Graph {
        name: sg.name.clone(),
    };
    let label = make_label(
        raw,
        html,
        false,
        font.size,
        &font.name,
        &font.color,
        &obj,
        latin1,
    );
    let mut bits = match sg.attrs.own.get("labelloc") {
        Some(p) if p.starts_with('b') => 0,
        _ => LABEL_AT_TOP,
    };
    if let Some(just) = sg.attrs.own.get("labeljust") {
        if just.starts_with('l') {
            bits |= LABEL_AT_LEFT;
        } else if just.starts_with('r') {
            bits |= LABEL_AT_RIGHT;
        }
    }
    Some((label, bits))
}

// ------------------------------------------------------------------ shapes

/// C `polygon_t` descriptor for a builtin shape (shapes.c:106-330).
#[derive(Clone, Copy, Debug)]
struct PolygonDesc {
    regular: bool,
    peripheries: usize,
    sides: usize,
    orientation: f64,
    distortion: f64,
    skew: f64,
    /// `polygon->vertices`: the shape's `poly_desc_t` size generator
    /// (shapes.c:2075-2078) — only `star` and `cylinder` carry one
    size_gen: PolyGen,
}

/// Which `poly_desc_t` size generator a shape binds (shapes.c:80-91).
#[derive(Clone, Copy, Debug, PartialEq)]
enum PolyGen {
    None,
    Star,
    Cylinder,
}

const fn desc(
    regular: bool,
    peripheries: usize,
    sides: usize,
    orientation: f64,
    distortion: f64,
    skew: f64,
) -> PolygonDesc {
    PolygonDesc {
        regular,
        peripheries,
        sides,
        orientation,
        distortion,
        skew,
        size_gen: PolyGen::None,
    }
}

const fn desc_gen(
    regular: bool,
    peripheries: usize,
    sides: usize,
    orientation: f64,
    distortion: f64,
    skew: f64,
    size_gen: PolyGen,
) -> PolygonDesc {
    PolygonDesc {
        size_gen,
        ..desc(regular, peripheries, sides, orientation, distortion, skew)
    }
}

/// The builtin polygon table (shapes.c:106-330); an unknown name binds
/// `p_polygon` exactly like `user_shape` does (shapes.c:1948).
fn builtin_polygon(name: &str) -> PolygonDesc {
    match name {
        "box" | "rect" | "rectangle" => desc(false, 1, 4, 0.0, 0.0, 0.0),
        "polygon" => desc(false, 1, 0, 0.0, 0.0, 0.0),
        // `p_plaintext = {.sides = 4}`: peripheries defaults to **0**
        "plaintext" | "none" | "plain" => desc(false, 0, 4, 0.0, 0.0, 0.0),
        "ellipse" | "oval" => desc(false, 1, 1, 0.0, 0.0, 0.0),
        "circle" => desc(true, 1, 1, 0.0, 0.0, 0.0),
        "point" => desc(true, 1, 1, 0.0, 0.0, 0.0),
        "egg" => desc(false, 1, 1, 0.0, -0.3, 0.0),
        "triangle" => desc(false, 1, 3, 0.0, 0.0, 0.0),
        "square" => desc(true, 1, 4, 0.0, 0.0, 0.0),
        "diamond" => desc(false, 1, 4, 45.0, 0.0, 0.0),
        "trapezium" => desc(false, 1, 4, 0.0, -0.4, 0.0),
        "parallelogram" => desc(false, 1, 4, 0.0, 0.0, 0.6),
        "house" => desc(false, 1, 5, 0.0, -0.64, 0.0),
        "pentagon" => desc(false, 1, 5, 0.0, 0.0, 0.0),
        "hexagon" => desc(false, 1, 6, 0.0, 0.0, 0.0),
        "septagon" => desc(false, 1, 7, 0.0, 0.0, 0.0),
        "octagon" => desc(false, 1, 8, 0.0, 0.0, 0.0),
        "invtriangle" => desc(false, 1, 3, 180.0, 0.0, 0.0),
        "invtrapezium" => desc(false, 1, 4, 180.0, -0.4, 0.0),
        "invhouse" => desc(false, 1, 5, 180.0, -0.64, 0.0),
        "doublecircle" => desc(true, 2, 1, 0.0, 0.0, 0.0),
        "doubleoctagon" => desc(false, 2, 8, 0.0, 0.0, 0.0),
        "tripleoctagon" => desc(false, 3, 8, 0.0, 0.0, 0.0),
        "Mdiamond" => desc(false, 1, 4, 45.0, 0.0, 0.0),
        "Msquare" => desc(true, 1, 4, 0.0, 0.0, 0.0),
        "Mcircle" => desc(true, 1, 1, 0.0, 0.0, 0.0),
        // `star_fns`/`cylinder_fns`: `p_star` (sides 10 + `star_gen`,
        // shapes.c:158) and `p_cylinder` (sides 19 + `cylinder_gen`, :127)
        "star" => desc_gen(false, 1, 10, 0.0, 0.0, 0.0, PolyGen::Star),
        "cylinder" => desc_gen(false, 1, 19, 0.0, 0.0, 0.0, PolyGen::Cylinder),
        _ => desc(false, 1, 0, 0.0, 0.0, 0.0),
    }
}

/// `IS_PLAIN` (shapes.c:328): only the exact `plain` shape skips label
/// padding and sizing.
fn is_plain_shape(name: &str) -> bool {
    name == "plain"
}

/// Which shape family a node binds (`shapeOf`, shapes.c:1908).
#[derive(Clone, Copy, PartialEq)]
enum ShapeKind {
    Poly,
    Record,
    Point,
    Epsf,
}

struct Shape {
    name: String,
    kind: ShapeKind,
    desc: PolygonDesc,
}

/// `bind_shape` (shapes.c:1929): the builtin table, `record`/`Mrecord`,
/// `epsf`, and the `p_polygon` fallback for anything else.
fn bind_shape(name: &str) -> Shape {
    let (kind, desc) = match name {
        "record" | "Mrecord" => (ShapeKind::Record, builtin_polygon("polygon")),
        "epsf" => (ShapeKind::Epsf, builtin_polygon("polygon")),
        "point" => (ShapeKind::Point, builtin_polygon("point")),
        other => (ShapeKind::Poly, builtin_polygon(other)),
    };
    Shape {
        name: name.to_string(),
        kind,
        desc,
    }
}

/// C `polygon_t` as stored per node after `poly_init`/`point_init`.
struct PolyInfo {
    peripheries: usize,
    sides: usize,
    /// `poly->option.fixedshape` (`fixedsize=shape`); affects only rendering
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    fixedshape: bool,
    /// poly->regular (shapes.c:1953 template || regular; point_init hard-sets
    /// it, shapes.c:3170).  The overlap adjustment reads it for the CIRCLE
    /// kind (poly.c:140).
    regular: bool,
    vertices: Vec<Pt>,
}

/// C `field_t` (shapes.c:3356) — a record node's label tree.
struct Field {
    n_flds: usize,
    fld: Vec<Field>,
    lp: Option<Label>,
    id: Option<String>,
    lr: bool,
    size: Pt,
    b_ll: Pt,
    b_ur: Pt,
    sides: u8,
}

/// The per-node shape data the inside functions read.
enum ShapeInfo {
    Poly(PolyInfo),
    Record(Box<Field>),
    Point(PolyInfo),
}

/// The per-node state `write_plain` and the pipeline read — the `ND_*`
/// equivalent, plus the line's style/color reads.
struct NodeGeom {
    id: NodeId,
    name: String,
    /// `aghtmlstr(name)`: `write_plain` prints such a name as `<…>`
    /// (output.c:146-148, `agstrcanon`).
    name_html: bool,
    /// `ND_pos` — inches (the `pos` attribute divided by 72).
    pos: Pt,
    /// `ND_coord` — points.
    coord: Pt,
    width: f64,
    height: f64,
    outline_width: f64,
    outline_height: f64,
    lw: f64,
    rw: f64,
    ht: f64,
    label: Label,
    /// whether `write_plain` prints this label as `<…>`
    label_html: bool,
    xlabel: Option<Label>,
    shape: Shape,
    info: Option<ShapeInfo>,
    penwidth: f64,
    style: String,
    pencolor: String,
    fillcolor: String,
}

/// The side bits (const.h:111-120).
const BOTTOM: u8 = 1 << 0;
const RIGHT: u8 = 1 << 1;
const TOP: u8 = 1 << 2;
const LEFT: u8 = 1 << 3;

/// C `port` (types.h:40-64) reduced to what the pipeline reads.
#[derive(Clone, Debug)]
struct Port {
    p: Pt,
    /// the port's box (`port.bp`), for record fields
    bp: Option<(Pt, Pt)>,
    side: u8,
    defined: bool,
    clip: bool,
    dyna: bool,
    name: String,
}

impl Default for Port {
    fn default() -> Port {
        // `Center` (shapes.c:38): `{.theta = -1, .clip = true}`
        Port {
            p: Pt::default(),
            bp: None,
            side: 0,
            defined: false,
            clip: true,
            dyna: false,
            name: String::new(),
        }
    }
}

/// One Bézier of `ED_spl` (`bezier`): points plus the arrow ends.
struct Bez {
    list: Vec<Pt>,
    sflag: bool,
    eflag: bool,
    sp: Pt,
    ep: Pt,
}

/// The per-edge state: label, ports, splines, style/color, and the
/// equivalence-class links (`ED_count`/`ED_to_virt`).
struct EdgeGeom {
    index: usize,
    tail: NodeId,
    head: NodeId,
    label: Option<Label>,
    xlabel: Option<Label>,
    /// `ED_head_label`/`ED_tail_label` (types.h:549-550): the port labels
    /// `makePortLabels` places from `labelangle`/`labeldistance`, or the
    /// `addXLabels` solver when those are absent
    head_label: Option<Label>,
    tail_label: Option<Label>,
    tail_port: Port,
    head_port: Port,
    spl: Option<Vec<Bez>>,
    penwidth: f64,
    arrowsize: f64,
    style: String,
    color: String,
}

/// The whole computed model `write_plain` prints.
struct Model {
    nodes: Vec<NodeGeom>,
    edges: Vec<EdgeGeom>,
    /// `GD_bb(g)`
    bb_ll: Pt,
    bb_ur: Pt,
    /// the registered clusters (`GD_clust` preorder): model path +
    /// `GD_bb(clust)` after `neato_translate` (the -Tdot attach reads them)
    clusters: Vec<(Vec<usize>, (Pt, Pt))>,
    /// `GD_label(GD_clust[i])` — `do_graph_label(subg)`'s record plus the
    /// `labelloc`/`labeljust` bits (`input.c:842-869`), aligned with
    /// `clusters`.  `None` when the cluster has no `label`.
    cluster_labels: Vec<Option<(Label, u8)>>,
    /// `GD_label(g)` after `place_root_label`: (pos, dimen) in points.
    /// `dimen` is the UNPADDED label size — the value `rec_attach_bb`
    /// prints as `lwidth`/`lheight` (output.c:243-247).  On a failed
    /// layout the label is never placed and pos stays (0,0).
    glabel: Option<(Pt, Pt)>,
    /// whether `GD_label(g)` is SET (an `lp`-positioned label): a set label
    /// rides `translateG`/`scaleBB` and `gv_postprocess` leaves it alone
    glabel_set: bool,
    /// `job->zoom` — 1 unless a `viewport` override sets its third component
    /// (init_job_viewport, emit.c:3413; printed by output.c:141)
    zoom: f64,
    /// `agfstnode`'s view over the arena (index = `NodeId`): false for a
    /// node deleted after parsing (neato's `-x` Reduce, stuff.c:216-227).
    /// `model.nodes` stays arena-indexed — edges address it by `NodeId` —
    /// so the emit walk skips the dead rows here instead (output.c:147's
    /// `agfstnode` never yields them).
    node_live: Vec<bool>,
}

// ------------------------------------------------------------- label making

/// `make_label` (labels.c:121-190): the escape/entity processing, the line
/// split, and — for HTML-like text — `make_html_label`'s dimension.
fn make_label(
    raw: &str,
    html: bool,
    is_record: bool,
    fontsize: f64,
    fontname: &str,
    fontcolor: &str,
    obj: &ObjRef,
    latin1: bool,
) -> Label {
    make_label_l(
        raw, html, is_record, fontsize, fontname, fontcolor, obj, latin1, None,
    )
}

/// `make_label` (labels.c:121-190) with the object's main-label text the
/// `\L` escape reads (`strdup_and_subst_obj0`'s `l_str`).
fn make_label_l(
    raw: &str,
    html: bool,
    is_record: bool,
    fontsize: f64,
    fontname: &str,
    fontcolor: &str,
    obj: &ObjRef,
    latin1: bool,
    l_text: Option<&str>,
) -> Label {
    // labels.c:136-137: "disregard HTML intent for empty string labels"
    let html = html && !raw.is_empty();
    let mut lbl = Label::new(fontname, fontsize, fontcolor);
    lbl.html = html;
    if is_record {
        // labels.c:143-149: the record text stays raw; `record_init` sizes it
        lbl.text = raw.to_string();
        return lbl;
    }
    if html {
        lbl.text = raw.to_string();
        match make_html_label(&mut lbl) {
            // htmltable.c:1906-1913: a table label's text becomes the literal
            // `<TABLE>` (used for image-map titles); plain prints it verbatim
            // for edges (`write_plain` canonifies `ED_label->text`)
            Some(HtmlForm::Table) => lbl.text = "<TABLE>".to_string(),
            Some(HtmlForm::Text) => {}
            None => {
                // htmltable.c:1884-1905: a parse failure reverts to a simple
                // label of the object name (`nameOf`)
                lbl.html = false;
                lbl.text = match obj {
                    ObjRef::Graph { name } | ObjRef::Node { name, .. } => name.clone(),
                    ObjRef::Edge(e) => {
                        let arrow = if e.directed { "->" } else { "--" };
                        format!("{}{arrow}{}", e.tail, e.head)
                    }
                };
                make_simple_label(&mut lbl);
            }
        }
        return lbl;
    }
    lbl.text = strdup_and_subst_obj0(raw, obj, l_text);
    // labels.c:172-179 — make_label's charset switch: CHAR_LATIN1 runs
    // latin1ToUTF8 (entities UNtranslated, no diagnostic); every other
    // charset runs htmlEntityUTF8.  The shared implementation (once-rule —
    // the svg/canon path drives the same function).
    lbl.text = crate::common::shape::text::convert_charset_with(&obj.graph_name(), latin1, &lbl.text)
        .iter()
        .map(|&b| b as char)
        .collect();
    make_simple_label(&mut lbl);
    lbl
}

/// `make_html_label` (htmltable.c:1858-1920) reduced to its dimension effect.
/// The parse outcome that `make_label` needs: the dimension plus whether the
/// label is a table (whose text C replaces with the literal `<TABLE>`,
/// htmltable.c:1906-1913).
enum HtmlForm {
    Text,
    Table,
}

fn make_html_label(lbl: &mut Label) -> Option<HtmlForm> {
    match parse_html_label(&lbl.text) {
        HtmlLabel::Txt(spans) => {
            let (w, h) = size_html_txt(&spans, lbl.fontsize, &lbl.fontname);
            lbl.dimen = Pt::new(w, h);
            Some(HtmlForm::Text)
        }
        HtmlLabel::Tbl(mut tbl) => {
            size_html_tbl(&mut tbl, lbl.fontsize, &lbl.fontname);
            lbl.dimen = html_tbl_dimension(&tbl);
            Some(HtmlForm::Table)
        }
        HtmlLabel::None => None,
    }
}

// ------------------------------------------------------------- html parsing

/// HTML flags (textspan.h), the subset the parser tracks.
const HTML_UL_FLAG: u32 = 1 << 2;
const HTML_SUP_FLAG: u32 = 1 << 3;
const HTML_SUB_FLAG: u32 = 1 << 4;
const HTML_S_FLAG: u32 = 1 << 5;
const HTML_OL_FLAG: u32 = 1 << 6;

/// One HTML-like text item: a string plus its font state. `None` mirrors
/// upstream's NULL font — no font-affecting tag was open.
struct HtmlItem {
    text: String,
    font: Option<HtmlFont>,
}

#[derive(Default, Clone)]
struct HtmlFont {
    flags: u32,
    size: f64,
    name: Option<String>,
}

/// One line of an HTML-like text block.
struct HtmlSpan {
    items: Vec<HtmlItem>,
}

/// The cell/table attributes plain's sizing reads (`htmldata_t`).
#[derive(Default, Clone)]
struct HtmlData {
    pad: Option<f64>,
    border: Option<f64>,
    space: Option<f64>,
    width: f64,
    height: f64,
}

struct HtmlCell {
    data: HtmlData,
    child: HtmlChild,
    colspan: usize,
    rowspan: usize,
    box_ur: Pt,
}

enum HtmlChild {
    Txt(Vec<HtmlSpan>),
    Tbl(Box<HtmlTbl>),
}

struct HtmlTbl {
    data: HtmlData,
    rows: Vec<Vec<HtmlCell>>,
    cellborder: Option<f64>,
    column_count: usize,
    row_count: usize,
    widths: Vec<f64>,
    heights: Vec<f64>,
}

/// The HTML-like label forms plain can size.
enum HtmlLabel {
    /// parse failure — upstream reverts to a simple text label
    None,
    Txt(Vec<HtmlSpan>),
    Tbl(Box<HtmlTbl>),
}

/// A reduced HTML-like label parser: text, `<BR/>`, the font modifiers
/// (`<B>`, `<I>`, `<U>`, `<S>`, `<SUB>`, `<SUP>`, `<O>`, `<FONT>`),
/// `<TABLE>/<TR>/<TD>` with the sizing attributes, and numeric entities.
/// The upstream lexer/parser (htmllex.c + htmlparse.y) accept more; anything
/// unhandled falls back like an upstream parse failure.
fn parse_html_label(text: &str) -> HtmlLabel {
    let chars: Vec<char> = text.chars().collect();
    let p = HtmlParser { chars: &chars };
    let mut pos = 0usize;
    while matches!(p.peek(pos), Some(c) if c.is_ascii_whitespace()) {
        pos += 1;
    }
    if p.peek(pos) == Some('<') {
        let mut probe = pos;
        if let Some((tag, _, _)) = p.parse_tag(&mut probe)
            && tag == "table"
        {
            let mut tagpos = pos;
            let Some((_, _, attrs)) = p.parse_tag(&mut tagpos) else {
                return HtmlLabel::None;
            };
            pos = tagpos;
            let Some(tbl) = p.parse_table(&mut pos, &attrs) else {
                return HtmlLabel::None;
            };
            return HtmlLabel::Tbl(Box::new(tbl));
        }
    }
    let mut fonts = vec![HtmlFont::default()];
    match p.parse_spans(&mut pos, &mut fonts, false) {
        Some(spans) => HtmlLabel::Txt(spans),
        None => HtmlLabel::None,
    }
}

struct HtmlParser<'a> {
    chars: &'a [char],
}

impl<'a> HtmlParser<'a> {
    fn peek(&self, pos: usize) -> Option<char> {
        self.chars.get(pos).copied()
    }

    /// `<TAG ...>`: returns (name, self-closing, attributes).
    fn parse_tag(&self, pos: &mut usize) -> Option<(String, bool, Vec<(String, String)>)> {
        let mut i = *pos;
        if self.peek(i) != Some('<') || self.peek(i + 1) == Some('/') {
            return None;
        }
        i += 1;
        let mut name = String::new();
        while let Some(c) = self.peek(i) {
            if c.is_ascii_alphanumeric() {
                name.push(c.to_ascii_lowercase());
                i += 1;
            } else {
                break;
            }
        }
        if name.is_empty() {
            return None;
        }
        let mut attrs = Vec::new();
        loop {
            while matches!(self.peek(i), Some(c) if c.is_ascii_whitespace()) {
                i += 1;
            }
            match self.peek(i) {
                Some('>') => {
                    *pos = i + 1;
                    return Some((name, false, attrs));
                }
                Some('/') if self.peek(i + 1) == Some('>') => {
                    *pos = i + 2;
                    return Some((name, true, attrs));
                }
                Some(_) => {
                    let mut attr = String::new();
                    while let Some(c) = self.peek(i) {
                        if c.is_ascii_alphanumeric() || c == '-' {
                            attr.push(c.to_ascii_lowercase());
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    let mut value = String::new();
                    while matches!(self.peek(i), Some(c) if c.is_ascii_whitespace()) {
                        i += 1;
                    }
                    if self.peek(i) == Some('=') {
                        i += 1;
                        while matches!(self.peek(i), Some(c) if c.is_ascii_whitespace()) {
                            i += 1;
                        }
                        let quote = self.peek(i);
                        if matches!(quote, Some('"') | Some('\'')) {
                            i += 1;
                            while let Some(c) = self.peek(i) {
                                if Some(c) == quote {
                                    i += 1;
                                    break;
                                }
                                value.push(c);
                                i += 1;
                            }
                        } else {
                            while let Some(c) = self.peek(i) {
                                if c.is_ascii_whitespace() || c == '>' {
                                    break;
                                }
                                value.push(c);
                                i += 1;
                            }
                        }
                    }
                    if attr.is_empty() {
                        i += 1;
                    } else {
                        attrs.push((attr, value));
                    }
                }
                None => return None,
            }
        }
    }

    /// `</TAG>` for exactly `tag`.
    fn skip_close(&self, pos: &mut usize, tag: &str) -> bool {
        let mut i = *pos;
        if self.peek(i) != Some('<') || self.peek(i + 1) != Some('/') {
            return false;
        }
        i += 2;
        let mut name = String::new();
        while let Some(c) = self.peek(i) {
            if c.is_ascii_alphanumeric() {
                name.push(c.to_ascii_lowercase());
                i += 1;
            } else {
                break;
            }
        }
        while matches!(self.peek(i), Some(c) if c.is_ascii_whitespace()) {
            i += 1;
        }
        if name != tag || self.peek(i) != Some('>') {
            return false;
        }
        *pos = i + 1;
        true
    }

    /// Text until the next `<`, resolving numeric entities.
    fn read_text(&self, pos: &mut usize, out: &mut String) {
        while let Some(c) = self.peek(*pos) {
            if c == '<' {
                break;
            }
            if c == '&'
                && let Some((v, used)) =
                    crate::common::shape::text::html_entity_chars(&self.chars[*pos + 1..])
            {
                if v == 0 {
                    out.push('&');
                } else {
                    // expat emits well-formed UTF-8 for `&#NNN;`
                    crate::common::shape::text::push_code_point_xml(out, v);
                }
                *pos += 1 + used;
                continue;
            }
            out.push(c);
            *pos += 1;
        }
    }

    /// The flat item stream of a text block, split into lines by `<BR/>`.
    /// `in_cell` stops at the enclosing `</TD>`/`</TABLE>`.
    fn parse_spans(
        &self,
        pos: &mut usize,
        fonts: &mut Vec<HtmlFont>,
        in_cell: bool,
    ) -> Option<Vec<HtmlSpan>> {
        let mut spans: Vec<HtmlSpan> = Vec::new();
        let mut current = HtmlSpan { items: Vec::new() };
        let mut text = String::new();
        fn flush(fonts: &[HtmlFont], text: &mut String, current: &mut HtmlSpan) {
            if !text.is_empty() {
                let st = fonts.last().cloned().unwrap_or_default();
                let font = if st.flags != 0 || st.size != 0.0 || st.name.is_some() {
                    Some(st)
                } else {
                    None
                };
                current.items.push(HtmlItem {
                    text: std::mem::take(text),
                    font,
                });
            }
        }
        loop {
            let Some(c) = self.peek(*pos) else {
                break;
            };
            if c == '<' {
                if self.peek(*pos + 1) == Some('/') {
                    let mut i = *pos + 2;
                    let mut name = String::new();
                    while let Some(ch) = self.peek(i) {
                        if ch.is_ascii_alphanumeric() {
                            name.push(ch.to_ascii_lowercase());
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    if self.peek(i) != Some('>') {
                        return None;
                    }
                    if name == "br" {
                        flush(fonts, &mut text, &mut current);
                        spans.push(std::mem::replace(
                            &mut current,
                            HtmlSpan { items: Vec::new() },
                        ));
                        *pos = i + 1;
                        continue;
                    }
                    if is_font_tag(&name) && fonts.len() > 1 {
                        flush(fonts, &mut text, &mut current);
                        fonts.pop();
                        *pos = i + 1;
                        continue;
                    }
                    if (in_cell && (name == "td" || name == "tr" || name == "table"))
                        || (!in_cell && name == "table")
                    {
                        break;
                    }
                    return None;
                }
                let mut tagpos = *pos;
                let (tag, selfclosing, attrs) = self.parse_tag(&mut tagpos)?;
                if tag == "br" {
                    flush(fonts, &mut text, &mut current);
                    spans.push(std::mem::replace(
                        &mut current,
                        HtmlSpan { items: Vec::new() },
                    ));
                    *pos = tagpos;
                    continue;
                }
                if let Some(flag) = font_flag_of(&tag) {
                    flush(fonts, &mut text, &mut current);
                    let mut st = fonts.last().cloned().unwrap_or_default();
                    st.flags |= flag;
                    fonts.push(st);
                    *pos = tagpos;
                    if selfclosing {
                        fonts.pop();
                    }
                    continue;
                }
                if tag == "font" {
                    flush(fonts, &mut text, &mut current);
                    let mut st = fonts.last().cloned().unwrap_or_default();
                    for (k, v) in &attrs {
                        match k.as_str() {
                            "point-size" | "fontsize" => st.size = strtod_prefix(v).unwrap_or(0.0),
                            "fontname" | "face" => st.name = Some(v.clone()),
                            _ => {}
                        }
                    }
                    fonts.push(st);
                    *pos = tagpos;
                    if selfclosing {
                        fonts.pop();
                    }
                    continue;
                }
                return None;
            }
            self.read_text(pos, &mut text);
        }
        flush(fonts, &mut text, &mut current);
        spans.push(current);
        Some(spans)
    }

    /// `<TABLE ...>` bodies.
    fn parse_table(&self, pos: &mut usize, attrs: &[(String, String)]) -> Option<HtmlTbl> {
        let mut tbl = HtmlTbl {
            data: html_data_from_attrs(attrs),
            rows: Vec::new(),
            cellborder: attrs
                .iter()
                .find(|(k, _)| k == "cellborder")
                .and_then(|(_, v)| strtod_prefix(v)),
            column_count: 0,
            row_count: 0,
            widths: Vec::new(),
            heights: Vec::new(),
        };
        loop {
            while matches!(self.peek(*pos), Some(c) if c.is_ascii_whitespace()) {
                *pos += 1;
            }
            match self.peek(*pos) {
                Some('<') if self.peek(*pos + 1) == Some('/') => {
                    let mut i = *pos + 2;
                    let mut name = String::new();
                    while let Some(ch) = self.peek(i) {
                        if ch.is_ascii_alphanumeric() {
                            name.push(ch.to_ascii_lowercase());
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    if name == "table" && self.peek(i) == Some('>') {
                        *pos = i + 1;
                        return Some(tbl);
                    }
                    return None;
                }
                Some('<') => {
                    let mut tagpos = *pos;
                    let (tag, _, attrs) = self.parse_tag(&mut tagpos)?;
                    if tag != "tr" {
                        return None;
                    }
                    let _ = &attrs;
                    *pos = tagpos;
                    let row = self.parse_row(pos)?;
                    tbl.rows.push(row);
                }
                _ => return None,
            }
        }
    }

    fn parse_row(&self, pos: &mut usize) -> Option<Vec<HtmlCell>> {
        let mut row = Vec::new();
        loop {
            while matches!(self.peek(*pos), Some(c) if c.is_ascii_whitespace()) {
                *pos += 1;
            }
            if self.peek(*pos) == Some('<') && self.peek(*pos + 1) == Some('/') {
                let mut i = *pos + 2;
                let mut name = String::new();
                while let Some(ch) = self.peek(i) {
                    if ch.is_ascii_alphanumeric() {
                        name.push(ch.to_ascii_lowercase());
                        i += 1;
                    } else {
                        break;
                    }
                }
                if name == "tr" && self.peek(i) == Some('>') {
                    *pos = i + 1;
                    return Some(row);
                }
                return None;
            }
            let mut tagpos = *pos;
            let (tag, selfclosing, attrs) = self.parse_tag(&mut tagpos)?;
            if tag != "td" {
                return None;
            }
            *pos = tagpos;
            let cell = self.parse_cell(pos, &attrs, selfclosing)?;
            row.push(cell);
        }
    }

    fn parse_cell(
        &self,
        pos: &mut usize,
        attrs: &[(String, String)],
        selfclosing: bool,
    ) -> Option<HtmlCell> {
        let mut colspan = 1usize;
        let mut rowspan = 1usize;
        for (k, v) in attrs {
            match k.as_str() {
                "colspan" => colspan = strtod_prefix(v).unwrap_or(1.0).max(1.0) as usize,
                "rowspan" => rowspan = strtod_prefix(v).unwrap_or(1.0).max(1.0) as usize,
                _ => {}
            }
        }
        let child = if selfclosing {
            HtmlChild::Txt(Vec::new())
        } else {
            self.parse_cell_content(pos)?
        };
        Some(HtmlCell {
            data: html_data_from_attrs(&attrs),
            child,
            colspan,
            rowspan,
            box_ur: Pt::default(),
        })
    }

    fn parse_cell_content(&self, pos: &mut usize) -> Option<HtmlChild> {
        while matches!(self.peek(*pos), Some(c) if c.is_ascii_whitespace()) {
            *pos += 1;
        }
        if self.peek(*pos) == Some('<') && self.peek(*pos + 1) != Some('/') {
            let mut probe = *pos;
            if let Some((tag, _, _)) = self.parse_tag(&mut probe)
                && tag == "table"
            {
                let mut tagpos = *pos;
                let (_, _, attrs) = self.parse_tag(&mut tagpos)?;
                *pos = tagpos;
                let tbl = self.parse_table(pos, &attrs)?;
                self.skip_close(pos, "td");
                return Some(HtmlChild::Tbl(Box::new(tbl)));
            }
        }
        let mut fonts = vec![HtmlFont::default()];
        let spans = self.parse_spans(pos, &mut fonts, true)?;
        self.skip_close(pos, "td");
        Some(HtmlChild::Txt(spans))
    }
}

fn font_flag_of(tag: &str) -> Option<u32> {
    match tag {
        "b" | "strong" => Some(HTML_BF),
        "i" | "em" => Some(HTML_IF),
        "u" => Some(HTML_UL_FLAG),
        "s" | "strike" | "del" => Some(HTML_S_FLAG),
        "o" => Some(HTML_OL_FLAG),
        "sub" => Some(HTML_SUB_FLAG),
        "sup" => Some(HTML_SUP_FLAG),
        _ => None,
    }
}

fn is_font_tag(name: &str) -> bool {
    font_flag_of(name).is_some() || name == "font"
}

fn html_data_from_attrs(attrs: &[(String, String)]) -> HtmlData {
    let mut data = HtmlData::default();
    for (k, v) in attrs {
        match k.as_str() {
            "cellpadding" => data.pad = strtod_prefix(v),
            "border" => data.border = strtod_prefix(v),
            "cellspacing" => data.space = strtod_prefix(v),
            // `widthfn`/`heightfn` (htmllex.c:330-344) store raw integers
            "width" => data.width = strtod_prefix(v).unwrap_or(0.0),
            "height" => data.height = strtod_prefix(v).unwrap_or(0.0),
            _ => {}
        }
    }
    data
}

/// `size_html_txt` (htmltable.c:936-1058), estimator path.
fn size_html_txt(spans: &[HtmlSpan], env_size: f64, env_name: &str) -> (f64, f64) {
    // the `simple` scan (htmltable.c:962-1017): one item per span, same font
    // size/face, no flags
    let mut simple = true;
    let mut prev_fsize = -1.0;
    let mut prev_fname: Option<&str> = None;
    for span in spans {
        if span.items.len() != 1 {
            simple = false;
            break;
        }
        let item = &span.items[0];
        let (size, name) = match &item.font {
            Some(f) => {
                if f.flags != 0 {
                    simple = false;
                    break;
                }
                (
                    if f.size > 0.0 { f.size } else { env_size },
                    f.name.as_deref().unwrap_or(env_name),
                )
            }
            None => (env_size, env_name),
        };
        if prev_fsize < 0.0 {
            prev_fsize = size;
        } else if size != prev_fsize {
            simple = false;
            break;
        }
        match prev_fname {
            None => prev_fname = Some(name),
            Some(p) if p != name => {
                simple = false;
                break;
            }
            _ => {}
        }
    }
    let mut xsize = 0.0f64;
    let mut ysize = 0.0f64;
    let mut curbline = 0.0f64;
    let mut mxysize_single = 0.0f64;
    for (i, span) in spans.iter().enumerate() {
        let mut width = 0.0f64;
        let mut mxfsize = 0.0f64;
        let mut mxysize = 0.0f64;
        let mut maxoffset = 0.0f64;
        let mut maxlayout = 0.0f64;
        for item in &span.items {
            let (fsize, fname, flags) = match &item.font {
                Some(f) => (
                    if f.size > 0.0 { f.size } else { env_size },
                    f.name.as_deref().unwrap_or(env_name),
                    f.flags,
                ),
                None => (env_size, env_name, 0),
            };
            let (size, yoffset_layout, yoffset_centerline) =
                textspan_size(fname, &item.text, fsize, flags);
            width += size.x;
            mxfsize = mxfsize.max(fsize);
            mxysize = mxysize.max(size.y);
            maxoffset = maxoffset.max(yoffset_centerline);
            maxlayout = maxlayout.max(yoffset_layout);
        }
        // htmltable.c:1027-1044
        let lsize = if simple { mxysize } else { mxfsize };
        let lfsize = if simple {
            if i == 0 {
                maxlayout + maxoffset
            } else {
                mxysize
            }
        } else if i == 0 {
            mxfsize - maxoffset
        } else {
            mxfsize + ysize - curbline - maxoffset
        };
        curbline += lfsize;
        xsize = xsize.max(width);
        ysize += lsize;
        mxysize_single = mxysize;
    }
    let height = if spans.len() == 1 {
        mxysize_single
    } else {
        ysize
    };
    (xsize, height)
}

/// `size_html_cell` (htmltable.c:1092-1165).
fn size_html_cell(
    cell: &mut HtmlCell,
    parent_pad: Option<f64>,
    parent_border: Option<f64>,
    parent_cellborder: Option<f64>,
    env_size: f64,
    env_name: &str,
) {
    let pad = cell.data.pad.or(parent_pad).unwrap_or(DEFAULT_CELLPADDING);
    let border = cell
        .data
        .border
        .or(parent_cellborder)
        .or(parent_border)
        .unwrap_or(DEFAULT_BORDER);
    let child_sz = match &mut cell.child {
        HtmlChild::Tbl(t) => {
            size_html_tbl(t, env_size, env_name);
            html_tbl_dimension(t)
        }
        HtmlChild::Txt(spans) => {
            let (w, h) = size_html_txt(spans, env_size, env_name);
            Pt::new(w, h)
        }
    };
    let margin = 2.0 * (pad + border);
    cell.box_ur = Pt::new(
        (child_sz.x + margin).max(cell.data.width),
        (child_sz.y + margin).max(cell.data.height),
    );
}

/// `size_html_tbl` (htmltable.c:1620-1690): `processTbl`'s placement,
/// `set_cell_widths`/`set_cell_heights`, then the size tail.
fn size_html_tbl(tbl: &mut HtmlTbl, env_size: f64, env_name: &str) {
    // size the cells (the parent's inherited values are read first)
    let parent_pad = tbl.data.pad;
    let parent_border = tbl.data.border;
    let parent_cellborder = tbl.cellborder;
    for row in tbl.rows.iter_mut() {
        for cell in row.iter_mut() {
            size_html_cell(
                cell,
                parent_pad,
                parent_border,
                parent_cellborder,
                env_size,
                env_name,
            );
        }
    }
    // processTbl: assign row/col with the point-set conflict scan
    let mut occupied: Vec<Vec<bool>> = Vec::new();
    let mut cells: Vec<(usize, usize, usize, usize, Pt)> = Vec::new();
    let mut n_cols = 0usize;
    let mut n_rows = 0usize;
    for (r, row) in tbl.rows.iter().enumerate() {
        let mut c = 0usize;
        for cell in row {
            let end = cell.colspan.saturating_sub(1);
            loop {
                let lastc = c + end;
                let mut conflict = None;
                for cc in (c..=lastc).rev() {
                    if occupied
                        .get(r)
                        .and_then(|row| row.get(cc))
                        .copied()
                        .unwrap_or(false)
                    {
                        conflict = Some(cc);
                        break;
                    }
                }
                match conflict {
                    Some(cc) => c = cc + 1,
                    None => break,
                }
            }
            for j in c..c + cell.colspan {
                for i in r..r + cell.rowspan {
                    while occupied.len() <= i {
                        occupied.push(Vec::new());
                    }
                    let orow = &mut occupied[i];
                    while orow.len() <= j {
                        orow.push(false);
                    }
                    orow[j] = true;
                }
            }
            cells.push((r, c, cell.colspan, cell.rowspan, cell.box_ur));
            c += cell.colspan;
            n_cols = n_cols.max(c);
            n_rows = n_rows.max(r + cell.rowspan);
        }
    }
    tbl.column_count = n_cols;
    tbl.row_count = n_rows;
    let space = tbl.data.space.unwrap_or(DEFAULT_CELLSPACING);
    // set_cell_widths (htmltable.c:1280-1345)
    tbl.widths = vec![0.0; n_cols.max(1)];
    for (_, col, colspan, _, box_ur) in &cells {
        if *colspan > 1 {
            continue;
        }
        tbl.widths[*col] = tbl.widths[*col].max(box_ur.x);
    }
    for (_, col, colspan, _, box_ur) in &cells {
        if *colspan == 1 {
            continue;
        }
        let span_width: f64 = (0..*colspan).map(|j| tbl.widths[col + j]).sum();
        let spacing = (*colspan - 1) as f64 * space;
        if span_width + spacing < box_ur.x {
            let widen_by = (box_ur.x - spacing - span_width) / *colspan as f64;
            for j in 0..*colspan {
                tbl.widths[col + j] += widen_by;
            }
        }
    }
    for (_, col, colspan, _, box_ur) in &cells {
        // the widened cell box only feeds `pos_html_tbl`; the table size is
        // the column widths, already settled above
        let _ = (col, colspan, box_ur);
        let _min_width: f64 = (0..*colspan).map(|j| tbl.widths[col + j]).sum();
        let _spacing = (*colspan - 1) as f64 * space;
    }
    // set_cell_heights (htmltable.c:1352-1417)
    tbl.heights = vec![0.0; n_rows.max(1)];
    for (row, _, _, rowspan, box_ur) in &cells {
        if *rowspan > 1 {
            continue;
        }
        tbl.heights[*row] = tbl.heights[*row].max(box_ur.y);
    }
    for (row, _, _, rowspan, box_ur) in &cells {
        if *rowspan == 1 {
            continue;
        }
        let span_height: f64 = (0..*rowspan).map(|j| tbl.heights[row + j]).sum();
        let spacing = (*rowspan - 1) as f64 * space;
        if span_height + spacing < box_ur.y {
            let heighten_by = (box_ur.y - spacing - span_height) / *rowspan as f64;
            for j in 0..*rowspan {
                tbl.heights[row + j] += heighten_by;
            }
        }
    }
    for (row, _, _, rowspan, box_ur) in &cells {
        let _ = (row, rowspan, box_ur);
        let _min_height: f64 = (0..*rowspan).map(|j| tbl.heights[row + j]).sum();
        let _spacing = (*rowspan - 1) as f64 * space;
    }
}

/// `size_html_tbl`'s final dimension (htmltable.c:1667-1688).
fn html_tbl_dimension(tbl: &HtmlTbl) -> Pt {
    let space = tbl.data.space.unwrap_or(DEFAULT_CELLSPACING);
    let border = tbl.data.border.unwrap_or(DEFAULT_BORDER);
    let mut wd = (tbl.column_count as f64 + 1.0) * space + 2.0 * border;
    let mut ht = (tbl.row_count as f64 + 1.0) * space + 2.0 * border;
    for i in 0..tbl.column_count {
        wd += tbl.widths[i];
    }
    for i in 0..tbl.row_count {
        ht += tbl.heights[i];
    }
    Pt::new(wd.max(tbl.data.width), ht.max(tbl.data.height))
}

// -------------------------------------------------------------- poly sizing

/// Attribute view of a node: the `late_*` lookups `poly_init` makes.
struct NodeAttrs<'a> {
    g: &'a Graph,
    id: NodeId,
}

impl<'a> NodeAttrs<'a> {
    fn get(&self, name: &str) -> Option<&str> {
        self.g.node_attr(self.id, name)
    }
}

/// `poly_init`'s imagesize block (shapes.c:2021-2049): a
/// `usershape` node reads its `shapefile` (only `custom` has one),
/// every other shape its `image`; a loaded file pads by 2pt.
fn usershape_imagesize(attrs: &NodeAttrs) -> Pt {
    let raw = late_nnstring(attrs.get("shape"), DEFAULT_NODESHAPE);
    let shape_name = crate::common::shape::effective_shape_name(attrs.g, attrs.id, raw);
    // only the `custom` clone carries `usershape = true`
    let usershape = shape_name == "custom";
    let sfile = if usershape {
        attrs.get("shapefile")
    } else {
        match attrs.get("image") {
            Some(img) if !img.is_empty() => Some(img),
            _ => return Pt::default(),
        }
    };
    let (w, h) = crate::common::usershape::gvusershape_size(attrs.g, sfile);
    if w == -1.0 && h == -1.0 {
        Pt::default()
    } else {
        Pt::new(w + 2.0, h + 2.0)
    }
}

/// `quant` (shapes.c:3158-3166).
fn quant(v: f64, q: f64) -> f64 {
    let r = (v / q + 0.5).floor() * q;
    if r < 0.0 { 0.0 } else { r }
}

/// `poly_init` (shapes.c:1933-2500): every calculation in points, ending
/// with the final `ND_width`/`ND_height` and the vertex set the clipper
/// reads.
fn poly_init(n: &mut NodeGeom, attrs: &NodeAttrs) {
    let d = n.shape.desc;
    let is_plain = is_plain_shape(&n.shape.name);
    let regular = d.regular || mapbool(attrs.get("regular").unwrap_or_default());
    let mut peripheries = d.peripheries;
    let mut sides = d.sides;
    let mut orientation = d.orientation;
    let mut skew = d.skew;
    let mut distortion = d.distortion;

    let (mut width, mut height) = if is_plain {
        (0.0, 0.0)
    } else if regular {
        // userSize (shapes.c:1895): the larger of the width/height in points
        let w = inch2ps(late_double(attrs.get("width"), 0.0, MIN_NODEWIDTH));
        let h = inch2ps(late_double(attrs.get("height"), 0.0, MIN_NODEHEIGHT));
        let sz = w.max(h);
        if sz > 0.0 {
            (sz, sz)
        } else {
            let w = inch2ps(n.width);
            let h = inch2ps(n.height);
            let m = w.min(h);
            (m, m)
        }
    } else {
        (inch2ps(n.width), inch2ps(n.height))
    };

    peripheries = late_int(attrs.get("peripheries"), peripheries as i64, 0) as usize;
    orientation += late_double(attrs.get("orientation"), 0.0, -360.0);
    if sides == 0 {
        skew = late_double(attrs.get("skew"), 0.0, -100.0);
        sides = late_int(attrs.get("sides"), 4, 0) as usize;
        distortion = late_double(attrs.get("distortion"), 0.0, -100.0);
    }

    // the label dimension plus the minimal whitespace (shapes.c:1985-2006)
    let mut dimen = n.label.dimen;
    if (dimen.x > 0.0 || dimen.y > 0.0) && !is_plain {
        let margin = attrs.get("margin").unwrap_or_default();
        if margin.is_empty() {
            dimen.x += 4.0 * GAP;
            dimen.y += 2.0 * GAP;
        } else {
            // shapes.c:1990-2001: `sscanf(p, "%lf,%lf", …)` gates on i > 0
            let mut it = margin.split(',');
            let mx = strtod_prefix(it.next().unwrap_or("")).unwrap_or(0.0);
            let my = it.next().and_then(strtod_prefix);
            let mx = mx.max(0.0);
            let my = my.unwrap_or(mx).max(0.0);
            dimen.x += 2.0 * inch2ps(mx);
            dimen.y += 2.0 * inch2ps(my);
        }
    }
    let spacex = dimen.x - n.label.dimen.x;

    // quantum (shapes.c:2009-2015)
    let quantum = late_double(attrs.get("quantum"), 0.0, 0.0);
    if quantum > 0.0 {
        let q = inch2ps(quantum);
        dimen.x = quant(dimen.x, q);
        dimen.y = quant(dimen.y, q);
    }

    // imagesize (shapes.c:2021-2049): a `usershape` node's `shapefile`
    // (only `custom` has one) or any other shape's `image`
    let imagesize = usershape_imagesize(attrs);

    // the node bb starts at the label size (shapes.c:2046-2048)
    let mut bb = Pt::new(dimen.x.max(imagesize.x), dimen.y.max(imagesize.y));

    if sides <= 2 && (distortion != 0.0 || skew != 0.0) {
        sides = 120;
    }

    // labelloc → valign (shapes.c:2051-2057)
    let labelloc = attrs.get("labelloc").unwrap_or_default();
    match labelloc.as_bytes().first() {
        Some(&b't') | Some(&b'b') => n.label.valign = labelloc.as_bytes()[0] as char,
        _ => n.label.valign = 'c',
    }

    let is_box = sides == 4 && (orientation % 90.0).abs() < 0.5 && distortion == 0.0 && skew == 0.0;
    if is_box {
        // for regular boxes the fit is exact (shapes.c:2061-2063)
    } else if d.size_gen != PolyGen::None {
        // `bb = pd->size_gen(bb)` (shapes.c:2075-2078)
        bb = match d.size_gen {
            PolyGen::Star => {
                let s = crate::common::shape::star_size((bb.x, bb.y));
                Pt::new(s.0, s.1)
            }
            _ => {
                let s = crate::common::shape::cylinder_size((bb.x, bb.y));
                Pt::new(s.0, s.1)
            }
        };
    } else {
        // the smallest ellipse containing bb, padded for the shape
        let temp = bb.y * SQRT2;
        if height > temp && n.label.valign == 'c' {
            bb.x *= (1.0 / (1.0 - (bb.y / height) * (bb.y / height))).sqrt();
        } else {
            bb.x *= SQRT2;
            bb.y = temp;
        }
        if sides > 2 {
            let temp = (PI / sides as f64).cos();
            bb.x /= temp;
            bb.y /= temp;
        }
    }

    // increase node size to width/height if needed (shapes.c:2095-2114)
    let fixed_raw = attrs.get("fixedsize").unwrap_or("false").to_string();
    let fixedshape = fixed_raw == "shape";
    let fixed = mapbool(&fixed_raw);
    if fixedshape || fixed {
        bb = Pt::new(width, height);
    } else {
        width = width.max(bb.x);
        height = height.max(bb.y);
        bb.x = width;
        bb.y = height;
    }
    if regular {
        width = bb.x.max(bb.y);
        height = width;
        bb.x = width;
        bb.y = height;
    }

    // the label's justification space (shapes.c:2117-2140)
    if !mapbool(attrs.get("nojustify").unwrap_or("false")) {
        if is_box {
            n.label.space.x = dimen.x.max(bb.x) - spacex;
        } else if dimen.y < bb.y {
            let temp = bb.x * (1.0 - (dimen.y * dimen.y) / (bb.y * bb.y)).sqrt();
            n.label.space.x = dimen.x.max(temp) - spacex;
        } else {
            n.label.space.x = dimen.x - spacex;
        }
    } else {
        n.label.space.x = dimen.x - spacex;
    }

    let penwidth = late_double(
        attrs.get("penwidth"),
        DEFAULT_NODEPENWIDTH,
        MIN_NODEPENWIDTH,
    );
    n.penwidth = penwidth;
    let mut outp = peripheries;
    if peripheries < 1 {
        outp = 1;
    }
    if peripheries >= 1 && penwidth > 0.0 {
        outp += 1;
    }

    if sides < 3 {
        // ellipses (shapes.c:2157-2201)
        sides = 2;
        let p = Pt::new(bb.x / 2.0, bb.y / 2.0);
        let mut vertices = Vec::with_capacity(outp * sides);
        vertices.push(Pt::new(-p.x, -p.y));
        vertices.push(p);
        if peripheries > 1 {
            let mut pp = p;
            for _ in 1..peripheries {
                pp.x += GAP;
                pp.y += GAP;
                vertices.push(Pt::new(-pp.x, -pp.y));
                vertices.push(pp);
            }
            bb.x = 2.0 * pp.x;
            bb.y = 2.0 * pp.y;
        }
        let mut outline_bb = bb;
        if outp > peripheries {
            // an outline half the penwidth outside the outermost periphery;
            // C keeps the loop's final P (the last periphery corner)
            let mut pp = if peripheries > 1 {
                let last = vertices[vertices.len() - 1];
                Pt::new(last.x.abs(), last.y.abs())
            } else {
                p
            };
            pp.x += penwidth / 2.0;
            pp.y += penwidth / 2.0;
            vertices.push(Pt::new(-pp.x, -pp.y));
            vertices.push(pp);
            outline_bb = Pt::new(2.0 * pp.x, 2.0 * pp.y);
        }
        // the C final store (shapes.c:2369-2381): the fixedshape arm fmaxes
        // the label dimension into both pairs
        if fixedshape {
            n.width = ps2inch(dimen.x.max(bb.x));
            n.height = ps2inch(dimen.y.max(bb.y));
            n.outline_width = ps2inch(dimen.x.max(outline_bb.x));
            n.outline_height = ps2inch(dimen.y.max(outline_bb.y));
        } else {
            n.width = ps2inch(bb.x);
            n.height = ps2inch(bb.y);
            n.outline_width = ps2inch(outline_bb.x);
            n.outline_height = ps2inch(outline_bb.y);
        }
        n.info = Some(ShapeInfo::Poly(PolyInfo {
            peripheries,
            sides,
            fixedshape,
            regular,
            vertices,
        }));
        return;
    }

    // polygons (shapes.c:2204-2416)
    let mut vertices: Vec<Pt> = vec![Pt::default(); outp * sides];
    let mut xmax = 0.0f64;
    let mut ymax = 0.0f64;
    {
        let sectorangle = 2.0 * PI / sides as f64;
        let sidelength = (sectorangle / 2.0).sin();
        let skewsum = distortion.abs() + skew.abs();
        let skewdist = (skewsum * skewsum + 1.0).sqrt();
        let gdistortion = distortion * SQRT2 / (sectorangle / 2.0).cos();
        let gskew = skew / 2.0;
        let mut angle = (sectorangle - PI) / 2.0;
        let sinx = angle.sin();
        let cosx = angle.cos();
        let mut r = Pt::new(0.5 * cosx, 0.5 * sinx);
        angle += (PI - sectorangle) / 2.0;
        for i in 0..sides {
            angle += sectorangle;
            let sinx = angle.sin();
            let cosx = angle.cos();
            r.x += sidelength * cosx;
            r.y += sidelength * sinx;
            let mut p = Pt::new(r.x * (skewdist + r.y * gdistortion) + r.y * gskew, r.y);
            let alpha = orientation.to_radians() + p.y.atan2(p.x);
            let sinx = alpha.sin();
            let cosx = alpha.cos();
            let h = (p.x * p.x + p.y * p.y).sqrt();
            p.x = h;
            p.y = h;
            p.x *= cosx;
            p.y *= sinx;
            p.x *= bb.x;
            p.y *= bb.y;
            xmax = xmax.max(p.x.abs());
            ymax = ymax.max(p.y.abs());
            vertices[i] = p;
            if is_box {
                // enforce exact symmetry of a box (shapes.c:2284-2290)
                vertices[1] = Pt::new(-p.x, p.y);
                vertices[2] = Pt::new(-p.x, -p.y);
                vertices[3] = Pt::new(p.x, -p.y);
                break;
            }
        }
    }
    xmax *= 2.0;
    ymax *= 2.0;
    bb = Pt::new(width.max(xmax), height.max(ymax));
    let mut outline_bb = bb;
    let scalex = bb.x / xmax;
    let scaley = bb.y / ymax;
    for v in vertices.iter_mut().take(sides) {
        v.x *= scalex;
        v.y *= scaley;
    }
    if outp > 1 {
        // the periphery and outline expansion (shapes.c:2419-2470)
        let r0 = vertices[0];
        let mut q = r0;
        for j in 1..sides {
            q = vertices[(sides - j) % sides];
            if q != r0 {
                break;
            }
        }
        let mut beta = (r0.y - q.y).atan2(r0.x - q.x);
        let mut q_prev = q;
        let mut cosx = 0.0;
        let mut sinx = 0.0;
        for i in 0..sides {
            let mut q = vertices[i];
            if q != q_prev {
                let mut rr = q;
                for j in 1..sides {
                    rr = vertices[(i + j) % sides];
                    if rr != q {
                        break;
                    }
                }
                let alpha = beta;
                beta = (rr.y - q.y).atan2(rr.x - q.x);
                let gamma = (alpha + PI - beta) / 2.0;
                let temp = GAP / gamma.sin();
                sinx = (alpha - gamma).sin() * temp;
                cosx = (alpha - gamma).cos() * temp;
            }
            q_prev = q;
            for j in 1..peripheries {
                q.x += cosx;
                q.y += sinx;
                vertices[i + j * sides] = q;
            }
            if outp > peripheries {
                q.x += cosx * penwidth / 2.0 / GAP;
                q.y += sinx * penwidth / 2.0 / GAP;
                vertices[i + peripheries * sides] = q;
            }
        }
        for i in 0..sides {
            let p = vertices[i + (peripheries - 1) * sides];
            bb.x = bb.x.max(2.0 * p.x.abs());
            bb.y = bb.y.max(2.0 * p.y.abs());
            let q = vertices[i + (outp - 1) * sides];
            outline_bb.x = outline_bb.x.max(2.0 * q.x.abs());
            outline_bb.y = outline_bb.y.max(2.0 * q.y.abs());
        }
    }
    if fixedshape {
        n.width = ps2inch(dimen.x.max(bb.x));
        n.height = ps2inch(dimen.y.max(bb.y));
        n.outline_width = ps2inch(dimen.x.max(outline_bb.x));
        n.outline_height = ps2inch(dimen.y.max(outline_bb.y));
    } else {
        n.width = ps2inch(bb.x);
        n.height = ps2inch(bb.y);
        n.outline_width = ps2inch(outline_bb.x);
        n.outline_height = ps2inch(outline_bb.y);
    }
    n.info = Some(ShapeInfo::Poly(PolyInfo {
        peripheries,
        sides,
        fixedshape,
        regular,
        vertices,
    }));
}

/// `point_init` (shapes.c:3102-3185).
fn point_init(n: &mut NodeGeom, attrs: &NodeAttrs) {
    let peripheries0 = n.shape.desc.peripheries;
    let w = late_double(attrs.get("width"), f64::MAX, MIN_NODEWIDTH);
    let h = late_double(attrs.get("height"), f64::MAX, MIN_NODEHEIGHT);
    if w == f64::MAX && h == f64::MAX {
        n.width = DEF_POINT;
        n.height = DEF_POINT;
    } else {
        let mut w = w.min(h);
        if w > 0.0 {
            w = w.max(MIN_POINT);
        }
        n.width = w;
        n.height = w;
    }
    let mut sz = inch2ps(n.width);
    let peripheries = late_int(attrs.get("peripheries"), peripheries0 as i64, 0) as usize;
    let mut outp = if peripheries < 1 { 1 } else { peripheries };
    let penwidth = late_double(
        attrs.get("penwidth"),
        DEFAULT_NODEPENWIDTH,
        MIN_NODEPENWIDTH,
    );
    if peripheries >= 1 && penwidth > 0.0 {
        outp += 1;
    }
    let sides = 2usize;
    let mut vertices = Vec::with_capacity(outp * sides);
    let p = sz / 2.0;
    vertices.push(Pt::new(-p, -p));
    vertices.push(Pt::new(p, p));
    let mut pp = Pt::new(p, p);
    if peripheries > 1 {
        for _ in 1..peripheries {
            pp.x += GAP;
            pp.y += GAP;
            vertices.push(Pt::new(-pp.x, -pp.y));
            vertices.push(pp);
        }
        sz = 2.0 * pp.x;
    }
    if peripheries >= 1 && penwidth > 0.0 && outp > peripheries {
        pp.x += penwidth / 2.0;
        pp.y += penwidth / 2.0;
        vertices.push(Pt::new(-pp.x, -pp.y));
        vertices.push(pp);
    }
    let sz_outline = 2.0 * pp.x;
    n.width = ps2inch(sz);
    n.height = ps2inch(sz);
    n.outline_width = ps2inch(sz_outline);
    n.outline_height = ps2inch(sz_outline);
    n.penwidth = penwidth;
    n.info = Some(ShapeInfo::Point(PolyInfo {
        peripheries,
        sides: 2,
        fixedshape: false,
        // poly->regular = true (shapes.c:3170) - the CIRCLE kind
        regular: true,
        vertices,
    }));
}

// ------------------------------------------------------------- record parse

const HASTEXT: u32 = 1;
const HASPORT: u32 = 2;
const HASTABLE: u32 = 4;
const INTEXT: u32 = 8;
const INPORT: u32 = 16;

fn is_ctrl(c: char) -> bool {
    matches!(c, '{' | '}' | '|' | '<' | '>')
}

/// `parse_reclbl` (shapes.c:3358-3501), byte for byte over the label text.
struct RecordParser {
    chars: Vec<char>,
    pos: usize,
}

/// The per-field context `parse_reclbl` builds (`text`/`port` buffers with
/// their hardspace marks).
struct FieldBuf {
    text: Vec<char>,
    port: Vec<char>,
    hstsp: usize,
    hspsp: usize,
}

impl FieldBuf {
    fn new() -> FieldBuf {
        FieldBuf {
            text: Vec::new(),
            port: Vec::new(),
            hstsp: 0,
            hspsp: 0,
        }
    }
}

impl RecordParser {
    fn cur(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn parse_reclbl(
        &mut self,
        lr: bool,
        flag: bool,
        graph: &str,
        name: &str,
        fontname: &str,
        fontsize: f64,
        fontcolor: &str,
        latin1: bool,
    ) -> Option<Field> {
        let mut rv = Field {
            n_flds: 0,
            fld: Vec::new(),
            lp: None,
            id: None,
            lr,
            size: Pt::default(),
            b_ll: Pt::default(),
            b_ur: Pt::default(),
            sides: 0,
        };
        // the `maxf` scan (shapes.c:3369-3384)
        let mut cnt = 0i32;
        let mut maxf = 1usize;
        let mut i = self.pos;
        while let Some(&c) = self.chars.get(i) {
            if c == '\\' {
                i += 1;
                if let Some(&nx) = self.chars.get(i)
                    && (nx == '{' || nx == '}' || nx == '|' || nx == '\\')
                {
                    i += 1;
                    continue;
                }
            }
            match c {
                '{' => cnt += 1,
                '}' => cnt -= 1,
                '|' if cnt == 0 => maxf += 1,
                _ => {}
            }
            if cnt < 0 {
                break;
            }
            i += 1;
        }
        rv.fld = Vec::with_capacity(maxf);
        let mut mode = 0u32;
        let mut fi = 0usize;
        let mut buf = FieldBuf::new();
        let mut tmpport: Option<String> = None;
        let mut ishardspace = false;
        let mut wflag = true;
        while wflag {
            match self.cur() {
                None => {
                    // the `'\000'` arm
                    if !flag || (mode & INPORT) != 0 {
                        return None;
                    }
                    if (mode & HASTABLE) == 0 {
                        rv.fld.push(Field {
                            n_flds: 0,
                            fld: Vec::new(),
                            lp: None,
                            id: None,
                            lr: true,
                            size: Pt::default(),
                            b_ll: Pt::default(),
                            b_ur: Pt::default(),
                            sides: 0,
                        });
                        let idx = fi;
                        fi += 1;
                        if let Some(p) = tmpport.take() {
                            rv.fld[idx].id = Some(p);
                        }
                        if (mode & (HASTEXT | HASTABLE)) == 0 {
                            mode |= HASTEXT;
                            buf.text.push(' ');
                        }
                        if (mode & HASTEXT) != 0 {
                            let lp = close_field_text(
                                &mut buf, graph, name, fontname, fontsize, fontcolor, latin1,
                            );
                            rv.fld[idx].lp = Some(lp);
                        }
                    }
                    wflag = false;
                }
                Some(c) if (c as u32) < ' ' as u32 => {
                    // "Ignore non-0 control characters" (shapes.c:3396)
                    self.pos += 1;
                }
                Some('<') => {
                    if (mode & (HASTABLE | HASPORT)) != 0 {
                        return None;
                    }
                    mode |= HASPORT | INPORT;
                    self.pos += 1;
                    buf.port.clear();
                    buf.hspsp = 0;
                }
                Some('>') => {
                    if (mode & INPORT) == 0 {
                        return None;
                    }
                    let len = buf.port.len();
                    if len > 1 && buf.port[len - 1] == ' ' && len - 1 != buf.hspsp {
                        buf.port.pop();
                    }
                    tmpport = Some(buf.port.iter().collect());
                    mode &= !INPORT;
                    self.pos += 1;
                }
                Some('{') => {
                    self.pos += 1;
                    if mode != 0 || self.cur().is_none() {
                        return None;
                    }
                    mode = HASTABLE;
                    let sub =
                        self.parse_reclbl(!lr, false, graph, name, fontname, fontsize, fontcolor, latin1)?;
                    rv.fld.push(sub);
                    fi += 1;
                }
                Some('}') | Some('|') => {
                    if (mode & INPORT) != 0 {
                        return None;
                    }
                    if (mode & HASTABLE) == 0 {
                        rv.fld.push(Field {
                            n_flds: 0,
                            fld: Vec::new(),
                            lp: None,
                            id: None,
                            lr: true,
                            size: Pt::default(),
                            b_ll: Pt::default(),
                            b_ur: Pt::default(),
                            sides: 0,
                        });
                        let idx = fi;
                        fi += 1;
                        if let Some(p) = tmpport.take() {
                            rv.fld[idx].id = Some(p);
                        }
                        if (mode & (HASTEXT | HASTABLE)) == 0 {
                            mode |= HASTEXT;
                            buf.text.push(' ');
                        }
                        if (mode & HASTEXT) != 0 {
                            let lp = close_field_text(
                                &mut buf, graph, name, fontname, fontsize, fontcolor, latin1,
                            );
                            rv.fld[idx].lp = Some(lp);
                        }
                    }
                    if self.cur() == Some('}') {
                        self.pos += 1;
                        rv.n_flds = fi;
                        return Some(rv);
                    }
                    mode = 0;
                    self.pos += 1;
                }
                Some('\\') => {
                    if let Some(next) = self.chars.get(self.pos + 1).copied() {
                        if is_ctrl(next) {
                            // nothing
                        } else if next == ' ' {
                            ishardspace = true;
                        } else {
                            buf.text.push('\\');
                            mode |= INTEXT | HASTEXT;
                        }
                        self.pos += 1;
                    }
                    // fall through to dotext with the current char
                    if self.dotext(&mut buf, &mut mode, ishardspace) {
                        return None;
                    }
                }
                Some(_) => {
                    if self.dotext(&mut buf, &mut mode, ishardspace) {
                        return None;
                    }
                }
            }
        }
        rv.n_flds = fi;
        Some(rv)
    }

    /// The `default: dotext:` block; `true` is a parse error.
    fn dotext(&mut self, buf: &mut FieldBuf, mode: &mut u32, ishardspace: bool) -> bool {
        let Some(c) = self.cur() else {
            return false;
        };
        if (*mode & HASTABLE) != 0 && c != ' ' {
            return true;
        }
        if (*mode & (INTEXT | INPORT)) == 0 && c != ' ' {
            *mode |= INTEXT | HASTEXT;
        }
        if (*mode & INTEXT) != 0 {
            let prev_space = buf.text.last() == Some(&' ');
            if !(c == ' ' && !ishardspace && prev_space) {
                buf.text.push(c);
                if ishardspace {
                    buf.hstsp = buf.text.len() - 1;
                }
            }
        } else if (*mode & INPORT) != 0 {
            let prev_space = buf.port.last() == Some(&' ');
            if !(c == ' ' && !ishardspace && prev_space) {
                buf.port.push(c);
                if ishardspace {
                    buf.hspsp = buf.port.len() - 1;
                }
            }
        }
        self.pos += 1;
        // `while ((*reclblp & 0xc0) == 0x80) *tsp++ = *reclblp++;`
        while let Some(b) = self.cur() {
            if (b as u32 & 0xC0) == 0x80 && b as u32 >= 0x80 {
                buf.text.push(b);
                self.pos += 1;
            } else {
                break;
            }
        }
        false
    }
}

/// The `if (mode & HASTEXT)` tail of the field-closing arm: trim one
/// trailing space and make the field's label.
fn close_field_text(
    buf: &mut FieldBuf,
    graph: &str,
    name: &str,
    fontname: &str,
    fontsize: f64,
    fontcolor: &str,
    latin1: bool,
) -> Label {
    let len = buf.text.len();
    if len > 1 && buf.text[len - 1] == ' ' && len - 1 != buf.hstsp {
        buf.text.pop();
    }
    let t: String = buf.text.iter().collect();
    buf.text.clear();
    buf.hstsp = 0;
    make_label(
        &t,
        false,
        false,
        fontsize,
        fontname,
        fontcolor,
        &ObjRef::Node {
            graph: graph.to_string(),
            name: name.to_string(),
        },
        latin1,
    )
}

/// `record_init` (shapes.c:3663-3715).
fn record_init(n: &mut NodeGeom, attrs: &NodeAttrs, rankdir: u8, latin1: bool) -> io::Result<()> {
    // `flip = !GD_realflip(agraphof(n))` (types.h:380): true unless the
    // rankdir is LR/RL
    let flip = rankdir & 1 == 0;
    let parse = |text: &str| {
        let mut parser = RecordParser {
            chars: text.chars().collect(),
            pos: 0,
        };
        parser.parse_reclbl(
            flip,
            true,
            "",
            &n.name,
            &n.label.fontname,
            n.label.fontsize,
            &n.label.fontcolor,
            latin1,
        )
    };
    let info = match parse(&n.label.text) {
        Some(info) => info,
        None => {
            // shapes.c:3688-3693: an unparseable label re-parses as `\N`.
            // The `Error: bad label format <label>` line is *not* printed
            // here: C's record_init runs once, at layout time, and the
            // agerrorf at shapes.c:3682 prints there (dotinit/nodeinit raise
            // it through the run's diagnostics sink).  This is the render-side
            // re-derivation, so it only has to build the same `\N` tree.
            match parse("\\N") {
                Some(info) => info,
                None => {
                    return Err(io::Error::other(format!(
                        "bad label format {}",
                        n.label.text
                    )));
                }
            }
        }
    };
    finish_record(n, info, attrs);
    Ok(())
}

/// `record_init`'s tail: size, resize, position, and the final node size.
fn finish_record(n: &mut NodeGeom, mut info: Field, attrs: &NodeAttrs) {
    size_reclbl(&mut info, attrs);
    let mut sz = Pt::new(inch2ps(n.width), inch2ps(n.height));
    let fixed = mapbool(attrs.get("fixedsize").unwrap_or("false"));
    if !fixed {
        sz.x = sz.x.max(info.size.x);
        sz.y = sz.y.max(info.size.y);
    }
    let nojustify = mapbool(attrs.get("nojustify").unwrap_or("false"));
    resize_reclbl(&mut info, sz, nojustify);
    pos_reclbl(&mut info, Pt::new(-sz.x / 2.0, sz.y / 2.0), 0b1111);
    n.width = ps2inch(info.size.x);
    // shapes.c:3711: "+1 to fix rounding diff between layout and rendering"
    n.height = ps2inch(info.size.y + 1.0);
    n.outline_width = n.width;
    n.outline_height = n.height;
    n.info = Some(ShapeInfo::Record(Box::new(info)));
}

/// `size_reclbl` (shapes.c:3502-3545).
fn size_reclbl(f: &mut Field, attrs: &NodeAttrs) -> Pt {
    let d = if let Some(lp) = f.lp.as_mut() {
        let mut dimen = lp.dimen;
        if dimen.x > 0.0 || dimen.y > 0.0 {
            let margin = attrs.get("margin").unwrap_or_default();
            if margin.is_empty() {
                dimen.x += 4.0 * GAP;
                dimen.y += 2.0 * GAP;
            } else {
                let mut it = margin.split(',');
                let mx = strtod_prefix(it.next().unwrap_or("")).unwrap_or(0.0);
                let my = it.next().and_then(strtod_prefix);
                dimen.x += 2.0 * inch2ps(mx);
                dimen.y += 2.0 * inch2ps(my.unwrap_or(mx));
            }
        }
        dimen
    } else {
        let mut d = Pt::default();
        for i in 0..f.fld.len() {
            let d0 = size_reclbl(&mut f.fld[i], attrs);
            if f.lr {
                d.x += d0.x;
                d.y = d.y.max(d0.y);
            } else {
                d.y += d0.y;
                d.x = d.x.max(d0.x);
            }
        }
        d
    };
    f.size = d;
    d
}

/// `resize_reclbl` (shapes.c:3547-3590).
fn resize_reclbl(f: &mut Field, sz: Pt, nojustify: bool) {
    let d = sz.sub(f.size);
    f.size = sz;
    if let Some(lp) = f.lp.as_mut().filter(|_| !nojustify) {
        // C: `f->lp->space.x += d.x` — the field carries a label here
        lp.space.x += d.x;
        lp.space.y += d.y;
    }
    if !f.fld.is_empty() {
        let inc = if f.lr {
            d.x / f.n_flds as f64
        } else {
            d.y / f.n_flds as f64
        };
        for i in 0..f.n_flds {
            // `amt = (int)((i + 1) * inc) - (int)(i * inc)`
            let amt = (((i + 1) as f64 * inc) as i32 - ((i as f64) * inc) as i32) as f64;
            let newsz = if f.lr {
                Pt::new(f.fld[i].size.x + amt, sz.y)
            } else {
                Pt::new(sz.x, f.fld[i].size.y + amt)
            };
            resize_reclbl(&mut f.fld[i], newsz, nojustify);
        }
    }
}

/// `pos_reclbl` (shapes.c:3600-3628).
fn pos_reclbl(f: &mut Field, ul: Pt, sides: u8) {
    f.sides = sides;
    f.b_ll = Pt::new(ul.x, ul.y - f.size.y);
    f.b_ur = Pt::new(ul.x + f.size.x, ul.y);
    let last = f.n_flds as i64 - 1;
    let mut ul = ul;
    for i in 0..f.n_flds {
        let mask;
        if sides != 0 {
            if f.lr {
                if i as i64 == 0 {
                    mask = if i as i64 == last {
                        TOP | BOTTOM | LEFT | RIGHT
                    } else {
                        TOP | BOTTOM | LEFT
                    };
                } else if i as i64 == last {
                    mask = TOP | BOTTOM | RIGHT;
                } else {
                    mask = TOP | BOTTOM;
                }
            } else if i as i64 == 0 {
                mask = if i as i64 == last {
                    TOP | BOTTOM | LEFT | RIGHT
                } else {
                    TOP | RIGHT | LEFT
                };
            } else if i as i64 == last {
                mask = LEFT | BOTTOM | RIGHT;
            } else {
                mask = LEFT | RIGHT;
            }
        } else {
            mask = 0;
        }
        // split the borrow: children are positioned one at a time
        let child = &mut f.fld[i];
        pos_reclbl(child, ul, sides & mask);
        if f.lr {
            ul.x += f.fld[i].size.x;
        } else {
            ul.y -= f.fld[i].size.y;
        }
    }
}

// -------------------------------------------------------- shape containment

/// `same_side` (shapes.c:373-388): both p0 and p1 on the same side of L0-L1.
fn same_side(p0: Pt, p1: Pt, l0: Pt, l1: Pt) -> bool {
    let a = -(l1.y - l0.y);
    let b = l1.x - l0.x;
    let c = a * l0.x + b * l0.y;
    let s0 = a * p0.x + b * p0.y - c >= 0.0;
    let s1 = a * p1.x + b * p1.y - c >= 0.0;
    s0 == s1
}

/// The cached state of `inside_t` (shapes.c:2432-2452).
#[derive(Default)]
struct InsideCtx {
    lastn: Option<NodeId>,
    last: usize,
    scalex: f64,
    scaley: f64,
    box_urx: f64,
    box_ury: f64,
    outp: usize,
}

/// `poly_inside` (shapes.c:2455-2545) for rankdir TB (no rotation).
fn poly_inside(ctx: &mut InsideCtx, n: &NodeGeom, p: Pt) -> bool {
    let Some(ShapeInfo::Poly(poly)) = n.info.as_ref() else {
        return false;
    };
    let sides = poly.sides;
    let vertices = &poly.vertices;
    let peripheries = poly.peripheries;
    if ctx.lastn != Some(n.id) {
        // shapes.c:2434-2441 — the fixedshape branch sizes everything from
        // the drawn vertices' own box (polyBB), not the stored ND_* dims
        let (n_width, n_height, n_outline_width, n_outline_height, xsize, ysize) = if poly.fixedshape
        {
            let peris = peripheries.max(1);
            let ring = &vertices[(peris - 1) * sides..peris * sides];
            let mut bb = (ring[0], ring[0]);
            for &v in &ring[1..] {
                bb.0.x = bb.0.x.min(v.x);
                bb.0.y = bb.0.y.min(v.y);
                bb.1.x = bb.1.x.max(v.x);
                bb.1.y = bb.1.y.max(v.y);
            }
            let w = bb.1.x - bb.0.x;
            let h = bb.1.y - bb.0.y;
            // the render model carries no flip (GD_rankdir is the engine's
            // 0 here — osage never flips)
            let (xsize, ysize) = (w, h);
            (w, h, w, h, xsize, ysize)
        } else {
            let xsize = n.lw + n.rw;
            let ysize = n.ht;
            (
                inch2ps(n.width),
                inch2ps(n.height),
                inch2ps(n.outline_width),
                inch2ps(n.outline_height),
                xsize,
                ysize,
            )
        };
        ctx.scalex = n_width;
        if xsize != 0.0 {
            ctx.scalex /= xsize;
        }
        ctx.scaley = n_height;
        if ysize != 0.0 {
            ctx.scaley /= ysize;
        }
        ctx.box_urx = n_outline_width / 2.0;
        ctx.box_ury = n_outline_height / 2.0;
        let penwidth = n.penwidth;
        if peripheries >= 1 && penwidth > 0.0 {
            ctx.outp = peripheries * sides;
        } else if peripheries < 1 {
            ctx.outp = 0;
        } else {
            ctx.outp = (peripheries - 1) * sides;
        }
        ctx.last = 0;
        ctx.lastn = Some(n.id);
    }
    let p = Pt::new(p.x * ctx.scalex, p.y * ctx.scaley);
    if p.x.abs() > ctx.box_urx || p.y.abs() > ctx.box_ury {
        return false;
    }
    if sides <= 2 {
        return (p.x / ctx.box_urx).hypot(p.y / ctx.box_ury) < 1.0;
    }
    let o = ctx.outp;
    let origin = Pt::new(0.0, 0.0);
    // the fast segment test, then the full scan (shapes.c:2508-2543)
    let mut i = ctx.last % sides;
    let mut i1 = (i + 1) % sides;
    let q = vertices[i + o];
    let r = vertices[i1 + o];
    if !same_side(p, origin, q, r) {
        return false;
    }
    let s = same_side(p, q, r, origin);
    if s && same_side(p, r, origin, q) {
        return true;
    }
    let side = s;
    for _ in 1..sides {
        if side {
            i = i1;
            i1 = (i + 1) % sides;
        } else {
            i1 = i;
            i = (i + sides - 1) % sides;
        }
        let q = vertices[i + o];
        let r = vertices[i1 + o];
        if !same_side(p, origin, q, r) {
            ctx.last = i;
            return false;
        }
    }
    ctx.last = i;
    true
}

/// `point_inside` (shapes.c:3196-3230) for rankdir TB.
fn point_inside(ctx: &mut InsideCtx, n: &NodeGeom, p: Pt) -> bool {
    let Some(ShapeInfo::Point(poly)) = n.info.as_ref() else {
        return false;
    };
    let sides = 2usize;
    if ctx.lastn != Some(n.id) {
        let penwidth = n.penwidth;
        if poly.peripheries >= 1 && penwidth > 0.0 {
            ctx.outp = sides * poly.peripheries;
        } else if poly.peripheries < 1 {
            ctx.outp = 0;
        } else {
            ctx.outp = sides * (poly.peripheries - 1);
        }
        ctx.lastn = Some(n.id);
    }
    let radius = poly.vertices[ctx.outp + 1].x;
    if p.x.abs() > radius || p.y.abs() > radius {
        return false;
    }
    p.x.hypot(p.y) <= radius
}

/// `record_inside` (shapes.c:3762-3790): the whole-record box extended by
/// half the penwidth.
fn record_inside(field: &Field, n: &NodeGeom, p: Pt) -> bool {
    let ext = n.penwidth / 2.0;
    let ll = Pt::new(field.b_ll.x - ext, field.b_ll.y - ext);
    let ur = Pt::new(field.b_ur.x + ext, field.b_ur.y + ext);
    // INSIDE(p, bb): LL < p && p < UR (geom.h)
    p.x > ll.x && p.x < ur.x && p.y > ll.y && p.y < ur.y
}

/// The node's inside function (`shape_clip`'s `insidefn`); `p` is relative
/// to the node center.
fn node_inside(ctx: &mut InsideCtx, n: &NodeGeom, p: Pt) -> bool {
    match n.shape.kind {
        ShapeKind::Poly => poly_inside(ctx, n, p),
        ShapeKind::Point => point_inside(ctx, n, p),
        ShapeKind::Record => match n.info.as_ref() {
            Some(ShapeInfo::Record(f)) => record_inside(f, n, p),
            _ => false,
        },
        ShapeKind::Epsf => false,
    }
}

// ------------------------------------------------------------------ Béziers

/// `Bezier` (utils.c:1007-1035): de Casteljau evaluation and split.
fn bezier(v: &[Pt; 4], t: f64, left: Option<&mut [Pt; 4]>, right: Option<&mut [Pt; 4]>) -> Pt {
    const DEGREE: usize = 3;
    let mut vtemp = [[Pt::default(); 4]; 4];
    // utils.c:1017-1019 copies the control points element by element
    vtemp[0][..=DEGREE].copy_from_slice(&v[..=DEGREE]);
    for i in 1..=DEGREE {
        for j in 0..=(DEGREE - i) {
            vtemp[i][j] = Pt::new(
                (1.0 - t) * vtemp[i - 1][j].x + t * vtemp[i - 1][j + 1].x,
                (1.0 - t) * vtemp[i - 1][j].y + t * vtemp[i - 1][j + 1].y,
            );
        }
    }
    if let Some(left) = left {
        for j in 0..=DEGREE {
            left[j] = vtemp[j][0];
        }
    }
    if let Some(right) = right {
        for j in 0..=DEGREE {
            right[j] = vtemp[DEGREE - j][j];
        }
    }
    vtemp[DEGREE][0]
}

/// `bezier_clip` (splines.c:117-168): binary search the curve into the shape.
fn bezier_clip(sp: &mut [Pt; 4], left_inside: bool, inside: &mut dyn FnMut(Pt) -> bool) {
    let mut seg = [Pt::default(); 4];
    let mut best = [Pt::default(); 4];
    let mut pt = if left_inside { sp[0] } else { sp[3] };
    let mut low = 0.0;
    let mut high = 1.0;
    let mut found = false;
    loop {
        let opt = pt;
        let t = (high + low) / 2.0;
        if left_inside {
            pt = bezier(sp, t, None, Some(&mut seg));
            if inside(pt) {
                low = t;
                best = seg;
                found = true;
            } else {
                high = t;
            }
        } else {
            pt = bezier(sp, t, Some(&mut seg), None);
            if inside(pt) {
                high = t;
                best = seg;
                found = true;
            } else {
                low = t;
            }
        }
        // C: `while (fabs(opt.x - pt.x) > .5 || fabs(opt.y - pt.y) > .5)` —
        // written as a positive exit test this never fires for NaN points and
        // the loop does not terminate (a NaN node `pos` reaches it)
        if !((opt.x - pt.x).abs() > 0.5 || (opt.y - pt.y).abs() > 0.5) {
            break;
        }
    }
    if found {
        *sp = best;
    } else {
        *sp = seg;
    }
}

/// `shape_clip0` (splines.c:141-166).
fn shape_clip0(
    ctx: &mut InsideCtx,
    inside: &mut dyn FnMut(&mut InsideCtx, Pt) -> bool,
    n: &NodeGeom,
    curve: &mut [Pt; 4],
    left_inside: bool,
) {
    let coord = n.coord;
    let mut c = [
        curve[0].sub(coord),
        curve[1].sub(coord),
        curve[2].sub(coord),
        curve[3].sub(coord),
    ];
    // the nested closure hands the context through
    let mut wrapped = |p: Pt| inside(ctx, p);
    bezier_clip(&mut c, left_inside, &mut wrapped);
    for i in 0..4 {
        curve[i] = c[i].add(coord);
    }
}

/// `arrow_flags` (arrows.c:215-246) reduced to plain's inputs: the graph
/// directedness plus `dir`/`arrowhead`/`arrowtail`. Resolved at clip time,
/// like C's `arrow_clip`, so a failed layout never touches it.  The name
/// grammar is the shared one (`common::spline::arrow_flags_warned`), so every
/// spelling in `Arrowsynonyms`/`Arrowmods`/`Arrownames` resolves here —
/// `vee`, `pen`, `icurve`, `invempty`, `ediamond`, `ltee`, `rtee`, …
/// An unknown spelling is C's `agwarningf` + keep-what-matched, on stderr
/// like the `-Tsvg` path's copy.
fn arrow_flags(g: &Graph, eidx: usize) -> (u32, u32) {
    let attr = |name: &str| {
        let v = late_nnstring(g.edge_attr(&[], eidx, name), "");
        if v.is_empty() {
            None
        } else {
            Some(v.to_string())
        }
    };
    let ((sflag, eflag), warn) = crate::common::spline::arrow_flags_warned(
        g.kind == GraphKind::Digraph,
        attr("dir").as_deref(),
        attr("arrowhead").as_deref(),
        attr("arrowtail").as_deref(),
    );
    if let Some(w) = warn.as_deref() {
        // C: `agwarningf("Arrow type \"%s\" unknown - ignoring\n")` from
        // `arrow_match_name` (arrows.c:206), then the slots that matched are
        // used; the text already carries C's exact bytes
        crate::common::warn_stderr(w);
    }
    (sflag, eflag)
}

/// `arrow_length` (arrows.c:253-283): the per-slot `Arrowtypes` table walk,
/// shared with the dot router (`common::spline::arrow_length`).
fn arrow_length(flag: u32, penwidth: f64, arrowsize: f64) -> f64 {
    crate::common::spline::arrow_length(penwidth, arrowsize, flag)
}

/// `arrowEndClip` (arrows.c:285-312): pull the head end in by the arrow
/// length, recording the tip on the spline.
fn arrow_end_clip(
    ps: &mut [Pt],
    mut endp: usize,
    startp: usize,
    elen: f64,
    bez: &mut Bez,
) -> usize {
    bez.eflag = true;
    bez.ep = ps[endp + 3];
    if endp > startp && ps[endp].dist(ps[endp + 3]) < elen {
        endp -= 3;
    }
    let mut sp = [Pt::default(); 4];
    sp[3] = ps[endp];
    sp[2] = ps[endp + 1];
    sp[1] = ps[endp + 2];
    sp[0] = bez.ep; // ensure endpoint starts inside
    if elen > 0.0 {
        let tip = sp[0];
        let mut inside = |p: Pt| p.dist(tip) <= elen;
        bezier_clip(&mut sp, true, &mut inside);
    }
    ps[endp] = sp[3];
    ps[endp + 1] = sp[2];
    ps[endp + 2] = sp[1];
    ps[endp + 3] = sp[0];
    endp
}

/// `arrowStartClip` (arrows.c:314-341).
fn arrow_start_clip(
    ps: &mut [Pt],
    mut startp: usize,
    endp: usize,
    slen: f64,
    bez: &mut Bez,
) -> usize {
    bez.sflag = true;
    bez.sp = ps[startp];
    if endp > startp && ps[startp].dist(ps[startp + 3]) < slen {
        startp += 3;
    }
    let mut sp = [Pt::default(); 4];
    sp[0] = ps[startp + 3];
    sp[1] = ps[startp + 2];
    sp[2] = ps[startp + 1];
    sp[3] = bez.sp; // ensure endpoint starts inside
    if slen > 0.0 {
        let tip = sp[3];
        let mut inside = |p: Pt| p.dist(tip) <= slen;
        bezier_clip(&mut sp, false, &mut inside);
    }
    ps[startp + 3] = sp[0];
    ps[startp + 2] = sp[1];
    ps[startp + 1] = sp[2];
    ps[startp] = sp[3];
    startp
}

/// `ptToLine2` (geom.c:171-181).
fn pt_to_line2(a: Pt, b: Pt, p: Pt) -> f64 {
    const SMALL: f64 = 0.0000000001;
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let mut a2 = (p.y - a.y) * dx - (p.x - a.x) * dy;
    a2 *= a2;
    if a2 < SMALL {
        return 0.0;
    }
    a2 / (dx * dx + dy * dy)
}

/// `check_control_points` (emit.c:743-751).
fn check_control_points(cp: &[Pt; 4]) -> bool {
    let dis1 = pt_to_line2(cp[0], cp[3], cp[1]);
    let dis2 = pt_to_line2(cp[0], cp[3], cp[2]);
    dis1 < HW * HW && dis2 < HW * HW
}

/// `update_bb_bz` (emit.c:754-792).
fn update_bb_bz(bb: &mut (Pt, Pt), cp: &[Pt; 4]) {
    let outside = cp
        .iter()
        .any(|p| p.x > bb.1.x || p.x < bb.0.x || p.y > bb.1.y || p.y < bb.0.y);
    if !outside {
        return;
    }
    if check_control_points(cp) {
        for p in cp {
            if p.x > bb.1.x {
                bb.1.x = p.x;
            } else if p.x < bb.0.x {
                bb.0.x = p.x;
            }
            if p.y > bb.1.y {
                bb.1.y = p.y;
            } else if p.y < bb.0.y {
                bb.0.y = p.y;
            }
        }
    } else {
        let mut left = [Pt::default(); 4];
        let mut right = [Pt::default(); 4];
        bezier(cp, 0.5, Some(&mut left), Some(&mut right));
        update_bb_bz(bb, &left);
        update_bb_bz(bb, &right);
    }
}

/// `addLabelBB` (utils.c:569-600).
fn add_label_bb(bb: &mut (Pt, Pt), pos: Pt, dimen: Pt) {
    let min = pos.x - dimen.x / 2.0;
    let max = pos.x + dimen.x / 2.0;
    if min < bb.0.x {
        bb.0.x = min;
    }
    if max > bb.1.x {
        bb.1.x = max;
    }
    let min = pos.y - dimen.y / 2.0;
    let max = pos.y + dimen.y / 2.0;
    if min < bb.0.y {
        bb.0.y = min;
    }
    if max > bb.1.y {
        bb.1.y = max;
    }
}

/// `updateBB` (utils.c:619-627).
fn update_bb(bb: &mut (Pt, Pt), lp: &Label) {
    add_label_bb(bb, lp.pos, lp.dimen);
}

/// `clip_and_install` (splines.c:234-318): clip the raw spline to the tail
/// and head shapes, trim the arrows, attach the result and grow the bbox.
fn clip_and_install(
    g: &Graph,
    nodes: &[NodeGeom],
    edges: &mut [EdgeGeom],
    eidx: usize,
    ps: &mut [Pt],
    bb: &mut (Pt, Pt),
) -> io::Result<()> {
    let e = &edges[eidx];
    let pn = ps.len();
    let (tail, head) = (e.tail, e.head);
    let clip_tail = e.tail_port.clip;
    let clip_head = e.head_port.clip;
    // `new_spline`
    let mut bez = Bez {
        list: vec![Pt::default(); pn],
        sflag: false,
        eflag: false,
        sp: Pt::default(),
        ep: Pt::default(),
    };
    // `clip_and_install`'s swap guard never fires under neato (ranks equal)
    let mut start = 0usize;
    // spline may be interior to node
    if clip_tail {
        let tn = &nodes[tail];
        let mut ctx = InsideCtx::default();
        let mut inside = |c: &mut InsideCtx, p: Pt| node_inside(c, tn, p);
        while start + 4 < pn {
            let p2 = ps[start + 3].sub(nodes[tail].coord);
            if !inside(&mut ctx, p2) {
                break;
            }
            start += 3;
        }
        let mut seg: [Pt; 4] = ps[start..start + 4].try_into().unwrap();
        shape_clip0(&mut ctx, &mut inside, tn, &mut seg, true);
        ps[start..start + 4].copy_from_slice(&seg);
    }
    if clip_head {
        let hn = &nodes[head];
        let mut ctx = InsideCtx::default();
        let mut inside = |c: &mut InsideCtx, p: Pt| node_inside(c, hn, p);
        let mut end = pn - 4;
        while end > 0 {
            let p2 = ps[end].sub(nodes[head].coord);
            if !inside(&mut ctx, p2) {
                break;
            }
            end -= 3;
        }
        let mut seg: [Pt; 4] = ps[end..end + 4].try_into().unwrap();
        shape_clip0(&mut ctx, &mut inside, hn, &mut seg, false);
        ps[end..end + 4].copy_from_slice(&seg);
    }
    // the degenerate-segment skips (splines.c:291-298)
    while start + 4 < pn && ps[start].dist(ps[start + 3]) < MILLIPOINT {
        start += 3;
    }
    let mut end = pn.saturating_sub(4);
    while end > 0 && ps[end].dist(ps[end + 3]) < MILLIPOINT {
        end -= 3;
    }
    // `arrow_clip` (splines.c:97-135): swapEnds and splineMerge are false in
    // the neato path; the flags resolve here, at clip time
    let (sflag, eflag) = arrow_flags(g, eidx);
    if sflag != 0 {
        let slen = arrow_length(sflag, e.penwidth, e.arrowsize);
        start = arrow_start_clip(ps, start, end, slen, &mut bez);
    }
    if eflag != 0 {
        let elen = arrow_length(eflag, e.penwidth, e.arrowsize);
        end = arrow_end_clip(ps, end, start, elen, &mut bez);
    }
    // copy ps[start..end+4], growing the bbox per segment (splines.c:300-315)
    let mut list = Vec::with_capacity(end - start + 4);
    let mut i = start;
    while i < end + 4 {
        let cp0 = ps[i];
        list.push(cp0);
        i += 1;
        if i >= end + 4 {
            break;
        }
        let cp1 = ps[i];
        list.push(cp1);
        i += 1;
        if i >= end + 4 {
            break;
        }
        let cp2 = ps[i];
        list.push(cp2);
        i += 1;
        // C's loop stores cp[3] only on the *next* iteration
        let cp3 = ps[i];
        update_bb_bz(bb, &[cp0, cp1, cp2, cp3]);
    }
    let e = &mut edges[eidx];
    bez.list = list;
    e.spl = Some(vec![bez]);
    Ok(())
}

// ------------------------------------------------------------ edge routing

/// `GD_nodesep` (input.c:658-659): `POINTS(late_double(nodesep, 0.25, 0.02))`.
fn nodesep(g: &Graph) -> f64 {
    inch2ps(late_double(
        g.attr(&[], AttrCat::Graph, "nodesep"),
        DEFAULT_NODESEP,
        MIN_NODESEP,
    ))
}

/// `makeStraightEdges` (routespl.c:975-1054) for `EDGETYPE_LINE`: one
/// equivalence class of straight-line edges with the perpendicular offsets.
fn make_straight_edges(
    g: &Graph,
    nodes: &[NodeGeom],
    edges: &mut [EdgeGeom],
    class: &[usize],
    bb: &mut (Pt, Pt),
) -> io::Result<()> {
    let leader = class[0];
    let e_cnt = class.len();
    let head = edges[leader].head;
    let tail = edges[leader].tail;
    let head_coord = nodes[head].coord;
    let tail_port_p = edges[leader].tail_port.p;
    let head_port_p = edges[leader].head_port.p;
    let mut dumb = [
        nodes[tail].coord.add(tail_port_p),
        nodes[tail].coord.add(tail_port_p),
        head_coord.add(head_port_p),
        head_coord.add(head_port_p),
    ];
    if e_cnt == 1 {
        let mut ps = dumb.to_vec();
        clip_and_install(g, nodes, edges, leader, &mut ps, bb)?;
        make_port_labels(g, &mut edges[leader], bb);
        return Ok(());
    }
    // the parallel-offset branch (routespl.c:1005-1024); `xstep` is C's
    // `int xstep = GD_nodesep(...)`, `dx` is integer arithmetic
    let perp = Pt::new(dumb[0].y - dumb[3].y, dumb[3].x - dumb[0].x);
    let l_perp = perp.x.hypot(perp.y);
    let xstep = nodesep(g) as i64;
    let del = if dist2(dumb[0], dumb[3]) < MILLIPOINT * MILLIPOINT {
        // routespl.c:1007-1013: the degenerate case
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
        Pt::default()
    } else {
        let dx = (xstep * (e_cnt as i64 - 1) / 2) as f64;
        let xf = xstep as f64;
        dumb[1].x = dumb[0].x + dx * perp.x / l_perp;
        dumb[1].y = dumb[0].y + dx * perp.y / l_perp;
        dumb[2].x = dumb[3].x + dx * perp.x / l_perp;
        dumb[2].y = dumb[3].y + dx * perp.y / l_perp;
        Pt::new(-(xf * perp.x / l_perp), -(xf * perp.y / l_perp))
    };
    for (i, &eidx) in class.iter().enumerate() {
        if i > 0 {
            dumb[1] = dumb[1].add(del);
            dumb[2] = dumb[2].add(del);
        }
        // `if (aghead(e0) == head) dumber = dumb else reversed` — a follower
        // declared in the opposite direction runs back tail-wards
        let dumber = if edges[eidx].head == head {
            dumb
        } else {
            [dumb[3], dumb[2], dumb[1], dumb[0]]
        };
        let mut ps = dumber.to_vec();
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb)?;
        // `addEdgeLabels(e0)` (routespl.c:1038)
        make_port_labels(g, &mut edges[eidx], bb);
    }
    Ok(())
}

/// `selfRight` (splines.c:994-1063) for portless self arcs.
fn self_right(
    g: &Graph,
    nodes: &[NodeGeom],
    edges: &mut [EdgeGeom],
    class: &[usize],
    tp: Pt,
    hp: Pt,
    bb: &mut (Pt, Pt),
) -> io::Result<()> {
    let leader = class[0];
    let n = edges[leader].tail;
    let np = nodes[n].coord;
    let cnt = class.len();
    let stepy = (nodesep(g) / 2.0 / cnt as f64).max(2.0);
    let stepx = nodesep(g);
    let mut sgn = if tp.y >= hp.y { 1.0 } else { -1.0 };
    // C's `case 32: case 65:` adjustment (splines.c:1005-1010): the
    // top-right/bottom-right corner pairs — exact box corners share the other
    // port's y (`tailport=ne, headport=n`; `tailport=s, headport=se`) — and
    // the arc then runs the other way.
    let pair = convert_sides_to_points(edges[leader].tail_port.side, edges[leader].head_port.side);
    if (pair == 32 || pair == 65) && tp.y == hp.y {
        sgn = -sgn;
    }
    let mut dx = nodes[n].rw;
    let mut tx = dx.min(3.0 * (np.x + dx - tp.x));
    let mut hx = dx.min(3.0 * (np.x + dx - hp.x));
    let mut dy = 0.0f64;
    for &eidx in class {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            Pt::new(tp.x + tx / 3.0, tp.y + dy),
            Pt::new(np.x + dx, tp.y + dy),
            Pt::new(np.x + dx, (tp.y + hp.y) / 2.0),
            Pt::new(np.x + dx, hp.y - dy),
            Pt::new(hp.x + hx / 3.0, hp.y - dy),
            hp,
        ];
        // selfRight's label placement runs *before* clip_and_install
        {
            let lp = edges[eidx].label.as_mut();
            if let Some(lp) = lp {
                let width = lp.dimen.x;
                lp.pos = Pt::new(np.x + dx + width / 2.0, np.y);
                lp.set = true;
                if width > stepx {
                    dx += width - stepx;
                }
            }
        }
        let mut ps = points.to_vec();
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb)?;
        // `if (ED_label(e)) updateBB(...)` of `makeSelfArcs`
        if let Some(lp) = &edges[eidx].label
            && lp.set
        {
            update_bb(bb, lp);
        }
    }
    Ok(())
}

/// `convert_sides_to_points` (splines.c:772-803).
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

/// `selfLeft` (splines.c:1055-1133).
fn self_left(
    g: &Graph,
    nodes: &[NodeGeom],
    edges: &mut [EdgeGeom],
    class: &[usize],
    tp: Pt,
    hp: Pt,
    bb: &mut (Pt, Pt),
) -> io::Result<()> {
    let leader = class[0];
    let n = edges[leader].tail;
    let np = nodes[n].coord;
    let cnt = class.len();
    let stepy = (nodesep(g) / 2.0 / cnt as f64).max(2.0);
    let stepx = nodesep(g);
    let mut sgn = if tp.y >= hp.y { 1.0 } else { -1.0 };
    let mut dx = nodes[n].lw;
    let mut dy = 0.0f64;
    let pair = convert_sides_to_points(edges[leader].tail_port.side, edges[leader].head_port.side);
    if (pair == 12 || pair == 67) && tp.y == hp.y {
        sgn = -sgn;
    }
    let mut tx = dx.min(3.0 * (tp.x + dx - np.x));
    let mut hx = dx.min(3.0 * (hp.x + dx - np.x));
    for &eidx in class {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            Pt::new(tp.x - tx / 3.0, tp.y + dy),
            Pt::new(np.x - dx, tp.y + dy),
            Pt::new(np.x - dx, (tp.y + hp.y) / 2.0),
            Pt::new(np.x - dx, hp.y - dy),
            Pt::new(hp.x - hx / 3.0, hp.y - dy),
            hp,
        ];
        {
            let lp = edges[eidx].label.as_mut();
            if let Some(lp) = lp {
                let width = lp.dimen.x;
                lp.pos = Pt::new(np.x - dx - width / 2.0, np.y);
                lp.set = true;
                if width > stepx {
                    dx += width - stepx;
                }
            }
        }
        let mut ps = points.to_vec();
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb)?;
        if let Some(lp) = &edges[eidx].label
            && lp.set
        {
            update_bb(bb, lp);
        }
    }
    Ok(())
}

/// `selfTop` (splines.c:877-983).
fn self_top(
    g: &Graph,
    nodes: &[NodeGeom],
    edges: &mut [EdgeGeom],
    class: &[usize],
    tp: Pt,
    hp: Pt,
    bb: &mut (Pt, Pt),
) -> io::Result<()> {
    let leader = class[0];
    let n = edges[leader].tail;
    let np = nodes[n].coord;
    let cnt = class.len();
    let step = (nodesep(g) / 2.0 / cnt as f64).max(2.0);
    let stepy = nodesep(g);
    let sgn = if tp.x >= hp.x { 1.0 } else { -1.0 };
    let mut dy = nodes[n].ht / 2.0;
    let mut dx = 0.0f64;
    let pair = convert_sides_to_points(edges[leader].tail_port.side, edges[leader].head_port.side);
    match pair {
        15 => dx = sgn * (nodes[n].rw - (hp.x - np.x) + step),
        38 => dx = sgn * (nodes[n].lw - (np.x - hp.x) + step),
        41 | 48 => dx = sgn * (nodes[n].rw - (tp.x - np.x) + step),
        14 | 37 | 47 | 51 | 57 | 58 => {
            dx = sgn * ((nodes[n].lw - (np.x - tp.x) + (nodes[n].rw - (hp.x - np.x))) / 3.0)
        }
        73 => dx = sgn * (nodes[n].lw - (np.x - tp.x) + step),
        83 => dx = sgn * (nodes[n].lw - (np.x - tp.x)),
        84 => {
            dx = sgn * ((nodes[n].lw - (np.x - tp.x) + (nodes[n].rw - (hp.x - np.x))) / 2.0 + step)
        }
        74 | 75 | 85 => {
            dx = sgn
                * ((nodes[n].lw - (np.x - tp.x) + (nodes[n].rw - (hp.x - np.x))) / 2.0 + 2.0 * step)
        }
        _ => {}
    }
    let mut ty = dy.min(3.0 * (np.y + dy - tp.y));
    let mut hy = dy.min(3.0 * (np.y + dy - hp.y));
    for &eidx in class {
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * step;
        let points = [
            tp,
            Pt::new(tp.x + dx, tp.y + ty / 3.0),
            Pt::new(tp.x + dx, np.y + dy),
            Pt::new((tp.x + hp.x) / 2.0, np.y + dy),
            Pt::new(hp.x - dx, np.y + dy),
            Pt::new(hp.x - dx, hp.y + hy / 3.0),
            hp,
        ];
        {
            let lp = edges[eidx].label.as_mut();
            if let Some(lp) = lp {
                let height = lp.dimen.y;
                lp.pos = Pt::new(np.x, np.y + dy + height / 2.0);
                lp.set = true;
                if height > stepy {
                    dy += height - stepy;
                }
            }
        }
        let mut ps = points.to_vec();
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb)?;
        if let Some(lp) = &edges[eidx].label
            && lp.set
        {
            update_bb(bb, lp);
        }
    }
    Ok(())
}

/// `selfBottom` (splines.c:807-876).
fn self_bottom(
    g: &Graph,
    nodes: &[NodeGeom],
    edges: &mut [EdgeGeom],
    class: &[usize],
    tp: Pt,
    hp: Pt,
    bb: &mut (Pt, Pt),
) -> io::Result<()> {
    let leader = class[0];
    let n = edges[leader].tail;
    let np = nodes[n].coord;
    let cnt = class.len();
    let step = (nodesep(g) / 2.0 / cnt as f64).max(2.0);
    let stepy = nodesep(g);
    let mut sgn = if tp.x >= hp.x { 1.0 } else { -1.0 };
    let mut dy = nodes[n].ht / 2.0;
    let mut dx = 0.0f64;
    let pair = convert_sides_to_points(edges[leader].tail_port.side, edges[leader].head_port.side);
    if pair == 67 {
        sgn = -sgn;
    }
    let mut ty = dy.min(3.0 * (tp.y + dy - np.y));
    let mut hy = dy.min(3.0 * (hp.y + dy - np.y));
    for &eidx in class {
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * step;
        let points = [
            tp,
            Pt::new(tp.x + dx, tp.y - ty / 3.0),
            Pt::new(tp.x + dx, np.y - dy),
            Pt::new((tp.x + hp.x) / 2.0, np.y - dy),
            Pt::new(hp.x - dx, np.y - dy),
            Pt::new(hp.x - dx, hp.y - hy / 3.0),
            hp,
        ];
        {
            let lp = edges[eidx].label.as_mut();
            if let Some(lp) = lp {
                let height = lp.dimen.y;
                lp.pos = Pt::new(np.x, np.y - dy - height / 2.0);
                lp.set = true;
                if height > stepy {
                    dy += height - stepy;
                }
            }
        }
        let mut ps = points.to_vec();
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb)?;
        if let Some(lp) = &edges[eidx].label
            && lp.set
        {
            update_bb(bb, lp);
        }
    }
    Ok(())
}

/// `makeSelfEdge` (splines.c:1162-1200) — the router dispatch.
fn make_self_edge(
    g: &Graph,
    nodes: &[NodeGeom],
    edges: &mut [EdgeGeom],
    class: &[usize],
    bb: &mut (Pt, Pt),
) -> io::Result<()> {
    let leader = class[0];
    let tail_port = edges[leader].tail_port.clone();
    let head_port = edges[leader].head_port.clone();
    let np = nodes[edges[leader].tail].coord;
    let tp = Pt::new(tail_port.p.x + np.x, tail_port.p.y + np.y);
    let hp = Pt::new(head_port.p.x + np.x, head_port.p.y + np.y);
    if (!tail_port.defined && !head_port.defined)
        || ((tail_port.side & 8) == 0
            && (head_port.side & 8) == 0
            && (tail_port.side != head_port.side || (tail_port.side & (4 | 1)) == 0))
    {
        self_right(g, nodes, edges, class, tp, hp, bb)?;
    } else if (tail_port.side & 8) != 0 || (head_port.side & 8) != 0 {
        if (tail_port.side & 2) != 0 || (head_port.side & 2) != 0 {
            self_top(g, nodes, edges, class, tp, hp, bb)?;
        } else {
            self_left(g, nodes, edges, class, tp, hp, bb)?;
        }
    } else if (tail_port.side & 4) != 0 {
        self_top(g, nodes, edges, class, tp, hp, bb)?;
    } else {
        self_bottom(g, nodes, edges, class, tp, hp, bb)?;
    }
    // `makeSelfArcs` places every member's port label after the arcs and
    // their main labels (neatosplines.c:229/241)
    for &eidx in class {
        make_port_labels(g, &mut edges[eidx], bb);
    }
    Ok(())
}

/// `polylineMidpoint` (splines.c:1229-1258).
fn polyline_midpoint(spl: &[Bez]) -> Pt {
    let mut dist = 0.0;
    for bz in spl {
        for j in (0..bz.list.len()).step_by(3) {
            if j + 3 >= bz.list.len() {
                break;
            }
            dist += bz.list[j].dist(bz.list[j + 3]);
        }
    }
    dist /= 2.0;
    for bz in spl {
        for j in (0..bz.list.len()).step_by(3) {
            if j + 3 >= bz.list.len() {
                break;
            }
            let pf = bz.list[j];
            let qf = bz.list[j + 3];
            let d = pf.dist(qf);
            if d >= dist {
                return Pt::new(
                    (qf.x * dist + pf.x * (d - dist)) / d,
                    (qf.y * dist + pf.y * (d - dist)) / d,
                );
            }
            dist -= d;
        }
    }
    // splines.c:1277 - UNREACHABLE(): the reference prints and aborts
    crate::common::c_unreachable("splines.c", 1277)
}

/// `edgeMidpoint` (splines.c:1270-1300) for `EDGETYPE_LINE`: a degenerate
/// (zero-length) spline short-circuits to its endpoint before
/// `polylineMidpoint` would divide by zero.
fn edge_midpoint(e: &EdgeGeom) -> Pt {
    let spl = e.spl.as_deref().expect("edgeMidpoint: no splines");
    // `endPoints` (splines.c:1210-1225)
    let first = &spl[0];
    let p = if first.sflag { first.sp } else { first.list[0] };
    let last = &spl[spl.len() - 1];
    let q = if last.eflag {
        last.ep
    } else {
        last.list[last.list.len() - 1]
    };
    if dist2(p, q) < MILLIPOINT * MILLIPOINT {
        return p; // APPROXEQPT: degenerate spline
    }
    polyline_midpoint(spl)
}

/// `edgeTailpoint` (postproc.c:243-260): the spline's tail end — the `sp` of
/// a `sflag` bezier, else its first point.  No spline reads the origin.
fn edge_tailpoint(e: &EdgeGeom) -> Pt {
    let Some(spl) = e.spl.as_deref() else {
        return Pt::default();
    };
    let b = &spl[0];
    if b.sflag {
        b.sp
    } else {
        b.list[0]
    }
}

/// `edgeHeadpoint` (postproc.c:262-279): the spline's head end.
fn edge_headpoint(e: &EdgeGeom) -> Pt {
    let Some(spl) = e.spl.as_deref() else {
        return Pt::default();
    };
    let b = &spl[spl.len() - 1];
    if b.eflag {
        b.ep
    } else {
        b.list[b.list.len() - 1]
    }
}

/// `set_label` (neatoinit.c:186-193): `sscanf(lp, "%lf,%lf") == 2` positions
/// the record and marks it placed.
fn set_label(g: &Graph, i: usize, name: &str, l: Option<&mut Label>) {
    let Some(l) = l else {
        return;
    };
    if let Some(v) = g.edge_attr(&[], i, name)
        && let Some((x, y)) = crate::common::strconv::c_scan_lf_pair(v)
    {
        l.pos = Pt::new(x, y);
        l.set = true;
    }
}

/// `PORT_LABEL_ANGLE`/`PORT_LABEL_DISTANCE` (const.h:101-102)
const PORT_LABEL_ANGLE: f64 = -25.0;
const PORT_LABEL_DISTANCE: f64 = 10.0;

/// `place_portlabel` (splines.c:1314-1364): the exterior label `labeldistance`
/// away from the spline's end, at `labelangle` off the end tangent.  Returns
/// false when neither attribute carries a value (C's `streq(agxget, "")`).
fn place_portlabel(g: &Graph, e: &mut EdgeGeom, head_p: bool) -> bool {
    let angle_attr = g.edge_attr(&[], e.index, "labelangle").unwrap_or("");
    let dist_attr = g.edge_attr(&[], e.index, "labeldistance").unwrap_or("");
    if angle_attr.is_empty() && dist_attr.is_empty() {
        return false;
    }
    let Some(spl) = e.spl.as_deref() else {
        return false;
    };
    let (pe, pf);
    if !head_p {
        let b = &spl[0];
        if b.sflag {
            pe = b.sp;
            pf = b.list[0];
        } else {
            pe = b.list[0];
            let c = [b.list[0], b.list[1], b.list[2], b.list[3]];
            pf = bezier(&c, 0.1, None, None);
        }
    } else {
        let b = &spl[spl.len() - 1];
        let n = b.list.len();
        if b.eflag {
            pe = b.ep;
            pf = b.list[n - 1];
        } else {
            pe = b.list[n - 1];
            let c = [b.list[n - 4], b.list[n - 3], b.list[n - 2], b.list[n - 1]];
            pf = bezier(&c, 0.9, None, None);
        }
    }
    // C splines.c:1352-1354 — the angle is measured from the spline anchor
    // `pe`, not from the origin: `atan2(pf.y - pe.y, pf.x - pe.x) + RADIANS(...)`
    let angle = (pf.y - pe.y).atan2(pf.x - pe.x)
        + late_double(
            g.edge_attr(&[], e.index, "labelangle"),
            PORT_LABEL_ANGLE,
            -180.0,
        )
        .to_radians();
    let dist = PORT_LABEL_DISTANCE
        * late_double(g.edge_attr(&[], e.index, "labeldistance"), 1.0, 0.0);
    let l = if head_p {
        e.head_label.as_mut()
    } else {
        e.tail_label.as_mut()
    };
    let Some(l) = l else {
        return false;
    };
    l.pos = Pt::new(pe.x + dist * angle.cos(), pe.y + dist * angle.sin());
    l.set = true;
    true
}

/// `makePortLabels` (splines.c:1203-1218): with `labelangle`/`labeldistance`
/// declared, place each unset port label and grow the graph box through
/// `updateBB` — head first, then tail.
fn make_port_labels(g: &Graph, e: &mut EdgeGeom, bb: &mut (Pt, Pt)) {
    let declared = |n: &str| g.attr_def(&[], AttrCat::Edge, n).is_some();
    if !declared("labelangle") && !declared("labeldistance") {
        return;
    }
    if e.head_label.as_ref().is_some_and(|l| !l.set) && place_portlabel(g, e, true)
        && let Some(l) = &e.head_label
    {
        update_bb(bb, l);
    }
    if e.tail_label.as_ref().is_some_and(|l| !l.set) && place_portlabel(g, e, false)
        && let Some(l) = &e.tail_label
    {
        update_bb(bb, l);
    }
}

// ---------------------------------------------------------- xlabel solver

/// The `xlabel_t` slots of `addXLabels`.
struct XLabel {
    sz: Pt,
    pos: Pt,
    set: bool,
}

/// What a placed label writes back to.
enum XTarget {
    NodeX(usize),
    EdgeLabel(usize),
    EdgeX(usize),
    TailLabel(usize),
    HeadLabel(usize),
}

/// One placement object (`object_t`): a node box, a set label box, or the
/// point anchor of an unset edge label.
struct XObject {
    pos: Pt,
    sz: Pt,
    lbl: Option<usize>,
}

/// `centerPt` (postproc.c:202-212).
fn center_pt(xlp: &XLabel) -> Pt {
    Pt::new(xlp.pos.x + xlp.sz.x / 2.0, xlp.pos.y + xlp.sz.y / 2.0)
}

// ------------------------------------------------------------------- ports

/// The candidate scan — the one implementation lives in `common::xlabel`
/// (relocated from rich/xlabel.rs at T1.5, verified byte-exact on 187/187
/// previously-diverging graphs; W3 lifted the 64-object refusal with the
/// R-tree transcription).
fn hilbert_candidate_order(
    objs: &[XObject],
    xls: &[XLabel],
    bb: (Pt, Pt),
) -> io::Result<crate::common::xlabel::CandidateScan> {
    let items: Vec<(
        crate::common::shape::Pt,
        crate::common::shape::Pt,
        crate::common::shape::Pt,
    )> = objs
        .iter()
        .map(|o| {
            let lsz = o.lbl.map(|l| xls[l].sz).unwrap_or_default();
            ((o.pos.x, o.pos.y), (o.sz.x, o.sz.y), (lsz.x, lsz.y))
        })
        .collect();
    crate::common::xlabel::hilbert_candidate_order(&items, ((bb.0.x, bb.0.y), (bb.1.x, bb.1.y)))
}

// `chkPort` (utils.c:487-505) is shared with the rich renderer through the
// relocated stack: `common::shape::chk_port`.

/// `map_rec_port` (shapes.c:3716-3730).
fn map_rec_port<'a>(f: &'a Field, id: &str) -> Option<&'a Field> {
    if f.id.as_deref() == Some(id) {
        return Some(f);
    }
    for sub in &f.fld {
        if let Some(hit) = map_rec_port(sub, id) {
            return Some(hit);
        }
    }
    None
}

/// `compassPoint` (shapes.c:2717-2746): where the ray from the origin toward
/// (x, y) leaves the node shape.
fn compass_point(inside: &mut dyn FnMut(Pt) -> bool, y: f64, x: f64) -> Pt {
    let mut curve = [Pt::default(), Pt::default(), Pt::new(x, y), Pt::new(x, y)];
    bezier_clip(&mut curve, true, inside);
    curve[0]
}

/// `compassPort` (shapes.c:2674-2875) for rankdir TB. `bp` is the port box
/// (record fields, HTML cells); `inside` is the shape's inside function for
/// non-trivial compass points (`poly_port`'s `ictxt`).  Returns the port and
/// whether the spelling was unrecognized (C's `rv = 1`, which is what makes
/// `poly_port`/`record_port` call `unrecognized()`).
fn compass_port(
    bp: Option<(Pt, Pt)>,
    node_box: (Pt, Pt),
    compass: &str,
    sides: u8,
    mut inside: Option<&mut dyn FnMut(Pt) -> bool>,
    maxv: f64,
) -> (Port, bool) {
    // C fills `b` from the port box when there is one, else from the node's
    // own measurements (shapes.c:2685-2696)
    let (bll, bur) = bp.unwrap_or(node_box);
    let mut p = match bp {
        Some((ll, ur)) => Pt::new((ll.x + ur.x) / 2.0, (ll.y + ur.y) / 2.0),
        None => Pt::default(),
    };
    let ctr = p;
    let mut theta_set = false;
    // C: `defined` starts at `bp != NULL` and is set true by every
    // *recognized* compass spelling; `_`/`c` and an unrecognized spelling
    // leave it alone (shapes.c:2694/2749/2791/2832/2853/2856)
    let mut defined = bp.is_some();
    let mut side = 0u8;
    let mut clip = true;
    let mut dyna = false;
    let mut unrecognized = false;
    let mut constrain = false;
    if !compass.is_empty() {
        let mut chars = compass.chars();
        let c0 = chars.next().unwrap_or('_');
        let rest: &str = chars.as_str();
        match c0 {
            'e' if rest.is_empty() => {
                defined = true;
                p = match &mut inside {
                    Some(f) => compass_point(f, ctr.y, maxv),
                    None => Pt::new(bur.x, p.y),
                };
                theta_set = true;
                constrain = true;
                clip = false;
                side = sides & RIGHT;
            }
            'w' if rest.is_empty() => {
                defined = true;
                p = match &mut inside {
                    Some(f) => compass_point(f, ctr.y, -maxv),
                    None => Pt::new(bll.x, p.y),
                };
                theta_set = true;
                constrain = true;
                clip = false;
                side = sides & LEFT;
            }
            'n' | 's' => {
                let top = c0 == 'n';
                p.y = if top { bur.y } else { bll.y };
                constrain = true;
                clip = false;
                // C switches on the *first* byte after `n`/`s`
                // (shapes.c:2747-2812): `e`/`w` pick the corner and ignore
                // whatever follows (`nex` aims north-east silently), any
                // other byte is the `rv = 1` default.
                let rest0 = rest.as_bytes().first().copied();
                match rest0 {
                    None | Some(b'e') | Some(b'w') => {
                        defined = true;
                        let dy = if top { maxv } else { -maxv };
                        p = match &mut inside {
                            Some(f) => {
                                let dx = match rest0 {
                                    Some(b'e') => maxv,
                                    Some(b'w') => -maxv,
                                    _ => ctr.x,
                                };
                                compass_point(f, dy, dx)
                            }
                            None => match rest0 {
                                None => Pt::new(ctr.x, p.y),
                                Some(b'e') => Pt::new(bur.x, p.y),
                                _ => Pt::new(bll.x, p.y),
                            },
                        };
                        side = sides
                            & (if top { TOP } else { BOTTOM }
                                | match rest0 {
                                    Some(b'e') => RIGHT,
                                    Some(b'w') => LEFT,
                                    _ => 0,
                                });
                    }
                    Some(_) => {
                        p.y = ctr.y;
                        constrain = false;
                        clip = true;
                        unrecognized = true;
                    }
                }
            }
            '_' => {
                dyna = true;
                side = sides;
            }
            'c' => {}
            _ => unrecognized = true,
        }
        let _ = theta_set;
    }
    let mut port = Port {
        p,
        bp,
        side,
        defined,
        clip,
        dyna,
        name: String::new(),
    };
    if unrecognized {
        // `rv = 1` falls back to the center (shapes.c:2697-2699)
        port.p = match bp {
            Some((ll, ur)) => Pt::new((ll.x + ur.x) / 2.0, (ll.y + ur.y) / 2.0),
            None => Pt::default(),
        };
    }
    let _ = constrain;
    (port, unrecognized)
}

/// `maxv = fmax(b.UR.x, b.UR.y) * 4` of the port box (shapes.c:2721-2723).
fn maxv_of(ll: Pt, ur: Pt) -> f64 {
    let _ = ll; // kept for signature parity with the C box argument
    ur.x.max(ur.y) * 4.0
}

/// `record_port` (shapes.c:3732-3756).  The unknown-field branch re-runs
/// `compassPort` on the whole record box with the **portname** as the compass
/// spelling (shapes.c:3751-3753) — so a bare compass lands on the record
/// box's own compass point, and `rv = 1` there is what fires C's
/// `unrecognized()` (shapes.c:362-365).
fn record_port(field: &Field, portname: &str, compass: Option<&str>) -> (Port, bool) {
    if portname.is_empty() {
        return (Port::default(), false);
    }
    match map_rec_port(field, portname) {
        None => compass_port(
            Some((field.b_ll, field.b_ur)),
            (Pt::default(), Pt::default()),
            portname,
            field.sides,
            None,
            maxv_of(field.b_ll, field.b_ur),
        ),
        Some(subf) => compass_port(
            Some((subf.b_ll, subf.b_ur)),
            (Pt::default(), Pt::default()),
            compass.unwrap_or("_"),
            subf.sides,
            None,
            1.0,
        ),
    }
}

/// The shape port functions (`poly_port`/`record_port`, shapes.c:2880-2925)
/// dispatched like `chkPort`'s `portfn` argument, on `chkPort`'s split
/// attribute (utils.c:487-505).  The bool is C's `rv = 1`, i.e. the caller
/// emits `unrecognized()` (shapes.c:362-365).
fn node_port(n: &NodeGeom, portname: &str, compass: Option<&str>) -> (Port, bool) {
    match n.shape.kind {
        ShapeKind::Record => match n.info.as_ref() {
            Some(ShapeInfo::Record(f)) => record_port(f, portname, compass),
            _ => (Port::default(), false),
        },
        ShapeKind::Poly | ShapeKind::Point => {
            if portname.is_empty() {
                return (Port::default(), false);
            }
            // `poly_port`'s non-HTML branch never reads `chkPort`'s compass
            // part: it re-runs `compassPort` with the portname as the
            // spelling (shapes.c:2909-2917).  IS_BOX shapes
            // (`box`/`rect`/`rectangle` — shapes.c:205-207, 2901-2908) use
            // the exact box corner (ictxtp = NULL); everything else aims with
            // the shape's inside function.
            let node_box = (Pt::new(-n.lw, -n.ht / 2.0), Pt::new(n.lw, n.ht / 2.0)); // ND_lw both sides (shapes.c:2724-2731)
            if matches!(n.shape.name.as_str(), "box" | "rect" | "rectangle") {
                return compass_port(
                    None,
                    node_box,
                    portname,
                    TOP | BOTTOM | LEFT | RIGHT,
                    None,
                    0.0,
                );
            }
            let mut ctx = InsideCtx::default();
            let mut inside = |p: Pt| node_inside(&mut ctx, n, p);
            compass_port(
                None,
                node_box,
                portname,
                TOP | BOTTOM | LEFT | RIGHT,
                Some(&mut inside),
                4.0 * n.lw.max(n.ht / 2.0),
            )
        }
        ShapeKind::Epsf => (Port::default(), false),
    }
}

/// `closestSide` (shapes.c:4259-4318) for rankdir TB.
fn closest_side(n: &NodeGeom, other: &NodeGeom, oldport: &Port) -> Option<&'static str> {
    const SIDE_PORT: [&str; 4] = ["s", "e", "n", "w"];
    let sides = oldport.side;
    if sides == 0 || sides == (TOP | BOTTOM | LEFT | RIGHT) {
        return None; // use center
    }
    let (bll, bur) = oldport.bp?;
    let pt = n.coord;
    let opt = other.coord;
    let mut rv = None;
    let mut mind = 0.0f64;
    for i in 0..4usize {
        // indexed by the side bit position, exactly like C's BOTTOM_IX walk
        if sides & (1 << i) == 0 {
            continue;
        }
        let mut p = match i {
            0 => Pt::new((bll.x + bur.x) / 2.0, bll.y), // BOTTOM
            1 => Pt::new(bur.x, (bll.y + bur.y) / 2.0), // RIGHT
            2 => Pt::new((bll.x + bur.x) / 2.0, bur.y), // TOP
            _ => Pt::new(bll.x, (bll.y + bur.y) / 2.0), // LEFT
        };
        p.x += pt.x;
        p.y += pt.y;
        let d = dist2(p, opt);
        if rv.is_none() || d < mind {
            mind = d;
            rv = Some(SIDE_PORT[i]);
        }
    }
    rv
}

/// `resolvePort` (shapes.c:4322-4331).
fn resolve_port(n: &NodeGeom, other: &NodeGeom, oldport: &Port) -> Port {
    let Some(compass) = closest_side(n, other, oldport) else {
        // C: `resolvePort` re-runs `compassPort` even when `closestSide`
        // returned NULL — with a NULL compass the switch is skipped, so the
        // resolved port is the center with `side = 0`, `defined = (bp !=
        // NULL)`, `clip = true`, `dyna = false` (shapes.c:4326-4331).
        // Cloning the dyna port would keep its full `sides` mask and poison
        // the self-arc router dispatch.
        let (port, _) = compass_port(
            oldport.bp,
            (Pt::new(-n.lw, -n.ht / 2.0), Pt::new(n.lw, n.ht / 2.0)),
            "",
            oldport.side,
            None,
            0.0,
        );
        return port;
    };
    let maxv = oldport
        .bp
        .map(|(ll, ur)| maxv_of(ll, ur))
        .unwrap_or_else(|| 4.0 * n.lw.max(n.ht / 2.0));
    // C: `resolvePort` calls `compassPort` with ictxt = NULL (shapes.c:4329)
    // and discards its `rv` — no `unrecognized()` here.
    let (mut port, _) = compass_port(
        oldport.bp,
        (Pt::new(-n.lw, -n.ht / 2.0), Pt::new(n.lw, n.ht / 2.0)),
        compass,
        oldport.side,
        None,
        maxv,
    );
    port.defined = true;
    port.clip = false;
    port.dyna = false;
    port
}

// ------------------------------------------------------------------ layout

/// The `EDGE_TYPE` selection of `setEdgeType`/`edgeType` (utils.c) reduced to
/// what this port routes: the neato default straight line, or none.
pub(crate) fn edge_type(g: &Graph) -> io::Result<bool> {
    let Some(s) = g.attr(&[], AttrCat::Graph, "splines") else {
        return Ok(true); // the `EDGETYPE_LINE` default of `neato_init_graph`
    };
    if s.is_empty() {
        return Ok(false); // EDGETYPE_NONE: no splines at all
    }
    let line =
        matches!(s.to_ascii_lowercase().as_str(), "line" | "false" | "no") || s.starts_with('0');
    if line {
        return Ok(true);
    }
    if s.eq_ignore_ascii_case("none") {
        return Ok(false);
    }
    let known = s
        .to_ascii_lowercase()
        .starts_with(|c: char| c.is_ascii_digit())
        || matches!(
            s.to_ascii_lowercase().as_str(),
            "true" | "yes" | "spline" | "polyline" | "ortho" | "curved" | "compound"
        );
    if !known {
        // unknown values warn upstream and keep the default
        return Ok(true);
    }
    Err(io::Error::other(
        "splines values other than \"line\" are not ported in this build",
    ))
}

/// `compute_bb` (utils.c:633-702) at `init_nop` time: the node boxes and
/// their set xlabels, every edge's `ED_spl` points and set labels (the nop2
/// user splines are installed before this pass, neatoinit.c:549), the
/// bounding boxes of the clusters that declared a `bb` attribute
/// (utils.c:694-697), and finally a SET root graph label's box
/// (utils.c:698-700 — an `lp`-positioned label is part of the page before
/// `neato_translate` moves it with everything else).
fn compute_bb(
    nodes: &[NodeGeom],
    clusters: &[(Pt, Pt)],
    edges: &[EdgeGeom],
    root_label: Option<(Pt, Pt)>,
) -> (Pt, Pt) {
    if nodes.is_empty() && clusters.is_empty() {
        return (Pt::default(), Pt::default());
    }
    let mut bb = (Pt::new(IN_MAX, IN_MAX), Pt::new(-IN_MAX, -IN_MAX));
    for n in nodes {
        // coord(n) = 72 * ND_pos (utils.c:157-165)
        let ptf = Pt::new(POINTS_PER_INCH * n.pos.x, POINTS_PER_INCH * n.pos.y);
        let s2 = Pt::new((n.lw + n.rw) / 2.0, n.ht / 2.0);
        let b_ll = ptf.sub(s2);
        let b_ur = ptf.add(s2);
        bb.0.x = bb.0.x.min(b_ll.x);
        bb.0.y = bb.0.y.min(b_ll.y);
        bb.1.x = bb.1.x.max(b_ur.x);
        bb.1.y = bb.1.y.max(b_ur.y);
        if let Some(xl) = &n.xlabel
            && xl.set
        {
            add_label_bb(&mut bb, xl.pos, xl.dimen);
        }
    }
    // utils.c:651-673 — the out-edge loop: every routed/reused `ED_spl`
    // point, then the edge's SET labels (a nop2 `lp` repositions them before
    // this pass runs)
    for e in edges {
        let Some(spl) = &e.spl else { continue };
        for bz in spl {
            for p in &bz.list {
                bb.0.x = bb.0.x.min(p.x);
                bb.0.y = bb.0.y.min(p.y);
                bb.1.x = bb.1.x.max(p.x);
                bb.1.y = bb.1.y.max(p.y);
            }
        }
        // utils.c:672-679 — the label, then head, tail and xlabel, each only
        // when SET (a nop2 `lp`/`head_lp`/… repositions them before this pass)
        for l in [
            e.label.as_ref(),
            e.head_label.as_ref(),
            e.tail_label.as_ref(),
            e.xlabel.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if l.set {
                add_label_bb(&mut bb, l.pos, l.dimen);
            }
        }
    }
    // `for (int i = 1; i <= GD_n_cluster(g); i++) EXPANDBB(&bb, B2BF(...))`
    for (ll, ur) in clusters {
        bb.0.x = bb.0.x.min(ll.x);
        bb.0.y = bb.0.y.min(ll.y);
        bb.1.x = bb.1.x.max(ur.x);
        bb.1.y = bb.1.y.max(ur.y);
    }
    // `if (GD_label(g) && GD_label(g)->set) bb = addLabelBB(bb, GD_label(g), ...)`
    if let Some((pos, dimen)) = root_label {
        bb.0.x = bb.0.x.min(pos.x - dimen.x / 2.0);
        bb.0.y = bb.0.y.min(pos.y - dimen.y / 2.0);
        bb.1.x = bb.1.x.max(pos.x + dimen.x / 2.0);
        bb.1.y = bb.1.y.max(pos.y + dimen.y / 2.0);
    }
    bb
}

/// The registered clusters in `GD_clust` preorder — the `dfs` walk
/// `nop_init_graphs` runs (`is_a_cluster` + `chkBB`, neatoinit.c:448-495),
/// shared with the engine's label-metrics probe.
fn collect_cluster_rows(g: &Graph) -> Vec<(Vec<usize>, (Pt, Pt))> {
    crate::common::cluster::registered(g)
        .into_iter()
        .map(|(p, (ll, ur))| (p, (Pt::new(ll.0, ll.1), Pt::new(ur.0, ur.1))))
        .collect()
}

/// The `GD_clust` tree over a flat preorder path list: slot `i + 1` holds the
/// slots whose NEAREST registered cluster ancestor is entry `i`; slot 0 is
/// the root.  C's emit/attach walk `GD_clust` per graph, and a cluster
/// hoisted out of a non-cluster subgraph is a member of its nearest
/// registered ancestor whatever the model path depth.
pub(crate) fn cluster_tree(paths: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); paths.len() + 1];
    for (i, p) in paths.iter().enumerate() {
        // the DFS preorder puts every ancestor before its descendants, so a
        // single pass suffices; the LONGEST such prefix is the nearest
        // registered ancestor
        let mut pa = 0usize;
        let mut best = 0usize;
        for (j, q) in paths.iter().enumerate().take(i) {
            if p.len() > q.len() && p.starts_with(q) && q.len() > best {
                best = q.len();
                pa = j + 1;
            }
        }
        children[pa].push(i);
    }
    children
}

/// The cluster rows in `addClusterObj`'s POST-order (postproc.c:371-386):
/// a cluster's children come before the cluster's own label.
pub(crate) fn cluster_postorder(paths: &[Vec<usize>]) -> Vec<usize> {
    let children = cluster_tree(paths);
    fn walk(slot: usize, children: &[Vec<usize>], out: &mut Vec<usize>) {
        for &c in &children[slot] {
            walk(c + 1, children, out);
        }
        if slot > 0 {
            out.push(slot - 1);
        }
    }
    let mut out = Vec::new();
    walk(0, &children, &mut out);
    out
}

/// The equivalence classes of `splineEdges` (neatosplines.c:754-774): edges
/// over the same unordered node pair with the same port points share a
/// leader. The C map is a `Dtoset` keyed by the canonical endpoint pair.
fn equivalence_classes(edges: &[EdgeGeom]) -> Vec<Vec<usize>> {
    // (tail, head, port bits) canonicalized the way `equivEdge` does
    type EquivKey = (usize, u64, u64, usize, u64, u64);
    let mut classes: Vec<(EquivKey, Vec<usize>)> = Vec::new();
    // `if (Nop > 1 && ED_spl(e)) { ED_count(e)++; }` (neatosplines.c:754-759):
    // a reused user spline "should have its own equivalence class", so it is
    // kept out of the map entirely — a parallel edge can neither coalesce
    // into it nor it into a parallel edge
    let mut singles: Vec<usize> = Vec::new();
    let mut walk: Vec<usize> = (0..edges.len()).collect();
    walk.sort_by_key(|&i| {
        let e = &edges[i];
        (e.tail, e.head, e.index)
    });
    for &i in &walk {
        let e = &edges[i];
        if e.spl.is_some() {
            singles.push(i);
            continue;
        }
        let tp = [e.tail_port.p.x.to_bits(), e.tail_port.p.y.to_bits()];
        let hp = [e.head_port.p.x.to_bits(), e.head_port.p.y.to_bits()];
        let key = if e.tail < e.head {
            (e.tail, tp[0], tp[1], e.head, hp[0], hp[1])
        } else if e.tail > e.head {
            (e.head, hp[0], hp[1], e.tail, tp[0], tp[1])
        } else if tp[0] < hp[0] || (tp[0] == hp[0] && tp[1] <= hp[1]) {
            (e.tail, tp[0], tp[1], e.tail, hp[0], hp[1])
        } else {
            (e.tail, hp[0], hp[1], e.tail, tp[0], tp[1])
        };
        match classes.iter_mut().find(|(k, _)| *k == key) {
            Some((_, members)) => members.push(i),
            None => classes.push((key, vec![i])),
        }
    }
    classes
        .into_iter()
        .map(|(_, members)| members)
        .chain(singles.into_iter().map(|i| vec![i]))
        .collect()
}

/// The `splineEdges` → `spline_edges_` walk for `EDGETYPE_LINE`
/// (neatosplines.c:586-715, 730-787).
fn spline_edges(
    g: &Graph,
    nodes: &[NodeGeom],
    edges: &mut [EdgeGeom],
    bb: &mut (Pt, Pt),
    port_labels: bool,
) -> io::Result<()> {
    let classes = equivalence_classes(edges);
    // `ED_count`: 1 (+1 per member) for the leader of a class, 0 for
    // followers (neatosplines.c:113-130)
    let mut count = vec![0usize; edges.len()];
    let mut to_virt = vec![None::<usize>; edges.len()];
    for class in &classes {
        let leader = class[0];
        count[leader] = class.len();
        // the chain order is leader → last follower → … → first follower
        let mut prev = leader;
        for &f in class[1..].iter().rev() {
            to_virt[prev] = Some(f);
            prev = f;
        }
    }
    let chain_of = |leader: usize| -> Vec<usize> {
        let mut chain = vec![leader];
        let mut cur = to_virt[leader];
        while let Some(next) = cur {
            chain.push(next);
            cur = to_virt[next];
        }
        chain
    };
    // the drawing pass (neatosplines.c:649-703), in (tail, head, seq) order
    let mut walk: Vec<usize> = (0..edges.len()).collect();
    walk.sort_by_key(|&i| {
        let e = &edges[i];
        (e.tail, e.head, e.index)
    });
    // `useEdges = Nop > 1` (neatosplines.c:592): a parsed nop2 `pos` keeps
    // its spline — `build` installed it before `compute_bb`, exactly where
    // C's `user_spline` runs, so this walk only routes the rest.
    // `if (useEdges && ED_spl(e)) { addEdgeLabels(e); continue; }`
    // (neatosplines.c:655-658): `addEdgeLabels` is `makePortLabels`, the
    // head/tail label placement (splines.c:1305-1307) — no spline geometry.
    for &i in &walk {
        if edges[i].spl.is_some() {
            // `addEdgeLabels(e)` (neatosplines.c:655-657): only when the
            // pass runs at all — with `posEdges == AllEdges` C never calls
            // `spline_edges0`, so those labels stay for `addXLabels`
            if port_labels {
                make_port_labels(g, &mut edges[i], bb);
            }
            continue;
        }
        if count[i] == 0 {
            continue; // only do representative (neatosplines.c:654)
        }
        if edges[i].tail == edges[i].head {
            let class = chain_of(i);
            make_self_edge(g, nodes, edges, &class, bb)?;
        } else {
            let class = chain_of(i);
            make_straight_edges(g, nodes, edges, &class, bb)?;
        }
    }
    Ok(())
}

/// `addXLabels` (postproc.c:404-596): position every unset node xlabel, edge
/// label, port label and edge xlabel via the solver and grow the bbox — the
/// label/xlabel on the edge's midpoint, the port labels on their own spline
/// ends (`edgeTailpoint`/`edgeHeadpoint`, postproc.c:513/528).
fn add_xlabels(model: &mut Model, g: &Graph, et_present: bool) -> io::Result<()> {
    let any_node_xlabel = model.nodes.iter().any(|n| n.xlabel.is_some());
    let any_edge_label = model
        .edges
        .iter()
        .any(|e| e.label.is_some() || e.xlabel.is_some() || e.head_label.is_some() || e.tail_label.is_some());
    if !any_node_xlabel && !any_edge_label {
        return Ok(());
    }
    // `HAVE_EDGE` (postproc.c:399)
    let have_edge = |e: &EdgeGeom| et_present && e.spl.is_some();
    // the out-edge walk order of `agfstout`/`agnxtout`: (head seq, edge seq)
    let mut walk: Vec<usize> = (0..model.edges.len()).collect();
    walk.sort_by_key(|&i| {
        let e = &model.edges[i];
        (e.tail, e.head, e.index)
    });
    let mut out_edges_of: Vec<Vec<usize>> = vec![Vec::new(); model.nodes.len()];
    for &i in &walk {
        out_edges_of[model.edges[i].tail].push(i);
    }

    // the object array of `addXLabels`, filled in C's order
    // (postproc.c:444-556): per node — the node box, its own xlabel, then its
    // out-edges' labels in the walk order, each consuming one object slot
    let mut objs: Vec<XObject> = Vec::new();
    let mut xls: Vec<XLabel> = Vec::new();
    let mut targets: Vec<XTarget> = Vec::new();
    // the `bb` accumulator of addNodeObj/addLabelObj/adjustBB
    // (postproc.c:292-361) — the placement parameters' bounding box
    let mut obj_bb = (Pt::new(f64::MAX, f64::MAX), Pt::new(-f64::MAX, -f64::MAX));
    let adjust = |bb: &mut (Pt, Pt), pos: Pt, sz: Pt| {
        bb.0.x = bb.0.x.min(pos.x);
        bb.0.y = bb.0.y.min(pos.y);
        bb.1.x = bb.1.x.max(pos.x + sz.x);
        bb.1.y = bb.1.y.max(pos.y + sz.y);
    };
    for n in model.nodes.iter() {
        // `addNodeObj` (postproc.c:345-361)
        let sz = Pt::new(inch2ps(n.width), inch2ps(n.height));
        let pos = Pt::new(n.coord.x - sz.x / 2.0, n.coord.y - sz.y / 2.0);
        adjust(&mut obj_bb, pos, sz);
        objs.push(XObject { pos, sz, lbl: None });
        let obji = objs.len() - 1;
        if let Some(xl) = &n.xlabel {
            if xl.set {
                // `addLabelObj` in its own slot
                let p = Pt::new(xl.pos.x - xl.dimen.x / 2.0, xl.pos.y - xl.dimen.y / 2.0);
                adjust(&mut obj_bb, p, xl.dimen);
                objs.push(XObject {
                    pos: p,
                    sz: xl.dimen,
                    lbl: None,
                });
            } else {
                // `addXLabel` attached to the node's own object
                let xi = xls.len();
                xls.push(XLabel {
                    sz: xl.dimen,
                    pos: xl.pos,
                    set: false,
                });
                targets.push(XTarget::NodeX(n.id));
                objs[obji].lbl = Some(xi);
            }
        }
        for &ei in &out_edges_of[n.id] {
            // postproc.c:477-546: `ED_label`, `ED_tail_label`,
            // `ED_head_label`, then `ED_xlabel` — the port labels anchor on
            // their own spline end (postproc.c:513/528)
            let e = &model.edges[ei];
            for (lbl, which) in [
                (e.label.as_ref(), 1u8),
                (e.tail_label.as_ref(), 3u8),
                (e.head_label.as_ref(), 4u8),
                (e.xlabel.as_ref(), 2u8),
            ] {
                let Some(l) = lbl else { continue };
                if l.set {
                    let p = Pt::new(l.pos.x - l.dimen.x / 2.0, l.pos.y - l.dimen.y / 2.0);
                    adjust(&mut obj_bb, p, l.dimen);
                    objs.push(XObject {
                        pos: p,
                        sz: l.dimen,
                        lbl: None,
                    });
                } else if have_edge(e) {
                    // `addXLabel` with initObj = 1: a point object at the
                    // label's anchor — `edgeMidpoint` for the label and the
                    // xlabel, the spline ends for the port labels
                    let pos = match which {
                        3 => edge_tailpoint(e),
                        4 => edge_headpoint(e),
                        _ => edge_midpoint(e),
                    };
                    objs.push(XObject {
                        pos,
                        sz: Pt::default(),
                        lbl: None,
                    });
                    let xi = xls.len();
                    xls.push(XLabel {
                        sz: l.dimen,
                        pos: l.pos,
                        set: false,
                    });
                    targets.push(match which {
                        1 => XTarget::EdgeLabel(ei),
                        3 => XTarget::TailLabel(ei),
                        4 => XTarget::HeadLabel(ei),
                        _ => XTarget::EdgeX(ei),
                    });
                    let oi = objs.len() - 1;
                    objs[oi].lbl = Some(xi);
                }
            }
        }
    }
    if xls.is_empty() {
        return Ok(()); // `if (n_lbls == 0) return` (postproc.c:474)
    }
    // `xlinitialize`: the R-tree scan order over the finished object array
    let candidate_order = hilbert_candidate_order(&objs, &xls, obj_bb)?;
    // `addClusterObj` (postproc.c:371-386): every SET cluster label is an
    // obstacle, added POST-order (a nested cluster's label before its
    // parent's) and only when something is actually being placed — C's
    // `n_lbls == 0` early return precedes the cluster walk.
    let paths: Vec<Vec<usize>> = model.clusters.iter().map(|(p, _)| p.clone()).collect();
    for i in cluster_postorder(&paths) {
        let Some((l, _)) = model.cluster_labels[i].as_ref().filter(|(l, _)| l.set) else {
            continue;
        };
        let p = Pt::new(l.pos.x - l.dimen.x / 2.0, l.pos.y - l.dimen.y / 2.0);
        adjust(&mut obj_bb, p, l.dimen);
        objs.push(XObject {
            pos: p,
            sz: l.dimen,
            lbl: None,
        });
    }
    let force = mapbool(late_nnstring(
        g.attr(&[], AttrCat::Graph, "forcelabels"),
        "true",
    ));
    // RULEBOOK §10.3: the solver is the one shared copy (`common::xlabel`,
    // the module rich/xlabel.rs owned since the M0 verification); this
    // renderer's `XObject`/`XLabel` records convert losslessly at the
    // boundary and take the placed `pos`/`set` back.  `place_labels` mutates
    // only those two label fields — the objects are read-only to it.
    let mut solver_objs: Vec<crate::common::xlabel::Obj> = objs
        .iter()
        .map(|o| crate::common::xlabel::Obj {
            pos: (o.pos.x, o.pos.y),
            sz: (o.sz.x, o.sz.y),
            lbl: o.lbl,
        })
        .collect();
    let mut solver_lbls: Vec<crate::common::xlabel::XLabel> = xls
        .iter()
        .map(|l| crate::common::xlabel::XLabel {
            pos: (l.pos.x, l.pos.y),
            sz: (l.sz.x, l.sz.y),
            set: l.set,
        })
        .collect();
    crate::common::xlabel::place_labels(
        &mut solver_objs,
        &mut solver_lbls,
        &candidate_order,
        force,
    );
    for (dst, src) in xls.iter_mut().zip(solver_lbls.iter()) {
        dst.pos = Pt::new(src.pos.0, src.pos.1);
        dst.set = src.set;
    }
    // the tail loop (postproc.c:569-580): centers go back on the labels
    for (xi, xlp) in xls.iter().enumerate() {
        if !xlp.set {
            continue;
        }
        let pos = center_pt(xlp);
        match targets[xi] {
            XTarget::EdgeLabel(i)
            | XTarget::EdgeX(i)
            | XTarget::TailLabel(i)
            | XTarget::HeadLabel(i) => {
                let l = match targets[xi] {
                    XTarget::EdgeX(_) => model.edges[i].xlabel.as_mut().unwrap(),
                    XTarget::TailLabel(_) => model.edges[i].tail_label.as_mut().unwrap(),
                    XTarget::HeadLabel(_) => model.edges[i].head_label.as_mut().unwrap(),
                    _ => model.edges[i].label.as_mut().unwrap(),
                };
                l.set = true;
                l.pos = pos;
                let mut bb = (model.bb_ll, model.bb_ur);
                update_bb(&mut bb, l);
                model.bb_ll = bb.0;
                model.bb_ur = bb.1;
            }
            XTarget::NodeX(id) => {
                let l = model.nodes[id].xlabel.as_mut().unwrap();
                l.set = true;
                l.pos = pos;
                let mut bb = (model.bb_ll, model.bb_ur);
                update_bb(&mut bb, l);
                model.bb_ll = bb.0;
                model.bb_ur = bb.1;
            }
        }
    }
    Ok(())
}

/// `gv_postprocess(g, 0)` (postproc.c:607-644) without translation:
/// `place_graph_label` (the cluster labels), `addXLabels` (with the set
/// cluster labels as obstacles), then the root graph label's box growth and
/// placement — skipped when `nop_init_graphs`'s `lp` arm already set it.
/// `GD_flip` is 0 and `Rankdir` is TB on the neato family
/// (`neatogen_features = {0}`), so only the non-flip TB arms run.
fn gv_postprocess(
    model: &mut Model,
    g: &Graph,
    et_present: bool,
    glabel: &mut Option<(Label, u8)>,
) -> io::Result<()> {
    // `place_graph_label` (postproc.c:734-759) — the clusters' labels first:
    // an `lp`-positioned one is already set, the rest are centred inside
    // their own box (TOP by default, `labelloc` `b` = BOTTOM, `labeljust`
    // l/r at the side) using the PADDED dimen `do_graph_label` stored.
    // `addXLabels` then sees them as obstacles.
    for i in 0..model.clusters.len() {
        let bb = model.clusters[i].1;
        let Some((label, bits)) = model.cluster_labels[i].as_mut() else {
            continue;
        };
        if label.set {
            continue;
        }
        let d = Pt::new(label.dimen.x + 4.0 * GAP, label.dimen.y + 2.0 * GAP);
        let p = crate::common::postproc::place_cluster_label_pos(
            *bits,
            ((bb.0.x, bb.0.y), (bb.1.x, bb.1.y)),
            (d.x, d.y),
        );
        label.pos = Pt::new(p.0, p.1);
        label.set = true;
    }
    add_xlabels(model, g, et_present)?;
    let Some((label, bits)) = glabel.as_mut() else {
        return Ok(());
    };
    // an `lp`-positioned label is already placed, and `compute_bb` already
    // folded its box in — `postproc.c:619` skips the growth and the placement
    if label.set {
        // `model.glabel` already carries the `translateG`/`scaleBB`-moved
        // position (build seeded it from the same `lp` record)
        debug_assert!(model.glabel.is_some());
        model.glabel_set = true;
        return Ok(());
    }
    // postproc.c:619-621: `dimen = GD_label(g)->dimen; PAD(dimen)`
    let mut dimen = label.dimen;
    dimen.x += 4.0 * GAP;
    dimen.y += 2.0 * GAP;
    let (ll, ur) = crate::common::postproc::grow_bb_for_root_label(
        ((model.bb_ll.x, model.bb_ll.y), (model.bb_ur.x, model.bb_ur.y)),
        (dimen.x, dimen.y),
        *bits,
    );
    model.bb_ll = Pt::new(ll.0, ll.1);
    model.bb_ur = Pt::new(ur.0, ur.1);
    // `place_root_label(g, dimen)` (postproc.c:180-200)
    let (px, py) = crate::common::postproc::place_root_label_pos(
        *bits,
        ((model.bb_ll.x, model.bb_ll.y), (model.bb_ur.x, model.bb_ur.y)),
        (dimen.x, dimen.y),
    );
    let p = Pt::new(px, py);
    label.pos = p;
    label.set = true;
    model.glabel = Some((p, label.dimen));
    Ok(())
}

// ------------------------------------------------------------------- build

/// `common_init_node` (utils.c:427-457) plus `gv_nodesize`: one `NodeGeom`.
fn init_node(g: &Graph, id: NodeId, graph_name: &str, rankdir: u8, latin1: bool) -> io::Result<NodeGeom> {
    let node = g.node(id);
    let width = late_double(g.node_attr(id, "width"), DEFAULT_NODEWIDTH, MIN_NODEWIDTH);
    let height = late_double(
        g.node_attr(id, "height"),
        DEFAULT_NODEHEIGHT,
        MIN_NODEHEIGHT,
    );
    let shape_name = late_nnstring(g.node_attr(id, "shape"), DEFAULT_NODESHAPE).to_string();
    // bind_shape's `shapefile` rewrite (shapes.c:3975-3979)
    let shape_name = crate::common::shape::effective_shape_name(g, id, &shape_name).to_string();
    let shape = bind_shape(&shape_name);
    let fontsize = late_double(g.node_attr(id, "fontsize"), DEFAULT_FONTSIZE, MIN_FONTSIZE);
    let fontname = late_nnstring(g.node_attr(id, "fontname"), DEFAULT_FONTNAME).to_string();
    let fontcolor = late_nnstring(g.node_attr(id, "fontcolor"), DEFAULT_COLOR).to_string();
    // `N_label` is declared upstream with the `\N` default (input.c:731)
    let raw = g.node_attr(id, "label").unwrap_or("\\N");
    let html = node.attrs.is_html("label");
    // the node prelude computes the graph's name then the node's
    // (labels.c:305-309) — same shared-buffer rule
    let alias = crate::common::shape::text::clobber_alias([
        graph_name,
        node.name.as_str(),
        "",
    ]);
    fn pick<'a>(alias: Option<&'a str>, v: &'a str) -> &'a str {
        match alias {
            Some(w) if v.starts_with('%') => w,
            _ => v,
        }
    }
    let obj = ObjRef::Node {
        graph: pick(alias, graph_name).to_string(),
        name: pick(alias, &node.name).to_string(),
    };
    let label = make_label(
        raw,
        html,
        shape.kind == ShapeKind::Record,
        fontsize,
        &fontname,
        &fontcolor,
        &obj,
        latin1,
    );
    // output.c:153-159 prints the raw attribute wrapped in angle brackets for
    // **any** HTML label; make_label keeps `html` set for record shapes too
    // (labels.c:143-149), so the record arm is not exempt.
    let label_html = label.html;
    let mut label = label;
    if label_html {
        // `write_plain` prints `agxget(n, N_label)` — the raw attribute — for
        // an html node label, unaffected by make_label's `<TABLE>` text
        // replacement (htmltable.c:1906-1913 only touches `lp->text`, which
        // plain reads for edges)
        label.text = raw.to_string();
    }
    let mut n = NodeGeom {
        id,
        name: node.name.clone(),
        name_html: node.html,
        pos: Pt::default(),
        coord: Pt::default(),
        width,
        height,
        outline_width: width,
        outline_height: height,
        lw: 0.0,
        rw: 0.0,
        ht: 0.0,
        label,
        label_html,
        xlabel: None,
        shape,
        info: None,
        penwidth: DEFAULT_NODEPENWIDTH,
        style: String::new(),
        pencolor: String::new(),
        fillcolor: String::new(),
    };
    let attrs = NodeAttrs { g, id };
    match n.shape.kind {
        ShapeKind::Poly => poly_init(&mut n, &attrs),
        ShapeKind::Record => record_init(&mut n, &attrs, rankdir, latin1)?,
        ShapeKind::Point => point_init(&mut n, &attrs),
        // epsf_fns.initfn = epsf_init (psusershape.c:100-120): the layout
        // already raised the warnings; this reads the same cache for the
        // node's width/height (a failure keeps the attributes)
        ShapeKind::Epsf => {
            if let Some((_, (w, h))) = crate::common::epsf::quiet(g, id) {
                n.width = w / 72.0;
                n.height = h / 72.0;
            }
        }
    }
    // `gv_nodesize(n, GD_flip=false)` (utils.c:1536-1550)
    let w = inch2ps(n.width);
    n.lw = w / 2.0;
    n.rw = w / 2.0;
    n.ht = inch2ps(n.height);
    // the node xlabel (utils.c:442-448): made after ND_label, so its `\L`
    // reads the node's own label text (labels.c:305-309 vs 442)
    if let Some(xl) = g.node_attr(id, "xlabel").filter(|s| !s.is_empty()) {
        let html = node.attrs.is_html("xlabel");
        let l = make_label_l(
            xl,
            html,
            false,
            fontsize,
            &fontname,
            &fontcolor,
            &obj,
            latin1,
            Some(n.label.text.as_str()),
        );
        n.xlabel = Some(l);
    }
    Ok(n)
}

/// `common_init_edge` (utils.c:505-569): one `EdgeGeom`.
fn init_edge(g: &Graph, i: usize, nodes: &[NodeGeom], graph_name: &str, latin1: bool) -> io::Result<EdgeGeom> {
    let e = &g.subgraph(&[]).edges[i];
    let (tail, head) = (e.tail, e.head);
    let directed = g.kind == GraphKind::Digraph;
    let tail_raw = g.edge_attr(&[], i, "tailport").unwrap_or_default();
    let head_raw = g.edge_attr(&[], i, "headport").unwrap_or_default();
    let (tname, tcompass, _) = crate::common::shape::chk_port(tail_raw);
    let (hname, hcompass, _) = crate::common::shape::chk_port(head_raw);
    // `initFontEdgeAttr` (utils.c:447-453): the label and the `xlabel` share
    // the one font record (`if (!fi.fontname) initFontEdgeAttr`, utils.c:520)
    let fontsize = late_double(
        g.edge_attr(&[], i, "fontsize"),
        DEFAULT_FONTSIZE,
        MIN_FONTSIZE,
    );
    let fontname = late_nnstring(g.edge_attr(&[], i, "fontname"), DEFAULT_FONTNAME).to_string();
    let fontcolor = late_nnstring(g.edge_attr(&[], i, "fontcolor"), DEFAULT_COLOR).to_string();
    // labels.c:311-318 - the substitution prelude holds the root graph's,
    // the tail's and the head's `agnameof` results in pointers, and the
    // anonymous fallback writes them all into ONE static buffer, so every
    // fallback slot reads the LAST fallback name computed (see
    // [`crate::common::shape::text::clobber_alias`])
    let alias = crate::common::shape::text::clobber_alias([
        graph_name,
        nodes[tail].name.as_str(),
        nodes[head].name.as_str(),
    ]);
    fn pick<'a>(alias: Option<&'a str>, v: &'a str) -> &'a str {
        match alias {
            Some(w) if v.starts_with('%') => w,
            _ => v,
        }
    }
    let obj = ObjRef::Edge(Box::new(EdgeObjRef {
        graph: pick(alias, graph_name).to_string(),
        tail: pick(alias, &nodes[tail].name).to_string(),
        head: pick(alias, &nodes[head].name).to_string(),
        // C's `\E` reads the port `name` fields, and `common_init_edge`
        // makes the label *before* `chkPort` fills them (utils.c:519
        // vs 556/564) - the names are still NULL here, so an edge
        // label's `\E` never carries the ports (probed).
        tail_port: String::new(),
        head_port: String::new(),
        directed,
    }));
    let mk = |raw: &str, html: bool| {
        make_label(
            raw, html, false, fontsize, &fontname, &fontcolor, &obj, latin1,
        )
    };
    let label = match g.edge_attr(&[], i, "label") {
        Some(raw) if !raw.is_empty() => Some(mk(raw, e.attrs.is_html("label"))),
        _ => None,
    };
    // the exterior labels read the main label through `\L`
    // (`strdup_and_subst_obj0`'s `l_str`, labels.c:326-329): they are made
    // after `ED_label`, unlike the label itself
    let l_text = label.as_ref().map(|l| l.text.as_str());
    // `ED_xlabel` (utils.c:524-530): made after the label, so its metrics
    // notice follows the label's
    let xlabel = match g.edge_attr(&[], i, "xlabel") {
        Some(raw) if !raw.is_empty() => Some(make_label_l(
            raw,
            e.attrs.is_html("xlabel"),
            false,
            fontsize,
            &fontname,
            &fontcolor,
            &obj,
            latin1,
            l_text,
        )),
        _ => None,
    };
    // `initFontLabelEdgeAttr` (utils.c:464-471): the `labelfont*` triple over
    // the edge's own font record — head and tail labels share it
    let lfontsize = late_double(
        g.edge_attr(&[], i, "labelfontsize"),
        fontsize,
        MIN_FONTSIZE,
    );
    let lfontname = late_nnstring(g.edge_attr(&[], i, "labelfontname"), &fontname).to_string();
    let lfontcolor = late_nnstring(g.edge_attr(&[], i, "labelfontcolor"), &fontcolor).to_string();
    // `ED_head_label`/`ED_tail_label` (utils.c:532-545)
    let mk_l = |raw: &str, html: bool| {
        make_label_l(
            raw,
            html,
            false,
            lfontsize,
            &lfontname,
            &lfontcolor,
            &obj,
            latin1,
            l_text,
        )
    };
    let head_label = match g.edge_attr(&[], i, "headlabel") {
        Some(raw) if !raw.is_empty() => Some(mk_l(raw, e.attrs.is_html("headlabel"))),
        _ => None,
    };
    let tail_label = match g.edge_attr(&[], i, "taillabel") {
        Some(raw) if !raw.is_empty() => Some(mk_l(raw, e.attrs.is_html("taillabel"))),
        _ => None,
    };
    // `ED_tail_port(e) = chkPort(ND_shape(agtail(e))->fns->portfn, …)`
    // (utils.c:556/564).  C's `rv = 1` diagnostics are emitted by
    // `common::shape::warn_unrecognized_ports` during initialization — this
    // renderer runs after the layout, where C would print them too late.
    let (mut tail_port, _) = node_port(&nodes[tail], tname, tcompass);
    tail_port.name = tcompass.unwrap_or(tname).to_string();
    let (mut head_port, _) = node_port(&nodes[head], hname, hcompass);
    head_port.name = hcompass.unwrap_or(hname).to_string();
    Ok(EdgeGeom {
        index: i,
        tail,
        head,
        label,
        xlabel,
        head_label,
        tail_label,
        tail_port,
        head_port,
        spl: None,
        penwidth: late_double(g.edge_attr(&[], i, "penwidth"), 1.0, 0.0),
        arrowsize: late_double(g.edge_attr(&[], i, "arrowsize"), 1.0, 0.0),
        style: String::new(),
        color: String::new(),
    })
}

/// `neato_translate` (neatosplines.c:940-1004) + `translateG`
/// (neatosplines.c:975-987): the drawing's LL to the origin — `ND_pos` by
/// `PS2INCH(ll)` (inches), the splines (`translateE`) and every SET label by
/// `ll` itself, and the graph/cluster boxes by `ll`.
fn neato_translate_model(model: &mut Model) {
    let ll = model.bb_ll;
    let offset = Pt::new(ps2inch(ll.x), ps2inch(ll.y));
    for n in model.nodes.iter_mut() {
        n.pos.x -= offset.x;
        n.pos.y -= offset.y;
    }
    for e in model.edges.iter_mut() {
        if let Some(spl) = e.spl.as_mut() {
            for b in spl.iter_mut() {
                for p in b.list.iter_mut() {
                    p.x -= ll.x;
                    p.y -= ll.y;
                }
                if b.sflag {
                    b.sp = b.sp.sub(ll);
                }
                if b.eflag {
                    b.ep = b.ep.sub(ll);
                }
            }
        }
        // `translateE` (neatosplines.c:954-978): every SET record — the main
        // label, the xlabel and both port labels
        for l in [
            e.label.as_mut(),
            e.xlabel.as_mut(),
            e.head_label.as_mut(),
            e.tail_label.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            if l.set {
                l.pos = l.pos.sub(ll);
            }
        }
    }
    // `translateG` starts at the root graph: a SET root label moves too
    if model.glabel_set
        && let Some((pos, _)) = model.glabel.as_mut()
    {
        *pos = pos.sub(ll);
    }
    // `translateG` (neatosplines.c:975-987) recurses into `GD_clust`, moving
    // every SET cluster label with its box
    for i in 0..model.clusters.len() {
        let bb = &mut model.clusters[i].1;
        bb.0 = bb.0.sub(ll);
        bb.1 = bb.1.sub(ll);
        if let Some((l, _)) = model.cluster_labels[i].as_mut()
            && l.set
        {
            l.pos = l.pos.sub(ll);
        }
    }
    model.bb_ll = model.bb_ll.sub(ll);
    model.bb_ur = model.bb_ur.sub(ll);
}

/// `_neato_set_aspect` (neatosplines.c:1019-1102) for the nop path:
/// `setRatio`'s `R_FILL`/`R_EXPAND`/`R_VALUE` arms (input.c:578-598), the
/// `size` target (getdoubles2ptf, input.c:476-501) and the in-aspect
/// translate.  `GD_flip` is inert on the neato family (the plugin registers
/// `neatogen_features = {0}`), `Nop > 1` skips the `scaleEdge` walk, and the
/// root label is not placed.  The return value is C's `moved`: it decides
/// whether `init_nop` throws away user splines and labels (neatoinit.c:578).
/// `setRatio` (input.c:578-598): the `ratio` attribute's kind.  `streq`
/// makes the four spellings case-sensitive; anything else goes through
/// `atof`, and a non-positive value leaves `ratio_kind` at `R_NONE`.
pub(crate) enum RatioKind {
    /// `R_VALUE` with `GD_drawing->ratio`
    Value(f64),
    /// `R_FILL`
    Fill,
    /// `R_EXPAND`
    Expand,
    /// `R_AUTO` / `R_COMPRESS`: C's `else return translated`
    Inert,
}

pub(crate) fn ratio_kind(g: &Graph) -> Option<RatioKind> {
    match g.attr(&[], AttrCat::Graph, "ratio") {
        None => None,
        Some("auto") | Some("compress") => Some(RatioKind::Inert),
        Some("expand") => Some(RatioKind::Expand),
        Some("fill") => Some(RatioKind::Fill),
        Some(other) => match crate::common::strconv::c_strtod(other) {
            Some((v, _)) if v > 0.0 => Some(RatioKind::Value(v)),
            _ => None,
        },
    }
}

/// `getdoubles2ptf(g, "size")` (input.c:476-501): `sscanf("%lf,%lf%c")`,
/// falling back to one value for both axes, INCHES -> POINTS.
pub(crate) fn size_pt(g: &Graph) -> Option<(f64, f64)> {
    g.attr(&[], AttrCat::Graph, "size").and_then(|p| {
        let (x, used) = crate::common::strconv::c_strtod(p)?;
        if let Some(rest) = p[used..].strip_prefix(',')
            && let Some((y, _)) = crate::common::strconv::c_strtod(rest)
            && x > 0.0
            && y > 0.0
        {
            return Some((x * POINTS_PER_INCH, y * POINTS_PER_INCH));
        }
        if x > 0.0 {
            Some((x * POINTS_PER_INCH, x * POINTS_PER_INCH))
        } else {
            None
        }
    })
}

fn nop_set_aspect(g: &Graph, model: &mut Model) -> bool {
    let Some(kind) = ratio_kind(g) else {
        return false;
    };
    let mut translated = false;
    // the translate INSIDE the aspect (neatosplines.c:1030-1033) — unlike
    // the caller's, it does not consult `notranslate`
    if model.bb_ll.x != 0.0 || model.bb_ll.y != 0.0 {
        translated = true;
        neato_translate_model(model);
    }
    let size = size_pt(g);
    let (xf, yf) = match kind {
        RatioKind::Inert => return translated,
        RatioKind::Fill => {
            let Some((sx, sy)) = size else {
                return translated;
            };
            let xf = sx / model.bb_ur.x;
            let yf = sy / model.bb_ur.y;
            // fill is weird because both X and Y can stretch
            if xf < 1.0 || yf < 1.0 {
                if xf < yf { (1.0, yf / xf) } else { (xf / yf, 1.0) }
            } else {
                (xf, yf)
            }
        }
        RatioKind::Expand => {
            let Some((sx, sy)) = size else {
                return translated;
            };
            let xf = sx / model.bb_ur.x;
            let yf = sy / model.bb_ur.y;
            if xf > 1.0 && yf > 1.0 {
                let scale = xf.min(yf);
                (scale, scale)
            } else {
                return translated;
            }
        }
        RatioKind::Value(desired) => {
            let actual = model.bb_ur.y / model.bb_ur.x;
            if actual < desired {
                (1.0, desired / actual)
            } else {
                (actual / desired, 1.0)
            }
        }
    };
    // `if (Nop > 1)` scaleEdge (neatosplines.c:857-905).  Its spline arm
    // is unobservable: any edge that has an `ED_spl` here came from
    // `user_spline`, which makes `posEdges != NoEdges`, so `init_nop`'s
    // `freeEdgeInfo` (neatoinit.c:578-582) throws the spline away right
    // after this.  The `ED_label` arm is observable: C frees the label
    // without clearing `ED_label(e)`, so the (scaled) position and `set`
    // survive in the dangling block and `attach_attrs` still prints it.
    if g.layout.nop_level > 1 {
        for e in model.edges.iter_mut() {
            if e.spl.is_none() {
                continue;
            }
            // `scaleEdge` (neatosplines.c:857-905): the main label scales
            // about the origin, the port labels ride their endpoint's
            // displacement (`delh`/`delt`) — the xlabel is not touched
            let delh = Pt::new(
                POINTS_PER_INCH * model.nodes[e.head].pos.x * (xf - 1.0),
                POINTS_PER_INCH * model.nodes[e.head].pos.y * (yf - 1.0),
            );
            let delt = Pt::new(
                POINTS_PER_INCH * model.nodes[e.tail].pos.x * (xf - 1.0),
                POINTS_PER_INCH * model.nodes[e.tail].pos.y * (yf - 1.0),
            );
            if let Some(l) = e.label.as_mut()
                && l.set
            {
                l.pos.x *= xf;
                l.pos.y *= yf;
            }
            if let Some(l) = e.head_label.as_mut()
                && l.set
            {
                l.pos = l.pos.add(delh);
            }
            if let Some(l) = e.tail_label.as_mut()
                && l.set
            {
                l.pos = l.pos.add(delt);
            }
        }
    }
    for n in model.nodes.iter_mut() {
        n.pos.x *= xf;
        n.pos.y *= yf;
    }
    // `scaleBB` (neatosplines.c:913-931) scales GD_bb and every cluster box
    model.bb_ll.x *= xf;
    model.bb_ll.y *= yf;
    model.bb_ur.x *= xf;
    model.bb_ur.y *= yf;
    // `scaleBB` (neatosplines.c:913-931): the root box, a SET root label,
    // then every cluster box and label
    if model.glabel_set
        && let Some((pos, _)) = model.glabel.as_mut()
    {
        pos.x *= xf;
        pos.y *= yf;
    }
    for i in 0..model.clusters.len() {
        let bb = &mut model.clusters[i].1;
        bb.0.x *= xf;
        bb.0.y *= yf;
        bb.1.x *= xf;
        bb.1.y *= yf;
        if let Some((l, _)) = model.cluster_labels[i].as_mut()
            && l.set
        {
            l.pos.x *= xf;
            l.pos.y *= yf;
        }
    }
    true
}
/// adjustNodes (adjust.c:999-1002) for the nop path.  init_nop calls it only
/// when `adjust && Nop == 1 && !haveBackground` (neatoinit.c:539) - so under
/// `-Knop1` with no background image.  normalize and simpleScale run before
/// the mode is consulted (adjust.c:905-907), which is why they apply even for
/// the default `overlap`; the overlap solvers themselves are the shared
/// layout::neato::adjust port (W5).
fn adjust_nop_nodes(g: &Graph, nodes: &mut [NodeGeom], edges: &[EdgeGeom]) -> io::Result<bool> {
    use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
    use crate::layout::neato::poly::NodeShape;

    // the `agnnodes(G) < 2` early return (adjust.c:990, :903) precedes the
    // mode parse, so a one-node graph never even warns
    if g.layout.nop_level != 1 || nodes.len() < 2 {
        return Ok(false);
    }
    let mut rows: Vec<AdjustNode> = Vec::with_capacity(nodes.len());
    let mut positions: Vec<(f64, f64)> = Vec::with_capacity(nodes.len());
    for n in nodes.iter() {
        let attrs = NodeAttrs { g, id: n.id };
        let samplepoints = attrs
            .get("samplepoints")
            .and_then(crate::common::strconv::c_strtol)
            .map(|v| v as i64);
        let round = |regular: bool| NodeShape::Round {
            width_in: n.width,
            height_in: n.height,
            samplepoints,
            regular,
        };
        let shape = match (&n.info, n.shape.kind) {
            (Some(ShapeInfo::Record(f)), _) => NodeShape::Record {
                b: ((f.b_ll.x, f.b_ll.y), (f.b_ur.x, f.b_ur.y)),
            },
            (Some(ShapeInfo::Poly(p)), _) if p.sides >= 3 => NodeShape::Polygon {
                // C reads poly->vertices[0..sides] — ring 0 of the
                // periphery-major table (poly.c:153/:225); the trailing
                // outline ring must not become polygon sides
                vertices: p.vertices[..p.sides].iter().map(|v| (v.x, v.y)).collect(),
                regular: p.regular,
                is_box_name: n.shape.name == "box",
                is_polygon_name: n.shape.name == "polygon",
                samplepoints,
            },
            (Some(ShapeInfo::Poly(p)), _) => round(p.regular),
            (Some(ShapeInfo::Point(p)), _) => round(p.regular),
            // no shape info: the epsf arm carries no polygon either
            (None, _) => round(false),
        };
        rows.push(AdjustNode {
            pos: (n.pos.x, n.pos.y),
            width_in: n.width,
            height_in: n.height,
            shape,
            // ND_clust is never set on a nop node (nop_init_graphs keeps
            // clusters in GD_clust)
            is_cluster: false,
            is_lnode: n.name.starts_with("|edgelabel|"),
        });
        positions.push((n.pos.x, n.pos.y));
    }
    // normalize's reference edge (adjust.c:739-742): the first node in
    // creation order with an out-edge, taking its first out-edge
    let mut first_out_edge = None;
    'outer: for (pos, n) in nodes.iter().enumerate() {
        for e in edges {
            if e.tail == n.id {
                first_out_edge = Some((pos, e.head));
                break 'outer;
            }
        }
    }
    let read = |name: &str| g.attr(&[], AttrCat::Graph, name).map(str::to_string);
    let (normalize, scale, sep, esep, voro_margin) = (
        read("normalize"),
        read("scale"),
        read("sep"),
        read("esep"),
        read("voro_margin"),
    );
    let attr = AdjustAttrs {
        normalize: normalize.as_deref(),
        scale: scale.as_deref(),
        sep: sep.as_deref(),
        esep: esep.as_deref(),
        voro_margin: voro_margin.as_deref(),
        first_out_edge,
        // `agfindedge(g, p->np, nxp->np)` (constraint.c:242) over the row
        // indices (`nodes[pos].id` is the model node); an undirected graph
        // matches either direction
        has_edge: Some(&|a: usize, b: usize| {
            let (na, nb) = (nodes[a].id, nodes[b].id);
            g.find_edge(&[], na, nb, None).is_some()
                || (matches!(g.kind, crate::cgraph::model::GraphKind::Graph)
                    && g.find_edge(&[], nb, na, None).is_some())
        }),
    };
    let overlap = read("overlap");
    let mut diag: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let moved = adjust::adjust_nodes(&rows, &mut positions, overlap.as_deref(), &attr, &mut diag)
        .map_err(|f| match f {
            crate::layout::LayoutFailure::UnimplementedFeature { feature, anchor } => {
                io::Error::other(format!("{feature} is not implemented in this build ({anchor})"))
            }
            other => io::Error::other(format!("{other:?}")),
        })?;
    // C prints through agwarningf/agerrorf at raise time (adjust.c:828, :843)
    for (level, text) in diag {
        match level {
            crate::layout::DiagLevel::Err => crate::common::err_stderr(&text),
            crate::layout::DiagLevel::Warn => crate::common::warn_stderr(&text),
            crate::layout::DiagLevel::Raw => crate::common::raw_stderr(&text),
        }
    }
    // the positions are written back unconditionally: an ortho move leaves
    // C's `ret` at 0 (adjust.c:923-932) but still rewrites ND_pos, and the
    // copy is the identity when nothing moved
    for (n, p) in nodes.iter_mut().zip(positions) {
        n.pos = Pt::new(p.0, p.1);
    }
    Ok(moved)
}
/// The `neato_layout` `Nop` branch plus `gv_postprocess`, up to the state
/// `write_plain` prints.
fn build(g: &Graph) -> io::Result<Model> {
    let graph_name = g.name.clone();
    // the rankdir spelling (input.c:642-656): only its effect on the node
    // sizing and the record orientation is ported
    // make_label's charset switch (labels.c:172-179) resolves ONCE per graph
    let latin1 = crate::common::shape::html::charset_is_latin1(g);
    // `do_graph_label` (input.c:711, :830-874) runs in `init_graph`, before
    // the engine's node/edge init
    let mut glabel = make_graph_label(g, latin1);
    // `nop_init_graphs`'s root arm (neatoinit.c:483-488): with `GD_label(g)`
    // present and the `lp` attribute declared, a two-double value sets the
    // label's position and marks it placed — so `gv_postprocess` neither
    // grows the box for it nor re-places it, and `compute_bb` folds it in.
    if let Some((label, _)) = glabel.as_mut()
        && let Some(lp) = g.attr(&[], AttrCat::Graph, "lp")
        && let Some((x, y)) = crate::common::strconv::c_scan_lf_pair(lp)
    {
        label.pos = Pt::new(x, y);
        label.set = true;
    }
    let rankdir = match late_nnstring(g.attr(&[], AttrCat::Graph, "rankdir"), "TB") {
        "LR" => 1u8,
        "BT" => 2u8,
        "RL" => 3u8,
        _ => 0u8,
    };
    // -- neato_init_graph → neato_init_node_edge (common_init_node/edge) --
    let mut nodes = Vec::new();
    for (id, _) in g.iter_nodes() {
        nodes.push(init_node(g, id, &graph_name, rankdir, latin1)?);
    }
    let mut edges = Vec::new();
    for i in 0..g.subgraph(&[]).edges.len() {
        edges.push(init_edge(g, i, &nodes, &graph_name, latin1)?);
    }
    let mut model = Model {
        nodes,
        edges,
        bb_ll: Pt::default(),
        bb_ur: Pt::default(),
        clusters: Vec::new(),
        cluster_labels: Vec::new(),
        glabel: glabel
            .as_ref()
            .filter(|(l, _)| l.set)
            .map(|(l, _)| (l.pos, l.dimen)),
        glabel_set: glabel.as_ref().is_some_and(|(l, _)| l.set),
        zoom: 1.0,
        node_live: g.node_live(),
    };
    // P23/neatoinit.c:365-418: `nop_init_edges` + `user_spline` leave the
    // parsed splines in `Layout::splines`; `spline_edges_`' `useEdges =
    // Nop > 1` arm (neatosplines.c:592, :656) reuses them below instead of
    // routing.  A value `user_spline` rejects (`pos="junk"`, a point count
    // that is not 3n+1) parses to `None` and the edge is routed as usual.
    // T8 (Part E): a run that *did* place (dot fills `Layout::pos`; nop
    // never writes it) feeds the PLACED rows — ND_coord/ED_spl and the label
    // positions the emit rows carry — into the model here, replacing the P24
    // refusal this arm used to raise (the placed -Tplain page,
    // output.c:127-211).  The label/shape/style half of the model is
    // engine-independent (it re-derives make_label from the attributes, the
    // same calls the engine made), so only the geometry overrides below.
    // the PLACED-engine gate: any placed engine (nop_level == 0 — the nop
    // family's M0 path keeps its own geometry) whose layout ran takes this
    // branch, INCLUDING the node-less graphs whose bb osage still sized
    // (the empty level's DFLT_SZ box, osageinit.c:92).  The pos.any()
    // condition alone would send a placed node-less graph down the nop
    // path with a 0x0 page.
    let placed_engine = g.layout.nop_level == 0 && g.layout.pos.len() == g.iter_nodes().count();
    if placed_engine || g.layout.pos.iter().any(|p| p.is_some()) {
        for (i, n) in model.nodes.iter_mut().enumerate() {
            let (x, y) = g
                .layout
                .pos
                .get(i)
                .copied()
                .flatten()
                .unwrap_or((0.0, 0.0));
            n.coord = Pt { x, y };
            // output.c:161-162 prints `ND_width`/`ND_height` — the
            // attribute+label-fit pair poly_init stored (the model's own
            // poly walk above), NOT the geometry rows: patchwork's treemap
            // cell lives only in ND_lw/rw/ht (allium InitNodeClobberRule)
            // and never reaches this line.
        }
        // the placed label/emit rows (postproc filled them engine-side)
        for (i, e) in model.edges.iter_mut().enumerate() {
            // output.c:180-190 gates the label text+pos on the ED_label
            // RECORD, and the record exists iff the engine row does (dot's
            // attach fills it for every labeled edge; patchwork's init never
            // creates edge labels — write_plain then prints just the trailing
            // style/color, the probed ` solid black` line)
            if g.layout.edge_label_pos.get(i).copied().flatten().is_none() {
                e.label = None;
            }
            if let Some(spl) = g.layout.splines.get(i).and_then(|s| s.as_ref()) {
                e.spl = Some(
                    spl.list
                        .iter()
                        .map(|b| Bez {
                            list: b.list.iter().map(|p| Pt { x: p.0, y: p.1 }).collect(),
                            sflag: b.sflag != 0,
                            eflag: b.eflag != 0,
                            sp: Pt { x: b.sp.0, y: b.sp.1 },
                            ep: Pt { x: b.ep.0, y: b.ep.1 },
                        })
                        .collect(),
                );
            }
            if let Some((x, y)) = g.layout.edge_label_pos.get(i).copied().flatten()
                && let Some(l) = e.label.as_mut()
            {
                l.pos = Pt { x, y };
            }
        }
        model.bb_ur = Pt {
            x: g.layout.bb.1 .0,
            y: g.layout.bb.1 .1,
        };
        model.bb_ll = Pt {
            x: g.layout.bb.0 .0,
            y: g.layout.bb.0 .1,
        };
        apply_job_zoom(g, &mut model);
        return Ok(model);
    }
    let pos_of = |id: NodeId| -> Option<[f64; 2]> { g.layout.pos_attr.get(id).copied().flatten() };
    let failed = g
        .iter_nodes()
        .any(|(id, n)| pos_of(id).is_none() && !n.name.as_bytes().starts_with(b"cluster"));
    if failed {
        // `init_nop` returns -1 before `gv_postprocess`, so the label keeps
        // its zero position (`GD_label` is calloc'd) and the box stays empty;
        // `attach_attrs` still prints `lp`/`lwidth`/`lheight` because it
        // tests the TEXT, not `set` (output.c:239)
        model.glabel = glabel.map(|(l, _)| (Pt::default(), l.dimen));
        return Ok(model);
    }
    // `rankdir` is INERT on the nop path: the neato plugin registers
    // `neatogen_features = {0}` (gvlayout_neato_layout.c:117), so
    // `graph_init` runs with `use_rankdir = false` and `GD_flip` stays 0,
    // and `neato_layout`'s nop branch calls `gv_postprocess(g, 0)` — the
    // `translate_drawing` rotation (postproc.c:680-697) needs
    // `allowTranslation`.  Only the sizing half (input.c:642-656) is
    // observable, and `init_node` already applies it.  Probed: `-Knop1
    // -Tplain -Grankdir=LR` prints the TB geometry.
    let _ = rankdir;
    // `user_pos`'s division: `ND_pos` is the attribute in inches
    for (id, _) in g.iter_nodes() {
        if let Some(p) = pos_of(id) {
            model.nodes[id].pos = Pt::new(p[0] / POINTS_PER_INCH, p[1] / POINTS_PER_INCH);
        }
    }
    // `adjustNodes` (adjust.c:999, neatoinit.c:539): nop1 only, after the
    // edge scan and before `compute_bb`
    let did_adjust = adjust_nop_nodes(g, &mut model.nodes, &model.edges)?;
    // `nop_init_graphs` (neatoinit.c:455-495): the clusters that declared a
    // `bb` attribute register here and fold into the bounding box; each
    // registration runs `do_graph_label(subg)`, then the `lp` arm positions
    // the label before `compute_bb` sees it
    model.clusters = collect_cluster_rows(g);
    model.cluster_labels = model
        .clusters
        .iter()
        .map(|(path, _)| make_cluster_label(g, path, latin1))
        .collect();
    for (i, (path, _)) in model.clusters.iter().enumerate() {
        let Some((label, _)) = model.cluster_labels[i].as_mut() else {
            continue;
        };
        // neatoinit.c:487-493: `sscanf(s, "%lf,%lf", &x, &y) == 2`
        if let Some(lp) = g.subgraph(path).attrs.own.get("lp")
            && let Some((x, y)) = crate::common::strconv::c_scan_lf_pair(lp)
        {
            label.pos = Pt::new(x, y);
            label.set = true;
        }
    }
    let clusters: Vec<(Pt, Pt)> = model.clusters.iter().map(|(_, bb)| *bb).collect();
    // `user_spline`'s tail (neatoinit.c:334-341) + `translateE`'s install
    // order: the reused splines are in `ED_spl` BEFORE `compute_bb`
    // (neatoinit.c:549), so their points grow the page, and `set_label`
    // (`lp`) has already marked the edge labels for the same pass.  The
    // values stay the attribute's own numbers; `neato_translate` shifts
    // them below.
    for (i, e) in model.edges.iter_mut().enumerate() {
        let Some(spl) = g.layout.splines.get(i).and_then(|s| s.as_ref()) else {
            continue;
        };
        e.spl = Some(
            spl.list
                .iter()
                .map(|b| Bez {
                    list: b.list.iter().map(|p| Pt::new(p.0, p.1)).collect(),
                    sflag: b.sflag != 0,
                    eflag: b.eflag != 0,
                    sp: Pt::new(b.sp.0, b.sp.1),
                    ep: Pt::new(b.ep.0, b.ep.1),
                })
                .collect(),
        );
        // `set_label` (neatoinit.c:334-341): the main label, then the
        // xlabel and the two port labels, each from its own attribute
        set_label(g, i, "lp", e.label.as_mut());
        set_label(g, i, "xlp", e.xlabel.as_mut());
        set_label(g, i, "head_lp", e.head_label.as_mut());
        set_label(g, i, "tail_lp", e.tail_label.as_mut());
    }
    // `compute_bb` (utils.c:633) — nodes, node xlabels, the out-edge spline
    // points and SET edge labels, then the cluster boxes
    let root_label = glabel
        .as_ref()
        .filter(|(l, _)| l.set)
        .map(|(l, _)| (l.pos, l.dimen));
    let bb = compute_bb(&model.nodes, &clusters, &model.edges, root_label);
    model.bb_ll = bb.0;
    model.bb_ur = bb.1;
    // P24: a `pos` of `inf`/`nan` parses fine, and C's own output there is
    // degenerate (`-Tplain` prints `inf`/`-nan`, `-Tsvg` `(int)`-cast garbage);
    // this port's geometry passes would not even terminate.  Refuse before
    // any of that runs.
    if !(model.bb_ll.x.is_finite()
        && model.bb_ll.y.is_finite()
        && model.bb_ur.x.is_finite()
        && model.bb_ur.y.is_finite())
    {
        return Err(io::Error::other(
            "the drawing extent is not finite (inf/nan in a pos attribute): C's page arithmetic is undefined there",
        ));
    }
    // `neato_translate` (neatosplines.c:992-1020): bbox LL to the origin
    let translate = !mapbool(late_nnstring(
        g.attr(&[], AttrCat::Graph, "notranslate"),
        "false",
    ));
    if translate && (model.bb_ll.x != 0.0 || model.bb_ll.y != 0.0) {
        neato_translate_model(&mut model);
    }
    // `neato_set_aspect` (neatosplines.c:1111-1127) -> `_neato_set_aspect`
    // (:1019-1102).  Both nop levels reach it: `init_nop(g, 1)` always runs
    // the `adjust` half, and only the spline decision below looks at `Nop`.
    let did_shift = nop_set_aspect(g, &mut model);
    // `if (posEdges != NoEdges && (didShift || didAdjust)) freeEdgeInfo(g)`
    // (neatoinit.c:578-582): a moved drawing throws away every user spline
    // and `spline_edges0` re-routes it.  `freeEdgeInfo` also calls
    // `free_label(ED_label(e))` but never clears `ED_label(e)`, so the
    // dangling struct keeps `set` and its (translated, or scaled by
    // `scaleEdge`) position — `addXLabels` skips it and `attach_attrs`
    // prints it.  The port keeps the label for the same bytes; only the
    // spline is dropped.
    if did_adjust || did_shift {
        for e in model.edges.iter_mut() {
            e.spl = None;
        }
    }
    // `posEdges` (neatoinit.c:365-391, :578-582): `AllEdges` means every root
    // edge carried a user spline, and then `spline_edges0` never runs — so
    // neither does `addEdgeLabels`, and the port labels wait for `addXLabels`
    let pos_edges_all = !model.edges.is_empty() && model.edges.iter().all(|e| e.spl.is_some());
    // `neato_set_aspect` (neatosplines.c:1111-1127)
    for n in model.nodes.iter_mut() {
        n.coord = Pt::new(POINTS_PER_INCH * n.pos.x, POINTS_PER_INCH * n.pos.y);
    }
    // `spline_edges0(g, false)` — `resolvePorts` first (splineEdges)
    let et_present = edge_type(g)?;
    if et_present {
        let ports: Vec<(Port, Port)> = model
            .edges
            .iter()
            .map(|e| (e.tail_port.clone(), e.head_port.clone()))
            .collect();
        for (i, e) in model.edges.iter_mut().enumerate() {
            if e.tail_port.dyna {
                let (tn, hn) = (e.tail, e.head);
                e.tail_port = resolve_port(&model.nodes[tn], &model.nodes[hn], &ports[i].0);
            }
            if e.head_port.dyna {
                let (tn, hn) = (e.tail, e.head);
                e.head_port = resolve_port(&model.nodes[hn], &model.nodes[tn], &ports[i].1);
            }
        }
        let mut bb = (model.bb_ll, model.bb_ur);
        spline_edges(
            g,
            &model.nodes,
            &mut model.edges,
            &mut bb,
            !pos_edges_all,
        )?;
        model.bb_ll = bb.0;
        model.bb_ur = bb.1;
    }
    // `gv_postprocess(g, 0)`
    gv_postprocess(&mut model, g, et_present, &mut glabel)?;

    apply_job_zoom(g, &mut model);
    Ok(model)
}


/// `job->zoom` (init_job_viewport, emit.c:3356-3425; output.c:141): the
/// `size` attribute's fit sets Z — the drawing argument is the final plain
/// bb (the dot core pads nothing; gdb: job->bb == GD_bb for -Tplain) — and
/// the `viewport` attribute's Z then overwrites it (init_job_viewport's
/// sscanf retains/overwrites).  write_plain scales NOTHING: the coordinates
/// print unscaled, only the zoom field reports the fit.  Both plain arms
/// call it on their final box (the placed arm returns early with the
/// engine-translated bb; the failed-layout path has the 0×0 box where `size`
/// becomes the box size and no scale applies — probed: C still prints
/// `graph 1 0 0`).
fn apply_job_zoom(g: &Graph, model: &mut Model) {
    // the C's sz = job->bb.UR − job->bb.LL — the SPAN, not the UR: the
    // root graph label's postproc space drives bb.LL.y negative (crazy's
    // multi-line label −266.4pt) and the size-fit reads the span
    //
    // `job->bb` is the graph box grown by `job->pad` (emit.c:3371-3372), and
    // `pad` is the graph's own attribute when it sets one — the dot core's
    // zero default only hides it on graphs that never mention `pad`.
    let pad = crate::rich::init_job_pad(g);
    let span = (
        model.bb_ur.x - model.bb_ll.x + 2.0 * pad.0,
        model.bb_ur.y - model.bb_ll.y + 2.0 * pad.1,
    );
    if let Some(z) = crate::render::size_zoom(g.attr(&[], AttrCat::Graph, "size"), span) {
        model.zoom = z;
    }
    if let Some((_, zoom, _)) = crate::render::viewport_override(
        g.attr(&[], AttrCat::Graph, "viewport"),
        span,
        model.zoom,
        (0.0, 0.0),
        None,
    ) {
        model.zoom = zoom;
    }
}

// ------------------------------------------------------------- write_plain

/// `write_plain` (output.c:129-213).
fn write_plain(
    model: &Model,
    g: &Graph,
    w: &mut dyn io::Write,
    y_dir: impl Fn(f64) -> f64,
    ext: bool,
) -> io::Result<()> {
    // `graph <zoom> <W> <H>` (output.c:140-144); `job->zoom` is 1 unless a
    // `viewport` override set its third component
    put(w, "graph ")?;
    put(w, &printdouble(model.zoom))?;
    put(w, " ")?;
    put(w, &printdouble(ps2inch(model.bb_ur.x)))?;
    put(w, " ")?;
    put(w, &printdouble(ps2inch(model.bb_ur.y)))?;
    put(w, "\n")?;
    // nodes in creation order (`IS_CLUST_NODE` never applies under nop);
    // `agfstnode` never yields a node neato's `-x` Reduce deleted (stuff.c:216-227)
    for (id, n) in model.nodes.iter().enumerate() {
        if !model.node_live.get(id).copied().unwrap_or(true) {
            continue;
        }
        put(w, "node ")?;
        put(w, &canon_name(&n.name, n.name_html))?;
        put(w, " ")?;
        put(w, &printdouble(ps2inch(n.coord.x)))?;
        put(w, " ")?;
        put(w, &printdouble(ps2inch(y_dir(n.coord.y))))?;
        put(w, " ")?;
        put(w, &printdouble(n.width))?;
        put(w, " ")?;
        put(w, &printdouble(n.height))?;
        put(w, " ")?;
        // output.c:153-159: an HTML label prints the raw attribute as `<…>`
        if n.label_html {
            put(w, "<")?;
            put(w, &n.label.text)?;
            put(w, ">")?;
        } else {
            put(w, &agstrcanon(&n.label.text))?;
        }
        put(w, " ")?;
        put(w, &n.style)?;
        put(w, " ")?;
        put(w, &n.shape.name)?;
        put(w, " ")?;
        put(w, &n.pencolor)?;
        put(w, " ")?;
        put(w, &n.fillcolor)?;
        put(w, "\n")?;
    }
    // edges grouped by tail, each tail's out-edges by (head seq, edge seq)
    let mut walk: Vec<usize> = (0..model.edges.len()).collect();
    walk.sort_by_key(|&i| {
        let e = &model.edges[i];
        (e.tail, e.head, e.index)
    });
    for &i in &walk {
        let e = &model.edges[i];
        if let Some(spl) = &e.spl {
            let spline_points: usize = spl.iter().map(|b| b.list.len()).sum();
            put(w, "edge")?;
            put(w, " ")?;
            put(
                w,
                &canon_name(&model.nodes[e.tail].name, model.nodes[e.tail].name_html),
            )?;
            // `plain-ext` appends the endpoint's port when the attribute is
            // non-empty (output.c:176-181, `writenodeandport` output.c:122-126)
            if ext
                && let Some(port) = g.edge_attr(&[], e.index, "tailport").filter(|p| !p.is_empty())
            {
                put(w, ":")?;
                put(w, &agstrcanon(port))?;
            }
            put(w, " ")?;
            put(
                w,
                &canon_name(&model.nodes[e.head].name, model.nodes[e.head].name_html),
            )?;
            if ext
                && let Some(port) = g.edge_attr(&[], e.index, "headport").filter(|p| !p.is_empty())
            {
                put(w, ":")?;
                put(w, &agstrcanon(port))?;
            }
            put(w, " ")?;
            put(w, &printint(spline_points))?;
            for bz in spl {
                for p in &bz.list {
                    put(w, " ")?;
                    put(w, &printdouble(ps2inch(p.x)))?;
                    put(w, " ")?;
                    put(w, &printdouble(ps2inch(y_dir(p.y))))?;
                }
            }
        }
        if let Some(l) = &e.label {
            put(w, " ")?;
            put(w, &agstrcanon(&l.text))?;
            put(w, " ")?;
            put(w, &printdouble(ps2inch(l.pos.x)))?;
            put(w, " ")?;
            put(w, &printdouble(ps2inch(y_dir(l.pos.y))))?;
        }
        put(w, " ")?;
        put(w, &e.style)?;
        put(w, " ")?;
        put(w, &e.color)?;
        put(w, "\n")?;
    }
    put(w, "stop\n")?;
    Ok(())
}

/// Renders the laid-out graph in the plain format
/// (`gvrender_core_dot.c:465`, `dot_end_graph` → `write_plain`).
pub fn render_plain(
    g: &Graph,
    w: &mut dyn io::Write,
    y_invert: bool,
    ext: bool,
) -> io::Result<()> {
    let mut model = build(g)?;
    // the per-line attribute reads of output.c:164-170 and 207-208
    for n in model.nodes.iter_mut() {
        n.style = late_nnstring(g.node_attr(n.id, "style"), "solid").to_string();
        n.pencolor = late_nnstring(g.node_attr(n.id, "color"), DEFAULT_COLOR).to_string();
        // output.c:167-169: an empty fillcolor falls back to the pen color,
        // whose own fallback is DEFAULT_FILL
        let fill = g.node_attr(n.id, "fillcolor").unwrap_or_default();
        if fill.is_empty() {
            n.fillcolor = late_nnstring(g.node_attr(n.id, "color"), DEFAULT_FILL).to_string();
        } else {
            n.fillcolor = fill.to_string();
        }
    }
    for e in model.edges.iter_mut() {
        e.style = late_nnstring(g.edge_attr(&[], e.index, "style"), "solid").to_string();
        e.color = late_nnstring(g.edge_attr(&[], e.index, "color"), DEFAULT_COLOR).to_string();
    }
    // C `setYInvert` (output.c:88-95): offsets.YF = PS2INCH(GD_bb.UR.y +
    // GD_bb.LL.y), the flip applied INSIDE PS2INCH (output.c:79) — the
    // `graph` header line is NOT flipped
    let y_off = model.bb_ur.y + model.bb_ll.y;
    write_plain(
        &model,
        g,
        w,
        |y: f64| {
            if y_invert {
                y_off - y
            } else {
                y
            }
        },
        ext,
    )
}


// ---------------------------------------------------------------------------
// attach_attrs (output.c:254-418) — the -Tdot render's geometry attach
// ---------------------------------------------------------------------------

/// C `attach_attrs` (output.c:416-418), the FORMAT_DOT hook
/// (`dot_begin_graph`, gvrender_core_dot.c:404): declare the geometry
/// attributes under their `GD_has_labels` gates (`safe_dcl`,
/// utils.c:1065-1070 — an existing declaration keeps its default), then
/// `agxset` every node's/edge's/graph's placed values so the canonical
/// writer prints them (an attached attribute prints because its value
/// differs from the default, RULEBOOK §2's print rule).
///
/// Engine-blind (P23): every value comes off the
/// [`crate::cgraph::model::Layout`] rows.  `-y` (`Y_invert`, input.c:415-416)
/// flips every y through `yDir(y, y_off)` with `y_off = GD_bb.UR.y +
/// GD_bb.LL.y` — `setYInvert` (output.c:88-95) evaluated on the ROOT graph
/// in `write_dot` (output.c:267) and shared by every cluster level.
/// Publish the nop family's geometry into the [`crate::cgraph::model::Layout`]
/// rows that [`attach_attrs`] reads.
///
/// C's `attach_attrs` (output.c:254-418) reads `ND_coord`, `ED_spl`,
/// `ED_label` and `GD_bb` — the very records the -Tplain writer prints.  The
/// placed engines fill the matching Layout rows; the nop engine leaves its
/// geometry to the render pass (P24, [`build`]'s nop branch), so the -Tdot
/// writer has to publish what that pass computed instead of echoing the
/// input attributes.  A `build` refusal (an unported nop feature) is the
/// writer's refusal too: the -Tplain page and the -Tdot attach share one
/// boundary.
pub fn publish_nop_geometry(g: &mut Graph) -> io::Result<()> {
    use crate::cgraph::model as m;
    if g.layout.nop_level == 0 {
        return Ok(());
    }
    let model = build(g)?;
    g.layout.pos = model
        .nodes
        .iter()
        .map(|n| Some((n.coord.x, n.coord.y)))
        .collect();
    // output.c:300-305 prints `PS2INCH(ND_lw + ND_rw)` and `PS2INCH(ND_ht)`;
    // the `bb` row itself is not read by the attach
    g.layout.node_geom = model
        .nodes
        .iter()
        .map(|n| {
            Some(m::NodeGeom {
                bb: (
                    (n.coord.x - n.lw, n.coord.y - n.ht / 2.0),
                    (n.coord.x + n.rw, n.coord.y + n.ht / 2.0),
                ),
                ht: n.ht,
                lw: n.lw,
                rw: n.rw,
            })
        })
        .collect();
    g.layout.bb = (
        (model.bb_ll.x, model.bb_ll.y),
        (model.bb_ur.x, model.bb_ur.y),
    );
    g.layout.splines = model
        .edges
        .iter()
        .map(|e| {
            e.spl.as_ref().map(|spl| m::Spline {
                list: spl
                    .iter()
                    .map(|b| m::Bezier {
                        list: b.list.iter().map(|p| (p.x, p.y)).collect(),
                        sflag: b.sflag as u32,
                        eflag: b.eflag as u32,
                        sp: (b.sp.x, b.sp.y),
                        ep: (b.ep.x, b.ep.y),
                    })
                    .collect(),
                bb: ((0.0, 0.0), (0.0, 0.0)),
            })
        })
        .collect();
    // output.c:377-381 prints `lp` for every edge that HAS a label record
    // (the `set` bit gates the drawing, not the attribute)
    g.layout.edge_label_pos = model
        .edges
        .iter()
        .map(|e| e.label.as_ref().map(|l| (l.pos.x, l.pos.y)))
        .collect();
    g.layout.edge_label_set = model
        .edges
        .iter()
        .map(|e| e.label.as_ref().is_some_and(|l| l.set))
        .collect();
    // output.c:387-396 — `head_lp`/`tail_lp` whenever the record EXISTS
    // (like `lp`; the `set` bit gates the drawing, not the attribute)
    g.layout.head_label_pos = model
        .edges
        .iter()
        .map(|e| e.head_label.as_ref().map(|l| (l.pos.x, l.pos.y)))
        .collect();
    g.layout.head_label_set = model
        .edges
        .iter()
        .map(|e| e.head_label.as_ref().is_some_and(|l| l.set))
        .collect();
    g.layout.tail_label_pos = model
        .edges
        .iter()
        .map(|e| e.tail_label.as_ref().map(|l| (l.pos.x, l.pos.y)))
        .collect();
    g.layout.tail_label_set = model
        .edges
        .iter()
        .map(|e| e.tail_label.as_ref().is_some_and(|l| l.set))
        .collect();
    // output.c:382-386 - `xlp` only when the solver set the record
    g.layout.edge_xlabel_pos = model
        .edges
        .iter()
        .map(|e| {
            e.xlabel
                .as_ref()
                .filter(|l| l.set)
                .map(|l| (l.pos.x, l.pos.y))
        })
        .collect();
    // output.c:309-313 — `xlp` only when the solver set the record
    g.layout.node_xlabel_pos = model
        .nodes
        .iter()
        .map(|n| {
            n.xlabel
                .as_ref()
                .filter(|l| l.set)
                .map(|l| (l.pos.x, l.pos.y))
        })
        .collect();
    // `rec_attach_bb`'s label arm (output.c:239-248): `lp` and the
    // `lwidth`/`lheight` pair from `GD_label(g)`
    g.layout.root_label_pos = model.glabel.map(|(pos, _)| (pos.x, pos.y));
    g.layout.root_label_dimen = model.glabel.map(|(_, dimen)| (dimen.x, dimen.y));
    // output.c:315-317 — `set_record_rects`: the record's LEAF field boxes
    // (node-relative, points), depth-first.  `record_init` stored them in
    // the shape info, so the nop path has them without the dot engine's
    // `Layout` producer.
    g.layout.record_rects = model
        .nodes
        .iter()
        .map(|n| match &n.info {
            Some(ShapeInfo::Record(f)) => {
                fn collect(f: &Field, out: &mut Vec<m::Boxf>) {
                    if f.n_flds == 0 {
                        out.push(((f.b_ll.x, f.b_ll.y), (f.b_ur.x, f.b_ur.y)));
                    }
                    for i in 0..f.n_flds {
                        collect(&f.fld[i], out);
                    }
                }
                let mut leaves = Vec::new();
                collect(f, &mut leaves);
                Some(leaves)
            }
            _ => None,
        })
        .collect();
    // `GD_has_labels`: `common_init_node` sets NODE_XLABEL (utils.c:446),
    // `common_init_edge` EDGE_LABEL, EDGE_XLABEL, HEAD_LABEL and TAIL_LABEL
    // (utils.c:521-545) — the nop path runs both, so the `safe_dcl` gates at
    // output.c:267-290 see them too.
    let mut has = g.layout.has_labels;
    for n in &model.nodes {
        if n.xlabel.is_some() {
            has |= m::has_labels::NODE_XLABEL;
        }
    }
    for e in &model.edges {
        if e.label.is_some() {
            has |= m::has_labels::EDGE_LABEL;
        }
        if e.xlabel.is_some() {
            has |= m::has_labels::EDGE_XLABEL;
        }
        if e.head_label.is_some() {
            has |= m::has_labels::HEAD_LABEL;
        }
        if e.tail_label.is_some() {
            has |= m::has_labels::TAIL_LABEL;
        }
    }
    // `do_graph_label` sets GRAPH_LABEL for the ROOT label and for every
    // registered cluster's label (input.c:838, reached from `add_cluster`)
    if model.glabel.is_some() || model.cluster_labels.iter().any(|l| l.is_some()) {
        has |= m::has_labels::GRAPH_LABEL;
    }
    g.layout.has_labels = has;
    // `rec_attach_bb` walks `GD_clust`: the cluster boxes are the declared
    // `bb` after `translateG`, and each label's `lp`/`lwidth`/`lheight` comes
    // from the `do_graph_label` record `place_graph_label` positioned
    // the emit walk that follows this publish (DEV-013) routes the edges again
    // for the display list; it must stay quiet about the arrow-name grammar,
    // which C's single routing pass already reported
    g.layout.geometry_published = true;
    g.layout.cluster_paths = model.clusters.iter().map(|(p, _)| p.clone()).collect();
    g.layout.clusters = model
        .clusters
        .iter()
        .enumerate()
        .map(|(i, (_, bb))| {
            let label = model.cluster_labels[i]
                .as_ref()
                .filter(|(l, _)| l.set)
                .map(|(l, _)| (l.pos, l.dimen));
            m::ClusterGeom {
                bb: ((bb.0.x, bb.0.y), (bb.1.x, bb.1.y)),
                label_pos: label.map(|(p, _)| (p.x, p.y)),
                label_dimen: label.map(|(_, d)| (d.x, d.y)),
            }
        })
        .collect();
    Ok(())
}

pub fn attach_attrs(g: &mut Graph, y_invert: bool) {
    use crate::cgraph::model::has_labels;
    let y_off = g.layout.bb.1 .1 + g.layout.bb.0 .1;
    let y_dir = move |y: f64| if y_invert { y_off - y } else { y };

    // safe_dcl's declarations (output.c:267-290)
    g.declare_attr(&[], AttrCat::Node, "pos");
    g.declare_attr(&[], AttrCat::Node, "rects");
    g.declare_attr(&[], AttrCat::Node, "width");
    g.declare_attr(&[], AttrCat::Node, "height");
    g.declare_attr(&[], AttrCat::Edge, "pos");
    let has = g.layout.has_labels;
    if has & has_labels::NODE_XLABEL != 0 {
        g.declare_attr(&[], AttrCat::Node, "xlp");
    }
    if has & has_labels::EDGE_LABEL != 0 {
        g.declare_attr(&[], AttrCat::Edge, "lp");
    }
    if has & has_labels::EDGE_XLABEL != 0 {
        g.declare_attr(&[], AttrCat::Edge, "xlp");
    }
    if has & has_labels::HEAD_LABEL != 0 {
        g.declare_attr(&[], AttrCat::Edge, "head_lp");
    }
    if has & has_labels::TAIL_LABEL != 0 {
        g.declare_attr(&[], AttrCat::Edge, "tail_lp");
    }
    if has & has_labels::GRAPH_LABEL != 0 {
        g.declare_attr(&[], AttrCat::Graph, "lp");
        g.declare_attr(&[], AttrCat::Graph, "lwidth");
        g.declare_attr(&[], AttrCat::Graph, "lheight");
    }
    g.declare_attr(&[], AttrCat::Graph, "bb");

    // -- the nodes (output.c:294-345) ---------------------------------------
    let n_nodes = g.layout.pos.len();
    let mut attr_buf = String::new();
    for id in 0..n_nodes {
        if let Some((x, y)) = g.layout.pos[id] {
            attr_buf.clear();
            let _ = write!(attr_buf, "{},{}", fmt_g(x, 5), fmt_g(y_dir(y), 5));
            g.set_node_attr(id, "pos", &attr_buf);
        }
        if let Some(geom) = g.layout.node_geom[id] {
            g.set_node_attr(id, "height", &fmt_g(ps2inch(geom.ht), 5));
            g.set_node_attr(id, "width", &fmt_g(ps2inch(geom.lw + geom.rw), 5));
        }
        if let Some(pos) = g.layout.node_xlabel_pos.get(id).copied().flatten() {
            attr_buf.clear();
            let _ = write!(attr_buf, "{},{}", fmt_g(pos.0, 5), fmt_g(y_dir(pos.1), 5));
            g.set_node_attr(id, "xlp", &attr_buf);
        }
        // output.c:316 — `strcmp(ND_shape(n)->name, "record") == 0`
        let shape_name = late_nnstring(g.node_attr(id, "shape"), "ellipse");
        if shape_name == "record" {
            if let Some(rects) = g.layout.record_rects.get(id).cloned().flatten()
                && let Some((x, y)) = g.layout.pos[id]
            {
                let mut buf = String::new();
                for b in &rects {
                    // `%.5g,%.5g,%.5g,%.5g ` per leaf, the trailing space popped
                    let _ = write!(buf,
                        "{},{},{},{} ",
                        fmt_g(b.0.0 + x, 5),
                        fmt_g(y_dir(b.0.1 + y), 5),
                        fmt_g(b.1.0 + x, 5),
                        fmt_g(y_dir(b.1.1 + y), 5)
                    );
                }
                buf.pop();
                g.set_node_attr(id, "rects", &buf);
            }
        } else if g.attr_def(&[], AttrCat::Node, "vertices").is_some()
            && g.layout.polygon.get(id).is_some_and(|p| p.is_some())
        {
            // output.c:320-345 — isPolygon nodes: the first `sides`
            // vertices, `%.5g %.5g` in inches, or the sampled ellipse when
            // the shape has fewer than 3 sides
            let poly = g.layout.polygon[id].clone().expect("checked");
            let (x, y) = g.layout.pos[id].unwrap_or((0.0, 0.0));
            let sides_out = if poly.sides < 3 {
                // `strtoul(p, NULL, 0)` (output.c:330) — base 0, so `010`
                // reads 8 and `0x10` reads 16; below 3 clamps back to 8
                let s = match g.node_attr(id, "samplepoints") {
                    Some(p) if !p.is_empty() => crate::common::strconv::c_strtoul_base0(&p),
                    _ => None,
                }
                .unwrap_or(8);
                if s < 3 { 8 } else { s as usize }
            } else {
                poly.sides
            };
            let mut buf = String::new();
            for i in 0..sides_out {
                if i > 0 {
                    buf.push(' ');
                }
                if poly.sides >= 3 {
                    let v = poly.vertices.get(i).copied().unwrap_or((0.0, 0.0));
                    let _ = write!(buf,
                        "{} {}",
                        fmt_g(ps2inch(v.0), 5),
                        fmt_g(ps2inch(y_dir(v.1)), 5)
                    );
                } else {
                    let ang = i as f64 / sides_out as f64 * std::f64::consts::PI * 2.0;
                    let _ = write!(buf,
                        "{} {}",
                        fmt_g(poly.width / 2.0 * ang.cos(), 5),
                        fmt_g(poly.height / 2.0 * ang.sin(), 5)
                    );
                }
            }
            let _ = (x, y);
            g.set_node_attr(id, "vertices", &buf);
        }
    }

    // -- the edges (output.c:346-396) ---------------------------------------
    let n_edges = g.layout.splines.len();
    for e in 0..n_edges {
        // output.c:349-354 — `ED_edge_type(e) == IGNORED` skips; with
        // concentrate off no root edge is IGNORED (the concentrated images
        // live on conc.c's own records), and ED_spl == NULL prints nothing
        if let Some(spl) = g.layout.splines.get(e).and_then(|s| s.as_ref()) {
            let mut buf = String::new();
            for (i, bz) in spl.list.iter().enumerate() {
                if i > 0 {
                    buf.push(';');
                }
                if bz.sflag != 0 {
                    let _ = write!(buf,
                        "s,{},{} ",
                        fmt_g(bz.sp.0, 5),
                        fmt_g(y_dir(bz.sp.1), 5)
                    );
                }
                if bz.eflag != 0 {
                    let _ = write!(buf,
                        "e,{},{} ",
                        fmt_g(bz.ep.0, 5),
                        fmt_g(y_dir(bz.ep.1), 5)
                    );
                }
                for (j, p) in bz.list.iter().enumerate() {
                    if j > 0 {
                        buf.push(' ');
                    }
                    let _ = write!(buf, "{},{}", fmt_g(p.0, 5), fmt_g(y_dir(p.1), 5));
                }
            }
            g.set_edge_attr(&[], e, "pos", &buf);
        }
        // output.c:347-396: the label attrs ride INSIDE `if (ED_spl(e))` —
        // an edge the router skipped (a concentrated image, a failed
        // makeSpline) keeps its unset ED_label and gets no lp/head_lp/tail_lp
        if g.layout.splines.get(e).is_some_and(|s| s.is_some()) {
            if let Some(pos) = g.layout.edge_label_pos.get(e).copied().flatten() {
                attr_buf.clear();
                let _ = write!(attr_buf, "{},{}", fmt_g(pos.0, 5), fmt_g(y_dir(pos.1), 5));
                g.set_edge_attr(&[], e, "lp", &attr_buf);
            }
            if let Some(pos) = g.layout.edge_xlabel_pos.get(e).copied().flatten() {
                attr_buf.clear();
                let _ = write!(attr_buf, "{},{}", fmt_g(pos.0, 5), fmt_g(y_dir(pos.1), 5));
                g.set_edge_attr(&[], e, "xlp", &attr_buf);
            }
            if let Some(pos) = g.layout.head_label_pos.get(e).copied().flatten() {
                attr_buf.clear();
                let _ = write!(attr_buf, "{},{}", fmt_g(pos.0, 5), fmt_g(y_dir(pos.1), 5));
                g.set_edge_attr(&[], e, "head_lp", &attr_buf);
            }
            if let Some(pos) = g.layout.tail_label_pos.get(e).copied().flatten() {
                attr_buf.clear();
                let _ = write!(attr_buf, "{},{}", fmt_g(pos.0, 5), fmt_g(y_dir(pos.1), 5));
                g.set_edge_attr(&[], e, "tail_lp", &attr_buf);
            }
        }
    }

    // -- the graphs (rec_attach_bb, output.c:229-252) -----------------------
    // C recurses over GD_clust(g)[1..n_cluster] — the CLUSTER tree, whose
    // chains skip non-cluster subgraph levels (a hoisted cluster is its
    // ancestor cluster's GD_clust member whatever the model path depth;
    // ledger #37 (a) is the emit-side twin).  The slot tree below is that
    // GD_clust nesting: each entry's parent is its NEAREST registered
    // ancestor.
    let mut cluster_children: Vec<Vec<usize>> = vec![Vec::new(); g.layout.cluster_paths.len() + 1];
    for (i, p) in g.layout.cluster_paths.iter().enumerate() {
        let mut pa = 0usize;
        let mut best = 0usize;
        for (j, q) in g.layout.cluster_paths.iter().enumerate().take(i) {
            if p.len() > q.len() && p.starts_with(q) && q.len() > best {
                best = q.len();
                pa = j + 1;
            }
        }
        cluster_children[pa].push(i);
    }
    attach_bb(g, &[], &cluster_children, &y_dir);
}

/// `rec_attach_bb` (output.c:229-252): `bb` everywhere, the label's
/// `lp`/`lwidth`/`lheight` when the label text is non-empty, then the
/// clusters in `GD_clust` order.
fn attach_bb(
    g: &mut Graph,
    path: &[usize],
    cluster_children: &[Vec<usize>],
    y_dir: &dyn Fn(f64) -> f64,
) {
    use crate::render::fmt::fmt_f;
    let is_root = path.is_empty();
    let idx = if is_root {
        None
    } else {
        Some(
            g.layout
                .cluster_paths
                .iter()
                .position(|p| p.as_slice() == path)
                .unwrap_or_else(|| panic!("rec_attach_bb: cluster path {path:?} missing from the layout rows")),
        )
    };
    let bb = match idx {
        None => g.layout.bb,
        Some(i) => g.layout.clusters[i].bb,
    };
    g.xset_attr(
        path,
        AttrCat::Graph,
        "bb",
        &format!(
            "{},{},{},{}",
            fmt_g(bb.0.0, 5),
            fmt_g(y_dir(bb.0.1), 5),
            fmt_g(bb.1.0, 5),
            fmt_g(y_dir(bb.1.1), 5)
        ),
    );
    let label = match idx {
        None => g.layout.root_label_pos.zip(g.layout.root_label_dimen),
        Some(i) => g.layout.clusters[i].label_pos.zip(g.layout.clusters[i].label_dimen),
    };
    if let Some((lp, dimen)) = label {
        g.xset_attr(
            path,
            AttrCat::Graph,
            "lp",
            &format!("{},{}", fmt_g(lp.0, 5), fmt_g(y_dir(lp.1), 5)),
        );
        g.xset_attr(path, AttrCat::Graph, "lwidth", &format!("{}", fmt_f(ps2inch(dimen.0), 2)));
        g.xset_attr(path, AttrCat::Graph, "lheight", &format!("{}", fmt_f(ps2inch(dimen.1), 2)));
    }
    // the GD_clust nesting (see the caller's slot tree), not the raw model
    // path depth
    let slot = idx.map(|i| i + 1).unwrap_or(0);
    let children = cluster_children[slot].clone();
    for child in children {
        let path = g.layout.cluster_paths[child].clone();
        attach_bb(g, &path, cluster_children, y_dir);
    }
}


