//! The layout→render data layer: [`RichResult`] is the format-agnostic
//! display list the renderers project, and [`from_graph_post_nop`] is the nop
//! path that produces it.
//!
//! C splits this work across `lib/neatogen` (positions and splines),
//! `lib/common` (shapes, labels, arrows, label placement, pagination) and
//! `lib/common/emit.c` (the emit order).  The port keeps the same stages:
//!
//! 1. *node/edge setup* — `common_init_node`/`common_init_edge`, the shape
//!    `initfn`s, port lookups and label parsing (`common::shape`'s `text`,
//!    `shape` and `html` modules, relocated there at T1.5);
//! 2. *geometry* — the `user_pos` coordinates `crate::gvc::layout` cached,
//!    `compute_bb`, `neato_translate`, `neato_set_aspect`, the
//!    `EDGETYPE_LINE` spline pass and `addXLabels` ([`spline`],
//!    `common::xlabel`);
//! 3. *emit* — `emit_graph`'s breadth-first node/edge walk feeding
//!    `poly_gencode`/`record_gencode`/`emit_edge_graphics`, recorded as
//!    [`Prim`]s for [`RichResult::to_svg_compat`] to write.
//!
//! Coordinates in the display list are graph points (y up), i.e. the values C
//! hands the device; the SVG projection applies the device transform
//! (x, −y plus the `translate` group) exactly as `gvrender_core_svg.c` does.
//! `render_svg` never serializes from `&Graph` directly — the two-layer flow
//! Graph → `RichResult` → bytes is the point of this module.

pub mod color;
pub mod color_names;
pub mod spline;

// M1 T1.5 (design §4): the shape/port/label-measure stack, the HTML-like
// table module and the xlabel solver live in `common` now — rich consumes
// them from there for emit.  The `shape`/`text`/`html`/`xlabel`/`Pt` names
// below keep this module's call sites path-identical to the pre-move code.
use crate::common::shape::{self, Pt, html, text};
use crate::common::warn_stderr;
use crate::common::xlabel;

use std::io;

use crate::cgraph::model::{AttrCat, Graph, GraphKind, NodeId};
use crate::common::textspan::Font;
use crate::render::fmt::{fmt_f, fmt_g};

/// C: `DEFAULT_COLOR`/`DEFAULT_FILL` (const.h).
pub const DEFAULT_COLOR: &str = "black";
pub const DEFAULT_FILL: &str = "lightgrey";
/// C: `PENWIDTH_NORMAL`/`PENWIDTH_BOLD` (gvcjob.h).
pub const PENWIDTH_NORMAL: f64 = 1.0;
pub const PENWIDTH_BOLD: f64 = 2.0;
/// C: the SVG renderer's `default pad - graph units`.
pub const DEFAULT_PAD: f64 = 4.0;
/// C: `DEFAULT_NODESEP` (const.h) in inches, as `graph_init` scales it.
pub const DEFAULT_NODESEP: f64 = 0.25;

/// C: `gvcolor_t` after `gvrender_resolve_color`.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    /// `COLOR_STRING`: printed verbatim (`transparent` → `none`).
    Str(&'static str),
    /// `RGBA_BYTE`.
    Rgba([u8; 4]),
}

/// C: `obj_state_t.pen`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pen {
    #[default]
    Solid,
    Dashed,
    Dotted,
    None,
}

/// C: the drawable parts of `obj_state_t` a primitive carries.
#[derive(Clone, Debug, Default)]
pub struct Style {
    pub fill: Paint,
    pub stroke: Paint,
    pub penwidth: f64,
    pub pen: Pen,
}

impl Style {
    /// The style a shape is drawn with: fill only counts when `filled`.
    pub fn shape(fill: Paint, stroke: Paint, penwidth: f64, pen: Pen) -> Style {
        Style {
            fill,
            stroke,
            penwidth,
            pen,
        }
    }
}

impl Default for Paint {
    fn default() -> Self {
        Paint::Str(DEFAULT_COLOR)
    }
}

/// One display-list item, in graph coordinates (y up).
#[derive(Clone, Debug)]
pub enum Prim {
    /// A renderer comment (`gvrender_comment`).
    Comment(String),
    /// `svg_ellipse`: `p0`/`p1` are the two values C prints (center and
    /// corner), so `rx`/`ry` come from the same subtraction.
    Ellipse {
        p0: Pt,
        p1: Pt,
        style: Style,
        filled: bool,
    },
    /// `svg_polygon`.
    Polygon {
        pts: Vec<Pt>,
        style: Style,
        filled: bool,
    },
    /// `svg_polyline`.
    Polyline { pts: Vec<Pt>, style: Style },
    /// `svg_bezier`: 3n+1 control points.
    Path { pts: Vec<Pt>, style: Style },
    /// `svg_textspan`; `pos` already includes `yoffset_centerline`.
    Text {
        pos: Pt,
        just: char,
        text: String,
        font: Font,
        fontsize: f64,
        color: Paint,
    },
    /// `svg_begin_node`/`svg_begin_edge`/… with its `<title>`.
    Group {
        id: String,
        class: &'static str,
        title: Option<String>,
        children: Vec<Prim>,
    },
}

/// The page geometry the SVG header writes.
#[derive(Clone, Debug)]
pub struct PageInfo {
    pub width: i64,
    pub height: i64,
    /// `pageBoundingBox`.
    pub page_bb: ((i64, i64), (i64, i64)),
    /// `job->translation`, printed negated inside the group transform.
    pub translation: Pt,
    /// `job->clip` — the background rectangle.
    pub clip: (Pt, Pt),
}

/// The renderer-ready projection of one laid-out graph.
pub struct RichResult {
    pub page: PageInfo,
    /// the `comment` graph attribute (`emit_graph`'s `gvrender_comment`)
    pub comment: Option<String>,
    /// the graph's name, when it has one (`<!-- Title: … -->` and `<title>`)
    pub title: Option<String>,
    /// the `stylesheet` graph attribute (`svg_begin_job`)
    pub stylesheet: Option<String>,
    /// P24: a feature C implements but this port does not, met during the
    /// pipeline.  `to_svg_compat` reports it as an error instead of writing
    /// plausible-but-wrong bytes.
    pub boundary: Option<String>,
    pub prims: Vec<Prim>,
}

impl RichResult {
    /// `RichResult::to_svg_compat` — the compat projection: the bytes
    /// `gvrender_core_svg.c` writes.
    ///
    /// Signature note (brief: `-> Vec<u8>`): this takes the caller's writer
    /// and returns `io::Result<()>` so `render_svg` streams into `-o` files
    /// and stdout exactly like the C device, without an intermediate buffer.
    /// The assembly itself is infallible ([`Self::write_svg`]); the only
    /// failure is the writer's.
    pub fn to_svg_compat(&self, w: &mut dyn io::Write) -> io::Result<()> {
        // P24: an unported feature met during the pipeline fails loudly
        // before any byte is written
        if let Some(why) = &self.boundary {
            return Err(io::Error::other(why.clone()));
        }
        let mut out: Vec<u8> = Vec::new();
        self.write_svg(&mut out);
        w.write_all(&out)
    }

    /// The byte assembly, exposed for the tests.
    fn write_svg(&self, out: &mut Vec<u8>) {
        // svg_begin_job
        out.extend_from_slice(b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n");
        if let Some(sheet) = &self.stylesheet {
            out.extend_from_slice(b"<?xml-stylesheet href=\"");
            out.extend_from_slice(&model_bytes(sheet));
            out.extend_from_slice(b"\" type=\"text/css\"?>\n");
        }
        out.extend_from_slice(
            b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\"\n \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n",
        );
        out.extend_from_slice(b"<!-- Generated by graphviz version ");
        out.extend_from_slice(crate::VERSION.as_bytes());
        out.extend_from_slice(b" (");
        out.extend_from_slice(BUILD_DATE.as_bytes());
        out.extend_from_slice(b")\n -->\n");

        // svg_begin_graph
        out.extend_from_slice(b"<!--");
        if let Some(title) = &self.title {
            out.extend_from_slice(b" Title: ");
            escape_xml(out, title, false, true, true);
        }
        out.extend_from_slice(b" Pages: 1 -->\n");
        out.extend_from_slice(b"<svg width=\"");
        out.extend_from_slice(self.page.width.to_string().as_bytes());
        out.extend_from_slice(b"pt\" height=\"");
        out.extend_from_slice(self.page.height.to_string().as_bytes());
        out.extend_from_slice(b"pt\"\n viewBox=\"");
        for (i, v) in [
            self.page.page_bb.0.0,
            self.page.page_bb.0.1,
            self.page.page_bb.1.0,
            self.page.page_bb.1.1,
        ]
        .iter()
        .enumerate()
        {
            if i > 0 {
                out.push(b' ');
            }
            out.extend_from_slice(v.to_string().as_bytes());
            out.extend_from_slice(b".00");
        }
        out.extend_from_slice(
            b"\" xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">\n",
        );
        // svg_begin_page
        out.extend_from_slice(b"<g id=\"graph0\" class=\"graph\" transform=\"scale(");
        out.extend_from_slice(format!("{} {}", fmt_g(1.0, 6), fmt_g(1.0, 6)).as_bytes());
        out.extend_from_slice(b") rotate(0) translate(");
        out.extend_from_slice(print_double(self.page.translation.0).as_bytes());
        out.push(b' ');
        out.extend_from_slice(print_double(-self.page.translation.1).as_bytes());
        out.extend_from_slice(b")\">\n");
        if let Some(title) = &self.title {
            out.extend_from_slice(b"<title>");
            escape_xml(out, title, false, true, true);
            out.extend_from_slice(b"</title>\n");
        }
        if let Some(comment) = &self.comment {
            write_comment(out, comment);
        }
        for prim in &self.prims {
            write_prim(out, prim);
        }
        out.extend_from_slice(b"</g>\n</svg>\n");
    }
}

/// C: `job->common->info[2]` — the reference build's date stamp.
///
/// MAINTENANCE: byte-compatibility pins this to the oracle's stamp.  Bump it
/// only when `cross-validate/ref-root` is rebuilt against a new graphviz
/// version AND the goldens are regenerated in the same change.
const BUILD_DATE: &str = "20260904.0139";

// ------------------------------------------------------------- byte writers

/// C: `gvprintdouble` — `0` inside ±0.005, else `%.02f` with trailing zeros
/// trimmed (`gv_trim_zeros`).
fn print_double(v: f64) -> String {
    if v > -0.005 && v < 0.005 {
        return "0".to_string();
    }
    let s = fmt_f(v, 2);
    if s.ends_with("00") {
        s[..s.len() - 3].to_string()
    } else if s.ends_with('0') {
        s[..s.len() - 1].to_string()
    } else {
        s
    }
}

/// C: `svg_comment`.
fn write_comment(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(b"<!-- ");
    escape_xml(out, s, false, true, true);
    out.extend_from_slice(b" -->\n");
}

/// The P13 byte projection (`cgraph::write`'s `put`): the model holds one
/// char per input byte, so every model string is written back one byte per
/// char.
fn model_bytes(s: &str) -> Vec<u8> {
    text::project_latin1(s)
}

/// C: `gv_xml_escape` with the given flags.
fn escape_xml(out: &mut Vec<u8>, s: &str, raw: bool, dash: bool, nbsp: bool) {
    let bytes = model_bytes(s);
    let mut previous = 0u8;
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'&' => {
                if raw || !xml_isentity(&bytes[i..]) {
                    out.extend_from_slice(b"&amp;");
                } else {
                    out.push(b'&');
                }
            }
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            b'-' if dash => out.extend_from_slice(b"&#45;"),
            b' ' if nbsp && previous == b' ' => out.extend_from_slice(b"&#160;"),
            b'"' => out.extend_from_slice(b"&quot;"),
            b'\'' => out.extend_from_slice(b"&#39;"),
            b'\n' if raw => out.extend_from_slice(b"&#10;"),
            b'\r' if raw => out.extend_from_slice(b"&#13;"),
            _ => out.push(c),
        }
        previous = c;
        i += 1;
    }
}

/// C: `xml_isentity`, given the slice starting at `'&'`.
fn xml_isentity(s: &[u8]) -> bool {
    let mut i = 1;
    if s.get(i) == Some(&b';') {
        return false;
    }
    if s.get(i) == Some(&b'#') {
        i += 1;
        if matches!(s.get(i), Some(b'x') | Some(b'X')) {
            i += 1;
            while i < s.len() && s[i].is_ascii_hexdigit() {
                i += 1;
            }
        } else {
            while i < s.len() && s[i].is_ascii_digit() {
                i += 1;
            }
        }
    } else {
        while i < s.len() && s[i].is_ascii_alphabetic() {
            i += 1;
        }
    }
    s.get(i) == Some(&b';')
}

