//! Extended Mermaid diagram parsers: pie, gantt, timeline, mindmap, journey,
//! gitGraph, requirementDiagram, C4, sankey-beta, quadrantChart, zenuml,
//! block-beta, packet-beta, kanban, architecture-beta, radar-beta,
//! treemap-beta and xychart-beta.

use super::core_kinds::apply_directive;
use super::*;

pub(crate) fn parse_extra(
    diagram: &mut SemanticDiagram,
    lines: &[PrepLine],
) -> Result<(), FrontendError> {
    match diagram.kind {
        MermaidKind::Pie => parse_pie(diagram, lines),
        MermaidKind::Gantt => parse_gantt(diagram, lines),
        MermaidKind::Timeline => parse_timeline(diagram, lines),
        MermaidKind::Mindmap => parse_mindmap(diagram, lines),
        MermaidKind::Journey => parse_journey(diagram, lines),
        MermaidKind::GitGraph => parse_gitgraph(diagram, lines),
        MermaidKind::Requirement => parse_requirement(diagram, lines),
        MermaidKind::C4 => parse_c4(diagram, lines),
        MermaidKind::Sankey => parse_sankey(diagram, lines),
        MermaidKind::Quadrant => parse_quadrant(diagram, lines),
        MermaidKind::ZenUml => parse_zenuml(diagram, lines),
        MermaidKind::Block => parse_block(diagram, lines),
        MermaidKind::Packet => parse_packet(diagram, lines),
        MermaidKind::Kanban => parse_kanban(diagram, lines),
        MermaidKind::Architecture => parse_architecture(diagram, lines),
        MermaidKind::Radar => parse_radar(diagram, lines),
        MermaidKind::Treemap => parse_treemap(diagram, lines),
        MermaidKind::XYChart => parse_xychart(diagram, lines),
        MermaidKind::Venn => parse_venn(diagram, lines),
        MermaidKind::Ishikawa => parse_ishikawa(diagram, lines),
        MermaidKind::Wardley => parse_wardley(diagram, lines),
        _ => Ok(()),
    }
}

fn push_chart(
    diagram: &mut SemanticDiagram,
    chart_kind: &str,
    map: BTreeMap<String, Attr>,
    title: Option<String>,
    line: u32,
    col: u32,
) {
    diagram.extras.push(ExtraOp::Chart {
        chart_kind: chart_kind.to_string(),
        chart: Attr::Dict(map),
        title,
        style: None,
        line,
        col,
    });
}

fn chart_base(kind: &str) -> BTreeMap<String, Attr> {
    let mut map = BTreeMap::new();
    map.insert("kind".to_string(), Attr::str(kind));
    map
}

fn add_directive_line(diagram: &mut SemanticDiagram, ln: &PrepLine) {
    diagram.directives.push(format!("{}: {}", ln.no, ln.text));
}

fn find_last_unclosed(s: &str, open: char, close: char) -> Option<(usize, usize)> {
    let open_idx = find_char_outside_quotes(s, 0, open)?;
    let close_rel = find_char_outside_quotes(s, open_idx + 1, close)?;
    Some((open_idx, close_rel))
}

// ---------------------------------------------------------------------------
// pie
// ---------------------------------------------------------------------------

