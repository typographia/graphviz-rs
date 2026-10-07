//! xlayout.c — the overlap-expansion phase: the static `xParams`
//! (:35-41 — the C is a FILE static whose C row PERSISTS across
//! components), `WD2`/`HT2`/`RAD` (:44-65 over `X_marg`),
//! `xinit_params` (:70-92), `overlap`/`cntOverlaps` (:103-119),
//! `doRep`/`applyRep`/`applyAttr` (:122-186), `adjust` (:191-234),
//! `x_layout` (:247-293) and `fdp_xLayout` (:307-342 — the
//! overlap="n:mode" split with the LOAD-BEARING early return).

use super::layout::{Component, DerivedGraph, XParams};
use super::{Fdp, ProcessStreams};
use crate::layout::{LayoutCtx, LayoutFailure};

type Pt = (f64, f64);

/// xlayout.c:33 — `DFLT_overlap`.
const DFLT_OVERLAP: &str = "9:prism";

/// `WD2(n)` (xlayout.c:44-47) — over X_marg.
fn wd2(dg: &DerivedGraph, n: usize, marg: &crate::layout::neato::adjust::Expand) -> f64 {
    if marg.do_add {
        dg.dn[n].width / 2.0 + marg.x
    } else {
        dg.dn[n].width * marg.x / 2.0
    }
}

/// `HT2(n)` (xlayout.c:49-52).
fn ht2(dg: &DerivedGraph, n: usize, marg: &crate::layout::neato::adjust::Expand) -> f64 {
    if marg.do_add {
        dg.dn[n].height / 2.0 + marg.y
    } else {
        dg.dn[n].height * marg.y / 2.0
    }
}

/// `RAD(n)` (xlayout.c:61-65).
fn rad(dg: &DerivedGraph, n: usize, marg: &crate::layout::neato::adjust::Expand) -> f64 {
    wd2(dg, n, marg).hypot(ht2(dg, n, marg))
}

/// xlayout.c:100 — the x-phase `cool(t)`.
fn cool(x: &XParams, t: i32) -> f64 {
    x.t0 * (x.num_iters - t) as f64 / x.num_iters as f64
}

/// `overlap(p, q)` (xlayout.c:103-107) — INCLUSIVE tests.
fn overlap(dg: &DerivedGraph, p: usize, q: usize, marg: &crate::layout::neato::adjust::Expand) -> bool {
    let xdelta = (dg.dn[q].pos[0] - dg.dn[p].pos[0]).abs();
    let ydelta = (dg.dn[q].pos[1] - dg.dn[p].pos[1]).abs();
    xdelta <= wd2(dg, p, marg) + wd2(dg, q, marg) && ydelta <= ht2(dg, p, marg) + ht2(dg, q, marg)
}

/// `cntOverlaps` (xlayout.c:110-119).
fn cnt_overlaps(dg: &DerivedGraph, members: &[usize], marg: &crate::layout::neato::adjust::Expand) -> i32 {
    let mut cnt = 0i32;
    for (i, &p) in members.iter().enumerate() {
        for &q in members.iter().skip(i + 1) {
            if overlap(dg, p, q, marg) {
                cnt += 1;
            }
        }
    }
    cnt
}

/// `xinit_params` (xlayout.c:70-92) — over the STATIC xParams (C keeps
/// the row across calls; the fdp C default 0.0 NEVER overrides
/// xParams.C, so the effective constant stays 1.5).
fn xinit_params(members: &[usize], xpms: &XParams) -> f64 {
    X_PARAMS.with(|c| {
        let mut x = c.borrow_mut();
        x.k = xpms.k;
        x.num_iters = xpms.num_iters;
        x.t0 = xpms.t0;
        x.loopcnt = xpms.loopcnt;
        if xpms.c > 0.0 {
            x.c = xpms.c;
        }
        let k2 = x.k * x.k;
        if x.t0 == 0.0 {
            // :80-81 — T0 = K * sqrt(n) / 5
            x.t0 = x.k * (members.len() as f64).sqrt() / 5.0;
        }
        k2
    })
}

