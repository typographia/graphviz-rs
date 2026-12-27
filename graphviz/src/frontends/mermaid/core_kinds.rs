//! Priority Mermaid diagram parsers: flowchart/graph, classDiagram,
//! stateDiagram(-v2), sequenceDiagram and erDiagram.

use super::*;

// ---------------------------------------------------------------------------
// Flowchart / graph / block shared statement parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub(crate) struct FlowNodeDecl {
    pub id: String,
    pub label: Option<String>,
    pub shape: Option<String>,
    pub classes: Vec<String>,
}

struct FlowOp {
    raw: String,
    line_style: &'static str,
    start_arrow: &'static str,
    end_arrow: &'static str,
}

fn skip_ws(s: &str, mut pos: usize) -> usize {
    let bytes = s.as_bytes();
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    pos
}

fn next_char(s: &str, pos: usize) -> Option<char> {
    s.get(pos..).and_then(|rest| rest.chars().next())
}

fn parse_flow_shape_at(
    s: &str,
    pos: usize,
    line: &PrepLine,
    base_idx: usize,
) -> Result<Option<(Option<String>, Option<String>, usize)>, FrontendError> {
    let bytes = s.as_bytes();
    if pos >= bytes.len() {
        return Ok(None);
    }
    let sub = s.get(pos..).unwrap_or("");
    if sub.starts_with("@{") {
        let Some(close) = find_seq_outside_quotes(s, pos + 2, "}") else {
            return Err(line_error(
                line,
                base_idx.saturating_add(pos),
                "unterminated @{...} node shape",
            ));
        };
        let inner = s.get(pos + 2..close).unwrap_or("");
        let mut shape = None;
        let mut label = None;
        for (_, part) in split_top_level(inner, ',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if let Some(colon) = find_char_outside_quotes(part, 0, ':') {
                let key = part.get(..colon).unwrap_or("").trim().to_ascii_lowercase();
                let value_raw = part.get(colon + 1..).unwrap_or("").trim();
                let value = unquote(value_raw);
                if key == "shape" {
                    shape = Some(value);
                } else if key == "label" {
                    label = Some(value);
                }
            }
        }
        return Ok(Some((shape, label, close + 1)));
    }
    if sub.starts_with("<[") {
        let Some(close_bracket) = find_seq_outside_quotes(s, pos + 2, "]") else {
            return Err(line_error(
                line,
                base_idx.saturating_add(pos),
                "unterminated node shape '<[...]'",
            ));
        };
        let mut end = close_bracket + 1;
        let rest = s.get(end..).unwrap_or("");
        if rest.starts_with('>') {
            end += 1;
        }
        if s.get(end..).is_some_and(|r| r.starts_with('(')) {
            if let Some(close_paren) = find_seq_outside_quotes(s, end + 1, ")") {
                end = close_paren + 1;
            }
        }
        let content = s.get(pos + 2..close_bracket).unwrap_or("");
        return Ok(Some((
            Some("block_arrow".to_string()),
            Some(unquote(content)),
            end,
        )));
    }
    let pairs: &[(&str, &str, &str)] = &[
        ("(((", ")))", "doublecircle"),
        ("((", "))", "circle"),
        ("([", "])", "stadium"),
        ("[[", "]]", "subroutine"),
        ("[(", ")]", "cylinder"),
        ("{{", "}}", "hexagon"),
    ];
    for &(open, close, shape) in pairs {
        if sub.starts_with(open) {
            let Some(close_idx) = find_seq_outside_quotes(s, pos + open.len(), close) else {
                return Err(line_error(
                    line,
                    base_idx.saturating_add(pos),
                    format!("unterminated node shape '{open}'"),
                ));
            };
            let content = s.get(pos + open.len()..close_idx).unwrap_or("").to_string();
            return Ok(Some((
                Some(shape.to_string()),
                Some(unquote(&content)),
                close_idx + close.len(),
            )));
        }
    }
    if sub.starts_with("[/") || sub.starts_with("[\\") {
        let Some(close_idx) = find_seq_outside_quotes(s, pos + 2, "]") else {
            return Err(line_error(
                line,
                base_idx.saturating_add(pos),
                "unterminated node shape '['",
            ));
        };
        let before = s.get(pos..close_idx).unwrap_or("").chars().next_back();
        let starts_slash = sub.starts_with("[/");
        let (shape, content_end) = match (starts_slash, before) {
            (true, Some('/')) => ("parallelogram", close_idx - 1),
            (true, Some('\\')) => ("trapezoid", close_idx - 1),
            (false, Some('\\')) => ("parallelogram_alt", close_idx - 1),
            (false, Some('/')) => ("trapezoid_alt", close_idx - 1),
            _ => ("trapezoid", close_idx),
        };
        let content = s.get(pos + 2..content_end).unwrap_or("").to_string();
        return Ok(Some((
            Some(shape.to_string()),
            Some(unquote(&content)),
            close_idx + 1,
        )));
    }
    let single = if sub.starts_with('[') {
        Some(("]", "rect"))
    } else if sub.starts_with('(') {
        Some((")", "roundrect"))
    } else if sub.starts_with('{') {
        Some(("}", "rhombus"))
    } else if sub.starts_with('>') {
        Some(("]", "asymmetric"))
    } else {
        None
    };
    if let Some((close, shape)) = single {
        let Some(close_idx) = find_seq_outside_quotes(s, pos + 1, close) else {
            return Err(line_error(
                line,
                base_idx.saturating_add(pos),
                format!(
                    "unterminated node shape '{}'",
                    sub.chars().next().unwrap_or('?')
                ),
            ));
        };
        let content = s.get(pos + 1..close_idx).unwrap_or("").to_string();
        return Ok(Some((
            Some(shape.to_string()),
            Some(unquote(&content)),
            close_idx + 1,
        )));
    }
    Ok(None)
}

pub(crate) fn parse_flow_node(
    s: &str,
    start: usize,
    line: &PrepLine,
    base_idx: usize,
) -> Result<(FlowNodeDecl, usize), FrontendError> {
    let bytes = s.as_bytes();
    let mut pos = start;
    if pos >= bytes.len() {
        return Err(sub_error(line, base_idx, pos, "expected node identifier"));
    }
    let id_start = pos;
    if bytes[pos] == b'"' {
        let Some(close) = find_seq_outside_quotes(s, pos + 1, "\"") else {
            return Err(sub_error(
                line,
                base_idx,
                pos,
                "unterminated quoted node id",
            ));
        };
        pos = close + 1;
    } else {
        while pos < bytes.len() {
            let b = bytes[pos];
            if b.is_ascii_whitespace()
                || matches!(
                    b,
                    b'[' | b']'
                        | b'('
                        | b')'
                        | b'{'
                        | b'}'
                        | b'<'
                        | b'>'
                        | b'&'
                        | b'|'
                        | b':'
                        | b';'
                        | b','
                        | b'='
                        | b'~'
                )
            {
                break;
            }
            if b == b'-'
                && bytes
                    .get(pos + 1)
                    .is_some_and(|n| matches!(n, b'-' | b'.' | b'>'))
            {
                break;
            }
            if b == b'@' && s.get(pos..).is_some_and(|r| r.starts_with("@{")) {
                break;
            }
            let Some(ch) = next_char(s, pos) else { break };
            pos += ch.len_utf8();
        }
    }
    let id = unquote(s.get(id_start..pos).unwrap_or(""));
    if id.is_empty() {
        return Err(sub_error(line, base_idx, id_start, "empty node identifier"));
    }
    let mut shape = None;
    let mut label = None;
    let before_ws = pos;
    let probe = skip_ws(s, pos);
    if probe < bytes.len() && matches!(bytes[probe], b'[' | b'(' | b'{' | b'>')
        || s.get(probe..)
            .is_some_and(|r| r.starts_with("@{") || r.starts_with("<["))
    {
        pos = probe;
        if let Some((shape_opt, label_opt, new_pos)) = parse_flow_shape_at(s, pos, line, base_idx)?
        {
            shape = shape_opt;
            label = label_opt;
            pos = new_pos;
        } else {
            pos = before_ws;
        }
    } else {
        pos = before_ws;
    }
    let mut classes = Vec::new();
    loop {
        let p = skip_ws(s, pos);
        if s.get(p..).is_some_and(|r| r.starts_with(":::")) {
            let cstart = p + 3;
            let mut cend = cstart;
            while let Some(ch) = next_char(s, cend) {
                if ch.is_ascii_whitespace()
                    || matches!(
                        ch,
                        '&' | '|' | ';' | ',' | '[' | ']' | '(' | ')' | '{' | '}'
                    )
                {
                    break;
                }
                cend += ch.len_utf8();
            }
            let class = s.get(cstart..cend).unwrap_or("").trim().to_string();
            if !class.is_empty() {
                classes.push(class);
            }
            pos = cend;
        } else {
            break;
        }
    }
    Ok((
        FlowNodeDecl {
            id,
            label,
            shape,
            classes,
        },
        pos,
    ))
}

pub(crate) fn parse_flow_node_pub(
    s: &str,
    pos: usize,
    line: &PrepLine,
    base_idx: usize,
) -> Result<(FlowNodeDecl, usize), FrontendError> {
    parse_flow_node(s, pos, line, base_idx)
}

fn parse_flow_op_token(s: &str, pos: usize) -> Option<(FlowOp, usize)> {
    let bytes = s.as_bytes();
    if pos >= bytes.len() {
        return None;
    }
    let mut i = pos;
    let mut start_arrow = "none";
    if bytes[i] == b'<' {
        start_arrow = "arrow";
        i += 1;
    } else if matches!(bytes[i], b'o' | b'x')
        && bytes
            .get(i + 1)
            .is_some_and(|n| matches!(n, b'-' | b'.' | b'='))
    {
        start_arrow = if bytes[i] == b'o' { "circle" } else { "cross" };
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    let mut dotted = false;
    let mut invisible = false;
    let mut thick = false;
    let line_start = i;
    match bytes[i] {
        b'~' => {
            invisible = true;
            while i < bytes.len() && bytes[i] == b'~' {
                i += 1;
            }
        }
        b'=' => {
            thick = true;
            while i < bytes.len() && bytes[i] == b'=' {
                i += 1;
            }
        }
        b'-' | b'.' => {
            while i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'.') {
                if bytes[i] == b'.' {
                    dotted = true;
                }
                i += 1;
            }
        }
        _ => return None,
    }
    let line_len = i.saturating_sub(line_start);
    if line_len == 0 {
        return None;
    }
    let mut end_arrow = "none";
    if i < bytes.len() {
        match bytes[i] {
            b'>' => {
                end_arrow = "arrow";
                i += 1;
            }
            b'o' => {
                end_arrow = "circle";
                i += 1;
            }
            b'x' => {
                end_arrow = "cross";
                i += 1;
            }
            _ => {}
        }
    }
    if line_len < 2 && end_arrow == "none" && start_arrow == "none" {
        return None;
    }
    if start_arrow == "none" && end_arrow == "none" && line_len == 1 {
        return None;
    }
    let line_style = if invisible {
        "invisible"
    } else if thick {
        "thick"
    } else if dotted {
        "dotted"
    } else {
        "solid"
    };
    Some((
        FlowOp {
            raw: s.get(pos..i).unwrap_or("").to_string(),
            line_style,
            start_arrow,
            end_arrow,
        },
        i,
    ))
}

