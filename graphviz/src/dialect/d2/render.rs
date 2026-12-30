//! D2 geometry, theme, route and draw-plan helpers (moved out of
//! `ir_lowering` as part of T-155).  Palette colors live in
//! `dialect::style::d2_geometry_colors`.

use crate::dialect::emit::{
    attr_dict, attr_dict_from, attr_str_opt, attr_str_opt_from, collect_ops, edge_style_bool,
    edge_style_f64, edge_style_raw, format_f64, op_style, style_bold, style_color_cow, style_f64, style_str, theme_stroke_extra,
};
use crate::dialect::style::d2_geometry_colors as colors;
use crate::dialect_profile::{DialectProfile, DialectTheme};
use crate::frontends::common::DrawBuilder;
use crate::ir_lowering::ensure_dict_entry;
use drawing_ir::path::PathSegment;
use drawing_ir::{Attr, LayoutEngineOptions, LayoutResult, Module, Operation, Point, RankDir};
use std::collections::BTreeMap;

pub(crate) fn d2_font_from_style<'a>(
    op: &'a Operation,
    default_family: &'a str,
) -> (&'a str, i32, bool, bool) {
    let family = match edge_style_raw(op, "font-family").or_else(|| edge_style_raw(op, "font")) {
        Some(font) if font.eq_ignore_ascii_case("mono") || font.contains("Source Code Pro") => {
            "Source Code Pro"
        }
        _ => default_family,
    };
    let size = edge_style_f64(op, "font-size")
        .filter(|v| *v > 0.0)
        .map(|v| v as i32)
        .unwrap_or(16);
    let bold = d2_style_bold(op, false);
    let italic = edge_style_bool(op, "italic", false);
    (family, size, bold, italic)
}

pub(crate) fn d2_style_bold(op: &Operation, default: bool) -> bool {
    if edge_style_bool(op, "bold", false) || edge_style_bool(op, "font-weight", false) {
        true
    } else {
        default
    }
}

pub(crate) fn d2_node_prop<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    attr_dict(op, "d2_node")
        .and_then(|map| attr_dict_from(map, "props"))
        .and_then(|props| match props.get(key) {
            Some(Attr::Str(value)) => Some(value.as_str()),
            _ => None,
        })
}

pub(crate) fn d2_object_prop<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    d2_node_prop(op, key).or_else(|| {
        attr_dict(op, "d2_cluster")
            .and_then(|map| attr_dict_from(map, "props"))
            .and_then(|props| attr_str_opt_from(props, key))
    })
}

pub(crate) fn d2_node_language(op: &Operation) -> Option<String> {
    let kind = attr_dict(op, "d2_node").and_then(|map| attr_str_opt_from(map, "label_kind"))?;
    if kind == "markdown" {
        return Some("markdown".to_string());
    }
    let tag = kind.strip_prefix("block:")?;
    let full = match tag {
        "md" | "markdown" => "markdown",
        "tex" | "latex" => "latex",
        "js" => "javascript",
        "go" => "golang",
        "py" => "python",
        "rb" => "ruby",
        "ts" => "typescript",
        other => other,
    };
    Some(full.to_string())
}

pub(crate) fn d2_edge_language(op: &Operation) -> Option<String> {
    let kind = attr_dict(op, "d2_edge")
        .and_then(|map| attr_dict_from(map, "props"))
        .and_then(|props| attr_str_opt_from(props, "label_kind"))?;
    if kind == "markdown" {
        return Some("markdown".to_string());
    }
    let tag = kind.strip_prefix("block:")?;
    let full = match tag {
        "md" | "markdown" => "markdown",
        "tex" | "latex" => "latex",
        "js" => "javascript",
        "go" => "golang",
        "py" => "python",
        "rb" => "ruby",
        "ts" => "typescript",
        other => other,
    };
    Some(full.to_string())
}

pub(crate) fn d2_explicit_node_shape(op: &Operation) -> Option<&str> {
    attr_str_opt(op, "shape")
        .or_else(|| {
            attr_dict(op, "geometry").and_then(|map| match map.get("shape") {
                Some(Attr::Str(s)) => Some(s.as_str()),
                _ => None,
            })
        })
        .filter(|s| !s.trim().is_empty())
}

pub(crate) fn d2_effective_language(op: &Operation) -> Option<String> {
    if let Some(shape) = d2_explicit_node_shape(op)
        && shape.trim().eq_ignore_ascii_case("code")
    {
        return Some("text".to_string());
    }
    d2_node_language(op)
}

pub(crate) fn d2_effective_node_shape(op: &Operation) -> String {
    if let Some(shape) = d2_explicit_node_shape(op) {
        return shape.trim().to_ascii_lowercase();
    }
    match d2_effective_language(op).as_deref() {
        Some("markdown" | "latex") => "text".to_string(),
        Some(_) => "code".to_string(),
        None => "rect".to_string(),
    }
}

pub(crate) fn d2_label_is_markdown(op: &Operation) -> bool {
    d2_effective_language(op).as_deref() == Some("markdown")
}

pub(crate) fn d2_markdown_label_size(label: &str, family: &str, size: f64) -> (f64, f64) {
    let metrics = DialectProfile::D2.metrics();
    let (w, h) = super::markdown::measure_markdown(
        &metrics,
        label,
        family,
        "Source Code Pro",
        size as i32,
    );
    (w as f64, h as f64)
}

pub(crate) fn d2_code_label_size(label: &str, size: i32) -> (f64, f64) {
    let metrics = DialectProfile::D2.metrics();
    let style = crate::dialect_profile::D2FontStyle::Regular;
    let (w, h) = metrics.measure_d2_precise_style(label, "Source Code Pro", size, style, 1.3, true);
    let w = metrics.d2_scale_unicode_style(w, label, "Source Code Pro", size, style, false);
    let w = w.ceil() as i32;
    let mut h = h.ceil() as i32;
    let lines: Vec<&str> = label.split('\n').collect();
    let has_leading =
        !lines.is_empty() && lines.first().map(|l| l.trim().is_empty()).unwrap_or(false);
    let mut num_trailing = 0usize;
    for l in lines.iter().rev() {
        if l.trim().is_empty() {
            num_trailing += 1;
        } else {
            break;
        }
    }
    if has_leading && num_trailing < lines.len() {
        h += size;
    }
    h += (1.3 * f64::from(size * num_trailing as i32)).ceil() as i32;
    (w as f64, h as f64)
}

pub(crate) fn d2_node_label_size(
    op: Option<&Operation>,
    label: &str,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> (f64, f64) {
    if let Some(op) = op {
        let language = d2_effective_language(op);
        let shape = d2_effective_node_shape(op);
        if let Some(language) = language.as_deref() {
            if language == "markdown" {
                return d2_markdown_label_size(label, family, size);
            }
            if language == "latex" {
                return d2_label_size(label, family, size, bold, italic);
            }
            if shape == "code" {
                return d2_code_label_size(label, size as i32);
            }
            return d2_markdown_label_size(label, family, size);
        }
    }
    d2_label_size(label, family, size, bold, italic)
}

pub(crate) fn d2_columns(op: &Operation, key: &str) -> Vec<(String, String, Vec<String>)> {
    let Some(Attr::Array(items)) = attr_dict(op, "d2_node").and_then(|map| map.get(key)) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let Attr::Dict(map) = item else {
                return None;
            };
            let name = match map.get("name") {
                Some(Attr::Str(value)) => value.clone(),
                _ => return None,
            };
            let ty = match map.get("type") {
                Some(Attr::Str(value)) => value.clone(),
                _ => String::new(),
            };
            let constraints = match map.get("constraints") {
                Some(Attr::Array(values)) => values
                    .iter()
                    .filter_map(|value| match value {
                        Attr::Str(text) => Some(text.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            Some((name, ty, constraints))
        })
        .collect()
}

pub(crate) fn d2_shape_padding(shape: &str) -> (f64, f64) {
    match shape {
        "circle" => (
            40.0 / std::f64::consts::SQRT_2,
            40.0 / std::f64::consts::SQRT_2,
        ),
        "diamond" => (10.0, 20.0),
        "hexagon" => (20.0, 20.0),
        "cloud" => (40.0, 20.0),
        "person" | "c4-person" | "c4_person" => (10.0, 40.0),
        "cylinder" => (40.0, 20.0),
        "queue" => (20.0, 40.0),
        "package" => (40.0, 32.0),
        "step" => (10.0, 75.0),
        "callout" => (40.0, 20.0),
        "stored_data" => (30.0, 40.0),
        "page" => (40.0, 60.348),
        "document" => (40.0, 40.0 * 14.0 / 18.925),
        "text" | "code" | "class" | "sql_table" | "table" | "image" => (0.0, 0.0),
        _ => (40.0, 40.0),
    }
}

pub(crate) fn d2_limit_ar(width: f64, height: f64, aspect_ratio: f64) -> (f64, f64) {
    let mut w = width;
    let mut h = height;
    if w > aspect_ratio * h {
        h = (w / aspect_ratio).round();
    } else if h > aspect_ratio * w {
        w = (h / aspect_ratio).round();
    }
    (w, h)
}

pub(crate) fn d2_fit_shape(
    shape: &str,
    content_w: f64,
    content_h: f64,
    px: f64,
    py: f64,
) -> (f64, f64) {
    let w = content_w;
    let h = content_h;
    match shape {
        "square" => {
            let side = (w + px).max(h + py).ceil();
            (side, side)
        }
        "circle" => {
            let length = (w + px).max(h + py);
            let diameter = (std::f64::consts::SQRT_2 * length).ceil();
            (diameter, diameter)
        }
        "oval" => {
            let theta = (h.atan2(w) as f32) as f64;
            let padded_width = w + px * theta.cos();
            let padded_height = h + py * theta.sin();
            let tw = (std::f64::consts::SQRT_2 * padded_width).ceil();
            let th = (std::f64::consts::SQRT_2 * padded_height).ceil();
            d2_limit_ar(tw, th, 3.0)
        }
        "diamond" => ((2.0 * (w + px)).ceil(), (2.0 * (h + py)).ceil()),
        "hexagon" => ((1.5 * (w + px)).ceil(), (1.5 * (h + py)).ceil()),
        "cylinder" => ((w + px).ceil(), (h + py + 3.0 * 24.0).ceil()),
        "queue" => ((3.0 * 24.0 + w + px).ceil(), (h + py).ceil()),
        "package" => {
            let inner_height = h + py;
            let top_height = inner_height * 0.2 / (1.0 - 0.2);
            let total_height = inner_height + top_height.min(55.0);
            ((w + px).ceil(), total_height.ceil())
        }
        "step" => ((w + px + 2.0 * 35.0).ceil(), (h + py).ceil()),
        "callout" => {
            let mut base_height = h + py;
            if base_height < 45.0 {
                base_height *= 2.0;
            } else {
                base_height += 45.0;
            }
            ((w + px).ceil(), base_height.ceil())
        }
        "stored_data" => ((w + px + 2.0 * 15.0).ceil(), (h + py).ceil()),
        "page" => {
            let mut tw = w + px;
            let mut th = h + py;
            if th < 3.0 * 20.348 {
                tw += 20.8164;
            }
            tw = tw.max(2.0 * 20.8164);
            th = th.max(20.348);
            (tw.ceil(), th.ceil())
        }
        "parallelogram" => ((w + px + 2.0 * 26.0).ceil(), (h + py).ceil()),
        "document" => {
            let base_height = (h + py) * 18.925 / 14.0;
            ((w + px).ceil(), base_height.ceil())
        }
        "person" => ((w + px).ceil(), (h + py).ceil()),
        "c4-person" | "c4_person" => {
            let content_width = w + px;
            let content_height = h + py;
            let total_width = content_width / 0.9;
            let head_radius = total_width * 0.22;
            let head_center_y = head_radius;
            let body_top = head_center_y + head_radius * 0.8;
            let vertical_padding = total_width * 0.06;
            let mut total_height = content_height + body_top + vertical_padding;
            let min_height = total_width * 0.95;
            if total_height < min_height {
                total_height = min_height;
            }
            let (tw, th) = d2_limit_ar(total_width, total_height, 1.5);
            (tw.ceil(), th.ceil())
        }
        "cloud" => {
            let cw = w + px;
            let ch = h + py;
            let ratio = cw / ch;
            if ratio > (1.0 + 0.819 / 0.548) / 2.0 {
                ((cw / 0.819).ceil(), (ch / 0.548).ceil())
            } else if ratio < (1.0 + 0.549 / 0.820) / 2.0 {
                ((cw / 0.549).ceil(), (ch / 0.820).ceil())
            } else {
                ((cw / 0.663).ceil(), (ch / 0.663).ceil())
            }
        }
        "text" => (w.max(5.0), h.max(5.0)),
        _ => ((w + px).ceil(), (h + py).ceil()),
    }
}

pub(crate) fn d2_desired_size(op: &Operation, key: &str) -> f64 {
    let from_props = d2_node_prop(op, key)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0);
    if let Some(v) = from_props {
        return v;
    }
    attr_dict(op, "size")
        .and_then(|map| match map.get(key) {
            Some(Attr::Float(v)) if v.is_finite() && *v > 0.0 => Some(*v),
            Some(Attr::Int(v)) if *v > 0 => Some(*v as f64),
            _ => None,
        })
        .unwrap_or(0.0)
}

pub(crate) fn d2_class_size(
    op: &Operation,
    label: &str,
    desired_width: f64,
    desired_height: f64,
) -> (f64, f64) {
    let metrics = DialectProfile::D2.metrics();
    let class_font_size = edge_style_f64(op, "font-size")
        .filter(|v| *v > 0.0)
        .map(|v| v as i32)
        .unwrap_or(20);
    let header_font_size = class_font_size + 4;
    let (header_w, header_h) = if label.is_empty() {
        (0, 0)
    } else {
        metrics.measure_d2_go(label, "Source Code Pro", header_font_size, false, false)
    };
    let with_label_padding = desired_width == 0.0 && desired_height == 0.0 && !label.is_empty();
    let pad = if with_label_padding { 5 } else { 0 };
    let padded_header_w = header_w + pad;
    let padded_header_h = header_h + pad;
    let members = d2_columns(op, "class_members");
    let mut max_width = 12.max(padded_header_w);
    let mut row_h = 0;
    for (raw_name, raw_ty, _) in &members {
        let (_, name, ty, _) = d2_split_class_member(raw_name, raw_ty);
        let combined = format!("{name}{ty}");
        let (w, h) =
            metrics.measure_d2_go(&combined, "Source Code Pro", class_font_size, false, false);
        max_width = max_width.max(w);
        row_h = row_h.max(h);
    }
    let w = 10 + 20 + max_width + 50 + 20;
    let row_count = members.len() as i32;
    let h = if row_h > 0 {
        let row_height = row_h + 20;
        let header_reserve = (2 * row_height).max(padded_header_h + 2 * 5);
        row_height * row_count + header_reserve
    } else {
        2 * 12.max(padded_header_h) + 20
    };
    (
        if desired_width > 0.0 {
            desired_width
        } else {
            w as f64
        },
        if desired_height > 0.0 {
            desired_height
        } else {
            h as f64
        },
    )
}

pub(crate) fn d2_sql_table_size(
    op: &Operation,
    label: &str,
    desired_width: f64,
    desired_height: f64,
) -> (f64, f64) {
    let metrics = DialectProfile::D2.metrics();
    let table_font_size = edge_style_f64(op, "font-size")
        .filter(|v| *v > 0.0)
        .map(|v| v as i32)
        .unwrap_or(20);
    let header_font_size = table_font_size + 4;
    let columns = d2_columns(op, "columns");
    let header_text = if label.is_empty() {
        if columns.is_empty() { "" } else { "Table" }
    } else {
        label
    };
    let (raw_header_w, raw_header_h) = if header_text.is_empty() {
        (0, 0)
    } else {
        metrics.measure_d2_go(
            header_text,
            "Source Sans Pro",
            header_font_size,
            true,
            false,
        )
    };
    let with_label_padding = desired_width == 0.0 && desired_height == 0.0 && !label.is_empty();
    let pad = if with_label_padding { 5 } else { 0 };
    let header_w = raw_header_w + pad;
    let header_h = raw_header_h + pad;
    let mut longest_name_w = 0;
    let mut longest_type_w = 0;
    let mut longest_constraint_w = 0;
    for (name, ty, constraints) in &columns {
        let (nw, _) = metrics.measure_d2_go(name, "Source Sans Pro", table_font_size, false, false);
        longest_name_w = longest_name_w.max(nw);
        let (mut tw, _) = metrics.measure_d2_go(ty, "Source Sans Pro", table_font_size, false, false);
        if ty == "int" {
            tw += 1;
        }
        longest_type_w = longest_type_w.max(tw);
        if !constraints.is_empty() {
            let abbr = constraints
                .iter()
                .map(|c| match c.as_str() {
                    "primary_key" => "PK",
                    "foreign_key" => "FK",
                    "unique" => "UNQ",
                    other => other,
                })
                .collect::<Vec<_>>()
                .join(", ");
            let (cw, _) =
                metrics.measure_d2_go(&abbr, "Source Sans Pro", table_font_size, false, false);
            longest_constraint_w = longest_constraint_w.max(cw);
        }
    }
    let header_width = 2 * 10 + header_w;
    let mut rows_width = 10 + longest_name_w + 20 + longest_type_w + 20 + longest_constraint_w;
    if longest_constraint_w != 0 {
        rows_width += 20;
    }
    let w = 12.max(header_width.max(rows_width));
    let row_count = columns.len() as i32;
    let h = 12.max(header_h * (row_count + 1));
    (
        if desired_width > 0.0 {
            desired_width
        } else {
            w as f64
        },
        if desired_height > 0.0 {
            desired_height
        } else {
            h as f64
        },
    )
}

pub(crate) fn d2_node_size(op: &Operation, default_family: &str) -> Option<(f64, f64)> {
    let effective_shape = d2_effective_node_shape(op);
    let shape = match effective_shape.as_str() {
        "" => "rect",
        "sql-table" => "sql_table",
        other => other,
    };
    let language = d2_effective_language(op);
    let label = attr_str_opt(op, "label").unwrap_or("");
    let desired_width = d2_desired_size(op, "width");
    let desired_height = d2_desired_size(op, "height");
    if shape == "class" {
        return Some(d2_class_size(op, label, desired_width, desired_height));
    }
    if matches!(shape, "sql_table" | "table") {
        return Some(d2_sql_table_size(op, label, desired_width, desired_height));
    }
    if shape == "image" {
        let w = if desired_width > 0.0 {
            desired_width
        } else {
            128.0
        };
        let h = if desired_height > 0.0 {
            desired_height
        } else {
            128.0
        };
        return Some((w, h));
    }
    if label.is_empty() {
        if shape == "circle" || shape == "square" {
            let side = if desired_width > 0.0 || desired_height > 0.0 {
                desired_width.max(desired_height)
            } else {
                100.0
            };
            return Some((side, side));
        }
        return Some((
            if desired_width > 0.0 {
                desired_width
            } else {
                100.0
            },
            if desired_height > 0.0 {
                desired_height
            } else {
                100.0
            },
        ));
    }
    let (family, size, style_bold, style_italic) = d2_font_from_style(op, default_family);
    let bold = shape != "text" || style_bold;
    let metrics = DialectProfile::D2.metrics();
    let (tw, th) = match language.as_deref() {
        Some("markdown") => {
            let (w, h) = d2_markdown_label_size(label, family, size as f64);
            (w as i32, h as i32)
        }
        Some("latex") => metrics.measure_d2_go(label, family, size, bold, style_italic),
        Some(_) if shape == "code" => {
            let (w, h) = d2_code_label_size(label, size);
            (w as i32, h as i32)
        }
        Some(_) => {
            let (w, h) = d2_markdown_label_size(label, family, size as f64);
            (w as i32, h as i32)
        }
        None => metrics.measure_d2_go(label, family, size, bold, style_italic),
    };
    let with_label_padding =
        desired_width == 0.0 && desired_height == 0.0 && shape != "text" && !label.is_empty();
    let (label_pad_x, label_pad_y) = if shape == "code" {
        (size as f64, size as f64)
    } else if with_label_padding {
        (5.0, 5.0)
    } else {
        (0.0, 0.0)
    };
    let content_w = if shape == "text" {
        (tw as f64).max(5.0)
    } else {
        (tw as f64 + label_pad_x).max(5.0)
    };
    let content_h = if shape == "text" {
        (th as f64).max(5.0)
    } else {
        (th as f64 + label_pad_y).max(5.0)
    };
    let (mut pad_x, mut pad_y) = d2_shape_padding(shape);
    if desired_width != 0.0 {
        pad_x = 0.0;
    }
    if desired_height != 0.0 {
        pad_y = 0.0;
    }
    if attr_str_opt(op, "icon").is_some()
        && !matches!(shape, "sql_table" | "class" | "code" | "text" | "image")
    {
        let label_height = th as f64 + 5.0;
        if desired_width == 0.0 {
            pad_x += label_height;
        }
        if desired_height == 0.0 {
            pad_y += label_height;
        }
    }
    if desired_width == 0.0
        && !matches!(shape, "sql_table" | "class" | "code")
        && attr_str_opt_from_opt_metadata(op, "URL").is_some()
        && attr_str_opt_from_opt_metadata(op, "tooltip").is_some()
    {
        pad_x += 64.0;
    }
    let (fit_w, fit_h) = d2_fit_shape(shape, content_w, content_h, pad_x, pad_y);
    let mut w = if desired_width > 0.0 {
        desired_width
    } else {
        fit_w
    };
    let mut h = if desired_height > 0.0 {
        desired_height
    } else {
        fit_h
    };
    if language.is_some() {
        w = desired_width.max(fit_w);
        h = desired_height.max(fit_h);
    }
    if matches!(shape, "square" | "circle") {
        let side = w.max(h);
        w = side;
        h = side;
    } else if desired_width == 0.0 || desired_height == 0.0 {
        match shape {
            "person" => {
                let (lw, lh) = d2_limit_ar(w, h, 1.5);
                w = lw;
                h = lh;
            }
            "oval" => {
                let (lw, lh) = d2_limit_ar(w, h, 3.0);
                w = lw;
                h = lh;
            }
            _ => {}
        }
    }
    Some((w, h))
}

pub(crate) fn attr_str_opt_from_opt_metadata<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    attr_dict(op, "metadata").and_then(|map| match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    })
}

pub(crate) fn d2_edge_label_size(op: &Operation, default_family: &str) -> Option<(f64, f64)> {
    let label = attr_str_opt(op, "label")?;
    if label.is_empty() {
        return None;
    }
    let (family, size, style_bold, style_italic) = d2_font_from_style(op, default_family);
    let italic = match op_style(op, "italic") {
        Some(Attr::Str(v)) => v.eq_ignore_ascii_case("true"),
        Some(Attr::Bool(v)) => *v,
        _ => style_italic || edge_style_raw(op, "italic").is_none(),
    };
    if let Some(language) = d2_edge_language(op) {
        if language == "markdown" {
            return Some(d2_markdown_label_size(label, family, size as f64));
        }
        if language != "latex" {
            return Some(d2_code_label_size(label, size));
        }
    }
    let metrics = DialectProfile::D2.metrics();
    let (w, h) = metrics.measure_d2_go(label, family, size, style_bold, italic);
    Some((w as f64, h as f64))
}

pub(crate) const D2_EDGE_LABEL_GAP: f64 = 20.0;

pub(crate) fn collect_d2_edge_endpoints<'a>(
    ops: &'a [Operation],
    value_ids: &'a BTreeMap<drawing_ir::ValueId, String>,
    out: &mut Vec<(String, String, String)>,
) {
    for op in ops {
        if op.name == "diagram.edge"
            && let Some(id) = attr_str_opt(op, "id")
            && let (Some(src), Some(dst)) = (
                drawing_ir::semantics::edge_endpoint_id(op, 0, value_ids),
                drawing_ir::semantics::edge_endpoint_id(op, 1, value_ids),
            )
        {
            out.push((id.to_string(), src.to_string(), dst.to_string()));
        }
        for region in &op.regions {
            collect_d2_edge_endpoints(&region.ops, value_ids, out);
        }
    }
}

pub(crate) fn d2_parallel_edge_gaps(module: &Module) -> BTreeMap<String, f64> {
    let value_ids = drawing_ir::semantics::value_id_map(module);
    let mut edges = Vec::new();
    collect_d2_edge_endpoints(&module.ops, &value_ids, &mut edges);
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (_, src, dst) in &edges {
        if src == dst {
            *counts.entry((src.clone(), dst.clone())).or_insert(0) += 1;
        } else {
            let key = if src <= dst {
                (src.clone(), dst.clone())
            } else {
                (dst.clone(), src.clone())
            };
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    let mut out = BTreeMap::new();
    for (id, src, dst) in edges {
        let key = if src <= dst {
            (src.clone(), dst.clone())
        } else {
            (dst.clone(), src.clone())
        };
        if counts.get(&key).copied().unwrap_or(0) > 1 {
            out.insert(id, D2_EDGE_LABEL_GAP);
        }
    }
    out
}

pub(crate) fn apply_d2_parallel_edge_gaps(
    ops: &mut [Operation],
    gaps: &BTreeMap<String, f64>,
    horizontal: bool,
) -> bool {
    let mut changed = false;
    for op in ops.iter_mut() {
        if op.name == "diagram.edge"
            && let Some(id) = attr_str_opt(op, "id").map(str::to_string)
            && let Some(gap) = gaps.get(&id)
        {
            let meta = match op.attrs.entry("metadata".to_string()) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(Attr::Dict(BTreeMap::new()))
                }
            };
            let Attr::Dict(meta_map) = meta else {
                continue;
            };
            let size = match meta_map.entry("ir_label_size".to_string()) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(Attr::dict([
                        ("width", Attr::float(0.0)),
                        ("height", Attr::float(0.0)),
                    ]))
                }
            };
            let Attr::Dict(size_map) = size else {
                continue;
            };
            let key = if horizontal { "height" } else { "width" };
            let value = match size_map.get(key) {
                Some(Attr::Float(v)) => *v,
                Some(Attr::Int(v)) => *v as f64,
                _ => 0.0,
            };
            size_map.insert(key.to_string(), Attr::float(value + *gap));
            changed = true;
        }
        for region in op.regions.iter_mut() {
            changed |= apply_d2_parallel_edge_gaps(&mut region.ops, gaps, horizontal);
        }
    }
    changed
}

fn prepare_d2_cluster_label_sizes(ops: &mut [Operation], d2_theme: &D2DocTheme) -> bool {
    let family = if d2_theme.palette.mono {
        "Source Code Pro"
    } else {
        "Source Sans Pro"
    };
    let mut parents: std::collections::BTreeMap<String, Option<String>> = std::collections::BTreeMap::new();
    let mut flat = Vec::new();
    collect_ops(ops, &mut flat);
    for op in &flat {
        if op.name == "diagram.cluster"
            && let Some(id) = attr_str_opt(op, "id")
        {
            parents.insert(id.to_string(), attr_str_opt(op, "parent_id").map(str::to_string));
        }
    }
    let mut sizes: std::collections::BTreeMap<String, (f64, f64)> = std::collections::BTreeMap::new();
    for op in &flat {
        if op.name != "diagram.cluster" {
            continue;
        }
        let Some(id) = attr_str_opt(op, "id") else {
            continue;
        };
        let Some(label) = attr_str_opt(op, "label").filter(|label| !label.is_empty()) else {
            continue;
        };
        let mut depth = 1u32;
        let mut cur = parents.get(id).and_then(|p| p.as_deref());
        while let Some(parent) = cur {
            depth += 1;
            cur = parents.get(parent).and_then(|p| p.as_deref());
        }
        let style_size = attr_dict(op, "style")
            .and_then(|style| style.get("font-size"))
            .and_then(|v| match v {
                Attr::Float(n) if n.is_finite() && *n > 0.0 => Some(*n),
                Attr::Int(n) if *n > 0 => Some(*n as f64),
                Attr::Str(t) => t.trim().parse::<f64>().ok().filter(|n| *n > 0.0),
                _ => None,
            });
        let size = style_size.unwrap_or(match depth {
            1 => 28.0,
            2 => 24.0,
            3 => 20.0,
            _ => 16.0,
        });
        let (w, h) = d2_label_size(label, family, size, false, false);
        sizes.insert(id.to_string(), (w, h));
    }
    apply_cluster_label_sizes(ops, &sizes)
}

fn apply_cluster_label_sizes(
    ops: &mut [Operation],
    sizes: &BTreeMap<String, (f64, f64)>,
) -> bool {
    let mut changed = false;
    for op in ops.iter_mut() {
        for region in op.regions.iter_mut() {
            changed |= apply_cluster_label_sizes(&mut region.ops, sizes);
        }
        if op.name != "diagram.cluster" {
            continue;
        }
        let Some(id) = attr_str_opt(op, "id").map(str::to_string) else {
            continue;
        };
        let Some(&(w, h)) = sizes.get(&id) else {
            continue;
        };
        let Some(Attr::Dict(d2)) = op.attrs.get_mut("d2_cluster") else {
            continue;
        };
        let Some(Attr::Dict(props)) = d2.get_mut("props") else {
            continue;
        };
        for (key, value) in [
            ("label-width", Attr::str(format!("{w}"))),
            ("label-height", Attr::str(format!("{h}"))),
        ] {
            if props.get(key) != Some(&value) {
                props.insert(key.to_string(), value);
                changed = true;
            }
        }
    }
    changed
}

fn d2_edge_is_reverse_arrow(op: &Operation) -> bool {
    let d2_edge = attr_dict(op, "d2_edge");
    let arrow = d2_edge
        .and_then(|map| attr_str_opt_from(map, "arrow"))
        .unwrap_or("->");
    let src_arrow = arrow.starts_with('<') || arrow.starts_with('*');
    let dst_arrow = arrow.ends_with('>') || arrow.ends_with('*');
    src_arrow && !dst_arrow
}

fn swap_d2_reverse_edge_operands(ops: &mut [Operation]) -> bool {
    let mut changed = false;
    for op in ops.iter_mut() {
        for region in op.regions.iter_mut() {
            changed |= swap_d2_reverse_edge_operands(&mut region.ops);
        }
        if op.name == "diagram.edge"
            && op.operands.len() == 2
            && op.operand_types.len() == 2
            && d2_edge_is_reverse_arrow(op)
        {
            op.operands.swap(0, 1);
            op.operand_types.swap(0, 1);
            changed = true;
        }
    }
    changed
}

fn prepare_d2_ops(
    ops: &mut [Operation],
    d2_theme: Option<&D2DocTheme>,
) -> bool {
    let mut changed = false;
    for op in ops.iter_mut() {
        for region in op.regions.iter_mut() {
            changed |= prepare_d2_ops(&mut region.ops, d2_theme);
        }
        match op.name.as_str() {
            "diagram.node" => {
                if op.attrs.contains_key("geometry") {
                    continue;
                }
                let family = d2_theme
                    .map(|theme| {
                        if theme.palette.mono {
                            "Source Code Pro"
                        } else {
                            "Source Sans Pro"
                        }
                    })
                    .unwrap_or("Source Sans Pro");
                if let Some((w, h)) = d2_node_size(op, family) {
                    let size = Attr::dict([("width", Attr::float(w)), ("height", Attr::float(h))]);
                    if op.attrs.get("size") != Some(&size) {
                        op.attrs.insert("size".to_string(), size);
                        changed = true;
                    }
                }
            }
            "diagram.edge" => {
                let family = d2_theme
                    .map(|theme| {
                        if theme.palette.mono {
                            "Source Code Pro"
                        } else {
                            "Source Sans Pro"
                        }
                    })
                    .unwrap_or("Source Sans Pro");
                if let Some((w, h)) = d2_edge_label_size(op, family) {
                    changed |= ensure_dict_entry(
                        op,
                        "metadata",
                        "ir_label_size",
                        Attr::dict([("width", Attr::float(w)), ("height", Attr::float(h))]),
                    );
                }
            }
            _ => {}
        }
    }
    changed
}

pub(crate) fn d2_root_rankdir(module: &Module) -> Option<RankDir> {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    for op in ops {
        if op.name == "d2.metadata"
            && let Some(meta) = attr_dict(op, "metadata")
            && let Some(dir) = attr_str_opt_from(meta, "direction")
        {
            return Some(match dir.trim().to_ascii_lowercase().as_str() {
                "right" | "lr" => RankDir::Lr,
                "left" | "rl" => RankDir::Rl,
                "up" | "bt" => RankDir::Bt,
                _ => RankDir::Tb,
            });
        }
    }
    None
}

/// Root-level D2 grid properties (`grid-rows`, `grid-columns`, gaps).
///
/// D2 stores them in `d2.metadata.root_props`; the grid layout engine reads
/// them from graph attributes, so the shared lowering forwards them through
/// `engine_specific` when the root container itself is a grid.
pub(crate) fn d2_root_grid_props(module: &Module) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    for &op in &ops {
        if op.name != "d2.metadata" {
            continue;
        }
        let Some(root) = attr_dict(op, "metadata").and_then(|m| attr_dict_from(m, "root_props"))
        else {
            continue;
        };
        for key in [
            "grid-rows",
            "grid-columns",
            "grid-gap",
            "horizontal-gap",
            "vertical-gap",
            "gap",
        ] {
            let value = match root.get(key) {
                Some(Attr::Str(text)) if !text.trim().is_empty() => Some(text.trim().to_string()),
                Some(Attr::Int(n)) => Some(n.to_string()),
                Some(Attr::Float(n)) if n.is_finite() => Some(format_f64(*n)),
                _ => None,
            };
            if let Some(value) = value {
                out.insert(key.to_string(), value);
            }
        }
    }
    // A board whose top-level children are all grid panels uses the grid
    // engine at the root as a one-row wrapper; each panel is laid out
    // recursively from its own track attributes, matching D2's nested grid
    // boarding (the outer board behaves like a dagre rank with nodesep 60).
    if out.is_empty() && d2_root_grid_fallback(&ops) {
        out.insert("grid-rows".to_string(), "1".to_string());
        out.insert("grid-gap".to_string(), "60".to_string());
    }
    out
}

/// True when the D2 document root declares `shape: sequence_diagram`.
///
/// D2 runs its sequence layout engine for a root board with that shape
/// (`d2layouts/d2sequence`) instead of the node/edge dagre engine.
pub(crate) fn d2_root_is_sequence(module: &Module) -> bool {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    for &op in &ops {
        if op.name != "d2.metadata" {
            continue;
        }
        let Some(meta) = attr_dict(op, "metadata") else {
            continue;
        };
        let shape = attr_str_opt_from(meta, "shape").or_else(|| {
            attr_dict_from(meta, "root_props").and_then(|root| attr_str_opt_from(root, "shape"))
        });
        if let Some(shape) = shape {
            let normalized = shape.trim().replace('-', "_").to_ascii_lowercase();
            if normalized == "sequence_diagram" || normalized == "sequence" {
                return true;
            }
        }
    }
    false
}

