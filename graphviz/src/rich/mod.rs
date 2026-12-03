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

#![allow(clippy::disallowed_macros, reason = "svg anchor diagnostics warnings, C warn_stderr parity")]

pub mod color;
pub mod color_names;
pub mod layers;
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
use crate::render::fmt::{fmt_f_into, fmt_g};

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
/// C: `POINTS_PER_INCH` (const.h) — the render-side inch→point scale
/// (`init_gvc`'s margin parse, emit.c:3234-3236).
pub const POINTS_PER_INCH: f64 = 72.0;
/// C: the SVG device's `default dpi` (gvrender_core_svg.c:816-822) —
/// `init_job_dpi`'s GVRENDER_PLUGIN arm (emit.c:3346-3347), which is the arm
/// `-Tsvg` takes (gvrender.c:95).  A graph `dpi`/`resolution` value > 0
/// replaces it (`init_job_dpi`).
pub const DEFAULT_DPI: f64 = 72.0;
/// C: the SVG device's `default margin - points` (gvrender_core_svg.c:816-
/// 822) — `init_job_margin`'s GVRENDER_PLUGIN arm (emit.c:3320).
pub const SVG_DEFAULT_MARGIN: Pt = (0.0, 0.0);

/// C: `gvcolor_t` after `gvrender_resolve_color`.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    /// `COLOR_STRING`: printed verbatim (`transparent` → `none`).
    Str(std::borrow::Cow<'static, str>),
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

/// C: `obj_state_t`'s gradient slots (`gvrender_set_gradient_vals`,
/// gvrender.c:1090-1095): the second stop, the `gradientangle` and the
/// fraction `findStopColor` derived.  The first stop is the object's
/// `fillcolor`, i.e. [`Style::fill`]; carrying this record is what turns a
/// `FILL` into a `GRADIENT`/`RGRADIENT` (const.h:222-224).
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// `style.radial` — `RGRADIENT` when true, `GRADIENT` otherwise
    pub radial: bool,
    /// `obj->stopcolor`
    pub stop: Paint,
    /// `obj->gradient_angle` (degrees, already through `late_int`)
    pub angle: i32,
    /// `obj->gradient_frac` (0 = no fraction in the color list)
    pub frac: f64,
}

/// C: the drawable parts of `obj_state_t` a primitive carries.
#[derive(Clone, Debug, Default)]
pub struct Style {
    pub fill: Paint,
    pub stroke: Paint,
    pub penwidth: f64,
    pub pen: Pen,
    /// `None` = a flat fill (or no fill at all)
    pub gradient: Option<Gradient>,
}

impl Style {
    /// The style a shape is drawn with: fill only counts when `filled`.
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

/// C: `emit_state_t` (gvcjob.h:173-176) — which xdot buffer the walk is
/// filling.  `Prim::Role` switches the collector's current buffer; no other
/// device sees these (C's xdot buffers belong to `gvrender_core_dot.c`).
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

/// The graph object a `Prim::Group` paints, for the xdot collector
/// (`-Txdot`/`-Tjson`).  `Cluster` indexes the flat preorder row the cluster
/// pass emits (the same index `graph.subgraph(path)` resolves).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum XdotTarget {
    Graph,
    Cluster(usize),
    Node(usize),
    Edge(usize),
}

/// One display-list item, in graph coordinates (y up).
#[derive(Clone, Debug)]
pub enum Prim {
    /// A renderer comment (`gvrender_comment`).
    Comment(String),
    /// A switch of the xdot draw buffer (C's `obj->emit_state`).  No bytes
    /// for any device except the xdot collector.
    Role(Role),
    /// The cluster's position in `emit_clusters`' `EMIT_CLUSTERS_LAST` walk
    /// (emit.c:3789-3791 recurses into the sub-clusters BEFORE painting the
    /// cluster, so that order is a post-order).  The display list keeps the
    /// svg pre-order; the map devices sort the cluster groups by this rank.
    /// No bytes for any device.
    ClusterRank(usize),
    /// C: `gvrender_set_style` (`obj->rawstyle`) for the draws that follow
    /// until the next switch — the html table's `defaultlinestyle`
    /// (htmltable.c:780) and `doBorder`'s dashed/dotted words (:267-269).
    /// No bytes for any device except the xdot collector.
    RawStyle(Vec<String>),
    /// The inputs of the node's `obj->rawstyle`: `checkStyle`'s
    /// `isBox`/`isEllipse` tests (shapes.c:422-440) decide whether
    /// `striped`/`wedged` were consumed by the shape, and `styled` is false
    /// for the gencodes that install no filtered list at all
    /// (`point_gencode` sets `point_style`, `epsf_gencode` sets nothing —
    /// neither prints an `S` word).  No other device sees this marker.
    NodeShape {
        is_box: bool,
        is_ellipse: bool,
        styled: bool,
    },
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
    Path {
        pts: Vec<Pt>,
        style: Style,
        /// `svg_bezier`'s `filled` — `rounded_draw`/`cylinder_draw` pass the
        /// shape's fill on (shapes.c:660/:4217); edge splines always pass 0.
        filled: bool,
    },
    /// `core_loadimage_svg` (gvloadimage_core.c:60-88): the user-shape
    /// image, placed by `gvrender_usershape` (gvrender.c:670-799).  The
    /// rect is the graph-unit box C computes; the writer negates `ur.1`
    /// like every other primitive.
    Image { name: String, ll: Pt, ur: Pt },
    /// a writer's own text line (`epsf_gencode`'s PostScript translate,
    /// shapes.c:4018-4021 — `fprintf(job->output_file, …)` bypasses every
    /// renderer, so the bytes land verbatim in any format)
    Raw(String),
    /// `svg_textspan`; `pos` already includes `yoffset_centerline`.
    Text {
        pos: Pt,
        just: char,
        text: String,
        font: Font,
        fontsize: f64,
        color: Paint,
        /// `span->size.x` — the advance width the xdot `T` op prints and no
        /// other device reads.
        width: f64,
        /// span->yoffset_centerline -- the value already added into pos;
        /// the writers whose core does not add it (tk, fig, pic, pov)
        /// subtract it again.  0.1 * fontsize for a plain label, a flat 1
        /// for an html table item (htmltable.c:178-181).
        yoffset_centerline: f64,
    },
    /// `svg_begin_node`/`svg_begin_edge`/… with its `<title>`.
    Group {
        id: String,
        /// `svg_print_id_class`'s class spelling (gvrender_core_svg.c:98-114):
        /// the object kind, then `agget(obj, "class")` when non-empty
        class: String,
        title: Option<String>,
        /// the object this group paints (the xdot collector's current target)
        xdot: XdotTarget,
        children: Vec<Prim>,
    },
    /// `emit_html_label`'s `allocObj`/`freeObj` (htmltable.c:676-731): the
    /// pushed `obj_state_t` inherits the object but *not* its `id`, so every
    /// primitive an HTML label draws sees `obj->id == NULL` — a gradient
    /// `<defs>` there loses the object prefix (`l_0`, not `node1_l_0`).
    /// The markers emit no bytes; the writer keeps the id stack.
    PushObjId,
    PopObjId,
    /// emit_graph's gvrender_end_anchor (emit.c:3664-3665): the root anchor
    /// opened before emit_background wraps the canvas box AND the root graph
    /// label, then closes before emit_view's clusters.  The writer emits the
    /// close bytes only when the root carries a URL/tooltip; the open rides
    /// the page header (RichResult::graph_map).
    CloseGraphAnchor,
    /// `svg_begin_anchor`/`svg_end_anchor` (gvrender_core_svg.c:401-433):
    /// the map-data wrapper an object with a URL/tooltip gets.  Each `None`
    /// attribute omits its spelling; `id` carries the `a_` prefix's payload.
    Anchor {
        id: Option<String>,
        href: Option<String>,
        tooltip: Option<String>,
        target: Option<String>,
        /// the clickable region the map devices print (see [`MapArea`]) —
        /// built by `emit_begin_node`/`emit_begin_edge`/`emit_clusters`; the
        /// html table's inner anchors inherit a NULL map (htmltable.c:684-713
        /// copies the object but not `url_map_*`), so they carry `None`.
        map: Option<MapArea>,
        children: Vec<Prim>,
    },
}

/// C: `map_shape_t` (gvcjob.h) — the shape of a clickable region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapShape {
    Rectangle,
    Circle,
    Polygon,
}

/// C: `obj->url_map_shape` + `url_map_p`/`url_map_n`: one clickable region in
/// graph units, before `gvrender_ptf_A` (emit.c:342-365, :640-664).
#[derive(Clone, Debug)]
pub struct MapGeom {
    pub shape: MapShape,
    pub points: Vec<Pt>,
}

/// The two regions C builds for one object: the polygon-capable one
/// (`GVRENDER_DOES_MAP_POLYGON`: cmap, cmapx, imap) and the rectangle a device
/// without polygon support falls back to (ismap, cmapx_np, imap_np).  `rect`
/// is `None` for edges — `emit_begin_edge` only builds a map when polygons
/// are supported (emit.c:2849-2873), so those devices print no edge area.
#[derive(Clone, Debug)]
pub struct MapArea {
    pub poly: Vec<MapGeom>,
    pub rect: Option<(Pt, Pt)>,
    /// C opens a node's and a cluster's anchor at the END of their gencode
    /// when the device sets `EMIT_CLUSTERS_LAST` (shapes.c:2935-2940,
    /// emit.c:3923-3932) — every map device does — so their region prints
    /// after anything the label's own anchors emitted.  An edge's anchor
    /// opens up front (emit.c:2876-2878) and the html table's opens where
    /// the table draws (htmltable.c:404-411), so those print first.
    pub last: bool,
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
    /// `job->pageBox` in graph units (setup_page, emit.c:1541-1545): the map
    /// device's page region, printed at `map_end_page` when the root carries
    /// a URL/tooltip.
    pub page_box: (Pt, Pt),
    /// `job->dpi` — the device's default dpi (init_job_dpi, emit.c:3336-3353).
    /// `scale` is `zoom * dpi / 72`, so this stays available when the
    /// zoom is 0 (a `viewport` override) and the ratio would not be.
    pub dpi: f64,
    /// `job->zoom` — the `size` attribute's fit factor (init_job_viewport,
    /// emit.c:3376-3386); 1 when no scale applies.  The page is `view` =
    /// zoom × the graph-units page box; the geometry stays in graph units
    /// and the group transform carries the scale (probed: `size="1,1"` on a
    /// 62×116pt drawing prints a 38×72pt page and `scale(0.62069 0.62069)`,
    /// with the translate unchanged).
    pub zoom: f64,
    /// `job->scale` — `zoom × dpi / 72` (emit.c:3672-3673); the svg core
    /// prints it twice inside `scale(%g %g)`.
    pub scale: f64,
    /// `job->canvasBox.LL` (init_job_pagination, emit.c:1290) in graph
    /// units — the margin plus any centering.  `setup_page`'s translate
    /// reads it, and the arm it takes depends on `GVRENDER_Y_GOES_DOWN`:
    /// `translation` is the Y-down form the SVG family uses, while a device
    /// without the flag (pic, pov) gets `translation_for(false)`.
    pub canvas_ll: Pt,
    /// `job->rotation` — 90 under `rotate=90`/`orientation=l`/`landscape`
    /// (the svg core prints `rotate(-job->rotation)`, swaps the page axes,
    /// and the translate takes the rotated branch `-clip.UR`; probed: a
    /// 62×116pt drawing prints a 116×62pt page and
    /// `rotate(-90) translate(-58 112)`).
    pub rotation: i32,
}

impl PageInfo {
    /// `setup_page`'s translate for a device that does (or does not)
    /// declare `GVRENDER_Y_GOES_DOWN` (emit.c:1566-1582).  `translation` is
    /// the Y-down form; the other arm flips the y term from `-clip.UR` to
    /// `-clip.LL` (and, rotated, x from `-clip.UR` to `-clip.LL`).
    pub fn translation_for(&self, y_down: bool) -> Pt {
        if y_down {
            return self.translation;
        }
        // C's rotated branch (emit.c:1567-1573) tests the flag only on x:
        // y stays at -clip.UR.y - canvasBox.LL.y / zoom, the same value the
        // Y-down form carries.  The unrotated branch (emit.c:1576-1582)
        // tests it only on y.
        if self.rotation != 0 {
            return (
                self.canvas_ll.0 / self.zoom - self.clip.0 .0,
                self.translation.1,
            );
        }
        (
            self.translation.0,
            self.canvas_ll.1 / self.zoom - self.clip.0 .1,
        )
    }