fn parse_flow_op(
    s: &str,
    pos: usize,
    line: &PrepLine,
    base_idx: usize,
) -> Result<Option<(FlowOp, Option<String>, usize)>, FrontendError> {
    let sub = s.get(pos..).unwrap_or("");
    let third = sub.as_bytes().get(2).copied();
    if sub.starts_with("-.") {
        let next = sub.chars().nth(2);
        if !matches!(next, None | Some('-' | '.' | '=' | '>')) {
            if let Some(rel) = find_seq_outside_quotes(sub, 2, ".->") {
                let label_raw = sub.get(2..rel).unwrap_or("");
                let end = pos + rel + 3;
                let (op, _) = parse_flow_op_token(".->", 0).ok_or_else(|| {
                    sub_error(line, base_idx, pos, "invalid flowchart edge operator")
                })?;
                return Ok(Some((op, Some(unquote(label_raw)), end)));
            }
        }
    }
    if sub.starts_with("<--") {
        let next = sub.chars().nth(3);
        if !matches!(next, None | Some('-' | '.' | '=')) {
            let markers = ["--->", "-->", "---", "--o", "--x"];
            let mut best: Option<(usize, &str)> = None;
            for marker in markers {
                if let Some(rel) = find_seq_outside_quotes(sub, 3, marker) {
                    if best.is_none_or(|(b, m)| rel < b || (rel == b && marker.len() > m.len())) {
                        best = Some((rel, marker));
                    }
                }
            }
            if let Some((rel, marker)) = best {
                let label_raw = sub.get(3..rel).unwrap_or("");
                let end = pos + rel + marker.len();
                let (mut op, _) = parse_flow_op_token(marker, 0).ok_or_else(|| {
                    sub_error(line, base_idx, pos, "invalid flowchart edge operator")
                })?;
                op.start_arrow = "arrow";
                op.raw = format!("<{}", op.raw);
                return Ok(Some((op, Some(unquote(label_raw)), end)));
            }
        }
    }
    if sub.starts_with("--") && third.is_some_and(|c| !matches!(c, b'>' | b'-' | b'o' | b'x')) {
        let markers = ["--->", "-->", "---", "--o", "--x"];
        let mut best: Option<(usize, &str)> = None;
        for marker in markers {
            if let Some(rel) = find_seq_outside_quotes(sub, 2, marker) {
                if best.is_none_or(|(b, _)| rel < b) {
                    best = Some((rel, marker));
                }
            }
        }
        if let Some((rel, marker)) = best {
            let label_raw = sub.get(2..rel).unwrap_or("");
            let end = pos + rel + marker.len();
            let (op, _) = parse_flow_op_token(marker, 0)
                .ok_or_else(|| sub_error(line, base_idx, pos, "invalid flowchart edge operator"))?;
            return Ok(Some((op, Some(unquote(label_raw)), end)));
        }
    }
    if sub.starts_with("==") && third.is_some_and(|c| !matches!(c, b'>' | b'=')) {
        let markers = ["===>", "==>", "==="];
        let mut best: Option<(usize, &str)> = None;
        for marker in markers {
            if let Some(rel) = find_seq_outside_quotes(sub, 2, marker) {
                if best.is_none_or(|(b, _)| rel < b) {
                    best = Some((rel, marker));
                }
            }
        }
        if let Some((rel, marker)) = best {
            let label_raw = sub.get(2..rel).unwrap_or("");
            let end = pos + rel + marker.len();
            let (op, _) = parse_flow_op_token(marker, 0)
                .ok_or_else(|| sub_error(line, base_idx, pos, "invalid flowchart edge operator"))?;
            return Ok(Some((op, Some(unquote(label_raw)), end)));
        }
    }
    if let Some((op, next)) = parse_flow_op_token(s, pos) {
        return Ok(Some((op, None, next)));
    }
    Ok(None)
}

fn parse_flow_node_group(
    diagram: &mut SemanticDiagram,
    s: &str,
    mut pos: usize,
    line: &PrepLine,
    base_idx: usize,
    parent: Option<&str>,
) -> Result<(Vec<String>, usize), FrontendError> {
    pos = skip_ws(s, pos);
    if pos >= s.len() {
        return Err(sub_error(line, base_idx, pos, "expected node"));
    }
    let mut ids = Vec::new();
    loop {
        let (decl, next) = parse_flow_node(s, pos, line, base_idx)?;
        let col = line.col_at(base_idx.saturating_add(pos));
        diagram.add_or_update_node(
            &decl.id,
            decl.label.clone(),
            decl.shape.clone(),
            Some("task"),
            parent,
            line.no,
            col,
        );
        for class in &decl.classes {
            add_body_str_unique(diagram, &decl.id, "mermaid_classes", class);
        }
        ids.push(decl.id);
        pos = skip_ws(s, next);
        if s.as_bytes().get(pos) == Some(&b'&') {
            pos = skip_ws(s, pos + 1);
            if pos >= s.len() {
                return Err(sub_error(line, base_idx, pos, "expected node after '&'"));
            }
            continue;
        }
        break;
    }
    Ok((ids, pos))
}

fn add_body_str_unique(diagram: &mut SemanticDiagram, key: &str, field: &str, value: &str) {
    if let Some(node) = diagram.node_mut(key) {
        let entry = node
            .body
            .entry(field.to_string())
            .or_insert_with(|| Attr::Array(Vec::new()));
        where_add_unique(entry, value);
    }
}

fn where_add_unique(entry: &mut Attr, value: &str) {
    match entry {
        Attr::Array(items) => {
            if !items
                .iter()
                .any(|i| matches!(i, Attr::Str(s) if s == value))
            {
                items.push(Attr::str(value));
            }
        }
        other => {
            let old = other.clone();
            let mut items = vec![old];
            items.push(Attr::str(value));
            *other = Attr::Array(items);
        }
    }
}

fn parse_flow_edge_id_prefix(s: &str, pos: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    let mut i = pos;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'@' && i > pos {
            let next = bytes.get(i + 1).copied()?;
            if matches!(next, b'-' | b'.' | b'=' | b'<' | b'~' | b'o' | b'x') {
                let id = s.get(pos..i).unwrap_or("").trim().to_string();
                if !id.is_empty() && !id.chars().any(char::is_whitespace) {
                    return Some((id, i + 1));
                }
            }
            return None;
        }
        if b.is_ascii_whitespace() || matches!(b, b';' | b'|' | b'&' | b':' | b',') {
            return None;
        }
        i += 1;
    }
    None
}

pub(crate) fn parse_flow_statement(
    diagram: &mut SemanticDiagram,
    line: &PrepLine,
    base_idx: usize,
    statement: &str,
    parent: Option<&str>,
) -> Result<(), FrontendError> {
    let bytes = statement.as_bytes();
    let mut pos = skip_ws(statement, 0);
    if pos >= bytes.len() {
        return Ok(());
    }
    let (mut left_group, mut next) =
        parse_flow_node_group(diagram, statement, pos, line, base_idx, parent)?;
    pos = next;
    loop {
        pos = skip_ws(statement, pos);
        if pos >= bytes.len() {
            break;
        }
        let edge_id = parse_flow_edge_id_prefix(statement, pos).map(|(id, after)| {
            pos = after;
            id
        });
        let (op, inline_label, after_op) = match parse_flow_op(statement, pos, line, base_idx)? {
            Some(v) => v,
            None => {
                return Err(sub_error(
                    line,
                    base_idx,
                    pos,
                    format!(
                        "unexpected token '{}' in flowchart statement",
                        statement.get(pos..pos + 1).unwrap_or("?")
                    ),
                ));
            }
        };
        let mut edge_label = inline_label;
        pos = skip_ws(statement, after_op);
        if bytes.get(pos) == Some(&b'|') {
            let Some(close) = find_char_outside_quotes(statement, pos + 1, '|') else {
                return Err(sub_error(
                    line,
                    base_idx,
                    pos,
                    "unterminated edge label '|...|'",
                ));
            };
            edge_label = Some(unquote(statement.get(pos + 1..close).unwrap_or("")));
            pos = skip_ws(statement, close + 1);
        }
        if pos >= bytes.len() {
            return Err(sub_error(
                line,
                base_idx,
                pos,
                "expected node after flowchart edge operator",
            ));
        }
        let (right_group, after_right) =
            parse_flow_node_group(diagram, statement, pos, line, base_idx, parent)?;
        let col = line.col_at(base_idx.saturating_add(after_op - op.raw.len()));
        for from in &left_group {
            for to in &right_group {
                let mut edge = EdgeSpec::new(from.clone(), to.clone(), line.no, col);
                edge.label = edge_label.clone();
                edge.edge_kind = if op.end_arrow != "none" || op.start_arrow != "none" {
                    "directed".to_string()
                } else {
                    "undirected".to_string()
                };
                edge.relation_kind = if op.line_style == "dotted" {
                    "dependency".to_string()
                } else {
                    "association".to_string()
                };
                edge.body
                    .insert("mermaid_arrow".to_string(), Attr::str(op.raw.clone()));
                if let Some(id) = &edge_id {
                    edge.body
                        .insert("mermaid_edge_id".to_string(), Attr::str(id.clone()));
                }
                edge.body
                    .insert("mermaid_line_style".to_string(), Attr::str(op.line_style));
                edge.body
                    .insert("mermaid_start_arrow".to_string(), Attr::str(op.start_arrow));
                edge.body
                    .insert("mermaid_end_arrow".to_string(), Attr::str(op.end_arrow));
                if let Some(parent) = parent {
                    edge.body
                        .insert("mermaid_scope".to_string(), Attr::str(parent));
                }
                diagram.edges.push(edge);
            }
        }
        left_group = right_group;
        pos = after_right;
        next = after_right;
        let _ = next;
    }
    Ok(())
}

pub(crate) fn apply_directive(diagram: &mut SemanticDiagram, line: &PrepLine) {
    diagram
        .directives
        .push(format!("{}: {}", line.no, line.text));
}

fn preprocess_flow_lines(lines: &[PrepLine]) -> Vec<PrepLine> {
    let mut out: Vec<PrepLine> = Vec::new();
    for ln in lines {
        let trimmed = ln.text.trim_start();
        let starts_edge = trimmed.starts_with("-->")
            || trimmed.starts_with("---")
            || trimmed.starts_with("--")
            || trimmed.starts_with("-.")
            || trimmed.starts_with("==")
            || trimmed.starts_with("<--")
            || trimmed.starts_with("<.")
            || trimmed.starts_with(".->");
        if starts_edge {
            if let Some(prev) = out.last_mut() {
                prev.text.push(' ');
                prev.text.push_str(trimmed);
                continue;
            }
        }
        out.push(ln.clone());
    }
    out
}

