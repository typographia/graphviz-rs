//! The block positioning (circpos.c, 426 lines): `doBlock`'s
//! children-first recursion (:395-421), `getRotation`'s arms with their
//! exact operand orders (:50-113), `applyDelta`'s per-node rotate-then-
//! translate (:118-143), `getInfo`/`setInfo`'s scale solve (:178-212),
//! `position`'s parents array and coalesce arm (:307-390) and
//! `positionChildren`'s angle walk (:214-297).
//!
//! Every operand order below is load-bearing (spec `GetRotationArms`,
//! `ApplyDeltaTransform`, `PositionScaleSolve`, `PositionChildrenWalk`):
//! * getRotation: ONE wrap-add per arm (`theta < 0` → `+= 2π` once;
//!   `theta > 2π` → `-= 2π` once); the coalesced arm's
//!   `theta + ((π/2 - phi) - asin((l/R) * cos(phi)))` left-assoc — the
//!   asin argument can leave [-1,1] for extreme geometry and yield NaN,
//!   transcribed arithmetic reproduces it for free.
//! * applyDelta: `cosR = cos(rotate)` recomputed PER NODE (bit-identical
//!   each time), `X = tmpX*cosR - tmpY*sinR`, `Y = tmpX*sinR + tmpY*cosR`,
//!   then `+ x/+ y`; the same transform recursed down the whole subtree.
//! * setInfo: `t /= ((2*delta)*p0->minRadius)*p1->minRadius` left-assoc;
//!   `t = fmax(t, 1)`; both scales fmax'd with it.
//! * positionChildren: the `min_dist += d / childCount` bump is a
//!   PARAMETER COPY — the caller's min_dist never sees it.
//! * position: the coalesce arm translates `-(maxRadius + min_dist/2)`,
//!   grows the radius, sets COALESCED; else `sn->radius =
//!   state.subtreeR`.  The return is `(firstAngle + lastAngle)/2.0 - π`.

use super::blockpath;
use super::blocktree::{Block, CircState};
use super::{CompView, Derived, PARENT_F};
use crate::layout::twopi::init::Tables;
use crate::layout::LayoutFailure;

/// `fmax` — f64::max is C's fmax for these finite operands.
#[inline]
fn fmax(a: f64, b: f64) -> f64 {
    a.max(b)
}

/// `posinfo_t` (circpos.c:167-175).  `scale` starts at C's calloc zero and
/// only grows through `setInfo`'s fmax (or the single-parent arm's 1.0) —
/// a parent that never meets either stays at scale 0, whose downstream
/// arithmetic the transcription reproduces verbatim.
#[derive(Clone)]
struct PosInfo {
    n: u32,
    theta: f64,
    min_radius: f64,
    max_radius: f64,
    diameter: f64,
    scale: f64,
    child_count: i32,
}

impl PosInfo {
    fn zeroed(n: u32, theta: f64) -> Self {
        PosInfo {
            n,
            theta,
            min_radius: 0.0,
            max_radius: 0.0,
            diameter: 0.0,
            scale: 0.0,
            child_count: 0,
        }
    }
}

/// `posstate` (circpos.c:157-165) — the children list rides as the block
/// id (`cp`) plus the caller's cloned order.
struct PosState {
    radius: f64,
    subtree_r: f64,
    node_angle: f64,
    first_angle: f64,
    last_angle: f64,
    /// `CHILD(sn)` — the node connected to the parent block.
    neighbor: Option<u32>,
}

/// `circPos` (circpos.c:423-426) — `doBlock(root, min_dist, state)`.
pub(crate) fn circ_pos(
    dg: &mut Derived,
    view: &CompView,
    blocks: &mut [Block],
    root_ix: u32,
    state: &mut CircState,
    rows: &Tables,
) -> Result<(), LayoutFailure> {
    do_block(dg, view, blocks, root_ix, state.min_dist, state, rows)
}

/// `doBlock` (circpos.c:395-421).
fn do_block(
    dg: &mut Derived,
    view: &CompView,
    blocks: &mut [Block],
    sn: u32,
    min_dist: f64,
    state: &mut CircState,
    rows: &Tables,
) -> Result<(), LayoutFailure> {
    // :398 — centerAngle = M_PI (the default when childCount == 0)
    let mut center_angle = std::f64::consts::PI;
    // :401-405 — the child subtrees FIRST (children-list order)
    let children = blocks[sn as usize].children.clone();
    let mut child_count = 0usize;
    for child in children {
        do_block(dg, view, blocks, child, min_dist, state, rows)?;
        child_count += 1;
    }
    // :408-410 — layout this block; the circle list IS the return
    let longest_path = blockpath::layout_block(dg, view, blocks, sn, min_dist, state, rows);
    blocks[sn as usize].circle_list = longest_path.clone();
    let length = longest_path.len();
    // :413-414 — attach children
    if child_count > 0 {
        center_angle = position(
            dg, blocks, sn, child_count, length, &longest_path, min_dist,
        );
    }
    // :416-420 — the single-node parent angle, ONE wrap-add
    if length == 1 && blk_parent(dg, blocks, sn).is_some() {
        blocks[sn as usize].parent_pos = center_angle;
        if blocks[sn as usize].parent_pos < 0.0 {
            blocks[sn as usize].parent_pos += 2.0 * std::f64::consts::PI;
        }
    }
    Ok(())
}

