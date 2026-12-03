//! Node shapes — port of `lib/common/shapes.c` for the nop corpus: the
//! polygon template table, `poly_init` (label-driven sizing),
//! `poly_inside`/`record_inside` (Bézier clipping), the record field layout
//! (`parse_reclbl`, `size_reclbl`, `resize_reclbl`, `pos_reclbl`) and the port
//! lookups (`poly_port`, `record_port`, `compassPort`).
//!
//! `rankdir` is assumed `TB` (the corpus value): the record layout's `flip`
//! and the `cwrotatepf` of a port depend on it, as does `poly_inside`'s
//! leading rotation.  `point`/`epsf`/`star`/`custom` and the shapes needing a
//! custom vertex generator (`cylinder`, `note`, …) keep C's fallback of
//! binding `Shapes[0]`, the `box` template.
//!
//! M1 T1.5 relocation (design §4): this stack moved verbatim from
//! `rich::{shape,text,html}` so the engines can call it during layout
//! (`common_init_node` → `bind_shape`/`make_label`/`poly_init`, utils.c:427 +
//! shapes.c) without depending on the emit layer; `rich` consumes it from
//! here for emit (the once-rule, RULEBOOK §4 — one implementation, no
//! duplicate sizing).  `text` (label measure + entities) and `html`
//! (HTML-like table parsing/sizing) moved with it because `bind_shape`'s
//! sizing and `parse_reclbl`'s field labels are built directly on them.

pub mod bezier;
pub mod html;
pub mod text;

use self::text::{
    TextLabel, late_double_node, late_int_node, late_nnstring_node, late_string_node,
};

/// A graph-space point.
pub type Pt = (f64, f64);
use crate::cgraph::model::{AttrCat, Graph, NodeId};

/// C: `const.h:192-218` — the values `graphviz_polygon_style_t.shape` takes
/// (`option.shape`), each naming one arm of `round_corners`' switch.
pub const SHAPE_DOGEAR: u8 = 1;
pub const SHAPE_TAB: u8 = 2;
pub const SHAPE_FOLDER: u8 = 3;
pub const SHAPE_BOX3D: u8 = 4;
pub const SHAPE_COMPONENT: u8 = 5;
pub const SHAPE_PROMOTER: u8 = 6;
pub const SHAPE_CDS: u8 = 7;
pub const SHAPE_TERMINATOR: u8 = 8;
pub const SHAPE_UTR: u8 = 9;
pub const SHAPE_PRIMERSITE: u8 = 10;
pub const SHAPE_RESTRICTIONSITE: u8 = 11;
pub const SHAPE_FIVEPOVERHANG: u8 = 12;
pub const SHAPE_THREEPOVERHANG: u8 = 13;
pub const SHAPE_NOVERHANG: u8 = 14;
pub const SHAPE_ASSEMBLY: u8 = 15;
pub const SHAPE_SIGNATURE: u8 = 16;
pub const SHAPE_INSULATOR: u8 = 17;
pub const SHAPE_RIBOSITE: u8 = 18;
pub const SHAPE_RNASTAB: u8 = 19;
pub const SHAPE_PROTEASESITE: u8 = 20;
pub const SHAPE_PROTEINSTAB: u8 = 21;
pub const SHAPE_RPROMOTER: u8 = 22;
pub const SHAPE_RARROW: u8 = 23;
pub const SHAPE_LARROW: u8 = 24;
pub const SHAPE_LPROMOTER: u8 = 25;
pub const SHAPE_CYLINDER: u8 = 26;

/// C: `graphviz_polygon_style_t` (types.h:125-141) — the bit the *template*
/// carries in `polygon_t.option`.  `checkStyle` ORs it with the node's
/// `style` words at draw time (`style_or`, shapes.c:448-466), so a shape's
/// option bits participate in the draw exactly like `style=` words do.
/// `filled`/`radial`/`striped`/`wedged`/`invisible`/`dotted`/`dashed` are
/// never set by a builtin template (`point`'s `filled` reach the draw through
/// `point_gencode`, not through this struct), so only the bits a template can
/// carry are kept here; `fixedshape` is `poly_init`'s own write and lives in
/// [`PolyInfo`].
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct PolyOption {
    pub rounded: bool,
    pub diagonals: bool,
    /// set by the `Mdiamond`/`Mcircle` templates and read by nothing in
    /// 16.1.0 (only writes at shapes.c:147/:155/:453) — carried for fidelity
    pub auxlabels: bool,
    pub underline: bool,
    /// C's 7-bit field; `0` = plain polygon, else a [`SHAPE_*`] arm of
    /// `round_corners`
    pub shape: u8,
}

impl PolyOption {
    /// the zero option (`graphviz_polygon_style_t`'s implicit init), so the
    /// template table can stay `const fn`
    pub const PLAIN: Self = Self {
        rounded: false,
        diagonals: false,
        auxlabels: false,
        underline: false,
        shape: 0,
    };
}

/// C: `polygon_t`'s layout-relevant fields.
#[derive(Clone, Copy, Debug)]
pub struct PolyTemplate {
    pub regular: bool,
    pub peripheries: usize,
    pub sides: usize,
    pub orientation: f64,
    pub distortion: f64,
    pub skew: f64,
    pub option: PolyOption,
    /// C's `IS_PLAIN` is a **pointer** comparison against `&p_plain`
    /// (shapes.c:208-211), so only the template bound for the spelling
    /// `plain` takes poly_init's `width = height = 0` branch (:1962-1963)
    /// and skips the label padding (:1994-2008) — `plaintext`/`none` share
    /// the numeric fields but not the identity.  The port carries the bit on
    /// the template for the same effect.
    pub plain: bool,
}

const fn poly(
    regular: bool,
    peripheries: usize,
    sides: usize,
    orientation: f64,
    distortion: f64,
    skew: f64,
) -> PolyTemplate {
    PolyTemplate {
        regular,
        peripheries,
        sides,
        orientation,
        distortion,
        skew,
        option: PolyOption::PLAIN,
        plain: false,
    }
}

/// [`poly`] with C's `option` designator (shapes.c:115-208's `.option = {…}`).
const fn poly_o(
    regular: bool,
    peripheries: usize,
    sides: usize,
    orientation: f64,
    distortion: f64,
    skew: f64,
    option: PolyOption,
) -> PolyTemplate {
    PolyTemplate {
        regular,
        peripheries,
        sides,
        orientation,
        distortion,
        skew,
        option,
        plain: false,
    }
}

/// How `bind_shape` classified a `shape` attribute value.
pub enum ShapeBind {
    /// a polygon shape this port renders
    Matched(&'static str, PolyTemplate),
    /// a name C does not know either: binds `Shapes[0]` (box) with C's own
    /// `using box for unknown shape %s` warning (shapes.c:3961)
    Unknown,
    /// a name whose *geometry* this port carries (the shape's initfn/insidefn/
    /// vertex generator — T7a) but whose drawing half stays the render-side
    /// P24 boundary: `point` (point_fns, shapes.c:251-256), `star`
    /// (star_fns :276-280), `cylinder` (cylinder_fns :283-287)
    GeometryOnly(&'static str, PolyTemplate, PolyDesc),
    /// `epsf` (epsf_fns, shapes.c:264-269): `epsf_init` sizes the node from
    /// the `shapefile`'s bounding box and `epsf_gencode` prints the
    /// PostScript translate — the one shape with no polygon at all.
    Epsf,
}

/// C `poly_desc_t` (shapes.c:31-36) — the custom size/vertex generators a
/// polygon template carries, tagged by which of the ported generators runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolyDesc {
    /// `star_gen` (shapes.c:80-83): `star_size` + `star_vertices`.
    Star,
    /// `cylinder_gen` (shapes.c:88-91): `cylinder_size` + `cylinder_vertices`.
    Cylinder,
    /// no `vertices` generator (`polygon->vertices == NULL`).
    None,
}


/// `user_shape`'s process-global registry (shapes.c:3940-3967): the FIRST
/// bind of an unknown name clones `Shapes[0]` and warns (agwarningf, `Lib ==
/// NULL` and the name != "custom"); later binds of the same name hit the
/// cache silently.  Returns whether THIS bind is the cache miss — the caller
/// emits the warning through its own channel.  `thread_local` is the process
/// scope here (single-threaded by §1), matching C's never-freed `UserShape`
/// list across graphs.
pub fn user_shape_first_bind(name: &str) -> bool {
    use std::cell::RefCell;
    use crate::common::fxhash::FxHashSet;
    if name == "custom" {
        return false; // the Lib/custom arm binds silently (shapes.c:3958)
    }
    thread_local! {
        static USER_SHAPES: RefCell<FxHashSet<String>> = RefCell::new(FxHashSet::default());
    }
    USER_SHAPES.with(|s| s.borrow_mut().insert(name.to_string()))
}

/// `gvusershape_size`'s probe (gvusershape.c:813-838) as the `custom`
/// shapefile arm runs it (shapes.c:2024-2032): `safefile` the name, open it,
/// sniff the 20-byte header, then run the format's size parser
/// (gvusershape.c:742-790).  `image == true` marks a recognized image type;
/// `false` is C's `imagesize == (-1, -1)` outcome, where the caller emits
/// `No or improper shapefile=…` (shapes.c:2027-2032) and the node stays the
/// plain box.
pub struct UsershapeProbe {
    /// the gvusershape warnings in raise order; the caller's `No or
    /// improper …` lands after these
    pub warnings: Vec<String>,
    pub image: bool,
    /// `us->w`, `us->h`, `us->dpi` after the format parser — present only
    /// when the file opened and the type is recognized (`gvusershape_open`
    /// returned a record; an unrecognized magic frees it and returns NULL)
    pub size: Option<(i32, i32, i32)>,
    /// `us->type` — the loadimage plugin key's first half
    /// (gvloadimage.c:57); present exactly when `size` is
    pub kind: Option<crate::common::usershape::Kind>,
}

/// C's `strerror(errno)` — the bare text without Rust's ` (os error N)`
/// suffix (the same strip cli.rs applies to its copy).
fn strerror_text(e: &std::io::Error) -> String {
    let text = e.to_string();
    match e.raw_os_error() {
        Some(code) => match text.rfind(&format!(" (os error {code})")) {
            Some(at) => text[..at].to_string(),
            None => text,
        },
        None => text,
    }
}

/// `safefile` (utils.c:266-303).  `SERVER_NAME` disables file loading (read
/// once at graph init, input.c:228; the warning is once per process through
/// the `atomic_flag`, utils.c:277-284).  `Gvfilepath` is NULL here (the
/// port's `--filepath` is accepted-and-dropped), so the directory list is
/// the root graph's `imagepath` attr (input.c:626-630); with no list a
/// relative name passes through unchanged (`*filename == PATH_SEPARATOR ||
/// LIST_IS_EMPTY(&dirs)`, utils.c:296-299).
#[allow(
    unfulfilled_lint_expectations,
    reason = "strict disallowed-methods table is only active under CLIPPY_CONF_DIR"
)]
#[expect(
    clippy::disallowed_methods,
    reason = "C utils.c:268 SERVER_NAME CGI file-loading guard (cold shapefile path)"
)]
pub(crate) fn safefile(g: &Graph, filename: &str, warnings: &mut Vec<String>) -> Option<String> {
    // utils.c:268-269 — `if (!filename || !filename[0]) return NULL;` runs
    // BEFORE the server check, so an absent/empty shapefile never raises the
    // SERVER_NAME warning either.
    if filename.is_empty() {
        return None;
    }
    thread_local! {
        static SERVER_WARNED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if let Ok(server) = std::env::var("SERVER_NAME") {
        if !SERVER_WARNED.with(|f| f.replace(true)) {
            warnings.push(format!(
                "file loading is disabled because the environment contains SERVER_NAME=\"{server}\"\n"
            ));
        }
        return None;
    }
    let dirs: Vec<&str> = g
        .attr(&[], AttrCat::Graph, "imagepath")
        .filter(|p| !p.is_empty())
        .map(|p| p.split(':').collect())
        .unwrap_or_default();
    if filename.starts_with('/') || dirs.is_empty() {
        return Some(filename.to_string());
    }
    // findPath (utils.c:250-263) — the first `dir/filename` join that
    // satisfies access(R_OK); an empty dir token joins as `/filename`, C's
    // `%.*s%c%s` with a zero-width dir
    let mut joined = String::new();
    for d in dirs {
        joined.clear();
        joined.push_str(d);
        joined.push('/');
        joined.push_str(filename);
        if std::fs::File::open(&joined).is_ok() {
            return Some(joined);
        }
    }
    None
}

/// The header sniffer (gvusershape.c:124-183).  `HDRLEN` is 20 and a short
/// read fails the `fread(…) == HDRLEN` gate — under 20 bytes is `FT_NULL`
/// whatever the bytes.  The magic table (gvusershape.c:48-59) in table
/// order; the `FT_XML`→`<svg` and `FT_RIFF`→`WEBP` sub-sniffs
/// (gvusershape.c:146-171) refine the type for the size parser and the
/// loadimage plugin key, while every recognized spelling is `image = true`.
const HDRLEN: usize = 20;
const IMAGE_MAGICS: &[(&[u8], crate::common::usershape::Kind)] = &[
    (b"\x89PNG\x0D\x0A\x1A\x0A", crate::common::usershape::Kind::Png),
    (b"%!PS-Adobe-", crate::common::usershape::Kind::Ps),
    (b"BM", crate::common::usershape::Kind::Bmp),
    (b"GIF8", crate::common::usershape::Kind::Gif),
    (b"\xFF\xD8\xFF", crate::common::usershape::Kind::Jpeg),
    (b"%PDF-", crate::common::usershape::Kind::Pdf),
    (b"\xC5\xD0\xD3\xC6", crate::common::usershape::Kind::Eps),
    (b"<?xml", crate::common::usershape::Kind::Xml),
    (b"RIFF", crate::common::usershape::Kind::Riff),
    (b"\x00\x00\x01\x00", crate::common::usershape::Kind::Ico),
];

/// `imagetype`'s two sub-sniffs (gvusershape.c:146-171): an `<?xml`
/// declaration resolves to `svg` when a `<svg` tag follows the closing
/// `>`, and a `RIFF` container to `webp` when the form type at offset 8
/// is `WEBP`.
fn refine_kind(
    kind: crate::common::usershape::Kind,
    bytes: &[u8],
) -> crate::common::usershape::Kind {
    use crate::common::usershape::Kind;
    match kind {
        Kind::Xml => {
            // skip the rest of the XML declaration when `>` is not in the
            // first HDRLEN bytes (fread left the cursor at 20)
            let mut at = if bytes[..HDRLEN].contains(&b'>') {
                HDRLEN
            } else {
                match bytes[HDRLEN..].iter().position(|b| *b == b'>') {
                    Some(p) => HDRLEN + p + 1,
                    None => return Kind::Xml,
                }
            };
            while at + 4 <= bytes.len() {
                if &bytes[at..at + 4] == b"<svg" {
                    return Kind::Svg;
                }
                at += 1;
            }
            Kind::Xml
        }
        Kind::Riff => {
            if bytes.get(8..12) == Some(b"WEBP") {
                Kind::Webp
            } else {
                Kind::Riff
            }
        }
        k => k,
    }
}

/// The probe.  Warning texts and their order (gvusershape.c:700-705,
/// :750-757): `Filename "…" is unsafe` (a NULL `safefile`), `<strerror>
/// while opening <safefile result>`, `"<name>" was not found as a file or
/// as a shape library member` (the `find_user_shape` library has no
/// members in this build).  Failed opens are not cached in C's `ImageDict`
/// (gvusershape_open frees on the failure paths), so the warnings repeat
/// per node — the probe re-runs per call for the same reason.
pub fn probe_usershape(g: &Graph, sfile: Option<&str>) -> UsershapeProbe {
    use std::io::Read;
    let mut warnings = Vec::new();
    let none = |warnings: Vec<String>| UsershapeProbe {
        warnings,
        image: false,
        size: None,
        kind: None,
    };
    // gvusershape.c:819-822 — no shape file, no shape size ((-1, -1))
    let name = match sfile {
        Some(n) if !n.is_empty() => n,
        _ => return none(warnings),
    };
    let Some(fn_) = safefile(g, name, &mut warnings) else {
        warnings.push(format!("Filename \"{name}\" is unsafe\n"));
        return none(warnings);
    };
    // gv_fopen (util/gv_fopen.h) is fopen; errno survives to the warning
    let bytes = match std::fs::File::open(&fn_).map(|mut f| {
        let mut b = Vec::new();
        let _ = f.read_to_end(&mut b);
        b
    }) {
        Ok(b) => b,
        Err(e) => {
            warnings.push(format!("{} while opening {}\n", strerror_text(&e), fn_));
            return none(warnings);
        }
    };
    if bytes.len() >= HDRLEN
        && let Some((_, kind)) = IMAGE_MAGICS
            .iter()
            .find(|(m, _)| bytes[..m.len()] == **m)
    {
        let kind = refine_kind(*kind, &bytes);
        let us = crate::common::usershape::size(kind, &bytes, name, &mut warnings);
        return UsershapeProbe {
            warnings,
            image: true,
            size: Some((us.w, us.h, us.dpi)),
            kind: Some(kind),
        };
    }
    warnings.push(format!(
        "\"{name}\" was not found as a file or as a shape library member\n"
    ));
    none(warnings)
}

/// C `bind_shape`'s name rewrite (shapes.c:3975-3979): a `shapefile`
/// that `safefile` resolves binds the `custom` clone for every name but
/// `epsf` — so `shape=box, shapefile=x.png` draws a box with the
/// image on top, and `shape=record` loses its record label (shapeOf reads
/// the BOUND shape, shapes.c:1908-1928).
pub fn effective_shape_name<'a>(graph: &Graph, id: NodeId, name: &'a str) -> &'a str {
    let mut warnings = Vec::new();
    let resolvable = graph
        .node_attr(id, "shapefile")
        .filter(|s| !s.is_empty())
        .and_then(|s| safefile(graph, s, &mut warnings))
        .is_some();
    if resolvable && name != "epsf" {
        "custom"
    } else {
        name
    }
}

