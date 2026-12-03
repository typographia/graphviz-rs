//! The xdot draw buffers and their reader: `plugin/core/gvrender_core_dot.c`'s
//! `xdot_*` engine (the `-Txdot`/`-Tjson` writer side) and
//! `lib/xdot/xdot.c`'s parser (`write_xdots`' input).
//!
//! C splits this in two: the renderer fills six `agxbuf`s per object
//! (`obj->emit_state`, gvcjob.h:173-176) and `xdot_end_node`/`_edge`/
//! `_cluster`/`_graph` store each non-empty buffer as a `_draw_`-family
//! attribute; `-Tjson` then re-parses those strings into operation arrays
//! (gvrender_core_json.c:309-340).  The port keeps the same shape: the emit
//! walk records which object and buffer each [`Prim`] belongs to
//! ([`XdotTarget`]/[`Role`]), [`collect`] renders the buffers, [`attach`]
//! writes them into the model, and [`parse`] feeds the JSON writer.

use std::collections::{BTreeMap, BTreeSet};

use crate::cgraph::model::{AttrCat, Graph};
use crate::rich::color::{self, ColorScheme, GvColor};
use crate::rich::{Paint, Prim, Role, Style, XdotTarget};
use std::fmt::Write;

/// One object's buffer key.
type Key = (XdotTarget, Role);

/// The buffers one emit walk filled, plus the roles it entered (C sets a
/// `_ldraw_` on a labelled graph/cluster even when the label drew nothing).
#[derive(Default)]
pub struct Draws {
    ops: BTreeMap<Key, String>,
    entered: BTreeSet<Key>,
}

impl Draws {
    pub fn get(&self, target: XdotTarget, role: Role) -> Option<&str> {
        self.ops.get(&(target, role)).map(String::as_str)
    }
}

/// C `xdot_fmt_num` (gvrender_core_dot.c:126-130): `%.02f`, then
/// `agxbuf_trim_zeros` (agxbuf.h:382-433) — trailing zeros and the point
/// trimmed, and a leftover `-0` normalized to `0` (:419-433).
fn fmt_num(v: f64) -> String {
    let mut s = format!("{v:.2}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".to_string();
    }
    s
}

/// C `xdot_str_xbuf` (:83-86): `%s%zu -%s `.
fn push_str(out: &mut String, prefix: &str, s: &str) {
    out.push_str(prefix);
    // C's `strlen(s)` counts the bytes of a Latin-1 string, i.e. one per
    // character of the model; `s.len()` would count UTF-8 bytes and double
    // every non-ASCII label's length field.
    out.push_str(&s.chars().count().to_string());
    out.push_str(" -");
    out.push_str(s);
    out.push(' ');
}

/// C `xdot_str_color_xbuf` (:99-112): an opaque colour prints six hex digits,
/// a translucent one eight.
fn push_color(out: &mut String, prefix: &str, rgba: [u8; 4]) {
    if rgba[3] == 0xFF {
        let _ = write!(out,
            "{prefix}7 -#{:02x}{:02x}{:02x} ",
            rgba[0], rgba[1], rgba[2]
        );
    } else {
        let _ = write!(out,
            "{prefix}9 -#{:02x}{:02x}{:02x}{:02x} ",
            rgba[0], rgba[1], rgba[2], rgba[3]
        );
    }
}

/// The RGBA bytes C's `gvrender_set_pencolor` leaves in `obj->pencolor`
/// under the xdot device's `RGBA_BYTE` colour type (gvrender.c:188-210).
/// Every [`Paint::Str`] the display list carries is a name that resolves
/// scheme-independently (`transparent`, `none`, `black`, `lightgrey`,
/// `white`).
fn rgba_of(p: &Paint) -> [u8; 4] {
    match p {
        Paint::Rgba(c) => *c,
        Paint::Str(s) => match color::colorxlate(&ColorScheme::default(), s).0 {
            GvColor::Rgba(c) => c,
            GvColor::String(_) => [0, 0, 0, 255],
        },
    }
}

/// C `xdot_style` (:161-205): the penwidth change first, then every raw
/// style word except the three `gvrender_set_style` consumes itself.
fn style_ops(out: &mut String, style: &Style, penwidth: &mut f64, words: &[String]) {
    if (style.penwidth - *penwidth).abs() >= 0.0005 {
        *penwidth = style.penwidth;
        let mut w = format!("setlinewidth({:.3}", style.penwidth);
        while w.ends_with('0') {
            w.pop();
        }
        if w.ends_with('.') {
            w.pop();
        }
        w.push(')');
        push_str(out, "S ", &w);
    }
    for w in words {
        push_str(out, "S ", w);
    }
}

