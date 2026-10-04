//! Exterior label placement — port of `lib/label/xlabels.c`
//! (`placeLabels`, `xladjust`, `xlintersections`) as reached from
//! `lib/common/postproc.c:addXLabels`, which positions unplaced edge labels
//! (`ED_label` with `set == false`) around the objects of the graph.
//!
//! C queries candidate intersections through an R-tree seeded in Hilbert
//! space-filling-curve order.  The *set* of candidates is exactly "every
//! object whose grown rectangle touches the query rectangle", so the port
//! scans the objects directly; the traversal order (and with it the
//! tie-breaking inside `recordointrsx`) is only observable when objects
//! overlap in the degenerate ways the M0 corpus avoids.  `aabbaabb` keeps
//! C's sign behaviour verbatim — its area product is positive both for real
//! overlaps and for rectangles disjoint in *both* axes, which is what drives
//! the placement choice.
//!
//! M1 T1.5 (RULEBOOK §10.3): this is now the ONE copy of the solver — the
//! `render/plain.rs` duplicate was verified behaviorally identical and
//! deleted, and the module moved from `rich/` to `common/` so the engines
//! (the xlabel producer per RULEBOOK §6 item 6) can reach it after T2.

pub type Pt = (f64, f64);

/// C: `XLNBR` (xlabels.h) — 9 direction slots.
const XLNBR: usize = 9;
/// C: `XLXDENOM`, `XLYDENOM` (xlabels.h:47-51) — the slide step denominators
/// for the horizontal and vertical edge slides.
const XLXDENOM: f64 = 8.0;
const XLYDENOM: f64 = 2.0;

/// C: `object_t` — a node box, a placed label, or the point anchor of an
/// unplaced label.
pub struct Obj {
    pub pos: Pt,
    pub sz: Pt,
    /// the label this object anchors (`None` for plain obstacles)
    pub lbl: Option<usize>,
}

/// C: `xlabel_t` — the label being placed.
pub struct XLabel {
    pub pos: Pt,
    pub sz: Pt,
    pub set: bool,
}

/// C: `Rect_t`.
#[derive(Clone, Copy)]
struct Rect {
    b: [f64; 4],
}

/// C: `aabbaabb` (xlabels.c:140-155) — 0 unless the rectangles touch or
/// overlap (`Overlap`, rectangle.c:103), else the intersection area.
fn aabbaabb(r: Rect, s: Rect) -> f64 {
    if !overlap(r, s) {
        return 0.0;
    }
    let iminx = r.b[0].max(s.b[0]);
    let iminy = r.b[1].max(s.b[1]);
    let imaxx = r.b[2].min(s.b[2]);
    let imaxy = r.b[3].min(s.b[3]);
    (imaxx - iminx) * (imaxy - iminy)
}

/// C: `Overlap` (the R-tree candidate test, touching counts).
fn overlap(r: Rect, s: Rect) -> bool {
    r.b[0] <= s.b[2] && s.b[0] <= r.b[2] && r.b[1] <= s.b[3] && s.b[1] <= r.b[3]
}

/// C: `hd_hil_s_from_xy` (xlabels.c, Warren's Hacker's Delight) — the Hilbert
/// space-filling-curve position of a point on a `2^n × 2^n` grid.  C's loop
/// condition is `n > 0` with `n` unchanged, so it runs exactly `n` times,
/// ending at `i == 0`.
fn hd_hil_s_from_xy(p: (i32, i32), n: u32) -> u32 {
    let mut x = p.0;
    let mut y = p.1;
    let mut s: u32 = 0;
    let mut i = n.wrapping_sub(1);
    loop {
        let xi = (x >> i) & 1;
        let yi = (y >> i) & 1;
        s = 4u32
            .wrapping_mul(s)
            .wrapping_add(2 * xi as u32)
            .wrapping_add((xi ^ yi) as u32);

        // swap x and y if yi = 0
        x ^= y;
        y ^= x & (yi - 1);
        x ^= y;
        // complement x and y if xi = 1 and yi = 0
        x ^= -xi & (yi - 1);
        y ^= -xi & (yi - 1);

        if i == 0 {
            break;
        }
        i -= 1;
    }
    s
}

/// C: `xlhorder` — the Hilbert order deep enough for the labeling area.
pub fn xlhorder(obj_bb: (Pt, Pt)) -> u32 {
    // `(unsigned)floor(log2(round(fmax(maxx, maxy)))) + 1`; C's `round` is
    // half away from zero, Rust's `f64::round` matches
    let m = obj_bb.1.0.max(obj_bb.1.1);
    let rounded = (m + 0.5).floor();
    if rounded < 1.0 {
        return 1;
    }
    (rounded.log2().floor() as u32) + 1
}

