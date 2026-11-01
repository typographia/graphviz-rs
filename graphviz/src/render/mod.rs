//! Render-path helpers shared by the output formats.

pub mod devfmt;
pub mod fig;
pub mod fmt;
pub mod pic;
pub mod pov;
pub mod tk;
pub mod json;
pub mod map;
pub mod plain;
pub mod svg;
#[cfg(feature = "svgz")]
pub mod svgz;
pub mod xdot;

/// C: `Bezier(V, t, NULL, NULL)` (utils.c:175-198) — de Casteljau, the form
/// the devices' Bézier subdivision reads.  The polynomial spelling
/// `a·V0 + b·V1 + c·V2 + d·V3` is algebraically equal but rounds differently,
/// and a subdivision point that lands on a `%.0f` tie can then round the other
/// way (probed: a rounded diamond's leftmost point, fig).
pub(crate) fn bezier_at(v: &[(f64, f64); 4], t: f64) -> (f64, f64) {
    let mut vtemp = [[(0.0, 0.0); 4]; 4];
    for j in 0..4 {
        vtemp[0][j] = v[j];
    }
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

/// C: `init_job_viewport`'s size fitting (emit.c:3376-3386) — the zoom a
/// `size` graph attribute would apply to a drawing whose page box measures
/// `drawing` points (the layout bb plus the renderer's default pad, which is
/// 4 for the svg core and 0 for the dot core).  `None` when no scale applies:
/// nothing parsed positive, or the drawing already fits (`!` only grows a
/// drawing, so an exactly-fitting `!` also stays at zoom 1).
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

/// C: `init_job_viewport`'s `size` read (emit.c:3376-3382) — the user's
/// drawing size in points, or `None` unless both axes pass the `> 0.001`
/// gate that guards the whole block.  A graph with `size` and a degenerate
/// job box (the dot core's pad is 0, so an empty layout measures 0×0) takes
/// the user's size as the *view*, which is how `-Txdot`'s background
/// polygon reaches the page box instead of collapsing to the origin.
pub fn size_points(size: Option<&str>) -> Option<(f64, f64)> {
    let (size, _) = getdoubles2ptf(size?)?;
    (size.0 > 0.001 && size.1 > 0.001).then_some(size)
}

/// The resolved viewport override: the view size, the zoom and the focus.
pub type ViewportOverride = ((f64, f64), f64, (f64, f64));

/// The resolved focus of the node-name forms.
type NodeLookup<'a> = &'a dyn Fn(&str) -> Option<(f64, f64)>;

/// C: `init_job_viewport`'s `viewport` attribute read (emit.c:3394-3416).
///
/// Three sscanf forms are tried in order — `"%lf,%lf,%lf,'%[^']'"`,
/// `"%lf,%lf,%lf,%[^,]%c"` and `"%lf,%lf,%lf,%lf,%lf"` — and *all* of them
/// write the leading doubles they convert into `XY`/`Z` (sscanf keeps prior
/// values for the rest).  So the view size and zoom fill in from however many
/// leading numbers convert, the focus comes from the node-name/pair forms
/// once the zoom converted, and everything unconverted keeps the default
/// (`view_default`/`focus_default`, zoom 1).  `node_coord` resolves the
/// named-node focus (`agfindnode` + `ND_coord`).  `None` when the attribute
/// is absent, empty, or converts nothing.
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

    // `sscanf(str, "%lf,%lf,%lf…")` — the leading doubles every form shares;
    // `number(at)` reads the double that must follow a literal comma
    let number = |at: usize| -> Option<(f64, usize)> {
        if b.get(at) == Some(&b',') {
            scan_lf(s, at + 1)
        } else {
            None
        }
    };
    let mut view = view_default;
    // C keeps whatever Z the size fit wrote when the viewport converts fewer
    // than three numbers (sscanf only assigns what it scans)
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

    // form 1: `,'%[^']'` — a comma, then a quoted node name
    if b.get(n3) == Some(&b',') && b.get(n3 + 1) == Some(&b'\'') {
        if let Some(close) = s[n3 + 2..].find('\'') {
            let name = &s[n3 + 2..n3 + 2 + close];
            if let Some(c) = node_coord.and_then(|f| f(name)) {
                focus = c;
            }
        }
        return Some((view, zoom, focus));
    }
    // form 2: `%[^,]%c` — a bare node name starting after the comma and
    // running to the next comma (or end); the trailing `%c` only converts
    // when something follows it, so `rv == 4` — the name *is* used — means
    // end-of-string, and `rv == 5` falls through to form 3.  Without a
    // comma the third conversion ends the scan (rv == 3).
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
    // form 3: `%lf,%lf` — the focus pair
    if let Some((fx, n4)) = number(n3) {
        focus.0 = fx;
        if let Some((fy, _)) = number(n4) {
            focus.1 = fy;
        }
    }
    Some((view, zoom, focus))
}

