//! The gvc dispatch: layout engines, output devices, and the one layout M0
use crate::cgraph::model::Graph;
use crate::cgraph::write;
pub use crate::layout::LayoutFailure;
use crate::layout::{Diagnostics, LayoutCtx, LayoutPlugin};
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
    #[cfg(feature = "layout-force")]
    ForceAtlas2,
    #[cfg(feature = "layout-force")]
    LinLog,
    #[cfg(feature = "layout-tree")]
    Tree,
    #[cfg(feature = "layout-structured")]
    Grid,
    #[cfg(feature = "layout-structured")]
    Sequence,
    #[cfg(feature = "layout-sequence2")]
    Sequence2,
    #[cfg(feature = "layout-layered")]
    Layered,
    #[cfg(feature = "layout-elk-layered")]
    ElkLayered,
    #[cfg(feature = "layout-dagre")]
    Dagre,
    #[cfg(feature = "layout-elk-pack")]
    ElkBox,
    #[cfg(feature = "layout-elk-pack")]
    ElkFixed,
    #[cfg(feature = "layout-elk-pack")]
    ElkRandom,
    #[cfg(feature = "layout-elk-pack")]
    ElkSporeOverlap,
    #[cfg(feature = "layout-elk-pack")]
    ElkSporeCompaction,
    #[cfg(feature = "layout-elk-pack")]
    ElkRectanglePacking,
    #[cfg(feature = "layout-elk-graph")]
    ElkForce,
    #[cfg(feature = "layout-elk-graph")]
    ElkStress,
    #[cfg(feature = "layout-elk-graph")]
    ElkRadial,
    #[cfg(feature = "layout-elk-graph")]
    ElkMrTree,
    #[cfg(feature = "layout-tala")]
    Tala,
    #[cfg(feature = "layout-d2-ports")]
    D2Ports,
    #[cfg(feature = "layout-near")]
    Near,
    #[cfg(feature = "layout-stress-extra")]
    PivotMds,
    #[cfg(feature = "layout-stress-extra")]
    MaxentStress,
    #[cfg(feature = "layout-tree-extra")]
    RadialTree,
    #[cfg(feature = "layout-treemap-extra")]
    StripTreemap,
    #[cfg(feature = "layout-fm3")]
    Fm3,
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
            #[cfg(feature = "layout-force")]
            "forceatlas2" => Some(Engine::ForceAtlas2),
            #[cfg(feature = "layout-force")]
            "linlog" => Some(Engine::LinLog),
            #[cfg(feature = "layout-tree")]
            "tree" => Some(Engine::Tree),
            #[cfg(feature = "layout-structured")]
            "grid" => Some(Engine::Grid),
            #[cfg(feature = "layout-structured")]
            "sequence" => Some(Engine::Sequence),
            #[cfg(feature = "layout-sequence2")]
            "sequence2" => Some(Engine::Sequence2),
            #[cfg(feature = "layout-layered")]
            "layered" => Some(Engine::Layered),
            #[cfg(feature = "layout-elk-layered")]
            "elk-layered" => Some(Engine::ElkLayered),
            #[cfg(feature = "layout-dagre")]
            "dagre" => Some(Engine::Dagre),
            #[cfg(feature = "layout-elk-pack")]
            "elk-box" => Some(Engine::ElkBox),
            #[cfg(feature = "layout-elk-pack")]
            "elk-fixed" => Some(Engine::ElkFixed),
            #[cfg(feature = "layout-elk-pack")]
            "elk-random" => Some(Engine::ElkRandom),
            #[cfg(feature = "layout-elk-pack")]
            "elk-spore-overlap" => Some(Engine::ElkSporeOverlap),
            #[cfg(feature = "layout-elk-pack")]
            "elk-spore-compaction" => Some(Engine::ElkSporeCompaction),
            #[cfg(feature = "layout-elk-pack")]
            "elk-rectangle-packing" => Some(Engine::ElkRectanglePacking),
            #[cfg(feature = "layout-elk-graph")]
            "elk-force" => Some(Engine::ElkForce),
            #[cfg(feature = "layout-elk-graph")]
            "elk-stress" => Some(Engine::ElkStress),
            #[cfg(feature = "layout-elk-graph")]
            "elk-radial" => Some(Engine::ElkRadial),
            #[cfg(feature = "layout-elk-graph")]
            "elk-mrtree" => Some(Engine::ElkMrTree),
            #[cfg(feature = "layout-tala")]
            "tala" => Some(Engine::Tala),
            #[cfg(feature = "layout-d2-ports")]
            "d2-ports" => Some(Engine::D2Ports),
            #[cfg(feature = "layout-near")]
            "near" => Some(Engine::Near),
            #[cfg(feature = "layout-stress-extra")]
            "pivot-mds" => Some(Engine::PivotMds),
            #[cfg(feature = "layout-stress-extra")]
            "maxent-stress" => Some(Engine::MaxentStress),
            #[cfg(feature = "layout-tree-extra")]
            "radial-tree" => Some(Engine::RadialTree),
            #[cfg(feature = "layout-treemap-extra")]
            "strip-treemap" => Some(Engine::StripTreemap),
            #[cfg(feature = "layout-fm3")]
            "fm3" => Some(Engine::Fm3),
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
            #[cfg(feature = "layout-force")]
            Engine::ForceAtlas2 => "forceatlas2",
            #[cfg(feature = "layout-force")]
            Engine::LinLog => "linlog",
            #[cfg(feature = "layout-tree")]
            Engine::Tree => "tree",
            #[cfg(feature = "layout-structured")]
            Engine::Grid => "grid",
            #[cfg(feature = "layout-structured")]
            Engine::Sequence => "sequence",
            #[cfg(feature = "layout-sequence2")]
            Engine::Sequence2 => "sequence2",
            #[cfg(feature = "layout-layered")]
            Engine::Layered => "layered",
            #[cfg(feature = "layout-elk-layered")]
            Engine::ElkLayered => "elk-layered",
            #[cfg(feature = "layout-dagre")]
            Engine::Dagre => "dagre",
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkBox => "elk-box",
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkFixed => "elk-fixed",
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkRandom => "elk-random",
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkSporeOverlap => "elk-spore-overlap",
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkSporeCompaction => "elk-spore-compaction",
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkRectanglePacking => "elk-rectangle-packing",
            #[cfg(feature = "layout-elk-graph")]
            Engine::ElkForce => "elk-force",
            #[cfg(feature = "layout-elk-graph")]
            Engine::ElkStress => "elk-stress",
            #[cfg(feature = "layout-elk-graph")]
            Engine::ElkRadial => "elk-radial",
            #[cfg(feature = "layout-elk-graph")]
            Engine::ElkMrTree => "elk-mrtree",
            #[cfg(feature = "layout-tala")]
            Engine::Tala => "tala",
            #[cfg(feature = "layout-d2-ports")]
            Engine::D2Ports => "d2-ports",
            #[cfg(feature = "layout-near")]
            Engine::Near => "near",
            #[cfg(feature = "layout-stress-extra")]
            Engine::PivotMds => "pivot-mds",
            #[cfg(feature = "layout-stress-extra")]
            Engine::MaxentStress => "maxent-stress",
            #[cfg(feature = "layout-tree-extra")]
            Engine::RadialTree => "radial-tree",
            #[cfg(feature = "layout-treemap-extra")]
            Engine::StripTreemap => "strip-treemap",
            #[cfg(feature = "layout-fm3")]
            Engine::Fm3 => "fm3",
        }
    }
    pub(crate) fn plugin(self) -> Option<&'static dyn LayoutPlugin> {
        match self {
            Engine::Dot => {
                #[cfg(feature = "layout-dot")]
                {
                    Some(&DOT_PLUGIN)
                }
                #[cfg(not(feature = "layout-dot"))]
                {
                    None
                }
            }
            Engine::Nop1 => Some(&NOP1_PLUGIN),
            Engine::Nop2 => Some(&NOP2_PLUGIN),
            #[cfg(feature = "layout-force")]
            Engine::ForceAtlas2 => Some(&FORCEATLAS2_PLUGIN),
            #[cfg(feature = "layout-force")]
            Engine::LinLog => Some(&LINLOG_PLUGIN),
            #[cfg(feature = "layout-tree")]
            Engine::Tree => Some(&TREE_PLUGIN),
            #[cfg(feature = "layout-structured")]
            Engine::Grid => Some(&GRID_PLUGIN),
            #[cfg(feature = "layout-structured")]
            Engine::Sequence => Some(&SEQUENCE_PLUGIN),
            #[cfg(feature = "layout-sequence2")]
            Engine::Sequence2 => Some(&SEQUENCE2_PLUGIN),
            #[cfg(feature = "layout-layered")]
            Engine::Layered => Some(&LAYERED_PLUGIN),
            #[cfg(feature = "layout-elk-layered")]
            Engine::ElkLayered => Some(&ELK_LAYERED_PLUGIN),
            #[cfg(feature = "layout-dagre")]
            Engine::Dagre => Some(&DAGRE_PLUGIN),
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkBox => Some(&ELK_BOX_PLUGIN),
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkFixed => Some(&ELK_FIXED_PLUGIN),
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkRandom => Some(&ELK_RANDOM_PLUGIN),
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkSporeOverlap => Some(&ELK_SPORE_OVERLAP_PLUGIN),
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkSporeCompaction => Some(&ELK_SPORE_COMPACTION_PLUGIN),
            #[cfg(feature = "layout-elk-pack")]
            Engine::ElkRectanglePacking => Some(&ELK_RECTANGLE_PACKING_PLUGIN),
            #[cfg(feature = "layout-elk-graph")]
            Engine::ElkForce => Some(&ELK_FORCE_PLUGIN),
            #[cfg(feature = "layout-elk-graph")]
            Engine::ElkStress => Some(&ELK_STRESS_PLUGIN),
            #[cfg(feature = "layout-elk-graph")]
            Engine::ElkRadial => Some(&ELK_RADIAL_PLUGIN),
            #[cfg(feature = "layout-elk-graph")]
            Engine::ElkMrTree => Some(&ELK_MRTREE_PLUGIN),
            #[cfg(feature = "layout-tala")]
            Engine::Tala => Some(&TALA_PLUGIN),
            #[cfg(feature = "layout-d2-ports")]
            Engine::D2Ports => Some(&D2_PORTS_PLUGIN),
            #[cfg(feature = "layout-near")]
            Engine::Near => Some(&NEAR_PLUGIN),
            #[cfg(feature = "layout-stress-extra")]
            Engine::PivotMds => Some(&PIVOT_MDS_PLUGIN),
            #[cfg(feature = "layout-stress-extra")]
            Engine::MaxentStress => Some(&MAXENT_STRESS_PLUGIN),
            #[cfg(feature = "layout-tree-extra")]
            Engine::RadialTree => Some(&RADIAL_TREE_PLUGIN),
            #[cfg(feature = "layout-treemap-extra")]
            Engine::StripTreemap => Some(&STRIP_TREEMAP_PLUGIN),
            #[cfg(feature = "layout-fm3")]
            Engine::Fm3 => Some(&FM3_PLUGIN),
            Engine::Neato => {
                #[cfg(feature = "layout-neato")]
                {
                    Some(&NEATO_PLUGIN)
                }
                #[cfg(not(feature = "layout-neato"))]
                {
                    None
                }
            }
            Engine::Fdp => {
                #[cfg(feature = "layout-fdp")]
                {
                    Some(&FDP_PLUGIN)
                }
                #[cfg(not(feature = "layout-fdp"))]
                {
                    None
                }
            }
            Engine::Sfdp => {
                #[cfg(feature = "layout-sfdp")]
                {
                    Some(&SFDP_PLUGIN)
                }
                #[cfg(not(feature = "layout-sfdp"))]
                {
                    None
                }
            }
            Engine::Twopi => {
                #[cfg(feature = "layout-twopi")]
                {
                    Some(&TWOPI_PLUGIN)
                }
                #[cfg(not(feature = "layout-twopi"))]
                {
                    None
                }
            }
            Engine::Circo => {
                #[cfg(feature = "layout-circo")]
                {
                    Some(&CIRCO_PLUGIN)
                }
                #[cfg(not(feature = "layout-circo"))]
                {
                    None
                }
            }
            Engine::Osage => {
                #[cfg(feature = "layout-osage")]
                {
                    Some(&OSAGE_PLUGIN)
                }
                #[cfg(not(feature = "layout-osage"))]
                {
                    None
                }
            }
            Engine::Patchwork => {
                #[cfg(feature = "layout-patchwork")]
                {
                    Some(&PATCHWORK_PLUGIN)
                }
                #[cfg(not(feature = "layout-patchwork"))]
                {
                    None
                }
            }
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
/// Space-prefixed list of layout engines compiled into this build.
pub fn layout_plugin_list() -> String {
    let mut out = String::new();
    #[cfg(feature = "layout-circo")]
    out.push_str(" circo");
    #[cfg(feature = "layout-dot")]
    out.push_str(" dot");
    #[cfg(feature = "layout-fdp")]
    out.push_str(" fdp");
    #[cfg(feature = "layout-neato")]
    out.push_str(" neato");
    out.push_str(" nop nop1 nop2");
    #[cfg(feature = "layout-osage")]
    out.push_str(" osage");
    #[cfg(feature = "layout-patchwork")]
    out.push_str(" patchwork");
    #[cfg(feature = "layout-sfdp")]
    out.push_str(" sfdp");
    #[cfg(feature = "layout-twopi")]
    out.push_str(" twopi");
    out
}
/// Comma-separated engine names for the "not implemented" diagnostic.
pub fn implemented_engines() -> String {
    fn add(out: &mut String, name: &str) {
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(name);
    }
    let mut out = String::new();
    #[cfg(feature = "layout-circo")]
    add(&mut out, "circo");
    #[cfg(feature = "layout-dot")]
    add(&mut out, "dot");
    #[cfg(feature = "layout-fdp")]
    add(&mut out, "fdp");
    #[cfg(feature = "layout-neato")]
    add(&mut out, "neato");
    add(&mut out, "nop");
    add(&mut out, "nop1");
    add(&mut out, "nop2");
    #[cfg(feature = "layout-osage")]
    add(&mut out, "osage");
    #[cfg(feature = "layout-patchwork")]
    add(&mut out, "patchwork");
    #[cfg(feature = "layout-sfdp")]
    add(&mut out, "sfdp");
    #[cfg(feature = "layout-twopi")]
    add(&mut out, "twopi");
    out
}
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
    if !cfg!(feature = "svgz") && typestr.starts_with("svgz:") {
        return false;
    }
    if !cfg!(feature = "render-extra") {
        let fmt = typestr.split(':').next().unwrap_or("");
        if matches!(
            fmt,
            "cmap"
                | "cmapx"
                | "cmapx_np"
                | "imap"
                | "imap_np"
                | "ismap"
                | "fig"
                | "pic"
                | "pov"
                | "tk"
        ) {
            return false;
        }
    }
    true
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
            #[cfg(feature = "render-extra")]
            "cmap" => Some(Format::Cmap),
            #[cfg(feature = "render-extra")]
            "cmapx" => Some(Format::Cmapx),
            #[cfg(feature = "render-extra")]
            "cmapx_np" => Some(Format::CmapxNp),
            "dot_json" => Some(Format::DotJson),
            "eps" => Some(Format::Other("eps")),
            #[cfg(feature = "render-extra")]
            "fig" => Some(Format::Fig),
            #[cfg(feature = "render-extra")]
            "imap" => Some(Format::Imap),
            #[cfg(feature = "render-extra")]
            "imap_np" => Some(Format::ImapNp),
            #[cfg(feature = "render-extra")]
            "ismap" => Some(Format::Ismap),
            "json" => Some(Format::Json),
            "json0" => Some(Format::Json0),
            #[cfg(feature = "render-extra")]
            "pic" => Some(Format::Pic),
            "plain-ext" => Some(Format::PlainExt),
            #[cfg(feature = "render-extra")]
            "pov" => Some(Format::Pov),
            "ps" => Some(Format::Other("ps")),
            "ps2" => Some(Format::Other("ps2")),
            "svg_inline" => Some(Format::SvgInline),
            "svgz" if cfg!(feature = "svgz") => Some(Format::Svgz),
            "svgz" => None,
            #[cfg(feature = "render-extra")]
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
    pub subgraph_layouts: bool,
}
pub(crate) fn plugin_for(engine: Engine) -> Option<&'static dyn LayoutPlugin> {
    engine.plugin()
}
impl Job {
    pub fn layout(&self, g: &mut Graph) -> Result<(), LayoutFailure> {
        let mut ctx = LayoutCtx::default();
        self.layout_with_ctx(g, &mut ctx)
    }