/// C: `svg_grstyle`.
fn grstyle(out: &mut Vec<u8>, style: &Style, filled: bool) {
    out.extend_from_slice(b" fill=\"");
    if filled {
        print_paint(out, &style.fill);
        if let Paint::Rgba(c) = &style.fill
            && c[3] > 0
            && c[3] < 255
        {
            out.extend_from_slice(b"\" fill-opacity=\"");
            out.extend_from_slice(fmt_f(c[3] as f64 / 255.0, 6).as_bytes());
        }
    } else {
        out.extend_from_slice(b"none");
    }
    out.extend_from_slice(b"\" stroke=\"");
    print_paint(out, &style.stroke);
    // C: `!(fabs(obj->penwidth - PENWIDTH_NORMAL) < 0.005)`
    if !((style.penwidth - PENWIDTH_NORMAL).abs() < 0.005) {
        out.extend_from_slice(b"\" stroke-width=\"");
        out.extend_from_slice(print_double(style.penwidth).as_bytes());
    }
    match style.pen {
        Pen::Dashed => out.extend_from_slice(b"\" stroke-dasharray=\"5,2"),
        Pen::Dotted => out.extend_from_slice(b"\" stroke-dasharray=\"1,5"),
        _ => {}
    }
    if let Paint::Rgba(c) = &style.stroke
        && c[3] > 0
        && c[3] < 255
    {
        out.extend_from_slice(b"\" stroke-opacity=\"");
        out.extend_from_slice(fmt_f(c[3] as f64 / 255.0, 6).as_bytes());
    }
    out.push(b'"');
}

/// C: `svg_print_paint`.
fn print_paint(out: &mut Vec<u8>, paint: &Paint) {
    match paint {
        Paint::Str(s) => {
            if *s == "transparent" {
                out.extend_from_slice(b"none");
            } else {
                out.extend_from_slice(s.as_bytes());
            }
        }
        Paint::Rgba(c) => {
            if c[3] == 0 {
                out.extend_from_slice(b"none");
            } else {
                out.extend_from_slice(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]).as_bytes());
            }
        }
    }
}

/// C: `svg_textspan`'s fill.
fn text_fill(out: &mut Vec<u8>, color: &Paint) {
    match color {
        Paint::Str(s) => {
            if !s.eq_ignore_ascii_case("black") {
                out.extend_from_slice(b" fill=\"");
                out.extend_from_slice(s.as_bytes());
                out.push(b'"');
            }
        }
        Paint::Rgba(c) => {
            out.extend_from_slice(b" fill=\"#");
            out.extend_from_slice(format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2]).as_bytes());
            out.push(b'"');
            if c[3] < 255 {
                out.extend_from_slice(b" fill-opacity=\"");
                out.extend_from_slice(fmt_f(c[3] as f64 / 255.0, 6).as_bytes());
                out.push(b'"');
            }
        }
    }
}

/// C: `svg_bzptarray`.
fn bzptarray(out: &mut Vec<u8>, pts: &[Pt]) {
    let mut c = b'M';
    for (i, p) in pts.iter().enumerate() {
        out.push(c);
        out.extend_from_slice(print_double(p.0).as_bytes());
        out.push(b',');
        out.extend_from_slice(print_double(-p.1).as_bytes());
        c = if i == 0 { b'C' } else { b' ' };
    }
}

/// Writes one primitive (recursively for groups).
fn write_prim(out: &mut Vec<u8>, prim: &Prim) {
    match prim {
        Prim::Comment(s) => write_comment(out, s),
        Prim::Ellipse {
            p0,
            p1,
            style,
            filled,
        } => {
            out.extend_from_slice(b"<ellipse");
            grstyle(out, style, *filled);
            out.extend_from_slice(b" cx=\"");
            out.extend_from_slice(print_double(p0.0).as_bytes());
            out.extend_from_slice(b"\" cy=\"");
            out.extend_from_slice(print_double(-p0.1).as_bytes());
            out.extend_from_slice(b"\" rx=\"");
            out.extend_from_slice(print_double(p1.0 - p0.0).as_bytes());
            out.extend_from_slice(b"\" ry=\"");
            out.extend_from_slice(print_double(p1.1 - p0.1).as_bytes());
            out.extend_from_slice(b"\"/>\n");
        }
        Prim::Polygon { pts, style, filled } => {
            out.extend_from_slice(b"<polygon");
            grstyle(out, style, *filled);
            out.extend_from_slice(b" points=\"");
            for p in pts {
                out.extend_from_slice(print_double(p.0).as_bytes());
                out.push(b',');
                out.extend_from_slice(print_double(-p.1).as_bytes());
                out.push(b' ');
            }
            out.extend_from_slice(print_double(pts[0].0).as_bytes());
            out.push(b',');
            out.extend_from_slice(print_double(-pts[0].1).as_bytes());
            out.extend_from_slice(b"\"/>\n");
        }
        Prim::Polyline { pts, style } => {
            out.extend_from_slice(b"<polyline");
            grstyle(out, style, false);
            out.extend_from_slice(b" points=\"");
            for (i, p) in pts.iter().enumerate() {
                out.extend_from_slice(print_double(p.0).as_bytes());
                out.push(b',');
                out.extend_from_slice(print_double(-p.1).as_bytes());
                if i + 1 != pts.len() {
                    out.push(b' ');
                }
            }
            out.extend_from_slice(b"\"/>\n");
        }
        Prim::Path { pts, style } => {
            out.extend_from_slice(b"<path");
            grstyle(out, style, false);
            out.extend_from_slice(b" d=\"");
            bzptarray(out, pts);
            out.extend_from_slice(b"\"/>\n");
        }
        Prim::Text {
            pos,
            just,
            text,
            font,
            fontsize,
            color,
        } => {
            out.extend_from_slice(b"<text xml:space=\"preserve\"");
            match just {
                'l' => out.extend_from_slice(b" text-anchor=\"start\""),
                'r' => out.extend_from_slice(b" text-anchor=\"end\""),
                _ => out.extend_from_slice(b" text-anchor=\"middle\""),
            }
            out.extend_from_slice(b" x=\"");
            out.extend_from_slice(print_double(pos.0).as_bytes());
            out.extend_from_slice(b"\" y=\"");
            out.extend_from_slice(print_double(-pos.1).as_bytes());
            out.extend_from_slice(b"\"");
            let alias = crate::common::textspan::translate_postscript_fontname(&font.name);
            match alias {
                Some(p_a) => {
                    // NATIVEFONTS (types.h default): the family name, plus the
                    // SVG family when it differs
                    out.extend_from_slice(b" font-family=\"");
                    out.extend_from_slice(p_a.family.as_bytes());
                    if !p_a.svg_font_family.is_empty() && p_a.svg_font_family != p_a.family {
                        out.push(b',');
                        out.extend_from_slice(p_a.svg_font_family.as_bytes());
                    }
                    out.push(b'"');
                    if let Some(weight) = p_a.weight {
                        out.extend_from_slice(b" font-weight=\"");
                        out.extend_from_slice(weight.as_bytes());
                        out.extend_from_slice(b"\"");
                    }
                    if let Some(stretch) = p_a.stretch {
                        out.extend_from_slice(b" font-stretch=\"");
                        out.extend_from_slice(stretch.as_bytes());
                        out.extend_from_slice(b"\"");
                    }
                    if let Some(fstyle) = p_a.style {
                        out.extend_from_slice(b" font-style=\"");
                        out.extend_from_slice(fstyle.as_bytes());
                        out.extend_from_slice(b"\"");
                    }
                    let flags = font.flags;
                    if flags & crate::common::textspan::HTML_BF != 0 && p_a.weight.is_none() {
                        out.extend_from_slice(b" font-weight=\"bold\"");
                    }
                    if flags & crate::common::textspan::HTML_IF != 0 && p_a.style.is_none() {
                        out.extend_from_slice(b" font-style=\"italic\"");
                    }
                }
                None => {
                    out.extend_from_slice(b" font-family=\"");
                    out.extend_from_slice(&model_bytes(&font.name));
                    out.push(b'"');
                    if font.flags & crate::common::textspan::HTML_BF != 0 {
                        out.extend_from_slice(b" font-weight=\"bold\"");
                    }
                    if font.flags & crate::common::textspan::HTML_IF != 0 {
                        out.extend_from_slice(b" font-style=\"italic\"");
                    }
                }
            }
            out.extend_from_slice(b" font-size=\"");
            out.extend_from_slice(fmt_f(*fontsize, 2).as_bytes());
            out.extend_from_slice(b"\"");
            text_fill(out, color);
            out.push(b'>');
            escape_xml(out, text, true, true, true);
            out.extend_from_slice(b"</text>\n");
        }
        Prim::Group {
            id,
            class,
            title,
            children,
        } => {
            out.extend_from_slice(b"<g id=\"");
            escape_xml(out, id, false, true, true);
            out.extend_from_slice(b"\" class=\"");
            out.extend_from_slice(class.as_bytes());
            out.extend_from_slice(b"\">\n");
            if let Some(title) = title {
                out.extend_from_slice(b"<title>");
                escape_xml(out, title, false, true, true);
                out.extend_from_slice(b"</title>\n");
            }
            for child in children {
                write_prim(out, child);
            }
            out.extend_from_slice(b"</g>\n");
        }
    }
}

// ------------------------------------------------------- the nop geometry run

use shape::{Field, Shape};
use text::TextLabel;

/// The per-node state layout and emit share (`Agnodeinfo_t`'s render fields).
pub struct NodeRt {
    pub coord: Pt,
    /// `ND_lw`, `ND_rw`, `ND_ht` (points).
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    /// `ND_width`/`ND_height` and the outline sizes (inches).
    pub width: f64,
    pub height: f64,
    pub outline_width: f64,
    pub outline_height: f64,
    /// the measurements `poly_inside` reads (`ND_*`).
    pub dims: shape::NodeDims,
    pub shape: Shape,
    pub label: TextLabel,
    /// the `penwidth` attribute's value (1 when unset)
    pub penwidth: f64,
    /// whether the `penwidth` attribute was set (it overrides the style)
    pub penwidth_set: bool,
    pub style: NodeStyle,
    pub colors: ObjectColors,
}

/// The node style bits `checkStyle` extracts plus the words the renderer sees.
#[derive(Clone, Copy, Default)]
pub struct NodeStyle {
    pub filled: bool,
    pub radial: bool,
    pub rounded: bool,
    pub diagonals: bool,
    pub striped: bool,
    pub wedged: bool,
    pub invisible: bool,
    pub dashed: bool,
    pub dotted: bool,
    /// the penwidth the *style* list selects (`bold` → 2, `setlinewidth(n)`
    /// → n, later words overriding earlier ones); the attribute wins over it
    pub style_penwidth: Option<f64>,
}

impl NodeStyle {
    /// C: `checkStyle`'s flag extraction (`striped` only on boxes and `wedged`
    /// only on ellipses in C, applied by the caller through the template).
    fn from_words(words: &[String]) -> NodeStyle {
        let mut st = NodeStyle::default();
        for w in words {
            match w.as_str() {
                "filled" => st.filled = true,
                "rounded" => st.rounded = true,
                "diagonals" => st.diagonals = true,
                "invis" => st.invisible = true,
                "radial" => {
                    st.radial = true;
                    st.filled = true;
                }
                "striped" => st.striped = true,
                "wedged" => st.wedged = true,
                "dashed" => st.dashed = true,
                "dotted" => st.dotted = true,
                "bold" => st.style_penwidth = Some(PENWIDTH_BOLD),
                "setlinewidth" => st.style_penwidth = Some(PENWIDTH_BOLD),
                _ => {}
            }
        }
        st
    }
    /// C: `gvrender_set_style`'s `pen`.
    fn pen(&self) -> Pen {
        if self.dashed {
            Pen::Dashed
        } else if self.dotted {
            Pen::Dotted
        } else if self.invisible {
            Pen::None
        } else {
            Pen::Solid
        }
    }
    /// C: `gvrender_set_style` (style words) then `gvrender_set_penwidth`
    /// (the attribute, when set) — in that order.
    fn drawn_penwidth(&self, attribute: f64, attribute_set: bool) -> f64 {
        if attribute_set {
            return attribute;
        }
        self.style_penwidth.unwrap_or(PENWIDTH_NORMAL)
    }
}

