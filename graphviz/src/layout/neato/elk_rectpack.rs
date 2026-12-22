//! ELK 0.12.0 rectangle packing engine (elk.rectangle-packing).
//!
//! Faithful port of the width approximation, initial placement and
//! row-filling/compaction phase of ELK's RectPacking provider.
#![cfg_attr(not(feature = "layout-elk-pack"), allow(dead_code, unused_imports))]
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::neato::elk_common::{
    self, Spacing, V2, fail, node_attr_bool, node_attr_i64, opt_bool, opt_enum, opt_f64,
    opt_f64_min, opt_i64_min, padding,
};
use std::cmp::Ordering;

const ANCHOR: &str = "layout/elk-rectpacking";

#[derive(Clone)]
struct BlockRow {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    spacing: f64,
    nodes: Vec<usize>,
}

impl BlockRow {
    fn new(x: f64, y: f64, spacing: f64) -> Self {
        BlockRow {
            x,
            y,
            width: 0.0,
            height: 0.0,
            spacing,
            nodes: Vec::new(),
        }
    }
}

#[derive(Clone)]
struct Block {
    children: Vec<usize>,
    rows: Vec<BlockRow>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    min_width: f64,
    min_height: f64,
    max_height: f64,
    smallest_width: f64,
    smallest_height: f64,
    average_height: f64,
    parent: usize,
    stack: usize,
    spacing: f64,
    fixed: bool,
    position_fixed: bool,
}

#[derive(Clone)]
struct Stack {
    blocks: Vec<usize>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    spacing: f64,
}

#[derive(Clone)]
struct RectRow {
    y: f64,
    width: f64,
    height: f64,
    spacing: f64,
    blocks: Vec<usize>,
    stacks: Vec<usize>,
}

