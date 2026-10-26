//! `lib/pack/ccomps.c` — connected-component decomposition over the cgraph
//! model, 1:1 with the C file's `ccomps` (ccomps.c:185-216) and `pccomps`
//! (:111-174) plus the partner primitive `graphviz_node_induce`
//! (lib/cgraph/node_induce.c:12-38).  Spec:
//! `docs/specs/allium/ccomps-pack.allium` (the review-time contract; its
//! controller rulings of 2026-10-03 are honored here).  Closes the
//! `support/pack.rs` module-docs gap (pack.rs:48-50).
//!
//! # Shape notes (port ↔ C)
//!
//! * **The visited store is `ND_mark`** (ccomps.c:96-102 `markFn`), and the
//!   spec pins it as *real observable state* — one store per graph, cleared
//!   at entry by every entry point (ccomps.c:197-198, pccomps :137-138),
//!   never cleared on exit.  The port carries it in [`MarkStore`], a
//!   caller-owned arena indexed by `NodeId` (C's per-node records; W5's
//!   neato state will own the same store its own passes share).  It is
//!   **not** a function-local visited set.
//! * **Walk protocol** (ccomps.c:63-81, :50-61): iterative LIFO — push marks
//!   and appends at the back, pop removes from the back, so the expansion is
//!   always the most recently discovered node.  The mark is set at PUSH
//!   time, so each node enters the stack once and the walk count equals the
//!   component's node count.  The edge scan is C's `agfstedge`/`agnxtedge`:
//!   the decomposed graph's OUT-edges first, then its IN-edges with the
//!   self-loop duplicates skipped (edge.c:104-110's do-while on
//!   `rv->node == n`); the opposite endpoint (tail unless it is `n`, else
//!   head, :74-75) is pushed unless already marked — a self-loop resolves
//!   to `n` itself and never re-pushes.
//! * **Component subgraphs carry no edges** (header contract :176-184,
//!   :111-122): the walk's action (`insertFn`, :94) inserts nodes only.
//!   Every consumer pulls edges with [`node_induce`].
//! * **Order**: one scan of the nodes in creation order (`agfstnode`/
//!   `agnxtnode`, P16); the first unmarked node opens a component; the
//!   finished component is appended, so the returned array is in DISCOVERY
//!   order — a function of creation order alone (no size ranking, no
//!   threshold of any kind).  A component's node list is the walk's POP
//!   order (`agsubnode` appends; spec rule DepthFirstWalkProtocol).  The
//!   port returns both halves of that: the created subgraph's model path
//!   *and* [`Component::members`] in pop order — the port's per-subgraph
//!   node dict is a membership set (`cdt::Dict`), so the C subgraph's
//!   ordered node list rides the returned members and every order-sensitive
//!   consumer iterates them (documented at [`node_induce`]).
//! * **Names** (ccomps.c:203-205, :104-109 `setPrefix`, :83-92 `isLegal`):
//!   the caller's prefix when non-NULL and every character is alphanumeric
//!   or `_` — the EMPTY string is legal and yields bare-index names —
//!   otherwise `"_cc_"`; the name is prefix + decimal discovery index,
//!   computed at creation time from the list size (LIST_SIZE, :204).
//! * **`isConnected` is NOT ported**: controller ruling of 2026-10-03 (the
//!   spec's trailing block) — no engine path reaches it (its documented
//!   `-1` branch is dead, ccomps.c:504 vs :506-519) and the port ships only
//!   the `dot` binary.  Ledgered non-port; revisit only if a future
//!   tool-binary wave ships ccomps(1).
//! * **`cccomps`' DECOMPOSITION half** (ccomps.c:218-437 — `deriveGraph`,
//!   `deriveClusters`, the `dfs` walk and `unionNodes`) is ported as
//!   [`cccomps`]: `doDot`'s pack branch needs the component COUNT to decide
//!   between the plain `dotLayout` and the pack (dotinit.c:465-472).  The
//!   SUBGRAPH half (`projectG`/`subgInduce`, the `agsubg`/`node_induce`
//!   calls, `mapClust`) is the multi-component pack wave's: every component
//!   subgraph is deleted again at dotinit.c:501-504, so the model never
//!   shows it.
//! * **`ccomps`' verbose lines** (ccomps.c:480-489, the `cccomps` block's
//!   `if (Verbose) fprintf`) ride the T2-R1 documented-unported trace
//!   channel — like pack.rs:68-73, no reads remain.
//!
//! # Redesign-class parameterizations (behavior-neutral)
//!
//! * `pccomps`' pin test reads `isPinned(n) == (ND_pinned(n) == P_PIN)`
//!   (macros.h:17); the pin store is *produced* by the engines' pos parsing
//!   (user_pos neatoinit.c:95-96/:118-119 — P_SET on any parsed `pos`, P_PIN
//!   on a trailing `!` or a true `pin` attribute; fdp layout.c:326-331), i.e.
//!   engine state, not pack's.  [`pccomps`] therefore takes the predicate;
//!   W5's neato state passes `ND_pinned == P_PIN`.
//! * `*ncc` is the returned vec's length; the LIST_DETACH array becomes the
//!   Vec.  `pccomps`' `*pinned` out-flag is the second tuple element.