/// The resolved paints of a node or edge (`obj_state_t`'s color slots).
#[derive(Clone, Default)]
pub struct ObjectColors {
    pub fill: Paint,
    pub stroke: Paint,
}

/// The per-edge state.
pub struct EdgeRt {
    pub tail: NodeId,
    pub head: NodeId,
    pub tail_port: shape::Port,
    pub head_port: shape::Port,
    pub label: Option<TextLabel>,
    /// `ED_spl`: one Bézier per `pos` group (C's `splines->list`); empty
    /// when the edge is not drawn (or not yet routed).
    pub spl: Vec<spline::Bezier>,
    pub style: NodeStyle,
    pub colors: ObjectColors,
    pub penwidth: f64,
    pub penwidth_set: bool,
    pub arrowsize: f64,
    pub sflag: u32,
    pub eflag: u32,
}

/// C: `parse_style` (`style_token`'s grammar: whitespace and commas separate,
/// parentheses group).
fn parse_style(style: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b = style.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b',') {
            i += 1;
        }
        let start = i;
        while i < b.len()
            && !b[i].is_ascii_whitespace()
            && b[i] != b','
            && b[i] != b'('
            && b[i] != b')'
        {
            i += 1;
        }
        if i > start {
            out.push(style[start..i].to_string());
        }
        if i < b.len() && (b[i] == b'(' || b[i] == b')') {
            i += 1;
        }
    }
    out
}

/// The `ColorScheme` in effect (`setColorScheme(agget(g, "colorscheme"))`).
fn colorscheme_of(graph: &Graph) -> color::ColorScheme {
    let mut scheme = color::ColorScheme::default();
    scheme.set(graph.attr(&[], AttrCat::Graph, "colorscheme"));
    scheme
}

/// C: `findFill`/`findFillDflt` — the fill attribute, else the pen, else the
/// default.
fn to_paint(c: color::GvColor) -> Paint {
    match c {
        color::GvColor::String(s) => Paint::Str(s),
        color::GvColor::Rgba(c) => Paint::Rgba(c),
    }
}

fn find_fill(graph: &Graph, id: NodeId, scheme: &color::ColorScheme) -> (Paint, String) {
    let fillcolor = text::late_nnstring_node(graph, id, "fillcolor", "");
    let name = if !fillcolor.is_empty() {
        fillcolor
    } else {
        let c = text::late_nnstring_node(graph, id, "color", "");
        if c.is_empty() {
            DEFAULT_FILL.to_string()
        } else {
            c
        }
    };
    let paint = to_paint(color::resolve(scheme, &name));
    (paint, name)
}

/// C: `penColor` — the node's pen color.
fn node_pencolor(graph: &Graph, id: NodeId, scheme: &color::ColorScheme) -> Paint {
    let name = text::late_nnstring_node(graph, id, "color", "");
    if name.is_empty() {
        to_paint(color::resolve(scheme, DEFAULT_COLOR))
    } else {
        to_paint(color::resolve(scheme, &name))
    }
}

/// C: `common_init_node` + the shape `initfn` + `gv_nodesize`.
fn setup_node(
    graph: &Graph,
    id: NodeId,
    scheme: &color::ColorScheme,
    warned: &mut Vec<String>,
    boundary: &mut Option<String>,
) -> NodeRt {
    let font = text::node_font(graph, id);
    let raw_label = graph.node_attr(id, "label").unwrap_or("").to_string();
    let is_html = graph.node(id).attrs.is_html("label") && !raw_label.is_empty();
    // `shapeOf(n)` is read before the label in C too (common_init_node:
    // bind_shape at utils.c:433, make_label at 441 with `shapeOf(n) ==
    // SH_RECORD`); `record`/`Mrecord` are exactly bind_shape's None case
    let shape_name = text::late_nnstring_node(graph, id, "shape", "ellipse");
    let is_record = shape_name == "record" || shape_name == "Mrecord";
    let mut label = text::TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    if is_html {
        // make_label's HTML path: parse, size against the node's font, record
        // the dimen; a parse failure reverts to the node's name
        match html::parse(&raw_label) {
            Some(mut parsed) => {
                let env = html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                };
                let dimen = match &mut parsed {
                    html::Label::Txt(t) => {
                        html::size_html_txt(t, &env);
                        html::finish_txt_box(t)
                    }
                    html::Label::Tbl(t) => {
                        html::size_html_tbl(t, &env);
                        html::finish_tbl_box(t)
                    }
                };
                label.html = true;
                label.html_label = Some(parsed);
                label.dimen = dimen;
                // P24: table borders/backgrounds are not rendered
                if let html::Label::Tbl(t) = label.html_label.as_ref().expect("parsed") {
                    let decorated = t.data.border != 0
                        || t.data.bgcolor.is_some()
                        || t.cells
                            .iter()
                            .any(|c| c.data.border != 0 || c.data.bgcolor.is_some());
                    if decorated && boundary.is_none() {
                        *boundary = Some(
                            "HTML-like table borders/backgrounds are not implemented in this build (M0 nop SVG boundary)"
                                .to_string(),
                        );
                    }
                }
            }
            None => {
                label = text::make_plain_label(graph, id, &font, &graph.node(id).name, true);
            }
        }
    } else if is_record {
        // C: make_label's `is_record` branch (labels.c:143-149) — the record
        // text stays raw: no substitution, no entity fold, no line split.
        // `parse_reclbl`'s per-field `make_label` (shapes.c:3444) does all of
        // that per field instead.
        label.text = raw_label;
    } else {
        label = text::make_plain_label(graph, id, &font, &raw_label, true);
    }

    let mut width = text::late_double_node(
        graph,
        id,
        "width",
        shape::DEFAULT_NODE_WIDTH,
        shape::MIN_NODE_WIDTH,
    );
    let mut height = text::late_double_node(
        graph,
        id,
        "height",
        shape::DEFAULT_NODE_HEIGHT,
        shape::MIN_NODE_HEIGHT,
    );

    // bind_shape + the shape's initfn
    let shape = match shape::bind_shape(&shape_name) {
        None => {
            let name: &'static str = if shape_name == "record" {
                "record"
            } else {
                "Mrecord"
            };
            let (w, h, root) = shape::init_record(graph, id, &label, &label.text);
            width = w;
            height = h;
            Shape::Record { name, root }
        }
        Some(shape::ShapeBind::Matched(bound, template)) => {
            let (info, space) = shape::poly_init(graph, id, &template, &label, width, height);
            label.space = space;
            width = info.final_width;
            height = info.final_height;
            Shape::Poly {
                name: bound,
                template,
                info,
            }
        }
        Some(shape::ShapeBind::Unknown) => {
            // C: `user_shape` binds Shapes[0] and warns once per name
            // (shapes.c:3961)
            if !warned.iter().any(|n| n == &shape_name) {
                warned.push(shape_name.clone());
                warn_stderr(&format!("using box for unknown shape {shape_name}"));
            }
            let (bound, template) = ("box", shape::bind_box_template());
            let (info, space) = shape::poly_init(graph, id, &template, &label, width, height);
            label.space = space;
            width = info.final_width;
            height = info.final_height;
            Shape::Poly {
                name: bound,
                template,
                info,
            }
        }
        Some(shape::ShapeBind::Unported(why)) => {
            if boundary.is_none() {
                *boundary = Some(format!(
                    "node shape \"{why}\" (shape=\"{shape_name}\") is not implemented in this build (M0 nop SVG boundary)"
                ));
            }
            let (bound, template) = ("box", shape::bind_box_template());
            let (info, space) = shape::poly_init(graph, id, &template, &label, width, height);
            label.space = space;
            width = info.final_width;
            height = info.final_height;
            Shape::Poly {
                name: bound,
                template,
                info,
            }
        }
    };
    let (lw, rw, ht) = shape::gv_nodesize(width, height);
    // `ND_outline_width`/`ND_outline_height`: the outline box poly_init grew by
    // half the penwidth, which `poly_inside`'s box test uses
    let (outline_width, outline_height) = match &shape {
        Shape::Poly { info, .. } => (
            info.outline.0 / shape::POINTS_PER_INCH,
            info.outline.1 / shape::POINTS_PER_INCH,
        ),
        Shape::Record { root, .. } => (
            root.size.0 / shape::POINTS_PER_INCH,
            root.size.1 / shape::POINTS_PER_INCH,
        ),
    };
    let penwidth_attr =
        text::late_double_node(graph, id, "penwidth", shape::DEFAULT_NODE_PENWIDTH, 0.0);

    let style_words = parse_style(graph.node_attr(id, "style").unwrap_or(""));
    let mut style = NodeStyle::from_words(&style_words);
    if shape.name() == "Mrecord" {
        style.rounded = true;
    }
    // P24: styles whose rendering this port does not carry
    for word in style_words.iter().filter(|w| {
        matches!(
            w.as_str(),
            "rounded" | "diagonals" | "tapered" | "striped" | "wedged"
        )
    }) {
        if boundary.is_none() {
            *boundary = Some(format!(
                "node style \"{word}\" is not implemented in this build (M0 nop SVG boundary)"
            ));
        }
    }
    if let Some(xl) = graph.node_attr(id, "xlabel") {
        if !xl.is_empty() && boundary.is_none() {
            *boundary = Some(
                "xlabel placement is not implemented in this build (M0 nop SVG boundary)"
                    .to_string(),
            );
        }
    }
    let fill = if style.filled {
        find_fill(graph, id, scheme).0
    } else {
        Paint::Str(DEFAULT_FILL)
    };
    let attr_penwidth = graph.node_attr(id, "penwidth").filter(|v| !v.is_empty());
    NodeRt {
        coord: (0.0, 0.0),
        lw,
        rw,
        ht,
        width,
        height,
        outline_width,
        outline_height,
        dims: shape::NodeDims {
            width,
            height,
            outline_width,
            outline_height,
            lw,
            rw,
            ht,
            penwidth: penwidth_attr,
            flipped: false,
        },
        shape,
        label,
        penwidth: attr_penwidth
            .and_then(text::c_atof)
            .unwrap_or(shape::DEFAULT_NODE_PENWIDTH),
        penwidth_set: attr_penwidth.is_some(),
        style,
        colors: ObjectColors {
            fill,
            stroke: node_pencolor(graph, id, scheme),
        },
    }
}

