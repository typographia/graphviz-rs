//! Plain (non-HTML-like) text labels — port of `lib/common/labels.c`
//! (`make_label`, `make_simple_label`, `storeline`), the object escape
//! substitution of `strdup_and_subst_obj0`, and the HTML-entity fold of
//! `htmlEntityUTF8`.
//!
//! A label is a list of *spans* (`textspan_t`): one per `\n`/`\l`/`\r`
//! terminated line, each carrying the line's justification character (the
//! terminator), the resolved font and the estimated size from
//! [`crate::common::textspan::textspan_size`] — the LUT estimator the
//! reference build itself uses, since it has no textlayout plugin either.
//!
//! M1 T1.5 relocation: moved verbatim from `rich/text.rs` with the shape
//! stack it measures for (`common::shape`, design §4) — the engines size
//! labels during layout, so this sits below `rich` in the module DAG.

use crate::cgraph::model::{AttrCat, Graph, GraphKind, NodeId};
use crate::common::textspan::{Font, LINESPACING, textspan_size_from_bytes};

/// C: `textlabel_t` reduced to what rendering reads.
#[derive(Clone, Debug)]
pub struct TextLabel {
    /// The processed text (`rv->text`), kept for completeness (C recomputes
    /// nothing from it after the spans are built).
    pub text: String,
    pub fontsize: f64,
    pub fontname: String,
    pub fontcolor: String,
    /// `rv->html`: the value came from an HTML-like string and was parsed
    /// into [`super::html::HtmlLabel`] instead of spans.
    pub html: bool,
    /// `dimen`: (width, height) in points.
    pub dimen: (f64, f64),
    /// `space`: the label's justified space, set by the shape that owns it.
    pub space: (f64, f64),
    /// `pos`: the label's anchor point (its center for plain labels).
    pub pos: (f64, f64),
    /// `valign`: 'c', 't' or 'b' (`poly_init`).
    pub valign: char,
    /// `set`: position established.
    pub set: bool,
    /// `u.txt.span`: the lines, in order.
    pub spans: Vec<Span>,
    /// `u.html`: the parsed HTML-like label, when `html` is set.
    pub html_label: Option<super::html::Label>,
}

/// The P13 byte projection of a model string (`cgraph::write`'s `put`): one
/// byte per char.
pub fn project_latin1(s: &str) -> Vec<u8> {
    if s.is_ascii() {
        return s.as_bytes().to_vec();
    }
    s.chars()
        .map(|c| {
            debug_assert!(
                c as u32 <= 0xFF,
                "model holds a char above U+00FF: non-Latin-1 projection"
            );
            c as u8
        })
        .collect()
}

/// C: `textspan_t` as the renderer reads it.
#[derive(Clone, Debug)]
pub struct Span {
    pub text: String,
    /// 'n' (center), 'l' (left) or 'r' (right) — the line terminator.
    pub just: char,
    pub font: Font,
    /// estimated size in points (width, `fontsize * LINESPACING`)
    pub size: (f64, f64),
    pub yoffset_layout: f64,
    pub yoffset_centerline: f64,
}

impl Default for TextLabel {
    fn default() -> Self {
        TextLabel {
            text: String::new(),
            fontsize: 14.0,
            fontname: String::new(),
            fontcolor: String::new(),
            html: false,
            dimen: (0.0, 0.0),
            space: (0.0, 0.0),
            pos: (0.0, 0.0),
            valign: 'c',
            set: false,
            spans: Vec::new(),
            html_label: None,
        }
    }
}

/// `do_graph_label`'s font-metrics notice for a REGISTERED CLUSTER:
/// `add_cluster` builds it (`do_graph_label(subg)`, neatoinit.c:435-444)
/// during `nop_init_graphs`, i.e. after `scan_graph`'s node records and
/// before `nop_init_edges`.  The text is RETURNED rather than printed so the
/// engine can land it in the diagnostics channel in that order; the
/// once-flag is consumed here, so the render pass's real label stays silent.
pub fn note_cluster_label_metrics(graph: &Graph, path: &[usize]) -> Option<String> {
    let text = graph.subgraph(path).attrs.own.get("label")?;
    if text.is_empty() {
        return None;
    }
    let font = graph_font_at(graph, path);
    crate::common::textspan::metrics_notice(&font.name)
}

/// `do_graph_label`'s font-metrics notice (input.c:830-874).  C builds the
/// ROOT graph label in `init_graph`, BEFORE the engine's
/// `common_init_node`/`common_init_edge` run, so its
/// `no hard-coded metrics` warning precedes the node labels'.  The render
/// pass builds the real label later; the once-flag then keeps this probe's
/// text and only the ORDER on stderr is restored here.
pub fn note_graph_label_metrics(graph: &Graph) {
    let Some(text) = graph.attr(&[], AttrCat::Graph, "label") else {
        return;
    };
    if text.is_empty() {
        return;
    }
    let font = graph_font(graph);
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        ..TextLabel::default()
    };
    make_simple_label(&font, text, &mut out);
}