/// C: `bind_shape` (shapes.c:3970) — `streq` table lookup (case sensitive),
/// `user_shape`'s `Shapes[0]` fallback for anything unknown.
/// `record`/`Mrecord` return `None` (the caller's separate path).
pub fn bind_shape(name: &str) -> Option<ShapeBind> {
    if name == "record" || name == "Mrecord" {
        return None;
    }
    // epsf_fns (shapes.c:264-269, table row :357): its own initfn, so
    // poly_init never runs and C attaches no `vertices` row
    if name == "epsf" {
        return Some(ShapeBind::Epsf);
    }
    // shapes with a geometry port: point_fns' p_circle template (shapes.c:298),
    // star_fns' p_star (:358 — sides 10 + star_gen), cylinder_fns' p_cylinder
    // (:317 — sides 19 + cylinder_gen)
    match name {
        "point" => {
            return Some(ShapeBind::GeometryOnly("point", poly(true, 1, 1, 0.0, 0.0, 0.0), PolyDesc::None))
        }
        "star" => {
            return Some(ShapeBind::GeometryOnly(
                "star",
                poly(false, 1, 10, 0.0, 0.0, 0.0),
                PolyDesc::Star,
            ))
        }
        "cylinder" => {
            return Some(ShapeBind::GeometryOnly(
                "cylinder",
                poly_o(
                    false,
                    1,
                    19,
                    0.0,
                    0.0,
                    0.0,
                    PolyOption {
                        shape: SHAPE_CYLINDER,
                        ..PolyOption::PLAIN
                    },
                ),
                PolyDesc::Cylinder,
            ))
        }
        _ => {}
    }
    let matched: &str = match name {
        "box" | "rect" | "rectangle" => "box",
        "polygon" => "polygon",
        "ellipse" | "oval" => "ellipse",
        "circle" => "circle",
        "egg" => "egg",
        "triangle" => "triangle",
        "square" => "square",
        "none" => "none",
        "plaintext" => "plaintext",
        "plain" => "plain",
        "diamond" => "diamond",
        "trapezium" => "trapezium",
        "parallelogram" => "parallelogram",
        "house" => "house",
        "pentagon" => "pentagon",
        "hexagon" => "hexagon",
        "septagon" => "septagon",
        "octagon" => "octagon",
        "invtriangle" => "invtriangle",
        "invtrapezium" => "invtrapezium",
        "invhouse" => "invhouse",
        "doubleoctagon" => "doubleoctagon",
        "tripleoctagon" => "tripleoctagon",
        "doublecircle" => "doublecircle",
        // biological circuit shapes, as specified by SBOLv (shapes.c:158-208)
        "promoter" => "promoter",
        "cds" => "cds",
        "terminator" => "terminator",
        "utr" => "utr",
        "insulator" => "insulator",
        "ribosite" => "ribosite",
        "rnastab" => "rnastab",
        "proteasesite" => "proteasesite",
        "proteinstab" => "proteinstab",
        "primersite" => "primersite",
        "restrictionsite" => "restrictionsite",
        "fivepoverhang" => "fivepoverhang",
        "threepoverhang" => "threepoverhang",
        "noverhang" => "noverhang",
        "assembly" => "assembly",
        "signature" => "signature",
        "rpromoter" => "rpromoter",
        "larrow" => "larrow",
        "rarrow" => "rarrow",
        "lpromoter" => "lpromoter",
        "note" => "note",
        "tab" => "tab",
        "folder" => "folder",
        "box3d" => "box3d",
        "component" => "component",
        "underline" => "underline",
        "Mdiamond" => "Mdiamond",
        "Msquare" => "Msquare",
        "Mcircle" => "Mcircle",
        // C: `user_shape` — Shapes[0] with a warning
        _ => return Some(ShapeBind::Unknown),
    };

    let template = match matched {
        "box" => poly(false, 1, 4, 0.0, 0.0, 0.0),
        "polygon" => poly(false, 1, 0, 0.0, 0.0, 0.0),
        "ellipse" => poly(false, 1, 1, 0.0, 0.0, 0.0),
        "circle" => poly(true, 1, 1, 0.0, 0.0, 0.0),
        "egg" => poly(false, 1, 1, 0.0, -0.3, 0.0),
        "triangle" => poly(false, 1, 3, 0.0, 0.0, 0.0),
        "square" => poly(true, 1, 4, 0.0, 0.0, 0.0),
        "none" | "plaintext" => poly(false, 0, 4, 0.0, 0.0, 0.0),
        // p_plain (shapes.c:106) — the IS_PLAIN template
        "plain" => PolyTemplate {
            plain: true,
            ..poly(false, 0, 4, 0.0, 0.0, 0.0)
        },
        "diamond" => poly(false, 1, 4, 45.0, 0.0, 0.0),
        "trapezium" => poly(false, 1, 4, 0.0, -0.4, 0.0),
        "parallelogram" => poly(false, 1, 4, 0.0, 0.0, 0.6),
        "house" => poly(false, 1, 5, 0.0, -0.64, 0.0),
        "pentagon" => poly(false, 1, 5, 0.0, 0.0, 0.0),
        "hexagon" => poly(false, 1, 6, 0.0, 0.0, 0.0),
        "septagon" => poly(false, 1, 7, 0.0, 0.0, 0.0),
        "octagon" => poly(false, 1, 8, 0.0, 0.0, 0.0),
        "invtriangle" => poly(false, 1, 3, 180.0, 0.0, 0.0),
        "invtrapezium" => poly(false, 1, 4, 180.0, -0.4, 0.0),
        "invhouse" => poly(false, 1, 5, 180.0, -0.64, 0.0),
        "doubleoctagon" => poly(false, 2, 8, 0.0, 0.0, 0.0),
        "tripleoctagon" => poly(false, 3, 8, 0.0, 0.0, 0.0),
        "doublecircle" => poly(true, 2, 1, 0.0, 0.0, 0.0),
        "Mdiamond" => poly_o(
            false,
            1,
            4,
            45.0,
            0.0,
            0.0,
            PolyOption {
                diagonals: true,
                auxlabels: true,
                ..PolyOption::PLAIN
            },
        ),
        "Msquare" => poly_o(
            true,
            1,
            4,
            0.0,
            0.0,
            0.0,
            PolyOption {
                diagonals: true,
                ..PolyOption::PLAIN
            },
        ),
        "Mcircle" => poly_o(
            true,
            1,
            1,
            0.0,
            0.0,
            0.0,
            PolyOption {
                diagonals: true,
                auxlabels: true,
                ..PolyOption::PLAIN
            },
        ),
        "note" => poly_o(
            false,
            1,
            4,
            0.0,
            0.0,
            0.0,
            PolyOption {
                shape: SHAPE_DOGEAR,
                ..PolyOption::PLAIN
            },
        ),
        "tab" => poly_o(
            false,
            1,
            4,
            0.0,
            0.0,
            0.0,
            PolyOption {
                shape: SHAPE_TAB,
                ..PolyOption::PLAIN
            },
        ),
        "folder" => poly_o(
            false,
            1,
            4,
            0.0,
            0.0,
            0.0,
            PolyOption {
                shape: SHAPE_FOLDER,
                ..PolyOption::PLAIN
            },
        ),
        "box3d" => poly_o(
            false,
            1,
            4,
            0.0,
            0.0,
            0.0,
            PolyOption {
                shape: SHAPE_BOX3D,
                ..PolyOption::PLAIN
            },
        ),
        "component" => poly_o(
            false,
            1,
            4,
            0.0,
            0.0,
            0.0,
            PolyOption {
                shape: SHAPE_COMPONENT,
                ..PolyOption::PLAIN
            },
        ),
        "underline" => poly_o(
            false,
            1,
            4,
            0.0,
            0.0,
            0.0,
            PolyOption {
                underline: true,
                ..PolyOption::PLAIN
            },
        ),
        // the SBOLv templates are all `sides = 4`, `option.shape = …`
        // (shapes.c:158-208)
        "promoter" => sbolv(SHAPE_PROMOTER),
        "cds" => sbolv(SHAPE_CDS),
        "terminator" => sbolv(SHAPE_TERMINATOR),
        "utr" => sbolv(SHAPE_UTR),
        "insulator" => sbolv(SHAPE_INSULATOR),
        "ribosite" => sbolv(SHAPE_RIBOSITE),
        "rnastab" => sbolv(SHAPE_RNASTAB),
        "proteasesite" => sbolv(SHAPE_PROTEASESITE),
        "proteinstab" => sbolv(SHAPE_PROTEINSTAB),
        "primersite" => sbolv(SHAPE_PRIMERSITE),
        "restrictionsite" => sbolv(SHAPE_RESTRICTIONSITE),
        "fivepoverhang" => sbolv(SHAPE_FIVEPOVERHANG),
        "threepoverhang" => sbolv(SHAPE_THREEPOVERHANG),
        "noverhang" => sbolv(SHAPE_NOVERHANG),
        "assembly" => sbolv(SHAPE_ASSEMBLY),
        "signature" => sbolv(SHAPE_SIGNATURE),
        "rpromoter" => sbolv(SHAPE_RPROMOTER),
        "larrow" => sbolv(SHAPE_LARROW),
        "rarrow" => sbolv(SHAPE_RARROW),
        "lpromoter" => sbolv(SHAPE_LPROMOTER),
        _ => poly(false, 1, 4, 0.0, 0.0, 0.0),
    };
    Some(ShapeBind::Matched(matched, template))
}

/// C's SBOLv polygon template shape (`p_promoter` &c., shapes.c:158-208):
/// every one is `{.peripheries = 1, .sides = 4, .option = {.shape = …}}`.
const fn sbolv(shape: u8) -> PolyTemplate {
    poly_o(
        false,
        1,
        4,
        0.0,
        0.0,
        0.0,
        PolyOption {
            shape,
            ..PolyOption::PLAIN
        },
    )
}

/// The ported shapes.
pub enum Shape {
    Poly {
        name: &'static str,
        template: PolyTemplate,
        info: PolyInfo,
    },
    Record {
        name: &'static str,
        root: Field,
    },
    /// `epsf_fns` (shapes.c:264-269): no polygon and no record — the node's
    /// gencode is the PostScript translate plus the label.
    Epsf,
}

/// C: `shape_kind` (`shapeOf`) reduced to what the port distinguishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Poly,
    Record,
    Epsf,
}

impl Shape {
    pub fn kind(&self) -> ShapeKind {
        match self {
            Shape::Poly { .. } => ShapeKind::Poly,
            Shape::Record { .. } => ShapeKind::Record,
            Shape::Epsf => ShapeKind::Epsf,
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            Shape::Poly { name, .. } | Shape::Record { name, .. } => name,
            Shape::Epsf => "epsf",
        }
    }
    pub fn poly(&self) -> Option<&PolyInfo> {
        match self {
            Shape::Poly { info, .. } => Some(info),
            Shape::Record { .. } | Shape::Epsf => None,
        }
    }
}

/// C: `Shapes[0]` — the `box` template unknown shape names bind.
pub fn bind_box_template() -> PolyTemplate {
    poly(false, 1, 4, 0.0, 0.0, 0.0)
}

/// C: `polygon_t` as `poly_init` fills it in.
#[derive(Clone, Debug)]
pub struct PolyInfo {
    pub regular: bool,
    pub peripheries: usize,
    pub sides: usize,
    pub orientation: f64,
    pub skew: f64,
    pub distortion: f64,
    /// `poly->vertices`: `outp * sides` points, periphery-major.
    pub vertices: Vec<(f64, f64)>,
    pub fixedshape: bool,
    /// C stores these back into `ND_width`/`ND_height` (inches).
    pub final_width: f64,
    pub final_height: f64,
    /// `outline_bb`, for `poly_inside`'s box test.
    pub outline: (f64, f64),
}

// ------------------------------------------------------------------ constants

/// C: `POINTS_PER_INCH` (const.h), `GAP` (shapes.c), `SQRT2`.
pub const POINTS_PER_INCH: f64 = 72.0;
pub const GAP: f64 = 4.0;
pub const SQRT2: f64 = std::f64::consts::SQRT_2;
/// C: `DEFAULT_NODEWIDTH`/`DEFAULT_NODEHEIGHT`/`MIN_NODEWIDTH`/`MIN_NODEHEIGHT`
/// and `DEFAULT_NODEPENWIDTH` (const.h:71-76).
pub const DEFAULT_NODE_WIDTH: f64 = 0.75;
pub const DEFAULT_NODE_HEIGHT: f64 = 0.5;
pub const MIN_NODE_WIDTH: f64 = 0.01;
pub const MIN_NODE_HEIGHT: f64 = 0.02;
pub const DEFAULT_NODE_PENWIDTH: f64 = 1.0;
/// C: `types.h` `BOTTOM|RIGHT|TOP|LEFT`.
pub const SIDE_BOTTOM: u8 = 1;
pub const SIDE_RIGHT: u8 = 2;
pub const SIDE_TOP: u8 = 4;
pub const SIDE_LEFT: u8 = 8;
pub const SIDE_ALL: u8 = SIDE_BOTTOM | SIDE_RIGHT | SIDE_TOP | SIDE_LEFT;