/// `BLK_PARENT(sn)` (block.h:51) — `CHILD(sn) ? PARENT(CHILD(sn)) : 0`:
/// `Some(_)` when the connection node has a dfs-tree parent.
fn blk_parent(dg: &Derived, blocks: &[Block], sn: u32) -> Option<u32> {
    blocks[sn as usize]
        .child
        .and_then(|c| dg.nodes[c as usize].parent)
}

/// `position` (circpos.c:307-390).
#[allow(clippy::too_many_lines)]
fn position(
    dg: &mut Derived,
    blocks: &mut [Block],
    sn: u32,
    child_count: usize,
    length: usize,
    nodepath: &[u32],
    min_dist: f64,
) -> f64 {
    // :315 — the calloc'd parents array (PosInfo::zeroed)
    let mut parents: Vec<PosInfo> = Vec::new();
    let mut max_radius = 0.0f64;
    // :321-327 — the state seed
    let mut st = PosState {
        radius: blocks[sn as usize].radius,
        subtree_r: blocks[sn as usize].radius,
        node_angle: 2.0 * std::f64::consts::PI / (length as f64),
        first_angle: -1.0,
        last_angle: -1.0,
        neighbor: blocks[sn as usize].child,
    };
    let cp: Vec<u32> = blocks[sn as usize].children.clone();
    // :329-341 — the circle walk collecting the ISPARENT nodes
    let mut counter = 0usize;
    for &n in nodepath {
        let theta = (counter as f64) * st.node_angle;
        counter += 1;
        if dg.nodes[n as usize].flags & PARENT_F != 0 {
            let mut pi = PosInfo::zeroed(n, theta);
            // :338 — maxRadius = getInfo(...) — the accumulated max
            max_radius = get_info(dg, blocks, &mut pi, &st, &cp, min_dist);
            parents.push(pi);
        }
    }
    let num_parents = parents.len();
    // :343-367 — the scale solve
    if num_parents == 1 {
        parents[0].scale = 1.0;
    } else if num_parents == 2 {
        // :345-352
        let mut delta = parents[1].theta - parents[0].theta;
        if delta > std::f64::consts::PI {
            delta = 2.0 * std::f64::consts::PI - delta;
        }
        let (a, b) = {
            let (l, r) = parents.split_at_mut(1);
            (&mut l[0], &mut r[0])
        };
        set_info(a, b, delta);
    } else if num_parents > 2 {
        // :353-367 — the CYCLIC pass: the last curr pairs with parents[0],
        // delta gains + 2*M_PI
        for i in 0..num_parents {
            let (curr, next, wrap) = if i + 1 == num_parents {
                (i, 0usize, true)
            } else {
                (i, i + 1, false)
            };
            let mut delta = parents[next].theta - parents[curr].theta;
            if wrap {
                delta += 2.0 * std::f64::consts::PI;
            }
            let (a, b) = if curr < next {
                let (l, r) = parents.split_at_mut(next);
                (&mut l[curr], &mut r[0])
            } else {
                let (l, r) = parents.split_at_mut(curr);
                (&mut l[next], &mut r[0])
            };
            set_info_pair(a, b, delta);
        }
    }
    // :369-371 — positionChildren per parent in parents order
    for i in 0..num_parents {
        let mut pi = parents[i].clone();
        position_children(dg, blocks, &mut pi, &mut st, &cp, length, min_dist);
        parents[i] = pi;
    }
    // :381-386 — the coalesce arm
    if child_count == 1 {
        // :382 — applyDelta(sn, -(maxRadius + min_dist / 2), 0, 0)
        apply_delta(
            dg,
            blocks,
            sn,
            -(max_radius + min_dist / 2.0),
            0.0,
            0.0,
        );
        let b = &mut blocks[sn as usize];
        // :383
        b.radius += min_dist / 2.0 + max_radius;
        // :384 — SET_COALESCED
        b.coalesced = true;
    } else {
        // :386
        blocks[sn as usize].radius = st.subtree_r;
    }
    // :388
    (st.first_angle + st.last_angle) / 2.0 - std::f64::consts::PI
}

