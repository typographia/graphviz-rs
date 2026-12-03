//! The map devices — `-Tcmap`, `-Tcmapx`, `-Timap`, `-Tismap` and the
//! `_np` variants (plugin/core/gvrender_core_map.c).
//!
//! A map device draws nothing: its whole engine is `map_begin_page`,
//! `map_begin_anchor` and `map_end_page` (:95-186), and each of them prints
//! the `obj->url_map_*` geometry the emit walk built for the current object
//! (emit.c:342-365 for a point, :640-664 for a rectangle, :1668-1779 for a
//! node, :2849-2873 for an edge).  The geometry reaches the writer on the
//! `Prim::Anchor` markers the display list already carries, in emit order, so
//! this module only transforms and prints it.
//!
//! Two device classes exist.  `cmap`/`cmapx`/`imap` declare
//! `GVRENDER_DOES_MAP_POLYGON` (gvrender_core_map.c:264-266), so a node maps
//! to its real outline (a circle, a polygon or a box) and an edge maps to the
//! polygon around its spline; `ismap`/`cmapx_np`/`imap_np` do not, so a node
//! falls back to its bounding box and an edge gets no area at all
//! (`MapArea::rect` is `None`).

use std::io;

use crate::cgraph::model::Graph;
use crate::rich::{MapGeom, MapShape, Prim, RichResult};
use std::fmt::Write;

/// The six map device names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapFormat {
    Cmap,
    Cmapx,
    CmapxNp,
    Imap,
    ImapNp,
    Ismap,
}

impl MapFormat {
    /// The device's `GVRENDER_DOES_MAP_POLYGON` bit
    /// (gvrender_core_map.c:255-278: `device_features_map` carries
    /// `GVRENDER_DOES_MAP_CIRCLE|GVRENDER_DOES_MAP_POLYGON`, the `_nopoly`
    /// device carries neither).
    fn has_polygons(self) -> bool {
        matches!(self, MapFormat::Cmap | MapFormat::Cmapx | MapFormat::Imap)
    }

    /// C keys the *output* on `job->render.id`, and the `_np` devices share
    /// the render id of their polygon-capable twin (gvrender_core_map.c:228-235
    /// maps `cmapx_np:map` to FORMAT_CMAPX and `imap_np:map` to FORMAT_IMAP);
    /// only `device_features` differ.
    fn render_id(self) -> MapFormat {
        match self {
            MapFormat::CmapxNp => MapFormat::Cmapx,
            MapFormat::ImapNp => MapFormat::Imap,
            other => other,
        }
    }
}

/// `gvrender_ptf_A` (gvrender.c:154-173) with the map device's negative
/// `devscale.y`: `emit_graph` flips it for `GVRENDER_Y_GOES_DOWN`
/// (emit.c:3683-3686), which is why a rectangle's `UR.y` prints as `-0`.
fn ptf(p: (f64, f64), page: &crate::rich::PageInfo, scale: f64) -> (f64, f64) {
    let (tx, ty) = page.translation;
    let sy = -scale;
    if page.rotation != 0 {
        (-(p.1 + ty) * scale, (p.0 + tx) * sy)
    } else {
        ((p.0 + tx) * scale, (p.1 + ty) * sy)
    }
}

/// C `printf("%.0f")`.
fn f0(v: f64) -> String {
    format!("{v:.0}")
}

/// `xml_url_puts` (gvrender_core_map.c:35-39): `gv_xml_escape` with no flags.
fn url_escape(s: &str) -> String {
    let mut out = Vec::new();
    crate::rich::escape_xml(&mut out, s, false, false, false);
    String::from_utf8_lossy(&out).into_owned()
}

/// `gvputs_xml` (gvdevice.c:281-284): `gv_xml_escape` with `dash`/`nbsp`.
fn xml_escape(s: &str) -> String {
    let mut out = Vec::new();
    crate::rich::escape_xml(&mut out, s, false, true, true);
    String::from_utf8_lossy(&out).into_owned()
}

/// The `coords` list of one region, already transformed.
fn coords(shape: MapShape, pts: &[(f64, f64)]) -> String {
    match shape {
        MapShape::Rectangle => {
            // Y_GOES_DOWN so the UL/LR corners swap (gvrender_core_map.c:126-131)
            format!(
                "{},{},{},{}",
                f0(pts[0].0),
                f0(pts[1].1),
                f0(pts[1].0),
                f0(pts[0].1)
            )
        }
        MapShape::Circle => format!(
            "{},{},{}",
            f0(pts[0].0),
            f0(pts[0].1),
            f0(pts[1].0 - pts[0].0)
        ),
        MapShape::Polygon => pts
            .iter()
            .map(|p| format!("{},{}", f0(p.0), f0(p.1)))
            .collect::<Vec<_>>()
            .join(","),
    }
}

