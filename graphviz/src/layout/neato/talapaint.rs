//! Paint/visibility predicates shared by port-aware layouts (d2 `talapaint`).
//!
//! d2's `internal/d2layouts/talapaint` decides whether a node body paints
//! anything (so it can be ignored as an obstacle) and whether a wedge needs an
//! explicit connector.  graphviz-rs models the same ideas with DOT paint
//! attributes: `fillcolor`/`color`/`penwidth`/`opacity`/`style=invis`
//! and the graph background `bgcolor`.  The helpers are used by the
//! `d2-ports` engine when its `paint=visibility` option (or the `paint`
//! graph attribute) is enabled.  They are written to be reusable by TALA as
//! well; TALA's existing default geometry is intentionally left untouched.
#![cfg_attr(not(feature = "layout-d2-ports"), allow(dead_code))]
use crate::cgraph::model::{AttrCat, Graph};

/// Alpha range (low, high) of a DOT paint value.  Unspecified and theme-like
/// paints are opaque; `transparent`/`none` and alpha-zero colors are clear.
pub(crate) fn alpha_range(raw: Option<&str>) -> (u8, u8) {
    let Some(raw) = raw else {
        return (255, 255);
    };
    let raw = raw.trim();
    if raw.is_empty() {
        return (255, 255);
    }
    // d2 gradients are colon-separated color stops; take the range over stops.
    if raw.contains(':') {
        let mut low = 255u8;
        let mut high = 0u8;
        for stop in raw.split(':') {
            let (a, _) = alpha_of(stop);
            low = low.min(a);
            high = high.max(a);
        }
        return (low, high);
    }
    let (a, _) = alpha_of(raw);
    (a, a)
}

fn alpha_of(raw: &str) -> (u8, u8) {
    let s = raw.trim();
    let lower = s.to_ascii_lowercase();
    if lower == "transparent" || lower == "none" || lower == "invis" {
        return (0, 255);
    }
    if let Some(hex) = s.strip_prefix('#') {
        let bytes: Vec<u8> = hex.bytes().collect();
        let hexval = |c: u8| -> Option<u8> {
            match c {
                b'0'..=b'9' => Some(c - b'0'),
                b'a'..=b'f' => Some(c - b'a' + 10),
                b'A'..=b'F' => Some(c - b'A' + 10),
                _ => None,
            }
        };
        let pair = |i: usize| -> Option<u8> {
            Some(hexval(*bytes.get(i)?)? * 16 + hexval(*bytes.get(i + 1)?)?)
        };
        match bytes.len() {
            3 => {
                if bytes.iter().all(|c| hexval(*c).is_some()) {
                    return (255, 255);
                }
            }
            4 => {
                if let Some(a) = hexval(bytes[3]) {
                    return (a * 17, 255);
                }
            }
            6 => return (255, 255),
            8 => {
                if let Some(a) = pair(6) {
                    return (a, 255);
                }
            }
            _ => {}
        }
        return (255, 255);
    }
    if lower.starts_with("rgba(") || lower.starts_with("rgb(") {
        let inner = s
            .split_once('(')
            .map(|(_, r)| r.trim_end_matches(')'))
            .unwrap_or("");
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if lower.starts_with("rgba(") && parts.len() == 4 {
            let a = parts[3].parse::<f64>().unwrap_or(1.0);
            let a = if a <= 1.0 { a * 255.0 } else { a };
            return (a.round().clamp(0.0, 255.0) as u8, 255);
        }
        return (255, 255);
    }
    (255, 255)
}

fn style_has_invis(g: &Graph, id: usize) -> bool {
    g.node_attr(id, "style")
        .map(|s| {
            s.split(',').any(|p| {
                matches!(
                    p.trim().to_ascii_lowercase().as_str(),
                    "invis" | "invisible"
                )
            })
        })
        .unwrap_or(false)
}

fn opacity_of(g: &Graph, id: usize) -> f64 {
    g.node_attr(id, "opacity")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .unwrap_or(1.0)
}

/// Invisible label: empty, transparent font color, or hidden style.
pub(crate) fn invisible_label(g: &Graph, id: usize) -> bool {
    if style_has_invis(g, id) {
        return true;
    }
    let label = g.node_attr(id, "label").unwrap_or("");
    if label.is_empty() {
        return true;
    }
    if g.node_attr(id, "label")
        .map(|s| s.starts_with('<'))
        .unwrap_or(false)
    {
        return false;
    }
    let (_, high) = alpha_range(g.node_attr(id, "fontcolor"));
    high == 0
}

