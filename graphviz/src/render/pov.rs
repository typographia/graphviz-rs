//! -Tpov -- port of plugin/core/gvrender_core_pov.c.
//!
//! POV-Ray scene description.  The device declares GVRENDER_DOES_TRANSFORM,
//! so the core hands it raw graph-unit points and the writer applies
//! job->translation and job->scale itself, printing them inside each object
//! as POV translate/scale statements.  Every object carries an explicit z:
//! layerz starts at 0, a cluster permanently subtracts 2 (C never restores
//! it), an edge subtracts 5 for its duration, and each primitive takes a
//! fixed offset from the current layerz so the scene renders back to front.
//!
//! Colors are the pov device's own 118-name knowncolors list (colors.inc):
//! a known name stays a string (with C's Red/Green/Blue renaming), anything
//! else arrives as RGBA_BYTE and prints as rgb<R, G, B> / 256.

use std::io;

use crate::cgraph::model::{AttrCat, Graph};
use crate::common::textspan::Font;
use crate::render::devfmt;
use crate::render::fmt::fmt_f;
use crate::common::shape::Pt;
use crate::rich::color;
use crate::rich::{PageInfo, Paint, Prim, RichResult, XdotTarget};

struct Pov<'a> {
    out: Vec<u8>,
    page: &'a PageInfo,
    /// C: static int layerz -- shifted by clusters and edges
    layerz: i32,
    /// the graph's colorscheme, for the names the display list still carries
    /// as text (the lightgrey/transparent placeholders)
    scheme: color::ColorScheme,
}

pub fn render_pov(graph: &Graph, rich: &RichResult, w: &mut dyn io::Write) -> io::Result<()> {
    if let Some(why) = &rich.boundary {
        return Err(io::Error::other(why.clone()));
    }
    let mut scheme = color::ColorScheme::default();
    scheme.set(graph.attr(&[], AttrCat::Graph, "colorscheme"));
    let mut p = Pov {
        out: Vec::new(),
        page: &rich.page,
        layerz: 0,
        scheme,
    };
    p.begin_job();
    if let Some(c) = &rich.comment {
        p.comment(c);
    }
    p.begin_graph(&graph.name);
    // emit.c:3711-3718 — one page per selected layer; pov_begin_layer
    // (:434-439) prints the banner and re-seeds `layerz` to
    // `layerNum * -10`, which is the only thing that moves the z axis
    let multi = rich.layers.len() > 1;
    for layer in &rich.layers {
        if multi {
            p.out.extend_from_slice(b"//*** begin_layer: ");
            devfmt::push_latin1(&mut p.out, &layer.id);
            p.out.extend_from_slice(
                format!(", {}/{}\n", layer.num, rich.layer_total).as_bytes(),
            );
            p.layerz = layer.num as i32 * -10;
        }
        p.out.extend_from_slice(b"//*** begin_page\n");
        for prim in &layer.prims {
            p.prim(prim);
        }
        p.out.extend_from_slice(b"//*** end_page\n");
        if multi {
            p.out.extend_from_slice(b"//*** end_layer\n");
        }
    }
    p.out.extend_from_slice(b"//*** end_graph\n");
    w.write_all(&p.out)
}

/// POV_COLOR_RGB: the four components as rgb<...> plus the transparency.
fn rgb(c: &[u8; 4], transparency: f64) -> String {
    format!(
        "rgb<{}, {}, {}> transmit {}",
        f93(c[0] as f64 / 256.0),
        f93(c[1] as f64 / 256.0),
        f93(c[2] as f64 / 256.0),
        fmt_f(transparency, 3)
    )
}

/// C: printf("%9.3f") -- the fixed-width form every POV_VECTOR3 component
/// uses.
fn f93(v: f64) -> String {
    let s = fmt_f(v, 3);
    if s.len() < 9 {
        format!("{}{}", " ".repeat(9 - s.len()), s)
    } else {
        s
    }
}

