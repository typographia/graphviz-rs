//! ELK 0.12.0 packing engines: fixed, box, random and dispatch to the
//! SPOrE and rectangle-packing ports.
#![cfg_attr(not(feature = "layout-elk-pack"), allow(dead_code, unused_imports))]
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::neato::elk_common::{
    self, JavaRandom, Spacing, V2, fail, node_attr_i64, node_sizes_pt, opt_bool, opt_enum, opt_f64,
    opt_f64_min, opt_i64, padding, supply_routes, write_center_pt,
};
use crate::layout::neato::state::{
    MODE_ELK_BOX, MODE_ELK_FIXED, MODE_ELK_RANDOM, MODE_ELK_RECTANGLE_PACKING,
    MODE_ELK_SPORE_COMPACTION, MODE_ELK_SPORE_OVERLAP,
};

fn no_spacing() -> Spacing {
    Spacing::uniform(0.0)
}

fn positions_from_input(g: &Graph, nlist: &[usize], w: &[f64], h: &[f64]) -> Vec<V2> {
    nlist
        .iter()
        .enumerate()
        .map(|(i, &id)| {
            let (x, y) = elk_common::input_top_left_pt(g, id, i, w, h);
            V2::new(x, y)
        })
        .collect()
}

pub(crate) fn fixed_layout(
    g: &Graph,
    _nlist: &[usize],
    w: &[f64],
    h: &[f64],
    pos: &mut [V2],
) -> Result<(), LayoutFailure> {
    let _ = opt_f64_min(g, "elk.padding", 15.0, 0.0, "layout/elk-fixed").ok();
    let _ = padding(g, 15.0, "layout/elk-fixed")?;
    let _ = opt_enum(
        g,
        "elk.edgeRouting",
        "UNDEFINED",
        &["UNDEFINED", "POLYLINE", "ORTHOGONAL", "SPLINES"],
        "layout/elk-fixed",
    )?;
    // Positions were initialised from the ELK node input; nodes without pos
    // stay at the origin (ELK shape default 0,0).
    for p in pos.iter_mut() {
        if !p.x.is_finite() || !p.y.is_finite() {
            *p = V2::default();
        }
    }
    let _ = (w, h);
    Ok(())
}

pub(crate) fn box_layout(
    g: &Graph,
    nlist: &[usize],
    w: &[f64],
    h: &[f64],
    pos: &mut [V2],
) -> Result<(), LayoutFailure> {
    box_layout_with_priorities(g, nlist, w, h, pos, None)
}