use crate::cgraph::model::{Graph, NodeId};

/// C's `ND_mark` — the shared visited store `ccomps`/`pccomps` read and
/// write through `markFn` (ccomps.c:35-41, :96-102).  Indexed by `NodeId`;
/// [`MarkStore::sync`] is the entry-time UNMARK loop sized to the graph's
/// node table (ccomps.c:197-198, :137-138): every entry point clears every
/// node's mark before scanning, so repeated calls are safe.  Nothing clears
/// on exit — after a `ccomps`/`pccomps` run every node is marked (each
/// belongs to some component; spec MarkProtocolSharedStore).
#[derive(Default)]
pub struct MarkStore {
    marks: Vec<bool>,
}

impl MarkStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// The entry-time unmark loop (ccomps.c:197-198, :137-138) — C walks
    /// `agfstnode(g)`/`agnxtnode(g)`, the DECOMPOSED graph's own nodes, so
    /// ONLY `gi`'s members are unmarked; the store is sized to the root
    /// table (C's ND_mark exists per model node).
    pub fn sync(&mut self, g: &Graph, gi: &[usize]) {
        // size only — C's ND_mark persists on every node; the gi-scoped loop
        // below is what unmarks (a full clear would wipe foreign marks, e.g.
        // another pass's, which C's entry-time unmark never touches)
        let n = g.iter_nodes().count();
        if self.marks.len() < n {
            self.marks.resize(n, false);
        }
        for (id, _) in g.iter_local_nodes(gi) {
            self.marks[id] = false;
        }
    }

    /// `markFn(n, -1)` — does `n` have a mark set? (ccomps.c:35)
    pub fn is_marked(&self, n: NodeId) -> bool {
        self.marks.get(n).copied().unwrap_or(false)
    }

    /// [`MarkStore::is_marked`] for the module's own walks (panics on an
    /// out-of-range probe — an internal indexing bug, never a caller state).
    fn marked(&self, n: NodeId) -> bool {
        self.marks[n]
    }

    /// `mark` (ccomps.c:38) / `unmark` (:41).
    fn set(&mut self, n: NodeId, v: bool) {
        self.marks[n] = v;
    }
}

/// One discovered component: the created subgraph's model path (C's
/// `Agraph_t*` — `agsubg(g, name, 1)`, ccomps.c:205) and its member nodes in
/// the C subgraph's node-list order, i.e. the walk's POP order.
#[derive(Clone, Debug)]
pub struct Component {
    /// Path from the root graph to the component subgraph — `gi` extended by
    /// the `open_subgraph` index (never empty; C never returns a NULL
    /// subgraph).
    pub path: Vec<usize>,
    /// The subgraph's node list in C's order (pop order).  The port's
    /// per-subgraph node dict is a membership set, so this list is the
    /// ordered view every C `agfstnode(subg)` walk reproduces.
    pub members: Vec<NodeId>,
}

/// The walk's adjacency, built ONCE per `scan` over the decomposed graph's
/// edge list in the same order the per-node filters used to consult it.
///
/// Complexity contract: C's dfs walks `agfstedge`/`agnxtedge` — the node's
/// own in/out dicts, O(deg) per visit (edge.c:94-115).  The retired port
/// form scanned the WHOLE edge list twice per popped node
/// (`edges.iter().filter(…)`) — O(E) per visit, O(N·E) per walk, 20% of
/// wideflat's wall.  The consumption shape makes the index exact: the
/// mark-on-push protocol pops each node ONCE and its incident block runs to
/// completion atomically — out-edges first in edge-list order, then
/// in-edges (self-loops excluded) in edge-list order — so a per-node
/// arena-order bucket list, built by one O(E) sweep, consults the exact
/// same candidate sequence as the filters did.  C's agnxtout CURSOR
/// semantics never re-ask for a node's edges, so there is no
/// restart-from-head case to preserve.
struct WalkIndex {
    /// CSR: `out_heads[out_off[n]..out_off[n+1]]` — n's out-edge heads, in
    /// the subgraph edge list's own order.
    out_heads: Vec<NodeId>,
    out_off: Vec<usize>,
    /// CSR: `in_tails[in_off[n]..in_off[n+1]]` — the tails of n's in-edges
    /// with self-loops excluded (`e.tail != n`), in edge-list order.
    in_tails: Vec<NodeId>,
    in_off: Vec<usize>,
}

