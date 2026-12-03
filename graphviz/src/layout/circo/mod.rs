//! The circo layout engine (M2 W6) — `lib/circogen` behind the P25
//! [`LayoutEngine`] trait: `circularinit.c` (280 lines) here, the block-cut
//! tree (`blocktree.c`, 214) in [`blocktree`], the block layout
//! (`blockpath.c`, 643) in [`blockpath`], the ring positioning
//! (`circpos.c`, 426) in [`circpos`], and the multi-CC pack adapter in
//! [`pack`].  Biconnected components go on circles; the block-cut tree is
//! positioned recursively, children about the parent block.
//!
//! Pipeline (circularinit.c:227-236): the empty guard BEFORE init
//! (`if (agnnodes(g) == 0) return;` :229 — the run's only effect is the
//! shared pre-stage, so empty `-Tcanon` prints the `node [label="\N"]`
//! default alone; the twopi twin), `circo_init_graph` (setEdgeType,
//! Ndim = 2, the node/edge init), `circoLayout` (:191-225 — the derived
//! strict-undirected graph `circomps` builds, the single/multi component
//! dispatch with its LOAD-BEARING asymmetry: single-CC copies positions
//! and adjusts the ORIGINALS, multi-CC adjusts the DERIVED components,
//! packs them inside the derived graph, and only then copies positions),
//! `spline_edges` (:234) and `dotneato_postprocess` (:235).
//!
//! THE DERIVED GRAPH (`circomps`, circularinit.c:95-158): a strict
//! undirected loop-free clone named "derived" — one derived node per
//! original (creation order preserved; `makeDerivedNode` copies the
//! init-fitted `ND_lw/ND_rw/ND_ht` for adjust/pack), one derived edge per
//! original-edge CLASS (self-loops gated out; the two-node-pair collapse
//! keeps the FIRST-SEEN direction — `agedge`'s undirected probe, edge.c
//! :273-275).  The port models it with plain vectors: node index ==
//! original `NodeId` (pass 1 creates in creation order, nothing pre-set),
//! edge list in creation order (`agedge`'s `AGSEQ`), component order =
//! ccomps discovery, member walks = creation order (the C subgraph dicts
//! sort by `AGSEQ`).  Never canon-visible; closed at cleanup (memory only).
//!
//! THE MULTI-CC ADJUST IS A PROVABLE NO-OP (circularinit.c:213 →
//! adjust.c:999-1002): `adjustNodes(sg)` reads `agget(sg, "overlap")` on
//! the DERIVED component, and `dg` was `agopen`ed fresh — no attribute is
//! ever declared on it (grep over lib/circogen: nothing writes graph attrs
//! of dg) — so the mode resolves `AM_NONE` and `removeOverlapWith` returns
//! after the attr-free `normalize`/`simpleScale` probes (both read NULL
//! attrs → no-ops).  Probed `-Kcirco -v`: `overlap: none` once per
//! component.  The engine-own diagnostics inventory is EMPTY (spec
//! `DiagnosticsInventory`); the Verbose traces are the unported channel.
//!
//! `gvc::CircoEngine` — the plugin object — stays in `gvc.rs` and calls
//! [`circo_layout`] across the module boundary (the twopi precedent).

pub(crate) mod blockpath;
pub(crate) mod blocktree;
pub(crate) mod circpos;
pub(crate) mod pack;

use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::strconv;
use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
use crate::layout::neato::postproc::{self as neato_post};
use crate::layout::twopi::init::{self as neato_init, Tables};
use crate::layout::twopi::{attach_rows, build_post_state, root_graph_label};
use crate::layout::{LayoutCtx, LayoutFailure};


/// `MINDIST` (circular.c:18).
const MINDIST: f64 = 1.0;

