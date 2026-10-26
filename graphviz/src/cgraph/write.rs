//! The canonical graph writer — a structural port of Graphviz 16.1.0
//! `lib/cgraph/write.c`, which produces the `-Tcanon` output.
//!
//! Every function below mirrors its C counterpart and cites it; the output is
//! byte-exact against the reference binary (see `graphviz/tests/canon_c.rs`
//! for the corpus gate).
//!
//! # Rule inventory (transcribed from write.c)
//!
//! * **Indentation** (`indent`, write.c:61): one `\t` per level; the root body
//!   is level 1.
//! * **String canonicalization** (`_agstrcanon`, write.c:113): a string prints
//!   bare when it is alphanumeric/`_`/non-ASCII throughout, is not a keyword
//!   token (`node edge strict graph digraph subgraph`, ASCII case-insensitive
//!   — the token list "must agree with scan.l"), is not a lone `.`/`-`, and
//!   no character forced quotes. Quotes are forced by `"` (escaped), by the
//!   start of a recognized `\` escape (`E G H L N T l n r \ "`), by any
//!   character breaking the identifier/number prefixes, and by a second
//!   `.`/`-` inside the numeric prefix. Empty prints as `""`.
//! * **Line folding** (`Max_outputline`, write.c:174-191): a string longer
//!   than 128 chars breaks with `\<newline>` only where the previous char is
//!   a non-id char (and not a backslash) and the next is an id char;
//!   otherwise a break stays pending and fires at the next such boundary.
//!   The graph attribute `linelength` (0 or >= 60) overrides the limit
//!   (write.c:672-677).
//! * **HTML-like values** (`agcanonhtmlstr`, write.c:209): print as `<...>`
//!   verbatim; the bit rides on the stored string (`aghtmlstr`), mirrored by
//!   the per-slot `html` flag of the model.
//! * **Byte projection** (P13): the model holds `char`s where
//!   U+0080..U+00FF are Latin-1 projections of the raw input bytes; the
//!   writer emits each char back as a single byte (`c as u8`), so Latin-1
//!   text round-trips byte-exactly. Every predicate is the C locale's
//!   ASCII-only one (`gv_isalnum`/`isascii` from `util/gv_ctype.h`), never
//!   Rust's Unicode classes.
//! * **Default sections** (`write_dict`, write.c:262): a graph prints its
//!   *local* graph-, node- and edge-kind defaults in name order, graph first
//!   (`write_dicts`). An entry is skipped when it is empty and not
//!   `print`-flagged — unless there is a parent dict whose nearest entry is
//!   empty *and* printed (write.c:273-279), in which case it is skipped as
//!   well. `print` is set only by root-level attr statements (grammar.y
//!   `attrstmt`: `if (S->g == G) sym->print = true`); the seeded
//!   `node [label="\N"]` prints because its value is non-empty.
//! * **Object attributes** (`write_nondefault_attrs`, write.c:471): iterate
//!   the graph's *merged* default dict — locals shadowing ancestors, name
//!   order; the `dtview` chain stays connected here, unlike `write_dict` —
//!   and print the object's own values that differ from the shadowing
//!   default. An edge prints `\t[key=…]` first when it has a name;
//!   `tailport`/`headport` are skipped there and re-emitted as `:port`
//!   syntax (`write_port`, write.c:565).
//! * **Order** (`write_body`, write.c:625): subgraph bodies first
//!   (`write_subgs` walks creation order), then per node in creation order
//!   (`AGSEQ`) — the node itself when it qualifies (`write_node_test`), then
//!   its out-edges sorted by (head AGSEQ, edge AGSEQ), the edge's head node
//!   written inline just before the edge when it qualifies.
//!   `node_last_written`/`edge_last_written` (write_info_t, write.c:49-54,
//!   indexed by the `subgdfs` preorder numbers of write.c:696) suppress
//!   re-emission inside a graph once the object was written at that graph or
//!   below.
//! * **Already-shown attribute suppression** (`attrs_written` = `AGATTRWF`):
//!   a node re-emitted in a sibling subgraph prints its bare name only
//!   (write.c:544), an edge its `[key=…]` only (write.c:617-619).
//! * **Irrelevant subgraphs** (`irrelevant_subgraph`, write.c:390): an
//!   anonymous subgraph whose own attribute values all equal the parent's
//!   and whose local node/edge default dicts are empty is spliced into the
//!   parent — no header, no footer. A *relevant* anonymous subgraph prints a
//!   bare `{` block (write.c:347-351: "<kind>graph " only for root graphs or
//!   graphs with names).
//!
//! # What the reference `-Tcanon` actually runs (oracle-verified)
//!
//! `dot -Tcanon` is *not* parse → write: `cmd/dot/dot.c` always calls
//! `gvLayoutJobs`, and the dot engine's ranking phase (`lib/dotgen/rank.c`)
//! mutates graph structure before `agwrite` runs. Positions never become
//! attributes (only the `dot`/`json` render cores call `attach_attrs`), so
//! canon output carries no `pos`/`width` — but `node_induce` (rank.c:251)
//! *installs root edges into clusters* (`agsubedge`) and evicts nodes from
//! clusters, and that structure is what the writer then sees. 80 of the 85
//! corpus files are unaffected; for the 5 cluster files (clust1, clust4,
//! ldbxtried, proc3d, custom-nested-cluster) the induced edges are exactly
//! what makes the golden print them *inside* the cluster.
//!
//! `Mode::Dot` exists for `-Tdot`: in M0 both modes emit the same bytes,
//! because `-Tdot` differs only by layout-injected attribute *values*
//! (`bb`, `pos`, `width`, …) that `attach_attrs` adds in the render core —
//! a render-side concern deferred to M1, not a writer mode.
//!
//! # M1 T2 — the ranking-phase prefix moved engine-side
//!
//! The `Prefix::DotRank` machinery (`Structure`'s `dot1_rank`/
//! `collapse_sets`/`collapse_cluster`/`collapse_rankset`/`node_induce`/
//! `mark_clusters` block, formerly write.rs:205-569) lives engine-side now
//! (`crate::layout::dot::rank` since T3; `layout::dot::collapse` hosted the
//! T2 slice and was deleted when rank.rs superseded it), mutating the model
//! physically during `DotEngine::layout` (design §3.3).  The writer is engine-blind
//! and reads the mutated graph as-is; `agwrite` runs no mutation of its
//! own.  `Mode` stays: `-Tcanon`/`-Tdot` still share the canon source.

