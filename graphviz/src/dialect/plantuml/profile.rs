use crate::dialect::plantuml::creole::{self, CreoleSize, CreoleSpan};
use crate::dialect::style::{
    PLANTUML_PROFILE_ACTIVATION, PLANTUML_PROFILE_BACKGROUND, PLANTUML_PROFILE_BLACK,
    PLANTUML_PROFILE_BLUE, PLANTUML_PROFILE_DARK, PLANTUML_PROFILE_FILE_BODY,
    PLANTUML_PROFILE_FILE_DETAIL, PLANTUML_PROFILE_FILE_FOLD, PLANTUML_PROFILE_FOLDER_BACK,
    PLANTUML_PROFILE_FOLDER_FRONT, PLANTUML_PROFILE_GRAY, PLANTUML_PROFILE_GROUP,
    PLANTUML_PROFILE_INK, PLANTUML_PROFILE_LIFELINE, PLANTUML_PROFILE_MAROON,
    PLANTUML_PROFILE_NOTE, PLANTUML_PROFILE_PANEL, PLANTUML_PROFILE_RED,
};
use crate::dialect_profile::{DialectProfile, DialectTextMetrics};
use crate::frontends::common::DrawBuilder;
use drawing_ir::text_metrics::MemoizedMetrics;
use drawing_ir::{Attr, Operation};
use std::collections::BTreeMap;

struct Extension<'a> {
    kind: &'a str,
    source: &'a str,
}

fn extension<'a>(ops: &[&'a Operation]) -> Option<Extension<'a>> {
    for op in ops {
        if op.name != "plantuml.extension" {
            continue;
        }
        let Some(Attr::Dict(map)) = op.attrs.get("extension") else {
            continue;
        };
        let kind = match map.get("kind") {
            Some(Attr::Str(kind)) => kind.as_str(),
            _ => continue,
        };
        let source = match map.get("source") {
            Some(Attr::Str(source)) => source.as_str(),
            _ => "",
        };
        return Some(Extension { kind, source });
    }
    None
}

fn text_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> f64 {
    metrics
        .inner()
        .measure_with_family(text, family, size, bold, italic)
        .width
}

fn font_ascent(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> f64 {
    metrics
        .inner()
        .measure_with_family("", family, size, bold, italic)
        .ascent
}

fn canvas_dim(raw: f64) -> f64 {
    if raw.is_finite() && raw > 0.0 {
        ((raw + 1.0) as i32).max(10) as f64
    } else {
        10.0
    }
}

fn points_attr(points: &[(f64, f64)]) -> Attr {
    Attr::Array(
        points
            .iter()
            .flat_map(|(x, y)| [Attr::float(*x), Attr::float(*y)])
            .collect(),
    )
}

fn path_d(segments: &[char], values: &[f64]) -> String {
    let mut out = String::new();
    let mut index = 0usize;
    for cmd in segments {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push(*cmd);
        let count = match cmd {
            'M' | 'L' | 'T' => 2,
            'C' => 6,
            _ => 0,
        };
        for _ in 0..count {
            if let Some(v) = values.get(index) {
                out.push(' ');
                out.push_str(&format!("{v}"));
                index += 1;
            }
        }
    }
    out
}

fn line_geometry(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("line"));
    geometry.insert("points".to_string(), points_attr(&[(x1, y1), (x2, y2)]));
    builder.shape_geometry_styled(id, geometry, "none", stroke, width, &[]);
}

fn polygon_fill_geometry(builder: &mut DrawBuilder, id: String, d: String, fill: &str) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(d));
    builder.shape_geometry_styled(id, geometry, fill, "none", 0.0, &[]);
}

fn path_geometry(builder: &mut DrawBuilder, id: String, d: String, stroke: &str, width: f64) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(d));
    builder.shape_geometry_styled(id, geometry, "none", stroke, width, &[]);
}

fn rounded_rect(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    rx: f64,
    ry: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("rect"));
    geometry.insert("x".to_string(), Attr::float(x));
    geometry.insert("y".to_string(), Attr::float(y));
    geometry.insert("width".to_string(), Attr::float(width));
    geometry.insert("height".to_string(), Attr::float(height));
    geometry.insert("rx".to_string(), Attr::float(rx));
    geometry.insert("ry".to_string(), Attr::float(ry));
    builder.shape_geometry_styled(id, geometry, fill, stroke, stroke_width, &[]);
}

struct WireBlock {
    name: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

struct WireLink {
    x: f64,
    line_start: f64,
    arrow_tip: f64,
    line_end: f64,
}

fn parse_wire(source: &str) -> Option<(Vec<(String, f64, f64)>, Vec<(String, String)>)> {
    let mut blocks = Vec::new();
    let mut links = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('\'') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('*') {
            let rest = rest.trim();
            if rest.is_empty() {
                continue;
            }
            let mut width = 0.0;
            let mut height = 0.0;
            let name = if let Some((head, tail)) = rest.split_once('[') {
                if let Some(end) = tail.find(']') {
                    let dim = &tail[..end];
                    let mut parts = dim.split(['x', '*']);
                    if let (Some(w), Some(h)) = (parts.next(), parts.next()) {
                        width = w.trim().parse().unwrap_or(0.0);
                        height = h.trim().parse().unwrap_or(0.0);
                    }
                }
                head.trim().to_string()
            } else {
                rest.split_whitespace().next().unwrap_or("").to_string()
            };
            if !name.is_empty() {
                blocks.push((name, width, height));
            }
            continue;
        }
        if let Some((from_part, to_part)) = trimmed.split_once("-->") {
            let from = from_part.trim().to_string();
            let to = to_part
                .trim()
                .split(':')
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if !from.is_empty() && !to.is_empty() {
                links.push((from, to));
            }
        }
    }
    if blocks.is_empty() {
        None
    } else {
        Some((blocks, links))
    }
}

fn draw_wire(
    source: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let (raw_blocks, raw_links) = parse_wire(source)?;
    let mut cursor_y = 10.0f64;
    let mut blocks: Vec<WireBlock> = Vec::new();
    let mut prev_height: Option<f64> = None;
    for (name, width, height) in raw_blocks {
        let width = if width > 0.0 { width } else { 100.0 };
        let height = if height > 0.0 { height } else { 100.0 };
        cursor_y += 10.0;
        if let Some(prev) = prev_height {
            cursor_y += prev;
        }
        let y = cursor_y;
        cursor_y += 10.0;
        prev_height = Some(height);
        blocks.push(WireBlock {
            name,
            x: 10.0,
            y,
            width,
            height,
        });
    }
    let mut out_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut vlinks = Vec::new();
    for (from, to) in raw_links {
        let Some(fb) = blocks.iter().find(|b| b.name == from) else {
            continue;
        };
        let Some(tb) = blocks.iter().find(|b| b.name == to) else {
            continue;
        };
        let count = out_counts.entry(from).or_insert(0);
        let x = fb.x + 5.0 + (*count as f64) * 15.0;
        *count += 1;
        let start_y = fb.y + fb.height;
        vlinks.push(WireLink {
            x,
            line_start: start_y + 1.0,
            arrow_tip: tb.y - 2.0,
            line_end: tb.y - 1.0,
        });
    }
    let margin = 10.0f64;
    let font_size = 12.0f64;
    let ascent = font_ascent(metrics, "SansSerif", font_size, false, false);
    let mut max_x = 0.0f64;
    let mut max_y = 0.0f64;
    for bl in &blocks {
        max_x = max_x.max(bl.x + bl.width - 1.0);
        max_y = max_y.max(bl.y + bl.height - 1.0);
        let tw = text_width(metrics, &bl.name, "SansSerif", font_size, false, false);
        max_x = max_x.max(bl.x + 5.0 + tw);
        max_y = max_y.max(bl.y + 1.5);
    }
    let nbsp_tw = text_width(metrics, "\u{00a0}", "SansSerif", font_size, false, false);
    max_x = max_x.max(5.0 + nbsp_tw);
    max_y = max_y.max(1.5);
    for vl in &vlinks {
        max_x = max_x.max(vl.x + 5.0);
        max_y = max_y.max(vl.arrow_tip);
        max_y = max_y.max(vl.line_end);
    }
    for bl in &blocks {
        let rx = bl.x + margin;
        let ry = bl.y + margin;
        builder.shape_typed_styled(
            format!("wire-block:{}", bl.name),
            "rect",
            rx,
            ry,
            bl.width,
            bl.height,
            "none",
            PLANTUML_PROFILE_BLACK,
            1.0,
            &[],
        );
        let tw = text_width(metrics, &bl.name, "SansSerif", font_size, false, false);
        let _ = builder.text_styled(
            format!("wire-label:{}", bl.name),
            rx + 5.0,
            ry + ascent,
            std::slice::from_ref(&bl.name),
            "start",
            font_size,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
        let _ = tw;
    }
    let _ = builder.text_styled(
        "wire-top".to_string(),
        margin + 5.0,
        ascent + margin,
        &["\u{00a0}".to_string()],
        "start",
        font_size,
        PLANTUML_PROFILE_BLACK,
        Some("sans-serif"),
        false,
    );
    for (index, vl) in vlinks.iter().enumerate() {
        let vx = vl.x + margin;
        let arrow_y = vl.arrow_tip + margin;
        let d = path_d(
            &['M', 'L', 'L', 'L'],
            &[
                vx,
                arrow_y,
                vx + 5.0,
                arrow_y - 5.0,
                vx - 5.0,
                arrow_y - 5.0,
                vx,
                arrow_y,
            ],
        );
        polygon_fill_geometry(
            builder,
            format!("wire-arrow:{index}"),
            d,
            PLANTUML_PROFILE_BLACK,
        );
        line_geometry(
            builder,
            format!("wire-line:{index}"),
            vx,
            vl.line_start + margin,
            vx,
            vl.line_end + margin,
            PLANTUML_PROFILE_BLACK,
            1.0,
        );
    }
    Some((
        canvas_dim(max_x + 1.0 + 2.0 * margin),
        canvas_dim(max_y + 1.0 + 2.0 * margin),
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlowDir {
    North,
    South,
    East,
    West,
}

impl FlowDir {
    fn from_char(c: char) -> Option<Self> {
        match c.to_ascii_lowercase() {
            'n' => Some(Self::North),
            's' => Some(Self::South),
            'e' => Some(Self::East),
            'w' => Some(Self::West),
            _ => None,
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::North => Self::South,
            Self::South => Self::North,
            Self::East => Self::West,
            Self::West => Self::East,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FlowPos {
    xmin: i32,
    ymin: i32,
    xmax: i32,
    ymax: i32,
}

impl FlowPos {
    fn root() -> Self {
        Self {
            xmin: 0,
            ymin: 0,
            xmax: 1,
            ymax: 1,
        }
    }

    fn move_dir(self, dir: FlowDir, delta: i32) -> Self {
        match dir {
            FlowDir::North => Self {
                ymin: self.ymin - delta,
                ymax: self.ymax - delta,
                ..self
            },
            FlowDir::South => Self {
                ymin: self.ymin + delta,
                ymax: self.ymax + delta,
                ..self
            },
            FlowDir::East => Self {
                xmin: self.xmin + delta,
                xmax: self.xmax + delta,
                ..self
            },
            FlowDir::West => Self {
                xmin: self.xmin - delta,
                xmax: self.xmax - delta,
                ..self
            },
        }
    }

    fn center_x(self) -> i32 {
        (self.xmin + self.xmax + 1) / 2
    }

    fn center_y(self) -> i32 {
        (self.ymin + self.ymax + 1) / 2
    }
}

struct FlowNode {
    id: String,
    label: String,
    placement: Option<FlowDir>,
}

struct FlowLink {
    from: String,
    to: String,
    dir: FlowDir,
}

fn parse_flow(source: &str) -> Option<(Vec<FlowNode>, Vec<FlowLink>)> {
    let mut nodes: Vec<FlowNode> = Vec::new();
    let mut links: Vec<FlowLink> = Vec::new();
    let mut last_id: Option<String> = None;
    for raw in source.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('"') || trimmed.starts_with('\'') {
            continue;
        }
        let mut dir = FlowDir::South;
        let mut rest = trimmed;
        if let Some(first) = trimmed.chars().next()
            && let Some(parsed) = FlowDir::from_char(first)
        {
            let after = &trimmed[first.len_utf8()..];
            if after.starts_with(char::is_whitespace) {
                dir = parsed;
                rest = after.trim_start();
            }
        }
        if let Some((id, tail)) = rest.split_once(char::is_whitespace) {
            let label = tail.trim();
            if let Some(label) = label.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
                && id.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
            {
                let placement = if nodes.is_empty() { None } else { Some(dir) };
                if let Some(from) = last_id.take() {
                    links.push(FlowLink {
                        from,
                        to: id.to_string(),
                        dir,
                    });
                }
                nodes.push(FlowNode {
                    id: id.to_string(),
                    label: label.to_string(),
                    placement,
                });
                last_id = Some(id.to_string());
                continue;
            }
        }
        if rest.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
            && let Some(from) = last_id.clone()
        {
            links.push(FlowLink {
                from,
                to: rest.to_string(),
                dir,
            });
            continue;
        }
        return None;
    }
    if nodes.is_empty() {
        None
    } else {
        Some((nodes, links))
    }
}

struct FlowLayoutNode {
    label: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    text_x: f64,
    text_y: f64,
}

struct FlowLayoutPath {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

fn draw_flow(
    source: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let (nodes_in, links_in) = parse_flow(source)?;
    let mut positions: BTreeMap<String, FlowPos> = BTreeMap::new();
    let mut last_id: Option<String> = None;
    for node in &nodes_in {
        let pos = if let Some(dir) = node.placement {
            let mut last = *positions.get(last_id.as_ref()?)?;
            let mut candidate = last.move_dir(dir, 2);
            let mut guard = 0;
            while positions.values().any(|existing| *existing == candidate) {
                let start = candidate;
                for pos in positions.values_mut() {
                    if pos.xmax < start.xmin || pos.ymax < start.ymin {
                        continue;
                    }
                    *pos = pos.move_dir(FlowDir::East, 2);
                }
                last = *positions.get(last_id.as_ref()?)?;
                candidate = last.move_dir(dir, 2);
                guard += 1;
                if guard > 1000 {
                    return None;
                }
            }
            candidate
        } else {
            FlowPos::root()
        };
        positions.insert(node.id.clone(), pos);
        last_id = Some(node.id.clone());
    }
    let min_x = positions.values().map(|p| p.xmin).min().unwrap_or(0);
    let min_y = positions.values().map(|p| p.ymin).min().unwrap_or(0);
    let max_x = positions.values().map(|p| p.xmax).max().unwrap_or(1);
    let max_y = positions.values().map(|p| p.ymax).max().unwrap_or(1);
    let size_x = 100.0f64;
    let size_y = 35.0f64;
    let box_margin = 10.0f64;
    let font_size = 14.0f64;
    let line_height = metrics
        .inner()
        .measure_with_family("", "Serif", font_size, false, false)
        .height;
    let ascent = font_ascent(metrics, "Serif", font_size, false, false);
    let origin_x = -(min_x as f64) * size_x;
    let origin_y = -(min_y as f64) * size_y;
    let mut layout_nodes: Vec<FlowLayoutNode> = Vec::new();
    let mut node_index: BTreeMap<String, usize> = BTreeMap::new();
    for node in &nodes_in {
        let pos = *positions.get(&node.id)?;
        let tw = text_width(metrics, &node.label, "Serif", font_size, false, false);
        let width = tw + 2.0 * box_margin;
        let height = line_height + 2.0 * box_margin;
        let delta_x = size_x * 2.0 - width;
        let delta_y = size_y * 2.0 - height;
        let x = origin_x + (pos.xmin as f64) * size_x + delta_x / 2.0;
        let y = origin_y + (pos.ymin as f64) * size_y + delta_y / 2.0;
        let index = layout_nodes.len();
        node_index.insert(node.id.clone(), index);
        layout_nodes.push(FlowLayoutNode {
            label: node.label.clone(),
            x,
            y,
            width,
            height,
            text_x: x + box_margin,
            text_y: y + box_margin + ascent,
        });
    }
    let mut layout_paths: Vec<FlowLayoutPath> = Vec::new();
    for link in &links_in {
        let from_idx = *node_index.get(&link.from)?;
        let to_idx = *node_index.get(&link.to)?;
        let from_pos = *positions.get(&link.from)?;
        let to_pos = *positions.get(&link.to)?;
        let start_center = (
            origin_x + (from_pos.center_x() as f64) * size_x,
            origin_y + (from_pos.center_y() as f64) * size_y,
        );
        let dest_center = (
            origin_x + (to_pos.center_x() as f64) * size_x,
            origin_y + (to_pos.center_y() as f64) * size_y,
        );
        let from_node = &layout_nodes[from_idx];
        let to_node = &layout_nodes[to_idx];
        let (x1, y1) = move_point(start_center, from_node.width, from_node.height, link.dir);
        let (x2, y2) = move_point(
            dest_center,
            to_node.width,
            to_node.height,
            link.dir.opposite(),
        );
        let _ = (from_pos == to_pos, from_pos, to_pos);
        layout_paths.push(FlowLayoutPath { x1, y1, x2, y2 });
    }
    for (index, node) in layout_nodes.iter().enumerate() {
        rounded_rect(
            builder,
            format!("flow-node:{index}"),
            node.x,
            node.y,
            node.width,
            node.height,
            12.5,
            12.5,
            PLANTUML_PROFILE_BACKGROUND,
            PLANTUML_PROFILE_MAROON,
            1.5,
        );
        let _ = builder.text_styled(
            format!("flow-label:{index}"),
            node.text_x,
            node.text_y,
            std::slice::from_ref(&node.label),
            "start",
            font_size,
            PLANTUML_PROFILE_BLACK,
            Some("Serif"),
            false,
        );
    }
    for (index, path) in layout_paths.iter().enumerate() {
        line_geometry(
            builder,
            format!("flow-line:{index}"),
            path.x1,
            path.y1,
            path.x2,
            path.y2,
            PLANTUML_PROFILE_MAROON,
            1.0,
        );
        builder.shape_typed_styled(
            format!("flow-dot:{index}"),
            "ellipse",
            path.x2 + 0.5 - 3.5,
            path.y2 + 0.5 - 3.5,
            7.0,
            7.0,
            PLANTUML_PROFILE_MAROON,
            PLANTUML_PROFILE_MAROON,
            1.0,
            &[],
        );
    }
    Some((
        canvas_dim(((max_x - min_x + 1) as f64) * size_x),
        canvas_dim(((max_y - min_y + 1) as f64) * size_y),
    ))
}

fn move_point(center: (f64, f64), width: f64, height: f64, dir: FlowDir) -> (f64, f64) {
    match dir {
        FlowDir::South => (center.0, center.1 + height / 2.0),
        FlowDir::North => (center.0, center.1 - height / 2.0),
        FlowDir::East => (center.0 + width / 2.0, center.1),
        FlowDir::West => (center.0 - width / 2.0, center.1),
    }
}

pub(crate) fn materialize_extension_profile(
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let ext = extension(ops)?;
    match ext.kind {
        "wire" => draw_wire(ext.source, metrics, builder),
        "flow" => draw_flow(ext.source, metrics, builder),
        "regex" => draw_regex(ext.source, metrics, builder),
        "files" => draw_files(ext.source, metrics, builder),
        "hcl" => draw_hcl(ext.source, metrics, builder),
        "wbs" => draw_wbs(ext.source, metrics, builder),
        "bpm" => draw_bpm(ext.source, metrics, builder),
        _ => None,
    }
}

#[derive(Clone, Debug)]
enum RegexExpr {
    Terminal(String),
    Sequence(Vec<RegexExpr>),
    Alternation(Vec<RegexExpr>),
    Optional(Box<RegexExpr>),
    Repetition(Box<RegexExpr>),
    Group(Box<RegexExpr>),
    RegexGroup(Vec<String>),
    RepetitionLabeled(Box<RegexExpr>, String),
}

#[derive(Clone, Copy)]
struct TileDim {
    width: f64,
    h1: f64,
    h2: f64,
}

fn parse_regex_expr(source: &str) -> Option<RegexExpr> {
    let body: String = source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("");
    let chars: Vec<char> = body.chars().collect();
    if chars.is_empty() {
        return Some(RegexExpr::Terminal(String::new()));
    }
    let (expr, next) = parse_regex_alt(&chars, 0)?;
    if next < chars.len() {
        return None;
    }
    Some(expr)
}

fn parse_regex_alt(chars: &[char], mut pos: usize) -> Option<(RegexExpr, usize)> {
    let (first, next) = parse_regex_concat(chars, pos)?;
    let mut branches = vec![first];
    pos = next;
    while pos < chars.len() && chars[pos] == '|' {
        pos += 1;
        let (branch, next) = parse_regex_concat(chars, pos)?;
        branches.push(branch);
        pos = next;
    }
    if branches.len() == 1 {
        Some((branches.remove(0), pos))
    } else {
        Some((RegexExpr::Alternation(branches), pos))
    }
}

fn regex_literal_merge(items: Vec<RegexExpr>) -> RegexExpr {
    let mut merged: Vec<RegexExpr> = Vec::new();
    let mut literal = String::new();
    for item in items {
        match item {
            RegexExpr::Terminal(text) => literal.push_str(&text),
            other => {
                if !literal.is_empty() {
                    merged.push(RegexExpr::Terminal(std::mem::take(&mut literal)));
                }
                merged.push(other);
            }
        }
    }
    if !literal.is_empty() {
        merged.push(RegexExpr::Terminal(literal));
    }
    match merged.len() {
        0 => RegexExpr::Terminal(String::new()),
        1 => merged.remove(0),
        _ => RegexExpr::Sequence(merged),
    }
}

fn apply_regex_quantifier(chars: &[char], start: usize, inner: RegexExpr) -> (RegexExpr, usize) {
    if start >= chars.len() {
        return (inner, start);
    }
    match chars[start] {
        '?' => (RegexExpr::Optional(Box::new(inner)), start + 1),
        '*' => (
            RegexExpr::Optional(Box::new(RegexExpr::Repetition(Box::new(inner)))),
            start + 1,
        ),
        '+' => (RegexExpr::Repetition(Box::new(inner)), start + 1),
        '{' => {
            let mut pos = start + 1;
            let mut min = String::new();
            while pos < chars.len() && chars[pos].is_ascii_digit() {
                min.push(chars[pos]);
                pos += 1;
            }
            let mut label = if pos < chars.len() && chars[pos] == ',' {
                pos += 1;
                let mut max = String::new();
                while pos < chars.len() && chars[pos].is_ascii_digit() {
                    max.push(chars[pos]);
                    pos += 1;
                }
                format!("{{{min},{max}}}")
            } else {
                format!("{{{min}}}")
            };
            if pos < chars.len() && chars[pos] == '}' {
                pos += 1;
            } else {
                label = format!("{{{min}}}");
            }
            (RegexExpr::RepetitionLabeled(Box::new(inner), label), pos)
        }
        _ => (inner, start),
    }
}

fn parse_regex_concat(chars: &[char], mut pos: usize) -> Option<(RegexExpr, usize)> {
    let mut items = Vec::new();
    while pos < chars.len() {
        match chars[pos] {
            '|' | ')' => break,
            '(' => {
                let (inner, next) = parse_regex_alt(chars, pos + 1)?;
                pos = next;
                if pos < chars.len() && chars[pos] == ')' {
                    pos += 1;
                }
                let inner = RegexExpr::Group(Box::new(inner));
                let (quant, next) = apply_regex_quantifier(chars, pos, inner);
                items.push(quant);
                pos = next;
            }
            '[' => {
                let mut raw = String::new();
                pos += 1;
                while pos < chars.len() && chars[pos] != ']' {
                    if chars[pos] == '\\' && pos + 1 < chars.len() {
                        raw.push(chars[pos]);
                        raw.push(chars[pos + 1]);
                        pos += 2;
                    } else {
                        raw.push(chars[pos]);
                        pos += 1;
                    }
                }
                if pos < chars.len() {
                    pos += 1;
                }
                let group = RegexExpr::RegexGroup(regex_group_split(&raw));
                let (quant, next) = apply_regex_quantifier(chars, pos, group);
                items.push(quant);
                pos = next;
            }
            '.' => {
                pos += 1;
                let (quant, next) =
                    apply_regex_quantifier(chars, pos, RegexExpr::Terminal(".".to_string()));
                items.push(quant);
                pos = next;
            }
            '\\' if pos + 1 < chars.len() => {
                let c1 = chars[pos + 1];
                let text = if matches!(
                    c1,
                    '.' | '*'
                        | '\\'
                        | '?'
                        | '^'
                        | '$'
                        | '|'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | '<'
                        | '>'
                ) {
                    c1.to_string()
                } else {
                    format!("\\{c1}")
                };
                pos += 2;
                let (quant, next) = apply_regex_quantifier(chars, pos, RegexExpr::Terminal(text));
                items.push(quant);
                pos = next;
            }
            c => {
                pos += 1;
                let (quant, next) =
                    apply_regex_quantifier(chars, pos, RegexExpr::Terminal(c.to_string()));
                items.push(quant);
                pos = next;
            }
        }
    }
    Some((regex_literal_merge(items), pos))
}

fn regex_group_split(raw: &str) -> Vec<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if i + 2 < chars.len() && chars[i + 1] == '-' {
            out.push(format!("{}-{}", chars[i], chars[i + 2]));
            i += 3;
        } else if i + 1 < chars.len() && chars[i] == '\\' {
            out.push(format!("\\{}", chars[i + 1]));
            i += 2;
        } else {
            out.push(chars[i].to_string());
            i += 1;
        }
    }
    out
}

fn regex_text_width(metrics: &MemoizedMetrics<DialectTextMetrics>, text: &str, size: f64) -> f64 {
    text_width(metrics, text, "SansSerif", size, false, false)
}

fn regex_tile_dim(metrics: &MemoizedMetrics<DialectTextMetrics>, expr: &RegexExpr) -> TileDim {
    const FONT: f64 = 14.0;
    const BOX_PAD: f64 = 5.0;
    const ALT_MARGINX: f64 = 12.0;
    const CONCAT_MARGINX: f64 = 20.0;
    const ALT_GAP: f64 = 10.0;
    match expr {
        RegexExpr::Terminal(text) => {
            let tw = regex_text_width(metrics, text, FONT);
            let th = metrics
                .inner()
                .measure_with_family("", "SansSerif", FONT, false, false)
                .height;
            let half = (th + 2.0 * BOX_PAD) / 2.0;
            TileDim {
                width: tw + 2.0 * BOX_PAD,
                h1: half,
                h2: half,
            }
        }
        RegexExpr::RegexGroup(items) => {
            let mut max_w = 0.0f64;
            for item in items {
                max_w = max_w.max(regex_text_width(metrics, item, FONT));
            }
            let elem_h = metrics
                .inner()
                .measure_with_family("", "SansSerif", FONT, false, false)
                .height;
            let half = elem_h * items.len() as f64 / 2.0;
            TileDim {
                width: max_w + 10.0,
                h1: half,
                h2: half,
            }
        }
        RegexExpr::Sequence(parts) => {
            let mut width = 0.0;
            let mut h1 = 0.0f64;
            let mut h2 = 0.0f64;
            for (index, part) in parts.iter().enumerate() {
                let dim = regex_tile_dim(metrics, part);
                width += dim.width;
                if index + 1 < parts.len() {
                    width += CONCAT_MARGINX;
                }
                h1 = h1.max(dim.h1);
                h2 = h2.max(dim.h2);
            }
            TileDim { width, h1, h2 }
        }
        RegexExpr::Alternation(alts) => {
            let mut max_w = 0.0f64;
            let first = regex_tile_dim(metrics, &alts[0]);
            let mut h2 = first.h2;
            for alt in alts {
                max_w = max_w.max(regex_tile_dim(metrics, alt).width);
            }
            for alt in alts.iter().skip(1) {
                let dim = regex_tile_dim(metrics, alt);
                h2 += dim.h1 + dim.h2 + ALT_GAP;
            }
            TileDim {
                width: max_w + 4.0 * ALT_MARGINX,
                h1: first.h1,
                h2,
            }
        }
        RegexExpr::Optional(inner) => {
            let dim = regex_tile_dim(metrics, inner);
            TileDim {
                width: dim.width + 2.0 * 24.0,
                h1: 10.0,
                h2: 10.0 + dim.h1 + dim.h2,
            }
        }
        RegexExpr::Repetition(inner) => {
            let dim = regex_tile_dim(metrics, inner);
            TileDim {
                width: dim.width + 2.0 * 15.0,
                h1: 12.0 + dim.h1,
                h2: dim.h2,
            }
        }
        RegexExpr::RepetitionLabeled(inner, _) => {
            let dim = regex_tile_dim(metrics, inner);
            TileDim {
                width: dim.width + 2.0 * 15.0,
                h1: 12.0 + dim.h1 + 15.0,
                h2: dim.h2,
            }
        }
        RegexExpr::Group(inner) => regex_tile_dim(metrics, inner),
    }
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

fn fmt4(v: f64) -> String {
    let rounded = round4(v);
    if rounded == 0.0 {
        return "0".to_string();
    }
    let mut out = format!("{rounded:.4}");
    while out.ends_with('0') {
        out.pop();
    }
    if out.ends_with('.') {
        out.pop();
    }
    out
}

struct RegexDraw<'a> {
    metrics: &'a MemoizedMetrics<DialectTextMetrics>,
    builder: &'a mut DrawBuilder,
    count: usize,
}

impl RegexDraw<'_> {
    fn next_id(&mut self, prefix: &str) -> String {
        self.count += 1;
        format!("{prefix}:{}", self.count)
    }

    fn hline(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, width: f64) {
        let id = self.next_id("regex-line");
        line_geometry(
            self.builder,
            id,
            x1,
            y1,
            x2,
            y2,
            PLANTUML_PROFILE_INK,
            width,
        );
    }

    fn vline(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, width: f64) {
        let id = self.next_id("regex-line");
        line_geometry(
            self.builder,
            id,
            x1,
            y1,
            x2,
            y2,
            PLANTUML_PROFILE_INK,
            width,
        );
    }

    fn curve(&mut self, d: String, width: f64) {
        let id = self.next_id("regex-path");
        path_geometry(self.builder, id, d, PLANTUML_PROFILE_INK, width);
    }

    fn arrow(&mut self, x: f64, y: f64, left: bool) {
        let id = self.next_id("regex-arrow");
        let tip_x = if left { x - 6.0 } else { x + 6.0 };
        let d = format!(
            "M{} {} L{} {} L{} {} L{} {} L{} {}",
            fmt4(x),
            fmt4(y),
            fmt4(x),
            fmt4(y - 3.0),
            fmt4(tip_x),
            fmt4(y),
            fmt4(x),
            fmt4(y + 3.0),
            fmt4(x),
            fmt4(y)
        );
        polygon_fill_geometry(self.builder, id, d, PLANTUML_PROFILE_INK);
    }

    fn boxed(&mut self, x: f64, y: f64, w: f64, h: f64, dashed: bool) {
        let mut geometry = BTreeMap::new();
        geometry.insert("shape".to_string(), Attr::str("rect"));
        geometry.insert("x".to_string(), Attr::float(x));
        geometry.insert("y".to_string(), Attr::float(y));
        geometry.insert("width".to_string(), Attr::float(w));
        geometry.insert("height".to_string(), Attr::float(h));
        let id = self.next_id("regex-box");
        if dashed {
            self.builder.shape_geometry_styled(
                id,
                geometry,
                "none",
                PLANTUML_PROFILE_INK,
                1.0,
                &[("dash", "5,5")],
            );
        } else {
            self.builder.shape_geometry_styled(
                id,
                geometry,
                "none",
                PLANTUML_PROFILE_INK,
                0.5,
                &[],
            );
        }
    }

    fn text(&mut self, x: f64, y: f64, text: &str, size: f64) {
        let id = self.next_id("regex-text");
        let _ = self.builder.text_styled(
            id,
            x,
            y,
            &[text.to_string()],
            "start",
            size,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }

    fn zigzag(&mut self, ox: f64, oy: f64, width: f64, height: f64, ctrl: f64, up: bool) {
        let xm = width / 2.0;
        let ym = height / 2.0;
        let d = if !up {
            format!(
                "M{} {} C{} {} {} {} {} {} C{} {} {} {} {} {}",
                fmt4(ox),
                fmt4(oy),
                fmt4(ox + ctrl),
                fmt4(oy),
                fmt4(ox + xm),
                fmt4(oy + ym - ctrl),
                fmt4(ox + xm),
                fmt4(oy + ym),
                fmt4(ox + xm),
                fmt4(oy + ym + ctrl),
                fmt4(ox + width - ctrl),
                fmt4(oy + height),
                fmt4(ox + width),
                fmt4(oy + height)
            )
        } else {
            format!(
                "M{} {} C{} {} {} {} {} {} C{} {} {} {} {} {}",
                fmt4(ox),
                fmt4(oy + height),
                fmt4(ox + ctrl),
                fmt4(oy + height),
                fmt4(ox + xm),
                fmt4(oy + ym + ctrl),
                fmt4(ox + xm),
                fmt4(oy + ym),
                fmt4(ox + xm),
                fmt4(oy + ym - ctrl),
                fmt4(ox + width - ctrl),
                fmt4(oy),
                fmt4(ox + width),
                fmt4(oy)
            )
        };
        self.curve(d, 1.0);
    }

    fn corner(&mut self, delta: f64, cx: f64, cy: f64, kind: char, width: f64) {
        let a = delta / 4.0;
        let d = match kind {
            's' => {
                let _ = width;
                format!(
                    "M{} {} C{} {} {} {} {} {}",
                    fmt4(cx),
                    fmt4(cy - delta),
                    fmt4(cx),
                    fmt4(cy - a),
                    fmt4(cx + a),
                    fmt4(cy),
                    fmt4(cx + delta),
                    fmt4(cy)
                )
            }
            'e' => format!(
                "M{} {} C{} {} {} {} {} {}",
                fmt4(cx),
                fmt4(cy - delta),
                fmt4(cx),
                fmt4(cy - a),
                fmt4(cx - a),
                fmt4(cy),
                fmt4(cx - delta),
                fmt4(cy)
            ),
            'n' => format!(
                "M{} {} C{} {} {} {} {} {}",
                fmt4(cx - delta),
                fmt4(cy),
                fmt4(cx - a),
                fmt4(cy),
                fmt4(cx),
                fmt4(cy + a),
                fmt4(cx),
                fmt4(cy + delta)
            ),
            _ => format!(
                "M{} {} C{} {} {} {} {} {}",
                fmt4(cx),
                fmt4(cy + delta),
                fmt4(cx),
                fmt4(cy + a),
                fmt4(cx + a),
                fmt4(cy),
                fmt4(cx + delta),
                fmt4(cy)
            ),
        };
        self.curve(d, width);
    }

    fn corner_sw(&mut self, delta: f64, cx: f64, cy: f64) {
        let a = delta / 4.0;
        let d = format!(
            "M{} {} C{} {} {} {} {} {}",
            fmt4(cx),
            fmt4(cy - delta),
            fmt4(cx),
            fmt4(cy - a),
            fmt4(cx + a),
            fmt4(cy),
            fmt4(cx + delta),
            fmt4(cy)
        );
        self.curve(d, 1.0);
    }

    fn corner_se(&mut self, delta: f64, cx: f64, cy: f64) {
        let a = delta / 4.0;
        let d = format!(
            "M{} {} C{} {} {} {} {} {}",
            fmt4(cx),
            fmt4(cy - delta),
            fmt4(cx),
            fmt4(cy - a),
            fmt4(cx - a),
            fmt4(cy),
            fmt4(cx - delta),
            fmt4(cy)
        );
        self.curve(d, 1.0);
    }

    fn corner_ne(&mut self, delta: f64, cx: f64, cy: f64) {
        let a = delta / 4.0;
        let d = format!(
            "M{} {} C{} {} {} {} {} {}",
            fmt4(cx - delta),
            fmt4(cy),
            fmt4(cx - a),
            fmt4(cy),
            fmt4(cx),
            fmt4(cy + a),
            fmt4(cx),
            fmt4(cy + delta)
        );
        self.curve(d, 1.0);
    }

    fn corner_nw(&mut self, delta: f64, cx: f64, cy: f64) {
        let a = delta / 4.0;
        let d = format!(
            "M{} {} C{} {} {} {} {} {}",
            fmt4(cx),
            fmt4(cy + delta),
            fmt4(cx),
            fmt4(cy + a),
            fmt4(cx + a),
            fmt4(cy),
            fmt4(cx + delta),
            fmt4(cy)
        );
        self.curve(d, 1.0);
    }

    fn thin_corner(&mut self, delta: f64, cx: f64, cy: f64, kind: char) {
        self.corner(delta, cx, cy, kind, 0.5);
    }

    fn brace(&mut self, ox: f64, oy: f64, width: f64) {
        let delta = 5.0;
        self.thin_corner(delta, ox, oy, 'w');
        self.thin_corner(delta, ox + width / 2.0, oy, 'e');
        self.thin_corner(delta, ox + width / 2.0, oy, 's');
        self.thin_corner(delta, ox + width, oy, 'n');
        self.hline(ox + delta, oy, ox + width / 2.0 - delta, oy, 0.5);
        self.hline(ox + width / 2.0 + delta, oy, ox + width - delta, oy, 0.5);
    }

    fn draw(&mut self, expr: &RegexExpr, x: f64, top_y: f64, line_pos: f64, dim: &TileDim) {
        const FONT: f64 = 14.0;
        const STROKE: f64 = 1.0;
        match expr {
            RegexExpr::Terminal(text) => {
                let tw = regex_text_width(self.metrics, text, FONT);
                let bw = tw + 10.0;
                let th = self
                    .metrics
                    .inner()
                    .measure_with_family("", "SansSerif", FONT, false, false)
                    .height;
                let bh = th + 10.0;
                let box_y = line_pos - bh / 2.0;
                self.boxed(x, box_y, bw, bh, false);
                let asc = font_ascent(self.metrics, "SansSerif", FONT, false, false);
                self.text(x + 5.0, box_y + asc + 5.0, text, FONT);
            }
            RegexExpr::RegexGroup(items) => {
                let elem_h = self
                    .metrics
                    .inner()
                    .measure_with_family("", "SansSerif", FONT, false, false)
                    .height;
                let mut max_ew = 0.0f64;
                for item in items {
                    max_ew = max_ew.max(regex_text_width(self.metrics, item, FONT));
                }
                let text_h = elem_h * items.len() as f64;
                let box_w = max_ew + 10.0;
                let box_h = text_h;
                let box_x = x;
                let box_y = line_pos - text_h / 2.0;
                self.boxed(box_x, box_y, box_w, box_h, true);
                let asc = font_ascent(self.metrics, "SansSerif", FONT, false, false);
                let mut ey = 0.0f64;
                for (index, item) in items.iter().enumerate() {
                    let tw = regex_text_width(self.metrics, item, FONT);
                    let _ = tw;
                    self.text(box_x + 5.0, box_y + ey + asc, item, FONT);
                    if index > 0 {
                        self.hline(box_x, box_y + ey, box_x + box_w, box_y + ey, 0.3);
                    }
                    ey += elem_h;
                }
            }
            RegexExpr::Sequence(parts) => {
                let full = regex_tile_dim(self.metrics, expr);
                let full_line = line_pos;
                let mut cx = x;
                self.hline(cx, full_line, cx, full_line, STROKE);
                for (index, part) in parts.iter().enumerate() {
                    let d = regex_tile_dim(self.metrics, part);
                    let part_top = top_y + (full.h1 - d.h1);
                    let part_line = part_top + d.h1;
                    self.draw(part, cx, part_top, part_line, &d);
                    cx += d.width;
                    if index + 1 < parts.len() {
                        self.hline(cx, full_line, cx + 20.0, full_line, STROKE);
                        cx += 20.0;
                    }
                }
            }
            RegexExpr::Alternation(alts) => {
                let alt_dim = regex_tile_dim(self.metrics, expr);
                let full_w = alt_dim.width;
                let r = full_w;
                let q = r - 12.0;
                let p = q - 12.0;
                let alt_line = line_pos;
                let mut tile_y = top_y;
                let mut last_line = alt_line;
                for (index, alt) in alts.iter().enumerate() {
                    let d = regex_tile_dim(self.metrics, alt);
                    let tile_line = tile_y + d.h1;
                    last_line = tile_line;
                    self.draw(alt, x + 24.0, tile_y, tile_line, &d);
                    if index == 0 {
                        self.hline(x, tile_line, x + 24.0, tile_line, STROKE);
                        self.hline(x + 24.0 + d.width, tile_line, x + r, tile_line, STROKE);
                    } else if index + 1 < alts.len() {
                        self.corner_sw(12.0, x + 12.0, tile_line);
                        self.hline(x + 24.0 + d.width, tile_line, x + p, tile_line, STROKE);
                        self.corner_se(12.0, x + q, tile_line);
                    } else {
                        self.hline(x + 24.0 + d.width, tile_line, x + p, tile_line, STROKE);
                    }
                    tile_y += d.h1 + d.h2 + 10.0;
                }
                let height = last_line - alt_line;
                self.corner_sw(12.0, x + 12.0, alt_line + height);
                if height > 24.0 {
                    self.vline(
                        x + 12.0,
                        alt_line + 12.0,
                        x + 12.0,
                        alt_line + height - 12.0,
                        STROKE,
                    );
                }
                self.corner_ne(12.0, x + 12.0, alt_line);
                self.corner_se(12.0, x + q, alt_line + height);
                if height > 24.0 {
                    self.vline(
                        x + q,
                        alt_line + 12.0,
                        x + q,
                        alt_line + height - 12.0,
                        STROKE,
                    );
                }
                self.corner_nw(12.0, x + q, alt_line);
            }
            RegexExpr::Optional(inner) => {
                let d = regex_tile_dim(self.metrics, inner);
                let full_w = d.width + 48.0;
                let lp = line_pos;
                self.hline(x, lp, x + full_w, lp, STROKE);
                if full_w > 25.0 {
                    let arrow_x = x * 0.6 + (x + full_w) * 0.4 - 2.0;
                    self.arrow(arrow_x, lp, false);
                }
                let zw = 24.0;
                let zh = 20.0 + d.h1 - 10.0;
                self.zigzag(x, lp, zw, zh, 9.0, false);
                self.zigzag(x + full_w - zw, lp, zw, zh, 9.0, true);
                let inner_x = x + 24.0;
                let inner_top = top_y + 20.0;
                let inner_line = inner_top + d.h1;
                self.draw(inner, inner_x, inner_top, inner_line, &d);
            }
            RegexExpr::Repetition(inner) => {
                let d = regex_tile_dim(self.metrics, inner);
                let full_w = d.width + 30.0;
                let h1 = 12.0 + d.h1;
                let lp = top_y + h1;
                self.corner_sw(8.0, x + 8.0, lp);
                self.vline(x + 8.0, top_y + 13.0, x + 8.0, top_y + h1 - 8.0, STROKE);
                self.corner_nw(8.0, x + 8.0, top_y + 5.0);
                let hline_y = top_y + 5.0;
                let hline_x1 = x + 15.0;
                let hline_x2 = x + full_w - 15.0;
                self.hline(hline_x1, hline_y, hline_x2, hline_y, STROKE);
                let anti = hline_x1 * 0.4 + hline_x2 * 0.6 - 2.0;
                self.arrow(anti, hline_y, true);
                self.corner_se(8.0, x + full_w - 8.0, lp);
                self.vline(
                    x + full_w - 8.0,
                    top_y + 13.0,
                    x + full_w - 8.0,
                    top_y + h1 - 8.0,
                    STROKE,
                );
                self.corner_ne(8.0, x + full_w - 8.0, top_y + 5.0);
                self.hline(x, lp, x + 15.0, lp, STROKE);
                self.hline(x + full_w - 15.0, lp, x + full_w, lp, STROKE);
                let inner_top = top_y + 12.0;
                let inner_line = inner_top + d.h1;
                self.draw(inner, x + 15.0, inner_top, inner_line, &d);
            }
            RegexExpr::RepetitionLabeled(inner, label) => {
                let d = regex_tile_dim(self.metrics, inner);
                let full_w = d.width + 30.0;
                let h1 = 12.0 + d.h1 + 15.0;
                let lp = top_y + h1;
                self.corner_sw(8.0, x + 8.0, lp);
                let vline_top = top_y + 28.0;
                let vline_bot = top_y + h1 - 8.0;
                self.vline(x + 8.0, vline_top, x + 8.0, vline_bot, STROKE);
                self.corner_nw(8.0, x + 8.0, top_y + 20.0);
                let hline_y = top_y + 20.0;
                let hline_x1 = x + 15.0;
                let hline_x2 = x + full_w - 15.0;
                self.hline(hline_x1, hline_y, hline_x2, hline_y, STROKE);
                let anti = hline_x1 * 0.4 + hline_x2 * 0.6 - 2.0;
                self.arrow(anti, hline_y, true);
                self.corner_se(8.0, x + full_w - 8.0, lp);
                self.vline(
                    x + full_w - 8.0,
                    vline_top,
                    x + full_w - 8.0,
                    vline_bot,
                    STROKE,
                );
                self.corner_ne(8.0, x + full_w - 8.0, top_y + 20.0);
                self.hline(x, lp, x + 15.0, lp, STROKE);
                self.hline(x + full_w - 15.0, lp, x + full_w, lp, STROKE);
                let inner_top = top_y + 27.0;
                let inner_line = inner_top + d.h1;
                self.draw(inner, x + 15.0, inner_top, inner_line, &d);
                self.brace(x, top_y + 10.0, full_w);
                let label_size = 12.0;
                let label_tw = regex_text_width(self.metrics, label, label_size);
                let label_base = top_y
                    + (self
                        .metrics
                        .inner()
                        .measure_with_family("", "SansSerif", label_size, false, false)
                        .height
                        - self
                            .metrics
                            .inner()
                            .measure_with_family("", "SansSerif", label_size, false, false)
                            .ascent);
                self.text(x + (full_w - label_tw) / 2.0, label_base, label, label_size);
            }
            RegexExpr::Group(inner) => self.draw(inner, x, top_y, line_pos, dim),
        }
    }
}

fn draw_regex(
    source: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let expr = parse_regex_expr(source)?;
    let dim = regex_tile_dim(metrics, &expr);
    let tile_w = dim.width;
    let tile_h = dim.h1 + dim.h2;
    let offset = 10.0;
    let top_y = offset;
    let line_pos = top_y + dim.h1;
    let mut draw = RegexDraw {
        metrics,
        builder,
        count: 0,
    };
    draw.draw(&expr, offset, top_y, line_pos, &dim);
    Some((canvas_dim(tile_w + 21.0), canvas_dim(tile_h + 20.0)))
}

#[derive(Clone, PartialEq, Eq)]
enum FilesKind {
    Folder,
    File,
}

struct FilesEntry {
    name: String,
    kind: FilesKind,
    children: Vec<FilesEntry>,
}

fn files_add_entry(children: &mut Vec<FilesEntry>, raw: &str) {
    match raw.find('/') {
        None => children.push(FilesEntry {
            name: raw.to_string(),
            kind: FilesKind::File,
            children: Vec::new(),
        }),
        Some(index) => {
            let folder = &raw[..index];
            let remain = &raw[index + 1..];
            let position = children
                .iter()
                .position(|c| c.kind == FilesKind::Folder && c.name == folder);
            let idx = match position {
                Some(idx) => idx,
                None => {
                    children.push(FilesEntry {
                        name: folder.to_string(),
                        kind: FilesKind::Folder,
                        children: Vec::new(),
                    });
                    children.len() - 1
                }
            };
            if !remain.is_empty() {
                files_add_entry(&mut children[idx].children, remain);
            }
        }
    }
}

struct FilesFlatEntry<'a> {
    entry: &'a FilesEntry,
    level: usize,
    y_base: f64,
}

fn files_walk<'a>(entries: &'a [FilesEntry], level: usize, out: &mut Vec<FilesFlatEntry<'a>>) {
    for entry in entries {
        out.push(FilesFlatEntry {
            entry,
            level,
            y_base: 0.0,
        });
        files_walk(&entry.children, level + 1, out);
    }
}

type FilePt = (f64, f64);

const FILE_FOLD: &[(char, &[FilePt])] = &[
    ('M', &[(28.9088, 15.5918)]),
    ('L', &[(23.6587, 10.3418)]),
    ('C', &[(23.4482, 10.1313), (23.1559, 10.0), (22.8333, 10.0)]),
    (
        'C',
        &[(22.1893, 10.0), (21.6673, 10.5227), (21.6667, 11.1667)],
    ),
    (
        'C',
        &[(21.6667, 11.4887), (21.7973, 11.7809), (22.0085, 11.9921)],
    ),
    ('L', &[(19.7574, 14.2432)]),
    ('L', &[(25.0074, 19.4932)]),
    ('L', &[(27.2585, 17.2421)]),
    (
        'C',
        &[(27.4697, 17.4527), (27.7613, 17.5833), (28.0833, 17.5833)],
    ),
    (
        'C',
        &[(28.7273, 17.5833), (29.2506, 17.0607), (29.25, 16.4167)],
    ),
    (
        'C',
        &[(29.25, 16.0947), (29.1193, 15.803), (28.9088, 15.5918)],
    ),
];

const FILE_BODY: &[(char, &[FilePt])] = &[
    ('M', &[(22.8333, 10.0)]),
    ('L', &[(14.0833, 10.0)]),
    ('C', &[(12.7948, 10.0), (11.75, 11.0448), (11.75, 12.3333)]),
    ('L', &[(11.75, 28.6667)]),
    ('C', &[(11.75, 29.9553), (12.7948, 31.0), (14.0833, 31.0)]),
    ('L', &[(26.9167, 31.0)]),
    ('C', &[(28.2053, 31.0), (29.25, 29.9553), (29.25, 28.6667)]),
    ('L', &[(29.25, 16.4167)]),
    ('L', &[(24.0, 16.4167)]),
    (
        'C',
        &[(23.4167, 16.4167), (22.8333, 15.8333), (22.8333, 15.25)],
    ),
    ('L', &[(22.8333, 10.0)]),
];

const FILE_DETAIL: &[(char, &[FilePt])] = &[
    ('M', &[(22.8333, 10.0)]),
    ('L', &[(21.6667, 10.0)]),
    ('L', &[(21.6667, 15.25)]),
    (
        'C',
        &[(21.6667, 16.5386), (22.7114, 17.5833), (24.0, 17.5833)],
    ),
    ('L', &[(29.25, 17.5833)]),
    ('L', &[(29.25, 16.4167)]),
    ('L', &[(24.0, 16.4167)]),
    (
        'C',
        &[(23.4167, 16.4167), (22.8333, 15.8333), (22.8333, 15.25)],
    ),
    ('L', &[(22.8333, 10.0)]),
    ('M', &[(19.9167, 14.6667)]),
    (
        'C',
        &[(19.9167, 14.9887), (19.6553, 15.25), (19.3333, 15.25)],
    ),
    ('L', &[(14.6667, 15.25)]),
    (
        'C',
        &[(14.3447, 15.25), (14.0833, 14.9887), (14.0833, 14.6667)],
    ),
    (
        'C',
        &[(14.0833, 14.3447), (14.3447, 14.0833), (14.6667, 14.0833)],
    ),
    ('L', &[(19.3333, 14.0833)]),
    (
        'C',
        &[(19.6553, 14.0833), (19.9167, 14.3447), (19.9167, 14.6667)],
    ),
    ('M', &[(19.9167, 17.0)]),
    (
        'C',
        &[(19.9167, 17.322), (19.6553, 17.5833), (19.3333, 17.5833)],
    ),
    ('L', &[(14.6667, 17.5833)]),
    (
        'C',
        &[(14.3447, 17.5833), (14.0833, 17.322), (14.0833, 17.0)],
    ),
    (
        'C',
        &[(14.0833, 16.678), (14.3447, 16.4167), (14.6667, 16.4167)],
    ),
    ('L', &[(19.3333, 16.4167)]),
    (
        'C',
        &[(19.6553, 16.4167), (19.9167, 16.678), (19.9167, 17.0)],
    ),
    ('M', &[(26.9167, 19.3333)]),
    (
        'C',
        &[(26.9167, 19.6553), (26.6559, 19.9167), (26.3333, 19.9167)],
    ),
    ('L', &[(14.6667, 19.9167)]),
    (
        'C',
        &[(14.3447, 19.9167), (14.0833, 19.6553), (14.0833, 19.3333)],
    ),
    (
        'C',
        &[(14.0833, 19.0113), (14.3447, 18.75), (14.6667, 18.75)],
    ),
    ('L', &[(26.3333, 18.75)]),
    (
        'C',
        &[(26.6559, 18.75), (26.9167, 19.0113), (26.9167, 19.3333)],
    ),
    ('M', &[(26.9167, 21.6667)]),
    (
        'C',
        &[(26.9167, 21.9893), (26.6559, 22.25), (26.3333, 22.25)],
    ),
    ('L', &[(14.6667, 22.25)]),
    (
        'C',
        &[(14.3447, 22.25), (14.0833, 21.9893), (14.0833, 21.6667)],
    ),
    (
        'C',
        &[(14.0833, 21.3441), (14.3447, 21.0833), (14.6667, 21.0833)],
    ),
    ('L', &[(26.3333, 21.0833)]),
    (
        'C',
        &[(26.6559, 21.0833), (26.9167, 21.3441), (26.9167, 21.6667)],
    ),
    ('M', &[(26.9167, 24.0)]),
    (
        'C',
        &[(26.9167, 24.3226), (26.6559, 24.5833), (26.3333, 24.5833)],
    ),
    ('L', &[(14.6667, 24.5833)]),
    (
        'C',
        &[(14.3447, 24.5833), (14.0833, 24.3226), (14.0833, 24.0)],
    ),
    (
        'C',
        &[(14.0833, 23.6774), (14.3447, 23.4167), (14.6667, 23.4167)],
    ),
    ('L', &[(26.3333, 23.4167)]),
    (
        'C',
        &[(26.6559, 23.4167), (26.9167, 23.6774), (26.9167, 24.0)],
    ),
    ('M', &[(26.9167, 26.3333)]),
    (
        'C',
        &[(26.9167, 26.6559), (26.6559, 26.9167), (26.3333, 26.9167)],
    ),
    ('L', &[(14.6667, 26.9167)]),
    (
        'C',
        &[(14.3447, 26.9167), (14.0833, 26.6559), (14.0833, 26.3333)],
    ),
    (
        'C',
        &[(14.0833, 26.0108), (14.3447, 25.75), (14.6667, 25.75)],
    ),
    ('L', &[(26.3333, 25.75)]),
    (
        'C',
        &[(26.6559, 25.75), (26.9167, 26.0108), (26.9167, 26.3333)],
    ),
];

const FOLDER_BACK: &[(char, &[FilePt])] = &[
    ('M', &[(10.0, 26.9167)]),
    ('C', &[(10.0, 28.2053), (11.0448, 29.25), (12.3333, 29.25)]),
    ('L', &[(26.3333, 29.25)]),
    (
        'C',
        &[(27.6219, 29.25), (28.6667, 28.2053), (28.6667, 26.9167)],
    ),
    ('L', &[(28.6667, 17.0)]),
    (
        'C',
        &[(28.6667, 15.7114), (27.6219, 14.6667), (26.3333, 14.6667)],
    ),
    ('L', &[(21.0833, 14.6667)]),
    (
        'C',
        &[(19.0055, 14.6667), (19.3333, 11.75), (16.1612, 11.75)],
    ),
    ('L', &[(12.3333, 11.75)]),
    ('C', &[(11.0448, 11.75), (10.0, 12.7948), (10.0, 14.0833)]),
    ('L', &[(10.0, 26.9167)]),
];

const FOLDER_FRONT: &[(char, &[FilePt])] = &[
    ('M', &[(28.8627, 17.0)]),
    ('L', &[(25.0348, 17.0)]),
    (
        'C',
        &[(21.8627, 17.0), (21.8948, 19.9167), (19.8169, 19.9167)],
    ),
    ('L', &[(14.5669, 19.9167)]),
    (
        'C',
        &[(13.2783, 19.9167), (12.1274, 20.9614), (11.9967, 22.25)],
    ),
    ('L', &[(11.7092, 24.5098)]),
    ('L', &[(11.4035, 26.9167)]),
    ('L', &[(11.3918, 26.9155)]),
    (
        'C',
        &[(11.3242, 27.2696), (10.9998, 27.4983), (10.6335, 27.4983)],
    ),
    (
        'C',
        &[(10.2584, 27.4983), (9.9883, 27.2025), (10.007, 26.8309)],
    ),
    ('C', &[(10.0058, 26.8601), (10.0, 26.8875), (10.0, 26.9167)]),
    (
        'C',
        &[(10.0, 28.0857), (10.8622, 29.0447), (11.9833, 29.2144)],
    ),
    (
        'C',
        &[(12.0866, 29.2366), (12.1998, 29.25), (12.3333, 29.25)],
    ),
    ('L', &[(27.5, 29.25)]),
    (
        'C',
        &[(28.7886, 29.25), (29.9395, 28.2053), (30.0702, 26.9167)],
    ),
    ('L', &[(30.9586, 19.3333)]),
    ('C', &[(31.0898, 18.0448), (30.1513, 17.0), (28.8627, 17.0)]),
];

fn files_path_d(segments: &[(char, &[FilePt])], dx: f64, dy: f64) -> String {
    let mut out = String::new();
    for (cmd, points) in segments {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push(*cmd);
        for (index, (x, y)) in points.iter().enumerate() {
            if index > 0 {
                out.push(' ');
            }
            if index == 0 {
                out.push_str(&format!("{},{}", fmt4(x + dx), fmt4(y + dy)));
            } else {
                out.push_str(&format!("{},{}", fmt4(x + dx), fmt4(y + dy)));
            }
        }
    }
    out
}

fn draw_files(
    source: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let mut roots: Vec<FilesEntry> = Vec::new();
    for line in source.lines() {
        if !line.starts_with('/') {
            continue;
        }
        files_add_entry(&mut roots, &line[1..]);
    }
    if roots.is_empty() {
        return None;
    }
    let mut flat: Vec<FilesFlatEntry> = Vec::new();
    files_walk(&roots, 0, &mut flat);
    let mut max_right = 0.0f64;
    let mut path_index = 0usize;
    for (index, item) in flat.iter_mut().enumerate() {
        item.y_base = 10.0 + index as f64 * 24.75;
        let text_y = item.y_base + 19.4482;
        let text_x = 31.0 + item.level as f64 * 21.0;
        let tw = text_width(metrics, &item.entry.name, "SansSerif", 14.0, false, false);
        max_right = max_right.max(text_x + tw);
        let dx = item.level as f64 * 21.0;
        if item.entry.kind == FilesKind::File {
            let dy = item.y_base - 10.0;
            for (segments, fill) in [
                (FILE_FOLD, PLANTUML_PROFILE_FILE_FOLD),
                (FILE_BODY, PLANTUML_PROFILE_FILE_BODY),
                (FILE_DETAIL, PLANTUML_PROFILE_FILE_DETAIL),
            ] {
                path_index += 1;
                polygon_fill_geometry(
                    builder,
                    format!("files-path:{path_index}"),
                    files_path_d(segments, dx, dy),
                    fill,
                );
            }
        } else {
            let dy = item.y_base - 10.0 + 1.75;
            for (segments, fill) in [
                (FOLDER_BACK, PLANTUML_PROFILE_FOLDER_BACK),
                (FOLDER_FRONT, PLANTUML_PROFILE_FOLDER_FRONT),
            ] {
                path_index += 1;
                polygon_fill_geometry(
                    builder,
                    format!("files-path:{path_index}"),
                    files_path_d(segments, dx, dy),
                    fill,
                );
            }
        }
        let _ = builder.text_styled(
            format!("files-label:{index}"),
            text_x,
            text_y,
            std::slice::from_ref(&item.entry.name),
            "start",
            14.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }
    let width = (max_right + 11.0).ceil().max(10.0);
    let height = (flat.len() as f64 * 24.75 + 17.5).ceil().max(10.0);
    Some((width, height))
}

fn draw_hcl(
    source: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let mut entries: Vec<(String, String)> = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('\'')
            || trimmed.starts_with('{')
            || trimmed.starts_with('}')
        {
            continue;
        }
        if [
            "resource ",
            "variable ",
            "output ",
            "data ",
            "module ",
            "provider ",
            "terraform ",
            "locals ",
        ]
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
        {
            continue;
        }
        let Some(eq) = trimmed.find('=') else {
            continue;
        };
        let key = trimmed[..eq].trim().to_string();
        let raw = trimmed[eq + 1..].trim();
        let value = if raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2 {
            raw[1..raw.len() - 1].to_string()
        } else {
            raw.to_string()
        };
        entries.push((key, value));
    }
    if entries.is_empty() {
        return None;
    }
    let line_height = metrics
        .inner()
        .measure_with_family("", "SansSerif", 14.0, false, false)
        .height;
    let row_height = line_height + 4.0;
    let padding = 5.0;
    let margin = 10.0;
    let max_key_w = entries
        .iter()
        .map(|(key, _)| text_width(metrics, key, "SansSerif", 14.0, true, false))
        .fold(0.0f64, f64::max);
    let max_val_w = entries
        .iter()
        .map(|(_, value)| text_width(metrics, value, "SansSerif", 14.0, false, false))
        .fold(0.0f64, f64::max);
    let sep_offset = padding + max_key_w + padding;
    let box_w = sep_offset + padding + max_val_w + padding;
    let box_h = entries.len() as f64 * row_height;
    let box_x = margin;
    let box_y = margin;
    let separator_x = box_x + sep_offset;
    let raw_w = margin + box_w + margin + 1.0;
    let raw_h = margin + box_h + margin + 1.0;
    let ascent = font_ascent(metrics, "SansSerif", 14.0, false, false) + 2.0;
    rounded_rect(
        builder,
        "hcl-fill".to_string(),
        box_x,
        box_y,
        box_w,
        box_h,
        5.0,
        5.0,
        PLANTUML_PROFILE_PANEL,
        PLANTUML_PROFILE_PANEL,
        1.5,
    );
    for (index, (key, value)) in entries.iter().enumerate() {
        let y_top = box_y + index as f64 * row_height;
        let text_y = y_top + ascent;
        let _ = builder.text_styled(
            format!("hcl-key:{index}"),
            box_x + padding,
            text_y,
            std::slice::from_ref(key),
            "start",
            14.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            true,
        );
        let _ = builder.text_styled(
            format!("hcl-value:{index}"),
            separator_x + padding,
            text_y,
            std::slice::from_ref(value),
            "start",
            14.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
        line_geometry(
            builder,
            format!("hcl-vline:{index}"),
            separator_x,
            y_top,
            separator_x,
            y_top + row_height,
            PLANTUML_PROFILE_BLACK,
            1.0,
        );
        if index + 1 < entries.len() {
            let ly = y_top + row_height;
            line_geometry(
                builder,
                format!("hcl-hline:{index}"),
                box_x,
                ly,
                box_x + box_w,
                ly,
                PLANTUML_PROFILE_BLACK,
                1.0,
            );
        }
    }
    rounded_rect(
        builder,
        "hcl-border".to_string(),
        box_x,
        box_y,
        box_w,
        box_h,
        5.0,
        5.0,
        "none",
        PLANTUML_PROFILE_BLACK,
        1.5,
    );
    Some((canvas_dim(raw_w), canvas_dim(raw_h)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WbsDirection {
    Default,
    Left,
    Right,
}

struct WbsNode {
    text: String,
    alias: Option<String>,
    direction: WbsDirection,
    level: usize,
    children: Vec<WbsNode>,
}

impl WbsNode {
    fn new(text: String, alias: Option<String>, direction: WbsDirection, level: usize) -> Self {
        Self {
            text,
            alias,
            direction,
            level,
            children: Vec::new(),
        }
    }
}

struct WbsLink {
    from: String,
    to: String,
}

struct WbsParsed {
    root: WbsNode,
    links: Vec<WbsLink>,
}

fn wbs_hyperlink_label(inner: &str) -> String {
    let trimmed = inner.trim_start();
    if let Some(after_quote) = trimmed.strip_prefix('"') {
        if let Some(close) = after_quote.find('"') {
            let url = &after_quote[..close];
            let rest = after_quote[close + 1..].trim_start();
            if let Some(after_brace) = rest.strip_prefix('{') {
                if let Some(end) = after_brace.find('}') {
                    let label = after_brace[end + 1..].trim_start();
                    return if label.is_empty() {
                        url.to_string()
                    } else {
                        label.to_string()
                    };
                }
            }
            return if rest.is_empty() {
                url.to_string()
            } else {
                rest.to_string()
            };
        }
    }
    if let Some(after_brace) = trimmed.strip_prefix('{') {
        if let Some(end) = after_brace.find('}') {
            let rest = after_brace[end + 1..].trim_start();
            return if rest.is_empty() {
                String::new()
            } else {
                rest.to_string()
            };
        }
    }
    if let Some(brace) = trimmed.find('{') {
        let url = trimmed[..brace].trim();
        let after = &trimmed[brace..];
        if let Some(end) = after.find('}') {
            let rest = after[end + 1..].trim_start();
            return if rest.is_empty() {
                url.to_string()
            } else {
                rest.to_string()
            };
        }
    }
    if let Some(space) = trimmed.find(char::is_whitespace) {
        let url = &trimmed[..space];
        let label = trimmed[space..].trim_start();
        if label.is_empty() {
            url.to_string()
        } else {
            label.to_string()
        }
    } else {
        trimmed.to_string()
    }
}

fn wbs_visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(close) = after.find("]]") else {
            out.push_str("[[");
            rest = after;
            continue;
        };
        let inner = &after[..close];
        out.push_str(&wbs_hyperlink_label(inner));
        rest = &after[close + 2..];
    }
    out.push_str(rest);
    out.replace("\\n", "\n")
        .replace(['\u{2423}', '\u{21b5}'], "\n")
}

fn wbs_replace_newlines_outside_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start].replace("\\n", "\n"));
        let after = &rest[start..];
        if let Some(close) = after.find("]]") {
            out.push_str(&after[..close + 2]);
            rest = &after[close + 2..];
        } else {
            out.push_str(&after.replace("\\n", "\n"));
            return out;
        }
    }
    out.push_str(&rest.replace("\\n", "\n"));
    out
}

fn parse_wbs(source: &str) -> Option<WbsParsed> {
    let mut merged: Vec<String> = Vec::new();
    let mut pending = String::new();
    for line in source.lines() {
        let trimmed_end = line.trim_end();
        if let Some(stripped) = trimmed_end.strip_suffix('\\') {
            pending.push_str(stripped);
        } else if !pending.is_empty() {
            pending.push_str(trimmed_end);
            merged.push(std::mem::take(&mut pending));
        } else {
            merged.push(trimmed_end.to_string());
        }
    }
    if !pending.is_empty() {
        merged.push(pending);
    }
    let mut flat: Vec<(usize, WbsDirection, Option<String>, String)> = Vec::new();
    let mut links: Vec<WbsLink> = Vec::new();
    for line in &merged {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('\'') {
            continue;
        }
        if trimmed.contains("->")
            && !trimmed.starts_with('*')
            && !trimmed.starts_with('+')
            && !trimmed.starts_with('-')
        {
            let parts: Vec<&str> = trimmed.split("->").collect();
            if parts.len() == 2 {
                let from = parts[0].trim().to_string();
                let to = parts[1].trim().to_string();
                if !from.is_empty() && !to.is_empty() {
                    links.push(WbsLink { from, to });
                }
            }
            continue;
        }
        if !trimmed.starts_with('*') && !trimmed.starts_with('+') && !trimmed.starts_with('-') {
            continue;
        }
        let level = trimmed
            .chars()
            .take_while(|&c| c == '*' || c == '+' || c == '-')
            .count();
        let after_stars = &trimmed[level..];
        let (direction, rest) = if let Some(rest) = after_stars.strip_prefix('>') {
            (WbsDirection::Right, rest)
        } else if let Some(rest) = after_stars.strip_prefix('<') {
            (WbsDirection::Left, rest)
        } else {
            (WbsDirection::Default, after_stars)
        };
        let input = rest.trim();
        let (alias, text) = if input.starts_with('(') {
            if let Some(close) = input.find(')') {
                (
                    Some(input[1..close].trim().to_string()),
                    input[close + 1..].trim().to_string(),
                )
            } else {
                (None, input.to_string())
            }
        } else if let Some(after_quote) = input.strip_prefix('"') {
            if let Some(close) = after_quote.find('"') {
                let quoted = after_quote[..close].to_string();
                let after = after_quote[close + 1..].trim();
                if let Some(rest) = after.strip_prefix("as ") {
                    (Some(rest.trim().to_string()), quoted)
                } else {
                    (None, quoted)
                }
            } else {
                (None, input.to_string())
            }
        } else {
            (None, input.to_string())
        };
        let text = wbs_replace_newlines_outside_links(&text);
        flat.push((level, direction, alias, text));
    }
    if flat.is_empty() {
        return None;
    }
    let (root_level, root_dir, root_alias, root_text) = flat[0].clone();
    let mut root = WbsNode::new(root_text, root_alias, root_dir, root_level);
    wbs_build_children(&mut root, &flat[1..]);
    Some(WbsParsed { root, links })
}

fn wbs_build_children(
    parent: &mut WbsNode,
    remaining: &[(usize, WbsDirection, Option<String>, String)],
) {
    let parent_level = parent.level;
    let mut index = 0usize;
    while index < remaining.len() {
        let (level, ref dir, ref alias, ref text) = remaining[index];
        if level <= parent_level {
            break;
        }
        if level == parent_level + 1 {
            let mut child = WbsNode::new(text.clone(), alias.clone(), *dir, level);
            let child_start = index + 1;
            let mut child_end = child_start;
            while child_end < remaining.len() && remaining[child_end].0 > level {
                child_end += 1;
            }
            if child_start < child_end {
                wbs_build_children(&mut child, &remaining[child_start..child_end]);
            }
            parent.children.push(child);
            index = child_end;
        } else {
            index += 1;
        }
    }
}

const WBS_FONT: f64 = 12.0;
const WBS_LINE_HEIGHT: f64 = 13.96875;
const WBS_ASCENT: f64 = 11.138672;
const WBS_PAD: f64 = 10.0;

fn wbs_node_size(metrics: &MemoizedMetrics<DialectTextMetrics>, text: &str) -> (f64, f64) {
    let visible = wbs_visible(text);
    let lines: Vec<&str> = visible.lines().collect();
    let width = lines
        .iter()
        .map(|line| text_width(metrics, line, "SansSerif", WBS_FONT, false, false))
        .fold(0.0f64, f64::max);
    let count = lines.len().max(1) as f64;
    (width + 20.0, count * WBS_LINE_HEIGHT + 20.0)
}

fn wbs_split_children(node: &WbsNode) -> (Vec<&WbsNode>, Vec<&WbsNode>) {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for child in &node.children {
        if child.direction == WbsDirection::Left {
            left.push(child);
        } else {
            right.push(child);
        }
    }
    (left, right)
}

fn wbs_itf_dim(metrics: &MemoizedMetrics<DialectTextMetrics>, node: &WbsNode) -> (f64, f64) {
    let (main_w, main_h) = wbs_node_size(metrics, &node.text);
    if node.children.is_empty() {
        return (main_w, main_h);
    }
    let (left, right) = wbs_split_children(node);
    let left_w = left
        .iter()
        .map(|c| wbs_itf_dim(metrics, c).0)
        .fold(0.0f64, f64::max);
    let right_w = right
        .iter()
        .map(|c| wbs_itf_dim(metrics, c).0)
        .fold(0.0f64, f64::max);
    let left_h: f64 = left.iter().map(|c| 15.0 + wbs_itf_dim(metrics, c).1).sum();
    let right_h: f64 = right.iter().map(|c| 15.0 + wbs_itf_dim(metrics, c).1).sum();
    let w = (main_w / 2.0).max(10.0 + left_w) + (main_w / 2.0).max(10.0 + right_w);
    let h = main_h + left_h.max(right_h);
    (w, h)
}

fn wbs_itf_w1(metrics: &MemoizedMetrics<DialectTextMetrics>, node: &WbsNode) -> f64 {
    let (main_w, _) = wbs_node_size(metrics, &node.text);
    let (left, _) = wbs_split_children(node);
    let left_w = left
        .iter()
        .map(|c| wbs_itf_dim(metrics, c).0)
        .fold(0.0f64, f64::max);
    (main_w / 2.0).max(10.0 + left_w)
}

struct WbsNodeLayout {
    text: String,
    alias: Option<String>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

struct WbsEdgeLayout {
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
}

fn wbs_layout_itf(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    node: &WbsNode,
    origin_x: f64,
    origin_y: f64,
    nodes: &mut Vec<WbsNodeLayout>,
    edges: &mut Vec<WbsEdgeLayout>,
) {
    let (main_w, main_h) = wbs_node_size(metrics, &node.text);
    let w1 = wbs_itf_w1(metrics, node);
    nodes.push(WbsNodeLayout {
        text: node.text.clone(),
        alias: node.alias.clone(),
        x: origin_x + w1 - main_w / 2.0,
        y: origin_y,
        width: main_w,
        height: main_h,
    });
    if node.children.is_empty() {
        return;
    }
    let (left, right) = wbs_split_children(node);
    let parent_cx = origin_x + w1;
    let parent_by = origin_y + main_h;
    let mut y = parent_by;
    for child in left {
        y += 15.0;
        let dim = wbs_itf_dim(metrics, child);
        let child_ox = parent_cx - dim.0 - 10.0;
        let child_cx = child_ox + wbs_itf_w1(metrics, child);
        edges.push(WbsEdgeLayout {
            from_x: parent_cx,
            from_y: parent_by,
            to_x: child_cx,
            to_y: y,
        });
        wbs_layout_itf(metrics, child, child_ox, y, nodes, edges);
        y += dim.1;
    }
    let mut y = parent_by;
    for child in right {
        y += 15.0;
        let dim = wbs_itf_dim(metrics, child);
        let child_ox = parent_cx + 10.0;
        let child_cx = child_ox + wbs_itf_w1(metrics, child);
        edges.push(WbsEdgeLayout {
            from_x: parent_cx,
            from_y: parent_by,
            to_x: child_cx,
            to_y: y,
        });
        wbs_layout_itf(metrics, child, child_ox, y, nodes, edges);
        y += dim.1;
    }
}

fn wbs_layout_fork(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    node: &WbsNode,
    origin_x: f64,
    origin_y: f64,
    nodes: &mut Vec<WbsNodeLayout>,
    edges: &mut Vec<WbsEdgeLayout>,
) {
    let (main_w, main_h) = wbs_node_size(metrics, &node.text);
    if node.children.is_empty() {
        nodes.push(WbsNodeLayout {
            text: node.text.clone(),
            alias: node.alias.clone(),
            x: origin_x,
            y: origin_y,
            width: main_w,
            height: main_h,
        });
        let cx = origin_x + main_w / 2.0;
        edges.push(WbsEdgeLayout {
            from_x: cx,
            from_y: origin_y + main_h,
            to_x: cx,
            to_y: origin_y + main_h + 20.0,
        });
        return;
    }
    let children: Vec<&WbsNode> = node.children.iter().collect();
    let child_dims: Vec<(f64, f64)> = children.iter().map(|c| wbs_itf_dim(metrics, c)).collect();
    let child_y = origin_y + main_h + 40.0;
    let mut child_positions = Vec::new();
    let mut child_x = origin_x;
    for (index, child) in children.iter().enumerate() {
        let child_cx = child_x + wbs_itf_w1(metrics, child);
        child_positions.push((child_x, child_cx));
        child_x += child_dims[index].0 + 20.0;
    }
    let first_cx = child_positions[0].1;
    let last_cx = child_positions.last().unwrap().1;
    let root_cx = if first_cx < last_cx {
        let pos_main = first_cx + (last_cx - first_cx - main_w) / 2.0;
        pos_main + main_w / 2.0
    } else {
        let total_fork_w: f64 = child_dims.iter().map(|d| d.0).sum::<f64>()
            + (children.len().max(1) as f64 - 1.0) * 20.0;
        origin_x + total_fork_w / 2.0
    };
    nodes.push(WbsNodeLayout {
        text: node.text.clone(),
        alias: node.alias.clone(),
        x: root_cx - main_w / 2.0,
        y: origin_y,
        width: main_w,
        height: main_h,
    });
    for &(_, child_cx) in &child_positions {
        edges.push(WbsEdgeLayout {
            from_x: root_cx,
            from_y: origin_y + main_h,
            to_x: child_cx,
            to_y: child_y,
        });
    }
    for (index, child) in children.iter().enumerate() {
        wbs_layout_itf(
            metrics,
            child,
            child_positions[index].0,
            child_y,
            nodes,
            edges,
        );
    }
}

fn wbs_render_node(
    builder: &mut DrawBuilder,
    index: usize,
    node: &WbsNodeLayout,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
) {
    builder.shape_typed_styled(
        format!("wbs-node:{index}"),
        "rect",
        node.x,
        node.y,
        node.width,
        node.height,
        PLANTUML_PROFILE_PANEL,
        PLANTUML_PROFILE_INK,
        1.5,
        &[],
    );
    let visible = wbs_visible(&node.text);
    for (line_index, line) in visible.lines().enumerate() {
        let _ = metrics;
        let _ = builder.text_styled(
            format!("wbs-text:{index}:{line_index}"),
            node.x + WBS_PAD,
            node.y + WBS_PAD + WBS_ASCENT + line_index as f64 * WBS_LINE_HEIGHT,
            &[line.to_string()],
            "start",
            WBS_FONT,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }
}

fn wbs_render_itf(
    builder: &mut DrawBuilder,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    nodes: &[WbsNodeLayout],
    parent_children: &BTreeMap<usize, Vec<(usize, usize)>>,
    node_idx: usize,
) {
    wbs_render_node(builder, node_idx, &nodes[node_idx], metrics);
    let Some(child_list) = parent_children.get(&node_idx) else {
        return;
    };
    let parent_cx = nodes[node_idx].x + nodes[node_idx].width / 2.0;
    let mut left = Vec::new();
    let mut right = Vec::new();
    for &(_, ci) in child_list {
        let child_cx = nodes[ci].x + nodes[ci].width / 2.0;
        if child_cx < parent_cx {
            left.push(ci);
        } else {
            right.push(ci);
        }
    }
    let mut last_mid = 0.0f64;
    for ci in left {
        let child = &nodes[ci];
        let mid_y = child.y + child.height / 2.0;
        line_geometry(
            builder,
            format!("wbs-edge:{node_idx}:{ci}"),
            child.x + child.width,
            mid_y,
            parent_cx,
            mid_y,
            PLANTUML_PROFILE_INK,
            1.5,
        );
        wbs_render_itf(builder, metrics, nodes, parent_children, ci);
        last_mid = last_mid.max(mid_y);
    }
    for ci in right {
        let child = &nodes[ci];
        let mid_y = child.y + child.height / 2.0;
        line_geometry(
            builder,
            format!("wbs-edge:{node_idx}:{ci}"),
            parent_cx,
            mid_y,
            child.x,
            mid_y,
            PLANTUML_PROFILE_INK,
            1.5,
        );
        wbs_render_itf(builder, metrics, nodes, parent_children, ci);
        last_mid = last_mid.max(mid_y);
    }
    line_geometry(
        builder,
        format!("wbs-vline:{node_idx}"),
        parent_cx,
        nodes[node_idx].y + nodes[node_idx].height,
        parent_cx,
        last_mid,
        PLANTUML_PROFILE_INK,
        1.5,
    );
}

fn draw_wbs(
    source: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let parsed = parse_wbs(source)?;
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    wbs_layout_fork(metrics, &parsed.root, 10.0, 10.0, &mut nodes, &mut edges);
    let mut alias_rect: BTreeMap<String, (f64, f64, f64, f64)> = BTreeMap::new();
    for node in &nodes {
        if let Some(alias) = &node.alias {
            alias_rect.insert(alias.clone(), (node.x, node.y, node.width, node.height));
        }
    }
    let mut extra_links: Vec<WbsEdgeLayout> = Vec::new();
    for link in &parsed.links {
        if let (Some(&(fx, fy, fw, fh)), Some(&(tx, _, tw, _))) =
            (alias_rect.get(&link.from), alias_rect.get(&link.to))
        {
            let from_cx = fx + fw / 2.0;
            let to_cx = tx + tw / 2.0;
            let link_y = fy + fh / 2.0;
            let (lx_from, lx_to) = if from_cx > to_cx {
                (fx, tx + tw)
            } else {
                (fx + fw, tx)
            };
            extra_links.push(WbsEdgeLayout {
                from_x: lx_from,
                from_y: link_y,
                to_x: lx_to,
                to_y: link_y,
            });
        }
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = 0.0f64;
    let mut max_y = 0.0f64;
    for node in &nodes {
        min_x = min_x.min(node.x);
        min_y = min_y.min(node.y);
        max_x = max_x.max(node.x + node.width - 1.0);
        max_y = max_y.max(node.y + node.height - 1.0);
    }
    for edge in &edges {
        max_x = max_x.max(edge.from_x).max(edge.to_x);
        max_y = max_y.max(edge.from_y).max(edge.to_y);
    }
    let sx = if min_x < 10.0 { 10.0 - min_x } else { 0.0 };
    let sy = if min_y < 10.0 { 10.0 - min_y } else { 0.0 };
    if sx > 0.0 || sy > 0.0 {
        for node in &mut nodes {
            node.x += sx;
            node.y += sy;
        }
        for edge in &mut edges {
            edge.from_x += sx;
            edge.to_x += sx;
            edge.from_y += sy;
            edge.to_y += sy;
        }
        for link in &mut extra_links {
            link.from_x += sx;
            link.to_x += sx;
            link.from_y += sy;
            link.to_y += sy;
        }
        max_x += sx;
        max_y += sy;
    }
    let mut parent_children: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
    let mut child_nodes = vec![false; nodes.len()];
    for (ei, edge) in edges.iter().enumerate() {
        let parent_idx = nodes.iter().position(|n| {
            let cx = n.x + n.width / 2.0;
            let by = n.y + n.height;
            (cx - edge.from_x).abs() < 0.01 && (by - edge.from_y).abs() < 0.01
        });
        let child_idx = nodes.iter().position(|n| {
            let cx = n.x + n.width / 2.0;
            (cx - edge.to_x).abs() < 0.01 && (n.y - edge.to_y).abs() < 0.01
        });
        if let (Some(pi), Some(ci)) = (parent_idx, child_idx) {
            parent_children.entry(pi).or_default().push((ei, ci));
            child_nodes[ci] = true;
        }
    }
    let matched: Vec<bool> = {
        let mut m = vec![false; edges.len()];
        for list in parent_children.values() {
            for &(ei, _) in list {
                m[ei] = true;
            }
        }
        m
    };
    let root_idx = nodes
        .iter()
        .enumerate()
        .find(|(i, _)| !child_nodes[*i])
        .map(|(i, _)| i)
        .unwrap_or(0);
    if let Some(child_list) = parent_children.get(&root_idx) {
        let first_edge = &edges[child_list[0].0];
        let connector_y = (first_edge.from_y + first_edge.to_y) / 2.0;
        for &(ei, ci) in child_list {
            let edge = &edges[ei];
            line_geometry(
                builder,
                format!("wbs-root-down:{ci}"),
                edge.to_x,
                connector_y,
                edge.to_x,
                edge.to_y,
                PLANTUML_PROFILE_INK,
                1.5,
            );
            wbs_render_itf(builder, metrics, &nodes, &parent_children, ci);
        }
        let root_node = &nodes[root_idx];
        let root_cx = root_node.x + root_node.width / 2.0;
        let min_cx = child_list
            .iter()
            .map(|&(ei, _)| edges[ei].to_x)
            .fold(f64::INFINITY, f64::min);
        let max_cx = child_list
            .iter()
            .map(|&(ei, _)| edges[ei].to_x)
            .fold(f64::NEG_INFINITY, f64::max);
        let bar_left = min_cx.min(root_cx);
        let bar_right = max_cx.max(root_cx);
        if (bar_right - bar_left).abs() > 0.01 {
            line_geometry(
                builder,
                "wbs-root-bar".to_string(),
                bar_left,
                connector_y,
                bar_right,
                connector_y,
                PLANTUML_PROFILE_INK,
                1.5,
            );
        }
        wbs_render_node(builder, root_idx, root_node, metrics);
        line_geometry(
            builder,
            "wbs-root-stem".to_string(),
            root_cx,
            root_node.y + root_node.height,
            root_cx,
            connector_y,
            PLANTUML_PROFILE_INK,
            1.5,
        );
    } else {
        wbs_render_node(builder, root_idx, &nodes[root_idx], metrics);
    }
    for (ei, edge) in edges.iter().enumerate() {
        if matched[ei] {
            continue;
        }
        if (edge.from_x - edge.to_x).abs() < 0.01 && (edge.from_y - edge.to_y).abs() < 0.01 {
            continue;
        }
        line_geometry(
            builder,
            format!("wbs-stub:{ei}"),
            edge.from_x,
            edge.from_y,
            edge.to_x,
            edge.to_y,
            PLANTUML_PROFILE_INK,
            1.5,
        );
    }
    for (index, link) in extra_links.iter().enumerate() {
        line_geometry(
            builder,
            format!("wbs-link:{index}"),
            link.from_x,
            link.from_y,
            link.to_x,
            link.to_y,
            PLANTUML_PROFILE_INK,
            1.0,
        );
        let dx = link.to_x - link.from_x;
        let dy = link.to_y - link.from_y;
        let len = (dx * dx + dy * dy).sqrt();
        if len > 0.0 {
            let ux = dx / len;
            let uy = dy / len;
            let back = 9.0;
            let spread = 4.0;
            let base_x = link.to_x - ux * back;
            let base_y = link.to_y - uy * back;
            let left_x = base_x + uy * spread;
            let left_y = base_y - ux * spread;
            let mid_x = link.to_x - ux * 5.0;
            let mid_y = link.to_y - uy * 5.0;
            let right_x = base_x - uy * spread;
            let right_y = base_y + ux * spread;
            let points = [
                (link.to_x, link.to_y),
                (left_x, left_y),
                (mid_x, mid_y),
                (right_x, right_y),
                (link.to_x, link.to_y),
            ];
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("polygon"));
            geometry.insert("points".to_string(), points_attr(&points));
            builder.shape_geometry_styled(
                format!("wbs-arrow:{index}"),
                geometry,
                PLANTUML_PROFILE_INK,
                PLANTUML_PROFILE_INK,
                1.0,
                &[],
            );
        }
    }
    Some((
        canvas_dim(max_x + 10.0 + 1.0),
        canvas_dim(max_y + 10.0 + 1.0),
    ))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum BpmDir {
    North,
    East,
    South,
    West,
}

#[derive(Clone, PartialEq, Eq)]
enum BpmType {
    Start,
    Merge,
    DockedEvent,
    #[allow(dead_code)]
    End,
}

struct BpmElement {
    kind: BpmType,
    label: Option<String>,
    id: Option<String>,
}

enum BpmEvent {
    Add(BpmElement),
    Goto(String),
    Resume(String),
}

struct BpmBranch {
    uid: usize,
    counter: usize,
}

impl BpmBranch {
    fn entry_id(&self) -> String {
        format!("$branchA{}", self.uid)
    }

    fn exit_id(&self) -> String {
        format!("$branchB{}", self.uid)
    }
}

fn bpm_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '@'))
}

fn bpm_parse_merge_id(line: &str) -> Option<String> {
    let rest = line.strip_suffix("<+>")?;
    let id = rest.strip_suffix(':').unwrap_or(rest).trim();
    if bpm_valid_id(id) {
        Some(id.to_string())
    } else {
        None
    }
}

fn bpm_parse_keyword_id(line: &str, keyword: &str) -> Option<String> {
    let mut parts = line.split_whitespace();
    if parts.next()? != keyword {
        return None;
    }
    let id = parts.next()?;
    if parts.next().is_some() || !bpm_valid_id(id) {
        return None;
    }
    Some(id.to_string())
}

fn parse_bpm_events(source: &str) -> Option<Vec<BpmEvent>> {
    let mut events = Vec::new();
    let mut branches: Vec<BpmBranch> = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('\'') {
            continue;
        }
        if trimmed.starts_with(':') && trimmed.ends_with(';') && trimmed.len() >= 2 {
            events.push(BpmEvent::Add(BpmElement {
                kind: BpmType::DockedEvent,
                label: Some(trimmed[1..trimmed.len() - 1].to_string()),
                id: None,
            }));
            continue;
        }
        if let Some(id) = bpm_parse_merge_id(trimmed) {
            events.push(BpmEvent::Add(BpmElement {
                kind: BpmType::Merge,
                label: None,
                id: Some(id),
            }));
            continue;
        }
        if let Some(id) = bpm_parse_keyword_id(trimmed, "goto") {
            events.push(BpmEvent::Goto(id));
            continue;
        }
        if let Some(id) = bpm_parse_keyword_id(trimmed, "resume") {
            events.push(BpmEvent::Resume(id));
            continue;
        }
        if trimmed == "new branch" {
            let uid = events.len();
            let branch = BpmBranch { uid, counter: 1 };
            events.push(BpmEvent::Add(BpmElement {
                kind: BpmType::Merge,
                label: None,
                id: Some(branch.entry_id()),
            }));
            branches.push(branch);
            continue;
        }
        if trimmed == "else" {
            if let Some(branch) = branches.last_mut() {
                branch.counter += 1;
                if branch.counter == 2 {
                    events.push(BpmEvent::Add(BpmElement {
                        kind: BpmType::Merge,
                        label: None,
                        id: Some(branch.exit_id()),
                    }));
                    events.push(BpmEvent::Resume(branch.entry_id()));
                } else {
                    events.push(BpmEvent::Goto(branch.exit_id()));
                    events.push(BpmEvent::Resume(branch.entry_id()));
                }
            }
            continue;
        }
        if trimmed == "end branch" {
            if let Some(branch) = branches.pop() {
                events.push(BpmEvent::Goto(branch.exit_id()));
            }
            continue;
        }
    }
    if events.is_empty() {
        None
    } else {
        Some(events)
    }
}

#[derive(Clone)]
struct BpmGridElement {
    kind: BpmType,
    label: Option<String>,
    id: Option<String>,
    connectors: Vec<BpmDir>,
    destinations: Vec<usize>,
}

#[derive(Clone)]
enum BpmCell {
    Element(BpmGridElement),
    Connector(Vec<BpmDir>),
}

struct BpmGrid {
    lines: Vec<usize>,
    cols: Vec<usize>,
    cells: BTreeMap<(usize, usize), BpmCell>,
    next_line: usize,
    next_col: usize,
}

impl BpmGrid {
    fn new() -> Self {
        Self {
            lines: vec![0],
            cols: vec![0],
            cells: BTreeMap::new(),
            next_line: 1,
            next_col: 1,
        }
    }

    fn root(&self) -> (usize, usize) {
        (self.lines[0], self.cols[0])
    }

    fn insert_col_after(&mut self, after: usize) -> usize {
        let id = self.next_col;
        self.next_col += 1;
        let pos = self.cols.iter().position(|c| *c == after).unwrap();
        self.cols.insert(pos + 1, id);
        id
    }

    fn insert_line_after(&mut self, after: usize) -> usize {
        let id = self.next_line;
        self.next_line += 1;
        let pos = self.lines.iter().position(|l| *l == after).unwrap();
        self.lines.insert(pos + 1, id);
        id
    }

    fn line_index(&self, line: usize) -> usize {
        self.lines.iter().position(|l| *l == line).unwrap()
    }

    fn col_index(&self, col: usize) -> usize {
        self.cols.iter().position(|c| *c == col).unwrap()
    }

    fn find_by_id(&self, id: &str) -> Option<(usize, usize)> {
        self.cells.iter().find_map(|(coord, cell)| match cell {
            BpmCell::Element(e) if e.id.as_deref() == Some(id) => Some(*coord),
            _ => None,
        })
    }

    fn add_puzzle(&mut self, line: usize, col: usize, dirs: &[BpmDir]) {
        let coord = (line, col);
        match self.cells.get_mut(&coord) {
            Some(BpmCell::Connector(existing)) => {
                for dir in dirs {
                    if !existing.contains(dir) {
                        existing.push(*dir);
                    }
                }
            }
            None => {
                self.cells.insert(coord, BpmCell::Connector(dirs.to_vec()));
            }
            Some(BpmCell::Element(e)) => {
                for dir in dirs {
                    if !e.connectors.contains(dir) {
                        e.connectors.push(*dir);
                    }
                }
            }
        }
    }

    fn append_connector(&mut self, coord: (usize, usize), dir: BpmDir) {
        if let Some(BpmCell::Element(e)) = self.cells.get_mut(&coord)
            && !e.connectors.contains(&dir)
        {
            e.connectors.push(dir);
        }
    }

    fn used_cols_of(&self, line: usize) -> bool {
        self.cells.keys().any(|(l, _)| *l == line)
    }

    fn remove_line(&mut self, line: usize) {
        self.cells.retain(|(l, _), _| *l != line);
        self.lines.retain(|l| *l != line);
    }

    fn clean_empty_lines(&mut self) -> bool {
        let lines = self.lines.clone();
        let mut removed = false;
        for line in lines {
            if !self.used_cols_of(line) {
                self.remove_line(line);
                removed = true;
            }
        }
        removed
    }

    fn cells_mergeable(&self, c1: Option<&BpmCell>, c2: Option<&BpmCell>) -> bool {
        match (c1, c2) {
            (None, _) | (_, None) => true,
            (Some(BpmCell::Connector(_)), Some(BpmCell::Connector(_))) => true,
            (Some(BpmCell::Connector(dirs)), Some(BpmCell::Element(_))) => {
                (dirs.contains(&BpmDir::North) && dirs.contains(&BpmDir::South))
                    || (dirs.contains(&BpmDir::South) && dirs.contains(&BpmDir::West))
            }
            (Some(BpmCell::Element(_)), Some(BpmCell::Connector(dirs))) => {
                dirs.contains(&BpmDir::North) && dirs.contains(&BpmDir::South)
            }
            (Some(BpmCell::Element(_)), Some(BpmCell::Element(_))) => false,
        }
    }

    fn lines_mergeable(&self, line1: usize, line2: usize) -> bool {
        for col in &self.cols {
            let c1 = self.cells.get(&(line1, *col));
            let c2 = self.cells.get(&(line2, *col));
            if !self.cells_mergeable(c1, c2) {
                return false;
            }
        }
        true
    }

    fn merge_lines(&mut self, line1: usize, line2: usize) {
        let cols = self.cols.clone();
        for col in cols {
            let coord1 = (line1, col);
            let coord2 = (line2, col);
            let Some(data2) = self.cells.remove(&coord2) else {
                continue;
            };
            let existing = self.cells.get(&coord1).cloned();
            match (existing, data2) {
                (None, data2) => {
                    self.cells.insert(coord1, data2);
                }
                (Some(BpmCell::Element(_)), _) => {}
                (Some(BpmCell::Connector(dirs1)), BpmCell::Element(mut e2)) => {
                    if dirs1.contains(&BpmDir::South) && dirs1.contains(&BpmDir::West) {
                        e2.connectors.retain(|d| *d != BpmDir::North);
                        if !e2.connectors.contains(&BpmDir::West) {
                            e2.connectors.push(BpmDir::West);
                        }
                    }
                    self.cells.insert(coord1, BpmCell::Element(e2));
                }
                (Some(BpmCell::Connector(_)), BpmCell::Connector(dirs2)) => {
                    self.cells.insert(coord1, BpmCell::Connector(dirs2));
                }
            }
        }
        self.remove_line(line2);
    }

    fn clean_interleaving_lines(&mut self) -> bool {
        let lines = self.lines.clone();
        for index in 0..lines.len().saturating_sub(1) {
            if self.lines_mergeable(lines[index], lines[index + 1]) {
                self.merge_lines(lines[index], lines[index + 1]);
                return true;
            }
        }
        false
    }

    fn clean(&mut self) {
        loop {
            let a = self.clean_empty_lines();
            let b = self.clean_interleaving_lines();
            if !a && !b {
                break;
            }
        }
    }
}

fn bpm_element_size(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    kind: &BpmType,
    label: Option<&str>,
) -> (f64, f64) {
    match kind {
        BpmType::Start | BpmType::End => (20.0, 20.0),
        BpmType::Merge => (24.0, 24.0),
        BpmType::DockedEvent => {
            let text = label.unwrap_or("");
            let tw = text_width(metrics, text, "SansSerif", 12.0, false, false);
            let line_h = metrics
                .inner()
                .measure_with_family("", "SansSerif", 12.0, false, false)
                .height;
            (tw + 20.0, line_h + 20.0)
        }
    }
}

fn bpm_add_destination(grid: &mut BpmGrid, src: (usize, usize), dest: (usize, usize)) {
    if let Some(BpmCell::Element(e)) = grid.cells.get_mut(&src) {
        e.destinations.push(dest.0 * 10000 + dest.1);
    }
}

fn bpm_draw_start_horizontal(grid: &mut BpmGrid, src: (usize, usize), dest: (usize, usize)) {
    if src == dest {
        return;
    }
    let src_ci = grid.col_index(src.1);
    let dest_ci = grid.col_index(dest.1);
    let src_li = grid.line_index(src.0);
    let dest_li = grid.line_index(dest.0);
    let col_dir = if src_ci < dest_ci {
        BpmDir::East
    } else {
        BpmDir::West
    };
    grid.append_connector(src, col_dir);
    let (min_ci, max_ci) = if src_ci < dest_ci {
        (src_ci, dest_ci)
    } else {
        (dest_ci, src_ci)
    };
    for ci in (min_ci + 1)..max_ci {
        let col = grid.cols[ci];
        grid.add_puzzle(src.0, col, &[BpmDir::East, BpmDir::West]);
    }
    let (min_li, max_li) = if src_li < dest_li {
        (src_li, dest_li)
    } else {
        (dest_li, src_li)
    };
    for li in (min_li + 1)..max_li {
        let line = grid.lines[li];
        grid.add_puzzle(line, dest.1, &[BpmDir::North, BpmDir::South]);
    }
    if src.0 == dest.0 {
        let dest_dir = if col_dir == BpmDir::East {
            BpmDir::West
        } else {
            BpmDir::East
        };
        grid.append_connector(dest, dest_dir);
    }
    if src.0 != dest.0 && src.1 != dest.1 {
        let h_dir = if dest_ci > src_ci {
            BpmDir::West
        } else {
            BpmDir::East
        };
        let v_dir = if dest_li > src_li {
            BpmDir::South
        } else {
            BpmDir::North
        };
        grid.add_puzzle(src.0, dest.1, &[h_dir, v_dir]);
        let dest_dir = if src_li > dest_li {
            BpmDir::South
        } else {
            BpmDir::North
        };
        grid.append_connector(dest, dest_dir);
    }
}

fn bpm_draw_start_vertical(grid: &mut BpmGrid, src: (usize, usize), dest: (usize, usize)) {
    if src == dest {
        return;
    }
    let src_li = grid.line_index(src.0);
    let dest_li = grid.line_index(dest.0);
    let src_ci = grid.col_index(src.1);
    let dest_ci = grid.col_index(dest.1);
    let line_dir = if src_li < dest_li {
        BpmDir::South
    } else {
        BpmDir::North
    };
    grid.append_connector(src, line_dir);
    let (min_li, max_li) = if src_li < dest_li {
        (src_li, dest_li)
    } else {
        (dest_li, src_li)
    };
    for li in (min_li + 1)..max_li {
        let line = grid.lines[li];
        grid.add_puzzle(line, src.1, &[BpmDir::North, BpmDir::South]);
    }
    let (min_ci, max_ci) = if src_ci < dest_ci {
        (src_ci, dest_ci)
    } else {
        (dest_ci, src_ci)
    };
    for ci in (min_ci + 1)..max_ci {
        let col = grid.cols[ci];
        grid.add_puzzle(dest.0, col, &[BpmDir::East, BpmDir::West]);
    }
    if src.0 == dest.0 {
        let dest_dir = if line_dir == BpmDir::South {
            BpmDir::North
        } else {
            BpmDir::South
        };
        grid.append_connector(dest, dest_dir);
    }
    if src.0 != dest.0 && src.1 != dest.1 {
        let v_dir = if dest_li > src_li {
            BpmDir::North
        } else {
            BpmDir::South
        };
        let h_dir = if dest_ci > src_ci {
            BpmDir::East
        } else {
            BpmDir::West
        };
        grid.add_puzzle(dest.0, src.1, &[v_dir, h_dir]);
        let dest_dir = if src_ci > dest_ci {
            BpmDir::East
        } else {
            BpmDir::West
        };
        grid.append_connector(dest, dest_dir);
    }
}

fn bpm_add_connections(grid: &mut BpmGrid) {
    let mut connections: Vec<((usize, usize), Vec<usize>)> = Vec::new();
    for (coord, cell) in &grid.cells {
        if let BpmCell::Element(e) = cell
            && !e.destinations.is_empty()
        {
            connections.push((*coord, e.destinations.clone()));
        }
    }
    for (src, dests) in connections {
        for (index, packed) in dests.into_iter().enumerate() {
            let dest = (packed / 10000, packed % 10000);
            if index == 0 {
                bpm_draw_start_horizontal(grid, src, dest);
            } else {
                bpm_draw_start_vertical(grid, src, dest);
            }
        }
    }
}

struct BpmLayoutCell {
    kind: BpmType,
    label: Option<String>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    connectors: Vec<BpmDir>,
}

struct BpmLayoutConnector {
    x: f64,
    y: f64,
    dirs: Vec<BpmDir>,
}

struct BpmLayoutLine {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

struct BpmLayout {
    width: f64,
    height: f64,
    cells: Vec<(usize, usize, BpmLayoutCell)>,
    connectors: Vec<(usize, usize, BpmLayoutConnector)>,
    grid_lines: Vec<BpmLayoutLine>,
}

fn layout_bpm(source: &str, metrics: &MemoizedMetrics<DialectTextMetrics>) -> Option<BpmLayout> {
    let events = parse_bpm_events(source)?;
    let mut grid = BpmGrid::new();
    let root = grid.root();
    let mut current = root;
    let mut last = root;
    grid.cells.insert(
        root,
        BpmCell::Element(BpmGridElement {
            kind: BpmType::Start,
            label: None,
            id: None,
            connectors: Vec::new(),
            destinations: Vec::new(),
        }),
    );
    for event in events {
        match event {
            BpmEvent::Add(element) => {
                let new_col = grid.insert_col_after(current.1);
                current = (current.0, new_col);
                grid.cells.insert(
                    current,
                    BpmCell::Element(BpmGridElement {
                        kind: element.kind,
                        label: element.label,
                        id: element.id,
                        connectors: Vec::new(),
                        destinations: Vec::new(),
                    }),
                );
                bpm_add_destination(&mut grid, last, current);
                last = current;
            }
            BpmEvent::Resume(id) => {
                if let Some(dest) = grid.find_by_id(&id) {
                    current = dest;
                    last = dest;
                    let new_line = grid.insert_line_after(current.0);
                    current = (new_line, current.1);
                }
            }
            BpmEvent::Goto(id) => {
                if let Some(dest) = grid.find_by_id(&id) {
                    let src = last;
                    last = dest;
                    let new_line = grid.insert_line_after(dest.0);
                    current = (new_line, dest.1);
                    bpm_add_destination(&mut grid, src, dest);
                }
            }
        }
    }
    bpm_add_connections(&mut grid);
    grid.clean();
    let num_lines = grid.lines.len();
    let num_cols = grid.cols.len();
    let mut col_widths = vec![0.0f64; num_cols];
    let mut row_heights = vec![0.0f64; num_lines];
    for (coord, cell) in &grid.cells {
        let li = grid.line_index(coord.0);
        let ci = grid.col_index(coord.1);
        let (w, h) = match cell {
            BpmCell::Element(e) => bpm_element_size(metrics, &e.kind, e.label.as_deref()),
            BpmCell::Connector(_) => (0.0, 0.0),
        };
        col_widths[ci] = col_widths[ci].max(w);
        row_heights[li] = row_heights[li].max(h);
    }
    let margin = 30.0;
    let total_width: f64 = col_widths.iter().map(|w| w + margin).sum();
    let total_height: f64 = row_heights.iter().map(|h| h + margin).sum();
    let mut col_starts = vec![0.0f64; num_cols];
    let mut running = 0.0;
    for ci in 0..num_cols {
        col_starts[ci] = running;
        running += col_widths[ci] + margin;
    }
    let mut row_starts = vec![0.0f64; num_lines];
    running = 0.0;
    for li in 0..num_lines {
        row_starts[li] = running;
        running += row_heights[li] + margin;
    }
    let mut cells = Vec::new();
    let mut connectors = Vec::new();
    for (coord, cell) in &grid.cells {
        let li = grid.line_index(coord.0);
        let ci = grid.col_index(coord.1);
        let cell_x = col_starts[ci];
        let cell_y = row_starts[li];
        let cw = col_widths[ci];
        let ch = row_heights[li];
        match cell {
            BpmCell::Element(e) => {
                let (ew, eh) = bpm_element_size(metrics, &e.kind, e.label.as_deref());
                cells.push((
                    li,
                    ci,
                    BpmLayoutCell {
                        kind: e.kind.clone(),
                        label: e.label.clone(),
                        x: cell_x + (cw + margin - ew) / 2.0,
                        y: cell_y + (ch + margin - eh) / 2.0,
                        width: ew,
                        height: eh,
                        connectors: e.connectors.clone(),
                    },
                ));
            }
            BpmCell::Connector(dirs) => {
                let dim = 20.0;
                connectors.push((
                    li,
                    ci,
                    BpmLayoutConnector {
                        x: cell_x + (cw + margin - dim) / 2.0,
                        y: cell_y + (ch + margin - dim) / 2.0,
                        dirs: dirs.clone(),
                    },
                ));
            }
        }
    }
    let mut grid_lines = Vec::new();
    for &y in &row_starts {
        grid_lines.push(BpmLayoutLine {
            x1: 0.0,
            y1: y,
            x2: total_width,
            y2: y,
        });
    }
    for &x in &col_starts {
        grid_lines.push(BpmLayoutLine {
            x1: x,
            y1: 0.0,
            x2: x,
            y2: total_height,
        });
    }
    Some(BpmLayout {
        width: total_width,
        height: total_height,
        cells,
        connectors,
        grid_lines,
    })
}

fn bpm_line(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    color: &str,
) {
    line_geometry(builder, id, x1, y1, x2, y2, color, 1.0);
}

fn draw_bpm(
    source: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let layout = layout_bpm(source, metrics)?;
    let margin = 10.0f64;
    for (index, line) in layout.grid_lines.iter().enumerate() {
        bpm_line(
            builder,
            format!("bpm-grid:{index}"),
            line.x1 + margin,
            line.y1 + margin,
            line.x2 + margin,
            line.y2 + margin,
            PLANTUML_PROFILE_BLACK,
        );
    }
    let mut order: Vec<(usize, usize, bool, usize)> = Vec::new();
    for (i, (row, col, _)) in layout.cells.iter().enumerate() {
        order.push((*row, *col, true, i));
    }
    for (i, (row, col, _)) in layout.connectors.iter().enumerate() {
        order.push((*row, *col, false, i));
    }
    order.sort_by_key(|&(row, col, is_element, _)| (row, col, !is_element));
    let ascent = font_ascent(metrics, "SansSerif", 12.0, false, false);
    for &(_, _, is_element, index) in &order {
        if is_element {
            let (_, _, cell) = &layout.cells[index];
            let x = cell.x + margin;
            let y = cell.y + margin;
            let cx = x + cell.width / 2.0;
            let cy = y + cell.height / 2.0;
            match cell.kind {
                BpmType::Start => {
                    builder.shape_typed_styled(
                        format!("bpm-start:{index}"),
                        "ellipse",
                        x,
                        y,
                        cell.width,
                        cell.height,
                        PLANTUML_PROFILE_PANEL,
                        PLANTUML_PROFILE_INK,
                        0.5,
                        &[],
                    );
                }
                BpmType::End => {
                    builder.shape_typed_styled(
                        format!("bpm-end:{index}"),
                        "ellipse",
                        x,
                        y,
                        cell.width,
                        cell.height,
                        PLANTUML_PROFILE_PANEL,
                        PLANTUML_PROFILE_INK,
                        1.5,
                        &[],
                    );
                }
                BpmType::Merge => {
                    let points = [
                        (cx, cy - 12.0),
                        (cx + 12.0, cy),
                        (cx, cy + 12.0),
                        (cx - 12.0, cy),
                        (cx, cy - 12.0),
                    ];
                    let mut geometry = BTreeMap::new();
                    geometry.insert("shape".to_string(), Attr::str("polygon"));
                    geometry.insert("points".to_string(), points_attr(&points));
                    builder.shape_geometry_styled(
                        format!("bpm-merge:{index}"),
                        geometry,
                        PLANTUML_PROFILE_BACKGROUND,
                        PLANTUML_PROFILE_MAROON,
                        0.5,
                        &[],
                    );
                }
                BpmType::DockedEvent => {
                    rounded_rect(
                        builder,
                        format!("bpm-task:{index}"),
                        x,
                        y,
                        cell.width,
                        cell.height,
                        12.5,
                        12.5,
                        PLANTUML_PROFILE_PANEL,
                        PLANTUML_PROFILE_INK,
                        0.5,
                    );
                    if let Some(label) = &cell.label {
                        let _ = builder.text_styled(
                            format!("bpm-task-text:{index}"),
                            x + 10.0,
                            y + 10.0 + ascent,
                            std::slice::from_ref(label),
                            "start",
                            12.0,
                            PLANTUML_PROFILE_BLACK,
                            Some("sans-serif"),
                            false,
                        );
                    }
                }
            }
            for dir in [BpmDir::North, BpmDir::East, BpmDir::South, BpmDir::West] {
                if !cell.connectors.contains(&dir) {
                    continue;
                }
                let (x1, y1, x2, y2) = match dir {
                    BpmDir::East => (cx + cell.width / 2.0, cy, cx + cell.width / 2.0 + 10.0, cy),
                    BpmDir::West => (cx - cell.width / 2.0 - 10.0, cy, cx - cell.width / 2.0, cy),
                    BpmDir::North => (
                        cx,
                        cy - cell.height / 2.0 - 10.0,
                        cx,
                        cy - cell.height / 2.0,
                    ),
                    BpmDir::South => (
                        cx,
                        cy + cell.height / 2.0,
                        cx,
                        cy + cell.height / 2.0 + 10.0,
                    ),
                };
                bpm_line(
                    builder,
                    format!("bpm-conn:{index}:{}", dir as u8),
                    x1,
                    y1,
                    x2,
                    y2,
                    PLANTUML_PROFILE_RED,
                );
            }
        } else {
            let (_, _, conn) = &layout.connectors[index];
            let ox = conn.x + margin;
            let oy = conn.y + margin;
            for dir in [BpmDir::North, BpmDir::East, BpmDir::South, BpmDir::West] {
                if !conn.dirs.contains(&dir) {
                    continue;
                }
                let (x1, y1, x2, y2) = match dir {
                    BpmDir::West => (ox, oy + 10.0, ox + 10.0, oy + 10.0),
                    BpmDir::East => (ox + 10.0, oy + 10.0, ox + 20.0, oy + 10.0),
                    BpmDir::North => (ox + 10.0, oy, ox + 10.0, oy + 10.0),
                    BpmDir::South => (ox + 10.0, oy + 10.0, ox + 10.0, oy + 20.0),
                };
                bpm_line(
                    builder,
                    format!("bpm-puzzle:{index}:{}", dir as u8),
                    x1,
                    y1,
                    x2,
                    y2,
                    PLANTUML_PROFILE_BLUE,
                );
            }
        }
    }
    Some((
        canvas_dim(layout.width + 20.0 + 1.0),
        canvas_dim(layout.height + 20.0 + 1.0),
    ))
}

pub(crate) fn materialize_text_profile(
    op: &Operation,
    profile: DialectProfile,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    let kind = op_str(op, "text_kind")?.trim().to_ascii_lowercase();
    let id = op_str(op, "id").unwrap_or("text");
    let content = op_str(op, "content").unwrap_or("");
    let metrics = profile.metrics();
    match kind.as_str() {
        "math" | "latex" => {
            let display = content.trim().replace(' ', "\u{a0}");
            let measure = metrics.measure_with_family(&display, "Monospaced", 14.0, false, false);
            let layout_w = 5.0 + measure.width + 1.0;
            let layout_h = 5.0 + measure.height - 1.0;
            let _ = builder.text_styled(
                format!("plantuml-text:{id}"),
                5.0,
                5.0 + measure.ascent,
                &[display],
                "start",
                14.0,
                PLANTUML_PROFILE_BLACK,
                Some("monospace"),
                false,
            );
            Some((
                ((layout_w + 1.0) as i32 as f64).max(10.0),
                ((layout_h + 1.0) as i32 as f64).max(10.0),
            ))
        }
        "def" => {
            let display = content.trim();
            let measure = metrics.measure_with_family(display, "SansSerif", 14.0, false, false);
            let layout_w = measure.width + 1.0;
            let layout_h = measure.height - 1.0;
            let _ = builder.text_styled(
                format!("plantuml-text:{id}"),
                0.0,
                measure.ascent,
                &[display.to_string()],
                "start",
                14.0,
                PLANTUML_PROFILE_BLACK,
                Some("sans-serif"),
                false,
            );
            Some((
                ((layout_w + 1.0) as i32 as f64).max(10.0),
                ((layout_h + 1.0) as i32 as f64).max(10.0),
            ))
        }
        "creole" => {
            let bullet_radius = 2.5;
            let bullet_dim_w = 12.0;
            let bullet_dim_h = 5.0;
            let bullet_starting_altitude = -5.0;
            let bullet_dx = 3.0;
            let text_limit_footprint = 1.5;
            let mut y_top = 0.0f64;
            let mut max_x = 0.0f64;
            let mut max_y = 0.0f64;
            let mut index = 0usize;
            for line in content.lines() {
                let t = line.trim();
                if t.is_empty() {
                    continue;
                }
                let heading_level = t.chars().take_while(|&c| c == '=').count();
                if heading_level > 0 && heading_level <= 5 {
                    let text = t[heading_level..].trim();
                    if text.is_empty() {
                        continue;
                    }
                    let fs = match heading_level {
                        1 => 18.0,
                        2 => 16.0,
                        _ => 14.0,
                    };
                    let measure = metrics.measure_with_family(text, "Serif", fs, true, false);
                    let baseline = y_top + measure.ascent;
                    let _ = builder.text_styled(
                        format!("plantuml-creole:{id}:{index}"),
                        0.0,
                        baseline,
                        &[text.to_string()],
                        "start",
                        fs,
                        PLANTUML_PROFILE_BLACK,
                        Some("Serif"),
                        true,
                    );
                    max_x = max_x.max(measure.width);
                    max_y = max_y.max(baseline + text_limit_footprint);
                    y_top += measure.height;
                    index += 1;
                    continue;
                }
                let bullet_level = t.chars().take_while(|&c| c == '*').count();
                if bullet_level > 0 {
                    let text = t[bullet_level..].trim();
                    let measure = metrics.measure_with_family(text, "Serif", 14.0, false, false);
                    let bullet_atom_y =
                        y_top + measure.height - (bullet_dim_h - bullet_starting_altitude);
                    let cx = bullet_dx + bullet_radius;
                    let cy = bullet_atom_y + bullet_radius;
                    let baseline = y_top + measure.ascent;
                    builder.shape_typed(
                        format!("plantuml-bullet:{id}:{index}"),
                        "ellipse",
                        cx - bullet_radius,
                        cy - bullet_radius,
                        bullet_radius * 2.0,
                        bullet_radius * 2.0,
                        PLANTUML_PROFILE_BLACK,
                        "none",
                        0.0,
                    );
                    let _ = builder.text_styled(
                        format!("plantuml-creole:{id}:{index}"),
                        bullet_dim_w,
                        baseline,
                        &[text.to_string()],
                        "start",
                        14.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("Serif"),
                        false,
                    );
                    max_x = max_x.max(bullet_dim_w + measure.width);
                    max_y = max_y
                        .max(baseline + text_limit_footprint)
                        .max(bullet_atom_y + bullet_dim_h - 1.0);
                    y_top += measure.height;
                    index += 1;
                    continue;
                }
                let measure = metrics.measure_with_family(t, "Serif", 14.0, false, false);
                let baseline = y_top + measure.ascent;
                let _ = builder.text_styled(
                    format!("plantuml-creole:{id}:{index}"),
                    0.0,
                    baseline,
                    &[t.to_string()],
                    "start",
                    14.0,
                    PLANTUML_PROFILE_BLACK,
                    Some("Serif"),
                    false,
                );
                max_x = max_x.max(measure.width);
                max_y = max_y.max(baseline + text_limit_footprint);
                y_top += measure.height;
                index += 1;
            }
            let layout_w = max_x + 1.0;
            let layout_h = max_y + 1.0;
            Some((
                ((layout_w + 1.0) as i32 as f64).max(10.0),
                ((layout_h + 1.0) as i32 as f64).max(10.0),
            ))
        }
        _ => None,
    }
}

pub(crate) fn materialize_unsupported_release_profile(
    ops: &[&Operation],
    profile: DialectProfile,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    let kind = ops.iter().find_map(|op| {
        if op.name != "plantuml.extension" {
            return None;
        }
        let map = op_dict(op, "extension")?;
        dict_str(map, "kind")
    })?;
    if kind != "project" {
        return None;
    }
    let lines = [
        (
            "Diagram not supported by this release of PlantUML",
            true,
            "plantuml-unsupported-title",
        ),
        (
            "PlantUML version 1.2026.2 / bb8550d [2026-02-27 17:45:29 UTC]",
            false,
            "plantuml-unsupported-version",
        ),
        ("License GPL", false, "plantuml-unsupported-license"),
    ];
    let dm = metrics.inner();
    let base = dm.measure_with_family("", "SansSerif", 12.0, false, false);
    let x = 5.0;
    let mut max_right = 0.0f64;
    for (index, (text, bold, id)) in lines.iter().enumerate() {
        let measure = dm.measure_with_family(text, "SansSerif", 12.0, *bold, false);
        max_right = max_right.max(x + measure.width);
        let baseline = x + base.ascent + (base.ascent + (base.height - base.ascent)) * index as f64;
        let _ = builder.text_styled(
            (*id).to_string(),
            x,
            baseline,
            &[(*text).to_string()],
            "start",
            12.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            *bold,
        );
    }
    let last_baseline = x + base.ascent + (base.ascent + (base.height - base.ascent)) * 2.0;
    let width = (max_right + 1.0).ceil().max(10.0);
    let height = (last_baseline + (base.height - base.ascent))
        .ceil()
        .max(10.0);
    Some((width, height))
}

pub(crate) fn materialize_title_profile(
    ops: &[&Operation],
    profile: DialectProfile,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    if ops.iter().any(|op| {
        matches!(
            op.name.as_str(),
            "diagram.node"
                | "diagram.cluster"
                | "diagram.edge"
                | "diagram.text"
                | "diagram.table"
                | "diagram.chart"
        )
    }) {
        return None;
    }
    if let Some(extension) = ops.iter().find(|op| op.name == "plantuml.extension") {
        let map = op_dict(extension, "extension")?;
        if dict_str(map, "diagram_kind") == Some("dot") {
            return Some((100.0, 100.0));
        }
    }
    let metadata = ops
        .iter()
        .find(|op| op.name == "plantuml.metadata")
        .and_then(|op| op_dict(op, "metadata"))?;
    let title = dict_str(metadata, "title")?;
    let lines: Vec<String> = title.split('\n').map(str::to_string).collect();
    let metrics = profile.metrics();
    let mut max_w = 0.0f64;
    let mut line_h = 0.0f64;
    for line in &lines {
        let m = metrics.measure_with_family(line, "SansSerif", 14.0, true, false);
        max_w = max_w.max(m.width);
        line_h = m.height;
    }
    let text_h = line_h * lines.len().max(1) as f64;
    let bordered_w = max_w + 2.0 * 5.0 + 1.0;
    let bordered_h = text_h + 2.0 * 5.0 + 1.0;
    let title_w = bordered_w + 2.0 * 5.0;
    let title_h = bordered_h + 2.0 * 5.0;
    let canvas_w = ((title_w + 1.0 + 5.0) as i32 as f64 + 1.0).max(10.0);
    let canvas_h = ((title_h + 1.0 + 5.0) as i32 as f64 + 1.0).max(10.0);
    let ascent = metrics
        .measure_with_family("", "SansSerif", 14.0, true, false)
        .ascent;
    let _ = builder.text_styled(
        "plantuml-title".to_string(),
        10.0,
        5.0 + 5.0 + ascent,
        &lines,
        "start",
        14.0,
        PLANTUML_PROFILE_BLACK,
        Some("sans-serif"),
        true,
    );
    Some((canvas_w, canvas_h))
}

fn op_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn op_dict<'a>(op: &'a Operation, key: &str) -> Option<&'a BTreeMap<String, Attr>> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

fn dict_str<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn state_description_lines(description: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for part in description.split('\n') {
        let bytes = part.as_bytes();
        let mut start = 0usize;
        let mut index = 0usize;
        while index < bytes.len() {
            if bytes[index] == b'\\' && index + 1 < bytes.len() && bytes[index + 1] == b'n' {
                lines.push(part[start..index].to_string());
                start = index + 2;
                index += 2;
            } else {
                index += 1;
            }
        }
        lines.push(part[start..].to_string());
    }
    lines
}

fn state_tab_width(metrics: &MemoizedMetrics<DialectTextMetrics>) -> f64 {
    text_width(metrics, "        ", "SansSerif", 12.0, false, false)
}

fn state_visual_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    font_size: f64,
    tab_width: f64,
) -> f64 {
    let mut x = 0.0f64;
    let mut rest = text;
    while let Some(pos) = rest.find("\\t") {
        if pos > 0 {
            x += text_width(metrics, &rest[..pos], "SansSerif", font_size, false, false);
        }
        let remainder = x % tab_width;
        x += tab_width - remainder;
        rest = &rest[pos + 2..];
    }
    if !rest.is_empty() {
        x += text_width(metrics, rest, "SansSerif", font_size, false, false);
    }
    x
}

fn materialize_state_node(
    op: &Operation,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let name = op_str(op, "label")?;
    let body = op_dict(op, "body");
    let description = body.and_then(|b| dict_str(b, "description")).unwrap_or("");
    let lines = if description.is_empty() {
        Vec::new()
    } else {
        state_description_lines(description)
    };
    let tab_width = state_tab_width(metrics);
    let name_width = text_width(metrics, name, "SansSerif", 14.0, false, false);
    let name_w = name_width + 20.0;
    let desc_w = lines
        .iter()
        .map(|line| state_visual_width(metrics, line, 12.0, tab_width) + 20.0)
        .fold(0.0f64, f64::max);
    let width = name_w.max(desc_w).max(50.0);
    let name_h = metrics
        .inner()
        .measure_with_family("", "SansSerif", 14.0, false, false)
        .height;
    let desc_h = metrics
        .inner()
        .measure_with_family("", "SansSerif", 12.0, false, false)
        .height;
    let height = (name_h + lines.len() as f64 * desc_h + 20.0).max(50.0);
    let x = 7.0;
    let y = 7.0;
    rounded_rect(
        builder,
        "state-node".to_string(),
        x,
        y,
        width,
        height,
        12.5,
        12.5,
        PLANTUML_PROFILE_PANEL,
        PLANTUML_PROFILE_INK,
        0.5,
    );
    let sep_y = y + 26.2969;
    line_geometry(
        builder,
        "state-sep".to_string(),
        x,
        sep_y,
        x + width,
        sep_y,
        PLANTUML_PROFILE_INK,
        0.5,
    );
    let name_x = x + (width - name_width) / 2.0;
    let _ = builder.text_styled(
        "state-name".to_string(),
        name_x,
        y + 17.9951,
        &[name.to_string()],
        "start",
        14.0,
        PLANTUML_PROFILE_BLACK,
        Some("sans-serif"),
        false,
    );
    for (index, line) in lines.iter().enumerate() {
        let tabs = line.len() - line.trim_start_matches("\\t").len();
        let text = line.trim_start_matches("\\t");
        let display = if text.is_empty() {
            "\u{00a0}".to_string()
        } else {
            text.to_string()
        };
        let _ = builder.text_styled(
            format!("state-desc:{index}"),
            x + 5.0 + (tabs / 2) as f64 * tab_width,
            sep_y + 16.1386 + index as f64 * desc_h,
            &[display],
            "start",
            12.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }
    let canvas_w = (x + width + 7.0).floor().max(10.0);
    let canvas_h = (y + height + 6.0).floor().max(10.0);
    Some((canvas_w, canvas_h))
}

fn materialize_component_node(
    op: &Operation,
    kind: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let label = op_str(op, "label").unwrap_or("");
    let lines: Vec<&str> = label.split('\n').collect();
    let (ml, mr, mt, mb) = if kind == "component" {
        (15.0, 25.0, 20.0, 10.0)
    } else {
        (10.0, 10.0, 10.0, 10.0)
    };
    let text_widths: Vec<f64> = lines
        .iter()
        .map(|line| text_width(metrics, line, "SansSerif", 14.0, false, false))
        .collect();
    let max_text = text_widths.iter().copied().fold(0.0f64, f64::max);
    let width = max_text + ml + mr;
    let line_height = metrics
        .inner()
        .measure_with_family("", "SansSerif", 14.0, false, false)
        .height;
    let height = lines.len().max(1) as f64 * line_height + mt + mb;
    let x = 7.0;
    let y = 7.0;
    rounded_rect(
        builder,
        "comp-node".to_string(),
        x,
        y,
        width,
        height,
        2.5,
        2.5,
        PLANTUML_PROFILE_PANEL,
        PLANTUML_PROFILE_INK,
        0.5,
    );
    if kind == "component" {
        builder.shape_typed_styled(
            "comp-icon".to_string(),
            "rect",
            x + width - 20.0,
            y + 5.0,
            15.0,
            10.0,
            PLANTUML_PROFILE_PANEL,
            PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
        builder.shape_typed_styled(
            "comp-icon-1".to_string(),
            "rect",
            x + width - 22.0,
            y + 7.0,
            4.0,
            2.0,
            PLANTUML_PROFILE_PANEL,
            PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
        builder.shape_typed_styled(
            "comp-icon-2".to_string(),
            "rect",
            x + width - 22.0,
            y + 11.0,
            4.0,
            2.0,
            PLANTUML_PROFILE_PANEL,
            PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
    }
    let ascent = font_ascent(metrics, "SansSerif", 14.0, false, false);
    for (index, line) in lines.iter().enumerate() {
        let _ = builder.text_styled(
            format!("comp-text:{index}"),
            x + ml,
            y + mt + ascent + index as f64 * line_height,
            &[(*line).to_string()],
            "start",
            14.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }
    let canvas_w = (width + 20.0).ceil().max(10.0);
    let canvas_h = (height + 20.0).ceil().max(10.0);
    Some((canvas_w, canvas_h))
}

enum ActivityBody {
    Text(Vec<String>),
    Table {
        leading_blank: usize,
        rows: Vec<Vec<String>>,
        col_widths: Vec<f64>,
        row_heights: Vec<f64>,
        table_width: f64,
        table_height: f64,
    },
}

fn split_activity_cell_lines(cell: &str) -> Vec<String> {
    let normalized = cell
        .replace("%newline()", "\n")
        .replace("%chr(10)", "\n")
        .replace("%n()", "\n");
    normalized
        .split('\n')
        .flat_map(|part| part.split("\\n"))
        .map(str::to_string)
        .collect()
}

fn parse_activity_table(lines: &[String]) -> Option<(usize, Vec<Vec<String>>)> {
    let leading_blank = lines.iter().take_while(|l| l.trim().is_empty()).count();
    let table_lines = &lines[leading_blank..];
    if table_lines.is_empty() {
        return None;
    }
    if leading_blank == 0 && lines.iter().any(|l| l.trim().is_empty()) {
        return None;
    }
    let mut rows = Vec::new();
    for line in table_lines {
        let trimmed = line.trim();
        if trimmed.len() < 2 || !trimmed.starts_with('|') || !trimmed.ends_with('|') {
            return None;
        }
        let inner = &trimmed[1..trimmed.len() - 1];
        let cells: Vec<String> = inner.split('|').map(str::to_string).collect();
        rows.push(cells);
    }
    Some((leading_blank, rows))
}

fn materialize_activity_actions(
    nodes: &[&Operation],
    edge_count: usize,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if nodes.is_empty() {
        return None;
    }
    let line_height = metrics
        .inner()
        .measure_with_family("", "SansSerif", 12.0, false, false)
        .height;
    let ascent = font_ascent(metrics, "SansSerif", 12.0, false, false);
    let mut bodies: Vec<ActivityBody> = Vec::new();
    for op in nodes {
        let activity = op_dict(op, "activity")?;
        if dict_str(activity, "kind") != Some("action") {
            return None;
        }
        let label = op_str(op, "label").unwrap_or("");
        let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
        if let Some((leading_blank, rows)) = parse_activity_table(&lines) {
            let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
            if cols == 0 {
                return None;
            }
            let mut col_widths = vec![0.0f64; cols];
            let mut row_heights = Vec::with_capacity(rows.len());
            for row in &rows {
                let mut row_lines = 1usize;
                for (ci, cell) in row.iter().enumerate() {
                    let cell_lines = split_activity_cell_lines(cell);
                    for line in &cell_lines {
                        let raw_width = text_width(metrics, line, "SansSerif", 12.0, false, false);
                        if raw_width > col_widths[ci] {
                            col_widths[ci] = raw_width;
                        }
                    }
                    if cell_lines.len() > row_lines {
                        row_lines = cell_lines.len();
                    }
                }
                row_heights.push(row_lines as f64 * line_height);
            }
            let table_width: f64 = col_widths.iter().sum();
            let table_height: f64 = row_heights.iter().sum();
            bodies.push(ActivityBody::Table {
                leading_blank,
                rows,
                col_widths,
                row_heights,
                table_width,
                table_height,
            });
        } else {
            bodies.push(ActivityBody::Text(lines));
        }
    }
    if edge_count != nodes.len().saturating_sub(1) {
        return None;
    }
    let mut widths: Vec<f64> = Vec::new();
    let mut heights: Vec<f64> = Vec::new();
    for body in &bodies {
        match body {
            ActivityBody::Text(lines) => {
                let width = lines
                    .iter()
                    .map(|line| text_width(metrics, line, "SansSerif", 12.0, false, false))
                    .fold(0.0f64, f64::max)
                    + 20.0;
                widths.push(width);
                heights.push(lines.len().max(1) as f64 * line_height + 20.0);
            }
            ActivityBody::Table {
                leading_blank,
                table_width,
                table_height,
                ..
            } => {
                widths.push(*table_width + 20.0);
                heights.push(*leading_blank as f64 * line_height + *table_height + 24.0);
            }
        }
    }
    let max_width = widths.iter().copied().fold(0.0f64, f64::max);
    let center_x = 11.0 + max_width / 2.0;
    let mut placements: Vec<(f64, f64)> = Vec::new();
    let mut y = 11.0f64;
    for (index, (width, height)) in widths.iter().zip(heights.iter()).enumerate() {
        let x = center_x - width / 2.0;
        placements.push((x, y));
        rounded_rect(
            builder,
            format!("activity-node:{index}"),
            x,
            y,
            *width,
            *height,
            12.5,
            12.5,
            PLANTUML_PROFILE_PANEL,
            PLANTUML_PROFILE_INK,
            0.5,
        );
        match &bodies[index] {
            ActivityBody::Text(lines) => {
                for (line_index, line) in lines.iter().enumerate() {
                    let content = line.trim();
                    if content.is_empty() {
                        continue;
                    }
                    let leading_len = line.len() - line.trim_start().len();
                    let leading = &line[..leading_len];
                    let x_offset = if leading.is_empty() {
                        0.0
                    } else {
                        text_width(metrics, leading, "SansSerif", 12.0, false, false)
                    };
                    let _ = builder.text_styled(
                        format!("activity-text:{index}:{line_index}"),
                        x + 10.0 + x_offset,
                        y + 10.0 + ascent + line_index as f64 * line_height,
                        &[content.to_string()],
                        "start",
                        12.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("sans-serif"),
                        false,
                    );
                }
            }
            ActivityBody::Table {
                leading_blank,
                rows,
                col_widths,
                row_heights,
                table_width,
                table_height,
            } => {
                let left = x + 10.0;
                let top = y + 12.0 + *leading_blank as f64 * line_height;
                for blank in 0..*leading_blank {
                    let _ = builder.text_styled(
                        format!("activity-table-blank:{index}:{blank}"),
                        left,
                        y + 10.0 + ascent + blank as f64 * line_height,
                        &["\u{00a0}".to_string()],
                        "start",
                        12.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("sans-serif"),
                        false,
                    );
                }
                let mut row_top = top;
                for (ri, row) in rows.iter().enumerate() {
                    let mut col_left = left;
                    for (ci, cell) in row.iter().enumerate() {
                        let content_lines = split_activity_cell_lines(cell);
                        for (li, line) in content_lines.iter().enumerate() {
                            let consumed = line.len() - line.trim_start().len();
                            let leading = &line[..consumed];
                            let x_offset =
                                text_width(metrics, leading, "SansSerif", 12.0, false, false);
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                let _ = builder.text_styled(
                                    format!("activity-table-text:{index}:{ri}:{ci}:{li}"),
                                    col_left + x_offset,
                                    row_top + ascent + li as f64 * line_height,
                                    &[trimmed.to_string()],
                                    "start",
                                    12.0,
                                    PLANTUML_PROFILE_BLACK,
                                    Some("sans-serif"),
                                    false,
                                );
                            }
                        }
                        col_left += col_widths[ci];
                    }
                    row_top += row_heights[ri];
                }
                let mut line_top = top;
                line_geometry(
                    builder,
                    format!("activity-table-line:{index}:h0"),
                    left,
                    line_top,
                    left + table_width,
                    line_top,
                    PLANTUML_PROFILE_BLACK,
                    0.5,
                );
                for rh in row_heights {
                    line_top += rh;
                    line_geometry(
                        builder,
                        format!("activity-table-line:{index}:h{}", line_top),
                        left,
                        line_top,
                        left + table_width,
                        line_top,
                        PLANTUML_PROFILE_BLACK,
                        0.5,
                    );
                }
                let mut col_x = left;
                line_geometry(
                    builder,
                    format!("activity-table-line:{index}:v0"),
                    col_x,
                    top,
                    col_x,
                    top + table_height,
                    PLANTUML_PROFILE_BLACK,
                    0.5,
                );
                for cw in col_widths {
                    col_x += cw;
                    line_geometry(
                        builder,
                        format!("activity-table-line:{index}:v{}", col_x),
                        col_x,
                        top,
                        col_x,
                        top + table_height,
                        PLANTUML_PROFILE_BLACK,
                        0.5,
                    );
                }
            }
        }
        y += height + if index + 1 < nodes.len() { 20.0 } else { 0.0 };
    }
    for index in 0..nodes.len().saturating_sub(1) {
        let (_, node_y) = placements[index];
        let next_y = placements[index + 1].1;
        let bottom = node_y + heights[index];
        line_geometry(
            builder,
            format!("activity-arrow-line:{index}"),
            center_x,
            bottom,
            center_x,
            next_y,
            PLANTUML_PROFILE_INK,
            1.0,
        );
        let points = [
            (center_x - 4.0, next_y - 10.0),
            (center_x, next_y),
            (center_x + 4.0, next_y - 10.0),
            (center_x, next_y - 6.0),
        ];
        let mut geometry = BTreeMap::new();
        geometry.insert("shape".to_string(), Attr::str("polygon"));
        geometry.insert("points".to_string(), points_attr(&points));
        builder.shape_geometry_styled(
            format!("activity-arrow:{index}"),
            geometry,
            PLANTUML_PROFILE_INK,
            PLANTUML_PROFILE_INK,
            1.0,
            &[],
        );
    }
    let canvas_w = (max_width + 21.0).ceil().max(10.0);
    let canvas_h = (y + 10.0).ceil().max(10.0);
    Some((canvas_w, canvas_h))
}

fn materialize_rounded_node(
    builder: &mut DrawBuilder,
    id: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    rx: f64,
) {
    rounded_rect(
        builder,
        id.to_string(),
        x,
        y,
        width,
        height,
        rx,
        rx,
        PLANTUML_PROFILE_PANEL,
        PLANTUML_PROFILE_INK,
        0.5,
    );
}

pub(crate) fn materialize_graph_profile(
    nodes: &[&Operation],
    edge_count: usize,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if nodes.is_empty() {
        return None;
    }
    let all_actions = nodes
        .iter()
        .all(|op| op_dict(op, "activity").and_then(|a| dict_str(a, "kind")) == Some("action"));
    if all_actions {
        return materialize_activity_actions(nodes, edge_count, metrics, builder);
    }
    if nodes.len() != 1 || edge_count != 0 {
        return None;
    }
    let op = nodes[0];
    let element_kind = op_str(op, "element_kind").unwrap_or("");
    if element_kind == "state" {
        return materialize_state_node(op, metrics, builder);
    }
    let body = op_dict(op, "body");
    let uml_kind = body.and_then(|b| dict_str(b, "uml_kind")).unwrap_or("");
    let shape = op_str(op, "shape").unwrap_or("");
    if element_kind == "component" || uml_kind == "component" || shape == "component" {
        return materialize_component_node(op, "component", metrics, builder);
    }
    if element_kind == "rectangle" || uml_kind == "rectangle" {
        return materialize_component_node(op, "rectangle", metrics, builder);
    }
    let _ = materialize_rounded_node;
    None
}

#[derive(Clone, Debug)]
enum ActivityBlockKind {
    Node {
        index: usize,
    },
    Sequence {
        children: Vec<ActivityBlock>,
    },
    Fork {
        branches: Vec<ActivityBlock>,
        branch_offsets: Vec<f64>,
        bar_width: f64,
    },
    Partition {
        content: Box<ActivityBlock>,
        title: String,
        title_width: f64,
    },
}

#[derive(Clone, Debug)]
struct ActivityBlock {
    width: f64,
    height: f64,
    entry_offset: f64,
    exit_offset: f64,
    anchor_shift: f64,
    kind: ActivityBlockKind,
}

struct ActivityNode {
    kind: String,
    label: String,
    parent: Option<String>,
    children: Vec<usize>,
}

fn activity_block_node(
    index: usize,
    nodes: &[ActivityNode],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
) -> ActivityBlock {
    let node = &nodes[index];
    let (width, height) = match node.kind.as_str() {
        "start" => (20.0, 20.0),
        "stop" => (22.0, 22.0),
        "action" => {
            let line_height = metrics
                .inner()
                .measure_with_family("", "SansSerif", 12.0, false, false)
                .height;
            let lines: Vec<&str> = node.label.split('\n').collect();
            let width = lines
                .iter()
                .map(|line| text_width(metrics, line.trim(), "SansSerif", 12.0, false, false))
                .fold(0.0f64, f64::max)
                + 20.0;
            (width, lines.len().max(1) as f64 * line_height + 20.0)
        }
        _ => (0.0, 0.0),
    };
    ActivityBlock {
        width,
        height,
        entry_offset: 0.0,
        exit_offset: height,
        anchor_shift: 0.0,
        kind: ActivityBlockKind::Node { index },
    }
}

fn activity_sequence(mut children: Vec<ActivityBlock>) -> ActivityBlock {
    if children.len() == 1 {
        return children.pop().unwrap();
    }
    let (width, anchor_shift) = children
        .iter()
        .fold((0.0f64, 0.0f64), |(best_w, shift), child| {
            if child.width > best_w {
                (child.width, child.anchor_shift)
            } else {
                (best_w, shift)
            }
        });
    let height = children.iter().map(|c| c.height).sum::<f64>()
        + 20.0 * children.len().saturating_sub(1) as f64;
    ActivityBlock {
        width,
        height,
        entry_offset: 0.0,
        exit_offset: height,
        anchor_shift,
        kind: ActivityBlockKind::Sequence { children },
    }
}

fn activity_fork(branches: Vec<ActivityBlock>, left_margin: f64) -> ActivityBlock {
    let gap = if branches.len() == 2 { 28.0 } else { 10.0 };
    let mut offsets = Vec::with_capacity(branches.len());
    let mut x = left_margin;
    for branch in &branches {
        offsets.push(x);
        x += branch.width + gap;
    }
    let bar_width = if branches.is_empty() {
        0.0
    } else {
        x - gap + 12.0
    };
    let max_branch_height = branches.iter().map(|b| b.height).fold(0.0f64, f64::max);
    let height = 6.0 + 20.0 + max_branch_height + 20.0 + 6.0;
    ActivityBlock {
        width: bar_width,
        height,
        entry_offset: 0.0,
        exit_offset: height,
        anchor_shift: 0.0,
        kind: ActivityBlockKind::Fork {
            branches,
            branch_offsets: offsets,
            bar_width,
        },
    }
}

fn activity_first_join(start: usize, nodes: &[ActivityNode]) -> Option<usize> {
    let mut current = start;
    let mut guard = 0usize;
    loop {
        guard += 1;
        if guard > 10000 {
            return None;
        }
        if nodes[current].kind == "join" {
            return Some(current);
        }
        if nodes[current].kind == "fork" || nodes[current].children.len() != 1 {
            return None;
        }
        current = nodes[current].children[0];
    }
}

fn activity_exit_after(start: usize, parent: &str, nodes: &[ActivityNode]) -> Option<usize> {
    let mut current = start;
    let mut guard = 0usize;
    loop {
        guard += 1;
        if guard > 20000 {
            return None;
        }
        if nodes[current].parent.as_deref() != Some(parent) {
            return Some(current);
        }
        if nodes[current].kind == "fork" {
            let mut join = None;
            for &child in &nodes[current].children {
                let candidate = activity_first_join(child, nodes)?;
                if let Some(existing) = join {
                    if existing != candidate {
                        return None;
                    }
                } else {
                    join = Some(candidate);
                }
            }
            current = join?;
        } else if nodes[current].children.len() == 1 {
            current = nodes[current].children[0];
        } else {
            return None;
        }
    }
}

fn activity_layout_sequence(
    start: usize,
    stop: Option<usize>,
    nodes: &[ActivityNode],
    clusters: &BTreeMap<String, (String, String)>,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    ignore_parent: Option<&str>,
) -> Option<ActivityBlock> {
    let mut blocks = Vec::new();
    let mut current = Some(start);
    let mut guard = 0usize;
    while let Some(index) = current {
        guard += 1;
        if guard > 20000 || Some(index) == stop {
            break;
        }
        if let Some(parent) = nodes[index].parent.as_deref()
            && ignore_parent != Some(parent)
        {
            let exit = activity_exit_after(index, parent, nodes)?;
            let content = activity_layout_sequence(
                index,
                Some(exit),
                nodes,
                clusters,
                metrics,
                Some(parent),
            )?;
            let (_, title) = clusters.get(parent)?;
            let title_width = text_width(metrics, title, "SansSerif", 14.0, false, false);
            let (content, anchor_shift) =
                if let ActivityBlockKind::Fork { branches, .. } = &content.kind {
                    let left_margin = 4.0 + title_width;
                    (
                        activity_fork(branches.clone(), left_margin),
                        left_margin / 2.0 - 6.0,
                    )
                } else {
                    (content, 0.0)
                };
            let box_height = 36.296875 + content.height + 12.0;
            let width = content.width + 20.0;
            blocks.push(ActivityBlock {
                width,
                height: box_height - 10.0,
                entry_offset: 26.296875,
                exit_offset: box_height - 22.0,
                anchor_shift,
                kind: ActivityBlockKind::Partition {
                    content: Box::new(content),
                    title: title.clone(),
                    title_width,
                },
            });
            current = Some(exit);
            continue;
        }
        let node = &nodes[index];
        match node.kind.as_str() {
            "start" | "action" | "stop" => {
                blocks.push(activity_block_node(index, nodes, metrics));
                current = node.children.first().copied();
            }
            "fork" => {
                if node.children.is_empty() {
                    return None;
                }
                let mut join: Option<usize> = None;
                for &child in &node.children {
                    let candidate = activity_first_join(child, nodes)?;
                    if let Some(existing) = join {
                        if existing != candidate {
                            return None;
                        }
                    } else {
                        join = Some(candidate);
                    }
                }
                let join_index = join?;
                let mut branches = Vec::new();
                for &child in &node.children {
                    branches.push(activity_layout_sequence(
                        child,
                        Some(join_index),
                        nodes,
                        clusters,
                        metrics,
                        ignore_parent,
                    )?);
                }
                blocks.push(activity_fork(branches, 12.0));
                current = nodes[join_index].children.first().copied();
            }
            _ => return None,
        }
    }
    if blocks.is_empty() {
        None
    } else {
        Some(activity_sequence(blocks))
    }
}

fn activity_arrow(builder: &mut DrawBuilder, id: &str, x: f64, y1: f64, y2: f64) {
    line_geometry(
        builder,
        format!("{id}:line"),
        x,
        y1,
        x,
        y2,
        PLANTUML_PROFILE_INK,
        1.0,
    );
    let points = [
        (x - 4.0, y2 - 10.0),
        (x, y2),
        (x + 4.0, y2 - 10.0),
        (x, y2 - 6.0),
    ];
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("polygon"));
    geometry.insert("points".to_string(), points_attr(&points));
    builder.shape_geometry_styled(
        format!("{id}:head"),
        geometry,
        PLANTUML_PROFILE_INK,
        PLANTUML_PROFILE_INK,
        1.0,
        &[],
    );
}

fn activity_render_block(
    block: &ActivityBlock,
    cx: f64,
    top: f64,
    nodes: &[ActivityNode],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
    ids: &mut usize,
    arrows: &mut Vec<(String, f64, f64, f64)>,
) {
    match &block.kind {
        ActivityBlockKind::Node { index } => {
            let node = &nodes[*index];
            let id = *ids;
            *ids += 1;
            match node.kind.as_str() {
                "start" => {
                    builder.shape_typed(
                        format!("activity-node:{id}"),
                        "ellipse",
                        cx - 10.0,
                        top,
                        20.0,
                        20.0,
                        PLANTUML_PROFILE_DARK,
                        PLANTUML_PROFILE_DARK,
                        1.0,
                    );
                }
                "stop" => {
                    builder.shape_typed(
                        format!("activity-node:{id}"),
                        "ellipse",
                        cx - 11.0,
                        top,
                        22.0,
                        22.0,
                        "none",
                        PLANTUML_PROFILE_DARK,
                        1.0,
                    );
                    builder.shape_typed(
                        format!("activity-node:{id}:inner"),
                        "ellipse",
                        cx - 6.0,
                        top + 5.0,
                        12.0,
                        12.0,
                        PLANTUML_PROFILE_DARK,
                        PLANTUML_PROFILE_DARK,
                        1.0,
                    );
                }
                "action" => {
                    let line_height = metrics
                        .inner()
                        .measure_with_family("", "SansSerif", 12.0, false, false)
                        .height;
                    let ascent = font_ascent(metrics, "SansSerif", 12.0, false, false);
                    let x = cx - block.width / 2.0;
                    rounded_rect(
                        builder,
                        format!("activity-node:{id}"),
                        x,
                        top,
                        block.width,
                        block.height,
                        12.5,
                        12.5,
                        PLANTUML_PROFILE_PANEL,
                        PLANTUML_PROFILE_INK,
                        0.5,
                    );
                    for (line_index, line) in node.label.split('\n').enumerate() {
                        let content = line.trim();
                        if content.is_empty() {
                            continue;
                        }
                        let leading_len = line.len() - line.trim_start().len();
                        let leading = &line[..leading_len];
                        let x_offset = if leading.is_empty() {
                            0.0
                        } else {
                            text_width(metrics, leading, "SansSerif", 12.0, false, false)
                        };
                        let _ = builder.text_styled(
                            format!("activity-text:{id}:{line_index}"),
                            x + 10.0 + x_offset,
                            top + 10.0 + ascent + line_index as f64 * line_height,
                            &[content.to_string()],
                            "start",
                            12.0,
                            PLANTUML_PROFILE_BLACK,
                            Some("sans-serif"),
                            false,
                        );
                    }
                }
                _ => {}
            }
        }
        ActivityBlockKind::Sequence { children } => {
            let mut y = top;
            for (i, child) in children.iter().enumerate() {
                activity_render_block(child, cx, y, nodes, metrics, builder, ids, arrows);
                if i + 1 < children.len() {
                    let next = &children[i + 1];
                    let id = *ids;
                    *ids += 1;
                    arrows.push((
                        format!("activity-arrow:{id}"),
                        cx,
                        y + child.exit_offset,
                        y + child.height + 20.0 + next.entry_offset,
                    ));
                    y += child.height + 20.0;
                    let _ = next;
                }
            }
        }
        ActivityBlockKind::Fork {
            branches,
            branch_offsets,
            bar_width,
        } => {
            let left = cx - bar_width / 2.0;
            let id = *ids;
            *ids += 1;
            rounded_rect(
                builder,
                format!("activity-fork:{id}"),
                left,
                top,
                *bar_width,
                6.0,
                2.5,
                2.5,
                PLANTUML_PROFILE_GRAY,
                PLANTUML_PROFILE_GRAY,
                1.0,
            );
            let branch_top = top + 26.0;
            let max_branch_height = branches.iter().map(|b| b.height).fold(0.0f64, f64::max);
            let join_top = branch_top + max_branch_height + 20.0;
            for (i, branch) in branches.iter().enumerate() {
                let branch_center = left + branch_offsets[i] + branch.width / 2.0;
                let arrow_id = *ids;
                *ids += 1;
                arrows.push((
                    format!("activity-fork-arrow:{arrow_id}"),
                    branch_center,
                    top + 6.0,
                    branch_top + branch.entry_offset,
                ));
                activity_render_block(
                    branch,
                    branch_center,
                    branch_top,
                    nodes,
                    metrics,
                    builder,
                    ids,
                    arrows,
                );
                let out_id = *ids;
                *ids += 1;
                arrows.push((
                    format!("activity-join-arrow:{out_id}"),
                    branch_center,
                    branch_top + branch.exit_offset,
                    join_top,
                ));
            }
            let join_id = *ids;
            *ids += 1;
            rounded_rect(
                builder,
                format!("activity-join:{join_id}"),
                left,
                join_top,
                *bar_width,
                6.0,
                2.5,
                2.5,
                PLANTUML_PROFILE_GRAY,
                PLANTUML_PROFILE_GRAY,
                1.0,
            );
        }
        ActivityBlockKind::Partition {
            content,
            title,
            title_width,
        } => {
            let id = *ids;
            *ids += 1;
            let box_top = top - 10.0;
            let inner_cx = cx - block.anchor_shift;
            let left = inner_cx - block.width / 2.0;
            let box_height = block.height + 10.0;
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("rect"));
            geometry.insert("x".to_string(), Attr::float(left));
            geometry.insert("y".to_string(), Attr::float(box_top));
            geometry.insert("width".to_string(), Attr::float(block.width));
            geometry.insert("height".to_string(), Attr::float(box_height));
            builder.shape_geometry_styled(
                format!("activity-partition:{id}"),
                geometry,
                "none",
                PLANTUML_PROFILE_BLACK,
                1.5,
                &[],
            );
            let tab_x = left + title_width + 10.0;
            let mut d = String::new();
            d.push_str(&format!("M {tab_x} {box_top} "));
            d.push_str(&format!("L {tab_x} {} ", box_top + 9.296875));
            d.push_str(&format!("L {} {} ", tab_x - 10.0, box_top + 19.296875));
            d.push_str(&format!("L {left} {}", box_top + 19.296875));
            path_geometry(
                builder,
                format!("activity-partition-fold:{id}"),
                d,
                PLANTUML_PROFILE_BLACK,
                1.5,
            );
            let _ = builder.text_styled(
                format!("activity-partition-title:{id}"),
                left + 3.0,
                box_top + 13.9951171875,
                std::slice::from_ref(title),
                "start",
                14.0,
                PLANTUML_PROFILE_BLACK,
                Some("sans-serif"),
                false,
            );
            activity_render_block(
                content,
                inner_cx,
                box_top + 36.296875,
                nodes,
                metrics,
                builder,
                ids,
                arrows,
            );
        }
    }
}

pub(crate) fn materialize_activity_profile(
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let mut clusters: BTreeMap<String, (String, String)> = BTreeMap::new();
    for op in ops {
        if op.name != "diagram.cluster" {
            continue;
        }
        let Some(id) = op_str(op, "id") else {
            continue;
        };
        let kind = op_dict(op, "plantuml")
            .and_then(|map| dict_str(map, "kind"))
            .unwrap_or("");
        if kind != "partition" {
            return None;
        }
        clusters.insert(
            id.to_string(),
            (
                kind.to_string(),
                op_str(op, "label").unwrap_or("").to_string(),
            ),
        );
    }
    let mut nodes: Vec<ActivityNode> = Vec::new();
    let mut node_ids: BTreeMap<String, usize> = BTreeMap::new();
    let mut value_to_index: BTreeMap<drawing_ir::ValueId, usize> = BTreeMap::new();
    for op in ops {
        if op.name != "diagram.node" {
            continue;
        }
        let Some(activity) = op_dict(op, "activity") else {
            return None;
        };
        let Some(kind) = dict_str(activity, "kind") else {
            return None;
        };
        if !matches!(kind, "start" | "stop" | "action" | "fork" | "join") {
            return None;
        }
        let id = op_str(op, "id")?;
        let index = nodes.len();
        nodes.push(ActivityNode {
            kind: kind.to_string(),
            label: op_str(op, "label").unwrap_or("").to_string(),
            parent: op_str(op, "parent_id").map(str::to_string),
            children: Vec::new(),
        });
        node_ids.insert(id.to_string(), index);
        if let Some((value, _)) = op.results.first() {
            value_to_index.insert(*value, index);
        }
    }
    if nodes.is_empty() {
        return None;
    }
    let mut starts = Vec::new();
    for op in ops {
        if op.name != "diagram.edge" {
            continue;
        }
        let activity = op_dict(op, "activity")?;
        if dict_str(activity, "kind") != Some("flow") {
            return None;
        }
        let from = value_to_index.get(op.operands.first()?)?;
        let to = value_to_index.get(op.operands.get(1)?)?;
        if !nodes[*from].children.contains(to) {
            nodes[*from].children.push(*to);
        }
        if nodes[*from].kind == "start" {
            starts.push(*from);
        }
    }
    let start = nodes
        .iter()
        .position(|n| n.kind == "start")
        .or_else(|| starts.first().copied())?;
    let block = activity_layout_sequence(start, None, &nodes, &clusters, metrics, None)?;
    let left = 11.0;
    let top = 10.0;
    let cx = left + block.width / 2.0 + block.anchor_shift;
    let mut ids = 0usize;
    let mut arrows = Vec::new();
    activity_render_block(
        &block,
        cx,
        top,
        &nodes,
        metrics,
        builder,
        &mut ids,
        &mut arrows,
    );
    for (id, x, y1, y2) in arrows {
        activity_arrow(builder, &id, x, y1, y2);
    }
    Some((
        (block.width + 21.0).ceil().max(10.0),
        (block.height + 20.0).ceil().max(10.0),
    ))
}

struct SequenceParticipant {
    lines: Vec<String>,
    kind: String,
    link: bool,
    width: f64,
    height: f64,
    fill: String,
    fill_opacity: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SequenceGate {
    LeftBorder,
    RightBorder,
    ShortLeft,
    ShortRight,
    ShortRightRtl,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SequenceArrowHead {
    Filled,
    Open,
    HalfTop,
    HalfBottom,
    FilledHalfTop,
    FilledHalfBottom,
}

impl SequenceArrowHead {
    fn has_open_head(self) -> bool {
        matches!(self, Self::Open | Self::HalfTop | Self::HalfBottom)
    }

    fn is_half_filled(self) -> bool {
        matches!(self, Self::FilledHalfTop | Self::FilledHalfBottom)
    }
}

fn sequence_arrow_decorations(arrow: &str) -> (bool, bool, bool, bool, bool, SequenceArrowHead) {
    let mut cleaned = String::with_capacity(arrow.len());
    let chars: Vec<char> = arrow.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(close) = chars[i + 1..].iter().position(|&c| c == ']') {
                i += close + 2;
                continue;
            }
        }
        cleaned.push(chars[i]);
        i += 1;
    }
    let token = cleaned.trim();
    let has_left_circle = token.starts_with('o');
    let has_right_circle = token.ends_with('o');
    let has_left_cross = token.starts_with(['x', 'X']);
    let has_right_cross = token.ends_with(['x', 'X']);
    let stripped = token
        .trim_start_matches(['o', 'x', 'X'])
        .trim_end_matches(['o', 'x', 'X']);
    let direction_left =
        stripped.starts_with('<') || stripped.starts_with('/') || stripped.starts_with('\\');
    let left_arrow = direction_left;
    let right_arrow =
        stripped.ends_with('>') || stripped.ends_with('/') || stripped.ends_with('\\');
    let bidirectional = left_arrow && right_arrow;
    let arrow_head = if stripped.starts_with("<<") || stripped.ends_with(">>") {
        SequenceArrowHead::Open
    } else if stripped.starts_with("//") || stripped.ends_with("//") {
        SequenceArrowHead::HalfTop
    } else if stripped.starts_with("\\\\") || stripped.ends_with("\\\\") {
        SequenceArrowHead::HalfBottom
    } else if stripped.ends_with('\\') || stripped.starts_with('/') {
        SequenceArrowHead::FilledHalfTop
    } else if stripped.ends_with('/') || stripped.starts_with('\\') {
        SequenceArrowHead::FilledHalfBottom
    } else {
        SequenceArrowHead::Filled
    };
    let (circle_from, circle_to) = if direction_left {
        (has_right_circle, has_left_circle)
    } else {
        (has_left_circle, has_right_circle)
    };
    let (cross_from, cross_to) = if direction_left {
        (has_right_cross, has_left_cross)
    } else {
        (has_left_cross, has_right_cross)
    };
    (
        circle_from,
        circle_to,
        cross_from,
        cross_to,
        bidirectional,
        arrow_head,
    )
}

struct SequenceMessage {
    from: usize,
    to: usize,
    lines: Vec<String>,
    dashed: bool,
    leftward: bool,
    circle_from: bool,
    circle_to: bool,
    cross_from: bool,
    cross_to: bool,
    bidirectional: bool,
    arrow_head: SequenceArrowHead,
    color: Option<String>,
    number: Option<i64>,
    line: i64,
    parallel: bool,
    hidden: bool,
    gate: Option<SequenceGate>,
}

struct SequenceNote {
    target: usize,
    position: String,
    lines: Vec<String>,
    line: i64,
    on_message: bool,
    self_message: bool,
    self_leftward: bool,
    self_preferred: f64,
    parallel: bool,
    color: Option<String>,
}

struct SequenceActivationEvent {
    line: i64,
    participant: usize,
    action: String,
    color: Option<String>,
}

struct SequenceActivationBar {
    participant: usize,
    y_start: f64,
    y_end: f64,
    level: usize,
    color: Option<String>,
}

struct SequenceRef {
    targets: Vec<usize>,
    text: String,
    line: i64,
}

struct SequenceDivider {
    text: Option<String>,
    line: i64,
    top: f64,
    height: f64,
}

struct SequenceFragment {
    id: String,
    parent: Option<String>,
    kind: String,
    guard: String,
    color: Option<String>,
    parallel: bool,
    separators: Vec<(i64, String)>,
    separator_ys: Vec<f64>,
    start_line: i64,
    end_line: i64,
    min_participant: Option<usize>,
    max_participant: Option<usize>,
    msg_min_x: Option<f64>,
    msg_max_x: Option<f64>,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

fn sequence_participant_fill(color: Option<&str>) -> (String, Option<f64>) {
    let Some(color) = color else {
        return (PLANTUML_PROFILE_LIFELINE.to_string(), None);
    };
    if color.eq_ignore_ascii_case("#transparent") || color.eq_ignore_ascii_case("transparent") {
        return ("none".to_string(), None);
    }
    if let Some(hex) = color.strip_prefix('#')
        && hex.len() == 8
        && hex.chars().all(|c| c.is_ascii_hexdigit())
    {
        let rgb = &color[..7];
        let alpha = u8::from_str_radix(&hex[6..8], 16).unwrap_or(255);
        if alpha == 0 {
            return ("none".to_string(), None);
        }
        if alpha == 255 {
            return (rgb.to_string(), None);
        }
        return (rgb.to_string(), Some(alpha as f64 / 255.0));
    }
    (color.to_string(), None)
}

fn sequence_apply_fill(builder: &mut DrawBuilder, fill: &str, opacity: Option<f64>) {
    let Some(op) = builder.children.last_mut() else {
        return;
    };
    let Some(Attr::Dict(map)) = op.attrs.get_mut("fill") else {
        return;
    };
    map.insert("color".to_string(), Attr::str(fill));
    if let Some(opacity) = opacity {
        map.insert("opacity".to_string(), Attr::float(opacity));
    }
}

fn sequence_has_markup(text: &str) -> bool {
    [
        "<$", "[[", "{{", "<b>", "<i>", "<u>", "<color", "<back", "<size",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

fn unescape_sequence_backslash(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                '\\' => {
                    out.push('\\');
                    i += 2;
                }
                't' => {
                    out.push('\t');
                    i += 2;
                }
                _ => {
                    out.push(chars[i]);
                    out.push(chars[i + 1]);
                    i += 2;
                }
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn sequence_line_has_creole(text: &str) -> bool {
    creole::line_has_markup_or_styled(text)
}

fn sequence_line_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    family: &str,
    size: f64,
) -> f64 {
    if !sequence_line_has_creole(text) {
        return text_width(metrics, text, family, size, false, false);
    }
    let spans = creole::parse_inline(text);
    creole::measure_line_width(metrics, &spans, family, size, false, false)
}

fn sequence_font_descent(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    family: &str,
    size: f64,
) -> f64 {
    creole::font_descent(metrics, family, size, false, false)
}

#[allow(clippy::too_many_arguments)]
fn emit_sequence_rich_text(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    text: &str,
    svg_family: &str,
    size: f64,
    color: &str,
    bold: bool,
    italic: bool,
    decoration: Option<&str>,
    back_color: Option<&str>,
) {
    let before = builder.children.len();
    let _ = builder.text_styled_full(
        id,
        x,
        y,
        &[text.to_string()],
        "start",
        size,
        color,
        Some(svg_family),
        bold,
        italic,
        false,
        None,
        None,
    );
    let Some(op) = builder.children.get_mut(before) else {
        return;
    };
    if let Some(decoration) = decoration
        && let Some(Attr::Dict(layout)) = op.attrs.get_mut("text_layout")
    {
        layout.insert("decoration".to_string(), Attr::str(decoration));
    }
    if let Some(back_color) = back_color {
        op.attrs.insert(
            "effect".to_string(),
            Attr::Dict(BTreeMap::from([(
                "shadow".to_string(),
                Attr::str(format!("flood:{back_color}")),
            )])),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_rich_line(
    builder: &mut DrawBuilder,
    id_prefix: String,
    text: &str,
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
) {
    let spans = creole::parse_inline(text);
    draw_sequence_rich_spans(
        builder,
        id_prefix,
        &spans,
        x,
        baseline,
        svg_font,
        family,
        metrics,
        size,
        false,
        false,
        PLANTUML_PROFILE_BLACK,
    );
}

#[derive(Clone)]
struct NoteTableCell {
    lines: Vec<Vec<CreoleSpan>>,
    is_header: bool,
    leading_spaces: usize,
    trailing_spaces: usize,
}

struct NoteTableRow {
    cells: Vec<NoteTableCell>,
}

struct NoteTableLayout {
    col_widths: Vec<f64>,
    row_heights: Vec<f64>,
    width: f64,
    total_height: f64,
}

enum NoteBlock {
    Text(Vec<String>),
    Bullets(Vec<String>),
    Table(Vec<String>),
}

fn creole_note_raw_lines(text: &str) -> Vec<&str> {
    text.split('\u{E100}')
        .flat_map(|s| s.split('\n'))
        .flat_map(|s| s.split("\\n"))
        .collect()
}

fn is_note_block_separator(line: &str) -> bool {
    (line.starts_with("--") && line.ends_with("--"))
        || (line.starts_with("==") && line.ends_with("=="))
        || (line.starts_with("..") && line.ends_with("..") && line != "...")
        || (line.starts_with("__") && line.ends_with("__"))
}

fn parse_note_segment(lines: &[String]) -> Vec<NoteBlock> {
    let mut blocks = Vec::new();
    let mut text_lines: Vec<String> = Vec::new();
    let mut bullet_items: Vec<String> = Vec::new();
    let mut table_rows: Vec<String> = Vec::new();
    let flush_text = |blocks: &mut Vec<NoteBlock>, text_lines: &mut Vec<String>| {
        if !text_lines.is_empty() {
            blocks.push(NoteBlock::Text(std::mem::take(text_lines)));
        }
    };
    let flush_bullets = |blocks: &mut Vec<NoteBlock>, bullet_items: &mut Vec<String>| {
        if !bullet_items.is_empty() {
            blocks.push(NoteBlock::Bullets(std::mem::take(bullet_items)));
        }
    };
    let flush_table = |blocks: &mut Vec<NoteBlock>, table_rows: &mut Vec<String>| {
        if !table_rows.is_empty() {
            blocks.push(NoteBlock::Table(std::mem::take(table_rows)));
        }
    };
    for line in lines {
        let trimmed = line.trim();
        if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() > 2 {
            flush_text(&mut blocks, &mut text_lines);
            flush_bullets(&mut blocks, &mut bullet_items);
            table_rows.push(line.clone());
            continue;
        }
        flush_table(&mut blocks, &mut table_rows);
        if let Some(stripped) = trimmed.strip_prefix("* ") {
            flush_text(&mut blocks, &mut text_lines);
            bullet_items.push(stripped.to_string());
            continue;
        }
        flush_bullets(&mut blocks, &mut bullet_items);
        text_lines.push(line.trim_end().to_string());
    }
    flush_text(&mut blocks, &mut text_lines);
    flush_bullets(&mut blocks, &mut bullet_items);
    flush_table(&mut blocks, &mut table_rows);
    blocks
}

fn creole_note_text_height(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    font_size: f64,
) -> f64 {
    let lh = sequence_text_height(metrics, "SansSerif", font_size);
    let raw_lines = creole_note_raw_lines(text);
    let mut segments: Vec<Vec<String>> = Vec::new();
    let mut n_separators = 0usize;
    let mut current: Vec<String> = Vec::new();
    for line in &raw_lines {
        if is_note_block_separator(line.trim()) {
            segments.push(std::mem::take(&mut current));
            n_separators += 1;
        } else {
            current.push((*line).to_string());
        }
    }
    segments.push(current);
    let mut total = 0.0f64;
    for segment in &segments {
        for block in parse_note_segment(segment) {
            match block {
                NoteBlock::Text(lines) => total += lines.len() as f64 * lh,
                NoteBlock::Bullets(items) => total += items.len() as f64 * lh,
                NoteBlock::Table(rows) => total += rows.len() as f64 * lh + 4.0,
            }
        }
    }
    total + n_separators as f64 * 8.0
}

fn creole_note_width_estimate(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    teoz: bool,
) -> f64 {
    let mut max_line_w = 0.0f64;
    for line in creole_note_raw_lines(text) {
        let trimmed = line.trim();
        if trimmed == "----"
            || trimmed == "===="
            || trimmed.starts_with("----")
            || trimmed.starts_with("====")
        {
            continue;
        }
        if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() > 2 {
            let cells: Vec<&str> = trimmed[1..trimmed.len() - 1].split('|').collect();
            let mut row_w = 0.0f64;
            for cell in &cells {
                let cell_trimmed = cell.trim();
                let bold = cell_trimmed.starts_with('=');
                let cell_text = cell_trimmed.trim_start_matches('=').trim();
                let cw = text_width(metrics, cell_text, "SansSerif", 13.0, bold, false);
                if teoz {
                    row_w += cw + 10.0;
                } else {
                    let space_w = text_width(metrics, " ", "SansSerif", 13.0, bold, false);
                    row_w += cw + 2.0 * space_w;
                }
            }
            if teoz {
                row_w += (cells.len() as f64 + 1.0) * 1.0;
            }
            max_line_w = max_line_w.max(row_w);
        } else if trimmed.starts_with("* ") || trimmed.starts_with("# ") {
            let text_part = &trimmed[2..];
            let w = text_width(metrics, text_part, "SansSerif", 13.0, false, false);
            max_line_w = max_line_w.max(w + 12.0);
        } else if line.contains("<&") || line.contains("<img") || line.contains("<$") {
            let spans = creole::parse_inline(line.trim_end_matches('\r'));
            let w = creole::measure_line_width(metrics, &spans, "SansSerif", 13.0, false, false);
            max_line_w = max_line_w.max(w);
        } else {
            let plain = creole::plain_text(trimmed);
            let w = text_width(metrics, &plain, "SansSerif", 13.0, false, false);
            max_line_w = max_line_w.max(w);
        }
    }
    (max_line_w + 21.0).max(30.0)
}

fn parse_note_table_rows(lines: &[String]) -> Vec<NoteTableRow> {
    let mut rows = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        let inner = trimmed
            .strip_prefix('|')
            .unwrap_or(trimmed)
            .strip_suffix('|')
            .unwrap_or(trimmed);
        let mut cells = Vec::new();
        for part in inner.split('|') {
            let leading = part.len() - part.trim_start().len();
            let trailing = part.len() - part.trim_end().len();
            let mut cell_text = part.trim();
            let is_header = cell_text.starts_with('=');
            let mut effective_leading = leading;
            if is_header {
                let stripped = cell_text.trim_start_matches('=');
                effective_leading += stripped.len() - stripped.trim_start().len();
                cell_text = stripped.trim();
            }
            let spans = creole::parse_inline(cell_text);
            cells.push(NoteTableCell {
                lines: vec![spans],
                is_header,
                leading_spaces: effective_leading,
                trailing_spaces: trailing,
            });
        }
        rows.push(NoteTableRow { cells });
    }
    rows
}

fn layout_note_table(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    rows: &[NoteTableRow],
    font_size: f64,
) -> NoteTableLayout {
    let col_count = rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
    let mut col_widths = vec![0.0f64; col_count];
    let mut row_heights = vec![0.0f64; rows.len()];
    for (row_idx, row) in rows.iter().enumerate() {
        let mut row_height = 0.0f64;
        for (col_idx, cell) in row.cells.iter().enumerate() {
            let bold = cell.is_header;
            let cell_line_h = sequence_text_height(metrics, "SansSerif", font_size);
            let lines = cell.lines.len().max(1) as f64;
            row_height = row_height.max(cell_line_h * lines);
            let nbsp_w = text_width(metrics, "\u{00a0}", "SansSerif", font_size, bold, false);
            let pad_left = cell.leading_spaces.max(1) as f64 * nbsp_w;
            let pad_right = cell.trailing_spaces.max(1) as f64 * nbsp_w;
            let mut cell_w = 0.0f64;
            for line in &cell.lines {
                let candidate = if creole::spans_plain_text(line).is_empty() {
                    nbsp_w
                } else {
                    creole::measure_line_width(metrics, line, "SansSerif", font_size, bold, false)
                        + pad_left
                        + pad_right
                };
                cell_w = cell_w.max(candidate);
            }
            col_widths[col_idx] = col_widths[col_idx].max(cell_w);
        }
        row_heights[row_idx] = row_height;
    }
    let width = col_widths.iter().sum();
    let total_height = row_heights.iter().sum::<f64>() + 4.0;
    NoteTableLayout {
        col_widths,
        row_heights,
        width,
        total_height,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_rich_runs_at(
    builder: &mut DrawBuilder,
    id_prefix: String,
    spans: &[CreoleSpan],
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
    base_bold: bool,
    base_italic: bool,
    fill_color: &str,
) -> f64 {
    let runs = creole::flatten_runs(spans);
    let mut cursor = x;
    for (run_index, run) in runs.iter().enumerate() {
        let style = &run.style;
        let run_family = style.font_family.as_deref().unwrap_or(family);
        let run_svg_family = match style.font_family.as_deref() {
            Some(value) => value,
            None => svg_font,
        };
        let run_bold = style.bold || base_bold;
        let run_italic = style.italic || base_italic;
        let run_size = creole::resolve_size(style.size, size);
        let run_color = style
            .color
            .as_deref()
            .map(|color| resolve_plantuml_color_token(color, fill_color))
            .unwrap_or_else(|| fill_color.to_string());
        let back_color = style.back.as_deref().map(|color| {
            resolve_plantuml_color_token(color, crate::dialect::style::PLANTUML_PROFILE_HIGHLIGHT)
        });
        if !run.text.is_empty() && run.text.trim().is_empty() {
            let n_spaces = run.text.chars().count();
            let space_w = text_width(metrics, " ", run_family, run_size, run_bold, run_italic);
            let nbsp = "\u{00a0}".repeat(n_spaces);
            emit_sequence_rich_text(
                builder,
                format!("{id_prefix}-run:{run_index}"),
                cursor,
                baseline,
                &nbsp,
                run_svg_family,
                run_size,
                fill_color,
                run_bold,
                run_italic,
                None,
                None,
            );
            cursor += space_w * n_spaces as f64;
            continue;
        }
        let trimmed_start = run.text.trim_start();
        let n_leading = run.text.chars().count() - trimmed_start.chars().count();
        if n_leading > 0 {
            let space_w = text_width(metrics, " ", run_family, run_size, run_bold, run_italic);
            if run_index == 0 && run_family != "monospace" {
                let nbsp = "\u{00a0}".repeat(n_leading);
                emit_sequence_rich_text(
                    builder,
                    format!("{id_prefix}-space"),
                    cursor,
                    baseline,
                    &nbsp,
                    run_svg_family,
                    run_size,
                    fill_color,
                    run_bold,
                    run_italic,
                    None,
                    None,
                );
            }
            cursor += space_w * n_leading as f64;
        }
        let trimmed_both = trimmed_start.trim_end();
        let n_trailing = trimmed_start.chars().count() - trimmed_both.chars().count();
        if trimmed_both.is_empty() {
            continue;
        }
        let run_y = match style.size {
            Some(CreoleSize::Sub) => baseline + size * 0.2852,
            Some(CreoleSize::Sup) => baseline - size * 0.4071,
            Some(CreoleSize::Absolute(absolute)) if absolute > size => {
                let base_desc = sequence_font_descent(metrics, family, size);
                let large_desc = sequence_font_descent(metrics, family, absolute);
                baseline - (large_desc - base_desc)
            }
            _ => baseline,
        };
        let text_w = text_width(
            metrics,
            trimmed_both,
            run_family,
            run_size,
            run_bold,
            run_italic,
        );
        let decoration = if style.strike {
            Some("wavy underline")
        } else if style.underline && style.underline_color.is_none() {
            Some("underline")
        } else {
            None
        };
        emit_sequence_rich_text(
            builder,
            format!("{id_prefix}-run:{run_index}"),
            cursor,
            run_y,
            trimmed_both,
            run_svg_family,
            run_size,
            &run_color,
            run_bold,
            run_italic,
            decoration,
            back_color.as_deref(),
        );
        if let Some(underline_color) = style.underline_color.as_deref() {
            let underline_color = resolve_plantuml_color_token(underline_color, &run_color);
            let line_y = run_y + 1.0;
            sequence_line_shape(
                builder,
                format!("{id_prefix}-underline:{run_index}"),
                cursor,
                line_y,
                cursor + text_w,
                line_y,
                &underline_color,
                0.5,
                false,
            );
        }
        cursor += text_w;
        if n_trailing > 0 {
            let space_w = text_width(metrics, " ", run_family, run_size, run_bold, run_italic);
            cursor += space_w * n_trailing as f64;
        }
    }
    cursor
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_rich_spans(
    builder: &mut DrawBuilder,
    id_prefix: String,
    spans: &[CreoleSpan],
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
    base_bold: bool,
    base_italic: bool,
    fill_color: &str,
) {
    let gap = text_width(metrics, " ", family, size, base_bold, base_italic);
    let ascent = font_ascent(metrics, family, size, base_bold, base_italic);
    let descent = sequence_font_descent(metrics, family, size);
    let mut cursor = x;
    let mut pending_gap = false;
    let mut text_buf: Vec<CreoleSpan> = Vec::new();
    let mut flush_index = 0usize;
    for span in spans {
        let is_inline = matches!(
            span,
            CreoleSpan::Icon { .. } | CreoleSpan::Image { .. } | CreoleSpan::Sprite { .. }
        );
        if is_inline {
            if let Some(CreoleSpan::Text { text, .. }) = text_buf.last_mut() {
                *text = text.trim_end().to_string();
            }
            let text_w = creole::measure_line_width(
                metrics,
                &text_buf,
                family,
                size,
                base_bold,
                base_italic,
            );
            if text_w > 0.0 {
                cursor = draw_sequence_rich_runs_at(
                    builder,
                    format!("{id_prefix}:f{flush_index}"),
                    &text_buf,
                    cursor,
                    baseline,
                    svg_font,
                    family,
                    metrics,
                    size,
                    base_bold,
                    base_italic,
                    fill_color,
                );
                pending_gap = true;
                flush_index += 1;
            }
            text_buf.clear();
        }
        match span {
            CreoleSpan::Icon {
                name, scale, color, ..
            } => {
                if let Some(icon) = crate::dialect::plantuml::openiconic::find_icon(name) {
                    let factor = *scale * size / 12.0;
                    if pending_gap {
                        cursor += gap;
                    }
                    let icon_x = cursor + 1.0;
                    let icon_h = icon.height as f64 * factor;
                    let text_h = (ascent + descent).max(10.0);
                    let icon_block_h = icon_h + 3.0 * factor;
                    let line_h = text_h.max(icon_block_h);
                    let icon_y = baseline - ascent + (line_h - icon_block_h);
                    let icon_fill = color.as_deref().unwrap_or(fill_color);
                    let path_svg = crate::dialect::plantuml::openiconic::render_icon_svg(
                        icon, icon_x, icon_y, factor, icon_fill,
                    );
                    if let Some(d_start) = path_svg.find("d=\"") {
                        let rest = &path_svg[d_start + 3..];
                        if let Some(d_end) = rest.find('"') {
                            let d = &rest[..d_end];
                            let mut geometry = BTreeMap::new();
                            geometry.insert("shape".to_string(), Attr::str("path"));
                            geometry.insert("d".to_string(), Attr::str(d));
                            builder.shape_geometry_styled(
                                format!("{id_prefix}:icon:{flush_index}"),
                                geometry,
                                icon_fill,
                                "none",
                                0.0,
                                &[],
                            );
                        }
                    }
                    let (w, _h) =
                        crate::dialect::plantuml::openiconic::icon_dimensions(icon, factor);
                    cursor += w;
                    pending_gap = true;
                    flush_index += 1;
                }
            }
            CreoleSpan::Text { text, style } => {
                if pending_gap && text_buf.is_empty() {
                    let trimmed = text.trim_start();
                    if trimmed.is_empty() {
                        continue;
                    }
                    cursor += gap;
                    pending_gap = false;
                    text_buf.push(CreoleSpan::Text {
                        text: trimmed.to_string(),
                        style: style.clone(),
                    });
                } else {
                    text_buf.push(CreoleSpan::Text {
                        text: text.clone(),
                        style: style.clone(),
                    });
                }
            }
            CreoleSpan::Image { .. } | CreoleSpan::Sprite { .. } => {}
        }
    }
    if !text_buf.is_empty() {
        draw_sequence_rich_runs_at(
            builder,
            format!("{id_prefix}:f{flush_index}"),
            &text_buf,
            cursor,
            baseline,
            svg_font,
            family,
            metrics,
            size,
            base_bold,
            base_italic,
            fill_color,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_note_rich_text(
    builder: &mut DrawBuilder,
    id_prefix: String,
    text: &str,
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
    base_bold: bool,
    base_italic: bool,
    fill_color: &str,
) {
    let spans = creole::parse_inline(text);
    draw_sequence_rich_spans(
        builder,
        id_prefix,
        &spans,
        x,
        baseline,
        svg_font,
        family,
        metrics,
        size,
        base_bold,
        base_italic,
        fill_color,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_sequence_note_content(
    builder: &mut DrawBuilder,
    index: usize,
    text: &str,
    note_x: f64,
    note_y: f64,
    note_width: f64,
    border_color: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    svg_font: &str,
) {
    let margin_x = 6.0;
    let margin_y = 5.0;
    let text_x = note_x + margin_x;
    let font_size = 13.0;
    let lh = sequence_text_height(metrics, "SansSerif", font_size);
    let ascent = font_ascent(metrics, "SansSerif", font_size, false, false);
    let descent = sequence_font_descent(metrics, "SansSerif", font_size);
    let raw_lines = creole_note_raw_lines(text);
    let mut segments: Vec<Vec<String>> = Vec::new();
    let mut separator_positions: Vec<usize> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in raw_lines {
        let trimmed = line.trim();
        if is_note_block_separator(trimmed) {
            segments.push(std::mem::take(&mut current));
            separator_positions.push(segments.len());
        } else {
            current.push(line.to_string());
        }
    }
    segments.push(current);
    let mut cursor_y = note_y + margin_y;
    for (seg_idx, segment) in segments.iter().enumerate() {
        if separator_positions.contains(&seg_idx) {
            sequence_line_shape(
                builder,
                format!("sequence-note-hr:{index}:{seg_idx}"),
                note_x + 1.0,
                cursor_y,
                note_x + note_width - 1.0,
                cursor_y,
                border_color,
                1.0,
                false,
            );
            cursor_y += 4.0;
        }
        let blocks = parse_note_segment(segment);
        for block in blocks {
            match block {
                NoteBlock::Text(lines) => {
                    for (sub_idx, line_text) in lines.iter().enumerate() {
                        let baseline = cursor_y + lh - descent;
                        draw_sequence_note_rich_text(
                            builder,
                            format!("sequence-note-label:{index}:t:{seg_idx}:{sub_idx}"),
                            line_text,
                            text_x,
                            baseline,
                            svg_font,
                            "SansSerif",
                            metrics,
                            font_size,
                            false,
                            false,
                            PLANTUML_PROFILE_BLACK,
                        );
                        cursor_y += lh;
                    }
                }
                NoteBlock::Bullets(items) => {
                    for (sub_idx, item_text) in items.iter().enumerate() {
                        let baseline = cursor_y + ascent;
                        sequence_ellipse_shape(
                            builder,
                            format!("sequence-note-bullet:{index}:{seg_idx}:{sub_idx}"),
                            text_x + 5.5,
                            cursor_y + lh - 7.5,
                            2.5,
                            2.5,
                            PLANTUML_PROFILE_BLACK,
                            "none",
                            0.0,
                        );
                        draw_sequence_note_rich_text(
                            builder,
                            format!("sequence-note-label:{index}:b:{seg_idx}:{sub_idx}"),
                            item_text,
                            text_x + 12.0,
                            baseline,
                            svg_font,
                            "SansSerif",
                            metrics,
                            font_size,
                            false,
                            false,
                            PLANTUML_PROFILE_BLACK,
                        );
                        cursor_y += lh;
                    }
                }
                NoteBlock::Table(rows) => {
                    cursor_y += 2.0;
                    let parsed_rows = parse_note_table_rows(&rows);
                    let layout = layout_note_table(metrics, &parsed_rows, font_size);
                    let grid_top = cursor_y;
                    let grid_x = text_x;
                    let mut row_top = grid_top;
                    for (row_idx, row) in parsed_rows.iter().enumerate() {
                        let row_height = layout.row_heights[row_idx];
                        let mut col_x = grid_x;
                        for (col_idx, col_width) in layout.col_widths.iter().enumerate() {
                            if let Some(cell) = row.cells.get(col_idx) {
                                let cell_bold = cell.is_header;
                                let cell_line_h =
                                    sequence_text_height(metrics, "SansSerif", font_size);
                                let cell_ascent =
                                    font_ascent(metrics, "SansSerif", font_size, cell_bold, false);
                                let nbsp_w = text_width(
                                    metrics,
                                    "\u{00a0}",
                                    "SansSerif",
                                    font_size,
                                    cell_bold,
                                    false,
                                );
                                let lead_count = cell.leading_spaces.max(1);
                                let cell_pad_left = lead_count as f64 * nbsp_w;
                                for (line_idx, line) in cell.lines.iter().enumerate() {
                                    let baseline =
                                        row_top + cell_ascent + line_idx as f64 * cell_line_h;
                                    if creole::spans_plain_text(line).is_empty() {
                                        let _ = builder.text_styled_full(
                                            format!(
                                                "sequence-note-table-cell:{index}:{row_idx}:{col_idx}:{line_idx}"
                                            ),
                                            col_x,
                                            baseline,
                                            &["\u{00a0}".to_string()],
                                            "start",
                                            font_size,
                                            PLANTUML_PROFILE_BLACK,
                                            Some(svg_font),
                                            cell_bold,
                                            false,
                                            false,
                                            None,
                                            None,
                                        );
                                    } else {
                                        draw_sequence_rich_spans(
                                            builder,
                                            format!(
                                                "sequence-note-table-cell:{index}:{row_idx}:{col_idx}:{line_idx}"
                                            ),
                                            line,
                                            col_x + cell_pad_left,
                                            baseline,
                                            svg_font,
                                            "SansSerif",
                                            metrics,
                                            font_size,
                                            cell_bold,
                                            false,
                                            PLANTUML_PROFILE_BLACK,
                                        );
                                    }
                                }
                            }
                            col_x += col_width;
                        }
                        row_top += row_height;
                    }
                    let grid_bottom = grid_top + layout.row_heights.iter().sum::<f64>();
                    let mut y = grid_top;
                    sequence_line_shape(
                        builder,
                        format!("sequence-note-table-h:{index}:0"),
                        grid_x,
                        y,
                        grid_x + layout.width,
                        y,
                        PLANTUML_PROFILE_BLACK,
                        0.5,
                        false,
                    );
                    for (row_idx, row_height) in layout.row_heights.iter().enumerate() {
                        y += row_height;
                        sequence_line_shape(
                            builder,
                            format!("sequence-note-table-h:{index}:{}", row_idx + 1),
                            grid_x,
                            y,
                            grid_x + layout.width,
                            y,
                            PLANTUML_PROFILE_BLACK,
                            0.5,
                            false,
                        );
                    }
                    let mut vx = grid_x;
                    sequence_line_shape(
                        builder,
                        format!("sequence-note-table-v:{index}:0"),
                        vx,
                        grid_top,
                        vx,
                        grid_bottom,
                        PLANTUML_PROFILE_BLACK,
                        0.5,
                        false,
                    );
                    for (col_idx, col_width) in layout.col_widths.iter().enumerate() {
                        vx += col_width;
                        sequence_line_shape(
                            builder,
                            format!("sequence-note-table-v:{index}:{}", col_idx + 1),
                            vx,
                            grid_top,
                            vx,
                            grid_bottom,
                            PLANTUML_PROFILE_BLACK,
                            0.5,
                            false,
                        );
                    }
                    cursor_y += layout.total_height;
                }
            }
        }
        if separator_positions.contains(&seg_idx) {
            cursor_y += 4.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sequence_line_shape(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    width: f64,
    dashed: bool,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("line"));
    geometry.insert("points".to_string(), points_attr(&[(x1, y1), (x2, y2)]));
    let extras: &[(&str, &str)] = if dashed { &[("dash", "2,2")] } else { &[] };
    builder.shape_geometry_styled(id, geometry, "none", stroke, width, extras);
}

#[allow(clippy::too_many_arguments)]
fn sequence_ellipse_shape(
    builder: &mut DrawBuilder,
    id: String,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    fill: &str,
    stroke: &str,
    width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("ellipse"));
    geometry.insert("x".to_string(), Attr::float(cx - rx));
    geometry.insert("y".to_string(), Attr::float(cy - ry));
    geometry.insert("width".to_string(), Attr::float(rx * 2.0));
    geometry.insert("height".to_string(), Attr::float(ry * 2.0));
    builder.shape_geometry_styled(id, geometry, fill, stroke, width, &[]);
}

fn sequence_polygon_shape(
    builder: &mut DrawBuilder,
    id: String,
    points: &[(f64, f64)],
    fill: &str,
    stroke: &str,
    width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("polygon"));
    geometry.insert("points".to_string(), points_attr(points));
    builder.shape_geometry_styled(id, geometry, fill, stroke, width, &[]);
}

fn sequence_text_height(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    family: &str,
    size: f64,
) -> f64 {
    metrics
        .inner()
        .measure_with_family("", family, size, false, false)
        .height
}

fn sequence_skinparams(ops: &[&Operation]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for op in ops {
        if op.name != "diagram.document" {
            continue;
        }
        let Some(metadata) = op_dict(op, "metadata") else {
            continue;
        };
        let Some(Attr::Dict(skinparams)) = metadata.get("skinparams") else {
            continue;
        };
        for (key, value) in skinparams {
            if let Attr::Str(value) = value {
                out.insert(key.to_ascii_lowercase(), value.clone());
            }
        }
    }
    out
}

fn skin_param_f64(map: &BTreeMap<String, String>, key: &str, default: f64) -> f64 {
    map.get(key)
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(default)
}

fn skin_param_color(map: &BTreeMap<String, String>, key: &str, default: &str) -> String {
    let Some(value) = map.get(key) else {
        return default.to_string();
    };
    let trimmed = value.trim();
    if trimmed.starts_with('#') {
        return trimmed.to_string();
    }
    crate::dialect::style::plantuml_skin_color(trimmed)
        .unwrap_or(default)
        .to_string()
}

fn resolve_plantuml_color_token(token: &str, fallback: &str) -> String {
    let trimmed = token.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        if matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return trimmed.to_string();
        }
        crate::dialect::style::plantuml_skin_color(hex)
            .unwrap_or(fallback)
            .to_string()
    } else {
        crate::dialect::style::plantuml_skin_color(trimmed)
            .unwrap_or(fallback)
            .to_string()
    }
}

fn sequence_self_preferred_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    lines: &[String],
    family: &str,
    size: f64,
) -> f64 {
    let max_line = lines
        .iter()
        .map(|line| sequence_line_width(metrics, line, family, size))
        .fold(0.0_f64, f64::max);
    (max_line + 14.0).max(50.0)
}

fn wrap_sequence_text(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    max_width: f64,
    family: &str,
    size: f64,
) -> Vec<String> {
    let full_w = sequence_line_width(metrics, text, family, size);
    if full_w <= max_width {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        let width = sequence_line_width(metrics, &candidate, family, size);
        if width > max_width && !current.is_empty() {
            lines.push(current);
            current = word.to_string();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        vec![text.to_string()]
    } else {
        lines
    }
}

fn draw_sequence_word_by_word(
    builder: &mut DrawBuilder,
    id_prefix: String,
    text: &str,
    x: f64,
    baseline: f64,
    svg_font: &str,
    family: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    size: f64,
) {
    let words: Vec<&str> = text.split(' ').collect();
    let mut cursor = x;
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            let space = "\u{00a0}";
            let _ = builder.text_styled(
                format!("{id_prefix}-space:{index}"),
                cursor,
                baseline,
                &[space.to_string()],
                "start",
                size,
                PLANTUML_PROFILE_BLACK,
                Some(svg_font),
                false,
            );
            cursor += text_width(metrics, space, family, size, false, false);
        }
        if word.is_empty() {
            continue;
        }
        let _ = builder.text_styled(
            format!("{id_prefix}-word:{index}"),
            cursor,
            baseline,
            &[(*word).to_string()],
            "start",
            size,
            PLANTUML_PROFILE_BLACK,
            Some(svg_font),
            false,
        );
        cursor += text_width(metrics, word, family, size, false, false);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sequence_participant_at(
    builder: &mut DrawBuilder,
    suffix: &str,
    index: usize,
    center: f64,
    participant: &SequenceParticipant,
    top: f64,
    is_head: bool,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font_family: &str,
    svg_font_family: &str,
    font_size: f64,
    ascent: f64,
    line_h: f64,
) {
    let fill = participant.fill.as_str();
    let stroke = PLANTUML_PROFILE_INK;
    let text_color = if participant.link {
        PLANTUML_PROFILE_BLUE
    } else {
        PLANTUML_PROFILE_BLACK
    };
    let label = participant.lines.first().map(String::as_str).unwrap_or("");
    let tl = text_width(metrics, label, font_family, font_size, false, false);
    let draw_text = |builder: &mut DrawBuilder, x: f64, y: f64| {
        let _ = builder.text_styled_full(
            format!("sequence-{suffix}-label:{index}:0"),
            x,
            y,
            std::slice::from_ref(&label.to_string()),
            "start",
            font_size,
            text_color,
            Some(svg_font_family),
            false,
            false,
            participant.link,
            None,
            None,
        );
    };
    match participant.kind.as_str() {
        "actor" => {
            let thickness = 0.5_f64;
            let head_diam = 16.0_f64;
            let head_r = head_diam / 2.0;
            let body_length = 27.0_f64;
            let arms_y = 8.0_f64;
            let arms_length = 13.0_f64;
            let legs_x = 13.0_f64;
            let legs_y = 15.0_f64;
            let stick_w = arms_length.max(legs_x) * 2.0 + 2.0 * thickness;
            let stick_h = head_diam + body_length + legs_y + 2.0 * thickness + 1.0;
            let start_x = arms_length.max(legs_x) - head_diam / 2.0 + thickness;
            let stick_center_x = start_x + head_r;
            let text_w = tl + 6.0;
            let pref_w = stick_w.max(text_w);
            let text_middle = (pref_w - text_w) / 2.0;
            let component_x = center - pref_w / 2.0;
            let text_x = component_x + text_middle;
            let text_y = if is_head {
                top + stick_h + ascent
            } else {
                top + ascent
            };
            draw_text(builder, text_x, text_y);
            let stick_y = if is_head { top } else { top + line_h };
            let delta = (pref_w - stick_w) / 2.0;
            let head_cx = component_x + delta + start_x + head_r;
            let head_cy = stick_y + thickness + head_r;
            builder.shape_typed_styled(
                format!("sequence-{suffix}-actor-head:{index}"),
                "ellipse",
                head_cx - head_r,
                head_cy - head_r,
                head_diam,
                head_diam,
                fill,
                stroke,
                thickness,
                &[],
            );
            let path_ox = component_x + delta + stick_center_x;
            let path_oy = stick_y + head_diam + thickness;
            let d = format!(
                "M{},{} L{},{} M{},{} L{},{} M{},{} L{},{} M{},{} L{},{}",
                fmt4(path_ox),
                fmt4(path_oy),
                fmt4(path_ox),
                fmt4(path_oy + body_length),
                fmt4(path_ox - arms_length),
                fmt4(path_oy + arms_y),
                fmt4(path_ox + arms_length),
                fmt4(path_oy + arms_y),
                fmt4(path_ox),
                fmt4(path_oy + body_length),
                fmt4(path_ox - legs_x),
                fmt4(path_oy + body_length + legs_y),
                fmt4(path_ox),
                fmt4(path_oy + body_length),
                fmt4(path_ox + legs_x),
                fmt4(path_oy + body_length + legs_y),
            );
            path_geometry(
                builder,
                format!("sequence-{suffix}-actor-body:{index}"),
                d,
                stroke,
                thickness,
            );
        }
        "boundary" | "control" | "entity" => {
            let margin = 4.0_f64;
            let radius = 12.0_f64;
            let (icon_w, icon_h, left) = if participant.kind == "boundary" {
                (49.0_f64, 32.0_f64, 17.0_f64)
            } else {
                (32.0_f64, 32.0_f64, 0.0_f64)
            };
            let text_w = tl + 6.0;
            let pref_w = icon_w.max(text_w);
            let text_middle = (pref_w - text_w) / 2.0;
            let component_x = center - pref_w / 2.0;
            let delta = (pref_w - icon_w) / 2.0;
            let text_x = component_x + text_middle;
            let text_y = if is_head {
                top + icon_h + ascent
            } else {
                top + ascent
            };
            draw_text(builder, text_x, text_y);
            let px = component_x + delta + margin;
            let py = if is_head {
                top + margin
            } else {
                top + line_h + margin
            };
            if participant.kind == "boundary" {
                let d = format!(
                    "M{},{} L{},{} M{},{} L{},{}",
                    fmt4(px),
                    fmt4(py),
                    fmt4(px),
                    fmt4(py + radius * 2.0),
                    fmt4(px),
                    fmt4(py + radius),
                    fmt4(px + left),
                    fmt4(py + radius),
                );
                path_geometry(
                    builder,
                    format!("sequence-{suffix}-boundary-path:{index}"),
                    d,
                    stroke,
                    0.5,
                );
                let ecx = px + left + radius;
                let ecy = py + radius;
                builder.shape_typed_styled(
                    format!("sequence-{suffix}-boundary-icon:{index}"),
                    "ellipse",
                    ecx - radius,
                    ecy - radius,
                    radius * 2.0,
                    radius * 2.0,
                    fill,
                    stroke,
                    0.5,
                    &[],
                );
            } else {
                let ecx = px + radius;
                let ecy = py + radius;
                builder.shape_typed_styled(
                    format!("sequence-{suffix}-icon:{index}"),
                    "ellipse",
                    ecx - radius,
                    ecy - radius,
                    radius * 2.0,
                    radius * 2.0,
                    fill,
                    stroke,
                    0.5,
                    &[],
                );
                if participant.kind == "entity" {
                    let line_y = py + 2.0 * radius + 2.0;
                    line_geometry(
                        builder,
                        format!("sequence-{suffix}-entity-line:{index}"),
                        px,
                        line_y,
                        px + 2.0 * radius,
                        line_y,
                        stroke,
                        0.5,
                    );
                } else {
                    let x_contact = 4.0_f64;
                    let x_wing = 6.0_f64;
                    let y_aperture = 5.0_f64;
                    let ax = px + radius - x_contact;
                    let points = [
                        (ax, py),
                        (ax + x_wing, py - y_aperture),
                        (ax + x_contact, py),
                        (ax + x_wing, py + y_aperture),
                        (ax, py),
                    ];
                    let mut geometry = BTreeMap::new();
                    geometry.insert("shape".to_string(), Attr::str("polygon"));
                    geometry.insert("points".to_string(), points_attr(&points));
                    builder.shape_geometry_styled(
                        format!("sequence-{suffix}-control-arrow:{index}"),
                        geometry,
                        stroke,
                        stroke,
                        1.0,
                        &[],
                    );
                }
            }
        }
        "database" => {
            let icon_w = 36.0_f64;
            let icon_h = 46.0_f64;
            let curve_h = 10.0_f64;
            let text_w = tl + 6.0;
            let pref_w = icon_w.max(text_w);
            let text_middle = (pref_w - text_w) / 2.0;
            let component_x = center - pref_w / 2.0;
            let delta = (pref_w - icon_w) / 2.0;
            let text_x = component_x + text_middle;
            let text_y = if is_head {
                top + icon_h + ascent
            } else {
                top + ascent
            };
            draw_text(builder, text_x, text_y);
            let x = component_x + delta;
            let y = if is_head { top } else { top + line_h };
            let mid = icon_w / 2.0;
            let x0 = fmt4(x);
            let xm = fmt4(x + mid);
            let xw = fmt4(x + icon_w);
            let yt = fmt4(y);
            let yc = fmt4(y + curve_h);
            let yb = fmt4(y + icon_h - curve_h);
            let yh = fmt4(y + icon_h);
            let body = format!(
                "M{x0},{yc} C{x0},{yt} {xm},{yt} {xm},{yt} C{xm},{yt} {xw},{yt} {xw},{yc} L{xw},{yb} C{xw},{yh} {xm},{yh} {xm},{yh} C{xm},{yh} {x0},{yh} {x0},{yb} L{x0},{yc}"
            );
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("path"));
            geometry.insert("d".to_string(), Attr::str(body));
            builder.shape_geometry_styled(
                format!("sequence-{suffix}-database-body:{index}"),
                geometry,
                fill,
                stroke,
                0.5,
                &[],
            );
            let yc2 = fmt4(y + curve_h * 2.0);
            let top_path = format!(
                "M{x0},{yc} C{x0},{yc2} {xm},{yc2} {xm},{yc2} C{xm},{yc2} {xw},{yc2} {xw},{yc}"
            );
            path_geometry(
                builder,
                format!("sequence-{suffix}-database-top:{index}"),
                top_path,
                stroke,
                0.5,
            );
        }
        "collections" => {
            let delta = 4.0_f64;
            let rect_w = tl + 14.0;
            let rect_h = participant.height - delta;
            let pref_w = rect_w + delta;
            let component_x = center - pref_w / 2.0;
            rounded_rect(
                builder,
                format!("sequence-{suffix}-collections-shadow:{index}"),
                component_x + delta,
                top,
                rect_w,
                rect_h,
                0.0,
                0.0,
                fill,
                stroke,
                0.5,
            );
            let main_y = top + delta;
            rounded_rect(
                builder,
                format!("sequence-{suffix}-collections-main:{index}"),
                component_x,
                main_y,
                rect_w,
                rect_h,
                0.0,
                0.0,
                fill,
                stroke,
                0.5,
            );
            draw_text(builder, component_x + 7.0, main_y + 7.0 + ascent);
        }
        "queue" => {
            let dx = 5.0_f64;
            let w = tl + 20.0;
            let h = line_h + 10.0;
            let component_x = center - w / 2.0;
            let y0 = top;
            let mid_y = h / 2.0;
            let x0s = fmt4(component_x + dx);
            let x1s = fmt4(component_x + w - dx);
            let xws = fmt4(component_x + w);
            let x0f = fmt4(component_x);
            let y0s = fmt4(y0);
            let yms = fmt4(y0 + mid_y);
            let yhs = fmt4(y0 + h);
            let body = format!(
                "M{x0s},{y0s} L{x1s},{y0s} C{xws},{y0s} {xws},{yms} {xws},{yms} C{xws},{yms} {xws},{yhs} {x1s},{yhs} L{x0s},{yhs} C{x0f},{yhs} {x0f},{yms} {x0f},{yms} C{x0f},{yms} {x0f},{y0s} {x0s},{y0s}"
            );
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("path"));
            geometry.insert("d".to_string(), Attr::str(body));
            builder.shape_geometry_styled(
                format!("sequence-{suffix}-queue-body:{index}"),
                geometry,
                fill,
                stroke,
                0.5,
                &[],
            );
            let x2s = fmt4(component_x + w - dx * 2.0);
            let closing = format!(
                "M{x1s},{y0s} C{x2s},{y0s} {x2s},{yms} {x2s},{yms} C{x2s},{yhs} {x1s},{yhs} {x1s},{yhs}"
            );
            path_geometry(
                builder,
                format!("sequence-{suffix}-queue-close:{index}"),
                closing,
                stroke,
                0.5,
            );
            draw_text(builder, component_x + dx, y0 + (h - line_h) / 2.0 + ascent);
        }
        _ => {
            let left = center - participant.width / 2.0;
            rounded_rect(
                builder,
                format!("sequence-{suffix}:{index}"),
                left,
                top,
                participant.width,
                participant.height,
                2.5,
                2.5,
                fill,
                stroke,
                0.5,
            );
            sequence_apply_fill(builder, &participant.fill, participant.fill_opacity);
            for (line_index, line) in participant.lines.iter().enumerate() {
                let _ = builder.text_styled_full(
                    format!("sequence-{suffix}-label:{index}:{line_index}"),
                    left + 7.0,
                    top + 7.0 + ascent + line_index as f64 * line_h,
                    std::slice::from_ref(line),
                    "start",
                    font_size,
                    text_color,
                    Some(svg_font_family),
                    false,
                    false,
                    participant.link,
                    None,
                    None,
                );
            }
        }
    }
}

fn teoz_fragment_header_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    fragment: &SequenceFragment,
    font_family: &str,
    font_size: f64,
) -> f64 {
    if fragment.kind == "group" {
        let display = if fragment.guard.is_empty() {
            "group"
        } else {
            fragment.guard.as_str()
        };
        text_width(metrics, display, font_family, font_size, true, false) + 45.0
    } else {
        let kind_w = text_width(metrics, &fragment.kind, font_family, font_size, true, false);
        if fragment.guard.is_empty() {
            kind_w + 45.0
        } else {
            let bracket = format!("[{}]", fragment.guard);
            kind_w + 45.0 + 15.0 + text_width(metrics, &bracket, font_family, 11.0, true, false)
        }
    }
}

fn teoz_fragment_extent(
    index: usize,
    fragments: &[SequenceFragment],
    child_fragments: &[Vec<usize>],
    direct_messages: &[Vec<usize>],
    direct_notes: &[Vec<usize>],
    life_events: &[(i64, usize, usize)],
    messages: &[SequenceMessage],
    notes: &[SequenceNote],
    centers: &[f64],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font_family: &str,
    message_font_size: f64,
) -> (f64, f64) {
    let mut fmin = f64::MAX;
    let mut fmax = f64::MIN;
    let fragment = &fragments[index];
    for &(line, participant, level) in life_events {
        if line <= fragment.start_line || line >= fragment.end_line {
            continue;
        }
        let mut owner = index;
        let mut owner_span = fragment.end_line - fragment.start_line;
        for (fi, candidate) in fragments.iter().enumerate() {
            if candidate.start_line < line && line < candidate.end_line {
                let span = candidate.end_line - candidate.start_line;
                if span < owner_span {
                    owner = fi;
                    owner_span = span;
                }
            }
        }
        if owner != index {
            continue;
        }
        let center = centers[participant];
        let (min_adj, max_adj) = if level > 0 {
            (5.0, level as f64 * 5.0)
        } else {
            (0.0, 0.0)
        };
        fmin = fmin.min(center - min_adj);
        fmax = fmax.max(center + max_adj);
    }
    for &mi in &direct_messages[index] {
        let message = &messages[mi];
        let (tmin, tmax) = if message.from == message.to && message.gate.is_none() {
            let cx = centers[message.from];
            let comp_w = sequence_self_preferred_width(
                metrics,
                &message.lines,
                font_family,
                message_font_size,
            );
            if message.leftward {
                (cx - comp_w, cx)
            } else {
                (cx, cx + comp_w)
            }
        } else {
            let fx = centers[message.from];
            let tx = centers[message.to];
            (fx.min(tx), fx.max(tx))
        };
        fmin = fmin.min(tmin);
        fmax = fmax.max(tmax);
    }
    for &ni in &direct_notes[index] {
        let note = &notes[ni];
        let cx = centers[note.target];
        let max_line_w = note
            .lines
            .iter()
            .map(|line| text_width(metrics, line, "SansSerif", 13.0, false, false))
            .fold(0.0_f64, f64::max);
        let note_width = (max_line_w + 21.0).max(30.0);
        let extent_w = note_width + 10.0;
        let is_right = note.position == "right";
        let preceding_self = messages
            .iter()
            .filter(|m| m.line < note.line && m.from == m.to)
            .max_by_key(|m| m.line)
            .filter(|m| {
                !messages.iter().any(|other| {
                    other.line > m.line && other.line < note.line && other.from != other.to
                })
            });
        let (tmin, tmax) = if note.on_message
            && let Some(self_msg) = preceding_self
        {
            let comp_w = sequence_self_preferred_width(
                metrics,
                &self_msg.lines,
                font_family,
                message_font_size,
            );
            let (sm_min, sm_max) = if self_msg.leftward {
                (cx - comp_w, cx)
            } else {
                (cx, cx + comp_w)
            };
            if is_right {
                (sm_min, sm_max + extent_w)
            } else {
                (sm_min - extent_w, sm_max)
            }
        } else if is_right {
            (cx, cx + extent_w)
        } else {
            (cx - extent_w - 5.0, cx)
        };
        fmin = fmin.min(tmin);
        fmax = fmax.max(tmax);
    }
    for &child in &child_fragments[index] {
        let (child_min, child_max) = teoz_fragment_extent(
            child,
            fragments,
            child_fragments,
            direct_messages,
            direct_notes,
            life_events,
            messages,
            notes,
            centers,
            metrics,
            font_family,
            message_font_size,
        );
        fmin = fmin.min(child_min - 3.0);
        fmax = fmax.max(child_max + 9.0);
        let header_w =
            teoz_fragment_header_width(metrics, &fragments[child], font_family, message_font_size);
        fmax = fmax.max(child_min + header_w + 16.0);
    }
    if fmin == f64::MAX {
        fmin = 0.0;
    }
    if fmax == f64::MIN {
        fmax = 0.0;
    }
    fmin -= 16.0;
    fmax += 16.0;
    for (_, label) in &fragments[index].separators {
        let bracket = format!("[{label}]");
        let pure_w = text_width(metrics, &bracket, "SansSerif", 11.0, true, false);
        fmax = fmax.max(fmin + pure_w + 10.0);
    }
    (fmin, fmax)
}

fn draw_sequence_fragment(
    builder: &mut DrawBuilder,
    index: usize,
    fragment: &SequenceFragment,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    message_text_h: f64,
    teoz: bool,
) {
    let left = fragment.left;
    let top = fragment.top;
    let width = fragment.width;
    let height = fragment.height;
    let tab_text = if fragment.kind == "group" && !fragment.guard.is_empty() {
        fragment.guard.clone()
    } else {
        fragment.kind.clone()
    };
    let tab_text_w = text_width(metrics, &tab_text, "SansSerif", 13.0, true, false);
    let tab_right = left + 15.0 + tab_text_w + 30.0;
    let tab_height = message_text_h + 2.0;
    let notch = 10.0;
    let mut d = String::new();
    d.push_str(&format!("M{},{} ", fmt4(left), fmt4(top)));
    d.push_str(&format!("L{},{} ", fmt4(tab_right), fmt4(top)));
    d.push_str(&format!(
        "L{},{} ",
        fmt4(tab_right),
        fmt4(top + tab_height - notch)
    ));
    d.push_str(&format!(
        "L{},{} ",
        fmt4(tab_right - notch),
        fmt4(top + tab_height)
    ));
    d.push_str(&format!("L{},{} ", fmt4(left), fmt4(top + tab_height)));
    d.push_str(&format!("L{},{}", fmt4(left), fmt4(top)));
    let mut tab = BTreeMap::new();
    tab.insert("shape".to_string(), Attr::str("path"));
    tab.insert("d".to_string(), Attr::str(d));
    builder.shape_geometry_styled(
        format!("sequence-fragment-tab:{index}"),
        tab,
        PLANTUML_PROFILE_GROUP,
        PLANTUML_PROFILE_BLACK,
        1.5,
        &[],
    );
    let mut frame = BTreeMap::new();
    frame.insert("shape".to_string(), Attr::str("rect"));
    frame.insert("x".to_string(), Attr::float(left));
    frame.insert("y".to_string(), Attr::float(top));
    frame.insert("width".to_string(), Attr::float(width));
    frame.insert("height".to_string(), Attr::float(height));
    builder.shape_geometry_styled(
        format!("sequence-fragment:{index}"),
        frame,
        "none",
        PLANTUML_PROFILE_BLACK,
        1.5,
        &[],
    );
    let _ = builder.text_styled(
        format!("sequence-fragment-kind:{index}"),
        left + 15.0,
        top + 13.0669,
        std::slice::from_ref(&tab_text),
        "start",
        13.0,
        PLANTUML_PROFILE_BLACK,
        Some("sans-serif"),
        true,
    );
    if fragment.kind != "group" && !fragment.guard.is_empty() {
        let guard_text = format!("[{}]", fragment.guard);
        let guard_ascent = font_ascent(metrics, "SansSerif", 11.0, true, false);
        let _ = builder.text_styled(
            format!("sequence-fragment-guard:{index}"),
            tab_right + 15.0,
            top + 2.0 + guard_ascent,
            std::slice::from_ref(&guard_text),
            "start",
            11.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            true,
        );
    }
    let sep_ascent = font_ascent(metrics, "SansSerif", 11.0, true, false);
    for (sep_index, sep_y) in fragment.separator_ys.iter().enumerate() {
        let line_y = if teoz { sep_y + 11.0 } else { *sep_y };
        let mut sep_line = BTreeMap::new();
        sep_line.insert("shape".to_string(), Attr::str("line"));
        sep_line.insert(
            "points".to_string(),
            points_attr(&[(left, line_y), (left + width, line_y)]),
        );
        builder.shape_geometry_styled(
            format!("sequence-fragment-sep:{index}:{sep_index}"),
            sep_line,
            "none",
            PLANTUML_PROFILE_BLACK,
            1.0,
            &[("dash", "2,2")],
        );
        let label = fragment
            .separators
            .get(sep_index)
            .map(|(_, label)| label.as_str())
            .unwrap_or("");
        if !label.is_empty() {
            let bracket_text = format!("[{label}]");
            let label_y = if teoz {
                sep_y + 13.0 + sep_ascent
            } else {
                *sep_y + sep_ascent
            };
            let _ = builder.text_styled(
                format!("sequence-fragment-sep-label:{index}:{sep_index}"),
                left + 5.0,
                label_y,
                std::slice::from_ref(&bracket_text),
                "start",
                11.0,
                PLANTUML_PROFILE_BLACK,
                Some("sans-serif"),
                true,
            );
        }
    }
}

fn draw_sequence_destroy_marks(
    builder: &mut DrawBuilder,
    centers: &[f64],
    destroy_marks: &[(usize, f64)],
) {
    for (mark_index, &(participant, cy)) in destroy_marks.iter().enumerate() {
        let cx = centers[participant];
        for (suffix, points) in [
            ("a", vec![(cx - 9.0, cy - 9.0), (cx + 9.0, cy + 9.0)]),
            ("b", vec![(cx - 9.0, cy + 9.0), (cx + 9.0, cy - 9.0)]),
        ] {
            let mut line = BTreeMap::new();
            line.insert("shape".to_string(), Attr::str("line"));
            line.insert("points".to_string(), points_attr(&points));
            builder.shape_geometry_styled(
                format!("sequence-destroy:{mark_index}:{suffix}"),
                line,
                "none",
                PLANTUML_PROFILE_MAROON,
                2.0,
                &[],
            );
        }
    }
}

pub(crate) fn materialize_sequence_profile(
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let is_sequence = ops.iter().any(|op| {
        op.name == "diagram.document"
            && op_str(op, "name").is_some_and(|name| name.eq_ignore_ascii_case("sequence"))
    });
    if !is_sequence {
        return None;
    }
    let draw_start = builder.children.len();
    let skinparams = sequence_skinparams(ops);
    let teoz = skinparams
        .get("__teoz")
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"));
    let hide_footbox = skinparams
        .get("__hide_footbox")
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"));
    let font_family = skinparams
        .get("defaultfontname")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "SansSerif".to_string());
    let svg_font_family = if font_family == "SansSerif" {
        "sans-serif".to_string()
    } else {
        font_family.clone()
    };
    let default_font_size = skin_param_f64(&skinparams, "defaultfontsize", 13.0);
    let message_font_size = default_font_size;
    let participant_font_size = skin_param_f64(
        &skinparams,
        "participantfontsize",
        default_font_size.max(14.0),
    );
    let arrow_color = skin_param_color(&skinparams, "sequencearrowcolor", PLANTUML_PROFILE_INK);
    let arrow_thickness = skin_param_f64(&skinparams, "sequencearrowthickness", 1.0);
    let max_message_size = skinparams
        .get("maxmessagesize")
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0);
    let lifeline_color = skin_param_color(
        &skinparams,
        "sequencelifelinebordercolor",
        PLANTUML_PROFILE_INK,
    );
    let mut fragments: Vec<SequenceFragment> = Vec::new();
    for op in ops {
        if op.name != "diagram.cluster" {
            continue;
        }
        let Some(frag) = op_dict(op, "fragment") else {
            return None;
        };
        let Some(kind) = dict_str(frag, "kind") else {
            return None;
        };
        let guard = match frag.get("guards") {
            Some(Attr::Array(items)) => items
                .first()
                .and_then(|item| match item {
                    Attr::Str(text) => Some(text.clone()),
                    _ => None,
                })
                .unwrap_or_default(),
            _ => String::new(),
        };
        let mut separators = Vec::new();
        if let Some(Attr::Array(items)) = frag.get("separators") {
            for item in items {
                let Attr::Dict(sep) = item else {
                    continue;
                };
                let line = match sep.get("line") {
                    Some(Attr::Int(value)) => *value,
                    _ => i64::MAX,
                };
                let label = match sep.get("label") {
                    Some(Attr::Str(value)) => value.clone(),
                    _ => String::new(),
                };
                separators.push((line, label));
            }
        }
        let body = op_dict(op, "body");
        let start_line = op_dict(op, "plantuml")
            .and_then(|plantuml| match plantuml.get("line") {
                Some(Attr::Int(value)) => Some(*value),
                _ => None,
            })
            .or_else(|| {
                body.and_then(|body| match body.get("plantuml_line") {
                    Some(Attr::Int(value)) => Some(*value),
                    _ => None,
                })
            })
            .unwrap_or(i64::MAX);
        let end_line = body
            .and_then(|body| match body.get("end_line") {
                Some(Attr::Int(value)) => Some(*value),
                _ => None,
            })
            .unwrap_or(start_line);
        let id = op_str(op, "id").unwrap_or("").to_string();
        let parent = op_str(op, "parent_id").map(str::to_string);
        fragments.push(SequenceFragment {
            id,
            parent,
            kind: kind.to_string(),
            guard,
            color: frag.get("color").and_then(|value| match value {
                Attr::Str(text) => Some(text.clone()),
                _ => None,
            }),
            parallel: frag
                .get("parallel")
                .is_some_and(|value| matches!(value, Attr::Bool(true))),
            separator_ys: vec![0.0; separators.len()],
            separators,
            start_line,
            end_line,
            min_participant: None,
            max_participant: None,
            msg_min_x: None,
            msg_max_x: None,
            left: 0.0,
            top: 0.0,
            width: 0.0,
            height: 0.0,
        });
    }
    let mut participant_ops: Vec<&Operation> = Vec::new();
    for op in ops {
        if op.name != "diagram.node" {
            continue;
        }
        match op_str(op, "element_kind") {
            Some("note") => continue,
            Some(
                "lifeline" | "actor" | "boundary" | "control" | "entity" | "database"
                | "collections" | "queue",
            ) => {}
            _ => return None,
        }
        let label = op_str(op, "label").unwrap_or("");
        if sequence_has_markup(label)
            && !(label.contains("[[") && !label.contains("<") && !label.contains('{'))
        {
            return None;
        }
        if let Some(seq) = op_dict(op, "sequence")
            && let Some(kind) = dict_str(seq, "kind")
            && kind != "participant"
        {
            return None;
        }
        participant_ops.push(op);
    }
    if participant_ops.is_empty() {
        return None;
    }
    let mut value_to_index: BTreeMap<drawing_ir::ValueId, usize> = BTreeMap::new();
    let mut participants: Vec<SequenceParticipant> = Vec::with_capacity(participant_ops.len());
    let mut activation_events: Vec<SequenceActivationEvent> = Vec::new();
    for (index, op) in participant_ops.iter().enumerate() {
        let label = op_str(op, "label").unwrap_or("").to_string();
        let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
        let link = op_dict(op, "sequence")
            .and_then(|seq| seq.get("link"))
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        let participant_text_h = sequence_text_height(metrics, &font_family, participant_font_size);
        let max_line_w = lines
            .iter()
            .map(|line| {
                text_width(
                    metrics,
                    line,
                    &font_family,
                    participant_font_size,
                    false,
                    false,
                )
            })
            .fold(0.0_f64, f64::max);
        let kind = op_dict(op, "body")
            .and_then(|body| dict_str(body, "participant_kind"))
            .unwrap_or("participant")
            .to_string();
        let width = match kind.as_str() {
            "actor" => (max_line_w + 6.0).max(29.0),
            "boundary" => (max_line_w + 6.0).max(49.0),
            "control" | "entity" => (max_line_w + 6.0).max(32.0),
            "database" => (max_line_w + 6.0).max(36.0),
            "collections" => max_line_w + 14.0 + 4.0,
            "queue" => max_line_w + 5.0 + 15.0,
            _ => max_line_w + 14.0,
        };
        let base_height =
            participant_text_h + 14.0 + (lines.len().saturating_sub(1)) as f64 * participant_text_h;
        let height = match kind.as_str() {
            "actor" => base_height + 45.0,
            "boundary" | "control" | "entity" => base_height + 17.0,
            "database" => base_height + 31.0,
            "collections" => base_height + 4.0,
            "queue" => base_height - 5.0,
            _ => base_height,
        };
        let color = op_dict(op, "body").and_then(|body| dict_str(body, "color"));
        let (fill, fill_opacity) = sequence_participant_fill(color);
        participants.push(SequenceParticipant {
            height,
            lines,
            kind,
            link,
            width,
            fill,
            fill_opacity,
        });
        if let Some((value, _)) = op.results.first() {
            value_to_index.insert(*value, index);
        }
        if let Some(seq) = op_dict(op, "sequence")
            && let Some(Attr::Array(events)) = seq.get("activation")
        {
            for event in events {
                let Attr::Dict(event) = event else {
                    continue;
                };
                let Some(action) = dict_str(event, "action") else {
                    continue;
                };
                let line = match event.get("line") {
                    Some(Attr::Int(value)) => *value,
                    _ => i64::MAX,
                };
                activation_events.push(SequenceActivationEvent {
                    line,
                    participant: index,
                    action: action.to_string(),
                    color: dict_str(event, "color").map(str::to_string),
                });
            }
        }
    }
    activation_events.sort_by_key(|event| event.line);
    let mut messages: Vec<SequenceMessage> = Vec::new();
    for op in ops {
        if op.name != "diagram.edge" {
            continue;
        }
        if op_str(op, "edge_kind") != Some("message") {
            return None;
        }
        let from = value_to_index.get(op.operands.first()?)?;
        let to = value_to_index.get(op.operands.get(1)?)?;
        let label = op_str(op, "label").unwrap_or("");
        let mut lines = split_activity_cell_lines(label);
        if lines.is_empty() || lines.iter().any(|line| line.contains('\n')) {
            return None;
        }
        if teoz {
            lines = lines
                .into_iter()
                .flat_map(|line| {
                    line.split("\\n")
                        .flat_map(|part| part.split('\u{E100}'))
                        .map(unescape_sequence_backslash)
                        .map(|part| part.to_string())
                        .collect::<Vec<_>>()
                })
                .collect();
        }
        let arrow = op_dict(op, "body")
            .and_then(|body| dict_str(body, "arrow"))
            .or_else(|| op_dict(op, "sequence").and_then(|seq| dict_str(seq, "arrow")))
            .unwrap_or("");
        let dashed = arrow.contains("--")
            || op_dict(op, "sequence")
                .and_then(|seq| seq.get("reply"))
                .is_some_and(|reply| matches!(reply, Attr::Bool(true)));
        let number = op_dict(op, "sequence").and_then(|seq| match seq.get("number") {
            Some(Attr::Int(value)) => Some(*value),
            _ => None,
        });
        let leftward = op_dict(op, "body")
            .and_then(|body| body.get("reversed"))
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        let color = op_dict(op, "body")
            .and_then(|body| dict_str(body, "color"))
            .map(str::to_string);
        let (circle_from, circle_to, cross_from, cross_to, bidirectional, arrow_head) =
            sequence_arrow_decorations(arrow);
        let line = op_dict(op, "plantuml")
            .and_then(|plantuml| match plantuml.get("line") {
                Some(Attr::Int(value)) => Some(*value),
                _ => None,
            })
            .unwrap_or(i64::MAX);
        let parallel = op_dict(op, "sequence")
            .and_then(|seq| seq.get("parallel"))
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        let hidden = op_dict(op, "sequence")
            .and_then(|seq| seq.get("hidden"))
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        let gate = op_dict(op, "sequence")
            .and_then(|seq| dict_str(seq, "gate"))
            .and_then(|value| match value {
                "left_border" => Some(SequenceGate::LeftBorder),
                "right_border" => Some(SequenceGate::RightBorder),
                "short_left" => Some(SequenceGate::ShortLeft),
                "short_right" => Some(SequenceGate::ShortRight),
                "short_right_rtl" => Some(SequenceGate::ShortRightRtl),
                _ => None,
            });
        messages.push(SequenceMessage {
            from: *from,
            to: *to,
            lines,
            dashed,
            leftward,
            circle_from,
            circle_to,
            cross_from,
            cross_to,
            bidirectional,
            arrow_head,
            color,
            number,
            line,
            parallel,
            hidden,
            gate,
        });
    }
    if let Some(max_width) = max_message_size {
        for message in &mut messages {
            let mut wrapped = Vec::new();
            for line in &message.lines {
                wrapped.extend(wrap_sequence_text(
                    metrics,
                    line,
                    max_width,
                    &font_family,
                    message_font_size,
                ));
            }
            message.lines = wrapped;
        }
    }
    let mut row_max_lines = vec![0usize; messages.len()];
    let mut row_start_line = vec![0i64; messages.len()];
    let mut row_end_line = vec![0i64; messages.len()];
    let mut row_start = 0usize;
    while row_start < messages.len() {
        let mut row_end = row_start + 1;
        let mut max_lines = messages[row_start].lines.len().max(1);
        while row_end < messages.len() && messages[row_end].parallel {
            max_lines = max_lines.max(messages[row_end].lines.len().max(1));
            row_end += 1;
        }
        let first_line = messages[row_start].line;
        let last_line = messages[row_end - 1].line;
        for index in row_start..row_end {
            row_max_lines[index] = max_lines;
            row_start_line[index] = first_line;
            row_end_line[index] = last_line;
        }
        row_start = row_end;
    }
    let mut notes: Vec<SequenceNote> = Vec::new();
    for op in ops {
        if op.name != "plantuml.note" {
            continue;
        }
        let Some(note) = op_dict(op, "note") else {
            continue;
        };
        if dict_str(note, "kind") != Some("sequence_note") {
            continue;
        }
        let raw_text = dict_str(note, "text").unwrap_or("");
        let expanded = raw_text
            .replace("\\n", "\n")
            .replace("%newline()", "\n")
            .replace("%chr(10)", "\n")
            .replace("%n()", "\n");
        let lines: Vec<String> = expanded.split('\n').map(str::to_string).collect();
        let position = dict_str(note, "position").unwrap_or("over").to_string();
        let line = match note.get("line") {
            Some(Attr::Int(value)) => *value,
            _ => i64::MAX,
        };
        let on_message = op.operands.len() == 1;
        let target = match op.operands.len() {
            2 => *value_to_index.get(op.operands.get(1)?)?,
            1 => {
                let mut best: Option<(i64, usize, usize)> = None;
                for message in &messages {
                    if message.line < line
                        && best.is_none_or(|(best_line, _, _)| message.line >= best_line)
                    {
                        best = Some((message.line, message.from, message.to));
                    }
                }
                if let Some((_, from, to)) = best {
                    if position == "left" { from } else { to }
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        let color = note.get("color").and_then(|value| match value {
            Attr::Str(color) => Some(color.clone()),
            _ => None,
        });
        let parallel = note
            .get("parallel")
            .is_some_and(|value| matches!(value, Attr::Bool(true)));
        notes.push(SequenceNote {
            target,
            position,
            lines,
            line,
            on_message,
            self_message: false,
            self_leftward: false,
            self_preferred: 0.0,
            parallel,
            color,
        });
    }
    let mut dividers: Vec<SequenceDivider> = Vec::new();
    for op in ops {
        if op.name != "plantuml.extension" {
            continue;
        }
        let Some(Attr::Dict(extension)) = op.attrs.get("extension") else {
            continue;
        };
        if dict_str(extension, "kind") != Some("sequence.divider") {
            continue;
        }
        let raw = dict_str(extension, "text").unwrap_or("");
        let label = raw
            .strip_prefix("==")
            .and_then(|rest| rest.strip_suffix("=="))
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        let line = match extension.get("line") {
            Some(Attr::Int(value)) => *value,
            _ => i64::MAX,
        };
        dividers.push(SequenceDivider {
            text: label,
            line,
            top: 0.0,
            height: 28.0,
        });
    }
    let mut refs: Vec<SequenceRef> = Vec::new();
    for op in ops {
        if op.name != "plantuml.note" {
            continue;
        }
        let Some(note) = op_dict(op, "note") else {
            continue;
        };
        if dict_str(note, "kind") != Some("sequence_ref") {
            continue;
        }
        let text = dict_str(note, "text").unwrap_or("");
        if text.contains('\n') || sequence_has_markup(text) {
            return None;
        }
        let line = match note.get("line") {
            Some(Attr::Int(value)) => *value,
            _ => i64::MAX,
        };
        let mut targets = Vec::new();
        for operand in op.operands.iter().skip(1) {
            targets.push(*value_to_index.get(operand)?);
        }
        if targets.is_empty() {
            return None;
        }
        refs.push(SequenceRef {
            targets,
            text: text.to_string(),
            line,
        });
    }
    let message_text_h = sequence_text_height(metrics, &font_family, message_font_size);
    let participant_text_h = sequence_text_height(metrics, &font_family, participant_font_size);
    let ref_height = message_text_h + participant_text_h + 5.0 + 2.0 + 0.671875;
    let ref_line_height = sequence_text_height(metrics, "SansSerif", 12.0);
    let ref_ascent = font_ascent(metrics, "SansSerif", 12.0, false, false);
    let participant_ascent =
        font_ascent(metrics, &font_family, participant_font_size, false, false);
    let message_ascent = font_ascent(metrics, &font_family, message_font_size, false, false);
    let note_line_h = sequence_text_height(metrics, "SansSerif", 13.0);
    let note_texts: Vec<String> = notes.iter().map(|note| note.lines.join("\n")).collect();
    let note_heights: Vec<f64> = note_texts
        .iter()
        .map(|text| {
            (creole_note_text_height(metrics, text, 13.0) + 10.0)
                .trunc()
                .max(25.0)
        })
        .collect();
    let note_preferred_heights: Vec<f64> = note_texts
        .iter()
        .map(|text| creole_note_text_height(metrics, text, 13.0) + 20.0)
        .collect();
    let count = participants.len();
    let mut req = vec![vec![0.0f64; count]; count];
    let mut self_gap_after = vec![0.0f64; count];
    let mut self_gap_before = vec![0.0f64; count];
    let mut first_min_center = 0.0f64;
    let mut events: Vec<(i64, u8, usize)> = Vec::with_capacity(
        messages.len()
            + notes.len()
            + refs.len()
            + dividers.len()
            + fragments.len() * 3
            + activation_events.len(),
    );
    for (index, message) in messages.iter().enumerate() {
        events.push((message.line, 0, index));
    }
    for (index, note) in notes.iter().enumerate() {
        events.push((note.line, 1, index));
    }
    for (index, reference) in refs.iter().enumerate() {
        events.push((reference.line, 2, index));
    }
    for (index, fragment) in fragments.iter().enumerate() {
        events.push((fragment.start_line, 3, index));
        for (sep_index, (line, _)) in fragment.separators.iter().enumerate() {
            events.push((*line, 4, index * 1000 + sep_index));
        }
        events.push((fragment.end_line, 5, index));
    }
    for (index, event) in activation_events.iter().enumerate() {
        events.push((event.line, 6, index));
    }
    for (index, divider) in dividers.iter().enumerate() {
        events.push((divider.line, 7, index));
    }
    events.sort_by_key(|event| (event.0, event.1));
    let mut message_teoz_levels: Vec<(usize, usize)> = vec![(0, 0); messages.len()];
    if teoz {
        let mut levels = vec![0usize; count];
        for (event_pos, &(_, kind, index)) in events.iter().enumerate() {
            if kind == 6 {
                let event = &activation_events[index];
                if event.action == "activate" {
                    levels[event.participant] += 1;
                } else if event.action == "deactivate" || event.action == "destroy" {
                    levels[event.participant] = levels[event.participant].saturating_sub(1);
                }
                continue;
            }
            if kind != 0 {
                continue;
            }
            let message = &messages[index];
            let mut from_future = levels[message.from];
            let mut to_future = levels[message.to];
            for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                if future_kind == 0 {
                    if messages[future_index].parallel {
                        continue;
                    }
                    break;
                }
                if future_kind == 1 {
                    continue;
                }
                if future_kind != 6 {
                    break;
                }
                let event = &activation_events[future_index];
                if event.action == "deactivate" {
                    continue;
                }
                if event.action != "activate" {
                    break;
                }
                if event.participant == message.from {
                    from_future += 1;
                }
                if event.participant == message.to {
                    to_future += 1;
                }
            }
            message_teoz_levels[index] = (from_future, to_future);
        }
    }
    let mut message_active_levels: Vec<(usize, usize)> = vec![(0, 0); messages.len()];
    for (message_index, message) in messages.iter().enumerate() {
        let mut levels = vec![0usize; count];
        for event in &activation_events {
            if event.line >= row_start_line[message_index] {
                break;
            }
            if event.action == "activate" {
                levels[event.participant] += 1;
            } else if event.action == "deactivate" || event.action == "destroy" {
                levels[event.participant] = levels[event.participant].saturating_sub(1);
            }
        }
        message_active_levels[message_index] = (levels[message.from], levels[message.to]);
    }
    let message_target_will_activate: Vec<bool> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            activation_events.iter().any(|event| {
                event.action == "activate"
                    && event.participant == message.to
                    && if teoz {
                        event.line >= row_start_line[index] && event.line <= row_end_line[index]
                    } else {
                        event.line == message.line
                    }
            })
        })
        .collect();
    let mut max_activation_levels = vec![0usize; count];
    {
        let mut levels = vec![0usize; count];
        for event in &activation_events {
            if event.action == "activate" {
                levels[event.participant] += 1;
                max_activation_levels[event.participant] =
                    max_activation_levels[event.participant].max(levels[event.participant]);
            } else if event.action == "deactivate" || event.action == "destroy" {
                levels[event.participant] = levels[event.participant].saturating_sub(1);
            }
        }
    }
    let mut message_size_extras = vec![0.0f64; messages.len()];
    let mut message_sub_extras = vec![0.0f64; messages.len()];
    if !teoz {
        for (message_index, message) in messages.iter().enumerate() {
            if let Some(first) = message.lines.first()
                && sequence_line_has_creole(first)
            {
                let spans = creole::parse_inline(first);
                let line_h = creole::line_height(metrics, &spans, &font_family, message_font_size);
                message_size_extras[message_index] = (line_h - message_text_h).max(0.0);
                message_sub_extras[message_index] =
                    creole::sub_extra_height(metrics, &spans, &font_family, message_font_size);
            }
        }
    }
    let mut message_text_widths = vec![0.0f64; messages.len()];
    let mut gate_floor = vec![0.0f64; count];
    for (message_index, message) in messages.iter().enumerate() {
        let prefix = message.number.map_or(0.0, |number| {
            text_width(
                metrics,
                &number.to_string(),
                &font_family,
                message_font_size,
                true,
                false,
            ) + 4.0
        });
        let mut text_w = 0.0f64;
        for (line_index, line) in message.lines.iter().enumerate() {
            let line_w = sequence_line_width(metrics, line, &font_family, message_font_size)
                + if line_index == 0 { prefix } else { 0.0 };
            text_w = text_w.max(line_w);
        }
        message_text_widths[message_index] = text_w;
        if message.from == message.to && message.gate.is_none() {
            let preferred = sequence_self_preferred_width(
                metrics,
                &message.lines,
                &font_family,
                message_font_size,
            );
            let idx = message.from;
            if teoz {
                if message.leftward {
                    if idx > 0 {
                        let delta = max_activation_levels[idx - 1] as f64 * 5.0;
                        self_gap_before[idx] = self_gap_before[idx].max(preferred + delta);
                    }
                } else if idx < count - 1 {
                    let delta = max_activation_levels[idx] as f64 * 5.0;
                    self_gap_after[idx] = self_gap_after[idx].max(preferred + delta);
                }
            } else {
                let level = message_active_levels[message_index].0;
                let live_thick = if level > 0 {
                    5.0 + level as f64 * 5.0
                } else {
                    0.0
                };
                let needed = preferred + live_thick + live_thick;
                if message.leftward {
                    if idx > 0 {
                        self_gap_before[idx] = self_gap_before[idx].max(needed);
                    } else {
                        first_min_center = first_min_center.max(needed);
                    }
                } else if idx < count - 1 {
                    self_gap_after[idx] = self_gap_after[idx].max(needed);
                }
            }
            continue;
        }
        if let Some(gate) = message.gate {
            if teoz && matches!(gate, SequenceGate::LeftBorder | SequenceGate::ShortLeft) {
                let needed = text_w + 24.0 + 5.0;
                gate_floor[message.from] = gate_floor[message.from].max(needed);
            }
            continue;
        }
        let (from_level, to_level) = message_active_levels[message_index];
        let mut width = text_w + 24.0;
        let create_event = activation_events.iter().any(|event| {
            event.action == "create"
                && event.participant == message.to
                && event.line < message.line
                && !messages.iter().any(|other| {
                    other.line > event.line && other.line < message.line && other.to == message.to
                })
        });
        if create_event {
            width += participants[message.to].width / 2.0;
        }
        let (a, b) = (message.from, message.to);
        if teoz {
            let (from_future, to_future) = message_teoz_levels[message_index];
            let (lo, hi, needed) = if a < b {
                let mut needed = width;
                if to_future > 0 || message_target_will_activate[message_index] {
                    needed += 5.0;
                }
                (a, b, needed)
            } else {
                let mut needed = width;
                if from_future > 0 {
                    needed += 5.0;
                }
                needed += to_future as f64 * 5.0;
                (b, a, needed)
            };
            if needed > req[lo][hi] {
                req[lo][hi] = needed;
            }
        } else {
            width += from_level as f64 * 5.0;
            if to_level > 0 {
                width += 5.0;
            }
            if width > req[a][b] {
                req[a][b] = width;
            }
            if width > req[b][a] {
                req[b][a] = width;
            }
        }
    }
    let mut centers = vec![0.0f64; count];
    centers[0] = (5.0 + participants[0].width / 2.0)
        .max(first_min_center)
        .max(gate_floor[0]);
    for j in 1..count {
        let min_gap = (participants[j - 1].width / 2.0 + participants[j].width / 2.0 + 10.0)
            .max(self_gap_before[j])
            .max(self_gap_after[j - 1]);
        let mut best = centers[j - 1] + min_gap;
        for i in 0..j {
            if req[i][j] > 0.0 {
                best = best.max(centers[i] + req[i][j]);
            }
        }
        centers[j] = best.max(gate_floor[j]);
    }
    let mut border_left = participants
        .iter()
        .enumerate()
        .map(|(index, participant)| centers[index] - participant.width / 2.0)
        .fold(f64::INFINITY, f64::min);
    let mut border_right = participants
        .iter()
        .enumerate()
        .map(|(index, participant)| centers[index] + participant.width / 2.0)
        .fold(f64::NEG_INFINITY, f64::max);
    for (message_index, message) in messages.iter().enumerate() {
        let span = message_text_widths[message_index] + 24.0;
        match message.gate {
            Some(SequenceGate::LeftBorder) => {
                border_left = border_left.min(centers[message.from] - span);
            }
            Some(SequenceGate::RightBorder) => {
                border_right = border_right.max(centers[message.from] + span);
            }
            _ => {}
        }
    }
    let head_top = 5.0;
    let head_h = participants
        .iter()
        .map(|participant| participant.height)
        .fold(0.0_f64, f64::max);
    let life_top = head_top + head_h + 1.0;
    let message_spacing = message_text_h + 14.0;
    let note_extra = if teoz {
        0.0
    } else if notes.iter().any(|note| {
        note.on_message
            && messages
                .iter()
                .filter(|message| message.line < note.line)
                .max_by_key(|message| message.line)
                .is_some_and(|message| message.from != message.to)
    }) {
        3.0
    } else {
        0.0
    };
    let frag_y_backoff = message_text_h - 1.0;
    let frag_after_header = 2.0 * message_text_h + 8.0;
    let frag_sep_backoff = message_text_h + 5.0;
    let frag_line_h11 = sequence_text_height(metrics, "SansSerif", 11.0);
    let frag_after_sep = message_text_h + frag_line_h11 + 7.0;
    let frag_end_backoff = message_text_h + 6.0;
    let frag_after_end = message_spacing - 1.0;
    let mut line_ys: Vec<f64> = vec![0.0; messages.len()];
    let mut message_from_x: Vec<f64> = vec![0.0; messages.len()];
    let mut message_to_x: Vec<f64> = vec![0.0; messages.len()];
    let mut message_text_delta: Vec<f64> = vec![0.0; messages.len()];
    let mut message_is_left: Vec<bool> = vec![false; messages.len()];
    let mut self_delta_x1: Vec<f64> = vec![0.0; messages.len()];
    let mut created_at: Vec<Option<(f64, f64)>> = vec![None; count];
    let mut destroy_marks: Vec<(usize, f64)> = Vec::new();
    let mut pending_create: Option<usize> = None;
    let mut last_msg_extra = 0.0f64;
    let mut last_msg_advance_y: Option<f64> = None;
    let mut last_self_return_y: Option<f64> = None;
    let mut last_msg_tile_top: Option<f64> = None;
    let mut last_msg_tile_height = 0.0f64;
    let mut last_msg_contact = 0.0f64;
    let mut last_msg_parallel = false;
    let mut last_msg_self_participant: Option<usize> = None;
    let mut last_msg_self_deactivate = false;
    let mut last_msg_extra_height = 0.0f64;
    let mut note_push_extra = 0.0f64;
    let mut self_from: Vec<Option<f64>> = vec![None; messages.len()];
    let mut self_to: Vec<Option<f64>> = vec![None; messages.len()];
    let mut self_return: Vec<Option<f64>> = vec![None; messages.len()];
    let mut self_leftward_flags: Vec<bool> = vec![false; messages.len()];
    let mut note_boxes: Vec<(f64, f64, f64)> = vec![(0.0, 0.0, 0.0); notes.len()];
    let mut ref_tops: Vec<f64> = vec![0.0; refs.len()];
    let mut active_stacks: Vec<Vec<(f64, f64, usize, Option<String>)>> =
        vec![Vec::new(); participants.len()];
    let mut le_msg_arrow: Vec<Option<f64>> = vec![None; count];
    let mut le_seen_act: Vec<bool> = vec![false; count];
    let mut le_seen_deact: Vec<bool> = vec![false; count];
    let mut claims_activate: Vec<Option<f64>> = vec![None; count];
    let mut last_step_y = life_top + 8.0;
    let mut last_msg_bottom_y = life_top + 8.0;
    let mut last_step_y_self_end: Option<f64> = None;
    let mut life_tile_ys = vec![0.0f64; activation_events.len()];
    let mut message_bottom_ys = vec![0.0f64; messages.len()];
    let mut message_self_end_ys: Vec<Option<f64>> = vec![None; messages.len()];
    let mut last_msg_line: Option<i64> = None;
    let mut activation_bars: Vec<SequenceActivationBar> = Vec::new();
    let mut last_msg_y: Option<f64> = None;
    let mut last_message_index: Option<usize> = None;
    let mut last_msg_lines = 0usize;
    let mut last_msg_self = false;
    let mut last_note_bottom: Option<f64> = None;
    let mut last_ref_bottom: Option<f64> = None;
    let mut forced_next_y: Option<f64> = None;
    let mut open_fragments: Vec<usize> = Vec::new();
    let mut content_bottom = life_top;
    let mut first_message = true;
    let mut last_msg_leftward = false;
    let mut last_msg_text_lines = 0usize;
    let mut last_msg_preferred = 0.0f64;
    let mut teoz_cursor = life_top + 8.0;
    let mut teoz_pending_cursor: Option<f64> = None;
    let mut teoz_frag_depth = 0usize;
    let mut teoz_block_start: Option<f64> = None;
    let mut teoz_block_max_h = 0.0f64;
    let mut teoz_msg_block_contact = 0.0f64;
    let mut teoz_frag_shift_block: Option<(f64, f64, i64, i64)> = None;
    let mut teoz_block_from_fragment = false;
    let mut teoz_parallel_frag: Option<(f64, f64, usize, usize)> = None;
    fn sequence_default_next_y(
        first_message: bool,
        life_top: f64,
        message_text_h: f64,
        last_msg_y: Option<f64>,
        last_msg_lines: usize,
        last_msg_self: bool,
        last_note_bottom: Option<f64>,
        last_ref_bottom: Option<f64>,
        note_extra: f64,
        last_msg_extra: f64,
    ) -> f64 {
        let self_extra = if last_msg_self { 13.0 } else { 0.0 };
        if first_message {
            life_top + message_text_h + 16.0 + note_extra
        } else if let Some(note_bottom) = last_note_bottom {
            note_bottom + 26.2656
        } else if let Some(ref_bottom) = last_ref_bottom {
            ref_bottom + message_text_h + 11.0
        } else {
            last_msg_y.unwrap_or(life_top)
                + last_msg_lines as f64 * message_text_h
                + 14.0
                + self_extra
                + note_extra
                + last_msg_extra
        }
    }
    for event_pos in 0..events.len() {
        let (_, kind, index) = events[event_pos];
        if kind == 0 {
            let message = &messages[index];
            let self_extra = if last_msg_self { 13.0 } else { 0.0 };
            let message_has_text = message.lines.iter().any(|line| !line.is_empty());
            let is_row_start = !message.parallel || index == 0;
            let row_lines = row_max_lines[index];
            let extra_lines = if is_row_start && row_lines > 1 {
                (row_lines - 1) as f64 * message_text_h
            } else {
                0.0
            };
            let mut teoz_post_cursor: Option<f64> = None;
            let mut y = if teoz && message.parallel && teoz_frag_shift_block.is_some() {
                forced_next_y = None;
                let (bs_y, block_max_h, start_line, end_line) =
                    teoz_frag_shift_block.take().unwrap();
                let contact = if message.from == message.to {
                    let text_height = message_text_h + 2.0;
                    (text_height + text_height + 13.0) / 2.0
                } else {
                    message_text_h + 6.0
                };
                for fragment in fragments.iter_mut() {
                    if fragment.start_line >= start_line && fragment.end_line <= end_line {
                        fragment.top += contact;
                        for sep in fragment.separator_ys.iter_mut() {
                            *sep += contact;
                        }
                    }
                }
                for (mi, other) in messages.iter().enumerate() {
                    if other.line >= start_line && other.line <= end_line {
                        line_ys[mi] += contact;
                    }
                }
                for (ni, note) in notes.iter().enumerate() {
                    if note.line >= start_line && note.line <= end_line {
                        note_boxes[ni].1 += contact;
                    }
                }
                for (ri, reference) in refs.iter().enumerate() {
                    if reference.line >= start_line && reference.line <= end_line {
                        ref_tops[ri] += contact;
                    }
                }
                let lines_h = if message_has_text {
                    row_lines as f64 * message_text_h
                } else {
                    0.0
                };
                teoz_post_cursor = Some(bs_y + contact + (block_max_h - 4.0));
                bs_y + lines_h + 6.0
            } else if teoz && message.parallel && teoz_block_from_fragment {
                let lines_h = if message_has_text {
                    row_lines as f64 * message_text_h
                } else {
                    0.0
                };
                let base = teoz_block_start.unwrap_or(life_top + 8.0);
                base + lines_h + 6.0
            } else if teoz && !message.parallel && teoz_pending_cursor.is_some() {
                let cursor = teoz_pending_cursor.take().unwrap_or(life_top);
                let lines_h = if message_has_text {
                    row_lines as f64 * message_text_h
                } else {
                    0.0
                };
                let is_self_msg = message.from == message.to && message.gate.is_none();
                let arrow_offset = if is_self_msg {
                    row_lines.max(1) as f64 * message_text_h + 6.0
                } else {
                    lines_h + 6.0
                };
                cursor + arrow_offset
            } else if message.parallel && index > 0 {
                line_ys[index - 1]
            } else if let Some(y) = forced_next_y.take() {
                y + extra_lines
            } else if first_message {
                let lines_h = if message_has_text {
                    row_lines as f64 * message_text_h
                } else {
                    0.0
                };
                life_top + lines_h + if teoz { 14.0 } else { 16.0 } + note_extra
            } else if let Some(note_bottom) = last_note_bottom.take() {
                note_bottom + 26.2656 + extra_lines
            } else if let Some(ref_bottom) = last_ref_bottom.take() {
                ref_bottom + message_text_h + 11.0 + extra_lines
            } else {
                last_msg_advance_y.or(last_msg_y).unwrap_or(life_top)
                    + last_msg_lines as f64 * message_text_h
                    + 14.0
                    + self_extra
                    + note_extra
                    + last_msg_extra
                    + extra_lines
                    + note_push_extra
            };
            note_push_extra = 0.0;
            if !teoz {
                y += message_size_extras[index];
            }
            last_msg_extra_height = extra_lines;
            line_ys[index] = y;
            let from_center = centers[message.from];
            let to_center = centers[message.to];
            let mut from_x = from_center;
            let mut to_x = to_center;
            let layout_y = y;
            let mut self_delta_y = 0.0f64;
            let mut self_is_activated = false;
            let mut self_will_activate = false;
            let mut self_will_deactivate = false;
            let is_self_message = message.from == message.to && message.gate.is_none();
            if is_self_message {
                self_is_activated = !active_stacks[message.from].is_empty();
                self_will_activate = events.get(event_pos + 1).is_some_and(|&(_, kind, idx)| {
                    kind == 6
                        && activation_events[idx].action == "activate"
                        && activation_events[idx].participant == message.from
                });
                self_will_deactivate = events[event_pos + 1..]
                    .iter()
                    .take_while(|&&(_, kind, _)| kind != 0)
                    .any(|&(_, kind, idx)| {
                        kind == 6
                            && activation_events[idx].action == "deactivate"
                            && activation_events[idx].participant == message.from
                    });
                if self_will_activate && !self_is_activated {
                    self_delta_y -= 5.0;
                }
                if self_will_deactivate {
                    self_delta_y += 5.0;
                }
            }
            message_is_left[index] = if is_self_message {
                message.leftward
            } else if let Some(gate) = message.gate {
                matches!(gate, SequenceGate::ShortRightRtl)
            } else {
                to_center < from_center
            };
            if message.from != message.to && message.gate.is_none() {
                if teoz {
                    let (from_level, to_level) = message_teoz_levels[index];
                    if to_center < from_center {
                        let mut x1 = from_center;
                        if from_level == 1 {
                            x1 -= 5.0;
                        } else if from_level > 2 {
                            x1 += 5.0 * (from_level as f64 - 2.0);
                        }
                        let x2 = to_center + 5.0 * to_level as f64;
                        from_x = x1;
                        to_x = x2;
                    } else {
                        let x1 = from_center + 5.0 * from_level as f64;
                        let adjusted_tl = if to_level > 0 { to_level as i64 - 2 } else { 0 };
                        let x2 = to_center + 5.0 * adjusted_tl as f64;
                        from_x = x1;
                        to_x = x2;
                    }
                } else {
                    let from_active = !active_stacks[message.from].is_empty();
                    let to_active = !active_stacks[message.to].is_empty();
                    let mut to_will_activate = false;
                    let mut from_will_activate = false;
                    let mut from_will_deactivate = false;
                    let mut to_will_deactivate = false;
                    for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                        if future_kind == 0 {
                            break;
                        }
                        if future_kind != 6 {
                            continue;
                        }
                        let future = &activation_events[future_index];
                        if future.participant == message.to {
                            if future.action == "activate" {
                                to_will_activate = true;
                            } else if to_active
                                && future.action == "deactivate"
                                && future.line > message.line
                            {
                                to_will_deactivate = true;
                            }
                        }
                        if future.participant == message.from {
                            if future.action == "activate" {
                                from_will_activate = true;
                            } else if from_active
                                && future.action == "deactivate"
                                && future.line > message.line
                            {
                                from_will_deactivate = true;
                            }
                        }
                    }
                    let leftward = from_center > to_center;
                    if (from_active || from_will_activate) && !from_will_deactivate {
                        if leftward {
                            from_x -= 5.0;
                        } else {
                            from_x += 5.0;
                        }
                    }
                    if (to_active || to_will_activate) && !to_will_deactivate {
                        if leftward {
                            to_x += 5.0;
                        } else {
                            to_x -= 5.0;
                        }
                    }
                }
            }
            if let Some(gate) = message.gate {
                let span = message_text_widths[index] + 24.0;
                let cx = centers[message.from];
                match gate {
                    SequenceGate::LeftBorder => {
                        let (_, to_future) = message_teoz_levels[index];
                        let tx = if to_future > 0 {
                            cx + 5.0 * (to_future as f64 - 2.0)
                        } else {
                            cx
                        };
                        let computed_fx = tx - span;
                        message_text_delta[index] = computed_fx - border_left;
                        from_x = border_left;
                        if message.circle_from {
                            from_x += 6.0;
                        }
                        to_x = tx;
                    }
                    SequenceGate::RightBorder => {
                        let from_level = message_active_levels[index].0;
                        from_x = cx + 5.0 * from_level as f64;
                        to_x = border_right;
                        if message.circle_to {
                            to_x -= 6.0;
                        }
                    }
                    SequenceGate::ShortLeft => {
                        to_x = cx;
                        from_x = cx - span;
                    }
                    SequenceGate::ShortRight => {
                        from_x = cx;
                        to_x = cx + span;
                    }
                    SequenceGate::ShortRightRtl => {
                        let (_, to_future) = message_teoz_levels[index];
                        let tx = cx + 5.0 * to_future as f64;
                        from_x = cx + span;
                        if message.circle_from {
                            from_x -= 6.0;
                        }
                        to_x = tx;
                    }
                }
            }
            let is_create = pending_create == Some(message.to);
            pending_create = None;
            let mut extra_advance = 0.0f64;
            if is_create {
                let target = &participants[message.to];
                to_x = if from_center > to_center {
                    to_center + target.width / 2.0
                } else {
                    to_center - target.width / 2.0
                };
                let line_half = 10.0f64;
                let line_ph = 20.0f64;
                let create_tile_height =
                    (message_text_h + 14.0).max(target.height + line_half + 1.0);
                let arrow_y_point = message_text_h + 6.0;
                let create_tile_start = y - arrow_y_point - line_half;
                let create_head_y = create_tile_start + line_half;
                let create_lifeline_start = create_tile_start + create_tile_height / 2.0 + line_ph;
                created_at[message.to] = Some((create_head_y, create_lifeline_start));
                extra_advance = create_tile_height - (message_text_h + 14.0);
            }
            last_msg_extra = extra_advance;
            let rendered_y = layout_y + self_delta_y;
            if is_self_message {
                let level = if teoz {
                    message_active_levels[index].0
                } else {
                    0
                };
                let (sf, st, sr) = if teoz {
                    let has_bar = level > 0;
                    if message.leftward {
                        let act_left = if has_bar {
                            from_center - 5.0
                        } else {
                            from_center
                        };
                        let outgoing = if has_bar { act_left } else { from_center };
                        (outgoing, act_left - 42.0, act_left - 1.0)
                    } else {
                        let act_right = if has_bar {
                            from_center + level as f64 * 5.0
                        } else {
                            from_center
                        };
                        let outgoing = if has_bar { act_right } else { from_center };
                        (outgoing, act_right + 42.0, act_right + 1.0)
                    }
                } else {
                    let has_bar = self_is_activated || self_will_activate;
                    let has_bar_at_return = has_bar && !self_will_deactivate;
                    if message.leftward {
                        let act_left = if has_bar {
                            from_center - 5.0
                        } else {
                            from_center
                        };
                        let ret_edge = if has_bar_at_return {
                            act_left
                        } else {
                            from_center
                        };
                        let outgoing = if self_is_activated {
                            act_left
                        } else {
                            from_center
                        };
                        (outgoing, act_left - 42.0, ret_edge - 1.0)
                    } else {
                        let act_right = if has_bar {
                            from_center + 5.0
                        } else {
                            from_center
                        };
                        let ret_edge = if has_bar_at_return {
                            act_right
                        } else {
                            from_center
                        };
                        let outgoing = if self_is_activated {
                            act_right
                        } else {
                            from_center
                        };
                        (outgoing, act_right + 42.0, ret_edge + 1.0)
                    }
                };
                if teoz {
                    let mut level_considere = level as i32;
                    for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                        if future_kind == 6 {
                            let event = &activation_events[future_index];
                            if event.participant == message.from {
                                if event.action == "activate" {
                                    level_considere += 1;
                                } else if event.action == "deactivate" {
                                    level_considere = (level_considere - 1).max(0);
                                }
                            }
                            continue;
                        }
                        if future_kind == 0 {
                            if messages[future_index].parallel {
                                continue;
                            }
                            break;
                        }
                        if future_kind == 1 {
                            continue;
                        }
                        break;
                    }
                    self_delta_x1[index] = (level as f64 - level_considere as f64) * 5.0;
                }
                self_from[index] = Some(sf);
                self_to[index] = Some(st);
                self_return[index] = Some(sr);
                self_leftward_flags[index] = message.leftward;
                from_x = sf;
                to_x = st;
                last_self_return_y = Some(rendered_y + 13.0);
                last_msg_self_participant = Some(message.from);
                last_msg_self_deactivate = self_will_deactivate;
            } else {
                last_self_return_y = None;
                last_msg_self_participant = None;
                last_msg_self_deactivate = false;
            }
            message_from_x[index] = from_x;
            message_to_x[index] = to_x;
            line_ys[index] = rendered_y;
            last_msg_advance_y = Some(layout_y);
            if is_self_message {
                let preferred = sequence_self_preferred_width(
                    metrics,
                    &message.lines,
                    &font_family,
                    message_font_size,
                );
                let (min_x, max_x) = if message.leftward {
                    (from_x - preferred, from_x)
                } else {
                    (from_x, from_x + preferred)
                };
                for &fi in &open_fragments {
                    let frag = &mut fragments[fi];
                    frag.msg_min_x = Some(frag.msg_min_x.map_or(min_x, |v| v.min(min_x)));
                    frag.msg_max_x = Some(frag.msg_max_x.map_or(max_x, |v| v.max(max_x)));
                }
            }
            last_msg_y = Some(rendered_y);
            last_message_index = Some(index);
            last_msg_lines = if is_self_message {
                usize::from(message_has_text)
            } else {
                1
            };
            last_msg_self = is_self_message;
            last_msg_leftward = message.leftward;
            last_msg_text_lines = message.lines.len();
            last_msg_preferred = if last_msg_self {
                sequence_self_preferred_width(
                    metrics,
                    &message.lines,
                    &font_family,
                    message_font_size,
                )
            } else {
                0.0
            };
            first_message = false;
            content_bottom = if is_self_message {
                content_bottom.max(y + 13.0)
            } else {
                y
            };
            if teoz {
                for state in le_msg_arrow.iter_mut() {
                    *state = None;
                }
                for state in le_seen_act.iter_mut() {
                    *state = false;
                }
                for state in le_seen_deact.iter_mut() {
                    *state = false;
                }
                last_step_y = rendered_y;
                last_step_y_self_end = if is_self_message {
                    Some(rendered_y + 13.0)
                } else {
                    None
                };
                message_bottom_ys[index] = 0.0;
                message_self_end_ys[index] = if is_self_message {
                    Some(rendered_y + 13.0)
                } else {
                    None
                };
                last_msg_line = Some(message.line);
                le_msg_arrow[message.from] = Some(rendered_y);
                if !is_self_message {
                    le_msg_arrow[message.to] = Some(rendered_y);
                }
                let mut future_pos = event_pos + 1;
                while future_pos < events.len() {
                    let (_, future_kind, future_index) = events[future_pos];
                    if future_kind == 0 {
                        break;
                    }
                    if future_kind == 6 {
                        let future = &activation_events[future_index];
                        if future.action == "activate"
                            && future.line != message.line
                            && (future.participant == message.from
                                || future.participant == message.to)
                        {
                            claims_activate[future.participant] = Some(rendered_y);
                        }
                    }
                    future_pos += 1;
                }
                let lines_h = if message_has_text {
                    row_max_lines[index].max(1) as f64 * message_text_h
                } else {
                    0.0
                };
                let tile_top = if is_self_message {
                    y - (row_max_lines[index].max(1) as f64 * message_text_h + 6.0)
                } else {
                    y - (lines_h + 6.0)
                };
                let tile_h = lines_h + if is_self_message { 27.0 } else { 14.0 };
                last_msg_bottom_y = tile_top + tile_h;
                message_bottom_ys[index] = last_msg_bottom_y;
                if let Some(cursor) = teoz_post_cursor {
                    teoz_cursor = cursor;
                    teoz_block_start = Some(tile_top);
                    teoz_msg_block_contact = if is_self_message {
                        message_text_h + 8.5
                    } else {
                        message_text_h + 6.0
                    };
                } else if message.parallel {
                    let bs = match teoz_block_start {
                        Some(bs) => bs,
                        None => {
                            teoz_block_start = Some(tile_top);
                            tile_top
                        }
                    };
                    teoz_block_max_h = teoz_block_max_h.max(tile_h);
                    teoz_cursor = bs + teoz_block_max_h;
                    let contact = if is_self_message {
                        message_text_h + 8.5
                    } else {
                        message_text_h + 6.0
                    };
                    teoz_msg_block_contact = teoz_msg_block_contact.max(contact);
                } else {
                    teoz_cursor = tile_top + tile_h;
                    if teoz_frag_depth == 0 {
                        teoz_block_start = Some(tile_top);
                        teoz_block_max_h = tile_h;
                        teoz_msg_block_contact = if is_self_message {
                            message_text_h + 8.5
                        } else {
                            message_text_h + 6.0
                        };
                        if !message.parallel {
                            teoz_block_from_fragment = false;
                        }
                    }
                }
                let contact = if is_self_message {
                    message_text_h + 8.5
                } else {
                    message_text_h + 6.0
                };
                last_msg_tile_top = Some(tile_top);
                last_msg_tile_height = tile_h;
                last_msg_contact = contact;
                last_msg_parallel = message.parallel;
                teoz_pending_cursor = Some(teoz_cursor);
                forced_next_y = None;
            }
            for &fi in &open_fragments {
                let frag = &mut fragments[fi];
                frag.min_participant = Some(
                    frag.min_participant
                        .map_or(message.from.min(message.to), |v| {
                            v.min(message.from).min(message.to)
                        }),
                );
                frag.max_participant = Some(
                    frag.max_participant
                        .map_or(message.from.max(message.to), |v| {
                            v.max(message.from).max(message.to)
                        }),
                );
            }
        } else if kind == 1 {
            if teoz {
                for state in le_msg_arrow.iter_mut() {
                    *state = None;
                }
                for state in le_seen_act.iter_mut() {
                    *state = false;
                }
                for state in le_seen_deact.iter_mut() {
                    *state = false;
                }
            }
            let note = &notes[index];
            let note_line = note.line;
            let note_message_index = last_message_index.take();
            let target = &participants[note.target];
            let target_center = centers[note.target];
            let lifeline = target_center - target.width / 2.0 + (target.width / 2.0).floor();
            let text_w = note
                .lines
                .iter()
                .map(|line| text_width(metrics, line, "SansSerif", 13.0, false, false))
                .fold(0.0f64, f64::max);
            let width = creole_note_width_estimate(metrics, &note_texts[index], teoz);
            let height = note_heights[index];
            let note_preferred_h = note_preferred_heights[index];
            let self_extra = if last_msg_self { 13.0 } else { 0.0 };
            let is_right_note = note.position == "right";
            if teoz
                && note.parallel
                && !note.on_message
                && (is_right_note || note.position == "left")
                && let Some(msg_tile_top) = last_msg_tile_top
                && let Some(current_msg_y) = last_msg_y
            {
                let note_contact = note_preferred_h / 2.0;
                let msg_contact = last_msg_contact;
                let msg_zzz = last_msg_tile_height - msg_contact;
                let note_zzz = note_preferred_h - note_contact;
                let max_contact = msg_contact.max(note_contact);
                let (contact_delta, combined_h) = if last_msg_parallel {
                    (0.0, last_msg_tile_height.max(note_preferred_h))
                } else {
                    (
                        max_contact - note_contact,
                        max_contact + msg_zzz.max(note_zzz),
                    )
                };
                let tile_top = msg_tile_top + contact_delta;
                let top = tile_top + 5.0;
                let level_offset = active_stacks[note.target].len() as f64 * 5.0;
                let left = if is_right_note {
                    target_center + level_offset + 5.0
                } else {
                    target_center - level_offset - width - 5.0
                };
                note_boxes[index] = (left, top, width);
                for &fi in &open_fragments {
                    let frag = &mut fragments[fi];
                    frag.msg_min_x = Some(frag.msg_min_x.map_or(left, |v| v.min(left)));
                    frag.msg_max_x = Some(
                        frag.msg_max_x
                            .map_or(left + width + 5.0, |v| v.max(left + width + 5.0)),
                    );
                }
                let _ = current_msg_y;
                last_note_bottom = None;
                last_ref_bottom = None;
                forced_next_y = None;
                teoz_cursor = msg_tile_top + combined_h;
                if teoz_frag_depth == 0 {
                    teoz_block_max_h = teoz_block_max_h.max(combined_h);
                    if let Some(bs) = teoz_block_start {
                        teoz_cursor = bs + teoz_block_max_h;
                    }
                }
                teoz_pending_cursor = Some(teoz_cursor);
                if combined_h > last_msg_tile_height
                    && let (Some(msg_line), Some(msg_top)) = (last_msg_line, last_msg_tile_top)
                {
                    let new_y = msg_top + combined_h;
                    for ev_index in 0..activation_events.len() {
                        let ev_line = activation_events[ev_index].line;
                        if ev_line >= msg_line && ev_line < note_line {
                            life_tile_ys[ev_index] = new_y;
                        }
                    }
                }
                continue;
            }
            if note.on_message && last_msg_self && last_msg_y.is_some() {
                let layout_width = text_w + 31.0;
                let self_text_h = last_msg_text_lines.max(1) as f64 * message_text_h + 2.0;
                let self_starting_y = last_msg_y.unwrap() - self_text_h - 4.0;
                let self_preferred_h = self_text_h + 4.0 + 13.0 + 8.0;
                let push = (self_preferred_h.max(note_preferred_h) - note_preferred_h) / 2.0;
                let top = if teoz {
                    self_starting_y + 5.0
                } else {
                    self_starting_y + push + 5.0
                };
                let left = if is_right_note {
                    if teoz {
                        if last_msg_leftward {
                            target_center + 5.0
                        } else {
                            target_center + last_msg_preferred + 5.0
                        }
                    } else {
                        let base_right = target_center.trunc();
                        if last_msg_leftward {
                            base_right + 5.0
                        } else {
                            base_right + last_msg_preferred + 5.0
                        }
                    }
                } else if teoz {
                    let base = target_center - layout_width;
                    let starting_x = if last_msg_leftward {
                        base - last_msg_preferred
                    } else {
                        base
                    };
                    starting_x + 5.0
                } else {
                    let base = (target_center - layout_width).trunc();
                    let starting_x = if last_msg_leftward {
                        base - last_msg_preferred
                    } else {
                        base
                    };
                    starting_x + 5.0
                };
                note_boxes[index] = (left, top, width);
                notes[index].self_message = true;
                notes[index].self_leftward = last_msg_leftward;
                notes[index].self_preferred = last_msg_preferred;
                let starting_x = left - 5.0;
                for &fi in &open_fragments {
                    let frag = &mut fragments[fi];
                    let (min_x, max_x) = if is_right_note {
                        let min_x = if last_msg_leftward {
                            (target_center - last_msg_preferred).min(starting_x)
                        } else {
                            starting_x
                        };
                        (min_x, target_center + layout_width + 5.0)
                    } else {
                        (starting_x, starting_x + layout_width + last_msg_preferred)
                    };
                    frag.msg_min_x = Some(frag.msg_min_x.map_or(min_x, |v| v.min(min_x)));
                    frag.msg_max_x = Some(frag.msg_max_x.map_or(max_x, |v| v.max(max_x)));
                }
                last_ref_bottom = None;
                forced_next_y = None;
                if teoz {
                    if let Some(msg_tile_top) = last_msg_tile_top {
                        let combined_h = last_msg_tile_height.max(note_preferred_h);
                        teoz_cursor = msg_tile_top + combined_h;
                        teoz_pending_cursor = Some(teoz_cursor);
                        if combined_h > last_msg_tile_height
                            && let Some(msg_line) = last_msg_line
                        {
                            let new_y = msg_tile_top + combined_h;
                            for ev_index in 0..activation_events.len() {
                                let ev_line = activation_events[ev_index].line;
                                if ev_line >= msg_line && ev_line < note_line {
                                    life_tile_ys[ev_index] = new_y;
                                }
                            }
                        }
                    }
                }
                continue;
            }
            if note.on_message {
                let active_level = active_stacks[note.target].len();
                let mut look_ahead_level = active_level;
                if last_msg_y.is_some() {
                    for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                        if future_kind == 0 {
                            break;
                        }
                        if future_kind == 6 {
                            let future = &activation_events[future_index];
                            if future.participant == note.target && future.action == "activate" {
                                look_ahead_level = active_level + 1;
                                break;
                            }
                        }
                    }
                }
                let back_offset = if teoz {
                    message_text_h + 1.0
                } else {
                    message_spacing - 10.0 + last_msg_extra_height
                };
                let top = last_msg_y.unwrap_or(life_top) - back_offset;
                let left = if is_right_note {
                    if teoz {
                        target_center + look_ahead_level as f64 * 5.0 + 5.0
                    } else {
                        let base = (target_center + look_ahead_level as f64 * 5.0).trunc();
                        base + 5.0
                    }
                } else {
                    let layout_width = text_w + 31.0;
                    (target_center - layout_width).trunc() + 5.0
                };
                note_boxes[index] = (left, top, width);
                let arrow_ph = if last_msg_extra_height > 0.0 {
                    message_spacing + last_msg_extra_height
                } else {
                    2.0 * message_spacing - 10.0
                };
                if note_preferred_h > arrow_ph {
                    let push = note_preferred_h - arrow_ph - note_extra;
                    if push > 0.0 {
                        note_push_extra = note_push_extra.max(push);
                    }
                }
                if !teoz && let Some(message_index) = note_message_index {
                    let center_arrow_ph = message_spacing + last_msg_extra_height;
                    if note_preferred_h > center_arrow_ph {
                        let arrow_push = (note_preferred_h - center_arrow_ph) / 2.0 - note_extra;
                        if arrow_push > 0.0 {
                            line_ys[message_index] += arrow_push;
                            if let Some(y) = last_msg_y.as_mut() {
                                *y += arrow_push;
                            }
                        }
                    }
                }
                content_bottom = content_bottom.max(top + note_preferred_h - 13.0);
                if teoz {
                    last_note_bottom = Some(top + note_heights[index]);
                    if let Some(msg_tile_top) = last_msg_tile_top {
                        let combined_h = if note.parallel && !last_msg_parallel {
                            let note_contact = note_preferred_h / 2.0;
                            let msg_contact = last_msg_contact;
                            let max_contact = msg_contact.max(note_contact);
                            max_contact
                                + (last_msg_tile_height - msg_contact)
                                    .max(note_preferred_h - note_contact)
                        } else {
                            last_msg_tile_height.max(note_preferred_h)
                        };
                        teoz_cursor = msg_tile_top + combined_h;
                        if teoz_frag_depth == 0 {
                            teoz_block_max_h = teoz_block_max_h.max(combined_h);
                            if let Some(bs) = teoz_block_start {
                                teoz_cursor = bs + teoz_block_max_h;
                            }
                        }
                        teoz_pending_cursor = Some(teoz_cursor);
                        if combined_h > last_msg_tile_height
                            && let Some(msg_line) = last_msg_line
                        {
                            let new_y = msg_tile_top + combined_h;
                            for ev_index in 0..activation_events.len() {
                                let ev_line = activation_events[ev_index].line;
                                if ev_line >= msg_line && ev_line < note_line {
                                    life_tile_ys[ev_index] = new_y;
                                }
                            }
                        }
                    }
                }
                for &fi in &open_fragments {
                    let frag = &mut fragments[fi];
                    frag.msg_min_x = Some(frag.msg_min_x.map_or(left, |v| v.min(left)));
                    frag.msg_max_x = Some(
                        frag.msg_max_x
                            .map_or(left + width + 5.0, |v| v.max(left + width + 5.0)),
                    );
                }
                last_ref_bottom = None;
                forced_next_y = None;
                continue;
            }
            let teoz_note_level = active_stacks[note.target].len() as f64 * 5.0;
            let left = if teoz {
                match note.position.as_str() {
                    "left" => target_center - teoz_note_level - width - 5.0,
                    "right" => target_center + teoz_note_level + 5.0,
                    _ => target_center - width / 2.0,
                }
            } else {
                match note.position.as_str() {
                    "left" => (lifeline - 4.5).floor() - width.trunc(),
                    "right" => (lifeline + 4.5).round(),
                    _ => target_center.round() - (width / 2.0).round(),
                }
            };
            let top = if teoz {
                teoz_cursor + 5.0
            } else {
                last_msg_y.unwrap_or(life_top) + 13.0 + self_extra
            };
            note_boxes[index] = (left, top, width);
            for &fi in &open_fragments {
                let frag = &mut fragments[fi];
                frag.msg_min_x = Some(frag.msg_min_x.map_or(left, |v| v.min(left)));
                frag.msg_max_x = Some(
                    frag.msg_max_x
                        .map_or(left + width + 5.0, |v| v.max(left + width + 5.0)),
                );
            }
            if teoz {
                let tile_top = top - 5.0;
                teoz_cursor = tile_top + note_preferred_h;
                teoz_pending_cursor = Some(teoz_cursor);
                last_note_bottom = None;
            } else {
                last_note_bottom = Some(top + height);
                content_bottom = top + height;
            }
            last_ref_bottom = None;
            forced_next_y = None;
        } else if kind == 2 {
            let self_extra = if last_msg_self { 13.0 } else { 0.0 };
            let top = last_msg_y.unwrap_or(life_top) + 8.0 + self_extra;
            ref_tops[index] = top;
            let bottom = top + ref_height;
            last_ref_bottom = Some(bottom);
            last_note_bottom = None;
            forced_next_y = None;
            content_bottom = bottom;
        } else if kind == 3 {
            if teoz {
                let mut handled_parallel = false;
                if fragments[index].parallel {
                    if let Some(bs_y) = teoz_block_start {
                        let prev_effective = (teoz_block_max_h - 14.0).max(0.0);
                        let max_contact = teoz_msg_block_contact;
                        let frag_y = bs_y + max_contact;
                        fragments[index].top = frag_y;
                        open_fragments.push(index);
                        teoz_parallel_frag = Some((bs_y, prev_effective, 1, index));
                        teoz_frag_depth += 1;
                        teoz_cursor = frag_y + message_text_h + 12.0;
                        teoz_pending_cursor = Some(teoz_cursor);
                        forced_next_y = None;
                        handled_parallel = true;
                    }
                }
                if !handled_parallel {
                    teoz_cursor += 4.0;
                    fragments[index].top = teoz_cursor;
                    open_fragments.push(index);
                    teoz_frag_depth += 1;
                    if let Some((base_y, prev_h, depth, outer)) = teoz_parallel_frag {
                        teoz_parallel_frag = Some((base_y, prev_h, depth + 1, outer));
                    }
                    teoz_cursor += message_text_h + 12.0;
                    teoz_pending_cursor = Some(teoz_cursor);
                    forced_next_y = None;
                }
            } else {
                let base_y = forced_next_y.take().unwrap_or_else(|| {
                    sequence_default_next_y(
                        first_message,
                        life_top,
                        message_text_h,
                        last_msg_advance_y.or(last_msg_y),
                        last_msg_lines,
                        last_msg_self,
                        last_note_bottom,
                        last_ref_bottom,
                        note_extra,
                        last_msg_extra,
                    )
                });
                let frag_y = base_y - frag_y_backoff;
                let frag = &mut fragments[index];
                frag.top = frag_y;
                open_fragments.push(index);
                forced_next_y = Some(frag_y + frag_after_header);
            }
        } else if kind == 4 {
            let frag_index = index / 1000;
            let sep_index = index % 1000;
            if teoz {
                let sep_y = teoz_cursor;
                fragments[frag_index].separator_ys[sep_index] = sep_y;
                teoz_cursor += frag_line_h11 + 18.0;
                teoz_pending_cursor = Some(teoz_cursor);
                forced_next_y = None;
            } else {
                let base_y = forced_next_y.take().unwrap_or_else(|| {
                    sequence_default_next_y(
                        first_message,
                        life_top,
                        message_text_h,
                        last_msg_advance_y.or(last_msg_y),
                        last_msg_lines,
                        last_msg_self,
                        last_note_bottom,
                        last_ref_bottom,
                        note_extra,
                        last_msg_extra,
                    )
                });
                let sep_y = base_y - frag_sep_backoff;
                fragments[frag_index].separator_ys[sep_index] = sep_y;
                forced_next_y = Some(sep_y + frag_after_sep);
            }
        } else if kind == 5 {
            if teoz {
                let fi = open_fragments.pop().unwrap_or(index);
                let frag_bottom = teoz_cursor;
                let top = fragments[fi].top;
                fragments[fi].height = frag_bottom - top;
                let end_tile_y = frag_bottom + 10.0;
                teoz_cursor = end_tile_y + 4.0;
                teoz_frag_depth = teoz_frag_depth.saturating_sub(1);
                if let Some((base_y, prev_h, depth, outer)) = teoz_parallel_frag {
                    if depth > 1 {
                        teoz_parallel_frag = Some((base_y, prev_h, depth - 1, outer));
                    } else {
                        teoz_parallel_frag = None;
                        let this_effective = frag_bottom - base_y;
                        let max_h = prev_h.max(this_effective);
                        let end_y = base_y + max_h + 10.0;
                        let outer_frag = outer;
                        fragments[outer_frag].height = (base_y + max_h) - fragments[outer_frag].top;
                        teoz_cursor = end_y + 4.0;
                        teoz_block_start = Some(base_y);
                        teoz_block_max_h = max_h + 10.0;
                        teoz_block_from_fragment = true;
                    }
                } else if teoz_frag_depth == 0 {
                    teoz_block_start = Some(top);
                    teoz_block_max_h = fragments[fi].height + 14.0;
                    teoz_block_from_fragment = true;
                    teoz_frag_shift_block = Some((
                        top,
                        teoz_block_max_h,
                        fragments[fi].start_line,
                        fragments[fi].end_line,
                    ));
                }
                teoz_pending_cursor = Some(teoz_cursor);
                forced_next_y = None;
            } else {
                let base_y = forced_next_y.take().unwrap_or_else(|| {
                    sequence_default_next_y(
                        first_message,
                        life_top,
                        message_text_h,
                        last_msg_advance_y.or(last_msg_y),
                        if last_msg_self { 1 } else { last_msg_lines },
                        last_msg_self,
                        last_note_bottom,
                        last_ref_bottom,
                        note_extra,
                        last_msg_extra,
                    )
                });
                let end_y = base_y - frag_end_backoff;
                let fi = open_fragments.pop().unwrap_or(index);
                fragments[fi].height = end_y - fragments[fi].top;
                forced_next_y = Some(end_y + frag_after_end);
                content_bottom = end_y - 1.0;
            }
        } else if kind == 7 {
            if teoz {
                let tile_top = teoz_cursor;
                dividers[index].top = tile_top;
                dividers[index].height = 28.0;
                teoz_cursor = tile_top + 28.0;
                teoz_pending_cursor = Some(teoz_cursor);
                last_note_bottom = None;
                last_ref_bottom = None;
                forced_next_y = None;
                last_msg_y = None;
                last_msg_advance_y = None;
                last_msg_lines = 0;
                last_msg_self = false;
                last_msg_extra = 0.0;
                for state in le_msg_arrow.iter_mut() {
                    *state = None;
                }
                for state in le_seen_act.iter_mut() {
                    *state = false;
                }
                for state in le_seen_deact.iter_mut() {
                    *state = false;
                }
                content_bottom = content_bottom.max(teoz_cursor);
            }
        } else {
            let event = &activation_events[index];
            if teoz {
                life_tile_ys[index] = teoz_cursor;
            }
            if event.action == "create" {
                pending_create = Some(event.participant);
            } else if event.action == "destroy" {
                let inline_destroy = messages.iter().any(|m| m.line == event.line);
                let destroy_y = if teoz {
                    last_step_y
                } else if last_msg_self_participant == Some(event.participant) {
                    last_self_return_y
                        .take()
                        .unwrap_or(last_msg_y.unwrap_or(life_top))
                } else {
                    last_msg_y.unwrap_or(life_top)
                };
                let _ = inline_destroy;
                destroy_marks.push((event.participant, destroy_y));
                if teoz {
                    if let Some(stack) = active_stacks.get_mut(event.participant) {
                        while let Some((top, _y_addstep, level, color)) = stack.pop() {
                            activation_bars.push(SequenceActivationBar {
                                participant: event.participant,
                                y_start: top,
                                y_end: destroy_y,
                                level,
                                color,
                            });
                        }
                    }
                } else if let Some((top, _y_addstep, level, color)) =
                    active_stacks[event.participant].pop()
                {
                    let end = (destroy_y - 7.0).max(top + 13.0);
                    activation_bars.push(SequenceActivationBar {
                        participant: event.participant,
                        y_start: top,
                        y_end: end,
                        level,
                        color,
                    });
                }
                if !teoz {
                    forced_next_y = Some(destroy_y + message_text_h + 14.0);
                    last_msg_y = None;
                    last_msg_advance_y = None;
                    last_msg_lines = 0;
                    last_msg_self = false;
                    last_msg_self_participant = None;
                    last_msg_extra = 0.0;
                    last_note_bottom = None;
                    last_ref_bottom = None;
                }
            } else if event.action == "activate" {
                let is_inline = messages.iter().any(|m| m.line == event.line);
                let claimed = if teoz {
                    claims_activate[event.participant].take()
                } else {
                    None
                };
                if teoz {
                    let use_tile_y = le_seen_deact[event.participant]
                        || (le_msg_arrow[event.participant].is_none() && claimed.is_none());
                    let tile_y = teoz_cursor;
                    let top = if let Some(claim_y) = claimed {
                        claim_y
                    } else if is_inline {
                        if use_tile_y {
                            tile_y
                        } else {
                            last_step_y_self_end.unwrap_or(last_step_y)
                        }
                    } else if use_tile_y {
                        tile_y
                    } else if let Some(arrow_y) = le_msg_arrow[event.participant] {
                        arrow_y
                    } else {
                        tile_y
                    };
                    le_seen_act[event.participant] = true;
                    let y_addstep = last_msg_bottom_y;
                    let level = active_stacks[event.participant].len() + 1;
                    active_stacks[event.participant].push((
                        top,
                        y_addstep,
                        level,
                        event.color.clone(),
                    ));
                } else {
                    let top = if last_msg_self_participant == Some(event.participant) {
                        last_self_return_y
                            .take()
                            .unwrap_or(last_msg_y.unwrap_or(life_top))
                    } else if let Some(message_y) = last_msg_y {
                        if last_msg_self {
                            message_y + 8.0
                        } else {
                            message_y
                        }
                    } else {
                        life_top + 10.0
                    };
                    let level = active_stacks[event.participant].len() + 1;
                    active_stacks[event.participant].push((top, 0.0, level, event.color.clone()));
                }
            } else if event.action == "deactivate"
                && let Some((top, y_start_addstep, level, color)) =
                    active_stacks[event.participant].pop()
            {
                if teoz {
                    let deact_inline = messages.iter().any(|m| m.line == event.line);
                    let use_tile_y =
                        le_seen_act[event.participant] || le_msg_arrow[event.participant].is_none();
                    le_seen_deact[event.participant] = true;
                    let deact_tile_y = teoz_cursor;
                    let mut end = if use_tile_y {
                        deact_tile_y + 5.0
                    } else {
                        le_msg_arrow[event.participant].unwrap_or(last_step_y)
                    };
                    if (end - top).abs() < 0.001 {
                        if deact_inline {
                            let tile_y = deact_tile_y;
                            end = tile_y;
                            if (end - top).abs() < 0.001 {
                                end = top + 13.0;
                            } else {
                                end += 5.0;
                            }
                        } else if last_msg_bottom_y > top + 0.001 {
                            end = last_msg_bottom_y;
                            if (last_msg_bottom_y - y_start_addstep).abs() < 0.001 {
                                end += 5.0;
                            }
                        }
                    }
                    activation_bars.push(SequenceActivationBar {
                        participant: event.participant,
                        y_start: top,
                        y_end: end,
                        level,
                        color,
                    });
                } else {
                    let mut end = last_msg_y.unwrap_or(top);
                    if last_msg_self_participant == Some(event.participant)
                        && last_msg_self_deactivate
                    {
                        end += 1.0;
                    }
                    let inline_deactivate = messages.iter().any(|m| m.line == event.line);
                    let min_height = if inline_deactivate { 19.0 } else { 13.0 };
                    end = end.max(top + min_height);
                    activation_bars.push(SequenceActivationBar {
                        participant: event.participant,
                        y_start: top,
                        y_end: end,
                        level,
                        color,
                    });
                }
            } else if event.action == "deactivate" && teoz {
                le_seen_deact[event.participant] = true;
            }
        }
    }
    if teoz {
        activation_bars.clear();
        destroy_marks.clear();
        let mut inside_tile_parallel = vec![false; activation_events.len()];
        {
            let mut last_msg_seen = false;
            let mut inline_indices: Vec<usize> = Vec::new();
            for &(_, kind, index) in &events {
                match kind {
                    0 => {
                        if messages[index].parallel {
                            for &act_index in &inline_indices {
                                inside_tile_parallel[act_index] = true;
                            }
                        }
                        inline_indices.clear();
                        last_msg_seen = true;
                    }
                    6 => {
                        if last_msg_seen {
                            inline_indices.push(index);
                        }
                    }
                    _ => {
                        last_msg_seen = false;
                        inline_indices.clear();
                    }
                }
            }
        }
        let mut scope_msg_arrow: Vec<Option<f64>> = vec![None; count];
        let mut scope_seen_act = vec![false; count];
        let mut scope_seen_deact = vec![false; count];
        let mut post_claims: Vec<Option<f64>> = vec![None; count];
        let mut stacks: Vec<Vec<(f64, f64, usize, Option<String>)>> = vec![Vec::new(); count];
        let mut post_last_step_y = life_top + 8.0;
        let mut post_last_msg_bottom_y = life_top + 8.0;
        let mut post_last_self_end: Option<f64> = None;
        let mut new_bars: Vec<SequenceActivationBar> = Vec::new();
        let mut new_destroys: Vec<(usize, f64)> = Vec::new();
        for (event_pos, &(_, kind, index)) in events.iter().enumerate() {
            if kind == 0 {
                let message = &messages[index];
                let arrow_y = line_ys[index];
                post_last_step_y = arrow_y;
                post_last_msg_bottom_y = message_bottom_ys[index];
                post_last_self_end = message_self_end_ys[index];
                for slot in scope_msg_arrow.iter_mut() {
                    *slot = None;
                }
                for slot in scope_seen_act.iter_mut() {
                    *slot = false;
                }
                for slot in scope_seen_deact.iter_mut() {
                    *slot = false;
                }
                scope_msg_arrow[message.from] = Some(arrow_y);
                if message.from != message.to {
                    scope_msg_arrow[message.to] = Some(arrow_y);
                }
                for check_participant in [message.from, message.to] {
                    let mut found = false;
                    for &(_, future_kind, future_index) in &events[event_pos + 1..] {
                        if future_kind == 0 {
                            break;
                        }
                        if future_kind == 6 {
                            let future = &activation_events[future_index];
                            if future.action == "activate"
                                && future.participant == check_participant
                                && future.line != message.line
                            {
                                found = true;
                                break;
                            }
                        }
                    }
                    if found {
                        post_claims[check_participant] = Some(post_last_step_y);
                    }
                }
            } else if kind == 1 {
                for slot in scope_msg_arrow.iter_mut() {
                    *slot = None;
                }
                for slot in scope_seen_act.iter_mut() {
                    *slot = false;
                }
                for slot in scope_seen_deact.iter_mut() {
                    *slot = false;
                }
            } else if kind == 6 {
                let event = &activation_events[index];
                let tile_y = life_tile_ys[index];
                let inline = messages.iter().any(|m| m.line == event.line);
                if event.action == "activate" {
                    let claimed = post_claims[event.participant].take();
                    let msg_arrow = scope_msg_arrow[event.participant];
                    let use_tile_y = scope_seen_deact[event.participant]
                        || (msg_arrow.is_none() && claimed.is_none());
                    let top = if let Some(claim_y) = claimed {
                        claim_y
                    } else if inline {
                        if use_tile_y {
                            tile_y
                        } else {
                            post_last_self_end.unwrap_or(post_last_step_y)
                        }
                    } else if use_tile_y {
                        tile_y
                    } else if let Some(arrow_y) = msg_arrow {
                        arrow_y
                    } else {
                        tile_y
                    };
                    scope_seen_act[event.participant] = true;
                    let y_addstep = if inside_tile_parallel[index] {
                        post_last_step_y
                    } else {
                        post_last_msg_bottom_y
                    };
                    let level = stacks[event.participant].len() + 1;
                    stacks[event.participant].push((top, y_addstep, level, event.color.clone()));
                } else if event.action == "deactivate" {
                    let msg_arrow = scope_msg_arrow[event.participant];
                    let use_tile_y = scope_seen_act[event.participant] || msg_arrow.is_none();
                    scope_seen_deact[event.participant] = true;
                    if let Some((top, y_addstep, level, color)) = stacks[event.participant].pop() {
                        let mut end = if use_tile_y {
                            tile_y + 5.0
                        } else {
                            msg_arrow.unwrap_or(post_last_step_y)
                        };
                        if (end - top).abs() < 0.001 {
                            if inline {
                                end = tile_y;
                                if (end - top).abs() < 0.001 {
                                    end = top + 13.0;
                                } else {
                                    end += 5.0;
                                }
                            } else if post_last_msg_bottom_y > top + 0.001 {
                                end = post_last_msg_bottom_y;
                                if (post_last_msg_bottom_y - y_addstep).abs() < 0.001 {
                                    end += 5.0;
                                }
                            }
                        }
                        new_bars.push(SequenceActivationBar {
                            participant: event.participant,
                            y_start: top,
                            y_end: end,
                            level,
                            color,
                        });
                    }
                } else if event.action == "destroy" {
                    let ty = post_last_step_y;
                    new_destroys.push((event.participant, ty));
                    if let Some(stack) = stacks.get_mut(event.participant) {
                        while let Some((top, _y_addstep, level, color)) = stack.pop() {
                            new_bars.push(SequenceActivationBar {
                                participant: event.participant,
                                y_start: top,
                                y_end: ty,
                                level,
                                color,
                            });
                        }
                    }
                }
            }
        }
        let open_end_base = content_bottom + 18.0;
        for (participant, stack) in stacks.iter_mut().enumerate() {
            for (top, _y_addstep, level, color) in stack.iter() {
                let y_end = (*top + 18.0).max(open_end_base).max(*top);
                new_bars.push(SequenceActivationBar {
                    participant,
                    y_start: *top,
                    y_end,
                    level: *level,
                    color: color.clone(),
                });
            }
        }
        activation_bars = new_bars;
        destroy_marks = new_destroys;
        activation_bars.sort_by(|a, b| {
            a.participant
                .cmp(&b.participant)
                .then(a.level.cmp(&b.level))
                .then(
                    a.y_start
                        .partial_cmp(&b.y_start)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
    } else {
        for (participant, stack) in active_stacks.iter_mut().enumerate() {
            for (top, _y_addstep, level, color) in stack.iter() {
                let open_end = content_bottom + 9.0;
                activation_bars.push(SequenceActivationBar {
                    participant,
                    y_start: *top,
                    y_end: open_end.max(*top),
                    level: *level,
                    color: color.clone(),
                });
            }
            stack.clear();
        }
    }
    let fragment_depths: Vec<usize> = fragments
        .iter()
        .map(|fragment| {
            let mut depth = 0usize;
            let mut parent = fragment.parent.as_deref();
            while let Some(parent_id) = parent {
                depth += 1;
                parent = fragments
                    .iter()
                    .find(|candidate| candidate.id == parent_id)
                    .and_then(|candidate| candidate.parent.as_deref());
            }
            depth
        })
        .collect();
    let max_fragment_depth = fragment_depths.iter().copied().max().unwrap_or(0) + 1;
    if teoz {
        let mut frag_index_by_id: BTreeMap<&str, usize> = BTreeMap::new();
        for (index, fragment) in fragments.iter().enumerate() {
            frag_index_by_id.insert(fragment.id.as_str(), index);
        }
        let mut child_fragments: Vec<Vec<usize>> = vec![Vec::new(); fragments.len()];
        for (index, fragment) in fragments.iter().enumerate() {
            if let Some(parent_idx) = fragment
                .parent
                .as_deref()
                .and_then(|parent| frag_index_by_id.get(parent))
                .copied()
            {
                child_fragments[parent_idx].push(index);
            }
        }
        let mut direct_messages: Vec<Vec<usize>> = vec![Vec::new(); fragments.len()];
        for (mi, message) in messages.iter().enumerate() {
            let mut best: Option<usize> = None;
            let mut best_span = i64::MAX;
            for (fi, fragment) in fragments.iter().enumerate() {
                if fragment.start_line < message.line && message.line < fragment.end_line {
                    let span = fragment.end_line - fragment.start_line;
                    if span < best_span {
                        best_span = span;
                        best = Some(fi);
                    }
                }
            }
            if let Some(fi) = best {
                direct_messages[fi].push(mi);
            }
        }
        let mut direct_notes: Vec<Vec<usize>> = vec![Vec::new(); fragments.len()];
        for (ni, note) in notes.iter().enumerate() {
            let mut best: Option<usize> = None;
            let mut best_span = i64::MAX;
            for (fi, fragment) in fragments.iter().enumerate() {
                if fragment.start_line < note.line && note.line < fragment.end_line {
                    let span = fragment.end_line - fragment.start_line;
                    if span < best_span {
                        best_span = span;
                        best = Some(fi);
                    }
                }
            }
            if let Some(fi) = best {
                direct_notes[fi].push(ni);
            }
        }
        let mut life_event_levels = vec![0usize; count];
        let mut life_events: Vec<(i64, usize, usize)> = Vec::new();
        for event in &activation_events {
            match event.action.as_str() {
                "activate" => {
                    life_event_levels[event.participant] += 1;
                    life_events.push((
                        event.line,
                        event.participant,
                        life_event_levels[event.participant],
                    ));
                }
                "deactivate" | "destroy" => {
                    life_event_levels[event.participant] =
                        life_event_levels[event.participant].saturating_sub(1);
                    life_events.push((
                        event.line,
                        event.participant,
                        life_event_levels[event.participant],
                    ));
                }
                _ => {}
            }
        }
        let mut extents = vec![(0.0, 0.0); fragments.len()];
        for index in 0..fragments.len() {
            extents[index] = teoz_fragment_extent(
                index,
                &fragments,
                &child_fragments,
                &direct_messages,
                &direct_notes,
                &life_events,
                &messages,
                &notes,
                &centers,
                metrics,
                &font_family,
                message_font_size,
            );
        }
        for (index, fragment) in fragments.iter_mut().enumerate() {
            let (fmin, fmax) = extents[index];
            let header_w =
                teoz_fragment_header_width(metrics, fragment, &font_family, message_font_size);
            let effective_max = fmax.max(fmin + header_w + 16.0);
            fragment.left = fmin;
            fragment.width = effective_max - fmin;
        }
    } else {
        for (index, fragment) in fragments.iter_mut().enumerate() {
            let pad = 10.0 * (max_fragment_depth.saturating_sub(fragment_depths[index])) as f64;
            let (lo, hi) = match (fragment.min_participant, fragment.max_participant) {
                (Some(lo), Some(hi)) => (lo, hi),
                _ => (0, participants.len().saturating_sub(1)),
            };
            let mut left = centers[lo] - participants[lo].width / 2.0 - pad;
            let mut right = centers[hi] + participants[hi].width / 2.0 + pad;
            if let Some(min_x) = fragment.msg_min_x {
                left = left.min(min_x - 5.0);
            }
            if let Some(max_x) = fragment.msg_max_x {
                right = right.max(max_x + 5.0);
            }
            let label_min_w = if fragment.kind == "group" {
                let tab_text = if fragment.guard.is_empty() {
                    fragment.kind.clone()
                } else {
                    fragment.guard.clone()
                };
                text_width(metrics, &tab_text, "SansSerif", 13.0, true, false) + 50.0
            } else {
                let kind_w = text_width(metrics, &fragment.kind, "SansSerif", 13.0, true, false);
                let mut min_w = kind_w + 50.0;
                if !fragment.guard.is_empty() {
                    let guard_text = format!("[{}]", fragment.guard);
                    let guard_w = text_width(metrics, &guard_text, "SansSerif", 11.0, true, false);
                    min_w = min_w.max(kind_w + 45.0 + 15.0 + guard_w + 5.0);
                }
                min_w
            };
            fragment.left = left;
            fragment.width = (right - left).max(label_min_w);
        }
    }
    let fragment_first_msg: Vec<Option<usize>> = if teoz {
        fragments
            .iter()
            .map(|fragment| {
                messages.iter().position(|message| {
                    fragment.start_line < message.line && message.line < fragment.end_line
                })
            })
            .collect()
    } else {
        vec![None; fragments.len()]
    };
    let mut drawn_fragments = vec![false; fragments.len()];
    let footer_top = if teoz {
        (teoz_cursor + 10.0).max(if messages.is_empty() {
            0.0
        } else {
            content_bottom + 18.0
        })
    } else if messages.is_empty() {
        life_top + 19.0
    } else {
        content_bottom + 17.0
    };
    let mut max_right = 0.0f64;
    for (index, participant) in participants.iter().enumerate() {
        match participant.kind.as_str() {
            "actor" | "boundary" | "control" | "entity" | "database" | "queue" => {}
            _ => max_right = max_right.max(centers[index] + participant.width / 2.0),
        }
    }
    for message in &messages {
        if message.from == message.to && message.gate.is_none() {
            if message.leftward {
                max_right = max_right.max(centers[message.from]);
            } else {
                max_right = max_right.max(centers[message.from] + 43.0);
            }
        }
    }
    for reference in &refs {
        let hi = reference.targets.iter().copied().max().unwrap_or(0);
        max_right = max_right.max(centers[hi] + participants[hi].width / 2.0 + 3.0);
    }
    for fragment in &fragments {
        let separator_extra = if fragment.separators.is_empty() {
            0.0
        } else {
            1.0
        };
        max_right = max_right.max(fragment.left + fragment.width + separator_extra);
    }
    let min_note_left = note_boxes
        .iter()
        .enumerate()
        .map(|(index, (left, _, _))| {
            let note = &notes[index];
            if note.self_message && note.position != "right" {
                let text_w = note
                    .lines
                    .iter()
                    .map(|line| text_width(metrics, line, "SansSerif", 13.0, false, false))
                    .fold(0.0f64, f64::max);
                let layout_width = (text_w + 21.0).trunc() + 10.0;
                let center = centers[note.target];
                let raw_left = if note.self_leftward {
                    center - layout_width - note.self_preferred + 5.0
                } else {
                    center - layout_width + 5.0
                };
                raw_left.min(*left)
            } else if teoz && note.position != "right" {
                *left - 5.0
            } else {
                *left
            }
        })
        .fold(f64::INFINITY, f64::min);
    let min_fragment_left = fragments
        .iter()
        .map(|fragment| fragment.left)
        .fold(f64::INFINITY, f64::min);
    let min_self_left = messages
        .iter()
        .enumerate()
        .filter(|(_, message)| message.from == message.to && message.leftward)
        .map(|(index, message)| {
            let preferred = sequence_self_preferred_width(
                metrics,
                &message.lines,
                &font_family,
                message_font_size,
            );
            message_from_x[index] - preferred
        })
        .fold(f64::INFINITY, f64::min);
    let mut x_shift = 0.0f64;
    if min_note_left.is_finite() {
        x_shift = x_shift.max(5.0 - min_note_left);
    }
    if min_fragment_left.is_finite() {
        let fragment_margin = if teoz { 8.0 } else { 10.0 };
        x_shift = x_shift.max(fragment_margin - min_fragment_left);
    }
    if min_self_left.is_finite() {
        x_shift = x_shift.max(5.0 - min_self_left);
    }
    let mut path_right = 0.0f64;
    let mut path_bottom = 0.0f64;
    for (index, participant) in participants.iter().enumerate() {
        let center = centers[index];
        let max_line_w = participant
            .lines
            .iter()
            .map(|line| {
                text_width(
                    metrics,
                    line,
                    &font_family,
                    participant_font_size,
                    false,
                    false,
                )
            })
            .fold(0.0_f64, f64::max);
        let text_raw_right = center + max_line_w / 2.0 - 2.0;
        match participant.kind.as_str() {
            "actor" => {
                path_right = path_right.max(center + 14.0).max(text_raw_right);
                path_bottom = path_bottom.max(footer_top + participant_text_h + 59.5);
            }
            "boundary" => {
                path_right = path_right.max(center + 20.5).max(text_raw_right);
            }
            "control" | "entity" => {
                path_right = path_right.max(center + 16.0).max(text_raw_right);
            }
            "database" => {
                path_right = path_right.max(center + 19.0).max(text_raw_right);
                path_bottom = path_bottom.max(footer_top + participant_text_h + 47.0);
            }
            "queue" => {
                path_right = path_right.max(center + participant.width / 2.0 + 1.0);
                path_bottom = path_bottom.max(footer_top + participant_text_h + 11.0);
            }
            _ => {}
        }
    }
    max_right = max_right.max(path_right);
    let footer_bottom = if hide_footbox {
        path_bottom.max(if teoz {
            footer_top
        } else {
            footer_top + head_h
        })
    } else {
        (footer_top + head_h).max(path_bottom)
    };
    let footer_bottom = if hide_footbox && teoz {
        footer_bottom + 1.0
    } else {
        footer_bottom
    };
    let mut note_right = 0.0f64;
    let mut note_extent_right = 0.0f64;
    for (index, (left, _, width)) in note_boxes.iter().enumerate() {
        let note = &notes[index];
        if teoz && note.position == "left" {
            continue;
        }
        let drawn_width = width.trunc();
        note_right = note_right.max(left + drawn_width);
        let extent_width = if teoz { width + 5.0 } else { *width };
        note_extent_right = note_extent_right.max(left + extent_width);
    }
    let note_margin = if teoz { 6.0 } else { 7.0 };
    let mut canvas_w = (max_right + x_shift + 5.0)
        .max(note_right + x_shift + note_margin)
        .ceil()
        .max(10.0);
    let divider_right = max_right.max(note_extent_right) + x_shift;
    if teoz && !dividers.is_empty() {
        let divider_canvas = (divider_right + 7.0).floor().max(10.0);
        canvas_w = canvas_w.max(divider_canvas);
    }
    let canvas_h = (footer_bottom + 5.0).ceil().max(10.0);
    for center in centers.iter_mut() {
        *center += x_shift;
    }
    for value in message_from_x.iter_mut() {
        *value += x_shift;
    }
    for value in message_to_x.iter_mut() {
        *value += x_shift;
    }
    for value in self_from
        .iter_mut()
        .chain(self_to.iter_mut())
        .chain(self_return.iter_mut())
        .flatten()
    {
        *value += x_shift;
    }
    for (left, _, _) in note_boxes.iter_mut() {
        *left += x_shift;
    }
    for fragment in &mut fragments {
        fragment.left += x_shift;
    }
    for (index, note) in notes.iter().enumerate() {
        if !note.self_message {
            continue;
        }
        let target_center = centers[note.target];
        let text_w = note
            .lines
            .iter()
            .map(|line| text_width(metrics, line, "SansSerif", 13.0, false, false))
            .fold(0.0f64, f64::max);
        let layout_width = text_w + 31.0;
        let new_left = if note.position == "right" {
            if teoz {
                if note.self_leftward {
                    target_center + 5.0
                } else {
                    target_center + note.self_preferred + 5.0
                }
            } else if note.self_leftward {
                target_center.trunc() + 5.0
            } else {
                target_center.trunc() + note.self_preferred + 5.0
            }
        } else if teoz {
            let base = target_center - layout_width;
            let starting_x = if note.self_leftward {
                base - note.self_preferred
            } else {
                base
            };
            starting_x + 5.0
        } else {
            let base = (target_center - layout_width).trunc();
            let starting_x = if note.self_leftward {
                base - note.self_preferred
            } else {
                base
            };
            starting_x + 5.0
        };
        note_boxes[index].0 = new_left;
        let starting_x = new_left - 5.0;
        let note_top = note_boxes[index].1;
        for fragment in &mut fragments {
            if fragment.top <= note_top && note_top <= fragment.top + fragment.height {
                let (min_x, max_x) = if note.position == "right" {
                    let min_x = if note.self_leftward {
                        (target_center - note.self_preferred).min(starting_x)
                    } else {
                        starting_x
                    };
                    (min_x, target_center + layout_width + 5.0)
                } else {
                    (starting_x, starting_x + layout_width + note.self_preferred)
                };
                let frag_min = min_x - 5.0;
                let frag_max = max_x + 5.0;
                if frag_min < fragment.left {
                    let expand = fragment.left - frag_min;
                    fragment.left = frag_min;
                    fragment.width += expand;
                }
                let frag_right = fragment.left + fragment.width;
                if frag_max > frag_right {
                    fragment.width = frag_max - fragment.left;
                }
            }
        }
    }

    if !teoz {
        for (index, bar) in activation_bars.iter().enumerate() {
            let x = centers[bar.participant] - 5.0 + (bar.level.saturating_sub(1)) as f64 * 5.0;
            let fill = bar
                .color
                .as_deref()
                .map(|color| resolve_plantuml_color_token(color, PLANTUML_PROFILE_ACTIVATION))
                .unwrap_or_else(|| PLANTUML_PROFILE_ACTIVATION.to_string());
            rounded_rect(
                builder,
                format!("sequence-activation:{index}"),
                x,
                bar.y_start,
                10.0,
                (bar.y_end - bar.y_start).max(0.0),
                0.0,
                0.0,
                &fill,
                PLANTUML_PROFILE_INK,
                1.0,
            );
        }
    }

    if !teoz {
        for (index, fragment) in fragments.iter().enumerate() {
            let mut frame = BTreeMap::new();
            frame.insert("shape".to_string(), Attr::str("rect"));
            frame.insert("x".to_string(), Attr::float(fragment.left));
            frame.insert("y".to_string(), Attr::float(fragment.top));
            frame.insert("width".to_string(), Attr::float(fragment.width));
            frame.insert("height".to_string(), Attr::float(fragment.height));
            builder.shape_geometry_styled(
                format!("sequence-fragment-bg:{index}"),
                frame,
                "none",
                PLANTUML_PROFILE_BLACK,
                1.5,
                &[],
            );
        }
    }
    for (index, fragment) in fragments.iter().enumerate() {
        if let Some(color) = fragment.color.as_deref() {
            let fill = resolve_plantuml_color_token(color, PLANTUML_PROFILE_GROUP);
            let mut bg = BTreeMap::new();
            bg.insert("shape".to_string(), Attr::str("rect"));
            bg.insert("x".to_string(), Attr::float(fragment.left));
            bg.insert("y".to_string(), Attr::float(fragment.top));
            bg.insert("width".to_string(), Attr::float(fragment.width));
            bg.insert("height".to_string(), Attr::float(fragment.height));
            builder.shape_geometry_styled(
                format!("sequence-fragment-color:{index}"),
                bg,
                &fill,
                &fill,
                1.0,
                &[],
            );
        }
    }
    for (index, participant) in participants.iter().enumerate() {
        let left = centers[index] - participant.width / 2.0;
        let life_x = if teoz {
            centers[index]
        } else {
            left + (participant.width / 2.0).floor()
        };
        let life_start = created_at[index].map_or(life_top, |(_, start)| start);
        let mut geometry = BTreeMap::new();
        geometry.insert("shape".to_string(), Attr::str("line"));
        geometry.insert(
            "points".to_string(),
            points_attr(&[
                (life_x, life_start),
                (life_x, if teoz { footer_top } else { footer_top + 1.0 }),
            ]),
        );
        builder.shape_geometry_styled(
            format!("sequence-lifeline:{index}"),
            geometry,
            "none",
            &lifeline_color,
            0.5,
            &[("dash", "5,5")],
        );
    }
    if teoz {
        for (index, bar) in activation_bars.iter().enumerate() {
            let x = centers[bar.participant] - 5.0 + (bar.level.saturating_sub(1)) as f64 * 5.0;
            let fill = bar
                .color
                .as_deref()
                .map(|color| resolve_plantuml_color_token(color, PLANTUML_PROFILE_ACTIVATION))
                .unwrap_or_else(|| PLANTUML_PROFILE_ACTIVATION.to_string());
            rounded_rect(
                builder,
                format!("sequence-activation-front:{index}"),
                x,
                bar.y_start,
                10.0,
                (bar.y_end - bar.y_start).max(0.0),
                0.0,
                0.0,
                &fill,
                PLANTUML_PROFILE_INK,
                1.0,
            );
        }
    }
    for (index, participant) in participants.iter().enumerate() {
        let head_y = created_at[index]
            .map(|(head_y, _)| head_y)
            .unwrap_or(head_top + (head_h - participant.height));
        for (suffix, top, is_head) in [("head", head_y, true), ("tail", footer_top, false)] {
            if suffix == "tail" && hide_footbox {
                continue;
            }
            draw_sequence_participant_at(
                builder,
                suffix,
                index,
                centers[index],
                participant,
                top,
                is_head || teoz,
                metrics,
                &font_family,
                &svg_font_family,
                participant_font_size,
                participant_ascent,
                participant_text_h,
            );
        }
    }
    for (index, note) in notes.iter().enumerate() {
        let (left, top, layout_width) = note_boxes[index];
        let width = layout_width.trunc();
        let right = left + width;
        let bottom = top + note_heights[index];
        let mut body = BTreeMap::new();
        body.insert("shape".to_string(), Attr::str("polygon"));
        body.insert(
            "points".to_string(),
            points_attr(&[
                (left, top),
                (left, bottom),
                (right, bottom),
                (right, top + 10.0),
                (right - 10.0, top),
            ]),
        );
        let note_fill = note
            .color
            .as_deref()
            .map(|color| resolve_plantuml_color_token(color, PLANTUML_PROFILE_NOTE))
            .unwrap_or_else(|| PLANTUML_PROFILE_NOTE.to_string());
        builder.shape_geometry_styled(
            format!("sequence-note:{index}"),
            body,
            &note_fill,
            PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
        let mut fold = BTreeMap::new();
        fold.insert("shape".to_string(), Attr::str("polygon"));
        fold.insert(
            "points".to_string(),
            points_attr(&[
                (right - 10.0, top),
                (right - 10.0, top + 10.0),
                (right, top + 10.0),
            ]),
        );
        builder.shape_geometry_styled(
            format!("sequence-note-fold:{index}"),
            fold,
            &note_fill,
            PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
        let rich = note_texts[index].lines().any(|line| {
            sequence_line_has_creole(line)
                || line.trim().starts_with('|')
                || line.trim().starts_with("* ")
                || is_note_block_separator(line.trim())
                || line.contains("<&")
                || line.contains("<img")
                || line.contains("<$")
        });
        if rich {
            render_sequence_note_content(
                builder,
                index,
                &note_texts[index],
                left,
                top,
                layout_width,
                PLANTUML_PROFILE_INK,
                metrics,
                &svg_font_family,
            );
        } else {
            for (line_index, line) in note.lines.iter().enumerate() {
                let _ = builder.text_styled(
                    format!("sequence-note-label:{index}:{line_index}"),
                    left + 6.0,
                    top + 17.0669 + line_index as f64 * note_line_h,
                    std::slice::from_ref(line),
                    "start",
                    13.0,
                    PLANTUML_PROFILE_BLACK,
                    Some("sans-serif"),
                    false,
                );
            }
        }
    }
    for (index, reference) in refs.iter().enumerate() {
        let lo = reference.targets.iter().copied().min().unwrap_or(0);
        let hi = reference.targets.iter().copied().max().unwrap_or(0);
        let left = centers[lo] - participants[lo].width / 2.0 - 3.0;
        let right = centers[hi] + participants[hi].width / 2.0 + 3.0;
        let width = right - left;
        let top = ref_tops[index];
        let mut frame = BTreeMap::new();
        frame.insert("shape".to_string(), Attr::str("rect"));
        frame.insert("x".to_string(), Attr::float(left));
        frame.insert("y".to_string(), Attr::float(top));
        frame.insert("width".to_string(), Attr::float(width));
        frame.insert("height".to_string(), Attr::float(ref_height));
        builder.shape_geometry_styled(
            format!("sequence-ref:{index}"),
            frame,
            "none",
            PLANTUML_PROFILE_BLACK,
            1.5,
            &[],
        );
        let ref_text_w = text_width(metrics, "ref", "SansSerif", 13.0, true, false);
        let tab_right = left + 15.0 + ref_text_w.floor() + 30.0;
        let tab_bottom = top + 17.0;
        let notch = 10.0;
        let mut d = String::new();
        d.push_str(&format!("M{} {} ", fmt4(left), fmt4(top)));
        d.push_str(&format!("L{} {} ", fmt4(tab_right), fmt4(top)));
        d.push_str(&format!(
            "L{} {} ",
            fmt4(tab_right),
            fmt4(tab_bottom - notch)
        ));
        d.push_str(&format!(
            "L{} {} ",
            fmt4(tab_right - notch),
            fmt4(tab_bottom)
        ));
        d.push_str(&format!("L{} {} ", fmt4(left), fmt4(tab_bottom)));
        d.push_str(&format!("L{} {}", fmt4(left), fmt4(top)));
        let mut tab = BTreeMap::new();
        tab.insert("shape".to_string(), Attr::str("path"));
        tab.insert("d".to_string(), Attr::str(d));
        builder.shape_geometry_styled(
            format!("sequence-ref-tab:{index}"),
            tab,
            PLANTUML_PROFILE_GROUP,
            PLANTUML_PROFILE_BLACK,
            2.0,
            &[],
        );
        let _ = builder.text_styled(
            format!("sequence-ref-kind:{index}"),
            left + 13.0,
            top + 14.0669,
            &["ref".to_string()],
            "start",
            13.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            true,
        );
        let label_w = text_width(metrics, &reference.text, "SansSerif", 12.0, false, false);
        let label_x = left + width / 2.0 - label_w / 2.0;
        let body_top = top + 17.0;
        let body_height = ref_height - 17.0;
        let top_margin = ((body_height - ref_line_height) / 2.0).floor();
        let label_y = body_top + top_margin + ref_ascent;
        let _ = builder.text_styled(
            format!("sequence-ref-label:{index}"),
            label_x,
            label_y,
            std::slice::from_ref(&reference.text),
            "start",
            12.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }
    if !teoz {
        for (index, bar) in activation_bars.iter().enumerate() {
            let x = centers[bar.participant] - 5.0 + (bar.level.saturating_sub(1)) as f64 * 5.0;
            rounded_rect(
                builder,
                format!("sequence-activation-front:{index}"),
                x,
                bar.y_start,
                10.0,
                (bar.y_end - bar.y_start).max(0.0),
                0.0,
                0.0,
                PLANTUML_PROFILE_ACTIVATION,
                PLANTUML_PROFILE_INK,
                1.0,
            );
        }
    }
    if !teoz {
        for (index, fragment) in fragments.iter().enumerate() {
            draw_sequence_fragment(builder, index, fragment, metrics, message_text_h, teoz);
        }
    }
    if teoz {
        draw_sequence_destroy_marks(builder, &centers, &destroy_marks);
    }
    for (index, message) in messages.iter().enumerate() {
        if teoz {
            for (fi, fragment) in fragments.iter().enumerate() {
                if fragment_first_msg[fi] == Some(index) {
                    draw_sequence_fragment(builder, fi, fragment, metrics, message_text_h, teoz);
                    drawn_fragments[fi] = true;
                }
            }
        }
        if message.hidden {
            continue;
        }
        let arrow_color = message
            .color
            .as_deref()
            .map(|color| resolve_plantuml_color_token(color, &arrow_color))
            .unwrap_or_else(|| arrow_color.clone());
        let y = line_ys[index];
        let from_x = message_from_x[index];
        let to_x = message_to_x[index];
        let self_message = message.from == message.to && message.gate.is_none();
        let label_x;
        if self_message {
            let center = self_from[index].unwrap_or(from_x);
            let far = self_to[index].unwrap_or(to_x);
            let ret = self_return[index].unwrap_or(center);
            let y0 = y;
            let loop_height = 13.0;
            let is_left = self_leftward_flags[index];
            let level = if teoz {
                message_active_levels[index].0
            } else {
                0
            };
            let level_f = level as f64;
            let dx = self_delta_x1[index];
            let left_level_shift = if is_left && level > 1 {
                (level - 1) as f64 * 5.0
            } else {
                0.0
            };
            let from_x_decor = center + left_level_shift;
            if message.circle_from {
                sequence_ellipse_shape(
                    builder,
                    format!("sequence-message-circle-from:{index}"),
                    from_x_decor - 0.5,
                    y0 - 0.75,
                    4.0,
                    4.0,
                    PLANTUML_PROFILE_BLACK,
                    &arrow_color,
                    1.5,
                );
            }
            if message.circle_to {
                sequence_ellipse_shape(
                    builder,
                    format!("sequence-message-circle-to:{index}"),
                    from_x_decor - 0.5,
                    y0 + loop_height - 0.75,
                    4.0,
                    4.0,
                    PLANTUML_PROFILE_BLACK,
                    &arrow_color,
                    1.5,
                );
            }
            let cross_from_offset = if message.cross_from {
                if is_left {
                    6.0 + if level > 0 { level_f * 5.0 } else { 6.0 }
                } else {
                    12.0
                }
            } else {
                0.0
            };
            let cross_to_offset = if message.cross_to {
                if is_left {
                    6.0 + if level > 0 { level_f * 5.0 } else { 6.0 }
                } else {
                    12.0
                }
            } else {
                0.0
            };
            let circle_from_line_offset = if message.circle_from {
                if message.bidirectional { 5.5 } else { 4.0 }
            } else {
                0.0
            };
            let circle_to_line_offset = if message.circle_to { 5.5 } else { 0.0 };
            let (x1_adj, x2_adj) = if is_left {
                let delta_size = 5.0;
                let extra = level_f * delta_size;
                if dx < 0.0 {
                    let x2a = if level > 0 { -extra } else { delta_size };
                    (0.0, x2a)
                } else if dx > 0.0 {
                    let x1a = if level > 1 { delta_size - extra } else { 0.0 };
                    let x2a = if level == 1 { -delta_size } else { 0.0 };
                    (x1a, x2a)
                } else if level > 1 {
                    let shift = -(extra - delta_size);
                    (shift, shift)
                } else {
                    (0.0, 0.0)
                }
            } else {
                (0.0, 0.0)
            };
            let (line1_x1, line1_x2) = if is_left {
                let circle_from_outgoing_shift = if message.circle_from { 4.0 } else { 0.0 };
                (
                    far,
                    center - 1.0 - x1_adj - circle_from_outgoing_shift - cross_from_offset,
                )
            } else {
                let base = if message.bidirectional {
                    if message.circle_from {
                        ret + circle_to_line_offset
                    } else {
                        center
                    }
                } else {
                    center + circle_from_line_offset
                };
                (base + cross_from_offset, far)
            };
            sequence_line_shape(
                builder,
                format!("sequence-message-top:{index}"),
                line1_x1,
                y0,
                line1_x2,
                y0,
                &arrow_color,
                arrow_thickness,
                message.dashed,
            );
            sequence_line_shape(
                builder,
                format!("sequence-message-side:{index}"),
                far,
                y0,
                far,
                y0 + loop_height,
                &arrow_color,
                arrow_thickness,
                message.dashed,
            );
            let (line3_x1, line3_x2) = if is_left {
                let extraline = if message.arrow_head == SequenceArrowHead::Filled
                    && !message.arrow_head.has_open_head()
                    && !message.cross_to
                {
                    1.0
                } else {
                    0.0
                };
                (
                    far,
                    ret - x2_adj - extraline - cross_to_offset - circle_to_line_offset,
                )
            } else {
                let base_x1 = if message.cross_to {
                    ret + cross_to_offset
                } else {
                    let extraline = if message.arrow_head.has_open_head() {
                        1.0
                    } else {
                        0.0
                    };
                    ret - extraline + circle_to_line_offset
                };
                (base_x1, far)
            };
            sequence_line_shape(
                builder,
                format!("sequence-message-return:{index}"),
                line3_x1,
                y0 + loop_height,
                line3_x2,
                y0 + loop_height,
                &arrow_color,
                arrow_thickness,
                message.dashed,
            );
            if message.cross_from {
                let x0 = if is_left {
                    line1_x2 - 3.0
                } else {
                    center + 6.0
                };
                sequence_line_shape(
                    builder,
                    format!("sequence-message-cross-from:{index}:a"),
                    x0,
                    y0 - 5.0,
                    x0 + 10.0,
                    y0 + 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
                sequence_line_shape(
                    builder,
                    format!("sequence-message-cross-from:{index}:b"),
                    x0,
                    y0 + 5.0,
                    x0 + 10.0,
                    y0 - 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
            }
            if message.bidirectional && !message.cross_from {
                if is_left {
                    let tip = center - 1.0;
                    let arm = tip - 10.0;
                    let inner = tip - 6.0;
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head-from:{index}"),
                        &[(arm, y0 - 4.0), (tip, y0), (arm, y0 + 4.0), (inner, y0)],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                } else {
                    let tip = if message.circle_from {
                        ret + circle_to_line_offset
                    } else {
                        center
                    };
                    let arm = tip + 10.0;
                    let inner = tip + 6.0;
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head-from:{index}"),
                        &[(arm, y0 - 4.0), (tip, y0), (arm, y0 + 4.0), (inner, y0)],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                }
            }
            let ret_y = y0 + loop_height;
            if message.cross_to {
                let x0 = if is_left {
                    line3_x2 - 3.0
                } else {
                    center + 6.0
                };
                sequence_line_shape(
                    builder,
                    format!("sequence-message-cross-to:{index}:a"),
                    x0,
                    ret_y - 5.0,
                    x0 + 10.0,
                    ret_y + 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
                sequence_line_shape(
                    builder,
                    format!("sequence-message-cross-to:{index}:b"),
                    x0,
                    ret_y + 5.0,
                    x0 + 10.0,
                    ret_y - 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
            } else if is_left {
                let is_full_filled = message.arrow_head == SequenceArrowHead::Filled
                    && !message.arrow_head.has_open_head()
                    && !message.cross_to;
                let tip = if is_full_filled {
                    line3_x2
                } else {
                    line3_x2 - 1.0
                };
                if message.arrow_head.has_open_head() {
                    if message.arrow_head != SequenceArrowHead::HalfBottom {
                        sequence_line_shape(
                            builder,
                            format!("sequence-message-head:{index}:top"),
                            tip,
                            ret_y,
                            tip - 10.0,
                            ret_y - 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                    if message.arrow_head != SequenceArrowHead::HalfTop {
                        sequence_line_shape(
                            builder,
                            format!("sequence-message-head:{index}:bottom"),
                            tip,
                            ret_y,
                            tip - 10.0,
                            ret_y + 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                } else if message.arrow_head == SequenceArrowHead::FilledHalfTop {
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head:{index}"),
                        &[(tip - 10.0, ret_y - 4.0), (tip, ret_y), (tip - 10.0, ret_y)],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                } else if message.arrow_head == SequenceArrowHead::FilledHalfBottom {
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head:{index}"),
                        &[(tip - 10.0, ret_y), (tip, ret_y), (tip - 10.0, ret_y + 4.0)],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                } else {
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head:{index}"),
                        &[
                            (tip - 10.0, ret_y - 4.0),
                            (tip, ret_y),
                            (tip - 10.0, ret_y + 4.0),
                            (tip - 6.0, ret_y),
                        ],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                }
            } else {
                let is_half = matches!(
                    message.arrow_head,
                    SequenceArrowHead::HalfTop
                        | SequenceArrowHead::HalfBottom
                        | SequenceArrowHead::FilledHalfTop
                        | SequenceArrowHead::FilledHalfBottom
                );
                let tip = if matches!(
                    message.arrow_head,
                    SequenceArrowHead::FilledHalfTop | SequenceArrowHead::FilledHalfBottom
                ) {
                    ret - 1.0 + circle_to_line_offset
                } else {
                    ret + circle_to_line_offset
                };
                if message.arrow_head.has_open_head() {
                    let skip_top = if is_half {
                        message.arrow_head == SequenceArrowHead::HalfTop
                    } else {
                        false
                    };
                    let skip_bottom = if is_half {
                        message.arrow_head == SequenceArrowHead::HalfBottom
                    } else {
                        false
                    };
                    if !skip_top {
                        sequence_line_shape(
                            builder,
                            format!("sequence-message-head:{index}:top"),
                            tip,
                            ret_y,
                            tip + 10.0,
                            ret_y - 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                    if !skip_bottom {
                        sequence_line_shape(
                            builder,
                            format!("sequence-message-head:{index}:bottom"),
                            tip,
                            ret_y,
                            tip + 10.0,
                            ret_y + 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                } else {
                    let arm = tip + 10.0;
                    match message.arrow_head {
                        SequenceArrowHead::FilledHalfTop => {
                            sequence_polygon_shape(
                                builder,
                                format!("sequence-message-head:{index}"),
                                &[(arm, ret_y - 4.0), (tip, ret_y), (arm, ret_y)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                        SequenceArrowHead::FilledHalfBottom => {
                            sequence_polygon_shape(
                                builder,
                                format!("sequence-message-head:{index}"),
                                &[(arm, ret_y), (tip, ret_y), (arm, ret_y + 4.0)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                        _ => {
                            sequence_polygon_shape(
                                builder,
                                format!("sequence-message-head:{index}"),
                                &[
                                    (arm, ret_y - 4.0),
                                    (tip, ret_y),
                                    (arm, ret_y + 4.0),
                                    (tip + 6.0, ret_y),
                                ],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                    }
                }
            }
            label_x = if is_left {
                let preferred = sequence_self_preferred_width(
                    metrics,
                    &message.lines,
                    &font_family,
                    message_font_size,
                );
                center - preferred + 7.0
            } else {
                ret + 6.0
            };
        } else {
            let is_left = message_is_left[index];
            let circle_to_shift = if message.circle_to { 5.5 } else { 0.0 };
            let circle_from_shift = if message.circle_from {
                if message.bidirectional { 5.5 } else { 4.0 }
            } else {
                0.0
            };
            let (tip_x, line_x1) = if is_left {
                (
                    to_x + 1.0 + circle_to_shift,
                    from_x - 1.0 - circle_from_shift,
                )
            } else {
                (to_x - 2.0 - circle_to_shift, from_x + circle_from_shift)
            };
            let bidir_from_tip = if is_left {
                from_x - 2.0 - circle_from_shift
            } else {
                from_x + 1.0 + circle_from_shift
            };
            let (left_circle, right_circle) = if is_left {
                (message.circle_to, message.circle_from)
            } else {
                (message.circle_from, message.circle_to)
            };
            let (left_cross, right_cross) = if is_left {
                (message.cross_to, message.cross_from)
            } else {
                (message.cross_from, message.cross_to)
            };
            let (left_cx, right_cx) = if is_left {
                (to_x, from_x)
            } else {
                (from_x, to_x)
            };
            let draw_circle = |builder: &mut DrawBuilder, id: String, px: f64| {
                sequence_ellipse_shape(
                    builder,
                    id,
                    px - 0.5,
                    y - 0.75,
                    4.0,
                    4.0,
                    PLANTUML_PROFILE_BLACK,
                    &arrow_color,
                    1.5,
                );
            };
            let draw_cross = |builder: &mut DrawBuilder, id_prefix: String, x0: f64| {
                sequence_line_shape(
                    builder,
                    format!("{id_prefix}:a"),
                    x0,
                    y - 5.0,
                    x0 + 10.0,
                    y + 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
                sequence_line_shape(
                    builder,
                    format!("{id_prefix}:b"),
                    x0,
                    y + 5.0,
                    x0 + 10.0,
                    y - 5.0,
                    &arrow_color,
                    2.0,
                    false,
                );
            };
            let draw_arrowhead = |builder: &mut DrawBuilder, id_prefix: String| {
                if message.cross_to {
                    return;
                }
                if message.arrow_head.has_open_head() {
                    let arm_offset = if is_left { 10.0 } else { -10.0 };
                    let arm_x = tip_x + arm_offset;
                    let skip_top = if is_left {
                        message.arrow_head == SequenceArrowHead::HalfBottom
                    } else {
                        message.arrow_head == SequenceArrowHead::HalfTop
                    };
                    let skip_bottom = if is_left {
                        message.arrow_head == SequenceArrowHead::HalfTop
                    } else {
                        message.arrow_head == SequenceArrowHead::HalfBottom
                    };
                    if !skip_top {
                        sequence_line_shape(
                            builder,
                            format!("{id_prefix}:top"),
                            tip_x,
                            y,
                            arm_x,
                            y - 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                    if !skip_bottom {
                        sequence_line_shape(
                            builder,
                            format!("{id_prefix}:bottom"),
                            tip_x,
                            y,
                            arm_x,
                            y + 4.0,
                            &arrow_color,
                            arrow_thickness,
                            false,
                        );
                    }
                } else {
                    let arm_x = if is_left { tip_x + 10.0 } else { tip_x - 10.0 };
                    match message.arrow_head {
                        SequenceArrowHead::FilledHalfTop => {
                            sequence_polygon_shape(
                                builder,
                                id_prefix,
                                &[(arm_x, y - 4.0), (tip_x, y), (arm_x, y)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                        SequenceArrowHead::FilledHalfBottom => {
                            sequence_polygon_shape(
                                builder,
                                id_prefix,
                                &[(arm_x, y), (tip_x, y), (arm_x, y + 4.0)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                        _ => {
                            let inner_x = if is_left { tip_x + 6.0 } else { tip_x - 6.0 };
                            sequence_polygon_shape(
                                builder,
                                id_prefix,
                                &[(arm_x, y - 4.0), (tip_x, y), (arm_x, y + 4.0), (inner_x, y)],
                                &arrow_color,
                                &arrow_color,
                                1.0,
                            );
                        }
                    }
                }
            };
            if message.bidirectional {
                if left_circle {
                    draw_circle(
                        builder,
                        format!("sequence-message-circle-left:{index}"),
                        left_cx,
                    );
                }
                if left_cross {
                    let x0 = if is_left { tip_x + 6.0 } else { from_x + 7.0 };
                    draw_cross(builder, format!("sequence-message-cross-left:{index}"), x0);
                } else {
                    let left_tip = if is_left { tip_x } else { bidir_from_tip };
                    let arm_x = left_tip + 10.0;
                    let inner_x = left_tip + 6.0;
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head-left:{index}"),
                        &[
                            (arm_x, y - 4.0),
                            (left_tip, y),
                            (arm_x, y + 4.0),
                            (inner_x, y),
                        ],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                }
                if right_circle {
                    draw_circle(
                        builder,
                        format!("sequence-message-circle-right:{index}"),
                        right_cx,
                    );
                }
                if right_cross {
                    let x0 = if is_left { from_x - 18.0 } else { tip_x - 16.0 };
                    draw_cross(builder, format!("sequence-message-cross-right:{index}"), x0);
                } else {
                    let right_tip = if is_left { bidir_from_tip } else { tip_x };
                    let arm_x = right_tip - 10.0;
                    let inner_x = right_tip - 6.0;
                    sequence_polygon_shape(
                        builder,
                        format!("sequence-message-head-right:{index}"),
                        &[
                            (arm_x, y - 4.0),
                            (right_tip, y),
                            (arm_x, y + 4.0),
                            (inner_x, y),
                        ],
                        &arrow_color,
                        &arrow_color,
                        1.0,
                    );
                }
            } else {
                let cross_from_x0 = if is_left { from_x - 18.0 } else { from_x + 7.0 };
                let cross_to_x0 = if is_left { tip_x + 6.0 } else { tip_x - 16.0 };
                if is_left {
                    if message.circle_to {
                        draw_circle(builder, format!("sequence-message-circle-to:{index}"), to_x);
                    }
                    if message.cross_to {
                        draw_cross(
                            builder,
                            format!("sequence-message-cross-to:{index}"),
                            cross_to_x0,
                        );
                    }
                    draw_arrowhead(builder, format!("sequence-message-head:{index}"));
                    if message.circle_from {
                        draw_circle(
                            builder,
                            format!("sequence-message-circle-from:{index}"),
                            from_x,
                        );
                    }
                    if message.cross_from {
                        draw_cross(
                            builder,
                            format!("sequence-message-cross-from:{index}"),
                            cross_from_x0,
                        );
                    }
                } else {
                    if message.circle_from {
                        draw_circle(
                            builder,
                            format!("sequence-message-circle-from:{index}"),
                            from_x,
                        );
                    }
                    if message.cross_from {
                        draw_cross(
                            builder,
                            format!("sequence-message-cross-from:{index}"),
                            cross_from_x0,
                        );
                    }
                    if message.circle_to {
                        draw_circle(builder, format!("sequence-message-circle-to:{index}"), to_x);
                    }
                    if message.cross_to {
                        draw_cross(
                            builder,
                            format!("sequence-message-cross-to:{index}"),
                            cross_to_x0,
                        );
                    }
                    draw_arrowhead(builder, format!("sequence-message-head:{index}"));
                }
            }
            let adjusted_x2 = if message.cross_to {
                if is_left {
                    tip_x + 6.0 + 5.0
                } else {
                    tip_x - 6.0 - 5.0
                }
            } else if message.arrow_head.has_open_head() || message.arrow_head.is_half_filled() {
                if is_left {
                    to_x + circle_to_shift
                } else {
                    tip_x + 1.0
                }
            } else if is_left {
                tip_x + 4.0
            } else {
                tip_x - 4.0
            };
            let adjusted_x1 = if message.cross_from {
                if is_left {
                    line_x1 - 12.0
                } else {
                    line_x1 + 12.0
                }
            } else if message.bidirectional && !message.cross_from {
                if is_left {
                    (from_x - 2.0 - circle_from_shift) - 4.0
                } else {
                    (from_x + 1.0 + circle_from_shift) + 4.0
                }
            } else {
                line_x1
            };
            let (lx1, lx2) = if is_left {
                (adjusted_x2, adjusted_x1)
            } else {
                (adjusted_x1, adjusted_x2)
            };
            sequence_line_shape(
                builder,
                format!("sequence-message-line:{index}"),
                lx1,
                y,
                lx2,
                y,
                &arrow_color,
                arrow_thickness,
                message.dashed,
            );
            let from_decoration_text_offset =
                if !is_left && (message.cross_from || message.bidirectional) {
                    10.0
                } else {
                    0.0
                };
            label_x = if is_left {
                to_x + 17.0
            } else {
                from_x + 7.0 + from_decoration_text_offset + message_text_delta[index].max(0.0)
            };
        }
        let last = message.lines.len() - 1;
        let message_descent = message_text_h - message_ascent;
        let last_baseline = y - (message_descent + 2.0) - message_sub_extras[index];
        let number_prefix = if let Some(number) = message.number {
            let number_text = number.to_string();
            let number_w = text_width(
                metrics,
                &number_text,
                &font_family,
                message_font_size,
                true,
                false,
            );
            let baseline = last_baseline - last as f64 * message_text_h;
            let _ = builder.text_styled(
                format!("sequence-message-number:{index}"),
                label_x,
                baseline,
                std::slice::from_ref(&number_text),
                "start",
                message_font_size,
                PLANTUML_PROFILE_BLACK,
                Some(&svg_font_family),
                true,
            );
            number_w + 4.0
        } else {
            0.0
        };
        for (line_index, line) in message.lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let baseline = last_baseline - (last - line_index) as f64 * message_text_h;
            if sequence_line_has_creole(line) {
                draw_sequence_rich_line(
                    builder,
                    format!("sequence-message-label:{index}:{line_index}"),
                    line,
                    label_x + number_prefix,
                    baseline,
                    &svg_font_family,
                    &font_family,
                    metrics,
                    message_font_size,
                );
            } else if max_message_size.is_some() {
                draw_sequence_word_by_word(
                    builder,
                    format!("sequence-message-label:{index}:{line_index}"),
                    line,
                    label_x + number_prefix,
                    baseline,
                    &svg_font_family,
                    &font_family,
                    metrics,
                    message_font_size,
                );
            } else {
                let _ = builder.text_styled(
                    format!("sequence-message-label:{index}:{line_index}"),
                    label_x + number_prefix,
                    baseline,
                    std::slice::from_ref(line),
                    "start",
                    message_font_size,
                    PLANTUML_PROFILE_BLACK,
                    Some(&svg_font_family),
                    false,
                );
            }
        }
    }
    if teoz {
        for (fi, fragment) in fragments.iter().enumerate() {
            if !drawn_fragments[fi] {
                draw_sequence_fragment(builder, fi, fragment, metrics, message_text_h, teoz);
            }
        }
    }
    if teoz && !dividers.is_empty() {
        let divider_x = 5.0;
        let divider_width = (divider_right - divider_x).max(0.0);
        for (index, divider) in dividers.iter().enumerate() {
            let center_y = divider.top + divider.height / 2.0;
            builder.shape_typed_styled(
                format!("sequence-divider-bg:{index}"),
                "rect",
                divider_x,
                center_y - 1.0,
                divider_width,
                3.0,
                PLANTUML_PROFILE_GROUP,
                PLANTUML_PROFILE_GROUP,
                1.0,
                &[],
            );
            sequence_line_shape(
                builder,
                format!("sequence-divider-top:{index}"),
                divider_x,
                center_y - 1.0,
                divider_x + divider_width,
                center_y - 1.0,
                PLANTUML_PROFILE_BLACK,
                1.0,
                false,
            );
            sequence_line_shape(
                builder,
                format!("sequence-divider-bottom:{index}"),
                divider_x,
                center_y + 2.0,
                divider_x + divider_width,
                center_y + 2.0,
                PLANTUML_PROFILE_BLACK,
                1.0,
                false,
            );
            if let Some(text) = &divider.text {
                let text_height = message_text_h + 8.0;
                let with_space = format!("{text} ");
                let text_block_w =
                    text_width(metrics, &with_space, &font_family, 13.0, true, false);
                let text_width = text_block_w + 8.0;
                let delta_x = 6.0;
                let rect_x = (divider_width - text_width - delta_x) / 2.0 + divider_x;
                let rect_y = divider.top + (divider.height - text_height) / 2.0;
                builder.shape_typed_styled(
                    format!("sequence-divider-label-bg:{index}"),
                    "rect",
                    rect_x,
                    rect_y,
                    text_width + delta_x,
                    text_height,
                    PLANTUML_PROFILE_GROUP,
                    PLANTUML_PROFILE_BLACK,
                    2.0,
                    &[],
                );
                let baseline = rect_y + 4.0 + font_ascent(metrics, &font_family, 13.0, true, false);
                let _ = builder.text_styled(
                    format!("sequence-divider-label:{index}"),
                    rect_x + delta_x,
                    baseline,
                    std::slice::from_ref(text),
                    "start",
                    13.0,
                    PLANTUML_PROFILE_BLACK,
                    Some(&svg_font_family),
                    true,
                );
            }
        }
    }
    if !teoz {
        draw_sequence_destroy_marks(builder, &centers, &destroy_marks);
    }
    let mut polygon_max_x = f64::MIN;
    for op in &builder.children[draw_start..] {
        if op.name != "draw.shape" {
            continue;
        }
        if let Some(Attr::Str(id)) = op.attrs.get("id")
            && (id.starts_with("sequence-note:") || id.starts_with("sequence-note-fold:"))
        {
            continue;
        }
        let Some(Attr::Dict(geometry)) = op.attrs.get("geometry") else {
            continue;
        };
        let polygon = matches!(
            geometry.get("shape"),
            Some(Attr::Str(shape)) if shape == "polygon" || shape == "polyline"
        );
        if !polygon {
            continue;
        }
        let Some(Attr::Array(points)) = geometry.get("points") else {
            continue;
        };
        for pair in points.as_chunks::<2>().0 {
            if let Attr::Float(x) = pair[0] {
                polygon_max_x = polygon_max_x.max(x as f64);
            }
        }
    }
    if polygon_max_x.is_finite() {
        let polygon_w = ((polygon_max_x + 17.0) as i32).max(10) as f64;
        canvas_w = canvas_w.max(polygon_w);
    }
    Some((canvas_w, canvas_h))
}
