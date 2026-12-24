//! The canonical graph writer — a structural port of Graphviz 16.1.0
use crate::cgraph::model::{
    AttrCat, AttrDefRef, AttrList, Graph, GraphKind, LOCAL_NAME_PREFIX, NodeId,
};
use std::io;
const MAX_OUTPUTLINE: usize = 128;
const MIN_OUTPUTLINE: usize = 60;
const TOKENLIST: [&str; 6] = ["node", "edge", "strict", "graph", "digraph", "subgraph"];
const TAILPORT_ID: &str = "tailport";
const HEADPORT_ID: &str = "headport";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Canon,
    Dot,
}
pub fn agwrite(g: &Graph, w: &mut dyn io::Write) -> io::Result<()> {
    agwrite_mode(g, w, Mode::Canon)
}
pub fn agwrite_mode(g: &Graph, w: &mut dyn io::Write, _mode: Mode) -> io::Result<()> {
    crate::ir_path::note_graph_store_write();
    let mut max_outputline = MAX_OUTPUTLINE;
    if let Some(s) = g
        .attr(&[], AttrCat::Graph, "linelength")
        .filter(|s| s.as_bytes().first().is_some_and(|b| b.is_ascii_digit()))
    {
        let digits = &s[..s.bytes().take_while(u8::is_ascii_digit).count()];
        if let Ok(len) = digits.parse::<usize>()
            && (len == 0 || len >= MIN_OUTPUTLINE)
            && len <= i32::MAX as usize
        {
            max_outputline = len;
        }
    }
    let mut wr = Writer {
        root: g,
        out: w,
        tree: Structure::build(g),
        level: 0,
        max_outputline,
        node_last: vec![0; g.iter_nodes().count()],
        edges_done: vec![false; g.edges.len()],
        node_attrsf: vec![false; g.iter_nodes().count()],
        edge_attrsf: vec![false; g.edges.len()],
        tailport: false,
        headport: false,
    };
    wr.write_hdr(0, true)?;
    wr.write_body(0)?;
    wr.write_trl()
}
struct GInfo {
    path: Vec<usize>,
    parent: Option<usize>,
    children: Vec<usize>,
    preorder: u64,
    member: Vec<bool>,
    edges: Vec<usize>,
}
impl GInfo {
    fn member_ids(&self) -> Vec<NodeId> {
        (0..self.member.len()).filter_collect(|id| self.member[*id])
    }
}
struct Structure {
    graphs: Vec<GInfo>,
}
impl Structure {
    fn build(root: &Graph) -> Structure {
        let node_len = root.iter_nodes().count();
        let identity: Vec<(NodeId, NodeId, String, usize)> = root
            .edges
            .iter()
            .enumerate()
            .map_collect(|(i, e)| (e.tail, e.head, e.key.clone(), i));
        let mut order: Vec<usize> = (0..identity.len()).collect_vec();
        crate::common::sort::sort_by(&mut order, &mut |&a, &b| {
            let (x, y) = (&identity[a], &identity[b]);
            (&x.0, &x.1, &x.2).cmp(&(&y.0, &y.1, &y.2))
        });
        fn visit(
            g: &Graph,
            path: &mut Vec<usize>,
            out: &mut Vec<GInfo>,
            parent: Option<usize>,
            node_len: usize,
        ) -> usize {
            let me = out.len();
            out.push(GInfo {
                path: path.clone(),
                parent,
                children: Vec::new(),
                preorder: 0,
                member: vec![false; node_len],
                edges: Vec::new(),
            });
            for (i, sub) in g.subgraphs.iter().enumerate() {
                path.push(i);
                let child = visit(sub, path, out, Some(me), node_len);
                path.pop();
                out[me].children.push(child);
            }
            me
        }
        let mut graphs: Vec<GInfo> = Vec::new();
        visit(root, &mut Vec::new(), &mut graphs, None, node_len);
        for info in graphs.iter_mut() {
            let g = root.subgraph(&info.path);
            let mut member = vec![false; node_len];
            for (_, id) in g.nodes.iter() {
                member[*id] = true;
            }
            info.member = member;
            let mut edges = Vec::with_capacity(g.edges.len());
            for e in &g.edges {
                let key = (&e.tail, &e.head, e.key.as_str());
                if let Ok(p) = order.binary_search_by(|&idx| {
                    let probe = &identity[idx];
                    (&probe.0, &probe.1, probe.2.as_str()).cmp(&key)
                }) {
                    edges.push(identity[order[p]].3);
                }
            }
            crate::common::sort::sort(&mut edges);
            info.edges = edges;
        }
        let mut st = Structure { graphs };
        st.subgdfs(0, 1);
        st
    }
    fn subgdfs(&mut self, g: usize, ix: u64) -> u64 {
        let mut ix0 = ix;
        self.graphs[g].preorder = ix0;
        for i in 0..self.graphs[g].children.len() {
            let child = self.graphs[g].children[i];
            ix0 = self.subgdfs(child, ix0);
        }
        ix0 + 1
    }
}
fn graph_name(g: &Graph) -> Option<(&str, bool)> {
    if g.is_anonymous() {
        None
    } else {
        Some((&g.name, g.name_html))
    }
}
fn is_id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '.' || c == '-' || !c.is_ascii()
}
fn is_escape(chars: &[char], i: usize) -> bool {
    if chars[i] != '\\' {
        return false;
    }
    matches!(
        chars.get(i + 1),
        Some('E' | 'G' | 'H' | 'L' | 'N' | 'T' | 'l' | 'n' | 'r' | '\\' | '"')
    )
}
#[derive(Clone, Copy)]
enum Obj {
    Node(NodeId),
    Edge(usize),
}
struct Writer<'a> {
    root: &'a Graph,
    out: &'a mut dyn io::Write,
    tree: Structure,
    level: usize,
    max_outputline: usize,
    node_last: Vec<u64>,
    edges_done: Vec<bool>,
    node_attrsf: Vec<bool>,
    edge_attrsf: Vec<bool>,
    tailport: bool,
    headport: bool,
}
impl<'a> Writer<'a> {
    fn put(&mut self, s: &str) -> io::Result<()> {
        if s.is_ascii() {
            self.out.write_all(s.as_bytes())
        } else {
            let mut buf = Vec::with_capacity(s.len());
            for c in s.chars() {
                debug_assert!(
                    c as u32 <= 0xFF,
                    "model holds a char above U+00FF: non-Latin-1 projection"
                );
                buf.push(c as u8);
            }
            self.out.write_all(&buf)
        }
    }
    fn indent(&mut self) -> io::Result<()> {
        for _ in 0..self.level {
            self.put("\t")?;
        }
        Ok(())
    }
    fn canonstr(&self, arg: &str, html: bool) -> String {
        if html {
            return format!("<{arg}>");
        }
        self.agstrcanon_plain(arg)
    }
    fn agstrcanon_plain(&self, arg: &str) -> String {
        let chars: Vec<char> = arg.chars().collect_vec();
        if chars.is_empty() {
            return "\"\"".to_string();
        }
        let mut out = String::with_capacity(arg.len() + 2);
        out.push('"');
        let mut needs_quotes = false;
        let mut part_of_escape = false;
        let mut backslash_pending = false;
        let mut maybe_num = {
            let uc = chars[0];
            uc.is_ascii_digit() || uc == '.' || uc == '-'
        };
        let mut dotcnt = 0usize;
        let mut cnt = 0usize;
        for i in 0..chars.len() {
            let uc = chars[i];
            if uc == '"' && !part_of_escape {
                out.push('\\');
                needs_quotes = true;
            } else if !part_of_escape && is_escape(&chars, i) {
                needs_quotes = true;
                part_of_escape = true;
            } else if maybe_num {
                if uc == '-' {
                    if cnt != 0 {
                        maybe_num = false;
                        needs_quotes = true;
                    }
                } else if uc == '.' {
                    let prev = dotcnt;
                    dotcnt += 1;
                    if prev != 0 {
                        maybe_num = false;
                        needs_quotes = true;
                    }
                } else if !uc.is_ascii_digit() {
                    maybe_num = false;
                    needs_quotes = true;
                }
                part_of_escape = false;
            } else if !(uc.is_ascii_alphanumeric() || uc == '_' || !uc.is_ascii()) {
                needs_quotes = true;
                part_of_escape = false;
            } else {
                part_of_escape = false;
            }
            out.push(uc);
            cnt += 1;
            if self.max_outputline != 0 {
                let has_next = i + 1 < chars.len();
                let next = if has_next { chars[i + 1] } else { '\0' };
                let last = out.chars().next_back().unwrap_or('"');
                if has_next
                    && backslash_pending
                    && !(is_id_char(last) || last == '\\')
                    && is_id_char(next)
                {
                    out.push('\\');
                    out.push('\n');
                    needs_quotes = true;
                    backslash_pending = false;
                    cnt = 0;
                } else if has_next && cnt >= self.max_outputline {
                    if !(is_id_char(last) || last == '\\') && is_id_char(next) {
                        out.push('\\');
                        out.push('\n');
                        needs_quotes = true;
                        cnt = 0;
                    } else {
                        backslash_pending = true;
                    }
                }
            }
        }
        out.push('"');
        if needs_quotes || (cnt == 1 && (chars[0] == '.' || chars[0] == '-')) {
            return out;
        }
        for tok in TOKENLIST {
            if tok.eq_ignore_ascii_case(arg) {
                return out;
            }
        }
        arg.to_string()
    }
    fn write_hdr(&mut self, g: usize, top: bool) -> io::Result<()> {
        let root: &'a Graph = self.root;
        let mut strict = "";
        let mut is_root = false;
        let mut has_name = true;
        let kind = if !top && self.tree.graphs[g].parent.is_some() {
            "sub"
        } else {
            is_root = true;
            if root.strict {
                strict = "strict ";
            }
            self.tailport = root.attrs.edge.def(TAILPORT_ID).is_some();
            self.headport = root.attrs.edge.def(HEADPORT_ID).is_some();
            if root.kind == GraphKind::Digraph {
                "di"
            } else {
                ""
            }
        };
        let name = graph_name(root.subgraph(&self.tree.graphs[g].path));
        let mut sep = " ";
        if name.is_none() {
            sep = "";
            has_name = false;
        }
        self.indent()?;
        self.put(strict)?;
        if is_root || has_name {
            self.put(kind)?;
            self.put("graph ")?;
        }
        if let Some((name, html)) = name {
            let canon = self.canonstr(name, html);
            self.put(&canon)?;
        }
        self.put(sep)?;
        self.put("{\n")?;
        self.level += 1;
        self.write_dicts(g, top)?;
        Ok(())
    }
    fn write_trl(&mut self) -> io::Result<()> {
        self.level -= 1;
        self.indent()?;
        self.put("}\n")
    }
    fn write_dicts(&mut self, g: usize, top: bool) -> io::Result<()> {
        self.write_dict(g, "graph", AttrCat::Graph, top)?;
        self.write_dict(g, "node", AttrCat::Node, top)?;
        self.write_dict(g, "edge", AttrCat::Edge, top)
    }
    fn table(attrs: &crate::cgraph::model::AttrLists, cat: AttrCat) -> &AttrList {
        match cat {
            AttrCat::Graph => &attrs.graph,
            AttrCat::Node => &attrs.node,
            AttrCat::Edge => &attrs.edge,
        }
    }
    fn write_dict(&mut self, g: usize, name: &str, cat: AttrCat, top: bool) -> io::Result<()> {
        let root: &'a Graph = self.root;
        let path = self.tree.graphs[g].path.clone();
        let defs: Vec<AttrDefRef<'_>> = Self::table(&root.subgraph(&path).attrs, cat)
            .iter()
            .collect_vec();
        let mut cnt = 0usize;
        for sym in defs {
            if sym.defval.is_empty() && !sym.print {
                if top {
                    continue;
                }
                let parent_path = &path[..path.len() - 1];
                if root
                    .attr_def(parent_path, cat, &sym.name)
                    .is_some_and(|psym| psym.defval.is_empty() && psym.print)
                {
                    continue;
                }
            }
            if cnt == 0 {
                self.indent()?;
                self.put(name)?;
                self.put(" [")?;
                self.level += 1;
            } else {
                self.put(",\n")?;
                self.indent()?;
            }
            let canon_name = self.canonstr(&sym.name, false);
            self.put(&canon_name)?;
            self.put("=")?;
            let canon_val = self.canonstr(&sym.defval, sym.html);
            self.put(&canon_val)?;
            cnt += 1;
        }
        if cnt > 0 {
            self.level -= 1;
            if cnt > 1 {
                self.put("\n")?;
                self.indent()?;
            }
            self.put("];\n")?;
        }
        Ok(())
    }
    fn write_body(&mut self, g: usize) -> io::Result<()> {
        self.write_subgs(g)?;
        let edges = self.visible_edges(g);
        let mut has_edge = vec![false; self.node_last.len()];
        for &(t, h, _) in &edges {
            has_edge[t] = true;
            has_edge[h] = true;
        }
        let mut pending: Vec<usize> = Vec::new();
        for n in self.tree.graphs[g].member_ids() {
            if self.write_node_test(g, n, &has_edge) {
                self.write_node(g, n)?;
            }
            let mut prev = n;
            let start = edges.partition_point(|e| e.0 < n);
            let end = edges.partition_point(|e| e.0 <= n);
            for &(t, h, i) in &edges[start..end] {
                let _ = t;
                if prev != h && self.write_node_test(g, h, &has_edge) {
                    self.write_node(g, h)?;
                    prev = h;
                }
                if !self.edges_done[i] {
                    pending.push(i);
                }
            }
        }
        crate::common::sort::sort(&mut pending);
        for i in pending {
            if !self.edges_done[i] {
                self.write_edge(g, i)?;
                self.edges_done[i] = true;
            }
        }
        Ok(())
    }
    fn write_subgs(&mut self, g: usize) -> io::Result<()> {
        for i in 0..self.tree.graphs[g].children.len() {
            let child = self.tree.graphs[g].children[i];
            if self.irrelevant_subgraph(child) {
                self.write_subgs(child)?;
            } else {
                self.write_hdr(child, false)?;
                self.write_body(child)?;
                self.write_trl()?;
            }
        }
        Ok(())
    }
    fn irrelevant_subgraph(&self, g: usize) -> bool {
        let root: &'a Graph = self.root;
        let info = &self.tree.graphs[g];
        let graph = root.subgraph(&info.path);
        if !graph.is_anonymous() {
            return false;
        }
        if let Some(parent) = info.parent {
            let parent_graph = root.subgraph(&self.tree.graphs[parent].path);
            for def in root.attrs.graph.iter() {
                let s = graph.attrs.own.get(&def.name);
                let p = parent_graph.attrs.own.get(&def.name);
                if let (Some(s), Some(p)) = (s, p)
                    && s != p
                {
                    return false;
                }
            }
        }
        graph.attrs.node.is_empty() && graph.attrs.edge.is_empty()
    }
    fn visible_edges(&self, g: usize) -> Vec<(NodeId, NodeId, usize)> {
        let root: &'a Graph = self.root;
        let info = &self.tree.graphs[g];
        let mut out: Vec<(NodeId, NodeId, usize)> = Vec::with_capacity(info.edges.len());
        for i in &info.edges {
            let e = &root.edges[*i];
            if info.member[e.tail] && info.member[e.head] {
                out.push((e.tail, e.head, *i));
            }
        }
        crate::common::sort::sort_by_key(&mut out, &mut |(t, h, i)| (*t, *h, *i));
        out
    }
    fn write_node_test(&self, g: usize, n: NodeId, has_edge: &[bool]) -> bool {
        if self.node_last[n] >= self.tree.graphs[g].preorder {
            return false;
        }
        !has_edge[n] || self.not_default_attrs(Obj::Node(n))
    }
    fn not_default_attrs(&self, obj: Obj) -> bool {
        let root: &'a Graph = self.root;
        let (cat, own): (AttrCat, &AttrList) = match obj {
            Obj::Node(n) => (AttrCat::Node, &root.node(n).attrs),
            Obj::Edge(i) => (AttrCat::Edge, &root.edges[i].attrs),
        };
        for def in Self::table(&root.attrs, cat).iter() {
            if own
                .get(&def.name)
                .is_some_and(|val| own.is_html(&def.name) != def.html || val != def.defval)
            {
                return true;
            }
        }
        false
    }
    fn write_node(&mut self, g: usize, n: NodeId) -> io::Result<()> {
        self.indent()?;
        self.write_nodename(n)?;
        if !self.node_attrsf[n] {
            self.write_nondefault_attrs(Obj::Node(n), g)?;
        }
        self.node_last[n] = self.tree.graphs[g].preorder;
        self.put(";\n")
    }
    fn write_nodename(&mut self, n: NodeId) -> io::Result<()> {
        let root: &'a Graph = self.root;
        let node = root.node(n);
        let canon = self.canonstr(&node.name, node.html);
        self.put(&canon)
    }
    fn write_edge(&mut self, g: usize, i: usize) -> io::Result<()> {
        let root: &'a Graph = self.root;
        let (t, h) = (root.edges[i].tail, root.edges[i].head);
        let arrow = if root.kind == GraphKind::Digraph {
            " -> "
        } else {
            " -- "
        };
        self.indent()?;
        self.write_nodename(t)?;
        self.write_port(i, true)?;
        self.put(arrow)?;
        self.write_nodename(h)?;
        self.write_port(i, false)?;
        if !self.edge_attrsf[i] {
            self.write_nondefault_attrs(Obj::Edge(i), g)?;
        } else {
            self.write_edge_name(i, true)?;
        }
        self.put(";\n")
    }
    fn write_edge_name(&mut self, i: usize, terminate: bool) -> io::Result<bool> {
        let root: &'a Graph = self.root;
        let key = &root.edges[i].key;
        if key.starts_with(LOCAL_NAME_PREFIX) || key.is_empty() {
            return Ok(false);
        }
        if !terminate {
            self.level += 1;
        }
        self.put("\t[key=")?;
        let canon = self.canonstr(key, false);
        self.put(&canon)?;
        if terminate {
            self.put("]")?;
        }
        Ok(true)
    }
    fn write_nondefault_attrs(&mut self, obj: Obj, g: usize) -> io::Result<()> {
        let root: &'a Graph = self.root;
        let mut cnt = 0usize;
        if let Obj::Edge(i) = obj {
            if self.write_edge_name(i, false)? {
                cnt += 1;
            }
        }
        let cat = match obj {
            Obj::Node(_) => AttrCat::Node,
            Obj::Edge(_) => AttrCat::Edge,
        };
        let defs = self.merged_defs(g, cat);
        for sym in defs {
            if matches!(obj, Obj::Edge(_)) {
                if self.tailport && sym.name == TAILPORT_ID {
                    continue;
                }
                if self.headport && sym.name == HEADPORT_ID {
                    continue;
                }
            }
            let (val, html) = match obj {
                Obj::Node(n) => {
                    let attrs = &root.node(n).attrs;
                    (attrs.get(&sym.name), attrs.is_html(&sym.name))
                }
                Obj::Edge(i) => {
                    let attrs = &root.edges[i].attrs;
                    (attrs.get(&sym.name), attrs.is_html(&sym.name))
                }
            };
            let Some(val) = val else { continue };
            if !(html != sym.html || val != sym.defval) {
                continue;
            }
            if cnt == 0 {
                self.put("\t[")?;
                self.level += 1;
            } else {
                self.put(",\n")?;
                self.indent()?;
            }
            let canon_name = self.canonstr(&sym.name, false);
            self.put(&canon_name)?;
            self.put("=")?;
            let canon_val = self.canonstr(val, html);
            self.put(&canon_val)?;
            cnt += 1;
        }
        if cnt > 0 {
            self.put("]")?;
            self.level -= 1;
        }
        match obj {
            Obj::Node(n) => self.node_attrsf[n] = true,
            Obj::Edge(i) => self.edge_attrsf[i] = true,
        }
        Ok(())
    }
    fn merged_defs(&self, g: usize, cat: AttrCat) -> Vec<AttrDefRef<'a>> {
        let root: &'a Graph = self.root;
        let path = &self.tree.graphs[g].path;
        let mut merged: Vec<AttrDefRef<'a>> = Vec::new();
        for depth in 0..=path.len() {
            for d in Self::table(&root.subgraph(&path[..depth]).attrs, cat).iter() {
                match merged.iter_mut().find(|m| m.name == d.name) {
                    Some(slot) => *slot = d,
                    None => merged.push(d),
                }
            }
        }
        crate::common::sort::sort_by(&mut merged, &mut |a, b| a.name.cmp(&b.name));
        merged
    }
    fn write_port(&mut self, i: usize, tail: bool) -> io::Result<()> {
        let root: &'a Graph = self.root;
        let declared = if tail { self.tailport } else { self.headport };
        if !declared {
            return Ok(());
        }
        let name = if tail { TAILPORT_ID } else { HEADPORT_ID };
        let attrs = &root.edges[i].attrs;
        let Some(val) = attrs.get(name) else {
            return Ok(());
        };
        if val.is_empty() {
            return Ok(());
        }
        self.put(":")?;
        if attrs.is_html(name) {
            let canon = self.canonstr(val, true);
            self.put(&canon)?;
        } else {
            match val.find(':') {
                Some(pos) => {
                    let a = self.canonstr(&val[..pos], false);
                    self.put(&a)?;
                    self.put(":")?;
                    let b = self.canonstr(&val[pos + 1..], false);
                    self.put(&b)?;
                }
                None => {
                    let a = self.canonstr(val, false);
                    self.put(&a)?;
                }
            }
        }
        Ok(())
    }
}
use crate::common::iter::IteratorExt as _;