    pub fn layout_with_ctx(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        let result = if self.subgraph_layouts {
            crate::layout::subgraph::layout_with_overrides(g, self.engine, ctx)
        } else {
            g.layout.charset = crate::common::shape::html::find_charset(g);
            if self.engine != Engine::Dot {
                g.layout.nop_level = match self.engine {
                    Engine::Nop1 => 1,
                    Engine::Nop2 => 2,
                    _ => 0,
                };
            }
            ctx.concentrate = crate::common::map_bool(
                g.attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
                    .unwrap_or_default(),
            );
            crate::layout::profile::layout_with_profile(g, self.engine, ctx)
        };
        *self.diagnostics.borrow_mut() = std::mem::take(&mut ctx.diagnostics);
        result
    }
    pub fn render(&self, g: &mut Graph, w: &mut dyn io::Write) -> io::Result<()> {
        let (known, kind, truecolor, no_white_bg) = match self.format {
            Format::Svg | Format::SvgInline | Format::Svgz => (
                Some(crate::rich::color::KnownColors::Svg),
                crate::rich::color::ColorKind::RgbaByte,
                true,
                false,
            ),
            Format::Fig => (
                Some(crate::rich::color::KnownColors::Fig),
                crate::rich::color::ColorKind::RgbaByte,
                false,
                false,
            ),
            Format::Pov => (
                Some(crate::rich::color::KnownColors::Pov),
                crate::rich::color::ColorKind::RgbaByte,
                true,
                true,
            ),
            Format::Tk => (None, crate::rich::color::ColorKind::String, false, true),
            Format::Pic => (
                None,
                crate::rich::color::ColorKind::HsvaDouble,
                false,
                false,
            ),
            _ => (None, crate::rich::color::ColorKind::RgbaByte, false, false),
        };
        let mut render_ctx = crate::rich::RenderContext::default();
        render_ctx.colors = crate::rich::color::DeviceColors { known, kind };
        render_ctx.truecolor = truecolor;
        render_ctx.no_white_bg = no_white_bg;
        render_ctx.pad = match self.format {
            Format::Svg
            | Format::SvgInline
            | Format::Svgz
            | Format::Cmap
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
        };
        render_ctx.dpi = match self.format {
            Format::Cmap
            | Format::Cmapx
            | Format::CmapxNp
            | Format::Imap
            | Format::ImapNp
            | Format::Ismap
            | Format::Tk => 96.0,
            Format::Fig => 1440.0,
            _ => crate::rich::DEFAULT_DPI,
        };
        render_ctx.layers = matches!(
            self.format,
            Format::Svg | Format::SvgInline | Format::Svgz | Format::Pov
        );
        render_ctx.langname = self.format.name().to_string();
        let result = self.render_configured(g, w, &render_ctx);
        if render_ctx.max_error() {
            self.diagnostics
                .borrow_mut()
                .record_count_only(crate::layout::DiagLevel::Err);
        }
        result
    }
    fn render_configured(
        &self,
        g: &mut Graph,
        w: &mut dyn io::Write,
        render_ctx: &crate::rich::RenderContext,
    ) -> io::Result<()> {
        crate::ir_path::note_format_read(self.format.name());
        if g.has_diagram_chunk() {
            crate::ir_path::note_format_ir_projection(self.format.name());
        }
        crate::rich::layers::Layers::announce(g);
        let mode = match self.format {
            Format::Canon => write::Mode::Canon,
            Format::Dot | Format::Gv => {
                let published =
                    crate::render::plain::publish_nop_geometry_with_pad(g, render_ctx.pad);
                published?;
                crate::render::plain::attach_attrs(g, self.y_invert);
                #[cfg(feature = "layout-fdp")]
                crate::layout::fdp::clustmap::undo_cluster_edges_emit(g);
                write::Mode::Dot
            }
            Format::Svg | Format::SvgInline | Format::Svgz => {
                let seen = crate::render::svg::render_svg_with_engine(
                    g,
                    w,
                    self.format == Format::SvgInline,
                    self.engine.name(),
                    &render_ctx,
                )?;
                if seen {
                    self.diagnostics
                        .borrow_mut()
                        .record_count_only(crate::layout::DiagLevel::Err);
                }
                return Ok(());
            }
            Format::Plain => {
                write_raw(w, &self.emit_walk(g, &render_ctx))?;
                return self.plain_quiet(g, w, false, render_ctx.pad);
            }
            Format::PlainExt => {
                write_raw(w, &self.emit_walk(g, &render_ctx))?;
                return self.plain_quiet(g, w, true, render_ctx.pad);
            }
            Format::Json0 => {
                crate::render::plain::publish_nop_geometry_with_pad(g, render_ctx.pad)?;
                crate::render::plain::attach_attrs(g, self.y_invert);
                crate::rich::announce_layer_support(g, render_ctx.layers, &render_ctx.langname);
                return crate::render::json::render_json(g, w, false);
            }
            Format::DotJson => {
                crate::rich::announce_layer_support(g, render_ctx.layers, &render_ctx.langname);
                return crate::render::json::render_json(g, w, false);
            }
            Format::Json => {
                crate::render::plain::publish_nop_geometry_with_pad(g, render_ctx.pad)?;
                crate::rich::layers::Layers::announce(g);
                let mut xdot_ctx = crate::rich::RenderContext::default();
                xdot_ctx.colors = render_ctx.colors;
                xdot_ctx.truecolor = render_ctx.truecolor;
                xdot_ctx.no_white_bg = render_ctx.no_white_bg;
                xdot_ctx.pad = render_ctx.pad;
                xdot_ctx.dpi = render_ctx.dpi;
                xdot_ctx.layers = render_ctx.layers;
                xdot_ctx.langname = "xdot".to_string();
                self.json_clone_pass(g, &xdot_ctx);
                if xdot_ctx.max_error() {
                    render_ctx.note_max_error(true);
                }
                self.attach_xdot(g, None, &render_ctx)?;
                return crate::render::json::render_json(g, w, true);
            }
            Format::XdotJson => {
                crate::rich::announce_layer_support(g, render_ctx.layers, &render_ctx.langname);
                return crate::render::json::render_json(g, w, true);
            }
            Format::Xdot | Format::Xdot12 | Format::Xdot14 => {
                crate::render::plain::publish_nop_geometry_with_pad(g, render_ctx.pad)?;
                let pinned = match self.format {
                    Format::Xdot12 => Some(12),
                    Format::Xdot14 => Some(14),
                    _ => None,
                };
                let raw = self.attach_xdot(g, pinned, &render_ctx)?;
                write_raw(w, &raw)?;
                return write::agwrite_mode(g, w, write::Mode::Dot);
            }
            #[cfg(feature = "render-extra")]
            Format::Cmap
            | Format::Cmapx
            | Format::CmapxNp
            | Format::Imap
            | Format::ImapNp
            | Format::Ismap => {
                crate::render::plain::publish_nop_geometry_with_pad(g, render_ctx.pad)?;
                let rich = if g.layout.nop_level == 0 {
                    crate::rich::from_graph_post_dot_ctx(
                        g,
                        crate::rich::ImageTarget::Dot,
                        &render_ctx,
                    )
                } else {
                    crate::rich::from_graph_post_nop_ctx(
                        g,
                        crate::rich::ImageTarget::Dot,
                        false,
                        &render_ctx,
                    )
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
            #[cfg(feature = "render-extra")]
            Format::Tk | Format::Fig | Format::Pic | Format::Pov => {
                crate::render::plain::publish_nop_geometry_with_pad(g, render_ctx.pad)?;
                let rich = if g.layout.nop_level == 0 {
                    crate::rich::from_graph_post_dot_ctx(
                        g,
                        crate::rich::ImageTarget::Dot,
                        &render_ctx,
                    )
                } else {
                    crate::rich::from_graph_post_nop_ctx(
                        g,
                        crate::rich::ImageTarget::Dot,
                        false,
                        &render_ctx,
                    )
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
            #[cfg(not(feature = "render-extra"))]
            Format::Cmap
            | Format::Cmapx
            | Format::CmapxNp
            | Format::Imap
            | Format::ImapNp
            | Format::Ismap
            | Format::Tk
            | Format::Fig
            | Format::Pic
            | Format::Pov => {
                return Err(io::Error::other(format!(
                    "output format \"{}\" is not implemented in this build",
                    self.format.name()
                )));
            }
            Format::Other(_) => {
                return Err(io::Error::other(format!(
                    "output format \"{}\" is not implemented in this build \
                     (implemented: canon, dot, gv, svg, svg_inline, plain, \
                     plain-ext, json, json0, dot_json, xdot, xdot_json, \
                     xdot1.2, xdot1.4, cmap, cmapx, cmapx_np, imap, imap_np, \
                     ismap)",
                    self.format.name()
                )));
            }
        };
        #[cfg(feature = "layout-fdp")]
        crate::layout::fdp::clustmap::undo_cluster_edges_emit(g);
        write_raw(w, &self.emit_walk(g, &render_ctx))?;
        write::agwrite_mode(g, w, mode)
    }
    fn plain_quiet(&self, g: &Graph, w: &mut dyn io::Write, ext: bool, pad: f64) -> io::Result<()> {
        crate::render::plain::render_plain_with_pad_mode(g, w, self.y_invert, ext, pad, true)
    }
    fn json_clone_pass(&self, g: &Graph, render_ctx: &crate::rich::RenderContext) {
        if g.layout.nop_level == 0 {
            let _ =
                crate::rich::from_graph_post_dot_ctx(g, crate::rich::ImageTarget::Dot, render_ctx);
        } else {
            let _ = crate::rich::from_graph_post_nop_ctx(
                g,
                crate::rich::ImageTarget::Dot,
                false,
                render_ctx,
            );
        }
    }
    fn attach_xdot(
        &self,
        g: &mut Graph,
        pinned: Option<u16>,
        render_ctx: &crate::rich::RenderContext,
    ) -> io::Result<Vec<String>> {
        let (version, version_s) = crate::render::xdot::version_for(g, pinned);
        let rich = if g.layout.nop_level == 0 {
            crate::rich::from_graph_post_dot_ctx(g, crate::rich::ImageTarget::Dot, render_ctx)
        } else {
            crate::rich::from_graph_post_nop_ctx(
                g,
                crate::rich::ImageTarget::Dot,
                false,
                render_ctx,
            )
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
    fn emit_walk(&self, g: &Graph, render_ctx: &crate::rich::RenderContext) -> Vec<String> {
        let rich = if g.layout.nop_level == 0 {
            crate::rich::from_graph_post_dot_ctx(g, crate::rich::ImageTarget::Dot, render_ctx)
        } else {
            crate::rich::from_graph_post_nop_ctx(
                g,
                crate::rich::ImageTarget::Dot,
                matches!(self.format, Format::Canon),
                render_ctx,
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
fn write_raw(w: &mut dyn io::Write, lines: &[String]) -> io::Result<()> {
    for line in lines {
        w.write_all(line.as_bytes())?;
    }
    Ok(())
}
#[cfg(feature = "layout-dot")]
struct DotEngine;
struct NopEngine(u8);
#[cfg(feature = "layout-neato")]
struct NeatoEngine;
#[cfg(feature = "layout-patchwork")]
struct PatchworkEngine;
#[cfg(feature = "layout-osage")]
struct OsageEngine;
#[cfg(feature = "layout-twopi")]
struct TwopiEngine;
#[cfg(feature = "layout-circo")]
struct CircoEngine;
#[cfg(feature = "layout-fdp")]
struct FdpEngine;
#[cfg(feature = "layout-sfdp")]
struct SfdpEngine;
#[cfg(feature = "layout-force")]
struct ForceAtlas2Engine;
#[cfg(feature = "layout-force")]
struct LinLogEngine;
#[cfg(feature = "layout-tree")]
struct TreeEngine;
#[cfg(feature = "layout-structured")]
struct GridEngine;
#[cfg(feature = "layout-structured")]
struct SequenceEngine;
#[cfg(feature = "layout-sequence2")]
struct Sequence2Engine;
#[cfg(feature = "layout-layered")]
struct LayeredEngine;
#[cfg(feature = "layout-elk-layered")]
struct ElkLayeredEngine;
#[cfg(feature = "layout-dagre")]
struct DagreEngine;
#[cfg(feature = "layout-elk-pack")]
struct ElkBoxEngine;
#[cfg(feature = "layout-elk-pack")]
struct ElkFixedEngine;
#[cfg(feature = "layout-elk-pack")]
struct ElkRandomEngine;
#[cfg(feature = "layout-elk-pack")]
struct ElkSporeOverlapEngine;
#[cfg(feature = "layout-elk-pack")]
struct ElkSporeCompactionEngine;
#[cfg(feature = "layout-elk-pack")]
struct ElkRectanglePackingEngine;
#[cfg(feature = "layout-elk-graph")]
struct ElkForceEngine;
#[cfg(feature = "layout-elk-graph")]
struct ElkStressEngine;
#[cfg(feature = "layout-elk-graph")]
struct ElkRadialEngine;
#[cfg(feature = "layout-elk-graph")]
struct ElkMrTreeEngine;
#[cfg(feature = "layout-dot")]
static DOT_PLUGIN: DotEngine = DotEngine;
static NOP1_PLUGIN: NopEngine = NopEngine(1);
static NOP2_PLUGIN: NopEngine = NopEngine(2);
#[cfg(feature = "layout-patchwork")]
static PATCHWORK_PLUGIN: PatchworkEngine = PatchworkEngine;
#[cfg(feature = "layout-osage")]
static OSAGE_PLUGIN: OsageEngine = OsageEngine;
#[cfg(feature = "layout-neato")]
static NEATO_PLUGIN: NeatoEngine = NeatoEngine;
#[cfg(feature = "layout-fdp")]
static FDP_PLUGIN: FdpEngine = FdpEngine;
#[cfg(feature = "layout-sfdp")]
static SFDP_PLUGIN: SfdpEngine = SfdpEngine;
#[cfg(feature = "layout-force")]
static FORCEATLAS2_PLUGIN: ForceAtlas2Engine = ForceAtlas2Engine;
#[cfg(feature = "layout-force")]
static LINLOG_PLUGIN: LinLogEngine = LinLogEngine;
#[cfg(feature = "layout-tree")]
static TREE_PLUGIN: TreeEngine = TreeEngine;
#[cfg(feature = "layout-structured")]
static GRID_PLUGIN: GridEngine = GridEngine;
#[cfg(feature = "layout-structured")]
static SEQUENCE_PLUGIN: SequenceEngine = SequenceEngine;
#[cfg(feature = "layout-sequence2")]
static SEQUENCE2_PLUGIN: Sequence2Engine = Sequence2Engine;
#[cfg(feature = "layout-layered")]
static LAYERED_PLUGIN: LayeredEngine = LayeredEngine;
#[cfg(feature = "layout-elk-layered")]
static ELK_LAYERED_PLUGIN: ElkLayeredEngine = ElkLayeredEngine;
#[cfg(feature = "layout-dagre")]
static DAGRE_PLUGIN: DagreEngine = DagreEngine;
#[cfg(feature = "layout-elk-pack")]
static ELK_BOX_PLUGIN: ElkBoxEngine = ElkBoxEngine;
#[cfg(feature = "layout-elk-pack")]
static ELK_FIXED_PLUGIN: ElkFixedEngine = ElkFixedEngine;
#[cfg(feature = "layout-elk-pack")]
static ELK_RANDOM_PLUGIN: ElkRandomEngine = ElkRandomEngine;
#[cfg(feature = "layout-elk-pack")]
static ELK_SPORE_OVERLAP_PLUGIN: ElkSporeOverlapEngine = ElkSporeOverlapEngine;
#[cfg(feature = "layout-elk-pack")]
static ELK_SPORE_COMPACTION_PLUGIN: ElkSporeCompactionEngine = ElkSporeCompactionEngine;
#[cfg(feature = "layout-elk-pack")]
static ELK_RECTANGLE_PACKING_PLUGIN: ElkRectanglePackingEngine = ElkRectanglePackingEngine;
#[cfg(feature = "layout-elk-graph")]
static ELK_FORCE_PLUGIN: ElkForceEngine = ElkForceEngine;
#[cfg(feature = "layout-elk-graph")]
static ELK_STRESS_PLUGIN: ElkStressEngine = ElkStressEngine;
#[cfg(feature = "layout-elk-graph")]
static ELK_RADIAL_PLUGIN: ElkRadialEngine = ElkRadialEngine;
#[cfg(feature = "layout-elk-graph")]
static ELK_MRTREE_PLUGIN: ElkMrTreeEngine = ElkMrTreeEngine;
#[cfg(feature = "layout-tala")]
struct TalaEngine;
#[cfg(feature = "layout-tala")]
static TALA_PLUGIN: TalaEngine = TalaEngine;
#[cfg(feature = "layout-d2-ports")]
struct D2PortsEngine;
#[cfg(feature = "layout-d2-ports")]
static D2_PORTS_PLUGIN: D2PortsEngine = D2PortsEngine;
#[cfg(feature = "layout-near")]
struct NearEngine;
#[cfg(feature = "layout-near")]
static NEAR_PLUGIN: NearEngine = NearEngine;
#[cfg(feature = "layout-stress-extra")]
struct PivotMdsEngine;
#[cfg(feature = "layout-stress-extra")]
static PIVOT_MDS_PLUGIN: PivotMdsEngine = PivotMdsEngine;
#[cfg(feature = "layout-stress-extra")]
struct MaxentStressEngine;
#[cfg(feature = "layout-stress-extra")]
static MAXENT_STRESS_PLUGIN: MaxentStressEngine = MaxentStressEngine;
#[cfg(feature = "layout-tree-extra")]
struct RadialTreeEngine;
#[cfg(feature = "layout-tree-extra")]
static RADIAL_TREE_PLUGIN: RadialTreeEngine = RadialTreeEngine;
#[cfg(feature = "layout-treemap-extra")]
struct StripTreemapEngine;
#[cfg(feature = "layout-treemap-extra")]
static STRIP_TREEMAP_PLUGIN: StripTreemapEngine = StripTreemapEngine;
#[cfg(feature = "layout-fm3")]
struct Fm3Engine;
#[cfg(feature = "layout-fm3")]
static FM3_PLUGIN: Fm3Engine = Fm3Engine;
#[cfg(feature = "layout-twopi")]
static TWOPI_PLUGIN: TwopiEngine = TwopiEngine;
#[cfg(feature = "layout-circo")]
static CIRCO_PLUGIN: CircoEngine = CircoEngine;
#[cfg(feature = "layout-dot")]
impl LayoutPlugin for DotEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::layout::dot::schedule::dot_layout_entry_via_schedule(g, ctx)
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::layout::dot::dotinit::dot_layout_entry(g, ctx)
        }
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-tala")]
impl LayoutPlugin for TalaEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::tala_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-d2-ports")]
impl LayoutPlugin for D2PortsEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::d2_ports_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-near")]
impl LayoutPlugin for NearEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::near_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-stress-extra")]
impl LayoutPlugin for PivotMdsEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::pivot_mds_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-stress-extra")]
impl LayoutPlugin for MaxentStressEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::maxent_stress_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-tree-extra")]
impl LayoutPlugin for RadialTreeEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::radial_tree_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-treemap-extra")]
impl LayoutPlugin for StripTreemapEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::strip_treemap_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-fm3")]
impl LayoutPlugin for Fm3Engine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::fm3_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
impl LayoutPlugin for NopEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        g.layout.nop_level = self.0;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let name = if self.0 >= 2 { "nop2" } else { "nop1" };
            crate::layout::nop_schedule::nop_layout_via_schedule(g, ctx, name)
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::layout::nop::nop(g, &mut ctx.diagnostics)
        }
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-neato")]
impl LayoutPlugin for NeatoEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::neato_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-patchwork")]
impl LayoutPlugin for PatchworkEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::patchwork::patchwork_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-osage")]
impl LayoutPlugin for OsageEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::osage::osage_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-force")]
impl LayoutPlugin for ForceAtlas2Engine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::forceatlas2_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-force")]
impl LayoutPlugin for LinLogEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::linlog_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-tree")]
impl LayoutPlugin for TreeEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::tree_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-structured")]
impl LayoutPlugin for GridEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::grid_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-structured")]
impl LayoutPlugin for SequenceEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::sequence_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-sequence2")]
impl LayoutPlugin for Sequence2Engine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::sequence2_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-layered")]
impl LayoutPlugin for LayeredEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::layered_engine(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-layered")]
impl LayoutPlugin for ElkLayeredEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_layered_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-dagre")]
impl LayoutPlugin for DagreEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::dagre_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-pack")]
impl LayoutPlugin for ElkBoxEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_box_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-pack")]
impl LayoutPlugin for ElkFixedEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_fixed_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-pack")]
impl LayoutPlugin for ElkRandomEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_random_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-pack")]
impl LayoutPlugin for ElkSporeOverlapEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_spore_overlap_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-pack")]
impl LayoutPlugin for ElkSporeCompactionEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_spore_compaction_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-pack")]
impl LayoutPlugin for ElkRectanglePackingEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_rectangle_packing_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-graph")]
impl LayoutPlugin for ElkForceEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_force_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-graph")]
impl LayoutPlugin for ElkStressEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_stress_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-graph")]
impl LayoutPlugin for ElkRadialEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_radial_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-elk-graph")]
impl LayoutPlugin for ElkMrTreeEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::elk_mrtree_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-fdp")]
impl LayoutPlugin for FdpEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::fdp::fdp_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-twopi")]
impl LayoutPlugin for TwopiEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::twopi::twopi_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-circo")]
impl LayoutPlugin for CircoEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::circo::circo_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
#[cfg(feature = "layout-sfdp")]
impl LayoutPlugin for SfdpEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::sfdp::sfdp_layout(g, ctx)
    }
    fn cleanup(&self, _g: &mut Graph) {}
}
pub fn layout_with_options(
    g: &mut Graph,
    engine: Engine,
    subgraph_layouts: bool,
) -> Result<(), LayoutFailure> {
    if subgraph_layouts {
        let mut ctx = LayoutCtx::default();
        return crate::layout::subgraph::layout_with_overrides(g, engine, &mut ctx);
    }
    layout(g, engine)
}
pub fn layout(g: &mut Graph, engine: Engine) -> Result<(), LayoutFailure> {
    let mut ctx = LayoutCtx::default();
    layout_with_ctx(g, engine, &mut ctx)
}

/// T-097: run a normal layout while collecting the force engines' sampled
/// per-iteration coordinate trace.  The trace lives outside the graph and the
/// normal output; engines that do not sample leave it empty.  Opt-in only.
pub fn layout_with_force_trace(
    g: &mut Graph,
    engine: Engine,
) -> Result<crate::layout::CoordinateTrace, LayoutFailure> {
    let mut ctx = LayoutCtx::default();
    ctx.force_trace = Some(crate::layout::CoordinateTrace::default());
    layout_with_ctx(g, engine, &mut ctx)?;
    Ok(ctx.force_trace.unwrap_or_default())
}

pub fn layout_with_ctx(
    g: &mut Graph,
    engine: Engine,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    g.layout.charset = crate::common::shape::html::find_charset(g);
    if engine != Engine::Dot {
        g.layout.nop_level = match engine {
            Engine::Nop1 => 1,
            Engine::Nop2 => 2,
            _ => 0,
        };
    }
    ctx.concentrate = crate::common::map_bool(
        g.attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
    crate::layout::profile::layout_with_profile(g, engine, ctx)
}