/// The Hilbert key of an object: the center of its grown rectangle, truncated
/// to `int` exactly like C's `(int)` casts (`xlhdxload`).
/// The verified candidate scan order of `xlspdxload` + `RTreeSearch`
/// (xlabels.c:525-530, label/index.c) — shared with the plain renderer's
/// placer (render/plain.rs, verified byte-exact on 187/187 diverging graphs):
///
/// * objects are inserted into the R-tree walking the Hilbert-keyed bag — key
///   ascending, equal keys in reverse insertion order (cdt's `Dttree` puts the
///   newer duplicate first);
/// * `RTreeSearch` returns the single leaf's branches reversed;
/// * `AddBranch` splits only at `NODECARD` (64) objects, so up to 64 objects
///   stay one leaf and the scan order is exactly `(key desc, index asc)`.
///
/// `items` carries `(obj pos, obj sz, label sz)` per object; past 64 objects
/// the leaf would split and the scan order becomes tree-structural, which the
/// port refuses (P24) instead of guessing.
pub fn hilbert_candidate_order(
    items: &[(Pt, Pt, Pt)],
    bb: ((f64, f64), (f64, f64)),
) -> std::io::Result<CandidateScan> {
    let order = xlhorder(((bb.0.0, bb.0.1), (bb.1.0, bb.1.1)));
    let mut keyed: Vec<(u32, usize)> = items
        .iter()
        .map(|(pos, sz, lsz)| {
            let r = objplpmks(*pos, *sz, *lsz);
            let x = r.b[0] + (r.b[2] - r.b[0]) / 2.0;
            let y = r.b[1] + (r.b[3] - r.b[1]) / 2.0;
            // C truncates the centers with an `(int)` cast
            (hd_hil_s_from_xy((x as i32, y as i32), order), 0usize)
        })
        .collect();
    for (i, entry) in keyed.iter_mut().enumerate() {
        entry.1 = i;
    }
    // the INSERTION order: key ascending, equal keys NEWER-first —
    // dtopen(&Hdisc, Dtobag) walks the splay tree key-asc and dtinsert's
    // OBAG duplicate path (dttree.c:229-235) hoists the NEWER duplicate
    // ahead of the equal-key run
    let mut insert_order = keyed.clone();
    insert_order.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));

    const NODECARD: usize = 64;
    if items.len() > NODECARD {
        // the leaf splits: the per-query scan order is tree-structural —
        // build the real R-tree (lib/label) and let each xlintersections
        // probe run RTreeSearch (the W4 port of label/index.c)
        let mut idx = crate::common::label_index::LabelIndex::new();
        for (_, i) in &insert_order {
            let (pos, sz, lsz) = &items[*i];
            let r = objplpmks(*pos, *sz, *lsz);
            idx.insert(crate::common::label_index::LRect { b: r.b }, *i);
        }
        return Ok(CandidateSource::Index(idx));
    }

    // the ≤64 single-leaf scan: key descending, oldest duplicate first —
    // the reverse of the insertion walk (RTreeSearch returns the one
    // leaf's branches reversed)
    keyed.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let single_leaf_order: Vec<usize> = keyed.into_iter().map(|(_, i)| i).collect();

    // xlspdxload (xlabels.c:523-531) — RTreeInsert per BAG entry, the bag
    // walk being key ASCENDING with equal keys in reverse insertion order
    // (cdt's Dttree puts the newer duplicate first on this path)
    let mut bag: Vec<(u32, usize)> = items
        .iter()
        .enumerate()
        .map(|(i, (pos, sz, lsz))| {
            let r = objplpmks(*pos, *sz, *lsz);
            let x = r.b[0] + (r.b[2] - r.b[0]) / 2.0;
            let y = r.b[1] + (r.b[3] - r.b[1]) / 2.0;
            (hd_hil_s_from_xy((x as i32, y as i32), order), i)
        })
        .collect();
    bag.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));

    let mut tree = Rtree::new();
    for (_, i) in &bag {
        let (pos, sz, lsz) = items[*i];
        tree.insert(objplpmks_rt(pos, sz, lsz), *i);
    }
    // ≤64 insertions never split (AddBranch fills one leaf): the tree walk
    // reduces to the verified single-leaf order
    let split = tree.root != 0 && tree.nodes[tree.root].level > 0;
    Ok(CandidateScan {
        tree,
        single_leaf_order: if split { None } else { Some(single_leaf_order) },
    })
}

/// The candidate scan the solver consumes — C's R-tree plus its verified
/// single-leaf reduction.  `single_leaf_order` is `Some` exactly when no
/// split happened (≤ NODECARD objects), in which case the per-probe scan is
/// that order's overlap-filtered restriction.
pub struct CandidateScan {
    tree: Rtree,
    single_leaf_order: Option<Vec<usize>>,
}

impl CandidateScan {
    /// `RTreeSearch(spdx, spdx->root, rect)`'s list, or `None` for the
    /// single-leaf reduction (the caller sorts its overlap set by the
    /// verified order).
    fn search(&self, rect: Rect) -> Option<Vec<usize>> {
        if self.single_leaf_order.is_some() {
            return None;
        }
        Some(self.tree.search(self.tree.root, RtRect { b: rect.b }))
    }
}

