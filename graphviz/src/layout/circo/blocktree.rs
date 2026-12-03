//! The block-cut tree (blocktree.c, 214 lines): `find_blocks`' root
//! selection (:113-137), the DFS with its verbatim order carriers (:59-111
//! — VAL/LOWVAL from `state->orderCount++` at entry, `agfstedge`/
//! `agnxtedge` walks, the once-per-edge `EDGEORDER` sign, the pop-until-e
//! block assembly, the first-non-trivial-child articulation rule, the root
//! tail arm), and `createBlocktree`'s min-VAL assembly (:143-179).
//!
//! Order carriers pinned by the joint spec (`BlockCutDfs`,
//! `BlockTreeAssembly`, `DfsRootSelection`):
//! * `orderCount` starts at 1 PER COMPONENT (circular.c:33), so VAL(root) =
//!   1; the C comment at blocktree.c:72 claiming "VAL(root) == 0" is STALE
//!   — the test is just the unvisited-zero test.
//! * every node lands in EXACTLY ONE block (`addNode` fires only when
//!   `!BLOCK(np)`); a block whose popped nodes were all claimed is never
//!   created.
//! * the articulation point joins the FIRST non-trivial child block
//!   (`!BLOCK(u) && blockSize(block) > 1`), else keeps its earlier block.
//! * `insertBlock` = FRONT, `appendBlock` = BACK; the root's own block is
//!   inserted first.
//! * the assembly scans each non-root block's members in creation order
//!   for the MINIMUM VAL (strict `<`, first wins); that node is CHILD, its
//!   PARENT gets the ISPARENT flag, and the block appends to
//!   `BLOCK(parent)->children` in blocklist order.
//!
//! The GV_DEBUG root trace (blocktree.c:133) is the Verbose + timestamped
//! clock class — unported, never in byte gates (controller ruling 7).

use super::{CompView, Derived, DEdge, PARENT_F};
use crate::cgraph::model::Graph;

/// `circ_state` (circular.h:16-25).  `block_count` threads across
/// components; `graph_copy_count`/`spanning_tree_count` restart per
/// component (circular.c:77); `order_count` = 1 per component
/// (circular.c:33).
pub(crate) struct CircState {
    pub order_count: i32,
    pub block_count: i32,
    /// `graphCopyCount` (circular.h:20) — names the `_clone_%d` graphs,
    /// internal to the derived graph; the port advances it (the C shape)
    /// but never reads it.
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub graph_copy_count: i32,
    pub spanning_tree_count: i32,
    pub min_dist: f64,
}

/// `block_t` (block.h:26-36).  `members` is the `agfstnode(sub_graph)`
/// walk — creation order (the C subgraph dict sorts by `AGSEQ`); `edges`
/// is `block_graph`'s induced set, filled at layout time (blockpath.c
/// :372-384).
pub(crate) struct Block {
    /// `CHILD` — the connection node into the parent block.
    pub child: Option<u32>,
    /// final (post-coalesce) radius.
    pub radius: f64,
    /// pre-coalesce radius (blockpath.c:622).
    pub rad0: f64,
    /// single-node parent angle; -1 = unset (blockpath.c:625).
    pub parent_pos: f64,
    /// `COALESCED_F` (block.h:54-56), set once by position()'s coalesce
    /// arm (circpos.c:384).
    pub coalesced: bool,
    /// the block's nodes, creation order.
    pub members: Vec<u32>,
    /// the induced derived-edge ids (unordered; the walks sort).
    pub edges: Vec<u32>,
    /// `circle_list` — the laid-out ring order (layout_block's return).
    pub circle_list: Vec<u32>,
    /// child blocks, `children` list order (appended in blocklist order).
    pub children: Vec<u32>,
}

impl Block {
    fn new() -> Self {
        Block {
            child: None,
            radius: 0.0,
            rad0: 0.0,
            parent_pos: -1.0,
            coalesced: false,
            members: Vec::new(),
            edges: Vec::new(),
            circle_list: Vec::new(),
            children: Vec::new(),
        }
    }

    /// `blockSize` (block.c:41-44) — `agnnodes(sub_graph)`: the members so
    /// far (the dfs's `blockSize(block) > 1` test reads the LIVE count).
    pub(crate) fn size(&self) -> usize {
        self.members.len()
    }
}