/// `doRep` (xlayout.c:122-149) — the same rand() coincidence loop; the
/// Mlimit zero comes AFTER the computation (:136-137, byte-equal order).
#[allow(clippy::too_many_arguments)]
fn do_rep(
    dg: &mut DerivedGraph,
    st: &Fdp,
    streams: &mut ProcessStreams,
    p: usize,
    q: usize,
    mut xdelta: f64,
    mut ydelta: f64,
    mut dist: f64,
    x_ov: f64,
    x_nonov: f64,
    marg: &crate::layout::neato::adjust::Expand,
) -> bool {
    // :127-131
    while !(dist > 0.0) {
        xdelta = 5.0 - (streams.rand.rand() % 10) as f64;
        ydelta = 5.0 - (streams.rand.rand() % 10) as f64;
        dist = xdelta.hypot(ydelta);
    }
    let ov = overlap(dg, p, q, marg);
    let mut force = if ov {
        x_ov / (dist * dist)
    } else {
        x_nonov / (dist * dist)
    };
    // :136-137 — the AFTER-the-computation Mlimit zero
    if dist > st.parms.mlimit {
        force = 0.0;
    }
    let dbg = std::env::var("W7_DEBUG_X3").is_ok();
    let pn = if dbg { Some(dg.g.node(p).name.clone()) } else { None };
    let qn = if dbg { Some(dg.g.node(q).name.clone()) } else { None };
    let (dp_, dq_) = super::layout::disp_pair(dg, p, q);
    dq_[0] += xdelta * force;
    dq_[1] += ydelta * force;
    dp_[0] -= xdelta * force;
    dp_[1] -= ydelta * force;
    if dbg {
        let t = pn.as_deref().unwrap();
        let u = qn.as_deref().unwrap();
        if t.contains("6th Edition") || u.contains("6th Edition") {
            let (tn, td) = if t.contains("6th Edition") {
                (t, dp_)
            } else {
                (u, dq_)
            };
            eprintln!("RUN|{}|{}|{:?}|{:?}", tn, u, td[0], td[1]);
        }
    }
    ov
}

/// `applyRep` (xlayout.c:154-158).
#[allow(clippy::too_many_arguments)]
fn apply_rep(
    dg: &mut DerivedGraph,
    st: &Fdp,
    streams: &mut ProcessStreams,
    p: usize,
    q: usize,
    x_ov: f64,
    x_nonov: f64,
    marg: &crate::layout::neato::adjust::Expand,
) -> bool {
    let xdelta = dg.dn[q].pos[0] - dg.dn[p].pos[0];
    let ydelta = dg.dn[q].pos[1] - dg.dn[p].pos[1];
    do_rep(
        dg, st, streams, p, q, xdelta, ydelta, xdelta.hypot(ydelta), x_ov, x_nonov, marg,
    )
}

/// `applyAttr` (xlayout.c:160-186) — OVERLAPPING pairs get force 0 (the
/// early return).
fn apply_attr(
    dg: &mut DerivedGraph,
    streams: &mut ProcessStreams,
    p: usize,
    q: usize,
    marg: &crate::layout::neato::adjust::Expand,
) {
    if overlap(dg, p, q, marg) {
        return;
    }
    let xdelta = dg.dn[q].pos[0] - dg.dn[p].pos[0];
    let ydelta = dg.dn[q].pos[1] - dg.dn[p].pos[1];
    let dist = xdelta.hypot(ydelta);
    let din = rad(dg, p, marg) + rad(dg, q, marg);
    let dout = dist - din;
    let x_k = X_PARAMS.with(|c| c.borrow().k);
    let force = dout * dout / ((x_k + din) * dist);
    let (pn, qn) = if std::env::var("W7_DEBUG_X3").is_ok() {
        (dg.g.node(p).name.clone(), dg.g.node(q).name.clone())
    } else {
        (String::new(), String::new())
    };
    if std::env::var("W7_DEBUG_X3").is_ok() && (pn.contains("6th Edition") || qn.contains("6th Edition")) {
        eprintln!(
            "ATTR|{}|{}|dist={:?}|din={:?}|f={:?}|deltas=({:?},{:?})",
            pn, qn, dist, din, force, xdelta, ydelta
        );
    }
    let (dp_, dq_) = super::layout::disp_pair(dg, p, q);
    dq_[0] -= xdelta * force;
    dq_[1] -= ydelta * force;
    dp_[0] += xdelta * force;
    dp_[1] += ydelta * force;
    if std::env::var("W7_DEBUG_X3").is_ok() {
        let (nm, d) = if pn.contains("6th Edition") { (pn, dp_) } else { (qn, dq_) };
        eprintln!("RUNA|{}|{:?}|{:?}", nm, d[0], d[1]);
    }
    let _ = streams;
}

