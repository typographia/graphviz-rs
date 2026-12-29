use crate::dialect_profile::{D2FontStyle, DialectTextMetrics};
use std::collections::BTreeMap;

const MARKDOWN_LINE_HEIGHT: f64 = 1.5;
const PADDING_LEFT_UL_OL_EM: f64 = 2.0;
const MARGIN_BOTTOM_UL: f64 = 16.0;
const MARGIN_TOP_LI_P: f64 = 16.0;
const MARGIN_TOP_LI_EM: f64 = 0.25;
const MARGIN_BOTTOM_P: f64 = 16.0;
const LINE_HEIGHT_H: f64 = 1.25;
const MARGIN_TOP_H: f64 = 24.0;
const MARGIN_BOTTOM_H: f64 = 16.0;
const PADDING_BOTTOM_H1_H2_EM: f64 = 0.3;
const BORDER_BOTTOM_H1_H2: f64 = 1.0;
const HEIGHT_HR_EM: f64 = 0.25;
const MARGIN_TOP_BOTTOM_HR: f64 = 24.0;
const PADDING_PRE: f64 = 16.0;
const MARGIN_BOTTOM_PRE: f64 = 16.0;
const LINE_HEIGHT_PRE: f64 = 1.45;
const FONT_SIZE_PRE_CODE_EM: f64 = 0.85;
const PADDING_TOP_BOTTOM_CODE_EM: f64 = 0.2;
const PADDING_LEFT_RIGHT_CODE_EM: f64 = 0.4;
const PADDING_LR_BLOCKQUOTE_EM: f64 = 1.0;
const MARGIN_BOTTOM_BLOCKQUOTE: f64 = 16.0;
const BORDER_LEFT_BLOCKQUOTE_EM: f64 = 0.25;

#[derive(Clone, Debug)]
pub(crate) enum MdNode {
    Text(String),
    Elem(&'static str, Vec<MdNode>),
}

struct MdMetrics<'a> {
    metrics: &'a DialectTextMetrics,
    mono_family: &'a str,
    line_height_factor: f64,
}

impl<'a> MdMetrics<'a> {
    fn measure_precise(
        &self,
        family: &str,
        size: i32,
        style: D2FontStyle,
        text: &str,
    ) -> (f64, f64) {
        self.metrics.measure_d2_precise_style(
            text,
            family,
            size,
            style,
            self.line_height_factor,
            true,
        )
    }

    fn space_width(&self, family: &str, size: i32, style: D2FontStyle) -> f64 {
        self.metrics.d2_space_width_style(family, size, style)
    }

    fn scale_unicode(
        &self,
        width: f64,
        family: &str,
        size: i32,
        style: D2FontStyle,
        text: &str,
    ) -> f64 {
        self.metrics
            .d2_scale_unicode_style(width, text, family, size, style, true)
    }
}

#[derive(Clone, Debug, Default)]
enum ExtraData {
    #[default]
    None,
    Row(Vec<f64>),
    Section(Vec<Vec<f64>>),
}

#[derive(Clone, Debug, Default)]
struct BlockAttrs {
    width: f64,
    height: f64,
    margin_top: f64,
    margin_bottom: f64,
    extra_data: ExtraData,
}

impl BlockAttrs {
    fn is_not_empty(&self) -> bool {
        self.width != 0.0
            || self.height != 0.0
            || self.margin_top != 0.0
            || self.margin_bottom != 0.0
            || !matches!(self.extra_data, ExtraData::None)
    }
}

pub(crate) fn measure_markdown(
    metrics: &DialectTextMetrics,
    text: &str,
    font_family: &str,
    mono_font_family: &str,
    font_size: i32,
) -> (i32, i32) {
    let lines: Vec<String> = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::to_string)
        .collect();
    let (clean_lines, refs) = collect_definitions(&lines);
    let nodes = parse_blocks(&clean_lines, &refs);
    let root = MdNode::Elem("body", nodes);
    let md_metrics = MdMetrics {
        metrics,
        mono_family: mono_font_family,
        line_height_factor: MARKDOWN_LINE_HEIGHT,
    };
    let attrs = measure_node(
        &md_metrics,
        &root,
        &[],
        0,
        &[],
        Some(font_family),
        Some(mono_font_family),
        font_size,
        D2FontStyle::Regular,
    );
    (attrs.width.ceil() as i32, attrs.height.ceil() as i32)
}

fn trim_markdown_text_node(s: &str) -> &str {
    s.trim_matches(|c| matches!(c, '\n' | '\t' | '\u{0008}'))
}

fn is_empty_md_node(node: &MdNode) -> bool {
    match node {
        MdNode::Text(t) => t.trim().is_empty(),
        _ => false,
    }
}

fn trim_markdown_text(s: &str) -> &str {
    trim_markdown_text_node(s)
}

fn is_block_element(tag: &str) -> bool {
    matches!(
        tag,
        "blockquote"
            | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "li"
            | "ol"
            | "p"
            | "pre"
            | "ul"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "td"
            | "th"
    )
}

fn has_prev_sibling(children: &[MdNode], idx: usize) -> bool {
    children[..idx].iter().rev().any(|n| !is_empty_md_node(n))
}

fn has_next_sibling(children: &[MdNode], idx: usize) -> bool {
    children[idx + 1..].iter().any(|n| !is_empty_md_node(n))
}

fn first_nonempty_index(children: &[MdNode]) -> Option<usize> {
    children.iter().position(|n| !is_empty_md_node(n))
}

fn last_nonempty_index(children: &[MdNode]) -> Option<usize> {
    children.iter().rposition(|n| !is_empty_md_node(n))
}

fn merge_column_widths(mut existing: Vec<f64>, new_rows: &[Vec<f64>]) -> Vec<f64> {
    for row_widths in new_rows {
        for (i, width) in row_widths.iter().enumerate() {
            if i >= existing.len() {
                existing.push(*width);
            } else {
                existing[i] = existing[i].max(*width);
            }
        }
    }
    existing
}