    /// `gvrender_ptf_A` (gvrender.c:154-173): the device transform a
    /// renderer without `GVRENDER_DOES_TRANSFORM` sees.  `devscale` is
    /// dpi/72 with y negated under `Y_GOES_DOWN`, and `zoom` scales both.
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

/// One layer's page: what `emit_page` builds inside a single
/// `gvrender_begin_layer`/`gvrender_end_layer` pair (emit.c:3711-3718).
///
/// Only devices with `GVDEVICE_DOES_LAYERS` ever see more than one; every
/// other format renders `RichResult::prims` alone, exactly as C does after
/// `firstlayer` collapses the walk to one page.
#[derive(Clone, Debug)]
pub struct LayerPage {
    /// `layerIDs[layerNum]` — the `<g id="…" class="layer">` name
    pub id: String,
    /// `job->layerNum`, 1-based
    pub num: usize,
    /// the page group's id: `getObjId(root)` with `layerPagePrefix` in front
    /// on every layer past the first (`b_graph0`)
    pub graph_id: String,
    pub prims: Vec<Prim>,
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
    /// A CONTINUE-class error diagnostic fired during the render-side label
    /// work (the html fatal arm): the bytes printed, the output still writes,
    /// and the CLI's exit folds to 1 (DEV-009; cmd/dot/dot.c:74,81).
    pub error_seen: bool,
    /// The root graph's map data (initObjMapData on the graph): the anchor
    /// `to_svg_compat` wraps the page prims in.
    pub graph_map: Option<(String, Option<String>, Option<String>, Option<String>)>,
    /// getObjId on the root graph — the explicit `id` attribute, else
    /// `graph<AGSEQ>`.  The page group and the anchor's `a_` group both
    /// carry it (emit.c:219-247, gvrender_core_svg.c:98-114).
    pub graph_id: String,
    /// the root's `class` attribute, appended to the page group's
    /// `class="graph"` (svg_print_id_class, gvrender_core_svg.c:98-114)
    pub graph_class: Option<String>,
    pub prims: Vec<Prim>,
    /// Every layer's page, in walk order.  One entry for an ordinary job; two
    /// or more only when the device declares `GVDEVICE_DOES_LAYERS`; empty
    /// when `layers` tokenises to nothing and C emits no page at all.
    pub layers: Vec<LayerPage>,
    /// `job->numLayers` — the `n` in pov's `begin_layer: <id>, i/n` and the
    /// bound the object filters compare against.
    pub layer_total: usize,
}

impl RichResult {
    /// The `fprintf(job->output_file, …)` lines of the walk, in emit order
    /// (today `epsf_gencode`'s PostScript translate).  C writes them during
    /// the walk, so on the devices whose graph text lands at `end_job` they
    /// precede the body; the group/anchor nesting only affects the SVG
    /// stream, not the order.
    pub fn raw_lines(&self) -> Vec<String> {
        fn walk(prims: &[Prim], out: &mut Vec<String>) {
            for p in prims {
                match p {
                    Prim::Raw(text) => out.push(text.clone()),
                    Prim::Group { children, .. } | Prim::Anchor { children, .. } => {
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

    /// `RichResult::to_svg_compat` — the compat projection: the bytes
    /// `gvrender_core_svg.c` writes.
    ///
    /// Signature note (brief: `-> Vec<u8>`): this takes the caller's writer
    /// and returns `io::Result<()>` so `render_svg` streams into `-o` files
    /// and stdout exactly like the C device, without an intermediate buffer.
    /// The assembly itself is infallible ([`Self::write_svg`]); the only
    /// failure is the writer's.
    pub fn to_svg_compat(&self, w: &mut dyn io::Write, inline: bool) -> io::Result<()> {
        // P24: an unported feature met during the pipeline fails loudly
        // before any byte is written
        if let Some(why) = &self.boundary {
            return Err(io::Error::other(why.clone()));
        }
        let mut out: Vec<u8> = Vec::new();
        self.write_svg(&mut out, inline);
        w.write_all(&out)
    }

    /// The byte assembly, exposed for the tests.
    fn write_svg(&self, out: &mut Vec<u8>, inline: bool) {
        // svg_begin_job: FORMAT_SVG_INLINE skips the standalone header
        // (emit_standalone_headers, gvrender_core_svg.c:61-63, :225-234)
        if !inline {
            out.extend_from_slice(b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n");
            if let Some(sheet) = &self.stylesheet {
                out.extend_from_slice(b"<?xml-stylesheet href=\"");
                push_model_bytes(out, sheet);
                out.extend_from_slice(b"\" type=\"text/css\"?>\n");
            }
            out.extend_from_slice(
                b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\"\n \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n",
            );
        }
        out.extend_from_slice(b"<!-- Generated by graphviz version ");
        out.extend_from_slice(crate::VERSION.as_bytes());
        out.extend_from_slice(b" (");
        out.extend_from_slice(crate::BUILD_DATE.as_bytes());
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
        if inline {
            // no namespace attributes: the HTML parser supplies them
            // (gvrender_core_svg.c:271-279)
            out.extend_from_slice(b"\">\n");
        } else {
            out.extend_from_slice(
                b"\" xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">\n",
            );
        }
        // gvrender_begin_layer/end_layer (emit.c:3711-3718): a device with
        // GVDEVICE_DOES_LAYERS wraps each page in
        // `<g id="<layer>" class="layer">` when it walks more than one
        // (svg_begin_layer, gvrender_core_svg.c:290-305)
        let multi = self.layers.len() > 1;
        for layer in &self.layers {
            if multi {
                out.extend_from_slice(b"<g id=\"");
                escape_xml(out, &layer.id, false, true, true);
                out.extend_from_slice(b"\" class=\"layer\">\n");
            }
            // svg_begin_node's `idx` (gvrender_core_svg.c:355-364): on a
            // layer past the first every node group's id gains `_<layer>` on
            // top of the layerPagePrefix it already carries.  The FIRST layer
            // never gets it, even when the device wraps it.
            let idx = (layer.num > 1).then_some(layer.id.as_str());
            self.write_page(out, &layer.graph_id, &layer.prims, idx);
            if multi {
                out.extend_from_slice(b"</g>\n");
            }
        }
        out.extend_from_slice(b"</svg>\n");
    }

    /// `emit_begin_page` + the page's objects + `emit_end_page`
    /// (emit.c:3595-3665): one `<g class="graph">` group, closed before the
    /// next layer opens.
    fn write_page(
        &self,
        out: &mut Vec<u8>,
        graph_id: &str,
        prims: &[Prim],
        layer_idx: Option<&str>,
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
            format!("{} {}", fmt_g(self.page.scale, 6), fmt_g(self.page.scale, 6)).as_bytes(),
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
        // gvrender_begin_anchor uses `obj->id`, i.e. the PAGE's id — on a
        // layer past the first that is the prefixed `b_graph0`, so the
        // anchor reads `a_b_graph0` (emit.c:3607-3612, :3648-3665)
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
        // C's gradient counters are file-scope statics; the thread-local
        // mirror continues them across graphs exactly as the reference does
        let mut st = SvgState {
            obj_id: Some(graph_id.to_string()),
            rotation: self.page.rotation,
            layer_idx: layer_idx.map(str::to_string),
            ..SvgState::default()
        };
        for prim in prims {
            // emit_graph's anchor closes after the background AND the root
            // graph label (emit.c:3664-3665); the marker rides the prefix
            if matches!(prim, Prim::CloseGraphAnchor) {
                if self.graph_map.is_some() {
                    out.extend_from_slice(b"</a>\n</g>\n");
                }
                continue;
            }
            // every top-level primitive draws inside `<g id="graph0">`
            write_prim(out, prim, &mut st);
        }
        out.extend_from_slice(b"</g>\n");
    }
}

/// C: `job->common->info[2]` — the reference build's date stamp.
///

// ------------------------------------------------------------- byte writers

/// C: `gvprintdouble` (gvdevice.c:514-526) — `0` inside ±0.005, else
/// `%.02f` into a **50-byte buffer** with trailing zeros trimmed
/// (`gv_trim_zeros`).  Writes straight into the page buffer: every SVG
/// coordinate and pen width reaches its output through here, so the trim
/// runs in place on the bytes [`fmt_f_into`] appended and no
/// per-coordinate `String` is built.  Byte-identical to a `String`-returning
/// form (same prefix arithmetic on the same digits).
///
/// The buffer cap is observable: `snprintf(buf, 50, …)` keeps at most 49
/// bytes, so a value whose `%.02f` rendering is longer truncates — and a
/// truncation that cuts *inside* the two-digit fraction then trips
/// `gv_trim_zeros`' live assert (gvdevice.c:500, SIGABRT in the reference,
/// probed at `margin="1e45"`/`"1e46"`; 0 stdout bytes — the header dies in
/// the stdio buffer).  The port transcribes all three regimes: fits, the
/// INVARIANT abort with the C anchor (DEV-009 crash-for-crash class, rc
/// 101 vs C's 134), and the dot-less 49-byte truncation.
pub(crate) fn print_double_into(out: &mut Vec<u8>, v: f64) {
    if v > -0.005 && v < 0.005 {
        out.push(b'0');
        return;
    }
    let start = out.len();
    fmt_f_into(out, v, 2);
    // snprintf's 49-byte payload cap
    let len = (out.len() - start).min(49);
    out.truncate(start + len);
    // C: `gv_trim_zeros` (gvdevice.c:488-511) — strrchr(buf, '.'); absent
    // → the whole string (the truncated regime); else exactly two digits
    // must follow, and ".00" trims to the integer part, ".x0" to one digit
    let written = &out[start..];
    let kept = match written.iter().rposition(|b| *b == b'.') {
        None => len,
        Some(dot) => {
            if written.len() - dot - 1 != 2 {
                panic!(
                    "gvdevice.c:500: gv_trim_zeros: Assertion `isdigit((int)dotp[1]) && \
                     isdigit((int)dotp[2]) && dotp[3] == '\\0'' failed — snprintf(50) \
                     truncated inside the %.02f fraction"
                );
            }
            if written[dot + 2] == b'0' {
                if written[dot + 1] == b'0' {
                    dot
                } else {
                    dot + 2
                }
            } else {
                len
            }
        }
    };
    out.truncate(start + kept);
}

/// C: `svg_comment`.
fn write_comment(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(b"<!-- ");
    escape_xml(out, s, false, true, true);
    out.extend_from_slice(b" -->\n");
}

/// The P13 byte projection (`cgraph::write`'s `put`) appended straight to
/// `out`: the model holds one char per input byte, so every model string is
/// written back one byte per char — no intermediate `Vec`.
fn push_model_bytes(out: &mut Vec<u8>, s: &str) {
    out.extend(s.chars().map(|c| {
        debug_assert!(
            c as u32 <= 0xFF,
            "model holds a char above U+00FF: non-Latin-1 projection"
        );
        c as u8
    }));
}

/// C: `gv_xml_escape` with the given flags.  Walks the model chars and
/// projects P13 one char at a time; the retired form materialized the whole
/// projected byte string just to scan it — one heap block per attribute and
/// text span.  The entity lookahead reads the `&str` tail from the `'&'`'s
/// byte offset: an entity's bytes are all ASCII (one UTF-8 byte each, same
/// offsets), and a non-ASCII model char terminates the scan identically
/// under either encoding, so the verdicts match the projected-byte form
/// exactly.
pub(crate) fn escape_xml(out: &mut Vec<u8>, s: &str, raw: bool, dash: bool, nbsp: bool) {
    let mut previous = 0u8;
    for (i, ch) in s.char_indices() {
        debug_assert!(
            ch as u32 <= 0xFF,
            "model holds a char above U+00FF: non-Latin-1 projection"
        );
        let c = ch as u8;
        match c {
            b'&' => {
                if raw || !xml_isentity(&s.as_bytes()[i..]) {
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

/// C: `svg_grstyle` (gvrender_core_svg.c:165-213).  A gradient fill names
/// the `<defs>` block [`write_grad_defs`] emitted just before the element
/// (`url(#<obj>_l_<n>)`); a flat one prints its fill color.
fn grstyle(
    out: &mut Vec<u8>,
    style: &Style,
    filled: bool,
    obj_id: Option<&str>,
    gid: Option<u64>,
) {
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
    // C: `!(fabs(obj->penwidth - PENWIDTH_NORMAL) < 0.005)`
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

thread_local! {
    /// C's `static int gradId`/`rgradId` (gvrender_core_svg.c:583/620):
    /// file-scope counters that survive the job, so a second graph in the
    /// same process continues the numbering (`node1_l_1`).
    static GRAD_IDS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
}

/// The svg writer's mutable state: C's `job->obj->id` (plus the `obj_state_t`
/// stack the html label pushes) and the gradient id counters (taken from the
/// C statics' thread-local mirror).
#[derive(Default)]
struct SvgState {
    obj_id: Option<String>,
    obj_stack: Vec<Option<String>>,
    /// `job->rotation` — the image writer's rotated branch
    /// (gvloadimage_core.c:68-79) is the only primitive that reads it
    rotation: i32,
    /// `job->layerNum > 1` — `svg_begin_node`'s `idx`
    /// (gvrender_core_svg.c:355-364): a node's `<g id>` gains `_<layer>`
    /// on every layer past the first.  Only nodes: `svg_begin_edge` and
    /// `svg_begin_cluster` pass NULL.
    layer_idx: Option<String>,
}

impl SvgState {
    fn next_linear(&mut self) -> u64 {
        GRAD_IDS.with(|c| {
            let v = c.get();
            c.set((v.0 + 1, v.1));
            v.0
        })
    }

    fn next_radial(&mut self) -> u64 {
        GRAD_IDS.with(|c| {
            let v = c.get();
            c.set((v.0, v.1 + 1));
            v.1
        })
    }

    /// `gvrender_begin_node`/`begin_cluster`: the object's id for everything
    /// drawn inside its `<g>`.
    fn enter(&mut self, id: &str) {
        self.obj_stack.push(self.obj_id.take());
        self.obj_id = Some(id.to_string());
    }

    fn leave(&mut self) {
        self.obj_id = self.obj_stack.pop().flatten();
    }
}

/// `gvputs_xml(obj->id)` followed by the `'_'` separator the gradient ids
/// carry (`svg_gradstyle`/`svg_grstyle`): nothing at all for a NULL id.
fn print_obj_id(out: &mut Vec<u8>, obj_id: Option<&str>) {
    if let Some(id) = obj_id {
        escape_xml(out, id, false, true, true);
        out.push(b'_');
    }
}

/// C: `svg_print_gradient_color` (gvrender_core_svg.c:147-163) — the color
/// spelling inside a `<stop>`.  Unlike `svg_print_paint`, `transparent`
/// becomes `black` rather than `none`.
fn print_gradient_color(out: &mut Vec<u8>, color: &Paint) {
    match color {
        Paint::Str(s) => out.extend_from_slice(if *s == "transparent" {
            b"black".as_slice()
        } else {
            s.as_bytes()
        }),
        Paint::Rgba(c) => out.extend_from_slice(
            format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]).as_bytes(),
        ),
    }
}

/// C: `svg_print_stop` (gvrender_core_svg.c:559-579).  The offsets are
/// printed `%.03f` except at the two ends (within 0.0005), which collapse to
/// `0`/`1`.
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

/// C: `get_gradient_points` (utils.c:1446-1493) with `flags = 0` — the svg
/// core's left-hand coordinate system.  `A` is the point array the shape
/// itself is drawn from; a two-point array is an ellipse's centre/corner
/// pair, anything longer takes the extremes of its points.
fn gradient_points(a: &[Pt], angle: f64) -> (Pt, Pt) {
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
    let half_x = max.0 - center.0;
    let sina = angle.sin();
    let cosa = angle.cos();
    (
        (
            center.0 - half_x * cosa,
            -center.1 + (max.1 - center.1) * sina,
        ),
        (
            center.0 + half_x * cosa,
            -center.1 - (center.1 - min.1) * sina,
        ),
    )
}

/// The `<defs>` block a gradient-filled element emits before itself
/// (`svg_gradstyle`/`svg_rgradstyle`), or `None` for a flat fill.  `pts` is
/// the shape's own point array: C computes the linear gradient line from the
/// very points it then prints.
fn write_grad_defs(
    out: &mut Vec<u8>,
    style: &Style,
    filled: bool,
    obj_id: Option<&str>,
    st: &mut SvgState,
    pts: &[Pt],
) -> Option<u64> {
    let g = style.gradient.as_ref()?;
    if !filled {
        return None;
    }
    if g.radial {
        Some(write_rgrad_defs(out, g, &style.fill, obj_id, st))
    } else {
        Some(write_lin_defs(out, g, &style.fill, obj_id, st, pts))
    }
}

/// C: `svg_gradstyle` (gvrender_core_svg.c:581-615).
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
    // C: `gradient_frac > 0` shifts both stops around the fraction
    print_stop(
        out,
        if g.frac > 0.0 { g.frac - 0.001 } else { 0.0 },
        fill,
    );
    print_stop(out, if g.frac > 0.0 { g.frac } else { 1.0 }, &g.stop);
    out.extend_from_slice(b"</linearGradient>\n</defs>\n");
    id
}

/// C: `svg_rgradstyle` (gvrender_core_svg.c:617-646) — the focus point
/// turns with the angle, in whole percent.
fn write_rgrad_defs(
    out: &mut Vec<u8>,
    g: &Gradient,
    fill: &Paint,
    obj_id: Option<&str>,
    st: &mut SvgState,
) -> u64 {
    let id = st.next_radial();
    let (ifx, ify) = if g.angle == 0 {
        (50.0, 50.0)
    } else {
        let angle = g.angle as f64 * std::f64::consts::PI / 180.0;
        (
            (50.0 * (1.0 + angle.cos())).round(),
            (50.0 * (1.0 - angle.sin())).round(),
        )
    };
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
                fmt_f_into(out, c[3] as f64 / 255.0, 6);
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
        print_double_into(out, p.0);
        out.push(b',');
        print_double_into(out, -p.1);
        c = if i == 0 { b'C' } else { b' ' };
    }
}

/// C: `svg_textspan`'s decoration and baseline flags (gvrender_core_svg.c).
/// `HTML_UL`/`HTML_OL`/`HTML_S` join into one `text-decoration` value.
fn write_text_decoration(out: &mut Vec<u8>, flags: u32) {
    use crate::common::textspan::{HTML_S, HTML_SUB, HTML_SUP, HTML_OL, HTML_UL};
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

/// Writes one primitive (recursively for groups).  `st` carries C's
/// `job->obj->id` at this point in the emit walk — the gradient `<defs>` and
/// its `url(#...)` both carry it — plus the file-scope gradient counters.
fn write_prim(out: &mut Vec<u8>, prim: &Prim, st: &mut SvgState) {
    match prim {
        Prim::Comment(s) => write_comment(out, s),
        // no bytes: the html label's pushed obj state has no id (allocObj)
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
        Prim::Path {
            pts,
            style,
            filled,
        } => {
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
            // core_loadimage_svg (gvloadimage_core.c:60-88): originx =
            // b.LL.x, originy = b.UR.y, and the writer's y-flip negates it.
            // The numbers go through `gvprintf("%g")`, not
            // `gvprintdouble`'s trimmed two decimals.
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
            match just {
                'l' => out.extend_from_slice(b" text-anchor=\"start\""),
                'r' => out.extend_from_slice(b" text-anchor=\"end\""),
                _ => out.extend_from_slice(b" text-anchor=\"middle\""),
            }
            out.extend_from_slice(b" x=\"");
            print_double_into(out, pos.0);
            out.extend_from_slice(b"\" y=\"");
            print_double_into(out, -pos.1);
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
            // svg_begin_node's idx (gvrender_core_svg.c:355-364): nodes only
            if (class == "node" || class.starts_with("node ")) && st.layer_idx.is_some() {
                out.push(b'_');
                escape_xml(out, st.layer_idx.as_deref().unwrap_or(""), false, true, true);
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
            // svg_begin_anchor (gvrender_core_svg.c:401-428)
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
            // svg_end_anchor
            out.extend_from_slice(b"</a>\n</g>\n");
        }
        // the top-level loop owns the root anchor's close (it needs the
        // graph's map state); a marker that reaches here draws nothing
        Prim::CloseGraphAnchor => {}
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
    /// `obj->fillcolor`'s gradient partner (`setFill`): present when the
    /// node's fill is a color list and the shape draws it
    pub gradient: Option<Gradient>,
    /// the object's own `ColorScheme` (`setColorScheme(agget(n,
    /// "colorscheme"))`, emit.c:1781) — in effect for every color the node's
    /// emit resolves, its label's font color included
    pub scheme: color::ColorScheme,
    /// `ND_xlabel(n)` (types.h:424, the record utils.c:443-447 makes): the
    /// external `xlabel`, drawn by `emit_node` after the shape's gencode —
    /// only when the solver set it (emit.c:1829-1830).  The position comes
    /// from [`crate::cgraph::model::Layout::node_xlabel_pos`] on the dot
    /// path and from `place_nop_xlabels` on the nop path.
    pub xlabel: Option<TextLabel>,
    /// `findFill(n)`'s raw name when a fill painter reads it: the striped
    /// box and the wedged ellipse parse the list themselves
    /// (shapes.c:3000-3004, :3027-3033)
    pub fill_name: String,
    /// the `gvrender_usershape` draw poly_gencode makes for a
    /// usershape node or a non-usershape `image` (shapes.c:3058-3079)
    pub image: Option<NodeImage>,
    /// `ND_shape_info(n)` for `shape=epsf` — `epsf_init`'s record, whose
    /// translate offset and macro id `epsf_gencode` prints
    pub epsf: Option<crate::common::epsf::Desc>,
}

/// `gvrender_usershape`'s inputs (gvrender.c:670-799): the file
/// name, the size in points at the job dpi, and the two placement words.
#[derive(Clone, Debug)]
pub struct NodeImage {
    pub name: String,
    pub w: f64,
    pub h: f64,
    pub scale: ImageScale,
    pub pos: ImagePos,
    /// `us->type` — the loadimage plugin key
    pub kind: crate::common::usershape::Kind,
}

/// `imagescale` (gvrender.c:618-630).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageScale {
    False,
    True,
    Width,
    Height,
    Both,
}

/// `imagepos` (gvrender.c:632-660).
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
    /// The scale/position walk (gvrender.c:706-780): the image box inside
    /// the polygon's box.  `None` is C's early return for a
    /// non-positive size.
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
        // gvrender.c:786-795 — the bottom/right arms can invert the box
        if ll.0 > ur.0 {
            std::mem::swap(&mut ll.0, &mut ur.0);
        }
        if ll.1 > ur.1 {
            std::mem::swap(&mut ll.1, &mut ur.1);
        }
        Some((ll, ur))
    }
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
                // gvrender_set_style (gvrender.c:501-505): `p` walks past the
                // word's NUL into the next string in `parse_style`'s buffer
                // and reads it with `atof` — for `setlinewidth(8)` the
                // buffer holds "8" right after "setlinewidth"
                "setlinewidth" => {
                    st.style_penwidth = Some(
                        w.next
                            .as_deref()
                            .and_then(text::c_atof)
                            .unwrap_or(0.0),
                    );
                }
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
    /// `ED_xlabel(e)` (T8 emit row): drawn by `emit_edge_label` right after
    /// the plain label (emit.c:3014-3019), only when the solver placed it
    /// (`lbl->set`).
    pub xlabel: Option<TextLabel>,
    /// `ED_head_label(e)` (T7a emit row): the `headlabel` record, drawn by
    /// `emit_edge_label` after the plain label (emit.c:3018).
    pub head_label: Option<TextLabel>,
    /// `ED_tail_label(e)` — the `taillabel` record (emit.c:3022).
    pub tail_label: Option<TextLabel>,
    /// `ED_spl`: one Bézier per `pos` group (C's `splines->list`); empty
    /// when the edge is not drawn (or not yet routed).
    pub spl: Vec<spline::Bezier>,
    /// the raw `color` attribute (C's `late_string(e, E_color, "")`): the
    /// `:`-list grammar drives emit.c's parallel-Bézier draw (emit.c:2452)
    pub color_raw: String,
    /// the `:`-split words of [`Self::color_raw`], each resolved through the
    /// run's color scheme (C resolves each word through
    /// `gvrender_set_pencolor` inside the parallel loop)
    pub color_paints: Vec<Paint>,
    /// C's `numc` (emit.c:2381): the `:` separators in the raw `color`.  It
    /// decides the parallel-Bézier draw and its `numc2` offset even when the
    /// list collapsed to one color — a failed `multicolor` keeps `numc` from
    /// the raw string while drawing DEFAULT_COLOR (emit.c:2396-2401).
    pub parallel_numc: usize,
    /// `multicolor`'s segments (emit.c:1973-2050): set only when the raw
    /// color carried BOTH `;` and `:` and `parseSegs` returned segments, in
    /// which case C draws one pen color per arc-length fraction and returns
    /// before the single-color path.
    pub multi_segs: Option<Vec<ColorSeg>>,
    /// `tapered` in the raw style list (emit.c:2360-2368): `emit_edge_graphics`
    /// then draws one filled `taper()` polygon instead of the spline, and only
    /// the first Bézier's arrows.
    pub tapered: bool,
    /// `taperfun` (taper.c:2084-2095): the half-width profile `taper()` uses,
    /// fixed by the `dir` attribute and the graph's directedness
    pub taper_rad: crate::common::taper::RadFunc,
    pub style: NodeStyle,
    /// the raw style words the renderer does not know (the ones
    /// emit_begin_edge warns about, emit.c:2726).  emit_edge_graphics
    /// re-applies the same list for a multi-Bezier edge whose arc carries an
    /// arrow (emit.c:2677-2678), so those words warn a second time.
    pub(crate) style_warn: Vec<String>,
    pub colors: ObjectColors,
    /// the edge's own `ColorScheme` (emit.c:3068)
    pub scheme: color::ColorScheme,
    pub penwidth: f64,
    pub penwidth_set: bool,
    pub arrowsize: f64,
    pub sflag: u32,
    pub eflag: u32,
}

/// One entry of C's `parse_style` list (emit.c:4010-4070).  C stores the
/// strings in a single NUL-separated buffer, so the text that follows a word
/// sits right past its terminator and `gvrender_set_style`'s `setlinewidth`
/// arm reads it with `while (*p) p++; p++; atof(p)` (gvrender.c:501-505).
#[derive(Clone)]
pub(crate) struct StyleWord {
    pub text: String,
    /// the next string appended to the buffer (`None` when the word is last)
    pub next: Option<String>,
}

/// C: `parse_style` (emit.c:4010-4070) over `style_token`'s grammar
/// (emit.c:3974-3999): whitespace and commas only *separate* tokens, so
/// `style="filled rounded"` is ONE unknown word — it warns as a whole and
/// fills nothing.  Parenthesised text lands in the buffer but never in the
/// list.  Malformed input returns the empty list and the `agerrorf` text
/// (emit.c:4032-4062); 63 words is the FUNLIMIT.
fn parse_style(style: &str) -> (Vec<StyleWord>, Option<String>) {
    let b = style.as_bytes();
    // every token in buffer order, parenthesised ones included
    let mut appended: Vec<String> = Vec::new();
    // (word text, its index in `appended`)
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
        words
            .into_iter()
            .map(|(text, at)| StyleWord {
                text,
                next: appended.get(at + 1).cloned(),
            })
            .collect(),
        None,
    )
}

/// The `ColorScheme` in effect for a graph object
/// (`setColorScheme(agget(g, "colorscheme"))`, emit.c:3617).
fn colorscheme_of(graph: &Graph) -> color::ColorScheme {
    let mut scheme = color::ColorScheme::default();
    scheme.set(graph.attr(&[], AttrCat::Graph, "colorscheme"));
    scheme
}

/// `agget(obj, "colorscheme")` for a node or edge (`emit_begin_node`
/// emit.c:1781, `emit_begin_edge` :3068): the object's own value, else the
/// attribute's declared default, else nothing.  A graph-level `colorscheme`
/// is *not* inherited here — each object carries its own attribute.
fn object_colorscheme(own: Option<&str>, dflt: Option<&str>) -> color::ColorScheme {
    let mut scheme = color::ColorScheme::default();
    scheme.set(match own {
        Some(v) => Some(v),
        None => dflt,
    });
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

/// C: `findFill`/`findFillDflt` — the fill attribute, else the pen, else the
/// default.  The *name* is what `gvrender_set_fillcolor` and `findStopColor`
/// read, so a color list reaches both; C resolves only the piece
/// `findStopColor` kept, so the raw list is never looked up as a color
/// (shapes.c:2982-3000).
/// The spellings `gvrender_set_style` (gvrender.c:491-510) recognizes; any
/// other style word warns `gvrender_set_style: unsupported style X - ignoring`.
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

fn find_fill(graph: &Graph, id: NodeId) -> String {
    let fillcolor = text::late_nnstring_node(graph, id, "fillcolor", "");
    if !fillcolor.is_empty() {
        fillcolor
    } else {
        let c = text::late_nnstring_node(graph, id, "color", "");
        if c.is_empty() {
            DEFAULT_FILL.to_string()
        } else {
            c
        }
    }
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

/// The output language `gvloadimage` keys its plugin table on
/// (`job->render.type`, gvloadimage.c:57): `svg` for `-Tsvg`, and
/// `dot` for the dot/canon/gv/plain family (the plain writer is the
/// dot renderer plugin's).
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

/// The two engines the core table installs for the pairs the port can
/// reach: the SVG writer (core_loadimage_svg) and the no-op
/// (core_loadimage_null).  `gvloadimage_select`'s table
/// (gvloadimage_core.c:282-336) has the `engine_svg` rows draw and the
/// `engine_null` rows accept the type and emit nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadImageEngine {
    Svg,
    Null,
}

// job->loadimage.engine (gvloadimage.c:36-37): set only on a plugin hit,
// so a miss falls through to the previous image's engine.  One render
// job per display-list build, hence a thread-local reset at the entry.
thread_local! {
    static LOADIMAGE_ENGINE: std::cell::Cell<Option<LoadImageEngine>> =
        const { std::cell::Cell::new(None) };
}

fn reset_loadimage_engine() {
    LOADIMAGE_ENGINE.with(|c| c.set(None));
}

/// gvloadimage_select (gvloadimage.c:31-45) + the core table: a hit
/// installs the row's engine, a miss keeps whatever the previous image
/// installed (and the caller prints the warning).
fn image_plugin(
    kind: crate::common::usershape::Kind,
    target: ImageTarget,
) -> Option<LoadImageEngine> {
    use crate::common::usershape::Kind::*;
    match target {
        // png:svg gif:svg jpeg:svg svg:svg
        ImageTarget::Svg => matches!(kind, Png | Gif | Jpeg | Svg).then_some(LoadImageEngine::Svg),
        // the dot rows: png/gif/jpeg/ps/eps/svg (all engine_null)
        ImageTarget::Dot => {
            matches!(kind, Png | Gif | Jpeg | Ps | Eps | Svg).then_some(LoadImageEngine::Null)
        }
    }
}

/// `get_imagescale` (gvrender.c:618-630) — `strcasecmp` on
/// the words, then `mapbool` for the boolean spellings.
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

/// `get_imagepos` (gvrender.c:632-660).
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

/// poly_gencode's `usershape_p` block (shapes.c:3058-3079): a
/// `usershape` node draws its `shapefile` (only `custom` has one),
/// and every other shape draws `image`.  The record and point
/// gencodes have no such block.  The size is re-derived at the job dpi
/// (`gvusershape_size_dpi`, gvusershape.c:795-804), which for svg is
/// the device's 72 unless the graph overrides it.
fn node_image(graph: &Graph, id: NodeId, shape_name: &str) -> Option<NodeImage> {
    // only the `custom` clone carries `usershape = true`
    let usershape = shape_name == "custom";
    let name = if usershape {
        graph.node_attr(id, "shapefile").filter(|s| !s.is_empty())?
    } else {
        graph.node_attr(id, "image").filter(|s| !s.is_empty())?
    };
    // `gvusershape_find` — the draw only happens when the layout
    // loaded the file; the probe's warnings already fired at init
    let probe = shape::probe_usershape(graph, Some(name));
    let kind = probe.kind?;
    let (w, h, file_dpi) = probe.size?;
    let dpi = if file_dpi != 0 {
        file_dpi as f64
    } else {
        init_job_dpi(graph)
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

/// C: `common_init_node` + the shape `initfn` + `gv_nodesize`.
///
/// `loud` gates the html parse's diagnostics: the port derives html labels
/// in two passes and C parses once, so both pipelines re-parse silently
/// here — dot's engine leg (`dotinit`) and the nop leg (`layout/nop.rs`,
/// C's `common_init_node`) have already printed.
fn setup_node(
    graph: &Graph,
    id: NodeId,
    page_fill: &Paint,
    warned: &mut Vec<String>,
    boundary: &mut Option<String>,
    loud: bool,
    error_seen: &mut bool,
) -> NodeRt {
    // emit_begin_node (emit.c:1781) sets the scheme from the node's own
    // `colorscheme` before any color is resolved
    let scheme = object_colorscheme(
        graph.node_attr(id, "colorscheme"),
        graph.attr(&[], AttrCat::Node, "colorscheme"),
    );
    let scheme = &scheme;
    let font = text::node_font(graph, id);
    let raw_label = graph.node_attr(id, "label").unwrap_or("").to_string();
    let is_html = graph.node(id).attrs.is_html("label") && !raw_label.is_empty();
    // `shapeOf(n)` is read before the label in C too (common_init_node:
    // bind_shape at utils.c:433, make_label at 441 with `shapeOf(n) ==
    // SH_RECORD`); `record`/`Mrecord` are exactly bind_shape's None case
    let shape_name = text::late_nnstring_node(graph, id, "shape", "ellipse");
    // bind_shape's `shapefile` rewrite (shapes.c:3975-3979)
    let shape_name = shape::effective_shape_name(graph, id, &shape_name);
    let is_record = shape_name == "record" || shape_name == "Mrecord";
    let mut label = text::TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    if is_html {
        // make_label's HTML path: parse, size against the node's font, record
        // the dimen.  A parse failure is C's rv==3 fatal arm
        // (htmltable.c:1886-1890): raw text, html off, no spans — nothing
        // drawn, the node sizes as empty
        let mut diag = html::HtmlDiag::new(loud);
        match html::parse(&raw_label, html::charset_to_str(graph), &mut diag) {
            Some(mut parsed) => {
                let env = html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                    // the node's own label: ND_label is not yet assigned at
                    // make_label time, so `\L` keeps its literal
                    subst: html::SubstCtx::node(&graph.name, &graph.node(id).name),
                };
                let dimen = match &mut parsed {
                    html::Label::Txt(t) => {
                        html::size_html_txt(t, &env);
                        html::finish_txt_box(t)
                    }
                    html::Label::Tbl(t) => {
                        html::size_html_tbl(t, &env);
                        // `agget(n, "pencolor")`/`"color"` (getPenColor)
                        html::finish_tbl_box(
                            t,
                            html::get_pen_color(
                                graph.node_attr(id, "pencolor"),
                                graph.node_attr(id, "color"),
                            ),
                        )
                    }
                    html::Label::Img(src) => html::size_image_cell(src, &env),
                };
                label.html = true;
                label.html_label = Some(parsed);
                label.dimen = dimen;
                // labels.c:150-151 keeps the raw string as the text;
                // htmltable.c:1936-1938 then replaces a table body's text
                // with the literal `<TABLE>` (image-map titles, any later `\L`)
                label.text.clone_from(&raw_label);
                if matches!(label.html_label, Some(html::Label::Tbl(_))) {
                    label.text = "<TABLE>".to_string();
                }
                if diag.raised() {
                    diag.prev(&format!(
                        "in label of node {}\n",
                        graph.node(id).name
                    ));
                }
            }
            None => {
                label.html = false;
                label.text.clone_from(&raw_label);
                diag.prev(&format!("in label of node {}\n", graph.node(id).name));
            }
        }
        if diag.error {
            *error_seen = true;
        }
    } else if is_record {
        // C: make_label's `is_record` branch (labels.c:143-149) — the record
        // text stays raw: no substitution, no entity fold, no line split.
        // `parse_reclbl`'s per-field `make_label` (shapes.c:3444) does all of
        // that per field instead.
        label.text = raw_label;
    } else {
        label = text::make_plain_label(graph, id, &font, &raw_label, true, None);
    }

    // `ND_xlabel`'s record (utils.c:443-447): the `xlabel` attribute through
    // the same font triple, `make_label(..., is_record = false, ...)`.  The
    // solver's placement drives `lbl->set`, so an unplaced record draws
    // nothing (emit.c:1829 `ND_xlabel(n) && ND_xlabel(n)->set`).  The build
    // mirrors the engine's (`dot_init_node`, utils.c:443-447), including the
    // HTML-like arm (`aghtmlstr`); `\L` reads the just-made main label.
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

    // bind_shape + the shape's initfn
    let mut epsf_desc: Option<crate::common::epsf::Desc> = None;
    let shape = match shape::bind_shape(&shape_name) {
        None => {
            let name: &'static str = if shape_name == "record" {
                "record"
            } else {
                "Mrecord"
            };
            // the quiet re-derivation: C's record_init ran once, at layout
            // time, and its bad-label agerrorf was raised there
            let (w, h, root, _bad) = shape::init_record(graph, id, &label, &label.text);
            width = w;
            height = h;
            Shape::Record { name, root }
        }
        Some(shape::ShapeBind::Matched(bound, template)) => {
            // the render projection re-derives what C reads from the stored
            // ND_shape_info — C's poly_init ran once at init, so this is the
            // quiet rebuild (poly_init_quiet)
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
            // C: `user_shape` binds Shapes[0] and warns once per name
            // (shapes.c:3961)
            if !warned.iter().any(|n| n == shape_name)
                && shape::user_shape_first_bind(shape_name)
            {
                warned.push(shape_name.to_string());
                // C's format carries the trailing `\n` (shapes.c:3961);
                // `warn_stderr` prints its text verbatim (DEV-005).  The
                // once-cache is the process-global user-shape registry,
                // shared with the layout-side bind.
                warn_stderr(&format!("using box for unknown shape {shape_name}\n"));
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
        // point_fns' initfn (shapes.c:252): its own record, whose polygon
        // (sides = 2) flows through the same poly draw below — point_gencode
        // draws peripheries ellipses from those vertices (shapes.c:3306-3318)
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
        // star/cylinder: the vertex-generator wiring (poly_desc_t::vertex_gen,
        // shapes.c:2215-2224) landed at T8 — sizing goes through the same
        // poly_init_desc the engine calls, and the draw rides the regular
        // polygon walk (cylinder via the CYLINDER round_corners arm)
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
        // epsf_fns.initfn = epsf_init (psusershape.c:100-120): the size is
        // the file's bounding box; the gencode reads the stored desc
        Some(shape::ShapeBind::Epsf) => {
            let desc = crate::common::epsf::quiet(graph, id);
            if let Some((_, (w, h))) = desc {
                width = w / 72.0;
                height = h / 72.0;
            }
            epsf_desc = desc.map(|(d, _)| d);
            Shape::Epsf
        }
        // the remaining GeometryOnly shape (`point`'s siblings, if any land):
        // the boundary names the spelling C binds
        Some(shape::ShapeBind::GeometryOnly(why, ..)) => {
            if boundary.is_none() {
                *boundary = Some(format!(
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
        // epsf never runs poly_init, so ND_outline_* stay 0
        Shape::Epsf => (0.0, 0.0),
    };
    let penwidth_attr =
        text::late_double_node(graph, id, "penwidth", shape::DEFAULT_NODE_PENWIDTH, 0.0);

    let (style_words, style_error) = parse_style(graph.node_attr(id, "style").unwrap_or(""));
    let mut style = NodeStyle::from_words(&style_words);
    if shape.name() == "Mrecord" {
        style.rounded = true;
    }
    // `checkStyle` (shapes.c:422-523) strips the shape-specific words before
    // `gvrender_set_style` sees them: rounded/diagonals/radial always,
    // striped on a box, wedged on an ellipse.  The rest of the list goes to
    // `gvrender_set_style` (gvrender.c:483-516), which knows only the pen and
    // fill words and warns for every other spelling.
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
    // checkStyle only sets the bit when it strips the word (shapes.c:503-513)
    style.striped &= is_box;
    style.wedged &= is_ellipse;
    // emit_node parses the list itself before its `invis` short-circuit
    // (emit.c:1816-1821), and `checkStyle` parses it again on the way to
    // `gvrender_set_style` (shapes.c:476 via `stylenode`), so a malformed
    // list reports twice.  `epsf_gencode` (shapes.c:4003) never calls
    // `stylenode` and reports once.
    if let Some(err) = &style_error {
        crate::common::err_stderr(err);
        *error_seen = true;
        if !matches!(&shape, Shape::Epsf) {
            crate::common::err_stderr(err);
        }
    }
    // only the shapes whose gencode calls `stylenode` reach
    // `gvrender_set_style` — `poly_gencode` (shapes.c:2953) and
    // `record_gencode` (:3882); `point_gencode` passes `point_style`
    // (:3255) and `epsf_gencode` sets no style at all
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
    // setFill (shapes.c:2982-3000, :3889-3905): a color list becomes a
    // linear (or, under `style=radial`, radial) gradient — the first stop is
    // the fill color, the second the parsed one (black when the list names
    // only one), and `frac` shifts both stops.  `point` never takes this
    // path (point_gencode, shapes.c:3284).
    let mut gradient: Option<Gradient> = None;
    // emit_node's `invis` check (emit.c:1816-1821) returns before
    // emit_begin_node, so an invisible node's colors are never resolved and
    // its fill list never reaches parseSegs: no warning, no error, no exit
    // bit.  Nothing is drawn from these paints either.
    let invisible = style.invisible;
    let fill = if invisible {
        Paint::Str(DEFAULT_FILL.into())
    } else if shape.name() == "point" {
        // point_gencode (shapes.c:3284) — `findFillDflt(n, "black")`
        let fillcolor = text::late_nnstring_node(graph, id, "fillcolor", "");
        let name = if !fillcolor.is_empty() {
            fillcolor
        } else {
            let c = text::late_nnstring_node(graph, id, "color", "");
            if c.is_empty() { "black".to_string() } else { c }
        };
        to_paint(color::resolve(scheme, &name))
    } else if style.striped || style.wedged {
        // shapes.c:3000-3004: `fillcolor = findFill(n); filled = 1` — but C
        // never calls `gvrender_set_fillcolor` on that name, so the object
        // keeps the job's current fill, which `emit_background` left at the
        // canvas color (emit.c:1522) — probed: no bgcolor gives white,
        // bgcolor=lightyellow gives lightyellow.  The list itself goes to
        // the stripe/wedge painter unparsed, so no color is resolved here
        // (and no gradient).
        page_fill.clone()
    } else if style.filled {
        let name = find_fill(graph, id);
        match find_stop_color(&name) {
            Some((c0, c1, frac)) => {
                // C resolves clrs[0] first (gvrender_set_fillcolor), then the
                // stop color — the warning order follows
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
            None => to_paint(color::resolve(scheme, &name)),
        }
    } else {
        Paint::Str(DEFAULT_FILL.into())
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
            stroke: if invisible {
                Paint::Str(DEFAULT_COLOR.into())
            } else {
                node_pencolor(graph, id, scheme)
            },
        },
        gradient,
        scheme: scheme.clone(),
        xlabel,
        fill_name: if style.filled || style.striped || style.wedged {
            find_fill(graph, id)
        } else {
            String::new()
        },
        epsf: epsf_desc,
        // poly_gencode only; a record, point or epsf keeps its own gencode
        image: if is_record
            || matches!(
                shape::bind_shape(&shape_name),
                Some(shape::ShapeBind::GeometryOnly("point", ..))
                    | Some(shape::ShapeBind::Epsf)
            ) {
            None
        } else {
            node_image(graph, id, &shape_name)
        },
    }
}

/// `make_label`'s AGEDGE continuation (labels.c:156-159): `tail -> head`,
/// the arrow spelled per the graph kind.
fn edge_continuation(graph: &Graph, e: &crate::cgraph::model::Edge) -> String {
    format!(
        "in label of edge {} {} {}\n",
        graph.node(e.tail).name,
        if matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph) {
            "->"
        } else {
            "--"
        },
        graph.node(e.head).name
    )
}

/// `init_nop`'s success gate (neatoinit.c:527-533): every non-cluster node
/// carries a parsed `pos`.  On failure `init_nop` returns before
/// `nop_init_edges`, so nothing is routed and `ED_spl` reads NULL.
fn nop_layout_ok(graph: &Graph) -> bool {
    graph.iter_nodes().all(|(id, node)| {
        graph.layout.pos_attr.get(id).copied().flatten().is_some()
            || node.name.as_bytes().starts_with(b"cluster")
    })
}

/// `ED_spl(e) != NULL` (types.h:545) — the gate `emit_begin_edge` puts on
/// `gvrender_set_style` (emit.c:2725).  An engine that routes fills
/// [`crate::cgraph::model::Layout::splines`]; patchwork routes nothing, so
/// every edge reads NULL there and the style list never reaches the
/// renderer.  The nop path routes render-side (the arcs and straight edges
/// are built after this pass), so every nop edge has a spline — unless
/// `init_nop` failed, in which case the render still happens but no edge
/// was ever routed (probed: `-Knop2` on a graph without `pos`).
fn edge_has_splines(graph: &Graph, ei: usize) -> bool {
    (graph.layout.nop_level > 0 && nop_layout_ok(graph))
        || graph
            .layout
            .splines
            .get(ei)
            .is_some_and(|s| s.is_some())
}

/// C: `common_init_edge`.  `loud` gates the html parse's diagnostics (see
/// [`setup_node`]).
fn setup_edge(
    graph: &Graph,
    e: &crate::cgraph::model::Edge,
    loud: bool,
    has_spl: bool,
    error_seen: &mut bool,
) -> EdgeRt {
    // emit_begin_edge (emit.c:3068) sets the scheme from the edge's own
    // `colorscheme`
    let scheme = object_colorscheme(
        e.attrs.get("colorscheme"),
        graph.attr(&[], AttrCat::Edge, "colorscheme"),
    );
    let scheme = &scheme;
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
        let mut diag = html::HtmlDiag::new(loud);
        match html::parse(&label_raw, html::charset_to_str(graph), &mut diag) {
            Some(mut parsed) => {
                let env = html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                    // the edge's own label: ED_label is not yet assigned at
                    // make_label time, so `\L` keeps its literal; the port
                    // names are still NULL there too (chkPort runs later,
                    // utils.c:556/:564), so `\E` is bare `tail->head`
                    subst: html::SubstCtx::edge(
                        &graph.name,
                        &graph.node(e.tail).name,
                        &graph.node(e.head).name,
                        matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph),
                    ),
                };
                let dimen = match &mut parsed {
                    html::Label::Txt(t) => {
                        html::size_html_txt(t, &env);
                        html::finish_txt_box(t)
                    }
                    html::Label::Tbl(t) => {
                        html::size_html_tbl(t, &env);
                        // `agget(e, "pencolor")`/`"color"` (getPenColor)
                        html::finish_tbl_box(
                            t,
                            html::get_pen_color(
                                e.attrs.get("pencolor"),
                                e.attrs.get("color"),
                            ),
                        )
                    }
                    html::Label::Img(src) => html::size_image_cell(src, &env),
                };
                lp.html = true;
                lp.html_label = Some(parsed);
                lp.dimen = dimen;
                // labels.c:146 keeps the raw string as the text;
                // htmltable.c:1936-1938 then replaces a table body's text
                // with the literal `<TABLE>` (image-map titles, any later `\L`)
                lp.text.clone_from(&label_raw);
                if matches!(lp.html_label, Some(html::Label::Tbl(_))) {
                    lp.text = "<TABLE>".to_string();
                }
                // make_label appends the continuation when make_html_label
                // returned non-zero — warnings included (labels.c:157-159)
                if diag.raised() {
                    diag.prev(&edge_continuation(graph, e));
                }
                Some(lp)
            }
            None => {
                // the rv==3 fatal arm (htmltable.c:1886-1890): raw text, html
                // off, zero spans — nothing drawn
                lp.html = false;
                lp.text.clone_from(&label_raw);
                diag.prev(&edge_continuation(graph, e));
                *error_seen = true;
                Some(lp)
            }
        }
    } else {
        let mut quiet = html::HtmlDiag::new(false);
        Some(text::make_edge_label(graph, e, &font, &label_raw, None, &mut quiet))
    };
    // `ED_xlabel`'s record (utils.c:524-530): the `xlabel` attribute through
    // the same `initFontEdgeAttr` font triple, with its own html flag — the
    // solver's placement drives `lbl->set`, so an unplaced record draws
    // nothing (emit_edge_label's early return, emit.c:2891)
    let xlabel_raw = e.attrs.get("xlabel").unwrap_or("").to_string();
    let xlabel = if xlabel_raw.is_empty() {
        None
    } else {
        // the dot pipeline parsed (and printed for) this record engine-side
        // (dotinit's common_init_edge); the nop pipeline's render-side parse
        // prints here via `loud`
        let mut quiet = html::HtmlDiag::new(loud);
        let lp = if e.attrs.is_html("xlabel") {
            let mut lp = text::TextLabel {
                fontsize: font.size,
                fontname: font.name.clone(),
                fontcolor: font.color.clone(),
                ..TextLabel::default()
            };
            match html::parse(&xlabel_raw, html::charset_to_str(graph), &mut quiet) {
                Some(mut parsed) => {
                    let env = html::Env {
                        size: font.size,
                        name: font.name.clone(),
                        color: font.color.clone(),
                        // compiled after ED_label exists: `\L` reads the
                        // main label's text (labels.c:322-325)
                        subst: html::SubstCtx::edge(
                            &graph.name,
                            &graph.node(e.tail).name,
                            &graph.node(e.head).name,
                            matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph),
                        ),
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
                                    e.attrs.get("pencolor"),
                                    e.attrs.get("color"),
                                ),
                            )
                        }
                        html::Label::Img(src) => html::size_image_cell(src, &env),
                    };
                    lp.html = true;
                    lp.html_label = Some(parsed);
                    lp.dimen = dimen;
                    lp.text.clone_from(&xlabel_raw);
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
                    lp.text.clone_from(&xlabel_raw);
                    quiet.prev(&edge_continuation(graph, e));
                    lp
                }
            }
        } else {
            text::make_edge_label_named(
                graph,
                e,
                &font,
                &xlabel_raw,
                label.as_ref().map(|l| l.text.as_str()),
                "xlabel",
                &mut quiet,
            )
        };
        Some(lp)
    };

    // `ED_head_label`/`ED_tail_label` (utils.c:532-545): the exterior label
    // records, sized through `initFontLabelEdgeAttr` (utils.c:464-471 — the
    // `labelfont*` triple over the edge's own font record).  Their positions
    // are the pipeline's business: the dot path reads the emit rows, the nop
    // path places them (`makePortLabels` / the xlabel solver).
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
        // make_label's edge arm (labels.c:110-183) — compiled after ED_label
        // exists, so `\L` reads the main label's text (labels.c:326-329)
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
    let head_label = exterior("headlabel");
    let tail_label = exterior("taillabel");

    let (style_words, style_error) = parse_style(e.attrs.get("style").unwrap_or(""));
    let style = NodeStyle::from_words(&style_words);
    // emit_edge parses the list itself before its `invis` short-circuit
    // (emit.c:3055-3066): a malformed list reports once, and the empty list
    // it returns can no longer spell `invis`
    if let Some(err) = &style_error {
        crate::common::err_stderr(err);
        *error_seen = true;
    }
    // emit_begin_edge hands the raw list to `gvrender_set_style`
    // (emit.c:2726) with no shape filtering, so every spelling it does not
    // know warns and is ignored.  `tapered` is known there and drawn by
    // `taper()` below.  The call itself is gated twice: `if (styles &&
    // ED_spl(e))` (:2725) skips an edge with no routed spline — patchwork
    // never routes, so it stays silent — and an `invis` list returns before
    // `emit_begin_edge` (:3060-3066).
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
    // the same word list emit_edge_graphics re-applies (:2677-2678)
    let style_warn: Vec<String> = if has_spl && !style.invisible {
        style_words
            .iter()
            .filter(|w| w.text != "tapered" && !is_pen_style_word(&w.text))
            .map(|w| w.text.clone())
            .collect()
    } else {
        Vec::new()
    };
    let penwidth = attr("penwidth")
        .and_then(text::c_atof)
        .unwrap_or(PENWIDTH_NORMAL);
    let penwidth_set = attr("penwidth").is_some();
    // the name grammar resolves here for the DRAW; C's warning comes from
    // arrow_flags inside arrow_clip, i.e. at routing time (splines.c:79),
    // so each router raises it (DEV-028) and this copy stays quiet
    let (sflag, eflag) = spline::arrow_flags(
        matches!(graph.kind, GraphKind::Digraph),
        attr("dir"),
        attr("arrowhead"),
        attr("arrowtail"),
    );
    // T7a: the full arrow-type grammar draws (arrows.c:447-1180 — the
    // arrow_gen family in [`crate::rich::spline`]); the arrow_flags parse
    // already handled the name grammar.  An unknown name warns in C and
    // draws no arrow (arrow_match_name's return), which the parse models.
    // The exterior-label records (headlabel/taillabel) are the *pipeline's*
    // business: the dot path fills them from the emit rows
    // ([`from_graph_post_dot`]); the nop path keeps the M0 refusal below.
    let color_name = e.attrs.get("color").unwrap_or("").to_string();
    // emit.c:2374-2390: the ':' and ';' counts decide between the three edge
    // color modes.  A color with BOTH separators is a multicolor list
    // (`multicolor`, emit.c:1973-2050): the whole string goes through
    // parseSegs, a malformed fraction is the ERROR class (message + exit 1,
    // output still written) with the `in edge` continuation, and a good list
    // draws one pen color per arc-length fraction ([`emit_multicolor_edges`]).
    // A failed list keeps C's DEFAULT_COLOR fallback through the parallel
    // draw (its raw `numc` still applies).
    // The whole block sits inside `if (ED_spl(e))` (emit.c:2364): an edge
    // with no routed spline draws nothing, so its color list is never
    // resolved and an unknown color never warns — patchwork, which routes
    // nothing, is silent on every edge.
    let numsemi = color_name.matches(';').count();
    let numc = color_name.matches(':').count();
    let multicolor = has_spl && numsemi > 0 && numc > 0;
    let mut multicolor_fallback = false;
    let mut multi_segs: Option<Vec<ColorSeg>> = None;
    if multicolor {
        let (segs, rv) = parse_segs(&color_name);
        multi_segs = segs;
        // 1/2 mean "no segments": multicolor returns 1 and the caller falls
        // back to DEFAULT_COLOR (emit.c:1987-1994, :2396-2401)
        multicolor_fallback = rv == 1 || rv == 2;
        if rv > 1 {
            let sep = if matches!(graph.kind, GraphKind::Digraph) {
                " -> "
            } else {
                " -- "
            };
            crate::common::prev_stderr(&format!(
                "in edge {}{}{}\n",
                graph.node(e.tail).name,
                sep,
                graph.node(e.head).name
            ));
        }
    }
    let stroke = if !has_spl || color_name.is_empty() || multicolor {
        to_paint(color::resolve(scheme, DEFAULT_COLOR))
    } else {
        to_paint(color::resolve(scheme, &color_name))
    };
    // a successful `multicolor` jumps to `done` (emit.c:2398-2401), so the
    // edge's own fillcolor is never resolved; the segmented draw carries its
    // own pen colors and paints no fill
    let fill = if !has_spl || multi_segs.is_some() {
        Paint::Str(DEFAULT_FILL.into())
    } else {
        match attr("fillcolor") {
            Some(n) => to_paint(color::resolve(scheme, n)),
            None => stroke.clone(),
        }
    };
    // emit.c:2381-2388 counts the `:` separators; each word resolves on its
    // own inside the parallel draw
    let color_paints: Vec<Paint> = if !has_spl || color_name.is_empty() {
        Vec::new()
    } else if multicolor {
        // a failed multicolor still takes the parallel draw with the raw
        // `numc` and the DEFAULT_COLOR fallback (emit.c:2396-2401, :2444)
        if multicolor_fallback {
            vec![to_paint(color::resolve(scheme, DEFAULT_COLOR))]
        } else {
            Vec::new()
        }
    } else {
        color_name
            .split(':')
            .map(|w| to_paint(color::resolve(scheme, w)))
            .collect()
    };
    EdgeRt {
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
        color_raw: color_name.clone(),
        color_paints,
        parallel_numc: numc,
        multi_segs,
        tapered,
        taper_rad: crate::common::taper::taperfun(
            attr("dir").unwrap_or(""),
            matches!(graph.kind, GraphKind::Digraph),
        ),
        style,
        style_warn,
        colors: ObjectColors { fill, stroke },
        penwidth,
        penwidth_set,
        arrowsize: attr("arrowsize").and_then(text::c_atof).unwrap_or(1.0),
        sflag,
        eflag,
    }
}

/// `neato_translate` (neatosplines.c:992-1017) on the emit rows:
/// `ND_pos` by `PS2INCH(ll)` (inches), the user splines and every SET label
/// by `ll` (`translateE`), and the graph box by `ll` (`translateG`).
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
        // `translateE` (neatosplines.c:954-978): the main label, the xlabel
        // and both port labels move with the drawing when SET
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
    }
    // `translateG` starts at the root graph, so a SET root label moves too
    if let Some(gl) = root_label.as_mut()
        && gl.set
    {
        gl.pos.0 -= ll.0;
        gl.pos.1 -= ll.1;
    }
    // `translateG` (neatosplines.c:975-987): every cluster box and every SET
    // cluster label moves with the drawing
    for (i, (_, cbb)) in clusters.iter_mut().enumerate() {
        cbb.0 .0 -= ll.0;
        cbb.0 .1 -= ll.1;
        cbb.1 .0 -= ll.0;
        cbb.1 .1 -= ll.1;
        if let Some(l) = cluster_labels[i].as_mut()
            && l.set
        {
            l.pos.0 -= ll.0;
            l.pos.1 -= ll.1;
        }
    }
    bb.1.0 -= bb.0.0;
    bb.1.1 -= bb.0.1;
    bb.0.0 = 0.0;
    bb.0.1 = 0.0;
}

/// `_neato_set_aspect` (neatosplines.c:1019-1102) on the emit rows.
/// `GD_flip` is always 0 on the neato family (`neatogen_features = {0}`) and
/// the root label is not placed.  `scaleEdge`'s spline arm is unobservable —
/// any edge holding an `ED_spl` here came from `user_spline`, so `init_nop`
/// frees it right after (`freeEdgeInfo`) — but its label arm survives: C
/// frees the label without clearing `ED_label(e)`, leaving the scaled
/// position and `set` in the dangling block.
fn nop_aspect(
    graph: &Graph,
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
    // the translate INSIDE the aspect does not consult `notranslate`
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
                if xf < yf { (1.0, yf / xf) } else { (xf / yf, 1.0) }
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
    if graph.layout.nop_level > 1 {
        for e in edges.iter_mut() {
            if e.spl.is_empty() {
                continue;
            }
            // `scaleEdge` (neatosplines.c:857-905): the main label scales
            // about the origin, the port labels ride their endpoint's
            // displacement — the xlabel is not touched
            let delh = (
                72.0 * pos[e.head].0 * (xf - 1.0),
                72.0 * pos[e.head].1 * (yf - 1.0),
            );
            let delt = (
                72.0 * pos[e.tail].0 * (xf - 1.0),
                72.0 * pos[e.tail].1 * (yf - 1.0),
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
        }
    }
    for p in pos.iter_mut() {
        p.0 *= xf;
        p.1 *= yf;
    }
    // `scaleBB` (neatosplines.c:913-931): a SET root label, the cluster
    // boxes and every SET cluster label
    if let Some(gl) = root_label.as_mut()
        && gl.set
    {
        gl.pos.0 *= xf;
        gl.pos.1 *= yf;
    }
    for (i, (_, cbb)) in clusters.iter_mut().enumerate() {
        cbb.0 .0 *= xf;
        cbb.0 .1 *= yf;
        cbb.1 .0 *= xf;
        cbb.1 .1 *= yf;
        if let Some(l) = cluster_labels[i].as_mut()
            && l.set
        {
            l.pos.0 *= xf;
            l.pos.1 *= yf;
        }
    }
    bb.0.0 *= xf;
    bb.0.1 *= yf;
    bb.1.0 *= xf;
    bb.1.1 *= yf;
    true
}

/// `adjustNodes` (adjust.c:999-1002) for the emit-side nop rows.
///
/// `init_nop` calls it only with `adjust && Nop == 1 && !haveBackground`
/// (neatoinit.c:539), after `nop_init_edges` and before `compute_bb` — the
/// same slot `render::plain` fills for the -Tplain model.  This path builds
/// its own rows, so it rebuilds the `AdjustNode` view from the `NodeRt`
/// records (the `ND_*` values `common_init_node` left) here.
///
/// Returns C's `didAdjust`: `normalize`/`simpleScale` plus the solver's own
/// `ret`.  The ortho family hard-sets `ret = 0` (adjust.c:923-932), so a pure
/// ortho move reports `false` even though the positions changed.
fn adjust_nop_positions(
    graph: &Graph,
    nodes: &[NodeRt],
    pos: &mut [(f64, f64)],
    edges: &[EdgeRt],
    loud: bool,
) -> Result<bool, String> {
    use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
    use crate::layout::neato::poly::NodeShape;

    // `agnnodes(G) < 2` returns before the mode parse (adjust.c:990, :903)
    if graph.layout.nop_level != 1 || nodes.len() < 2 {
        return Ok(false);
    }
    let mut rows: Vec<AdjustNode> = Vec::with_capacity(nodes.len());
    for (id, n) in nodes.iter().enumerate() {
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
        // `ND_shape(n)->name` (poly.c:139/:141): the spelling the node bound,
        // which `bind_shape` leaves as the requested name
        let raw_shape = text::late_nnstring_node(graph, id, "shape", "ellipse");
        let raw_name = shape::effective_shape_name(graph, id, &raw_shape);
        let shape = match &n.shape {
            Shape::Record { root, .. } => NodeShape::Record { b: root.b },
            Shape::Poly { info, .. } if info.sides >= 3 => NodeShape::Polygon {
                // C reads poly->vertices[0..sides] — ring 0 (poly.c:153)
                vertices: info.vertices[..info.sides].to_vec(),
                regular: info.regular,
                is_box_name: raw_name == "box",
                is_polygon_name: raw_name == "polygon",
                samplepoints,
            },
            Shape::Poly { info, .. } => round(info.regular),
            // no polygon at all (epsf): the -Tplain model's `(None, _)` arm
            Shape::Epsf => round(false),
        };
        rows.push(AdjustNode {
            pos: pos[id],
            width_in: n.width,
            height_in: n.height,
            shape,
            // ND_clust is never set on a nop node
            is_cluster: false,
            is_lnode: graph.node(id).name.starts_with("|edgelabel|"),
        });
    }
    // normalize's reference edge (adjust.c:739-742): the first node in
    // creation order with an out-edge, taking its first out-edge
    let mut first_out_edge = None;
    'outer: for (i, _) in nodes.iter().enumerate() {
        for e in edges {
            if e.tail == i {
                first_out_edge = Some((i, e.head));
                break 'outer;
            }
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
    let attr = AdjustAttrs {
        normalize: normalize.as_deref(),
        scale: scale.as_deref(),
        sep: sep.as_deref(),
        esep: esep.as_deref(),
        voro_margin: voro_margin.as_deref(),
        first_out_edge,
        // `agfindedge(g, p->np, nxp->np)` (constraint.c:242) over the row
        // indices; an undirected graph matches either direction
        has_edge: Some(&|a: usize, b: usize| {
            graph.find_edge(&[], a, b, None).is_some()
                || (matches!(graph.kind, GraphKind::Graph)
                    && graph.find_edge(&[], b, a, None).is_some())
        }),
    };
    let mut diag: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let moved = adjust::adjust_nodes(&rows, pos, read("overlap").as_deref(), &attr, &mut diag)
        .map_err(|f| match f {
            crate::layout::LayoutFailure::UnimplementedFeature { feature, anchor } => {
                format!("{feature} is not implemented in this build ({anchor})")
            }
            other => format!("{other:?}"),
        })?;
    // C raises these through agwarningf/agerrorf at this point of the
    // pipeline (adjust.c:828, :843), after `common_init_node`'s own warnings.
    // The -Tplain/-Tdot/-Tcanon writers build their own model, which runs
    // the same adjustment and reports there (the emit walk is diagnostics-
    // only for them, like its arrow-name notice), so only the SVG device —
    // whose display list is this walk — is loud here.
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

/// `edgeTailpoint` (postproc.c:243-260) over the emit rows.
fn spl_tailpoint(spl: &[spline::Bezier]) -> Pt {
    let b = &spl[0];
    if b.sflag != 0 { b.sp } else { b.list[0] }
}

/// `edgeHeadpoint` (postproc.c:262-279) over the emit rows.
fn spl_headpoint(spl: &[spline::Bezier]) -> Pt {
    let b = &spl[spl.len() - 1];
    if b.eflag != 0 {
        b.ep
    } else {
        b.list[b.list.len() - 1]
    }
}

/// `PORT_LABEL_ANGLE`/`PORT_LABEL_DISTANCE` (const.h:101-102)
const PORT_LABEL_ANGLE: f64 = -25.0;
const PORT_LABEL_DISTANCE: f64 = 10.0;

/// `late_double(e, attr, dflt, min)` (utils.c:56-70) on an edge attribute.
fn late_double_edge(graph: &Graph, ei: usize, name: &str, dflt: f64, min: f64) -> f64 {
    if graph.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    match graph.edges[ei].attrs.get(name) {
        Some(raw) if !raw.is_empty() => match text::c_atof(raw) {
            Some(v) if v < min => min,
            Some(v) => v,
            None => dflt,
        },
        _ => dflt,
    }
}

/// `place_portlabel` (splines.c:1314-1364): the exterior label
/// `labeldistance` away from the spline's end, at `labelangle` off the end
/// tangent.  False when neither attribute carries a value.
fn place_portlabel(graph: &Graph, ei: usize, e: &mut EdgeRt, head_p: bool) -> bool {
    let angle_attr = graph.edges[ei].attrs.get("labelangle").unwrap_or("");
    let dist_attr = graph.edges[ei].attrs.get("labeldistance").unwrap_or("");
    if angle_attr.is_empty() && dist_attr.is_empty() {
        return false;
    }
    if e.spl.is_empty() {
        return false;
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
        + late_double_edge(graph, ei, "labelangle", PORT_LABEL_ANGLE, -180.0).to_radians();
    let dist =
        PORT_LABEL_DISTANCE * late_double_edge(graph, ei, "labeldistance", 1.0, 0.0);
    let l = if head_p {
        e.head_label.as_mut()
    } else {
        e.tail_label.as_mut()
    };
    let Some(l) = l else {
        return false;
    };
    l.pos = (pe.0 + dist * angle.cos(), pe.1 + dist * angle.sin());
    l.set = true;
    true
}

/// `makePortLabels` (splines.c:1203-1218) on the emit rows: with
/// `labelangle`/`labeldistance` declared, place each unset port label and
/// grow the box — head first, then tail.
fn make_port_labels(graph: &Graph, ei: usize, e: &mut EdgeRt, bb: &mut (Pt, Pt)) {
    let declared = |n: &str| graph.attr_def(&[], AttrCat::Edge, n).is_some();
    if !declared("labelangle") && !declared("labeldistance") {
        return;
    }
    if e.head_label.as_ref().is_some_and(|l| !l.set) && place_portlabel(graph, ei, e, true)
        && let Some(l) = &e.head_label
    {
        *bb = crate::common::postproc::add_label_bb(*bb, l.pos, l.dimen, false);
    }
    if e.tail_label.as_ref().is_some_and(|l| !l.set) && place_portlabel(graph, ei, e, false)
        && let Some(l) = &e.tail_label
    {
        *bb = crate::common::postproc::add_label_bb(*bb, l.pos, l.dimen, false);
    }
}

/// `edgeMidpoint` (splines.c:1210-1244) over one edge's Bézier list: the
/// degenerate-spline test first, then `polylineMidpoint`.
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

/// `place_graph_label` (postproc.c:734-759) over the registered clusters:
/// an `lp`-positioned label is already set, the rest sit against their box's
/// `labelloc` edge, offset by half the PADDED dimen (`do_graph_label` stored
/// `PAD(dimen)` in `GD_border`, input.c:876-881).  The box is NOT grown.
fn place_cluster_labels(
    clusters: &[(Vec<usize>, ((f64, f64), (f64, f64)))],
    labels: &mut [Option<GraphLabel>],
) {
    const GAP: f64 = 4.0;
    for (i, (_, bb)) in clusters.iter().enumerate() {
        let Some(l) = labels[i].as_mut() else {
            continue;
        };
        if l.set {
            continue;
        }
        let d = (l.dimen.0 + 4.0 * GAP, l.dimen.1 + 2.0 * GAP);
        l.pos = crate::common::postproc::place_cluster_label_pos(l.bits, *bb, d);
        l.set = true;
    }
}

/// `addXLabels` (postproc.c:399-583) on the nop emit rows: the object array
/// is built exactly as the plain model's (`addNodeObj`/`addLabelObj`, the
/// `agfstout` walk order, `HAVE_EDGE` for unset edge labels, the SET cluster
/// labels as post-order obstacles), then the shared solver
/// (`common::xlabel::place_labels`) places every unset node `xlabel` and
/// edge label, and each placed centre grows the box (`addLabelBB`,
/// postproc.c:569-580).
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
    // `agfstout`/`agnxtout` walk order: per tail, ascending (head, edge)
    let mut out_edges_of: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (ei, e) in edges.iter().enumerate() {
        out_edges_of[e.tail].push(ei);
    }
    for list in out_edges_of.iter_mut() {
        list.sort_by_key(|&ei| (edges[ei].head, ei));
    }
    // the object array of `addXLabels` in C's order (postproc.c:444-556)
    let mut objs: Vec<Obj> = Vec::new();
    let mut xls: Vec<XLabel> = Vec::new();
    // what a placed label writes back: (row, 0 = node xlabel / 1 = edge
    // label / 2 = edge xlabel)
    let mut targets: Vec<(usize, u8)> = Vec::new();
    let mut obj_bb = ((f64::MAX, f64::MAX), (-f64::MAX, -f64::MAX));
    for (id, n) in nodes.iter().enumerate() {
        // `addNodeObj` (postproc.c:345-361)
        let sz = (n.width * 72.0, n.height * 72.0);
        let pos = (n.coord.0 - sz.0 / 2.0, n.coord.1 - sz.1 / 2.0);
        adjust(&mut obj_bb, pos, sz);
        objs.push(Obj {
            pos,
            sz,
            lbl: None,
        });
        let obji = objs.len() - 1;
        if let Some(xl) = &n.xlabel {
            let dimen = xl.dimen;
            if xl.set {
                // `addLabelObj` in its own slot
                let p = (xl.pos.0 - dimen.0 / 2.0, xl.pos.1 - dimen.1 / 2.0);
                adjust(&mut obj_bb, p, dimen);
                objs.push(Obj {
                    pos: p,
                    sz: dimen,
                    lbl: None,
                });
            } else {
                // `addXLabel` attached to the node's own object
                let xi = xls.len();
                xls.push(XLabel {
                    sz: dimen,
                    pos: xl.pos,
                    set: false,
                });
                targets.push((id, 0u8));
                objs[obji].lbl = Some(xi);
            }
        }
        for &ei in &out_edges_of[id] {
            // postproc.c:477-546: `ED_label`, `ED_tail_label`,
            // `ED_head_label`, then `ED_xlabel` — the port labels anchor on
            // their own spline end (postproc.c:513/528)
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
                    // `addLabelObj`: a sized obstacle at the label's box
                    let p = (l.pos.0 - dimen.0 / 2.0, l.pos.1 - dimen.1 / 2.0);
                    adjust(&mut obj_bb, p, dimen);
                    objs.push(Obj {
                        pos: p,
                        sz: dimen,
                        lbl: None,
                    });
                } else if !e.spl.is_empty() {
                    // `addXLabel` with initObj = 1: a point object at the
                    // label's anchor — `edgeMidpoint` for the label and the
                    // xlabel, the spline ends for the port labels
                    let pos = match which {
                        3 => spl_tailpoint(&e.spl),
                        4 => spl_headpoint(&e.spl),
                        _ => spl_midpoint(&e.spl),
                    };
                    objs.push(Obj {
                        pos,
                        sz: (0.0, 0.0),
                        lbl: None,
                    });
                    let xi = xls.len();
                    xls.push(XLabel {
                        sz: dimen,
                        pos: l.pos,
                        set: false,
                    });
                    targets.push((ei, which));
                    let oi = objs.len() - 1;
                    objs[oi].lbl = Some(xi);
                }
            }
        }
    }
    if xls.is_empty() {
        return Ok(()); // `if (n_lbls == 0) return` (postproc.c:474)
    }
    // `addClusterObj` (postproc.c:371-386): a SET cluster label is an
    // obstacle too, added post-order over the `GD_clust` tree
    let paths: Vec<Vec<usize>> = clusters.iter().map(|(p, _)| p.clone()).collect();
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
    // `xlinitialize`: the R-tree scan order over the finished object array
    let items: Vec<((f64, f64), (f64, f64), (f64, f64))> = objs
        .iter()
        .map(|o| {
            let lsz = o.lbl.map(|l| xls[l].sz).unwrap_or_default();
            (o.pos, o.sz, lsz)
        })
        .collect();
    let candidate_order = xlabel::hilbert_candidate_order(&items, obj_bb)?;
    let force = late_bool(graph, "forcelabels", true);
    xlabel::place_labels(&mut objs, &mut xls, &candidate_order, force);
    // the tail loop (postproc.c:569-580): centres go back on the labels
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

/// The whole nop render-side pipeline (`init_nop`'s geometry plus the emit
/// preparation).
/// `GD_label` for a graph object on the nop path: the `do_graph_label`
/// record's dimension plus the placement state `nop_init_graphs`'s `lp` arm
/// and `place_graph_label` drive (input.c:830-874, postproc.c:734-759).
struct GraphLabel {
    dimen: (f64, f64),
    /// `GD_label_pos`: LABEL_AT_TOP 1, LEFT 2, RIGHT 4 (const.h:175-178)
    bits: u8,
    pos: (f64, f64),
    set: bool,
}

/// `do_graph_label` for a REGISTERED CLUSTER (`add_cluster`,
/// neatoinit.c:435-444): the subgraph's OWN `label` (the creation snapshot —
/// a root `label` set after the subgraph does not reach it), the subgraph's
/// own font, TOP by default (`input.c:843-850`) and `labeljust` at the
/// sides.  The render pass re-parses the text at emit time; here only the
/// dimension and the placement bits matter.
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

/// The render-side object setup in `emit_graph`'s breadth-first walk order
/// (emit.c:3555-3562): a node, then for each of its out-edges the head node
/// and the edge.  The draw-time diagnostics (unknown colors, `parseSegs`)
/// fire from `emit_node`/`emit_edge_graphics` in this order, and a node that
/// was already emitted is not resolved a second time, so the setup has to
/// follow the walk rather than run nodes-then-edges.
fn setup_objects(
    graph: &Graph,
    page_fill: &Paint,
    warned: &mut Vec<String>,
    boundary: &mut Option<String>,
    error_seen: &mut bool,
) -> (Vec<NodeRt>, Vec<EdgeRt>) {
    let n_nodes = graph.iter_nodes().count();
    let mut nodes: Vec<Option<NodeRt>> = (0..n_nodes).map(|_| None).collect();
    let mut edges: Vec<Option<EdgeRt>> = graph.edges.iter().map(|_| None).collect();
    // `agfstout`/`agnxtout`: per tail, ascending (head AGSEQ, edge AGSEQ)
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
    for (ei, e) in graph.edges.iter().enumerate() {
        out_edges[e.tail].push(ei);
    }
    for list in out_edges.iter_mut() {
        list.sort_by_key(|&ei| (graph.edges[ei].head, ei));
    }
    for id in 0..n_nodes {
        if nodes[id].is_none() {
            nodes[id] = Some(setup_node(graph, id, page_fill, warned, boundary, false, error_seen));
        }
        for &ei in &out_edges[id] {
            let head = graph.edges[ei].head;
            if nodes[head].is_none() {
                nodes[head] = Some(setup_node(graph, head, page_fill, warned, boundary, false, error_seen));
            }
            if edges[ei].is_none() {
                edges[ei] = Some(setup_edge(
                    graph,
                    &graph.edges[ei],
                    false,
                    edge_has_splines(graph, ei),
                    error_seen,
                ));
            }
        }
    }
    (
        nodes.into_iter().map(|n| n.expect("every node is set up")).collect(),
        edges.into_iter().map(|e| e.expect("every edge is set up")).collect(),
    )
}

pub fn from_graph_post_nop(graph: &Graph, target: ImageTarget, adjust_loud: bool) -> RichResult {
    // a new render job: job->loadimage.engine starts empty
    reset_loadimage_engine();
    // gvRenderJobs -> init_layering (emit.c:4218) runs once per graph, before
    // any job: the `layers` token list, `layerselect`, and the layersep
    // conflict warning all come from here
    let layers = layers::Layers::parse(graph);
    // gvRenderJobs runs init_job_pagination (emit.c:4294) before the emit
    // walk, so the pagedir warning precedes every emit-time warning
    warn_pagedir_ignored(graph);
    // firstlayer (emit.c:1125-1148): GVDEVICE_DOES_LAYERS decides whether the
    // walk visits one page per layer; a device without the bit warns and
    // collapses to a single page
    let plan = layers::plan(&layers, device_layers(), &output_langname());
    // emit_page resolves the background before any object (emit.c:3648-3653)
    let bg = background_paint(graph);
    // ... then draws the root label, whose fontcolor resolves before
    // emit_view's clusters and objects (emit.c:3653-3655, :1892)
    graph_label_font_diag(graph);
    // When `init_nop` reports `node %s in graph %s has no position` it returns
    // -1 before any of the layout tail — and before `nop_init_edges` and
    // `nop_init_graphs` —: `dot` still renders, but with every `ND_coord` at
    // the origin, `GD_bb` left at (0,0)-(0,0) and `GD_n_cluster` at 0.  The
    // port reads the same condition off the model: a non-`cluster` node
    // without a parsed `pos` is exactly `init_nop`'s failure, and
    // `gvc::layout` reports it without touching the graph.
    let layout_ok = nop_layout_ok(graph);
    // `nop_init_graphs` (neatoinit.c:455-495): the clusters that declared a
    // `bb` register in `GD_clust` order.  Collected here because emit_view's
    // cluster phase (emit.c:3513-3515) resolves every cluster's style, colors
    // and label before emit_graph walks the nodes and edges; the translate
    // below only moves their boxes.
    let mut clusters: Vec<(Vec<usize>, ((f64, f64), (f64, f64)))> = if layout_ok {
        crate::common::cluster::registered(graph)
    } else {
        Vec::new()
    };
    let cluster_paths: Vec<Vec<usize>> = clusters.iter().map(|(p, _)| p.clone()).collect();
    // the nop engine leg parsed (and printed for) every label and xlabel
    // already - `layout/nop.rs` runs C's `common_init_node` and
    // `common_init_edge` before `init_nop` - so this render-side re-parse
    // stays silent; the recorded error level came from the engine
    let mut error_seen = false;
    let cluster_draws = cluster_draw_pass(graph, &cluster_paths, &mut error_seen);
    let mut warned: Vec<String> = Vec::new();
    let mut boundary: Option<String> = None;
    // the job's current fill when the node walk starts: `emit_background`
    // left it at the canvas color (emit.c:1522), or at DEFAULT_FILL when
    // there is no canvas box (a transparent background, emit.c:1497)
    let page_fill = match &bg {
        Some((fill, _, _)) => fill.clone(),
        None => Paint::Str(DEFAULT_FILL.into()),
    };
    let (mut nodes, mut edges) =
        setup_objects(graph, &page_fill, &mut warned, &mut boundary, &mut error_seen);

    // ports (common_init_edge's tail): the shape's portfn on the endpoint
    for (i, e) in graph.edges.iter().enumerate() {
        let tailport = e.attrs.get("tailport").unwrap_or("");
        let headport = e.attrs.get("headport").unwrap_or("");
        edges[i].tail_port = port_of(&nodes[e.tail], tailport);
        edges[i].head_port = port_of(&nodes[e.head], headport);
    }

    // init_nop: compute_bb, then neato_translate when the lower left is not
    // at the origin, then neato_set_aspect's ND_coord copy.
    //
    // `user_pos` cached the attribute values in points; C stores ND_pos in
    // inches (PSinputscale = 72) and multiplies back on the way to ND_coord
    const P_SIN: f64 = 72.0;
    let mut pos: Vec<(f64, f64)> = (0..nodes.len())
        .map(|i| match graph.layout.pos_attr.get(i).copied().flatten() {
            Some([x, y]) => (x / P_SIN, y / P_SIN),
            None => (0.0, 0.0),
        })
        .collect();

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
    // the raw attribute numbers only: `publish_nop_geometry` replaces
    // `Layout::splines` with the emitted, translated copy, and this pass does
    // its own `neato_translate` — reading that copy back would translate the
    // spline twice.  `Layout::user_splines` is `nop_init_edges`' own cache,
    // filled exactly when C installs a user spline (Nop > 1 + a parsed `pos`)
    let user_spl: Vec<Option<Vec<spline::Bezier>>> = graph
        .layout
        .user_splines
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
    // its main label and its three exterior records from `lp`/`xlp`/`head_lp`/
    // `tail_lp` (`set_label`, :186-193)
    fn set_label(ge: &crate::cgraph::model::Edge, name: &str, l: Option<&mut TextLabel>) {
        let Some(l) = l else { return };
        if let Some(v) = ge.attrs.get(name)
            && let Some((x, y)) = crate::common::strconv::c_scan_lf_pair(v)
        {
            l.pos = (x, y);
            l.set = true;
        }
    }
    for ((e, ge), spl) in edges
        .iter_mut()
        .zip(graph.edges.iter())
        .zip(user_spl.iter())
    {
        let Some(spls) = spl else { continue };
        if spls.is_empty() {
            continue;
        }
        set_label(ge, "lp", e.label.as_mut());
        set_label(ge, "xlp", e.xlabel.as_mut());
        set_label(ge, "head_lp", e.head_label.as_mut());
        set_label(ge, "tail_lp", e.tail_label.as_mut());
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

    // `do_graph_label(subg)` builds each cluster label; the `lp` arm then
    // positions it.
    let mut cluster_labels: Vec<Option<GraphLabel>> = clusters
        .iter()
        .map(|(path, _)| make_cluster_label(graph, path))
        .collect();
    for (i, (path, _)) in clusters.iter().enumerate() {
        let Some(l) = cluster_labels[i].as_mut() else {
            continue;
        };
        // neatoinit.c:487-493: `sscanf(s, "%lf,%lf", &x, &y) == 2`
        if let Some(lp) = graph.subgraph(path).attrs.own.get("lp")
            && let Some((x, y)) = crate::common::strconv::c_scan_lf_pair(lp)
        {
            l.pos = (x, y);
            l.set = true;
        }
    }

    // `do_graph_label` (input.c:830-874) at graph init: the ROOT label's
    // record.  `nop_init_graphs`'s root arm (:483-488) applies the `lp`
    // position before `compute_bb`, which folds a SET label into the page.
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

    // `adjustNodes` (adjust.c:999): `normalize`, `simpleScale` and the
    // overlap solvers run before `compute_bb`, so every node position on this
    // page depends on them.  `init_nop` reaches the call only when
    // `adjust && Nop == 1 && !haveBackground` (neatoinit.c:539) and with at
    // least two nodes (adjust.c:903); `init_nop` returns -1 before it when a
    // node has no position (neatoinit.c:527-533), so a failed layout never
    // adjusts and C still renders the failure page.
    let mut did_adjust = false;
    if boundary.is_none() && layout_ok {
        match adjust_nop_positions(graph, &nodes, &mut pos, &edges, adjust_loud) {
            Ok(moved) => did_adjust = moved,
            Err(text) => {
                if boundary.is_none() {
                    boundary = Some(text);
                }
            }
        }
    }
    // `if (didAdjust) { if (GD_label(g)) GD_label(g)->set = false; }`
    // (neatoinit.c:543-548): an adjusted drawing drops a SET root label
    // before `compute_bb` folds it in.  The ortho family hard-sets `ret = 0`
    // (adjust.c:923-932), so a pure ortho move does NOT clear it.
    if did_adjust
        && let Some(gl) = root_label.as_mut()
    {
        gl.set = false;
    }

    // compute_bb (utils.c:633) expands over the spline points and *set* edge
    // labels of every out-edge, after the nodes, then over the cluster boxes
    // and a SET root label
    let cluster_boxes: Vec<((f64, f64), (f64, f64))> =
        clusters.iter().map(|(_, bb)| *bb).collect();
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
    // `bool translate = !mapbool(agget(g, "notranslate"))` (neatoinit.c:520)
    if layout_ok
        && !late_bool(graph, "notranslate", false)
        && (bb.0.0 != 0.0 || bb.0.1 != 0.0)
    {
        nop_translate(
            &mut pos,
            &mut edges,
            &mut bb,
            &mut clusters,
            &mut cluster_labels,
            &mut root_label,
        );
    }
    // `neato_set_aspect` -> `_neato_set_aspect` (neatosplines.c:1019-1102):
    // both nop levels run it.  A shift OR an adjust makes `init_nop` throw
    // away every user spline (`freeEdgeInfo`, neatoinit.c:578-582).
    let did_shift = layout_ok
        && nop_aspect(
            graph,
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

    // P24: a `pos` of `inf`/`nan` parses fine (C's `%lf` reads them), and the
    // resulting extent drives C's page arithmetic into undefined behavior —
    // probed: `-Tsvg` prints `(int)`-cast garbage (`-2147483648pt`), `-Tplain`
    // prints `inf`, and this port's own geometry passes would not terminate.
    // Refuse instead of emitting garbage.
    let extent_finite =
        bb.0.0.is_finite() && bb.0.1.is_finite() && bb.1.0.is_finite() && bb.1.1.is_finite();
    if boundary.is_none() && layout_ok && !extent_finite {
        boundary = Some(
            "the drawing extent is not finite (inf/nan in a pos attribute): C's page arithmetic is undefined there"
                .to_string(),
        );
    }

    // `posEdges` (neatoinit.c:365-391, :578-582): `AllEdges` means every root
    // edge carried a user spline and `spline_edges0` never runs — so neither
    // does `addEdgeLabels`, and the port labels wait for `addXLabels`
    let pos_edges_all = !edges.is_empty() && edges.iter().all(|e| !e.spl.is_empty());

    // spline_edges0(g, false): every non-self edge is a straight line, self
    // loops go through selfRight; equivalence classes coalesce parallels
    if layout_ok && extent_finite {
        // splineEdges' resolvePorts: dyna ports (`_`) pick the side of their
        // box closest to the other endpoint
        for e in edges.iter_mut() {
            let (tail, head) = (e.tail, e.head);
            if e.tail_port.dyna {
                // compassPort's `bp == NULL` box: ND_lw on BOTH x-sides
                // (shapes.c:2724-2731), never ND_rw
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
                // compassPort's `bp == NULL` box: ND_lw on BOTH x-sides
                // (shapes.c:2724-2731), never ND_rw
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
        }
        // `spline_edges0`: `EDGE_TYPE(gp)` is the `et` the label solver
        // reads back as `HAVE_EDGE` (postproc.c:399); a non-`line` value is
        // a loud boundary (the port routes straight edges only)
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
                !graph.layout.geometry_published,
            );
            // `addEdgeLabels` (neatosplines.c:229/655, routespl.c:1038):
            // every edge that ends up with a spline places its port labels —
            // positions and `updateBB` only, so a post-pass matches C's
            // per-edge calls
            if !pos_edges_all {
                for (ei, e) in edges.iter_mut().enumerate() {
                    if !e.spl.is_empty() {
                        make_port_labels(graph, ei, e, &mut bb);
                    }
                }
            }
        }

        // `gv_postprocess`'s `place_graph_label` (postproc.c:734-759): the
        // clusters' unset labels are positioned inside their own boxes first,
        // so `addXLabels` can treat them as obstacles
        place_cluster_labels(&clusters, &mut cluster_labels);
        // `gv_postprocess`'s `addXLabels` (postproc.c:616): place the unset
        // node `xlabel`s and edge labels, growing the box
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

    // `gv_postprocess`'s root graph label (postproc.c:617-660):
    // `do_graph_label` sized the record at graph init; the box grows by the
    // PAD'd dimen (`XPAD += 4*GAP`, `YPAD += 2*GAP`, GAP = 4) and
    // `place_root_label` centers it.  `init_nop` returns -1 before
    // `gv_postprocess` when a node has no position, so a failed layout keeps
    // the calloc'd (0,0) position and the empty box - the reference still
    // draws the label there (emit.c:3653).
    let glabel: Option<((f64, f64), (f64, f64))> = root_label.as_mut().map(|gl| {
        if !(layout_ok && extent_finite) {
            return ((0.0, 0.0), gl.dimen);
        }
        // a SET label (the `lp` arm) is already placed, and its box is
        // already in `compute_bb` — C's `!GD_label(g)->set` skips it here
        if gl.set {
            return (gl.pos, gl.dimen);
        }
        // postproc.c:619-621: `dimen = GD_label(g)->dimen; PAD(dimen)`
        let padded = (gl.dimen.0 + 4.0 * GAP, gl.dimen.1 + 2.0 * GAP);
        bb = crate::common::postproc::grow_bb_for_root_label(bb, padded, gl.bits);
        let p = crate::common::postproc::place_root_label_pos(gl.bits, bb, padded);
        (p, gl.dimen)
    });

    // init_job_viewport's `viewport` (emit.c:3394-3416) replaces the page's
    // view size, zoom and focus; the defaults - the padded span scaled by the
    // `size` fit and the bb center - are what paginate_view builds when the
    // attribute is absent or converts nothing.
    let viewport = viewport_of(
        graph,
        &bb,
        size_zoom_of(graph, &bb, init_job_pad(graph)),
        |name| {
            graph
                .iter_nodes()
                .find(|(_, n)| n.name == name)
                .and_then(|(id, _)| nodes.get(id))
                .map(|n| (n.coord.0, n.coord.1))
        },
    );

    // `job->rotation` — landscape orientation (`rotate`=90, `orientation`
    // beginning with 'l'/'L', or a true `landscape`; input.c:692-696).  The
    // svg core rotates through the group transform and swaps the page axes;
    // the prims stay in graph units.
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

    // emit_graph: pagination (with the size fit), then the breadth-first
    // emit walk
    let zoom = size_zoom_of(graph, &bb, init_job_pad(graph));
    let page = paginate_view(
        &bb,
        zoom,
        if landscape { 90 } else { 0 },
        init_job_pad(graph),
        init_job_margin(graph),
        graph_centered(graph),
        init_job_dpi(graph),
        viewport,
        crate::render::size_points(graph.attr(&[], AttrCat::Graph, "size")),
    );

    // emit_graph's prefix: the root graph label right after the background
    // (emit.c:3657) and then `emit_view`'s clusters, which C lays down before
    // the nodes and edges (emit.c:3513-3515).  The root anchor opened in the
    // page header closes after both (emit.c:3664-3665).
    let mut base_prefix: Vec<Prim> = Vec::new();
    let root_label_text = if let Some((pos, dimen)) = glabel {
        graph_label_prims(graph, pos, dimen, &mut base_prefix)
    } else {
        None
    };
    base_prefix.push(Prim::CloseGraphAnchor);
    // getObjId on the root: the page group's id on the first layer, and the
    // stem every later layer prefixes with its own name
    let root_id = root_obj_id(graph, root_label_text.as_deref());
    let cluster_geoms: Vec<crate::cgraph::model::ClusterGeom> = clusters
        .iter()
        .enumerate()
        .map(|(i, (_, bb))| {
            let label = cluster_labels[i]
                .as_ref()
                .filter(|l| l.set)
                .map(|l| (l.pos, l.dimen));
            crate::cgraph::model::ClusterGeom {
                bb: *bb,
                label_pos: label.map(|(p, _)| p),
                label_dimen: label.map(|(_, d)| d),
            }
        })
        .collect();
    let layer_pages = emit_layer_pages(
        graph,
        &nodes,
        &edges,
        &page,
        bg,
        &base_prefix,
        &cluster_paths,
        &cluster_draws,
        &cluster_geoms,
        target,
        &mut boundary,
        &layers,
        &plan,
        &root_id,
    );
    let prims = layer_pages
        .first()
        .map(|p| p.prims.clone())
        .unwrap_or_default();

    // initObjMapData on the root graph (emit.c:320-341): the anchor rides
    // href/URL, tooltip, target — every value substituted as a graph object
    // (labels.c:295-301, so \L is the label text), the tooltip defaulting to
    // that same text when the attribute is absent
    let graph_map = {
        let subst = |v: &str| text::subst_obj_graph(&graph.name, root_label_text.as_deref(), v, true);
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
        // getObjId on the root: the explicit `id` attribute, else graph0
        let graph_id = root_obj_id(graph, root_label_text.as_deref());
        if url.is_some() || tooltip_attr.is_some() {
            Some((graph_id.clone(), url, tooltip, target))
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
    }
}

/// The whole dot-engine render pipeline — the placed-geometry twin of
/// [`from_graph_post_nop`].  Engine-blind (P23): every coordinate comes off
/// the [`crate::cgraph::model::Layout`] rows the engine filled at the handoff
/// ([`crate::layout::dot::dotinit::attach_layout_rows`]) — placed `ND_coord`
/// (post-translate), routed `ED_spl`, the label records' positions, `GD_bb`
/// and the clusters' emit records.  Nothing here routes or places; the shape
/// and label *drawing* (the polygon/record/HTML emitters) is the shared
/// [`emit`] stack.
pub fn from_graph_post_dot(graph: &Graph, target: ImageTarget) -> RichResult {
    // a new render job: job->loadimage.engine starts empty
    reset_loadimage_engine();
    // gvRenderJobs -> init_layering (emit.c:4218) runs once per graph, before
    // any job: the `layers` token list, `layerselect`, and the layersep
    // conflict warning all come from here
    let layers = layers::Layers::parse(graph);
    // gvRenderJobs runs init_job_pagination (emit.c:4294) before the emit
    // walk, so the pagedir warning precedes every emit-time warning
    warn_pagedir_ignored(graph);
    // firstlayer (emit.c:1125-1148): GVDEVICE_DOES_LAYERS decides whether the
    // walk visits one page per layer; a device without the bit warns and
    // collapses to a single page
    let plan = layers::plan(&layers, device_layers(), &output_langname());
    // emit_page resolves the background before any object (emit.c:3648-3653)
    let bg = background_paint(graph);
    // ... then draws the root label, whose fontcolor resolves before
    // emit_view's clusters and objects (emit.c:3653-3655, :1892)
    graph_label_font_diag(graph);
    // emit_view's cluster phase (emit.c:3513-3515): every cluster's style,
    // colors and label resolve before emit_graph walks the nodes and edges
    // the dot pipeline parsed (and printed for) every html label engine-side
    // (dotinit's make_node_label / common_init_edge); this render-side
    // re-parse stays silent
    let mut error_seen = false;
    let cluster_draws = cluster_draw_pass(graph, &graph.layout.cluster_paths, &mut error_seen);
    let mut warned: Vec<String> = Vec::new();
    let mut boundary: Option<String> = None;
    // the job's current fill when the node walk starts: `emit_background`
    // left it at the canvas color (emit.c:1522), or at DEFAULT_FILL when
    // there is no canvas box (a transparent background, emit.c:1497)
    let page_fill = match &bg {
        Some((fill, _, _)) => fill.clone(),
        None => Paint::Str(DEFAULT_FILL.into()),
    };
    let (mut nodes, mut edges) =
        setup_objects(graph, &page_fill, &mut warned, &mut boundary, &mut error_seen);

    // ND_coord: the placed row (points, already translated by
    // dotneato_postprocess).  A node the engine did not place reads the
    // origin — C's zeroed record.  The `ND_lw/ND_rw/ND_ht` rows ride
    // `node_geom` when the engine wrote them: poly_gencode scales the
    // shape's vertices by `xsize = (ND_lw+ND_rw)/INCH2PS(ND_width)` /
    // `ysize = ND_ht/INCH2PS(ND_height)` (shapes.c:2950-2951), which is the
    // identity for dot (its lw/rw/ht are the poly pair) and the treemap cell
    // for patchwork (allium InitNodeClobberRule).
    for (id, n) in nodes.iter_mut().enumerate() {
        n.coord = graph.layout.pos.get(id).copied().flatten().unwrap_or((0.0, 0.0));
        if let Some(geom) = graph.layout.node_geom.get(id).copied().flatten() {
            n.lw = geom.lw;
            n.rw = geom.rw;
            n.ht = geom.ht;
        }
        // output.c:309-313 — the node `xlp` row, set only when the solver
        // placed it; emit_node draws a set ND_xlabel (emit.c:1829-1830)
        if let Some(pos) = graph.layout.node_xlabel_pos.get(id).copied().flatten()
            && let Some(xl) = n.xlabel.as_mut()
        {
            xl.pos = pos;
            xl.set = true;
        }
    }

    // ED_spl per edge, and the label positions.  An edge the engine gave no
    // ED_label record (patchwork's init never runs common_init_edge, so the
    // record stays NULL) drops its attr-derived label — `edge_in_box`'s
    // label arm (emit.c:2686) reads the record, not the attribute.  The
    // xlabel row is SET-gated (output.c:382-386), so its None ⇔ not placed ⇔
    // not drawn (emit.c:2891) — dropping the attr-derived record there is
    // emit-equivalent.
    for (ei, e) in edges.iter_mut().enumerate() {
        if graph.layout.edge_label_pos.get(ei).copied().flatten().is_none() {
            e.label = None;
        }
        if graph.layout.edge_xlabel_pos.get(ei).copied().flatten().is_none() {
            e.xlabel = None;
        }
        if let Some(spl) = graph.layout.splines.get(ei).and_then(|s| s.as_ref()) {
            e.spl = spl
                .list
                .iter()
                .map(|b| spline::Bezier {
                    list: b.list.clone(),
                    sflag: b.sflag,
                    eflag: b.eflag,
                    sp: b.sp,
                    ep: b.ep,
                })
                .collect();
        }
        // output.c:377-381 — the edge label's lp whenever the record exists;
        // emit_edge_label draws only a `set` record (emit.c:2889), so the
        // set bit rides its own row
        if let Some(pos) = graph.layout.edge_label_pos.get(ei).copied().flatten()
            && let Some(l) = e.label.as_mut()
        {
            l.pos = pos;
            l.set = graph.layout.edge_label_set.get(ei).copied().unwrap_or(false);
        }
        // output.c:382-386 — the xlabel's `xlp` whenever the solver placed
        // it; emit_edge_label draws only a `set` record (emit.c:2891)
        if let Some(pos) = graph.layout.edge_xlabel_pos.get(ei).copied().flatten()
            && let Some(l) = e.xlabel.as_mut()
        {
            l.pos = pos;
            l.set = true;
        }
    }

    // The head/tail (port) label records were built by `setup_edge`; the
    // engine placed them, so the emit rows carry their position and `set`
    // (output.c:387-396 prints `head_lp`/`tail_lp` for a SET record only).
    for ei in 0..edges.len() {
        if let Some(pos) = graph.layout.head_label_pos.get(ei).copied().flatten()
            && let Some(l) = edges[ei].head_label.as_mut()
        {
            l.pos = pos;
            l.set = graph.layout.head_label_set.get(ei).copied().unwrap_or(false);
        }
        if let Some(pos) = graph.layout.tail_label_pos.get(ei).copied().flatten()
            && let Some(l) = edges[ei].tail_label.as_mut()
        {
            l.pos = pos;
            l.set = graph.layout.tail_label_set.get(ei).copied().unwrap_or(false);
        }
    }

    // The placed bounding box drives the page; the emit clip is the page box
    // (`paginate`), as in the nop pipeline.
    let bb = graph.layout.bb;

    // emit_graph's prefix: the root graph label, the root anchor's close,
    // then the cluster groups (emit.c:3653-3665 draws GD_label right after
    // the background and ends the anchor before emit_view, whose clusters
    // precede the nodes, emit.c:3513-3515).
    let mut base_prefix: Vec<Prim> = Vec::new();
    let root_label_text = if let (Some(pos), Some(dimen)) =
        (graph.layout.root_label_pos, graph.layout.root_label_dimen)
    {
        graph_label_prims(graph, pos, dimen, &mut base_prefix)
    } else {
        None
    };
    base_prefix.push(Prim::CloseGraphAnchor);
    // getObjId on the root: the page group's id on the first layer, and the
    // stem every later layer prefixes with its own name
    let root_id = root_obj_id(graph, root_label_text.as_deref());
    // the cluster pass itself runs inside emit_layer_pages, once per layer
    // (emit.c:3513-3515 is inside emit_view, i.e. inside the layer loop)

    // init_job_viewport's `viewport` (emit.c:3394-3416) — the same override
    // the nop pipeline applies.
    let viewport = viewport_of(
        graph,
        &bb,
        size_zoom_of(graph, &bb, init_job_pad(graph)),
        |name| {
            graph
                .iter_nodes()
                .find(|(_, n)| n.name == name)
                .and_then(|(id, _)| nodes.get(id))
                .map(|n| (n.coord.0, n.coord.1))
        },
    );

    // `job->rotation` — landscape orientation (`rotate`=90, `orientation`
    // beginning with 'l'/'L', or a true `landscape`; input.c:692-696)
    let landscape = match graph.attr(&[], AttrCat::Graph, "rotate") {
        Some(r) => text::c_atoi(r) == 90,
        None => match graph.attr(&[], AttrCat::Graph, "orientation") {
            Some(o) => o.starts_with('l') || o.starts_with('L'),
            None => graph
                .attr(&[], AttrCat::Graph, "landscape")
                .is_some_and(shape::mapbool),
        },
    };

    let zoom = size_zoom_of(graph, &bb, init_job_pad(graph));
    let page = paginate_view(
        &bb,
        zoom,
        if landscape { 90 } else { 0 },
        init_job_pad(graph),
        init_job_margin(graph),
        graph_centered(graph),
        init_job_dpi(graph),
        viewport,
        crate::render::size_points(graph.attr(&[], AttrCat::Graph, "size")),
    );

    // initObjMapData on the root graph (emit.c:320-341): the anchor rides
    // href/URL, tooltip, target — every value substituted as a graph object
    // (labels.c:295-301, so \L is the label text), the tooltip defaulting to
    // that same text when the attribute is absent
    let graph_map = {
        let subst = |v: &str| text::subst_obj_graph(&graph.name, root_label_text.as_deref(), v, true);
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
        // getObjId on the root: the explicit `id` attribute, else graph0
        let graph_id = root_obj_id(graph, root_label_text.as_deref());
        if url.is_some() || tooltip_attr.is_some() {
            Some((graph_id.clone(), url, tooltip, target))
        } else {
            None
        }
    };

    let layer_pages = emit_layer_pages(
        graph,
        &nodes,
        &edges,
        &page,
        bg,
        &base_prefix,
        &graph.layout.cluster_paths,
        &cluster_draws,
        &graph.layout.clusters,
        target,
        &mut boundary,
        &layers,
        &plan,
        &root_id,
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
    }
}

/// The draw state emit_clusters resolves before it paints (emit.c:3777-3930):
/// the filtered style words and their gvrender_set_style notices, the
/// fill/pen/gradient colors, the striped segments and the label record.
/// Resolution prints the draw-time diagnostics, so the plan pass runs in
/// emit_view's cluster phase - before emit_graph's node/edge walk
/// (emit.c:3513-3515) - and the prim build only paints.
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

/// C: emit_clusters's per-cluster resolution (emit.c:3777-3930) without the
/// geometry: checkClusterStyle + gvrender_set_style, the colors and the label
/// record, in C's order.
fn cluster_draw(graph: &Graph, path: &[usize], error_seen: &mut bool) -> ClusterDraw {
    let sg = graph.subgraph(path);
    let scheme = object_colorscheme(
        sg.attrs.own.get("colorscheme"),
        graph.attr(&[], AttrCat::Graph, "colorscheme"),
    );
    // the style words (checkClusterStyle, emit.c:3735-3776): filled stays in
    // the renderer list, radial/striped/rounded are removed
    let (style_words, style_error) = parse_style(sg.attrs.own.get("style").unwrap_or(""));
    // checkClusterStyle parses once, so a malformed list reports once
    if let Some(err) = &style_error {
        crate::common::err_stderr(err);
        *error_seen = true;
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
    // gvrender_set_style (gvrender.c:483-516) over the filtered list, in
    // order: `setlinewidth` reads the buffer text after it (its `next`),
    // which is never a list entry of its own
    for w in &pen_words {
        if !is_pen_style_word(&w.text) {
            crate::common::warn_stderr(&format!(
                "gvrender_set_style: unsupported style {} - ignoring\n",
                w.text
            ));
        }
    }
    let node_style = NodeStyle::from_words(&pen_words);
    // C reads every one of these through agget(sg, ...), which walks the
    // subgraph's inheritance chain to the root (emit.c:3837-3850)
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
                    .map(|d| d.defval.as_str())
                    .filter(|v| !v.is_empty())
            })
    };
    let color = attr("color");
    let pencolor = attr("pencolor").or(color).unwrap_or(DEFAULT_COLOR);
    let mut fillcolor = attr("fillcolor").or(color).map(str::to_string);
    // emit.c:3846 - (filled == 0 || !fillcolor) && bgcolor
    if !filled || fillcolor.is_none() {
        if let Some(bg) = attr("bgcolor") {
            fillcolor = Some(bg.to_string());
            filled = true;
        }
    }
    let fill_name = fillcolor.as_deref().unwrap_or(DEFAULT_FILL).to_string();
    let mut gradient = None;
    let fill = if filled {
        match find_stop_color(&fill_name) {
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
    // emit.c:3854-3858 - G_penwidth feeds gvrender_set_penwidth AFTER
    // gvrender_set_style, so the attribute wins over the words
    let penwidth = node_style.drawn_penwidth(penwidth_attr.unwrap_or(1.0), penwidth_attr.is_some());
    // emit.c:3867/3883 - late_int(sg, G_peripheries, 1, 0)
    let peripheries = match attr("peripheries") {
        Some(p) if !p.is_empty() => match crate::common::strconv::c_strtol(p) {
            Some(v) if v <= i32::MAX as i64 => v.max(0) as i32,
            _ => 1,
        },
        _ => 1,
    };
    // the pen resolves only where C sets it (emit.c:3884-3910): the arms that
    // draw a periphery; the fill-only arm paints "transparent" unlooked-up
    let pen = (peripheries != 0).then(|| to_paint(color::resolve(&scheme, pencolor)));
    // emit.c:3881-3906 - stripedBox runs after set_pencolor
    let (stripes, rv) = if striped {
        striped_segs(&fill_name, &scheme)
    } else {
        (Vec::new(), 0)
    };
    if rv > 1 {
        // agerr(AGPREV, "in cluster %s\n", ...): the bytes continue parseSegs'
        // unterminated warning and the level stays the one that message set
        // (2 = error, 3 = warning)
        crate::common::prev_stderr(&format!("in cluster {}\n", sg.name));
        if rv == 2 {
            crate::common::bump_max_error();
        }
    }
    // emit.c:3920-3921 - emit_label(job, EMIT_CLABEL, lab)
    let label = match sg.attrs.own.get("label").filter(|l| !l.is_empty()) {
        Some(raw) => {
            let font = text::graph_font_at(graph, path);
            let mut quiet = html::HtmlDiag::new(false);
            Some(text::make_graph_label_at(graph, path, raw, &font, &mut quiet))
        }
        None => None,
    };
    // emit_label draws the label (emit.c:3920-3921) inside emit_clusters, so
    // its pen and html color resolutions belong to the cluster phase - before
    // emit_graph's node and edge walk.  Run the same painter into a scratch
    // buffer now: color::resolve dedupes each notice, so the real draw below
    // stays silent.  (The record's geometry is not final yet; only the
    // diagnostics matter here.)
    if let Some(label) = &label {
        let mut scratch = Vec::new();
        emit_plain_label(&mut scratch, label, &scheme, None);
    }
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
    }
}

/// emit_view's cluster phase (emit.c:3513-3515): every cluster resolves its
/// style, colors and label before emit_graph walks the nodes and edges.
fn cluster_draw_pass(
    graph: &Graph,
    paths: &[Vec<usize>],
    error_seen: &mut bool,
) -> Vec<ClusterDraw> {
    fn walk(
        graph: &Graph,
        paths: &[Vec<usize>],
        children: &[Vec<usize>],
        slots: &[usize],
        draws: &mut [Option<ClusterDraw>],
        error_seen: &mut bool,
    ) {
        for &i in slots {
            draws[i] = Some(cluster_draw(graph, &paths[i], error_seen));
            walk(graph, paths, children, &children[i + 1], draws, error_seen);
        }
    }
    let children = crate::render::plain::cluster_tree(paths);
    let mut draws: Vec<Option<ClusterDraw>> = (0..paths.len()).map(|_| None).collect();
    walk(graph, paths, &children, &children[0], &mut draws, error_seen);
    draws
        .into_iter()
        .map(|d| d.expect("every cluster is planned"))
        .collect()
}

/// stripedBox's color half (emit.c:549-638): parseSegs' notices and one
/// resolved paint per stripe, in segment order.  The flag marks the segment
/// that closes on the box's own edge.
fn striped_segs(clrs: &str, scheme: &color::ColorScheme) -> (Vec<(f64, Paint, bool)>, i32) {
    let (segs, rv) = parse_segs(clrs);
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

/// `emit_clusters` (emit.c:3777-3947) — the cluster groups, recursively, in
/// `GD_clust` order: `svg_begin_cluster`'s group, the box (per
/// `checkClusterStyle`'s words and the peripheries/fill decision: a plain
/// box, `round_corners`, or `stripedBox` plus its outline), the cluster
/// label, then the nested clusters (emit.c:3940-3941, clusters before nodes
/// and edges).  `slots` names the table entries this call
/// emits — the root call receives the root-level clusters, a cluster's
/// recursion its `GD_clust(subg)` children.
///
/// The cluster tree is NOT the model-path prefix tree: a cluster nested
/// inside a NON-cluster subgraph registers in the ROOT's `GD_clust`
/// (`collapse_sets` recurses with `rg` unchanged through the non-cluster
/// levels, rank.c:351-366, so `make_new_cluster(root, subg)` runs there),
/// which is why `cluster_paths` — the `GD_clust`-tree preorder the attach
/// builds — carries it at all.  C's emit iterates `GD_clust(g)` per graph
/// and never consults the model path, so the children here are the nearest
/// registered cluster ancestor's slots.

fn emit_clusters_prims(
    graph: &Graph,
    paths: &[Vec<usize>],
    draws: &[ClusterDraw],
    geoms: &[crate::cgraph::model::ClusterGeom],
    cluster_children: &[Vec<usize>],
    ranks: &[usize],
    slots: &[usize],
    out: &mut Vec<Prim>,
    boundary: &mut Option<String>,
    layer: Option<&layers::LayerSel<'_>>,
) {
    // layerPagePrefix (emit.c:196-205), as for nodes and edges
    let pfx = layer
        .and_then(layers::LayerSel::id_prefix)
        .unwrap_or_default();
    for &i in slots {
        let path = &paths[i];
        // emit.c:3792 — `emit_clusters` skips an out-of-layer cluster AND its
        // whole subtree (the recursion sits below this check)
        if let Some(s) = layer
            && !layers::clust_in_layer(graph, path, s)
        {
            continue;
        }
        // the emitted cluster id is `clust<AGSEQ>` (getObjId, emit.c:229-247)
        // — the subgraph's *creation* sequence per main graph, stamped by the
        // model at `agopen1` (graph.c:82-83).  A non-cluster subgraph created
        // before a cluster shifts the number, so a per-emit-walk counter does
        // not spell it (weed A A5: `graph { {rank=same; d} subgraph
        // cluster_7 { b } }` is clust2, not clust1).
        let my_seq = graph.subgraph(path).seq;
        let geom = &geoms[i];
        let sg = graph.subgraph(path);
        // the resolved draw state (see cluster_draw): the plan pass already
        // ran the resolution in emit_view's cluster phase, so this build only
        // paints - nothing resolves (or warns) twice
        let d = &draws[i];
        let scheme = &d.scheme;
        let filled = d.filled;
        let rounded = d.rounded;
        let striped = d.striped;
        let peripheries = d.peripheries;
        let style = d.style.clone();
        let pen_paint = || d.pen.clone().unwrap_or_else(|| Paint::Str("none".into()));
        // gvrender.c:524-604 gates every drawing call on
        // `job->obj->pen != PEN_NONE`, and gvrender_set_style maps `invis`
        // to PEN_NONE (gvrender.c:497).  A node and an edge short-circuit
        // before their group (emit.c:1816-1821, :3056-3064), so a cluster is
        // the one object whose box and label are suppressed here — its group,
        // its CDraw role and its map anchor still emit (emit.c:3799-3803,
        // :3923-3932).
        let invisible = style.pen == Pen::None;
        let mut children: Vec<Prim> = Vec::new();
        // C reads these through agget(sg, ...), which walks the subgraph's
        // inheritance chain to the root (emit.c:3837-3850)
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
                        .map(|d| d.defval.as_str())
                        .filter(|v| !v.is_empty())
                })
        };
        let ll = geom.bb.0;
        let ur = geom.bb.1;
        // gvrender_box (gvrender.c): LL, UL, UR, LR
        let box_pts = vec![ll, (ll.0, ur.1), ur, (ur.0, ll.1)];
        if invisible {
            // gvrender_polygon / gvrender_ellipse / gvrender_polyline /
            // gvrender_textspan all return early on PEN_NONE
        } else if rounded {
            // emit.c:3867-3880 — doPerim || filled; the pen goes transparent
            // when only the fill draws.  AF is C's corner order
            // (LL, LR, UR, UL), not the box order.
            if peripheries != 0 || filled {
                let af = [ll, (ur.0, ll.1), ur, (ll.0, ur.1)];
                let rstyle = Style {
                    stroke: if peripheries != 0 {
                        pen_paint()
                    } else {
                        Paint::Str("none".into())
                    },
                    ..style.clone()
                };
                round_corners(
                    &mut children,
                    &af,
                    rstyle,
                    PolyStyle {
                        rounded: true,
                        ..Default::default()
                    },
                    filled,
                );
            }
        } else if striped {
            // emit.c:3881-3906 — stripedBox paints the stripes at THIN_LINE,
            // then the plain unfilled box at the object's own penwidth
            let sstyle = Style {
                stroke: if peripheries != 0 {
                    pen_paint()
                } else {
                    Paint::Str("none".into())
                },
                ..style.clone()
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
                    ..style.clone()
                },
                filled,
            });
        } else if filled {
            // emit.c:3912-3915 — no periphery, fill only, transparent pen
            let mut fill_style = d.style.clone();
            fill_style.pen = Pen::Solid;
            children.push(Prim::Polygon {
                pts: box_pts,
                style: fill_style,
                filled: true,
            });
        }
        // the cluster label (emit.c:3920-3921)
        // the label record the plan pass built (emit.c:3920-3921); it draws
        // only when the engine placed it
        let clabel = if let (Some(pos), Some(dimen)) = (geom.label_pos, geom.label_dimen)
            && let Some(label) = &d.label
        {
            let mut label = label.clone();
            label.pos = pos;
            label.dimen = dimen;
            label.set = true;
            Some(label)
        } else {
            None
        };
        // emit_begin_cluster's initObjMapData (emit.c:3767): the cluster's
        // map state, read through `agget` — so the nearest ancestor's value
        // wins (a root `href` reaches every cluster).  getObjId
        // (emit.c:219-223) takes the cluster's explicit `id` attribute
        // (substituted, emit.c:176) over `clust<AGSEQ>`.
        let ltext = clabel.as_ref().map(|l| l.text.clone());
        let subst = |v: &str| text::subst_obj_graph(&sg.name, ltext.as_deref(), v, true);
        let curl = attr("href").or_else(|| attr("URL")).map(|v| subst(v));
        let ctarget = attr("target").map(|v| subst(v));
        let ctooltip_attr = attr("tooltip");
        let ctooltip = ctooltip_attr
            .map(|t| subst(&preprocess_tooltip(graph, t)))
            .or_else(|| ltext.clone());
        // `agget(sg, "id")` inherits: a root id names every cluster too
        let raw_cluster_id = attr("id")
            .map(str::to_string)
            .unwrap_or_else(|| prefixed_obj_id(graph, "clust", my_seq));
        let cluster_id = subst(&format!("{pfx}{raw_cluster_id}"));
        if let Some(label) = &clabel {
            let ctx = HtmlAnchorCtx {
                obj_id: &cluster_id,
                obj_url: curl.clone(),
                obj_target: ctarget.clone(),
                obj_tooltip: ctooltip.clone(),
                explicit_tooltip: ctooltip_attr.is_some(),
                subst: &subst,
            };
            children.push(Prim::Role(Role::CLabel));
            if !invisible {
                emit_plain_label(&mut children, &label, scheme, Some(&ctx));
            }
            children.push(Prim::Role(Role::CDraw));
        }
        // emit_clusters' anchor (emit.c:3799-3803, :3923-3932): it wraps the
        // box AND the label, opening inside the cluster's own group
        if curl.is_some() || ctooltip_attr.is_some() {
            children = vec![Prim::Anchor {
                id: Some(cluster_id.clone()),
                href: curl,
                tooltip: ctooltip,
                target: ctarget,
                // emit_map_rect (emit.c:640-664) on GD_bb(sg), opened after
                // the box and label under EMIT_CLUSTERS_LAST (:3923-3932)
                map: Some(MapArea {
                    last: true,
                    ..map_rect_area(ll, ur)
                }),
                children,
            }];
        }
        out.push(Prim::ClusterRank(ranks[i]));
        out.push(Prim::Group {
            id: cluster_id,
            class: group_class("cluster", attr("class")),
            title: Some(sg.name.clone()),
            xdot: XdotTarget::Cluster(i),
            children,
        });
        // `emit_end_cluster(job)` runs BEFORE the sub-clusters (emit.c:3940-
        // 3943 "lay down clusters before sub_clusters"), so a nested cluster
        // is a SIBLING group in the output, not a child of this one.
        emit_clusters_prims(
            graph,
            paths,
            draws,
            geoms,
            cluster_children,
            ranks,
            &cluster_children[i + 1],
            out,
            boundary,
            layer,
        );
    }
}

/// `emit_view`'s cluster pass (emit.c:3513-3515): the `GD_clust` tree over
/// the flat preorder, emitted from the root.  Both pipelines call it with
/// their own rows — the dot engine's attached `cluster_paths`/`clusters`
/// and the nop path's translated/scaled geometry.
fn emit_cluster_prefix(
    graph: &Graph,
    paths: &[Vec<usize>],
    draws: &[ClusterDraw],
    geoms: &[crate::cgraph::model::ClusterGeom],
    out: &mut Vec<Prim>,
    boundary: &mut Option<String>,
    layer: Option<&layers::LayerSel<'_>>,
) {
    let children = crate::render::plain::cluster_tree(paths);
    // emit_clusters' EMIT_CLUSTERS_LAST order is the tree's post-order
    // (emit.c:3789-3791): a nested cluster paints before its parent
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
        paths,
        draws,
        geoms,
        &children,
        &ranks,
        &children[0],
        out,
        boundary,
        layer,
    );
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

/// `init_job_viewport`'s zoom (emit.c:3376-3386) for a drawing whose job box
/// is `bb` plus `job->pad` (emit.c:3371-3372) — the shared tail of both
/// render pipelines.
fn size_zoom_of(graph: &Graph, bb: &(Pt, Pt), pad: Pt) -> f64 {
    let drawing = (bb.1.0 - bb.0.0 + 2.0 * pad.0, bb.1.1 - bb.0.1 + 2.0 * pad.1);
    crate::render::size_zoom(graph.attr(&[], AttrCat::Graph, "size"), drawing).unwrap_or(1.0)
}

/// `init_job_viewport`'s `viewport` read (emit.c:3394-3416): the user's
/// (view, zoom, focus), or `None` when the attribute is absent, empty or
/// converts nothing - [`paginate_view`] then builds the defaults.  The
/// fallbacks are C's own: the padded span x the `size` fit and the bb center.
fn viewport_of(
    graph: &Graph,
    bb: &(Pt, Pt),
    zoom: f64,
    coord: impl Fn(&str) -> Option<Pt>,
) -> Option<crate::render::ViewportOverride> {
    let pad = init_job_pad(graph);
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
fn compute_bb(
    graph: &Graph,
    nodes: &[NodeRt],
    pos: &[(f64, f64)],
    edges: &[EdgeRt],
    clusters: &[((f64, f64), (f64, f64))],
    root_label: Option<((f64, f64), (f64, f64))>,
) -> (Pt, Pt) {
    // `agnnodes(g)` is `agfstnode`'s count — a node neato's `-x` Reduce
    // deleted (stuff.c:216-227) is gone from C's walk but stays in the arena
    let live = graph.node_live();
    let count = live.iter().filter(|&&l| l).count();
    // utils.c:641-646: no nodes AND no clusters leaves the box at the origin
    // (a SET root label does not resurrect it — C returns before that arm)
    if count == 0 && clusters.is_empty() {
        return ((0.0, 0.0), (0.0, 0.0));
    }
    let mut bb = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for (i, n) in nodes.iter().enumerate() {
        if !live.get(i).copied().unwrap_or(true) {
            continue;
        }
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
        // utils.c:672-679 — the label, head, tail and xlabel, each only
        // when SET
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
            bb.0.0 = bb.0.0.min(min.0);
            bb.0.1 = bb.0.1.min(min.1);
            bb.1.0 = bb.1.0.max(max.0);
            bb.1.1 = bb.1.1.max(max.1);
        }
    }
    // `for (i = 1; i <= GD_n_cluster(g); i++) EXPANDBB(&bb, B2BF(...))`
    for (ll, ur) in clusters {
        bb.0.0 = bb.0.0.min(ll.0);
        bb.0.1 = bb.0.1.min(ll.1);
        bb.1.0 = bb.1.0.max(ur.0);
        bb.1.1 = bb.1.1.max(ur.1);
    }
    // `if (GD_label(g) && GD_label(g)->set) bb = addLabelBB(...)` (utils.c:698)
    if let Some((pos, dimen)) = root_label {
        bb.0.0 = bb.0.0.min(pos.0 - dimen.0 / 2.0);
        bb.0.1 = bb.0.1.min(pos.1 - dimen.1 / 2.0);
        bb.1.0 = bb.1.0.max(pos.0 + dimen.0 / 2.0);
        bb.1.1 = bb.1.1.max(pos.1 + dimen.1 / 2.0);
    }
    bb
}

/// C: `spline_edges_`'s drawing pass for `EDGETYPE_LINE`.
fn run_splines(
    graph: &Graph,
    nodes: &mut [NodeRt],
    edges: &mut [EdgeRt],
    bb: &mut (Pt, Pt),
    warn_arrows: bool,
) {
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
        // C's `clip_and_install` resolves `arrow_flags` per MEMBER
        // (arrows.c:218) and the name grammar warns there (splines.c:79) -
        // at routing time, before every render-time notice (DEV-028)
        // (a published geometry already routed these edges: the notice
        // belongs to that pass)
        if warn_arrows {
            for &j in &members {
                let e = &graph.edges[j];
                let (_, w) = spline::arrow_flags_warned(
                    matches!(graph.kind, GraphKind::Digraph),
                    e.attrs.get("dir").filter(|v| !v.is_empty()),
                    e.attrs.get("arrowhead").filter(|v| !v.is_empty()),
                    e.attrs.get("arrowtail").filter(|v| !v.is_empty()),
                );
                if let Some(w) = w {
                    crate::common::warn_stderr(&w);
                }
            }
        }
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
            // C's `clip_and_install` resolves `arrow_flags` per MEMBER
            // (arrows.c:218), so each chain entry carries its own pair
            let member_flags: Vec<(u32, u32)> = members
                .iter()
                .map(|&j| (edges[j].sflag, edges[j].eflag))
                .collect();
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
        Shape::Epsf => spline::EndShape::Epsf(&n.dims, 0),
    }
}

/// The port a spline attaches at (`common_init_edge`'s
/// `ED_tail_port(e) = chkPort(ND_shape(...)->fns->portfn, …)`,
/// utils.c:556/564).  C's `unrecognized()` diagnostics for these lookups are
/// emitted by [`shape::warn_unrecognized_ports`] during initialization — the
/// renderer runs after the layout, where C would print them too late.
/// `rankdir` is 0 (the M0 TB-only pipeline, module docs).
fn port_of(n: &NodeRt, port_attr: &str) -> shape::Port {
    // C: `chkPort` (utils.c:487-505) splits the attribute at the first colon;
    // the shape's port function aims with the pre-colon name.
    let (portname, compass, _) = shape::chk_port(port_attr);
    match &n.shape {
        Shape::Record { root, .. } => shape::record_port(root, portname, compass, 0).0,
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
                0,
            )
            .0
        }
        // epsf_fns.portfn = poly_port (shapes.c:270) with epsf_inside; C's
        // IS_BOX(n) is false (the shape has no polygon), so the port aims
        // with the inside test
        Shape::Epsf => {
            let half = (n.lw, n.ht / 2.0);
            let node_box = ((-half.0, -half.1), (half.0, half.1));
            let inside = |p: Pt| shape::epsf_inside_rankdir(&n.dims, p, 0);
            shape::poly_port(node_box, portname, Some(&inside), 0).0
        }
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

/// C: `init_job_margin` (emit.c:3309-3330) for the landed svg surface.
///
/// The parse lives in `init_gvc` (emit.c:3227-3240): `agget(g, "margin")`
/// through `sscanf("%lf,%lf")` — count 1 pads BOTH axes with marginx, count
/// 0 leaves the default — times `POINTS_PER_INCH` on the way in (the attr is
/// INCH).  No clamp here (unlike the node-margin readers), so negative
/// margins reach pagination and C *shrinks* the page.  The default arm:
/// `-Tsvg` selects as `GVRENDER_PLUGIN` (gvrender.c:95 returns it for every
/// successful selection), so `job->margin = job->device.features->
/// default_margin` = `{0., 0.}` (gvrender_core_svg.c:816-822);
/// `DEFAULT_EMBED_MARGIN` (const.h:94) is the same 0 on the non-plugin arm
/// C never reaches for svg.
fn init_job_margin(graph: &Graph) -> Pt {
    graph
        .attr(&[], AttrCat::Graph, "margin")
        .and_then(shape::sscanf_margin)
        .map(|(x, y)| (x * POINTS_PER_INCH, y * POINTS_PER_INCH))
        .unwrap_or(SVG_DEFAULT_MARGIN)
}

/// C: `init_job_pad` (emit.c:3290-3307) for the landed svg surface.  The
/// parse lives in `init_gvc` (emit.c:3244-3256), the same `sscanf("%lf,%lf")`
/// count shape as margin (count 1 pads both axes), INCH,
/// ×`POINTS_PER_INCH` on the way in — but the value lands in GRAPH units
/// (`job->bb = bb ∓ pad`, init_job_viewport emit.c:3371-3372), so it moves
/// the zoom's `size` fit and the clip along with the page box.  Default
/// arm: `-Tsvg` selects as `GVRENDER_PLUGIN` (gvrender.c:95), so
/// `job->pad = job->render.features->default_pad` = 4.0
/// (gvrender_core_svg.c:811); `DEFAULT_GRAPH_PAD` (const.h:96) is the same
/// 4 on the non-plugin arm C never reaches for svg.
pub(crate) fn init_job_pad(graph: &Graph) -> Pt {
    graph
        .attr(&[], AttrCat::Graph, "pad")
        .and_then(shape::sscanf_margin)
        .map(|(x, y)| (x * POINTS_PER_INCH, y * POINTS_PER_INCH))
        .unwrap_or_else(|| {
            let pad = DEVICE_PAD.with(|c| c.get());
            (pad, pad)
        })
}

// C: `job->render.features->default_pad` — the renderer's own pad, which
// `init_job_pad` (emit.c:3355-3370) falls back to when the graph carries no
// `pad` attribute.  The svg core declares 4 points, the dot/xdot/json/plain
// family none.  A thread-local like `LOADIMAGE_ENGINE`: one render job per
// display-list build, so the caller stamps it at the job boundary.
thread_local! {
    static DEVICE_PAD: std::cell::Cell<f64> = const { std::cell::Cell::new(DEFAULT_PAD) };
}

/// Stamp the job's device pad (see [`DEVICE_PAD`]).
pub fn set_device_pad(pad: f64) {
    DEVICE_PAD.with(|c| c.set(pad));
}

// C: `job->device.features->default_dpi` — `init_job_dpi`'s GVRENDER_PLUGIN
// arm (emit.c:3346-3347).  The svg core declares {72, 72}
// (gvrender_core_svg.c:820-822); the map devices declare {96, 96}
// (gvrender_core_map.c:270-276), which is why their coordinates are scaled
// by 4/3 and a 150x156.8pt page prints 200x209.
thread_local! {
    static DEVICE_DPI: std::cell::Cell<f64> = const { std::cell::Cell::new(DEFAULT_DPI) };
}

/// Stamp the job's device default dpi (see [`DEVICE_DPI`]).
pub fn set_device_dpi(dpi: f64) {
    DEVICE_DPI.with(|c| c.set(dpi));
}

// C: `GVDEVICE_DOES_LAYERS` in the device's `gvdevice_features_t.flags` —
// `firstlayer` (emit.c:1138-1165) only walks one page per layer when the
// device declares it.  svg, svgz, svg_inline (gvrender_core_svg.c:817,824)
// and pov (gvrender_core_pov.c:735) do; every other core leaves the bit off.
thread_local! {
    static DEVICE_LAYERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Stamp the job's `GVDEVICE_DOES_LAYERS` bit (see [`DEVICE_LAYERS`]).
pub fn set_device_layers(does_layers: bool) {
    DEVICE_LAYERS.with(|c| c.set(does_layers));
}

/// The job's device layer bit, for [`layers::plan`].
pub fn device_layers() -> bool {
    DEVICE_LAYERS.with(|c| c.get())
}

// C: `job->output_langname` — the name `firstlayer`'s warning prints
// ("layers not supported in %s output").  It is the `-T` name, except that
// `-Tjson` renders through a cloned xdot job first and therefore warns
// twice, "xdot" then "json" (gvrender_core_json.c:44-52).
thread_local! {
    static OUTPUT_LANGNAME: std::cell::RefCell<String> =
        const { std::cell::RefCell::new(String::new()) };
}

/// Stamp the job's output language name (see [`OUTPUT_LANGNAME`]).
pub fn set_output_langname(name: &str) {
    OUTPUT_LANGNAME.with(|c| *c.borrow_mut() = name.to_string());
}

/// The job's output language name.
pub fn output_langname() -> String {
    OUTPUT_LANGNAME.with(|c| c.borrow().clone())
}

/// `firstlayer`'s device warning for the writers that never run the emit
/// walk: json0, dot_json and xdot_json dump the model directly, but C's
/// device still walks the layers and therefore still warns.
pub fn announce_layer_support(graph: &Graph) {
    let layers = layers::Layers::parse(graph);
    let _ = layers::plan(&layers, device_layers(), &output_langname());
}

/// C: `init_job_dpi` (emit.c:3334-3353) for the landed svg surface.  The
/// read is `GD_drawing(g)->dpi = late_double(g, "dpi", late_double(g,
/// "resolution", 0, 0), 0)` (input.c:704-709): a missing attr, an empty
/// value, or a zero-consumption `strtod` keeps the default (`late_double`,
/// utils.c:55-69), a value below the minimum clamps to it — so `dpi=bad`,
/// `dpi=0`, `dpi=-5` all land on the device default.  `> 0` wins; else the
/// GVRENDER_PLUGIN arm takes the svg device's `default_dpi {72., 72.}`
/// (gvrender_core_svg.c:816-822, gvrender.c:95).
fn init_job_dpi(graph: &Graph) -> f64 {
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
    if dpi > 0.0 {
        dpi
    } else {
        DEVICE_DPI.with(|c| c.get())
    }
}

/// C: `GD_drawing(g)->centered = mapbool(agget(g, "center"))` (input.c:689)
/// — `init_job_pagination`'s centering gate (emit.c:1265-1271).  Absent or
/// empty reads false (`mapBool`'s default).
fn graph_centered(graph: &Graph) -> bool {
    graph
        .attr(&[], AttrCat::Graph, "center")
        .is_some_and(crate::common::map_bool)
}

/// C: `init_gvc`'s pagedir (emit.c:3258-3261 — a non-empty attr replaces
/// "BL") + `init_job_pagination`'s pagecode block (emit.c:1247-1262):
/// `pagecode` on exactly the first TWO spellings, and any pair whose
/// component sum fails `abs(x) == 1 && abs(y) == 1` resets to B/L with
/// `agwarningf("pagedir=%s ignored\n", gvc->pagedir)`.  The valid pairs are
/// exactly {L,R}×{B,T} in either position (`pagecode`'s arm letters); a
/// one-char or non-letter spelling codes (0,0) and warns; a THIRD character
/// is never read (`BLS` is silent, probed).  At svg's one page the pages
/// array itself is unobservable, so the warning is the whole surface.  It
/// fires at `gvRenderJobs`' pagination point (emit.c:4294) — before every
/// emit-time warning.
fn warn_pagedir_ignored(graph: &Graph) {
    let pagedir = graph
        .attr(&[], AttrCat::Graph, "pagedir")
        .filter(|p| !p.is_empty())
        .unwrap_or("BL");
    // C `pagecode` (emit.c:1170-1188): 'T'/'B' step y, 'L'/'R' step x
    // ('T'/'R' also seed pagesArrayFirst — a no-op at one page), any other
    // byte is (0,0)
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

/// C: `init_job_viewport` + `init_job_pagination` + `setup_page`.
#[allow(dead_code, reason = "the zoom-1 entry; both wired pipelines use paginate_zoom")]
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

/// [`paginate`] under a `size`-driven zoom: the page box is `view` (zoom ×
/// the graph-units box, rounded per axis), the clip/translation stay in
/// graph units (init_job_viewport + init_page, emit.c:3349-3607).
#[allow(dead_code, reason = "the no-rotation entry; the wired pipelines pass rotation")]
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

/// [`paginate`] with the landscape swap: `init_page`'s rotated branch
/// (emit.c:3566-3577) takes the translate from `-clip.UR`, and the device
/// page swaps the axes.
///
/// `margin` is the resolved `job->margin` (points), `centered` the `center`
/// attr's mapbool.  The svg device never takes C's `pagesize` branch (no
/// `GVDEVICE_DOES_PAGES`, gvrender_core_svg.c:817), so pagination always
/// runs the device-default page arm with the margin math live.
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
    // init_job_viewport (emit.c:3378-3382): a degenerate axis of the job box
    // takes the user's `size` as the *view* length.  The dot core's pad is 0,
    // so a drawing with no layout (nop) measures 0x0 and the substitution is
    // what gives its page box a size -- without it the background polygon
    // collapses to the origin.
    let sz = match size {
        Some(size) => (
            if sz.0 <= 0.001 { size.0 } else { sz.0 },
            if sz.1 <= 0.001 { size.1 } else { sz.1 },
        ),
        None => sz,
    };

    // init_job_viewport (emit.c:3356-3416): the default view is the padded
    // span scaled by the `size` fit and the focus the *unpadded* bb`s center;
    // a `viewport` attribute replaces all three (the view in points, the
    // zoom, the focus in graph units).  init_job_pagination then reads
    // `job->view` as the image size and `job->zoom` as the scale.
    let (view, zoom, focus) = match viewport {
        Some((v, z, f)) => (v, z, f),
        None => (
            (sz.0 * zoom, sz.1 * zoom),
            zoom,
            ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0),
        ),
    };

    // init_job_pagination (emit.c:1191-1300).  `imageSize` = job->view,
    // rotated to page orientation first; the margin stays in page
    // orientation throughout the page math.
    let image_size_page = if rotation != 0 {
        exch_xyf(view)
    } else {
        view
    };
    // page not set by user (emit.c:1227-1237): the svg device's default
    // page is {0., 0.}, so pageSize = fmax(0, -2×margin) per axis, then
    // fmax with the image.  The fmax chain is what makes a nan/inf bb print
    // width/height "0pt" while the viewBox's own ROUND chain prints INT_MIN.
    let page_size = (
        f64::max(f64::max(0.0, -2.0 * margin.0), image_size_page.0),
        f64::max(f64::max(0.0, -2.0 * margin.1), image_size_page.1),
    );
    // initial window size (emit.c:1243-1245): ROUND((pageSize + 2×margin) ×
    // dpi / POINTS_PER_INCH) — `dpi` is `init_job_dpi`'s resolution (the
    // svg device default 72 unless the graph sets `dpi`/`resolution`)
    let (width, height) = (
        round_up((page_size.0 + 2.0 * margin.0) * dpi / POINTS_PER_INCH),
        round_up((page_size.1 + 2.0 * margin.1) * dpi / POINTS_PER_INCH),
    );

    // determine page box including centering (emit.c:1265-1271) — nonzero
    // only when the (center=true) drawing is smaller than the page, which
    // for svg takes a NEGATIVE margin (the default page is 0×0)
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

    // rotate back into graph orientation (emit.c:1273-1280)
    let (image_size, margin, centering) = if rotation != 0 {
        (
            exch_xyf(image_size_page),
            exch_xyf(margin),
            exch_xyf(centering),
        )
    } else {
        (image_size_page, margin, centering)
    };

    // canvas area, centered if necessary (emit.c:1282-1283)
    let canvas_box_ll = add_pt(margin, centering);
    let canvas_box_ur_page = add_pt(add_pt(margin, centering), image_size);

    // C: `job->pageSize = imageSize / zoom` — the *unrounded* size; only
    // `width`/`height`/`pageBoundingBox` go through ROUND
    let page_size_graph = div_pt(image_size, zoom);

    // pageBoundingBox in device units (emit.c:1288-1293)
    let mut page_bb = (
        (
            round_up(canvas_box_ll.0 * dpi / POINTS_PER_INCH),
            round_up(canvas_box_ll.1 * dpi / POINTS_PER_INCH),
        ),
        (
            round_up(canvas_box_ur_page.0 * dpi / POINTS_PER_INCH),
            round_up(canvas_box_ur_page.1 * dpi / POINTS_PER_INCH),
        ),
    );
    // page orientation (emit.c:1294-1299) — `setup_page` runs after this
    // (emit.c:3618, inside emit_page) and reads the SWAPPED `canvasBox.LL`
    // in its translate, so the swap happens here in C's order
    let canvas_box_ll = if rotation != 0 {
        std::mem::swap(&mut page_bb.0.0, &mut page_bb.0.1);
        std::mem::swap(&mut page_bb.1.0, &mut page_bb.1.1);
        exch_xyf(canvas_box_ll)
    } else {
        canvas_box_ll
    };

    // setup_page's clip (emit.c:1552-1565): page 0 of 1, so the LL is
    // `focus + pageSize * (0 - 1/2)` and the UR is *derived from the
    // LL*.  Both spellings matter when the size is inf/nan: C multiplies by
    // the negative half (a NaN pageSize keeps its flipped sign through the
    // add), and the UR reuses the LL.
    let clip_ll = (
        focus.0 + page_size_graph.0 * (0.0 - 1.0 / 2.0),
        focus.1 + page_size_graph.1 * (0.0 - 1.0 / 2.0),
    );
    let clip = (clip_ll, add_pt(clip_ll, page_size_graph));
    // setup_page's translate (emit.c:1566-1582).  svg carries
    // GVRENDER_Y_GOES_DOWN (gvrender_core_svg.c:809), so both branches take
    // the `-clip.UR` arm on y; the unrotated branch reads `-clip.LL` on x,
    // the rotated one `-clip.UR`.  C's arm test is
    // `(job->flags & GVRENDER_Y_GOES_DOWN) || Y_invert` — the flag is
    // already set for svg, so the `-y` flag (Y_invert) cannot move the arm
    // here (probed md5-identical); the flag lives on `Job` for the writers
    // (output.c's yDir).  The `canvasBox.LL` terms are the margin (plus
    // centering), pre-unscaled by zoom.
    let translation = if rotation != 0 {
        (
            -clip.1.0 - canvas_box_ll.0 / zoom,
            -clip.1.1 - canvas_box_ll.1 / zoom,
        )
    } else {
        (
            // C's `-clip.LL.x + canvas/zoom`; the reference build
            // folds it to `canvas/zoom - clip.LL.x`, which is exact for
            // every finite/inf operand and decides the printed NaN sign
            canvas_box_ll.0 / zoom - clip.0.0,
            -clip.1.1 - canvas_box_ll.1 / zoom,
        )
    };
    // C: `job->scale = zoom × dpi / POINTS_PER_INCH` (emit_graph,
    // emit.c:3672-3673) — both axes, printed by the svg core's
    // `scale(%g %g)`; the graph-unit geometry and the translate are not
    // scaled by it (the transform string does the scaling).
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

/// C: `ROUND` for the positive sizes the pagination sees.
fn round_up(v: f64) -> i64 {
    // arith.h:48 — `ROUND(f) = (f >= 0) ? (int)(f + .5) : (int)(f - .5)`.
    // The (int) cast is C UB outside i32/NaN, deterministic on x86-64
    // (cvttsd2si → INT_MIN), which is what the reference prints for the
    // inf/nan page boxes (area=inf/nan pins).
    let f = if v >= 0.0 { v + 0.5 } else { v - 0.5 };
    if f.is_nan() || f >= 2_147_483_648.0 || f < -2_147_483_649.0 {
        i32::MIN as i64
    } else {
        f.trunc() as i32 as i64
    }
}

fn add_pt(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}
/// C: `exch_xyf` (geomprocs.h) — the page-orientation swap `init_job_pagination`
/// applies to `imageSize`/`margin`/`centering` and the rotation swap of
/// `canvasBox`/`pageBoundingBox`.
fn exch_xyf(p: Pt) -> Pt {
    (p.1, p.0)
}
fn div_pt(a: Pt, k: f64) -> Pt {
    (a.0 / k, a.1 / k)
}

// ---------------------------------------------------------------- emit pass

/// C: `round_corners`' style argument — `checkStyle`'s bits `style_or`'d with
/// the shape template's `option` (shapes.c:448-466, :3052).  Only the bits the
/// draw reads are carried: the fill/pen bits reach [`Style`] through the
/// caller instead.
#[derive(Clone, Copy, Default)]
struct PolyStyle {
    rounded: bool,
    diagonals: bool,
    underline: bool,
    /// C's 7-bit `shape` field — one of the `SHAPE_*` arms of
    /// [`round_corners`], `0` = none.
    shape: u8,
}

/// C: `SPECIAL_CORNERS` (shapes.c:213-215) — true if the draw must route
/// through [`round_corners`].
fn special_corners(st: PolyStyle) -> bool {
    st.rounded || st.diagonals || st.shape != 0
}

/// C: `RBCONST`/`RBCURVE` (shapes.c:30-31) — the corner-trim distance and the
/// Bézier handle fraction.
const RBCONST: f64 = 12.0;
const RBCURVE: f64 = 0.5;

/// C: `interpolate_pointf` (geomprocs.h:112-116).
fn interpolate_pointf(t: f64, p: Pt, q: Pt) -> Pt {
    (p.0 + t * (q.0 - p.0), p.1 + t * (q.1 - p.1))
}

/// C: `mid_x(AF)` (shapes.c:655-660) — the AF[0]/AF[1] midpoint's x.
fn mid_x(af: &[Pt]) -> f64 {
    (af[0].0 + af[1].0) / 2.0
}
/// C: `mid_y(&AF[1])` (shapes.c:662-668) — the *second and third* vertices'
/// midpoint's y: the `&AF[1]` pointer slides the pair one element along the
/// vertex ring, so the SBOLv glyphs sit on the box's horizontal midline.
fn mid_y(af: &[Pt]) -> f64 {
    (af[1].1 + af[2].1) / 2.0
}

/// C: `Mcircle_hack` (shapes.c:547-564) — the two horizontal chords Mcircle
/// draws across its ellipse (the x from x² + y² = 1, y at ±0.75 * ht/2).
/// C's spelling is kept for the port↔source diff.
#[allow(non_snake_case, reason = "C identifier spelled verbatim")]
fn Mcircle_hack(out: &mut Vec<Prim>, n: &NodeRt, style: Style) {
    let y = 0.7500;
    let x = 0.6614; // x^2 + y^2 = 1.0
    let py = y * n.ht / 2.0;
    let px = n.rw * x; // assume node is symmetric
    let mut a0 = (px + n.coord.0, py + n.coord.1);
    let mut a1 = (a0.0 - 2.0 * px, a0.1);
    out.push(Prim::Polyline {
        pts: vec![a0, a1],
        style: style.clone(),
    });
    a0.1 -= 2.0 * py;
    a1.1 = a0.1;
    out.push(Prim::Polyline { pts: vec![a0, a1], style });
}

/// C: `alloc_interpolation_points` (shapes.c:566-618) — the corner-trimmed
/// copies of the `sides` vertices.  `rounded` adds the two extra Bézier
/// handles per segment, so the returned vector's stride is 4 when rounded and
/// 3 otherwise (`diagonals_draw` indexes both strides).
fn alloc_interpolation_points(af: &[Pt], st: PolyStyle, rounded: bool) -> Vec<Pt> {
    let sides = af.len();
    let mut b: Vec<Pt> = Vec::with_capacity(4 * sides + 4);
    // rbconst is distance offset from a corner of the polygon.  It should be
    // the same for every corner, and also never bigger than one-third the
    // length of a side.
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

/// C: `diagonals_draw` (shapes.c:620-638) — the polygon plus one diagonal
/// across each corner.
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

/// C: `rounded_draw` (shapes.c:641-661) — the perimeter as one Bézier curve
/// with a handle at every corner.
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

/// C: `cylinder_draw` (shapes.c:4199-4219) — the top ellipse arc plus the
/// mirrored body curve.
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

/// C: `mkPts` (htmltable.c:229-244) — the box corners, inset by half the
/// border when the border is thicker than one.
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

/// C: `round_corners` (shapes.c:709-1807) — the special-corners draw: the
/// diagonals, the Bézier-rounded perimeter, or one of the `option.shape`
/// figures.  `style` is the object state the primitives draw with (fill,
/// pen color, penwidth, pen); `af` is the polygon's vertex ring.
fn round_corners(out: &mut Vec<Prim>, af: &[Pt], style: Style, st: PolyStyle, filled: bool) {
    let sides = af.len();
    let style = &style;
    // C's dispatch priority (shapes.c:722-732): diagonals, then a shape
    // mode, then rounded — a `style=rounded` on a shape-mode template keeps
    // the shape's own outline.
    if st.diagonals {
        diagonals_draw(out, af, style, st, filled);
        return;
    }
    if st.shape == 0 {
        if st.rounded {
            rounded_draw(out, af, style, st, filled);
        } else {
            // C's UNREACHABLE(): every caller guarantees a flag
            unreachable!("round_corners on a plain polygon");
        }
        return;
    }
    if st.shape == shape::SHAPE_CYLINDER {
        cylinder_draw(out, af, style, filled);
        return;
    }
    let b = alloc_interpolation_points(af, st, false);
    let mut c: Vec<Pt>;
    match st.shape {
        shape::SHAPE_DOGEAR => {
            // Add the cutoff edge.
            let mut d: Vec<Pt> = vec![(0.0, 0.0); sides + 1];
            for (seg, slot) in d.iter_mut().enumerate().take(sides).skip(1) {
                *slot = af[seg];
            }
            d[0] = b[3 * (sides - 1) + 4];
            d[sides] = b[3 * (sides - 1) + 2];
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // Draw the inner edge.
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
            // Add the tab edges.
            let mut d = vec![(0.0, 0.0); sides + 2];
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
            for seg in 4..sides + 2 {
                d[seg] = af[seg - 2];
            }
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // Draw the inner edge.
            out.push(Prim::Polyline {
                pts: vec![b[3], b[2]],
                style: style.clone(),
            });
        }
        shape::SHAPE_FOLDER => {
            // Add the folder edges.
            let mut d = vec![(0.0, 0.0); sides + 3];
            d[0] = af[0];
            d[1] = (
                af[0].0 - (af[0].0 - b[1].0) / 4.0,
                af[0].1 + (b[3].1 - b[4].1) / 3.0,
            );
            d[2] = (af[0].0 - 2.0 * (af[0].0 - b[1].0), d[1].1);
            d[3] = (af[0].0 - 2.25 * (af[0].0 - b[1].0), b[3].1);
            d[4] = b[3];
            for seg in 4..sides + 3 {
                d[seg] = af[seg - 3];
            }
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_BOX3D => {
            debug_assert_eq!(sides, 4);
            // Adjust for the cutoff edges.
            let mut d = vec![(0.0, 0.0); sides + 2];
            d[0] = af[0];
            d[1] = b[2];
            d[2] = b[4];
            d[3] = af[2];
            d[4] = b[8];
            d[5] = b[10];
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // Draw the inner vertices.
            c = vec![
                (
                    b[1].0 + (b[11].0 - b[0].0),
                    b[1].1 + (b[11].1 - b[0].1),
                ),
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
            let mut d = vec![(0.0, 0.0); sides + 8];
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
                pts: d.clone(),
                style: style.clone(),
                filled,
            });
            // Draw the internal vertices.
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
            // the arrow's thickness is (B[2].x-B[3].x)/2 or (B[3].y-B[4].y)/2;
            // the thickness is substituted with (AF[0].x - AF[1].x)/8 to make
            // it scalable in the y with label length
            let mut d = vec![(0.0, 0.0); sides + 5];
            d[0] = (
                mid_x(af) + (af[0].0 - af[1].0) / 8.0,
                mid_y(af) + (b[3].1 - b[4].1) * 3.0 / 2.0,
            );
            d[1] = (mid_x(af) - (af[0].0 - af[1].0) / 4.0, d[0].1);
            d[2] = (d[1].0, mid_y(af));
            d[3] = (d[2].0 + (b[2].0 - b[3].0) / 2.0, mid_y(af));
            d[4] = (d[3].0, mid_y(af) + (b[3].1 - b[4].1));
            d[5] = (d[0].0, d[4].1);
            d[6] = (d[0].0, d[4].1 - (b[3].1 - b[4].1) / 4.0);
            d[7] = (
                d[6].0 + (b[2].0 - b[3].0),
                d[6].1 + (b[3].1 - b[4].1) / 2.0,
            );
            d[8] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 4.0);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // dsDNA line
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_CDS => {
            let mut d = vec![(0.0, 0.0); sides + 1];
            d[0] = (b[1].0, b[1].1 - (b[3].1 - b[4].1) / 2.0);
            d[1] = (b[3].0, b[3].1 - (b[3].1 - b[4].1) / 2.0);
            d[2] = (af[2].0, af[2].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (b[1].0, af[2].1 + (b[3].1 - b[4].1) / 2.0);
            d[4] = (af[0].0, af[0].1 - (af[0].1 - af[3].1) / 2.0);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_TERMINATOR => {
            let mut d = vec![(0.0, 0.0); sides + 4];
            d[0] = (mid_x(af) + (b[2].0 - b[3].0) / 4.0, mid_y(af));
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 2.0);
            d[2] = (d[1].0 + (b[2].0 - b[3].0) / 2.0, d[1].1);
            d[3] = (d[2].0, d[2].1 + (b[3].1 - b[4].1) / 2.0);
            d[4] = (mid_x(af) - (b[2].0 - b[3].0) * 3.0 / 4.0, d[3].1);
            d[5] = (d[4].0, d[2].1);
            d[6] = (mid_x(af) - (b[2].0 - b[3].0) / 4.0, d[1].1);
            d[7] = (d[6].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // dsDNA line
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_UTR => {
            let mut d = vec![(0.0, 0.0); sides + 2];
            d[0] = (mid_x(af) + (b[2].0 - b[3].0) * 3.0 / 4.0, mid_y(af));
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 4.0);
            d[2] = (mid_x(af) + (b[2].0 - b[3].0) / 4.0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (mid_x(af) - (b[2].0 - b[3].0) / 4.0, d[2].1);
            d[4] = (mid_x(af) - (b[2].0 - b[3].0) * 3.0 / 4.0, d[1].1);
            d[5] = (d[4].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // dsDNA line
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_PRIMERSITE => {
            let mut d = vec![(0.0, 0.0); sides + 1];
            d[0] = (
                mid_x(af) + (b[2].0 - b[3].0),
                mid_y(af) + (b[3].1 - b[4].1) / 4.0,
            );
            d[1] = (d[0].0 - (b[2].0 - b[3].0), d[0].1 + (b[3].1 - b[4].1));
            d[2] = (d[1].0, d[0].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (mid_x(af) - (af[0].0 - af[1].0) / 4.0, d[2].1);
            d[4] = (d[3].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // dsDNA line
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_RESTRICTIONSITE => {
            let mut d = vec![(0.0, 0.0); sides + 4];
            d[0] = (
                mid_x(af) + (af[0].0 - af[1].0) / 8.0 + (b[2].0 - b[3].0) / 2.0,
                mid_y(af) + (b[3].1 - b[4].1) / 4.0,
            );
            d[1] = (mid_x(af) - (af[0].0 - af[1].0) / 8.0, d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[2].0 - (b[2].0 - b[3].0) / 2.0, d[2].1);
            d[4] = (d[3].0, mid_y(af) - (b[3].1 - b[4].1) / 4.0);
            d[5] = (d[0].0 - (b[2].0 - b[3].0) / 2.0, d[4].1);
            d[6] = (d[5].0, d[5].1 - (b[3].1 - b[4].1) / 2.0);
            d[7] = (d[0].0, d[6].1);
            out.push(Prim::Polygon {
                pts: d.clone(),
                style: style.clone(),
                filled,
            });
            // dsDNA line left half
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (d[4].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
            // dsDNA line right half
            out.push(Prim::Polyline {
                pts: vec![
                    (d[7].0, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_FIVEPOVERHANG => {
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (af[1].0, mid_y(af) + (b[3].1 - b[4].1) / 8.0);
            d[1] = (d[0].0 + 2.0 * (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // second, lower shape
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (
                af[1].0 + (b[2].0 - b[3].0),
                mid_y(af) - (b[3].1 - b[4].1) * 5.0 / 8.0,
            );
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            let d1x = d[1].0;
            out.push(Prim::Polygon {
                pts: d.clone(),
                style: style.clone(),
                filled,
            });
            // dsDNA line right half
            out.push(Prim::Polyline {
                pts: vec![
                    (d1x, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_THREEPOVERHANG => {
            // C reads `d3x` from the SECOND rectangle's D[3].x
            // (shapes.c:1257); this transcription saves it from the first.
            // Provably equal: for the 4-side base box both
            // (B[2].x - B[3].x) and (B[3].y - B[4].y) are -rbconst by
            // alloc_interpolation_points' construction (shapes.c:577-588),
            // so both spellings give AF[0].x - 2*rbconst.  The height-unit
            // x offsets themselves are the frozen quirk (shapes.c:1239 vs
            // the siblings' width unit :1252) — kept bug-for-bug.
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (af[0].0, mid_y(af) + (b[3].1 - b[4].1) / 8.0);
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 2.0);
            d[2] = (d[1].0 - 2.0 * (b[3].1 - b[4].1), d[1].1);
            d[3] = (d[2].0, d[0].1);
            let d3x = d[3].0;
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // second, lower shape
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (
                af[0].0 - (b[2].0 - b[3].0),
                mid_y(af) - (b[3].1 - b[4].1) * 5.0 / 8.0,
            );
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 2.0);
            d[2] = (d[1].0 - (b[3].1 - b[4].1), d[1].1);
            d[3] = (d[2].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d.clone(),
                style: style.clone(),
                filled,
            });
            // dsDNA line left half
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (d3x, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_NOVERHANG => {
            // upper left rectangle
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (
                mid_x(af) - (b[2].0 - b[3].0) * 9.0 / 8.0,
                mid_y(af) + (b[3].1 - b[4].1) / 8.0,
            );
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // lower, left rectangle
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (
                mid_x(af) - (b[2].0 - b[3].0) * 9.0 / 8.0,
                mid_y(af) - (b[3].1 - b[4].1) * 5.0 / 8.0,
            );
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // lower, right rectangle
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (
                mid_x(af) + (b[2].0 - b[3].0) / 8.0,
                mid_y(af) - (b[3].1 - b[4].1) * 5.0 / 8.0,
            );
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // upper, right rectangle
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (
                mid_x(af) + (b[2].0 - b[3].0) / 8.0,
                mid_y(af) + (b[3].1 - b[4].1) / 8.0,
            );
            d[1] = (d[0].0 + (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            let d1x = d[1].0;
            out.push(Prim::Polygon {
                pts: d.clone(),
                style: style.clone(),
                filled,
            });
            // dsDNA line right half
            out.push(Prim::Polyline {
                pts: vec![
                    (d1x, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
            // dsDNA line left half
            out.push(Prim::Polyline {
                pts: vec![
                    (
                        mid_x(af) - (b[2].0 - b[3].0) * 9.0 / 8.0,
                        mid_y(af),
                    ),
                    (af[1].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_ASSEMBLY => {
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (
                mid_x(af) - (b[2].0 - b[3].0),
                mid_y(af) + (b[3].1 - b[4].1) / 8.0,
            );
            d[1] = (d[0].0 + 2.0 * (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // second, lower shape
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (
                mid_x(af) - (b[2].0 - b[3].0),
                mid_y(af) - (b[3].1 - b[4].1) * 5.0 / 8.0,
            );
            d[1] = (d[0].0 + 2.0 * (b[2].0 - b[3].0), d[0].1);
            d[2] = (d[1].0, d[1].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (d[0].0, d[2].1);
            let d1x = d[1].0;
            out.push(Prim::Polygon {
                pts: d.clone(),
                style: style.clone(),
                filled,
            });
            // dsDNA line right half
            out.push(Prim::Polyline {
                pts: vec![
                    (d1x, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
            // dsDNA line left half
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (d[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_SIGNATURE => {
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (af[0].0, b[1].1 - (b[3].1 - b[4].1) / 2.0);
            d[1] = (b[3].0, b[3].1 - (b[3].1 - b[4].1) / 2.0);
            d[2] = (af[2].0, af[2].1 + (b[3].1 - b[4].1) / 2.0);
            d[3] = (af[0].0, af[2].1 + (b[3].1 - b[4].1) / 2.0);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // "\" of the X
            let c0 = (
                af[1].0 + (b[2].0 - b[3].0) / 4.0,
                mid_y(af) + (b[3].1 - b[4].1) / 8.0,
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
            // "/" of the X
            let c0 = (
                af[1].0 + (b[2].0 - b[3].0) / 4.0,
                mid_y(af) - (b[3].1 - b[4].1) / 8.0,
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
            // bottom line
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
            let mut d = vec![(0.0, 0.0); sides];
            d[0] = (
                mid_x(af) + (b[2].0 - b[3].0) / 2.0,
                mid_y(af) + (b[2].0 - b[3].0) / 2.0,
            );
            d[1] = (d[0].0, mid_y(af) - (b[2].0 - b[3].0) / 2.0);
            d[2] = (mid_x(af) - (b[2].0 - b[3].0) / 2.0, d[1].1);
            d[3] = (d[2].0, d[0].1);
            out.push(Prim::Polygon {
                pts: d,
                style: style.clone(),
                filled,
            });
            // outer square line
            let c = vec![
                (
                    mid_x(af) + (b[2].0 - b[3].0) * 3.0 / 4.0,
                    mid_y(af) + (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
                (
                    mid_x(af) + (b[2].0 - b[3].0) * 3.0 / 4.0,
                    mid_y(af) - (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
                (
                    mid_x(af) - (b[2].0 - b[3].0) * 3.0 / 4.0,
                    mid_y(af) - (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
                (
                    mid_x(af) - (b[2].0 - b[3].0) * 3.0 / 4.0,
                    mid_y(af) + (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
                (
                    mid_x(af) + (b[2].0 - b[3].0) * 3.0 / 4.0,
                    mid_y(af) + (b[2].0 - b[3].0) * 3.0 / 4.0,
                ),
            ];
            out.push(Prim::Polyline {
                pts: c,
                style: style.clone(),
            });
            // dsDNA line right half
            out.push(Prim::Polyline {
                pts: vec![
                    (
                        mid_x(af) + (b[2].0 - b[3].0) * 3.0 / 4.0,
                        mid_y(af),
                    ),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
            // dsDNA line left half
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (
                        mid_x(af) - (b[2].0 - b[3].0) * 3.0 / 4.0,
                        af[2].1 + (af[0].1 - af[3].1) / 2.0,
                    ),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_RIBOSITE | shape::SHAPE_PROTEASESITE => {
            let mut d = vec![(0.0, 0.0); sides + 12];
            d[0] = (
                mid_x(af) + (b[2].0 - b[3].0) / 4.0,
                mid_y(af) + (b[3].1 - b[4].1) / 2.0,
            );
            d[1] = (d[0].0, d[0].1 + (b[3].1 - b[4].1) / 8.0);
            d[2] = (d[0].0 - (b[2].0 - b[3].0) / 8.0, d[1].1 + (b[3].1 - b[4].1) / 8.0);
            d[3] = (d[0].0, d[2].1 + (b[3].1 - b[4].1) / 8.0);
            d[4] = (d[0].0, d[3].1 + (b[3].1 - b[4].1) / 8.0);
            d[5] = (d[2].0, d[4].1);
            d[6] = (mid_x(af), d[3].1);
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
                pts: d.clone(),
                style: style.clone(),
                filled,
            });
            if st.shape == shape::SHAPE_RIBOSITE {
                // 2-part dash line: the bottom dash, then the top dash
                out.push(Prim::Polyline {
                    pts: vec![
                        (d[14].0, mid_y(af)),
                        (d[14].0, mid_y(af) + (b[3].1 - b[4].1) / 8.0),
                    ],
                    style: style.clone(),
                });
                out.push(Prim::Polyline {
                    pts: vec![
                        (d14.0, mid_y(af) + (b[3].1 - b[4].1) / 4.0),
                        (
                            d14.0,
                            mid_y(af) + (b[3].1 - b[4].1) / 4.0 + (b[3].1 - b[4].1) / 8.0,
                        ),
                    ],
                    style: style.clone(),
                });
            } else {
                // line below the x
                out.push(Prim::Polyline {
                    pts: vec![d[14], (d[14].0, mid_y(af))],
                    style: style.clone(),
                });
            }
            // dsDNA line
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_RNASTAB | shape::SHAPE_PROTEINSTAB => {
            let mut d = vec![(0.0, 0.0); sides + 4];
            d[0] = (
                mid_x(af) + (b[2].0 - b[3].0) / 8.0,
                mid_y(af) + (b[3].1 - b[4].1) / 2.0,
            );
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
                pts: d,
                style: style.clone(),
                filled,
            });
            if st.shape == shape::SHAPE_RNASTAB {
                // 2-part dash line: the bottom dash, then the top dash
                out.push(Prim::Polyline {
                    pts: vec![
                        (mid_x(af), mid_y(af)),
                        (mid_x(af), mid_y(af) + (b[3].1 - b[4].1) / 8.0),
                    ],
                    style: style.clone(),
                });
                out.push(Prim::Polyline {
                    pts: vec![
                        (mid_x(af), mid_y(af) + (b[3].1 - b[4].1) / 4.0),
                        (
                            mid_x(af),
                            mid_y(af) + (b[3].1 - b[4].1) / 4.0 + (b[3].1 - b[4].1) / 8.0,
                        ),
                    ],
                    style: style.clone(),
                });
            } else {
                // line below the x
                out.push(Prim::Polyline {
                    pts: vec![(mid_x(af), d0y), (mid_x(af), mid_y(af))],
                    style: style.clone(),
                });
            }
            // dsDNA line
            out.push(Prim::Polyline {
                pts: vec![
                    (af[1].0, mid_y(af)),
                    (af[0].0, af[2].1 + (af[0].1 - af[3].1) / 2.0),
                ],
                style: style.clone(),
            });
        }
        shape::SHAPE_RPROMOTER => {
            let mut d = vec![(0.0, 0.0); sides + 5];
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
                pts: d,
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_RARROW => {
            let mut d = vec![(0.0, 0.0); sides + 3];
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
                pts: d,
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_LARROW => {
            let mut d = vec![(0.0, 0.0); sides + 3];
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
                pts: d,
                style: style.clone(),
                filled,
            });
        }
        shape::SHAPE_LPROMOTER => {
            let mut d = vec![(0.0, 0.0); sides + 5];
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
                pts: d,
                style: style.clone(),
                filled,
            });
        }
        _ => unreachable!("round_corners on a plain polygon"),
    }
}

/// C: `emit_map_rect` (emit.c:640-664) — a rectangular region, the same on
/// both device classes (a no-polygon device maps rectangles natively).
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

/// C: `isRect` (emit.c:694-698) — a polygon with the regular rectangle
/// shape, so its map can use the node's bounding box.
fn map_is_rect(p: &shape::PolyInfo) -> bool {
    p.sides == 4 && (p.orientation % 90.0).abs() < 0.5 && p.distortion == 0.0 && p.skew == 0.0
}

/// C `atoi` for the `samplepoints` attribute: an optional sign then digits,
/// stopping at the first non-digit (no error is possible).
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

/// C: `pEllipse` (emit.c:726-737) — `np` points on the ellipse with radii
/// `a`/`b`, sampled counter-clockwise from angle 0.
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

/// C: `emit_begin_node`'s map block (emit.c:1668-1779) — the clickable
/// region of one node, built for a polygon-capable device plus the bounding
/// box a device without polygon support falls back to.
fn node_map_area(graph: &Graph, id: NodeId, n: &NodeRt) -> MapArea {
    let coord = n.coord;
    // the no-polygon fallback (emit.c:1764-1775) and the empty-periphery
    // rectangle (emit.c:1706-1713) share these corners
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
            // samplepoints (emit.c:1697-1704): 4..=60 wins, anything else
            // takes DFLT_SAMPLE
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
                // no outline and no fill: the label's own box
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
                        .map(|q| (q.0 + coord.0, q.1 + coord.1))
                        .collect();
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
        // the anchor opens at the end of poly_gencode under
        // EMIT_CLUSTERS_LAST (shapes.c:2935-2940)
        last: true,
    }
}

/// C: `mkSegPts` (emit.c:868-893) — the two points `w2` from `cur` on the
/// bisector of `prv-cur` and `cur-nxt` (either neighbour may be absent).
fn map_seg_pts(prv: Option<Pt>, cur: Pt, nxt: Option<Pt>, w2: f64) -> (Pt, Pt) {
    let (pp, np) = match (prv, nxt) {
        (Some(prv), Some(nxt)) => (prv, nxt),
        (Some(prv), None) => (prv, (2.0 * (cur.0 - prv.0), 2.0 * (cur.1 - prv.1))),
        (None, Some(nxt)) => ((2.0 * (cur.0 - nxt.0), 2.0 * (cur.1 - nxt.1)), nxt),
        (None, None) => (cur, cur),
    };
    // C's bisect (emit.c:850-859): the angle of the bisector to the left of
    // pp-cp-np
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

/// C: `approx_bezier` (emit.c:832-844) — recursively split `cp` until the
/// control points are (nearly) collinear, appending the segment endpoints.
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

/// C: `map_output_bspline` + `map_bspline_poly` (emit.c:808-930) — the
/// closed polygon(s) approximating one Bézier, offset `w2` to either side.
/// A polygon holds at most 100 points (50 segments), so a long spline yields
/// several; C prints the rest from `emit_end_edge` (emit.c:2941-2951).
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

/// C: `emit_begin_edge`'s map block (emit.c:2849-2873) — the polygon around
/// the spline, `fmax(penwidth/2, 2)` wide.  A device without polygon support
/// gets nothing: C never builds a rectangle for an edge.
fn edge_map_area(e: &EdgeRt) -> MapArea {
    let w2 = (e.penwidth / 2.0).max(2.0);
    MapArea {
        poly: map_bspline_polys(&e.spl, w2),
        rect: None,
        // emit_begin_edge opens the anchor before the spline (emit.c:2876)
        last: false,
    }
}

/// The node's `xsize`/`ysize` factors (`poly_gencode`): C divides the same
/// values, so the vertices land exactly on the emitted coordinates.
fn node_scale(n: &NodeRt) -> (f64, f64) {
    let xsize = (n.lw + n.rw) / (n.width * shape::POINTS_PER_INCH);
    let ysize = n.ht / (n.height * shape::POINTS_PER_INCH);
    (xsize, ysize)
}

/// C: `poly_gencode`.  Two C branches are deliberately absent: the four
/// `ND_gui_state` color overrides (shapes.c:2956-2979) are unreachable in
/// batch output, and `style.striped`/`style.wedged` (shapes.c:3037-3043,
/// emit.c:549-638) are loud P24 refusals in `setup_node`, so no striped or
/// wedged node ever reaches this walk.
fn emit_node_prims(
    n: &NodeRt,
    name: &str,
    ctx: &HtmlAnchorCtx<'_>,
    target: ImageTarget,
) -> Vec<Prim> {
    // the marker the xdot collector filters this node's style words with
    // (see `Prim::NodeShape`)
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
    // ND_label(n)->pos = ND_coord(n)
    label.pos = n.coord;

    let (xsize, ysize) = node_scale(n);
    // point_gencode (shapes.c:3255-3261) never hands the node's style list to
    // gvrender_set_style: it passes the fixed `point_style` (`["invis"]` or
    // `["filled"]`), so `bold`, `setlinewidth` and `dashed` never reach the
    // pen.  The penwidth attribute is applied right after, and
    // push_obj_state's default (PENWIDTH_NORMAL) otherwise stands.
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
    // point_gencode (shapes.c:3284-3299): `filled = true` unconditionally,
    // the fill from `findFillDflt(n, "black")` (the builder stashed it in
    // the fill slot)
    // poly_gencode (shapes.c:3000-3004): striped/wedged force `filled = 1`
    // even though the shape's own style has no `filled` word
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
        // record_gencode (shapes.c:3860-3925) is its own gencode: it never
        // runs poly_gencode's peripheries==0 rule (shapes.c:3012-3015), so a
        // filled record keeps its pencolor stroke. The record body always
        // has a boundary, so 1 keeps that rule inert on this path (nothing
        // else in the record arm reads peripheries).
        Shape::Record { .. } => 1,
        // epsf draws no periphery at all
        Shape::Epsf => 1,
    };
    // if no boundary but filled, set boundary color to transparent
    // (poly_gencode) — a point takes the FILL color instead
    // (point_gencode, shapes.c:3301-3305)
    if peripheries == 0 && filled {
        peripheries = 1;
        stroke = if is_point { fill.clone() } else { Paint::Str("transparent".into()) };
    }

    // C: `const graphviz_polygon_style_t style = stylenode(job, n);` —
    // `checkStyle`'s bits `style_or`'d with the shape template's `option`
    // (shapes.c:448-466, :478).  Only `option` can set `shape`/`underline`,
    // and nothing sets a template `filled`, so the fill bit is the node's.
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
    // poly_gencode/record_gencode hand the same fill (and its gradient
    // partner) to the first periphery's shape element; the later peripheries
    // pass `filled = 0`, which suppresses the gradient too
    let gradient = if filled { n.gradient.clone() } else { None };
    let shape_style = || Style {
        gradient: gradient.clone(),
        ..Style::shape(fill.clone(), stroke.clone(), penwidth, pen)
    };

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
                    // shapes.c:3027-3032: the wedges replace the fill, and
                    // only a ':' list reaches the painter (multicolor); the
                    // outline then draws unfilled.  A point has its own
                    // painter (point_gencode, shapes.c:3232-3318): it fills
                    // the ellipse with the raw list and never wedges
                    if n.style.wedged && !is_point && j == 0 && n.fill_name.contains(':') {
                        let rv = wedged_ellipse(
                            &mut out,
                            [pts[0], pts[1]],
                            &n.fill_name,
                            &n.scheme,
                            &shape_style(),
                        );
                        if rv > 1 {
                            // agerr(AGPREV, "in node %s\n", …)
                            crate::common::prev_stderr(&format!("in node {name}\n"));
                            if rv == 2 {
                                crate::common::bump_max_error();
                            }
                        }
                        // shapes.c:3031: `filled = 0` persists for the
                        // later peripheries too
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
                    // shapes.c:3029-3036: stripedBox paints the stripes at
                    // THIN_LINE for the first periphery only, then the plain
                    // unfilled polygon at the object's own penwidth
                    if j == 0 {
                        let af = [pts[0], pts[1], pts[2], pts[3]];
                        let (segs, rv) = striped_segs(&n.fill_name, &n.scheme);
                        striped_box(&mut out, af, &segs, &shape_style(), true);
                        if rv > 1 {
                            // agerr(AGPREV, "in node %s\n", …)
                            crate::common::prev_stderr(&format!("in node {name}\n"));
                            if rv == 2 {
                                crate::common::bump_max_error();
                            }
                        }
                    }
                    out.push(Prim::Polygon {
                        pts,
                        style: shape_style(),
                        filled: false,
                    });
                } else if poly_style.underline {
                    // shapes.c:3040-3045 — the outline's pen goes transparent
                    // for the polygon, then back for the underline itself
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
                    round_corners(&mut out, &pts, shape_style(), poly_style, filled);
                } else {
                    out.push(Prim::Polygon {
                        pts,
                        style: shape_style(),
                        filled,
                    });
                }
                // fill innermost periphery only
                filled = false;
            }
            // gvrender_usershape (shapes.c:3058-3079): the innermost
            // periphery's box, then the scale/position fit
            if let Some(img) = &n.image {
                // gvrender_usershape's early return (gvrender.c:695-696): a
                // non-positive size never reaches gvloadimage
                let sized = !(img.w <= 0.0 && img.h <= 0.0);
                if sized {
                    match image_plugin(img.kind, target) {
                        Some(engine) => LOADIMAGE_ENGINE.with(|c| c.set(Some(engine))),
                        None => crate::common::warn_stderr(&format!(
                            "No loadimage plugin for \"{}:{}\"\n",
                            img.kind.stringtype(),
                            target.lang()
                        )),
                    }
                }
                // the engine the job holds now: a miss left the previous
                // image's engine installed
                let engine = LOADIMAGE_ENGINE.with(|c| c.get());
                if sized && engine == Some(LoadImageEngine::Svg) {
                    // the engine_svg rows draw; the engine_null rows of the
                    // dot table accept the type and emit nothing
                    let pts: Vec<Pt> = (0..sides)
                        .map(|i| {
                            let v = info.vertices.get(i).copied().unwrap_or((0.0, 0.0));
                            (v.0 * xsize + n.coord.0, v.1 * ysize + n.coord.1)
                        })
                        .collect();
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
        // epsf_gencode (shapes.c:4003-4033): a NULL desc returns before
        // the label, so a failed epsf draws neither line nor label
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
            // record_gencode (shapes.c:3914-3925): the rounded/Mrecord draw
            // goes through round_corners on the box's four corners
            if special_corners(poly_style) {
                let af = [ll, (ur.0, ll.1), ur, (ll.0, ur.1)];
                round_corners(&mut out, &af, style, poly_style, filled);
            } else {
                out.push(Prim::Polygon {
                    pts: vec![ll, (ll.0, ur.1), ur, (ur.0, ll.1)],
                    style,
                    filled,
                });
            }
            // gen_fields runs with obj->emit_state == EMIT_NDRAW (emit.c:1657):
            // the separators are draw ops, only the field labels switch to
            // EMIT_NLABEL (labels.c:223-224 restores it per label)
            emit_fields(&mut out, root, n.coord, n);
            // record_gencode draws no main label; emit_node's external-label
            // draw still follows (emit.c:1826-1831 — it is outside codefn
            // AND outside the shape's anchor, so the caller draws it)
            return out;
        }
    }
    // point_gencode draws no label (shapes.c:3235-3324 has no emit_label)
    if !is_point {
        out.push(Prim::Role(Role::NLabel));
        emit_plain_label(&mut out, &label, &n.scheme, Some(ctx));
        out.push(Prim::Role(Role::NDraw));
    }
    out
}

/// `emit_node`'s external-label draw (emit.c:1829-1830) — `ND_xlabel(n)`
/// after the shape's gencode, only when the solver set the record.
fn emit_node_xlabel(out: &mut Vec<Prim>, n: &NodeRt, ctx: &HtmlAnchorCtx<'_>) {
    if let Some(xl) = &n.xlabel
        && xl.set
    {
        out.push(Prim::Role(Role::NLabel));
        emit_plain_label(out, xl, &n.scheme, Some(ctx));
        out.push(Prim::Role(Role::NDraw));
    }
}

/// C: `gen_fields` — the record field separators and labels.
fn emit_fields(out: &mut Vec<Prim>, f: &Field, coord: Pt, n: &NodeRt) {
    if let Some(lp) = &f.lp {
        let mut label = (**lp).clone();
        label.pos = (
            (f.b.0.0 + f.b.1.0) / 2.0 + coord.0,
            (f.b.0.1 + f.b.1.1) / 2.0 + coord.1,
        );
        // emit_label (labels.c:217-273) switches to EMIT_NLABEL for the
        // label and restores the previous state (EMIT_NDRAW here) after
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

/// C: `emit_label` for a plain (span) label: one `svg_textspan` per span.
/// `ctx` carries the owning object's map state for the html anchor
/// machinery; the record-field path passes `None` (a record body is never
/// html, so no anchor can fire).
fn emit_plain_label(
    out: &mut Vec<Prim>,
    label: &TextLabel,
    scheme: &color::ColorScheme,
    ctx: Option<&HtmlAnchorCtx<'_>>,
) {
    if label.html {
        if let Some(parsed) = &label.html_label {
            // allocObj/freeObj (htmltable.c:676-731): the html draw runs on
            // a pushed obj state whose `id` is NULL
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
                width: span.size.0,
                yoffset_centerline: span.yoffset_centerline,
            });
        }
        p_y -= span.size.1;
    }
}

/// C: `heightOfLbl` (htmltable.c:726-745) — the html tree's box height.
fn height_of_lbl(parsed: &html::Label) -> f64 {
    match parsed {
        html::Label::Tbl(t) => t.data.b.1.1 - t.data.b.0.1,
        // an image body's box (htmltable.c:733-735); 0×0 for the failed
        // loads the port's sizing produces
        html::Label::Img(_) => 0.0,
        html::Label::Txt(t) => t.b.1.1 - t.b.0.1,
    }
}

/// The object-level map state (`obj_state_t` fields) the html anchor
/// machinery reads: `initAnchor` → `initMapData` (htmltable.c:381-417,
/// emit.c:163-197) overrides each slot only when the element carries its own
/// non-empty attribute, and falls back to what the owning object's emit pass
/// left in `job->obj`.  All strings are post-substitution exactly as C
/// stores them (`obj->label` keeps the raw label text — `initMapData`
/// assigns it without substitution).
struct HtmlAnchorCtx<'a> {
    /// `env.objid` (htmltable.c:771) — `job->obj->id`, the owning object's
    /// substituted id (`getObjId`: the explicit `id` attribute, else
    /// `node<AGSEQ>` / `edge<AGSEQ>` / `graph<AGSEQ>` / `clust<AGSEQ>`)
    obj_id: &'a str,
    /// `job->obj->url` — the INHERITED effective URL.  `allocObj`
    /// (htmltable.c:682-714) pushes the html draw's own obj_state copying
    /// url/tooltip/target/explicit_tooltip from the object's obj; each
    /// `initMapData` (emit.c:163-197) then replaces them only from the
    /// element's own non-empty attributes, and `endAnchor` restores them —
    /// so an element without its own HREF draws under the nearest anchored
    /// ancestor's value.  The initial value is the object-level one
    /// (emit_begin_edge emit.c:2773-2779 for edges: `edgehref`/`edgeURL`,
    /// else `href`/`URL`; initObjMapData emit.c:329-331 for nodes/graphs:
    /// `href`, then `URL`).
    obj_url: Option<String>,
    /// `job->obj->target` — inherited, same chaining as [`Self::obj_url`]
    obj_target: Option<String>,
    /// `job->obj->tooltip` — inherited.  The tooltip chain is NOT the
    /// `else if (obj->label)` branch (emit.c:184): allocObj does NOT copy
    /// `label`, so the fresh obj's NULL label makes that branch unreachable
    /// inside the draw — a tooltip-less element keeps its ancestor's
    /// effective tooltip.  The object's main label enters only through the
    /// INITIAL value (initObjMapData's own initMapData call resolves
    /// tooltip-attr-else-label before allocObj runs).
    obj_tooltip: Option<String>,
    /// `job->obj->explicit_tooltip` — set by any element with a non-empty
    /// TITLE (emit.c:181; the edge-attribute twin at emit.c:2817), kept
    /// otherwise (sticky), restored by endAnchor (htmltable.c:442); an
    /// inherited true still opens descendant anchors
    explicit_tooltip: bool,
    /// `strdup_and_subst_obj(value, owning object)` (labels.c:49-155) — the
    /// substitution an element's own `HREF`/`TITLE`/`TARGET`/`ID` value
    /// receives inside `initMapData`
    subst: &'a dyn Fn(&str) -> String,
}

/// The edge object's map values (emit_begin_edge, emit.c:2765-2846): the
/// whole-edge slots (`url`/`tooltip`/`target`), the main/xlabel slots
/// (`label*`), and the exterior slots (`head*`/`tail*`).  Each `<part>url`
/// chain is `part href`, then `part URL`, else the whole-edge `href`/`URL`
/// (`dflt_url`); each `<part>tooltip` falls back to that part's label text
/// (`gv_strdup(obj->headlabel)`, emit.c:2843 — the RAW text, no
/// re-substitution) except the main/xlabel pair, which falls back to
/// `obj->label`; the `explicit_*` flags mark tooltip ATTRIBUTES.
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

/// C: emit_begin_edge's map block (emit.c:2765-2846).
fn edge_map_state(
    graph: &Graph,
    e: &EdgeRt,
    ge: &crate::cgraph::model::Edge,
) -> EdgeMapState {
    let attrs = &ge.attrs;
    let ne = |k: &str| attrs.get(k).filter(|v| !v.is_empty());
    let chain = |a: &str, b: &str| ne(a).or_else(|| ne(b));
    let l_str = e.label.as_ref().map(|l| l.text.as_str());
    let subst = |v: &str| text::subst_obj_edge(graph, ge, v, l_str, true);
    let dflt_url = chain("href", "URL").map(|v| subst(v));
    let dflt_target = ne("target").map(|v| subst(v));
    // emit.c:2815-2843: every <part>tooltip attribute runs preprocessTooltip
    // before strdup_and_subst_obj; the label fallbacks do not
    let part_tooltip = |attr: &str, fallback: Option<String>| -> (Option<String>, bool) {
        (
            ne(attr)
                .map(|v| subst(&preprocess_tooltip(graph, v)))
                .or(fallback),
            ne(attr).is_some(),
        )
    };
    let (obj_tooltip, explicit_tooltip) =
        part_tooltip(if ne("tooltip").is_some() { "tooltip" } else { "edgetooltip" }, l_str.map(str::to_string));
    let (label_tooltip, explicit_label_tooltip) =
        part_tooltip("labeltooltip", l_str.map(str::to_string));
    let (head_tooltip, explicit_head_tooltip) = part_tooltip(
        "headtooltip",
        e.head_label.as_ref().map(|l| l.text.clone()),
    );
    let (tail_tooltip, explicit_tail_tooltip) = part_tooltip(
        "tailtooltip",
        e.tail_label.as_ref().map(|l| l.text.clone()),
    );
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

/// C: `static int anchorId` (htmltable.c:386) — the internal `<objid>_<n>`
/// counter is a process global, never reset between objects, pages, or
/// graphs.  One render per process (`dot`), so a thread-local matches; the
/// counter only ever moves forward within a render.
fn next_anchor_id() -> usize {
    thread_local! {
        static ANCHOR_ID: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    ANCHOR_ID.with(|c| {
        let v = c.get();
        c.set(v + 1);
        v
    })
}

/// An attribute value counts as present only when non-empty (`url[0]`,
/// `tooltip[0]`, `target[0]` — emit.c:179, :187, :193).
fn own_nonempty(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}

/// The renderer object state the html draw mutates.  `emit_html_label`
/// resets it to `gvc->defaultlinestyle` (solid, penwidth 1) plus the table's
/// pen color before drawing a table (htmltable.c:779-784), and `doBorder`
/// rewrites it per element; fills and rules inherit whatever is current.
struct HtmlPen {
    penwidth: f64,
    pen: Pen,
}

/// C: `emit_html_label` and its text/table emitters.
fn emit_html_label(
    out: &mut Vec<Prim>,
    parsed: &html::Label,
    label: &TextLabel,
    scheme: &color::ColorScheme,
    ctx: Option<&HtmlAnchorCtx<'_>>,
) {
    // htmltable.c:752-762 — `env.pos` is the label pos adjusted for a
    // top/bottom valign against the label's SPACE; both arms end in `-1`
    let mut pos = label.pos;
    match label.valign {
        't' => pos.1 = label.pos.1 + (label.space.1 - height_of_lbl(parsed)) / 2.0 - 1.0,
        'b' => pos.1 = label.pos.1 - (label.space.1 - height_of_lbl(parsed)) / 2.0 - 1.0,
        _ => {}
    }
    match parsed {
        html::Label::Txt(t) => emit_html_txt(out, t, label, pos, scheme),
        // an image body reaches the emit half only after a FAILED load (a
        // loadable one is refused at sizing); C's emit_html_img then emits
        // nothing for the unresolvable usershape — and aborts on the empty
        // src spellings, which [`emit_html_img_assert`] reproduces
        html::Label::Img(src) => emit_html_img_assert(src, pos),
        html::Label::Tbl(t) => {
            // htmltable.c:779-784 — the node's own line style cannot bleed
            // into the table
            let mut pm = HtmlPen {
                penwidth: PENWIDTH_NORMAL,
                pen: Pen::Solid,
            };
            // htmltable.c:780 — the table's own `defaultlinestyle`
            out.push(Prim::RawStyle(vec!["solid".to_string()]));
            emit_html_tbl(out, t, pos, label, &mut pm, scheme, ctx);
        }
    }
}

/// C: `gvrender_box` (gvrender.c:565-577) — the four corners in LL, UL, UR,
/// LR order.
fn render_box(pts: ((f64, f64), (f64, f64))) -> Vec<Pt> {
    let (ll, ur) = pts;
    vec![ll, (ll.0, ur.1), ur, (ur.0, ll.1)]
}

/// C: `doBorder` (htmltable.c:253-343) — the table/cell boundary.  `pm`
/// carries the object pen state the primitive draws with and that later
/// siblings inherit.
fn do_border(
    out: &mut Vec<Prim>,
    dp: &html::Data,
    b: ((f64, f64), (f64, f64)),
    pm: &mut HtmlPen,
    scheme: &color::ColorScheme,
) {
    let color = dp.pencolor.clone().unwrap_or_else(|| DEFAULT_COLOR.to_string());
    // htmltable.c:261-269 — dashed/dotted keep their style word, everything
    // else falls back to `defaultlinestyle` (solid)
    pm.pen = if dp.style.dashed {
        Pen::Dashed
    } else if dp.style.dotted {
        Pen::Dotted
    } else {
        Pen::Solid
    };
    pm.penwidth = f64::from(dp.border);
    // the `gvrender_set_style` the xdot buffers record (htmltable.c:262-269)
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
            style,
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
        // htmltable.c:275-332 — the partial-border masks.  `mkPts` lays the
        // four corners out as LL, LR, UR, UL, and each mask walks them CCW;
        // the two opposite-pair cases emit two separate polylines.
        let af = mk_pts(b, dp.border);
        // a pattern's `|` is alternation, not bitwise or, so the compound
        // masks get their own constants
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
            // the two opposite-pair cases: two separate polylines
            TB => {
                lines.push(vec![af[0], af[1]]);
                lines.push(vec![af[2], af[3]]);
            }
            LR => {
                lines.push(vec![af[3], af[0]]);
                lines.push(vec![af[1], af[2]]);
            }
            // any other mask draws nothing (htmltable.c:330-331)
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
    // htmltable.c:333-342 — the whole border, inset by half the line width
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

/// C: `setFill` (htmltable.c:348-368) minus the gradient arms — the flat
/// fill color and the transparent pen.  Gradient lists never reach here (the
/// setup P24 refuses them first).
/// C: `setFill` (htmltable.c:348-370) — the fill color plus, for a color
/// list, the gradient its partner describes.  A `;`-malformed list prints
/// C's ERROR and the fill falls back to the raw string.
fn html_fill(
    bg: &str,
    angle: i32,
    radial: bool,
    scheme: &color::ColorScheme,
) -> (Paint, Option<Gradient>) {
    match find_stop_color(bg) {
        Some((c0, c1, frac)) => {
            // clrs[0] first, then the stop color (C's warning order)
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

/// A parsed `color;frac:color;frac` list (C's `colorsegs_t`).
pub struct ColorSeg {
    pub color: Option<String>,
    pub t: f64,
    pub has_fraction: bool,
}

/// C: `tok` (util/tokenize.h) with `":"` separators — the first token is
/// yielded even when empty, a run of separators is skipped, and a trailing
/// separator still yields one empty token.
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

/// C `parseSegs` (emit.c:470-516): the `":"`-list grammar enforced at DRAW
/// time.  Returns the segments and C's status — 0 okay, 3 a warning (both
/// carry segments), 1/2 a malformed `;` value (no segments; 2 means this call
/// printed the message, 1 that the process-wide flag already had).  C's single
/// `static atomic_flag warned` guards both of parseSegs' messages for the whole
/// process, so the port keys it with `common::once`.
fn parse_segs(colorlist: &str) -> (Option<Vec<ColorSeg>>, i32) {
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
                        // parseSegs' once flag guards both messages
                        // (emit.c:474-481); the ERROR class counts for the
                        // exit (DEV-009 CONTINUE: output written, exit 1)
                        if crate::common::once("parseSegs") {
                            crate::common::err_stderr(&format!(
                                "Illegal value in \"{colorlist}\" color attribute; float expected after ';'\n"
                            ));
                            crate::common::bump_max_error();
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
                // C's format has no trailing newline: the next message glues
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
    // distribute the remainder into the zero-length slots; else the last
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
    // terminate at the last positive segment
    while segs.last().is_some_and(|s| s.t <= 0.0) {
        segs.pop();
    }
    (Some(segs), rv)
}

/// C `findStopColor` (emit.c:4337-4372): `Some` = a real gradient list — this
/// build does not draw gradients, so callers refuse.  A parseSegs warning
/// (`Total size > 1`) makes C return false, so the fill stays flat.
fn find_stop_color(colorlist: &str) -> Option<(String, Option<String>, f64)> {
    let (segs, rv) = parse_segs(colorlist);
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

/// C: `late_int(obj, G_gradientangle, 0, 0)` (utils.c:40-52) over an
/// already-read value: a missing or unparsable one keeps 0, a negative one
/// clamps to 0.
fn late_int_angle(v: Option<&str>) -> i32 {
    match v
        .filter(|s| !s.is_empty())
        .and_then(crate::common::strconv::c_strtol)
    {
        Some(n) if n <= i32::MAX as i64 => n.max(0) as i32,
        _ => 0,
    }
}

/// C: `THIN_LINE` (emit.c:592) — the penwidth the stripe fills force.
const THIN_LINE: f64 = 0.5;

/// C: `stripedBox` (emit.c:595-641) — the vertical stripe fill; `rotate` is
/// always 0 for clusters.  The stripes draw at THIN_LINE while the caller's
/// box keeps the object's own penwidth.
fn striped_box(
    out: &mut Vec<Prim>,
    af: [Pt; 4],
    segs: &[(f64, Paint, bool)],
    style: &Style,
    rotate: bool,
) {
    // nodes pass rotate=1 (shapes.c:3031), clusters 0 (emit.c:3903)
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
    // each stripe is a plain set_fillcolor fill, never a gradient
    stripe.gradient = None;
    if stripe.penwidth > THIN_LINE {
        stripe.penwidth = THIN_LINE;
    }
    for (t, paint, last) in segs {
        // the last stripe closes on the box's own edge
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

/// C: `wedgedEllipse` (emit.c:549-590) — one filled Bézier wedge per color
/// segment of a `style=wedged` ellipse, from `angle0 = 0` around the
/// circumference.  The wedges draw at THIN_LINE; the caller then draws the
/// outline unfilled.  A malformed list returns before any wedge (1/2) or
/// after them (3), exactly like `parseSegs`.
fn wedged_ellipse(
    out: &mut Vec<Prim>,
    af: [Pt; 2],
    clrs: &str,
    scheme: &color::ColorScheme,
    style: &Style,
) -> i32 {
    let (segs, rv) = parse_segs(clrs);
    if rv == 1 || rv == 2 {
        return rv;
    }
    let Some(segs) = segs else { return rv };
    // the ellipse's center and semi-axes from the box corners
    let ctr = ((af[0].0 + af[1].0) / 2.0, (af[0].1 + af[1].1) / 2.0);
    let semi = (af[1].0 - ctr.0, af[1].1 - ctr.1);
    let mut wedge = style.clone();
    // each wedge is a plain set_fillcolor fill, never a gradient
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

/// C: `emit_html_rules` (htmltable.c:451-515) — the lines drawn between
/// adjacent cells of a ruled table, extended to the table border.
fn emit_html_rules(
    out: &mut Vec<Prim>,
    cp: &html::Cell,
    parent: &html::Tbl,
    pos: Pt,
    color: &str,
    nextc: Option<&html::Cell>,
    scheme: &color::ColorScheme,
) {
    // the rule color is a plain pen/fill color, never a gradient list
    let paint = html_fill(color, 0, false, scheme).0;
    // htmltable.c:458-462 sets both the fill and the pen to the table's pen
    // color, at the 1.0 penwidth the rule pass forced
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
    // the vertical rule: a zero-width filled box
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
    // the horizontal rule: a zero-height filled box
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

/// C: `emit_html_tbl` (htmltable.c:517-593) — fill, rules, border, then the
/// cells, in that z-order.
fn emit_html_tbl(
    out: &mut Vec<Prim>,
    tbl: &html::Tbl,
    pos: Pt,
    label: &TextLabel,
    pm: &mut HtmlPen,
    scheme: &color::ColorScheme,
    ctx: Option<&HtmlAnchorCtx<'_>>,
) {
    // the TABLE element's own doAnchor (htmltable.c:538) — href/target/title
    // only; an ID alone never anchors (and never consumes the counter)
    let do_anchor =
        tbl.data.href.is_some() || tbl.data.target.is_some() || tbl.data.title.is_some();
    // initAnchor (htmltable.c:381-417) runs at its call position — BEFORE the
    // invisible check and the draw — so its id is consumed (the counter only
    // moves forward) and the effective map values are fixed up front.  The
    // id is the element's own non-empty ID, else `<env.objid>_<n>` from the
    // process-global counter; an explicit empty ID counts as absent
    // (`!id || !*id`).  initMapData (emit.c:163-197) replaces obj->url/
    // tooltip/target only from the element's own non-empty attributes — an
    // empty or absent one leaves the INHERITED value in place (see
    // HtmlAnchorCtx) — and `explicit_tooltip` is sticky: once any anchored
    // ancestor set it, it stays true until endAnchor.  `begin_anchor` fires
    // on the effective url or the (own or inherited) explicit tooltip
    // (htmltable.c:413-416); the values it passes are the effective ones.
    let state: Option<(Option<String>, Option<String>, Option<String>, bool)> = ctx.map(|ctx| {
        if !do_anchor {
            // no initAnchor: the obj state is untouched for the subtree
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
            Some(i) => (ctx.subst)(i),
            None => format!("{}_{}", ctx.obj_id, next_anchor_id()),
        }
    });
    let anchor = match (&state, &id) {
        (Some((url, tooltip, target, explicit)), Some(id))
            if url.is_some() || *explicit =>
        {
            Some((id.clone(), url.clone(), tooltip.clone(), target.clone()))
        }
        _ => None,
    };
    // the cells draw inside the initAnchor..endAnchor window
    // (htmltable.c:549-580), so they see the element's effective map state;
    // endAnchor's restore is the caller's unchanged ctx
    let child_ctx = state.zip(ctx).map(|(st, ctx)| HtmlAnchorCtx {
        obj_id: ctx.obj_id,
        obj_url: st.0,
        obj_tooltip: st.1,
        obj_target: st.2,
        explicit_tooltip: st.3,
        subst: ctx.subst,
    });
    // a FRESH sink: C's anchor wraps only the table's own prims — the node
    // shape drawn before emit_label stays outside it
    let mut tbl_prims = Vec::new();
    let tbl_out: &mut Vec<Prim> = &mut tbl_prims;
    let pts = (
        (tbl.data.b.0.0 + pos.0, tbl.data.b.0.1 + pos.1),
        (tbl.data.b.1.0 + pos.0, tbl.data.b.1.1 + pos.1),
    );
    if tbl.data.style.invisible {
        // htmltable.c:549 draws nothing, but the anchor initAnchor already
        // opened still closes — an EMPTY anchor element in the output
        if let Some((id, url, tooltip, target)) = anchor {
            out.push(Prim::Anchor {
                id: Some(id),
                href: url,
                tooltip,
                target,
                // initAnchor emits the box before the anchor opens
                // (htmltable.c:404-410), so an invisible table still maps
                map: Some(map_rect_area(pts.0, pts.1)),
                children: Vec::new(),
            });
        }
        return;
    }
    // fill first (htmltable.c:545-557)
    if let Some(bg) = &tbl.data.bgcolor {
        let (fill, gradient) = html_fill(
            bg,
            tbl.data.gradientangle as i32,
            tbl.data.style.radial,
            scheme,
        );
        let style = Style {
            fill,
            stroke: Paint::Str("transparent".into()),
            penwidth: pm.penwidth,
            pen: pm.pen,
            gradient,
        };
        if tbl.data.style.rounded {
            // htmltable.c:551-553 — the rounded fill insets its corners by
            // half the border while the square one does not
            round_corners(
                tbl_out,
                &mk_pts(pts, tbl.data.border),
                style,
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
    // the rules and border draw before the cell contents so text is painted
    // above table-level shapes in source-order formats (htmltable.c:559-564)
    pm.penwidth = 1.0;
    let rule_color = tbl.data.pencolor.clone().unwrap_or_else(|| DEFAULT_COLOR.to_string());
    for i in 0..tbl.cells.len() {
        let cp = &tbl.cells[i];
        if cp.hruled || cp.vruled {
            emit_html_rules(tbl_out, cp, tbl, pos, &rule_color, tbl.cells.get(i + 1), scheme);
        }
    }
    if tbl.data.border != 0 {
        do_border(tbl_out, &tbl.data, pts, pm, scheme);
    }
    for cell in &tbl.cells {
        emit_html_cell(tbl_out, cell, pos, label, pm, scheme, child_ctx.as_ref());
    }
    // When the anchor fired it wraps only the table's own prims; when
    // initAnchor ran without firing (no effective url, no explicit tooltip)
    // endAnchor restores the map state and the prims draw unwrapped —
    // appended after the table fill/border, never replacing them.
    if let Some((id, url, tooltip, target)) = anchor {
        out.push(Prim::Anchor {
            id: Some(id),
            href: url,
            tooltip,
            target,
            map: Some(map_rect_area(pts.0, pts.1)),
            children: tbl_prims,
        });
    } else {
        out.append(&mut tbl_prims);
    }
}

/// C: `emit_html_cell` (htmltable.c:626-677) — the cell's fill and border,
/// then its child.
fn emit_html_cell(
    out: &mut Vec<Prim>,
    cell: &html::Cell,
    pos: Pt,
    label: &TextLabel,
    pm: &mut HtmlPen,
    scheme: &color::ColorScheme,
    ctx: Option<&HtmlAnchorCtx<'_>>,
) {
    // the cell's own doAnchor (htmltable.c:633) — href/target/title only; an
    // ID alone never anchors
    let do_anchor = cell.data.href.is_some()
        || cell.data.target.is_some()
        || cell.data.title.is_some();
    // initAnchor (htmltable.c:381-417) runs at its call position — before the
    // invisible check and the draw.  See emit_html_tbl for the id and
    // initMapData semantics: own non-empty attributes replace the INHERITED
    // values, `explicit_tooltip` is sticky until endAnchor, and the fire
    // gate is the effective url or the (own or inherited) explicit tooltip.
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
            Some(i) => (ctx.subst)(i),
            None => format!("{}_{}", ctx.obj_id, next_anchor_id()),
        }
    });
    let anchor = match (&state, &id) {
        (Some((url, tooltip, target, explicit)), Some(id))
            if url.is_some() || *explicit =>
        {
            Some((id.clone(), url.clone(), tooltip.clone(), target.clone()))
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
    });
    let mut cell_prims = Vec::new();
    let cell_out: &mut Vec<Prim> = &mut cell_prims;
    let pts = (
        (cell.data.b.0.0 + pos.0, cell.data.b.0.1 + pos.1),
        (cell.data.b.1.0 + pos.0, cell.data.b.1.1 + pos.1),
    );
    if cell.data.style.invisible {
        // htmltable.c:647 draws nothing; the anchor initAnchor opened still
        // closes — an EMPTY anchor element in the output
        if let Some((id, url, tooltip, target)) = anchor {
            out.push(Prim::Anchor {
                id: Some(id),
                href: url,
                tooltip,
                target,
                map: Some(map_rect_area(pts.0, pts.1)),
                children: Vec::new(),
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
                style,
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
        html::Label::Img(src) => emit_html_img_assert(src, pos),
    }
    // When the anchor fired it wraps only this cell's prims; when initAnchor
    // ran without firing, endAnchor restores the map state and the prims draw
    // unwrapped — appended after the cell fill/border (and any table-level
    // shapes already in `out`), never replacing them.
    if let Some((id, url, tooltip, target)) = anchor {
        out.push(Prim::Anchor {
            id: Some(id),
            href: url,
            tooltip,
            target,
            map: Some(map_rect_area(pts.0, pts.1)),
            children: cell_prims,
        });
    } else {
        out.append(&mut cell_prims);
    }
}

/// C `emit_html_img`'s assertions (htmltable.c:620-621): a missing or empty
/// SRC aborts the reference build (`assert(cp->src)` /
/// `assert(cp->src[0])`, DEV-009's invariant class); a non-empty src whose
/// usershape failed to load draws nothing.
fn emit_html_img_assert(src: &Option<String>, pos: (f64, f64)) {
    let _ = pos;
    match src {
        None => {
            panic!("C invariant: htmltable.c:621 emit_html_img assert(cp->src) — <IMG> without SRC")
        }
        Some(s) if s.is_empty() => {
            panic!("C invariant: htmltable.c:621 emit_html_img assert(cp->src[0]) — <IMG SRC=\"\">")
        }
        Some(_) => {}
    }
}

/// C: `emit_html_txt` + `emit_htextspans`; `pos` is `env.pos` (the label pos
/// after emit_html_label's valign adjustment).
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
            // C: `gvrender_textspan` renders nothing for an empty span
            // (gvrender.c:419), but the pen still advances below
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

/// The text pen color (`gvrender_set_pencolor(job, lp->fontcolor)`): the
/// name resolves through the *object's* color scheme, which is in effect
/// from `emit_begin_node`/`emit_begin_edge` until the object closes.
fn resolve_color_name(name: &str, scheme: &color::ColorScheme) -> Paint {
    to_paint(color::resolve(scheme, name))
}

/// C: `emit_edge_graphics` for one edge.
/// C `computeoffset_p` (emit.c:1836-1846) — the offset vector at a path end.
fn computeoffset_p(p: Pt, q: Pt, d: f64) -> Pt {
    const EPSILON: f64 = 0.0001; // emit.c:55
    let x = p.0 - q.0;
    let y = p.1 - q.1;
    let d = d / (x * x + y * y + EPSILON).sqrt();
    (y * d, -x * d)
}

/// C `computeoffset_qr` (emit.c:1849-1868) — the offset at the inner cps.
fn computeoffset_qr(p: Pt, q: Pt, r: Pt, s2: Pt, d: f64) -> Pt {
    const EPSILON: f64 = 0.0001; // emit.c:55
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

/// emit.c:2452-2527 — the `color="a:b"` parallel-Bézier draw: one offset
/// Bézier per color, SEP = 2 apart, the walk starting at `-numc2 * off` and
/// stepping by `off` per color.
fn emit_parallel_color_edges(out: &mut Vec<Prim>, e: &EdgeRt, penwidth: f64) {
    const SEP: f64 = 2.0; // emit.c:2364
    // C's numc counts the ':' SEPARATORS (emit.c:2381-2385), one fewer than
    // the colors themselves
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
        // last segment, no next pf1
        offlist[j] = computeoffset_p(pf2, pf3, SEP);
        tmplist[j] = (pf3.0 - numc2 * offlist[j].0, pf3.1 - numc2 * offlist[j].1);

        for paint in colors {
            let style = Style::shape(paint.clone(), paint.clone(), penwidth, e.style.pen());
            // C adds the offset BEFORE each draw (emit.c:2497-2503), so the
            // first color sits at -(numc2-1)*off and the last at
            // (numc-numc2)*off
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
        // the arrows (emit.c:2507-2527): the tail takes colors[1], the head
        // colors[0] — in C's own head/tail naming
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

/// C `Bezier` (utils.c:175-205): de Casteljau on one cubic at `t`, writing
/// the left and right control polygons.
fn bezier_split(v: &[Pt], t: f64) -> ([Pt; 4], [Pt; 4]) {
    let mut vt = [[(0.0f64, 0.0f64); 4]; 4];
    for j in 0..4 {
        vt[0][j] = v[j];
    }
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

/// C `splitBSpline` (emit.c:1917-1968): split at fraction `t` of the
/// polyline-approximated arc length.  A multi-cubic spline keeps whole cubics
/// on either side and splits only the one that contains `t`.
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
        lens[i] = spline::dist(p[0], p[1])
            + spline::dist(p[1], p[2])
            + spline::dist(p[2], p[3]);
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
    // t < 1 makes the loop stop before cnt; C would index out of bounds
    // otherwise, so this clamp is unreachable in C's domain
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

/// emit.c:1973-2050 `multicolor`: one pen color per arc-length fraction, the
/// split at each segment boundary, then the arrows in the first/last color.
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
            // C resolves the pen BEFORE the zero-length skip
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
                    style: Style::shape(
                        e.colors.fill.clone(),
                        paint,
                        penwidth,
                        e.style.pen(),
                    ),
                    filled: false,
                });
                right = r;
                if left.abs() < 1e-5 {
                    break;
                }
            } else if left.abs() < 1e-5 {
                out.push(Prim::Path {
                    pts: right.clone(),
                    style: Style::shape(
                        e.colors.fill.clone(),
                        paint,
                        penwidth,
                        e.style.pen(),
                    ),
                    filled: false,
                });
                break;
            } else {
                let (l, r) = split_bspline(&right, seg.t / (left + seg.t));
                out.push(Prim::Path {
                    pts: l,
                    style: Style::shape(
                        e.colors.fill.clone(),
                        paint,
                        penwidth,
                        e.style.pen(),
                    ),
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

/// The edge's prims in the two groups `emit_end_edge` draws them: the spline
/// (inside the whole-edge anchor when that fired, emit.c:2877-2878) and the
/// labels (AFTER `end_anchor`, emit.c:2937-2953).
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
    // `multicolor` returns 0 and emit_edge_graphics jumps to `done`
    // (emit.c:2396-2401): the segmented draw replaces both the single and
    // the parallel forms
    if let Some(segs) = &e.multi_segs {
        let mut out = Vec::new();
        emit_multicolor_edges(&mut out, e, segs, penwidth);
        emit_edge_labels(&mut labels, e, ctx, st);
        return (out, labels);
    }
    // emit.c:2420-2441: `tapered` replaces BOTH the single and the parallel
    // draws — one filled `taper()` polygon from the first Bézier (the later
    // ones are not drawn), then that Bézier's arrows in the edge's own
    // pen/fill colors
    if e.tapered {
        let mut out = Vec::new();
        let spl = &e.spl[0];
        let pts = crate::common::taper::taper(&spl.list, e.taper_rad, penwidth);
        // gvrender_set_pencolor(job, "transparent") then
        // gvrender_set_fillcolor(job, color): the polygon is a filled shape
        // in the pen colour with no outline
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
        // the pen goes back to `color` and the fill to `fillcolor` before the
        // arrows (emit.c:2432-2434)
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
    // emit.c:2452 — "if more than one color - then generate parallel
    // Béziers, one per color"; the arrows take colors[0] for the head and
    // colors[1] (or colors[0]) for the tail (emit.c:2507-2521)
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
    // arrow_gen resets the line style to the default (solid) per arrow, and
    // fills with `obj->fillcolor` — the edge's `fillcolor` (which defaults to
    // the pen color, emit.c:2412-2416), not the pen itself
    let arrow_style = Style::shape(
        e.colors.fill.clone(),
        e.colors.stroke.clone(),
        penwidth,
        Pen::Solid,
    );
    // emit.c:2660-2672 draws — and arms the arrows of — every Bézier in turn
    for spl in &e.spl {
        out.push(Prim::Path {
            pts: spl.list.clone(),
            style: edge_style.clone(),
            filled: false,
        });
        if spl.sflag != 0 {
            // arrow_gen takes the base POINT and subtracts the tip itself
            // (arrows.c:1164-1166); the arrowsize scaling happens per type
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
        // emit.c:2677-2678 — arrow_gen resets the pen to the default style,
        // so C re-applies the edge list for a multi-Bezier edge whose arc
        // carries an arrow.  The prims here carry their own style, but the
        // re-apply re-runs the unsupported-word warnings.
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

/// C: `emit_end_edge`'s four `emit_edge_label` calls (emit.c:3004-3026) —
/// main label, xlabel, head label, tail label, each wrapped in its own part
/// anchor when that part's url or explicit tooltip fired.
fn emit_edge_labels(
    out: &mut Vec<Prim>,
    e: &EdgeRt,
    ctx: &HtmlAnchorCtx<'_>,
    st: &EdgeMapState,
) {
    // emit.c:3014-3019 — the xlabel comes between the plain label and the
    // exterior labels, and shares the main label's map values (both pass
    // EMIT_ELABEL with `labelurl`/`labeltooltip`/`labeltarget`)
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

/// C: `emit_edge_label` (emit.c:2885-2931) — the `set` check sits with the
/// caller; `emit_label` runs inside the part anchor when `(url || explicit)`
/// opened one (the port wraps the label prims in an [`Prim::Anchor`]
/// instead).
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
        // map_label (emit.c:666-692): the label's own box, on either device
        // class — an edge label keeps its rectangle even where the edge
        // itself has no area (the `_np` devices)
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
                // emit_edge_label opens the label anchor after emit_label
                // under EMIT_CLUSTERS_LAST (emit.c:2916-2923)
                last: true,
            }),
            children: prims,
        }];
    }
    out.append(&mut prims);
}

/// C: `arrow_gen` (arrows.c:1145-1180) mapped onto the [`Prim`] list — every
/// draw op takes the reset default style (`arrow_style`: solid, the stroke
/// color, the edge penwidth).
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
    // arrow_gen draws into EMIT_TDRAW/EMIT_HDRAW (emit.c:2669-2674)
    out.push(Prim::Role(role));
    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        eprintln!("arw p=({:.4},{:.4}) u=({:.4},{:.4}) flag={}", p.0, p.1, u.0, u.1, flag);
        for op in spline::arrow_gen(p, u, arrowsize, penwidth, flag) {
            match op {
                spline::ArrowOp::Polygon(pts, _) => {
                    for pt in &pts {
                        eprintln!("arwout| poly ({:.4},{:.4})", pt.0, pt.1);
                    }
                }
                spline::ArrowOp::Polyline(pts) => {
                    for pt in &pts {
                        eprintln!("arwout| line ({:.4},{:.4})", pt.0, pt.1);
                    }
                }
                _ => {}
            }
        }
    }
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
            spline::ArrowOp::Ellipse((ll, ur), filled) => {
                // gvrender_ellipse's two box points; the Prim carries
                // (center, the second point) — svg_ellipse prints
                // cx=(a+b)/2, rx=(b-a)/2
                out.push(Prim::Ellipse {
                    p0: ((ll.0 + ur.0) / 2.0, (ll.1 + ur.1) / 2.0),
                    p1: ur,
                    style: arrow_style.clone(),
                    filled,
                })
            }
            spline::ArrowOp::Curve(pts) => out.push(Prim::Path {
                pts,
                style: arrow_style.clone(),
                filled: false,
            }),
        }
    }
    // back to the edge's own spline buffer
    out.push(Prim::Role(Role::EDraw));
}

/// `arrow_gen`'s direction vector: `u = u − p`, nudged by `EPSILON`
/// (arrows.c:26) and scaled to `ARROW_LENGTH · arrowsize`.
#[allow(dead_code, reason = "the T7a arrow rewrite took the callers; kept for the M0 pins")]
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

/// `emit_background`'s color work (emit.c:1478-1526), split out so the
/// resolution — and its unknown-color warnings — runs in `emit_page`'s order,
/// before the graph label, the clusters and every node/edge.  `None` means
/// the page paints nothing (a truecolor device with `bgcolor=transparent`).
fn background_paint(graph: &Graph) -> Option<(Paint, Paint, Option<Gradient>)> {
    let scheme = colorscheme_of(graph);
    let scheme = &scheme;
    let bgcolor = graph
        .attr(&[], AttrCat::Graph, "bgcolor")
        .unwrap_or("")
        .to_string();
    // emit_background's two flags (emit.c:1482-1499): `dfltColor` marks the
    // assumed-white case, which a NO_WHITE_BG device does not paint at all.
    let mut dflt = bgcolor.is_empty();
    let mut spec = if dflt {
        "white".to_string()
    } else {
        bgcolor.clone()
    };
    // a device without truecolor rewrites `transparent` to white (and paints)
    if !color::device_truecolor() && spec == "transparent" {
        spec = "white".to_string();
        dflt = true;
    }
    if (color::device_truecolor() && spec == "transparent")
        || (color::device_no_white_bg() && dflt)
    {
        return None;
    }
    // emit_background's gradient arm (emit.c:1497-1519): the canvas box is
    // filled with the list's first color and its partner is the second stop;
    // `style=radial` on the graph selects the radial form
    // (checkClusterStyle, emit.c:1504).
    let mut gradient = None;
    // gvrender_set_pencolor(job, "transparent") always follows the fill
    // (emit.c:1507, :1522-1523); in the gradient arm it sits between the fill
    // and the second stop, so the warning order follows.
    let pen;
    let fill = if dflt {
        // the default white fill is special-cased in resolveColor (no
        // warning possible), but the pen still resolves
        let fill = to_paint(color::resolve(scheme, "white"));
        pen = to_paint(color::resolve(scheme, "transparent"));
        fill
    } else if let Some((c0, c1, frac)) = find_stop_color(&spec) {
        // checkClusterStyle's flag read (emit.c:1508) — its return value is
        // dropped here, so only the flags matter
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

/// `emit_label`'s pen resolution for the root graph label (emit.c:1892):
/// `gvrender_set_pencolor(job, lp->fontcolor)` with the page's scheme.  The
/// Prim build resolves it again (the unknown-name notice is once-guarded), so
/// this early call only fixes the warning's position in emit_page's order.
fn graph_label_font_diag(graph: &Graph) {
    if graph
        .attr(&[], AttrCat::Graph, "label")
        .is_none_or(str::is_empty)
    {
        return;
    }
    let scheme = colorscheme_of(graph);
    let font = text::graph_font(graph);
    let _ = color::resolve(&scheme, &font.color);
}

/// C: `emit_background` — the page rectangle.
fn emit_background(
    out: &mut Vec<Prim>,
    clip: (Pt, Pt),
    bg: Option<(Paint, Paint, Option<Gradient>)>,
) {
    let Some((fill, pen, gradient)) = bg else { return };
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

/// C: interpretCRNL (emit.c:259-291) — a backslash introduces one of three
/// line-break spellings; every other dyad loses the backslash, and a
/// trailing backslash disappears.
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

/// C: preprocessTooltip (emit.c:299-317) — the root graph's charset decides
/// latin1ToUTF8 vs htmlEntityUTF8, then interpretCRNL rewrites the breaks.
/// Only explicit tooltip ATTRIBUTES pass through here; a tooltip that falls
/// back to the object's label is gv_strdup(obj->label) (emit.c:184).
fn preprocess_tooltip(graph: &Graph, s: &str) -> String {
    interpret_crnl(&text::preprocess_charset(graph, s))
}

/// C: GD_drawing(root)->id (input.c:787-788) — the root's `id` attribute,
/// substituted once at graph init.  do_graph_label runs first (input.c:711),
/// so `\L` already resolves to the root label's text.
fn drawing_id(graph: &Graph) -> Option<String> {
    let raw = graph.attr(&[], AttrCat::Graph, "id").filter(|v| !v.is_empty())?;
    // the label record is not stored on the model; re-derive it only when
    // the id actually asks for it
    let ltext = if raw.contains("\\L") {
        root_label_text(graph)
    } else {
        None
    };
    Some(text::subst_obj_graph(&graph.name, ltext.as_deref(), raw, true))
}

/// `GD_label(g)->text` for the root: the table body's literal `<TABLE>`
/// (htmltable.c:1937-1940), an HTML string's source, or a plain label's
/// substituted and entity-decoded text (labels.c:169-180).
fn root_label_text(graph: &Graph) -> Option<String> {
    let raw = graph
        .attr(&[], AttrCat::Graph, "label")
        .filter(|l| !l.is_empty())?;
    let font = text::graph_font(graph);
    let mut quiet = html::HtmlDiag::new(false);
    Some(text::make_graph_label(graph, &font, raw, &mut quiet).text)
}

/// getObjId's non-root spelling (emit.c:229-247): `{gid}_{pfx}{seq}`, or
/// `{pfx}{seq}` without a root id.
fn prefixed_obj_id(graph: &Graph, pfx: &str, seq: impl std::fmt::Display) -> String {
    match drawing_id(graph) {
        Some(gid) => format!("{gid}_{pfx}{seq}"),
        None => format!("{pfx}{seq}"),
    }
}

/// getObjId on the root graph (emit.c:229-247): the explicit `id` attribute
/// — substituted by initMapData with the root's label text as `\L` — else
/// `graph<AGSEQ>`.
fn root_obj_id(graph: &Graph, label_text: Option<&str>) -> String {
    graph
        .attr(&[], AttrCat::Graph, "id")
        .filter(|v| !v.is_empty())
        .map(|v| text::subst_obj_graph(&graph.name, label_text, v, true))
        .unwrap_or_else(|| "graph0".to_string())
}
/// `svg_print_id_class`'s class tail (gvrender_core_svg.c:98-114): the
/// object kind, then `agget(obj, "class")` when non-empty — the attribute
/// text goes through `gvputs_xml` unchanged (no substitution).
fn group_class(kind: &str, cls: Option<&str>) -> String {
    match cls.filter(|c| !c.is_empty()) {
        Some(c) => format!("{kind} {c}"),
        None => kind.to_string(),
    }
}
/// `do_graph_label`'s position bits (input.c:851-866) for the ROOT graph:
/// the root defaults to `LABEL_AT_BOTTOM`, `labelloc` starting with `t`
/// selects TOP, and `labeljust` `l`/`r` add LEFT/RIGHT (const.h:175-178).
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

/// `emit_graph`'s root graph label (emit.c:3653-3655): `GD_label` drawn right
/// after the background, wrapped in the root's anchor (`initObjMapData`,
/// emit.c:3578).  The label record itself was built at graph init
/// (`do_graph_label`) and placed by `gv_postprocess`; this only draws it.
fn graph_label_prims(graph: &Graph, pos: Pt, dimen: Pt, out: &mut Vec<Prim>) -> Option<String> {
    let font = text::graph_font(graph);
    let raw = graph
        .attr(&[], AttrCat::Graph, "label")
        .filter(|l| !l.is_empty())?;
    let mut quiet = html::HtmlDiag::new(false);
    let mut label = text::make_graph_label(graph, &font, raw, &mut quiet);
    label.pos = pos;
    label.dimen = dimen;
    label.set = true;
    let scheme = colorscheme_of(graph);
    // emit_graph's initObjMapData (emit.c:3578) + the group id the page
    // writes (`getObjId` on the root: the explicit `id` attribute IS the
    // object id (emit.c:219-223, substituted at emit.c:176), else
    // `graph<AGSEQ>` - the page-level `<g id="graph0">` group above does not
    // honor it yet, so neither does this; the anchor base does)
    let subst = |v: &str| text::subst_obj_graph(&graph.name, Some(&label.text), v, true);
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
    };
    out.push(Prim::Role(Role::GLabel));
    emit_plain_label(out, &label, &scheme, Some(&ctx));
    out.push(Prim::Role(Role::GDraw));
    // C: GD_label(g)->text — what initObjMapData hands the map data as the
    // default tooltip (emit.c:328, :184), and the \L replacement for every
    // later substitution on this object
    Some(label.text)
}

/// `emit_view`'s walk with the prims that precede the node/edge walk — `emit_page`'s
/// order (emit.c:3652-3664): background, then the root graph label, then
/// `emit_view`'s clusters, then the nodes/edges.
fn emit_prefixed(
    graph: &Graph,
    nodes: &[NodeRt],
    edges: &[EdgeRt],
    clip: (Pt, Pt),
    bg: Option<(Paint, Paint, Option<Gradient>)>,
    prefix: Vec<Prim>,
    target: ImageTarget,
    layer: Option<&layers::LayerSel<'_>>,
) -> Vec<Prim> {
    let mut out: Vec<Prim> = Vec::new();
    // layerPagePrefix (emit.c:196-205): the id prefix every object on a page
    // past the first carries
    let pfx = layer
        .and_then(layers::LayerSel::id_prefix)
        .unwrap_or_default();
    emit_background(&mut out, clip, bg);
    out.extend(prefix);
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
    // `agfstnode`'s view: a node deleted by neato's `-x` Reduce
    // (stuff.c:216-227) is gone from C's walk, the arena keeps its row
    let live = graph.node_live();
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
    // emit.c:1807 — `emit_node` draws only when the node is on this page's
    // layer as well as inside the box
    let node_on_layer =
        |id: NodeId| layer.is_none_or(|s| layers::node_in_layer(graph, id, s));
    // emit.c:3039 — `edge_in_box(e, job->clip) && edge_in_layer(job, e)`
    let edge_on_layer = |ei: usize| layer.is_none_or(|s| layers::edge_in_layer(graph, ei, s));
    for id in 0..nodes.len() {
        if live[id] && !drawn[id] && node_in_box(&nodes[id]) {
            drawn[id] = true;
            if node_on_layer(id) {
                emit_node(&mut out, graph, nodes, id, id + 1, target, &pfx);
            }
        }
        for &ei in &out_edges[id] {
            let ge = &graph.edges[ei];
            let head = ge.head;
            if live[head] && !drawn[head] && node_in_box(&nodes[head]) {
                drawn[head] = true;
                if node_on_layer(head) {
                    emit_node(&mut out, graph, nodes, head, head + 1, target, &pfx);
                }
            }
            // C: `edge_in_box(e, job->clip)` (emit.c:2686) — the spline's bb or
            // an (unplaced counts too) label's box must overlap the page
            if !edge_in_box(&edges[ei], clip) || !edge_on_layer(ei) {
                continue;
            }
            let title = edge_title(graph, ge);
            let comment = edge_comment(graph, ge);
            emit_edge(&mut out, graph, edges, ei, ei + 1, title, comment, &pfx);
        }
    }
    out
}

/// `emit_graph`'s layer loop (emit.c:3711-3718): one page per selected
/// layer, each with its own background, root label, clusters and objects.
///
/// The layer filter is the only difference between the pages — geometry,
/// pagination and the page header are computed once and shared, exactly as in
/// C, where `setup_page` reads the same `job` for every layer.
fn emit_layer_pages(
    graph: &Graph,
    nodes: &[NodeRt],
    edges: &[EdgeRt],
    page: &PageInfo,
    bg: Option<(Paint, Paint, Option<Gradient>)>,
    base_prefix: &[Prim],
    cluster_paths: &[Vec<usize>],
    cluster_draws: &[ClusterDraw],
    cluster_geoms: &[crate::cgraph::model::ClusterGeom],
    target: ImageTarget,
    boundary: &mut Option<String>,
    layers: &layers::Layers,
    plan: &layers::Plan,
    root_id: &str,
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
            cluster_paths,
            cluster_draws,
            cluster_geoms,
            &mut prefix,
            boundary,
            Some(&sel),
        );
        let prims = emit_prefixed(
            graph,
            nodes,
            edges,
            page.clip,
            bg.clone(),
            prefix,
            target,
            Some(&sel),
        );
        // emit_begin_page's NotFirstPage arm (emit.c:3589, :3607-3612): the
        // page object's id carries layerPagePrefix too
        let graph_id = format!("{}{root_id}", sel.id_prefix().unwrap_or_default());
        pages.push(LayerPage {
            // C's `layerIDs` is NULL without a `layers` attribute; the name
            // is only read for a device that wraps pages, so an empty slot is
            // never printed
            id: layers.ids.get(num).cloned().unwrap_or_default(),
            num,
            graph_id,
            prims,
        });
    }
    pages
}

/// C: `emit_node` — the comment, the invis short-circuit, then the group.
fn emit_node(
    out: &mut Vec<Prim>,
    graph: &Graph,
    nodes: &[NodeRt],
    id: NodeId,
    seq: usize,
    image_target: ImageTarget,
    pfx: &str,
) {
    let n = &nodes[id];
    out.push(Prim::Comment(graph.node(id).name.clone()));
    if n.style.invisible {
        return;
    }
    // getObjId (emit.c:219-223): an explicit non-empty `id` attribute IS the
    // object id; otherwise `node<AGSEQ>`.  initObjMapData then runs the id
    // through `strdup_and_subst_obj` (emit.c:176) — the group id, the anchor
    // base and `<a>` wrapper all carry the substituted text
    let attrs = &graph.node(id).attrs;
    let subst = |v: &str| text::subst_obj_node(graph, id, v, Some(&n.label.text), true);
    // getObjId's result — explicit id or `{gid}_node<seq>` — then
    // initObjMapData's strdup_and_subst_obj over the WHOLE spelling
    // (emit.c:176), so a `\\N` inside the root's id prefix resolves to
    // this node's name
    let raw_id = attrs
        .get("id")
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| prefixed_obj_id(graph, "node", seq));
    // layerPagePrefix runs BEFORE getObjId and the substitution covers the
    // whole spelling (emit.c:196-205, :176)
    let obj_id = subst(&format!("{pfx}{raw_id}"));
    // initObjMapData + emit_begin_node's anchor gate (emit.c:327-340,
    // :356-361): url from `href` (then `URL`), tooltip from `tooltip` else
    // the label text, target from `target` — the anchor fires on the url or
    // an EXPLICIT tooltip.  The substitutions see the node as `gobj`
    // (labels.c:295-301): `\L` carries the label text.
    let mut url = attrs
        .get("href")
        .filter(|v| !v.is_empty())
        .or_else(|| attrs.get("URL").filter(|v| !v.is_empty()))
        .map(|v| subst(v));
    // an explicit tooltip runs preprocessTooltip before the substitution
    // (emit.c:328, :314-316); the label fallback is gv_strdup(obj->label)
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
    // the object-level map state the html anchor machinery inherits from
    // (emit.c:1665's initObjMapData, then allocObj's copy — htmltable.c:711-
    // 714): the tooltip here is already the resolved attr-else-label value
    let ctx = HtmlAnchorCtx {
        obj_id: &obj_id,
        obj_url: url.clone(),
        obj_target: target.clone(),
        obj_tooltip: tooltip.clone(),
        explicit_tooltip: tooltip_attr.is_some(),
        subst: &subst,
    };
    let mut children = emit_node_prims(n, &graph.node(id).name, &ctx, image_target);
    if url.is_some() || tooltip_attr.is_some() {
        children = vec![Prim::Anchor {
            id: Some(obj_id.clone()),
            href: url,
            tooltip,
            target,
            map: Some(node_map_area(graph, id, n)),
            children,
        }];
    }
    // emit_node's external-label draw (emit.c:1829-1830): after the shape's
    // gencode returned — the anchor the gencode opened is already closed,
    // so the xlabel sits inside the node group but outside the anchor
    emit_node_xlabel(&mut children, n, &ctx);
    out.push(Prim::Group {
        id: obj_id,
        class: group_class("node", attrs.get("class")),
        title: Some(graph.node(id).name.clone()),
        xdot: XdotTarget::Node(id),
        children,
    });
}

/// C: `svg_begin_edge`'s `<title>` — `strdup_and_subst_obj("\\E", e)` at emit
/// time (gvrender_core_svg.c:385), so the port names it prints are
/// `chkPort`'s `port.name` fields: the post-colon part of the attribute, or
/// the whole attribute when there is no colon, and only when non-empty
/// (`has_tp`, labels.c:316-320).
fn edge_title(graph: &Graph, e: &crate::cgraph::model::Edge) -> String {
    // the `\\E` expansion, through the same substitution `svg_begin_edge`
    // runs — whose `agnameof` prelude reads the shared fallback buffer (the
    // `clobber_alias` rule in [`crate::common::shape::text`])
    text::subst_obj_edge(graph, e, "\\E", None, true)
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
    graph: &Graph,
    edges: &[EdgeRt],
    index: usize,
    _seq: usize,
    title: String,
    comment: String,
    pfx: &str,
) {
    let e = &edges[index];
    let ge = &graph.edges[index];
    out.push(Prim::Comment(comment));
    if e.style.invisible {
        return;
    }
    // the object-level map state (emit_begin_edge, emit.c:2765-2846) and the
    // html anchor context every label's html table inherits from
    let subst = |v: &str| {
        text::subst_obj_edge(
            graph,
            ge,
            v,
            e.label.as_ref().map(|l| l.text.as_str()),
            true,
        )
    };
    // getObjId (emit.c:219-223) + initMapData's `strdup_and_subst_obj`
    // (emit.c:176): the explicit `id` attribute IS the object id, else
    // `edge<AGSEQ>`; the substitution applies to the whole getObjId result
    let raw_id = ge
        .attrs
        .get("id")
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| prefixed_obj_id(graph, "edge", index + 1));
    let obj_id = subst(&format!("{pfx}{raw_id}"));
    let st = edge_map_state(graph, e, ge);
    // the whole-edge map state is what allocObj hands the html draws of the
    // four labels (emit_edge_label emit.c:2916-2922 mutates nothing)
    let ctx = HtmlAnchorCtx {
        obj_id: &obj_id,
        obj_url: st.obj_url.clone(),
        obj_target: st.obj_target.clone(),
        obj_tooltip: st.obj_tooltip.clone(),
        explicit_tooltip: st.explicit_tooltip,
        subst: &subst,
    };
    // C: emit_begin_edge emits the group even when ED_spl is NULL (the
    // nop-failure page), with only the title inside.  The whole-edge anchor
    // (emit.c:2876-2878) wraps ONLY the spline drawing — `emit_end_edge`
    // closes it before the four labels (emit.c:2937-2953).
    let (spline_prims, label_prims) = emit_edge_prims(e, &ctx, &st);
    let mut children = spline_prims;
    if st.obj_url.is_some() || st.explicit_tooltip {
        children = vec![Prim::Anchor {
            id: Some(obj_id.clone()),
            href: st.obj_url.clone(),
            tooltip: st.obj_tooltip.clone(),
            target: st.obj_target.clone(),
            map: Some(edge_map_area(e)),
            children,
        }];
    }
    children.extend(label_prims);
    out.push(Prim::Group {
        id: obj_id,
        class: group_class("edge", ge.attrs.get("class")),
        title: Some(title),
        xdot: XdotTarget::Edge(index),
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