/// C: `PAD(d)` = `{XPAD(d); YPAD(d);}` (macros.h:29) — four `GAP`s across,
/// two vertically.
fn pad(d: &mut (f64, f64)) {
    d.0 += 4.0 * GAP; // XPAD
    d.1 += 2.0 * GAP; // YPAD
}

/// C: `gv_nodesize(n, false)` — points from the attribute inches.
pub fn gv_nodesize(width: f64, height: f64) -> (f64, f64, f64) {
    let w = width * POINTS_PER_INCH;
    (w / 2.0, w / 2.0, height * POINTS_PER_INCH)
}

/// C: `mapbool` — the recognized false spellings, then `atoi != 0`, then true
/// for any other non-empty text.
pub fn mapbool(s: &str) -> bool {
    match s {
        "" | "false" | "no" | "off" => return false,
        _ => {}
    }
    let t = s.trim_start();
    let mut end = 0;
    if matches!(t.as_bytes().first(), Some(b'+') | Some(b'-')) {
        end += 1;
    }
    let digits_start = end;
    while matches!(t.as_bytes().get(end), Some(c) if c.is_ascii_digit()) {
        end += 1;
    }
    if end == digits_start {
        return true;
    }
    t[..end].parse::<i64>().map(|v| v != 0).unwrap_or(true)
}

/// C `sscanf(s, "%lf,%lf", &x, &y)` — the exact pointer walk: `%lf`
/// consumes its prefix, then the literal `,` must match the very next byte
/// (a mismatch stops the scan with the conversions made so far — count 1,
/// not a failure), and the second `%lf` may still fail (also count 1).
/// Returns the converted count; the `y` value is meaningful only at count 2.
fn sscanf_lf_lf_count(s: &str) -> (usize, f64, f64) {
    let Some((x, n)) = crate::common::strconv::c_strtod(s) else {
        return (0, 0.0, 0.0);
    };
    let Some(rest) = s[n..].strip_prefix(',') else {
        return (1, x, 0.0);
    };
    match crate::common::strconv::c_strtod(rest) {
        Some((y, _)) => (2, x, y),
        None => (1, x, 0.0),
    }
}

/// The margin readers' shared shape (poly_init shapes.c:1994-2008,
/// size_reclbl shapes.c:3516-3526, and the graph `margin`/`pad` parses in
/// `init_gvc` emit.c:3232-3238/:3249-3255 — all branch on the `sscanf`
/// conversion count): count 1 pads BOTH axes with `marginx` (`i > 1` is the
/// only read of `marginy`); count 0 → `PAD`/unset.  The non-negative clamp
/// lives with the poly caller only (shapes.c:1997-1998 — the record and
/// graph readers have none, so a negative graph margin or pad reaches
/// pagination).
pub(crate) fn sscanf_margin(s: &str) -> Option<(f64, f64)> {
    match sscanf_lf_lf_count(s) {
        (2, x, y) => Some((x, y)),
        (1, x, _) => Some((x, x)),
        _ => None,
    }
}

// ------------------------------------------------------------------- poly_init

/// C: `poly_init` — label-driven sizing, the shape's growth rule, the
/// `width`/`height`/`regular`/`fixed` attributes and the periphery vertices.
/// Returns the polygon plus the label `space` it computed
/// (`ND_label(n)->space`).
pub fn poly_init(
    graph: &Graph,
    id: NodeId,
    template: &PolyTemplate,
    label: &TextLabel,
    width_in: f64,
    height_in: f64,
) -> (PolyInfo, (f64, f64)) {
    poly_init_desc(graph, id, template, PolyDesc::None, label, width_in, height_in)
}

/// [`poly_init`] with C's `poly_desc_t` branches (shapes.c:2075-2078 and
/// :2215-2224): a `polygon->vertices` shape sizes through `size_gen` and
/// generates its vertices through `vertex_gen` instead of the ellipse fit
/// and the regular-polygon walk.  `point` runs its own initfn — [`point_init`].
pub fn poly_init_desc(
    graph: &Graph,
    id: NodeId,
    template: &PolyTemplate,
    desc: PolyDesc,
    label: &TextLabel,
    width_in: f64,
    height_in: f64,
) -> (PolyInfo, (f64, f64)) {
    poly_init_inner(graph, id, template, label, width_in, height_in, desc, true)
}

/// The port-side RE-DERIVATION of [`poly_init`] (the port resolver and the
/// clip rebuild the shape's numbers from the stored attributes where C reads
/// `ND_shape_info(n)`): C's `poly_init` runs ONCE per node (the initfn of
/// `common_init_node`), so these rebuilds must stay SILENT — the
/// `fixedsize` warning (shapes.c:2114-2121) fires at init only.
pub fn poly_init_quiet(
    graph: &Graph,
    id: NodeId,
    template: &PolyTemplate,
    label: &TextLabel,
    width_in: f64,
    height_in: f64,
) -> (PolyInfo, (f64, f64)) {
    poly_init_desc_quiet(graph, id, template, PolyDesc::None, label, width_in, height_in)
}

/// [`poly_init_quiet`] with the [`poly_init_desc`] branches.
pub fn poly_init_desc_quiet(
    graph: &Graph,
    id: NodeId,
    template: &PolyTemplate,
    desc: PolyDesc,
    label: &TextLabel,
    width_in: f64,
    height_in: f64,
) -> (PolyInfo, (f64, f64)) {
    poly_init_inner(graph, id, template, label, width_in, height_in, desc, false)
}

/// `poly_init`'s imagesize block (shapes.c:2021-2049): a
/// `usershape` shape reads its `shapefile` (only `custom` does), and
/// every other shape reads `image`.  A loaded file pads by 2pt; the
/// `(-1, -1)` failure leaves the size at 0 (the caller's `No or
/// improper …` warning already fired at init).
fn usershape_imagesize(graph: &Graph, id: NodeId) -> (f64, f64) {
    let raw = graph
        .node_attr(id, "shape")
        .filter(|s| !s.is_empty())
        .unwrap_or("ellipse");
    let shape_name = effective_shape_name(graph, id, raw);
    // `ND_shape(n)->usershape` is true only for the `custom`
    // clone: an unknown name binds `Shapes[0]` with `usershape = false`
    // (shapes.c:3958-3966)
    let usershape = shape_name == "custom";
    let sfile = if usershape {
        graph.node_attr(id, "shapefile")
    } else {
        match graph.node_attr(id, "image") {
            Some(img) if !img.is_empty() => Some(img),
            _ => return (0.0, 0.0),
        }
    };
    let (w, h) = crate::common::usershape::gvusershape_size(graph, sfile);
    if w == -1.0 && h == -1.0 {
        (0.0, 0.0)
    } else {
        (w + 2.0, h + 2.0)
    }
}

fn poly_init_inner(
    graph: &Graph,
    id: NodeId,
    template: &PolyTemplate,
    label: &TextLabel,
    width_in: f64,
    height_in: f64,
    desc: PolyDesc,
    warn_fixed: bool,
) -> (PolyInfo, (f64, f64)) {
    let regular = template.regular || mapbool(graph.node_attr(id, "regular").unwrap_or(""));
    let mut peripheries = template.peripheries;
    let mut sides = template.sides;
    let mut orientation = template.orientation;
    let mut skew = template.skew;
    let mut distortion = template.distortion;

    // all calculations in floating point POINTS
    let mut width;
    let mut height;
    let is_plain = template.plain;
    if is_plain {
        width = 0.0;
        height = 0.0;
    } else if regular {
        let sz = user_size(graph, id);
        if sz > 0.0 {
            width = sz;
            height = sz;
        } else {
            width = width_in.min(height_in) * POINTS_PER_INCH;
            height = width;
        }
    } else {
        width = width_in * POINTS_PER_INCH;
        height = height_in * POINTS_PER_INCH;
    }

    peripheries = late_int_node(graph, id, "peripheries", peripheries as i64, 0) as usize;
    orientation += late_double_node(graph, id, "orientation", 0.0, -360.0);
    if sides == 0 {
        // not for builtins
        skew = late_double_node(graph, id, "skew", 0.0, -100.0);
        sides = late_int_node(graph, id, "sides", 4, 0) as usize;
        distortion = late_double_node(graph, id, "distortion", 0.0, -100.0);
    }

    // get label dimensions
    let mut dimen = label.dimen;

    // minimal whitespace around label
    if (dimen.0 > 0.0 || dimen.1 > 0.0) && !is_plain {
        // shapes.c:1993-2008 — the margin read is `agget` (an empty value
        // still counts as present and sscanf-fails to PAD); a single number
        // pads BOTH axes with it (`margin=0` therefore pads nothing).  The
        // IS_PLAIN templates skip the padding entirely (:1994).
        match graph.node_attr(id, "margin") {
            Some(m) => match sscanf_margin(m) {
                Some((mx, my)) => {
                    let (mx, my) = (mx.max(0.0), my.max(0.0));
                    dimen.0 += 2.0 * mx * POINTS_PER_INCH;
                    dimen.1 += 2.0 * my * POINTS_PER_INCH;
                }
                None => pad(&mut dimen),
            },
            None => pad(&mut dimen),
        }
    }
    let spacex = dimen.0 - label.dimen.0;

    // quantization (graph attribute `quantum`, 0 by default)
    if let Some(q) = graph.attr(&[], AttrCat::Graph, "quantum")
        && !q.is_empty()
    {
        let temp = self::text::c_atof(q).unwrap_or(0.0) * POINTS_PER_INCH;
        if temp > 0.0 {
            dimen.0 = (dimen.0 / temp).ceil() * temp;
            dimen.1 = (dimen.1 / temp).ceil() * temp;
        }
    }

    // initialize node bb to labelsize (shapes.c:2046-2048); the user-shape
    // and `image` sizing is poly_init's own (shapes.c:2021-2044)
    let imagesize = usershape_imagesize(graph, id);
    let mut bb = (dimen.0.max(imagesize.0), dimen.1.max(imagesize.1));

    if sides <= 2 && (distortion != 0.0 || skew != 0.0) {
        // convert request to a polygon with a large number of sides
        sides = 120;
    }

    // extra sizing depends on if label is centered vertically
    let valign = match graph.node_attr(id, "labelloc") {
        Some(p) if p.starts_with('t') || p.starts_with('b') => p.as_bytes()[0] as char,
        _ => 'c',
    };

    let is_box =
        sides == 4 && ((orientation % 90.0).abs() < 0.5) && distortion == 0.0 && skew == 0.0;
    if is_box {
        // for regular boxes the fit should be exact
    } else if desc == PolyDesc::Star {
        // shapes.c:2075-2078 — `bb = pd->size_gen(bb)`
        bb = star_size(bb);
    } else if desc == PolyDesc::Cylinder {
        bb = cylinder_size(bb);
    } else {
        // compute a smallest ellipse containing bb centered on the origin
        let temp = bb.1 * SQRT2;
        if height > temp && valign == 'c' {
            bb.0 *= (1.0 / (1.0 - (bb.1 / height) * (bb.1 / height))).sqrt();
        } else {
            bb.0 *= SQRT2;
            bb.1 = temp;
        }
        if sides > 2 {
            let temp = (std::f64::consts::PI / sides as f64).cos();
            bb.0 /= temp;
            bb.1 /= temp;
        }
    }
    let min_bb = bb;

    // increase node size to width/height if needed — `late_string(n,
    // N_fixed, "false")` with N_fixed = agfindnodeattr(g, "fixedsize")
    // (input.c:742): the `fixed` attribute C ignores entirely
    let fxd = late_string_node(graph, id, "fixedsize", "false");
    // C: `*fxd == 's' && streq(fxd, "shape")`
    let fixedshape = fxd == "shape";
    if fixedshape {
        bb = (width, height);
    } else if mapbool(fxd) {
        // shapes.c:2114-2121 — the units-mixed verbatim condition (the
        // requested INCHES against the label's POINTS), the always-on
        // `agwarningf` printing immediately
        if warn_fixed && (width < label.dimen.0 || height < label.dimen.1) {
            crate::common::warn_stderr(&format!(
                "node '{}', graph '{}' size too small for label\n",
                graph.node(id).name,
                graph.name
            ));
        }
        bb = (width, height);
    } else {
        width = width.max(bb.0);
        bb.0 = width;
        height = height.max(bb.1);
        bb.1 = height;
    }

    if regular {
        width = bb.0.max(bb.1);
        height = width;
        bb.0 = width;
        bb.1 = height;
    }

    // space available for label (the justification borders)
    let space_x;
    if !mapbool(late_string_node(graph, id, "nojustify", "false")) {
        if is_box {
            space_x = dimen.0.max(bb.0) - spacex;
        } else if dimen.1 < bb.1 {
            let temp = bb.0 * (1.0 - (dimen.1 / bb.1) * (dimen.1 / bb.1)).sqrt();
            space_x = dimen.0.max(temp) - spacex;
        } else {
            space_x = dimen.0 - spacex;
        }
    } else {
        space_x = dimen.0 - spacex;
    }

    let space_y = if !fixedshape {
        let temp = bb.1 - min_bb.1;
        dimen.1 + temp
    } else {
        label.space.1
    };

    let penwidth = late_double_node(graph, id, "penwidth", DEFAULT_NODE_PENWIDTH, 0.0);
    let mut outp = peripheries.max(1);
    if peripheries >= 1 && penwidth > 0.0 {
        outp += 1;
    }

    let mut vertices: Vec<(f64, f64)> = Vec::new();
    #[allow(unused_assignments, reason = "C parity: the store is kept from C's control flow")]
    let mut outline_bb = bb;
    if sides < 3 {
        // ellipses
        sides = 2;
        let p = (bb.0 / 2.0, bb.1 / 2.0);
        vertices.push((-p.0, -p.1));
        vertices.push(p);
        if peripheries > 1 {
            let mut pp = p;
            for _ in 1..peripheries {
                pp.0 += GAP;
                pp.1 += GAP;
                vertices.push((-pp.0, -pp.1));
                vertices.push(pp);
            }
            bb.0 = 2.0 * pp.0;
            bb.1 = 2.0 * pp.1;
        }
        outline_bb = bb;
        if outp > peripheries {
            // C: `P.x += penwidth / 2` where P is the LAST ring point the
            // loop above produced — the OUTER periphery (shapes.c:2181-2191).
            // The outline lands at `sides * peripheries`, which is a slot
            // *inside* the array when `peripheries == 0`: C overwrites the
            // base pair there (shapes.c:287-291), and `poly_gencode`'s
            // "no boundary but filled" rule then draws that outline
            // (shapes.c:3012-3015) — so a zero-periphery node is a penwidth
            // larger, not smaller.
            let mut pp = vertices[vertices.len() - 1];
            pp.0 += penwidth / 2.0;
            pp.1 += penwidth / 2.0;
            let i = sides * peripheries;
            if i + 1 < vertices.len() {
                vertices[i] = (-pp.0, -pp.1);
                vertices[i + 1] = pp;
            } else {
                vertices.push((-pp.0, -pp.1));
                vertices.push(pp);
            }
            outline_bb.0 = 2.0 * pp.0;
            outline_bb.1 = 2.0 * pp.1;
        }
    } else {
        let mut sinx;
        let mut cosx;
        let mut xmax = 0.0f64;
        let mut ymax = 0.0f64;
        vertices = vec![(0.0, 0.0); outp * sides];
        if matches!(desc, PolyDesc::Star | PolyDesc::Cylinder) {
            // shapes.c:2215-2224 — the `poly_desc_t::vertex_gen` branch: the
            // generator fills the first `sides` slots (calloc'd beyond) and
            // hands back the (possibly aspect-corrected) bb; the minimum-
            // dimension/rescale/periphery code below is shared with the
            // regular walk, exactly as in C
            match desc {
                PolyDesc::Star => {
                    let mut b = bb;
                    let vs = star_vertices(&mut b);
                    vertices[..vs.len()].copy_from_slice(&vs);
                    bb = b;
                }
                PolyDesc::Cylinder => {
                    let vs = cylinder_vertices(bb);
                    vertices[..vs.len()].copy_from_slice(&vs);
                }
                PolyDesc::None => unreachable!("branch condition"),
            }
            xmax = bb.0 / 2.0;
            ymax = bb.1 / 2.0;
        } else {
        {
            let sectorangle = 2.0 * std::f64::consts::PI / sides as f64;
            let sidelength = (sectorangle / 2.0).sin();
            let skewdist = (distortion.abs() + skew.abs()).hypot(1.0);
            let gdistortion = distortion * SQRT2 / (sectorangle / 2.0).cos();
            let gskew = skew / 2.0;
            let angle = (sectorangle - std::f64::consts::PI) / 2.0;
            sinx = angle.sin();
            cosx = angle.cos();
            let mut r = (0.5 * cosx, 0.5 * sinx);
            let mut angle = angle + (std::f64::consts::PI - sectorangle) / 2.0;
            for i in 0..sides {
                // next regular vertex
                angle += sectorangle;
                sinx = angle.sin();
                cosx = angle.cos();
                r.0 += sidelength * cosx;
                r.1 += sidelength * sinx;

                // distort and skew
                let mut p = (r.0 * (skewdist + r.1 * gdistortion) + r.1 * gskew, r.1);

                // orient P.x,P.y
                // arith.h:49 — `RADIANS(deg) = (deg)/180.0 * M_PI`:
                // DIVIDE first (the multiply-first spelling is a
                // different double by 1 ULP on odd degrees)
                let alpha = orientation / 180.0 * std::f64::consts::PI + p.1.atan2(p.0);
                sinx = alpha.sin();
                cosx = alpha.cos();
                // shapes.c:2262 — `P.x = P.y = hypot(P.x, P.y)`: glibc's
                // correctly-rounded hypot, NOT the naive sqrt(x*x+y*y)
                // (a 1-ULP difference here flips fdp's inclusive
                // `overlap` test and re-seeds the whole layout)
                let h = p.0.hypot(p.1);
                p.0 = h * cosx;
                p.1 = h * sinx;

                // scale for label
                p.0 *= bb.0;
                p.1 *= bb.1;

                xmax = p.0.abs().max(xmax);
                ymax = p.1.abs().max(ymax);
                vertices[i] = p;
                if is_box {
                    // enforce exact symmetry of box
                    vertices[1] = (-p.0, p.1);
                    vertices[2] = (-p.0, -p.1);
                    vertices[3] = (p.0, -p.1);
                    break;
                }
            }
        }
        }

        // apply minimum dimensions
        xmax *= 2.0;
        ymax *= 2.0;
        bb.0 = width.max(xmax);
        bb.1 = height.max(ymax);
        outline_bb = bb;

        let scalex = bb.0 / xmax;
        let scaley = bb.1 / ymax;
        for i in 0..sides {
            let p = vertices[i];
            vertices[i] = (p.0 * scalex, p.1 * scaley);
        }

        if outp > 1 {
            // C's bisector walk (shapes.c:2291-2338).  §beta§ starts from the
            // first DISTINCT predecessor of §vertices[0]§ (scanning
            // backwards), and the "same point" test compares against the
            // PREVIOUS iteration's Q, not the array neighbour: a repeated
            // vertex keeps the offset its start point computed, which is how
            // the cylinder's repeated Bézier control points get their
            // periphery (shapes.c:2307-2313).
            let r0 = vertices[0];
            let mut q0 = r0;
            for j in 1..sides {
                q0 = vertices[(sides - j) % sides];
                if q0 != r0 {
                    break;
                }
            }
            let mut beta = (r0.1 - q0.1).atan2(r0.0 - q0.0);
            let mut qprev = q0;
            let mut cosx = 0.0f64;
            let mut sinx = 0.0f64;
            for i in 0..sides {
                let mut q = vertices[i];
                if q != qprev {
                    // the first vertex after Q that differs from it
                    let mut r = vertices[(i + 1) % sides];
                    for j in 1..sides {
                        r = vertices[(i + j) % sides];
                        if r != q {
                            break;
                        }
                    }
                    let alpha = beta;
                    beta = (r.1 - q.1).atan2(r.0 - q.0);
                    let gamma = (alpha + std::f64::consts::PI - beta) / 2.0;
                    let temp = GAP / gamma.sin();
                    sinx = (alpha - gamma).sin() * temp;
                    cosx = (alpha - gamma).cos() * temp;
                }
                qprev = q;
                for j in 1..peripheries {
                    q.0 += cosx;
                    q.1 += sinx;
                    vertices[i + j * sides] = q;
                }
                if outp > peripheries {
                    q.0 += cosx * penwidth / 2.0 / GAP;
                    q.1 += sinx * penwidth / 2.0 / GAP;
                    vertices[i + peripheries * sides] = q;
                }
            }
            for i in 0..sides {
                let p = vertices[i + (peripheries - 1) * sides];
                bb.0 = (2.0 * p.0.abs()).max(bb.0);
                bb.1 = (2.0 * p.1.abs()).max(bb.1);
                let q = vertices[i + (outp - 1) * sides];
                outline_bb.0 = (2.0 * q.0.abs()).max(outline_bb.0);
                outline_bb.1 = (2.0 * q.1.abs()).max(outline_bb.1);
            }
        }
    }

    // C's final store (shapes.c:2369-2381): the fixedshape arm fmaxes the
    // label dimension into BOTH the size and the outline pairs, in inches
    // (`ND_width = PS2INCH(fmax(dimen.x, bb.x))` vs the plain `PS2INCH(bb.x)`
    // elsewhere); the port keeps the pre-PS2INCH points values, which the
    // consumers round-trip through INCH2PS.
    let (final_bb, outline) = if fixedshape {
        (
            (dimen.0.max(bb.0), dimen.1.max(bb.1)),
            (dimen.0.max(outline_bb.0), dimen.1.max(outline_bb.1)),
        )
    } else {
        (bb, outline_bb)
    };
    let info = PolyInfo {
        regular,
        peripheries,
        sides,
        orientation,
        skew,
        distortion,
        vertices,
        fixedshape,
        final_width: final_bb.0 / POINTS_PER_INCH,
        final_height: final_bb.1 / POINTS_PER_INCH,
        outline,
    };
    (info, (space_x, space_y))
}

