//! -Tpic -- port of plugin/core/gvrender_core_pic.c.
//!
//! pic is a troff pre-processor language: the device prints a long preamble
//! once per page, then one statement per primitive in device coordinates
//! (dpi 72, no y flip).  Fonts go through a PostScript-name to troff-code
//! table and are cached, so only a change emits a ".ft" line; the point size
//! is cached the same way.

use std::io;

use crate::cgraph::model::Graph;
use crate::common::textspan::Font;
use crate::render::devfmt;
use crate::render::fmt::fmt_f;
use crate::common::shape::Pt;
use crate::rich::{PageInfo, Prim, RichResult};

/// C: fonttab[] (gvrender_core_pic.c:101-136) -- PostScript name to troff
/// two-letter code, in the table's own order.
const FONTTAB: &[(&str, &str)] = &[
    ("AvantGarde-Demi", "AB"),
    ("AvantGarde-BookOblique", "AI"),
    ("AvantGarde-Book", "AR"),
    ("AvantGarde-DemiOblique", "AX"),
    ("Times-Bold", "B "),
    ("Times-BoldItalic", "BI"),
    ("Courier-Bold", "CB"),
    ("Courier", "CO"),
    ("Courier-BoldOblique", "CX"),
    ("Helvetica", "H "),
    ("Helvetica-Bold", "HB"),
    ("Helvetica-Oblique", "HI"),
    ("Helvetica-BoldOblique", "HX"),
    ("Helvetica-Narrow-Bold", "Hb"),
    ("Helvetica-Narrow-Oblique", "Hi"),
    ("Helvetica-Narrow", "Hr"),
    ("Helvetica-Narrow-BoldOblique", "Hx"),
    ("Times-Italic", "I "),
    ("Bookman-Demi", "KB"),
    ("Bookman-LightItalic", "KI"),
    ("Bookman-Light", "KR"),
    ("Bookman-DemiItalic", "KX"),
    ("NewCenturySchlbk-Bold", "NB"),
    ("NewCenturySchlbk-Italic", "NI"),
    ("NewCenturySchlbk-Roman", "NR"),
    ("NewCenturySchlbk-BoldItalic", "NX"),
    ("Palatino-Roman", "PA"),
    ("Palatino-Bold", "PB"),
    ("Palatino-Italic", "PI"),
    ("Palatino-BoldItalic", "PX"),
    ("Times-Roman", "R "),
    ("Symbol", "S "),
    ("ZapfDingbats", "ZD"),
];

struct Pic<'a> {
    out: Vec<u8>,
    page: &'a PageInfo,
    /// job->window: the cached font name and size
    cached_name: Option<String>,
    cached_size: Option<f64>,
    /// a non-troff font name is an agerrorf (rc 1), not a warning
    error: bool,
}

pub fn render_pic(graph: &Graph, rich: &RichResult, w: &mut dyn io::Write) -> io::Result<bool> {
    if let Some(why) = &rich.boundary {
        return Err(io::Error::other(why.clone()));
    }
    let mut p = Pic {
        out: Vec::new(),
        page: &rich.page,
        cached_name: None,
        cached_size: None,
        error: false,
    };
    if let Some(c) = &rich.comment {
        p.comment(c);
    }
    p.begin_graph(graph);
    // `layers=""` tokenises to zero layers, so `validlayer` is false for
    // every layer number and C emits no page at all (emit.c:1150-1153) —
    // only the graph's own header and footer reach the file
    if !rich.layers.is_empty() {
        p.begin_page();
        for prim in &rich.prims {
            p.prim(prim);
        }
        p.end_page();
    }
    p.end_graph();
    w.write_all(&p.out)?;
    Ok(p.error)
}