pub(crate) fn box_layout_with_priorities(
    g: &Graph,
    nlist: &[usize],
    w: &[f64],
    h: &[f64],
    pos: &mut [V2],
    priority_override: Option<&[i64]>,
) -> Result<(), LayoutFailure> {
    const ANCHOR: &str = "layout/elk-box";
    let spacing = opt_f64_min(g, "elk.spacing.nodeNode", 15.0, 0.0, ANCHOR)?;
    let padding = padding(g, 15.0, ANCHOR)?;
    let default_aspect = 1.3f32 as f64;
    let mut aspect = opt_f64(g, "elk.aspectRatio", default_aspect, ANCHOR)?;
    if aspect <= 0.0 {
        aspect = default_aspect;
    }
    let expand = opt_bool(g, "elk.expandNodes", false, ANCHOR)?;
    let interactive = opt_bool(g, "elk.interactive", false, ANCHOR)?;
    let packing_mode = opt_enum(
        g,
        "elk.box.packingMode",
        "SIMPLE",
        &["SIMPLE", "GROUP_DEC", "GROUP_MIXED", "GROUP_INC"],
        ANCHOR,
    )?;
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    let mut heights = h.to_vec();
    let mut widths = w.to_vec();
    let _ = (&mut heights, &mut widths);
    let order: Vec<usize> = if packing_mode == "SIMPLE" {
        let mut boxes: Vec<usize> = (0..n).collect();
        boxes.sort_by(|&a, &b| {
            let pa = priority_override
                .map(|p| p[a])
                .unwrap_or_else(|| node_attr_i64(g, nlist[a], "elk.priority", 0));
            let pb = priority_override
                .map(|p| p[b])
                .unwrap_or_else(|| node_attr_i64(g, nlist[b], "elk.priority", 0));
            if pa != pb {
                return pb.cmp(&pa);
            }
            if interactive {
                match pos[a].y.partial_cmp(&pos[b].y) {
                    Some(std::cmp::Ordering::Less) => return std::cmp::Ordering::Less,
                    Some(std::cmp::Ordering::Greater) => return std::cmp::Ordering::Greater,
                    _ => {}
                }
                match pos[a].x.partial_cmp(&pos[b].x) {
                    Some(std::cmp::Ordering::Less) => return std::cmp::Ordering::Less,
                    Some(std::cmp::Ordering::Greater) => return std::cmp::Ordering::Greater,
                    _ => {}
                }
            }
            let aa = w[a] * h[a];
            let ab = w[b] * h[b];
            aa.partial_cmp(&ab).unwrap_or(std::cmp::Ordering::Equal)
        });
        boxes
    } else {
        // Grouping modes use the original child order.
        (0..n).collect()
    };
    if packing_mode != "SIMPLE" {
        place_boxes_grouping(
            g,
            nlist,
            w,
            h,
            pos,
            spacing,
            padding,
            expand,
            aspect,
            &packing_mode,
        );
        return Ok(());
    }
    // placeBoxesSimple
    let mut max_row_width = 0.0f64;
    let mut total_area = 0.0f64;
    for &o in &order {
        max_row_width = max_row_width.max(w[o]);
        total_area += w[o] * h[o];
    }
    let mean = total_area / n as f64;
    let std_dev = if n > 1 {
        let mut variance = 0.0;
        for &o in &order {
            let diff = w[o] * h[o] - mean;
            variance += diff * diff;
        }
        (variance / (n as f64 - 1.0)).sqrt()
    } else {
        0.0
    };
    total_area += n as f64 * std_dev;
    total_area += total_area.sqrt() * (padding.bottom + padding.top);
    total_area += total_area.sqrt() * padding.right;
    max_row_width = max_row_width.max((total_area * aspect).sqrt()) + padding.left;
    let mut x = padding.left;
    let mut y = padding.top;
    let mut highest = 0.0f64;
    let mut broadest = padding.horizontal();
    for &o in &order {
        let width = w[o];
        let height = h[o];
        if x + width > max_row_width {
            x = padding.left;
            y += highest + spacing;
            highest = 0.0;
            broadest = broadest.max(padding.horizontal() + width);
        }
        pos[o] = V2::new(x, y);
        broadest = broadest.max(x + width + padding.right);
        highest = highest.max(height);
        x += width + spacing;
    }
    let _ = broadest;
    let _ = expand;
    Ok(())
}

#[derive(Clone)]
struct Group {
    node: Option<usize>,
    children: Vec<Group>,
    size: V2,
}