fn header_font_size(base: i32, tag: &str) -> i32 {
    let factor = match tag {
        "h1" => 2.0,
        "h2" => 1.5,
        "h3" => 1.25,
        "h4" => 1.0,
        "h5" => 0.875,
        "h6" => 0.85,
        _ => 1.0,
    };
    (factor * f64::from(base)) as i32
}

#[allow(clippy::too_many_arguments)]
fn measure_node(
    md: &MdMetrics<'_>,
    node: &MdNode,
    ancestors: &[&'static str],
    sibling_index: usize,
    siblings: &[MdNode],
    font_family: Option<&str>,
    mono_font_family: Option<&str>,
    font_size: i32,
    font_style: D2FontStyle,
) -> BlockAttrs {
    let default_family = font_family.unwrap_or("Source Sans Pro");
    let parent_element_type = ancestors.last().copied();
    match node {
        MdNode::Text(raw) => {
            if trim_markdown_text(raw).is_empty() {
                return BlockAttrs::default();
            }
            let is_code = matches!(parent_element_type, Some("pre" | "code"));
            let mut text = raw.clone();
            let mut space_widths = 0.0;
            if !is_code {
                let space_width = md.space_width(default_family, font_size, font_style);
                text = text.replace(['\n', '\t'], " ");
                if text.starts_with(' ') {
                    text.remove(0);
                    if has_prev_sibling(siblings, sibling_index) {
                        space_widths += space_width;
                    }
                }
                if text.ends_with(' ') {
                    text.pop();
                    if has_next_sibling(siblings, sibling_index) {
                        space_widths += space_width;
                    }
                }
            }
            if parent_element_type == Some("pre") {
                let original = md.line_height_factor;
                let local = MdMetrics {
                    metrics: md.metrics,
                    mono_family: md.mono_family,
                    line_height_factor: LINE_HEIGHT_PRE,
                };
                let (mut w, mut h) =
                    local.measure_precise(default_family, font_size, font_style, &text);
                let _ = original;
                w *= FONT_SIZE_PRE_CODE_EM;
                h *= FONT_SIZE_PRE_CODE_EM;
                return BlockAttrs {
                    width: w + space_widths,
                    height: h,
                    ..Default::default()
                };
            }
            let (mut w, h) = md.measure_precise(default_family, font_size, font_style, &text);
            if is_code {
                w *= FONT_SIZE_PRE_CODE_EM;
                return BlockAttrs {
                    width: w + space_widths,
                    height: h * FONT_SIZE_PRE_CODE_EM,
                    ..Default::default()
                };
            }
            w = md.scale_unicode(w, default_family, font_size, font_style, &text);
            BlockAttrs {
                width: w + space_widths,
                height: h,
                ..Default::default()
            }
        }
        MdNode::Elem(tag, children) => {
            let mut family = default_family;
            let mono = mono_font_family;
            let mut size = font_size;
            let mut style = font_style;
            let mut is_code = false;
            match *tag {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    size = header_font_size(size, tag);
                    style = D2FontStyle::Semibold;
                }
                "em" => {
                    style = D2FontStyle::Italic;
                }
                "b" | "strong" => {
                    style = D2FontStyle::Bold;
                }
                "pre" | "code" => {
                    family = mono.unwrap_or("Source Code Pro");
                    style = D2FontStyle::Regular;
                    is_code = true;
                }
                _ => {}
            }
            let original_lh = md.line_height_factor;
            let mut local_lh = original_lh;
            if matches!(*tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
                local_lh = LINE_HEIGHT_H;
            }
            let md_local = MdMetrics {
                metrics: md.metrics,
                mono_family: md.mono_family,
                line_height_factor: local_lh,
            };
            let line_height_px = f64::from(size) * local_lh;
            let mut block = BlockAttrs::default();
            let first_idx = first_nonempty_index(children);
            let last_idx = last_nonempty_index(children);
            if !children.is_empty() {
                let mut blocks: Vec<BlockAttrs> = Vec::new();
                let mut inline_block: Option<BlockAttrs> = None;
                let end_inline =
                    |blocks: &mut Vec<BlockAttrs>, inline_block: &mut Option<BlockAttrs>| {
                        if let Some(mut b) = inline_block.take() {
                            if !is_code && b.height > 0.0 && b.height < line_height_px {
                                b.height = line_height_px;
                            }
                            blocks.push(b);
                        }
                    };
                let mut child_ancestors: Vec<&'static str> = ancestors.to_vec();
                child_ancestors.push(tag);
                for (ci, child) in children.iter().enumerate() {
                    let child_block = measure_node(
                        &md_local,
                        child,
                        &child_ancestors,
                        ci,
                        children,
                        Some(family),
                        mono,
                        size,
                        style,
                    );
                    if let MdNode::Elem(child_tag, _) = child {
                        if is_block_element(child_tag) {
                            end_inline(&mut blocks, &mut inline_block);
                            let mut new_block = BlockAttrs {
                                width: child_block.width,
                                height: child_block.height,
                                ..Default::default()
                            };
                            new_block.margin_top = if first_idx == Some(ci) && *tag == "blockquote"
                            {
                                0.0
                            } else {
                                child_block.margin_top
                            };
                            new_block.margin_bottom =
                                if last_idx == Some(ci) && *tag == "blockquote" {
                                    0.0
                                } else {
                                    child_block.margin_bottom
                                };
                            blocks.push(new_block);
                        } else if *child_tag == "br" {
                            if inline_block.is_some() {
                                end_inline(&mut blocks, &mut inline_block);
                            } else {
                                block.height += line_height_px;
                            }
                        } else if child_block.is_not_empty() {
                            if let Some(inline) = inline_block.as_mut() {
                                inline.width += child_block.width;
                                inline.height = inline.height.max(child_block.height);
                                inline.margin_top = inline.margin_top.max(child_block.margin_top);
                                inline.margin_bottom =
                                    inline.margin_bottom.max(child_block.margin_bottom);
                            } else {
                                inline_block = Some(child_block);
                            }
                        }
                    } else if child_block.is_not_empty() {
                        if let Some(inline) = inline_block.as_mut() {
                            inline.width += child_block.width;
                            inline.height = inline.height.max(child_block.height);
                            inline.margin_top = inline.margin_top.max(child_block.margin_top);
                            inline.margin_bottom =
                                inline.margin_bottom.max(child_block.margin_bottom);
                        } else {
                            inline_block = Some(child_block);
                        }
                    }
                }
                if inline_block.is_some() {
                    end_inline(&mut blocks, &mut inline_block);
                }
                let mut prev_margin_bottom = 0.0;
                for (bi, b) in blocks.iter().enumerate() {
                    if bi == 0 {
                        block.margin_top = block.margin_top.max(b.margin_top);
                    } else {
                        let margin_diff = b.margin_top - prev_margin_bottom;
                        if margin_diff > 0.0 {
                            block.height += margin_diff;
                        }
                    }
                    if bi == blocks.len() - 1 {
                        block.margin_bottom = block.margin_bottom.max(b.margin_bottom);
                    } else {
                        block.height += b.margin_bottom;
                        prev_margin_bottom = b.margin_bottom;
                    }
                    block.height += b.height;
                    block.width = block.width.max(b.width);
                }
            }
            match *tag {
                "blockquote" => {
                    block.width += (2.0 * PADDING_LR_BLOCKQUOTE_EM + BORDER_LEFT_BLOCKQUOTE_EM)
                        * f64::from(size);
                    block.margin_bottom = block.margin_bottom.max(MARGIN_BOTTOM_BLOCKQUOTE);
                }
                "p" => {
                    if parent_element_type == Some("li") {
                        block.margin_top = block.margin_top.max(MARGIN_TOP_LI_P);
                    }
                    block.margin_bottom = block.margin_bottom.max(MARGIN_BOTTOM_P);
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    block.margin_top = block.margin_top.max(MARGIN_TOP_H);
                    block.margin_bottom = block.margin_bottom.max(MARGIN_BOTTOM_H);
                    if matches!(*tag, "h1" | "h2") {
                        block.height +=
                            PADDING_BOTTOM_H1_H2_EM * f64::from(size) + BORDER_BOTTOM_H1_H2;
                    }
                }
                "li" => {
                    block.width += PADDING_LEFT_UL_OL_EM * f64::from(size);
                    if has_prev_sibling(siblings, sibling_index) {
                        block.margin_top = block.margin_top.max(MARGIN_TOP_LI_EM * f64::from(size));
                    }
                }
                "ol" | "ul" => {
                    if ancestors.contains(&"ul") || ancestors.contains(&"ol") {
                        block.margin_top = 0.0;
                        block.margin_bottom = 0.0;
                    } else {
                        block.margin_bottom = block.margin_bottom.max(MARGIN_BOTTOM_UL);
                    }
                }
                "pre" => {
                    block.width += 2.0 * PADDING_PRE;
                    block.height += 2.0 * PADDING_PRE;
                    block.margin_bottom = block.margin_bottom.max(MARGIN_BOTTOM_PRE);
                }
                "code" if parent_element_type != Some("pre") => {
                    block.width += 2.0 * PADDING_LEFT_RIGHT_CODE_EM * f64::from(size);
                    block.height += 2.0 * PADDING_TOP_BOTTOM_CODE_EM * f64::from(size);
                }
                "hr" => {
                    block.height += HEIGHT_HR_EM * f64::from(size);
                    block.margin_top = block.margin_top.max(MARGIN_TOP_BOTTOM_HR);
                    block.margin_bottom = block.margin_bottom.max(MARGIN_TOP_BOTTOM_HR);
                }
                "table" => {
                    let mut column_widths: Vec<f64> = Vec::new();
                    let mut table_height = 0.0;
                    let table_border = 1.0;
                    let mut child_ancestors: Vec<&'static str> = ancestors.to_vec();
                    child_ancestors.push(tag);
                    for (ci, child) in children.iter().enumerate() {
                        if let MdNode::Elem(child_tag, _) = child {
                            if matches!(*child_tag, "tbody" | "thead" | "tfoot") {
                                let child_attrs = measure_node(
                                    &md_local,
                                    child,
                                    &child_ancestors,
                                    ci,
                                    children,
                                    Some(family),
                                    mono,
                                    size,
                                    style,
                                );
                                table_height += child_attrs.height;
                                if let ExtraData::Section(ref widths) = child_attrs.extra_data {
                                    column_widths = merge_column_widths(column_widths, widths);
                                }
                            } else if *child_tag == "tr" {
                                let row_attrs = measure_node(
                                    &md_local,
                                    child,
                                    &child_ancestors,
                                    ci,
                                    children,
                                    Some(family),
                                    mono,
                                    size,
                                    style,
                                );
                                table_height += row_attrs.height;
                                if let ExtraData::Row(ref widths) = row_attrs.extra_data {
                                    column_widths = merge_column_widths(
                                        column_widths,
                                        std::slice::from_ref(widths),
                                    );
                                }
                            }
                        }
                    }
                    let mut table_width = 0.0;
                    if !column_widths.is_empty() {
                        for col_width in &column_widths {
                            table_width += *col_width;
                        }
                        table_width += (column_widths.len() as f64 + 1.0) * table_border;
                    }
                    table_height += 2.0 * table_border;
                    block.width = table_width;
                    block.height = table_height;
                }
                "thead" | "tbody" | "tfoot" => {
                    let mut section_width: f64 = 0.0;
                    let mut section_height = 0.0;
                    let mut section_column_widths: Vec<Vec<f64>> = Vec::new();
                    let mut child_ancestors: Vec<&'static str> = ancestors.to_vec();
                    child_ancestors.push(tag);
                    for (ci, child) in children.iter().enumerate() {
                        if let MdNode::Elem(child_tag, _) = child {
                            if *child_tag == "tr" {
                                let child_attrs = measure_node(
                                    &md_local,
                                    child,
                                    &child_ancestors,
                                    ci,
                                    children,
                                    Some(family),
                                    mono,
                                    size,
                                    style,
                                );
                                section_height += child_attrs.height;
                                section_width = section_width.max(child_attrs.width);
                                if let ExtraData::Row(widths) = child_attrs.extra_data {
                                    section_column_widths.push(widths);
                                }
                            }
                        }
                    }
                    block.width = section_width;
                    block.height = section_height;
                    block.extra_data = ExtraData::Section(section_column_widths);
                }
                "td" | "th" => {
                    let cell_style = if *tag == "th" {
                        D2FontStyle::Semibold
                    } else {
                        style
                    };
                    let mut cell_content_width: f64 = 0.0;
                    let mut cell_content_height: f64 = 0.0;
                    let mut child_ancestors: Vec<&'static str> = ancestors.to_vec();
                    child_ancestors.push(tag);
                    for (ci, child) in children.iter().enumerate() {
                        let child_attrs = measure_node(
                            &md_local,
                            child,
                            &child_ancestors,
                            ci,
                            children,
                            Some(family),
                            mono,
                            size,
                            cell_style,
                        );
                        cell_content_width = cell_content_width.max(child_attrs.width);
                        cell_content_height += child_attrs.height;
                    }
                    block.width = cell_content_width;
                    block.height = cell_content_height;
                }
                "tr" => {
                    let mut row_width = 0.0;
                    let mut cell_widths: Vec<f64> = Vec::new();
                    let cell_border = 1.0;
                    let row_border = 1.0;
                    let mut max_cell_height: f64 = 0.0;
                    let mut cell_count = 0usize;
                    let in_header = ancestors.contains(&"thead");
                    let row_style = if in_header {
                        D2FontStyle::Semibold
                    } else {
                        style
                    };
                    let mut child_ancestors: Vec<&'static str> = ancestors.to_vec();
                    child_ancestors.push(tag);
                    for (ci, child) in children.iter().enumerate() {
                        if let MdNode::Elem(child_tag, _) = child {
                            if matches!(*child_tag, "td" | "th") {
                                cell_count += 1;
                                let child_style = if *child_tag == "th" {
                                    D2FontStyle::Semibold
                                } else {
                                    row_style
                                };
                                let child_attrs = measure_node(
                                    &md_local,
                                    child,
                                    &child_ancestors,
                                    ci,
                                    children,
                                    Some(family),
                                    mono,
                                    size,
                                    child_style,
                                );
                                let cell_width = child_attrs.width + 13.0 * 2.0;
                                let cell_height = child_attrs.height + 6.0 * 2.0;
                                cell_widths.push(cell_width);
                                max_cell_height = max_cell_height.max(cell_height);
                            }
                        }
                    }
                    if cell_count > 0 {
                        for width in &cell_widths {
                            row_width += *width;
                        }
                        row_width += (cell_count as f64 + 1.0) * cell_border;
                    }
                    block.width = row_width;
                    block.height = max_cell_height + row_border;
                    block.extra_data = ExtraData::Row(cell_widths);
                }
                _ => {}
            }
            if block.height > 0.0 && block.height < line_height_px {
                block.height = line_height_px;
            }
            block
        }
    }
}