/// `parse_style`'s buffer walk (emit.c:3974-4070), reduced to the payloads
/// `xdot_style` prints: a word, then its parenthesised arguments joined with
/// commas.  `filled`, `bold` and `setlinewidth` are skipped.
pub fn style_payloads(style: &str) -> Vec<String> {
    style_payloads_skip(style, &[])
}

/// [`style_payloads`] with extra words dropped before the `S` op filter.
fn style_payloads_skip(style: &str, drop: &[&str]) -> Vec<String> {
    let mut buf: Vec<String> = Vec::new();
    let mut words: Vec<usize> = Vec::new();
    let mut in_parens = false;
    let mut i = 0usize;
    let b = style.as_bytes();
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b',') {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        match b[i] {
            b'(' => {
                if in_parens {
                    return Vec::new();
                }
                in_parens = true;
                i += 1;
            }
            b')' => {
                if !in_parens {
                    return Vec::new();
                }
                in_parens = false;
                i += 1;
            }
            _ => {
                let start = i;
                while i < b.len()
                    && !b[i].is_ascii_whitespace()
                    && b[i] != b','
                    && b[i] != b'('
                    && b[i] != b')'
                {
                    i += 1;
                }
                let word = &style[start..i];
                if !in_parens {
                    words.push(buf.len());
                }
                buf.push(word.to_string());
            }
        }
    }
    if in_parens {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &w in &words {
        let word = &buf[w];
        if word == "filled" || word == "bold" || word == "setlinewidth" {
            continue;
        }
        if drop.contains(&word.as_str()) {
            continue;
        }
        let mut s = word.clone();
        // the strings that follow a word, up to the next word, are its args
        let mut j = w + 1;
        if j < buf.len() && !words.contains(&j) {
            s.push('(');
            let mut sep = "";
            while j < buf.len() && !words.contains(&j) {
                s.push_str(sep);
                s.push_str(&buf[j]);
                sep = ",";
                j += 1;
            }
            s.push(')');
        }
        out.push(s);
    }
    out
}

/// `get_gradient_points` (utils.c:1446-1501) with `flags = 2`/`3` — the xdot
/// core's right-hand-side variant (the svg core's is `flags = 0`).
fn gradient_points(a: &[(f64, f64)], angle: f64, radial: bool) -> [(f64, f64); 2] {
    let (min, max) = if a.len() == 2 {
        let rx = a[1].0 - a[0].0;
        let ry = a[1].1 - a[0].1;
        ((a[0].0 - rx, a[0].1 - ry), (a[0].0 + rx, a[0].1 + ry))
    } else {
        let mut min = a[0];
        let mut max = a[0];
        for p in a {
            if p.0 < min.0 {
                min.0 = p.0;
            }
            if p.1 < min.1 {
                min.1 = p.1;
            }
            if p.0 > max.0 {
                max.0 = p.0;
            }
            if p.1 > max.1 {
                max.1 = p.1;
            }
        }
        (min, max)
    };
    let center = ((min.0 + max.0) / 2.0, (min.1 + max.1) / 2.0);
    if radial {
        let outer_r = (center.0 - min.0).hypot(center.1 - min.1);
        [(center.0, center.1), (outer_r / 4.0, outer_r)]
    } else {
        let half_x = max.0 - center.0;
        let half_y = max.1 - center.1;
        let sina = angle.sin();
        let cosa = angle.cos();
        [
            (center.0 - half_x * cosa, center.1 - half_y * sina),
            (center.0 + half_x * cosa, center.1 + half_y * sina),
        ]
    }
}

/// The emit walk's xdot state.
struct Collector<'a> {
    graph: &'a Graph,
    /// the flat cluster preorder (`Layout::cluster_paths`)
    paths: &'a [Vec<usize>],
    y_invert: bool,
    y_off: f64,
    version: u16,
    target: XdotTarget,
    role: Role,
    /// the current node's `Prim::NodeShape` marker: (isBox, isEllipse,
    /// styled) — `checkStyle`'s filters for `rawstyle`
    node_shape: (bool, bool, bool),
    /// `obj->rawstyle` as set by a `Prim::RawStyle` marker (the html table's
    /// `defaultlinestyle` and `doBorder` words); `None` means the object's
    /// own style list applies
    raw: Option<Vec<String>>,
    /// `penwidth[emit_state]` (gvrender_core_dot.c:46-58)
    penwidth: BTreeMap<Key, f64>,
    /// `textflags[emit_state]`
    textflags: BTreeMap<Key, u32>,
    draws: Draws,
}