/// True when the root board has no top-level nodes and every top-level
/// container is a grid panel.
pub(crate) fn d2_root_grid_fallback(ops: &[&Operation]) -> bool {
    let mut top_nodes = 0usize;
    let mut grid_panels = 0usize;
    let mut plain_panels = 0usize;
    for op in ops {
        let parent = attr_str_opt(op, "parent_id");
        if parent.is_some() {
            continue;
        }
        match op.name.as_str() {
            "diagram.node" => top_nodes += 1,
            "diagram.cluster"
                if d2_object_prop(op, "grid-rows").is_some()
                    || d2_object_prop(op, "grid-columns").is_some() =>
            {
                grid_panels += 1;
            }
            "diagram.cluster" => plain_panels += 1,
            _ => {}
        }
    }
    top_nodes == 0 && plain_panels == 0 && grid_panels >= 1
}

pub(crate) fn max_edge_label_size(module: &Module, profile: DialectProfile) -> (f64, f64) {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let mut max_w = 0.0f64;
    let mut max_h = 0.0f64;
    for op in ops {
        if op.name != "diagram.edge" {
            continue;
        }
        let size = match profile {
            DialectProfile::D2 => {
                let doc_theme = d2_doc_theme(module);
                let family = if doc_theme.palette.mono {
                    "Source Code Pro"
                } else {
                    "Source Sans Pro"
                };
                d2_edge_label_size(op, family)
            }
            _ => None,
        };
        if let Some((w, h)) = size {
            max_w = max_w.max(w);
            max_h = max_h.max(h);
        }
    }
    (max_w, max_h)
}

pub(crate) struct D2RootStyle {
    pub background_fill: String,
    pub background_stroke: String,
    pub root_stroke_width: f64,
    pub root_stroke_dash: Option<f64>,
    pub root_radius: f64,
    pub root_double_border: bool,
    pub root_fill_pattern: Option<String>,
}

pub(crate) struct D2EmitRootGeometry {
    pub half_stroke: f64,
    pub offset: f64,
    pub shift: f64,
    pub dash_attr: Option<String>,
}

impl D2RootStyle {
    pub(crate) fn emit_geometry(&self) -> D2EmitRootGeometry {
        let half_stroke = if self.root_stroke_width > 0.0 {
            (self.root_stroke_width / 2.0).ceil()
        } else {
            0.0
        };
        let offset = if self.root_double_border { 5.0 } else { 0.0 };
        let shift = if self.root_double_border {
            4.0 * half_stroke + offset
        } else {
            2.0 * half_stroke
        };
        let dash_attr = self.root_stroke_dash.map(|dash| {
            let scale = (-0.6 * self.root_stroke_width + 10.6).log10() * 0.5 + 0.5;
            let scaled_dash = self.root_stroke_width * dash;
            let gap = scale * scaled_dash;
            format!("{:.6}, {:.6}", scaled_dash, gap)
        });
        D2EmitRootGeometry {
            half_stroke,
            offset,
            shift,
            dash_attr,
        }
    }

    fn with_default(default_fill: &str) -> Self {
        D2RootStyle {
            background_fill: default_fill.to_string(),
            background_stroke: "none".to_string(),
            root_stroke_width: 0.0,
            root_stroke_dash: None,
            root_radius: 0.0,
            root_double_border: false,
            root_fill_pattern: None,
        }
    }
}

pub(crate) fn d2_emit_theme(
    profile: DialectProfile,
    module: &Module,
    ops: &[&Operation],
    base_theme: DialectTheme,
) -> (D2DocTheme, DialectTheme, D2RootStyle) {
    let doc = d2_doc_theme(module);
    let mut theme = base_theme;
    if profile == DialectProfile::D2 {
        doc.apply_to_theme(&mut theme);
    }
    let style = if profile == DialectProfile::D2 {
        d2_root_style(ops, &doc.palette.n7)
    } else {
        d2_root_style(&[], &theme.background)
    };
    (doc, theme, style)
}

pub(crate) fn d2_emit_node_fill_stroke<'a>(
    profile: DialectProfile,
    op: Option<&'a Operation>,
    shape_key: &str,
    level: u32,
    palette: &'a D2Palette,
    theme: &'a DialectTheme,
) -> (std::borrow::Cow<'a, str>, std::borrow::Cow<'a, str>, f64) {
    if profile == DialectProfile::D2 {
        let bump_dash = op
            .and_then(|op| style_f64(op, "stroke-dash"))
            .filter(|v| v.is_finite() && *v > 0.0);
        (
            d2_fill_for(op, shape_key, level, false, palette.b6.as_str(), palette),
            d2_stroke_for(op, shape_key, bump_dash, palette.b1.as_str(), palette),
            if shape_key.contains("sequence") {
                0.0
            } else {
                op.and_then(|op| style_f64(op, "stroke-width"))
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .unwrap_or(theme.stroke_width)
            },
        )
    } else {
        let fill = op
            .and_then(|op| style_color_cow(op, "fill"))
            .unwrap_or(std::borrow::Cow::Borrowed(theme.fill));
        let stroke = op
            .and_then(|op| style_color_cow(op, "stroke"))
            .unwrap_or(std::borrow::Cow::Borrowed(theme.stroke));
        let width = op
            .and_then(|op| style_f64(op, "stroke-width"))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(theme.stroke_width);
        (fill, stroke, width)
    }
}

pub(crate) fn d2_emit_node_opacity(profile: DialectProfile, op: Option<&Operation>) -> f64 {
    if profile == DialectProfile::D2 {
        op.and_then(|op| style_f64(op, "opacity"))
            .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
            .unwrap_or(1.0)
    } else {
        1.0
    }
}

pub(crate) fn d2_node_label_prepass(
    profile: DialectProfile,
    node_boxes: &BTreeMap<String, (f64, f64, f64, f64)>,
    node_ops: &BTreeMap<String, &Operation>,
    node_shapes: &BTreeMap<String, String>,
    cluster_parent_map: &BTreeMap<String, String>,
    theme: &DialectTheme,
) -> BTreeMap<String, ((f64, f64, f64, f64), &'static str)> {
    let mut out = BTreeMap::new();
    if profile != DialectProfile::D2 {
        return out;
    }
    for (id, bbox) in node_boxes {
        let Some(op) = node_ops.get(id).copied() else {
            continue;
        };
        let shape = node_shapes.get(id).map(String::as_str).unwrap_or("rect");
        let level = d2_node_level(Some(op), cluster_parent_map);
        if let Some(label) = d2_node_label_info(
            Some(op),
            shape,
            bbox.2,
            bbox.3,
            theme.font_size,
            theme,
            false,
            level,
        ) && let Some(box_) = d2_outside_label_box(*bbox, label)
        {
            out.insert(id.clone(), box_);
        }
    }
    out
}

pub(crate) struct D2ClusterPrepass {
    pub raw_boxes: BTreeMap<String, (f64, f64, f64, f64)>,
    pub boxes: BTreeMap<String, (f64, f64, f64, f64)>,
    pub stroke_widths: BTreeMap<String, f64>,
    pub shapes: BTreeMap<String, String>,
    pub label_boxes: BTreeMap<String, ((f64, f64, f64, f64), &'static str)>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn d2_cluster_prepass(
    profile: DialectProfile,
    layout: &LayoutResult,
    cluster_ops: &BTreeMap<String, &Operation>,
    plan: Option<&D2Plan>,
    cluster_parent_map: &BTreeMap<String, String>,
    theme: &DialectTheme,
    ox: f64,
    oy: f64,
    flip_height: f64,
) -> D2ClusterPrepass {
    let mut out = D2ClusterPrepass {
        raw_boxes: BTreeMap::new(),
        boxes: BTreeMap::new(),
        stroke_widths: BTreeMap::new(),
        shapes: BTreeMap::new(),
        label_boxes: BTreeMap::new(),
    };
    if profile != DialectProfile::D2 {
        return out;
    }
    for cluster in &layout.clusters {
        let y = cluster.y + cluster.height;
        let top = if flip_height > 0.0 {
            flip_height - y + oy
        } else {
            y + oy
        };
        out.raw_boxes.insert(
            cluster.id.clone(),
            (
                cluster.x + ox,
                top,
                cluster.width.max(1.0),
                cluster.height.max(1.0),
            ),
        );
    }
    if let Some(plan) = plan {
        for (id, box_) in &plan.clusters {
            out.boxes.insert(
                id.clone(),
                (box_.x + ox, box_.y + oy, box_.w.max(1.0), box_.h.max(1.0)),
            );
        }
    }
    for (id, op) in cluster_ops {
        let stroke_width = op
            .attrs
            .get("style")
            .and_then(|style| match style {
                Attr::Dict(map) => match map.get("stroke-width") {
                    Some(Attr::Float(v)) => Some(*v),
                    Some(Attr::Int(v)) => Some(*v as f64),
                    Some(Attr::Str(s)) => s.trim().parse::<f64>().ok(),
                    _ => None,
                },
                _ => None,
            })
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(theme.stroke_width);
        out.stroke_widths.insert((*id).clone(), stroke_width);
        let shape = d2_cluster_shape(Some(op));
        out.shapes.insert((*id).clone(), shape.clone());
        if let Some(bbox) = out.boxes.get(id.as_str()).copied() {
            let level = d2_cluster_level(id, cluster_parent_map);
            if let Some(label) = d2_node_label_info(
                Some(op),
                &shape,
                bbox.2,
                bbox.3,
                theme.font_size,
                theme,
                true,
                level,
            ) && let Some(box_) = d2_outside_label_box(bbox, label)
            {
                out.label_boxes.insert((*id).clone(), box_);
            }
        }
    }
    out
}

pub(crate) struct D2EmitEdgeStyle {
    pub stroke: String,
    pub width: f64,
    pub opacity: f64,
    pub animated: bool,
    pub dash: Option<String>,
    pub dash_offset: Option<String>,
}

pub(crate) fn d2_emit_edge_style(
    profile: DialectProfile,
    op: Option<&Operation>,
    palette: &D2Palette,
    theme: &DialectTheme,
) -> D2EmitEdgeStyle {
    let stroke = op
        .and_then(|op| edge_style_raw(op, "stroke"))
        .map(|value| value.into_owned())
        .unwrap_or_else(|| {
            if profile == DialectProfile::D2 {
                palette.b1.clone()
            } else {
                theme.edge_color.to_string()
            }
        });
    let width = op
        .and_then(|op| edge_style_f64(op, "stroke-width"))
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(theme.edge_width);
    let opacity = if profile == DialectProfile::D2 {
        op.and_then(|op| edge_style_f64(op, "opacity"))
            .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
            .unwrap_or(1.0)
    } else {
        1.0
    };
    let animated = op.is_some_and(|op| edge_style_bool(op, "animated", false));
    let mut dash_offset = None;
    let dash = if profile == DialectProfile::D2 {
        op.and_then(|op| edge_style_f64(op, "stroke-dash"))
            .filter(|value| value.is_finite() && *value > 0.0)
            .or_else(|| animated.then_some(5.0))
            .map(|dash| {
                let scale = (-0.6 * width + 10.6).log10() * 0.5 + 0.5;
                let scaled = width * dash;
                let gap = scale * scaled;
                if animated {
                    dash_offset = Some(format!("{:.6}", -10.0 * (scaled + gap)));
                }
                format!("{:.6}, {:.6}", scaled, gap)
            })
    } else {
        None
    };
    D2EmitEdgeStyle {
        stroke,
        width,
        opacity,
        animated,
        dash,
        dash_offset,
    }
}

pub(crate) fn d2_has_non_graph_ops(profile: DialectProfile, ops: &[&Operation]) -> bool {
    ops.iter().any(|op| {
        if profile == DialectProfile::D2 {
            matches!(op.name.as_str(), "plantuml.extension" | "plantuml.metadata")
        } else {
            matches!(
                op.name.as_str(),
                "diagram.table"
                    | "diagram.chart"
                    | "diagram.text"
                    | "plantuml.extension"
                    | "plantuml.metadata"
            )
        }
    })
}

pub(crate) fn d2_root_style(ops: &[&Operation], default_fill: &str) -> D2RootStyle {
    let mut style = D2RootStyle::with_default(default_fill);
    let root_props = ops
        .iter()
        .find(|op| op.name == "d2.metadata")
        .and_then(|op| attr_dict(op, "metadata"))
        .and_then(|meta| attr_dict_from(meta, "root_props"));
    let Some(root_props) = root_props else {
        return style;
    };
    if let Some(fill) = attr_str_opt_from(root_props, "style.fill") {
        style.background_fill = fill.to_string();
    }
    if let Some(stroke) = attr_str_opt_from(root_props, "style.stroke") {
        style.background_stroke = stroke.to_string();
    }
    if let Some(sw) = attr_str_opt_from(root_props, "style.stroke-width")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
    {
        style.root_stroke_width = sw;
    }
    if let Some(dash) = attr_str_opt_from(root_props, "style.stroke-dash")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
    {
        style.root_stroke_dash = Some(dash);
    }
    if let Some(radius) = attr_str_opt_from(root_props, "style.border-radius")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
    {
        style.root_radius = radius;
    }
    if let Some(double) = attr_str_opt_from(root_props, "style.double-border") {
        style.root_double_border = double.eq_ignore_ascii_case("true");
    }
    if let Some(pattern) = attr_str_opt_from(root_props, "style.fill-pattern") {
        let kind = pattern.trim().to_ascii_lowercase();
        if !kind.is_empty() && kind != "none" {
            style.root_fill_pattern = Some(kind);
        }
    }
    style
}

pub(crate) fn layout_input_module(module: &Module) -> Option<Module> {
    let mut ops = module.ops.clone();
    let doc_theme = d2_doc_theme(module);
    let mut profile_changed = prepare_d2_ops(&mut ops, Some(&doc_theme));
    profile_changed |= swap_d2_reverse_edge_operands(&mut ops);
    profile_changed |= prepare_d2_cluster_label_sizes(&mut ops, &doc_theme);
    let gaps = d2_parallel_edge_gaps(module);
    if !gaps.is_empty() {
        let horizontal = matches!(d2_root_rankdir(module), Some(RankDir::Lr | RankDir::Rl));
        profile_changed |= apply_d2_parallel_edge_gaps(&mut ops, &gaps, horizontal);
    }
    let (ops, sanitized) = crate::dialect::sanitize_ops(&ops);
    (profile_changed || sanitized).then(|| Module::new(ops))
}

pub(crate) fn layout_options(module: &Module, base: &LayoutEngineOptions) -> LayoutEngineOptions {
    let mut options = base.clone();
    options.nodesep = 60.0;
    options.edgesep = 20.0;
    options.engine_specific.insert(
        "tie_keep_first".to_string(),
        drawing_ir::EngineValue::Bool(true),
    );
    options.engine_specific.insert(
        "fixed_node_sizes".to_string(),
        drawing_ir::EngineValue::Bool(true),
    );
    options.engine_specific.insert(
        "d2_cluster_order".to_string(),
        drawing_ir::EngineValue::Bool(true),
    );
    options.engine_specific.insert(
        "d2-grid-resize".to_string(),
        drawing_ir::EngineValue::Bool(true),
    );
    for (key, value) in d2_root_grid_props(module) {
        options
            .engine_specific
            .insert(key, drawing_ir::EngineValue::Str(value));
    }
    if let Some(rankdir) = d2_root_rankdir(module) {
        options.rankdir = rankdir;
    }
    let (max_w, max_h) = max_edge_label_size(module, DialectProfile::D2);
    options.ranksep = if matches!(options.rankdir, RankDir::Lr | RankDir::Rl) {
        100.0f64.max(max_w + 40.0)
    } else {
        100.0f64.max(max_h + 40.0)
    };
    options
}

pub(crate) fn d2_emit_flip_height(d2_flip: Option<f64>, layout: &LayoutResult) -> f64 {
    d2_flip.unwrap_or_else(|| {
        if layout.nodes.is_empty() {
            0.0
        } else {
            d2_flip_height(layout)
        }
    })
}

pub(crate) fn layout_flip(layout: &LayoutResult) -> Option<f64> {
    if layout.nodes.is_empty() {
        None
    } else {
        Some(d2_flip_height(layout))
    }
}

pub(crate) fn adjust_layout(module: &Module, result: &mut LayoutResult, flip_height: Option<f64>) {
    if let Some(flip_height) = flip_height {
        d2_adjust_layout_result(module, DialectProfile::D2, result, flip_height);
    }
}

pub(crate) fn d2_segment_intersection(u0: Point, u1: Point, v0: Point, v1: Point) -> Option<Point> {
    let udx = u1.x - u0.x;
    let vdx = v1.x - v0.x;
    let uvdx = v0.x - u0.x;
    let udy = u1.y - u0.y;
    let vdy = v1.y - v0.y;
    let uvdy = v0.y - u0.y;
    let denom = udy * vdx - udx * vdy;
    if denom == 0.0 {
        return None;
    }
    let s = (vdx * uvdy - vdy * uvdx) / denom;
    let t = (udx * uvdy - udy * uvdx) / denom;
    if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
        return None;
    }
    Some(Point::new(
        u0.x + (s * udx).round(),
        u0.y + (s * udy).round(),
    ))
}

pub(crate) fn d2_box_intersections(
    bbox: (f64, f64, f64, f64),
    start: Point,
    end: Point,
) -> Vec<Point> {
    let (x, y, w, h) = bbox;
    let tl = Point::new(x, y);
    let tr = Point::new(x + w, y);
    let br = Point::new(x + w, y + h);
    let bl = Point::new(x, y + h);
    let mut pts = Vec::new();
    for (a, b) in [(tl, tr), (tr, br), (br, bl), (bl, tl)] {
        if let Some(p) = d2_segment_intersection(start, end, a, b) {
            pts.push(p);
        }
    }
    pts
}

fn d2_chop_route_once(
    points: &[Point],
    src_box: (f64, f64, f64, f64),
    dst_box: (f64, f64, f64, f64),
    same_node: bool,
) -> Vec<Point> {
    let mut pts = points.to_vec();
    if pts.len() < 2 {
        return pts;
    }
    if !same_node {
        let mut start_index = 0usize;
        let mut end_index = pts.len() - 1;
        let mut start = pts[0];
        let mut end = pts[end_index];
        for i in 1..pts.len() {
            let seg_a = pts[i - 1];
            let seg_b = pts[i];
            let src_ints = d2_box_intersections(src_box, seg_a, seg_b);
            if let Some(p) = src_ints.first() {
                start = *p;
                start_index = i - 1;
            }
            let dst_ints = d2_box_intersections(dst_box, seg_a, seg_b);
            if let Some(p) = dst_ints.first() {
                end = *p;
                end_index = i;
                break;
            }
        }
        pts = pts[start_index..=end_index].to_vec();
        pts[0] = start;
        let last = pts.len() - 1;
        pts[last] = end;
    }
    pts
}

pub(crate) fn d2_postprocess_route(
    points: &[Point],
    src_box: (f64, f64, f64, f64),
    dst_box: (f64, f64, f64, f64),
    same_node: bool,
) -> Vec<Point> {
    let mut pts = d2_chop_route_once(points, src_box, dst_box, same_node);
    if pts.len() >= 2 {
        let last = pts.len() - 1;
        let src_ints = d2_box_intersections(src_box, pts[1], pts[0]);
        if let Some(p) = src_ints.first() {
            pts[0] = *p;
        }
        let dst_ints = d2_box_intersections(dst_box, pts[last - 1], pts[last]);
        if let Some(p) = dst_ints.first() {
            pts[last] = *p;
        }
    }
    pts
}

pub(crate) fn d2_trace_shape_is_rect(shape: &str) -> bool {
    matches!(
        shape,
        "" | "rect"
            | "rectangle"
            | "square"
            | "real-square"
            | "image"
            | "text"
            | "code"
            | "class"
            | "sql_table"
            | "table"
    )
}

pub(crate) fn d2_path_number(tokens: &mut std::slice::Iter<'_, &str>) -> Option<f64> {
    tokens.next()?.parse::<f64>().ok()
}

pub(crate) fn d2_path_perimeter(
    shape: &str,
    bbox: (f64, f64, f64, f64),
) -> (
    Vec<(Point, Point)>,
    Vec<[Point; 4]>,
    Option<(Point, f64, f64)>,
) {
    let (x, y, w, h) = bbox;
    if matches!(shape, "oval" | "circle") {
        return (
            Vec::new(),
            Vec::new(),
            Some((Point::new(x + w / 2.0, y + h / 2.0), w / 2.0, h / 2.0)),
        );
    }
    let paths = d2_shape_paths(shape, x, y, w, h);
    let mut lines = Vec::new();
    let mut cubics = Vec::new();
    for path in paths {
        let toks: Vec<&str> = path.split_whitespace().collect();
        let mut it = toks.iter();
        let mut cur = Point::new(0.0, 0.0);
        let mut start = cur;
        while let Some(cmd) = it.next() {
            match *cmd {
                "M" => {
                    if let (Some(px), Some(py)) = (d2_path_number(&mut it), d2_path_number(&mut it))
                    {
                        cur = Point::new(px, py);
                        start = cur;
                    }
                }
                "L" => {
                    if let (Some(px), Some(py)) = (d2_path_number(&mut it), d2_path_number(&mut it))
                    {
                        let p = Point::new(px, py);
                        if p != cur {
                            lines.push((cur, p));
                        }
                        cur = p;
                    }
                }
                "H" => {
                    if let Some(px) = d2_path_number(&mut it) {
                        let p = Point::new(px, cur.y);
                        if p != cur {
                            lines.push((cur, p));
                        }
                        cur = p;
                    }
                }
                "V" => {
                    if let Some(py) = d2_path_number(&mut it) {
                        let p = Point::new(cur.x, py);
                        if p != cur {
                            lines.push((cur, p));
                        }
                        cur = p;
                    }
                }
                "C" => {
                    let vals = [
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                    ];
                    if let [Some(x1), Some(y1), Some(x2), Some(y2), Some(x3), Some(y3)] = vals {
                        let p0 = cur;
                        let p1 = Point::new(x1, y1);
                        let p2 = Point::new(x2, y2);
                        let p3 = Point::new(x3, y3);
                        cubics.push([p0, p1, p2, p3]);
                        cur = p3;
                    }
                }
                "Z" => {
                    if cur != start {
                        lines.push((cur, start));
                    }
                    cur = start;
                }
                _ => {}
            }
        }
    }
    (lines, cubics, None)
}

pub(crate) fn d2_trace_line_hits(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let ex = d.x - c.x;
    let ey = d.y - c.y;
    let denom = dy * ex - dx * ey;
    if denom == 0.0 {
        return None;
    }
    let ux = c.x - a.x;
    let uy = c.y - a.y;
    let s = (ex * uy - ey * ux) / denom;
    let t = (dx * uy - dy * ux) / denom;
    if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
        return None;
    }
    Some(Point::new(a.x + s * dx, a.y + s * dy))
}

pub(crate) fn d2_ellipse_hits(
    center: Point,
    rx: f64,
    ry: f64,
    seg_a: Point,
    seg_b: Point,
) -> Vec<Point> {
    let mut out = Vec::new();
    if rx <= 0.0 || ry <= 0.0 {
        return out;
    }
    let x1 = seg_a.x - center.x;
    let y1 = seg_a.y - center.y;
    let x2 = seg_b.x - center.x;
    let y2 = seg_b.y - center.y;
    let a2 = rx * rx;
    let b2 = ry * ry;
    if x1 == x2 {
        let disc = a2 - x1 * x1;
        if disc < 0.0 {
            return out;
        }
        let iy = ry * disc.sqrt() / rx;
        let is_on = |py: f64| {
            let mut ys = [py, y1, y2];
            ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            ys[1] == py
        };
        if is_on(iy) {
            out.push(Point::new(x1 + center.x, iy + center.y));
        }
        if iy != 0.0 && is_on(-iy) {
            out.push(Point::new(x1 + center.x, -iy + center.y));
        }
        return out;
    }
    let m = (y2 - y1) / (x2 - x1);
    let c = y1 - m * x1;
    let denom = a2 * m * m + b2;
    let inner = a2 * b2 * (denom - c * c);
    if inner < -1e-6 {
        return out;
    }
    let root = inner.max(0.0).sqrt();
    let i1 = Point::new((-m * c * a2 + root) / denom, (c * b2 + m * root) / denom);
    let i2 = Point::new((-m * c * a2 - root) / denom, (c * b2 - m * root) / denom);
    let is_on = |p: Point| {
        let dx = x2 - x1;
        let dy = y2 - y1;
        let len2 = dx * dx + dy * dy;
        if len2 == 0.0 {
            return false;
        }
        let t = ((p.x - x1) * dx + (p.y - y1) * dy) / len2;
        (-1e-6..=1.0 + 1e-6).contains(&t)
    };
    if is_on(i1) {
        out.push(Point::new(i1.x + center.x, i1.y + center.y));
    }
    if (i1.x - i2.x).abs() > 1e-9 && is_on(i2) {
        out.push(Point::new(i2.x + center.x, i2.y + center.y));
    }
    out
}

pub(crate) fn d2_trace_to_shape_border(
    shape: &str,
    bbox: (f64, f64, f64, f64),
    rect_point: Point,
    prev_point: Point,
) -> Option<Point> {
    if d2_trace_shape_is_rect(shape) {
        return None;
    }
    let (_, _, w, h) = bbox;
    let mut scale_size = w;
    if prev_point.x == rect_point.x {
        scale_size = h;
    }
    let vx = rect_point.x - prev_point.x;
    let vy = rect_point.y - prev_point.y;
    let len = (vx * vx + vy * vy).sqrt();
    if len == 0.0 {
        return None;
    }
    let new_len = len + scale_size;
    let extended_end = Point::new(
        prev_point.x + vx / len * new_len,
        prev_point.y + vy / len * new_len,
    );
    let (lines, cubics, ellipse) = d2_path_perimeter(shape, bbox);
    let mut closest: Option<(f64, Point)> = None;
    let mut consider = |p: Point| {
        let dx = rect_point.x - p.x;
        let dy = rect_point.y - p.y;
        let d = (dx * dx + dy * dy).sqrt();
        if closest.as_ref().is_none_or(|(best, _)| d < *best) {
            closest = Some((d, p));
        }
    };
    if let Some((center, rx, ry)) = ellipse {
        for p in d2_ellipse_hits(center, rx, ry, prev_point, extended_end) {
            consider(p);
        }
    }
    for (a, b) in lines {
        if let Some(p) = d2_segment_intersection(a, b, prev_point, extended_end) {
            consider(p);
        }
    }
    for cp in cubics {
        let mut prev = cp[0];
        for step in 1..=24 {
            let t = step as f64 / 24.0;
            let u = 1.0 - t;
            let p = Point::new(
                u * u * u * cp[0].x
                    + 3.0 * u * u * t * cp[1].x
                    + 3.0 * u * t * t * cp[2].x
                    + t * t * t * cp[3].x,
                u * u * u * cp[0].y
                    + 3.0 * u * u * t * cp[1].y
                    + 3.0 * u * t * t * cp[2].y
                    + t * t * t * cp[3].y,
            );
            if let Some(hit) = d2_trace_line_hits(prev, p, prev_point, extended_end) {
                consider(hit);
            }
            prev = p;
        }
    }
    let (_, p) = closest?;
    let px = (p.x as f32) as f64;
    let py = (p.y as f32) as f64;
    Some(Point::new(px.round(), py.round()))
}

pub(crate) fn d2_outside_label_box(
    bbox: (f64, f64, f64, f64),
    label: (f64, f64, &str),
) -> Option<((f64, f64, f64, f64), &'static str)> {
    let (x, y, w, h) = bbox;
    let (lw, lh, pos) = label;
    if !pos.starts_with("OUTSIDE") {
        return None;
    }
    let pos_static = match pos {
        "OUTSIDE_TOP_LEFT" => "OUTSIDE_TOP_LEFT",
        "OUTSIDE_TOP_CENTER" => "OUTSIDE_TOP_CENTER",
        "OUTSIDE_TOP_RIGHT" => "OUTSIDE_TOP_RIGHT",
        "OUTSIDE_LEFT_TOP" => "OUTSIDE_LEFT_TOP",
        "OUTSIDE_LEFT_MIDDLE" => "OUTSIDE_LEFT_MIDDLE",
        "OUTSIDE_LEFT_BOTTOM" => "OUTSIDE_LEFT_BOTTOM",
        "OUTSIDE_RIGHT_TOP" => "OUTSIDE_RIGHT_TOP",
        "OUTSIDE_RIGHT_MIDDLE" => "OUTSIDE_RIGHT_MIDDLE",
        "OUTSIDE_RIGHT_BOTTOM" => "OUTSIDE_RIGHT_BOTTOM",
        "OUTSIDE_BOTTOM_LEFT" => "OUTSIDE_BOTTOM_LEFT",
        "OUTSIDE_BOTTOM_CENTER" => "OUTSIDE_BOTTOM_CENTER",
        "OUTSIDE_BOTTOM_RIGHT" => "OUTSIDE_BOTTOM_RIGHT",
        _ => return None,
    };
    let (lx, ly) = d2_label_top_left(pos_static, x, y, w, h, lw, lh);
    Some(((lx - 5.0, ly, lw + 10.0, lh), pos_static))
}

pub(crate) fn d2_outer_label_hit(
    bbox: (f64, f64, f64, f64),
    pos: &str,
    from: Point,
    to: Point,
) -> Option<Point> {
    let hits = d2_box_intersections(bbox, from, to);
    if hits.is_empty() {
        return None;
    }
    let mut sorted = hits;
    match pos {
        "OUTSIDE_TOP_LEFT" | "OUTSIDE_TOP_CENTER" | "OUTSIDE_TOP_RIGHT" => {
            sorted.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
        }
        "OUTSIDE_BOTTOM_LEFT" | "OUTSIDE_BOTTOM_CENTER" | "OUTSIDE_BOTTOM_RIGHT" => {
            sorted.sort_by(|a, b| b.y.partial_cmp(&a.y).unwrap_or(std::cmp::Ordering::Equal));
        }
        "OUTSIDE_LEFT_TOP" | "OUTSIDE_LEFT_MIDDLE" | "OUTSIDE_LEFT_BOTTOM" => {
            sorted.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        }
        "OUTSIDE_RIGHT_TOP" | "OUTSIDE_RIGHT_MIDDLE" | "OUTSIDE_RIGHT_BOTTOM" => {
            sorted.sort_by(|a, b| b.x.partial_cmp(&a.x).unwrap_or(std::cmp::Ordering::Equal));
        }
        _ => {}
    }
    sorted.first().copied()
}

pub(crate) fn d2_modifier_offset(op: Option<&Operation>) -> (f64, f64) {
    let mut offset = 0.0;
    if d2_style_flag(op, "3d") {
        offset += 15.0;
    }
    if d2_style_flag(op, "multiple") {
        offset += 10.0;
    }
    (offset, offset)
}

pub(crate) fn d2_shift_trace_box(
    bbox: (f64, f64, f64, f64),
    modifier: (f64, f64),
    endpoint: Point,
) -> Option<(f64, f64, f64, f64)> {
    let (dx, dy) = modifier;
    let (x, y, w, h) = bbox;
    if (dx != 0.0 || dy != 0.0) && endpoint.x > x + dx && endpoint.y < y + h - dy {
        Some((x + dx, y - dy, w, h))
    } else {
        None
    }
}

pub(crate) fn d2_point_in_box(p: Point, bbox: (f64, f64, f64, f64)) -> bool {
    let (x, y, w, h) = bbox;
    !(p.x < x || x + w < p.x || p.y < y || y + h < p.y)
}

pub(crate) fn d2_shift_label_box(
    label: Option<((f64, f64, f64, f64), &str)>,
    shape_box: Option<(f64, f64, f64, f64)>,
    modifier: (f64, f64),
    endpoint: Point,
) -> Option<((f64, f64, f64, f64), &str)> {
    let (bbox, pos) = label?;
    let (dx, dy) = modifier;
    let shifted = shape_box.is_some_and(|shape| {
        (dx != 0.0 || dy != 0.0) && endpoint.x > shape.0 + dx && endpoint.y < shape.1 + shape.3 - dy
    });
    if shifted {
        Some(((bbox.0 + dx, bbox.1 - dy, bbox.2, bbox.3), pos))
    } else {
        Some((bbox, pos))
    }
}

pub(crate) fn d2_trace_route_ends(
    route: &mut Vec<Point>,
    src_shape: Option<&str>,
    dst_shape: Option<&str>,
    src_box: Option<(f64, f64, f64, f64)>,
    dst_box: Option<(f64, f64, f64, f64)>,
    src_label: Option<((f64, f64, f64, f64), &str)>,
    dst_label: Option<((f64, f64, f64, f64), &str)>,
    src_modifier: (f64, f64),
    dst_modifier: (f64, f64),
) {
    if route.len() < 2 {
        return;
    }
    let src_label = d2_shift_label_box(src_label, src_box, src_modifier, route[0]);
    let src_hit =
        src_label.and_then(|(bbox, pos)| d2_outer_label_hit(bbox, pos, route[1], route[0]));
    if let Some(p) = src_hit {
        route[0] = p;
    } else {
        let mut src_trace_box = src_box;
        if let Some(bbox) = src_box
            && let Some(shifted) = d2_shift_trace_box(bbox, src_modifier, route[0])
        {
            if let Some(p) = d2_box_intersections(shifted, route[1], route[0]).first() {
                route[0] = *p;
            }
            src_trace_box = Some(shifted);
        }
        if let (Some(shape), Some(bbox)) = (src_shape, src_trace_box)
            && let Some(p) = d2_trace_to_shape_border(shape, bbox, route[0], route[1])
        {
            route[0] = p;
        }
    }
    let last = route.len() - 1;
    let dst_label = d2_shift_label_box(dst_label, dst_box, dst_modifier, route[last]);
    if let Some((bbox, pos)) = dst_label {
        let mut end_idx = route.len() - 1;
        while end_idx > 1 && d2_point_in_box(route[end_idx - 1], bbox) {
            end_idx -= 1;
        }
        if let Some(p) = d2_outer_label_hit(bbox, pos, route[end_idx - 1], route[end_idx]) {
            route[end_idx] = p;
            if end_idx > 1 {
                let dx = route[end_idx - 1].x - p.x;
                let dy = route[end_idx - 1].y - p.y;
                if (dx * dx + dy * dy).sqrt() < 10.0 {
                    route[end_idx - 1] = p;
                    end_idx -= 1;
                }
            }
            route.truncate(end_idx + 1);
            return;
        }
    }
    let n = route.len();
    let dst_hit =
        dst_label.and_then(|(bbox, pos)| d2_outer_label_hit(bbox, pos, route[n - 2], route[n - 1]));
    if let Some(p) = dst_hit {
        route[n - 1] = p;
    } else {
        let mut dst_trace_box = dst_box;
        if let Some(bbox) = dst_box
            && let Some(shifted) = d2_shift_trace_box(bbox, dst_modifier, route[n - 1])
        {
            if let Some(p) = d2_box_intersections(shifted, route[n - 2], route[n - 1]).first() {
                route[n - 1] = *p;
            }
            dst_trace_box = Some(shifted);
        }
        if let (Some(shape), Some(bbox)) = (dst_shape, dst_trace_box)
            && let Some(p) = d2_trace_to_shape_border(shape, bbox, route[n - 1], route[n - 2])
        {
            route[n - 1] = p;
        }
    }
}

