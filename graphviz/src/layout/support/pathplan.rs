//! `lib/pathplan` — the polygon router stack behind `dot`'s spline routing
//! (and the neato/fdp obstacle router), transcribed 1:1 per C file with the
//! file:line anchors in every doc comment.  The router-reachable half is
//! [`pshortestpath`] (shortest.c) + [`proutespline`] (route.c) + the solvers
//! (solvers.c) + the primitives (triang.c's `ccw`/`isdiagonal`, util.c's
//! `make_polyline`); the obstacle-visibility half (`Pobsopen`/`Pobspath`,
//! visibility.c, shortestpth.c, inpoly.c) has no dot caller — its consumers
//! are neatosplines.c:515/:619 and fdpgen/clusteredges.c:228 — and lands
//! here with the rest of the library so the port keeps one pathplan.
//!
//! # Pointer-identity modeling (the one structural deviation)
//!
//! C's `pointnlink_t` records are heap cells whose *addresses* are the
//! identity `connecttris` compares (`pnl0p->pp == pnl1p->pp`, shortest.c:368)
//! and whose `link` slot `add2dq` mutates in place (shortest.c:398).  The
//! port models a `pointnlink_t` as a [`Pnl`] value — the loaded-slot index
//! (one per kept polygon vertex, shortest.c:128-148; adjacent duplicates
//! are skipped, so equal-valued non-adjacent vertices keep separate slots
//! and stay pointer-distinct exactly like C), or one of the two stack
//! `epnls` endpoints — with the `link` slots carried in a side table
//! ([`Links`]).
//!
//! # C statics
//!
//! * route.c's `ops`/`opn`/`opl` (route.c:35-36) and shortest.c's `ops`/
//!   `opn` (:57-58) are the grown output buffers whose *contents* the
//!   caller copies out before the next call (`routespl.c:207`,
//!   shortest.c:307); the port returns owned `Vec<Pt>`s (the T5-R16 class:
//!   no Rust statics).
//! * shortest.c's `LIST(triangle_t) tris` (:55) is `LIST_CLEAR`ed at
//!   Pshortestpath entry (:105), so a local `Vec` is exact.
//! * util.c's `static LIST(Ppoint_t) ispline` (util.c:107) is
//!   `LIST_CLEAR`ed per `make_polyline` call — local `Vec`.
//!
//! # Numeric notes
//!
//! * `hypot`/`cbrt`/`atan2`/`cos`/`sin` are glibc libm calls in C; on this
//!   target Rust's `f64` methods resolve to the same system libm EXCEPT
//!   `cbrt`, which rustc lowers to compiler_builtins' pure-Rust libm port
//!   (profiled: `compiler_builtins::math::libm_math::cbrt::cbrt`, while
//!   `hypot`/`__sin_fma`/`__cos_fma`/`__ieee754_atan2_fma` are glibc
//!   symbols; the two implementations disagree in the last ULP on ~57% of
//!   the perf-corpus `solve3` inputs — the corpus gates stay ε=0 because
//!   the difference washes out in the spline arithmetic, not because the
//!   bits agree).  `solve3`'s result memo (below) is what keeps the
//!   slower Rust path off the critical section.
//! * The brief-mentioned `NOTHING`/`LP`/`FPOLYS`/`PCCA` pathplan arithmetic
//!   does not exist in 16.1.0 (verified: no such identifier under
//!   lib/pathplan) — the epsilon constants here are route.c:21-22's
//!   `EPSILON1`/`EPSILON2` and visibility.c:61's `±.0001` wind tolerance.
//! * `prerror` (shortest.c:26-27) is a raw `fprintf(stderr, "lib/pathplan/
//!   %s:%d: %s\n", …)` — not an `agerr` record; like the GV_INFO trace
//!   class (T2-R1) the port does not carry it (the failure code returns
//!   exactly as C's, and the accepted corpus never reaches these prints).

use crate::cgraph::model::Pt;
use crate::layout::{DiagLevel, Diagnostics};

/// `prerror` (shortest.c:26-27): the pathplan library's raw stderr line —
/// `fprintf(stderr, "lib/pathplan/%s:%d: %s\n", __FILE__, __LINE__, msg)`.
/// The build compiles from inside `lib/pathplan`, so `__FILE__` is the bare
/// basename; the line number is the C site's `__LINE__`.  The port records
/// it on the ordered diagnostics channel ([`DiagLevel::Raw`]) because C
/// prints at raise time, in sequence with the `agerr` records; it carries no
/// level and never affects the exit code.
fn prerror(diag: &mut Diagnostics, line: u32, msg: &str) {
    diag.record(
        DiagLevel::Raw,
        format!("lib/pathplan/shortest.c:{line}: {msg}\n"),
    );
}

// ---------------------------------------------------------------------------
// pathgeom.h
// ---------------------------------------------------------------------------

/// C `Ppoly_t`/`Ppolyline_t` (pathgeom.h:44-48) — the port drops C's
/// separate `pn` (the Vec length is it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PPoly {
    pub ps: Vec<Pt>,
}

/// C `Pedge_t` (pathgeom.h:53-55).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PEdge {
    pub a: Pt,
    pub b: Pt,
}

/// tri.h:31-35 — `ccw`'s return values.
pub const ISCCW: i32 = 1;
/// tri.h:33.
pub const ISCW: i32 = 2;
/// tri.h:34.
pub const ISON: i32 = 3;

/// vispath.h:49-50 — `Pobspath`'s poly-id sentinels.
pub const POLYID_NONE: i32 = -1111;
/// vispath.h:51.
pub const POLYID_UNKNOWN: i32 = -2222;

// ---------------------------------------------------------------------------
// triang.c
// ---------------------------------------------------------------------------

/// `ccw` (triang.c:26-30) — are the given points counter-clockwise,
/// clockwise, or co-linear?
pub fn ccw(p1: Pt, p2: Pt, p3: Pt) -> i32 {
    let d = (p1.1 - p2.1) * (p3.0 - p2.0) - (p3.1 - p2.1) * (p1.0 - p2.0);
    if d > 0.0 {
        ISCW
    } else if d < 0.0 {
        ISCCW
    } else {
        ISON
    }
}

/// `between` (triang.c:198-205) — is pb between pa and pc?
fn between(pa: Pt, pb: Pt, pc: Pt) -> bool {
    let pba = (pb.0 - pa.0, pb.1 - pa.1);
    let pca = (pc.0 - pa.0, pc.1 - pa.1);
    if ccw(pa, pb, pc) != ISON {
        return false;
    }
    pca.0 * pba.0 + pca.1 * pba.1 >= 0.0
        && pca.0 * pca.0 + pca.1 * pca.1 <= pba.0 * pba.0 + pba.1 * pba.1
}

/// `intersects` (triang.c:208-238) — line to line intersection.
fn intersects(pa: Pt, pb: Pt, pc: Pt, pd: Pt) -> bool {
    if ccw(pa, pb, pc) == ISON
        || ccw(pa, pb, pd) == ISON
        || ccw(pc, pd, pa) == ISON
        || ccw(pc, pd, pb) == ISON
    {
        if between(pa, pb, pc) || between(pa, pb, pd) || between(pc, pd, pa) || between(pc, pd, pb)
        {
            return true;
        }
        return false;
    }
    let ccw1 = i32::from(ccw(pa, pb, pc) == ISCCW);
    let ccw2 = i32::from(ccw(pa, pb, pd) == ISCCW);
    let ccw3 = i32::from(ccw(pc, pd, pa) == ISCCW);
    let ccw4 = i32::from(ccw(pc, pd, pb) == ISCCW);
    (ccw1 ^ ccw2) != 0 && (ccw3 ^ ccw4) != 0
}

/// `isdiagonal` (triang.c:241-285) — is (i, i + 2) a diagonal?  The C
/// signature's `void *pointp` + `indexer_t` pair is the closure: the caller
/// supplies `|i| points[i]` (triang.c) or `|i| *pnlps[i]->pp` (shortest.c).
pub fn isdiagonal(i: usize, ip2: usize, pointn: usize, indexer: &dyn Fn(usize) -> Pt) -> bool {
    // neighborhood test
    let ip1 = (i + 1) % pointn;
    let im1 = (i + pointn - 1) % pointn;
    // If P[i] is a convex vertex [ i+1 left of (i-1,i) ].
    let res = if ccw(indexer(im1), indexer(i), indexer(ip1)) == ISCCW {
        ccw(indexer(i), indexer(ip2), indexer(im1)) == ISCCW
            && ccw(indexer(ip2), indexer(i), indexer(ip1)) == ISCCW
    }
    // Assume (i - 1, i, i + 1) not collinear.
    else {
        ccw(indexer(i), indexer(ip2), indexer(ip1)) == ISCW
    };
    if !res {
        return false;
    }

    // check against all other edges
    for j in 0..pointn {
        let jp1 = (j + 1) % pointn;
        if !(j == i || jp1 == i || j == ip2 || jp1 == ip2)
            && intersects(indexer(i), indexer(ip2), indexer(j), indexer(jp1))
        {
            return false;
        }
    }
    true
}

/// `Ptriangulate` (triang.c:36-56) + its static `triangulate` (:58-102).
/// `fnv` receives each triangle as C's callback does.  Returns 0 on
/// success, non-zero on error (C's contract); C's `assert(pointn >= 3)`
/// fires first (live in the reference build — the loud translation).
pub fn ptriangulate(polygon: &[Pt], fnv: &mut dyn FnMut([Pt; 3])) -> i32 {
    let pointn = polygon.len();
    let mut pointp: Vec<Pt> = polygon.to_vec();
    debug_assert!(pointn >= 3, "triang.c:44 assert(pointn >= 3)");
    if triangulate_poly(&mut pointp, fnv) != 0 {
        return 1;
    }
    0
}