/// C: `userSize(n)` — the larger of the `width`/`height` attributes in points.
fn user_size(graph: &Graph, id: NodeId) -> f64 {
    let w = late_double_node(graph, id, "width", 0.0, MIN_NODE_WIDTH);
    let h = late_double_node(graph, id, "height", 0.0, MIN_NODE_HEIGHT);
    w.max(h) * POINTS_PER_INCH
}

// -------------------------------------------------------------- record shape

/// C: `field_t`.
#[derive(Default, Clone)]
pub struct Field {
    pub id: Option<String>,
    pub lp: Option<Box<TextLabel>>,
    pub size: (f64, f64),
    /// `b`: `(LL, UR)` relative to the node center.
    pub b: ((f64, f64), (f64, f64)),
    pub n_flds: usize,
    pub fld: Vec<Field>,
    pub lr: bool,
    pub sides: u8,
}

/// C: `record_init` — parse, size, resize, position.  Returns the node's
/// `(width_in, height_in)`, the parsed root field, and the `bad label
/// format` flag (shapes.c:3682's `agerrorf`, which the *layout* call sites
/// raise — the render side re-derives the same tree quietly and must not
/// print it a second time).
pub fn init_record(
    graph: &Graph,
    id: NodeId,
    label: &TextLabel,
    text: &str,
) -> (f64, f64, Field, bool) {
    let lr_top = !matches!(
        // C: `flip = !GD_realflip(agraphof(n))` (shapes.c:3672).  The *real*
        // rankdir is stored even by neato/nop (input.c:636-646), so a graph
        // with rankdir=LR/RL lays its top-level record fields out vertically
        // while everything else keeps the effective TB orientation.
        graph.attr(&[], AttrCat::Graph, "rankdir"),
        Some("LR") | Some("RL")
    );
    let mut root = Field::default();
    // shapes.c:3678-3685: on a parse failure C raises `agerrorf("bad label
    // format %s\n", ND_label(n)->text)` and retries the label as `\N`; the
    // run still emits the whole page and exits 1.  The diagnostic is returned
    // rather than raised here because the render side re-derives the field
    // tree (`rich`) and C's record_init ran only once.
    let bad_format = !parse_reclbl(graph, id, label, text, lr_top, true, &mut root);
    if bad_format {
        root = Field::default();
        parse_reclbl(graph, id, label, "\\N", lr_top, true, &mut root);
    }
    // C discards the returned dimen (`record_init`, shapes.c) — the sizes
    // land in the field tree's `size` slots
    size_reclbl(graph, id, &mut root);
    let width_in = late_double_node(graph, id, "width", DEFAULT_NODE_WIDTH, MIN_NODE_WIDTH);
    let height_in = late_double_node(graph, id, "height", DEFAULT_NODE_HEIGHT, MIN_NODE_HEIGHT);
    let fixed = mapbool(late_string_node(graph, id, "fixedsize", "false")); // N_fixed ("fixedsize", input.c:742)
    let mut sz = (width_in * POINTS_PER_INCH, height_in * POINTS_PER_INCH);
    if !fixed {
        sz.0 = root.size.0.max(sz.0);
        sz.1 = root.size.1.max(sz.1);
    }
    let nojustify = mapbool(late_string_node(graph, id, "nojustify", "false"));
    resize_reclbl(&mut root, sz, nojustify);
    pos_reclbl(&mut root, (-sz.0 / 2.0, sz.1 / 2.0), SIDE_ALL);
    (
        root.size.0 / POINTS_PER_INCH,
        (root.size.1 + 1.0) / POINTS_PER_INCH, // C's "+1" kluge
        root,
        bad_format,
    )
}

/// C: `parse_reclbl` — the record grammar.  One recursive call per `{…}` group
/// (a group lays its fields out in the direction opposite to its parent's).
fn parse_reclbl(
    graph: &Graph,
    id: NodeId,
    label: &TextLabel,
    s: &str,
    lr: bool,
    flag: bool,
    rv: &mut Field,
) -> bool {
    let html = label.html;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut text: Vec<u8> = Vec::new();
    let mut portb: Vec<u8> = Vec::new();
    let mut tmpport: Option<String> = None;
    const INTEXT: u8 = 1;
    const INPORT: u8 = 2;
    const HASTEXT: u8 = 4;
    const HASTABLE: u8 = 8;
    const HASPORT: u8 = 16;
    let mut mode: u8 = 0;
    let mut fi = 0usize;
    let mut ishardspace = false;
    rv.lr = lr;

    // a leaf is finished: attach the port and text
    macro_rules! close_leaf {
        ($last:expr) => {{
            if mode & INPORT != 0 {
                return false;
            }
            if mode & HASTABLE == 0 {
                rv.fld.push(Field::default());
                fi += 1;
            }
            if let Some(p) = tmpport.take() {
                rv.fld[fi - 1].id = Some(p);
            }
            if mode & (HASTEXT | HASTABLE) == 0 {
                mode |= HASTEXT;
                text.push(b' ');
            }
            if mode & HASTEXT != 0 {
                let mut end = text.len();
                if end > 1 && text[end - 1] == b' ' {
                    end -= 1;
                }
                let t = String::from_utf8_lossy(&text[..end]).to_string();
                let font = self::text::node_font(graph, id);
                // C: shapes.c:3444 — the *field* label goes through
                // `make_label(n, text, lbl->html, false, …)`, i.e. the node
                // object escapes and the entity fold apply here (the root
                // record label skipped them all), which is what makes
                // `label="x\Ty"` on a record render `xTy`.  `\L` reads the
                // record label already stored in ND_label (utils.c:441 runs
                // before record_init at :457): for a record that is the raw
                // string (labels.c:143-149 keeps it unsubstituted).
                // the field inherits the parent label's html bit
                // (shapes.c:3444), so an HTML label on a record shape draws
                // each field as HTML instead of as plain text
                let mut quiet = self::html::HtmlDiag::new(false);
                let lp = self::text::make_html_or_plain_label(
                    graph,
                    id,
                    &font,
                    &t,
                    html,
                    Some(&label.text),
                    &mut quiet,
                );
                rv.fld[fi - 1].lp = Some(Box::new(lp));
                rv.fld[fi - 1].lr = true;
                text.clear();
            }
            if $last {
                rv.n_flds = fi;
                return true;
            }
        }};
    }

    loop {
        let c = match bytes.get(i) {
            Some(&c) => c,
            None => {
                // shapes.c:3423: `(!*reclblp && !flag) || (mode & INPORT)`
                // is a syntax error — only the top-level call may end at EOF,
                // and never inside a `<port>`.  Without the `flag` guard an
                // unterminated group (`{a|b`) parses as if it had closed.
                if !flag || mode & INPORT != 0 {
                    return false;
                }
                close_leaf!(true);
                return true;
            }
        };
        if c < b' ' {
            // C ignores control characters
            i += 1;
            continue;
        }
        match c {
            b'<' => {
                if mode & (HASTABLE | HASPORT) != 0 {
                    return false;
                }
                if html {
                    // dotext
                    text.push(b'<');
                    i += 1;
                    continue;
                }
                mode |= HASPORT | INPORT;
                portb.clear();
                i += 1;
            }
            b'>' => {
                if html {
                    text.push(b'>');
                    i += 1;
                    continue;
                }
                if mode & INPORT == 0 {
                    return false;
                }
                let mut end = portb.len();
                if end > 1 && portb[end - 1] == b' ' {
                    end -= 1;
                }
                tmpport = Some(String::from_utf8_lossy(&portb[..end]).to_string());
                mode &= !INPORT;
                i += 1;
            }
            b'{' => {
                i += 1;
                if mode != 0 || i >= bytes.len() {
                    return false;
                }
                mode = HASTABLE;
                rv.fld.push(Field::default());
                let ok = parse_reclbl(
                    graph,
                    id,
                    label,
                    &s[i..],
                    !lr,
                    false,
                    rv.fld.last_mut().expect("field"),
                );
                if !ok {
                    return false;
                }
                i += rest_consumed(&s[i..]);
                fi += 1;
            }
            b'}' | b'|' => {
                close_leaf!(false);
                if c == b'}' {
                    rv.n_flds = fi;
                    return true;
                }
                mode = 0;
                i += 1;
            }
            b'\\' => {
                if let Some(&next) = bytes.get(i + 1) {
                    // C: `ISCTRL` (shapes.c:3329-3331) is exactly `{ } | < >`;
                    // a doubled backslash is *not* a control escape — both
                    // backslashes land in the field text, so the field label's
                    // own escape pass collapses them to one.
                    const ISCTRL: &[u8] = b"{}|<>";
                    if ISCTRL.contains(&next) {
                        // nothing: the escaped delimiter is copied by dotext
                    } else if next == b' ' && !html {
                        ishardspace = true;
                    } else {
                        text.push(b'\\');
                        mode |= INTEXT | HASTEXT;
                    }
                    i += 1;
                }
                // fall through to dotext with the current character
                if mode & HASTABLE != 0 && bytes.get(i) != Some(&b' ') {
                    return false;
                }
                if mode & (INTEXT | INPORT) == 0 && bytes.get(i) != Some(&b' ') {
                    mode |= INTEXT | HASTEXT;
                }
                if mode & INTEXT != 0 {
                    text.push(bytes[i]);
                } else if mode & INPORT != 0 {
                    portb.push(bytes[i]);
                }
                i += 1;
            }
            _ => {
                if mode & HASTABLE != 0 && c != b' ' {
                    return false;
                }
                if mode & (INTEXT | INPORT) == 0 && c != b' ' {
                    mode |= INTEXT | HASTEXT;
                }
                if mode & INTEXT != 0 {
                    let prev_space = text.last() == Some(&b' ');
                    if !(c == b' ' && !ishardspace && prev_space && !html) {
                        text.push(c);
                    }
                } else if mode & INPORT != 0 {
                    let prev_space = portb.last() == Some(&b' ') || portb.is_empty();
                    if !(c == b' ' && !ishardspace && prev_space) {
                        portb.push(c);
                    }
                }
                i += 1;
                // continuation bytes of a multi-byte character join the text
                while i < bytes.len() && (bytes[i] & 0xc0) == 0x80 {
                    text.push(bytes[i]);
                    i += 1;
                }
            }
        }
    }
}