pub(crate) fn parse_flowchart(
    diagram: &mut SemanticDiagram,
    lines: &[PrepLine],
) -> Result<(), FrontendError> {
    let lines = preprocess_flow_lines(lines);
    let lines = &lines[..];
    let mut cluster_stack: Vec<String> = Vec::new();
    let mut subgraph_counter = 0usize;
    let mut class_defs: BTreeMap<String, String> = BTreeMap::new();
    let mut class_assignments: Vec<(String, String)> = Vec::new();
    let mut node_styles: Vec<(String, String)> = Vec::new();
    let mut link_styles: Vec<(usize, String)> = Vec::new();
    let mut node_clicks: Vec<(String, String)> = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let ln = &lines[i];
        let text = ln.text.as_str();
        let lower = text.to_ascii_lowercase();
        if lower == "end" || lower == "end;" {
            if cluster_stack.pop().is_none() {
                return Err(line_error(ln, 0, "unexpected 'end' without subgraph"));
            }
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "subgraph") {
            let rest = rest.trim();
            let (key, label) = if rest.is_empty() {
                let key = format!("subgraph-{subgraph_counter}");
                subgraph_counter += 1;
                (key, None)
            } else if let Some(open) = find_char_outside_quotes(rest, 0, '[') {
                let after_open = rest.get(open + 1..).unwrap_or("");
                if let Some(close_bracket) = after_open.rfind(']') {
                    let id_part = rest.get(..open).unwrap_or("").trim();
                    let label = unquote(after_open.get(..close_bracket).unwrap_or(""));
                    let key = if id_part.is_empty() {
                        let key = format!("subgraph-{subgraph_counter}");
                        subgraph_counter += 1;
                        key
                    } else {
                        unquote(id_part)
                    };
                    (key, Some(label))
                } else {
                    return Err(line_error(ln, 0, "unterminated subgraph title '[...]'"));
                }
            } else {
                (unquote(rest), Some(unquote(rest)))
            };
            let parent = cluster_stack.last().cloned();
            diagram.add_or_update_cluster(
                &key,
                label,
                Some("group"),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            cluster_stack.push(key);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "classDef") {
            let rest = rest.trim();
            if let Some((name, style)) = rest.split_once(char::is_whitespace) {
                class_defs.insert(name.trim().to_string(), style.trim().to_string());
            }
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "class") {
            let rest = rest.trim();
            if let Some((ids, class)) = rest.rsplit_once(char::is_whitespace) {
                let class = class.trim();
                for id in ids.split(',') {
                    let id = id.trim();
                    if !id.is_empty() && !class.is_empty() {
                        class_assignments.push((id.to_string(), class.to_string()));
                    }
                }
            }
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "style") {
            if let Some((id, style)) = rest.trim().split_once(char::is_whitespace) {
                node_styles.push((id.trim().to_string(), style.trim().to_string()));
            }
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "linkStyle") {
            let rest = rest.trim();
            if let Some((index_raw, style)) = rest.split_once(char::is_whitespace) {
                if let Ok(index) = index_raw.trim().parse::<usize>() {
                    link_styles.push((index, style.trim().to_string()));
                }
            }
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "click") {
            if let Some((id, rest)) = rest.trim().split_once(char::is_whitespace) {
                node_clicks.push((id.trim().to_string(), rest.trim().to_string()));
            }
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "direction") {
            let dir = rest.trim().to_ascii_uppercase();
            if let Some(cluster_key) = cluster_stack.last()
                && let Some(cluster) = diagram.cluster_mut(cluster_key)
            {
                cluster.body.insert("direction".to_string(), Attr::str(dir));
            } else if !dir.is_empty() {
                diagram.direction = Some(dir);
            }
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                diagram.title = Some(unquote(rest.trim()));
            }
            i += 1;
            continue;
        }
        if strip_keyword(text, "accTitle").is_some() || strip_keyword(text, "accDescr").is_some() {
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        let parent = cluster_stack.last().cloned();
        for (offset, stmt) in split_top_level(text, ';') {
            let trimmed = stmt.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lead = stmt.len() - stmt.trim_start().len();
            parse_flow_statement(diagram, ln, offset + lead, trimmed, parent.as_deref())?;
        }
        i += 1;
    }
    if let Some(key) = cluster_stack.last() {
        let (line, col) = diagram
            .cluster_index
            .get(key)
            .and_then(|&idx| diagram.clusters.get(idx))
            .map(|c| (c.line, c.col))
            .unwrap_or((1, 1));
        return Err(parse_error(line, col, format!("unclosed subgraph '{key}'")));
    }
    for (id, cls) in class_assignments {
        add_body_str_unique(diagram, &id, "mermaid_classes", &cls);
    }
    for (id, style) in node_styles {
        if let Some(node) = diagram.node_mut(&id) {
            node.body
                .insert("mermaid_style".to_string(), Attr::str(style));
        }
    }
    for (id, target) in node_clicks {
        if let Some(node) = diagram.node_mut(&id) {
            node.body
                .insert("mermaid_click".to_string(), Attr::str(target));
        }
    }
    for (index, style) in link_styles {
        if let Some(edge) = diagram.edges.get_mut(index) {
            edge.body
                .insert("mermaid_style".to_string(), Attr::str(style));
        }
    }
    if !class_defs.is_empty() {
        let map: BTreeMap<String, Attr> = class_defs
            .into_iter()
            .map(|(k, v)| (k, Attr::str(v)))
            .collect();
        diagram
            .metadata
            .insert("classDefs".to_string(), Attr::Dict(map));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// classDiagram
// ---------------------------------------------------------------------------

fn parse_class_member(raw: &str) -> Attr {
    let mut rest = raw.trim();
    let mut visibility: Option<&'static str> = None;
    let mut is_static = false;
    let mut is_abstract = false;
    loop {
        let Some(ch) = rest.chars().next() else { break };
        match ch {
            '+' => {
                visibility = Some("public");
                rest = rest.get(1..).unwrap_or("");
            }
            '-' => {
                visibility = Some("private");
                rest = rest.get(1..).unwrap_or("");
            }
            '#' => {
                visibility = Some("protected");
                rest = rest.get(1..).unwrap_or("");
            }
            '~' => {
                visibility = Some("package");
                rest = rest.get(1..).unwrap_or("");
            }
            '$' => {
                is_static = true;
                rest = rest.get(1..).unwrap_or("");
            }
            '*' => {
                is_abstract = true;
                rest = rest.get(1..).unwrap_or("");
            }
            _ => break,
        }
    }
    let rest = rest.trim();
    let mut map = BTreeMap::new();
    map.insert("raw".to_string(), Attr::str(raw.trim()));
    map.insert("kind".to_string(), Attr::str("field"));
    map.insert("static".to_string(), Attr::bool(is_static));
    map.insert("abstract".to_string(), Attr::bool(is_abstract));
    if let Some(vis) = visibility {
        map.insert("visibility".to_string(), Attr::str(vis));
    }
    if let Some(open) = find_char_outside_quotes(rest, 0, '(') {
        map.insert("kind".to_string(), Attr::str("method"));
        let name = rest.get(..open).unwrap_or("").trim();
        map.insert("name".to_string(), Attr::str(name));
        if let Some(close) = find_seq_outside_quotes(rest, open + 1, ")") {
            let params = rest.get(open + 1..close).unwrap_or("").trim();
            map.insert("params".to_string(), Attr::str(params));
            let ret = rest.get(close + 1..).unwrap_or("").trim();
            if !ret.is_empty() {
                map.insert("return_type".to_string(), Attr::str(ret));
            }
        } else {
            let params = rest.get(open + 1..).unwrap_or("").trim();
            map.insert("params".to_string(), Attr::str(params));
        }
    } else {
        let parts: Vec<&str> = rest.split_whitespace().collect();
        if parts.len() >= 2 {
            map.insert(
                "type".to_string(),
                Attr::str(parts[..parts.len() - 1].join(" ")),
            );
            map.insert(
                "name".to_string(),
                Attr::str(parts[parts.len() - 1].to_string()),
            );
        } else if let Some(name) = parts.first() {
            map.insert("name".to_string(), Attr::str(*name));
        }
    }
    Attr::Dict(map)
}

fn append_node_member(diagram: &mut SemanticDiagram, key: &str, member: Attr) {
    if let Some(node) = diagram.node_mut(key) {
        let entry = node
            .body
            .entry("fields".to_string())
            .or_insert_with(|| Attr::Array(Vec::new()));
        if let Attr::Array(items) = entry {
            items.push(member);
        } else {
            let old = entry.clone();
            *entry = Attr::Array(vec![old, member]);
        }
        if let Some(Attr::Array(items)) = node.body.get("fields") {
            let members = items.clone();
            node.extra_attrs
                .insert("member".to_string(), drawing_ir::features::members(members));
        }
    }
}

fn append_node_annotation(diagram: &mut SemanticDiagram, key: &str, annotation: &str) {
    add_body_str_unique(diagram, key, "annotations", annotation);
    if let Some(node) = diagram.node_mut(key) {
        let label = annotation.to_ascii_lowercase();
        if label == "interface"
            || label == "abstract"
            || label == "enumeration"
            || label == "service"
        {
            node.element_kind = "class".to_string();
        }
    }
}

fn parse_class_name_suffix(raw: &str) -> (String, Vec<String>) {
    if let Some((name, cls)) = raw.split_once(":::") {
        let classes = cls
            .split(',')
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        (unquote(name.trim()), classes)
    } else {
        (unquote(raw.trim()), Vec::new())
    }
}

const CLASS_OPS: &[&str] = &[
    "<|--", "--|>", "<|..", "..|>", "<-->", "<--", "-->", "*--", "--*", "o--", "--o", "..>", "<..",
    "..", "--",
];

fn find_class_op(s: &str) -> Option<(usize, &'static str)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    let mut escape = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escape {
            escape = false;
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if b == b'\\' {
                escape = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if let Some(q) = starts_quote(bytes, i) {
            quote = Some(q);
            i += 1;
            continue;
        }
        for &op in CLASS_OPS {
            if s.get(i..).is_some_and(|r| r.starts_with(op)) {
                return Some((i, op));
            }
        }
        i += 1;
    }
    None
}

fn looks_like_cardinality(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return false;
    }
    if (t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')) {
        return true;
    }
    t.chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '*' | '.' | '+' | '-'))
}

fn split_left_name_card(text: &str) -> (String, Option<String>) {
    let t = text.trim();
    if let Some((prefix, last)) = t.rsplit_once(char::is_whitespace) {
        let last = last.trim();
        if looks_like_cardinality(last) {
            return (unquote(prefix.trim()), Some(unquote(last)));
        }
    }
    (unquote(t), None)
}