fn leading_cols(line: &str) -> (usize, usize) {
    let mut cols = 0usize;
    let mut bytes = 0usize;
    for ch in line.chars() {
        if ch == ' ' {
            cols += 1;
            bytes += 1;
        } else if ch == '\t' {
            cols += 4 - (cols % 4);
            bytes += 1;
        } else {
            break;
        }
    }
    (cols, bytes)
}

fn strip_cols(line: &str, want: usize) -> String {
    if want == 0 {
        return line.to_string();
    }
    let mut cols = 0usize;
    for (idx, ch) in line.char_indices() {
        if cols >= want {
            return line[idx..].to_string();
        }
        if ch == ' ' {
            cols += 1;
        } else if ch == '\t' {
            let next = cols + (4 - cols % 4);
            if next > want {
                let pad = next - want;
                return format!("{}{}", " ".repeat(pad), &line[idx + 1..]);
            }
            cols = next;
        } else {
            return line[idx..].to_string();
        }
    }
    String::new()
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

fn normalize_ref_label(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn parse_definition_line(line: &str) -> Option<(String, String)> {
    let (cols, bytes) = leading_cols(line);
    if cols > 3 {
        return None;
    }
    let rest = &line[bytes..];
    if !rest.starts_with('[') {
        return None;
    }
    let close = rest.find("]:")?;
    let label = &rest[1..close];
    if label.trim().is_empty() {
        return None;
    }
    let target = rest[close + 2..].trim();
    if target.is_empty() {
        return None;
    }
    Some((normalize_ref_label(label), target.to_string()))
}

fn collect_definitions(lines: &[String]) -> (Vec<String>, BTreeMap<String, String>) {
    let mut out = Vec::new();
    let mut refs = BTreeMap::new();
    let mut fence: Option<(char, usize)> = None;
    for line in lines {
        let (cols, bytes) = leading_cols(line);
        let rest = if cols <= 3 {
            &line[bytes..]
        } else {
            line.as_str()
        };
        if let Some((ch, len)) = fence {
            out.push(line.clone());
            if cols <= 3 {
                let run = rest.chars().take_while(|c| *c == ch).count();
                if run >= len && rest[run..].trim().is_empty() {
                    fence = None;
                }
            }
            continue;
        }
        if cols <= 3 {
            if let Some((ch, len)) = fence_start(rest) {
                fence = Some((ch, len));
                out.push(line.clone());
                continue;
            }
        }
        if let Some((label, target)) = parse_definition_line(line) {
            refs.entry(label).or_insert(target);
            continue;
        }
        out.push(line.clone());
    }
    (out, refs)
}

fn fence_start(rest: &str) -> Option<(char, usize)> {
    let first = rest.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let len = rest.chars().take_while(|c| *c == first).count();
    if len < 3 {
        return None;
    }
    if first == '`' && rest[len..].contains('`') {
        return None;
    }
    Some((first, len))
}

fn atx_heading(rest: &str) -> Option<(usize, &'static str, String)> {
    let level = rest.chars().take_while(|c| *c == '#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let after = &rest[level..];
    if !after.is_empty() && !after.starts_with(' ') && !after.starts_with('\t') {
        return None;
    }
    let mut content = after.trim().to_string();
    if content.ends_with('#') {
        let trimmed_hashes = content.trim_end_matches('#');
        if trimmed_hashes.is_empty()
            || trimmed_hashes.ends_with(' ')
            || trimmed_hashes.ends_with('\t')
        {
            content = trimmed_hashes.trim_end().to_string();
        }
    }
    let tag: &'static str = match level {
        1 => "h1",
        2 => "h2",
        3 => "h3",
        4 => "h4",
        5 => "h5",
        _ => "h6",
    };
    Some((level, tag, content))
}

fn is_thematic_break(rest: &str) -> bool {
    let mut marker: Option<char> = None;
    let mut count = 0usize;
    for ch in rest.chars() {
        if ch == ' ' || ch == '\t' {
            continue;
        }
        if ch == '-' || ch == '*' || ch == '_' {
            match marker {
                Some(m) if m != ch => return false,
                None => marker = Some(ch),
                _ => {}
            }
            count += 1;
        } else {
            return false;
        }
    }
    count >= 3
}

#[derive(Clone, Debug)]
struct ListMarker {
    ordered: bool,
    bullet: char,
    content_indent: usize,
    content: String,
}

impl ListMarker {
    fn kind(&self) -> (bool, char) {
        (self.ordered, self.bullet)
    }
}

fn parse_list_marker(line: &str) -> Option<ListMarker> {
    let (cols, bytes) = leading_cols(line);
    let rest = &line[bytes..];
    let mut chars = rest.char_indices().peekable();
    let first = chars.peek()?.1;
    let ordered;
    let bullet;
    let marker_len;
    if matches!(first, '-' | '+' | '*') {
        ordered = false;
        bullet = first;
        marker_len = 1;
    } else if first.is_ascii_digit() {
        let mut n = 0usize;
        let mut end_idx = 0usize;
        for (idx, ch) in rest.char_indices() {
            if ch.is_ascii_digit() && n < 9 {
                n += 1;
                end_idx = idx + ch.len_utf8();
            } else {
                break;
            }
        }
        if n == 0 || end_idx >= rest.len() {
            return None;
        }
        let delim = rest[end_idx..].chars().next()?;
        if delim != '.' && delim != ')' {
            return None;
        }
        ordered = true;
        bullet = delim;
        marker_len = n + 1;
    } else {
        return None;
    }
    let after_marker = &rest[marker_len..];
    let first_ws = after_marker.chars().next()?;
    if first_ws != ' ' && first_ws != '\t' {
        return None;
    }
    let mut space_cols = 0usize;
    let mut bytes_after = 0usize;
    for ch in after_marker.chars() {
        if ch == ' ' {
            space_cols += 1;
            bytes_after += 1;
        } else if ch == '\t' {
            space_cols += 4 - ((cols + marker_len + space_cols) % 4);
            bytes_after += 1;
        } else {
            break;
        }
    }
    let content_start = bytes + marker_len + bytes_after;
    let content = line[content_start..].to_string();
    Some(ListMarker {
        ordered,
        bullet,
        content_indent: cols + marker_len + space_cols,
        content,
    })
}

fn parse_blocks(lines: &[String], refs: &BTreeMap<String, String>) -> Vec<MdNode> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let line = &lines[i];
        if is_blank(line) {
            i += 1;
            continue;
        }
        let (cols, bytes) = leading_cols(line);
        let rest = if cols <= 3 {
            &line[bytes..]
        } else {
            line.as_str()
        };
        if cols <= 3 {
            if let Some((ch, len)) = fence_start(rest) {
                let mut content_lines: Vec<String> = Vec::new();
                let mut j = i + 1;
                while j < lines.len() {
                    let (c, b) = leading_cols(&lines[j]);
                    if c <= 3 {
                        let r = &lines[j][b..];
                        let run = r.chars().take_while(|x| *x == ch).count();
                        if run >= len && r[run..].trim().is_empty() {
                            j += 1;
                            break;
                        }
                    }
                    content_lines.push(strip_cols(&lines[j], cols));
                    j += 1;
                }
                let mut content = content_lines.join("\n");
                if !content_lines.is_empty() {
                    content.push('\n');
                }
                out.push(MdNode::Elem(
                    "pre",
                    vec![MdNode::Elem("code", vec![MdNode::Text(content)])],
                ));
                i = j;
                continue;
            }
            if let Some((_, tag, content)) = atx_heading(rest) {
                let children = parse_inline(&content, refs);
                out.push(MdNode::Elem(tag, children));
                i += 1;
                continue;
            }
            if is_thematic_break(rest) {
                out.push(MdNode::Elem("hr", Vec::new()));
                i += 1;
                continue;
            }
            if rest.starts_with('>') {
                let mut quote_lines = Vec::new();
                let mut j = i;
                while j < lines.len() {
                    let (c, b) = leading_cols(&lines[j]);
                    if c <= 3 && lines[j][b..].starts_with('>') {
                        let after = &lines[j][b + 1..];
                        let content = after.strip_prefix(' ').unwrap_or(after);
                        quote_lines.push(content.to_string());
                        j += 1;
                    } else {
                        break;
                    }
                }
                let inner = parse_blocks(&quote_lines, refs);
                out.push(MdNode::Elem("blockquote", inner));
                i = j;
                continue;
            }
            if let Some(marker) = parse_list_marker(line) {
                if cols <= 3 {
                    let (node, next) = parse_list(lines, i, refs, cols, marker.kind());
                    out.push(node);
                    i = next;
                    continue;
                }
            }
            if table_start(lines, i) {
                let (node, next) = parse_table(lines, i, refs);
                out.push(node);
                i = next;
                continue;
            }
        }
        if cols >= 4 {
            let mut code_lines = Vec::new();
            let mut j = i;
            while j < lines.len() {
                if lines[j].trim().is_empty() {
                    code_lines.push(String::new());
                    j += 1;
                    continue;
                }
                let (c, _) = leading_cols(&lines[j]);
                if c >= 4 {
                    code_lines.push(strip_cols(&lines[j], 4));
                    j += 1;
                } else {
                    break;
                }
            }
            while code_lines.last().is_some_and(|l| l.trim().is_empty()) {
                code_lines.pop();
            }
            let mut content = code_lines.join("\n");
            if !content.is_empty() {
                content.push('\n');
            }
            out.push(MdNode::Elem(
                "pre",
                vec![MdNode::Elem("code", vec![MdNode::Text(content)])],
            ));
            i = j;
            continue;
        }
        let mut para_lines = Vec::new();
        let mut j = i;
        while j < lines.len() {
            let l = &lines[j];
            if is_blank(l) {
                break;
            }
            if j > i {
                let (c, b) = leading_cols(l);
                if c <= 3 {
                    let r = &l[b..];
                    let interrupt = fence_start(r).is_some()
                        || atx_heading(r).is_some()
                        || is_thematic_break(r)
                        || r.starts_with('>')
                        || parse_list_marker(l).is_some()
                        || table_start(lines, j);
                    if interrupt {
                        break;
                    }
                }
            }
            let (c, _) = leading_cols(l);
            para_lines.push(strip_cols(l, c.min(3)));
            j += 1;
        }
        if para_lines.is_empty() {
            i += 1;
            continue;
        }
        let joined = para_lines.join("\n");
        out.push(MdNode::Elem("p", parse_inline(&joined, refs)));
        i = j;
    }
    out
}