/// C: `common_init_edge`.
fn setup_edge(
    graph: &Graph,
    e: &crate::cgraph::model::Edge,
    scheme: &color::ColorScheme,
    boundary: &mut Option<String>,
) -> EdgeRt {
    // C: `initFontEdgeAttr` — the edge's own font attributes, else the
    // graph-level edge defaults, else the built-in defaults
    let attr = |name: &str| -> Option<&str> { e.attrs.get(name).filter(|v| !v.is_empty()) };
    let font = text::FontInfo {
        size: attr("fontsize")
            .and_then(text::c_atof)
            .map(|v| v.max(1.0))
            .unwrap_or(14.0),
        name: attr("fontname")
            .map(str::to_string)
            .unwrap_or_else(|| "Times-Roman".to_string()),
        color: attr("fontcolor")
            .map(str::to_string)
            .unwrap_or_else(|| DEFAULT_COLOR.to_string()),
    };
    let label_raw = e.attrs.get("label").unwrap_or("").to_string();
    let label = if label_raw.is_empty() {
        None
    } else if e.attrs.is_html("label") {
        let mut lp = text::TextLabel {
            fontsize: font.size,
            fontname: font.name.clone(),
            fontcolor: font.color.clone(),
            ..TextLabel::default()
        };
        match html::parse(&label_raw) {
            Some(mut parsed) => {
                let env = html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                };
                let dimen = match &mut parsed {
                    html::Label::Txt(t) => {
                        html::size_html_txt(t, &env);
                        html::finish_txt_box(t)
                    }
                    html::Label::Tbl(t) => {
                        html::size_html_tbl(t, &env);
                        html::finish_tbl_box(t)
                    }
                };
                lp.html = true;
                lp.html_label = Some(parsed);
                lp.dimen = dimen;
                Some(lp)
            }
            None => Some(text::make_plain_label(
                graph,
                e.tail,
                &font,
                &graph.node(e.tail).name,
                true,
            )),
        }
    } else {
        Some(text::make_edge_label(graph, e, &font, &label_raw))
    };
    if label.as_ref().is_some_and(|l| l.html) && boundary.is_none() {
        *boundary = Some(
            "HTML-like edge labels are not implemented in this build (M0 nop SVG boundary)"
                .to_string(),
        );
    }

    let style_words = parse_style(e.attrs.get("style").unwrap_or(""));
    let style = NodeStyle::from_words(&style_words);
    // P24: styles whose rendering this port does not carry
    for word in style_words.iter().filter(|w| {
        matches!(
            w.as_str(),
            "rounded" | "diagonals" | "tapered" | "striped" | "wedged"
        )
    }) {
        if boundary.is_none() {
            *boundary = Some(format!(
                "edge style \"{word}\" is not implemented in this build (M0 nop SVG boundary)"
            ));
        }
    }
    let penwidth = attr("penwidth")
        .and_then(text::c_atof)
        .unwrap_or(PENWIDTH_NORMAL);
    let penwidth_set = attr("penwidth").is_some();
    let (sflag, eflag) = spline::arrow_flags(
        matches!(graph.kind, GraphKind::Digraph),
        attr("dir"),
        attr("arrowhead"),
        attr("arrowtail"),
    );
    // P24: the arrowhead/arrowtail name grammar resolves to an arrow *shape*
    // (arrows.c:195-214); this port draws only the plain normal arrow, so a
    // name resolving to another shape is the boundary. A name that resolves to
    // no arrow at all (`none`, an unknown name — C warns and ignores) draws
    // the edge without that arrow, and an attribute whose side draws no arrow
    // anyway (`dir=none`, an undirected graph's `arrowhead`) is never read
    // by C at all: in all three cases the edge renders normally.
    for (name, value, flag) in [
        ("arrowhead", attr("arrowhead"), eflag),
        ("arrowtail", attr("arrowtail"), sflag),
    ] {
        if flag != 0 && flag != spline::ARR_TYPE_NORM && boundary.is_none() {
            *boundary = Some(format!(
                "edge {name}=\"{}\" is not implemented in this build (M0 nop SVG boundary)",
                value.unwrap_or_default()
            ));
        }
    }
    // P24: exterior labels beyond the plain edge label
    for name in ["headlabel", "taillabel", "xlabel"] {
        if let Some(v) = attr(name) {
            if boundary.is_none() {
                *boundary = Some(format!(
                    "edge {name}=\"{v}\" is not implemented in this build (M0 nop SVG boundary)"
                ));
            }
        }
    }
    let color_name = e.attrs.get("color").unwrap_or("").to_string();
    let stroke = if color_name.is_empty() {
        to_paint(color::resolve(scheme, DEFAULT_COLOR))
    } else {
        to_paint(color::resolve(scheme, &color_name))
    };
    let fill = match attr("fillcolor") {
        Some(n) => to_paint(color::resolve(scheme, n)),
        None => stroke.clone(),
    };
    EdgeRt {
        tail: e.tail,
        head: e.head,
        tail_port: shape::Port::center(),
        head_port: shape::Port::center(),
        label,
        spl: Vec::new(),
        style,
        colors: ObjectColors { fill, stroke },
        penwidth,
        penwidth_set,
        arrowsize: attr("arrowsize").and_then(text::c_atof).unwrap_or(1.0),
        sflag,
        eflag,
    }
}

/// The whole nop render-side pipeline (`init_nop`'s geometry plus the emit
/// preparation).  `pos` is the cached `pos` attribute values (points).
pub fn from_graph_post_nop(graph: &Graph) -> RichResult {
    let scheme = colorscheme_of(graph);
    let mut warned: Vec<String> = Vec::new();
    let mut boundary: Option<String> = None;
    let mut nodes: Vec<NodeRt> = (0..graph.iter_nodes().count())
        .map(|id| setup_node(graph, id, &scheme, &mut warned, &mut boundary))
        .collect();
    let mut edges: Vec<EdgeRt> = graph
        .edges
        .iter()
        .map(|e| setup_edge(graph, e, &scheme, &mut boundary))
        .collect();

    // ports (common_init_edge's tail): the shape's portfn on the endpoint
    for (i, e) in graph.edges.iter().enumerate() {
        let tailport = e.attrs.get("tailport").unwrap_or("");
        let headport = e.attrs.get("headport").unwrap_or("");
        edges[i].tail_port = port_of(&nodes[e.tail], tailport);
        edges[i].head_port = port_of(&nodes[e.head], headport);
    }

    // `user_pos` cached the attribute values in points; C stores ND_pos in
    // inches (PSinputscale = 72) and multiplies back on the way to ND_coord
    const P_SIN: f64 = 72.0;
    let mut pos: Vec<(f64, f64)> = (0..nodes.len())
        .map(|i| match graph.layout.pos_attr.get(i).copied().flatten() {
            Some([x, y]) => (x / P_SIN, y / P_SIN),
            None => (0.0, 0.0),
        })
        .collect();

    // init_nop: compute_bb, then neato_translate when the lower left is not
    // at the origin, then neato_set_aspect's ND_coord copy.
    //
    // When `init_nop` reports `node %s in graph %s has no position` it returns
    // -1 *before* any of that — and before `nop_init_edges`, so a failed
    // layout reuses no edge `pos` —: `dot` still renders, but with every
    // `ND_coord` at the origin and `GD_bb` left at (0,0)-(0,0) — the
    // degenerate page the reference emits on this path (probed).  The port
    // reads the same condition off the model: a non-`cluster` node without a
    // parsed `pos` is exactly `init_nop`'s failure, and `gvc::layout` reports
    // it without touching the graph.
    let layout_ok = graph.iter_nodes().all(|(id, node)| {
        graph.layout.pos_attr.get(id).copied().flatten().is_some()
            || node.name.as_bytes().starts_with(b"cluster")
    });

    // P10: `nop_init_edges` (neatoinit.c:365-391) + `user_spline`
    // (neatoinit.c:263-347) — with `Nop >= 2` and a declared edge `pos`
    // attribute, an edge whose `pos` parses carries that spline verbatim and
    // `spline_edges_` skips re-routing it (`useEdges = Nop > 1`).
    //
    // M1 T2 (design §3.2's `splines` row): the capture itself moved
    // engine-side — `layout::nop` parsed the edge `pos` values into
    // `Layout::splines` right after `init_nop`'s position check (C's
    // `nop_init_edges` order: before `compute_bb`), so the engine owns the
    // parse and this render pass only consumes it, edge for edge.  The
    // old-side gate (`layout_ok && nop_level >= 2 && E_pos declared`) ran
    // there; an edge with no captured spline reads `None` and is routed as
    // before, which is exactly the previous `else` branch.  The
    // `user_spline` tail below (the `lp`-driven label reposition) and the
    // translate still mutate the render-side copies, so both see the same
    // data as when this module owned the capture.
    let user_spl: Vec<Option<Vec<spline::Bezier>>> = graph
        .layout
        .splines
        .iter()
        .map(|s| {
            s.as_ref().map(|spl| {
                spl.list
                    .iter()
                    .map(|b| spline::Bezier {
                        list: b.list.clone(),
                        sflag: b.sflag,
                        eflag: b.eflag,
                        sp: b.sp,
                        ep: b.ep,
                    })
                    .collect()
            })
        })
        .collect();
    // `user_spline`'s tail (neatoinit.c:334-341): a parsed edge repositions
    // its own label from the `lp` attribute (`set_label`); the head/tail/xlabel
    // anchors are refused above, so only the plain label can exist here
    for ((e, ge), spl) in edges
        .iter_mut()
        .zip(graph.edges.iter())
        .zip(user_spl.iter())
    {
        let Some(spls) = spl else { continue };
        if spls.is_empty() {
            continue;
        }
        let Some(label) = &mut e.label else { continue };
        if label.set {
            continue;
        }
        // C: `set_label`: `if (lp && sscanf(lp, "%lf,%lf", &x, &y) == 2)`
        if let Some(lp) = ge.attrs.get("lp")
            && !lp.is_empty()
            && let Some((a, b)) = lp.split_once(',')
            && let Some(x) = text::c_atof(a)
            && let Some(y) = text::c_atof(b)
        {
            label.pos = (x, y);
            label.set = true;
        }
    }
    // `init_nop` order (neatoinit.c:535 → 552): the reused splines are
    // installed *before* `compute_bb`, whose out-edge loop (utils.c:652-658)
    // grows the box over every `ED_spl` point — a spline outside the node
    // hull therefore grows the page exactly like C, and `neato_translate`
    // then shifts it with the rest of the geometry (translateE).  Nothing
    // else has written `spl` yet, so every non-empty entry is a user spline.
    for (e, spl) in edges.iter_mut().zip(user_spl) {
        if let Some(spls) = spl {
            e.spl = spls;
        }
    }

    // compute_bb (utils.c:633) expands over the spline points and *set* edge
    // labels of every out-edge, after the nodes
    let mut bb = compute_bb(graph, &nodes, &pos, &edges);
    if !layout_ok {
        for n in nodes.iter_mut() {
            n.coord = (0.0, 0.0);
        }
        bb = ((0.0, 0.0), (0.0, 0.0));
    }
    if bb.0.0 != 0.0 || bb.0.1 != 0.0 {
        // neato_translate: ND_pos -= PS2INCH(LL), splines and set labels
        // -= LL (translateE), bb -= LL.  Only user splines exist here —
        // the routing pass runs below.
        let off = (bb.0.0 / 72.0, bb.0.1 / 72.0);
        let ll = bb.0;
        for p in pos.iter_mut() {
            p.0 -= off.0;
            p.1 -= off.1;
        }
        for e in edges.iter_mut() {
            for b in e.spl.iter_mut() {
                for p in b.list.iter_mut() {
                    p.0 -= ll.0;
                    p.1 -= ll.1;
                }
                if b.sflag != 0 {
                    b.sp = (b.sp.0 - ll.0, b.sp.1 - ll.1);
                }
                if b.eflag != 0 {
                    b.ep = (b.ep.0 - ll.0, b.ep.1 - ll.1);
                }
            }
            if let Some(label) = &mut e.label
                && label.set
            {
                label.pos = (label.pos.0 - ll.0, label.pos.1 - ll.1);
            }
        }
        bb.1.0 -= bb.0.0;
        bb.1.1 -= bb.0.1;
        bb.0.0 = 0.0;
        bb.0.1 = 0.0;
    }
    for (i, n) in nodes.iter_mut().enumerate() {
        n.coord = (pos[i].0 * 72.0, pos[i].1 * 72.0);
    }

    // P24: a `pos` of `inf`/`nan` parses fine (C's `%lf` reads them), and the
    // resulting extent drives C's page arithmetic into undefined behavior —
    // probed: `-Tsvg` prints `(int)`-cast garbage (`-2147483648pt`), `-Tplain`
    // prints `inf`, and this port's own geometry passes would not terminate.
    // Refuse instead of emitting garbage.
    let extent_finite =
        bb.0.0.is_finite() && bb.0.1.is_finite() && bb.1.0.is_finite() && bb.1.1.is_finite();
    if boundary.is_none() && layout_ok && !extent_finite {
        boundary = Some(
            "the drawing extent is not finite (inf/nan in a pos attribute): C's page arithmetic is undefined there (M0 nop SVG boundary)"
                .to_string(),
        );
    }

    // spline_edges0(g, false): every non-self edge is a straight line, self
    // loops go through selfRight; equivalence classes coalesce parallels
    if layout_ok && extent_finite {
        // splineEdges' resolvePorts: dyna ports (`_`) pick the side of their
        // box closest to the other endpoint
        for e in edges.iter_mut() {
            let (tail, head) = (e.tail, e.head);
            if e.tail_port.dyna {
                let node_box = (
                    (-nodes[tail].lw, -nodes[tail].ht / 2.0),
                    (nodes[tail].rw, nodes[tail].ht / 2.0),
                );
                e.tail_port = shape::resolve_port(
                    &e.tail_port,
                    nodes[tail].coord,
                    nodes[head].coord,
                    node_box,
                );
            }
            if e.head_port.dyna {
                let node_box = (
                    (-nodes[head].lw, -nodes[head].ht / 2.0),
                    (nodes[head].rw, nodes[head].ht / 2.0),
                );
                e.head_port = shape::resolve_port(
                    &e.head_port,
                    nodes[head].coord,
                    nodes[tail].coord,
                    node_box,
                );
            }
        }
        run_splines(graph, &mut nodes, &mut edges, &mut bb);

        // gv_postprocess/addXLabels: place unplaced edge labels, growing the box
        add_xlabels(
            &nodes,
            &mut edges,
            &mut bb,
            &mut boundary,
            late_bool(graph, "forcelabels", true),
        );
    }

    // P24: the root graph label (do_graph_label → place_root_label, and the
    // bb growth in emit_page's `emit_label(EMIT_GLABEL, …)`) is not ported.
    // ER.gv's failure page renders it at the origin, so this is observable.
    if boundary.is_none()
        && graph
            .attr(&[], AttrCat::Graph, "label")
            .is_some_and(|l| !l.is_empty())
    {
        boundary = Some(
            "the root graph label is not implemented in this build (M0 nop SVG boundary)"
                .to_string(),
        );
    }

    // P24: `viewport` (init_job_viewport, emit.c:3394-3416) overrides the
    // page transform and focus; M0 renders the default view.  A viewport that
    // leaves view/zoom/focus at their defaults is accepted (probed:
    // `viewport="262"` on a 262pt-wide drawing is byte-identical with no
    // viewport), anything that moves them refuses (probed:
    // `viewport="100,100"` → a 100×100 page with a shifted focus).
    if boundary.is_none() {
        // the page box is the bb plus the svg core's 4-point pad per side —
        // the same box `paginate` builds
        let view_default = (
            bb.1.0 - bb.0.0 + 2.0 * DEFAULT_PAD,
            bb.1.1 - bb.0.1 + 2.0 * DEFAULT_PAD,
        );
        let focus_default = ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0);
        let node_lookup = |name: &str| -> Option<(f64, f64)> {
            graph
                .iter_nodes()
                .find(|(_, n)| n.name == name)
                .and_then(|(id, _)| nodes.get(id))
                .map(|n| (n.coord.0, n.coord.1))
        };
        if let Some((view, zoom, focus)) = crate::render::viewport_override(
            graph.attr(&[], AttrCat::Graph, "viewport"),
            view_default,
            focus_default,
            Some(&node_lookup),
        ) {
            // Sanctioned over-refusal (P24, recorded): `unchanged` is exact
            // f64 equality, so a near-default view on a drawing whose padded
            // size is not a round number (C 44.3204…, user 44.32) is refused
            // although C's own bytes would not change; accepting such a case
            // would require bit-identical default arithmetic, so we refuse
            // loudly instead of risking a silent transform difference.
            let unchanged = view == view_default && zoom == 1.0 && focus == focus_default;
            if !unchanged {
                boundary = Some(
                    "the viewport attribute's page transform is not implemented in this build (M0 nop SVG boundary)"
                        .to_string(),
                );
            }
        }
    }

    // P24: `scale` (simpleScale, adjust.c:870-894) rescales every node
    // position inside `adjustNodes`, which only nop1 reaches (init_nop's
    // `adjust && Nop == 1`), and only with at least two nodes
    // (removeOverlapWith's early return, adjust.c:903).
    // Sanctioned over-refusal (P24, recorded): C's `simpleScale` multiplies
    // every position and returns "adjusted" even when nothing observably
    // moves (e.g. all `pos="0,0"`), so C renders while we refuse.  Deriving
    // "nothing moves" would mean re-evaluating every position's product
    // against ISZERO thresholds for no gate-covered case; the loud refusal is
    // the conservative side.
    if boundary.is_none()
        && graph.layout.nop_level == 1
        && graph.iter_nodes().count() >= 2
        && simple_scale_applies(graph)
    {
        boundary = Some(
            "the scale attribute's position scaling is not implemented in this build (M0 nop SVG boundary)"
                .to_string(),
        );
    }

    // P24: `init_job_viewport`'s size fitting (emit.c:3376-3386) scales every
    // rendered coordinate and the page box by `job->zoom`; M0 emits the
    // unscaled drawing.  `sz` is the *job* bb (the final bb, post-xlabels,
    // plus the svg core's 4-point pad on each side) — `paginate` computes the
    // same box.  This runs on the failed-layout path too: there `GD_bb` is
    // 0×0, so the pad alone makes an 8×8 page that a small enough `size`
    // scales (probed: `size="0.05,0.05"` emits `scale(0.5 0.5)`).
    if boundary.is_none() {
        let drawing = (
            bb.1.0 - bb.0.0 + 2.0 * DEFAULT_PAD,
            bb.1.1 - bb.0.1 + 2.0 * DEFAULT_PAD,
        );
        if crate::render::size_zoom(graph.attr(&[], AttrCat::Graph, "size"), drawing).is_some() {
            boundary = Some(
                "the size attribute's viewport scaling is not implemented in this build (M0 nop SVG boundary)"
                    .to_string(),
            );
        }
    }

    // P24: landscape orientation (`rotate`=90, `orientation` beginning with
    // 'l'/'L', or a true `landscape`; input.c:692-696) sets `job->rotation`,
    // which rotates every rendered coordinate (gvrender_ptf) and swaps the
    // page dimensions.  Not ported.
    if boundary.is_none() {
        let landscape = match graph.attr(&[], AttrCat::Graph, "rotate") {
            // input.c:692: `atoi(p) == 90` — "90abc" is 90, "abc" is 0
            Some(r) => text::c_atoi(r) == 90,
            None => match graph.attr(&[], AttrCat::Graph, "orientation") {
                Some(o) => o.starts_with('l') || o.starts_with('L'),
                None => graph
                    .attr(&[], AttrCat::Graph, "landscape")
                    .is_some_and(shape::mapbool),
            },
        };
        if landscape {
            boundary = Some(
                "landscape orientation (rotate/orientation/landscape) is not implemented in this build (M0 nop SVG boundary)"
                    .to_string(),
            );
        }
    }

    // emit_graph: pagination, then the breadth-first emit walk
    let page = paginate(&bb);
    let prims = emit(graph, &nodes, &edges, page.clip);

    RichResult {
        page,
        comment: graph
            .attr(&[], AttrCat::Graph, "comment")
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        title: {
            let name = &graph.name;
            if !name.is_empty() && !name.starts_with('%') {
                Some(name.clone())
            } else {
                None
            }
        },
        stylesheet: graph
            .attr(&[], AttrCat::Graph, "stylesheet")
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        boundary,
        prims,
    }
}