impl Collector<'_> {
    fn buffer(&mut self) -> &mut String {
        self.draws.ops.entry((self.target, self.role)).or_default()
    }

    /// The raw style words this buffer's draw state prints (`obj->rawstyle`).
    /// Arrow buffers always carry `solid` (emit.c:2660-2674's
    /// `arrow_style`); a cluster's list is the one `checkClusterStyle`
    /// filtered (emit.c:3735-3776 — `radial`/`striped`/`rounded` removed,
    /// `filled` kept).
    fn style_words(&self) -> Vec<String> {
        if matches!(self.role, Role::TDraw | Role::HDraw) {
            return vec!["solid".to_string()];
        }
        // a `gvrender_set_style` since the last object switch wins: the html
        // table's `defaultlinestyle` and each `doBorder` word
        if let Some(raw) = &self.raw {
            return raw.clone();
        }
        let attr = match self.target {
            XdotTarget::Graph => self.graph.attr(&[], AttrCat::Graph, "style"),
            XdotTarget::Node(id) => self.graph.node_attr(id, "style"),
            XdotTarget::Edge(i) => self.graph.edges[i].attrs.get("style"),
            XdotTarget::Cluster(i) => self.paths.get(i).and_then(|path| {
                (0..=path.len()).rev().find_map(|d| {
                    self.graph
                        .subgraph(&path[..d])
                        .attrs
                        .own
                        .get("style")
                        .filter(|v| !v.is_empty())
                })
            }),
        };
        let Some(s) = attr else {
            return Vec::new();
        };
        if matches!(self.target, XdotTarget::Cluster(_)) {
            // drop the three words checkClusterStyle consumed
            return style_payloads_skip(s, &["radial", "striped", "rounded"]);
        }
        if matches!(self.target, XdotTarget::Node(_)) {
            // checkStyle (shapes.c:465-523): rounded/diagonals/radial are
            // always consumed; striped only on a box, wedged only on an
            // ellipse.  The point and epsf gencodes install no filtered list.
            let (is_box, is_ellipse, styled) = self.node_shape;
            if !styled {
                return Vec::new();
            }
            let mut drop: Vec<&str> = vec!["rounded", "diagonals", "radial"];
            if is_box {
                drop.push("striped");
            }
            if is_ellipse {
                drop.push("wedged");
            }
            return style_payloads_skip(s, &drop);
        }
        style_payloads(s)
    }

    fn ydir(&self, y: f64) -> f64 {
        if self.y_invert { self.y_off - y } else { y }
    }

    fn point(&mut self, p: (f64, f64)) {
        let y = self.ydir(p.1);
        let s = format!("{} {} ", fmt_num(p.0), fmt_num(y));
        self.buffer().push_str(&s);
    }

    /// `xdot_pencolor` (:151-154)
    fn pencolor(&mut self, p: &Paint) {
        let c = rgba_of(p);
        let mut s = String::new();
        push_color(&mut s, "c ", c);
        self.buffer().push_str(&s);
    }

    /// `xdot_fillcolor` (:156-159)
    fn fillcolor(&mut self, p: &Paint) {
        let c = rgba_of(p);
        let mut s = String::new();
        push_color(&mut s, "C ", c);
        self.buffer().push_str(&s);
    }

    /// `xdot_gradient_fillcolor` (:538-595)
    fn gradient(&mut self, style: &Style, pts: &[(f64, f64)]) {
        let Some(g) = &style.gradient else {
            let fill = style.fill.clone();
            self.fillcolor(&fill);
            return;
        };
        if self.version < 14 {
            let fill = style.fill.clone();
            self.fillcolor(&fill);
            return;
        }
        let angle = g.angle as f64 * std::f64::consts::PI / 180.0;
        let mut xb = String::new();
        if !g.radial {
            let gp = gradient_points(pts, angle, false);
            xb.push('[');
            for p in gp {
                let y = self.ydir(p.1);
                let _ = write!(xb, "{} {} ", fmt_num(p.0), fmt_num(y));
            }
        } else {
            let gp = gradient_points(pts, 0.0, true);
            let r2 = gp[1].1;
            let (c1, c2) = if g.angle == 0 {
                (gp[0], gp[0])
            } else {
                (
                    (
                        gp[0].0 + r2 / 4.0 * angle.cos(),
                        gp[0].1 + r2 / 4.0 * angle.sin(),
                    ),
                    gp[0],
                )
            };
            let r1 = r2 / 4.0;
            xb.push('(');
            let y = self.ydir(c1.1);
            let _ = write!(xb, "{} {} ", fmt_num(c1.0), fmt_num(y));
            let _ = write!(xb, "{} ", fmt_num(r1));
            let y = self.ydir(c2.1);
            let _ = write!(xb, "{} {} ", fmt_num(c2.0), fmt_num(y));
            let _ = write!(xb, "{} ", fmt_num(r2));
        }
        xb.push_str("2 ");
        let stops: [(f64, &Paint); 2] = if g.frac > 0.0 {
            [(g.frac, &style.fill), (g.frac, &g.stop)]
        } else {
            [(0.0, &style.fill), (1.0, &g.stop)]
        };
        let mut f = String::new();
        for (frac, p) in stops {
            f.clear();
            let _ = write!(f, "{frac:.3}");
            while f.ends_with('0') {
                f.pop();
            }
            if f.ends_with('.') {
                f.pop();
            }
            xb.push_str(&f);
            xb.push(' ');
            push_color(&mut xb, "", rgba_of(p));
        }
        xb.pop();
        xb.push(if g.radial { ')' } else { ']' });
        let mut s = String::new();
        push_str(&mut s, "C ", &xb);
        self.buffer().push_str(&s);
    }

    /// `xdot_ellipse` (:597-619)
    fn ellipse(&mut self, p0: (f64, f64), p1: (f64, f64), style: &Style, filled: bool) {
        let words = self.style_words();
        let pw = &mut *self.penwidth.entry((self.target, self.role)).or_insert(1.0);
        let mut s = String::new();
        style_ops(&mut s, style, pw, &words);
        self.buffer().push_str(&s);
        let stroke = style.stroke.clone();
        self.pencolor(&stroke);
        if filled {
            if style.gradient.is_some() {
                self.gradient(style, &[p0, p1]);
            } else {
                let fill = style.fill.clone();
                self.fillcolor(&fill);
            }
            self.buffer().push('E');
        } else {
            self.buffer().push('e');
        }
        let y = self.ydir(p0.1);
        let s = format!(
            " {} {} {} {} ",
            fmt_num(p0.0),
            fmt_num(y),
            fmt_num(p1.0 - p0.0),
            fmt_num(p1.1 - p0.1)
        );
        self.buffer().push_str(&s);
    }

    /// `xdot_polygon`/`xdot_bezier`/`xdot_polyline` (:621-661).  The two
    /// shapes spell their fill bit differently: `P`/`p` for polygons, but
    /// `b`/`B` for beziers (C's own note at :640 — they are reversed).
    fn points_op(
        &mut self,
        filled_op: char,
        unfilled_op: char,
        pts: &[(f64, f64)],
        style: &Style,
        filled: bool,
    ) {
        let words = self.style_words();
        let pw = &mut *self.penwidth.entry((self.target, self.role)).or_insert(1.0);
        let mut s = String::new();
        style_ops(&mut s, style, pw, &words);
        self.buffer().push_str(&s);
        let stroke = style.stroke.clone();
        self.pencolor(&stroke);
        if filled {
            if style.gradient.is_some() {
                self.gradient(style, pts);
            } else {
                let fill = style.fill.clone();
                self.fillcolor(&fill);
            }
        }
        let op = if filled { filled_op } else { unfilled_op };
        let s = format!("{op} {} ", pts.len());
        self.buffer().push_str(&s);
        for p in pts {
            self.point(*p);
        }
    }

    /// `core_loadimage_xdot` (:665-676)
    fn image(&mut self, ll: (f64, f64), ur: (f64, f64), name: &str) {
        let y = self.ydir(ll.1);
        let s = format!(
            "I {} {} {} {} ",
            fmt_num(ll.0),
            fmt_num(y),
            fmt_num(ur.0 - ll.0),
            fmt_num(ur.1 - ll.1)
        );
        self.buffer().push_str(&s);
        let mut s = String::new();
        push_str(&mut s, "", name);
        self.buffer().push_str(&s);
    }

    /// `xdot_textspan` (:490-529)
    fn text(&mut self, prim: &Prim) {
        let Prim::Text {
            pos,
            just,
            text,
            font,
            fontsize,
            color,
            width,
            ..
        } = prim
        else {
            return;
        };
        let mut s = format!("F {} ", fmt_num(*fontsize));
        push_str(&mut s, "", &font.name);
        self.buffer().push_str(&s);
        self.pencolor(color);
        let j = match just {
            'l' => -1,
            'r' => 1,
            _ => 0,
        };
        const FLAG_MASKS: [u32; 3] = [0x1F, 0x3F, 0x7F];
        if self.version >= 15 {
            let idx = (self.version - 15) as usize;
            if idx < FLAG_MASKS.len() {
                let bits = font.flags & FLAG_MASKS[idx];
                let state = self.textflags.entry((self.target, self.role)).or_insert(0);
                if *state != bits {
                    *state = bits;
                    let s = format!("t {bits} ");
                    self.buffer().push_str(&s);
                }
            }
        }
        let y = self.ydir(pos.1);
        let s = format!(
            "T {} {} {} {} ",
            fmt_num(pos.0),
            fmt_num(y),
            j,
            fmt_num(*width)
        );
        self.buffer().push_str(&s);
        let mut s = String::new();
        push_str(&mut s, "", text);
        self.buffer().push_str(&s);
    }

    fn walk(&mut self, prims: &[Prim]) {
        for prim in prims {
            match prim {
                Prim::Role(role) => {
                    self.role = *role;
                    self.draws.entered.insert((self.target, *role));
                }
                Prim::NodeShape {
                    is_box,
                    is_ellipse,
                    styled,
                } => self.node_shape = (*is_box, *is_ellipse, *styled),
                Prim::RawStyle(words) => self.raw = Some(words.clone()),
                Prim::Group { xdot, children, .. } => {
                    let outer = self.target;
                    let outer_role = self.role;
                    let outer_shape = self.node_shape;
                    let outer_raw = self.raw.take();
                    self.target = *xdot;
                    self.role = match xdot {
                        XdotTarget::Graph => Role::GDraw,
                        XdotTarget::Cluster(_) => Role::CDraw,
                        XdotTarget::Node(_) => Role::NDraw,
                        XdotTarget::Edge(_) => Role::EDraw,
                    };
                    self.walk(children);
                    self.target = outer;
                    self.role = outer_role;
                    self.node_shape = outer_shape;
                    self.raw = outer_raw;
                }
                Prim::Anchor { children, .. } => self.walk(children),
                Prim::Ellipse {
                    p0,
                    p1,
                    style,
                    filled,
                } => self.ellipse(*p0, *p1, style, *filled),
                Prim::Polygon { pts, style, filled } => {
                    self.points_op('P', 'p', pts, style, *filled);
                }
                Prim::Polyline { pts, style } => {
                    self.points_op('L', 'L', pts, style, false);
                }
                Prim::Path { pts, style, filled } => {
                    self.points_op('b', 'B', pts, style, *filled);
                }
                Prim::Image { name, ll, ur } => self.image(*ll, *ur, name),
                Prim::Text { .. } => self.text(prim),
                _ => {}
            }
        }
    }
}

