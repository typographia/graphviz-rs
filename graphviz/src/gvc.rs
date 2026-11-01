//! The gvc dispatch: layout engines, output devices, and the one layout M0
//! ports — the neato family's *nop* path.
//!
//! Sources and what they pin:
//!
//! * **Engine selection** — `lib/common/input.c` validates `-K` at its own
//!   argument position (`gvlayout_select`, `lib/gvc/gvlayout.c:31-46`), with
//!   `There is no layout engine support for "…"` and the installed plugin
//!   list (probed verbatim: `circo dot fdp neato nop nop1 nop2 osage
//!   patchwork sfdp twopi`). Without `-K` the engine is the command name, so
//!   the `dot` binary defaults to `dot`. At layout time the **`layout` graph
//!   attribute** overrides the selection (`gvLayoutJobs`,
//!   `lib/gvc/gvlayout.c:66-74`, `agget(g, "layout")`), and an unknown value
//!   there fails with `Layout type: "…" not recognized. Use one of: …` plus
//!   emit.c:4211's `Layout was not done.  Missing layout plugins? ` — the
//!   NO_SUPPORT path returns before `graph_init`, so nothing renders at all.
//! * **The `-n` flag does not select an engine.** It sets the global `Nop`
//!   level (`lib/common/args.c:49-59`), which only the neato-family layout
//!   functions read; the dot engine ignores it. Probed: `dot -n -Tcanon` on a
//!   pos-less graph exits 0 (the dot layout runs), `dot -Knop -Tcanon` on the
//!   same graph exits 1. The `nop`/`nop1`/`nop2` *engines* set `Nop` for
//!   their own run and restore it (`gvlayout_neato_layout.c:48-58`), which is
//!   why `-Knop1 -n2` still behaves as nop1.
//! * **The nop layout** — `plugin/neato_layout/gvlayout_neato_layout.c`
//!   maps `nop` and `nop1` to `Nop = 1` and `nop2` to `Nop = 2`, all three
//!   into `neato_layout` (`lib/neatogen/neatoinit.c:1349-1361`): set
//!   `PSinputscale = 72`, then `neato_init_graph` (`dim`/`dimen` → `Ndim`),
//!   `addZ`, and `init_nop`. Every node needs a `pos` (`init_nop`,
//!   neatoinit.c:526-534) except nodes whose *name* starts with `cluster`;
//!   the failure appends `as required by the -n flag` through `agerr(AGPREV)`
//!   and returns normally, so — unlike an engine-selection failure — the
//!   graph **still renders** (probed: canon bytes on stdout with exit 1).
//! * **What the nop layout does to the model**: `addZ` (neatoinit.c:1304-1316)
//!   rewrites every node's declared `z` attribute once `dim` >= 3, and
//!   `init_nop` declares an empty `bb` graph attribute (invisible to the
//!   canonical writer, which skips empty unprinted defaults). Everything else
//!   — cluster bounding boxes, label positions, nop2's edge-spline reuse
//!   (`nop_init_edges`, the P10 edge `pos` consumer) — feeds the *rendering*
//!   geometry and lands with Tasks 14/15.
//!
//! M0 boundary: the remaining engines (`neato`, `fdp`, `sfdp`, `twopi`,
//! `circo`, `osage`, `patchwork`) run real layouts upstream — `-Kneato
//! -Tcanon` on a pos-less graph *succeeds* there — and [`layout`] reports
//! them as [`LayoutFailure::Unimplemented`] instead of faking that output.
//! Since M1's T2 the dot engine runs its real phase-1 sequencer
//! ([`crate::layout::dot`]) — including the ranking-phase structure
//! mutation that M0 modeled writer-side in `cgraph::write` and T2 deleted
//! (design §3.3).
//!
//! Since M1's T1 the engines sit behind the [`LayoutEngine`] trait
//! (`crate::layout`, RULEBOOK §6 / Ruling P25): `Engine::plugin` is the name
//! → impl map, `Job::layout` dispatches through it, and the plugin objects
//! (`DotEngine`, `NopEngine`, `UnportedEngine`) are this module's half of the
//! table. The failure type moved to `crate::layout` with the contract and is
//! re-exported here, so the historical `gvc::LayoutFailure` paths keep
//! resolving. Since T1.5 the nop body itself lives in
//! [`crate::layout::nop`] (RULEBOOK §6 ledger item 5) and the float-parse
//! family in [`crate::common::strconv`] — this module keeps selection and
//! failure text only (design §5).

use std::cell::RefCell;
use std::io;

use crate::cgraph::model::Graph;
use crate::cgraph::write;
use crate::layout::{Diagnostics, LayoutCtx, LayoutEngine};

pub use crate::layout::LayoutFailure;

/// The layout engines `gvlayout_select` resolves. `nop` and `nop1` are the
/// same engine (`gvlayout_neato_layout.c` installs `LAYOUT_NOP1` under both
/// spellings); matching is case sensitive (`-KNOP1` is rejected, probed).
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
    /// The spellings the reference build accepts, probed one by one.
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

    /// The canonical spelling, as `gvplugin_list` prints it.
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

    /// The layout plugin object this spelling resolves to — the P25 "name to
    /// impl" map, the port's `gvlayout_select` table (gvlayout.c:31-46).
    /// Selection only: the [`LayoutEngine`] trait never sees CLI names, and
    /// the `layout=` attribute's re-selection (`gvLayoutJobs`'s
    /// `agget(g, "layout")`, gvlayout.c:66-74) stays in cli, T12-frozen.
    fn plugin(self) -> &'static dyn LayoutEngine {
        match self {
            Engine::Dot => &DOT_PLUGIN,
            Engine::Nop1 => &NOP1_PLUGIN,
            Engine::Nop2 => &NOP2_PLUGIN,
            Engine::Neato => &NEATO_PLUGIN,
            Engine::Fdp => &FDP_PLUGIN,
            Engine::Sfdp => &SFDP_PLUGIN,
            Engine::Twopi => &TWOPI_PLUGIN,
            Engine::Circo => &CIRCO_PLUGIN,
            Engine::Osage => &OSAGE_PLUGIN,
            Engine::Patchwork => &PATCHWORK_PLUGIN,
        }
    }
}

impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl Engine {
    /// Whether this engine's plugin is a ported layout (vs the
    /// [`UnportedEngine`] refusal).  The engine-group corpus gate sweeps
    /// only landed engines' legs — a leg whose wave has not landed would
    /// compare the stub refusal against the reference's layout, which is
    /// not a gate (the group's golden dir appears when the wave lands).
    pub fn landed(self) -> bool {
        !matches!(self, Engine::Fdp | Engine::Sfdp)
    }
}

/// The installed layout list `gvplugin_list(gvc, API_layout, …)` prints, in
/// its exact order, leading space included — the tail of both
/// `There is no layout engine support for "…"` (input.c:346-352) and
/// `Layout type: "…" not recognized` (gvlayout.c:79-82).
pub const LAYOUT_PLUGIN_LIST: &str =
    " circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi";

/// The output devices M0 distinguishes. `canon`, `dot` and `gv` render through
/// the canonical writer; `svg` and `plain` dispatch to their renderer modules
/// (stubs until Tasks 14/15); the rest of the reference build's device list is
/// accepted at argument time (the CLI validates against it) and reports the
/// same boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Canon,
    Dot,
    Gv,
    Svg,
    /// svg_inline: the svg engine without the standalone header
    /// (emit_standalone_headers, gvrender_core_svg.c:61-63) - the XML
    /// declaration, the stylesheet PI, the DOCTYPE and the two namespace
    /// attributes are dropped, everything else is the svg page.
    SvgInline,
    Plain,
    /// `plain-ext`: `write_plain(job, g, job, true)` (output.c:129) - the
    /// same page with the edge endpoints' `tailport`/`headport` appended
    /// (output.c:176-181).
    PlainExt,
    /// `json0`: the cgraph object model with `attach_attrs`' layout
    /// attributes (gvrender_core_json.c:63, :774).
    Json0,
    /// `dot_json`: the same model without layout (`LAYOUT_NOT_REQUIRED`,
    /// gvrender_core_json.c:778).
    DotJson,
    /// `json`: the object model with the six XDot attributes structured
    /// into operation arrays (gvrender_core_json.c:44-52, :702-703).
    Json,
    /// `xdot_json`: the same structuring, but `LAYOUT_NOT_REQUIRED` and with
    /// no xdot generation — only pre-existing `_draw_` attributes parse.
    XdotJson,
    /// `xdot`: the dot core's draw-event engine at XDOTVERSION (1.7).
    Xdot,
    /// `xdot1.2`/`xdot1.4`: the same engine pinned to an older protocol
    /// (gvrender_core_dot.c:341-347).
    Xdot12,
    Xdot14,
    /// The map devices (plugin/core/gvrender_core_map.c): they print the
    /// clickable regions of the objects that carry a URL/tooltip, in emit
    /// order.  `cmap`/`cmapx` wrap them in HTML, `imap`/`ismap` print
    /// server-side map lines, and the `_np` devices drop polygon support.
    Cmap,
    Cmapx,
    CmapxNp,
    Imap,
    ImapNp,
    Ismap,
    /// tk: the Tk canvas command stream (gvrender_core_tk.c).
    Tk,
    /// fig: the xfig 3.2 stream (gvrender_core_fig.c).
    Fig,
    /// pic: the troff pic stream (gvrender_core_pic.c).
    Pic,
    /// pov: the POV-Ray scene (gvrender_core_pov.c).
    Pov,
    /// svgz: the svg core's page inside a gzip container.  It is a *device*,
    /// not a renderer — `svgz:svg` names the svg render plugin as its
    /// dependency (gvrender_core_svg.c:823-840) — so the page is byte-for-byte
    /// the `-Tsvg` page and only the stream around it differs.
    Svgz,
    /// A recognized device whose renderer is not ported yet, carrying its
    /// spelling for the boundary diagnostic (`-Tps` names "ps").
    Other(&'static str),
}

/// The reference build's installed *device* plugins, in plugin-config order
/// (gvplugin.c:275-355): the plugin's `typestr` and the package that
/// provides it.  `gvplugin_list` walks this table; `gvplugin_load` walks it
/// and then loads the entry's dependency through the *render* api, which is
/// why the six vt names are listed but never load — their `cairo` dependency
/// names no installed renderer.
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

/// The render-plugin *types* the same build installs (the first component of
/// each render typestr).  A device entry whose dependency is outside this set
/// cannot load: gvplugin_load(API_device) loads the dependency through
/// API_render, and the dependency names a renderer type.
const RENDER_TYPES: &[&str] = &[
    "dot", "map", "json", "ps", "fig", "pic", "pov", "svg", "tk", "xdot",
];

