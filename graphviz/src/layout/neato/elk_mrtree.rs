//! ELK 0.12.0 Mr. Tree layout engine (elk.mrtree).
#![cfg_attr(not(feature = "layout-elk-graph"), allow(dead_code, unused_imports))]
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::neato::elk_common::{
    self, Spacing, V2, fail, node_attr_i64, node_sizes_pt, opt_bool, opt_enum, opt_f64_min,
    opt_i64, opt_i64_min, padding, supply_routes,
};
use std::cmp::Ordering;

const ANCHOR: &str = "layout/elk-mrtree";

#[derive(Clone)]
struct TNode {
    origin: Option<usize>,
    size: V2,
    actual_w: f64,
    actual_h: f64,
    position: V2,
    priority: i32,
    position_constraint: i64,
    outgoing: Vec<usize>,
    incoming: Vec<usize>,
    root: bool,
    dummy: bool,
    fan: i64,
    descendants: i64,
    position_index: i64,
    left_neighbor: Option<usize>,
    right_neighbor: Option<usize>,
    left_sibling: Option<usize>,
    right_sibling: Option<usize>,
    prelim: f64,
    modifier: f64,
    level_height: f64,
    tree_level: usize,
    level_min: f64,
    level_max: f64,
    compact_constraints: Vec<usize>,
    compact_level_ascension: bool,
    x_coord: i64,
    y_coord: i64,
}

impl TNode {
    fn leaf(&self) -> bool {
        self.outgoing.is_empty()
    }
}

#[derive(Clone)]
struct TEdge {
    origin: Option<usize>,
    source: usize,
    target: usize,
    bend_points: Vec<V2>,
}

#[derive(Clone)]
struct TGraph {
    nodes: Vec<TNode>,
    edges: Vec<TEdge>,
    padding: Spacing,
    spacing: f64,
    spacing_edge_node: f64,
    edge_end_texture_length: f64,
    aspect_ratio: f64,
    search_order: String,
    weighting: String,
    direction: String,
    edge_routing_mode: String,
    compaction: bool,
    graph_min: V2,
    graph_max: V2,
}

#[derive(Clone, Default)]
struct TComp {
    nodes: Vec<usize>,
    edges: Vec<usize>,
}

struct MrOpts {
    padding: Spacing,
    spacing: f64,
    spacing_edge_node: f64,
    edge_end_texture_length: f64,
    aspect: f64,
    separate: bool,
    search_order: String,
    weighting: String,
    direction: String,
    edge_routing_mode: String,
    compaction: bool,
    priority: i64,
    position_constraint: i64,
}

fn parse_opts(g: &Graph) -> Result<MrOpts, LayoutFailure> {
    let raw_dir = elk_common::graph_str(g, "elk.direction")
        .or_else(|| elk_common::graph_str(g, "direction"))
        .unwrap_or("UNDEFINED");
    let direction = match raw_dir.trim().to_ascii_uppercase().as_str() {
        "UNDEFINED" | "DOWN" | "TB" => "DOWN".to_string(),
        "UP" | "BT" => "UP".to_string(),
        "LEFT" | "RL" => "LEFT".to_string(),
        "RIGHT" | "LR" => "RIGHT".to_string(),
        other => {
            return Err(fail(
                ANCHOR,
                format!("direction '{other}' is not one of DOWN, UP, LEFT, RIGHT, TB, BT, LR, RL"),
            ));
        }
    };
    Ok(MrOpts {
        padding: padding(g, 20.0, ANCHOR)?,
        spacing: opt_f64_min(g, "elk.spacing.nodeNode", 20.0, 0.0, ANCHOR)?,
        spacing_edge_node: opt_f64_min(g, "elk.spacing.edgeNode", 3.0, 0.0, ANCHOR)?,
        edge_end_texture_length: opt_f64_min(
            g,
            "elk.mrtree.edgeEndTextureLength",
            7.0,
            0.0,
            ANCHOR,
        )?,
        aspect: opt_f64_min(g, "elk.aspectRatio", 1.6, 0.0, ANCHOR)?,
        separate: opt_bool(g, "elk.separateConnectedComponents", true, ANCHOR)?,
        search_order: opt_enum(g, "elk.mrtree.searchOrder", "DFS", &["DFS", "BFS"], ANCHOR)?,
        weighting: opt_enum(
            g,
            "elk.mrtree.weighting",
            "MODEL_ORDER",
            &["MODEL_ORDER", "DESCENDANTS", "FAN", "CONSTRAINT"],
            ANCHOR,
        )?,
        direction,
        edge_routing_mode: opt_enum(
            g,
            "elk.mrtree.edgeRoutingMode",
            "AVOID_OVERLAP",
            &["NONE", "MIDDLE_TO_MIDDLE", "AVOID_OVERLAP"],
            ANCHOR,
        )?,
        compaction: opt_bool(g, "elk.mrtree.compaction", false, ANCHOR)?,
        priority: opt_i64(g, "elk.priority", 1, ANCHOR)?,
        position_constraint: opt_i64_min(g, "elk.mrtree.positionConstraint", -1, -1, ANCHOR)?,
    })
}

fn import_graph(g: &Graph, nlist: &[usize], opts: &MrOpts) -> TGraph {
    let n = nlist.len();
    let (w, h) = node_sizes_pt(g, nlist);
    let mut nodes = Vec::with_capacity(n);
    for i in 0..n {
        let (tlx, tly) = elk_common::input_top_left_pt(g, nlist[i], i, &w, &h);
        let center = V2::new(tlx + w[i] / 2.0, tly + h[i] / 2.0);
        let priority = node_attr_i64(g, nlist[i], "elk.priority", opts.priority) as i32;
        let position_constraint = node_attr_i64(
            g,
            nlist[i],
            "elk.mrtree.positionConstraint",
            opts.position_constraint,
        );
        nodes.push(TNode {
            origin: Some(nlist[i]),
            size: V2::new(w[i].max(1.0), h[i].max(1.0)),
            actual_w: w[i],
            actual_h: h[i],
            position: center,
            priority,
            position_constraint,
            outgoing: Vec::new(),
            incoming: Vec::new(),
            root: false,
            dummy: false,
            fan: 0,
            descendants: 0,
            position_index: 0,
            left_neighbor: None,
            right_neighbor: None,
            left_sibling: None,
            right_sibling: None,
            prelim: 0.0,
            modifier: 0.0,
            level_height: 0.0,
            tree_level: 0,
            level_min: 0.0,
            level_max: 0.0,
            compact_constraints: Vec::new(),
            compact_level_ascension: false,
            x_coord: 0,
            y_coord: 0,
        });
    }
    let mut index = std::collections::HashMap::with_capacity(n);
    for (i, &id) in nlist.iter().enumerate() {
        index.insert(id, i);
    }
    let mut edges: Vec<TEdge> = Vec::new();
    for source_i in 0..n {
        let source_id = nlist[source_i];
        for (ge_idx, ge) in g.edges.iter().enumerate() {
            if ge.tail != source_id {
                continue;
            }
            let Some(&target_i) = index.get(&ge.head) else {
                continue;
            };
            if target_i == source_i {
                continue;
            }
            let eid = edges.len();
            edges.push(TEdge {
                origin: Some(ge_idx),
                source: source_i,
                target: target_i,
                bend_points: Vec::new(),
            });
            nodes[source_i].outgoing.push(eid);
            nodes[target_i].incoming.push(eid);
        }
    }
    TGraph {
        nodes,
        edges,
        padding: opts.padding,
        spacing: opts.spacing,
        spacing_edge_node: opts.spacing_edge_node,
        edge_end_texture_length: opts.edge_end_texture_length,
        aspect_ratio: opts.aspect,
        search_order: opts.search_order.clone(),
        weighting: opts.weighting.clone(),
        direction: opts.direction.clone(),
        edge_routing_mode: opts.edge_routing_mode.clone(),
        compaction: opts.compaction,
        graph_min: V2::default(),
        graph_max: V2::default(),
    }
}