impl WalkIndex {
    /// One O(N+E) sweep; the fill pass walks the edge list in order and
    /// appends at each bucket's cursor, so every bucket is edge-list order.
    fn build(g: &Graph, gi: &[usize]) -> Self {
        let edges = &g.subgraph(gi).edges;
        let n = g.iter_nodes().count();
        let mut out_off = vec![0usize; n + 1];
        let mut in_off = vec![0usize; n + 1];
        for e in edges {
            out_off[e.tail + 1] += 1;
            if e.tail != e.head {
                in_off[e.head + 1] += 1;
            }
        }
        for i in 0..n {
            out_off[i + 1] += out_off[i];
            in_off[i + 1] += in_off[i];
        }
        let mut out_heads = vec![0; out_off[n]];
        let mut in_tails = vec![0; in_off[n]];
        let mut out_fill = out_off.clone();
        let mut in_fill = in_off.clone();
        for e in edges {
            out_heads[out_fill[e.tail]] = e.head;
            out_fill[e.tail] += 1;
            if e.tail != e.head {
                in_tails[in_fill[e.head]] = e.tail;
                in_fill[e.head] += 1;
            }
        }
        WalkIndex {
            out_heads,
            out_off,
            in_tails,
            in_off,
        }
    }

    /// n's out-edge heads, edge-list order (`e.tail == n` block).
    fn outs(&self, n: NodeId) -> &[NodeId] {
        &self.out_heads[self.out_off[n]..self.out_off[n + 1]]
    }

    /// the tails of n's in-edges, self-loops excluded, edge-list order
    /// (the `e.head == n && e.tail != n` block).
    fn ins(&self, n: NodeId) -> &[NodeId] {
        &self.in_tails[self.in_off[n]..self.in_off[n + 1]]
    }
}

/// `dfs` (ccomps.c:63-81) — the LIFO walk with mark-on-push; `action` runs
/// per POPPED node (`insertFn`, :94).  Returns the count (ccomps.c:80).
///
/// The edge walk is C's `agfstedge`/`agnxtedge` (ccomps.c:73) over the
/// decomposed graph's own lists — OUT-edges of n first, then IN-edges with
/// self-loops skipped (edge.c:89-116) — carried by [`WalkIndex`] so each
/// visit is O(deg), not O(E).
fn dfs(
    idx: &WalkIndex,
    start: NodeId,
    marks: &mut MarkStore,
    mut action: impl FnMut(NodeId),
) -> usize {
    // push (ccomps.c:50-53): mark + append at the BACK
    let mut stack: Vec<NodeId> = vec![start];
    marks.set(start, true);
    // pop (ccomps.c:55-61): remove from the BACK
    let mut cnt = 0usize;
    while let Some(n) = stack.pop() {
        cnt += 1;
        action(n);
        // ccomps.c:74-75: the opposite endpoint (the head for an out-edge,
        // the tail for an in-edge); mark at PUSH time (:76-77)
        for &other in idx.outs(n) {
            if !marks.marked(other) {
                marks.set(other, true);
                stack.push(other);
            }
        }
        for &other in idx.ins(n) {
            if !marks.marked(other) {
                marks.set(other, true);
                stack.push(other);
            }
        }
    }
    cnt
}

/// `setPrefix` (ccomps.c:104-109) + `isLegal` (:83-92): the caller's prefix
/// when non-NULL and every character alphanumeric or `_` (the EMPTY string
/// is legal — the accept loop never runs); otherwise `"_cc_"`.
fn prefix(pfx: Option<&str>) -> &str {
    match pfx {
        Some(p) if p.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric()) => p,
        _ => "_cc_",
    }
}

