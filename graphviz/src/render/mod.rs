//! Render-path helpers shared by the output formats.
//! The wasm/web build exposes canon, dot/gv, svg and plain; the other output
//! devices are native-only.
#[cfg(not(target_family = "wasm"))]
pub mod devfmt;
#[cfg(not(target_family = "wasm"))]
pub mod fig;
pub mod fmt;
#[cfg(not(target_family = "wasm"))]
pub mod json;
#[cfg(not(target_family = "wasm"))]
pub mod map;
#[cfg(not(target_family = "wasm"))]
pub mod pic;
pub mod plain;
#[cfg(not(target_family = "wasm"))]
pub mod pov;
pub mod svg;
#[cfg(all(feature = "svgz", not(target_family = "wasm")))]
pub mod svgz;
#[cfg(not(target_family = "wasm"))]
pub mod tk;
pub mod xdot;
#[cfg(not(target_family = "wasm"))]
pub(crate) fn bezier_at(v: &[(f64, f64); 4], t: f64) -> (f64, f64) {
    let mut vtemp = [[(0.0, 0.0); 4]; 4];
    vtemp[0].copy_from_slice(&v[..4]);
    for i in 1..4 {
        for j in 0..=(3 - i) {
            vtemp[i][j] = (
                (1.0 - t) * vtemp[i - 1][j].0 + t * vtemp[i - 1][j + 1].0,
                (1.0 - t) * vtemp[i - 1][j].1 + t * vtemp[i - 1][j + 1].1,
            );
        }
    }
    vtemp[3][0]
}
pub fn size_zoom(size: Option<&str>, drawing: (f64, f64)) -> Option<f64> {
    let (size, bang) = getdoubles2ptf(size?)?;
    if !(size.0 > 0.001 && size.1 > 0.001) {
        return None;
    }
    let mut sz = drawing;
    if sz.0 <= 0.001 {
        sz.0 = size.0;
    }
    if sz.1 <= 0.001 {
        sz.1 = size.1;
    }
    if size.0 < sz.0 || size.1 < sz.1 || (bang && size.0 > sz.0 && size.1 > sz.1) {
        Some((size.0 / sz.0).min(size.1 / sz.1))
    } else {
        None
    }
}
pub fn size_points(size: Option<&str>) -> Option<(f64, f64)> {
    let (size, _) = getdoubles2ptf(size?)?;
    (size.0 > 0.001 && size.1 > 0.001).then_some(size)
}
pub type ViewportOverride = ((f64, f64), f64, (f64, f64));
type NodeLookup<'a> = &'a dyn Fn(&str) -> Option<(f64, f64)>;
pub fn viewport_override(
    attr: Option<&str>,
    view_default: (f64, f64),
    zoom_default: f64,
    focus_default: (f64, f64),
    node_coord: Option<NodeLookup<'_>>,
) -> Option<ViewportOverride> {
    let s = attr?;
    if s.is_empty() {
        return None;
    }
    let b = s.as_bytes();
    let number = |at: usize| -> Option<(f64, usize)> {
        if b.get(at) == Some(&b',') {
            scan_lf(s, at + 1)
        } else {
            None
        }
    };
    let mut view = view_default;
    let mut zoom = zoom_default;
    let mut focus = focus_default;
    let (x, n1) = scan_lf(s, 0)?;
    view.0 = x;
    if b.get(n1) != Some(&b',') {
        return Some((view, zoom, focus));
    }
    let Some((y, n2)) = scan_lf(s, n1 + 1) else {
        return Some((view, zoom, focus));
    };
    view.1 = y;
    if b.get(n2) != Some(&b',') {
        return Some((view, zoom, focus));
    }
    let Some((z, n3)) = scan_lf(s, n2 + 1) else {
        return Some((view, zoom, focus));
    };
    zoom = z;
    if b.get(n3) == Some(&b',') && b.get(n3 + 1) == Some(&b'\'') {
        if let Some(close) = s[n3 + 2..].find('\'') {
            let name = &s[n3 + 2..n3 + 2 + close];
            if let Some(c) = node_coord.and_then(|f| f(name)) {
                focus = c;
            }
        }
        return Some((view, zoom, focus));
    }
    if b.get(n3) != Some(&b',') {
        return Some((view, zoom, focus));
    }
    let name_start = n3 + 1;
    let name_end = s[name_start..]
        .find(',')
        .map_or(s.len(), |comma| name_start + comma);
    let name = &s[name_start..name_end];
    let has_tail = name_end < s.len();
    if !has_tail {
        if let Some(c) = node_coord.and_then(|f| f(name)) {
            focus = c;
        }
        return Some((view, zoom, focus));
    }
    if let Some((fx, n4)) = number(n3) {
        focus.0 = fx;
        if let Some((fy, _)) = number(n4) {
            focus.1 = fy;
        }
    }
    Some((view, zoom, focus))
}
fn getdoubles2ptf(p: &str) -> Option<((f64, f64), bool)> {
    let (mut i, mut c) = (0, '\0');
    let (mut xf, mut yf) = (0.0, 0.0);
    if let Some((v, at)) = scan_lf(p, 0) {
        i = 1;
        xf = v;
        if p.as_bytes().get(at) == Some(&b',')
            && let Some((v2, at2)) = scan_lf(p, at + 1)
        {
            i = 2;
            yf = v2;
            if let Some(ch) = p[at2..].chars().next() {
                c = ch;
                i += 1;
            }
        }
    }
    if i > 1 && xf > 0.0 && yf > 0.0 {
        return Some(((points(xf), points(yf)), c == '!'));
    }
    let (v, at) = scan_lf(p, 0)?;
    if v <= 0.0 {
        return None;
    }
    let c = p[at..].chars().next().unwrap_or('\0');
    Some(((points(v), points(v)), c == '!'))
}
fn scan_lf(s: &str, from: usize) -> Option<(f64, usize)> {
    let (v, used) = crate::common::strconv::c_strtod(&s[from..])?;
    Some((v, from + used))
}
fn points(inches: f64) -> f64 {
    (inches * 72.0 + 0.5).floor()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn size_zoom_mirrors_the_reference_readings() {
        let drawing = (262.0, 144.0);
        let zoom = |s: &str| size_zoom(Some(s), drawing);
        assert!((zoom("1,1").unwrap() - 72.0 / 262.0).abs() < 1e-9);
        assert_eq!(zoom("100,100"), None, "the drawing fits");
        assert!((zoom("8.05,8.05!").unwrap() - 580.0 / 262.0).abs() < 1e-9);
        assert!((zoom("3.5,1.9!").unwrap() - 137.0 / 144.0).abs() < 1e-9);
        assert!((zoom("0.05,0.05").unwrap() - 4.0 / 262.0).abs() < 1e-9);
        assert!((zoom("3").unwrap() - 216.0 / 262.0).abs() < 1e-9);
        assert!((zoom("3,abc").unwrap() - 216.0 / 262.0).abs() < 1e-9);
        assert_eq!(zoom(""), None);
        assert_eq!(zoom("abc"), None);
        assert_eq!(zoom("0,0"), None);
        assert_eq!(size_zoom(None, drawing), None);
        assert_eq!(zoom("3.638,2"), None);
        assert_eq!(zoom("3.638,2!"), None);
    }
    #[test]
    fn viewport_override_mirrors_the_reference_readings() {
        let (view, zoom, focus) =
            viewport_override(Some("262"), (262.0, 144.0), 1.0, (131.0, 72.0), None)
                .expect("converts");
        assert_eq!(view, (262.0, 144.0), "the drawing keeps its page");
        assert_eq!(zoom, 1.0);
        assert_eq!(focus, (131.0, 72.0));
        let (view, zoom, _) =
            viewport_override(Some("100,100"), (262.0, 144.0), 1.0, (131.0, 72.0), None)
                .expect("converts");
        assert_eq!(view, (100.0, 100.0));
        assert_eq!(zoom, 1.0);
        let (view, zoom, _) =
            viewport_override(Some("1,1,0.5"), (262.0, 144.0), 1.0, (131.0, 72.0), None)
                .expect("converts");
        assert_eq!(view, (1.0, 1.0));
        assert_eq!(zoom, 0.5);
        let lookup = |name: &str| -> Option<(f64, f64)> { (name == "a").then_some((27.0, 18.0)) };
        let (_, _, focus) = viewport_override(
            Some("1,1,0.5,'a'"),
            (262.0, 144.0),
            1.0,
            (131.0, 72.0),
            Some(&lookup),
        )
        .expect("converts");
        assert_eq!(focus, (27.0, 18.0));
        let (_, _, focus) = viewport_override(
            Some("100,100,1,a"),
            (262.0, 144.0),
            1.0,
            (131.0, 72.0),
            Some(&lookup),
        )
        .expect("converts");
        assert_eq!(focus, (27.0, 18.0));
        let (_, _, focus) = viewport_override(
            Some("100,100,1,a,5"),
            (262.0, 144.0),
            1.0,
            (131.0, 72.0),
            Some(&lookup),
        )
        .expect("converts");
        assert_eq!(focus, (131.0, 72.0));
        let (_, zoom, _) =
            viewport_override(Some("100,100"), (262.0, 144.0), 0.25, (131.0, 72.0), None)
                .expect("converts");
        assert_eq!(zoom, 0.25);
        let (view, _, _) =
            viewport_override(Some("inf,nan"), (262.0, 144.0), 1.0, (131.0, 72.0), None)
                .expect("converts");
        assert!(view.0.is_infinite() && view.1.is_nan());
        assert_eq!(
            viewport_override(Some("junk"), (262.0, 144.0), 1.0, (131.0, 72.0), None),
            None
        );
        assert_eq!(
            viewport_override(Some(""), (262.0, 144.0), 1.0, (131.0, 72.0), None),
            None
        );
        assert_eq!(
            viewport_override(None, (262.0, 144.0), 1.0, (131.0, 72.0), None),
            None
        );
    }
}