/// `versionStr2Version` (:284-298): every decimal digit, concatenated.
fn version_of(s: &str) -> u16 {
    let mut us: u32 = 0;
    for c in s.chars() {
        if let Some(d) = c.to_digit(10) {
            if us > (u16::MAX as u32 - d) / 10 {
                break;
            }
            us = us * 10 + d;
        }
    }
    us as u16
}

/// The xdot version and its spelling for this job (`xdot_begin_graph`,
/// :333-357): `-Txdot1.2`/`-Txdot1.4` pin theirs, otherwise a
/// `xdotversion` attribute above 10 wins, otherwise 1.7.
pub fn version_for(graph: &Graph, pinned: Option<u16>) -> (u16, String) {
    if let Some(v) = pinned {
        return (v, format!("1.{}", v - 10));
    }
    if let Some(s) = graph
        .attr(&[], AttrCat::Graph, "xdotversion")
        .filter(|s| !s.is_empty())
    {
        let v = version_of(s);
        if v > 10 {
            return (v, s.to_string());
        }
    }
    (17, "1.7".to_string())
}

/// Render the walk's buffers.
pub fn collect(
    prims: &[Prim],
    graph: &Graph,
    paths: &[Vec<usize>],
    y_invert: bool,
    y_off: f64,
    version: u16,
) -> Draws {
    let mut c = Collector {
        graph,
        paths,
        y_invert,
        y_off,
        version,
        target: XdotTarget::Graph,
        role: Role::GDraw,
        node_shape: (false, false, true),
        raw: None,
        penwidth: BTreeMap::new(),
        textflags: BTreeMap::new(),
        draws: Draws::default(),
    };
    c.walk(prims);
    c.draws
}