/// The `nodesep` the spline pass uses (`graph_init`'s `POINTS(nodesep)`).
fn nodesep(graph: &Graph) -> f64 {
    let inches = match graph.attr(&[], AttrCat::Graph, "nodesep") {
        Some(raw) if !raw.is_empty() => text::c_atof(raw)
            .map(|v| v.max(0.02))
            .unwrap_or(DEFAULT_NODESEP),
        _ => DEFAULT_NODESEP,
    };
    inches * 72.0
}

/// C: `simpleScale` (adjust.c:870-894) — does the `scale` attribute rescale
/// the node positions?  Reads through `agget` (so a declared-but-unset
/// attribute counts as absent) with `sscanf("%lf,%lf")`, rejects near-zero
/// components and the identity, exactly like C.
pub fn simple_scale_applies(graph: &Graph) -> bool {
    let Some(p) = graph.attr(&[], AttrCat::Graph, "scale") else {
        return false;
    };
    let iszero = |v: f64| v.abs() < 0.000000001;
    let Some((x, n1)) = crate::common::strconv::c_strtod(p) else {
        return false;
    };
    let mut count = 1;
    let mut y = x;
    if p.as_bytes().get(n1) == Some(&b',')
        && let Some((y2, _)) = crate::common::strconv::c_strtod(&p[n1 + 1..])
    {
        count = 2;
        y = y2;
    }
    if iszero(x) {
        return false;
    }
    if count == 1 {
        y = x;
    } else if iszero(y) {
        return false;
    }
    !(y == 1.0 && x == 1.0)
}

/// C: `late_bool(obj, attr, default)` (utils.c:98-103) over a graph attribute:
/// an undeclared name keeps the default, a declared one reads through
/// `mapBool(p, false)` — so a declared-but-unset value is *false*, not the
/// `late_bool` default.
fn late_bool(graph: &Graph, name: &str, default: bool) -> bool {
    if graph.attr_def(&[], AttrCat::Graph, name).is_none() {
        return default;
    }
    let value = graph.attr(&[], AttrCat::Graph, name).unwrap_or_default();
    // C: `mapBool(p, false)` (utils.c:325-339)
    if value.is_empty() {
        return false;
    }
    match value.to_ascii_lowercase().as_str() {
        "false" | "no" => false,
        "true" | "yes" => true,
        _ => {
            if value.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                text::c_atoi(value) != 0
            } else {
                false
            }
        }
    }
}

/// C: `compute_bb` (utils.c:633) — the node boxes, then every out-edge's
/// spline points and *set* labels (`addLabelBB`).  Routed splines do not exist
/// yet, so only reused `pos` splines and `lp`-positioned labels land here.
fn compute_bb(graph: &Graph, nodes: &[NodeRt], pos: &[(f64, f64)], edges: &[EdgeRt]) -> (Pt, Pt) {
    let count = graph.iter_nodes().count();
    if count == 0 {
        return ((0.0, 0.0), (0.0, 0.0));
    }
    let mut bb = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for (i, n) in nodes.iter().enumerate() {
        let p = (pos[i].0 * 72.0, pos[i].1 * 72.0);
        let s2 = ((n.lw + n.rw) / 2.0, n.ht / 2.0);
        let ll = (p.0 - s2.0, p.1 - s2.1);
        let ur = (p.0 + s2.0, p.1 + s2.1);
        bb.0.0 = bb.0.0.min(ll.0);
        bb.0.1 = bb.0.1.min(ll.1);
        bb.1.0 = bb.1.0.max(ur.0);
        bb.1.1 = bb.1.1.max(ur.1);
    }
    // `for (e = agfstout(g, n); …)` — the expansion is min/max, so the edge
    // walk's order cannot change the result
    for e in edges {
        for spl in &e.spl {
            for p in &spl.list {
                bb.0.0 = bb.0.0.min(p.0);
                bb.0.1 = bb.0.1.min(p.1);
                bb.1.0 = bb.1.0.max(p.0);
                bb.1.1 = bb.1.1.max(p.1);
            }
        }
        if let Some(label) = &e.label
            && label.set
        {
            let min = (
                label.pos.0 - label.dimen.0 / 2.0,
                label.pos.1 - label.dimen.1 / 2.0,
            );
            let max = (
                label.pos.0 + label.dimen.0 / 2.0,
                label.pos.1 + label.dimen.1 / 2.0,
            );
            bb.0.0 = bb.0.0.min(min.0);
            bb.0.1 = bb.0.1.min(min.1);
            bb.1.0 = bb.1.0.max(max.0);
            bb.1.1 = bb.1.1.max(max.1);
        }
    }
    bb
}

