//! Node shapes — port of `lib/common/shapes.c` for the nop corpus: the
pub mod bezier;
pub mod html;
pub mod memo;
pub mod text;
use self::text::{
    TextLabel, late_double_node, late_int_node, late_nnstring_node, late_string_node,
};
pub type Pt = (f64, f64);
use crate::cgraph::model::{AttrCat, Graph, NodeId};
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
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct PolyOption {
    pub rounded: bool,
    pub diagonals: bool,
    pub auxlabels: bool,
    pub underline: bool,
    pub shape: u8,
}
impl PolyOption {
    pub const PLAIN: Self = Self {
        rounded: false,
        diagonals: false,
        auxlabels: false,
        underline: false,
        shape: 0,
    };
}
#[derive(Clone, Copy, Debug)]
pub struct PolyTemplate {
    pub regular: bool,
    pub peripheries: usize,
    pub sides: usize,
    pub orientation: f64,
    pub distortion: f64,
    pub skew: f64,
    pub option: PolyOption,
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
pub enum ShapeBind {
    Matched(&'static str, PolyTemplate),
    Unknown,
    GeometryOnly(&'static str, PolyTemplate, PolyDesc),
    Epsf,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolyDesc {
    Star,
    Cylinder,
    None,
}
pub fn user_shape_first_bind(name: &str) -> bool {
    use crate::common::fxhash::FxHashSet;
    use std::sync::{Mutex, OnceLock};
    if name == "custom" {
        return false;
    }
    static USER_SHAPES: OnceLock<Mutex<FxHashSet<String>>> = OnceLock::new();
    USER_SHAPES
        .get_or_init(|| Mutex::new(FxHashSet::default()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(name.to_string())
}
pub struct UsershapeProbe {
    pub warnings: Vec<String>,
    pub image: bool,
    pub size: Option<(i32, i32, i32)>,
    pub kind: Option<crate::common::usershape::Kind>,
}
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
#[allow(
    unfulfilled_lint_expectations,
    reason = "strict disallowed-methods table is only active under CLIPPY_CONF_DIR"
)]
#[expect(
    clippy::disallowed_methods,
    reason = "C utils.c:268 SERVER_NAME CGI file-loading guard (cold shapefile path)"
)]
pub(crate) fn safefile(g: &Graph, filename: &str, warnings: &mut Vec<String>) -> Option<String> {
    if filename.is_empty() {
        return None;
    }
    static SERVER_WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if let Ok(server) = std::env::var("SERVER_NAME") {
        if !SERVER_WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            warnings.push(format!("file loading is disabled because the environment contains SERVER_NAME=\"{server}\"\n"));
        }
        return None;
    }
    if let Some(pathlist) = crate::common::filepath() {
        let dirs: Vec<&str> = pathlist.split(':').collect_vec();
        let mut base = filename;
        for sep in ['/', '\\', ':'] {
            if let Some(p) = base.rfind(sep) {
                base = &base[p + 1..];
            }
        }
        let mut joined = String::new();
        for d in dirs {
            joined.clear();
            joined.push_str(d);
            joined.push('/');
            joined.push_str(base);
            if std::fs::File::open(&joined).is_ok() {
                return Some(joined);
            }
        }
        return None;
    }
    let dirs: Vec<&str> = g
        .attr(&[], AttrCat::Graph, "imagepath")
        .filter(|p| !p.is_empty())
        .map(|p| p.split(':').collect_vec())
        .unwrap_or_default();
    if filename.starts_with('/') || dirs.is_empty() {
        return Some(filename.to_string());
    }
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
const HDRLEN: usize = 20;
const IMAGE_MAGICS: &[(&[u8], crate::common::usershape::Kind)] = &[
    (
        b"\x89PNG\x0D\x0A\x1A\x0A",
        crate::common::usershape::Kind::Png,
    ),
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
fn refine_kind(
    kind: crate::common::usershape::Kind,
    bytes: &[u8],
) -> crate::common::usershape::Kind {
    use crate::common::usershape::Kind;
    match kind {
        Kind::Xml => {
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
pub fn probe_usershape(g: &Graph, sfile: Option<&str>) -> UsershapeProbe {
    use std::io::Read;
    let mut warnings = Vec::new();
    let none = |warnings: Vec<String>| UsershapeProbe {
        warnings,
        image: false,
        size: None,
        kind: None,
    };
    let name = match sfile {
        Some(n) if !n.is_empty() => n,
        _ => return none(warnings),
    };
    let Some(fn_) = safefile(g, name, &mut warnings) else {
        warnings.push(format!("Filename \"{name}\" is unsafe\n"));
        return none(warnings);
    };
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
        && let Some((_, kind)) = IMAGE_MAGICS.iter().find(|(m, _)| bytes[..m.len()] == **m)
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
pub fn bind_shape(name: &str) -> Option<ShapeBind> {
    if name == "record" || name == "Mrecord" {
        return None;
    }
    if name == "epsf" {
        return Some(ShapeBind::Epsf);
    }
    match name {
        "point" => {
            return Some(ShapeBind::GeometryOnly(
                "point",
                poly(true, 1, 1, 0.0, 0.0, 0.0),
                PolyDesc::None,
            ));
        }
        "star" => {
            return Some(ShapeBind::GeometryOnly(
                "star",
                poly(false, 1, 10, 0.0, 0.0, 0.0),
                PolyDesc::Star,
            ));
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
            ));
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
    Epsf,
}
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
pub fn bind_box_template() -> PolyTemplate {
    poly(false, 1, 4, 0.0, 0.0, 0.0)
}
#[derive(Clone, Debug, PartialEq)]
pub struct PolyInfo {
    pub regular: bool,
    pub peripheries: usize,
    pub sides: usize,
    pub orientation: f64,
    pub skew: f64,
    pub distortion: f64,
    pub vertices: Vec<(f64, f64)>,
    pub fixedshape: bool,
    pub final_width: f64,
    pub final_height: f64,
    pub outline: (f64, f64),
}
pub const POINTS_PER_INCH: f64 = 72.0;
pub const GAP: f64 = 4.0;
pub const SQRT2: f64 = std::f64::consts::SQRT_2;
pub const DEFAULT_NODE_WIDTH: f64 = 0.75;
pub const DEFAULT_NODE_HEIGHT: f64 = 0.5;
pub const MIN_NODE_WIDTH: f64 = 0.01;
pub const MIN_NODE_HEIGHT: f64 = 0.02;
pub const DEFAULT_NODE_PENWIDTH: f64 = 1.0;
pub const SIDE_BOTTOM: u8 = 1;
pub const SIDE_RIGHT: u8 = 2;
pub const SIDE_TOP: u8 = 4;
pub const SIDE_LEFT: u8 = 8;
pub const SIDE_ALL: u8 = SIDE_BOTTOM | SIDE_RIGHT | SIDE_TOP | SIDE_LEFT;
fn pad(d: &mut (f64, f64)) {
    d.0 += 4.0 * GAP;
    d.1 += 2.0 * GAP;
}
pub fn gv_nodesize(width: f64, height: f64) -> (f64, f64, f64) {
    let w = width * POINTS_PER_INCH;
    (w / 2.0, w / 2.0, height * POINTS_PER_INCH)
}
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
pub(crate) fn sscanf_margin(s: &str) -> Option<(f64, f64)> {
    match sscanf_lf_lf_count(s) {
        (2, x, y) => Some((x, y)),
        (1, x, _) => Some((x, x)),
        _ => None,
    }
}
pub fn poly_init(
    graph: &Graph,
    id: NodeId,
    template: &PolyTemplate,
    label: &TextLabel,
    width_in: f64,
    height_in: f64,
) -> (PolyInfo, (f64, f64)) {
    poly_init_desc(
        graph,
        id,
        template,
        PolyDesc::None,
        label,
        width_in,
        height_in,
    )
}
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
pub fn poly_init_quiet(
    graph: &Graph,
    id: NodeId,
    template: &PolyTemplate,
    label: &TextLabel,
    width_in: f64,
    height_in: f64,
) -> (PolyInfo, (f64, f64)) {
    poly_init_desc_quiet(
        graph,
        id,
        template,
        PolyDesc::None,
        label,
        width_in,
        height_in,
    )
}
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
fn usershape_imagesize(graph: &Graph, id: NodeId) -> (f64, f64) {
    let raw = graph
        .node_attr(id, "shape")
        .filter(|s| !s.is_empty())
        .unwrap_or("ellipse");
    let shape_name = effective_shape_name(graph, id, raw);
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
        skew = late_double_node(graph, id, "skew", 0.0, -100.0);
        sides = late_int_node(graph, id, "sides", 4, 0) as usize;
        distortion = late_double_node(graph, id, "distortion", 0.0, -100.0);
    }
    let mut dimen = label.dimen;
    if (dimen.0 > 0.0 || dimen.1 > 0.0) && !is_plain {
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
    if let Some(q) = graph.attr(&[], AttrCat::Graph, "quantum")
        && !q.is_empty()
    {
        let temp = self::text::c_atof(q).unwrap_or(0.0) * POINTS_PER_INCH;
        if temp > 0.0 {
            dimen.0 = (dimen.0 / temp).ceil() * temp;
            dimen.1 = (dimen.1 / temp).ceil() * temp;
        }
    }
    let imagesize = usershape_imagesize(graph, id);
    let mut bb = (dimen.0.max(imagesize.0), dimen.1.max(imagesize.1));
    if sides <= 2 && (distortion != 0.0 || skew != 0.0) {
        sides = 120;
    }
    let valign = match graph.node_attr(id, "labelloc") {
        Some(p) if p.starts_with('t') || p.starts_with('b') => p.as_bytes()[0] as char,
        _ => 'c',
    };
    let is_box =
        sides == 4 && ((orientation % 90.0).abs() < 0.5) && distortion == 0.0 && skew == 0.0;
    if is_box {
    } else if desc == PolyDesc::Star {
        bb = star_size(bb);
    } else if desc == PolyDesc::Cylinder {
        bb = cylinder_size(bb);
    } else {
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
    let fxd = late_string_node(graph, id, "fixedsize", "false");
    let fixedshape = fxd == "shape";
    if fixedshape {
        bb = (width, height);
    } else if mapbool(fxd) {
        if warn_fixed && (width < label.dimen.0 || height < label.dimen.1) {
            crate::common::warn_stderr(&format!(
                "node '{}', graph '{}' size too small for label\n",
                graph.node_name(id),
                graph.name()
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
    #[allow(
        unused_assignments,
        reason = "C parity: the store is kept from C's control flow"
    )]
    let mut outline_bb = bb;
    if sides < 3 {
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
                    angle += sectorangle;
                    sinx = angle.sin();
                    cosx = angle.cos();
                    r.0 += sidelength * cosx;
                    r.1 += sidelength * sinx;
                    let mut p = (r.0 * (skewdist + r.1 * gdistortion) + r.1 * gskew, r.1);
                    let alpha = orientation / 180.0 * std::f64::consts::PI + p.1.atan2(p.0);
                    sinx = alpha.sin();
                    cosx = alpha.cos();
                    let h = p.0.hypot(p.1);
                    p.0 = h * cosx;
                    p.1 = h * sinx;
                    p.0 *= bb.0;
                    p.1 *= bb.1;
                    xmax = p.0.abs().max(xmax);
                    ymax = p.1.abs().max(ymax);
                    vertices[i] = p;
                    if is_box {
                        vertices[1] = (-p.0, p.1);
                        vertices[2] = (-p.0, -p.1);
                        vertices[3] = (p.0, -p.1);
                        break;
                    }
                }
            }
        }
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
fn user_size(graph: &Graph, id: NodeId) -> f64 {
    let w = late_double_node(graph, id, "width", 0.0, MIN_NODE_WIDTH);
    let h = late_double_node(graph, id, "height", 0.0, MIN_NODE_HEIGHT);
    w.max(h) * POINTS_PER_INCH
}
#[derive(Default, Clone)]
pub struct Field {
    pub id: Option<String>,
    pub lp: Option<Box<TextLabel>>,
    pub size: (f64, f64),
    pub b: ((f64, f64), (f64, f64)),
    pub n_flds: usize,
    pub fld: Vec<Field>,
    pub lr: bool,
    pub sides: u8,
}
pub fn init_record(
    graph: &Graph,
    id: NodeId,
    label: &TextLabel,
    text: &str,
) -> (f64, f64, Field, bool) {
    let lr_top = !matches!(
        graph.attr(&[], AttrCat::Graph, "rankdir"),
        Some("LR") | Some("RL")
    );
    let mut root = Field::default();
    let bad_format = !parse_reclbl(graph, id, label, text, lr_top, true, &mut root);
    if bad_format {
        root = Field::default();
        parse_reclbl(graph, id, label, "\\N", lr_top, true, &mut root);
    }
    size_reclbl(graph, id, &mut root);
    let width_in = late_double_node(graph, id, "width", DEFAULT_NODE_WIDTH, MIN_NODE_WIDTH);
    let height_in = late_double_node(graph, id, "height", DEFAULT_NODE_HEIGHT, MIN_NODE_HEIGHT);
    let fixed = mapbool(late_string_node(graph, id, "fixedsize", "false"));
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
        (root.size.1 + 1.0) / POINTS_PER_INCH,
        root,
        bad_format,
    )
}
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
                if !flag || mode & INPORT != 0 {
                    return false;
                }
                close_leaf!(true);
                return true;
            }
        };
        if c < b' ' {
            i += 1;
            continue;
        }
        match c {
            b'<' => {
                if mode & (HASTABLE | HASPORT) != 0 {
                    return false;
                }
                if html {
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
                    const ISCTRL: &[u8] = b"{}|<>";
                    if ISCTRL.contains(&next) {
                    } else if next == b' ' && !html {
                        ishardspace = true;
                    } else {
                        text.push(b'\\');
                        mode |= INTEXT | HASTEXT;
                    }
                    i += 1;
                }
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
                while i < bytes.len() && (bytes[i] & 0xc0) == 0x80 {
                    text.push(bytes[i]);
                    i += 1;
                }
            }
        }
    }
}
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
pub fn record_inside(
    root: &Field,
    bp: Option<((f64, f64), (f64, f64))>,
    penwidth: f64,
    p: (f64, f64),
) -> bool {
    record_inside_rankdir(root, bp, penwidth, p, 0)
}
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
pub fn poly_inside(
    info: &PolyInfo,
    node_dims: &NodeDims,
    bp: Option<&((f64, f64), (f64, f64))>,
    p: (f64, f64),
) -> bool {
    poly_inside_rankdir(info, node_dims, bp, p, 0)
}
pub fn poly_inside_rankdir(
    info: &PolyInfo,
    node_dims: &NodeDims,
    bp: Option<&((f64, f64), (f64, f64))>,
    p: (f64, f64),
    rankdir: u8,
) -> bool {
    let p = ccwrotatepf(p, 90 * rankdir as i32);
    if let Some(bbox) = bp {
        return p.0 >= bbox.0.0 && p.0 <= bbox.1.0 && p.1 >= bbox.0.1 && p.1 <= bbox.1.1;
    }
    let sides = info.sides;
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
        let (xsize, ysize) = if node_dims.flipped { (h, w) } else { (w, h) };
        (w, h, w, h, xsize, ysize)
    } else {
        let nw = node_dims.width * POINTS_PER_INCH;
        let nh = node_dims.height * POINTS_PER_INCH;
        let now_ = node_dims.outline_width * POINTS_PER_INCH;
        let noh = node_dims.outline_height * POINTS_PER_INCH;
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
pub fn ccwrotatepf(p: (f64, f64), ccwrot: i32) -> (f64, f64) {
    debug_assert!(
        ccwrot == 0 || ccwrot == 90 || ccwrot == 180 || ccwrot == 270,
        "geom.c:150 assert(ccwrot in (0, 90, 180, 270))"
    );
    match ccwrot {
        90 => (-p.1, p.0),
        180 => (p.0, -p.1),
        270 => (p.1, p.0),
        _ => p,
    }
}
fn same_side(p0: (f64, f64), p1: (f64, f64), l0: (f64, f64), l1: (f64, f64)) -> bool {
    let a = -(l1.1 - l0.1);
    let b = l1.0 - l0.0;
    let c = a * l0.0 + b * l0.1;
    let s0 = a * p0.0 + b * p0.1 - c >= 0.0;
    let s1 = a * p1.0 + b * p1.1 - c >= 0.0;
    s0 == s1
}
pub fn epsf_inside_rankdir(node_dims: &NodeDims, p: (f64, f64), rankdir: u8) -> bool {
    let p = ccwrotatepf(p, 90 * rankdir as i32);
    let x2 = node_dims.ht / 2.0;
    p.1 >= -x2 && p.1 <= x2 && p.0 >= -node_dims.lw && p.0 <= node_dims.rw
}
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
    pub flipped: bool,
}
#[derive(Clone)]
pub struct Port {
    pub p: (f64, f64),
    pub theta: f64,
    pub bp: Option<((f64, f64), (f64, f64))>,
    pub side: u8,
    pub clip: bool,
    pub defined: bool,
    pub dyna: bool,
    pub constrained: bool,
    pub order: u8,
    pub name: Option<String>,
}
impl Port {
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
pub fn invflip_side(side: u8, rankdir: u8) -> u8 {
    match rankdir {
        1 => match side {
            SIDE_TOP => SIDE_RIGHT,
            SIDE_BOTTOM => SIDE_LEFT,
            SIDE_LEFT => SIDE_TOP,
            SIDE_RIGHT => SIDE_BOTTOM,
            _ => side,
        },
        3 => match side {
            SIDE_TOP => SIDE_RIGHT,
            SIDE_BOTTOM => SIDE_LEFT,
            SIDE_LEFT => SIDE_BOTTOM,
            SIDE_RIGHT => SIDE_TOP,
            _ => side,
        },
        2 => match side {
            SIDE_TOP => SIDE_BOTTOM,
            SIDE_BOTTOM => SIDE_TOP,
            _ => side,
        },
        _ => side,
    }
}
const FRAC_PI_4: f64 = std::f64::consts::FRAC_PI_4;
const FRAC_PI_2: f64 = std::f64::consts::FRAC_PI_2;
pub fn invflip_angle(mut angle: f64, rankdir: u8) -> f64 {
    match rankdir {
        1 => angle -= FRAC_PI_2,
        2 => angle *= -1.0,
        3 => {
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
fn cwrotatepf(p: Pt, ccwrot: i32) -> Pt {
    match ccwrot {
        90 => (p.1, -p.0),
        180 => (p.0, -p.1),
        270 => (p.1, p.0),
        _ => p,
    }
}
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
    let maxv = b.1.0.max(b.1.1) * 4.0;
    let mut theta = 0.0f64;
    let mut constrain = false;
    let mut side = 0u8;
    let mut clip = true;
    let mut unrecognized = false;
    let mut dyna = false;
    let rd = 90 * rankdir as i32;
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
    let p = cwrotatepf(p, rd);
    let side = if dyna {
        side
    } else {
        invflip_side(side, rankdir)
    };
    let theta = invflip_angle(theta, rankdir);
    let order: u8 = if p.0 == 0.0 && p.1 == 0.0 {
        MC_SCALE as u8 / 2
    } else {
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
        port.p = ctr;
        port.clip = true;
    }
    (port, unrecognized)
}
pub const MC_SCALE: f64 = 256.0;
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
pub fn chk_port(value: &str) -> (&str, Option<&str>, &str) {
    match value.find(':') {
        Some(pos) => {
            let rest = &value[pos + 1..];
            (&value[..pos], Some(rest), rest)
        }
        None => (value, None, value),
    }
}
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
    let _ = rw;
    let node_box = if flip {
        ((-ht / 2.0, -lw), (ht / 2.0, lw))
    } else {
        ((-lw, -ht / 2.0), (lw, ht / 2.0))
    };
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    if bind_shape(&shape_name).is_none() {
        let root = shape_field.cloned().unwrap_or_default();
        return record_port(&root, portname, compass, rankdir).0;
    }
    let raw_label = g.node_attr(id, "label").unwrap_or("");
    let is_html = g.node(id).attrs.is_html("label") && !raw_label.is_empty();
    let is_box = matches!(shape_name.as_str(), "box" | "rect" | "rectangle");
    let label = label.cloned().unwrap_or_default();
    let penwidth = text::late_double_node(g, id, "penwidth", DEFAULT_NODE_PENWIDTH, 0.0);
    let width = text::late_double_node(g, id, "width", DEFAULT_NODE_WIDTH, MIN_NODE_WIDTH);
    let height = text::late_double_node(g, id, "height", DEFAULT_NODE_HEIGHT, MIN_NODE_HEIGHT);
    let bind = bind_shape(&shape_name);
    if matches!(bind, Some(ShapeBind::GeometryOnly("point", _, _))) {
        let info = point_init(g, id);
        let pw = node_penwidth(g, id);
        let inside = move |p: Pt| point_inside(&info, pw, rankdir, p);
        let ports = ShapePorts::Poly {
            is_box,
            inside: &inside,
        };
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
        let ports = ShapePorts::HtmlTable {
            tbl,
            is_box,
            inside,
        };
        return ports.port(portname, compass, node_box, rankdir);
    }
    let ports = ShapePorts::Poly { is_box, inside };
    ports.port(portname, compass, node_box, rankdir)
}
pub fn compass_unrecognized(compass: &str) -> bool {
    let cs = compass.as_bytes();
    match cs.first() {
        None => false,
        Some(b'e') | Some(b'w') => cs.len() != 1,
        Some(b'n') | Some(b's') => match cs.get(1) {
            None | Some(b'e') | Some(b'w') => false,
            Some(_) => true,
        },
        Some(b'_') | Some(b'c') => false,
        Some(_) => true,
    }
}
fn unrecognized_text(node_name: &str, portname: &str) -> String {
    let mut text = String::with_capacity(node_name.len() + portname.len() + 16);
    text.push_str("node ");
    text.push_str(node_name);
    text.push_str(", port ");
    text.push_str(portname);
    text.push_str(" unrecognized");
    text
}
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
enum PortIds {
    HtmlTable(Option<Box<self::html::Tbl>>),
    Compass,
    Record(Box<Field>),
}
enum Verdict {
    Silent,
    Unrecognized,
    CompassPoint,
}
impl PortIds {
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
    let raw_label = graph.node_attr(id, "label").unwrap_or("");
    if graph.node(id).attrs.is_html("label") && !raw_label.is_empty() {
        let mut quiet = self::html::HtmlDiag::new(false);
        return PortIds::HtmlTable(
            self::html::parse(raw_label, self::html::charset_to_str(graph), &mut quiet).and_then(
                |label| match label {
                    self::html::Label::Tbl(tbl) => Some(tbl),
                    self::html::Label::Txt(_) => None,
                    self::html::Label::Img(_) => None,
                },
            ),
        );
    }
    PortIds::Compass
}
pub fn warn_unrecognized_ports(graph: &Graph) {
    for text in collect_unrecognized_ports(graph) {
        crate::common::warn_stderr(&format!("{text}\n"));
    }
}
pub(crate) fn out_edge_walk(graph: &Graph) -> Vec<usize> {
    let node_len = graph.iter_nodes().count();
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); node_len];
    for (i, e) in graph.edges.iter().enumerate() {
        out_edges[e.tail].push(i);
    }
    for list in out_edges.iter_mut() {
        crate::common::sort::sort_by_key(&mut *list, &mut |&i| (graph.edges[i].head, i));
    }
    out_edges.into_iter().flatten_collect()
}
pub(crate) struct PortWalk {
    ids: Vec<Option<PortIds>>,
}
impl PortWalk {
    pub(crate) fn new(graph: &Graph) -> Self {
        PortWalk {
            ids: (0..graph.iter_nodes().count()).map_collect(|_| None),
        }
    }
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
            let node_name = &graph.node_name(other);
            match self.ids[other]
                .as_ref()
                .expect("cached")
                .check(portname, compass)
            {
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
pub(crate) fn collect_unrecognized_ports(graph: &Graph) -> Vec<String> {
    let mut walk = PortWalk::new(graph);
    let mut out = Vec::new();
    for i in out_edge_walk(graph) {
        out.extend(walk.edge(graph, i));
    }
    out
}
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
fn cvt_pt(p: Pt, rankdir: u8) -> Pt {
    match rankdir {
        1 => (-p.1, p.0),
        2 => (p.0, -p.1),
        3 => (p.1, p.0),
        _ => p,
    }
}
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
    let (n_coord, other_coord) = (cvt_pt(n_coord, rankdir), cvt_pt(other_coord, rankdir));
    let mut best: Option<(f64, &'static str)> = None;
    for i in 0..4u8 {
        if sides & (1 << i) == 0 {
            continue;
        }
        let (mut px, mut py) = match i {
            0 => ((b.0.0 + b.1.0) / 2.0, b.0.1),
            1 => (b.1.0, (b.0.1 + b.1.1) / 2.0),
            2 => ((b.0.0 + b.1.0) / 2.0, b.1.1),
            _ => (b.0.0, (b.0.1 + b.1.1) / 2.0),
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
pub fn resolve_port(
    port: &Port,
    n_coord: Pt,
    other_coord: Pt,
    node_box: ((f64, f64), (f64, f64)),
    rankdir: u8,
) -> Port {
    let compass = closest_side(n_coord, other_coord, port.bp, node_box, port.side, rankdir);
    let mut p = match compass {
        None => compass_port(port.bp, node_box, "", port.side, None, rankdir).0,
        Some(c) => compass_port(port.bp, node_box, c, port.side, None, rankdir).0,
    };
    p.name.clone_from(&port.name);
    p
}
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
pub enum ShapePorts<'a> {
    Record(&'a Field),
    HtmlTable {
        tbl: &'a html::Tbl,
        is_box: bool,
        inside: &'a dyn Fn(Pt) -> bool,
    },
    Poly {
        is_box: bool,
        inside: &'a dyn Fn(Pt) -> bool,
    },
}
impl<'a> ShapePorts<'a> {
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
            ShapePorts::HtmlTable {
                tbl,
                is_box,
                inside,
            } => {
                let (box_, sides) = match self::html::html_port(tbl, portname) {
                    Some(found) => found,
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
                let ictxt: Option<&dyn Fn(Pt) -> bool> = if *is_box { None } else { Some(*inside) };
                compass_port(None, node_box, portname, SIDE_ALL, ictxt, rankdir).0
            }
        }
    }
}
pub const DEF_POINT: f64 = 0.05;
pub const MIN_POINT: f64 = 0.0003;
pub fn node_penwidth(graph: &Graph, id: NodeId) -> f64 {
    late_double_node(graph, id, "penwidth", DEFAULT_NODE_PENWIDTH, 0.0)
}
fn outline_ring(peripheries: usize, sides: usize, penwidth: f64) -> usize {
    if peripheries >= 1 && penwidth > 0.0 {
        sides * peripheries
    } else if peripheries < 1 {
        0
    } else {
        sides * (peripheries - 1)
    }
}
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
pub fn point_inside(info: &PolyInfo, penwidth: f64, rankdir: u8, p: Pt) -> bool {
    let big_p = ccwrotatepf(p, 90 * rankdir as i32);
    let outp = outline_ring(info.peripheries, 2, penwidth);
    let radius = info.vertices.get(outp + 1).map(|v| v.0).unwrap_or(0.0);
    if big_p.0.abs() > radius || big_p.1.abs() > radius {
        return false;
    }
    big_p.0.hypot(big_p.1) <= radius
}
const STAR_ALPHA: f64 = std::f64::consts::PI / 10.0;
pub fn star_size(sz0: Pt) -> Pt {
    let alpha = STAR_ALPHA;
    let alpha3 = 3.0 * alpha;
    let alpha4 = 2.0 * (2.0 * alpha);
    let rx = sz0.0 / (2.0 * alpha.cos());
    let ry = sz0.1 / (alpha.sin() + alpha3.sin());
    let r0 = rx.max(ry);
    let r = r0 * alpha4.sin() * (2.0 * alpha).cos() / (alpha.cos() * alpha4.cos());
    (2.0 * r * alpha.cos(), r * (1.0 + alpha3.sin()))
}
pub fn star_vertices(bb: &mut Pt) -> Vec<Pt> {
    let alpha = STAR_ALPHA;
    let alpha2 = 2.0 * alpha;
    let alpha3 = 3.0 * alpha;
    let alpha4 = 2.0 * alpha2;
    let aspect = (1.0 + alpha3.sin()) / (2.0 * alpha.cos());
    let mut sz = *bb;
    let a = sz.1 / sz.0;
    if a > aspect {
        sz.0 = sz.1 / aspect;
    } else if a < aspect {
        sz.1 = sz.0 * aspect;
    }
    let r = sz.0 / (2.0 * alpha.cos());
    let r0 = r * alpha.cos() * alpha4.cos() / (alpha4.sin() * alpha2.cos());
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
pub fn cylinder_size(sz: Pt) -> Pt {
    (sz.0, sz.1 * 1.375)
}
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
use crate::common::iter::IteratorExt as _;