/// A derived node — `cdata` (circular.h:41-68) plus the copied size triple
/// and the `ND_pos` pair the math runs on.  The index IS the original
/// `NodeId` (pass 1 creates one derived node per original in creation
/// order; `DNODE(v)` starts unset for all, so nothing is skipped).
pub(crate) struct DNode {
    /// `ORIGN(n)` — the original node (identity here).
    pub orig: NodeId,
    /// `ND_pos(n)[0..2]` — inches, like every neato-family position.
    pub pos: (f64, f64),
    /// the copied `ND_lw/ND_rw/ND_ht` (points; makeDerivedNode
    /// circularinit.c:79-81 — needed by adjustNodes and packSubgraphs).
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    /// `FLAGS(n)` — the ONSTACK bit is the dead flag (circular.h:99, zero
    /// users); the port declares it for surface parity and never sets it.
    pub flags: u8,
    /// `VAL(n)`/`LOWVAL(n)` — the block dfs discovery numbers
    /// (blocktree.c:61).
    pub val: i32,
    pub low_val: i32,
    /// `PARENT(n)` — dfs-tree parent (blocktree.c:73).
    pub parent: Option<u32>,
    /// `TPARENT(n)` — spanning-tree parent (blockpath.c:335).
    pub tparent: Option<u32>,
    /// `LEAFONE/LEAFTWO(n)` — longest-path scratch (blockpath.c:241-253).
    pub leaf_one: Option<u32>,
    pub leaf_two: Option<u32>,
    pub dist_one: i32,
    pub dist_two: i32,
    /// `POSITION(n)` — circle index (blockpath.c:608).
    pub position: i32,
    /// `PSI(n)` — children offset angle (circpos.c:291).
    pub psi: f64,
    /// `BLOCK(n)` — the block holding this node; every node lands in
    /// EXACTLY one (spec invariant `EveryNodeExactlyOneBlock`).
    pub block: Option<u32>,
}

impl DNode {
    pub(crate) fn new(orig: NodeId, lw: f64, rw: f64, ht: f64) -> Self {
        DNode {
            orig,
            pos: (0.0, 0.0),
            lw,
            rw,
            ht,
            flags: 0,
            val: 0,
            low_val: 0,
            parent: None,
            tparent: None,
            leaf_one: None,
            leaf_two: None,
            dist_one: 0,
            dist_two: 0,
            position: 0,
            psi: 0.0,
            block: None,
        }
    }
}

/// VISITED_F (circular.h:98).
pub(crate) const VISITED_F: u8 = 1 << 0;
/// ONSTACK_F (circular.h:99) — DEAD, never set by any code path.
#[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
pub(crate) const ONSTACK_F: u8 = 1 << 2;
/// PARENT_F (circular.h:100, `ISPARENT`).
pub(crate) const PARENT_F: u8 = 1 << 3;
/// PATH_F (circular.h:101, `ONPATH`).
pub(crate) const PATH_F: u8 = 1 << 4;
/// NEIGHBOR_F (circular.h:102).
pub(crate) const NEIGHBOR_F: u8 = 1 << 5;

/// A derived edge — the strict-undirected class representative.  `tail`
/// is the FIRST-SEEN direction (`agedge`'s undirected probe keeps the
/// existing edge's declaration, edge.c:273-275); `order` is the shared
/// `edata` scratch (the in/out images mirror one record — rec.c:29-38
/// `set_data`, so `EDGEORDER` is per undirected edge).
pub(crate) struct DEdge {
    pub tail: u32,
    pub head: u32,
    /// `EDGEORDER(e)` — ±1 sign in the block dfs (blocktree.c:66/:69),
    /// the 0-based crossing counter in the block layout (blockpath.c
    /// :396/:422).
    pub order: i32,
}

/// The derived graph of circo (circularinit.c:95-158) — nodes and edges in
/// creation order, plus the per-node `fst_edge` adjacency the walks use.
pub(crate) struct Derived {
    pub nodes: Vec<DNode>,
    pub edges: Vec<DEdge>,
}

/// `agedge(dg, t, h, NULL, 1)` (circularinit.c:120): the undirected
/// find-both-ways probe, then create.  Self-loops never reach here
/// (`dt != dh` gates them).
fn dedge_find_or_create(dg: &mut Derived, pair: &mut std::collections::HashMap<(u32, u32), u32>, t: u32, h: u32) -> u32 {
    if let Some(&e) = pair.get(&(t, h)) {
        return e;
    }
    if let Some(&e) = pair.get(&(h, t)) {
        return e;
    }
    let e = dg.edges.len() as u32;
    dg.edges.push(DEdge {
        tail: t,
        head: h,
        order: 0,
    });
    pair.insert((t, h), e);
    e
}

/// One connected component of the derived graph (`ccs[i]`): the members in
/// creation order (the C subgraph's `agfstnode` walk — the dicts sort by
/// global `AGSEQ`) and the induced derived-edge set.  The C induce
/// (circularinit.c:129-147) fills the subgraph by mapping each member's
/// original out-edges through `DNODE`; the RESULT is exactly the derived
/// edges with both endpoints in the component (pass 2 already created one
/// derived edge per original-edge class, and an edge's endpoints are in
/// the same component by construction), so the port derives the set
/// directly.
pub(crate) struct DComponent {
    /// creation order — every `agfstnode(sg)` walk.
    pub members: Vec<u32>,
    /// the induced derived-edge ids (unordered set; the walks build sorted
    /// per-node adjacency from it).
    pub edges: Vec<u32>,
}