fn parse_pie(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut show_data = false;
    let header_rest = diagram.header_rest.clone();
    let lower_rest = header_rest.to_ascii_lowercase();
    if lower_rest.contains("showdata") {
        show_data = true;
    }
    if let Some(pos) = lower_rest.find("title ") {
        let rest = header_rest.get(pos + 6..).unwrap_or("").trim();
        if !rest.is_empty() {
            title = Some(unquote(rest));
        }
    }
    let mut slices: Vec<(String, f64)> = Vec::new();
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if strip_keyword(text, "showData").is_some() {
            show_data = true;
            continue;
        }
        if strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "classDef").is_some()
            || strip_keyword(text, "class").is_some()
            || strip_keyword(text, "style").is_some()
        {
            apply_directive(diagram, ln);
            continue;
        }
        let Some(colon) = find_char_outside_quotes(text, 0, ':') else {
            return Err(line_error(
                ln,
                0,
                format!("unrecognized pie slice '{}'", text),
            ));
        };
        let label = unquote(text.get(..colon).unwrap_or("").trim());
        if label.is_empty() {
            return Err(line_error(ln, 0, "pie slice requires a label"));
        }
        let value_raw = text.get(colon + 1..).unwrap_or("").trim();
        let Some(value) = parse_f64_token(value_raw) else {
            return Err(line_error(
                ln,
                colon + 1,
                format!("invalid pie value '{value_raw}': expected finite number"),
            ));
        };
        slices.push((label, value));
    }
    if slices.is_empty() {
        return Err(parse_error(
            diagram.header_line,
            diagram.header_col,
            "pie diagram requires at least one slice",
        ));
    }
    diagram.title = title.clone();
    let labels: Vec<Attr> = slices.iter().map(|(l, _)| Attr::str(l.clone())).collect();
    let values: Vec<Attr> = slices.iter().map(|(_, v)| Attr::float(*v)).collect();
    let slice_attrs: Vec<Attr> = slices
        .iter()
        .map(|(label, value)| {
            dict_from([
                ("label", Attr::str(label.clone())),
                ("value", Attr::float(*value)),
            ])
        })
        .collect();
    let mut chart = chart_base("pie");
    chart.insert("categories".to_string(), Attr::Array(labels));
    chart.insert(
        "series".to_string(),
        Attr::Array(vec![dict_from([
            ("name", Attr::str("values")),
            ("values", Attr::Array(values)),
        ])]),
    );
    chart.insert("slices".to_string(), Attr::Array(slice_attrs));
    chart.insert("showData".to_string(), Attr::bool(show_data));
    push_chart(
        diagram,
        "pie",
        chart,
        title,
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// gantt
// ---------------------------------------------------------------------------

fn looks_like_gantt_id(tok: &str) -> bool {
    if tok.is_empty() || tok.contains(char::is_whitespace) {
        return false;
    }
    let first = tok.chars().next().unwrap_or('?');
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    let lower = tok.to_ascii_lowercase();
    if lower.starts_with("after") || lower.starts_with("until") {
        return false;
    }
    true
}

fn parse_gantt(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut sections: Vec<(String, Vec<Attr>)> = Vec::new();
    let mut current_section: Option<usize> = None;
    let mut options: BTreeMap<String, Attr> = BTreeMap::new();
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "section") {
            let name = unquote(rest.trim());
            sections.push((name, Vec::new()));
            current_section = Some(sections.len() - 1);
            continue;
        }
        let mut handled = false;
        for kw in [
            "dateFormat",
            "axisFormat",
            "excludes",
            "includes",
            "todayMarker",
            "tickInterval",
            "weekday",
            "weekend",
            "inclusiveEndDates",
            "topAxis",
            "displayMode",
            "compression",
        ] {
            if let Some(rest) = strip_keyword(text, kw) {
                let value = rest.trim();
                let attr = if value.is_empty() {
                    Attr::bool(true)
                } else {
                    Attr::str(value)
                };
                options.insert(kw.to_string(), attr);
                handled = true;
                break;
            }
        }
        if handled {
            continue;
        }
        if strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "click").is_some()
        {
            add_directive_line(diagram, ln);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "excludes") {
            options.insert("excludes".to_string(), Attr::str(rest.trim()));
            continue;
        }
        let Some(colon) = find_char_outside_quotes(text, 0, ':') else {
            return Err(line_error(
                ln,
                0,
                format!("unrecognized gantt statement '{}'", text),
            ));
        };
        let label = unquote(text.get(..colon).unwrap_or("").trim());
        if label.is_empty() {
            return Err(line_error(ln, 0, "gantt task requires a label"));
        }
        let meta = text.get(colon + 1..).unwrap_or("").trim();
        let mut status: Vec<String> = Vec::new();
        let mut remaining: Vec<String> = Vec::new();
        for (_, part) in split_top_level(meta, ',') {
            let tok = part.trim().to_string();
            if tok.is_empty() {
                continue;
            }
            if matches!(tok.as_str(), "done" | "active" | "crit" | "milestone") {
                status.push(tok);
            } else {
                remaining.push(tok);
            }
        }
        let mut task_id = None;
        if remaining.len() >= 2 && looks_like_gantt_id(&remaining[0]) {
            task_id = Some(remaining.remove(0));
        }
        let milestone = status.iter().any(|s| s == "milestone");
        let mut task = BTreeMap::new();
        task.insert("label".to_string(), Attr::str(label));
        task.insert("milestone".to_string(), Attr::bool(milestone));
        if let Some(id) = task_id {
            task.insert("id".to_string(), Attr::str(id));
        }
        if !status.is_empty() {
            task.insert(
                "status".to_string(),
                Attr::Array(status.into_iter().map(Attr::str).collect()),
            );
        }
        task.insert(
            "timing".to_string(),
            Attr::Array(remaining.iter().map(|t| Attr::str(t.clone())).collect()),
        );
        if let Some(first) = remaining.first() {
            task.insert("start".to_string(), Attr::str(first.clone()));
        }
        if let Some(last) = remaining.get(1) {
            task.insert("end".to_string(), Attr::str(last.clone()));
        }
        if current_section.is_none() {
            sections.push(("tasks".to_string(), Vec::new()));
            current_section = Some(sections.len() - 1);
        }
        if let Some(idx) = current_section
            && let Some(section) = sections.get_mut(idx)
        {
            section.1.push(Attr::Dict(task));
        }
    }
    diagram.title = title.clone();
    let categories: Vec<Attr> = sections
        .iter()
        .map(|(name, _)| Attr::str(name.clone()))
        .collect();
    let series: Vec<Attr> = sections
        .iter()
        .map(|(name, tasks)| {
            dict_from([
                ("name", Attr::str(name.clone())),
                ("tasks", Attr::Array(tasks.clone())),
            ])
        })
        .collect();
    let flat_tasks: Vec<Attr> = sections
        .iter()
        .flat_map(|(_, tasks)| tasks.iter().cloned())
        .collect();
    let mut chart = chart_base("gantt");
    chart.insert("categories".to_string(), Attr::Array(categories));
    chart.insert("series".to_string(), Attr::Array(series));
    chart.insert("tasks".to_string(), Attr::Array(flat_tasks));
    for (k, v) in options {
        chart.insert(k, v);
    }
    push_chart(
        diagram,
        "gantt",
        chart,
        title,
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// timeline
// ---------------------------------------------------------------------------

fn parse_timeline(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut periods: Vec<(String, Vec<String>, Option<String>)> = Vec::new();
    let mut sections: Vec<String> = Vec::new();
    let mut current_section: Option<String> = None;
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "section") {
            let name = unquote(rest.trim());
            if !sections.contains(&name) {
                sections.push(name.clone());
            }
            current_section = Some(name);
            continue;
        }
        if strip_keyword(text, "accTitle").is_some() || strip_keyword(text, "accDescr").is_some() {
            add_directive_line(diagram, ln);
            continue;
        }
        if let Some(rest) = text.strip_prefix(':') {
            let Some(period) = periods.last_mut() else {
                return Err(line_error(ln, 0, "timeline event without a period"));
            };
            for (_, ev) in split_top_level(rest, ':') {
                let ev = unquote(ev.trim());
                if !ev.is_empty() {
                    period.1.push(ev);
                }
            }
            continue;
        }
        let parts = split_top_level(text, ':');
        let period = unquote(parts.first().map(|(_, p)| *p).unwrap_or("").trim());
        if period.is_empty() {
            return Err(line_error(ln, 0, "timeline period requires a label"));
        }
        if parts.len() < 2 {
            return Err(line_error(ln, 0, "timeline period requires ':' events"));
        }
        let events: Vec<String> = parts
            .iter()
            .skip(1)
            .map(|(_, e)| unquote(e.trim()))
            .filter(|e| !e.is_empty())
            .collect();
        periods.push((period, events, current_section.clone()));
    }
    diagram.title = title.clone();
    let categories: Vec<Attr> = periods
        .iter()
        .map(|(p, _, _)| Attr::str(p.clone()))
        .collect();
    let flat_events: Vec<Attr> = periods
        .iter()
        .flat_map(|(_, evs, _)| evs.iter().map(|e| Attr::str(e.clone())))
        .collect();
    let period_attrs: Vec<Attr> = periods
        .iter()
        .map(|(p, evs, sec)| {
            let mut map = BTreeMap::new();
            map.insert("period".to_string(), Attr::str(p.clone()));
            map.insert(
                "events".to_string(),
                Attr::Array(evs.iter().map(|e| Attr::str(e.clone())).collect()),
            );
            if let Some(sec) = sec {
                map.insert("section".to_string(), Attr::str(sec.clone()));
            }
            Attr::Dict(map)
        })
        .collect();
    let mut chart = chart_base("timeline");
    chart.insert("categories".to_string(), Attr::Array(categories));
    chart.insert("events".to_string(), Attr::Array(flat_events));
    chart.insert("periods".to_string(), Attr::Array(period_attrs));
    chart.insert(
        "sections".to_string(),
        Attr::Array(sections.into_iter().map(Attr::str).collect()),
    );
    push_chart(
        diagram,
        "timeline",
        chart,
        title,
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// mindmap
// ---------------------------------------------------------------------------

fn split_mindmap_text(text: &str) -> (Option<String>, String, Option<String>) {
    let patterns: &[(&str, &str, &str)] = &[
        ("(((", ")))", "doublecircle"),
        ("((", "))", "circle"),
        ("{{", "}}", "hexagon"),
        ("[", "]", "rect"),
        ("(", ")", "roundrect"),
        ("))", "((", "bang"),
        (")", "(", "cloud"),
    ];
    for &(open, close, shape) in patterns {
        if let Some(open_idx) = text.find(open) {
            let prefix = text.get(..open_idx).unwrap_or("").trim();
            if open_idx > 0 && (prefix.is_empty() || prefix.contains(char::is_whitespace)) {
                continue;
            }
            if open_idx + open.len() <= text.len()
                && let Some(close_idx) = text
                    .get(open_idx + open.len()..)
                    .and_then(|rest| rest.rfind(close))
                    .map(|rel| open_idx + open.len() + rel)
            {
                let inner = text
                    .get(open_idx + open.len()..close_idx)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let id = if open_idx > 0 {
                    Some(unquote(prefix))
                } else {
                    None
                };
                return (id, unquote(&inner), Some(shape.to_string()));
            }
        }
    }
    (None, unquote(text), None)
}

fn parse_mindmap(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut node_counter = 0usize;
    let mut last_key: Option<String> = None;
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = text.strip_prefix("::icon(") {
            let icon = rest.strip_suffix(')').unwrap_or(rest).trim().to_string();
            if let Some(key) = &last_key
                && let Some(node) = diagram.node_mut(key)
            {
                node.body.insert("icon".to_string(), Attr::str(icon));
            }
            continue;
        }
        if let Some(rest) = text.strip_prefix(":::") {
            let class = rest.trim().to_string();
            if let Some(key) = &last_key {
                let cls = key.clone();
                let node = diagram.node_mut(&cls);
                if let Some(node) = node {
                    node.body
                        .insert("mermaid_class".to_string(), Attr::str(class));
                }
            }
            continue;
        }
        let (id_opt, label, shape) = split_mindmap_text(text);
        let key = id_opt.unwrap_or_else(|| {
            let key = format!("node-{node_counter}");
            node_counter += 1;
            key
        });
        let parent = {
            while stack.last().is_some_and(|(indent, _)| *indent >= ln.indent) {
                stack.pop();
            }
            stack.last().map(|(_, k)| k.clone())
        };
        diagram.add_or_update_node(
            &key,
            Some(label.clone()),
            shape.clone(),
            Some("task"),
            None,
            ln.no,
            ln.col,
        );
        if let Some(node) = diagram.node_mut(&key) {
            node.body
                .insert("mermaid_depth".to_string(), Attr::int(stack.len() as i64));
            if let Some(parent) = &parent {
                node.body
                    .insert("mermaid_parent".to_string(), Attr::str(parent.clone()));
            }
            if let Some(shape) = &shape {
                node.body.insert(
                    "mermaid_mindmap_shape".to_string(),
                    Attr::str(shape.clone()),
                );
            }
        }
        if let Some(parent) = &parent {
            let mut edge = EdgeSpec::new(parent.clone(), key.clone(), ln.no, ln.col);
            edge.edge_kind = "hierarchy".to_string();
            edge.relation_kind = "association".to_string();
            edge.body.insert("role".to_string(), Attr::str("child"));
            diagram.edges.push(edge);
        }
        stack.push((ln.indent, key.clone()));
        last_key = Some(key);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// journey
// ---------------------------------------------------------------------------

fn parse_journey(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut sections: Vec<(String, Vec<Attr>)> = Vec::new();
    let mut current: Option<usize> = None;
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "section") {
            sections.push((unquote(rest.trim()), Vec::new()));
            current = Some(sections.len() - 1);
            continue;
        }
        if strip_keyword(text, "accTitle").is_some() || strip_keyword(text, "accDescr").is_some() {
            add_directive_line(diagram, ln);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "size") {
            diagram
                .metadata
                .insert("journey_size".to_string(), Attr::str(unquote(rest.trim())));
            apply_directive(diagram, ln);
            continue;
        }
        let parts = split_top_level(text, ':');
        if parts.len() < 2 {
            return Err(line_error(
                ln,
                0,
                format!("unrecognized journey task '{}'", text),
            ));
        }
        let label = unquote(parts[0].1.trim());
        if label.is_empty() {
            return Err(line_error(ln, 0, "journey task requires a label"));
        }
        let score_raw = parts[1].1.trim();
        let Some(score) = parse_f64_token(score_raw) else {
            return Err(line_error(
                ln,
                parts[1].0,
                format!("invalid journey score '{score_raw}': expected finite number"),
            ));
        };
        let actors: Vec<Attr> = if let Some((_, actor_part)) = parts.get(2) {
            actor_part
                .split(',')
                .map(|a| unquote(a.trim()))
                .filter(|a| !a.is_empty())
                .map(Attr::str)
                .collect()
        } else {
            Vec::new()
        };
        let task = dict_from([
            ("label", Attr::str(label)),
            ("score", Attr::float(score)),
            ("actors", Attr::Array(actors)),
        ]);
        if current.is_none() {
            sections.push(("tasks".to_string(), Vec::new()));
            current = Some(sections.len() - 1);
        }
        if let Some(idx) = current
            && let Some(section) = sections.get_mut(idx)
        {
            section.1.push(task);
        }
    }
    diagram.title = title.clone();
    let categories: Vec<Attr> = sections
        .iter()
        .map(|(name, _)| Attr::str(name.clone()))
        .collect();
    let series: Vec<Attr> = sections
        .iter()
        .map(|(name, tasks)| {
            dict_from([
                ("name", Attr::str(name.clone())),
                ("tasks", Attr::Array(tasks.clone())),
            ])
        })
        .collect();
    let mut chart = chart_base("journey");
    chart.insert("categories".to_string(), Attr::Array(categories));
    chart.insert("series".to_string(), Attr::Array(series));
    chart.insert(
        "sections".to_string(),
        Attr::Array(
            sections
                .iter()
                .map(|(name, tasks)| {
                    dict_from([
                        ("name", Attr::str(name.clone())),
                        ("tasks", Attr::Array(tasks.clone())),
                    ])
                })
                .collect(),
        ),
    );
    push_chart(
        diagram,
        "journey",
        chart,
        title,
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// gitGraph
// ---------------------------------------------------------------------------

fn parse_git_options(raw: &str) -> BTreeMap<String, String> {
    let mut opts = BTreeMap::new();
    let mut rest = raw.trim();
    while !rest.is_empty() {
        let Some(colon) = find_char_outside_quotes(rest, 0, ':') else {
            break;
        };
        let before = rest.get(..colon).unwrap_or("").trim();
        let key = before
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let after = rest.get(colon + 1..).unwrap_or("").trim_start();
        let (value, advance) = if after.starts_with('"') || after.starts_with('\'') {
            let quote = after.chars().next().unwrap_or('"');
            let mut end = 1usize;
            let mut escaped = false;
            for (idx, ch) in after.char_indices().skip(1) {
                if escaped {
                    escaped = false;
                    continue;
                }
                if ch == '\\' {
                    escaped = true;
                    end = idx + ch.len_utf8();
                    continue;
                }
                end = idx + ch.len_utf8();
                if ch == quote {
                    break;
                }
            }
            let raw_val = after.get(..end).unwrap_or("");
            (unquote(raw_val), end)
        } else {
            let end = after.find(char::is_whitespace).unwrap_or(after.len());
            (after.get(..end).unwrap_or("").trim().to_string(), end)
        };
        if !key.is_empty() {
            opts.insert(key, value);
        }
        rest = after.get(advance..).unwrap_or("").trim();
    }
    opts
}

fn ensure_git_branch(
    diagram: &mut SemanticDiagram,
    branches: &mut BTreeMap<String, Option<String>>,
    name: &str,
    line: u32,
    col: u32,
) {
    if !branches.contains_key(name) {
        let key = format!("branch:{name}");
        diagram.add_or_update_cluster(&key, Some(name.to_string()), Some("group"), None, line, col);
        if let Some(cluster) = diagram.cluster_mut(&key) {
            cluster.body.insert("role".to_string(), Attr::str("branch"));
        }
        branches.insert(name.to_string(), None);
    }
}

fn git_auto_suffix(seq: usize) -> String {
    let mut state = 0x7b49f21u32.wrapping_add((seq as u32).wrapping_mul(0x9e37_79b9));
    if seq > 0 {
        state ^= state >> 13;
        state = state.wrapping_mul(0x85eb_ca6b);
        state ^= state >> 16;
    }
    format!("{:07x}", state & 0x0fff_ffff)
}

fn git_branch_default_order(index: usize) -> f64 {
    format!("0.{index}").parse::<f64>().unwrap_or(0.0)
}

fn parse_gitgraph(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut branches: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut branch_seq: BTreeMap<String, Option<usize>> = BTreeMap::new();
    let mut current_branch = match diagram.metadata.get("mainBranchName") {
        Some(Attr::Str(name)) if !name.trim().is_empty() => name.trim().to_string(),
        _ => "main".to_string(),
    };
    let main_order = diagram
        .metadata
        .get("mainBranchOrder")
        .and_then(|value| match value {
            Attr::Str(text) => text.trim().parse::<f64>().ok(),
            Attr::Float(value) => Some(*value),
            Attr::Int(value) => Some(*value as f64),
            _ => None,
        })
        .filter(|value| value.is_finite())
        .unwrap_or(0.0);
    ensure_git_branch(
        diagram,
        &mut branches,
        &current_branch,
        diagram.header_line,
        diagram.header_col,
    );
    branch_seq.insert(current_branch.clone(), None);
    let mut branch_specs: Vec<(String, f64)> = vec![(current_branch.clone(), main_order)];
    let mut commit_counter = 0usize;
    let mut commits_by_id: BTreeMap<String, String> = BTreeMap::new();
    let mut commit_seq_by_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut chart_commits: Vec<BTreeMap<String, Attr>> = Vec::new();
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if strip_keyword(text, "accTitle").is_some() || strip_keyword(text, "accDescr").is_some() {
            add_directive_line(diagram, ln);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "commit") {
            let opts = parse_git_options(rest);
            let seq = commit_counter;
            let commit_id = opts
                .get("id")
                .cloned()
                .unwrap_or_else(|| format!("{seq}-{}", git_auto_suffix(seq)));
            let commit_type = opts
                .get("type")
                .cloned()
                .unwrap_or_else(|| "NORMAL".to_string());
            let key = format!("commit:{seq}");
            let parent = branches.get(&current_branch).cloned().flatten();
            let parent_seq = branch_seq.get(&current_branch).cloned().flatten();
            let branch_cluster = format!("branch:{current_branch}");
            diagram.add_or_update_node(
                &key,
                Some(commit_id.clone()),
                Some("commit".to_string()),
                Some("task"),
                Some(&branch_cluster),
                ln.no,
                ln.col,
            );
            let mut chart_tags: Vec<Attr> = Vec::new();
            if let Some(node) = diagram.node_mut(&key) {
                let parents = parent.iter().cloned().collect::<Vec<_>>();
                let mut gm = BTreeMap::new();
                gm.insert("id".to_string(), Attr::str(commit_id.clone()));
                gm.insert("type".to_string(), Attr::str(commit_type.clone()));
                gm.insert("branch".to_string(), Attr::str(current_branch.clone()));
                gm.insert("kind".to_string(), Attr::str("commit"));
                gm.insert("order".to_string(), Attr::int(seq as i64));
                gm.insert(
                    "parents".to_string(),
                    Attr::Array(parents.iter().map(|p| Attr::str(p.clone())).collect()),
                );
                if let Some(tag) = opts.get("tag") {
                    gm.insert(
                        "tags".to_string(),
                        Attr::Array(vec![Attr::str(tag.clone())]),
                    );
                    node.body.insert("tag".to_string(), Attr::str(tag.clone()));
                    chart_tags.push(Attr::str(tag.clone()));
                }
                node.extra_attrs
                    .insert("gitgraph".to_string(), Attr::Dict(gm));
                node.body
                    .insert("commit_type".to_string(), Attr::str(commit_type.clone()));
            }
            if let Some(parent) = parent {
                let mut edge = EdgeSpec::new(parent, key.clone(), ln.no, ln.col);
                edge.edge_kind = "commit".to_string();
                edge.relation_kind = "association".to_string();
                edge.body
                    .insert("branch".to_string(), Attr::str(current_branch.clone()));
                diagram.edges.push(edge);
            }
            branches.insert(current_branch.clone(), Some(key.clone()));
            branch_seq.insert(current_branch.clone(), Some(seq));
            commits_by_id.insert(commit_id.clone(), key);
            commit_seq_by_id.insert(commit_id.clone(), seq);
            let mut cm = BTreeMap::new();
            cm.insert("id".to_string(), Attr::str(commit_id));
            cm.insert(
                "type".to_string(),
                Attr::str(commit_type.to_ascii_uppercase()),
            );
            cm.insert("branch".to_string(), Attr::str(current_branch.clone()));
            cm.insert(
                "parents".to_string(),
                Attr::Array(
                    parent_seq
                        .into_iter()
                        .map(|p| Attr::int(p as i64))
                        .collect(),
                ),
            );
            cm.insert("tags".to_string(), Attr::Array(chart_tags));
            chart_commits.push(cm);
            commit_counter += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "branch") {
            let rest = rest.trim();
            let (name_part, tail) = if rest.starts_with('"') || rest.starts_with('\'') {
                let quote = rest.chars().next().unwrap_or('"');
                match rest.get(1..).and_then(|r| r.find(quote)) {
                    Some(rel) => {
                        let end = 1 + rel;
                        (
                            rest.get(..=end).unwrap_or(rest),
                            rest.get(end + 1..).unwrap_or("").trim(),
                        )
                    }
                    None => (rest, ""),
                }
            } else {
                rest.split_once(char::is_whitespace)
                    .map(|(n, t)| (n.trim(), t.trim()))
                    .unwrap_or((rest, ""))
            };
            let name = unquote(name_part);
            if name.is_empty() {
                return Err(line_error(ln, 0, "branch requires a name"));
            }
            if branches.contains_key(&name) {
                return Err(line_error(ln, 0, format!("branch '{name}' already exists")));
            }
            let opts = parse_git_options(tail);
            let explicit_order = opts
                .get("order")
                .and_then(|value| value.trim().parse::<f64>().ok())
                .filter(|value| value.is_finite());
            let default_order = git_branch_default_order(branch_specs.len());
            ensure_git_branch(diagram, &mut branches, &name, ln.no, ln.col);
            let tip = branches.get(&current_branch).cloned().flatten();
            branches.insert(name.clone(), tip);
            let tip_seq = branch_seq.get(&current_branch).cloned().flatten();
            branch_seq.insert(name.clone(), tip_seq);
            branch_specs.push((name.clone(), explicit_order.unwrap_or(default_order)));
            current_branch = name;
            continue;
        }
        if let Some(rest) =
            strip_keyword(text, "checkout").or_else(|| strip_keyword(text, "switch"))
        {
            let name = unquote(rest.trim());
            if !branches.contains_key(&name) {
                return Err(line_error(ln, 0, format!("unknown branch '{name}'")));
            }
            current_branch = name;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "merge") {
            let rest = rest.trim();
            let (name_part, tail) = rest
                .split_once(char::is_whitespace)
                .map(|(n, t)| (n.trim(), t.trim()))
                .unwrap_or((rest, ""));
            let target_branch = unquote(name_part);
            if !branches.contains_key(&target_branch) {
                return Err(line_error(
                    ln,
                    0,
                    format!("unknown merge branch '{target_branch}'"),
                ));
            }
            let opts = parse_git_options(tail);
            let seq = commit_counter;
            let explicit_id = opts.get("id").cloned();
            let custom_id = explicit_id.is_some();
            let commit_id =
                explicit_id.unwrap_or_else(|| format!("{seq}-{}", git_auto_suffix(seq)));
            let override_type = opts.get("type").map(|value| value.to_ascii_uppercase());
            let commit_type = override_type
                .clone()
                .unwrap_or_else(|| "NORMAL".to_string());
            let current_tip = branches.get(&current_branch).cloned().flatten();
            let target_tip = branches.get(&target_branch).cloned().flatten();
            let current_tip_seq = branch_seq.get(&current_branch).cloned().flatten();
            let target_tip_seq = branch_seq.get(&target_branch).cloned().flatten();
            let mut parents = Vec::new();
            if let Some(t) = &current_tip {
                parents.push(t.clone());
            }
            if let Some(t) = &target_tip
                && !parents.contains(t)
            {
                parents.push(t.clone());
            }
            let mut seq_parents: Vec<usize> = Vec::new();
            if let Some(seq) = current_tip_seq {
                seq_parents.push(seq);
            }
            if let Some(seq) = target_tip_seq
                && !seq_parents.contains(&seq)
            {
                seq_parents.push(seq);
            }
            let key = format!("commit:{seq}");
            let branch_cluster = format!("branch:{current_branch}");
            diagram.add_or_update_node(
                &key,
                Some(commit_id.clone()),
                Some("merge".to_string()),
                Some("task"),
                Some(&branch_cluster),
                ln.no,
                ln.col,
            );
            let mut chart_tags: Vec<Attr> = Vec::new();
            if let Some(node) = diagram.node_mut(&key) {
                let mut gm = BTreeMap::new();
                gm.insert("id".to_string(), Attr::str(commit_id.clone()));
                gm.insert("type".to_string(), Attr::str(commit_type.clone()));
                gm.insert("branch".to_string(), Attr::str(current_branch.clone()));
                gm.insert(
                    "merged_branch".to_string(),
                    Attr::str(target_branch.clone()),
                );
                gm.insert("kind".to_string(), Attr::str("merge"));
                gm.insert("order".to_string(), Attr::int(seq as i64));
                gm.insert(
                    "parents".to_string(),
                    Attr::Array(parents.iter().map(|p| Attr::str(p.clone())).collect()),
                );
                if let Some(tag) = opts.get("tag") {
                    gm.insert(
                        "tags".to_string(),
                        Attr::Array(vec![Attr::str(tag.clone())]),
                    );
                    chart_tags.push(Attr::str(tag.clone()));
                }
                node.extra_attrs
                    .insert("gitgraph".to_string(), Attr::Dict(gm));
            }
            for parent in &parents {
                let mut edge = EdgeSpec::new(parent.clone(), key.clone(), ln.no, ln.col);
                edge.edge_kind = "merge".to_string();
                edge.relation_kind = "association".to_string();
                edge.label = Some(format!("merge {target_branch}"));
                edge.body
                    .insert("branch".to_string(), Attr::str(current_branch.clone()));
                edge.body.insert(
                    "merged_branch".to_string(),
                    Attr::str(target_branch.clone()),
                );
                diagram.edges.push(edge);
            }
            branches.insert(current_branch.clone(), Some(key.clone()));
            branch_seq.insert(current_branch.clone(), Some(seq));
            commits_by_id.insert(commit_id.clone(), key);
            commit_seq_by_id.insert(commit_id.clone(), seq);
            let mut cm = BTreeMap::new();
            cm.insert("id".to_string(), Attr::str(commit_id));
            cm.insert("type".to_string(), Attr::str("MERGE"));
            if let Some(override_type) = override_type {
                cm.insert("custom_type".to_string(), Attr::str(override_type));
            }
            cm.insert("custom_id".to_string(), Attr::bool(custom_id));
            cm.insert("branch".to_string(), Attr::str(current_branch.clone()));
            cm.insert(
                "parents".to_string(),
                Attr::Array(
                    seq_parents
                        .into_iter()
                        .map(|p| Attr::int(p as i64))
                        .collect(),
                ),
            );
            cm.insert("tags".to_string(), Attr::Array(chart_tags));
            chart_commits.push(cm);
            commit_counter += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "cherry-pick") {
            let opts = parse_git_options(rest);
            let Some(source_id) = opts.get("id") else {
                return Err(line_error(ln, 0, "cherry-pick requires id: \"...\""));
            };
            let Some(source_key) = commits_by_id.get(source_id).cloned() else {
                return Err(line_error(
                    ln,
                    0,
                    format!("unknown cherry-pick commit id '{source_id}'"),
                ));
            };
            let source_seq = commit_seq_by_id.get(source_id).copied();
            let seq = commit_counter;
            let semantic_id = opts.get("id").cloned().unwrap_or_else(|| source_id.clone());
            let chart_id = format!("{seq}-{}", git_auto_suffix(seq));
            let key = format!("commit:{seq}");
            let parent = branches.get(&current_branch).cloned().flatten();
            let parent_seq = branch_seq.get(&current_branch).cloned().flatten();
            let branch_cluster = format!("branch:{current_branch}");
            diagram.add_or_update_node(
                &key,
                Some(format!("cherry-pick {semantic_id}")),
                Some("commit".to_string()),
                Some("task"),
                Some(&branch_cluster),
                ln.no,
                ln.col,
            );
            if let Some(node) = diagram.node_mut(&key) {
                let mut gm = BTreeMap::new();
                gm.insert("id".to_string(), Attr::str(semantic_id.clone()));
                gm.insert("branch".to_string(), Attr::str(current_branch.clone()));
                gm.insert("kind".to_string(), Attr::str("cherry-pick"));
                gm.insert("source".to_string(), Attr::str(source_key.clone()));
                gm.insert("order".to_string(), Attr::int(seq as i64));
                node.extra_attrs
                    .insert("gitgraph".to_string(), Attr::Dict(gm));
            }
            if let Some(parent) = parent {
                let mut edge = EdgeSpec::new(parent, key.clone(), ln.no, ln.col);
                edge.edge_kind = "cherry-pick".to_string();
                edge.relation_kind = "association".to_string();
                edge.body
                    .insert("source".to_string(), Attr::str(source_key));
                diagram.edges.push(edge);
            }
            branches.insert(current_branch.clone(), Some(key.clone()));
            branch_seq.insert(current_branch.clone(), Some(seq));
            commits_by_id.insert(semantic_id.clone(), key);
            commit_seq_by_id.insert(semantic_id, seq);
            let mut seq_parents: Vec<usize> = Vec::new();
            if let Some(parent_seq) = parent_seq {
                seq_parents.push(parent_seq);
            }
            if let Some(source_seq) = source_seq
                && !seq_parents.contains(&source_seq)
            {
                seq_parents.push(source_seq);
            }
            let mut cm = BTreeMap::new();
            cm.insert("id".to_string(), Attr::str(chart_id));
            cm.insert("type".to_string(), Attr::str("CHERRY_PICK"));
            cm.insert("branch".to_string(), Attr::str(current_branch.clone()));
            cm.insert(
                "parents".to_string(),
                Attr::Array(
                    seq_parents
                        .into_iter()
                        .map(|p| Attr::int(p as i64))
                        .collect(),
                ),
            );
            cm.insert(
                "tags".to_string(),
                Attr::Array(vec![Attr::str(format!("cherry-pick:{source_id}"))]),
            );
            chart_commits.push(cm);
            commit_counter += 1;
            continue;
        }
        if let Some(rest) = strip_keyword(text, "tag") {
            let tag = unquote(rest.trim());
            if tag.is_empty() {
                return Err(line_error(ln, 0, "tag requires a name"));
            }
            let Some(tip) = branches.get(&current_branch).cloned().flatten() else {
                return Err(line_error(ln, 0, "tag requires an existing commit"));
            };
            if let Some(node) = diagram.node_mut(&tip) {
                node.body.insert("tag".to_string(), Attr::str(tag.clone()));
            }
            if let Some(seq) = branch_seq.get(&current_branch).cloned().flatten()
                && let Some(commit) = chart_commits.get_mut(seq)
                && let Some(Attr::Array(tags)) = commit.get_mut("tags")
            {
                tags.push(Attr::str(tag));
            }
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unrecognized gitGraph statement '{}'", text),
        ));
    }
    diagram.title = title.clone();
    branch_specs.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut chart = chart_base("git");
    chart.insert(
        "branches".to_string(),
        Attr::Array(
            branch_specs
                .into_iter()
                .map(|(name, _)| Attr::str(name))
                .collect(),
        ),
    );
    chart.insert(
        "commits".to_string(),
        Attr::Array(chart_commits.into_iter().map(Attr::Dict).collect()),
    );
    push_chart(
        diagram,
        "git",
        chart,
        title,
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// requirementDiagram
// ---------------------------------------------------------------------------

fn requirement_keyword(text: &str) -> Option<(&'static str, &str)> {
    const KEYWORDS: &[&str] = &[
        "functionalRequirement",
        "performanceRequirement",
        "interfaceRequirement",
        "physicalRequirement",
        "designConstraint",
        "requirement",
        "element",
    ];
    for kw in KEYWORDS {
        if let Some(rest) = strip_keyword(text, kw) {
            return Some((kw, rest));
        }
    }
    None
}

fn parse_requirement(
    diagram: &mut SemanticDiagram,
    lines: &[PrepLine],
) -> Result<(), FrontendError> {
    let mut i = 0usize;
    while i < lines.len() {
        let ln = &lines[i];
        let text = ln.text.as_str();
        if text == "}" {
            return Err(line_error(ln, 0, "unexpected '}' in requirementDiagram"));
        }
        if let Some((kw, rest)) = requirement_keyword(text) {
            let rest = rest.trim();
            let Some(brace) = find_char_outside_quotes(rest, 0, '{') else {
                return Err(line_error(ln, 0, format!("{kw} requires '{{' block")));
            };
            let raw_name = rest.get(..brace).unwrap_or("").trim();
            let (name_part, shorthand_classes) = match raw_name.split_once(":::") {
                Some((n, c)) => (n.trim(), c.trim()),
                None => (raw_name, ""),
            };
            let name = unquote(name_part);
            if name.is_empty() {
                return Err(line_error(ln, 0, format!("{kw} requires a name")));
            }
            let is_element = kw.eq_ignore_ascii_case("element");
            let _ = shorthand_classes;
            diagram.add_or_update_node(
                &name,
                Some(name.clone()),
                None,
                Some(if is_element { "element" } else { "requirement" }),
                None,
                ln.no,
                ln.col,
            );
            let mut fields: Vec<Attr> = Vec::new();
            let mut field_map: BTreeMap<String, Attr> = BTreeMap::new();
            let mut closed = false;
            let mut j = i + 1;
            while j < lines.len() {
                let bl = &lines[j];
                if bl.text == "}" {
                    closed = true;
                    j += 1;
                    break;
                }
                let Some(colon) = find_char_outside_quotes(&bl.text, 0, ':') else {
                    return Err(line_error(
                        bl,
                        0,
                        "requirement block field requires ':' separator",
                    ));
                };
                let key = bl.text.get(..colon).unwrap_or("").trim().to_string();
                let value = bl.text.get(colon + 1..).unwrap_or("").trim().to_string();
                field_map.insert(key.clone(), Attr::str(value.clone()));
                fields.push(dict_from([
                    ("key", Attr::str(key)),
                    ("value", Attr::str(value)),
                ]));
                j += 1;
            }
            if !closed {
                return Err(parse_error(
                    ln.no,
                    ln.col,
                    format!("unclosed {kw} block for '{name}'"),
                ));
            }
            if let Some(node) = diagram.node_mut(&name) {
                if !shorthand_classes.is_empty() {
                    node.body.insert(
                        "mermaid_classes".to_string(),
                        Attr::Array(vec![Attr::str(shorthand_classes.to_string())]),
                    );
                }
                node.body.insert("kind".to_string(), Attr::str(kw));
                node.body.insert("fields".to_string(), Attr::Array(fields));
                if is_element {
                    node.body
                        .insert("element_kind_detail".to_string(), Attr::str(kw));
                } else {
                    let mut rmap = field_map;
                    if let Some(value) = rmap.get("verifymethod").cloned() {
                        rmap.insert("verifyMethod".to_string(), value.clone());
                        rmap.insert("verify_method".to_string(), value);
                    }
                    rmap.insert("kind".to_string(), Attr::str(kw));
                    node.extra_attrs
                        .insert("requirement".to_string(), Attr::Dict(rmap));
                }
            }
            i = j;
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
        if let Some(colon3) = find_seq_outside_quotes(text, 0, ":::") {
            let id = unquote(text.get(..colon3).unwrap_or("").trim());
            let class = text.get(colon3 + 3..).unwrap_or("").trim();
            if !id.is_empty() && !class.is_empty() {
                if !diagram.node_index.contains_key(&id) {
                    diagram.add_or_update_node(
                        &id,
                        Some(id.clone()),
                        None,
                        Some("element"),
                        None,
                        ln.no,
                        ln.col,
                    );
                }
                if let Some(node) = diagram.node_mut(&id) {
                    let entry = node
                        .body
                        .entry("mermaid_classes".to_string())
                        .or_insert_with(|| Attr::Array(Vec::new()));
                    if let Attr::Array(items) = entry {
                        if !items
                            .iter()
                            .any(|i| matches!(i, Attr::Str(s) if s == class))
                        {
                            items.push(Attr::str(class));
                        }
                    }
                }
                apply_directive(diagram, ln);
                i += 1;
                continue;
            }
        }
        let forward_arrow = find_seq_outside_quotes(text, 0, "->");
        let reverse_arrow = find_seq_outside_quotes(text, 0, "<-");
        let (source, target, relation, arrow_col) = if let Some(arrow) = forward_arrow {
            let before = text.get(..arrow).unwrap_or("").trim();
            let target = unquote(text.get(arrow + 2..).unwrap_or("").trim());
            let (source, relation) = if let Some((s, r)) = before.split_once(" - ") {
                (
                    unquote(s.trim()),
                    r.trim().trim_matches('-').trim().to_string(),
                )
            } else if let Some((s, r)) = before.rsplit_once('-') {
                (unquote(s.trim()), r.trim().to_string())
            } else {
                return Err(line_error(
                    ln,
                    arrow,
                    "requirement relation requires 'source - type -> target'",
                ));
            };
            (source, target, relation, arrow)
        } else if let Some(arrow) = reverse_arrow {
            let left = unquote(text.get(..arrow).unwrap_or("").trim());
            let rest = text.get(arrow + 2..).unwrap_or("").trim();
            let (relation, source) = if let Some((r, s)) = rest.rsplit_once(" - ") {
                (
                    r.trim().trim_matches('-').trim().to_string(),
                    unquote(s.trim()),
                )
            } else if let Some((r, s)) = rest.rsplit_once('-') {
                (r.trim().to_string(), unquote(s.trim()))
            } else {
                return Err(line_error(
                    ln,
                    arrow,
                    "requirement relation requires 'target <- type - source'",
                ));
            };
            (source, left, relation, arrow)
        } else {
            (String::new(), String::new(), String::new(), 0)
        };
        if !relation.is_empty() || !source.is_empty() || !target.is_empty() {
            if source.is_empty() || target.is_empty() || relation.is_empty() {
                return Err(line_error(
                    ln,
                    arrow_col,
                    "requirement relation requires source, type and target",
                ));
            }
            for endpoint in [&source, &target] {
                if !diagram.node_index.contains_key(endpoint) {
                    diagram.add_or_update_node(
                        endpoint,
                        Some(endpoint.clone()),
                        None,
                        Some("element"),
                        None,
                        ln.no,
                        ln.col,
                    );
                }
            }
            let mut edge = EdgeSpec::new(source.clone(), target.clone(), ln.no, ln.col);
            edge.label = Some(relation.clone());
            edge.edge_kind = "relation".to_string();
            edge.relation_kind = relation.to_ascii_lowercase();
            edge.body
                .insert("mermaid_relation".to_string(), Attr::str(relation));
            edge.body.insert("mermaid_raw".to_string(), Attr::str(text));
            diagram.edges.push(edge);
            i += 1;
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unrecognized requirementDiagram statement '{}'", text),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// C4
// ---------------------------------------------------------------------------

fn c4_args(inner: &str) -> Vec<String> {
    split_top_level(inner, ',')
        .into_iter()
        .map(|(_, s)| unquote(s.trim()))
        .collect()
}

fn is_c4_boundary_keyword(kw: &str) -> bool {
    kw.eq_ignore_ascii_case("Boundary")
        || kw.ends_with("_Boundary")
        || kw.eq_ignore_ascii_case("Enterprise_Boundary")
        || kw.eq_ignore_ascii_case("System_Boundary")
        || kw.eq_ignore_ascii_case("Container_Boundary")
        || kw.eq_ignore_ascii_case("Deployment_Node")
        || kw.eq_ignore_ascii_case("Deployment_Node_Lite")
        || kw.ends_with("_Node")
}

fn c4_element_kind(kw: &str) -> &'static str {
    if kw.starts_with("Person") {
        "actor"
    } else if kw.starts_with("Container") {
        "container"
    } else if kw.starts_with("Component") {
        "component"
    } else if kw.starts_with("System") || kw.starts_with("Node") || kw.starts_with("Queue") {
        "node"
    } else {
        "task"
    }
}

fn c4_is_element_keyword(kw: &str) -> bool {
    const ELEMENTS: &[&str] = &[
        "Person",
        "Person_Ext",
        "System",
        "System_Ext",
        "SystemDb",
        "SystemDb_Ext",
        "SystemQueue",
        "SystemQueue_Ext",
        "Container",
        "Container_Ext",
        "ContainerDb",
        "ContainerDb_Ext",
        "ContainerQueue",
        "ContainerQueue_Ext",
        "Component",
        "Component_Ext",
        "ComponentDb",
        "ComponentDb_Ext",
        "ComponentQueue",
        "ComponentQueue_Ext",
        "Node",
        "Node_Ext",
        "Node_Lite",
        "Deployment_Node",
        "Deployment_Node_Lite",
        "Actor",
        "Database",
        "Queue",
        "Boundary",
    ];
    ELEMENTS.iter().any(|e| e.eq_ignore_ascii_case(kw))
}

fn ensure_c4_node(
    diagram: &mut SemanticDiagram,
    id: &str,
    label: &str,
    kind: &str,
    c4_type: &str,
    args: &[String],
    parent: Option<&str>,
    line: u32,
    col: u32,
) {
    diagram.add_or_update_node(
        id,
        Some(label.to_string()),
        None,
        Some(kind),
        parent,
        line,
        col,
    );
    if let Some(node) = diagram.node_mut(id) {
        node.extra_attrs.insert(
            "architecture".to_string(),
            dict_from([
                ("c4_type", Attr::str(c4_type)),
                (
                    "args",
                    Attr::Array(args.iter().map(|a| Attr::str(a.clone())).collect()),
                ),
            ]),
        );
        node.body.insert("c4_type".to_string(), Attr::str(c4_type));
    }
}

fn parse_c4(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut boundaries: Vec<String> = Vec::new();
    for ln in lines {
        let text = ln.text.as_str();
        if text == "}" {
            if boundaries.pop().is_none() {
                return Err(line_error(ln, 0, "unexpected '}' in C4 diagram"));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                diagram.title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if strip_keyword(text, "caption").is_some()
            || strip_keyword(text, "footer").is_some()
            || strip_keyword(text, "header").is_some()
            || strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "UpdateLayoutConfig").is_some()
            || strip_keyword(text, "Layered").is_some()
            || strip_keyword(text, "AddElementTag").is_some()
            || strip_keyword(text, "AddRelTag").is_some()
            || strip_keyword(text, "UpdateElementStyle").is_some()
            || strip_keyword(text, "UpdateRelStyle").is_some()
            || strip_keyword(text, "UpdateBoundaryStyle").is_some()
            || strip_keyword(text, "UpdateLayoutConfig").is_some()
        {
            apply_directive(diagram, ln);
            continue;
        }
        let Some(paren) = find_char_outside_quotes(text, 0, '(') else {
            return Err(line_error(
                ln,
                0,
                format!("unrecognized C4 statement '{}'", text),
            ));
        };
        let keyword = text.get(..paren).unwrap_or("").trim();
        let Some(close) = find_seq_outside_quotes(text, paren + 1, ")") else {
            return Err(line_error(ln, paren, "unterminated C4 argument list"));
        };
        let inner = text.get(paren + 1..close).unwrap_or("");
        let args = c4_args(inner);
        let trailing = text.get(close + 1..).unwrap_or("").trim();
        let opens_block = trailing.starts_with('{');
        let lower_kw = keyword.to_ascii_lowercase();
        if lower_kw.starts_with("rel") || lower_kw == "birel" {
            let (Some(from), Some(to)) = (args.first(), args.get(1)) else {
                return Err(line_error(ln, paren, "C4 Rel requires source and target"));
            };
            let label = args.get(2).cloned().unwrap_or_default();
            let tech = args.get(3).cloned().unwrap_or_default();
            let invert = lower_kw.contains("back");
            let (src, dst) = if invert { (to, from) } else { (from, to) };
            for endpoint in [src, dst] {
                if !diagram.node_index.contains_key(endpoint) {
                    ensure_c4_node(
                        diagram,
                        endpoint,
                        endpoint,
                        "container",
                        "Implicit",
                        &[],
                        boundaries.last().map(String::as_str),
                        ln.no,
                        ln.col,
                    );
                }
            }
            let mut edge = EdgeSpec::new(src.clone(), dst.clone(), ln.no, ln.col);
            edge.label = if label.is_empty() { None } else { Some(label) };
            edge.edge_kind = "directed".to_string();
            edge.relation_kind = "association".to_string();
            let mut map = BTreeMap::new();
            map.insert("c4_relation".to_string(), Attr::str(keyword));
            if !tech.is_empty() {
                map.insert("technology".to_string(), Attr::str(tech));
            }
            map.insert(
                "args".to_string(),
                Attr::Array(args.iter().map(|a| Attr::str(a.clone())).collect()),
            );
            if lower_kw == "birel" {
                map.insert("bidirectional".to_string(), Attr::bool(true));
            }
            edge.body = map;
            diagram.edges.push(edge);
            continue;
        }
        if is_c4_boundary_keyword(keyword) {
            let Some(id) = args.first() else {
                return Err(line_error(ln, paren, "C4 boundary requires an id"));
            };
            let label = args.get(1).cloned().unwrap_or_else(|| id.clone());
            let parent = boundaries.last().cloned();
            diagram.add_or_update_cluster(
                id,
                Some(label),
                Some("container"),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            if let Some(cluster) = diagram.cluster_mut(id) {
                cluster
                    .body
                    .insert("c4_type".to_string(), Attr::str(keyword));
                if args.len() > 2 {
                    cluster.body.insert(
                        "args".to_string(),
                        Attr::Array(args.iter().skip(2).map(|a| Attr::str(a.clone())).collect()),
                    );
                }
            }
            if opens_block {
                boundaries.push(id.clone());
            }
            continue;
        }
        if lower_kw.starts_with("update") || lower_kw.starts_with("add") || lower_kw == "layered" {
            apply_directive(diagram, ln);
            continue;
        }
        if c4_is_element_keyword(keyword) {
            let Some(id) = args.first() else {
                return Err(line_error(
                    ln,
                    paren,
                    format!("C4 {keyword} requires an id"),
                ));
            };
            let label = args.get(1).cloned().unwrap_or_else(|| id.clone());
            let kind = c4_element_kind(keyword);
            ensure_c4_node(
                diagram,
                id,
                &label,
                kind,
                keyword,
                &args,
                boundaries.last().map(String::as_str),
                ln.no,
                ln.col,
            );
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unsupported C4 statement '{}'", keyword),
        ));
    }
    if let Some(key) = boundaries.last() {
        let (line, col) = diagram
            .cluster_index
            .get(key)
            .and_then(|&idx| diagram.clusters.get(idx))
            .map(|c| (c.line, c.col))
            .unwrap_or((1, 1));
        return Err(parse_error(
            line,
            col,
            format!("unclosed C4 boundary '{key}'"),
        ));
    }
    if !diagram.nodes.is_empty() || !diagram.edges.is_empty() || !diagram.clusters.is_empty() {
        let mut chart = chart_base("c4");
        let mut shapes: Vec<Attr> = Vec::new();
        for node in &diagram.nodes {
            let c4_type = match node.body.get("c4_type") {
                Some(Attr::Str(value)) => value.clone(),
                _ => "system".to_string(),
            };
            let args: Vec<String> = match node.extra_attrs.get("architecture") {
                Some(Attr::Dict(map)) => match map.get("args") {
                    Some(Attr::Array(items)) => items
                        .iter()
                        .filter_map(|item| match item {
                            Attr::Str(text) => Some(text.clone()),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            };
            let descr = args.get(2).cloned().unwrap_or_default();
            let parent = node.parent.clone().unwrap_or_else(|| "global".to_string());
            shapes.push(dict_from([
                ("id", Attr::str(node.key.clone())),
                ("label", Attr::str(node.label.clone())),
                ("descr", Attr::str(descr)),
                ("kind", Attr::str(c4_type)),
                ("parent", Attr::str(parent)),
            ]));
        }
        chart.insert("nodes".to_string(), Attr::Array(shapes));
        let mut boundaries: Vec<Attr> = Vec::new();
        for cluster in &diagram.clusters {
            let boundary_type = match cluster.body.get("args") {
                Some(Attr::Array(items)) => match items.first() {
                    Some(Attr::Str(text)) if !text.is_empty() => text.clone(),
                    _ => "system".to_string(),
                },
                _ => "system".to_string(),
            };
            let parent = cluster
                .parent
                .clone()
                .unwrap_or_else(|| "global".to_string());
            boundaries.push(dict_from([
                ("id", Attr::str(cluster.key.clone())),
                (
                    "label",
                    Attr::str(cluster.label.clone().unwrap_or_else(|| cluster.key.clone())),
                ),
                ("type", Attr::str(boundary_type)),
                ("parent", Attr::str(parent)),
            ]));
        }
        chart.insert("boundaries".to_string(), Attr::Array(boundaries));
        let mut relations: Vec<Attr> = Vec::new();
        for edge in &diagram.edges {
            let techn = match edge.body.get("technology") {
                Some(Attr::Str(value)) => value.clone(),
                _ => String::new(),
            };
            let bidirectional = matches!(edge.body.get("bidirectional"), Some(Attr::Bool(true)));
            relations.push(dict_from([
                ("from", Attr::str(edge.from.clone())),
                ("to", Attr::str(edge.to.clone())),
                ("label", Attr::str(edge.label.clone().unwrap_or_default())),
                ("techn", Attr::str(techn)),
                ("bidirectional", Attr::bool(bidirectional)),
            ]));
        }
        chart.insert("relations".to_string(), Attr::Array(relations));
        push_chart(
            diagram,
            "c4",
            chart,
            diagram.title.clone(),
            diagram.header_line,
            diagram.header_col,
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// sankey-beta
// ---------------------------------------------------------------------------

fn parse_csv_fields(text: &str) -> Result<Vec<String>, &'static str> {
    let chars: Vec<char> = text.chars().collect();
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut i = 0usize;
    let mut in_quotes = false;
    while i < chars.len() {
        let ch = chars[i];
        if in_quotes {
            if ch == '"' {
                if i + 1 < chars.len() && chars[i + 1] == '"' {
                    field.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
            } else {
                field.push(ch);
            }
            i += 1;
            continue;
        }
        match ch {
            '"' if field.trim().is_empty() => {
                in_quotes = true;
                field.clear();
            }
            ',' => {
                fields.push(field.trim().to_string());
                field.clear();
            }
            _ => field.push(ch),
        }
        i += 1;
    }
    if in_quotes {
        return Err("unterminated quoted CSV field");
    }
    fields.push(field.trim().to_string());
    Ok(fields)
}

fn parse_sankey(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut flows: Vec<Attr> = Vec::new();
    let mut categories: Vec<String> = Vec::new();
    for ln in lines {
        let text = ln.text.as_str();
        if strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "title").is_some()
        {
            if let Some(rest) = strip_keyword(text, "title")
                && !rest.trim().is_empty()
            {
                diagram.title = Some(unquote(rest.trim()));
            }
            add_directive_line(diagram, ln);
            continue;
        }
        let fields = parse_csv_fields(text)
            .map_err(|msg| line_error(ln, 0, format!("sankey CSV: {msg}")))?;
        if fields.len() != 3 {
            return Err(line_error(
                ln,
                0,
                format!(
                    "sankey line requires 3 CSV fields (from,to,value), got {}",
                    fields.len()
                ),
            ));
        }
        let from = fields[0].trim().to_string();
        let to = fields[1].trim().to_string();
        let value_raw = fields[2].trim().to_string();
        if from.is_empty() || to.is_empty() {
            return Err(line_error(
                ln,
                0,
                "sankey flow requires non-empty endpoints",
            ));
        }
        let Some(value) = parse_f64_token(&value_raw) else {
            return Err(line_error(
                ln,
                0,
                format!("invalid sankey value '{value_raw}': expected finite number"),
            ));
        };
        for node in [&from, &to] {
            if !categories.contains(node) {
                categories.push(node.clone());
            }
            diagram.add_or_update_node(
                node,
                Some(node.clone()),
                None,
                Some("task"),
                None,
                ln.no,
                ln.col,
            );
        }
        let mut edge = EdgeSpec::new(from.clone(), to.clone(), ln.no, ln.col);
        edge.label = Some(value_raw.clone());
        edge.edge_kind = "directed".to_string();
        edge.relation_kind = "association".to_string();
        edge.body
            .insert("flow_value".to_string(), Attr::float(value));
        edge.body.insert("mermaid_raw".to_string(), Attr::str(text));
        diagram.edges.push(edge);
        flows.push(dict_from([
            ("from", Attr::str(from)),
            ("to", Attr::str(to)),
            ("value", Attr::float(value)),
        ]));
    }
    let mut chart = chart_base("sankey");
    chart.insert(
        "categories".to_string(),
        Attr::Array(categories.into_iter().map(Attr::str).collect()),
    );
    chart.insert("flows".to_string(), Attr::Array(flows));
    push_chart(
        diagram,
        "sankey",
        chart,
        diagram.title.clone(),
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// quadrantChart
// ---------------------------------------------------------------------------

fn parse_axis_pair(rest: &str) -> (String, String) {
    if let Some(arrow) = find_seq_outside_quotes(rest, 0, "-->") {
        (
            unquote(rest.get(..arrow).unwrap_or("").trim()),
            unquote(rest.get(arrow + 3..).unwrap_or("").trim()),
        )
    } else {
        (unquote(rest.trim()), String::new())
    }
}

fn parse_quadrant(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut x_axis = (String::new(), String::new());
    let mut y_axis = (String::new(), String::new());
    let mut quadrants: BTreeMap<String, String> = BTreeMap::new();
    let mut points: Vec<Attr> = Vec::new();
    let mut point_labels: Vec<Attr> = Vec::new();
    let mut values: Vec<Attr> = Vec::new();
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "x-axis") {
            x_axis = parse_axis_pair(rest);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "y-axis") {
            y_axis = parse_axis_pair(rest);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "quadrant-1") {
            quadrants.insert("quadrant-1".to_string(), unquote(rest.trim()));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "quadrant-2") {
            quadrants.insert("quadrant-2".to_string(), unquote(rest.trim()));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "quadrant-3") {
            quadrants.insert("quadrant-3".to_string(), unquote(rest.trim()));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "quadrant-4") {
            quadrants.insert("quadrant-4".to_string(), unquote(rest.trim()));
            continue;
        }
        if strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "classDef").is_some()
            || strip_keyword(text, "class").is_some()
            || strip_keyword(text, "style").is_some()
        {
            add_directive_line(diagram, ln);
            continue;
        }
        let Some(colon) = find_char_outside_quotes(text, 0, ':') else {
            return Err(line_error(
                ln,
                0,
                format!("unrecognized quadrantChart statement '{}'", text),
            ));
        };
        let raw_label = text.get(..colon).unwrap_or("").trim();
        let label_part = raw_label
            .split_once(":::")
            .map(|(l, _)| l)
            .unwrap_or(raw_label);
        let label = unquote(label_part.trim());
        let rest = text.get(colon + 1..).unwrap_or("").trim();
        let Some((open, close)) = find_last_unclosed(rest, '[', ']') else {
            return Err(line_error(ln, colon + 1, "quadrant point requires [x, y]"));
        };
        let inner = rest.get(open + 1..close).unwrap_or("");
        let coords: Vec<&str> = inner.split(',').map(str::trim).collect();
        if coords.len() != 2 {
            return Err(line_error(
                ln,
                colon + 1,
                "quadrant point requires two coordinates",
            ));
        }
        let Some(x) = parse_f64_token(coords[0]) else {
            return Err(line_error(ln, colon + 1, "invalid quadrant x coordinate"));
        };
        let Some(y) = parse_f64_token(coords[1]) else {
            return Err(line_error(ln, colon + 1, "invalid quadrant y coordinate"));
        };
        if label.is_empty() {
            return Err(line_error(ln, 0, "quadrant point requires a label"));
        }
        points.push(dict_from([
            ("label", Attr::str(label.clone())),
            ("x", Attr::float(x)),
            ("y", Attr::float(y)),
        ]));
        point_labels.push(Attr::str(label));
        values.push(Attr::float(y));
    }
    diagram.title = title.clone();
    let mut chart = chart_base("quadrant");
    chart.insert("categories".to_string(), Attr::Array(point_labels));
    chart.insert(
        "series".to_string(),
        Attr::Array(vec![dict_from([
            ("name", Attr::str("points")),
            ("values", Attr::Array(values)),
        ])]),
    );
    chart.insert(
        "xAxis".to_string(),
        dict_from([("low", Attr::str(x_axis.0)), ("high", Attr::str(x_axis.1))]),
    );
    chart.insert(
        "yAxis".to_string(),
        dict_from([("low", Attr::str(y_axis.0)), ("high", Attr::str(y_axis.1))]),
    );
    chart.insert(
        "quadrants".to_string(),
        Attr::Dict(
            quadrants
                .into_iter()
                .map(|(k, v)| (k, Attr::str(v)))
                .collect(),
        ),
    );
    chart.insert("points".to_string(), Attr::Array(points));
    push_chart(
        diagram,
        "quadrant",
        chart,
        title,
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// zenuml
// ---------------------------------------------------------------------------

fn find_zen_arrow(text: &str) -> Option<(usize, &'static str)> {
    const ARROWS: &[&str] = &["-->", "->", "<--", "<-"];
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        for &arrow in ARROWS {
            if text.get(i..).is_some_and(|r| r.starts_with(arrow)) {
                return Some((i, arrow));
            }
        }
        i += 1;
    }
    None
}

fn parse_zenuml(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut blocks: Vec<String> = Vec::new();
    let mut block_counter = 0usize;
    let mut msg_number = 0usize;
    let mut participants: BTreeMap<String, ()> = BTreeMap::new();
    for ln in lines {
        let text = ln.text.as_str();
        if text == "}" {
            if blocks.pop().is_none() {
                return Err(line_error(ln, 0, "unexpected '}' in zenuml"));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                diagram.title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "return") {
            let _ = rest;
            apply_directive(diagram, ln);
            continue;
        }
        if let Some(rest) = text.strip_prefix('@') {
            let (kind_raw, id_raw) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let id = unquote(id_raw.trim());
            if id.is_empty() {
                return Err(line_error(ln, 0, "zenuml declaration requires a name"));
            }
            let kind = match kind_raw.trim().to_ascii_lowercase().as_str() {
                "actor" => "actor",
                "database" => "container",
                "boundary" | "control" | "entity" | "collections" => "lifeline",
                _ => "lifeline",
            };
            diagram.add_or_update_node(
                &id,
                Some(id.clone()),
                None,
                Some(kind),
                blocks.last().map(String::as_str),
                ln.no,
                ln.col,
            );
            if let Some(node) = diagram.node_mut(&id) {
                node.body
                    .insert("stereotype".to_string(), Attr::str(kind_raw.trim()));
            }
            participants.insert(id, ());
            continue;
        }
        let lower = text.to_ascii_lowercase();
        let block_prefixes = [
            "if", "while", "for", "par", "opt", "alt", "try", "catch", "finally", "group", "loop",
        ];
        let first_word = lower
            .split(|c: char| c.is_whitespace() || c == '(' || c == '{')
            .next()
            .unwrap_or("");
        if line_looks_like_block(text) && block_prefixes.contains(&first_word) {
            let key = format!("zen-block-{block_counter}");
            block_counter += 1;
            let parent = blocks.last().cloned();
            diagram.add_or_update_cluster(
                &key,
                Some(text.trim().to_string()),
                Some("combined_fragment"),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            if let Some(cluster) = diagram.cluster_mut(&key) {
                cluster.fragment_kind = Some(first_word.to_string());
                cluster.fragment_guards.push(text.trim().to_string());
            }
            blocks.push(key);
            continue;
        }
        if lower.starts_with("else") || lower.starts_with("catch") || lower.starts_with("finally") {
            if let Some(key) = blocks.last()
                && let Some(cluster) = diagram.cluster_mut(key)
            {
                cluster.fragment_guards.push(text.trim().to_string());
            }
            apply_directive(diagram, ln);
            continue;
        }
        if let Some((arrow_idx, arrow)) = find_zen_arrow(text) {
            let left = unquote(text.get(..arrow_idx).unwrap_or("").trim());
            let rest = text.get(arrow_idx + arrow.len()..).unwrap_or("").trim();
            let (right_raw, label) = match find_char_outside_quotes(rest, 0, ':') {
                Some(colon) => (
                    rest.get(..colon).unwrap_or("").trim(),
                    unquote(rest.get(colon + 1..).unwrap_or("").trim()),
                ),
                None => (rest, String::new()),
            };
            let right = unquote(right_raw);
            if left.is_empty() || right.is_empty() {
                return Err(line_error(
                    ln,
                    arrow_idx,
                    "zenuml message requires endpoints",
                ));
            }
            for endpoint in [&left, &right] {
                if !diagram.node_index.contains_key(endpoint) {
                    diagram.add_or_update_node(
                        endpoint,
                        Some(endpoint.clone()),
                        None,
                        Some("lifeline"),
                        blocks.last().map(String::as_str),
                        ln.no,
                        ln.col,
                    );
                    participants.insert(endpoint.clone(), ());
                }
            }
            let invert = arrow.starts_with('<');
            let (from, to) = if invert {
                (right.clone(), left.clone())
            } else {
                (left.clone(), right.clone())
            };
            let mut edge = EdgeSpec::new(from, to, ln.no, ln.col);
            edge.label = if label.is_empty() { None } else { Some(label) };
            edge.edge_kind = "message".to_string();
            edge.relation_kind = "association".to_string();
            edge.body
                .insert("mermaid_arrow".to_string(), Attr::str(arrow));
            let reply = arrow.starts_with("--") || invert;
            let seq = drawing_ir::features::sequence_message(
                if reply { "reply" } else { "message" },
                Some(arrow),
                reply,
                Some(msg_number as i64),
                None,
                None,
            );
            edge.extra_attrs.insert("sequence".to_string(), seq);
            diagram.edges.push(edge);
            msg_number += 1;
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unrecognized zenuml statement '{}'", text),
        ));
    }
    if let Some(key) = blocks.last() {
        let (line, col) = diagram
            .cluster_index
            .get(key)
            .and_then(|&idx| diagram.clusters.get(idx))
            .map(|c| (c.line, c.col))
            .unwrap_or((1, 1));
        return Err(parse_error(
            line,
            col,
            format!("unclosed zenuml block '{key}'"),
        ));
    }
    Ok(())
}

fn line_looks_like_block(text: &str) -> bool {
    let t = text.trim_end();
    t.ends_with('{') || t.starts_with("par") || t.starts_with("opt") || t.starts_with("alt")
}

// ---------------------------------------------------------------------------
// block-beta
// ---------------------------------------------------------------------------

fn statement_has_flow_op(stmt: &str) -> bool {
    let bytes = stmt.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    let mut depth = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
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
        match b {
            b'[' | b'(' | b'{' => depth += 1,
            b']' | b')' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            let next = bytes.get(i + 1).copied();
            if (b == b'-' && next.is_some_and(|n| matches!(n, b'-' | b'>' | b'.')))
                || (b == b'=' && next.is_some_and(|n| matches!(n, b'=' | b'>')))
                || (b == b'<' && next == Some(b'-'))
                || (b == b'~' && next == Some(b'~'))
            {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn parse_block(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut block_stack: Vec<String> = Vec::new();
    let mut block_counter = 0usize;
    for ln in lines {
        let text = ln.text.as_str();
        if text.eq_ignore_ascii_case("end") {
            if block_stack.pop().is_none() {
                return Err(line_error(ln, 0, "unexpected 'end' in block-beta"));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "columns") {
            let Some(n) = parse_i64_token(rest.trim()) else {
                return Err(line_error(ln, 0, "columns requires an integer"));
            };
            if n <= 0 {
                return Err(line_error(ln, 0, "columns must be positive"));
            }
            diagram.metadata.insert("columns".to_string(), Attr::int(n));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "block") {
            let rest = rest.trim().trim_start_matches(':');
            let (id_raw, span) = match rest.rsplit_once(':') {
                Some((head, tail)) if parse_i64_token(tail.trim()).is_some() => {
                    (head.trim(), parse_i64_token(tail.trim()))
                }
                _ => (rest.trim(), None),
            };
            let id = id_raw.to_string();
            let key = if id.is_empty() {
                let key = format!("block-{block_counter}");
                block_counter += 1;
                key
            } else {
                format!("block:{id}")
            };
            let parent = block_stack.last().cloned();
            diagram.add_or_update_cluster(
                &key,
                Some(if id.is_empty() { key.clone() } else { id }),
                Some("group"),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            if let Some(span) = span
                && let Some(cluster) = diagram.cluster_mut(&key)
            {
                cluster
                    .body
                    .insert("mermaid_block_span".to_string(), Attr::int(span));
            }
            block_stack.push(key);
            continue;
        }
        if strip_keyword(text, "title").is_some()
            || strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "style").is_some()
            || strip_keyword(text, "classDef").is_some()
            || strip_keyword(text, "class").is_some()
        {
            apply_directive(diagram, ln);
            continue;
        }
        let parent = block_stack.last().cloned();
        for (offset, stmt) in split_top_level(text, ';') {
            let trimmed = stmt.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lead = stmt.len() - stmt.trim_start().len();
            if statement_has_flow_op(trimmed) {
                parse_flow_statement_core(diagram, ln, offset + lead, trimmed, parent.as_deref())?;
            } else {
                let mut pos = 0usize;
                while pos < trimmed.len() {
                    while trimmed
                        .as_bytes()
                        .get(pos)
                        .is_some_and(|b| b.is_ascii_whitespace() || *b == b'&')
                    {
                        pos += 1;
                    }
                    if pos >= trimmed.len() {
                        break;
                    }
                    let (decl, next) = parse_flow_node_shared(trimmed, pos, ln, offset + lead)?;
                    let col = ln.col_at(offset + lead + pos);
                    diagram.add_or_update_node(
                        &decl.id,
                        decl.label,
                        decl.shape,
                        Some("task"),
                        parent.as_deref(),
                        ln.no,
                        col,
                    );
                    for class in decl.classes {
                        append_block_class(diagram, &decl.id, &class);
                    }
                    if let Some(cluster) = &parent
                        && let Some(node) = diagram.node_mut(&decl.id)
                    {
                        node.body
                            .insert("mermaid_block".to_string(), Attr::str(cluster.clone()));
                    }
                    let mut after = next;
                    while trimmed
                        .as_bytes()
                        .get(after)
                        .is_some_and(|b| b.is_ascii_whitespace())
                    {
                        after += 1;
                    }
                    if trimmed.as_bytes().get(after) == Some(&b':') {
                        let mut d = after + 1;
                        while trimmed
                            .as_bytes()
                            .get(d)
                            .is_some_and(|b| b.is_ascii_digit())
                        {
                            d += 1;
                        }
                        if d > after + 1
                            && let Some(span) =
                                parse_i64_token(trimmed.get(after + 1..d).unwrap_or(""))
                        {
                            if let Some(node) = diagram.node_mut(&decl.id) {
                                node.body
                                    .insert("mermaid_block_span".to_string(), Attr::int(span));
                            }
                            after = d;
                        }
                    }
                    pos = after;
                }
            }
        }
    }
    if let Some(key) = block_stack.last() {
        let (line, col) = diagram
            .cluster_index
            .get(key)
            .and_then(|&idx| diagram.clusters.get(idx))
            .map(|c| (c.line, c.col))
            .unwrap_or((1, 1));
        return Err(parse_error(line, col, format!("unclosed block '{key}'")));
    }
    if !diagram.nodes.is_empty() {
        let mut chart = chart_base("block");
        if let Some(columns) = diagram.metadata.get("columns").cloned() {
            chart.insert("columns".to_string(), columns);
        }
        let cells: Vec<Attr> = diagram
            .nodes
            .iter()
            .map(|node| {
                let span = match node.body.get("mermaid_block_span") {
                    Some(Attr::Int(span)) if *span > 0 => *span,
                    _ => 1,
                };
                dict_from([
                    ("label", Attr::str(node.label.clone())),
                    ("span", Attr::int(span)),
                    (
                        "shape",
                        Attr::str(node.shape.clone().unwrap_or_else(|| "rect".to_string())),
                    ),
                    (
                        "parent",
                        node.parent.clone().map(Attr::str).unwrap_or(Attr::str("")),
                    ),
                ])
            })
            .collect();
        chart.insert("nodes".to_string(), Attr::Array(cells));
        push_chart(
            diagram,
            "block",
            chart,
            diagram.title.clone(),
            diagram.header_line,
            diagram.header_col,
        );
    }
    Ok(())
}

// The block parser reuses the flowchart node/statement parsers via wrappers
// exposed from core_kinds' parent module.
fn parse_flow_node_shared(
    s: &str,
    pos: usize,
    line: &PrepLine,
    base_idx: usize,
) -> Result<(super::core_kinds::FlowNodeDecl, usize), FrontendError> {
    super::core_kinds::parse_flow_node_pub(s, pos, line, base_idx)
}

fn parse_flow_statement_core(
    diagram: &mut SemanticDiagram,
    line: &PrepLine,
    base_idx: usize,
    statement: &str,
    parent: Option<&str>,
) -> Result<(), FrontendError> {
    super::core_kinds::parse_flow_statement(diagram, line, base_idx, statement, parent)
}

fn append_block_class(diagram: &mut SemanticDiagram, key: &str, class: &str) {
    if let Some(node) = diagram.node_mut(key) {
        let entry = node
            .body
            .entry("mermaid_classes".to_string())
            .or_insert_with(|| Attr::Array(Vec::new()));
        if let Attr::Array(items) = entry {
            if !items
                .iter()
                .any(|i| matches!(i, Attr::Str(s) if s == class))
            {
                items.push(Attr::str(class));
            }
        } else {
            let old = entry.clone();
            *entry = Attr::Array(vec![old, Attr::str(class)]);
        }
    }
}

// ---------------------------------------------------------------------------
// packet-beta
// ---------------------------------------------------------------------------

fn parse_packet(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut fields: Vec<Attr> = Vec::new();
    let mut max_bit: i64 = 0;
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if strip_keyword(text, "accTitle").is_some() || strip_keyword(text, "accDescr").is_some() {
            add_directive_line(diagram, ln);
            continue;
        }
        let Some(colon) = find_char_outside_quotes(text, 0, ':') else {
            return Err(line_error(
                ln,
                0,
                format!("packet field requires ':' label ('{}')", text),
            ));
        };
        let range = text.get(..colon).unwrap_or("").trim();
        let label = unquote(text.get(colon + 1..).unwrap_or("").trim());
        let (start, end) = if let Some(dash) = range.find('-') {
            let start_raw = range.get(..dash).unwrap_or("").trim();
            let end_raw = range.get(dash + 1..).unwrap_or("").trim();
            let (Some(start), Some(end)) = (parse_i64_token(start_raw), parse_i64_token(end_raw))
            else {
                return Err(line_error(ln, 0, "packet field range must be integers"));
            };
            (start, end)
        } else {
            let Some(bit) = parse_i64_token(range) else {
                return Err(line_error(ln, 0, "packet field range must be integers"));
            };
            (bit, bit)
        };
        if start < 0 || end < start {
            return Err(line_error(ln, 0, "packet field range must be start <= end"));
        }
        max_bit = max_bit.max(end + 1);
        fields.push(dict_from([
            ("start", Attr::int(start)),
            ("end", Attr::int(end)),
            ("label", Attr::str(label)),
        ]));
    }
    diagram.title = title.clone();
    let label = title.clone().unwrap_or_else(|| "packet".to_string());
    let key = "packet";
    diagram.add_or_update_node(
        key,
        Some(label.clone()),
        Some("rect".to_string()),
        Some("packet"),
        None,
        diagram.header_line,
        diagram.header_col,
    );
    let mut pmap = BTreeMap::new();
    pmap.insert("kind".to_string(), Attr::str("packet-beta"));
    pmap.insert("title".to_string(), Attr::str(label));
    pmap.insert("fields".to_string(), Attr::Array(fields.clone()));
    pmap.insert("bits".to_string(), Attr::int(max_bit));
    if let Some(node) = diagram.node_mut(key) {
        node.extra_attrs
            .insert("packet".to_string(), Attr::Dict(pmap));
        node.body.insert("fields".to_string(), Attr::Array(fields));
        node.body.insert("bits".to_string(), Attr::int(max_bit));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// kanban
// ---------------------------------------------------------------------------

fn parse_kanban_item(
    text: &str,
    ln: &PrepLine,
) -> Result<(Option<String>, String, Option<BTreeMap<String, Attr>>), FrontendError> {
    let (main, meta) = match find_seq_outside_quotes(text, 0, "@{") {
        Some(pos) => {
            let Some(close) = find_seq_outside_quotes(text, pos + 2, "}") else {
                return Err(line_error(ln, pos, "unterminated kanban metadata '@{...}'"));
            };
            let inner = text.get(pos + 2..close).unwrap_or("");
            let mut map = BTreeMap::new();
            for (_, part) in split_top_level(inner, ',') {
                if let Some(colon) = find_char_outside_quotes(part, 0, ':') {
                    let key = part.get(..colon).unwrap_or("").trim().to_string();
                    let value = unquote(part.get(colon + 1..).unwrap_or("").trim());
                    if !key.is_empty() {
                        map.insert(key, Attr::str(value));
                    }
                }
            }
            (text.get(..pos).unwrap_or("").trim(), Some(map))
        }
        None => (text.trim(), None),
    };
    if let Some(open) = main.find('[') {
        if let Some(close_rel) = main.get(open + 1..).and_then(|r| r.find(']')) {
            let close = open + 1 + close_rel;
            let id_part = main.get(..open).unwrap_or("").trim();
            let label = unquote(main.get(open + 1..close).unwrap_or("").trim());
            let id = if id_part.is_empty() {
                None
            } else {
                Some(unquote(id_part))
            };
            return Ok((id, label, meta));
        }
        return Err(line_error(
            ln,
            open,
            "unterminated kanban item label '[...]'",
        ));
    }
    Ok((None, unquote(main), meta))
}

fn parse_kanban(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut current_column: Option<String> = None;
    let mut column_indent: Option<usize> = None;
    let mut column_counter = 0usize;
    let mut task_counter = 0usize;
    for ln in lines {
        let text = ln.text.as_str();
        let (id_opt, label, meta) = parse_kanban_item(text, ln)?;
        let is_column = match (current_column.is_some(), column_indent) {
            (false, _) => true,
            (true, Some(indent)) => ln.indent <= indent,
            _ => false,
        };
        if is_column {
            let key = format!("column-{column_counter}");
            column_counter += 1;
            diagram.add_or_update_cluster(
                &key,
                Some(label.clone()),
                Some("group"),
                None,
                ln.no,
                ln.col,
            );
            if let Some(cluster) = diagram.cluster_mut(&key) {
                if let Some(id) = &id_opt {
                    cluster
                        .body
                        .insert("mermaid_id".to_string(), Attr::str(id.clone()));
                }
                if let Some(meta) = meta {
                    cluster
                        .body
                        .insert("metadata".to_string(), Attr::Dict(meta));
                }
            }
            current_column = Some(key);
            column_indent = Some(ln.indent);
        } else if let Some(column) = &current_column {
            let key = id_opt.unwrap_or_else(|| {
                let key = format!("task-{task_counter}");
                task_counter += 1;
                key
            });
            diagram.add_or_update_node(
                &key,
                Some(label.clone()),
                None,
                Some("task"),
                Some(column),
                ln.no,
                ln.col,
            );
            if let Some(node) = diagram.node_mut(&key) {
                node.body
                    .insert("mermaid_column".to_string(), Attr::str(column.clone()));
                if let Some(meta) = meta {
                    node.body.insert("metadata".to_string(), Attr::Dict(meta));
                }
            }
        }
    }
    if !diagram.clusters.is_empty() {
        let mut chart = chart_base("kanban");
        let mut columns: Vec<Attr> = Vec::new();
        for cluster in &diagram.clusters {
            let label = cluster.label.clone().unwrap_or_default();
            let id = match cluster.body.get("mermaid_id") {
                Some(Attr::Str(id)) => id.clone(),
                _ => cluster.key.clone(),
            };
            let tasks: Vec<Attr> = diagram
                .nodes
                .iter()
                .filter(|node| node.parent.as_deref() == Some(cluster.key.as_str()))
                .map(|node| {
                    let mut task = BTreeMap::new();
                    task.insert("id".to_string(), Attr::str(node.key.clone()));
                    task.insert("label".to_string(), Attr::str(node.label.clone()));
                    if let Some(meta) = node.body.get("metadata") {
                        task.insert("metadata".to_string(), meta.clone());
                    }
                    Attr::Dict(task)
                })
                .collect();
            columns.push(dict_from([
                ("id", Attr::str(id)),
                ("label", Attr::str(label)),
                ("tasks", Attr::Array(tasks)),
            ]));
        }
        chart.insert("nodes".to_string(), Attr::Array(columns));
        push_chart(
            diagram,
            "kanban",
            chart,
            diagram.title.clone(),
            diagram.header_line,
            diagram.header_col,
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// architecture-beta
// ---------------------------------------------------------------------------

fn parse_arch_decl(
    rest: &str,
    ln: &PrepLine,
) -> Result<(String, Option<String>, Option<String>, Option<String>), FrontendError> {
    let rest = rest.trim();
    if rest.is_empty() {
        return Err(line_error(ln, 0, "architecture declaration requires an id"));
    }
    let mut pos = 0usize;
    let bytes = rest.as_bytes();
    while pos < bytes.len()
        && !bytes[pos].is_ascii_whitespace()
        && bytes[pos] != b'('
        && bytes[pos] != b'['
    {
        pos += 1;
    }
    let id = rest.get(..pos).unwrap_or("").trim().to_string();
    if id.is_empty() {
        return Err(line_error(ln, 0, "architecture declaration requires an id"));
    }
    let mut icon = None;
    let mut label = None;
    let mut work = rest.get(pos..).unwrap_or("").trim_start();
    if work.starts_with('(') {
        let Some(close) = find_seq_outside_quotes(work, 1, ")") else {
            return Err(line_error(
                ln,
                pos,
                "unterminated architecture icon '(...)'",
            ));
        };
        icon = Some(unquote(work.get(1..close).unwrap_or("")));
        work = work.get(close + 1..).unwrap_or("").trim_start();
    }
    if work.starts_with('[') {
        let Some(close) = find_seq_outside_quotes(work, 1, "]") else {
            return Err(line_error(
                ln,
                pos,
                "unterminated architecture label '[...]'",
            ));
        };
        label = Some(unquote(work.get(1..close).unwrap_or("")));
        work = work.get(close + 1..).unwrap_or("").trim_start();
    }
    let group = if let Some(after_in) = strip_keyword(work, "in") {
        let g = after_in.trim();
        if g.is_empty() { None } else { Some(unquote(g)) }
    } else {
        None
    };
    Ok((id, icon, label, group))
}

fn parse_arch_endpoint(raw: &str, right_port_first: bool) -> (String, Option<String>) {
    let raw = raw.trim();
    let parts = if right_port_first {
        raw.split_once(':')
    } else {
        raw.rsplit_once(':')
    };
    let (id_part, port) = match parts {
        Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => {
            if right_port_first {
                (b.trim(), Some(a.trim().to_string()))
            } else {
                (a.trim(), Some(b.trim().to_string()))
            }
        }
        _ => (raw, None),
    };
    let clean_id = if let Some(open) = id_part.find('{') {
        id_part.get(..open).unwrap_or(id_part).trim().to_string()
    } else {
        id_part.trim().to_string()
    };
    (unquote(&clean_id), port)
}

fn ensure_arch_group(diagram: &mut SemanticDiagram, group: &str, line: u32, col: u32) -> String {
    let key = format!("arch-group:{group}");
    if !diagram.cluster_index.contains_key(&key) {
        diagram.add_or_update_cluster(
            &key,
            Some(group.to_string()),
            Some("group"),
            None,
            line,
            col,
        );
    }
    key
}

fn parse_architecture(
    diagram: &mut SemanticDiagram,
    lines: &[PrepLine],
) -> Result<(), FrontendError> {
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                diagram.title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "style").is_some()
            || strip_keyword(text, "classDef").is_some()
            || strip_keyword(text, "class").is_some()
        {
            add_directive_line(diagram, ln);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "group") {
            let (id, icon, label, _group) = parse_arch_decl(rest, ln)?;
            let key = ensure_arch_group(diagram, &id, ln.no, ln.col);
            if let Some(cluster) = diagram.cluster_mut(&key) {
                cluster.label = Some(label.unwrap_or_else(|| id.clone()));
                cluster
                    .body
                    .insert("arch_kind".to_string(), Attr::str("group"));
                if let Some(icon) = icon {
                    cluster.body.insert("icon".to_string(), Attr::str(icon));
                }
            }
            continue;
        }
        if let Some(rest) =
            strip_keyword(text, "service").or_else(|| strip_keyword(text, "junction"))
        {
            let is_junction = text
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("junction");
            let (id, icon, label, group) = parse_arch_decl(rest, ln)?;
            let parent = group
                .as_deref()
                .map(|g| ensure_arch_group(diagram, g, ln.no, ln.col));
            diagram.add_or_update_node(
                &id,
                Some(label.clone().unwrap_or_else(|| id.clone())),
                None,
                Some("architecture"),
                parent.as_deref(),
                ln.no,
                ln.col,
            );
            if let Some(node) = diagram.node_mut(&id) {
                let mut amap = BTreeMap::new();
                amap.insert(
                    "kind".to_string(),
                    Attr::str(if is_junction { "junction" } else { "service" }),
                );
                if let Some(icon) = &icon {
                    amap.insert("icon".to_string(), Attr::str(icon.clone()));
                }
                if let Some(group) = &group {
                    amap.insert("group".to_string(), Attr::str(group.clone()));
                }
                node.extra_attrs
                    .insert("architecture".to_string(), Attr::Dict(amap));
                if let Some(icon) = icon {
                    node.body.insert("icon".to_string(), Attr::str(icon));
                }
            }
            continue;
        }
        let arrow = ["-->", "<--", "->", "<-", "--"]
            .iter()
            .filter_map(|&op| find_seq_outside_quotes(text, 0, op).map(|i| (i, op)))
            .min_by_key(|(i, _)| *i);
        let Some((arrow_idx, arrow)) = arrow else {
            return Err(line_error(
                ln,
                0,
                format!("unrecognized architecture-beta statement '{}'", text),
            ));
        };
        let left_raw = text.get(..arrow_idx).unwrap_or("").trim();
        let right_raw = text.get(arrow_idx + arrow.len()..).unwrap_or("").trim();
        let (left_id, left_port) = parse_arch_endpoint(left_raw, false);
        let (right_id, right_port) = parse_arch_endpoint(right_raw, true);
        if left_id.is_empty() || right_id.is_empty() {
            return Err(line_error(
                ln,
                arrow_idx,
                "architecture edge requires two endpoints",
            ));
        }
        for endpoint in [&left_id, &right_id] {
            if !diagram.node_index.contains_key(endpoint) {
                diagram.add_or_update_node(
                    endpoint,
                    Some(endpoint.clone()),
                    None,
                    Some("architecture"),
                    None,
                    ln.no,
                    ln.col,
                );
            }
        }
        let invert = arrow.starts_with('<') && !arrow.ends_with('>');
        let (from, to, source_port, target_port) = if invert {
            (right_id, left_id, right_port, left_port)
        } else {
            (left_id, right_id, left_port, right_port)
        };
        let mut edge = EdgeSpec::new(from, to, ln.no, ln.col);
        edge.edge_kind = if arrow == "--" {
            "undirected".to_string()
        } else {
            "directed".to_string()
        };
        edge.relation_kind = "association".to_string();
        edge.source_port = source_port;
        edge.target_port = target_port;
        edge.body
            .insert("mermaid_arrow".to_string(), Attr::str(arrow));
        diagram.edges.push(edge);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// radar-beta
// ---------------------------------------------------------------------------

fn merge_radar_braces(lines: &[PrepLine]) -> Vec<PrepLine> {
    let mut out: Vec<PrepLine> = Vec::new();
    let mut depth = 0i32;
    for ln in lines {
        if let Some(prev) = out.last_mut()
            && depth > 0
        {
            prev.text.push(' ');
            prev.text.push_str(&ln.text);
        } else {
            out.push(ln.clone());
        }
        let mut in_quote: Option<char> = None;
        let mut escape = false;
        for ch in ln.text.chars() {
            if escape {
                escape = false;
                continue;
            }
            if let Some(q) = in_quote {
                if q == '"' && ch == 92 as char {
                    escape = true;
                } else if ch == q {
                    in_quote = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' => in_quote = Some(ch),
                '{' => depth += 1,
                '}' => depth = (depth - 1).max(0),
                _ => {}
            }
        }
    }
    out
}

fn parse_radar(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let lines = merge_radar_braces(lines);
    let lines = &lines[..];
    let mut title = diagram.title.clone();
    let mut axes: Vec<Attr> = Vec::new();
    let mut categories: Vec<Attr> = Vec::new();
    let mut series: Vec<Attr> = Vec::new();
    let mut options: BTreeMap<String, Attr> = BTreeMap::new();
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "axis") {
            for (_, part) in split_top_level(rest, ',') {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                if let Some(open) = part.find('[')
                    && let Some(close_rel) = part.get(open + 1..).and_then(|r| r.rfind(']'))
                {
                    let id = unquote(part.get(..open).unwrap_or("").trim());
                    let label = unquote(
                        part.get(open + 1..open + 1 + close_rel)
                            .unwrap_or("")
                            .trim(),
                    );
                    axes.push(dict_from([
                        ("id", Attr::str(id.clone())),
                        ("label", Attr::str(label)),
                    ]));
                    categories.push(Attr::str(id));
                } else {
                    let label = unquote(part);
                    axes.push(dict_from([
                        ("id", Attr::str(label.clone())),
                        ("label", Attr::str(label.clone())),
                    ]));
                    categories.push(Attr::str(label));
                }
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "curve") {
            let rest = rest.trim();
            let (header, values_inner) = match find_char_outside_quotes(rest, 0, '{') {
                Some(open) => {
                    let close = find_char_outside_quotes(rest, open + 1, '}').ok_or_else(|| {
                        line_error(ln, open, "unterminated radar curve values '{...}'")
                    })?;
                    (
                        rest.get(..open).unwrap_or("").trim().to_string(),
                        rest.get(open + 1..close).unwrap_or("").trim().to_string(),
                    )
                }
                None => (rest.to_string(), String::new()),
            };
            let (id, label) = if let Some(open) = header.find('[') {
                if let Some(close_rel) = header.get(open + 1..).and_then(|r| r.rfind(']')) {
                    (
                        unquote(header.get(..open).unwrap_or("").trim()),
                        unquote(
                            header
                                .get(open + 1..open + 1 + close_rel)
                                .unwrap_or("")
                                .trim(),
                        ),
                    )
                } else {
                    return Err(line_error(ln, 0, "unterminated radar curve label"));
                }
            } else {
                let l = unquote(&header);
                (l.clone(), l)
            };
            let value_parts: Vec<&str> = if values_inner.contains(',') {
                values_inner.split(',').map(str::trim).collect()
            } else {
                values_inner.split_whitespace().collect()
            };
            let mut values = Vec::new();
            for raw in value_parts {
                let raw = raw.trim();
                if raw.is_empty() {
                    continue;
                }
                let numeric = if let Some((_, rhs)) = raw.rsplit_once(':') {
                    rhs.trim()
                } else {
                    let last = raw.split_whitespace().last().unwrap_or(raw);
                    if last != raw || parse_f64_token(raw).is_some() {
                        last
                    } else {
                        raw
                    }
                };
                let v = parse_f64_token(numeric).unwrap_or(0.0);
                values.push(Attr::float(v));
            }
            series.push(dict_from([
                ("name", Attr::str(label)),
                ("id", Attr::str(id)),
                ("values", Attr::Array(values)),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "showLegend") {
            let value = rest.trim().eq_ignore_ascii_case("true");
            options.insert("showLegend".to_string(), Attr::bool(value));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "max") {
            let Some(v) = parse_f64_token(rest.trim()) else {
                return Err(line_error(ln, 0, "radar max requires a number"));
            };
            options.insert("max".to_string(), Attr::float(v));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "min") {
            let Some(v) = parse_f64_token(rest.trim()) else {
                return Err(line_error(ln, 0, "radar min requires a number"));
            };
            options.insert("min".to_string(), Attr::float(v));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "ticks") {
            let Some(v) = parse_i64_token(rest.trim()) else {
                return Err(line_error(ln, 0, "radar ticks requires an integer"));
            };
            options.insert("ticks".to_string(), Attr::int(v));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "graticule") {
            options.insert("graticule".to_string(), Attr::str(unquote(rest.trim())));
            continue;
        }
        if strip_keyword(text, "accTitle").is_some() || strip_keyword(text, "accDescr").is_some() {
            add_directive_line(diagram, ln);
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unrecognized radar-beta statement '{}'", text),
        ));
    }
    diagram.title = title.clone();
    let mut chart = chart_base("radar");
    chart.insert("categories".to_string(), Attr::Array(categories));
    chart.insert("axes".to_string(), Attr::Array(axes));
    chart.insert("series".to_string(), Attr::Array(series));
    for (k, v) in options {
        chart.insert(k, v);
    }
    push_chart(
        diagram,
        "radar",
        chart,
        title,
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// treemap-beta
// ---------------------------------------------------------------------------

fn parse_treemap(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut nodes: Vec<Attr> = Vec::new();
    let mut categories: Vec<Attr> = Vec::new();
    let mut values: Vec<Attr> = Vec::new();
    let mut node_count = 0usize;
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "classDef").is_some()
            || strip_keyword(text, "class").is_some()
            || strip_keyword(text, "style").is_some()
        {
            apply_directive(diagram, ln);
            continue;
        }
        let split_class = |raw: &str| -> (String, Option<String>) {
            match raw.split_once(":::") {
                Some((head, cls)) => (head.trim().to_string(), Some(cls.trim().to_string())),
                None => (raw.trim().to_string(), None),
            }
        };
        let mut value_colon: Option<usize> = None;
        let mut search = 0usize;
        while let Some(idx) = find_char_outside_quotes(text, search, ':') {
            let prev_colon = idx > 0 && text.as_bytes().get(idx - 1) == Some(&b':');
            let next_colon = text.as_bytes().get(idx + 1) == Some(&b':');
            let is_class_marker = prev_colon || next_colon;
            if is_class_marker {
                search = idx + 1;
                continue;
            }
            value_colon = Some(idx);
            break;
        }
        let (label, value, classes) = if let Some(colon) = value_colon {
            let (label_raw, label_cls) = split_class(text.get(..colon).unwrap_or("").trim());
            let label = unquote(&label_raw);
            let raw_val = text.get(colon + 1..).unwrap_or("").trim();
            let (value_raw, value_cls) = split_class(raw_val);
            let Some(value) = parse_f64_token(&value_raw) else {
                return Err(line_error(
                    ln,
                    colon + 1,
                    format!("invalid treemap value '{raw_val}': expected finite number"),
                ));
            };
            let cls = value_cls.or(label_cls);
            (label, Some(value), cls)
        } else {
            let (label_raw, label_cls) = split_class(text);
            (unquote(&label_raw), None, label_cls)
        };
        if label.is_empty() {
            return Err(line_error(ln, 0, "treemap item requires a label"));
        }
        while stack.last().is_some_and(|(indent, _)| *indent >= ln.indent) {
            stack.pop();
        }
        let parent = stack.last().map(|(_, label)| label.clone());
        let key = format!("node-{node_count}");
        node_count += 1;
        let mut map = BTreeMap::new();
        map.insert("label".to_string(), Attr::str(label.clone()));
        map.insert("index".to_string(), Attr::int((node_count - 1) as i64));
        map.insert("depth".to_string(), Attr::int(stack.len() as i64));
        if let Some(parent) = &parent {
            map.insert("parent".to_string(), Attr::str(parent.clone()));
        }
        if let Some(cls) = classes {
            map.insert("class".to_string(), Attr::str(cls));
        }
        if let Some(value) = value {
            map.insert("value".to_string(), Attr::float(value));
            values.push(Attr::float(value));
            categories.push(Attr::str(label.clone()));
        }
        nodes.push(Attr::Dict(map));
        stack.push((ln.indent, label));
        let _ = key;
    }
    diagram.title = title.clone();
    let mut chart = chart_base("treemap");
    chart.insert("categories".to_string(), Attr::Array(categories));
    chart.insert(
        "series".to_string(),
        Attr::Array(vec![dict_from([
            ("name", Attr::str("values")),
            ("values", Attr::Array(values)),
        ])]),
    );
    chart.insert("nodes".to_string(), Attr::Array(nodes));
    push_chart(
        diagram,
        "treemap",
        chart,
        title,
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// xychart-beta
// ---------------------------------------------------------------------------

fn parse_number_list(raw: &str) -> Option<Vec<f64>> {
    let inner = raw.trim();
    let inner = inner.strip_prefix('[').unwrap_or(inner);
    let inner = inner.strip_suffix(']').unwrap_or(inner);
    let parts: Vec<&str> = if inner.contains(',') {
        inner.split(',').map(str::trim).collect()
    } else {
        inner.split_whitespace().collect()
    };
    let mut out = Vec::new();
    for part in parts {
        if part.is_empty() {
            continue;
        }
        out.push(parse_f64_token(part)?);
    }
    Some(out)
}

fn chart_x_range(_series: &mut Vec<Attr>, _raw: &str) {}

fn parse_xychart(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut categories: Vec<Attr> = Vec::new();
    let mut series: Vec<Attr> = Vec::new();
    let mut x_label: Option<String> = None;
    let mut y_label: Option<String> = None;
    let mut y_min: Option<f64> = None;
    let mut y_max: Option<f64> = None;
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "x-axis") {
            let rest = rest.trim();
            if let Some(open) = find_char_outside_quotes(rest, 0, '[') {
                let close = find_char_outside_quotes(rest, open + 1, ']')
                    .ok_or_else(|| line_error(ln, open, "unterminated x-axis category list"))?;
                let prefix = rest.get(..open).unwrap_or("").trim();
                if !prefix.is_empty() {
                    x_label = Some(unquote(prefix));
                }
                let inner = rest.get(open + 1..close).unwrap_or("");
                categories = inner
                    .split(',')
                    .map(|s| unquote(s.trim()))
                    .filter(|s| !s.is_empty())
                    .map(Attr::str)
                    .collect();
            } else if let Some(arrow) = find_seq_outside_quotes(rest, 0, "-->") {
                let prefix = rest.get(..arrow).unwrap_or("").trim();
                if !prefix.is_empty() {
                    x_label = Some(unquote(prefix));
                }
                chart_x_range(&mut series, rest);
            } else {
                categories = rest
                    .split(',')
                    .map(|s| unquote(s.trim()))
                    .filter(|s| !s.is_empty())
                    .map(Attr::str)
                    .collect();
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "y-axis") {
            let rest = rest.trim();
            let mut work = rest;
            if work.starts_with('"') || work.starts_with('\'') {
                let quote = work.chars().next().unwrap_or('"');
                if let Some(close_rel) = work.get(1..).and_then(|r| r.find(quote)) {
                    y_label = Some(work.get(1..1 + close_rel).unwrap_or("").to_string());
                    work = work.get(1 + close_rel + 1..).unwrap_or("").trim();
                }
            }
            if let Some(arrow) = find_seq_outside_quotes(work, 0, "-->") {
                let before = work.get(..arrow).unwrap_or("").trim();
                let after = work.get(arrow + 3..).unwrap_or("").trim();
                if !before.is_empty() {
                    if let Some(v) =
                        parse_f64_token(before.split_whitespace().last().unwrap_or(before))
                    {
                        y_min = Some(v);
                    } else {
                        y_label = Some(unquote(before));
                    }
                }
                if !after.is_empty() {
                    let Some(v) = parse_f64_token(after.split_whitespace().next().unwrap_or(after))
                    else {
                        return Err(line_error(ln, 0, "invalid y-axis max"));
                    };
                    y_max = Some(v);
                }
            } else if !work.is_empty() {
                if let Some(v) = parse_f64_token(work) {
                    y_min = Some(v);
                } else {
                    y_label = Some(unquote(work));
                }
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "bar") {
            let rest = rest.trim();
            let (name_raw, list_raw) = match find_char_outside_quotes(rest, 0, '[') {
                Some(open) => (
                    rest.get(..open).unwrap_or("").trim(),
                    rest.get(open..).unwrap_or(""),
                ),
                None => ("", rest),
            };
            let Some(values) = parse_number_list(list_raw) else {
                return Err(line_error(ln, 0, "invalid xychart bar values"));
            };
            let name = if name_raw.is_empty() {
                "bar".to_string()
            } else {
                unquote(name_raw)
            };
            series.push(dict_from([
                ("name", Attr::str(name)),
                ("type", Attr::str("bar")),
                (
                    "values",
                    Attr::Array(values.into_iter().map(Attr::float).collect()),
                ),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "line") {
            let rest = rest.trim();
            let (name_raw, list_raw) = match find_char_outside_quotes(rest, 0, '[') {
                Some(open) => (
                    rest.get(..open).unwrap_or("").trim(),
                    rest.get(open..).unwrap_or(""),
                ),
                None => ("", rest),
            };
            let Some(values) = parse_number_list(list_raw) else {
                return Err(line_error(ln, 0, "invalid xychart line values"));
            };
            let name = if name_raw.is_empty() {
                "line".to_string()
            } else {
                unquote(name_raw)
            };
            series.push(dict_from([
                ("name", Attr::str(name)),
                ("type", Attr::str("line")),
                (
                    "values",
                    Attr::Array(values.into_iter().map(Attr::float).collect()),
                ),
            ]));
            continue;
        }
        if strip_keyword(text, "accTitle").is_some() || strip_keyword(text, "accDescr").is_some() {
            add_directive_line(diagram, ln);
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unrecognized xychart-beta statement '{}'", text),
        ));
    }
    diagram.title = title.clone();
    let mut chart = chart_base("xy");
    chart.insert("categories".to_string(), Attr::Array(categories));
    chart.insert("series".to_string(), Attr::Array(series));
    let mut xmap = BTreeMap::new();
    if let Some(label) = x_label {
        xmap.insert("label".to_string(), Attr::str(label));
    }
    chart.insert("xAxis".to_string(), Attr::Dict(xmap));
    let mut ymap = BTreeMap::new();
    if let Some(label) = y_label {
        ymap.insert("label".to_string(), Attr::str(label));
    }
    if let Some(min) = y_min {
        ymap.insert("min".to_string(), Attr::float(min));
    }
    if let Some(max) = y_max {
        ymap.insert("max".to_string(), Attr::float(max));
    }
    chart.insert("yAxis".to_string(), Attr::Dict(ymap));
    push_chart(
        diagram,
        "xy",
        chart,
        title,
        diagram.header_line,
        diagram.header_col,
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// venn-beta / ishikawa-beta / wardley-beta
// ---------------------------------------------------------------------------

fn split_venn_atom(raw: &str) -> (String, Option<String>, Option<f64>) {
    let mut head = String::new();
    let mut label = None;
    let mut value = None;
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    let mut bracket_depth = 0usize;
    let mut bracket_start = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'[' => {
                if bracket_depth == 0 {
                    bracket_start = Some(i);
                }
                bracket_depth += 1;
            }
            b']' => {
                bracket_depth = bracket_depth.saturating_sub(1);
                if bracket_depth == 0
                    && let Some(start) = bracket_start.take()
                {
                    label = Some(unquote(trimmed.get(start + 1..i).unwrap_or("")));
                }
            }
            b':' if bracket_depth == 0 => {
                let rest = trimmed.get(i + 1..).unwrap_or("").trim();
                value = parse_f64_token(rest);
                head = trimmed.get(..i).unwrap_or("").trim().to_string();
                return (unquote(&head), label, value);
            }
            _ => {}
        }
        i += 1;
    }
    if head.is_empty() {
        // Remove bracket suffix from the atom name.
        if let Some(start) = trimmed.find('[') {
            head = trimmed.get(..start).unwrap_or("").trim().to_string();
        } else {
            head = trimmed.to_string();
        }
    }
    (unquote(&head), label, value)
}

fn parse_venn(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut sets: Vec<Attr> = Vec::new();
    let mut unions: Vec<Attr> = Vec::new();
    let mut details: Vec<Attr> = Vec::new();
    let mut styles: Vec<Attr> = Vec::new();
    let mut current_owner: Option<String> = None;
    let mut detail_count = 0usize;
    let (first_line, first_col) = lines
        .first()
        .map(|l| (l.no, l.col))
        .unwrap_or((diagram.header_line, diagram.header_col));
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if strip_keyword(text, "accTitle").is_some()
            || strip_keyword(text, "accDescr").is_some()
            || strip_keyword(text, "config").is_some()
            || strip_keyword(text, "theme").is_some()
        {
            add_directive_line(diagram, ln);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "set") {
            let (name, label, value) = split_venn_atom(rest);
            if name.is_empty() {
                return Err(line_error(ln, 0, "venn set requires a name"));
            }
            diagram.add_or_update_node(
                &format!("venn:set:{name}"),
                Some(label.clone().unwrap_or_else(|| name.clone())),
                Some("circle".to_string()),
                Some("set"),
                None,
                ln.no,
                ln.col,
            );
            let mut map = BTreeMap::new();
            map.insert("name".to_string(), Attr::str(name.clone()));
            if let Some(label) = label {
                map.insert("label".to_string(), Attr::str(label));
            }
            if let Some(value) = value {
                map.insert("value".to_string(), Attr::float(value));
            }
            sets.push(Attr::Dict(map));
            current_owner = Some(format!("venn:set:{name}"));
            continue;
        }
        if strip_keyword(text, "union").is_some() || strip_keyword(text, "intersection").is_some() {
            let is_union = strip_keyword(text, "union").is_some();
            let rest = if is_union {
                strip_keyword(text, "union").unwrap_or("")
            } else {
                strip_keyword(text, "intersection").unwrap_or("")
            };
            let mut before = rest.trim().to_string();
            let mut label = None;
            if let Some(colon) = find_char_outside_quotes(&before, 0, ':') {
                before = before.get(..colon).unwrap_or("").trim().to_string();
            }
            if let Some(open) = before.find('[')
                && let Some(close) = before.rfind(']')
            {
                label = Some(unquote(before.get(open + 1..close).unwrap_or("")));
                before = format!(
                    "{}{}",
                    before.get(..open).unwrap_or("").trim_end(),
                    before.get(close + 1..).unwrap_or("")
                );
            }
            let names: Vec<String> = before
                .split(',')
                .map(|s| unquote(s.trim()))
                .filter(|s| !s.is_empty())
                .collect();
            if names.is_empty() {
                return Err(line_error(ln, 0, "venn union requires at least one set"));
            }
            let key = format!(
                "venn:{}:{}",
                if is_union { "union" } else { "intersection" },
                names.join("+")
            );
            let display = label.clone().unwrap_or_else(|| names.join(" + "));
            diagram.add_or_update_node(
                &key,
                Some(display),
                Some("circle".to_string()),
                Some(if is_union { "union" } else { "intersection" }),
                None,
                ln.no,
                ln.col,
            );
            let mut map = BTreeMap::new();
            map.insert(
                "sets".to_string(),
                Attr::Array(names.iter().cloned().map(Attr::str).collect()),
            );
            if let Some(label) = label {
                map.insert("label".to_string(), Attr::str(label));
            }
            unions.push(Attr::Dict(map));
            current_owner = Some(key);
            continue;
        }
        if let Some(rest) = strip_keyword(text, "text") {
            let raw = rest.trim();
            let (id, label) = if let Some(open) = raw.find('[')
                && let Some(close) = raw.rfind(']')
            {
                (
                    unquote(raw.get(..open).unwrap_or("").trim()),
                    unquote(raw.get(open + 1..close).unwrap_or("").trim()),
                )
            } else {
                (format!("text{detail_count}"), unquote(raw))
            };
            detail_count += 1;
            let parent = current_owner
                .clone()
                .unwrap_or_else(|| "venn:root".to_string());
            diagram.add_or_update_node(
                &format!("venn:detail:{parent}:{id}:{detail_count}"),
                Some(label.clone()),
                Some("note".to_string()),
                Some("detail"),
                None,
                ln.no,
                ln.col,
            );
            let mut map = BTreeMap::new();
            map.insert("owner".to_string(), Attr::str(parent));
            map.insert("text".to_string(), Attr::str(label));
            details.push(Attr::Dict(map));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "style") {
            let mut map = BTreeMap::new();
            map.insert("raw".to_string(), Attr::str(rest.trim()));
            styles.push(Attr::Dict(map));
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unrecognized venn statement '{text}'"),
        ));
    }
    let mut payload = chart_base("venn");
    payload.insert("sets".to_string(), Attr::Array(sets));
    payload.insert("unions".to_string(), Attr::Array(unions));
    payload.insert("details".to_string(), Attr::Array(details));
    payload.insert("styles".to_string(), Attr::Array(styles));
    push_chart(diagram, "venn", payload, title, first_line, first_col);
    Ok(())
}

fn parse_ishikawa(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut entries = Vec::new();
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if strip_keyword(text, "accTitle").is_some() || strip_keyword(text, "accDescr").is_some() {
            add_directive_line(diagram, ln);
            continue;
        }
        entries.push((ln.no, ln.col, ln.indent, text.to_string()));
    }
    if entries.is_empty() {
        return Ok(());
    }
    let mut stack: Vec<(usize, String)> = Vec::new();
    let (root_no, root_col, _, root_label) = entries[0].clone();
    let root_key = "ishikawa:0".to_string();
    diagram.add_or_update_node(
        &root_key,
        Some(unquote(&root_label)),
        None,
        Some("problem"),
        None,
        root_no,
        root_col,
    );
    let mut nodes_payload = vec![dict_from([
        ("id", Attr::str(root_key.clone())),
        ("label", Attr::str(unquote(&root_label))),
        ("depth", Attr::int(0)),
    ])];
    let mut edges_payload = Vec::new();
    for (idx, (no, col, indent, raw)) in entries.iter().enumerate().skip(1) {
        let indent = *indent;
        while stack.len() > 1 && indent <= stack.last().map(|(i, _)| *i).unwrap_or(0) {
            stack.pop();
        }
        let parent = stack
            .last()
            .map(|(_, key)| key.clone())
            .unwrap_or_else(|| root_key.clone());
        let key = format!("ishikawa:{idx}");
        let label = unquote(raw);
        diagram.add_or_update_node(
            &key,
            Some(label.clone()),
            None,
            Some("cause"),
            None,
            *no,
            *col,
        );
        let mut edge = EdgeSpec::new(parent.clone(), key.clone(), *no, *col);
        edge.edge_kind = "directed".to_string();
        edge.relation_kind = "association".to_string();
        diagram.edges.push(edge);
        stack.push((indent, key.clone()));
        nodes_payload.push(dict_from([
            ("id", Attr::str(key.clone())),
            ("label", Attr::str(label)),
            ("depth", Attr::int(stack.len() as i64)),
        ]));
        edges_payload.push(dict_from([
            ("from", Attr::str(parent)),
            ("to", Attr::str(key)),
        ]));
    }
    let mut payload = chart_base("ishikawa");
    payload.insert("nodes".to_string(), Attr::Array(nodes_payload));
    payload.insert("edges".to_string(), Attr::Array(edges_payload));
    push_chart(diagram, "ishikawa", payload, title, root_no, root_col);
    Ok(())
}

fn wardley_sanitize_key(name: &str) -> String {
    format!("wardley:{}", name.trim())
}

fn wardley_parse_node_line(diagram: &mut SemanticDiagram, ln: &PrepLine, rest: &str, kind: &str) {
    let raw = rest.trim();
    let mut name = raw;
    if let Some(pos) = find_char_outside_quotes(raw, 0, '[') {
        name = raw.get(..pos).unwrap_or(raw).trim();
    }
    if name.is_empty() {
        name = raw;
    }
    let name = unquote(name);
    let key = wardley_sanitize_key(&name);
    diagram.add_or_update_node(&key, Some(name), None, Some(kind), None, ln.no, ln.col);
    if let Some(node) = diagram.node_mut(&key) {
        node.body
            .insert("wardley_position".to_string(), Attr::str(raw.to_string()));
    }
}

fn wardley_find_arrow(text: &str) -> Option<(usize, usize, String)> {
    let bytes = text.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            i += 1;
            continue;
        }
        if b == b'+' && i + 1 < bytes.len() {
            let rest = &text[i + 1..];
            if rest.starts_with('>') {
                return Some((i, i + 2, String::new()));
            }
            if rest.starts_with("<>") {
                return Some((i, i + 3, String::new()));
            }
            if rest.starts_with('<') {
                return Some((i, i + 2, String::new()));
            }
            if rest.starts_with('\'') {
                if let Some(close_rel) = rest.get(1..).and_then(|r| r.find('\'')) {
                    let close_abs = i + 1 + 1 + close_rel;
                    if bytes.get(close_abs + 1) == Some(&b'>') {
                        let label = text.get(i + 2..close_abs).unwrap_or("").to_string();
                        return Some((i, close_abs + 2, label));
                    }
                }
            }
            if rest.starts_with('>') {
                return Some((i, i + 2, String::new()));
            }
        }
        if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'>' {
            return Some((i, i + 2, String::new()));
        }
        i += 1;
    }
    None
}

fn parse_wardley(diagram: &mut SemanticDiagram, lines: &[PrepLine]) -> Result<(), FrontendError> {
    let mut title = diagram.title.clone();
    let mut nodes_meta: Vec<Attr> = Vec::new();
    let mut links: Vec<Attr> = Vec::new();
    let mut statements: Vec<Attr> = Vec::new();
    let mut pipeline_stack: Vec<String> = Vec::new();
    let (first_line, first_col) = lines
        .first()
        .map(|l| (l.no, l.col))
        .unwrap_or((diagram.header_line, diagram.header_col));
    for ln in lines {
        let text = ln.text.as_str();
        if let Some(rest) = strip_keyword(text, "title") {
            if !rest.trim().is_empty() {
                title = Some(unquote(rest.trim()));
            }
            continue;
        }
        if let Some(rest) = strip_keyword(text, "size") {
            nodes_meta.push(dict_from([
                ("kind", Attr::str("size")),
                ("value", Attr::str(rest.trim())),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "anchor") {
            wardley_parse_node_line(diagram, ln, rest, "anchor");
            nodes_meta.push(dict_from([
                ("kind", Attr::str("anchor")),
                ("value", Attr::str(rest.trim())),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "component") {
            wardley_parse_node_line(diagram, ln, rest, "component");
            nodes_meta.push(dict_from([
                ("kind", Attr::str("component")),
                ("value", Attr::str(rest.trim())),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "pipeline") {
            let name = rest.trim().trim_end_matches('{').trim().to_string();
            let label = if name.is_empty() {
                "pipeline".to_string()
            } else {
                name.clone()
            };
            let key = format!("wardley:pipeline:{}", pipeline_stack.len());
            if !label.is_empty() {
                diagram.add_or_update_node(
                    &key,
                    Some(label.clone()),
                    Some("rectangle".to_string()),
                    Some("pipeline"),
                    None,
                    ln.no,
                    ln.col,
                );
            }
            pipeline_stack.push(key);
            statements.push(dict_from([
                ("kind", Attr::str("pipeline")),
                ("value", Attr::str(rest.trim())),
            ]));
            continue;
        }
        if text == "}" {
            pipeline_stack.pop();
            continue;
        }
        if let Some(rest) = strip_keyword(text, "evolve") {
            statements.push(dict_from([
                ("kind", Attr::str("evolve")),
                ("value", Attr::str(rest.trim())),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "evolution") {
            statements.push(dict_from([
                ("kind", Attr::str("evolution")),
                ("value", Attr::str(rest.trim())),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "note") {
            statements.push(dict_from([
                ("kind", Attr::str("note")),
                ("value", Attr::str(rest.trim())),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "annotation") {
            statements.push(dict_from([
                ("kind", Attr::str("annotation")),
                ("value", Attr::str(rest.trim())),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "annotations") {
            statements.push(dict_from([
                ("kind", Attr::str("annotations")),
                ("value", Attr::str(rest.trim())),
            ]));
            continue;
        }
        if let Some(rest) = strip_keyword(text, "deaccelerator") {
            statement_push(&mut statements, "deaccelerator", rest);
            continue;
        }
        if let Some((start, end, label)) = wardley_find_arrow(text) {
            let left = unquote(text.get(..start).unwrap_or("").trim());
            let mut right = text.get(end..).unwrap_or("").trim();
            if let Some(semi) = right.find(';') {
                right = right.get(..semi).unwrap_or("").trim();
            }
            let right = unquote(right);
            if left.is_empty() || right.is_empty() {
                return Err(line_error(ln, 0, "wardley link requires two endpoints"));
            }
            let left_key = wardley_sanitize_key(&left);
            let right_key = wardley_sanitize_key(&right);
            diagram.ensure_node(&left_key, ln.no, ln.col);
            diagram.ensure_node(&right_key, ln.no, ln.col);
            let mut edge = EdgeSpec::new(left_key.clone(), right_key.clone(), ln.no, ln.col);
            edge.edge_kind = "directed".to_string();
            edge.relation_kind = "association".to_string();
            if !label.is_empty() {
                edge.label = Some(label.clone());
            }
            diagram.edges.push(edge);
            links.push(dict_from([
                ("from", Attr::str(left)),
                ("to", Attr::str(right)),
            ]));
            continue;
        }
        if strip_keyword(text, "accTitle").is_some() || strip_keyword(text, "accDescr").is_some() {
            add_directive_line(diagram, ln);
            continue;
        }
        return Err(line_error(
            ln,
            0,
            format!("unrecognized wardley statement '{text}'"),
        ));
    }
    let mut payload = chart_base("wardley");
    payload.insert("nodes".to_string(), Attr::Array(nodes_meta));
    payload.insert("links".to_string(), Attr::Array(links));
    payload.insert("statements".to_string(), Attr::Array(statements));
    push_chart(diagram, "wardley", payload, title, first_line, first_col);
    Ok(())
}

fn statement_push(statements: &mut Vec<Attr>, kind: &str, value: &str) {
    statements.push(dict_from([
        ("kind", Attr::str(kind)),
        ("value", Attr::str(value.trim())),
    ]));
}