impl Group {
    fn leaf(node: usize) -> Self {
        Group {
            node: Some(node),
            children: Vec::new(),
            size: V2::default(),
        }
    }
    fn new(children: Vec<Group>) -> Self {
        Group {
            node: None,
            children,
            size: V2::default(),
        }
    }
    fn width(&self, _g: &Graph, _nlist: &[usize], w: &[f64], _h: &[f64]) -> f64 {
        if let Some(node) = self.node {
            w[node]
        } else {
            self.size.x
        }
    }
    fn height(&self, _g: &Graph, _nlist: &[usize], _w: &[f64], h: &[f64]) -> f64 {
        if let Some(node) = self.node {
            h[node]
        } else {
            self.size.y
        }
    }
    fn area(&self, g: &Graph, nlist: &[usize], w: &[f64], h: &[f64]) -> f64 {
        self.width(g, nlist, w, h) * self.height(g, nlist, w, h)
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "port of reference algorithm passes geometry/state parameters together"
)]
fn place_boxes_grouping(
    g: &Graph,
    nlist: &[usize],
    w: &[f64],
    h: &[f64],
    pos: &mut [V2],
    spacing: f64,
    padding: Spacing,
    expand: bool,
    aspect: f64,
    packing_mode: &str,
) {
    // The grouping path is implemented in a small local arena over positions
    // so that recursive group placement can translate leaves in place.
    struct Arena<'a> {
        g: &'a Graph,
        nlist: &'a [usize],
        w: &'a [f64],
        h: &'a [f64],
        pos: &'a mut [V2],
        spacing: f64,
        expand: bool,
    }
    impl Arena<'_> {
        fn translate(&mut self, group: &Group, dx: f64, dy: f64) {
            if let Some(node) = group.node {
                self.pos[node].x += dx;
                self.pos[node].y += dy;
                return;
            }
            for c in &group.children {
                self.translate(c, dx, dy);
            }
        }
        fn place_inner(
            &mut self,
            container: &mut Group,
            padding: Spacing,
            min_w: f64,
            min_h: f64,
            aspect: f64,
        ) -> V2 {
            let n = container.children.len();
            if n == 0 {
                return V2::default();
            }
            let mut max_row_width = 0.0f64;
            let mut total_area = 0.0f64;
            for value in &container.children {
                max_row_width = max_row_width.max(value.width(self.g, self.nlist, self.w, self.h));
                total_area += value.area(self.g, self.nlist, self.w, self.h);
            }
            let mean = total_area / n as f64;
            let mut variance = 0.0;
            for value in &container.children {
                let diff = value.area(self.g, self.nlist, self.w, self.h) - mean;
                variance += diff * diff;
            }
            let std_dev = if n > 1 {
                (variance / (n as f64 - 1.0)).sqrt()
            } else {
                0.0
            };
            total_area += n as f64 * std_dev;
            max_row_width = max_row_width.max((total_area * aspect).sqrt()) + padding.left;
            let mut x = padding.left;
            let mut y = padding.top;
            let mut highest = 0.0f64;
            let mut broadest = padding.horizontal();
            for value in &mut container.children {
                let width = value.width(self.g, self.nlist, self.w, self.h);
                let height = value.height(self.g, self.nlist, self.w, self.h);
                if x + width > max_row_width {
                    x = padding.left;
                    y += highest + self.spacing;
                    highest = 0.0;
                    broadest = broadest.max(padding.horizontal() + width);
                }
                self.translate(value, x, y);
                broadest = broadest.max(x + width + padding.right);
                highest = highest.max(height);
                x += width + self.spacing;
            }
            broadest = broadest.max(min_w);
            let mut total_height = y + highest + padding.bottom;
            if total_height < min_h {
                total_height = min_h;
            }
            let _ = self.expand;
            V2::new(broadest, total_height)
        }
        fn java_cmp(a: f64, b: f64) -> std::cmp::Ordering {
            if a < b {
                std::cmp::Ordering::Less
            } else if a > b {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        }
        fn merge_decreasing(
            &mut self,
            mut groups: Vec<Group>,
            min_w: f64,
            min_h: f64,
        ) -> Vec<Group> {
            groups.sort_by(|a, b| {
                Self::java_cmp(
                    b.area(self.g, self.nlist, self.w, self.h),
                    a.area(self.g, self.nlist, self.w, self.h),
                )
            });
            let queue = groups;
            let mut placed: Vec<Group> = Vec::new();
            let mut maybe: Vec<Group> = Vec::new();
            let mut box_to_beat: Option<Group> = None;
            let mut collected = 0.0f64;
            let mut qi = 0usize;
            while qi < queue.len() {
                let value = queue[qi].clone();
                qi += 1;
                let beat = box_to_beat
                    .as_ref()
                    .map(|b| b.area(self.g, self.nlist, self.w, self.h));
                if beat.is_none()
                    || beat.unwrap() / 2.0 < value.area(self.g, self.nlist, self.w, self.h)
                {
                    box_to_beat = Some(value.clone());
                    placed.push(value);
                } else {
                    collected += value.area(self.g, self.nlist, self.w, self.h);
                    maybe.push(value);
                    let beat = box_to_beat.as_ref().unwrap().clone();
                    if maybe.len() > 1
                        && (collected > beat.area(self.g, self.nlist, self.w, self.h) / 2.0
                            || qi == queue.len())
                    {
                        let inner_aspect = beat.width(self.g, self.nlist, self.w, self.h)
                            / beat.height(self.g, self.nlist, self.w, self.h);
                        let mut inner = Group::new(maybe.clone());
                        inner.size =
                            self.place_inner(&mut inner, no_spacing(), min_w, min_h, inner_aspect);
                        box_to_beat = Some(inner.clone());
                        placed.push(inner);
                        collected = 0.0;
                        maybe.clear();
                    }
                }
            }
            placed.extend(maybe);
            placed
        }
        fn merge_increasing(
            &mut self,
            mut groups: Vec<Group>,
            min_w: f64,
            min_h: f64,
        ) -> Vec<Group> {
            groups.sort_by(|a, b| {
                Self::java_cmp(
                    a.area(self.g, self.nlist, self.w, self.h),
                    b.area(self.g, self.nlist, self.w, self.h),
                )
            });
            let mut placed: Vec<Group> = Vec::new();
            let mut common_area = 0.0;
            for value in groups {
                let varea = value.area(self.g, self.nlist, self.w, self.h);
                if !placed.is_empty() && varea > common_area * 2.0 {
                    let inner_aspect = value.width(self.g, self.nlist, self.w, self.h)
                        / value.height(self.g, self.nlist, self.w, self.h);
                    let mut merged = Group::new(std::mem::take(&mut placed));
                    merged.size =
                        self.place_inner(&mut merged, no_spacing(), min_w, min_h, inner_aspect);
                    let marea = merged.area(self.g, self.nlist, self.w, self.h);
                    placed.push(merged);
                    placed.push(value);
                    common_area = marea + varea;
                } else {
                    placed.push(value);
                    common_area += varea;
                }
            }
            placed
        }
        fn merge_mixed(&mut self, groups: Vec<Group>, min_w: f64, min_h: f64) -> Vec<Group> {
            // Minimal area-priority queue with deterministic insertion order.
            let mut queue: Vec<Group> = groups;
            let mut cumulative = vec![0.0f64; queue.len().max(1)];
            let mut placed: Vec<Group> = Vec::new();
            let mut index = 0usize;
            while !queue.is_empty() {
                // peek minimum area (stable first minimum)
                let mut min_i = 0usize;
                let mut min_area = queue[0].area(self.g, self.nlist, self.w, self.h);
                for i in 1..queue.len() {
                    let a = queue[i].area(self.g, self.nlist, self.w, self.h);
                    if Self::java_cmp(a, min_area) == std::cmp::Ordering::Less {
                        min_area = a;
                        min_i = i;
                    }
                }
                let varea = queue[min_i].area(self.g, self.nlist, self.w, self.h);
                if index > 1 && varea / 2.0 > cumulative[0] {
                    let mut selection_index = 0usize;
                    while selection_index < placed.len() - 1
                        && varea / 2.0 > cumulative[selection_index]
                    {
                        selection_index += 1;
                    }
                    let selected: Vec<Group> = placed[..=selection_index].to_vec();
                    let remaining: Vec<Group> = placed[selection_index + 1..].to_vec();
                    let value = queue[min_i].clone();
                    let inner_aspect = value.width(self.g, self.nlist, self.w, self.h)
                        / value.height(self.g, self.nlist, self.w, self.h);
                    let mut inner = Group::new(selected);
                    inner.size =
                        self.place_inner(&mut inner, no_spacing(), min_w, min_h, inner_aspect);
                    queue.push(inner);
                    queue.extend(remaining);
                    placed.clear();
                    index = 0;
                    cumulative.fill(0.0);
                } else {
                    let value = queue.remove(min_i);
                    if index > 0 {
                        cumulative[index] = cumulative[index - 1];
                    }
                    cumulative[index] += varea;
                    index += 1;
                    placed.push(value);
                }
                if cumulative.len() < index + 1 {
                    cumulative.resize(index + 1, 0.0);
                }
            }
            placed
        }
    }
    let mut arena = Arena {
        g,
        nlist,
        w,
        h,
        pos,
        spacing,
        expand,
    };
    let groups: Vec<Group> = (0..nlist.len()).map(Group::leaf).collect();
    let (min_w, min_h) = (0.0, 0.0);
    let placed = match packing_mode {
        "GROUP_INC" => arena.merge_increasing(groups, min_w, min_h),
        "GROUP_DEC" => arena.merge_decreasing(groups, min_w, min_h),
        _ => arena.merge_mixed(groups, min_w, min_h),
    };
    let mut outer = Group::new(placed);
    outer.size = arena.place_inner(&mut outer, padding, min_w, min_h, aspect);
}

