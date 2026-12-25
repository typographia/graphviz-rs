//! Plain (non-HTML-like) text labels — port of `lib/common/labels.c`
use crate::cgraph::model::{AttrCat, Graph, GraphKind, NodeId};
use crate::common::textspan::{Font, LINESPACING, textspan_size_from_bytes};
#[derive(Clone, Debug)]
pub struct TextLabel {
    pub text: String,
    pub fontsize: f64,
    pub fontname: String,
    pub fontcolor: String,
    pub html: bool,
    pub dimen: (f64, f64),
    pub space: (f64, f64),
    pub pos: (f64, f64),
    pub valign: char,
    pub set: bool,
    pub spans: Vec<Span>,
    pub html_label: Option<super::html::Label>,
}
pub fn project_latin1(s: &str) -> Vec<u8> {
    if s.is_ascii() {
        return s.as_bytes().to_vec();
    }
    s.chars().map_collect(|c| {
        debug_assert!(
            c as u32 <= 0xFF,
            "model holds a char above U+00FF: non-Latin-1 projection"
        );
        c as u8
    })
}
#[derive(Clone, Debug)]
pub struct Span {
    pub text: String,
    pub just: char,
    pub font: Font,
    pub size: (f64, f64),
    pub yoffset_layout: f64,
    pub yoffset_centerline: f64,
}
impl Default for TextLabel {
    fn default() -> Self {
        TextLabel {
            text: String::new(),
            fontsize: 14.0,
            fontname: String::new(),
            fontcolor: String::new(),
            html: false,
            dimen: (0.0, 0.0),
            space: (0.0, 0.0),
            pos: (0.0, 0.0),
            valign: 'c',
            set: false,
            spans: Vec::new(),
            html_label: None,
        }
    }
}
/// Shared cluster-label bootstrap for layout engines that only need the raw
/// label text and its measured dimensions.  An absent or empty label yields
/// `None`; diagnostics are collected quietly because these engines publish
/// their own warnings elsewhere.
pub fn bootstrap_cluster_label(graph: &Graph, path: &[usize]) -> Option<(String, (f64, f64))> {
    let raw = graph.subgraph(path).attrs.own.get("label")?.to_string();
    if raw.is_empty() {
        return None;
    }
    let font = graph_font_at(graph, path);
    let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
    let label = make_graph_label_at(graph, path, &raw, &font, &mut quiet);
    Some((raw, label.dimen))
}
pub fn note_cluster_label_metrics(graph: &Graph, path: &[usize]) -> Option<String> {
    let text = graph.subgraph(path).attrs.own.get("label")?;
    if text.is_empty() {
        return None;
    }
    let font = graph_font_at(graph, path);
    crate::common::textspan::metrics_notice(&font.name)
}
pub fn note_graph_label_metrics(graph: &Graph) {
    let Some(text) = graph.attr(&[], AttrCat::Graph, "label") else {
        return;
    };
    if text.is_empty() {
        return;
    }
    let font = graph_font(graph);
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        ..TextLabel::default()
    };
    make_simple_label(&font, text, &mut out);
}
pub fn late_double_node(graph: &Graph, id: NodeId, name: &str, dflt: f64, min: f64) -> f64 {
    match graph.node_attr(id, name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
pub fn late_int_node(graph: &Graph, id: NodeId, name: &str, dflt: i64, min: i64) -> i64 {
    match graph.node_attr(id, name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtol(raw) {
            Some(v) if v <= i32::MAX as i64 => v.max(min),
            _ => dflt,
        },
        _ => dflt,
    }
}
pub fn late_string_node<'a>(graph: &'a Graph, id: NodeId, name: &str, dflt: &'a str) -> &'a str {
    match graph.node_attr(id, name) {
        Some(raw) => raw,
        None => dflt,
    }
}
pub fn late_nnstring_node(graph: &Graph, id: NodeId, name: &str, dflt: &str) -> String {
    match graph.node_attr(id, name) {
        Some(raw) if !raw.is_empty() => (*raw).to_string(),
        _ => dflt.to_string(),
    }
}
fn c_strtod_prefix(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+') | Some(b'-')) {
        i += 1;
    }
    let mut digits = 0;
    while matches!(b.get(i), Some(c) if c.is_ascii_digit()) {
        i += 1;
        digits += 1;
    }
    if matches!(b.get(i), Some(b'.')) {
        i += 1;
        while matches!(b.get(i), Some(c) if c.is_ascii_digit()) {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let mut end = i;
    if matches!(b.get(i), Some(b'e') | Some(b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+') | Some(b'-')) {
            j += 1;
        }
        let exp = b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
        if exp > 0 {
            end = j + exp;
        }
    }
    s[..end].parse::<f64>().ok()
}
pub fn c_atoi(s: &str) -> i32 {
    let b = s.as_bytes();
    let start = b
        .iter()
        .position(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .unwrap_or(b.len());
    let (negative, digits_at) = match b.get(start) {
        Some(b'-') => (true, start + 1),
        Some(b'+') => (false, start + 1),
        _ => (false, start),
    };
    let count = b[digits_at..]
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .count();
    if count == 0 {
        return 0;
    }
    let digits = std::str::from_utf8(&b[digits_at..digits_at + count]).expect("ascii digits");
    let value: i64 = if negative {
        digits.parse::<i64>().map(|v| -v).unwrap_or(i64::MIN)
    } else {
        digits.parse().unwrap_or(i64::MAX)
    };
    value as i32
}
pub fn c_atof(s: &str) -> Option<f64> {
    c_strtod_prefix(s.trim_start())
}
pub fn make_node_xlabel(
    graph: &Graph,
    id: NodeId,
    font: &FontInfo,
    raw: &str,
    l_str: Option<&str>,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    let html = graph.node(id).attrs.is_html("xlabel");
    let mark = diag.mark();
    let out = make_html_or_plain_label(graph, id, font, raw, html, l_str, diag);
    if diag.since(mark) {
        diag.prev(&format!("in label of node {}\n", graph.node(id).name));
    }
    out
}
pub fn make_html_or_plain_label(
    graph: &Graph,
    id: NodeId,
    font: &FontInfo,
    raw: &str,
    html: bool,
    l_str: Option<&str>,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    if !(html && !raw.is_empty()) {
        return make_plain_label(graph, id, font, raw, true, l_str);
    }
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    let Some(mut parsed) = super::html::parse(raw, super::html::charset_to_str(graph), diag) else {
        out.text = raw.to_string();
        return out;
    };
    let mut env = super::html::Env {
        size: font.size,
        name: font.name.clone(),
        color: font.color.clone(),
        subst: super::html::SubstCtx::node(&graph.name, &graph.node(id).name),
        graph,
        diag,
    };
    if let Some(l) = l_str {
        env.subst.l_str = l.to_string();
    }
    let dimen = match &mut parsed {
        super::html::Label::Txt(t) => {
            super::html::size_html_txt(t, &env);
            super::html::finish_txt_box(t)
        }
        super::html::Label::Tbl(t) => {
            super::html::size_html_tbl(t, &env);
            super::html::finish_tbl_box(
                t,
                super::html::get_pen_color(
                    graph.node_attr(id, "pencolor"),
                    graph.node_attr(id, "color"),
                ),
            )
        }
        super::html::Label::Img(img) => super::html::size_image_cell(img, &env),
    };
    out.html = true;
    out.html_label = Some(parsed);
    out.dimen = dimen;
    out.text = raw.to_string();
    out
}
pub fn make_plain_label(
    graph: &Graph,
    id: NodeId,
    font: &FontInfo,
    text: &str,
    substitute: bool,
    l_str: Option<&str>,
) -> TextLabel {
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    if text.is_empty() {
        return out;
    }
    let text = if substitute {
        let s = subst_obj_node(graph, id, text, l_str, false);
        convert_charset(graph, &s)
    } else {
        convert_charset(graph, text)
    };
    let text = text.iter().map_collect_string(|&b| b as char);
    out.text.clone_from(&text);
    make_simple_label(font, &text, &mut out);
    out
}
fn convert_charset(graph: &Graph, s: &str) -> Vec<u8> {
    convert_charset_with(
        graph.name.as_str(),
        super::html::charset_is_latin1(graph),
        s,
    )
}
pub(crate) fn convert_charset_with(graph_name: &str, latin1: bool, s: &str) -> Vec<u8> {
    if latin1 {
        {
            let mut bytes = Vec::with_capacity(s.len());
            for ch in s.chars() {
                let v = ch as u32;
                debug_assert!(v <= 0xFF, "non-Latin-1 projection");
                bytes.push(v as u8);
            }
            latin1_to_utf8(&bytes)
        }
    } else {
        let name = if graph_name.is_empty() {
            "%1"
        } else {
            graph_name
        };
        html_entity_utf8_g(s, name)
    }
}
pub fn preprocess_charset(graph: &Graph, s: &str) -> String {
    convert_charset(graph, s)
        .iter()
        .map_collect_string(|&b| b as char)
}
pub(crate) fn latin1_to_utf8(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let mut v = u32::from(bytes[i]);
        i += 1;
        if v == u32::from(b'&') {
            match html_entity(&bytes[i..]) {
                Some((val, used)) => {
                    v = val;
                    i += used;
                }
                None => v = u32::from(b'&'),
            }
        }
        if v < 0x7F {
            out.push(v as u8);
        } else if v < 0x07FF {
            out.push(((v >> 6) | 0xC0) as u8);
            out.push(((v & 0x3F) | 0x80) as u8);
        } else {
            out.push(((v >> 12) | 0xE0) as u8);
            out.push((((v >> 6) & 0x3F) | 0x80) as u8);
            out.push(((v & 0x3F) | 0x80) as u8);
        }
    }
    out
}
pub(crate) fn expat_latin1_to_utf8(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &b in bytes {
        if b < 0x80 {
            out.push(b);
        } else {
            out.push(0xC0 | (b >> 6));
            out.push(0x80 | (b & 0x3F));
        }
    }
    out
}
#[derive(Clone)]
pub struct FontInfo {
    pub size: f64,
    pub name: String,
    pub color: String,
}
pub fn node_font(graph: &Graph, id: NodeId) -> FontInfo {
    FontInfo {
        size: late_double_node(graph, id, "fontsize", 14.0, 1.0),
        name: late_nnstring_node(graph, id, "fontname", "Times-Roman"),
        color: late_nnstring_node(graph, id, "fontcolor", "black"),
    }
}
pub const DEFAULT_FONTSIZE: f64 = 14.0;
pub const MIN_FONTSIZE: f64 = 1.0;
pub(crate) fn clobber_alias(values: [&str; 3]) -> Option<&str> {
    values.iter().rev().copied().find(|v| v.starts_with('%'))
}
pub fn subst_obj_node(
    graph: &Graph,
    id: NodeId,
    s: &str,
    l_str: Option<&str>,
    esc_backslash: bool,
) -> String {
    let alias = clobber_alias([&graph.name, graph.node(id).name.as_str(), ""]);
    fn pick<'a>(alias: Option<&'a str>, v: &'a str) -> &'a str {
        match alias {
            Some(w) if v.starts_with('%') => w,
            _ => v,
        }
    }
    let g_str = pick(alias, &graph.name);
    let n_str = pick(alias, &graph.node(id).name);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(g_str),
                    'L' => match l_str {
                        Some(t) => out.push_str(t),
                        None => out.push_str("\\L"),
                    },
                    'N' => out.push_str(n_str),
                    'E' => {}
                    'T' => out.push_str("\\T"),
                    'H' => out.push_str("\\H"),
                    '\\' => {
                        if esc_backslash {
                            out.push('\\');
                        } else {
                            out.push_str("\\\\");
                        }
                    }
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}
pub fn subst_obj_graph(
    graph_name: &str,
    l_str: Option<&str>,
    s: &str,
    esc_backslash: bool,
) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(graph_name),
                    'L' => match l_str {
                        Some(t) => out.push_str(t),
                        None => out.push_str("\\L"),
                    },
                    'E' => {}
                    'N' | 'T' | 'H' => {
                        out.push('\\');
                        out.push(next);
                    }
                    '\\' => {
                        if esc_backslash {
                            out.push('\\');
                        } else {
                            out.push_str("\\\\");
                        }
                    }
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}
pub fn subst_obj_edge(
    graph: &Graph,
    e: &crate::cgraph::model::Edge,
    s: &str,
    l_str: Option<&str>,
    esc_backslash: bool,
) -> String {
    let (_, _, tp) = crate::common::shape::chk_port(e.attrs.get("tailport").unwrap_or(""));
    let (_, _, hp) = crate::common::shape::chk_port(e.attrs.get("headport").unwrap_or(""));
    let alias = clobber_alias([
        graph.name.as_str(),
        graph.node(e.tail).name.as_str(),
        graph.node(e.head).name.as_str(),
    ]);
    fn pick<'a>(alias: Option<&'a str>, v: &'a str) -> &'a str {
        match alias {
            Some(w) if v.starts_with('%') => w,
            _ => v,
        }
    }
    let g_str = pick(alias, &graph.name);
    let t_str = pick(alias, &graph.node(e.tail).name);
    let h_str = pick(alias, &graph.node(e.head).name);
    let arrow = if matches!(graph.kind, GraphKind::Digraph) {
        "->"
    } else {
        "--"
    };
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(g_str),
                    'E' => {
                        out.push_str(t_str);
                        if !tp.is_empty() {
                            out.push(':');
                            out.push_str(&tp);
                        }
                        out.push_str(arrow);
                        out.push_str(h_str);
                        if !hp.is_empty() {
                            out.push(':');
                            out.push_str(&hp);
                        }
                    }
                    'T' => out.push_str(t_str),
                    'H' => out.push_str(h_str),
                    'L' => match l_str {
                        Some(t) => out.push_str(t),
                        None => out.push_str("\\L"),
                    },
                    'N' => {
                        out.push('\\');
                        out.push(next);
                    }
                    '\\' => {
                        if esc_backslash {
                            out.push('\\');
                        } else {
                            out.push_str("\\\\");
                        }
                    }
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}
pub static ENTITIES: std::sync::LazyLock<Vec<(&'static str, u32)>> =
    std::sync::LazyLock::new(|| {
        const DATA: &[u8] = include_bytes!("entities.bin");
        let count = u16::from_le_bytes([DATA[0], DATA[1]]) as usize;
        let names_len = u16::from_le_bytes([DATA[2], DATA[3]]) as usize;
        let names = &DATA[4..4 + names_len];
        let values = &DATA[4 + names_len..];
        let mut out: Vec<(&'static str, u32)> = Vec::with_capacity(count);
        let mut start = 0usize;
        for i in 0..count {
            let mut end = start;
            while names[end] != 0 {
                end += 1;
            }
            let name = std::str::from_utf8(&names[start..end]).unwrap_or("");
            let v = u16::from_le_bytes([values[i * 2], values[i * 2 + 1]]) as u32;
            out.push((name, v));
            start = end + 1;
        }
        out
    });
pub(crate) fn html_entity(s: &[u8]) -> Option<(u32, usize)> {
    if s.first() == Some(&b'#') {
        let hex = s.get(1) == Some(&b'x') || s.get(1) == Some(&b'X');
        let mut n: i32 = 0;
        let mut i = if hex { 2 } else { 1 };
        let mut terminated = false;
        while i < 8 {
            let byte = match s.get(i) {
                Some(&b) => b,
                None => break,
            };
            if byte == b';' {
                terminated = true;
                break;
            }
            if hex {
                let digit = match byte {
                    b'A'..=b'F' => byte - b'A' + 10,
                    b'a'..=b'f' => byte - b'a' + 10,
                    b'0'..=b'9' => byte - b'0',
                    _ => break,
                };
                n = n * 16 + digit as i32;
            } else if byte.is_ascii_digit() {
                n = n * 10 + (byte - b'0') as i32;
            } else {
                break;
            }
            i += 1;
        }
        if terminated {
            return Some((n as u32, i + 1));
        }
        return None;
    }
    let mut i = 0;
    while i < 8 {
        let byte = match s.get(i) {
            Some(&b) => b,
            None => break,
        };
        if byte == b';' {
            if i > 0
                && let Some(cp) = entity_value(&s[..i])
            {
                return Some((cp, i + 1));
            }
            return None;
        }
        i += 1;
    }
    None
}
pub(crate) fn entity_value(name: &[u8]) -> Option<u32> {
    let name = std::str::from_utf8(name).ok()?;
    let entities = &*ENTITIES;
    entities
        .binary_search_by(|(key, _)| (*key).as_bytes().cmp(name.as_bytes()))
        .ok()
        .map(|i| entities[i].1)
}
pub fn html_entity_utf8(s: &str) -> Vec<u8> {
    html_entity_utf8_g(s, "")
}
pub fn html_entity_utf8_g(s: &str, graph_name: &str) -> Vec<u8> {
    let warned_key = format!("utf8-notice:{graph_name}");
    let warn = |text: String| {
        if crate::common::graph_once(&warned_key) {
            crate::common::warn_stderr(&text);
        }
    };
    let s = project_latin1(s);
    let mut xb: Vec<u8> = Vec::with_capacity(s.len());
    let mut i = 0usize;
    while i < s.len() {
        let c = s[i];
        let uc: usize = if c < 0xC0 {
            0
        } else if c < 0xE0 {
            1
        } else if c < 0xF0 {
            2
        } else if c < 0xF8 {
            3
        } else {
            warn(format!(
                "UTF8 codes > 4 bytes are not currently supported (graph {graph_name}) - treated as Latin-1. Perhaps \"-Gcharset=latin1\" is needed?\n"
            ));
            usize::MAX
        };
        if uc == 0 && c == b'&' {
            if let Some((v, used)) = html_entity(&s[i + 1..]) {
                if v == 0 {
                    xb.push(b'&');
                } else if v < 0x7F {
                    xb.push(v as u8);
                } else if v < 0x07FF {
                    xb.push(((v >> 6) | 0xC0) as u8);
                    xb.push(((v & 0x3F) | 0x80) as u8);
                } else {
                    xb.push(((v >> 12) | 0xE0) as u8);
                    xb.push((((v >> 6) & 0x3F) | 0x80) as u8);
                    xb.push(((v & 0x3F) | 0x80) as u8);
                }
                i += 1 + used;
                continue;
            }
            xb.push(b'&');
            i += 1;
            continue;
        }
        if uc > 0 {
            let mut ok = uc != usize::MAX;
            let mut seq: Vec<u8> = vec![c];
            for k in 1..=uc.min(3) {
                match s.get(i + k) {
                    Some(&b) if (b & 0xC0) == 0x80 => {
                        seq.push(b);
                    }
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                xb.extend_from_slice(&seq);
                i += 1 + uc;
                continue;
            }
            if uc != usize::MAX {
                warn(format!(
                    "Invalid {}-byte UTF8 found in input of graph {graph_name} - treated as Latin-1. Perhaps \"-Gcharset=latin1\" is needed?\n",
                    uc + 1
                ));
            }
            xb.extend_from_slice(&[0xC0 | (c >> 6), 0x80 | (c & 0x3F)]);
            i += 1;
            continue;
        }
        xb.push(c);
        i += 1;
    }
    xb
}
pub(crate) fn make_simple_text_label(font: &FontInfo, text: &str) -> TextLabel {
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    out.text = text.to_string();
    make_simple_label(font, text, &mut out);
    out
}
fn make_simple_label(font: &FontInfo, text: &str, out: &mut TextLabel) {
    out.dimen = (0.0, 0.0);
    if text.is_empty() {
        return;
    }
    let bytes = text.as_bytes();
    let mut line: Vec<u8> = Vec::new();
    let mut i = 0usize;
    let store = |line: &Vec<u8>, just: char, out: &mut TextLabel| {
        let text = String::from_utf8_lossy(line).to_string();
        let mut span = Span {
            text: text.clone(),
            just,
            font: Font {
                name: font.name.clone(),
                size: font.size,
                flags: 0,
            },
            size: (0.0, 0.0),
            yoffset_layout: 0.0,
            yoffset_centerline: 0.0,
        };
        if !text.is_empty() {
            let bytes = project_latin1(&text);
            let measured = textspan_size_from_bytes(&bytes, &span.font);
            span.size = measured.size;
            span.yoffset_layout = measured.yoffset_layout;
            span.yoffset_centerline = measured.yoffset_centerline;
        } else {
            span.size = (0.0, (font.size * LINESPACING) as i64 as f64);
        }
        out.dimen.0 = out.dimen.0.max(span.size.0);
        out.dimen.1 += span.size.1;
        out.spans.push(span);
    };
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\\' {
            match bytes.get(i + 1) {
                Some(&t) if t == b'n' || t == b'l' || t == b'r' => {
                    store(&line, t as char, out);
                    line.clear();
                    i += 2;
                    continue;
                }
                Some(&t) => {
                    line.push(t);
                    i += 2;
                    continue;
                }
                None => {
                    i += 1;
                    continue;
                }
            }
        }
        if c == b'\n' {
            store(&line, 'n', out);
            line.clear();
            i += 1;
            continue;
        }
        line.push(c);
        i += 1;
    }
    if !line.is_empty() {
        store(&line, 'n', out);
    }
    out.space = out.dimen;
}
pub fn make_edge_label(
    graph: &Graph,
    e: &crate::cgraph::model::Edge,
    font: &FontInfo,
    raw: &str,
    main: Option<&str>,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    make_edge_label_named(graph, e, font, raw, main, "label", diag)
}
pub fn make_edge_label_named(
    graph: &Graph,
    e: &crate::cgraph::model::Edge,
    font: &FontInfo,
    raw: &str,
    main: Option<&str>,
    attr: &str,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    if raw.is_empty() {
        return out;
    }
    if e.attrs.is_html(attr) {
        out.html = true;
        out.text = raw.to_string();
        match super::html::parse(raw, super::html::charset_to_str(graph), diag) {
            Some(mut parsed) => {
                let env = super::html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                    subst: super::html::SubstCtx::edge(
                        &graph.name,
                        &graph.node(e.tail).name,
                        &graph.node(e.head).name,
                        matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph),
                    ),
                    graph,
                    diag: &*diag,
                };
                let dimen = match &mut parsed {
                    super::html::Label::Txt(t) => {
                        super::html::size_html_txt(t, &env);
                        super::html::finish_txt_box(t)
                    }
                    super::html::Label::Tbl(t) => {
                        super::html::size_html_tbl(t, &env);
                        super::html::finish_tbl_box(
                            t,
                            super::html::get_pen_color(
                                e.attrs.get("pencolor"),
                                e.attrs.get("color"),
                            ),
                        )
                    }
                    super::html::Label::Img(img) => super::html::size_image_cell(img, &env),
                };
                out.html_label = Some(parsed);
                out.dimen = dimen;
                if matches!(out.html_label, Some(super::html::Label::Tbl(_))) {
                    out.text = "<TABLE>".to_string();
                }
                if diag.raised() {
                    diag.prev(&format!(
                        "in label of edge {} {} {}\n",
                        graph.node(e.tail).name,
                        if matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph) {
                            "->"
                        } else {
                            "--"
                        },
                        graph.node(e.head).name
                    ));
                }
            }
            None => {
                out.html = false;
                out.text = raw.to_string();
                diag.prev(&format!(
                    "in label of edge {} {} {}\n",
                    graph.node(e.tail).name,
                    if matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph) {
                        "->"
                    } else {
                        "--"
                    },
                    graph.node(e.head).name
                ));
            }
        }
        return out;
    }
    let tail_name = graph.node(e.tail).name.clone();
    let head_name = graph.node(e.head).name.clone();
    let alias = clobber_alias([&graph.name, &tail_name, &head_name]);
    fn pick<'a>(alias: Option<&'a str>, v: &'a str) -> &'a str {
        match alias {
            Some(w) if v.starts_with('%') => w,
            _ => v,
        }
    }
    let g_name = pick(alias, &graph.name).to_string();
    let tail_name = pick(alias, &tail_name).to_string();
    let head_name = pick(alias, &head_name).to_string();
    let directed = matches!(graph.kind, crate::cgraph::model::GraphKind::Digraph);
    let arrow = if directed { "->" } else { "--" };
    let e_str = format!("{}{}{}", tail_name, arrow, head_name);
    let converted = html_entity_utf8(&subst_edge(
        raw, &g_name, &tail_name, &head_name, &e_str, main,
    ));
    let text = converted.iter().map_collect_string(|&b| b as char);
    out.text.clone_from(&text);
    make_simple_label(font, &text, &mut out);
    out
}
fn subst_edge(
    s: &str,
    graph_name: &str,
    tail: &str,
    head: &str,
    e_str: &str,
    l_str: Option<&str>,
) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(graph_name),
                    'L' => match l_str {
                        Some(t) => out.push_str(t),
                        None => out.push_str("\\L"),
                    },
                    'E' => out.push_str(e_str),
                    'T' => out.push_str(tail),
                    'H' => out.push_str(head),
                    'N' => out.push_str("\\N"),
                    '\\' => out.push_str("\\\\"),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}
