//! The block-cut tree (blocktree.c, 214 lines): `find_blocks`' root
use super::{CompView, DEdge, Derived, PARENT_F};
use crate::cgraph::model::Graph;
pub(crate) struct CircState {
    pub order_count: i32,
    pub block_count: i32,
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub graph_copy_count: i32,
    pub spanning_tree_count: i32,
    pub min_dist: f64,
}
pub(crate) struct Block {
    pub child: Option<u32>,
    pub radius: f64,
    pub rad0: f64,
    pub parent_pos: f64,
    pub coalesced: bool,
    pub members: Vec<u32>,
    pub edges: Vec<u32>,
    pub circle_list: Vec<u32>,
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
    pub(crate) fn size(&self) -> usize {
        self.members.len()
    }
}
pub(crate) fn create_one_block(g: &Graph, dg: &mut Derived, view: &CompView) -> Block {
    let mut b = Block::new();
    for &m in &view.members {
        b.members.push(m);
        dg.nodes[m as usize].block = Some(0);
    }
    let _ = g;
    b
}
pub(crate) fn create_blocktree(
    g: &Graph,
    dg: &mut Derived,
    view: &CompView,
    state: &mut CircState,
    n_root_declared: bool,
    rootname: Option<&str>,
) -> (Vec<Block>, u32) {
    let mut root: Option<u32> = None;
    if let Some(name) = rootname {
        root = view
            .members
            .iter()
            .copied()
            .find(|&m| g.node(dg.nodes[m as usize].orig).name == name);
    }
    if root.is_none() && n_root_declared {
        for &m in &view.members {
            let orig = dg.nodes[m as usize].orig;
            if crate::common::map_bool(g.node_attr(orig, "root").unwrap_or("")) {
                root = Some(m);
                break;
            }
        }
    }
    let root = root.unwrap_or(view.members[0]);
    let mut blocks: Vec<Block> = Vec::new();
    let mut bl: Vec<u32> = Vec::new();
    let mut stk: Vec<u32> = Vec::new();
    dfs(dg, view, state, root, true, &mut stk, &mut blocks, &mut bl);
    debug_assert!(stk.is_empty(), "the estack drains with the root's own pops");
    let root_ix = bl[0];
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
        if let Some(p) = parent {
            dg.nodes[p as usize].flags |= PARENT_F;
        }
        blocks[b as usize].child = Some(child);
        if let Some(p) = parent {
            let pb = dg.nodes[p as usize]
                .block
                .expect("the connection node's parent lies in an assembled block");
            blocks[pb as usize].children.push(b);
        }
    }
    (blocks, root_ix)
}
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
    let ord = state.order_count;
    dg.nodes[u as usize].val = ord;
    dg.nodes[u as usize].low_val = ord;
    state.order_count += 1;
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
            dg.nodes[v as usize].parent = Some(u);
            stk.push(e);
            dfs(dg, view, state, v, false, stk, blocks, bl);
            dg.nodes[u as usize].low_val = dg.nodes[u as usize]
                .low_val
                .min(dg.nodes[v as usize].low_val);
            if dg.nodes[v as usize].low_val >= dg.nodes[u as usize].val {
                let mut block: Option<u32> = None;
                loop {
                    let ep = stk
                        .pop()
                        .expect("the estack holds e (pushed before the recursion)");
                    let epd = &dg.edges[ep as usize];
                    let np = if epd.order == 1 { epd.head } else { epd.tail };
                    if dg.nodes[np as usize].block.is_none() {
                        let b = match block {
                            Some(b) => b,
                            None => {
                                let b = blocks.len() as u32;
                                blocks.push(Block::new());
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
                if let Some(b) = block {
                    if dg.nodes[u as usize].block.is_none() && blocks[b as usize].size() > 1 {
                        add_node(dg, &mut blocks[b as usize], b, u);
                    }
                    crate::common::sort::sort(&mut blocks[b as usize].members);
                    if is_root && dg.nodes[u as usize].block == Some(b) {
                        bl.insert(0, b);
                    } else {
                        bl.push(b);
                    }
                }
            }
        } else if dg.nodes[u as usize].parent != Some(v) {
            dg.nodes[u as usize].low_val =
                dg.nodes[u as usize].low_val.min(dg.nodes[v as usize].val);
        }
    }
    if is_root && dg.nodes[u as usize].block.is_none() {
        let b = blocks.len() as u32;
        blocks.push(Block::new());
        state.block_count += 1;
        add_node(dg, &mut blocks[b as usize], b, u);
        bl.insert(0, b);
    }
}
fn add_node(dg: &mut Derived, b: &mut Block, b_id: u32, n: u32) {
    b.members.push(n);
    dg.nodes[n as usize].block = Some(b_id);
}
