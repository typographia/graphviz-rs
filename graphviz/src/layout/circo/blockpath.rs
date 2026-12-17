//! The block layout (blockpath.c, 643 lines): `block_graph`'s induced edge
use super::blocktree::Block;
use super::{CompView, Derived, NEIGHBOR_F, PATH_F, VISITED_F};
use crate::common::glibc_qsort;
use crate::layout::twopi::init::Tables;
const CROSS_ITER: i32 = 10;
pub(crate) struct ScopeAdj {
    pub out: Vec<Vec<(u32, u32)>>,
    pub inn: Vec<Vec<(u32, u32)>>,
}
impl ScopeAdj {
    pub(crate) fn new(n: usize, dg: &Derived, edges: impl Iterator<Item = u32>) -> Self {
        let mut out: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
        let mut inn: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
        for e in edges {
            let de = &dg.edges[e as usize];
            out[de.tail as usize].push((e, de.head));
            inn[de.head as usize].push((e, de.tail));
        }
        for l in out.iter_mut() {
            crate::common::sort::sort_by_key(&mut *l, &mut |&(e, other)| (other, e));
        }
        for l in inn.iter_mut() {
            crate::common::sort::sort_by_key(&mut *l, &mut |&(e, other)| (other, e));
        }
        ScopeAdj { out, inn }
    }
    pub(crate) fn out_of(&self, n: u32) -> &[(u32, u32)] {
        &self.out[n as usize]
    }
    pub(crate) fn in_of(&self, n: u32) -> &[(u32, u32)] {
        &self.inn[n as usize]
    }
    pub(crate) fn fst_edge(&self, n: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.out[n as usize]
            .iter()
            .copied()
            .chain(self.inn[n as usize].iter().copied())
    }
}
pub(crate) fn block_graph(dg: &Derived, view: &CompView, blocks: &mut [Block], sn: u32) {
    let members = blocks[sn as usize].members.clone();
    for &m in &members {
        for &(e, head) in view.out_of(m) {
            if dg.nodes[head as usize].block == Some(sn) {
                blocks[sn as usize].edges.push(e);
            }
        }
    }
}
pub(crate) fn layout_block(
    dg: &mut Derived,
    view: &CompView,
    blocks: &mut [Block],
    sn: u32,
    min_dist: f64,
    state: &mut super::blocktree::CircState,
    rows: &Tables,
) -> Vec<u32> {
    block_graph(dg, view, blocks, sn);
    let block_edges: Vec<u32> = blocks[sn as usize].edges.clone();
    let members: Vec<u32> = blocks[sn as usize].members.clone();
    let n_all = dg.nodes.len();
    let skeleton_edges = remove_pair_edges(dg, &members, &block_edges);
    let tree_edges = {
        let skel = ScopeAdj::new(n_all, dg, skeleton_edges.iter().copied());
        spanning_tree(dg, &members, &skel, state)
    };
    let tree = ScopeAdj::new(n_all, dg, tree_edges.iter().copied());
    let mut longest_path = find_longest_path(dg, &members, &tree);
    let block_scope = ScopeAdj::new(n_all, dg, block_edges.iter().copied());
    place_residual_nodes(dg, &members, &block_scope, &mut longest_path);
    longest_path = reduce_edge_crossings(dg, &members, &block_scope, &block_edges, longest_path);
    let n_len = longest_path.len();
    let largest_node = largest_nodesize(dg, rows, &longest_path);
    let radius: f64 = if n_len == 1 {
        0.0
    } else {
        (n_len as f64) * (min_dist + largest_node) / (2.0 * std::f64::consts::PI)
    };
    for item in 0..longest_path.len() {
        let dn = longest_path[item];
        if dg.nodes[dn as usize].flags & super::PARENT_F != 0 {
            realign_nodelist(&mut longest_path, item);
            break;
        }
    }
    let mut k: i32 = 0;
    for item in 0..longest_path.len() {
        let dn = longest_path[item];
        let node = &mut dg.nodes[dn as usize];
        node.position = k;
        node.psi = 0.0;
        let theta = (k as f64) * (2.0 * std::f64::consts::PI / (n_len as f64));
        node.pos = (radius * theta.cos(), radius * theta.sin());
        k += 1;
    }
    let b = &mut blocks[sn as usize];
    b.radius = if n_len == 1 {
        largest_node / 2.0
    } else {
        radius
    };
    b.rad0 = b.radius;
    b.parent_pos = -1.0;
    longest_path
}
fn largest_nodesize(dg: &Derived, rows: &Tables, list: &[u32]) -> f64 {
    let mut size = 0.0f64;
    for &dn in list {
        let orig = dg.nodes[dn as usize].orig;
        let w = rows.nodes[orig].width_in;
        if w > size {
            size = w;
        }
        let h = rows.nodes[orig].height_in;
        if h > size {
            size = h;
        }
    }
    size
}
struct CloneWork {
    deg: Vec<i32>,
    alive: Vec<bool>,
    edges: Vec<(u32, u32)>,
    orige: Vec<Option<u32>>,
    out: Vec<Vec<(u32, u32)>>,
    inn: Vec<Vec<(u32, u32)>>,
}
impl CloneWork {
    fn new(dg: &Derived, members: &[u32], block_edges: &[u32]) -> Self {
        let mut clone_of = vec![0u32; dg.nodes.len()];
        for (k, &m) in members.iter().enumerate() {
            clone_of[m as usize] = k as u32;
        }
        let mut deg = vec![0i32; members.len()];
        let mut edges = Vec::with_capacity(block_edges.len());
        let mut orige = Vec::with_capacity(block_edges.len());
        let mut out: Vec<Vec<(u32, u32)>> = vec![Vec::new(); members.len()];
        let mut inn: Vec<Vec<(u32, u32)>> = vec![Vec::new(); members.len()];
        for (i, &e) in block_edges.iter().enumerate() {
            let de = &dg.edges[e as usize];
            let t = clone_of[de.tail as usize];
            let h = clone_of[de.head as usize];
            edges.push((t, h));
            orige.push(Some(e));
            deg[t as usize] += 1;
            deg[h as usize] += 1;
            out[t as usize].push((i as u32, h));
            inn[h as usize].push((i as u32, t));
        }
        for l in out.iter_mut() {
            crate::common::sort::sort_by_key(&mut *l, &mut |&(e, other)| (other, e));
        }
        for l in inn.iter_mut() {
            crate::common::sort::sort_by_key(&mut *l, &mut |&(e, other)| (other, e));
        }
        CloneWork {
            deg,
            alive: vec![true; members.len()],
            edges,
            orige,
            out,
            inn,
        }
    }
    fn fst_edge(&self, k: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.out[k as usize]
            .iter()
            .copied()
            .chain(self.inn[k as usize].iter().copied())
    }
    fn create_edge(&mut self, t: u32, h: u32) {
        let e = self.edges.len() as u32;
        self.edges.push((t, h));
        self.orige.push(None);
        self.deg[t as usize] += 1;
        self.deg[h as usize] += 1;
        let pos_out = self.out[t as usize]
            .binary_search_by_key(&(h, e), |&(fe, other)| (other, fe))
            .unwrap_or_else(|p| p);
        self.out[t as usize].insert(pos_out, (e, h));
        let pos_in = self.inn[h as usize]
            .binary_search_by_key(&(t, e), |&(fe, other)| (other, fe))
            .unwrap_or_else(|p| p);
        self.inn[h as usize].insert(pos_in, (e, t));
    }
    fn delete_node(&mut self, k: u32) {
        self.alive[k as usize] = false;
        let incident: Vec<(u32, u32, bool)> = self.out[k as usize]
            .iter()
            .map(|&(e, h)| (e, h, true))
            .chain(self.inn[k as usize].iter().map(|&(e, t)| (e, t, false)))
            .collect_vec();
        for (e, other, is_out) in incident {
            if is_out {
                self.out[k as usize].clear();
                self.inn[other as usize].retain(|&(fe, _)| fe != e);
            } else {
                self.inn[k as usize].clear();
                self.out[other as usize].retain(|&(fe, _)| fe != e);
            }
        }
    }
}
fn remove_pair_edges(dg: &mut Derived, members: &[u32], block_edges: &[u32]) -> Vec<u32> {
    let mut skel_deleted: crate::common::fxhash::FxHashSet<u32> =
        crate::common::fxhash::FxHashSet::default();
    let mut g = CloneWork::new(dg, members, block_edges);
    let node_count = members.len() as i32;
    let mut dl: Vec<u32> = (0..members.len() as u32).collect_vec();
    sort_deglist(&mut dl, &g.deg);
    let mut counter = 0;
    while counter < node_count - 3 {
        counter += 1;
        let currnode = dl
            .pop()
            .expect("the degree list holds every live node until its own round");
        for (_, adj) in g.fst_edge(currnode) {
            list_remove(&mut dl, adj);
        }
        find_pair_edges(dg, &mut g, currnode, &mut skel_deleted);
        for &(_, adj) in g.out[currnode as usize]
            .iter()
            .chain(&g.inn[currnode as usize])
        {
            g.deg[adj as usize] -= 1;
            dl.push(adj);
        }
        sort_deglist(&mut dl, &g.deg);
        g.delete_node(currnode);
    }
    block_edges
        .iter()
        .copied()
        .filter_collect(|e| !skel_deleted.contains(e))
}
fn sort_deglist(dl: &mut [u32], deg: &[i32]) {
    glibc_qsort::glibc_qsort(dl, |a: &u32, b: &u32| {
        let (da, db) = (deg[*a as usize], deg[*b as usize]);
        if da < db {
            1
        } else if da > db {
            -1
        } else {
            0
        }
    });
}
fn list_remove(dl: &mut Vec<u32>, v: u32) {
    if let Some(p) = dl.iter().position(|&x| x == v) {
        dl.remove(p);
    }
}
fn find_pair_edges(
    dg: &Derived,
    g: &mut CloneWork,
    k: u32,
    skel_deleted: &mut crate::common::fxhash::FxHashSet<u32>,
) {
    let _ = dg;
    let mut edge_cnt = 0i32;
    let node_degree = g.deg[k as usize];
    let mut neighbors_with: Vec<u32> = Vec::new();
    let mut neighbors_without: Vec<u32> = Vec::new();
    let out = &g.out;
    let inn = &g.inn;
    let orige = &mut g.orige;
    for &(e, n1) in out[k as usize].iter().chain(&inn[k as usize]) {
        let mut has_pair_edge = false;
        for &(ep, n2) in out[k as usize].iter().chain(&inn[k as usize]) {
            if ep == e {
                continue;
            }
            let ex = out[n1 as usize]
                .iter()
                .find(|&&(_, other)| other == n2)
                .map(|&(id, _)| id)
                .or_else(|| {
                    inn[n1 as usize]
                        .iter()
                        .find(|&&(_, other)| other == n2)
                        .map(|&(id, _)| id)
                });
            if let Some(ex) = ex {
                has_pair_edge = true;
                if n1 < n2 {
                    edge_cnt += 1;
                    if let Some(oe) = orige[ex as usize] {
                        skel_deleted.insert(oe);
                        orige[ex as usize] = None;
                    }
                }
            }
        }
        if has_pair_edge {
            neighbors_with.push(n1);
        } else {
            neighbors_without.push(n1);
        }
    }
    let diff = node_degree - 1 - edge_cnt;
    if diff > 0 {
        let nw_len = neighbors_without.len();
        if (diff as usize) < nw_len {
            let mut diff = diff;
            let mut mark = 0usize;
            while mark + 1 < nw_len {
                let tp = neighbors_without[mark];
                let hp = neighbors_without[mark + 1];
                g.create_edge(tp, hp);
                diff -= 1;
                mark += 2;
            }
            let mut mark = 2usize;
            while diff > 0 {
                let tp = neighbors_without[0];
                let hp = neighbors_without[mark];
                g.create_edge(tp, hp);
                mark += 1;
                diff -= 1;
            }
        } else if diff as usize == nw_len {
            let tp = neighbors_with.first().copied();
            for &hp in &neighbors_without {
                match tp {
                    Some(t) => g.create_edge(t, hp),
                    None => unreachable!("blockpath.c:166 the NULL-tp arm needs edge_cnt = -1"),
                }
            }
        }
    }
}
fn spanning_tree(
    dg: &mut Derived,
    members: &[u32],
    skel: &ScopeAdj,
    state: &mut super::blocktree::CircState,
) -> Vec<u32> {
    state.spanning_tree_count += 1;
    for &m in members {
        let node = &mut dg.nodes[m as usize];
        node.dist_one = 0;
        node.dist_two = 0;
        node.flags &= !VISITED_F;
    }
    let mut tree_edges: Vec<u32> = Vec::new();
    for &m in members {
        if dg.nodes[m as usize].flags & VISITED_F == 0 {
            dg.nodes[m as usize].tparent = None;
            dfs_span(dg, skel, m, &mut tree_edges);
        }
    }
    tree_edges
}
fn dfs_span(dg: &mut Derived, skel: &ScopeAdj, n: u32, tree_edges: &mut Vec<u32>) {
    dg.nodes[n as usize].flags |= VISITED_F;
    for (e, neighbor) in skel.fst_edge(n) {
        if dg.nodes[neighbor as usize].flags & VISITED_F == 0 {
            tree_edges.push(e);
            dg.nodes[neighbor as usize].tparent = Some(n);
            dfs_span(dg, skel, neighbor, tree_edges);
        }
    }
}
fn measure_distance(dg: &mut Derived, n: u32, ancestor: u32, dist: i32, change: Option<u32>) {
    let parent = match dg.nodes[ancestor as usize].tparent {
        Some(p) => p,
        None => return,
    };
    let dist = dist + 1;
    let mut change = change;
    if dg.nodes[parent as usize].dist_one == 0 {
        dg.nodes[parent as usize].leaf_one = Some(n);
        dg.nodes[parent as usize].dist_one = dist;
    } else if dist > dg.nodes[parent as usize].dist_one {
        if dg.nodes[parent as usize].leaf_one != change {
            if dg.nodes[parent as usize].dist_two == 0
                || dg.nodes[parent as usize].leaf_two != change
            {
                change = dg.nodes[parent as usize].leaf_one;
            }
            dg.nodes[parent as usize].leaf_two = dg.nodes[parent as usize].leaf_one;
            dg.nodes[parent as usize].dist_two = dg.nodes[parent as usize].dist_one;
        }
        dg.nodes[parent as usize].leaf_one = Some(n);
        dg.nodes[parent as usize].dist_one = dist;
    } else if dist > dg.nodes[parent as usize].dist_two {
        dg.nodes[parent as usize].leaf_two = Some(n);
        dg.nodes[parent as usize].dist_two = dist;
        return;
    } else {
        return;
    }
    measure_distance(dg, n, parent, dist, change);
}
fn find_longest_path(dg: &mut Derived, members: &[u32], tree: &ScopeAdj) -> Vec<u32> {
    if members.len() == 1 {
        let n = members[0];
        dg.nodes[n as usize].flags |= PATH_F;
        return vec![n];
    }
    for &m in members {
        let count = tree.fst_edge(m).count();
        if count == 1 {
            measure_distance(dg, m, m, 0, None);
        }
    }
    let mut common: Option<u32> = None;
    let mut maxlength = 0i32;
    for &m in members {
        let length = dg.nodes[m as usize].dist_one + dg.nodes[m as usize].dist_two;
        if length > maxlength {
            common = Some(m);
            maxlength = length;
        }
    }
    let Some(common) = common else {
        return Vec::new();
    };
    let mut begin_path: Vec<u32> = Vec::new();
    let mut cur = dg.nodes[common as usize].leaf_one;
    while let Some(n) = cur {
        if n == common {
            break;
        }
        begin_path.push(n);
        dg.nodes[n as usize].flags |= PATH_F;
        cur = dg.nodes[n as usize].tparent;
    }
    begin_path.push(common);
    dg.nodes[common as usize].flags |= PATH_F;
    if dg.nodes[common as usize].dist_two != 0 {
        let mut end_path: Vec<u32> = Vec::new();
        let mut cur = dg.nodes[common as usize].leaf_two;
        while let Some(n) = cur {
            if n == common {
                break;
            }
            end_path.push(n);
            dg.nodes[n as usize].flags |= PATH_F;
            cur = dg.nodes[n as usize].tparent;
        }
        end_path.reverse();
        begin_path.extend(end_path);
    }
    begin_path
}
fn append_nodelist(list: &mut Vec<u32>, one: usize, n: u32) {
    assert!(
        one <= list.len(),
        "nodelist.c:22 appendNodelist's live assert: one <= LIST_SIZE"
    );
    list.insert(one, n);
}
pub(crate) fn realign_nodelist(list: &mut [u32], np: usize) {
    assert!(
        np < list.len(),
        "nodelist.c:39 realignNodelist's live assert: np < LIST_SIZE"
    );
    list.rotate_left(np);
}
fn insert_nodelist(list: &mut Vec<u32>, cn: u32, neighbor: u32, pos: i32) {
    if let Some(p) = list.iter().position(|&x| x == cn) {
        list.remove(p);
    }
    for i in 0..list.len() {
        if list[i] == neighbor {
            let at = if pos == 0 { i } else { i + 1 };
            append_nodelist(list, at, cn);
            break;
        }
    }
}
fn place_node(dg: &mut Derived, scope: &ScopeAdj, n: u32, list: &mut Vec<u32>) {
    let mut neighbors: Vec<u32> = Vec::new();
    for &(_, head) in scope.out_of(n) {
        neighbors.push(head);
        dg.nodes[head as usize].flags |= NEIGHBOR_F;
    }
    for &(_, tail) in scope.in_of(n) {
        neighbors.push(tail);
        dg.nodes[tail as usize].flags |= NEIGHBOR_F;
    }
    let mut placed = false;
    if neighbors.len() >= 2 {
        for one in 0..list.len() {
            let two = (one + 1) % list.len();
            let a = dg.nodes[list[one] as usize].flags & NEIGHBOR_F != 0;
            let b = dg.nodes[list[two] as usize].flags & NEIGHBOR_F != 0;
            if a && b {
                append_nodelist(list, one + 1, n);
                placed = true;
                break;
            }
        }
    }
    if !placed && !neighbors.is_empty() {
        for one in 0..list.len() {
            if dg.nodes[list[one] as usize].flags & NEIGHBOR_F != 0 {
                append_nodelist(list, one + 1, n);
                placed = true;
                break;
            }
        }
    }
    if !placed {
        list.push(n);
    }
    for &nb in &neighbors {
        dg.nodes[nb as usize].flags &= !NEIGHBOR_F;
    }
}
fn place_residual_nodes(dg: &mut Derived, members: &[u32], scope: &ScopeAdj, list: &mut Vec<u32>) {
    for &m in members {
        if dg.nodes[m as usize].flags & PATH_F == 0 {
            place_node(dg, scope, m, list);
        }
    }
}
fn count_all_crossings(
    dg: &mut Derived,
    scope: &ScopeAdj,
    block_edges: &[u32],
    list: &[u32],
) -> i32 {
    for &e in block_edges {
        dg.edges[e as usize].order = 0;
    }
    let mut crossings = 0i32;
    let mut order: i32 = 1;
    let mut open: crate::common::fxhash::FxHashSet<u32> =
        crate::common::fxhash::FxHashSet::default();
    for &n in list {
        for (e, _) in scope.fst_edge(n) {
            if dg.edges[e as usize].order > 0 {
                for &ep in open.iter().copied_collect().iter() {
                    let epd = &dg.edges[ep as usize];
                    if epd.order > dg.edges[e as usize].order && epd.head != n && epd.tail != n {
                        crossings += 1;
                    }
                }
            }
        }
        for (e, _) in scope.fst_edge(n) {
            if dg.edges[e as usize].order == 0 {
                dg.edges[e as usize].order = order;
                open.insert(e);
            }
        }
        order += 1;
    }
    crossings
}
fn reduce(
    dg: &mut Derived,
    members: &[u32],
    scope: &ScopeAdj,
    block_edges: &[u32],
    list: Vec<u32>,
    cnt: &mut i32,
) -> Vec<u32> {
    let mut crossings = *cnt;
    let mut list = list;
    for &curnode in members {
        let edges: Vec<u32> = scope.fst_edge(curnode).map_collect(|(e, _)| e);
        for e in edges {
            let ed = &dg.edges[e as usize];
            let neighbor = if ed.tail == curnode { ed.head } else { ed.tail };
            for j in 0..2i32 {
                let list_copy = list.clone();
                insert_nodelist(&mut list, curnode, neighbor, j);
                let new_crossings = count_all_crossings(dg, scope, block_edges, &list);
                if new_crossings < crossings {
                    crossings = new_crossings;
                    drop(list_copy);
                    if crossings == 0 {
                        *cnt = 0;
                        return list;
                    }
                } else {
                    list = list_copy;
                }
            }
        }
    }
    *cnt = crossings;
    list
}
fn reduce_edge_crossings(
    dg: &mut Derived,
    members: &[u32],
    scope: &ScopeAdj,
    block_edges: &[u32],
    list: Vec<u32>,
) -> Vec<u32> {
    let mut list = list;
    let mut crossings = count_all_crossings(dg, scope, block_edges, &list);
    if crossings == 0 {
        return list;
    }
    for _ in 0..CROSS_ITER {
        let orig_crossings = crossings;
        list = reduce(dg, members, scope, block_edges, list, &mut crossings);
        if orig_crossings == crossings || crossings == 0 {
            return list;
        }
    }
    list
}
use crate::common::iter::IteratorExt as _;