thread_local! {
    /// the adjust-call counter for the W7_DEBUG_X2 disp dumps
    static X_DBG_I: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// xlayout.c:35-41 — `static xparams xParams = {60, 0.0, 0.3, 1.5, 0}`:
    /// the FILE static (its C row persists across components and across
    /// runs of one process — a positive -LC sticks).
    static X_PARAMS: std::cell::RefCell<XParams> = std::cell::RefCell::new(XParams {
        num_iters: 60,
        t0: 0.0,
        k: 0.3,
        c: 1.5,
        loopcnt: 0,
    });
}

/// `adjust` (xlayout.c:191-234) — returns the overlap count (0 = no move).
#[allow(clippy::too_many_arguments)]
fn adjust(
    dg: &mut DerivedGraph,
    cv: &super::tlayout::CompView,
    st: &Fdp,
    streams: &mut ProcessStreams,
    temp: f64,
    x_ov: f64,
    x_nonov: f64,
    marg: &crate::layout::neato::adjust::Expand,
) -> i32 {
    let mut overlaps = 0i32;
    let names: Vec<String> = cv
        .members
        .iter()
        .map(|&m| dg.g.node(m).name.clone())
        .collect();
    for &n in cv.members.iter() {
        dg.dn[n].disp = [0.0, 0.0];
    }
    for (idx, &n) in cv.members.iter().enumerate() {
        for &n1 in cv.members.iter().skip(idx + 1) {
            let ov = apply_rep(dg, st, streams, n, n1, x_ov, x_nonov, marg);
            overlaps += ov as i32;
        }
        // :209-211 — per OUT-edge applyAttr (NO self-loop test: the
        // overlap early-return covers coincident ends)
        for &e in cv.out.get(&n).into_iter().flatten() {
            let head = dg.g.edges[e].head;
            apply_attr(dg, streams, n, head, marg);
        }
    }
    if overlaps == 0 {
        return 0;
    }
    if std::env::var("W7_DEBUG_X2").is_ok() {
        eprintln!("DISPITER i={}", X_DBG_I.with(|c| c.get()));
        X_DBG_I.with(|c| c.set(c.get() + 1));
        for &m in cv.members.iter() {
            eprintln!(
                "D|{}|{:?}|{:?}",
                dg.g.node(m).name, dg.dn[m].disp[0], dg.dn[m].disp[1]
            );
        }
    }
    // :216-232 — the move: EXACT P_PIN skips; the (disp*temp)/len shape
    let temp2 = temp * temp;
    for &n in cv.members.iter() {
        if dg.dn[n].pinned == super::P_PIN {
            continue;
        }
        let d0 = dg.dn[n].disp[0];
        let d1 = dg.dn[n].disp[1];
        let len2 = d0 * d0 + d1 * d1;
        if len2 < temp2 {
            dg.dn[n].pos[0] += d0;
            dg.dn[n].pos[1] += d1;
        } else {
            let len = len2.sqrt();
            if std::env::var("W7_DEBUG_X2").is_ok() {
                eprintln!("LEN {} {:?} len2={:?}", names[n], len, len2);
            }
            dg.dn[n].pos[0] += d0 * temp / len;
            dg.dn[n].pos[1] += d1 * temp / len;
        }
    }
    overlaps
}