/// How many bytes of `s` a recursive field parse consumes: up to and including
/// the matching `}`, else the whole string.
fn rest_consumed(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut depth = 1i32;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => i += 1,
        }
    }
    bytes.len()
}

/// C: `size_reclbl`.
fn size_reclbl(graph: &Graph, id: NodeId, f: &mut Field) -> (f64, f64) {
    if let Some(lp) = f.lp.as_mut() {
        let mut dimen = lp.dimen;
        if dimen.0 > 0.0 || dimen.1 > 0.0 {
            if let Some(m) = graph.node_attr(id, "margin") {
                if !m.is_empty() {
                    if let Some((mx, my)) = sscanf_margin(m) {
                        dimen.0 += 2.0 * mx * POINTS_PER_INCH;
                        dimen.1 += 2.0 * my * POINTS_PER_INCH;
                    } else {
                        pad(&mut dimen);
                    }
                } else {
                    pad(&mut dimen);
                }
            } else {
                pad(&mut dimen);
            }
        }
        f.size = dimen;
        dimen
    } else {
        let mut d = (0.0f64, 0.0f64);
        for i in 0..f.n_flds {
            let d0 = size_reclbl(graph, id, &mut f.fld[i]);
            if f.lr {
                d.0 += d0.0;
                d.1 = d.1.max(d0.1);
            } else {
                d.1 += d0.1;
                d.0 = d.0.max(d0.0);
            }
        }
        f.size = d;
        d
    }
}

/// C: `resize_reclbl` — distribute the extra space; the per-field increment is
/// `int`-truncated exactly like C (`amt = (int)((i+1)*inc) - (int)(i*inc)`),
/// which is why a record can stay narrower than the node that contains it.
fn resize_reclbl(f: &mut Field, sz: (f64, f64), nojustify: bool) {
    let d = (sz.0 - f.size.0, sz.1 - f.size.1);
    f.size = sz;
    if let Some(lp) = f.lp.as_mut()
        && !nojustify
    {
        lp.space.0 += d.0;
        lp.space.1 += d.1;
    }
    if f.n_flds > 0 {
        let inc = if f.lr {
            d.0 / f.n_flds as f64
        } else {
            d.1 / f.n_flds as f64
        };
        for i in 0..f.n_flds {
            let amt = (((i + 1) as f64 * inc) as i64 - (i as f64 * inc) as i64) as f64;
            let child_size = f.fld[i].size;
            let newsz = if f.lr {
                (child_size.0 + amt, sz.1)
            } else {
                (sz.0, child_size.1 + amt)
            };
            resize_reclbl(&mut f.fld[i], newsz, nojustify);
        }
    }
}

/// C: `pos_reclbl`.
fn pos_reclbl(f: &mut Field, mut ul: (f64, f64), sides: u8) {
    f.sides = sides;
    f.b = ((ul.0, ul.1 - f.size.1), (ul.0 + f.size.0, ul.1));
    let last = f.n_flds as i64 - 1;
    for i in 0..f.n_flds {
        let ii = i as i64;
        let mask: u8 = if sides != 0 {
            if f.lr {
                if ii == 0 {
                    if ii == last {
                        SIDE_ALL
                    } else {
                        SIDE_TOP | SIDE_BOTTOM | SIDE_LEFT
                    }
                } else if ii == last {
                    SIDE_TOP | SIDE_BOTTOM | SIDE_RIGHT
                } else {
                    SIDE_TOP | SIDE_BOTTOM
                }
            } else if ii == 0 {
                if ii == last {
                    SIDE_ALL
                } else {
                    SIDE_TOP | SIDE_RIGHT | SIDE_LEFT
                }
            } else if ii == last {
                SIDE_LEFT | SIDE_BOTTOM | SIDE_RIGHT
            } else {
                SIDE_LEFT | SIDE_RIGHT
            }
        } else {
            0
        };
        pos_reclbl(&mut f.fld[i], ul, sides & mask);
        if f.lr {
            ul.0 += f.fld[i].size.0;
        } else {
            ul.1 -= f.fld[i].size.1;
        }
    }
}

/// C: `polyBB` — the bounding box of the outermost periphery.
pub fn poly_bb(info: &PolyInfo) -> ((f64, f64), (f64, f64)) {
    let sides = info.sides;
    let peris = info.peripheries.max(1);
    let base = (peris - 1) * sides;
    let mut ll = vertices_at(info, base);
    let mut ur = ll;
    for i in 1..sides {
        let v = vertices_at(info, base + i);
        ll.0 = ll.0.min(v.0);
        ll.1 = ll.1.min(v.1);
        ur.0 = ur.0.max(v.0);
        ur.1 = ur.1.max(v.1);
    }
    (ll, ur)
}

fn vertices_at(info: &PolyInfo, i: usize) -> (f64, f64) {
    info.vertices.get(i).copied().unwrap_or((0.0, 0.0))
}

/// C: `record_inside` — the port box when given, else the root field's box,
/// grown by half the penwidth (`BETWEEN` is inclusive).  TB rankdir.
pub fn record_inside(
    root: &Field,
    bp: Option<((f64, f64), (f64, f64))>,
    penwidth: f64,
    p: (f64, f64),
) -> bool {
    record_inside_rankdir(root, bp, penwidth, p, 0)
}

/// C: `record_inside` (shapes.c:3762-3787) with the rankdir half: the point
/// is rotated into the node's unrotated frame first
/// (`p = ccwrotatepf(p, 90 * GD_rankdir(agraphof(n)))`, shapes.c:3771).
pub fn record_inside_rankdir(
    root: &Field,
    bp: Option<((f64, f64), (f64, f64))>,
    penwidth: f64,
    p: (f64, f64),
    rankdir: u8,
) -> bool {
    let p = ccwrotatepf(p, 90 * rankdir as i32);
    let (mut ll, mut ur) = bp.unwrap_or(root.b);
    let ext = penwidth / 2.0;
    ll.0 -= ext;
    ll.1 -= ext;
    ur.0 += ext;
    ur.1 += ext;
    ll.0 <= p.0 && p.0 <= ur.0 && ll.1 <= p.1 && p.1 <= ur.1
}

/// C: `poly_inside` — inside test for the shape's outline (rankdir TB).
pub fn poly_inside(
    info: &PolyInfo,
    node_dims: &NodeDims,
    bp: Option<&((f64, f64), (f64, f64))>,
    p: (f64, f64),
) -> bool {
    poly_inside_rankdir(info, node_dims, bp, p, 0)
}

/// C: `poly_inside` (shapes.c:2401-2534) with the rankdir half the M0
/// reduction dropped: `P = ccwrotatepf(p, 90 * GD_rankdir(agraphof(n)))`
/// (shapes.c:2416) and the `GD_flip` size branch (:2449-2453 — with the
/// flipped `ND_lw/rw/ht` the same unrotated width/height come out, so the
/// two branches agree semantically and the port keeps one).  `rankdir` is
/// C's `GD_rankdir2` low bits (0 TB / 1 LR / 2 BT / 3 RL); the M0 TB-only
/// callers pass 0, whose rotation is the identity — byte-identical to the
/// previous body.
pub fn poly_inside_rankdir(
    info: &PolyInfo,
    node_dims: &NodeDims,
    bp: Option<&((f64, f64), (f64, f64))>,
    p: (f64, f64),
    rankdir: u8,
) -> bool {
    // shapes.c:2416 — the point is rotated into the node's unrotated frame
    let p = ccwrotatepf(p, 90 * rankdir as i32);
    if let Some(bbox) = bp {
        return p.0 >= bbox.0.0 && p.0 <= bbox.1.0 && p.1 >= bbox.0.1 && p.1 <= bbox.1.1;
    }
    let sides = info.sides;
    // shapes.c:2434-2470 — the fixedshape branch sizes everything from the
    // drawn vertices' own box (polyBB), NOT the stored ND_* dims
    let (n_width, n_height, n_outline_width, n_outline_height, xsize, ysize) = if info.fixedshape {
        let peris = info.peripheries.max(1);
        let ring = &info.vertices[(peris - 1) * sides..peris * sides];
        let mut bb = (ring[0], ring[0]);
        for &v in &ring[1..] {
            bb.0.0 = bb.0.0.min(v.0);
            bb.0.1 = bb.0.1.min(v.1);
            bb.1.0 = bb.1.0.max(v.0);
            bb.1.1 = bb.1.1.max(v.1);
        }
        let w = bb.1.0 - bb.0.0;
        let h = bb.1.1 - bb.0.1;
        // the flip branch (shapes.c:2443-2453) with both dims from the box
        let (xsize, ysize) = if node_dims.flipped { (h, w) } else { (w, h) };
        (w, h, w, h, xsize, ysize)
    } else {
        let nw = node_dims.width * POINTS_PER_INCH;
        let nh = node_dims.height * POINTS_PER_INCH;
        let now_ = node_dims.outline_width * POINTS_PER_INCH;
        let noh = node_dims.outline_height * POINTS_PER_INCH;
        // shapes.c:2446-2454 — the flip branch reads the *flipped*
        // ND_lw/rw/ht, which unswaps back to the unrotated (width, height)
        let (xsize, ysize) = if node_dims.flipped {
            (node_dims.ht, node_dims.lw + node_dims.rw)
        } else {
            (node_dims.lw + node_dims.rw, node_dims.ht)
        };
        (nw, nh, now_, noh, xsize, ysize)
    };
    let scalex = if xsize != 0.0 { n_width / xsize } else { 0.0 };
    let scaley = if ysize != 0.0 { n_height / ysize } else { 0.0 };
    let box_urx = n_outline_width / 2.0;
    let box_ury = n_outline_height / 2.0;
    let penwidth = node_dims.penwidth;
    let outp = if info.peripheries >= 1 && penwidth > 0.0 {
        (info.peripheries + 1 - 1) * sides
    } else if info.peripheries < 1 {
        0
    } else {
        (info.peripheries - 1) * sides
    };

    let p = (p.0 * scalex, p.1 * scaley);
    if p.0.abs() > box_urx || p.1.abs() > box_ury {
        return false;
    }
    if sides <= 2 {
        return ((p.0 / box_urx).hypot(p.1 / box_ury)) < 1.0;
    }
    // point-in-polygon over the outermost periphery
    let o = (0.0, 0.0);
    for i in 0..sides {
        let q = vertices_at(info, i + outp);
        let r = vertices_at(info, (i + 1) % sides + outp);
        if same_side(p, o, q, r) && same_side(p, q, r, o) && same_side(p, r, o, q) {
            return true;
        }
    }
    false
}

/// C `ccwrotatepf` (geom.c:148-164) — the 0/90/180/270 counterclockwise
/// rotation of a point (`90 * GD_rankdir` at the inside tests).
pub fn ccwrotatepf(p: (f64, f64), ccwrot: i32) -> (f64, f64) {
    debug_assert!(
        ccwrot == 0 || ccwrot == 90 || ccwrot == 180 || ccwrot == 270,
        "geom.c:150 assert(ccwrot in (0, 90, 180, 270))"
    );
    match ccwrot {
        90 => (-p.1, p.0), // perp(p) (geomprocs.h:140-145)
        180 => (p.0, -p.1),
        270 => (p.1, p.0), // exch_xyf(p)
        _ => p,
    }
}

/// C: `same_side` — both points on the same side of the line L0,L1.
fn same_side(p0: (f64, f64), p1: (f64, f64), l0: (f64, f64), l1: (f64, f64)) -> bool {
    let a = -(l1.1 - l0.1);
    let b = l1.0 - l0.0;
    let c = a * l0.0 + b * l0.1;
    let s0 = a * p0.0 + b * p0.1 - c >= 0.0;
    let s1 = a * p1.0 + b * p1.1 - c >= 0.0;
    s0 == s1
}

/// `epsf_inside` (shapes.c:3992-4001): the box test on the node's
/// `ND_lw`/`ND_rw`/`ND_ht` — the epsf shape carries no polygon, so this
/// is its whole insidefn.
pub fn epsf_inside_rankdir(node_dims: &NodeDims, p: (f64, f64), rankdir: u8) -> bool {
    let p = ccwrotatepf(p, 90 * rankdir as i32);
    let x2 = node_dims.ht / 2.0;
    p.1 >= -x2 && p.1 <= x2 && p.0 >= -node_dims.lw && p.0 <= node_dims.rw
}

/// The node measurements `poly_inside` reads off the node record.
#[derive(Clone, Copy, Debug)]
pub struct NodeDims {
    pub width: f64,
    pub height: f64,
    pub outline_width: f64,
    pub outline_height: f64,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub penwidth: f64,
    /// `GD_flip(agraphof(n))` at the measurement point — `gv_nodesize` ran
    /// flipped, so `ND_lw+rw`/`ND_ht` are the swapped pair and
    /// `poly_inside`'s size branch reads them unswapped (shapes.c:2449-2453).
    /// T6b: false keeps the M0 TB construction byte-identical.
    pub flipped: bool,
}

// ----------------------------------------------------------------------- ports

/// C: `port` reduced to what layout and rendering read.  The four fields the
/// dot phases write but nothing read before T6 (`theta` types.h:64,
/// `constrained` :70, `order` :73 — sameport.c:151 writes it, mincross's
/// `VAL` :1611 reads it — and `name` :78) are carried since T6 so the
/// records round-trip; the T4 coherent-zero stand-ins (`mincross.rs`'s
/// `port_order`/`Mcc::has_port`) flip loud at the sameport integration.
#[derive(Clone)]
pub struct Port {
    /// `p`: relative to the node center.
    pub p: (f64, f64),
    /// `theta` (types.h:64): slope in radians.
    pub theta: f64,
    /// `bp`: the port's box (record/HTML fields), node relative.
    pub bp: Option<((f64, f64), (f64, f64))>,
    pub side: u8,
    pub clip: bool,
    pub defined: bool,
    /// `dyna`: the compass was `_`, so `resolvePort` picks the side closest to
    /// the other endpoint at spline time.
    pub dyna: bool,
    /// `constrained` (types.h:70): theta takes part in ranking.
    pub constrained: bool,
    /// `order` (types.h:73 `unsigned char`): the mincross traversal order.
    pub order: u8,
    /// `name` (types.h:78): the port name when explicitly given.
    pub name: Option<String>,
}