impl TGraph {
    fn children(&self, node: usize) -> Vec<usize> {
        self.nodes[node]
            .outgoing
            .iter()
            .map(|&e| self.edges[e].target)
            .collect()
    }
    fn parent(&self, node: usize) -> Option<usize> {
        self.nodes[node]
            .incoming
            .first()
            .map(|&e| self.edges[e].source)
    }
    fn new_dummy_node(&mut self, comp: &mut TComp) -> usize {
        let nid = self.nodes.len();
        self.nodes.push(TNode {
            origin: None,
            size: V2::default(),
            actual_w: 0.0,
            actual_h: 0.0,
            position: V2::default(),
            priority: 1,
            position_constraint: -1,
            outgoing: Vec::new(),
            incoming: Vec::new(),
            root: true,
            dummy: true,
            fan: 0,
            descendants: 0,
            position_index: 0,
            left_neighbor: None,
            right_neighbor: None,
            left_sibling: None,
            right_sibling: None,
            prelim: 0.0,
            modifier: 0.0,
            level_height: 0.0,
            tree_level: 0,
            level_min: 0.0,
            level_max: 0.0,
            compact_constraints: Vec::new(),
            compact_level_ascension: false,
            x_coord: 0,
            y_coord: 0,
        });
        comp.nodes.push(nid);
        nid
    }
    fn add_dummy_child(&mut self, comp: &mut TComp, parent: usize, child: usize) {
        let eid = self.edges.len();
        self.edges.push(TEdge {
            origin: None,
            source: parent,
            target: child,
            bend_points: Vec::new(),
        });
        self.nodes[parent].outgoing.push(eid);
        self.nodes[child].incoming.push(eid);
        comp.edges.push(eid);
    }
    fn split_components(&self, separate: bool) -> Vec<TComp> {
        if !separate || self.nodes.is_empty() {
            return vec![TComp {
                nodes: (0..self.nodes.len()).collect(),
                edges: (0..self.edges.len()).collect(),
            }];
        }
        let mut incidence: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for (ei, e) in self.edges.iter().enumerate() {
            incidence[e.source].push(ei);
            incidence[e.target].push(ei);
        }
        let mut visited = vec![false; self.nodes.len()];
        let mut components: Vec<TComp> = Vec::new();
        fn visit(
            node: usize,
            visited: &mut [bool],
            comp: &mut TComp,
            edges: &[TEdge],
            incidence: &[Vec<usize>],
        ) {
            if visited[node] {
                return;
            }
            visited[node] = true;
            comp.nodes.push(node);
            for &ei in &incidence[node] {
                let edge = &edges[ei];
                if edge.source != node {
                    visit(edge.source, visited, comp, edges, incidence);
                }
                if edge.target != node {
                    visit(edge.target, visited, comp, edges, incidence);
                }
                if !comp.edges.contains(&ei) {
                    comp.edges.push(ei);
                }
            }
        }
        for node in 0..self.nodes.len() {
            if visited[node] {
                continue;
            }
            let mut comp = TComp::default();
            visit(node, &mut visited, &mut comp, &self.edges, &incidence);
            components.push(comp);
        }
        components
    }
    fn treeify(&mut self, comp: &mut TComp) {
        let local: std::collections::HashMap<usize, usize> = comp
            .nodes
            .iter()
            .enumerate()
            .map(|(i, &nid)| (nid, i))
            .collect();
        let mut visited = vec![0u8; comp.nodes.len()];
        let mut eliminated: Vec<usize> = Vec::new();
        let node_list = comp.nodes.clone();
        fn dfs(
            node: usize,
            nodes: &mut [TNode],
            edges: &[TEdge],
            local: &std::collections::HashMap<usize, usize>,
            visited: &mut [u8],
            eliminated: &mut Vec<usize>,
        ) {
            visited[local[&node]] = 1;
            let outgoing = nodes[node].outgoing.clone();
            for ei in outgoing {
                let target = edges[ei].target;
                match visited[local[&target]] {
                    1 => eliminated.push(ei),
                    2 => visited[local[&target]] = 1,
                    _ => dfs(target, nodes, edges, local, visited, eliminated),
                }
            }
        }
        fn bfs(
            start: usize,
            nodes: &mut [TNode],
            edges: &[TEdge],
            local: &std::collections::HashMap<usize, usize>,
            visited: &mut [u8],
            eliminated: &mut Vec<usize>,
        ) {
            let mut queue = vec![start];
            let mut head = 0usize;
            while head < queue.len() {
                let node = queue[head];
                head += 1;
                visited[local[&node]] = 1;
                let outgoing = nodes[node].outgoing.clone();
                for ei in outgoing {
                    let target = edges[ei].target;
                    match visited[local[&target]] {
                        1 => eliminated.push(ei),
                        2 => visited[local[&target]] = 1,
                        _ => queue.push(target),
                    }
                }
            }
        }
        for &node in &node_list {
            if visited[local[&node]] != 0 {
                continue;
            }
            if self.search_order == "BFS" {
                bfs(
                    node,
                    &mut self.nodes,
                    &self.edges,
                    &local,
                    &mut visited,
                    &mut eliminated,
                );
            } else {
                dfs(
                    node,
                    &mut self.nodes,
                    &self.edges,
                    &local,
                    &mut visited,
                    &mut eliminated,
                );
            }
            visited[local[&node]] = 2;
        }
        for ei in eliminated {
            let s = self.edges[ei].source;
            let t = self.edges[ei].target;
            if let Some(pos) = self.nodes[s].outgoing.iter().position(|&e| e == ei) {
                self.nodes[s].outgoing.remove(pos);
            }
            if let Some(pos) = self.nodes[t].incoming.iter().position(|&e| e == ei) {
                self.nodes[t].incoming.remove(pos);
            }
        }
    }
    fn ensure_root(&mut self, comp: &mut TComp) -> usize {
        let mut roots: Vec<usize> = Vec::new();
        for &nid in &comp.nodes {
            self.nodes[nid].root = false;
            if self.nodes[nid].incoming.is_empty() {
                self.nodes[nid].root = true;
                roots.push(nid);
            }
        }
        match roots.len() {
            0 => self.new_dummy_node(comp),
            1 => roots[0],
            _ => {
                let root = self.new_dummy_node(comp);
                for child in roots {
                    self.nodes[child].root = false;
                    self.add_dummy_child(comp, root, child);
                }
                root
            }
        }
    }
    fn compute_fan(&mut self, node: usize) -> Vec<i64> {
        let mut levels = vec![1i64];
        for child in self.children(node) {
            let child_levels = self.compute_fan(child);
            for (depth, &count) in child_levels.iter().enumerate() {
                if levels.len() <= depth + 1 {
                    levels.resize(depth + 2, 0);
                }
                levels[depth + 1] += count;
            }
        }
        self.nodes[node].descendants = levels.iter().sum();
        self.nodes[node].fan = levels.iter().skip(1).copied().max().unwrap_or(0);
        levels
    }
    fn compute_tree_levels(&mut self, root: usize) {
        let mut level = vec![root];
        let mut depth = 0usize;
        while !level.is_empty() {
            let mut next = Vec::new();
            for &node in &level {
                self.nodes[node].tree_level = depth;
                next.extend(self.children(node));
            }
            level = next;
            depth += 1;
        }
    }
    fn order_nodes(&mut self, root: usize) {
        match self.weighting.as_str() {
            "MODEL_ORDER" => {}
            "CONSTRAINT" => self.order_nodes_by_constraint(&[root]),
            _ => self.order_level(&[root]),
        }
    }
    fn weight(&self, node: usize) -> i64 {
        if self.weighting == "DESCENDANTS" {
            self.nodes[node].descendants
        } else {
            self.nodes[node].fan
        }
    }
    fn order_level(&mut self, current_in: &[usize]) {
        let mut current = current_in.to_vec();
        if current.is_empty() {
            return;
        }
        current.sort_by_key(|&n| self.weight(n));
        let mut first_leaf = current.len();
        while first_leaf > 0 && self.weight(current[first_leaf - 1]) == 0 {
            first_leaf -= 1;
        }
        let inners: Vec<usize> = current[..first_leaf].to_vec();
        let mut leaves: Vec<usize> = current[first_leaf..].to_vec();
        let mut position = 0i64;
        if inners.is_empty() {
            for leaf in leaves {
                self.nodes[leaf].position_index = position;
                position += 1;
            }
            return;
        }
        for parent in inners {
            self.nodes[parent].position_index = position;
            position += 1;
            let mut children = self.children(parent);
            self.order_level(&children);
            children.sort_by(|&a, &b| {
                self.nodes[b]
                    .position_index
                    .cmp(&self.nodes[a].position_index)
            });
            let old_out = self.nodes[parent].outgoing.clone();
            let mut reordered = Vec::new();
            for &child in &children {
                for &e in &old_out {
                    if self.edges[e].target == child {
                        reordered.push(e);
                    }
                }
            }
            self.nodes[parent].outgoing = reordered;
            let mut fill_gap = self.nodes[parent].outgoing.len();
            let mut index = leaves.len();
            while index > 0 && fill_gap > 0 {
                index -= 1;
                if self.weight(leaves[index]) != 0 {
                    break;
                }
                self.nodes[leaves[index]].position_index = position;
                position += 1;
                fill_gap -= 1;
                leaves.remove(index);
            }
        }
    }
    fn order_nodes_by_constraint(&mut self, current: &[usize]) {
        if current.is_empty() {
            return;
        }
        let mut undefined = Vec::new();
        let mut in_bounds = Vec::new();
        let mut out_of_bounds = Vec::new();
        for &node in current {
            let p = self.nodes[node].position_constraint;
            if p < 0 {
                undefined.push(node);
            } else if (p as usize) < current.len() {
                in_bounds.push(node);
            } else {
                out_of_bounds.push(node);
            }
        }
        let mut sorted: Vec<Option<usize>> = vec![None; current.len()];
        let mut index = 0usize;
        while index < in_bounds.len() {
            let node = in_bounds[index];
            let target = self.nodes[node].position_constraint;
            if target >= 0
                && (target as usize) < in_bounds.len()
                && sorted[target as usize].is_none()
            {
                sorted[target as usize] = Some(node);
                in_bounds.remove(index);
                continue;
            }
            index += 1;
        }
        while !in_bounds.is_empty() {
            let node = in_bounds.remove(0);
            let target = self.nodes[node].position_constraint;
            let mut distance = 0i64;
            loop {
                let right = target + distance;
                if right >= 0 && (right as usize) < sorted.len() && sorted[right as usize].is_none()
                {
                    sorted[right as usize] = Some(node);
                    break;
                }
                let left = target - distance;
                if left >= 0 && (left as usize) < sorted.len() && sorted[left as usize].is_none() {
                    sorted[left as usize] = Some(node);
                    break;
                }
                distance += 1;
            }
        }
        out_of_bounds.sort_by(|&a, &b| {
            self.nodes[b]
                .position_constraint
                .cmp(&self.nodes[a].position_constraint)
        });
        for index in (0..sorted.len()).rev() {
            if sorted[index].is_none() && !out_of_bounds.is_empty() {
                sorted[index] = Some(out_of_bounds.remove(0));
            }
        }
        for index in 0..sorted.len() {
            if sorted[index].is_none() && !undefined.is_empty() {
                sorted[index] = Some(undefined.remove(0));
            }
            if let Some(node) = sorted[index] {
                self.nodes[node].position_index = index as i64;
            }
        }
        for parent in current {
            if self.nodes[*parent].fan == 0 {
                continue;
            }
            let mut children = self.children(*parent);
            self.order_nodes_by_constraint(&children);
            children.sort_by_key(|&n| self.nodes[n].position_index);
            let old_out = self.nodes[*parent].outgoing.clone();
            let mut reordered = Vec::new();
            for &child in &children {
                for &e in &old_out {
                    if self.edges[e].target == child {
                        reordered.push(e);
                    }
                }
            }
            self.nodes[*parent].outgoing = reordered;
        }
    }
    fn compute_level_heights(&mut self, root: usize) {
        let mut level = vec![root];
        while !level.is_empty() {
            let mut height = 0.0f64;
            let mut next = Vec::new();
            for &node in &level {
                let mut size = self.nodes[node].size.y;
                if self.direction == "LEFT" || self.direction == "RIGHT" {
                    size = self.nodes[node].size.x;
                }
                height = height.max(size);
                next.extend(self.children(node));
            }
            for &node in &level {
                self.nodes[node].level_height = height;
            }
            level = next;
        }
    }
    fn descendants_including(&self, root: usize) -> Vec<usize> {
        let mut result = vec![root];
        let mut index = 0usize;
        while index < result.len() {
            let children = self.children(result[index]);
            result.extend(children);
            index += 1;
        }
        result
    }
    fn compute_neighbors(&mut self, root: usize) {
        for node in self.descendants_including(root) {
            self.nodes[node].left_neighbor = None;
            self.nodes[node].right_neighbor = None;
            self.nodes[node].left_sibling = None;
            self.nodes[node].right_sibling = None;
        }
        let mut level = self.children(root);
        while !level.is_empty() {
            let mut left: Option<usize> = None;
            let mut next = Vec::new();
            for &node in &level {
                next.extend(self.children(node));
                if let Some(l) = left {
                    self.nodes[l].right_neighbor = Some(node);
                    self.nodes[node].left_neighbor = Some(l);
                    if self.parent(l) == self.parent(node) {
                        self.nodes[l].right_sibling = Some(node);
                        self.nodes[node].left_sibling = Some(l);
                    }
                }
                left = Some(node);
            }
            level = next;
        }
    }
    fn mean_width(&self, left: Option<usize>, right: Option<usize>) -> f64 {
        let mut width = 0.0;
        if self.direction == "LEFT" || self.direction == "RIGHT" {
            if let Some(l) = left {
                width += self.nodes[l].size.y / 2.0;
            }
            if let Some(r) = right {
                width += self.nodes[r].size.y / 2.0;
            }
        } else {
            if let Some(l) = left {
                width += self.nodes[l].size.x / 2.0;
            }
            if let Some(r) = right {
                width += self.nodes[r].size.x / 2.0;
            }
        }
        width
    }
    fn left_most(&self, level: &[usize], depth: i64) -> Option<usize> {
        if level.is_empty() {
            return None;
        }
        if depth > 1 {
            let mut next = Vec::new();
            for &node in level {
                next.extend(self.children(node));
            }
            return self.left_most(&next, depth - 1);
        }
        if depth < 0 {
            let mut next = Vec::new();
            for &node in level {
                next.extend(self.children(node));
            }
            if !next.is_empty() {
                return self.left_most(&next, depth);
            }
        }
        Some(level[0])
    }
    fn apportion(&mut self, node: usize, _level: usize) {
        let children = self.children(node);
        let mut leftmost = children.first().copied();
        let mut neighbor = leftmost.and_then(|l| self.nodes[l].left_neighbor);
        let mut compare_depth = 1i64;
        let spacing = self.spacing;
        while let (Some(lm), Some(nb)) = (leftmost, neighbor) {
            let mut left_mod_sum = 0.0;
            let mut right_mod_sum = 0.0;
            let mut ancestor_leftmost = Some(lm);
            let mut ancestor_neighbor = Some(nb);
            for _ in 0..compare_depth {
                ancestor_leftmost = ancestor_leftmost.and_then(|n| self.parent(n));
                ancestor_neighbor = ancestor_neighbor.and_then(|n| self.parent(n));
                let (Some(al), Some(an)) = (ancestor_leftmost, ancestor_neighbor) else {
                    return;
                };
                right_mod_sum += self.nodes[al].modifier;
                left_mod_sum += self.nodes[an].modifier;
            }
            let an = ancestor_neighbor.unwrap();
            let mut move_distance = self.nodes[nb].prelim
                + left_mod_sum
                + spacing
                + self.mean_width(Some(lm), Some(nb))
                - self.nodes[lm].prelim
                - right_mod_sum;
            if move_distance > 0.0 {
                let mut left_sibling = Some(node);
                let mut left_siblings = 0i64;
                while let Some(ls) = left_sibling {
                    if ls == an {
                        break;
                    }
                    left_siblings += 1;
                    left_sibling = self.nodes[ls].left_sibling;
                }
                if left_sibling.is_none() {
                    return;
                }
                let portion = move_distance / left_siblings as f64;
                let mut ls = Some(node);
                while let Some(cur) = ls {
                    if cur == an {
                        break;
                    }
                    self.nodes[cur].prelim += move_distance;
                    self.nodes[cur].modifier += move_distance;
                    move_distance -= portion;
                    ls = self.nodes[cur].left_sibling;
                }
            }
            compare_depth += 1;
            if self.nodes[lm].leaf() {
                let nchildren = self.children(node);
                leftmost = self.left_most(&nchildren, compare_depth);
            } else {
                let lc = self.children(lm);
                leftmost = lc.first().copied();
            }
            neighbor = leftmost.and_then(|l| self.nodes[l].left_neighbor);
        }
    }
    fn first_walk(&mut self, node: usize, level: usize) {
        self.nodes[node].modifier = 0.0;
        let left_sibling = self.nodes[node].left_sibling;
        if self.nodes[node].leaf() {
            if let Some(ls) = left_sibling {
                let prelim =
                    self.nodes[ls].prelim + self.spacing + self.mean_width(Some(ls), Some(node));
                self.nodes[node].prelim = prelim;
            } else {
                self.nodes[node].prelim = 0.0;
            }
            return;
        }
        let children = self.children(node);
        for &child in &children {
            self.first_walk(child, level + 1);
        }
        let last = *children.last().unwrap();
        let first = children[0];
        let mid_point = (self.nodes[last].prelim + self.nodes[first].prelim) / 2.0;
        if let Some(ls) = left_sibling {
            let prelim =
                self.nodes[ls].prelim + self.spacing + self.mean_width(Some(ls), Some(node));
            self.nodes[node].prelim = prelim;
            self.nodes[node].modifier = prelim - mid_point;
            self.apportion(node, level);
        } else {
            self.nodes[node].prelim = mid_point;
        }
    }
    fn second_walk(&mut self, node: usize, y_coordinate: f64, modifier_sum: f64) {
        let x = self.nodes[node].prelim + modifier_sum;
        let y = y_coordinate + self.nodes[node].level_height / 2.0;
        self.nodes[node].x_coord = (x + 0.5).floor() as i64;
        self.nodes[node].y_coord = (y + 0.5).floor() as i64;
        if !self.nodes[node].leaf() {
            let child = self.children(node)[0];
            let y_next = y_coordinate + self.nodes[node].level_height + self.spacing;
            let mod_next = modifier_sum + self.nodes[node].modifier;
            self.second_walk(child, y_next, mod_next);
        }
        if let Some(rs) = self.nodes[node].right_sibling {
            self.second_walk(rs, y_coordinate, modifier_sum);
        }
    }
    fn place_nodes(&mut self, root: usize, comp: &TComp) {
        self.first_walk(root, 0);
        let root_y = -self.nodes[root].level_height / 2.0;
        self.second_walk(root, root_y, 0.0);
        for &node in &comp.nodes {
            self.nodes[node].position = V2::new(
                self.nodes[node].x_coord as f64,
                self.nodes[node].y_coord as f64,
            );
        }
    }
    fn apply_direction_and_positions(&mut self, comp: &TComp) {
        for &node in &comp.nodes {
            let mut x = self.nodes[node].x_coord;
            let mut y = self.nodes[node].y_coord;
            match self.direction.as_str() {
                "UP" => y = -y,
                "RIGHT" => {
                    std::mem::swap(&mut x, &mut y);
                }
                "LEFT" => {
                    let old_x = x;
                    x = -y;
                    y = old_x;
                }
                _ => {}
            }
            self.nodes[node].x_coord = x;
            self.nodes[node].y_coord = y;
            self.nodes[node].position = V2::new(
                x as f64 - self.nodes[node].size.x / 2.0,
                y as f64 - self.nodes[node].size.y / 2.0,
            );
        }
    }
    fn compute_level_coordinates(&mut self, comp: &TComp) {
        let mut levels: Vec<(f64, f64)> = Vec::new();
        for &node in &comp.nodes {
            let tl = self.nodes[node].tree_level;
            while levels.len() <= tl {
                levels.push((f64::INFINITY, f64::NEG_INFINITY));
            }
            let horizontal = self.direction == "LEFT" || self.direction == "RIGHT";
            let pos = self.nodes[node].position;
            let size = self.nodes[node].size;
            if horizontal {
                levels[tl].0 = levels[tl].0.min(pos.x);
                levels[tl].1 = levels[tl].1.max(pos.x + size.x);
            } else {
                levels[tl].0 = levels[tl].0.min(pos.y);
                levels[tl].1 = levels[tl].1.max(pos.y + size.y);
            }
        }
        for &node in &comp.nodes {
            let tl = self.nodes[node].tree_level;
            self.nodes[node].level_min = levels[tl].0;
            self.nodes[node].level_max = levels[tl].1;
        }
    }
    fn compute_graph_bounds(&mut self, comp: &TComp) {
        if comp.nodes.is_empty() {
            self.graph_min = V2::default();
            self.graph_max = V2::default();
            return;
        }
        let mut min = V2::new(f64::INFINITY, f64::INFINITY);
        let mut max = V2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for &node in &comp.nodes {
            let p = self.nodes[node].position;
            let s = self.nodes[node].size;
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x + s.x);
            max.y = max.y.max(p.y + s.y);
        }
        self.graph_min = min;
        self.graph_max = max;
    }
    fn direction_projection(&self, p: V2) -> f64 {
        match self.direction.as_str() {
            "LEFT" => -p.x,
            "RIGHT" => p.x,
            "UP" => -p.y,
            _ => p.y,
        }
    }
    fn perpendicular_projection(&self, p: V2) -> f64 {
        if self.direction == "LEFT" || self.direction == "RIGHT" {
            p.y
        } else {
            p.x
        }
    }
    fn set_directional_position(&mut self, node: usize, value: f64) {
        if self.direction == "LEFT" || self.direction == "RIGHT" {
            self.nodes[node].position.x = value;
        } else {
            self.nodes[node].position.y = value;
        }
    }
    fn compaction_set_insert(&self, set: &mut Vec<usize>, node: usize) {
        let value = self.direction_projection(self.nodes[node].position);
        let index = set
            .iter()
            .position(|&n| self.direction_projection(self.nodes[n].position) >= value)
            .unwrap_or(set.len());
        if index < set.len() && self.direction_projection(self.nodes[set[index]].position) == value
        {
            return;
        }
        set.insert(index, node);
    }
    fn compaction_set_left(&self, set: &[usize], node: usize) -> Option<usize> {
        let value = self.direction_projection(self.nodes[node].position);
        let index = set
            .iter()
            .position(|&n| self.direction_projection(self.nodes[n].position) >= value)
            .unwrap_or(set.len());
        if index == 0 {
            None
        } else {
            Some(set[index - 1])
        }
    }
    fn compaction_set_right(&self, set: &[usize], node: usize) -> Option<usize> {
        let value = self.direction_projection(self.nodes[node].position);
        let index = set
            .iter()
            .position(|&n| self.direction_projection(self.nodes[n].position) >= value)
            .unwrap_or(set.len());
        if index + 1 >= set.len() {
            None
        } else {
            Some(set[index + 1])
        }
    }
    fn compaction_set_remove(&self, set: &mut Vec<usize>, node: usize) {
        let value = self.direction_projection(self.nodes[node].position);
        let index = set
            .iter()
            .position(|&n| self.direction_projection(self.nodes[n].position) >= value);
        if let Some(i) = index {
            if i < set.len() && self.direction_projection(self.nodes[set[i]].position) == value {
                set.remove(i);
            }
        }
    }
    fn compute_compaction_constraints(&mut self, comp: &TComp, padding: f64) {
        for &node in &comp.nodes {
            self.nodes[node].compact_constraints.clear();
        }
        #[derive(Clone, Copy)]
        struct ScanPoint {
            node: usize,
            point: V2,
            start: bool,
            idx: usize,
        }
        let mut points: Vec<ScanPoint> = Vec::with_capacity(comp.nodes.len() * 2);
        for &node in &comp.nodes {
            if self.nodes[node].dummy {
                continue;
            }
            let p = self.nodes[node].position;
            points.push(ScanPoint {
                node,
                point: V2::new(p.x - padding, p.y - padding),
                start: true,
                idx: 0,
            });
        }
        for &node in &comp.nodes {
            if self.nodes[node].dummy {
                continue;
            }
            let p = self.nodes[node].position;
            let s = self.nodes[node].size;
            points.push(ScanPoint {
                node,
                point: V2::new(p.x + s.x + padding, p.y + s.y + padding),
                start: false,
                idx: 0,
            });
        }
        for (i, p) in points.iter_mut().enumerate() {
            p.idx = i;
        }
        points.sort_by(|a, b| {
            self.perpendicular_projection(a.point)
                .partial_cmp(&self.perpendicular_projection(b.point))
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.idx.cmp(&b.idx))
        });
        let mut active: Vec<usize> = Vec::new();
        let mut candidate: std::collections::HashMap<usize, usize> =
            std::collections::HashMap::new();
        for point in points {
            let node = point.node;
            if point.start {
                self.compaction_set_insert(&mut active, node);
                if let Some(left) = self.compaction_set_left(&active, node) {
                    candidate.insert(node, left);
                }
                if let Some(right) = self.compaction_set_right(&active, node) {
                    candidate.insert(right, node);
                }
                continue;
            }
            if let Some(left) = self.compaction_set_left(&active, node) {
                if candidate.get(&node) == Some(&left) {
                    self.nodes[node].compact_constraints.push(left);
                }
            }
            if let Some(right) = self.compaction_set_right(&active, node) {
                if candidate.get(&right) == Some(&node) {
                    self.nodes[right].compact_constraints.push(node);
                }
            }
            self.compaction_set_remove(&mut active, node);
        }
    }
    fn lowest_dependent_node(&self, node: usize) -> Option<usize> {
        let constraints = self.nodes[node].compact_constraints.clone();
        let mut result = *constraints.first()?;
        for &candidate in &constraints[1..] {
            match self.direction.as_str() {
                "LEFT" => {
                    if self.nodes[candidate].position.x < self.nodes[result].position.x {
                        result = candidate;
                    }
                }
                "RIGHT" => {
                    if self.nodes[candidate].position.x + self.nodes[candidate].size.x
                        > self.nodes[result].position.x + self.nodes[result].size.x
                    {
                        result = candidate;
                    }
                }
                "UP" => {
                    if self.nodes[candidate].position.y < self.nodes[result].position.y {
                        result = candidate;
                    }
                }
                _ => {
                    if self.nodes[candidate].position.y + self.nodes[candidate].size.y
                        > self.nodes[result].position.y + self.nodes[result].size.y
                    {
                        result = candidate;
                    }
                }
            }
        }
        Some(result)
    }
    fn lowest_parent(&self, comp: &TComp, node: usize) -> Option<usize> {
        let parents: std::collections::HashSet<usize> = comp
            .edges
            .iter()
            .filter(|&&ei| self.edges[ei].target == node)
            .map(|&ei| self.edges[ei].source)
            .collect();
        let mut result: Option<usize> = None;
        let mut result_projection = f64::NEG_INFINITY;
        for &candidate in &comp.nodes {
            if !parents.contains(&candidate) {
                continue;
            }
            let c = V2::new(
                self.nodes[candidate].position.x + self.nodes[candidate].size.x / 2.0,
                self.nodes[candidate].position.y + self.nodes[candidate].size.y / 2.0,
            );
            let projection = self.direction_projection(c);
            if result.is_none() || projection > result_projection {
                result = Some(candidate);
                result_projection = projection;
            }
        }
        result
    }
    fn compact_graph(&mut self, comp: &TComp) {
        if !self.compaction || comp.nodes.is_empty() {
            return;
        }
        let mut levels: Vec<(f64, f64)> = Vec::new();
        for &node in &comp.nodes {
            let tl = self.nodes[node].tree_level;
            while levels.len() <= tl {
                levels.push((f64::INFINITY, f64::NEG_INFINITY));
            }
            let horizontal = self.direction == "LEFT" || self.direction == "RIGHT";
            let p = self.nodes[node].position;
            let s = self.nodes[node].size;
            if horizontal {
                levels[tl].0 = levels[tl].0.min(p.x);
                levels[tl].1 = levels[tl].1.max(p.x + s.x);
            } else {
                levels[tl].0 = levels[tl].0.min(p.y);
                levels[tl].1 = levels[tl].1.max(p.y + s.y);
            }
        }
        let padding = self.spacing / 4.0;
        self.compute_compaction_constraints(comp, padding);
        let mut nodes_order = comp.nodes.clone();
        nodes_order.sort_by(|&a, &b| {
            self.direction_projection(self.nodes[a].position)
                .partial_cmp(&self.direction_projection(self.nodes[b].position))
                .unwrap_or(Ordering::Equal)
        });
        let spacing = self.spacing;
        for node in nodes_order {
            if self.nodes[node].root {
                continue;
            }
            let dependent = self.lowest_dependent_node(node);
            let parent = self.lowest_parent(comp, node);
            let mut new_position = 0.0;
            let mut new_position_size = 0.0;
            if let Some(dep) = dependent {
                let npos = &self.nodes[node].position;
                let nsize = &self.nodes[node].size;
                let dpos = &self.nodes[dep].position;
                let dsize = &self.nodes[dep].size;
                match self.direction.as_str() {
                    "LEFT" => {
                        new_position = dpos.x - spacing - nsize.x;
                        if let Some(p) = parent {
                            let pp = self.nodes[p].position;
                            if pp.x - spacing - nsize.x < new_position {
                                new_position = pp.x - spacing - nsize.x;
                            }
                        }
                        new_position_size = new_position + nsize.x;
                    }
                    "RIGHT" => {
                        new_position = dpos.x + dsize.x + spacing;
                        if let Some(p) = parent {
                            let pp = self.nodes[p].position;
                            let ps = self.nodes[p].size;
                            if pp.x - spacing - nsize.x < new_position {
                                new_position = pp.x + ps.x + spacing;
                            }
                        }
                        new_position_size = new_position + nsize.x;
                    }
                    "UP" => {
                        new_position = dpos.y - spacing - nsize.y;
                        if let Some(p) = parent {
                            let pp = self.nodes[p].position;
                            if pp.y - spacing - nsize.y < new_position {
                                new_position = pp.y - spacing - nsize.y;
                            }
                        }
                        new_position_size = new_position + nsize.y;
                    }
                    _ => {
                        new_position = dpos.y + dsize.y + spacing;
                        if let Some(p) = parent {
                            let pp = self.nodes[p].position;
                            let ps = self.nodes[p].size;
                            if pp.y + spacing > new_position {
                                new_position = pp.y + ps.y + spacing;
                            }
                        }
                        new_position_size = new_position + nsize.y;
                    }
                }
                let _ = npos;
            } else if let Some(p) = parent {
                let pp = self.nodes[p].position;
                let ps = self.nodes[p].size;
                let nsize = self.nodes[node].size;
                match self.direction.as_str() {
                    "LEFT" => {
                        new_position = pp.x - spacing - nsize.x;
                        new_position_size = new_position + nsize.x;
                    }
                    "RIGHT" => {
                        new_position = pp.x + ps.x + spacing;
                        new_position_size = new_position + nsize.x;
                    }
                    "UP" => {
                        new_position = pp.y - spacing - nsize.y;
                        new_position_size = new_position + nsize.y;
                    }
                    _ => {
                        new_position = pp.y + ps.y + spacing;
                        new_position_size = new_position + nsize.y;
                    }
                }
            }
            if self.edge_routing_mode != "AVOID_OVERLAP" {
                self.set_directional_position(node, new_position);
                continue;
            }
            let mut level_index: Option<usize> = None;
            for (index, &(min, max)) in levels.iter().enumerate() {
                if min <= new_position && max >= new_position_size {
                    level_index = Some(index);
                    break;
                }
            }
            if level_index.is_none() {
                for index in 1..levels.len() {
                    if self.direction == "LEFT" || self.direction == "UP" {
                        if levels[index].0 <= new_position {
                            level_index = Some(index);
                            break;
                        }
                    } else if levels[index].0 >= new_position {
                        level_index = Some(index);
                        break;
                    }
                }
            }
            if let Some(li) = level_index {
                self.set_directional_position(node, levels[li].0);
                if li > 0 && li != self.nodes[node].tree_level {
                    self.nodes[node].compact_level_ascension = true;
                    self.nodes[node].tree_level = li;
                }
            }
        }
    }
    fn to_node_border(center: &mut V2, next: V2, size: V2) {
        let hw = size.x / 2.0;
        let hh = size.y / 2.0;
        let dx = next.x - center.x;
        let dy = next.y - center.y;
        let abs_x = dx.abs();
        let abs_y = dy.abs();
        let mut xs = 1.0;
        let mut ys = 1.0;
        if abs_x > hw {
            xs = hw / abs_x;
        }
        if abs_y > hh {
            ys = hh / abs_y;
        }
        let scale = xs.min(ys);
        center.x += scale * dx;
        center.y += scale * dy;
    }
    fn middle_to_middle_edge_route(&mut self, ei: usize) {
        let source = self.edges[ei].source;
        let target = self.edges[ei].target;
        let source_half_w = self.nodes[source].size.x / 2.0;
        let source_half_h = self.nodes[source].size.y / 2.0;
        let s = V2::new(
            self.nodes[source].position.x + source_half_w,
            self.nodes[source].position.y + source_half_h,
        );
        let target_half_w = self.nodes[target].size.x / 2.0;
        let target_half_h = self.nodes[target].size.y / 2.0;
        let t = V2::new(
            self.nodes[target].position.x + target_half_w,
            self.nodes[target].position.y + target_half_h,
        );
        let mut bends = vec![s];
        bends.extend(self.edges[ei].bend_points.clone());
        bends.push(t);
        let len = bends.len();
        let next0 = bends[1];
        Self::to_node_border(&mut bends[0], next0, self.nodes[source].size);
        let prev_last = bends[len - 2];
        Self::to_node_border(&mut bends[len - 1], prev_last, self.nodes[target].size);
        self.edges[ei].bend_points = bends;
    }
    fn first_route_point(&self, ei: usize) -> V2 {
        self.edges[ei]
            .bend_points
            .first()
            .copied()
            .unwrap_or(self.nodes[self.edges[ei].target].position)
    }
    fn last_route_point(&self, ei: usize) -> V2 {
        self.edges[ei]
            .bend_points
            .last()
            .copied()
            .unwrap_or(self.nodes[self.edges[ei].source].position)
    }
    fn avoid_overlap_start_points(&mut self, comp: &TComp) {
        let nodes = comp.nodes.clone();
        for node in nodes {
            if self.nodes[node].dummy {
                continue;
            }
            let mut outgoing: Vec<usize> = comp
                .edges
                .iter()
                .copied()
                .filter(|&ei| {
                    let e = &self.edges[ei];
                    e.source == node
                        && self.nodes[e.source].tree_level != self.nodes[e.target].tree_level
                })
                .collect();
            let horizontal = self.direction == "LEFT" || self.direction == "RIGHT";
            outgoing.sort_by(|&a, &b| {
                let l = self.first_route_point(a);
                let r = self.first_route_point(b);
                if horizontal {
                    l.y.partial_cmp(&r.y).unwrap_or(Ordering::Equal)
                } else {
                    l.x.partial_cmp(&r.x).unwrap_or(Ordering::Equal)
                }
            });
            let total = outgoing.len();
            for (index, &ei) in outgoing.iter().enumerate() {
                let target = self.edges[ei].target;
                if self.nodes[node].compact_level_ascension
                    && self.nodes[target].tree_level > self.nodes[node].tree_level
                {
                    continue;
                }
                let interpolation = if total != 1 {
                    (index + 1) as f64 / (total + 1) as f64
                } else {
                    0.5
                };
                let np = self.nodes[node].position;
                let ns = self.nodes[node].size;
                let spacing_edge_node = self.spacing_edge_node;
                let (start, level_end) = match self.direction.as_str() {
                    "LEFT" => {
                        let y = np.y + ns.y * interpolation;
                        (
                            V2::new(np.x, y),
                            V2::new(self.nodes[node].level_min.min(np.x - spacing_edge_node), y),
                        )
                    }
                    "RIGHT" => {
                        let y = np.y + ns.y * interpolation;
                        (
                            V2::new(np.x + ns.x, y),
                            V2::new(self.nodes[node].level_max + spacing_edge_node, y),
                        )
                    }
                    "UP" => {
                        let x = np.x + ns.x * interpolation;
                        (
                            V2::new(x, np.y),
                            V2::new(
                                x,
                                (np.y - spacing_edge_node).min(self.nodes[node].level_min),
                            ),
                        )
                    }
                    _ => {
                        let x = np.x + ns.x * interpolation;
                        (
                            V2::new(x, np.y + ns.y),
                            V2::new(x, self.nodes[node].level_max + spacing_edge_node),
                        )
                    }
                };
                let mut bends = vec![start, level_end];
                bends.extend(self.edges[ei].bend_points.clone());
                self.edges[ei].bend_points = bends;
            }
        }
    }
    fn avoid_overlap_end_points(&mut self, comp: &TComp) {
        let nodes = comp.nodes.clone();
        for node in nodes {
            if self.nodes[node].dummy {
                continue;
            }
            let mut incoming: Vec<usize> = comp
                .edges
                .iter()
                .copied()
                .filter(|&ei| {
                    let e = &self.edges[ei];
                    e.target == node
                        && self.nodes[e.source].tree_level != self.nodes[e.target].tree_level
                })
                .collect();
            let horizontal = self.direction == "LEFT" || self.direction == "RIGHT";
            incoming.sort_by(|&a, &b| {
                let l = self.last_route_point(a);
                let r = self.last_route_point(b);
                if horizontal {
                    l.y.partial_cmp(&r.y).unwrap_or(Ordering::Equal)
                } else {
                    l.x.partial_cmp(&r.x).unwrap_or(Ordering::Equal)
                }
            });
            let total = incoming.len();
            for (index, &ei) in incoming.iter().enumerate() {
                let interpolation = if total != 1 {
                    (index + 1) as f64 / (total + 1) as f64
                } else {
                    0.5
                };
                let np = self.nodes[node].position;
                let ns = self.nodes[node].size;
                let sp = self.spacing_edge_node;
                let tex = self.edge_end_texture_length;
                match self.direction.as_str() {
                    "LEFT" => {
                        let y = np.y + ns.y * interpolation;
                        if np.x + ns.x + tex < self.nodes[node].level_max {
                            self.edges[ei]
                                .bend_points
                                .push(V2::new(self.nodes[node].level_max + sp, y));
                        }
                        self.edges[ei].bend_points.push(V2::new(np.x + ns.x, y));
                    }
                    "RIGHT" => {
                        let y = np.y + ns.y * interpolation;
                        if np.x - tex > self.nodes[node].level_min {
                            self.edges[ei]
                                .bend_points
                                .push(V2::new(self.nodes[node].level_min - sp, y));
                        }
                        self.edges[ei].bend_points.push(V2::new(np.x, y));
                    }
                    "UP" => {
                        let x = np.x + ns.x * interpolation;
                        if np.y + ns.y + tex < self.nodes[node].level_max {
                            self.edges[ei]
                                .bend_points
                                .push(V2::new(x, self.nodes[node].level_max + sp));
                        }
                        self.edges[ei].bend_points.push(V2::new(x, np.y + ns.y));
                    }
                    _ => {
                        let x = np.x + ns.x * interpolation;
                        let src_level = self.nodes[self.edges[ei].source].tree_level;
                        let tgt_level = self.nodes[node].tree_level;
                        if tgt_level < src_level {
                            let last = self.last_route_point(ei);
                            self.edges[ei].bend_points.push(V2::new(x, last.y));
                        } else if np.y - tex > self.nodes[node].level_min {
                            self.edges[ei]
                                .bend_points
                                .push(V2::new(x, self.nodes[node].level_min - sp));
                        }
                        self.edges[ei].bend_points.push(V2::new(x, np.y));
                    }
                }
            }
        }
    }
    fn route_edges(&mut self, comp: &TComp) -> Result<(), LayoutFailure> {
        for &ei in &comp.edges {
            self.edges[ei].bend_points.clear();
        }
        match self.edge_routing_mode.as_str() {
            "NONE" => {}
            "MIDDLE_TO_MIDDLE" => {
                for &ei in &comp.edges {
                    self.middle_to_middle_edge_route(ei);
                }
            }
            _ => {
                self.avoid_overlap_start_points(comp);
                // Multi-level/cycle special edges fall back to straight
                // middle routes below when fewer than two points exist.
                self.avoid_overlap_end_points(comp);
                for &ei in &comp.edges {
                    if self.edges[ei].bend_points.len() < 2 {
                        self.middle_to_middle_edge_route(ei);
                    }
                }
            }
        }
        for &ei in &comp.edges {
            if self.edges[ei].bend_points.len() < 2 {
                return Err(fail(
                    ANCHOR,
                    "the vector chain must contain at least a source and target point",
                ));
            }
        }
        Ok(())
    }
    fn pack_components(&mut self, comps: &mut [TComp]) {
        if comps.len() == 1 {
            // compute bounds and normalize
            self.compute_graph_bounds(&comps[0]);
            self.normalize_and_apply_padding();
            return;
        }
        if comps.is_empty() {
            return;
        }
        struct Bounds {
            min: V2,
            max: V2,
            priority: i64,
        }
        let mut bounds: Vec<Bounds> = Vec::with_capacity(comps.len());
        for comp in comps.iter() {
            let mut min = V2::new(f64::MAX, f64::MAX);
            let mut max = V2::new(f64::MIN, f64::MIN);
            let mut priority = 0i64;
            for &node in &comp.nodes {
                priority += self.nodes[node].priority as i64;
                let p = self.nodes[node].position;
                let s = self.nodes[node].size;
                min.x = min.x.min(p.x);
                min.y = min.y.min(p.y);
                max.x = max.x.max(p.x + s.x);
                max.y = max.y.max(p.y + s.y);
            }
            bounds.push(Bounds { min, max, priority });
        }
        let mut order: Vec<usize> = (0..comps.len()).collect();
        order.sort_by(|&a, &b| {
            if bounds[a].priority != bounds[b].priority {
                return bounds[b].priority.cmp(&bounds[a].priority);
            }
            let sa = bounds[a].max.sub(bounds[a].min);
            let sb = bounds[b].max.sub(bounds[b].min);
            let aa = sa.x * sa.y;
            let ab = sb.x * sb.y;
            if aa < ab {
                Ordering::Less
            } else if aa > ab {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        });
        let aspect = self.aspect_ratio;
        let spacing = self.spacing;
        let mut max_row_width = 0.0f64;
        let mut total_area = 0.0f64;
        for b in &bounds {
            let size = b.max.sub(b.min);
            max_row_width = max_row_width.max(size.x);
            total_area += size.x * size.y;
        }
        max_row_width = max_row_width.max((total_area.sqrt() as f32) as f64 * aspect);
        let mut x = 0.0;
        let mut y = 0.0;
        let mut highest = 0.0;
        for &ci in &order {
            let b = &bounds[ci];
            let size = b.max.sub(b.min);
            if x + size.x > max_row_width {
                x = 0.0;
                y += highest + spacing;
                highest = 0.0;
            }
            let offset = V2::new(x - b.min.x, y - b.min.y);
            for &node in &comps[ci].nodes {
                self.nodes[node].position = self.nodes[node].position.add(offset);
            }
            for &ei in &comps[ci].edges {
                for bp in self.edges[ei].bend_points.iter_mut() {
                    *bp = bp.add(offset);
                }
            }
            highest = highest.max(size.y);
            x += size.x + spacing;
        }
        // combine bounds over all components
        let mut all = TComp::default();
        for comp in comps.iter() {
            all.nodes.extend_from_slice(&comp.nodes);
            all.edges.extend_from_slice(&comp.edges);
        }
        self.compute_graph_bounds(&all);
        self.normalize_and_apply_padding();
    }
    fn normalize_and_apply_padding(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        let offset = V2::new(
            self.padding.left - self.graph_min.x,
            self.padding.top - self.graph_min.y,
        );
        for node in self.nodes.iter_mut() {
            node.position = node.position.add(offset);
        }
        for edge in self.edges.iter_mut() {
            for bp in edge.bend_points.iter_mut() {
                *bp = bp.add(offset);
            }
        }
        self.graph_min = self.graph_min.add(offset);
        self.graph_max = self.graph_max.add(offset);
    }
}