impl Pov<'_> {
    /// pov_begin_job (:366-375).
    fn begin_job(&mut self) {
        self.out.extend_from_slice(
            b"#version 3.6;\n\
global_settings { assumed_gamma 1.0 }\n\
#default { finish { ambient 0.1 diffuse 0.9 } }\n\
#include \"colors.inc\"\n\
#include \"textures.inc\"\n\
#include \"shapes.inc\"\n\
#declare black = Black;\n\
#declare white = White;\n",
        );
    }

    fn comment(&mut self, s: &str) {
        self.out.extend_from_slice(b"//*** comment: ");
        devfmt::push_latin1(&mut self.out, s);
        self.out.push(b'\n');
    }

    /// pov_begin_graph (:377-428): the camera from view/2*scale, then the
    /// fixed sky, ground and light blocks.
    fn begin_graph(&mut self, name: &str) {
        self.out.extend_from_slice(b"//*** begin_graph ");
        devfmt::push_latin1(&mut self.out, name);
        self.out.push(b'\n');
        let (vw, vh) = if self.page.rotation != 0 {
            (
                self.page.height as f64 / self.page.scale,
                self.page.width as f64 / self.page.scale,
            )
        } else {
            (
                self.page.width as f64 / self.page.scale,
                self.page.height as f64 / self.page.scale,
            )
        };
        let x = vw / 2.0 * self.page.scale;
        let y = vh / 2.0 * self.page.scale;
        let d = 500.0;
        let px = (x / d).atan() * 180.0 / std::f64::consts::PI * 2.0;
        let py = (y / d).atan() * 180.0 / std::f64::consts::PI * 2.0;
        self.out.extend_from_slice(
            format!(
                "camera {{ location <{} , {} , -500.000>\n         \
look_at  <{} , {} , 0.000>\n         \
right x * image_width / image_height\n         angle {}\n}}\n",
                fmt_f(x, 3),
                fmt_f(y, 3),
                fmt_f(x, 3),
                fmt_f(y, 3),
                fmt_f(px.max(py) * 1.2, 3)
            )
            .as_bytes(),
        );
        // POV_SKY_AND_GND + POV_LIGHT (:78-127, :44-45).  Written as one
        // literal per line: a line continuation would swallow the indentation.
        self.out.extend_from_slice(
            concat!(
                "//sky\n",
                "plane { <0, 1, 0>, 1 hollow\n",
                "    texture {\n",
                "        pigment { bozo turbulence 0.95\n",
                "            color_map {\n",
                "                [0.00 rgb <0.05, 0.20, 0.50>]\n",
                "                [0.50 rgb <0.05, 0.20, 0.50>]\n",
                "                [0.75 rgb <1.00, 1.00, 1.00>]\n",
                "                [0.75 rgb <0.25, 0.25, 0.25>]\n",
                "                [1.00 rgb <0.50, 0.50, 0.50>]\n",
                "            }\n",
                "            scale <1.00, 1.00, 1.50> * 2.50\n",
                "            translate <0.00, 0.00, 0.00>\n",
                "        }\n",
                "        finish { ambient 1 diffuse 0 }\n",
                "    }\n",
                "    scale 10000\n",
                "}\n",
                "//mist\n",
                "fog { fog_type 2\n",
                "    distance 50\n",
                "    color rgb <1.00, 1.00, 1.00> * 0.75\n",
                "    fog_offset 0.10\n",
                "    fog_alt 1.50\n",
                "    turbulence 1.75\n",
                "}\n",
                "//gnd\n",
                "plane { <0.00, 1.00, 0.00>, 0\n",
                "    texture {\n",
                "        pigment{ color rgb <0.25, 0.45, 0.00> }\n",
                "        normal { bumps 0.75 scale 0.01 }\n",
                "        finish { phong 0.10 }\n",
                "    }\n",
                "}\n",
                "light_source { <1500,3000,-2500> color White }\n",
            )
            .as_bytes(),
        );
    }

    /// pov_color_as_str (:311-358): the pigment statement, with C's
    /// Red/Green/Blue respelling of the three primary names.
    fn color(&self, paint: &Paint, transparency: f64) -> String {
        // C switches on color.type: a name in pov's knowncolors table stays
        // COLOR_STRING, everything else arrives as RGBA_BYTE.  The display
        // list's placeholders (lightgrey, transparent) still carry their
        // text, so finish that resolution here.
        let resolved = match paint {
            Paint::Rgba(_) => None,
            Paint::Str(s) => Some(color::resolve(&self.scheme, s)),
        };
        let c = match (paint, resolved) {
            (_, Some(color::GvColor::String(s))) => {
                let name = match s.as_ref() {
                    "red" => "Red",
                    "green" => "Green",
                    "blue" => "Blue",
                    other => other,
                };
                format!("{name} transmit {}", fmt_f(transparency, 3))
            }
            (Paint::Rgba(c), _) => rgb(c, transparency),
            (_, Some(color::GvColor::Rgba(c))) => rgb(&c, transparency),
            (Paint::Str(s), None) => format!("{s} transmit {}", fmt_f(transparency, 3)),
        };
        format!("pigment {{ color {c} }}\n")
    }

    /// The tail every object shares: the pigment line indented by four.
    fn pigment_tail(&mut self, paint: &Paint, transparency: f64) {
        let p = self.color(paint, transparency);
        self.out.extend_from_slice(b"    ");
        self.out.extend_from_slice(p.as_bytes());
        self.out.extend_from_slice(b"}\n");
    }

    fn vector3(&mut self, x: f64, y: f64, z: f64) {
        self.out.extend_from_slice(
            format!("<{}, {}, {}>", f93(x), f93(y), f93(z)).as_bytes(),
        );
    }

    fn scale3(&mut self, x: f64, y: f64, z: f64) {
        self.out.extend_from_slice(b"    scale    ");
        self.vector3(x, y, z);
        self.out.push(b'\n');
    }

    fn rotate3(&mut self, x: f64, y: f64, z: f64) {
        self.out.extend_from_slice(b"    rotate   ");
        self.vector3(x, y, z);
        self.out.push(b'\n');
    }

    /// One sphere_sweep control point: device coordinates plus the object's
    /// penwidth as the sphere radius.
    fn sweep_point(&mut self, q: Pt, tr: Pt, penwidth: f64) {
        self.out.extend_from_slice(b"    ");
        self.vector3(q.0 + tr.0, q.1 + tr.1, 0.0);
        self.out
            .extend_from_slice(format!(", {}\n", fmt_f(penwidth, 3)).as_bytes());
    }

    fn translate(&mut self, x: f64, y: f64, z: i32) {
        self.out.extend_from_slice(
            format!("    translate<{}, {}, {z}.000>\n", f93(x), f93(y)).as_bytes(),
        );
    }

    fn prim(&mut self, prim: &Prim) {
        match prim {
            Prim::Comment(s) => self.comment(s),
            Prim::Group {
                xdot,
                title,
                children,
                ..
            } => match xdot {
                XdotTarget::Cluster(_) => {
                    self.out.extend_from_slice(b"//*** begin_cluster\n");
                    // C never restores layerz after a cluster (:461-465)
                    self.layerz -= 2;
                    for c in children {
                        self.prim(c);
                    }
                    self.out.extend_from_slice(b"//*** end_cluster\n");
                }
                XdotTarget::Node(_) => {
                    self.out.extend_from_slice(b"//*** begin_node: ");
                    if let Some(t) = title {
                        devfmt::push_latin1(&mut self.out, t);
                    }
                    self.out.push(b'\n');
                    for c in children {
                        self.prim(c);
                    }
                    self.out.extend_from_slice(b"//*** end_node\n");
                }
                XdotTarget::Edge(_) => {
                    self.out.extend_from_slice(b"//*** begin_edge\n");
                    self.layerz -= 5;
                    for c in children {
                        self.prim(c);
                    }
                    self.out.extend_from_slice(b"//*** end_edge\n");
                    self.layerz += 5;
                }
                XdotTarget::Graph => {
                    for c in children {
                        self.prim(c);
                    }
                }
            },
            Prim::Anchor { children, .. } => {
                for c in children {
                    self.prim(c);
                }
            }
            Prim::Ellipse {
                p0,
                p1,
                style,
                filled,
            } => self.ellipse(*p0, *p1, style, *filled),
            Prim::Polygon { pts, style, filled } => self.polygon(pts, style, *filled),
            Prim::Path { pts, style, .. } => self.bezier(pts, style),
            Prim::Polyline { pts, style } => self.polyline(pts, style),
            Prim::Text {
                pos,
                just,
                text,
                font,
                color,
                width,
                yoffset_centerline,
                ..
            } => self.textspan(*pos, *just, text, font, color, *width, *yoffset_centerline),
            _ => {}
        }
    }

    /// pov_ellipse (:541-597): a torus for the rim and, when filled, a
    /// scaled sphere behind it.
    fn ellipse(&mut self, p0: Pt, p1: Pt, style: &crate::rich::Style, filled: bool) {
        self.out.extend_from_slice(b"//*** ellipse\n");
        let z = self.layerz - 6;
        let tr = self.page.translation_for(false);
        let sc = self.page.scale;
        let cx = (p0.0 + tr.0) * sc;
        let cy = (p0.1 + tr.1) * sc;
        let rx = (p1.0 - p0.0) * sc;
        let ry = (p1.1 - p0.1) * sc;
        let w = style.penwidth / (rx + ry) / 2.0 * 5.0;
        let rot = self.page.rotation as f64;

        self.out.extend_from_slice(
            format!("torus {{ {}, {}\n", fmt_f(1.0, 3), fmt_f(w, 3)).as_bytes(),
        );
        self.scale3(rx, (rx + ry) / 4.0, ry);
        self.rotate3(90.0, 0.0, rot);
        self.translate(cx, cy, z);
        self.pigment_tail(&style.stroke, 0.0);

        if filled {
            let p = self.color(&style.fill, 0.0);
            self.out.extend_from_slice(b"sphere {");
            self.vector3(0.0, 0.0, 0.0);
            self.out.extend_from_slice(b", 1.0\n");
            self.scale3(rx, ry, 1.0);
            self.rotate3(0.0, 0.0, rot);
            self.translate(cx, cy, z);
            self.out.extend_from_slice(b"    ");
            self.out.extend_from_slice(p.as_bytes());
            self.out.extend_from_slice(b"}\n");
        }
    }

    /// pov_bezier (:599-641): a b_spline through the control points, with the
    /// first and last point repeated as the sweep's caps.
    fn bezier(&mut self, pts: &[Pt], style: &crate::rich::Style) {
        self.out.extend_from_slice(b"//*** bezier\n");
        let z = self.layerz - 4;
        let p = self.color(&style.fill, 0.0);
        let tr = self.page.translation_for(false);
        let n = pts.len();
        self.out.extend_from_slice(
            format!(
                "sphere_sweep {{\n    b_spline\n    {},\n",
                n + 2
            )
            .as_bytes(),
        );
        for (i, q) in pts.iter().enumerate() {
            self.sweep_point(*q, tr, style.penwidth);
            if i == 0 || i + 1 == n {
                self.sweep_point(*q, tr, style.penwidth);
            }
        }
        self.out.extend_from_slice(b"        tolerance 0.01\n");
        let sc = self.page.scale;
        self.scale3(sc, sc, 1.0);
        self.rotate3(0.0, 0.0, self.page.rotation as f64);
        self.translate(0.0, 0.0, z - 2);
        self.out.extend_from_slice(b"    ");
        self.out.extend_from_slice(p.as_bytes());
        self.out.extend_from_slice(b"}\n");
    }

    /// pov_polygon (:643-684): a linear_spline rim closed back to the first
    /// point, plus the flat polygon fill at 0.25 transparency.
    fn polygon(&mut self, pts: &[Pt], style: &crate::rich::Style, filled: bool) {
        self.out.extend_from_slice(b"//*** polygon\n");
        let z = self.layerz - 2;
        let p = self.color(&style.stroke, 0.0);
        let tr = self.page.translation_for(false);
        let n = pts.len();
        self.out.extend_from_slice(
            format!("sphere_sweep {{\n    linear_spline\n    {},\n", n + 1).as_bytes(),
        );
        for q in pts {
            self.sweep_point(*q, tr, style.penwidth);
        }
        if let Some(q) = pts.first() {
            self.sweep_point(*q, tr, style.penwidth);
        }
        self.out.extend_from_slice(b"    tolerance 0.1\n");
        let sc = self.page.scale;
        self.scale3(sc, sc, 1.0);
        self.rotate3(0.0, 0.0, self.page.rotation as f64);
        self.translate(0.0, 0.0, z - 2);
        self.out.extend_from_slice(b"    ");
        self.out.extend_from_slice(p.as_bytes());
        self.out.extend_from_slice(b"}\n");

        if filled {
            let p = self.color(&style.fill, 0.25);
            self.out
                .extend_from_slice(format!("polygon {{ {n},\n").as_bytes());
            for q in pts {
                self.out.extend_from_slice(b"\n    ");
                self.vector3(q.0 + tr.0, q.1 + tr.1, 0.0);
            }
            self.out.extend_from_slice(b"\n    ");
            self.scale3(sc, sc, 1.0);
            self.rotate3(0.0, 0.0, self.page.rotation as f64);
            self.translate(0.0, 0.0, z - 2);
            self.out.extend_from_slice(b"    ");
            self.out.extend_from_slice(p.as_bytes());
            self.out.extend_from_slice(b"}\n");
        }
    }

    /// pov_polyline (:686-708).
    fn polyline(&mut self, pts: &[Pt], style: &crate::rich::Style) {
        self.out.extend_from_slice(b"//*** polyline\n");
        let z = self.layerz - 6;
        let p = self.color(&style.stroke, 0.0);
        let tr = self.page.translation_for(false);
        self.out.extend_from_slice(
            format!("sphere_sweep {{\n    linear_spline\n    {},\n", pts.len()).as_bytes(),
        );
        for q in pts {
            self.sweep_point(*q, tr, style.penwidth);
        }
        self.out.extend_from_slice(b"    tolerance 0.01\n");
        let sc = self.page.scale;
        self.scale3(sc, sc, 1.0);
        self.rotate3(0.0, 0.0, self.page.rotation as f64);
        self.translate(0.0, 0.0, z);
        self.out.extend_from_slice(b"    ");
        self.out.extend_from_slice(p.as_bytes());
        self.out.extend_from_slice(b"}\n");
    }

    /// pov_textspan (:505-539): the font's own name (not the PostScript
    /// alias), the text at depth 0.25, and the size scaled by job->scale.x.
    fn textspan(
        &mut self,
        pos: Pt,
        just: char,
        text: &str,
        font: &Font,
        color: &Paint,
        width: f64,
        yoffset_centerline: f64,
    ) {
        self.out.extend_from_slice(b"//*** textspan: ");
        devfmt::push_latin1(&mut self.out, text);
        self.out.extend_from_slice(
            format!(", fontsize = {}, fontname = ", fmt_f(font.size, 3)).as_bytes(),
        );
        devfmt::push_latin1(&mut self.out, &font.name);
        self.out.push(b'\n');
        let z = self.layerz - 9;
        // drop the display list's span->yoffset_centerline (0.1 * fontsize):
        // pov's core does not add it (textspan.c:45)
        let mut c = (pos.0, pos.1 - yoffset_centerline);
        match just {
            'l' => {}
            'r' => c.0 -= width,
            _ => c.0 -= width / 2.0,
        }
        let tr = self.page.translation_for(false);
        let sc = self.page.scale;
        let x = (c.0 + tr.0) * sc;
        let y = (c.1 + tr.1) * sc;
        let p = self.color(color, 0.0);
        self.out.extend_from_slice(b"text {\n    ttf \"");
        devfmt::push_latin1(&mut self.out, &font.name);
        self.out.extend_from_slice(b"\",\n    \"");
        devfmt::push_latin1(&mut self.out, text);
        self.out.extend_from_slice(b"\", 0.250, 0.000\n        no_shadow\n");
        self.out.extend_from_slice(
            format!("    scale {}\n", fmt_f(font.size * sc, 3)).as_bytes(),
        );
        self.rotate3(0.0, 0.0, self.page.rotation as f64);
        self.translate(x, y, z);
        self.out.extend_from_slice(b"    ");
        self.out.extend_from_slice(p.as_bytes());
        self.out.extend_from_slice(b"}\n");
    }
}
