//! ELK 0.12.0 radial layout engine (elk.radial).
//!
//! Port of the ELK radial provider: BFS/tree wedge positioning around a root,
//! wedge/leaf-based angular allocation, overlap removal, radial/wedge
//! compaction, optional rotation/optimization criteria and straight clipped
//! edge routing.  Coordinates are ELK points (y down).
#![cfg_attr(not(feature = "layout-elk-graph"), allow(dead_code, unused_imports))]
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::neato::elk_common::{
    self, Spacing, V2, fail, node_attr_i64, node_sizes_pt, opt_bool, opt_enum, opt_f64_min,
    opt_i64_min, padding, supply_routes, write_center_pt,
};
use std::collections::HashMap;

const ANCHOR: &str = "layout/elk-radial";

struct RNode {
    width: f64,
    height: f64,
    pos: V2, // top-left, ELK points
    position_opt: V2,
    order_id: i64,
}

struct Radial {
    nodes: Vec<RNode>,
    out: Vec<Vec<usize>>,
    incoming: Vec<Vec<usize>>,
    root: usize,
    spacing: f64,
    step: i64,
    radius: f64,
    root_out_targets: Vec<Option<usize>>,
}

impl Radial {
    fn center(&self, i: usize) -> V2 {
        let n = &self.nodes[i];
        V2::new(n.pos.x + n.width / 2.0, n.pos.y + n.height / 2.0)
    }
    fn set_center(&mut self, i: usize, c: V2) {
        let n = &mut self.nodes[i];
        n.pos = V2::new(c.x - n.width / 2.0, c.y - n.height / 2.0);
    }
    fn successors(&self, node: usize) -> Vec<usize> {
        let mut out = Vec::new();
        for &t in &self.out[node] {
            if t != node {
                out.push(t);
            }
        }
        out
    }
    fn leaf_count(&self, node: usize, depth: usize) -> f64 {
        if depth > self.nodes.len() + 2 {
            return 1.0;
        }
        let children = self.successors(node);
        if children.is_empty() {
            return 1.0;
        }
        children
            .iter()
            .map(|&c| self.leaf_count(c, depth + 1))
            .sum()
    }
    fn wedge_space(&self, node: usize, strategy: &str) -> f64 {
        if strategy == "LEAF_NUMBER" {
            return self.leaf_count(node, 0);
        }
        let shape = &self.nodes[node];
        let space = radial_length(shape.width, shape.height);
        let mut children_space = 0.0;
        for c in self.successors(node) {
            children_space += self.wedge_space(c, strategy);
        }
        children_space.max(space)
    }
    fn sort_nodes(&mut self, root: usize, nodes: &mut [usize], strategy: &str) {
        match strategy {
            "ID" => {
                nodes.sort_by_key(|&i| self.nodes[i].order_id);
            }
            "POLAR_COORDINATE" => {
                let first = self.successors(root);
                self.initialize_polar_sorter(first);
                nodes.sort_by_key(|&i| self.nodes[i].order_id);
            }
            _ => {}
        }
    }
    fn initialize_polar_sorter(&mut self, first: Vec<usize>) {
        let mut first = first;
        self.polar_sort(&mut first, 0.0);
        self.set_polar_ids(&first, 0);
    }
    fn set_polar_ids(&mut self, nodes: &[usize], offset: i64) -> i64 {
        let mut id = offset;
        let mut next_layer_id = 0i64;
        for &node in nodes {
            self.nodes[node].order_id = id;
            id += 1;
            let mut children = self.successors(node);
            let shape = &self.nodes[node];
            let arc = (shape.pos.y + shape.height / 2.0).atan2(shape.pos.x + shape.width / 2.0);
            let arc = if arc < 0.0 {
                arc + 2.0 * std::f64::consts::PI
            } else {
                arc
            };
            if arc < std::f64::consts::FRAC_PI_4 || arc > 7.0 * std::f64::consts::PI / 4.0 {
                self.polar_sort(&mut children, std::f64::consts::PI);
            } else if arc <= 7.0 * std::f64::consts::PI / 4.0
                && arc > 5.0 * std::f64::consts::PI / 4.0
            {
                self.polar_sort(&mut children, 3.0 * std::f64::consts::PI / 2.0);
            } else if arc <= 5.0 * std::f64::consts::PI / 4.0
                && arc > 3.0 * std::f64::consts::PI / 4.0
            {
                self.polar_sort(&mut children, 0.0);
            } else if arc <= 3.0 * std::f64::consts::PI / 4.0 {
                self.polar_sort(&mut children, std::f64::consts::PI / 2.0);
            }
            next_layer_id = self.set_polar_ids(&children, next_layer_id);
        }
        id
    }
    fn polar_sort(&self, nodes: &mut [usize], radial_offset: f64) {
        nodes.sort_by(|&a, &b| {
            let left = polar_arc(self.nodes[a].position_opt, radial_offset);
            let right = polar_arc(self.nodes[b].position_opt, radial_offset);
            if (left - right).abs() <= 1e-10 {
                std::cmp::Ordering::Equal
            } else {
                left.partial_cmp(&right)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }
        });
    }
    fn position_graph(&mut self, radius: f64, sorter: &str, wedge: &str, optimizer: &str) {
        let mut offset = 0.0;
        if optimizer != "NONE" {
            let mut best = f64::MAX;
            for degree in 0..360 {
                let candidate = degree as f64 * std::f64::consts::PI / 180.0;
                let root = self.root;
                self.position_nodes(
                    root,
                    radius,
                    sorter,
                    wedge,
                    0.0,
                    0.0,
                    2.0 * std::f64::consts::PI,
                    candidate,
                );
                let value = self.evaluate(root, optimizer);
                if value < best {
                    best = value;
                    offset = candidate;
                }
            }
        }
        let root = self.root;
        self.position_nodes(
            root,
            radius,
            sorter,
            wedge,
            0.0,
            0.0,
            2.0 * std::f64::consts::PI,
            offset,
        );
    }
    #[allow(
        clippy::too_many_arguments,
        reason = "port of reference algorithm passes geometry/state parameters together"
    )]
    fn position_nodes(
        &mut self,
        node: usize,
        radius: f64,
        sorter: &str,
        wedge: &str,
        current_radius: f64,
        min_alpha: f64,
        max_alpha: f64,
        offset: f64,
    ) {
        let alpha_point = (min_alpha + max_alpha) / 2.0 + offset;
        let center = V2::new(
            current_radius * alpha_point.cos(),
            current_radius * alpha_point.sin(),
        );
        self.set_center(node, center);
        let total_space = self.wedge_space(node, wedge);
        let step = if total_space != 0.0 {
            (max_alpha - min_alpha) / total_space
        } else {
            0.0
        };
        let mut alpha = min_alpha;
        let mut children = self.successors(node);
        let root = self.root;
        self.sort_nodes(root, &mut children, sorter);
        for child in children {
            let child_space = self.wedge_space(child, wedge);
            self.position_nodes(
                child,
                radius,
                sorter,
                wedge,
                current_radius + radius,
                alpha,
                alpha + step * child_space,
                offset,
            );
            alpha += step * child_space;
        }
    }
    fn evaluate(&mut self, root: usize, strategy: &str) -> f64 {
        match strategy {
            "EDGE_LENGTH" => self.evaluate_edge_length(root),
            "EDGE_LENGTH_BY_POSITION" => self.evaluate_edge_length_by_position(root),
            "CROSSING_MINIMIZATION_BY_POSITION" => self.evaluate_crossings(root),
            _ => 0.0,
        }
    }
    fn evaluate_edge_length(&self, root: usize) -> f64 {
        let mut result = 0.0;
        let root_shape = &self.nodes[root];
        for child in self.successors(root) {
            let child_shape = &self.nodes[child];
            let source = V2::new(
                root_shape.pos.x + root_shape.width / 2.0,
                root_shape.pos.y + root_shape.height / 2.0,
            );
            let target = V2::new(
                child_shape.pos.x + child_shape.width / 2.0,
                child_shape.pos.y + child_shape.height / 2.0,
            );
            let (source, target) = clipped_endpoints(
                source,
                target,
                V2::new(root_shape.width, root_shape.height),
                V2::new(child_shape.width, child_shape.height),
            );
            let vx = target.x - source.x;
            let vy = target.y - source.y;
            result += (vx * vx + vy * vy).sqrt();
        }
        result
    }
    fn evaluate_edge_length_by_position(&self, root: usize) -> f64 {
        let mut result = 0.0;
        let root_shape = &self.nodes[root];
        for child in self.successors(root) {
            let child_shape = &self.nodes[child];
            let target = V2::new(
                child_shape.pos.x + child_shape.width / 2.0,
                child_shape.pos.y + child_shape.height / 2.0,
            );
            let position = self.nodes[child].position_opt;
            let source = V2::new(
                root_shape.pos.x + position.x + root_shape.width / 2.0,
                root_shape.pos.y + position.y + root_shape.height,
            );
            result += radial_length(target.x - source.x, target.y - source.y);
        }
        result
    }
    fn evaluate_crossings(&mut self, root: usize) -> f64 {
        let nodes = self.successors(root);
        let mut crossings = 0;
        for first in 0..nodes.len() {
            for second in (first + 1)..nodes.len() {
                if self.crossing(root, nodes[first], nodes[second]) {
                    crossings += 1;
                }
            }
        }
        crossings as f64
    }
    fn crossing(&mut self, root: usize, first: usize, second: usize) -> bool {
        let root_shape = &self.nodes[root];
        let root_x = root_shape.pos.x + root_shape.width / 2.0;
        let root_y = root_x;
        let line = |this: &mut Self, node: usize| -> (V2, V2, f64, f64) {
            let shape = &this.nodes[node];
            let center = V2::new(
                shape.pos.x + shape.width / 2.0,
                shape.pos.y + shape.height / 2.0,
            );
            let mut position = this.nodes[node].position_opt;
            position.x += root_x;
            position.y += root_y;
            this.nodes[node].position_opt = position;
            let slope = (center.y - position.y) / (center.x - position.x);
            let intercept = center.y - slope * center.x;
            (center, position, slope, intercept)
        };
        let (center1, position1, slope1, intercept1) = line(self, first);
        let (center2, position2, slope2, intercept2) = line(self, second);
        let x_cut = (intercept1 - intercept2) / (slope2 - slope1);
        if (position1.x < x_cut && center1.x < x_cut) || (x_cut < position1.x && x_cut < center1.x)
        {
            return false;
        }
        if (position2.x < x_cut && center2.x < x_cut) || (x_cut < position2.x && x_cut < center2.x)
        {
            return false;
        }
        true
    }
    fn contract_layer(&mut self, nodes: &[usize], contracting: bool) {
        let root_center = self.center(self.root);
        let step = self.step as f64;
        for &node in nodes {
            let center = self.center(node);
            let delta = center.sub(root_center);
            let length = radial_length(delta.x, delta.y);
            if length == 0.0 {
                continue;
            }
            let delta = delta.scale(step / length);
            let new_center = if contracting {
                center.sub(delta)
            } else {
                center.add(delta)
            };
            self.set_center(node, new_center);
        }
    }
    fn move_node(&mut self, node: usize, distance: f64) {
        let root_center = self.center(self.root);
        let node_center = self.center(node);
        let delta = node_center.sub(root_center);
        let length = radial_length(delta.x, delta.y);
        if length == 0.0 {
            return;
        }
        let n = &mut self.nodes[node];
        n.pos.x += delta.x / length * distance;
        n.pos.y += delta.y / length * distance;
    }
    fn overlap(&self, first: usize, second: usize) -> bool {
        let f = &self.nodes[first];
        let s = &self.nodes[second];
        let x1 = f.pos.x - self.spacing / 2.0;
        let x2 = s.pos.x - self.spacing / 2.0;
        let y1 = f.pos.y - self.spacing / 2.0;
        let y2 = s.pos.y - self.spacing / 2.0;
        let w1 = f.width + self.spacing;
        let w2 = s.width + self.spacing;
        let h1 = f.height + self.spacing;
        let h2 = s.height + self.spacing;
        (x1 < x2 + w2 && x2 < x1 && y1 < y2 + h2 && y2 < y1)
            || (x2 < x1 + w1 && x1 < x2 && y2 < y1 + h1 && y1 < y2)
            || (x1 < x2 + w2 && x2 < x1 && y1 < y2 && y2 < y1 + h1)
            || (x2 < x1 + w1 && x1 < x2 && y1 < y2 + h2 && y2 < y1)
    }
    fn overlap_layer(&self, nodes: &[usize]) -> bool {
        if nodes.len() < 2 {
            return false;
        }
        for index in 0..nodes.len() {
            if self.overlap(nodes[index], nodes[(index + 1) % nodes.len()]) {
                return true;
            }
        }
        false
    }
    fn unique_next_level(&self, nodes: &[usize]) -> Vec<usize> {
        let mut seen = std::collections::HashSet::new();
        let mut result = Vec::new();
        for &node in nodes {
            for child in self.successors(node) {
                if seen.insert(child) {
                    result.push(child);
                }
            }
        }
        result
    }
    fn remove_overlaps(&mut self, spacing: f64, sorter: &str) {
        self.spacing = spacing;
        let root = self.root;
        let nodes = self.successors(root);
        self.extend(&nodes, sorter);
    }
    fn extend(&mut self, nodes: &[usize], sorter: &str) {
        if nodes.is_empty() {
            return;
        }
        let old: Vec<V2> = nodes.iter().map(|&n| self.nodes[n].pos).collect();
        let mut guard = 0usize;
        while self.overlap_layer(nodes) {
            self.contract_layer(nodes, false);
            guard += 1;
            if guard > 1_000_000 {
                break;
            }
        }
        let first_pos = self.nodes[nodes[0]].pos;
        let distance = radial_length(first_pos.x - old[0].x, first_pos.y - old[0].y);
        let next = self.unique_next_level(nodes);
        for &node in &next {
            self.move_node(node, distance);
        }
        let mut next_sorted = next;
        let root = self.root;
        self.sort_nodes(root, &mut next_sorted, sorter);
        self.extend(&next_sorted, sorter);
    }
    fn radial_compact(&mut self, spacing: f64, sorter: &str) {
        self.spacing = spacing;
        let root = self.root;
        let mut last_radius = 0.0f64;
        let mut nodes = self.successors(root);
        self.compact_level(&mut nodes, &mut last_radius, sorter);
    }
    fn compact_level(&mut self, nodes: &mut [usize], last_radius: &mut f64, sorter: &str) {
        if nodes.is_empty() {
            return;
        }
        let root = self.root;
        self.sort_nodes(root, nodes, sorter);
        let radius_of = |this: &Self, node: usize| -> f64 {
            let s = this.nodes[node].pos;
            let root_pos = this.nodes[this.root].pos;
            radial_length(s.x - root_pos.x, s.y - root_pos.y)
        };
        let overlapping = |this: &Self, nodes: &[usize], last: f64| -> bool {
            if this.overlap_layer(nodes) {
                return true;
            }
            for &node in nodes {
                if let Some(parent) = this.tree_parent(node)
                    && this.overlap(node, parent)
                {
                    return true;
                }
                if (radius_of(this, node) - this.spacing) <= last {
                    return true;
                }
            }
            false
        };
        let mut contracted = false;
        let mut guard = 0usize;
        while !overlapping(self, nodes, *last_radius) {
            self.contract_layer(nodes, true);
            contracted = true;
            guard += 1;
            if guard > 1_000_000 {
                break;
            }
        }
        if contracted {
            self.contract_layer(nodes, false);
        }
        let mut next = Vec::new();
        for &node in nodes.iter() {
            next.extend(self.successors(node));
        }
        *last_radius = radius_of(self, nodes[0]);
        self.compact_level(&mut next, last_radius, sorter);
    }
    fn tree_parent(&self, node: usize) -> Option<usize> {
        self.incoming.get(node).and_then(|v| v.first().copied())
    }
    fn wedge_compact(&mut self, spacing: f64, sorter: &str) {
        self.spacing = spacing;
        let root = self.root;
        let mut first = self.successors(root);
        self.sort_nodes(root, &mut first, sorter);
        let mut left_contours: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut right_contours: HashMap<usize, Vec<usize>> = HashMap::new();
        for &parent in &first {
            left_contours.entry(parent).or_default().push(parent);
            right_contours.entry(parent).or_default().push(parent);
            let mut level = self.successors(parent);
            let mut guard = 0usize;
            while !level.is_empty() && guard <= self.nodes.len() + 2 {
                self.sort_nodes(root, &mut level, sorter);
                left_contours.entry(parent).or_default().push(level[0]);
                right_contours
                    .entry(parent)
                    .or_default()
                    .push(level[level.len() - 1]);
                let mut next = Vec::new();
                for &node in &level {
                    next.extend(self.successors(node));
                }
                level = next;
                guard += 1;
            }
        }
        let contour_overlap = |this: &Self, parent: usize, node: usize, left: bool| -> bool {
            let contour = if left {
                left_contours.get(&parent)
            } else {
                right_contours.get(&parent)
            };
            if let Some(contour) = contour {
                for &other in contour {
                    if this.overlap(node, other) {
                        return true;
                    }
                }
            }
            false
        };
        for _pass in 0..2 {
            for index in 0..first.len() {
                let node = first[index];
                let left = first[(index + first.len() - 1) % first.len()];
                let right = first[(index + 1) % first.len()];
                let mut level = vec![node];
                let mut guard = 0usize;
                while !level.is_empty() && guard <= self.nodes.len() + 2 {
                    self.sort_nodes(root, &mut level, sorter);
                    let mut predecessors = Vec::new();
                    for &n in &level {
                        if let Some(p) = self.tree_parent(n)
                            && !predecessors.contains(&p)
                        {
                            predecessors.push(p);
                        }
                    }
                    let overlapping = |this: &Self, level: &[usize]| -> bool {
                        if contour_overlap(this, left, level[0], false)
                            || contour_overlap(this, right, level[level.len() - 1], true)
                            || this.overlap_layer(level)
                        {
                            return true;
                        }
                        for &n in level {
                            for &p in &predecessors {
                                if this.overlap(n, p) {
                                    return true;
                                }
                            }
                        }
                        false
                    };
                    let mut contracted = false;
                    let mut inner_guard = 0usize;
                    while !overlapping(self, &level) {
                        self.contract_layer(&level, true);
                        contracted = true;
                        inner_guard += 1;
                        if inner_guard > 1_000_000 {
                            break;
                        }
                    }
                    if contracted {
                        self.contract_layer(&level, false);
                    }
                    let mut next = Vec::new();
                    for &n in &level {
                        next.extend(self.successors(n));
                    }
                    level = next;
                    guard += 1;
                }
            }
        }
    }
    fn rotate_graph(&mut self, target_angle: f64, compute_additional: bool) {
        let mut target_angle = target_angle;
        if compute_additional {
            let outgoing = self.root_out_targets.clone();
            if !outgoing.is_empty() {
                let first_node = outgoing.first().copied().flatten();
                let last_node = outgoing.last().copied().flatten();
                if let (Some(fi), Some(li)) = (first_node, last_node) {
                    let f = &self.nodes[fi];
                    let l = &self.nodes[li];
                    let first_vec = V2::new(f.pos.x + f.width / 2.0, f.pos.y + f.height / 2.0);
                    let last_vec = V2::new(l.pos.x + l.width / 2.0, l.pos.y + l.height / 2.0);
                    let mut alpha = target_angle;
                    if alpha <= 0.0 {
                        alpha += 2.0 * std::f64::consts::PI;
                    }
                    let denom = last_vec.len() * first_vec.len();
                    let wedge_angle = if denom > 0.0 {
                        ((last_vec.dot(first_vec)) / denom).clamp(-1.0, 1.0).acos()
                    } else {
                        0.0
                    };
                    let wedge_angle = if wedge_angle <= 0.0 {
                        wedge_angle + 2.0 * std::f64::consts::PI
                    } else {
                        wedge_angle
                    };
                    let mut alignment = last_vec.y.atan2(last_vec.x);
                    if alignment <= 0.0 {
                        alignment += 2.0 * std::f64::consts::PI;
                    }
                    target_angle = std::f64::consts::PI - (alignment - alpha + wedge_angle / 2.0);
                }
            }
        }
        let sine = target_angle.sin();
        let cosine = target_angle.cos();
        for i in 0..self.nodes.len() {
            let center = self.center(i);
            let xcos = center.x * cosine;
            let ysin = center.y * sine;
            let xsin = center.x * sine;
            let ycos = center.y * cosine;
            let rx = xcos - ysin;
            let ry = xsin + ycos;
            let n = &mut self.nodes[i];
            n.pos = V2::new(rx - n.width / 2.0, ry - n.height / 2.0);
        }
    }

    fn calculate_graph_size(&mut self, padding: Spacing, center_on_root: bool) {
        if self.nodes.is_empty() {
            return;
        }
        let mut min_x = f64::MAX;
        let mut min_y = f64::MAX;
        let mut max_x = f64::MIN_POSITIVE;
        let mut max_y = f64::MIN_POSITIVE;
        for n in &self.nodes {
            min_x = min_x.min(n.pos.x);
            min_y = min_y.min(n.pos.y);
            max_x = max_x.max(n.pos.x + n.width);
            max_y = max_y.max(n.pos.y + n.height);
        }
        let mut offset = V2::new(min_x - padding.left, min_y - padding.top);
        let mut width = max_x - min_x + padding.left + padding.right;
        let mut height = max_y - min_y + padding.top + padding.bottom;
        if center_on_root {
            let root = &self.nodes[self.root];
            let root_x = root.pos.x + root.width / 2.0 - offset.x;
            let root_y = root.pos.y + root.height / 2.0 - offset.y;
            let dx = width - root_x;
            let dy = height - root_y;
            if dx < width / 2.0 {
                let additional = dx - root_x;
                width += additional;
                offset.x -= additional;
            } else {
                width += root_x - dx;
            }
            if dy < height / 2.0 {
                let additional = dy - root_y;
                height += additional;
                offset.y -= additional;
            } else {
                height += root_y - dy;
            }
        }
        for n in &mut self.nodes {
            n.pos = n.pos.sub(offset);
        }
        let _ = (width, height);
    }
}