/// `ccomps` (ccomps.c:185-216): the connected components of the graph at
/// `gi` (normally the root, `&[]`), as `agsubg` subgraphs of it, in
/// DISCOVERY order.  Empty graph ⇒ empty vec — C's early return
/// (ccomps.c:190-193) precedes every other effect: no mark clearing, no
/// subgraph creation (spec EmptyGraphYieldsNoComponents).
pub fn ccomps(
    g: &mut Graph,
    gi: &[usize],
    pfx: Option<&str>,
    marks: &mut MarkStore,
) -> Vec<Component> {
    if g.subgraph(gi).nodes.is_empty() {
        return Vec::new();
    }
    marks.sync(g, gi);
    scan(g, gi, pfx, marks, None)
}

/// `pccomps` (ccomps.c:111-174): `ccomps` plus the pinned first pass — all
/// pinned nodes land in ONE component, appended FIRST (ccomps.c:141-154),
/// so it is `components[0]` (spec PinnedComponentIsFirst).  Returns the
/// components and C's `*pinned` flag (true iff a pinned node was found,
/// :170, written on every non-empty return).
///
/// DEVIATION (controller ruling 2, spec trailing block): C's empty-graph
/// early return (:129-132) exits BEFORE `*pinned = pin` (:170), leaving the
/// caller's uninitialized stack bool unread — no observable C behavior
/// exists to match (the only caller reads the flag inside a `n_cc > 1`
/// branch, neatoinit.c:1388-1403).  The port returns `pinned = false`
/// there, documented here.
pub fn pccomps(
    g: &mut Graph,
    gi: &[usize],
    pfx: Option<&str>,
    marks: &mut MarkStore,
    is_pinned: impl Fn(NodeId) -> bool,
) -> (Vec<Component>, bool) {
    if g.subgraph(gi).nodes.is_empty() {
        // ccomps.c:129-132 precede :170 — see the doc comment.
        return (Vec::new(), false);
    }
    marks.sync(g, gi);
    let components = scan(g, gi, pfx, marks, Some(&is_pinned));
    let pin = !components.is_empty()
        && components[0].members.iter().any(|&n| is_pinned(n));
    (components, pin)
}

/// The shared body (ccomps.c:141-167): pccomps' optional pinned first pass,
/// then the creation-order scan.  `pin` is `Some(&is_pinned)` for pccomps.
fn scan(
    g: &mut Graph,
    gi: &[usize],
    pfx: Option<&str>,
    marks: &mut MarkStore,
    pin: Option<&dyn Fn(NodeId) -> bool>,
) -> Vec<Component> {
    let mut components: Vec<Component> = Vec::new();
    let pfx = prefix(pfx);

    // Component with pinned nodes (ccomps.c:141-154): the first unmarked
    // PINNED node creates THE pinned component (appended BEFORE its walk,
    // unlike the second pass's append-after, :150 vs :166); every later
    // unmarked pinned node re-seeds a dfs into the SAME subgraph (:153).
    // BOTH scans walk the DECOMPOSED graph's own nodes (agfstnode(g)) —
    // gi-scoped, not the root table.
    let nodes: Vec<NodeId> = g.iter_local_nodes(gi).map(|(id, _)| id).collect();
    // the walk's adjacency over the decomposed graph's own edge list —
    // built once, owned, before the &mut subgraph installs (gi's edge list
    // is stable for the whole scan: the installs only touch the COMPONENT
    // subgraphs' node dicts, never gi's edges)
    let idx = WalkIndex::build(g, gi);
    if let Some(is_pinned) = pin {
        for &n in &nodes {
            if marks.marked(n) || !is_pinned(n) {
                continue;
            }
            if components.is_empty() {
                let path = open_component(g, gi, pfx, 0);
                components.push(Component { path, members: Vec::new() });
            }
            let mut members = std::mem::take(&mut components[0].members);
            // the walk scans the DECOMPOSED graph (C's `dfs(g, …)`); the
            // component subgraph only receives the members
            dfs(&idx, n, marks, |m| members.push(m));
            components[0].members = members;
            install_members(g, &components[0].path, &components[0].members);
        }
    }

    // Remaining nodes (ccomps.c:157-167) — the ccomps body verbatim: the
    // first unmarked node of the creation-order scan opens a component.
    for &n in &nodes {
        if marks.marked(n) {
            continue;
        }
        let path = open_component(g, gi, pfx, components.len());
        let mut members = Vec::new();
        dfs(&idx, n, marks, |m| members.push(m));
        install_members(g, &path, &members);
        components.push(Component { path, members });
    }
    components
}