fn parse_list(
    lines: &[String],
    start: usize,
    refs: &BTreeMap<String, String>,
    base_indent: usize,
    kind: (bool, char),
) -> (MdNode, usize) {
    let mut raw_items: Vec<Vec<String>> = Vec::new();
    let mut loose = false;
    let mut i = start;
    while i < lines.len() {
        let Some(first_marker) = parse_list_marker(&lines[i]) else {
            break;
        };
        let (cols, _) = leading_cols(&lines[i]);
        if cols != base_indent || first_marker.kind() != kind {
            break;
        }
        let content_indent = first_marker.content_indent;
        let mut item_lines: Vec<String> = vec![first_marker.content];
        let mut j = i + 1;
        let mut pending_blanks = 0usize;
        let mut internal_blank = false;
        while j < lines.len() {
            let line = &lines[j];
            if is_blank(line) {
                pending_blanks += 1;
                item_lines.push(String::new());
                j += 1;
                continue;
            }
            let (c, b) = leading_cols(line);
            if c == base_indent
                && let Some(m) = parse_list_marker(line)
                && m.kind() == kind
            {
                if pending_blanks > 0 {
                    loose = true;
                }
                break;
            }
            if c >= content_indent {
                if pending_blanks > 0 {
                    internal_blank = true;
                }
                pending_blanks = 0;
                item_lines.push(strip_cols(line, content_indent));
                j += 1;
                continue;
            }
            if pending_blanks == 0 {
                let rest = &line[b..];
                let starts_block = fence_start(rest).is_some()
                    || atx_heading(rest).is_some()
                    || is_thematic_break(rest)
                    || rest.starts_with('>')
                    || parse_list_marker(line).is_some()
                    || table_start(lines, j);
                if !starts_block {
                    item_lines.push(strip_cols(line, c.min(3)));
                    j += 1;
                    continue;
                }
            }
            break;
        }
        while item_lines.last().is_some_and(|l| l.trim().is_empty()) {
            item_lines.pop();
        }
        if item_lines.iter().any(|l| l.trim().is_empty()) {
            internal_blank = true;
        }
        if internal_blank {
            loose = true;
        }
        raw_items.push(item_lines);
        i = j;
    }
    let mut items: Vec<MdNode> = Vec::new();
    for item_lines in raw_items {
        let mut children = parse_blocks(&item_lines, refs);
        if !loose {
            let mut unwrapped = Vec::new();
            for child in children {
                if let MdNode::Elem("p", inline) = child {
                    unwrapped.extend(inline);
                } else {
                    unwrapped.push(child);
                }
            }
            children = unwrapped;
        }
        items.push(MdNode::Elem("li", children));
    }
    let tag = if kind.0 { "ol" } else { "ul" };
    (MdNode::Elem(tag, items), i)
}

fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let trimmed = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix('|').unwrap_or(trimmed);
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    let mut code = false;
    for ch in trimmed.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            cur.push(ch);
            continue;
        }
        if ch == '`' {
            code = !code;
            cur.push(ch);
            continue;
        }
        if ch == '|' && !code {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

fn is_table_delimiter(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('-') {
        return false;
    }
    let cells = split_table_row(trimmed);
    if cells.is_empty() {
        return false;
    }
    cells.iter().all(|cell| {
        let c = cell.trim();
        if c.is_empty() {
            return false;
        }
        let c = c.strip_prefix(':').unwrap_or(c);
        let c = c.strip_suffix(':').unwrap_or(c);
        !c.is_empty() && c.chars().all(|ch| ch == '-')
    })
}

fn table_start(lines: &[String], i: usize) -> bool {
    if i + 1 >= lines.len() {
        return false;
    }
    let header = lines[i].trim();
    if !header.contains('|') {
        return false;
    }
    is_table_delimiter(&lines[i + 1])
}

fn parse_table(lines: &[String], start: usize, refs: &BTreeMap<String, String>) -> (MdNode, usize) {
    let header_cells = split_table_row(&lines[start]);
    let delim_cells = split_table_row(&lines[start + 1]);
    let ncols = header_cells.len().max(delim_cells.len());
    let mut head_cells = Vec::new();
    for idx in 0..ncols {
        let cell = header_cells.get(idx).cloned().unwrap_or_default();
        head_cells.push(MdNode::Elem("th", parse_inline(&cell, refs)));
    }
    let head_row = MdNode::Elem("tr", head_cells);
    let thead = MdNode::Elem("thead", vec![head_row]);
    let mut body_rows = Vec::new();
    let mut i = start + 2;
    while i < lines.len() {
        let line = &lines[i];
        if is_blank(line) || !line.contains('|') {
            break;
        }
        let cells = split_table_row(line);
        let mut row_cells = Vec::new();
        for idx in 0..ncols {
            let cell = cells.get(idx).cloned().unwrap_or_default();
            row_cells.push(MdNode::Elem("td", parse_inline(&cell, refs)));
        }
        body_rows.push(MdNode::Elem("tr", row_cells));
        i += 1;
    }
    let mut children = vec![thead];
    if !body_rows.is_empty() {
        children.push(MdNode::Elem("tbody", body_rows));
    }
    (MdNode::Elem("table", children), i)
}

fn push_text(out: &mut Vec<MdNode>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(MdNode::Text(existing)) = out.last_mut() {
        existing.push_str(text);
    } else {
        out.push(MdNode::Text(text.to_string()));
    }
}

fn trim_trailing_output_spaces(out: &mut Vec<MdNode>) {
    if let Some(MdNode::Text(existing)) = out.last_mut() {
        while existing.ends_with(' ') || existing.ends_with('\t') {
            existing.pop();
        }
        if existing.is_empty() {
            out.pop();
        }
    }
}

fn parse_inline(text: &str, refs: &BTreeMap<String, String>) -> Vec<MdNode> {
    let chars: Vec<char> = text.chars().collect();
    parse_inline_chars(&chars, refs)
}

fn parse_inline_chars(chars: &[char], refs: &BTreeMap<String, String>) -> Vec<MdNode> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        match ch {
            '\\' => {
                if i + 1 < chars.len() && chars[i + 1] == '\n' {
                    out.push(MdNode::Elem("br", Vec::new()));
                    push_text(&mut out, "\n");
                    i += 2;
                    while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                        i += 1;
                    }
                } else if i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
                    push_text(&mut out, &chars[i + 1].to_string());
                    i += 2;
                } else {
                    push_text(&mut out, "\\");
                    i += 1;
                }
            }
            '\n' => {
                let mut trailing_spaces = 0usize;
                let mut k = i;
                while k > 0 && chars[k - 1] == ' ' {
                    trailing_spaces += 1;
                    k -= 1;
                }
                trim_trailing_output_spaces(&mut out);
                if trailing_spaces >= 2 {
                    out.push(MdNode::Elem("br", Vec::new()));
                }
                push_text(&mut out, "\n");
                i += 1;
                while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                    i += 1;
                }
            }
            '`' => {
                let mut n = 1usize;
                while i + n < chars.len() && chars[i + n] == '`' {
                    n += 1;
                }
                let mut j = i + n;
                let mut found = None;
                while j < chars.len() {
                    if chars[j] == '`' {
                        let mut run = 1usize;
                        while j + run < chars.len() && chars[j + run] == '`' {
                            run += 1;
                        }
                        if run == n {
                            found = Some(j);
                            break;
                        }
                        j += run;
                    } else {
                        j += 1;
                    }
                }
                if let Some(end) = found {
                    let content: String = chars[i + n..end].iter().collect();
                    let mut normalized = content.replace('\n', " ");
                    if normalized.starts_with(' ')
                        && normalized.ends_with(' ')
                        && normalized.chars().any(|c| c != ' ')
                    {
                        normalized = normalized[1..normalized.len() - 1].to_string();
                    }
                    out.push(MdNode::Elem("code", vec![MdNode::Text(normalized)]));
                    i = end + n;
                } else {
                    push_text(&mut out, &chars[i..i + n].iter().collect::<String>());
                    i += n;
                }
            }
            '<' => {
                if let Some(rel_end) = chars[i..].iter().position(|c| *c == '>') {
                    let end = i + rel_end;
                    let inner: String = chars[i + 1..end].iter().collect();
                    let lower = inner.trim().to_ascii_lowercase();
                    if lower == "br" || lower == "br/" || lower == "br /" {
                        out.push(MdNode::Elem("br", Vec::new()));
                        i = end + 1;
                        continue;
                    }
                    if inner.contains(':')
                        && !inner.contains(' ')
                        && inner
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_alphabetic())
                    {
                        out.push(MdNode::Elem("a", vec![MdNode::Text(inner)]));
                        i = end + 1;
                        continue;
                    }
                }
                push_text(&mut out, "<");
                i += 1;
            }
            '!' if i + 1 < chars.len() && chars[i + 1] == '[' => {
                if let Some((_, next)) = parse_link_at(chars, i + 1, refs, true) {
                    out.push(MdNode::Elem("img", Vec::new()));
                    i = next;
                } else {
                    push_text(&mut out, "!");
                    i += 1;
                }
            }
            '[' => {
                if let Some((text_nodes, next)) = parse_link_at(chars, i, refs, false) {
                    out.push(MdNode::Elem("a", text_nodes));
                    i = next;
                } else {
                    push_text(&mut out, "[");
                    i += 1;
                }
            }
            '*' | '_' => {
                let run = chars[i..].iter().take_while(|c| **c == ch).count();
                if run >= 2 {
                    if let Some(end) = find_delim_pair(chars, i, run.min(2), ch) {
                        let start_len = run.min(2);
                        let content = &chars[i + start_len..end];
                        let children = parse_inline_chars(content, refs);
                        let tag = "strong";
                        out.push(MdNode::Elem(tag, children));
                        i = end + start_len;
                        continue;
                    }
                }
                if run == 1 && can_open_emphasis(chars, i, ch) {
                    if let Some(end) = find_single_emphasis(chars, i, ch) {
                        let children = parse_inline_chars(&chars[i + 1..end], refs);
                        out.push(MdNode::Elem("em", children));
                        i = end + 1;
                        continue;
                    }
                }
                push_text(&mut out, &chars[i..i + run].iter().collect::<String>());
                i += run;
            }
            '~' if i + 1 < chars.len() && chars[i + 1] == '~' => {
                let mut found = None;
                let mut j = i + 2;
                while j + 1 < chars.len() {
                    if chars[j] == '~' && chars[j + 1] == '~' {
                        found = Some(j);
                        break;
                    }
                    j += 1;
                }
                if let Some(end) = found {
                    let children = parse_inline_chars(&chars[i + 2..end], refs);
                    out.push(MdNode::Elem("del", children));
                    i = end + 2;
                } else {
                    push_text(&mut out, "~~");
                    i += 2;
                }
            }
            '&' => {
                let rest: String = chars[i..].iter().take(10).collect();
                if let Some((decoded, len)) = decode_entity(&rest) {
                    push_text(&mut out, &decoded);
                    i += len;
                } else {
                    push_text(&mut out, "&");
                    i += 1;
                }
            }
            _ => {
                push_text(&mut out, &ch.to_string());
                i += 1;
            }
        }
    }
    out
}