/// `createOneBlock` (circular.c:39-58): ONE block holding every component
/// node in creation order (`agsubnode` per node, `BLOCK(n) = bp`); the DFS
/// never runs on this path.  The missing `agbindrec` its sibling
/// makeBlockGraph performs is surface-free (nothing reads GD_ fields of
/// block subgraphs — spec `OneBlockAlternative`).
pub(crate) fn create_one_block(g: &Graph, dg: &mut Derived, view: &CompView) -> Block {
    let mut b = Block::new();
    // (:47) — `_block_%d` from state->blockCount++ — the name is internal
    // to dg and never observable; the counter rides in the caller.
    for &m in &view.members {
        b.members.push(m);
        dg.nodes[m as usize].block = Some(0);
    }
    let _ = g;
    b
}

/// `createBlocktree` (blocktree.c:143-179) — `find_blocks` + the min-VAL
/// assembly.  Returns all blocks and the root's index (the blocklist's
/// first entry).
pub(crate) fn create_blocktree(
    g: &Graph,
    dg: &mut Derived,
    view: &CompView,
    state: &mut CircState,
    n_root_declared: bool,
    rootname: Option<&str>,
) -> (Vec<Block>, u32) {
    // ---- find_blocks (blocktree.c:113-137) ----
    let mut root: Option<u32> = None;
    // :119-121 — `if (state->rootname) root = agfindnode(g, state->rootname)`:
    // the NAME looked up in the COMPONENT's own dict (no ancestor walk —
    // agfindnode = agnode(g, n, 0)); a declared-but-empty attr yields no
    // root here (no member carries the empty name)
    if let Some(name) = rootname {
        root = view.members.iter().copied().find(|&m| {
            g.node(dg.nodes[m as usize].orig).name == name
        });
    }
    // :122-129 — the first member whose `late_bool(ORIGN(n), N_root,
    // false)` holds (mapBool grammar via agxget — the own value or the
    // declared default; the attr==NULL arm is the declared gate)
    if root.is_none() && n_root_declared {
        for &m in &view.members {
            let orig = dg.nodes[m as usize].orig;
            if crate::common::map_bool(g.node_attr(orig, "root").unwrap_or("")) {
                root = Some(m);
                break;
            }
        }
    }
    // :131-132 — `if (!root) root = agfstnode(g)`
    let root = root.unwrap_or(view.members[0]);
    // :133 — GV_DEBUG("root = %s", ...): the Verbose + timestamped clock
    // trace, shape-match only, unported (controller ruling 7)
    // ---- the DFS (blocktree.c:135) ----
    let mut blocks: Vec<Block> = Vec::new();
    let mut bl: Vec<u32> = Vec::new(); // the blocklist (insert front / append back)
    let mut stk: Vec<u32> = Vec::new(); // the estack
    dfs(dg, view, state, root, true, &mut stk, &mut blocks, &mut bl);
    debug_assert!(stk.is_empty(), "the estack drains with the root's own pops");

    // ---- the assembly (blocktree.c:149-178) ----
    // :149-151 — root = state->bl.first ("if root chosen, will be first;
    // otherwise, just pick first as root")
    let root_ix = bl[0];
    // :155-176 — for each remaining block in LIST order: the min-VAL member
    // (strict <, ties keep the first — creation order), CHILD + the
    // ISPARENT flag on its PARENT, append to BLOCK(parent)->children
    for &b in bl.iter().skip(1) {
        let members = blocks[b as usize].members.clone();
        let mut it = members.iter();
        let first = *it.next().expect("a block is never empty");
        let mut child = first;
        let mut min = dg.nodes[first as usize].val;
        let mut parent = dg.nodes[first as usize].parent;
        for &m in it {
            if dg.nodes[m as usize].val < min {
                child = m;
                min = dg.nodes[m as usize].val;
                parent = dg.nodes[m as usize].parent;
            }
        }
        // :172 — SET_PARENT(parent): the ISPARENT flag position()/getInfo read
        if let Some(p) = parent {
            dg.nodes[p as usize].flags |= PARENT_F;
        }
        blocks[b as usize].child = Some(child);
        // :175 — appendBlock(&BLOCK(parent)->children, bp)
        if let Some(p) = parent {
            let pb = dg.nodes[p as usize]
                .block
                .expect("the connection node's parent lies in an assembled block");
            blocks[pb as usize].children.push(b);
        }
    }
    // :177 — initBlocklist(&state->bl): zeroed (the list drops here)
    (blocks, root_ix)
}