/// `insertFn` (ccomps.c:94) — `agsubnode(state, n, 1)`: the walked node joins
/// the component subgraph.  Run once per walk over the collected members
/// (the dict is a membership set; C's per-insert append order is what
/// [`Component::members`] carries).
fn install_members(g: &mut Graph, path: &[usize], members: &[NodeId]) {
    for &m in members {
        let name = g.node(m).name.clone();
        g.subgraph_mut(path).nodes.insert(&name, m);
    }
}

/// `setPrefix` + `agxbprint` + `agsubg(g, …, 1)` (ccomps.c:203-205): the
/// name is prefix + decimal discovery index; `open_subgraph`'s
/// find-then-create is C's `agsubg` with create=1 (a same-named child of the
/// same parent resolves to the same object, exactly like C's name-keyed
/// subgraph dict).
fn open_component(g: &mut Graph, gi: &[usize], pfx: &str, index: usize) -> Vec<usize> {
    let name = format!("{pfx}{index}");
    let mut path = gi.to_vec();
    let sub = g.open_subgraph(gi, Some(&name));
    path.push(sub);
    path
}

/// `graphviz_node_induce` (lib/cgraph/node_induce.c:12-38): pull the edges
/// of `edgeset` (`None` = the ROOT graph, :16-18) whose head is already a
/// node of the target into the target (`agsubedge`, created), counting each
/// (:32-34).  When the target IS the edge set the call is a no-op returning
/// 0 (:22-24).
///
/// `members` is C's `agfstnode(g)` walk of the TARGET — the subgraph's node
/// list in insertion order.  The port's subgraph dict is a membership set,
/// so the caller supplies the ordered list (for a [`ccomps`]/[`pccomps`]
/// component that is [`Component::members`], the pop order).  The induced
/// SET is order-independent; the count is the only consumer-visible result
/// (the W1 consumers discard it — the `(void)` casts at sfdpinit.c:280,
/// twopiinit.c:129, neatoinit.c:1392).
///
/// A self-loop induces (head == the node, a member); an edge whose head
/// left the component does not — which is precisely how the edge-less
/// component subgraphs acquire their internal edges and nothing else.
pub fn node_induce(
    g: &mut Graph,
    target: &[usize],
    members: &[NodeId],
    edgeset: Option<&[usize]>,
) -> usize {
    let edgeset = edgeset.unwrap_or(&[]);
    if target == edgeset {
        return 0; // node_induce.c:22-24
    }
    // agfstout(edgeset, n)/agnxtout (:28-29) is the node's OWN out dict —
    // O(deg) per member.  The retired port form rescanned the WHOLE edge-set
    // list per member (`edges.iter().filter(…)`) — O(members x edges), 21%
    // of wideflat's wall after the dfs fix.  The consumption shape is the
    // same single-shot block as the dfs (each member's out set is taken
    // exactly once, in edge-set order, and the installs mutate only the
    // TARGET, never the edge set), so one O(E) index sweep of the edge-set
    // positions, per tail in edge-set order, consults the exact same
    // candidate sequence.
    let eset_edges = g.subgraph(edgeset).edges.len();
    let mut off = vec![0usize; g.iter_nodes().count() + 1];
    {
        let edges = &g.subgraph(edgeset).edges;
        for e in edges {
            off[e.tail + 1] += 1;
        }
        for i in 0..off.len() - 1 {
            off[i + 1] += off[i];
        }
    }
    let mut ei = vec![0usize; eset_edges];
    {
        let edges = &g.subgraph(edgeset).edges;
        let mut fill = off.clone();
        for (i, e) in edges.iter().enumerate() {
            ei[fill[e.tail]] = i;
            fill[e.tail] += 1;
        }
    }
    let mut count = 0usize;
    for &n in members {
        // The descriptors are cloned out first so the installs cannot alias
        // the walk (C walks a list the installs do not mutate; the port's
        // Vec would).
        let outs: Vec<(NodeId, String)> = ei[off[n]..off[n + 1]]
            .iter()
            .map(|&i| {
                let e = &g.subgraph(edgeset).edges[i];
                (e.head, e.key.clone())
            })
            .collect();
        for (head, key) in outs {
            // :30-31 — `agsubnode(g, aghead(e), 0)`: the membership probe
            let head_name = g.node(head).name.clone();
            if !g.subgraph(target).nodes.contains_key(&head_name) {
                continue;
            }
            // :31 `agsubedge(g, e, 1)` — the port's add_edge cflag arm
            // finds the root image (install_edge_up put every edge in the
            // root) and installs a clone into the target keyed by the same
            // (tail, head, key), C's shared-object subedge.
            match g.add_edge(target, n, head, Some(&key)) {
                crate::cgraph::model::EdgeSlot::New(_) => count += 1,
                crate::cgraph::model::EdgeSlot::Existing(_) => count += 1,
                crate::cgraph::model::EdgeSlot::Refused => {}
            }
        }
    }
    count
}

