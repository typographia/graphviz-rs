//! Color resolution — port of `lib/common/colxlate.c` (`colorxlate`,
//! `resolveColor`) plus the device half of `lib/gvc/gvrender.c`
//! (`gvrender_resolve_color`, `gvrender_set_pencolor`).
//!
//! Two stages, exactly as C:
//!
//! 1. *Device known colors* — the SVG device's `knowncolors` list
//!    (`gvrender_core_svg.c:svg_knowncolors`, the W3C/SVG color names).  A
//!    case-insensitive hit leaves the color as a `COLOR_STRING` carrying the
//!    **caller's spelling**, which is what the renderer prints verbatim.
//! 2. `colorxlate(name, color, RGBA_BYTE)` — `#rgb`/`#rrggbb[aa]` and the
//!    `h s v [a]` numeric forms, then the named-color table
//!    ([`color_names::COLOR_LIB`]) behind `resolveColor`'s `colorscheme`
//!    namespace rules.  An unknown name is `COLOR_UNKNOWN`: C reports it once
//!    on stderr and keeps the opaque-black fallback, so the *bytes* are still
//!    defined (the M0 port drops only the stderr warning, like the other
//!    warning-only paths).
//!
//! `strcasecmp` is C's byte-wise case folding, reproduced by
//! [`c_strcasecmp`] (ASCII only, locale independent).

use super::color_names::COLOR_LIB;
use std::cell::Cell;

/// C: `color_type_t` — what `colorxlate` writes into `gvcolor_t`
/// (gvplugin_render.h).  The device's `render_features.color_type` picks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorKind {
    /// `COLOR_STRING`: the name is kept as text and printed verbatim (tk).
    String,
    /// `RGBA_BYTE`: four bytes (fig, pov, svg, the dot family).
    RgbaByte,
    /// `HSVA_DOUBLE`: four doubles (pic).  No ported writer prints them, but
    /// the conversion still decides whether the name is known.
    HsvaDouble,
}

/// The device half of `gvrender_resolve_color` (gvrender.c:188-210): the
/// `knowncolors` table and the renderer's `color_type`.
#[derive(Clone, Copy, Debug)]
pub struct DeviceColors {
    /// `render_features.knowncolors`: a case-insensitive hit leaves the
    /// color a `COLOR_STRING` carrying the caller's spelling.
    pub known: Option<&'static [&'static str]>,
    pub kind: ColorKind,
}

thread_local! {
    /// The device in use (see [`DeviceColors`]).  The default is the SVG
    /// device, whose `svg_knowncolors` table and `RGBA_BYTE` type the port's
    /// first renderer needed; every format sets its own before rendering.
    static DEVICE_COLORS: Cell<DeviceColors> = const {
        Cell::new(DeviceColors {
            known: Some(KNOWN_COLORS),
            kind: ColorKind::RgbaByte,
        })
    };
    /// `GVDEVICE_DOES_TRUECOLOR` (emit.c:1489-1497).  SVG and pov set it; the
    /// text devices do not, so `bgcolor=transparent` becomes white there.
    static DEVICE_TRUECOLOR: Cell<bool> = const { Cell::new(true) };
    /// `GVRENDER_NO_WHITE_BG` (emit.c:1498-1499): a device that assumes white
    /// paper skips the default-white page rectangle (tk, pov).
    static DEVICE_NO_WHITE_BG: Cell<bool> = const { Cell::new(false) };
}

/// Selects the device half of [`resolve`]; returns the previous setting.
pub fn set_device_colors(spec: DeviceColors) -> DeviceColors {
    DEVICE_COLORS.with(|c| c.replace(spec))
}

/// The compatibility spelling: `true` = the SVG device (its table,
/// `RGBA_BYTE`), `false` = no table, `RGBA_BYTE`.
pub fn set_device_known_colors(v: bool) -> bool {
    let prev = set_device_colors(DeviceColors {
        known: if v { Some(KNOWN_COLORS) } else { None },
        kind: ColorKind::RgbaByte,
    });
    prev.known.is_some()
}