impl Pic<'_> {
    fn comment(&mut self, s: &str) {
        // pic_comment: pic_comments is "# "
        self.out.extend_from_slice(b"#  ");
        devfmt::push_latin1(&mut self.out, s);
        self.out.push(b'\n');
    }

    fn begin_graph(&mut self, graph: &Graph) {
        self.out
            .extend_from_slice(b".\\\"  Creator: graphviz version ");
        self.out.extend_from_slice(crate::VERSION.as_bytes());
        self.out.extend_from_slice(b" (");
        self.out.extend_from_slice(crate::BUILD_DATE.as_bytes());
        self.out.extend_from_slice(b")\n.\\\"  Title: ");
        // pic_begin_graph prints agnameof(obj->u.g) verbatim, so an
        // anonymous graph keeps its "%1" name
        devfmt::push_latin1(&mut self.out, &graph.name);
        self.out
            .extend_from_slice(b"\n.\\\"  save point size and font\n.nr .S \\n(.s\n.nr DF \\n(.f\n");
    }

    fn end_graph(&mut self) {
        self.out
            .extend_from_slice(b".\\\"  restore point size and font\n.ps \\n(.S\n.ft \\n(DF\n");
    }

    /// get_fontscale (:38-63): a power of ten from the page width in inches,
    /// so the .PS scaling keeps troff's number ranges sane.
    fn fontscale(&self) -> f64 {
        let pbr = self.page.page_bb;
        let mut height = devfmt::ps2inch((pbr.1 .1 - pbr.0 .1) as f64);
        let mut width = devfmt::ps2inch((pbr.1 .0 - pbr.0 .0) as f64);
        if self.page.rotation == 90 {
            std::mem::swap(&mut width, &mut height);
        }
        let fontscale = if width > 0.0 {
            let mut f = width.log10();
            f += 3.0 - (f as i32) as f64;
            f
        } else {
            3.0
        };
        10f64.powf(fontscale)
    }

    /// pic_begin_page (:190-283).
    fn begin_page(&mut self) {
        // C's static atomic_flag onetime: only the first page reports, and
        // only a rotation other than 90 is unsupported
        if self.page.rotation != 0 && self.page.rotation != 90 {
            crate::common::warn_stderr("dot pic plugin: rotation unsupported\n");
        }
        let pbr = self.page.page_bb;
        let mut height = devfmt::ps2inch((pbr.1 .1 - pbr.0 .1) as f64);
        let mut width = devfmt::ps2inch((pbr.1 .0 - pbr.0 .0) as f64);
        if self.page.rotation == 90 {
            std::mem::swap(&mut width, &mut height);
        }
        let fontscale = self.fontscale();
        self.out
            .extend_from_slice(format!(".PS {} {}\n", fmt_f(width, 5), fmt_f(height, 5)).as_bytes());
        self.out.extend_from_slice(
            b"#  to change drawing size, multiply the width and height on the .PS line above and the number on the two lines below (rounded to the nearest integer) by a scale factor\n",
        );
        self.out.extend_from_slice(
            format!(
                ".nr SF {}\nscalethickness = {}\n",
                fmt_f(fontscale, 0),
                fmt_f(fontscale, 0)
            )
            .as_bytes(),
        );
        self.out.extend_from_slice(
            b"#  don't change anything below this line in this drawing\n\
#  non-fatal run-time pic version determination, version 2\n\
boxrad=2.0 #  will be reset to 0.0 by gpic only\n\
scale=1.0 #  required for comparisons\n\
#  boxrad is now 0.0 in gpic, else it remains 2.0\n\
#  dashwid is 0.1 in 10th Edition, 0.05 in DWB 2 and in gpic\n\
#  fillval is 0.3 in 10th Edition (fill 0 means black), 0.5 in gpic (fill 0 means white), undefined in DWB 2\n\
#  fill has no meaning in DWB 2, gpic can use fill or filled, 10th Edition uses fill only\n\
#  DWB 2 doesn't use fill and doesn't define fillval\n\
#  reset works in gpic and 10th edition, but isn't defined in DWB 2\n\
#  DWB 2 compatibility definitions\n\
if boxrad > 1.0 && dashwid < 0.075 then X\n\
\tfillval = 1;\n\
\tdefine fill Y Y;\n\
\tdefine solid Y Y;\n\
\tdefine reset Y scale=1.0 Y;\n\
X\n\
reset #  set to known state\n\
#  GNU pic vs. 10th Edition d\\(e'tente\n\
if fillval > 0.4 then X\n\
\tdefine setfillval Y fillval = 1 - Y;\n\
\tdefine bold Y thickness 2 Y;\n\
\t#  if you use gpic and it barfs on encountering \"solid\",\n\
\t# \tinstall a more recent version of gpic or switch to DWB or 10th Edition pic;\n\
\t# \tsorry, the groff folks changed gpic; send any complaint to them;\n\
X else Z\n\
\tdefine setfillval Y fillval = Y;\n\
\tdefine bold Y Y;\n\
\tdefine filled Y fill Y;\n\
Z\n\
#  arrowhead has no meaning in DWB 2, arrowhead = 7 makes filled arrowheads in gpic and in 10th Edition\n\
#  arrowhead is undefined in DWB 2, initially 1 in gpic, 2 in 10th Edition\n\
arrowhead = 7 #  not used by graphviz\n\
#  GNU pic supports a boxrad variable to draw boxes with rounded corners; DWB and 10th Ed. do not\n\
boxrad = 0 #  no rounded corners in graphviz\n\
#  GNU pic supports a linethick variable to set line thickness; DWB and 10th Ed. do not\n\
linethick = 0; oldlinethick = linethick\n\
#  .PS w/o args causes GNU pic to scale drawing to fit 8.5x11 paper; DWB does not\n\
#  maxpsht and maxpswid have no meaning in DWB 2.0, set page boundaries in gpic and in 10th Edition\n\
#  maxpsht and maxpswid are predefined to 11.0 and 8.5 in gpic\n",
        );
        self.out.extend_from_slice(
            format!(
                "maxpsht = {}\nmaxpswid = {}\n",
                fmt_f(height, 6),
                fmt_f(width, 6)
            )
            .as_bytes(),
        );
        self.out.extend_from_slice(
            b"Dot: [\ndefine attrs0 % %; define unfilled % %; define rounded % %; define diagonals % %\n",
        );
    }

    fn end_page(&mut self) {
        self.out.extend_from_slice(b"]\n.PE\n");
    }

    /// picfontname (:155-176): the troff code for a PostScript name; an
    /// unknown name is an agerrorf and falls back to the prefix before the
    /// last '-', then "R".
    fn fontname(&mut self, name: &str) -> String {
        if let Some((_, code)) = FONTTAB.iter().find(|(n, _)| *n == name) {
            return (*code).to_string();
        }
        self.error = true;
        // C's agerrorf prints "Error: " itself
        crate::common::err_stderr(&format!(
            "dot pic plugin: {name} is not a troff font\n"
        ));
        match name.rfind('-') {
            Some(i) => self.fontname(&name[..i]),
            None => "R".to_string(),
        }
    }

    fn prim(&mut self, prim: &Prim) {
        match prim {
            Prim::Group { children, .. } | Prim::Anchor { children, .. } => {
                for c in children {
                    self.prim(c);
                }
            }
            Prim::Comment(s) => self.comment(s),
            Prim::Ellipse { p0, p1, filled, .. } => self.ellipse(*p0, *p1, *filled),
            Prim::Polygon { pts, .. } => self.ptarray(pts, true),
            Prim::Polyline { pts, .. } => self.ptarray(pts, false),
            Prim::Path { pts, .. } => self.bezier(pts),
            Prim::Text {
                pos,
                just,
                text,
                font,
                width,
                yoffset_centerline,
                ..
            } => self.textspan(*pos, *just, text, font, *width, *yoffset_centerline),
            _ => {}
        }
    }

    /// pic_textspan (:349-411).
    fn textspan(
        &mut self,
        pos: Pt,
        just: char,
        text: &str,
        font: &Font,
        width: f64,
        yoffset_centerline: f64,
    ) {
        // drop the display list's span->yoffset_centerline (0.1 * fontsize):
        // pic's core does not add it (textspan.c:45, gvrender_core_pic.c:339)
        let mut p = self.page.ptf((pos.0, pos.1 - yoffset_centerline), false);
        match just {
            'l' => {}
            'r' => p.0 -= width,
            _ => p.0 -= width / 2.0,
        }
        p.1 += font.size / (3.0 * 72.0);
        p.0 += width / (2.0 * 72.0);
        if self.cached_name.as_deref() != Some(font.name.as_str()) {
            let code = self.fontname(&font.name);
            self.out
                .extend_from_slice(format!(".ft {code}\n").as_bytes());
            self.cached_name = Some(font.name.clone());
        }
        let sz = font.size.max(1.0);
        if self.cached_size.is_none_or(|s| (sz - s).abs() > 0.5) {
            let fontscale = self.fontscale();
            self.out.extend_from_slice(
                format!(".ps {}*\\n(SFu/{}u\n", fmt_f(sz, 0), fmt_f(fontscale, 0)).as_bytes(),
            );
            self.cached_size = Some(sz);
        }
        self.out.push(b'"');
        devfmt::puts_nonascii(&mut self.out, text);
        self.out
            .extend_from_slice(format!("\" at ({},{});\n", fmt_f(p.0, 5), fmt_f(p.1, 5)).as_bytes());
    }

    /// pic_ellipse (:413-425).
    fn ellipse(&mut self, p0: Pt, p1: Pt, filled: bool) {
        let a0 = self.page.ptf(p0, false);
        let a1 = self.page.ptf(p1, false);
        self.out.extend_from_slice(
            format!(
                "ellipse attrs0 {}wid {} ht {} at ({},{});\n",
                if filled { "fill " } else { "" },
                fmt_f(devfmt::ps2inch(2.0 * (a1.0 - a0.0)), 5),
                fmt_f(devfmt::ps2inch(2.0 * (a1.1 - a0.1)), 5),
                fmt_f(devfmt::ps2inch(a0.0), 5),
                fmt_f(devfmt::ps2inch(a0.1), 5)
            )
            .as_bytes(),
        );
    }

    /// pic_bezier (:427-453).
    fn bezier(&mut self, pts: &[Pt]) {
        let pts: Vec<Pt> = pts.iter().map(|p| self.page.ptf(*p, false)).collect();
        self.out
            .extend_from_slice(format!("move to ({}, {})", fmt_f(pts[0].0, 0), fmt_f(pts[0].1, 0)).as_bytes());
        let mut v = [pts[0]; 4];
        let mut i = 0usize;
        while i + 3 < pts.len() {
            v[0] = v[3];
            for j in 1..=3 {
                v[j] = pts[i + j];
            }
            for step in 1..=6 {
                let pf = bezier_point(&v, step as f64 / 6.0);
                self.out.extend_from_slice(
                    format!("; spline to ({}, {})", fmt_f(pf.0, 0), fmt_f(pf.1, 0)).as_bytes(),
                );
            }
            i += 3;
        }
        self.out.push(b'\n');
    }

    /// picptarray (:178-190).
    fn ptarray(&mut self, pts: &[Pt], close: bool) {
        let pts: Vec<Pt> = pts.iter().map(|p| self.page.ptf(*p, false)).collect();
        for (i, p) in pts.iter().enumerate() {
            if i == 0 {
                self.out.extend_from_slice(
                    format!("move to ({}, {})", fmt_f(p.0, 0), fmt_f(p.1, 0)).as_bytes(),
                );
            } else {
                self.out.extend_from_slice(
                    format!("; line to ({}, {})", fmt_f(p.0, 0), fmt_f(p.1, 0)).as_bytes(),
                );
            }
        }
        if close {
            self.out.extend_from_slice(
                format!(
                    "; line to ({}, {})",
                    fmt_f(pts[0].0, 0),
                    fmt_f(pts[0].1, 0)
                )
                .as_bytes(),
            );
        }
        self.out.push(b'\n');
    }
}

/// C: Bezier(V, t, NULL, NULL) (utils.c:175) — de Casteljau, shared with the
/// other devices so the subdivision points round identically.
fn bezier_point(v: &[Pt; 4], t: f64) -> Pt {
    crate::render::bezier_at(v, t)
}