fn has_non_body_visuals(g: &Graph, id: usize) -> bool {
    for attr in ["image", "icon", "avatar", "href", "URL", "tooltip"] {
        if g.node_attr(id, attr).is_some_and(|v| !v.is_empty()) {
            return true;
        }
    }
    let shape = g.node_attr(id, "shape").unwrap_or("").to_ascii_lowercase();
    matches!(
        shape.as_str(),
        "image" | "class" | "sql" | "table" | "code" | "record" | "mrecord"
    )
}

/// d2 `BodyOnly`: hiding the body would leave no visible content.
pub(crate) fn body_only(g: &Graph, id: usize) -> bool {
    invisible_label(g, id) && !has_non_body_visuals(g, id)
}

/// Invisible outline: hidden style, zero penwidth, or transparent paint.
pub(crate) fn invisible_outline(g: &Graph, id: usize) -> bool {
    if style_has_invis(g, id) {
        return true;
    }
    if let Some(raw) = g.node_attr(id, "penwidth") {
        if let Ok(w) = raw.trim().parse::<f64>() {
            if w <= 0.0 {
                return true;
            }
        }
    }
    let stroke = g
        .node_attr(id, "color")
        .or_else(|| g.node_attr(id, "stroke"));
    let (_, high) = alpha_range(stroke);
    high == 0
}

fn has_fill_pattern(g: &Graph, id: usize) -> bool {
    if let Some(style) = g.node_attr(id, "style") {
        if style.split(',').any(|p| {
            let p = p.trim().to_ascii_lowercase();
            p == "filled" || p == "diagonals" || p == "wedged"
        }) && g.node_attr(id, "fillcolor").is_some()
        {
            return false;
        }
    }
    if let Some(pattern) = g.node_attr(id, "fillpattern") {
        return !pattern.trim().is_empty() && !pattern.eq_ignore_ascii_case("none");
    }
    false
}

/// Neither fill nor outline paints the body.
pub(crate) fn unpainted_body(g: &Graph, id: usize) -> bool {
    if style_has_invis(g, id) {
        return true;
    }
    let (_, high) = alpha_range(g.node_attr(id, "fillcolor"));
    high == 0 && invisible_outline(g, id) && !has_fill_pattern(g, id)
}

