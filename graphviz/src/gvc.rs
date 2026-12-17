//! The gvc dispatch: layout engines, output devices, and the one layout M0
use crate::cgraph::model::Graph;
use crate::cgraph::write;
pub use crate::layout::LayoutFailure;
use crate::layout::{Diagnostics, LayoutCtx, LayoutEngine};
use std::cell::RefCell;
use std::io;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Dot,
    Neato,
    Fdp,
    Sfdp,
    Twopi,
    Circo,
    Osage,
    Patchwork,
    Nop1,
    Nop2,
}
impl Engine {
    pub fn parse(name: &str) -> Option<Engine> {
        match name {
            "dot" => Some(Engine::Dot),
            "neato" => Some(Engine::Neato),
            "fdp" => Some(Engine::Fdp),
            "sfdp" => Some(Engine::Sfdp),
            "twopi" => Some(Engine::Twopi),
            "circo" => Some(Engine::Circo),
            "osage" => Some(Engine::Osage),
            "patchwork" => Some(Engine::Patchwork),
            "nop" | "nop1" => Some(Engine::Nop1),
            "nop2" => Some(Engine::Nop2),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Dot => "dot",
            Engine::Neato => "neato",
            Engine::Fdp => "fdp",
            Engine::Sfdp => "sfdp",
            Engine::Twopi => "twopi",
            Engine::Circo => "circo",
            Engine::Osage => "osage",
            Engine::Patchwork => "patchwork",
            Engine::Nop1 => "nop1",
            Engine::Nop2 => "nop2",
        }
    }
    fn plugin(self) -> Option<&'static dyn LayoutEngine> {
        match self {
            Engine::Dot => Some(&DOT_PLUGIN),
            Engine::Nop1 => Some(&NOP1_PLUGIN),
            Engine::Nop2 => Some(&NOP2_PLUGIN),
            #[cfg(not(target_family = "wasm"))]
            Engine::Neato => Some(&NEATO_PLUGIN),
            #[cfg(not(target_family = "wasm"))]
            Engine::Fdp => Some(&FDP_PLUGIN),
            #[cfg(not(target_family = "wasm"))]
            Engine::Sfdp => Some(&SFDP_PLUGIN),
            #[cfg(not(target_family = "wasm"))]
            Engine::Twopi => Some(&TWOPI_PLUGIN),
            #[cfg(not(target_family = "wasm"))]
            Engine::Circo => Some(&CIRCO_PLUGIN),
            #[cfg(not(target_family = "wasm"))]
            Engine::Osage => Some(&OSAGE_PLUGIN),
            #[cfg(not(target_family = "wasm"))]
            Engine::Patchwork => Some(&PATCHWORK_PLUGIN),
            // The wasm/web component exposes only the dot and nop engines;
            // the other match arms are compiled out so LTO can discard
            // their layout implementations.
            #[cfg(target_family = "wasm")]
            Engine::Neato
            | Engine::Fdp
            | Engine::Sfdp
            | Engine::Twopi
            | Engine::Circo
            | Engine::Osage
            | Engine::Patchwork => None,
        }
    }
    fn layout_graph(self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        if self != Engine::Dot {
            g.layout.nop_level = match self {
                Engine::Nop1 => 1,
                Engine::Nop2 => 2,
                _ => 0,
            };
        }
        match self.plugin() {
            Some(plugin) => plugin.layout(g, ctx),
            None => Err(LayoutFailure::Unimplemented(self.name())),
        }
    }
}
impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}
impl Engine {
    pub fn landed(self) -> bool {
        !matches!(self, Engine::Fdp | Engine::Sfdp)
    }
}
pub const LAYOUT_PLUGIN_LIST: &str =
    " circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Canon,
    Dot,
    Gv,
    Svg,
    SvgInline,
    Plain,
    PlainExt,
    Json0,
    DotJson,
    Json,
    XdotJson,
    Xdot,
    Xdot12,
    Xdot14,
    Cmap,
    Cmapx,
    CmapxNp,
    Imap,
    ImapNp,
    Ismap,
    Tk,
    Fig,
    Pic,
    Pov,
    Svgz,
    Other(&'static str),
}
pub const DEVICE_PLUGINS: &[(&str, &str)] = &[
    ("canon:dot", "core"),
    ("cmap:map", "core"),
    ("cmapx:map", "core"),
    ("cmapx_np:map", "core"),
    ("dot:dot", "core"),
    ("dot_json:json", "core"),
    ("eps:ps", "core"),
    ("fig:fig", "core"),
    ("gv:dot", "core"),
    ("imap:map", "core"),
    ("imap_np:map", "core"),
    ("ismap:map", "core"),
    ("json:json", "core"),
    ("json0:json", "core"),
    ("pic:pic", "core"),
    ("plain:dot", "core"),
    ("plain-ext:dot", "core"),
    ("pov:pov", "core"),
    ("ps:ps", "core"),
    ("ps2:ps", "core"),
    ("svg:svg", "core"),
    ("svg_inline:svg", "core"),
    ("svgz:svg", "core"),
    ("tk:tk", "core"),
    ("vt:cairo", "vt"),
    ("vt-24bit:cairo", "vt"),
    ("vt-4up:cairo", "vt"),
    ("vt-6up:cairo", "vt"),
    ("vt-8up:cairo", "vt"),
    ("vt-8up2:cairo", "vt"),
    ("xdot:xdot", "core"),
    ("xdot1.2:xdot", "core"),
    ("xdot1.4:xdot", "core"),
    ("xdot_json:json", "core"),
];
const RENDER_TYPES: &[&str] = &[
    "dot", "map", "json", "ps", "fig", "pic", "pov", "svg", "tk", "xdot",
];
fn device_installed(typestr: &str) -> bool {
    cfg!(feature = "svgz") || !typestr.starts_with("svgz:")
}
pub fn device_plugin_loadable(name: &str) -> bool {
    let mut parts = name.splitn(3, ':');
    let ty = parts.next().unwrap_or("");
    let dep = parts.next();
    let pkg = parts.next();
    DEVICE_PLUGINS.iter().any(|(typestr, package)| {
        if !device_installed(typestr) {
            return false;
        }
        let mut e = typestr.splitn(2, ':');
        let ety = e.next().unwrap_or("");
        let edep = e.next();
        if ety != ty {
            return false;
        }
        if let (Some(d), Some(ed)) = (dep, edep)
            && d != ed
        {
            return false;
        }
        if let Some(p) = pkg
            && p != *package
        {
            return false;
        }
        match edep {
            Some(d) => RENDER_TYPES.contains(&d),
            None => true,
        }
    })
}
pub fn plugin_list(name: &str) -> String {
    let (ty, has_colon) = match name.find(':') {
        Some(i) => (&name[..i], true),
        None => (name, false),
    };
    let mut out = String::new();
    let mut new = true;
    if has_colon {
        for (typestr, package) in DEVICE_PLUGINS {
            if !device_installed(typestr) {
                continue;
            }
            let ety = typestr.split(':').next().unwrap_or("");
            if ty.is_empty() || ty.eq_ignore_ascii_case(ety) {
                out.push(' ');
                out.push_str(typestr);
                out.push(':');
                out.push_str(package);
                new = false;
            }
        }
    }
    if new {
        let mut last: Option<&str> = None;
        for (typestr, _) in DEVICE_PLUGINS {
            if !device_installed(typestr) {
                continue;
            }
            let ety = typestr.split(':').next().unwrap_or("");
            if last != Some(ety) {
                out.push(' ');
                out.push_str(ety);
            }
            last = Some(ety);
        }
    }
    out
}
impl Format {
    pub fn parse(name: &str) -> Option<Format> {
        let name = name.split(':').next().unwrap_or(name);
        match name {
            "canon" => Some(Format::Canon),
            "dot" => Some(Format::Dot),
            "gv" => Some(Format::Gv),
            "svg" => Some(Format::Svg),
            "plain" => Some(Format::Plain),
            "cmap" => Some(Format::Cmap),
            "cmapx" => Some(Format::Cmapx),
            "cmapx_np" => Some(Format::CmapxNp),
            "dot_json" => Some(Format::DotJson),
            "eps" => Some(Format::Other("eps")),
            "fig" => Some(Format::Fig),
            "imap" => Some(Format::Imap),
            "imap_np" => Some(Format::ImapNp),
            "ismap" => Some(Format::Ismap),
            "json" => Some(Format::Json),
            "json0" => Some(Format::Json0),
            "pic" => Some(Format::Pic),
            "plain-ext" => Some(Format::PlainExt),
            "pov" => Some(Format::Pov),
            "ps" => Some(Format::Other("ps")),
            "ps2" => Some(Format::Other("ps2")),
            "svg_inline" => Some(Format::SvgInline),
            "svgz" if cfg!(feature = "svgz") => Some(Format::Svgz),
            "svgz" => None,
            "tk" => Some(Format::Tk),
            "vt" => Some(Format::Other("vt")),
            "vt-24bit" => Some(Format::Other("vt-24bit")),
            "vt-4up" => Some(Format::Other("vt-4up")),
            "vt-6up" => Some(Format::Other("vt-6up")),
            "vt-8up" => Some(Format::Other("vt-8up")),
            "vt-8up2" => Some(Format::Other("vt-8up2")),
            "xdot" => Some(Format::Xdot),
            "xdot1.2" => Some(Format::Xdot12),
            "xdot1.4" => Some(Format::Xdot14),
            "xdot_json" => Some(Format::XdotJson),
            _ => None,
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            Format::Canon => "canon",
            Format::Dot => "dot",
            Format::Gv => "gv",
            Format::Svg => "svg",
            Format::SvgInline => "svg_inline",
            Format::Plain => "plain",
            Format::PlainExt => "plain-ext",
            Format::Json0 => "json0",
            Format::DotJson => "dot_json",
            Format::Json => "json",
            Format::XdotJson => "xdot_json",
            Format::Xdot => "xdot",
            Format::Xdot12 => "xdot1.2",
            Format::Xdot14 => "xdot1.4",
            Format::Cmap => "cmap",
            Format::Cmapx => "cmapx",
            Format::CmapxNp => "cmapx_np",
            Format::Imap => "imap",
            Format::ImapNp => "imap_np",
            Format::Ismap => "ismap",
            Format::Tk => "tk",
            Format::Fig => "fig",
            Format::Pic => "pic",
            Format::Pov => "pov",
            Format::Svgz => "svgz",
            Format::Other(name) => name,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub engine: Engine,
    pub format: Format,
    pub diagnostics: RefCell<Diagnostics>,
    pub y_invert: bool,
}
impl Job {
    pub fn layout(&self, g: &mut Graph) -> Result<(), LayoutFailure> {
        g.layout.charset = crate::common::shape::html::find_charset(g);
        let mut ctx = LayoutCtx::default();
        ctx.concentrate = crate::common::map_bool(
            g.attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
                .unwrap_or_default(),
        );
        let result = self.engine.layout_graph(g, &mut ctx);
        *self.diagnostics.borrow_mut() = std::mem::take(&mut ctx.diagnostics);
        result
    }
    pub fn render(&self, g: &mut Graph, w: &mut dyn io::Write) -> io::Result<()> {
        let (known, kind, truecolor, no_white_bg) = match self.format {
            Format::Svg | Format::SvgInline | Format::Svgz => (
                Some(crate::rich::color::KNOWN_COLORS),
                crate::rich::color::ColorKind::RgbaByte,
                true,
                false,
            ),
            #[cfg(not(target_family = "wasm"))]
            Format::Fig => (
                Some(crate::rich::color::FIG_KNOWN_COLORS),
                crate::rich::color::ColorKind::RgbaByte,
                false,
                false,
            ),
            #[cfg(not(target_family = "wasm"))]
            Format::Pov => (
                Some(crate::rich::color::POV_KNOWN_COLORS),
                crate::rich::color::ColorKind::RgbaByte,
                true,
                true,
            ),
            #[cfg(not(target_family = "wasm"))]
            Format::Tk => (None, crate::rich::color::ColorKind::String, false, true),
            #[cfg(not(target_family = "wasm"))]
            Format::Pic => (
                None,
                crate::rich::color::ColorKind::HsvaDouble,
                false,
                false,
            ),
            _ => (None, crate::rich::color::ColorKind::RgbaByte, false, false),
        };
        crate::rich::color::set_device_colors(crate::rich::color::DeviceColors { known, kind });
        crate::rich::color::set_device_truecolor(truecolor);
        crate::rich::color::set_device_no_white_bg(no_white_bg);
        crate::rich::set_device_pad(match self.format {
            Format::Svg | Format::SvgInline | Format::Svgz => crate::rich::DEFAULT_PAD,
            #[cfg(not(target_family = "wasm"))]
            Format::Cmap
            | Format::Cmapx
            | Format::CmapxNp
            | Format::Imap
            | Format::ImapNp
            | Format::Ismap
            | Format::Tk
            | Format::Fig
            | Format::Pic
            | Format::Pov => crate::rich::DEFAULT_PAD,
            _ => 0.0,
        });
        crate::rich::set_device_dpi(match self.format {
            #[cfg(not(target_family = "wasm"))]
            Format::Cmap
            | Format::Cmapx
            | Format::CmapxNp
            | Format::Imap
            | Format::ImapNp
            | Format::Ismap
            | Format::Tk => 96.0,
            #[cfg(not(target_family = "wasm"))]
            Format::Fig => 1440.0,
            _ => crate::rich::DEFAULT_DPI,
        });
        crate::rich::layers::Layers::announce(g);
        crate::rich::set_device_layers(matches!(
            self.format,
            Format::Svg | Format::SvgInline | Format::Svgz | Format::Pov
        ));
        crate::rich::set_output_langname(self.format.name());
        let mode = match self.format {
            Format::Canon => write::Mode::Canon,
            Format::Dot | Format::Gv => {
                let published = crate::render::plain::publish_nop_geometry(g);
                published?;
                crate::render::plain::attach_attrs(g, self.y_invert);
                crate::common::cluster::undo_cluster_edges_emit(g);
                write::Mode::Dot
            }
            Format::Svg | Format::SvgInline | Format::Svgz => {
                let seen = crate::render::svg::render_svg(g, w, self.format == Format::SvgInline)?;
                if seen {
                    self.diagnostics
                        .borrow_mut()
                        .record_count_only(crate::layout::DiagLevel::Err);
                }
                return Ok(());
            }
            Format::Plain => {
                write_raw(w, &self.emit_walk(g))?;
                return self.plain_quiet(g, w, false);
            }
            #[cfg(not(target_family = "wasm"))]
            Format::PlainExt => {
                write_raw(w, &self.emit_walk(g))?;
                return self.plain_quiet(g, w, true);
            }
            #[cfg(not(target_family = "wasm"))]
            Format::Json0 => {
                crate::render::plain::publish_nop_geometry(g)?;
                crate::render::plain::attach_attrs(g, self.y_invert);
                crate::rich::announce_layer_support(g);
                return crate::render::json::render_json(g, w, false);
            }
            #[cfg(not(target_family = "wasm"))]
            Format::DotJson => {
                crate::rich::announce_layer_support(g);
                return crate::render::json::render_json(g, w, false);
            }
            #[cfg(not(target_family = "wasm"))]
            Format::Json => {
                crate::render::plain::publish_nop_geometry(g)?;
                crate::rich::layers::Layers::announce(g);
                crate::rich::set_output_langname("xdot");
                self.json_clone_pass(g);
                crate::rich::set_output_langname("json");
                self.attach_xdot(g, None)?;
                return crate::render::json::render_json(g, w, true);
            }
            #[cfg(not(target_family = "wasm"))]
            Format::XdotJson => {
                crate::rich::announce_layer_support(g);
                return crate::render::json::render_json(g, w, true);
            }
            #[cfg(not(target_family = "wasm"))]
            Format::Xdot | Format::Xdot12 | Format::Xdot14 => {
                crate::render::plain::publish_nop_geometry(g)?;
                let pinned = match self.format {
                    Format::Xdot12 => Some(12),
                    Format::Xdot14 => Some(14),
                    _ => None,
                };
                let raw = self.attach_xdot(g, pinned)?;
                write_raw(w, &raw)?;
                return write::agwrite_mode(g, w, write::Mode::Dot);
            }
            #[cfg(not(target_family = "wasm"))]
            Format::Cmap
            | Format::Cmapx
            | Format::CmapxNp
            | Format::Imap
            | Format::ImapNp
            | Format::Ismap => {
                crate::render::plain::publish_nop_geometry(g)?;
                let rich = if g.layout.nop_level == 0 {
                    crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Dot)
                } else {
                    crate::rich::from_graph_post_nop(g, crate::rich::ImageTarget::Dot, false)
                };
                if rich.error_seen {
                    self.diagnostics
                        .borrow_mut()
                        .record_count_only(crate::layout::DiagLevel::Err);
                }
                let fmt = match self.format {
                    Format::Cmap => crate::render::map::MapFormat::Cmap,
                    Format::Cmapx => crate::render::map::MapFormat::Cmapx,
                    Format::CmapxNp => crate::render::map::MapFormat::CmapxNp,
                    Format::Imap => crate::render::map::MapFormat::Imap,
                    Format::ImapNp => crate::render::map::MapFormat::ImapNp,
                    _ => crate::render::map::MapFormat::Ismap,
                };
                return crate::render::map::render_map(g, &rich, fmt, w);
            }
            #[cfg(not(target_family = "wasm"))]
            Format::Tk | Format::Fig | Format::Pic | Format::Pov => {
                crate::render::plain::publish_nop_geometry(g)?;
                let rich = if g.layout.nop_level == 0 {
                    crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Dot)
                } else {
                    crate::rich::from_graph_post_nop(g, crate::rich::ImageTarget::Dot, false)
                };
                if rich.error_seen {
                    self.diagnostics
                        .borrow_mut()
                        .record_count_only(crate::layout::DiagLevel::Err);
                }
                let device_error = match self.format {
                    Format::Tk => {
                        crate::render::tk::render_tk(g, &rich, w)?;
                        false
                    }
                    Format::Fig => {
                        crate::render::fig::render_fig(g, &rich, w)?;
                        false
                    }
                    Format::Pic => crate::render::pic::render_pic(g, &rich, w)?,
                    _ => {
                        crate::render::pov::render_pov(g, &rich, w)?;
                        false
                    }
                };
                if device_error {
                    self.diagnostics
                        .borrow_mut()
                        .record_count_only(crate::layout::DiagLevel::Err);
                }
                return Ok(());
            }
            Format::Other(_) => return Err(format_not_implemented(&self.format)),
            #[cfg(target_family = "wasm")]
            _ => return Err(format_not_implemented(&self.format)),
        };
        crate::common::cluster::undo_cluster_edges_emit(g);
        write_raw(w, &self.emit_walk(g))?;
        write::agwrite_mode(g, w, mode)
    }
    fn plain_quiet(&self, g: &Graph, w: &mut dyn io::Write, ext: bool) -> io::Result<()> {
        let prev = crate::common::spline::suppress_arrow_warnings(true);
        let out = crate::render::plain::render_plain(g, w, self.y_invert, ext);
        crate::common::spline::suppress_arrow_warnings(prev);
        out
    }
    #[cfg(not(target_family = "wasm"))]
    fn json_clone_pass(&self, g: &Graph) {
        if g.layout.nop_level == 0 {
            let _ = crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Dot);
        } else {
            let _ = crate::rich::from_graph_post_nop(g, crate::rich::ImageTarget::Dot, false);
        }
    }
    #[cfg(not(target_family = "wasm"))]
    fn attach_xdot(&self, g: &mut Graph, pinned: Option<u16>) -> io::Result<Vec<String>> {
        let (version, version_s) = crate::render::xdot::version_for(g, pinned);
        let rich = if g.layout.nop_level == 0 {
            crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Dot)
        } else {
            crate::rich::from_graph_post_nop(g, crate::rich::ImageTarget::Dot, false)
        };
        if rich.error_seen {
            self.diagnostics
                .borrow_mut()
                .record_count_only(crate::layout::DiagLevel::Err);
        }
        let y_off = crate::render::xdot::y_off(g);
        let paths = g.layout.cluster_paths.clone();
        let draws =
            crate::render::xdot::collect(&rich.prims, g, &paths, self.y_invert, y_off, version);
        crate::render::plain::attach_attrs(g, self.y_invert);
        crate::render::xdot::attach(g, &paths, &draws, &version_s);
        Ok(rich.raw_lines())
    }
    fn emit_walk(&self, g: &Graph) -> Vec<String> {
        let rich = if g.layout.nop_level == 0 {
            crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Dot)
        } else {
            crate::rich::from_graph_post_nop(
                g,
                crate::rich::ImageTarget::Dot,
                matches!(self.format, Format::Canon),
            )
        };
        if rich.error_seen {
            self.diagnostics
                .borrow_mut()
                .record_count_only(crate::layout::DiagLevel::Err);
        }
        rich.raw_lines()
    }
}
fn format_not_implemented(format: &Format) -> io::Error {
    #[cfg(target_family = "wasm")]
    const IMPLEMENTED: &str = "canon, dot, gv, svg, svg_inline, plain";
    #[cfg(not(target_family = "wasm"))]
    const IMPLEMENTED: &str = "canon, dot, gv, svg, svg_inline, plain, plain-ext, json, \
         json0, dot_json, xdot, xdot_json, xdot1.2, xdot1.4, cmap, cmapx, \
         cmapx_np, imap, imap_np, ismap";
    io::Error::other(format!(
        "output format \"{}\" is not implemented in this build (implemented: {})",
        format.name(),
        IMPLEMENTED
    ))
}
fn write_raw(w: &mut dyn io::Write, lines: &[String]) -> io::Result<()> {
    for line in lines {
        w.write_all(line.as_bytes())?;
    }
    Ok(())
}
struct DotEngine;
struct NopEngine(u8);
#[cfg(not(target_family = "wasm"))]
struct NeatoEngine;
#[cfg(not(target_family = "wasm"))]
struct PatchworkEngine;
#[cfg(not(target_family = "wasm"))]
struct OsageEngine;
#[cfg(not(target_family = "wasm"))]
struct TwopiEngine;
#[cfg(not(target_family = "wasm"))]
struct CircoEngine;
#[cfg(not(target_family = "wasm"))]
struct FdpEngine;
#[cfg(not(target_family = "wasm"))]
struct SfdpEngine;
static DOT_PLUGIN: DotEngine = DotEngine;
static NOP1_PLUGIN: NopEngine = NopEngine(1);
static NOP2_PLUGIN: NopEngine = NopEngine(2);
#[cfg(not(target_family = "wasm"))]
static PATCHWORK_PLUGIN: PatchworkEngine = PatchworkEngine;
#[cfg(not(target_family = "wasm"))]
static OSAGE_PLUGIN: OsageEngine = OsageEngine;
#[cfg(not(target_family = "wasm"))]
static NEATO_PLUGIN: NeatoEngine = NeatoEngine;
#[cfg(not(target_family = "wasm"))]
static FDP_PLUGIN: FdpEngine = FdpEngine;
#[cfg(not(target_family = "wasm"))]
static SFDP_PLUGIN: SfdpEngine = SfdpEngine;
#[cfg(not(target_family = "wasm"))]
static TWOPI_PLUGIN: TwopiEngine = TwopiEngine;
#[cfg(not(target_family = "wasm"))]
static CIRCO_PLUGIN: CircoEngine = CircoEngine;
impl LayoutEngine for DotEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::dot::dotinit::dot_layout_entry(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
impl LayoutEngine for NopEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        g.layout.nop_level = self.0;
        crate::layout::nop::nop(g, &mut ctx.diagnostics)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(not(target_family = "wasm"))]
impl LayoutEngine for NeatoEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::neato_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(not(target_family = "wasm"))]
impl LayoutEngine for PatchworkEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::patchwork::patchwork_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(not(target_family = "wasm"))]
impl LayoutEngine for OsageEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::osage::osage_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(not(target_family = "wasm"))]
impl LayoutEngine for FdpEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::fdp::fdp_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(not(target_family = "wasm"))]
impl LayoutEngine for TwopiEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::twopi::twopi_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(not(target_family = "wasm"))]
impl LayoutEngine for CircoEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::circo::circo_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(not(target_family = "wasm"))]
impl LayoutEngine for SfdpEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::sfdp::sfdp_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
pub fn layout(g: &mut Graph, engine: Engine) -> Result<(), LayoutFailure> {
    g.layout.charset = crate::common::shape::html::find_charset(g);
    let mut ctx = LayoutCtx::default();
    ctx.concentrate = crate::common::map_bool(
        g.attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
    engine.layout_graph(g, &mut ctx)
}