fn can_open_emphasis(chars: &[char], i: usize, ch: char) -> bool {
    if i + 1 >= chars.len() || chars[i + 1].is_whitespace() {
        return false;
    }
    if ch == '_' {
        if i > 0 && chars[i - 1].is_alphanumeric() {
            return false;
        }
    }
    true
}

fn find_single_emphasis(chars: &[char], start: usize, ch: char) -> Option<usize> {
    let mut j = start + 1;
    while j < chars.len() {
        if chars[j] == '\\' {
            j += 2;
            continue;
        }
        if chars[j] == ch {
            if j > start + 1 && !chars[j - 1].is_whitespace() {
                if ch != '_' || j + 1 >= chars.len() || !chars[j + 1].is_alphanumeric() {
                    return Some(j);
                }
            }
        }
        j += 1;
    }
    None
}

fn find_delim_pair(chars: &[char], start: usize, run: usize, ch: char) -> Option<usize> {
    let mut j = start + run;
    while j + run <= chars.len() {
        if chars[j] == '\\' {
            j += 2;
            continue;
        }
        if j + run <= chars.len() && chars[j..j + run].iter().all(|c| *c == ch) {
            if j == start + run || !chars[j - 1].is_whitespace() {
                return Some(j);
            }
        }
        j += 1;
    }
    None
}

