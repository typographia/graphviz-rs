//! Color resolution — port of `lib/common/colxlate.c` (`colorxlate`,
use super::color_names::{COLOR_COUNT, color_name, color_rgba};
use std::cell::Cell;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorKind {
    String,
    RgbaByte,
    HsvaDouble,
}
#[derive(Clone, Copy, Debug)]
pub struct DeviceColors {
    pub known: Option<&'static [&'static str]>,
    pub kind: ColorKind,
}
thread_local! { static DEVICE_COLORS: Cell<DeviceColors> = const { Cell::new(DeviceColors { known: Some(KNOWN_COLORS),
kind: ColorKind::RgbaByte, }) }; static DEVICE_TRUECOLOR: Cell<bool> = const { Cell::new(true) }; static DEVICE_NO_WHITE_BG: Cell<bool> = const { Cell::new(false) };
}
pub fn set_device_colors(spec: DeviceColors) -> DeviceColors {
    DEVICE_COLORS.with(|c| c.replace(spec))
}
pub fn set_device_known_colors(v: bool) -> bool {
    let prev = set_device_colors(DeviceColors {
        known: if v { Some(KNOWN_COLORS) } else { None },
        kind: ColorKind::RgbaByte,
    });
    prev.known.is_some()
}
pub fn set_device_truecolor(v: bool) -> bool {
    DEVICE_TRUECOLOR.with(|c| c.replace(v))
}
pub fn device_has_known_colors() -> bool {
    DEVICE_COLORS.with(|c| c.get().known.is_some())
}
pub fn device_truecolor() -> bool {
    DEVICE_TRUECOLOR.with(|c| c.get())
}
pub fn set_device_no_white_bg(v: bool) -> bool {
    DEVICE_NO_WHITE_BG.with(|c| c.replace(v))
}
pub fn device_no_white_bg() -> bool {
    DEVICE_NO_WHITE_BG.with(|c| c.get())
}
#[derive(Clone, Debug, PartialEq)]
pub enum GvColor {
    String(std::borrow::Cow<'static, str>),
    Rgba([u8; 4]),
}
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
fn known_color_index(list: &[&str], name: &str) -> Option<usize> {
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
fn color_lib_index(name: &str) -> Option<usize> {
    let mut lo = 0usize;
    let mut hi = COLOR_COUNT;
    while lo < hi {
        let mid = (lo + hi) / 2;
        match c_strcasecmp(name, color_name(mid)) {
            std::cmp::Ordering::Equal => return Some(mid),
            std::cmp::Ordering::Less => hi = mid,
            std::cmp::Ordering::Greater => lo = mid + 1,
        }
    }
    None
}
#[derive(Clone, Default)]
pub struct ColorScheme(Option<String>);
impl ColorScheme {
    pub fn set(&mut self, s: Option<&str>) {
        self.0 = s.map(str::to_string);
    }
}
fn is_nondflt(scheme: &ColorScheme) -> bool {
    match &scheme.0 {
        Some(s) => !s.is_empty() && s.get(..4).is_none_or(|p| !p.eq_ignore_ascii_case("X11")),
        None => false,
    }
}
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
                    if is_nondflt(scheme) {
                        return format!("/{}/{}", scheme.0.as_ref().expect("checked"), &c2[1..]);
                    }
                    return c2[1..].to_string();
                }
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
pub fn colorxlate(scheme: &ColorScheme, name: &str) -> (GvColor, bool) {
    let p = name.trim_start_matches(' ');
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
    if (p.starts_with('.') || p.starts_with(|c: char| c.is_ascii_digit()))
        && let Some(values) = scan_hsv(p)
    {
        let [h, s, v, a] = values;
        let clip = |x: f64| x.max(0.0).min(1.0);
        let (h, s, v, a) = (clip(h), clip(s), clip(v), clip(a));
        let (r, g, b) = hsv2rgb(h, s, v);
        let byte = |x: f64| -> u8 {
            debug_assert!((0.0..=255.0).contains(&(x * 255.0)));
            (x * 255.0) as u8
        };
        return (GvColor::Rgba([byte(r), byte(g), byte(b), byte(a)]), true);
    }
    let canon = resolve_color(scheme, p);
    if let Some(i) = color_lib_index(&canon) {
        let [r, g, b, a] = color_rgba(i);
        return (GvColor::Rgba([r, g, b, a]), true);
    }
    (GvColor::Rgba([0, 0, 0, 255]), false)
}
fn scan_hsv(p: &str) -> Option<[f64; 4]> {
    let canon = p.replace(',', " ");
    let mut it = ScanfDoubles::new(&canon);
    let h = it.next()?;
    let s = it.next()?;
    let v = it.next()?;
    let a = it.next().unwrap_or(1.0);
    Some([h, s, v, a])
}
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
pub fn resolve(scheme: &ColorScheme, name: &str) -> GvColor {
    let first = name.split(':').next().unwrap_or(name);
    let spec = DEVICE_COLORS.with(|c| c.get());
    if let Some(list) = spec.known
        && known_color_index(list, first).is_some()
    {
        return GvColor::String(std::borrow::Cow::Owned(name.to_string()));
    }
    let (color, ok) = colorxlate(scheme, first);
    let color = match spec.kind {
        ColorKind::String => GvColor::String(std::borrow::Cow::Owned(name.to_string())),
        ColorKind::RgbaByte | ColorKind::HsvaDouble => color,
    };
    if !ok && crate::common::once(&format!("color {first}")) {
        crate::common::warn_stderr(&format!("{first} is not a known color.\n"));
    }
    color
}
pub static FIG_KNOWN_COLORS: &[&str] = &[
    "black", "blue", "cyan", "green", "magenta", "red", "white", "yellow",
];
pub static POV_KNOWN_COLORS: &[&str] = &[
    "aquamarine",
    "bakerschoc",
    "black",
    "blue",
    "blueviolet",
    "brass",
    "brightgold",
    "bronze",
    "bronze2",
    "brown",
    "cadetblue",
    "clear",
    "coolcopper",
    "copper",
    "coral",
    "cornflowerblue",
    "cyan",
    "darkbrown",
    "darkgreen",
    "darkolivegreen",
    "darkorchid",
    "darkpurple",
    "darkslateblue",
    "darkslategray",
    "darkslategrey",
    "darktan",
    "darkturquoise",
    "darkwood",
    "dkgreencopper",
    "dustyrose",
    "feldspar",
    "firebrick",
    "flesh",
    "forestgreen",
    "gold",
    "goldenrod",
    "gray05",
    "gray10",
    "gray15",
    "gray20",
    "gray25",
    "gray30",
    "gray35",
    "gray40",
    "gray45",
    "gray50",
    "gray55",
    "gray60",
    "gray65",
    "gray70",
    "gray75",
    "gray80",
    "gray85",
    "gray90",
    "gray95",
    "green",
    "greencopper",
    "greenyellow",
    "huntersgreen",
    "indianred",
    "khaki",
    "lightblue",
    "light_purple",
    "lightsteelblue",
    "lightwood",
    "limegreen",
    "magenta",
    "mandarinorange",
    "maroon",
    "mediumaquamarine",
    "mediumblue",
    "mediumforestgreen",
    "mediumgoldenrod",
    "mediumorchid",
    "mediumseagreen",
    "mediumslateblue",
    "mediumspringgreen",
    "mediumturquoise",
    "mediumvioletred",
    "mediumwood",
    "med_purple",
    "mica",
    "midnightblue",
    "navy",
    "navyblue",
    "neonblue",
    "neonpink",
    "newmidnightblue",
    "newtan",
    "oldgold",
    "orange",
    "orangered",
    "orchid",
    "palegreen",
    "pink",
    "plum",
    "quartz",
    "red",
    "richblue",
    "salmon",
    "scarlet",
    "seagreen",
    "semiSweetChoc",
    "sienna",
    "silver",
    "skyblue",
    "slateblue",
    "spicypink",
    "springgreen",
    "steelblue",
    "summersky",
    "tan",
    "thistle",
    "turquoise",
    "verydarkbrown",
    "very_light_purple",
    "violet",
    "violetred",
    "wheat",
    "white",
    "yellow",
    "yellowgreen",
];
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