/// Sets `GVDEVICE_DOES_TRUECOLOR`; returns the previous setting.
pub fn set_device_truecolor(v: bool) -> bool {
    DEVICE_TRUECOLOR.with(|c| c.replace(v))
}

/// Whether the active device declares `knowncolors`.
pub fn device_has_known_colors() -> bool {
    DEVICE_COLORS.with(|c| c.get().known.is_some())
}

/// `GVDEVICE_DOES_TRUECOLOR` — `emit_background`'s test (emit.c:1489-1497).
pub fn device_truecolor() -> bool {
    DEVICE_TRUECOLOR.with(|c| c.get())
}

/// Sets `GVRENDER_NO_WHITE_BG`; returns the previous setting.
pub fn set_device_no_white_bg(v: bool) -> bool {
    DEVICE_NO_WHITE_BG.with(|c| c.replace(v))
}

/// `GVRENDER_NO_WHITE_BG` — `emit_background`'s default-white test
/// (emit.c:1498-1499).
pub fn device_no_white_bg() -> bool {
    DEVICE_NO_WHITE_BG.with(|c| c.get())
}

/// C: `gvcolor_t` reduced to the two types the SVG device can hold
/// (`COLOR_STRING`, `RGBA_BYTE`).
#[derive(Clone, Debug, PartialEq)]
pub enum GvColor {
    /// `COLOR_STRING`: printed as-is by the SVG renderer.  C stores a
    /// *pointer* into the caller's buffer, and `gvrender_set_fillcolor`
    /// restores the `':'` it truncated for the lookup — so a color list's
    /// stored string is the whole list, in the user's spelling
    /// (gvrender.c:450-465).
    String(std::borrow::Cow<'static, str>),
    /// `RGBA_BYTE`: printed as `#%02x%02x%02x` (+ opacity from alpha).
    Rgba([u8; 4]),
}

/// C `strcasecmp` (ASCII, locale independent).
fn c_strcasecmp(a: &str, b: &str) -> std::cmp::Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let n = ab.len().min(bb.len());
    for i in 0..n {
        let (x, y) = (ab[i].to_ascii_lowercase(), bb[i].to_ascii_lowercase());
        match x.cmp(&y) {
            std::cmp::Ordering::Equal => {}
            other => return other,
        }
    }
    ab.len().cmp(&bb.len())
}

/// C: `gvrender_comparestr` — the `bsearch` comparator over `knowncolors`.
fn known_color_index(list: &[&str], name: &str) -> Option<usize> {
    // C: `bsearch` over a sorted array; every table below is in C's own
    // order (LANG_C sorted), so a plain binary search with `strcasecmp` matches.
    let mut lo = 0usize;
    let mut hi = list.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        match c_strcasecmp(name, list[mid]) {
            std::cmp::Ordering::Equal => return Some(mid),
            std::cmp::Ordering::Less => hi = mid,
            std::cmp::Ordering::Greater => lo = mid + 1,
        }
    }
    None
}

/// C: `colorcmpf` — `bsearch` comparator over `color_lib` (`strcasecmp`
/// against the entry's name).
fn color_lib_index(name: &str) -> Option<usize> {
    let mut lo = 0usize;
    let mut hi = COLOR_LIB.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        match c_strcasecmp(name, COLOR_LIB[mid].name) {
            std::cmp::Ordering::Equal => return Some(mid),
            std::cmp::Ordering::Less => hi = mid,
            std::cmp::Ordering::Greater => lo = mid + 1,
        }
    }
    None
}

/// The `colorscheme` global (`colxlate.c`'s `_Thread_local char *colorscheme`),
/// set per object by `emit_graph`/`emit_node`/`emit_edge`
/// (`setColorScheme(agget(obj, "colorscheme"))`).
#[derive(Clone, Default)]
pub struct ColorScheme(Option<String>);