/// `getInfo` (circpos.c:178-199) — the size info for the blocks attached
/// to `pi.n`; returns the max child radius.
fn get_info(
    dg: &Derived,
    blocks: &[Block],
    pi: &mut PosInfo,
    st: &PosState,
    cp: &[u32],
    min_dist: f64,
) -> f64 {
    // :181-183 — the accumulators start at zero
    let mut max_radius = 0.0f64;
    let mut diameter = 0.0f64;
    let mut child_count = 0i32;
    // :186-192 — per child in children order
    for &child in cp {
        // :187 — BLK_PARENT(child) == pi.n
        if blk_parent(dg, blocks, child) == Some(pi.n) {
            child_count += 1;
            max_radius = fmax(max_radius, blocks[child as usize].radius);
            // :190 — diameter += 2 * child->radius + min_dist (left-assoc
            // RHS: (2*radius) + min_dist)
            diameter += 2.0 * blocks[child as usize].radius + min_dist;
        }
    }
    // :194-197
    pi.diameter = diameter;
    pi.child_count = child_count;
    pi.min_radius = st.radius + min_dist + max_radius;
    pi.max_radius = max_radius;
    max_radius
}

/// `setInfo` (circpos.c:201-212).
fn set_info(p0: &mut PosInfo, p1: &mut PosInfo, delta: f64) {
    // :204
    let mut t = p0.diameter * p1.min_radius + p1.diameter * p0.min_radius;
    // :206 — left-assoc: t /= ((2*delta)*p0->minRadius)*p1->minRadius
    t /= ((2.0 * delta) * p0.min_radius) * p1.min_radius;
    // :208
    t = fmax(t, 1.0);
    // :210-211
    p0.scale = fmax(p0.scale, t);
    p1.scale = fmax(p1.scale, t);
}

/// [`set_info`] through the borrow checker's split form.
fn set_info_pair(a: &mut PosInfo, b: &mut PosInfo, delta: f64) {
    set_info(a, b, delta);
}

/// `positionChildren` (circpos.c:214-297).
#[allow(clippy::too_many_lines)]
fn position_children(
    dg: &mut Derived,
    blocks: &mut [Block],
    info: &mut PosInfo,
    st: &mut PosState,
    cp: &[u32],
    length: usize,
    min_dist: f64,
) {
    // :218-220 — midAngle = 0.0, cnt = 0, snRadius/firstAngle/lastAngle
    // seeded from the state
    let mut mid_angle = 0.0f64;
    let mut cnt = 0i32;
    let mut sn_radius = st.subtree_r;
    let mut first_angle = st.first_angle;
    let mut last_angle = st.last_angle;
    // :225
    let mut child_radius = info.scale * info.min_radius;
    let mut child_angle;
    // the PARAMETER-COPY min_dist (:232 — the caller never sees the bump)
    let mut min_dist = min_dist;
    if length == 1 {
        // :226-233
        child_angle = 0.0;
        let d = info.diameter / (2.0 * std::f64::consts::PI);
        child_radius = fmax(child_radius, d);
        let d = 2.0 * std::f64::consts::PI * child_radius - info.diameter;
        if d > 0.0 {
            min_dist += d / (info.child_count as f64);
        }
    } else {
        // :235
        child_angle = info.theta - info.diameter / (2.0 * child_radius);
    }
    // :237
    sn_radius = fmax(sn_radius, child_radius + info.max_radius);
    // :239
    let mindist_angle = min_dist / child_radius;
    // :241 — INTEGER division on the int childCount
    let mid_child = (info.child_count + 1) / 2;
    // :242-288 — per child in children order
    for &child in cp {
        // :243-244 — BLK_PARENT(child) != info.n → skip
        if blk_parent(dg, blocks, child) != Some(info.n) {
            continue;
        }
        // :245-246 — an empty circle_list skips
        if blocks[child as usize].circle_list.is_empty() {
            continue;
        }
        // :248
        let incident_angle = blocks[child as usize].radius / child_radius;
        if length == 1 {
            // :249-260
            if child_angle != 0.0 {
                if info.child_count == 2 {
                    child_angle = std::f64::consts::PI;
                } else {
                    child_angle += incident_angle;
                }
            }
            if first_angle < 0.0 {
                first_angle = child_angle;
            }
            last_angle = child_angle;
        } else {
            // :261-267
            if info.child_count == 1 {
                child_angle = info.theta;
            } else {
                child_angle += incident_angle + mindist_angle / 2.0;
            }
        }
        // :269-270
        let delta_x = child_radius * child_angle.cos();
        let delta_y = child_radius * child_angle.sin();
        // :277-278 — the rotate-then-place
        let rotate_angle = get_rotation(dg, blocks, child, delta_x, delta_y, child_angle);
        apply_delta(dg, blocks, child, delta_x, delta_y, rotate_angle);
        // :280-284 — the post-arms
        if length == 1 {
            child_angle += incident_angle + mindist_angle;
        } else {
            child_angle += incident_angle + mindist_angle / 2.0;
        }
        // :285-287
        cnt += 1;
        if cnt == mid_child {
            mid_angle = child_angle;
        }
    }
    // :290-292
    if length > 1 && st.neighbor == Some(info.n) {
        dg.nodes[info.n as usize].psi = mid_angle;
    }
    // :294-296 — the state writeback
    st.subtree_r = sn_radius;
    st.first_angle = first_angle;
    st.last_angle = last_angle;
}