fn solid_rgba(raw: Option<&str>) -> Option<(u8, u8, u8)> {
    let raw = raw?.trim();
    if raw.is_empty() || raw.contains(':') {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if matches!(lower.as_str(), "transparent" | "none" | "invis") {
        return None;
    }
    if let Some(hex) = raw.strip_prefix('#') {
        let bytes: Vec<u8> = hex.bytes().collect();
        let hv = |c: u8| -> Option<u8> {
            match c {
                b'0'..=b'9' => Some(c - b'0'),
                b'a'..=b'f' => Some(c - b'a' + 10),
                b'A'..=b'F' => Some(c - b'A' + 10),
                _ => None,
            }
        };
        let pair =
            |i: usize| -> Option<u8> { Some(hv(*bytes.get(i)?)? * 16 + hv(*bytes.get(i + 1)?)?) };
        return match bytes.len() {
            6 => Some((pair(0)?, pair(2)?, pair(4)?)),
            8 if pair(6)? == 255 => Some((pair(0)?, pair(2)?, pair(4)?)),
            3 => Some((hv(bytes[0])? * 17, hv(bytes[1])? * 17, hv(bytes[2])? * 17)),
            4 if hv(bytes[3])? == 0xf => {
                Some((hv(bytes[0])? * 17, hv(bytes[1])? * 17, hv(bytes[2])? * 17))
            }
            _ => None,
        };
    }
    let named = match lower.as_str() {
        "white" => Some((255, 255, 255)),
        "black" => Some((0, 0, 0)),
        "red" => Some((255, 0, 0)),
        "green" => Some((0, 128, 0)),
        "blue" => Some((0, 0, 255)),
        "gray" | "grey" => Some((128, 128, 128)),
        "lightgray" | "lightgrey" => Some((211, 211, 211)),
        "darkgray" | "darkgrey" => Some((169, 169, 169)),
        "silver" => Some((192, 192, 192)),
        "yellow" => Some((255, 255, 0)),
        "orange" => Some((255, 165, 0)),
        "purple" => Some((128, 0, 128)),
        "navy" => Some((0, 0, 128)),
        "teal" => Some((0, 128, 128)),
        "lime" => Some((0, 255, 0)),
        "aqua" | "cyan" => Some((0, 255, 255)),
        "maroon" => Some((128, 0, 0)),
        "olive" => Some((128, 128, 0)),
        "fuchsia" | "magenta" => Some((255, 0, 255)),
        _ => None,
    };
    named
}

/// Matching background: opaque fill and invisible/same outline matching the
/// enclosing painted background (graph `bgcolor` in graphviz-rs's flat model).
pub(crate) fn matching_background(g: &Graph, id: usize) -> bool {
    let Some(fill) = solid_rgba(g.node_attr(id, "fillcolor")) else {
        return false;
    };
    if !invisible_outline(g, id) {
        let Some(stroke) = solid_rgba(g.node_attr(id, "color")) else {
            return false;
        };
        if stroke != fill {
            return false;
        }
    }
    let Some(bg) = solid_rgba(g.attr(&[], AttrCat::Graph, "bgcolor")) else {
        return false;
    };
    bg == fill
}

/// Edge visibility from `style=invis`, transparent `color` or `opacity=0`.
pub(crate) fn edge_visible(g: &Graph, ei: usize) -> bool {
    let Some(e) = g.edges.get(ei) else {
        return false;
    };
    if e.attrs.get("style").is_some_and(|s| {
        s.split(',').any(|p| {
            matches!(
                p.trim().to_ascii_lowercase().as_str(),
                "invis" | "invisible" | "hidden"
            )
        })
    }) {
        return false;
    }
    if let Some(op) = e
        .attrs
        .get("opacity")
        .and_then(|s| s.trim().parse::<f64>().ok())
    {
        if op <= 0.0 {
            return false;
        }
    }
    let (_, high) = alpha_range(e.attrs.get("color"));
    high > 0
}

/// Label visibility from `fontcolor` alpha and `style=invis`.
pub(crate) fn edge_label_visible(g: &Graph, ei: usize) -> bool {
    let Some(e) = g.edges.get(ei) else {
        return false;
    };
    if e.attrs.get("style").is_some_and(|s| {
        s.split(',').any(|p| {
            matches!(
                p.trim().to_ascii_lowercase().as_str(),
                "invis" | "invisible" | "hidden"
            )
        })
    }) {
        return false;
    }
    let (_, high) = alpha_range(e.attrs.get("fontcolor"));
    high > 0
}

/// Cluster/frame visibility from subgraph paint attributes.
#[allow(dead_code)]
pub(crate) fn cluster_visible(g: &Graph, path: &[usize]) -> bool {
    let get = |name: &str| {
        g.attr(path, AttrCat::Graph, name)
            .or_else(|| g.subgraph(path).attrs.own.get(name))
    };
    if let Some(style) = get("style") {
        if style.split(',').any(|p| {
            matches!(
                p.trim().to_ascii_lowercase().as_str(),
                "invis" | "invisible" | "hidden"
            )
        }) {
            return false;
        }
    }
    let (_, color_hi) = alpha_range(get("color"));
    let (_, fill_hi) = alpha_range(get("fillcolor"));
    let (_, font_hi) = alpha_range(get("fontcolor"));
    let has_label = get("label").is_some_and(|v| !v.trim().is_empty());
    color_hi > 0 || fill_hi > 0 || (has_label && font_hi > 0)
}

/// Visibility reads paint in the context of one measured graph.
pub(crate) struct Visibility<'a> {
    g: &'a Graph,
    has_edges: Vec<bool>,
}

impl<'a> Visibility<'a> {
    pub(crate) fn new(g: &'a Graph) -> Self {
        let n = g.iter_nodes().count();
        let mut has_edges = vec![false; n];
        for e in &g.edges {
            if e.tail < n {
                has_edges[e.tail] = true;
            }
            if e.head < n {
                has_edges[e.head] = true;
            }
        }
        Visibility { g, has_edges }
    }

    /// d2 `Spacer`: an unpainted body or an isolated box camouflaged against
    /// its background can be ignored as a routing obstacle.
    pub(crate) fn spacer(&self, id: usize) -> bool {
        if !body_only(self.g, id) {
            return false;
        }
        if unpainted_body(self.g, id) {
            return true;
        }
        if self.has_edges.get(id).copied().unwrap_or(false) {
            return false;
        }
        if has_fill_pattern(self.g, id) || opacity_of(self.g, id) < 1.0 {
            return false;
        }
        matching_background(self.g, id)
    }

    /// d2 `Step`: (opaque face covers adjacent decorations, unpainted body).
    #[allow(dead_code)]
    pub(crate) fn step(&self, id: usize) -> (bool, bool) {
        let (low, high) = alpha_range(self.g.node_attr(id, "fillcolor"));
        let opacity = opacity_of(self.g, id);
        let covers = 255.0 - low as f64 * opacity <= 3.0;
        let unpainted = high == 0 && invisible_outline(self.g, id) && !has_fill_pattern(self.g, id);
        (covers, unpainted)
    }
}