struct RP {
    w: Vec<f64>,
    h: Vec<f64>,
    x: Vec<f64>,
    y: Vec<f64>,
    in_new_row: Vec<bool>,
    blocks: Vec<Block>,
    stacks: Vec<Stack>,
    rows: Vec<RectRow>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Placement {
    WholeDrawing,
    LastRight,
    LastBelow,
    WholeRight,
    WholeBelow,
}

#[derive(Clone, Copy)]
struct Drawing {
    dar: f64,
    width: f64,
    height: f64,
    area: f64,
    aspect: f64,
    scale: f64,
    additional_height: f64,
    option: Placement,
    next_x: f64,
    next_y: f64,
}

impl Drawing {
    fn new(dar: f64, width: f64, height: f64, option: Placement, x: f64, y: f64) -> Self {
        let mut result = Drawing {
            dar,
            width,
            height,
            area: 0.0,
            aspect: 0.0,
            scale: 0.0,
            additional_height: 0.0,
            option,
            next_x: x,
            next_y: y,
        };
        if width > 0.0 && height > 0.0 {
            result.area = width * height;
            result.aspect = width / height;
            result.scale = (dar / width).min(1.0 / height);
        }
        result
    }
}

impl RP {
    fn new(w: &[f64], h: &[f64], in_new_row: Vec<bool>, _spacing: f64) -> Self {
        RP {
            w: w.to_vec(),
            h: h.to_vec(),
            x: vec![0.0; w.len()],
            y: vec![0.0; w.len()],
            in_new_row,
            blocks: Vec::new(),
            stacks: Vec::new(),
            rows: Vec::new(),
        }
    }
    fn new_block(&mut self, x: f64, y: f64, parent: usize, spacing: f64) -> usize {
        let id = self.blocks.len();
        self.blocks.push(Block {
            children: Vec::new(),
            rows: Vec::new(),
            x,
            y,
            width: 0.0,
            height: 0.0,
            min_width: 0.0,
            min_height: 0.0,
            max_height: 0.0,
            smallest_width: f64::INFINITY,
            smallest_height: f64::INFINITY,
            average_height: 0.0,
            parent,
            stack: usize::MAX,
            spacing,
            fixed: false,
            position_fixed: false,
        });
        id
    }
    fn new_stack(&mut self, x: f64, y: f64, spacing: f64) -> usize {
        let id = self.stacks.len();
        self.stacks.push(Stack {
            blocks: Vec::new(),
            x,
            y,
            width: 0.0,
            height: 0.0,
            spacing,
        });
        id
    }
    fn new_row(&mut self, y: f64, spacing: f64) -> usize {
        let id = self.rows.len();
        self.rows.push(RectRow {
            y,
            width: 0.0,
            height: 0.0,
            spacing,
            blocks: Vec::new(),
            stacks: Vec::new(),
        });
        id
    }
    fn block_row_add(&mut self, block_id: usize, row_index: usize, node: usize) {
        let row = &mut self.blocks[block_id].rows[row_index];
        let spacing = row.spacing;
        let x = row.x + row.width + if row.nodes.is_empty() { 0.0 } else { spacing };
        let y = row.y;
        self.x[node] = x;
        self.y[node] = y;
        row.height = row.height.max(self.h[node]);
        if !row.nodes.is_empty() {
            row.width += spacing;
        }
        row.width += self.w[node];
        row.nodes.push(node);
    }
    fn block_row_update(&mut self, block_id: usize, row_index: usize) {
        let mut width = 0.0;
        let mut height: f64 = 0.0;
        let spacing = self.blocks[block_id].rows[row_index].spacing;
        let row_x = self.blocks[block_id].rows[row_index].x;
        let row_y = self.blocks[block_id].rows[row_index].y;
        let nodes = self.blocks[block_id].rows[row_index].nodes.clone();
        for &id in &nodes {
            self.x[id] = row_x + width;
            self.y[id] = row_y;
            width += self.w[id] + spacing;
            height = height.max(self.h[id] + spacing);
        }
        let row = &mut self.blocks[block_id].rows[row_index];
        row.width = width - spacing;
        row.height = height - spacing;
    }
    fn block_row_remove(&mut self, block_id: usize, row_index: usize, node: usize) {
        let row = &mut self.blocks[block_id].rows[row_index];
        if let Some(pos) = row.nodes.iter().position(|&n| n == node) {
            row.nodes.remove(pos);
        }
        self.block_row_update(block_id, row_index);
    }
    fn block_adjust_add(&mut self, block_id: usize, node: usize) {
        let spacing = self.blocks[block_id].spacing;
        let last_row_width = self.blocks[block_id]
            .rows
            .last()
            .map(|r| r.width)
            .unwrap_or(0.0);
        let nchild = self.blocks[block_id].children.len() + 1;
        let last_row_height = self.blocks[block_id]
            .rows
            .last()
            .map(|r| r.height)
            .unwrap_or(0.0);
        {
            let b = &mut self.blocks[block_id];
            b.smallest_width = b.smallest_width.min(self.w[node]);
            b.width = b.width.max(last_row_width);
            b.min_width = b
                .min_width
                .max(self.w[node] + if nchild == 1 { 0.0 } else { spacing });
            b.smallest_height = b.smallest_height.min(self.h[node]);
            if nchild > 1 {
                b.max_height += spacing;
            }
            b.max_height += self.h[node];
            b.min_height = b.min_height.max(self.h[node]);
            let mut total = if b.rows.len() > 1 {
                (b.rows.len() - 1) as f64 * spacing
            } else {
                0.0
            };
            for r in &b.rows {
                total += r.height;
            }
            b.height = total;
            b.average_height =
                b.max_height / nchild as f64 - spacing * ((nchild - 1) as f64 / nchild as f64);
        }
        let _ = last_row_height;
        self.row_notify(self.blocks[block_id].parent);
    }
    fn block_add(&mut self, block_id: usize, node: usize) {
        if self.blocks[block_id].rows.is_empty() {
            let x = self.blocks[block_id].x;
            let y = self.blocks[block_id].y;
            let sp = self.blocks[block_id].spacing;
            self.blocks[block_id].rows.push(BlockRow::new(x, y, sp));
        }
        self.blocks[block_id].children.push(node);
        let ri = self.blocks[block_id].rows.len() - 1;
        self.block_row_add(block_id, ri, node);
        self.block_adjust_add(block_id, node);
    }
    fn block_add_new_row(&mut self, block_id: usize, node: usize) {
        self.blocks[block_id].children.push(node);
        let last_y = self.blocks[block_id]
            .rows
            .last()
            .map(|r| r.y)
            .unwrap_or(0.0);
        let last_h = self.blocks[block_id]
            .rows
            .last()
            .map(|r| r.height)
            .unwrap_or(0.0);
        let x = self.blocks[block_id].x;
        let sp = self.blocks[block_id].spacing;
        self.blocks[block_id]
            .rows
            .push(BlockRow::new(x, last_y + last_h + sp, sp));
        let ri = self.blocks[block_id].rows.len() - 1;
        self.block_row_add(block_id, ri, node);
        self.block_adjust_add(block_id, node);
    }
    fn block_adjust_remove(&mut self, block_id: usize) {
        let spacing = self.blocks[block_id].spacing;
        let children = self.blocks[block_id].children.clone();
        let rows_len = self.blocks[block_id].rows.len();
        let mut new_w = 0.0f64;
        let mut new_h = 0.0f64;
        for (i, r) in self.blocks[block_id].rows.iter().enumerate() {
            new_w = new_w.max(r.width);
            new_h += r.height;
            if i > 0 {
                new_h += spacing;
            }
        }
        let _ = rows_len;
        {
            let b = &mut self.blocks[block_id];
            b.width = new_w;
            b.height = new_h;
            b.min_width = 0.0;
            b.min_height = 0.0;
            b.max_height = 0.0;
            b.smallest_width = f64::INFINITY;
            b.smallest_height = f64::INFINITY;
            for &id in &children {
                b.smallest_width = b.smallest_width.min(self.w[id]);
                b.min_width = b.min_width.max(self.w[id]);
                b.min_height = b.min_height.max(self.h[id]);
                b.smallest_height = b.smallest_height.min(self.h[id]);
                b.max_height += self.h[id] + spacing;
            }
            if !children.is_empty() {
                let n = children.len() as f64;
                b.average_height = b.max_height / n - spacing * ((n - 1.0) / n);
            }
        }
        self.row_notify(self.blocks[block_id].parent);
    }
    fn block_remove(&mut self, block_id: usize, node: usize) {
        if let Some(pos) = self.blocks[block_id]
            .children
            .iter()
            .position(|&n| n == node)
        {
            self.blocks[block_id].children.remove(pos);
        }
        let mut found_row = None;
        for (ri, row) in self.blocks[block_id].rows.iter().enumerate() {
            if row.nodes.contains(&node) {
                found_row = Some(ri);
                break;
            }
        }
        if let Some(ri) = found_row {
            self.block_row_remove(block_id, ri, node);
            if self.blocks[block_id].rows[ri].nodes.is_empty() {
                self.blocks[block_id].rows.remove(ri);
            }
        }
        self.block_adjust_remove(block_id);
    }
    fn block_set_location(&mut self, block_id: usize, x: f64, y: f64) {
        let dx = x - self.blocks[block_id].x;
        let dy = y - self.blocks[block_id].y;
        let children = self.blocks[block_id].children.clone();
        for id in children {
            self.x[id] += dx;
            self.y[id] += dy;
        }
        for row in self.blocks[block_id].rows.iter_mut() {
            row.x += dx;
            row.y += dy;
        }
        self.blocks[block_id].x = x;
        self.blocks[block_id].y = y;
    }
    fn block_layout_in(&mut self, block_id: usize, width: f64, place: bool) -> (f64, f64) {
        let spacing = self.blocks[block_id].spacing;
        let block_x = self.blocks[block_id].x;
        let block_y = self.blocks[block_id].y;
        let children = self.blocks[block_id].children.clone();
        let mut current_x = 0.0;
        let mut current_y = block_y;
        let mut current_width: f64 = 0.0;
        let mut current_height: f64 = 0.0;
        let mut max_height = 0.0;
        let mut width_in_row = 0.0;
        let mut row_index = 0usize;
        let mut index = 0usize;
        if place {
            self.blocks[block_id].rows = vec![BlockRow::new(block_x, block_y, spacing)];
        }
        for id in children {
            let mut space = if index > 0 { spacing } else { 0.0 };
            if current_x + self.w[id] + space > width && max_height > 0.0 {
                current_x = 0.0;
                current_y += max_height + spacing;
                current_width = current_width.max(width_in_row);
                current_height += max_height + spacing;
                max_height = 0.0;
                width_in_row = 0.0;
                index = 0;
                if place {
                    row_index += 1;
                    self.blocks[block_id]
                        .rows
                        .push(BlockRow::new(block_x, current_y, spacing));
                }
            }
            space = if index > 0 { spacing } else { 0.0 };
            width_in_row += self.w[id] + space;
            max_height = max_height.max(self.h[id]);
            if place {
                self.block_row_add(block_id, row_index, id);
            }
            current_x += self.w[id] + space;
            index += 1;
        }
        current_width = current_width.max(width_in_row);
        current_height += max_height;
        if place {
            self.blocks[block_id].width = current_width;
            self.blocks[block_id].height = current_height;
            let p = self.blocks[block_id].parent;
            self.row_notify(p);
        }
        (current_width, current_height)
    }
    fn block_place_in(&mut self, block_id: usize, width: f64) -> bool {
        let old_w = self.blocks[block_id].width;
        let old_h = self.blocks[block_id].height;
        let (w, h) = self.block_layout_in(block_id, width, true);
        w != old_w || h != old_h
    }
    fn block_height_for_width(&mut self, block_id: usize, width: f64) -> f64 {
        self.block_layout_in(block_id, width, false).1
    }
    fn block_width_for_height(&mut self, block_id: usize, height: f64) -> f64 {
        if self.blocks[block_id].max_height <= height {
            return self.blocks[block_id].min_width;
        }
        let min_w = self.blocks[block_id].min_width;
        let (w0, h0) = self.block_layout_in(block_id, min_w, false);
        if w0 <= min_w && h0 <= height {
            return min_w;
        }
        let mut upper = self.blocks[block_id].width;
        let mut lower = self.blocks[block_id].min_width;
        let mut viable = self.blocks[block_id].width;
        let mut trial = (upper - lower) / 2.0 + lower;
        while lower + 1.0 < upper {
            let (w, h) = self.block_layout_in(block_id, trial, false);
            if w <= trial && h <= height {
                viable = trial;
                upper = trial;
            } else {
                lower = trial;
            }
            trial = (upper - lower) / 2.0 + lower;
        }
        viable
    }
    fn block_expand(&mut self, block_id: usize, additional_width: f64, additional_height: f64) {
        let width = self.blocks[block_id].width + additional_width;
        self.blocks[block_id].width = width;
        self.blocks[block_id].height += additional_height;
        let nrows = self.blocks[block_id].rows.len();
        if nrows == 0 {
            return;
        }
        let per_row = additional_height / nrows as f64;
        for index in 0..nrows {
            self.block_row_expand(block_id, index, width, per_row);
        }
    }
    fn block_row_expand(
        &mut self,
        block_id: usize,
        row_index: usize,
        width: f64,
        additional_height: f64,
    ) {
        let nodes = self.blocks[block_id].rows[row_index].nodes.clone();
        if nodes.is_empty() {
            return;
        }
        let additional_width =
            (width - self.blocks[block_id].rows[row_index].width) / nodes.len() as f64;
        {
            let row = &mut self.blocks[block_id].rows[row_index];
            row.height += additional_height;
            row.width = width;
        }
        let row_height = self.blocks[block_id].rows[row_index].height;
        for (i, &id) in nodes.iter().enumerate() {
            self.x[id] += i as f64 * additional_width;
            self.y[id] += row_index as f64 * additional_height;
            self.w[id] += additional_width;
            self.h[id] = row_height;
        }
    }
    fn stack_add(&mut self, stack_id: usize, block_id: usize) {
        self.blocks[block_id].stack = stack_id;
        let spacing = self.stacks[stack_id].spacing;
        let bw = self.blocks[block_id].width;
        let bh = self.blocks[block_id].height;
        let s = &mut self.stacks[stack_id];
        s.width = s.width.max(bw);
        if !s.blocks.is_empty() {
            s.height += spacing;
        }
        s.height += bh;
        s.blocks.push(block_id);
    }
    fn stack_update(&mut self, stack_id: usize) {
        let spacing = self.stacks[stack_id].spacing;
        let blocks = self.stacks[stack_id].blocks.clone();
        let mut width = 0.0f64;
        let mut height = 0.0f64;
        for (index, &b) in blocks.iter().enumerate() {
            width = width.max(self.blocks[b].width);
            if index > 0 {
                height += spacing;
            }
            height += self.blocks[b].height;
        }
        self.stacks[stack_id].width = width;
        self.stacks[stack_id].height = height;
    }
    fn stack_set_location(&mut self, stack_id: usize, x: f64, y: f64) {
        let dx = x - self.stacks[stack_id].x;
        let dy = y - self.stacks[stack_id].y;
        let blocks = self.stacks[stack_id].blocks.clone();
        for b in blocks {
            let bx = self.blocks[b].x + dx;
            let by = self.blocks[b].y + dy;
            self.block_set_location(b, bx, by);
        }
        self.stacks[stack_id].x = x;
        self.stacks[stack_id].y = y;
    }
    fn stack_minimum_width(&self, stack_id: usize) -> f64 {
        let mut result = 0.0f64;
        for &b in &self.stacks[stack_id].blocks {
            result = result.max(self.blocks[b].min_width);
        }
        result
    }
    fn stack_width_for_height(&mut self, stack_id: usize, height: f64) -> f64 {
        if self.stacks[stack_id].blocks.len() == 1 {
            let b = self.stacks[stack_id].blocks[0];
            return self.block_width_for_height(b, height);
        }
        let mut lower = self.stack_minimum_width(stack_id);
        let mut upper = self.stacks[stack_id].width;
        let mut viable = self.stacks[stack_id].width;
        let mut trial = (upper - lower) / 2.0 + lower;
        while lower + 1.0 < upper {
            let mut total = 0.0;
            for &b in &self.stacks[stack_id].blocks.clone() {
                total += self.block_height_for_width(b, trial);
            }
            if total < height {
                viable = trial;
                upper = trial;
            } else {
                lower = trial;
            }
            trial = (upper - lower) / 2.0 + lower;
        }
        viable
    }
    fn stack_place_in(&mut self, stack_id: usize, width: f64) {
        let sx = self.stacks[stack_id].x;
        let mut current_y = self.stacks[stack_id].y;
        let mut current_height;
        let mut current_width = 0.0f64;
        let blocks = self.stacks[stack_id].blocks.clone();
        let spacing = self.stacks[stack_id].spacing;
        for b in blocks {
            self.block_set_location(b, sx, current_y);
            self.block_place_in(b, width);
            current_width = current_width.max(self.blocks[b].width);
            current_y += self.blocks[b].height + spacing;
            current_height = current_y;
            let _ = current_height;
        }
        current_height = current_y;
        self.stacks[stack_id].width = current_width;
        self.stacks[stack_id].height = current_height;
    }
    fn stack_expand(&mut self, stack_id: usize, additional_width: f64, additional_height: f64) {
        let blocks = self.stacks[stack_id].blocks.clone();
        if blocks.is_empty() {
            return;
        }
        let per_block = additional_height / blocks.len() as f64;
        let sw = self.stacks[stack_id].width;
        for (index, b) in blocks.into_iter().enumerate() {
            let bx = self.blocks[b].x;
            let by = self.blocks[b].y + index as f64 * per_block;
            self.block_set_location(b, bx, by);
            let add_w = sw - self.blocks[b].width + additional_width;
            self.block_expand(b, add_w, per_block);
        }
    }
    fn row_notify(&mut self, row_id: usize) {
        if row_id == usize::MAX {
            return;
        }
        let blocks = self.rows[row_id].blocks.clone();
        let spacing = self.rows[row_id].spacing;
        let mut width = 0.0f64;
        let mut height = f64::NEG_INFINITY;
        for (index, &b) in blocks.iter().enumerate() {
            if index > 0 {
                width += spacing;
            }
            width += self.blocks[b].width;
            height = height.max(self.blocks[b].height);
        }
        self.rows[row_id].width = width;
        self.rows[row_id].height = height;
    }
    fn row_add(&mut self, row_id: usize, block_id: usize) {
        let spacing = self.rows[row_id].spacing;
        let height = self.blocks[block_id].height;
        let width = self.blocks[block_id].width;
        let row = &mut self.rows[row_id];
        row.height = row.height.max(height);
        if !row.blocks.is_empty() {
            row.width += spacing;
        }
        row.width += width;
        row.blocks.push(block_id);
    }
    fn row_remove(&mut self, row_id: usize, block_id: usize) {
        if row_id == usize::MAX || row_id >= self.rows.len() {
            return;
        }
        let width = self.blocks[block_id].width;
        let spacing = self.rows[row_id].spacing;
        let row = &mut self.rows[row_id];
        if let Some(pos) = row.blocks.iter().position(|&b| b == block_id) {
            row.blocks.remove(pos);
        } else {
            return;
        }
        row.width -= width;
        if !row.blocks.is_empty() {
            row.width -= spacing;
        }
        row.height = f64::from_bits(1);
        let blocks = row.blocks.clone();
        for b in blocks {
            row.height = row.height.max(self.blocks[b].height);
        }
    }
    fn row_set_y(&mut self, row_id: usize, y: f64) {
        let diff = y - self.rows[row_id].y;
        let stacks = self.rows[row_id].stacks.clone();
        for s in stacks {
            let sx = self.stacks[s].x;
            let sy = self.stacks[s].y + diff;
            self.stack_set_location(s, sx, sy);
        }
        self.rows[row_id].y = y;
    }
    fn row_expand(&mut self, row_id: usize, width: f64, additional_height: f64) {
        let stacks = self.rows[row_id].stacks.clone();
        if stacks.is_empty() {
            return;
        }
        let per_stack = (width - self.rows[row_id].width) / stacks.len() as f64;
        let row_height = self.rows[row_id].height;
        for (index, s) in stacks.into_iter().enumerate() {
            let sx = self.stacks[s].x + index as f64 * per_stack;
            let sy = self.stacks[s].y;
            self.stack_set_location(s, sx, sy);
            let sh = self.stacks[s].height;
            self.stack_expand(s, per_stack, row_height - sh + additional_height);
        }
    }
}

fn similar_height(rp: &RP, block_id: usize, node: usize) -> bool {
    let h = rp.h[node];
    let b = &rp.blocks[block_id];
    (h >= b.smallest_height && h <= b.min_height)
        || (b.average_height * 0.5 <= h && b.average_height * 1.5 >= h)
}

fn initial_placement(
    rp: &mut RP,
    order: &[usize],
    width: f64,
    spacing: f64,
    row_height_reevaluation: bool,
) -> Vec<usize> {
    let mut rows: Vec<usize> = Vec::new();
    let row_first = rp.new_row(0.0, spacing);
    let b0 = rp.new_block(0.0, 0.0, row_first, spacing);
    rp.row_add(row_first, b0);
    let mut row = row_first;
    let mut current_width = 0.0f64;
    let mut drawing_height = 0.0f64;
    for &id in order {
        let mut value = *rp.rows[row].blocks.last().unwrap();
        let w_node = rp.w[id];
        let mut potential = current_width + w_node;
        let first_has_children = !rp.blocks[rp.rows[row].blocks[0]].children.is_empty();
        if first_has_children {
            potential += spacing;
        }
        if potential > width || rp.in_new_row[id] {
            let rh = rp.rows[row].height;
            drawing_height += rh + spacing;
            rows.push(row);
            row = rp.new_row(drawing_height, spacing);
            value = rp.new_block(0.0, rp.rows[row].y, row, spacing);
            rp.row_add(row, value);
        }
        if rp.blocks[value].children.is_empty()
            || (!row_height_reevaluation && similar_height(rp, value, id))
        {
            rp.block_add(value, id);
        } else {
            let new_x = rp.blocks[value].x + rp.blocks[value].width + spacing;
            let new_y = rp.rows[row].y;
            value = rp.new_block(new_x, new_y, row, spacing);
            rp.row_add(row, value);
            rp.block_add(value, id);
        }
        current_width = rp.x[id] + rp.w[id];
    }
    rows.push(row);
    rows
}

fn block_place_rect_in_block(
    rp: &mut RP,
    row_id: usize,
    value: usize,
    node: usize,
    width: f64,
    spacing: f64,
) -> bool {
    if !similar_height(rp, value, node) {
        return false;
    }
    let last_x = rp.blocks[value].rows.last().map(|r| r.x).unwrap_or(0.0);
    let last_width = rp.blocks[value].rows.last().map(|r| r.width).unwrap_or(0.0);
    let last_y = rp.blocks[value].rows.last().map(|r| r.y).unwrap_or(0.0);
    let row_y = rp.rows[row_id].y;
    let row_height = rp.rows[row_id].height;
    let nblocks = rp.rows[row_id].blocks.len();
    if last_x + last_width + rp.w[node] + spacing <= width
        && (last_y - row_y + rp.h[node] <= row_height || nblocks == 1)
    {
        rp.block_add(value, node);
        return true;
    }
    if rp.blocks[value].x + rp.w[node] <= width
        && rp.blocks[value].y + rp.blocks[value].height + rp.h[node] + spacing <= row_y + row_height
    {
        rp.block_add_new_row(value, node);
        return true;
    }
    false
}

fn reset_coordinates(rp: &mut RP, order: &[usize]) {
    for &id in order {
        rp.x[id] = 0.0;
        rp.y[id] = 0.0;
    }
}

fn rectangle_dimensions(rp: &RP, order: &[usize]) -> V2 {
    let mut result = V2::default();
    for &id in order {
        result.x = result.x.max(rp.x[id] + rp.w[id]);
        result.y = result.y.max(rp.y[id] + rp.h[id]);
    }
    result
}

fn rows_dimensions(rp: &RP, rows: &[usize], spacing: f64) -> V2 {
    let mut result = V2::default();
    for (index, &rid) in rows.iter().enumerate() {
        result.x = result.x.max(rp.rows[rid].width);
        if index > 0 {
            result.y += spacing;
        }
        result.y += rp.rows[rid].height;
    }
    result
}

fn finish_packing(size: V2, minimum: V2, padding: Spacing, dar: f64) -> Drawing {
    let width = size.x.max(minimum.x - padding.horizontal());
    let height = size.y.max(minimum.y - padding.vertical());
    let additional_height = height - size.y;
    let mut drawing = Drawing::new(
        dar,
        width,
        height + additional_height,
        Placement::WholeDrawing,
        0.0,
        0.0,
    );
    drawing.additional_height = additional_height;
    drawing
}

fn adjust_row(rp: &mut RP, row_id: usize, spacing: f64) {
    let stacks = rp.rows[row_id].stacks.clone();
    rp.rows[row_id].height = 0.0;
    rp.rows[row_id].width = 0.0;
    for (index, &s) in stacks.iter().enumerate() {
        rp.stack_update(s);
        rp.rows[row_id].height = rp.rows[row_id].height.max(rp.stacks[s].height);
        if index > 0 {
            rp.rows[row_id].width += spacing;
        }
        rp.rows[row_id].width += rp.stacks[s].width;
    }
}

fn next_block(
    rp: &RP,
    rows: &[usize],
    row_id: usize,
    block_index: usize,
    next_row_index: usize,
) -> Option<usize> {
    if block_index + 1 < rp.rows[row_id].blocks.len() {
        return Some(rp.rows[row_id].blocks[block_index + 1]);
    }
    if next_row_index < rows.len() && !rp.rows[rows[next_row_index]].blocks.is_empty() {
        return Some(rp.rows[rows[next_row_index]].blocks[0]);
    }
    None
}

fn node_in_new_row(rp: &RP, block_id: usize) -> bool {
    rp.blocks[block_id]
        .children
        .first()
        .map(|&n| rp.in_new_row[n])
        .unwrap_or(false)
}

fn use_row_height(rp: &mut RP, row_id: usize, value: usize) -> bool {
    let stack = rp.blocks[value].stack;
    if stack == usize::MAX {
        return false;
    }
    let old = rp.stacks[stack].width;
    if rp.blocks[value].height < rp.rows[row_id].height {
        let target = rp.stack_width_for_height(stack, rp.rows[row_id].height);
        if rp.stacks[stack].width > target {
            rp.stack_place_in(stack, target);
            return old != rp.stacks[stack].width;
        }
    }
    false
}

fn absorb(rp: &mut RP, row_id: usize, value: usize, next: usize, width: f64, spacing: f64) -> bool {
    let mut changed = false;
    while !rp.blocks[next].children.is_empty() {
        let id = rp.blocks[next].children[0];
        if rp.in_new_row[id] {
            break;
        }
        if !block_place_rect_in_block(rp, row_id, value, id, width, spacing) {
            break;
        }
        changed = true;
        rp.block_remove(next, id);
    }
    if rp.blocks[next].children.is_empty() {
        let parent = rp.blocks[next].parent;
        rp.row_remove(parent, next);
    }
    if changed {
        let stack = rp.blocks[value].stack;
        if stack != usize::MAX {
            rp.stack_update(stack);
        }
    }
    changed
}

fn remove_empty_row_at(rows: &mut Vec<usize>, rp: &RP, next_row_index: usize) {
    if next_row_index < rows.len() && rp.rows[rows[next_row_index]].blocks.is_empty() {
        rows.remove(next_row_index);
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "port of reference algorithm passes geometry/state parameters together"
)]
fn place_below(
    rp: &mut RP,
    rows: &mut Vec<usize>,
    row_id: usize,
    value: usize,
    next: usize,
    from_next: bool,
    width: f64,
    next_row_index: usize,
    spacing: f64,
) -> bool {
    let remaining = width - rp.blocks[value].x;
    let current_min_height =
        rp.blocks[value].y - rp.rows[row_id].y + rp.block_height_for_width(value, remaining);
    if rp.blocks[next].min_width + spacing > remaining {
        return false;
    }
    let next_min_height = rp.block_height_for_width(next, remaining);
    if current_min_height + spacing + next_min_height > rp.rows[row_id].height {
        return false;
    }
    rp.block_place_in(value, remaining);
    rp.blocks[value].fixed = true;
    rp.block_place_in(next, remaining);
    let nx = rp.blocks[value].x;
    let ny = rp.blocks[value].y + rp.blocks[value].height + spacing;
    rp.block_set_location(next, nx, ny);
    rp.blocks[next].position_fixed = true;
    let stack = rp.blocks[value].stack;
    if stack != usize::MAX {
        rp.stack_add(stack, next);
    }
    if from_next {
        let old_parent = rp.blocks[next].parent;
        rp.row_add(row_id, next);
        rp.blocks[next].parent = row_id;
        if next_row_index < rows.len() {
            rp.row_remove(old_parent, next);
            remove_empty_row_at(rows, rp, next_row_index);
        }
    }
    true
}

#[allow(
    clippy::too_many_arguments,
    reason = "port of reference algorithm passes geometry/state parameters together"
)]
fn place_beside(
    rp: &mut RP,
    rows: &mut Vec<usize>,
    row_id: usize,
    value: usize,
    next: usize,
    width: f64,
    next_row_index: usize,
    spacing: f64,
    row_height_reevaluation: bool,
) -> bool {
    let stack = rp.blocks[value].stack;
    if stack == usize::MAX {
        return false;
    }
    let current_min_width = rp.stack_width_for_height(
        stack,
        rp.rows[row_id].y + rp.rows[row_id].height - rp.stacks[stack].y,
    );
    let should_reevaluate =
        rp.blocks[next].min_height > rp.rows[row_id].height && row_height_reevaluation;
    let mut target_next = width - (rp.stacks[stack].x + current_min_width - spacing);
    let next_height = rp.block_height_for_width(next, target_next);
    if should_reevaluate && next_height > rp.blocks[next].min_height {
        return false;
    }
    if should_reevaluate {
        let mut potential_width = 0.0;
        for &s in &rp.rows[row_id].stacks.clone() {
            potential_width += rp.stack_width_for_height(s, rp.blocks[next].min_height) + spacing;
        }
        target_next = width - potential_width;
    }
    if target_next < rp.blocks[next].min_width {
        return false;
    }
    let last_row_optimization =
        next_row_index == rows.len() - 1 && target_next >= rp.rows[rows[next_row_index]].width;
    if !should_reevaluate && next_height > rp.rows[row_id].height && !last_row_optimization {
        return false;
    }
    if last_row_optimization && next_height > rp.rows[row_id].height {
        rp.blocks[value].height = next_height;
        let w = rp.block_width_for_height(value, next_height);
        rp.block_place_in(value, w);
    } else {
        rp.stack_place_in(stack, current_min_width);
        rp.blocks[value].fixed = true;
    }
    let target_next_width = width - (rp.blocks[value].x + rp.blocks[value].width);
    rp.block_place_in(next, target_next_width);
    let stack_x = rp.stacks[stack].x;
    let stack_width = rp.stacks[stack].width;
    let row_y = rp.rows[row_id].y;
    rp.block_set_location(next, stack_x + stack_width, row_y);
    let old_parent = rp.blocks[next].parent;
    rp.row_add(row_id, next);
    rp.blocks[next].parent = row_id;
    if next_row_index < rows.len() {
        rp.row_remove(old_parent, next);
        remove_empty_row_at(rows, rp, next_row_index);
    }
    true
}