use std::io;

use crate::cgraph::model::{
    AttrCat, AttrDef, AttrList, Graph, GraphKind, LOCAL_NAME_PREFIX, NodeId,
};

/// write.c:44
const MAX_OUTPUTLINE: usize = 128;
/// write.c:45
const MIN_OUTPUTLINE: usize = 60;

/// write.c:122-125 — "must agree with scan.l"
const TOKENLIST: [&str; 6] = ["node", "edge", "strict", "graph", "digraph", "subgraph"];

/// cgraph.h:984-985
const TAILPORT_ID: &str = "tailport";
const HEADPORT_ID: &str = "headport";

/// Output mode of [`agwrite_mode`]. See the module docs: in M0 both modes
/// share the canon source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Canon,
    Dot,
}

/// `agwrite` (write.c:669): write `g` in canonical form.
pub fn agwrite(g: &Graph, w: &mut dyn io::Write) -> io::Result<()> {
    agwrite_mode(g, w, Mode::Canon)
}

/// [`agwrite`] with an explicit output mode.
pub fn agwrite_mode(g: &Graph, w: &mut dyn io::Write, _mode: Mode) -> io::Result<()> {
    // agwrite (write.c:672-677): the graph attribute `linelength` overrides
    // the fold limit; 0 disables folding. C reads it with strtoul, so the
    // longest numeric prefix counts.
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
        // before_write (write.c:707) runs set_attrwf(g, true, false): every
        // last-written / attrs-written flag starts at zero
        node_last: vec![0; g.iter_nodes().count()],
        edge_last: vec![0; g.edges.len()],
        node_attrsf: vec![false; g.iter_nodes().count()],
        edge_attrsf: vec![false; g.edges.len()],
        tailport: false,
        headport: false,
    };
    wr.write_hdr(0, true)?;
    wr.write_body(0)?;
    wr.write_trl()
}