impl ColorScheme {
    /// C: `setColorScheme(s)` — installs `s` (an empty string is kept, C does
    /// not special-case it here).
    pub fn set(&mut self, s: Option<&str>) {
        self.0 = s.map(str::to_string);
    }
}

/// C `ISNONDFLT(s)`: the scheme is set and is not the `X11` default (the
/// macro compares the first `len-1` bytes of `"X11/"`, i.e. `"X11"`).
fn is_nondflt(scheme: &ColorScheme) -> bool {
    match &scheme.0 {
        Some(s) => !s.is_empty() && s.get(..4).is_none_or(|p| !p.eq_ignore_ascii_case("X11")),
        None => false,
    }
}

/// C: `resolveColor` — normalize a color *name* through the `colorscheme`
/// namespace, returning the string `colorxlate` searches the table for.
fn resolve_color(scheme: &ColorScheme, s: &str) -> String {
    if s == "black" || s == "white" || s == "lightgrey" {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    if bytes.first() == Some(&b'/') {
        let c2 = &s[1..];
        match c2.find('/') {
            Some(slash) => {
                if c2.starts_with('/') {
                    // `//yyy`: the colorscheme namespace, else X11
                    if is_nondflt(scheme) {
                        return format!("/{}/{}", scheme.0.as_ref().expect("checked"), &c2[1..]);
                    }
                    return c2[1..].to_string();
                }
                // `/X11/yyy` => `yyy`, anything else stays whole
                if c2.get(..4).is_none_or(|p| !p.eq_ignore_ascii_case("X11")) {
                    return s.to_string();
                }
                return c2[slash + 1..].to_string();
            }
            None => return c2.to_string(),
        }
    }
    if is_nondflt(scheme) {
        return format!("/{}/{}", scheme.0.as_ref().expect("checked"), s);
    }
    s.to_string()
}

/// C `sscanf`'s `%*x` with the given field width: up to `width` hex digits
/// (no sign, no `0x` prefix — glibc's `%x` does accept `0x`, but the color
/// grammar then has no way to reach three conversions, so the distinction is
/// unreachable).  Returns the value and the consumed digit count.
fn scan_hex(p: &str, width: usize) -> Option<(u32, usize)> {
    let b = p.as_bytes();
    let mut i = 0;
    let mut val: u32 = 0;
    while i < b.len() && i < width {
        match (b[i] as char).to_digit(16) {
            Some(d) => {
                val = val * 16 + d;
                i += 1;
            }
            None => break,
        }
    }
    if i == 0 { None } else { Some((val, i)) }
}

/// C: `colorxlate(str, color, RGBA_BYTE)` — the numeric forms first, then the
/// named table, then the opaque-black fallback (`COLOR_UNKNOWN`).
pub fn colorxlate(scheme: &ColorScheme, name: &str) -> (GvColor, bool) {
    // C: `for (; *str == ' '; str++);` — skip leading blanks only
    let p = name.trim_start_matches(' ');

    // "#ff0000" / "#ff000080": `sscanf(p, "#%2x%2x%2x%2x", …) >= 3`, the
    // alpha conversions optional and defaulting to opaque
    if let Some(rest) = p.strip_prefix('#') {
        let mut idx = 0usize;
        let mut fields = [255u32, 255, 255, 255];
        let mut count = 0;
        for field in &mut fields {
            match scan_hex(&rest[idx..], 2) {
                Some((v, used)) => {
                    *field = v;
                    idx += used;
                    count += 1;
                }
                None => break,
            }
        }
        if count >= 3 {
            let byte = |v: u32| (v & 0xff) as u8;
            return (
                GvColor::Rgba([
                    byte(fields[0]),
                    byte(fields[1]),
                    byte(fields[2]),
                    byte(fields[3]),
                ]),
                true,
            );
        }
        // C's 3-digit form: `strlen(p) == 4 && sscanf(p, "#%1x%1x%1x", …)`
        if p.len() == 4
            && let Some(rest) = p.strip_prefix('#')
        {
            let mut vals = [0u32; 3];
            let mut idx = 0;
            let mut ok = true;
            for field in &mut vals {
                match scan_hex(&rest[idx..], 1) {
                    Some((v, used)) => {
                        *field = v;
                        idx += used;
                    }
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                let e = |v: u32| (v | (v << 4)) as u8;
                return (
                    GvColor::Rgba([e(vals[0]), e(vals[1]), e(vals[2]), 255]),
                    true,
                );
            }
        }
    }

    // C: hsv form `.6 .5 .3 [1]` — commas (or blanks) separate the fields
    if (p.starts_with('.') || p.starts_with(|c: char| c.is_ascii_digit()))
        && let Some(values) = scan_hsv(p)
    {
        let [h, s, v, a] = values;
        let clip = |x: f64| x.max(0.0).min(1.0);
        let (h, s, v, a) = (clip(h), clip(s), clip(v), clip(a));
        let (r, g, b) = hsv2rgb(h, s, v);
        // C: `(unsigned char)(R * 255)` — the inputs are clipped to [0,1]
        // first, so the product is in range and the cast is exact
        let byte = |x: f64| -> u8 {
            debug_assert!((0.0..=255.0).contains(&(x * 255.0)));
            (x * 255.0) as u8
        };
        return (GvColor::Rgba([byte(r), byte(g), byte(b), byte(a)]), true);
    }

    // named color
    let canon = resolve_color(scheme, p);
    if let Some(i) = color_lib_index(&canon) {
        let c = &COLOR_LIB[i];
        return (GvColor::Rgba([c.r, c.g, c.b, c.a]), true);
    }
    // COLOR_UNKNOWN: C keeps the opaque black fallback (and warns once)
    (GvColor::Rgba([0, 0, 0, 255]), false)
}

/// C: `sscanf(canon, "%lf%lf%lf%lf", &H,&S,&V,&A) >= 3` over the comma→blank
/// canonicalized value.  Returns `[H, S, V, A]` with `A` defaulting to 1.
fn scan_hsv(p: &str) -> Option<[f64; 4]> {
    let canon = p.replace(',', " ");
    let mut it = ScanfDoubles::new(&canon);
    let h = it.next()?;
    let s = it.next()?;
    let v = it.next()?;
    let a = it.next().unwrap_or(1.0);
    Some([h, s, v, a])
}

/// C `sscanf`'s `%lf`: skip whitespace, take a `strtod` prefix.
struct ScanfDoubles<'a> {
    rest: &'a str,
}

impl<'a> ScanfDoubles<'a> {
    fn new(s: &'a str) -> Self {
        ScanfDoubles { rest: s }
    }
    fn next(&mut self) -> Option<f64> {
        let bytes = self.rest.as_bytes();
        let start = bytes
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .unwrap_or(bytes.len());
        self.rest = &self.rest[start..];
        // the numeric forms only ever carry plain decimals here; a full
        // `strtod` is unnecessary and would admit inputs C's `%lf` also takes
        // (hex floats) that the color grammar never sees in practice
        let bytes = self.rest.as_bytes();
        let mut end = 0;
        if matches!(bytes.first(), Some(b'+') | Some(b'-')) {
            end += 1;
        }
        let mut digits = 0;
        while matches!(bytes.get(end), Some(b) if b.is_ascii_digit()) {
            end += 1;
            digits += 1;
        }
        if matches!(bytes.get(end), Some(b'.')) {
            end += 1;
            while matches!(bytes.get(end), Some(b) if b.is_ascii_digit()) {
                end += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return None;
        }
        if matches!(bytes.get(end), Some(b'e') | Some(b'E')) {
            let mut j = end + 1;
            if matches!(bytes.get(j), Some(b'+') | Some(b'-')) {
                j += 1;
            }
            let exp = bytes[j..].iter().take_while(|b| b.is_ascii_digit()).count();
            if exp > 0 {
                end = j + exp;
            }
        }
        let (head, tail) = self.rest.split_at(end);
        self.rest = tail;
        head.parse::<f64>().ok()
    }
}

/// C: `hsv2rgb` (colxlate.c), verbatim.
fn hsv2rgb(h: f64, s: f64, v: f64) -> (f64, f64, f64) {
    if s <= 0.0 {
        return (v, v, v);
    }
    let mut h = h;
    if h >= 1.0 {
        h = 0.0;
    }
    let h = 6.0 * h;
    let i = h as i32;
    let f = h - i as f64;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

/// `gvrender_set_pencolor`/`gvrender_set_fillcolor`: a `:`-separated color
/// list takes only its first element, then `gvrender_resolve_color` resolves
/// against the device's known colors and `colorxlate`.
pub fn resolve(scheme: &ColorScheme, name: &str) -> GvColor {
    let first = name.split(':').next().unwrap_or(name);
    let spec = DEVICE_COLORS.with(|c| c.get());
    if let Some(list) = spec.known
        && known_color_index(list, first).is_some()
    {
        // a known name skips colorxlate: the stored string is the caller's
        // buffer, i.e. the full list and the user's case
        return GvColor::String(std::borrow::Cow::Owned(name.to_string()));
    }
    let (color, ok) = colorxlate(scheme, first);
    // COLOR_STRING keeps the name: colorxlate's string arm writes nothing
    // (colxlate.c:267-270), so the caller's text is what the renderer prints
    let color = match spec.kind {
        ColorKind::String => GvColor::String(std::borrow::Cow::Owned(name.to_string())),
        ColorKind::RgbaByte | ColorKind::HsvaDouble => color,
    };
    // the set-color diagnostic (gvrender.c:190-210), once per name
    if !ok && crate::common::once(&format!("color {first}")) {
        crate::common::warn_stderr(&format!("{first} is not a known color.\n"));
    }
    color
}

/// C: `fig_knowncolors` (gvrender_core_fig.c:365-368), LANG_C sorted — the
/// xfig device's `knowncolors`.
pub static FIG_KNOWN_COLORS: &[&str] = &[
    "black", "blue", "cyan", "green", "magenta", "red", "white", "yellow",
];

/// C: `pov_knowncolors` (gvrender_core_pov.c:47-175, `POV_COLORS`), LANG_C
/// sorted — the names `colors.inc` defines, kept as strings by the pov device.
pub static POV_KNOWN_COLORS: &[&str] = &[
    "aquamarine", "bakerschoc", "black", "blue", "blueviolet", "brass",
    "brightgold", "bronze", "bronze2", "brown", "cadetblue", "clear",
    "coolcopper", "copper", "coral", "cornflowerblue", "cyan", "darkbrown",
    "darkgreen", "darkolivegreen", "darkorchid", "darkpurple", "darkslateblue",
    "darkslategray", "darkslategrey", "darktan", "darkturquoise", "darkwood",
    "dkgreencopper", "dustyrose", "feldspar", "firebrick", "flesh",
    "forestgreen", "gold", "goldenrod", "gray05", "gray10", "gray15",
    "gray20", "gray25", "gray30", "gray35", "gray40", "gray45", "gray50",
    "gray55", "gray60", "gray65", "gray70", "gray75", "gray80", "gray85",
    "gray90", "gray95", "green", "greencopper", "greenyellow", "huntersgreen",
    "indianred", "khaki", "lightblue", "light_purple", "lightsteelblue",
    "lightwood", "limegreen", "magenta", "mandarinorange", "maroon",
    "mediumaquamarine", "mediumblue", "mediumforestgreen", "mediumgoldenrod",
    "mediumorchid", "mediumseagreen", "mediumslateblue", "mediumspringgreen",
    "mediumturquoise", "mediumvioletred", "mediumwood", "med_purple", "mica",
    "midnightblue", "navy", "navyblue", "neonblue", "neonpink",
    "newmidnightblue", "newtan", "oldgold", "orange", "orangered", "orchid",
    "palegreen", "pink", "plum", "quartz", "red", "richblue", "salmon",
    "scarlet", "seagreen", "semiSweetChoc", "sienna", "silver", "skyblue",
    "slateblue", "spicypink", "springgreen", "steelblue", "summersky", "tan",
    "thistle", "turquoise", "verydarkbrown", "very_light_purple", "violet",
    "violetred", "wheat", "white", "yellow", "yellowgreen",
];

/// C: `svg_knowncolors` (`gvrender_core_svg.c:732-773`), LANG_C sorted — the
/// SVG device's `knowncolors`.
pub static KNOWN_COLORS: &[&str] = &[
    "aliceblue",
    "antiquewhite",
    "aqua",
    "aquamarine",
    "azure",
    "beige",
    "bisque",
    "black",
    "blanchedalmond",
    "blue",
    "blueviolet",
    "brown",
    "burlywood",
    "cadetblue",
    "chartreuse",
    "chocolate",
    "coral",
    "cornflowerblue",
    "cornsilk",
    "crimson",
    "cyan",
    "darkblue",
    "darkcyan",
    "darkgoldenrod",
    "darkgray",
    "darkgreen",
    "darkgrey",
    "darkkhaki",
    "darkmagenta",
    "darkolivegreen",
    "darkorange",
    "darkorchid",
    "darkred",
    "darksalmon",
    "darkseagreen",
    "darkslateblue",
    "darkslategray",
    "darkslategrey",
    "darkturquoise",
    "darkviolet",
    "deeppink",
    "deepskyblue",
    "dimgray",
    "dimgrey",
    "dodgerblue",
    "firebrick",
    "floralwhite",
    "forestgreen",
    "fuchsia",
    "gainsboro",
    "ghostwhite",
    "gold",
    "goldenrod",
    "gray",
    "green",
    "greenyellow",
    "grey",
    "honeydew",
    "hotpink",
    "indianred",
    "indigo",
    "ivory",
    "khaki",
    "lavender",
    "lavenderblush",
    "lawngreen",
    "lemonchiffon",
    "lightblue",
    "lightcoral",
    "lightcyan",
    "lightgoldenrodyellow",
    "lightgray",
    "lightgreen",
    "lightgrey",
    "lightpink",
    "lightsalmon",
    "lightseagreen",
    "lightskyblue",
    "lightslategray",
    "lightslategrey",
    "lightsteelblue",
    "lightyellow",
    "lime",
    "limegreen",
    "linen",
    "magenta",
    "maroon",
    "mediumaquamarine",
    "mediumblue",
    "mediumorchid",
    "mediumpurple",
    "mediumseagreen",
    "mediumslateblue",
    "mediumspringgreen",
    "mediumturquoise",
    "mediumvioletred",
    "midnightblue",
    "mintcream",
    "mistyrose",
    "moccasin",
    "navajowhite",
    "navy",
    "oldlace",
    "olive",
    "olivedrab",
    "orange",
    "orangered",
    "orchid",
    "palegoldenrod",
    "palegreen",
    "paleturquoise",
    "palevioletred",
    "papayawhip",
    "peachpuff",
    "peru",
    "pink",
    "plum",
    "powderblue",
    "purple",
    "red",
    "rosybrown",
    "royalblue",
    "saddlebrown",
    "salmon",
    "sandybrown",
    "seagreen",
    "seashell",
    "sienna",
    "silver",
    "skyblue",
    "slateblue",
    "slategray",
    "slategrey",
    "snow",
    "springgreen",
    "steelblue",
    "tan",
    "teal",
    "thistle",
    "tomato",
    "transparent",
    "turquoise",
    "violet",
    "wheat",
    "white",
    "whitesmoke",
    "yellow",
    "yellowgreen",
];