// ---------------------------------------------------------------------------
// cccomps (ccomps.c:218-499) - dot's cluster-aware decomposition
// ---------------------------------------------------------------------------

/// One `cccomps` component: its real nodes in `unionNodes` order
/// (ccomps.c:322-335 — the derived node's dict order, i.e. the DFS POP order,
/// with a cluster contributing its own `agfstnode` walk).
#[derive(Clone, Debug)]
pub struct CcComponent {
    pub members: Vec<NodeId>,
}

/// A component SUBGRAPH materialized in the model — C's `ccs[i]`
/// (`agsubg(g, "_cc_<i>", 1)`, ccomps.c:471-479) after
/// `unionNodes`/`graphviz_node_induce`/`subGInduce` have filled it.
///
/// The subgraph is a transient object: `doDot` deletes every one of them at
/// dotinit.c:501-504, so it must never survive a layout run.  The pack wave
/// builds it because `dotLayout(sg)` reads the component through it — its
/// node list (`agfstnode`), its induced edge set (`agfstout`) and its
/// projected cluster tree.
#[derive(Clone, Debug)]
pub struct ComponentView {
    /// Path from the root graph to the component subgraph (C's `Agraph_t*`).
    pub path: Vec<usize>,
    /// The projected CLUSTERS in creation order: `(component cluster path,
    /// original cluster path)` — C's `orig` record that `mapClust` reads
    /// (ccomps.c:355-365).  Every projected cluster is listed, nested ones
    /// included, because `copyCluster` recurses through the tree.
    pub clusters: Vec<(Vec<usize>, Vec<usize>)>,
}

/// `projectG` (ccomps.c:368-392): project `subg` onto the component `comp`
/// — the nodes of `subg` that the component holds, plus their induced
/// edges (`graphviz_node_induce(proj, subg)`) and `subg`'s own attributes
/// (`agcopyattr`).  A cluster with no members is still created when
/// `in_cluster` (C keeps the empty skeleton so the nesting survives).
/// Returns the projected path, or `None` (C's NULL).
fn project_g(
    g: &mut Graph,
    subg: &[usize],
    comp: &[usize],
    in_cluster: bool,
    map: &mut Vec<(Vec<usize>, Vec<usize>)>,
) -> Option<Vec<usize>> {
    let name = g.subgraph(subg).name.clone();
    let mut proj: Option<Vec<usize>> = None;
    let members: Vec<NodeId> = g
        .iter_local_nodes(subg)
        .map(|(id, _)| id)
        .filter(|&id| {
            let nm = &g.node(id).name;
            g.subgraph(comp).nodes.contains_key(nm)
        })
        .collect();
    if !members.is_empty() {
        let i = g.open_subgraph(comp, Some(&name));
        let mut path = comp.to_vec();
        path.push(i);
        for id in members {
            let nm = g.node(id).name.clone();
            g.subgraph_mut(&path).nodes.insert(&nm, id);
        }
        proj = Some(path);
    } else if in_cluster {
        let i = g.open_subgraph(comp, Some(&name));
        let mut path = comp.to_vec();
        path.push(i);
        proj = Some(path);
    }
    if let Some(ref path) = proj {
        let ordered: Vec<NodeId> = g.iter_local_nodes(path).map(|(id, _)| id).collect();
        node_induce(g, path, &ordered, Some(subg));
        g.copy_own_attrs(subg, path);
        if is_cluster(g, path) {
            map.push((path.clone(), subg.to_vec()));
        }
    }
    proj
}

