//! Layout oracle dump: runs one graphviz-rs engine on a normalized JSON fixture
//! (tools/layout-oracle/fixtures) and emits normalized layout JSON for
//! tools/layout-oracle/compare.py.  Built on demand by the layout-oracle gate
//! with the opt-in layout features; default builds do not include this example
//! unless explicitly requested.
//!
//! Usage: layout_dump <fixture.json>
use graphviz::cgraph::model::{Pt, Spline};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use std::fmt::Write as _;

#[derive(Debug, Clone)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(v) => Some(*v),
            Json::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
    fn as_obj(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Obj(o) => Some(o),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn scalar_text(&self) -> String {
        match self {
            Json::Str(s) => s.clone(),
            Json::Num(v) => format!("{v}"),
            Json::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            Json::Null => String::new(),
            _ => String::new(),
        }
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Parser {
            b: s.as_bytes(),
            i: 0,
        }
    }
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn parse(&mut self) -> Result<Json, String> {
        self.ws();
        let v = self.value()?;
        self.ws();
        if self.i != self.b.len() {
            return Err(format!("trailing input at byte {}", self.i));
        }
        Ok(v)
    }
    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        let Some(&c) = self.b.get(self.i) else {
            return Err("unexpected end of JSON".into());
        };
        match c {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(Json::Str),
            b't' => self.lit("true", Json::Bool(true)),
            b'f' => self.lit("false", Json::Bool(false)),
            b'n' => self.lit("null", Json::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(format!("unexpected byte {c:?} at {}", self.i)),
        }
    }
    fn lit(&mut self, word: &str, v: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else {
            Err(format!("invalid literal at {}", self.i))
        }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.b.get(self.i) != Some(&b'"') {
            return Err(format!("expected string at {}", self.i));
        }
        self.i += 1;
        let mut out = String::new();
        while let Some(&c) = self.b.get(self.i) {
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let Some(&e) = self.b.get(self.i) else {
                        return Err("bad escape".into());
                    };
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = self
                                .b
                                .get(self.i..self.i + 4)
                                .ok_or("short unicode escape")?;
                            let txt = std::str::from_utf8(hex).map_err(|_| "bad unicode escape")?;
                            let cp =
                                u32::from_str_radix(txt, 16).map_err(|_| "bad unicode escape")?;
                            self.i += 4;
                            if (0xD800..=0xDBFF).contains(&cp)
                                && self.b.get(self.i..self.i + 2) == Some(b"\\u")
                            {
                                let lo_hex = self
                                    .b
                                    .get(self.i + 2..self.i + 6)
                                    .ok_or("short surrogate")?;
                                let lo_txt =
                                    std::str::from_utf8(lo_hex).map_err(|_| "bad surrogate")?;
                                let lo =
                                    u32::from_str_radix(lo_txt, 16).map_err(|_| "bad surrogate")?;
                                self.i += 6;
                                let combined = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                out.push(char::from_u32(combined).ok_or("bad surrogate pair")?);
                            } else {
                                out.push(char::from_u32(cp).ok_or("bad codepoint")?);
                            }
                        }
                        _ => return Err("invalid escape".into()),
                    }
                }
                _ => {
                    // Input is UTF-8; copy the complete char.
                    self.i -= 1;
                    let rest =
                        std::str::from_utf8(&self.b[self.i..]).map_err(|_| "invalid utf8")?;
                    let ch = rest.chars().next().ok_or("empty")?;
                    out.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
        Err("unterminated string".into())
    }
    fn number(&mut self) -> Result<Json, String> {
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
            self.i += 1;
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        if matches!(self.b.get(self.i), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| "bad number")?;
        text.parse::<f64>()
            .map(Json::Num)
            .map_err(|_| format!("invalid number at {start}"))
    }
    fn array(&mut self) -> Result<Json, String> {
        self.i += 1;
        let mut out = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(Json::Arr(out));
        }
        loop {
            out.push(self.value()?);
            self.ws();
            match self.b.get(self.i) {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Arr(out));
                }
                _ => return Err(format!("expected , or ] at {}", self.i)),
            }
        }
    }
    fn object(&mut self) -> Result<Json, String> {
        self.i += 1;
        let mut out = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(Json::Obj(out));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err(format!("expected : at {}", self.i));
            }
            self.i += 1;
            let val = self.value()?;
            out.push((key, val));
            self.ws();
            match self.b.get(self.i) {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Obj(out));
                }
                _ => return Err(format!("expected , or }} at {}", self.i)),
            }
        }
    }
}