pub(crate) fn d2_adjust_cluster_route_point(
    p: &mut Point,
    raw: (f64, f64, f64, f64),
    fitted: (f64, f64, f64, f64),
) {
    let (rx, ry, rw, rh) = raw;
    let (fx, fy, fw, fh) = fitted;
    let eps = 1.0;
    if (p.y - ry).abs() <= eps {
        p.y += fy - ry;
    } else if (p.y - (ry + rh)).abs() <= eps {
        p.y += (fy + fh) - (ry + rh);
    }
    if (p.x - rx).abs() <= eps {
        p.x += fx - rx;
    } else if (p.x - (rx + rw)).abs() <= eps {
        p.x += (fx + fw) - (rx + rw);
    }
}

pub(crate) fn d2_simplify_route(points: &[Point]) -> Vec<Point> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut out: Vec<Point> = vec![points[0]];
    for i in 1..points.len() - 1 {
        let prev = *out.last().expect("route has start");
        let cur = points[i];
        let next = points[i + 1];
        let ax = cur.x - prev.x;
        let ay = cur.y - prev.y;
        let bx = next.x - cur.x;
        let by = next.y - cur.y;
        let cross = ax * by - ay * bx;
        let dot = ax * bx + ay * by;
        if cross.abs() > 1e-6 || dot < 0.0 {
            out.push(cur);
        }
    }
    out.push(*points.last().expect("route has end"));
    out
}

pub(crate) fn d2_curve_route(points: &[Point]) -> (Vec<Point>, bool) {
    if points.len() <= 2 {
        return (points.to_vec(), false);
    }
    let vectors: Vec<(f64, f64)> = points
        .windows(2)
        .map(|w| (w[1].x - w[0].x, w[1].y - w[0].y))
        .collect();
    let mut path = vec![points[0]];
    if vectors.len() > 1 {
        let v0 = vectors[0];
        path.push(Point::new(
            points[0].x + v0.0 * 0.8,
            points[0].y + v0.1 * 0.8,
        ));
        if vectors.len() >= 3 {
            for i in 1..vectors.len() - 2 {
                let p = points[i];
                let v = vectors[i];
                path.push(Point::new(p.x + v.0 * 0.2, p.y + v.1 * 0.2));
                path.push(Point::new(p.x + v.0 * 0.5, p.y + v.1 * 0.5));
                path.push(Point::new(p.x + v.0 * 0.8, p.y + v.1 * 0.8));
            }
        }
        let last_pt = points[points.len() - 2];
        let last_v = vectors[vectors.len() - 1];
        path.push(Point::new(
            last_pt.x + last_v.0 * 0.2,
            last_pt.y + last_v.1 * 0.2,
        ));
        path.push(*points.last().expect("route has end"));
        (path, true)
    } else {
        (points.to_vec(), false)
    }
}

pub(crate) fn d2_arrow_adjustment(
    start: Point,
    end: Point,
    has_arrow: bool,
    edge_stroke: f64,
    shape_stroke: f64,
) -> Point {
    let mut distance = (edge_stroke + shape_stroke) / 2.0;
    if has_arrow {
        distance += edge_stroke;
    }
    let vx = end.x - start.x;
    let vy = end.y - start.y;
    let len = (vx * vx + vy * vy).sqrt();
    if len == 0.0 {
        return Point::new(0.0, 0.0);
    }
    Point::new(-distance * vx / len, -distance * vy / len)
}

pub(crate) fn d2_truncate_point(point: Point) -> Point {
    let trunc = |v: f64| (v * 1000.0) as i64 as f64 / 1000.0;
    Point::new(trunc(point.x) as f32 as f64, trunc(point.y) as f32 as f64)
}

pub(crate) fn d2_truncate_route(points: &mut [Point]) {
    for point in points {
        *point = d2_truncate_point(*point);
    }
}

pub(crate) fn d2_route_midpoint(points: &[Point]) -> Option<Point> {
    if points.len() < 2 {
        return points.first().copied();
    }
    let mut total = 0.0f64;
    for pair in points.windows(2) {
        let dx = pair[1].x - pair[0].x;
        let dy = pair[1].y - pair[0].y;
        total += (dx * dx + dy * dy).sqrt();
    }
    if total <= 0.0 {
        return points.first().copied();
    }
    let target = total / 2.0;
    let mut remaining = target;
    for pair in points.windows(2) {
        let dx = pair[1].x - pair[0].x;
        let dy = pair[1].y - pair[0].y;
        let len = (dx * dx + dy * dy).sqrt();
        if remaining <= len && len > 0.0 {
            let t = remaining / len;
            return Some(Point::new(pair[0].x + dx * t, pair[0].y + dy * t));
        }
        remaining -= len;
    }
    points.last().copied()
}

pub(crate) fn d2_edge_segments(
    route: &[Point],
    src_arrow: bool,
    dst_arrow: bool,
    edge_stroke: f64,
    src_shape_stroke: f64,
    dst_shape_stroke: f64,
) -> Vec<PathSegment> {
    if route.len() < 2 {
        return Vec::new();
    }
    let (mut curve, is_curve) = d2_curve_route(route);
    d2_truncate_route(&mut curve);
    let route = curve.as_slice();
    let src_adj = d2_arrow_adjustment(route[1], route[0], src_arrow, edge_stroke, src_shape_stroke);
    let n = route.len();
    let dst_adj = d2_arrow_adjustment(
        route[n - 2],
        route[n - 1],
        dst_arrow,
        edge_stroke,
        dst_shape_stroke,
    );
    let mut segments = Vec::new();
    if is_curve && route.len() >= 4 {
        segments.push(PathSegment::new(
            'M',
            vec![curve[0].x + src_adj.x, curve[0].y + src_adj.y],
        ));
        let mut i = 1usize;
        while i + 2 < curve.len() {
            let last = i + 3 == curve.len();
            let (cx, cy) = if last {
                (curve[i + 2].x + dst_adj.x, curve[i + 2].y + dst_adj.y)
            } else {
                (curve[i + 2].x, curve[i + 2].y)
            };
            segments.push(PathSegment::new(
                'C',
                vec![
                    curve[i].x,
                    curve[i].y,
                    curve[i + 1].x,
                    curve[i + 1].y,
                    cx,
                    cy,
                ],
            ));
            i += 3;
        }
    } else {
        segments.push(PathSegment::new(
            'M',
            vec![route[0].x + src_adj.x, route[0].y + src_adj.y],
        ));
        for point in &route[1..route.len() - 1] {
            segments.push(PathSegment::new('L', vec![point.x, point.y]));
        }
        segments.push(PathSegment::new(
            'L',
            vec![route[n - 1].x + dst_adj.x, route[n - 1].y + dst_adj.y],
        ));
    }
    segments
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum D2Arrowhead {
    None,
    Arrow,
    UnfilledTriangle,
    Triangle,
    Diamond,
    FilledDiamond,
    Circle,
    FilledCircle,
    Cross,
    Box,
    FilledBox,
    Line,
    CfOne,
    CfMany,
    CfOneRequired,
    CfManyRequired,
}

impl D2Arrowhead {
    pub(crate) fn from_shape(shape: &str, filled: Option<bool>) -> Self {
        match shape {
            "none" => Self::None,
            "arrow" => Self::Arrow,
            "triangle" => {
                if filled == Some(false) {
                    Self::UnfilledTriangle
                } else {
                    Self::Triangle
                }
            }
            "diamond" => {
                if filled == Some(true) {
                    Self::FilledDiamond
                } else {
                    Self::Diamond
                }
            }
            "circle" => {
                if filled == Some(true) {
                    Self::FilledCircle
                } else {
                    Self::Circle
                }
            }
            "cross" => Self::Cross,
            "box" => {
                if filled == Some(true) {
                    Self::FilledBox
                } else {
                    Self::Box
                }
            }
            "line" => Self::Line,
            "cf-one" => Self::CfOne,
            "cf-many" => Self::CfMany,
            "cf-one-required" => Self::CfOneRequired,
            "cf-many-required" => Self::CfManyRequired,
            _ => {
                if filled == Some(false) {
                    Self::UnfilledTriangle
                } else {
                    Self::Triangle
                }
            }
        }
    }

    pub(crate) fn is_none(self) -> bool {
        matches!(self, Self::None)
    }

    pub(crate) fn dimensions(self, stroke_width: f64) -> (f64, f64) {
        let (base_w, base_h, w_mul, h_mul) = match self {
            Self::Arrow => (4.0, 4.0, 4.0, 4.0),
            Self::Triangle => (4.0, 4.0, 3.0, 4.0),
            Self::UnfilledTriangle => (7.0, 7.0, 3.0, 4.0),
            Self::Line => (0.0, 0.0, 5.0, 8.0),
            Self::FilledDiamond => (11.0, 7.0, 5.5, 3.5),
            Self::Diamond => (11.0, 9.0, 5.5, 4.5),
            Self::Cross => (7.0, 7.0, 5.0, 5.0),
            Self::FilledCircle | Self::Circle => (8.0, 8.0, 5.0, 5.0),
            Self::FilledBox | Self::Box => (6.0, 6.0, 5.0, 5.0),
            Self::CfOne | Self::CfMany | Self::CfOneRequired | Self::CfManyRequired => {
                (9.0, 9.0, 4.5, 4.5)
            }
            Self::None => (0.0, 0.0, 0.0, 0.0),
        };
        let clipped = stroke_width.max(2.0);
        (base_w + clipped * w_mul, base_h + clipped * h_mul)
    }
}

pub(crate) fn d2_fmt6(value: f64) -> String {
    format!("{:.6}", value)
}

pub(crate) fn d2_round6(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

pub(crate) fn d2_round6_f64(value: f64) -> f64 {
    format!("{:.6}", value).parse().unwrap_or(value)
}

pub(crate) fn d2_bezier_curve_segment(
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    p4: (f64, f64),
    t0: f64,
    t1: f64,
) -> ((f64, f64), (f64, f64), (f64, f64), (f64, f64)) {
    let u0 = 1.0 - t0;
    let u1 = 1.0 - t1;
    let q1 = (
        (u0 * u0 * u0) * p1.0
            + (3.0 * t0 * u0 * u0) * p2.0
            + (3.0 * t0 * t0 * u0) * p3.0
            + t0 * t0 * t0 * p4.0,
        (u0 * u0 * u0) * p1.1
            + (3.0 * t0 * u0 * u0) * p2.1
            + (3.0 * t0 * t0 * u0) * p3.1
            + t0 * t0 * t0 * p4.1,
    );
    let q2 = (
        (u0 * u0 * u1) * p1.0
            + (2.0 * t0 * u0 * u1 + u0 * u0 * t1) * p2.0
            + (t0 * t0 * u1 + 2.0 * u0 * t0 * t1) * p3.0
            + t0 * t0 * t1 * p4.0,
        (u0 * u0 * u1) * p1.1
            + (2.0 * t0 * u0 * u1 + u0 * u0 * t1) * p2.1
            + (t0 * t0 * u1 + 2.0 * u0 * t0 * t1) * p3.1
            + t0 * t0 * t1 * p4.1,
    );
    let q3 = (
        (u0 * u1 * u1) * p1.0
            + (t0 * u1 * u1 + 2.0 * u0 * t1 * u1) * p2.0
            + (2.0 * t0 * t1 * u1 + u0 * t1 * t1) * p3.0
            + t0 * t1 * t1 * p4.0,
        (u0 * u1 * u1) * p1.1
            + (t0 * u1 * u1 + 2.0 * u0 * t1 * u1) * p2.1
            + (2.0 * t0 * t1 * u1 + u0 * t1 * t1) * p3.1
            + t0 * t1 * t1 * p4.1,
    );
    let q4 = (
        (u1 * u1 * u1) * p1.0
            + (3.0 * t1 * u1 * u1) * p2.0
            + (3.0 * t1 * t1 * u1) * p3.0
            + t1 * t1 * t1 * p4.0,
        (u1 * u1 * u1) * p1.1
            + (3.0 * t1 * u1 * u1) * p2.1
            + (3.0 * t1 * t1 * u1) * p3.1
            + t1 * t1 * t1 * p4.1,
    );
    (q1, q2, q3, q4)
}

pub(crate) fn d2_split_segments(
    segments: &[PathSegment],
    percentage: f64,
) -> Option<(Vec<PathSegment>, Vec<PathSegment>)> {
    let mut total_len = 0.0f64;
    let mut prev = (0.0f64, 0.0f64);
    for seg in segments {
        match seg.cmd {
            'M' => {
                if seg.args.len() >= 2 {
                    prev = (seg.args[0], seg.args[1]);
                }
            }
            'L' => {
                if seg.args.len() >= 2 {
                    let next = (seg.args[0], seg.args[1]);
                    total_len += ((next.0 - prev.0).powi(2) + (next.1 - prev.1).powi(2)).sqrt();
                    prev = next;
                }
            }
            'C' => {
                if seg.args.len() >= 6 {
                    let next = (seg.args[4], seg.args[5]);
                    total_len += ((next.0 - prev.0).powi(2) + (next.1 - prev.1).powi(2)).sqrt();
                    prev = next;
                }
            }
            _ => return None,
        }
    }
    let mut path1: Vec<PathSegment> = Vec::new();
    let mut path2: Vec<PathSegment> = Vec::new();
    let mut sum_lens = 0.0f64;
    let mut past_half = false;
    let mut prev = (0.0f64, 0.0f64);
    for seg in segments {
        let cur;
        let cur_len;
        match seg.cmd {
            'M' => {
                if seg.args.len() < 2 {
                    return None;
                }
                cur = (seg.args[0], seg.args[1]);
                cur_len = 0.0;
            }
            'L' => {
                if seg.args.len() < 2 {
                    return None;
                }
                cur = (seg.args[0], seg.args[1]);
                cur_len = ((cur.0 - prev.0).powi(2) + (cur.1 - prev.1).powi(2)).sqrt();
            }
            'C' => {
                if seg.args.len() < 6 {
                    return None;
                }
                cur = (seg.args[4], seg.args[5]);
                cur_len = ((cur.0 - prev.0).powi(2) + (cur.1 - prev.1).powi(2)).sqrt();
            }
            _ => return None,
        }
        sum_lens += cur_len;
        if past_half {
            path2.push(seg.clone());
        } else if sum_lens < total_len * percentage || seg.cmd == 'M' && sum_lens == 0.0 {
            path1.push(seg.clone());
        } else {
            let t = (total_len * percentage - sum_lens + cur_len) / cur_len;
            match seg.cmd {
                'L' => {
                    let nx = (cur.0 - prev.0) * t + prev.0;
                    let ny = (cur.1 - prev.1) * t + prev.1;
                    path1.push(PathSegment::new('L', vec![nx, ny]));
                    path2.push(PathSegment::new('M', vec![nx, ny]));
                    path2.push(PathSegment::new('L', vec![cur.0, cur.1]));
                }
                'C' => {
                    let h1 = (seg.args[0], seg.args[1]);
                    let h2 = (seg.args[2], seg.args[3]);
                    let (_, q2, q3, q4) = d2_bezier_curve_segment(prev, h1, h2, cur, 0.0, 0.5);
                    path1.push(PathSegment::new(
                        'C',
                        vec![
                            d2_round6_f64(q2.0),
                            d2_round6_f64(q2.1),
                            d2_round6_f64(q3.0),
                            d2_round6_f64(q3.1),
                            d2_round6_f64(q4.0),
                            d2_round6_f64(q4.1),
                        ],
                    ));
                    let (q1, q2, q3, q4) = d2_bezier_curve_segment(prev, h1, h2, cur, 0.5, 1.0);
                    path2.push(PathSegment::new(
                        'M',
                        vec![d2_round6_f64(q1.0), d2_round6_f64(q1.1)],
                    ));
                    path2.push(PathSegment::new(
                        'C',
                        vec![
                            d2_round6_f64(q2.0),
                            d2_round6_f64(q2.1),
                            d2_round6_f64(q3.0),
                            d2_round6_f64(q3.1),
                            d2_round6_f64(q4.0),
                            d2_round6_f64(q4.1),
                        ],
                    ));
                }
                'M' if path2.len() >= 2 => {
                    path2.push(seg.clone());
                }
                _ => {}
            }
            past_half = true;
        }
        prev = cur;
    }
    if path2.is_empty() {
        None
    } else {
        Some((path1, path2))
    }
}

pub(crate) fn d2_round_segments(segments: &[PathSegment]) -> Vec<PathSegment> {
    segments
        .iter()
        .map(|segment| {
            PathSegment::new(
                segment.cmd,
                segment.args.iter().map(|arg| d2_round6(*arg)).collect(),
            )
        })
        .collect()
}

pub(crate) fn d2_sw_attr(width: f64) -> String {
    if (width - width.round()).abs() < 1e-9 {
        format!("{}", width.round() as i64)
    } else {
        d2_fmt6(width)
    }
}

pub(crate) fn d2_marker_attr(
    is_target: bool,
    arrowhead: D2Arrowhead,
    color: &str,
    edge_stroke: f64,
    opacity: Option<f64>,
) -> Attr {
    let stroke_width = edge_stroke;
    let (width, height) = arrowhead.dimensions(stroke_width);
    let bg = colors::C0;
    let sw = d2_sw_attr(stroke_width);
    let mut body = match arrowhead {
        D2Arrowhead::None => String::new(),
        D2Arrowhead::Arrow => {
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{} {},{}",
                    d2_fmt6(0.0),
                    d2_fmt6(0.0),
                    d2_fmt6(width),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(0.0),
                    d2_fmt6(height),
                    d2_fmt6(width / 4.0),
                    d2_fmt6(height / 2.0)
                )
            } else {
                format!(
                    "{},{} {},{} {},{} {},{}",
                    d2_fmt6(0.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width),
                    d2_fmt6(0.0),
                    d2_fmt6(width * 3.0 / 4.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width),
                    d2_fmt6(height)
                )
            };
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Triangle => {
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(0.0),
                    d2_fmt6(0.0),
                    d2_fmt6(width),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(0.0),
                    d2_fmt6(height)
                )
            } else {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(width),
                    d2_fmt6(0.0),
                    d2_fmt6(0.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width),
                    d2_fmt6(height)
                )
            };
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::UnfilledTriangle => {
            let inset = stroke_width / 2.0;
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(inset),
                    d2_fmt6(inset),
                    d2_fmt6(width - inset),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(inset),
                    d2_fmt6(height - inset)
                )
            } else {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(width - inset),
                    d2_fmt6(inset),
                    d2_fmt6(inset),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width - inset),
                    d2_fmt6(height - inset)
                )
            };
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"",
                points,
                bg,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Line => {
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(width - stroke_width / 2.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(height - stroke_width / 2.0)
                )
            } else {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(width - stroke_width / 2.0),
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width - stroke_width / 2.0),
                    d2_fmt6(height - stroke_width / 2.0)
                )
            };
            format!(
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::FilledDiamond => {
            let points = format!(
                "{},{} {},{} {},{} {},{}",
                d2_fmt6(0.0),
                d2_fmt6(height / 2.0),
                d2_fmt6(width / 2.0),
                d2_fmt6(0.0),
                d2_fmt6(width),
                d2_fmt6(height / 2.0),
                d2_fmt6(width / 2.0),
                d2_fmt6(height)
            );
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Diamond => {
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{} {},{}",
                    d2_fmt6(0.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width / 2.0),
                    d2_fmt6(height / 8.0),
                    d2_fmt6(width),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width / 2.0),
                    d2_fmt6(height * 0.9)
                )
            } else {
                format!(
                    "{},{} {},{} {},{} {},{}",
                    d2_fmt6(width / 8.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width * 0.6),
                    d2_fmt6(height / 8.0),
                    d2_fmt6(width * 1.1),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width * 0.6),
                    d2_fmt6(height * 7.0 / 8.0)
                )
            };
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"",
                points,
                bg,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::FilledCircle => {
            let radius = width / 2.0;
            let cx = if is_target {
                radius + stroke_width / 2.0
            } else {
                radius - stroke_width / 2.0
            };
            format!(
                "<circle cy=\"{}\" r=\"{}\" cx=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                d2_fmt6(radius),
                d2_fmt6(radius - stroke_width / 2.0),
                d2_fmt6(cx),
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Circle => {
            let radius = width / 2.0;
            let cx = if is_target {
                radius + stroke_width / 2.0
            } else {
                radius - stroke_width / 2.0
            };
            format!(
                "<circle cy=\"{}\" r=\"{}\" cx=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"",
                d2_fmt6(radius),
                d2_fmt6(radius - stroke_width),
                d2_fmt6(cx),
                bg,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::FilledBox => {
            let points = format!(
                "{},{} {},{} {},{} {},{}",
                d2_fmt6(0.0),
                d2_fmt6(0.0),
                d2_fmt6(0.0),
                d2_fmt6(height),
                d2_fmt6(width),
                d2_fmt6(height),
                d2_fmt6(width),
                d2_fmt6(0.0)
            );
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Box => {
            let inset = stroke_width / 2.0;
            let points = format!(
                "{},{} {},{} {},{} {},{}",
                d2_fmt6(inset),
                d2_fmt6(inset),
                d2_fmt6(inset),
                d2_fmt6(height - inset),
                d2_fmt6(width - inset),
                d2_fmt6(height - inset),
                d2_fmt6(width - inset),
                d2_fmt6(inset)
            );
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" style=\"stroke-linejoin:miter;\"",
                points,
                bg,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Cross => {
            let inset = stroke_width / 8.0;
            let rotation_angle = std::f64::consts::PI / 4.0;
            let ox = width / 2.0;
            let oy = height / 2.0;
            let new_ox = rotation_angle.cos() * ox - rotation_angle.sin() * oy;
            let new_oy = rotation_angle.sin() * ox + rotation_angle.cos() * oy;
            let raw_points = [
                (0.0, height / 2.0 + inset),
                (width / 2.0 - inset, height / 2.0 + inset),
                (width / 2.0 - inset, height),
                (width / 2.0 + inset, height),
                (width / 2.0 + inset, height / 2.0 + inset),
                (width, height / 2.0 + inset),
                (width, height / 2.0 - inset),
                (width / 2.0 + inset, height / 2.0 - inset),
                (width / 2.0 + inset, 0.0),
                (width / 2.0 - inset, 0.0),
                (width / 2.0 - inset, height / 2.0 - inset),
                (0.0, height / 2.0 - inset),
            ];
            let points = raw_points
                .iter()
                .map(|(x, y)| format!("{},{}", d2_fmt6(*x), d2_fmt6(*y)))
                .collect::<Vec<_>>()
                .join(" ");
            let path = if is_target {
                format!(
                    "M{},{} {},{}",
                    d2_fmt6(width / 2.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width),
                    d2_fmt6(height / 2.0)
                )
            } else {
                format!(
                    "M{},{} {},{}",
                    d2_fmt6(width / 2.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(0.0),
                    d2_fmt6(height / 2.0)
                )
            };
            format!(
                "<g fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><polygon points=\"{}\" transform=\"translate({}, {}) rotate(45)\" /><path d=\"{}\" /></g>",
                bg,
                escape_marker_attr(color),
                sw,
                points,
                d2_fmt6(-new_ox + width / 2.0),
                d2_fmt6(-new_oy + height / 2.0),
                path
            )
        }
        D2Arrowhead::CfOne
        | D2Arrowhead::CfMany
        | D2Arrowhead::CfOneRequired
        | D2Arrowhead::CfManyRequired => {
            let offset = 3.0 + stroke_width * 1.8;
            let modifier = match arrowhead {
                D2Arrowhead::CfOneRequired | D2Arrowhead::CfManyRequired => format!(
                    "<path d=\"M{},{} {},{} \" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" />",
                    d2_fmt6(offset),
                    d2_fmt6(0.0),
                    d2_fmt6(offset),
                    d2_fmt6(height),
                    bg,
                    escape_marker_attr(color),
                    sw
                ),
                _ => format!(
                    "<circle r=\"{}\" cx=\"{}\" cy=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" />",
                    d2_fmt6(offset / 2.0),
                    d2_fmt6(offset / 2.0 + 2.0),
                    d2_fmt6(height / 2.0),
                    bg,
                    escape_marker_attr(color),
                    sw
                ),
            };
            let path_d = match arrowhead {
                D2Arrowhead::CfMany | D2Arrowhead::CfManyRequired => format!(
                    "M{},{} {},{} M{},{} {},{} M{},{} {},{}",
                    d2_fmt6(width - 3.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width + offset),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(offset + 3.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width + offset),
                    d2_fmt6(0.0),
                    d2_fmt6(offset + 3.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width + offset),
                    d2_fmt6(height)
                ),
                _ => format!(
                    "M{},{} {},{} M{},{} {},{}",
                    d2_fmt6(width - 3.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width + offset),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(offset * 2.0),
                    d2_fmt6(0.0),
                    d2_fmt6(offset * 2.0),
                    d2_fmt6(height)
                ),
            };
            let transform = if is_target {
                String::new()
            } else {
                format!(
                    " transform=\"scale(-1) translate(-{}, -{})\"",
                    d2_fmt6(width),
                    d2_fmt6(height)
                )
            };
            format!(
                "<g{} fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{}{}<path d=\"{}\" /></g>",
                transform,
                bg,
                escape_marker_attr(color),
                sw,
                modifier,
                "",
                path_d
            )
        }
    };
    let mut final_width = width;
    let ref_y = height / 2.0;
    let ref_x = match arrowhead {
        D2Arrowhead::Diamond => {
            let ref_x = if is_target {
                final_width - 0.6 * stroke_width
            } else {
                final_width / 8.0 + 0.6 * stroke_width
            };
            final_width *= 1.1;
            ref_x
        }
        _ => {
            if is_target {
                final_width - 1.5 * stroke_width
            } else {
                1.5 * stroke_width
            }
        }
    };
    if !body.trim_end().ends_with('>') {
        body.push_str(" />");
    }
    if let Some(opacity) = opacity.filter(|o| *o < 1.0) {
        body = format!("<g opacity=\"{:.6}\">{}</g>", opacity, body);
    }
    if !body.is_empty() {
        body = format!(
            "<g stroke-linecap=\"round\" stroke-linejoin=\"round\">{}</g>",
            body
        );
    }
    Attr::dict([
        ("body", Attr::str(body)),
        ("width", Attr::float(final_width)),
        ("height", Attr::float(height)),
        ("ref_x", Attr::float(ref_x)),
        ("ref_y", Attr::float(ref_y)),
        (
            "view_box",
            Attr::str(format!(
                "{} {} {} {}",
                d2_fmt6(0.0),
                d2_fmt6(0.0),
                d2_fmt6(final_width),
                d2_fmt6(height)
            )),
        ),
    ])
}

pub(crate) fn escape_marker_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[derive(Clone)]
pub(crate) struct D2Palette {
    pub(crate) n1: String,
    pub(crate) n2: String,
    pub(crate) n3: String,
    pub(crate) n4: String,
    pub(crate) n5: String,
    pub(crate) n6: String,
    pub(crate) n7: String,
    pub(crate) b1: String,
    pub(crate) b2: String,
    pub(crate) b3: String,
    pub(crate) b4: String,
    pub(crate) b5: String,
    pub(crate) b6: String,
    pub(crate) aa2: String,
    pub(crate) aa4: String,
    pub(crate) aa5: String,
    pub(crate) ab4: String,
    pub(crate) ab5: String,
    pub(crate) mono: bool,
    pub(crate) _caps_lock: bool,
    pub(crate) _no_corner_radius: bool,
    pub(crate) _outer_container_double_border: bool,
    pub(crate) container_dots: bool,
    pub(crate) all_paper: bool,
}

impl D2Palette {
    pub(crate) fn catalog(theme_id: i64) -> Self {
        let (
            n1,
            n2,
            n3,
            n4,
            n5,
            n6,
            n7,
            b1,
            b2,
            b3,
            b4,
            b5,
            b6,
            aa2,
            aa4,
            aa5,
            ab4,
            ab5,
            mono,
            caps_lock,
            no_corner_radius,
            outer_container_double_border,
            container_dots,
            all_paper,
        ) = match theme_id {
            300 => (
                colors::C1,
                colors::C2,
                colors::C3,
                colors::C4,
                colors::C5,
                colors::C6,
                colors::C0,
                colors::C1,
                colors::C7,
                colors::C8,
                colors::C9,
                colors::C10,
                colors::C0,
                colors::C11,
                colors::C12,
                colors::C13,
                colors::C14,
                colors::C15,
                true,
                true,
                true,
                true,
                true,
                false,
            ),
            301 => (
                colors::C1,
                colors::C1,
                colors::C3,
                colors::C0,
                colors::C0,
                colors::C6,
                colors::C0,
                colors::C1,
                colors::C1,
                colors::C0,
                colors::C9,
                colors::C10,
                colors::C0,
                colors::C16,
                colors::C10,
                colors::C0,
                colors::C10,
                colors::C0,
                true,
                true,
                true,
                true,
                true,
                false,
            ),
            302 => (
                colors::C17,
                colors::C18,
                colors::C0,
                colors::C19,
                colors::C20,
                colors::C0,
                colors::C0,
                colors::C17,
                colors::C21,
                colors::C19,
                colors::C22,
                colors::C23,
                colors::C24,
                colors::C25,
                colors::C26,
                colors::C27,
                colors::C19,
                colors::C28,
                false,
                false,
                true,
                true,
                false,
                true,
            ),
            201 => (
                colors::C29,
                colors::C30,
                colors::C31,
                colors::C32,
                colors::C33,
                colors::C34,
                colors::C1,
                colors::C29,
                colors::C35,
                colors::C36,
                colors::C37,
                colors::C38,
                colors::C36,
                colors::C39,
                colors::C40,
                colors::C41,
                colors::C42,
                colors::C43,
                false,
                false,
                false,
                false,
                false,
                false,
            ),
            _ => (
                colors::C44,
                colors::C45,
                colors::C3,
                colors::C4,
                colors::C46,
                colors::C6,
                colors::C0,
                colors::C47,
                colors::C47,
                colors::C48,
                colors::C48,
                colors::C49,
                colors::C50,
                colors::C51,
                colors::C49,
                colors::C50,
                colors::C49,
                colors::C50,
                false,
                false,
                false,
                false,
                false,
                false,
            ),
        };
        Self {
            n1: n1.to_string(),
            n2: n2.to_string(),
            n3: n3.to_string(),
            n4: n4.to_string(),
            n5: n5.to_string(),
            n6: n6.to_string(),
            n7: n7.to_string(),
            b1: b1.to_string(),
            b2: b2.to_string(),
            b3: b3.to_string(),
            b4: b4.to_string(),
            b5: b5.to_string(),
            b6: b6.to_string(),
            aa2: aa2.to_string(),
            aa4: aa4.to_string(),
            aa5: aa5.to_string(),
            ab4: ab4.to_string(),
            ab5: ab5.to_string(),
            mono,
            _caps_lock: caps_lock,
            _no_corner_radius: no_corner_radius,
            _outer_container_double_border: outer_container_double_border,
            container_dots,
            all_paper,
        }
    }

    pub(crate) fn apply_overrides(&mut self, map: &BTreeMap<String, Attr>) {
        for (key, value) in map {
            let Some(text) = (match value {
                Attr::Str(text) => Some(text.as_str()),
                _ => None,
            }) else {
                continue;
            };
            match key.trim().to_ascii_lowercase().as_str() {
                "n1" => self.n1 = text.to_string(),
                "n2" => self.n2 = text.to_string(),
                "n3" => self.n3 = text.to_string(),
                "n4" => self.n4 = text.to_string(),
                "n5" => self.n5 = text.to_string(),
                "n6" => self.n6 = text.to_string(),
                "n7" => self.n7 = text.to_string(),
                "b1" => self.b1 = text.to_string(),
                "b2" => self.b2 = text.to_string(),
                "b3" => self.b3 = text.to_string(),
                "b4" => self.b4 = text.to_string(),
                "b5" => self.b5 = text.to_string(),
                "b6" => self.b6 = text.to_string(),
                "aa2" => self.aa2 = text.to_string(),
                "aa4" => self.aa4 = text.to_string(),
                "aa5" => self.aa5 = text.to_string(),
                "ab4" => self.ab4 = text.to_string(),
                "ab5" => self.ab5 = text.to_string(),
                _ => {}
            }
        }
    }
}

pub(crate) struct D2DocTheme {
    pub(crate) palette: D2Palette,
}

impl D2DocTheme {
    pub(crate) fn apply_to_theme(&self, theme: &mut DialectTheme) {
        if self.palette.mono {
            theme.font_family = "Source Code Pro";
        }
    }
}

pub(crate) fn d2_doc_theme(module: &Module) -> D2DocTheme {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let config = ops
        .iter()
        .find(|op| op.name == "d2.metadata")
        .and_then(|op| attr_dict(op, "metadata"))
        .and_then(|meta| attr_dict_from(meta, "vars"))
        .and_then(|vars| attr_dict_from(vars, "d2-config"));
    let mut palette = D2Palette::catalog(0);
    if let Some(config) = config {
        let theme_id = match config.get("theme-id") {
            Some(Attr::Int(value)) => *value,
            Some(Attr::Float(value)) => *value as i64,
            Some(Attr::Str(text)) => text.trim().parse::<i64>().unwrap_or(0),
            _ => 0,
        };
        palette = D2Palette::catalog(theme_id);
        if let Some(Attr::Dict(map)) = config.get("theme-overrides") {
            palette.apply_overrides(map);
        }
    }
    D2DocTheme { palette }
}

pub(crate) fn d2_cluster_is_grid(op: &Operation) -> bool {
    d2_object_prop(op, "grid-rows").is_some() || d2_object_prop(op, "grid-columns").is_some()
}

pub(crate) fn d2_cluster_shape(op: Option<&Operation>) -> String {
    let Some(op) = op else {
        return "rect".to_string();
    };
    if let Some(shape) = attr_str_opt(op, "shape") {
        return shape.trim().to_ascii_lowercase();
    }
    if let Some(d2) = attr_dict(op, "d2_cluster") {
        if let Some(Attr::Str(shape)) = d2.get("shape") {
            return shape.trim().to_ascii_lowercase();
        }
        if let Some(props) = attr_dict_from(d2, "props")
            && let Some(Attr::Str(shape)) = props.get("shape")
        {
            return shape.trim().to_ascii_lowercase();
        }
    }
    "rect".to_string()
}

pub(crate) fn d2_cluster_parents(
    cluster_ops: &BTreeMap<String, &Operation>,
) -> BTreeMap<String, String> {
    cluster_ops
        .iter()
        .filter_map(|(id, op)| {
            attr_str_opt(op, "parent_id").map(|parent| (id.clone(), parent.to_string()))
        })
        .collect()
}

pub(crate) fn d2_cluster_level(id: &str, parents: &BTreeMap<String, String>) -> u32 {
    let mut level = 1u32;
    let mut current = id;
    let mut guard = 0usize;
    while let Some(parent) = parents.get(current) {
        level += 1;
        current = parent;
        guard += 1;
        if guard > 64 {
            break;
        }
    }
    level
}

pub(crate) fn d2_node_level(op: Option<&Operation>, parents: &BTreeMap<String, String>) -> u32 {
    op.and_then(|op| attr_str_opt(op, "parent_id"))
        .map(|parent| d2_cluster_level(parent, parents) + 1)
        .unwrap_or(1)
}

pub(crate) fn d2_fill_for<'a>(
    op: Option<&'a Operation>,
    shape: &str,
    level: u32,
    is_container: bool,
    fallback: &'a str,
    palette: &'a D2Palette,
) -> std::borrow::Cow<'a, str> {
    if let Some(fill) = op.and_then(|op| style_color_cow(op, "fill")) {
        return fill;
    }
    let token = match shape {
        "sql_table" | "class" => palette.n7.as_str(),
        "" | "rect" | "rectangle" | "square" | "circle" | "oval" | "hierarchy" => match level {
            1 => {
                if is_container {
                    palette.b4.as_str()
                } else {
                    palette.b6.as_str()
                }
            }
            2 => palette.b5.as_str(),
            3 => palette.b6.as_str(),
            _ => palette.n7.as_str(),
        },
        "cylinder" | "stored_data" | "package" => {
            if level == 1 {
                palette.aa4.as_str()
            } else {
                palette.aa5.as_str()
            }
        }
        "step" | "page" | "document" => {
            if level == 1 {
                palette.ab4.as_str()
            } else {
                palette.ab5.as_str()
            }
        }
        "person" | "c4-person" | "c4_person" => palette.b3.as_str(),
        "diamond" => palette.n4.as_str(),
        "cloud" | "callout" => palette.n7.as_str(),
        "queue" | "parallelogram" | "hexagon" => palette.n5.as_str(),
        "sequence_diagram" | "text" | "code" => palette.n7.as_str(),
        _ => fallback,
    };
    std::borrow::Cow::Borrowed(token)
}

pub(crate) fn d2_stroke_for<'a>(
    op: Option<&'a Operation>,
    shape: &str,
    stroke_dash: Option<f64>,
    fallback: &'a str,
    palette: &'a D2Palette,
) -> std::borrow::Cow<'a, str> {
    if let Some(stroke) = op.and_then(|op| style_color_cow(op, "stroke")) {
        return stroke;
    }
    if matches!(shape, "code" | "text" | "class" | "sql_table") {
        return std::borrow::Cow::Borrowed(palette.n1.as_str());
    }
    if stroke_dash.is_some() {
        return std::borrow::Cow::Borrowed(palette.b1.as_str());
    }
    std::borrow::Cow::Borrowed(fallback)
}

pub(crate) fn d2_font_family_for<'a>(op: Option<&Operation>, fallback: &'a str) -> &'a str {
    let Some(op) = op else {
        return fallback;
    };
    if let Some(family) = style_str(op, "font-family").or_else(|| style_str(op, "font")) {
        let lower = family.trim().to_ascii_lowercase();
        if lower == "mono" || lower.contains("code") || lower.contains("mono") {
            return "Source Code Pro";
        }
        if lower.contains("sans") || lower.contains("source") {
            return fallback;
        }
    }
    fallback
}

