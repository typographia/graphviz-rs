//! DOT parser: a structural port of Graphviz 16.1.0 `lib/cgraph/grammar.y`
use crate::cgraph::lexer::{EdgeOp, LexError, Lexer, Tok};
use crate::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind, LOCAL_NAME_PREFIX, NodeId};
use std::fmt;
const MAX_OPEN_BODIES: usize = 3333;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Syntax,
    NoGraph,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub col: usize,
    pub msg: String,
    pub kind: ErrorKind,
}
impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (line {}, column {})", self.msg, self.line, self.col)
    }
}
impl std::error::Error for ParseError {}
pub fn parse_dot(input: &str) -> Result<Graph, ParseError> {
    match parse_dot_with_warnings(input, &mut Vec::new())? {
        Some(g) => Ok(g),
        None => Err(ParseError {
            line: 1,
            col: 1,
            msg: String::new(),
            kind: ErrorKind::NoGraph,
        }),
    }
}
pub fn parse_dot_opt(input: &str) -> Result<Option<Graph>, ParseError> {
    parse_dot_with_warnings(input, &mut Vec::new())
}
pub fn parse_dot_with_warnings(
    input: &str,
    warnings: &mut Vec<String>,
) -> Result<Option<Graph>, ParseError> {
    parse_dot_named_with_warnings(input, None, warnings)
}
pub fn parse_dot_named_with_warnings(
    input: &str,
    file_name: Option<&str>,
    warnings: &mut Vec<String>,
) -> Result<Option<Graph>, ParseError> {
    Ok(parse_stream_named_with_warnings(input, file_name, warnings)?.graph)
}
pub struct StreamGraph {
    pub graph: Option<Graph>,
    pub resume: usize,
}
pub fn parse_stream_named_with_warnings(
    input: &str,
    file_name: Option<&str>,
    warnings: &mut Vec<String>,
) -> Result<StreamGraph, ParseError> {
    parse_stream_named_with_warnings_opts(input, file_name, warnings, false)
}
pub fn parse_stream_named_with_warnings_opts(
    input: &str,
    file_name: Option<&str>,
    warnings: &mut Vec<String>,
    allow_subgraph_layouts: bool,
) -> Result<StreamGraph, ParseError> {
    #[cfg(not(target_family = "wasm"))]
    let mut result = {
        std::thread::scope(|s| {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn_scoped(s, move || {
                    let mut parser = Parser::new(input, warnings, allow_subgraph_layouts);
                    if let Some(name) = file_name {
                        parser.lex.set_file_name(name);
                    }
                    let (graph, resume) = parser.parse()?;
                    Ok(StreamGraph { graph, resume })
                })
                .expect("spawn parse thread")
                .join()
                .unwrap_or_else(|e| std::panic::resume_unwind(e))
        })
    };
    #[cfg(target_family = "wasm")]
    let mut result = {
        let mut parser = Parser::new(input, warnings, allow_subgraph_layouts);
        if let Some(name) = file_name {
            parser.lex.set_file_name(name);
        }
        let (graph, resume) = parser.parse()?;
        Ok(StreamGraph { graph, resume })
    };
    if let Ok(stream) = &mut result {
        if let Some(graph) = &mut stream.graph {
            crate::ir_path::note_graph_store_read();
            crate::diagram_storage::attach_parsed_diagram(graph);
        }
    }
    result
}
#[derive(Clone, Debug)]
struct NodeItem {
    id: NodeId,
    port: Option<String>,
}
#[derive(Clone, Debug)]
enum EdgeItem {
    Nodes(Vec<NodeItem>),
    Subg(Vec<usize>),
}
#[derive(Clone, Debug)]
struct AttrItem {
    name: String,
    value: String,
    html: bool,
    bound: bool,
}
struct Frame {
    path: Vec<usize>,
    nodelist: Vec<NodeItem>,
    edgelist: Vec<EdgeItem>,
    attrlist: Vec<AttrItem>,
    subg: Option<Vec<usize>>,
}
struct Parser<'a> {
    src: &'a str,
    line_starts: Vec<usize>,
    lex: Lexer<'a>,
    cur: Tok,
    cur_start: usize,
    root: Option<Graph>,
    stack: Vec<Frame>,
    counter: u64,
    internal: Vec<(IdKind, String, String)>,
    warnings: &'a mut Vec<String>,
    subgraph_layouts: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum IdKind {
    Graph,
    Node,
    Edge,
}
impl<'a> Parser<'a> {
    fn new(input: &'a str, warnings: &'a mut Vec<String>, subgraph_layouts: bool) -> Self {
        let mut line_starts = vec![0usize];
        for (i, b) in input.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        Parser {
            src: input,
            line_starts,
            lex: Lexer::new(input),
            cur: Tok::Eof,
            cur_start: 0,
            root: None,
            stack: Vec::new(),
            counter: 0,
            internal: Vec::new(),
            warnings,
            subgraph_layouts,
        }
    }
    fn advance(&mut self) -> Result<(), ParseError> {
        for w in self.lex.take_warnings() {
            self.warnings.push(w);
        }
        let tok = self.lex.next_tok();
        for w in self.lex.take_warnings() {
            self.warnings.push(w);
        }
        match tok {
            Ok(tok) => {
                self.cur = tok;
                self.cur_start = self.lookahead_start();
                Ok(())
            }
            Err(e) => Err(self.lex_error(e)),
        }
    }
    fn lookahead_start(&self) -> usize {
        let line = self.lex.token_line();
        if self.line_starts.get(line.saturating_sub(1)) == Some(&self.lex.token_line_start()) {
            self.lex.token_start()
        } else {
            let col = self.lex.token_column();
            self.offset(line, col)
        }
    }
    fn cur_col(&self) -> usize {
        if matches!(self.cur, Tok::Eof) {
            return if self.lex.eof_sentinel() {
                self.lex.token_column()
            } else {
                self.lex.column()
            };
        }
        self.lex.token_column()
    }
    fn lexeme(&self) -> &str {
        match self.cur {
            Tok::Str(_) => return "\"",
            Tok::Html(_) => return ">",
            _ => {}
        }
        if matches!(self.cur, Tok::Eof) {
            return match self.src.as_bytes().get(self.cur_start) {
                Some(b'@') => "@",
                _ => "",
            };
        }
        let end = self.offset(self.lex.line(), self.lex.column());
        let end = end.max(self.cur_start).min(self.src.len());
        &self.src[self.cur_start..end]
    }
    fn offset(&self, line: usize, col: usize) -> usize {
        let base = self
            .line_starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(self.src.len());
        let mut off = base;
        for c in self.src[base..].chars().take(col.saturating_sub(1)) {
            off += c.len_utf8();
        }
        off.min(self.src.len())
    }
    fn lex_error(&self, e: LexError) -> ParseError {
        ParseError {
            line: e.line,
            col: e.col,
            msg: e.msg,
            kind: ErrorKind::Syntax,
        }
    }
    fn syntax_error(&self) -> ParseError {
        if matches!(self.cur, Tok::Eof) {
            if let Some(detail) = self.lex.eof_detail() {
                return ParseError {
                    line: self.lex.line(),
                    col: self.cur_col(),
                    msg: format!("syntax error in line {} {}", self.lex.line(), detail),
                    kind: ErrorKind::Syntax,
                };
            }
        }
        let near = self.lexeme();
        let msg = if near.is_empty() {
            format!("syntax error in line {}", self.lex.line())
        } else {
            format!("syntax error in line {} near '{}'", self.lex.line(), near)
        };
        ParseError {
            line: self.lex.line(),
            col: self.cur_col(),
            msg,
            kind: ErrorKind::Syntax,
        }
    }
    fn warn(&mut self, msg: &str) {
        self.warnings.push(msg.to_string());
    }
    fn g(&mut self) -> &mut Graph {
        self.root.as_mut().expect("no graph open")
    }
    fn path(&self) -> Vec<usize> {
        self.stack.last().expect("no open body").path.clone()
    }
    fn fresh_identity(&mut self) -> String {
        let id = self.counter * 2 + 1;
        self.counter += 1;
        format!("{LOCAL_NAME_PREFIX}{id}")
    }
    fn internal_name(&mut self, kind: IdKind, raw: &str) -> String {
        if !raw.starts_with(LOCAL_NAME_PREFIX) {
            return raw.to_string();
        }
        if let Some((_, _, id)) = self
            .internal
            .iter()
            .find(|(k, n, _)| *k == kind && n == raw)
        {
            return id.clone();
        }
        let id = self.fresh_identity();
        self.internal.push((kind, raw.to_string(), id.clone()));
        id
    }
    fn parse(&mut self) -> Result<(Option<Graph>, usize), ParseError> {
        self.advance()?;
        match self.cur {
            Tok::Eof => Ok((None, self.src.len())),
            Tok::Id(ref s) if kw_eq(s, "strict") || kw_eq(s, "graph") || kw_eq(s, "digraph") => {
                self.hdr()?;
                let close = self.body(true)?;
                Ok((self.root.take(), self.resume_after(close)))
            }
            _ => Err(self.syntax_error()),
        }
    }
    fn resume_after(&self, close: usize) -> usize {
        match self.src[close..].find('\n') {
            Some(at) => close + at + 1,
            None => self.src.len(),
        }
    }
    fn hdr(&mut self) -> Result<(), ParseError> {
        let strict = if self.is_kw("strict") {
            self.advance()?;
            true
        } else {
            false
        };
        let kind = match self.cur {
            Tok::Id(ref s) if kw_eq(s, "graph") => {
                self.advance()?;
                GraphKind::Graph
            }
            Tok::Id(ref s) if kw_eq(s, "digraph") => {
                self.advance()?;
                GraphKind::Digraph
            }
            _ => return Err(self.syntax_error()),
        };
        let name = if self.at_atom() {
            Some(self.atom_html()?)
        } else {
            None
        };
        self.startgraph(name, kind, strict);
        Ok(())
    }
    fn startgraph(&mut self, name: Option<(String, bool)>, kind: GraphKind, strict: bool) {
        let (name, html) = match name {
            Some((nm, html)) => (self.internal_name(IdKind::Graph, &nm), html),
            None => (self.fresh_identity(), false),
        };
        let mut g = Graph::new_with_html(kind, &name, html, strict);
        g.parse_events
            .push(crate::cgraph::model::ParseEvent::GraphOpen);
        g.attrs.node.set("label", "\\N");
        self.root = Some(g);
        self.stack.push(Frame {
            path: Vec::new(),
            nodelist: Vec::new(),
            edgelist: Vec::new(),
            attrlist: Vec::new(),
            subg: None,
        });
    }
    fn body(&mut self, root: bool) -> Result<usize, ParseError> {
        if self.cur != Tok::LBrace {
            return Err(self.syntax_error());
        }
        self.advance()?;
        while self.cur != Tok::RBrace {
            if self.cur == Tok::Eof {
                return Err(self.syntax_error());
            }
            self.stmt()?;
        }
        let close = self.cur_start;
        if !root {
            self.advance()?;
        }
        Ok(close)
    }
    fn stmt(&mut self) -> Result<(), ParseError> {
        match self.cur {
            Tok::Id(ref s) if kw_eq(s, "graph") || kw_eq(s, "node") || kw_eq(s, "edge") => {
                self.attrstmt()?
            }
            Tok::Id(ref s) if kw_eq(s, "subgraph") => self.compound(None)?,
            Tok::LBrace => self.compound(None)?,
            Tok::Id(ref s) if !is_keyword(s) => {
                let (name, html) = self.atom_html()?;
                self.compound(Some((name, html)))?;
            }
            Tok::Num(..) | Tok::Str(_) | Tok::Html(_) => {
                let (name, html) = self.atom_html()?;
                self.compound(Some((name, html)))?;
            }
            _ => return Err(self.syntax_error()),
        }
        if self.cur == Tok::Semi {
            self.advance()?;
        }
        Ok(())
    }
    fn compound(&mut self, first_atom: Option<(String, bool)>) -> Result<(), ParseError> {
        if self.cur == Tok::Eq {
            let name = match first_atom {
                Some((name, _)) => name,
                None => return Err(self.syntax_error()),
            };
            self.advance()?;
            let (value, html) = self.atom_html()?;
            self.appendattr(name, value, html);
            self.attrstmt_action(AttrCat::Graph, None);
            return Ok(());
        }
        let first = match first_atom {
            Some((name, html)) => Some(self.node_tail(&name, html)?),
            None => None,
        };
        self.simple(first)?;
        let has_edge = self.rcompound()?;
        self.optattr()?;
        if has_edge {
            self.endedge();
        } else {
            self.endnode();
        }
        Ok(())
    }
    fn simple(&mut self, first: Option<NodeItem>) -> Result<(), ParseError> {
        let first = match first {
            Some(item) => item,
            None => match self.cur {
                Tok::LBrace => return self.subgraph(),
                Tok::Id(ref s) if kw_eq(s, "subgraph") => return self.subgraph(),
                _ => self.node()?,
            },
        };
        self.stack.last_mut().unwrap().nodelist.push(first);
        while self.cur == Tok::Comma {
            self.advance()?;
            let item = self.node()?;
            self.stack.last_mut().unwrap().nodelist.push(item);
        }
        Ok(())
    }
    fn rcompound(&mut self) -> Result<bool, ParseError> {
        let mut has_edge = false;
        while matches!(
            self.cur,
            Tok::EdgeOp(EdgeOp::Directed) | Tok::EdgeOp(EdgeOp::Undirected)
        ) {
            self.advance()?;
            self.getedgeitems();
            self.simple(None)?;
            self.getedgeitems();
            has_edge = true;
        }
        Ok(has_edge)
    }
    fn getedgeitems(&mut self) {
        let f = self.stack.last_mut().unwrap();
        if !f.nodelist.is_empty() {
            let nodes = std::mem::take(&mut f.nodelist);
            f.edgelist.push(EdgeItem::Nodes(nodes));
        } else if let Some(subg) = f.subg.take() {
            f.edgelist.push(EdgeItem::Subg(subg));
        }
    }
    fn node(&mut self) -> Result<NodeItem, ParseError> {
        let (name, html) = self.atom_html()?;
        self.node_tail(&name, html)
    }
    fn node_tail(&mut self, name: &str, html: bool) -> Result<NodeItem, ParseError> {
        let mut port = None;
        let mut sport = None;
        if self.cur == Tok::Colon {
            self.advance()?;
            port = Some(self.atom()?);
            if self.cur == Tok::Colon {
                self.advance()?;
                sport = Some(self.atom()?);
            }
        }
        let id = {
            let name = self.internal_name(IdKind::Node, name);
            let path = self.path();
            let before = self.g().iter_nodes().count();
            let id = self.g().add_node_html(&path, &name, html);
            if self.g().iter_nodes().count() > before {
                self.g()
                    .parse_events
                    .push(crate::cgraph::model::ParseEvent::Node(id));
            }
            id
        };
        let port = match (port, sport) {
            (Some(p), Some(s)) => Some(format!("{p}:{s}")),
            (p, None) => p,
            (None, Some(_)) => unreachable!("grammar requires a port before a compass"),
        };
        Ok(NodeItem { id, port })
    }
    fn subgraph(&mut self) -> Result<(), ParseError> {
        let name = if self.is_kw("subgraph") {
            self.advance()?;
            if self.at_atom() {
                Some(self.atom_html()?)
            } else {
                None
            }
        } else {
            None
        };
        if self.stack.len() + 1 >= MAX_OPEN_BODIES {
            self.advance()?;
            return Err(self.syntax_error_with("memory exhausted"));
        }
        self.opensubg(name)?;
        self.body(false)?;
        let frame = self.stack.pop().expect("subgraph frame");
        self.stack.last_mut().unwrap().subg = Some(frame.path);
        Ok(())
    }
    fn opensubg(&mut self, name: Option<(String, bool)>) -> Result<(), ParseError> {
        let parent = self.path();
        let (name, html) = match name {
            Some((nm, html)) => (self.internal_name(IdKind::Graph, &nm), html),
            None => (self.fresh_identity(), false),
        };
        let idx = self.g().open_subgraph_html(&parent, Some(&name), html);
        self.g()
            .parse_events
            .push(crate::cgraph::model::ParseEvent::SubgraphOpen);
        let mut path = parent;
        path.push(idx);
        self.stack.push(Frame {
            path,
            nodelist: Vec::new(),
            edgelist: Vec::new(),
            attrlist: Vec::new(),
            subg: None,
        });
        Ok(())
    }
    fn is_kw(&self, kw: &str) -> bool {
        matches!(&self.cur, Tok::Id(s) if kw_eq(s, kw))
    }
    fn at_atom(&self) -> bool {
        match &self.cur {
            Tok::Id(s) => !is_keyword(s),
            Tok::Num(..) | Tok::Str(_) | Tok::Html(_) => true,
            _ => false,
        }
    }
    fn atom(&mut self) -> Result<String, ParseError> {
        Ok(self.atom_html()?.0)
    }
    fn atom_html(&mut self) -> Result<(String, bool), ParseError> {
        let (value, html) = match self.cur {
            Tok::Id(ref s) if !is_keyword(s) => (s.clone(), false),
            Tok::Num(_, ref raw) => (raw.clone(), false),
            Tok::Str(ref s) => (s.clone(), false),
            Tok::Html(ref s) => (s.clone(), true),
            _ => return Err(self.syntax_error()),
        };
        let qatom = matches!(self.cur, Tok::Str(_) | Tok::Html(_));
        self.advance()?;
        let mut value = value;
        let mut html = html;
        while qatom && self.cur == Tok::Plus {
            self.advance()?;
            let next = match self.cur {
                Tok::Str(ref s) => s.clone(),
                Tok::Html(ref s) => s.clone(),
                _ => return Err(self.syntax_error()),
            };
            value.push_str(&next);
            html = false;
            self.advance()?;
        }
        Ok((value, html))
    }
    fn attrstmt(&mut self) -> Result<(), ParseError> {
        let cat = if self.is_kw("graph") {
            AttrCat::Graph
        } else if self.is_kw("node") {
            AttrCat::Node
        } else if self.is_kw("edge") {
            AttrCat::Edge
        } else {
            return Err(self.syntax_error());
        };
        self.advance()?;
        let mut macroname = None;
        if self.at_atom() {
            let name = self.atom()?;
            if self.cur != Tok::Eq {
                return Err(self.syntax_error());
            }
            self.advance()?;
            macroname = Some(name);
        }
        self.attrlist_required()?;
        self.attrstmt_action(cat, macroname.as_deref());
        Ok(())
    }
    fn attrstmt_action(&mut self, cat: AttrCat, macroname: Option<&str>) {
        if macroname.is_some() {
            self.warn("attribute macros not implemented");
        }
        self.bindattrs(cat);
        let attrs: Vec<(String, String, bool)> = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| a.bound)
            .map_collect(|a| (a.name.clone(), a.value.clone(), a.html));
        for (name, value, html) in attrs {
            self.set_default(cat, &name, &value, html);
        }
        self.stack.last_mut().unwrap().attrlist.clear();
    }
    fn bindattrs(&mut self, cat: AttrCat) {
        let names: Vec<String> = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| !(matches!(cat, AttrCat::Edge) && a.name == "key"))
            .map_collect(|a| a.name.clone());
        let path = self.path();
        for name in &names {
            if self.subgraph_layouts
                && matches!(cat, AttrCat::Graph)
                && name == "layout"
                && !path.is_empty()
            {
                continue;
            }
            self.declare_attr(cat, name);
        }
        for a in self.stack.last_mut().unwrap().attrlist.iter_mut() {
            if matches!(cat, AttrCat::Edge) && a.name == "key" {
                continue;
            }
            a.bound = true;
        }
    }
    fn declare_attr(&mut self, cat: AttrCat, name: &str) {
        let path = self.path();
        self.g().declare_attr(&path, cat, name);
    }
    fn set_default(&mut self, cat: AttrCat, name: &str, value: &str, html: bool) {
        let path = self.path();
        if self.subgraph_layouts
            && matches!(cat, AttrCat::Graph)
            && name == "layout"
            && !path.is_empty()
        {
            self.g().set_local_graph_attr(&path, name, value, html);
            return;
        }
        let update_local = self.g().set_attr_html(&path, cat, name, value, html);
        if update_local && matches!(cat, AttrCat::Graph) && name == "layout" && !path.is_empty() {
            self.warn("layout attribute is invalid except on the root graph\n");
        }
    }
    fn appendattr(&mut self, name: String, value: String, html: bool) {
        self.stack.last_mut().unwrap().attrlist.push(AttrItem {
            name,
            value,
            html,
            bound: false,
        });
    }
    fn optattr(&mut self) -> Result<(), ParseError> {
        while self.cur == Tok::LBracket {
            self.advance()?;
            self.optattrdefs()?;
            if self.cur != Tok::RBracket {
                return Err(self.syntax_error());
            }
            self.advance()?;
        }
        Ok(())
    }
    fn attrlist_required(&mut self) -> Result<(), ParseError> {
        if self.cur != Tok::LBracket {
            return Err(self.syntax_error());
        }
        self.optattr()
    }
    fn optattrdefs(&mut self) -> Result<(), ParseError> {
        while self.at_atom() {
            let (name, _) = self.atom_html()?;
            if self.cur != Tok::Eq {
                return Err(self.syntax_error());
            }
            self.advance()?;
            let (value, html) = self.atom_html()?;
            self.appendattr(name, value, html);
            if matches!(self.cur, Tok::Semi | Tok::Comma) {
                self.advance()?;
            }
        }
        Ok(())
    }
    fn endnode(&mut self) {
        self.bindattrs(AttrCat::Node);
        let attrs: Vec<(String, String, bool)> = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| a.bound)
            .map_collect(|a| (a.name.clone(), a.value.clone(), a.html));
        let nodes = std::mem::take(&mut self.stack.last_mut().unwrap().nodelist);
        for item in &nodes {
            for (name, value, html) in &attrs {
                self.g().set_node_attr_html(item.id, name, value, *html);
            }
        }
        let f = self.stack.last_mut().unwrap();
        f.attrlist.clear();
        f.edgelist.clear();
        f.subg = None;
    }
    fn endedge(&mut self) {
        self.bindattrs(AttrCat::Edge);
        let key = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| !a.bound && a.name == "key")
            .map(|a| a.value.clone())
            .next_back();
        let edgelist = std::mem::take(&mut self.stack.last_mut().unwrap().edgelist);
        for i in 0..edgelist.len().saturating_sub(1) {
            match &edgelist[i] {
                EdgeItem::Subg(spath) => {
                    let tails: Vec<NodeId> =
                        self.g().iter_local_nodes(spath).map_collect(|(id, _)| id);
                    for t in tails {
                        self.edgerhs(t, None, &edgelist[i + 1], key.as_deref());
                    }
                }
                EdgeItem::Nodes(list) => {
                    for item in list {
                        self.edgerhs(
                            item.id,
                            item.port.as_deref(),
                            &edgelist[i + 1],
                            key.as_deref(),
                        );
                    }
                }
            }
        }
        let f = self.stack.last_mut().unwrap();
        f.nodelist.clear();
        f.attrlist.clear();
        f.subg = None;
    }
    fn edgerhs(&mut self, t: NodeId, tport: Option<&str>, hlist: &EdgeItem, key: Option<&str>) {
        match hlist {
            EdgeItem::Subg(spath) => {
                let heads: Vec<NodeId> = self.g().iter_local_nodes(spath).map_collect(|(id, _)| id);
                for h in heads {
                    self.newedge(t, tport, h, None, key);
                }
            }
            EdgeItem::Nodes(list) => {
                for item in list {
                    self.newedge(t, tport, item.id, item.port.as_deref(), key);
                }
            }
        }
    }
    fn newedge(
        &mut self,
        t: NodeId,
        tport: Option<&str>,
        h: NodeId,
        hport: Option<&str>,
        key: Option<&str>,
    ) {
        let path = self.path();
        let Some(identity) = self.edge_identity(&path, t, h, key) else {
            return;
        };
        let slot = self.g().add_edge(&path, t, h, Some(&identity));
        let idx = match slot {
            EdgeSlot::New(i) | EdgeSlot::Existing(i) => i,
            EdgeSlot::Refused => return,
        };
        let (stored_tail, stored_head) = {
            let e = &self.g().subgraph(&path).edges[idx];
            (e.tail, e.head)
        };
        let (tp, hp) = if stored_tail != stored_head && stored_head == t {
            (hport, tport)
        } else {
            (tport, hport)
        };
        self.mkport(idx, "tailport", tp);
        self.mkport(idx, "headport", hp);
        let attrs: Vec<(String, String, bool)> = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| a.bound)
            .map_collect(|a| (a.name.clone(), a.value.clone(), a.html));
        for (name, value, html) in attrs {
            self.g().set_edge_attr_html(&path, idx, &name, &value, html);
        }
    }
    fn mkport(&mut self, idx: usize, name: &str, value: Option<&str>) {
        let Some(value) = value else { return };
        let path = self.path();
        self.declare_attr(AttrCat::Edge, name);
        self.g().set_edge_attr(&path, idx, name, value);
    }
    fn edge_identity(
        &mut self,
        path: &[usize],
        t: NodeId,
        h: NodeId,
        key: Option<&str>,
    ) -> Option<String> {
        let undirected = matches!(self.g().kind, GraphKind::Graph);
        if let Some(lit) = key {
            if !lit.starts_with(LOCAL_NAME_PREFIX) {
                return Some(lit.to_string());
            }
            if let Some((_, _, id)) = self
                .internal
                .iter()
                .find(|(k, n, _)| *k == IdKind::Edge && n == lit)
            {
                return Some(id.clone());
            }
        } else if self.g().strict {
            for (p, a, b) in probe_order(path, t, h, undirected) {
                if let Some(i) = self.g().find_edge(&p, a, b, None) {
                    return Some(self.g().subgraph(&p).edges[i].key.clone());
                }
            }
        }
        if self.g().strict && self.g().find_edge(path, t, h, None).is_some() {
            return None;
        }
        let id = self.fresh_identity();
        if let Some(lit) = key
            && lit.starts_with(LOCAL_NAME_PREFIX)
        {
            self.internal
                .push((IdKind::Edge, lit.to_string(), id.clone()));
        }
        Some(id)
    }
    fn syntax_error_with(&self, msg: &str) -> ParseError {
        let near = self.lexeme();
        let msg = if near.is_empty() {
            format!("{msg} in line {}", self.lex.line())
        } else {
            format!("{msg} in line {} near '{}'", self.lex.line(), near)
        };
        ParseError {
            line: self.lex.line(),
            col: self.cur_col(),
            msg,
            kind: ErrorKind::Syntax,
        }
    }
}
fn probe_order(
    path: &[usize],
    t: NodeId,
    h: NodeId,
    undirected: bool,
) -> Vec<(Vec<usize>, NodeId, NodeId)> {
    let mut out = vec![(path.to_vec(), t, h)];
    if undirected {
        out.push((path.to_vec(), h, t));
    }
    out.push((Vec::new(), t, h));
    if undirected {
        out.push((Vec::new(), h, t));
    }
    out
}
fn is_keyword(s: &str) -> bool {
    KEYWORDS.iter().any(|kw| s.eq_ignore_ascii_case(kw))
}
const KEYWORDS: [&str; 6] = ["graph", "digraph", "node", "edge", "strict", "subgraph"];
fn kw_eq(text: &str, kw: &str) -> bool {
    text.eq_ignore_ascii_case(kw)
}
use crate::common::iter::IteratorExt as _;