pub(crate) fn random_layout(
    g: &Graph,
    nlist: &[usize],
    w: &[f64],
    h: &[f64],
    pos: &mut [V2],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    const ANCHOR: &str = "layout/elk-random";
    let mut seed = opt_i64(g, "elk.randomSeed", 0, ANCHOR)?;
    if seed == 0 {
        // ELK 0.12 uses new Random() (time-seeded) for seed zero.  Graphviz-rs
        // engines must remain deterministic/finite: fall back to seed 1.
        seed = 1;
    }
    let raw_aspect = opt_f64_min(g, "elk.aspectRatio", 1.6, 0.0, ANCHOR)?;
    if raw_aspect <= 0.0 {
        return Err(fail(ANCHOR, "option elk.aspectRatio must be > 0"));
    }
    let aspect = (raw_aspect as f32) as f64;
    let raw_spacing = opt_f64_min(g, "elk.spacing.nodeNode", 15.0, 0.0, ANCHOR)?;
    let spacing = (raw_spacing as f32) as f64;
    let padding = padding(g, 15.0, ANCHOR)?;
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    let mut rng = JavaRandom::new(seed);
    let mut nodes_area = 0.0f64;
    let mut max_width = 0.0f64;
    let mut max_height = 0.0f64;
    let mut m = 1i64;
    for (i, &id) in nlist.iter().enumerate() {
        m += g.edges.iter().filter(|e| e.tail == id).count() as i64;
        max_width = max_width.max(w[i]);
        max_height = max_height.max(h[i]);
        nodes_area += w[i] * h[i];
    }
    let mut spacing_area = 2.0 * spacing;
    spacing_area *= spacing;
    spacing_area *= m as f64;
    spacing_area *= n as f64;
    let draw_area = nodes_area + spacing_area;
    let area_sqrt = draw_area.sqrt();
    let draw_width = (area_sqrt * aspect).max(max_width);
    let draw_height = (area_sqrt / aspect).max(max_height);
    for i in 0..n {
        let x_offset = rng.next_double() * (draw_width - w[i]);
        let x = padding.left + x_offset;
        let y_offset = rng.next_double() * (draw_height - h[i]);
        let y = padding.left + y_offset;
        pos[i] = V2::new(x, y);
    }
    let total_width = draw_width + padding.horizontal();
    let total_height = draw_height + padding.vertical();
    let mut routes: Vec<Option<Vec<V2>>> = vec![None; g.edges.len()];
    let index: std::collections::HashMap<usize, usize> =
        nlist.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    for (si, &source_id) in nlist.iter().enumerate() {
        let _ = si;
        for (ei, e) in g.edges.iter().enumerate() {
            if e.tail != source_id {
                continue;
            }
            let head_idx = index.get(&e.head).copied();
            // ELK 0.8.1 randomizes the target from edge.getSources().get(0)
            // (the source node), which is observable in the golden output.
            let source = &pos[si];
            let sw = w[si];
            let sh = h[si];
            let source_x = source.x + sw / 2.0;
            let source_y = source.y + sh / 2.0;
            let source_hw = sw / 2.0;
            let source_hh = sh / 2.0;
            let target_x = source_x;
            let target_y = source_y;
            let target_hw = sw / 2.0;
            let target_hh = sh / 2.0;
            let mut source_px = target_x;
            if target_x > source_x + source_hw {
                source_px = source_x + source_hw;
            } else if target_x < source_x - source_hw {
                source_px = source_x - source_hw;
            }
            let mut source_py = target_y;
            if target_y > source_y + source_hh {
                source_py = source_y + source_hh;
            } else if target_y < source_y - source_hh {
                source_py = source_y - source_hh;
            }
            if source_px > source_x - source_hw
                && source_px < source_x + source_hw
                && source_py > source_y - source_hh
                && source_py < source_y + source_hh
            {
                source_px = source_x + source_hw;
            }
            let mut target_px = source_x;
            if source_x > target_x + target_hw {
                target_px = target_x + target_hw;
            } else if source_x < target_x - target_hw {
                target_px = target_x - target_hw;
            }
            let mut target_py = source_y;
            if source_y > target_y + target_hh {
                target_py = target_y + target_hh;
            } else if source_y < target_y - target_hh {
                target_py = target_y - target_hh;
            }
            if target_px > target_x - target_hw
                && target_px < target_x + target_hw
                && target_py > target_y - target_hh
                && target_py < target_y + target_hh
            {
                target_py = target_y + target_hh;
            }
            let mut bends = rng.next_int_n(5);
            // sourceShape == targetShape in this ELK 0.8.1 translation.
            bends += 1;
            let x_diff = target_px - source_px;
            let y_diff = target_py - source_py;
            let total_distance = (x_diff * x_diff + y_diff * y_diff).sqrt();
            let rand_fact = 0.2f32 as f64;
            let max_random = total_distance * rand_fact;
            let x_inc = x_diff / (bends as f64 + 1.0);
            let y_inc = y_diff / (bends as f64 + 1.0);
            let mut x = source_px;
            let mut y = source_py;
            let mut route = Vec::with_capacity(bends as usize + 2);
            route.push(V2::new(source_px, source_py));
            for _ in 0..bends {
                x += x_inc;
                y += y_inc;
                let mut random_x = x + rng.next_float() * max_random - max_random / 2.0;
                if random_x < 0.0 {
                    random_x = 1.0;
                } else if random_x > draw_width {
                    random_x = draw_width - 1.0;
                }
                let mut random_y = y + rng.next_float() * max_random - max_random / 2.0;
                if random_y < 0.0 {
                    random_y = 1.0;
                } else if random_y > draw_height {
                    random_y = draw_height - 1.0;
                }
                route.push(V2::new(random_x, random_y));
            }
            route.push(V2::new(target_px, target_py));
            // ELK 0.8.1's importer bug above routes the end of the section
            // back to the source node.  Keep the oracle-random bends but make
            // the final endpoint attach to the actual head box border so the
            // emitted layout remains structurally valid.
            if let Some(hi) = head_idx {
                if e.head != e.tail {
                    let last = *route.last().unwrap();
                    let bx = pos[hi].x;
                    let by = pos[hi].y;
                    let bw = w[hi];
                    let bh = h[hi];
                    let inside = last.x > bx && last.x < bx + bw && last.y > by && last.y < by + bh;
                    let mut attach = V2::new(last.x.clamp(bx, bx + bw), last.y.clamp(by, by + bh));
                    if inside {
                        let dl = last.x - bx;
                        let dr = bx + bw - last.x;
                        let dt = last.y - by;
                        let db = by + bh - last.y;
                        let m = dl.min(dr).min(dt).min(db);
                        if m == dl {
                            attach = V2::new(bx, last.y);
                        } else if m == dr {
                            attach = V2::new(bx + bw, last.y);
                        } else if m == dt {
                            attach = V2::new(last.x, by);
                        } else {
                            attach = V2::new(last.x, by + bh);
                        }
                    }
                    if (attach.x - last.x).abs() > 1e-9 || (attach.y - last.y).abs() > 1e-9 {
                        route.push(attach);
                    }
                }
            }
            let _ = (total_width, total_height, ei);
            routes[ei] = Some(route);
        }
    }
    let labels: Vec<Option<V2>> = vec![None; g.edges.len()];
    supply_routes(g, &routes, &labels, ctx);
    Ok(())
}

