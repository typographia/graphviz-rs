//! The cgraph object model: graphs, subgraphs, nodes, edges and attributes.
//!
//! This is the Rust counterpart of `lib/cgraph` (16.1.0) — `graph.c`
//! (`agopen`, subgraph descriptors), `node.c` (`agnode`, `agsubnode`,
//! `installnodetoroot`), `edge.c` (`agedge`, `agfindedge_by_key`,
//! `ok_to_make_edge`, `installedge`), `attr.c` (`setattr`, `agmakeattrs`,
//! `addattr`, `unviewsubgraphsattr`) and `subg.c` (`agsubg`) — reduced to the
//! state the parser (T9), the canonical writer (T10) and the renderers need.
//! Method doc-comments cite the C function they mirror; behaviour that only
//! shows up in output ordering is cross-checked against the reference binary
//! by `graphviz/tests/cgraph_model.rs`.
//!
//! # Representation choices
//!
//! * **`NodeId` is an index into the root graph's node table** (a private,
//!   append-only `Vec<Node>`). cgraph has one `Agnode_t` per name per root,
//!   shared by every subgraph that installs it; the index gives edges and
//!   subgraphs a handle that stays valid no matter how many subgraphs the node
//!   is later installed in (nodes are never removed in this model). Only the
//!   root's table is populated; `node`/`node_mut` must be called on the root.
//!   The table's order is the global creation order — the analogue of cgraph's
//!   `AGSEQ`-ordered `n_seq`, i.e. what `agfstnode`/`agnxtnode` walk.
//! * **`Graph::nodes` maps name → `NodeId`** in a cdt [`Dict`], so its
//!   iteration is the cdt bucket order the plan pins node enumeration to.
//!   Node lookups go through [`Dict::get_mtf`] because cgraph probes its node
//!   table (dtsearch) on essentially every node statement, and that probe
//!   reorders the chains the enumeration walks.
//! * **Anonymous objects carry `LOCAL_NAME_PREFIX`-prefixed unique names** —
//!   cgraph's `LOCALNAMEPREFIX` (`cghdr.h`) marks compiler-generated local
//!   names, and its writer treats such names as absent. The parser names
//!   every anonymous object itself through the shared odd-stride identity
//!   counter (`Parser::fresh_identity`, `counter * 2 + 1` fed by EVERY
//!   anonymous creation — graphs, edge keys, and `%`-spelled node names
//!   via the per-kind internal map: `id.c`'s imap counter, TA fix A3), so
//!   dot never draws from this module's sequential [`Graph::anon_seq`]
//!   fallback — that exists for direct-API callers only. Every anonymous
//!   edge is its own object (so parallel `a->b` edges never merge, and an
//!   edge created in a subgraph installs into the root as a *new* object),
//!   while a named edge's key is shared exactly like the id its name maps
//!   to.
//! * **Attribute defaults are snapshotted into objects** (`agmakeattrs`):
//!   an object's `attrs` hold its own values, seeded with the defaults in
//!   effect where it was created and refreshed by later *new* declarations
//!   (`addattr`); re-declaring an existing default only affects objects
//!   created afterwards. Effective merge order is therefore graph default <
//!   subgraph default < object's own value, and lookups never have to walk
//!   for defaults at read time.
//!
//! # Root-handle API
//!
//! Operations take the root graph as `self` and locate the target (sub)graph
//! by a `path: &[usize]` of subgraph indices, exactly as the C parser keeps
//! `ctx->G` (the root) plus the `gstack` of open subgraphs. A bare `&mut
//! Graph` of a subgraph cannot be handed out because installing a node or edge
//! has to touch every graph on the path to the root.

use crate::cdt::Dict;
use std::cell::RefCell;

/// cgraph's `LOCALNAMEPREFIX` (`lib/cgraph/cghdr.h:46`): names starting with
/// this character are compiler-local; the canonical writer treats them as
/// absent (`write.c: is_anonymous`).
pub const LOCAL_NAME_PREFIX: char = '%';

/// `Agdesc_t.directed`: dot's `digraph` vs `graph`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphKind {
    Digraph,
    Graph,
}

/// Index of a node in the root graph's node table (see the module docs).
pub type NodeId = usize;

/// An `Agnode_t`: a name plus the node's own attribute values (ports and
/// labels are attributes too — the parser stores ports on the *edge*, as
/// `tailport`/`headport`).
#[derive(Clone)]
pub struct Node {
    pub name: String,
    /// `aghtmlstr(name)`: the name was spelled as an HTML-like token.  C's
    /// string table keys on (text, is_html) (`refstr_eq`, refstr.c:43-50), so
    /// `<b>` and `"b"` are DIFFERENT nodes, and `agstrcanon` writes this one
    /// back as `<b>` (write.c:209-213).
    pub html: bool,
    pub attrs: AttrList,
}

/// An `Agedgepair_t` image as installed in one graph: endpoints (as
/// [`NodeId`]s into the root node table), the edge key and the edge's own
/// attribute values.
///
/// One logical edge is installed in several graphs (`installedge` walks to the
/// root), so it appears once per graph here; [`Graph::add_edge`] and
/// [`Graph::set_edge_attr`] keep the images in sync. `key` holds the edge's
/// name verbatim; anonymous edges carry a unique `%<n>` key (see the module
/// docs), so "same (tail, head, key)" identifies an edge exactly like C's
/// id-keyed edge dicts do.
#[derive(Clone)]
pub struct Edge {
    pub tail: NodeId,
    pub head: NodeId,
    pub key: String,
    pub attrs: AttrList,
}

impl Edge {
    /// True when the edge was given an explicit `key` (cgraph: `agnameof`
    /// returns a name only for such edges). An edge keyed with the *empty*
    /// string is named like any other (its name is a valid shared identity in
    /// C too) but prints nothing — the writer checks emptiness separately,
    /// exactly like `write_edge_name`'s `EMPTY(p)` guard.
    pub fn is_named(&self) -> bool {
        !self.key.starts_with(LOCAL_NAME_PREFIX)
    }

    /// The edge's name, `None` when anonymous (`agnameof`).
    pub fn name(&self) -> Option<&str> {
        if self.is_named() {
            Some(&self.key)
        } else {
            None
        }
    }
}

/// One declared attribute — an `Agsym_t`: name, default value, and the
/// `print` flag attr.c sets when the attribute is declared at the root graph
/// (`write_dict` skips defaults that are empty and unprinted).
///
/// `html` is the HTML-like bit of the stored C string (`agstrdup_html`,
/// `lib/cgraph/refstr.c`): `agstrcanon` writes such a value back as
/// `<...>` instead of quoting it (`write.c: agcanonhtmlstr`). C keeps the bit
/// on every string it stores — a declaration's default *and* an object's own
/// value — so it rides on the slot here.
#[derive(Clone)]
pub struct AttrDef {
    pub name: String,
    pub defval: String,
    pub print: bool,
    pub html: bool,
}

/// A graph's attribute table for one kind — cgraph's per-kind data dict
/// (`dd->dict.{g,n,e}`) and, for an object's own values, its `Agattr_t` slots.
///
/// Entries are kept **sorted by name** (byte order), which is the iteration
/// order of C's name-keyed `Dttree` — the order `agnxtattr` walks and the
/// canonical writer emits defaults in.
#[derive(Clone, Default)]
pub struct AttrList {
    defs: Vec<AttrDef>,
}

impl AttrList {
    fn position(&self, name: &str) -> Option<usize> {
        self.defs
            .binary_search_by(|d| d.name.as_str().cmp(name))
            .ok()
    }

    /// The default (or own) value of `name`.
    pub fn get(&self, name: &str) -> Option<&str> {
        let i = self.position(name)?;
        Some(self.defs[i].defval.as_str())
    }

    /// The full declaration of `name`.
    pub fn def(&self, name: &str) -> Option<&AttrDef> {
        let i = self.position(name)?;
        Some(&self.defs[i])
    }

    /// Insert `name`, or update it in place (C's Dtset insert keeps the stored
    /// entry where it is). Clears the HTML-like bit, like `agstrdup`.
    pub fn set(&mut self, name: &str, val: &str) {
        self.set_with_html(name, val, false);
    }

    /// [`AttrList::set`] for an HTML-like value (`agstrdup_html`): the writer
    /// prints such a value back as `<...>` (`write.c: agcanonhtmlstr`).
    pub fn set_html(&mut self, name: &str, val: &str) {
        self.set_with_html(name, val, true);
    }

    fn def_mut(&mut self, name: &str) -> Option<&mut AttrDef> {
        let i = self.position(name)?;
        Some(&mut self.defs[i])
    }

    fn set_with_html(&mut self, name: &str, val: &str, html: bool) {
        match self.defs.binary_search_by(|d| d.name.as_str().cmp(name)) {
            Ok(i) => {
                self.defs[i].defval = val.to_string();
                self.defs[i].html = html;
            }
            Err(i) => self.defs.insert(
                i,
                AttrDef {
                    name: name.to_string(),
                    defval: val.to_string(),
                    print: false,
                    html,
                },
            ),
        }
    }

    /// The HTML-like bit of `name`'s stored value (`aghtmlstr`).
    pub fn is_html(&self, name: &str) -> bool {
        self.position(name).is_some_and(|i| self.defs[i].html)
    }

    fn mark_print(&mut self, name: &str, print: bool) {
        if let Ok(i) = self.defs.binary_search_by(|d| d.name.as_str().cmp(name)) {
            self.defs[i].print = print;
        }
    }

    /// Number of declared attributes.
    pub fn len(&self) -> usize {
        self.defs.len()
    }