fn compact_row_range(
    rp: &mut RP,
    rows: &mut Vec<usize>,
    row_index: usize,
    width: f64,
    spacing: f64,
    row_height_reevaluation: bool,
) -> (bool, bool) {
    let mut changed = false;
    let mut compact_again = false;
    let next_row_index = row_index + 1;
    let row_id = rows[row_index];
    let mut current_stack = usize::MAX;
    let mut idx: isize = 0;
    while (idx as usize) < rp.rows[row_id].blocks.len() || idx < 0 {
        let bi = idx as usize;
        if bi >= rp.rows[row_id].blocks.len() {
            break;
        }
        let value = rp.rows[row_id].blocks[bi];
        if rp.blocks[value].fixed {
            idx += 1;
            continue;
        }
        if rp.blocks[value].children.is_empty() {
            rp.row_remove(row_id, value);
            changed = true;
            // blockIndex--; continue (loop increments -> same idx)
            continue;
        }
        if !rp.blocks[value].position_fixed {
            if current_stack != usize::MAX {
                rp.stack_update(current_stack);
            }
            let x = if current_stack != usize::MAX {
                rp.stacks[current_stack].x + rp.stacks[current_stack].width + spacing
            } else {
                0.0
            };
            current_stack = rp.new_stack(x, rp.rows[row_id].y, spacing);
            let sx = rp.stacks[current_stack].x + rp.stacks[current_stack].width;
            let sy = rp.rows[row_id].y;
            rp.block_set_location(value, sx, sy);
            rp.rows[row_id].stacks.push(current_stack);
            rp.stack_add(current_stack, value);
            rp.blocks[value].position_fixed = true;
        }
        let next = next_block(rp, rows, row_id, bi, next_row_index);
        let from_next = next.map(|n| rp.blocks[n].parent != row_id).unwrap_or(false);
        if let Some(next_id) = next {
            if !rp.blocks[next_id].children.is_empty() && !node_in_new_row(rp, next_id) {
                let remaining = width - rp.blocks[value].x;
                rp.block_place_in(value, remaining);
                let stack = rp.blocks[value].stack;
                if stack != usize::MAX {
                    rp.stack_update(stack);
                }
                let absorbed = absorb(rp, row_id, value, next_id, width, spacing);
                changed = absorbed || changed;
            } else {
                rp.row_remove(row_id, next_id);
                break;
            }
            if rp.blocks[next_id].children.is_empty() {
                if next_row_index < rows.len() {
                    let nr = rows[next_row_index];
                    rp.row_remove(nr, next_id);
                }
                while next_row_index < rows.len() {
                    let ri = rows[next_row_index];
                    if rp.rows[ri].blocks.is_empty() {
                        rows.remove(next_row_index);
                    } else {
                        break;
                    }
                }
                // next = nil; blockIndex--; continue
                continue;
            }
            if !node_in_new_row(rp, next_id)
                && place_below(
                    rp,
                    rows,
                    row_id,
                    value,
                    next_id,
                    from_next,
                    width,
                    next_row_index,
                    spacing,
                )
            {
                changed = true;
                idx += 1;
                continue;
            }
            if from_next {
                let old_height = rp.rows[row_id].height;
                let next_min_height = rp.blocks[next_id].min_height;
                if !node_in_new_row(rp, next_id)
                    && place_beside(
                        rp,
                        rows,
                        row_id,
                        value,
                        next_id,
                        width,
                        next_row_index,
                        spacing,
                        row_height_reevaluation,
                    )
                {
                    changed = true;
                    if old_height < next_min_height {
                        compact_again = true;
                        rp.blocks[next_id].parent = row_id;
                        break;
                    }
                    idx += 1;
                    continue;
                }
                if use_row_height(rp, row_id, value) {
                    rp.blocks[value].fixed = true;
                    changed = true;
                    idx += 1;
                    continue;
                }
            } else if use_row_height(rp, row_id, value) {
                rp.blocks[value].fixed = true;
                changed = true;
                idx += 1;
                continue;
            }
            if changed {
                idx += 1;
                continue;
            }
        }
        if use_row_height(rp, row_id, value) {
            rp.blocks[value].fixed = true;
            changed = true;
            if let Some(n) = next {
                if n < rp.blocks.len() {
                    rp.blocks[n].position_fixed = false;
                }
            }
        } else {
            let stack = rp.blocks[value].stack;
            if stack != usize::MAX {
                rp.stack_update(stack);
            }
        }
        idx += 1;
    }
    (changed, compact_again)
}