/// The static `triangulate` (triang.c:58-102) over the point array.
fn triangulate_poly(pointp: &mut Vec<Pt>, fnv: &mut dyn FnMut([Pt; 3])) -> i32 {
    let pointn = pointp.len();
    debug_assert!(pointn >= 3, "triang.c:60 assert(pointn >= 3)");
    if pointn > 3 {
        let mut i = 0;
        while i < pointn {
            let ip1 = (i + 1) % pointn;
            let ip2 = (i + 2) % pointn;
            if isdiagonal(i, ip2, pointn, &|k| pointp[k]) {
                let a = [pointp[i], pointp[ip1], pointp[ip2]];
                fnv(a);
                // C's `for (i = 0; i < pointn; i++) if (i != ip1) pointp[j++] = pointp[i];`
                // — remove index ip1, keep the rest in order
                let kept: Vec<Pt> = pointp
                    .iter()
                    .enumerate()
                    .filter(|&(k, _)| k != ip1)
                    .map(|(_, &p)| p)
                    .collect();
                *pointp = kept;
                return triangulate_poly(pointp, fnv);
            }
            i += 1;
        }
        return -1;
    }
    let a = [pointp[0], pointp[1], pointp[2]];
    fnv(a);
    0
}

// ---------------------------------------------------------------------------
// util.c
// ---------------------------------------------------------------------------

/// `freePath` (util.c:23-26) — the port frees by dropping; no binding.
///
/// `Ppolybarriers` (util.c:29-46) — convert polygons to barrier segments.
/// C returns 1 always (the int is a success flag); the only failure is
/// allocation, which the port cannot hit.
pub fn ppolybarriers(polys: &[&PPoly]) -> Vec<PEdge> {
    let mut bar = Vec::new();
    for pp in polys {
        for j in 0..pp.ps.len() {
            let k = if j + 1 >= pp.ps.len() { 0 } else { j + 1 };
            bar.push(PEdge {
                a: pp.ps[j],
                b: pp.ps[k],
            });
        }
    }
    bar
}

/// `make_polyline` (util.c:106-121) — convert a polyline into a spline
/// representation: each interior point tripled, the ends doubled
/// (`3*pn - 2` points; pn == 2 gives 4).
pub fn make_polyline(line: &[Pt]) -> Vec<Pt> {
    let mut ispline: Vec<Pt> = Vec::new();
    let mut i = 0usize;
    ispline.push(line[i]);
    ispline.push(line[i]);
    i += 1;
    while i + 1 < line.len() {
        ispline.push(line[i]);
        ispline.push(line[i]);
        ispline.push(line[i]);
        i += 1;
    }
    ispline.push(line[i]);
    ispline.push(line[i]);
    ispline
}

// ---------------------------------------------------------------------------
// inpoly.c
// ---------------------------------------------------------------------------