    /// True when nothing is declared.
    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    /// Declarations in name order (the writer's dict order).
    pub fn iter(&self) -> impl Iterator<Item = &AttrDef> {
        self.defs.iter()
    }
}

/// Which of a graph's attribute tables a call addresses — the `kind` argument
/// of `agattr`/`agget` (`AGRAPH`/`AGNODE`/`AGEDGE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrCat {
    Graph,
    Node,
    Edge,
}

/// T9-C F4: the per-graph edge probe index — cgraph's per-graph edge dict.
/// C keeps every edge in its graph's `e_dict`, so `agedge`'s probe
/// (`agfindedge_by_key`, edge.c:126-140) and `installedge`'s
/// already-present test (edge.c:160-175) are O(1) dict hits; the port's
/// `edges` Vec is the enumeration structure (creation order — P16), and this
/// table is the matching probe structure.
///
/// **Lookup-only (RULEBOOK §1 record):** nothing ever enumerates
/// [`EdgeProbe::by_pair`] — it is a `cdt::Dict` keyed by the encoded
/// `(tail, head)` pair whose value is that pair's positions in `edges`,
/// **ascending**.  Ascending is what makes every probe return exactly what
/// the pre-F4 linear scan returned (the first `edges` position that
/// matches): an exact-key probe walks the pair's positions and takes the
/// first whose `Edge::key` matches; the wildcard probe (`key == None`, the
/// `AGTYPE == 0` shape) takes the pair's first position.  Positions ascend
/// because the table is only ever (a) rebuilt by walking `edges` in order
/// or (b) appended to by [`Graph::push_edge`]; [`Graph::retain_edges`]
/// invalidates it, and the next probe rebuilds.
#[derive(Default)]
struct EdgeProbe {
    /// `(tail, head)` → positions in `edges`, ascending.
    by_pair: Dict<Vec<u32>>,
    /// False straight after [`Graph::retain_edges`] (positions shifted);
    /// the next probe rebuilds `by_pair` from `edges`.
    valid: bool,
}

/// The [`EdgeProbe`] key: `tail` and `head` as decimal text separated by
/// U+0001.  Unambiguous — both fields are digits, so each separator ends a
/// complete field — and the edge *key* is deliberately not part of it: a
/// pair's parallels share one group and the probe disambiguates by
/// comparing `Edge::key` on the group's positions.
///
/// Written into a stack buffer (a probe key is at most 2 × 20 digits +
/// separators, and `NodeId` fits `u64` by construction — the table is
/// append-only over the parse), so a probe allocates nothing; only a NEW
/// pair's `Dict` insert boxes the key.
fn edge_pair_key_into(buf: &mut [u8; 44], tail: NodeId, head: NodeId) -> &str {
    let mut at = 0;
    for value in [tail, head] {
        let mut tmp = [0u8; 20]; // usize::MAX is 20 digits
        let mut len = 0;
        let mut n = value;
        loop {
            tmp[len] = b'0' + (n % 10) as u8;
            len += 1;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        for i in (0..len).rev() {
            buf[at] = tmp[i];
            at += 1;
        }
        buf[at] = 1; // the U+0001 field separator
        at += 1;
    }
    at -= 1; // the last field carries no separator
    debug_assert!(buf[..at].iter().all(|&b| b.is_ascii_digit() || b == 1));
    std::str::from_utf8(&buf[..at]).expect("probe key is ASCII")
}

/// The four attribute tables a graph carries (brief: "graph/node/edge/default
/// 四张"): the declared defaults for graph-, node- and edge-kind attributes —
/// cgraph's `Agdatadict_t` — plus the graph's *own* attribute values (`own`),
/// the `Agattr_t` slots of the graph object itself. Only `own` exists per
/// subgraph image in C terms; the three default tables are shadowed per
/// subgraph exactly like `dtview`ed dicts: a local entry hides the ancestors'
/// entry of the same name.
#[derive(Clone, Default)]
pub struct AttrLists {
    /// graph-kind defaults declared here (`dd->dict.g`)
    pub graph: AttrList,
    /// node-kind defaults declared here (`dd->dict.n`)
    pub node: AttrList,
    /// edge-kind defaults declared here (`dd->dict.e`)
    pub edge: AttrList,
    /// this graph's own attribute values (`g->base.data`)
    pub own: AttrList,
}

impl AttrLists {
    fn table(&self, cat: AttrCat) -> &AttrList {
        match cat {
            AttrCat::Graph => &self.graph,
            AttrCat::Node => &self.node,
            AttrCat::Edge => &self.edge,
        }
    }

    fn table_mut(&mut self, cat: AttrCat) -> &mut AttrList {
        match cat {
            AttrCat::Graph => &mut self.graph,
            AttrCat::Node => &mut self.node,
            AttrCat::Edge => &mut self.edge,
        }
    }
}

/// Result of [`Graph::add_edge`]: the index of the edge in the target graph's
/// `edges`, whether it was found or created — or [`EdgeSlot::Refused`] when a
/// strict graph declined to create a second edge over the same pair
/// (`ok_to_make_edge`), in which case no attribute of the statement may be
/// applied (grammar.y `newedge`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeSlot {
    Existing(usize),
    New(usize),
    Refused,
}

/// An `Agraph_t`: the root graph or one of its subgraphs.
///
/// The root owns the node table and the anonymous-name counter; subgraphs
/// carry their node/edge membership (`nodes`, `edges`), their subgraph tree
/// and their attribute tables.
pub struct Graph {
    pub kind: GraphKind,
    pub name: String,
    /// `aghtmlstr(name)` for a graph whose name came from an HTML-like token
    /// (`subgraph <s>`); the writer spells it `<s>`.
    pub name_html: bool,
    pub strict: bool,
    /// name → [`NodeId`] for the nodes installed in *this* graph, in cdt order
    /// (see the module docs for the lookup/enumeration contract).
    pub nodes: Dict<NodeId>,
    /// the edges installed in this graph, in creation order
    pub edges: Vec<Edge>,
    /// subgraphs in creation order (`g_seq` is AGSEQ-ordered)
    pub subgraphs: Vec<Graph>,
    /// `AGSEQ(g)` (cgraph.h:223 `AGTAG(obj).seq`) — the object's creation
    /// sequence among AGRAPH-kind objects of its main graph: 0 for the root
    /// (`agopen1` assigns it only when `agparent(g)` exists, graph.c:78-86)
    /// and 1, 2, … per created subgraph in creation order.  Emit spells it
    /// `graph0` / `clust<seq>` (getObjId, emit.c:229-247).
    pub seq: u64,
    pub attrs: AttrLists,
    /// T9-C F4: the edge probe index over `edges` (see [`EdgeProbe`]).
    /// Interior-mutable because the probes take `&self` and the rebuild is
    /// part of the probe (`Job::diagnostics` precedent, RULEBOOK §6 T1
    /// ledger item 4); single-threaded like the rest of the model.
    edge_probe: RefCell<EdgeProbe>,
    /// root only: every node of the graph, in creation order (`AGSEQ` order)
    node_table: Vec<Node>,
    /// root only: direct-API fallback counter for anonymous edge keys and
    /// subgraph names.  The parse path names every anonymous object itself
    /// (parser.rs `fresh_identity`, id.c's odd-stride imap counter — TA fix
    /// A3), so dot never draws from this; sequential numbering is fine for
    /// the programmatic callers that do.
    anon_seq: u64,
    /// root only: the main graph's `Agraph_t` creation-sequence counter —
    /// `clos->seq[AGRAPH]` (cgraph.h:411, `agnextseq` graph.c:156-158; the
    /// closure is per main graph).  `agopen1` draws from it for every
    /// created subgraph (graph.c:82-83) and never for the root (its `par`
    /// is NULL there), so the root's own `seq` stays 0 and the first
    /// subgraph is 1.  Emitted as `clust<seq>` when a cluster has no `id`
    /// attribute (getObjId, emit.c:229-247).
    graph_seq: u64,
    /// root only: the layout layer's per-node positions, filled by
    /// [`crate::gvc::layout`] (see [`Layout`]).
    pub layout: Layout,
    /// root only: the parse's allocation-order events (graph open,
    /// subgraph open, node creation) in execution order — the fdp
    /// engine's allocator shadow (`layout::fdp::cshadow`) replays them
    /// to model the reference build's derived-node address order
    /// (layout.c:466-469/:634's pointer comparisons).  Engine-blind:
    /// the record is a fact of the parse; only fdp reads it.
    pub parse_events: Vec<ParseEvent>,
    /// root only: the command line's `-Gname=value` declarations, in order.
    /// C's `global_def` writes them into the proto-graph dict
    /// (`agattr_text(NULL, AGRAPH, …)`, input.c:190), so a graph that opens
    /// afterwards — a DERIVED graph included — inherits them as *defaults*,
    /// while a `graph [name=value]` statement only sets the object's own
    /// value.  `copyAttr` (fdpgen/layout.c:356-370) is the one place that
    /// reads the root's own value into a derived graph.
    pub cmd_graph_attrs: Vec<(String, String)>,
}

/// One parse-time allocation-order event (see [`Graph::parse_events`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseEvent {
    /// `agopen` of the main graph (the 0x80-class record is untracked;
    /// the event's dict churn is not).
    GraphOpen,
    /// `agsubg` — a subgraph's eight dict chunks.
    SubgraphOpen,
    /// `agnode` on a NEW node — one chunk, keyed by the node's
    /// [`NodeId`] for the deletion free.
    Node(NodeId),
}