struct Changes {
    min_increase: f64,
    max_increase: f64,
    min_decrease: f64,
    max_decrease: f64,
}

fn compact_once(
    rp: &mut RP,
    order: &[usize],
    target_width: f64,
    minimum: V2,
    padding: Spacing,
    spacing: f64,
    dar: f64,
    row_height_reevaluation: bool,
) -> (Drawing, Vec<usize>, Changes) {
    reset_coordinates(rp, order);
    let mut rows = initial_placement(rp, order, target_width, spacing, row_height_reevaluation);
    let mut changes = Changes {
        min_increase: f64::INFINITY,
        max_increase: 0.0,
        min_decrease: f64::INFINITY,
        max_decrease: 0.0,
    };
    let mut index: isize = 0;
    while index >= 0 && (index as usize) < rows.len() {
        let i = index as usize;
        let row_id = rows[i];
        if i > 0 {
            let prev = rows[i - 1];
            let ny = rp.rows[prev].y + rp.rows[prev].height + spacing;
            rp.row_set_y(row_id, ny);
        }
        let (_, repeat) = compact_row_range(
            rp,
            &mut rows,
            i,
            target_width,
            spacing,
            row_height_reevaluation,
        );
        if repeat {
            let blocks = rp.rows[row_id].blocks.clone();
            for value in blocks {
                rp.blocks[value].fixed = false;
                rp.blocks[value].position_fixed = false;
                rp.block_adjust_remove(value);
            }
            rp.rows[row_id].stacks.clear();
            rp.rows[row_id].width = target_width;
            index -= 1;
            continue;
        }
        adjust_row(rp, row_id, spacing);
        if i + 1 < rows.len() {
            let next_row = rows[i + 1];
            let next0 = rp.rows[next_row].blocks[0];
            let increase = rp.rows[row_id].width + spacing + rp.blocks[next0].width - target_width;
            changes.max_increase = increase.max(changes.max_decrease);
            changes.min_increase = increase.min(changes.min_decrease);
            if !rp.rows[row_id].stacks.is_empty() {
                let last_stack = *rp.rows[row_id].stacks.last().unwrap();
                let mut decrease = rp.stacks[last_stack].width;
                if rp.rows[row_id].stacks.len() > 1 {
                    decrease += spacing;
                }
                changes.max_decrease = changes.max_decrease.max(decrease);
                changes.min_decrease = changes.max_decrease.min(decrease);
            }
        }
        index += 1;
    }
    if rows.len() == 1 && !rp.rows[rows[0]].stacks.is_empty() {
        let last_stack = *rp.rows[rows[0]].stacks.last().unwrap();
        if !rp.stacks[last_stack].blocks.is_empty() {
            let last_block = *rp.stacks[last_stack].blocks.last().unwrap();
            let block_rows = rp.blocks[last_block].rows.clone();
            for block_row in block_rows {
                let decrease = rp.blocks[last_block].width - block_row.width;
                changes.max_decrease = changes.max_decrease.max(decrease);
                changes.min_decrease = changes.min_decrease.min(decrease);
                let increase = block_row.width + spacing;
                changes.max_increase = changes.max_increase.max(increase);
                changes.min_increase = changes.min_increase.min(increase);
            }
        }
    }
    let size = rows_dimensions(rp, &rows, spacing);
    let width = size.x.max(minimum.x - padding.horizontal());
    let height = size.y.max(minimum.y - padding.vertical());
    let mut drawing = Drawing::new(dar, width, height, Placement::WholeDrawing, 0.0, 0.0);
    drawing.additional_height = height - size.y;
    (drawing, rows, changes)
}