/// `put_escaping_backslashes` (:207-235)
fn escape_backslashes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Store the buffers as the `_draw_»-family attributes C's
/// `xdot_end_node»/`_end_edge»/`_end_cluster»/`_end_graph» set.
///
/// `safe_dcl» (:370-380) declares each name on the root's kind table before
/// any `agxset» reaches it — the writer only prints declared attributes
/// (write.c:262-305) — so the declarations come first.  `paths» is the flat
/// cluster preorder the emit walk used, so `XdotTarget::Cluster(i)» resolves
/// to `graph.subgraph(&paths[i])».
pub fn attach(graph: &mut Graph, paths: &[Vec<usize>], draws: &Draws, version_s: &str) {
    for name in ["_draw_", "_ldraw_", "xdotversion"] {
        graph.declare_attr(&[], AttrCat::Graph, name);
    }
    for name in ["_draw_", "_ldraw_"] {
        graph.declare_attr(&[], AttrCat::Node, name);
    }
    for name in [
        "_draw_", "_hdraw_", "_tdraw_", "_ldraw_", "_hldraw_", "_tldraw_",
    ] {
        graph.declare_attr(&[], AttrCat::Edge, name);
    }

    if let Some(s) = draws
        .get(XdotTarget::Graph, Role::GDraw)
        .filter(|s| !s.is_empty())
    {
        let s = s.to_string();
        graph.xset_attr(&[], AttrCat::Graph, "_draw_", &s);
    }
    if draws.entered.contains(&(XdotTarget::Graph, Role::GLabel)) {
        let s = escape_backslashes(draws.get(XdotTarget::Graph, Role::GLabel).unwrap_or(""));
        graph.xset_attr(&[], AttrCat::Graph, "_ldraw_", &s);
    }
    let v = version_s.to_string();
    graph.xset_attr(&[], AttrCat::Graph, "xdotversion", &v);

    let node_ids: Vec<_> = graph.iter_nodes().map(|(id, _)| id).collect();
    for id in node_ids {
        let mut sets: Vec<(&'static str, String)> = Vec::new();
        if let Some(s) = draws
            .get(XdotTarget::Node(id), Role::NDraw)
            .filter(|s| !s.is_empty())
        {
            sets.push(("_draw_", s.to_string()));
        }
        if let Some(s) = draws
            .get(XdotTarget::Node(id), Role::NLabel)
            .filter(|s| !s.is_empty())
        {
            sets.push(("_ldraw_", escape_backslashes(s)));
        }
        if !sets.is_empty() {
            let n = graph.node_mut(id);
            for (k, v) in sets {
                n.attrs.set(k, &v);
            }
        }
    }

    for i in 0..graph.edges.len() {
        let mut sets: Vec<(&'static str, String)> = Vec::new();
        for (role, name, esc) in [
            (Role::EDraw, "_draw_", false),
            (Role::TDraw, "_tdraw_", false),
            (Role::HDraw, "_hdraw_", false),
            (Role::ELabel, "_ldraw_", true),
            (Role::TLabel, "_tldraw_", false),
            (Role::HLabel, "_hldraw_", false),
        ] {
            if let Some(s) = draws
                .get(XdotTarget::Edge(i), role)
                .filter(|s| !s.is_empty())
            {
                sets.push((
                    name,
                    if esc {
                        escape_backslashes(s)
                    } else {
                        s.to_string()
                    },
                ));
            }
        }
        if !sets.is_empty() {
            for (k, v) in sets {
                graph.edges[i].attrs.set(k, &v);
            }
        }
    }

    // `xdot_end_cluster» sets `_draw_» unconditionally (:280-297)
    for (i, path) in paths.iter().enumerate() {
        let s = draws
            .get(XdotTarget::Cluster(i), Role::CDraw)
            .unwrap_or("")
            .to_string();
        graph.xset_attr(path, AttrCat::Graph, "_draw_", &s);
        if draws
            .entered
            .contains(&(XdotTarget::Cluster(i), Role::CLabel))
        {
            let s = draws
                .get(XdotTarget::Cluster(i), Role::CLabel)
                .unwrap_or("")
                .to_string();
            graph.xset_attr(path, AttrCat::Graph, "_ldraw_", &s);
        }
    }
}

// ---------------------------------------------------------------- parsing

/// One parsed xdot operation (`xdot_op`, xdot.h).
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Ellipse {
        filled: bool,
        rect: [f64; 4],
    },
    Polygon {
        filled: bool,
        pts: Vec<(f64, f64)>,
    },
    Bezier {
        filled: bool,
        pts: Vec<(f64, f64)>,
    },
    Polyline {
        pts: Vec<(f64, f64)>,
    },
    Text {
        pt: (f64, f64),
        align: i32,
        width: f64,
        text: String,
    },
    Color {
        fill: bool,
        color: XColor,
    },
    Style(String),
    Font {
        size: f64,
        name: String,
    },
    Image {
        rect: [f64; 4],
        name: String,
    },
    FontChar(u32),
}

/// `xdot_color`'s two shapes.
#[derive(Clone, Debug, PartialEq)]
pub enum XColor {
    None(String),
    Linear {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        stops: Vec<(f64, String)>,
    },
    Radial {
        x0: f64,
        y0: f64,
        r0: f64,
        x1: f64,
        y1: f64,
        r1: f64,
        stops: Vec<(f64, String)>,
    },
}

/// C `strtod`'s prefix scan: whitespace, sign, digits, exponent.
fn scan_real(s: &[u8], mut i: usize) -> Option<(f64, usize)> {
    let start = i;
    while i < s.len() && (s[i] as char).is_ascii_whitespace() {
        i += 1;
    }
    let mut j = i;
    if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
        j += 1;
    }
    let mut digits = 0;
    while j < s.len() && s[j].is_ascii_digit() {
        j += 1;
        digits += 1;
    }
    if j < s.len() && s[j] == b'.' {
        j += 1;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let mut end = j;
    if j < s.len() && (s[j] == b'e' || s[j] == b'E') {
        let mut k = j + 1;
        if k < s.len() && (s[k] == b'+' || s[k] == b'-') {
            k += 1;
        }
        let mut exp_digits = 0;
        while k < s.len() && s[k].is_ascii_digit() {
            k += 1;
            exp_digits += 1;
        }
        if exp_digits > 0 {
            end = k;
        }
    }
    let text = std::str::from_utf8(&s[start..end]).ok()?;
    text.trim().parse::<f64>().ok().map(|v| (v, end))
}

fn scan_int(s: &[u8], mut i: usize) -> Option<(i64, usize)> {
    while i < s.len() && (s[i] as char).is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    let mut j = i;
    if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
        j += 1;
    }
    let d0 = j;
    while j < s.len() && s[j].is_ascii_digit() {
        j += 1;
    }
    if j == d0 {
        return None;
    }
    let text = std::str::from_utf8(&s[start..j]).ok()?;
    text.parse::<i64>().ok().map(|v| (v, j))
}