/// Coverage hook for C's `aabbaabb` (xlabels.c:140-155): the intersection area
/// of two `[LL.x, LL.y, UR.x, UR.y]` rectangles, 0 unless they touch or
/// overlap.
pub fn aabbaabb_area(r: [f64; 4], s: [f64; 4]) -> f64 {
    aabbaabb(Rect { b: r }, Rect { b: s })
}

/// C: `objp2rect` — the object's rectangle (`round`ed).
fn objp2rect(pos: Pt, sz: Pt) -> Rect {
    Rect {
        b: [
            round(pos.0),
            round(pos.1),
            round(pos.0 + sz.0),
            round(pos.1 + sz.1),
        ],
    }
}

/// [`objplpmks`] in the R-tree's `RtRect` (the same C function; the tree
/// carries `Rect_t` while the solver's probe keeps the [LL, UR] `Rect`).
fn objplpmks_rt(pos: Pt, sz: Pt, lsz: Pt) -> RtRect {
    RtRect {
        b: [
            (pos.0 - lsz.0).floor(),
            (pos.1 - lsz.1).floor(),
            (pos.0 + sz.0 + lsz.0).ceil(),
            (pos.1 + sz.1 + lsz.1).ceil(),
        ],
    }
}

/// C: `objplp2rect` — the object's label rectangle.
fn objplp2rect(lp: &XLabel) -> Rect {
    Rect {
        b: [
            round(lp.pos.0),
            round(lp.pos.1),
            round(lp.pos.0 + lp.sz.0),
            round(lp.pos.1 + lp.sz.1),
        ],
    }
}

/// C: `objplpmks` — the grown rectangle bounding every possible label
/// position (`floor`/`ceil`), which is what the R-tree stores.
fn objplpmks(pos: Pt, sz: Pt, lsz: Pt) -> Rect {
    Rect {
        b: [
            (pos.0 - lsz.0).floor(),
            (pos.1 - lsz.1).floor(),
            (pos.0 + sz.0 + lsz.0).ceil(),
            (pos.1 + sz.1 + lsz.1).ceil(),
        ],
    }
}

/// C `round()` — half away from zero (Rust's `f64::round` matches).
fn round(v: f64) -> f64 {
    v.round()
}

/// C: `lblenclosing` — a zero-size object enclosed by the label.
fn lbl_enclosing(lp: &XLabel, p: Pt) -> bool {
    p.0 > lp.pos.0 && p.0 < lp.pos.0 + lp.sz.0 && p.1 > lp.pos.1 && p.1 < lp.pos.1 + lp.sz.1
}

/// C: `BestPos_t`.
#[derive(Clone, Copy)]
struct BestPos {
    pos: Pt,
    n: usize,
    area: f64,
}

/// C: `xladjust`'s intersection scan.  `objs`/`lbls` are the full arrays; the
/// candidate loop visits every other object whose grown rectangle touches the
/// query rectangle (the R-tree search result).
fn xlintersections(
    objs: &[Obj],
    lbls: &mut [XLabel],
    scan: &CandidateScan,
    objp: usize,
    intrsx: &mut [Option<usize>; XLNBR],
) -> BestPos {
    let lp_idx = objs[objp].lbl.expect("object anchors a label");
    let mut bp = BestPos {
        pos: lbls[lp_idx].pos,
        n: 0,
        area: 0.0,
    };
    // C: count zero-size objects enclosed by the label
    for (i, o) in objs.iter().enumerate() {
        if i == objp {
            continue;
        }
        if o.sz.0 > 0.0 && o.sz.1 > 0.0 {
            continue;
        }
        if lbl_enclosing(&lbls[lp_idx], o.pos) {
            bp.n += 1;
        }
    }
    let rect = objplp2rect(&lbls[lp_idx]);
    // candidate scan (C: RTreeSearch over the grown rects).  A split tree
    // walks in C's list order; the single leaf keeps the verified
    // (key desc, index asc) sort of the overlap set.
    let candidates: Vec<usize> = match scan.search(rect) {
        Some(list) => list
            .into_iter()
            .filter(|&i| {
                // RTreeSearch tested the same grown rects; the filter is the
                // same verdict through the solver's own primitives
                let o = &objs[i];
                let lsz = match o.lbl {
                    Some(l) => lbls[l].sz,
                    None => (0.0, 0.0),
                };
                overlap(rect, objplpmks(o.pos, o.sz, lsz))
            })
            .filter(|&i| i != objp)
            .collect(),
        None => {
            let order = scan.single_leaf_order.as_deref().expect("single leaf");
            let mut keyed: Vec<(usize, usize)> = Vec::new();
            for (pos, &i) in order.iter().enumerate() {
                let o = &objs[i];
                let lsz = match o.lbl {
                    Some(l) => lbls[l].sz,
                    None => (0.0, 0.0),
                };
                if overlap(rect, objplpmks(o.pos, o.sz, lsz)) {
                    keyed.push((pos, i));
                }
            }
            // the old single-leaf sort: candidates in candidate_order's own
            // order (ascending position)
            keyed.sort_by_key(|&(pos, _)| pos);
            keyed
                .into_iter()
                .map(|(_, i)| i)
                .filter(|&i| i != objp)
                .collect()
        }
    };
    for cp in candidates {
        if cp == objp {
            continue;
        }
        // label-object intersect
        let srect = objp2rect(objs[cp].pos, objs[cp].sz);
        let a = aabbaabb(rect, srect);
        if a > 0.0 {
            let ra = record_ointrsx(objs, lbls, objp, cp, rect, a, intrsx);
            bp.n += 1;
            bp.area += ra;
        }
        // label-label intersect
        let Some(clp) = objs[cp].lbl else {
            continue;
        };
        if !lbls[clp].set {
            continue;
        }
        let srect = objplp2rect(&lbls[clp]);
        let a = aabbaabb(rect, srect);
        if a > 0.0 {
            let ra = record_lintrsx(objs, lbls, objp, cp, rect, a, intrsx);
            bp.n += 1;
            bp.area += ra;
        }
    }
    bp
}