/// `x_layout` (xlayout.c:247-293).  Returns the remaining overlap count.
fn x_layout(
    dg: &mut DerivedGraph,
    cv: &super::tlayout::CompView,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
    pxpms: &XParams,
    tries: i32,
    ctx: &mut LayoutCtx,
) -> i32 {
    let nnodes = cv.members.len() as i32;
    let nedges = cv.out.values().map(|v| v.len()).sum::<usize>() as i32;
    // :251 — X_marg = sepFactor(g) (the derived graph's copied attrs)
    let sep_attr = dg.g.attr(&[], crate::cgraph::model::AttrCat::Graph, "sep").map(str::to_string);
    let esep_attr = dg.g.attr(&[], crate::cgraph::model::AttrCat::Graph, "esep").map(str::to_string);
    let mut marg = crate::layout::neato::adjust::sep_factor(sep_attr.as_deref(), esep_attr.as_deref());
    // :252-255 — doAdd values convert POINTS->INCHES
    if marg.do_add {
        marg.x = ps2inch(marg.x);
        marg.y = ps2inch(marg.y);
    }
    let marg = marg;
    let mut ov = cnt_overlaps(dg, cv.members.as_slice(), &marg);
    // :257-258 — no overlaps: THE EARLY RETURN (removeOverlapAs never
    // runs: no normalize re-run, no scale, no prism warning, no Voronoi)
    if ov == 0 {
        return 0;
    }
    let mut xpms = *pxpms;
    let k0 = xpms.k;
    let mut try_i = 0;
    let _ = try_i;
    while ov != 0 && try_i < tries {
        // :263 — xinit_params over the static row
        let k2 = xinit_params(cv.members.as_slice(), &xpms);
        let x_c = X_PARAMS.with(|c| c.borrow().c);
        let x_ov = x_c * k2;
        // :265 — X_nonov = nedges * X_ov * 2.0 / (nnodes * (nnodes - 1))
        let x_nonov = nedges as f64 * x_ov * 2.0 / (nnodes * (nnodes - 1)) as f64;
        let (x_loopcnt, x_num_iters, x_t0) = X_PARAMS.with(|c| {
            let x = c.borrow();
            (x.loopcnt, x.num_iters, x.t0)
        });
        // :275-282 — the iteration loop with the temp <= 0 break
        for i in 0..x_loopcnt {
            let temp = cool(&XParams { num_iters: x_num_iters, t0: x_t0, k: 0.0, c: 0.0, loopcnt: 0 }, i);
            if temp <= 0.0 {
                break;
            }
            if std::env::var("W7_DEBUG_X").is_ok() {
                eprintln!("XPRE|n={}|i={}|temp={:?}", nnodes, i, temp);
                for &m in cv.members.iter() {
                    eprintln!(
                        "XN|{}|{:?}|{:?}|{:?}|{:?}",
                        dg.g.node(m).name,
                        dg.dn[m].pos[0],
                        dg.dn[m].pos[1],
                        dg.dn[m].width,
                        dg.dn[m].height
                    );
                }
            }
            if std::env::var("W7_DEBUG_X2").is_ok() && i == 11 && nnodes == 41 {
                eprintln!(
                    "XPARAMS|x_ov={:?}|x_nonov={:?}|x_k={:?}|temp={:?}|marg=({:?},{:?},{})",
                    x_ov,
                    x_nonov,
                    X_PARAMS.with(|c| c.borrow().k),
                    temp,
                    marg.x,
                    marg.y,
                    marg.do_add
                );
            }
            ov = adjust(dg, cv, st, streams, temp, x_ov, x_nonov, &marg);
            if std::env::var("W7_DEBUG_X").is_ok() {
                eprintln!("XPOST|n={}|ov={}", nnodes, ov);
            }
            if ov == 0 {
                break;
            }
        }
        // :283 — the K GROWTH is on the LOCAL copy
        xpms.k += k0;
        try_i += 1;
        if std::env::var("W7_DEBUG_X").is_ok() {
            eprintln!("XTRY| try {} end ov {}", try_i, ov);
        }
    }
    let _ = ctx;
    ov
}

fn ps2inch(v: f64) -> f64 {
    v / crate::common::shape::POINTS_PER_INCH
}