pub(crate) fn d2_font_size_for(
    op: Option<&Operation>,
    shape: &str,
    is_container: bool,
    level: u32,
    fallback: f64,
) -> f64 {
    if let Some(size) = op
        .and_then(|op| style_f64(op, "font-size"))
        .filter(|v| v.is_finite() && *v > 0.0)
    {
        return size;
    }
    if is_container && shape != "text" {
        return match level {
            1 => 28.0,
            2 => 24.0,
            3 => 20.0,
            _ => 16.0,
        };
    }
    if matches!(shape, "class" | "sql_table") {
        return 20.0;
    }
    fallback
}

pub(crate) fn d2_text_bold(op: Option<&Operation>, shape: &str, is_container: bool) -> bool {
    let default = !is_container && shape != "text";
    op.map_or(default, |op| d2_style_bold(op, default))
}

pub(crate) fn d2_text_italic(op: Option<&Operation>) -> bool {
    op.is_some_and(|op| edge_style_bool(op, "italic", false))
}

pub(crate) fn d2_text_color<'a>(
    op: Option<&'a Operation>,
    italic: bool,
    theme_color: &'a str,
    palette: &'a D2Palette,
) -> std::borrow::Cow<'a, str> {
    if let Some(color) = op.and_then(|op| style_color_cow(op, "font-color")) {
        return color;
    }
    if italic {
        return std::borrow::Cow::Borrowed(palette.n2.as_str());
    }
    std::borrow::Cow::Borrowed(theme_color)
}

fn d2_route_point_at_distance(route: &[Point], dist: f64) -> Option<(Point, usize)> {
    if route.len() < 2 {
        return None;
    }
    let mut total = 0.0;
    for w in route.windows(2) {
        let dx = w[1].x - w[0].x;
        let dy = w[1].y - w[0].y;
        total += (dx * dx + dy * dy).sqrt();
    }
    let target = dist.clamp(0.0, total);
    let mut walked = 0.0;
    for (i, w) in route.windows(2).enumerate() {
        let dx = w[1].x - w[0].x;
        let dy = w[1].y - w[0].y;
        let len = (dx * dx + dy * dy).sqrt();
        if walked + len >= target || i + 2 == route.len() {
            let t = if len > 0.0 {
                ((target - walked) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return Some((
                Point::new(w[0].x + dx * t, w[0].y + dy * t),
                i,
            ));
        }
        walked += len;
    }
    None
}

fn d2_arrowhead_label_top_left(
    route: &[Point],
    is_dst: bool,
    width: f64,
    height: f64,
    stroke_width: f64,
    arrow_size: f64,
) -> Option<(f64, f64)> {
    if route.len() < 2 {
        return None;
    }
    let padding = 5.0;
    let (seg_start, seg_end) = if is_dst {
        (&route[route.len() - 2], &route[route.len() - 1])
    } else {
        (&route[1], &route[0])
    };
    let sx = seg_end.x - seg_start.x;
    let sy = seg_end.y - seg_start.y;
    let seg_len = (sx * sx + sy * sy).sqrt();
    if seg_len == 0.0 {
        return None;
    }
    let norm_x0 = sy / seg_len;
    let norm_y0 = (seg_start.x - seg_end.x) / seg_len;
    let shift = norm_x0.abs() * (height / 2.0 + padding)
        + norm_y0.abs() * (width / 2.0 + padding);
    let mut total = 0.0;
    for w in route.windows(2) {
        let dx = w[1].x - w[0].x;
        let dy = w[1].y - w[0].y;
        total += (dx * dx + dy * dy).sqrt();
    }
    let position = if total > 0.0 {
        if is_dst { 1.0 - shift / total } else { shift / total }
    } else if is_dst {
        1.0
    } else {
        0.0
    };
    let (base, idx) = d2_route_point_at_distance(route, position * total)?;
    if idx + 1 >= route.len() {
        return None;
    }
    let ps = &route[idx];
    let pe = &route[idx + 1];
    let dx = pe.x - ps.x;
    let dy = pe.y - ps.y;
    let sl = (dx * dx + dy * dy).sqrt();
    if sl == 0.0 {
        return None;
    }
    let normal_x = -(ps.y - pe.y) / sl;
    let normal_y = -(pe.x - ps.x) / sl;
    let offset_x = stroke_width / 2.0 + padding + width / 2.0;
    let offset_y = stroke_width / 2.0 + padding + height / 2.0;
    let cx = base.x + normal_x * offset_x;
    let cy = base.y + normal_y * offset_y;
    let mut tl_x = d2_chop_precision(cx - width / 2.0);
    let mut tl_y = d2_chop_precision(cy - height / 2.0);
    if arrow_size > 0.0 {
        let extra = (arrow_size / 2.0 + 2.0) - stroke_width / 2.0 - padding;
        if extra > 0.0 {
            tl_x += normal_x * extra;
            tl_y += normal_y * extra;
        }
    }
    Some((tl_x, tl_y))
}

fn d2_plan_arrow_boxes(
    op: Option<&Operation>,
    route: &[Point],
    stroke_width: f64,
    theme: &DialectTheme,
) -> (
    Option<(f64, f64, f64, f64)>,
    Option<(f64, f64, f64, f64)>,
) {
    let Some(op) = op else {
        return (None, None);
    };
    let d2_edge = attr_dict(op, "d2_edge");
    let arrow = d2_edge
        .and_then(|map| attr_str_opt_from(map, "arrow"))
        .unwrap_or("->");
    let props = d2_edge.and_then(|map| attr_dict_from(map, "props"));
    let arrowhead = |shape_key: &str, filled_key: &str, default: D2Arrowhead| -> D2Arrowhead {
        let Some(props) = props else {
            return default;
        };
        let Some(shape) = attr_str_opt_from(props, shape_key).filter(|s| !s.is_empty()) else {
            return default;
        };
        let filled = attr_str_opt_from(props, filled_key)
            .map(|v| v.eq_ignore_ascii_case("true"));
        D2Arrowhead::from_shape(shape, filled)
    };
    let src_arrow = if arrow.starts_with('<') || arrow.starts_with('*') {
        let a = arrowhead("source-arrowhead.shape", "source-arrowhead.style.filled", D2Arrowhead::Triangle);
        (a.dimensions(stroke_width).1, a)
    } else {
        (0.0, D2Arrowhead::None)
    };
    let dst_arrow = if arrow.ends_with('>') || arrow.ends_with('*') {
        let a = arrowhead("target-arrowhead.shape", "target-arrowhead.style.filled", D2Arrowhead::Triangle);
        (a.dimensions(stroke_width).1, a)
    } else {
        (0.0, D2Arrowhead::None)
    };
    let _ = (src_arrow.1, dst_arrow.1);
    let mut out_src = None;
    let mut out_dst = None;
    if let Some(props) = props {
        for (key, is_dst) in [
            ("source-arrowhead.label", false),
            ("target-arrowhead.label", true),
        ] {
            let Some(label) = attr_str_opt_from(props, key).filter(|l| !l.is_empty()) else {
                continue;
            };
            let (lw, lh) = d2_label_size(label, theme.font_family, theme.font_size, false, true);
            let arrow_size = if is_dst { dst_arrow.0 } else { src_arrow.0 };
            if let Some((tl_x, tl_y)) =
                d2_arrowhead_label_top_left(route, is_dst, lw, lh, stroke_width, arrow_size)
            {
                let box_ = (tl_x, tl_y, lw, lh);
                if is_dst {
                    out_dst = Some(box_);
                } else {
                    out_src = Some(box_);
                }
            }
        }
    }
    (out_src, out_dst)
}

pub(crate) fn d2_chop_precision(v: f64) -> f64 {
    let scaled = (v * 10000.0) as f32;
    let result = (scaled as f64 / 10000.0).round();
    if result == 0.0 { 0.0 } else { result }
}

pub(crate) struct D2PathBuilder {
    pub(crate) top_x: f64,
    pub(crate) top_y: f64,
    pub(crate) sx: f64,
    pub(crate) sy: f64,
    pub(crate) start: (f64, f64),
    pub(crate) current: (f64, f64),
    pub(crate) commands: String,
}

impl D2PathBuilder {
    pub(crate) fn new(top_x: f64, top_y: f64, sx: f64, sy: f64) -> Self {
        Self {
            top_x,
            top_y,
            sx,
            sy,
            start: (0.0, 0.0),
            current: (0.0, 0.0),
            commands: String::new(),
        }
    }

    pub(crate) fn relative(&self, base: (f64, f64), dx: f64, dy: f64) -> (f64, f64) {
        (
            d2_chop_precision(base.0 + self.sx * dx),
            d2_chop_precision(base.1 + self.sy * dy),
        )
    }

    pub(crate) fn absolute(&self, x: f64, y: f64) -> (f64, f64) {
        self.relative((self.top_x, self.top_y), x, y)
    }

    pub(crate) fn push_cmd(&mut self, cmd: String) {
        if !self.commands.is_empty() {
            self.commands.push(' ');
        }
        self.commands.push_str(&cmd);
    }

    pub(crate) fn start_at(&mut self, p: (f64, f64)) {
        self.start = p;
        self.push_cmd(format!("M {} {}", p.0, p.1));
        self.current = p;
    }

    pub(crate) fn z(&mut self) {
        self.push_cmd("Z".to_string());
        self.current = self.start;
    }

    pub(crate) fn l(&mut self, rel: bool, x: f64, y: f64) {
        let end = if rel {
            self.relative(self.current, x, y)
        } else {
            self.absolute(x, y)
        };
        self.push_cmd(format!("L {} {}", end.0, end.1));
        self.current = end;
    }

    pub(crate) fn c(&mut self, rel: bool, ctrls: [(f64, f64); 3]) {
        let map = |x: f64, y: f64| {
            if rel {
                self.relative(self.current, x, y)
            } else {
                self.absolute(x, y)
            }
        };
        let p2 = map(ctrls[0].0, ctrls[0].1);
        let p3 = map(ctrls[1].0, ctrls[1].1);
        let p4 = map(ctrls[2].0, ctrls[2].1);
        self.push_cmd(format!(
            "C {} {} {} {} {} {}",
            p2.0, p2.1, p3.0, p3.1, p4.0, p4.1
        ));
        self.current = p4;
    }

    pub(crate) fn h(&mut self, rel: bool, x: f64) {
        let end = if rel {
            self.relative(self.current, x, 0.0)
        } else {
            let mut pt = self.absolute(x, 0.0);
            pt.1 = self.current.1;
            pt
        };
        self.push_cmd(format!("H {}", end.0));
        self.current = end;
    }

    pub(crate) fn v(&mut self, rel: bool, y: f64) {
        let end = if rel {
            self.relative(self.current, 0.0, y)
        } else {
            let mut pt = self.absolute(0.0, y);
            pt.0 = self.current.0;
            pt
        };
        self.push_cmd(format!("V {}", end.1));
        self.current = end;
    }
}

pub(crate) fn d2_diamond_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut pc = D2PathBuilder::new(x, y, w / 77.0, h / 76.9);
    let p = pc.absolute(38.5, 76.9);
    pc.start_at(p);
    pc.c(true, [(-0.3, 0.0), (-0.5, -0.1), (-0.7, -0.3)]);
    pc.l(false, 0.3, 39.2);
    pc.c(true, [(-0.4, -0.4), (-0.4, -1.0), (0.0, -1.4)]);
    pc.l(false, 37.8, 0.3);
    pc.c(true, [(0.4, -0.4), (1.0, -0.4), (1.4, 0.0)]);
    pc.l(true, 37.5, 37.5);
    pc.c(true, [(0.4, 0.4), (0.4, 1.0), (0.0, 1.4)]);
    pc.l(false, 39.2, 76.6);
    pc.c(false, [(39.0, 76.8), (38.8, 76.9), (38.5, 76.9)]);
    pc.z();
    pc.commands
}

pub(crate) fn d2_hexagon_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let half_y_factor = 43.6 / 87.3;
    let mut pc = D2PathBuilder::new(x, y, w, h);
    let p = pc.absolute(0.25, 0.0);
    pc.start_at(p);
    pc.l(false, 0.0, half_y_factor);
    pc.l(false, 0.25, 1.0);
    pc.l(false, 0.75, 1.0);
    pc.l(false, 1.0, half_y_factor);
    pc.l(false, 0.75, 0.0);
    pc.z();
    pc.commands
}

pub(crate) fn d2_cloud_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut pc = D2PathBuilder::new(x, y, w / 834.0, h / 523.0);
    let p = pc.absolute(137.833, 182.833);
    pc.start_at(p);
    pc.c(true, [(0.0, 5.556), (-5.556, 11.111), (-11.111, 11.111)]);
    pc.c(
        true,
        [(-70.833, 6.944), (-126.389, 77.778), (-126.389, 163.889)],
    );
    pc.c(true, [(0.0, 91.667), (62.5, 165.278), (141.667, 165.278)]);
    pc.h(true, 537.5);
    pc.c(true, [(84.723, 0.0), (154.167, -79.167), (154.167, -175.0)]);
    pc.c(
        true,
        [(0.0, -91.667), (-63.89, -168.056), (-144.444, -173.611)],
    );
    pc.c(true, [(-5.556, 0.0), (-11.111, -4.167), (-12.5, -11.111)]);
    pc.c(
        true,
        [(-18.056, -93.055), (-101.39, -162.5), (-198.611, -162.5)],
    );
    pc.c(true, [(-63.889, 0.0), (-120.834, 29.167), (-156.944, 75.0)]);
    pc.c(true, [(-4.167, 5.556), (-11.111, 6.945), (-15.278, 5.556)]);
    pc.c(
        true,
        [(-13.889, -5.556), (-29.166, -8.333), (-45.833, -8.333)],
    );
    pc.c(
        false,
        [(196.167, 71.722), (143.389, 120.333), (137.833, 182.833)],
    );
    pc.z();
    pc.commands
}

pub(crate) fn d2_person_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut pc = D2PathBuilder::new(x, y, w / 68.3, h / 77.4);
    let p = pc.absolute(68.3, 77.4);
    pc.start_at(p);
    pc.h(false, 0.0);
    pc.v(true, -1.1);
    pc.c(true, [(0.0, -13.2), (7.5, -25.1), (19.3, -30.8)]);
    pc.c(false, [(12.8, 40.9), (8.9, 33.4), (8.9, 25.2)]);
    pc.c(false, [(8.9, 11.3), (20.2, 0.0), (34.1, 0.0)]);
    pc.c(true, [(13.9, 0.0), (25.2, 11.3), (25.2, 25.2)]);
    pc.c(true, [(0.0, 8.2), (-3.8, 15.6), (-10.4, 20.4)]);
    pc.c(true, [(11.8, 5.7), (19.3, 17.6), (19.3, 30.8)]);
    pc.v(true, 1.0);
    pc.h(false, 68.3);
    pc.z();
    pc.commands
}

pub(crate) fn d2_c4_person_paths(x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    let mut body = D2PathBuilder::new(x, y, 1.0, 1.0);
    let head_radius = w * 0.22;
    let body_top = head_radius * 1.8;
    let body_height = h - body_top;
    let corner_radius = (w * 0.175).min(body_height * 0.25);
    let k = 4.0 * (std::f64::consts::SQRT_2 - 1.0) / 3.0;
    let p = body.absolute(0.0, body_top + corner_radius);
    body.start_at(p);
    body.c(
        true,
        [
            (0.0, -k * corner_radius),
            (k * corner_radius, -corner_radius),
            (corner_radius, -corner_radius),
        ],
    );
    body.h(true, w - 2.0 * corner_radius);
    body.c(
        true,
        [
            (k * corner_radius, 0.0),
            (corner_radius, k * corner_radius),
            (corner_radius, corner_radius),
        ],
    );
    body.v(true, body_height - 2.0 * corner_radius);
    body.c(
        true,
        [
            (0.0, k * corner_radius),
            (-k * corner_radius, corner_radius),
            (-corner_radius, corner_radius),
        ],
    );
    body.h(true, -(w - 2.0 * corner_radius));
    body.c(
        true,
        [
            (-k * corner_radius, 0.0),
            (-corner_radius, -k * corner_radius),
            (-corner_radius, -corner_radius),
        ],
    );
    body.z();

    let mut head = D2PathBuilder::new(x, y, 1.0, 1.0);
    let cx = w / 2.0;
    let cy = head_radius;
    let hp = head.absolute(cx, cy - head_radius);
    head.start_at(hp);
    head.c(
        false,
        [
            (cx + head_radius * k, cy - head_radius),
            (cx + head_radius, cy - head_radius * k),
            (cx + head_radius, cy),
        ],
    );
    head.c(
        false,
        [
            (cx + head_radius, cy + head_radius * k),
            (cx + head_radius * k, cy + head_radius),
            (cx, cy + head_radius),
        ],
    );
    head.c(
        false,
        [
            (cx - head_radius * k, cy + head_radius),
            (cx - head_radius, cy + head_radius * k),
            (cx - head_radius, cy),
        ],
    );
    head.c(
        false,
        [
            (cx - head_radius, cy - head_radius * k),
            (cx - head_radius * k, cy - head_radius),
            (cx, cy - head_radius),
        ],
    );
    vec![body.commands, head.commands]
}

pub(crate) fn d2_cylinder_paths(x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    let mut arc_height = 24.0;
    if h < arc_height * 2.0 {
        arc_height = h / 2.0;
    }
    let multiplier = 0.45;
    let mut outer = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = outer.absolute(0.0, arc_height);
    outer.start_at(p);
    outer.c(false, [(0.0, 0.0), (w * multiplier, 0.0), (w / 2.0, 0.0)]);
    outer.c(
        false,
        [(w - w * multiplier, 0.0), (w, 0.0), (w, arc_height)],
    );
    outer.v(true, h - arc_height * 2.0);
    outer.c(false, [(w, h), (w - w * multiplier, h), (w / 2.0, h)]);
    outer.c(
        false,
        [(w * multiplier, h), (0.0, h), (0.0, h - arc_height)],
    );
    outer.v(true, -(h - arc_height * 2.0));
    outer.z();
    let mut inner = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = inner.absolute(0.0, arc_height);
    inner.start_at(p);
    inner.c(
        false,
        [
            (0.0, arc_height * 2.0),
            (w * multiplier, arc_height * 2.0),
            (w / 2.0, arc_height * 2.0),
        ],
    );
    inner.c(
        false,
        [
            (w - w * multiplier, arc_height * 2.0),
            (w, arc_height * 2.0),
            (w, arc_height),
        ],
    );
    vec![outer.commands, inner.commands]
}

pub(crate) fn d2_queue_paths(x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    let mut arc_width = 24.0;
    if w < arc_width * 2.0 {
        arc_width = w / 2.0;
    }
    let multiplier = 0.45;
    let mut outer = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = outer.absolute(arc_width, 0.0);
    outer.start_at(p);
    outer.h(true, w - 2.0 * arc_width);
    outer.c(false, [(w, 0.0), (w, h * multiplier), (w, h / 2.0)]);
    outer.c(false, [(w, h - h * multiplier), (w, h), (w - arc_width, h)]);
    outer.h(true, -(w - 2.0 * arc_width));
    outer.c(false, [(0.0, h), (0.0, h - h * multiplier), (0.0, h / 2.0)]);
    outer.c(false, [(0.0, h * multiplier), (0.0, 0.0), (arc_width, 0.0)]);
    outer.z();
    let mut inner = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = inner.absolute(w - arc_width, 0.0);
    inner.start_at(p);
    inner.c(
        false,
        [
            (w - 2.0 * arc_width, 0.0),
            (w - 2.0 * arc_width, h * multiplier),
            (w - 2.0 * arc_width, h / 2.0),
        ],
    );
    inner.c(
        false,
        [
            (w - 2.0 * arc_width, h - h * multiplier),
            (w - 2.0 * arc_width, h),
            (w - arc_width, h),
        ],
    );
    vec![outer.commands, inner.commands]
}

pub(crate) fn d2_package_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut top_width = w * 0.5;
    if w >= 2.0 * 50.0 {
        top_width = top_width.clamp(50.0, 150.0);
    }
    let top_height = (h * 0.2).min(55.0);
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(0.0, 0.0);
    pc.start_at(p);
    pc.l(false, top_width, 0.0);
    pc.l(false, top_width, top_height);
    pc.l(false, w, top_height);
    pc.l(false, w, h);
    pc.l(false, 0.0, h);
    pc.z();
    pc.commands
}

pub(crate) fn d2_step_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut wedge_width = 35.0;
    if w <= wedge_width {
        wedge_width = w / 2.0;
    }
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(0.0, 0.0);
    pc.start_at(p);
    pc.l(false, w - wedge_width, 0.0);
    pc.l(false, w, h / 2.0);
    pc.l(false, w - wedge_width, h);
    pc.l(false, 0.0, h);
    pc.l(false, wedge_width, h / 2.0);
    pc.z();
    pc.commands
}

pub(crate) fn d2_callout_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut tip_width = 30.0;
    if w < tip_width * 2.0 {
        tip_width = w / 2.0;
    }
    let mut tip_height = 45.0;
    if h < tip_height * 2.0 {
        tip_height = h / 2.0;
    }
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(0.0, 0.0);
    pc.start_at(p);
    pc.v(true, h - tip_height);
    pc.h(true, w / 2.0);
    pc.v(true, tip_height);
    pc.l(true, tip_width, -tip_height);
    pc.h(true, w / 2.0 - tip_width);
    pc.v(true, -(h - tip_height));
    pc.h(true, -w);
    pc.z();
    pc.commands
}

pub(crate) fn d2_stored_data_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut wedge_width = 15.0;
    let multiplier = 0.27;
    if w < wedge_width * 2.0 {
        wedge_width = w / 2.0;
    }
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(wedge_width, 0.0);
    pc.start_at(p);
    pc.h(true, w - wedge_width);
    pc.c(
        false,
        [
            (w - wedge_width * multiplier, 0.0),
            (w - wedge_width, h * multiplier),
            (w - wedge_width, h / 2.0),
        ],
    );
    pc.c(
        false,
        [
            (w - wedge_width, h - h * multiplier),
            (w - wedge_width * multiplier, h),
            (w, h),
        ],
    );
    pc.h(true, -(w - wedge_width));
    pc.c(
        false,
        [
            (wedge_width - wedge_width * multiplier, h),
            (0.0, h - h * multiplier),
            (0.0, h / 2.0),
        ],
    );
    pc.c(
        false,
        [
            (0.0, h * multiplier),
            (wedge_width - wedge_width * multiplier, 0.0),
            (wedge_width, 0.0),
        ],
    );
    pc.z();
    pc.commands
}

pub(crate) fn d2_page_paths(x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    let mut outer = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = outer.absolute(0.5, 0.0);
    outer.start_at(p);
    outer.h(false, w - 20.8164);
    outer.c(
        false,
        [
            (w - 19.6456, 0.0),
            (w - 18.521, 0.456297),
            (w - 17.6811, 1.27202),
        ],
    );
    outer.l(false, w - 1.3647, 17.12);
    outer.c(false, [(w - 0.4923, 17.9674), (w, 19.1318), (w, 20.348)]);
    outer.v(false, h - 0.5);
    outer.c(false, [(w, h - 0.2239), (w - 0.2239, h), (w - 0.5, h)]);
    outer.h(false, 0.499999);
    outer.c(false, [(0.223857, h), (0.0, h - 0.2239), (0.0, h - 0.5)]);
    outer.v(false, 0.499999);
    outer.c(false, [(0.0, 0.223857), (0.223857, 0.0), (0.5, 0.0)]);
    outer.z();

    let mut inner = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = inner.absolute(w - 1.08197, h);
    inner.start_at(p);
    inner.h(false, 1.08196);
    inner.c(
        true,
        [(-0.64918, 0.0), (-1.08196, -0.43287), (-1.08196, -1.08219)],
    );
    inner.v(false, 1.08219);
    inner.c(
        true,
        [(0.0, -0.64931), (0.43278, -1.08219), (1.08196, -1.08219)],
    );
    inner.h(true, w - 22.72132);
    inner.c(
        true,
        [(0.64918, 0.0), (1.08196, 0.43287), (1.08196, 1.08219)],
    );
    inner.v(true, 17.09863);
    inner.c(
        true,
        [(0.0, 1.29863), (0.86557, 2.38082), (2.38032, 2.38082)],
    );
    inner.h(false, w - 1.08197);
    inner.c(
        true,
        [(0.64918, 0.0), (1.08196, 0.43287), (1.08196, 1.08196)],
    );
    inner.v(false, h - 1.0822);
    inner.c(
        false,
        [(w - 1.0, h - 0.43288), (w - 0.43279, h), (w - 1.08197, h)],
    );
    inner.z();
    vec![outer.commands, inner.commands]
}

pub(crate) fn d2_parallelogram_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut wedge_width = 26.0;
    if w <= wedge_width {
        wedge_width = w / 2.0;
    }
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(wedge_width, 0.0);
    pc.start_at(p);
    pc.l(false, w, 0.0);
    pc.l(false, w - wedge_width, h);
    pc.l(false, 0.0, h);
    pc.l(false, 0.0, h);
    pc.z();
    pc.commands
}

pub(crate) fn d2_document_path(x: f64, y: f64, w: f64, h: f64) -> String {
    const DOC_PATH_HEIGHT: f64 = 18.925;
    const DOC_PATH_BOTTOM: f64 = 16.3;
    let mut pc = D2PathBuilder::new(x, y, w, h);
    let p = pc.absolute(0.0, DOC_PATH_BOTTOM / DOC_PATH_HEIGHT);
    pc.start_at(p);
    pc.l(false, 0.0, 0.0);
    pc.l(false, 1.0, 0.0);
    pc.l(false, 1.0, DOC_PATH_BOTTOM / DOC_PATH_HEIGHT);
    pc.c(
        false,
        [
            (5.0 / 6.0, 12.8 / DOC_PATH_HEIGHT),
            (2.0 / 3.0, 12.8 / DOC_PATH_HEIGHT),
            (1.0 / 2.0, DOC_PATH_BOTTOM / DOC_PATH_HEIGHT),
        ],
    );
    pc.c(
        false,
        [
            (1.0 / 3.0, 19.8 / DOC_PATH_HEIGHT),
            (1.0 / 6.0, 19.8 / DOC_PATH_HEIGHT),
            (0.0, DOC_PATH_BOTTOM / DOC_PATH_HEIGHT),
        ],
    );
    pc.z();
    pc.commands
}

pub(crate) fn d2_shape_paths(shape: &str, x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    match shape {
        "diamond" => vec![d2_diamond_path(x, y, w, h)],
        "hexagon" => vec![d2_hexagon_path(x, y, w, h)],
        "cloud" => vec![d2_cloud_path(x, y, w, h)],
        "person" => vec![d2_person_path(x, y, w, h)],
        "c4-person" | "c4_person" => d2_c4_person_paths(x, y, w, h),
        "cylinder" => d2_cylinder_paths(x, y, w, h),
        "queue" => d2_queue_paths(x, y, w, h),
        "package" => vec![d2_package_path(x, y, w, h)],
        "step" => vec![d2_step_path(x, y, w, h)],
        "callout" => vec![d2_callout_path(x, y, w, h)],
        "stored_data" => vec![d2_stored_data_path(x, y, w, h)],
        "page" => d2_page_paths(x, y, w, h),
        "parallelogram" => vec![d2_parallelogram_path(x, y, w, h)],
        "document" => vec![d2_document_path(x, y, w, h)],
        _ => Vec::new(),
    }
}

pub(crate) fn d2_shape_paths_at(shape: &str, x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    d2_shape_paths(shape, x, y, w, h)
}

pub(crate) fn d2_inner_box(shape: &str, x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    match shape {
        "oval" => {
            let rx = w / 2.0;
            let ry = h / 2.0;
            let theta = (ry.atan2(rx) as f32) as f64;
            let (sin, cos) = (theta.sin(), theta.cos());
            let r = rx * ry / ((rx * sin).powi(2) + (ry * cos).powi(2)).sqrt();
            let dx = (rx - cos * r).ceil();
            let dy = (ry - sin * r).ceil();
            (x + dx, y + dy, w - 2.0 * dx, h - 2.0 * dy)
        }
        "circle" => {
            let r = w / 2.0;
            let half_length = r * std::f64::consts::SQRT_2 / 2.0;
            let d = (r - half_length).ceil();
            (x + d, y + d, w - 2.0 * d, h - 2.0 * d)
        }
        "diamond" => (x + w / 4.0, y + h / 4.0, w / 2.0, h / 2.0),
        "hexagon" => (x + w / 6.0, y + h / 6.0, w / 1.5, h / 1.5),
        "person" => {
            let shoulder = (20.2 / 68.3) * w;
            (x + shoulder, y, w - 2.0 * shoulder, h)
        }
        "c4-person" | "c4_person" => {
            let head_radius = w * 0.22;
            let body_top = head_radius + head_radius * 0.8;
            let horizontal = w * 0.05;
            let vertical = h * 0.03;
            (
                x + horizontal,
                y + body_top + vertical,
                w - 2.0 * horizontal,
                h - body_top - 2.0 * vertical,
            )
        }
        "cylinder" => {
            let mut arc = 24.0;
            if h < 48.0 {
                arc = h / 2.0;
            }
            (x, y + 2.0 * arc, w, h - 3.0 * arc)
        }
        "queue" => {
            let mut arc = 24.0;
            if w < 48.0 {
                arc = w / 2.0;
            }
            (x + arc, y, w - 3.0 * arc, h)
        }
        "package" => {
            let top_height = (h * 0.2).min(55.0);
            (x, y + top_height, w, h - top_height)
        }
        "step" => (x + 35.0, y, w - 70.0, h),
        "callout" => {
            let tip = if h < 90.0 { h / 2.0 } else { 45.0 };
            (x, y, w, h - tip)
        }
        "stored_data" => (x + 15.0, y, w - 30.0, h),
        "parallelogram" => {
            let wedge = if w <= 26.0 { w / 2.0 } else { 26.0 };
            (x + wedge, y, w - 2.0 * wedge, h)
        }
        "document" => (x, y, w, h * 14.0 / 18.925),
        "page" => {
            let mut width = w;
            if h < 3.0 * 20.348 {
                width -= 20.8164;
            }
            (x, y, width, h)
        }
        _ => (x, y, w, h),
    }
}

pub(crate) fn d2_label_top_left(
    pos: &str,
    sx: f64,
    sy: f64,
    sw: f64,
    sh: f64,
    lw: f64,
    lh: f64,
) -> (f64, f64) {
    let padding = 5.0;
    let cx = sx + sw / 2.0;
    let cy = sy + sh / 2.0;
    match pos {
        "OUTSIDE_TOP_LEFT" => (sx - padding, sy - padding - lh),
        "OUTSIDE_TOP_CENTER" => (cx - lw / 2.0, sy - padding - lh),
        "OUTSIDE_TOP_RIGHT" => (sx + sw - lw - padding, sy - padding - lh),
        "OUTSIDE_LEFT_TOP" => (sx - padding - lw, sy + padding),
        "OUTSIDE_LEFT_MIDDLE" => (sx - padding - lw, cy - lh / 2.0),
        "OUTSIDE_LEFT_BOTTOM" => (sx - padding - lw, sy + sh - lh - padding),
        "OUTSIDE_RIGHT_TOP" => (sx + sw + padding, sy + padding),
        "OUTSIDE_RIGHT_MIDDLE" => (sx + sw + padding, cy - lh / 2.0),
        "OUTSIDE_RIGHT_BOTTOM" => (sx + sw + padding, sy + sh - lh - padding),
        "OUTSIDE_BOTTOM_LEFT" => (sx + padding, sy + sh + padding),
        "OUTSIDE_BOTTOM_CENTER" => (cx - lw / 2.0, sy + sh + padding),
        "OUTSIDE_BOTTOM_RIGHT" => (sx + sw - lw - padding, sy + sh + padding),
        "INSIDE_TOP_LEFT" => (sx + padding, sy + padding),
        "INSIDE_TOP_CENTER" => (cx - lw / 2.0, sy + padding),
        "INSIDE_TOP_RIGHT" => (sx + sw - lw - padding, sy + padding),
        "INSIDE_MIDDLE_LEFT" => (sx + padding, cy - lh / 2.0),
        "INSIDE_MIDDLE_RIGHT" => (sx + sw - lw - padding, cy - lh / 2.0),
        "INSIDE_BOTTOM_LEFT" => (sx + padding, sy + sh - lh - padding),
        "INSIDE_BOTTOM_CENTER" => (cx - lw / 2.0, sy + sh - lh - padding),
        "INSIDE_BOTTOM_RIGHT" => (sx + sw - lw - padding, sy + sh - lh - padding),
        "BORDER_TOP_LEFT" => (sx + padding, sy - lh / 2.0),
        "BORDER_TOP_CENTER" => (cx - lw / 2.0, sy - lh / 2.0),
        "BORDER_TOP_RIGHT" => (sx + sw - lw - padding, sy - lh / 2.0),
        "BORDER_LEFT_TOP" => (sx - lw / 2.0, sy + padding),
        "BORDER_LEFT_MIDDLE" => (sx - lw / 2.0, cy - lh / 2.0),
        "BORDER_LEFT_BOTTOM" => (sx - lw / 2.0, sy + sh - lh - padding),
        "BORDER_RIGHT_TOP" => (sx + sw - lw / 2.0, sy + padding),
        "BORDER_RIGHT_MIDDLE" => (sx + sw - lw / 2.0, cy - lh / 2.0),
        "BORDER_RIGHT_BOTTOM" => (sx + sw - lw / 2.0, sy + sh - lh - padding),
        "BORDER_BOTTOM_LEFT" => (sx + padding, sy + sh - lh / 2.0),
        "BORDER_BOTTOM_CENTER" => (cx - lw / 2.0, sy + sh - lh / 2.0),
        "BORDER_BOTTOM_RIGHT" => (sx + sw - lw - padding, sy + sh - lh / 2.0),
        _ => (cx - lw / 2.0, cy - lh / 2.0),
    }
}