fn dot_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn build_dot(fx: &Json) -> Result<String, String> {
    let graph = fx.get("graph").ok_or("fixture missing graph")?;
    let name = graph.get("name").and_then(Json::as_str).unwrap_or("G");
    let directed = graph
        .get("directed")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    let mut dot = String::new();
    let _ = writeln!(
        dot,
        "{} {} {{",
        if directed { "digraph" } else { "graph" },
        dot_escape(name)
    );
    if let Some(attrs) = graph.get("attrs").and_then(Json::as_obj) {
        for (k, v) in attrs {
            let _ = writeln!(dot, "  {}={};", dot_escape(k), dot_escape(&v.scalar_text()));
        }
    }
    let nodes = graph.get("nodes").and_then(Json::as_arr).unwrap_or(&[]);
    for n in nodes {
        let id = n
            .get("id")
            .and_then(Json::as_str)
            .ok_or("node missing id")?;
        let mut entries: Vec<(String, String)> = Vec::new();
        if let Some(w) = n.get("width").and_then(Json::as_f64) {
            entries.push(("width".into(), format!("{}", w / 72.0)));
            entries.push(("fixedsize".into(), "true".into()));
        }
        if let Some(h) = n.get("height").and_then(Json::as_f64) {
            entries.push(("height".into(), format!("{}", h / 72.0)));
        }
        if let Some(label) = n.get("label") {
            entries.push(("label".into(), label.scalar_text()));
        }
        if let Some(attrs) = n.get("attrs").and_then(Json::as_obj) {
            for (k, v) in attrs {
                entries.push((k.clone(), v.scalar_text()));
            }
        }
        let attr_text = entries
            .iter()
            .map(|(k, v)| format!("{}={}", dot_escape(k), dot_escape(v)))
            .collect::<Vec<_>>()
            .join(", ");
        if attr_text.is_empty() {
            let _ = writeln!(dot, "  {};", dot_escape(id));
        } else {
            let _ = writeln!(dot, "  {} [{}];", dot_escape(id), attr_text);
        }
    }
    let edges = graph.get("edges").and_then(Json::as_arr).unwrap_or(&[]);
    let op = if directed { "->" } else { "--" };
    for e in edges {
        let tail = e
            .get("tail")
            .and_then(Json::as_str)
            .ok_or("edge missing tail")?;
        let head = e
            .get("head")
            .and_then(Json::as_str)
            .ok_or("edge missing head")?;
        let endpoint = |raw: &str| -> String {
            if let Some((node, port)) = raw.split_once(':') {
                format!("{}:{}", dot_escape(node), dot_escape(port))
            } else {
                dot_escape(raw)
            }
        };
        let mut entries: Vec<(String, String)> = Vec::new();
        if let Some(label) = e.get("label") {
            entries.push(("label".into(), label.scalar_text()));
        }
        if let Some(attrs) = e.get("attrs").and_then(Json::as_obj) {
            for (k, v) in attrs {
                entries.push((k.clone(), v.scalar_text()));
            }
        }
        let attr_text = entries
            .iter()
            .map(|(k, v)| format!("{}={}", dot_escape(k), dot_escape(v)))
            .collect::<Vec<_>>()
            .join(", ");
        if attr_text.is_empty() {
            let _ = writeln!(dot, "  {} {} {};", endpoint(tail), op, endpoint(head));
        } else {
            let _ = writeln!(
                dot,
                "  {} {} {} [{}];",
                endpoint(tail),
                op,
                endpoint(head),
                attr_text
            );
        }
    }
    dot.push_str("}\n");
    Ok(dot)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn finite(name: &str, v: f64) -> Result<f64, String> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("{name} is not finite: {v}"))
    }
}

fn flat_route(spline: &Spline) -> Vec<Pt> {
    let mut pts: Vec<Pt> = Vec::new();
    let mut push = |p: Pt| {
        if let Some(last) = pts.last() {
            if (last.0 - p.0).abs() < 1e-9 && (last.1 - p.1).abs() < 1e-9 {
                return;
            }
        }
        pts.push(p);
    };
    for bez in &spline.list {
        if bez.list.is_empty() {
            continue;
        }
        let n = bez.list.len();
        if n >= 4 && (n - 1) % 3 == 0 {
            let mut start = bez.list[0];
            push(start);
            let mut i = 1;
            while i + 2 < n {
                let c1 = bez.list[i];
                let c2 = bez.list[i + 1];
                let end = bez.list[i + 2];
                for step in 1..=4 {
                    let t = f64::from(step) / 4.0;
                    let u = 1.0 - t;
                    let x = u * u * u * start.0
                        + 3.0 * u * u * t * c1.0
                        + 3.0 * u * t * t * c2.0
                        + t * t * t * end.0;
                    let y = u * u * u * start.1
                        + 3.0 * u * u * t * c1.1
                        + 3.0 * u * t * t * c2.1
                        + t * t * t * end.1;
                    push((x, y));
                }
                start = end;
                i += 3;
            }
        } else {
            for &p in &bez.list {
                push(p);
            }
        }
    }
    pts
}