/// `gvplugin_load(gvc, API_device, name, NULL)` (gvplugin.c:262-355) reduced
/// to its verdict.  `name` splits at the first and second `':'` into type,
/// dependency and package; an entry matches when the type is equal, the
/// dependency is equal whenever both sides name one, and the package matches
/// when the caller names one.  The match must then load: its dependency has
/// to be an installed renderer type.
/// `#ifdef HAVE_LIBZ` around the `svgz:svg` device entry
/// (gvrender_core_svg.c:838-840): a build without zlib never registers it, so
/// neither `gvplugin_list` nor the `not recognized` hint can name it.  The
/// feature is on by default because the reference links zlib;
/// `--no-default-features` reproduces a `--without-libz` build.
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

/// `gvplugin_list(gvc, API_device, str)` (gvplugin.c:358-417): the `':'` arm
/// lists the matching entries as `typestr:package` (a case-insensitive type
/// compare, and no match falls through), the plain arm lists one instance of
/// every type.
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
    /// The device names, mapped exactly like `gvrender_select` picks a core:
    /// `dot` and `gv` share the dot core (`gvrender_core_dot.c:470-472`),
    /// `canon` marks layout not required, everything else has its own core.
    /// A fully qualified name (`svg:svg:core`) selects by its type.
    pub fn parse(name: &str) -> Option<Format> {
        let name = name.split(':').next().unwrap_or(name);
        match name {
            "canon" => Some(Format::Canon),
            "dot" => Some(Format::Dot),
            "gv" => Some(Format::Gv),
            "svg" => Some(Format::Svg),
            "plain" => Some(Format::Plain),
            // the rest of the reference build's device list (probed via
            // `Format: "x" not recognized`), rendered by no M0 core yet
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
            // `#ifdef HAVE_LIBZ`: without the feature the device is never
            // registered, so the name is not recognized at all.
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

    /// The spelling this format was parsed from (`Engine::name`'s twin).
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

/// One render job — the `-K`/`-T` pair as C's `GVJ_t` carries it (minus the
/// device state M0 does not model): which engine lays out and which format
/// renders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub engine: Engine,
    pub format: Format,
    /// The diagnostics sink a layout call fills — interface evolution
    /// (RULEBOOK §6): the records an engine writes into the per-call
    /// [`LayoutCtx`] survive the call here instead of dying with it; T8's
    /// DEV-009 consumption reads them here. Empty until a layout runs.
    /// Behind a [`RefCell`] because [`Job::layout`] takes `&self` — C's
    /// two-method vtable shape (P25) freezes the signatures, so interior
    /// mutability carries the data out. (`Copy` went with it.)
    pub diagnostics: RefCell<Diagnostics>,
    /// `-y` (the C `Y_invert` global, input.c:415-416; a P15 documented
    /// field): the writers flip every y through `yDir(y, GD_bb.UR.y +
    /// GD_bb.LL.y)` (output.c:31-37) — `-Tplain`'s coordinates and `-Tdot`'s
    /// attached geometry.  `-Tsvg` is byte-invariant (its GVRENDER_Y_GOES_DOWN
    /// flag already selects the `−clip.UR.y` translate arm, emit.c:1570-1581,
    /// and its devscale is unreachable under DOES_TRANSFORM) and `-Tcanon`
    /// prints no coordinates.
    pub y_invert: bool,
}

impl Job {
    /// `gvLayoutJobs` (gvlayout.c:53-92), reduced to the port's shape:
    /// resolve this job's engine to its plugin object (the `layout=`
    /// attribute's re-selection at gvlayout.c:66-74 is cli's, T12-frozen)
    /// and call its `layout` through the [`LayoutEngine`] trait — the single
    /// pluggable seam (P25). C then stores `gvle->cleanup` for
    /// `gvFreeLayout`/gvevent (gvlayout.c:88, 113-115, gvevent.c:470); Rust
    /// ownership makes that cleanup a no-op, so the dispatch does not call
    /// it. The [`LayoutCtx`] is per call, like C's per-graph `graph_init`
    /// globals; its diagnostics sink survives the call on
    /// [`Job::diagnostics`] and gets its exit-code/stderr wiring with T8's
    /// diagnostics completion. The dot engine runs its real phase-1
    /// sequencer since T2 (`DotEngine` below); every other unported engine
    /// reports [`LayoutFailure::Unimplemented`] through its plugin.
    pub fn layout(&self, g: &mut Graph) -> Result<(), LayoutFailure> {
        // W1 AUDIT (design §2 UNVERIFIED bullet, closed 2026-10-03): nothing
        // in `Job::layout` reads `rankdir`.  The port's `graph_init` slice is
        // the charset classification below — engine-blind, no
        // LAYOUT_USES_RANKDIR analogue (gvlayout.c:81 passes
        // `!(features->flags & LAYOUT_USES_RANKDIR)` and only dot's feature
        // struct sets that bit, gvlayout_dot_layout.c:26-28; rankdir stays a
        // `DotState::GraphInfo` read inside the dot engine, which is exactly
        // C's shape: `graph_init` itself never looks at it).
        //
        // `gvLayoutJobs`'s `graph_init(g, …)` call (gvlayout.c:81) runs for
        // every engine before the plugin call; its charset slice is
        // `GD_charset(g) = findCharset(g)` (input.c:624, :552-573) — the
        // graph's classification, warned about here once per graph and only
        // here, before any label exists.  Every downstream read consumes
        // `g.layout.charset` (`shape::html::charset_to_str` and friends).
        g.layout.charset = crate::common::shape::html::find_charset(g);
        // M0-identity: the pre-trait `Job::layout` routed every non-dot
        // engine through [`layout`], whose first statement pre-set
        // `nop_level` (`Nop1` => 1, `Nop2` => 2, anything else => 0) before
        // any dispatch — including before the unported engines' `Err`. The
        // dot arm returned before that write, so dot stays write-free here;
        // `NopEngine`'s own identical set below stays redundant-but-same.
        if self.engine != Engine::Dot {
            g.layout.nop_level = match self.engine {
                Engine::Nop1 => 1,
                Engine::Nop2 => 2,
                _ => 0,
            };
        }
        let mut ctx = LayoutCtx::default();
        // Concentrate = mapbool(agget(g, "concentrate")) (input.c:700-701):
        // graph_init sets the process global for EVERY engine, so the parse
        // belongs here, not in one plugin
        ctx.concentrate = crate::common::map_bool(
            g.attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate").unwrap_or_default(),
        );
        let result = self.engine.plugin().layout(g, &mut ctx);
        // interface evolution (RULEBOOK section 6): the diagnostics sink
        // survives the layout call on Job; T8's DEV-009 consumption reads it
        // here.
        *self.diagnostics.borrow_mut() = std::mem::take(&mut ctx.diagnostics);
        result
    }

    /// `gvRenderJobs`: renders the (already laid-out) graph into `w`. The
    /// canonical-writer formats share the canon source; every other device
    /// reports the M0 boundary through its (stub) renderer until Tasks 14/15
    /// fill it in.  Since T2 the dot-engine structure mutation is
    /// engine-side (`layout::dot::rank` since T3) — the model is already
    /// mutated when the writer runs, so there is no writer-side prefix.
    ///
    /// Note for the CLI: for a stub format the caller still opens the `-o`
    /// file and consumes the first-graph output slot (gvdevice.c:318-330
    /// semantics are kept), but nothing is written — so the file exists
    /// **empty** where C's render would have filled it. Documented deviation.
    pub fn render(&self, g: &mut Graph, w: &mut dyn io::Write) -> io::Result<()> {
        // the device's `knowncolors` table (gvrender_resolve_color,
        // gvrender.c:188-210): only the SVG device has one, and it changes
        // which names reach colorxlate (see `color::resolve`)
        // the device's color half: its `knowncolors` table and the
        // `color_type` its resolve_color hook sees (gvrender.c:188-210)
        // (knowncolors, color_type, GVDEVICE_DOES_TRUECOLOR,
        //  GVRENDER_NO_WHITE_BG) — the last two are the device/render flag
        // words emit_background reads (emit.c:1489-1499)
        let (known, kind, truecolor, no_white_bg) = match self.format {
            // svgz runs the svg core's engine and render features, so it
            // resolves colours through the same table
            Format::Svg | Format::SvgInline | Format::Svgz => (
                Some(crate::rich::color::KNOWN_COLORS),
                crate::rich::color::ColorKind::RgbaByte,
                true,
                false,
            ),
            Format::Fig => (
                Some(crate::rich::color::FIG_KNOWN_COLORS),
                crate::rich::color::ColorKind::RgbaByte,
                false,
                false,
            ),
            Format::Pov => (
                Some(crate::rich::color::POV_KNOWN_COLORS),
                crate::rich::color::ColorKind::RgbaByte,
                true,
                true,
            ),
            // tk keeps every name as text; pic converts to HSVA and prints
            // no colour at all
            Format::Tk => (
                None,
                crate::rich::color::ColorKind::String,
                false,
                true,
            ),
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
        // the renderer's own `default_pad` (gvrender_core_svg.c:817 declares
        // 4 points; the dot/xdot/json family declares none, gvrender_core_dot.c:781)
        // Only the cores whose `gvrender_features_t` declares a pad get one:
        // svg 4 (gvrender_core_svg.c:810), map 4 (:241), tk 4 (:351),
        // fig 4 (:489), pic 4 (:474), pov 4 (:744).  The dot core declares
        // 0 (gvrender_core_dot.c:734) and plain/canon share it, as does json
        // (:744) - so those formats pad nothing unless the graph says `pad`.
        crate::rich::set_device_pad(match self.format {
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
        });
        // the device's `default_dpi` (init_job_dpi, emit.c:3346-3347): 96 for
        // the map devices, 72 for the rest
        crate::rich::set_device_dpi(match self.format {
            Format::Cmap
            | Format::Cmapx
            | Format::CmapxNp
            | Format::Imap
            | Format::ImapNp
            | Format::Ismap
            | Format::Tk => 96.0,
            // fig's odd default (gvrender_core_fig.c:404-406); pic and pov
            // keep the 72 that every non-map core gets
            Format::Fig => 1440.0,
            _ => crate::rich::DEFAULT_DPI,
        });
        // gvRenderJobs' init_layering (emit.c:4218): the `layers` token list
        // and `layerselect` resolution, whose warnings precede the pagedir
        // one.  The pipeline re-reads the same attributes without warning.
        crate::rich::layers::Layers::announce(g);
        // GVDEVICE_DOES_LAYERS: only the svg family and pov declare it
        // (gvrender_core_svg.c:817,824; gvrender_core_pov.c:735).  The rest
        // warn and print one page (firstlayer, emit.c:1138-1165).
        crate::rich::set_device_layers(matches!(
            self.format,
            Format::Svg | Format::SvgInline | Format::Svgz | Format::Pov
        ));
        // job->output_langname — the name firstlayer's warning prints
        crate::rich::set_output_langname(self.format.name());
        let mode = match self.format {
            Format::Canon => write::Mode::Canon,
            // FORMAT_DOT's `dot_begin_graph` hook (gvrender_core_dot.c:404):
            // the placed geometry attaches as attributes before the write
            Format::Dot | Format::Gv => {
                // the nop family's geometry is render-side (P24,
                // `plain::build`'s nop branch); publish it into the Layout
                // rows `attach_attrs` reads (C's attach reads ND_coord /
                // ED_spl / GD_bb, which every engine has by then)
                // the plain build is the nop family's router here, so its
                // arrow-name notice is C's routing-time one (splines.c:79)
                // and prints; the emit walk below stays quiet (DEV-028)
                let published = crate::render::plain::publish_nop_geometry(g);
                published?;
                crate::render::plain::attach_attrs(g, self.y_invert);
                // attach_attrs_and_arrows' tail (output.c:403-405)
                crate::layout::fdp::clustmap::undo_cluster_edges_emit(g);
                write::Mode::Dot
            }
            Format::Svg | Format::SvgInline | Format::Svgz => {
                // the render side's recorded-error bit (the html fatal arm's
                // CONTINUE class) joins the layout records here so the CLI's
                // single drain sees one channel (DEV-009)
                let seen =
                    crate::render::svg::render_svg(g, w, self.format == Format::SvgInline)?;
                if seen {
                    self.diagnostics
                        .borrow_mut()
                        .record_count_only(crate::layout::DiagLevel::Err);
                }
                return Ok(());
            }
            Format::Plain => {
                // FORMAT_PLAIN's begin_graph hook is empty (gvrender_core_dot.c:412-414)
                write_raw(w, &self.emit_walk(g))?;
                return self.plain_quiet(g, w, false);
            }
            Format::PlainExt => {
                write_raw(w, &self.emit_walk(g))?;
                return self.plain_quiet(g, w, true);
            }
            Format::Json0 => {
                // json0's begin hook is `attach_attrs(job->gvc->g)`
                // (gvrender_core_json.c:63): the same publish+attach the dot
                // core runs, minus attach_attrs_and_arrows' tail
                crate::render::plain::publish_nop_geometry(g)?;
                crate::render::plain::attach_attrs(g, self.y_invert);
                // the device walks its layers even though the dump is the
                // model, so firstlayer's warning still prints
                crate::rich::announce_layer_support(g);
                return crate::render::json::render_json(g, w, false);
            }
            Format::DotJson => {
                // LAYOUT_NOT_REQUIRED (gvrender_core_json.c:778): no attach
                crate::rich::announce_layer_support(g);
                return crate::render::json::render_json(g, w, false);
            }
            Format::Json => {
                // json_begin_graph re-renders through the xdot device
                // (gvrender_core_json.c:44-52): layout, attach, then the
                // draw buffers as attributes.  The re-render runs on a
                // CLONED gvc before the json job's own emit pass, so every
                // draw-time warning that `emit_once` does not cache fires
                // twice; the clone's error counter is its own, so only the
                // warnings double.
                crate::render::plain::publish_nop_geometry(g)?;
                // json_begin_graph's re-render is an xdot job, so its
                // firstlayer warning names "xdot"; the json job's own emit
                // pass then names "json" (gvrender_core_json.c:44-52)
                // the clone is its own GVC, so init_layering runs a second
                // time before either job renders (emit.c:4218)
                crate::rich::layers::Layers::announce(g);
                crate::rich::set_output_langname("xdot");
                self.json_clone_pass(g);
                crate::rich::set_output_langname("json");
                self.attach_xdot(g, None)?;
                return crate::render::json::render_json(g, w, true);
            }
            Format::XdotJson => {
                // no layout, no generation: only the input's own _draw_
                // attributes reach the operation arrays
                crate::rich::announce_layer_support(g);
                return crate::render::json::render_json(g, w, true);
            }
            Format::Xdot | Format::Xdot12 | Format::Xdot14 => {
                // dot_begin_graph's xdot arm (gvrender_core_dot.c:415-425):
                // attach_attrs_and_arrows, then the draw buffers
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
            Format::Cmap
            | Format::Cmapx
            | Format::CmapxNp
            | Format::Imap
            | Format::ImapNp
            | Format::Ismap => {
                // the map engines draw nothing: the emit walk still runs
                // (its warnings and its geometry are the whole product), and
                // every anchor's region prints in emit order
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
            Format::Tk | Format::Fig | Format::Pic | Format::Pov => {
                // the text devices draw from the same display list the
                // svg core does: the walk runs for its diagnostics and its
                // primitives, then the device's own writer serialises them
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
                // pic reports an unknown PostScript font as an agerrorf: the
                // bytes still print, the exit code folds to 1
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
        // FORMAT_CANON's begin_graph hook (gvrender_core_dot.c:407-409)
        crate::layout::fdp::clustmap::undo_cluster_edges_emit(g);
        write_raw(w, &self.emit_walk(g))?;
        write::agwrite_mode(g, w, mode)
    }

    /// The generic emit walk's diagnostics, for the writers that do not
    /// build the display list themselves.
    ///
    /// gvRenderJobs always goes through emit_graph/emit_page (emit.c:3717,
    /// :3620): the device's own callbacks only decide what *bytes* come
    /// out, while the walk itself -- setColorScheme, the per-node/edge
    /// gvrender_set_pencolor/set_fillcolor resolution, parseSegs, the
    /// cluster continuation -- is shared by every device.  So
    /// -Tdot/-Tgv/-Tcanon/-Tplain print the same draw-time diagnostics as
    /// -Tsvg, and a parseSegs failure sets the same exit code.  The port's
    /// walk is the display-list build (the SVG device's only source); here
    /// the list is dropped after the build, which leaves exactly the
    /// stderr/exit-code channel.
    /// [`crate::render::plain::render_plain`] with the arrow-name warning
    /// suppressed: its model build replays `emit_edge`'s grammar, which the
    /// emit walk already reported.
    fn plain_quiet(&self, g: &Graph, w: &mut dyn io::Write, ext: bool) -> io::Result<()> {
        let prev = crate::common::spline::suppress_arrow_warnings(true);
        let out = crate::render::plain::render_plain(g, w, self.y_invert, ext);
        crate::common::spline::suppress_arrow_warnings(prev);
        out
    }

    /// The xdot device's emit walk (`-Txdot`, and `-Tjson`'s inner
    /// `gvRender(gvc, g, "xdot", NULL)`, gvrender_core_json.c:44-52): build
    /// the display list, render its draw buffers into the model's
    /// `_draw_`-family attributes, and hand back the walk's raw
    /// `fprintf` lines.
    /// C: the `gvRender(gvc, g, "xdot", NULL)` `json_begin_graph` runs on a
    /// cloned GVC (gvrender_core_json.c:45-50).  Its draw events are
    /// discarded with the clone, but the warnings its gen codes raise are
    /// not — and the clone's error counter never reaches the job, so only
    /// `warn_stderr` output is repeated here.
    fn json_clone_pass(&self, g: &Graph) {
        if g.layout.nop_level == 0 {
            let _ = crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Dot);
        } else {
            let _ = crate::rich::from_graph_post_nop(g, crate::rich::ImageTarget::Dot, false);
        }
    }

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
        // The attach runs AFTER the walk here, unlike C's begin_graph hook:
        // C's `attach_attrs_and_arrows` writes the `width`/`height`
        // *attributes* (output.c:300-305) while `poly_gencode` scales by the
        // separate `ND_width`/`ND_height` fields (shapes.c:2950-2951), so the
        // write never feeds back into the shape.  The port reads those two
        // from the attributes, so the walk has to see them as parsed.
        crate::render::plain::attach_attrs(g, self.y_invert);
        crate::render::xdot::attach(g, &paths, &draws, &version_s);
        Ok(rich.raw_lines())
    }

    /// The `fprintf(job->output_file, …)` lines the walk produces (today
    /// `epsf_gencode`'s PostScript translate, shapes.c:4018-4021).  C writes
    /// them during the walk, which for these devices precedes the body
    /// because the graph text is written at `end_job`; the caller drains
    /// them into the writer first.
    fn emit_walk(&self, g: &Graph) -> Vec<String> {
        let rich = if g.layout.nop_level == 0 {
            crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Dot)
        } else {
            // -Tcanon is the one non-SVG device with no model build of its
            // own, so its emit walk is the only place the adjustment can
            // raise C's warnings; the others report from their own build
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

/// The emit walk's `fprintf(job->output_file, …)` lines, drained in order
/// before the writer's own body (C's `end_job` timing).
fn write_raw(w: &mut dyn io::Write, lines: &[String]) -> io::Result<()> {
    for line in lines {
        w.write_all(line.as_bytes())?;
    }
    Ok(())
}

// ------------------------------------------------------------ engine plugins

/// The dot plugin object.  Since T3 its `layout` runs the real rank phase:
/// `dot_init_subg` → `dot_init_node_edge` (shape init, the `chkPort`
/// warnings, the [`NodeGeom`] projection) → `dot_rank`
/// (`crate::layout::dot::rank` — the §3.3 mutation with `CL_type` honored,
/// `class1`, the network simplex of `crate::layout::dot::ns`, and the
/// full `mark_clusters`) → the `phase`/aspect machinery
/// (`crate::layout::dot::dotinit`).  The remaining phases are T4–T7's; their
/// canon-invisibility is the M0 gate.  A dot *failure* never
/// comes back from the wired path — C's dot accepts the whole corpus
/// envelope — so the result is `Ok` unless one of the two Err classes that
/// exist on the wired path fires: a P24 boundary (the `pack`/`packmode`
/// branch, dotinit.c:449-500) or the DEV-009 ABORT (`x_cutval`'s
/// `sadd_overflow`, ns.c:1060-1068).  Both are unreachable on the corpus
/// envelope.
///
/// [`NodeGeom`]: crate::cgraph::model::NodeGeom
struct DotEngine;

/// The nop plugin. `.0` is the `Nop` level the plugin installs for its own
/// run and restores afterwards (`gvlayout_neato_layout.c:48-58`:
/// `nop`/`nop1` → 1, `nop2` → 2) — the renderers read it off
/// `cgraph::model::Layout::nop_level`.
struct NopEngine(u8);

/// The neato plugin (W5): `neato_layout`'s Nop = 0 arm — the full solver
/// dispatch ([`crate::layout::neato::engine`]).
struct NeatoEngine;

/// The patchwork plugin (W2): the squarified treemap
/// (`crate::layout::patchwork::patchwork_layout` = patchworkinit.c's
/// `patchwork_layout`).  The registered features are `neatogen_features =
/// {0}` (gvlayout_neato_layout.c:107-109, the patchwork row :119), so
/// `graph_init` runs with `use_rankdir = false` — the port's rankdir-free
/// shape, see `Job::layout`'s audit note.
struct PatchworkEngine;

/// The osage plugin (W3): the recursive cluster packer
/// (`crate::layout::osage::osage_layout` = osageinit.c's `osage_layout`).
/// The registered features are `neatogen_features = {0}` (the osage row,
/// gvlayout_neato_layout.c:102-105), so `graph_init` runs with
/// `use_rankdir = false` — the port's rankdir-free shape.
struct OsageEngine;
/// The twopi plugin (W4): the root-centered radial layout
/// (`crate::layout::twopi::twopi_layout` = twopiinit.c's `twopi_layout`).
/// The registered features are `neatogen_features = {0}`
/// (gvlayout_neato_layout.c:117), so `graph_init` runs with
/// `use_rankdir = false` — `GD_flip = 0` and the rankdir-free shape, see
/// `Job::layout`'s audit note.
struct TwopiEngine;

/// The circo plugin object (gvlayout_neato_layout.c:118 — circo's row,
/// `neatogen_features = {0}` like twopi's: no LAYOUT_USES_RANKDIR, so
/// `GD_flip = 0` and the engine never flips).
struct CircoEngine;

/// The fdp plugin (W7): the force-directed placement engine
/// (`crate::layout::fdp::fdp_layout` = fdpgen's `fdp_layout`).  The
/// registered features are `neatogen_features = {0}` (the fdp row,
/// gvlayout_neato_layout.c:113), so `graph_init` runs with
/// `use_rankdir = false` — `GD_flip = 0` and the rankdir-INERT shape
/// (PROBE P13).
struct FdpEngine;

/// The sfdp plugin object (W8): the multilevel spring-electrical engine
/// (`crate::layout::sfdp::sfdp_layout` = sfdpinit.c's `sfdp_layout`).
/// The registered features are `neatogen_features = {0}` (the sfdp row,
/// gvlayout_neato_layout.c:115), so `graph_init` runs with
/// `use_rankdir = false` — `GD_flip = 0` and rankdir is INERT end to end
/// (the twopi/circo shape).
struct SfdpEngine;

static DOT_PLUGIN: DotEngine = DotEngine;
static NOP1_PLUGIN: NopEngine = NopEngine(1);
static NOP2_PLUGIN: NopEngine = NopEngine(2);
static PATCHWORK_PLUGIN: PatchworkEngine = PatchworkEngine;
static OSAGE_PLUGIN: OsageEngine = OsageEngine;
static NEATO_PLUGIN: NeatoEngine = NeatoEngine;
static FDP_PLUGIN: FdpEngine = FdpEngine;
static SFDP_PLUGIN: SfdpEngine = SfdpEngine;
static TWOPI_PLUGIN: TwopiEngine = TwopiEngine;
static CIRCO_PLUGIN: CircoEngine = CircoEngine;

impl LayoutEngine for DotEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        // the real phase-1 sequencer (dotinit.c's `dot_layout`); the neato
        // family's `Nop` global (args.c:49-59) does not concern it, and
        // `Layout::nop_level`'s default 0 already says so.
        crate::layout::dot::dotinit::dot_layout_entry(g, ctx)
    }

    /// `gvlayout_engine_s.cleanup` — vtable fidelity (P25).  C's
    /// `dot_cleanup` (dotinit.c:181-194) frees the fast graph and the
    /// engine records only *after* emit (`gvFreeLayout`, gvlayout.c:113-115;
    /// gvevent.c:470); Rust ownership drops [`crate::layout::dot::state::DotState`]
    /// with the `layout()` call, which is the same release ordered by drop —
    /// the cleanup family (`dot_cleanup_node`, `free_virtual_edge_list`,
    /// `free_virtual_node_list`, `dot_cleanup_graph`) is the documented
    /// no-op analog here (see `crate::layout::dot::dotinit`'s module docs).
    fn cleanup(&self, _g: &mut Graph) {}
}

impl LayoutEngine for NopEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        // the nop level rides on the layout for the renderers that read it
        // (gvlayout_neato_layout.c:48-58)
        g.layout.nop_level = self.0;
        crate::layout::nop::nop(g, &mut ctx.diagnostics)
    }

    fn cleanup(&self, _g: &mut Graph) {}
}

impl LayoutEngine for NeatoEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::neato::engine::neato_layout(g, ctx)
    }

    /// `gvlayout_engine_s.cleanup` — vtable fidelity (P25).  C's
    /// `neato_cleanup` frees the solver tables and the ND_pos arrays after
    /// emit; Rust ownership drops them with the call.
    fn cleanup(&self, _g: &mut Graph) {}
}

