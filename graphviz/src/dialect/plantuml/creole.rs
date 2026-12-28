use crate::dialect_profile::DialectTextMetrics;
use drawing_ir::text_metrics::MemoizedMetrics;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum CreoleSize {
    Sub,
    Sup,
    Absolute(f64),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct CreoleStyle {
    pub font_family: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub underline_color: Option<String>,
    pub strike: bool,
    pub color: Option<String>,
    pub back: Option<String>,
    pub size: Option<CreoleSize>,
    pub link_url: Option<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) enum CreoleSpan {
    Text {
        text: String,
        style: CreoleStyle,
    },
    Icon {
        name: String,
        scale: f64,
        color: Option<String>,
        style: CreoleStyle,
    },
    Image {
        url: String,
        scale: f64,
        style: CreoleStyle,
    },
    Sprite {
        name: String,
        scale: f64,
        color: Option<String>,
        style: CreoleStyle,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct CreoleRun {
    pub text: String,
    pub style: CreoleStyle,
}

fn matches_at(chars: &[char], at: usize, needle: &str) -> bool {
    let mut i = at;
    for ch in needle.chars() {
        if chars.get(i) != Some(&ch) {
            return false;
        }
        i += 1;
    }
    true
}

fn matches_at_ci(chars: &[char], at: usize, needle: &str) -> bool {
    let mut i = at;
    for ch in needle.chars().flat_map(char::to_lowercase) {
        match chars.get(i) {
            Some(c) if c.to_ascii_lowercase() == ch => i += 1,
            _ => return false,
        }
    }
    true
}

fn find_delimiter(chars: &[char], start: usize, end: usize, needle: &str) -> Option<usize> {
    let mut i = start;
    while i < end {
        if matches_at(chars, i, needle) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_tag_close_ci(chars: &[char], start: usize, end: usize, needle: &str) -> Option<usize> {
    let len: usize = needle.chars().map(char::len_utf8).sum();
    let mut i = start;
    while i + len <= end {
        if matches_at_ci(chars, i, needle) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_char(chars: &[char], start: usize, end: usize, target: char) -> Option<usize> {
    (start..end).find(|&i| chars[i] == target)
}

fn push_text(out: &mut Vec<CreoleSpan>, text: &str, style: &CreoleStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(CreoleSpan::Text {
        text: prev,
        style: prev_style,
    }) = out.last_mut()
        && *prev_style == *style
    {
        prev.push_str(text);
        return;
    }
    out.push(CreoleSpan::Text {
        text: text.to_string(),
        style: style.clone(),
    });
}

fn flush_plain(out: &mut Vec<CreoleSpan>, plain: &mut String, style: &CreoleStyle) {
    if !plain.is_empty() {
        push_text(out, plain, style);
        plain.clear();
    }
}

pub(crate) fn parse_inline(input: &str) -> Vec<CreoleSpan> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    parse_inline_chars(
        &chars,
        0,
        chars.len(),
        &mut out,
        None,
        &CreoleStyle::default(),
    );
    out
}

fn parse_inline_chars(
    chars: &[char],
    start: usize,
    end: usize,
    out: &mut Vec<CreoleSpan>,
    stop: Option<&str>,
    style: &CreoleStyle,
) -> usize {
    let mut i = start;
    let mut plain = String::new();
    while i < end {
        if let Some(delim) = stop
            && matches_at(chars, i, delim)
        {
            flush_plain(out, &mut plain, style);
            return i + delim.len();
        }

        if matches_at(chars, i, "\"\"") {
            if let Some(close) = find_delimiter(chars, i + 2, end, "\"\"") {
                flush_plain(out, &mut plain, style);
                let text: String = chars[i + 2..close].iter().collect();
                let mut s = style.clone();
                s.font_family = Some("monospace".to_string());
                out.push(CreoleSpan::Text { text, style: s });
                i = close + 2;
                continue;
            }
            plain.push('"');
            plain.push('"');
            i += 2;
            continue;
        }

        let delim_style: Option<(&str, fn(&mut CreoleStyle))> = if matches_at(chars, i, "**") {
            Some(("**", |s| s.bold = true))
        } else if matches_at(chars, i, "//") {
            Some(("//", |s| s.italic = true))
        } else if matches_at(chars, i, "__") {
            Some(("__", |s| s.underline = true))
        } else if matches_at(chars, i, "~~") {
            Some(("~~", |s| s.strike = true))
        } else {
            None
        };
        if let Some((delim, apply)) = delim_style {
            if let Some(close) = find_delimiter(chars, i + 2, end, delim) {
                flush_plain(out, &mut plain, style);
                let mut inner_style = style.clone();
                apply(&mut inner_style);
                let mut inner = Vec::new();
                parse_inline_chars(chars, i + 2, close, &mut inner, None, &inner_style);
                out.extend(inner);
                i = close + 2;
                continue;
            }
            plain.push_str(delim);
            i += 2;
            continue;
        }

        if chars[i] == '~' && i + 1 < end {
            plain.push(chars[i + 1]);
            i += 2;
            continue;
        }

        if chars[i] == '<' {
            if let Some((span, consumed)) = try_parse_special(chars, i, end, style) {
                flush_plain(out, &mut plain, style);
                out.push(span);
                i += consumed;
                continue;
            }
            if matches_at_ci(chars, i, "<b>") {
                flush_plain(out, &mut plain, style);
                let close = find_tag_close_ci(chars, i + 3, end, "</b>").unwrap_or(end);
                let mut s = style.clone();
                s.bold = true;
                parse_inline_chars(chars, i + 3, close, out, None, &s);
                i = if close == end { end } else { close + 4 };
                continue;
            }
            if matches_at_ci(chars, i, "<i>") {
                flush_plain(out, &mut plain, style);
                let close = find_tag_close_ci(chars, i + 3, end, "</i>").unwrap_or(end);
                let mut s = style.clone();
                s.italic = true;
                parse_inline_chars(chars, i + 3, close, out, None, &s);
                i = if close == end { end } else { close + 4 };
                continue;
            }
            if matches_at_ci(chars, i, "<u>") {
                flush_plain(out, &mut plain, style);
                let close = find_tag_close_ci(chars, i + 3, end, "</u>").unwrap_or(end);
                let mut s = style.clone();
                s.underline = true;
                parse_inline_chars(chars, i + 3, close, out, None, &s);
                i = if close == end { end } else { close + 4 };
                continue;
            }
            if matches_at_ci(chars, i, "<s>") {
                flush_plain(out, &mut plain, style);
                let close = find_tag_close_ci(chars, i + 3, end, "</s>").unwrap_or(end);
                let mut s = style.clone();
                s.strike = true;
                parse_inline_chars(chars, i + 3, close, out, None, &s);
                i = if close == end { end } else { close + 4 };
                continue;
            }
            if matches_at_ci(chars, i, "<sub>") {
                if let Some(close) = find_tag_close_ci(chars, i + 5, end, "</sub>") {
                    flush_plain(out, &mut plain, style);
                    let mut s = style.clone();
                    s.size = Some(CreoleSize::Sub);
                    parse_inline_chars(chars, i + 5, close, out, None, &s);
                    i = close + 6;
                    continue;
                }
            }
            if matches_at_ci(chars, i, "<sup>") {
                if let Some(close) = find_tag_close_ci(chars, i + 5, end, "</sup>") {
                    flush_plain(out, &mut plain, style);
                    let mut s = style.clone();
                    s.size = Some(CreoleSize::Sup);
                    parse_inline_chars(chars, i + 5, close, out, None, &s);
                    i = close + 6;
                    continue;
                }
            }
            let tag_specs: &[(&str, &str, usize)] = &[
                ("<back:", "</back>", 6),
                ("<font:", "</font>", 6),
                ("<color:", "</color>", 7),
                ("<size:", "</size>", 6),
            ];
            let mut matched_tag = false;
            for &(open, close_tag, open_len) in tag_specs {
                if !matches_at_ci(chars, i, open) {
                    continue;
                }
                let Some(gt) = find_char(chars, i + open_len, end, '>') else {
                    continue;
                };
                let attr: String = chars[i + open_len..gt].iter().collect();
                let mut s = style.clone();
                match open {
                    "<back:" => s.back = Some(attr),
                    "<font:" => s.font_family = Some(attr),
                    "<color:" => s.color = Some(attr),
                    "<size:" => {
                        if let Ok(size) = attr.trim().parse::<f64>() {
                            s.size = Some(CreoleSize::Absolute(size));
                        } else {
                            continue;
                        }
                    }
                    _ => {}
                }
                flush_plain(out, &mut plain, style);
                let close = find_tag_close_ci(chars, gt + 1, end, close_tag).unwrap_or(end);
                parse_inline_chars(chars, gt + 1, close, out, None, &s);
                i = if close == end {
                    end
                } else {
                    close + close_tag.len()
                };
                matched_tag = true;
                break;
            }
            if matched_tag {
                continue;
            }
            if matches_at_ci(chars, i, "<u:") {
                if let Some(gt) = find_char(chars, i + 3, end, '>') {
                    let color: String = chars[i + 3..gt].iter().collect();
                    if let Some(close) = find_tag_close_ci(chars, gt + 1, end, "</u>") {
                        flush_plain(out, &mut plain, style);
                        let mut s = style.clone();
                        s.underline = true;
                        s.underline_color = Some(color);
                        parse_inline_chars(chars, gt + 1, close, out, None, &s);
                        i = close + 4;
                        continue;
                    }
                }
            }
        }

        plain.push(chars[i]);
        i += 1;
    }
    flush_plain(out, &mut plain, style);
    i
}

fn parse_sprite_params(raw: &str) -> (f64, Option<String>) {
    let trimmed = raw.trim();
    let body = if trimmed.starts_with('{') && trimmed.ends_with('}') && trimmed.len() >= 2 {
        &trimmed[1..trimmed.len() - 1]
    } else if let Some(rest) = trimmed.strip_prefix(',') {
        rest
    } else {
        trimmed
    };
    let mut scale = 1.0;
    let mut color = None;
    for part in body.split(',') {
        let part = part.trim();
        if let Some((key, value)) = part.split_once('=') {
            match key.trim().to_ascii_lowercase().as_str() {
                "scale" => {
                    if let Ok(parsed) = value.trim().parse::<f64>() {
                        scale = parsed;
                    }
                }
                "color" if !value.trim().is_empty() => {
                    color = Some(value.trim().to_string());
                }
                _ => {}
            }
        }
    }
    (scale, color)
}

fn try_parse_special(
    chars: &[char],
    start: usize,
    end: usize,
    style: &CreoleStyle,
) -> Option<(CreoleSpan, usize)> {
    if matches_at(chars, start, "<$") {
        let name_start = start + 2;
        let mut i = name_start;
        while i < end && chars[i] != '>' && chars[i] != ',' && chars[i] != ' ' && chars[i] != '{' {
            i += 1;
        }
        if i > name_start {
            let name: String = chars[name_start..i].iter().collect();
            let params_start = i;
            while i < end && chars[i] != '>' {
                i += 1;
            }
            if i < end {
                let raw: String = chars[params_start..i].iter().collect();
                let (scale, color) = parse_sprite_params(&raw);
                return Some((
                    CreoleSpan::Sprite {
                        name: name.trim().to_string(),
                        scale,
                        color,
                        style: style.clone(),
                    },
                    i + 1 - start,
                ));
            }
        }
    }
    if chars[start] == '<' && start + 2 < end {
        let mut i = start + 1;
        let mut color = None;
        if chars.get(i) == Some(&'#') {
            let hash_start = i;
            i += 1;
            while i < end && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            if i > hash_start + 1 {
                color = Some(chars[hash_start..i].iter().collect::<String>());
            }
        }
        if chars.get(i) == Some(&'&') {
            i += 1;
            let name_start = i;
            while i < end && (chars[i].is_alphanumeric() || chars[i] == '-' || chars[i] == '_') {
                i += 1;
            }
            if i > name_start {
                let name: String = chars[name_start..i].iter().collect();
                let params_start = i;
                while i < end && chars[i] != '>' {
                    i += 1;
                }
                if i < end {
                    let raw: String = chars[params_start..i].iter().collect();
                    let (scale, inline_color) = parse_sprite_params(&raw);
                    return Some((
                        CreoleSpan::Icon {
                            name,
                            scale,
                            color: inline_color.or(color),
                            style: style.clone(),
                        },
                        i + 1 - start,
                    ));
                }
            }
        }
    }
    if chars[start] == '<' && start + 4 < end && matches_at_ci(chars, start, "<img") {
        if let Some(gt) = find_char(chars, start + 1, end, '>') {
            let raw: String = chars[start + 4..gt].iter().collect();
            let trimmed = raw.trim();
            let (url, scale) = if let Some(rest) = trimmed.strip_prefix(':') {
                (rest.trim().to_string(), 1.0)
            } else if let Some(rest) = trimmed.strip_prefix("src=") {
                let rest = rest.trim();
                let rest = rest.trim_matches('"').trim_matches('\'');
                let mut parts = rest.split_whitespace();
                let url = parts.next().unwrap_or("").to_string();
                let mut scale = 1.0;
                for part in parts {
                    if let Some(v) = part.strip_prefix("scale=") {
                        if let Ok(s) = v.trim_matches('"').trim_matches('\'').parse::<f64>() {
                            scale = s;
                        }
                    }
                }
                (url, scale)
            } else {
                (String::new(), 1.0)
            };
            if !url.is_empty() {
                return Some((
                    CreoleSpan::Image {
                        url,
                        scale,
                        style: style.clone(),
                    },
                    gt + 1 - start,
                ));
            }
        }
    }
    None
}

pub(crate) fn flatten_runs(spans: &[CreoleSpan]) -> Vec<CreoleRun> {
    let mut runs: Vec<CreoleRun> = Vec::new();
    for span in spans {
        if let CreoleSpan::Text { text, style } = span {
            if let Some(last) = runs.last_mut()
                && last.style == *style
            {
                last.text.push_str(text);
            } else {
                runs.push(CreoleRun {
                    text: text.clone(),
                    style: style.clone(),
                });
            }
        }
    }
    runs
}

pub(crate) fn spans_plain_text(spans: &[CreoleSpan]) -> String {
    let mut out = String::new();
    for span in spans {
        if let CreoleSpan::Text { text, .. } = span {
            out.push_str(text);
        }
    }
    out
}

pub(crate) fn plain_text(input: &str) -> String {
    spans_plain_text(&parse_inline(input))
}

pub(crate) fn line_is_styled(spans: &[CreoleSpan]) -> bool {
    spans.iter().any(|span| match span {
        CreoleSpan::Text { style, .. } => *style != CreoleStyle::default(),
        _ => true,
    })
}

pub(crate) fn resolve_size(size: Option<CreoleSize>, font_size: f64) -> f64 {
    match size {
        Some(CreoleSize::Sub) | Some(CreoleSize::Sup) => (font_size * 0.77).round(),
        Some(CreoleSize::Absolute(v)) if v > 0.0 => v,
        _ => font_size,
    }
}

fn creole_text_width(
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

pub(crate) fn font_ascent(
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

pub(crate) fn font_line_height(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> f64 {
    metrics
        .inner()
        .measure_with_family("", family, size, bold, italic)
        .height
}

pub(crate) fn line_height(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    spans: &[CreoleSpan],
    default_font: &str,
    default_size: f64,
) -> f64 {
    let mut max_size = default_size;
    for span in spans {
        if let CreoleSpan::Text { style, .. } = span
            && let Some(CreoleSize::Absolute(value)) = style.size
            && value > max_size
        {
            max_size = value;
        }
    }
    let base_h = font_line_height(metrics, default_font, max_size, false, false);
    let sub_size = (default_size * 0.77).round();
    let has_sub = spans.iter().any(|span| {
        matches!(span, CreoleSpan::Text { style, .. } if matches!(style.size, Some(CreoleSize::Sub)))
    });
    let has_sup = spans.iter().any(|span| {
        matches!(span, CreoleSpan::Text { style, .. } if matches!(style.size, Some(CreoleSize::Sup)))
    });
    let mut extra = 0.0f64;
    if has_sub {
        let sub_shift = default_size * 0.2852;
        let desc_sub = font_descent(metrics, default_font, sub_size, false, false);
        let desc_base = font_descent(metrics, default_font, default_size, false, false);
        extra = extra.max((sub_shift + desc_sub - desc_base).max(0.0));
    }
    if has_sup {
        let sup_shift = default_size * 0.4071;
        let asc_sub = font_ascent(metrics, default_font, sub_size, false, false);
        let asc_base = font_ascent(metrics, default_font, default_size, false, false);
        extra = extra.max((sup_shift + asc_sub - asc_base).max(0.0));
    }
    let mut sprite_h = 0.0f64;
    for span in spans {
        if let CreoleSpan::Sprite { name, scale, .. } = span
            && let Some((_width, height)) = super::sprite::sprite_dimensions(name)
        {
            sprite_h = sprite_h.max(height * *scale * default_size / 13.0);
        }
    }
    (base_h + extra).max(sprite_h)
}

pub(crate) fn sub_extra_height(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    spans: &[CreoleSpan],
    default_font: &str,
    default_size: f64,
) -> f64 {
    let has_sub = spans.iter().any(|span| {
        matches!(span, CreoleSpan::Text { style, .. } if matches!(style.size, Some(CreoleSize::Sub)))
    });
    if !has_sub {
        return 0.0;
    }
    let sub_size = (default_size * 0.77).round();
    let sub_shift = default_size * 0.2852;
    let desc_sub = font_descent(metrics, default_font, sub_size, false, false);
    let desc_base = font_descent(metrics, default_font, default_size, false, false);
    (sub_shift + desc_sub - desc_base).max(0.0)
}

pub(crate) fn font_descent(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> f64 {
    let m = metrics
        .inner()
        .measure_with_family("", family, size, bold, italic);
    m.height - m.ascent
}

fn measure_text_spans_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    spans: &[CreoleSpan],
    default_font: &str,
    font_size: f64,
    bold: bool,
    italic: bool,
) -> f64 {
    if spans.is_empty() {
        return 0.0;
    }
    if !line_is_styled(spans) {
        let plain = spans_plain_text(spans);
        let plain = plain.trim_end();
        return creole_text_width(metrics, plain, default_font, font_size, bold, italic);
    }
    let runs = flatten_runs(spans);
    let mut total = 0.0;
    let mut first = true;
    for run in &runs {
        let text = if !first {
            run.text.trim_start()
        } else {
            run.text.as_str()
        };
        if text.is_empty() {
            first = false;
            continue;
        }
        let leading_spaces = run.text.len() - text.len();
        if !first && leading_spaces > 0 {
            total += creole_text_width(metrics, " ", default_font, font_size, false, false)
                * leading_spaces as f64;
        }
        let run_font = run.style.font_family.as_deref().unwrap_or(default_font);
        let run_bold = run.style.bold || bold;
        let run_italic = run.style.italic || italic;
        let run_size = resolve_size(run.style.size, font_size);
        total += creole_text_width(metrics, text, run_font, run_size, run_bold, run_italic);
        first = false;
    }
    total
}

fn inline_width(span: &CreoleSpan, font_size: f64) -> Option<f64> {
    match span {
        CreoleSpan::Icon { name, scale, .. } => {
            let icon = super::openiconic::find_icon(name)?;
            let factor = *scale * font_size / 12.0;
            let (w, _h) = super::openiconic::icon_dimensions(icon, factor);
            Some(w)
        }
        CreoleSpan::Sprite { name, scale, .. } => {
            let (width, _height) = super::sprite::sprite_dimensions(name)?;
            Some(width * *scale * font_size / 13.0)
        }
        CreoleSpan::Image { .. } | CreoleSpan::Text { .. } => None,
    }
}

fn is_inline_span(span: &CreoleSpan) -> bool {
    matches!(
        span,
        CreoleSpan::Icon { .. } | CreoleSpan::Image { .. } | CreoleSpan::Sprite { .. }
    )
}

pub(crate) fn measure_line_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    spans: &[CreoleSpan],
    default_font: &str,
    font_size: f64,
    bold: bool,
    italic: bool,
) -> f64 {
    let gap = creole_text_width(metrics, " ", default_font, font_size, bold, italic);
    let mut total = 0.0;
    let mut pending_gap = false;
    let mut text_buf: Vec<CreoleSpan> = Vec::new();
    for span in spans {
        if is_inline_span(span) {
            if let Some(CreoleSpan::Text { text, .. }) = text_buf.last_mut() {
                *text = text.trim_end().to_string();
            }
            let text_w =
                measure_text_spans_width(metrics, &text_buf, default_font, font_size, bold, italic);
            if text_w > 0.0 {
                total += text_w;
                pending_gap = true;
            }
            text_buf.clear();
            if let Some(w) = inline_width(span, font_size) {
                if pending_gap {
                    total += gap;
                }
                total += w;
                pending_gap = true;
            }
            continue;
        }
        if let CreoleSpan::Text { text, style } = span {
            if pending_gap && text_buf.is_empty() {
                let trimmed = text.trim_start();
                if trimmed.is_empty() {
                    continue;
                }
                total += gap;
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
    }
    total + measure_text_spans_width(metrics, &text_buf, default_font, font_size, bold, italic)
}

pub(crate) fn line_has_markup_or_styled(text: &str) -> bool {
    let spans = parse_inline(text);
    line_is_styled(&spans) || spans.iter().any(|s| !matches!(s, CreoleSpan::Text { .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inline_markup_and_styles() {
        let spans = parse_inline("**bold** <color:#FF0000>red</color> <sub>2</sub>");
        let runs = flatten_runs(&spans);
        assert!(runs.iter().any(|run| run.style.bold && run.text == "bold"));
        assert!(
            runs.iter()
                .any(|run| run.style.color.as_deref() == Some("#FF0000") && run.text == "red")
        );
        assert!(
            runs.iter()
                .any(|run| run.style.size == Some(CreoleSize::Sub) && run.text == "2")
        );
        assert_eq!(plain_text("<color:#00FF00>x</color>"), "x");
    }

    #[test]
    fn parses_icons_and_escapes() {
        let spans = parse_inline("<&warning> ~<not-a-tag>");
        assert!(
            spans
                .iter()
                .any(|span| matches!(span, CreoleSpan::Icon { name, .. } if name == "warning"))
        );
        assert_eq!(plain_text("~<x>"), "<x>");
        assert!(line_has_markup_or_styled("**a**"));
        assert!(!line_has_markup_or_styled("plain text"));
    }
}