/// C: `spline_edges_`'s drawing pass for `EDGETYPE_LINE`.
fn run_splines(graph: &Graph, nodes: &mut [NodeRt], edges: &mut [EdgeRt], bb: &mut (Pt, Pt)) {
    let sep = nodesep(graph);
    // C's equivalence classes (`equivEdge`): edges over the same unordered
    // node pair share a leader — the first edge of the class in `agfstout`
    // order — and the leader draws all of them
    let n_edges = edges.len();
    // C's `splineEdges` class walk runs in `agfstout` order — nodes in
    // creation order, each one's out-edges by (head AGSEQ, edge AGSEQ) — which
    // fixes which edge becomes the class leader and the order the members
    // chain up in (`ED_to_virt(leader) = e` pushes each new member on the
    // head, so the chain is leader, last-joined … first-joined)
    let mut dict_order: Vec<usize> = (0..n_edges).collect();
    dict_order.sort_by_key(|&ei| (edges[ei].tail, edges[ei].head, ei));
    let mut class_of = vec![usize::MAX; n_edges];
    let mut class_leader: Vec<usize> = Vec::new();
    let mut class_size: Vec<usize> = Vec::new();
    // C: `equivEdge` (neatosplines.c:170-202) keys a class on the
    // canonicalized (n1, p1, n2, p2) — the node pair *and* the resolved port
    // points, compared exactly by `cmpitems` (neatosplines.c:121-152).  The
    // ports follow their node in the canonical order, and a self arc orders
    // its port pair lexicographically by (x, y).  So parallel edges over the
    // same pair with different `tailport`/`headport` are different classes.
    let class_key = |e: &EdgeRt| -> (NodeId, NodeId, Pt, Pt) {
        if e.tail < e.head {
            (e.tail, e.head, e.tail_port.p, e.head_port.p)
        } else if e.tail > e.head {
            (e.head, e.tail, e.head_port.p, e.tail_port.p)
        } else {
            let (tp, hp) = (e.tail_port.p, e.head_port.p);
            let (p1, p2) = if tp.0 < hp.0 {
                (tp, hp)
            } else if tp.0 > hp.0 {
                (hp, tp)
            } else if tp.1 < hp.1 {
                (tp, hp)
            } else if tp.1 > hp.1 {
                (hp, tp)
            } else {
                (tp, tp)
            };
            (e.tail, e.tail, p1, p2)
        }
    };
    let same_key = |a: &EdgeRt, b: &EdgeRt| -> bool {
        let (n1a, n2a, p1a, p2a) = class_key(a);
        let (n1b, n2b, p1b, p2b) = class_key(b);
        let pts = |x: Pt, y: Pt| {
            x.0.total_cmp(&y.0) == std::cmp::Ordering::Equal
                && x.1.total_cmp(&y.1) == std::cmp::Ordering::Equal
        };
        n1a == n1b && n2a == n2b && pts(p1a, p1b) && pts(p2a, p2b)
    };
    for &i in &dict_order {
        if !edges[i].spl.is_empty() {
            // C: `Nop > 1 && ED_spl(e)` — the edge keeps its own spline and
            // joins no class (`ED_count(e)++` makes it its own)
            continue;
        }
        let mut found = None;
        for (ci, &leader) in class_leader.iter().enumerate() {
            if same_key(&edges[leader], &edges[i]) {
                found = Some(ci);
                break;
            }
        }
        match found {
            Some(ci) => {
                class_of[i] = ci;
                class_size[ci] += 1;
            }
            None => {
                class_leader.push(i);
                class_of[i] = class_leader.len() - 1;
                class_size.push(1);
            }
        }
    }

    for i in 0..n_edges {
        if !edges[i].spl.is_empty() {
            // C: `useEdges && ED_spl(e)` — already carries its spline
            continue;
        }
        if class_leader[class_of[i]] != i {
            continue; // C: `ED_count(e) == 0` — only the representative draws
        }
        // C: `ED_count(leader)` — the class's member count (indexed by class,
        // not by edge: with parallel edges there are fewer classes)
        let cnt = class_size[class_of[i]];
        let tail = edges[i].tail;
        let head = edges[i].head;
        let tail_coord = nodes[tail].coord;
        let head_coord = nodes[head].coord;
        let tail_shape = end_shape(&nodes[tail]);
        // C's chain is the leader followed by the most recently *joined*
        // member first (`ED_to_virt(leader) = e` pushes each new member on
        // the head), joined in the `agfstout` walk order above
        let mut followers: Vec<usize> = dict_order
            .iter()
            .copied()
            .filter(|&j| j != i && class_of[j] == class_of[i])
            .collect();
        followers.reverse();
        let members: Vec<usize> = std::iter::once(i).chain(followers).collect();
        let drawn: Vec<spline::Bezier>;
        // `makeSelfArcs` routes the whole class chain and positions each
        // member's own label (neatosplines.c:226-244)
        let mut label_positions: Vec<Option<Pt>> = Vec::new();
        if tail == head {
            // makeSelfArcs → makeSelfEdge (neatosplines.c:217-249,
            // splines.c:1162-1200): the router family follows the leader's
            // port sides; each member carries its own label and a wide label
            // pushes the arcs after it
            let label_sizes: Vec<Option<(f64, f64)>> = members
                .iter()
                .map(|&j| edges[j].label.as_ref().map(|l| l.dimen))
                .collect();
            let params = spline::SelfArcParams {
                coord: tail_coord,
                lw: nodes[tail].lw,
                rw: nodes[tail].rw,
                ht: nodes[tail].ht,
                shape: &tail_shape,
                sflag: edges[i].sflag,
                eflag: edges[i].eflag,
                cnt,
                stepx: sep,
                penwidth: edges[i].penwidth,
                arrowsize: edges[i].arrowsize,
                label_sizes: &label_sizes,
            };
            let (list, lpos) =
                spline::make_self_edge(&params, &edges[i].tail_port, &edges[i].head_port, bb);
            drawn = list;
            label_positions = lpos;
        } else {
            let specs: Vec<(
                Pt,
                Pt,
                &shape::Port,
                &shape::Port,
                spline::EndShape<'_>,
                spline::EndShape<'_>,
                u32,
                u32,
                f64,
            )> = members
                .iter()
                .map(|&j| {
                    let m_tail = edges[j].tail;
                    let m_head = edges[j].head;
                    (
                        nodes[m_tail].coord,
                        nodes[m_head].coord,
                        &edges[j].tail_port,
                        &edges[j].head_port,
                        end_shape(&nodes[m_tail]),
                        end_shape(&nodes[m_head]),
                        edges[j].sflag,
                        edges[j].eflag,
                        edges[j].arrowsize,
                    )
                })
                .collect();
            drawn = spline::make_straight_edges(
                tail_coord,
                head_coord,
                &edges[i].tail_port,
                &edges[i].head_port,
                sep,
                edges[i].penwidth,
                edges[i].arrowsize,
                &specs,
                bb,
            );
        }
        // member k takes spline k (the chain order above)
        for (k, &j) in members.iter().enumerate() {
            if let Some(b) = drawn.get(k) {
                edges[j].spl = vec![b.clone()];
            }
        }
        // C: `makeSelfArcs` positions every member's label and calls
        // `updateBB(g, ED_label(e))` for each (neatosplines.c:226-244,
        // utils.c:624) — the placed labels grow the box, independently of
        // `forcelabels`
        for (k, &j) in members.iter().enumerate() {
            let Some(pos) = label_positions.get(k).copied().flatten() else {
                continue;
            };
            if let Some(l) = edges[j].label.as_mut() {
                l.pos = pos;
                l.set = true;
            }
            if let Some(l) = edges[j].label.as_ref() {
                grow_bb(bb, l.pos, l.dimen);
            }
        }
    }
}

/// The clip context for a spline end.
fn end_shape<'a>(n: &'a NodeRt) -> spline::EndShape<'a> {
    match &n.shape {
        Shape::Poly { info, .. } => spline::EndShape::Poly(info, &n.dims, 0),
        // record_inside grows the box by half the *attribute* penwidth
        Shape::Record { root, .. } => spline::EndShape::Record(root, n.penwidth, 0),
    }
}

/// The port a spline attaches at (`common_init_edge`'s
/// `ED_tail_port(e) = chkPort(ND_shape(...)->fns->portfn, …)`,
/// utils.c:556/564).  C's `unrecognized()` diagnostics for these lookups are
/// emitted by [`shape::warn_unrecognized_ports`] during initialization — the
/// renderer runs after the layout, where C would print them too late.
fn port_of(n: &NodeRt, port_attr: &str) -> shape::Port {
    // C: `chkPort` (utils.c:487-505) splits the attribute at the first colon;
    // the shape's port function aims with the pre-colon name.
    let (portname, compass, _) = shape::chk_port(port_attr);
    match &n.shape {
        Shape::Record { root, .. } => shape::record_port(root, portname, compass).0,
        Shape::Poly { name, info, .. } => {
            let half = (n.lw, n.ht / 2.0);
            let node_box = ((-half.0, -half.1), (half.0, half.1));
            // C: `IS_BOX(n)` — only `box`/`rectangle` (the same polygon) take
            // the exact box corner; every other polygon aims with the shape's
            // own inside test (shapes.c:2901-2917).  The non-HTML branch never
            // reads `chkPort`'s compass part: it re-runs `compassPort` with
            // the portname as the spelling (shapes.c:2917).
            let is_box = *name == "box";
            let inside = |p: Pt| shape::poly_inside(info, &n.dims, None, p);
            shape::poly_port(
                node_box,
                portname,
                if is_box { None } else { Some(&inside) },
            )
            .0
        }
    }
}
/// C: `addXLabels` (postproc.c:405-596) — place the unplaced edge labels with
/// the map placer and grow the bounding box (`updateBB`).  The object array is
/// built in C's interleaved order — per node its box, then that node's
/// out-edges' unplaced-label anchors (postproc.c:477-546) — which is the
/// order `placeLabels` places the labels in.
fn add_xlabels(
    nodes: &[NodeRt],
    edges: &mut [EdgeRt],
    bb: &mut (Pt, Pt),
    boundary: &mut Option<String>,
    force: bool,
) {
    if !edges.iter().any(|e| e.label.is_some()) {
        return;
    }
    let mut objs: Vec<xlabel::Obj> = Vec::new();
    let mut lbls: Vec<xlabel::XLabel> = Vec::new();
    // C: `bb.LL = (pointf){DBL_MAX, …}` — the placer's own bounding box over
    // the objects (unplaced anchors, size 0, do not adjust it)
    let mut placer_bb = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    // per edge: the lbls slot its unplaced label landed in (obj order)
    let mut label_slot: Vec<Option<usize>> = vec![None; edges.len()];
    // C walks `agfstout`/`agnxtout` = per tail, ascending (head AGSEQ, edge
    // AGSEQ) — the same dict order the emit walk uses, not file order
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (ei, ge) in edges.iter().enumerate() {
        out_edges[ge.tail].push(ei);
    }
    for list in out_edges.iter_mut() {
        list.sort_by_key(|&ei| (edges[ei].head, ei));
    }
    for (ni, n) in nodes.iter().enumerate() {
        // addNodeObj: the box, lower-left corner at pos
        let sz = (n.lw + n.rw, n.ht);
        objs.push(xlabel::Obj {
            pos: (n.coord.0 - sz.0 / 2.0, n.coord.1 - sz.1 / 2.0),
            sz,
            lbl: None,
        });
        for &ei in &out_edges[ni] {
            let e = &mut edges[ei];
            let Some(label) = e.label.as_mut() else {
                continue;
            };
            if label.set {
                continue;
            }
            let seed = e
                .spl
                .last()
                .map(spline::edge_midpoint)
                .unwrap_or((0.0, 0.0));
            // addXLabel: a zero-size anchor object at the seed point
            objs.push(xlabel::Obj {
                pos: seed,
                sz: (0.0, 0.0),
                lbl: Some(lbls.len()),
            });
            lbls.push(xlabel::XLabel {
                pos: seed,
                sz: label.dimen,
                set: false,
            });
            label_slot[ei] = Some(lbls.len() - 1);
        }
    }
    // C: `label_params_t params = {.bb = bb, …}` — the accumulated object box
    // feeds `xlinitialize`'s Hilbert depth, and the verified scan order chain
    // (shared with render/plain.rs) turns it into the candidate order
    for o in &objs {
        placer_bb.0.0 = placer_bb.0.0.min(o.pos.0);
        placer_bb.0.1 = placer_bb.0.1.min(o.pos.1);
        placer_bb.1.0 = placer_bb.1.0.max(o.pos.0 + o.sz.0);
        placer_bb.1.1 = placer_bb.1.1.max(o.pos.1 + o.sz.1);
    }
    let items: Vec<(Pt, Pt, Pt)> = objs
        .iter()
        .map(|o| {
            let lsz = match o.lbl {
                Some(l) => lbls[l].sz,
                None => (0.0, 0.0),
            };
            (o.pos, o.sz, lsz)
        })
        .collect();
    let candidate_order = match xlabel::hilbert_candidate_order(&items, placer_bb) {
        Ok(order) => order,
        Err(e) => {
            if boundary.is_none() {
                *boundary = Some(e.to_string());
            }
            return;
        }
    };
    xlabel::place_labels(&mut objs, &mut lbls, &candidate_order, force);
    for (ei, e) in edges.iter_mut().enumerate() {
        let Some(Some(slot)) = label_slot.get(ei).copied() else {
            continue;
        };
        let Some(label) = e.label.as_mut() else {
            continue;
        };
        let xl = &lbls[slot];
        // C: `if (xlp->set)` — a label the placer could not place (impossible
        // with force, its default, but forcelabels=false leaves it unset)
        // stays unpositioned and out of the bounding box
        if !xl.set {
            continue;
        }
        // C: `lp->pos = centerPt(xlp)` — the box center
        label.pos = (xl.pos.0 + xl.sz.0 / 2.0, xl.pos.1 + xl.sz.1 / 2.0);
        label.set = true;
        // updateBB
        grow_bb(bb, label.pos, label.dimen);
    }
}

/// C: `addLabelBB`.
fn grow_bb(bb: &mut (Pt, Pt), pos: Pt, dimen: (f64, f64)) {
    let min = (pos.0 - dimen.0 / 2.0, pos.1 - dimen.1 / 2.0);
    let max = (pos.0 + dimen.0 / 2.0, pos.1 + dimen.1 / 2.0);
    bb.0.0 = bb.0.0.min(min.0);
    bb.0.1 = bb.0.1.min(min.1);
    bb.1.0 = bb.1.0.max(max.0);
    bb.1.1 = bb.1.1.max(max.1);
}