fn compact_placement(
    rp: &mut RP,
    order: &[usize],
    target_width: f64,
    minimum: V2,
    padding: Spacing,
    spacing: f64,
    dar: f64,
    row_height_reevaluation: bool,
    iterations: i64,
) -> (Drawing, Vec<usize>) {
    let (mut drawing, mut rows, mut changes) = compact_once(
        rp,
        order,
        target_width,
        minimum,
        padding,
        spacing,
        dar,
        row_height_reevaluation,
    );
    let mut iters = iterations;
    while iters > 1 {
        let positions: Vec<(f64, f64, f64, f64)> = order
            .iter()
            .map(|&id| (rp.x[id], rp.y[id], rp.w[id], rp.h[id]))
            .collect();
        let mut candidate_width = target_width;
        let ratio = (drawing.width + padding.horizontal()) / (drawing.height + padding.vertical());
        if order.len() > 1 && !changes.min_increase.is_infinite() && ratio < dar {
            candidate_width = target_width + changes.min_increase;
        } else if order.len() > 1 && !changes.min_decrease.is_infinite() && ratio > dar {
            candidate_width = minimum.x.max(target_width - changes.min_decrease);
        }
        let (candidate, candidate_rows, candidate_changes) = compact_once(
            rp,
            order,
            candidate_width,
            minimum,
            padding,
            spacing,
            dar,
            row_height_reevaluation,
        );
        if candidate.scale >= drawing.scale && !candidate.scale.is_nan() {
            drawing = candidate;
            rows = candidate_rows;
            changes = candidate_changes;
        } else {
            for (i, &id) in order.iter().enumerate() {
                let (x, y, w, h) = positions[i];
                rp.x[id] = x;
                rp.y[id] = y;
                rp.w[id] = w;
                rp.h[id] = h;
            }
        }
        iters -= 1;
    }
    (drawing, rows)
}

