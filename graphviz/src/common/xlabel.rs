//! Exterior label placement — port of `lib/label/xlabels.c`
pub type Pt = (f64, f64);
const XLNBR: usize = 9;
const XLXDENOM: f64 = 8.0;
const XLYDENOM: f64 = 2.0;
pub struct Obj {
    pub pos: Pt,
    pub sz: Pt,
    pub lbl: Option<usize>,
}
pub struct XLabel {
    pub pos: Pt,
    pub sz: Pt,
    pub set: bool,
}
#[derive(Clone, Copy)]
struct Rect {
    b: [f64; 4],
}
fn xl_center_int_range_abort(axis: &str, anchor: &str) -> ! {
    panic!(
        "xlabel placement: the object-center {axis} coordinate is outside int range          ({anchor}: Assertion '{axis} >= INT_MIN && {axis} <= INT_MAX' failed);          the reference build aborts here"
    );
}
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
fn overlap(r: Rect, s: Rect) -> bool {
    r.b[0] <= s.b[2] && s.b[0] <= r.b[2] && r.b[1] <= s.b[3] && s.b[1] <= r.b[3]
}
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
        x ^= y;
        y ^= x & (yi - 1);
        x ^= y;
        x ^= -xi & (yi - 1);
        y ^= -xi & (yi - 1);
        if i == 0 {
            break;
        }
        i -= 1;
    }
    s
}
pub fn xlhorder(obj_bb: (Pt, Pt)) -> u32 {
    let m = obj_bb.1.0.max(obj_bb.1.1);
    let rounded = (m + 0.5).floor();
    if rounded < 1.0 {
        return 1;
    }
    (rounded.log2().floor() as u32) + 1
}
pub fn hilbert_candidate_order(
    items: &[(Pt, Pt, Pt)],
    bb: ((f64, f64), (f64, f64)),
) -> std::io::Result<CandidateSource> {
    let order = xlhorder(((bb.0.0, bb.0.1), (bb.1.0, bb.1.1)));
    let key_of = |i: usize, item: &(Pt, Pt, Pt)| -> (u32, usize) {
        let (pos, sz, lsz) = item;
        let r = objplpmks(*pos, *sz, *lsz);
        let x = r.b[0] + (r.b[2] - r.b[0]) / 2.0;
        let y = r.b[1] + (r.b[3] - r.b[1]) / 2.0;
        if !(x >= i32::MIN as f64 && x <= i32::MAX as f64) {
            xl_center_int_range_abort("x", "xlabels.c:513");
        }
        if !(y >= i32::MIN as f64 && y <= i32::MAX as f64) {
            xl_center_int_range_abort("y", "xlabels.c:514");
        }
        (hd_hil_s_from_xy((x as i32, y as i32), order), i)
    };
    let mut keyed: Vec<(u32, usize)> = if items.len() >= 128 {
        crate::common::datapar::par_map_exact(items, |i, item| key_of(i, item))
    } else {
        items
            .iter()
            .enumerate()
            .map(|(i, item)| key_of(i, item))
            .collect()
    };
    let mut insert_order = keyed.clone();
    crate::common::sort::sort_by(&mut insert_order, &mut |a, b| {
        a.0.cmp(&b.0).then(b.1.cmp(&a.1))
    });
    const NODECARD: usize = 64;
    if items.len() > NODECARD {
        let mut idx = crate::common::label_index::LabelIndex::new();
        for (_, i) in &insert_order {
            let (pos, sz, lsz) = &items[*i];
            let r = objplpmks(*pos, *sz, *lsz);
            idx.insert(crate::common::label_index::LRect { b: r.b }, *i);
        }
        return Ok(CandidateSource::Index(Box::new(idx)));
    }
    crate::common::sort::sort_by(&mut keyed, &mut |a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    Ok(CandidateSource::Order(
        keyed.into_iter().map_collect(|(_, i)| i),
    ))
}
pub enum CandidateSource {
    Order(Vec<usize>),
    Index(Box<crate::common::label_index::LabelIndex>),
}
pub type CandidateScan = CandidateSource;
pub fn aabbaabb_area(r: [f64; 4], s: [f64; 4]) -> f64 {
    aabbaabb(Rect { b: r }, Rect { b: s })
}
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
fn round(v: f64) -> f64 {
    v.round()
}
fn lbl_enclosing(lp: &XLabel, p: Pt) -> bool {
    p.0 > lp.pos.0 && p.0 < lp.pos.0 + lp.sz.0 && p.1 > lp.pos.1 && p.1 < lp.pos.1 + lp.sz.1
}
#[derive(Clone, Copy)]
struct BestPos {
    pos: Pt,
    n: usize,
    area: f64,
}
fn xlintersections(
    objs: &[Obj],
    lbls: &mut [XLabel],
    candidates: &CandidateSource,
    objp: usize,
    intrsx: &mut [Option<usize>; XLNBR],
) -> BestPos {
    let lp_idx = objs[objp].lbl.expect("object anchors a label");
    let mut bp = BestPos {
        pos: lbls[lp_idx].pos,
        n: 0,
        area: 0.0,
    };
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
    let candidates: Vec<usize> = match candidates {
        CandidateSource::Order(order) => {
            let mut candidates: Vec<usize> = Vec::new();
            for (i, o) in objs.iter().enumerate() {
                let lsz = match o.lbl {
                    Some(l) => lbls[l].sz,
                    None => (0.0, 0.0),
                };
                let grown = objplpmks(o.pos, o.sz, lsz);
                if overlap(rect, grown) {
                    candidates.push(i);
                }
            }
            crate::common::sort::sort_by_key(&mut candidates, &mut |&i| {
                order.iter().position(|&c| c == i).expect("candidate")
            });
            candidates
        }
        CandidateSource::Index(idx) => idx.search(&crate::common::label_index::LRect { b: rect.b }),
    };
    for cp in candidates {
        if cp == objp {
            continue;
        }
        let srect = objp2rect(objs[cp].pos, objs[cp].sz);
        let a = aabbaabb(rect, srect);
        if a > 0.0 {
            let ra = record_ointrsx(objs, lbls, objp, cp, rect, a, intrsx);
            bp.n += 1;
            bp.area += ra;
        }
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
fn getintrsxi(objs: &[Obj], lbls: &[XLabel], op: usize, cp: usize) -> i32 {
    let lp = objs[op].lbl.expect("label");
    let clp = match objs[cp].lbl {
        Some(c) => c,
        None => return -1,
    };
    if lp == clp {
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
fn record_lintrsx(
    objs: &[Obj],
    lbls: &mut [XLabel],
    op: usize,
    cp: usize,
    rp: Rect,
    a: f64,
    intrsx: &mut [Option<usize>; XLNBR],
) -> f64 {
    record_ointrsx(objs, lbls, op, cp, rp, a, intrsx)
}
fn xladjust(
    objs: &[Obj],
    lbls: &mut [XLabel],
    candidates: &CandidateSource,
    objp: usize,
) -> BestPos {
    let lp_idx = objs[objp].lbl.expect("object anchors a label");
    let (szx, szy) = lbls[lp_idx].sz;
    let (opos, osz) = (objs[objp].pos, objs[objp].sz);
    let xincr = (2.0 * szx + osz.0) / XLXDENOM;
    let yincr = (2.0 * szy + osz.1) / XLYDENOM;
    let mut intrsx: [Option<usize>; XLNBR] = [None; XLNBR];
    lbls[lp_idx].pos = (opos.0 - szx, opos.1 + osz.1);
    let mut bp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
    if bp.n == 0 {
        return bp;
    }
    lbls[lp_idx].pos = (opos.0 - szx, opos.1);
    let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    lbls[lp_idx].pos = (opos.0 - szx, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    lbls[lp_idx].pos = (opos.0, opos.1 + osz.1);
    let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    lbls[lp_idx].pos = (opos.0, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 + osz.1);
    let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1);
    let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    if intrsx[6].is_some()
        || intrsx[7].is_some()
        || intrsx[8].is_some()
        || intrsx[3].is_some()
        || intrsx[0].is_some()
    {
        if intrsx[7].is_none() && intrsx[8].is_none() {
            let mut x = opos.0 - szx;
            while x <= opos.0 + osz.0 {
                lbls[lp_idx].pos = (x, opos.1 + osz.1);
                let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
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
            let mut y = opos.1 + osz.1;
            while y >= opos.1 - szy {
                lbls[lp_idx].pos = (opos.0 - szx, y);
                let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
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
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 - szy);
    if intrsx[2].is_some()
        || intrsx[1].is_some()
        || intrsx[0].is_some()
        || intrsx[5].is_some()
        || intrsx[8].is_some()
    {
        if intrsx[1].is_none() && intrsx[0].is_none() {
            let mut x = opos.0 + osz.0;
            while x >= opos.0 - szx {
                lbls[lp_idx].pos = (x, opos.1 - szy);
                let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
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
            let mut y = opos.1 - szy;
            while y <= opos.1 + osz.1 {
                lbls[lp_idx].pos = (opos.0 + osz.0, y);
                let nbp = xlintersections(objs, lbls, candidates, objp, &mut intrsx);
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
pub fn place_labels(
    objs: &mut [Obj],
    lbls: &mut [XLabel],
    candidates: &CandidateSource,
    force: bool,
) -> i32 {
    let mut r = 0;
    for i in 0..objs.len() {
        let Some(lp_idx) = objs[i].lbl else {
            continue;
        };
        let bp = xladjust(objs, lbls, candidates, i);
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
use crate::common::iter::IteratorExt as _;