/// C: `getdoubles2ptf` (input.c:476-501) — `sscanf(p, "%lf,%lf%c")`, falling
/// back to `sscanf(p, "%lf%c")` when the two-double form does not convert two
/// positive values; `POINTS()` rounds whole points.  Returns the size in
/// points and whether the value ended in `!` (the `filled` flag
/// `init_job_viewport` reads).
fn getdoubles2ptf(p: &str) -> Option<((f64, f64), bool)> {
    // `i = sscanf(p, "%lf,%lf%c", &xf, &yf, &c)`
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
    // else `i = sscanf(p, "%lf%c", &xf, &c)`
    let (v, at) = scan_lf(p, 0)?;
    if v <= 0.0 {
        return None;
    }
    let c = p[at..].chars().next().unwrap_or('\0');
    Some(((points(v), points(v)), c == '!'))
}

/// `sscanf`'s `%lf` at `from`: C whitespace, then a `strtod` decimal prefix
/// (`digits[.digits][e[±]digits]`; gvc's attribute numbers are decimals).
/// Returns the value and the index past it.
fn scan_lf(s: &str, from: usize) -> Option<(f64, usize)> {
    // sscanf's %lf is strtod: leading whitespace, a sign, then the full
    // grammar (inf/infinity, nan(...), hex and decimal floats)
    let (v, used) = crate::common::strconv::c_strtod(&s[from..])?;
    Some((v, from + used))
}

/// `POINTS(a_inches)` (const.h): `ROUND(a_inches * POINTS_PER_INCH)`.
fn points(inches: f64) -> f64 {
    (inches * 72.0 + 0.5).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Probed zooms (`dot -Knop1 -Tsvg`'s `scale(…)` factor) on a drawing
    /// whose page box is 262×144: the two-double, single-double, `!` and junk
    /// tail forms all read through `getdoubles2ptf`, and `POINTS` rounds
    /// (`0.05in` = 3.6pt lands as 4pt).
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
        // an exactly-fitting drawing needs no scale, `!` or not
        assert_eq!(zoom("3.638,2"), None);
        assert_eq!(zoom("3.638,2!"), None);
    }

    /// The viewport read fills view/zoom/focus from however many leading
    /// numbers convert, keeping the defaults elsewhere (probed: `"262"` on a
    /// 262pt-wide drawing changes nothing; `"100,100"` resizes the page;
    /// `"1,1,0.5"` sets the zoom C prints on the plain `graph` line).
    #[test]
    fn viewport_override_mirrors_the_reference_readings() {
        let (view, zoom, focus) =
            viewport_override(Some("262"), (262.0, 144.0), 1.0, (131.0, 72.0), None).expect("converts");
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
        // the quoted-name form resolves the focus through the node table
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
        // the bare name form: at end-of-string `%[^,]` converts and the
        // trailing `%c` fails, so rv == 4 and the name is used
        let (_, _, focus) = viewport_override(
            Some("100,100,1,a"),
            (262.0, 144.0),
            1.0,
            (131.0, 72.0),
            Some(&lookup),
        )
        .expect("converts");
        assert_eq!(focus, (27.0, 18.0));
        // ... but a name followed by a comma makes `%c` convert (rv == 5),
        // which falls to the `%lf,%lf` form; the next field is not a number,
        // so the focus keeps its default
        let (_, _, focus) = viewport_override(
            Some("100,100,1,a,5"),
            (262.0, 144.0),
            1.0,
            (131.0, 72.0),
            Some(&lookup),
        )
        .expect("converts");
        assert_eq!(focus, (131.0, 72.0));
        // the size fit's Z survives a viewport that converts fewer than
        // three numbers (sscanf keeps what it did not assign)
        let (_, zoom, _) = viewport_override(
            Some("100,100"),
            (262.0, 144.0),
            0.25,
            (131.0, 72.0),
            None,
        )
        .expect("converts");
        assert_eq!(zoom, 0.25);
        // sscanf's %lf is strtod, so inf/nan spellings convert
        let (view, _, _) = viewport_override(
            Some("inf,nan"),
            (262.0, 144.0),
            1.0,
            (131.0, 72.0),
            None,
        )
        .expect("converts");
        assert!(view.0.is_infinite() && view.1.is_nan());
        // junk and emptiness change nothing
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