/// The sorted per-node adjacency view of one component — `agfstout`/
/// `agfstin`/`agfstedge` over the component's dicts.  `agedgeseqcmpf`
/// (edge.c:388-402) orders each dict by `(AGSEQ(other endpoint),
/// AGSEQ(edge))`; here both are the index in the creation vectors, and
/// `agfstedge` = the out walk then the in walk (edge.c:89-115, the in
/// side's loop-skip never fires — the derived graph has no self-loops).
pub(crate) struct CompView {
    /// members in creation order (the `agfstnode` walk).
    pub members: Vec<u32>,
    /// `out[dn]` — `(edge, head)` sorted by `(head, edge)`.
    pub out: Vec<Vec<(u32, u32)>>,
    /// `in[dn]` — `(edge, tail)` sorted by `(tail, edge)`.
    pub inn: Vec<Vec<(u32, u32)>>,
}

impl CompView {
    /// Build from the component's members + derived edges.
    pub(crate) fn new(members: Vec<u32>, dg: &Derived, comp_edges: &[u32]) -> Self {
        let n = dg.nodes.len();
        let mut out: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
        let mut inn: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
        for &e in comp_edges {
            let de = &dg.edges[e as usize];
            out[de.tail as usize].push((e, de.head));
            inn[de.head as usize].push((e, de.tail));
        }
        for l in out.iter_mut() {
            l.sort_unstable_by_key(|&(e, other)| (other, e));
        }
        for l in inn.iter_mut() {
            l.sort_unstable_by_key(|&(e, other)| (other, e));
        }
        CompView {
            members,
            out,
            inn,
        }
    }

    /// `agfstout(g, n)`/`agnxtout` — the declared-tail edges, dict order.
    pub(crate) fn out_of(&self, n: u32) -> &[(u32, u32)] {
        &self.out[n as usize]
    }

    /// `agfstedge(g, n)`/`agnxtedge` (edge.c:89-115): the out-edges first,
    /// then the in-edges; loops-as-in-edges cannot arise here.
    pub(crate) fn fst_edge(&self, n: u32) -> Vec<(u32, u32)> {
        self.out[n as usize]
            .iter()
            .copied()
            .chain(self.inn[n as usize].iter().copied())
            .collect()
    }
}

/// `circo_layout` (circularinit.c:227-236) — the engine entry behind
/// [`LayoutEngine`].
pub fn circo_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // graph_init's Concentrate slice (input.c:700-701) — the post pass's
    // `lost %s %s edge` gate; set before the engine like the rest of
    // graph_init (the twopi twin).
    ctx.concentrate =
        crate::common::map_bool(g.attr(&[], AttrCat::Graph, "concentrate").unwrap_or(""));
    // graph_init's do_graph_label slice (input.c:709, :830-905) — C runs it
    // BEFORE the engine, so even the early-return graph carries the root
    // label record.
    let (root_label, mut label_sink) = root_graph_label(g);
    for (level, text) in label_sink.drain(..) {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }

    // circularinit.c:229 — the empty guard BEFORE init: no setEdgeType, no
    // Ndim write, no node/edge init, no derived graph, no post pass.
    if g.iter_nodes().next().is_none() {
        g.layout.has_labels |= root_label.has_labels_bit;
        if let Some(l) = &root_label.label {
            g.layout.root_label_pos = Some(l.pos);
            g.layout.root_label_dimen = Some(l.dimen);
        }
        return Ok(());
    }

    // ---- circo_init_graph (circularinit.c:58-64) ----
    // :60 — setEdgeType(g, EDGETYPE_LINE) (utils.c:1423-1437)
    let edge_type =
        crate::layout::neato::state::set_edge_type(g, crate::common::spline::EDGETYPE_LINE);
    // :62 — `Ndim = GD_ndim(agroot(g)) = 2` ("The algorithm only makes
    // sense in 2D"); the late_int "dim" alternative is COMMENTED OUT (:61).
    g.layout.ndim = 2;
    // :63 — circular_init_node_edge (circularinit.c:37-55): the twin of
    // twopi_init_node_edge (twopiinit.c:34-53) — ONE transcription
    // (twopi/init.rs, the AD-4 law): `neato_init_node` per node, then
    // `circular_init_edge` = agbindrec + common_init_edge + the inert
    // `ED_factor` store per edge in the per-tail walk.
    let mut diag = std::mem::take(&mut ctx.diagnostics);
    let (mut rows, port_warnings) = neato_init::twopi_init_node_edge(g, &mut diag)?;
    for text in port_warnings {
        // C prints at raise time (chkPort inside common_init_edge)
        crate::common::warn_stderr(&format!("{text}\n"));
    }

    // ---- circoLayout (circularinit.c:191-225) ----
    let n_nodes = g.iter_nodes().count();
    let mut pos: Vec<(f64, f64)> = vec![(0.0, 0.0); n_nodes];
    circo_layout_components(g, &rows, &mut pos, &mut diag)?;

    // ---- spline_edges (circularinit.c:234) — the shared driver ----
    let mut diag_sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let splines = crate::layout::twopi::splines::spline_edges_pos(
        g,
        &mut rows,
        &mut pos,
        edge_type,
        &mut diag_sink,
    )?;
    for (level, text) in diag_sink.drain(..) {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }

    // ---- dotneato_postprocess (circularinit.c:235) ----
    // (:233's `free(ND_alg(agfstnode(g)))` is memory only — no port
    // surface, and only the FIRST node's block was freed in C.)
    let mut st = build_post_state(g, &rows, &splines, edge_type, ctx.concentrate)?;

    st.graphs[0].label = root_label.label;
    st.graphs[0].label_pos = root_label.label_pos;
    st.has_labels |= root_label.has_labels_bit;
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_post::gv_postprocess(&mut sink, &mut st, true);
    for (level, text) in sink {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    ctx.diagnostics = diag;
    attach_rows(g, &st, &rows, &splines);
    Ok(())
}