/// C: `init_job_viewport` + `init_job_pagination` + `setup_page`.
fn paginate(bb: &(Pt, Pt)) -> PageInfo {
    let pad = DEFAULT_PAD;
    let job_bb = ((bb.0.0 - pad, bb.0.1 - pad), (bb.1.0 + pad, bb.1.1 + pad));
    let sz = (job_bb.1.0 - job_bb.0.0, job_bb.1.1 - job_bb.0.1);
    let width = round_up(sz.0);
    let height = round_up(sz.1);
    let page_bb = ((0i64, 0i64), (width, height));
    let focus = ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0);
    // C: `job->pageSize = imageSize / zoom` — the *unrounded* size; only
    // `width`/`height`/`pageBoundingBox` go through ROUND
    let page_size = sz;
    let clip = (
        sub_pt(focus, div_pt(page_size, 2.0)),
        add_pt(focus, div_pt(page_size, 2.0)),
    );
    let translation = (-clip.0.0, -clip.1.1);
    PageInfo {
        width,
        height,
        page_bb,
        translation,
        clip,
    }
}

/// C: `ROUND` for the positive sizes the pagination sees.
fn round_up(v: f64) -> i64 {
    (v + 0.5) as i64
}

fn sub_pt(a: Pt, b: Pt) -> Pt {
    (a.0 - b.0, a.1 - b.1)
}
fn add_pt(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}
fn div_pt(a: Pt, k: f64) -> Pt {
    (a.0 / k, a.1 / k)
}

// ---------------------------------------------------------------- emit pass

/// The node's `xsize`/`ysize` factors (`poly_gencode`): C divides the same
/// values, so the vertices land exactly on the emitted coordinates.
fn node_scale(n: &NodeRt) -> (f64, f64) {
    let xsize = (n.lw + n.rw) / (n.width * shape::POINTS_PER_INCH);
    let ysize = n.ht / (n.height * shape::POINTS_PER_INCH);
    (xsize, ysize)
}

/// C: `poly_gencode`.
fn emit_node_prims(n: &NodeRt) -> Vec<Prim> {
    let mut out: Vec<Prim> = Vec::new();
    let mut label = n.label.clone();
    // ND_label(n)->pos = ND_coord(n)
    label.pos = n.coord;

    let (xsize, ysize) = node_scale(n);
    let penwidth = n.style.drawn_penwidth(n.penwidth, n.penwidth_set);
    let pen = n.style.pen();
    let mut stroke = n.colors.stroke.clone();
    let mut filled = n.style.filled;
    let fill = if filled {
        n.colors.fill.clone()
    } else {
        Paint::Str(DEFAULT_FILL)
    };

    let mut peripheries = match &n.shape {
        Shape::Poly { info, .. } => info.peripheries,
        _ => 0,
    };
    // if no boundary but filled, set boundary color to transparent
    if peripheries == 0 && filled {
        peripheries = 1;
        stroke = Paint::Str("transparent");
    }

    match &n.shape {
        Shape::Poly { info, .. } => {
            let sides = info.sides;
            for j in 0..peripheries {
                let pts: Vec<Pt> = (0..sides)
                    .map(|i| {
                        let v = info
                            .vertices
                            .get(i + j * sides)
                            .copied()
                            .unwrap_or((0.0, 0.0));
                        (v.0 * xsize + n.coord.0, v.1 * ysize + n.coord.1)
                    })
                    .collect();
                if sides <= 2 {
                    // gvrender_ellipse: af[0] = center, af[1] = corner
                    let p0 = ((pts[0].0 + pts[1].0) / 2.0, (pts[0].1 + pts[1].1) / 2.0);
                    let p1 = pts[1];
                    out.push(Prim::Ellipse {
                        p0,
                        p1,
                        style: Style::shape(fill.clone(), stroke.clone(), penwidth, pen),
                        filled,
                    });
                } else {
                    out.push(Prim::Polygon {
                        pts,
                        style: Style::shape(fill.clone(), stroke.clone(), penwidth, pen),
                        filled,
                    });
                }
                // fill innermost periphery only
                filled = false;
            }
        }
        Shape::Record { root, .. } => {
            let (rll, rur) = root.b;
            let ll = (rll.0 + n.coord.0, rll.1 + n.coord.1);
            let ur = (rur.0 + n.coord.0, rur.1 + n.coord.1);
            let style = Style::shape(fill.clone(), stroke.clone(), penwidth, pen);
            out.push(Prim::Polygon {
                pts: vec![ll, (ll.0, ur.1), ur, (ur.0, ll.1)],
                style,
                filled,
            });
            emit_fields(&mut out, root, n.coord, n);
            return out;
        }
    }
    emit_plain_label(&mut out, &label);
    out
}

/// C: `gen_fields` — the record field separators and labels.
fn emit_fields(out: &mut Vec<Prim>, f: &Field, coord: Pt, n: &NodeRt) {
    if let Some(lp) = &f.lp {
        let mut label = (**lp).clone();
        label.pos = (
            (f.b.0.0 + f.b.1.0) / 2.0 + coord.0,
            (f.b.0.1 + f.b.1.1) / 2.0 + coord.1,
        );
        emit_plain_label(out, &label);
    }
    let penwidth = n.style.drawn_penwidth(n.penwidth, n.penwidth_set);
    let pen = n.style.pen();
    for i in 0..f.n_flds {
        if i > 0 {
            let af: [Pt; 2] = if f.lr {
                [
                    (f.fld[i].b.0.0 + coord.0, f.fld[i].b.0.1 + coord.1),
                    (f.fld[i].b.0.0 + coord.0, f.fld[i].b.1.1 + coord.1),
                ]
            } else {
                [
                    (f.fld[i].b.0.0 + coord.0, f.fld[i].b.1.1 + coord.1),
                    (f.fld[i].b.1.0 + coord.0, f.fld[i].b.1.1 + coord.1),
                ]
            };
            out.push(Prim::Polyline {
                pts: af.to_vec(),
                style: Style::shape(
                    Paint::Str(DEFAULT_FILL),
                    n.colors.stroke.clone(),
                    penwidth,
                    pen,
                ),
            });
        }
        emit_fields(out, &f.fld[i], coord, n);
    }
}

/// C: `emit_label` for a plain (span) label: one `svg_textspan` per span.
fn emit_plain_label(out: &mut Vec<Prim>, label: &TextLabel) {
    if label.html {
        if let Some(parsed) = &label.html_label {
            emit_html_label(out, parsed, label);
        }
        return;
    }
    if label.spans.is_empty() {
        return;
    }
    let pencolor = resolve_color_name(&label.fontcolor);
    let mut p_y = match label.valign {
        't' => label.pos.1 + label.space.1 / 2.0 - label.fontsize,
        'b' => label.pos.1 - label.space.1 / 2.0 + label.dimen.1 - label.fontsize,
        _ => label.pos.1 + label.dimen.1 / 2.0 - label.fontsize,
    };
    for span in &label.spans {
        let p_x = match span.just {
            'l' => label.pos.0 - label.space.0 / 2.0,
            'r' => label.pos.0 + label.space.0 / 2.0,
            _ => label.pos.0,
        };
        // C: `gvrender_textspan` renders nothing for an empty span
        // (gvrender.c:419), but the pen still advances below
        if !span.text.is_empty() {
            out.push(Prim::Text {
                pos: (p_x, p_y + span.yoffset_centerline),
                just: span.just,
                text: span.text.clone(),
                font: span.font.clone(),
                fontsize: span.font.size,
                color: pencolor.clone(),
            });
        }
        p_y -= span.size.1;
    }
}

/// C: `emit_html_label` and its text/table emitters.
fn emit_html_label(out: &mut Vec<Prim>, parsed: &html::Label, label: &TextLabel) {
    match parsed {
        html::Label::Txt(t) => emit_html_txt(out, t, label),
        html::Label::Tbl(t) => {
            for cell in &t.cells {
                emit_html_cell(out, cell, label);
            }
        }
    }
}

/// C: `emit_html_txt` + `emit_htextspans`.
fn emit_html_txt(out: &mut Vec<Prim>, t: &html::Txt, label: &TextLabel) {
    if t.spans.is_empty() {
        return;
    }
    let halfwidth_x = (t.b.1.0 - t.b.0.0) / 2.0;
    let p = (
        label.pos.0 + (t.b.1.0 + t.b.0.0) / 2.0,
        label.pos.1 + (t.b.1.1 + t.b.0.1) / 2.0,
    );
    let center_x = p.0;
    let left_x = center_x - halfwidth_x;
    let right_x = center_x + halfwidth_x;
    let mut p_y = p.1 + (t.b.1.1 - t.b.0.1) / 2.0;
    let env_font = Font {
        name: label.fontname.clone(),
        size: label.fontsize,
        flags: 0,
    };
    for span in &t.spans {
        let mut p_x = match span.just {
            b'l' => left_x,
            b'r' => right_x - span.size,
            _ => center_x - span.size / 2.0,
        };
        p_y -= span.lfsize;
        for item in &span.items {
            let font = Font {
                name: item
                    .font
                    .as_ref()
                    .and_then(|f| f.name.clone())
                    .unwrap_or_else(|| env_font.name.clone()),
                size: item
                    .font
                    .as_ref()
                    .map(|f| if f.size > 0.0 { f.size } else { env_font.size })
                    .unwrap_or(env_font.size),
                flags: item.font.as_ref().map(|f| f.flags).unwrap_or(0),
            };
            let color = item
                .font
                .as_ref()
                .and_then(|f| f.color.clone())
                .unwrap_or_else(|| label.fontcolor.clone());
            let yoffset = if t.simple {
                item.yoffset_centerline
            } else {
                1.0
            };
            // C: `gvrender_textspan` renders nothing for an empty span
            // (gvrender.c:419), but the pen still advances below
            if !item.text.is_empty() {
                out.push(Prim::Text {
                    pos: (p_x, p_y + yoffset),
                    just: 'l',
                    text: item.text.clone(),
                    fontsize: font.size,
                    font,
                    color: resolve_color_name(&color),
                });
            }
            p_x += item.size.0;
        }
    }
}

/// C: `emit_html_cell`/`emit_html_tbl` for the text runs (the corpus' tables
/// carry neither border nor background, so no boxes are emitted).
fn emit_html_cell(out: &mut Vec<Prim>, cell: &html::Cell, label: &TextLabel) {
    match &cell.child {
        html::Label::Txt(t) => emit_html_txt(out, t, label),
        html::Label::Tbl(t) => {
            for c in &t.cells {
                emit_html_cell(out, c, label);
            }
        }
    }
}

/// The text pen color (`gvrender_set_pencolor(job, lp->fontcolor)`).
fn resolve_color_name(name: &str) -> Paint {
    to_paint(color::resolve(&color::ColorScheme::default(), name))
}

/// C: `emit_edge_graphics` for one edge.
fn emit_edge_prims(e: &EdgeRt) -> Vec<Prim> {
    let mut out = Vec::new();
    if e.spl.is_empty() {
        return out;
    }
    let penwidth = e.style.drawn_penwidth(e.penwidth, e.penwidth_set);
    let edge_style = Style::shape(
        e.colors.fill.clone(),
        e.colors.stroke.clone(),
        penwidth,
        e.style.pen(),
    );
    // arrow_gen resets the line style to the default (solid) per arrow
    let arrow_style = Style::shape(
        e.colors.stroke.clone(),
        e.colors.stroke.clone(),
        penwidth,
        Pen::Solid,
    );
    // emit.c:2660-2672 draws — and arms the arrows of — every Bézier in turn
    for spl in &e.spl {
        out.push(Prim::Path {
            pts: spl.list.clone(),
            style: edge_style.clone(),
        });
        if spl.sflag != 0 {
            let u = unit(spl.sp, spl.list[0], e.arrowsize);
            let (pts, filled) = spline::arrow_gen_normal(spl.sp, u, penwidth, spl.sflag);
            out.push(Prim::Polygon {
                pts: pts.to_vec(),
                style: arrow_style.clone(),
                filled,
            });
        }
        if spl.eflag != 0 {
            let last = spl.list[spl.list.len() - 1];
            let u = unit(spl.ep, last, e.arrowsize);
            let (pts, filled) = spline::arrow_gen_normal(spl.ep, u, penwidth, spl.eflag);
            out.push(Prim::Polygon {
                pts: pts.to_vec(),
                style: arrow_style.clone(),
                filled,
            });
        }
    }
    if let Some(label) = &e.label
        && label.set
    {
        emit_plain_label(&mut out, label);
    }
    out
}