/// The allowed charsets (C `CHAR_*`, const.h:186-189) — the classification
/// `findCharset` (input.c:552-573) stores in `GD_charset(g)`
/// (types.h:288, accessor types.h:367).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charset {
    /// `CHAR_UTF8` (const.h:187) — the zero-initialized default.
    /// The Big5 case needs no character validation of its own: expat is
    /// created with `charsetToStr`, which spells it `"BIG-5"` while the
    /// reference build registers `"Big5"`, so every HTML label answers
    /// `unknown encoding` (htmllex.c:757; see
    /// `common::shape::html::charset_to_str`).  Plain text is UTF-8 bytes
    /// for both spellings (C only branches on CHAR_LATIN1).
    #[default]
    Utf8 = 0,
    /// `CHAR_LATIN1` (const.h:188).
    Latin1 = 1,
    /// `CHAR_BIG5` (const.h:189).
    Big5 = 2,
}

impl Charset {
    /// C `charsetToStr` (input.c:806-826) — the canonical spelling, which is
    /// also the expat parser encoding string (htmllex.c:757).
    pub fn to_str(self) -> &'static str {
        match self {
            Charset::Utf8 => "UTF-8",
            Charset::Latin1 => "ISO-8859-1",
            Charset::Big5 => "BIG-5",
        }
    }
}