struct Ctx<'a> {
    format: MapFormat,
    page: &'a crate::rich::PageInfo,
    scale: f64,
}

impl Ctx<'_> {
    /// `map_output_shape` (gvrender_core_map.c:41-134).
    fn shape(
        &self,
        geom: &MapGeom,
        url: Option<&str>,
        tooltip: Option<&str>,
        target: Option<&str>,
        id: Option<&str>,
        out: &mut String,
    ) {
        let pts: Vec<(f64, f64)> = geom
            .points
            .iter()
            .map(|p| ptf(*p, self.page, self.scale))
            .collect();
        let url = url.filter(|u| !u.is_empty());
        match self.format.render_id() {
            MapFormat::Imap => {
                let Some(url) = url else { return };
                match geom.shape {
                    MapShape::Rectangle => {
                        let _ = writeln!(out,
                        "rect {} {},{} {},{}",
                        url,
                        f0(pts[0].0),
                        f0(pts[1].1),
                        f0(pts[1].0),
                        f0(pts[0].1)
                    );
                    }
                    MapShape::Circle => {
                        let _ = writeln!(out,
                        "circle {} {},{},{}",
                        url,
                        f0(pts[0].0),
                        f0(pts[0].1),
                        f0(pts[1].0 - pts[0].0)
                    );
                    }
                    MapShape::Polygon => {
                        let _ = write!(out, "poly {url}");
                        for p in &pts {
                            let _ = write!(out, " {},{}", f0(p.0), f0(p.1));
                        }
                        out.push('\n');
                    }
                }
            }
            MapFormat::Ismap => {
                let Some(url) = url else { return };
                // the only shape the no-polygon device can produce
                if geom.shape != MapShape::Rectangle {
                    return;
                }
                let _ = writeln!(out,
                    "rectangle ({},{}) ({},{}) {} {}",
                    f0(pts[0].0),
                    f0(pts[1].1),
                    f0(pts[1].0),
                    f0(pts[0].1),
                    url,
                    tooltip.unwrap_or("(null)")
                );
            }
            MapFormat::Cmap | MapFormat::Cmapx | MapFormat::CmapxNp | MapFormat::ImapNp => {
                out.push_str("<area shape=\"");
                out.push_str(match geom.shape {
                    MapShape::Circle => "circle",
                    MapShape::Rectangle => "rect",
                    MapShape::Polygon => "poly",
                });
                out.push('"');
                if let Some(id) = id.filter(|i| !i.is_empty()) {
                    out.push_str(" id=\"");
                    out.push_str(&url_escape(id));
                    out.push('"');
                }
                if let Some(url) = url {
                    out.push_str(" href=\"");
                    out.push_str(&url_escape(url));
                    out.push('"');
                }
                if let Some(t) = target.filter(|t| !t.is_empty()) {
                    out.push_str(" target=\"");
                    out.push_str(&xml_escape(t));
                    out.push('"');
                }
                if let Some(t) = tooltip.filter(|t| !t.is_empty()) {
                    out.push_str(" title=\"");
                    out.push_str(&xml_escape(t));
                    out.push('"');
                }
                out.push_str(" alt=\"\" coords=\"");
                out.push_str(&coords(geom.shape, &pts));
                out.push('"');
                out.push_str(if self.format.render_id() == MapFormat::Cmapx {
                    "/>\n"
                } else {
                    ">\n"
                });
            }
        }
    }

    /// One anchor's regions.  An edge's spline can need several polygons
    /// (100 points each); C prints the first inside the anchor and the rest
    /// from `emit_end_edge` (emit.c:2941-2951) — nothing else emits a region
    /// in between, so they stay adjacent here.
    fn anchor(
        &self,
        area: &crate::rich::MapArea,
        id: Option<&str>,
        url: Option<&str>,
        tooltip: Option<&str>,
        target: Option<&str>,
        out: &mut String,
    ) {
        if self.format.has_polygons() {
            for geom in &area.poly {
                self.shape(geom, url, tooltip, target, id, out);
            }
        } else if let Some((ll, ur)) = area.rect {
            let geom = MapGeom {
                shape: MapShape::Rectangle,
                points: vec![ll, ur],
            };
            self.shape(&geom, url, tooltip, target, id, out);
        }
    }
}