impl Port {
    /// C: `static port Center = {.theta = -1, .clip = true}`.
    pub fn center() -> Port {
        Port {
            p: (0.0, 0.0),
            theta: -1.0,
            bp: None,
            side: 0,
            clip: true,
            defined: false,
            dyna: false,
            constrained: false,
            order: 0,
            name: None,
        }
    }
}

/// C: `invflip_side` (shapes.c:2548-2602) — the exact single-value switch: a
/// *combined* side mask hits `default` and comes back unchanged.
pub fn invflip_side(side: u8, rankdir: u8) -> u8 {
    match rankdir {
        1 => match side {
            // RANKDIR_LR
            SIDE_TOP => SIDE_RIGHT,
            SIDE_BOTTOM => SIDE_LEFT,
            SIDE_LEFT => SIDE_TOP,
            SIDE_RIGHT => SIDE_BOTTOM,
            _ => side,
        },
        3 => match side {
            // RANKDIR_RL
            SIDE_TOP => SIDE_RIGHT,
            SIDE_BOTTOM => SIDE_LEFT,
            SIDE_LEFT => SIDE_BOTTOM,
            SIDE_RIGHT => SIDE_TOP,
            _ => side,
        },
        2 => match side {
            // RANKDIR_BT
            SIDE_TOP => SIDE_BOTTOM,
            SIDE_BOTTOM => SIDE_TOP,
            _ => side,
        },
        _ => side,
    }
}

const FRAC_PI_4: f64 = std::f64::consts::FRAC_PI_4;
const FRAC_PI_2: f64 = std::f64::consts::FRAC_PI_2;

/// C: `invflip_angle` (shapes.c:2606-2642) — the exact-value switch; any
/// other angle comes back unchanged.
pub fn invflip_angle(mut angle: f64, rankdir: u8) -> f64 {
    match rankdir {
        1 => angle -= FRAC_PI_2, // RANKDIR_LR
        2 => angle *= -1.0,      // RANKDIR_BT
        3 => {
            // RANKDIR_RL: the exact-value mapping (shapes.c:2620-2634)
            angle = if angle == std::f64::consts::PI {
                -0.5 * std::f64::consts::PI
            } else if angle == std::f64::consts::PI * 0.75 {
                -0.25 * std::f64::consts::PI
            } else if angle == FRAC_PI_2 {
                0.0
            } else if angle == 0.0 {
                FRAC_PI_2
            } else if angle == std::f64::consts::PI * -0.25 {
                std::f64::consts::PI * 0.75
            } else if angle == std::f64::consts::PI * -0.5 {
                std::f64::consts::PI
            } else {
                angle
            };
        }
        _ => {}
    }
    angle
}

/// C: `cwrotatepf` (geom.c) — the clockwise twin of [`ccwrotatepf`].
fn cwrotatepf(p: Pt, ccwrot: i32) -> Pt {
    match ccwrot {
        90 => (p.1, -p.0),
        180 => (p.0, -p.1),
        // geom.c:156-158 — C's 270 arm is `exch_xyf(p)`, i.e. (y, x), not the
        // mathematical (-y, x).  Mirror it exactly.
        270 => (p.1, p.0),
        _ => p,
    }
}

/// C: `compassPort` (shapes.c:2698-2877) — attach the compass point and
/// finish-initialize the whole `port` record.  `bp` is the port box (a record
/// field or an HTML cell) when given, `node_box` the flip-adjusted node box
/// compassPort builds when it is not (`GD_flip`'s swap of `ND_ht`/`ND_lw`/
/// `ND_rw`, shapes.c:2724-2731 — the caller applies it).  `ictxt` is the
/// shape's inside test for the ray form (`None` = C's NULL, the IS_BOX /
/// record / HTML rectangular case, which keeps the exact box coordinate);
/// `rankdir` is C's `GD_rankdir(agraphof(n))`, which rotates the answer and
/// invflips the side/angle at the tail (shapes.c:2857-2861).
/// Returns the port and whether the compass spelling was unrecognized (C's
/// `rv = 1`, which the port functions turn into `unrecognized()`).
pub fn compass_port(
    bp: Option<((f64, f64), (f64, f64))>,
    node_box: ((f64, f64), (f64, f64)),
    compass: &str,
    sides: u8,
    ictxt: Option<&dyn Fn(Pt) -> bool>,
    rankdir: u8,
) -> (Port, bool) {
    let (b, mut p, mut defined) = match bp {
        Some(b) => (b, ((b.0.0 + b.1.0) / 2.0, (b.0.1 + b.1.1) / 2.0), true),
        None => (node_box, (0.0, 0.0), false),
    };
    let ctr = p;
    // C: `maxv = fmax(b.UR.x, b.UR.y) * 4` — the ray target for the
    // inside-function form of the compass point (shapes.c:2721-2722)
    let maxv = b.1.0.max(b.1.1) * 4.0;
    let mut theta = 0.0f64;
    let mut constrain = false;
    let mut side = 0u8;
    let mut clip = true;
    let mut unrecognized = false;
    let mut dyna = false;
    let rd = 90 * rankdir as i32;

    // C: `compassPoint` (shapes.c:2650-2672) — the straight ray from the
    // center toward the rotated target, bisected against the shape's inside
    // test in the node's unrotated frame, the answer rotated back.
    // `ictxt == None` (IS_BOX shapes, shapes.c:2901-2908) keeps the exact box
    // coordinate `fallback`.
    let compass_point = |ictxt: Option<&dyn Fn(Pt) -> bool>, ray: Pt, fallback: Pt| -> Pt {
        match ictxt {
            Some(inside) => {
                let ray = if rankdir != 0 {
                    cwrotatepf(ray, rd)
                } else {
                    ray
                };
                let mut curve = [(0.0, 0.0), (0.0, 0.0), ray, ray];
                self::bezier::bezier_clip(inside, &mut curve, true);
                let mut hit = curve[0];
                if rankdir != 0 {
                    hit = ccwrotatepf(hit, rd);
                }
                hit
            }
            None => fallback,
        }
    };

    let cs = compass.as_bytes();
    if !cs.is_empty() {
        let mut k = 0usize;
        match cs[k] {
            b'e' => {
                k += 1;
                if k < cs.len() {
                    unrecognized = true;
                } else {
                    p = compass_point(ictxt, (maxv, ctr.1), (b.1.0, p.1));
                    theta = 0.0;
                    constrain = true;
                    defined = true;
                    clip = false;
                    side = sides & SIDE_RIGHT;
                }
            }
            b's' => {
                k += 1;
                p.1 = b.0.1;
                constrain = true;
                clip = false;
                match cs.get(k) {
                    None => {
                        theta = -FRAC_PI_2;
                        p = compass_point(ictxt, (ctr.0, -maxv), (ctr.0, p.1));
                        defined = true;
                        side = sides & SIDE_BOTTOM;
                    }
                    Some(b'e') => {
                        theta = -FRAC_PI_4;
                        p = compass_point(ictxt, (maxv, -maxv), (b.1.0, p.1));
                        defined = true;
                        side = sides & (SIDE_BOTTOM | SIDE_RIGHT);
                    }
                    Some(b'w') => {
                        theta = -0.75 * std::f64::consts::PI;
                        p = compass_point(ictxt, (-maxv, -maxv), (b.0.0, p.1));
                        defined = true;
                        side = sides & (SIDE_BOTTOM | SIDE_LEFT);
                    }
                    _ => {
                        p.1 = ctr.1;
                        constrain = false;
                        clip = true;
                        unrecognized = true;
                    }
                }
            }
            b'w' => {
                k += 1;
                if k < cs.len() {
                    unrecognized = true;
                } else {
                    p = compass_point(ictxt, (-maxv, ctr.1), (b.0.0, p.1));
                    theta = std::f64::consts::PI;
                    constrain = true;
                    defined = true;
                    clip = false;
                    side = sides & SIDE_LEFT;
                }
            }
            b'n' => {
                k += 1;
                p.1 = b.1.1;
                constrain = true;
                clip = false;
                match cs.get(k) {
                    None => {
                        theta = FRAC_PI_2;
                        p = compass_point(ictxt, (ctr.0, maxv), (ctr.0, p.1));
                        defined = true;
                        side = sides & SIDE_TOP;
                    }
                    Some(b'e') => {
                        theta = FRAC_PI_4;
                        p = compass_point(ictxt, (maxv, maxv), (b.1.0, p.1));
                        defined = true;
                        side = sides & (SIDE_TOP | SIDE_RIGHT);
                    }
                    Some(b'w') => {
                        theta = 0.75 * std::f64::consts::PI;
                        p = compass_point(ictxt, (-maxv, maxv), (b.0.0, p.1));
                        defined = true;
                        side = sides & (SIDE_TOP | SIDE_LEFT);
                    }
                    _ => {
                        p.1 = ctr.1;
                        constrain = false;
                        clip = true;
                        unrecognized = true;
                    }
                }
            }
            b'_' => {
                dyna = true;
                side = sides;
            }
            b'c' => {}
            _ => unrecognized = true,
        }
    }
    // shapes.c:2857-2876 — the rankdir tail and the record finish
    let p = cwrotatepf(p, rd);
    let side = if dyna { side } else { invflip_side(side, rankdir) };
    let theta = invflip_angle(theta, rankdir);
    let order: u8 = if p.0 == 0.0 && p.1 == 0.0 {
        MC_SCALE as u8 / 2
    } else {
        // compute angle with 0 at north pole, increasing CCW
        let mut angle = p.1.atan2(p.0) + 1.5 * std::f64::consts::PI;
        if angle >= 2.0 * std::f64::consts::PI {
            angle -= 2.0 * std::f64::consts::PI;
        }
        (MC_SCALE * angle / (2.0 * std::f64::consts::PI)) as i32 as u8
    };
    let mut port = Port {
        p,
        theta,
        bp,
        side,
        clip,
        defined,
        dyna,
        constrained: constrain,
        order,
        name: None,
    };
    if unrecognized {
        // C: `rv = 1` keeps p at the center with clip restored
        port.p = ctr;
        port.clip = true;
    }
    (port, unrecognized)
}

/// const.h:99 — `MC_SCALE` ("for mincross"), the `port.order` scale
/// (`compassPort`'s arithmetic, shapes.c:2871).
pub const MC_SCALE: f64 = 256.0;

/// C: `record_port` (shapes.c:3732-3756).  A portname that is not a field id
/// is *not* a dyna port: C re-runs `compassPort` on the whole record box with
/// the **portname** as the compass spelling (shapes.c:3751-3753), so a bare
/// compass (`n`, `ne`, junk, …) lands on the record box's own compass point —
/// and `rv = 1` there is what fires `unrecognized()` (shapes.c:362-365).
pub fn record_port(
    root: &Field,
    portname: &str,
    compass: Option<&str>,
    rankdir: u8,
) -> (Port, bool) {
    if portname.is_empty() {
        return (Port::center(), false);
    }
    let sides = SIDE_ALL;
    match map_rec_port(root, portname) {
        Some(subf) => compass_port(
            Some(subf.b),
            ((0.0, 0.0), (0.0, 0.0)),
            compass.unwrap_or("_"),
            subf.sides,
            None,
            rankdir,
        ),
        None => compass_port(
            Some(root.b),
            ((0.0, 0.0), (0.0, 0.0)),
            portname,
            sides,
            None,
            rankdir,
        ),
    }
}

/// C: `chkPort` (utils.c:487-505) — split the raw `tailport`/`headport`
/// attribute at the **first** colon.  Returns `(portname, compass, name)`:
/// `portname` is what the shape's port function aims with (and what
/// `unrecognized()` prints); `compass` is the post-colon part (`None` when
/// there is no colon); `name` is the port's `name` field — the post-colon
/// part when a colon was present, else the whole attribute — which is what
/// the svg edge `<title>`'s `\E` substitution prints (`has_tp` only when it
/// is non-empty, labels.c:316-320).
pub fn chk_port(value: &str) -> (&str, Option<&str>, &str) {
    match value.find(':') {
        Some(pos) => {
            let rest = &value[pos + 1..];
            (&value[..pos], Some(rest), rest)
        }
        None => (value, None, value),
    }
}

/// C `chkPort(ND_shape(n)->fns->portfn, n, s)`'s value half
/// (`portfn(n, portname, compass)`, shapes.c:2697ff) shared by every
/// engine's `common_init_edge`: the record parse for `record` shapes, the
/// `htmlPort` branch for an HTML-like table label, otherwise the IS_BOX /
/// insidefn ray-cast on the re-derived polygon.  The caller supplies the
/// node's live facts (`ND_rankdir2`/`GD_flip`, the `gv_nodesize` pair, the
/// shape init's products) — the same table dot's `dot_init_node` built and
/// osage's `common_init_node` builds (the `sameport::node_inside_fn`
/// precedent: re-derived from the same attributes, never re-measured from
/// another phase's state).
///
/// Returns the `port` WITHOUT `chkPort`'s `pt.name` write (utils.c:493-503
/// names the port from the attribute text after the caller's own split).
pub fn resolve_node_port(
    g: &crate::cgraph::model::Graph,
    id: crate::cgraph::model::NodeId,
    raw: &str,
    rankdir: u8,
    flip: bool,
    lw: f64,
    rw: f64,
    ht: f64,
    shape_field: Option<&Field>,
    label: Option<&TextLabel>,
) -> Port {
    let (portname, compass, _name) = chk_port(raw);
    // compassPort's `bp == NULL` box (shapes.c:2724-2731): C uses ND_lw on
    // BOTH sides — unflipped `b.UR.x = ND_lw(n); b.LL.x = -b.UR.x;`, flipped
    // the same on y — NOT ND_rw, even though the node spans -lw..+rw.
    let _ = rw;
    let node_box = if flip {
        ((-ht / 2.0, -lw), (ht / 2.0, lw))
    } else {
        ((-lw, -ht / 2.0), (lw, ht / 2.0))
    };
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    if bind_shape(&shape_name).is_none() {
        // record_fns.portfn = record_port — the field parse the node init
        // stored (ND_shape_info(n))
        let root = shape_field.cloned().unwrap_or_default();
        return record_port(&root, portname, compass, rankdir).0;
    }
    // poly_port's htmlPort branch (shapes.c:2892): an HTML-like *table* label
    let raw_label = g.node_attr(id, "label").unwrap_or("");
    let is_html = g.node(id).attrs.is_html("label") && !raw_label.is_empty();
    // the poly family's compass branch (shapes.c:2900-2917): IS_BOX(n) takes
    // the exact box corner, everything else aims with the shape's insidefn —
    // re-derived from the same attributes the node init sized the shape with.
    // Built before the html branch: a portname htmlPort does not find falls
    // to it (shapes.c:2901-2917).
    let is_box = matches!(shape_name.as_str(), "box" | "rect" | "rectangle");
    let label = label.cloned().unwrap_or_default();
    let penwidth = text::late_double_node(g, id, "penwidth", DEFAULT_NODE_PENWIDTH, 0.0);
    let width = text::late_double_node(g, id, "width", DEFAULT_NODE_WIDTH, MIN_NODE_WIDTH);
    let height = text::late_double_node(g, id, "height", DEFAULT_NODE_HEIGHT, MIN_NODE_HEIGHT);
    let bind = bind_shape(&shape_name);
    if matches!(bind, Some(ShapeBind::GeometryOnly("point", _, _))) {
        // point_fns.insidefn = point_inside (shapes.c:255)
        let info = point_init(g, id);
        let pw = node_penwidth(g, id);
        let inside = move |p: Pt| point_inside(&info, pw, rankdir, p);
        let ports = ShapePorts::Poly { is_box, inside: &inside };
        return ports.port(portname, compass, node_box, rankdir);
    }
    let (info, desc): (PolyInfo, PolyDesc) = match bind {
        Some(ShapeBind::GeometryOnly("star", t, d)) => {
            let (info, _s) = poly_init_desc_quiet(g, id, &t, d, &label, width, height);
            (info, d)
        }
        Some(ShapeBind::GeometryOnly("cylinder", t, d)) => {
            let (info, _s) = poly_init_desc_quiet(g, id, &t, d, &label, width, height);
            (info, d)
        }
        Some(ShapeBind::GeometryOnly("point", _, _)) => unreachable!("handled above"),
        Some(ShapeBind::Matched(_b, t)) => {
            let (info, _s) = poly_init_quiet(g, id, &t, &label, width, height);
            (info, PolyDesc::None)
        }
        // user_shape binds Shapes[0]; the render-side boundary owns the rest
        _ => {
            let (info, _s) = poly_init_quiet(g, id, &bind_box_template(), &label, width, height);
            (info, PolyDesc::None)
        }
    };
    let dims = NodeDims {
        width: info.final_width,
        height: info.final_height,
        outline_width: info.outline.0 / POINTS_PER_INCH,
        outline_height: info.outline.1 / POINTS_PER_INCH,
        lw,
        rw,
        ht,
        penwidth,
        flipped: flip,
    };
    // star_fns.insidefn = star_inside (shapes.c:279); cylinder_fns use
    // poly_inside (shapes.c:287).  One boxed predicate keeps the two arms in
    // one type.
    let inside: Box<dyn Fn(Pt) -> bool> = match desc {
        PolyDesc::Star => {
            let pw = node_penwidth(g, id);
            Box::new(move |p: Pt| star_inside(&info, pw, rankdir, p))
        }
        _ => {
            let dims_ref = &dims;
            Box::new(move |p: Pt| poly_inside_rankdir(&info, dims_ref, None, p, rankdir))
        }
    };
    let inside = &*inside;
    if is_html && let Some(html::Label::Tbl(tbl)) = label.html_label.as_ref() {
        let ports = ShapePorts::HtmlTable { tbl, is_box, inside };
        return ports.port(portname, compass, node_box, rankdir);
    }
    let ports = ShapePorts::Poly { is_box, inside };
    ports.port(portname, compass, node_box, rankdir)
}