/// `circoLayout` (circularinit.c:191-225) — `circomps` + the component
/// dispatch.  `pos` is the ORIGINALS' `ND_pos` (inches) — `copyPosns`'s
/// only write target.
fn circo_layout_components(
    g: &Graph,
    rows: &Tables,
    pos: &mut [(f64, f64)],
    diag: &mut crate::layout::Diagnostics,
) -> Result<(), LayoutFailure> {
    let (mut dg, comps) = circomps(g, rows);

    let ncc = comps.len();
    // views: the sorted adjacency each component's walks use
    let views: Vec<CompView> = comps
        .iter()
        .map(|c| CompView::new(c.members.clone(), &dg, &c.edges))
        .collect();

    // :200 — `int blockCount = 0` — the circoLayout LOCAL threaded through
    // every component (the _block_N names restart nowhere; the COUNTER is
    // inert — the names are internal to dg — but the threading is the C
    // shape).
    let mut block_count: i32 = 0;
    if ncc == 1 {
        // :202-204 — circularLayout; copyPosns; adjustNodes(g) on the
        // ORIGINALS (the asymmetry: the originals are adjusted AFTER the
        // copy)
        let view = &views[0];
        circular_layout(g, rows, &mut dg, view, &mut block_count, pos)?;
        // copyPosns (circularinit.c:179-189): the literal two-element copy
        for &dn in &view.members {
            pos[dg.nodes[dn as usize].orig] = dg.nodes[dn as usize].pos;
        }
        adjust_originals(g, rows, pos, diag)?;
    } else {
        // :206-221 — getPackInfo on the ORIGINAL; per component
        // circularLayout + adjustNodes(sg) (the no-op mode — see the module
        // docs); packSubgraphs INSIDE the derived graph; then copyPosns.
        for view in &views {
            circular_layout(g, rows, &mut dg, view, &mut block_count, pos)?;
            adjust_derived(g, &mut dg, view, diag)?;
        }
        pack::pack_subgraphs_circo(g, &mut dg, &views)?;
        for view in &views {
            for &dn in &view.members {
                pos[dg.nodes[dn as usize].orig] = dg.nodes[dn as usize].pos;
            }
        }
    }
    Ok(())
}