/// C: the `getintrsxi` direction slot of `cp` relative to `op`.
fn getintrsxi(objs: &[Obj], lbls: &[XLabel], op: usize, cp: usize) -> i32 {
    let lp = objs[op].lbl.expect("label");
    let clp = match objs[cp].lbl {
        Some(c) => c,
        None => return -1,
    };
    if lp == clp {
        // C asserts lp != clp
        return -1;
    }
    if !lbls[lp].set || !lbls[clp].set {
        return -1;
    }
    if (objs[op].pos.0 == 0.0 && objs[op].pos.1 == 0.0)
        || (objs[cp].pos.0 == 0.0 && objs[cp].pos.1 == 0.0)
    {
        return -1;
    }
    // C's enum order (xlabels.h:59-67):
    // XLPXPY XLCXPY XLNXPY XLPXCY XLCXCY XLNXCY XLPXNY XLCXNY XLNXNY
    const XLPXPY: i32 = 0;
    const XLCXPY: i32 = 1;
    const XLNXPY: i32 = 2;
    const XLPXCY: i32 = 3;
    const XLNXCY: i32 = 5;
    const XLPXNY: i32 = 6;
    const XLCXNY: i32 = 7;
    const XLNXNY: i32 = 8;
    let (opos, cpos) = (objs[op].pos, objs[cp].pos);
    if cpos.1 < opos.1 {
        if cpos.0 < opos.0 {
            return XLPXPY;
        }
        if cpos.0 > opos.0 {
            return XLNXPY;
        }
        return XLCXPY;
    }
    if cpos.1 > opos.1 {
        if cpos.0 < opos.0 {
            return XLPXNY;
        }
        if cpos.0 > opos.0 {
            return XLNXNY;
        }
        return XLCXNY;
    }
    if cpos.0 < opos.0 {
        return XLPXCY;
    }
    if cpos.0 > opos.0 {
        return XLNXCY;
    }
    -1
}

/// C: `recordointrsx` — keep the maximally overlapping object in the slot.
#[allow(clippy::too_many_arguments)]
fn record_ointrsx(
    objs: &[Obj],
    lbls: &mut [XLabel],
    op: usize,
    cp: usize,
    rp: Rect,
    a: f64,
    intrsx: &mut [Option<usize>; XLNBR],
) -> f64 {
    let mut i = getintrsxi(objs, lbls, op, cp);
    if i < 0 {
        i = 5;
    }
    let i = i as usize;
    if let Some(existing) = intrsx[i] {
        let mut maxa = 0.0f64;
        let srect = objp2rect(objs[existing].pos, objs[existing].sz);
        let sa = aabbaabb(rp, srect);
        if sa > a {
            maxa = sa;
        }
        if let Some(el) = objs[existing].lbl {
            let srect = objplp2rect(&lbls[el]);
            let sa = aabbaabb(rp, srect);
            if sa > a {
                maxa = maxa.max(sa);
            }
        }
        if maxa > 0.0 {
            return maxa;
        }
        intrsx[i] = Some(cp);
        return a;
    }
    intrsx[i] = Some(cp);
    a
}

/// C: `recordlintrsx`.
#[allow(clippy::too_many_arguments)]
fn record_lintrsx(
    objs: &[Obj],
    lbls: &mut [XLabel],
    op: usize,
    cp: usize,
    rp: Rect,
    a: f64,
    intrsx: &mut [Option<usize>; XLNBR],
) -> f64 {
    // identical to the object variant apart from the incoming rectangle,
    // which is already the label's
    record_ointrsx(objs, lbls, op, cp, rp, a, intrsx)
}