/// `subgInduce` (ccomps.c:394-410): walk `root`'s subgraph tree, projecting
/// each onto `target` and recursing into the projection.  `skip` holds the
/// component subgraphs already created (`GD_cc_subg`, :397 — the walk never
/// projects a component into another component).
fn subg_induce(
    g: &mut Graph,
    root: &[usize],
    target: &[usize],
    in_cluster: bool,
    skip: &[usize],
    map: &mut Vec<(Vec<usize>, Vec<usize>)>,
) {
    let children = g.subgraph(root).subgraphs.len();
    for i in 0..children {
        if root.is_empty() && skip.contains(&i) {
            continue; // GD_cc_subg
        }
        let mut subg = root.to_vec();
        subg.push(i);
        if let Some(proj) = project_g(g, &subg, target, in_cluster, map) {
            let in_cl = in_cluster || is_cluster(g, &subg);
            subg_induce(g, &subg, &proj, in_cl, skip, map);
        }
    }
}

/// Materialize one `cccomps` component as the model subgraph C's
/// `doDot` pack branch lays out: `agsubg(g, "_cc_<i>", 1)`, the member
/// install (`unionNodes`, ccomps.c:322-335), `graphviz_node_induce(out,
/// NULL)` (:476) and `subGInduce(g, out)` (:477).  `created` lists the
/// component subgraph indices already opened (the `GD_cc_subg` skip set).
///
/// The member install order is `agfstnode(out)`'s: the subgraph's node list
/// is AGSEQ-ordered, i.e. creation order (`NodeId`), NOT the walk order
/// `CcComponent::members` records.
pub fn build_component(
    g: &mut Graph,
    index: usize,
    members: &[NodeId],
    created: &[usize],
) -> ComponentView {
    let name = format!("_cc_{index}");
    let sub = g.open_subgraph(&[], Some(&name));
    let path = vec![sub];
    let mut ordered = members.to_vec();
    ordered.sort_unstable();
    for &id in &ordered {
        let nm = g.node(id).name.clone();
        g.subgraph_mut(&path).nodes.insert(&nm, id);
    }
    node_induce(g, &path, &ordered, None);
    let mut clusters = Vec::new();
    // `GD_cc_subg(out) = 1` (ccomps.c:474) is set BEFORE the projection walk,
    // so the component itself is skipped along with the earlier ones — a
    // component never projects into itself.
    let mut skip = created.to_vec();
    skip.push(sub);
    subg_induce(g, &[], &path, false, &skip, &mut clusters);
    ComponentView { path, clusters }
}

/// `agdelete(g, ccs[i])` (dotinit.c:501-504): drop the component subgraphs.
/// They are the root's LAST children in creation order, so removing them in
/// descending index order keeps every earlier path valid.
pub fn delete_components(g: &mut Graph, views: &[ComponentView]) {
    let mut ixs: Vec<usize> = views.iter().map(|v| v.path[0]).collect();
    ixs.sort_unstable();
    for i in ixs.into_iter().rev() {
        g.subgraphs.remove(i);
    }
}

/// A node of the DERIVED graph (ccomps.c:218-299 `deriveGraph`): a top-level
/// cluster stands for all of its members, every other node for itself.
enum DNode {
    Node(NodeId),
    Cluster(Vec<usize>),
}

/// `is_a_cluster` (utils.c:704-710) for a SUBGRAPH: the name starts with
/// `cluster` case-insensitively, or the subgraph's OWN `cluster` attribute is
/// mapbool-true (`agget`, no inheritance — the `common::cluster` predicate).
fn is_cluster(g: &Graph, path: &[usize]) -> bool {
    let sub = g.subgraph(path);
    sub.name
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("cluster"))
        || crate::common::map_bool(sub.attrs.own.get("cluster").unwrap_or_default())
}

/// `deriveClusters` (ccomps.c:250-280): walk the subgraph tree; a cluster
/// becomes one derived node holding every node in its dict, a non-cluster
/// subgraph is transparent (the recursion descends into it).  A node claimed
/// by two non-nested clusters keeps the FIRST claim and reports the second,
/// the `Error: node "%s" belongs to two non-nested clusters "%s" and "%s"`
/// line (ccomps.c:267-273) — the reference renders on, rc 0.
fn derive_clusters(
    g: &Graph,
    path: &[usize],
    dnodes: &mut Vec<DNode>,
    dn_name: &mut Vec<String>,
    owner: &mut [Option<usize>],
    warn: &mut impl FnMut(String),
) {
    for i in 0..g.subgraph(path).subgraphs.len() {
        let mut child = path.to_vec();
        child.push(i);
        if is_cluster(g, &child) {
            let dn = dnodes.len();
            let cname = g.subgraph(&child).name.clone();
            dnodes.push(DNode::Cluster(child.clone()));
            dn_name.push(cname.clone());
            for (id, _) in g.iter_local_nodes(&child) {
                if let Some(prev) = owner[id] {
                    warn(format!(
                        "Error: node \"{}\" belongs to two non-nested clusters \"{}\" and \"{}\"\n",
                        g.node(id).name,
                        cname,
                        dn_name[prev]
                    ));
                }
                owner[id] = Some(dn);
            }
        } else {
            derive_clusters(g, &child, dnodes, dn_name, owner, warn);
        }
    }
}