fn split_right_card_name(text: &str) -> (Option<String>, String) {
    let t = text.trim();
    if let Some((first, rest)) = t.split_once(char::is_whitespace) {
        let first = first.trim();
        if looks_like_cardinality(first) {
            return (Some(unquote(first)), unquote(rest.trim()));
        }
    }
    (None, unquote(t))
}

fn class_relation_kind(op: &str) -> &'static str {
    match op {
        "<|--" | "--|>" => "generalization",
        "*--" | "--*" => "composition",
        "o--" | "--o" => "aggregation",
        "..>" | "<.." => "dependency",
        "<|.." | "..|>" => "realize",
        _ => "association",
    }
}

fn parse_class_relation(
    diagram: &mut SemanticDiagram,
    line: &PrepLine,
    text: &str,
) -> Result<bool, FrontendError> {
    let Some((op_idx, op)) = find_class_op(text) else {
        return Ok(false);
    };
    let left_raw = text.get(..op_idx).unwrap_or("").trim();
    let rest = text.get(op_idx + op.len()..).unwrap_or("").trim();
    if left_raw.is_empty() || rest.is_empty() {
        return Err(line_error(line, op_idx, "malformed class relationship"));
    }
    let (right_raw, label) = match find_char_outside_quotes(rest, 0, ':') {
        Some(colon) => (
            rest.get(..colon).unwrap_or("").trim(),
            Some(unquote(rest.get(colon + 1..).unwrap_or("").trim())),
        ),
        None => (rest, None),
    };
    let (left_name, left_card) = split_left_name_card(left_raw);
    let (right_card, right_name) = split_right_card_name(right_raw);
    if left_name.is_empty() || right_name.is_empty() {
        return Err(line_error(
            line,
            op_idx,
            "class relationship requires two class names",
        ));
    }
    let col = line.col_at(op_idx);
    diagram.add_or_update_node(
        &left_name,
        Some(left_name.clone()),
        None,
        Some("class"),
        None,
        line.no,
        col,
    );
    diagram.add_or_update_node(
        &right_name,
        Some(right_name.clone()),
        None,
        Some("class"),
        None,
        line.no,
        col,
    );
    let invert = op.starts_with('<') && !op.ends_with('>');
    let (from, to) = if invert {
        (right_name.clone(), left_name.clone())
    } else {
        (left_name.clone(), right_name.clone())
    };
    let mut edge = EdgeSpec::new(from, to, line.no, col);
    edge.label = label.filter(|s| !s.is_empty());
    edge.edge_kind = "relation".to_string();
    edge.relation_kind = class_relation_kind(op).to_string();
    edge.body
        .insert("mermaid_arrow".to_string(), Attr::str(op.to_string()));
    edge.body.insert(
        "mermaid_relation".to_string(),
        Attr::str(class_relation_kind(op)),
    );
    edge.body
        .insert("mermaid_source".to_string(), Attr::str(left_name));
    edge.body
        .insert("mermaid_target".to_string(), Attr::str(right_name));
    if let Some(card) = left_card {
        edge.body
            .insert("cardinality_source".to_string(), Attr::str(card));
    }
    if let Some(card) = right_card {
        edge.body
            .insert("cardinality_target".to_string(), Attr::str(card));
    }
    diagram.edges.push(edge);
    Ok(true)
}