/// C: `xladjust` — try the candidate positions in C's preference order and
/// slide along the box edges when all of them intersect.
fn xladjust(objs: &[Obj], lbls: &mut [XLabel], scan: &CandidateScan, objp: usize) -> BestPos {
    let lp_idx = objs[objp].lbl.expect("object anchors a label");
    let (szx, szy) = lbls[lp_idx].sz;
    let (opos, osz) = (objs[objp].pos, objs[objp].sz);
    let xincr = (2.0 * szx + osz.0) / XLXDENOM;
    let yincr = (2.0 * szy + osz.1) / XLYDENOM;
    let mut intrsx: [Option<usize>; XLNBR] = [None; XLNBR];

    // x left, top
    lbls[lp_idx].pos = (opos.0 - szx, opos.1 + osz.1);
    let mut bp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
    if bp.n == 0 {
        return bp;
    }
    // mid
    lbls[lp_idx].pos = (opos.0 - szx, opos.1);
    let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // bottom
    lbls[lp_idx].pos = (opos.0 - szx, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }

    // x mid
    lbls[lp_idx].pos = (opos.0, opos.1 + osz.1);
    let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // bottom
    lbls[lp_idx].pos = (opos.0, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }

    // x right
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 + osz.1);
    let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // mid
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1);
    let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // bottom
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }

    // sliding from top left (xlabels.c:512-515)
    if intrsx[6].is_some()  // XLPXNY
        || intrsx[7].is_some()  // XLCXNY
        || intrsx[8].is_some()  // XLNXNY
        || intrsx[3].is_some()  // XLPXCY
        || intrsx[0].is_some()
    {
        // XLPXPY
        if intrsx[7].is_none() && intrsx[8].is_none() {
            // XLCXNY / XLNXNY: some room right?
            // slide along upper edge
            let mut x = opos.0 - szx;
            while x <= opos.0 + osz.0 {
                lbls[lp_idx].pos = (x, opos.1 + osz.1);
                let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                x += xincr;
            }
        }
        if intrsx[3].is_none() && intrsx[0].is_none() {
            // XLPXCY / XLPXPY: some room down?
            // slide down left edge
            let mut y = opos.1 + osz.1;
            while y >= opos.1 - szy {
                lbls[lp_idx].pos = (opos.0 - szx, y);
                let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                y -= yincr;
            }
        }
    }

    // sliding from bottom right (xlabels.c:537-543); C sets the candidate
    // position first, then tests the slots recorded by the last intersection
    // scan
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 - szy);
    if intrsx[2].is_some()  // XLNXPY
        || intrsx[1].is_some()  // XLCXPY
        || intrsx[0].is_some()  // XLPXPY
        || intrsx[5].is_some()  // XLNXCY
        || intrsx[8].is_some()
    {
        // XLNXNY
        if intrsx[1].is_none() && intrsx[0].is_none() {
            // XLCXPY / XLPXPY: some room left?
            // slide along lower edge
            let mut x = opos.0 + osz.0;
            while x >= opos.0 - szx {
                lbls[lp_idx].pos = (x, opos.1 - szy);
                let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                x -= xincr;
            }
        }
        if intrsx[5].is_none() && intrsx[8].is_none() {
            // XLNXCY / XLNXNY: some room up?
            // slide up right edge
            let mut y = opos.1 - szy;
            while y <= opos.1 + osz.1 {
                lbls[lp_idx].pos = (opos.0 + osz.0, y);
                let nbp = xlintersections(objs, lbls, scan, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                y += yincr;
            }
        }
    }
    bp
}

/// C: `placeLabels` — place every anchored label so that its rectangle avoids
/// the objects and the other labels when possible.
pub fn place_labels(
    objs: &mut [Obj],
    lbls: &mut [XLabel],
    scan: &CandidateScan,
    force: bool,
) -> i32 {
    let mut r = 0;
    for i in 0..objs.len() {
        let Some(lp_idx) = objs[i].lbl else {
            continue;
        };
        let bp = xladjust(objs, lbls, scan, i);
        if bp.n == 0 {
            lbls[lp_idx].set = true;
        } else if bp.area == 0.0 {
            lbls[lp_idx].pos = bp.pos;
            lbls[lp_idx].set = true;
        } else if force {
            lbls[lp_idx].pos = bp.pos;
            lbls[lp_idx].set = true;
        } else {
            r = 1;
        }
    }
    r
}


// ---------------------------------------------------------------------------
// the R-tree — lib/label/{node.c, index.c, split.q.c, rectangle.c}, the full
// two-dimensional R-tree behind `xlspdxload`/`RTreeSearch`.  The single-leaf
// scan (the [`hilbert_candidate_order`] order) is the ≤64-object special
// case; past NODECARD the tree splits and the candidate order becomes
// tree-structural, which this port transcribes.
// ---------------------------------------------------------------------------