/// `arrow_gen`'s direction vector: `u = u − p`, nudged by `EPSILON`
/// (arrows.c:26) and scaled to `ARROW_LENGTH · arrowsize`.
fn unit(p: Pt, u: Pt, arrowsize: f64) -> Pt {
    let mut du = (u.0 - p.0, u.1 - p.1);
    let eps = spline::ARROW_EPSILON;
    let s = spline::ARROW_LENGTH * arrowsize / (du.0.hypot(du.1) + eps);
    du.0 += if du.0 >= 0.0 { eps } else { -eps };
    du.1 += if du.1 >= 0.0 { eps } else { -eps };
    (du.0 * s, du.1 * s)
}

/// C: `overlap_label` (utils.c:1323) + `OVERLAP` (geom.h:48, inclusive).
fn overlap_label(pos: Pt, dimen: (f64, f64), b: (Pt, Pt)) -> bool {
    let s = (dimen.0 / 2.0, dimen.1 / 2.0);
    let ll = (pos.0 - s.0, pos.1 - s.1);
    let ur = (pos.0 + s.0, pos.1 + s.1);
    b.1.0 >= ll.0 && ur.0 >= b.0.0 && b.1.1 >= ll.1 && ur.1 >= b.0.1
}

/// C: `edge_in_box` (emit.c:2686) — the spline's bb, the (unplaced counts too)
/// label, or a set xlabel must overlap the page box.
fn edge_in_box(e: &EdgeRt, b: (Pt, Pt)) -> bool {
    for spl in &e.spl {
        let bb = spline_bb(spl);
        let ovl = b.1.0 >= bb.0.0 && bb.1.0 >= b.0.0 && b.1.1 >= bb.0.1 && bb.1.1 >= b.0.1;
        if ovl {
            return true;
        }
    }
    if let Some(lp) = &e.label {
        if overlap_label(lp.pos, lp.dimen, b) {
            return true;
        }
    }
    false
}

/// C: `bezier_bb` (emit.c:4076-4110) for one Bézier — per three-point segment
/// the *midpoint* of the two control points and the segment's end point (not
/// the raw control points), plus `arrow_bb(sp|ep, end, 1)` per C's
/// `init_splines_bb` (emit.c:4101-4124).  The caller (`edge_in_box`) applies
/// this to every Bézier of the edge's `spl` list, which is the loop
/// `init_splines_bb` performs over `spl->list[i]`.
fn spline_bb(spl: &spline::Bezier) -> (Pt, Pt) {
    let Some(&first) = spl.list.first() else {
        return ((0.0, 0.0), (0.0, 0.0));
    };
    debug_assert!(spl.list.len() % 3 == 1);
    let mut bb = (first, first);
    // expandbp(&bb, p) (geomprocs.h:45)
    let expand = |bb: &mut (Pt, Pt), p: Pt| {
        bb.0.0 = bb.0.0.min(p.0);
        bb.0.1 = bb.0.1.min(p.1);
        bb.1.0 = bb.1.0.max(p.0);
        bb.1.1 = bb.1.1.max(p.1);
    };
    let mut i = 1;
    while i < spl.list.len() {
        let p1 = spl.list[i];
        i += 1;
        let p2 = spl.list[i];
        i += 1;
        expand(&mut bb, ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0));
        let p = spl.list[i];
        expand(&mut bb, p);
        i += 1;
    }
    if spl.sflag != 0 {
        // C: `arrow_bb(bz.sp, bz.list[0], 1)`
        let b = spline::arrow_bb(spl.sp, spl.list[0], 1.0);
        expand(&mut bb, b.0);
        expand(&mut bb, b.1);
    }
    if spl.eflag != 0 {
        // C: `arrow_bb(bz.ep, bz.list[bz.size - 1], 1)`
        let b = spline::arrow_bb(spl.ep, spl.list[spl.list.len() - 1], 1.0);
        expand(&mut bb, b.0);
        expand(&mut bb, b.1);
    }
    bb
}

/// C: `emit_background` — the page rectangle.
fn emit_background(
    out: &mut Vec<Prim>,
    graph: &Graph,
    clip: (Pt, Pt),
    scheme: &color::ColorScheme,
) {
    let bgcolor = graph
        .attr(&[], AttrCat::Graph, "bgcolor")
        .unwrap_or("")
        .to_string();
    let spec = if bgcolor.is_empty() {
        "white".to_string()
    } else {
        bgcolor.clone()
    };
    // truecolor device: a transparent background paints nothing
    if spec == "transparent" {
        return;
    }
    let fill = if bgcolor.is_empty() {
        Paint::Str("white")
    } else {
        to_paint(color::resolve(scheme, &spec))
    };
    let (ll, ur) = clip;
    out.push(Prim::Polygon {
        pts: vec![ll, (ll.0, ur.1), ur, (ur.0, ll.1)],
        style: Style::shape(fill, Paint::Str("transparent"), PENWIDTH_NORMAL, Pen::Solid),
        filled: true,
    });
}

/// C: `emit_view`'s default walk: each node, then for each out-edge the head
/// node and the edge (`ND_state` suppresses re-emission).
fn emit(graph: &Graph, nodes: &[NodeRt], edges: &[EdgeRt], clip: (Pt, Pt)) -> Vec<Prim> {
    let scheme = colorscheme_of(graph);
    let mut out: Vec<Prim> = Vec::new();
    emit_background(&mut out, graph, clip, &scheme);
    // C: `agfstout`/`agnxtout` walk `g->e_seq`, a Dttree on `agedgeseqcmpf`
    // (cgraph/edge.c:381-396): per tail, out-edges in ascending
    // (head AGSEQ, edge AGSEQ) — not the order the file listed them
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (ei, ge) in graph.edges.iter().enumerate() {
        out_edges[ge.tail].push(ei);
    }
    for list in out_edges.iter_mut() {
        list.sort_by_key(|&ei| (graph.edges[ei].head, ei));
    }
    let mut drawn = vec![false; nodes.len()];
    // C: `emit_node` skips a node whose own box does not overlap the page
    // (`node_in_box`, emit.c:1808 + 1636-1639, box from `init_bb_node`
    // emit.c:4136-4144).  A node whose `pos` is NaN has a NaN box, which
    // `boxf_overlap`'s comparisons all reject — so C omits it (and its
    // id slot stays spent), probed.
    let node_in_box = |n: &NodeRt| -> bool {
        let (ll, ur) = (
            (n.coord.0 - n.lw, n.coord.1 - n.ht / 2.0),
            (n.coord.0 + n.rw, n.coord.1 + n.ht / 2.0),
        );
        clip.1.0 >= ll.0 && ur.0 >= clip.0.0 && clip.1.1 >= ll.1 && ur.1 >= clip.0.1
    };
    // C's ids are `AGSEQ`: the creation order of each object kind, 1-based
    // (`getObjId`)
    for id in 0..nodes.len() {
        if !drawn[id] && node_in_box(&nodes[id]) {
            drawn[id] = true;
            emit_node(&mut out, graph, nodes, id, id + 1);
        }
        for &ei in &out_edges[id] {
            let ge = &graph.edges[ei];
            let head = ge.head;
            if !drawn[head] && node_in_box(&nodes[head]) {
                drawn[head] = true;
                emit_node(&mut out, graph, nodes, head, head + 1);
            }
            // C: `edge_in_box(e, job->clip)` (emit.c:2686) — the spline's bb or
            // an (unplaced counts too) label's box must overlap the page
            if !edge_in_box(&edges[ei], clip) {
                continue;
            }
            let title = edge_title(graph, ge);
            let comment = edge_comment(graph, ge);
            emit_edge(&mut out, edges, ei, ei + 1, title, comment);
        }
    }
    out
}

/// C: `emit_node` — the comment, the invis short-circuit, then the group.
fn emit_node(out: &mut Vec<Prim>, graph: &Graph, nodes: &[NodeRt], id: NodeId, seq: usize) {
    let n = &nodes[id];
    out.push(Prim::Comment(graph.node(id).name.clone()));
    if n.style.invisible {
        return;
    }
    let children = emit_node_prims(n);
    out.push(Prim::Group {
        id: format!("node{}", seq),
        class: "node",
        title: Some(graph.node(id).name.clone()),
        children,
    });
}

/// C: `svg_begin_edge`'s `<title>` — `strdup_and_subst_obj("\\E", e)` at emit
/// time (gvrender_core_svg.c:385), so the port names it prints are
/// `chkPort`'s `port.name` fields: the post-colon part of the attribute, or
/// the whole attribute when there is no colon, and only when non-empty
/// (`has_tp`, labels.c:316-320).
fn edge_title(graph: &Graph, e: &crate::cgraph::model::Edge) -> String {
    let directed = matches!(graph.kind, GraphKind::Digraph);
    let arrow = if directed { "->" } else { "--" };
    let (_, _, tname) = shape::chk_port(e.attrs.get("tailport").unwrap_or(""));
    let (_, _, hname) = shape::chk_port(e.attrs.get("headport").unwrap_or(""));
    format!(
        "{}{}{}{}{}{}{}",
        graph.node(e.tail).name,
        if tname.is_empty() { "" } else { ":" },
        tname,
        arrow,
        graph.node(e.head).name,
        if hname.is_empty() { "" } else { ":" },
        hname
    )
}

/// C: `emit_edge`'s comment — `agnameof(agtail) -> agnameof(aghead)`, without
/// ports (ports only appear in the `<title>`, through `\E`).
fn edge_comment(graph: &Graph, e: &crate::cgraph::model::Edge) -> String {
    let arrow = if matches!(graph.kind, GraphKind::Digraph) {
        "->"
    } else {
        "--"
    };
    format!(
        "{}{}{}",
        graph.node(e.tail).name,
        arrow,
        graph.node(e.head).name
    )
}

/// C: `emit_edge` — the `tail->head` comment, then the group.
fn emit_edge(
    out: &mut Vec<Prim>,
    edges: &[EdgeRt],
    index: usize,
    seq: usize,
    title: String,
    comment: String,
) {
    let e = &edges[index];
    out.push(Prim::Comment(comment));
    if e.style.invisible {
        return;
    }
    // C: emit_begin_edge emits the group even when ED_spl is NULL (the
    // nop-failure page), with only the title inside
    let children = emit_edge_prims(e);
    out.push(Prim::Group {
        id: format!("edge{}", seq),
        class: "edge",
        title: Some(title.clone()),
        children,
    });
}

#[cfg(test)]
mod spline_bb_tests {
    use super::spline_bb;
    use crate::rich::spline::Bezier;

    /// A straight line's `bezier_bb` (emit.c:4076-4110): midpoint of the two
    /// control points, then the segment's end point — for collinear points the
    /// same box as the control-point hull.
    #[test]
    fn straight_line_spline_bb_matches_the_control_hull() {
        let spl = Bezier {
            list: vec![(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 0.0)],
            sflag: 0,
            eflag: 0,
            sp: (0.0, 0.0),
            ep: (30.0, 0.0),
        };
        assert_eq!(spline_bb(&spl), ((0.0, 0.0), (30.0, 0.0)));
    }

    /// A bulging control point is *not* in the box: C takes the midpoint of
    /// the pair and the second control point, so a lone outlying cp[1] only
    /// pulls the box to (midpoint, cp[2]).
    #[test]
    fn bulging_control_point_is_clipped_to_the_midpoint() {
        let spl = Bezier {
            list: vec![(0.0, 0.0), (0.0, 100.0), (10.0, 0.0), (30.0, 0.0)],
            sflag: 0,
            eflag: 0,
            sp: (0.0, 0.0),
            ep: (30.0, 0.0),
        };
        assert_eq!(spline_bb(&spl), ((0.0, 0.0), (30.0, 50.0)));
    }

    /// `init_splines_bb`'s arrow expansion (emit.c:4114-4121): with an end
    /// arrow the box grows to `arrow_bb(ep, list[last], 1)`.  For the
    /// degenerate direction u == ep the EPSILON nudge points the arrow
    /// (10, 10), so the corners span (24.9999995, -5.0000005) to
    /// (45.0000015, 15.0000015) around the end point (30, 0).
    #[test]
    fn end_arrow_grows_the_spline_bb() {
        let spl = Bezier {
            list: vec![(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 0.0)],
            sflag: 0,
            eflag: crate::rich::spline::ARR_TYPE_NORM,
            sp: (0.0, 0.0),
            ep: (30.0, 0.0),
        };
        let bb = spline_bb(&spl);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(close(bb.0.0, 0.0) && close(bb.0.1, -5.0), "{bb:?}");
        assert!(close(bb.1.0, 45.0) && close(bb.1.1, 15.0), "{bb:?}");
    }
}