impl LayoutEngine for PatchworkEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        // patchwork_layout (patchworkinit.c:119-128) — the treemap; edges
        // are never routed, so `Layout::splines` stays all-None and the
        // engine-blind emit skips every edge group (C's emit_edge takes the
        // same `edge_in_box` early-out on a NULL ED_spl)
        crate::layout::patchwork::patchwork_layout(g, ctx)
    }

    /// `gvlayout_engine_s.cleanup` — vtable fidelity (P25).  C's
    /// `patchwork_cleanup` (patchworkinit.c:136-151) frees the rdata array,
    /// the node list and the cluster list — Rust ownership drops them with
    /// the engine's tables; no observable surface.
    fn cleanup(&self, _g: &mut Graph) {}
}

impl LayoutEngine for OsageEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        crate::layout::osage::osage_layout(g, ctx)
    }

    /// `gvlayout_engine_s.cleanup` — vtable fidelity (P25).  C's
    /// `osage_cleanup` (osageinit.c:349-358) + `cleanup_graphs` (:339-347)
    /// free the spline/label records and the GD_clust array — Rust ownership
    /// drops them with the engine's tables; the documented no-op analog.
    fn cleanup(&self, _g: &mut Graph) {}
}

impl LayoutEngine for FdpEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        // fdp_layout (layout.c:1063-1078) — the force-directed pipeline
        crate::layout::fdp::fdp_layout(g, ctx)
    }

    /// `gvlayout_engine_s.cleanup` — vtable fidelity (P25).  C's
    /// `fdp_cleanup` (fdpinit.c:135-146) frees the node/edge records and
    /// the gdata rows only *after* emit; Rust ownership drops the engine's
    /// tables with the `layout()` call — the documented no-op analog.
    fn cleanup(&self, _g: &mut Graph) {}
}