fn scan_uint(s: &[u8], i: usize) -> Option<(u32, usize)> {
    let (v, j) = scan_int(s, i)?;
    Some((v as u32, j))
}

fn scan_rect(s: &[u8], mut i: usize) -> Option<([f64; 4], usize)> {
    let mut r = [0.0; 4];
    for v in r.iter_mut() {
        let (x, j) = scan_real(s, i)?;
        *v = x;
        i = j;
    }
    Some((r, i))
}

fn scan_polyline(s: &[u8], mut i: usize) -> Option<(Vec<(f64, f64)>, usize)> {
    let (cnt, j) = scan_uint(s, i)?;
    i = j;
    let mut pts = Vec::with_capacity(cnt as usize);
    for _ in 0..cnt {
        let (x, j) = scan_real(s, i)?;
        i = j;
        let (y, j) = scan_real(s, i)?;
        i = j;
        pts.push((x, y));
    }
    Some((pts, i))
}

/// `parseString` (:103-143): a length, ` -`, then the text (escape prefixes
/// are not counted).
///
/// The length is C's `strlen` of the model string, i.e. one per *model
/// character*; `s` is the Latin-1 projection (see [`parse`]) so counting
/// bytes here counts model characters, exactly like C.
fn scan_string(s: &[u8], mut i: usize) -> Option<(String, usize)> {
    let (n, j) = scan_int(s, i)?;
    i = j;
    if n <= 0 {
        return None;
    }
    while i < s.len() && s[i] != b'-' {
        i += 1;
    }
    if i >= s.len() {
        return None;
    }
    i += 1;
    let start = i;
    let mut out: Vec<u8> = Vec::new();
    let mut accounted: i64 = 0;
    let mut j = start;
    while accounted < n {
        if j >= s.len() {
            return None;
        }
        out.push(s[j]);
        if s[j] != b'\\' || (j > start && s[j - 1] == b'\\') {
            accounted += 1;
        }
        j += 1;
    }
    // The bytes are the model's Latin-1 projection, not UTF-8: rebuild the
    // byte-as-char convention the rest of the renderer expects.
    Some((out.iter().map(|&b| b as char).collect(), j))
}