/// The layout engine's node coordinates — C keeps them on the node's
/// `Agnodeinfo_t` record outside cgraph proper (`ND_pos`, `ND_pinned`,
/// `lib/neatogen`), so they live here as a side table instead of inside
/// [`Node`].
///
/// [`Layout::pos_attr`] holds the `pos` attribute's **own numbers** (points,
/// the values the attribute spells): C's `user_pos` divides them by
/// `PSinputscale` (= 72 in the nop path, neatoinit.c:1352) before storing
/// `ND_pos` in inches, and `init_nop`/`spline_edges` multiply by
/// `POINTS_PER_INCH` on the way to `ND_coord` — the raw attribute value is
/// both engines' starting point and the M0 cache stores it verbatim.
///
/// [`Layout::pos`] is the placed `ND_coord` surface that raw read gives way
/// to at T2/T6 (P15 split, see the field's docs).
///
/// Below `pos`, the rest of the struct is the **emit surface** (design §3.2,
/// the P23 boundary): the documented fields the engine-blind renderers read.
/// Every field names its C anchor and its producer engine; a field whose
/// producer has not landed yet stays at its default until that task fills
/// it, so nothing reads a half-written surface.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// The `pos` attribute's **own numbers** — the raw cache the nop path
    /// fills, indexed by [`NodeId`] exactly like [`Graph::node_table`];
    /// `None` while the node has no position (`hasPos(n)` is false:
    /// `ND_pinned(n) == 0`).
    ///
    /// C's `user_pos` divides the attribute's numbers by `PSinputscale`
    /// (= 72 in the nop path, neatoinit.c:1352) before storing `ND_pos` in
    /// inches, and `init_nop`/`spline_edges` multiply by `POINTS_PER_INCH`
    /// on the way to `ND_coord` — this cache stores the attribute verbatim;
    /// see [`Layout::pos`] for the placed surface that replaces this read
    /// at T2/T6.
    pub pos_attr: Vec<Option<[f64; 2]>>,
    /// `ND_coord(n)` — the *placed* coordinate in points, the emit-surface
    /// row `pos | ND_coord | all engines` of design §3.2. Producer: all
    /// placed engines; `None` until placed, and nop never writes it (a nop
    /// run places nothing — its render geometry keeps flowing through
    /// `rich` until T2). Consumers flip at T2/T6; until then the
    /// engine-blind renderers still read [`Layout::pos_attr`]'s raw cache.
    ///
    /// P15 (ruled at T1): `pos_attr` = raw pos-attribute cache (nop path);
    /// `pos` = placed `ND_coord` (points). Split per review M3 — renderers
    /// are engine-blind (P23) and cannot branch on the writing engine; the
    /// nop /72-*72 inches detour (rich/mod.rs:1208-1216, replicating C's
    /// `user_pos` `PSinputscale` = 72, neatoinit.c:1352) must never touch
    /// placed coordinates (1-ulp drift = byte-gate failure).
    pub pos: Vec<Option<Pt>>,
    /// `Ndim` after `neato_init_graph` (neatoinit.c:1175-1184): the `dim`
    /// graph attribute, else `dimen`, else 2, clamped to `MAXDIM` (10,
    /// const.h:160). The third `pos` component and the `z` attribute feed
    /// `ND_pos(n)[2]`; only the first two land in [`Layout::pos_attr`].
    pub ndim: usize,
    /// The nop level of the run that filled `pos_attr`: the neato family's
    /// global `Nop` (gvlayout_neato_layout.c:48-58 — `nop`/`nop1` → 1,
    /// `nop2` → 2, any other engine → 0 = not a nop run). It selects
    /// rendering-path behavior: `nop_init_edges` reuses an edge's `pos`
    /// attribute as its spline only for level 2 (neatoinit.c:365-418).
    pub nop_level: u8,
    /// `ED_spl(e)` (types.h:545; the `splines` record types.h:98-102): the
    /// routed spline per edge, `None` while `ED_spl(e) == NULL` (output.c:352
    /// skips such edges). Indexed by the edge's position in the root
    /// [`Graph::edges`] (creation order — P16). Producer: engines — dot's
    /// spline routing (T6) and nop2's user-spline reuse, landed at T2
    /// (`layout::nop`'s `nop_init_edges`; the attribute's own numbers, the
    /// `pos_attr` precedent — the render pass translates its copies). T6
    /// adds the routed-spline producer.
    pub splines: Vec<Option<Spline>>,
    /// The same user splines as [`Layout::splines`], kept in the attribute's
    /// own (untranslated) numbers.  `publish_nop_geometry` overwrites
    /// `splines` with the emitted, translated copy (the `pos` attribute the
    /// dot writer prints), while the emit walk still has to translate its own
    /// copy from the raw numbers (C reads `ED_spl` once, after
    /// `neato_translate`); without this cache a second emit pass after the
    /// publish translates twice.  Producer: `layout::nop`'s
    /// `nop_init_edges`.
    pub user_splines: Vec<Option<Spline>>,
    /// True once [`crate::render::plain::publish_nop_geometry`] has routed and
    /// published the nop geometry.  The emit walk that runs afterwards for the
    /// diagnostics (DEV-013) routes the edges again from the raw attributes;
    /// C routed once, so the walk must not repeat the routing-time arrow-name
    /// notice (splines.c:79) - the published pass already printed it.
    pub geometry_published: bool,
    /// `ED_label(e)->pos` (types.h:548) — the edge label's placed center,
    /// printed as the edge `lp` attribute whenever the label exists
    /// (output.c:377-381; unlike the xlabels, C does not gate this read on
    /// `set`). `Some` = the edge has a plain `label`. Indexed by the edge's
    /// position in the root [`Graph::edges`] (creation order — P16).
    /// Producer: engines via the xlabel solver (design §3.2).
    pub edge_label_pos: Vec<Option<Pt>>,
    /// The same record's `set` bit, the DRAW gate: `emit_edge_label` renders
    /// a label only when `lbl != NULL && lbl->set` (emit.c:2889), while the
    /// attribute printers above read `pos` of any existing record.  A record
    /// can exist unplaced (e.g. a regular-edge label whose vnode the cluster
    /// expansion consumed: `-Tdot` prints `lp="0,0"` and the SVG draws
    /// nothing).  Producer: the dot engine, with the pos row.
    pub edge_label_set: Vec<bool>,
    /// [`Layout::edge_label_set`] for `ED_head_label(e)`.
    pub head_label_set: Vec<bool>,
    /// [`Layout::edge_label_set`] for `ED_tail_label(e)`.
    pub tail_label_set: Vec<bool>,
    /// `ED_head_label(e)->pos` (types.h:549) — the `head_lp` attribute
    /// (declared under the `GD_has_labels` `HEAD_LABEL` gate at
    /// output.c:281, printed at output.c:387-391). Indexed by the edge's
    /// position in the root [`Graph::edges`] (creation order — P16).
    /// Producer: engines.
    pub head_label_pos: Vec<Option<Pt>>,
    /// `ED_tail_label(e)->pos` (types.h:550) — the `tail_lp` attribute
    /// (`TAIL_LABEL` gate at output.c:283, printed at output.c:392-396).
    /// Indexed by the edge's position in the root [`Graph::edges`]
    /// (creation order — P16). Producer: engines.
    pub tail_label_pos: Vec<Option<Pt>>,
    /// `ND_xlabel(n)->pos` (types.h:424) — the node `xlp` attribute
    /// (output.c:309-313), `Some` only when `ND_xlabel(n)->set` holds.
    /// Indexed by [`NodeId`]. Producer: ENGINE-SIDE, for BOTH nop and dot —
    /// C solves xlabels inside the engine: nop's success path calls
    /// `gv_postprocess` on `init_nop` success (neatoinit.c:1360), which runs
    /// `addXLabels` (postproc.c:616) setting `ND_xlabel` pos/set; dot goes
    /// through `dotneato_postprocess` (dotinit.c:517). Emit only reads.
    /// Staged in the port: until the T1.5 xlabel-solver dedup flips the
    /// producers engine-side, M0's renderer-side P22 solver serves nop
    /// (which is why the nop svg/plain gates are green).
    pub node_xlabel_pos: Vec<Option<Pt>>,
    /// `ED_xlabel(e)->pos` (types.h:551) — the edge `xlp` attribute
    /// (output.c:382-386), `Some` only when `set`. Indexed by the edge's
    /// position in the root [`Graph::edges`] (creation order — P16).
    /// Producer: engine-side, the same ruling as
    /// [`Layout::node_xlabel_pos`] — engine-side for both nop
    /// (`gv_postprocess`, neatoinit.c:1360) and dot (`dotneato_postprocess`,
    /// dotinit.c:517); the port's renderer-side P22 solver serves nop until
    /// T1.5 flips the producers.
    pub edge_xlabel_pos: Vec<Option<Pt>>,
    /// `GD_bb(root)` (types.h:283, accessor types.h:354) — the root graph's
    /// bounding box, printed as the `bb` attribute by `rec_attach_bb`
    /// (output.c:235-238). Producer: the dot position phase; the nop
    /// pipeline keeps feeding `rich` until T2.
    pub bb: Boxf,
    /// The clusters' emit record: entry `i` mirrors `GD_clust(root)[i+1]`
    /// (types.h:311 — clusters are one-indexed in C, so this 0-based entry
    /// `i` is cluster `i+1`). Each entry carries `GD_bb(clust)` plus
    /// `GD_label(clust)`'s pos/dimen, which `rec_attach_bb` prints as the
    /// cluster's `bb`/`lp`/`lwidth`/`lheight` (output.c:229-252, recursion
    /// at 249-250). Producer: dot's cluster code. TODO(port): the geometry
    /// fill is T7a's; since T2 the cluster *registration* lives engine-side
    /// (`layout::dot::state::GraphInfo::clusters`, `GD_n_cluster` order —
    /// P16 creation sequence), which fixes the index mapping this table
    /// needs.
    pub clusters: Vec<ClusterGeom>,
    /// `GD_label(root)->pos` (types.h:282, accessor types.h:374) — the root
    /// graph label's placed center, the root's `lp` attribute
    /// (output.c:239-242, gated on non-empty label text). Producer: dot's
    /// label code.
    pub root_label_pos: Option<Pt>,
    /// `GD_label(root)->dimen` (types.h:110) — printed as the root's
    /// `lwidth` = `PS2INCH(x)` and `lheight` = `PS2INCH(y)`
    /// (output.c:243-247). Producer: dot's label code.
    pub root_label_dimen: Option<Pt>,
    /// `GD_label_pos` (types.h:345, accessor types.h:400) — where a graph
    /// label sits: `LABEL_AT_BOTTOM` = 0 / `AT_TOP` = 1 / `AT_LEFT` = 2 /
    /// `AT_RIGHT` = 4 (const.h:175-178), copied to each cluster from its
    /// closing subgraph at dotinit.c:395. Producer: dotinit (T2). Consumer:
    /// cluster label placement (T7a).
    pub cluster_label_side: u8,
    /// `GD_has_labels(root)` (types.h:286, accessor types.h:368) — the
    /// label-existence bitmask (const.h:167-172, see [`has_labels`]) that
    /// gates the attach pass's `xlp`/`lp`/`head_lp`/`tail_lp`/`lp`+`lwidth`+
    /// `lheight` declarations (output.c:273-289). Producer: dotinit (T2).
    pub has_labels: u8,
    /// The node record's shape geometry — the emit-readable projection of
    /// `ND_bb`/`ND_ht`/`ND_lw`/`ND_rw` (types.h:417-420; output.c prints
    /// `height` = `PS2INCH(ND_ht)` at output.c:305 and `width` =
    /// `PS2INCH(ND_lw + ND_rw)` at output.c:307). Indexed by [`NodeId`];
    /// `None` until filled. Producer: the T1.5-relocated shape stack
    /// (`bind_shape`/`poly_init`) — a projection, not a duplicate: `rich`'s
    /// `NodeDims` holds the same numbers today and the producers move with
    /// the stack (design §3.2, "dedup, don't duplicate"). Projection
    /// wiring lands with T2, the first engine producer (ruled at the
    /// T1.5 review).
    pub node_geom: Vec<Option<NodeGeom>>,
    /// `ND_shape_info(n)`'s record-field leaf boxes (T7a row, design §3.2
    /// evolution): `set_record_rects`'s walk (output.c:213-224) prints each
    /// leaf field's box (`f->n_flds == 0`) translated by `ND_coord` as the
    /// node's `rects` attribute — but only for a shape *named* `record`
    /// (output.c:316, `Mrecord` does not attach rects).  Node-relative
    /// points, in `parse_reclbl`'s field order; `None` for a non-record
    /// node.  Producer: the dot engine's record parse (`dot_init_node`).
    pub record_rects: Vec<Option<Vec<Boxf>>>,
    /// `poly_gencode`'s vertex table (T7a row): the resolved polygon the
    /// `vertices` attribute attaches from — `N_vertices && isPolygon(n)`
    /// (output.c:320; `isPolygon` is `initfn == poly_init`, shapes.c:1928,
    /// so `point`/`record` nodes never carry it).  `vertices` are
    /// `poly->vertices` in POINTS, the node's **unrotated** frame (output.c
    /// prints them raw, no rankdir rotation); `sides` is `poly->sides`;
    /// `width`/`height` the final `ND_width`/`ND_height` in inches.
    /// Producer: the dot engine's `poly_init`.
    pub polygon: Vec<Option<PolyEmit>>,
    /// The model paths of `GD_clust(root)`'s entries (T7a row) — entry `i`
    /// addresses the graph [`Layout::clusters`]' entry `i` mirrors, so the
    /// emit pass can `agxset` each cluster's `bb`/`lp`/`lwidth`/`lheight`
    /// (rec_attach_bb, output.c:249-250).  Producer: the dot engine.
    pub cluster_paths: Vec<Vec<usize>>,
    /// `GD_charset(g)` (types.h:288) — `findCharset(g)`'s classification
    /// (input.c:552-573), which C resolves once per job inside `graph_init`
    /// (input.c:624, run from `gvLayoutJobs` gvlayout.c:81 for every engine)
    /// and reads everywhere downstream (labels.c:131, htmllex.c:757).  The
    /// unsupported-charset warning therefore prints exactly once per graph,
    /// before any label exists — including graphs with no html label at all.
    /// Producer: `gvc::Job::layout` (and the Job-less `gvc::layout` twin);
    /// consumers go through `common::shape::html::charset_to_str` /
    /// `charset_is_latin1`, which only read this cache.
    pub charset: Charset,
    /// C's render-layer process global `State == GVSPLINES` (globals.h:66
    /// `EXTERN int State; /* last finished phase */`, const.h:163-164
    /// `GVBEGIN 0`/`GVSPLINES 1`): set at `dot_splines_`'s tail
    /// (dotsplines.c:477) and read by `translate_drawing`'s per-node edge
    /// loop (postproc.c:167 `if (State == GVSPLINES)`).  `splines=""` makes
    /// `dot_splines_` return BEFORE the write (dotsplines.c:239-240), so
    /// `map_edge` never runs and postproc.c:104's `lost %s %s edge` is
    /// unreachable for that input.  Producer: the dot engine's
    /// `dot_splines_`; `false` is C's `State = GVBEGIN` — graph_init writes
    /// it per top-level graph (input.c:702) and the port's per-graph
    /// `Layout::default()` is that reset (each parsed graph lays out with a
    /// fresh `Layout`, and the dotsplines aux graph is created after the
    /// outer routing began, i.e. while C's global is still GVBEGIN).
    pub state_gvsplines: bool,
    /// fdp's `IS_CLUST_NODE(n)` bit per node (macros.h:23 — the synthetic
    /// `__%d:%s` cluster-edge stand-ins clustNode creates, utils.c:745):
    /// indexed by [`NodeId`].  The plain emitter skips these node rows and
    /// strips their `__%d:` name prefix on edge endpoints
    /// (output.c:156-157/:114), and the canon/dot writers run
    /// `undoClusterEdges` before printing (gvrender_core_dot.c:407-409).
    /// Producer: the fdp engine; `false` is C's zero record — every other
    /// engine leaves it empty and no reader fires.
    pub clust_node: Vec<bool>,
    /// fdp's `HAS_CLUST_EDGE(g)` (macros.h:24-25 — the `cl_edge_t` record
    /// processClusterEdges attaches, utils.c:1057-1062): the
    /// undo-at-emit gate (output.c:403-405's
    /// `if (HAS_CLUST_EDGE(g)) undoClusterEdges(g);`).  Producer: the fdp
    /// engine.
    pub has_clust_edge: bool,
    /// fdp's `ED_compound` mark per ROOT edge (the clone keys of
    /// checkCompound's cloneEdge, utils.c:809) — the undo pass's edge set
    /// (undoClusterEdges' `if (ED_compound(e)) edgelist[i++] = e` walk).
    /// Producer: the fdp engine.
    pub clust_compound: Vec<bool>,
}

/// The `vertices` attach input ([`Layout::polygon`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PolyEmit {
    /// `poly->vertices` — `outp * sides` points, periphery-major (points).
    pub vertices: Vec<Pt>,
    /// `poly->sides`.
    pub sides: usize,
    /// `ND_width(n)` — inches.
    pub width: f64,
    /// `ND_height(n)` — inches.
    pub height: f64,
}

/// C `pointf` reduced to what the emit surface carries: a plain coordinate
/// pair, in points (C's geometry is points; the `PS2INCH` conversions happen
/// only where emit *prints* inches). Mirrors the `Pt` aliases the render
/// layer already defines (rich/spline.rs:16, rich/shape.rs:18) — one more
/// instance of the RULEBOOK §10.7 dedup item, not a new kind of duplicate.
pub type Pt = (f64, f64);

/// C `boxf` (geom.h): the lower-left and upper-right corners of a box.
pub type Boxf = (Pt, Pt);