/// \`circomps\` (circularinit.c:95-158) — the derived graph and its
/// components.  Pass 1 creates a derived node per original NAME (nothing
/// is pre-set, so nothing is skipped); pass 2 walks the per-tail original
/// edges and keeps one strict-undirected edge per class (self-loops gated,
/// the reverse-direction probe collapses); \`ccomps\` splits; the manual
/// induce's RESULT is the induced edge set.
fn circomps(g: &Graph, rows: &Tables) -> (Derived, Vec<DComponent>) {
    let n = g.iter_nodes().count();
    // pass 1 (circularinit.c:108-113): makeDerivedNode per original, in
    // creation order, copying the init-fitted sizes (circularinit.c:79-81).
    //
    // The derived node's key is \`agnameof(v)\` — the RAW text with the html
    // flag dropped, because \`agnode(dg, name, 1)\` re-dups it as a PLAIN
    // string (id.c:52-53).  So an HTML id and its plain spelling COLLIDE in
    // the strict derived graph, and the collision re-runs makeDerivedNode
    // on the EXISTING node: \`agbindrec\` is a no-op (rec.c:99-107), the
    // \`ND_alg\`/\`ND_pos\` allocations are REPLACED (a fresh zeroed position)
    // and \`ORIGN(n)\` is OVERWRITTEN (circularinit.c:76-83).  The derived
    // node therefore represents the LAST original of that name, and the
    // earlier aliases keep their init position (0,0) — \`copyPosns\` writes
    // ORIGN only (:179-189).
    let mut dn_of: Vec<u32> = vec![0; n];
    let mut by_name: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
    let mut nodes: Vec<DNode> = Vec::new();
    for (v, node) in g.iter_nodes() {
        let (lw, rw, ht) = (rows.nodes[v].lw, rows.nodes[v].rw, rows.nodes[v].ht);
        let name = node.name.as_str();
        if let Some(&d) = by_name.get(name) {
            dn_of[v] = d;
            nodes[d as usize] = DNode::new(v, lw, rw, ht);
        } else {
            let d = nodes.len() as u32;
            by_name.insert(name, d);
            dn_of[v] = d;
            nodes.push(DNode::new(v, lw, rw, ht));
        }
    }
    let mut dg = Derived {
        nodes,
        edges: Vec::new(),
    };
    // the per-tail out-edge walk (\`agfstout(g, v)\`): grouped by tail,
    // sorted by (head AGSEQ, edge AGSEQ) — twopi::per_tail_edge_walk's
    // order, kept per tail for the induce loop below
    let mut by_tail: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, e) in g.edges.iter().enumerate() {
        by_tail[e.tail].push(i);
    }
    for list in by_tail.iter_mut() {
        list.sort_by_key(|&i| (g.edges[i].head, i));
    }
    // pass 2 (:115-123): per node per out-edge in the per-tail walk —
    // \`dt != dh\` gates BOTH the original's true self-loops and the derived
    // self-loops a name collision creates (\`b -> <b>\`)
    let mut pair: std::collections::HashMap<(u32, u32), u32> = std::collections::HashMap::new();
    for list in &by_tail {
        for &i in list {
            let e = &g.edges[i];
            let (dt, dh) = (dn_of[e.tail], dn_of[e.head]);
            if dt != dh {
                dedge_find_or_create(&mut dg, &mut pair, dt, dh);
            }
        }
    }
    // (:150-154): every dg edge gets ED_alg — \`edata\` with order 0 — done
    // inline by the DEdge constructor.
    // (:126): ccomps(dg, &c_cnt, 0) — discovery order, members creation
    // order (the component subgraphs' node dicts sort by AGSEQ).  The mark
    // + LIFO dfs over the derived adjacency.
    let mut comps = derived_ccomps(&dg);
    // (:129-147) — "replace block nodes with block contents": \`ccomps\`
    // returns node-only subgraphs (pack/ccomps.c:172), so EVERY component
    // edge is re-added from each member's ORIGN out-edges.  When an alias
    // shadows the tail (\`b -> c\` with \`ORIGN\` = \`<b>\`), the pass-2 edge is
    // NOT re-added and the component loses it.
    for comp in comps.iter_mut() {
        let mut seen = vec![false; dg.edges.len()];
        let mut edges = Vec::new();
        for &d in &comp.members {
            let p = dg.nodes[d as usize].orig;
            for &i in &by_tail[p] {
                let dh = dn_of[g.edges[i].head];
                if d == dh {
                    continue;
                }
                let e = *pair
                    .get(&(d, dh))
                    .or_else(|| pair.get(&(dh, d)))
                    .expect("pass 2 created every derived edge");
                if !seen[e as usize] {
                    seen[e as usize] = true;
                    edges.push(e);
                }
            }
        }
        edges.sort_unstable();
        comp.edges = edges;
    }
    (dg, comps)
}