fn run() -> Result<String, String> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: layout_dump <fixture.json>")?;
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let fx = Parser::new(&raw).parse()?;
    let fid = fx.get("id").and_then(Json::as_str).unwrap_or("fixture");
    let family = fx.get("family").and_then(Json::as_str).unwrap_or("");
    let engine_name = fx
        .get("engine")
        .and_then(Json::as_str)
        .ok_or("fixture missing engine")?;
    let engine = Engine::parse(engine_name)
        .ok_or_else(|| format!("engine {engine_name:?} is not compiled in this build"))?;
    let dot = build_dot(&fx)?;
    let mut g = parse_dot(&dot).map_err(|e| format!("parse DOT: {e:?}\n{dot}"))?;
    gvc::layout(&mut g, engine).map_err(|e| format!("layout failed: {e:?}"))?;

    let mut out = String::new();
    out.push_str("{\n");
    let _ = writeln!(out, "  \"fixture\": {},", json_escape(fid));
    let _ = writeln!(out, "  \"family\": {},", json_escape(family));
    let _ = writeln!(out, "  \"tool\": \"graphviz-rs\",");
    let _ = writeln!(out, "  \"version\": \"{}\",", graphviz::VERSION);
    let _ = writeln!(out, "  \"engine\": {},", json_escape(engine.name()));
    out.push_str("  \"nodes\": {\n");
    let node_list: Vec<(usize, String)> = g
        .iter_nodes()
        .map(|(id, _)| (id, g.node_name(id).to_string()))
        .collect();
    for (idx, (id, name)) in node_list.iter().enumerate() {
        let node = g.node(*id);
        let geom = g.layout.node_geom.get(*id).copied().flatten();
        let pos = g.layout.pos.get(*id).copied().flatten();
        let (cx, cy, w, h) = match (geom, pos) {
            (Some(geom), _) => {
                let w = geom.bb.1.0 - geom.bb.0.0;
                let h = geom.bb.1.1 - geom.bb.0.1;
                (
                    (geom.bb.0.0 + geom.bb.1.0) / 2.0,
                    (geom.bb.0.1 + geom.bb.1.1) / 2.0,
                    w,
                    h,
                )
            }
            (None, Some((x, y))) => (x, y, 0.0, 0.0),
            (None, None) => return Err(format!("node {} has no geometry", name)),
        };
        let cx = finite("node x", cx)?;
        let cy = finite("node y", cy)?;
        let w = finite("node width", w)?;
        let h = finite("node height", h)?;
        // Normalize to x-right, y-down (SVG/d2 convention), flipping y.
        let x = cx;
        let y = -cy;
        let x0 = x - w / 2.0;
        let y0 = y - h / 2.0;
        let comma = if idx + 1 == node_list.len() { "" } else { "," };
        let label = node.attrs.get("label").unwrap_or("");
        let _ = writeln!(
            out,
            "    {}: {{\"x\": {:?}, \"y\": {:?}, \"width\": {:?}, \"height\": {:?}, \"x0\": {:?}, \"y0\": {:?}, \"x1\": {:?}, \"y1\": {:?}, \"label_text\": {}}}{}",
            json_escape(name),
            x,
            y,
            w,
            h,
            x0,
            y0,
            x + w / 2.0,
            y + h / 2.0,
            json_escape(label),
            comma
        );
    }
    out.push_str("  },\n  \"edges\": [\n");
    for (ei, edge) in g.edges.iter().enumerate() {
        let tail_name = g.node_name(edge.tail).to_string();
        let head_name = g.node_name(edge.head).to_string();
        let route = g
            .layout
            .splines
            .get(ei)
            .and_then(|s| s.as_ref())
            .map(flat_route)
            .unwrap_or_default();
        let mut pts = Vec::new();
        for (x, y) in route {
            let x = finite("route x", x)?;
            let y = finite("route y", y)?;
            pts.push((x, -y));
        }
        let label_text = edge.attrs.get("label").unwrap_or("");
        let label_pos = g.layout.edge_label_pos.get(ei).copied().flatten();
        let label_json = if label_text.is_empty() && label_pos.is_none() {
            "null".to_string()
        } else if let Some((lx, ly)) = label_pos {
            let lx = finite("label x", lx)?;
            let ly = finite("label y", ly)?;
            format!(
                "{{\"text\": {}, \"x\": {:?}, \"y\": {:?}, \"has_position\": true}}",
                json_escape(label_text),
                lx,
                -ly
            )
        } else {
            format!(
                "{{\"text\": {}, \"x\": null, \"y\": null, \"has_position\": false}}",
                json_escape(label_text)
            )
        };
        let comma = if ei + 1 == g.edges.len() { "" } else { "," };
        let route_json = pts
            .iter()
            .map(|(x, y)| format!("[{x:?}, {y:?}]"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            out,
            "    {{\"id\": \"e{ei}\", \"tail\": {}, \"head\": {}, \"label\": {}, \"route\": [{}]}}{}",
            json_escape(&tail_name),
            json_escape(&head_name),
            label_json,
            route_json,
            comma
        );
    }
    out.push_str("  ]\n}\n");
    Ok(out)
}

fn main() {
    match run() {
        Ok(text) => print!("{text}"),
        Err(e) => {
            eprintln!("layout_dump: {e}");
            std::process::exit(1);
        }
    }
}