fn walk_one(p: &Prim, ctx: &Ctx<'_>, out: &mut String) {
    match p {
        Prim::Anchor {
            id,
            href,
            tooltip,
            target,
            map: Some(area),
            children,
        } => {
            // a node's or cluster's anchor opens after its label drew
            // (see `MapArea::last`), so the region follows the children
            if area.last {
                walk(children, ctx, out);
                ctx.anchor(
                    area,
                    id.as_deref(),
                    href.as_deref(),
                    tooltip.as_deref(),
                    target.as_deref(),
                    out,
                );
            } else {
                ctx.anchor(
                    area,
                    id.as_deref(),
                    href.as_deref(),
                    tooltip.as_deref(),
                    target.as_deref(),
                    out,
                );
                walk(children, ctx, out);
            }
        }
        Prim::Group { children, .. } | Prim::Anchor { children, .. } => {
            walk(children, ctx, out);
        }
        _ => {}
    }
}

/// `emit_view`'s cluster phase (emit.c:3689-3706): a device with
/// `EMIT_CLUSTERS_LAST` — every map device declares it
/// (gvrender_core_map.c:255) — emits the clusters AFTER the nodes and edges,
/// while the display list keeps the svg order.  A nested cluster is a sibling
/// group of its parent (`emit_end_cluster` runs before the sub-clusters), so
/// one split at this level is enough.
fn walk(prims: &[Prim], ctx: &Ctx<'_>, out: &mut String) {
    // the cluster groups carry their post-order rank on the marker before
    // them (see `Prim::ClusterRank`)
    let mut clusters: Vec<(usize, &Prim)> = Vec::new();
    let mut rank = usize::MAX;
    for p in prims {
        match p {
            Prim::ClusterRank(r) => rank = *r,
            Prim::Group {
                xdot: crate::rich::XdotTarget::Cluster(_),
                ..
            } => clusters.push((rank, p)),
            _ => walk_one(p, ctx, out),
        }
    }
    clusters.sort_by_key(|(r, _)| *r);
    for (_, p) in clusters {
        walk_one(p, ctx, out);
    }
}

/// `gvRender` for a map device: the page header, every anchor's region in
/// emit order, then the page tail.
pub fn render_map(
    g: &Graph,
    rich: &RichResult,
    format: MapFormat,
    w: &mut dyn io::Write,
) -> io::Result<()> {
    // `layers=""` tokenises to zero layers, so `validlayer` is false for
    // every layer number and C emits no page — and the map block is written
    // per page (map_begin_page/map_end_page), so the file stays empty
    if rich.layers.is_empty() {
        return Ok(());
    }
    let ctx = Ctx {
        format,
        page: &rich.page,
        scale: rich.page.scale,
    };
    let mut out = String::new();
    // map_begin_page (gvrender_core_map.c:139-175)
    match format.render_id() {
        MapFormat::Imap => {
            out.push_str("base referer\n");
            if let Some((_, url, _, _)) = &rich.graph_map
                && let Some(url) = url.as_deref().filter(|u| !u.is_empty())
            {
                out.push_str("default ");
                out.push_str(&xml_escape(url));
                out.push('\n');
            }
        }
        MapFormat::Ismap => {
            if let Some((_, url, _, _)) = &rich.graph_map
                && let Some(url) = url.as_deref().filter(|u| !u.is_empty())
            {
                out.push_str("default ");
                out.push_str(&xml_escape(url));
                out.push(' ');
                out.push_str(&xml_escape(&g.name));
                out.push('\n');
            }
        }
        MapFormat::Cmapx => {
            out.push_str("<map id=\"");
            out.push_str(&xml_escape(&g.name));
            out.push_str("\" name=\"");
            out.push_str(&xml_escape(&g.name));
            out.push_str("\">\n");
        }
        _ => {}
    }
    walk(&rich.prims, &ctx, &mut out);
    // map_end_page (:177-200): cmap/cmapx print the page's own region here
    if matches!(format.render_id(), MapFormat::Cmap | MapFormat::Cmapx)
        && let Some((id, url, tooltip, target)) = &rich.graph_map
    {
        let geom = MapGeom {
            shape: MapShape::Rectangle,
            points: vec![rich.page.page_box.0, rich.page.page_box.1],
        };
        ctx.shape(
            &geom,
            url.as_deref(),
            tooltip.as_deref(),
            target.as_deref(),
            Some(id.as_str()),
            &mut out,
        );
    }
    if format.render_id() == MapFormat::Cmapx {
        out.push_str("</map>\n");
    }
    w.write_all(out.as_bytes())
}