fn radial_length(x: f64, y: f64) -> f64 {
    let xs = x * x;
    let ys = y * y;
    (xs + ys).sqrt()
}

fn polar_arc(position: V2, offset: f64) -> f64 {
    let mut arc = position.y.atan2(position.x);
    if arc < 0.0 {
        arc += 2.0 * std::f64::consts::PI;
    }
    arc += offset;
    if arc > 2.0 * std::f64::consts::PI {
        arc -= 2.0 * std::f64::consts::PI;
    }
    arc
}

fn clip_vector(vector: V2, size: V2) -> V2 {
    let mut xs = 1.0;
    let mut ys = 1.0;
    if vector.x.abs() > size.x / 2.0 {
        xs = size.x / 2.0 / vector.x.abs();
    }
    if vector.y.abs() > size.y / 2.0 {
        ys = size.y / 2.0 / vector.y.abs();
    }
    vector.scale(xs.min(ys))
}

fn clipped_endpoints(source: V2, target: V2, source_size: V2, target_size: V2) -> (V2, V2) {
    let mut vector = target.sub(source);
    let source_clip = clip_vector(vector, source_size);
    vector = vector.sub(source_clip);
    let source = target.sub(vector);
    let target_clip = clip_vector(vector, target_size);
    vector = vector.sub(target_clip);
    let target = source.add(vector);
    (source, target)
}