pub fn graph_font(graph: &Graph) -> FontInfo {
    graph_font_at(graph, &[])
}
pub fn graph_font_at(graph: &Graph, path: &[usize]) -> FontInfo {
    let size = late_double_graph_at(graph, path, "fontsize", 14.0, 1.0);
    let name = match graph.attr(path, AttrCat::Graph, "fontname") {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => "Times-Roman".to_string(),
    };
    let color = match graph.attr(path, AttrCat::Graph, "fontcolor") {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => "black".to_string(),
    };
    FontInfo { size, name, color }
}
fn late_double_graph_at(graph: &Graph, path: &[usize], name: &str, dflt: f64, min: f64) -> f64 {
    if graph.attr_def(path, AttrCat::Graph, name).is_none() {
        return dflt;
    }
    match graph.attr(path, AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match c_atof(raw) {
            Some(v) if v < min => min,
            Some(v) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
pub fn make_graph_label(
    graph: &Graph,
    font: &FontInfo,
    raw: &str,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    make_graph_label_at(graph, &[], raw, font, diag)
}
pub fn make_graph_label_at(
    graph: &Graph,
    path: &[usize],
    raw: &str,
    font: &FontInfo,
    diag: &mut super::html::HtmlDiag,
) -> TextLabel {
    let mut out = TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..TextLabel::default()
    };
    if raw.is_empty() {
        return out;
    }
    let sg = graph.subgraph(path);
    let is_html = sg.attrs.own.is_html("label")
        || graph
            .attr_def(path, AttrCat::Graph, "label")
            .is_some_and(|d| d.html);
    if is_html {
        out.html = true;
        match super::html::parse(raw, super::html::charset_to_str(graph), diag) {
            Some(mut parsed) => {
                let env = super::html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                    subst: super::html::SubstCtx::graph(&sg.name),
                    graph,
                    diag,
                };
                let dimen = match &mut parsed {
                    super::html::Label::Txt(t) => {
                        super::html::size_html_txt(t, &env);
                        super::html::finish_txt_box(t)
                    }
                    super::html::Label::Tbl(t) => {
                        super::html::size_html_tbl(t, &env);
                        super::html::finish_tbl_box(
                            t,
                            super::html::get_pen_color(
                                sg.attr(&[], AttrCat::Graph, "pencolor"),
                                sg.attr(&[], AttrCat::Graph, "color"),
                            ),
                        )
                    }
                    super::html::Label::Img(src) => super::html::size_image_cell(src, &env),
                };
                out.html_label = Some(parsed);
                out.dimen = dimen;
                if matches!(out.html_label, Some(super::html::Label::Tbl(_))) {
                    out.text = "<TABLE>".to_string();
                } else {
                    out.text = raw.to_string();
                }
                if diag.raised() {
                    diag.prev(&format!("in label of graph {}\n", sg.name));
                }
            }
            None => {
                out.html = false;
                out.text = raw.to_string();
                diag.prev(&format!("in label of graph {}\n", sg.name));
            }
        }
        return out;
    }
    let substituted = subst_obj_graph_name(&sg.name, raw);
    let converted = html_entity_utf8(&substituted);
    let text = converted.iter().map_collect_string(|&b| b as char);
    out.text.clone_from(&text);
    make_simple_label(font, &text, &mut out);
    out
}
fn subst_obj_graph_name(graph_name: &str, s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some(next) => {
                chars.next();
                match next {
                    'G' => out.push_str(graph_name),
                    'E' => {}
                    'L' | 'N' | 'T' | 'H' => {
                        out.push('\\');
                        out.push(next);
                    }
                    '\\' => out.push_str("\\\\"),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            None => out.push('\\'),
        }
    }
    out
}
use crate::common::iter::IteratorExt as _;

#[cfg(test)]
mod bootstrap_tests {
    use super::bootstrap_cluster_label;

    #[test]
    fn cluster_label_bootstrap_measures_and_skips_empty_labels() {
        let g = crate::cgraph::parser::parse_dot(
            "digraph G { subgraph cluster_a { label=\"Hello\"; a; } subgraph cluster_b { b; } }",
        )
        .expect("parse dot");
        let (raw, dimen) = bootstrap_cluster_label(&g, &[0]).expect("cluster_a label");
        assert_eq!(raw, "Hello");
        assert!(dimen.0 > 0.0 && dimen.1 > 0.0);
        assert!(bootstrap_cluster_label(&g, &[1]).is_none());
        assert!(bootstrap_cluster_label(&g, &[]).is_none());
    }
}
