//! plain-text output (`-Tplain`) — the port of `write_plain`
#![allow(
    clippy::while_let_loop,
    clippy::unnecessary_wraps,
    clippy::needless_range_loop,
    reason = "renderer transcribes C control flow literally (parse_reclbl / makeStraightEdges loops, miter bisector offsets)"
)]
use crate::cgraph::model::{AttrCat, Graph, GraphKind, NodeId};
use crate::common::textspan::{HTML_BF, HTML_IF, LINESPACING, estimate_text_width_1pt};
use crate::render::fmt::fmt_g;
use std::fmt::Write;
use std::io;
const POINTS_PER_INCH: f64 = 72.0;
const GAP: f64 = 4.0;
const SQRT2: f64 = std::f64::consts::SQRT_2;
const PI: f64 = std::f64::consts::PI;
const DEFAULT_COLOR: &str = "black";
const DEFAULT_FILL: &str = "lightgrey";
const DEFAULT_NODEWIDTH: f64 = 0.75;
const DEFAULT_NODEHEIGHT: f64 = 0.5;
const MIN_NODEWIDTH: f64 = 0.01;
const MIN_NODEHEIGHT: f64 = 0.01;
const DEFAULT_FONTSIZE: f64 = 14.0;
const MIN_FONTSIZE: f64 = 1.0;
const DEFAULT_FONTNAME: &str = "Times-Roman";
const DEFAULT_NODESHAPE: &str = "ellipse";
const DEFAULT_NODEPENWIDTH: f64 = 1.0;
const MIN_NODEPENWIDTH: f64 = 0.0;
const DEF_POINT: f64 = 0.05;
const MIN_POINT: f64 = 0.0003;
const DEFAULT_BORDER: f64 = 1.0;
const DEFAULT_CELLPADDING: f64 = 2.0;
const DEFAULT_CELLSPACING: f64 = 2.0;
const MILLIPOINT: f64 = 0.001;
const HW: f64 = 2.0;
const DEFAULT_NODESEP: f64 = 0.25;
const MIN_NODESEP: f64 = 0.02;
const IN_MAX: f64 = 2147483647.0;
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
fn ps2inch(v: f64) -> f64 {
    v / POINTS_PER_INCH
}
fn inch2ps(v: f64) -> f64 {
    v * POINTS_PER_INCH
}
fn dist2(p: Pt, q: Pt) -> f64 {
    let dx = p.x - q.x;
    let dy = p.y - q.y;
    dx * dx + dy * dy
}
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
    let mut text = &s[..end];
    while matches!(
        text.as_bytes().last(),
        Some(b'.' | b'e' | b'E' | b'+' | b'-')
    ) {
        text = &text[..text.len() - 1];
    }
    text.parse::<f64>().ok()
}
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
fn late_nnstring<'a>(value: Option<&'a str>, default: &'a str) -> &'a str {
    match value {
        Some(v) if !v.is_empty() => v,
        _ => default,
    }
}
fn canon_name(name: &str, html: bool) -> String {
    if html {
        format!("<{name}>")
    } else {
        agstrcanon(name)
    }
}
fn agstrcanon(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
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
    }
    out.push('"');
    if needs_quotes || (cnt == 1 && (chars[0] == '.' || chars[0] == '-')) {
        return out;
    }
    for tok in ["node", "edge", "strict", "graph", "digraph", "subgraph"] {
        if tok.eq_ignore_ascii_case(arg) {
            return out;
        }
    }
    arg.to_string()
}
fn is_escape(chars: &[char], i: usize) -> bool {
    if chars[i] != '\\' {
        return false;
    }
    matches!(
        chars.get(i + 1),
        Some('E' | 'G' | 'H' | 'L' | 'N' | 'T' | 'l' | 'n' | 'r' | '\\' | '"')
    )
}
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
fn printdouble(v: f64) -> String {
    fmt_g(v, 5)
}
fn printint(v: usize) -> String {
    v.to_string()
}
#[derive(Clone, Debug)]
struct Label {
    text: String,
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
enum ObjRef {
    Graph { name: String },
    Node { graph: String, name: String },
    Edge(Box<EdgeObjRef>),
}
impl ObjRef {
    fn graph_name(&self) -> &str {
        match self {
            ObjRef::Graph { name } => name,
            ObjRef::Node { graph, .. } => graph,
            ObjRef::Edge(e) => &e.graph,
        }
    }
}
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
        '\\' => "\\\\".to_string(),
        other => format!("\\{other}"),
    })
}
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
    let label = make_label(
        raw, html, false, fontsize, &fontname, &fontcolor, &obj, latin1,
    );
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
#[derive(Clone, Copy, Debug)]
struct PolygonDesc {
    regular: bool,
    peripheries: usize,
    sides: usize,
    orientation: f64,
    distortion: f64,
    skew: f64,
    size_gen: PolyGen,
}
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
fn builtin_polygon(name: &str) -> PolygonDesc {
    match name {
        "box" | "rect" | "rectangle" => desc(false, 1, 4, 0.0, 0.0, 0.0),
        "polygon" => desc(false, 1, 0, 0.0, 0.0, 0.0),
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
        "star" => desc_gen(false, 1, 10, 0.0, 0.0, 0.0, PolyGen::Star),
        "cylinder" => desc_gen(false, 1, 19, 0.0, 0.0, 0.0, PolyGen::Cylinder),
        _ => desc(false, 1, 0, 0.0, 0.0, 0.0),
    }
}
fn is_plain_shape(name: &str) -> bool {
    name == "plain"
}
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
struct PolyInfo {
    peripheries: usize,
    sides: usize,
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    fixedshape: bool,
    regular: bool,
    vertices: Vec<Pt>,
}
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
enum ShapeInfo {
    Poly(PolyInfo),
    Record(Box<Field>),
    Point(PolyInfo),
}
struct NodeGeom {
    id: NodeId,
    name: String,
    name_html: bool,
    pos: Pt,
    coord: Pt,
    width: f64,
    height: f64,
    outline_width: f64,
    outline_height: f64,
    lw: f64,
    rw: f64,
    ht: f64,
    label: Label,
    label_html: bool,
    xlabel: Option<Label>,
    shape: Shape,
    info: Option<ShapeInfo>,
    penwidth: f64,
    style: String,
    pencolor: String,
    fillcolor: String,
}
const BOTTOM: u8 = 1 << 0;
const RIGHT: u8 = 1 << 1;
const TOP: u8 = 1 << 2;
const LEFT: u8 = 1 << 3;
#[derive(Clone, Debug)]
struct Port {
    p: Pt,
    bp: Option<(Pt, Pt)>,
    side: u8,
    defined: bool,
    clip: bool,
    dyna: bool,
    name: String,
}
impl Default for Port {
    fn default() -> Port {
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
struct Bez {
    list: Vec<Pt>,
    sflag: bool,
    eflag: bool,
    sp: Pt,
    ep: Pt,
}
struct EdgeGeom {
    index: usize,
    tail: NodeId,
    head: NodeId,
    label: Option<Label>,
    xlabel: Option<Label>,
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
struct Model {
    nodes: Vec<NodeGeom>,
    edges: Vec<EdgeGeom>,
    bb_ll: Pt,
    bb_ur: Pt,
    clusters: Vec<(Vec<usize>, (Pt, Pt))>,
    cluster_labels: Vec<Option<(Label, u8)>>,
    glabel: Option<(Pt, Pt)>,
    glabel_set: bool,
    zoom: f64,
    node_live: Vec<bool>,
}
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
    let html = html && !raw.is_empty();
    let mut lbl = Label::new(fontname, fontsize, fontcolor);
    lbl.html = html;
    if is_record {
        lbl.text = raw.to_string();
        return lbl;
    }
    if html {
        lbl.text = raw.to_string();
        match make_html_label(&mut lbl) {
            Some(HtmlForm::Table) => lbl.text = "<TABLE>".to_string(),
            Some(HtmlForm::Text) => {}
            None => {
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
    lbl.text =
        crate::common::shape::text::convert_charset_with(&obj.graph_name(), latin1, &lbl.text)
            .iter()
            .map(|&b| b as char)
            .collect();
    make_simple_label(&mut lbl);
    lbl
}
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
const HTML_UL_FLAG: u32 = 1 << 2;
const HTML_SUP_FLAG: u32 = 1 << 3;
const HTML_SUB_FLAG: u32 = 1 << 4;
const HTML_S_FLAG: u32 = 1 << 5;
const HTML_OL_FLAG: u32 = 1 << 6;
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
struct HtmlSpan {
    items: Vec<HtmlItem>,
}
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
enum HtmlLabel {
    None,
    Txt(Vec<HtmlSpan>),
    Tbl(Box<HtmlTbl>),
}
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
                    crate::common::shape::text::push_code_point_xml(out, v);
                }
                *pos += 1 + used;
                continue;
            }
            out.push(c);
            *pos += 1;
        }
    }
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
            "width" => data.width = strtod_prefix(v).unwrap_or(0.0),
            "height" => data.height = strtod_prefix(v).unwrap_or(0.0),
            _ => {}
        }
    }
    data
}
fn size_html_txt(spans: &[HtmlSpan], env_size: f64, env_name: &str) -> (f64, f64) {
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
fn size_html_tbl(tbl: &mut HtmlTbl, env_size: f64, env_name: &str) {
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
        let _ = (col, colspan, box_ur);
        let _min_width: f64 = (0..*colspan).map(|j| tbl.widths[col + j]).sum();
        let _spacing = (*colspan - 1) as f64 * space;
    }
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
struct NodeAttrs<'a> {
    g: &'a Graph,
    id: NodeId,
}
impl<'a> NodeAttrs<'a> {
    fn get(&self, name: &str) -> Option<&str> {
        self.g.node_attr(self.id, name)
    }
}
fn usershape_imagesize(attrs: &NodeAttrs) -> Pt {
    let raw = late_nnstring(attrs.get("shape"), DEFAULT_NODESHAPE);
    let shape_name = crate::common::shape::effective_shape_name(attrs.g, attrs.id, raw);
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
fn quant(v: f64, q: f64) -> f64 {
    let r = (v / q + 0.5).floor() * q;
    if r < 0.0 { 0.0 } else { r }
}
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
    let mut dimen = n.label.dimen;
    if (dimen.x > 0.0 || dimen.y > 0.0) && !is_plain {
        let margin = attrs.get("margin").unwrap_or_default();
        if margin.is_empty() {
            dimen.x += 4.0 * GAP;
            dimen.y += 2.0 * GAP;
        } else {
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
    let quantum = late_double(attrs.get("quantum"), 0.0, 0.0);
    if quantum > 0.0 {
        let q = inch2ps(quantum);
        dimen.x = quant(dimen.x, q);
        dimen.y = quant(dimen.y, q);
    }
    let imagesize = usershape_imagesize(attrs);
    let mut bb = Pt::new(dimen.x.max(imagesize.x), dimen.y.max(imagesize.y));
    if sides <= 2 && (distortion != 0.0 || skew != 0.0) {
        sides = 120;
    }
    let labelloc = attrs.get("labelloc").unwrap_or_default();
    match labelloc.as_bytes().first() {
        Some(&b't') | Some(&b'b') => n.label.valign = labelloc.as_bytes()[0] as char,
        _ => n.label.valign = 'c',
    }
    let is_box = sides == 4 && (orientation % 90.0).abs() < 0.5 && distortion == 0.0 && skew == 0.0;
    if is_box {
    } else if d.size_gen != PolyGen::None {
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
        regular: true,
        vertices,
    }));
}
const HASTEXT: u32 = 1;
const HASPORT: u32 = 2;
const HASTABLE: u32 = 4;
const INTEXT: u32 = 8;
const INPORT: u32 = 16;
fn is_ctrl(c: char) -> bool {
    matches!(c, '{' | '}' | '|' | '<' | '>')
}
struct RecordParser {
    chars: Vec<char>,
    pos: usize,
}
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
                    let sub = self.parse_reclbl(
                        !lr, false, graph, name, fontname, fontsize, fontcolor, latin1,
                    )?;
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
                        } else if next == ' ' {
                            ishardspace = true;
                        } else {
                            buf.text.push('\\');
                            mode |= INTEXT | HASTEXT;
                        }
                        self.pos += 1;
                    }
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
fn record_init(n: &mut NodeGeom, attrs: &NodeAttrs, rankdir: u8, latin1: bool) -> io::Result<()> {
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
        None => match parse("\\N") {
            Some(info) => info,
            None => {
                return Err(io::Error::other(format!(
                    "bad label format {}",
                    n.label.text
                )));
            }
        },
    };
    finish_record(n, info, attrs);
    Ok(())
}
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
    n.height = ps2inch(info.size.y + 1.0);
    n.outline_width = n.width;
    n.outline_height = n.height;
    n.info = Some(ShapeInfo::Record(Box::new(info)));
}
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
fn resize_reclbl(f: &mut Field, sz: Pt, nojustify: bool) {
    let d = sz.sub(f.size);
    f.size = sz;
    if let Some(lp) = f.lp.as_mut().filter(|_| !nojustify) {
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
        let child = &mut f.fld[i];
        pos_reclbl(child, ul, sides & mask);
        if f.lr {
            ul.x += f.fld[i].size.x;
        } else {
            ul.y -= f.fld[i].size.y;
        }
    }
}
fn same_side(p0: Pt, p1: Pt, l0: Pt, l1: Pt) -> bool {
    let a = -(l1.y - l0.y);
    let b = l1.x - l0.x;
    let c = a * l0.x + b * l0.y;
    let s0 = a * p0.x + b * p0.y - c >= 0.0;
    let s1 = a * p1.x + b * p1.y - c >= 0.0;
    s0 == s1
}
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
fn poly_inside(ctx: &mut InsideCtx, n: &NodeGeom, p: Pt) -> bool {
    let Some(ShapeInfo::Poly(poly)) = n.info.as_ref() else {
        return false;
    };
    let sides = poly.sides;
    let vertices = &poly.vertices;
    let peripheries = poly.peripheries;
    if ctx.lastn != Some(n.id) {
        let (n_width, n_height, n_outline_width, n_outline_height, xsize, ysize) =
            if poly.fixedshape {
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
fn record_inside(field: &Field, n: &NodeGeom, p: Pt) -> bool {
    let ext = n.penwidth / 2.0;
    let ll = Pt::new(field.b_ll.x - ext, field.b_ll.y - ext);
    let ur = Pt::new(field.b_ur.x + ext, field.b_ur.y + ext);
    p.x > ll.x && p.x < ur.x && p.y > ll.y && p.y < ur.y
}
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
fn bezier(v: &[Pt; 4], t: f64, left: Option<&mut [Pt; 4]>, right: Option<&mut [Pt; 4]>) -> Pt {
    const DEGREE: usize = 3;
    let mut vtemp = [[Pt::default(); 4]; 4];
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
    let mut wrapped = |p: Pt| inside(ctx, p);
    bezier_clip(&mut c, left_inside, &mut wrapped);
    for i in 0..4 {
        curve[i] = c[i].add(coord);
    }
}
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
        crate::common::warn_stderr(w);
    }
    (sflag, eflag)
}
fn arrow_length(flag: u32, penwidth: f64, arrowsize: f64) -> f64 {
    crate::common::spline::arrow_length(penwidth, arrowsize, flag)
}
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
    sp[0] = bez.ep;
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
    sp[3] = bez.sp;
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
fn check_control_points(cp: &[Pt; 4]) -> bool {
    let dis1 = pt_to_line2(cp[0], cp[3], cp[1]);
    let dis2 = pt_to_line2(cp[0], cp[3], cp[2]);
    dis1 < HW * HW && dis2 < HW * HW
}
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
fn update_bb(bb: &mut (Pt, Pt), lp: &Label) {
    add_label_bb(bb, lp.pos, lp.dimen);
}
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
    let mut bez = Bez {
        list: vec![Pt::default(); pn],
        sflag: false,
        eflag: false,
        sp: Pt::default(),
        ep: Pt::default(),
    };
    let mut start = 0usize;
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
    while start + 4 < pn && ps[start].dist(ps[start + 3]) < MILLIPOINT {
        start += 3;
    }
    let mut end = pn.saturating_sub(4);
    while end > 0 && ps[end].dist(ps[end + 3]) < MILLIPOINT {
        end -= 3;
    }
    let (sflag, eflag) = arrow_flags(g, eidx);
    if sflag != 0 {
        let slen = arrow_length(sflag, e.penwidth, e.arrowsize);
        start = arrow_start_clip(ps, start, end, slen, &mut bez);
    }
    if eflag != 0 {
        let elen = arrow_length(eflag, e.penwidth, e.arrowsize);
        end = arrow_end_clip(ps, end, start, elen, &mut bez);
    }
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
        let cp3 = ps[i];
        update_bb_bz(bb, &[cp0, cp1, cp2, cp3]);
    }
    let e = &mut edges[eidx];
    bez.list = list;
    e.spl = Some(vec![bez]);
    Ok(())
}
fn nodesep(g: &Graph) -> f64 {
    inch2ps(late_double(
        g.attr(&[], AttrCat::Graph, "nodesep"),
        DEFAULT_NODESEP,
        MIN_NODESEP,
    ))
}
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
    let perp = Pt::new(dumb[0].y - dumb[3].y, dumb[3].x - dumb[0].x);
    let l_perp = perp.x.hypot(perp.y);
    let xstep = nodesep(g) as i64;
    let del = if dist2(dumb[0], dumb[3]) < MILLIPOINT * MILLIPOINT {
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
        let dumber = if edges[eidx].head == head {
            dumb
        } else {
            [dumb[3], dumb[2], dumb[1], dumb[0]]
        };
        let mut ps = dumber.to_vec();
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb)?;
        make_port_labels(g, &mut edges[eidx], bb);
    }
    Ok(())
}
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
        if let Some(lp) = &edges[eidx].label
            && lp.set
        {
            update_bb(bb, lp);
        }
    }
    Ok(())
}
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
    for &eidx in class {
        make_port_labels(g, &mut edges[eidx], bb);
    }
    Ok(())
}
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
    crate::common::c_unreachable("splines.c", 1277)
}
fn edge_midpoint(e: &EdgeGeom) -> Pt {
    let spl = e.spl.as_deref().expect("edgeMidpoint: no splines");
    let first = &spl[0];
    let p = if first.sflag { first.sp } else { first.list[0] };
    let last = &spl[spl.len() - 1];
    let q = if last.eflag {
        last.ep
    } else {
        last.list[last.list.len() - 1]
    };
    if dist2(p, q) < MILLIPOINT * MILLIPOINT {
        return p;
    }
    polyline_midpoint(spl)
}
fn edge_tailpoint(e: &EdgeGeom) -> Pt {
    let Some(spl) = e.spl.as_deref() else {
        return Pt::default();
    };
    let b = &spl[0];
    if b.sflag { b.sp } else { b.list[0] }
}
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
const PORT_LABEL_ANGLE: f64 = -25.0;
const PORT_LABEL_DISTANCE: f64 = 10.0;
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
    let angle = (pf.y - pe.y).atan2(pf.x - pe.x)
        + late_double(
            g.edge_attr(&[], e.index, "labelangle"),
            PORT_LABEL_ANGLE,
            -180.0,
        )
        .to_radians();
    let dist =
        PORT_LABEL_DISTANCE * late_double(g.edge_attr(&[], e.index, "labeldistance"), 1.0, 0.0);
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
fn make_port_labels(g: &Graph, e: &mut EdgeGeom, bb: &mut (Pt, Pt)) {
    let declared = |n: &str| g.attr_def(&[], AttrCat::Edge, n).is_some();
    if !declared("labelangle") && !declared("labeldistance") {
        return;
    }
    if e.head_label.as_ref().is_some_and(|l| !l.set)
        && place_portlabel(g, e, true)
        && let Some(l) = &e.head_label
    {
        update_bb(bb, l);
    }
    if e.tail_label.as_ref().is_some_and(|l| !l.set)
        && place_portlabel(g, e, false)
        && let Some(l) = &e.tail_label
    {
        update_bb(bb, l);
    }
}
struct XLabel {
    sz: Pt,
    pos: Pt,
    set: bool,
}
enum XTarget {
    NodeX(usize),
    EdgeLabel(usize),
    EdgeX(usize),
    TailLabel(usize),
    HeadLabel(usize),
}
struct XObject {
    pos: Pt,
    sz: Pt,
    lbl: Option<usize>,
}
fn center_pt(xlp: &XLabel) -> Pt {
    Pt::new(xlp.pos.x + xlp.sz.x / 2.0, xlp.pos.y + xlp.sz.y / 2.0)
}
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
fn compass_point(inside: &mut dyn FnMut(Pt) -> bool, y: f64, x: f64) -> Pt {
    let mut curve = [Pt::default(), Pt::default(), Pt::new(x, y), Pt::new(x, y)];
    bezier_clip(&mut curve, true, inside);
    curve[0]
}
fn compass_port(
    bp: Option<(Pt, Pt)>,
    node_box: (Pt, Pt),
    compass: &str,
    sides: u8,
    mut inside: Option<&mut dyn FnMut(Pt) -> bool>,
    maxv: f64,
) -> (Port, bool) {
    let (bll, bur) = bp.unwrap_or(node_box);
    let mut p = match bp {
        Some((ll, ur)) => Pt::new((ll.x + ur.x) / 2.0, (ll.y + ur.y) / 2.0),
        None => Pt::default(),
    };
    let ctr = p;
    let mut theta_set = false;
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
        port.p = match bp {
            Some((ll, ur)) => Pt::new((ll.x + ur.x) / 2.0, (ll.y + ur.y) / 2.0),
            None => Pt::default(),
        };
    }
    let _ = constrain;
    (port, unrecognized)
}
fn maxv_of(ll: Pt, ur: Pt) -> f64 {
    let _ = ll;
    ur.x.max(ur.y) * 4.0
}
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
            let node_box = (Pt::new(-n.lw, -n.ht / 2.0), Pt::new(n.lw, n.ht / 2.0));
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
fn closest_side(n: &NodeGeom, other: &NodeGeom, oldport: &Port) -> Option<&'static str> {
    const SIDE_PORT: [&str; 4] = ["s", "e", "n", "w"];
    let sides = oldport.side;
    if sides == 0 || sides == (TOP | BOTTOM | LEFT | RIGHT) {
        return None;
    }
    let (bll, bur) = oldport.bp?;
    let pt = n.coord;
    let opt = other.coord;
    let mut rv = None;
    let mut mind = 0.0f64;
    for i in 0..4usize {
        if sides & (1 << i) == 0 {
            continue;
        }
        let mut p = match i {
            0 => Pt::new((bll.x + bur.x) / 2.0, bll.y),
            1 => Pt::new(bur.x, (bll.y + bur.y) / 2.0),
            2 => Pt::new((bll.x + bur.x) / 2.0, bur.y),
            _ => Pt::new(bll.x, (bll.y + bur.y) / 2.0),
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
fn resolve_port(n: &NodeGeom, other: &NodeGeom, oldport: &Port) -> Port {
    let Some(compass) = closest_side(n, other, oldport) else {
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
pub(crate) fn edge_type(g: &Graph) -> io::Result<bool> {
    let Some(s) = g.attr(&[], AttrCat::Graph, "splines") else {
        return Ok(true);
    };
    if s.is_empty() {
        return Ok(false);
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
        return Ok(true);
    }
    Err(io::Error::other(
        "splines values other than \"line\" are not ported in this build",
    ))
}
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
    for (ll, ur) in clusters {
        bb.0.x = bb.0.x.min(ll.x);
        bb.0.y = bb.0.y.min(ll.y);
        bb.1.x = bb.1.x.max(ur.x);
        bb.1.y = bb.1.y.max(ur.y);
    }
    if let Some((pos, dimen)) = root_label {
        bb.0.x = bb.0.x.min(pos.x - dimen.x / 2.0);
        bb.0.y = bb.0.y.min(pos.y - dimen.y / 2.0);
        bb.1.x = bb.1.x.max(pos.x + dimen.x / 2.0);
        bb.1.y = bb.1.y.max(pos.y + dimen.y / 2.0);
    }
    bb
}
fn collect_cluster_rows(g: &Graph) -> Vec<(Vec<usize>, (Pt, Pt))> {
    crate::common::cluster::registered(g)
        .into_iter()
        .map(|(p, (ll, ur))| (p, (Pt::new(ll.0, ll.1), Pt::new(ur.0, ur.1))))
        .collect()
}
pub(crate) fn cluster_tree(paths: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); paths.len() + 1];
    for (i, p) in paths.iter().enumerate() {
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
fn equivalence_classes(edges: &[EdgeGeom]) -> Vec<Vec<usize>> {
    type EquivKey = (usize, u64, u64, usize, u64, u64);
    let mut classes: Vec<(EquivKey, Vec<usize>)> = Vec::new();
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
fn spline_edges(
    g: &Graph,
    nodes: &[NodeGeom],
    edges: &mut [EdgeGeom],
    bb: &mut (Pt, Pt),
    port_labels: bool,
) -> io::Result<()> {
    let classes = equivalence_classes(edges);
    let mut count = vec![0usize; edges.len()];
    let mut to_virt = vec![None::<usize>; edges.len()];
    for class in &classes {
        let leader = class[0];
        count[leader] = class.len();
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
    let mut walk: Vec<usize> = (0..edges.len()).collect();
    walk.sort_by_key(|&i| {
        let e = &edges[i];
        (e.tail, e.head, e.index)
    });
    for &i in &walk {
        if edges[i].spl.is_some() {
            if port_labels {
                make_port_labels(g, &mut edges[i], bb);
            }
            continue;
        }
        if count[i] == 0 {
            continue;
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
fn add_xlabels(model: &mut Model, g: &Graph, et_present: bool) -> io::Result<()> {
    let any_node_xlabel = model.nodes.iter().any(|n| n.xlabel.is_some());
    let any_edge_label = model.edges.iter().any(|e| {
        e.label.is_some() || e.xlabel.is_some() || e.head_label.is_some() || e.tail_label.is_some()
    });
    if !any_node_xlabel && !any_edge_label {
        return Ok(());
    }
    let have_edge = |e: &EdgeGeom| et_present && e.spl.is_some();
    let mut walk: Vec<usize> = (0..model.edges.len()).collect();
    walk.sort_by_key(|&i| {
        let e = &model.edges[i];
        (e.tail, e.head, e.index)
    });
    let mut out_edges_of: Vec<Vec<usize>> = vec![Vec::new(); model.nodes.len()];
    for &i in &walk {
        out_edges_of[model.edges[i].tail].push(i);
    }
    let mut objs: Vec<XObject> = Vec::new();
    let mut xls: Vec<XLabel> = Vec::new();
    let mut targets: Vec<XTarget> = Vec::new();
    let mut obj_bb = (Pt::new(f64::MAX, f64::MAX), Pt::new(-f64::MAX, -f64::MAX));
    let adjust = |bb: &mut (Pt, Pt), pos: Pt, sz: Pt| {
        bb.0.x = bb.0.x.min(pos.x);
        bb.0.y = bb.0.y.min(pos.y);
        bb.1.x = bb.1.x.max(pos.x + sz.x);
        bb.1.y = bb.1.y.max(pos.y + sz.y);
    };
    for n in model.nodes.iter() {
        let sz = Pt::new(inch2ps(n.width), inch2ps(n.height));
        let pos = Pt::new(n.coord.x - sz.x / 2.0, n.coord.y - sz.y / 2.0);
        adjust(&mut obj_bb, pos, sz);
        objs.push(XObject { pos, sz, lbl: None });
        let obji = objs.len() - 1;
        if let Some(xl) = &n.xlabel {
            if xl.set {
                let p = Pt::new(xl.pos.x - xl.dimen.x / 2.0, xl.pos.y - xl.dimen.y / 2.0);
                adjust(&mut obj_bb, p, xl.dimen);
                objs.push(XObject {
                    pos: p,
                    sz: xl.dimen,
                    lbl: None,
                });
            } else {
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
        return Ok(());
    }
    let candidate_order = hilbert_candidate_order(&objs, &xls, obj_bb)?;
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
fn gv_postprocess(
    model: &mut Model,
    g: &Graph,
    et_present: bool,
    glabel: &mut Option<(Label, u8)>,
) -> io::Result<()> {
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
    if label.set {
        debug_assert!(model.glabel.is_some());
        model.glabel_set = true;
        return Ok(());
    }
    let mut dimen = label.dimen;
    dimen.x += 4.0 * GAP;
    dimen.y += 2.0 * GAP;
    let (ll, ur) = crate::common::postproc::grow_bb_for_root_label(
        (
            (model.bb_ll.x, model.bb_ll.y),
            (model.bb_ur.x, model.bb_ur.y),
        ),
        (dimen.x, dimen.y),
        *bits,
    );
    model.bb_ll = Pt::new(ll.0, ll.1);
    model.bb_ur = Pt::new(ur.0, ur.1);
    let (px, py) = crate::common::postproc::place_root_label_pos(
        *bits,
        (
            (model.bb_ll.x, model.bb_ll.y),
            (model.bb_ur.x, model.bb_ur.y),
        ),
        (dimen.x, dimen.y),
    );
    let p = Pt::new(px, py);
    label.pos = p;
    label.set = true;
    model.glabel = Some((p, label.dimen));
    Ok(())
}
fn init_node(
    g: &Graph,
    id: NodeId,
    graph_name: &str,
    rankdir: u8,
    latin1: bool,
) -> io::Result<NodeGeom> {
    let node = g.node(id);
    let width = late_double(g.node_attr(id, "width"), DEFAULT_NODEWIDTH, MIN_NODEWIDTH);
    let height = late_double(
        g.node_attr(id, "height"),
        DEFAULT_NODEHEIGHT,
        MIN_NODEHEIGHT,
    );
    let shape_name = late_nnstring(g.node_attr(id, "shape"), DEFAULT_NODESHAPE).to_string();
    let shape_name = crate::common::shape::effective_shape_name(g, id, &shape_name).to_string();
    let shape = bind_shape(&shape_name);
    let fontsize = late_double(g.node_attr(id, "fontsize"), DEFAULT_FONTSIZE, MIN_FONTSIZE);
    let fontname = late_nnstring(g.node_attr(id, "fontname"), DEFAULT_FONTNAME).to_string();
    let fontcolor = late_nnstring(g.node_attr(id, "fontcolor"), DEFAULT_COLOR).to_string();
    let raw = g.node_attr(id, "label").unwrap_or("\\N");
    let html = node.attrs.is_html("label");
    let alias = crate::common::shape::text::clobber_alias([graph_name, node.name.as_str(), ""]);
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
    let label_html = label.html;
    let mut label = label;
    if label_html {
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
        ShapeKind::Epsf => {
            if let Some((_, (w, h))) = crate::common::epsf::quiet(g, id) {
                n.width = w / 72.0;
                n.height = h / 72.0;
            }
        }
    }
    let w = inch2ps(n.width);
    n.lw = w / 2.0;
    n.rw = w / 2.0;
    n.ht = inch2ps(n.height);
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
fn init_edge(
    g: &Graph,
    i: usize,
    nodes: &[NodeGeom],
    graph_name: &str,
    latin1: bool,
) -> io::Result<EdgeGeom> {
    let e = &g.subgraph(&[]).edges[i];
    let (tail, head) = (e.tail, e.head);
    let directed = g.kind == GraphKind::Digraph;
    let tail_raw = g.edge_attr(&[], i, "tailport").unwrap_or_default();
    let head_raw = g.edge_attr(&[], i, "headport").unwrap_or_default();
    let (tname, tcompass, _) = crate::common::shape::chk_port(tail_raw);
    let (hname, hcompass, _) = crate::common::shape::chk_port(head_raw);
    let fontsize = late_double(
        g.edge_attr(&[], i, "fontsize"),
        DEFAULT_FONTSIZE,
        MIN_FONTSIZE,
    );
    let fontname = late_nnstring(g.edge_attr(&[], i, "fontname"), DEFAULT_FONTNAME).to_string();
    let fontcolor = late_nnstring(g.edge_attr(&[], i, "fontcolor"), DEFAULT_COLOR).to_string();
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
    let l_text = label.as_ref().map(|l| l.text.as_str());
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
    let lfontsize = late_double(g.edge_attr(&[], i, "labelfontsize"), fontsize, MIN_FONTSIZE);
    let lfontname = late_nnstring(g.edge_attr(&[], i, "labelfontname"), &fontname).to_string();
    let lfontcolor = late_nnstring(g.edge_attr(&[], i, "labelfontcolor"), &fontcolor).to_string();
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
    if model.glabel_set
        && let Some((pos, _)) = model.glabel.as_mut()
    {
        *pos = pos.sub(ll);
    }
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
pub(crate) enum RatioKind {
    Value(f64),
    Fill,
    Expand,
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
            if xf < 1.0 || yf < 1.0 {
                if xf < yf {
                    (1.0, yf / xf)
                } else {
                    (xf / yf, 1.0)
                }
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
    if g.layout.nop_level > 1 {
        for e in model.edges.iter_mut() {
            if e.spl.is_none() {
                continue;
            }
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
    model.bb_ll.x *= xf;
    model.bb_ll.y *= yf;
    model.bb_ur.x *= xf;
    model.bb_ur.y *= yf;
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
fn adjust_nop_nodes(g: &Graph, nodes: &mut [NodeGeom], edges: &[EdgeGeom]) -> io::Result<bool> {
    use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
    use crate::layout::neato::poly::NodeShape;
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
                vertices: p.vertices[..p.sides].iter().map(|v| (v.x, v.y)).collect(),
                regular: p.regular,
                is_box_name: n.shape.name == "box",
                is_polygon_name: n.shape.name == "polygon",
                samplepoints,
            },
            (Some(ShapeInfo::Poly(p)), _) => round(p.regular),
            (Some(ShapeInfo::Point(p)), _) => round(p.regular),
            (None, _) => round(false),
        };
        rows.push(AdjustNode {
            pos: (n.pos.x, n.pos.y),
            width_in: n.width,
            height_in: n.height,
            shape,
            is_cluster: false,
            is_lnode: n.name.starts_with("|edgelabel|"),
        });
        positions.push((n.pos.x, n.pos.y));
    }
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
    let row_of: crate::common::fxhash::FxHashMap<usize, usize> =
        nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let mut prism_edges: Vec<(usize, usize, f64)> = Vec::new();
    let mut by_tail: Vec<Vec<usize>> = vec![Vec::new(); nodes.len().max(1)];
    for (i, e) in g.edges.iter().enumerate() {
        if let Some(&row) = row_of.get(&e.tail) {
            if row < by_tail.len() {
                by_tail[row].push(i);
            }
        }
    }
    for list in by_tail.iter_mut() {
        list.sort_by_key(|&i| (g.edges[i].head, i));
    }
    for (row, list) in by_tail.iter().enumerate() {
        for &i in list {
            if let Some(&hr) = row_of.get(&g.edges[i].head) {
                prism_edges.push((row, hr, adjust::prism_edge_weight(g, i)));
            }
        }
    }
    let overlap_shrink = adjust::map_bool(
        g.attr(&[], AttrCat::Graph, "overlap_shrink").unwrap_or(""),
        true,
    );
    let attr = AdjustAttrs {
        normalize: normalize.as_deref(),
        scale: scale.as_deref(),
        sep: sep.as_deref(),
        esep: esep.as_deref(),
        voro_margin: voro_margin.as_deref(),
        first_out_edge,
        has_edge: Some(&|a: usize, b: usize| {
            let (na, nb) = (nodes[a].id, nodes[b].id);
            g.find_edge(&[], na, nb, None).is_some()
                || (matches!(g.kind, crate::cgraph::model::GraphKind::Graph)
                    && g.find_edge(&[], nb, na, None).is_some())
        }),
        prism: Some(adjust::PrismInput {
            edges: &prism_edges,
            overlap_shrink,
        }),
    };
    let overlap = read("overlap");
    let mut diag: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let moved = adjust::adjust_nodes_scaled(
        g,
        &rows,
        &mut positions,
        overlap.as_deref(),
        &attr,
        &mut diag,
    )
    .map_err(|f| match f {
        crate::layout::LayoutFailure::UnimplementedFeature { feature, anchor } => io::Error::other(
            format!("{feature} is not implemented in this build ({anchor})"),
        ),
        other => io::Error::other(format!("{other:?}")),
    })?;
    for (level, text) in diag {
        match level {
            crate::layout::DiagLevel::Err => crate::common::err_stderr(&text),
            crate::layout::DiagLevel::Warn => crate::common::warn_stderr(&text),
            crate::layout::DiagLevel::Raw => crate::common::raw_stderr(&text),
        }
    }
    for (n, p) in nodes.iter_mut().zip(positions) {
        n.pos = Pt::new(p.0, p.1);
    }
    Ok(moved)
}
fn build(g: &Graph) -> io::Result<Model> {
    let graph_name = g.name.clone();
    let latin1 = crate::common::shape::html::charset_is_latin1(g);
    let mut glabel = make_graph_label(g, latin1);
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
    let placed_engine = g.layout.nop_level == 0 && g.layout.pos.len() == g.iter_nodes().count();
    if placed_engine || g.layout.pos.iter().any(|p| p.is_some()) {
        for (i, n) in model.nodes.iter_mut().enumerate() {
            let (x, y) = g.layout.pos.get(i).copied().flatten().unwrap_or((0.0, 0.0));
            n.coord = Pt { x, y };
        }
        for (i, e) in model.edges.iter_mut().enumerate() {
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
                            sp: Pt {
                                x: b.sp.0,
                                y: b.sp.1,
                            },
                            ep: Pt {
                                x: b.ep.0,
                                y: b.ep.1,
                            },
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
            x: g.layout.bb.1.0,
            y: g.layout.bb.1.1,
        };
        model.bb_ll = Pt {
            x: g.layout.bb.0.0,
            y: g.layout.bb.0.1,
        };
        apply_job_zoom(g, &mut model);
        return Ok(model);
    }
    let pos_of = |id: NodeId| -> Option<[f64; 2]> { g.layout.pos_attr.get(id).copied().flatten() };
    let failed = g
        .iter_nodes()
        .any(|(id, n)| pos_of(id).is_none() && !n.name.as_bytes().starts_with(b"cluster"));
    if failed {
        model.glabel = glabel.map(|(l, _)| (Pt::default(), l.dimen));
        return Ok(model);
    }
    let _ = rankdir;
    for (id, _) in g.iter_nodes() {
        if let Some(p) = pos_of(id) {
            model.nodes[id].pos = Pt::new(p[0] / POINTS_PER_INCH, p[1] / POINTS_PER_INCH);
        }
    }
    let did_adjust = adjust_nop_nodes(g, &mut model.nodes, &model.edges)?;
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
        if let Some(lp) = g.subgraph(path).attrs.own.get("lp")
            && let Some((x, y)) = crate::common::strconv::c_scan_lf_pair(lp)
        {
            label.pos = Pt::new(x, y);
            label.set = true;
        }
    }
    let clusters: Vec<(Pt, Pt)> = model.clusters.iter().map(|(_, bb)| *bb).collect();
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
        set_label(g, i, "lp", e.label.as_mut());
        set_label(g, i, "xlp", e.xlabel.as_mut());
        set_label(g, i, "head_lp", e.head_label.as_mut());
        set_label(g, i, "tail_lp", e.tail_label.as_mut());
    }
    let root_label = glabel
        .as_ref()
        .filter(|(l, _)| l.set)
        .map(|(l, _)| (l.pos, l.dimen));
    let bb = compute_bb(&model.nodes, &clusters, &model.edges, root_label);
    model.bb_ll = bb.0;
    model.bb_ur = bb.1;
    if !(model.bb_ll.x.is_finite()
        && model.bb_ll.y.is_finite()
        && model.bb_ur.x.is_finite()
        && model.bb_ur.y.is_finite())
    {
        return Err(io::Error::other(
            "the drawing extent is not finite (inf/nan in a pos attribute): C's page arithmetic is undefined there",
        ));
    }
    let translate = !mapbool(late_nnstring(
        g.attr(&[], AttrCat::Graph, "notranslate"),
        "false",
    ));
    if translate && (model.bb_ll.x != 0.0 || model.bb_ll.y != 0.0) {
        neato_translate_model(&mut model);
    }
    let did_shift = nop_set_aspect(g, &mut model);
    if did_adjust || did_shift {
        for e in model.edges.iter_mut() {
            e.spl = None;
        }
    }
    let pos_edges_all = !model.edges.is_empty() && model.edges.iter().all(|e| e.spl.is_some());
    for n in model.nodes.iter_mut() {
        n.coord = Pt::new(POINTS_PER_INCH * n.pos.x, POINTS_PER_INCH * n.pos.y);
    }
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
        spline_edges(g, &model.nodes, &mut model.edges, &mut bb, !pos_edges_all)?;
        model.bb_ll = bb.0;
        model.bb_ur = bb.1;
    }
    gv_postprocess(&mut model, g, et_present, &mut glabel)?;
    apply_job_zoom(g, &mut model);
    Ok(model)
}
fn apply_job_zoom(g: &Graph, model: &mut Model) {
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
fn write_plain(
    model: &Model,
    g: &Graph,
    w: &mut dyn io::Write,
    y_dir: impl Fn(f64) -> f64,
    ext: bool,
) -> io::Result<()> {
    put(w, "graph ")?;
    put(w, &printdouble(model.zoom))?;
    put(w, " ")?;
    put(w, &printdouble(ps2inch(model.bb_ur.x)))?;
    put(w, " ")?;
    put(w, &printdouble(ps2inch(model.bb_ur.y)))?;
    put(w, "\n")?;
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
            if ext
                && let Some(port) = g
                    .edge_attr(&[], e.index, "tailport")
                    .filter(|p| !p.is_empty())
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
                && let Some(port) = g
                    .edge_attr(&[], e.index, "headport")
                    .filter(|p| !p.is_empty())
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
pub fn render_plain(g: &Graph, w: &mut dyn io::Write, y_invert: bool, ext: bool) -> io::Result<()> {
    let mut model = build(g)?;
    for n in model.nodes.iter_mut() {
        n.style = late_nnstring(g.node_attr(n.id, "style"), "solid").to_string();
        n.pencolor = late_nnstring(g.node_attr(n.id, "color"), DEFAULT_COLOR).to_string();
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
    let y_off = model.bb_ur.y + model.bb_ll.y;
    write_plain(
        &model,
        g,
        w,
        |y: f64| {
            if y_invert { y_off - y } else { y }
        },
        ext,
    )
}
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
    g.layout.root_label_pos = model.glabel.map(|(pos, _)| (pos.x, pos.y));
    g.layout.root_label_dimen = model.glabel.map(|(_, dimen)| (dimen.x, dimen.y));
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
    if model.glabel.is_some() || model.cluster_labels.iter().any(|l| l.is_some()) {
        has |= m::has_labels::GRAPH_LABEL;
    }
    g.layout.has_labels = has;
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
    let y_off = g.layout.bb.1.1 + g.layout.bb.0.1;
    let y_dir = move |y: f64| if y_invert { y_off - y } else { y };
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
        let shape_name = late_nnstring(g.node_attr(id, "shape"), "ellipse");
        if shape_name == "record" {
            if let Some(rects) = g.layout.record_rects.get(id).cloned().flatten()
                && let Some((x, y)) = g.layout.pos[id]
            {
                let mut buf = String::new();
                for b in &rects {
                    let _ = write!(
                        buf,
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
            let poly = g.layout.polygon[id].clone().expect("checked");
            let (x, y) = g.layout.pos[id].unwrap_or((0.0, 0.0));
            let sides_out = if poly.sides < 3 {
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
                    let _ = write!(
                        buf,
                        "{} {}",
                        fmt_g(ps2inch(v.0), 5),
                        fmt_g(ps2inch(y_dir(v.1)), 5)
                    );
                } else {
                    let ang = i as f64 / sides_out as f64 * std::f64::consts::PI * 2.0;
                    let _ = write!(
                        buf,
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
    let n_edges = g.layout.splines.len();
    for e in 0..n_edges {
        if let Some(spl) = g.layout.splines.get(e).and_then(|s| s.as_ref()) {
            let mut buf = String::new();
            for (i, bz) in spl.list.iter().enumerate() {
                if i > 0 {
                    buf.push(';');
                }
                if bz.sflag != 0 {
                    let _ = write!(buf, "s,{},{} ", fmt_g(bz.sp.0, 5), fmt_g(y_dir(bz.sp.1), 5));
                }
                if bz.eflag != 0 {
                    let _ = write!(buf, "e,{},{} ", fmt_g(bz.ep.0, 5), fmt_g(y_dir(bz.ep.1), 5));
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
                .unwrap_or_else(|| {
                    panic!("rec_attach_bb: cluster path {path:?} missing from the layout rows")
                }),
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
        Some(i) => g.layout.clusters[i]
            .label_pos
            .zip(g.layout.clusters[i].label_dimen),
    };
    if let Some((lp, dimen)) = label {
        g.xset_attr(
            path,
            AttrCat::Graph,
            "lp",
            &format!("{},{}", fmt_g(lp.0, 5), fmt_g(y_dir(lp.1), 5)),
        );
        g.xset_attr(
            path,
            AttrCat::Graph,
            "lwidth",
            &format!("{}", fmt_f(ps2inch(dimen.0), 2)),
        );
        g.xset_attr(
            path,
            AttrCat::Graph,
            "lheight",
            &format!("{}", fmt_f(ps2inch(dimen.1), 2)),
        );
    }
    let slot = idx.map(|i| i + 1).unwrap_or(0);
    let children = cluster_children[slot].clone();
    for child in children {
        let path = g.layout.cluster_paths[child].clone();
        attach_bb(g, &path, cluster_children, y_dir);
    }
}