/// `cccomps` (ccomps.c:437-499), decomposition half: the components of the
/// derived graph where nodes are joined by an edge OR by sharing a top-level
/// cluster.  `doDot` needs only the COUNT (dotinit.c:465-472 branches on
/// `ncc == 1`), but the members ride along for the pack wave.
///
/// The component SUBGRAPHS C creates (`agsubg(g, name, 1)` plus
/// `unionNodes`/`node_induce`/`subGInduce`) are deliberately not built here:
/// every one of them is deleted again at dotinit.c:501-504, so the model
/// never shows them.  Building them is the multi-component pack wave's job.
pub fn cccomps(g: &Graph, warn: &mut impl FnMut(String)) -> Vec<CcComponent> {
    if g.iter_nodes().count() == 0 {
        return Vec::new();
    }
    let n = g.iter_nodes().count();
    let mut dnodes: Vec<DNode> = Vec::new();
    let mut dn_name: Vec<String> = Vec::new();
    let mut owner: Vec<Option<usize>> = vec![None; n];
    derive_clusters(g, &[], &mut dnodes, &mut dn_name, &mut owner, warn);
    // `for (n = agfstnode(g); n; n = agnxtnode(g, n)) if (dnodeOf(n)) continue;`
    for (id, node) in g.iter_nodes() {
        if owner[id].is_none() {
            let dn = dnodes.len();
            dnodes.push(DNode::Node(id));
            dn_name.push(node.name.clone());
            owner[id] = Some(dn);
        }
    }
    // `for (n = agfstnode(g); ...) for (e = agfstout(g, n); ...)`: an
    // undirected dg edge per (tail, head) class; `hd > tl` only picks the
    // stored direction, the graph is strict-undirected (ccomps.c:288-298)
    let mut pair_seen: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    let mut dedges: Vec<(usize, usize)> = Vec::new();
    for (id, _) in g.iter_nodes() {
        let mut out: Vec<usize> = (0..g.subgraph(&[]).edges.len())
            .filter(|&e| g.subgraph(&[]).edges[e].tail == id)
            .collect();
        out.sort_by_key(|&e| (g.subgraph(&[]).edges[e].head, e));
        for e in out {
            let hd = owner[g.subgraph(&[]).edges[e].head].expect("every node is derived");
            let tl = owner[id].expect("every node is derived");
            if hd == tl {
                continue;
            }
            let key = if hd < tl { (hd, tl) } else { (tl, hd) };
            if pair_seen.insert(key) {
                dedges.push(key);
            }
        }
    }
    // adjacency in `agfstedge` order: out first, then in, each by
    // (other AGSEQ, edge AGSEQ) — the derived node's seq is its index
    let mut adj: Vec<Vec<(usize, usize)>> = vec![Vec::new(); dnodes.len()];
    for (ei, &(a, b)) in dedges.iter().enumerate() {
        adj[a].push((b, ei));
        adj[b].push((a, ei));
    }
    for list in adj.iter_mut() {
        list.sort_unstable_by_key(|&(other, e)| (other, e));
    }
    // the LIFO walk of `dfs` (ccomps.c:63-81) with mark-on-push
    let mut marked = vec![false; dnodes.len()];
    let mut comps: Vec<CcComponent> = Vec::new();
    for start in 0..dnodes.len() {
        if marked[start] {
            continue;
        }
        let mut stack = vec![start];
        marked[start] = true;
        let mut pop_order: Vec<usize> = Vec::new();
        while let Some(dn) = stack.pop() {
            pop_order.push(dn);
            for &(other, _) in &adj[dn] {
                if !marked[other] {
                    marked[other] = true;
                    stack.push(other);
                }
            }
        }
        // `unionNodes` (ccomps.c:322-335)
        let mut members: Vec<NodeId> = Vec::new();
        for dn in pop_order {
            match &dnodes[dn] {
                DNode::Node(id) => members.push(*id),
                DNode::Cluster(path) => {
                    members.extend(g.iter_local_nodes(path).map(|(id, _)| id));
                }
            }
        }
        comps.push(CcComponent { members });
    }
    comps
}