pub(crate) fn radial_layout(
    g: &Graph,
    _scope: &crate::layout::neato::state::Scope,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    let spacing = opt_f64_min(g, "elk.spacing.nodeNode", 20.0, 0.0, ANCHOR)?;
    let padding = padding(g, 12.0, ANCHOR)?;
    let mut radius = opt_f64_min(g, "elk.radial.radius", 0.0, 0.0, ANCHOR)?;
    let compactor = opt_enum(
        g,
        "elk.radial.compactor",
        "NONE",
        &["NONE", "RADIAL_COMPACTION", "WEDGE_COMPACTION"],
        ANCHOR,
    )?;
    let step = opt_i64_min(g, "elk.radial.compactionStepSize", 1, 0, ANCHOR)?;
    let sorter = opt_enum(
        g,
        "elk.radial.sorter",
        "NONE",
        &["NONE", "POLAR_COORDINATE", "ID"],
        ANCHOR,
    )?;
    let wedge = opt_enum(
        g,
        "elk.radial.wedgeCriteria",
        "NODE_SIZE",
        &["LEAF_NUMBER", "NODE_SIZE"],
        ANCHOR,
    )?;
    let optimizer = opt_enum(
        g,
        "elk.radial.optimizationCriteria",
        "NONE",
        &[
            "NONE",
            "EDGE_LENGTH",
            "EDGE_LENGTH_BY_POSITION",
            "CROSSING_MINIMIZATION_BY_POSITION",
        ],
        ANCHOR,
    )?;
    let center_on_root = opt_bool(g, "elk.radial.centerOnRoot", false, ANCHOR)?;
    let rotate = opt_bool(g, "elk.radial.rotate", false, ANCHOR)?;
    let target_angle = opt_f64_min(g, "elk.radial.rotation.targetAngle", 0.0, f64::MIN, ANCHOR)?;
    let compute_additional = opt_bool(
        g,
        "elk.radial.rotation.computeAdditionalWedgeSpace",
        false,
        ANCHOR,
    )?;
    let _outgoing_edge_angles =
        opt_bool(g, "elk.radial.rotation.outgoingEdgeAngles", false, ANCHOR)?;
    let omit_micro = opt_bool(g, "elk.omitNodeMicroLayout", false, ANCHOR)?;
    let _ = omit_micro;

    let (w, h) = node_sizes_pt(g, nlist);
    let mut index = HashMap::with_capacity(n);
    for (i, &id) in nlist.iter().enumerate() {
        index.insert(id, i);
    }
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut incoming: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut edge_pairs: Vec<(usize, usize)> = Vec::new();
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (ei, e) in g.edges.iter().enumerate() {
        let (Some(&a), Some(&b)) = (index.get(&e.tail), index.get(&e.head)) else {
            continue;
        };
        if a == b {
            continue;
        }
        out[a].push(b);
        incoming[b].push(a);
        edge_pairs.push((a, b));
        out_edges[a].push(ei);
    }
    let mut nodes = Vec::with_capacity(n);
    for i in 0..n {
        let (tlx, tly) = elk_common::input_top_left_pt(g, nlist[i], i, &w, &h);
        let has_pos = g
            .node(nlist[i])
            .attrs
            .get("pos")
            .is_some_and(|s| !s.is_empty());
        let position_opt = if has_pos {
            V2::new(tlx + w[i] / 2.0, tly + h[i] / 2.0)
        } else {
            V2::new(0.0, 0.0)
        };
        let order_id = node_attr_i64(g, nlist[i], "elk.radial.orderId", 0);
        nodes.push(RNode {
            width: w[i],
            height: h[i],
            pos: V2::new(tlx, tly),
            position_opt,
            order_id,
        });
    }
    let explicit_root = g
        .attr(&[], crate::cgraph::model::AttrCat::Graph, "root")
        .filter(|s| !s.is_empty())
        .and_then(|name| nlist.iter().position(|&id| g.node(id).name == name));
    let root = if let Some(r) = explicit_root {
        r
    } else {
        (0..n)
            .find(|&i| incoming[i].is_empty())
            .ok_or_else(|| fail(ANCHOR, "the given graph is not a tree"))?
    };
    let root_out_targets: Vec<Option<usize>> = g
        .edges
        .iter()
        .filter(|e| index.get(&e.tail) == Some(&root))
        .map(|e| index.get(&e.head).copied())
        .collect();
    let mut radial = Radial {
        nodes,
        out,
        incoming,
        root,
        spacing,
        step,
        radius: 0.0,
        root_out_targets,
    };
    if radius == 0.0 {
        let mut largest = 0.0f64;
        for node in &radial.nodes {
            largest = largest.max(radial_length(node.width, node.height));
        }
        radius = largest;
    }
    radial.radius = radius;
    radial.position_graph(radius, &sorter, &wedge, &optimizer);
    radial.remove_overlaps(spacing, &sorter);
    match compactor.as_str() {
        "RADIAL_COMPACTION" => radial.radial_compact(spacing, &sorter),
        "WEDGE_COMPACTION" => radial.wedge_compact(spacing, &sorter),
        _ => {}
    }
    if rotate {
        radial.rotate_graph(target_angle, compute_additional);
    }
    radial.calculate_graph_size(padding, center_on_root);
    let max_edges = g.edges.len();
    let routes = {
        // Straight clipped routes computed in the current node frame.
        let mut routes: Vec<Option<Vec<V2>>> = vec![None; max_edges];
        for (ei, e) in g.edges.iter().enumerate() {
            let (Some(&s), Some(&t)) = (index.get(&e.tail), index.get(&e.head)) else {
                continue;
            };
            if s == t {
                continue;
            }
            let source_shape = &radial.nodes[s];
            let target_shape = &radial.nodes[t];
            let source = V2::new(
                source_shape.pos.x + source_shape.width / 2.0,
                source_shape.pos.y + source_shape.height / 2.0,
            );
            let target = V2::new(
                target_shape.pos.x + target_shape.width / 2.0,
                target_shape.pos.y + target_shape.height / 2.0,
            );
            let (source, target) = clipped_endpoints(
                source,
                target,
                V2::new(source_shape.width, source_shape.height),
                V2::new(target_shape.width, target_shape.height),
            );
            routes[ei] = Some(vec![source, target]);
        }
        routes
    };
    for (i, node) in radial.nodes.iter().enumerate() {
        write_center_pt(
            pos_by_id,
            i,
            node.pos.x + node.width / 2.0,
            node.pos.y + node.height / 2.0,
        );
    }
    supply_routes(g, &routes, &vec![None; max_edges], ctx);
    let _ = (edge_pairs, out_edges);
    Ok(())
}