/// index.h — `NODECARD`.
const NODECARD: usize = 64;
/// index.h — `NUMDIMS`.
const NUMDIMS: usize = 2;

/// rectangle.c's `Rect_t` reduced to 2 dims (`boundary[i]` low, `boundary[i +
/// NUMDIMS]` high).
#[derive(Clone, Copy, Debug)]
struct RtRect {
    b: [f64; 2 * NUMDIMS],
}

impl RtRect {
    /// rectangle.c:44-49 — `NullRect` (low[0] = 1, high[0] = -1: the
    /// `Undefined` sentinel).
    fn null() -> RtRect {
        let mut r = RtRect { b: [0.0; 4] };
        r.b[0] = 1.0;
        r.b[NUMDIMS] = -1.0;
        r
    }
    /// rectangle.c:32-34 — `Undefined` (low[0] > high[0]).
    fn undefined(self) -> bool {
        self.b[0] > self.b[NUMDIMS]
    }
    /// rectangle.c:88-104 — `CombineRect`.  C takes `fmin` on BOTH sides
    /// (the high side included) — transcribed verbatim (the C's own quirk;
    /// RULEBOOK §2, bug-for-bug).
    fn combine(self, rr: RtRect) -> RtRect {
        if self.undefined() {
            return rr;
        }
        if rr.undefined() {
            return self;
        }
        let mut new = RtRect { b: [0.0; 4] };
        for i in 0..NUMDIMS {
            new.b[i] = self.b[i].min(rr.b[i]);
            let j = i + NUMDIMS;
            new.b[j] = self.b[j].min(rr.b[j]);
        }
        new
    }
    /// rectangle.c:64-82 — `RectArea` (the u64 wrap of a negative extent,
    /// the zero-extent early-out, the overflow exit).
    fn area(self) -> u64 {
        if self.undefined() {
            return 0;
        }
        let mut area: u64 = 1;
        for i in 0..NUMDIMS {
            let dim = (self.b[i + NUMDIMS] - self.b[i]) as u64;
            if dim == 0 {
                return 0;
            }
            if u64::MAX / dim < area {
                crate::common::err_stderr("label: area too large for rtree\n");
                std::process::exit(1);
            }
            area = area.wrapping_mul(dim);
        }
        area
    }
    /// rectangle.c:106-116 — `Overlap` (touching counts).
    fn overlaps(self, s: RtRect) -> bool {
        for i in 0..NUMDIMS {
            let j = i + NUMDIMS;
            if self.b[i] > s.b[j] || s.b[i] > self.b[j] {
                return false;
            }
        }
        true
    }
}

/// node.h — `Branch_t`: a child node index or a data (object) slot.
#[derive(Clone, Copy)]
struct RtBranch {
    rect: RtRect,
    child: RtChild,
}

#[derive(Clone, Copy)]
enum RtChild {
    Node(usize),
    Data(usize),
    /// `InitBranch`'s NULL.
    None,
}

/// node.h — `Node_t` (`count`, `level`, `branch[NODECARD]`).
pub(crate) struct RtNode {
    count: usize,
    level: i32,
    branch: Vec<RtBranch>,
}

impl RtNode {
    /// node.c:20-28 — `RTreeNewNode` + `InitNode`.
    fn new() -> RtNode {
        RtNode {
            count: 0,
            level: -1,
            branch: vec![
                RtBranch { rect: RtRect::null(), child: RtChild::None };
                NODECARD
            ],
        }
    }
    /// node.c:62-77 — `NodeCover`.
    fn cover(&self) -> RtRect {
        let mut r = RtRect::null();
        let mut flag = true;
        for b in &self.branch {
            if !matches!(b.child, RtChild::None) {
                if flag {
                    r = b.rect;
                    flag = false;
                } else {
                    r = r.combine(b.rect);
                }
            }
        }
        r
    }
    /// node.c:86-113 — `PickBranch` (smallest area increase; ties to the
    /// smaller prior area; first wins otherwise).
    fn pick_branch(&self, r: RtRect) -> usize {
        let mut best_incr: u64 = 0;
        let mut best_area: u64 = 0;
        let mut best = 0usize;
        let mut best_set = false;
        for (i, b) in self.branch.iter().enumerate() {
            if !matches!(b.child, RtChild::None) {
                let rr = b.rect;
                let area = rr.area();
                let rect = r.combine(rr);
                let increase = rect.area().wrapping_sub(area);
                if !best_set || increase < best_incr {
                    best = i;
                    best_area = area;
                    best_incr = increase;
                    best_set = true;
                } else if increase == best_incr && area < best_area {
                    best = i;
                    best_area = area;
                    best_incr = increase;
                }
            }
        }
        best
    }
}

