//! `-Tjson0` and `-Tdot_json` — gvrender_core_json.c's `write_graph`
use crate::cgraph::model::{AttrList, Edge, Graph, GraphKind, Node, NodeId};
use crate::common::fxhash::FxHashMap;
use crate::common::shape::html;
use crate::common::shape::text;
use std::io::{self, Write};
struct Json<'a> {
    out: &'a mut dyn Write,
    latin1: bool,
    xdot: bool,
}
impl Json<'_> {
    fn raw(&mut self, s: &str) -> io::Result<()> {
        self.out.write_all(s.as_bytes())
    }
    fn raw_fmt(&mut self, args: std::fmt::Arguments<'_>) -> io::Result<()> {
        self.out.write_fmt(args)
    }
    fn indent(&mut self, level: usize) -> io::Result<()> {
        for _ in 0..level {
            self.raw("  ")?;
        }
        Ok(())
    }
    fn string(&mut self, s: &str) -> io::Result<()> {
        let bytes = text::project_latin1(s);
        let data = if self.latin1 {
            text::latin1_to_utf8(&bytes)
        } else {
            bytes
        };
        self.out.write_all(b"\"")?;
        for &c in &data {
            match c {
                b'"' => self.out.write_all(b"\\\"")?,
                b'\\' => self.out.write_all(b"\\\\")?,
                b'/' => self.out.write_all(b"\\/")?,
                8 => self.out.write_all(b"\\b")?,
                12 => self.out.write_all(b"\\f")?,
                b'\n' => self.out.write_all(b"\\n")?,
                b'\r' => self.out.write_all(b"\\r")?,
                b'\t' => self.out.write_all(b"\\t")?,
                _ => self.out.write_all(&[c])?,
            }
        }
        self.out.write_all(b"\"")
    }
}
struct Gids {
    node: Vec<usize>,
    edge: Vec<usize>,
    by_key: FxHashMap<(NodeId, NodeId, String), usize>,
}
impl Gids {
    fn new(g: &Graph) -> Gids {
        let sgcnt = subgraph_count(g);
        let live: Vec<NodeId> = g.iter_live_nodes().map_collect(|(id, _)| id);
        let mut node = vec![usize::MAX; g.iter_nodes().count()];
        for (i, id) in live.iter().enumerate() {
            node[*id] = sgcnt + i;
        }
        let mut edge = vec![0usize; g.edges.len()];
        let mut by_key = FxHashMap::default();
        for (i, e) in g.edges.iter().enumerate() {
            by_key.insert((e.tail, e.head, e.key.clone()), i);
        }
        let mut next = 0usize;
        for id in &live {
            let mut outs: Vec<usize> =
                (0..g.edges.len()).filter_collect(|&i| g.edges[i].tail == *id);
            crate::common::sort::sort_by_key(&mut outs, &mut |&i| (node[g.edges[i].head], i));
            for i in outs {
                edge[i] = next;
                next += 1;
            }
        }
        Gids { node, edge, by_key }
    }
    fn edge_of(&self, e: &Edge) -> usize {
        self.by_key[&(e.tail, e.head, e.key.clone())]
    }
}
fn subgraph_count(g: &Graph) -> usize {
    g.subgraphs.iter().map(|s| 1 + subgraph_count(s)).sum()
}
fn is_xdot(name: &str) -> bool {
    matches!(
        name,
        "_draw_" | "_ldraw_" | "_hdraw_" | "_tdraw_" | "_hldraw_" | "_tldraw_"
    )
}
fn write_attrs(w: &mut Json<'_>, attrs: &AttrList, level: usize) -> io::Result<()> {
    for d in attrs.iter() {
        if d.defval.is_empty() && d.name != "label" {
            continue;
        }
        w.raw(",\n")?;
        w.indent(level)?;
        w.string(&d.name)?;
        w.raw(": ")?;
        if w.xdot && is_xdot(&d.name) {
            write_xdots(w, &d.defval, level)?;
        } else {
            w.string(&d.defval)?;
        }
    }
    Ok(())
}
fn write_hdr(g: &Graph, top: bool, level: usize, w: &mut Json<'_>) -> io::Result<()> {
    w.indent(level)?;
    w.raw("\"name\": ")?;
    w.string(&g.name())?;
    if top {
        w.raw(",\n")?;
        w.indent(level)?;
        w.raw("\"directed\": ")?;
        w.raw(if matches!(g.kind(), GraphKind::Digraph) {
            "true"
        } else {
            "false"
        })?;
        w.raw(",\n")?;
        w.indent(level)?;
        w.raw("\"strict\": ")?;
        w.raw(if g.strict() { "true" } else { "false" })?;
    }
    Ok(())
}
fn write_node(
    g: &Graph,
    id: NodeId,
    n: &Node,
    gid: usize,
    level: usize,
    w: &mut Json<'_>,
) -> io::Result<()> {
    w.indent(level)?;
    w.raw("{\n")?;
    w.indent(level + 1)?;
    w.raw_fmt(format_args!("\"_gvid\": {gid}"))?;
    w.raw(",\n")?;
    w.indent(level + 1)?;
    w.raw("\"name\": ")?;
    w.string(g.node_name(id))?;
    write_attrs(w, &n.attrs, level + 1)?;
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("}")
}
fn write_edge(
    e: &Edge,
    gid: usize,
    tail: usize,
    head: usize,
    level: usize,
    w: &mut Json<'_>,
) -> io::Result<()> {
    w.indent(level)?;
    w.raw("{\n")?;
    w.indent(level + 1)?;
    w.raw_fmt(format_args!("\"_gvid\": {gid}"))?;
    w.raw(",\n")?;
    w.indent(level + 1)?;
    w.raw_fmt(format_args!("\"tail\": {tail}"))?;
    w.raw(",\n")?;
    w.indent(level + 1)?;
    w.raw_fmt(format_args!("\"head\": {head}"))?;
    write_attrs(w, &e.attrs, level + 1)?;
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("}")
}
fn member_nodes(g: &Graph) -> Vec<NodeId> {
    let mut ids: Vec<NodeId> = g.nodes.iter().map_collect(|(_, id)| *id);
    crate::common::sort::sort(&mut ids);
    ids
}
fn write_nodes(
    g: &Graph,
    top: bool,
    has_subgs: bool,
    level: usize,
    gids: &Gids,
    w: &mut Json<'_>,
) -> io::Result<()> {
    let nodes = member_nodes(g);
    if nodes.is_empty() {
        if has_subgs && top {
            w.raw("\n")?;
            w.indent(level)?;
            w.raw("]")?;
        }
        return Ok(());
    }
    w.raw(",\n")?;
    let inner = if top {
        if !has_subgs {
            w.indent(level)?;
            w.raw("\"objects\": [\n")?;
        }
        level + 1
    } else {
        w.indent(level)?;
        w.raw("\"nodes\": [\n")?;
        w.indent(level + 1)?;
        level + 1
    };
    let mut sep = "";
    for id in &nodes {
        w.raw(sep)?;
        sep = if top { ",\n" } else { "," };
        if top {
            let (node_id, n) = g.iter_nodes().find(|(i, _)| i == id).expect("member node");
            write_node(g, node_id, n, gids.node[*id], inner, w)?;
        } else {
            write!(w.out, "{}", gids.node[*id])?;
        }
    }
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("]")
}
fn write_edges(
    g: &Graph,
    top: bool,
    level: usize,
    gids: &Gids,
    w: &mut Json<'_>,
) -> io::Result<()> {
    if g.edges.is_empty() {
        return Ok(());
    }
    w.raw(",\n")?;
    w.indent(level)?;
    if top {
        w.raw("\"edges\": [\n")?;
    } else {
        w.raw("\"edges\": [\n")?;
        w.indent(level + 1)?;
    }
    let inner = level + 1;
    let mut order: Vec<(usize, &Edge)> = g.edges.iter().map_collect(|e| (gids.edge_of(e), e));
    crate::common::sort::sort_by_key(&mut order, &mut |(i, _)| *i);
    let mut sep = "";
    for (idx, e) in order {
        w.raw(sep)?;
        sep = if top { ",\n" } else { "," };
        let gid = gids.edge[idx];
        if top {
            write_edge(e, gid, gids.node[e.tail], gids.node[e.head], inner, w)?;
        } else {
            write!(w.out, "{gid}")?;
        }
    }
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("]")
}
fn child_gid(base: usize, g: &Graph, i: usize) -> usize {
    let mut gid = base;
    for s in &g.subgraphs[..i] {
        gid += 1 + subgraph_count(s);
    }
    gid
}
fn write_subg(
    g: &Graph,
    gid: usize,
    sgcnt: usize,
    level: usize,
    gids: &Gids,
    w: &mut Json<'_>,
) -> io::Result<()> {
    write_graph(g, false, gid, sgcnt, level, gids, w)?;
    for (i, sg) in g.subgraphs.iter().enumerate() {
        w.raw(",\n")?;
        write_subg(sg, child_gid(gid + 1, g, i), sgcnt, level, gids, w)?;
    }
    Ok(())
}
fn write_graph(
    g: &Graph,
    top: bool,
    gid: usize,
    sgcnt: usize,
    level: usize,
    gids: &Gids,
    w: &mut Json<'_>,
) -> io::Result<()> {
    w.indent(level)?;
    w.raw("{\n")?;
    write_hdr(g, top, level + 1, w)?;
    write_attrs(w, &g.attrs.own, level + 1)?;
    w.raw(",\n")?;
    w.indent(level + 1)?;
    if top {
        w.raw_fmt(format_args!("\"_subgraph_cnt\": {sgcnt}"))?;
    } else {
        w.raw_fmt(format_args!("\"_gvid\": {gid}"))?;
    }
    let has_subgs = !g.subgraphs.is_empty();
    if has_subgs {
        w.raw(",\n")?;
        w.indent(level + 1)?;
        if top {
            w.raw("\"objects\": [\n")?;
        } else {
            w.raw("\"subgraphs\": [\n")?;
            w.indent(level + 2)?;
        }
        let mut sep = "";
        for (i, sg) in g.subgraphs.iter().enumerate() {
            let sgid = child_gid(if top { 0 } else { gid + 1 }, g, i);
            w.raw(sep)?;
            sep = ",\n";
            if top {
                write_subg(sg, sgid, sgcnt, level + 2, gids, w)?;
            } else {
                write!(w.out, "{sgid}")?;
            }
        }
        if !top {
            w.raw("\n")?;
            w.indent(level + 1)?;
            w.raw("]")?;
        }
    }
    write_nodes(g, top, has_subgs, level + 1, gids, w)?;
    write_edges(g, top, level + 1, gids, w)?;
    w.raw("\n")?;
    w.indent(level)?;
    if top { w.raw("}\n") } else { w.raw("}") }
}
pub fn render_json(g: &Graph, w: &mut dyn Write, do_xdot: bool) -> io::Result<()> {
    let gids = Gids::new(g);
    let sgcnt = subgraph_count(g);
    let mut j = Json {
        out: w,
        latin1: html::charset_is_latin1(g),
        xdot: do_xdot,
    };
    write_graph(g, true, 0, sgcnt, 0, &gids, &mut j)
}
fn write_xdots(w: &mut Json<'_>, val: &str, level: usize) -> io::Result<()> {
    if val.is_empty() {
        return Ok(());
    }
    let Some(ops) = crate::render::xdot::parse(val) else {
        crate::common::warn_stderr(&format!("Could not parse xdot \"{val}\"\n"));
        return Ok(());
    };
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("[\n")?;
    for (i, op) in ops.iter().enumerate() {
        if i > 0 {
            w.raw(",\n")?;
        }
        write_xdot(w, op, level + 1)?;
    }
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("]")
}
fn write_points(w: &mut Json<'_>, pts: &[(f64, f64)]) -> io::Result<()> {
    w.raw("\"points\": [")?;
    let mut sep = "";
    for (x, y) in pts {
        write!(
            w.out,
            "{sep}[{},{}]",
            crate::render::fmt::fmt_f(*x, 3),
            crate::render::fmt::fmt_f(*y, 3)
        )?;
        sep = ",";
    }
    w.raw("]\n")
}
fn write_stops(w: &mut Json<'_>, stops: &[(f64, String)]) -> io::Result<()> {
    w.raw("\"stops\": [")?;
    let mut sep = "";
    for (frac, color) in stops {
        write!(
            w.out,
            "{sep}{{\"frac\": {}, \"color\": ",
            crate::render::fmt::fmt_f(*frac, 3)
        )?;
        w.string(color)?;
        w.raw("}")?;
        sep = ",";
    }
    w.raw("]\n")
}
fn write_xdot(w: &mut Json<'_>, op: &crate::render::xdot::Op, level: usize) -> io::Result<()> {
    use crate::render::xdot::{Op, XColor};
    w.indent(level)?;
    w.raw("{\n")?;
    w.indent(level + 1)?;
    match op {
        Op::Ellipse { filled, rect } => {
            w.raw_fmt(format_args!(
                "\"op\": \"{}\",\n",
                if *filled { 'E' } else { 'e' }
            ))?;
            w.indent(level + 1)?;
            w.raw_fmt(format_args!(
                "\"rect\": [{},{},{},{}]\n",
                crate::render::fmt::fmt_f(rect[0], 3),
                crate::render::fmt::fmt_f(rect[1], 3),
                crate::render::fmt::fmt_f(rect[2], 3),
                crate::render::fmt::fmt_f(rect[3], 3)
            ))?;
        }
        Op::Polygon { filled, pts } => {
            w.raw_fmt(format_args!(
                "\"op\": \"{}\",\n",
                if *filled { 'P' } else { 'p' }
            ))?;
            w.indent(level + 1)?;
            write_points(w, pts)?;
        }
        Op::Bezier { filled, pts } => {
            w.raw_fmt(format_args!(
                "\"op\": \"{}\",\n",
                if *filled { 'B' } else { 'b' }
            ))?;
            w.indent(level + 1)?;
            write_points(w, pts)?;
        }
        Op::Polyline { pts } => {
            w.raw("\"op\": \"L\",\n")?;
            w.indent(level + 1)?;
            write_points(w, pts)?;
        }
        Op::Text {
            pt,
            align,
            width,
            text,
        } => {
            w.raw("\"op\": \"T\",\n")?;
            w.indent(level + 1)?;
            w.raw_fmt(format_args!(
                "\"pt\": [{},{}],\n",
                crate::render::fmt::fmt_f(pt.0, 3),
                crate::render::fmt::fmt_f(pt.1, 3)
            ))?;
            w.indent(level + 1)?;
            w.raw_fmt(format_args!(
                "\"align\": \"{}\",\n",
                if *align < 0 {
                    'l'
                } else if *align == 0 {
                    'c'
                } else {
                    'r'
                }
            ))?;
            w.indent(level + 1)?;
            w.raw_fmt(format_args!(
                "\"width\": {},\n",
                crate::render::fmt::fmt_f(*width, 3)
            ))?;
            w.indent(level + 1)?;
            w.raw("\"text\": ")?;
            w.string(text)?;
            w.raw("\n")?;
        }
        Op::Color { fill, color } => {
            w.raw_fmt(format_args!(
                "\"op\": \"{}\",\n",
                if *fill { 'C' } else { 'c' }
            ))?;
            w.indent(level + 1)?;
            match color {
                XColor::None(s) => {
                    w.raw("\"grad\": \"none\",\n")?;
                    w.indent(level + 1)?;
                    w.raw("\"color\": ")?;
                    w.string(s)?;
                    w.raw("\n")?;
                }
                XColor::Linear {
                    x0,
                    y0,
                    x1,
                    y1,
                    stops,
                } => {
                    w.raw("\"grad\": \"linear\",\n")?;
                    w.indent(level + 1)?;
                    w.indent(level + 1)?;
                    w.raw_fmt(format_args!(
                        "\"p0\": [{},{}],\n",
                        crate::render::fmt::fmt_f(*x0, 3),
                        crate::render::fmt::fmt_f(*y0, 3)
                    ))?;
                    w.indent(level + 1)?;
                    w.raw_fmt(format_args!(
                        "\"p1\": [{},{}],\n",
                        crate::render::fmt::fmt_f(*x1, 3),
                        crate::render::fmt::fmt_f(*y1, 3)
                    ))?;
                    w.indent(level + 1)?;
                    write_stops(w, stops)?;
                }
                XColor::Radial {
                    x0,
                    y0,
                    r0,
                    x1,
                    y1,
                    r1,
                    stops,
                } => {
                    w.raw("\"grad\": \"radial\",\n")?;
                    w.indent(level + 1)?;
                    w.indent(level + 1)?;
                    w.raw_fmt(format_args!(
                        "\"p0\": [{},{},{}],\n",
                        crate::render::fmt::fmt_f(*x0, 3),
                        crate::render::fmt::fmt_f(*y0, 3),
                        crate::render::fmt::fmt_f(*r0, 3)
                    ))?;
                    w.indent(level + 1)?;
                    w.raw_fmt(format_args!(
                        "\"p1\": [{},{},{}],\n",
                        crate::render::fmt::fmt_f(*x1, 3),
                        crate::render::fmt::fmt_f(*y1, 3),
                        crate::render::fmt::fmt_f(*r1, 3)
                    ))?;
                    w.indent(level + 1)?;
                    write_stops(w, stops)?;
                }
            }
        }
        Op::Font { size, name } => {
            w.raw("\"op\": \"F\",\n")?;
            w.indent(level + 1)?;
            w.raw_fmt(format_args!(
                "\"size\": {},\n",
                crate::render::fmt::fmt_f(*size, 3)
            ))?;
            w.indent(level + 1)?;
            w.raw("\"face\": ")?;
            w.string(name)?;
            w.raw("\n")?;
        }
        Op::Style(style) => {
            w.raw("\"op\": \"S\",\n")?;
            w.indent(level + 1)?;
            w.raw("\"style\": ")?;
            w.string(style)?;
            w.raw("\n")?;
        }
        Op::FontChar(v) => {
            w.raw("\"op\": \"t\",\n")?;
            w.indent(level + 1)?;
            w.raw_fmt(format_args!("\"fontchar\": {v}\n"))?;
        }
        Op::Image { .. } => {}
    }
    w.indent(level)?;
    w.raw("}")
}
use crate::common::iter::IteratorExt as _;