// ---------------------------------------------------------------------------
// the virtual structure the writer sees: dot's ranking-phase mutations
// ---------------------------------------------------------------------------

/// One graph of the tree, as the writer sees it.  Since M1 T2 the ranking
/// phase's structure mutations have been applied to the model engine-side
/// (`crate::layout::dot::rank` since T3), so this table is a plain read model:
/// the member sets and edge lists are the model's own.
struct GInfo {
    path: Vec<usize>,
    parent: Option<usize>,
    children: Vec<usize>,
    /// `subgdfs` preorder number (write.c:696-705)
    preorder: u64,
    /// `agsubrep(g, n) != NULL`, indexed by node id
    member: Vec<bool>,
    /// root-edge indices present in this graph
    edges: Vec<usize>,
}

impl GInfo {
    fn member_ids(&self) -> Vec<NodeId> {
        (0..self.member.len())
            .filter(|id| self.member[*id])
            .collect()
    }
}

/// The graph tree the writer walks.
struct Structure {
    /// depth-first preorder: index 0 is the root, children follow ancestors
    graphs: Vec<GInfo>,
}

impl Structure {
    fn build(root: &Graph) -> Structure {
        let node_len = root.iter_nodes().count();

        let mut identity: Vec<(NodeId, NodeId, String, usize)> = root
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| (e.tail, e.head, e.key.clone(), i))
            .collect();
        identity.sort_by(|a, b| (&a.0, &a.1, &a.2).cmp(&(&b.0, &b.1, &b.2)));

        // the graph tree, depth-first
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

        // membership from the graph's own node dict (`agsubrep`), own edges
        // resolved to root indices through the identity table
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
                if let Ok(p) = identity
                    .binary_search_by(|probe| (&probe.0, &probe.1, probe.2.as_str()).cmp(&key))
                {
                    edges.push(identity[p].3);
                }
            }
            edges.sort_unstable();
            info.edges = edges;
        }

        let mut st = Structure { graphs };
        st.subgdfs(0, 1);
        st
    }

    /// `subgdfs` (write.c:696-705): preorder numbers, incrementing on
    /// backtracking.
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

/// `agnameof(g)` of the model: `None` for compiler-local (`%`-prefixed)
/// names, exactly like write.c's `is_anonymous` treatment.
fn graph_name(g: &Graph) -> Option<(&str, bool)> {
    if g.is_anonymous() {
        None
    } else {
        Some((&g.name, g.name_html))
    }
}

/// `is_id_char` (write.c:69): alphanumeric, '.', '-', or non-ASCII.
fn is_id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '.' || c == '-' || !c.is_ascii()
}

/// `is_escape` (write.c:75): does an escape sequence start at `i`?
fn is_escape(chars: &[char], i: usize) -> bool {
    if chars[i] != '\\' {
        return false;
    }
    matches!(
        chars.get(i + 1),
        Some('E' | 'G' | 'H' | 'L' | 'N' | 'T' | 'l' | 'n' | 'r' | '\\' | '"')
    )
}

// ---------------------------------------------------------------------------
// the writer proper (write.c)
// ---------------------------------------------------------------------------

/// A per-node/per-edge object the attribute writer addresses.
#[derive(Clone, Copy)]
enum Obj {
    Node(NodeId),
    /// root edge index
    Edge(usize),
}

struct Writer<'a> {
    root: &'a Graph,
    out: &'a mut dyn io::Write,
    tree: Structure,
    /// write_info_t::level (write.c:53)
    level: usize,
    max_outputline: usize,
    /// write_info_t::node_last_written, indexed by node id
    node_last: Vec<u64>,
    /// write_info_t::edge_last_written, indexed by root edge index
    edge_last: Vec<u64>,
    /// `AGATTRWF(n)`
    node_attrsf: Vec<bool>,
    /// `AGATTRWF(e)`
    edge_attrsf: Vec<bool>,
    /// write.c:47 `Tailport`/`Headport`, resolved at the root header
    tailport: bool,
    headport: bool,
}

impl<'a> Writer<'a> {
    // -- output primitives ---------------------------------------------------