/// index.h — `RTree_t` over an arena (C's pointers; the port's indices are
/// stable, so the `Node_t **new` out-params become returned indices).
pub(crate) struct Rtree {
    pub(crate) nodes: Vec<RtNode>,
    /// `rtp->root` — the arena index.
    pub(crate) root: usize,
}

impl Rtree {
    /// index.c:46-51 — `RTreeNewIndex` (a single leaf node).
    fn new() -> Rtree {
        let mut nodes = Vec::new();
        let mut root = RtNode::new();
        root.level = 0; // leaf
        nodes.push(root);
        Rtree { nodes, root: 0 }
    }
    fn new_node(&mut self) -> usize {
        self.nodes.push(RtNode::new());
        self.nodes.len() - 1
    }

    /// node.c:146-170 — `AddBranch` (`Err(nn)` is C's split with `*new =
    /// nn`).
    fn add_branch(&mut self, b: RtBranch, n: usize) -> Result<(), usize> {
        if self.nodes[n].count < NODECARD {
            for i in 0..NODECARD {
                if matches!(self.nodes[n].branch[i].child, RtChild::None) {
                    self.nodes[n].branch[i] = b;
                    self.nodes[n].count += 1;
                    return Ok(());
                }
            }
            unreachable!("AddBranch: a full node without NODECARD entries");
        }
        Err(self.split_node(n, b))
    }

    /// index.c:147-183 — `RTreeInsert` (`*n` follows the root through the
    /// split; the port writes `self.root`).
    fn insert(&mut self, r: RtRect, data: usize) {
        let mut newnode = None;
        if self.insert2(r, data, self.root, &mut newnode, 0) {
            // root was split — grow a new root, make tree taller
            let newroot = self.new_node();
            self.nodes[newroot].level = self.nodes[self.root].level + 1;
            let b0 = RtBranch { rect: self.nodes[self.root].cover(), child: RtChild::Node(self.root) };
            let _ = self.add_branch(b0, newroot);
            let nn = newnode.expect("split set new");
            let b1 = RtBranch { rect: self.nodes[nn].cover(), child: RtChild::Node(nn) };
            let _ = self.add_branch(b1, newroot);
            self.root = newroot;
        }
    }

    /// index.c:190-220 — `RTreeInsert2`.  `Err(new)` is C's "child was split,
    /// *new = n2".
    fn insert2(
        &mut self,
        r: RtRect,
        data: usize,
        n: usize,
        new: &mut Option<usize>,
        level: usize,
    ) -> bool {
        let nlevel = self.nodes[n].level;
        if nlevel > level as i32 {
            let i = self.nodes[n].pick_branch(r);
            let child = match self.nodes[n].branch[i].child {
                RtChild::Node(c) => c,
                _ => unreachable!("internal branch holds a node"),
            };
            if !self.insert2(r, data, child, new, level) {
                // child was not split
                let cur = self.nodes[n].branch[i].rect;
                self.nodes[n].branch[i].rect = cur.combine(r);
                false
            } else {
                // child was split
                let child = match self.nodes[n].branch[i].child {
                    RtChild::Node(c) => c,
                    _ => unreachable!(),
                };
                self.nodes[n].branch[i].rect = self.nodes[child].cover();
                let n2 = new.expect("split set new");
                let b = RtBranch { rect: self.nodes[n2].cover(), child: RtChild::Node(n2) };
                if let Err(nn) = self.add_branch(b, n) {
                    *new = Some(nn);
                    true
                } else {
                    false
                }
            }
        } else if nlevel == level as i32 {
            // at level for insertion — add rect, split if necessary
            let b = RtBranch { rect: r, child: RtChild::Data(data) };
            if let Err(nn) = self.add_branch(b, n) {
                *new = Some(nn);
                true
            } else {
                false
            }
        } else {
            unreachable!("index.c:217 Not supposed to happen");
        }
    }