pub(crate) fn parse_class(
    diagram: &mut SemanticDiagram,
    lines: &[PrepLine],
) -> Result<(), FrontendError> {
    let mut namespace_stack: Vec<String> = Vec::new();
    let mut note_counter = 0usize;
    let mut i = 0usize;
    while i < lines.len() {
        let ln = &lines[i];
        let text = ln.text.as_str();
        if text == "}" {
            if namespace_stack.pop().is_none() {
                return Err(line_error(ln, 0, "unexpected '}'"));
            }
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "classDef") {
            let _ = rest;
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "namespace") {
            let rest = rest.trim();
            let Some(open) = find_char_outside_quotes(rest, 0, '{') else {
                return Err(line_error(ln, 0, "namespace requires '{' block"));
            };
            let name = unquote(rest.get(..open).unwrap_or("").trim());
            let key = format!("namespace:{name}");
            let parent = namespace_stack.last().cloned();
            diagram.add_or_update_cluster(
                &key,
                Some(name),
                Some("group"),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            namespace_stack.push(key);
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "class") {
            let rest = rest.trim();
            if rest.is_empty() {
                return Err(line_error(ln, 0, "class declaration requires a name"));
            }
            if let Some(brace) = find_char_outside_quotes(rest, 0, '{') {
                let header = rest.get(..brace).unwrap_or("").trim();
                let (name, suffix_classes) = parse_class_name_suffix(header);
                if name.is_empty() {
                    return Err(line_error(ln, 0, "class declaration requires a name"));
                }
                let parent = namespace_stack.last().cloned();
                diagram.add_or_update_node(
                    &name,
                    Some(name.clone()),
                    None,
                    Some("class"),
                    parent.as_deref(),
                    ln.no,
                    ln.col,
                );
                for class in suffix_classes {
                    add_body_str_unique(diagram, &name, "mermaid_classes", &class);
                }
                let after = rest.get(brace + 1..).unwrap_or("").trim();
                let mut closed = false;
                if !after.is_empty() && after.starts_with('}') {
                    closed = true;
                    i += 1;
                } else {
                    let mut j = i + 1;
                    while j < lines.len() {
                        let block_line = &lines[j];
                        if block_line.text == "}" {
                            closed = true;
                            j += 1;
                            break;
                        }
                        if let Some(ann_raw) = block_line.text.strip_prefix("<<") {
                            if let Some(end) = ann_raw.find(">>") {
                                let annotation = ann_raw.get(..end).unwrap_or("").trim();
                                append_node_annotation(diagram, &name, annotation);
                            } else {
                                return Err(line_error(
                                    block_line,
                                    0,
                                    "unterminated <<annotation>>",
                                ));
                            }
                        } else {
                            append_node_member(
                                diagram,
                                &name,
                                parse_class_member(&block_line.text),
                            );
                        }
                        j += 1;
                    }
                    if !closed {
                        return Err(parse_error(
                            ln.no,
                            ln.col,
                            format!("unclosed class body for '{name}'"),
                        ));
                    }
                    i = j;
                }
                if closed && after.is_empty() {
                    // handled by block loop (i already advanced)
                }
                continue;
            }
            let (name, classes) = parse_class_name_suffix(rest);
            if name.is_empty() {
                return Err(line_error(ln, 0, "class declaration requires a name"));
            }
            let parent = namespace_stack.last().cloned();
            diagram.add_or_update_node(
                &name,
                Some(name.clone()),
                None,
                Some("class"),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            for class in classes {
                add_body_str_unique(diagram, &name, "mermaid_classes", &class);
            }
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "note") {
            let rest = rest.trim();
            let (prefix, body_raw) = if let Some(colon) = find_char_outside_quotes(rest, 0, ':') {
                (
                    rest.get(..colon).unwrap_or("").trim(),
                    rest.get(colon + 1..).unwrap_or("").trim(),
                )
            } else if let Some(quote) = rest.find('"').or_else(|| rest.find('\'')) {
                (
                    rest.get(..quote).unwrap_or("").trim(),
                    rest.get(quote..).unwrap_or("").trim(),
                )
            } else {
                return Err(line_error(
                    ln,
                    0,
                    "class note requires quoted text or ':' separator",
                ));
            };
            let body_text = unquote(body_raw);
            let target = prefix
                .strip_prefix("for ")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let key = format!("note-{note_counter}");
            note_counter += 1;
            diagram.add_or_update_node(
                &key,
                Some(body_text.clone()),
                None,
                Some("note"),
                namespace_stack.last().map(String::as_str),
                ln.no,
                ln.col,
            );
            let mut nmap = BTreeMap::new();
            nmap.insert("text".to_string(), Attr::str(body_text));
            if let Some(target) = target {
                nmap.insert("target".to_string(), Attr::str(target));
            }
            if let Some(node) = diagram.node_mut(&key) {
                node.extra_attrs
                    .insert("note".to_string(), Attr::Dict(nmap));
            }
            i += 1;
            continue;
        }
        if let Some(after) = text.strip_prefix("<<") {
            if let Some(end) = after.find(">>") {
                let annotation = after.get(..end).unwrap_or("").trim().to_string();
                let rest = after.get(end + 2..).unwrap_or("").trim();
                if rest.is_empty() {
                    return Err(line_error(ln, 0, "annotation requires a class name"));
                }
                let (name, _classes) = parse_class_name_suffix(rest);
                diagram.add_or_update_node(
                    &name,
                    Some(name.clone()),
                    None,
                    Some("class"),
                    namespace_stack.last().map(String::as_str),
                    ln.no,
                    ln.col,
                );
                append_node_annotation(diagram, &name, &annotation);
                i += 1;
                continue;
            }
            return Err(line_error(ln, 0, "unterminated <<annotation>>"));
        }
        if parse_class_relation(diagram, ln, text)? {
            i += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                diagram.title = Some(unquote(rest.trim()));
            }
            i += 1;
            continue;
        }
        if strip_keyword(text, "direction").is_some()
            || strip_keyword(text, "style").is_some()
            || strip_keyword(text, "cssClass").is_some()
            || strip_keyword(text, "click").is_some()
            || strip_keyword(text, "link").is_some()
            || strip_keyword(text, "callback").is_some()
            || strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
        {
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        if let Some(colon) = find_char_outside_quotes(text, 0, ':') {
            let class_name = unquote(text.get(..colon).unwrap_or("").trim());
            let member_raw = text.get(colon + 1..).unwrap_or("").trim();
            if class_name.is_empty() || member_raw.is_empty() {
                return Err(line_error(ln, 0, "malformed class member declaration"));
            }
            diagram.add_or_update_node(
                &class_name,
                Some(class_name.clone()),
                None,
                Some("class"),
                namespace_stack.last().map(String::as_str),
                ln.no,
                ln.col,
            );
            let member = parse_class_member(member_raw);
            append_node_member(diagram, &class_name, member);
            i += 1;
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unrecognized classDiagram statement '{}'", ln.text),
        ));
    }
    if !namespace_stack.is_empty() {
        for key in namespace_stack {
            if let Some(cluster) = diagram.cluster_mut(&key) {
                let _ = cluster;
            }
        }
        return Err(parse_error(
            lines.last().map(|l| l.no).unwrap_or(1),
            1,
            "unclosed namespace block",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// stateDiagram / stateDiagram-v2
// ---------------------------------------------------------------------------

fn parse_state_decl(header: &str) -> (Option<String>, String, Option<String>) {
    let header = header.trim();
    if let Some(after_quote) = header.strip_prefix('"') {
        if let Some(close) = after_quote.find('"') {
            let label = after_quote.get(..close).unwrap_or("").to_string();
            let rest = after_quote.get(close + 1..).unwrap_or("").trim();
            if let Some(id) = rest.strip_prefix("as ") {
                return (Some(label), unquote(id.trim()), None);
            }
        }
    }
    if let Some(ann_start) = header.find("<<") {
        if let Some(ann_end) = header.get(ann_start + 2..).and_then(|r| r.find(">>")) {
            let ann = header
                .get(ann_start + 2..ann_start + 2 + ann_end)
                .unwrap_or("")
                .trim()
                .to_string();
            let name = header.get(..ann_start).unwrap_or("").trim();
            return (None, unquote(name), Some(ann));
        }
    }
    (None, unquote(header), None)
}

fn ensure_state_node(
    diagram: &mut SemanticDiagram,
    key: &str,
    label: Option<String>,
    parent: Option<&str>,
    stereotype: Option<&str>,
    line: u32,
    col: u32,
) -> String {
    let label = label.unwrap_or_else(|| key.to_string());
    diagram.add_or_update_node(
        key,
        Some(label.clone()),
        stereotype.map(str::to_string),
        Some("state"),
        parent,
        line,
        col,
    );
    if let Some(node) = diagram.node_mut(key) {
        let mut smap = BTreeMap::new();
        smap.insert("kind".to_string(), Attr::str("state"));
        if let Some(st) = stereotype {
            smap.insert("stereotype".to_string(), Attr::str(st));
        }
        node.extra_attrs
            .insert("state".to_string(), Attr::Dict(smap));
        if let Some(st) = stereotype {
            node.body
                .insert("mermaid_stereotype".to_string(), Attr::str(st));
        }
    }
    key.to_string()
}

fn state_pseudo_node(
    diagram: &mut SemanticDiagram,
    role: &str,
    scope: Option<&str>,
    line: u32,
    col: u32,
) -> String {
    let scope_name = scope.unwrap_or("root");
    let key = format!("[*]:{role}:{scope_name}");
    diagram.add_or_update_node(
        &key,
        Some("[*]".to_string()),
        Some(role.to_string()),
        Some("state"),
        scope,
        line,
        col,
    );
    if let Some(node) = diagram.node_mut(&key) {
        let mut smap = BTreeMap::new();
        smap.insert("kind".to_string(), Attr::str(role));
        smap.insert("pseudo".to_string(), Attr::bool(true));
        node.extra_attrs
            .insert("state".to_string(), Attr::Dict(smap));
        node.body
            .insert("mermaid_role".to_string(), Attr::str(role));
    }
    key
}

fn preprocess_state_lines(lines: &[PrepLine]) -> Vec<PrepLine> {
    let mut out = Vec::with_capacity(lines.len());
    let mut i = 0usize;
    while i < lines.len() {
        let ln = &lines[i];
        let text = ln.text.as_str();
        if strip_keyword(text, "state").is_some() {
            let has_brace = find_char_outside_quotes(text, 0, '{').is_some();
            let mut j = i + 1;
            if !has_brace {
                while j < lines.len() && lines[j].text.is_empty() {
                    j += 1;
                }
                if j < lines.len() && lines[j].text == "{" {
                    let mut merged = ln.clone();
                    merged.text = format!("{text} {{");
                    out.push(merged);
                    i = j + 1;
                    continue;
                }
            }
        }
        if strip_keyword(text, "note").is_some() && find_char_outside_quotes(text, 0, ':').is_none()
        {
            let trimmed = text.trim();
            if trimmed != "end note" {
                let mut body = Vec::new();
                let mut j = i + 1;
                while j < lines.len() && lines[j].text.trim() != "end note" {
                    body.push(lines[j].text.trim().to_string());
                    j += 1;
                }
                if j < lines.len() && lines[j].text.trim() == "end note" {
                    let mut merged = ln.clone();
                    merged.text = format!(
                        "{} : {}",
                        trimmed,
                        body.join(
                            "
"
                        )
                    );
                    out.push(merged);
                    i = j + 1;
                    continue;
                }
            }
        }
        if text.trim() == "end note" {
            i += 1;
            continue;
        }
        out.push(ln.clone());
        i += 1;
    }
    out
}

pub(crate) fn parse_state(
    diagram: &mut SemanticDiagram,
    lines: &[PrepLine],
) -> Result<(), FrontendError> {
    let lines = preprocess_state_lines(lines);
    let lines = &lines[..];
    let mut state_stack: Vec<String> = Vec::new();
    let mut note_counter = 0usize;
    let mut transition_counter = 0usize;
    for ln in lines {
        let text = ln.text.as_str();
        if text == "}" {
            if state_stack.pop().is_none() {
                return Err(line_error(ln, 0, "unexpected '}' without composite state"));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "state") {
            let rest = rest.trim();
            if rest.is_empty() {
                return Err(line_error(ln, 0, "state declaration requires a name"));
            }
            let parent = state_stack.last().cloned();
            if let Some(brace) = find_char_outside_quotes(rest, 0, '{') {
                let header = rest.get(..brace).unwrap_or("").trim();
                let (label, mut key, stereotype) = parse_state_decl(header);
                if key.is_empty() {
                    key = format!("state-{transition_counter}");
                }
                ensure_state_node(
                    diagram,
                    &key,
                    label.clone(),
                    parent.as_deref(),
                    stereotype.as_deref(),
                    ln.no,
                    ln.col,
                );
                let cluster_key = format!("state:{key}");
                diagram.add_or_update_cluster(
                    &cluster_key,
                    Some(label.unwrap_or_else(|| key.clone())),
                    Some("state"),
                    parent.as_deref(),
                    ln.no,
                    ln.col,
                );
                if let Some(node) = diagram.node_mut(&key) {
                    node.body
                        .insert("mermaid_composite".to_string(), Attr::bool(true));
                }
                state_stack.push(cluster_key);
                continue;
            }
            let (label, key, stereotype) = parse_state_decl(rest);
            if key.is_empty() {
                return Err(line_error(ln, 0, "state declaration requires a name"));
            }
            ensure_state_node(
                diagram,
                &key,
                label,
                parent.as_deref(),
                stereotype.as_deref(),
                ln.no,
                ln.col,
            );
            continue;
        }
        if let Some(rest) = strip_keyword(text, "note") {
            let rest = rest.trim();
            let Some(colon) = find_char_outside_quotes(rest, 0, ':') else {
                return Err(line_error(ln, 0, "state note requires ':' separator"));
            };
            let before = rest.get(..colon).unwrap_or("").trim();
            let body_text = unquote(rest.get(colon + 1..).unwrap_or("").trim());
            let mut words = before.splitn(3, char::is_whitespace);
            let first = words.next().unwrap_or("");
            let second = words.next().unwrap_or("");
            let (position, target) = if matches!(first, "left" | "right") && second == "of" {
                (
                    first.to_string(),
                    words.next().unwrap_or("").trim().to_string(),
                )
            } else {
                ("over".to_string(), before.to_string())
            };
            let key = format!("note-{note_counter}");
            note_counter += 1;
            let parent = state_stack.last().cloned();
            diagram.add_or_update_node(
                &key,
                Some(body_text.clone()),
                None,
                Some("note"),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            let mut nmap = BTreeMap::new();
            nmap.insert("text".to_string(), Attr::str(body_text));
            nmap.insert("position".to_string(), Attr::str(position));
            nmap.insert("target".to_string(), Attr::str(target));
            if let Some(node) = diagram.node_mut(&key) {
                node.extra_attrs
                    .insert("note".to_string(), Attr::Dict(nmap));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                diagram.title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "direction") {
            let dir = rest.trim().to_ascii_uppercase();
            if let Some(cluster_key) = state_stack.last()
                && let Some(cluster) = diagram.cluster_mut(cluster_key)
            {
                cluster.body.insert("direction".to_string(), Attr::str(dir));
            } else if !dir.is_empty() {
                diagram.direction = Some(dir);
            }
            apply_directive(diagram, ln);
            continue;
        }
        if strip_keyword(text, "classDef").is_some()
            || strip_keyword(text, "class").is_some()
            || strip_keyword(text, "style").is_some()
            || strip_keyword(text, "click").is_some()
            || strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
        {
            apply_directive(diagram, ln);
            continue;
        }
        if text == "--" || text.starts_with("-- ") {
            apply_directive(diagram, ln);
            continue;
        }
        let arrow = find_seq_outside_quotes(text, 0, "-->")
            .map(|i| (i, "-->"))
            .or_else(|| find_seq_outside_quotes(text, 0, "->").map(|i| (i, "->")));
        let Some((arrow_idx, arrow_str)) = arrow else {
            let scope = state_stack.last().cloned();
            let (left, desc) = match find_char_outside_quotes(text, 0, ':') {
                Some(colon) => (
                    text.get(..colon).unwrap_or("").trim(),
                    Some(unquote(text.get(colon + 1..).unwrap_or("").trim())),
                ),
                None => (text.trim(), None),
            };
            if left.is_empty() {
                return Err(line_error(
                    ln,
                    0,
                    format!("unrecognized stateDiagram statement '{}'", text),
                ));
            }
            let key = unquote(left);
            ensure_state_node(
                diagram,
                &key,
                desc.filter(|s| !s.is_empty()),
                scope.as_deref(),
                None,
                ln.no,
                ln.col,
            );
            continue;
        };
        let left_raw = text.get(..arrow_idx).unwrap_or("").trim();
        let rest = text.get(arrow_idx + arrow_str.len()..).unwrap_or("").trim();
        if left_raw.is_empty() || rest.is_empty() {
            return Err(line_error(
                ln,
                arrow_idx,
                "state transition requires source and target",
            ));
        }
        let (right_raw, label) = match find_char_outside_quotes(rest, 0, ':') {
            Some(colon) => (
                rest.get(..colon).unwrap_or("").trim(),
                Some(unquote(rest.get(colon + 1..).unwrap_or("").trim())),
            ),
            None => (rest, None),
        };
        let scope = state_stack.last().cloned();
        let col = ln.col_at(arrow_idx);
        let left_key = if left_raw == "[*]" {
            state_pseudo_node(diagram, "initial", scope.as_deref(), ln.no, col)
        } else {
            let key = unquote(left_raw);
            ensure_state_node(diagram, &key, None, scope.as_deref(), None, ln.no, col)
        };
        let right_key = if right_raw == "[*]" {
            state_pseudo_node(diagram, "final", scope.as_deref(), ln.no, col)
        } else {
            let key = unquote(right_raw);
            ensure_state_node(diagram, &key, None, scope.as_deref(), None, ln.no, col)
        };
        let mut edge = EdgeSpec::new(left_key, right_key, ln.no, col);
        edge.label = label.filter(|s| !s.is_empty());
        edge.edge_kind = "directed".to_string();
        edge.relation_kind = "association".to_string();
        edge.body
            .insert("mermaid_arrow".to_string(), Attr::str(arrow_str));
        edge.body.insert(
            "mermaid_transition".to_string(),
            Attr::int(transition_counter as i64),
        );
        if let Some(scope) = scope {
            edge.body
                .insert("mermaid_scope".to_string(), Attr::str(scope));
        }
        let mut smap = BTreeMap::new();
        smap.insert("kind".to_string(), Attr::str("transition"));
        smap.insert("source".to_string(), Attr::str(left_raw));
        smap.insert("target".to_string(), Attr::str(right_raw));
        if let Some(label) = &edge.label {
            smap.insert("label".to_string(), Attr::str(label.clone()));
        }
        edge.extra_attrs
            .insert("state".to_string(), Attr::Dict(smap));
        diagram.edges.push(edge);
        transition_counter += 1;
    }
    if let Some(key) = state_stack.last() {
        let (line, col) = diagram
            .cluster_index
            .get(key)
            .and_then(|&idx| diagram.clusters.get(idx))
            .map(|c| (c.line, c.col))
            .unwrap_or((1, 1));
        return Err(parse_error(
            line,
            col,
            format!("unclosed composite state cluster '{key}'"),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// sequenceDiagram
// ---------------------------------------------------------------------------

struct SeqMessage {
    left: String,
    arrow: String,
    activation: Option<char>,
    right: String,
    label: String,
    source_circle: bool,
    target_circle: bool,
}

fn parse_seq_message(text: &str) -> Option<SeqMessage> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    let mut escape = false;
    let mut found: Option<(usize, usize, String)> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if escape {
            escape = false;
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if b == b'\\' {
                escape = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if let Some(q) = starts_quote(bytes, i) {
            quote = Some(q);
            i += 1;
            continue;
        }
        if matches!(b, b'-' | b'<' | b'>' | b'|' | b'/' | b'\\') {
            let start = i;
            let mut j = i;
            while j < bytes.len() {
                let c = bytes[j];
                if c == b'-' && j > start && matches!(bytes[j - 1], b'>' | b'x' | b')') {
                    break;
                }
                if matches!(c, b'-' | b'<' | b'>' | b'|' | b'/' | b'\\') {
                    j += 1;
                    continue;
                }
                if matches!(c, b'x' | b')') && j > start && bytes[j - 1] == b'-' {
                    j += 1;
                    continue;
                }
                break;
            }
            let tok = text.get(start..j).unwrap_or("");
            if j - start >= 2
                && (tok.contains('-')
                    || tok.contains('<')
                    || tok.contains('>')
                    || tok.contains('|')
                    || tok.contains('/')
                    || tok.contains('\\'))
            {
                found = Some((start, j, tok.to_string()));
                break;
            }
            i = j.max(i + 1);
            continue;
        }
        i += 1;
    }
    let (arrow_idx, arrow_end, arrow) = found?;
    let mut left_raw = text.get(..arrow_idx).unwrap_or("").trim();
    let mut rest = text.get(arrow_end..).unwrap_or("").trim();
    let mut source_circle = false;
    let mut target_circle = false;
    if left_raw.ends_with("()") {
        source_circle = true;
        left_raw = left_raw
            .get(..left_raw.len().saturating_sub(2))
            .unwrap_or("")
            .trim_end();
    }
    let mut activation = None;
    if rest.starts_with('+') || rest.starts_with('-') {
        activation = rest.chars().next();
        rest = rest.get(1..).unwrap_or("").trim();
    }
    if rest.starts_with("()") {
        target_circle = true;
        rest = rest.get(2..).unwrap_or("").trim();
    }
    let left = unquote(left_raw);
    if left.is_empty() {
        return None;
    }
    let (right_raw, label) = match find_char_outside_quotes(rest, 0, ':') {
        Some(colon) => (
            rest.get(..colon).unwrap_or("").trim(),
            unquote(rest.get(colon + 1..).unwrap_or("").trim()),
        ),
        None => (rest, String::new()),
    };
    let right = unquote(right_raw);
    if right.is_empty() {
        return None;
    }
    Some(SeqMessage {
        left,
        arrow,
        activation,
        right,
        label,
        source_circle,
        target_circle,
    })
}

fn ensure_participant(
    diagram: &mut SemanticDiagram,
    id: &str,
    label: Option<String>,
    kind: &str,
    parent: Option<&str>,
    line: u32,
    col: u32,
) -> String {
    let existing = diagram.node_index.contains_key(id);
    diagram.add_or_update_node(
        id,
        label,
        None,
        if existing { None } else { Some(kind) },
        parent,
        line,
        col,
    );
    if let Some(node) = diagram.node_mut(id) {
        if node.body.contains_key("mermaid_participant_kind") {
            if !existing {
                node.body
                    .insert("mermaid_participant_kind".to_string(), Attr::str(kind));
            }
        } else {
            node.body
                .insert("mermaid_participant_kind".to_string(), Attr::str(kind));
        }
        let seq = node
            .extra_attrs
            .entry("sequence".to_string())
            .or_insert_with(|| drawing_ir::features::sequence_participant(kind));
        if let Attr::Dict(map) = seq {
            map.insert("kind".to_string(), Attr::str("participant"));
            map.insert("participant".to_string(), Attr::str(kind));
        }
    }
    id.to_string()
}

fn current_seq_cluster(blocks: &[(String, String)]) -> Option<String> {
    blocks.last().map(|(_, key)| key.clone())
}

fn nearest_fragment_cluster(blocks: &[(String, String)]) -> Option<String> {
    blocks
        .iter()
        .rev()
        .find(|(kind, _)| kind == "fragment" || kind == "box")
        .map(|(_, key)| key.clone())
}

fn parse_participant_decl(text: &str) -> Option<(bool, String, String, String)> {
    let (created, rest) = if let Some(rest) = strip_keyword(text, "create") {
        (true, rest.trim())
    } else {
        (false, text.trim())
    };
    let (kind, rest) = if let Some(rest) = strip_keyword(rest, "participant") {
        ("lifeline", rest.trim())
    } else if let Some(rest) = strip_keyword(rest, "actor") {
        ("actor", rest.trim())
    } else {
        return None;
    };
    if rest.is_empty() {
        return Some((created, kind.to_string(), String::new(), String::new()));
    }
    let (id_part, after_id) = match rest.split_once(char::is_whitespace) {
        Some((id, rest2)) => (id.trim(), rest2.trim()),
        None => (rest, ""),
    };
    let id = unquote(id_part);
    let label = if let Some(after_as) = strip_keyword(after_id, "as") {
        unquote(after_as.trim())
    } else {
        id.clone()
    };
    Some((created, kind.to_string(), id, label))
}

fn push_activation(diagram: &mut SemanticDiagram, participant: &str, kind: &str, index: usize) {
    if let Some(node) = diagram.node_mut(participant) {
        let item = dict_from([
            ("action", Attr::str(kind)),
            ("index", Attr::int(index as i64)),
        ]);
        let seq = node
            .extra_attrs
            .entry("sequence".to_string())
            .or_insert_with(|| drawing_ir::features::sequence_participant("lifeline"));
        if let Attr::Dict(map) = seq {
            match map
                .entry("activation".to_string())
                .or_insert_with(|| Attr::Array(Vec::new()))
            {
                Attr::Array(items) => items.push(item),
                other => {
                    let old = other.clone();
                    *other = Attr::Array(vec![old, item]);
                }
            }
        }
    }
}

pub(crate) fn parse_sequence(
    diagram: &mut SemanticDiagram,
    lines: &[PrepLine],
) -> Result<(), FrontendError> {
    let mut blocks: Vec<(String, String)> = Vec::new();
    let mut fragment_sections: BTreeMap<String, usize> = BTreeMap::new();
    let mut fragment_counter = 0usize;
    let mut box_counter = 0usize;
    let mut note_counter = 0usize;
    let mut message_counter = 0usize;
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "participant")
            .map(|r| (r, "lifeline"))
            .or_else(|| strip_keyword(text, "actor").map(|r| (r, "actor")))
        {
            let (rest, kind) = rest;
            let rest = rest.trim();
            let (id_part, after_id) = match rest.split_once(char::is_whitespace) {
                Some((id, rest2)) => (id.trim(), rest2.trim()),
                None => (rest, ""),
            };
            let id = unquote(id_part);
            if id.is_empty() {
                return Err(line_error(ln, 0, "participant declaration requires an id"));
            }
            let label = if let Some(after_as) = strip_keyword(after_id, "as") {
                unquote(after_as.trim())
            } else {
                id.clone()
            };
            let parent = current_seq_cluster(&blocks);
            ensure_participant(
                diagram,
                &id,
                Some(label),
                kind,
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            continue;
        }
        if let Some(rest) = strip_keyword(text, "create") {
            let candidate = rest.trim().to_string();
            if let Some((_created, kind, id, label)) = parse_participant_decl(&candidate) {
                if id.is_empty() {
                    return Err(line_error(ln, 0, "create participant requires an id"));
                }
                let parent = current_seq_cluster(&blocks);
                ensure_participant(
                    diagram,
                    &id,
                    Some(label),
                    &kind,
                    parent.as_deref(),
                    ln.no,
                    ln.col,
                );
                if let Some(node) = diagram.node_mut(&id) {
                    node.body.insert("created".to_string(), Attr::bool(true));
                }
                continue;
            }
        }
        if let Some(rest) = strip_keyword(text, "destroy") {
            let id = unquote(rest.trim());
            if id.is_empty() {
                return Err(line_error(ln, 0, "destroy requires a participant id"));
            }
            diagram.ensure_node(&id, ln.no, ln.col);
            if let Some(node) = diagram.node_mut(&id) {
                node.body.insert("destroyed".to_string(), Attr::bool(true));
            }
            continue;
        }
        if let Some(rest) =
            strip_keyword(text, "activate").or_else(|| strip_keyword(text, "deactivate"))
        {
            let is_activate = text
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("activate");
            let id = unquote(rest.trim());
            if id.is_empty() {
                return Err(line_error(ln, 0, "activation requires a participant id"));
            }
            diagram.ensure_node(&id, ln.no, ln.col);
            push_activation(
                diagram,
                &id,
                if is_activate {
                    "activate"
                } else {
                    "deactivate"
                },
                message_counter.saturating_sub(1),
            );
            continue;
        }
        if let Some(rest) = strip_keyword(text, "autonumber") {
            let _ = rest;
            diagram
                .metadata
                .insert("autonumber".to_string(), Attr::bool(true));
            apply_directive(diagram, ln);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "box") {
            let rest = rest.trim();
            let (color, title) = if rest.to_ascii_lowercase().starts_with("rgb(")
                || rest.to_ascii_lowercase().starts_with("rgba(")
            {
                if let Some(close) = rest.find(')') {
                    (
                        rest.get(..=close).unwrap_or("").to_string(),
                        rest.get(close + 1..).unwrap_or("").trim().to_string(),
                    )
                } else {
                    (rest.to_string(), String::new())
                }
            } else if let Some((first, after)) = rest.split_once(char::is_whitespace) {
                (first.trim().to_string(), after.trim().to_string())
            } else {
                (rest.to_string(), String::new())
            };
            let key = format!("box-{box_counter}");
            box_counter += 1;
            let label = if title.is_empty() {
                color.clone()
            } else {
                title.clone()
            };
            diagram.add_or_update_cluster(&key, Some(label), Some("group"), None, ln.no, ln.col);
            if let Some(cluster) = diagram.cluster_mut(&key) {
                if !color.is_empty() {
                    cluster
                        .body
                        .insert("box_color".to_string(), Attr::str(color));
                }
                if !title.is_empty() {
                    cluster.body.insert("title".to_string(), Attr::str(title));
                }
            }
            blocks.push(("box".to_string(), key));
            continue;
        }
        if text.eq_ignore_ascii_case("end") {
            if blocks.pop().is_none() {
                return Err(line_error(ln, 0, "unexpected 'end' in sequenceDiagram"));
            }
            continue;
        }
        let fragment_keyword = [
            "alt", "opt", "loop", "par_over", "par", "critical", "break", "rect",
        ]
        .iter()
        .find_map(|kw| strip_keyword(text, kw).map(|rest| (*kw, rest)));
        if let Some((frag_kind, rest)) = fragment_keyword {
            let key = format!("fragment-{fragment_counter}");
            fragment_counter += 1;
            let parent = blocks
                .iter()
                .rev()
                .find(|(kind, _)| kind == "fragment" || kind == "box")
                .map(|(_, key)| key.clone());
            let kind = if frag_kind == "rect" {
                "group"
            } else {
                "combined_fragment"
            };
            diagram.add_or_update_cluster(
                &key,
                Some(if rest.trim().is_empty() {
                    frag_kind.to_string()
                } else {
                    rest.trim().to_string()
                }),
                Some(kind),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            if let Some(cluster) = diagram.cluster_mut(&key) {
                cluster.fragment_kind = Some(frag_kind.to_string());
                if !rest.trim().is_empty() {
                    cluster.fragment_guards.push(rest.trim().to_string());
                }
            }
            fragment_sections.insert(key.clone(), 0);
            blocks.push(("fragment".to_string(), key));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "else")
            .or_else(|| strip_keyword(text, "and"))
            .or_else(|| strip_keyword(text, "option"))
        {
            let guard = rest.trim().to_string();
            let key = blocks
                .iter()
                .rev()
                .find(|(kind, _)| kind == "fragment")
                .map(|(_, key)| key.clone());
            match key {
                Some(key) => {
                    if let Some(cluster) = diagram.cluster_mut(&key) {
                        cluster.fragment_guards.push(guard);
                    }
                    *fragment_sections.entry(key).or_insert(0) += 1;
                }
                None => {
                    return Err(line_error(
                        ln,
                        0,
                        "sequence fragment section without open fragment",
                    ));
                }
            }
            apply_directive(diagram, ln);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "note") {
            let rest = rest.trim();
            let Some(colon) = find_char_outside_quotes(rest, 0, ':') else {
                return Err(line_error(ln, 0, "sequence note requires ':' separator"));
            };
            let before = rest.get(..colon).unwrap_or("").trim();
            let body_text = unquote(rest.get(colon + 1..).unwrap_or("").trim());
            let lower_before = before.to_ascii_lowercase();
            let (position, targets_raw) = if let Some(t) = lower_before.strip_prefix("right of ") {
                ("right", before.get(before.len() - t.len()..).unwrap_or(""))
            } else if let Some(t) = lower_before.strip_prefix("left of ") {
                ("left", before.get(before.len() - t.len()..).unwrap_or(""))
            } else if let Some(t) = lower_before.strip_prefix("over ") {
                ("over", before.get(before.len() - t.len()..).unwrap_or(""))
            } else {
                return Err(line_error(
                    ln,
                    0,
                    "sequence note expects 'right of', 'left of' or 'over'",
                ));
            };
            let targets: Vec<String> = targets_raw
                .split(',')
                .map(|t| unquote(t.trim()))
                .filter(|t| !t.is_empty())
                .collect();
            let key = format!("note-{note_counter}");
            note_counter += 1;
            let parent = nearest_fragment_cluster(&blocks);
            diagram.add_or_update_node(
                &key,
                Some(body_text.clone()),
                None,
                Some("note"),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            let mut nmap = BTreeMap::new();
            nmap.insert("text".to_string(), Attr::str(body_text));
            nmap.insert("position".to_string(), Attr::str(position));
            nmap.insert(
                "targets".to_string(),
                Attr::Array(targets.iter().map(|t| Attr::str(t.clone())).collect()),
            );
            nmap.insert("index".to_string(), Attr::int(note_counter as i64));
            if let Some(node) = diagram.node_mut(&key) {
                node.extra_attrs
                    .insert("note".to_string(), Attr::Dict(nmap));
                if let Some(parent) = &parent {
                    node.body
                        .insert("mermaid_scope".to_string(), Attr::str(parent.clone()));
                }
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                diagram.title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if strip_keyword(text, "link").is_some()
            || strip_keyword(text, "links").is_some()
            || strip_keyword(text, "properties").is_some()
            || strip_keyword(text, "details").is_some()
            || strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "hideFootbox").is_some()
        {
            apply_directive(diagram, ln);
            continue;
        }
        if let Some(msg) = parse_seq_message(text) {
            let parent = nearest_fragment_cluster(&blocks);
            let col = line_col_at_text(ln, text, msg.arrow.as_str());
            ensure_participant(diagram, &msg.left, None, "lifeline", None, ln.no, col);
            ensure_participant(diagram, &msg.right, None, "lifeline", None, ln.no, col);
            let reply = msg.arrow.starts_with("--") || msg.arrow.starts_with("<<--");
            let is_async = msg.arrow.contains(')');
            let is_destroy = msg.arrow.contains('x');
            let mut edge = EdgeSpec::new(msg.left.clone(), msg.right.clone(), ln.no, col);
            edge.label = if msg.label.is_empty() {
                None
            } else {
                Some(msg.label.clone())
            };
            edge.edge_kind = "message".to_string();
            edge.relation_kind = "association".to_string();
            edge.body
                .insert("mermaid_arrow".to_string(), Attr::str(msg.arrow.clone()));
            if msg.source_circle {
                edge.body
                    .insert("mermaid_source_circle".to_string(), Attr::bool(true));
            }
            if msg.target_circle {
                edge.body
                    .insert("mermaid_target_circle".to_string(), Attr::bool(true));
            }
            if let Some(frag) = &parent {
                edge.body
                    .insert("mermaid_scope".to_string(), Attr::str(frag.clone()));
                let mut fragment_meta = BTreeMap::new();
                fragment_meta.insert(
                    "fragment_section".to_string(),
                    Attr::int(*fragment_sections.get(frag).unwrap_or(&0) as i64),
                );
                edge.body
                    .insert("mermaid_metadata".to_string(), Attr::Dict(fragment_meta));
            }
            let kind = if is_destroy {
                "destroy"
            } else if reply {
                "reply"
            } else if is_async {
                "async"
            } else {
                "message"
            };
            let activation = msg.activation.map(|activation| {
                if activation == '+' {
                    "activate"
                } else {
                    "deactivate"
                }
            });
            let destroy = is_destroy.then_some("target");
            let seq = drawing_ir::features::sequence_message(
                kind,
                Some(msg.arrow.as_str()),
                reply,
                Some(message_counter as i64),
                activation,
                destroy,
            );
            if let Some(act) = activation {
                push_activation(diagram, &msg.right, act, message_counter);
                edge.body
                    .insert("mermaid_activation".to_string(), Attr::str(act));
            }
            if is_destroy && let Some(node) = diagram.node_mut(&msg.right) {
                node.body.insert("destroyed".to_string(), Attr::bool(true));
            }
            edge.extra_attrs.insert("sequence".to_string(), seq);
            diagram.edges.push(edge);
            message_counter += 1;
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unrecognized sequenceDiagram statement '{}'", text),
        ));
    }
    if let Some((kind, key)) = blocks.last() {
        let (line, col) = diagram
            .cluster_index
            .get(key)
            .and_then(|&idx| diagram.clusters.get(idx))
            .map(|c| (c.line, c.col))
            .unwrap_or((1, 1));
        return Err(parse_error(
            line,
            col,
            format!("unclosed sequence {kind} '{key}'"),
        ));
    }
    Ok(())
}

fn line_col_at_text(ln: &PrepLine, text: &str, needle: &str) -> u32 {
    if let Some(idx) = find_seq_outside_quotes(text, 0, needle) {
        ln.col_at(idx)
    } else {
        ln.col
    }
}

// ---------------------------------------------------------------------------
// erDiagram
// ---------------------------------------------------------------------------

fn tokenize_quoted(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        if chars[i] == '"' || chars[i] == '\'' {
            let quote = chars[i];
            i += 1;
            let mut s = String::new();
            while i < chars.len() {
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    s.push(chars[i]);
                    i += 1;
                    continue;
                }
                s.push(chars[i]);
                i += 1;
            }
            out.push(s);
        } else {
            let mut s = String::new();
            while i < chars.len() && !chars[i].is_whitespace() {
                s.push(chars[i]);
                i += 1;
            }
            out.push(s);
        }
    }
    out
}

fn parse_er_attribute(raw: &str) -> Attr {
    let tokens = tokenize_quoted(raw);
    let mut map = BTreeMap::new();
    map.insert("raw".to_string(), Attr::str(raw.trim()));
    let attr_type = tokens.first().cloned().unwrap_or_default();
    let attr_name = tokens.get(1).cloned().unwrap_or_default();
    map.insert("type".to_string(), Attr::str(attr_type));
    map.insert("name".to_string(), Attr::str(attr_name));
    let mut keys = Vec::new();
    let mut comments = Vec::new();
    for token in tokens.iter().skip(2) {
        let mut matched_key = false;
        for part in token.split(',') {
            let part = part.trim();
            if matches!(part, "PK" | "FK" | "UK") {
                keys.push(Attr::str(part));
                matched_key = true;
            }
        }
        if !matched_key && token != tokens.get(1).unwrap_or(token) {
            comments.push(token.clone());
        }
    }
    if !keys.is_empty() {
        map.insert("keys".to_string(), Attr::Array(keys));
    }
    if !comments.is_empty() {
        map.insert("comment".to_string(), Attr::str(comments.join(" ")));
    }
    Attr::Dict(map)
}

fn er_cardinality_left(tok: &str) -> String {
    match tok {
        "||" => "exactly_one",
        "|o" => "zero_or_one",
        "}|" => "one_or_more",
        "}o" => "zero_or_more",
        other => other,
    }
    .to_string()
}

fn er_cardinality_right(tok: &str) -> String {
    match tok {
        "||" => "exactly_one",
        "o|" => "zero_or_one",
        "|{" => "one_or_more",
        "o{" => "zero_or_more",
        other => other,
    }
    .to_string()
}

struct ErRelation {
    source: String,
    target: String,
    label: String,
    left_card: String,
    right_card: String,
    identifying: bool,
}

fn er_find_separator(text: &str) -> Option<(usize, usize, bool)> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    while i + 1 < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == 92 {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if let Some(q) = starts_quote(bytes, i) {
            quote = Some(q);
            i += 1;
            continue;
        }
        let next = bytes[i + 1];
        if b == b'-' && next == b'-' {
            return Some((i, 2, true));
        }
        if (b == b'.' && next == b'.') || (b == b'.' && next == b'-') || (b == b'-' && next == b'.')
        {
            return Some((i, 2, false));
        }
        i += 1;
    }
    None
}

fn er_card_left_start(bytes: &[u8], sep_idx: usize) -> usize {
    let mut start = sep_idx;
    while start > 0 {
        let b = bytes[start - 1];
        if matches!(b, b'|' | b'o' | b'}' | b'{' | b'+') {
            start -= 1;
            continue;
        }
        if b.is_ascii_digit() && (start == 1 || bytes[start - 2].is_ascii_whitespace()) {
            start -= 1;
            continue;
        }
        break;
    }
    start
}

fn er_card_right_end(bytes: &[u8], sep_end: usize) -> usize {
    let mut end = sep_end;
    while end < bytes.len() {
        let b = bytes[end];
        if matches!(b, b'|' | b'o' | b'}' | b'{' | b'+') {
            end += 1;
            continue;
        }
        if b.is_ascii_digit() && (end + 1 == bytes.len() || bytes[end + 1].is_ascii_whitespace()) {
            end += 1;
            continue;
        }
        break;
    }
    end
}

fn parse_er_textual_relation(body: &str, label: String) -> Option<ErRelation> {
    let to_idx = find_seq_outside_quotes(body, 0, " to ")?;
    let before = body.get(..to_idx).unwrap_or("").trim();
    let after = body.get(to_idx + 4..).unwrap_or("").trim();
    let left_tokens = tokenize_quoted(before);
    let right_tokens = tokenize_quoted(after);
    if left_tokens.len() < 2 || right_tokens.len() < 2 {
        return None;
    }
    let source = left_tokens.first()?.clone();
    let left_card = left_tokens[1..].join(" ");
    let target = right_tokens.last()?.clone();
    let right_card = right_tokens[..right_tokens.len() - 1].join(" ");
    Some(ErRelation {
        source,
        target,
        label,
        left_card,
        right_card,
        identifying: false,
    })
}

fn parse_er_relation(text: &str) -> Option<ErRelation> {
    let colon = find_char_outside_quotes(text, 0, ':');
    let (body, label) = match colon {
        Some(idx) => (
            text.get(..idx).unwrap_or("").trim(),
            text.get(idx + 1..).unwrap_or("").trim().to_string(),
        ),
        None => (text.trim(), String::new()),
    };
    if let Some((sep_idx, sep_len, identifying)) = er_find_separator(body) {
        let bytes = body.as_bytes();
        let marker_start = er_card_left_start(bytes, sep_idx);
        let marker_end = er_card_right_end(bytes, sep_idx + sep_len);
        let left_card = body
            .get(marker_start..sep_idx)
            .unwrap_or("")
            .trim()
            .to_string();
        let right_card = body
            .get(sep_idx + sep_len..marker_end)
            .unwrap_or("")
            .trim()
            .to_string();
        let source = unquote(body.get(..marker_start).unwrap_or("").trim());
        let target = unquote(body.get(marker_end..).unwrap_or("").trim());
        if source.is_empty() || target.is_empty() {
            return None;
        }
        return Some(ErRelation {
            source,
            target,
            label,
            left_card,
            right_card,
            identifying,
        });
    }
    parse_er_textual_relation(body, label)
}

fn ensure_er_entity(
    diagram: &mut SemanticDiagram,
    name: &str,
    parent: Option<&str>,
    line: u32,
    col: u32,
) {
    diagram.add_or_update_node(
        name,
        Some(name.to_string()),
        None,
        Some("entity"),
        parent,
        line,
        col,
    );
    if let Some(node) = diagram.node_mut(name) {
        let has_fields = node.body.contains_key("fields");
        if !has_fields {
            node.body
                .insert("fields".to_string(), Attr::Array(Vec::new()));
        }
        let attrs = node
            .body
            .get("fields")
            .cloned()
            .unwrap_or_else(|| Attr::Array(Vec::new()));
        node.extra_attrs.insert(
            "entity".to_string(),
            dict_from([("name", Attr::str(name)), ("fields", attrs)]),
        );
    }
}

fn set_er_entity_attributes(diagram: &mut SemanticDiagram, name: &str, attrs: Vec<Attr>) {
    let count = attrs.len();
    if let Some(node) = diagram.node_mut(name) {
        node.body
            .insert("fields".to_string(), Attr::Array(attrs.clone()));
        node.extra_attrs.insert(
            "entity".to_string(),
            dict_from([
                ("name", Attr::str(name)),
                ("fields", Attr::Array(attrs)),
                ("field_count", Attr::int(count as i64)),
            ]),
        );
    }
}

fn parse_er_entity_header(header: &str) -> (String, String) {
    let h = header.trim();
    if let Some(open) = h.find('[')
        && let Some(close) = h.rfind(']')
        && close > open
    {
        let name = unquote(h.get(..open).unwrap_or("").trim());
        let label = unquote(h.get(open + 1..close).unwrap_or("").trim());
        return (name.clone(), if label.is_empty() { name } else { label });
    }
    let name = unquote(h);
    (name.clone(), name)
}

fn append_er_entity_attributes(diagram: &mut SemanticDiagram, name: &str, attrs: Vec<Attr>) {
    let existing: Vec<Attr> = diagram
        .node_mut(name)
        .and_then(|node| match node.body.get("fields") {
            Some(Attr::Array(items)) => Some(items.clone()),
            _ => None,
        })
        .unwrap_or_default();
    let mut merged = existing;
    merged.extend(attrs);
    set_er_entity_attributes(diagram, name, merged);
}

pub(crate) fn parse_er(
    diagram: &mut SemanticDiagram,
    lines: &[PrepLine],
) -> Result<(), FrontendError> {
    let mut i = 0usize;
    while i < lines.len() {
        let ln = &lines[i];
        let text = ln.text.as_str();
        if text == "}" {
            return Err(line_error(ln, 0, "unexpected '}' in erDiagram"));
        }
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                diagram.title = Some(unquote(rest.trim()));
            }
            i += 1;
            continue;
        }
        if strip_keyword(text, "direction").is_some()
            || strip_keyword(text, "classDef").is_some()
            || strip_keyword(text, "class").is_some()
            || strip_keyword(text, "style").is_some()
            || strip_keyword(text, "click").is_some()
            || strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
        {
            apply_directive(diagram, ln);
            i += 1;
            continue;
        }
        if let Some(rel) = parse_er_relation(text) {
            let col = ln.col;
            ensure_er_entity(diagram, &rel.source, None, ln.no, col);
            ensure_er_entity(diagram, &rel.target, None, ln.no, col);
            let mut edge = EdgeSpec::new(rel.source.clone(), rel.target.clone(), ln.no, col);
            edge.label = if rel.label.is_empty() {
                None
            } else {
                Some(rel.label.clone())
            };
            edge.edge_kind = "relation".to_string();
            edge.relation_kind = if rel.identifying {
                "association".to_string()
            } else {
                "dependency".to_string()
            };
            edge.body.insert(
                "mermaid_marker".to_string(),
                Attr::str(format!(
                    "{}{}{}",
                    rel.left_card,
                    if rel.identifying { "--" } else { ".." },
                    rel.right_card
                )),
            );
            edge.body
                .insert("identifying".to_string(), Attr::bool(rel.identifying));
            edge.body.insert(
                "cardinality_from".to_string(),
                Attr::str(er_cardinality_left(&rel.left_card)),
            );
            edge.body.insert(
                "cardinality_to".to_string(),
                Attr::str(er_cardinality_right(&rel.right_card)),
            );
            edge.body
                .insert("raw_cardinality_from".to_string(), Attr::str(rel.left_card));
            edge.body
                .insert("raw_cardinality_to".to_string(), Attr::str(rel.right_card));
            edge.body
                .insert("mermaid_label".to_string(), Attr::str(rel.label));
            diagram.edges.push(edge);
            i += 1;
            continue;
        }
        if let Some(brace) = find_char_outside_quotes(text, 0, '{') {
            let header = text.get(..brace).unwrap_or("").trim();
            let (name, label) = parse_er_entity_header(header);
            if name.is_empty() {
                return Err(line_error(ln, 0, "erDiagram entity requires a name"));
            }
            ensure_er_entity(diagram, &name, None, ln.no, ln.col);
            if let Some(node) = diagram.node_mut(&name) {
                node.label = label;
            }
            let after = text.get(brace + 1..).unwrap_or("").trim();
            let mut attrs = Vec::new();
            let mut closed = false;
            let mut j = i + 1;
            let newline = char::from(10u8);
            if let Some(close_rel) = after.find('}') {
                let content = after.get(..close_rel).unwrap_or("");
                for part in content.split([';', newline]) {
                    let part = part.trim();
                    if !part.is_empty() {
                        attrs.push(parse_er_attribute(part));
                    }
                }
                closed = true;
            } else {
                if !after.is_empty() {
                    attrs.push(parse_er_attribute(after));
                }
                while j < lines.len() {
                    let bl = &lines[j];
                    let btext = bl.text.as_str();
                    if btext.trim() == "}" {
                        closed = true;
                        j += 1;
                        break;
                    }
                    if let Some(close_rel) = btext.find('}') {
                        let content = btext.get(..close_rel).unwrap_or("").trim();
                        if !content.is_empty() {
                            attrs.push(parse_er_attribute(content));
                        }
                        closed = true;
                        j += 1;
                        break;
                    }
                    if !btext.trim().is_empty() {
                        attrs.push(parse_er_attribute(btext));
                    }
                    j += 1;
                }
            }
            if !closed {
                return Err(parse_error(
                    ln.no,
                    ln.col,
                    format!("unclosed entity block for '{name}'"),
                ));
            }
            append_er_entity_attributes(diagram, &name, attrs);
            i = j;
            continue;
        }
        let (name, label) = parse_er_entity_header(text);
        if name.is_empty() {
            return Err(line_error(ln, 0, "erDiagram entity requires a name"));
        }
        ensure_er_entity(diagram, &name, None, ln.no, ln.col);
        if let Some(node) = diagram.node_mut(&name) {
            node.label = label;
        }
        i += 1;
    }
    Ok(())
}
