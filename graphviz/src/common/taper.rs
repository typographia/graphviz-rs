//! C: `lib/common/taper.c` — Denis Moskowitz's tapered-edge painter, used by
//! `emit_edge_graphics`' `tapered` arm (emit.c:2420-2441): the spline is
//! flattened into `BEZIERSUBDIVISION` samples per cubic, each sample gets a
//! half-width from the edge's `dir`-selected radial function, and the two
//! offsets plus the miter/bevel points become one filled polygon.

use crate::common::shape::bezier::bezier;
use crate::common::shape::Pt;

/// C: `BEZIERSUBDIVISION` (taper.c:38).
const BEZIER_SUBDIVISION: usize = 20;

/// C: `currentmiterlimit` (taper.c:49) — a file-static the port never mutates.
const MITER_LIMIT: f64 = 10.0;

/// C: `D2R` (taper.c:45).
fn d2r(d: f64) -> f64 {
    std::f64::consts::PI * d / 180.0
}

/// C: `myatan` (taper.c:66-74) — `atan2` folded into `[0, 2*PI)`, with the
/// origin defined as 0.
fn myatan(y: f64, x: f64) -> f64 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let v = y.atan2(x);
    if v >= 0.0 { v } else { v + 2.0 * std::f64::consts::PI }
}

/// C: `mymod` (taper.c:79-87) — a modulus that also accepts negatives.
fn mymod(original: f64, modulus: f64) -> f64 {
    if original < 0.0 || original >= modulus {
        let v = -(original / modulus).floor();
        return v * modulus + original;
    }
    original
}

/// C: `pathpoint` (taper.c:89-98).
#[derive(Clone, Copy, Default)]
struct PathPoint {
    x: f64,
    y: f64,
    lengthsofar: f64,
    dir: f64,
    lout: f64,
    bevel: bool,
    dir2: f64,
}

/// C: `pathtolines` (taper.c:130-167) — walk every cubic, sampling
/// `BEZIERSUBDIVISION` points and accumulating the arc length.
fn path_to_lines(list: &[Pt]) -> Vec<PathPoint> {
    let mut arr: Vec<PathPoint> = Vec::new();
    let n = list.len();
    if n == 0 {
        return arr;
    }
    arr.push(PathPoint {
        x: list[0].0,
        y: list[0].1,
        ..PathPoint::default()
    });
    let mut v = [Pt::default(); 4];
    v[3] = list[0];
    let mut linelen = 0.0;
    let mut i = 0;
    while i + 3 < n {
        v[0] = v[3];
        v[1] = list[i + 1];
        v[2] = list[i + 2];
        v[3] = list[i + 3];
        let mut p0 = v[0];
        for step in 1..=BEZIER_SUBDIVISION {
            let (left, _) = bezier(&v, step as f64 / BEZIER_SUBDIVISION as f64);
            let p1 = left[3];
            let seglen = (p0.0 - p1.0).hypot(p0.1 - p1.1);
            linelen += seglen;
            arr.push(PathPoint {
                x: p1.0,
                y: p1.1,
                lengthsofar: linelen,
                ..PathPoint::default()
            });
            p0 = p1;
        }
        i += 3;
    }
    arr
}

/// C: `drawbevel` (taper.c:169-179) — the extra corner point at a join that
/// exceeds the miter limit; `forward` picks which side's direction aims it.
fn draw_bevel(out: &mut Vec<Pt>, x: f64, lineout: f64, forward: bool, dir: f64, dir2: f64) {
    let a2 = if forward { dir2 } else { dir };
    out.push((x + lineout * a2.cos(), x + lineout * a2.sin()));
}

/// C's `radfunc_t` (taper.c:2059-2083): the half-width along the curve.
pub type RadFunc = fn(f64, f64, f64) -> f64;

/// C: `forfunc` (taper.c:2061) — widest at the tail, vanishing at the head.
pub fn forfunc(curlen: f64, totallen: f64, initwid: f64) -> f64 {
    (1.0 - curlen / totallen) * initwid / 2.0
}

/// C: `revfunc` (taper.c:2066) — widest at the head.
pub fn revfunc(curlen: f64, totallen: f64, initwid: f64) -> f64 {
    curlen / totallen * initwid / 2.0
}