/// `dfs` (blocktree.c:59-111) — the verbatim walk.  `stk` is the estack,
/// `blocks` the block arena, `bl` the blocklist.
fn dfs(
    dg: &mut Derived,
    view: &CompView,
    state: &mut CircState,
    u: u32,
    is_root: bool,
    stk: &mut Vec<u32>,
    blocks: &mut Vec<Block>,
    bl: &mut Vec<u32>,
) {
    // :61 — LOWVAL(u) = VAL(u) = state->orderCount++ (VAL(root) = 1; the
    // stale comment at :72 notwithstanding, the test is the zero test)
    let ord = state.order_count;
    dg.nodes[u as usize].val = ord;
    dg.nodes[u as usize].low_val = ord;
    state.order_count += 1;
    // :62 — the agfstedge/agnxtedge walk (out-edges then in-edges, dict
    // order).  C reads `v = aghead(e); if (v == u) { v = agtail(e);
    // EDGEORDER(e) = -1; } else EDGEORDER(e) = 1;` — for an OUT image the
    // head is the far endpoint and the sign is +1; for an IN image (u is
    // the declared head) aghead(e) IS u, so the v == u arm fires and the
    // sign is -1.  The sign is therefore WHICH ENDPOINT IS DEEPER, and the
    // pop loop's `np = order == 1 ? aghead : agtail` reads it back.  (The
    // derived graph has no self-loops, so no walk hits the true-loop case.)
    for (e, v) in view.fst_edge(u) {
        let eref: &mut DEdge = &mut dg.edges[e as usize];
        if eref.tail == u {
            if eref.order == 0 {
                eref.order = 1;
            }
        } else if eref.order == 0 {
            eref.order = -1;
        }
        if dg.nodes[v as usize].val == 0 {
            // :73-75 — the tree arm
            dg.nodes[v as usize].parent = Some(u);
            stk.push(e);
            dfs(dg, view, state, v, false, stk, blocks, bl);
            // :76 — LOWVAL(u) = imin(LOWVAL(u), LOWVAL(v)) (gv_math.h:35)
            dg.nodes[u as usize].low_val =
                dg.nodes[u as usize].low_val.min(dg.nodes[v as usize].low_val);
            // :77 — the articulation test
            if dg.nodes[v as usize].low_val >= dg.nodes[u as usize].val {
                let mut block: Option<u32> = None;
                // :81-92 — pop until e, assembling the block
                loop {
                    let ep = stk
                        .pop()
                        .expect("the estack holds e (pushed before the recursion)");
                    // :83-86 — np = head when EDGEORDER == 1, else tail
                    let epd = &dg.edges[ep as usize];
                    let np = if epd.order == 1 { epd.head } else { epd.tail };
                    // :87-91 — addNode only when !BLOCK(np): every node
                    // lands in EXACTLY one block; the block is created on
                    // the first unclaimed node, so none is ever empty
                    if dg.nodes[np as usize].block.is_none() {
                        let b = match block {
                            Some(b) => b,
                            None => {
                                let b = blocks.len() as u32;
                                blocks.push(Block::new());
                                // :30 — `_block_%d` from state->blockCount++
                                // (makeBlockGraph); the name is internal to
                                // dg — the counter is the C shape
                                state.block_count += 1;
                                block = Some(b);
                                b
                            }
                        };
                        add_node(dg, &mut blocks[b as usize], b, np);
                    }
                    if ep == e {
                        break;
                    }
                }
                // :93-100 — the articulation placement
                if let Some(b) = block {
                    if dg.nodes[u as usize].block.is_none() && blocks[b as usize].size() > 1 {
                        add_node(dg, &mut blocks[b as usize], b, u);
                    }
                    // from here the members vec IS the creation-order walk
                    blocks[b as usize].members.sort_unstable();
                    if is_root && dg.nodes[u as usize].block == Some(b) {
                        // insertBlock — FRONT (block.c:60-69)
                        bl.insert(0, b);
                    } else {
                        // appendBlock — BACK (block.c:47-57)
                        bl.push(b);
                    }
                }
            }
        } else if dg.nodes[u as usize].parent != Some(v) {
            // :102-104 — the back-edge arm (the tree-edge-back skip relies
            // on the derived graph's strictness)
            dg.nodes[u as usize].low_val =
                dg.nodes[u as usize].low_val.min(dg.nodes[v as usize].val);
        }
    }
    // :106-110 — the root tail
    if is_root && dg.nodes[u as usize].block.is_none() {
        let b = blocks.len() as u32;
        blocks.push(Block::new());
        state.block_count += 1;
        add_node(dg, &mut blocks[b as usize], b, u);
        bl.insert(0, b);
    }
}

/// `addNode` (blocktree.c:20-24) — `agsubnode(bp->sub_graph, n, 1)` +
/// `BLOCK(n) = bp`.
fn add_node(dg: &mut Derived, b: &mut Block, b_id: u32, n: u32) {
    b.members.push(n);
    dg.nodes[n as usize].block = Some(b_id);
}