/// `parseXDotColor` (:925-946) plus `linGradient`/`radGradient`
/// (:834-921).
fn scan_color(s: &[u8], i: usize) -> Option<(XColor, usize)> {
    if i >= s.len() {
        return None;
    }
    match s[i] {
        b'[' => {
            let mut j = i + 1;
            let (x0, k) = scan_real(s, j)?;
            j = k;
            let (y0, k) = scan_real(s, j)?;
            j = k;
            let (x1, k) = scan_real(s, j)?;
            j = k;
            let (y1, k) = scan_real(s, j)?;
            j = k;
            let (n, k) = scan_uint(s, j)?;
            j = k;
            let mut stops = Vec::new();
            for _ in 0..n {
                let (f, k) = scan_real(s, j)?;
                j = k;
                let (c, k) = scan_string(s, j)?;
                j = k;
                stops.push((f, c));
            }
            Some((
                XColor::Linear {
                    x0,
                    y0,
                    x1,
                    y1,
                    stops,
                },
                j,
            ))
        }
        b'(' => {
            let mut j = i + 1;
            let (x0, k) = scan_real(s, j)?;
            j = k;
            let (y0, k) = scan_real(s, j)?;
            j = k;
            let (r0, k) = scan_real(s, j)?;
            j = k;
            let (x1, k) = scan_real(s, j)?;
            j = k;
            let (y1, k) = scan_real(s, j)?;
            j = k;
            let (r1, k) = scan_real(s, j)?;
            j = k;
            let (n, k) = scan_uint(s, j)?;
            j = k;
            let mut stops = Vec::new();
            for _ in 0..n {
                let (f, k) = scan_real(s, j)?;
                j = k;
                let (c, k) = scan_string(s, j)?;
                j = k;
                stops.push((f, c));
            }
            Some((
                XColor::Radial {
                    x0,
                    y0,
                    r0,
                    x1,
                    y1,
                    r1,
                    stops,
                },
                j,
            ))
        }
        c => {
            // `#...`, `/...` or an alphanumeric name: the rest of the
            // parseString buffer is the colour
            if !(c == b'#' || c == b'/' || c.is_ascii_alphanumeric()) {
                return None;
            }
            let end = s[i..].iter().position(|&b| b == 0).unwrap_or(s.len() - i);
            Some((
                XColor::None(String::from_utf8_lossy(&s[i..i + end]).into_owned()),
                i,
            ))
        }
    }
}