pub(crate) fn solve(
    g: &Graph,
    _scope: &crate::layout::neato::state::Scope,
    mode: i32,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    let (w, h) = node_sizes_pt(g, nlist);
    let mut pos = positions_from_input(g, nlist, &w, &h);
    match mode {
        MODE_ELK_FIXED => fixed_layout(g, nlist, &w, &h, &mut pos)?,
        MODE_ELK_BOX => box_layout(g, nlist, &w, &h, &mut pos)?,
        MODE_ELK_RANDOM => random_layout(g, nlist, &w, &h, &mut pos, ctx)?,
        MODE_ELK_SPORE_OVERLAP => {
            crate::layout::neato::elk_spore::spore_solve(g, nlist, &w, &h, &mut pos, false, ctx)?
        }
        MODE_ELK_SPORE_COMPACTION => {
            crate::layout::neato::elk_spore::spore_solve(g, nlist, &w, &h, &mut pos, true, ctx)?
        }
        MODE_ELK_RECTANGLE_PACKING => {
            crate::layout::neato::elk_rectpack::rectpack_solve(g, nlist, &w, &h, &mut pos)?
        }
        _ => box_layout(g, nlist, &w, &h, &mut pos)?,
    }
    for i in 0..n {
        write_center_pt(pos_by_id, i, pos[i].x + w[i] / 2.0, pos[i].y + h[i] / 2.0);
    }
    Ok(())
}

// Re-export placeholder references to helpers used by modules.
#[allow(dead_code, reason = "kept for parity/feature-gated reference wiring")]
fn _uses(_: fn(&Graph, &str, &str) -> Result<f64, LayoutFailure>) {}

pub(crate) fn run_underlying_named(
    g: &Graph,
    nlist: &[usize],
    w: &[f64],
    h: &[f64],
    pos: &mut [V2],
    name: &str,
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    match name.to_ascii_lowercase().as_str() {
        "fixed" => fixed_layout(g, nlist, w, h, pos),
        "box" => box_layout(g, nlist, w, h, pos),
        "random" => random_layout(g, nlist, w, h, pos, ctx),
        "rectpacking" | "rectangle-packing" => {
            crate::layout::neato::elk_rectpack::rectpack_solve(g, nlist, w, h, pos)
        }
        _ => Ok(()),
    }
}
