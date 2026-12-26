//! plain-text output (`-Tplain`) — the port of `write_plain`
#![allow(
    clippy::while_let_loop,
    clippy::unnecessary_wraps,
    clippy::needless_range_loop,
    reason = "renderer transcribes C control flow literally (parse_reclbl / makeStraightEdges loops, miter bisector offsets)"
)]
use crate::cgraph::model::{AttrCat, Graph, GraphKind, NodeId};
use crate::render::fmt::fmt_g;
use std::fmt::Write;
use std::io;
const POINTS_PER_INCH: f64 = 72.0;
const GAP: f64 = 4.0;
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
const MILLIPOINT: f64 = 0.001;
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
    let chars: Vec<char> = arg.chars().collect_vec();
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
    dimen: Pt,
    pos: Pt,
    set: bool,
}
fn label_from_text(t: crate::common::shape::text::TextLabel) -> Label {
    Label {
        text: t.text,
        dimen: Pt::new(t.dimen.0, t.dimen.1),
        pos: Pt::new(t.pos.0, t.pos.1),
        set: t.set,
    }
}
fn font_info(
    fontsize: f64,
    fontname: &str,
    fontcolor: &str,
) -> crate::common::shape::text::FontInfo {
    crate::common::shape::text::FontInfo {
        size: fontsize,
        name: fontname.to_string(),
        color: fontcolor.to_string(),
    }
}
fn make_graph_like_label(
    g: &Graph,
    path: &[usize],
    raw: &str,
    font: &crate::common::shape::text::FontInfo,
    latin1: bool,
) -> Label {
    use crate::common::shape::{html, text};
    let sg = g.subgraph(path);
    let is_html = sg.attrs.own.is_html("label")
        || g.attr_def(path, AttrCat::Graph, "label")
            .is_some_and(|d| d.html);
    let tl = if is_html {
        let mut quiet = html::HtmlDiag::new(false);
        let tl = text::make_graph_label_at(g, path, raw, font, &mut quiet);
        if tl.html {
            tl
        } else {
            text::make_simple_text_label(font, &sg.name())
        }
    } else {
        let sub = text::subst_obj_graph(&sg.name(), None, raw, false);
        let conv = text::convert_charset_with(&sg.name(), latin1, &sub);
        let text = conv.iter().map_collect_string(|&b| b as char);
        text::make_simple_text_label(font, &text)
    };
    label_from_text(tl)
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
    let fontname = late_nnstring(g.attr(&[], AttrCat::Graph, "fontname"), DEFAULT_FONTNAME);
    let fontcolor = late_nnstring(g.attr(&[], AttrCat::Graph, "fontcolor"), DEFAULT_COLOR);
    let font = font_info(fontsize, fontname, fontcolor);
    let label = make_graph_like_label(g, &[], raw, &font, latin1);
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
    let label = make_graph_like_label(g, path, raw, &font, latin1);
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
#[derive(Clone, Copy, PartialEq)]
enum ShapeKind {
    Poly,
    Record,
    Point,
    Epsf,
}
struct Shape<'a> {
    name: &'a str,
    kind: ShapeKind,
}
enum ShapeInfo {
    Poly(crate::common::shape::PolyInfo),
    Record(Box<crate::common::shape::Field>),
    Point(crate::common::shape::PolyInfo),
}
struct NodeGeom<'a> {
    id: NodeId,
    name: &'a str,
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
    shape: Shape<'a>,
    info: Option<ShapeInfo>,
    penwidth: f64,
    style: &'a str,
    pencolor: &'a str,
    fillcolor: &'a str,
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
struct EdgeGeom<'a> {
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
    style: &'a str,
    color: &'a str,
}
struct Model<'a> {
    nodes: Vec<NodeGeom<'a>>,
    edges: Vec<EdgeGeom<'a>>,
    bb_ll: Pt,
    bb_ur: Pt,
    clusters: Vec<(Vec<usize>, (Pt, Pt))>,
    cluster_labels: Vec<Option<(Label, u8)>>,
    glabel: Option<(Pt, Pt)>,
    glabel_set: bool,
    zoom: f64,
    node_live: Vec<bool>,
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
fn poly_inside(ctx: &mut InsideCtx, n: &NodeGeom<'_>, p: Pt) -> bool {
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
                    bb.0.0 = bb.0.0.min(v.0);
                    bb.0.1 = bb.0.1.min(v.1);
                    bb.1.0 = bb.1.0.max(v.0);
                    bb.1.1 = bb.1.1.max(v.1);
                }
                let w = bb.1.0 - bb.0.0;
                let h = bb.1.1 - bb.0.1;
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
    let v = vertices[i + o];
    let q = Pt::new(v.0, v.1);
    let v = vertices[i1 + o];
    let r = Pt::new(v.0, v.1);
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
        let v = vertices[i + o];
        let q = Pt::new(v.0, v.1);
        let v = vertices[i1 + o];
        let r = Pt::new(v.0, v.1);
        if !same_side(p, origin, q, r) {
            ctx.last = i;
            return false;
        }
    }
    ctx.last = i;
    true
}
fn point_inside(ctx: &mut InsideCtx, n: &NodeGeom<'_>, p: Pt) -> bool {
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
    let radius = poly.vertices[ctx.outp + 1].0;
    if p.x.abs() > radius || p.y.abs() > radius {
        return false;
    }
    p.x.hypot(p.y) <= radius
}
fn record_inside(field: &crate::common::shape::Field, n: &NodeGeom<'_>, p: Pt) -> bool {
    let ext = n.penwidth / 2.0;
    let ll = Pt::new(field.b.0.0 - ext, field.b.0.1 - ext);
    let ur = Pt::new(field.b.1.0 + ext, field.b.1.1 + ext);
    p.x > ll.x && p.x < ur.x && p.y > ll.y && p.y < ur.y
}
fn node_inside(ctx: &mut InsideCtx, n: &NodeGeom<'_>, p: Pt) -> bool {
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
fn arrow_flags(g: &Graph, eidx: usize, quiet: bool) -> (u32, u32) {
    let attr = |name: &str| {
        let v = late_nnstring(g.edge_attr(&[], eidx, name), "");
        if v.is_empty() { None } else { Some(v) }
    };
    let ((sflag, eflag), warn) = crate::common::spline::arrow_flags_warned(
        g.kind() == GraphKind::Digraph,
        attr("dir"),
        attr("arrowhead"),
        attr("arrowtail"),
    );
    if !quiet && let Some(w) = warn.as_deref() {
        crate::common::warn_stderr(w);
    }
    (sflag, eflag)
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
fn spline_port(p: &Port) -> crate::common::shape::Port {
    crate::common::shape::Port {
        p: (p.p.x, p.p.y),
        theta: -1.0,
        bp: p.bp.map(|(ll, ur)| ((ll.x, ll.y), (ur.x, ur.y))),
        side: p.side,
        clip: p.clip,
        defined: p.defined,
        dyna: p.dyna,
        constrained: false,
        order: 0,
        name: None,
    }
}
fn node_dims(n: &NodeGeom<'_>) -> crate::common::shape::NodeDims {
    crate::common::shape::NodeDims {
        width: n.width,
        height: n.height,
        outline_width: n.outline_width,
        outline_height: n.outline_height,
        lw: n.lw,
        rw: n.rw,
        ht: n.ht,
        penwidth: n.penwidth,
        flipped: false,
    }
}
fn end_shape<'a>(
    n: &'a NodeGeom<'_>,
    dims: &'a crate::common::shape::NodeDims,
) -> crate::common::spline::EndShape<'a> {
    use crate::common::spline::EndShape;
    match n.shape.kind {
        ShapeKind::Poly | ShapeKind::Point => match n.info.as_ref() {
            Some(ShapeInfo::Poly(poly)) | Some(ShapeInfo::Point(poly)) => {
                EndShape::Poly(poly, dims, 0)
            }
            _ => EndShape::None,
        },
        ShapeKind::Record => match n.info.as_ref() {
            Some(ShapeInfo::Record(field)) => EndShape::Record(field, n.penwidth, 0),
            _ => EndShape::None,
        },
        ShapeKind::Epsf => EndShape::Epsf(dims, 0),
    }
}
fn clip_and_install(
    g: &Graph,
    nodes: &[NodeGeom<'_>],
    edges: &mut [EdgeGeom<'_>],
    eidx: usize,
    ps: &mut [Pt],
    bb: &mut (Pt, Pt),
    quiet_arrows: bool,
) -> io::Result<()> {
    let e = &edges[eidx];
    let tail = &nodes[e.tail];
    let head = &nodes[e.head];
    let tail_dims = node_dims(tail);
    let head_dims = node_dims(head);
    let tail_shape = end_shape(tail, &tail_dims);
    let head_shape = end_shape(head, &head_dims);
    let tail_port = spline_port(&e.tail_port);
    let head_port = spline_port(&e.head_port);
    let (sflag, eflag) = arrow_flags(g, eidx, quiet_arrows);
    let points: Vec<(f64, f64)> = ps.iter().map_collect(|p| (p.x, p.y));
    let mut common_bb = ((bb.0.x, bb.0.y), (bb.1.x, bb.1.y));
    let bz = crate::common::spline::clip_and_install(
        &points,
        &tail_shape,
        &head_shape,
        (tail.coord.x, tail.coord.y),
        (head.coord.x, head.coord.y),
        &tail_port,
        &head_port,
        sflag,
        eflag,
        e.penwidth,
        e.penwidth,
        e.arrowsize,
        e.arrowsize,
        &mut common_bb,
        false,
    );
    bb.0 = Pt::new(common_bb.0.0, common_bb.0.1);
    bb.1 = Pt::new(common_bb.1.0, common_bb.1.1);
    let e = &mut edges[eidx];
    e.spl = Some(vec![Bez {
        list: bz.list.iter().map_collect(|&(x, y)| Pt::new(x, y)),
        sflag: bz.sflag != 0,
        eflag: bz.eflag != 0,
        sp: Pt::new(bz.sp.0, bz.sp.1),
        ep: Pt::new(bz.ep.0, bz.ep.1),
    }]);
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
    nodes: &[NodeGeom<'_>],
    edges: &mut [EdgeGeom<'_>],
    class: &[usize],
    bb: &mut (Pt, Pt),
    quiet_arrows: bool,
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
        clip_and_install(g, nodes, edges, leader, &mut ps, bb, quiet_arrows)?;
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
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb, quiet_arrows)?;
        make_port_labels(g, &mut edges[eidx], bb);
    }
    Ok(())
}
fn self_right(
    g: &Graph,
    nodes: &[NodeGeom<'_>],
    edges: &mut [EdgeGeom<'_>],
    class: &[usize],
    tp: Pt,
    hp: Pt,
    bb: &mut (Pt, Pt),
    quiet_arrows: bool,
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
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb, quiet_arrows)?;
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
    nodes: &[NodeGeom<'_>],
    edges: &mut [EdgeGeom<'_>],
    class: &[usize],
    tp: Pt,
    hp: Pt,
    bb: &mut (Pt, Pt),
    quiet_arrows: bool,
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
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb, quiet_arrows)?;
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
    nodes: &[NodeGeom<'_>],
    edges: &mut [EdgeGeom<'_>],
    class: &[usize],
    tp: Pt,
    hp: Pt,
    bb: &mut (Pt, Pt),
    quiet_arrows: bool,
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
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb, quiet_arrows)?;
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
    nodes: &[NodeGeom<'_>],
    edges: &mut [EdgeGeom<'_>],
    class: &[usize],
    tp: Pt,
    hp: Pt,
    bb: &mut (Pt, Pt),
    quiet_arrows: bool,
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
        clip_and_install(g, nodes, edges, eidx, &mut ps, bb, quiet_arrows)?;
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
    nodes: &[NodeGeom<'_>],
    edges: &mut [EdgeGeom<'_>],
    class: &[usize],
    bb: &mut (Pt, Pt),
    quiet_arrows: bool,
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
        self_right(g, nodes, edges, class, tp, hp, bb, quiet_arrows)?;
    } else if (tail_port.side & 8) != 0 || (head_port.side & 8) != 0 {
        if (tail_port.side & 2) != 0 || (head_port.side & 2) != 0 {
            self_top(g, nodes, edges, class, tp, hp, bb, quiet_arrows)?;
        } else {
            self_left(g, nodes, edges, class, tp, hp, bb, quiet_arrows)?;
        }
    } else if (tail_port.side & 4) != 0 {
        self_top(g, nodes, edges, class, tp, hp, bb, quiet_arrows)?;
    } else {
        self_bottom(g, nodes, edges, class, tp, hp, bb, quiet_arrows)?;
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
fn edge_midpoint(e: &EdgeGeom<'_>) -> Pt {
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
fn edge_tailpoint(e: &EdgeGeom<'_>) -> Pt {
    let Some(spl) = e.spl.as_deref() else {
        return Pt::default();
    };
    let b = &spl[0];
    if b.sflag { b.sp } else { b.list[0] }
}
fn edge_headpoint(e: &EdgeGeom<'_>) -> Pt {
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
fn place_portlabel(g: &Graph, e: &mut EdgeGeom<'_>, head_p: bool) -> bool {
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
fn make_port_labels(g: &Graph, e: &mut EdgeGeom<'_>, bb: &mut (Pt, Pt)) {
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
    )> = objs.iter().map_collect(|o| {
        let lsz = o.lbl.map(|l| xls[l].sz).unwrap_or_default();
        ((o.pos.x, o.pos.y), (o.sz.x, o.sz.y), (lsz.x, lsz.y))
    });
    crate::common::xlabel::hilbert_candidate_order(&items, ((bb.0.x, bb.0.y), (bb.1.x, bb.1.y)))
}
fn map_rec_port<'a>(
    f: &'a crate::common::shape::Field,
    id: &str,
) -> Option<&'a crate::common::shape::Field> {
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
fn record_port(
    field: &crate::common::shape::Field,
    portname: &str,
    compass: Option<&str>,
) -> (Port, bool) {
    if portname.is_empty() {
        return (Port::default(), false);
    }
    match map_rec_port(field, portname) {
        None => compass_port(
            Some((
                Pt::new(field.b.0.0, field.b.0.1),
                Pt::new(field.b.1.0, field.b.1.1),
            )),
            (Pt::default(), Pt::default()),
            portname,
            field.sides,
            None,
            maxv_of(
                Pt::new(field.b.0.0, field.b.0.1),
                Pt::new(field.b.1.0, field.b.1.1),
            ),
        ),
        Some(subf) => compass_port(
            Some((
                Pt::new(subf.b.0.0, subf.b.0.1),
                Pt::new(subf.b.1.0, subf.b.1.1),
            )),
            (Pt::default(), Pt::default()),
            compass.unwrap_or("_"),
            subf.sides,
            None,
            1.0,
        ),
    }
}
fn node_port(n: &NodeGeom<'_>, portname: &str, compass: Option<&str>) -> (Port, bool) {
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
            if matches!(n.shape.name, "box" | "rect" | "rectangle") {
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
fn closest_side(n: &NodeGeom<'_>, other: &NodeGeom<'_>, oldport: &Port) -> Option<&'static str> {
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
fn resolve_port(n: &NodeGeom<'_>, other: &NodeGeom<'_>, oldport: &Port) -> Port {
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
    nodes: &[NodeGeom<'_>],
    clusters: &[(Pt, Pt)],
    edges: &[EdgeGeom<'_>],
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
        .map_collect(|(p, (ll, ur))| (p, (Pt::new(ll.0, ll.1), Pt::new(ur.0, ur.1))))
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
fn equivalence_classes(edges: &[EdgeGeom<'_>]) -> Vec<Vec<usize>> {
    type EquivKey = (usize, u64, u64, usize, u64, u64);
    let mut classes: Vec<(EquivKey, Vec<usize>)> = Vec::new();
    let mut singles: Vec<usize> = Vec::new();
    let mut walk: Vec<usize> = (0..edges.len()).collect_vec();
    crate::common::sort::sort_by_key(&mut walk, &mut |&i| {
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
        .collect_vec()
}
fn spline_edges(
    g: &Graph,
    nodes: &[NodeGeom<'_>],
    edges: &mut [EdgeGeom<'_>],
    bb: &mut (Pt, Pt),
    port_labels: bool,
    quiet_arrows: bool,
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
    let mut walk: Vec<usize> = (0..edges.len()).collect_vec();
    crate::common::sort::sort_by_key(&mut walk, &mut |&i| {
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
            make_self_edge(g, nodes, edges, &class, bb, quiet_arrows)?;
        } else {
            let class = chain_of(i);
            make_straight_edges(g, nodes, edges, &class, bb, quiet_arrows)?;
        }
    }
    Ok(())
}
fn add_xlabels(model: &mut Model<'_>, g: &Graph, et_present: bool) -> io::Result<()> {
    let any_node_xlabel = model.nodes.iter().any(|n| n.xlabel.is_some());
    let any_edge_label = model.edges.iter().any(|e| {
        e.label.is_some() || e.xlabel.is_some() || e.head_label.is_some() || e.tail_label.is_some()
    });
    if !any_node_xlabel && !any_edge_label {
        return Ok(());
    }
    let have_edge = |e: &EdgeGeom<'_>| et_present && e.spl.is_some();
    let mut walk: Vec<usize> = (0..model.edges.len()).collect_vec();
    crate::common::sort::sort_by_key(&mut walk, &mut |&i| {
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
    let paths: Vec<Vec<usize>> = model.clusters.iter().map_collect(|(p, _)| p.clone());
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
    let mut solver_objs: Vec<crate::common::xlabel::Obj> =
        objs.iter().map_collect(|o| crate::common::xlabel::Obj {
            pos: (o.pos.x, o.pos.y),
            sz: (o.sz.x, o.sz.y),
            lbl: o.lbl,
        });
    let mut solver_lbls: Vec<crate::common::xlabel::XLabel> =
        xls.iter().map_collect(|l| crate::common::xlabel::XLabel {
            pos: (l.pos.x, l.pos.y),
            sz: (l.sz.x, l.sz.y),
            set: l.set,
        });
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
    model: &mut Model<'_>,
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
fn node_style<'a>(g: &'a Graph, id: NodeId) -> &'a str {
    late_nnstring(g.node_attr(id, "style"), "solid")
}
fn node_pencolor<'a>(g: &'a Graph, id: NodeId) -> &'a str {
    late_nnstring(g.node_attr(id, "color"), DEFAULT_COLOR)
}
fn node_fillcolor<'a>(g: &'a Graph, id: NodeId) -> &'a str {
    let fill = g.node_attr(id, "fillcolor").unwrap_or_default();
    if fill.is_empty() {
        late_nnstring(g.node_attr(id, "color"), DEFAULT_FILL)
    } else {
        fill
    }
}
fn edge_style<'a>(g: &'a Graph, index: usize) -> &'a str {
    late_nnstring(g.edge_attr(&[], index, "style"), "solid")
}
fn edge_color<'a>(g: &'a Graph, index: usize) -> &'a str {
    late_nnstring(g.edge_attr(&[], index, "color"), DEFAULT_COLOR)
}
fn init_node<'a>(g: &'a Graph, id: NodeId) -> io::Result<NodeGeom<'a>> {
    use crate::common::shape::{self, ShapeBind, html, text};
    let node = g.node(id);
    let mut width = late_double(g.node_attr(id, "width"), DEFAULT_NODEWIDTH, MIN_NODEWIDTH);
    let mut height = late_double(
        g.node_attr(id, "height"),
        DEFAULT_NODEHEIGHT,
        MIN_NODEHEIGHT,
    );
    let raw_shape = late_nnstring(g.node_attr(id, "shape"), DEFAULT_NODESHAPE);
    let shape_name = shape::effective_shape_name(g, id, &raw_shape);
    let fontsize = late_double(g.node_attr(id, "fontsize"), DEFAULT_FONTSIZE, MIN_FONTSIZE);
    let fontname = late_nnstring(g.node_attr(id, "fontname"), DEFAULT_FONTNAME);
    let fontcolor = late_nnstring(g.node_attr(id, "fontcolor"), DEFAULT_COLOR);
    let font = font_info(fontsize, fontname, fontcolor);
    let raw = g.node_attr(id, "label").unwrap_or("\\N");
    let html_attr = node.attrs.is_html("label");
    let is_record = shape_name == "record" || shape_name == "Mrecord";
    let mut tlabel = if is_record {
        text::TextLabel {
            text: raw.to_string(),
            fontsize,
            fontname: font.name.clone(),
            fontcolor: font.color.clone(),
            html: html_attr && !raw.is_empty(),
            ..text::TextLabel::default()
        }
    } else if html_attr && !raw.is_empty() {
        let mut quiet = html::HtmlDiag::new(false);
        let tl = text::make_html_or_plain_label(g, id, &font, raw, true, None, &mut quiet);
        if tl.html {
            tl
        } else {
            text::make_simple_text_label(&font, g.node_name(id))
        }
    } else {
        text::make_plain_label(g, id, &font, raw, true, None)
    };
    let label_html = tlabel.html;
    if label_html {
        tlabel.text = raw.to_string();
    }
    let mut outline_width = width;
    let mut outline_height = height;
    let mut info = None;
    let kind = match if is_record {
        None
    } else {
        shape::bind_shape(&shape_name)
    } {
        None => {
            let (w, h, root, _bad) = shape::init_record(g, id, &tlabel, &tlabel.text);
            width = w;
            height = h;
            outline_width = width;
            outline_height = height;
            info = Some(ShapeInfo::Record(Box::new(root)));
            ShapeKind::Record
        }
        Some(ShapeBind::Epsf) => {
            if let Some((_, (w, h))) = crate::common::epsf::quiet(g, id) {
                width = w / 72.0;
                height = h / 72.0;
            }
            ShapeKind::Epsf
        }
        Some(ShapeBind::GeometryOnly("point", ..)) => {
            let poly = shape::point_init(g, id);
            width = poly.final_width;
            height = poly.final_height;
            outline_width = poly.outline.0 / 72.0;
            outline_height = poly.outline.1 / 72.0;
            info = Some(ShapeInfo::Point(poly));
            ShapeKind::Point
        }
        Some(ShapeBind::GeometryOnly(name @ ("star" | "cylinder"), template, desc)) => {
            let (poly, space) =
                shape::poly_init_desc_quiet(g, id, &template, desc, &tlabel, width, height);
            let _ = name;
            tlabel.space = space;
            width = poly.final_width;
            height = poly.final_height;
            outline_width = poly.outline.0 / 72.0;
            outline_height = poly.outline.1 / 72.0;
            info = Some(ShapeInfo::Poly(poly));
            ShapeKind::Poly
        }
        Some(ShapeBind::GeometryOnly(..)) => {
            let template = shape::bind_box_template();
            let (poly, space) = shape::poly_init_quiet(g, id, &template, &tlabel, width, height);
            tlabel.space = space;
            width = poly.final_width;
            height = poly.final_height;
            outline_width = poly.outline.0 / 72.0;
            outline_height = poly.outline.1 / 72.0;
            info = Some(ShapeInfo::Poly(poly));
            ShapeKind::Poly
        }
        Some(ShapeBind::Matched(_, template)) => {
            let (poly, space) = shape::poly_init_quiet(g, id, &template, &tlabel, width, height);
            tlabel.space = space;
            width = poly.final_width;
            height = poly.final_height;
            outline_width = poly.outline.0 / 72.0;
            outline_height = poly.outline.1 / 72.0;
            info = Some(ShapeInfo::Poly(poly));
            ShapeKind::Poly
        }
        Some(ShapeBind::Unknown) => {
            let template = match shape::bind_shape("polygon") {
                Some(ShapeBind::Matched(_, template)) => template,
                _ => shape::bind_box_template(),
            };
            let (poly, space) = shape::poly_init_quiet(g, id, &template, &tlabel, width, height);
            tlabel.space = space;
            width = poly.final_width;
            height = poly.final_height;
            outline_width = poly.outline.0 / 72.0;
            outline_height = poly.outline.1 / 72.0;
            info = Some(ShapeInfo::Poly(poly));
            ShapeKind::Poly
        }
    };
    let w = inch2ps(width);
    let mut n = NodeGeom {
        id,
        name: g.node_name(id),
        name_html: g.node_html(id),
        pos: Pt::default(),
        coord: Pt::default(),
        width,
        height,
        outline_width,
        outline_height,
        lw: w / 2.0,
        rw: w / 2.0,
        ht: inch2ps(height),
        label: label_from_text(tlabel),
        label_html,
        xlabel: None,
        shape: Shape {
            name: shape_name,
            kind,
        },
        info,
        penwidth: if matches!(kind, ShapeKind::Poly | ShapeKind::Point) {
            shape::node_penwidth(g, id)
        } else {
            DEFAULT_NODEPENWIDTH
        },
        style: node_style(g, id),
        pencolor: node_pencolor(g, id),
        fillcolor: node_fillcolor(g, id),
    };
    if let Some(xl) = g.node_attr(id, "xlabel").filter(|s| !s.is_empty()) {
        let mut quiet = html::HtmlDiag::new(false);
        let tl = text::make_node_xlabel(g, id, &font, xl, Some(&n.label.text), &mut quiet);
        let l = if node.attrs.is_html("xlabel") && !tl.html {
            text::make_simple_text_label(&font, g.node_name(id))
        } else {
            tl
        };
        n.xlabel = Some(label_from_text(l));
    }
    Ok(n)
}
fn init_edge<'a>(g: &'a Graph, i: usize, nodes: &[NodeGeom<'a>]) -> io::Result<EdgeGeom<'a>> {
    use crate::common::shape::{html, text};
    let e = &g.subgraph(&[]).edges[i];
    let (tail, head) = (e.tail, e.head);
    let directed = g.kind() == GraphKind::Digraph;
    let tail_raw = g.edge_attr(&[], i, "tailport").unwrap_or_default();
    let head_raw = g.edge_attr(&[], i, "headport").unwrap_or_default();
    let (tname, tcompass, _) = crate::common::shape::chk_port(tail_raw);
    let (hname, hcompass, _) = crate::common::shape::chk_port(head_raw);
    let raw_label = g.edge_attr(&[], i, "label").filter(|raw| !raw.is_empty());
    let raw_xlabel = g.edge_attr(&[], i, "xlabel").filter(|raw| !raw.is_empty());
    let raw_head = g
        .edge_attr(&[], i, "headlabel")
        .filter(|raw| !raw.is_empty());
    let raw_tail = g
        .edge_attr(&[], i, "taillabel")
        .filter(|raw| !raw.is_empty());
    let has_exterior = raw_head.is_some() || raw_tail.is_some();
    let font = (raw_label.is_some() || raw_xlabel.is_some() || has_exterior).then(|| {
        let fontsize = late_double(
            g.edge_attr(&[], i, "fontsize"),
            DEFAULT_FONTSIZE,
            MIN_FONTSIZE,
        );
        font_info(
            fontsize,
            late_nnstring(g.edge_attr(&[], i, "fontname"), DEFAULT_FONTNAME),
            late_nnstring(g.edge_attr(&[], i, "fontcolor"), DEFAULT_COLOR),
        )
    });
    let mk = |raw: &str,
              attr: &str,
              font: &crate::common::shape::text::FontInfo,
              main: Option<&str>|
     -> Label {
        let mut quiet = html::HtmlDiag::new(false);
        let tl = text::make_edge_label_named(g, e, font, raw, main, attr, &mut quiet);
        let tl = if e.attrs.is_html(attr) && !raw.is_empty() && !tl.html {
            let arrow = if directed { "->" } else { "--" };
            let name = format!("{}{arrow}{}", nodes[tail].name, nodes[head].name);
            text::make_simple_text_label(font, &name)
        } else {
            tl
        };
        label_from_text(tl)
    };
    let label = raw_label.map(|raw| mk(raw, "label", font.as_ref().expect("edge font"), None));
    let l_text = label.as_ref().map(|l| l.text.as_str());
    let xlabel = raw_xlabel.map(|raw| mk(raw, "xlabel", font.as_ref().expect("edge font"), l_text));
    let lfont = has_exterior.then(|| {
        let font = font.as_ref().expect("edge font");
        font_info(
            late_double(
                g.edge_attr(&[], i, "labelfontsize"),
                font.size,
                MIN_FONTSIZE,
            ),
            late_nnstring(g.edge_attr(&[], i, "labelfontname"), &font.name),
            late_nnstring(g.edge_attr(&[], i, "labelfontcolor"), &font.color),
        )
    });
    let head_label = raw_head.map(|raw| {
        mk(
            raw,
            "headlabel",
            lfont.as_ref().expect("edge label font"),
            l_text,
        )
    });
    let tail_label = raw_tail.map(|raw| {
        mk(
            raw,
            "taillabel",
            lfont.as_ref().expect("edge label font"),
            l_text,
        )
    });
    let (tail_port, _) = node_port(&nodes[tail], tname, tcompass);
    let (head_port, _) = node_port(&nodes[head], hname, hcompass);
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
        style: edge_style(g, i),
        color: edge_color(g, i),
    })
}
fn neato_translate_model(model: &mut Model<'_>) {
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
fn nop_set_aspect(g: &Graph, model: &mut Model<'_>) -> bool {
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
fn adjust_nop_nodes(
    g: &Graph,
    nodes: &mut [NodeGeom<'_>],
    edges: &[EdgeGeom<'_>],
) -> io::Result<bool> {
    use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
    use crate::layout::neato::poly::NodeShape;
    if g.layout.nop_level != 1 || nodes.len() < 2 {
        return Ok(false);
    }
    let mut rows: Vec<AdjustNode> = Vec::with_capacity(nodes.len());
    let mut positions: Vec<(f64, f64)> = Vec::with_capacity(nodes.len());
    for n in nodes.iter() {
        let samplepoints = g
            .node_attr(n.id, "samplepoints")
            .and_then(crate::common::strconv::c_strtol)
            .map(|v| v as i64);
        let round = |regular: bool| NodeShape::Round {
            width_in: n.width,
            height_in: n.height,
            samplepoints,
            regular,
        };
        let shape = match (&n.info, n.shape.kind) {
            (Some(ShapeInfo::Record(f)), _) => NodeShape::Record { b: f.b },
            (Some(ShapeInfo::Poly(p)), _) if p.sides >= 3 => NodeShape::Polygon {
                vertices: p.vertices[..p.sides].to_vec(),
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
        crate::common::sort::sort_by_key(&mut *list, &mut |&i| (g.edges[i].head, i));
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
                || (matches!(g.kind(), crate::cgraph::model::GraphKind::Graph)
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
fn track_model_copies<'a>(model: Model<'a>) -> Model<'a> {
    crate::ir_path::note_plain_element_copies(model.nodes.len() + model.edges.len());
    model
}
fn build<'a>(g: &'a Graph, pad: f64, quiet_arrows: bool) -> io::Result<Model<'a>> {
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
        nodes.push(init_node(g, id)?);
    }
    let mut edges = Vec::new();
    for i in 0..g.subgraph(&[]).edges.len() {
        edges.push(init_edge(g, i, &nodes)?);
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
                e.spl = Some(spl.list.iter().map_collect(|b| Bez {
                    list: b.list.iter().map(|p| Pt { x: p.0, y: p.1 }).collect_vec(),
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
                }));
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
        apply_job_zoom(g, &mut model, pad);
        return Ok(track_model_copies(model));
    }
    let pos_of = |id: NodeId| -> Option<[f64; 2]> { g.layout.pos_attr.get(id).copied().flatten() };
    let failed = g
        .iter_nodes()
        .any(|(id, _)| pos_of(id).is_none() && !g.node_name(id).as_bytes().starts_with(b"cluster"));
    if failed {
        model.glabel = glabel.map(|(l, _)| (Pt::default(), l.dimen));
        return Ok(track_model_copies(model));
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
        .map_collect(|(path, _)| make_cluster_label(g, path, latin1));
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
    let clusters: Vec<(Pt, Pt)> = model.clusters.iter().map_collect(|(_, bb)| *bb);
    for (i, e) in model.edges.iter_mut().enumerate() {
        let Some(spl) = g.layout.splines.get(i).and_then(|s| s.as_ref()) else {
            continue;
        };
        e.spl = Some(spl.list.iter().map_collect(|b| Bez {
            list: b.list.iter().map(|p| Pt::new(p.0, p.1)).collect_vec(),
            sflag: b.sflag != 0,
            eflag: b.eflag != 0,
            sp: Pt::new(b.sp.0, b.sp.1),
            ep: Pt::new(b.ep.0, b.ep.1),
        }));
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
            .map_collect(|e| (e.tail_port.clone(), e.head_port.clone()));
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
            quiet_arrows,
        )?;
        model.bb_ll = bb.0;
        model.bb_ur = bb.1;
    }
    gv_postprocess(&mut model, g, et_present, &mut glabel)?;
    apply_job_zoom(g, &mut model, pad);
    Ok(track_model_copies(model))
}
fn apply_job_zoom(g: &Graph, model: &mut Model<'_>, pad: f64) {
    let pad = crate::rich::init_job_pad(g, pad);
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
fn format_plain_node(n: &NodeGeom<'_>, y_dir: &(impl Fn(f64) -> f64 + Sync)) -> String {
    let mut s = String::new();
    s.push_str("node ");
    s.push_str(&canon_name(&n.name, n.name_html));
    s.push(' ');
    s.push_str(&printdouble(ps2inch(n.coord.x)));
    s.push(' ');
    s.push_str(&printdouble(ps2inch(y_dir(n.coord.y))));
    s.push(' ');
    s.push_str(&printdouble(n.width));
    s.push(' ');
    s.push_str(&printdouble(n.height));
    s.push(' ');
    if n.label_html {
        s.push('<');
        s.push_str(&n.label.text);
        s.push('>');
    } else {
        s.push_str(&agstrcanon(&n.label.text));
    }
    s.push(' ');
    s.push_str(n.style);
    s.push(' ');
    s.push_str(&n.shape.name);
    s.push(' ');
    s.push_str(n.pencolor);
    s.push(' ');
    s.push_str(n.fillcolor);
    s.push('\n');
    s
}

fn format_plain_edge(
    e: &EdgeGeom<'_>,
    nodes: &[NodeGeom<'_>],
    tail_port: Option<&str>,
    head_port: Option<&str>,
    y_dir: &(impl Fn(f64) -> f64 + Sync),
) -> String {
    let mut s = String::new();
    if let Some(spl) = &e.spl {
        let spline_points: usize = spl.iter().map(|b| b.list.len()).sum();
        s.push_str("edge ");
        s.push_str(&canon_name(&nodes[e.tail].name, nodes[e.tail].name_html));
        if let Some(port) = tail_port {
            s.push(':');
            s.push_str(port);
        }
        s.push(' ');
        s.push_str(&canon_name(&nodes[e.head].name, nodes[e.head].name_html));
        if let Some(port) = head_port {
            s.push(':');
            s.push_str(port);
        }
        s.push(' ');
        s.push_str(&printint(spline_points));
        for bz in spl {
            for p in &bz.list {
                s.push(' ');
                s.push_str(&printdouble(ps2inch(p.x)));
                s.push(' ');
                s.push_str(&printdouble(ps2inch(y_dir(p.y))));
            }
        }
    }
    if let Some(l) = &e.label {
        s.push(' ');
        s.push_str(&agstrcanon(&l.text));
        s.push(' ');
        s.push_str(&printdouble(ps2inch(l.pos.x)));
        s.push(' ');
        s.push_str(&printdouble(ps2inch(y_dir(l.pos.y))));
    }
    s.push(' ');
    s.push_str(e.style);
    s.push(' ');
    s.push_str(e.color);
    s.push('\n');
    s
}

fn write_plain(
    model: &Model<'_>,
    g: &Graph,
    w: &mut dyn io::Write,
    y_dir: impl Fn(f64) -> f64 + Sync,
    ext: bool,
) -> io::Result<()> {
    put(w, "graph ")?;
    put(w, &printdouble(model.zoom))?;
    put(w, " ")?;
    put(w, &printdouble(ps2inch(model.bb_ur.x)))?;
    put(w, " ")?;
    put(w, &printdouble(ps2inch(model.bb_ur.y)))?;
    put(w, "\n")?;
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    {
        let lines = crate::common::datapar::par_map_exact(&model.nodes, |id, n| {
            if !model.node_live.get(id).copied().unwrap_or(true) {
                return None;
            }
            Some(format_plain_node(n, &y_dir))
        });
        for line in lines.into_iter().flatten() {
            put(w, &line)?;
        }
    }
    #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
    for (id, n) in model.nodes.iter().enumerate() {
        if !model.node_live.get(id).copied().unwrap_or(true) {
            continue;
        }
        put(w, &format_plain_node(n, &y_dir))?;
    }
    let mut walk: Vec<usize> = (0..model.edges.len()).collect_vec();
    crate::common::sort::sort_by_key(&mut walk, &mut |&i| {
        let e = &model.edges[i];
        (e.tail, e.head, e.index)
    });
    let tail_ports: Vec<Option<String>> = if ext {
        model
            .edges
            .iter()
            .map(|e| {
                g.edge_attr(&[], e.index, "tailport")
                    .filter(|p| !p.is_empty())
                    .map(agstrcanon)
            })
            .collect()
    } else {
        vec![None; model.edges.len()]
    };
    let head_ports: Vec<Option<String>> = if ext {
        model
            .edges
            .iter()
            .map(|e| {
                g.edge_attr(&[], e.index, "headport")
                    .filter(|p| !p.is_empty())
                    .map(agstrcanon)
            })
            .collect()
    } else {
        vec![None; model.edges.len()]
    };
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    {
        let lines = crate::common::datapar::par_map_exact(&walk, |_, &i| {
            format_plain_edge(
                &model.edges[i],
                &model.nodes,
                tail_ports[i].as_deref(),
                head_ports[i].as_deref(),
                &y_dir,
            )
        });
        for line in lines {
            put(w, &line)?;
        }
    }
    #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
    for &i in &walk {
        put(
            w,
            &format_plain_edge(
                &model.edges[i],
                &model.nodes,
                tail_ports[i].as_deref(),
                head_ports[i].as_deref(),
                &y_dir,
            ),
        )?;
    }
    put(w, "stop\n")?;
    Ok(())
}
pub fn render_plain(g: &Graph, w: &mut dyn io::Write, y_invert: bool, ext: bool) -> io::Result<()> {
    render_plain_with_pad(g, w, y_invert, ext, crate::rich::DEFAULT_PAD)
}

pub fn render_plain_with_pad(
    g: &Graph,
    w: &mut dyn io::Write,
    y_invert: bool,
    ext: bool,
    pad: f64,
) -> io::Result<()> {
    render_plain_with_pad_mode(g, w, y_invert, ext, pad, false)
}

pub(crate) fn render_plain_with_pad_mode(
    g: &Graph,
    w: &mut dyn io::Write,
    y_invert: bool,
    ext: bool,
    pad: f64,
    quiet_arrows: bool,
) -> io::Result<()> {
    let model = build(g, pad, quiet_arrows)?;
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
    publish_nop_geometry_with_pad(g, crate::rich::DEFAULT_PAD)
}

pub fn publish_nop_geometry_with_pad(g: &mut Graph, pad: f64) -> io::Result<()> {
    use crate::cgraph::model as m;
    if g.layout.nop_level == 0 {
        return Ok(());
    }
    let (
        pos,
        node_geom,
        bb,
        splines,
        edge_label_pos,
        edge_label_set,
        head_label_pos,
        head_label_set,
        tail_label_pos,
        tail_label_set,
        edge_xlabel_pos,
        node_xlabel_pos,
        root_label_pos,
        root_label_dimen,
        record_rects,
        has,
        cluster_paths,
        clusters,
    ) = {
        let model = build(g, pad, false)?;
        let pos: Vec<_> = model
            .nodes
            .iter()
            .map(|n| Some((n.coord.x, n.coord.y)))
            .collect();
        let node_geom: Vec<_> = model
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
        let bb = (
            (model.bb_ll.x, model.bb_ll.y),
            (model.bb_ur.x, model.bb_ur.y),
        );
        let splines: Vec<_> = model
            .edges
            .iter()
            .map(|e| {
                e.spl.as_ref().map(|spl| m::Spline {
                    list: spl
                        .iter()
                        .map(|b| m::Bezier {
                            list: b.list.iter().map(|p| (p.x, p.y)).collect_vec(),
                            sflag: b.sflag as u32,
                            eflag: b.eflag as u32,
                            sp: (b.sp.x, b.sp.y),
                            ep: (b.ep.x, b.ep.y),
                        })
                        .collect_vec(),
                    bb: ((0.0, 0.0), (0.0, 0.0)),
                })
            })
            .collect();
        let edge_label_pos: Vec<_> = model
            .edges
            .iter()
            .map(|e| e.label.as_ref().map(|l| (l.pos.x, l.pos.y)))
            .collect();
        let edge_label_set: Vec<_> = model
            .edges
            .iter()
            .map(|e| e.label.as_ref().is_some_and(|l| l.set))
            .collect();
        let head_label_pos: Vec<_> = model
            .edges
            .iter()
            .map(|e| e.head_label.as_ref().map(|l| (l.pos.x, l.pos.y)))
            .collect();
        let head_label_set: Vec<_> = model
            .edges
            .iter()
            .map(|e| e.head_label.as_ref().is_some_and(|l| l.set))
            .collect();
        let tail_label_pos: Vec<_> = model
            .edges
            .iter()
            .map(|e| e.tail_label.as_ref().map(|l| (l.pos.x, l.pos.y)))
            .collect();
        let tail_label_set: Vec<_> = model
            .edges
            .iter()
            .map(|e| e.tail_label.as_ref().is_some_and(|l| l.set))
            .collect();
        let edge_xlabel_pos: Vec<_> = model
            .edges
            .iter()
            .map(|e| {
                e.xlabel
                    .as_ref()
                    .filter(|l| l.set)
                    .map(|l| (l.pos.x, l.pos.y))
            })
            .collect();
        let node_xlabel_pos: Vec<_> = model
            .nodes
            .iter()
            .map(|n| {
                n.xlabel
                    .as_ref()
                    .filter(|l| l.set)
                    .map(|l| (l.pos.x, l.pos.y))
            })
            .collect();
        let root_label_pos = model.glabel.map(|(pos, _)| (pos.x, pos.y));
        let root_label_dimen = model.glabel.map(|(_, dimen)| (dimen.x, dimen.y));
        let record_rects: Vec<_> = model
            .nodes
            .iter()
            .map(|n| match &n.info {
                Some(ShapeInfo::Record(f)) => {
                    fn collect(f: &crate::common::shape::Field, out: &mut Vec<m::Boxf>) {
                        if f.n_flds == 0 {
                            out.push((f.b.0, f.b.1));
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
        let cluster_paths: Vec<_> = model.clusters.iter().map(|(p, _)| p.clone()).collect();
        let clusters: Vec<_> = model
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
        (
            pos,
            node_geom,
            bb,
            splines,
            edge_label_pos,
            edge_label_set,
            head_label_pos,
            head_label_set,
            tail_label_pos,
            tail_label_set,
            edge_xlabel_pos,
            node_xlabel_pos,
            root_label_pos,
            root_label_dimen,
            record_rects,
            has,
            cluster_paths,
            clusters,
        )
    };
    g.layout.pos.assign_vec(pos);
    g.layout.node_geom.assign_vec(node_geom);
    g.layout.bb = bb;
    g.layout.splines.assign_vec(splines);
    g.layout.edge_label_pos.assign_vec(edge_label_pos);
    g.layout.edge_label_set.assign_vec(edge_label_set);
    g.layout.head_label_pos.assign_vec(head_label_pos);
    g.layout.head_label_set.assign_vec(head_label_set);
    g.layout.tail_label_pos.assign_vec(tail_label_pos);
    g.layout.tail_label_set.assign_vec(tail_label_set);
    g.layout.edge_xlabel_pos.assign_vec(edge_xlabel_pos);
    g.layout.node_xlabel_pos.assign_vec(node_xlabel_pos);
    g.layout.root_label_pos = root_label_pos;
    g.layout.root_label_dimen = root_label_dimen;
    g.layout.record_rects.assign_vec(record_rects);
    g.layout.has_labels = has;
    g.layout.geometry_published = true;
    g.layout.cluster_paths.assign_vec(cluster_paths);
    g.layout.clusters.assign_vec(clusters);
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
use crate::common::iter::IteratorExt as _;

#[cfg(test)]
mod ownership_tests {
    use super::{EdgeGeom, NodeGeom};

    #[test]
    fn per_element_models_are_the_owned_copies_t113_will_replace() {
        assert_eq!(
            std::mem::size_of::<NodeGeom>(),
            440,
            "NodeGeom keeps only mutable geometry working state (strings borrow the graph)"
        );
        assert_eq!(
            std::mem::size_of::<EdgeGeom>(),
            480,
            "EdgeGeom keeps only mutable geometry working state (strings borrow the graph; unused port names dropped)"
        );
    }
}