fn parse_link_at(
    chars: &[char],
    start: usize,
    refs: &BTreeMap<String, String>,
    image: bool,
) -> Option<(Vec<MdNode>, usize)> {
    if chars[start] != '[' {
        return None;
    }
    let mut depth = 0usize;
    let mut close = None;
    let mut j = start;
    while j < chars.len() {
        match chars[j] {
            '\\' => {
                j += 2;
                continue;
            }
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
            _ => {}
        }
        j += 1;
    }
    let close = close?;
    let text: String = chars[start + 1..close].iter().collect();
    let k = close + 1;
    if k < chars.len() && chars[k] == '(' {
        let mut par = 1usize;
        let mut m = k + 1;
        while m < chars.len() {
            match chars[m] {
                '\\' => {
                    m += 2;
                    continue;
                }
                '(' => par += 1,
                ')' => {
                    par -= 1;
                    if par == 0 {
                        break;
                    }
                }
                _ => {}
            }
            m += 1;
        }
        if par == 0 {
            let children = if image {
                Vec::new()
            } else {
                parse_inline_chars(&chars[start + 1..close], refs)
            };
            return Some((children, m + 1));
        }
    }
    if k < chars.len() && chars[k] == '[' {
        let mut m = k + 1;
        while m < chars.len() && chars[m] != ']' {
            m += 1;
        }
        if m < chars.len() {
            let label: String = chars[k + 1..m].iter().collect();
            let norm = normalize_ref_label(&label);
            if refs.contains_key(&norm) {
                let children = if image {
                    Vec::new()
                } else {
                    parse_inline_chars(&chars[start + 1..close], refs)
                };
                return Some((children, m + 1));
            }
        }
    }
    let norm = normalize_ref_label(&text);
    if refs.contains_key(&norm) {
        let children = if image {
            Vec::new()
        } else {
            parse_inline_chars(&chars[start + 1..close], refs)
        };
        return Some((children, close + 1));
    }
    None
}