impl LayoutEngine for TwopiEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        // twopi_layout (twopiinit.c:71-153) — the radial pipeline
        crate::layout::twopi::twopi_layout(g, ctx)
    }

    /// `gvlayout_engine_s.cleanup` — vtable fidelity (P25).  C's
    /// `twopi_cleanup` (twopiinit.c:160-174) frees the edge/node records
    /// and `GD_neato_nlist` only *after* emit (gvFreeLayout,
    /// gvlayout.c:113-115); Rust ownership drops the engine's tables with
    /// the `layout()` call — the documented no-op analog (the patchwork
    /// twin).
    fn cleanup(&self, _g: &mut Graph) {}
}

impl LayoutEngine for CircoEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        // circo_layout (circularinit.c:227-236) — the circular pipeline
        crate::layout::circo::circo_layout(g, ctx)
    }

    /// `gvlayout_engine_s.cleanup` — vtable fidelity (P25).  C's
    /// `circo_cleanup` (circularinit.c:239-258) closes the derived graph and
    /// frees the node/edge records only *after* emit (gvFreeLayout,
    /// gvlayout.c:113-115); Rust ownership drops the engine's tables with
    /// the `layout()` call — the documented no-op analog (the twopi twin).
    fn cleanup(&self, _g: &mut Graph) {}
}