    /// split.q.c:37-71 — `SplitNode` (returns the new node's arena index).
    fn split_node(&mut self, n: usize, b: RtBranch) -> usize {
        let level = self.nodes[n].level;
        // GetBranches (split.q.c:76-99)
        let mut branch_buf: Vec<RtBranch> = Vec::with_capacity(NODECARD + 1);
        for i in 0..NODECARD {
            branch_buf.push(self.nodes[n].branch[i]);
        }
        branch_buf.push(b);
        let mut cover_split = branch_buf[0].rect;
        for bb in branch_buf.iter().skip(1) {
            cover_split = cover_split.combine(bb.rect);
        }
        let _cover_split_area = cover_split.area();
        self.nodes[n] = RtNode::new();

        // MethodZero (split.q.c:118-173): InitPVars + PickSeeds + the
        // assignment loop + the fill-the-other-group tail
        let mut partition = [-1i32; NODECARD + 1];
        let mut taken = [false; NODECARD + 1];
        let mut count = [0usize; 2];
        let mut cover = [RtRect::null(), RtRect::null()];
        let mut area = [0u64; 2];

        // Classify (split.q.c:229-248)
        fn classify(
            branch_buf: &[RtBranch],
            partition: &mut [i32; NODECARD + 1],
            taken: &mut [bool; NODECARD + 1],
            count: &mut [usize; 2],
            cover: &mut [RtRect; 2],
            area: &mut [u64; 2],
            i: usize,
            group: usize,
        ) {
            assert!(!taken[i]);
            partition[i] = group as i32;
            taken[i] = true;
            if count[group] == 0 {
                cover[group] = branch_buf[i].rect;
            } else {
                cover[group] = branch_buf[i].rect.combine(cover[group]);
            }
            area[group] = cover[group].area();
            count[group] += 1;
        }

        // PickSeeds (split.q.c:196-224)
        {
            let seeds: Vec<u64> = branch_buf.iter().map(|bb| bb.rect.area()).collect();
            let mut seed0 = 0usize;
            let mut seed1 = 0usize;
            let mut worst: u64 = 0;
            for i in 0..NODECARD {
                for j in (i + 1)..(NODECARD + 1) {
                    let rect = branch_buf[i].rect.combine(branch_buf[j].rect);
                    let waste = rect.area().wrapping_sub(seeds[i]).wrapping_sub(seeds[j]);
                    if waste > worst {
                        worst = waste;
                        seed0 = i;
                        seed1 = j;
                    }
                }
            }
            classify(&branch_buf, &mut partition, &mut taken, &mut count, &mut cover, &mut area, seed0, 0);
            classify(&branch_buf, &mut partition, &mut taken, &mut count, &mut cover, &mut area, seed1, 1);
        }

        // the MethodZero assignment loop
        while count[0] + count[1] < NODECARD + 1
            && count[0] < NODECARD + 1
            && count[1] < NODECARD + 1
        {
            let mut biggest_diff_set = false;
            let mut biggest_diff: u64 = 0;
            let mut chosen = 0usize;
            let mut better_group = 0usize;
            for i in 0..(NODECARD + 1) {
                if !taken[i] {
                    let r = branch_buf[i].rect;
                    let rect = r.combine(cover[0]);
                    let growth0 = rect.area().wrapping_sub(area[0]);
                    let rect = r.combine(cover[1]);
                    let growth1 = rect.area().wrapping_sub(area[1]);
                    let diff;
                    let group;
                    if growth1 >= growth0 {
                        diff = growth1.wrapping_sub(growth0);
                        group = 0;
                    } else {
                        diff = growth0.wrapping_sub(growth1);
                        group = 1;
                    }
                    if !biggest_diff_set || diff > biggest_diff {
                        biggest_diff = diff;
                        biggest_diff_set = true;
                        chosen = i;
                        better_group = group;
                    } else if diff == biggest_diff && count[group] < count[better_group] {
                        chosen = i;
                        better_group = group;
                    }
                }
            }
            classify(&branch_buf, &mut partition, &mut taken, &mut count, &mut cover, &mut area, chosen, better_group);
        }

        // if one group too full, put remaining rects in the other
        if count[0] + count[1] < NODECARD + 1 {
            // C: `if (count[0] >= NODECARD + 1)` — `> NODECARD` for usize
        let group = if count[0] > NODECARD { 1 } else { 0 };
            for i in 0..(NODECARD + 1) {
                if !taken[i] {
                    classify(&branch_buf, &mut partition, &mut taken, &mut count, &mut cover, &mut area, i, group);
                }
            }
        }

        // LoadNodes (split.q.c:243-258)
        let nn = self.new_node();
        self.nodes[nn].level = level;
        self.nodes[n].level = level;
        for i in 0..(NODECARD + 1) {
            match partition[i] {
                0 => {
                    let _ = self.add_branch(branch_buf[i], n);
                }
                1 => {
                    let _ = self.add_branch(branch_buf[i], nn);
                }
                _ => unreachable!("partition[i] unset"),
            }
        }
        debug_assert!(self.nodes[n].count + self.nodes[nn].count == NODECARD + 1);
        nn
    }

    /// index.c:113-140 — `RTreeSearch`: the overlapping leaves' data slots in
    /// C's list order (internal branches append child results at the TAIL;
    /// leaf branches PREPEND each hit).
    fn search(&self, n: usize, r: RtRect) -> Vec<usize> {
        let node = &self.nodes[n];
        if node.level > 0 {
            let mut llp: Vec<usize> = Vec::new();
            for b in &node.branch {
                if let RtChild::Node(child) = b.child {
                    if b.rect.overlaps(r) {
                        llp.extend(self.search(child, r));
                    }
                }
            }
            llp
        } else {
            let mut llp: Vec<usize> = Vec::new();
            for b in &node.branch {
                if let RtChild::Data(d) = b.child {
                    if b.rect.overlaps(r) {
                        llp.insert(0, d); // RTreeLeafListAdd prepends
                    }
                }
            }
            llp
        }
    }
}