fn decode_entity(input: &str) -> Option<(String, usize)> {
    let semi = input.find(';')?;
    let body = &input[1..semi];
    let decoded = match body {
        "amp" => "&".to_string(),
        "lt" => "<".to_string(),
        "gt" => ">".to_string(),
        "quot" => "\"".to_string(),
        "apos" | "#39" => "'".to_string(),
        "nbsp" => "\u{a0}".to_string(),
        other if other.starts_with("#x") || other.starts_with("#X") => {
            let code = u32::from_str_radix(&other[2..], 16).ok()?;
            char::from_u32(code)?.to_string()
        }
        other if other.starts_with('#') => {
            let code = other[1..].parse::<u32>().ok()?;
            char::from_u32(code)?.to_string()
        }
        _ => return None,
    };
    Some((decoded, semi + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialect_profile::DialectProfile;

    fn measure(text: &str, size: i32) -> (i32, i32) {
        let metrics = DialectProfile::D2.metrics();
        measure_markdown(&metrics, text, "Source Sans Pro", "Source Code Pro", size)
    }

    #[test]
    fn mixed_language_markdown_matches_d2_reference_size() {
        let text = "夏になると、とても暑くて、人々は汗を流しています。\n\n여름에는 매우 더워서 사람들은 땀을 흘립니다.";
        assert_eq!(measure(text, 16), (492, 64));
    }

    #[test]
    fn markdown_paragraph_and_heading_measure() {
        assert_eq!(measure("hello world", 16), (76, 24));
        let (w, h) = measure("# hey", 16);
        assert!(w > 0 && h > 24);
    }
}