/// C: `compassPort`'s `rv` (shapes.c:2697-2869) for a compass *spelling* —
/// the port functions report `rv = 1` exactly when this is true, which is
/// what fires `unrecognized()` (shapes.c:362-365).  The switch runs on the
/// first byte only: a trailing byte after `e`/`w` errors, after `n`/`s` any
/// byte other than `e`/`w` errors, and `_`/`c` never look at what follows
/// (probed: `nex` aims north-east silently, `nfoo`/`nn` warn and fall back to
/// the center, `cn` and `_x` are silently accepted).
pub fn compass_unrecognized(compass: &str) -> bool {
    let cs = compass.as_bytes();
    match cs.first() {
        None => false, // empty compass: the switch is skipped
        Some(b'e') | Some(b'w') => cs.len() != 1,
        Some(b'n') | Some(b's') => match cs.get(1) {
            None | Some(b'e') | Some(b'w') => false,
            Some(_) => true,
        },
        Some(b'_') | Some(b'c') => false,
        Some(_) => true,
    }
}

/// C: `unrecognized()` (shapes.c:362-365) — the per-endpoint stderr line,
/// without the `Warning: ` prefix or trailing newline the printer adds.
fn unrecognized_text(node_name: &str, portname: &str) -> String {
    let mut text = String::with_capacity(node_name.len() + portname.len() + 16);
    text.push_str("node ");
    text.push_str(node_name);
    text.push_str(", port ");
    text.push_str(portname);
    text.push_str(" unrecognized");
    text
}

/// C: `record_port`/`poly_port`'s other warning (shapes.c:3747-3750 and
/// 2893-2896) — a *recognized* port (record field, HTML cell) whose compass
/// part `compassPort` rejects: the port still lands on the box center. The
/// message text only, like [`unrecognized_text`].
fn compass_point_text(node_name: &str, portname: &str, compass: &str) -> String {
    let mut text = String::with_capacity(node_name.len() + portname.len() + compass.len() + 40);
    text.push_str("node ");
    text.push_str(node_name);
    text.push_str(", port ");
    text.push_str(portname);
    text.push_str(", unrecognized compass point '");
    text.push_str(compass);
    text.push_str("' - ignored");
    text
}

/// What a node's `portfn` does with a `chkPort` split, cached per node:
/// `poly_port`'s `html_port` branch (shapes.c:2889-2891 — an HTML-like
/// *table* label whose `PORT` id names the port), `poly_port`'s
/// compass-spelling branch, or `record_port`'s field tree
/// (shapes.c:3743-3755).
enum PortIds {
    /// an HTML-like table label: a `PORT` id on the table or any cell
    /// (`None`: not a table, or not parseable — `html_port` returns NULL and
    /// `poly_port` falls to the compass branch, shapes.c:2889-2917)
    HtmlTable(Option<Box<self::html::Tbl>>),
    /// every other non-record shape: the portname is the compass spelling
    Compass,
    /// a record: the portname must be one of the parsed field ids
    Record(Box<Field>),
}

/// The per-port outcome of the shape's `portfn` + `compassPort`'s `rv`.
enum Verdict {
    Silent,
    /// `unrecognized()` (shapes.c:362-365)
    Unrecognized,
    /// the found-port compass warning (shapes.c:2893-2896 / 3747-3750)
    CompassPoint,
}

impl PortIds {
    /// C: the `portfn`'s outcome for `chkPort`'s `(portname, compass)`.
    /// `compass` arrives as `chkPort`'s post-colon part; C defaults a missing
    /// one to `"_"` before `compassPort` sees it (shapes.c:2886-2887, 3739).
    fn check(&self, portname: &str, compass: &str) -> Verdict {
        let compass_bad = compass_unrecognized(compass);
        let spelling_bad = compass_unrecognized(portname);
        match self {
            PortIds::Compass | PortIds::HtmlTable(None) => {
                if spelling_bad {
                    Verdict::Unrecognized
                } else {
                    Verdict::Silent
                }
            }
            PortIds::Record(tree) => {
                if map_rec_port(tree, portname).is_some() {
                    if compass_bad {
                        Verdict::CompassPoint
                    } else {
                        Verdict::Silent
                    }
                } else if spelling_bad {
                    Verdict::Unrecognized
                } else {
                    Verdict::Silent
                }
            }
            PortIds::HtmlTable(Some(tbl)) => {
                if self::html::has_port_id(tbl, portname) {
                    if compass_bad {
                        Verdict::CompassPoint
                    } else {
                        Verdict::Silent
                    }
                } else if spelling_bad {
                    Verdict::Unrecognized
                } else {
                    Verdict::Silent
                }
            }
        }
    }
}

fn port_ids_of(graph: &Graph, id: NodeId) -> PortIds {
    let shape_name = late_nnstring_node(graph, id, "shape", "ellipse");
    if bind_shape(&shape_name).is_none() {
        return PortIds::Record(Box::new(record_field_tree(graph, id)));
    }
    // `poly_port`'s first branch needs an HTML-like label
    let raw_label = graph.node_attr(id, "label").unwrap_or("");
    if graph.node(id).attrs.is_html("label") && !raw_label.is_empty() {
        // C reads the ALREADY-PARSED tree here (`html_port` on ND_shape_info,
        // shapes.c:4346+); the port re-parses because the tree is not kept in
        // the model, so this pass must stay silent — the engine's label parse
        // printed the diagnostics (T8: the loud/silent split).
        let mut quiet = self::html::HtmlDiag::new(false);
        return PortIds::HtmlTable(
            self::html::parse(raw_label, self::html::charset_to_str(graph), &mut quiet)
                .and_then(|label| match label {
                    self::html::Label::Tbl(tbl) => Some(tbl),
                    self::html::Label::Txt(_) => None,
                    // a whole-label `<IMG …>` has no C production; the label
                    // parse would have failed before any port ran
                    self::html::Label::Img(_) => None,
                }),
        );
    }
    PortIds::Compass
}

/// The port warnings of `common_init_edge` (utils.c:551-567): per edge, the
/// tail's `chkPort` runs before the head's, and each rejected spelling draws
/// one of C's two diagnostics —
/// `unrecognized()` (shapes.c:362-365): `node <n>, port <p> unrecognized`,
/// or, when the portname *was* recognized (record field, HTML cell) but its
/// compass part was not (shapes.c:2893-2896 / 3747-3750),
/// `node <n>, port <p>, unrecognized compass point '<c>' - ignored`.
/// C runs this during graph initialization — `neato_init_node_edge`'s
/// per-tail out-edge walk (neatoinit.c:142-145), *after* every node's
/// `user_pos` and *before* `init_nop`'s position check — so the warnings
/// interleave with the layout diagnostics in that exact order; the renderers,
/// which run after the layout, would print them too late.  Called from the
/// layout driver, which either prints them right away (a run whose layout
/// succeeds — nothing precedes them) or hands them to the CLI with the nop
/// failure, whose `user_pos` errors must come first (see
/// `gvc::LayoutFailure::Nop`).
pub fn warn_unrecognized_ports(graph: &Graph) {
    for text in collect_unrecognized_ports(graph) {
        // C's formats end in `\n` (shapes.c:364, 2894-2896, 3747-3750); the
        // collector stores the bare text for the nop-failure path, which
        // re-prefixes through the CLI's writer, so the newline is added here.
        crate::common::warn_stderr(&format!("{text}\n"));
    }
}

/// `agfstout`/`agnxtout`'s walk order (edge.c:388-402): per tail in
/// creation order, out-edges by `(head AGSEQ, edge AGSEQ)`.  This is the
/// order `common_init_edge` runs in, so a caller that must interleave its
/// per-edge diagnostics with the port warnings walks with it.
pub(crate) fn out_edge_walk(graph: &Graph) -> Vec<usize> {
    // `agfstout`/`agnxtout`: per tail, ascending (head AGSEQ, edge AGSEQ)
    let node_len = graph.iter_nodes().count();
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); node_len];
    for (i, e) in graph.edges.iter().enumerate() {
        out_edges[e.tail].push(i);
    }
    for list in out_edges.iter_mut() {
        list.sort_by_key(|&i| (graph.edges[i].head, i));
    }
    out_edges.into_iter().flatten().collect()
}

/// The `portfn` recognition cache one walk keeps: C resolves the node's
/// port function per `chkPort` call; the port re-derives the node's
/// `PortIds` on first use (shapes.c:362's `unrecognized()` needs the same
/// decision).  [`collect_unrecognized_ports`] is the whole-graph driver;
/// `nodeinit::init_edges` drives [`Self::edge`] per edge so the warnings
/// keep C's per-edge interleave with the label records.
pub(crate) struct PortWalk {
    ids: Vec<Option<PortIds>>,
}

impl PortWalk {
    pub(crate) fn new(graph: &Graph) -> Self {
        PortWalk {
            ids: (0..graph.iter_nodes().count()).map(|_| None).collect(),
        }
    }

    /// `chkPort`'s diagnostics for ONE edge: the tail's before the head's
    /// (utils.c:556/:564), bare text (no prefix, no trailing newline).
    pub(crate) fn edge(&mut self, graph: &Graph, edge: usize) -> Vec<String> {
        let mut out = Vec::new();
        let e = &graph.edges[edge];
        for (attr, other) in [("tailport", e.tail), ("headport", e.head)] {
            let raw = e.attrs.get(attr).unwrap_or("");
            let (portname, compass, _) = chk_port(raw);
            if portname.is_empty() {
                continue;
            }
            if self.ids[other].is_none() {
                self.ids[other] = Some(port_ids_of(graph, other));
            }
            let compass = compass.unwrap_or("_");
            let node_name = &graph.node(other).name;
            match self.ids[other].as_ref().expect("cached").check(portname, compass) {
                Verdict::Silent => {}
                Verdict::Unrecognized => out.push(unrecognized_text(node_name, portname)),
                Verdict::CompassPoint => {
                    out.push(compass_point_text(node_name, portname, compass));
                }
            }
        }
        out
    }
}

/// [`warn_unrecognized_ports`] without the printing: the messages in order,
/// without the `Warning: ` prefix or trailing newline (the CLI re-prefixed
/// them through its P13 stderr writer when a nop failure defers them).
pub(crate) fn collect_unrecognized_ports(graph: &Graph) -> Vec<String> {
    let mut walk = PortWalk::new(graph);
    let mut out = Vec::new();
    for i in out_edge_walk(graph) {
        out.extend(walk.edge(graph, i));
    }
    out
}

/// C: `record_init`'s parse without the sizing — the field-id tree
/// `map_rec_port` searches (shapes.c:3658-3679).
fn record_field_tree(graph: &Graph, id: NodeId) -> Field {
    let raw_label = graph.node_attr(id, "label").unwrap_or("");
    let is_html = graph.node(id).attrs.is_html("label") && !raw_label.is_empty();
    let label = self::text::TextLabel {
        html: is_html,
        ..self::text::TextLabel::default()
    };
    let mut root = Field::default();
    if !parse_reclbl(graph, id, &label, raw_label, true, true, &mut root) {
        root = Field::default();
        parse_reclbl(graph, id, &label, "\\N", true, true, &mut root);
    }
    root
}

/// C: `poly_port` for the polygonal shapes (no HTML label ports here).
/// `ictxt` is the shape's inside test — `IS_BOX` shapes pass `None` and get
/// the exact box corner, everything else aims with the ray clip
/// (shapes.c:2901-2917).
pub fn poly_port(
    node_box: ((f64, f64), (f64, f64)),
    portname: &str,
    ictxt: Option<&dyn Fn(Pt) -> bool>,
    rankdir: u8,
) -> (Port, bool) {
    if portname.is_empty() {
        return (Port::center(), false);
    }
    let sides = SIDE_ALL;
    compass_port(None, node_box, portname, sides, ictxt, rankdir)
}

/// C `cvtPt` (shapes.c:4223-4246) — the working-frame point in the real
/// (rankdir-adjusted) frame.
fn cvt_pt(p: Pt, rankdir: u8) -> Pt {
    match rankdir {
        1 => (-p.1, p.0), // LR: q.y = p.x; q.x = -p.y
        2 => (p.0, -p.1), // BT
        3 => (p.1, p.0),  // RL: q.y = p.x; q.x = p.y
        _ => p,
    }
}

/// C: `closestSide` (rankdir TB) — the exposed side of the port box whose
/// midpoint is closest to the other endpoint.  `None` means "use the center".
pub fn closest_side(
    n_coord: Pt,
    other_coord: Pt,
    bp: Option<((f64, f64), (f64, f64))>,
    node_box: ((f64, f64), (f64, f64)),
    sides: u8,
    rankdir: u8,
) -> Option<&'static str> {
    if sides == 0 || sides == SIDE_ALL {
        return None;
    }
    let b = bp.unwrap_or(node_box);
    // cvtPt (shapes.c:4223-4246) — the DISTANCES are taken in the REAL
    // (post-rankdir) frame, while the side midpoints stay in the working
    // frame's box; comparing in the working frame picks a different side
    // whenever the drawing is rotated.
    let (n_coord, other_coord) = (cvt_pt(n_coord, rankdir), cvt_pt(other_coord, rankdir));
    let mut best: Option<(f64, &'static str)> = None;
    for i in 0..4u8 {
        if sides & (1 << i) == 0 {
            continue;
        }
        let (mut px, mut py) = match i {
            0 => ((b.0.0 + b.1.0) / 2.0, b.0.1), // BOTTOM_IX
            1 => (b.1.0, (b.0.1 + b.1.1) / 2.0), // RIGHT_IX
            2 => ((b.0.0 + b.1.0) / 2.0, b.1.1), // TOP_IX
            _ => (b.0.0, (b.0.1 + b.1.1) / 2.0), // LEFT_IX
        };
        px += n_coord.0;
        py += n_coord.1;
        let d = (px - other_coord.0).powi(2) + (py - other_coord.1).powi(2);
        if best.is_none() || d < best.expect("set").0 {
            best = Some((
                d,
                match i {
                    0 => "s",
                    1 => "e",
                    2 => "n",
                    _ => "w",
                },
            ));
        }
    }
    best.map(|(_, c)| c)
}

