//! The block positioning (circpos.c, 426 lines): `doBlock`'s
use super::blockpath;
use super::blocktree::{Block, CircState};
use super::{CompView, Derived, PARENT_F};
use crate::layout::LayoutFailure;
use crate::layout::twopi::init::Tables;
#[inline]
fn fmax(a: f64, b: f64) -> f64 {
    a.max(b)
}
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
struct PosState {
    radius: f64,
    subtree_r: f64,
    node_angle: f64,
    first_angle: f64,
    last_angle: f64,
    neighbor: Option<u32>,
}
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
fn do_block(
    dg: &mut Derived,
    view: &CompView,
    blocks: &mut [Block],
    sn: u32,
    min_dist: f64,
    state: &mut CircState,
    rows: &Tables,
) -> Result<(), LayoutFailure> {
    let mut center_angle = std::f64::consts::PI;
    let children = blocks[sn as usize].children.clone();
    let mut child_count = 0usize;
    for child in children {
        do_block(dg, view, blocks, child, min_dist, state, rows)?;
        child_count += 1;
    }
    let longest_path = blockpath::layout_block(dg, view, blocks, sn, min_dist, state, rows);
    blocks[sn as usize].circle_list.clone_from(&longest_path);
    let length = longest_path.len();
    if child_count > 0 {
        center_angle = position(dg, blocks, sn, child_count, length, &longest_path, min_dist);
    }
    if length == 1 && blk_parent(dg, blocks, sn).is_some() {
        blocks[sn as usize].parent_pos = center_angle;
        if blocks[sn as usize].parent_pos < 0.0 {
            blocks[sn as usize].parent_pos += 2.0 * std::f64::consts::PI;
        }
    }
    Ok(())
}
fn blk_parent(dg: &Derived, blocks: &[Block], sn: u32) -> Option<u32> {
    blocks[sn as usize]
        .child
        .and_then(|c| dg.nodes[c as usize].parent)
}
fn position(
    dg: &mut Derived,
    blocks: &mut [Block],
    sn: u32,
    child_count: usize,
    length: usize,
    nodepath: &[u32],
    min_dist: f64,
) -> f64 {
    let mut parents: Vec<PosInfo> = Vec::new();
    let mut max_radius = 0.0f64;
    let mut st = PosState {
        radius: blocks[sn as usize].radius,
        subtree_r: blocks[sn as usize].radius,
        node_angle: 2.0 * std::f64::consts::PI / (length as f64),
        first_angle: -1.0,
        last_angle: -1.0,
        neighbor: blocks[sn as usize].child,
    };
    let cp: Vec<u32> = blocks[sn as usize].children.clone();
    let mut counter = 0usize;
    for &n in nodepath {
        let theta = (counter as f64) * st.node_angle;
        counter += 1;
        if dg.nodes[n as usize].flags & PARENT_F != 0 {
            let mut pi = PosInfo::zeroed(n, theta);
            max_radius = get_info(dg, blocks, &mut pi, &st, &cp, min_dist);
            parents.push(pi);
        }
    }
    let num_parents = parents.len();
    if num_parents == 1 {
        parents[0].scale = 1.0;
    } else if num_parents == 2 {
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
    for i in 0..num_parents {
        let mut pi = parents[i].clone();
        position_children(dg, blocks, &mut pi, &mut st, &cp, length, min_dist);
        parents[i] = pi;
    }
    if child_count == 1 {
        apply_delta(dg, blocks, sn, -(max_radius + min_dist / 2.0), 0.0, 0.0);
        let b = &mut blocks[sn as usize];
        b.radius += min_dist / 2.0 + max_radius;
        b.coalesced = true;
    } else {
        blocks[sn as usize].radius = st.subtree_r;
    }
    (st.first_angle + st.last_angle) / 2.0 - std::f64::consts::PI
}
fn get_info(
    dg: &Derived,
    blocks: &[Block],
    pi: &mut PosInfo,
    st: &PosState,
    cp: &[u32],
    min_dist: f64,
) -> f64 {
    let mut max_radius = 0.0f64;
    let mut diameter = 0.0f64;
    let mut child_count = 0i32;
    for &child in cp {
        if blk_parent(dg, blocks, child) == Some(pi.n) {
            child_count += 1;
            max_radius = fmax(max_radius, blocks[child as usize].radius);
            diameter += 2.0 * blocks[child as usize].radius + min_dist;
        }
    }
    pi.diameter = diameter;
    pi.child_count = child_count;
    pi.min_radius = st.radius + min_dist + max_radius;
    pi.max_radius = max_radius;
    max_radius
}
fn set_info(p0: &mut PosInfo, p1: &mut PosInfo, delta: f64) {
    let mut t = p0.diameter * p1.min_radius + p1.diameter * p0.min_radius;
    t /= ((2.0 * delta) * p0.min_radius) * p1.min_radius;
    t = fmax(t, 1.0);
    p0.scale = fmax(p0.scale, t);
    p1.scale = fmax(p1.scale, t);
}
fn set_info_pair(a: &mut PosInfo, b: &mut PosInfo, delta: f64) {
    set_info(a, b, delta);
}
fn position_children(
    dg: &mut Derived,
    blocks: &mut [Block],
    info: &mut PosInfo,
    st: &mut PosState,
    cp: &[u32],
    length: usize,
    min_dist: f64,
) {
    let mut mid_angle = 0.0f64;
    let mut cnt = 0i32;
    let mut sn_radius = st.subtree_r;
    let mut first_angle = st.first_angle;
    let mut last_angle = st.last_angle;
    let mut child_radius = info.scale * info.min_radius;
    let mut child_angle;
    let mut min_dist = min_dist;
    if length == 1 {
        child_angle = 0.0;
        let d = info.diameter / (2.0 * std::f64::consts::PI);
        child_radius = fmax(child_radius, d);
        let d = 2.0 * std::f64::consts::PI * child_radius - info.diameter;
        if d > 0.0 {
            min_dist += d / (info.child_count as f64);
        }
    } else {
        child_angle = info.theta - info.diameter / (2.0 * child_radius);
    }
    sn_radius = fmax(sn_radius, child_radius + info.max_radius);
    let mindist_angle = min_dist / child_radius;
    let mid_child = (info.child_count + 1) / 2;
    for &child in cp {
        if blk_parent(dg, blocks, child) != Some(info.n) {
            continue;
        }
        if blocks[child as usize].circle_list.is_empty() {
            continue;
        }
        let incident_angle = blocks[child as usize].radius / child_radius;
        if length == 1 {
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
            if info.child_count == 1 {
                child_angle = info.theta;
            } else {
                child_angle += incident_angle + mindist_angle / 2.0;
            }
        }
        let delta_x = child_radius * child_angle.cos();
        let delta_y = child_radius * child_angle.sin();
        let rotate_angle = get_rotation(dg, blocks, child, delta_x, delta_y, child_angle);
        apply_delta(dg, blocks, child, delta_x, delta_y, rotate_angle);
        if length == 1 {
            child_angle += incident_angle + mindist_angle;
        } else {
            child_angle += incident_angle + mindist_angle / 2.0;
        }
        cnt += 1;
        if cnt == mid_child {
            mid_angle = child_angle;
        }
    }
    if length > 1 && st.neighbor == Some(info.n) {
        dg.nodes[info.n as usize].psi = mid_angle;
    }
    st.subtree_r = sn_radius;
    st.first_angle = first_angle;
    st.last_angle = last_angle;
}
fn get_rotation(dg: &Derived, blocks: &[Block], sn: u32, x: f64, y: f64, theta: f64) -> f64 {
    let b = &blocks[sn as usize];
    if b.parent_pos >= 0.0 {
        let theta = theta + (std::f64::consts::PI - b.parent_pos);
        if theta < 0.0 {
            return theta + 2.0 * std::f64::consts::PI;
        }
        return theta;
    }
    if b.circle_list.len() == 2 {
        return theta - std::f64::consts::PI / 2.0;
    }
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
        let rho = b.rad0;
        let r = b.radius - rho;
        let n_x = dg.nodes[neighbor as usize].pos.0;
        if b.coalesced && -r < n_x {
            let big_r = f64::hypot(x, y);
            let n_y = dg.nodes[neighbor as usize].pos.1;
            let phi = f64::atan2(n_y, n_x + r);
            let l = r - rho / phi.cos();
            theta + (std::f64::consts::PI / 2.0 - phi - f64::asin(l / big_r * phi.cos()))
        } else {
            let phi = f64::atan2(
                dg.nodes[neighbor as usize].pos.1,
                dg.nodes[neighbor as usize].pos.0,
            );
            let mut theta = theta + (std::f64::consts::PI - phi - dg.nodes[neighbor as usize].psi);
            if theta > 2.0 * std::f64::consts::PI {
                theta -= 2.0 * std::f64::consts::PI;
            }
            theta
        }
    } else {
        0.0
    }
}
fn apply_delta(dg: &mut Derived, blocks: &[Block], sn: u32, x: f64, y: f64, rotate: f64) {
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
    let children = blocks[sn as usize].children.clone();
    for child in children {
        apply_delta(dg, blocks, child, x, y, rotate);
    }
}