fn expand_rows(rp: &mut RP, rows: &[usize], width: f64, additional_height: f64) {
    if rows.is_empty() {
        return;
    }
    let per_row = additional_height / rows.len() as f64;
    for (index, &rid) in rows.iter().enumerate() {
        let ny = rp.rows[rid].y + per_row * index as f64;
        rp.row_set_y(rid, ny);
        rp.row_expand(rid, width, per_row);
    }
}

// ----------------------------- width approximation ----------------------

fn shifted_y(rp: &RP, x: f64, placed: &[usize], last: usize, spacing: f64) -> f64 {
    let mut found = false;
    let mut closest_bottom = 0.0;
    let last_y = rp.y[last];
    for &id in placed {
        let bottom = rp.y[id] + rp.h[id];
        if x < rp.x[id] + rp.w[id] + spacing {
            if !found || last_y - bottom < last_y - closest_bottom {
                closest_bottom = bottom;
                found = true;
            }
        }
    }
    if !found {
        0.0
    } else {
        closest_bottom + spacing
    }
}

fn shifted_x(rp: &RP, y: f64, placed: &[usize], last: usize, spacing: f64) -> f64 {
    let mut found = false;
    let mut closest_right = 0.0;
    let last_x = rp.x[last];
    for &id in placed {
        let right = rp.x[id] + rp.w[id];
        if y < rp.y[id] + rp.h[id] + spacing {
            if !found || last_x - right < last_x - closest_right {
                closest_right = right;
                found = true;
            }
        }
    }
    if !found { 0.0 } else { closest_right + spacing }
}