    /// `ioput` (write.c:38), with the P13 byte projection: every `char` of
    /// the model is written back as one byte.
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

    /// `indent` (write.c:61)
    fn indent(&mut self) -> io::Result<()> {
        for _ in 0..self.level {
            self.put("\t")?;
        }
        Ok(())
    }

    // -- string canonicalization ----------------------------------------------

    /// `agstrcanon` (write.c:219): the exact text to emit for a stored
    /// string; HTML-like values print as `<...>`.
    fn canonstr(&self, arg: &str, html: bool) -> String {
        if html {
            // agcanonhtmlstr (write.c:209)
            return format!("<{arg}>");
        }
        self.agstrcanon_plain(arg)
    }

    /// `_agstrcanon` (write.c:113-204).
    fn agstrcanon_plain(&self, arg: &str) -> String {
        let chars: Vec<char> = arg.chars().collect();
        if chars.is_empty() {
            return "\"\"".to_string(); // EMPTY(arg)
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

            // write.c:174-191: fold long strings only after a non-id char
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
        // Use quotes to protect tokens (example, a node named "node")
        for tok in TOKENLIST {
            if tok.eq_ignore_ascii_case(arg) {
                return out;
            }
        }
        arg.to_string()
    }

    // -- header / footer -------------------------------------------------------

    /// `write_hdr` (write.c:318-360).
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
            // write.c:335-336: resolve the port attributes once, at the root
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
        // output "<kind>graph" only for root graphs or graphs with names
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

    /// `write_trl` (write.c:362-367).
    fn write_trl(&mut self) -> io::Result<()> {
        self.level -= 1;
        self.indent()?;
        self.put("}\n")
    }

    // -- default sections -------------------------------------------------------

    /// `write_dicts` (write.c:307-316).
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

    /// `write_dict` (write.c:262-305): the graph's *local* dict only (the
    /// dtview chain is disconnected for the loop), with the empty-and-
    /// unprinted skip rule consulting the parent's nearest entry.
    fn write_dict(&mut self, g: usize, name: &str, cat: AttrCat, top: bool) -> io::Result<()> {
        let root: &'a Graph = self.root;
        let path = self.tree.graphs[g].path.clone();
        let defs: Vec<&AttrDef> = Self::table(&root.subgraph(&path).attrs, cat)
            .iter()
            .collect();
        let mut cnt = 0usize;
        for sym in defs {
            if sym.defval.is_empty() && !sym.print {
                // try to skip empty str (default)
                if top {
                    continue; // no parent
                }
                let parent_path = &path[..path.len() - 1];
                if root
                    .attr_def(parent_path, cat, &sym.name)
                    .is_some_and(|psym| psym.defval.is_empty() && psym.print)
                {
                    continue; // also empty in parent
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

    // -- body -------------------------------------------------------------------

    /// `write_body` (write.c:625-647).
    fn write_body(&mut self, g: usize) -> io::Result<()> {
        self.write_subgs(g)?;
        let edges = self.visible_edges(g);
        // incident-edge bitmap for `has_no_edges` (write.c:414)
        let mut has_edge = vec![false; self.node_last.len()];
        for &(t, h, _) in &edges {
            has_edge[t] = true;
            has_edge[h] = true;
        }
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
                // write_edge_test (write.c:595)
                if self.edge_last[i] < self.tree.graphs[g].preorder {
                    self.write_edge(g, i)?;
                }
            }
        }
        Ok(())
    }

    /// `write_subgs` (write.c:434-448): irrelevant subgraphs are spliced in.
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

    /// `irrelevant_subgraph` (write.c:390-412).
    fn irrelevant_subgraph(&self, g: usize) -> bool {
        let root: &'a Graph = self.root;
        let info = &self.tree.graphs[g];
        let graph = root.subgraph(&info.path);
        if !graph.is_anonymous() {
            return false;
        }
        // the graph's own attribute values must all equal the parent's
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
        // local node/edge default dicts must be empty
        graph.attrs.node.is_empty() && graph.attrs.edge.is_empty()
    }

    /// The edges of graph `g` that the writer iterates, as
    /// `(tail, head, root index)` sorted by (tail AGSEQ, head AGSEQ,
    /// edge AGSEQ) — the `agfstnode`/`agfstout` order (`agedgeseqcmpf`),
    /// restricted to edges both of whose endpoints are still members.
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
        out.sort_unstable_by_key(|(t, h, i)| (*t, *h, *i));
        out
    }

    /// `write_node_test` (write.c:555-563).
    fn write_node_test(&self, g: usize, n: NodeId, has_edge: &[bool]) -> bool {
        // test if node was already written in g or a subgraph of g
        if self.node_last[n] >= self.tree.graphs[g].preorder {
            return false;
        }
        // has_no_edges (write.c:414) || not_default_attrs (write.c:419)
        !has_edge[n] || self.not_default_attrs(Obj::Node(n))
    }

    /// `not_default_attrs` (write.c:419-432): the object's dict is the
    /// *root's* dict for the kind, so every root-declared attribute is
    /// compared against the object's own value.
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

    /// `write_node` (write.c:537-549).
    fn write_node(&mut self, g: usize, n: NodeId) -> io::Result<()> {
        self.indent()?;
        self.write_nodename(n)?;
        if !self.node_attrsf[n] {
            self.write_nondefault_attrs(Obj::Node(n), g)?;
        }
        self.node_last[n] = self.tree.graphs[g].preorder;
        self.put(";\n")
    }

    /// `write_nodename` (write.c:515-530).
    fn write_nodename(&mut self, n: NodeId) -> io::Result<()> {
        let root: &'a Graph = self.root;
        let node = root.node(n);
        let canon = self.canonstr(&node.name, node.html);
        self.put(&canon)
    }

    /// `write_edge` (write.c:601-623).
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
        self.edge_last[i] = self.tree.graphs[g].preorder;
        self.put(";\n")
    }

    /// `write_edge_name` (write.c:450-468).
    fn write_edge_name(&mut self, i: usize, terminate: bool) -> io::Result<bool> {
        let root: &'a Graph = self.root;
        let key = &root.edges[i].key;
        // agnameof(e): anonymous (`%`-prefixed) keys have no name, and
        // EMPTY(p) skips the empty string too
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

    /// `write_nondefault_attrs` (write.c:471-513).
    fn write_nondefault_attrs(&mut self, obj: Obj, g: usize) -> io::Result<()> {
        let root: &'a Graph = self.root;
        let mut cnt = 0usize;
        if let Obj::Edge(i) = obj {
            // write.c:479-483: the edge's key comes first
            if self.write_edge_name(i, false)? {
                cnt += 1;
            }
        }
        let cat = match obj {
            Obj::Node(_) => AttrCat::Node,
            Obj::Edge(_) => AttrCat::Edge,
        };
        // the *merged* default dict of the graph being written: locals
        // shadowing ancestors, in name order (the connected dtview chain)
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
            // data->str[sym->id] != sym->defval (write.c:494): interned
            // refstr pointers differ whenever the (content, html-bit) pair
            // differs, in either direction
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
            // sym->name is agstrdup'd without the html bit (attr.c agnewsym),
            // so the name always canonicalizes as an ordinary string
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

    /// The graph's merged default dict for `cat`: entries of the whole
    /// ancestor chain, the nearest definition winning, in name order
    /// (dtfirst/dtnext over a connected `dtview` chain, cdt dtview.c).
    fn merged_defs(&self, g: usize, cat: AttrCat) -> Vec<&'a AttrDef> {
        let root: &'a Graph = self.root;
        let path = &self.tree.graphs[g].path;
        let mut merged: Vec<&'a AttrDef> = Vec::new();
        for depth in 0..=path.len() {
            for d in Self::table(&root.subgraph(&path[..depth]).attrs, cat).iter() {
                match merged.iter_mut().find(|m| m.name == d.name) {
                    Some(slot) => *slot = d,
                    None => merged.push(d),
                }
            }
        }
        merged.sort_by(|a, b| a.name.cmp(&b.name));
        merged
    }

    /// `write_port` (write.c:565-593): the port attributes re-emerge as
    /// `:name[:compass]` on the edge line.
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