/// `fdp_xLayout` (xlayout.c:307-342) — the overlap split + the
/// removeOverlapAs tail.
pub(crate) fn fdp_x_layout(
    dg: &mut DerivedGraph,
    ci: usize,
    comp: &Component,
    xpms: &mut XParams,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let cv = super::tlayout::CompView::build(dg, comp.members.as_slice());
    if std::env::var("W7_DEBUG_INIT").is_ok() {
        eprintln!("XT n={}", cv.members.len());
        for &np in cv.members.iter() {
            eprintln!(
                "XT|{}|{:?}|{:?}",
                dg.g.node(np).name, dg.dn[np].pos[0], dg.dn[np].pos[1]
            );
        }
    }
    // :309-321 — ovlp = agget(g, "overlap"); null/empty → DFLT
    let attr = dg.g.attr(&[], crate::cgraph::model::AttrCat::Graph, "overlap").map(str::to_string);
    let ovlp: String = match attr.as_deref() {
        Some(v) if !v.is_empty() => v.to_string(),
        _ => DFLT_OVERLAP.to_string(),
    };
    // :323-332 — the split: a colon at 0 or after a digit-led prefix
    let bytes = ovlp.as_bytes();
    let colon = ovlp.find(':');
    let (tries, rest): (i32, String) = match colon {
        Some(ci_pos) if ci_pos == 0 || bytes.first().is_some_and(|b| b.is_ascii_digit()) => {
            // tries = atoi(prefix) (negative clamps to 0)
            let t = crate::common::strconv::c_strtol(&ovlp[..ci_pos]).unwrap_or(0) as i32;
            (t.max(0), ovlp[ci_pos + 1..].to_string())
        }
        _ => (0, ovlp.clone()),
    };
    // :313-318/:333-338 — the Verbose traces: the documented-unported
    // channel
    let _ = ci;
    // :339-340 — THE LOAD-BEARING EARLY RETURN
    if tries != 0 && x_layout(dg, &cv, st, streams, xpms, tries, ctx) == 0 {
        return Ok(());
    }
    // :341 — removeOverlapAs(g, rest) — the landed adjust stack over the
    // component's nodes (inches positions)
    remove_overlap_as_fdp(dg, &cv, &rest, st, ctx)?;
    Ok(())
}

/// `removeOverlapAs(g, rest)` (adjust.c:985-994) over the component.
fn remove_overlap_as_fdp(
    dg: &mut DerivedGraph,
    cv: &super::tlayout::CompView,
    rest: &str,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
    let mut nodes: Vec<AdjustNode> = Vec::with_capacity(cv.members.len());
    let mut positions: Vec<Pt> = Vec::with_capacity(cv.members.len());
    for &n in cv.members.iter() {
        nodes.push(AdjustNode {
            pos: (dg.dn[n].pos[0], dg.dn[n].pos[1]),
            width_in: dg.dn[n].width,
            height_in: dg.dn[n].height,
            shape: crate::layout::neato::poly::NodeShape::Round { width_in: 0.0, height_in: 0.0, samplepoints: None, regular: false },
            is_cluster: false,
            is_lnode: false,
        });
        positions.push((dg.dn[n].pos[0], dg.dn[n].pos[1]));
    }
    // the AdjustAttrs read off the DERIVED component (only overlap/sep/K
    // ride deriveGraph's copyAttr — normalize/scale/esep/voro_margin are
    // never declared there)
    let normalize = dg.g.attr(&[], crate::cgraph::model::AttrCat::Graph, "normalize").map(str::to_string);
    let scale = dg.g.attr(&[], crate::cgraph::model::AttrCat::Graph, "scale").map(str::to_string);
    let sep = dg.g.attr(&[], crate::cgraph::model::AttrCat::Graph, "sep").map(str::to_string);
    let esep = dg.g.attr(&[], crate::cgraph::model::AttrCat::Graph, "esep").map(str::to_string);
    let voro = dg.g.attr(&[], crate::cgraph::model::AttrCat::Graph, "voro_margin").map(str::to_string);
    // normalize's reference edge: the first member with an out-edge
    let mut first_out_edge = None;
    'outer: for (pos, &n) in cv.members.iter().enumerate() {
        for e in cv.out.get(&n).into_iter().flatten() {
            let head = dg.g.edges[*e].head;
            if let (Some(hp), Some(tp)) = (
                cv.members.iter().position(|&m| m == head),
                cv.members.iter().position(|&m| m == n),
            ) {
                let _ = tp;
                first_out_edge = Some((pos, hp));
                break 'outer;
            }
        }
    }
    let attr = AdjustAttrs {
        normalize: normalize.as_deref(),
        scale: scale.as_deref(),
        sep: sep.as_deref(),
        esep: esep.as_deref(),
        voro_margin: voro.as_deref(),
        first_out_edge,
    };
    let mut diag: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let moved = adjust::remove_overlap_as(
        nodes.as_slice(),
        positions.as_mut_slice(),
        Some(rest),
        &attr,
        &mut diag,
    )?;
    for (level, text) in diag {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
    // the copy-back (updateGraph, adjust.c:976-978)
    if moved {
        for (i, &n) in cv.members.iter().enumerate() {
            dg.dn[n].pos[0] = positions[i].0;
            dg.dn[n].pos[1] = positions[i].1;
        }
    }
    let _ = st;
    Ok(())
}