#[allow(
    clippy::too_many_arguments,
    reason = "port of the ELK rectpacking reference algorithm passes geometry/state together"
)]
fn candidate(
    rp: &RP,
    id: usize,
    last: usize,
    drawing: &Drawing,
    placed: &[usize],
    spacing: f64,
    shift: bool,
    option: Placement,
) -> Drawing {
    let mut x = 0.0;
    let mut y = 0.0;
    let mut width = drawing.width;
    let mut height = drawing.height;
    match option {
        Placement::LastRight => {
            x = rp.x[last] + rp.w[last] + spacing;
            y = rp.y[last];
            if shift {
                y = shifted_y(rp, x, placed, last, spacing);
            }
            width = width.max(x + rp.w[id]);
            height = height.max(y + rp.h[id]);
        }
        Placement::LastBelow => {
            y = rp.y[last] + rp.h[last] + spacing;
            x = rp.x[last];
            if shift {
                x = shifted_x(rp, y, placed, last, spacing);
            }
            width = width.max(x + rp.w[id]);
            height = height.max(y + rp.h[id]);
        }
        Placement::WholeRight => {
            x = drawing.width + spacing;
            width = drawing.width + spacing + rp.w[id];
            height = drawing.height.max(rp.h[id]);
        }
        Placement::WholeBelow => {
            y = drawing.height + spacing;
            width = drawing.width.max(rp.w[id]);
            height = drawing.height + spacing + rp.h[id];
        }
        Placement::WholeDrawing => {}
    }
    Drawing::new(drawing.dar, width, height, option, x, y)
}

fn best_candidate(
    rp: &mut RP,
    candidates: Vec<Drawing>,
    id: usize,
    last: usize,
    padding: Spacing,
    goal: &str,
) -> Drawing {
    let mut cands = candidates;
    let scale = |values: Vec<Drawing>| -> Vec<Drawing> {
        let mut best = f64::NEG_INFINITY;
        for v in &values {
            best = best.max(
                (v.dar / (v.width + padding.horizontal()))
                    .min(1.0 / (v.height + padding.vertical())),
            );
        }
        values
            .into_iter()
            .filter(|v| {
                (v.dar / (v.width + padding.horizontal()))
                    .min(1.0 / (v.height + padding.vertical()))
                    == best
            })
            .collect()
    };
    let area = |values: Vec<Drawing>| -> Vec<Drawing> {
        let mut best = f64::INFINITY;
        for v in &values {
            best = best.min((v.width + padding.horizontal()) * (v.height + padding.vertical()));
        }
        values
            .into_iter()
            .filter(|v| (v.width + padding.horizontal()) * (v.height + padding.vertical()) == best)
            .collect()
    };
    let aspect = |values: Vec<Drawing>| -> Vec<Drawing> {
        let mut best = f64::INFINITY;
        for v in &values {
            best = best.min(
                ((v.width + padding.horizontal()) / (v.height + padding.vertical()) - v.dar).abs(),
            );
        }
        values
            .into_iter()
            .filter(|v| {
                ((v.width + padding.horizontal()) / (v.height + padding.vertical()) - v.dar).abs()
                    == best
            })
            .collect()
    };
    #[derive(Clone, Copy)]
    enum Filter {
        Scale,
        Area,
        Aspect,
    }
    let filters: Vec<Filter> = match goal {
        "ASPECT_RATIO_DRIVEN" => vec![Filter::Aspect, Filter::Area, Filter::Scale],
        "AREA_DRIVEN" => vec![Filter::Area, Filter::Scale, Filter::Aspect],
        _ => vec![Filter::Scale, Filter::Area, Filter::Aspect],
    };
    for filter in filters {
        if cands.len() > 1 {
            cands = match filter {
                Filter::Scale => scale(cands),
                Filter::Area => area(cands),
                Filter::Aspect => aspect(cands),
            };
        }
    }
    if cands.len() == 1 {
        return cands[0];
    }
    if cands.len() != 2 {
        return cands[0];
    }
    let a = cands[0];
    let b = cands[1];
    let a_below = a.option == Placement::LastBelow || a.option == Placement::WholeBelow;
    let b_below = b.option == Placement::LastBelow || b.option == Placement::WholeBelow;
    let a_right = a.option == Placement::LastRight || a.option == Placement::WholeRight;
    let b_right = b.option == Placement::LastRight || b.option == Placement::WholeRight;
    if a_below && b_below {
        return if a.option == Placement::WholeBelow {
            a
        } else {
            b
        };
    }
    if a_right && b_right {
        return if a.option == Placement::WholeRight {
            a
        } else {
            b
        };
    }
    if (a.option == Placement::LastRight || a.option == Placement::LastBelow)
        && (b.option == Placement::LastRight || b.option == Placement::LastBelow)
    {
        let (right, below) = if b.option == Placement::LastRight {
            (b, a)
        } else {
            (a, b)
        };
        let prev_x = rp.x[last];
        let prev_y = rp.y[last];
        let prev_w = rp.w[last];
        let prev_h = rp.h[last];
        let right_height =
            (prev_y + prev_h).max(right.next_y + rp.h[id]) - prev_y.min(right.next_y);
        let right_area = (right.next_x + rp.w[id] - prev_x) * right_height;
        let below_width = (prev_x + prev_w).max(below.next_x + rp.w[id]) - prev_x.min(below.next_x);
        let below_area = below_width * (below.next_y + rp.h[id] - prev_y);
        if right_area <= below_area {
            return right;
        }
        return below;
    }
    a
}

fn approximate(
    rp: &mut RP,
    order: &[usize],
    spacing: f64,
    padding: Spacing,
    dar: f64,
    goal: &str,
    shift: bool,
) -> Drawing {
    let first = order[0];
    rp.x[first] = 0.0;
    rp.y[first] = 0.0;
    let mut placed = vec![first];
    let mut last = first;
    let mut current = Drawing::new(
        dar,
        rp.w[first],
        rp.h[first],
        Placement::WholeDrawing,
        0.0,
        0.0,
    );
    for &id in &order[1..] {
        let candidates = vec![
            candidate(
                rp,
                id,
                last,
                &current,
                &placed,
                spacing,
                shift,
                Placement::LastRight,
            ),
            candidate(
                rp,
                id,
                last,
                &current,
                &placed,
                spacing,
                shift,
                Placement::LastBelow,
            ),
            candidate(
                rp,
                id,
                last,
                &current,
                &placed,
                spacing,
                shift,
                Placement::WholeRight,
            ),
            candidate(
                rp,
                id,
                last,
                &current,
                &placed,
                spacing,
                shift,
                Placement::WholeBelow,
            ),
        ];
        let mut best = best_candidate(rp, candidates, id, last, padding, goal);
        rp.x[id] = best.next_x;
        rp.y[id] = best.next_y;
        best.option = Placement::WholeDrawing;
        current = best;
        last = id;
        placed.push(id);
    }
    current
}