/// C: `late_double(n, N_x, dflt, min)` (`lib/common/utils.c`) — `strtod` of
/// the attribute value with a default and a floor; an undeclared attribute or
/// a value without a numeric prefix takes the default.
pub fn late_double_node(graph: &Graph, id: NodeId, name: &str, dflt: f64, min: f64) -> f64 {
    match graph.node_attr(id, name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            // utils.c:64 `strtod` — the FULL grammar (leading isspace skip,
            // inf/infinity/nan[(…)], C99 hex floats, `1e999` → HUGE_VAL):
            // `p == endp` (no conversion) keeps the default (None → dflt)
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}

/// C: `late_int(n, N_x, dflt, min)` — `strtol`, `> INT_MAX` → default.
pub fn late_int_node(graph: &Graph, id: NodeId, name: &str, dflt: i64, min: i64) -> i64 {
    match graph.node_attr(id, name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtol(raw) {
            // utils.c `strtol` base 10 — the full reader (leading isspace
            // skip, sign); no conversion keeps the default
            Some(v) if v <= i32::MAX as i64 => v.max(min),
            _ => dflt,
        },
        _ => dflt,
    }
}

/// C: `late_string(n, N_x, dflt)` — the attribute's value verbatim (which is
/// `""` when the attribute is declared but unset), the default when the
/// attribute was never declared (`attr == NULL`).
pub fn late_string_node<'a>(graph: &'a Graph, id: NodeId, name: &str, dflt: &'a str) -> &'a str {
    match graph.node_attr(id, name) {
        Some(raw) => raw,
        None => dflt,
    }
}

/// C: `late_nnstring(n, N_x, dflt)` — [`late_string_node`] with `""` mapped to
/// the default.
pub fn late_nnstring_node(graph: &Graph, id: NodeId, name: &str, dflt: &str) -> String {
    match graph.node_attr(id, name) {
        Some(raw) if !raw.is_empty() => (*raw).to_string(),
        _ => dflt.to_string(),
    }
}

/// C `strtod`'s decimal prefix (`optional sign, digits[.digits][e[±]digits]`),
/// returning the value only when a conversion happened (`p != endp`).  The
/// attribute numbers the render path reads are plain decimals; hex floats and
/// inf/nan are not part of this grammar's inputs and parse as "no conversion",
/// exactly like a `strtod` that stopped at the first character... which is the
/// one case where this scanner is stricter than glibc.
fn c_strtod_prefix(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+') | Some(b'-')) {
        i += 1;
    }
    let mut digits = 0;
    while matches!(b.get(i), Some(c) if c.is_ascii_digit()) {
        i += 1;
        digits += 1;
    }
    if matches!(b.get(i), Some(b'.')) {
        i += 1;
        while matches!(b.get(i), Some(c) if c.is_ascii_digit()) {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let mut end = i;
    if matches!(b.get(i), Some(b'e') | Some(b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+') | Some(b'-')) {
            j += 1;
        }
        let exp = b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
        if exp > 0 {
            end = j + exp;
        }
    }
    s[..end].parse::<f64>().ok()
}

/// C `atoi` (=`(int)strtol(s, NULL, 10)`): leading C whitespace, an optional
/// sign, then base-10 digits; no digits reads as 0 and an overflowing value
/// saturates at `LONG_MAX`/`LONG_MIN` before the `int` truncation
/// (`input.c:692` reads `rotate` through it).
pub fn c_atoi(s: &str) -> i32 {
    let b = s.as_bytes();
    let start = b
        .iter()
        .position(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .unwrap_or(b.len());
    let (negative, digits_at) = match b.get(start) {
        Some(b'-') => (true, start + 1),
        Some(b'+') => (false, start + 1),
        _ => (false, start),
    };
    let count = b[digits_at..]
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .count();
    if count == 0 {
        return 0;
    }
    let digits = std::str::from_utf8(&b[digits_at..digits_at + count]).expect("ascii digits");
    // a magnitude that overflows `long` saturates like `strtol`, so `-2^63`
    // and anything below it both truncate to 0 and above it to -1
    let value: i64 = if negative {
        digits.parse::<i64>().map(|v| -v).unwrap_or(i64::MIN)
    } else {
        digits.parse().unwrap_or(i64::MAX)
    };
    value as i32
}

/// C `atof`'s decimal prefix — the form [`c_strtod_prefix`] accepts, exposed
/// for the shape module's `sscanf("%lf,%lf")` calls.
pub fn c_atof(s: &str) -> Option<f64> {
    c_strtod_prefix(s.trim_start())
}

/// C \`make_label(n, str, aghtmlstr(str), false, fi…)\` for a node's
/// \`xlabel\` (utils.c:443-447): the HTML arm parses and sizes exactly like
/// the main label's HTML arm (labels.c:145-152); the plain arm is
/// [\`make_plain_label\`].  \`l_str\` is the just-made main label's text, which
/// the HTML substitution table's \`\\L\` reads (utils.c:441 assigns ND_label
/// before the xlabel).
pub fn make_node_xlabel(
    graph: &Graph,
    id: NodeId,
    font: &FontInfo,
    raw: &str,
    l_str: Option<&str>,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    let html = graph.node(id).attrs.is_html("xlabel");
    let mark = diag.mark();
    let out = make_html_or_plain_label(graph, id, font, raw, html, l_str, diag);
    // labels.c:148-159 - make_label appends the object continuation whenever
    // make_html_label returned non-zero, warnings included
    if diag.since(mark) {
        diag.prev(&format!("in label of node {}\n", graph.node(id).name));
    }
    out
}

/// C `make_label(n, raw, html, false, fi…)` with the html-ness supplied by the
/// caller rather than read from an attribute: the record field labels inherit
/// their parent label's bit (shapes.c:3444 `make_label(n, text, lbl->html,
/// false, …)`), which is what makes an `Mrecord` carrying an HTML label draw
/// its field as HTML.
pub fn make_html_or_plain_label(
    graph: &Graph,
    id: NodeId,
    font: &FontInfo,
    raw: &str,
    html: bool,
    l_str: Option<&str>,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    // labels.c:136-137: "disregard HTML intent for empty string labels"
    if !(html && !raw.is_empty()) {
        return make_plain_label(graph, id, font, raw, true, l_str);
    }
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    let Some(mut parsed) = super::html::parse(raw, super::html::charset_to_str(graph), diag)
    else {
        // htmltable.c:1886-1890 - the rv==3 arm keeps the raw text with
        // `html` off and never runs the size walk, so `dimen` stays zero;
        // a zero-size xlabel is unplaceable (`placeLabels` leaves `set`
        // false) and nothing is drawn
        out.text = raw.to_string();
        return out;
    };
    let mut env = super::html::Env {
        size: font.size,
        name: font.name.clone(),
        color: font.color.clone(),
        subst: super::html::SubstCtx::node(&graph.name, &graph.node(id).name),
    };
    if let Some(l) = l_str {
        env.subst.l_str = l.to_string();
    }
    let dimen = match &mut parsed {
        super::html::Label::Txt(t) => {
            super::html::size_html_txt(t, &env);
            super::html::finish_txt_box(t)
        }
        super::html::Label::Tbl(t) => {
            super::html::size_html_tbl(t, &env);
            super::html::finish_tbl_box(
                t,
                super::html::get_pen_color(
                    graph.node_attr(id, "pencolor"),
                    graph.node_attr(id, "color"),
                ),
            )
        }
        // a whole-label image has no C production (htmlparse.y)
        super::html::Label::Img(_) => (0.0, 0.0),
    };
    out.html = true;
    out.html_label = Some(parsed);
    out.dimen = dimen;
    out.text = raw.to_string();
    out
}

/// C: `make_label(n, text, html=false, is_record=false, fi…)` for the plain
/// (non-HTML-like) path, used by both `common_init_node` and the record
/// field labels.
pub fn make_plain_label(
    graph: &Graph,
    id: NodeId,
    font: &FontInfo,
    text: &str,
    substitute: bool,
    l_str: Option<&str>,
) -> TextLabel {
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    if text.is_empty() {
        return out;
    }
    let text = if substitute {
        let s = subst_obj_node(graph, id, text, l_str, false);
        convert_charset(graph, &s)
    } else {
        convert_charset(graph, text)
    };
    // the converted bytes are the label text: held as one char per byte so
    // every downstream projection (measure, write) is the identity
    let text = text.iter().map(|&b| b as char).collect::<String>();
    out.text.clone_from(&text);
    make_simple_label(font, &text, &mut out);
    out
}

/// `make_label`'s charset switch (labels.c:173-179): `CHAR_LATIN1` runs
/// `latin1ToUTF8`, every other charset runs `htmlEntityUTF8`.  The charset
/// comes from the graph's attribute through `findCharset` (input.c:552-573).
fn convert_charset(graph: &Graph, s: &str) -> Vec<u8> {
    convert_charset_with(graph.name.as_str(), super::html::charset_is_latin1(graph), s)
}

/// [`convert_charset`] for a caller that only carries the root graph's NAME
/// and its `findCharset` verdict (the renderers' thread-through).
pub(crate) fn convert_charset_with(graph_name: &str, latin1: bool, s: &str) -> Vec<u8> {
    if latin1 {
        {
            let mut bytes = Vec::with_capacity(s.len());
            for ch in s.chars() {
                let v = ch as u32;
                debug_assert!(v <= 0xFF, "non-Latin-1 projection");
                bytes.push(v as u8);
            }
            latin1_to_utf8(&bytes)
        }
    } else {
        // `agnameof(g)` on an unnamed root synthesizes `%<id>` (id.c:158-163);
        // every root of a run observes 1, ORACLE-probed
        let name = if graph_name.is_empty() { "%1" } else { graph_name };
        html_entity_utf8_g(s, name)
    }
}

/// `preprocessTooltip`'s charset step (emit.c:299-317): the root graph's
/// `findCharset` verdict picks `latin1ToUTF8` or `htmlEntityUTF8`, the same
/// switch a plain label runs.  The bytes come back in the port's byte-as-char
/// convention (see `escape_xml` in the SVG writer).
pub fn preprocess_charset(graph: &Graph, s: &str) -> String {
    convert_charset(graph, s)
        .iter()
        .map(|&b| b as char)
        .collect()
}

/// C latin1ToUTF8 (utils.c:1260-1288): each byte >= 0x80 becomes its
/// UTF-8 encoding, and ampersand entities translate through htmlEntity (a
/// failed reference keeps the bare ampersand).  C single-byte bound is 0x7F,
/// so 0x7F itself takes the two-byte branch.
pub(crate) fn latin1_to_utf8(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let mut v = u32::from(bytes[i]);
        i += 1;
        if v == u32::from(b'&') {
            match html_entity(&bytes[i..]) {
                Some((val, used)) => {
                    v = val;
                    i += used;
                }
                None => v = u32::from(b'&'),
            }
        }
        if v < 0x7F {
            out.push(v as u8);
        } else if v < 0x07FF {
            out.push(((v >> 6) | 0xC0) as u8);
            out.push(((v & 0x3F) | 0x80) as u8);
        } else {
            out.push(((v >> 12) | 0xE0) as u8);
            out.push((((v >> 6) & 0x3F) | 0x80) as u8);
            out.push(((v & 0x3F) | 0x80) as u8);
        }
    }
    out
}

/// expat's ISO-8859-1 decoder, NOT C's `latin1ToUTF8`: every byte >= 0x80
/// widens to its two-byte UTF-8 form and character references are left for
/// `decode_entities`/`decode_attr_entities` (expat resolves those itself).
/// The HTML lexer feeds its raw source through this before the callbacks see
/// it, so `&#233;` must stay a literal reference here.
pub(crate) fn expat_latin1_to_utf8(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &b in bytes {
        if b < 0x80 {
            out.push(b);
        } else {
            out.push(0xC0 | (b >> 6));
            out.push(0x80 | (b & 0x3F));
        }
    }
    out
}

/// The node's label attributes as `common_init_node` gathers them
/// (`fi.fontsize`/`fontname`/`fontcolor`).
#[derive(Clone)]
pub struct FontInfo {
    pub size: f64,
    pub name: String,
    pub color: String,
}

/// C: `common_init_node`'s font attributes: `late_double(N_fontsize, 14, 1)`,
/// `late_nnstring(N_fontname, "Times-Roman")`, `late_nnstring(N_fontcolor,
/// "black")`.
pub fn node_font(graph: &Graph, id: NodeId) -> FontInfo {
    FontInfo {
        size: late_double_node(graph, id, "fontsize", 14.0, 1.0),
        name: late_nnstring_node(graph, id, "fontname", "Times-Roman"),
        color: late_nnstring_node(graph, id, "fontcolor", "black"),
    }
}

/// const.h:61/:63 — `DEFAULT_FONTSIZE 14.0` / `MIN_FONTSIZE 1.0` (the
/// render/plain.rs constants' shared twins; the engine-side inits read them).
pub const DEFAULT_FONTSIZE: f64 = 14.0;
pub const MIN_FONTSIZE: f64 = 1.0;

/// C's `agnameof` anonymous fallback writes into ONE static 32-byte buffer
/// (id.c:159-165), so the `strdup_and_subst_obj0` prelude — which computes
/// several object names into the `g_str`/`t_str`/`h_str`/`n_str` POINTERS
/// before any of them is copied — leaves every fallback-derived slot reading
/// the LAST fallback name computed (a name from the string pool is a stable
/// pointer; the buffer is not).  At emit time the internal map is cleared, so
/// "fallback-derived" is exactly a `%`-prefixed name.  `values` is C's
/// computation order, last first in the search below; the winner replaces
/// every `%`-prefixed entry (probes: an edge `"%1" -> "%2"` titles
/// `%5->%5`; on `a -> "%1"`, `\T` spells the tail's stable `a` while `\G`
/// reads the buffer's final `%3`).
pub(crate) fn clobber_alias(values: [&str; 3]) -> Option<&str> {
    values
        .iter()
        .rev()
        .copied()
        .find(|v| v.starts_with('%'))
}

/// C: `strdup_and_subst_obj0(str, obj, escBackslash=0)` for a node — the
/// graph-object escapes `\G \N \L \E \T \H` (labels.c:296-321: `t_str`,
/// `h_str` and `l_str` keep their literal two-character defaults for a node,
/// so `\T`/`\H`/`\L` stay `\T`/`\H`/`\L` here and `make_simple_label`'s
/// default arm then drops the backslash — net `T`, `H`, `L`), `\\` emits two
/// backslashes (escBackslash=0 falls to `default: agxbprint("\\%c", c)`),
/// and an unknown `\x` re-emits `\x`.  `make_simple_label` runs after this
/// and collapses both.
///
/// `l_str` is C's `tl = ND_label(obj); if (tl) l_str = tl->text`
/// (labels.c:306-309): `None` while the object's own label is being made
/// (the record does not exist yet, so `\L` survives and collapses to `L` in
/// [`make_simple_label`]); `Some` for the surfaces compiled *after*
/// `ND_label` is assigned — a record's field labels (utils.c:441 before
/// record_init at :457) and the node xlabel (utils.c:443-447).
pub fn subst_obj_node(
    graph: &Graph,
    id: NodeId,
    s: &str,
    l_str: Option<&str>,
    esc_backslash: bool,
) -> String {
    // labels.c:305-309 — the prelude computes `g_str = agnameof(agraphof(obj))`
    // and then `n_str = agnameof(obj)`, both pointers: a fallback node name is
    // what both slots read, a fallback graph name survives only when the node
    // is stably named
    let alias = clobber_alias([&graph.name, graph.node(id).name.as_str(), ""]);
    fn pick<'a>(alias: Option<&'a str>, v: &'a str) -> &'a str {
        match alias {
            Some(w) if v.starts_with('%') => w,
            _ => v,
        }
    }
    let g_str = pick(alias, &graph.name);
    let n_str = pick(alias, &graph.node(id).name);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(g_str),
                    'L' => match l_str {
                        Some(t) => out.push_str(t),
                        None => out.push_str("\\L"),
                    },
                    'N' => out.push_str(n_str),
                    'E' => {}
                    'T' => out.push_str("\\T"),
                    'H' => out.push_str("\\H"),
                    '\\' => {
                        if esc_backslash {
                            out.push('\\');
                        } else {
                            out.push_str("\\\\");
                        }
                    }
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}

/// `strdup_and_subst_obj0`'s AGRAPH case at *emit* time (labels.c:295-301
/// with the label record present): like [`subst_obj_graph_name`] but `\L`
/// carries the made label's text (`GD_label(obj)->text`, labels.c:298-301).
pub fn subst_obj_graph(
    graph_name: &str,
    l_str: Option<&str>,
    s: &str,
    esc_backslash: bool,
) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(graph_name),
                    'L' => match l_str {
                        Some(t) => out.push_str(t),
                        None => out.push_str("\\L"),
                    },
                    // C's AGRAPH arm leaves n_str/t_str/h_str at their
                    // defaults but has no else for `\E` (isEdge == 0), so a
                    // graph object drops it entirely (labels.c:306-322)
                    'E' => {}
                    'N' | 'T' | 'H' => {
                        out.push('\\');
                        out.push(next);
                    }
                    '\\' => {
                        if esc_backslash {
                            out.push('\\');
                        } else {
                            out.push_str("\\\\");
                        }
                    }
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}

/// `strdup_and_subst_obj0`'s AGEDGE case (labels.c:302-322): `\G` is the root
/// graph's name, `\T`/`\H` the endpoint names, `\E` the rendered
/// `tail[:tp]->head[:hp]` (port names only when chkPort parsed one,
/// labels.c:306-318), the arrow chosen by the root's directedness
/// (labels.c:319-322), `\L` the edge's main label text, and `\N` keeps its
/// literal (`n_str` is left `"\\N"` for edges).
pub fn subst_obj_edge(
    graph: &Graph,
    e: &crate::cgraph::model::Edge,
    s: &str,
    l_str: Option<&str>,
    esc_backslash: bool,
) -> String {
    let (_, _, tp) = crate::common::shape::chk_port(e.attrs.get("tailport").unwrap_or(""));
    let (_, _, hp) = crate::common::shape::chk_port(e.attrs.get("headport").unwrap_or(""));
    // labels.c:311-318 — the prelude computes the root graph's name, then the
    // tail's, then the head's, all as pointers, so the last fallback name is
    // what every fallback slot reads: C titles `"%1" -> "%2"` as `%5->%5`,
    // not `%3->%5`
    let alias = clobber_alias([
        graph.name.as_str(),
        graph.node(e.tail).name.as_str(),
        graph.node(e.head).name.as_str(),
    ]);
    fn pick<'a>(alias: Option<&'a str>, v: &'a str) -> &'a str {
        match alias {
            Some(w) if v.starts_with('%') => w,
            _ => v,
        }
    }
    let g_str = pick(alias, &graph.name);
    let t_str = pick(alias, &graph.node(e.tail).name);
    let h_str = pick(alias, &graph.node(e.head).name);
    let arrow = if matches!(graph.kind, GraphKind::Digraph) {
        "->"
    } else {
        "--"
    };
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(g_str),
                    'E' => {
                        out.push_str(t_str);
                        if !tp.is_empty() {
                            out.push(':');
                            out.push_str(&tp);
                        }
                        out.push_str(arrow);
                        out.push_str(h_str);
                        if !hp.is_empty() {
                            out.push(':');
                            out.push_str(&hp);
                        }
                    }
                    'T' => out.push_str(t_str),
                    'H' => out.push_str(h_str),
                    'L' => match l_str {
                        Some(t) => out.push_str(t),
                        None => out.push_str("\\L"),
                    },
                    'N' => {
                        out.push('\\');
                        out.push(next);
                    }
                    '\\' => {
                        if esc_backslash {
                            out.push('\\');
                        } else {
                            out.push_str("\\\\");
                        }
                    }
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}

/// C: `entities` (lib/common/entities.h) — the generated HTML4 table, in its
/// file (byte-sorted) order so a binary search can find names.
pub const ENTITIES: &[(&str, u32)] = &[
    ("AElig", 198),
    ("Aacute", 193),
    ("Acirc", 194),
    ("Agrave", 192),
    ("Alpha", 913),
    ("Aring", 197),
    ("Atilde", 195),
    ("Auml", 196),
    ("Beta", 914),
    ("Ccedil", 199),
    ("Chi", 935),
    ("Dagger", 8225),
    ("Delta", 916),
    ("ETH", 208),
    ("Eacute", 201),
    ("Ecirc", 202),
    ("Egrave", 200),
    ("Epsilon", 917),
    ("Eta", 919),
    ("Euml", 203),
    ("Gamma", 915),
    ("Iacute", 205),
    ("Icirc", 206),
    ("Igrave", 204),
    ("Iota", 921),
    ("Iuml", 207),
    ("Kappa", 922),
    ("Lambda", 923),
    ("Mu", 924),
    ("Ntilde", 209),
    ("Nu", 925),
    ("OElig", 338),
    ("Oacute", 211),
    ("Ocirc", 212),
    ("Ograve", 210),
    ("Omega", 937),
    ("Omicron", 927),
    ("Oslash", 216),
    ("Otilde", 213),
    ("Ouml", 214),
    ("Phi", 934),
    ("Pi", 928),
    ("Prime", 8243),
    ("Psi", 936),
    ("Rho", 929),
    ("Scaron", 352),
    ("Sigma", 931),
    ("THORN", 222),
    ("Tau", 932),
    ("Theta", 920),
    ("Uacute", 218),
    ("Ucirc", 219),
    ("Ugrave", 217),
    ("Upsilon", 933),
    ("Uuml", 220),
    ("Xi", 926),
    ("Yacute", 221),
    ("Yuml", 376),
    ("Zeta", 918),
    ("aacute", 225),
    ("acirc", 226),
    ("acute", 180),
    ("aelig", 230),
    ("agrave", 224),
    ("alefsym", 8501),
    ("alpha", 945),
    ("amp", 38),
    ("and", 8743),
    ("ang", 8736),
    ("aring", 229),
    ("asymp", 8776),
    ("atilde", 227),
    ("auml", 228),
    ("bdquo", 8222),
    ("beta", 946),
    ("brvbar", 166),
    ("bull", 8226),
    ("cap", 8745),
    ("ccedil", 231),
    ("cedil", 184),
    ("cent", 162),
    ("chi", 967),
    ("circ", 710),
    ("clubs", 9827),
    ("cong", 8773),
    ("copy", 169),
    ("crarr", 8629),
    ("cup", 8746),
    ("curren", 164),
    ("dArr", 8659),
    ("dagger", 8224),
    ("darr", 8595),
    ("deg", 176),
    ("delta", 948),
    ("diams", 9830),
    ("divide", 247),
    ("eacute", 233),
    ("ecirc", 234),
    ("egrave", 232),
    ("empty", 8709),
    ("emsp", 8195),
    ("ensp", 8194),
    ("epsilon", 949),
    ("equiv", 8801),
    ("eta", 951),
    ("eth", 240),
    ("euml", 235),
    ("euro", 8364),
    ("exist", 8707),
    ("fnof", 402),
    ("forall", 8704),
    ("frac12", 189),
    ("frac14", 188),
    ("frac34", 190),
    ("frasl", 8260),
    ("gamma", 947),
    ("ge", 8805),
    ("gt", 62),
    ("hArr", 8660),
    ("harr", 8596),
    ("hearts", 9829),
    ("hellip", 8230),
    ("iacute", 237),
    ("icirc", 238),
    ("iexcl", 161),
    ("igrave", 236),
    ("image", 8465),
    ("infin", 8734),
    ("int", 8747),
    ("iota", 953),
    ("iquest", 191),
    ("isin", 8712),
    ("iuml", 239),
    ("kappa", 954),
    ("lArr", 8656),
    ("lambda", 955),
    ("lang", 9001),
    ("laquo", 171),
    ("larr", 8592),
    ("lceil", 8968),
    ("ldquo", 8220),
    ("le", 8804),
    ("lfloor", 8970),
    ("lowast", 8727),
    ("loz", 9674),
    ("lrm", 8206),
    ("lsaquo", 8249),
    ("lsquo", 8216),
    ("lt", 60),
    ("macr", 175),
    ("mdash", 8212),
    ("micro", 181),
    ("middot", 183),
    ("minus", 8722),
    ("mu", 956),
    ("nabla", 8711),
    ("nbsp", 160),
    ("ndash", 8211),
    ("ne", 8800),
    ("ni", 8715),
    ("not", 172),
    ("notin", 8713),
    ("nsub", 8836),
    ("ntilde", 241),
    ("nu", 957),
    ("oacute", 243),
    ("ocirc", 244),
    ("oelig", 339),
    ("ograve", 242),
    ("oline", 8254),
    ("omega", 969),
    ("omicron", 959),
    ("oplus", 8853),
    ("or", 8744),
    ("ordf", 170),
    ("ordm", 186),
    ("oslash", 248),
    ("otilde", 245),
    ("otimes", 8855),
    ("ouml", 246),
    ("para", 182),
    ("part", 8706),
    ("permil", 8240),
    ("perp", 8869),
    ("phi", 966),
    ("pi", 960),
    ("piv", 982),
    ("plusmn", 177),
    ("pound", 163),
    ("prime", 8242),
    ("prod", 8719),
    ("prop", 8733),
    ("psi", 968),
    ("quot", 34),
    ("rArr", 8658),
    ("radic", 8730),
    ("rang", 9002),
    ("raquo", 187),
    ("rarr", 8594),
    ("rceil", 8969),
    ("rdquo", 8221),
    ("real", 8476),
    ("reg", 174),
    ("rfloor", 8971),
    ("rho", 961),
    ("rlm", 8207),
    ("rsaquo", 8250),
    ("rsquo", 8217),
    ("sbquo", 8218),
    ("scaron", 353),
    ("sdot", 8901),
    ("sect", 167),
    ("shy", 173),
    ("sigma", 963),
    ("sigmaf", 962),
    ("sim", 8764),
    ("spades", 9824),
    ("sub", 8834),
    ("sube", 8838),
    ("sum", 8721),
    ("sup", 8835),
    ("sup1", 185),
    ("sup2", 178),
    ("sup3", 179),
    ("supe", 8839),
    ("szlig", 223),
    ("tau", 964),
    ("there4", 8756),
    ("theta", 952),
    ("thetasym", 977),
    ("thinsp", 8201),
    ("thorn", 254),
    ("tilde", 732),
    ("times", 215),
    ("trade", 8482),
    ("uArr", 8657),
    ("uacute", 250),
    ("uarr", 8593),
    ("ucirc", 251),
    ("ugrave", 249),
    ("uml", 168),
    ("upsih", 978),
    ("upsilon", 965),
    ("uuml", 252),
    ("weierp", 8472),
    ("xi", 958),
    ("yacute", 253),
    ("yen", 165),
    ("yuml", 255),
    ("zeta", 950),
    ("zwj", 8205),
    ("zwnj", 8204),
];

/// C: `htmlEntity` (utils.c:1103-1160) over the byte slice starting *after*
/// the `&`: numeric `#NNN;` / `#xHH;` references (with C's exact digit-count
/// caps and the `;` requirement) and named references through the entities
/// table ([`ENTITIES`]).
///
/// The `Option` only says whether the reference *ended* (C consumed it,
/// advancing past the `;`); a `0` value means C substituted nothing —
/// `html_entity_utf8` writes the bare `&` either way and skips `used` bytes.
/// The model holds one char per byte, so a char slice is a byte slice here.
pub(crate) fn html_entity_chars(s: &[char]) -> Option<(u32, usize)> {
    html_entity(&s.iter().map(|c| *c as u8).collect::<Vec<u8>>())
}

/// The numeric-reference decoding of the HTML-like label path: libexpat
/// emits *well-formed* UTF-8 for `&#NNN;`, so its single-byte bound is
/// inclusive — `&#127;` is the one byte `0x7F`, not htmlEntityUTF8's
/// two-byte overlong form.  (rich/html.rs's `push_utf8` models the same
/// boundary.)
pub(crate) fn push_code_point_xml(out: &mut String, v: u32) {
    if v <= 0x7F {
        out.push(v as u8 as char);
    } else if v <= 0x7FF {
        out.push((0xC0 | (v >> 6)) as u8 as char);
        out.push((0x80 | (v & 0x3F)) as u8 as char);
    } else if v <= 0xFFFF {
        out.push((0xE0 | (v >> 12)) as u8 as char);
        out.push((0x80 | ((v >> 6) & 0x3F)) as u8 as char);
        out.push((0x80 | (v & 0x3F)) as u8 as char);
    } else {
        // expat emits 4-byte UTF-8 for astral references
        out.push((0xF0 | (v >> 18)) as u8 as char);
        out.push((0x80 | ((v >> 12) & 0x3F)) as u8 as char);
        out.push((0x80 | ((v >> 6) & 0x3F)) as u8 as char);
        out.push((0x80 | (v & 0x3F)) as u8 as char);
    }
}

pub(crate) fn html_entity(s: &[u8]) -> Option<(u32, usize)> {
    if s.first() == Some(&b'#') {
        let hex = s.get(1) == Some(&b'x') || s.get(1) == Some(&b'X');
        let mut n: i32 = 0;
        let mut i = if hex { 2 } else { 1 };
        let mut terminated = false;
        while i < 8 {
            let byte = match s.get(i) {
                Some(&b) => b,
                None => break,
            };
            if byte == b';' {
                terminated = true;
                break;
            }
            if hex {
                let digit = match byte {
                    b'A'..=b'F' => byte - b'A' + 10,
                    b'a'..=b'f' => byte - b'a' + 10,
                    b'0'..=b'9' => byte - b'0',
                    _ => break,
                };
                n = n * 16 + digit as i32;
            } else if byte.is_ascii_digit() {
                n = n * 10 + (byte - b'0') as i32;
            } else {
                break;
            }
            i += 1;
        }
        if terminated {
            return Some((n as u32, i + 1));
        }
        return None;
    }
    // named form: C scans ENTITY_NAME_LENGTH_MAX (8) bytes for the `;`, so a
    // name of up to 7 bytes can match — `&thetasym;` (8) stays literal text
    let mut i = 0;
    while i < 8 {
        let byte = match s.get(i) {
            Some(&b) => b,
            None => break,
        };
        if byte == b';' {
            if i > 0
                && let Some(cp) = entity_value(&s[..i])
            {
                return Some((cp, i + 1));
            }
            return None;
        }
        i += 1;
    }
    None
}

/// The entities table lookup (C's `bsearch` over `entities`).
pub(crate) fn entity_value(name: &[u8]) -> Option<u32> {
    let name = std::str::from_utf8(name).ok()?;
    ENTITIES
        .binary_search_by(|(key, _)| (*key).as_bytes().cmp(name.as_bytes()))
        .ok()
        .map(|i| ENTITIES[i].1)
}

/// C: `htmlEntityUTF8` (utils.c:1183-1253) over the model's projected bytes:
/// UTF-8 sequences pass through, broken ones fall back to Latin-1
/// (`cvtAndAppend`, with C's once-per-graph warning that M0 drops), and
/// `&`-entities decode to their values.  This is what makes C's label widths
/// count the *converted* bytes.
pub fn html_entity_utf8(s: &str) -> Vec<u8> {
    html_entity_utf8_g(s, "")
}

/// [`html_entity_utf8`] with the graph name the two once-per-graph notices
/// name (`agnameof(g)`, utils.c:1218/:1249; an unnamed root prints C's
/// synthesized `%1`).
pub fn html_entity_utf8_g(s: &str, graph_name: &str) -> Vec<u8> {
    let warned_key = format!("utf8-notice:{graph_name}");
    let warn = |text: String| {
        if crate::common::graph_once(&warned_key) {
            crate::common::warn_stderr(&text);
        }
    };
    let s = project_latin1(s);
    let mut xb: Vec<u8> = Vec::with_capacity(s.len());
    let mut i = 0usize;
    while i < s.len() {
        let c = s[i];
        let uc: usize = if c < 0xC0 {
            0 // 0x01–0x7F, plus naked trail bytes 0x80–0xBF as themselves
        } else if c < 0xE0 {
            1
        } else if c < 0xF0 {
            2
        } else if c < 0xF8 {
            3
        } else {
            // C warns (codes > 4 bytes) and treats the byte as Latin-1
            // (utils.c:1216-1221)
            warn(format!(
                "UTF8 codes > 4 bytes are not currently supported (graph {graph_name}) - treated as Latin-1. Perhaps \"-Gcharset=latin1\" is needed?\n"
            ));
            usize::MAX
        };

        if uc == 0 && c == b'&' {
            if let Some((v, used)) = html_entity(&s[i + 1..]) {
                // `if (v)` (utils.c:1244): a *valueless* reference (`&#;`,
                // `&#x;`, `&#0;`) is consumed but substituted with nothing, so
                // the `&` itself lands in the output; a valued one replaces it
                if v == 0 {
                    xb.push(b'&');
                } else if v < 0x7F {
                    // cvtAndAppend: encode v as UTF-8 (1–3 bytes)
                    xb.push(v as u8);
                } else if v < 0x07FF {
                    xb.push(((v >> 6) | 0xC0) as u8);
                    xb.push(((v & 0x3F) | 0x80) as u8);
                } else {
                    xb.push(((v >> 12) | 0xE0) as u8);
                    xb.push((((v >> 6) & 0x3F) | 0x80) as u8);
                    xb.push(((v & 0x3F) | 0x80) as u8);
                }
                i += 1 + used;
                continue;
            }
            // no entity: the '&' is written as itself below
            xb.push(b'&');
            i += 1;
            continue;
        }

        // copy the whole UTF-8 character (lead + continuations, C pushes both);
        // a broken sequence falls back to Latin-1 for the lead byte
        if uc > 0 {
            let mut ok = uc != usize::MAX;
            let mut seq: Vec<u8> = vec![c];
            for k in 1..=uc.min(3) {
                match s.get(i + k) {
                    Some(&b) if (b & 0xC0) == 0x80 => {
                        seq.push(b);
                    }
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                xb.extend_from_slice(&seq);
                i += 1 + uc;
                continue;
            }
            // cvtAndAppend: Latin-1 byte → 2-byte UTF-8, with C's invalid-
            // sequence notice (utils.c:1247-1251) — C prints `uc + 1` for a
            // 2..4-byte sequence; the >4-byte lead already warned and
            // converted in its own branch (uc is the usize::MAX sentinel
            // here), so no second notice fires for it
            if uc != usize::MAX {
                warn(format!(
                    "Invalid {}-byte UTF8 found in input of graph {graph_name} - treated as Latin-1. Perhaps \"-Gcharset=latin1\" is needed?\n",
                    uc + 1
                ));
            }
            xb.extend_from_slice(&[0xC0 | (c >> 6), 0x80 | (c & 0x3F)]);
            i += 1;
            continue;
        }

        xb.push(c);
        i += 1;
    }
    xb
}

/// C: `make_simple_label` + `storeline` — split the text into justified spans
/// and measure each one.
fn make_simple_label(font: &FontInfo, text: &str, out: &mut TextLabel) {
    out.dimen = (0.0, 0.0);
    if text.is_empty() {
        return;
    }
    let bytes = text.as_bytes();
    let mut line: Vec<u8> = Vec::new();
    let mut i = 0usize;
    let store = |line: &Vec<u8>, just: char, out: &mut TextLabel| {
        let text = String::from_utf8_lossy(line).to_string();
        let mut span = Span {
            text: text.clone(),
            just,
            font: Font {
                name: font.name.clone(),
                size: font.size,
                flags: 0,
            },
            size: (0.0, 0.0),
            yoffset_layout: 0.0,
            yoffset_centerline: 0.0,
        };
        if !text.is_empty() {
            // the model holds the input one-char-per-byte (the CLI's Latin-1
            // projection), so C's `strlen` view of the label is the projected
            // byte sequence
            let bytes = project_latin1(&text);
            let measured = textspan_size_from_bytes(&bytes, &span.font);
            span.size = measured.size;
            span.yoffset_layout = measured.yoffset_layout;
            span.yoffset_centerline = measured.yoffset_centerline;
        } else {
            // C: `size.x = 0; span->size.y = size.y = (int)(fontsize*1.2)`
            span.size = (0.0, (font.size * LINESPACING) as i64 as f64);
        }
        out.dimen.0 = out.dimen.0.max(span.size.0);
        out.dimen.1 += span.size.1;
        out.spans.push(span);
    };
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\\' {
            match bytes.get(i + 1) {
                Some(&t) if t == b'n' || t == b'l' || t == b'r' => {
                    store(&line, t as char, out);
                    line.clear();
                    i += 2;
                    continue;
                }
                Some(&t) => {
                    line.push(t);
                    i += 2;
                    continue;
                }
                None => {
                    // C: `if (*p) p++;` — a trailing backslash copies nothing
                    i += 1;
                    continue;
                }
            }
        }
        if c == b'\n' {
            store(&line, 'n', out);
            line.clear();
            i += 1;
            continue;
        }
        line.push(c);
        i += 1;
    }
    if !line.is_empty() {
        store(&line, 'n', out);
    }
    out.space = out.dimen;
}