/// C `splines` (types.h:98-102): one edge's routed spline — the `bezier`
/// list plus the spline's own bounding box.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spline {
    /// `splines->list` — one `bezier` per `pos` group.
    pub list: Vec<Bezier>,
    /// `splines->bb`.
    pub bb: Boxf,
}

/// C `bezier` (types.h:89-95): the control points plus the arrow ends.
/// TODO(port): `rich::spline::Bezier` is this same record today (T2's nop2
/// consumption converts field-for-field); when T6 flips the remaining
/// renderer plumbing the two collapse into one (the once-rule, RULEBOOK
/// §4).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bezier {
    /// `bezier.list` — the control points (4 per curve chunk).
    pub list: Vec<Pt>,
    /// `bezier.sflag` — the tail arrow type (`ARR_TYPE_*`).
    pub sflag: u32,
    /// `bezier.eflag` — the head arrow type (`ARR_TYPE_*`).
    pub eflag: u32,
    /// `bezier.sp` — the tail arrow's tip.
    pub sp: Pt,
    /// `bezier.ep` — the head arrow's tip.
    pub ep: Pt,
}

/// One cluster's emit record (the `[`Layout::clusters`] entry): `GD_bb`
/// plus `GD_label`'s placed pos and dimen, exactly what `rec_attach_bb`
/// prints per cluster (output.c:229-252).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClusterGeom {
    /// `GD_bb(clust)` (types.h:283) — printed as the cluster's `bb`.
    pub bb: Boxf,
    /// `GD_label(clust)->pos` (types.h:114) — the cluster's `lp`
    /// (output.c:240-242, gated on non-empty label text).
    pub label_pos: Option<Pt>,
    /// `GD_label(clust)->dimen` (types.h:110) — the cluster's `lwidth` =
    /// `PS2INCH(x)` and `lheight` = `PS2INCH(y)` (output.c:243-247).
    pub label_dimen: Option<Pt>,
}

/// One node's shape geometry — the emit-readable projection of the
/// `Agnodeinfo_t` shape fields (types.h:417-420) that emit reuses
/// ([`Layout::node_geom`] holds the table).
// LANDED at T2 (the T1.5-review ruling): dot's shape init
// (`dot_init_node` → `common::shape`'s `bind_shape`/`poly_init`) writes
// this projection as the first engine producer — see
// `layout::dot::dotinit::dot_init_node` for the producer anchor and the
// emit-time `ND_bb` formula. `rich`'s `NodeDims` (rich/mod.rs:1002) still
// carries its own copy of the same numbers until the renderers consume
// this table (T7a/T6; dedup, don't duplicate — design §3.2).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NodeGeom {
    /// `ND_bb(n)` (types.h:417) — the node's box (including the shape's
    /// padding), node coordinates.
    pub bb: Boxf,
    /// `ND_ht(n)` (types.h:418) — the node's height, in points.
    pub ht: f64,
    /// `ND_lw(n)` (types.h:419) — the distance from the center to the left
    /// side, in points.
    pub lw: f64,
    /// `ND_rw(n)` (types.h:420) — the distance from the center to the right
    /// side, in points.
    pub rw: f64,
}

/// The bits of [`Layout::has_labels`] — C's `GD_has_labels` value
/// (const.h:167-172).
pub mod has_labels {
    /// `EDGE_LABEL` — some edge carries a plain `label`.
    pub const EDGE_LABEL: u8 = 1 << 0;
    /// `HEAD_LABEL` — some edge carries a `headlabel`.
    pub const HEAD_LABEL: u8 = 1 << 1;
    /// `TAIL_LABEL` — some edge carries a `taillabel`.
    pub const TAIL_LABEL: u8 = 1 << 2;
    /// `GRAPH_LABEL` — the root (or a cluster) carries a `label`.
    pub const GRAPH_LABEL: u8 = 1 << 3;
    /// `NODE_XLABEL` — some node carries an `xlabel`.
    pub const NODE_XLABEL: u8 = 1 << 4;
    /// `EDGE_XLABEL` — some edge carries an `xlabel`.
    pub const EDGE_XLABEL: u8 = 1 << 5;
}

/// The identity key C uses for a named object: its string table compares the
/// text AND the HTML-like bit (`refstr_eq`, refstr.c:43-50), so `<b>` and
/// `"b"` are two entries.  The P13 projection keeps every input character at
/// or below U+00FF, so a private-use prefix cannot collide with a real name.
fn id_key(name: &str, html: bool) -> std::borrow::Cow<'_, str> {
    if html {
        std::borrow::Cow::Owned(format!("\u{E000}{name}"))
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}

impl Graph {
    /// `agopen`: a new main graph with the given descriptor.
    pub fn new(kind: GraphKind, name: &str, strict: bool) -> Self {
        Graph::new_with_html(kind, name, false, strict)
    }

    /// [`Graph::new`] for a name that came from an HTML-like token.
    pub fn new_with_html(kind: GraphKind, name: &str, name_html: bool, strict: bool) -> Self {
        Graph {
            kind,
            name: name.to_string(),
            name_html,
            strict,
            nodes: Dict::new(),
            edges: Vec::new(),
            subgraphs: Vec::new(),
            seq: 0,
            attrs: AttrLists::default(),
            edge_probe: RefCell::new(EdgeProbe::default()),
            node_table: Vec::new(),
            anon_seq: 0,
            graph_seq: 0,
            layout: Layout::default(),
            parse_events: Vec::new(),
            cmd_graph_attrs: Vec::new(),
        }
    }

    /// True for an anonymous (compiler-local) subgraph name.
    pub fn is_anonymous(&self) -> bool {
        self.name.starts_with(LOCAL_NAME_PREFIX)
    }

    /// `agget(dg, name)` on a DERIVED graph: C's `agopen` seeds the new
    /// root's dict from the proto-graph defaults, so a command-line
    /// `-Gname=value` is visible there while a `graph [name=value]` statement
    /// (which only sets the root object's own value) is not.
    pub fn proto_graph_attr(&self, name: &str) -> Option<&str> {
        self.cmd_graph_attrs
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    // -- structure ---------------------------------------------------------

    /// The graph at `path` (subgraph indices from `self`).
    ///
    /// Panics when the path does not name an existing subgraph.
    pub fn subgraph(&self, path: &[usize]) -> &Graph {
        let mut g = self;
        for i in path {
            g = g.subgraphs.get(*i).unwrap_or_else(|| {
                panic!("no subgraph at index {i} of path {path:?}");
            });
        }
        g
    }

    /// [`Graph::subgraph`] with unique access.
    pub fn subgraph_mut(&mut self, path: &[usize]) -> &mut Graph {
        let mut g = self;
        for i in path {
            g = g.subgraphs.get_mut(*i).unwrap_or_else(|| {
                panic!("no subgraph at index {i} of path {path:?}");
            });
        }
        g
    }

    /// `agsubg(parent, name, 1)`: open the named subgraph of `parent`,
    /// creating it on first use; same-named subgraphs of the same parent are
    /// the same object, an unnamed one is always new (its local `%<n>` name).
    /// Returns the subgraph's index within `parent`.
    pub fn open_subgraph(&mut self, parent: &[usize], name: Option<&str>) -> usize {
        self.open_subgraph_html(parent, name, false)
    }

    /// [`Graph::open_subgraph`] for a name spelled as an HTML-like token: the
    /// subgraph table keys on (text, is_html), like C's `g_id` over AGIDs.
    pub fn open_subgraph_html(
        &mut self,
        parent: &[usize],
        name: Option<&str>,
        name_html: bool,
    ) -> usize {
        if let Some(nm) = name
            && let Some(i) = self
                .subgraph(parent)
                .subgraphs
                .iter()
                .position(|s| s.name == nm && s.name_html == name_html)
        {
            return i;
        }
        let name = match name {
            Some(nm) => nm.to_string(),
            None => self.fresh_anon_name(),
        };
        // localsubg: the descriptor is inherited; agmakeattrs snapshots the
        // graph-kind defaults in effect at the parent into the own values,
        // html-interned when the default is (attr.c agmakeattrs)
        let snapshot = self.default_attrs_html(parent, AttrCat::Graph);
        let mut attrs = AttrLists::default();
        for (n, v, html) in snapshot {
            attrs.own.set_with_html(n, v, html);
        }
        let inherited = self.subgraph(parent);
        let kind = inherited.kind;
        let strict = inherited.strict;
        // `agnextseq(par, AGRAPH)` (graph.c:82-83): the draw happens at the
        // subgraph's creation only — re-opening a same-named subgraph of the
        // same parent returns above without one.
        self.graph_seq += 1;
        let seq = self.graph_seq;
        let parent_graph = self.subgraph_mut(parent);
        parent_graph.subgraphs.push(Graph {
            kind,
            name,
            name_html,
            strict,
            nodes: Dict::new(),
            edges: Vec::new(),
            parse_events: Vec::new(),
            subgraphs: Vec::new(),
            seq,
            attrs,
            edge_probe: RefCell::new(EdgeProbe::default()),
            node_table: Vec::new(),
            anon_seq: 0,
            graph_seq: 0,
            layout: Layout::default(),
            cmd_graph_attrs: Vec::new(),
        });
        parent_graph.subgraphs.len() - 1
    }

    // -- nodes ---------------------------------------------------------------

    /// The node record for `id`. Only the root graph carries the node table
    /// (see the module docs), so `self` must be the root.
    pub fn node(&self, id: NodeId) -> &Node {
        &self.node_table[id]
    }

    /// Unique access to a node's record; `self` must be the root graph.
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.node_table[id]
    }