/// C: `resolvePort` — re-run the compass lookup with `closestSide`'s answer.
pub fn resolve_port(
    port: &Port,
    n_coord: Pt,
    other_coord: Pt,
    node_box: ((f64, f64), (f64, f64)),
    rankdir: u8,
) -> Port {
    let compass = closest_side(n_coord, other_coord, port.bp, node_box, port.side, rankdir);
    let mut p = match compass {
        // C: `resolvePort` always re-runs `compassPort`, and with
        // `compass == NULL` the switch is skipped entirely — the resolved
        // port is the center with `side = 0`, `defined = (bp != NULL)`,
        // `clip = true`, `dyna = false` (shapes.c:4326-4331).  Cloning the
        // dyna port would keep its `SIDE_ALL` mask and poison the self-arc
        // router dispatch.
        None => compass_port(port.bp, node_box, "", port.side, None, rankdir).0,
        Some(c) => {
            // C: `resolvePort` calls compassPort with ictxt = NULL
            // (shapes.c:4329)
            compass_port(port.bp, node_box, c, port.side, None, rankdir).0
        }
    };
    // shapes.c:4325 — `rv.name = oldport->name` (the name pointer transfers;
    // all other fields are regenerated)
    p.name.clone_from(&port.name);
    p
}

/// C: `map_rec_port` — the field carrying the given port id.
pub fn map_rec_port<'a>(f: &'a Field, portname: &str) -> Option<&'a Field> {
    if portname.is_empty() {
        return None;
    }
    for i in 0..f.n_flds {
        let sub = &f.fld[i];
        if sub.id.as_deref() == Some(portname) {
            return Some(sub);
        }
        if let Some(found) = map_rec_port(sub, portname) {
            return Some(found);
        }
    }
    None
}

/// The shape half of the `portfn` dispatch (`chkPort`'s first argument,
/// utils.c:556/:564): C's `ND_shape(n)->fns->portfn` is `poly_port` for every
/// polygonal shape (`poly_fns`/`point_fns`/`star_fns`/`cylinder_fns`/`epsf_fns`)
/// and `record_port` for `record`/`Mrecord`; `poly_port` itself branches on an
/// HTML-like *table* label first (`htmlPort`, shapes.c:2892).
pub enum ShapePorts<'a> {
    /// `record_fns.portfn = record_port` (shapes.c:262).
    Record(&'a Field),
    /// a `portfn` of the poly family whose node label is an HTML-like *table*
    /// (the `htmlPort` branch): the parse `make_label`/`size_html_tbl`
    /// positioned, boxes node-relative.  A portname `htmlPort` does NOT find
    /// falls to C's `else` branch (shapes.c:2901-2917) — the IS_BOX /
    /// insidefn ray-cast on the whole node — so the variant carries that
    /// dispatch too.
    HtmlTable {
        tbl: &'a html::Tbl,
        is_box: bool,
        inside: &'a dyn Fn(Pt) -> bool,
    },
    /// the poly family's compass branch: C's `IS_BOX(n)` (shapes.c:205 —
    /// `ND_shape(n)->polygon == &p_box`, i.e. `box`/`rect`/`rectangle` only)
    /// plus the shape's inside test (`ND_shape(n)->fns->insidefn` — which of
    /// `poly_inside`/`point_inside`/`star_inside` the node binds) as the ray
    /// clip's predicate, for the non-box case.
    Poly {
        is_box: bool,
        inside: &'a dyn Fn(Pt) -> bool,
    },
}

impl<'a> ShapePorts<'a> {
    /// C: the shape's `portfn` (`chkPort`'s callee) — `poly_port`
    /// (shapes.c:2880-2924) or `record_port` (shapes.c:3732-3756).  The
    /// unrecognized diagnostics are *not* emitted here (C prints them inside
    /// `common_init_edge`; the port's engine collects them in
    /// [`collect_unrecognized_ports`] at the same point of the pipeline).
    /// `node_box` is the flip-adjusted box `compassPort` builds when its
    /// `bp` is NULL; `rankdir` is `GD_rankdir(agraphof(n))`.
    pub fn port(
        &self,
        portname: &str,
        compass: Option<&str>,
        node_box: ((f64, f64), (f64, f64)),
        rankdir: u8,
    ) -> Port {
        if portname.is_empty() {
            return Port::center();
        }
        match self {
            ShapePorts::Record(root) => record_port(root, portname, compass, rankdir).0,
            ShapePorts::HtmlTable { tbl, is_box, inside } => {
                // shapes.c:2892-2897 — the htmlPort branch: compassPort on the
                // cell's box with `ictxt = NULL`
                let (box_, sides) = match self::html::html_port(tbl, portname) {
                    Some(found) => found,
                    // shapes.c:2901-2917 — `htmlPort` returning NULL falls to
                    // the `else` branch: IS_BOX takes `ictxtp = NULL`, every
                    // other shape ray-casts through its insidefn (the sides
                    // mask stays SIDE_ALL — `htmlPort` writes `*sides` only on
                    // a hit, htmltable.c:923-925)
                    None => {
                        let ictxt: Option<&dyn Fn(Pt) -> bool> =
                            if *is_box { None } else { Some(*inside) };
                        return compass_port(None, node_box, portname, SIDE_ALL, ictxt, rankdir).0;
                    }
                };
                let compass = compass.unwrap_or("_");
                compass_port(Some(box_), node_box, compass, sides, None, rankdir).0
            }
            ShapePorts::Poly { is_box, inside } => {
                // shapes.c:2900-2917 — `ictxt` is NULL exactly for IS_BOX
                let ictxt: Option<&dyn Fn(Pt) -> bool> = if *is_box { None } else { Some(*inside) };
                compass_port(None, node_box, portname, SIDE_ALL, ictxt, rankdir).0
            }
        }
    }
}


// ------------------------------------------------- point/star/cylinder geometry

/// C: `DEF_POINT`/`MIN_POINT` (shapes.c:41-46) — the point shape's default
/// and minimum width (inches).
pub const DEF_POINT: f64 = 0.05;
pub const MIN_POINT: f64 = 0.0003;

/// `late_double(n, N_penwidth, DEFAULT_NODEPENWIDTH, MIN_NODEPENWIDTH)` — the
/// penwidth the point/star inside tests read live in C.
pub fn node_penwidth(graph: &Graph, id: NodeId) -> f64 {
    late_double_node(graph, id, "penwidth", DEFAULT_NODE_PENWIDTH, 0.0)
}

/// The outline ring index C's `point_inside`/`star_inside` compute
/// (shapes.c:3210-3220/:4112-4127): the outermost periphery, widened by the
/// penwidth when one was drawn.
fn outline_ring(peripheries: usize, sides: usize, penwidth: f64) -> usize {
    if peripheries >= 1 && penwidth > 0.0 {
        sides * peripheries
    } else if peripheries < 1 {
        0
    } else {
        sides * (peripheries - 1)
    }
}

/// C: `point_init` (shapes.c:3103-3189) — "shorthand for shape=circle,
/// style=filled, width=0.05, label=\\"\\": the width/height defaults, the
/// periphery rings and the penwidth outline, all regular with `sides = 2`.
pub fn point_init(graph: &Graph, id: NodeId) -> PolyInfo {
    let w_raw = late_double_node(graph, id, "width", f64::MAX, MIN_NODE_WIDTH);
    let h_raw = late_double_node(graph, id, "height", f64::MAX, MIN_NODE_HEIGHT);
    let w = w_raw.min(h_raw);
    let final_size = if w_raw == f64::MAX && h_raw == f64::MAX {
        DEF_POINT
    } else if w > 0.0 {
        w.max(MIN_POINT)
    } else {
        w
    };
    let mut sz = final_size * POINTS_PER_INCH;
    let peripheries = late_int_node(graph, id, "peripheries", 1, 0).max(0) as usize;
    let penwidth = node_penwidth(graph, id);
    let outp = peripheries.max(1) + usize::from(peripheries >= 1 && penwidth > 0.0);
    let sides = 2usize;
    let mut vertices: Vec<Pt> = vec![(0.0, 0.0); outp * sides];
    let mut p = (sz / 2.0, sz / 2.0);
    vertices[0] = (-p.0, -p.1);
    vertices[1] = p;
    if peripheries > 1 {
        let mut i = 2usize;
        for _ in 1..peripheries {
            p.0 += GAP;
            p.1 += GAP;
            vertices[i] = (-p.0, -p.1);
            i += 1;
            vertices[i] = p;
            i += 1;
        }
        sz = 2.0 * p.0;
    }
    if peripheries >= 1 && penwidth > 0.0 && outp > peripheries {
        // an outline at half the penwidth outside the outermost periphery
        p.0 += penwidth / 2.0;
        p.1 += penwidth / 2.0;
        let i = sides * peripheries;
        vertices[i] = (-p.0, -p.1);
        vertices[i + 1] = p;
    }
    let sz_outline = 2.0 * p.0;
    PolyInfo {
        regular: true,
        peripheries,
        sides,
        orientation: 0.0,
        skew: 0.0,
        distortion: 0.0,
        vertices,
        fixedshape: false,
        final_width: sz / POINTS_PER_INCH,
        final_height: sz / POINTS_PER_INCH,
        outline: (sz_outline, sz_outline),
    }
}

/// C: `point_inside` (shapes.c:3194-3232) — the radius test against the
/// outline vertex.  `rankdir` is C's `GD_rankdir(agraphof(n))`; `penwidth`
/// the live attribute read C's insidefn makes.
pub fn point_inside(info: &PolyInfo, penwidth: f64, rankdir: u8, p: Pt) -> bool {
    let big_p = ccwrotatepf(p, 90 * rankdir as i32);
    let outp = outline_ring(info.peripheries, 2, penwidth);
    let radius = info.vertices.get(outp + 1).map(|v| v.0).unwrap_or(0.0);
    if big_p.0.abs() > radius || big_p.1.abs() > radius {
        return false;
    }
    big_p.0.hypot(big_p.1) <= radius
}

/// C: `alpha` and friends (shapes.c:4035-4039) — the star's fixed angles.
const STAR_ALPHA: f64 = std::f64::consts::PI / 10.0;

/// C: `star_size` (shapes.c:4039-4051) — grow the label box to the star's
/// circumscribed size.
pub fn star_size(sz0: Pt) -> Pt {
    let alpha = STAR_ALPHA;
    let alpha3 = 3.0 * alpha;
    let alpha4 = 2.0 * (2.0 * alpha);
    let rx = sz0.0 / (2.0 * alpha.cos());
    let ry = sz0.1 / (alpha.sin() + alpha3.sin());
    let r0 = rx.max(ry);
    let r = r0 * alpha4.sin() * (2.0 * alpha).cos() / (alpha.cos() * alpha4.cos());
    (
        2.0 * r * alpha.cos(),
        r * (1.0 + alpha3.sin()),
    )
}

/// C: `star_vertices` (shapes.c:4054-4086) — the 10 star vertices inside
/// `bb`.
pub fn star_vertices(bb: &mut Pt) -> Vec<Pt> {
    let alpha = STAR_ALPHA;
    let alpha2 = 2.0 * alpha;
    let alpha3 = 3.0 * alpha;
    let alpha4 = 2.0 * alpha2;
    let aspect = (1.0 + alpha3.sin()) / (2.0 * alpha.cos());
    let mut sz = *bb;
    // Scale up width or height to required aspect ratio
    let a = sz.1 / sz.0;
    if a > aspect {
        sz.0 = sz.1 / aspect;
    } else if a < aspect {
        sz.1 = sz.0 * aspect;
    }
    // for given sz, get radius
    let r = sz.0 / (2.0 * alpha.cos());
    let r0 = r * alpha.cos() * alpha4.cos() / (alpha4.sin() * alpha2.cos());
    // offset is the y shift of circle center from bb center
    let offset = (r * (1.0 - alpha3.sin())) / 2.0;

    let mut vertices = vec![(0.0, 0.0); 10];
    let mut theta = alpha;
    let mut i = 0usize;
    while i < 10 {
        vertices[i] = (r * theta.cos(), r * theta.sin() - offset);
        theta += alpha2;
        vertices[i + 1] = (r0 * theta.cos(), r0 * theta.sin() - offset);
        theta += alpha2;
        i += 2;
    }
    *bb = sz;
    vertices
}

/// C: `star_inside` (shapes.c:4089-4140) — the `same_side` star test with
/// C's `sides += 2` stride.  `penwidth` is the live attribute read; the
/// `bp` quick test is the caller's box branch.
pub fn star_inside(info: &PolyInfo, penwidth: f64, rankdir: u8, p: Pt) -> bool {
    let big_p = ccwrotatepf(p, 90 * rankdir as i32);
    let sides = info.sides;
    let outp = outline_ring(info.peripheries, sides, penwidth);
    let o = (0.0, 0.0);
    let mut outcnt = 0;
    let mut i = 0usize;
    while i < sides {
        let q = info.vertices.get(i + outp).copied().unwrap_or((0.0, 0.0));
        let r = info
            .vertices
            .get((i + 4) % sides + outp)
            .copied()
            .unwrap_or((0.0, 0.0));
        if !same_side(big_p, o, q, r) {
            outcnt += 1;
        }
        if outcnt == 2 {
            return false;
        }
        i += 2;
    }
    true
}

/// C: `cylinder_size` (shapes.c:4153-4157).
pub fn cylinder_size(sz: Pt) -> Pt {
    (sz.0, sz.1 * 1.375)
}

/// C: `cylinder_vertices` (shapes.c:4159-4192) — the 19-gon whose top arc
/// reads as the cylinder's ellipse (the Bézier-circle constant 0.551784).
/// C writes `vertices[17]` only through the calloc (`vertices[16] =
/// vertices[15]; vertices[18] = vertices[17] = vertices[0];` skips 17), so
/// slot 17 stays the zero point — transcribed bug-for-bug.  `bb` is not
/// modified (unlike `star_vertices`).
pub fn cylinder_vertices(bb: Pt) -> Vec<Pt> {
    let x = bb.0 / 2.0;
    let y = bb.1 / 2.0;
    let yr = bb.1 / 11.0;
    let mut v = vec![(0.0, 0.0); 19];
    v[0] = (x, y - yr);
    v[1] = (x, y - (1.0 - 0.551784) * yr);
    v[2] = (0.551784 * x, y);
    v[3] = (0.0, y);
    v[4] = (-0.551784 * x, y);
    v[5] = (-x, v[1].1);
    v[6] = (-x, y - yr);
    v[7] = v[6];
    v[8] = (-x, yr - y);
    v[9] = v[8];
    v[10] = (-x, -v[1].1);
    v[11] = (v[4].0, -v[4].1);
    v[12] = (v[3].0, -v[3].1);
    v[13] = (v[2].0, -v[2].1);
    v[14] = (v[1].0, -v[1].1);
    v[15] = (v[0].0, -v[0].1);
    v[16] = v[15];
    v[18] = (x, y - yr);
    v[17] = v[0];
    v[18] = v[0];
    v
}