/// `in_poly` (inpoly.c:26-36) — test if a point is inside a polygon
/// (vertices in CW order for the callers' convention).
pub fn in_poly(poly: &[Pt], q: Pt) -> bool {
    let n = poly.len();
    for i in 0..n {
        let i1 = (i + n - 1) % n; // point index; i1 = i-1 mod n
        if wind(poly[i1], poly[i], q) == 1 {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// visibility.c (area2/wind/dist2 are pathutil.h's exported primitives)
// ---------------------------------------------------------------------------

/// `area2` (visibility.c:46-49) — twice the area of triangle abc.
pub fn area2(a: Pt, b: Pt, c: Pt) -> f64 {
    (a.1 - b.1) * (c.0 - b.0) - (c.1 - b.1) * (a.0 - b.0)
}

/// `wind` (visibility.c:55-62) — 1, 0, -1 if the points abc are
/// counterclockwise, collinear, or clockwise (±.0001 tolerance).
pub fn wind(a: Pt, b: Pt, c: Pt) -> i32 {
    let w = (a.1 - b.1) * (c.0 - b.0) - (c.1 - b.1) * (a.0 - b.0);
    if w > 0.0001 {
        1
    } else if w < -0.0001 {
        -1
    } else {
        0
    }
}

/// `dist2` (visibility.c:122-128).
pub fn dist2(a: Pt, b: Pt) -> f64 {
    let delx = a.0 - b.0;
    let dely = a.1 - b.1;
    delx * delx + dely * dely
}

/// `dist` (visibility.c:133-136).
fn dist(a: Pt, b: Pt) -> f64 {
    dist2(a, b).sqrt()
}

/// `inBetween` (visibility.c:67-73) — c in (a,b), assuming collinear.
fn in_between(a: Pt, b: Pt, c: Pt) -> bool {
    if a.0 != b.0 {
        (a.0 < c.0 && c.0 < b.0) || (b.0 < c.0 && c.0 < a.0)
    } else {
        (a.1 < c.1 && c.1 < b.1) || (b.1 < c.1 && c.1 < a.1)
    }
}

/// `intersect` (visibility.c:80-102) — does [c,d] block a↔b?
fn intersect(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let a_abc = wind(a, b, c);
    if a_abc == 0 && in_between(a, b, c) {
        return true;
    }
    let a_abd = wind(a, b, d);
    if a_abd == 0 && in_between(a, b, d) {
        return true;
    }
    let a_cda = wind(c, d, a);
    let a_cdb = wind(c, d, b);
    a_abc * a_abd < 0 && a_cda * a_cdb < 0
}

/// `in_cone` (visibility.c:108-117) — is b in the cone a0,a1,a2 (closed)?
fn in_cone(a0: Pt, a1: Pt, a2: Pt, b: Pt) -> bool {
    let m = wind(b, a0, a1);
    let p = wind(b, a1, a2);
    if wind(a0, a1, a2) > 0 {
        m >= 0 && p >= 0 // convex at a
    } else {
        m >= 0 || p >= 0 // reflex at a
    }
}

/// `inCone` (visibility.c:138-141).
fn in_cone_at(i: usize, j: usize, pts: &[Pt], next_pt: &[i32], prev_pt: &[i32]) -> bool {
    in_cone(
        pts[prev_pt[i] as usize],
        pts[i],
        pts[next_pt[i] as usize],
        pts[j],
    )
}

/// `clear` (visibility.c:147-162) — no polygon segment crosses [pti,ptj],
/// ignoring [start,end).
fn clear(pti: Pt, ptj: Pt, start: usize, end: usize, pts: &[Pt], next_pt: &[i32]) -> bool {
    for k in 0..start {
        if intersect(pti, ptj, pts[k], pts[next_pt[k] as usize]) {
            return false;
        }
    }
    for k in end..pts.len() {
        if intersect(pti, ptj, pts[k], pts[next_pt[k] as usize]) {
            return false;
        }
    }
    true
}

/// C `vconfig_s` (vis.h:31-40) — the visibility-graph configuration.  The
/// `vis` array2 becomes one flat row-per-vertex `Vec`; the two extra rows
/// `makePath` splices in (`wadj[V] = qvis; wadj[V + 1] = pvis;`,
/// shortestpth.c:86-88) ride the call as slices (see [`VConfig::wadj`]).
#[derive(Debug, Default, Clone)]
pub struct VConfig {
    /// vconfig_s.Npoly.
    pub npoly: i32,
    /// vconfig_s.N — number of points in the walk of the barriers.
    pub n: usize,
    /// vconfig_s.P — the barrier points.
    pub p: Vec<Pt>,
    /// vconfig_s.start — per-poly point starts, `npoly + 1` entries.
    pub start: Vec<i32>,
    /// vconfig_s.next.
    pub next: Vec<i32>,
    /// vconfig_s.prev.
    pub prev: Vec<i32>,
    /// vconfig_s.vis — the V×V visibility distances (0 = no edge), flat
    /// row-major (allocArray's layout, visibility.c:26-41).
    pub vis: Vec<f64>,
}

impl VConfig {
    /// The visibility row `k` of the extended matrix `makePath` builds
    /// (shortestpth.c:80-92): rows `0..V` are the computed matrix, row `V`
    /// is `qvis` and row `V + 1` is `pvis`.  The port passes the rows as
    /// slices to [`shortest_path`], which indexes them directly.
    fn row<'a>(&'a self, k: usize) -> &'a [f64] {
        let v = self.n;
        &self.vis[k * v..(k + 1) * v]
    }
}

/// `visibility` (visibility.c:213-217) + `compVis` (:171-206) — compute the
/// visibility graph of the barrier vertices into `conf.vis`.
pub fn visibility(conf: &mut VConfig) {
    // allocArray(conf->N, 2): the V×V zeroed matrix; the two extra rows are
    // the caller's qvis/pvis pointers in C (never allocated here)
    conf.vis = vec![0.0; conf.n * conf.n];
    let v = conf.n;
    for i in 0..v {
        // add edge between i and previ
        let previ = conf.prev[i] as usize;
        let d = dist(conf.p[i], conf.p[previ]);
        conf.vis[i * v + previ] = d;
        conf.vis[previ * v + i] = d;

        // Check remaining, earlier vertices
        let mut j: isize = if i > 0 && previ == i - 1 {
            i as isize - 2
        } else {
            i as isize - 1
        };
        while j >= 0 {
            let ju = j as usize;
            if in_cone_at(i, ju, &conf.p, &conf.next, &conf.prev)
                && in_cone_at(ju, i, &conf.p, &conf.next, &conf.prev)
                && clear(conf.p[i], conf.p[ju], v, v, &conf.p, &conf.next)
            {
                // if i and j see each other, add edge
                let d = dist(conf.p[i], conf.p[ju]);
                conf.vis[i * v + ju] = d;
                conf.vis[ju * v + i] = d;
            }
            j -= 1;
        }
    }
}

/// `polyhit` (visibility.c:224-236) — the polygon containing p, else
/// `POLYID_NONE`.
fn polyhit(conf: &VConfig, p: Pt) -> i32 {
    for i in 0..conf.npoly as usize {
        let s = conf.start[i] as usize;
        let e = conf.start[i + 1] as usize;
        if in_poly(&conf.p[s..e], p) {
            return i as i32;
        }
    }
    POLYID_NONE
}

/// `ptVis` (visibility.c:247-299) — p's visibility vector relative to the
/// barrier vertices (`V + 2` entries; the last two are zeroed).
pub fn pt_vis(conf: &VConfig, mut pp: i32, p: Pt) -> Vec<f64> {
    let v = conf.n;
    let mut vadj = vec![0.0f64; v + 2];

    if pp == POLYID_UNKNOWN {
        pp = polyhit(conf, p);
    }
    let (start, end) = if pp >= 0 {
        (
            conf.start[pp as usize] as usize,
            conf.start[pp as usize + 1] as usize,
        )
    } else {
        (v, v)
    };

    for k in 0..start {
        let pk = conf.p[k];
        if in_cone(
            conf.p[conf.prev[k] as usize],
            pk,
            conf.p[conf.next[k] as usize],
            p,
        ) && clear(p, pk, start, end, &conf.p, &conf.next)
        {
            vadj[k] = dist(p, pk);
        }
    }
    for k in start..end {
        vadj[k] = 0.0;
    }
    for k in end..v {
        let pk = conf.p[k];
        if in_cone(
            conf.p[conf.prev[k] as usize],
            pk,
            conf.p[conf.next[k] as usize],
            p,
        ) && clear(p, pk, start, end, &conf.p, &conf.next)
        {
            vadj[k] = dist(p, pk);
        }
    }
    // vadj[V] = vadj[V + 1] = 0 — the Vec is zero-initialized
    vadj
}

/// `directVis` (visibility.c:306-355) — can p and q see each other
/// directly, skipping the two associated polygons' own edges?
pub fn direct_vis(p: Pt, pp: i32, q: Pt, qp: i32, conf: &VConfig) -> bool {
    let v = conf.n;
    let (s1, e1, s2, e2) = if pp < 0 {
        if qp < 0 {
            (0, 0, 0, 0)
        } else {
            (
                0,
                0,
                conf.start[qp as usize] as usize,
                conf.start[qp as usize + 1] as usize,
            )
        }
    } else if qp < 0 {
        (
            0,
            0,
            conf.start[pp as usize] as usize,
            conf.start[pp as usize + 1] as usize,
        )
    } else if pp <= qp {
        (
            conf.start[pp as usize] as usize,
            conf.start[pp as usize + 1] as usize,
            conf.start[qp as usize] as usize,
            conf.start[qp as usize + 1] as usize,
        )
    } else {
        (
            conf.start[qp as usize] as usize,
            conf.start[qp as usize + 1] as usize,
            conf.start[pp as usize] as usize,
            conf.start[pp as usize + 1] as usize,
        )
    };

    for k in 0..s1 {
        if intersect(p, q, conf.p[k], conf.p[conf.next[k] as usize]) {
            return false;
        }
    }
    for k in e1..s2 {
        if intersect(p, q, conf.p[k], conf.p[conf.next[k] as usize]) {
            return false;
        }
    }
    for k in e2..v {
        if intersect(p, q, conf.p[k], conf.p[conf.next[k] as usize]) {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// shortestpth.c
// ---------------------------------------------------------------------------

/// `unseen` (shortestpth.c:22) — `INT_MAX` as a COORD.
const UNSEEN: f64 = i32::MAX as f64;

/// `shortestPath` (shortestpth.c:26-91) — Dijkstra over the lower-left
/// triangle of the extended `wadj` (rows: `0..V` the matrix, `V` qvis,
/// `V + 1` pvis — a row read `wadj[k][t]` with `k < t` reads `wadj[t][k]`).
/// Returns `dad`.
fn shortest_path(root: usize, target: usize, vn: usize, wadj: &[&[f64]]) -> Vec<i32> {
    let mut dad = vec![-1i32; vn];
    let mut val = vec![-UNSEEN; vn]; // C's `val` (vl + 1); the sentinel is separate
    let sentinel = -(UNSEEN + 1.0); // val[-1]
    let mut min: i32 = root as i32;

    // use (min >= 0) to fill entire tree
    while min != target as i32 {
        let k = min as usize;
        val[k] *= -1.0;
        min = -1;
        if val[k] == UNSEEN {
            val[k] = 0.0;
        }

        for t in 0..vn {
            if val[t] < 0.0 {
                // Use lower triangle
                let wkt = if k >= t { wadj[k][t] } else { wadj[t][k] };
                let newpri = -(val[k] + wkt);
                if wkt != 0.0 && val[t] < newpri {
                    val[t] = newpri;
                    dad[t] = k as i32;
                }
                // `val[t] > val[min]`: min == -1 reads the sentinel
                let min_val = if min < 0 { sentinel } else { val[min as usize] };
                if val[t] > min_val {
                    min = t as i32;
                }
            }
        }
    }
    dad
}

/// `makePath` (shortestpth.c:104-128) — the shortest-path `dad` vector from
/// p to q over the visibility graph; `dad[V] = V + 1` and `dad[V + 1] = -1`
/// terminate the walk at the root.
pub fn make_path(
    p: Pt,
    pp: i32,
    pvis: &[f64],
    q: Pt,
    qp: i32,
    qvis: &[f64],
    conf: &VConfig,
) -> Vec<i32> {
    let vn = conf.n;

    if direct_vis(p, pp, q, qp, conf) {
        let mut dad = vec![-1i32; vn + 2];
        dad[vn] = vn as i32 + 1;
        dad[vn + 1] = -1;
        return dad;
    }
    // wadj[V] = qvis; wadj[V + 1] = pvis; then shortestPath(V + 1, V, V + 2, wadj)
    let rows: Vec<&[f64]> = (0..vn)
        .map(|k| conf.row(k))
        .chain(std::iter::once(qvis))
        .chain(std::iter::once(pvis))
        .collect();
    shortest_path(vn + 1, vn, vn + 2, &rows)
}

// ---------------------------------------------------------------------------
// cvt.c
// ---------------------------------------------------------------------------

/// `Pobsopen` (cvt.c:28-87) — build the visibility configuration for the
/// obstacle polygons (CW order per vispath.h:35).  `None` is C's NULL.
pub fn pobsopen(obs: &[&PPoly]) -> Option<VConfig> {
    let n: usize = obs.iter().map(|o| o.ps.len()).sum();
    // C bails when n > INT_MAX (cvt.c:44-47); unreachable at corpus scale
    let mut rv = VConfig {
        npoly: obs.len() as i32,
        n,
        p: vec![(0.0, 0.0); n],
        start: vec![0i32; obs.len() + 1],
        next: vec![0i32; n],
        prev: vec![0i32; n],
        vis: Vec::new(),
    };
    let mut i = 0usize;
    for (poly_i, o) in obs.iter().enumerate() {
        let start = i;
        rv.start[poly_i] = start as i32;
        let end = start + o.ps.len() - 1;
        for pt_i in 0..o.ps.len() {
            rv.p[i] = o.ps[pt_i];
            rv.next[i] = i as i32 + 1;
            rv.prev[i] = i as i32 - 1;
            i += 1;
        }
        rv.next[end] = start as i32;
        rv.prev[start] = end as i32;
    }
    rv.start[obs.len()] = i as i32;
    visibility(&mut rv);
    Some(rv)
}

/// `Pobsclose` (cvt.c:89-100) — the port frees by dropping; no binding.
///
/// `Pobspath` (cvt.c:102-140) — the obstacle-avoiding polyline from p0 to
/// p1.
pub fn pobspath(config: &VConfig, p0: Pt, poly0: i32, p1: Pt, poly1: i32) -> Vec<Pt> {
    let ptvis0 = pt_vis(config, poly0, p0);
    let ptvis1 = pt_vis(config, poly1, p1);
    let dad = make_path(p0, poly0, &ptvis0, p1, poly1, &ptvis1, config);

    // C walks `for (i = dad[config->N]; i != config->N + 1; i = dad[i]) opn++;`
    let mut opn = 1usize;
    let mut i = dad[config.n];
    while i != config.n as i32 + 1 {
        opn += 1;
        i = dad[i as usize];
    }
    opn += 1;
    let mut ops = vec![(0.0, 0.0); opn];

    let mut j = opn - 1;
    ops[j] = p1;
    j -= 1;
    let mut i = dad[config.n];
    while i != config.n as i32 + 1 {
        ops[j] = config.p[i as usize];
        j -= 1;
        i = dad[i as usize];
    }
    ops[j] = p0;
    debug_assert_eq!(j, 0, "cvt.c:125 assert(j == 0)");
    ops
}

// ---------------------------------------------------------------------------
// route.c
// ---------------------------------------------------------------------------

/// route.c:21.
const EPSILON1: f64 = 1e-3;
/// route.c:22.
const EPSILON2: f64 = 1e-6;

/// C `tna_t` (route.c:24-27).
#[derive(Clone, Copy, Default)]
struct Tna {
    t: f64,
    a: [Pt; 2],
}

/// route.c:29-31.
fn distsq(a: Pt, b: Pt) -> f64 {
    ((a.0 - b.0) * (a.0 - b.0)) + ((a.1 - b.1) * (a.1 - b.1))
}

/// The grown output buffer C keeps in the file statics `ops`/`opn`/`opl`
/// (route.c:35-36) plus `reallyroutespline`'s per-call `tnas` array.  C
/// hoards both in file statics and reuses them for every edge of a run;
/// the port hosts them per layout state ([`crate::layout::dot::DotState`]
/// carries one) so the capacity survives across edges with no `static
/// mut` (P15).  Both buffers are fully rewritten before any read within a
/// call — `splinefits` appends at `opl` after writing each slot,
/// `reallyroutespline` recomputes every `tnas` entry — so reuse is
/// output-identical; the debug fill in [`proutespline`] pins that.
#[derive(Default)]
pub struct RouteScratch {
    ops: Vec<Pt>,
    opl: usize,
    tnas: Vec<Tna>,
}

impl RouteScratch {
    /// `growops` (route.c:421-429) — grow to `newopn` keeping the prefix.
    fn growops(&mut self, newopn: usize) -> i32 {
        if newopn <= self.ops.len() {
            return 0;
        }
        self.ops.resize(newopn, (0.0, 0.0));
        0
    }
}

/// `Proutespline` (route.c:70-95) — fit a spline to `input_route` without
/// touching `barriers`, honoring the two endpoint slopes.  Returns the
/// output route's points; `Err(())` is C's `-1`.
pub fn proutespline(
    barriers: &[PEdge],
    input_route: &[Pt],
    mut endpoint_slopes: [Pt; 2],
    scratch: &mut RouteScratch,
) -> Result<Vec<Pt>, ()> {
    debug_assert!(input_route.len() <= i32::MAX as usize, "route.c:77");

    // generate the splines
    endpoint_slopes[0] = normv(endpoint_slopes[0]);
    endpoint_slopes[1] = normv(endpoint_slopes[1]);
    // DEBUG pin on the reuse contract: every slot the algorithm reads is
    // written first *this call*, so poisoning the carried-over bytes with
    // NaN must not reach the result (a NaN here means a stale read — the
    // debug gates fail loudly on the splines it would produce).
    #[cfg(debug_assertions)]
    {
        for p in scratch.ops.iter_mut() {
            *p = (f64::NAN, f64::NAN);
        }
        for t in scratch.tnas.iter_mut() {
            *t = Tna { t: f64::NAN, a: [(f64::NAN, f64::NAN); 2] };
        }
    }
    scratch.opl = 0;
    if scratch.growops(4) < 0 {
        return Err(());
    }
    scratch.ops[0] = input_route[0];
    scratch.opl += 1;
    if reallyroutespline(
        barriers,
        input_route,
        endpoint_slopes[0],
        endpoint_slopes[1],
        scratch,
    ) == -1
    {
        return Err(());
    }
    let result = scratch.ops[..scratch.opl].to_vec();
    // the pin: no stale scratch byte may survive into the route
    debug_assert!(
        result.iter().all(|p| p.0.is_finite() && p.1.is_finite()),
        "route scratch read before write (t10 pin)"
    );
    Ok(result)
}

/// `reallyroutespline` (route.c:97-157).
fn reallyroutespline(
    edges: &[PEdge],
    inps: &[Pt],
    ev0: Pt,
    ev1: Pt,
    scratch: &mut RouteScratch,
) -> i32 {
    debug_assert!(!inps.is_empty(), "route.c:103 assert(inpn > 0)");
    let inpn = inps.len();
    // C reallocs this array per call (route.c:110); the port reuses the
    // scratch's capacity and rewrites every entry below.
    // (direct field accesses: `splinefits` re-borrows the whole scratch
    // below, so no long-lived `&mut scratch.tnas` binding may be held)
    scratch.tnas.clear();
    scratch.tnas.resize(inpn, Tna::default());
    scratch.tnas[0].t = 0.0;
    for i in 1..inpn {
        scratch.tnas[i].t = scratch.tnas[i - 1].t + dist_p(inps[i], inps[i - 1]);
    }
    for i in 1..inpn {
        scratch.tnas[i].t /= scratch.tnas[inpn - 1].t;
    }
    for i in 0..inpn {
        scratch.tnas[i].a[0] = scale(ev0, b1(scratch.tnas[i].t));
        scratch.tnas[i].a[1] = scale(ev1, b2(scratch.tnas[i].t));
    }
    let Some((p1, v1, p2, v2)) = mkspline(inps, &scratch.tnas, ev0, ev1) else {
        return -1;
    };
    let fit = splinefits(edges, p1, v1, p2, v2, inps, scratch);
    if fit > 0 {
        return 0;
    }
    if fit < 0 {
        return -1;
    }
    let cp1 = add(p1, scale(v1, 1.0 / 3.0));
    let cp2 = sub(p2, scale(v2, 1.0 / 3.0));
    let mut maxi: i32 = -1;
    let mut maxd = -1.0f64;
    for i in 1..inpn - 1 {
        let t = scratch.tnas[i].t;
        let p = (
            b0(t) * p1.0 + b1(t) * cp1.0 + b2(t) * cp2.0 + b3(t) * p2.0,
            b0(t) * p1.1 + b1(t) * cp1.1 + b2(t) * cp2.1 + b3(t) * p2.1,
        );
        let d = dist_p(p, inps[i]);
        if d > maxd {
            maxd = d;
            maxi = i as i32;
        }
    }
    let spliti = maxi as usize;
    let splitv1 = normv(sub(inps[spliti], inps[spliti - 1]));
    let splitv2 = normv(sub(inps[spliti + 1], inps[spliti]));
    let splitv = normv(add(splitv1, splitv2));
    if reallyroutespline(edges, &inps[..spliti + 1], ev0, splitv, scratch) < 0 {
        return -1;
    }
    if reallyroutespline(edges, &inps[spliti..], splitv, ev1, scratch) < 0 {
        return -1;
    }
    0
}

/// `mkspline` (route.c:159-198).  C's `calloc` failure arm (`return -1`) is
/// the port's `None` and is unreachable.
fn mkspline(inps: &[Pt], tnas: &[Tna], ev0: Pt, ev1: Pt) -> Option<(Pt, Pt, Pt, Pt)> {
    let inpn = inps.len();
    let mut c = [[0.0f64; 2]; 2];
    let mut x = [0.0f64; 2];

    for i in 0..inpn {
        c[0][0] += dot(tnas[i].a[0], tnas[i].a[0]);
        c[0][1] += dot(tnas[i].a[0], tnas[i].a[1]);
        c[1][0] = c[0][1];
        c[1][1] += dot(tnas[i].a[1], tnas[i].a[1]);
        let tmp = sub(
            inps[i],
            add(
                scale(inps[0], b01(tnas[i].t)),
                scale(inps[inpn - 1], b23(tnas[i].t)),
            ),
        );
        x[0] += dot(tnas[i].a[0], tmp);
        x[1] += dot(tnas[i].a[1], tmp);
    }
    let det01 = c[0][0] * c[1][1] - c[1][0] * c[0][1];
    let det0x = c[0][0] * x[1] - c[0][1] * x[0];
    let detx1 = x[0] * c[1][1] - x[1] * c[0][1];
    let mut scale0 = 0.0f64;
    let mut scale3 = 0.0f64;
    if det01.abs() >= 1e-6 {
        scale0 = detx1 / det01;
        scale3 = det0x / det01;
    }
    if det01.abs() < 1e-6 || scale0 <= 0.0 || scale3 <= 0.0 {
        let d01 = dist_p(inps[0], inps[inpn - 1]) / 3.0;
        scale0 = d01;
        scale3 = d01;
    }
    Some((
        inps[0],
        scale(ev0, scale0),
        inps[inpn - 1],
        scale(ev1, scale3),
    ))
}

/// `dist_n` (route.c:200-210) over the 4-point spline window.
fn dist_n(p: &[Pt; 4]) -> f64 {
    let mut rv = 0.0;
    for i in 1..4 {
        rv += (p[i].0 - p[i - 1].0).hypot(p[i].1 - p[i - 1].1);
    }
    rv
}

/// `splinefits` (route.c:212-281) — returns 1 (fits, appended), 0 (no),
/// -1 (memory; unreachable in the port).
fn splinefits(
    edges: &[PEdge],
    pa: Pt,
    va: Pt,
    pb: Pt,
    vb: Pt,
    inps: &[Pt],
    ops: &mut RouteScratch,
) -> i32 {
    let forceflag = i32::from(inps.len() == 2);

    let mut a = 4.0f64;
    let mut first = true;
    loop {
        let mut sps = [pa, pa, pa, pa];
        sps[1].0 = pa.0 + a * va.0 / 3.0;
        sps[1].1 = pa.1 + a * va.1 / 3.0;
        sps[2].0 = pb.0 - a * vb.0 / 3.0;
        sps[2].1 = pb.1 - a * vb.1 / 3.0;
        sps[3] = pb;

        // shortcuts (paths shorter than the shortest path) not allowed -
        // they must be outside the constraint polygon
        if first && dist_n(&sps) < (inps_len_dist(inps) - EPSILON1) {
            return 0;
        }
        first = false;

        if splineisinside(edges, &sps) {
            if ops.growops(ops.opl + 4) < 0 {
                return -1;
            }
            for pi in 1..4 {
                ops.ops[ops.opl] = sps[pi];
                ops.opl += 1;
            }
            return 1;
        }
        // is `a` 0, accounting for the precision with which it was computed
        if a < 0.005 {
            if forceflag != 0 {
                if ops.growops(ops.opl + 4) < 0 {
                    return -1;
                }
                for pi in 1..4 {
                    ops.ops[ops.opl] = sps[pi];
                    ops.opl += 1;
                }
                return 1;
            }
            break;
        }
        if a > 0.01 {
            a /= 2.0;
        } else {
            a = 0.0;
        }
    }
    0
}

/// `dist_n(inps, inpn)` (route.c:241) — the polyline length.
fn inps_len_dist(inps: &[Pt]) -> f64 {
    let mut rv = 0.0;
    for i in 1..inps.len() {
        rv += (inps[i].0 - inps[i - 1].0).hypot(inps[i].1 - inps[i - 1].1);
    }
    rv
}

/// `splineisinside` (route.c:283-312).
fn splineisinside(edges: &[PEdge], sps: &[Pt; 4]) -> bool {
    let mut roots = [0.0f64; 4];
    for edge in edges {
        let lps = [edge.a, edge.b];
        let rootn = splineintersectsline(sps, &lps, &mut roots);
        if rootn == 4 {
            continue;
        }
        for rooti in 0..rootn as usize {
            if roots[rooti] < EPSILON2 || roots[rooti] > 1.0 - EPSILON2 {
                continue;
            }
            let t = roots[rooti];
            let td = t * t * t;
            let tc = 3.0 * t * t * (1.0 - t);
            let tb = 3.0 * t * (1.0 - t) * (1.0 - t);
            let ta = (1.0 - t) * (1.0 - t) * (1.0 - t);
            let ip = (
                ta * sps[0].0 + tb * sps[1].0 + tc * sps[2].0 + td * sps[3].0,
                ta * sps[0].1 + tb * sps[1].1 + tc * sps[2].1 + td * sps[3].1,
            );
            if distsq(ip, lps[0]) < EPSILON1 || distsq(ip, lps[1]) < EPSILON1 {
                continue;
            }
            return false;
        }
    }
    true
}

/// `splineintersectsline` (route.c:314-392) — returns the root count (4 =
/// C's coincident/degenerate sentinel).
fn splineintersectsline(sps: &[Pt; 4], lps: &[Pt; 2], roots: &mut [f64; 4]) -> i32 {
    let mut scoeff = [0.0f64; 4];
    let xcoeff = [lps[0].0, lps[1].0 - lps[0].0];
    let ycoeff = [lps[0].1, lps[1].1 - lps[0].1];
    let mut rootn = 0i32;
    if xcoeff[1] == 0.0 {
        if ycoeff[1] == 0.0 {
            points2coeff(sps[0].0, sps[1].0, sps[2].0, sps[3].0, &mut scoeff);
            scoeff[0] -= xcoeff[0];
            let (xrootn, xroots) = solve3(&scoeff);
            points2coeff(sps[0].1, sps[1].1, sps[2].1, sps[3].1, &mut scoeff);
            scoeff[0] -= ycoeff[0];
            let (yrootn, yroots) = solve3(&scoeff);
            if xrootn == 4 {
                if yrootn == 4 {
                    return 4;
                }
                for j in 0..yrootn as usize {
                    addroot(yroots[j], roots, &mut rootn);
                }
            } else if yrootn == 4 {
                for i in 0..xrootn as usize {
                    addroot(xroots[i], roots, &mut rootn);
                }
            } else {
                for i in 0..xrootn as usize {
                    for j in 0..yrootn as usize {
                        if xroots[i] == yroots[j] {
                            addroot(xroots[i], roots, &mut rootn);
                        }
                    }
                }
            }
            rootn
        } else {
            points2coeff(sps[0].0, sps[1].0, sps[2].0, sps[3].0, &mut scoeff);
            scoeff[0] -= xcoeff[0];
            let (xrootn, xroots) = solve3(&scoeff);
            if xrootn == 4 {
                return 4;
            }
            for i in 0..xrootn as usize {
                let tv = xroots[i];
                if (0.0..=1.0).contains(&tv) {
                    points2coeff(sps[0].1, sps[1].1, sps[2].1, sps[3].1, &mut scoeff);
                    let sv = scoeff[0] + tv * (scoeff[1] + tv * (scoeff[2] + tv * scoeff[3]));
                    let sv = (sv - ycoeff[0]) / ycoeff[1];
                    if (0.0..=1.0).contains(&sv) {
                        addroot(tv, roots, &mut rootn);
                    }
                }
            }
            rootn
        }
    } else {
        let rat = ycoeff[1] / xcoeff[1];
        points2coeff(
            sps[0].1 - rat * sps[0].0,
            sps[1].1 - rat * sps[1].0,
            sps[2].1 - rat * sps[2].0,
            sps[3].1 - rat * sps[3].0,
            &mut scoeff,
        );
        scoeff[0] += rat * xcoeff[0] - ycoeff[0];
        let (xrootn, xroots) = solve3(&scoeff);
        if xrootn == 4 {
            return 4;
        }
        for i in 0..xrootn as usize {
            let tv = xroots[i];
            if (0.0..=1.0).contains(&tv) {
                points2coeff(sps[0].0, sps[1].0, sps[2].0, sps[3].0, &mut scoeff);
                let sv = scoeff[0] + tv * (scoeff[1] + tv * (scoeff[2] + tv * scoeff[3]));
                let sv = (sv - xcoeff[0]) / xcoeff[1];
                if (0.0..=1.0).contains(&sv) {
                    addroot(tv, roots, &mut rootn);
                }
            }
        }
        rootn
    }
}

/// `points2coeff` (route.c:394-401).
fn points2coeff(v0: f64, v1: f64, v2: f64, v3: f64, coeff: &mut [f64]) {
    coeff[3] = v3 + 3.0 * v1 - (v0 + 3.0 * v2);
    coeff[2] = 3.0 * v0 + 3.0 * v2 - 6.0 * v1;
    coeff[1] = 3.0 * (v1 - v0);
    coeff[0] = v0;
}

/// `addroot` (route.c:403-407).
fn addroot(root: f64, roots: &mut [f64; 4], rootnp: &mut i32) {
    if (0.0..=1.0).contains(&root) {
        roots[*rootnp as usize] = root;
        *rootnp += 1;
    }
}

/// `normv` (route.c:409-419).
fn normv(mut v: Pt) -> Pt {
    let mut d = v.0 * v.0 + v.1 * v.1;
    if d > 1e-6 {
        d = d.sqrt();
        v.0 /= d;
        v.1 /= d;
    }
    v
}

/// route.c:431-460 — the little vector helpers.
fn add(p1: Pt, p2: Pt) -> Pt {
    (p1.0 + p2.0, p1.1 + p2.1)
}

fn sub(p1: Pt, p2: Pt) -> Pt {
    (p1.0 - p2.0, p1.1 - p2.1)
}

fn dist_p(p1: Pt, p2: Pt) -> f64 {
    let dx = p2.0 - p1.0;
    let dy = p2.1 - p1.1;
    dx.hypot(dy)
}

fn scale(p: Pt, c: f64) -> Pt {
    (p.0 * c, p.1 * c)
}

fn dot(p1: Pt, p2: Pt) -> f64 {
    p1.0 * p2.0 + p1.1 * p2.1
}

/// route.c:462-495 — the Bernstein basis and its combined forms.
fn b0(t: f64) -> f64 {
    let tmp = 1.0 - t;
    tmp * tmp * tmp
}

fn b1(t: f64) -> f64 {
    let tmp = 1.0 - t;
    3.0 * t * tmp * tmp
}

fn b2(t: f64) -> f64 {
    let tmp = 1.0 - t;
    3.0 * t * t * tmp
}

fn b3(t: f64) -> f64 {
    t * t * t
}

fn b01(t: f64) -> f64 {
    let tmp = 1.0 - t;
    tmp * tmp * (tmp + 3.0 * t)
}

fn b23(t: f64) -> f64 {
    let tmp = 1.0 - t;
    t * t * (3.0 * tmp + t)
}

// ---------------------------------------------------------------------------
// solvers.c
// ---------------------------------------------------------------------------

/// solvers.c:18.
const EPS: f64 = 1e-7;

/// solvers.c:20.
fn aeq0(x: f64) -> bool {
    x < EPS && x > -EPS
}

/// The `solve3` memo: direct-mapped, `2^14` lines, process-lifetime
/// (single-threaded by RULEBOOK §1, so the TLS cell is uncontended).
struct Solve3Line {
    valid: bool,     // line valid (initial zero-fill is not)
    key: [u64; 4],   // the raw coefficient bit patterns
    rootn: i32,
    roots: [f64; 3],
}
const SOLVE3_MEMO_BITS: u32 = 14;
thread_local! {
    static MEMO: std::cell::RefCell<Vec<Solve3Line>> = std::cell::RefCell::new(
        std::iter::repeat_with(|| Solve3Line {
            valid: false,
            key: [0; 4],
            rootn: 0,
            roots: [0.0; 3],
        })
        .take(1 << SOLVE3_MEMO_BITS)
        .collect(),
    );
}

/// `solve3` (solvers.c:23-69) — the cubic solver; returns the root count
/// (4 = degenerate per `solve1`) and up to three roots.  C writes the
/// roots through the out-array; the port returns them by value.
///
/// # PERF(port): the direct-mapped result memo
///
/// `solve3` is a pure function of the four coefficient bit patterns, and
/// spline routing re-feeds it the *same* coefficients many times per graph
/// (grid-regular layouts route many edges through identical relative
/// geometry; measured on the perf corpus: 92% repeat coefficient
/// 4-tuples on wideflat-m, 20-73% on the other nine files).  The memo is a
/// direct-mapped array keyed on the raw coefficient bits — no hash
/// container, no iteration, never on an enumeration path (RULEBOOK §1),
/// and a hit returns exactly the bits a fresh computation would, so
/// output bytes are untouched by construction.  Miss cost is one hash +
/// one 32-byte compare + one store; measured hit rates ≥ 91% at 2^14
/// lines across the perf corpus traces.
pub fn solve3(coeff: &[f64]) -> (i32, [f64; 3]) {
    let k0 = coeff[0].to_bits();
    let k1 = coeff[1].to_bits();
    let k2 = coeff[2].to_bits();
    let k3 = coeff[3].to_bits();
    // splitmix64 finalizer over the XOR-fold of the four coefficient words
    // (deterministic; no ordering semantics attach to the index).
    let mut h = k0 ^ k1 ^ k2 ^ k3;
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    let idx = (h & ((1 << SOLVE3_MEMO_BITS) - 1)) as usize;
    MEMO.with(|m| {
        let mut m = m.borrow_mut();
        let line = &mut m[idx];
        if line.valid && line.key == [k0, k1, k2, k3] {
            return (line.rootn, line.roots);
        }
        let (rootn, roots) = solve3_cold(coeff);
        line.valid = true;
        line.key = [k0, k1, k2, k3];
        line.rootn = rootn;
        line.roots = roots;
        (rootn, roots)
    })
}

/// The unaugmented `solvers.c:23-69` body (the memo's compute path).
fn solve3_cold(coeff: &[f64]) -> (i32, [f64; 3]) {
    let (a, b, c, d) = (coeff[3], coeff[2], coeff[1], coeff[0]);
    let mut roots = [0.0f64; 3];
    if aeq0(a) {
        return solve2(coeff);
    }
    let b_over_3a = b / (3.0 * a);
    let c_over_a = c / a;
    let d_over_a = d / a;

    let mut p = b_over_3a * b_over_3a;
    let q = 2.0 * b_over_3a * p - b_over_3a * c_over_a + d_over_a;
    p = c_over_a / 3.0 - p;
    let disc = q * q + 4.0 * p * p * p;

    let rootn;
    if disc < 0.0 {
        let r = 0.5 * (-disc + q * q).sqrt();
        let theta = (-disc).sqrt().atan2(-q);
        let temp = 2.0 * r.cbrt();
        roots[0] = temp * (theta / 3.0).cos();
        roots[1] = temp * ((theta + std::f64::consts::PI + std::f64::consts::PI) / 3.0).cos();
        roots[2] = temp * ((theta - std::f64::consts::PI - std::f64::consts::PI) / 3.0).cos();
        rootn = 3;
    } else {
        let alpha = 0.5 * (disc.sqrt() - q);
        let beta = -q - alpha;
        roots[0] = alpha.cbrt() + beta.cbrt();
        if disc > 0.0 {
            rootn = 1;
        } else {
            roots[1] = -0.5 * roots[0];
            roots[2] = -0.5 * roots[0];
            rootn = 3;
        }
    }

    for i in 0..rootn as usize {
        roots[i] -= b_over_3a;
    }
    (rootn, roots)
}

/// `solve2` (solvers.c:72-94).
fn solve2(coeff: &[f64]) -> (i32, [f64; 3]) {
    let (a, b, c) = (coeff[2], coeff[1], coeff[0]);
    let mut roots = [0.0f64; 3];
    if aeq0(a) {
        return solve1(coeff);
    }
    let b_over_2a = b / (2.0 * a);
    let c_over_a = c / a;

    let disc = b_over_2a * b_over_2a - c_over_a;
    if disc < 0.0 {
        return (0, roots);
    } else if disc > 0.0 {
        roots[0] = -b_over_2a + disc.sqrt();
        roots[1] = -2.0 * b_over_2a - roots[0];
        return (2, roots);
    }
    roots[0] = -b_over_2a;
    (1, roots)
}

/// `solve1` (solvers.c:97-113).
fn solve1(coeff: &[f64]) -> (i32, [f64; 3]) {
    let (a, b) = (coeff[1], coeff[0]);
    let mut roots = [0.0f64; 3];
    if aeq0(a) {
        if aeq0(b) {
            return (4, roots);
        }
        return (0, roots);
    }
    roots[0] = -b / a;
    (1, roots)
}

// ---------------------------------------------------------------------------
// shortest.c — Pshortestpath
// ---------------------------------------------------------------------------

/// shortest.c:23.
const DQ_FRONT: i32 = 1;
/// shortest.c:24.
const DQ_BACK: i32 = 2;

/// SIZE_MAX's role in the C text (the `right_index` sentinel and the
/// end-of-path markers).
const SIZE_MAX: usize = usize::MAX;

/// A `pointnlink_t` as a value (module docs): a loaded-slot index, or one
/// of the two stack endpoints `eps[0]`/`eps[1]`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pnl {
    Poly(usize),
    Ep(usize),
}

/// The `link` slots `add2dq` writes through the pointnlink records
/// (shortest.c:395-407): one per loaded slot plus one per endpoint.  The
/// load loop pre-seeds each slot's link with its own record
/// (`pnls[pnll].link = &pnls[pnll % polyp->pn]`, shortest.c:134/:143).
#[derive(Default)]
struct Links {
    poly: Vec<Option<Pnl>>,
    ep: [Option<Pnl>; 2],
}

impl Links {
    fn get(&self, p: Pnl) -> Option<Pnl> {
        match p {
            Pnl::Poly(i) => self.poly[i],
            Pnl::Ep(i) => self.ep[i],
        }
    }

    fn set(&mut self, p: Pnl, link: Option<Pnl>) {
        match p {
            Pnl::Poly(i) => self.poly[i] = link,
            Pnl::Ep(i) => self.ep[i] = link,
        }
    }
}

/// C `tedge_t` (shortest.c:39-43).
#[derive(Clone, Copy)]
struct TEdge {
    pnl0p: Pnl,
    pnl1p: Pnl,
    right_index: usize,
}

/// C `triangle_t` (shortest.c:45-48).
#[derive(Clone, Copy)]
struct Triangle {
    mark: i32,
    e: [TEdge; 3],
}

/// C `deque_t` (shortest.c:50-53).
struct Deque {
    pnlps: Vec<Option<Pnl>>,
    pnlpn: usize,
    fpnlpi: usize,
    lpnlpi: usize,
    apex: usize,
}

/// `Pshortestpath` (shortest.c:83-314) — the shortest path inside `polyp`
/// between `eps`.  `Ok(points)` is C's 0 + output route; `Err(())` is C's
/// negative return (`-1` bad input / `-2` allocation — every caller tests
/// `< 0`).
pub fn pshortestpath(
    diag: &mut Diagnostics,
    polyp: &[Pt],
    eps: [Pt; 2],
) -> Result<Vec<Pt>, ()> {
    let pn = polyp.len();

    // The loaded slot list: C builds pnls/pnlps by walking the polygon in
    // rotation order (reversed when the polygon is not CCW), skipping
    // adjacent duplicates (shortest.c:126-148).  `links.poly[i]` is
    // pnls[i].link's self-seed.
    let mut links = Links {
        poly: vec![None; pn],
        ep: [None; 2],
    };
    let mut tris: Vec<Triangle> = Vec::new();

    let mut dq = Deque {
        pnlps: vec![None; pn * 2],
        pnlpn: pn * 2,
        fpnlpi: 0,
        lpnlpi: 0,
        apex: 0,
    };
    dq.fpnlpi = dq.pnlpn / 2;
    dq.lpnlpi = dq.fpnlpi - 1;

    // make sure polygon is CCW and load pnls array
    let mut minx = f64::MAX;
    let mut minpi = SIZE_MAX;
    for (pi, &p) in polyp.iter().enumerate() {
        if minx > p.0 {
            minx = p.0;
            minpi = pi;
        }
    }
    let p2 = polyp[minpi];
    let p1 = polyp[if minpi == 0 { pn - 1 } else { minpi - 1 }];
    let p3 = polyp[(minpi + 1) % pn];
    let reversed = (p1.0 == p2.0 && p2.0 == p3.0 && p3.1 > p2.1) || ccw(p1, p2, p3) != ISCCW;
    let order: Vec<usize> = if reversed {
        (0..pn).rev().collect()
    } else {
        (0..pn).collect()
    };
    let mut loaded: Vec<usize> = Vec::with_capacity(pn);
    for &pi in &order {
        let dup_with_prev = if reversed {
            pi < pn - 1 && polyp[pi] == polyp[pi + 1]
        } else {
            pi > 0 && polyp[pi] == polyp[pi - 1]
        };
        if dup_with_prev {
            continue;
        }
        loaded.push(pi);
        links.poly[loaded.len() - 1] = Some(Pnl::Poly(loaded.len() - 1));
    }
    let pnll = loaded.len();
    let pp_of = |p: Pnl| -> Pt {
        match p {
            Pnl::Poly(i) => polyp[loaded[i]],
            Pnl::Ep(i) => eps[i],
        }
    };
    let coord_of_record = |record: usize| -> Pt { polyp[loaded[record]] };

    // generate list of triangles
    if triangulate_slots(diag, &mut tris, pnll, &coord_of_record) != 0 {
        return Err(());
    }

    // connect all pairs of triangles that share an edge
    for trii in 0..tris.len() {
        for trij in trii + 1..tris.len() {
            connecttris(&mut tris, trii, trij);
        }
    }

    // find first and last triangles
    let mut trii = 0usize;
    while trii < tris.len() && !pointintri(&tris, trii, &pp_of, eps[0]) {
        trii += 1;
    }
    if trii == tris.len() {
        prerror(diag, 182, "source point not in any triangle");
        return Err(());
    }
    let ftrii = trii;
    let mut trii = 0usize;
    while trii < tris.len() && !pointintri(&tris, trii, &pp_of, eps[1]) {
        trii += 1;
    }
    if trii == tris.len() {
        prerror(diag, 193, "destination point not in any triangle");
        return Err(());
    }
    let ltrii = trii;

    // mark the strip of triangles from eps[0] to eps[1]
    if !marktripath(&mut tris, ftrii, ltrii) {
        // a straight line is better than failing (shortest.c:202-214)
        prerror(diag, 203, "cannot find triangle path");
        return Ok(vec![eps[0], eps[1]]);
    }

    // if endpoints in same triangle, use a single line
    if ftrii == ltrii {
        return Ok(vec![eps[0], eps[1]]);
    }

    // build funnel and shortest path linked list (in add2dq)
    let epnl0 = Pnl::Ep(0);
    let epnl1 = Pnl::Ep(1);
    add2dq(&mut dq, &mut links, DQ_FRONT, epnl0);
    dq.apex = dq.fpnlpi;
    let mut trii = ftrii;
    while trii != SIZE_MAX {
        tris[trii].mark = 2;
        let trip_e = tris[trii].e;

        // find the left and right points of the exiting edge
        let mut ei = 0usize;
        while ei < 3
            && !(trip_e[ei].right_index != SIZE_MAX && tris[trip_e[ei].right_index].mark == 1)
        {
            ei += 1;
        }
        let (lpnlp, rpnlp);
        if ei == 3 {
            // in last triangle
            if ccw(
                eps[1],
                pp_of(dq.pnlps[dq.fpnlpi].expect("dq front set")),
                pp_of(dq.pnlps[dq.lpnlpi].expect("dq back set")),
            ) == ISCCW
            {
                lpnlp = dq.pnlps[dq.lpnlpi].expect("dq back set");
                rpnlp = epnl1;
            } else {
                lpnlp = epnl1;
                rpnlp = dq.pnlps[dq.lpnlpi].expect("dq back set");
            }
        } else {
            let pnlp = trip_e[(ei + 1) % 3].pnl1p;
            if ccw(
                pp_of(trip_e[ei].pnl0p),
                pp_of(pnlp),
                pp_of(trip_e[ei].pnl1p),
            ) == ISCCW
            {
                lpnlp = trip_e[ei].pnl1p;
                rpnlp = trip_e[ei].pnl0p;
            } else {
                lpnlp = trip_e[ei].pnl0p;
                rpnlp = trip_e[ei].pnl1p;
            }
        }

        // update deque
        if trii == ftrii {
            add2dq(&mut dq, &mut links, DQ_BACK, lpnlp);
            add2dq(&mut dq, &mut links, DQ_FRONT, rpnlp);
        } else if dq.pnlps[dq.fpnlpi].expect("front set") != rpnlp
            && dq.pnlps[dq.lpnlpi].expect("back set") != rpnlp
        {
            // add right point to deque
            let splitindex = finddqsplit(&dq, &pp_of, rpnlp);
            splitdq(&mut dq, DQ_BACK, splitindex);
            add2dq(&mut dq, &mut links, DQ_FRONT, rpnlp);
            // if the split is behind the apex, then reset apex
            if splitindex > dq.apex {
                dq.apex = splitindex;
            }
        } else {
            // add left point to deque
            let splitindex = finddqsplit(&dq, &pp_of, lpnlp);
            splitdq(&mut dq, DQ_FRONT, splitindex);
            add2dq(&mut dq, &mut links, DQ_BACK, lpnlp);
            // if the split is in front of the apex, then reset apex
            if splitindex < dq.apex {
                dq.apex = splitindex;
            }
        }
        trii = SIZE_MAX;
        for ei in 0..3 {
            if trip_e[ei].right_index != SIZE_MAX && tris[trip_e[ei].right_index].mark == 1 {
                trii = trip_e[ei].right_index;
                break;
            }
        }
    }

    // walk the linked list from eps[1], fill ops in reverse
    // (shortest.c:298-309)
    let mut count = 0usize;
    let mut pnlp = Some(epnl1);
    while let Some(p) = pnlp {
        count += 1;
        pnlp = links.get(p);
    }
    let mut ops = vec![(0.0, 0.0); count];
    let mut i = count - 1;
    let mut pnlp = Some(epnl1);
    while let Some(p) = pnlp {
        ops[i] = pp_of(p);
        if i == 0 {
            break;
        }
        i -= 1;
        pnlp = links.get(p);
    }
    Ok(ops)
}

/// `triangulate` (shortest.c:317-341) over the loaded records.  `points` is
/// C's `pointnlink_t **` working array — the record ids in load order,
/// shifted in place as ears are clipped — and a record's `pp` never
/// changes (fixed at load time), so `loadtriangle` records the working
/// array's record ids verbatim and `coords` resolves a record to its
/// vertex.
fn triangulate_slots(
    diag: &mut Diagnostics,
    tris: &mut Vec<Triangle>,
    point_count: usize,
    coords: &dyn Fn(usize) -> Pt,
) -> i32 {
    let mut points: Vec<usize> = (0..point_count).collect();
    triangulate_slots_rec(diag, tris, &mut points, coords)
}

fn triangulate_slots_rec(
    diag: &mut Diagnostics,
    tris: &mut Vec<Triangle>,
    points: &mut Vec<usize>,
    coords: &dyn Fn(usize) -> Pt,
) -> i32 {
    let point_count = points.len();
    if point_count > 3 {
        let mut pnli = 0usize;
        while pnli < point_count {
            let pnlip1 = (pnli + 1) % point_count;
            let pnlip2 = (pnli + 2) % point_count;
            let indexer = |k: usize| coords(points[k]);
            if isdiagonal(pnli, pnlip2, point_count, &indexer) {
                if loadtriangle(
                    tris,
                    Pnl::Poly(points[pnli]),
                    Pnl::Poly(points[pnlip1]),
                    Pnl::Poly(points[pnlip2]),
                ) != 0
                {
                    return -1;
                }
                // C's shift: `for (pnli = pnlip1; pnli < point_count - 1;
                //  pnli++) points[pnli] = points[pnli + 1];` — drops the
                // record at pnlip1, keeps the rest in order
                let mut j = pnlip1;
                while j < point_count - 1 {
                    points[j] = points[j + 1];
                    j += 1;
                }
                points.truncate(point_count - 1);
                return triangulate_slots_rec(diag, tris, points, coords);
            }
            pnli += 1;
        }
        prerror(diag, 333, "triangulation failed");
        0
    } else if loadtriangle(
        tris,
        Pnl::Poly(points[0]),
        Pnl::Poly(points[1]),
        Pnl::Poly(points[2]),
    ) != 0
    {
        -1
    } else {
        0
    }
}

/// `loadtriangle` (shortest.c:343-357).
fn loadtriangle(tris: &mut Vec<Triangle>, pnlap: Pnl, pnlbp: Pnl, pnlcp: Pnl) -> i32 {
    let trip = Triangle {
        mark: 0,
        e: [
            TEdge {
                pnl0p: pnlap,
                pnl1p: pnlbp,
                right_index: SIZE_MAX,
            },
            TEdge {
                pnl0p: pnlbp,
                pnl1p: pnlcp,
                right_index: SIZE_MAX,
            },
            TEdge {
                pnl0p: pnlcp,
                pnl1p: pnlap,
                right_index: SIZE_MAX,
            },
        ],
    };
    tris.push(trip); // LIST_TRY_APPEND's realloc cannot fail here
    0
}

/// `connecttris` (shortest.c:360-375) — connect a pair of triangles at
/// their common edge (if any).  The `pp` pointer comparisons are record
/// identities (module docs).
fn connecttris(tris: &mut [Triangle], tri1: usize, tri2: usize) {
    for ei in 0..3 {
        for ej in 0..3 {
            let (e1, e2) = (tris[tri1].e[ei], tris[tri2].e[ej]);
            if (e1.pnl0p == e2.pnl0p && e1.pnl1p == e2.pnl1p)
                || (e1.pnl0p == e2.pnl1p && e1.pnl1p == e2.pnl0p)
            {
                tris[tri1].e[ei].right_index = tri2;
                tris[tri2].e[ej].right_index = tri1;
            }
        }
    }
}

/// `marktripath` (shortest.c:378-392) — find and mark path from trii to
/// trij.
fn marktripath(tris: &mut [Triangle], trii: usize, trij: usize) -> bool {
    if tris[trii].mark != 0 {
        return false;
    }
    tris[trii].mark = 1;
    if trii == trij {
        return true;
    }
    for ei in 0..3 {
        let right = tris[trii].e[ei].right_index;
        if right != SIZE_MAX && marktripath(tris, right, trij) {
            return true;
        }
    }
    tris[trii].mark = 0;
    false
}

/// `add2dq` (shortest.c:395-407) — add a new point to the deque, either
/// front or back, wiring the shortest-path link through the current slot.
fn add2dq(dq: &mut Deque, links: &mut Links, side: i32, pnlp: Pnl) {
    if side == DQ_FRONT {
        if dq.lpnlpi >= dq.fpnlpi {
            links.set(pnlp, dq.pnlps[dq.fpnlpi]); // shortest path links
        }
        dq.fpnlpi -= 1;
        dq.pnlps[dq.fpnlpi] = Some(pnlp);
    } else {
        if dq.lpnlpi >= dq.fpnlpi {
            links.set(pnlp, dq.pnlps[dq.lpnlpi]); // shortest path links
        }
        dq.lpnlpi += 1;
        dq.pnlps[dq.lpnlpi] = Some(pnlp);
    }
}

/// `splitdq` (shortest.c:409-414).
fn splitdq(dq: &mut Deque, side: i32, index: usize) {
    if side == DQ_FRONT {
        dq.lpnlpi = index;
    } else {
        dq.fpnlpi = index;
    }
}

/// `finddqsplit` (shortest.c:416-424).
fn finddqsplit(dq: &Deque, pp_of: &dyn Fn(Pnl) -> Pt, pnlp: Pnl) -> usize {
    let mut index = dq.fpnlpi;
    while index < dq.apex {
        let a = pp_of(dq.pnlps[index + 1].expect("dq slot"));
        let b = pp_of(dq.pnlps[index].expect("dq slot"));
        if ccw(a, b, pp_of(pnlp)) == ISCCW {
            return index;
        }
        index += 1;
    }
    let mut index = dq.lpnlpi;
    while index > dq.apex {
        let a = pp_of(dq.pnlps[index - 1].expect("dq slot"));
        let b = pp_of(dq.pnlps[index].expect("dq slot"));
        if ccw(a, b, pp_of(pnlp)) == ISCW {
            return index;
        }
        index -= 1;
    }
    dq.apex
}

/// `pointintri` (shortest.c:426-434).
fn pointintri(tris: &[Triangle], trii: usize, pp_of: &dyn Fn(Pnl) -> Pt, pp: Pt) -> bool {
    let mut sum = 0;
    for ei in 0..3 {
        let e = tris[trii].e[ei];
        if ccw(pp_of(e.pnl0p), pp_of(e.pnl1p), pp) != ISCW {
            sum += 1;
        }
    }
    sum == 3 || sum == 0
}

// ---------------------------------------------------------------------------
// unit pins — hand-built cases against C behavior read off the sources
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    /// triang.c:26-30 — the orientation triple.  C's `d > 0 → ISCW`: the
    /// library's "CCW" polygon order is what `ccw` names ISCCW (d < 0),
    /// i.e. mathematically clockwise — shortest.c:127's loader keeps order
    /// iff `ccw(p1,p2,p3) == ISCCW`.
    #[test]
    fn ccw_orientations() {
        assert_eq!(ccw((0.0, 0.0), (1.0, 0.0), (1.0, 1.0)), ISCW);
        assert_eq!(ccw((0.0, 0.0), (1.0, 1.0), (1.0, 0.0)), ISCCW);
        assert_eq!(ccw((0.0, 0.0), (1.0, 1.0), (2.0, 2.0)), ISON);
    }

    /// triang.c:241-285 — a square in C's "CCW" (mathematically clockwise)
    /// order: (0, 2) and (1, 3) are the two diagonals.
    #[test]
    fn isdiagonal_on_a_square() {
        let sq = [(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0)];
        let idx = |k: usize| sq[k];
        assert!(isdiagonal(0, 2, 4, &idx));
        assert!(isdiagonal(1, 3, 4, &idx));
    }

    /// triang.c:198-238 — the intersection helper's collinear arm.
    #[test]
    fn intersects_touch_and_cross() {
        assert!(intersects((0.0, 0.0), (10.0, 0.0), (5.0, 0.0), (5.0, 9.0)));
        assert!(!intersects((0.0, 0.0), (10.0, 0.0), (5.0, 1.0), (5.0, 9.0)));
        // collinear containment counts (between arm)
        assert!(intersects((0.0, 0.0), (10.0, 0.0), (2.0, 0.0), (3.0, 0.0)));
    }

    /// util.c:106-121 — the interior tripling.
    #[test]
    fn make_polyline_triples_interior_points() {
        let line = [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 0.0)];
        let spl = make_polyline(&line);
        assert_eq!(spl.len(), 10);
        assert_eq!(spl[0], (0.0, 0.0));
        assert_eq!(spl[1], (0.0, 0.0));
        assert_eq!((spl[2], spl[3], spl[4]), ((1.0, 0.0), (1.0, 0.0), (1.0, 0.0)));
        assert_eq!((spl[5], spl[6], spl[7]), ((2.0, 0.0), (2.0, 0.0), (2.0, 0.0)));
        assert_eq!((spl[8], spl[9]), ((3.0, 0.0), (3.0, 0.0)));
        // pn == 2 → the 4-point straight form
        let two = make_polyline(&[(0.0, 0.0), (5.0, 5.0)]);
        assert_eq!(two.len(), 4);
    }

    /// solvers.c:23-69 — a cubic with known roots: (t - 0.25)(t - 0.5)(t - 0.75)
    /// = t³ - 1.5t² + 0.6875t - 0.09375, coeff form [d, c, b, a].
    #[test]
    fn solve3_finds_three_roots() {
        let coeff = [-0.09375, 0.6875, -1.5, 1.0];
        let (rootn, roots) = solve3(&coeff);
        assert_eq!(rootn, 3);
        for want in [0.25f64, 0.5, 0.75] {
            assert!(roots.iter().any(|r| (r - want).abs() < 1e-9), "{roots:?}");
        }
    }

    /// solvers.c:72-94 — the quadratic arm through AEQ0(a).
    #[test]
    fn solve2_through_linear() {
        // t = 0.3: coeff [d, c, b, a] with a ~ 0 → linear solve
        let (rootn, roots) = solve3(&[-0.3, 1.0, 0.0, 1e-12]);
        assert_eq!(rootn, 1);
        assert!((roots[0] - 0.3).abs() < 1e-9);
    }

    /// inpoly.c:26-36 — a CW square contains its interior.
    #[test]
    fn in_poly_cw_square() {
        // CW order: (0,0), (0,10), (10,10), (10,0)
        let sq = [(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0)];
        assert!(in_poly(&sq, (5.0, 5.0)));
        assert!(!in_poly(&sq, (15.0, 5.0)));
    }

    /// route.c:409-419 — the normv epsilon gate.
    #[test]
    fn normv_gates_small_vectors() {
        assert_eq!(normv((1.0, 0.0)), (1.0, 0.0));
        // d = 1e-8 ≤ 1e-6: untouched
        let small = (1e-4, 0.0);
        assert_eq!(normv(small), small);
    }

    /// route.c:70-95 + :97-157 — one barrier edge, a two-point input: the
    /// forced straight line (forceflag) comes back as the 4-point spline
    /// through the same ends.
    #[test]
    fn proutespline_two_point_input_is_forced_straight() {
        let barriers = [PEdge {
            a: (-100.0, -100.0),
            b: (-100.0, 100.0),
        }];
        let route = [(0.0, 0.0), (10.0, 0.0)];
        let spl = proutespline(
            &barriers,
            &route,
            [(1.0, 0.0), (1.0, 0.0)],
            &mut RouteScratch::default(),
        )
        .expect("fits");
        assert_eq!(spl.len(), 4);
        assert_eq!(spl[0], (0.0, 0.0));
        assert_eq!(spl[3], (10.0, 0.0));
        // the interior points ride the axis (the a-search hits 0 exactly)
        assert_eq!(spl[1].1, 0.0);
        assert_eq!(spl[2].1, 0.0);
    }

    /// shortest.c:83-314 — a square in the loader's accepted order, endpoints
    /// in opposite corners: the same-edge case is the straight segment, the
    /// corner-to-corner funnel stays inside.
    #[test]
    fn pshortestpath_square_cases() {
        // C-"CCW" (mathematically clockwise) square
        let sq = [(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0)];
        let mut diag = Diagnostics::default();
        // same edge (both points on one boundary edge): inside one triangle
        let p = pshortestpath(&mut diag, &sq, [(1.0, 0.0), (9.0, 0.0)]).expect("ok");
        assert_eq!(p, vec![(1.0, 0.0), (9.0, 0.0)]);
        // corner to corner: the path stays within the square
        let p = pshortestpath(&mut diag, &sq, [(1.0, 1.0), (9.0, 9.0)]).expect("ok");
        assert_eq!(p.first(), Some(&(1.0, 1.0)));
        assert_eq!(p.last(), Some(&(9.0, 9.0)));
        // every vertex of the funnel path is a polygon vertex or an endpoint
        for &q in &p {
            assert!(
                q == (1.0, 1.0)
                    || q == (9.0, 9.0)
                    || sq.contains(&q)
                    || (q.0 >= 0.0 && q.0 <= 10.0 && q.1 >= 0.0 && q.1 <= 10.0),
                "{q:?}"
            );
        }
    }

    /// shortest.c:83-95 — the mirror-oriented input polygon is reversed to
    /// the loader's order first (the same geometric answer).
    #[test]
    fn pshortestpath_accepts_cw_input() {
        let cw = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let p = pshortestpath(&mut Diagnostics::default(), &cw, [(1.0, 1.0), (9.0, 9.0)])
            .expect("ok");
        assert_eq!(p.first(), Some(&(1.0, 1.0)));
        assert_eq!(p.last(), Some(&(9.0, 9.0)));
    }

    /// shortest.c:181-198 — a point outside every triangle errors (C's -1)
    /// and records the `prerror` line (shortest.c:182).
    #[test]
    fn pshortestpath_rejects_outside_point() {
        let sq = [(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0)];
        let mut diag = Diagnostics::default();
        assert!(pshortestpath(&mut diag, &sq, [(20.0, 20.0), (1.0, 1.0)]).is_err());
        let texts: Vec<&str> = diag.iter().map(|d| d.text.as_str()).collect();
        assert_eq!(
            texts,
            vec!["lib/pathplan/shortest.c:182: source point not in any triangle\n"]
        );
        assert_eq!(diag.max_level(), None, "prerror carries no agerr level");
    }

    /// visibility.c:46-62 — the exported primitives' tolerance.
    #[test]
    fn area2_wind_dist2() {
        assert_eq!(area2((0.0, 0.0), (1.0, 0.0), (1.0, 1.0)), 1.0);
        assert_eq!(wind((0.0, 0.0), (1.0, 0.0), (1.0, 1.0)), 1);
        assert_eq!(wind((0.0, 0.0), (1.0, 0.0), (2.0, 1e-5)), 0); // under .0001
        assert_eq!(dist2((0.0, 0.0), (3.0, 4.0)), 25.0);
    }
}