/// C: `common_init_edge`'s label (`make_label(e, str, …)` with the edge font
/// attributes).  Edge labels never take the record flag; `\E` expands to
/// `tail->head` — the port names are still unread when the label is made
/// (see below).
///
/// `main` is `ED_label(e)`'s text for the surfaces compiled after the main
/// label is assigned (xlabel/headlabel/taillabel, utils.c:524/:532/:538 —
/// labels.c:322-325 reads `l_str` from `ED_label`); `None` for the main
/// label itself, where `\L` survives and collapses to `L`.
pub fn make_edge_label(
    graph: &Graph,
    e: &crate::cgraph::model::Edge,
    font: &FontInfo,
    raw: &str,
    main: Option<&str>,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    make_edge_label_named(graph, e, font, raw, main, "label", diag)
}

/// [`make_edge_label`] for one of the edge's other label records
/// (`xlabel`/`headlabel`/`taillabel`): C hands each its own html flag
/// (`make_label(e, str, aghtmlstr(str), …)`, utils.c:519/:525/:533/:539), so
/// an html `headlabel` on an edge whose `label` is plain still sizes as html.
pub fn make_edge_label_named(
    graph: &Graph,
    e: &crate::cgraph::model::Edge,
    font: &FontInfo,
    raw: &str,
    main: Option<&str>,
    attr: &str,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    if raw.is_empty() {
        return out;
    }
    if e.attrs.is_html(attr) {
        out.html = true;
        out.text = raw.to_string();
        // C: make_label's html branch (labels.c:139-149) runs make_html_label
        // (htmltable.c:1888-1937) — parse, size against the label's font, and
        // record the dimen; a parse failure reverts to `tail->head` as a
        // plain label.  Without this the label node class2 builds for the
        // edge (class2.c:24-41) has no height and the ranks collapse.
        let env = super::html::Env {
            size: font.size,
            name: font.name.clone(),
            color: font.color.clone(),
            subst: super::html::SubstCtx::edge(
                &graph.name,
                &graph.node(e.tail).name,
                &graph.node(e.head).name,
                matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph),
            ),
        };
        match super::html::parse(raw, super::html::charset_to_str(graph), diag) {
            Some(mut parsed) => {
                let dimen = match &mut parsed {
                    super::html::Label::Txt(t) => {
                        super::html::size_html_txt(t, &env);
                        super::html::finish_txt_box(t)
                    }
                    super::html::Label::Tbl(t) => {
                        super::html::size_html_tbl(t, &env);
                        super::html::finish_tbl_box(
                            t,
                            super::html::get_pen_color(
                                e.attrs.get("pencolor"),
                                e.attrs.get("color"),
                            ),
                        )
                    }
                    super::html::Label::Img(_) => (0.0, 0.0),
                };
                out.html_label = Some(parsed);
                out.dimen = dimen;
                // htmltable.c:1940-1943 — a table label's text becomes the
                // literal `<TABLE>` (image-map titles, and any later `\L`)
                if matches!(out.html_label, Some(super::html::Label::Tbl(_))) {
                    out.text = "<TABLE>".to_string();
                }
                // make_label appends the continuation when make_html_label
                // returned non-zero — warnings included (labels.c:157-159)
                if diag.raised() {
                    diag.prev(&format!(
                        "in label of edge {} {} {}\n",
                        graph.node(e.tail).name,
                        if matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph) {
                            "->"
                        } else {
                            "--"
                        },
                        graph.node(e.head).name
                    ));
                }
            }
            None => {
                // the rv==3 fatal arm (htmltable.c:1886-1890): the label
                // keeps its raw text with html off and no spans — nothing is
                // drawn.  (The tail->head name revert that used to live here
                // is C's rv==2 no-expat branch, htmltable.c:1892-1918, whose
                // nameOf even spells the edge `tail head "->"` — unreachable
                // in the reference build.)
                out.html = false;
                out.text = raw.to_string();
                diag.prev(&format!(
                    "in label of edge {} {} {}\n",
                    graph.node(e.tail).name,
                    if matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph) {
                        "->"
                    } else {
                        "--"
                    },
                    graph.node(e.head).name
                ));
            }
        }
        return out;
    }
    let tail_name = graph.node(e.tail).name.clone();
    let head_name = graph.node(e.head).name.clone();
    // labels.c:311-318 — the prelude computes the root graph's name, the
    // tail's and the head's into pointers before any is copied, so a
    // fallback-derived slot reads the last fallback name computed (see
    // [`clobber_alias`])
    let alias = clobber_alias([&graph.name, &tail_name, &head_name]);
    fn pick<'a>(alias: Option<&'a str>, v: &'a str) -> &'a str {
        match alias {
            Some(w) if v.starts_with('%') => w,
            _ => v,
        }
    }
    let g_name = pick(alias, &graph.name).to_string();
    let tail_name = pick(alias, &tail_name).to_string();
    let head_name = pick(alias, &head_name).to_string();
    // C's `\E` reads `ED_tail_port(e).name`/`ED_head_port(e).name`, and
    // `common_init_edge` makes the label *before* `chkPort` fills those ports
    // (utils.c:519 vs 556/564) — the name pointers are still NULL there, so
    // `has_tp`/`has_hp` are false and an edge label's `\E` never carries the
    // ports (probed: `tailport="n:e" headport="s:w" label="\E"` prints
    // `a->b`, while the svg `<title>` — expanded at emit time — carries
    // `a:e->b:w`).
    let directed = matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph);
    let arrow = if directed { "->" } else { "--" };
    let e_str = format!("{}{}{}", tail_name, arrow, head_name);
    let converted = html_entity_utf8(&subst_edge(
        raw,
        &g_name,
        &tail_name,
        &head_name,
        &e_str,
        main,
    ));
    let text = converted.iter().map(|&b| b as char).collect::<String>();
    out.text.clone_from(&text);
    make_simple_label(font, &text, &mut out);
    out
}