/// C: `nonefunc` (taper.c:2071) — a constant half-width.
pub fn nonefunc(_curlen: f64, _totallen: f64, initwid: f64) -> f64 {
    initwid / 2.0
}

/// C: `bothfunc` (taper.c:2078) — widest in the middle (note: no `/ 2`).
pub fn bothfunc(curlen: f64, totallen: f64, initwid: f64) -> f64 {
    let fr = curlen / totallen;
    if fr <= 0.5 {
        fr * initwid
    } else {
        (1.0 - fr) * initwid
    }
}

/// C: `taperfun` (taper.c:2084-2095) — the `dir` attribute picks the profile;
/// otherwise a directed graph tapers forward and an undirected one not at all.
pub fn taperfun(dir: &str, directed: bool) -> RadFunc {
    match dir {
        "forward" => forfunc,
        "back" => revfunc,
        "both" => bothfunc,
        "none" => nonefunc,
        _ if directed => forfunc,
        _ => nonefunc,
    }
}

/// C: `taper` (taper.c:187-311) — the filled outline of `list` (one Bézier)
/// at `initwid`, as `2 * pathcount` points plus the bevel corners.
pub fn taper(list: &[Pt], rad: RadFunc, initwid: f64) -> Vec<Pt> {
    let mut points = path_to_lines(list);
    let pathcount = points.len();
    if pathcount == 0 {
        return Vec::new();
    }
    let linelen = points[pathcount - 1].lengthsofar;

    // determine miter and bevel points and directions
    for i in 0..pathcount {
        let l = if i == 0 { pathcount - 1 } else { i - 1 };
        let n = (i + 1) % pathcount;

        let x = points[i].x;
        let y = points[i].y;
        let dist = points[i].lengthsofar;

        let (nx, ny) = (points[n].x, points[n].y);
        let ndir = myatan(ny - y, nx - x);

        let (lx, ly) = (points[l].x, points[l].y);
        let ldir = myatan(ly - y, lx - x);

        let mut bevel = false;
        let mut direction;
        let direction_2;
        let mut lineout;

        // effective line radius at this point
        let linerad = rad(dist, linelen, initwid);

        if i == 0 || i == pathcount - 1 {
            lineout = linerad;
            direction = if i == 0 {
                ndir + d2r(90.0)
            } else {
                ldir - d2r(90.0)
            };
            direction_2 = direction;
        } else {
            let mut theta = ndir - ldir;
            if theta < 0.0 {
                theta += d2r(360.0);
            }
            let phi = d2r(90.0) - theta / 2.0;
            // actual distance to junction point
            lineout = if phi.cos() == 0.0 {
                0.0
            } else {
                linerad / phi.cos()
            };
            // direction to junction point
            direction = ndir + d2r(90.0) + phi;
            if lineout > MITER_LIMIT * linerad {
                bevel = true;
                lineout = linerad;
                direction = mymod(ldir - d2r(90.0), d2r(360.0));
                direction_2 = mymod(ndir + d2r(90.0), d2r(360.0));
                // C also clears `bevel` when `i == pathcount - 1`, which the
                // branch above already excludes (dead code there)
            } else {
                direction_2 = direction;
            }
        }
        points[i].dir = direction;
        points[i].lout = lineout;
        points[i].bevel = bevel;
        points[i].dir2 = direction_2;
    }

    // draw line
    let mut out: Vec<Pt> = Vec::new();
    // side 1
    for c in &points {
        let (x, y) = (c.x, c.y);
        out.push((x + c.dir.cos() * c.lout, y + c.dir.sin() * c.lout));
        if c.bevel {
            draw_bevel(&mut out, x, c.lout, true, c.dir, c.dir2);
        }
    }
    // end circle as needed
    let last = points[pathcount - 1];
    let direction = last.dir + d2r(180.0);
    out.push((
        last.x + direction.cos() * last.lout,
        last.y + direction.sin() * last.lout,
    ));
    // side 2
    for i in (0..pathcount - 1).rev() {
        let c = points[i];
        let direction = c.dir + d2r(180.0);
        let direction_2 = c.dir2 + d2r(180.0);
        out.push((
            c.x + direction_2.cos() * c.lout,
            c.y + direction_2.sin() * c.lout,
        ));
        if c.bevel {
            draw_bevel(&mut out, c.x, c.lout, false, direction, direction_2);
        }
    }
    out
}