/// `ccomps(dg, &cnt, 0)` over the derived vectors (ccomps.c:185-216's
/// ordering law as landed in support::ccomps): components in DISCOVERY
/// order — the first unvisited node in creation order seeds each dfs — and
/// members in creation order (the subgraph dict order).
fn derived_ccomps(dg: &Derived) -> Vec<DComponent> {
    let n = dg.nodes.len();
    // adjacency for the dfs walk: out then in, per node (edge.c:89-115)
    let mut out: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut inn: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (i, e) in dg.edges.iter().enumerate() {
        out[e.tail as usize].push(i as u32);
        inn[e.head as usize].push(i as u32);
    }
    // dict order: (AGSEQ(other), AGSEQ(edge)) — the other endpoint sorts
    // first (agedgeseqcmpf, edge.c:388-402)
    for l in out.iter_mut() {
        l.sort_unstable_by_key(|&e| (dg.edges[e as usize].head, e));
    }
    for l in inn.iter_mut() {
        l.sort_unstable_by_key(|&e| (dg.edges[e as usize].tail, e));
    }
    let mut marked = vec![false; n];
    let mut comps: Vec<DComponent> = Vec::new();
    for start in 0..n as u32 {
        if marked[start as usize] {
            continue;
        }
        // the LIFO walk with mark-on-push (ccomps.c:50-77); membership is
        // all the port needs — the pop order never escapes (the walks are
        // creation order)
        let mut stack = vec![start];
        marked[start as usize] = true;
        let mut members: Vec<u32> = Vec::new();
        while let Some(v) = stack.pop() {
            members.push(v);
            let outs: Vec<u32> = out[v as usize]
                .iter()
                .map(|&e| dg.edges[e as usize].head)
                .collect();
            let ins: Vec<u32> = inn[v as usize]
                .iter()
                .map(|&e| dg.edges[e as usize].tail)
                .collect();
            for other in outs.into_iter().chain(ins) {
                if !marked[other as usize] {
                    marked[other as usize] = true;
                    stack.push(other);
                }
            }
        }
        members.sort_unstable();
        let set: std::collections::HashSet<u32> = members.iter().copied().collect();
        let edges = (0..dg.edges.len() as u32)
            .filter(|&e| {
                let de = &dg.edges[e as usize];
                set.contains(&de.tail) && set.contains(&de.head)
            })
            .collect();
        comps.push(DComponent { members, edges });
    }
    comps
}

/// `circularLayout` (circular.c:67-94) — one derived component.
fn circular_layout(
    g: &Graph,
    rows: &Tables,
    dg: &mut Derived,
    view: &CompView,
    block_count: &mut i32,
    _pos: &mut [(f64, f64)],
) -> Result<(), LayoutFailure> {
    // :70-75 — agnnodes == 1: pos (0, 0) and RETURN — no state, no blocks,
    // blockCount untouched
    if view.members.len() == 1 {
        dg.nodes[view.members[0] as usize].pos = (0.0, 0.0);
        return Ok(());
    }
    // :77 — `circ_state state = {.blockCount = *blockCount}`: blockCount
    // threads ACROSS components; graphCopyCount/spanningTreeCount zero-init
    // PER COMPONENT here (so _clone_N/_span_N names restart per component
    // while _block_N stays globally increasing)
    let mut state = blocktree::CircState {
        order_count: 0,
        block_count: *block_count,
        graph_copy_count: 0,
        spanning_tree_count: 0,
        min_dist: 0.0,
    };
    // :78 — initGraphAttrs (circular.c:24-37): the attr surface is the
    // ORIGINAL graph's (rootg = agraphof(ORIGN(first))); both lookups are
    // FIND-ONLY
    let _first = view.members[0] as usize;
    // :29 — G_mindist = agattr_text(rootg, AGRAPH, "mindist", NULL)
    let mindist_declared = g.attr_def(&[], AttrCat::Graph, "mindist").is_some();
    // :30 — N_root = agattr_text(rootg, AGNODE, "root", NULL)
    let n_root_declared = g.attr_def(&[], AttrCat::Node, "root").is_some();
    // :31 — rootname = agget(rootg, "root"): None when UNDECLARED;
    // declared-empty is Some("")
    let rootname = g.attr(&[], AttrCat::Graph, "root").map(str::to_string);
    // :32-33 — initBlocklist + state->orderCount = 1 (per component)
    state.order_count = 1;
    // :34 — min_dist = late_double(rootg, G_mindist, MINDIST, 0.0):
    // absent attr -> 1.0; the strtod grammar with the 0.0 floor
    state.min_dist = late_double_graph(
        g,
        mindist_declared,
        "mindist",
        MINDIST,
        0.0,
    );
    // :80 — `mapbool(agget(realg, "oneblock"))` — read on the ORIGINAL
    // graph, per component (utils.c:325-339 mapBool semantics)
    let oneblock = crate::common::map_bool(
        g.attr(&[], AttrCat::Graph, "oneblock").unwrap_or(""),
    );
    // :81/:83
    let (mut blocks, root_ix) = if oneblock {
        let b = blocktree::create_one_block(g, dg, view);
        state.block_count += 1;
        (vec![b], 0u32)
    } else {
        let (blocks, root_ix) = blocktree::create_blocktree(
            g,
            dg,
            view,
            &mut state,
            n_root_declared,
            rootname.as_deref(),
        );
        (blocks, root_ix)
    };
    // :84 — circPos(g, root, &state)
    circpos::circ_pos(dg, view, &mut blocks, root_ix, &mut state, rows)?;
    // :91 — freeBlocktree: the blocks drop with the call (memory only)
    // :93 — *blockCount = state.blockCount
    *block_count = state.block_count;
    Ok(())
}