/// `strdup_and_subst_obj0`'s AGEDGE case (labels.c:309-324): `t_str`/`h_str`
/// become the endpoint names, `g_str` the root graph name, and `n_str` keeps
/// its literal default.  `l_str` follows `tl = ED_label(e)` (:322-325):
/// `None` while the main label is made (`ED_label` is still NULL, so `\L`
/// stays `\L` and collapses to `L` in `make_simple_label`), `Some` for the
/// sublabels compiled afterwards.
fn subst_edge(
    s: &str,
    graph_name: &str,
    tail: &str,
    head: &str,
    e_str: &str,
    l_str: Option<&str>,
) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(graph_name),
                    'L' => match l_str {
                        Some(t) => out.push_str(t),
                        None => out.push_str("\\L"),
                    },
                    'E' => out.push_str(e_str),
                    'T' => out.push_str(tail),
                    'H' => out.push_str(head),
                    'N' => out.push_str("\\N"),
                    '\\' => out.push_str("\\\\"),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The graph-label font (`do_graph_label` reads the same three attributes off
/// the graph).  M0's nop corpus declares no graph label, but the graph-level
/// defaults are read through [`AttrCat::Graph`].  The root-graph form.
pub fn graph_font(graph: &Graph) -> FontInfo {
    graph_font_at(graph, &[])
}

/// [`graph_font`] at a subgraph's path — C reads `sg`'s own attributes
/// (`late_double(sg, agfindgraphattr(sg, …), …)`, input.c:852-857): a
/// cluster's `fontsize`/`fontname`/`fontcolor` win over the root's, whose
/// value is what the viewpath default carries (attr.c:264-292
/// `unviewsubgraphsattr` pins the ancestor's value into each subgraph's own
/// dict when the ancestor is re-set).
pub fn graph_font_at(graph: &Graph, path: &[usize]) -> FontInfo {
    let size = late_double_graph_at(graph, path, "fontsize", 14.0, 1.0);
    let name = match graph.attr(path, AttrCat::Graph, "fontname") {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => "Times-Roman".to_string(),
    };
    let color = match graph.attr(path, AttrCat::Graph, "fontcolor") {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => "black".to_string(),
    };
    FontInfo { size, name, color }
}

/// C: `late_double(g, attr, dflt, min)` (utils.c:56-70) over a graph
/// attribute — the state.rs twin is private there; this is the same shape.
fn late_double_graph_at(graph: &Graph, path: &[usize], name: &str, dflt: f64, min: f64) -> f64 {
    if graph.attr_def(path, AttrCat::Graph, name).is_none() {
        return dflt;
    }
    match graph.attr(path, AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match c_atof(raw) {
            Some(v) if v < min => min,
            Some(v) => v,
            None => dflt,
        },
        _ => dflt,
    }
}

/// `make_label(sg, str, aghtmlstr(str), false, fi…)` for a graph/cluster —
/// labels.c:110-183's AGRAPH case: the escape substitution sees the graph's
/// own name in `\G` (`\N`/`\L`/`\E`/`\T`/`\H` keep their literal defaults —
/// `GD_label(sg)` is still NULL mid-make), then the UTF-8 entity fold and
/// `make_simple_label`.  An HTML-like graph label parses and sizes (the same
/// calls the render path makes).
pub fn make_graph_label(
    graph: &Graph,
    font: &FontInfo,
    raw: &str,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    make_graph_label_at(graph, &[], raw, font, diag)
}

/// [`make_graph_label`] at a subgraph's path — `aghtmlstr(str)` is the bit of
/// the value `sg` itself holds (the lexer interns `<…>` with
/// `agstrdup_html`, scan.l:233; aghtmlstr reads the refstr flag,
/// refstr.c:440-448), and `\G` substitutes `agnameof(sg)` (labels.c:296).
pub fn make_graph_label_at(
    graph: &Graph,
    path: &[usize],
    raw: &str,
    font: &FontInfo,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    if raw.is_empty() {
        return out;
    }
    let sg = graph.subgraph(path);
    // the value's own html bit: the graph's own table first, then the
    // inherited default's bit (attr.c:178/:217 copy the flag with the value)
    let is_html = sg.attrs.own.is_html("label")
        || graph.attr_def(path, AttrCat::Graph, "label").is_some_and(|d| d.html);
    if is_html {
        out.html = true;
        match super::html::parse(raw, super::html::charset_to_str(graph), diag) {
            Some(mut parsed) => {
                let env = super::html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                    // the graph's own label: GD_label is not yet assigned at
                    // make_label time, so `\L` keeps its literal
                    subst: super::html::SubstCtx::graph(&sg.name),
                };
                let dimen = match &mut parsed {
                    super::html::Label::Txt(t) => {
                        super::html::size_html_txt(t, &env);
                        super::html::finish_txt_box(t)
                    }
                    super::html::Label::Tbl(t) => {
                        super::html::size_html_tbl(t, &env);
                        // `agget(sg, "pencolor")`/`"color"` (getPenColor)
                        super::html::finish_tbl_box(
                            t,
                            super::html::get_pen_color(
                                sg.attr(&[], AttrCat::Graph, "pencolor"),
                                sg.attr(&[], AttrCat::Graph, "color"),
                            ),
                        )
                    }
                    // an <IMG> body sizes through the usershape cache;
                    // [`size_image_cell`] owns the diagnostics
                    super::html::Label::Img(src) => super::html::size_image_cell(src, &env),
                };
                out.html_label = Some(parsed);
                out.dimen = dimen;
                // htmltable.c:1940-1943 — a table label's text becomes the
                // literal `<TABLE>` (image-map titles, and any later `\L`)
                if matches!(out.html_label, Some(super::html::Label::Tbl(_))) {
                    out.text = "<TABLE>".to_string();
                } else {
                    out.text = raw.to_string();
                }
                if diag.raised() {
                    diag.prev(&format!("in label of graph {}\n", sg.name));
                }
            }
            None => {
                // the rv==3 fatal arm (htmltable.c:1886-1890): raw text, html
                // off, zero spans — nothing drawn
                out.html = false;
                out.text = raw.to_string();
                diag.prev(&format!("in label of graph {}\n", sg.name));
            }
        }
        return out;
    }
    let substituted = subst_obj_graph_name(&sg.name, raw);
    let converted = html_entity_utf8(&substituted);
    let text = converted.iter().map(|&b| b as char).collect::<String>();
    out.text.clone_from(&text);
    make_simple_label(font, &text, &mut out);
    out
}

/// `strdup_and_subst_obj0`'s AGRAPH case (labels.c:295-301): `g_str` is the
/// graph's own name; `n_str`/`e_str`/`t_str`/`h_str` keep their literals, and
/// `l_str` too (`GD_label(obj)` is NULL while the record is being made).
/// [`subst_obj_graph`] over an explicit graph name (a cluster label's `\G`
/// sees the cluster's own name, labels.c:296).
fn subst_obj_graph_name(graph_name: &str, s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(graph_name),
                    // `\E` renders nothing for a graph object (no else in
                    // C's isEdge branch, labels.c:306-322)
                    'E' => {}
                    'L' | 'N' | 'T' | 'H' => {
                        out.push('\\');
                        out.push(next);
                    }
                    '\\' => out.push_str("\\\\"),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}