    /// Every node of the graph, in creation order (`agfstnode`/`agnxtnode`
    /// walk `n_seq` in `AGSEQ` order). `self` must be the root graph.
    pub fn iter_nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.node_table.iter().enumerate()
    }

    /// The LIVE nodes in creation order — `agfstnode`'s view: the records
    /// installed in the root dict.  Identical to [`Graph::iter_nodes`] unless
    /// a node was deleted after parsing: neato's `-x` Reduce
    /// (`scan_graph_mode`, stuff.c:216-227) calls `agdelete(G->root, np)`,
    /// which frees the node in C and removes it from every dict.  The port's
    /// arena keeps the record (NodeIds must stay dense), so `iter_nodes` —
    /// and the tables sized from it — still see it, while every emit-side
    /// walk, which in C is `agfstnode`, must not.
    pub fn iter_live_nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.node_table
            .iter()
            .enumerate()
            .filter(|(_, n)| self.nodes.contains_key(&id_key(&n.name, n.html)))
    }

    /// [`Graph::iter_live_nodes`] as a mask over the arena (index =
    /// [`NodeId`]): true = `agfstnode` sees the node.
    pub fn node_live(&self) -> Vec<bool> {
        let mut live = vec![false; self.node_table.len()];
        for (id, _) in self.iter_live_nodes() {
            live[id] = true;
        }
        live
    }

    /// `agnnodes(g)` (utils.c) without the walk: `n_seq`'s count.  A node the
    /// engine created through `add_node` counts while it is live — that is
    /// what `agfstnode` sees, and dot's `realFillRanks` fillers (mincross.c:993)
    /// are created that way.
    pub fn n_nodes(&self) -> usize {
        self.node_table.len()
    }

    /// `agdelnode`'s table half for a node created through `add_node` during
    /// layout: drop the trailing records.  `realFillRanks`' fillers are
    /// created last and removed together (`removeFill`, dotinit.c:267), so
    /// truncating to the input count is exact — the engine's own node arena
    /// (`DotState::node`) keeps its slots because virtual nodes were
    /// allocated after them.
    pub fn truncate_nodes(&mut self, n: usize) {
        debug_assert!(n <= self.node_table.len());
        self.node_table.truncate(n);
    }

    /// `agdelete(G_root, n)` (graph.c's agdelnode): the node leaves EVERY
    /// dict (the root's and every subgraph's, recursively — deleting from
    /// the root closes it in each subgraph's dict) and its incident edges
    /// leave every level's edge list.  The `node_table` slot stays (the
    /// engine's side tables index by `NodeId`), so DICT-driven walks stop
    /// seeing the node while ARENA walks (`iter_nodes`, `n_nodes`) do not —
    /// C frees the record, so `agfstnode`-shaped consumers must go through
    /// [`Graph::iter_live_nodes`] / [`Graph::node_live`].
    /// W5's `-x` Reduce and the pack-path cleanup are the callers.
    pub fn delete_node_everywhere(&mut self, id: NodeId) {
        let name = self.node_table[id].name.clone();
        self.del_node_rec(&mut Vec::new(), &name, id);
    }

    fn del_node_rec(&mut self, path: &mut Vec<usize>, name: &str, id: NodeId) {
        {
            let level = self.subgraph_mut(path);
            level.nodes.remove(name);
            level
                .edges
                .retain(|e| e.tail != id && e.head != id);
            // the edge-position probe caches indices into `edges`; a
            // level's retain shifts them (the W7 fdp undo deletes nodes
            // with a warm probe — the stale index panics)
            self.edge_probe.borrow_mut().valid = false;
        }
        for i in 0..self.subgraph(path).subgraphs.len() {
            path.push(i);
            self.del_node_rec(path, name, id);
            path.pop();
        }
    }

    /// `agdelete(g, subg)` for an ENGINE-CREATED subgraph (neatoinit.c:1424):
    /// the subgraph leaves its parent's list.  The port's dict/vec shape
    /// makes this a positional removal; the attrs/labels owned by the
    /// subgraph drop with it (C's agclose-lite — the component subgraphs
    /// carry no user state).
    pub fn delete_subgraph_at(&mut self, path: &[usize]) {
        debug_assert!(!path.is_empty(), "the root is not deletable");
        let (parent, last) = path.split_at(path.len() - 1);
        self.subgraph_mut(parent).subgraphs.remove(last[0]);
    }

    /// The nodes installed in the graph at `path`, in creation order.
    pub fn iter_local_nodes(&self, path: &[usize]) -> impl Iterator<Item = (NodeId, &Node)> + '_ {
        let scope = self.subgraph(path);
        self.node_table
            .iter()
            .enumerate()
            .filter(move |(_, n)| scope.nodes.contains_key(&id_key(&n.name, n.html)))
    }

    /// The `Graph::nodes` key of node `id` (see [`id_key`]): its own name,
    /// prefixed when the id was spelled as an HTML-like token.  Every
    /// membership probe must go through this instead of comparing `name`.
    pub fn node_key(&self, id: NodeId) -> std::borrow::Cow<'_, str> {
        let n = &self.node_table[id];
        id_key(&n.name, n.html)
    }

    /// `agsubnode(g, n, 1)` for a node already in the table: install its
    /// image into the graph at `path` under [`Graph::node_key`].
    pub fn install_node(&mut self, path: &[usize], id: NodeId) {
        let key = self.node_key(id).into_owned();
        self.subgraph_mut(path).nodes.insert(&key, id);
    }

    /// `agsubnode(g, n, 1)`: find `name` in the graph at `path`, then in each
    /// ancestor (先本层后父层); a node found higher up is installed into every
    /// graph in between, so the returned node belongs to the target too.
    /// Lookups probe the cdt tables the way `dtsearch` does — with
    /// move-to-front — so the enumeration order of `nodes` follows C.
    pub fn lookup_node(&mut self, path: &[usize], name: &str) -> Option<NodeId> {
        self.lookup_node_html(path, name, false)
    }

    /// [`Graph::lookup_node`] for an HTML-like spelling; see [`id_key`].
    pub fn lookup_node_html(&mut self, path: &[usize], name: &str, html: bool) -> Option<NodeId> {
        let key = id_key(name, html);
        if let Some(id) = self.subgraph_mut(path).nodes.get_mtf(&key) {
            return Some(*id);
        }
        // the nearest ancestor that has the node owns it
        for depth in (0..path.len()).rev() {
            if let Some(id) = self.subgraph_mut(&path[..depth]).nodes.get_mtf(&key) {
                let id = *id;
                // install the image at every level between the owner and the
                // target (both exclusive of the owner, which already has it)
                for d in (depth + 1..=path.len()).rev() {
                    self.subgraph_mut(&path[..d]).nodes.insert(&key, id);
                }
                return Some(id);
            }
        }
        None
    }

    /// `agnode(g, name, 1)`: find the node here (or install the image of one
    /// that an ancestor has), or create it — appending to the root's node
    /// table and installing it into every graph up to the root
    /// (`installnodetoroot`). Its own attributes start as a snapshot of the
    /// node-kind defaults in effect at `path` (`agmakeattrs`).
    pub fn add_node(&mut self, path: &[usize], name: &str) -> NodeId {
        self.add_node_html(path, name, false)
    }

    /// [`Graph::add_node`] for a name spelled as an HTML-like token; see
    /// [`id_key`] for why that is a different node from the plain spelling.
    pub fn add_node_html(&mut self, path: &[usize], name: &str, html: bool) -> NodeId {
        if let Some(id) = self.lookup_node_html(path, name, html) {
            return id;
        }
        let key = id_key(name, html);
        let mut node = Node {
            name: name.to_string(),
            html,
            attrs: AttrList::default(),
        };
        for (n, v, html) in self.default_attrs_html(path, AttrCat::Node) {
            node.attrs.set_with_html(n, v, html);
        }
        let id = self.node_table.len();
        self.node_table.push(node);
        for depth in (0..=path.len()).rev() {
            self.subgraph_mut(&path[..depth]).nodes.insert(&key, id);
        }
        id
    }

    // -- edges ---------------------------------------------------------------

    /// `agfindedge_by_key`: the index of the edge joining `tail` to `head` in
    /// the graph at `path`. `key` is the edge's name; `None` is the wildcard
    /// probe (`AGTYPE == 0`), matching any key.
    pub fn find_edge(
        &self,
        path: &[usize],
        tail: NodeId,
        head: NodeId,
        key: Option<&str>,
    ) -> Option<usize> {
        self.subgraph(path).edge_position(tail, head, key)
    }

    fn edge_position(&self, tail: NodeId, head: NodeId, key: Option<&str>) -> Option<usize> {
        // T9-C F4: the dict probe (`agfindedge_by_key`, edge.c:126-140).
        // Same answer as the linear scan this replaces — the first `edges`
        // position matching the pair (and the key, unless this is the
        // wildcard probe) — because a pair's positions ascend in the index
        // (see [`EdgeProbe`]).
        let mut kbuf = [0u8; 44];
        let k = edge_pair_key_into(&mut kbuf, tail, head);
        let mut probe = self.edge_probe.borrow_mut();
        if !probe.valid {
            probe.by_pair = Dict::new();
            let mut pkbuf = [0u8; 44];
            for (i, e) in self.edges.iter().enumerate() {
                let pk = edge_pair_key_into(&mut pkbuf, e.tail, e.head);
                match probe.by_pair.get_mtf(&pk) {
                    Some(g) => g.push(i as u32),
                    None => {
                        probe.by_pair.insert(&pk, vec![i as u32]);
                    }
                }
            }
            probe.valid = true;
        }
        let group = probe.by_pair.get(&k)?;
        match key {
            Some(key) => group
                .iter()
                .find(|&&p| self.edges[p as usize].key == key)
                .map(|&p| p as usize),
            None => group.first().map(|&p| p as usize),
        }
    }

    /// Append to `edges`, keeping the probe index current when it is valid
    /// (`installedge`'s dtinsert).  Every `edges` append MUST go through
    /// here; a direct push would leave a stale index serving positions.
    pub fn push_edge(&mut self, edge: Edge) {
        self.edges.push(edge);
        let pos = self.edges.len() - 1;
        let (tail, head) = (self.edges[pos].tail, self.edges[pos].head);
        let mut probe = self.edge_probe.borrow_mut();
        if !probe.valid {
            return; // the next probe rebuilds from `edges` and sees this one
        }
        let mut kbuf = [0u8; 44];
        let k = edge_pair_key_into(&mut kbuf, tail, head);
        match probe.by_pair.get_mtf(&k) {
            Some(g) => g.push(pos as u32),
            None => {
                probe.by_pair.insert(&k, vec![pos as u32]);
            }
        }
    }

    /// Drop from `edges` every edge `f` declines (`agdelnode`'s image
    /// removal, `agsubedge`'s counterpart).  Positions shift, so the probe
    /// index is invalidated; the next probe rebuilds it.  Every `edges`
    /// removal MUST go through here.
    pub fn retain_edges(&mut self, mut f: impl FnMut(&Edge) -> bool) {
        self.edges.retain(|e| f(e));
        let mut probe = self.edge_probe.borrow_mut();
        probe.valid = false;
        probe.by_pair = Dict::new();
    }

    /// `agedge(g, tail, head, key, 1)`: find the edge, install the image of
    /// one an ancestor has (`subedge`), or create it — refusing in a strict
    /// graph when any `tail → head` edge exists (`ok_to_make_edge`). A new
    /// edge is installed into every graph up to the root (`installedge`) and
    /// starts as a snapshot of the edge-kind defaults in effect at `path`.
    /// Returns the edge's index in the target graph's `edges`.
    pub fn add_edge(
        &mut self,
        path: &[usize],
        tail: NodeId,
        head: NodeId,
        key: Option<&str>,
    ) -> EdgeSlot {
        let strict = self.strict;
        let undirected = matches!(self.kind, GraphKind::Graph);

        // agedge(): probe for a pre-existing edge when the key is known, and
        // for a keyless statement in a strict graph (wildcard probe)
        if key.is_some() || strict {
            if let Some(i) = self.find_edge(path, tail, head, key) {
                return EdgeSlot::Existing(i);
            }
            if undirected && let Some(i) = self.find_edge(path, head, tail, key) {
                return EdgeSlot::Existing(i);
            }
            // cflag: an edge the root already has is installed here
            if let Some(i) = self.find_edge(&[], tail, head, key) {
                let edge = self.edges[i].clone();
                return EdgeSlot::Existing(self.install_edge_up(path, edge));
            }
            if undirected && let Some(i) = self.find_edge(&[], head, tail, key) {
                let edge = self.edges[i].clone();
                return EdgeSlot::Existing(self.install_edge_up(path, edge));
            }
        }

        // ok_to_make_edge(): protect against multi-edges in strict graphs
        if strict && self.find_edge(path, tail, head, None).is_some() {
            return EdgeSlot::Refused;
        }

        // newedge(): an anonymous edge gets its own identity, a named edge
        // shares the identity of its name
        let key_owned = match key {
            Some(k) => k.to_string(),
            None => self.fresh_anon_name(),
        };
        let mut edge = Edge {
            tail,
            head,
            key: key_owned,
            attrs: AttrList::default(),
        };
        for (n, v, html) in self.default_attrs_html(path, AttrCat::Edge) {
            edge.attrs.set_with_html(n, v, html);
        }
        EdgeSlot::New(self.install_edge_up(path, edge))
    }

    /// `installedge()`: insert `edge` at every level from the creating graph
    /// up to the root, stopping at the first level that already holds it.
    /// Takes ownership: the creating level's image is the caller's fresh
    /// record moved in (C installs the same `Agedgepair_t` at every level;
    /// each level's `edges` Vec owns its image, so the ancestors still get a
    /// clone).  Returns the index of the edge in the deepest level.
    fn install_edge_up(&mut self, path: &[usize], edge: Edge) -> usize {
        let depth = path.len();
        let (tail, head, key) = (edge.tail, edge.head, edge.key.clone());
        // the creating level (deepest) probes first and takes the record
        let g = self.subgraph_mut(path);
        if let Some(i) = g.edge_position(tail, head, Some(&key)) {
            return i;
        }
        g.push_edge(edge);
        let installed = self.subgraph(path).edges.len() - 1;
        for d in (0..depth).rev() {
            let image = self.subgraph(path).edges[installed].clone();
            let g = self.subgraph_mut(&path[..d]);
            if g.edge_position(tail, head, Some(&key)).is_some() {
                break;
            }
            g.push_edge(image);
        }
        self.subgraph(path)
            .edge_position(tail, head, Some(&key))
            .expect("edge was just installed at the target graph")
    }

    // -- attributes ----------------------------------------------------------

    /// `setattr`/`agattr_text(g, kind, name, value)`: declare or update the
    /// `cat`-kind default at the graph at `path`. A name unknown anywhere on
    /// the path to the root becomes a root-level declaration whose default is
    /// pushed into every existing object (`addattr`); a name declared higher
    /// up gets a local shadow; for [`AttrCat::Graph`] the graph's own value
    /// follows (`setattr` tail call). `html` is the HTML-like bit of `val`
    /// (`agattr_html`/`agxset_html` keep it on the stored string).
    pub fn set_attr(&mut self, path: &[usize], cat: AttrCat, name: &str, val: &str) {
        self.set_attr_html(path, cat, name, val, false);
    }

    /// [`Self::set_attr`] for an HTML-like value. Returns whether C's
    /// `setattr` took its *update old local definition* branch (attr.c:263)
    /// — the branch whose `g != root && streq(name, "layout")` arm draws the
    /// subgraph warning the parser reproduces.
    pub fn set_attr_html(
        &mut self,
        path: &[usize],
        cat: AttrCat,
        name: &str,
        val: &str,
        html: bool,
    ) -> bool {
        self.set_attr_inner(path, cat, name, val, html, true)
    }

    /// `agxset(g, sym, val)` for a graph object (attr.c:497-521): the graph's
    /// data value moves AND the graph's dict entry updates in place — a local
    /// dict sym is updated or inserted, but unlike `setattr` (attr.c:266-271)
    /// agxset_ never calls `unviewsubgraphsattr`, so no child dict is pinned.
    /// The `print` bit is untouched (the attach pass's writes must not turn
    /// `write_dict`'s empty-unprinted skip into a print).
    pub fn xset_attr(&mut self, path: &[usize], cat: AttrCat, name: &str, val: &str) {
        // the object's own value (attr.c:503-505)
        self.subgraph_mut(path).attrs.own.set_with_html(name, val, false);
        if matches!(cat, AttrCat::Graph) {
            // also update dict default (attr.c:507-521) — in place, insert
            // when missing, never pinning children
            let dict = &mut self.subgraph_mut(path).attrs.graph;
            match dict.def_mut(name) {
                Some(d) => d.defval = val.to_string(),
                None => dict.set_with_html(name, val, false),
            }
        }
        // node/edge objects carry no dict of their own here (their own
        // values ARE the data); the attach pass only xsets graph objects
        let _ = cat;
    }

    /// `agattr_text(g, kind, name, "")` as grammar.y's `bindattrs` issues it
    /// (grammar.y:309-317): a declare-with-empty-default, which — unlike
    /// `attrstmt` — never sets `print`. The name must not be visible on the
    /// path to the root yet (bindattrs searches first).
    pub fn declare_attr(&mut self, path: &[usize], cat: AttrCat, name: &str) {
        if self.attr_def(path, cat, name).is_some() {
            return;
        }
        self.set_attr_inner(path, cat, name, "", false, false);
    }

    /// The body of C `setattr` (attr.c:257-309), with its `agxset_` tail
    /// (attr.c:306 + 497-524). `mark_print` mirrors grammar.y's
    /// `if (S->g == G) sym->print = true`, which only `attrstmt` reaches.
    /// Returns whether the *update old local definition* branch ran — the
    /// branch whose `g != root && streq(name, "layout")` arm prints
    /// `layout attribute is invalid except on the root graph` (attr.c:265-267).
    fn set_attr_inner(
        &mut self,
        path: &[usize],
        cat: AttrCat,
        name: &str,
        val: &str,
        html: bool,
        mark_print: bool,
    ) -> bool {
        let at_root = path.is_empty();
        let mut update_local = false;
        if self.subgraph(path).attrs.table(cat).def(name).is_some() {
            update_local = true;
            // update old local definition: unviewsubgraphsattr() pins each
            // direct subgraph without its own definition to its current own
            // value (with that value's html bit), so the new default does not
            // reach it (attr.c:230-248)
            self.subgraph_mut(path)
                .attrs
                .table_mut(cat)
                .set_with_html(name, val, html);
            if matches!(cat, AttrCat::Graph) {
                let n_subs = self.subgraph(path).subgraphs.len();
                for i in 0..n_subs {
                    let mut child = path.to_vec();
                    child.push(i);
                    let pinned = self
                        .attr(&child, AttrCat::Graph, name)
                        .unwrap_or_default()
                        .to_string();
                    let pinned_html = self.subgraph(&child).attrs.own.is_html(name);
                    let c = self.subgraph_mut(&child);
                    if c.attrs.graph.def(name).is_none() {
                        c.attrs.graph.set_with_html(name, &pinned, pinned_html);
                    }
                }
            }
        } else if self.attr_def(path, cat, name).is_some() {
            // new local definition shadowing the inherited one
            self.subgraph_mut(path)
                .attrs
                .table_mut(cat)
                .set_with_html(name, val, html);
        } else {
            // new global definition: lives in the root's table, and every
            // existing object receives the default (addattr)
            self.attrs.table_mut(cat).set_with_html(name, val, html);
            match cat {
                AttrCat::Graph => {
                    for sub in self.all_graph_paths() {
                        self.subgraph_mut(&sub)
                            .attrs
                            .own
                            .set_with_html(name, val, html);
                    }
                }
                AttrCat::Node => {
                    for i in 0..self.node_table.len() {
                        self.node_table[i].attrs.set_with_html(name, val, html);
                    }
                }
                AttrCat::Edge => {
                    for sub in self.all_graph_paths() {
                        for i in 0..self.subgraph(&sub).edges.len() {
                            self.subgraph_mut(&sub).edges[i]
                                .attrs
                                .set_with_html(name, val, html);
                        }
                    }
                }
            }
            // setattr's tail agxset_ (attr.c:306, 507-521) also updates the
            // graph's dict default; for a subgraph with no local entry that
            // *inserts* one carrying the new value — which is what makes the
            // next assignment at this subgraph an update-local (and with it
            // unviewsubgraphsattr's pinning) reachable from a parse.
            if matches!(cat, AttrCat::Graph) && !path.is_empty() {
                self.subgraph_mut(path)
                    .attrs
                    .graph
                    .set_with_html(name, val, html);
            }
        }
        if matches!(cat, AttrCat::Graph) {
            self.subgraph_mut(path)
                .attrs
                .own
                .set_with_html(name, val, html);
        }
        // attrstmt(): only declarations made at the root are printed as
        // defaults by the canonical writer
        if mark_print && at_root {
            self.attrs.table_mut(cat).mark_print(name, true);
        }
        update_local
    }

    /// `getattr`: the declared default of `cat`-kind `name` for the graph at
    /// `path`, local definitions shadowing ancestors (the `dtview` chain).
    pub fn attr_def(&self, path: &[usize], cat: AttrCat, name: &str) -> Option<&AttrDef> {
        for depth in (0..=path.len()).rev() {
            if let Some(d) = self.subgraph(&path[..depth]).attrs.table(cat).def(name) {
                return Some(d);
            }
        }
        None
    }

    /// The merged default table for `cat` at `path` — locals shadowing
    /// ancestors, in name order (what the writer iterates).
    pub fn default_attrs(&self, path: &[usize], cat: AttrCat) -> Vec<(&str, &str)> {
        self.default_attrs_html(path, cat)
            .into_iter()
            .map(|(n, v, _)| (n, v))
            .collect()
    }

    /// [`Self::default_attrs`] keeping each entry's html bit: C seeds an
    /// object's own value with `agstrdup_html` when the winning default is
    /// html (attr.c `agmakeattrs`/`addattr`), so the bit must travel with the
    /// snapshot.
    fn default_attrs_html(&self, path: &[usize], cat: AttrCat) -> Vec<(&str, &str, bool)> {
        let mut merged: Vec<(&str, &str, bool)> = Vec::new();
        for depth in 0..=path.len() {
            for d in self.subgraph(&path[..depth]).attrs.table(cat).iter() {
                match merged.iter_mut().find(|(n, _, _)| *n == d.name.as_str()) {
                    Some(slot) => {
                        slot.1 = d.defval.as_str();
                        slot.2 = d.html;
                    }
                    None => merged.push((d.name.as_str(), d.defval.as_str(), d.html)),
                }
            }
        }
        merged.sort_by(|a, b| a.0.cmp(b.0));
        merged
    }

    /// `agget(g, name)` for the graph at `path`: its own value — which the
    /// snapshot keeps in step with the defaults — falling back to the
    /// effective default. `None` when the name is undeclared.
    pub fn attr(&self, path: &[usize], cat: AttrCat, name: &str) -> Option<&str> {
        match cat {
            AttrCat::Graph => {
                if let Some(v) = self.subgraph(path).attrs.own.get(name) {
                    return Some(v);
                }
                self.attr_def(path, cat, name).map(|d| d.defval.as_str())
            }
            AttrCat::Node | AttrCat::Edge => {
                self.attr_def(path, cat, name).map(|d| d.defval.as_str())
            }
        }
    }

    /// `agcopyattr(old, new)`'s GRAPH half (attr.c:213-232): copy every
    /// value in `from`'s OWN dict onto `to`, keeping the HTML bit — C's
    /// `agxset(newobj, sym, agxget(oldobj, sym))` per `agfstattr` entry.
    /// `cccomps`' `projectG` (ccomps.c:378-380) is the live caller: a
    /// projected cluster takes the original cluster's own attributes.  The
    /// target keeps its own snapshot (`agsubg`'s `agmakeattrs`, model.rs
    /// `open_subgraph`) for every name the source does not carry.
    pub fn copy_own_attrs(&mut self, from: &[usize], to: &[usize]) {
        let defs: Vec<(String, String, bool)> = self
            .subgraph(from)
            .attrs
            .own
            .iter()
            .map(|d| (d.name.clone(), d.defval.clone(), d.html))
            .collect();
        let target = self.subgraph_mut(to);
        for (name, val, html) in defs {
            if html {
                target.attrs.own.set_html(&name, &val);
            } else {
                target.attrs.own.set(&name, &val);
            }
        }
    }

    /// `agget(n, name)`: the node's own value (seeded from the defaults in
    /// effect when it was created). `None` when the name is undeclared.
    pub fn node_attr(&self, id: NodeId, name: &str) -> Option<&str> {
        self.node_table[id].attrs.get(name)
    }

    /// `agset(n, name, value)`: set a node's own value; fails on an
    /// undeclared name, like `agset`.
    pub fn set_node_attr(&mut self, id: NodeId, name: &str, val: &str) -> bool {
        self.set_node_attr_html(id, name, val, false)
    }

    /// [`Graph::set_node_attr`] for an HTML-like value (`agxset_html`).
    pub fn set_node_attr_html(&mut self, id: NodeId, name: &str, val: &str, html: bool) -> bool {
        if self.attrs.node.def(name).is_none() {
            return false;
        }
        let node = &mut self.node_table[id];
        if html {
            node.attrs.set_html(name, val);
        } else {
            node.attrs.set(name, val);
        }
        true
    }

    /// `agget(e, name)`: the value on the edge image at `edges[idx]` of the
    /// graph at `path` (all images of an edge are kept in sync).
    pub fn edge_attr(&self, path: &[usize], idx: usize, name: &str) -> Option<&str> {
        self.subgraph(path).edges[idx].attrs.get(name)
    }

    /// `agset(e, name, value)`: set the value on the edge object. C keeps one
    /// shared `Agedgepair_t` no matter how many graphs install it, and
    /// installation is not limited to one ancestor chain (a root-probe reuse
    /// puts the same edge in sibling subgraphs), so every graph's image whose
    /// identity matches receives the write. Fails on an undeclared name, like
    /// `agset`.
    pub fn set_edge_attr(&mut self, path: &[usize], idx: usize, name: &str, val: &str) -> bool {
        self.set_edge_attr_html(path, idx, name, val, false)
    }

    /// [`Graph::set_edge_attr`] for an HTML-like value (`agxset_html`).
    pub fn set_edge_attr_html(
        &mut self,
        path: &[usize],
        idx: usize,
        name: &str,
        val: &str,
        html: bool,
    ) -> bool {
        if self.attrs.edge.def(name).is_none() {
            return false;
        }
        let (tail, head, key) = {
            let e = &self.subgraph(path).edges[idx];
            (e.tail, e.head, e.key.clone())
        };
        // T9-C F4: `rec_apply`'s preorder walk in place — `all_graph_paths`
        // allocated every path Vec per attribute statement (the walk order
        // and the written set are the same; the writes are independent
        // per-image stores, so no order is observable).
        self.set_edge_attr_rec(tail, head, &key, name, val, html);
        true
    }

    /// [`Self::set_edge_attr_html`]'s identity walk: this graph, then every
    /// descendant in creation order (`rec_apply`'s preorder).
    fn set_edge_attr_rec(
        &mut self,
        tail: NodeId,
        head: NodeId,
        key: &str,
        name: &str,
        val: &str,
        html: bool,
    ) {
        if let Some(i) = self.edge_position(tail, head, Some(key)) {
            if html {
                self.edges[i].attrs.set_html(name, val);
            } else {
                self.edges[i].attrs.set(name, val);
            }
        }
        for i in 0..self.subgraphs.len() {
            self.subgraphs[i].set_edge_attr_rec(tail, head, key, name, val, html);
        }
    }

    // -- internals -----------------------------------------------------------

    /// Direct-API fallback only (dot never reaches this — the parser names
    /// every anonymous object through `fresh_identity`, id.c's odd-stride
    /// imap counter): `%1`, `%2`, ...
    fn fresh_anon_name(&mut self) -> String {
        self.anon_seq += 1;
        format!("{LOCAL_NAME_PREFIX}{}", self.anon_seq)
    }

    /// Preorder list of every graph path (root first) — `rec_apply`'s walk.
    pub fn all_graph_paths(&self) -> Vec<Vec<usize>> {
        fn walk(g: &Graph, prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            out.push(prefix.clone());
            for (i, s) in g.subgraphs.iter().enumerate() {
                prefix.push(i);
                walk(s, prefix, out);
                prefix.pop();
            }
        }
        let mut out = Vec::new();
        walk(self, &mut Vec::new(), &mut out);
        out
    }
}