impl LayoutEngine for SfdpEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
        // sfdp_layout (sfdpinit.c:226-295) — the multilevel pipeline; Nop
        // is never read on this path (PROBE P13, the fdp shape)
        crate::layout::sfdp::sfdp_layout(g, ctx)
    }

    /// `gvlayout_engine_s.cleanup` — vtable fidelity (P25).  C's
    /// `sfdp_cleanup` (sfdpinit.c:297-308) frees the edge/node records
    /// only *after* emit (gvFreeLayout, gvlayout.c:113-115); Rust ownership
    /// drops the engine's tables with the `layout()` call — the documented
    /// no-op analog (the circo twin).
    fn cleanup(&self, _g: &mut Graph) {}
}

/// Lays out `g` in place, engine by engine — the pre-`Job` entry the tests
/// use. The nop engines parse every node's `pos` into
/// [`crate::cgraph::model::Layout::pos_attr`] (the raw `ND_pos` cache the
/// renderers read) and enforce `init_nop`'s position requirement; the dot
/// engine runs its real phase-1 work since T2 (the model mutation
/// included); the remaining engines are the M0 boundary.
///
/// TODO(port): this entry has no `Job`, so the `LayoutCtx` diagnostics a
/// plugin records here are dropped — the CLI routes every engine through
/// [`Job::layout`], whose [`Job::diagnostics`] sink survives the call (the
/// T2 dot flip included; a test needing the dot diagnostics should use
/// `Job`).
pub fn layout(g: &mut Graph, engine: Engine) -> Result<(), LayoutFailure> {
    // the Job-less twin of [`Job::layout`]'s `graph_init` slice: the charset
    // classification once per layout, before any label (input.c:624; see the
    // caller's comment there)
    g.layout.charset = crate::common::shape::html::find_charset(g);
    // the nop level rides on the layout for the renderers that read it
    // (`nop`/`nop1` → 1, `nop2` → 2; gvlayout_neato_layout.c:48-58) — set
    // before the boundary report, exactly as before the trait existed.  The
    // dot engine stays write-free here (T2 identity with the pre-trait
    // `Job::layout`); `DotEngine` never touches it.
    if engine != Engine::Dot {
        g.layout.nop_level = match engine {
            Engine::Nop1 => 1,
            Engine::Nop2 => 2,
            _ => 0,
        };
    }
    let mut ctx = LayoutCtx::default();
    // input.c:700-701 - the graph_init Concentrate global, every engine
    ctx.concentrate = crate::common::map_bool(
        g.attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate").unwrap_or_default(),
    );
    let plugin: &dyn LayoutEngine = match engine {
        Engine::Dot => &DOT_PLUGIN,
        Engine::Nop1 => &NOP1_PLUGIN,
        Engine::Nop2 => &NOP2_PLUGIN,
        // the landed engines ride the same plugin table here as the CLI's
        // `Job::layout` does (Tier A merge ruling, merge-notes item 3) —
        // this entry's list SHRINKS to the truly unported engines only
        Engine::Patchwork => &PATCHWORK_PLUGIN,
        Engine::Osage => &OSAGE_PLUGIN,
        Engine::Twopi => &TWOPI_PLUGIN,
        Engine::Neato => &NEATO_PLUGIN,
        Engine::Circo => &CIRCO_PLUGIN,
        Engine::Fdp => &FDP_PLUGIN,
        Engine::Sfdp => &SFDP_PLUGIN,
    };
    plugin.layout(g, &mut ctx)
}