/// `parseOp` (:162-320).
fn scan_op(s: &[u8], mut i: usize) -> Option<(Op, usize)> {
    while i < s.len() && (s[i] as char).is_ascii_whitespace() {
        i += 1;
    }
    if i >= s.len() {
        return None;
    }
    let kind = s[i];
    i += 1;
    match kind {
        b'E' | b'e' => {
            let (r, j) = scan_rect(s, i)?;
            Some((
                Op::Ellipse {
                    filled: kind == b'E',
                    rect: r,
                },
                j,
            ))
        }
        b'P' | b'p' => {
            let (pts, j) = scan_polyline(s, i)?;
            Some((
                Op::Polygon {
                    filled: kind == b'P',
                    pts,
                },
                j,
            ))
        }
        b'b' | b'B' => {
            let (pts, j) = scan_polyline(s, i)?;
            Some((
                Op::Bezier {
                    filled: kind == b'b',
                    pts,
                },
                j,
            ))
        }
        b'L' => {
            let (pts, j) = scan_polyline(s, i)?;
            Some((Op::Polyline { pts }, j))
        }
        b'c' | b'C' => {
            let (cs, j) = scan_string(s, i)?;
            let color_bytes = crate::common::shape::text::project_latin1(&cs);
            let (color, _) = scan_color(&color_bytes, 0)?;
            Some((
                Op::Color {
                    fill: kind == b'C',
                    color,
                },
                j,
            ))
        }
        b'T' => {
            let (x, j) = scan_real(s, i)?;
            let (y, j) = scan_real(s, j)?;
            let (a, j) = scan_int(s, j)?;
            let (w, j) = scan_real(s, j)?;
            let (text, j) = scan_string(s, j)?;
            Some((
                Op::Text {
                    pt: (x, y),
                    align: a as i32,
                    width: w,
                    text,
                },
                j,
            ))
        }
        b'F' => {
            let (size, j) = scan_real(s, i)?;
            let (name, j) = scan_string(s, j)?;
            Some((Op::Font { size, name }, j))
        }
        b'S' => {
            let (style, j) = scan_string(s, i)?;
            Some((Op::Style(style), j))
        }
        b'I' => {
            let (rect, j) = scan_rect(s, i)?;
            let (name, j) = scan_string(s, j)?;
            Some((Op::Image { rect, name }, j))
        }
        b't' => {
            let (v, j) = scan_uint(s, i)?;
            Some((Op::FontChar(v), j))
        }
        _ => None,
    }
}

/// `parseXDot` (:336-390): parse until end or error; a parse error keeps the
/// ops already read, an empty list is a failure.
///
/// C walks the attribute with `char *`, one byte per model character.  A
/// Rust `&str` would encode every character above 0x7F as two or three UTF-8
/// bytes, so `parseString`'s character count would eat only a third of the
/// text; project to Latin-1 first so the byte walk matches C's.
pub fn parse(s: &str) -> Option<Vec<Op>> {
    let projected = crate::common::shape::text::project_latin1(s);
    let b = &projected[..];
    let mut i = 0usize;
    let mut ops = Vec::new();
    loop {
        while i < b.len() && (b[i] as char).is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let Some((op, j)) = scan_op(b, i) else {
            break;
        };
        ops.push(op);
        i = j;
    }
    if ops.is_empty() { None } else { Some(ops) }
}

/// The emit walk's `yOff` (`attach_attrs_and_arrows`' return,
/// output.c:254-412): `bb.LL.y + bb.UR.y`.
pub fn y_off(graph: &Graph) -> f64 {
    graph.layout.bb.0.1 + graph.layout.bb.1.1
}