/// `late_double(g, attr, dflt, min)` (utils.c:56-70) over a graph
/// attribute — the SPEC FIX 5 strtod grammar with the `min` floor.
fn late_double_graph(g: &Graph, declared: bool, name: &str, dflt: f64, min: f64) -> f64 {
    if !declared {
        return dflt;
    }
    match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}

/// `adjustNodes(sg)` (adjust.c:999-1002) on a DERIVED component — the
/// multi-CC arm (circularinit.c:213).  The images carry `ND_lw/rw/ht`
/// (makeDerivedNode, circularinit.c:79-81) but never `ND_width`/`ND_height`
/// or `ND_shape`, so every size the adjust reads is ZERO and the
/// `makeInfo` arm (voronoi / oscale / scale) dereferences the NULL shape
/// name and dies (makeAddPoly, poly.c:189) — reproduced crash-for-crash.
fn adjust_derived(
    g: &Graph,
    dg: &mut Derived,
    view: &CompView,
    diag: &mut crate::layout::Diagnostics,
) -> Result<(), LayoutFailure> {
    if view.members.len() < 2 {
        return Ok(()); // adjust.c:903-904
    }
    // `agget(sg, …)` on a component of the DERIVED graph reads that graph's
    // own dict, which `agopen` fills from the proto-graph defaults — so only
    // a command-line `-Goverlap=…` reaches it, never the file's
    // `graph [overlap=…]` (whose value lives on the root object)
    let read = |name: &str| g.proto_graph_attr(name).map(str::to_string);
    let overlap = read("overlap");
    let mut sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let am = adjust::get_adjust_mode(overlap.as_deref(), &mut sink);
    for (level, text) in sink.drain(..) {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    // adjust.c:944-946 — the makeInfo arm.  `ND_shape(dn)` is NULL (the
    // derived image never copies it), so makeAddPoly's shape-name read
    // faults; the reference exits SIGSEGV with no output.
    // `am->mode <= AM_SCALE` and not NONE (adjust.c:914-915): only VOR and
    // SCALE fall through to makeInfo — NSCALE is `> AM_SCALE` and takes the
    // scAdjust arm
    if matches!(am.mode, adjust::AdjustMode::Vor | adjust::AdjustMode::Scale) {
        diag.flush_stderr();
        panic!(
            "circularinit.c:213 adjustNodes(sg) -> makeInfo -> makeAddPoly: the derived \
             image has no ND_shape (poly.c:189); reference exits SIGSEGV, rc 139"
        );
    }
    let mut nodes: Vec<adjust::AdjustNode> = Vec::with_capacity(view.members.len());
    let mut positions: Vec<(f64, f64)> = Vec::with_capacity(view.members.len());
    for &dn in &view.members {
        let d = &dg.nodes[dn as usize];
        nodes.push(adjust::AdjustNode {
            pos: d.pos,
            // ND_width/ND_height are never written on a derived image
            width_in: 0.0,
            height_in: 0.0,
            shape: crate::layout::neato::poly::NodeShape::Round {
                width_in: 0.0,
                height_in: 0.0,
                samplepoints: None,
                regular: false,
            },
            is_cluster: false,
            is_lnode: false,
        });
        positions.push(d.pos);
    }
    // normalize's reference edge (adjust.c:739-742): the first member with
    // an out-edge, taking its FIRST out-edge
    let mut first_out_edge = None;
    'outer: for (i, &dn) in view.members.iter().enumerate() {
        for &(_, head) in view.out_of(dn) {
            if let Some(j) = view.members.iter().position(|&m| m == head) {
                first_out_edge = Some((i, j));
                break 'outer;
            }
        }
    }
    let (normalize, scale, sep, esep, voro) = (
        read("normalize"),
        read("scale"),
        read("sep"),
        read("esep"),
        read("voro_margin"),
    );
    let has_edge = |a: usize, b: usize| {
        let (na, nb) = (view.members[a], view.members[b]);
        view.out_of(na).iter().any(|&(_, h)| h == nb)
            || view.out_of(nb).iter().any(|&(_, h)| h == na)
    };
    let attr = adjust::AdjustAttrs {
        normalize: normalize.as_deref(),
        scale: scale.as_deref(),
        sep: sep.as_deref(),
        esep: esep.as_deref(),
        voro_margin: voro.as_deref(),
        first_out_edge,
        has_edge: Some(&has_edge),
    };
    let mut sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    adjust::remove_overlap_with(&nodes, &mut positions, &am, &attr, &mut sink)?;
    for (level, text) in sink {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    for (i, &dn) in view.members.iter().enumerate() {
        dg.nodes[dn as usize].pos = positions[i];
    }
    Ok(())
}

/// `adjustNodes(g)` (adjust.c:999-1002) on the ORIGINALS — the single-CC
/// arm only (circularinit.c:204).  The multi-CC arm's `adjustNodes(sg)` is
/// the proven no-op (the derived graph carries no attributes; module docs)
/// and has no port surface.
fn adjust_originals(
    g: &Graph,
    rows: &Tables,
    pos: &mut [(f64, f64)],
    diag: &mut crate::layout::Diagnostics,
) -> Result<(), LayoutFailure> {
    let read = |name: &str| g.attr(&[], AttrCat::Graph, name).map(str::to_string);
    let overlap = read("overlap");
    let n = g.iter_nodes().count();
    let mut nodes: Vec<AdjustNode> = Vec::with_capacity(n);
    for id in 0..n {
        let row = &rows.nodes[id];
        nodes.push(AdjustNode {
            pos: pos[id],
            width_in: row.width_in,
            height_in: row.height_in,
            shape: node_shape_of(g, id, row),
            is_cluster: false,
            is_lnode: false,
        });
    }
    // normalize's reference edge (adjust.c:739-742): the first node in
    // creation order with an out-edge, taking its FIRST out-edge — over the
    // ORIGINAL graph's per-tail walk.
    let first_out_edge = crate::layout::twopi::per_tail_edge_walk(g)
        .first()
        .map(|&i| {
            let e = &g.edges[i];
            (e.tail, e.head)
        });
    let normalize = read("normalize");
    let scale = read("scale");
    let sep = read("sep");
    let esep = read("esep");
    let voro_margin = read("voro_margin");
    let attr = AdjustAttrs {
        normalize: normalize.as_deref(),
        scale: scale.as_deref(),
        sep: sep.as_deref(),
        esep: esep.as_deref(),
        voro_margin: voro_margin.as_deref(),
        first_out_edge,
        // `agfindedge(g, p->np, nxp->np)` (constraint.c:242); row = node id
        // here, and an undirected graph matches either direction
        has_edge: Some(&|a: usize, b: usize| {
            g.find_edge(&[], a, b, None).is_some()
                || (matches!(g.kind, crate::cgraph::model::GraphKind::Graph)
                    && g.find_edge(&[], b, a, None).is_some())
        }),
    };
    let mut sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let mut positions: Vec<(f64, f64)> = pos.to_vec();
    let moved =
        adjust::adjust_nodes(&nodes, &mut positions, overlap.as_deref(), &attr, &mut sink)?;
    let _ = moved;
    // agwarningf prints at raise time; the channel keeps the record in the
    // same order (adjust.c:827-830's unsupported-prism notice is the only
    // one this build can raise)
    for (level, text) in sink {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    pos.copy_from_slice(&positions);
    Ok(())
}

/// C `poly.c`'s `shapeOf`-keyed view ([`NodeShape`]) from the engine row —
/// the twopi twin (the adjust's only shape consumer is the Voronoi stack,
/// reached here on the ORIGINALS where the shapes exist).
fn node_shape_of(
    g: &Graph,
    id: NodeId,
    row: &neato_init::NodeRow,
) -> crate::layout::neato::poly::NodeShape {
    crate::layout::twopi::node_shape_of(g, id, row)
}
