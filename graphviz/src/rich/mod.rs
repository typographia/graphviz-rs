//! The layout→render data layer: [`RichResult`] is the format-agnostic
pub mod color;
pub mod color_names;
pub mod layers;
pub mod spline;
use crate::cgraph::model::{AttrCat, Graph, GraphKind, LabelAnchor, NodeId, RenderChannel};
use crate::common::shape::{self, Pt, html, text};
use crate::common::textspan::Font;
use crate::common::warn_stderr;
use crate::common::xlabel;
use crate::layout_storage::LayoutView;
use crate::render::fmt::{fmt_f_into, fmt_g};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
pub const DEFAULT_COLOR: &str = "black";
pub const DEFAULT_FILL: &str = "lightgrey";
pub const PENWIDTH_NORMAL: f64 = 1.0;
pub const PENWIDTH_BOLD: f64 = 2.0;
pub const DEFAULT_PAD: f64 = 4.0;
pub const DEFAULT_NODESEP: f64 = 0.25;
pub const POINTS_PER_INCH: f64 = 72.0;
pub const DEFAULT_DPI: f64 = 72.0;
pub const SVG_DEFAULT_MARGIN: Pt = (0.0, 0.0);
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Str(std::borrow::Cow<'static, str>),
    Rgba([u8; 4]),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pen {
    #[default]
    Solid,
    Dashed,
    Dotted,
    None,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub radial: bool,
    pub stop: Paint,
    pub angle: i32,
    pub frac: f64,
}
#[derive(Clone, Debug, Default)]
pub struct Style {
    pub fill: Paint,
    pub stroke: Paint,
    pub penwidth: f64,
    pub pen: Pen,
    pub gradient: Option<Gradient>,
}
impl Style {
    pub fn shape(fill: Paint, stroke: Paint, penwidth: f64, pen: Pen) -> Style {
        Style {
            fill,
            stroke,
            penwidth,
            pen,
            gradient: None,
        }
    }
}
impl Default for Paint {
    fn default() -> Self {
        Paint::Str(DEFAULT_COLOR.into())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    GDraw,
    GLabel,
    CDraw,
    CLabel,
    NDraw,
    NLabel,
    EDraw,
    ELabel,
    TDraw,
    HDraw,
    TLabel,
    HLabel,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum XdotTarget {
    Graph,
    Cluster(usize),
    Node(usize),
    Edge(usize),
}
#[derive(Clone, Debug)]
pub enum Prim {
    Comment(String),
    Role(Role),
    ClusterRank(usize),
    RawStyle(Vec<String>),
    NodeShape {
        is_box: bool,
        is_ellipse: bool,
        styled: bool,
    },
    Ellipse {
        p0: Pt,
        p1: Pt,
        style: Style,
        filled: bool,
    },
    Polygon {
        pts: Vec<Pt>,
        style: Style,
        filled: bool,
    },
    Polyline {
        pts: Vec<Pt>,
        style: Style,
    },
    Path {
        pts: Vec<Pt>,
        style: Style,
        filled: bool,
    },
    Image {
        name: String,
        ll: Pt,
        ur: Pt,
    },
    Raw(String),
    Text {
        pos: Pt,
        just: char,
        text: String,
        font: Font,
        fontsize: f64,
        color: Paint,
        width: f64,
        yoffset_centerline: f64,
    },
    Group {
        id: String,
        class: String,
        title: Option<String>,
        xdot: XdotTarget,
        children: Vec<Prim>,
    },
    PushObjId,
    PopObjId,
    CloseGraphAnchor,
    /// Optional rendering channel wrapper (opacity/visibility); emitted only
    /// when a layout engine publishes a non-default channel (G-INF-02).
    Channel {
        opacity: Option<f64>,
        visible: Option<bool>,
        children: Vec<Prim>,
    },
    Anchor {
        id: Option<String>,
        href: Option<String>,
        tooltip: Option<String>,
        target: Option<String>,
        map: Option<MapArea>,
        children: Vec<Prim>,
        generated_anchor: bool,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapShape {
    Rectangle,
    Circle,
    Polygon,
}
#[derive(Clone, Debug)]
pub struct MapGeom {
    pub shape: MapShape,
    pub points: Vec<Pt>,
}
#[derive(Clone, Debug)]
pub struct MapArea {
    pub poly: Vec<MapGeom>,
    pub rect: Option<(Pt, Pt)>,
    pub last: bool,
}
#[derive(Clone, Debug)]
pub struct PageInfo {
    pub width: u32,
    pub height: u32,
    pub page_bb: ((i64, i64), (i64, i64)),
    pub translation: Pt,
    pub clip: (Pt, Pt),
    pub page_box: (Pt, Pt),
    pub dpi: f64,
    pub zoom: f64,
    pub scale: f64,
    pub canvas_ll: Pt,
    pub rotation: i32,
}
impl PageInfo {
    pub fn translation_for(&self, y_down: bool) -> Pt {
        if y_down {
            return self.translation;
        }
        if self.rotation != 0 {
            return (
                self.canvas_ll.0 / self.zoom - self.clip.0.0,
                self.translation.1,
            );
        }
        (
            self.translation.0,
            self.canvas_ll.1 / self.zoom - self.clip.0.1,
        )
    }
    pub fn ptf(&self, p: Pt, y_down: bool) -> Pt {
        let t = self.translation_for(y_down);
        let dev = self.dpi / 72.0;
        let sy = if y_down { -dev } else { dev };
        if self.rotation != 0 {
            (-(p.1 + t.1) * self.zoom * dev, (p.0 + t.0) * self.zoom * sy)
        } else {
            ((p.0 + t.0) * self.zoom * dev, (p.1 + t.1) * self.zoom * sy)
        }
    }
}
#[derive(Clone, Debug)]
pub struct LayerPage {
    pub id: String,
    pub num: usize,
    pub graph_id: String,
    pub prims: Vec<Prim>,
}
pub struct RichResult {
    pub page: PageInfo,
    pub comment: Option<String>,
    pub title: Option<String>,
    pub stylesheet: Option<String>,
    pub boundary: Option<String>,
    pub error_seen: bool,
    pub graph_map: Option<(String, Option<String>, Option<String>, Option<String>)>,
    pub graph_id: String,
    pub graph_class: Option<String>,
    pub prims: Vec<Prim>,
    pub layers: Vec<LayerPage>,
    pub layer_total: usize,
    pub(crate) device_colors: color::DeviceColors,
}
impl RichResult {
    pub fn raw_lines(&self) -> Vec<String> {
        fn walk(prims: &[Prim], out: &mut Vec<String>) {
            for p in prims {
                match p {
                    Prim::Raw(text) => out.push(text.clone()),
                    Prim::Group { children, .. }
                    | Prim::Anchor { children, .. }
                    | Prim::Channel { children, .. } => {
                        walk(children, out);
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.prims, &mut out);
        out
    }
    pub fn to_svg_compat(&self, w: &mut dyn io::Write, inline: bool) -> io::Result<()> {
        if let Some(why) = &self.boundary {
            return Err(io::Error::other(why.clone()));
        }
        let mut out: Vec<u8> = Vec::new();
        self.write_svg(&mut out, inline);
        w.write_all(&out)
    }
    fn write_svg(&self, out: &mut Vec<u8>, inline: bool) {
        if !inline {
            out.extend_from_slice(
                b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n",
            );
            if let Some(sheet) = &self.stylesheet {
                out.extend_from_slice(b"<?xml-stylesheet href=\"");
                push_model_bytes(out, sheet);
                out.extend_from_slice(b"\" type=\"text/css\"?>\n");
            }
            out.extend_from_slice(b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\"\n \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n");
        }
        out.extend_from_slice(b"<!-- Generated by graphviz version ");
        out.extend_from_slice(crate::VERSION.as_bytes());
        out.extend_from_slice(b" (");
        out.extend_from_slice(crate::BUILD_DATE.as_bytes());
        out.extend_from_slice(b")\n -->\n");
        out.extend_from_slice(b"<!--");
        if let Some(title) = &self.title {
            out.extend_from_slice(b" Title: ");
            escape_xml(out, title, false, true, true);
        }
        out.extend_from_slice(b" Pages: 1 -->\n");
        out.extend_from_slice(b"<svg width=\"");
        out.extend_from_slice((self.page.width as i32).to_string().as_bytes());
        out.extend_from_slice(b"pt\" height=\"");
        out.extend_from_slice((self.page.height as i32).to_string().as_bytes());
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
        if inline {
            out.extend_from_slice(b"\">\n");
        } else {
            out.extend_from_slice(b"\" xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">\n");
        }
        let multi = self.layers.len() > 1;
        let mut gradients = GradientIds::default();
        for layer in &self.layers {
            if multi {
                out.extend_from_slice(b"<g id=\"");
                escape_xml(out, &layer.id, false, true, true);
                out.extend_from_slice(b"\" class=\"layer\">\n");
            }
            let idx = (layer.num > 1).then_some(layer.id.as_str());
            self.write_page(out, &layer.graph_id, &layer.prims, idx, &mut gradients);
            if multi {
                out.extend_from_slice(b"</g>\n");
            }
        }
        out.extend_from_slice(b"</svg>\n");
    }
    fn write_page(
        &self,
        out: &mut Vec<u8>,
        graph_id: &str,
        prims: &[Prim],
        layer_idx: Option<&str>,
        gradients: &mut GradientIds,
    ) {
        out.extend_from_slice(b"<g id=\"");
        escape_xml(out, graph_id, false, true, true);
        out.extend_from_slice(b"\" class=\"graph");
        if let Some(cls) = &self.graph_class {
            out.push(b' ');
            escape_xml(out, cls, false, true, true);
        }
        out.extend_from_slice(b"\" transform=\"scale(");
        out.extend_from_slice(
            format!(
                "{} {}",
                fmt_g(self.page.scale, 6),
                fmt_g(self.page.scale, 6)
            )
            .as_bytes(),
        );
        out.extend_from_slice(format!(") rotate({}) translate(", -self.page.rotation).as_bytes());
        print_double_into(out, self.page.translation.0);
        out.push(b' ');
        print_double_into(out, -self.page.translation.1);
        out.extend_from_slice(b")\">\n");
        if let Some(title) = &self.title {
            out.extend_from_slice(b"<title>");
            escape_xml(out, title, false, true, true);
            out.extend_from_slice(b"</title>\n");
        }
        if let Some(comment) = &self.comment {
            write_comment(out, comment);
        }
        if let Some((_, href, tooltip, target)) = &self.graph_map {
            out.extend_from_slice(b"<g id=\"a_");
            escape_xml(out, graph_id, false, true, true);
            out.extend_from_slice(b"\"><a");
            if let Some(href) = href.as_deref().filter(|h| !h.is_empty()) {
                out.extend_from_slice(b" xlink:href=\"");
                escape_xml(out, href, false, false, false);
                out.push(b'"');
            }
            if let Some(tooltip) = tooltip.as_deref().filter(|t| !t.is_empty()) {
                out.extend_from_slice(b" xlink:title=\"");
                escape_xml(out, tooltip, true, true, true);
                out.push(b'"');
            }
            if let Some(target) = target.as_deref().filter(|t| !t.is_empty()) {
                out.extend_from_slice(b" target=\"");
                escape_xml(out, target, false, true, true);
                out.push(b'"');
            }
            out.extend_from_slice(b">\n");
        }
        let graph_map_present = self.graph_map.is_some();
        let base_state = SvgState {
            obj_id: Some(Arc::from(graph_id)),
            rotation: self.page.rotation,
            layer_idx: layer_idx.map(Arc::from),
            gradients: *gradients,
            ..SvgState::default()
        };
        #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
        {
            let (buffers, final_gradients) =
                render_prims_parallel(prims, base_state, graph_map_present);
            for buf in buffers {
                out.extend_from_slice(&buf);
            }
            *gradients = final_gradients;
        }
        #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
        {
            let mut st = base_state;
            for prim in prims {
                write_page_prim(out, prim, &mut st, graph_map_present);
            }
            *gradients = st.gradients;
        }
        out.extend_from_slice(b"</g>\n");
    }
}
pub(crate) fn print_double_into(out: &mut Vec<u8>, v: f64) {
    drawing_ir::emit::print_double_into(out, v);
}

fn write_comment(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(b"<!-- ");
    escape_xml(out, s, false, true, true);
    out.extend_from_slice(b" -->\n");
}
fn push_model_bytes(out: &mut Vec<u8>, s: &str) {
    out.extend(s.chars().map(|c| {
        debug_assert!(
            c as u32 <= 0xFF,
            "model holds a char above U+00FF: non-Latin-1 projection"
        );
        c as u8
    }));
}
pub(crate) fn escape_xml(out: &mut Vec<u8>, s: &str, raw: bool, dash: bool, nbsp: bool) {
    drawing_ir::emit::escape_xml(
        out,
        s,
        drawing_ir::emit::XmlEscapeOptions::graphviz(raw, dash, nbsp),
    );
}
fn grstyle(out: &mut Vec<u8>, style: &Style, filled: bool, obj_id: Option<&str>, gid: Option<u64>) {
    out.extend_from_slice(b" fill=\"");
    if filled {
        if let (Some(g), Some(gid)) = (style.gradient.as_ref(), gid) {
            out.extend_from_slice(b"url(#");
            print_obj_id(out, obj_id);
            out.extend_from_slice(
                format!("{}_{gid})", if g.radial { "r" } else { "l" }).as_bytes(),
            );
        } else {
            print_paint(out, &style.fill);
            if let Paint::Rgba(c) = &style.fill
                && c[3] > 0
                && c[3] < 255
            {
                out.extend_from_slice(b"\" fill-opacity=\"");
                fmt_f_into(out, c[3] as f64 / 255.0, 6);
            }
        }
    } else {
        out.extend_from_slice(b"none");
    }
    out.extend_from_slice(b"\" stroke=\"");
    print_paint(out, &style.stroke);
    if !((style.penwidth - PENWIDTH_NORMAL).abs() < 0.005) {
        out.extend_from_slice(b"\" stroke-width=\"");
        print_double_into(out, style.penwidth);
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
        fmt_f_into(out, c[3] as f64 / 255.0, 6);
    }
    out.push(b'"');
}
#[derive(Clone, Copy, Debug, Default)]
struct GradientIds {
    linear: u64,
    radial: u64,
}
#[derive(Clone, Default)]
struct SvgState {
    obj_id: Option<Arc<str>>,
    obj_stack: Vec<Option<Arc<str>>>,
    rotation: i32,
    layer_idx: Option<Arc<str>>,
    gradients: GradientIds,
}
impl SvgState {
    fn next_linear(&mut self) -> u64 {
        let id = self.gradients.linear;
        self.gradients.linear += 1;
        id
    }
    fn next_radial(&mut self) -> u64 {
        let id = self.gradients.radial;
        self.gradients.radial += 1;
        id
    }
    fn enter(&mut self, id: &str) {
        self.obj_stack.push(self.obj_id.take());
        self.obj_id = Some(Arc::from(id));
    }
    fn leave(&mut self) {
        self.obj_id = self.obj_stack.pop().flatten();
    }
}
fn write_page_prim(out: &mut Vec<u8>, prim: &Prim, st: &mut SvgState, graph_map: bool) {
    if matches!(prim, Prim::CloseGraphAnchor) {
        if graph_map {
            out.extend_from_slice(b"</a>\n</g>\n");
        }
        return;
    }
    write_prim(out, prim, st);
}
#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn simulate_prim(prim: &Prim, st: &mut SvgState) {
    match prim {
        Prim::PushObjId => st.obj_stack.push(st.obj_id.take()),
        Prim::PopObjId => st.obj_id = st.obj_stack.pop().flatten(),
        Prim::Ellipse { style, filled, .. }
        | Prim::Polygon { style, filled, .. }
        | Prim::Path { style, filled, .. } => {
            if let Some(g) = gradient_of(style, *filled) {
                if g.radial {
                    let _ = st.next_radial();
                } else {
                    let _ = st.next_linear();
                }
            }
        }
        Prim::Group { id, children, .. } => {
            st.enter(id);
            for child in children {
                simulate_prim(child, st);
            }
            st.leave();
        }
        Prim::Anchor { children, .. } => {
            for child in children {
                simulate_prim(child, st);
            }
        }
        Prim::Channel {
            visible, children, ..
        } => {
            if matches!(*visible, Some(false)) {
                return;
            }
            for child in children {
                simulate_prim(child, st);
            }
        }
        _ => {}
    }
}
#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
struct SvgChunk {
    start: usize,
    end: usize,
    state: SvgState,
}
#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn render_prims_parallel(
    prims: &[Prim],
    base: SvgState,
    graph_map: bool,
) -> (Vec<Vec<u8>>, GradientIds) {
    if prims.is_empty() {
        return (Vec::new(), base.gradients);
    }
    const PAR_CHUNKS: usize = 64;
    let chunk_size = prims.len().div_ceil(PAR_CHUNKS).max(1);
    let chunk_count = prims.len().div_ceil(chunk_size);
    let mut chunks = Vec::with_capacity(chunk_count);
    let mut st = base;
    for chunk in 0..chunk_count {
        let start = chunk * chunk_size;
        let end = (start + chunk_size).min(prims.len());
        chunks.push(SvgChunk {
            start,
            end,
            state: st.clone(),
        });
        for prim in &prims[start..end] {
            simulate_prim(prim, &mut st);
        }
    }
    let final_gradients = st.gradients;
    let rendered = crate::common::datapar::par_map_exact(&chunks, |_, chunk| {
        let mut st = chunk.state.clone();
        let mut buf = Vec::new();
        for prim in &prims[chunk.start..chunk.end] {
            write_page_prim(&mut buf, prim, &mut st, graph_map);
        }
        buf
    });
    (rendered, final_gradients)
}
fn print_obj_id(out: &mut Vec<u8>, obj_id: Option<&str>) {
    if let Some(id) = obj_id {
        escape_xml(out, id, false, true, true);
        out.push(b'_');
    }
}
fn print_gradient_color(out: &mut Vec<u8>, color: &Paint) {
    match color {
        Paint::Str(s) => out.extend_from_slice(if *s == "transparent" {
            b"black".as_slice()
        } else {
            s.as_bytes()
        }),
        Paint::Rgba(c) => {
            out.extend_from_slice(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]).as_bytes())
        }
    }
}
fn print_stop(out: &mut Vec<u8>, offset: f64, color: &Paint) {
    if (offset - 0.0).abs() < 0.0005 {
        out.extend_from_slice(b"<stop offset=\"0\" style=\"stop-color:");
    } else if (offset - 1.0).abs() < 0.0005 {
        out.extend_from_slice(b"<stop offset=\"1\" style=\"stop-color:");
    } else {
        out.extend_from_slice(b"<stop offset=\"");
        fmt_f_into(out, offset, 3);
        out.extend_from_slice(b"\" style=\"stop-color:");
    }
    print_gradient_color(out, color);
    out.extend_from_slice(b";stop-opacity:");
    match color {
        Paint::Rgba(c) if c[3] < 255 => fmt_f_into(out, c[3] as f64 / 255.0, 6),
        Paint::Str(s) if *s == "transparent" => out.extend_from_slice(b"0"),
        _ => out.extend_from_slice(b"1."),
    }
    out.extend_from_slice(b";\"/>\n");
}
fn gradient_points(a: &[Pt], angle: f64) -> (Pt, Pt) {
    drawing_ir::emit::linear_gradient_endpoints(a, angle)
}
fn gradient_of(style: &Style, filled: bool) -> Option<&Gradient> {
    if !filled {
        return None;
    }
    style.gradient.as_ref()
}
fn write_grad_defs(
    out: &mut Vec<u8>,
    style: &Style,
    filled: bool,
    obj_id: Option<&str>,
    st: &mut SvgState,
    pts: &[Pt],
) -> Option<u64> {
    let g = gradient_of(style, filled)?;
    if g.radial {
        Some(write_rgrad_defs(out, g, &style.fill, obj_id, st))
    } else {
        Some(write_lin_defs(out, g, &style.fill, obj_id, st, pts))
    }
}
fn write_lin_defs(
    out: &mut Vec<u8>,
    g: &Gradient,
    fill: &Paint,
    obj_id: Option<&str>,
    st: &mut SvgState,
    pts: &[Pt],
) -> u64 {
    let id = st.next_linear();
    let angle = g.angle as f64 * std::f64::consts::PI / 180.0;
    let (g0, g1) = gradient_points(pts, angle);
    out.extend_from_slice(b"<defs>\n<linearGradient id=\"");
    print_obj_id(out, obj_id);
    out.extend_from_slice(format!("l_{id}\" gradientUnits=\"userSpaceOnUse\" ").as_bytes());
    out.extend_from_slice(b"x1=\"");
    print_double_into(out, g0.0);
    out.extend_from_slice(b"\" y1=\"");
    print_double_into(out, g0.1);
    out.extend_from_slice(b"\" x2=\"");
    print_double_into(out, g1.0);
    out.extend_from_slice(b"\" y2=\"");
    print_double_into(out, g1.1);
    out.extend_from_slice(b"\" >\n");
    print_stop(out, if g.frac > 0.0 { g.frac - 0.001 } else { 0.0 }, fill);
    print_stop(out, if g.frac > 0.0 { g.frac } else { 1.0 }, &g.stop);
    out.extend_from_slice(b"</linearGradient>\n</defs>\n");
    id
}
#[cfg(test)]
fn radial_gradient_focus_for_test(angle: i32) -> (f64, f64) {
    drawing_ir::emit::radial_gradient_focus(angle)
}
#[cfg(test)]
fn anchor_token_for_test(just: char) -> &'static str {
    drawing_ir::emit::anchor_from_justification(just)
}
fn write_rgrad_defs(
    out: &mut Vec<u8>,
    g: &Gradient,
    fill: &Paint,
    obj_id: Option<&str>,
    st: &mut SvgState,
) -> u64 {
    let id = st.next_radial();
    let (ifx, ify) = drawing_ir::emit::radial_gradient_focus(g.angle);
    out.extend_from_slice(b"<defs>\n<radialGradient id=\"");
    print_obj_id(out, obj_id);
    out.extend_from_slice(b"r_");
    out.extend_from_slice(id.to_string().as_bytes());
    out.extend_from_slice(b"\" cx=\"50%\" cy=\"50%\" r=\"75%\" fx=\"");
    fmt_f_into(out, ifx, 0);
    out.extend_from_slice(b"%\" fy=\"");
    fmt_f_into(out, ify, 0);
    out.extend_from_slice(b"%\">\n");
    print_stop(out, 0.0, fill);
    print_stop(out, 1.0, &g.stop);
    out.extend_from_slice(b"</radialGradient>\n</defs>\n");
    id
}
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
                fmt_f_into(out, c[3] as f64 / 255.0, 6);
                out.push(b'"');
            }
        }
    }
}
fn bzptarray(out: &mut Vec<u8>, pts: &[Pt]) {
    let mut c = b'M';
    for (i, p) in pts.iter().enumerate() {
        out.push(c);
        print_double_into(out, p.0);
        out.push(b',');
        print_double_into(out, -p.1);
        c = if i == 0 { b'C' } else { b' ' };
    }
}
fn write_text_decoration(out: &mut Vec<u8>, flags: u32) {
    use crate::common::textspan::{HTML_OL, HTML_S, HTML_SUB, HTML_SUP, HTML_UL};
    if flags & (HTML_UL | HTML_S | HTML_OL) != 0 {
        out.extend_from_slice(b" text-decoration=\"");
        let mut comma = false;
        if flags & HTML_UL != 0 {
            out.extend_from_slice(b"underline");
            comma = true;
        }
        if flags & HTML_OL != 0 {
            if comma {
                out.push(b',');
            }
            out.extend_from_slice(b"overline");
            comma = true;
        }
        if flags & HTML_S != 0 {
            if comma {
                out.push(b',');
            }
            out.extend_from_slice(b"line-through");
        }
        out.push(b'"');
    }
    if flags & HTML_SUP != 0 {
        out.extend_from_slice(b" baseline-shift=\"super\"");
    }
    if flags & HTML_SUB != 0 {
        out.extend_from_slice(b" baseline-shift=\"sub\"");
    }
}
fn write_prim(out: &mut Vec<u8>, prim: &Prim, st: &mut SvgState) {
    match prim {
        Prim::Comment(s) => write_comment(out, s),
        Prim::PushObjId => st.obj_stack.push(st.obj_id.take()),
        Prim::PopObjId => st.obj_id = st.obj_stack.pop().flatten(),
        Prim::Ellipse {
            p0,
            p1,
            style,
            filled,
        } => {
            let oid = st.obj_id.clone();
            let gid = write_grad_defs(out, style, *filled, oid.as_deref(), st, &[*p0, *p1]);
            out.extend_from_slice(b"<ellipse");
            grstyle(out, style, *filled, oid.as_deref(), gid);
            out.extend_from_slice(b" cx=\"");
            print_double_into(out, p0.0);
            out.extend_from_slice(b"\" cy=\"");
            print_double_into(out, -p0.1);
            out.extend_from_slice(b"\" rx=\"");
            print_double_into(out, p1.0 - p0.0);
            out.extend_from_slice(b"\" ry=\"");
            print_double_into(out, p1.1 - p0.1);
            out.extend_from_slice(b"\"/>\n");
        }
        Prim::Polygon { pts, style, filled } => {
            let oid = st.obj_id.clone();
            let gid = write_grad_defs(out, style, *filled, oid.as_deref(), st, pts);
            out.extend_from_slice(b"<polygon");
            grstyle(out, style, *filled, oid.as_deref(), gid);
            out.extend_from_slice(b" points=\"");
            for p in pts {
                print_double_into(out, p.0);
                out.push(b',');
                print_double_into(out, -p.1);
                out.push(b' ');
            }
            print_double_into(out, pts[0].0);
            out.push(b',');
            print_double_into(out, -pts[0].1);
            out.extend_from_slice(b"\"/>\n");
        }
        Prim::Polyline { pts, style } => {
            out.extend_from_slice(b"<polyline");
            let oid = st.obj_id.clone();
            grstyle(out, style, false, oid.as_deref(), None);
            out.extend_from_slice(b" points=\"");
            for (i, p) in pts.iter().enumerate() {
                print_double_into(out, p.0);
                out.push(b',');
                print_double_into(out, -p.1);
                if i + 1 != pts.len() {
                    out.push(b' ');
                }
            }
            out.extend_from_slice(b"\"/>\n");
        }
        Prim::Path { pts, style, filled } => {
            let oid = st.obj_id.clone();
            let gid = write_grad_defs(out, style, *filled, oid.as_deref(), st, pts);
            out.extend_from_slice(b"<path");
            grstyle(out, style, *filled, oid.as_deref(), gid);
            out.extend_from_slice(b" d=\"");
            bzptarray(out, pts);
            out.extend_from_slice(b"\"/>\n");
        }
        Prim::Raw(text) => out.extend_from_slice(text.as_bytes()),
        Prim::Image { name, ll, ur } => {
            let width = ur.0 - ll.0;
            let height = ur.1 - ll.1;
            let g = |v: f64| fmt_g(v, 6).into_bytes();
            out.extend_from_slice(b"<image xlink:href=\"");
            escape_xml(out, name, false, false, false);
            if st.rotation != 0 {
                out.extend_from_slice(b"\" width=\"");
                out.extend_from_slice(&g(height));
                out.extend_from_slice(b"px\" height=\"");
                out.extend_from_slice(&g(width));
                out.extend_from_slice(b"px\" preserveAspectRatio=\"xMidYMid meet\" x=\"");
                out.extend_from_slice(&g(ll.0));
                out.extend_from_slice(b"\" y=\"");
                out.extend_from_slice(&g(-ur.1));
                out.extend_from_slice(b"\" transform=\"rotate(");
                out.extend_from_slice(st.rotation.to_string().as_bytes());
                out.push(b' ');
                out.extend_from_slice(&g(ll.0));
                out.push(b' ');
                out.extend_from_slice(&g(-ur.1));
                out.extend_from_slice(b")\"/>\n");
            } else {
                out.extend_from_slice(b"\" width=\"");
                out.extend_from_slice(&g(width));
                out.extend_from_slice(b"px\" height=\"");
                out.extend_from_slice(&g(height));
                out.extend_from_slice(b"px\" preserveAspectRatio=\"xMinYMin meet\" x=\"");
                out.extend_from_slice(&g(ll.0));
                out.extend_from_slice(b"\" y=\"");
                out.extend_from_slice(&g(-ur.1));
                out.extend_from_slice(b"\"/>\n");
            }
        }
        Prim::Text {
            pos,
            just,
            text,
            font,
            fontsize,
            color,
            ..
        } => {
            out.extend_from_slice(b"<text xml:space=\"preserve\"");
            out.extend_from_slice(b" text-anchor=\"");
            out.extend_from_slice(drawing_ir::emit::anchor_from_justification(*just).as_bytes());
            out.push(b'"');
            out.extend_from_slice(b" x=\"");
            print_double_into(out, pos.0);
            out.extend_from_slice(b"\" y=\"");
            print_double_into(out, -pos.1);
            out.extend_from_slice(b"\"");
            let alias = crate::common::textspan::translate_postscript_fontname(&font.name);
            match alias {
                Some(p_a) => {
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
                    write_text_decoration(out, flags);
                }
                None => {
                    out.extend_from_slice(b" font-family=\"");
                    push_model_bytes(out, &font.name);
                    out.push(b'"');
                    if font.flags & crate::common::textspan::HTML_BF != 0 {
                        out.extend_from_slice(b" font-weight=\"bold\"");
                    }
                    if font.flags & crate::common::textspan::HTML_IF != 0 {
                        out.extend_from_slice(b" font-style=\"italic\"");
                    }
                    write_text_decoration(out, font.flags);
                }
            }
            out.extend_from_slice(b" font-size=\"");
            fmt_f_into(out, *fontsize, 2);
            out.extend_from_slice(b"\"");
            text_fill(out, color);
            out.push(b'>');
            escape_xml(out, text, true, true, true);
            out.extend_from_slice(b"</text>\n");
        }
        Prim::Role(_) | Prim::NodeShape { .. } | Prim::RawStyle(_) | Prim::ClusterRank(_) => {}
        Prim::Group {
            id,
            class,
            title,
            children,
            ..
        } => {
            out.extend_from_slice(b"<g id=\"");
            escape_xml(out, id, false, true, true);
            if (class == "node" || class.starts_with("node ")) && st.layer_idx.is_some() {
                out.push(b'_');
                escape_xml(
                    out,
                    st.layer_idx.as_deref().unwrap_or(""),
                    false,
                    true,
                    true,
                );
            }
            out.extend_from_slice(b"\" class=\"");
            out.extend_from_slice(class.as_bytes());
            out.extend_from_slice(b"\">\n");
            if let Some(title) = title {
                out.extend_from_slice(b"<title>");
                escape_xml(out, title, false, true, true);
                out.extend_from_slice(b"</title>\n");
            }
            st.enter(id);
            for child in children {
                write_prim(out, child, st);
            }
            st.leave();
            out.extend_from_slice(b"</g>\n");
        }
        Prim::Anchor {
            id,
            href,
            tooltip,
            target,
            children,
            ..
        } => {
            out.push(b'<');
            out.extend_from_slice(b"g");
            if let Some(id) = id {
                out.extend_from_slice(b" id=\"a_");
                escape_xml(out, id, false, true, true);
                out.push(b'"');
            }
            out.push(b'>');
            out.extend_from_slice(b"<a");
            if let Some(href) = href.as_deref().filter(|h| !h.is_empty()) {
                out.extend_from_slice(b" xlink:href=\"");
                escape_xml(out, &href, false, false, false);
                out.push(b'"');
            }
            if let Some(tooltip) = tooltip.as_deref().filter(|t| !t.is_empty()) {
                out.extend_from_slice(b" xlink:title=\"");
                escape_xml(out, &tooltip, true, true, true);
                out.push(b'"');
            }
            if let Some(target) = target.as_deref().filter(|t| !t.is_empty()) {
                out.extend_from_slice(b" target=\"");
                escape_xml(out, &target, false, true, true);
                out.push(b'"');
            }
            out.extend_from_slice(b">\n");
            for child in children {
                write_prim(out, child, st);
            }
            out.extend_from_slice(b"</a>\n</g>\n");
        }
        Prim::Channel {
            opacity,
            visible,
            children,
        } => {
            if matches!(visible, Some(false)) {
                return;
            }
            if let Some(opacity) = opacity {
                out.extend_from_slice(b"<g opacity=\"");
                out.extend_from_slice(fmt_g(opacity.clamp(0.0, 1.0), 6).as_bytes());
                out.extend_from_slice(b"\">\n");
                for child in children {
                    write_prim(out, child, st);
                }
                out.extend_from_slice(b"</g>\n");
            } else {
                for child in children {
                    write_prim(out, child, st);
                }
            }
        }
        Prim::CloseGraphAnchor => {}
    }
}
use shape::{Field, Shape};
use text::TextLabel;
pub struct NodeRt {
    pub coord: Pt,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub width: f64,
    pub height: f64,
    pub outline_width: f64,
    pub outline_height: f64,
    pub shape: Shape,
    pub label: TextLabel,
    pub penwidth: f64,
    pub penwidth_set: bool,
    pub style: NodeStyle,
    pub colors: ObjectColors,
    pub gradient: Option<Gradient>,
    pub scheme: color::ColorScheme,
    pub xlabel: Option<TextLabel>,
    pub fill_name: Option<String>,
    pub image: Option<NodeImage>,
    pub epsf: Option<crate::common::epsf::Desc>,
    pub tala_lines: Vec<(Pt, Pt)>,
    pub tala_label_center: Option<Pt>,
    pub tala_icon: Option<Box<TalaIcon>>,
    pub tala_table: Option<Box<TalaTable>>,
    pub label_anchor: Option<LabelAnchor>,
}
impl NodeRt {
    fn fill_name(&self) -> &str {
        self.fill_name.as_deref().unwrap_or(DEFAULT_FILL)
    }
    /// Reconstruct the shape dimension view from the node fields.
    ///
    /// `NodeDims` used to be stored as a duplicate copy of `width`, `height`,
    /// `outline_*`, `lw`, `rw`, `ht` and `penwidth`. Building it on demand keeps
    /// a single source of truth and keeps `NodeRt` small (T-110).
    fn dims(&self) -> shape::NodeDims {
        shape::NodeDims {
            width: self.width,
            height: self.height,
            outline_width: self.outline_width,
            outline_height: self.outline_height,
            lw: self.lw,
            rw: self.rw,
            ht: self.ht,
            penwidth: self.penwidth.max(0.0),
            flipped: false,
        }
    }
}
#[derive(Clone, Debug)]
pub struct TalaIcon {
    pub name: String,
    pub ll: Pt,
    pub ur: Pt,
    /// True when ll/ur are relative to the node center (fallback when the
    /// layout did not publish an absolute tala-icon-box).
    pub relative: bool,
}
#[derive(Clone, Debug)]
pub struct TalaTable {
    pub kind: String,
    pub header_cells: Vec<(Pt, Pt)>,
    pub cells: Vec<(Pt, Pt)>,
    pub cols: usize,
    pub header_fill: Option<String>,
    pub compartment_fills: Vec<String>,
    pub compartment_rows: Vec<(usize, usize)>,
}
#[derive(Clone, Debug)]
pub struct NodeImage {
    pub name: String,
    pub w: f64,
    pub h: f64,
    pub scale: ImageScale,
    pub pos: ImagePos,
    pub kind: crate::common::usershape::Kind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageScale {
    False,
    True,
    Width,
    Height,
    Both,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImagePos {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    MiddleCenter,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}
impl NodeImage {
    fn place(&self, mut ll: Pt, mut ur: Pt) -> Option<(Pt, Pt)> {
        if self.w <= 0.0 && self.h <= 0.0 {
            return None;
        }
        let pw = ur.0 - ll.0;
        let ph = ur.1 - ll.1;
        let mut iw = self.w;
        let mut ih = self.h;
        let scalex = pw / iw;
        let scaley = ph / ih;
        match self.scale {
            ImageScale::True => {
                if scalex < scaley {
                    iw *= scalex;
                    ih *= scalex;
                } else {
                    iw *= scaley;
                    ih *= scaley;
                }
            }
            ImageScale::Width => iw *= scalex,
            ImageScale::Height => ih *= scaley,
            ImageScale::Both => {
                iw *= scalex;
                ih *= scaley;
            }
            ImageScale::False => {}
        }
        if iw < pw {
            match self.pos {
                ImagePos::TopLeft | ImagePos::MiddleLeft | ImagePos::BottomLeft => {
                    ur.0 = ll.0 + iw;
                }
                ImagePos::TopRight | ImagePos::MiddleRight | ImagePos::BottomRight => {
                    ll.0 += pw - iw;
                    ur.0 = ll.0 + iw;
                }
                _ => {
                    ll.0 += (pw - iw) / 2.0;
                    ur.0 -= (pw - iw) / 2.0;
                }
            }
        }
        if ih < ph {
            match self.pos {
                ImagePos::TopLeft | ImagePos::TopCenter | ImagePos::TopRight => {
                    ll.1 = ur.1 - ih;
                }
                ImagePos::BottomLeft | ImagePos::BottomCenter | ImagePos::BottomRight => {
                    ll.1 += ih;
                    ur.1 = ll.1 - ih;
                }
                _ => {
                    ll.1 += (ph - ih) / 2.0;
                    ur.1 -= (ph - ih) / 2.0;
                }
            }
        }
        if ll.0 > ur.0 {
            std::mem::swap(&mut ll.0, &mut ur.0);
        }
        if ll.1 > ur.1 {
            std::mem::swap(&mut ll.1, &mut ur.1);
        }
        Some((ll, ur))
    }
}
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
    pub style_penwidth: Option<f64>,
}
impl NodeStyle {
    fn from_words(words: &[StyleWord]) -> NodeStyle {
        let mut st = NodeStyle::default();
        for w in words {
            match w.text.as_str() {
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
                "setlinewidth" => {
                    st.style_penwidth =
                        Some(w.next.as_deref().and_then(text::c_atof).unwrap_or(0.0));
                }
                _ => {}
            }
        }
        st
    }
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
    fn drawn_penwidth(&self, attribute: f64, attribute_set: bool) -> f64 {
        if attribute_set {
            return attribute;
        }
        self.style_penwidth.unwrap_or(PENWIDTH_NORMAL)
    }
}
#[derive(Clone, Default)]
pub struct ObjectColors {
    pub fill: Paint,
    pub stroke: Paint,
}
pub struct EdgeRt {
    pub tail: NodeId,
    pub head: NodeId,
    pub tail_port: shape::Port,
    pub head_port: shape::Port,
    pub label: Option<TextLabel>,
    pub xlabel: Option<TextLabel>,
    pub head_label: Option<TextLabel>,
    pub tail_label: Option<TextLabel>,
    pub spl: Vec<spline::Bezier>,
    pub color_paints: Vec<Paint>,
    pub parallel_numc: usize,
    pub multi_segs: Option<Vec<ColorSeg>>,
    pub tapered: bool,
    pub taper_rad: crate::common::taper::RadFunc,
    pub style: NodeStyle,
    pub(crate) style_warn: Vec<String>,
    pub colors: ObjectColors,
    pub scheme: color::ColorScheme,
    pub penwidth: f64,
    pub penwidth_set: bool,
    pub arrowsize: f64,
    pub sflag: u32,
    pub eflag: u32,
}
#[derive(Clone)]
pub(crate) struct StyleWord {
    pub text: String,
    pub next: Option<String>,
}
fn parse_style(style: &str) -> (Vec<StyleWord>, Option<String>) {
    let b = style.as_bytes();
    let mut appended: Vec<String> = Vec::new();
    let mut words: Vec<(String, usize)> = Vec::new();
    let mut in_parens = false;
    let mut i = 0;
    let fail = |text: String| (Vec::new(), Some(text));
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
                    return fail(format!("nesting not allowed in style: {style}\n"));
                }
                in_parens = true;
                i += 1;
            }
            b')' => {
                if !in_parens {
                    return fail(format!("unmatched ')' in style: {style}\n"));
                }
                in_parens = false;
                i += 1;
            }
            _ => {
                let start = i;
                while i < b.len() && b[i] != b',' && b[i] != b'(' && b[i] != b')' {
                    i += 1;
                }
                let tok = style[start..i].to_string();
                if !in_parens {
                    if words.len() == 63 {
                        crate::common::warn_stderr(&format!("truncating style '{style}'\n"));
                        break;
                    }
                    words.push((tok.clone(), appended.len()));
                }
                appended.push(tok);
            }
        }
    }
    if in_parens {
        return fail(format!("unmatched '(' in style: {style}\n"));
    }
    (
        words.into_iter().map_collect(|(text, at)| StyleWord {
            text,
            next: appended.get(at + 1).cloned(),
        }),
        None,
    )
}
fn colorscheme_of(graph: &Graph, device: color::DeviceColors) -> color::ColorScheme {
    let mut scheme = color::ColorScheme::default().with_device(device);
    scheme.set(graph.attr(&[], AttrCat::Graph, "colorscheme"));
    scheme
}
fn object_colorscheme(
    own: Option<&str>,
    dflt: Option<&str>,
    device: color::DeviceColors,
) -> color::ColorScheme {
    let mut scheme = color::ColorScheme::default().with_device(device);
    scheme.set(match own {
        Some(v) => Some(v),
        None => dflt,
    });
    scheme
}
fn to_paint(c: color::GvColor) -> Paint {
    match c {
        color::GvColor::String(s) => Paint::Str(s),
        color::GvColor::Rgba(c) => Paint::Rgba(c),
    }
}
fn is_pen_style_word(word: &str) -> bool {
    matches!(
        word,
        "solid"
            | "dashed"
            | "dotted"
            | "invis"
            | "invisible"
            | "bold"
            | "setlinewidth"
            | "filled"
            | "unfilled"
            | "tapered"
    )
}
fn find_fill<'a>(graph: &'a Graph, id: NodeId) -> Option<&'a str> {
    let fillcolor = match graph.node_attr(id, "fillcolor") {
        Some(value) if !value.is_empty() => value,
        _ => "",
    };
    if !fillcolor.is_empty() {
        return Some(fillcolor).filter(|name| *name != DEFAULT_FILL);
    }
    match graph.node_attr(id, "color") {
        Some(value) if !value.is_empty() => Some(value).filter(|name| *name != DEFAULT_FILL),
        _ => None,
    }
}
fn node_pencolor(graph: &Graph, id: NodeId, scheme: &color::ColorScheme) -> Paint {
    let name = text::late_nnstring_node(graph, id, "color", "");
    if name.is_empty() {
        to_paint(color::resolve(scheme, DEFAULT_COLOR))
    } else {
        to_paint(color::resolve(scheme, &name))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageTarget {
    Svg,
    Dot,
}
impl ImageTarget {
    fn lang(self) -> &'static str {
        match self {
            ImageTarget::Svg => "svg",
            ImageTarget::Dot => "dot",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadImageEngine {
    Svg,
    Null,
}
/// Explicit per-render device/construction context.  Owns the color model,
/// device geometry, layer/language settings, image-plugin choice and anchor
/// counter so construction is independent of ambient thread-local state.
#[derive(Debug)]
pub struct RenderContext {
    pub colors: color::DeviceColors,
    pub truecolor: bool,
    pub no_white_bg: bool,
    pub pad: f64,
    pub dpi: f64,
    pub layers: bool,
    pub langname: String,
    anchors: Mutex<usize>,
    loadimage_engine: Mutex<Option<LoadImageEngine>>,
    max_error: AtomicBool,
}
impl Default for RenderContext {
    fn default() -> RenderContext {
        RenderContext {
            colors: color::DeviceColors::default(),
            truecolor: true,
            no_white_bg: false,
            pad: DEFAULT_PAD,
            dpi: DEFAULT_DPI,
            layers: false,
            langname: String::new(),
            anchors: Mutex::new(0),
            loadimage_engine: Mutex::new(None),
            max_error: AtomicBool::new(false),
        }
    }
}
impl RenderContext {
    fn next_anchor_id(&self) -> usize {
        let mut anchors = self
            .anchors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let id = *anchors;
        *anchors = id + 1;
        id
    }
    fn loadimage_engine(&self) -> Option<LoadImageEngine> {
        *self
            .loadimage_engine
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    fn set_loadimage_engine(&self, engine: Option<LoadImageEngine>) {
        *self
            .loadimage_engine
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = engine;
    }
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    fn anchor_count(&self) -> usize {
        *self
            .anchors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    fn fork(&self, image_engine: Option<LoadImageEngine>) -> RenderContext {
        RenderContext {
            colors: self.colors,
            truecolor: self.truecolor,
            no_white_bg: self.no_white_bg,
            pad: self.pad,
            dpi: self.dpi,
            layers: self.layers,
            langname: self.langname.clone(),
            anchors: Mutex::new(0),
            loadimage_engine: Mutex::new(image_engine),
            max_error: AtomicBool::new(false),
        }
    }
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    fn finish_emit_block(
        &self,
        anchors: usize,
        image_engine: Option<LoadImageEngine>,
        max_error: bool,
    ) {
        *self
            .anchors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = anchors;
        self.set_loadimage_engine(image_engine);
        self.note_max_error(max_error);
    }
    pub(crate) fn bump_max_error(&self) {
        self.max_error.store(true, Ordering::Relaxed);
    }
    pub(crate) fn note_max_error(&self, raised: bool) {
        if raised {
            self.bump_max_error();
        }
    }
    pub(crate) fn max_error(&self) -> bool {
        self.max_error.load(Ordering::Relaxed)
    }
}
fn image_plugin(
    kind: crate::common::usershape::Kind,
    target: ImageTarget,
) -> Option<LoadImageEngine> {
    use crate::common::usershape::Kind::*;
    match target {
        ImageTarget::Svg => matches!(kind, Png | Gif | Jpeg | Svg).then_some(LoadImageEngine::Svg),
        ImageTarget::Dot => {
            matches!(kind, Png | Gif | Jpeg | Ps | Eps | Svg).then_some(LoadImageEngine::Null)
        }
    }
}
fn image_scale(s: &str) -> ImageScale {
    if s.is_empty() {
        return ImageScale::False;
    }
    if s.eq_ignore_ascii_case("width") {
        return ImageScale::Width;
    }
    if s.eq_ignore_ascii_case("height") {
        return ImageScale::Height;
    }
    if s.eq_ignore_ascii_case("both") {
        return ImageScale::Both;
    }
    if crate::common::map_bool(s) {
        return ImageScale::True;
    }
    ImageScale::False
}
fn image_pos(s: &str) -> ImagePos {
    match s.to_ascii_lowercase().as_str() {
        "tl" => ImagePos::TopLeft,
        "tc" => ImagePos::TopCenter,
        "tr" => ImagePos::TopRight,
        "ml" => ImagePos::MiddleLeft,
        "mr" => ImagePos::MiddleRight,
        "bl" => ImagePos::BottomLeft,
        "bc" => ImagePos::BottomCenter,
        "br" => ImagePos::BottomRight,
        _ => ImagePos::MiddleCenter,
    }
}
fn node_image(graph: &Graph, id: NodeId, shape_name: &str, device_dpi: f64) -> Option<NodeImage> {
    let usershape = shape_name == "custom";
    let name = if usershape {
        graph.node_attr(id, "shapefile").filter(|s| !s.is_empty())?
    } else {
        graph.node_attr(id, "image").filter(|s| !s.is_empty())?
    };
    let probe = shape::probe_usershape(graph, Some(name));
    let kind = probe.kind?;
    let (w, h, file_dpi) = probe.size?;
    let dpi = if file_dpi != 0 {
        file_dpi as f64
    } else {
        init_job_dpi(graph, device_dpi)
    };
    let conv = |v: i32| (v as f64 * 72.0 / dpi) as i32 as f64;
    Some(NodeImage {
        name: name.to_string(),
        w: conv(w),
        h: conv(h),
        scale: image_scale(graph.node_attr(id, "imagescale").unwrap_or("false")),
        pos: image_pos(graph.node_attr(id, "imagepos").unwrap_or("mc")),
        kind,
    })
}
fn parse_tala_line_attr(raw: &str) -> Vec<(Pt, Pt)> {
    raw.split(';')
        .filter_map(|part| {
            let vals: Vec<f64> = part
                .split(',')
                .filter_map(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .collect();
            (vals.len() == 4).then_some(((vals[0], vals[1]), (vals[2], vals[3])))
        })
        .collect()
}
fn parse_tala_box(raw: &str) -> Option<(Pt, Pt)> {
    let vals: Vec<f64> = raw
        .split(',')
        .filter_map(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect();
    if vals.len() == 4 {
        Some((
            (vals[0].min(vals[2]), vals[1].min(vals[3])),
            (vals[0].max(vals[2]), vals[1].max(vals[3])),
        ))
    } else {
        None
    }
}
fn parse_tala_box_list(raw: &str) -> Vec<(Pt, Pt)> {
    raw.split(';').filter_map(parse_tala_box).collect()
}
fn parse_tala_box_center(raw: &str) -> Option<Pt> {
    parse_tala_box(raw).map(|(ll, ur)| ((ll.0 + ur.0) / 2.0, (ll.1 + ur.1) / 2.0))
}
fn parse_tala_icon_pos(raw: &str) -> (bool, i8, i8) {
    let norm = raw.trim().to_ascii_lowercase().replace(['_', ' '], "-");
    let outside = norm.starts_with("outside") || norm.starts_with("out-");
    let cleaned = norm
        .trim_start_matches("outside-")
        .trim_start_matches("outside")
        .trim_start_matches("inside-")
        .trim_start_matches("inside")
        .trim_start_matches("out-")
        .trim_start_matches("in-");
    let mut v = 0i8;
    let mut h = 0i8;
    match cleaned {
        "tl" => {
            v = -1;
            h = -1;
        }
        "tc" => v = -1,
        "tr" => {
            v = -1;
            h = 1;
        }
        "ml" => h = -1,
        "mc" | "c" | "" => {}
        "mr" => h = 1,
        "bl" => {
            v = 1;
            h = -1;
        }
        "bc" => v = 1,
        "br" => {
            v = 1;
            h = 1;
        }
        _ => {
            for token in cleaned.split('-') {
                match token {
                    "top" | "t" | "n" | "north" | "upper" => v = -1,
                    "bottom" | "b" | "s" | "south" | "lower" => v = 1,
                    "left" | "l" | "w" | "west" => h = -1,
                    "right" | "r" | "e" | "east" => h = 1,
                    _ => {}
                }
            }
        }
    }
    (outside, v, h)
}
fn node_attr_any<'a>(graph: &'a Graph, id: NodeId, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .find_map(|name| graph.node_attr(id, name).filter(|v| !v.trim().is_empty()))
}
fn parse_tala_icon(graph: &Graph, id: NodeId, node_w: f64, node_h: f64) -> Option<TalaIcon> {
    let name = node_attr_any(graph, id, &["icon", "tala-icon", "image", "tala-image"])?;
    if let Some((ll, ur)) = node_attr_any(graph, id, &["tala-icon-box"])
        .and_then(parse_tala_box)
        .filter(|(ll, ur)| ur.0 > ll.0 && ur.1 > ll.1)
    {
        return Some(TalaIcon {
            name: name.trim().to_string(),
            ll,
            ur,
            relative: false,
        });
    }
    // Fallback for graph sources that carry the tala icon-size attrs but not
    // the published absolute box: derive a geometric placeholder box relative
    // to the node center without touching the filesystem.
    let size = node_attr_any(graph, id, &["tala-icon-size", "icon-size", "image-size"])
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0);
    let w = node_attr_any(graph, id, &["tala-icon-width", "icon-width", "image-width"])
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .or(size)?;
    let h = node_attr_any(
        graph,
        id,
        &["tala-icon-height", "icon-height", "image-height"],
    )
    .and_then(|v| v.trim().parse::<f64>().ok())
    .filter(|v| v.is_finite() && *v > 0.0)
    .or(size)?;
    let (_, v, hpos) = node_attr_any(
        graph,
        id,
        &[
            "tala-icon-position",
            "icon-position",
            "icon-pos",
            "image-position",
            "image-pos",
            "imagepos",
        ],
    )
    .map(parse_tala_icon_pos)
    .unwrap_or((false, -1, 0));
    let pad = 5.0;
    let ix = match hpos {
        -1 => -node_w / 2.0 + pad,
        1 => node_w / 2.0 - pad - w,
        _ => -w / 2.0,
    };
    let iy_bottom = match v {
        -1 => node_h / 2.0 - pad - h,
        1 => -node_h / 2.0 + pad,
        _ => -h / 2.0,
    };
    Some(TalaIcon {
        name: name.trim().to_string(),
        ll: (ix, iy_bottom),
        ur: (ix + w, iy_bottom + h),
        relative: true,
    })
}
fn parse_tala_table(graph: &Graph, id: NodeId) -> Option<TalaTable> {
    let kind = graph
        .node_attr(id, "tala-table-kind")
        .filter(|v| !v.trim().is_empty())?
        .trim()
        .to_string();
    let cells = parse_tala_box_list(graph.node_attr(id, "tala-table-cells").unwrap_or(""));
    if cells.is_empty() {
        return None;
    }
    let cols = graph
        .node_attr(id, "tala-table-column-count")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(1)
        .min(cells.len());
    let header_fill = graph
        .node_attr(id, "tala-table-header-fill")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let compartment_fills = graph
        .node_attr(id, "tala-table-compartment-fills")
        .map(|raw| {
            raw.split(';')
                .map(|s| s.trim().to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let compartment_rows = graph
        .node_attr(id, "tala-table-compartment-rows")
        .map(|raw| {
            raw.split(';')
                .filter_map(|part| {
                    let (s, e) = part.trim().split_once(':')?;
                    Some((
                        s.trim().parse::<usize>().ok()?,
                        e.trim().parse::<usize>().ok()?,
                    ))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(TalaTable {
        kind,
        header_cells: cells[..cols].to_vec(),
        cells,
        cols,
        header_fill,
        compartment_fills,
        compartment_rows,
    })
}
struct NodeSetup {
    node: NodeRt,
    error_seen: bool,
    boundary: Option<String>,
    unknown_shape: Option<String>,
}
struct EdgeSetup {
    edge: EdgeRt,
    error_seen: bool,
}
fn setup_node(
    graph: &Graph,
    id: NodeId,
    page_fill: &Paint,
    loud: bool,
    render: &RenderContext,
) -> NodeSetup {
    let mut error_seen = false;
    let mut boundary: Option<String> = None;
    let mut unknown_shape: Option<String> = None;
    let scheme = object_colorscheme(
        graph.node_attr(id, "colorscheme"),
        graph.attr(&[], AttrCat::Node, "colorscheme"),
        render.colors,
    );
    let scheme = &scheme;
    let font = text::node_font(graph, id);
    let raw_label = graph.node_attr(id, "label").unwrap_or("");
    let is_html = graph.node(id).attrs.is_html("label") && !raw_label.is_empty();
    let raw_shape = match graph.node_attr(id, "shape") {
        Some(value) if !value.is_empty() => value,
        _ => "ellipse",
    };
    let shape_name = shape::effective_shape_name(graph, id, raw_shape);
    let is_record = shape_name == "record" || shape_name == "Mrecord";
    let mut label;
    if is_html {
        label = text::TextLabel {
            fontsize: font.size,
            fontname: font.name.clone(),
            fontcolor: font.color.clone(),
            ..TextLabel::default()
        };
        let mut diag = html::HtmlDiag::new(loud);
        match html::parse(raw_label, html::charset_to_str(graph), &mut diag) {
            Some(mut parsed) => {
                let env = html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                    subst: html::SubstCtx::node(&graph.name(), &graph.node_name(id)),
                    graph,
                    diag: &diag,
                };
                let dimen = match &mut parsed {
                    html::Label::Txt(t) => {
                        html::size_html_txt(t, &env);
                        html::finish_txt_box(t)
                    }
                    html::Label::Tbl(t) => {
                        html::size_html_tbl(t, &env);
                        html::finish_tbl_box(
                            t,
                            html::get_pen_color(
                                graph.node_attr(id, "pencolor"),
                                graph.node_attr(id, "color"),
                            ),
                        )
                    }
                    html::Label::Img(img) => html::size_image_cell(img, &env),
                };
                label.html = true;
                label.html_label = Some(parsed);
                label.dimen = dimen;
                label.text = raw_label.to_string();
                if matches!(label.html_label, Some(html::Label::Tbl(_))) {
                    label.text = "<TABLE>".to_string();
                }
                if diag.raised() {
                    diag.prev(&format!("in label of node {}\n", graph.node_name(id)));
                }
            }
            None => {
                label.html = false;
                label.text = raw_label.to_string();
                diag.prev(&format!("in label of node {}\n", graph.node_name(id)));
            }
        }
        if diag.error {
            error_seen = true;
        }
    } else if is_record {
        label = text::TextLabel {
            text: raw_label.to_string(),
            fontsize: font.size,
            fontname: font.name.clone(),
            fontcolor: font.color.clone(),
            ..TextLabel::default()
        };
    } else {
        label = text::make_plain_label(graph, id, &font, raw_label, true, None);
    }
    let xlabel_raw = graph.node_attr(id, "xlabel").unwrap_or("");
    let xlabel = if xlabel_raw.is_empty() {
        None
    } else {
        let mut quiet = html::HtmlDiag::new(loud);
        Some(text::make_node_xlabel(
            graph,
            id,
            &font,
            xlabel_raw,
            Some(&label.text),
            &mut quiet,
        ))
    };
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
    let mut epsf_desc: Option<crate::common::epsf::Desc> = None;
    let shape = match shape::bind_shape(&shape_name) {
        None => {
            let name: &'static str = if shape_name == "record" {
                "record"
            } else {
                "Mrecord"
            };
            let (w, h, root, _bad) = shape::init_record(graph, id, &label, &label.text);
            width = w;
            height = h;
            Shape::Record { name, root }
        }
        Some(shape::ShapeBind::Matched(bound, template)) => {
            let (info, space) = shape::poly_init_quiet(graph, id, &template, &label, width, height);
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
            unknown_shape = Some(shape_name.to_string());
            let (bound, template) = ("box", shape::bind_box_template());
            let (info, space) = shape::poly_init_quiet(graph, id, &template, &label, width, height);
            label.space = space;
            width = info.final_width;
            height = info.final_height;
            Shape::Poly {
                name: bound,
                template,
                info,
            }
        }
        Some(shape::ShapeBind::GeometryOnly("point", ..)) => {
            let info = shape::point_init(graph, id);
            width = info.final_width;
            height = info.final_height;
            Shape::Poly {
                name: "point",
                template: shape::PolyTemplate {
                    regular: true,
                    peripheries: 1,
                    sides: 1,
                    orientation: 0.0,
                    distortion: 0.0,
                    skew: 0.0,
                    option: shape::PolyOption::default(),
                    plain: false,
                },
                info,
            }
        }
        Some(shape::ShapeBind::GeometryOnly(name @ ("star" | "cylinder"), template, desc)) => {
            let (info, space) =
                shape::poly_init_desc_quiet(graph, id, &template, desc, &label, width, height);
            label.space = space;
            width = info.final_width;
            height = info.final_height;
            Shape::Poly {
                name,
                template,
                info,
            }
        }
        Some(shape::ShapeBind::Epsf) => {
            let desc = crate::common::epsf::quiet(graph, id);
            if let Some((_, (w, h))) = desc {
                width = w / 72.0;
                height = h / 72.0;
            }
            epsf_desc = desc.map(|(d, _)| d);
            Shape::Epsf
        }
        Some(shape::ShapeBind::GeometryOnly(why, ..)) => {
            if boundary.is_none() {
                boundary = Some(format!(
                    "node shape \"{why}\" (shape=\"{shape_name}\") is not implemented in this build"
                ));
            }
            let (bound, template) = ("box", shape::bind_box_template());
            let (info, space) = shape::poly_init_quiet(graph, id, &template, &label, width, height);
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
    let (outline_width, outline_height) = match &shape {
        Shape::Poly { info, .. } => (
            info.outline.0 / shape::POINTS_PER_INCH,
            info.outline.1 / shape::POINTS_PER_INCH,
        ),
        Shape::Record { root, .. } => (
            root.size.0 / shape::POINTS_PER_INCH,
            root.size.1 / shape::POINTS_PER_INCH,
        ),
        Shape::Epsf => (0.0, 0.0),
    };
    let (style_words, style_error) = parse_style(graph.node_attr(id, "style").unwrap_or(""));
    let mut style = NodeStyle::from_words(&style_words);
    if shape.name() == "Mrecord" {
        style.rounded = true;
    }
    let (is_box, is_ellipse) = match &shape {
        Shape::Poly { info, .. } => (
            info.sides == 4
                && (info.orientation % 90.0).abs() < 0.5
                && info.distortion == 0.0
                && info.skew == 0.0,
            info.sides <= 2,
        ),
        _ => (false, false),
    };
    style.striped &= is_box;
    style.wedged &= is_ellipse;
    if let Some(err) = &style_error {
        crate::common::err_stderr(err);
        error_seen = true;
        if !matches!(&shape, Shape::Epsf) {
            crate::common::err_stderr(err);
        }
    }
    if !style.invisible && !matches!(&shape, Shape::Epsf) && shape.name() != "point" {
        for word in &style_words {
            let stripped = match word.text.as_str() {
                "rounded" | "diagonals" | "radial" => true,
                "striped" if is_box => true,
                "wedged" if is_ellipse => true,
                _ => false,
            };
            if stripped {
                continue;
            }
            if !is_pen_style_word(&word.text) {
                crate::common::warn_stderr(&format!(
                    "gvrender_set_style: unsupported style {} - ignoring\n",
                    word.text
                ));
            }
        }
    }
    let mut gradient: Option<Gradient> = None;
    let invisible = style.invisible;
    let fill_name = if style.filled || style.striped || style.wedged {
        find_fill(graph, id).map(str::to_string)
    } else {
        None
    };
    let fill = if invisible {
        Paint::Str(DEFAULT_FILL.into())
    } else if shape.name() == "point" {
        let fillcolor = text::late_nnstring_node(graph, id, "fillcolor", "");
        let name = if !fillcolor.is_empty() {
            fillcolor
        } else {
            let c = text::late_nnstring_node(graph, id, "color", "");
            if c.is_empty() { "black".to_string() } else { c }
        };
        to_paint(color::resolve(scheme, &name))
    } else if style.striped || style.wedged {
        page_fill.clone()
    } else if style.filled {
        let fill_name = fill_name.as_deref().unwrap_or(DEFAULT_FILL);
        match find_stop_color(fill_name, Some(render)) {
            Some((c0, c1, frac)) => {
                let fill = to_paint(color::resolve(scheme, &c0));
                gradient = Some(Gradient {
                    radial: style.radial,
                    stop: to_paint(color::resolve(
                        scheme,
                        c1.as_deref().unwrap_or(DEFAULT_COLOR),
                    )),
                    angle: text::late_int_node(graph, id, "gradientangle", 0, 0) as i32,
                    frac,
                });
                fill
            }
            None => to_paint(color::resolve(scheme, fill_name)),
        }
    } else {
        Paint::Str(DEFAULT_FILL.into())
    };
    let attr_penwidth = graph.node_attr(id, "penwidth").filter(|v| !v.is_empty());
    let tala_lines = match graph.node_attr(id, "tala-table-kind") {
        Some(kind) => {
            let raw = if kind.eq_ignore_ascii_case("class") {
                graph
                    .node_attr(id, "tala-table-compartment-separators")
                    .or_else(|| graph.node_attr(id, "tala-table-separators"))
                    .unwrap_or("")
            } else {
                graph.node_attr(id, "tala-table-separators").unwrap_or("")
            };
            parse_tala_line_attr(raw)
        }
        None => Vec::new(),
    };
    let tala_label_center = graph
        .node_attr(id, "tala-label-box")
        .and_then(parse_tala_box_center);
    let tala_icon = parse_tala_icon(graph, id, lw + rw, ht).map(Box::new);
    let tala_table = parse_tala_table(graph, id).map(Box::new);
    let node = NodeRt {
        coord: (0.0, 0.0),
        lw,
        rw,
        ht,
        width,
        height,
        outline_width,
        outline_height,
        shape,
        label,
        penwidth: attr_penwidth
            .and_then(text::c_atof)
            .unwrap_or(shape::DEFAULT_NODE_PENWIDTH),
        penwidth_set: attr_penwidth.is_some(),
        style,
        colors: ObjectColors {
            fill,
            stroke: if invisible {
                Paint::Str(DEFAULT_COLOR.into())
            } else {
                node_pencolor(graph, id, scheme)
            },
        },
        gradient,
        scheme: scheme.clone(),
        xlabel,
        fill_name,
        epsf: epsf_desc,
        image: if is_record
            || tala_icon.is_some()
            || matches!(
                shape::bind_shape(&shape_name),
                Some(shape::ShapeBind::GeometryOnly("point", ..)) | Some(shape::ShapeBind::Epsf)
            ) {
            None
        } else {
            node_image(graph, id, &shape_name, render.dpi)
        },
        tala_lines,
        tala_label_center,
        tala_icon,
        tala_table,
        label_anchor: None,
    };
    NodeSetup {
        node,
        error_seen,
        boundary,
        unknown_shape,
    }
}
fn edge_continuation(graph: &Graph, e: &crate::cgraph::model::Edge) -> String {
    format!(
        "in label of edge {} {} {}\n",
        graph.node_name(e.tail),
        if matches!(graph.kind(), crate::cgraph::model::GraphKind::Digraph) {
            "->"
        } else {
            "--"
        },
        graph.node_name(e.head)
    )
}
fn nop_layout_ok(graph: &Graph, layout: &LayoutView<'_>) -> bool {
    graph.iter_nodes().all(|(id, _node)| {
        layout.pos_attr(id).is_some() || graph.node_name(id).as_bytes().starts_with(b"cluster")
    })
}
fn edge_has_splines(graph: &Graph, layout: &LayoutView<'_>, ei: usize) -> bool {
    (layout.nop_level() > 0 && nop_layout_ok(graph, layout)) || layout.spline_has(ei)
}
fn setup_edge(
    graph: &Graph,
    e: &crate::cgraph::model::Edge,
    loud: bool,
    has_spl: bool,
    render: &RenderContext,
) -> EdgeSetup {
    let mut error_seen = false;
    let scheme = object_colorscheme(
        e.attrs.get("colorscheme"),
        graph.attr(&[], AttrCat::Edge, "colorscheme"),
        render.colors,
    );
    let scheme = &scheme;
    let attr = |name: &str| -> Option<&str> { e.attrs.get(name).filter(|v| !v.is_empty()) };
    let make_font = || text::FontInfo {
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
    let label_raw = e.attrs.get("label").unwrap_or("");
    let xlabel_raw = e.attrs.get("xlabel").unwrap_or("");
    let has_label = !label_raw.is_empty();
    let has_xlabel = !xlabel_raw.is_empty();
    let has_exterior = attr("headlabel").is_some() || attr("taillabel").is_some();
    let font = (has_label || has_xlabel || has_exterior).then(make_font);
    let label = if !has_label {
        None
    } else if e.attrs.is_html("label") {
        let font = font.as_ref().expect("edge font");
        let mut lp = text::TextLabel {
            fontsize: font.size,
            fontname: font.name.clone(),
            fontcolor: font.color.clone(),
            ..TextLabel::default()
        };
        let mut diag = html::HtmlDiag::new(loud);
        match html::parse(label_raw, html::charset_to_str(graph), &mut diag) {
            Some(mut parsed) => {
                let env = html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                    subst: html::SubstCtx::edge(
                        &graph.name(),
                        &graph.node_name(e.tail),
                        &graph.node_name(e.head),
                        matches!(graph.kind(), crate::cgraph::model::GraphKind::Digraph),
                    ),
                    graph,
                    diag: &diag,
                };
                let dimen = match &mut parsed {
                    html::Label::Txt(t) => {
                        html::size_html_txt(t, &env);
                        html::finish_txt_box(t)
                    }
                    html::Label::Tbl(t) => {
                        html::size_html_tbl(t, &env);
                        html::finish_tbl_box(
                            t,
                            html::get_pen_color(e.attrs.get("pencolor"), e.attrs.get("color")),
                        )
                    }
                    html::Label::Img(img) => html::size_image_cell(img, &env),
                };
                lp.html = true;
                lp.html_label = Some(parsed);
                lp.dimen = dimen;
                lp.text = label_raw.to_string();
                if matches!(lp.html_label, Some(html::Label::Tbl(_))) {
                    lp.text = "<TABLE>".to_string();
                }
                if diag.raised() {
                    diag.prev(&edge_continuation(graph, e));
                }
                Some(lp)
            }
            None => {
                lp.html = false;
                lp.text = label_raw.to_string();
                diag.prev(&edge_continuation(graph, e));
                error_seen = true;
                Some(lp)
            }
        }
    } else {
        let font = font.as_ref().expect("edge font");
        let mut quiet = html::HtmlDiag::new(false);
        Some(text::make_edge_label(
            graph, e, font, label_raw, None, &mut quiet,
        ))
    };
    let xlabel = if !has_xlabel {
        None
    } else {
        let font = font.as_ref().expect("edge font");
        let mut quiet = html::HtmlDiag::new(loud);
        let lp = if e.attrs.is_html("xlabel") {
            let mut lp = text::TextLabel {
                fontsize: font.size,
                fontname: font.name.clone(),
                fontcolor: font.color.clone(),
                ..TextLabel::default()
            };
            match html::parse(xlabel_raw, html::charset_to_str(graph), &mut quiet) {
                Some(mut parsed) => {
                    let env = html::Env {
                        size: font.size,
                        name: font.name.clone(),
                        color: font.color.clone(),
                        subst: html::SubstCtx::edge(
                            &graph.name(),
                            &graph.node_name(e.tail),
                            &graph.node_name(e.head),
                            matches!(graph.kind(), crate::cgraph::model::GraphKind::Digraph),
                        ),
                        graph,
                        diag: &quiet,
                    };
                    let dimen = match &mut parsed {
                        html::Label::Txt(t) => {
                            html::size_html_txt(t, &env);
                            html::finish_txt_box(t)
                        }
                        html::Label::Tbl(t) => {
                            html::size_html_tbl(t, &env);
                            html::finish_tbl_box(
                                t,
                                html::get_pen_color(e.attrs.get("pencolor"), e.attrs.get("color")),
                            )
                        }
                        html::Label::Img(img) => html::size_image_cell(img, &env),
                    };
                    lp.html = true;
                    lp.html_label = Some(parsed);
                    lp.dimen = dimen;
                    lp.text = xlabel_raw.to_string();
                    if matches!(lp.html_label, Some(html::Label::Tbl(_))) {
                        lp.text = "<TABLE>".to_string();
                    }
                    if quiet.raised() {
                        quiet.prev(&edge_continuation(graph, e));
                    }
                    lp
                }
                None => {
                    lp.html = false;
                    lp.text = xlabel_raw.to_string();
                    quiet.prev(&edge_continuation(graph, e));
                    lp
                }
            }
        } else {
            text::make_edge_label_named(
                graph,
                e,
                font,
                xlabel_raw,
                label.as_ref().map(|l| l.text.as_str()),
                "xlabel",
                &mut quiet,
            )
        };
        Some(lp)
    };
    let (head_label, tail_label) = if has_exterior {
        let font = font.as_ref().expect("edge font");
        let lfi = text::FontInfo {
            size: attr("labelfontsize")
                .and_then(text::c_atof)
                .map(|v| v.max(1.0))
                .unwrap_or(font.size),
            name: attr("labelfontname")
                .map(str::to_string)
                .unwrap_or_else(|| font.name.clone()),
            color: attr("labelfontcolor")
                .map(str::to_string)
                .unwrap_or_else(|| font.color.clone()),
        };
        let exterior = |name: &str| -> Option<TextLabel> {
            let raw = e.attrs.get(name).filter(|v| !v.is_empty())?;
            let mut quiet = html::HtmlDiag::new(loud);
            let l = text::make_edge_label_named(
                graph,
                e,
                &lfi,
                raw,
                label.as_ref().map(|l| l.text.as_str()),
                name,
                &mut quiet,
            );
            Some(l)
        };
        (exterior("headlabel"), exterior("taillabel"))
    } else {
        (None, None)
    };
    let (style_words, style_error) = parse_style(e.attrs.get("style").unwrap_or(""));
    let style = NodeStyle::from_words(&style_words);
    if let Some(err) = &style_error {
        crate::common::err_stderr(err);
        error_seen = true;
    }
    let mut tapered = false;
    for word in &style_words {
        if word.text == "tapered" {
            tapered = true;
        }
    }
    if has_spl && !style.invisible {
        for word in &style_words {
            if word.text != "tapered" && !is_pen_style_word(&word.text) {
                crate::common::warn_stderr(&format!(
                    "gvrender_set_style: unsupported style {} - ignoring\n",
                    word.text
                ));
            }
        }
    }
    let style_warn: Vec<String> = if has_spl && !style.invisible {
        style_words
            .iter()
            .filter(|w| w.text != "tapered" && !is_pen_style_word(&w.text))
            .map_collect(|w| w.text.clone())
    } else {
        Vec::new()
    };
    let penwidth = attr("penwidth")
        .and_then(text::c_atof)
        .unwrap_or(PENWIDTH_NORMAL);
    let penwidth_set = attr("penwidth").is_some();
    let (sflag, eflag) = spline::arrow_flags(
        matches!(graph.kind(), GraphKind::Digraph),
        attr("dir"),
        attr("arrowhead"),
        attr("arrowtail"),
    );
    let color_name = e.attrs.get("color").unwrap_or("");
    let numsemi = color_name.matches(';').count();
    let numc = color_name.matches(':').count();
    let multicolor = has_spl && numsemi > 0 && numc > 0;
    let mut multicolor_fallback = false;
    let mut multi_segs: Option<Vec<ColorSeg>> = None;
    if multicolor {
        let (segs, rv) = parse_segs(color_name, Some(render));
        multi_segs = segs;
        multicolor_fallback = rv == 1 || rv == 2;
        if rv > 1 {
            let sep = if matches!(graph.kind(), GraphKind::Digraph) {
                " -> "
            } else {
                " -- "
            };
            crate::common::prev_stderr(&format!(
                "in edge {}{}{}\n",
                graph.node_name(e.tail),
                sep,
                graph.node_name(e.head)
            ));
        }
    }
    let stroke = if !has_spl || color_name.is_empty() || multicolor {
        to_paint(color::resolve(scheme, DEFAULT_COLOR))
    } else {
        to_paint(color::resolve(scheme, color_name))
    };
    let fill = if !has_spl || multi_segs.is_some() {
        Paint::Str(DEFAULT_FILL.into())
    } else {
        match attr("fillcolor") {
            Some(n) => to_paint(color::resolve(scheme, n)),
            None => stroke.clone(),
        }
    };
    let color_paints: Vec<Paint> = if !has_spl || color_name.is_empty() {
        Vec::new()
    } else if multicolor {
        if multicolor_fallback {
            vec![to_paint(color::resolve(scheme, DEFAULT_COLOR))]
        } else {
            Vec::new()
        }
    } else {
        color_name
            .split(':')
            .map_collect(|w| to_paint(color::resolve(scheme, w)))
    };
    let edge = EdgeRt {
        scheme: scheme.clone(),
        tail: e.tail,
        head: e.head,
        tail_port: shape::Port::center(),
        head_port: shape::Port::center(),
        label,
        xlabel,
        head_label,
        tail_label,
        spl: Vec::new(),
        color_paints,
        parallel_numc: numc,
        multi_segs,
        tapered,
        taper_rad: crate::common::taper::taperfun(
            attr("dir").unwrap_or(""),
            matches!(graph.kind(), GraphKind::Digraph),
        ),
        style,
        style_warn,
        colors: ObjectColors { fill, stroke },
        penwidth,
        penwidth_set,
        arrowsize: attr("arrowsize").and_then(text::c_atof).unwrap_or(1.0),
        sflag,
        eflag,
    };
    EdgeSetup { edge, error_seen }
}
fn map_in_place_or_serial<T: Send>(
    items: &mut [T],
    threshold: usize,
    f: impl Fn(usize, &mut T) + Sync,
) {
    if items.len() >= threshold {
        crate::common::datapar::par_map_exact_mut(items, f);
    } else {
        for (index, item) in items.iter_mut().enumerate() {
            f(index, item);
        }
    }
}
fn nop_translate(
    pos: &mut [(f64, f64)],
    edges: &mut [EdgeRt],
    bb: &mut ((f64, f64), (f64, f64)),
    clusters: &mut [(Vec<usize>, ((f64, f64), (f64, f64)))],
    cluster_labels: &mut [Option<GraphLabel>],
    root_label: &mut Option<GraphLabel>,
) {
    let ll = bb.0;
    let off = (ll.0 / 72.0, ll.1 / 72.0);
    map_in_place_or_serial(pos, 64, |_, p| {
        p.0 -= off.0;
        p.1 -= off.1;
    });
    map_in_place_or_serial(edges, 64, |_, e| {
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
        for label in [
            e.label.as_mut(),
            e.xlabel.as_mut(),
            e.head_label.as_mut(),
            e.tail_label.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            if label.set {
                label.pos = (label.pos.0 - ll.0, label.pos.1 - ll.1);
            }
        }
    });
    if let Some(gl) = root_label.as_mut()
        && gl.set
    {
        gl.pos.0 -= ll.0;
        gl.pos.1 -= ll.1;
    }
    map_in_place_or_serial(clusters, 32, |_, c| {
        let cbb = &mut c.1;
        cbb.0.0 -= ll.0;
        cbb.0.1 -= ll.1;
        cbb.1.0 -= ll.0;
        cbb.1.1 -= ll.1;
    });
    map_in_place_or_serial(cluster_labels, 32, |_, label| {
        if let Some(l) = label.as_mut()
            && l.set
        {
            l.pos.0 -= ll.0;
            l.pos.1 -= ll.1;
        }
    });
    bb.1.0 -= bb.0.0;
    bb.1.1 -= bb.0.1;
    bb.0.0 = 0.0;
    bb.0.1 = 0.0;
}
fn nop_aspect(
    graph: &Graph,
    layout: &LayoutView<'_>,
    pos: &mut [(f64, f64)],
    edges: &mut [EdgeRt],
    bb: &mut ((f64, f64), (f64, f64)),
    clusters: &mut [(Vec<usize>, ((f64, f64), (f64, f64)))],
    cluster_labels: &mut [Option<GraphLabel>],
    root_label: &mut Option<GraphLabel>,
) -> bool {
    use crate::render::plain::{RatioKind, ratio_kind, size_pt};
    let Some(kind) = ratio_kind(graph) else {
        return false;
    };
    let mut translated = false;
    if bb.0.0 != 0.0 || bb.0.1 != 0.0 {
        translated = true;
        nop_translate(pos, edges, bb, clusters, cluster_labels, root_label);
    }
    let size = size_pt(graph);
    let (xf, yf) = match kind {
        RatioKind::Inert => return translated,
        RatioKind::Fill => {
            let Some((sx, sy)) = size else {
                return translated;
            };
            let xf = sx / bb.1.0;
            let yf = sy / bb.1.1;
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
            let xf = sx / bb.1.0;
            let yf = sy / bb.1.1;
            if xf > 1.0 && yf > 1.0 {
                let scale = xf.min(yf);
                (scale, scale)
            } else {
                return translated;
            }
        }
        RatioKind::Value(desired) => {
            let actual = bb.1.1 / bb.1.0;
            if actual < desired {
                (1.0, desired / actual)
            } else {
                (actual / desired, 1.0)
            }
        }
    };
    if layout.nop_level() > 1 {
        let pos_view: &[(f64, f64)] = pos;
        map_in_place_or_serial(edges, 64, |_, e| {
            if e.spl.is_empty() {
                return;
            }
            let delh = (
                72.0 * pos_view[e.head].0 * (xf - 1.0),
                72.0 * pos_view[e.head].1 * (yf - 1.0),
            );
            let delt = (
                72.0 * pos_view[e.tail].0 * (xf - 1.0),
                72.0 * pos_view[e.tail].1 * (yf - 1.0),
            );
            if let Some(l) = e.label.as_mut()
                && l.set
            {
                l.pos.0 *= xf;
                l.pos.1 *= yf;
            }
            if let Some(l) = e.head_label.as_mut()
                && l.set
            {
                l.pos = (l.pos.0 + delh.0, l.pos.1 + delh.1);
            }
            if let Some(l) = e.tail_label.as_mut()
                && l.set
            {
                l.pos = (l.pos.0 + delt.0, l.pos.1 + delt.1);
            }
        });
    }
    map_in_place_or_serial(pos, 64, |_, p| {
        p.0 *= xf;
        p.1 *= yf;
    });
    if let Some(gl) = root_label.as_mut()
        && gl.set
    {
        gl.pos.0 *= xf;
        gl.pos.1 *= yf;
    }
    map_in_place_or_serial(clusters, 32, |_, c| {
        let cbb = &mut c.1;
        cbb.0.0 *= xf;
        cbb.0.1 *= yf;
        cbb.1.0 *= xf;
        cbb.1.1 *= yf;
    });
    map_in_place_or_serial(cluster_labels, 32, |_, label| {
        if let Some(l) = label.as_mut()
            && l.set
        {
            l.pos.0 *= xf;
            l.pos.1 *= yf;
        }
    });
    bb.0.0 *= xf;
    bb.0.1 *= yf;
    bb.1.0 *= xf;
    bb.1.1 *= yf;
    true
}
fn adjust_nop_positions(
    graph: &Graph,
    layout: &LayoutView<'_>,
    nodes: &[NodeRt],
    pos: &mut [(f64, f64)],
    edges: &[EdgeRt],
    loud: bool,
) -> Result<bool, String> {
    use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
    use crate::layout::neato::poly::NodeShape;
    if layout.nop_level() != 1 || nodes.len() < 2 {
        return Ok(false);
    }
    let rows: Vec<AdjustNode> = {
        let pos_view: &[(f64, f64)] = pos;
        let build_row = |id: usize| -> AdjustNode {
            let n = &nodes[id];
            let samplepoints = graph
                .node_attr(id, "samplepoints")
                .and_then(crate::common::strconv::c_strtol)
                .map(|v| v as i64);
            let round = |regular: bool| NodeShape::Round {
                width_in: n.width,
                height_in: n.height,
                samplepoints,
                regular,
            };
            let raw_shape = text::late_nnstring_node(graph, id, "shape", "ellipse");
            let raw_name = shape::effective_shape_name(graph, id, &raw_shape);
            let shape = match &n.shape {
                Shape::Record { root, .. } => NodeShape::Record { b: root.b },
                Shape::Poly { info, .. } if info.sides >= 3 => NodeShape::Polygon {
                    vertices: info.vertices[..info.sides].to_vec(),
                    regular: info.regular,
                    is_box_name: raw_name == "box",
                    is_polygon_name: raw_name == "polygon",
                    samplepoints,
                },
                Shape::Poly { info, .. } => round(info.regular),
                Shape::Epsf => round(false),
            };
            AdjustNode {
                pos: pos_view[id],
                width_in: n.width,
                height_in: n.height,
                shape,
                is_cluster: false,
                is_lnode: graph.node_name(id).starts_with("|edgelabel|"),
            }
        };
        if nodes.len() >= 64 {
            crate::common::datapar::par_map_exact(nodes, |id, _| build_row(id))
        } else {
            (0..nodes.len()).map(build_row).collect()
        }
    };
    let mut first_out_edge = None;
    let mut first_tail = usize::MAX;
    for e in edges {
        if e.tail < nodes.len() && e.tail < first_tail {
            first_tail = e.tail;
            first_out_edge = Some((e.tail, e.head));
        }
    }
    let read = |name: &str| graph.attr(&[], AttrCat::Graph, name).map(str::to_string);
    let (normalize, scale, sep, esep, voro_margin) = (
        read("normalize"),
        read("scale"),
        read("sep"),
        read("esep"),
        read("voro_margin"),
    );
    let prism_edges: Vec<(usize, usize, f64)> = if nodes.len() >= 2 {
        let n = nodes.len();
        let mut by_tail: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, e) in graph.edges.iter().enumerate() {
            if e.tail < n {
                by_tail[e.tail].push(i);
            }
        }
        for list in by_tail.iter_mut() {
            crate::common::sort::sort_by_key(&mut *list, &mut |&i| (graph.edges[i].head, i));
        }
        let mut ordered: Vec<(usize, usize, usize)> = Vec::new();
        for (row, list) in by_tail.iter().enumerate() {
            for &i in list {
                let head = graph.edges[i].head;
                if head < n {
                    ordered.push((row, head, i));
                }
            }
        }
        let weights: Vec<f64> = if ordered.len() >= 64 {
            crate::common::datapar::par_map_exact(&ordered, |_, &(_, _, i)| {
                adjust::prism_edge_weight(graph, i)
            })
        } else {
            ordered
                .iter()
                .map(|&(_, _, i)| adjust::prism_edge_weight(graph, i))
                .collect()
        };
        ordered
            .into_iter()
            .zip(weights)
            .map(|((row, head, _), weight)| (row, head, weight))
            .collect()
    } else {
        Vec::new()
    };
    let overlap_shrink = adjust::map_bool(
        graph
            .attr(&[], AttrCat::Graph, "overlap_shrink")
            .unwrap_or(""),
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
            graph.find_edge(&[], a, b, None).is_some()
                || (matches!(graph.kind(), GraphKind::Graph)
                    && graph.find_edge(&[], b, a, None).is_some())
        }),
        prism: Some(adjust::PrismInput {
            edges: &prism_edges,
            overlap_shrink,
        }),
    };
    let mut diag: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let moved = adjust::adjust_nodes_scaled(
        graph,
        &rows,
        pos,
        read("overlap").as_deref(),
        &attr,
        &mut diag,
    )
    .map_err(|f| match f {
        crate::layout::LayoutFailure::UnimplementedFeature { feature, anchor } => {
            format!("{feature} is not implemented in this build ({anchor})")
        }
        other => format!("{other:?}"),
    })?;
    if !loud {
        return Ok(moved);
    }
    for (level, text) in diag {
        match level {
            crate::layout::DiagLevel::Err => crate::common::err_stderr(&text),
            crate::layout::DiagLevel::Warn => crate::common::warn_stderr(&text),
            crate::layout::DiagLevel::Raw => crate::common::raw_stderr(&text),
        }
    }
    Ok(moved)
}
fn spl_tailpoint(spl: &[spline::Bezier]) -> Pt {
    let b = &spl[0];
    if b.sflag != 0 { b.sp } else { b.list[0] }
}
fn spl_headpoint(spl: &[spline::Bezier]) -> Pt {
    let b = &spl[spl.len() - 1];
    if b.eflag != 0 {
        b.ep
    } else {
        b.list[b.list.len() - 1]
    }
}
const PORT_LABEL_ANGLE: f64 = -25.0;
const PORT_LABEL_DISTANCE: f64 = 10.0;
fn portlabel_position(graph: &Graph, ei: usize, e: &EdgeRt, head_p: bool) -> Option<Pt> {
    let angle_attr = graph.edges[ei].attrs.get("labelangle").unwrap_or("");
    let dist_attr = graph.edges[ei].attrs.get("labeldistance").unwrap_or("");
    if angle_attr.is_empty() && dist_attr.is_empty() {
        return None;
    }
    if e.spl.is_empty() {
        return None;
    }
    let (pe, pf);
    if !head_p {
        let b = &e.spl[0];
        if b.sflag != 0 {
            pe = b.sp;
            pf = b.list[0];
        } else {
            pe = b.list[0];
            let c = [b.list[0], b.list[1], b.list[2], b.list[3]];
            pf = crate::common::shape::bezier::bezier(&c, 0.1).1[0];
        }
    } else {
        let b = &e.spl[e.spl.len() - 1];
        let n = b.list.len();
        if b.eflag != 0 {
            pe = b.ep;
            pf = b.list[n - 1];
        } else {
            pe = b.list[n - 1];
            let c = [b.list[n - 4], b.list[n - 3], b.list[n - 2], b.list[n - 1]];
            pf = crate::common::shape::bezier::bezier(&c, 0.9).1[0];
        }
    }
    let angle = (pf.1 - pe.1).atan2(pf.0 - pe.0)
        + crate::layout::support::attrs::late_double_edge(
            graph,
            ei,
            "labelangle",
            PORT_LABEL_ANGLE,
            -180.0,
        )
        .to_radians();
    let dist = PORT_LABEL_DISTANCE
        * crate::layout::support::attrs::late_double_edge(graph, ei, "labeldistance", 1.0, 0.0);
    Some((pe.0 + dist * angle.cos(), pe.1 + dist * angle.sin()))
}
fn port_label_updates(graph: &Graph, ei: usize, e: &EdgeRt) -> (Option<Pt>, Option<Pt>) {
    let declared = |n: &str| graph.attr_def(&[], AttrCat::Edge, n).is_some();
    if !declared("labelangle") && !declared("labeldistance") {
        return (None, None);
    }
    let head = if e.head_label.as_ref().is_some_and(|l| !l.set) {
        portlabel_position(graph, ei, e, true)
    } else {
        None
    };
    let tail = if e.tail_label.as_ref().is_some_and(|l| !l.set) {
        portlabel_position(graph, ei, e, false)
    } else {
        None
    };
    (head, tail)
}
fn make_port_labels(graph: &Graph, edges: &mut [EdgeRt], bb: &mut (Pt, Pt)) {
    let indices: Vec<usize> = edges
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.spl.is_empty())
        .map(|(i, _)| i)
        .collect();
    let compute = |ei: usize| port_label_updates(graph, ei, &edges[ei]);
    let updates: Vec<(Option<Pt>, Option<Pt>)> = if indices.len() >= 16 {
        crate::common::datapar::par_map_exact(&indices, |_, &ei| compute(ei))
    } else {
        indices.iter().map(|&ei| compute(ei)).collect()
    };
    for (ei, (head, tail)) in indices.into_iter().zip(updates) {
        if let Some(pos) = head
            && let Some(l) = edges[ei].head_label.as_mut()
        {
            l.pos = pos;
            l.set = true;
            *bb = crate::common::postproc::add_label_bb(*bb, l.pos, l.dimen, false);
        }
        if let Some(pos) = tail
            && let Some(l) = edges[ei].tail_label.as_mut()
        {
            l.pos = pos;
            l.set = true;
            *bb = crate::common::postproc::add_label_bb(*bb, l.pos, l.dimen, false);
        }
    }
}
fn spl_midpoint(spl: &[spline::Bezier]) -> Pt {
    let first = &spl[0];
    let p = if first.sflag != 0 {
        first.sp
    } else {
        first.list[0]
    };
    let last = &spl[spl.len() - 1];
    let q = if last.eflag != 0 {
        last.ep
    } else {
        last.list[last.list.len() - 1]
    };
    if crate::common::postproc::dist2(p, q)
        < crate::common::postproc::MILLIPOINT * crate::common::postproc::MILLIPOINT
    {
        return p;
    }
    crate::common::postproc::polyline_midpoint(spl)
}
fn place_cluster_labels(
    clusters: &[(Vec<usize>, ((f64, f64), (f64, f64)))],
    labels: &mut [Option<GraphLabel>],
) {
    const GAP: f64 = 4.0;
    let compute = |i: usize| -> Option<Pt> {
        let l = labels[i].as_ref()?;
        if l.set {
            return None;
        }
        let d = (l.dimen.0 + 4.0 * GAP, l.dimen.1 + 2.0 * GAP);
        Some(crate::common::postproc::place_cluster_label_pos(
            l.bits,
            clusters[i].1,
            d,
        ))
    };
    let indices: Vec<usize> = (0..clusters.len()).collect();
    let positions: Vec<Option<Pt>> = if indices.len() >= 8 {
        crate::common::datapar::par_map_exact(&indices, |_, &i| compute(i))
    } else {
        indices.iter().map(|&i| compute(i)).collect()
    };
    for (i, pos) in positions.into_iter().enumerate() {
        if let Some(pos) = pos
            && let Some(l) = labels[i].as_mut()
        {
            l.pos = pos;
            l.set = true;
        }
    }
}
fn place_nop_xlabels(
    graph: &Graph,
    nodes: &mut [NodeRt],
    edges: &mut [EdgeRt],
    bb: &mut (Pt, Pt),
    clusters: &[(Vec<usize>, ((f64, f64), (f64, f64)))],
    cluster_labels: &[Option<GraphLabel>],
) -> io::Result<()> {
    use crate::common::xlabel::{Obj, XLabel};
    fn adjust(bb: &mut (Pt, Pt), pos: Pt, sz: Pt) {
        bb.0.0 = bb.0.0.min(pos.0);
        bb.0.1 = bb.0.1.min(pos.1);
        bb.1.0 = bb.1.0.max(pos.0 + sz.0);
        bb.1.1 = bb.1.1.max(pos.1 + sz.1);
    }
    if !nodes.iter().any(|n| n.xlabel.is_some())
        && !edges.iter().any(|e| {
            e.label.is_some()
                || e.xlabel.is_some()
                || e.head_label.is_some()
                || e.tail_label.is_some()
        })
    {
        return Ok(());
    }
    let mut out_edges_of: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (ei, e) in edges.iter().enumerate() {
        out_edges_of[e.tail].push(ei);
    }
    for list in out_edges_of.iter_mut() {
        crate::common::sort::sort_by_key(&mut *list, &mut |&ei| (edges[ei].head, ei));
    }
    struct XLabelBuild {
        objs: Vec<Obj>,
        xls: Vec<XLabel>,
        targets: Vec<(usize, u8)>,
        bb: (Pt, Pt),
    }
    let builds: Vec<XLabelBuild> = {
        let build_node = |id: usize| -> XLabelBuild {
            let n = &nodes[id];
            let mut part = XLabelBuild {
                objs: Vec::new(),
                xls: Vec::new(),
                targets: Vec::new(),
                bb: ((f64::MAX, f64::MAX), (-f64::MAX, -f64::MAX)),
            };
            let sz = (n.width * 72.0, n.height * 72.0);
            let pos = (n.coord.0 - sz.0 / 2.0, n.coord.1 - sz.1 / 2.0);
            adjust(&mut part.bb, pos, sz);
            part.objs.push(Obj { pos, sz, lbl: None });
            if let Some(xl) = &n.xlabel {
                let dimen = xl.dimen;
                if xl.set {
                    let p = (xl.pos.0 - dimen.0 / 2.0, xl.pos.1 - dimen.1 / 2.0);
                    adjust(&mut part.bb, p, dimen);
                    part.objs.push(Obj {
                        pos: p,
                        sz: dimen,
                        lbl: None,
                    });
                } else {
                    let xi = part.xls.len();
                    part.xls.push(XLabel {
                        sz: dimen,
                        pos: xl.pos,
                        set: false,
                    });
                    part.targets.push((id, 0u8));
                    part.objs[0].lbl = Some(xi);
                }
            }
            for &ei in &out_edges_of[id] {
                let e = &edges[ei];
                for (lbl, which) in [
                    (e.label.as_ref(), 1u8),
                    (e.tail_label.as_ref(), 3u8),
                    (e.head_label.as_ref(), 4u8),
                    (e.xlabel.as_ref(), 2u8),
                ] {
                    let Some(l) = lbl else { continue };
                    let dimen = l.dimen;
                    if l.set {
                        let p = (l.pos.0 - dimen.0 / 2.0, l.pos.1 - dimen.1 / 2.0);
                        adjust(&mut part.bb, p, dimen);
                        part.objs.push(Obj {
                            pos: p,
                            sz: dimen,
                            lbl: None,
                        });
                    } else if !e.spl.is_empty() {
                        let pos = match which {
                            3 => spl_tailpoint(&e.spl),
                            4 => spl_headpoint(&e.spl),
                            _ => spl_midpoint(&e.spl),
                        };
                        part.objs.push(Obj {
                            pos,
                            sz: (0.0, 0.0),
                            lbl: None,
                        });
                        let xi = part.xls.len();
                        part.xls.push(XLabel {
                            sz: dimen,
                            pos: l.pos,
                            set: false,
                        });
                        part.targets.push((ei, which));
                        let oi = part.objs.len() - 1;
                        part.objs[oi].lbl = Some(xi);
                    }
                }
            }
            part
        };
        if nodes.len() >= 64 {
            crate::common::datapar::par_map_exact(nodes, |id, _| build_node(id))
        } else {
            (0..nodes.len()).map(build_node).collect()
        }
    };
    let mut objs: Vec<Obj> = Vec::new();
    let mut xls: Vec<XLabel> = Vec::new();
    let mut targets: Vec<(usize, u8)> = Vec::new();
    let mut obj_bb = ((f64::MAX, f64::MAX), (-f64::MAX, -f64::MAX));
    for mut part in builds {
        let base = xls.len();
        for obj in &mut part.objs {
            if let Some(xi) = obj.lbl.as_mut() {
                *xi += base;
            }
        }
        objs.extend(part.objs);
        xls.extend(part.xls);
        targets.extend(part.targets);
        obj_bb.0.0 = obj_bb.0.0.min(part.bb.0.0);
        obj_bb.0.1 = obj_bb.0.1.min(part.bb.0.1);
        obj_bb.1.0 = obj_bb.1.0.max(part.bb.1.0);
        obj_bb.1.1 = obj_bb.1.1.max(part.bb.1.1);
    }
    if xls.is_empty() {
        return Ok(());
    }
    let paths: Vec<Vec<usize>> = clusters.iter().map_collect(|(p, _)| p.clone());
    for i in crate::render::plain::cluster_postorder(&paths) {
        let Some(l) = cluster_labels[i].as_ref().filter(|l| l.set) else {
            continue;
        };
        let p = (l.pos.0 - l.dimen.0 / 2.0, l.pos.1 - l.dimen.1 / 2.0);
        adjust(&mut obj_bb, p, l.dimen);
        objs.push(Obj {
            pos: p,
            sz: l.dimen,
            lbl: None,
        });
    }
    let items: Vec<((f64, f64), (f64, f64), (f64, f64))> = objs.iter().map_collect(|o| {
        let lsz = o.lbl.map(|l| xls[l].sz).unwrap_or_default();
        (o.pos, o.sz, lsz)
    });
    let candidate_order = xlabel::hilbert_candidate_order(&items, obj_bb)?;
    let force = late_bool(graph, "forcelabels", true);
    xlabel::place_labels(&mut objs, &mut xls, &candidate_order, force);
    for (xi, xlp) in xls.iter().enumerate() {
        if !xlp.set {
            continue;
        }
        let center = (xlp.pos.0 + xlp.sz.0 / 2.0, xlp.pos.1 + xlp.sz.1 / 2.0);
        let (row, which) = targets[xi];
        let l = match which {
            0 => nodes[row].xlabel.as_mut().unwrap(),
            1 => edges[row].label.as_mut().unwrap(),
            3 => edges[row].tail_label.as_mut().unwrap(),
            4 => edges[row].head_label.as_mut().unwrap(),
            _ => edges[row].xlabel.as_mut().unwrap(),
        };
        l.set = true;
        l.pos = center;
        *bb = crate::common::postproc::add_label_bb(*bb, center, l.dimen, false);
    }
    Ok(())
}
struct GraphLabel {
    dimen: (f64, f64),
    bits: u8,
    pos: (f64, f64),
    set: bool,
}
fn make_cluster_label(graph: &Graph, path: &[usize]) -> Option<GraphLabel> {
    const LABEL_AT_TOP: u8 = 1;
    const LABEL_AT_LEFT: u8 = 2;
    const LABEL_AT_RIGHT: u8 = 4;
    let sg = graph.subgraph(path);
    let raw = sg.attrs.own.get("label")?;
    if raw.is_empty() {
        return None;
    }
    let font = text::graph_font_at(graph, path);
    let mut quiet = html::HtmlDiag::new(false);
    let label = text::make_graph_label_at(graph, path, raw, &font, &mut quiet);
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
    Some(GraphLabel {
        dimen: label.dimen,
        bits,
        pos: (0.0, 0.0),
        set: false,
    })
}
#[derive(Clone, Copy)]
enum SetupTask {
    Node(NodeId),
    Edge(usize),
}
enum SetupOutcome {
    Node(NodeSetup),
    Edge(EdgeSetup),
}
fn color_attr_has_fraction(attrs: &crate::cgraph::model::AttrList) -> bool {
    attrs.iter().any(|d| {
        matches!(
            d.name,
            "color" | "fillcolor" | "bgcolor" | "pencolor" | "fontcolor"
        ) && d.defval.contains(';')
    })
}
fn setup_needs_serial(graph: &Graph) -> bool {
    fn label_splits(label: &str) -> bool {
        label.contains(';')
    }
    fn scan(g: &Graph) -> bool {
        for list in [&g.attrs.graph, &g.attrs.node, &g.attrs.edge, &g.attrs.own] {
            if color_attr_has_fraction(list) {
                return true;
            }
            if list.iter().any(|d| {
                (d.name == "shape" && d.defval == "epsf")
                    || (d.name == "shapefile" && !d.defval.is_empty())
                    || (d.name == "label" && label_splits(&d.defval))
            }) {
                return true;
            }
        }
        if g.attr(&[], AttrCat::Graph, "label")
            .is_some_and(label_splits)
        {
            return true;
        }
        for (id, _) in g.iter_nodes() {
            if color_attr_has_fraction(&g.node(id).attrs) {
                return true;
            }
            if g.node_attr(id, "label").is_some_and(label_splits)
                || g.node_attr(id, "xlabel").is_some_and(label_splits)
            {
                return true;
            }
            if g.node_attr(id, "shape") == Some("epsf")
                || g.node_attr(id, "shapefile").is_some_and(|s| !s.is_empty())
            {
                return true;
            }
        }
        if g.edges.iter().any(|e| {
            color_attr_has_fraction(&e.attrs)
                || ["label", "xlabel", "headlabel", "taillabel"]
                    .iter()
                    .any(|k| e.attrs.get(k).is_some_and(label_splits))
        }) {
            return true;
        }
        g.subgraphs.iter().any(scan)
    }
    scan(graph)
}
fn run_setup_task(
    graph: &Graph,
    layout: &LayoutView<'_>,
    page_fill: &Paint,
    render: &RenderContext,
    task: SetupTask,
) -> SetupOutcome {
    match task {
        SetupTask::Node(id) => SetupOutcome::Node(setup_node(graph, id, page_fill, false, render)),
        SetupTask::Edge(ei) => SetupOutcome::Edge(setup_edge(
            graph,
            &graph.edges[ei],
            false,
            edge_has_splines(graph, layout, ei),
            render,
        )),
    }
}
fn setup_objects(
    graph: &Graph,
    layout: &LayoutView<'_>,
    page_fill: &Paint,
    warned: &mut Vec<String>,
    boundary: &mut Option<String>,
    error_seen: &mut bool,
    render: &RenderContext,
) -> (Vec<NodeRt>, Vec<EdgeRt>) {
    let n_nodes = graph.iter_nodes().count();
    let mut nodes: Vec<Option<NodeRt>> = (0..n_nodes).map_collect(|_| None);
    let mut edges: Vec<Option<EdgeRt>> = graph.edges.iter().map_collect(|_| None);
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
    for (ei, e) in graph.edges.iter().enumerate() {
        out_edges[e.tail].push(ei);
    }
    for list in out_edges.iter_mut() {
        crate::common::sort::sort_by_key(&mut *list, &mut |&ei| (graph.edges[ei].head, ei));
    }
    let mut tasks = Vec::new();
    let mut node_seen = vec![false; n_nodes];
    let mut edge_seen = vec![false; graph.edges.len()];
    for id in 0..n_nodes {
        if !node_seen[id] {
            node_seen[id] = true;
            tasks.push(SetupTask::Node(id));
        }
        for &ei in &out_edges[id] {
            let head = graph.edges[ei].head;
            if !node_seen[head] {
                node_seen[head] = true;
                tasks.push(SetupTask::Node(head));
            }
            if !edge_seen[ei] {
                edge_seen[ei] = true;
                tasks.push(SetupTask::Edge(ei));
            }
        }
    }
    let outcomes: Vec<SetupOutcome> = if setup_needs_serial(graph) || tasks.len() < 32 {
        tasks
            .iter()
            .copied()
            .map(|task| run_setup_task(graph, layout, page_fill, render, task))
            .collect()
    } else {
        crate::common::datapar::par_map_exact(&tasks, |_, &task| {
            run_setup_task(graph, layout, page_fill, render, task)
        })
    };
    let had_boundary = boundary.is_some();
    for (task, outcome) in tasks.into_iter().zip(outcomes) {
        match (task, outcome) {
            (SetupTask::Node(id), SetupOutcome::Node(setup)) => {
                if let Some(name) = setup.unknown_shape
                    && !warned.iter().any(|n| n == &name)
                    && shape::user_shape_first_bind(&name)
                {
                    warned.push(name.clone());
                    warn_stderr(&format!("using box for unknown shape {name}\n"));
                }
                if !had_boundary && boundary.is_none() && setup.boundary.is_some() {
                    *boundary = setup.boundary;
                }
                *error_seen |= setup.error_seen;
                nodes[id] = Some(setup.node);
            }
            (SetupTask::Edge(ei), SetupOutcome::Edge(setup)) => {
                *error_seen |= setup.error_seen;
                edges[ei] = Some(setup.edge);
            }
            _ => unreachable!("setup task kind mismatch"),
        }
    }
    (
        nodes
            .into_iter()
            .map_collect(|n| n.expect("every node is set up")),
        edges
            .into_iter()
            .map_collect(|e| e.expect("every edge is set up")),
    )
}
pub fn from_graph_post_nop(graph: &Graph, target: ImageTarget, adjust_loud: bool) -> RichResult {
    let layout = LayoutView::from_columns(&graph.layout);
    from_graph_post_nop_with_layout(graph, &layout, target, adjust_loud)
}

pub(crate) fn from_graph_post_nop_ctx(
    graph: &Graph,
    target: ImageTarget,
    adjust_loud: bool,
    render: &RenderContext,
) -> RichResult {
    let layout = LayoutView::from_columns(&graph.layout);
    from_graph_post_nop_with_layout_ctx(graph, &layout, target, adjust_loud, render)
}
pub(crate) fn from_graph_post_nop_with_layout(
    graph: &Graph,
    layout: &LayoutView<'_>,
    target: ImageTarget,
    adjust_loud: bool,
) -> RichResult {
    let render = RenderContext::default();
    from_graph_post_nop_with_layout_ctx(graph, layout, target, adjust_loud, &render)
}

pub(crate) fn from_graph_post_nop_with_layout_ctx(
    graph: &Graph,
    layout: &LayoutView<'_>,
    target: ImageTarget,
    adjust_loud: bool,
    render: &RenderContext,
) -> RichResult {
    let layers = layers::Layers::parse(graph);
    warn_pagedir_ignored(graph);
    let plan = layers::plan(&layers, render.layers, &render.langname);
    let bg = background_paint(graph, render);
    graph_label_font_diag(graph, render);
    let layout_ok = nop_layout_ok(graph, layout);
    let mut clusters: Vec<(Vec<usize>, ((f64, f64), (f64, f64)))> = if layout_ok {
        crate::common::cluster::registered(graph)
    } else {
        Vec::new()
    };
    let cluster_paths: Vec<Vec<usize>> = clusters.iter().map_collect(|(p, _)| p.clone());
    let mut error_seen = false;
    let cluster_draws = cluster_draw_pass(graph, &cluster_paths, &mut error_seen, render);
    let mut warned: Vec<String> = Vec::new();
    let mut boundary: Option<String> = None;
    let page_fill = match &bg {
        Some((fill, _, _)) => fill.clone(),
        None => Paint::Str(DEFAULT_FILL.into()),
    };
    let (mut nodes, mut edges) = setup_objects(
        graph,
        layout,
        &page_fill,
        &mut warned,
        &mut boundary,
        &mut error_seen,
        render,
    );
    apply_layout_node_anchors(layout, &mut nodes);
    map_in_place_or_serial(&mut edges, 64, |i, e| {
        let ge = &graph.edges[i];
        let tailport = ge.attrs.get("tailport").unwrap_or("");
        let headport = ge.attrs.get("headport").unwrap_or("");
        e.tail_port = port_of(&nodes[ge.tail], tailport);
        e.head_port = port_of(&nodes[ge.head], headport);
    });
    const P_SIN: f64 = 72.0;
    let mut pos: Vec<(f64, f64)> = {
        let compute = |i: usize| match layout.pos_attr(i) {
            Some([x, y]) => (x / P_SIN, y / P_SIN),
            None => (0.0, 0.0),
        };
        if nodes.len() >= 64 {
            crate::common::datapar::par_map_exact(&nodes, |i, _| compute(i))
        } else {
            (0..nodes.len()).map(compute).collect()
        }
    };
    fn set_label(ge: &crate::cgraph::model::Edge, name: &str, l: Option<&mut TextLabel>) {
        let Some(l) = l else { return };
        if let Some(v) = ge.attrs.get(name)
            && let Some((x, y)) = crate::common::strconv::c_scan_lf_pair(v)
        {
            l.pos = (x, y);
            l.set = true;
        }
    }
    let user_len = layout.user_splines_len().min(edges.len());
    map_in_place_or_serial(&mut edges[..user_len], 64, |i, e| {
        let spls = layout.user_spline(i).map(|spl| {
            let spl = spl.as_spline();
            spl.list
                .iter()
                .map(|b| spline::Bezier {
                    list: b.list.clone(),
                    sflag: b.sflag,
                    eflag: b.eflag,
                    sp: b.sp,
                    ep: b.ep,
                })
                .collect_vec()
        });
        if let Some(spls) = &spls
            && !spls.is_empty()
        {
            let ge = &graph.edges[i];
            set_label(ge, "lp", e.label.as_mut());
            set_label(ge, "xlp", e.xlabel.as_mut());
            set_label(ge, "head_lp", e.head_label.as_mut());
            set_label(ge, "tail_lp", e.tail_label.as_mut());
        }
        if let Some(spls) = spls {
            e.spl = spls;
        }
    });
    apply_layout_edge_anchors(graph, layout, &mut edges);
    let make_cluster_label_at = |i: usize| -> Option<GraphLabel> {
        let (path, _) = &clusters[i];
        let mut label = make_cluster_label(graph, path)?;
        if let Some(lp) = graph.subgraph(path).attrs.own.get("lp")
            && let Some((x, y)) = crate::common::strconv::c_scan_lf_pair(lp)
        {
            label.pos = (x, y);
            label.set = true;
        }
        Some(label)
    };
    let mut cluster_labels: Vec<Option<GraphLabel>> =
        if clusters.len() >= 8 && !setup_needs_serial(graph) {
            let indices: Vec<usize> = (0..clusters.len()).collect();
            crate::common::datapar::par_map_exact(&indices, |_, &i| make_cluster_label_at(i))
        } else {
            (0..clusters.len()).map(make_cluster_label_at).collect()
        };
    const GAP: f64 = 4.0;
    let mut root_label: Option<GraphLabel> = graph
        .attr(&[], AttrCat::Graph, "label")
        .filter(|l| !l.is_empty())
        .map(|raw| {
            let font = text::graph_font(graph);
            let mut quiet = html::HtmlDiag::new(false);
            let label = text::make_graph_label(graph, &font, raw, &mut quiet);
            GraphLabel {
                dimen: label.dimen,
                bits: root_label_side(graph),
                pos: (0.0, 0.0),
                set: false,
            }
        });
    if let Some(gl) = root_label.as_mut()
        && layout_ok
        && let Some(lp) = graph.attr(&[], AttrCat::Graph, "lp")
        && let Some((x, y)) = crate::common::strconv::c_scan_lf_pair(lp)
    {
        gl.pos = (x, y);
        gl.set = true;
    }
    let mut did_adjust = false;
    if boundary.is_none() && layout_ok {
        match adjust_nop_positions(graph, layout, &nodes, &mut pos, &edges, adjust_loud) {
            Ok(moved) => did_adjust = moved,
            Err(text) => {
                if boundary.is_none() {
                    boundary = Some(text);
                }
            }
        }
    }
    if did_adjust && let Some(gl) = root_label.as_mut() {
        gl.set = false;
    }
    let cluster_boxes: Vec<((f64, f64), (f64, f64))> = clusters.iter().map_collect(|(_, bb)| *bb);
    let mut bb = compute_bb(
        graph,
        &nodes,
        &pos,
        &edges,
        &cluster_boxes,
        root_label
            .as_ref()
            .filter(|l| l.set)
            .map(|l| (l.pos, l.dimen)),
    );
    if !layout_ok {
        for n in nodes.iter_mut() {
            n.coord = (0.0, 0.0);
        }
        bb = ((0.0, 0.0), (0.0, 0.0));
    }
    if layout_ok && !late_bool(graph, "notranslate", false) && (bb.0.0 != 0.0 || bb.0.1 != 0.0) {
        nop_translate(
            &mut pos,
            &mut edges,
            &mut bb,
            &mut clusters,
            &mut cluster_labels,
            &mut root_label,
        );
    }
    let did_shift = layout_ok
        && nop_aspect(
            graph,
            layout,
            &mut pos,
            &mut edges,
            &mut bb,
            &mut clusters,
            &mut cluster_labels,
            &mut root_label,
        );
    if did_shift || did_adjust {
        for e in edges.iter_mut() {
            e.spl.clear();
        }
    }
    for (i, n) in nodes.iter_mut().enumerate() {
        n.coord = (pos[i].0 * 72.0, pos[i].1 * 72.0);
    }
    let extent_finite =
        bb.0.0.is_finite() && bb.0.1.is_finite() && bb.1.0.is_finite() && bb.1.1.is_finite();
    if boundary.is_none() && layout_ok && !extent_finite {
        boundary = Some("the drawing extent is not finite (inf/nan in a pos attribute): C's page arithmetic is undefined there".to_string());
    }
    let pos_edges_all = !edges.is_empty() && edges.iter().all(|e| !e.spl.is_empty());
    if layout_ok && extent_finite {
        map_in_place_or_serial(&mut edges, 64, |_, e| {
            let (tail, head) = (e.tail, e.head);
            if e.tail_port.dyna {
                let node_box = (
                    (-nodes[tail].lw, -nodes[tail].ht / 2.0),
                    (nodes[tail].lw, nodes[tail].ht / 2.0),
                );
                e.tail_port = shape::resolve_port(
                    &e.tail_port,
                    nodes[tail].coord,
                    nodes[head].coord,
                    node_box,
                    0,
                );
            }
            if e.head_port.dyna {
                let node_box = (
                    (-nodes[head].lw, -nodes[head].ht / 2.0),
                    (nodes[head].lw, nodes[head].ht / 2.0),
                );
                e.head_port = shape::resolve_port(
                    &e.head_port,
                    nodes[head].coord,
                    nodes[tail].coord,
                    node_box,
                    0,
                );
            }
        });
        let et_present = match crate::render::plain::edge_type(graph) {
            Ok(v) => v,
            Err(e) => {
                if boundary.is_none() {
                    boundary = Some(e.to_string());
                }
                false
            }
        };
        if et_present {
            run_splines(
                graph,
                &mut nodes,
                &mut edges,
                &mut bb,
                !layout.geometry_published(),
            );
            if !pos_edges_all {
                make_port_labels(graph, &mut edges, &mut bb);
            }
        }
        place_cluster_labels(&clusters, &mut cluster_labels);
        if let Err(e) = place_nop_xlabels(
            graph,
            &mut nodes,
            &mut edges,
            &mut bb,
            &clusters,
            &cluster_labels,
        ) && boundary.is_none()
        {
            boundary = Some(e.to_string());
        }
    }
    let glabel: Option<((f64, f64), (f64, f64))> = root_label.as_mut().map(|gl| {
        if !(layout_ok && extent_finite) {
            return ((0.0, 0.0), gl.dimen);
        }
        if gl.set {
            return (gl.pos, gl.dimen);
        }
        let padded = (gl.dimen.0 + 4.0 * GAP, gl.dimen.1 + 2.0 * GAP);
        bb = crate::common::postproc::grow_bb_for_root_label(bb, padded, gl.bits);
        let p = crate::common::postproc::place_root_label_pos(gl.bits, bb, padded);
        (p, gl.dimen)
    });
    let viewport = viewport_of(
        graph,
        &bb,
        size_zoom_of(graph, &bb, init_job_pad(graph, render.pad)),
        |name| {
            graph
                .iter_nodes()
                .find(|(id, _)| graph.node_name(*id) == name)
                .and_then(|(id, _)| nodes.get(id))
                .map(|n| (n.coord.0, n.coord.1))
        },
        render,
    );
    let landscape = match graph.attr(&[], AttrCat::Graph, "rotate") {
        Some(r) => text::c_atoi(r) == 90,
        None => match graph.attr(&[], AttrCat::Graph, "orientation") {
            Some(o) => o.starts_with('l') || o.starts_with('L'),
            None => graph
                .attr(&[], AttrCat::Graph, "landscape")
                .is_some_and(shape::mapbool),
        },
    };
    let zoom = size_zoom_of(graph, &bb, init_job_pad(graph, render.pad));
    let page = paginate_view(
        &bb,
        zoom,
        if landscape { 90 } else { 0 },
        init_job_pad(graph, render.pad),
        init_job_margin(graph),
        graph_centered(graph),
        init_job_dpi(graph, render.dpi),
        viewport,
        crate::render::size_points(graph.attr(&[], AttrCat::Graph, "size")),
    );
    let mut base_prefix: Vec<Prim> = Vec::new();
    let root_glabel = glabel.map(|(mut pos, dimen)| {
        if let Some(anchor) = layout.root_label_anchor()
            && let Some(p) = anchor.fixed.filter(|p| p.0.is_finite() && p.1.is_finite())
        {
            pos = p;
        }
        (pos, dimen)
    });
    let root_label_text = if let Some((pos, dimen)) = root_glabel {
        let mut label_prims = Vec::new();
        let text = graph_label_prims(graph, pos, dimen, &mut label_prims, render);
        base_prefix.extend(wrap_render_channel(
            label_prims,
            layout.root_label_channel(),
        ));
        text
    } else {
        None
    };
    base_prefix.push(Prim::CloseGraphAnchor);
    let root_id = root_obj_id(graph, root_label_text.as_deref());
    let cluster_geoms: Vec<crate::cgraph::model::ClusterGeom> =
        clusters.iter().enumerate().map_collect(|(i, (_, bb))| {
            let label = cluster_labels[i]
                .as_ref()
                .filter(|l| l.set)
                .map(|l| (l.pos, l.dimen));
            crate::cgraph::model::ClusterGeom {
                bb: *bb,
                label_pos: label.map(|(p, _)| p),
                label_dimen: label.map(|(_, d)| d),
            }
        });
    let layer_pages = emit_layer_pages(
        graph,
        layout,
        &nodes,
        &edges,
        &page,
        bg.as_ref(),
        &base_prefix,
        &cluster_paths,
        &cluster_draws,
        &cluster_geoms,
        target,
        &mut boundary,
        &layers,
        &plan,
        &root_id,
        render,
    );
    let prims = layer_pages
        .first()
        .map(|p| p.prims.clone())
        .unwrap_or_default();
    let graph_map = {
        let subst =
            |v: &str| text::subst_obj_graph(&graph.name(), root_label_text.as_deref(), v, true);
        let gattrs = |k: &str| {
            graph
                .attr(&[], AttrCat::Graph, k)
                .filter(|v| !v.is_empty())
                .map(|v| subst(v))
        };
        let url = gattrs("href").or_else(|| gattrs("URL"));
        let tooltip_attr = graph
            .attr(&[], AttrCat::Graph, "tooltip")
            .filter(|v| !v.is_empty());
        let tooltip = tooltip_attr
            .map(|t| subst(&preprocess_tooltip(graph, t)))
            .or_else(|| root_label_text.clone());
        let target = gattrs("target");
        let graph_id = root_obj_id(graph, root_label_text.as_deref());
        if url.is_some() || tooltip_attr.is_some() {
            Some((graph_id, url, tooltip, target))
        } else {
            None
        }
    };
    RichResult {
        page,
        comment: graph
            .attr(&[], AttrCat::Graph, "comment")
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        title: {
            let name = graph.name();
            if !name.is_empty() && !name.starts_with('%') {
                Some(name.to_string())
            } else {
                None
            }
        },
        stylesheet: graph
            .attr(&[], AttrCat::Graph, "stylesheet")
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        boundary,
        error_seen,
        graph_map,
        graph_id: layer_pages
            .first()
            .map(|p| p.graph_id.clone())
            .unwrap_or_else(|| root_id.clone()),
        graph_class: graph
            .attr(&[], AttrCat::Graph, "class")
            .filter(|v| !v.is_empty())
            .map(str::to_string),
        prims,
        layers: layer_pages,
        layer_total: plan.num,
        device_colors: render.colors,
    }
}
pub fn from_graph_post_dot(graph: &Graph, target: ImageTarget) -> RichResult {
    let layout = LayoutView::from_columns(&graph.layout);
    from_graph_post_dot_with_layout(graph, &layout, target)
}

pub(crate) fn from_graph_post_dot_ctx(
    graph: &Graph,
    target: ImageTarget,
    render: &RenderContext,
) -> RichResult {
    let layout = LayoutView::from_columns(&graph.layout);
    from_graph_post_dot_with_layout_ctx(graph, &layout, target, render)
}
pub(crate) fn from_graph_post_dot_with_layout(
    graph: &Graph,
    layout: &LayoutView<'_>,
    target: ImageTarget,
) -> RichResult {
    let render = RenderContext::default();
    from_graph_post_dot_with_layout_ctx(graph, layout, target, &render)
}

pub(crate) fn from_graph_post_dot_with_layout_ctx(
    graph: &Graph,
    layout: &LayoutView<'_>,
    target: ImageTarget,
    render: &RenderContext,
) -> RichResult {
    let layers = layers::Layers::parse(graph);
    warn_pagedir_ignored(graph);
    let plan = layers::plan(&layers, render.layers, &render.langname);
    let bg = background_paint(graph, render);
    graph_label_font_diag(graph, render);
    let mut error_seen = false;
    let cluster_paths = layout.cluster_paths();
    let cluster_draws = cluster_draw_pass(graph, &cluster_paths, &mut error_seen, render);
    let mut warned: Vec<String> = Vec::new();
    let mut boundary: Option<String> = None;
    let page_fill = match &bg {
        Some((fill, _, _)) => fill.clone(),
        None => Paint::Str(DEFAULT_FILL.into()),
    };
    let (mut nodes, mut edges) = setup_objects(
        graph,
        layout,
        &page_fill,
        &mut warned,
        &mut boundary,
        &mut error_seen,
        render,
    );
    map_in_place_or_serial(&mut nodes, 64, |id, n| {
        n.coord = layout.pos(id).unwrap_or((0.0, 0.0));
        if let Some(geom) = layout.node_geom(id) {
            n.lw = geom.lw;
            n.rw = geom.rw;
            n.ht = geom.ht;
        }
        if let Some(pos) = layout.node_xlabel_pos(id)
            && let Some(xl) = n.xlabel.as_mut()
        {
            xl.pos = pos;
            xl.set = true;
        }
    });
    apply_layout_node_anchors(layout, &mut nodes);
    map_in_place_or_serial(&mut edges, 64, |ei, e| {
        if layout.edge_label_pos(ei).is_none() && layout.edge_label_anchor(ei).is_none() {
            e.label = None;
        }
        if layout.edge_xlabel_pos(ei).is_none() && layout.edge_xlabel_anchor(ei).is_none() {
            e.xlabel = None;
        }
        layout.spline_into(ei, &mut e.spl);
        if let Some(pos) = layout.edge_label_pos(ei)
            && let Some(l) = e.label.as_mut()
        {
            l.pos = pos;
            l.set = layout.edge_label_set(ei);
        }
        if let Some(pos) = layout.edge_xlabel_pos(ei)
            && let Some(l) = e.xlabel.as_mut()
        {
            l.pos = pos;
            l.set = true;
        }
        if let Some(pos) = layout.head_label_pos(ei)
            && let Some(l) = e.head_label.as_mut()
        {
            l.pos = pos;
            l.set = layout.head_label_set(ei);
        }
        if let Some(pos) = layout.tail_label_pos(ei)
            && let Some(l) = e.tail_label.as_mut()
        {
            l.pos = pos;
            l.set = layout.tail_label_set(ei);
        }
    });
    apply_layout_edge_anchors(graph, layout, &mut edges);
    let bb = layout.bb();
    let mut base_prefix: Vec<Prim> = Vec::new();
    let dot_root = match (layout.root_label_pos(), layout.root_label_dimen()) {
        (Some(mut pos), Some(dimen)) => {
            if let Some(anchor) = layout.root_label_anchor()
                && let Some(p) = anchor.fixed.filter(|p| p.0.is_finite() && p.1.is_finite())
            {
                pos = p;
            }
            Some((pos, dimen))
        }
        _ => None,
    };
    let root_label_text = if let Some((pos, dimen)) = dot_root {
        let mut label_prims = Vec::new();
        let text = graph_label_prims(graph, pos, dimen, &mut label_prims, render);
        base_prefix.extend(wrap_render_channel(
            label_prims,
            layout.root_label_channel(),
        ));
        text
    } else {
        None
    };
    base_prefix.push(Prim::CloseGraphAnchor);
    let root_id = root_obj_id(graph, root_label_text.as_deref());
    let viewport = viewport_of(
        graph,
        &bb,
        size_zoom_of(graph, &bb, init_job_pad(graph, render.pad)),
        |name| {
            graph
                .iter_nodes()
                .find(|(id, _)| graph.node_name(*id) == name)
                .and_then(|(id, _)| nodes.get(id))
                .map(|n| (n.coord.0, n.coord.1))
        },
        render,
    );
    let landscape = match graph.attr(&[], AttrCat::Graph, "rotate") {
        Some(r) => text::c_atoi(r) == 90,
        None => match graph.attr(&[], AttrCat::Graph, "orientation") {
            Some(o) => o.starts_with('l') || o.starts_with('L'),
            None => graph
                .attr(&[], AttrCat::Graph, "landscape")
                .is_some_and(shape::mapbool),
        },
    };
    let zoom = size_zoom_of(graph, &bb, init_job_pad(graph, render.pad));
    let page = paginate_view(
        &bb,
        zoom,
        if landscape { 90 } else { 0 },
        init_job_pad(graph, render.pad),
        init_job_margin(graph),
        graph_centered(graph),
        init_job_dpi(graph, render.dpi),
        viewport,
        crate::render::size_points(graph.attr(&[], AttrCat::Graph, "size")),
    );
    let graph_map = {
        let subst =
            |v: &str| text::subst_obj_graph(&graph.name(), root_label_text.as_deref(), v, true);
        let gattrs = |k: &str| {
            graph
                .attr(&[], AttrCat::Graph, k)
                .filter(|v| !v.is_empty())
                .map(|v| subst(v))
        };
        let url = gattrs("href").or_else(|| gattrs("URL"));
        let tooltip_attr = graph
            .attr(&[], AttrCat::Graph, "tooltip")
            .filter(|v| !v.is_empty());
        let tooltip = tooltip_attr
            .map(|t| subst(&preprocess_tooltip(graph, t)))
            .or_else(|| root_label_text.clone());
        let target = gattrs("target");
        let graph_id = root_obj_id(graph, root_label_text.as_deref());
        if url.is_some() || tooltip_attr.is_some() {
            Some((graph_id, url, tooltip, target))
        } else {
            None
        }
    };
    let layout_clusters: Vec<crate::cgraph::model::ClusterGeom> = (0..layout.clusters_len())
        .filter_map(|i| layout.cluster(i))
        .collect();
    let layer_pages = emit_layer_pages(
        graph,
        layout,
        &nodes,
        &edges,
        &page,
        bg.as_ref(),
        &base_prefix,
        &cluster_paths,
        &cluster_draws,
        &layout_clusters,
        target,
        &mut boundary,
        &layers,
        &plan,
        &root_id,
        render,
    );
    let prims = layer_pages
        .first()
        .map(|p| p.prims.clone())
        .unwrap_or_default();
    RichResult {
        page,
        comment: graph
            .attr(&[], AttrCat::Graph, "comment")
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        title: {
            let name = graph.name();
            if !name.is_empty() && !name.starts_with('%') {
                Some(name.to_string())
            } else {
                None
            }
        },
        stylesheet: graph
            .attr(&[], AttrCat::Graph, "stylesheet")
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        boundary,
        error_seen,
        graph_map,
        graph_id: layer_pages
            .first()
            .map(|p| p.graph_id.clone())
            .unwrap_or_else(|| root_id.clone()),
        graph_class: graph
            .attr(&[], AttrCat::Graph, "class")
            .filter(|v| !v.is_empty())
            .map(str::to_string),
        prims,
        layers: layer_pages,
        layer_total: plan.num,
        device_colors: render.colors,
    }
}
struct ClusterDraw {
    scheme: color::ColorScheme,
    style: Style,
    striped: bool,
    rounded: bool,
    filled: bool,
    peripheries: i32,
    pen: Option<Paint>,
    stripes: Vec<(f64, Paint, bool)>,
    label: Option<crate::common::shape::text::TextLabel>,
}
fn cluster_draw(graph: &Graph, path: &[usize], render: &RenderContext) -> (ClusterDraw, bool) {
    let mut error_seen = false;
    let sg = graph.subgraph(path);
    let scheme = object_colorscheme(
        sg.attrs.own.get("colorscheme"),
        graph.attr(&[], AttrCat::Graph, "colorscheme"),
        render.colors,
    );
    let (style_words, style_error) = parse_style(sg.attrs.own.get("style").unwrap_or(""));
    if let Some(err) = &style_error {
        crate::common::err_stderr(err);
        error_seen = true;
    }
    let mut filled = false;
    let mut radial = false;
    let mut striped = false;
    let mut rounded = false;
    let mut pen_words: Vec<StyleWord> = Vec::new();
    for w in &style_words {
        match w.text.as_str() {
            "filled" => {
                filled = true;
                pen_words.push(w.clone());
            }
            "radial" => {
                filled = true;
                radial = true;
            }
            "striped" => striped = true,
            "rounded" => rounded = true,
            _ => pen_words.push(w.clone()),
        }
    }
    for w in &pen_words {
        if !is_pen_style_word(&w.text) {
            crate::common::warn_stderr(&format!(
                "gvrender_set_style: unsupported style {} - ignoring\n",
                w.text
            ));
        }
    }
    let node_style = NodeStyle::from_words(&pen_words);
    let attr = |name: &str| {
        (0..=path.len())
            .rev()
            .find_map(|d| {
                graph
                    .subgraph(&path[..d])
                    .attrs
                    .own
                    .get(name)
                    .filter(|v| !v.is_empty())
            })
            .or_else(|| {
                graph
                    .attr_def(path, AttrCat::Graph, name)
                    .map(|d| d.defval)
                    .filter(|v| !v.is_empty())
            })
    };
    let color = attr("color");
    let pencolor = attr("pencolor").or(color).unwrap_or(DEFAULT_COLOR);
    let mut fillcolor = attr("fillcolor").or(color).map(str::to_string);
    if !filled || fillcolor.is_none() {
        if let Some(bg) = attr("bgcolor") {
            fillcolor = Some(bg.to_string());
            filled = true;
        }
    }
    let fill_name = fillcolor.as_deref().unwrap_or(DEFAULT_FILL).to_string();
    let mut gradient = None;
    let fill = if filled {
        match find_stop_color(&fill_name, Some(render)) {
            Some((c0, c1, frac)) => {
                let fill = to_paint(color::resolve(&scheme, &c0));
                gradient = Some(Gradient {
                    radial,
                    stop: to_paint(color::resolve(
                        &scheme,
                        c1.as_deref().unwrap_or(DEFAULT_COLOR),
                    )),
                    angle: late_int_angle(attr("gradientangle")),
                    frac,
                });
                fill
            }
            None => to_paint(color::resolve(&scheme, &fill_name)),
        }
    } else {
        Paint::Str(DEFAULT_FILL.into())
    };
    let penwidth_attr = attr("penwidth").and_then(text::c_atof);
    let penwidth = node_style.drawn_penwidth(penwidth_attr.unwrap_or(1.0), penwidth_attr.is_some());
    let peripheries = match attr("peripheries") {
        Some(p) if !p.is_empty() => match crate::common::strconv::c_strtol(p) {
            Some(v) if v <= i32::MAX as i64 => v.max(0) as i32,
            _ => 1,
        },
        _ => 1,
    };
    let pen = (peripheries != 0).then(|| to_paint(color::resolve(&scheme, pencolor)));
    let (stripes, rv) = if striped {
        striped_segs(&fill_name, &scheme, Some(render))
    } else {
        (Vec::new(), 0)
    };
    if rv > 1 {
        crate::common::prev_stderr(&format!("in cluster {}\n", sg.name()));
        render.note_max_error(rv == 2);
    }
    let label = match sg.attrs.own.get("label").filter(|l| !l.is_empty()) {
        Some(raw) => {
            let font = text::graph_font_at(graph, path);
            let mut quiet = html::HtmlDiag::new(false);
            Some(text::make_graph_label_at(
                graph, path, raw, &font, &mut quiet,
            ))
        }
        None => None,
    };
    if let Some(label) = &label {
        let mut scratch = Vec::new();
        emit_plain_label(&mut scratch, label, &scheme, None);
    }
    (
        ClusterDraw {
            scheme,
            style: Style {
                gradient,
                ..Style::shape(fill, Paint::Str("none".into()), penwidth, node_style.pen())
            },
            striped,
            rounded,
            filled,
            peripheries,
            pen,
            stripes,
            label,
        },
        error_seen,
    )
}
fn cluster_draw_pass(
    graph: &Graph,
    paths: &[Vec<usize>],
    error_seen: &mut bool,
    render: &RenderContext,
) -> Vec<ClusterDraw> {
    fn collect_order(children: &[Vec<usize>], slots: &[usize], order: &mut Vec<usize>) {
        for &i in slots {
            order.push(i);
            collect_order(children, &children[i + 1], order);
        }
    }
    let children = crate::render::plain::cluster_tree(paths);
    let mut order = Vec::with_capacity(paths.len());
    collect_order(&children, &children[0], &mut order);
    let results: Vec<(ClusterDraw, bool)> = if order.len() < 8 || setup_needs_serial(graph) {
        order
            .iter()
            .map(|&i| cluster_draw(graph, &paths[i], render))
            .collect()
    } else {
        crate::common::datapar::par_map_exact(&order, |_, &i| {
            cluster_draw(graph, &paths[i], render)
        })
    };
    let mut draws: Vec<Option<ClusterDraw>> = (0..paths.len()).map_collect(|_| None);
    for (i, (draw, failed)) in order.into_iter().zip(results) {
        *error_seen |= failed;
        draws[i] = Some(draw);
    }
    draws
        .into_iter()
        .map_collect(|d| d.expect("every cluster is planned"))
}
fn striped_segs(
    clrs: &str,
    scheme: &color::ColorScheme,
    render: Option<&RenderContext>,
) -> (Vec<(f64, Paint, bool)>, i32) {
    let (segs, rv) = parse_segs(clrs, render);
    let mut out = Vec::new();
    let Some(segs) = segs else { return (out, rv) };
    for (i, s) in segs.iter().enumerate() {
        let Some(color) = &s.color else { break };
        if s.t <= 0.0 {
            continue;
        }
        out.push((
            s.t,
            to_paint(color::resolve(scheme, color)),
            i + 1 == segs.len(),
        ));
    }
    (out, rv)
}
fn emit_clusters_prims(
    graph: &Graph,
    layout: &LayoutView<'_>,
    paths: &[Vec<usize>],
    draws: &[ClusterDraw],
    geoms: &[crate::cgraph::model::ClusterGeom],
    cluster_children: &[Vec<usize>],
    ranks: &[usize],
    slots: &[usize],
    out: &mut Vec<Prim>,
    boundary: &mut Option<String>,
    layer: Option<&layers::LayerSel<'_>>,
    render: &RenderContext,
) {
    let pfx = layer
        .and_then(layers::LayerSel::id_prefix)
        .unwrap_or_default();
    for &i in slots {
        let path = &paths[i];
        if let Some(s) = layer
            && !layers::clust_in_layer(graph, path, s)
        {
            continue;
        }
        let my_seq = graph.subgraph(path).seq();
        let geom = &geoms[i];
        let sg = graph.subgraph(path);
        let d = &draws[i];
        let scheme = &d.scheme;
        let filled = d.filled;
        let rounded = d.rounded;
        let striped = d.striped;
        let peripheries = d.peripheries;
        let style = d.style.clone();
        let pen_paint = || d.pen.clone().unwrap_or_else(|| Paint::Str("none".into()));
        let invisible = style.pen == Pen::None;
        let mut children: Vec<Prim> = Vec::new();
        let attr = |name: &str| {
            (0..=path.len())
                .rev()
                .find_map(|d| {
                    graph
                        .subgraph(&path[..d])
                        .attrs
                        .own
                        .get(name)
                        .filter(|v| !v.is_empty())
                })
                .or_else(|| {
                    graph
                        .attr_def(path, AttrCat::Graph, name)
                        .map(|d| d.defval)
                        .filter(|v| !v.is_empty())
                })
        };
        let ll = geom.bb.0;
        let ur = geom.bb.1;
        let box_pts = vec![ll, (ll.0, ur.1), ur, (ur.0, ll.1)];
        if invisible {
        } else if rounded {
            if peripheries != 0 || filled {
                let af = [ll, (ur.0, ll.1), ur, (ll.0, ur.1)];
                let rstyle = Style {
                    stroke: if peripheries != 0 {
                        pen_paint()
                    } else {
                        Paint::Str("none".into())
                    },
                    ..style
                };
                round_corners(
                    &mut children,
                    &af,
                    &rstyle,
                    PolyStyle {
                        rounded: true,
                        ..Default::default()
                    },
                    filled,
                );
            }
        } else if striped {
            let sstyle = Style {
                stroke: if peripheries != 0 {
                    pen_paint()
                } else {
                    Paint::Str("none".into())
                },
                ..style
            };
            let af = [ll, (ur.0, ll.1), ur, (ll.0, ur.1)];
            striped_box(&mut children, af, &d.stripes, &sstyle, false);
            children.push(Prim::Polygon {
                pts: box_pts,
                style: sstyle,
                filled: false,
            });
        } else if peripheries != 0 {
            children.push(Prim::Polygon {
                pts: box_pts,
                style: Style {
                    stroke: pen_paint(),
                    ..style
                },
                filled,
            });
        } else if filled {
            let mut fill_style = d.style.clone();
            fill_style.pen = Pen::Solid;
            children.push(Prim::Polygon {
                pts: box_pts,
                style: fill_style,
                filled: true,
            });
        }
        let clabel = if let Some(label) = &d.label {
            let anchor = layout.cluster_label_anchors(i);
            let resolved = anchor.and_then(|a| crate::layout::resolve_label_anchor(&a, None));
            let placement = match (geom.label_pos, geom.label_dimen) {
                (Some(pos), Some(dimen)) => Some((resolved.unwrap_or(pos), dimen)),
                _ => resolved.map(|pos| (pos, label.dimen)),
            };
            placement.map(|(pos, dimen)| {
                let mut label = label.clone();
                label.pos = pos;
                label.dimen = dimen;
                label.set = true;
                label
            })
        } else {
            None
        };
        let ltext = clabel.as_ref().map(|l| l.text.clone());
        let subst = |v: &str| text::subst_obj_graph(&sg.name(), ltext.as_deref(), v, true);
        let curl = attr("href").or_else(|| attr("URL")).map(|v| subst(v));
        let ctarget = attr("target").map(|v| subst(v));
        let ctooltip_attr = attr("tooltip");
        let ctooltip = ctooltip_attr
            .map(|t| subst(&preprocess_tooltip(graph, t)))
            .or_else(|| ltext.clone());
        let raw_cluster_id = attr("id")
            .map(str::to_string)
            .unwrap_or_else(|| prefixed_obj_id(graph, "clust", my_seq));
        let mut cluster_id_buf = String::with_capacity(pfx.len() + raw_cluster_id.len());
        cluster_id_buf.push_str(&pfx);
        cluster_id_buf.push_str(&raw_cluster_id);
        let cluster_id = subst(&cluster_id_buf);
        if let Some(label) = &clabel {
            let ctx = HtmlAnchorCtx {
                obj_id: &cluster_id,
                obj_url: curl.clone(),
                obj_target: ctarget.clone(),
                obj_tooltip: ctooltip.clone(),
                explicit_tooltip: ctooltip_attr.is_some(),
                subst: &subst,
                render,
            };
            children.push(Prim::Role(Role::CLabel));
            if !invisible {
                let mut label_prims = Vec::new();
                emit_plain_label(&mut label_prims, &label, scheme, Some(&ctx));
                let channel = layout.cluster_label_channels(i);
                children.extend(wrap_render_channel(label_prims, channel));
            }
            children.push(Prim::Role(Role::CDraw));
        }
        if curl.is_some() || ctooltip_attr.is_some() {
            children = vec![Prim::Anchor {
                id: Some(cluster_id.clone()),
                href: curl,
                tooltip: ctooltip,
                target: ctarget,
                map: Some(MapArea {
                    last: true,
                    ..map_rect_area(ll, ur)
                }),
                children,
                generated_anchor: false,
            }];
        }
        out.push(Prim::ClusterRank(ranks[i]));
        out.push(Prim::Group {
            id: cluster_id,
            class: group_class("cluster", attr("class")),
            title: Some(sg.name().to_string()),
            xdot: XdotTarget::Cluster(i),
            children,
        });
        emit_clusters_prims(
            graph,
            layout,
            paths,
            draws,
            geoms,
            cluster_children,
            ranks,
            &cluster_children[i + 1],
            out,
            boundary,
            layer,
            render,
        );
    }
}
fn emit_cluster_prefix(
    graph: &Graph,
    layout: &LayoutView<'_>,
    paths: &[Vec<usize>],
    draws: &[ClusterDraw],
    geoms: &[crate::cgraph::model::ClusterGeom],
    out: &mut Vec<Prim>,
    boundary: &mut Option<String>,
    layer: Option<&layers::LayerSel<'_>>,
    render: &RenderContext,
) {
    let children = crate::render::plain::cluster_tree(paths);
    let mut ranks = vec![0usize; paths.len()];
    let mut next = 0usize;
    fn rank(children: &[Vec<usize>], slots: &[usize], ranks: &mut [usize], next: &mut usize) {
        for &i in slots {
            rank(children, &children[i + 1], ranks, next);
            ranks[i] = *next;
            *next += 1;
        }
    }
    rank(&children, &children[0], &mut ranks, &mut next);
    emit_clusters_prims(
        graph,
        layout,
        paths,
        draws,
        geoms,
        &children,
        &ranks,
        &children[0],
        out,
        boundary,
        layer,
        render,
    );
}
fn nodesep(graph: &Graph) -> f64 {
    let inches = match graph.attr(&[], AttrCat::Graph, "nodesep") {
        Some(raw) if !raw.is_empty() => text::c_atof(raw)
            .map(|v| v.max(0.02))
            .unwrap_or(DEFAULT_NODESEP),
        _ => DEFAULT_NODESEP,
    };
    inches * 72.0
}
fn size_zoom_of(graph: &Graph, bb: &(Pt, Pt), pad: Pt) -> f64 {
    let drawing = (bb.1.0 - bb.0.0 + 2.0 * pad.0, bb.1.1 - bb.0.1 + 2.0 * pad.1);
    crate::render::size_zoom(graph.attr(&[], AttrCat::Graph, "size"), drawing).unwrap_or(1.0)
}
fn viewport_of(
    graph: &Graph,
    bb: &(Pt, Pt),
    zoom: f64,
    coord: impl Fn(&str) -> Option<Pt>,
    render: &RenderContext,
) -> Option<crate::render::ViewportOverride> {
    let pad = init_job_pad(graph, render.pad);
    let view_default = (
        (bb.1.0 - bb.0.0 + 2.0 * pad.0) * zoom,
        (bb.1.1 - bb.0.1 + 2.0 * pad.1) * zoom,
    );
    let focus_default = ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0);
    crate::render::viewport_override(
        graph.attr(&[], AttrCat::Graph, "viewport"),
        view_default,
        zoom,
        focus_default,
        Some(&|name: &str| coord(name)),
    )
}
fn late_bool(graph: &Graph, name: &str, default: bool) -> bool {
    if graph.attr_def(&[], AttrCat::Graph, name).is_none() {
        return default;
    }
    let value = graph.attr(&[], AttrCat::Graph, name).unwrap_or_default();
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
fn compute_bb(
    graph: &Graph,
    nodes: &[NodeRt],
    pos: &[(f64, f64)],
    edges: &[EdgeRt],
    clusters: &[((f64, f64), (f64, f64))],
    root_label: Option<((f64, f64), (f64, f64))>,
) -> (Pt, Pt) {
    let live = graph.node_live();
    let count = live.iter().filter(|&&l| l).count();
    if count == 0 && clusters.is_empty() {
        return ((0.0, 0.0), (0.0, 0.0));
    }
    fn merge(bb: &mut ((f64, f64), (f64, f64)), other: ((f64, f64), (f64, f64))) {
        bb.0.0 = bb.0.0.min(other.0.0);
        bb.0.1 = bb.0.1.min(other.0.1);
        bb.1.0 = bb.1.0.max(other.1.0);
        bb.1.1 = bb.1.1.max(other.1.1);
    }
    let node_bb = |i: usize| -> ((f64, f64), (f64, f64)) {
        let n = &nodes[i];
        let p = (pos[i].0 * 72.0, pos[i].1 * 72.0);
        let s2 = ((n.lw + n.rw) / 2.0, n.ht / 2.0);
        ((p.0 - s2.0, p.1 - s2.1), (p.0 + s2.0, p.1 + s2.1))
    };
    let edge_bb = |e: &EdgeRt| -> ((f64, f64), (f64, f64)) {
        let mut eb = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for spl in &e.spl {
            for p in &spl.list {
                eb.0.0 = eb.0.0.min(p.0);
                eb.0.1 = eb.0.1.min(p.1);
                eb.1.0 = eb.1.0.max(p.0);
                eb.1.1 = eb.1.1.max(p.1);
            }
        }
        for label in [
            e.label.as_ref(),
            e.head_label.as_ref(),
            e.tail_label.as_ref(),
            e.xlabel.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if !label.set {
                continue;
            }
            let min = (
                label.pos.0 - label.dimen.0 / 2.0,
                label.pos.1 - label.dimen.1 / 2.0,
            );
            let max = (
                label.pos.0 + label.dimen.0 / 2.0,
                label.pos.1 + label.dimen.1 / 2.0,
            );
            eb.0.0 = eb.0.0.min(min.0);
            eb.0.1 = eb.0.1.min(min.1);
            eb.1.0 = eb.1.0.max(max.0);
            eb.1.1 = eb.1.1.max(max.1);
        }
        eb
    };
    let mut bb = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    if nodes.len() + edges.len() + clusters.len() >= 256 {
        #[derive(Clone, Copy)]
        enum BbTask {
            Node(usize),
            Edge(usize),
            Cluster(usize),
        }
        let mut tasks = Vec::with_capacity(nodes.len() + edges.len() + clusters.len());
        for (i, _) in nodes.iter().enumerate() {
            if live.get(i).copied().unwrap_or(true) {
                tasks.push(BbTask::Node(i));
            }
        }
        for i in 0..edges.len() {
            tasks.push(BbTask::Edge(i));
        }
        for i in 0..clusters.len() {
            tasks.push(BbTask::Cluster(i));
        }
        let parts = crate::common::datapar::par_map_exact(&tasks, |_, &task| match task {
            BbTask::Node(i) => node_bb(i),
            BbTask::Edge(i) => edge_bb(&edges[i]),
            BbTask::Cluster(i) => clusters[i],
        });
        for part in parts {
            merge(&mut bb, part);
        }
    } else {
        for (i, _) in nodes.iter().enumerate() {
            if live.get(i).copied().unwrap_or(true) {
                merge(&mut bb, node_bb(i));
            }
        }
        for e in edges {
            merge(&mut bb, edge_bb(e));
        }
        for &cluster in clusters {
            merge(&mut bb, cluster);
        }
    }
    if let Some((pos, dimen)) = root_label {
        merge(
            &mut bb,
            (
                (pos.0 - dimen.0 / 2.0, pos.1 - dimen.1 / 2.0),
                (pos.0 + dimen.0 / 2.0, pos.1 + dimen.1 / 2.0),
            ),
        );
    }
    bb
}
struct SplineTaskOutput {
    splines: Vec<(usize, spline::Bezier)>,
    labels: Vec<(usize, Pt)>,
    warnings: Vec<String>,
    bb: (Pt, Pt),
}
fn run_splines(
    graph: &Graph,
    nodes: &mut [NodeRt],
    edges: &mut [EdgeRt],
    bb: &mut (Pt, Pt),
    warn_arrows: bool,
) {
    let sep = nodesep(graph);
    let n_edges = edges.len();
    let mut dict_order: Vec<usize> = (0..n_edges).collect_vec();
    crate::common::sort::sort_by_key(&mut dict_order, &mut |&ei| {
        (edges[ei].tail, edges[ei].head, ei)
    });
    let mut class_of = vec![usize::MAX; n_edges];
    let mut class_leader: Vec<usize> = Vec::new();
    let mut class_size: Vec<usize> = Vec::new();
    type ClassKey = (NodeId, NodeId, (u64, u64), (u64, u64));
    let class_key = |e: &EdgeRt| -> ClassKey {
        let bits = |p: Pt| (p.0.to_bits(), p.1.to_bits());
        if e.tail < e.head {
            (e.tail, e.head, bits(e.tail_port.p), bits(e.head_port.p))
        } else if e.tail > e.head {
            (e.head, e.tail, bits(e.head_port.p), bits(e.tail_port.p))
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
            (e.tail, e.tail, bits(p1), bits(p2))
        }
    };
    let mut class_lookup: std::collections::HashMap<ClassKey, usize> =
        std::collections::HashMap::new();
    for &i in &dict_order {
        if !edges[i].spl.is_empty() {
            continue;
        }
        let key = class_key(&edges[i]);
        match class_lookup.get(&key).copied() {
            Some(ci) => {
                class_of[i] = ci;
                class_size[ci] += 1;
            }
            None => {
                let ci = class_leader.len();
                class_lookup.insert(key, ci);
                class_leader.push(i);
                class_of[i] = ci;
                class_size.push(1);
            }
        }
    }
    let mut class_members: Vec<Vec<usize>> = vec![Vec::new(); class_leader.len()];
    for &i in &dict_order {
        let ci = class_of[i];
        if ci != usize::MAX {
            class_members[ci].push(i);
        }
    }
    let dims_all: Vec<shape::NodeDims> = nodes.iter().map(NodeRt::dims).collect();
    let leaders: Vec<usize> = (0..n_edges)
        .filter(|&i| edges[i].spl.is_empty() && class_leader[class_of[i]] == i)
        .collect();
    let initial_bb = *bb;
    let compute = |&i: &usize| -> SplineTaskOutput {
        let mut local_bb = initial_bb;
        let mut warnings = Vec::new();
        let cnt = class_size[class_of[i]];
        let tail = edges[i].tail;
        let head = edges[i].head;
        let tail_coord = nodes[tail].coord;
        let head_coord = nodes[head].coord;
        let tail_shape = end_shape(&nodes[tail], &dims_all[tail]);
        let mut members = class_members[class_of[i]].clone();
        members[1..].reverse();
        if warn_arrows {
            for &j in &members {
                let e = &graph.edges[j];
                let (_, w) = spline::arrow_flags_warned(
                    matches!(graph.kind(), GraphKind::Digraph),
                    e.attrs.get("dir").filter(|v| !v.is_empty()),
                    e.attrs.get("arrowhead").filter(|v| !v.is_empty()),
                    e.attrs.get("arrowtail").filter(|v| !v.is_empty()),
                );
                if let Some(w) = w {
                    warnings.push(w);
                }
            }
        }
        let drawn: Vec<spline::Bezier>;
        let mut label_positions: Vec<Option<Pt>> = Vec::new();
        if tail == head {
            let label_sizes: Vec<Option<(f64, f64)>> = members
                .iter()
                .map_collect(|&j| edges[j].label.as_ref().map(|l| l.dimen));
            let member_flags: Vec<(u32, u32)> = members
                .iter()
                .map_collect(|&j| (edges[j].sflag, edges[j].eflag));
            let params = spline::SelfArcParams {
                coord: tail_coord,
                lw: nodes[tail].lw,
                rw: nodes[tail].rw,
                ht: nodes[tail].ht,
                shape: &tail_shape,
                member_flags: &member_flags,
                cnt,
                stepx: sep,
                penwidth: edges[i].penwidth,
                arrowsize: edges[i].arrowsize,
                label_sizes: &label_sizes,
            };
            let (list, lpos) = spline::make_self_edge(
                &params,
                &edges[i].tail_port,
                &edges[i].head_port,
                &mut local_bb,
            );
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
            )> = members.iter().map_collect(|&j| {
                let m_tail = edges[j].tail;
                let m_head = edges[j].head;
                (
                    nodes[m_tail].coord,
                    nodes[m_head].coord,
                    &edges[j].tail_port,
                    &edges[j].head_port,
                    end_shape(&nodes[m_tail], &dims_all[m_tail]),
                    end_shape(&nodes[m_head], &dims_all[m_head]),
                    edges[j].sflag,
                    edges[j].eflag,
                    edges[j].arrowsize,
                )
            });
            drawn = spline::make_straight_edges(
                tail_coord,
                head_coord,
                &edges[i].tail_port,
                &edges[i].head_port,
                sep,
                edges[i].penwidth,
                edges[i].arrowsize,
                &specs,
                &mut local_bb,
            );
        }
        let mut splines = Vec::new();
        for (k, &j) in members.iter().enumerate() {
            if let Some(b) = drawn.get(k) {
                splines.push((j, b.clone()));
            }
        }
        let mut labels = Vec::new();
        for (k, &j) in members.iter().enumerate() {
            let Some(pos) = label_positions.get(k).copied().flatten() else {
                continue;
            };
            if let Some(l) = edges[j].label.as_ref() {
                labels.push((j, pos));
                grow_bb(&mut local_bb, pos, l.dimen);
            }
        }
        SplineTaskOutput {
            splines,
            labels,
            warnings,
            bb: local_bb,
        }
    };
    let results: Vec<SplineTaskOutput> = if leaders.len() >= 8 {
        crate::common::datapar::par_map_exact(&leaders, |_, &i| compute(&i))
    } else {
        leaders.iter().map(&compute).collect()
    };
    let mut merged_bb = initial_bb;
    for out in results {
        for w in out.warnings {
            crate::common::warn_stderr(&w);
        }
        for (j, b) in out.splines {
            edges[j].spl = vec![b];
        }
        for (j, pos) in out.labels {
            if let Some(l) = edges[j].label.as_mut() {
                l.pos = pos;
                l.set = true;
            }
        }
        if out.bb.0.0 < merged_bb.0.0 {
            merged_bb.0.0 = out.bb.0.0;
        }
        if out.bb.0.1 < merged_bb.0.1 {
            merged_bb.0.1 = out.bb.0.1;
        }
        if out.bb.1.0 > merged_bb.1.0 {
            merged_bb.1.0 = out.bb.1.0;
        }
        if out.bb.1.1 > merged_bb.1.1 {
            merged_bb.1.1 = out.bb.1.1;
        }
    }
    *bb = merged_bb;
}
fn end_shape<'a>(n: &'a NodeRt, dims: &'a shape::NodeDims) -> spline::EndShape<'a> {
    match &n.shape {
        Shape::Poly { info, .. } => spline::EndShape::Poly(info, dims, 0),
        Shape::Record { root, .. } => spline::EndShape::Record(root, n.penwidth, 0),
        Shape::Epsf => spline::EndShape::Epsf(dims, 0),
    }
}
fn port_of(n: &NodeRt, port_attr: &str) -> shape::Port {
    let (portname, compass, _) = shape::chk_port(port_attr);
    let dims = n.dims();
    match &n.shape {
        Shape::Record { root, .. } => shape::record_port(root, portname, compass, 0).0,
        Shape::Poly { name, info, .. } => {
            let half = (n.lw, n.ht / 2.0);
            let node_box = ((-half.0, -half.1), (half.0, half.1));
            let is_box = *name == "box";
            let inside = |p: Pt| shape::poly_inside(info, &dims, None, p);
            shape::poly_port(
                node_box,
                portname,
                if is_box { None } else { Some(&inside) },
                0,
            )
            .0
        }
        Shape::Epsf => {
            let half = (n.lw, n.ht / 2.0);
            let node_box = ((-half.0, -half.1), (half.0, half.1));
            let inside = |p: Pt| shape::epsf_inside_rankdir(&dims, p, 0);
            shape::poly_port(node_box, portname, Some(&inside), 0).0
        }
    }
}
fn grow_bb(bb: &mut (Pt, Pt), pos: Pt, dimen: (f64, f64)) {
    let min = (pos.0 - dimen.0 / 2.0, pos.1 - dimen.1 / 2.0);
    let max = (pos.0 + dimen.0 / 2.0, pos.1 + dimen.1 / 2.0);
    bb.0.0 = bb.0.0.min(min.0);
    bb.0.1 = bb.0.1.min(min.1);
    bb.1.0 = bb.1.0.max(max.0);
    bb.1.1 = bb.1.1.max(max.1);
}
fn init_job_margin(graph: &Graph) -> Pt {
    graph
        .attr(&[], AttrCat::Graph, "margin")
        .and_then(shape::sscanf_margin)
        .map(|(x, y)| (x * POINTS_PER_INCH, y * POINTS_PER_INCH))
        .unwrap_or(SVG_DEFAULT_MARGIN)
}
pub(crate) fn init_job_pad(graph: &Graph, device_pad: f64) -> Pt {
    graph
        .attr(&[], AttrCat::Graph, "pad")
        .and_then(shape::sscanf_margin)
        .map(|(x, y)| (x * POINTS_PER_INCH, y * POINTS_PER_INCH))
        .unwrap_or((device_pad, device_pad))
}
pub fn announce_layer_support(graph: &Graph, has_layers: bool, langname: &str) {
    let layers = layers::Layers::parse(graph);
    let _ = layers::plan(&layers, has_layers, langname);
}
fn init_job_dpi(graph: &Graph, device_dpi: f64) -> f64 {
    let late_double = |name: &str, default: f64| -> f64 {
        match graph.attr(&[], AttrCat::Graph, name) {
            Some(v) if !v.is_empty() => match crate::common::strconv::c_strtod(v) {
                Some((rv, _)) => {
                    if rv < 0.0 {
                        0.0
                    } else {
                        rv
                    }
                }
                None => default,
            },
            _ => default,
        }
    };
    let dpi = late_double("dpi", late_double("resolution", 0.0));
    if dpi > 0.0 { dpi } else { device_dpi }
}
fn graph_centered(graph: &Graph) -> bool {
    graph
        .attr(&[], AttrCat::Graph, "center")
        .is_some_and(crate::common::map_bool)
}
fn warn_pagedir_ignored(graph: &Graph) {
    let pagedir = graph
        .attr(&[], AttrCat::Graph, "pagedir")
        .filter(|p| !p.is_empty())
        .unwrap_or("BL");
    let code = |b: u8| match b {
        b'T' => (0i32, -1i32),
        b'B' => (0, 1),
        b'L' => (1, 0),
        b'R' => (-1, 0),
        _ => (0, 0),
    };
    let bytes = pagedir.as_bytes();
    let (major_x, major_y) = code(bytes[0]);
    let (minor_x, minor_y) = code(*bytes.get(1).unwrap_or(&0));
    if (major_x + minor_x).abs() != 1 || (major_y + minor_y).abs() != 1 {
        crate::common::warn_stderr(&format!("pagedir={pagedir} ignored\n"));
    }
}
#[allow(
    dead_code,
    reason = "the zoom-1 entry; both wired pipelines use paginate_zoom"
)]
fn paginate(bb: &(Pt, Pt)) -> PageInfo {
    paginate_view(
        bb,
        1.0,
        0,
        (DEFAULT_PAD, DEFAULT_PAD),
        SVG_DEFAULT_MARGIN,
        false,
        DEFAULT_DPI,
        None,
        None,
    )
}
#[allow(
    dead_code,
    reason = "the no-rotation entry; the wired pipelines pass rotation"
)]
fn paginate_zoom(bb: &(Pt, Pt), zoom: f64) -> PageInfo {
    paginate_view(
        bb,
        zoom,
        0,
        (DEFAULT_PAD, DEFAULT_PAD),
        SVG_DEFAULT_MARGIN,
        false,
        DEFAULT_DPI,
        None,
        None,
    )
}
fn paginate_view(
    bb: &(Pt, Pt),
    zoom: f64,
    rotation: i32,
    pad: Pt,
    margin: Pt,
    centered: bool,
    dpi: f64,
    viewport: Option<crate::render::ViewportOverride>,
    size: Option<(f64, f64)>,
) -> PageInfo {
    let job_bb = (
        (bb.0.0 - pad.0, bb.0.1 - pad.1),
        (bb.1.0 + pad.0, bb.1.1 + pad.1),
    );
    let sz = (job_bb.1.0 - job_bb.0.0, job_bb.1.1 - job_bb.0.1);
    let sz = match size {
        Some(size) => (
            if sz.0 <= 0.001 { size.0 } else { sz.0 },
            if sz.1 <= 0.001 { size.1 } else { sz.1 },
        ),
        None => sz,
    };
    let (view, zoom, focus) = match viewport {
        Some((v, z, f)) => (v, z, f),
        None => (
            (sz.0 * zoom, sz.1 * zoom),
            zoom,
            ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0),
        ),
    };
    let image_size_page = if rotation != 0 { exch_xyf(view) } else { view };
    let page_size = (
        f64::max(f64::max(0.0, -2.0 * margin.0), image_size_page.0),
        f64::max(f64::max(0.0, -2.0 * margin.1), image_size_page.1),
    );
    let (width, height) = (
        d2u_round((page_size.0 + 2.0 * margin.0) * dpi / POINTS_PER_INCH),
        d2u_round((page_size.1 + 2.0 * margin.1) * dpi / POINTS_PER_INCH),
    );
    let centering = if centered {
        (
            if page_size.0 > image_size_page.0 {
                (page_size.0 - image_size_page.0) / 2.0
            } else {
                0.0
            },
            if page_size.1 > image_size_page.1 {
                (page_size.1 - image_size_page.1) / 2.0
            } else {
                0.0
            },
        )
    } else {
        (0.0, 0.0)
    };
    let (image_size, margin, centering) = if rotation != 0 {
        (
            exch_xyf(image_size_page),
            exch_xyf(margin),
            exch_xyf(centering),
        )
    } else {
        (image_size_page, margin, centering)
    };
    let canvas_box_ll = add_pt(margin, centering);
    let canvas_box_ur_page = add_pt(add_pt(margin, centering), image_size);
    let page_size_graph = div_pt(image_size, zoom);
    let mut page_bb = (
        (
            d2i_round(canvas_box_ll.0 * dpi / POINTS_PER_INCH) as i64,
            d2i_round(canvas_box_ll.1 * dpi / POINTS_PER_INCH) as i64,
        ),
        (
            d2i_round(canvas_box_ur_page.0 * dpi / POINTS_PER_INCH) as i64,
            d2i_round(canvas_box_ur_page.1 * dpi / POINTS_PER_INCH) as i64,
        ),
    );
    let canvas_box_ll = if rotation != 0 {
        std::mem::swap(&mut page_bb.0.0, &mut page_bb.0.1);
        std::mem::swap(&mut page_bb.1.0, &mut page_bb.1.1);
        exch_xyf(canvas_box_ll)
    } else {
        canvas_box_ll
    };
    let clip_ll = (
        focus.0 + page_size_graph.0 * (0.0 - 1.0 / 2.0),
        focus.1 + page_size_graph.1 * (0.0 - 1.0 / 2.0),
    );
    let clip = (clip_ll, add_pt(clip_ll, page_size_graph));
    let translation = if rotation != 0 {
        (
            -clip.1.0 - canvas_box_ll.0 / zoom,
            -clip.1.1 - canvas_box_ll.1 / zoom,
        )
    } else {
        (
            canvas_box_ll.0 / zoom - clip.0.0,
            -clip.1.1 - canvas_box_ll.1 / zoom,
        )
    };
    let scale = zoom * dpi / POINTS_PER_INCH;
    PageInfo {
        width,
        height,
        page_bb,
        page_box: (
            (-pad.0, -pad.1),
            (page_size_graph.0 - pad.0, page_size_graph.1 - pad.1),
        ),
        translation,
        canvas_ll: canvas_box_ll,
        clip,
        dpi,
        zoom,
        scale,
        rotation,
    }
}
fn d2i_round(v: f64) -> i32 {
    let r = v.round();
    if r > i32::MAX as f64 {
        i32::MAX
    } else if r < i32::MIN as f64 {
        i32::MIN
    } else if r.is_nan() {
        i32::MIN
    } else {
        r as i32
    }
}
fn d2u_round(v: f64) -> u32 {
    let r = v.round();
    if r > u32::MAX as f64 {
        u32::MAX
    } else if r < 0.0 || r.is_nan() {
        0
    } else {
        r as u32
    }
}
fn add_pt(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}
fn exch_xyf(p: Pt) -> Pt {
    (p.1, p.0)
}
fn div_pt(a: Pt, k: f64) -> Pt {
    (a.0 / k, a.1 / k)
}
#[derive(Clone, Copy, Default)]
struct PolyStyle {
    rounded: bool,
    diagonals: bool,
    underline: bool,
    shape: u8,
}
fn special_corners(st: PolyStyle) -> bool {
    st.rounded || st.diagonals || st.shape != 0
}
const RBCONST: f64 = 12.0;
const RBCURVE: f64 = 0.5;
fn interpolate_pointf(t: f64, p: Pt, q: Pt) -> Pt {
    (p.0 + t * (q.0 - p.0), p.1 + t * (q.1 - p.1))
}
fn mid_x(af: &[Pt]) -> f64 {
    (af[0].0 + af[1].0) / 2.0
}
fn mid_y(af: &[Pt]) -> f64 {
    (af[1].1 + af[2].1) / 2.0
}
#[allow(non_snake_case, reason = "C identifier spelled verbatim")]
fn Mcircle_hack(out: &mut Vec<Prim>, n: &NodeRt, style: Style) {
    let y = 0.7500;
    let x = 0.6614;
    let py = y * n.ht / 2.0;
    let px = n.rw * x;
    let mut a0 = (px + n.coord.0, py + n.coord.1);
    let mut a1 = (a0.0 - 2.0 * px, a0.1);
    out.push(Prim::Polyline {
        pts: vec![a0, a1],
        style: style.clone(),
    });
    a0.1 -= 2.0 * py;
    a1.1 = a0.1;
    out.push(Prim::Polyline {
        pts: vec![a0, a1],
        style,
    });
}
fn alloc_interpolation_points(af: &[Pt], st: PolyStyle, rounded: bool) -> Vec<Pt> {
    let sides = af.len();
    let mut b: Vec<Pt> = Vec::with_capacity(4 * sides + 4);
    let mut rbconst = RBCONST;
    for seg in 0..sides {
        let p0 = af[seg];
        let p1 = af[(seg + 1) % sides];
        rbconst = rbconst.min((p1.0 - p0.0).hypot(p1.1 - p0.1) / 3.0);
    }
    for seg in 0..sides {
        let p0 = af[seg];
        let p1 = af[(seg + 1) % sides];
        let d = (p1.0 - p0.0).hypot(p1.1 - p0.1);
        let mut t = rbconst / d;
        if st.shape == shape::SHAPE_BOX3D || st.shape == shape::SHAPE_COMPONENT {
            t /= 3.0;
        } else if st.shape == shape::SHAPE_DOGEAR {
            t /= 2.0;
        }
        if !rounded {
            b.push(p0);
        } else {
            b.push(interpolate_pointf(RBCURVE * t, p0, p1));
        }
        b.push(interpolate_pointf(t, p0, p1));
        b.push(interpolate_pointf(1.0 - t, p0, p1));
        if rounded {
            b.push(interpolate_pointf(1.0 - RBCURVE * t, p0, p1));
        }
    }
    b.push(b[0]);
    b.push(b[1]);
    b.push(b[2]);
    b
}
fn diagonals_draw(out: &mut Vec<Prim>, af: &[Pt], style: &Style, st: PolyStyle, filled: bool) {
    let b = alloc_interpolation_points(af, st, false);
    out.push(Prim::Polygon {
        pts: af.to_vec(),
        style: style.clone(),
        filled,
    });
    for seg in 0..af.len() {
        out.push(Prim::Polyline {
            pts: vec![b[3 * seg + 2], b[3 * seg + 4]],
            style: style.clone(),
        });
    }
}
fn rounded_draw(out: &mut Vec<Prim>, af: &[Pt], style: &Style, st: PolyStyle, filled: bool) {
    let b = alloc_interpolation_points(af, st, true);
    let sides = af.len();
    let mut pts: Vec<Pt> = Vec::with_capacity(6 * sides + 2);
    for seg in 0..sides {
        pts.push(b[4 * seg]);
        pts.push(b[4 * seg + 1]);
        pts.push(b[4 * seg + 1]);
        pts.push(b[4 * seg + 2]);
        pts.push(b[4 * seg + 2]);
        pts.push(b[4 * seg + 3]);
    }
    let (first, second) = (pts[0], pts[1]);
    pts.push(first);
    pts.push(second);
    out.push(Prim::Path {
        pts: pts[1..].to_vec(),
        style: style.clone(),
        filled,
    });
}
fn cylinder_draw(out: &mut Vec<Prim>, af: &[Pt], style: &Style, filled: bool) {
    let y0 = af[0].1;
    let y02 = y0 + y0;
    let mut vertices: Vec<Pt> = Vec::with_capacity(7);
    vertices.push(af[0]);
    for p in &af[1..6] {
        vertices.push((p.0, y02 - p.1));
    }
    vertices.push(af[6]);
    out.push(Prim::Path {
        pts: af.to_vec(),
        style: style.clone(),
        filled,
    });
    out.push(Prim::Path {
        pts: vertices,
        style: style.clone(),
        filled: false,
    });
}
fn mk_pts(b: ((f64, f64), (f64, f64)), border: u8) -> [Pt; 4] {
    let (mut ll, mut ur) = b;
    if border > 1 {
        let delta = f64::from(border) / 2.0;
        ll.0 += delta;
        ll.1 += delta;
        ur.0 -= delta;
        ur.1 -= delta;
    }
    [ll, (ur.0, ll.1), ur, (ll.0, ur.1)]
}
fn round_corners(out: &mut Vec<Prim>, af: &[Pt], style: &Style, st: PolyStyle, filled: bool) {
    if st.diagonals {
        diagonals_draw(out, af, style, st, filled);
        return;
    }
    if st.shape == 0 {
        if st.rounded {
            rounded_draw(out, af, style, st, filled);
        } else {
            unreachable!("round_corners on a plain polygon");
        }
        return;
    }
    if st.shape == shape::SHAPE_CYLINDER {
        cylinder_draw(out, af, style, filled);
        return;
    }
    let Ok(af): Result<[Pt; 4], _> = <[Pt; 4]>::try_from(af) else {
        unreachable!("special shape polygon requires four corners")
    };
    let sides = 4usize;
    let bvec = alloc_interpolation_points(&af, st, false);
    let b: [Pt; 15] = match bvec.try_into() {
        Ok(b) => b,
        Err(_) => unreachable!("special shape interpolation has 15 points"),
    };
    let (mx, my) = (mid_x(&af), mid_y(&af));
    let mut c: Vec<Pt>;
    match st.shape {
        shape::SHAPE_DOGEAR => {
            let mut d = [(0.0, 0.0); 5];
            for (seg, slot) in d.iter_mut().enumerate().take(sides).skip(1) {
                *slot = af[seg];
            }
            d[0] = b[3 * (sides - 1) + 4];
            d[sides] = b[3 * (sides - 1) + 2];
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            let sseg = sides - 1;
            let c0 = b[3 * sseg + 2];
            let c1 = b[3 * sseg + 4];
            let c2 = (
                c1.0 + (c0.0 - b[3 * sseg + 3].0),
                c1.1 + (c0.1 - b[3 * sseg + 3].1),
            );
            out.push(Prim::Polyline {
                pts: vec![c1, c2],
                style: style.clone(),
            });
            out.push(Prim::Polyline {
                pts: vec![c0, c2],
                style: style.clone(),
            });
        }
        shape::SHAPE_TAB => {
            let mut d = [(0.0, 0.0); 6];
            d[0] = af[0];
            d[1] = b[2];
            d[2] = (
                b[2].0 + (b[3].0 - b[4].0) / 3.0,
                b[2].1 + (b[3].1 - b[4].1) / 3.0,
            );
            d[3] = (
                b[3].0 + (b[3].0 - b[4].0) / 3.0,
                b[3].1 + (b[3].1 - b[4].1) / 3.0,
            );
            d[4..sides + 2].copy_from_slice(&af[2..sides]);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![b[3], b[2]],
                style: style.clone(),
            });
        }
        shape::SHAPE_FOLDER => {
            let mut d = [(0.0, 0.0); 7];
            d[0] = af[0];
            d[1] = (
                af[0].0 - (af[0].0 - b[1].0) / 4.0,
                af[0].1 + (b[3].1 - b[4].1) / 3.0,
            );
            d[2] = (af[0].0 - 2.0 * (af[0].0 - b[1].0), d[1].1);
            d[3] = (af[0].0 - 2.25 * (af[0].0 - b[1].0), b[3].1);
            d[4] = b[3];
            d[4..sides + 3].copy_from_slice(&af[1..sides]);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_BOX3D => {
            debug_assert_eq!(sides, 4);
            let mut d = [(0.0, 0.0); 6];
            d[0] = af[0];
            d[1] = b[2];
            d[2] = b[4];
            d[3] = af[2];
            d[4] = b[8];
            d[5] = b[10];
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            c = vec![
                (b[1].0 + (b[11].0 - b[0].0), b[1].1 + (b[11].1 - b[0].1)),
                b[4],
            ];
            out.push(Prim::Polyline {
                pts: c.clone(),
                style: style.clone(),
            });
            c[1] = b[8];
            out.push(Prim::Polyline {
                pts: c.clone(),
                style: style.clone(),
            });
            c[1] = b[0];
            out.push(Prim::Polyline {
                pts: c,
                style: style.clone(),
            });
        }
        shape::SHAPE_COMPONENT => {
            debug_assert_eq!(sides, 4);
            let mut d = [(0.0, 0.0); 12];
            d[0] = af[0];
            d[1] = af[1];
            d[2] = (b[3].0 + (b[4].0 - b[3].0), b[3].1 + (b[4].1 - b[3].1));
            d[3] = (d[2].0 + (b[3].0 - b[2].0), d[2].1 + (b[3].1 - b[2].1));
            d[4] = (d[3].0 + (b[4].0 - b[3].0), d[3].1 + (b[4].1 - b[3].1));
            d[5] = (d[4].0 + (d[2].0 - d[3].0), d[4].1 + (d[2].1 - d[3].1));
            d[9] = (b[6].0 + (b[5].0 - b[6].0), b[6].1 + (b[5].1 - b[6].1));
            d[8] = (d[9].0 + (b[6].0 - b[7].0), d[9].1 + (b[6].1 - b[7].1));
            d[7] = (d[8].0 + (b[5].0 - b[6].0), d[8].1 + (b[5].1 - b[6].1));
            d[6] = (d[7].0 + (d[9].0 - d[8].0), d[7].1 + (d[9].1 - d[8].1));
            d[10] = af[2];
            d[11] = af[3];
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            c = vec![
                d[2],
                (d[2].0 - (d[3].0 - d[2].0), d[2].1 - (d[3].1 - d[2].1)),
                (0.0, 0.0),
                d[5],
            ];
            c[2] = (c[1].0 + (d[4].0 - d[3].0), c[1].1 + (d[4].1 - d[3].1));
            out.push(Prim::Polyline {
                pts: c.clone(),
                style: style.clone(),
            });
            c = vec![
                d[6],
                (d[6].0 - (d[7].0 - d[6].0), d[6].1 - (d[7].1 - d[6].1)),
                (0.0, 0.0),
                d[9],
            ];
            c[2] = (c[1].0 + (d[8].0 - d[7].0), c[1].1 + (d[8].1 - d[7].1));
            out.push(Prim::Polyline {
                pts: c,
                style: style.clone(),
            });
        }
        shape::SHAPE_PROMOTER => {
            let mut d = [(0.0, 0.0); 9];
            d[0] = (
                mx + (af[0].0 - af[1].0) / 8.0,
                my + (b[3].1 - b[4].1) * 3.0 / 2.0,
            );
            d[1] = (mx - (af[0].0 - af[1].0) / 4.0, d[0].1);
            d[2] = (d[1].0, my);
            d[3] = (d[2].0 + (b[2].0 - b[3].0) / 2.0, my);
            d[4] = (d[3].0, my + (b[3].1 - b[4].1));
            d[5] = (d[0].0, d[4].1);
            d[6] = (d[0].0, d[4].1 - (b[3].1 - b[4].1) / 4.0);
            d[7] = (d[6].0 + (b[2].0 - b[3].0), d[6].1 + (b[3].1 - b[4].1) / 2.0);
            d[8] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 4.0);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, my),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_CDS => {
            let mut d = [(0.0, 0.0); 5];
            d[0] = (b[1].0, b[1].1 - (b[3].1 - b[4].1) / 2.0);
            d[1] = (b[3].0, b[3].1 - (b[3].1 - b[4].1) / 2.0);
            d[2] = (af[2].0, af[2].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (b[1].0, af[2].1 + (b[3].1 - b[4].1) / 2.0);
            d[4] = (af[0].0, af[0].1 - (af[0].1 - af[3].1) / 2.0);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_TERMINATOR => {
            let mut d = [(0.0, 0.0); 8];
            d[0] = (mx + (b[2].0 - b[3].0) / 4.0, my);
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 2.0);
            d[2] = (d[1].0 + (b[2].0 - b[3].0) / 2.0, d[1].1);
            d[3] = (d[2].0, d[2].1 + (b[3].1 - b[4].1) / 2.0);
            d[4] = (mx - (b[2].0 - b[3].0) * 3.0 / 4.0, d[3].1);
            d[5] = (d[4].0, d[2].1);
            d[6] = (mx - (b[2].0 - b[3].0) / 4.0, d[1].1);
            d[7] = (d[6].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, my),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_UTR => {
            let mut d = [(0.0, 0.0); 6];
            d[0] = (mx + (b[2].0 - b[3].0) * 3.0 / 4.0, my);
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 4.0);
            d[2] = (
                mx + (b[2].0 - b[3].0) / 4.0,
                d[1].1 + (b[3].1 - b[4].1) / 2.0,
            );
            d[3] = (mx - (b[2].0 - b[3].0) / 4.0, d[2].1);
            d[4] = (mx - (b[2].0 - b[3].0) * 3.0 / 4.0, d[1].1);
            d[5] = (d[4].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, my),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_PRIMERSITE => {
            let mut d = [(0.0, 0.0); 5];
            d[0] = (mx + (b[2].0 - b[3].0), my + (b[3].1 - b[4].1) / 4.0);
            d[1] = (d[0].0 - (b[2].0 - b[3].0), d[0].1 + (b[3].1 - b[4].1));
            d[2] = (d[1].0, d[0].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (mx - (af[0].0 - af[1].0) / 4.0, d[2].1);
            d[4] = (d[3].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, my),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_RESTRICTIONSITE => {
            let mut d = [(0.0, 0.0); 8];
            d[0] = (
                mx + (af[0].0 - af[1].0) / 8.0 + (b[2].0 - b[3].0) / 2.0,
                my + (b[3].1 - b[4].1) / 4.0,
            );
            d[1] = (mx - (af[0].0 - af[1].0) / 8.0, d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[2].0 - (b[2].0 - b[3].0) / 2.0, d[2].1);
            d[4] = (d[3].0, my - (b[3].1 - b[4].1) / 4.0);
            d[5] = (d[0].0 - (b[2].0 - b[3].0) / 2.0, d[4].1);
            d[6] = (d[5].0, d[5].1 - (b[3].1 - b[4].1) / 2.0);
            d[7] = (d[0].0, d[6].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![(af[1].0, my), (d[4].0, af[2].1 + (af[0].1 - af[3].1) / 2.0)],
                style: style.clone(),
            });
            out.push(Prim::Polyline {
                pts: vec![(d[7].0, my), (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0)],
                style: style.clone(),
            });
        }
        shape::SHAPE_FIVEPOVERHANG => {
            let mut d = [(0.0, 0.0); 4];
            d[0] = (af[1].0, my + (b[3].1 - b[4].1) / 8.0);
            d[1] = (d[0].0 + 2.0 * (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            let mut d = [(0.0, 0.0); 4];
            d[0] = (
                af[1].0 + (b[2].0 - b[3].0),
                my - (b[3].1 - b[4].1) * 5.0 / 8.0,
            );
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            let d1x = d[1].0;
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![(d1x, my), (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0)],
                style: style.clone(),
            });
        }
        shape::SHAPE_THREEPOVERHANG => {
            let mut d = [(0.0, 0.0); 4];
            d[0] = (af[0].0, my + (b[3].1 - b[4].1) / 8.0);
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 2.0);
            d[2] = (d[1].0 - 2.0 * (b[3].1 - b[4].1), d[1].1);
            d[3] = (d[2].0, d[0].1);
            let d3x = d[3].0;
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            let mut d = [(0.0, 0.0); 4];
            d[0] = (
                af[0].0 - (b[2].0 - b[3].0),
                my - (b[3].1 - b[4].1) * 5.0 / 8.0,
            );
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 2.0);
            d[2] = (d[1].0 - (b[3].1 - b[4].1), d[1].1);
            d[3] = (d[2].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![(af[1].0, my), (d3x, af[2].1 + (af[0].1 - af[3].1) / 2.0)],
                style: style.clone(),
            });
        }
        shape::SHAPE_NOVERHANG => {
            let mut d = [(0.0, 0.0); 4];
            d[0] = (
                mx - (b[2].0 - b[3].0) * 9.0 / 8.0,
                my + (b[3].1 - b[4].1) / 8.0,
            );
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            let mut d = [(0.0, 0.0); 4];
            d[0] = (
                mx - (b[2].0 - b[3].0) * 9.0 / 8.0,
                my - (b[3].1 - b[4].1) * 5.0 / 8.0,
            );
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            let mut d = [(0.0, 0.0); 4];
            d[0] = (
                mx + (b[2].0 - b[3].0) / 8.0,
                my - (b[3].1 - b[4].1) * 5.0 / 8.0,
            );
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            let mut d = [(0.0, 0.0); 4];
            d[0] = (mx + (b[2].0 - b[3].0) / 8.0, my + (b[3].1 - b[4].1) / 8.0);
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            let d1x = d[1].0;
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![(d1x, my), (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0)],
                style: style.clone(),
            });
            out.push(Prim::Polyline {
                pts: vec![
                    (mx - (b[2].0 - b[3].0) * 9.0 / 8.0, my),
                    (af[1].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_ASSEMBLY => {
            let mut d = [(0.0, 0.0); 4];
            d[0] = (mx - (b[2].0 - b[3].0), my + (b[3].1 - b[4].1) / 8.0);
            d[1] = (d[0].0 + 2.0 * (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            let mut d = [(0.0, 0.0); 4];
            d[0] = (mx - (b[2].0 - b[3].0), my - (b[3].1 - b[4].1) * 5.0 / 8.0);
            d[1] = (d[0].0 + 2.0 * (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            let d1x = d[1].0;
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            out.push(Prim::Polyline {
                pts: vec![(d1x, my), (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0)],
                style: style.clone(),
            });
            out.push(Prim::Polyline {
                pts: vec![(af[1].0, my), (d[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0)],
                style: style.clone(),
            });
        }
        shape::SHAPE_SIGNATURE => {
            let mut d = [(0.0, 0.0); 4];
            d[0] = (af[0].0, b[1].1 - (b[3].1 - b[4].1) / 2.0);
            d[1] = (b[3].0, b[3].1 - (b[3].1 - b[4].1) / 2.0);
            d[2] = (af[2].0, af[2].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (af[0].0, af[2].1 + (b[3].1 - b[4].1) / 2.0);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            let c0 = (
                af[1].0 + (b[2].0 - b[3].0) / 4.0,
                my + (b[3].1 - b[4].1) / 8.0,
            );
            out.push(Prim::Polyline {
                pts: vec![
                    c0,
                    (
                        c0.0 + (b[2].0 - b[3].0) / 4.0,
                        c0.1 - (b[3].1 - b[4].1) / 4.0,
                    ),
                ],
                style: style.clone(),
            });
            let c0 = (
                af[1].0 + (b[2].0 - b[3].0) / 4.0,
                my - (b[3].1 - b[4].1) / 8.0,
            );
            out.push(Prim::Polyline {
                pts: vec![
                    c0,
                    (
                        c0.0 + (b[2].0 - b[3].0) / 4.0,
                        c0.1 + (b[3].1 - b[4].1) / 4.0,
                    ),
                ],
                style: style.clone(),
            });
            out.push(Prim::Polyline {
                pts: vec![
                    (
                        af[1].0 + (b[2].0 - b[3].0) / 4.0,
                        af[2].1 + (b[3].1 - b[4].1) * 3.0 / 4.0,
                    ),
                    (
                        af[0].0 - (b[2].0 - b[3].0) / 4.0,
                        af[2].1 + (b[3].1 - b[4].1) * 3.0 / 4.0,
                    ),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_INSULATOR => {
            let mut d = [(0.0, 0.0); 4];
            d[0] = (mx + (b[2].0 - b[3].0) / 2.0, my + (b[2].0 - b[3].0) / 2.0);
            d[1] = (d[0].0, my - (b[2].0 - b[3].0) / 2.0);
            d[2] = (mx - (b[2].0 - b[3].0) / 2.0, d[1].1);
            d[3] = (d[2].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            let c = vec![
                (
                    mx + (b[2].0 - b[3].0) * 3.0 / 4.0,
                    my + (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
                (
                    mx + (b[2].0 - b[3].0) * 3.0 / 4.0,
                    my - (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
                (
                    mx - (b[2].0 - b[3].0) * 3.0 / 4.0,
                    my - (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
                (
                    mx - (b[2].0 - b[3].0) * 3.0 / 4.0,
                    my + (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
                (
                    mx + (b[2].0 - b[3].0) * 3.0 / 4.0,
                    my + (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
            ];
            out.push(Prim::Polyline {
                pts: c,
                style: style.clone(),
            });
            out.push(Prim::Polyline {
                pts: vec![
                    (mx + (b[2].0 - b[3].0) * 3.0 / 4.0, my),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, my),
                    (
                        mx - (b[2].0 - b[3].0) * 3.0 / 4.0,
                        af[2].1 + (af[0].1 - af[3].1) / 2.0,
                    ),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_RIBOSITE | shape::SHAPE_PROTEASESITE => {
            let mut d = [(0.0, 0.0); 16];
            d[0] = (mx + (b[2].0 - b[3].0) / 4.0, my + (b[3].1 - b[4].1) / 2.0);
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 8.0);
            d[2] = (
                d[0].0 - (b[2].0 - b[3].0) / 8.0,
                d[1].1 + (b[3].1 - b[4].1) / 8.0,
            );
            d[3] = (d[0].0, d[2].1 + (b[3].1 - b[4].1) / 8.0);
            d[4] = (d[0].0, d[3].1 + (b[3].1 - b[4].1) / 8.0);
            d[5] = (d[2].0, d[4].1);
            d[6] = (mx, d[3].1);
            d[7] = (d[6].0 - (b[2].0 - b[3].0) / 8.0, d[5].1);
            d[8] = (d[7].0 - (b[2].0 - b[3].0) / 8.0, d[7].1);
            d[9] = (d[8].0, d[3].1);
            d[10] = (d[8].0 + (b[2].0 - b[3].0) / 8.0, d[2].1);
            d[11] = (d[8].0, d[1].1);
            d[12] = (d[8].0, d[0].1);
            d[13] = (d[10].0, d[12].1);
            d[14] = (d[6].0, d[1].1);
            d[15] = (d[2].0, d[0].1);
            let d14 = d[14];
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            if st.shape == shape::SHAPE_RIBOSITE {
                out.push(Prim::Polyline {
                    pts: vec![(d[14].0, my), (d[14].0, my + (b[3].1 - b[4].1) / 8.0)],
                    style: style.clone(),
                });
                out.push(Prim::Polyline {
                    pts: vec![
                        (d14.0, my + (b[3].1 - b[4].1) / 4.0),
                        (
                            d14.0,
                            my + (b[3].1 - b[4].1) / 4.0 + (b[3].1 - b[4].1) / 8.0,
                        ),
                    ],
                    style: style.clone(),
                });
            } else {
                out.push(Prim::Polyline {
                    pts: vec![d[14], (d[14].0, my)],
                    style: style.clone(),
                });
            }
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, my),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_RNASTAB | shape::SHAPE_PROTEINSTAB => {
            let mut d = [(0.0, 0.0); 8];
            d[0] = (mx + (b[2].0 - b[3].0) / 8.0, my + (b[3].1 - b[4].1) / 2.0);
            d[1] = (
                d[0].0 + (b[2].0 - b[3].0) / 8.0,
                d[0].1 + (b[3].1 - b[4].1) / 8.0,
            );
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 4.0);
            d[3] = (d[0].0, d[2].1 + (b[3].1 - b[4].1) / 8.0);
            d[4] = (d[3].0 - (b[2].0 - b[3].0) / 4.0, d[3].1);
            d[5] = (d[4].0 - (b[2].0 - b[3].0) / 8.0, d[2].1);
            d[6] = (d[5].0, d[1].1);
            d[7] = (d[4].0, d[0].1);
            let d0y = d[0].1;
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
            if st.shape == shape::SHAPE_RNASTAB {
                out.push(Prim::Polyline {
                    pts: vec![(mx, my), (mx, my + (b[3].1 - b[4].1) / 8.0)],
                    style: style.clone(),
                });
                out.push(Prim::Polyline {
                    pts: vec![
                        (mx, my + (b[3].1 - b[4].1) / 4.0),
                        (mx, my + (b[3].1 - b[4].1) / 4.0 + (b[3].1 - b[4].1) / 8.0),
                    ],
                    style: style.clone(),
                });
            } else {
                out.push(Prim::Polyline {
                    pts: vec![(mx, d0y), (mx, my)],
                    style: style.clone(),
                });
            }
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, my),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_RPROMOTER => {
            let mut d = [(0.0, 0.0); 9];
            d[0] = (
                b[1].0 - (b[2].0 - b[3].0) / 2.0,
                b[1].1 - (b[3].1 - b[4].1) / 2.0,
            );
            d[1] = (b[3].0, b[3].1 - (b[3].1 - b[4].1) / 2.0);
            d[2] = af[2];
            d[3] = (b[2].0 + (b[2].0 - b[3].0) / 2.0, af[2].1);
            d[4] = (
                b[2].0 + (b[2].0 - b[3].0) / 2.0,
                af[2].1 + (b[3].1 - b[4].1) / 2.0,
            );
            d[5] = (
                b[1].0 - (b[2].0 - b[3].0) / 2.0,
                af[2].1 + (b[3].1 - b[4].1) / 2.0,
            );
            d[6] = (b[1].0 - (b[2].0 - b[3].0) / 2.0, af[3].1);
            d[7] = (af[0].0, af[0].1 - (af[0].1 - af[3].1) / 2.0);
            d[8] = (b[1].0 - (b[2].0 - b[3].0) / 2.0, af[0].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_RARROW => {
            let mut d = [(0.0, 0.0); 7];
            d[0] = (
                b[1].0 - (b[2].0 - b[3].0) / 2.0,
                b[1].1 - (b[3].1 - b[4].1) / 2.0,
            );
            d[1] = (b[3].0, b[3].1 - (b[3].1 - b[4].1) / 2.0);
            d[2] = (af[2].0, af[2].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (
                b[1].0 - (b[2].0 - b[3].0) / 2.0,
                af[2].1 + (b[3].1 - b[4].1) / 2.0,
            );
            d[4] = (b[1].0 - (b[2].0 - b[3].0) / 2.0, af[3].1);
            d[5] = (af[0].0, af[0].1 - (af[0].1 - af[3].1) / 2.0);
            d[6] = (b[1].0 - (b[2].0 - b[3].0) / 2.0, af[0].1);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_LARROW => {
            let mut d = [(0.0, 0.0); 7];
            d[0] = (af[0].0, af[0].1 - (b[3].1 - b[4].1) / 2.0);
            d[1] = (
                b[2].0 + (b[2].0 - b[3].0) / 2.0,
                af[0].1 - (b[3].1 - b[4].1) / 2.0,
            );
            d[2] = (b[2].0 + (b[2].0 - b[3].0) / 2.0, b[2].1);
            d[3] = (af[1].0, af[1].1 - (af[1].1 - af[2].1) / 2.0);
            d[4] = (b[2].0 + (b[2].0 - b[3].0) / 2.0, af[2].1);
            d[5] = (
                b[2].0 + (b[2].0 - b[3].0) / 2.0,
                af[2].1 + (b[3].1 - b[4].1) / 2.0,
            );
            d[6] = (af[0].0, af[3].1 + (b[3].1 - b[4].1) / 2.0);
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_LPROMOTER => {
            let mut d = [(0.0, 0.0); 9];
            d[0] = (af[0].0, af[0].1 - (b[3].1 - b[4].1) / 2.0);
            d[1] = (
                b[2].0 + (b[2].0 - b[3].0) / 2.0,
                af[0].1 - (b[3].1 - b[4].1) / 2.0,
            );
            d[2] = (b[2].0 + (b[2].0 - b[3].0) / 2.0, b[2].1);
            d[3] = (af[1].0, af[1].1 - (af[1].1 - af[2].1) / 2.0);
            d[4] = (b[2].0 + (b[2].0 - b[3].0) / 2.0, af[2].1);
            d[5] = (
                b[2].0 + (b[2].0 - b[3].0) / 2.0,
                af[2].1 + (b[3].1 - b[4].1) / 2.0,
            );
            d[6] = (
                b[1].0 - (b[2].0 - b[3].0) / 2.0,
                af[3].1 + (b[3].1 - b[4].1) / 2.0,
            );
            d[7] = (b[1].0 - (b[2].0 - b[3].0) / 2.0, af[3].1);
            d[8] = af[3];
            out.push(Prim::Polygon {
                pts: d.to_vec(),
                style: style.clone(),
                filled,
            });
        }
        _ => unreachable!("round_corners on a plain polygon"),
    }
}
fn map_rect_area(ll: Pt, ur: Pt) -> MapArea {
    MapArea {
        poly: vec![MapGeom {
            shape: MapShape::Rectangle,
            points: vec![ll, ur],
        }],
        rect: Some((ll, ur)),
        last: false,
    }
}
fn map_is_rect(p: &shape::PolyInfo) -> bool {
    p.sides == 4 && (p.orientation % 90.0).abs() < 0.5 && p.distortion == 0.0 && p.skew == 0.0
}
fn map_atoi(s: &str) -> i64 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] as char).is_ascii_whitespace() {
        i += 1;
    }
    let mut sign = 1i64;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        if b[i] == b'-' {
            sign = -1;
        }
        i += 1;
    }
    let mut v = 0i64;
    while i < b.len() && b[i].is_ascii_digit() {
        v = v.saturating_mul(10).saturating_add(i64::from(b[i] - b'0'));
        i += 1;
    }
    sign * v
}
fn map_ellipse(a: f64, b: f64, np: usize) -> Vec<Pt> {
    let deltheta = 2.0 * std::f64::consts::PI / np as f64;
    let mut theta: f64 = 0.0;
    let mut ps = Vec::with_capacity(np);
    for _ in 0..np {
        ps.push((a * theta.cos(), b * theta.sin()));
        theta += deltheta;
    }
    ps
}
fn node_map_area(graph: &Graph, id: NodeId, n: &NodeRt) -> MapArea {
    let coord = n.coord;
    let rect = (
        (coord.0 - n.lw, coord.1 - n.ht / 2.0),
        (coord.0 + n.rw, coord.1 + n.ht / 2.0),
    );
    let mut poly = MapGeom {
        shape: MapShape::Rectangle,
        points: vec![rect.0, rect.1],
    };
    let filled = n.style.filled;
    if let Some(p) = n.shape.poly() {
        let is_rect = map_is_rect(p) && (p.peripheries > 0 || filled);
        if !is_rect {
            let sides = if p.sides < 3 { 1 } else { p.sides };
            let peripheries = if p.peripheries < 2 { 1 } else { p.peripheries };
            let vertices = &p.vertices;
            let nump_attr = graph
                .node_attr(id, "samplepoints")
                .map(map_atoi)
                .unwrap_or(0);
            let mut nump = if !(4..=60).contains(&nump_attr) {
                20
            } else {
                nump_attr as usize
            };
            if p.peripheries == 0 && !filled {
                poly = MapGeom {
                    shape: MapShape::Rectangle,
                    points: vec![
                        (coord.0 - n.lw, coord.1 - n.ht / 2.0),
                        (coord.0 + n.lw, coord.1 + n.ht / 2.0),
                    ],
                };
            } else if p.sides < 3 && p.skew == 0.0 && p.distortion == 0.0 {
                let corner = vertices[2 * peripheries - 1];
                if p.regular {
                    poly = MapGeom {
                        shape: MapShape::Circle,
                        points: vec![coord, (coord.0 + corner.0, coord.1 + corner.1)],
                    };
                } else {
                    let pts = map_ellipse(corner.0, corner.1, nump)
                        .into_iter()
                        .map_collect(|q| (q.0 + coord.0, q.1 + coord.1));
                    poly = MapGeom {
                        shape: MapShape::Polygon,
                        points: pts,
                    };
                }
            } else {
                let offset = (peripheries - 1) * p.sides;
                let mut pts = Vec::new();
                if p.sides >= nump {
                    let delta = p.sides / nump;
                    let mut i = 0;
                    for _ in 0..nump {
                        let v = vertices[i + offset];
                        pts.push((coord.0 + v.0, coord.1 + v.1));
                        i += delta;
                    }
                } else {
                    nump = sides;
                    for i in 0..nump {
                        let v = vertices[i + offset];
                        pts.push((coord.0 + v.0, coord.1 + v.1));
                    }
                }
                poly = MapGeom {
                    shape: MapShape::Polygon,
                    points: pts,
                };
            }
        }
    }
    MapArea {
        poly: vec![poly],
        rect: Some(rect),
        last: true,
    }
}
fn map_seg_pts(prv: Option<Pt>, cur: Pt, nxt: Option<Pt>, w2: f64) -> (Pt, Pt) {
    let (pp, np) = match (prv, nxt) {
        (Some(prv), Some(nxt)) => (prv, nxt),
        (Some(prv), None) => (prv, (2.0 * (cur.0 - prv.0), 2.0 * (cur.1 - prv.1))),
        (None, Some(nxt)) => ((2.0 * (cur.0 - nxt.0), 2.0 * (cur.1 - nxt.1)), nxt),
        (None, None) => (cur, cur),
    };
    let theta = (np.1 - cur.1).atan2(np.0 - cur.0);
    let phi = (pp.1 - cur.1).atan2(pp.0 - cur.0);
    let mut ang = theta - phi;
    if ang > 0.0 {
        ang -= 2.0 * std::f64::consts::PI;
    }
    let bis = phi + ang / 2.0;
    let del = (w2 * bis.cos(), w2 * bis.sin());
    (
        (cur.0 + del.0, cur.1 + del.1),
        (cur.0 - del.0, cur.1 - del.1),
    )
}
fn map_approx_bezier(cp: &[Pt; 4], segs: &mut Vec<Pt>) {
    if shape::bezier::check_control_points(cp) {
        if segs.is_empty() {
            segs.push(cp[0]);
        }
        segs.push(cp[3]);
    } else {
        let (left, right) = shape::bezier::bezier(cp, 0.5);
        map_approx_bezier(&left, segs);
        map_approx_bezier(&right, segs);
    }
}
fn map_bspline_polys(spl: &[spline::Bezier], w2: f64) -> Vec<MapGeom> {
    let mut out = Vec::new();
    for bp in spl {
        let nc = bp.list.len().saturating_sub(1) / 3;
        let mut segs: Vec<Pt> = Vec::new();
        for j in 0..nc {
            let mut cp = [(0.0, 0.0); 4];
            cp.copy_from_slice(&bp.list[3 * j..3 * j + 4]);
            map_approx_bezier(&cp, &mut segs);
        }
        let mut pt1: Vec<Pt> = Vec::new();
        let mut pt2: Vec<Pt> = Vec::new();
        let mut cnt = 0usize;
        for i in 0..segs.len() {
            let prv = if i == 0 { None } else { Some(segs[i - 1]) };
            let nxt = segs.get(i + 1).copied();
            let (a, b) = map_seg_pts(prv, segs[i], nxt, w2);
            if cnt < pt1.len() {
                pt1[cnt] = a;
                pt2[cnt] = b;
            } else {
                pt1.push(a);
                pt2.push(b);
            }
            cnt += 1;
            if i + 1 == segs.len() || cnt == 50 {
                let mut pts: Vec<Pt> = Vec::with_capacity(2 * cnt);
                pts.extend_from_slice(&pt1[..cnt]);
                pts.extend(pt2[..cnt].iter().rev().copied());
                out.push(MapGeom {
                    shape: MapShape::Polygon,
                    points: pts,
                });
                if i + 1 < segs.len() {
                    pt1[0] = pt1[cnt - 1];
                    pt2[0] = pt2[cnt - 1];
                }
                cnt = 1;
            }
        }
    }
    out
}
fn edge_map_area(e: &EdgeRt) -> MapArea {
    let w2 = (e.penwidth / 2.0).max(2.0);
    MapArea {
        poly: map_bspline_polys(&e.spl, w2),
        rect: None,
        last: false,
    }
}
fn node_scale(n: &NodeRt) -> (f64, f64) {
    let xsize = (n.lw + n.rw) / (n.width * shape::POINTS_PER_INCH);
    let ysize = n.ht / (n.height * shape::POINTS_PER_INCH);
    (xsize, ysize)
}
fn emit_node_prims(
    n: &NodeRt,
    name: &str,
    ctx: &HtmlAnchorCtx<'_>,
    target: ImageTarget,
) -> Vec<Prim> {
    let (is_box, is_ellipse) = match n.shape.poly() {
        Some(info) => (
            info.sides == 4
                && (info.orientation % 90.0).abs() < 0.5
                && info.distortion == 0.0
                && info.skew == 0.0,
            info.sides <= 2,
        ),
        None => (false, false),
    };
    let mut out: Vec<Prim> = vec![Prim::NodeShape {
        is_box,
        is_ellipse,
        styled: !matches!(n.shape, Shape::Epsf) && n.shape.name() != "point",
    }];
    let mut label = n.label.clone();
    label.pos = n
        .label_anchor
        .and_then(|a| a.fixed)
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .or(n.tala_label_center)
        .unwrap_or(n.coord);
    let (xsize, ysize) = node_scale(n);
    let is_point = n.shape.name() == "point";
    let (penwidth, pen) = if is_point {
        (
            if n.penwidth_set {
                n.penwidth
            } else {
                PENWIDTH_NORMAL
            },
            if n.style.invisible {
                Pen::None
            } else {
                Pen::Solid
            },
        )
    } else {
        (
            n.style.drawn_penwidth(n.penwidth, n.penwidth_set),
            n.style.pen(),
        )
    };
    let mut stroke = n.colors.stroke.clone();
    let mut filled = is_point || n.style.filled || n.style.striped || n.style.wedged;
    let fill = if is_point {
        n.colors.fill.clone()
    } else if filled {
        n.colors.fill.clone()
    } else {
        Paint::Str(DEFAULT_FILL.into())
    };
    let mut peripheries = match &n.shape {
        Shape::Poly { info, .. } => info.peripheries,
        Shape::Record { .. } => 1,
        Shape::Epsf => 1,
    };
    if peripheries == 0 && filled {
        peripheries = 1;
        stroke = if is_point {
            fill.clone()
        } else {
            Paint::Str("transparent".into())
        };
    }
    let poly_style = match &n.shape {
        Shape::Poly { template, .. } => PolyStyle {
            rounded: n.style.rounded || template.option.rounded,
            diagonals: n.style.diagonals || template.option.diagonals,
            underline: template.option.underline,
            shape: template.option.shape,
        },
        Shape::Record { .. } => PolyStyle {
            rounded: n.style.rounded,
            ..PolyStyle::default()
        },
        Shape::Epsf => PolyStyle::default(),
    };
    let gradient = if filled { n.gradient.clone() } else { None };
    let shape_style = || Style {
        gradient: gradient.clone(),
        ..Style::shape(fill.clone(), stroke.clone(), penwidth, pen)
    };
    match &n.shape {
        Shape::Poly { info, .. } => {
            let sides = info.sides;
            for j in 0..peripheries {
                let pts: Vec<Pt> = (0..sides).map_collect(|i| {
                    let v = info
                        .vertices
                        .get(i + j * sides)
                        .copied()
                        .unwrap_or((0.0, 0.0));
                    (v.0 * xsize + n.coord.0, v.1 * ysize + n.coord.1)
                });
                if sides <= 2 {
                    let p0 = ((pts[0].0 + pts[1].0) / 2.0, (pts[0].1 + pts[1].1) / 2.0);
                    let p1 = pts[1];
                    if n.style.wedged && !is_point && j == 0 && n.fill_name().contains(':') {
                        let rv = wedged_ellipse(
                            &mut out,
                            [pts[0], pts[1]],
                            n.fill_name(),
                            &n.scheme,
                            &shape_style(),
                            Some(ctx.render),
                        );
                        if rv > 1 {
                            crate::common::prev_stderr(&format!("in node {name}\n"));
                            ctx.render.note_max_error(rv == 2);
                        }
                        filled = false;
                    }
                    out.push(Prim::Ellipse {
                        p0,
                        p1,
                        style: shape_style(),
                        filled,
                    });
                    if poly_style.diagonals {
                        Mcircle_hack(&mut out, n, shape_style());
                    }
                } else if n.style.striped {
                    if j == 0 {
                        let af = [pts[0], pts[1], pts[2], pts[3]];
                        let (segs, rv) = striped_segs(n.fill_name(), &n.scheme, Some(ctx.render));
                        striped_box(&mut out, af, &segs, &shape_style(), true);
                        if rv > 1 {
                            crate::common::prev_stderr(&format!("in node {name}\n"));
                            ctx.render.note_max_error(rv == 2);
                        }
                    }
                    out.push(Prim::Polygon {
                        pts,
                        style: shape_style(),
                        filled: false,
                    });
                } else if poly_style.underline {
                    out.push(Prim::Polygon {
                        pts: pts.clone(),
                        style: Style {
                            gradient: gradient.clone(),
                            ..Style::shape(
                                fill.clone(),
                                Paint::Str("transparent".into()),
                                penwidth,
                                pen,
                            )
                        },
                        filled,
                    });
                    out.push(Prim::Polyline {
                        pts: pts[2..4].to_vec(),
                        style: shape_style(),
                    });
                } else if special_corners(poly_style) {
                    round_corners(&mut out, &pts, &shape_style(), poly_style, filled);
                } else {
                    out.push(Prim::Polygon {
                        pts,
                        style: shape_style(),
                        filled,
                    });
                }
                filled = false;
            }
            if let Some(img) = &n.image {
                let sized = !(img.w <= 0.0 && img.h <= 0.0);
                if sized {
                    match image_plugin(img.kind, target) {
                        Some(engine) => ctx.render.set_loadimage_engine(Some(engine)),
                        None => crate::common::warn_stderr(&format!(
                            "No loadimage plugin for \"{}:{}\"\n",
                            img.kind.stringtype(),
                            target.lang()
                        )),
                    }
                }
                let engine = ctx.render.loadimage_engine();
                if sized && engine == Some(LoadImageEngine::Svg) {
                    let pts: Vec<Pt> = (0..sides).map_collect(|i| {
                        let v = info.vertices.get(i).copied().unwrap_or((0.0, 0.0));
                        (v.0 * xsize + n.coord.0, v.1 * ysize + n.coord.1)
                    });
                    let (mut ll, mut ur) = (pts[0], pts[0]);
                    for p in &pts[1..] {
                        ll.0 = ll.0.min(p.0);
                        ll.1 = ll.1.min(p.1);
                        ur.0 = ur.0.max(p.0);
                        ur.1 = ur.1.max(p.1);
                    }
                    if let Some((a, b)) = img.place(ll, ur) {
                        out.push(Prim::Image {
                            name: img.name.clone(),
                            ll: a,
                            ur: b,
                        });
                    }
                }
            }
        }
        Shape::Epsf => {
            let Some(desc) = n.epsf else { return out };
            out.push(Prim::Raw(format!(
                "{} {} translate newpath user_shape_{}\n",
                fmt_g(n.coord.0 + desc.offset.0, 5),
                fmt_g(n.coord.1 + desc.offset.1, 5),
                desc.macro_id
            )));
        }
        Shape::Record { root, .. } => {
            let (rll, rur) = root.b;
            let ll = (rll.0 + n.coord.0, rll.1 + n.coord.1);
            let ur = (rur.0 + n.coord.0, rur.1 + n.coord.1);
            let style = shape_style();
            if special_corners(poly_style) {
                let af = [ll, (ur.0, ll.1), ur, (ll.0, ur.1)];
                round_corners(&mut out, &af, &style, poly_style, filled);
            } else {
                out.push(Prim::Polygon {
                    pts: vec![ll, (ll.0, ur.1), ur, (ur.0, ll.1)],
                    style,
                    filled,
                });
            }
            emit_fields(&mut out, root, n.coord, n);
            return out;
        }
    }
    if let Some(icon) = &n.tala_icon {
        emit_tala_icon_placeholder(&mut out, icon, n);
    }
    if let Some(table) = &n.tala_table {
        emit_tala_table_styles(&mut out, table, n);
    }
    if !n.tala_lines.is_empty() && !n.style.invisible {
        let lw = n.style.drawn_penwidth(n.penwidth, n.penwidth_set);
        let lpen = n.style.pen();
        for &(a, b) in &n.tala_lines {
            out.push(Prim::Polyline {
                pts: vec![a, b],
                style: Style::shape(
                    Paint::Str(DEFAULT_FILL.into()),
                    n.colors.stroke.clone(),
                    lw,
                    lpen,
                ),
            });
        }
    }
    if !is_point {
        out.push(Prim::Role(Role::NLabel));
        emit_plain_label(&mut out, &label, &n.scheme, Some(ctx));
        out.push(Prim::Role(Role::NDraw));
    }
    out
}
/// Geometric placeholder for TALA icon/image nodes (published p1
/// tala-icon-box or icon-size attrs): outline the icon box and draw a
/// deterministic X marker. Never loads rasters from disk or network.
fn emit_tala_icon_placeholder(out: &mut Vec<Prim>, icon: &TalaIcon, n: &NodeRt) {
    if n.style.invisible {
        return;
    }
    let (mut ll, mut ur) = (icon.ll, icon.ur);
    if icon.relative {
        ll = (ll.0 + n.coord.0, ll.1 + n.coord.1);
        ur = (ur.0 + n.coord.0, ur.1 + n.coord.1);
    }
    if !(ll.0.is_finite() && ll.1.is_finite() && ur.0.is_finite() && ur.1.is_finite())
        || ur.0 <= ll.0
        || ur.1 <= ll.1
    {
        return;
    }
    let lw = n.style.drawn_penwidth(n.penwidth, n.penwidth_set);
    let lpen = n.style.pen();
    let style = Style::shape(Paint::Str("none".into()), n.colors.stroke.clone(), lw, lpen);
    let mut comment = String::with_capacity(10 + icon.name.len());
    comment.push_str("tala icon ");
    comment.push_str(&icon.name);
    out.push(Prim::Comment(comment));
    out.push(Prim::Polygon {
        pts: vec![ll, (ur.0, ll.1), ur, (ll.0, ur.1)],
        style: style.clone(),
        filled: false,
    });
    out.push(Prim::Polyline {
        pts: vec![ll, ur],
        style: style.clone(),
    });
    out.push(Prim::Polyline {
        pts: vec![(ll.0, ur.1), (ur.0, ll.1)],
        style,
    });
}
/// Style header cells of TALA table/sql_table/class shapes. Header boxes come
/// from published tala-table-cells and follow the node's fill style; the
/// separator grid itself is emitted from tala-table-*-separators.
fn emit_tala_table_styles(out: &mut Vec<Prim>, table: &TalaTable, n: &NodeRt) {
    if n.style.invisible {
        return;
    }
    let header_fill_raw = table
        .header_fill
        .as_deref()
        .or_else(|| table.compartment_fills.first().map(String::as_str))
        .filter(|s| !s.trim().is_empty());
    let explicit_header_fill = header_fill_raw.map(|raw| to_paint(color::resolve(&n.scheme, raw)));
    let header_style =
        if table.header_cells.is_empty() || (!n.style.filled && explicit_header_fill.is_none()) {
            None
        } else {
            Some(Style::shape(
                explicit_header_fill.unwrap_or_else(|| n.colors.fill.clone()),
                Paint::Str("none".into()),
                0.0,
                Pen::None,
            ))
        };
    let push_cell = |out: &mut Vec<Prim>, (ll, ur): (Pt, Pt), style: &Style| {
        if !(ll.0.is_finite() && ll.1.is_finite() && ur.0.is_finite() && ur.1.is_finite())
            || ur.0 <= ll.0
            || ur.1 <= ll.1
        {
            return;
        }
        out.push(Prim::Polygon {
            pts: vec![ll, (ur.0, ll.1), ur, (ll.0, ur.1)],
            style: style.clone(),
            filled: true,
        });
    };
    if let Some(style) = &header_style {
        for &cell in &table.header_cells {
            push_cell(out, cell, style);
        }
    }
    // Class/SQL compartment fills: fill all cells in each authored compartment
    // row range using the published compartment fill palette.
    if table.cols == 0 || table.compartment_rows.is_empty() {
        return;
    }
    for (idx, &(start, end)) in table.compartment_rows.iter().enumerate() {
        let Some(fill) = table.compartment_fills.get(idx) else {
            continue;
        };
        if fill.trim().is_empty() || (idx == 0 && header_style.is_some()) {
            continue;
        }
        let paint = to_paint(color::resolve(&n.scheme, fill));
        let style = Style::shape(paint, Paint::Str("none".into()), 0.0, Pen::None);
        for row in start..end {
            for col in 0..table.cols {
                if let Some(cell) = table.cells.get(row * table.cols + col) {
                    push_cell(out, *cell, &style);
                }
            }
        }
    }
}
fn emit_node_xlabel(out: &mut Vec<Prim>, n: &NodeRt, ctx: &HtmlAnchorCtx<'_>) {
    if let Some(xl) = &n.xlabel
        && xl.set
    {
        out.push(Prim::Role(Role::NLabel));
        emit_plain_label(out, xl, &n.scheme, Some(ctx));
        out.push(Prim::Role(Role::NDraw));
    }
}
fn emit_fields(out: &mut Vec<Prim>, f: &Field, coord: Pt, n: &NodeRt) {
    if let Some(lp) = &f.lp {
        let mut label = (**lp).clone();
        label.pos = (
            (f.b.0.0 + f.b.1.0) / 2.0 + coord.0,
            (f.b.0.1 + f.b.1.1) / 2.0 + coord.1,
        );
        out.push(Prim::Role(Role::NLabel));
        emit_plain_label(out, &label, &n.scheme, None);
        out.push(Prim::Role(Role::NDraw));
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
                    Paint::Str(DEFAULT_FILL.into()),
                    n.colors.stroke.clone(),
                    penwidth,
                    pen,
                ),
            });
        }
        emit_fields(out, &f.fld[i], coord, n);
    }
}
fn emit_plain_label(
    out: &mut Vec<Prim>,
    label: &TextLabel,
    scheme: &color::ColorScheme,
    ctx: Option<&HtmlAnchorCtx<'_>>,
) {
    if label.html {
        if let Some(parsed) = &label.html_label {
            out.push(Prim::PushObjId);
            emit_html_label(out, parsed, label, scheme, ctx);
            out.push(Prim::PopObjId);
        }
        return;
    }
    if label.spans.is_empty() {
        return;
    }
    let pencolor = resolve_color_name(&label.fontcolor, scheme);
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
        if !span.text.is_empty() {
            out.push(Prim::Text {
                pos: (p_x, p_y + span.yoffset_centerline),
                just: span.just,
                text: span.text.clone(),
                font: span.font.clone(),
                fontsize: span.font.size,
                color: pencolor.clone(),
                width: span.size.0,
                yoffset_centerline: span.yoffset_centerline,
            });
        }
        p_y -= span.size.1;
    }
}
fn height_of_lbl(parsed: &html::Label) -> f64 {
    match parsed {
        html::Label::Tbl(t) => t.data.b.1.1 - t.data.b.0.1,
        html::Label::Img(img) => img.b.1.1 - img.b.0.1,
        html::Label::Txt(t) => t.b.1.1 - t.b.0.1,
    }
}
struct HtmlAnchorCtx<'a> {
    obj_id: &'a str,
    obj_url: Option<String>,
    obj_target: Option<String>,
    obj_tooltip: Option<String>,
    explicit_tooltip: bool,
    subst: &'a dyn Fn(&str) -> String,
    render: &'a RenderContext,
}
struct EdgeMapState {
    obj_url: Option<String>,
    obj_tooltip: Option<String>,
    obj_target: Option<String>,
    explicit_tooltip: bool,
    label_url: Option<String>,
    label_tooltip: Option<String>,
    label_target: Option<String>,
    explicit_label_tooltip: bool,
    head_url: Option<String>,
    head_tooltip: Option<String>,
    head_target: Option<String>,
    explicit_head_tooltip: bool,
    tail_url: Option<String>,
    tail_tooltip: Option<String>,
    tail_target: Option<String>,
    explicit_tail_tooltip: bool,
}
fn edge_map_state(graph: &Graph, e: &EdgeRt, ge: &crate::cgraph::model::Edge) -> EdgeMapState {
    let attrs = &ge.attrs;
    let ne = |k: &str| attrs.get(k).filter(|v| !v.is_empty());
    let chain = |a: &str, b: &str| ne(a).or_else(|| ne(b));
    let l_str = e.label.as_ref().map(|l| l.text.as_str());
    let subst = |v: &str| text::subst_obj_edge(graph, ge, v, l_str, true);
    let dflt_url = chain("href", "URL").map(|v| subst(v));
    let dflt_target = ne("target").map(|v| subst(v));
    let part_tooltip = |attr: &str, fallback: Option<String>| -> (Option<String>, bool) {
        (
            ne(attr)
                .map(|v| subst(&preprocess_tooltip(graph, v)))
                .or(fallback),
            ne(attr).is_some(),
        )
    };
    let (obj_tooltip, explicit_tooltip) = part_tooltip(
        if ne("tooltip").is_some() {
            "tooltip"
        } else {
            "edgetooltip"
        },
        l_str.map(str::to_string),
    );
    let (label_tooltip, explicit_label_tooltip) =
        part_tooltip("labeltooltip", l_str.map(str::to_string));
    let (head_tooltip, explicit_head_tooltip) =
        part_tooltip("headtooltip", e.head_label.as_ref().map(|l| l.text.clone()));
    let (tail_tooltip, explicit_tail_tooltip) =
        part_tooltip("tailtooltip", e.tail_label.as_ref().map(|l| l.text.clone()));
    EdgeMapState {
        obj_url: chain("edgehref", "edgeURL")
            .map(|v| subst(v))
            .or_else(|| dflt_url.clone()),
        obj_tooltip,
        obj_target: ne("edgetarget")
            .map(|v| subst(v))
            .or_else(|| dflt_target.clone()),
        explicit_tooltip,
        label_url: chain("labelhref", "labelURL")
            .map(|v| subst(v))
            .or_else(|| dflt_url.clone()),
        label_tooltip,
        label_target: ne("labeltarget")
            .map(|v| subst(v))
            .or_else(|| dflt_target.clone()),
        explicit_label_tooltip,
        head_url: chain("headhref", "headURL")
            .map(|v| subst(v))
            .or_else(|| dflt_url.clone()),
        head_tooltip,
        head_target: ne("headtarget")
            .map(|v| subst(v))
            .or_else(|| dflt_target.clone()),
        explicit_head_tooltip,
        tail_url: chain("tailhref", "tailURL")
            .map(|v| subst(v))
            .or_else(|| dflt_url.clone()),
        tail_tooltip,
        tail_target: ne("tailtarget")
            .map(|v| subst(v))
            .or_else(|| dflt_target.clone()),
        explicit_tail_tooltip,
    }
}
fn own_nonempty(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}
struct HtmlPen {
    penwidth: f64,
    pen: Pen,
}
fn emit_html_label(
    out: &mut Vec<Prim>,
    parsed: &html::Label,
    label: &TextLabel,
    scheme: &color::ColorScheme,
    ctx: Option<&HtmlAnchorCtx<'_>>,
) {
    let mut pos = label.pos;
    match label.valign {
        't' => pos.1 = label.pos.1 + (label.space.1 - height_of_lbl(parsed)) / 2.0 - 1.0,
        'b' => pos.1 = label.pos.1 - (label.space.1 - height_of_lbl(parsed)) / 2.0 - 1.0,
        _ => {}
    }
    match parsed {
        html::Label::Txt(t) => emit_html_txt(out, t, label, pos, scheme),
        html::Label::Img(img) => emit_html_img(out, img, pos),
        html::Label::Tbl(t) => {
            let mut pm = HtmlPen {
                penwidth: PENWIDTH_NORMAL,
                pen: Pen::Solid,
            };
            out.push(Prim::RawStyle(vec!["solid".to_string()]));
            emit_html_tbl(out, t, pos, label, &mut pm, scheme, ctx);
        }
    }
}
fn render_box(pts: ((f64, f64), (f64, f64))) -> Vec<Pt> {
    let (ll, ur) = pts;
    vec![ll, (ll.0, ur.1), ur, (ur.0, ll.1)]
}
fn do_border(
    out: &mut Vec<Prim>,
    dp: &html::Data,
    b: ((f64, f64), (f64, f64)),
    pm: &mut HtmlPen,
    scheme: &color::ColorScheme,
) {
    let color = dp
        .pencolor
        .clone()
        .unwrap_or_else(|| DEFAULT_COLOR.to_string());
    pm.pen = if dp.style.dashed {
        Pen::Dashed
    } else if dp.style.dotted {
        Pen::Dotted
    } else {
        Pen::Solid
    };
    pm.penwidth = f64::from(dp.border);
    out.push(Prim::RawStyle(vec![match pm.pen {
        Pen::Dashed => "dashed".to_string(),
        Pen::Dotted => "dotted".to_string(),
        _ => "solid".to_string(),
    }]));
    let style = Style {
        fill: Paint::Str(DEFAULT_FILL.into()),
        stroke: resolve_color_name(&color, scheme),
        penwidth: pm.penwidth,
        pen: pm.pen,
        gradient: None,
    };
    if dp.style.rounded {
        round_corners(
            out,
            &mk_pts(b, dp.border),
            &style,
            PolyStyle {
                rounded: true,
                ..PolyStyle::default()
            },
            false,
        );
        return;
    }
    let sides = dp.flags & html::BORDER_MASK;
    if sides != 0 {
        let af = mk_pts(b, dp.border);
        const BR: u16 = html::BORDER_BOTTOM | html::BORDER_RIGHT;
        const RT: u16 = html::BORDER_RIGHT | html::BORDER_TOP;
        const TL: u16 = html::BORDER_TOP | html::BORDER_LEFT;
        const LB: u16 = html::BORDER_LEFT | html::BORDER_BOTTOM;
        const BRT: u16 = BR | html::BORDER_TOP;
        const RTL: u16 = RT | html::BORDER_LEFT;
        const TLB: u16 = TL | html::BORDER_BOTTOM;
        const LBR: u16 = LB | html::BORDER_RIGHT;
        const TB: u16 = html::BORDER_TOP | html::BORDER_BOTTOM;
        const LR: u16 = html::BORDER_LEFT | html::BORDER_RIGHT;
        let mut lines: Vec<Vec<Pt>> = Vec::new();
        match sides {
            html::BORDER_BOTTOM => lines.push(vec![af[0], af[1]]),
            html::BORDER_RIGHT => lines.push(vec![af[1], af[2]]),
            html::BORDER_TOP => lines.push(vec![af[2], af[3]]),
            html::BORDER_LEFT => lines.push(vec![af[3], af[0]]),
            BR => lines.push(vec![af[0], af[1], af[2]]),
            RT => lines.push(vec![af[1], af[2], af[3]]),
            TL => lines.push(vec![af[2], af[3], af[0]]),
            LB => lines.push(vec![af[3], af[0], af[1]]),
            BRT => lines.push(vec![af[0], af[1], af[2], af[3]]),
            RTL => lines.push(vec![af[1], af[2], af[3], af[0]]),
            TLB => lines.push(vec![af[2], af[3], af[0], af[1]]),
            LBR => lines.push(vec![af[3], af[0], af[1], af[2]]),
            TB => {
                lines.push(vec![af[0], af[1]]);
                lines.push(vec![af[2], af[3]]);
            }
            LR => {
                lines.push(vec![af[3], af[0]]);
                lines.push(vec![af[1], af[2]]);
            }
            _ => {}
        }
        for pts in lines {
            out.push(Prim::Polyline {
                pts,
                style: style.clone(),
            });
        }
        return;
    }
    let mut b = b;
    if dp.border > 1 {
        let delta = f64::from(dp.border) / 2.0;
        b.0.0 += delta;
        b.0.1 += delta;
        b.1.0 -= delta;
        b.1.1 -= delta;
    }
    out.push(Prim::Polygon {
        pts: render_box(b),
        style,
        filled: false,
    });
}
fn html_fill(
    bg: &str,
    angle: i32,
    radial: bool,
    scheme: &color::ColorScheme,
    render: Option<&RenderContext>,
) -> (Paint, Option<Gradient>) {
    match find_stop_color(bg, render) {
        Some((c0, c1, frac)) => {
            let fill = resolve_color_name(&c0, scheme);
            let stop = resolve_color_name(c1.as_deref().unwrap_or(DEFAULT_COLOR), scheme);
            (
                fill,
                Some(Gradient {
                    radial,
                    stop,
                    angle,
                    frac,
                }),
            )
        }
        None => (resolve_color_name(bg, scheme), None),
    }
}
pub struct ColorSeg {
    pub color: Option<String>,
    pub t: f64,
    pub has_fraction: bool,
}
fn tok_colon(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut end = 0;
    while end < b.len() && b[end] != b':' {
        end += 1;
    }
    out.push(&s[..end]);
    loop {
        if end >= b.len() {
            break;
        }
        let mut start = end;
        while start < b.len() && b[start] == b':' {
            start += 1;
        }
        if start >= b.len() {
            out.push("");
            break;
        }
        let mut e = start;
        while e < b.len() && b[e] != b':' {
            e += 1;
        }
        out.push(&s[start..e]);
        end = e;
    }
    out
}
fn parse_segs(colorlist: &str, render: Option<&RenderContext>) -> (Option<Vec<ColorSeg>>, i32) {
    let mut segs: Vec<ColorSeg> = Vec::new();
    let mut left = 1.0f64;
    let mut rv = 0;
    for tok in tok_colon(colorlist) {
        let (color, v) = match tok.find(';') {
            None => (Some(tok), 0.0),
            Some(i) => {
                let (color, rest) = tok.split_at(i);
                match crate::common::strconv::c_strtod(&rest[1..]) {
                    Some((v, used)) if used > 0 && v >= 0.0 => (Some(color), v),
                    _ => {
                        if crate::common::once("parseSegs") {
                            crate::common::err_stderr(&format!(
                                "Illegal value in \"{colorlist}\" color attribute; float expected after ';'\n"
                            ));
                            if let Some(render) = render {
                                render.bump_max_error();
                            }
                            return (None, 2);
                        }
                        return (None, 1);
                    }
                }
            }
        };
        let mut v = v;
        let del = v - left;
        if del > 1e-5 {
            if crate::common::once("parseSegs") {
                crate::common::warn_stderr(&format!(
                    "Total size > 1 in \"{colorlist}\" color spec "
                ));
                rv = 3;
            }
            v = left;
        }
        left -= v;
        segs.push(ColorSeg {
            color: color.filter(|c| !c.is_empty()).map(str::to_string),
            t: v,
            has_fraction: v > 0.0,
        });
        if left.abs() < 1e-5 {
            left = 0.0;
            break;
        }
    }
    if left > 0.0 {
        let nseg = segs.iter().filter(|s| s.t <= 0.0).count();
        if nseg > 0 {
            let delta = left / nseg as f64;
            for s in segs.iter_mut().filter(|s| s.t <= 0.0) {
                s.t = delta;
            }
        } else if let Some(last) = segs.last_mut() {
            last.t += left;
        }
    }
    while segs.last().is_some_and(|s| s.t <= 0.0) {
        segs.pop();
    }
    (Some(segs), rv)
}
fn find_stop_color(
    colorlist: &str,
    render: Option<&RenderContext>,
) -> Option<(String, Option<String>, f64)> {
    let (segs, rv) = parse_segs(colorlist, render);
    let segs = segs?;
    if rv != 0 || segs.len() < 2 || segs[0].color.is_none() {
        return None;
    }
    if segs.len() > 2 {
        crate::common::warn_stderr(
            "More than 2 colors specified for a gradient - ignoring remaining\n",
        );
    }
    let frac = if segs[0].has_fraction {
        segs[0].t
    } else if segs[1].has_fraction {
        1.0 - segs[1].t
    } else {
        0.0
    };
    Some((
        segs[0].color.clone().expect("checked"),
        segs[1].color.clone(),
        frac,
    ))
}
fn late_int_angle(v: Option<&str>) -> i32 {
    match v
        .filter(|s| !s.is_empty())
        .and_then(crate::common::strconv::c_strtol)
    {
        Some(n) if n <= i32::MAX as i64 => n.max(0) as i32,
        _ => 0,
    }
}
const THIN_LINE: f64 = 0.5;
fn striped_box(
    out: &mut Vec<Prim>,
    af: [Pt; 4],
    segs: &[(f64, Paint, bool)],
    style: &Style,
    rotate: bool,
) {
    let mut pts = if rotate {
        [af[2], af[3], af[0], af[1]]
    } else {
        af
    };
    let lastx = pts[1].0;
    let xdelta = pts[1].0 - pts[0].0;
    pts[1].0 = pts[0].0;
    pts[2].0 = pts[0].0;
    let mut stripe = style.clone();
    stripe.gradient = None;
    if stripe.penwidth > THIN_LINE {
        stripe.penwidth = THIN_LINE;
    }
    for (t, paint, last) in segs {
        let x = if *last { lastx } else { pts[0].0 + xdelta * *t };
        pts[1].0 = x;
        pts[2].0 = x;
        let mut st = stripe.clone();
        st.fill = paint.clone();
        out.push(Prim::Polygon {
            pts: pts.to_vec(),
            style: st,
            filled: true,
        });
        pts[0].0 = x;
        pts[3].0 = x;
    }
}
fn wedged_ellipse(
    out: &mut Vec<Prim>,
    af: [Pt; 2],
    clrs: &str,
    scheme: &color::ColorScheme,
    style: &Style,
    render: Option<&RenderContext>,
) -> i32 {
    let (segs, rv) = parse_segs(clrs, render);
    if rv == 1 || rv == 2 {
        return rv;
    }
    let Some(segs) = segs else { return rv };
    let ctr = ((af[0].0 + af[1].0) / 2.0, (af[0].1 + af[1].1) / 2.0);
    let semi = (af[1].0 - ctr.0, af[1].1 - ctr.1);
    let mut wedge = style.clone();
    wedge.gradient = None;
    if wedge.penwidth > THIN_LINE {
        wedge.penwidth = THIN_LINE;
    }
    let mut angle0 = 0.0;
    for (i, s) in segs.iter().enumerate() {
        let Some(color) = &s.color else { break };
        if s.t <= 0.0 {
            continue;
        }
        let angle1 = if i + 1 == segs.len() {
            2.0 * std::f64::consts::PI
        } else {
            angle0 + 2.0 * std::f64::consts::PI * s.t
        };
        let pts = crate::common::ellipse::elliptic_wedge(ctr, semi.0, semi.1, angle0, angle1);
        let mut st = wedge.clone();
        st.fill = to_paint(color::resolve(scheme, color));
        out.push(Prim::Path {
            pts,
            style: st,
            filled: true,
        });
        angle0 = angle1;
    }
    rv
}
fn emit_html_rules(
    out: &mut Vec<Prim>,
    cp: &html::Cell,
    parent: &html::Tbl,
    pos: Pt,
    color: &str,
    nextc: Option<&html::Cell>,
    scheme: &color::ColorScheme,
    render: Option<&RenderContext>,
) {
    let paint = html_fill(color, 0, false, scheme, render).0;
    let rule_style = Style {
        fill: paint.clone(),
        stroke: paint,
        penwidth: 1.0,
        pen: Pen::Solid,
        gradient: None,
    };
    let pts = (
        (cp.data.b.0.0 + pos.0, cp.data.b.0.1 + pos.1),
        (cp.data.b.1.0 + pos.0, cp.data.b.1.1 + pos.1),
    );
    let space = f64::from(parent.data.space);
    let base0 = f64::from(parent.data.border) + space / 2.0;
    if cp.vruled && (cp.col as usize + cp.colspan as usize) < parent.column_count {
        let (base, rule_y) = if cp.row == 0 {
            (base0, pts.0.1 - space / 2.0)
        } else if (cp.row as usize + cp.rowspan as usize) == parent.row_count {
            (base0, pts.0.1 - space / 2.0 - base0)
        } else {
            (0.0, pts.0.1 - space / 2.0)
        };
        let rule_length = base + pts.1.1 - pts.0.1 + space;
        out.push(Prim::Polygon {
            pts: render_box((
                (pts.1.0 + space / 2.0, rule_y),
                (pts.1.0 + space / 2.0, rule_y + rule_length),
            )),
            style: rule_style.clone(),
            filled: true,
        });
    }
    if cp.hruled && (cp.row as usize + cp.rowspan as usize) < parent.row_count {
        let mut base;
        let rule_x;
        if cp.col == 0 {
            base = base0;
            rule_x = pts.0.0 - base - space / 2.0;
            if (cp.col as usize + cp.colspan as usize) == parent.column_count {
                base *= 2.0;
            } else if nextc.is_some_and(|n| n.row != cp.row) {
                base += parent.data.b.1.0 + pos.0 - (pts.1.0 + space / 2.0);
            }
        } else if (cp.col as usize + cp.colspan as usize) == parent.column_count {
            base = base0;
            rule_x = pts.0.0 - space / 2.0;
        } else {
            base = 0.0;
            rule_x = pts.0.0 - space / 2.0;
            if nextc.is_some_and(|n| n.row != cp.row) {
                base += parent.data.b.1.0 + pos.0 - (pts.1.0 + space / 2.0);
            }
        }
        let rule_length = base + pts.1.0 - pts.0.0 + space;
        out.push(Prim::Polygon {
            pts: render_box((
                (rule_x, pts.0.1 - space / 2.0),
                (rule_x + rule_length, pts.0.1 - space / 2.0),
            )),
            style: rule_style,
            filled: true,
        });
    }
}
fn emit_html_tbl(
    out: &mut Vec<Prim>,
    tbl: &html::Tbl,
    pos: Pt,
    label: &TextLabel,
    pm: &mut HtmlPen,
    scheme: &color::ColorScheme,
    ctx: Option<&HtmlAnchorCtx<'_>>,
) {
    let render = ctx.map(|ctx| ctx.render);
    let do_anchor =
        tbl.data.href.is_some() || tbl.data.target.is_some() || tbl.data.title.is_some();
    let state: Option<(Option<String>, Option<String>, Option<String>, bool)> = ctx.map(|ctx| {
        if !do_anchor {
            return (
                ctx.obj_url.clone(),
                ctx.obj_tooltip.clone(),
                ctx.obj_target.clone(),
                ctx.explicit_tooltip,
            );
        }
        let url = own_nonempty(&tbl.data.href)
            .map(|h| (ctx.subst)(h))
            .or_else(|| ctx.obj_url.clone());
        let tooltip = own_nonempty(&tbl.data.title)
            .map(|t| (ctx.subst)(t))
            .or_else(|| ctx.obj_tooltip.clone());
        let target = own_nonempty(&tbl.data.target)
            .map(|t| (ctx.subst)(t))
            .or_else(|| ctx.obj_target.clone());
        let explicit = ctx.explicit_tooltip || own_nonempty(&tbl.data.title).is_some();
        (url, tooltip, target, explicit)
    });
    let id = ctx.filter(|_| do_anchor).map(|ctx| {
        match tbl.data.id.as_deref().filter(|i| !i.is_empty()) {
            Some(i) => ((ctx.subst)(i), false),
            None => (
                format!("{}_{}", ctx.obj_id, ctx.render.next_anchor_id()),
                true,
            ),
        }
    });
    let anchor = match (&state, &id) {
        (Some((url, tooltip, target, explicit)), Some((id, generated)))
            if url.is_some() || *explicit =>
        {
            Some((
                id.clone(),
                url.clone(),
                tooltip.clone(),
                target.clone(),
                *generated,
            ))
        }
        _ => None,
    };
    let child_ctx = state.zip(ctx).map(|(st, ctx)| HtmlAnchorCtx {
        obj_id: ctx.obj_id,
        obj_url: st.0,
        obj_tooltip: st.1,
        obj_target: st.2,
        explicit_tooltip: st.3,
        subst: ctx.subst,
        render: ctx.render,
    });
    let mut tbl_prims = Vec::new();
    let tbl_out: &mut Vec<Prim> = &mut tbl_prims;
    let pts = (
        (tbl.data.b.0.0 + pos.0, tbl.data.b.0.1 + pos.1),
        (tbl.data.b.1.0 + pos.0, tbl.data.b.1.1 + pos.1),
    );
    if tbl.data.style.invisible {
        if let Some((id, url, tooltip, target, generated)) = anchor {
            out.push(Prim::Anchor {
                id: Some(id),
                href: url,
                tooltip,
                target,
                map: Some(map_rect_area(pts.0, pts.1)),
                children: Vec::new(),
                generated_anchor: generated,
            });
        }
        return;
    }
    if let Some(bg) = &tbl.data.bgcolor {
        let (fill, gradient) = html_fill(
            bg,
            tbl.data.gradientangle as i32,
            tbl.data.style.radial,
            scheme,
            render,
        );
        let style = Style {
            fill,
            stroke: Paint::Str("transparent".into()),
            penwidth: pm.penwidth,
            pen: pm.pen,
            gradient,
        };
        if tbl.data.style.rounded {
            round_corners(
                tbl_out,
                &mk_pts(pts, tbl.data.border),
                &style,
                PolyStyle {
                    rounded: true,
                    ..PolyStyle::default()
                },
                true,
            );
        } else {
            tbl_out.push(Prim::Polygon {
                pts: render_box(pts),
                style,
                filled: true,
            });
        }
    }
    pm.penwidth = 1.0;
    let rule_color = tbl
        .data
        .pencolor
        .clone()
        .unwrap_or_else(|| DEFAULT_COLOR.to_string());
    for i in 0..tbl.cells.len() {
        let cp = &tbl.cells[i];
        if cp.hruled || cp.vruled {
            emit_html_rules(
                tbl_out,
                cp,
                tbl,
                pos,
                &rule_color,
                tbl.cells.get(i + 1),
                scheme,
                render,
            );
        }
    }
    if tbl.data.border != 0 {
        do_border(tbl_out, &tbl.data, pts, pm, scheme);
    }
    for cell in &tbl.cells {
        emit_html_cell(tbl_out, cell, pos, label, pm, scheme, child_ctx.as_ref());
    }
    if let Some((id, url, tooltip, target, generated)) = anchor {
        out.push(Prim::Anchor {
            id: Some(id),
            href: url,
            tooltip,
            target,
            map: Some(map_rect_area(pts.0, pts.1)),
            children: tbl_prims,
            generated_anchor: generated,
        });
    } else {
        out.append(&mut tbl_prims);
    }
}
fn emit_html_cell(
    out: &mut Vec<Prim>,
    cell: &html::Cell,
    pos: Pt,
    label: &TextLabel,
    pm: &mut HtmlPen,
    scheme: &color::ColorScheme,
    ctx: Option<&HtmlAnchorCtx<'_>>,
) {
    let render = ctx.map(|ctx| ctx.render);
    let do_anchor =
        cell.data.href.is_some() || cell.data.target.is_some() || cell.data.title.is_some();
    let state: Option<(Option<String>, Option<String>, Option<String>, bool)> = ctx.map(|ctx| {
        if !do_anchor {
            return (
                ctx.obj_url.clone(),
                ctx.obj_tooltip.clone(),
                ctx.obj_target.clone(),
                ctx.explicit_tooltip,
            );
        }
        let url = own_nonempty(&cell.data.href)
            .map(|h| (ctx.subst)(h))
            .or_else(|| ctx.obj_url.clone());
        let tooltip = own_nonempty(&cell.data.title)
            .map(|t| (ctx.subst)(t))
            .or_else(|| ctx.obj_tooltip.clone());
        let target = own_nonempty(&cell.data.target)
            .map(|t| (ctx.subst)(t))
            .or_else(|| ctx.obj_target.clone());
        let explicit = ctx.explicit_tooltip || own_nonempty(&cell.data.title).is_some();
        (url, tooltip, target, explicit)
    });
    let id = ctx.filter(|_| do_anchor).map(|ctx| {
        match cell.data.id.as_deref().filter(|i| !i.is_empty()) {
            Some(i) => ((ctx.subst)(i), false),
            None => (
                format!("{}_{}", ctx.obj_id, ctx.render.next_anchor_id()),
                true,
            ),
        }
    });
    let anchor = match (&state, &id) {
        (Some((url, tooltip, target, explicit)), Some((id, generated)))
            if url.is_some() || *explicit =>
        {
            Some((
                id.clone(),
                url.clone(),
                tooltip.clone(),
                target.clone(),
                *generated,
            ))
        }
        _ => None,
    };
    let child_ctx = state.zip(ctx).map(|(st, ctx)| HtmlAnchorCtx {
        obj_id: ctx.obj_id,
        obj_url: st.0,
        obj_tooltip: st.1,
        obj_target: st.2,
        explicit_tooltip: st.3,
        subst: ctx.subst,
        render: ctx.render,
    });
    let mut cell_prims = Vec::new();
    let cell_out: &mut Vec<Prim> = &mut cell_prims;
    let pts = (
        (cell.data.b.0.0 + pos.0, cell.data.b.0.1 + pos.1),
        (cell.data.b.1.0 + pos.0, cell.data.b.1.1 + pos.1),
    );
    if cell.data.style.invisible {
        if let Some((id, url, tooltip, target, generated)) = anchor {
            out.push(Prim::Anchor {
                id: Some(id),
                href: url,
                tooltip,
                target,
                map: Some(map_rect_area(pts.0, pts.1)),
                children: Vec::new(),
                generated_anchor: generated,
            });
        }
        return;
    }
    if let Some(bg) = &cell.data.bgcolor {
        let (fill, gradient) = html_fill(
            bg,
            cell.data.gradientangle as i32,
            cell.data.style.radial,
            scheme,
            render,
        );
        let style = Style {
            fill,
            stroke: Paint::Str("transparent".into()),
            penwidth: pm.penwidth,
            pen: pm.pen,
            gradient,
        };
        if cell.data.style.rounded {
            round_corners(
                cell_out,
                &mk_pts(pts, cell.data.border),
                &style,
                PolyStyle {
                    rounded: true,
                    ..PolyStyle::default()
                },
                true,
            );
        } else {
            cell_out.push(Prim::Polygon {
                pts: render_box(pts),
                style,
                filled: true,
            });
        }
    }
    if cell.data.border != 0 {
        do_border(cell_out, &cell.data, pts, pm, scheme);
    }
    match &cell.child {
        html::Label::Tbl(t) => {
            emit_html_tbl(cell_out, t, pos, label, pm, scheme, child_ctx.as_ref())
        }
        html::Label::Txt(t) => emit_html_txt(cell_out, t, label, pos, scheme),
        html::Label::Img(img) => emit_html_img(cell_out, img, pos),
    }
    if let Some((id, url, tooltip, target, generated)) = anchor {
        out.push(Prim::Anchor {
            id: Some(id),
            href: url,
            tooltip,
            target,
            map: Some(map_rect_area(pts.0, pts.1)),
            children: cell_prims,
            generated_anchor: generated,
        });
    } else {
        out.append(&mut cell_prims);
    }
}
fn emit_html_img(out: &mut Vec<Prim>, img: &html::Image, pos: (f64, f64)) {
    let Some(name) = img.src.as_deref().filter(|s| !s.is_empty()) else {
        return;
    };
    let Some(kind) = img.kind else {
        return;
    };
    if img.w <= 0.0 && img.h <= 0.0 {
        return;
    }
    let mut ll = (img.b.0.0 + pos.0, img.b.0.1 + pos.1);
    let mut ur = (img.b.1.0 + pos.0, img.b.1.1 + pos.1);
    let pw = ur.0 - ll.0;
    let ph = ur.1 - ll.1;
    let mut iw = img.w;
    let mut ih = img.h;
    let scalex = pw / iw;
    let scaley = ph / ih;
    match image_scale(&img.effective_scale) {
        ImageScale::True => {
            if scalex < scaley {
                iw *= scalex;
                ih *= scalex;
            } else {
                iw *= scaley;
                ih *= scaley;
            }
        }
        ImageScale::Width => iw *= scalex,
        ImageScale::Height => ih *= scaley,
        ImageScale::Both => {
            iw *= scalex;
            ih *= scaley;
        }
        ImageScale::False => {}
    }
    if iw < pw {
        ll.0 += (pw - iw) / 2.0;
        ur.0 -= (pw - iw) / 2.0;
    }
    if ih < ph {
        ll.1 += (ph - ih) / 2.0;
        ur.1 -= (ph - ih) / 2.0;
    }
    let _ = kind;
    out.push(Prim::Image {
        name: name.to_string(),
        ll,
        ur,
    });
}
fn emit_html_txt(
    out: &mut Vec<Prim>,
    t: &html::Txt,
    label: &TextLabel,
    pos: Pt,
    scheme: &color::ColorScheme,
) {
    if t.spans.is_empty() {
        return;
    }
    let halfwidth_x = (t.b.1.0 - t.b.0.0) / 2.0;
    let p = (
        pos.0 + (t.b.1.0 + t.b.0.0) / 2.0,
        pos.1 + (t.b.1.1 + t.b.0.1) / 2.0,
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
            if !item.text.is_empty() {
                out.push(Prim::Text {
                    pos: (p_x, p_y + yoffset),
                    just: 'l',
                    text: item.text.clone(),
                    fontsize: font.size,
                    font,
                    color: resolve_color_name(&color, scheme),
                    width: item.size.0,
                    yoffset_centerline: yoffset,
                });
            }
            p_x += item.size.0;
        }
    }
}
fn resolve_color_name(name: &str, scheme: &color::ColorScheme) -> Paint {
    to_paint(color::resolve(scheme, name))
}
fn computeoffset_p(p: Pt, q: Pt, d: f64) -> Pt {
    const EPSILON: f64 = 0.0001;
    let x = p.0 - q.0;
    let y = p.1 - q.1;
    let d = d / (x * x + y * y + EPSILON).sqrt();
    (y * d, -x * d)
}
fn computeoffset_qr(p: Pt, q: Pt, r: Pt, s2: Pt, d: f64) -> Pt {
    const EPSILON: f64 = 0.0001;
    let mut x = q.0 - r.0;
    let mut y = q.1 - r.1;
    let mut len = x.hypot(y);
    if len < EPSILON {
        x = p.0 - s2.0;
        y = p.1 - s2.1;
        len = (x * x + y * y + EPSILON).sqrt();
    }
    let d = d / len;
    (y * d, -x * d)
}
fn emit_parallel_color_edges(out: &mut Vec<Prim>, e: &EdgeRt, penwidth: f64) {
    const SEP: f64 = 2.0;
    let numc = e.parallel_numc;
    let numc2 = (2.0 + numc as f64) / 2.0;
    let colors = &e.color_paints;
    let headcolor = &colors[0];
    let tailcolor = colors.get(1).unwrap_or(&colors[0]);
    for spl in &e.spl {
        let n = spl.list.len();
        let mut offlist: Vec<Pt> = vec![(0.0, 0.0); n];
        let mut tmplist: Vec<Pt> = vec![(0.0, 0.0); n];
        let mut pf3 = spl.list[0];
        let mut pf2 = (0.0, 0.0);
        let mut j = 0usize;
        while j + 1 < n {
            let pf0 = pf3;
            let pf1 = spl.list[j + 1];
            if j == 0 {
                offlist[j] = computeoffset_p(pf0, pf1, SEP);
            } else {
                offlist[j] = computeoffset_p(pf2, pf1, SEP);
            }
            pf2 = spl.list[j + 2];
            pf3 = spl.list[j + 3];
            offlist[j + 1] = computeoffset_qr(pf0, pf1, pf2, pf3, SEP);
            offlist[j + 2] = offlist[j + 1];
            tmplist[j] = (pf0.0 - numc2 * offlist[j].0, pf0.1 - numc2 * offlist[j].1);
            tmplist[j + 1] = (
                pf1.0 - numc2 * offlist[j + 1].0,
                pf1.1 - numc2 * offlist[j + 1].1,
            );
            tmplist[j + 2] = (
                pf2.0 - numc2 * offlist[j + 2].0,
                pf2.1 - numc2 * offlist[j + 2].1,
            );
            j += 3;
        }
        offlist[j] = computeoffset_p(pf2, pf3, SEP);
        tmplist[j] = (pf3.0 - numc2 * offlist[j].0, pf3.1 - numc2 * offlist[j].1);
        for paint in colors {
            let style = Style::shape(paint.clone(), paint.clone(), penwidth, e.style.pen());
            for k in 0..n {
                tmplist[k].0 += offlist[k].0;
                tmplist[k].1 += offlist[k].1;
            }
            out.push(Prim::Path {
                pts: tmplist.clone(),
                style,
                filled: false,
            });
        }
        let arrow_style_for =
            |paint: &Paint| Style::shape(paint.clone(), paint.clone(), penwidth, Pen::Solid);
        if spl.sflag != 0 {
            let style = arrow_style_for(tailcolor);
            arrow_prims(
                out,
                Role::TDraw,
                spl.sp,
                spl.list[0],
                e.arrowsize,
                penwidth,
                spl.sflag,
                &style,
            );
        }
        if spl.eflag != 0 {
            let style = arrow_style_for(headcolor);
            let last = spl.list[spl.list.len() - 1];
            arrow_prims(
                out,
                Role::HDraw,
                spl.ep,
                last,
                e.arrowsize,
                penwidth,
                spl.eflag,
                &style,
            );
        }
    }
}
fn bezier_split(v: &[Pt], t: f64) -> ([Pt; 4], [Pt; 4]) {
    let mut vt = [[(0.0f64, 0.0f64); 4]; 4];
    vt[0].copy_from_slice(&v[..4]);
    for i in 1..4 {
        for j in 0..(4 - i) {
            vt[i][j] = (
                (1.0 - t) * vt[i - 1][j].0 + t * vt[i - 1][j + 1].0,
                (1.0 - t) * vt[i - 1][j].1 + t * vt[i - 1][j + 1].1,
            );
        }
    }
    let left = [vt[0][0], vt[1][0], vt[2][0], vt[3][0]];
    let right = [vt[3][0], vt[2][1], vt[1][2], vt[0][3]];
    (left, right)
}
fn split_bspline(bz: &[Pt], t: f64) -> (Vec<Pt>, Vec<Pt>) {
    let cnt = (bz.len() - 1) / 3;
    if cnt == 1 {
        let (l, r) = bezier_split(bz, t);
        return (l.to_vec(), r.to_vec());
    }
    let mut lens = vec![0.0f64; cnt];
    let mut sum = 0.0;
    for i in 0..cnt {
        let p = &bz[3 * i..3 * i + 4];
        lens[i] = spline::dist(p[0], p[1]) + spline::dist(p[1], p[2]) + spline::dist(p[2], p[3]);
        sum += lens[i];
    }
    let len = t * sum;
    sum = 0.0;
    let mut i = 0usize;
    while i < cnt {
        sum += lens[i];
        if sum >= len {
            break;
        }
        i += 1;
    }
    i = i.min(cnt - 1);
    let mut left: Vec<Pt> = bz[..3 * (i + 1) + 1].to_vec();
    let mut right: Vec<Pt> = bz[3 * i..].to_vec();
    let last = lens[i];
    let r = (len - (sum - last)) / last;
    let (l, rr) = bezier_split(&bz[3 * i..3 * i + 4], r);
    left[3 * i..3 * i + 4].copy_from_slice(&l);
    right[..4].copy_from_slice(&rr);
    (left, right)
}
fn emit_multicolor_edges(out: &mut Vec<Prim>, e: &EdgeRt, segs: &[ColorSeg], penwidth: f64) {
    let paint_of = |c: &str| to_paint(color::resolve(&e.scheme, c));
    for spl in &e.spl {
        let bz: Vec<Pt> = spl.list.clone();
        let mut left = 1.0f64;
        let mut first = true;
        let mut right: Vec<Pt> = Vec::new();
        let mut endcolor: Option<String> = segs.first().and_then(|s| s.color.clone());
        for seg in segs {
            let Some(c) = seg.color.as_deref() else { break };
            let paint = paint_of(c);
            left -= seg.t;
            endcolor = Some(c.to_string());
            if seg.t.abs() < 1e-5 {
                continue;
            }
            if first {
                first = false;
                let (l, r) = split_bspline(&bz, seg.t);
                out.push(Prim::Path {
                    pts: l,
                    style: Style::shape(e.colors.fill.clone(), paint, penwidth, e.style.pen()),
                    filled: false,
                });
                right = r;
                if left.abs() < 1e-5 {
                    break;
                }
            } else if left.abs() < 1e-5 {
                out.push(Prim::Path {
                    pts: right,
                    style: Style::shape(e.colors.fill.clone(), paint, penwidth, e.style.pen()),
                    filled: false,
                });
                break;
            } else {
                let (l, r) = split_bspline(&right, seg.t / (left + seg.t));
                out.push(Prim::Path {
                    pts: l,
                    style: Style::shape(e.colors.fill.clone(), paint, penwidth, e.style.pen()),
                    filled: false,
                });
                right = r;
            }
        }
        if spl.sflag != 0 {
            let c = segs
                .first()
                .and_then(|s| s.color.as_deref())
                .unwrap_or(DEFAULT_COLOR);
            let p = paint_of(c);
            let style = Style::shape(p.clone(), p, penwidth, Pen::Solid);
            arrow_prims(
                out,
                Role::TDraw,
                spl.sp,
                spl.list[0],
                e.arrowsize,
                penwidth,
                spl.sflag,
                &style,
            );
        }
        if spl.eflag != 0 {
            let c = endcolor.as_deref().unwrap_or(DEFAULT_COLOR);
            let p = paint_of(c);
            let style = Style::shape(p.clone(), p, penwidth, Pen::Solid);
            let last = spl.list[spl.list.len() - 1];
            arrow_prims(
                out,
                Role::HDraw,
                spl.ep,
                last,
                e.arrowsize,
                penwidth,
                spl.eflag,
                &style,
            );
        }
    }
}
fn emit_edge_prims(
    e: &EdgeRt,
    ctx: &HtmlAnchorCtx<'_>,
    st: &EdgeMapState,
) -> (Vec<Prim>, Vec<Prim>) {
    let mut labels = Vec::new();
    if e.spl.is_empty() {
        return (Vec::new(), labels);
    }
    let penwidth = e.style.drawn_penwidth(e.penwidth, e.penwidth_set);
    if let Some(segs) = &e.multi_segs {
        let mut out = Vec::new();
        emit_multicolor_edges(&mut out, e, segs, penwidth);
        emit_edge_labels(&mut labels, e, ctx, st);
        return (out, labels);
    }
    if e.tapered {
        let mut out = Vec::new();
        let spl = &e.spl[0];
        let pts = crate::common::taper::taper(&spl.list, e.taper_rad, penwidth);
        out.push(Prim::Polygon {
            pts,
            style: Style::shape(
                e.colors.stroke.clone(),
                Paint::Str("transparent".into()),
                penwidth,
                e.style.pen(),
            ),
            filled: true,
        });
        let arrow_style = Style::shape(
            e.colors.fill.clone(),
            e.colors.stroke.clone(),
            penwidth,
            Pen::Solid,
        );
        if spl.sflag != 0 {
            arrow_prims(
                &mut out,
                Role::TDraw,
                spl.sp,
                spl.list[0],
                e.arrowsize,
                penwidth,
                spl.sflag,
                &arrow_style,
            );
        }
        if spl.eflag != 0 {
            let last = spl.list[spl.list.len() - 1];
            arrow_prims(
                &mut out,
                Role::HDraw,
                spl.ep,
                last,
                e.arrowsize,
                penwidth,
                spl.eflag,
                &arrow_style,
            );
        }
        emit_edge_labels(&mut labels, e, ctx, st);
        return (out, labels);
    }
    if e.parallel_numc > 0 && !e.color_paints.is_empty() {
        let mut out = Vec::new();
        emit_parallel_color_edges(&mut out, e, penwidth);
        emit_edge_labels(&mut labels, e, ctx, st);
        return (out, labels);
    }
    let mut out = Vec::new();
    let edge_style = Style::shape(
        e.colors.fill.clone(),
        e.colors.stroke.clone(),
        penwidth,
        e.style.pen(),
    );
    let arrow_style = Style::shape(
        e.colors.fill.clone(),
        e.colors.stroke.clone(),
        penwidth,
        Pen::Solid,
    );
    for spl in &e.spl {
        out.push(Prim::Path {
            pts: spl.list.clone(),
            style: edge_style.clone(),
            filled: false,
        });
        if spl.sflag != 0 {
            arrow_prims(
                &mut out,
                Role::TDraw,
                spl.sp,
                spl.list[0],
                e.arrowsize,
                penwidth,
                spl.sflag,
                &arrow_style,
            );
        }
        if spl.eflag != 0 {
            let last = spl.list[spl.list.len() - 1];
            arrow_prims(
                &mut out,
                Role::HDraw,
                spl.ep,
                last,
                e.arrowsize,
                penwidth,
                spl.eflag,
                &arrow_style,
            );
        }
        if e.spl.len() > 1 && (spl.sflag != 0 || spl.eflag != 0) {
            for w in &e.style_warn {
                crate::common::warn_stderr(&format!(
                    "gvrender_set_style: unsupported style {} - ignoring
",
                    w
                ));
            }
        }
    }
    emit_edge_labels(&mut labels, e, ctx, st);
    (out, labels)
}
fn emit_edge_labels(out: &mut Vec<Prim>, e: &EdgeRt, ctx: &HtmlAnchorCtx<'_>, st: &EdgeMapState) {
    if let Some(label) = &e.label
        && label.set
    {
        emit_edge_part(
            out,
            label,
            &e.scheme,
            ctx,
            &format!("{}-label", ctx.obj_id),
            st.label_url.clone(),
            st.label_tooltip.clone(),
            st.label_target.clone(),
            st.label_url.is_some() || st.explicit_label_tooltip,
            Role::ELabel,
        );
    }
    if let Some(label) = &e.xlabel
        && label.set
    {
        emit_edge_part(
            out,
            label,
            &e.scheme,
            ctx,
            &format!("{}-label", ctx.obj_id),
            st.label_url.clone(),
            st.label_tooltip.clone(),
            st.label_target.clone(),
            st.label_url.is_some() || st.explicit_label_tooltip,
            Role::ELabel,
        );
    }
    if let Some(label) = &e.head_label
        && label.set
    {
        emit_edge_part(
            out,
            label,
            &e.scheme,
            ctx,
            &format!("{}-headlabel", ctx.obj_id),
            st.head_url.clone(),
            st.head_tooltip.clone(),
            st.head_target.clone(),
            st.head_url.is_some() || st.explicit_head_tooltip,
            Role::HLabel,
        );
    }
    if let Some(label) = &e.tail_label
        && label.set
    {
        emit_edge_part(
            out,
            label,
            &e.scheme,
            ctx,
            &format!("{}-taillabel", ctx.obj_id),
            st.tail_url.clone(),
            st.tail_tooltip.clone(),
            st.tail_target.clone(),
            st.tail_url.is_some() || st.explicit_tail_tooltip,
            Role::TLabel,
        );
    }
}
fn emit_edge_part(
    out: &mut Vec<Prim>,
    label: &TextLabel,
    scheme: &color::ColorScheme,
    ctx: &HtmlAnchorCtx<'_>,
    part_id: &str,
    url: Option<String>,
    tooltip: Option<String>,
    target: Option<String>,
    fire: bool,
    role: Role,
) {
    let mut prims = Vec::new();
    prims.push(Prim::Role(role));
    emit_plain_label(&mut prims, label, scheme, Some(ctx));
    prims.push(Prim::Role(Role::EDraw));
    if fire {
        let rect = (
            (
                label.pos.0 - label.dimen.0 / 2.0,
                label.pos.1 - label.dimen.1 / 2.0,
            ),
            (
                label.pos.0 + label.dimen.0 / 2.0,
                label.pos.1 + label.dimen.1 / 2.0,
            ),
        );
        prims = vec![Prim::Anchor {
            id: Some(part_id.to_string()),
            href: url,
            tooltip,
            target,
            map: Some(MapArea {
                poly: vec![MapGeom {
                    shape: MapShape::Rectangle,
                    points: vec![rect.0, rect.1],
                }],
                rect: Some(rect),
                last: true,
            }),
            children: prims,
            generated_anchor: false,
        }];
    }
    out.append(&mut prims);
}
fn arrow_prims(
    out: &mut Vec<Prim>,
    role: Role,
    p: Pt,
    u: Pt,
    arrowsize: f64,
    penwidth: f64,
    flag: u32,
    arrow_style: &Style,
) {
    out.push(Prim::Role(role));
    for op in spline::arrow_gen(p, u, arrowsize, penwidth, flag) {
        match op {
            spline::ArrowOp::Polygon(pts, filled) => out.push(Prim::Polygon {
                pts,
                style: arrow_style.clone(),
                filled,
            }),
            spline::ArrowOp::Polyline(pts) => out.push(Prim::Polyline {
                pts,
                style: arrow_style.clone(),
            }),
            spline::ArrowOp::Ellipse((ll, ur), filled) => out.push(Prim::Ellipse {
                p0: ((ll.0 + ur.0) / 2.0, (ll.1 + ur.1) / 2.0),
                p1: ur,
                style: arrow_style.clone(),
                filled,
            }),
            spline::ArrowOp::Curve(pts) => out.push(Prim::Path {
                pts,
                style: arrow_style.clone(),
                filled: false,
            }),
        }
    }
    out.push(Prim::Role(Role::EDraw));
}
#[allow(
    dead_code,
    reason = "the T7a arrow rewrite took the callers; kept for the M0 pins"
)]
fn unit(p: Pt, u: Pt, arrowsize: f64) -> Pt {
    let mut du = (u.0 - p.0, u.1 - p.1);
    let eps = spline::ARROW_EPSILON;
    let s = spline::ARROW_LENGTH * arrowsize / (du.0.hypot(du.1) + eps);
    du.0 += if du.0 >= 0.0 { eps } else { -eps };
    du.1 += if du.1 >= 0.0 { eps } else { -eps };
    (du.0 * s, du.1 * s)
}
fn overlap_label(pos: Pt, dimen: (f64, f64), b: (Pt, Pt)) -> bool {
    let s = (dimen.0 / 2.0, dimen.1 / 2.0);
    let ll = (pos.0 - s.0, pos.1 - s.1);
    let ur = (pos.0 + s.0, pos.1 + s.1);
    b.1.0 >= ll.0 && ur.0 >= b.0.0 && b.1.1 >= ll.1 && ur.1 >= b.0.1
}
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
fn spline_bb(spl: &spline::Bezier) -> (Pt, Pt) {
    let Some(&first) = spl.list.first() else {
        return ((0.0, 0.0), (0.0, 0.0));
    };
    debug_assert!(spl.list.len() % 3 == 1);
    let mut bb = (first, first);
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
        let b = spline::arrow_bb(spl.sp, spl.list[0], 1.0);
        expand(&mut bb, b.0);
        expand(&mut bb, b.1);
    }
    if spl.eflag != 0 {
        let b = spline::arrow_bb(spl.ep, spl.list[spl.list.len() - 1], 1.0);
        expand(&mut bb, b.0);
        expand(&mut bb, b.1);
    }
    bb
}
fn background_paint(
    graph: &Graph,
    render: &RenderContext,
) -> Option<(Paint, Paint, Option<Gradient>)> {
    let scheme = colorscheme_of(graph, render.colors);
    let scheme = &scheme;
    let bgcolor = graph
        .attr(&[], AttrCat::Graph, "bgcolor")
        .unwrap_or("")
        .to_string();
    let mut dflt = bgcolor.is_empty();
    let mut spec = if dflt { "white".to_string() } else { bgcolor };
    if !render.truecolor && spec == "transparent" {
        spec = "white".to_string();
        dflt = true;
    }
    if (render.truecolor && spec == "transparent") || (render.no_white_bg && dflt) {
        return None;
    }
    let mut gradient = None;
    let pen;
    let fill = if dflt {
        let fill = to_paint(color::resolve(scheme, "white"));
        pen = to_paint(color::resolve(scheme, "transparent"));
        fill
    } else if let Some((c0, c1, frac)) = find_stop_color(&spec, Some(render)) {
        let radial = parse_style(graph.attr(&[], AttrCat::Graph, "style").unwrap_or(""))
            .0
            .iter()
            .any(|w| w.text == "radial");
        let fill = to_paint(color::resolve(scheme, &c0));
        pen = to_paint(color::resolve(scheme, "transparent"));
        gradient = Some(Gradient {
            radial,
            stop: to_paint(color::resolve(
                scheme,
                c1.as_deref().unwrap_or(DEFAULT_COLOR),
            )),
            angle: late_int_angle(graph.attr(&[], AttrCat::Graph, "gradientangle")),
            frac,
        });
        fill
    } else {
        let fill = to_paint(color::resolve(scheme, &spec));
        pen = to_paint(color::resolve(scheme, "transparent"));
        fill
    };
    Some((fill, pen, gradient))
}
fn graph_label_font_diag(graph: &Graph, render: &RenderContext) {
    if graph
        .attr(&[], AttrCat::Graph, "label")
        .is_none_or(str::is_empty)
    {
        return;
    }
    let scheme = colorscheme_of(graph, render.colors);
    let font = text::graph_font(graph);
    let _ = color::resolve(&scheme, &font.color);
}
fn emit_background(
    out: &mut Vec<Prim>,
    clip: (Pt, Pt),
    bg: Option<(Paint, Paint, Option<Gradient>)>,
) {
    let Some((fill, pen, gradient)) = bg else {
        return;
    };
    let (ll, ur) = clip;
    out.push(Prim::Polygon {
        pts: vec![ll, (ll.0, ur.1), ur, (ur.0, ll.1)],
        style: Style {
            gradient,
            ..Style::shape(fill, pen, PENWIDTH_NORMAL, Pen::Solid)
        },
        filled: true,
    });
}
fn xdot_paint(graph: &Graph, s: &str, render: &RenderContext) -> Paint {
    let scheme = colorscheme_of(graph, render.colors);
    to_paint(color::resolve(&scheme, s))
}
fn xdot_color_value(
    graph: &Graph,
    c: &crate::render::xdot::XColor,
    render: &RenderContext,
) -> (Paint, Option<Gradient>, bool) {
    match c {
        crate::render::xdot::XColor::None(s) => (xdot_paint(graph, s, render), None, false),
        crate::render::xdot::XColor::Linear {
            x0,
            y0,
            x1,
            y1,
            stops,
            ..
        } => {
            let first = stops
                .first()
                .map(|(_, c)| xdot_paint(graph, c, render))
                .unwrap_or_else(|| Paint::Str(DEFAULT_COLOR.into()));
            let second = stops
                .get(1)
                .map(|(_, c)| xdot_paint(graph, c, render))
                .unwrap_or_else(|| Paint::Str(DEFAULT_COLOR.into()));
            let frac = stops.get(1).map(|(f, _)| *f).unwrap_or(0.0);
            let angle = (180.0 * (y1 - y0).atan2(x1 - x0) / std::f64::consts::PI) as i32;
            (
                first,
                Some(Gradient {
                    radial: false,
                    stop: second,
                    angle,
                    frac,
                }),
                true,
            )
        }
        crate::render::xdot::XColor::Radial {
            x0,
            y0,
            r0,
            x1,
            y1,
            stops,
            ..
        } => {
            let first = stops
                .first()
                .map(|(_, c)| xdot_paint(graph, c, render))
                .unwrap_or_else(|| Paint::Str(DEFAULT_COLOR.into()));
            let second = stops
                .get(1)
                .map(|(_, c)| xdot_paint(graph, c, render))
                .unwrap_or_else(|| Paint::Str(DEFAULT_COLOR.into()));
            let frac = stops.get(1).map(|(f, _)| *f).unwrap_or(0.0);
            let angle = if *x1 == *x0 && *y1 == *y0 {
                0
            } else if *r0 == 0.0 {
                0
            } else {
                let v = ((x0 - x1) / r0).clamp(-1.0, 1.0);
                (180.0 * v.acos() / std::f64::consts::PI) as i32
            };
            (
                first,
                Some(Gradient {
                    radial: true,
                    stop: second,
                    angle,
                    frac,
                }),
                true,
            )
        }
    }
}
fn emit_xdot_background(
    graph: &Graph,
    out: &mut Vec<Prim>,
    bg: Option<&(Paint, Paint, Option<Gradient>)>,
    render: &RenderContext,
) {
    let attr = graph
        .attr(&[], AttrCat::Graph, "_background")
        .filter(|s| !s.is_empty())
        .or_else(|| {
            graph
                .attr(&[], AttrCat::Graph, "_draw_")
                .filter(|s| !s.is_empty())
        });
    let Some(attr) = attr else { return };
    let Some(ops) = crate::render::xdot::parse(attr) else {
        return;
    };
    let (mut fill, mut stroke) = match bg {
        Some((f, p, _)) => (f.clone(), p.clone()),
        None => (
            Paint::Str(DEFAULT_FILL.into()),
            Paint::Str(DEFAULT_COLOR.into()),
        ),
    };
    let mut gradient: Option<Gradient> = None;
    let mut filled_gradient = false;
    let mut penwidth = PENWIDTH_NORMAL;
    let mut pen = Pen::Solid;
    let mut font = Font {
        name: "Times".to_string(),
        size: 14.0,
        flags: 0,
    };
    let mut image_warn = true;
    for op in &ops {
        use crate::render::xdot::Op;
        match op {
            Op::Ellipse { filled, rect } => {
                let style = Style {
                    fill: fill.clone(),
                    stroke: stroke.clone(),
                    penwidth,
                    pen,
                    gradient: if *filled && filled_gradient {
                        gradient.clone()
                    } else {
                        None
                    },
                };
                out.push(Prim::Ellipse {
                    p0: (rect[0] - rect[2], rect[1] - rect[3]),
                    p1: (rect[0] + rect[2], rect[1] + rect[3]),
                    style,
                    filled: *filled,
                });
            }
            Op::Polygon { filled, pts } => {
                let style = Style {
                    fill: fill.clone(),
                    stroke: stroke.clone(),
                    penwidth,
                    pen,
                    gradient: if *filled && filled_gradient {
                        gradient.clone()
                    } else {
                        None
                    },
                };
                if pts.len() >= 2 {
                    out.push(Prim::Polygon {
                        pts: pts.clone(),
                        style,
                        filled: *filled,
                    });
                }
            }
            Op::Bezier { filled, pts } => {
                let style = Style {
                    fill: fill.clone(),
                    stroke: stroke.clone(),
                    penwidth,
                    pen,
                    gradient: if *filled && filled_gradient {
                        gradient.clone()
                    } else {
                        None
                    },
                };
                if pts.len() >= 4 {
                    out.push(Prim::Path {
                        pts: pts.clone(),
                        style,
                        filled: *filled,
                    });
                }
            }
            Op::Polyline { pts } => {
                if pts.len() >= 2 {
                    out.push(Prim::Polyline {
                        pts: pts.clone(),
                        style: Style {
                            fill: fill.clone(),
                            stroke: stroke.clone(),
                            penwidth,
                            pen,
                            gradient: None,
                        },
                    });
                }
            }
            Op::Text {
                pt,
                align,
                width,
                text,
            } => {
                let just = if *align < 0 {
                    'l'
                } else if *align > 0 {
                    'r'
                } else {
                    'n'
                };
                out.push(Prim::Text {
                    pos: *pt,
                    just,
                    text: text.clone(),
                    font: font.clone(),
                    fontsize: font.size,
                    color: stroke.clone(),
                    width: *width,
                    yoffset_centerline: 0.0,
                });
            }
            Op::Color {
                fill: is_fill,
                color,
            } => {
                let (paint, grad, is_grad) = xdot_color_value(graph, color, render);
                if *is_fill {
                    fill = paint;
                    gradient = grad;
                    filled_gradient = is_grad;
                } else if is_grad {
                    warn_stderr("gradient pen colors not yet supported.\n");
                } else {
                    stroke = paint;
                    gradient = None;
                    filled_gradient = false;
                }
            }
            Op::Style(style) => {
                pen = Pen::Solid;
                for w in parse_style(style).0 {
                    match w.text.as_str() {
                        "dashed" => pen = Pen::Dashed,
                        "dotted" => pen = Pen::Dotted,
                        "invis" | "invisible" => pen = Pen::None,
                        "solid" => pen = Pen::Solid,
                        "bold" => penwidth = PENWIDTH_BOLD,
                        _ => {}
                    }
                }
            }
            Op::Font { size, name } => {
                font.size = *size;
                font.name.clone_from(name);
            }
            Op::FontChar(_) => {}
            Op::Image { .. } => {
                if image_warn {
                    warn_stderr("Images unsupported in \"background\" attribute\n");
                    image_warn = false;
                }
            }
        }
    }
}
fn interpret_crnl(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') | Some('l') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}
fn preprocess_tooltip(graph: &Graph, s: &str) -> String {
    interpret_crnl(&text::preprocess_charset(graph, s))
}
fn drawing_id(graph: &Graph) -> Option<String> {
    let raw = graph
        .attr(&[], AttrCat::Graph, "id")
        .filter(|v| !v.is_empty())?;
    let ltext = if raw.contains("\\L") {
        root_label_text(graph)
    } else {
        None
    };
    Some(text::subst_obj_graph(
        &graph.name(),
        ltext.as_deref(),
        raw,
        true,
    ))
}
fn root_label_text(graph: &Graph) -> Option<String> {
    let raw = graph
        .attr(&[], AttrCat::Graph, "label")
        .filter(|l| !l.is_empty())?;
    let font = text::graph_font(graph);
    let mut quiet = html::HtmlDiag::new(false);
    Some(text::make_graph_label(graph, &font, raw, &mut quiet).text)
}
fn prefixed_obj_id(graph: &Graph, pfx: &str, seq: impl std::fmt::Display) -> String {
    match drawing_id(graph) {
        Some(gid) => format!("{gid}_{pfx}{seq}"),
        None => format!("{pfx}{seq}"),
    }
}
fn root_obj_id(graph: &Graph, label_text: Option<&str>) -> String {
    graph
        .attr(&[], AttrCat::Graph, "id")
        .filter(|v| !v.is_empty())
        .map(|v| text::subst_obj_graph(&graph.name(), label_text, v, true))
        .unwrap_or_else(|| "graph0".to_string())
}
fn group_class(kind: &str, cls: Option<&str>) -> String {
    match cls.filter(|c| !c.is_empty()) {
        Some(c) => format!("{kind} {c}"),
        None => kind.to_string(),
    }
}
fn root_label_side(graph: &Graph) -> u8 {
    const LABEL_AT_TOP: u8 = 1;
    const LABEL_AT_LEFT: u8 = 2;
    const LABEL_AT_RIGHT: u8 = 4;
    let mut bits = match graph.attr(&[], AttrCat::Graph, "labelloc") {
        Some(p) if p.starts_with('t') => LABEL_AT_TOP,
        _ => 0,
    };
    if let Some(just) = graph.attr(&[], AttrCat::Graph, "labeljust") {
        if just.starts_with('l') {
            bits |= LABEL_AT_LEFT;
        } else if just.starts_with('r') {
            bits |= LABEL_AT_RIGHT;
        }
    }
    bits
}
fn graph_label_prims(
    graph: &Graph,
    pos: Pt,
    dimen: Pt,
    out: &mut Vec<Prim>,
    render: &RenderContext,
) -> Option<String> {
    let font = text::graph_font(graph);
    let raw = graph
        .attr(&[], AttrCat::Graph, "label")
        .filter(|l| !l.is_empty())?;
    let mut quiet = html::HtmlDiag::new(false);
    let mut label = text::make_graph_label(graph, &font, raw, &mut quiet);
    label.pos = pos;
    label.dimen = dimen;
    label.set = true;
    let scheme = colorscheme_of(graph, render.colors);
    let subst = |v: &str| text::subst_obj_graph(&graph.name(), Some(&label.text), v, true);
    let gurl = graph
        .attr(&[], AttrCat::Graph, "href")
        .filter(|v| !v.is_empty())
        .or_else(|| {
            graph
                .attr(&[], AttrCat::Graph, "URL")
                .filter(|v| !v.is_empty())
        })
        .map(subst);
    let gtarget = graph
        .attr(&[], AttrCat::Graph, "target")
        .filter(|v| !v.is_empty())
        .map(subst);
    let gtooltip_attr = graph
        .attr(&[], AttrCat::Graph, "tooltip")
        .filter(|v| !v.is_empty());
    let gtooltip = gtooltip_attr
        .map(|t| subst(&preprocess_tooltip(graph, t)))
        .or_else(|| Some(label.text.clone()));
    let gobj_id = graph
        .attr(&[], AttrCat::Graph, "id")
        .filter(|v| !v.is_empty())
        .map(subst)
        .unwrap_or_else(|| "graph0".to_string());
    let ctx = HtmlAnchorCtx {
        obj_id: &gobj_id,
        obj_url: gurl,
        obj_target: gtarget,
        obj_tooltip: gtooltip,
        explicit_tooltip: gtooltip_attr.is_some(),
        subst: &subst,
        render,
    };
    out.push(Prim::Role(Role::GLabel));
    emit_plain_label(out, &label, &scheme, Some(&ctx));
    out.push(Prim::Role(Role::GDraw));
    Some(label.text)
}
#[derive(Clone, Copy)]
enum EmitTask {
    Node { id: NodeId, seq: usize },
    Edge { ei: usize, seq: usize },
}
#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
struct RenderedTask {
    prims: Vec<Prim>,
    anchors: usize,
    max_error: bool,
}
fn plan_emit_tasks(
    graph: &Graph,
    nodes: &[NodeRt],
    edges: &[EdgeRt],
    clip: (Pt, Pt),
    layer: Option<&layers::LayerSel<'_>>,
) -> Vec<EmitTask> {
    let mut tasks = Vec::new();
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (ei, ge) in graph.edges.iter().enumerate() {
        out_edges[ge.tail].push(ei);
    }
    for list in out_edges.iter_mut() {
        crate::common::sort::sort_by_key(&mut *list, &mut |&ei| (graph.edges[ei].head, ei));
    }
    let mut drawn = vec![false; nodes.len()];
    let live = graph.node_live();
    let node_in_box = |n: &NodeRt| -> bool {
        let (ll, ur) = (
            (n.coord.0 - n.lw, n.coord.1 - n.ht / 2.0),
            (n.coord.0 + n.rw, n.coord.1 + n.ht / 2.0),
        );
        clip.1.0 >= ll.0 && ur.0 >= clip.0.0 && clip.1.1 >= ll.1 && ur.1 >= clip.0.1
    };
    let node_on_layer = |id: NodeId| layer.is_none_or(|s| layers::node_in_layer(graph, id, s));
    let edge_on_layer = |ei: usize| layer.is_none_or(|s| layers::edge_in_layer(graph, ei, s));
    for id in 0..nodes.len() {
        if live[id] && !drawn[id] && node_in_box(&nodes[id]) {
            drawn[id] = true;
            if node_on_layer(id) {
                tasks.push(EmitTask::Node { id, seq: id + 1 });
            }
        }
        for &ei in &out_edges[id] {
            let ge = &graph.edges[ei];
            let head = ge.head;
            if live[head] && !drawn[head] && node_in_box(&nodes[head]) {
                drawn[head] = true;
                if node_on_layer(head) {
                    tasks.push(EmitTask::Node {
                        id: head,
                        seq: head + 1,
                    });
                }
            }
            if !edge_in_box(&edges[ei], clip) || !edge_on_layer(ei) {
                continue;
            }
            tasks.push(EmitTask::Edge { ei, seq: ei + 1 });
        }
    }
    tasks
}
fn emit_task_into(
    out: &mut Vec<Prim>,
    graph: &Graph,
    layout: &LayoutView<'_>,
    nodes: &[NodeRt],
    edges: &[EdgeRt],
    task: EmitTask,
    target: ImageTarget,
    pfx: &str,
    render: &RenderContext,
) {
    match task {
        EmitTask::Node { id, seq } => {
            emit_node(out, graph, layout, nodes, id, seq, target, pfx, render)
        }
        EmitTask::Edge { ei, seq } => {
            let ge = &graph.edges[ei];
            let title = edge_title(graph, ge);
            let comment = edge_comment(graph, ge);
            emit_edge(
                out, graph, layout, edges, ei, seq, title, comment, pfx, render,
            );
        }
    }
}
fn emit_parallel_allowed(graph: &Graph, task_count: usize) -> bool {
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    {
        task_count >= 32 && !setup_needs_serial(graph)
    }
    #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
    {
        let _ = (graph, task_count);
        false
    }
}
#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn shift_generated_anchors(prims: &mut [Prim], base: usize) {
    for prim in prims {
        match prim {
            Prim::Anchor {
                id,
                children,
                generated_anchor,
                ..
            } => {
                if *generated_anchor {
                    if let Some(existing) = id.as_mut()
                        && let Some((prefix, suffix)) = existing.rsplit_once('_')
                        && let Ok(local) = suffix.parse::<usize>()
                    {
                        *existing = format!("{prefix}_{}", base + local);
                    }
                    *generated_anchor = false;
                }
                shift_generated_anchors(children, base);
            }
            Prim::Group { children, .. } | Prim::Channel { children, .. } => {
                shift_generated_anchors(children, base);
            }
            _ => {}
        }
    }
}
fn emit_prefixed(
    graph: &Graph,
    layout: &LayoutView<'_>,
    nodes: &[NodeRt],
    edges: &[EdgeRt],
    clip: (Pt, Pt),
    bg: Option<&(Paint, Paint, Option<Gradient>)>,
    prefix: Vec<Prim>,
    target: ImageTarget,
    layer: Option<&layers::LayerSel<'_>>,
    render: &RenderContext,
) -> Vec<Prim> {
    let mut out: Vec<Prim> = Vec::new();
    let pfx = layer
        .and_then(layers::LayerSel::id_prefix)
        .unwrap_or_default();
    emit_background(&mut out, clip, bg.cloned());
    emit_xdot_background(graph, &mut out, bg, render);
    out.extend(prefix);
    let tasks = plan_emit_tasks(graph, nodes, edges, clip, layer);
    if !emit_parallel_allowed(graph, tasks.len()) {
        for task in tasks {
            emit_task_into(
                &mut out, graph, layout, nodes, edges, task, target, &pfx, render,
            );
        }
        return out;
    }
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    {
        let mut slots: Vec<Option<RenderedTask>> = (0..tasks.len()).map(|_| None).collect();
        let mut carried_engine = render.loadimage_engine();
        for (index, &task) in tasks.iter().enumerate() {
            let EmitTask::Node { id, .. } = task else {
                continue;
            };
            if nodes[id].image.is_none() {
                continue;
            }
            let ctx = render.fork(carried_engine);
            let mut prims = Vec::new();
            emit_task_into(
                &mut prims, graph, layout, nodes, edges, task, target, &pfx, &ctx,
            );
            carried_engine = ctx.loadimage_engine();
            slots[index] = Some(RenderedTask {
                prims,
                anchors: ctx.anchor_count(),
                max_error: ctx.max_error(),
            });
        }
        let rest: Vec<(usize, EmitTask)> = tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| {
                !matches!(task, EmitTask::Node { id, .. } if nodes[*id].image.is_some())
            })
            .map(|(index, &task)| (index, task))
            .collect();
        let rendered = crate::common::datapar::par_map_exact(&rest, |_, &(_, task)| {
            let ctx = render.fork(None);
            let mut prims = Vec::new();
            emit_task_into(
                &mut prims, graph, layout, nodes, edges, task, target, &pfx, &ctx,
            );
            RenderedTask {
                prims,
                anchors: ctx.anchor_count(),
                max_error: ctx.max_error(),
            }
        });
        for ((index, _), result) in rest.into_iter().zip(rendered) {
            slots[index] = Some(result);
        }
        let mut base = render.anchor_count();
        let mut max_error = false;
        for slot in slots {
            let mut result = slot.expect("every emission task is rendered");
            shift_generated_anchors(&mut result.prims, base);
            base += result.anchors;
            max_error |= result.max_error;
            out.extend(result.prims);
        }
        render.finish_emit_block(base, carried_engine, max_error);
    }
    out
}
fn emit_layer_pages(
    graph: &Graph,
    layout: &LayoutView<'_>,
    nodes: &[NodeRt],
    edges: &[EdgeRt],
    page: &PageInfo,
    bg: Option<&(Paint, Paint, Option<Gradient>)>,
    base_prefix: &[Prim],
    cluster_paths: &[Vec<usize>],
    cluster_draws: &[ClusterDraw],
    cluster_geoms: &[crate::cgraph::model::ClusterGeom],
    target: ImageTarget,
    boundary: &mut Option<String>,
    layers: &layers::Layers,
    plan: &layers::Plan,
    root_id: &str,
    render: &RenderContext,
) -> Vec<LayerPage> {
    let mut pages = Vec::with_capacity(plan.order.len());
    for &num in &plan.order {
        let sel = layers::LayerSel {
            layers,
            num: plan.num,
            layer_num: num,
        };
        let mut prefix = base_prefix.to_vec();
        emit_cluster_prefix(
            graph,
            layout,
            cluster_paths,
            cluster_draws,
            cluster_geoms,
            &mut prefix,
            boundary,
            Some(&sel),
            render,
        );
        let prims = emit_prefixed(
            graph,
            layout,
            nodes,
            edges,
            page.clip,
            bg,
            prefix,
            target,
            Some(&sel),
            render,
        );
        let mut graph_id = sel.id_prefix().unwrap_or_default();
        graph_id.push_str(&root_id);
        pages.push(LayerPage {
            id: layers.ids.get(num).cloned().unwrap_or_default(),
            num,
            graph_id,
            prims,
        });
    }
    pages
}
fn wrap_render_channel(prims: Vec<Prim>, channel: Option<RenderChannel>) -> Vec<Prim> {
    match channel {
        Some(ch) if !ch.is_default() => vec![Prim::Channel {
            opacity: ch.opacity,
            visible: ch.visible,
            children: prims,
        }],
        _ => prims,
    }
}

fn wrap_node_label_channel(prims: Vec<Prim>, channel: Option<RenderChannel>) -> Vec<Prim> {
    let Some(ch) = channel.filter(|c| !c.is_default()) else {
        return prims;
    };
    let mut out = Vec::with_capacity(prims.len());
    let mut pending: Vec<Prim> = Vec::new();
    let mut in_label = false;
    for prim in prims {
        match &prim {
            Prim::Role(Role::NLabel) if !in_label => {
                in_label = true;
                out.push(prim);
            }
            Prim::Role(Role::NDraw) if in_label => {
                out.extend(wrap_render_channel(std::mem::take(&mut pending), Some(ch)));
                out.push(prim);
                in_label = false;
            }
            _ if in_label => pending.push(prim),
            _ => out.push(prim),
        }
    }
    if !pending.is_empty() {
        out.extend(wrap_render_channel(pending, Some(ch)));
    }
    out
}

fn apply_layout_node_anchors(layout: &LayoutView<'_>, nodes: &mut [NodeRt]) {
    let compute = |id: usize| -> (Option<LabelAnchor>, Option<Pt>) {
        let label_anchor = layout.node_label_anchor(id);
        let xpos = layout
            .node_xlabel_anchor(id)
            .and_then(|a| a.fixed)
            .filter(|p| p.0.is_finite() && p.1.is_finite());
        (label_anchor, xpos)
    };
    let updates: Vec<(Option<LabelAnchor>, Option<Pt>)> = if nodes.len() >= 64 {
        crate::common::datapar::par_map_exact(&nodes, |id, _| compute(id))
    } else {
        (0..nodes.len()).map(compute).collect()
    };
    for (n, (label_anchor, xpos)) in nodes.iter_mut().zip(updates) {
        if let Some(anchor) = label_anchor {
            n.label_anchor = Some(anchor);
        }
        if let Some(pos) = xpos
            && let Some(xl) = n.xlabel.as_mut()
        {
            xl.pos = pos;
            xl.set = true;
        }
    }
}
fn apply_layout_edge_anchors(graph: &Graph, layout: &LayoutView<'_>, edges: &mut [EdgeRt]) {
    let _ = graph;
    #[derive(Clone, Copy, Default)]
    struct EdgeAnchorUpdate {
        label: Option<Pt>,
        xlabel: Option<Pt>,
        head: Option<Pt>,
        tail: Option<Pt>,
    }
    let compute = |ei: usize| -> EdgeAnchorUpdate {
        let e = &edges[ei];
        let has_anchor = layout.edge_label_anchor(ei).is_some()
            || layout.edge_xlabel_anchor(ei).is_some()
            || layout.head_label_anchor(ei).is_some()
            || layout.tail_label_anchor(ei).is_some();
        if !has_anchor {
            return EdgeAnchorUpdate::default();
        }
        let fallback = (!e.spl.is_empty()).then(|| crate::cgraph::model::Spline {
            list: e.spl.clone(),
            bb: Default::default(),
        });
        let published = layout.spline(ei);
        let spline = published
            .as_ref()
            .map(|s| s.as_spline())
            .or(fallback.as_ref());
        let resolve = |anchor: Option<LabelAnchor>| {
            anchor.and_then(|a| crate::layout::resolve_label_anchor(&a, spline))
        };
        EdgeAnchorUpdate {
            label: resolve(layout.edge_label_anchor(ei)),
            xlabel: resolve(layout.edge_xlabel_anchor(ei)),
            head: resolve(layout.head_label_anchor(ei)),
            tail: resolve(layout.tail_label_anchor(ei)),
        }
    };
    let updates: Vec<EdgeAnchorUpdate> = if edges.len() >= 64 {
        crate::common::datapar::par_map_exact(&edges, |ei, _| compute(ei))
    } else {
        (0..edges.len()).map(compute).collect()
    };
    for (ei, (e, update)) in edges.iter_mut().zip(updates).enumerate() {
        let _ = ei;
        if let Some(pos) = update.label
            && let Some(l) = e.label.as_mut()
        {
            l.pos = pos;
            l.set = true;
        }
        if let Some(pos) = update.xlabel
            && let Some(l) = e.xlabel.as_mut()
        {
            l.pos = pos;
            l.set = true;
        }
        if let Some(pos) = update.head
            && let Some(l) = e.head_label.as_mut()
        {
            l.pos = pos;
            l.set = true;
        }
        if let Some(pos) = update.tail
            && let Some(l) = e.tail_label.as_mut()
        {
            l.pos = pos;
            l.set = true;
        }
    }
}
fn emit_node(
    out: &mut Vec<Prim>,
    graph: &Graph,
    layout: &LayoutView<'_>,
    nodes: &[NodeRt],
    id: NodeId,
    seq: usize,
    image_target: ImageTarget,
    pfx: &str,
    render: &RenderContext,
) {
    let n = &nodes[id];
    out.push(Prim::Comment(graph.node_name(id).to_string()));
    if n.style.invisible {
        return;
    }
    let attrs = &graph.node(id).attrs;
    let subst = |v: &str| text::subst_obj_node(graph, id, v, Some(&n.label.text), true);
    let raw_id = attrs
        .get("id")
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| prefixed_obj_id(graph, "node", seq));
    let obj_id = subst(&format!("{pfx}{raw_id}"));
    let mut url = attrs
        .get("href")
        .filter(|v| !v.is_empty())
        .or_else(|| attrs.get("URL").filter(|v| !v.is_empty()))
        .map(|v| subst(v));
    let tooltip_attr = attrs.get("tooltip").filter(|v| !v.is_empty());
    let tooltip = tooltip_attr
        .map(|v| subst(&preprocess_tooltip(graph, v)))
        .or_else(|| Some(n.label.text.clone()));
    let target = attrs
        .get("target")
        .filter(|v| !v.is_empty())
        .map(|v| subst(v));
    if url.as_deref().is_some_and(|u| u.is_empty()) {
        url = None;
    }
    let ctx = HtmlAnchorCtx {
        obj_id: &obj_id,
        obj_url: url.clone(),
        obj_target: target.clone(),
        obj_tooltip: tooltip.clone(),
        explicit_tooltip: tooltip_attr.is_some(),
        subst: &subst,
        render,
    };
    let mut children = emit_node_prims(n, &graph.node_name(id), &ctx, image_target);
    if url.is_some() || tooltip_attr.is_some() {
        children = vec![Prim::Anchor {
            id: Some(obj_id.clone()),
            href: url,
            tooltip,
            target,
            map: Some(node_map_area(graph, id, n)),
            children,
            generated_anchor: false,
        }];
    }
    emit_node_xlabel(&mut children, n, &ctx);
    let label_channel = layout.node_label_channel(id);
    let children = wrap_node_label_channel(children, label_channel);
    let group = Prim::Group {
        id: obj_id,
        class: group_class("node", attrs.get("class")),
        title: Some(graph.node_name(id).to_string()),
        xdot: XdotTarget::Node(id),
        children,
    };
    let channel = layout.node_channel(id);
    out.extend(wrap_render_channel(vec![group], channel));
}
fn edge_title(graph: &Graph, e: &crate::cgraph::model::Edge) -> String {
    text::subst_obj_edge(graph, e, "\\E", None, true)
}
fn edge_comment(graph: &Graph, e: &crate::cgraph::model::Edge) -> String {
    let arrow = if matches!(graph.kind(), GraphKind::Digraph) {
        "->"
    } else {
        "--"
    };
    format!(
        "{}{}{}",
        graph.node_name(e.tail),
        arrow,
        graph.node_name(e.head)
    )
}
fn emit_edge(
    out: &mut Vec<Prim>,
    graph: &Graph,
    layout: &LayoutView<'_>,
    edges: &[EdgeRt],
    index: usize,
    _seq: usize,
    title: String,
    comment: String,
    pfx: &str,
    render: &RenderContext,
) {
    let e = &edges[index];
    let ge = &graph.edges[index];
    out.push(Prim::Comment(comment));
    if e.style.invisible {
        return;
    }
    let subst = |v: &str| {
        text::subst_obj_edge(
            graph,
            ge,
            v,
            e.label.as_ref().map(|l| l.text.as_str()),
            true,
        )
    };
    let raw_id = ge
        .attrs
        .get("id")
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| prefixed_obj_id(graph, "edge", index + 1));
    let obj_id = subst(&format!("{pfx}{raw_id}"));
    let st = edge_map_state(graph, e, ge);
    let ctx = HtmlAnchorCtx {
        obj_id: &obj_id,
        obj_url: st.obj_url.clone(),
        obj_target: st.obj_target.clone(),
        obj_tooltip: st.obj_tooltip.clone(),
        explicit_tooltip: st.explicit_tooltip,
        subst: &subst,
        render,
    };
    let (spline_prims, label_prims) = emit_edge_prims(e, &ctx, &st);
    let label_channel = layout.edge_label_channel(index);
    let label_prims = wrap_render_channel(label_prims, label_channel);
    let mut children = spline_prims;
    if st.obj_url.is_some() || st.explicit_tooltip {
        children = vec![Prim::Anchor {
            id: Some(obj_id.clone()),
            href: st.obj_url.clone(),
            tooltip: st.obj_tooltip.clone(),
            target: st.obj_target,
            map: Some(edge_map_area(e)),
            children,
            generated_anchor: false,
        }];
    }
    children.extend(label_prims);
    let group = Prim::Group {
        id: obj_id,
        class: group_class("edge", ge.attrs.get("class")),
        title: Some(title),
        xdot: XdotTarget::Edge(index),
        children,
    };
    let channel = layout.edge_channel(index);
    out.extend(wrap_render_channel(vec![group], channel));
}
#[cfg(test)]
mod spline_bb_tests {
    use super::spline_bb;
    use crate::rich::spline::Bezier;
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
#[cfg(test)]
mod pagination_clamp_tests {
    use super::{d2i_round, d2u_round};
    #[test]
    fn d2i_matches_c_clamping_and_nan_cast() {
        assert_eq!(d2i_round(f64::INFINITY), i32::MAX);
        assert_eq!(d2i_round(f64::NEG_INFINITY), i32::MIN);
        assert_eq!(d2i_round(f64::NAN), i32::MIN);
        assert_eq!(d2i_round(1.0e300), i32::MAX);
        assert_eq!(d2i_round(-1.0e300), i32::MIN);
        assert_eq!(d2i_round(0.5), 1);
        assert_eq!(d2i_round(-0.5), -1);
    }
    #[test]
    fn d2u_matches_c_clamping_and_nan_cast() {
        assert_eq!(d2u_round(f64::INFINITY), u32::MAX);
        assert_eq!(d2u_round(f64::NEG_INFINITY), 0);
        assert_eq!(d2u_round(f64::NAN), 0);
        assert_eq!(d2u_round(1.0e300), u32::MAX);
        assert_eq!(d2u_round(-0.5), 0);
        assert_eq!(d2u_round(2.5), 3);
    }
}
use crate::common::iter::IteratorExt as _;
#[cfg(test)]
mod rich_view_size_pins {
    #[test]
    fn node_and_edge_views_stay_small() {
        let node = std::mem::size_of::<super::NodeRt>();
        let edge = std::mem::size_of::<super::EdgeRt>();
        assert_eq!(
            node, 960,
            "NodeRt grew; keep the T-110 borrowed-view shrink"
        );
        assert_eq!(
            edge, 1160,
            "EdgeRt grew; keep the T-110 borrowed-view shrink"
        );
    }
}

#[cfg(test)]
mod rich_drawir_emission_parity {
    use super::{escape_xml, gradient_points, print_double_into};
    use drawing_ir::emit;

    fn rich_double(v: f64) -> Vec<u8> {
        let mut out = Vec::new();
        print_double_into(&mut out, v);
        out
    }

    fn shared_double(v: f64) -> Vec<u8> {
        let mut out = Vec::new();
        emit::print_double_into(&mut out, v);
        out
    }

    #[test]
    fn number_and_escape_primitives_are_identical_on_same_inputs() {
        for v in [
            0.0,
            -0.0,
            0.004,
            -0.004,
            0.005,
            72.0,
            1.0 / 3.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(rich_double(v), shared_double(v), "value {v}");
        }

        for text in [
            "plain", "a & b", "&amp;", "x-y", "a  b", "q\"z", "a\nb", "<>",
        ] {
            for (raw, dash, nbsp) in [
                (false, false, false),
                (false, true, true),
                (true, true, true),
                (true, false, false),
            ] {
                let mut rich = Vec::new();
                escape_xml(&mut rich, text, raw, dash, nbsp);
                let mut shared = Vec::new();
                emit::escape_xml(
                    &mut shared,
                    text,
                    emit::XmlEscapeOptions::graphviz(raw, dash, nbsp),
                );
                assert_eq!(rich, shared, "text {text:?} flags {raw}/{dash}/{nbsp}");
            }
        }
    }

    #[test]
    fn gradient_geometry_and_anchors_are_shared() {
        let pts = [(0.0, 0.0), (100.0, 50.0)];
        for angle in [0.0, 0.5, std::f64::consts::FRAC_PI_2] {
            assert_eq!(
                gradient_points(&pts, angle),
                emit::linear_gradient_endpoints(&pts, angle)
            );
        }
        assert_eq!(
            super::radial_gradient_focus_for_test(0),
            emit::radial_gradient_focus(0)
        );
        assert_eq!(
            super::radial_gradient_focus_for_test(90),
            emit::radial_gradient_focus(90)
        );
        for just in ['l', 'r', 'c', '?'] {
            let mut rich = Vec::new();
            rich.extend_from_slice(emit::anchor_from_justification(just).as_bytes());
            let mut shared = Vec::new();
            shared.extend_from_slice(super::anchor_token_for_test(just).as_bytes());
            assert_eq!(rich, shared);
        }
    }
}