/// `getRotation` (circpos.c:50-113).
#[allow(clippy::too_many_lines)]
fn get_rotation(dg: &Derived, blocks: &[Block], sn: u32, x: f64, y: f64, theta: f64) -> f64 {
    let b = &blocks[sn as usize];
    // :59-65 — the parent_pos arm, ONE wrap-add; C's `theta += M_PI -
    // sn->parent_pos` folds as theta + (M_PI - parent_pos)
    if b.parent_pos >= 0.0 {
        let theta = theta + (std::f64::consts::PI - b.parent_pos);
        if theta < 0.0 {
            return theta + 2.0 * std::f64::consts::PI;
        }
        return theta;
    }
    // :67-70 — the two-node circle
    if b.circle_list.len() == 2 {
        return theta - std::f64::consts::PI / 2.0;
    }
    // :73-91 — the closest node to (x, y), skipping CHILD (which seeds
    // mindist2); the agfstnode walk, STRICT <
    let neighbor = b.child.expect("getRotation runs on assembled child blocks");
    let mut new_x = dg.nodes[neighbor as usize].pos.0 + x;
    let mut new_y = dg.nodes[neighbor as usize].pos.1 + y;
    let mut mindist2 = f64::hypot(new_x, new_y);
    let mut closest = neighbor;
    for &n in &b.members {
        if n == neighbor {
            continue;
        }
        new_x = dg.nodes[n as usize].pos.0 + x;
        new_y = dg.nodes[n as usize].pos.1 + y;
        let len2 = f64::hypot(new_x, new_y);
        if len2 < mindist2 {
            mindist2 = len2;
            closest = n;
        }
    }
    if neighbor != closest {
        // :93-109
        let rho = b.rad0;
        let r = b.radius - rho;
        let n_x = dg.nodes[neighbor as usize].pos.0;
        if b.coalesced && -r < n_x {
            // :97-103 — the coalesced arm: theta + ((PI/2 - phi) -
            // asin((l/R) * cos(phi))) left-assoc; the asin argument may
            // leave [-1, 1] and yield NaN — transcribed arithmetic
            let big_r = f64::hypot(x, y);
            let n_y = dg.nodes[neighbor as usize].pos.1;
            let phi = f64::atan2(n_y, n_x + r);
            let l = r - rho / phi.cos();
            // :103 — theta += M_PI / 2.0 - phi - asin(...) folds as
            // theta + ((M_PI/2 - phi) - asin(...))
            theta + (std::f64::consts::PI / 2.0 - phi - f64::asin(l / big_r * phi.cos()))
        } else {
            // :104-108 — ONE wrap
            let phi = f64::atan2(
                dg.nodes[neighbor as usize].pos.1,
                dg.nodes[neighbor as usize].pos.0,
            );
            // :106 — theta += M_PI - phi - PSI folds as
            // theta + ((M_PI - phi) - PSI)
            let mut theta = theta
                + (std::f64::consts::PI
                    - phi
                    - dg.nodes[neighbor as usize].psi);
            if theta > 2.0 * std::f64::consts::PI {
                theta -= 2.0 * std::f64::consts::PI;
            }
            theta
        }
    } else {
        // :110-111
        0.0
    }
}

/// `applyDelta` (circpos.c:118-143).
fn apply_delta(dg: &mut Derived, blocks: &[Block], sn: u32, x: f64, y: f64, rotate: f64) {
    // :126-139 — per node in agfstnode order, the per-node cos/sin
    for &n in &blocks[sn as usize].members {
        let node = &mut dg.nodes[n as usize];
        let tmp_x = node.pos.0;
        let tmp_y = node.pos.1;
        let cos_r = rotate.cos();
        let sin_r = rotate.sin();
        let new_x = tmp_x * cos_r - tmp_y * sin_r;
        let new_y = tmp_x * sin_r + tmp_y * cos_r;
        node.pos = (new_x + x, new_y + y);
    }
    // :141-142 — the same transform down the whole subtree
    let children = blocks[sn as usize].children.clone();
    for child in children {
        apply_delta(dg, blocks, child, x, y, rotate);
    }
}