pub(crate) fn rectpack_solve(
    g: &Graph,
    nlist: &[usize],
    w: &[f64],
    h: &[f64],
    pos: &mut [V2],
) -> Result<(), LayoutFailure> {
    let padding = padding(g, 15.0, ANCHOR)?;
    let spacing = opt_f64_min(g, "elk.spacing.nodeNode", 15.0, 0.0, ANCHOR)?;
    let aspect = if elk_common::graph_str(g, "elk.aspectRatio").is_some() {
        let v = opt_f64(g, "elk.aspectRatio", 1.3, ANCHOR)?;
        if v <= 0.0 { 1.3 } else { v }
    } else {
        1.3
    };
    let interactive = opt_bool(g, "elk.interactive", false, ANCHOR)?;
    let _omit = opt_bool(g, "elk.omitNodeMicroLayout", false, ANCHOR)?;
    let goal = opt_enum(
        g,
        "elk.rectpacking.widthApproximation.optimizationGoal",
        "MAX_SCALE_DRIVEN",
        &["MAX_SCALE_DRIVEN", "ASPECT_RATIO_DRIVEN", "AREA_DRIVEN"],
        ANCHOR,
    )?;
    let last_place_shift = opt_bool(
        g,
        "elk.rectpacking.widthApproximation.lastPlaceShift",
        true,
        ANCHOR,
    )?;
    let width_strategy = opt_enum(
        g,
        "elk.rectpacking.widthApproximation.strategy",
        "GREEDY",
        &["GREEDY", "TARGET_WIDTH"],
        ANCHOR,
    )?;
    let packing_strategy = opt_enum(
        g,
        "elk.rectpacking.packing.strategy",
        "COMPACTION",
        &["COMPACTION", "SIMPLE", "NONE"],
        ANCHOR,
    )?;
    let row_height_reevaluation = opt_bool(
        g,
        "elk.rectpacking.packing.compaction.rowHeightReevaluation",
        false,
        ANCHOR,
    )?;
    let compaction_iterations = opt_i64_min(
        g,
        "elk.rectpacking.packing.compaction.iterations",
        1,
        0,
        ANCHOR,
    )?;
    let white_space = opt_enum(
        g,
        "elk.rectpacking.whiteSpaceElimination.strategy",
        "NONE",
        &["EQUAL_BETWEEN_STRUCTURES", "TO_ASPECT_RATIO", "NONE"],
        ANCHOR,
    )?;
    let try_box = opt_bool(g, "elk.rectpacking.trybox", false, ANCHOR)?;
    let order_by_size = opt_bool(g, "elk.rectpacking.orderBySize", false, ANCHOR)?;
    let target_width_opt =
        if elk_common::graph_str(g, "elk.rectpacking.widthApproximation.targetWidth").is_some() {
            Some(opt_f64(
                g,
                "elk.rectpacking.widthApproximation.targetWidth",
                -1.0,
                ANCHOR,
            )?)
        } else {
            None
        };
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    // trybox fallback to box
    let mut stackable = true;
    if try_box && n >= 3 {
        stackable = false;
        for i in 2..n {
            let fh = h[i - 2];
            let sh = h[i - 1];
            let th = h[i];
            if fh >= sh + th + spacing || th >= fh + sh + spacing {
                stackable = true;
                break;
            }
        }
    }
    if !stackable {
        let priorities: Vec<i64> = (0..n).map(|i| (n - i) as i64).collect();
        crate::layout::neato::elk_pack::box_layout_with_priorities(
            g,
            nlist,
            w,
            h,
            pos,
            Some(&priorities),
        )?;
        return Ok(());
    }
    let mut order: Vec<usize> = (0..n).collect();
    if order_by_size {
        order.sort_by(|&a, &b| h[b].partial_cmp(&h[a]).unwrap_or(Ordering::Equal));
    }
    let desired_pos: Vec<Option<i64>> = nlist
        .iter()
        .map(|&id| {
            g.node(id)
                .attrs
                .get("elk.rectpacking.desiredPosition")
                .and_then(|s| s.trim().parse::<i64>().ok())
        })
        .collect();
    if interactive {
        let mut result: Vec<usize> = Vec::new();
        let mut fixed: Vec<usize> = Vec::new();
        for &id in &order {
            if desired_pos[id].is_some() {
                fixed.push(id);
            } else {
                result.push(id);
            }
        }
        // Java comparator returns true on equality, giving reverse insertion
        // order for equal desired positions in the GWT implementation.
        fixed.sort_by(|&a, &b| {
            let pa = desired_pos[a].unwrap();
            let pb = desired_pos[b].unwrap();
            if pa == pb {
                Ordering::Greater
            } else {
                pa.cmp(&pb)
            }
        });
        for id in fixed {
            let p = desired_pos[id].unwrap();
            if p < 0 {
                return Err(fail(
                    ANCHOR,
                    format!("rectpacking desired position {p} is negative"),
                ));
            }
            let pos_idx = (p as usize).min(result.len());
            result.insert(pos_idx, id);
        }
        order = result;
    }
    let minimum = V2::default();
    let target_width = match width_strategy.as_str() {
        "TARGET_WIDTH" => {
            let Some(tw) = target_width_opt else {
                return Err(fail(
                    ANCHOR,
                    "rectpacking TARGET_WIDTH requires elk.rectpacking.widthApproximation.targetWidth",
                ));
            };
            tw
        }
        _ => {
            if order.is_empty() {
                0.0
            } else {
                let mut rp_probe = RP::new(w, h, vec![false; n], spacing);
                approximate(
                    &mut rp_probe,
                    &order,
                    spacing,
                    padding,
                    aspect,
                    &goal,
                    last_place_shift,
                )
                .width
            }
        }
    };
    let target_width = target_width.max(minimum.x);
    let in_new_row: Vec<bool> = (0..n)
        .map(|i| node_attr_bool(g, nlist[i], "elk.rectpacking.inNewRow", false))
        .collect();
    let mut rp = RP::new(w, h, in_new_row, spacing);
    let (mut drawing, rows) = match packing_strategy.as_str() {
        "COMPACTION" => compact_placement(
            &mut rp,
            &order,
            target_width,
            minimum,
            padding,
            spacing,
            aspect,
            row_height_reevaluation,
            compaction_iterations,
        ),
        "SIMPLE" => {
            reset_coordinates(&mut rp, &order);
            let rows = initial_placement(&mut rp, &order, target_width, spacing, false);
            for &rid in &rows {
                let blocks = rp.rows[rid].blocks.clone();
                for b in blocks {
                    let x = rp.blocks[b].x;
                    let y = rp.blocks[b].y;
                    let stack = rp.new_stack(x, y, spacing);
                    rp.stack_add(stack, b);
                    rp.rows[rid].stacks.push(stack);
                }
            }
            let size = rows_dimensions(&rp, &rows, spacing);
            (finish_packing(size, minimum, padding, aspect), rows)
        }
        "NONE" => {
            let size = rectangle_dimensions(&rp, &order);
            (finish_packing(size, minimum, padding, aspect), Vec::new())
        }
        _ => unreachable!(),
    };
    if white_space != "NONE" {
        if packing_strategy == "NONE" {
            return Err(fail(
                ANCHOR,
                "rectpacking whitespace elimination requires a packing strategy that produces rows",
            ));
        }
        if white_space == "TO_ASPECT_RATIO" {
            if drawing.width / drawing.height < aspect {
                drawing.width = drawing.height * aspect;
            } else {
                drawing.additional_height += drawing.width / aspect - drawing.height;
                drawing.height += drawing.additional_height;
            }
        } else if white_space != "EQUAL_BETWEEN_STRUCTURES" {
            return Err(fail(
                ANCHOR,
                format!("unsupported rectpacking whitespace elimination strategy '{white_space}'"),
            ));
        }
        expand_rows(&mut rp, &rows, drawing.width, drawing.additional_height);
    }
    // Content alignment (default V_TOP, H_LEFT => zero translation).
    let real = rectangle_dimensions(&rp, &order);
    let mut dx = 0.0;
    let mut dy = 0.0;
    let align = elk_common::graph_str(g, "elk.contentAlignment").unwrap_or("");
    if drawing.width > real.x {
        if align.contains("H_CENTER") {
            dx = (drawing.width - real.x) / 2.0;
        } else if align.contains("H_RIGHT") {
            dx = drawing.width - real.x;
        }
    }
    if drawing.height > real.y {
        if align.contains("V_CENTER") {
            dy = (drawing.height - real.y) / 2.0;
        } else if align.contains("V_BOTTOM") {
            dy = drawing.height - real.y;
        }
    }
    if dx != 0.0 || dy != 0.0 {
        for &id in &order {
            rp.x[id] += dx;
            rp.y[id] += dy;
        }
    }
    for &id in &order {
        rp.x[id] += padding.left;
        rp.y[id] += padding.top;
    }
    for &id in &order {
        pos[id] = V2::new(rp.x[id], rp.y[id]);
    }
    let _ = (pos, node_attr_i64, target_width_opt);
    Ok(())
}
