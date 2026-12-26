//! The map devices — `-Tcmap`, `-Tcmapx`, `-Timap`, `-Tismap` and the
use crate::cgraph::model::Graph;
use crate::rich::{MapGeom, MapShape, Prim, RichResult};
use std::fmt::Write;
use std::io;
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
    fn has_polygons(self) -> bool {
        matches!(self, MapFormat::Cmap | MapFormat::Cmapx | MapFormat::Imap)
    }
    fn render_id(self) -> MapFormat {
        match self {
            MapFormat::CmapxNp => MapFormat::Cmapx,
            MapFormat::ImapNp => MapFormat::Imap,
            other => other,
        }
    }
}
fn ptf(p: (f64, f64), page: &crate::rich::PageInfo, scale: f64) -> (f64, f64) {
    let (tx, ty) = page.translation;
    let sy = -scale;
    if page.rotation != 0 {
        (-(p.1 + ty) * scale, (p.0 + tx) * sy)
    } else {
        ((p.0 + tx) * scale, (p.1 + ty) * sy)
    }
}
fn f0(v: f64) -> String {
    crate::render::fmt::fmt_f(v, 0)
}
fn url_escape(s: &str) -> String {
    let mut out = Vec::new();
    crate::rich::escape_xml(&mut out, s, false, false, false);
    String::from_utf8_lossy(&out).into_owned()
}
fn xml_escape(s: &str) -> String {
    let mut out = Vec::new();
    crate::rich::escape_xml(&mut out, s, false, true, true);
    String::from_utf8_lossy(&out).into_owned()
}
fn coords(shape: MapShape, pts: &[(f64, f64)]) -> String {
    match shape {
        MapShape::Rectangle => {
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
            .map_collect(|p| format!("{},{}", f0(p.0), f0(p.1)))
            .join(","),
    }
}
struct Ctx<'a> {
    format: MapFormat,
    page: &'a crate::rich::PageInfo,
    scale: f64,
}
impl Ctx<'_> {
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
            .map_collect(|p| ptf(*p, self.page, self.scale));
        let url = url.filter(|u| !u.is_empty());
        match self.format.render_id() {
            MapFormat::Imap => {
                let Some(url) = url else { return };
                match geom.shape {
                    MapShape::Rectangle => {
                        let _ = writeln!(
                            out,
                            "rect {} {},{} {},{}",
                            url,
                            f0(pts[0].0),
                            f0(pts[1].1),
                            f0(pts[1].0),
                            f0(pts[0].1)
                        );
                    }
                    MapShape::Circle => {
                        let _ = writeln!(
                            out,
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
                if geom.shape != MapShape::Rectangle {
                    return;
                }
                let _ = writeln!(
                    out,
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
            ..
        } => {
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
        Prim::Group { children, .. }
        | Prim::Anchor { children, .. }
        | Prim::Channel { children, .. } => {
            walk(children, ctx, out);
        }
        _ => {}
    }
}
fn walk(prims: &[Prim], ctx: &Ctx<'_>, out: &mut String) {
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
    crate::common::sort::sort_by_key(&mut clusters, &mut |(r, _)| *r);
    for (_, p) in clusters {
        walk_one(p, ctx, out);
    }
}
pub fn render_map(
    g: &Graph,
    rich: &RichResult,
    format: MapFormat,
    w: &mut dyn io::Write,
) -> io::Result<()> {
    if rich.layers.is_empty() {
        return Ok(());
    }
    let ctx = Ctx {
        format,
        page: &rich.page,
        scale: rich.page.scale,
    };
    let mut out = String::new();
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
                out.push_str(&xml_escape(&g.name()));
                out.push('\n');
            }
        }
        MapFormat::Cmapx => {
            out.push_str("<map id=\"");
            out.push_str(&xml_escape(&g.name()));
            out.push_str("\" name=\"");
            out.push_str(&xml_escape(&g.name()));
            out.push_str("\">\n");
        }
        _ => {}
    }
    walk(&rich.prims, &ctx, &mut out);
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
use crate::common::iter::IteratorExt as _;