pub(crate) fn d2_node_label_position(
    shape: &str,
    has_icon: bool,
    label_w: f64,
    label_h: f64,
    width: f64,
    height: f64,
) -> &'static str {
    let mut pos = if matches!(shape, "image" | "person") {
        "OUTSIDE_BOTTOM_CENTER"
    } else if has_icon {
        "INSIDE_TOP_CENTER"
    } else {
        "INSIDE_MIDDLE_CENTER"
    };
    if label_w > width || label_h > height {
        pos = "OUTSIDE_BOTTOM_CENTER";
    }
    pos
}

pub(crate) fn d2_label_size(
    label: &str,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> (f64, f64) {
    if label.is_empty() {
        return (0.0, 0.0);
    }
    let metrics = DialectProfile::D2.metrics();
    let (w, h) = metrics.measure_d2_go(label, family, size as i32, bold, italic);
    (w as f64, h as f64)
}

pub(crate) fn d2_split_class_member<'a>(
    raw_name: &'a str,
    raw_ty: &'a str,
) -> (&'static str, &'a str, String, bool) {
    let (token, name) = match raw_name.as_bytes().first() {
        Some(b'+') => ("+", &raw_name[1..]),
        Some(b'-') => ("-", &raw_name[1..]),
        Some(b'#') => ("#", &raw_name[1..]),
        _ => ("+", raw_name),
    };
    if name.contains('(') {
        let ret = if raw_ty.is_empty() { "void" } else { raw_ty };
        (token, name, ret.to_string(), true)
    } else {
        (token, name, raw_ty.to_string(), false)
    }
}

pub(crate) fn d2_constraint_abbr(constraints: &[String]) -> String {
    constraints
        .iter()
        .map(|c| match c.as_str() {
            "primary_key" => "PK",
            "foreign_key" => "FK",
            "unique" => "UNQ",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn d2_emit_class_or_table(
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    shape: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    theme: &DialectTheme,
    palette: &D2Palette,
) -> Option<f64> {
    if !matches!(shape, "class" | "sql_table") {
        return None;
    }
    let metrics = DialectProfile::D2.metrics();
    let fill_color = op
        .and_then(|op| style_color_cow(op, "fill"))
        .unwrap_or(std::borrow::Cow::Borrowed(palette.n1.as_str()));
    let stroke_color = op
        .and_then(|op| style_color_cow(op, "stroke"))
        .unwrap_or(std::borrow::Cow::Borrowed(palette.n7.as_str()));
    let stroke_width = op
        .and_then(|op| style_f64(op, "stroke-width"))
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(theme.stroke_width);
    let radius = op
        .and_then(|op| style_f64(op, "border-radius"))
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.0);
    let font_size = op
        .and_then(|op| style_f64(op, "font-size"))
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(20.0);
    let header_font_size = font_size + 4.0;
    let label = op.and_then(|op| attr_str_opt(op, "label")).unwrap_or("");
    let header_color = op
        .and_then(|op| style_color_cow(op, "font-color"))
        .unwrap_or_else(|| stroke_color.clone());
    let id = op.and_then(|op| attr_str_opt(op, "id")).unwrap_or("node");
    let outline_extra = [("join", "round")];
    if radius > 0.0 {
        let mut geometry = BTreeMap::new();
        geometry.insert("shape".to_string(), Attr::str("rect"));
        geometry.insert("x".to_string(), Attr::float(x));
        geometry.insert("y".to_string(), Attr::float(y));
        geometry.insert("width".to_string(), Attr::float(w));
        geometry.insert("height".to_string(), Attr::float(h));
        geometry.insert("rx".to_string(), Attr::float(radius));
        builder.shape_geometry_styled(
            format!("node-shape:{}", id),
            geometry,
            stroke_color.as_ref(),
            fill_color.as_ref(),
            stroke_width,
            &outline_extra,
        );
    } else {
        builder.shape_typed_styled(
            format!("node-shape:{}", id),
            "rect",
            x,
            y,
            w,
            h,
            stroke_color.as_ref(),
            fill_color.as_ref(),
            stroke_width,
            &outline_extra,
        );
    }
    let label_lines: Vec<String> = if label.is_empty() {
        Vec::new()
    } else {
        label.split('\n').map(str::to_string).collect()
    };
    if shape == "class" {
        let members = op
            .map(|op| d2_columns(op, "class_members"))
            .unwrap_or_default();
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        for (raw_name, raw_ty, _) in &members {
            let (token, name, ty, is_method) = d2_split_class_member(raw_name, raw_ty);
            if is_method {
                methods.push((token, name.to_string(), ty));
            } else {
                fields.push((token, name.to_string(), ty));
            }
        }
        let n_rows = 2 + fields.len() + methods.len();
        let row_height = h / n_rows as f64;
        let (_, lh) = if label.is_empty() {
            (0, 0)
        } else {
            metrics.measure_d2_go(
                label,
                "Source Code Pro",
                header_font_size as i32,
                false,
                false,
            )
        };
        let header_height = (2.0 * row_height).max(lh as f64 + 10.0);
        builder.shape_typed_styled(
            format!("class-header:{}", id),
            "rect",
            x,
            y,
            w,
            header_height,
            fill_color.as_ref(),
            "none",
            0.0,
            &[],
        );
        if !label_lines.is_empty() {
            let tx = x + w / 2.0;
            let lty = y + (header_height - lh as f64) / 2.0;
            let ty = lty + font_size;
            let _ = builder.text_styled(
                format!("class-title:{}", id),
                tx,
                ty,
                &label_lines,
                "middle",
                header_font_size,
                header_color.as_ref(),
                Some("Source Code Pro"),
                false,
            );
        }
        let mut row_y = y + header_height;
        for (token, name, ty) in &fields {
            let text_y = row_y + (row_height - font_size) / 2.0 + font_size * 0.75;
            let _ = builder.text_styled(
                format!("class-prefix:{}:{}", id, name),
                x + 10.0,
                text_y,
                &[(*token).to_string()],
                "start",
                font_size,
                palette.b1.as_str(),
                Some("Source Code Pro"),
                false,
            );
            if !name.is_empty() {
                let _ = builder.text_styled(
                    format!("class-name:{}:{}", id, name),
                    x + 30.0,
                    text_y,
                    std::slice::from_ref(name),
                    "start",
                    font_size,
                    fill_color.as_ref(),
                    Some("Source Code Pro"),
                    false,
                );
            }
            if !ty.is_empty() {
                let _ = builder.text_styled(
                    format!("class-type:{}:{}", id, name),
                    x + w - 20.0,
                    text_y,
                    std::slice::from_ref(ty),
                    "end",
                    font_size,
                    colors::C51,
                    Some("Source Code Pro"),
                    false,
                );
            }
            row_y += row_height;
        }
        let sep_inset = if radius > 0.0 && methods.is_empty() {
            radius.min(w / 2.0)
        } else {
            0.0
        };
        let sep = vec![
            PathSegment::new('M', vec![x + sep_inset, row_y]),
            PathSegment::new('L', vec![x + w - sep_inset, row_y]),
        ];
        builder.path_styled(
            format!("class-separator:{}", id),
            &sep,
            fill_color.as_ref(),
            1.0,
            &[],
        );
        for (token, name, ty) in &methods {
            let text_y = row_y + (row_height - font_size) / 2.0 + font_size * 0.75;
            let _ = builder.text_styled(
                format!("class-prefix:{}:{}", id, name),
                x + 10.0,
                text_y,
                &[(*token).to_string()],
                "start",
                font_size,
                palette.b1.as_str(),
                Some("Source Code Pro"),
                false,
            );
            if !name.is_empty() {
                let _ = builder.text_styled(
                    format!("class-name:{}:{}", id, name),
                    x + 30.0,
                    text_y,
                    std::slice::from_ref(name),
                    "start",
                    font_size,
                    fill_color.as_ref(),
                    Some("Source Code Pro"),
                    false,
                );
            }
            if !ty.is_empty() {
                let _ = builder.text_styled(
                    format!("class-type:{}:{}", id, name),
                    x + w - 20.0,
                    text_y,
                    std::slice::from_ref(ty),
                    "end",
                    font_size,
                    colors::C51,
                    Some("Source Code Pro"),
                    false,
                );
            }
            row_y += row_height;
        }
        return Some(stroke_width);
    }
    let columns = op.map(|op| d2_columns(op, "columns")).unwrap_or_default();
    let col_count = columns.len();
    let row_height = h / (1 + col_count) as f64;
    builder.shape_typed_styled(
        format!("table-header:{}", id),
        "rect",
        x,
        y,
        w,
        row_height,
        fill_color.as_ref(),
        "none",
        0.0,
        &[],
    );
    if !label_lines.is_empty() {
        let (_, lh) = metrics.measure_d2_go(
            label,
            "Source Sans Pro",
            header_font_size as i32,
            true,
            false,
        );
        let lty = y + (row_height - lh as f64) / 2.0;
        let ty = lty + lh as f64 * 0.75;
        let _ = builder.text_styled(
            format!("table-title:{}", id),
            x + 10.0,
            ty,
            &label_lines,
            "start",
            header_font_size,
            header_color.as_ref(),
            Some("Source Sans Pro"),
            false,
        );
    }
    let longest_name_w = columns
        .iter()
        .map(|(name, _, _)| {
            metrics
                .measure_d2_go(name, "Source Sans Pro", font_size as i32, false, false)
                .0 as f64
        })
        .fold(0.0f64, f64::max);
    let mut row_y = y + row_height;
    let column_count = columns.len();
    for (col_idx, (name, ty, constraints)) in columns.iter().enumerate() {
        let text_y = row_y + (row_height - font_size) / 2.0 + font_size * 0.75;
        if !name.is_empty() {
            let _ = builder.text_styled(
                format!("table-name:{}:{}", id, name),
                x + 10.0,
                text_y,
                std::slice::from_ref(name),
                "start",
                font_size,
                palette.b1.as_str(),
                Some("Source Sans Pro"),
                false,
            );
        }
        if !ty.is_empty() {
            let _ = builder.text_styled(
                format!("table-type:{}:{}", id, name),
                x + 10.0 + longest_name_w + 20.0,
                text_y,
                std::slice::from_ref(ty),
                "start",
                font_size,
                palette.n2.as_str(),
                Some("Source Sans Pro"),
                false,
            );
        }
        let abbr = d2_constraint_abbr(constraints);
        if !abbr.is_empty() {
            let _ = builder.text_styled(
                format!("table-constraint:{}:{}", id, name),
                x + w - 10.0,
                text_y,
                &[abbr],
                "end",
                font_size,
                colors::C51,
                Some("Source Sans Pro"),
                false,
            );
        }
        row_y += row_height;
        let sep_inset = if radius > 0.0 && col_idx + 1 == column_count {
            radius.min(w / 2.0)
        } else {
            0.0
        };
        let sep = vec![
            PathSegment::new('M', vec![x + sep_inset, row_y]),
            PathSegment::new('L', vec![x + w - sep_inset, row_y]),
        ];
        builder.path_styled(
            format!("table-separator:{}:{}", id, name),
            &sep,
            fill_color.as_ref(),
            2.0,
            &[],
        );
    }
    Some(stroke_width)
}

pub(crate) const D2_TOOLTIP_SVG: &str = include_str!("icons/tooltip.svg");
pub(crate) const D2_LINK_SVG: &str = include_str!("icons/link.svg");

pub(crate) fn d2_icon_id(raw: &str) -> String {
    raw.chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect()
}

pub(crate) fn d2_clean_link(raw: &str) -> Option<String> {
    let val = raw.trim();
    if val.is_empty() {
        return None;
    }
    let is_remote = |s: &str| -> bool {
        if s.starts_with('/') {
            return true;
        }
        let bytes = s.as_bytes();
        if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
            return false;
        }
        let mut i = 1;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b':' {
                return true;
            }
            if !(b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.') {
                break;
            }
            i += 1;
        }
        false
    };
    let normalized = if is_remote(val) {
        val.to_string()
    } else {
        let first = val.split('.').next().unwrap_or("");
        if matches!(first, "layers" | "scenarios" | "steps") {
            format!("root.{val}")
        } else {
            val.to_string()
        }
    };
    if is_remote(&normalized) {
        return Some(normalized);
    }
    let first = normalized.split('.').next().unwrap_or("");
    (first == "root").then_some(normalized)
}

pub(crate) fn d2_emit_appendix(
    appendix: &mut Vec<Operation>,
    op: Option<&Operation>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    shape: &str,
    id: &str,
) {
    let Some(op) = op else {
        return;
    };
    let tooltip = attr_str_opt_from_opt_metadata(op, "tooltip")
        .or_else(|| d2_node_prop(op, "tooltip"))
        .filter(|value| !value.is_empty());
    let link = attr_str_opt_from_opt_metadata(op, "URL")
        .or_else(|| d2_node_prop(op, "link"))
        .filter(|value| !value.is_empty())
        .and_then(d2_clean_link);
    if tooltip.is_none() && link.is_none() {
        return;
    }
    let both_icons = tooltip.is_some() && link.is_some();
    let mut corner = Point::new(x + width, y);
    let mut center = Point::new(x + width / 2.0, y + height / 2.0);
    let offset = (-32.0, 0.0);
    let mut left_on_shape = false;
    match shape {
        "step" | "hexagon" | "queue" | "page" => {
            center.y = y;
        }
        "package" => {
            center.x = x + width;
        }
        "circle" | "oval" | "diamond" | "person" | "cloud" | "cylinder" if both_icons => {
            left_on_shape = true;
            corner.x += offset.0;
            corner.y += offset.1;
        }
        _ => {}
    }
    let v1 = (corner.x - center.x, corner.y - center.y);
    let end = Point::new(corner.x + v1.0, corner.y + v1.1);
    let bbox = (x, y, width, height);
    let p1 = if d2_trace_shape_is_rect(shape) {
        corner
    } else {
        d2_trace_to_shape_border(shape, bbox, corner, end).unwrap_or(corner)
    };
    let p2 = if both_icons {
        if left_on_shape {
            Some(Point::new(p1.x - offset.0, p1.y - offset.1))
        } else {
            Some(Point::new(p1.x + offset.0, p1.y + offset.1))
        }
    } else {
        None
    };
    let (tooltip_p, link_p) = if both_icons && left_on_shape {
        (p2.unwrap_or(p1), p1)
    } else {
        (p1, p2.unwrap_or(p1))
    };
    let suffix = d2_icon_id(id);
    let push_icon =
        |appendix: &mut Vec<Operation>, name: &str, template: &str, px: f64, py: f64| {
            let svg = template
                .replace("%[1]s", "d2icons")
                .replace("%[2]s", &suffix);
            let ix = px.ceil() - 16.0;
            let iy = py.ceil() - 16.0;
            let image = Operation::new("draw.image")
                .with_attr("id", Attr::str(format!("appendix-{name}:{id}")))
                .with_attr("source", Attr::str(format!("{name}.svg")))
                .with_attr("embedded", Attr::Bytes(svg.into_bytes()))
                .with_attr(
                    "bbox",
                    Attr::dict([
                        ("x", Attr::float(ix)),
                        ("y", Attr::float(iy)),
                        ("w", Attr::float(32.0)),
                        ("h", Attr::float(32.0)),
                    ]),
                );
            appendix.push(image);
        };
    if tooltip.is_some() {
        push_icon(
            appendix,
            "tooltip",
            D2_TOOLTIP_SVG,
            tooltip_p.x,
            tooltip_p.y,
        );
    }
    if link.is_some() {
        push_icon(appendix, "link", D2_LINK_SVG, link_p.x, link_p.y);
    }
}

pub(crate) fn d2_parse_color(color: &str) -> Option<(f64, f64, f64)> {
    let color = color.trim();
    if let Some(hex) = color.strip_prefix('#') {
        return match hex.len() {
            3 => {
                let val = u32::from_str_radix(hex, 16).ok()?;
                let r = ((val >> 8) & 0xF) as u8;
                let g = ((val >> 4) & 0xF) as u8;
                let b = (val & 0xF) as u8;
                Some((
                    ((r << 4) | r) as f64 / 255.0,
                    ((g << 4) | g) as f64 / 255.0,
                    ((b << 4) | b) as f64 / 255.0,
                ))
            }
            6 | 8 => {
                let val = u32::from_str_radix(hex, 16).ok()?;
                Some((
                    ((val >> 16) & 0xFF) as f64 / 255.0,
                    ((val >> 8) & 0xFF) as f64 / 255.0,
                    (val & 0xFF) as f64 / 255.0,
                ))
            }
            _ => None,
        };
    }
    let lower = color.to_ascii_lowercase();
    let named = match lower.as_str() {
        "black" => Some(0x000000u32),
        "white" => Some(0xFFFFFF),
        "red" => Some(0xFF0000),
        "green" => Some(0x008000),
        "blue" => Some(0x0000FF),
        "yellow" => Some(0xFFFF00),
        "orange" => Some(0xFFA500),
        "purple" => Some(0x800080),
        "maroon" => Some(0x800000),
        "beige" => Some(0xF5F5DC),
        "cornflowerblue" => Some(0x6495ED),
        "darkcyan" => Some(0x008B8B),
        "darkorange" => Some(0xFF8C00),
        "gold" => Some(0xFFD700),
        "honeydew" => Some(0xF0FFF0),
        "lavender" => Some(0xE6E6FA),
        "lightcyan" => Some(0xE0FFFF),
        "lightgray" => Some(0xD3D3D3),
        "lightgrey" => Some(0xD3D3D3),
        "lightsteelblue" => Some(0xB0C4DE),
        "mistyrose" => Some(0xFFE4E1),
        _ => None,
    };
    if let Some(rgb) = named {
        return Some((
            ((rgb >> 16) & 0xFF) as f64 / 255.0,
            ((rgb >> 8) & 0xFF) as f64 / 255.0,
            (rgb & 0xFF) as f64 / 255.0,
        ));
    }
    for prefix in ["rgb(", "rgba("] {
        if let Some(rest) = lower.strip_prefix(prefix).and_then(|s| s.strip_suffix(')')) {
            let parts: Vec<&str> = rest.split(',').collect();
            if parts.len() >= 3 {
                let parse = |p: &str| -> Option<f64> {
                    let p = p.trim();
                    if let Some(pct) = p.strip_suffix('%') {
                        pct.trim().parse::<f64>().ok().map(|v| v / 100.0)
                    } else {
                        p.parse::<f64>().ok().map(|v| v / 255.0)
                    }
                };
                return Some((parse(parts[0])?, parse(parts[1])?, parse(parts[2])?));
            }
        }
    }
    None
}

pub(crate) fn d2_darken_color(color: &str) -> String {
    match color.trim().to_ascii_uppercase().as_str() {
        colors::C44 => return colors::C44.to_string(),
        colors::C45 => return colors::C44.to_string(),
        colors::C3 => return colors::C45.to_string(),
        colors::C4 => return colors::C3.to_string(),
        colors::C46 => return colors::C4.to_string(),
        colors::C6 => return colors::C46.to_string(),
        colors::C0 => return colors::C6.to_string(),
        colors::C47 => return colors::C47.to_string(),
        colors::C48 => return colors::C48.to_string(),
        colors::C49 => return colors::C48.to_string(),
        colors::C50 => return colors::C49.to_string(),
        colors::C51 => return colors::C51.to_string(),
        _ => {}
    }
    let Some((r, g, b)) = d2_parse_color(color) else {
        return color.to_string();
    };
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let (h, s) = if (max - min).abs() < f64::EPSILON {
        (0.0, 0.0)
    } else {
        let d = max - min;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let h = if (max - r).abs() < f64::EPSILON {
            let mut h = (g - b) / d;
            if g < b {
                h += 6.0;
            }
            h
        } else if (max - g).abs() < f64::EPSILON {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h / 6.0, s)
    };
    let new_l = (l - 0.1).max(0.0);
    let q = if new_l < 0.5 {
        new_l * (1.0 + s)
    } else {
        new_l + s - new_l * s
    };
    let p = 2.0 * new_l - q;
    let hue = |mut t: f64| -> f64 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 1.0 / 2.0 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    };
    let (nr, ng, nb) = if s == 0.0 {
        (new_l, new_l, new_l)
    } else {
        (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
    };
    let to_u8 = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", to_u8(nr), to_u8(ng), to_u8(nb))
}

pub(crate) fn d2_border_mask_attr(
    shape: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    stroke_width: f64,
    dash: Option<&str>,
) -> Attr {
    let px = x as i64;
    let py = y as i64;
    let wi = w as i64;
    let hi = h as i64;
    let off = 15i64;
    let d = if shape == "hexagon" {
        let wi_i = wi as i32;
        let hi_i = hi as i32;
        let off_i = off as i32;
        let y_off = off_i / 2;
        let half_y_factor = 43.6f64 / 87.3f64;
        let sc = |v: i32, f: f64| (v as f64 * f) as i32;
        let mut segments: Vec<String> = Vec::new();
        let move_to = |mx: i32, my: i32| format!("M{},{}", mx + px as i32, my + py as i32);
        let line_to = |mx: i32, my: i32| format!("L{},{}", mx + px as i32, my + py as i32);
        segments.push(move_to(sc(wi_i, 0.25), 0));
        for (mx, my) in [
            (sc(wi_i, 0.25) + off_i, -y_off),
            (sc(wi_i, 0.75) + off_i, -y_off),
            (wi_i + off_i, sc(hi_i, half_y_factor) - y_off),
            (sc(wi_i, 0.75) + off_i, hi_i - y_off),
            (sc(wi_i, 0.75), hi_i),
            (sc(wi_i, 0.25), hi_i),
            (0, sc(hi_i, half_y_factor)),
            (sc(wi_i, 0.25), 0),
            (sc(wi_i, 0.75), 0),
            (wi_i, sc(hi_i, half_y_factor)),
            (sc(wi_i, 0.75), hi_i),
        ] {
            segments.push(line_to(mx, my));
        }
        for (mx, my) in [
            (sc(wi_i, 0.75), 0),
            (wi_i, sc(hi_i, half_y_factor)),
            (sc(wi_i, 0.75), hi_i),
        ] {
            segments.push(move_to(mx, my));
            segments.push(line_to(mx + off_i, my - y_off));
        }
        segments.join("")
    } else {
        format!(
            "M{},{}L{},{}L{},{}L{},{}L{},{}L{},{}L{},{}L{},{}L{},{}M{},{}L{},{}",
            px,
            py,
            px + off,
            py - off,
            px + wi + off,
            py - off,
            px + wi + off,
            py + hi - off,
            px + wi,
            py + hi,
            px,
            py + hi,
            px,
            py,
            px + wi,
            py,
            px + wi,
            py + hi,
            px + wi,
            py,
            px + wi + off,
            py - off,
        )
    };
    let mut path = BTreeMap::new();
    path.insert("d".to_string(), Attr::str(d));
    path.insert("stroke_width".to_string(), Attr::float(stroke_width));
    if let Some(dash) = dash {
        path.insert("dash".to_string(), Attr::str(dash));
    }
    path.insert("linejoin".to_string(), Attr::str("round"));
    Attr::dict([
        ("x", Attr::float(px as f64)),
        ("y", Attr::float((py - off) as f64)),
        ("width", Attr::float((wi + off) as f64)),
        ("height", Attr::float((hi + off) as f64)),
        ("paths", Attr::Array(vec![Attr::Dict(path)])),
    ])
}

pub(crate) fn d2_emit_3d_rect(
    builder: &mut DrawBuilder,
    id: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
    stroke_extra: &[(&str, &str)],
    mask: &Attr,
) {
    let px = x as i64;
    let py = y as i64;
    let wi = w as i64;
    let hi = h as i64;
    let off = 15i64;
    let darker = d2_darken_color(fill);
    let side_d = format!(
        "M {} {} L {} {} L {} {} L {} {} L {} {} L {} {} Z",
        px,
        py,
        px + off,
        py - off,
        px + wi + off,
        py - off,
        px + wi + off,
        py + hi - off,
        px + wi,
        py + hi,
        px + wi,
        py
    );
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(side_d));
    builder.shape_geometry_styled(format!("{id}-3d-side"), geometry, &darker, "none", 0.0, &[]);
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert("mask".to_string(), mask.clone());
    }
    let mut main_geom = BTreeMap::new();
    main_geom.insert("shape".to_string(), Attr::str("rect"));
    main_geom.insert("x".to_string(), Attr::float(px as f64));
    main_geom.insert("y".to_string(), Attr::float(py as f64));
    main_geom.insert("width".to_string(), Attr::float(wi as f64));
    main_geom.insert("height".to_string(), Attr::float(hi as f64));
    builder.shape_geometry_styled(format!("{id}-3d-main"), main_geom, fill, "none", 0.0, &[]);
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert("mask".to_string(), mask.clone());
    }
    let border_d = format!(
        "M {},{} L {},{} L {},{} L {},{} L {},{} L {},{} L {},{} L {},{} L {},{} M {},{} L {},{}",
        px,
        py,
        px + off,
        py - off,
        px + wi + off,
        py - off,
        px + wi + off,
        py + hi - off,
        px + wi,
        py + hi,
        px,
        py + hi,
        px,
        py,
        px + wi,
        py,
        px + wi,
        py + hi,
        px + wi,
        py,
        px + wi + off,
        py - off,
    );
    let mut border_geom = BTreeMap::new();
    border_geom.insert("shape".to_string(), Attr::str("path"));
    border_geom.insert("d".to_string(), Attr::str(border_d));
    builder.shape_geometry_styled(
        format!("{id}-3d-border"),
        border_geom,
        "none",
        stroke,
        stroke_width,
        stroke_extra,
    );
}

pub(crate) fn d2_emit_3d_hexagon(
    builder: &mut DrawBuilder,
    id: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
    stroke_extra: &[(&str, &str)],
    mask: &Attr,
) {
    let px = x as i32;
    let py = y as i32;
    let wi = w as i32;
    let hi = h as i32;
    let off = 15i32;
    let y_off = off / 2;
    let half_y_factor = 43.6f64 / 87.3f64;
    let sc = |v: i32, f: f64| (v as f64 * f) as i32;
    let darker = d2_darken_color(fill);
    let main_pts = [
        (sc(wi, 0.25), 0),
        (sc(wi, 0.75), 0),
        (wi, sc(hi, half_y_factor)),
        (sc(wi, 0.75), hi),
        (sc(wi, 0.25), hi),
        (0, sc(hi, half_y_factor)),
    ];
    let mut main_d = String::from("M");
    for (i, (mx, my)) in main_pts.iter().enumerate() {
        if i > 0 {
            main_d.push_str(" L");
        }
        main_d.push_str(&format!(" {} {}", mx + px, my + py));
    }
    main_d.push_str(" Z");
    let mut geom = BTreeMap::new();
    geom.insert("shape".to_string(), Attr::str("path"));
    geom.insert("d".to_string(), Attr::str(main_d));
    builder.shape_geometry_styled(format!("{id}-3d-main"), geom, fill, "none", 0.0, &[]);
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert("mask".to_string(), mask.clone());
    }
    let side_pts = [
        (sc(wi, 0.25) + off, -y_off),
        (sc(wi, 0.75) + off, -y_off),
        (wi + off, sc(hi, half_y_factor) - y_off),
        (sc(wi, 0.75) + off, hi - y_off),
        (sc(wi, 0.75), hi),
        (wi, sc(hi, half_y_factor)),
        (sc(wi, 0.75), 0),
        (sc(wi, 0.25), 0),
    ];
    let mut side_d = String::from("M");
    for (i, (mx, my)) in side_pts.iter().enumerate() {
        if i > 0 {
            side_d.push_str(" L");
        }
        side_d.push_str(&format!(" {} {}", mx + px, my + py));
    }
    side_d.push_str(" Z");
    let mut geom = BTreeMap::new();
    geom.insert("shape".to_string(), Attr::str("path"));
    geom.insert("d".to_string(), Attr::str(side_d));
    builder.shape_geometry_styled(format!("{id}-3d-side"), geom, &darker, "none", 0.0, &[]);
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert("mask".to_string(), mask.clone());
    }
    let mut border_segments: Vec<String> = Vec::new();
    let abs = |mx: i32, my: i32| (mx + px, my + py);
    let first = abs(sc(wi, 0.25), 0);
    let border_list = [
        (sc(wi, 0.25) + off, -y_off),
        (sc(wi, 0.75) + off, -y_off),
        (wi + off, sc(hi, half_y_factor) - y_off),
        (sc(wi, 0.75) + off, hi - y_off),
        (sc(wi, 0.75), hi),
        (sc(wi, 0.25), hi),
        (0, sc(hi, half_y_factor)),
        (sc(wi, 0.25), 0),
        (sc(wi, 0.75), 0),
        (wi, sc(hi, half_y_factor)),
        (sc(wi, 0.75), hi),
    ];
    border_segments.push(format!("M {} {}", first.0, first.1));
    for (mx, my) in border_list {
        let (ax, ay) = abs(mx, my);
        border_segments.push(format!("L {} {}", ax, ay));
    }
    for (mx, my) in [
        (sc(wi, 0.75), 0),
        (wi, sc(hi, half_y_factor)),
        (sc(wi, 0.75), hi),
    ] {
        let (ax, ay) = abs(mx, my);
        border_segments.push(format!("M {} {}", ax, ay));
        border_segments.push(format!("L {} {}", ax + off, ay - y_off));
    }
    let mut geom = BTreeMap::new();
    geom.insert("shape".to_string(), Attr::str("path"));
    geom.insert("d".to_string(), Attr::str(border_segments.join(" ")));
    builder.shape_geometry_styled(
        format!("{id}-3d-border"),
        geom,
        "none",
        stroke,
        stroke_width,
        stroke_extra,
    );
}

pub(crate) fn d2_emit_remote_image(
    builder: &mut DrawBuilder,
    id: String,
    source: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) {
    let image = Operation::new("draw.image")
        .with_attr("id", Attr::str(id))
        .with_attr("source", Attr::str(source))
        .with_attr(
            "bbox",
            Attr::dict([
                ("x", Attr::float(x)),
                ("y", Attr::float(y)),
                ("w", Attr::float(w)),
                ("h", Attr::float(h)),
            ]),
        );
    builder.push(image, "draw.image");
}

pub(crate) fn d2_effective_fill_pattern(
    op: Option<&Operation>,
    is_container: bool,
    palette: &D2Palette,
) -> Option<String> {
    let raw = op.and_then(|op| {
        style_str(op, "fill-pattern")
            .or_else(|| d2_node_prop(op, "fill-pattern"))
            .or_else(|| d2_object_prop(op, "fill-pattern"))
    });
    if let Some(raw) = raw {
        let kind = raw.trim().to_ascii_lowercase();
        if kind.is_empty() || kind == "none" {
            return None;
        }
        return Some(kind);
    }
    if palette.container_dots && is_container {
        Some("dots".to_string())
    } else if palette.all_paper {
        Some("paper".to_string())
    } else {
        None
    }
}