fn layout_component(g: &mut TGraph, comp: &mut TComp) -> Result<(), LayoutFailure> {
    g.treeify(comp);
    let root = g.ensure_root(comp);
    g.compute_fan(root);
    g.compute_tree_levels(root);
    g.order_nodes(root);
    g.compute_level_heights(root);
    g.compute_neighbors(root);
    g.place_nodes(root, comp);
    g.apply_direction_and_positions(comp);
    g.compute_level_coordinates(comp);
    g.compact_graph(comp);
    g.compute_graph_bounds(comp);
    g.route_edges(comp)?;
    Ok(())
}

pub(crate) fn solve(
    g_in: &Graph,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    if nlist.is_empty() {
        return Ok(());
    }
    let opts = parse_opts(g_in)?;
    let mut graph = import_graph(g_in, nlist, &opts);
    let mut comps = graph.split_components(opts.separate);
    for comp in &mut comps {
        layout_component(&mut graph, comp)?;
    }
    graph.pack_components(&mut comps);
    // Publish node centres (normal size boxes have same centre as size box).
    for node in &graph.nodes {
        if let Some(origin) = node.origin {
            if let Some(i) = nlist.iter().position(|&id| id == origin) {
                elk_common::write_center_pt(
                    pos_by_id,
                    i,
                    node.position.x + node.actual_w / 2.0,
                    node.position.y + node.actual_h / 2.0,
                );
            }
        }
    }
    // Publish bendpoint routes keyed by original graph edge index.
    let mut routes: Vec<Option<Vec<V2>>> = vec![None; g_in.edges.len()];
    for edge in &graph.edges {
        if let Some(orig) = edge.origin {
            if orig < routes.len() && edge.bend_points.len() >= 2 {
                routes[orig] = Some(edge.bend_points.clone());
            }
        }
    }
    supply_routes(g_in, &routes, &vec![None; g_in.edges.len()], ctx);
    Ok(())
}