pub(crate) fn d2_apply_shape_pattern(
    builder: &mut DrawBuilder,
    start: usize,
    pattern: Option<&str>,
) {
    let Some(kind) = pattern else {
        return;
    };
    for op in &mut builder.children[start..] {
        if op.name != "draw.shape" {
            continue;
        }
        let id = op
            .attrs
            .get("id")
            .and_then(|value| match value {
                Attr::Str(text) => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or("");
        if id.starts_with("node-inner-border:")
            || id.starts_with("node-shape-multiple:")
            || id.ends_with("-3d-side")
            || id.ends_with("-3d-border")
        {
            continue;
        }
        let mut map = BTreeMap::new();
        map.insert("kind".to_string(), Attr::str(kind));
        op.attrs.insert("pattern".to_string(), Attr::Dict(map));
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct D2Box {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct D2Margin {
    pub(crate) top: f64,
    pub(crate) bottom: f64,
    pub(crate) left: f64,
    pub(crate) right: f64,
}

pub(crate) struct D2NodeInfo {
    pub(crate) rect: D2Box,
    pub(crate) shape: String,
    pub(crate) stroke_width: f64,
    pub(crate) label: Option<(f64, f64, &'static str)>,
    pub(crate) margin: D2Margin,
    pub(crate) link_tooltip: bool,
    pub(crate) three_dee: bool,
    pub(crate) multiple: bool,
    pub(crate) shadow: bool,
    pub(crate) icon: Option<(&'static str, String)>,
}

pub(crate) struct D2ClusterInfo {
    pub(crate) shape: String,
    pub(crate) stroke_width: f64,
    pub(crate) label: Option<(f64, f64, &'static str)>,
    pub(crate) margin: D2Margin,
    pub(crate) three_dee: bool,
    pub(crate) multiple: bool,
    pub(crate) icon: Option<(&'static str, String)>,
}

pub(crate) struct D2PlanEdge {
    pub(crate) src: String,
    pub(crate) dst: String,
    pub(crate) route: Vec<Point>,
    pub(crate) label_mid: Option<Point>,
    pub(crate) label_dims: Option<(f64, f64)>,
    pub(crate) stroke_width: f64,
    pub(crate) src_arrow_label: Option<(f64, f64, f64, f64)>,
    pub(crate) dst_arrow_label: Option<(f64, f64, f64, f64)>,
    pub(crate) fit_route: Vec<Point>,
    pub(crate) fit_label_tl: Option<Point>,
}

pub(crate) struct D2Plan {
    pub(crate) clusters: BTreeMap<String, D2Box>,
    pub(crate) ox: f64,
    pub(crate) oy: f64,
    pub(crate) view_x: f64,
    pub(crate) view_y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

pub(crate) fn d2_style_flag(op: Option<&Operation>, key: &str) -> bool {
    op.is_some_and(|op| edge_style_bool(op, key, false))
}

pub(crate) fn d2_icon_position(
    op: Option<&Operation>,
    shape: &str,
    is_container: bool,
) -> Option<&'static str> {
    let op = op?;
    if shape == "image" {
        return None;
    }
    let has_icon = attr_str_opt(op, "icon").is_some() || d2_object_prop(op, "icon").is_some();
    if !has_icon {
        return None;
    }
    if let Some(pos) = d2_object_prop(op, "icon.near").and_then(d2_near_to_position) {
        return Some(pos);
    }
    if is_container || matches!(shape, "class" | "sql_table" | "code" | "text") {
        Some("OUTSIDE_TOP_LEFT")
    } else {
        Some("INSIDE_MIDDLE_CENTER")
    }
}

pub(crate) fn d2_cluster_icon_position(
    op: Option<&Operation>,
    shape: &str,
) -> Option<&'static str> {
    let pos = d2_icon_position(op, shape, true)?;
    let explicit_near = op.is_some_and(|op| {
        d2_object_prop(op, "icon.near").is_some()
    });
    let grid_container = op.is_some_and(|op| {
        d2_object_prop(op, "grid-rows").is_some()
            || d2_object_prop(op, "grid-columns").is_some()
    });
    if !explicit_near && grid_container && pos == "OUTSIDE_TOP_LEFT" {
        Some("INSIDE_TOP_LEFT")
    } else {
        Some(pos)
    }
}

pub(crate) fn d2_icon_size(shape: &str, width: f64, height: f64, pos: &str) -> f64 {
    let (_, _, inner_w, inner_h) = d2_inner_box(shape, 0.0, 0.0, width, height);
    let min_dim = inner_w.min(inner_h) as i32;
    let half_min = (0.5 * min_dim as f64).ceil() as i32;
    let mut size = if pos == "INSIDE_MIDDLE_CENTER" {
        half_min
    } else {
        min_dim.min(32.max(half_min))
    };
    size = size.min(64);
    if !pos.starts_with("OUTSIDE") {
        let cap_w = (inner_w as i32 - 10).max(0);
        let cap_h = (inner_h as i32 - 10).max(0);
        size = size.min(cap_w.min(cap_h));
    }
    size.max(0) as f64
}

pub(crate) fn d2_spacing_for(
    op: Option<&Operation>,
    shape: &str,
    width: f64,
    height: f64,
    theme: &DialectTheme,
    is_container: bool,
    level: u32,
) -> (D2Margin, D2Margin) {
    let mut margin = D2Margin::default();
    let mut padding = D2Margin::default();
    let has_label_shape = !matches!(shape, "text" | "class" | "sql_table" | "code");
    if has_label_shape
        && let Some((lw, lh, pos)) = d2_node_label_info(
            op,
            shape,
            width,
            height,
            theme.font_size,
            theme,
            is_container,
            level,
        )
    {
        let w = lw + 10.0;
        let h = lh + 10.0;
        if pos.starts_with("OUTSIDE_TOP") {
            margin.top = margin.top.max(h);
        } else if pos.starts_with("OUTSIDE_BOTTOM") {
            margin.bottom = margin.bottom.max(h);
        } else if pos.starts_with("OUTSIDE_LEFT") {
            margin.left = margin.left.max(w);
        } else if pos.starts_with("OUTSIDE_RIGHT") {
            margin.right = margin.right.max(w);
        } else if pos.starts_with("INSIDE_TOP") {
            padding.top = padding.top.max(h);
        } else if pos.starts_with("INSIDE_BOTTOM") {
            padding.bottom = padding.bottom.max(h);
        } else if pos == "INSIDE_MIDDLE_LEFT" {
            padding.left = padding.left.max(w);
        } else if pos == "INSIDE_MIDDLE_RIGHT" {
            padding.right = padding.right.max(w);
        }
    }
    if let Some(pos) = d2_icon_position(op, shape, is_container) {
        let side = 74.0;
        if pos.starts_with("OUTSIDE_TOP") {
            margin.top = margin.top.max(side);
        } else if pos.starts_with("OUTSIDE_BOTTOM") {
            margin.bottom = margin.bottom.max(side);
        } else if pos.starts_with("OUTSIDE_LEFT") {
            margin.left = margin.left.max(side);
        } else if pos.starts_with("OUTSIDE_RIGHT") {
            margin.right = margin.right.max(side);
        } else if pos.starts_with("INSIDE_TOP") {
            padding.top = padding.top.max(side);
        } else if pos.starts_with("INSIDE_BOTTOM") {
            padding.bottom = padding.bottom.max(side);
        } else if pos == "INSIDE_MIDDLE_LEFT" {
            padding.left = padding.left.max(side);
        } else if pos == "INSIDE_MIDDLE_RIGHT" {
            padding.right = padding.right.max(side);
        }
    }
    let (dx, dy) = d2_modifier_offset(op);
    margin.right += dx;
    margin.top += dy;
    (margin, padding)
}

pub(crate) struct D2AdjNode {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
    pub(crate) margin: D2Margin,
    pub(crate) padding: D2Margin,
    pub(crate) parent: Option<usize>,
    pub(crate) skip: bool,
}

pub(crate) struct D2AdjEdge {
    pub(crate) src: Option<usize>,
    pub(crate) dst: Option<usize>,
    pub(crate) points: Vec<Point>,
}

fn d2_is_descendant(nodes: &[D2AdjNode], curr: usize, ancestor: usize) -> bool {
    if curr == ancestor {
        return true;
    }
    let mut p = nodes[curr].parent;
    while let Some(pid) = p {
        if pid == ancestor {
            return true;
        }
        p = nodes[pid].parent;
    }
    false
}

fn d2_check_below(
    nodes: &[D2AdjNode],
    q: &mut Vec<usize>,
    seen: &[bool],
    shifted: &[bool],
    curr: usize,
    distance: f64,
    shift_x: bool,
) {
    const THRESHOLD: f64 = 100.0;
    let curr_x = nodes[curr].x;
    let curr_y = nodes[curr].y;
    let curr_w = nodes[curr].w;
    let curr_h = nodes[curr].h;
    if shift_x {
        let mut original_right = curr_x + curr_w;
        if shifted[curr] {
            original_right -= distance;
        }
        for o in 0..nodes.len() {
            if o == curr || d2_is_descendant(nodes, curr, o) || seen[o] {
                continue;
            }
            let on = &nodes[o];
            if original_right < on.x
                && on.x < original_right + distance + THRESHOLD
                && curr_y < on.y + on.h
                && on.y < curr_y + curr_h
            {
                q.push(o);
            }
        }
    } else {
        let mut original_bottom = curr_y + curr_h;
        if shifted[curr] {
            original_bottom -= distance;
        }
        for o in 0..nodes.len() {
            if o == curr || d2_is_descendant(nodes, curr, o) || seen[o] {
                continue;
            }
            let on = &nodes[o];
            if original_bottom < on.y
                && on.y < original_bottom + distance + THRESHOLD
                && curr_x < on.x + on.w
                && on.x < curr_x + curr_w
            {
                q.push(o);
            }
        }
    }
}

pub(crate) fn d2_shift_axis(
    nodes: &mut [D2AdjNode],
    edges: &mut [D2AdjEdge],
    start_idx: usize,
    start: f64,
    distance: f64,
    shift_x: bool,
    is_margin: bool,
) -> Vec<usize> {
    let n = nodes.len();
    let mut needs_move = vec![false; n];
    let mut seen = vec![false; n];
    let mut shifted = vec![false; n];
    let mut grown = vec![false; n];
    let mut shifted_edges = vec![false; edges.len()];
    let mut q = vec![start_idx];
    let mut head = 0usize;

    macro_rules! process_queue {
        () => {
            while head < q.len() {
                let curr = q[head];
                head += 1;
                if seen[curr] {
                    continue;
                }
                if curr != start_idx && !needs_move[curr] {
                    let curr_c = if shift_x { nodes[curr].x } else { nodes[curr].y };
                    if curr_c < start {
                        continue;
                    }
                }
                let curr_c = if shift_x { nodes[curr].x } else { nodes[curr].y };
                let mut shift = needs_move[curr];
                if !shift {
                    shift = if is_margin { start <= curr_c } else { start < curr_c };
                }
                if shift {
                    if shift_x {
                        nodes[curr].x += distance;
                    } else {
                        nodes[curr].y += distance;
                    }
                    shifted[curr] = true;
                }
                seen[curr] = true;
                let curr_x = nodes[curr].x;
                let curr_y = nodes[curr].y;
                if let Some(p) = nodes[curr].parent {
                    if !seen[p] && !d2_is_descendant(nodes, curr, start_idx) {
                        q.push(p);
                    }
                }
                for c in 0..n {
                    if nodes[c].parent == Some(curr) && !seen[c] {
                        q.push(c);
                    }
                }
                for ei in 0..edges.len() {
                    if shifted_edges[ei] {
                        continue;
                    }
                    let src = edges[ei].src;
                    let dst = edges[ei].dst;
                    if src == Some(curr) && dst == Some(curr) {
                        for p in &mut edges[ei].points {
                            if shift_x {
                                p.x += distance;
                            } else {
                                p.y += distance;
                            }
                        }
                        shifted_edges[ei] = true;
                        continue;
                    }
                    if src == Some(curr) {
                        let Some(d) = dst else {
                            continue;
                        };
                        if edges[ei].points.is_empty() {
                            continue;
                        }
                        let last = *edges[ei].points.last().unwrap();
                        let dnode = &nodes[d];
                        let cond = if shift_x {
                            start <= last.x && dnode.x + dnode.w < last.x + distance
                        } else {
                            start <= last.y && dnode.y + dnode.h < last.y + distance
                        };
                        if cond {
                            needs_move[d] = true;
                        }
                        if !seen[d] {
                            q.push(d);
                        }
                        let was_shifted = shifted[curr];
                        let curr_tl_x = curr_x;
                        let curr_tl_y = curr_y;
                        let route = &mut edges[ei].points;
                        let mut begin = 0usize;
                        if shift_x {
                            if was_shifted && route[0].x < curr_tl_x && route[0].x < start {
                                route[0].x += distance;
                                begin = 1;
                            }
                            for p in route.iter_mut().skip(begin) {
                                if start <= p.x {
                                    p.x += distance;
                                }
                            }
                        } else {
                            if was_shifted && route[0].y < curr_tl_y && route[0].y < start {
                                route[0].y += distance;
                                begin = 1;
                            }
                            for p in route.iter_mut().skip(begin) {
                                if start <= p.y {
                                    p.y += distance;
                                }
                            }
                        }
                        shifted_edges[ei] = true;
                        continue;
                    }
                    if dst == Some(curr) {
                        let Some(s) = src else {
                            continue;
                        };
                        if edges[ei].points.is_empty() {
                            continue;
                        }
                        let first = edges[ei].points[0];
                        let snode = &nodes[s];
                        let cond = if shift_x {
                            start <= first.x && snode.x + snode.w < first.x + distance
                        } else {
                            start <= first.y && snode.y + snode.h < first.y + distance
                        };
                        if cond {
                            needs_move[s] = true;
                        }
                        if !seen[s] {
                            q.push(s);
                        }
                        let was_shifted = shifted[curr];
                        let curr_tl_x = curr_x;
                        let curr_tl_y = curr_y;
                        let route = &mut edges[ei].points;
                        let route_len = route.len();
                        let mut end = route_len;
                        if shift_x {
                            if was_shifted
                                && route[route_len - 1].x < curr_tl_x
                                && route[route_len - 1].x < start
                            {
                                route[route_len - 1].x += distance;
                                end = route_len - 1;
                            }
                            for p in route.iter_mut().take(end) {
                                if start <= p.x {
                                    p.x += distance;
                                }
                            }
                        } else {
                            if was_shifted
                                && route[route_len - 1].y < curr_tl_y
                                && route[route_len - 1].y < start
                            {
                                route[route_len - 1].y += distance;
                                end = route_len - 1;
                            }
                            for p in route.iter_mut().take(end) {
                                if start <= p.y {
                                    p.y += distance;
                                }
                            }
                        }
                        shifted_edges[ei] = true;
                    }
                }
                d2_check_below(nodes, &mut q, &seen, &shifted, curr, distance, shift_x);
            }
        };
    }
    process_queue!();

    let seen_snapshot: Vec<usize> = (0..n).filter(|&i| seen[i]).collect();
    for o in seen_snapshot {
        let mut p = nodes[o].parent;
        while let Some(pid) = p {
            if shifted[pid] || grown[pid] {
                break;
            }
            let tl = if shift_x { nodes[pid].x } else { nodes[pid].y };
            if tl < start {
                if shift_x {
                    nodes[pid].w += distance;
                } else {
                    nodes[pid].h += distance;
                }
                grown[pid] = true;
                d2_check_below(nodes, &mut q, &seen, &shifted, pid, distance, shift_x);
                process_queue!();
            }
            p = nodes[pid].parent;
        }
    }

    const THRESHOLD: f64 = 100.0;
    let moved: Vec<usize> = (0..n).filter(|&i| shifted[i] || grown[i]).collect();
    let mut out = Vec::new();
    for &m in &moved {
        let mut counts = true;
        for &o in &moved {
            if o == m {
                continue;
            }
            if shift_x {
                if nodes[o].y + nodes[o].h < nodes[m].y || nodes[m].y + nodes[m].h < nodes[o].y {
                    continue;
                }
                if nodes[o].x < nodes[m].x && nodes[m].x < nodes[o].x + nodes[o].w + THRESHOLD {
                    counts = false;
                    break;
                }
            } else {
                if nodes[o].x + nodes[o].w < nodes[m].x || nodes[m].x + nodes[m].w < nodes[o].x {
                    continue;
                }
                if nodes[o].y < nodes[m].y && nodes[m].y < nodes[o].y + nodes[o].h + THRESHOLD {
                    counts = false;
                    break;
                }
            }
        }
        if counts {
            out.push(m);
        }
    }
    out
}

pub(crate) fn d2_adjust_cross_rank_spacing(
    nodes: &mut [D2AdjNode],
    edges: &mut [D2AdjEdge],
    shift_x: bool,
) {
    let n = nodes.len();
    let mut prev_lower = vec![0.0f64; n];
    let mut has_lower = vec![false; n];
    let mut prev_upper = vec![0.0f64; n];
    let mut has_upper = vec![false; n];
    for i in 0..n {
        if nodes[i].skip {
            continue;
        }
        let margin = nodes[i].margin;
        let padding = nodes[i].padding;
        if !shift_x {
            let mut mb = margin.bottom;
            if has_lower[i] {
                mb -= prev_lower[i];
            }
            if mb > 0.0 {
                let start = nodes[i].y + nodes[i].h;
                let inc = d2_shift_axis(nodes, edges, i, start, mb, false, true);
                for o in inc {
                    if !has_lower[o] || prev_lower[o] < mb {
                        prev_lower[o] = mb;
                        has_lower[o] = true;
                    }
                }
            }
            if padding.bottom > 0.0 {
                let start = nodes[i].y + nodes[i].h;
                d2_shift_axis(nodes, edges, i, start, padding.bottom, false, false);
                nodes[i].h += padding.bottom;
            }
            let mut mt = margin.top;
            if has_upper[i] {
                mt -= prev_upper[i];
            }
            if mt > 0.0 {
                let start = nodes[i].y;
                let inc = d2_shift_axis(nodes, edges, i, start, mt, false, true);
                for o in inc {
                    if !has_upper[o] || prev_upper[o] < mt {
                        prev_upper[o] = mt;
                        has_upper[o] = true;
                    }
                }
            }
            if padding.top > 0.0 {
                let start = nodes[i].y;
                d2_shift_axis(nodes, edges, i, start, padding.top, false, false);
                nodes[i].h += padding.top;
            }
        } else {
            let mut mr = margin.right;
            if has_lower[i] {
                mr -= prev_lower[i];
            }
            if mr > 0.0 {
                let start = nodes[i].x + nodes[i].w;
                let inc = d2_shift_axis(nodes, edges, i, start, mr, true, true);
                for o in inc {
                    if !has_lower[o] || prev_lower[o] < mr {
                        prev_lower[o] = mr;
                        has_lower[o] = true;
                    }
                }
            }
            if padding.right > 0.0 {
                let start = nodes[i].x + nodes[i].w;
                d2_shift_axis(nodes, edges, i, start, padding.right, true, false);
                nodes[i].w += padding.right;
            }
            let mut ml = margin.left;
            if has_upper[i] {
                ml -= prev_upper[i];
            }
            if ml > 0.0 {
                let start = nodes[i].x;
                let inc = d2_shift_axis(nodes, edges, i, start, ml, true, true);
                for o in inc {
                    if !has_upper[o] || prev_upper[o] < ml {
                        prev_upper[o] = ml;
                        has_upper[o] = true;
                    }
                }
            }
            if padding.left > 0.0 {
                let start = nodes[i].x;
                d2_shift_axis(nodes, edges, i, start, padding.left, true, false);
                nodes[i].w += padding.left;
            }
        }
    }
}

pub(crate) fn d2_flip_height(layout: &LayoutResult) -> f64 {
    if layout.graph_size.y.is_finite() && layout.graph_size.y > 0.0 {
        return layout.graph_size.y;
    }
    let mut min_top = f64::INFINITY;
    let mut max_bottom = f64::NEG_INFINITY;
    for node in &layout.nodes {
        let half = node.height / 2.0;
        min_top = min_top.min(node.y - half);
        max_bottom = max_bottom.max(node.y + half);
    }
    if !min_top.is_finite() || !max_bottom.is_finite() {
        return 0.0;
    }
    (min_top + max_bottom).round()
}

pub(crate) fn d2_adjust_layout_result(
    module: &Module,
    profile: DialectProfile,
    layout: &mut LayoutResult,
    flip_height: f64,
) {
    if profile != DialectProfile::D2 || layout.nodes.is_empty() {
        return;
    }
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let mut node_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    let mut cluster_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    let mut edge_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    for op in &ops {
        let Some(id) = attr_str_opt(op, "id") else {
            continue;
        };
        match op.name.as_str() {
            "diagram.node" => {
                node_ops.insert(id.to_string(), op);
            }
            "diagram.cluster" => {
                cluster_ops.insert(id.to_string(), op);
            }
            "diagram.edge" => {
                edge_ops.insert(id.to_string(), op);
            }
            _ => {}
        }
    }
    let cluster_parents = d2_cluster_parents(&cluster_ops);
    let d2_doc = d2_doc_theme(module);
    let mut theme = profile.theme();
    d2_doc.apply_to_theme(&mut theme);
    let flip = flip_height > 0.0;
    let map_y = |y: f64| if flip { flip_height - y } else { y };
    let op_order = |op: Option<&Operation>, fallback: usize| -> (u32, u32, usize) {
        let (line, col) = op
            .and_then(|op| op.span.as_ref())
            .map(|span| (span.line, span.column))
            .unwrap_or((u32::MAX, u32::MAX));
        (line, col, fallback)
    };
    let mut entries: Vec<(u32, u32, usize, bool, usize)> = Vec::new();
    for (idx, node) in layout.nodes.iter().enumerate() {
        let (line, col, fb) = op_order(node_ops.get(&node.id).copied(), idx);
        entries.push((line, col, fb, false, idx));
    }
    for (idx, cluster) in layout.clusters.iter().enumerate() {
        let (line, col, fb) = op_order(cluster_ops.get(&cluster.id).copied(), idx);
        entries.push((line, col, fb, true, idx));
    }
    entries.sort();
    let total = entries.len();
    let mut adj_nodes: Vec<D2AdjNode> = Vec::with_capacity(total);
    let mut node_adj_idx: Vec<usize> = vec![0; layout.nodes.len()];
    let mut cluster_adj_idx: Vec<usize> = vec![0; layout.clusters.len()];
    let mut id_to_adj: BTreeMap<String, usize> = BTreeMap::new();
    for (_, _, _, is_cluster, idx) in entries {
        let adj_idx = adj_nodes.len();
        if is_cluster {
            let cluster = &layout.clusters[idx];
            let op = cluster_ops.get(&cluster.id).copied();
            let shape = d2_cluster_shape(op);
            let level = d2_cluster_level(&cluster.id, &cluster_parents);
            let (margin, padding) = d2_spacing_for(
                op,
                &shape,
                cluster.width,
                cluster.height,
                &theme,
                true,
                level,
            );
            let top_svg = map_y(cluster.y + cluster.height);
            adj_nodes.push(D2AdjNode {
                x: cluster.x,
                y: top_svg,
                w: cluster.width,
                h: cluster.height,
                margin,
                padding,
                parent: None,
                skip: op.is_some_and(d2_cluster_is_grid),
            });
            id_to_adj.insert(cluster.id.clone(), adj_idx);
            cluster_adj_idx[idx] = adj_idx;
        } else {
            let node = &layout.nodes[idx];
            let op = node_ops.get(&node.id).copied();
            let shape_key = op
                .map(d2_effective_node_shape)
                .map(|shape| match shape.as_str() {
                    "" => "rect".to_string(),
                    "sql-table" => "sql_table".to_string(),
                    other => other.to_string(),
                })
                .unwrap_or_else(|| "rect".to_string());
            let level = d2_node_level(op, &cluster_parents);
            let (margin, padding) = d2_spacing_for(
                op,
                &shape_key,
                node.width,
                node.height,
                &theme,
                false,
                level,
            );
            let raw_x = node.x - node.width / 2.0;
            let raw_y = map_y(node.y) - node.height / 2.0;
            let snap_round = |v: f64| (v + 1e-9 * v.signum()).round();
            adj_nodes.push(D2AdjNode {
                x: snap_round(raw_x),
                y: snap_round(raw_y),
                w: node.width,
                h: node.height,
                margin,
                padding,
                parent: None,
                skip: false,
            });
            id_to_adj.insert(node.id.clone(), adj_idx);
            node_adj_idx[idx] = adj_idx;
        }
    }
    for (idx, node) in layout.nodes.iter().enumerate() {
        let adj_idx = node_adj_idx[idx];
        let op = node_ops.get(&node.id).copied();
        let parent = op
            .and_then(|op| attr_str_opt(op, "parent_id"))
            .and_then(|pid| id_to_adj.get(pid).copied());
        adj_nodes[adj_idx].parent = parent;
    }
    for (idx, cluster) in layout.clusters.iter().enumerate() {
        let adj_idx = cluster_adj_idx[idx];
        let op = cluster_ops.get(&cluster.id).copied();
        let parent = op
            .and_then(|op| attr_str_opt(op, "parent_id"))
            .and_then(|pid| id_to_adj.get(pid).copied());
        adj_nodes[adj_idx].parent = parent;
    }
    let value_ids = drawing_ir::semantics::value_id_map(module);
    let mut adj_edges = Vec::with_capacity(layout.edges.len());
    for edge in &layout.edges {
        let op = edge_ops.get(&edge.id).copied();
        let mut src = None;
        let mut dst = None;
        if let Some(op) = op {
            if let (Some(s), Some(d)) = (
                drawing_ir::semantics::edge_endpoint_id(op, 0, &value_ids),
                drawing_ir::semantics::edge_endpoint_id(op, 1, &value_ids),
            ) {
                src = id_to_adj.get(s).copied();
                dst = id_to_adj.get(d).copied();
            }
        }
        let mut points: Vec<Point> = edge
            .points
            .iter()
            .map(|p| Point::new(p.x, map_y(p.y)))
            .collect();
        if op.is_some_and(d2_edge_is_reverse_arrow) {
            points.reverse();
        }
        adj_edges.push(D2AdjEdge {
            src,
            dst,
            points,
        });
    }
    let dir = d2_root_rankdir(module).unwrap_or(RankDir::Tb);
    let shift_x = !matches!(dir, RankDir::Lr | RankDir::Rl);
    d2_adjust_cross_rank_spacing(&mut adj_nodes, &mut adj_edges, shift_x);
    for (idx, node) in layout.nodes.iter_mut().enumerate() {
        let adj = &adj_nodes[node_adj_idx[idx]];
        node.width = adj.w;
        node.height = adj.h;
        node.x = adj.x + adj.w / 2.0;
        node.y = map_y(adj.y + adj.h / 2.0);
    }
    for (idx, cluster) in layout.clusters.iter_mut().enumerate() {
        let adj = &adj_nodes[cluster_adj_idx[idx]];
        cluster.x = adj.x;
        cluster.width = adj.w;
        cluster.height = adj.h;
        cluster.y = map_y(adj.y + adj.h);
    }
    for (edge, adj) in layout.edges.iter_mut().zip(adj_edges.iter()) {
        edge.points = adj
            .points
            .iter()
            .map(|p| Point::new(p.x, map_y(p.y)))
            .collect();
    }
}

pub(crate) fn d2_apply_icon_margin(margin: &mut D2Margin, pos: &str) {
    let side = 74.0;
    if pos.starts_with("OUTSIDE_TOP") {
        margin.top = margin.top.max(side);
    } else if pos.starts_with("OUTSIDE_BOTTOM") {
        margin.bottom = margin.bottom.max(side);
    } else if pos.starts_with("OUTSIDE_LEFT") {
        margin.left = margin.left.max(side);
    } else if pos.starts_with("OUTSIDE_RIGHT") {
        margin.right = margin.right.max(side);
    }
}

pub(crate) fn d2_label_margin(
    label: Option<(f64, f64, &'static str)>,
    link_tooltip: bool,
) -> D2Margin {
    let mut margin = D2Margin::default();
    if let Some((lw, lh, pos)) = label {
        match pos {
            "OUTSIDE_TOP_LEFT" | "OUTSIDE_TOP_CENTER" | "OUTSIDE_TOP_RIGHT" => {
                margin.top = lh + 10.0
            }
            "OUTSIDE_BOTTOM_LEFT" | "OUTSIDE_BOTTOM_CENTER" | "OUTSIDE_BOTTOM_RIGHT" => {
                margin.bottom = lh + 10.0
            }
            "OUTSIDE_LEFT_TOP" | "OUTSIDE_LEFT_MIDDLE" | "OUTSIDE_LEFT_BOTTOM" => {
                margin.left = lw + 10.0
            }
            "OUTSIDE_RIGHT_TOP" | "OUTSIDE_RIGHT_MIDDLE" | "OUTSIDE_RIGHT_BOTTOM" => {
                margin.right = lw + 10.0
            }
            _ => {}
        }
    }
    if link_tooltip {
        margin.top = margin.top.max(0.0);
    }
    margin
}

pub(crate) fn d2_near_to_position(value: &str) -> Option<&'static str> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "top-left" => "INSIDE_TOP_LEFT",
        "top-center" => "INSIDE_TOP_CENTER",
        "top-right" => "INSIDE_TOP_RIGHT",
        "center-left" => "INSIDE_MIDDLE_LEFT",
        "center-center" => "INSIDE_MIDDLE_CENTER",
        "center-right" => "INSIDE_MIDDLE_RIGHT",
        "bottom-left" => "INSIDE_BOTTOM_LEFT",
        "bottom-center" => "INSIDE_BOTTOM_CENTER",
        "bottom-right" => "INSIDE_BOTTOM_RIGHT",
        "outside-top-left" => "OUTSIDE_TOP_LEFT",
        "outside-top-center" => "OUTSIDE_TOP_CENTER",
        "outside-top-right" => "OUTSIDE_TOP_RIGHT",
        "outside-left-top" => "OUTSIDE_LEFT_TOP",
        "outside-left-center" => "OUTSIDE_LEFT_MIDDLE",
        "outside-left-bottom" => "OUTSIDE_LEFT_BOTTOM",
        "outside-right-top" => "OUTSIDE_RIGHT_TOP",
        "outside-right-center" => "OUTSIDE_RIGHT_MIDDLE",
        "outside-right-bottom" => "OUTSIDE_RIGHT_BOTTOM",
        "outside-bottom-left" => "OUTSIDE_BOTTOM_LEFT",
        "outside-bottom-center" => "OUTSIDE_BOTTOM_CENTER",
        "outside-bottom-right" => "OUTSIDE_BOTTOM_RIGHT",
        "border-top-left" => "BORDER_TOP_LEFT",
        "border-top-center" => "BORDER_TOP_CENTER",
        "border-top-right" => "BORDER_TOP_RIGHT",
        "border-left-top" => "BORDER_LEFT_TOP",
        "border-left-center" => "BORDER_LEFT_MIDDLE",
        "border-left-bottom" => "BORDER_LEFT_BOTTOM",
        "border-right-top" => "BORDER_RIGHT_TOP",
        "border-right-center" => "BORDER_RIGHT_MIDDLE",
        "border-right-bottom" => "BORDER_RIGHT_BOTTOM",
        "border-bottom-left" => "BORDER_BOTTOM_LEFT",
        "border-bottom-center" => "BORDER_BOTTOM_CENTER",
        "border-bottom-right" => "BORDER_BOTTOM_RIGHT",
        _ => return None,
    })
}

pub(crate) fn d2_node_label_info(
    op: Option<&Operation>,
    shape: &str,
    width: f64,
    height: f64,
    fallback_size: f64,
    theme: &DialectTheme,
    is_container: bool,
    level: u32,
) -> Option<(f64, f64, &'static str)> {
    let op = op?;
    let label = attr_str_opt(op, "label").unwrap_or("");
    if label.is_empty() {
        return None;
    }
    let family = d2_font_family_for(Some(op), theme.font_family);
    let size = d2_font_size_for(Some(op), shape, is_container, level, fallback_size);
    let bold = d2_text_bold(Some(op), shape, is_container);
    let italic = d2_text_italic(Some(op));
    let (lw, lh) = d2_node_label_size(Some(op), label, family, size, bold, italic);
    let has_icon = attr_str_opt(op, "icon").is_some() || d2_object_prop(op, "icon").is_some();
    let near = d2_object_prop(op, "label.near").and_then(d2_near_to_position);
    let pos = if let Some(pos) = near {
        pos
    } else if is_container {
        let grid_container = d2_object_prop(op, "grid-rows").is_some()
            || d2_object_prop(op, "grid-columns").is_some();
        if grid_container {
            "INSIDE_TOP_CENTER"
        } else if has_icon {
            "OUTSIDE_TOP_RIGHT"
        } else {
            "OUTSIDE_TOP_CENTER"
        }
    } else {
        d2_node_label_position(shape, has_icon, lw, lh, width, height)
    };
    Some((lw, lh, pos))
}

pub(crate) fn d2_descends_from(
    id: &str,
    cluster_id: &str,
    node_parents: &BTreeMap<String, String>,
    cluster_parents: &BTreeMap<String, String>,
) -> bool {
    if id == cluster_id {
        return true;
    }
    let mut current = node_parents
        .get(id)
        .or_else(|| cluster_parents.get(id))
        .cloned();
    let mut guard = 0usize;
    while let Some(parent) = current {
        if parent == cluster_id {
            return true;
        }
        current = cluster_parents.get(&parent).cloned();
        guard += 1;
        if guard > 64 {
            break;
        }
    }
    false
}

pub(crate) fn d2_extend_shape_bbox(
    bounds: &mut (f64, f64, f64, f64),
    rect: D2Box,
    shape: &str,
    stroke_width: f64,
    label: Option<(f64, f64, &'static str)>,
    three_dee: bool,
    multiple: bool,
    shadow: bool,
    link_tooltip: bool,
    icon_pos: Option<&str>,
) {
    let (x1, y1, x2, y2) = bounds;
    let pos_x = rect.x as i64;
    let pos_y = rect.y as i64;
    let width = rect.w as i64;
    let height = rect.h as i64;
    let half_stroke = (stroke_width / 2.0).ceil() as i64;
    *x1 = (*x1).min((pos_x - half_stroke) as f64);
    *y1 = (*y1).min((pos_y - half_stroke) as f64);
    *x2 = (*x2).max((pos_x + width + half_stroke) as f64);
    *y2 = (*y2).max((pos_y + height + half_stroke) as f64);
    if shape == "c4_person" || shape == "c4-person" {
        let head_radius = (rect.w * 0.22) as i64;
        let head_center_y = (rect.h * 0.18) as i64;
        let head_top = pos_y + head_center_y - head_radius;
        *y1 = (*y1).min((head_top - stroke_width as i64) as f64);
    }
    if let Some(pos) = icon_pos.filter(|pos| pos.starts_with("OUTSIDE")) {
        let side = d2_icon_size(shape, rect.w, rect.h, pos) as i64;
        if pos.starts_with("OUTSIDE_TOP") {
            *y1 = (*y1).min((pos_y - 5 - side) as f64);
        } else if pos.starts_with("OUTSIDE_BOTTOM") {
            *y2 = (*y2).max((pos_y + height + 5 + side) as f64);
        } else if pos.starts_with("OUTSIDE_LEFT") {
            *x1 = (*x1).min((pos_x - 5 - side) as f64);
        } else if pos.starts_with("OUTSIDE_RIGHT") {
            *x2 = (*x2).max((pos_x + width + 5 + side) as f64);
        }
    }
    let stroke_i = stroke_width as i64;
    if link_tooltip {
        *y1 = (*y1).min((pos_y - stroke_i - 16) as f64);
        *x2 = (*x2).max((pos_x + stroke_i + width + 16) as f64);
    }
    if shadow {
        *y2 = (*y2).max((pos_y + height + half_stroke + 5) as f64);
        *x2 = (*x2).max((pos_x + width + half_stroke + 3) as f64);
    }
    if three_dee {
        let offset_y = if shape == "hexagon" { 7 } else { 15 };
        *y1 = (*y1).min((pos_y - offset_y - stroke_i) as f64);
        *x2 = (*x2).max((pos_x + 15 + width + stroke_i) as f64);
    }
    if multiple {
        *y1 = (*y1).min((pos_y - 10 - stroke_i) as f64);
        *x2 = (*x2).max((pos_x + 10 + width + stroke_i) as f64);
    }
    if let Some((lw, lh, pos)) = label {
        let (mut lx, mut ly) = d2_label_top_left(pos, rect.x, rect.y, rect.w, rect.h, lw, lh);
        if three_dee {
            let offset = if shape == "hexagon" { 7.5 } else { 15.0 };
            if pos.starts_with("OUTSIDE_RIGHT") {
                lx += offset;
            }
            if pos.starts_with("OUTSIDE_TOP") {
                ly -= offset;
            }
        }
        if multiple {
            if pos.starts_with("OUTSIDE_RIGHT") {
                lx += 10.0;
            }
            if pos.starts_with("OUTSIDE_TOP") {
                ly -= 10.0;
            }
        }
        let lx_i = lx as i64;
        let ly_i = ly as i64;
        *x1 = (*x1).min(lx_i as f64);
        *y1 = (*y1).min(ly_i as f64);
        *x2 = (*x2).max((lx_i + lw as i64) as f64);
        *y2 = (*y2).max((ly_i + lh as i64) as f64);
    }
    let _ = (x1, y1, x2, y2);
}

pub(crate) struct D2EmitContext {
    pub cluster_parent_map: BTreeMap<String, String>,
    pub plan: Option<D2Plan>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn d2_emit_context(
    profile: DialectProfile,
    module: &Module,
    layout: &LayoutResult,
    node_ops: &BTreeMap<String, &Operation>,
    cluster_ops: &BTreeMap<String, &Operation>,
    edge_ops: &BTreeMap<String, &Operation>,
    theme: &DialectTheme,
    root_shift: f64,
    has_graph: bool,
    has_non_graph: bool,
    d2_flip: Option<f64>,
) -> D2EmitContext {
    if profile != DialectProfile::D2 {
        return D2EmitContext {
            cluster_parent_map: BTreeMap::new(),
            plan: None,
        };
    }
    let cluster_parent_map = d2_cluster_parents(cluster_ops);
    let plan = if has_graph && !has_non_graph {
        d2_build_plan(
            module,
            layout,
            node_ops,
            cluster_ops,
            edge_ops,
            &cluster_parent_map,
            theme,
            root_shift,
            d2_flip,
        )
    } else {
        None
    };
    D2EmitContext {
        cluster_parent_map,
        plan,
    }
}

#[allow(clippy::too_many_arguments)]
fn d2_fit_precision_eq(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1.0
}

fn d2_fit_adjust_one_point(
    p: &mut Point,
    obj_position: f64,
    delta: f64,
    is_horizontal: bool,
    shape_box: (f64, f64, f64, f64),
) {
    let position = if is_horizontal { p.x } else { p.y };
    if d2_fit_precision_eq(position, obj_position) {
        if is_horizontal {
            p.x += delta;
        } else {
            p.y += delta;
        }
        return;
    }
    let (tl_x, tl_y, w, h) = shape_box;
    let is_on_side = if is_horizontal {
        d2_fit_precision_eq(p.y, tl_y) || d2_fit_precision_eq(p.y, tl_y + h)
    } else {
        d2_fit_precision_eq(p.x, tl_x) || d2_fit_precision_eq(p.x, tl_x + w)
    };
    if !is_on_side {
        return;
    }
    let in_range = if delta > 0.0 {
        obj_position < position && position < obj_position + delta
    } else {
        obj_position + delta < position && position < obj_position
    };
    if in_range {
        if is_horizontal {
            p.x = obj_position + delta;
        } else {
            p.y = obj_position + delta;
        }
    }
}

fn d2_fit_adjust_edges(
    plan_edges: &mut [D2PlanEdge],
    cluster_id: &str,
    obj_position: f64,
    delta: f64,
    is_horizontal: bool,
    shape_box: (f64, f64, f64, f64),
) {
    for edge in plan_edges {
        if edge.src == cluster_id {
            if let Some(p) = edge.fit_route.first_mut() {
                d2_fit_adjust_one_point(p, obj_position, delta, is_horizontal, shape_box);
            }
        }
        if edge.dst == cluster_id {
            if let Some(p) = edge.fit_route.last_mut() {
                d2_fit_adjust_one_point(p, obj_position, delta, is_horizontal, shape_box);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn d2_fit_adjust_delta_for_edges(
    plan_edges: &[D2PlanEdge],
    cluster_id: &str,
    obj_position: f64,
    delta: f64,
    is_horizontal: bool,
    shape_box: (f64, f64, f64, f64),
) -> f64 {
    let (tl_x, tl_y, w, h) = shape_box;
    let is_on_collapsing_side = |p: &Point| -> bool {
        let position = if is_horizontal { p.x } else { p.y };
        if d2_fit_precision_eq(position, obj_position) {
            return false;
        }
        let is_on_side = if is_horizontal {
            d2_fit_precision_eq(p.y, tl_y) || d2_fit_precision_eq(p.y, tl_y + h)
        } else {
            d2_fit_precision_eq(p.x, tl_x) || d2_fit_precision_eq(p.x, tl_x + w)
        };
        if !is_on_side {
            return false;
        }
        const BUFFER: f64 = 10.0;
        if delta > 0.0 {
            obj_position <= position && position <= obj_position + delta + BUFFER
        } else {
            obj_position + delta - BUFFER <= position && position <= obj_position
        }
    };
    let mut has_edge_on_collapsing_side = false;
    let mut outermost = obj_position + delta;
    for edge in plan_edges {
        if edge.src == cluster_id {
            if let Some(p) = edge.fit_route.first() {
                if is_on_collapsing_side(p) {
                    has_edge_on_collapsing_side = true;
                    let position = if is_horizontal { p.x } else { p.y };
                    if delta < 0.0 {
                        outermost = outermost.max(position);
                    } else {
                        outermost = outermost.min(position);
                    }
                }
            }
        }
        if edge.dst == cluster_id {
            if let Some(p) = edge.fit_route.last() {
                if is_on_collapsing_side(p) {
                    has_edge_on_collapsing_side = true;
                    let position = if is_horizontal { p.x } else { p.y };
                    if delta < 0.0 {
                        outermost = outermost.max(position);
                    } else {
                        outermost = outermost.min(position);
                    }
                }
            }
        }
    }
    if !has_edge_on_collapsing_side {
        return delta.abs();
    }
    const PADDING: f64 = 30.0;
    if delta < 0.0 {
        (obj_position - (outermost + PADDING)).max(0.0)
    } else {
        ((outermost - PADDING) - obj_position).max(0.0)
    }
}

pub(crate) fn d2_build_plan(
    module: &Module,
    layout: &LayoutResult,
    node_ops: &BTreeMap<String, &Operation>,
    cluster_ops: &BTreeMap<String, &Operation>,
    edge_ops: &BTreeMap<String, &Operation>,
    cluster_parents: &BTreeMap<String, String>,
    theme: &DialectTheme,
    root_shift: f64,
    d2_flip: Option<f64>,
) -> Option<D2Plan> {
    let flip_height = d2_flip.unwrap_or_else(|| d2_flip_height(layout));
    let flip_y = |y: f64| {
        if flip_height > 0.0 {
            flip_height - y
        } else {
            y
        }
    };
    let mut node_parents: BTreeMap<String, String> = BTreeMap::new();
    for (id, op) in node_ops {
        if let Some(parent) = attr_str_opt(op, "parent_id") {
            node_parents.insert((*id).clone(), parent.to_string());
        }
    }
    let mut node_infos: BTreeMap<String, D2NodeInfo> = BTreeMap::new();
    for node in &layout.nodes {
        let op = node_ops.get(&node.id).copied();
        let shape_key = op
            .map(d2_effective_node_shape)
            .map(|shape| match shape.as_str() {
                "" => "rect".to_string(),
                "sql-table" => "sql_table".to_string(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "rect".to_string());
        let width = if node.width > 0.0 { node.width } else { 1.0 };
        let height = if node.height > 0.0 { node.height } else { 1.0 };
        let box_ = D2Box {
            x: (node.x - width / 2.0).round(),
            y: (flip_y(node.y) - height / 2.0).round(),
            w: width,
            h: height,
        };
        let level = d2_node_level(op, cluster_parents);
        let label = d2_node_label_info(
            op,
            &shape_key,
            width,
            height,
            theme.font_size,
            theme,
            false,
            level,
        );
        let stroke_width = if shape_key.contains("sequence") {
            0.0
        } else {
            op.and_then(|op| style_f64(op, "stroke-width"))
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(theme.stroke_width)
        };
        let three_dee = d2_style_flag(op, "3d");
        let multiple = d2_style_flag(op, "multiple");
        let shadow = d2_style_flag(op, "shadow");
        let link_tooltip = op.is_some_and(|op| {
            let tooltip = attr_str_opt_from_opt_metadata(op, "tooltip")
                .or_else(|| d2_node_prop(op, "tooltip"))
                .is_some_and(|value| !value.is_empty());
            let link = attr_str_opt_from_opt_metadata(op, "URL")
                .or_else(|| d2_node_prop(op, "link"))
                .filter(|value| !value.is_empty())
                .and_then(d2_clean_link)
                .is_some();
            tooltip || link
        });
        let icon = if shape_key == "image" {
            None
        } else {
            op.and_then(|op| attr_str_opt(op, "icon"))
                .filter(|icon| !icon.is_empty())
                .map(|url| {
                    let pos =
                        d2_icon_position(op, &shape_key, false).unwrap_or("INSIDE_MIDDLE_CENTER");
                    (pos, url.to_string())
                })
        };
        let mut margin = d2_label_margin(label, link_tooltip);
        if let Some((pos, _)) = &icon {
            d2_apply_icon_margin(&mut margin, pos);
        }
        let dx = (if three_dee { 15.0 } else { 0.0 }) + (if multiple { 10.0 } else { 0.0 });
        let dy = dx;
        margin.right += dx;
        margin.top += dy;
        node_infos.insert(
            node.id.clone(),
            D2NodeInfo {
                rect: box_,
                shape: shape_key,
                stroke_width,
                label,
                margin,
                link_tooltip,
                three_dee,
                multiple,
                shadow,
                icon,
            },
        );
    }
    let mut cluster_infos: BTreeMap<String, D2ClusterInfo> = BTreeMap::new();
    for (id, op) in cluster_ops {
        let op = *op;
        let shape = d2_cluster_shape(Some(op));
        let level = d2_cluster_level(id, cluster_parents);
        let label = d2_node_label_info(
            Some(op),
            &shape,
            0.0,
            0.0,
            theme.font_size,
            theme,
            true,
            level,
        );
        let stroke_width = style_f64(op, "stroke-width")
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(theme.stroke_width);
        let three_dee = d2_style_flag(Some(op), "3d");
        let multiple = d2_style_flag(Some(op), "multiple");
        let icon = d2_object_prop(op, "icon")
            .filter(|icon| !icon.is_empty())
            .map(|url| {
                let pos =
                    d2_cluster_icon_position(Some(op), &shape).unwrap_or("OUTSIDE_TOP_LEFT");
                (pos, url.to_string())
            });
        let mut margin = d2_label_margin(label, false);
        if let Some((pos, _)) = &icon {
            d2_apply_icon_margin(&mut margin, pos);
        }
        let dx = (if three_dee { 15.0 } else { 0.0 }) + (if multiple { 10.0 } else { 0.0 });
        margin.right += dx;
        margin.top += dx;
        cluster_infos.insert(
            id.clone(),
            D2ClusterInfo {
                shape,
                stroke_width,
                label,
                margin,
                three_dee,
                multiple,
                icon,
            },
        );
    }
    let mut raw_cluster_boxes: BTreeMap<String, D2Box> = BTreeMap::new();
    for cluster in &layout.clusters {
        raw_cluster_boxes.insert(
            cluster.id.clone(),
            D2Box {
                x: cluster.x,
                y: flip_y(cluster.y + cluster.height),
                w: cluster.width,
                h: cluster.height,
            },
        );
    }
    let mut endpoint_boxes: BTreeMap<String, (f64, f64, f64, f64)> = node_infos
        .iter()
        .map(|(id, info)| {
            (
                id.clone(),
                (info.rect.x, info.rect.y, info.rect.w, info.rect.h),
            )
        })
        .collect();
    for (id, box_) in &raw_cluster_boxes {
        endpoint_boxes.insert(id.clone(), (box_.x, box_.y, box_.w, box_.h));
    }
    let mut endpoint_shapes: BTreeMap<String, String> = node_infos
        .iter()
        .map(|(id, info)| (id.clone(), info.shape.clone()))
        .collect();
    for (id, info) in &cluster_infos {
        endpoint_shapes.insert(id.clone(), info.shape.clone());
    }
    let value_ids = drawing_ir::semantics::value_id_map(module);
    let mut plan_edges: Vec<D2PlanEdge> = Vec::new();
    for edge in &layout.edges {
        let op = edge_ops.get(&edge.id).copied();
        let endpoints = op.and_then(|op| {
            let src = drawing_ir::semantics::edge_endpoint_id(op, 0, &value_ids)?;
            let dst = drawing_ir::semantics::edge_endpoint_id(op, 1, &value_ids)?;
            Some((src.to_string(), dst.to_string()))
        });
        let mut points: Vec<Point> = edge
            .points
            .iter()
            .map(|p| Point::new(p.x, flip_y(p.y)))
            .collect();
        if points.len() < 2
            && let Some((src, dst)) = endpoints.as_ref()
            && let (Some(a), Some(b)) = (endpoint_boxes.get(src), endpoint_boxes.get(dst))
        {
            points = vec![
                Point::new(a.0 + a.2 / 2.0, a.1 + a.3 / 2.0),
                Point::new(b.0 + b.2 / 2.0, b.1 + b.3 / 2.0),
            ];
        }
        if points.len() < 2 {
            continue;
        }
        if points.len() >= 4 && (points.len() - 1) % 3 == 0 {
            points = points.into_iter().step_by(3).collect();
        }
        let src_box = endpoints
            .as_ref()
            .and_then(|(src, _)| endpoint_boxes.get(src).copied());
        let dst_box = endpoints
            .as_ref()
            .and_then(|(_, dst)| endpoint_boxes.get(dst).copied());
        let same = endpoints.as_ref().is_some_and(|(src, dst)| src == dst);
        let (mut route, fit_route) = match (src_box, dst_box) {
            (Some(a), Some(b)) => (
                d2_postprocess_route(&points, a, b, same),
                d2_chop_route_once(&points, a, b, same),
            ),
            _ => {
                let route = d2_simplify_route(&points);
                (route.clone(), route)
            }
        };
        if route.len() < 2 {
            continue;
        }
        if !same {
            let src_shape = endpoints
                .as_ref()
                .and_then(|(src, _)| endpoint_shapes.get(src))
                .map(String::as_str);
            let dst_shape = endpoints
                .as_ref()
                .and_then(|(_, dst)| endpoint_shapes.get(dst))
                .map(String::as_str);
            let src_label = endpoints.as_ref().and_then(|(src, _)| {
                node_infos
                    .get(src)
                    .and_then(|info| {
                        d2_outside_label_box(
                            (info.rect.x, info.rect.y, info.rect.w, info.rect.h),
                            info.label?,
                        )
                    })
                    .or_else(|| {
                        let info = cluster_infos.get(src)?;
                        let box_ = endpoint_boxes.get(src)?;
                        d2_outside_label_box(*box_, info.label?)
                    })
            });
            let dst_label = endpoints.as_ref().and_then(|(_, dst)| {
                node_infos
                    .get(dst)
                    .and_then(|info| {
                        d2_outside_label_box(
                            (info.rect.x, info.rect.y, info.rect.w, info.rect.h),
                            info.label?,
                        )
                    })
                    .or_else(|| {
                        let info = cluster_infos.get(dst)?;
                        let box_ = endpoint_boxes.get(dst)?;
                        d2_outside_label_box(*box_, info.label?)
                    })
            });
            let src_modifier = endpoints
                .as_ref()
                .and_then(|(src, _)| node_ops.get(src))
                .map(|op| d2_modifier_offset(Some(op)))
                .unwrap_or((0.0, 0.0));
            let dst_modifier = endpoints
                .as_ref()
                .and_then(|(_, dst)| node_ops.get(dst))
                .map(|op| d2_modifier_offset(Some(op)))
                .unwrap_or((0.0, 0.0));
            d2_trace_route_ends(
                &mut route,
                src_shape,
                dst_shape,
                src_box,
                dst_box,
                src_label,
                dst_label,
                src_modifier,
                dst_modifier,
            );
        }
        let (curve_route, _) = d2_curve_route(&route);
        let stroke_width = op
            .and_then(|op| edge_style_f64(op, "stroke-width"))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(theme.edge_width);
        let label_dims = op.and_then(|op| d2_edge_label_size(op, theme.font_family));
        let label_mid = d2_route_midpoint(&curve_route);
        let fit_label_tl = label_dims.and_then(|(lw, lh)| {
            let center = d2_route_midpoint(&fit_route)?;
            Some(Point::new(
                d2_chop_precision(center.x - lw / 2.0),
                d2_chop_precision(center.y - lh / 2.0),
            ))
        });
        let (src_arrow_label, dst_arrow_label) =
            d2_plan_arrow_boxes(op, &route, stroke_width, theme);
        plan_edges.push(D2PlanEdge {
            src: endpoints
                .as_ref()
                .map(|(src, _)| src.clone())
                .unwrap_or_default(),
            dst: endpoints
                .as_ref()
                .map(|(_, dst)| dst.clone())
                .unwrap_or_default(),
            route: curve_route,
            label_mid,
            label_dims,
            stroke_width,
            src_arrow_label,
            dst_arrow_label,
            fit_route,
            fit_label_tl,
        });
    }
    let mut fitted_clusters: BTreeMap<String, D2Box> = BTreeMap::new();
    let mut cluster_ids: Vec<String> = cluster_ops.keys().cloned().collect();
    cluster_ids.sort_by_key(|id| std::cmp::Reverse(d2_cluster_level(id, cluster_parents)));
    for cluster_id in &cluster_ids {
        let raw = raw_cluster_boxes.get(cluster_id).copied().unwrap_or(D2Box {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        });
        let info = cluster_infos.get(cluster_id);
        // Grid panels are sized by the grid engine (track sizes, gaps and
        // label band); keep that box instead of re-fitting it to the content.
        if cluster_ops
            .get(cluster_id)
            .is_some_and(|op| d2_cluster_is_grid(op))
        {
            fitted_clusters.insert(cluster_id.clone(), raw);
            continue;
        }
        let square = info.is_some_and(|info| {
            matches!(
                info.shape.as_str(),
                "" | "rect" | "rectangle" | "sequence_diagram" | "hierarchy"
            )
        });
        let has_children = node_parents.values().any(|parent| parent == cluster_id)
            || cluster_parents.values().any(|parent| parent == cluster_id);
        if !square || !has_children {
            fitted_clusters.insert(cluster_id.clone(), raw);
            continue;
        }
        let mut inner_top = f64::INFINITY;
        let mut inner_bottom = f64::NEG_INFINITY;
        let mut inner_left = f64::INFINITY;
        let mut inner_right = f64::NEG_INFINITY;
        let mut force_top = false;
        let mut force_bottom = false;
        let mut force_left = false;
        let mut force_right = false;
        let mut found = false;
        for (node_id, node_info) in &node_infos {
            if node_parents.get(node_id).map(String::as_str) != Some(cluster_id.as_str()) {
                continue;
            }
            found = true;
            let b = node_info.rect;
            let margin = &node_info.margin;
            let dx = (if node_info.three_dee { 15.0 } else { 0.0 })
                + (if node_info.multiple { 10.0 } else { 0.0 });
            let dy = dx;
            if margin.top > 30.0 {
                force_top = true;
            }
            if margin.bottom > 30.0 {
                force_bottom = true;
            }
            if margin.left > 30.0 {
                force_left = true;
            }
            if margin.right > 30.0 {
                force_right = true;
            }
            inner_top = inner_top.min(b.y - dy - margin.top.max(30.0));
            inner_bottom = inner_bottom.max(b.y + b.h + margin.bottom.max(30.0));
            inner_left = inner_left.min(b.x - margin.left.max(30.0));
            inner_right = inner_right.max(b.x + b.w + dx + margin.right.max(30.0));
        }
        for (child_id, child_parent) in cluster_parents {
            if child_parent != cluster_id {
                continue;
            }
            let Some(child_box) = fitted_clusters.get(child_id).copied() else {
                continue;
            };
            let Some(child_info) = cluster_infos.get(child_id) else {
                continue;
            };
            found = true;
            let margin = &child_info.margin;
            let dx = (if child_info.three_dee { 15.0 } else { 0.0 })
                + (if child_info.multiple { 10.0 } else { 0.0 });
            let dy = dx;
            if margin.top > 30.0 || child_info.three_dee || child_info.multiple {
                force_top = true;
            }
            if margin.bottom > 30.0 {
                force_bottom = true;
            }
            if margin.left > 30.0 {
                force_left = true;
            }
            if margin.right > 30.0 || child_info.three_dee || child_info.multiple {
                force_right = true;
            }
            inner_top = inner_top.min(child_box.y - dy - margin.top.max(30.0));
            inner_bottom = inner_bottom.max(child_box.y + child_box.h + margin.bottom.max(30.0));
            inner_left = inner_left.min(child_box.x - margin.left.max(30.0));
            inner_right = inner_right.max(child_box.x + child_box.w + dx + margin.right.max(30.0));
        }
        for edge in &plan_edges {
            if edge.src.is_empty() || edge.dst.is_empty() {
                continue;
            }
            let src_self =
                edge.src == cluster_id.as_str() && !cluster_infos.contains_key(&edge.dst);
            let dst_self = false;
            if !(src_self
                || dst_self
                || (d2_descends_from(&edge.src, cluster_id, &node_parents, cluster_parents)
                    && d2_descends_from(&edge.dst, cluster_id, &node_parents, cluster_parents)))
            {
                continue;
            }
            found = true;
            let self_route = src_self || dst_self;
            if self_route {
                if let (Some((lw, lh)), Some(mid)) = (edge.label_dims, edge.label_mid) {
                    let tl_x = (mid.x - lw / 2.0).round();
                    let tl_y = (mid.y - lh / 2.0).round();
                    inner_top = inner_top.min(tl_y - 30.0);
                    inner_bottom = inner_bottom.max(tl_y + lh + 30.0);
                    inner_left = inner_left.min(tl_x - 30.0);
                    inner_right = inner_right.max(tl_x + lw + 30.0);
                }
            } else if let (Some((lw, lh)), Some(tl)) = (edge.label_dims, edge.fit_label_tl) {
                inner_top = inner_top.min(tl.y - 30.0);
                inner_bottom = inner_bottom.max(tl.y + lh + 30.0);
                inner_left = inner_left.min(tl.x - 30.0);
                inner_right = inner_right.max(tl.x + lw + 30.0);
            }
            let route_points: &[Point] = if src_self && dst_self {
                &edge.route
            } else if src_self {
                &edge.route[..edge.route.len().min(1)]
            } else if dst_self {
                &edge.route[edge.route.len().saturating_sub(1)..]
            } else {
                &edge.fit_route
            };
            for pt in route_points {
                if !self_route {
                    inner_top = inner_top.min(pt.y - 30.0);
                    inner_bottom = inner_bottom.max(pt.y + 30.0);
                }
                inner_left = inner_left.min(pt.x - 30.0);
                inner_right = inner_right.max(pt.x + 30.0);
            }
        }
        if !found {
            fitted_clusters.insert(cluster_id.clone(), raw);
            continue;
        }
        let mut cur_x = raw.x;
        let mut cur_y = raw.y;
        let mut cur_w = raw.w;
        let mut cur_h = raw.h;
        if force_left && inner_left < cur_x {
            cur_w += cur_x - inner_left;
            cur_x = inner_left;
        }
        if force_top && inner_top < cur_y {
            cur_h += cur_y - inner_top;
            cur_y = inner_top;
        }
        if force_right && inner_right > cur_x + cur_w {
            cur_w = inner_right - cur_x;
        }
        if force_bottom && inner_bottom > cur_y + cur_h {
            cur_h = inner_bottom - cur_y;
        }
        let top_delta = inner_top - cur_y;
        let bottom_delta = (cur_y + cur_h) - inner_bottom;
        let left_delta = inner_left - cur_x;
        let right_delta = (cur_x + cur_w) - inner_right;
        if top_delta > 0.0 {
            let bbox = (cur_x, cur_y, cur_w, cur_h);
            let new_delta = d2_fit_adjust_delta_for_edges(
                &plan_edges,
                cluster_id,
                cur_y,
                top_delta,
                false,
                bbox,
            );
            if new_delta > 0.0 {
                let bbox = (cur_x, cur_y, cur_w, cur_h);
                d2_fit_adjust_edges(
                    &mut plan_edges,
                    cluster_id,
                    cur_y,
                    new_delta,
                    false,
                    bbox,
                );
                cur_y += new_delta;
                cur_h -= new_delta;
            }
        }
        if bottom_delta > 0.0 {
            let bbox = (cur_x, cur_y, cur_w, cur_h);
            let new_delta = d2_fit_adjust_delta_for_edges(
                &plan_edges,
                cluster_id,
                cur_y + cur_h,
                -bottom_delta,
                false,
                bbox,
            );
            if new_delta > 0.0 {
                let bbox = (cur_x, cur_y, cur_w, cur_h);
                d2_fit_adjust_edges(
                    &mut plan_edges,
                    cluster_id,
                    cur_y + cur_h,
                    -new_delta,
                    false,
                    bbox,
                );
                cur_h -= new_delta;
            }
        }
        if left_delta > 0.0 {
            let bbox = (cur_x, cur_y, cur_w, cur_h);
            let new_delta = d2_fit_adjust_delta_for_edges(
                &plan_edges,
                cluster_id,
                cur_x,
                left_delta,
                true,
                bbox,
            );
            if new_delta > 0.0 {
                let bbox = (cur_x, cur_y, cur_w, cur_h);
                d2_fit_adjust_edges(
                    &mut plan_edges,
                    cluster_id,
                    cur_x,
                    new_delta,
                    true,
                    bbox,
                );
                cur_x += new_delta;
                cur_w -= new_delta;
            }
        }
        if right_delta > 0.0 {
            let bbox = (cur_x, cur_y, cur_w, cur_h);
            let new_delta = d2_fit_adjust_delta_for_edges(
                &plan_edges,
                cluster_id,
                cur_x + cur_w,
                -right_delta,
                true,
                bbox,
            );
            if new_delta > 0.0 {
                let bbox = (cur_x, cur_y, cur_w, cur_h);
                d2_fit_adjust_edges(
                    &mut plan_edges,
                    cluster_id,
                    cur_x + cur_w,
                    -new_delta,
                    true,
                    bbox,
                );
                cur_w -= new_delta;
            }
        }
        let fitted = D2Box {
            x: cur_x,
            y: cur_y,
            w: cur_w.max(1.0),
            h: cur_h.max(1.0),
        };
        let dl = (raw.x - fitted.x).max(0.0);
        let dr = ((fitted.x + fitted.w) - (raw.x + raw.w)).max(0.0);
        let dt = (raw.y - fitted.y).max(0.0);
        let db = ((fitted.y + fitted.h) - (raw.y + raw.h)).max(0.0);
        if dl > 0.0 || dr > 0.0 || dt > 0.0 || db > 0.0 {
            let mut cur = cluster_parents.get(cluster_id).cloned();
            while let Some(pid) = cur {
                if let Some(praw) = raw_cluster_boxes.get_mut(&pid) {
                    praw.x -= dl;
                    praw.w += dl + dr;
                    praw.y -= dt;
                    praw.h += dt + db;
                }
                cur = cluster_parents.get(&pid).cloned();
            }
        }
        fitted_clusters.insert(cluster_id.clone(), fitted);
    }
    for box_ in fitted_clusters.values_mut() {
        box_.x = box_.x.round();
        box_.y = box_.y.round();
        box_.w = box_.w.round().max(1.0);
        box_.h = box_.h.round().max(1.0);
    }
    let mut bounds = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for info in node_infos.values() {
        d2_extend_shape_bbox(
            &mut bounds,
            info.rect,
            &info.shape,
            info.stroke_width,
            info.label,
            info.three_dee,
            info.multiple,
            info.shadow,
            info.link_tooltip,
            info.icon.as_ref().map(|(pos, _)| *pos),
        );
    }
    for (id, info) in cluster_infos.iter() {
        let Some(box_) = fitted_clusters.get(id).copied() else {
            continue;
        };
        d2_extend_shape_bbox(
            &mut bounds,
            box_,
            &info.shape,
            info.stroke_width,
            info.label,
            info.three_dee,
            info.multiple,
            false,
            false,
            info.icon.as_ref().map(|(pos, _)| *pos),
        );
    }
    for edge in &plan_edges {
        let half_stroke = (edge.stroke_width / 2.0).ceil();
        for pt in &edge.route {
            bounds.0 = bounds.0.min(pt.x.floor() - half_stroke);
            bounds.1 = bounds.1.min(pt.y.floor() - half_stroke);
            bounds.2 = bounds.2.max(pt.x.ceil() + half_stroke);
            bounds.3 = bounds.3.max(pt.y.ceil() + half_stroke);
        }
        if let (Some((lw, lh)), Some(mid)) = (edge.label_dims, edge.label_mid) {
            let tl_x = (mid.x - lw / 2.0).round();
            let tl_y = (mid.y - lh / 2.0).round();
            bounds.0 = bounds.0.min(tl_x);
            bounds.1 = bounds.1.min(tl_y);
            bounds.2 = bounds.2.max(tl_x + lw);
            bounds.3 = bounds.3.max(tl_y + lh);
        }
        for arrow_box in [edge.src_arrow_label, edge.dst_arrow_label]
            .into_iter()
            .flatten()
        {
            let (tl_x, tl_y, lw, lh) = arrow_box;
            bounds.0 = bounds.0.min(tl_x);
            bounds.1 = bounds.1.min(tl_y);
            bounds.2 = bounds.2.max(tl_x + lw);
            bounds.3 = bounds.3.max(tl_y + lh);
        }
    }
    if !bounds.0.is_finite() {
        return None;
    }
    let all_sequence_shapes = !node_infos.is_empty()
        && node_infos
            .values()
            .all(|info| info.shape.contains("sequence"));
    let pad = if all_sequence_shapes { 0.0 } else { root_shift };
    Some(D2Plan {
        clusters: fitted_clusters,
        ox: 0.0,
        oy: 0.0,
        view_x: bounds.0 - pad,
        view_y: bounds.1 - pad,
        width: (bounds.2 - bounds.0) + 2.0 * pad,
        height: (bounds.3 - bounds.1) + 2.0 * pad,
    })
}

pub(crate) fn d2_apply_edge_masks(
    ops: &mut [Operation],
    cutouts: &[(String, Vec<(f64, f64, f64, f64)>)],
    view_x: f64,
    view_y: f64,
    width: f64,
    height: f64,
) {
    for op in ops.iter_mut() {
        let path_id = op.attrs.get("id").and_then(|v| match v {
            Attr::Str(id) => Some(id.as_str()),
            _ => None,
        });
        if op.name == "draw.path"
            && let Some(id) = path_id
            && let Some((_, rects)) = cutouts.iter().find(|(key, _)| key == id)
            && !op.attrs.contains_key("mask")
        {
            let rects = rects
                .iter()
                .map(|(x, y, w, h)| {
                    Attr::dict([
                        ("x", Attr::float(*x)),
                        ("y", Attr::float(*y)),
                        ("width", Attr::float(*w)),
                        ("height", Attr::float(*h)),
                    ])
                })
                .collect::<Vec<_>>();
            op.attrs.insert(
                "mask".to_string(),
                Attr::dict([
                    ("x", Attr::float(view_x)),
                    ("y", Attr::float(view_y)),
                    ("width", Attr::float(width)),
                    ("height", Attr::float(height)),
                    ("rects", Attr::Array(rects)),
                ]),
            );
        }
        for region in op.regions.iter_mut() {
            d2_apply_edge_masks(&mut region.ops, cutouts, view_x, view_y, width, height);
        }
    }
}

pub(crate) fn d2_skips_non_graph_text(profile: crate::dialect_profile::DialectProfile, op_name: &str) -> bool {
    profile == crate::dialect_profile::DialectProfile::D2 && op_name == "diagram.text"
}

pub(crate) fn d2_node_text_props<'a>(
    op: Option<&'a Operation>,
    shape: &str,
    level: u32,
    fallback_family: &'a str,
    fallback_size: f64,
    fallback_color: &'a str,
    palette: &'a D2Palette,
) -> (f64, &'a str, bool, bool, std::borrow::Cow<'a, str>) {
    let family = d2_font_family_for(op, fallback_family);
    let size = d2_font_size_for(op, shape, false, level, fallback_size);
    let bold = d2_text_bold(op, shape, false);
    let italic = d2_text_italic(op);
    let color = d2_text_color(op, italic, fallback_color, palette);
    (size, family, bold, italic, color)
}

pub(crate) fn node_effective_shape(
    profile: DialectProfile,
    op: Option<&Operation>,
) -> String {
    if profile == DialectProfile::D2 {
        return op
            .map(d2_effective_node_shape)
            .unwrap_or_else(|| "rect".to_string());
    }
    if let Some(op) = op {
        if let Some(Attr::Str(shape)) = op.attrs.get("shape") {
            return shape.clone();
        }
        if let Some(Attr::Dict(geom)) = op.attrs.get("geometry")
            && let Some(Attr::Str(shape)) = geom.get("shape")
        {
            return shape.clone();
        }
    }
    "rect".to_string()
}

pub(crate) fn node_emit_origin(
    profile: DialectProfile,
    node_x: f64,
    node_y: f64,
    width: f64,
    height: f64,
    ox: f64,
    graph_dy: f64,
    oy: f64,
) -> (f64, f64) {
    if profile == DialectProfile::D2 {
        (
            (node_x - width / 2.0).round() + ox,
            (node_y - height / 2.0).round() + graph_dy + oy,
        )
    } else {
        (
            node_x - width / 2.0 + ox,
            node_y - height / 2.0 + graph_dy + oy,
        )
    }
}

pub(crate) fn text_node_center(
    profile: DialectProfile,
    node_x: f64,
    node_y: f64,
    width: f64,
    height: f64,
    ox: f64,
    graph_dy: f64,
    oy: f64,
) -> (f64, f64) {
    if profile == DialectProfile::D2 {
        let width = width as i32 as f64;
        let height = height as i32 as f64;
        let (left, top) = node_emit_origin(
            profile, node_x, node_y, width, height, ox, graph_dy, oy,
        );
        (left + width / 2.0, top + height / 2.0)
    } else {
        (node_x + ox, node_y + graph_dy + oy)
    }
}

pub(crate) fn d2_node_pre_shape_decorations(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    node_id: &str,
    shape_key: &str,
    shape: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
    stroke_width: f64,
    fill: &str,
    stroke: &str,
    stroke_extra: &[(&str, &str)],
    shape_paths: &[String],
    is_image_shape: bool,
    is_3d_shape: bool,
) {
    if profile != DialectProfile::D2
        || !d2_style_flag(op, "multiple")
        || is_image_shape
        || is_3d_shape
    {
        return;
    }
    let mx = x + 10.0;
    let my = y - 10.0;
    if !shape_paths.is_empty() {
        let multi_paths = d2_shape_paths_at(shape_key, mx, my, width, height);
        for (idx, d) in multi_paths.into_iter().enumerate() {
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("path"));
            geometry.insert("d".to_string(), Attr::str(d));
            builder.shape_geometry_styled(
                format!("node-shape-multiple:{}:{}", node_id, idx),
                geometry,
                fill,
                stroke,
                stroke_width,
                stroke_extra,
            );
        }
    } else if radius > 0.0
        && matches!(shape, "rect" | "roundrect" | "rounded" | "roundedrect")
    {
        let mut geometry = BTreeMap::new();
        geometry.insert("shape".to_string(), Attr::str("rect"));
        geometry.insert("x".to_string(), Attr::float(mx));
        geometry.insert("y".to_string(), Attr::float(my));
        geometry.insert("width".to_string(), Attr::float(width));
        geometry.insert("height".to_string(), Attr::float(height));
        geometry.insert("rx".to_string(), Attr::float(radius));
        builder.shape_geometry_styled(
            format!("node-shape-multiple:{}", node_id),
            geometry,
            fill,
            stroke,
            stroke_width,
            stroke_extra,
        );
    } else {
        builder.shape_typed_styled(
            format!("node-shape-multiple:{}", node_id),
            shape,
            mx,
            my,
            width,
            height,
            fill,
            stroke,
            stroke_width,
            stroke_extra,
        );
    }
}

pub(crate) fn d2_node_post_shape_decorations(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    node_id: &str,
    shape_key: &str,
    shape: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
    stroke_width: f64,
    stroke: &str,
    stroke_extra: &[(&str, &str)],
    is_3d_shape: bool,
    palette: &D2Palette,
    shape_start: usize,
) {
    if profile != DialectProfile::D2 {
        return;
    }
    if d2_style_flag(op, "double-border")
        && !is_3d_shape
        && matches!(shape, "rect" | "roundrect" | "rounded" | "roundedrect")
    {
        let inset = 5.0;
        let inner_x = x + inset;
        let inner_y = y + inset;
        let inner_w = (width - 2.0 * inset).max(0.0);
        let inner_h = (height - 2.0 * inset).max(0.0);
        let inner_radius = radius.min(inner_w.min(inner_h) / 2.0);
        if inner_radius > 0.0 {
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("rect"));
            geometry.insert("x".to_string(), Attr::float(inner_x));
            geometry.insert("y".to_string(), Attr::float(inner_y));
            geometry.insert("width".to_string(), Attr::float(inner_w));
            geometry.insert("height".to_string(), Attr::float(inner_h));
            geometry.insert("rx".to_string(), Attr::float(inner_radius));
            builder.shape_geometry_styled(
                format!("node-inner-border:{}", node_id),
                geometry,
                "none",
                stroke,
                stroke_width,
                stroke_extra,
            );
        } else {
            builder.shape_typed_styled(
                format!("node-inner-border:{}", node_id),
                "rect",
                inner_x,
                inner_y,
                inner_w,
                inner_h,
                "none",
                stroke,
                stroke_width,
                stroke_extra,
            );
        }
    }
    let pattern = d2_effective_fill_pattern(op, false, palette);
    d2_apply_shape_pattern(builder, shape_start, pattern.as_deref());
    if d2_style_flag(op, "shadow")
        && !matches!(shape_key, "text" | "code" | "class" | "sql_table")
    {
        builder.group_since(
            shape_start,
            format!("node-shape-group:{}", node_id),
            None,
            true,
        );
    }
}

pub(crate) fn d2_emit_node_label(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    node_id: &str,
    shape_key: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    font_family: &str,
    font_size: f64,
    text_bold: bool,
    text_italic: bool,
    text_color: &str,
    node_text_opacity: Option<f64>,
    lines: &[String],
) -> Option<(f64, f64)> {
    if profile != DialectProfile::D2 {
        return None;
    }
    let label_text = op.and_then(|op| attr_str_opt(op, "label")).unwrap_or("");
    let has_icon = op.is_some_and(|op| attr_str_opt(op, "icon").is_some());
    let (lw, lh) = d2_node_label_size(
        op,
        label_text,
        font_family,
        font_size,
        text_bold,
        text_italic,
    );
    let pos = op
        .and_then(|op| d2_node_prop(op, "label.near"))
        .and_then(d2_near_to_position)
        .unwrap_or_else(|| d2_node_label_position(shape_key, has_icon, lw, lh, width, height));
    let (bx, by, bw, bh) = if pos.starts_with("INSIDE") {
        d2_inner_box(shape_key, x, y, width, height)
    } else {
        (x, y, width, height)
    };
    let (ltx, lty) = d2_label_top_left(pos, bx, by, bw, bh, lw, lh);
    let tx = ltx + lw / 2.0;
    let ty = lty + font_size;
    if !op.is_some_and(d2_label_is_markdown) {
        let _ = builder.text_styled_full(
            format!("node-label:{}", node_id),
            tx,
            ty,
            lines,
            "middle",
            font_size,
            text_color,
            Some(font_family),
            text_bold,
            text_italic,
            d2_style_flag(op, "underline"),
            None,
            node_text_opacity,
        );
    }
    Some((ltx + lw, lty + lh))
}

pub(crate) fn node_level(
    profile: DialectProfile,
    op: Option<&Operation>,
    parents: &BTreeMap<String, String>,
) -> u32 {
    if profile == DialectProfile::D2 {
        d2_node_level(op, parents)
    } else {
        1
    }
}

pub(crate) fn node_shape_paths(
    profile: DialectProfile,
    op: Option<&Operation>,
    shape_key: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Vec<String> {
    if profile == DialectProfile::D2 && !d2_style_flag(op, "3d") {
        d2_shape_paths(shape_key, x, y, width, height)
    } else {
        Vec::new()
    }
}

pub(crate) fn d2_emit_node_appendix(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    pending: &mut Vec<Operation>,
    op: Option<&Operation>,
    node_id: &str,
    shape_key: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    is_image_shape: bool,
) {
    if profile != DialectProfile::D2 {
        return;
    }
    d2_emit_appendix(pending, op, x, y, width, height, shape_key, node_id);
    if !is_image_shape
        && let Some(icon) = op
            .and_then(|op| attr_str_opt(op, "icon"))
            .filter(|icon| !icon.is_empty())
    {
        let icon_pos = d2_icon_position(op, shape_key, false).unwrap_or("INSIDE_MIDDLE_CENTER");
        let size_f = d2_icon_size(shape_key, width, height, icon_pos);
        let (ix, iy) = if icon_pos.starts_with("OUTSIDE") {
            d2_label_top_left(icon_pos, x, y, width, height, size_f, size_f)
        } else {
            let (bx, by, bw, bh) = d2_inner_box(shape_key, x, y, width, height);
            d2_label_top_left(icon_pos, bx, by, bw, bh, size_f, size_f)
        };
        d2_emit_remote_image(
            builder,
            format!("node-icon:{}", node_id),
            icon,
            ix,
            iy,
            size_f,
            size_f,
        );
    }
}

pub(crate) fn d2_emit_text_node_label(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    node_id: &str,
    font_family: &str,
    font_size: f64,
    text_bold: bool,
    text_italic: bool,
    text_color: &str,
    node_text_opacity: Option<f64>,
    lines: &[String],
    left: f64,
    top: f64,
    width: f64,
    height: f64,
) -> bool {
    if profile != DialectProfile::D2 {
        return false;
    }
    let label_text = op.and_then(|op| attr_str_opt(op, "label")).unwrap_or("");
    let (lw, lh) = d2_node_label_size(
        op,
        label_text,
        font_family,
        font_size,
        text_bold,
        text_italic,
    );
    let (ltx, lty) = d2_label_top_left(
        "INSIDE_MIDDLE_CENTER",
        left,
        top,
        width,
        height,
        lw,
        lh,
    );
    if !op.is_some_and(d2_label_is_markdown) {
        let _ = builder.text_styled_full(
            format!("node-label:{}", node_id),
            ltx + lw / 2.0,
            lty + font_size,
            lines,
            "middle",
            font_size,
            text_color,
            Some(font_family),
            text_bold,
            text_italic,
            d2_style_flag(op, "underline"),
            None,
            node_text_opacity,
        );
    }
    true
}

pub(crate) fn d2_node_shape_flags(
    profile: DialectProfile,
    op: Option<&Operation>,
    shape_key: &str,
) -> (bool, bool) {
    let is_image_shape = profile == DialectProfile::D2 && shape_key == "image";
    let is_3d_shape = profile == DialectProfile::D2
        && d2_style_flag(op, "3d")
        && matches!(shape_key, "" | "rect" | "rectangle" | "square" | "hexagon");
    (is_image_shape, is_3d_shape)
}

pub(crate) fn edge_label_style<'a>(
    profile: DialectProfile,
    op: &'a Operation,
    family_fallback: &'a str,
    color_fallback: &'a str,
    bold_fallback: bool,
    italic_fallback: bool,
    size_fallback: f64,
    palette: &'a D2Palette,
) -> (f64, bool, bool, &'a str, String) {
    if profile == DialectProfile::D2 {
        let size = edge_style_f64(op, "font-size")
            .filter(|v| *v > 0.0)
            .unwrap_or(size_fallback);
        let bold = d2_style_bold(op, bold_fallback);
        let italic = edge_style_bool(op, "italic", italic_fallback);
        let family = {
            let raw = edge_style_raw(op, "font-family").or_else(|| edge_style_raw(op, "font"));
            match raw.as_deref() {
                Some(f)
                    if f.eq_ignore_ascii_case("mono")
                        || f.contains("Source Code Pro")
                        || f.contains("mono") =>
                {
                    "Source Code Pro"
                }
                _ => "Source Sans Pro",
            }
        };
        let explicit = edge_style_raw(op, "font-color").or_else(|| edge_style_raw(op, "color"));
        let color = if let Some(value) = explicit {
            value.into_owned()
        } else if italic {
            palette.n2.clone()
        } else {
            palette.n1.clone()
        };
        return (size, bold, italic, family, color);
    }
    let size = style_f64(op, "font-size")
        .filter(|v| *v > 0.0)
        .unwrap_or(size_fallback);
    let bold = style_bold(op, bold_fallback);
    let italic = match op_style(op, "italic") {
        Some(Attr::Str(v)) => v.eq_ignore_ascii_case("true"),
        Some(Attr::Bool(v)) => *v,
        _ => italic_fallback,
    };
    let family = style_str(op, "font-family")
        .or_else(|| {
            style_str(op, "font").and_then(|f| {
                if f.eq_ignore_ascii_case("mono") {
                    Some("Source Code Pro")
                } else {
                    None
                }
            })
        })
        .unwrap_or(family_fallback);
    let color = style_color_cow(op, "font-color")
        .map(|c| c.into_owned())
        .unwrap_or_else(|| color_fallback.to_string());
    (size, bold, italic, family, color)
}

pub(crate) fn edge_label_dims(
    profile: DialectProfile,
    op: &Operation,
    fallback_family: &str,
) -> Option<(f64, f64)> {
    if profile == DialectProfile::D2 {
        d2_edge_label_size(op, fallback_family)
    } else {
        None
    }
}

pub(crate) fn edge_label_underline_link(
    profile: DialectProfile,
    op: &Operation,
) -> (bool, Option<String>) {
    if profile != DialectProfile::D2 {
        return (false, None);
    }
    let edge_props = attr_dict(op, "d2_edge").and_then(|map| attr_dict_from(map, "props"));
    let link = edge_props
        .and_then(|props| attr_str_opt_from(props, "link"))
        .or_else(|| attr_str_opt_from_opt_metadata(op, "URL"))
        .map(str::to_string);
    let underline = edge_style_bool(op, "underline", false) || link.is_some();
    (underline, link)
}

pub(crate) fn edge_label_midpoint(
    profile: DialectProfile,
    d2_midpoint: Option<Point>,
    endpoint_midpoint: Point,
    generic_midpoint: Point,
) -> Point {
    if profile == DialectProfile::D2 {
        d2_midpoint.unwrap_or(endpoint_midpoint)
    } else {
        generic_midpoint
    }
}

pub(crate) fn emit_edge_label_bg(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    op: &Operation,
    edge_id: &str,
    tl_x: f64,
    tl_y: f64,
    label_w: f64,
    label_h: f64,
) {
    if profile != DialectProfile::D2 {
        return;
    }
    let Some(fill) = edge_style_raw(op, "fill")
        .filter(|f| !f.is_empty() && !f.eq_ignore_ascii_case("transparent"))
    else {
        return;
    };
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("rect"));
    geometry.insert("x".to_string(), Attr::float(tl_x - 4.0));
    geometry.insert("y".to_string(), Attr::float(tl_y - 3.0));
    geometry.insert("width".to_string(), Attr::float(label_w + 8.0));
    geometry.insert("height".to_string(), Attr::float(label_h + 6.0));
    geometry.insert("rx".to_string(), Attr::float(10.0));
    builder.shape_geometry_styled(
        format!("edge-label-bg:{}", edge_id),
        geometry,
        fill.as_ref(),
        "none",
        0.0,
        &[],
    );
}

pub(crate) fn apply_edge_masks_for(
    profile: DialectProfile,
    has_content: bool,
    ops: &mut [Operation],
    cutouts: &[(String, Vec<(f64, f64, f64, f64)>)],
    view_x: f64,
    view_y: f64,
    width: f64,
    height: f64,
) {
    if profile == DialectProfile::D2 && has_content {
        d2_apply_edge_masks(ops, cutouts, view_x, view_y, width, height);
    }
}

pub(crate) fn apply_root_fill_pattern(
    profile: DialectProfile,
    children: &mut [Operation],
    bg_indices: &[usize],
    root_fill_pattern: Option<&str>,
) {
    if profile != DialectProfile::D2 || bg_indices.is_empty() {
        return;
    }
    for idx in bg_indices {
        if let Some(op) = children.get_mut(*idx)
            && op.name == "draw.shape"
            && let Some(kind) = root_fill_pattern
        {
            let mut map = BTreeMap::new();
            map.insert("kind".to_string(), Attr::str(kind));
            op.attrs.insert("pattern".to_string(), Attr::Dict(map));
        }
    }
}

pub(crate) fn apply_opacity_group(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    start: usize,
    group_id: String,
    opacity: f64,
) {
    if profile == DialectProfile::D2 && opacity < 1.0 {
        builder.group_since(start, group_id, Some(opacity), false);
    }
}

pub(crate) fn emit_class_or_table_node(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    shape_key: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    theme: &DialectTheme,
    palette: &D2Palette,
) -> Option<f64> {
    if profile != DialectProfile::D2 || !matches!(shape_key, "class" | "sql_table") {
        return None;
    }
    Some(
        d2_emit_class_or_table(builder, op, shape_key, x, y, width, height, theme, palette)
            .unwrap_or(theme.stroke_width),
    )
}

pub(crate) fn cluster_plan_rect(
    profile: DialectProfile,
    plan: Option<&D2Plan>,
    cluster_id: &str,
) -> Option<(f64, f64, f64, f64)> {
    if profile != DialectProfile::D2 {
        return None;
    }
    let box_ = plan?.clusters.get(cluster_id)?;
    Some((box_.x, box_.y, box_.w.max(1.0), box_.h.max(1.0)))
}

pub(crate) fn emit_edge_icon(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    edge_id: &str,
    font_family: &str,
    label_midpoint: Option<Point>,
    last_path_ids: &[String],
    cutouts: &mut Vec<(String, Vec<(f64, f64, f64, f64)>)>,
) -> Option<(f64, f64, f64, f64)> {
    if profile != DialectProfile::D2 {
        return None;
    }
    let op = op?;
    let edge_icon = attr_dict(op, "d2_edge")
        .and_then(|map| attr_dict_from(map, "props"))
        .and_then(|props| attr_str_opt_from(props, "icon"))
        .filter(|icon| !icon.is_empty())
        .map(str::to_string)?;
    let mid = label_midpoint?;
    let label_dims = d2_edge_label_size(op, font_family);
    let (icon_x, icon_y) = if let Some((lw, lh)) = label_dims {
        let tl_x = (mid.x - lw / 2.0).round();
        let tl_y = (mid.y - lh / 2.0).round();
        (tl_x - 8.0 - 32.0, tl_y + lh / 2.0 - 16.0)
    } else {
        ((mid.x - 16.0).round(), (mid.y - 16.0).round())
    };
    d2_emit_remote_image(
        builder,
        format!("edge-icon:{}", edge_id),
        &edge_icon,
        icon_x,
        icon_y,
        32.0,
        32.0,
    );
    if let Some((lw, lh)) = label_dims {
        let tl_x = (mid.x - lw / 2.0).round();
        let tl_y = (mid.y - lh / 2.0).round();
        Some((tl_x - 8.0 - 32.0 - 2.0, tl_y, lw + 8.0 + 32.0 + 4.0, lh))
    } else {
        for path_id in last_path_ids {
            if let Some((_, rects)) = cutouts.iter_mut().find(|(id, _)| id == path_id) {
                rects.push((icon_x - 2.0, icon_y, 36.0, 32.0));
            }
        }
        None
    }
}

pub(crate) fn emit_cluster(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    cluster_id: &str,
    x: f64,
    y: f64,
    cw: f64,
    ch: f64,
    parent_map: &BTreeMap<String, String>,
    palette: &D2Palette,
    theme: &DialectTheme,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::D2 {
        return None;
    }
    let label = op.and_then(|op| attr_str_opt(op, "label"));
    let mut right = x + cw;
    let mut bottom = y + ch;
            let shape = d2_cluster_shape(op);
            let level = d2_cluster_level(&cluster_id, &parent_map);
            let stroke_dash = op
                .and_then(|op| style_f64(op, "stroke-dash"))
                .filter(|v| v.is_finite() && *v > 0.0);
            let fill = d2_fill_for(op, &shape, level, true, palette.b6.as_str(), palette);
            let stroke = d2_stroke_for(op, &shape, stroke_dash, palette.b1.as_str(), palette);
            let stroke_width = op
                .and_then(|op| style_f64(op, "stroke-width"))
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(theme.stroke_width);
            let mut stroke_extra = theme_stroke_extra(theme, false, true);
            let dash_attr = stroke_dash.map(|dash| {
                let scale = (-0.6 * stroke_width + 10.6).log10() * 0.5 + 0.5;
                let scaled_dash = stroke_width * dash;
                format!("{:.6}, {:.6}", scaled_dash, scale * scaled_dash)
            });
            if let Some(dash) = &dash_attr {
                stroke_extra.push(("dash", dash.as_str()));
            }
            let radius = op
                .and_then(|op| style_f64(op, "border-radius"))
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(0.0)
                .min(cw.min(ch) / 2.0);
            let cluster_shape_start = builder.children.len();
            let cluster_three_dee = d2_style_flag(op, "3d");
            let cluster_multiple = d2_style_flag(op, "multiple");
            let cluster_double_border = d2_style_flag(op, "double-border");
            let cluster_3d_shape = cluster_three_dee
                && matches!(
                    shape.as_str(),
                    "" | "rect" | "rectangle" | "square" | "hexagon"
                );
            let cluster_paths = if cluster_3d_shape {
                Vec::new()
            } else {
                d2_shape_paths(&shape, x, y, cw, ch)
            };
            if cluster_multiple
                && matches!(shape.as_str(), "" | "rect" | "rectangle" | "square")
                && !cluster_3d_shape
            {
                builder.shape_typed_styled(
                    format!("cluster-shape:{}:multiple", cluster_id),
                    "rect",
                    x + 10.0,
                    y - 10.0,
                    cw,
                    ch,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            }
            if cluster_3d_shape {
                let mask =
                    d2_border_mask_attr(&shape, x, y, cw, ch, stroke_width, dash_attr.as_deref());
                if shape == "hexagon" {
                    d2_emit_3d_hexagon(
                        builder,
                        &format!("cluster-shape:{}", cluster_id),
                        x,
                        y,
                        cw,
                        ch,
                        fill.as_ref(),
                        stroke.as_ref(),
                        stroke_width,
                        &stroke_extra,
                        &mask,
                    );
                } else {
                    d2_emit_3d_rect(
                        builder,
                        &format!("cluster-shape:{}", cluster_id),
                        x,
                        y,
                        cw,
                        ch,
                        fill.as_ref(),
                        stroke.as_ref(),
                        stroke_width,
                        &stroke_extra,
                        &mask,
                    );
                }
            } else if cluster_double_border
                && matches!(shape.as_str(), "" | "rect" | "rectangle" | "square")
            {
                builder.shape_typed_styled(
                    format!("cluster-shape:{}", cluster_id),
                    "rect",
                    x,
                    y,
                    cw,
                    ch,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
                builder.shape_typed_styled(
                    format!("cluster-shape:{}:inner", cluster_id),
                    "rect",
                    x + 5.0,
                    y + 5.0,
                    (cw - 10.0).max(0.0),
                    (ch - 10.0).max(0.0),
                    "transparent",
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            } else if matches!(shape.as_str(), "circle" | "oval") {
                builder.shape_typed_styled(
                    format!("cluster-shape:{}", cluster_id),
                    "ellipse",
                    x,
                    y,
                    cw,
                    ch,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            } else if !cluster_paths.is_empty() {
                for (idx, d) in cluster_paths.into_iter().enumerate() {
                    let mut geometry = BTreeMap::new();
                    geometry.insert("shape".to_string(), Attr::str("path"));
                    geometry.insert("d".to_string(), Attr::str(d));
                    let id = if idx == 0 {
                        format!("cluster-shape:{}", cluster_id)
                    } else {
                        format!("cluster-shape:{}:{}", cluster_id, idx)
                    };
                    builder.shape_geometry_styled(
                        id,
                        geometry,
                        fill.as_ref(),
                        stroke.as_ref(),
                        stroke_width,
                        &stroke_extra,
                    );
                }
            } else if radius > 0.0 {
                let mut geometry = BTreeMap::new();
                geometry.insert("shape".to_string(), Attr::str("rect"));
                geometry.insert("x".to_string(), Attr::float(x));
                geometry.insert("y".to_string(), Attr::float(y));
                geometry.insert("width".to_string(), Attr::float(cw));
                geometry.insert("height".to_string(), Attr::float(ch));
                geometry.insert("rx".to_string(), Attr::float(radius));
                builder.shape_geometry_styled(
                    format!("cluster-shape:{}", cluster_id),
                    geometry,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            } else {
                builder.shape_typed_styled(
                    format!("cluster-shape:{}", cluster_id),
                    "rect",
                    x,
                    y,
                    cw,
                    ch,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            }
            let cluster_pattern = d2_effective_fill_pattern(op, true, palette);
            d2_apply_shape_pattern(
                builder,
                cluster_shape_start,
                cluster_pattern.as_deref(),
            );
            right = right.max(x + cw);
            bottom = bottom.max(y + ch);
            if let Some(label) = label.filter(|l| !l.is_empty()) {
                let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
                let family = d2_font_family_for(op, theme.font_family);
                let size = d2_font_size_for(op, &shape, true, level, theme.font_size);
                let bold = d2_text_bold(op, &shape, true);
                let italic = d2_text_italic(op);
                let color = d2_text_color(op, italic, palette.n1.as_str(), palette);
                let (lw, lh) = d2_node_label_size(op, label, family, size, bold, italic);
                let has_icon = op.is_some_and(|op| {
                    attr_str_opt(op, "icon").is_some() || d2_object_prop(op, "icon").is_some()
                });
                let grid_container = op.is_some_and(|op| {
                    d2_object_prop(op, "grid-rows").is_some()
                        || d2_object_prop(op, "grid-columns").is_some()
                });
                let pos = op
                    .and_then(|op| d2_object_prop(op, "label.near"))
                    .and_then(d2_near_to_position)
                    .unwrap_or(if grid_container {
                        // D2 lays a grid container out as its own sub-board
                        // first, which leaves its label inside the top edge.
                        "INSIDE_TOP_CENTER"
                    } else if has_icon {
                        "OUTSIDE_TOP_RIGHT"
                    } else {
                        "OUTSIDE_TOP_CENTER"
                    });
                let (mut ltx, mut lty) = d2_label_top_left(pos, x, y, cw, ch, lw, lh);
                if cluster_three_dee {
                    let offset = if shape == "hexagon" { 7.5 } else { 15.0 };
                    if pos.starts_with("OUTSIDE_RIGHT") {
                        ltx += offset;
                    }
                    if pos.starts_with("OUTSIDE_TOP") {
                        lty -= offset;
                    }
                }
                if cluster_multiple {
                    if pos.starts_with("OUTSIDE_RIGHT") {
                        ltx += 10.0;
                    }
                    if pos.starts_with("OUTSIDE_TOP") {
                        lty -= 10.0;
                    }
                }
                let _ = builder.text_styled_italic(
                    format!("cluster-label:{}", cluster_id),
                    ltx + lw / 2.0,
                    lty + size,
                    &lines,
                    "middle",
                    size,
                    color.as_ref(),
                    Some(family),
                    bold,
                    italic,
                );
                right = right.max(ltx + lw);
                bottom = bottom.max(lty + lh);
            }
            if let Some(icon) = op
                .and_then(|op| attr_str_opt(op, "icon").or_else(|| d2_object_prop(op, "icon")))
                .filter(|icon| !icon.is_empty())
            {
                let pos =
                    d2_cluster_icon_position(op, &shape).unwrap_or("OUTSIDE_TOP_LEFT");
                let size_f = d2_icon_size(&shape, cw, ch, pos);
                let (ix, iy) = if pos.starts_with("OUTSIDE") {
                    d2_label_top_left(pos, x, y, cw, ch, size_f, size_f)
                } else {
                    let (bx, by, bw, bh) = d2_inner_box(&shape, x, y, cw, ch);
                    d2_label_top_left(pos, bx, by, bw, bh, size_f, size_f)
                };
                d2_emit_remote_image(
                    builder,
                    format!("cluster-icon:{}", cluster_id),
                    icon,
                    ix,
                    iy,
                    size_f,
                    size_f,
                );
            }
    Some((right, bottom))
}

pub(crate) enum EdgeRouteOutcome {
    NotD2,
    SkipEdge,
    Emitted {
        label_midpoint: Option<Point>,
        last_path_ids: Vec<String>,
    },
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_edge_route(
    profile: DialectProfile,
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    edge_id: &str,
    mut points: Vec<Point>,
    endpoints: Option<(String, String)>,
    stroke: &str,
    edge_stroke_width: f64,
    edge_animated: bool,
    edge_extra: &[(&str, &str)],
    theme: &DialectTheme,
    node_boxes: &BTreeMap<String, (f64, f64, f64, f64)>,
    cluster_boxes: &BTreeMap<String, (f64, f64, f64, f64)>,
    cluster_raw_boxes: &BTreeMap<String, (f64, f64, f64, f64)>,
    node_stroke_widths: &BTreeMap<String, f64>,
    cluster_stroke_widths: &BTreeMap<String, f64>,
    node_shapes: &BTreeMap<String, String>,
    cluster_shapes: &BTreeMap<String, String>,
    node_label_boxes: &BTreeMap<String, ((f64, f64, f64, f64), &'static str)>,
    cluster_label_boxes: &BTreeMap<String, ((f64, f64, f64, f64), &'static str)>,
    node_ops: &BTreeMap<String, &Operation>,
    cluster_ops: &BTreeMap<String, &Operation>,
    cutouts: &mut Vec<(String, Vec<(f64, f64, f64, f64)>)>,
) -> EdgeRouteOutcome {
    if profile != DialectProfile::D2 {
        return EdgeRouteOutcome::NotD2;
    }
    let mut last_ids: Vec<String> = Vec::new();
    let endpoint_box = |id: &str| -> Option<(f64, f64, f64, f64)> {
        node_boxes
            .get(id)
            .copied()
            .or_else(|| cluster_boxes.get(id).copied())
    };
            let d2_edge = op.and_then(|op| attr_dict(op, "d2_edge"));
            let arrow = d2_edge
                .and_then(|map| attr_str_opt_from(map, "arrow"))
                .unwrap_or("->");
            let edge_props = d2_edge.and_then(|map| attr_dict_from(map, "props"));
            let arrowhead_from = |key: &str, filled_key: &str| -> Option<D2Arrowhead> {
                let props = edge_props?;
                let shape = attr_str_opt_from(props, key).unwrap_or("");
                let filled =
                    attr_str_opt_from(props, filled_key).map(|v| v.eq_ignore_ascii_case("true"));
                Some(D2Arrowhead::from_shape(shape, filled))
            };
            let src_arrow = arrow.starts_with('<') || arrow.starts_with('*');
            let dst_arrow = arrow.ends_with('>') || arrow.ends_with('*');
            let src_arrowhead = if src_arrow {
                arrowhead_from("source-arrowhead.shape", "source-arrowhead.style.filled")
                    .unwrap_or(D2Arrowhead::Triangle)
            } else {
                D2Arrowhead::None
            };
            let dst_arrowhead = if dst_arrow {
                arrowhead_from("target-arrowhead.shape", "target-arrowhead.style.filled")
                    .unwrap_or(D2Arrowhead::Triangle)
            } else {
                D2Arrowhead::None
            };
            let src_arrow = !src_arrowhead.is_none();
            let dst_arrow = !dst_arrowhead.is_none();
            let src_shape_stroke = endpoints
                .as_ref()
                .and_then(|(from, _)| {
                    node_stroke_widths
                        .get(from)
                        .or_else(|| cluster_stroke_widths.get(from))
                        .copied()
                })
                .unwrap_or(theme.stroke_width);
            let dst_shape_stroke = endpoints
                .as_ref()
                .and_then(|(_, to)| {
                    node_stroke_widths
                        .get(to)
                        .or_else(|| cluster_stroke_widths.get(to))
                        .copied()
                })
                .unwrap_or(theme.stroke_width);
            let src_box = endpoints.as_ref().and_then(|(from, _)| endpoint_box(from));
            let dst_box = endpoints.as_ref().and_then(|(_, to)| endpoint_box(to));
            if points.len() >= 4 && (points.len() - 1) % 3 == 0 {
                points = points.into_iter().step_by(3).collect();
            }
            let same_edge = endpoints.as_ref().is_some_and(|(from, to)| from == to);
            let raw_endpoint_box = |id: &str| -> Option<(f64, f64, f64, f64)> {
                node_boxes
                    .get(id)
                    .copied()
                    .or_else(|| cluster_raw_boxes.get(id).copied())
            };
            let src_raw_box = endpoints
                .as_ref()
                .and_then(|(from, _)| raw_endpoint_box(from));
            let dst_raw_box = endpoints.as_ref().and_then(|(_, to)| raw_endpoint_box(to));
            let mut route = match (src_raw_box, dst_raw_box) {
                (Some(src_box), Some(dst_box)) => {
                    d2_postprocess_route(&points, src_box, dst_box, same_edge)
                }
                _ => d2_simplify_route(&points),
            };
            if let Some((from, to)) = endpoints.as_ref() {
                if let Some(raw) = cluster_raw_boxes.get(from)
                    && let Some(fitted) = cluster_boxes.get(from)
                    && let Some(p) = route.first_mut()
                {
                    d2_adjust_cluster_route_point(p, *raw, *fitted);
                }
                if let Some(raw) = cluster_raw_boxes.get(to)
                    && let Some(fitted) = cluster_boxes.get(to)
                    && let Some(p) = route.last_mut()
                {
                    d2_adjust_cluster_route_point(p, *raw, *fitted);
                }
            }
            if !same_edge {
                let src_shape = endpoints.as_ref().and_then(|(from, _)| {
                    node_shapes
                        .get(from)
                        .or_else(|| cluster_shapes.get(from))
                        .map(String::as_str)
                });
                let dst_shape = endpoints.as_ref().and_then(|(_, to)| {
                    node_shapes
                        .get(to)
                        .or_else(|| cluster_shapes.get(to))
                        .map(String::as_str)
                });
                let src_label = endpoints.as_ref().and_then(|(from, _)| {
                    node_label_boxes
                        .get(from)
                        .or_else(|| cluster_label_boxes.get(from))
                        .copied()
                });
                let dst_label = endpoints.as_ref().and_then(|(_, to)| {
                    node_label_boxes
                        .get(to)
                        .or_else(|| cluster_label_boxes.get(to))
                        .copied()
                });
                let src_modifier = endpoints
                    .as_ref()
                    .and_then(|(from, _)| {
                        node_ops
                            .get(from)
                            .copied()
                            .or_else(|| cluster_ops.get(from).copied())
                    })
                    .map(|op| d2_modifier_offset(Some(op)))
                    .unwrap_or((0.0, 0.0));
                let dst_modifier = endpoints
                    .as_ref()
                    .and_then(|(_, to)| {
                        node_ops
                            .get(to)
                            .copied()
                            .or_else(|| cluster_ops.get(to).copied())
                    })
                    .map(|op| d2_modifier_offset(Some(op)))
                    .unwrap_or((0.0, 0.0));
                d2_trace_route_ends(
                    &mut route,
                    src_shape,
                    dst_shape,
                    src_box,
                    dst_box,
                    src_label,
                    dst_label,
                    src_modifier,
                    dst_modifier,
                );
            }
            let (curve_route, _) = d2_curve_route(&route);
            let d2_label_midpoint = d2_route_midpoint(&curve_route);
            let segments = d2_edge_segments(
                &route,
                src_arrow,
                dst_arrow,
                edge_stroke_width,
                src_shape_stroke,
                dst_shape_stroke,
            );
            if segments.is_empty() {
                return EdgeRouteOutcome::SkipEdge;
            }
            let mut marker_map = BTreeMap::new();
            if !src_arrowhead.is_none() {
                marker_map.insert(
                    "start".to_string(),
                    d2_marker_attr(false, src_arrowhead, stroke, edge_stroke_width, None),
                );
            }
            if !dst_arrowhead.is_none() {
                marker_map.insert(
                    "end".to_string(),
                    d2_marker_attr(true, dst_arrowhead, stroke, edge_stroke_width, None),
                );
            }
            let segments = d2_round_segments(&segments);
            let path_id = format!("edge-path:{}", edge_id);
            let bidirectional_animated = edge_animated
                && ((src_arrowhead.is_none() && dst_arrowhead.is_none())
                    || (!src_arrowhead.is_none() && !dst_arrowhead.is_none()));
            let mut split_written = false;
            if bidirectional_animated
                && let Some((path1, path2)) = d2_split_segments(&segments, 0.5)
            {
                let path2_id = format!("edge-path:{}:1", edge_id);
                let mut markers1 = marker_map.clone();
                markers1.remove("end");
                let mut markers2 = marker_map.clone();
                markers2.remove("start");
                let markers1 = (!markers1.is_empty()).then_some(Attr::Dict(markers1));
                let markers2 = (!markers2.is_empty()).then_some(Attr::Dict(markers2));
                builder.path_styled_marked(
                    path_id.clone(),
                    &path1,
                    stroke,
                    edge_stroke_width,
                    &edge_extra,
                    markers1,
                );
                builder.path_styled_marked(
                    path2_id.clone(),
                    &path2,
                    stroke,
                    edge_stroke_width,
                    &edge_extra,
                    markers2,
                );
                cutouts.push((path_id.clone(), Vec::new()));
                cutouts.push((path2_id.clone(), Vec::new()));
                last_ids = vec![path_id.clone(), path2_id];
                split_written = true;
            }
            if !split_written {
                builder.path_styled_marked(
                    path_id.clone(),
                    &segments,
                    stroke,
                    edge_stroke_width,
                    &edge_extra,
                    (!marker_map.is_empty()).then_some(Attr::Dict(marker_map)),
                );
                cutouts.push((path_id.clone(), Vec::new()));
                last_ids = vec![path_id.clone()];
            }
            if let Some(props) = edge_props {
                let font_size = theme.font_size;
                let family = theme.font_family;
                for (key, is_dst) in [
                    ("source-arrowhead.label", false),
                    ("target-arrowhead.label", true),
                ] {
                    let Some(label) = attr_str_opt_from(props, key).filter(|l| !l.is_empty())
                    else {
                        continue;
                    };
                    let (lw, lh) =
                        d2_label_size(label, family, font_size, false, true);
                    let arrow = if is_dst {
                        dst_arrowhead
                    } else {
                        src_arrowhead
                    };
                    let arrow_size = if matches!(arrow, D2Arrowhead::None) {
                        0.0
                    } else {
                        arrow.dimensions(edge_stroke_width).1
                    };
                    let Some((tl_x, tl_y)) = d2_arrowhead_label_top_left(
                        &route,
                        is_dst,
                        lw,
                        lh,
                        edge_stroke_width,
                        arrow_size,
                    ) else {
                        continue;
                    };
                    let _ = builder.text_styled_italic(
                        format!(
                            "edge-{}:{}",
                            if is_dst { "dst-label" } else { "src-label" },
                            edge_id
                        ),
                        tl_x + lw / 2.0,
                        tl_y + font_size,
                        &[label.to_string()],
                        "middle",
                        font_size,
                        theme.text_color,
                        Some(family),
                        false,
                        true,
                    );
                }
            }
    EdgeRouteOutcome::Emitted {
        label_midpoint: d2_label_midpoint,
        last_path_ids: last_ids,
    }
}
