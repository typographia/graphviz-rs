//! The Fortune Voronoi sweep — `lib/neatogen/{geometry,site,heap,hedges,
//! edges,info,voronoi}.c` transcribed for the adjust family's `vAdjust`
//! (design §5 item 5; corpus-required by ngk10_4.gv/oldarrows.gv's
//! `overlap=false` → AM_VOR in this GTS-less build, design §1/A9/A10).
//!
//! C's file globals (`xmin..deltax`, `nsites`, `sqrt_nsites`, the clipping
//! window `pxmin..pymax`, `nodeInfo`, `bottomsite`) are the
//! [`VoronoiGeom`]/[`Vstate`] structs — no `static mut` (RULEBOOK §1).  C's
//! pointer arenas become index arenas (`ArenaHalf`, `ArenaEdge`, the site
//! scratch), the ARENA_NEW intersections push into [`Vstate::scratch`], and
//! the DELETED marker is [`DELETED`].  Every function cites its C file:line;
//! the arithmetic is bit-for-bit (the oracle is
//! `cross-validate/c_harness/adjust_probe.c`, which links the reference
//! build's own objects and is bit-compared by `graphviz/tests/adjust_c.rs`).

pub(crate) type Pt = (f64, f64);

// ------------------------------------------------------------- geometry.c

/// geometry.c:20-23 + edges.c:16 — the geom globals.
#[derive(Debug, Clone, Default)]
pub struct VoronoiGeom {
    /// extreme x,y values of the sites (geometry.c:20).
    pub xmin: f64,
    pub xmax: f64,
    pub ymin: f64,
    pub ymax: f64,
    /// xmax - xmin (geometry.c:21).
    pub deltax: f64,
    /// number of sites (geometry.c:23).
    pub nsites: usize,
    /// `(int)sqrt(nsites + 4)` (geominit, geometry.c:25-29).
    pub sqrt_nsites: i32,
    /// the clipping window (edges.c:16).
    pub pxmin: f64,
    pub pxmax: f64,
    pub pymin: f64,
    pub pymax: f64,
}

impl VoronoiGeom {
    /// `geominit` (geometry.c:25-29).
    pub fn geominit(&mut self) {
        let sn = self.nsites as f64 + 4.0;
        self.sqrt_nsites = sn.sqrt() as i32;
    }

    /// `dist_2` (geometry.c:31-37) — squared distance.
    pub fn dist_2(p: Pt, q: Pt) -> f64 {
        let dx = p.0 - q.0;
        let dy = p.1 - q.1;
        dx * dx + dy * dy
    }

    /// `setBoundBox` (adjust.c:58-67).
    pub fn set_bound_box(&mut self, ll: Pt, ur: Pt) {
        self.pxmin = ll.0;
        self.pxmax = ur.0;
        self.pymin = ll.1;
        self.pymax = ur.1;
    }
}

/// `subpt` (geometry.c:39-43) / `addpt` (:45-49) / `area_2` (:51-53) /
/// `leftOf` (:55-57).
pub(crate) fn area_2(a: Pt, b: Pt, c: Pt) -> f64 {
    (a.1 - b.1) * (c.0 - b.0) - (c.1 - b.1) * (a.0 - b.0)
}

pub(crate) fn left_of(a: Pt, b: Pt, c: Pt) -> bool {
    area_2(a, b, c) > 0.0
}

/// `intersection` (geometry.c:59-90): the segment pair's crossing, `false`
/// when parallel even if overlapping.
pub fn intersection(a: Pt, b: Pt, c: Pt, d: Pt) -> Option<Pt> {
    let denom = a.0 * (d.1 - c.1) + b.0 * (c.1 - d.1) + d.0 * (b.1 - a.1) + c.0 * (a.1 - b.1);
    if denom == 0.0 {
        return None;
    }
    let s = (a.0 * (d.1 - c.1) + c.0 * (a.1 - d.1) + d.0 * (c.1 - a.1)) / denom;
    let t = -(a.0 * (c.1 - b.1) + b.0 * (a.1 - c.1) + c.0 * (b.1 - a.1)) / denom;
    let p = (a.0 + s * (b.0 - a.0), a.1 + s * (b.1 - a.1));
    if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
        Some(p)
    } else {
        None
    }
}

// ----------------------------------------------------------------- site.c

/// site.h:29-33 — sites are also used as vertices on line segments.
#[derive(Debug, Clone, Copy, Default)]
pub struct Site {
    pub coord: Pt,
    /// site.h:32 — `sitenbr`; intersection sites (hintersect's ARENA_NEW)
    /// never read it, exactly as C leaves theirs uninitialized.
    pub sitenbr: usize,
}

/// `ngdist` (site.c:19-28) — the hypot distance between two sites.
pub fn ngdist(s: Pt, t: Pt) -> f64 {
    let dx = s.0 - t.0;
    let dy = s.1 - t.1;
    dx.hypot(dy)
}

// ----------------------------------------------------------------- edges.c

/// edges.h:32-38 — an edge on the line ax + by = c.
#[derive(Debug, Clone, Copy, Default)]
pub struct Edge {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    /// endpoints (vertices) of the edge, initially None (edges.h:34).
    pub ep: [Option<usize>; 2],
    /// the sites forming the edge (edges.h:35).
    pub reg: [usize; 2],
}

/// hedges.h's `le`/`re` (hedges.h:40-41).
pub const LE: u8 = 0;
pub const RE: u8 = 1;

/// hedges.c:15 — the ELedge tombstone (as a marker flag on the halfedge).
pub const DELETED: bool = true;

// ------------------------------------------------------- the real sweep

/// hedges.h:25-34 — one halfedge of the edge list.
#[derive(Debug, Clone, Default)]
pub struct Halfedge {
    pub elleft: Option<usize>,
    pub elright: Option<usize>,
    /// `ELedge` — None for the ends, [`DELETED`] tombstoned via
    /// [`Halfedge::deleted`].
    pub edge: Option<usize>,
    pub deleted: bool,
    /// `ELpm` — [`LE`]/[`RE`].
    pub pm: u8,
    /// `vertex` — the PQ event site.
    pub vertex: Option<usize>,
    /// `ystar` — the event's y.
    pub ystar: f64,
    /// `PQnext`.
    pub pqnext: Option<usize>,
}

/// info.h:29-38 — the per-site info the sweep writes back into.
#[derive(Debug, Clone, Default)]
pub struct Info {
    /// site.c's record (adjust.c:145-146 fills coord; :154 the nbr).
    pub site: Site,
    /// adjust.c:285 — the overlap flag countOverlap sets.
    pub overlaps: bool,
    /// the sorted voronoi-polygon vertices (info.c's `verts`).
    pub verts: Vec<Pt>,
}

/// The sweep's arenas (C's arena_t + the file globals).
#[derive(Default)]
pub struct Vstate {
    /// the sites: `[0..nsites)` are the node sites, intersections append.
    pub sites: Vec<Site>,
    /// the edge arena (C's ARENA_NEW(Edge)).
    pub edges: Vec<Edge>,
    /// the halfedge arena; `[0]`/`[1]` are leftend/rightend.
    pub halfedges: Vec<Halfedge>,
    /// the EL hash (hedges.c:24-30).
    pub hash: Vec<Option<usize>>,
    /// the PQ bucket heads (heap.c:19-24 — C embeds dummy Halfedges).
    pub pq: Vec<Option<usize>>,
    pub pq_count: i32,
    pub pq_min: usize,
    pub geom: VoronoiGeom,
    /// per-node infos, indexed by sitenbr (C's `nodeInfo`).
    pub infos: Vec<Info>,
    /// `bottomsite` (site.c:17).
    pub bottomsite: usize,
}

impl Vstate {
    fn coord(&self, s: usize) -> Pt {
        self.sites[s].coord
    }

    /// `ELinitialize` (hedges.c:34-49): hashsize = 2*sqrt_nsites, the two
    /// end halfedges chained.
    fn el_initialize(&mut self) {
        let hashsize = 2 * self.geom.sqrt_nsites as usize;
        self.hash = vec![None; hashsize];
        self.halfedges = Vec::with_capacity(hashsize * 4);
        // leftend = 0, rightend = 1 (HEcreate, hedges.c:100-108)
        self.halfedges.push(Halfedge { elright: Some(1), ..Default::default() });
        self.halfedges.push(Halfedge { elleft: Some(0), ..Default::default() });
        self.hash[0] = Some(0);
        self.hash[hashsize - 1] = Some(1);
    }

    /// `ELcleanup` (hedges.c:24-31) — the port drops the arenas wholesale.
    fn el_cleanup(&mut self) {
        self.halfedges = Vec::new();
        self.hash = Vec::new();
    }

    /// `HEcreate` (hedges.c:100-108).
    fn he_create(&mut self, e: Option<usize>, pm: u8) -> usize {
        self.halfedges.push(Halfedge {
            elleft: None,
            elright: None,
            edge: e,
            deleted: false,
            pm,
            vertex: None,
            ystar: 0.0,
            pqnext: None,
        });
        self.halfedges.len() - 1
    }

    /// `ELinsert` (hedges.c:110-116).
    fn el_insert(&mut self, lb: usize, new: usize) {
        let r = self.halfedges[lb].elright;
        self.halfedges[new].elleft = Some(lb);
        self.halfedges[new].elright = r;
        if let Some(rr) = r {
            self.halfedges[rr].elleft = Some(new);
        }
        self.halfedges[lb].elright = Some(new);
    }

    /// `ELdelete` (hedges.c:170-175) — tombstone, keep the list links (the
    /// hash may still point here).
    fn el_delete(&mut self, he: usize) {
        let (l, r) = (self.halfedges[he].elleft, self.halfedges[he].elright);
        if let Some(l) = l {
            self.halfedges[l].elright = r;
        }
        if let Some(r) = r {
            self.halfedges[r].elleft = l;
        }
        self.halfedges[he].edge = None;
        self.halfedges[he].deleted = true;
    }

    /// `ELleft`/`ELright` (hedges.c:177-185).
    fn el_left(&self, he: usize) -> Option<usize> {
        self.halfedges[he].elleft
    }

    fn el_right(&self, he: usize) -> Option<usize> {
        self.halfedges[he].elright
    }

    /// `leftreg` (hedges.c:187-192).
    fn leftreg(&self, he: usize) -> usize {
        let h = &self.halfedges[he];
        match h.edge {
            None => self.bottomsite,
            Some(e) => {
                if h.pm == LE {
                    self.edges[e].reg[LE as usize]
                } else {
                    self.edges[e].reg[RE as usize]
                }
            }
        }
    }

    /// `rightreg` (hedges.c:194-199).
    fn rightreg(&self, he: usize) -> usize {
        let h = &self.halfedges[he];
        match h.edge {
            None => self.bottomsite,
            Some(e) => {
                if h.pm == LE {
                    self.edges[e].reg[RE as usize]
                } else {
                    self.edges[e].reg[LE as usize]
                }
            }
        }
    }

    /// `ELgethash` (hedges.c:127-139) — prune deleted entries.
    fn el_gethash(&mut self, b: i64) -> Option<usize> {
        if b < 0 || b as usize >= self.hash.len() {
            return None;
        }
        let he = self.hash[b as usize];
        match he {
            Some(h) if self.halfedges[h].deleted => {
                self.hash[b as usize] = None;
                None
            }
            other => other,
        }
    }

    /// `right_of` (hedges.c:117-158 in C's spelling `right_of`): is `p` to
    /// the right of halfedge `el`?
    fn right_of(&self, el: usize, p: Pt) -> bool {
        let h = &self.halfedges[el];
        let e = &self.edges[h.edge.expect("right_of of an end")];
        let topsite = self.coord(e.reg[1]);
        let right_of_site = p.0 > topsite.0;
        if right_of_site && h.pm == LE {
            return true;
        }
        if !right_of_site && h.pm == RE {
            return false;
        }
        let mut above;
        let mut fast = false;
        if e.a == 1.0 {
            let dyp = p.1 - topsite.1;
            let dxp = p.0 - topsite.0;
            if (!right_of_site && e.b < 0.0) || (right_of_site && e.b >= 0.0) {
                above = dyp >= e.b * dxp;
                fast = above;
            } else {
                above = p.0 + p.1 * e.b > e.c;
                if e.b < 0.0 {
                    above = !above;
                }
                if !above {
                    fast = true;
                }
            }
            if !fast {
                let dxs = topsite.0 - self.coord(e.reg[0]).0;
                above = e.b * (dxp * dxp - dyp * dyp)
                    < dxs * dyp * (1.0 + 2.0 * dxp / dxs + e.b * e.b);
                if e.b < 0.0 {
                    above = !above;
                }
            }
        } else {
            // e->b == 1.0
            let yl = e.c - e.a * p.0;
            let t1 = p.1 - yl;
            let t2 = p.0 - topsite.0;
            let t3 = yl - topsite.1;
            above = t1 * t1 > t2 * t2 + t3 * t3;
        }
        if h.pm == LE {
            above
        } else {
            !above
        }
    }

    /// `ELleftbnd` (hedges.c:157-200): the hash jump + the linear walk.
    fn el_leftbnd(&mut self, p: Pt) -> usize {
        // clamp(0, (p->x - xmin) / deltax * hashsize, hashsize - 1)
        let hs = self.hash.len();
        let raw = (p.0 - self.geom.xmin) / self.geom.deltax * hs as f64;
        let bucket = if raw < 0.0 {
            0i64
        } else if raw > (hs - 1) as f64 {
            (hs - 1) as i64
        } else {
            raw as i64
        };
        let mut he = self.el_gethash(bucket);
        if he.is_none() {
            let mut i = 1i64;
            loop {
                he = self.el_gethash(bucket - i);
                if he.is_some() {
                    break;
                }
                he = self.el_gethash(bucket + i);
                if he.is_some() {
                    break;
                }
                i += 1;
            }
        }
        let mut he = he.expect("an end is always in the table");
        if he == 0 || (he != 1 && self.right_of(he, p)) {
            while {
                he = self.el_right(he).expect("rightend terminates");
                he != 1 && self.right_of(he, p)
            } {}
            he = self.el_left(he).expect("leftend terminates");
        } else {
            while {
                he = self.el_left(he).expect("leftend terminates");
                he != 0 && !self.right_of(he, p)
            } {}
        }
        // update the hash table (hedges.c:194-197)
        if bucket > 0 && (bucket as usize) < hs - 1 {
            self.hash[bucket as usize] = Some(he);
        }
        he
    }

    /// `hintersect` (hedges.c:51-93).
    fn hintersect(&mut self, el1: usize, el2: usize) -> Option<usize> {
        let (e1i, e2i) = (self.halfedges[el1].edge, self.halfedges[el2].edge);
        let (e1i, e2i) = (e1i?, e2i?);
        let (e1, e2) = (self.edges[e1i], self.edges[e2i]);
        if e1.reg[1] == e2.reg[1] {
            return None;
        }
        let d = e1.a * e2.b - e1.b * e2.a;
        if (-1.0e-10..1.0e-10).contains(&d) {
            return None;
        }
        let xint = (e1.c * e2.b - e2.c * e1.b) / d;
        let yint = (e2.c * e1.a - e1.c * e2.a) / d;
        let (el, e) = {
            let (r1, r2) = (self.coord(e1.reg[1]), self.coord(e2.reg[1]));
            if r1.1 < r2.1 || (r1.1 == r2.1 && r1.0 < r2.0) {
                (el1, e1)
            } else {
                (el2, e2)
            }
        };
        let right_of_site = xint >= self.coord(e.reg[1]).0;
        let hpm = self.halfedges[el].pm;
        if (right_of_site && hpm == LE) || (!right_of_site && hpm == RE) {
            return None;
        }
        let v = Site { coord: (xint, yint), sitenbr: usize::MAX };
        self.sites.push(v);
        Some(self.sites.len() - 1)
    }

    // ------------------------------------------------------------ heap.c

    /// `PQinitialize` (heap.c:97-103): hashsize = 4*sqrt_nsites dummy heads.
    fn pq_initialize(&mut self) {
        let hashsize = 4 * self.geom.sqrt_nsites as usize;
        self.pq = vec![None; hashsize];
        self.pq_count = 0;
        self.pq_min = 0;
    }

    fn pq_empty(&self) -> bool {
        self.pq_count == 0
    }

    /// `clamp` (heap.c:32-42).
    fn pq_clamp(lower: i64, v: f64, upper: i64) -> i64 {
        if v < lower as f64 {
            return lower;
        }
        if v > upper as f64 {
            return upper;
        }
        v as i64
    }

    /// `PQbucket` (heap.c:45-52).
    fn pq_bucket(&mut self, he: usize) -> usize {
        let deltay = self.geom.ymax - self.geom.ymin;
        let raw = (self.halfedges[he].ystar - self.geom.ymin) / deltay * self.pq.len() as f64;
        let bucket = Self::pq_clamp(0, raw, self.pq.len() as i64 - 1);
        if (bucket as usize) < self.pq_min {
            self.pq_min = bucket as usize;
        }
        bucket as usize
    }

    /// `gt` (heap.c:55-62).
    fn gt(a_y: f64, a_x: f64, b_y: f64, b_x: f64) -> bool {
        if a_y > b_y {
            return true;
        }
        if a_y < b_y {
            return false;
        }
        a_x > b_x
    }

    /// `last`'s PQnext: bucket heads live in the `pq` array (C's
    /// `&pq->hash[b]` Halfedge heads, only PQnext meaningful); everything
    /// past the head is a real halfedge whose PQnext is on the record.
    /// (heap.c's walk is pointer-uniform; the port's two arenas need the
    /// distinction — the pre-fix `self.pq[last]` for chain positions read a
    /// DIFFERENT BUCKET's head as the chain tail, splicing entries across
    /// buckets.)
    fn pq_next_of(&self, at_head: bool, last: usize) -> Option<usize> {
        if at_head {
            self.pq[last]
        } else {
            self.halfedges[last].pqnext
        }
    }

    fn pq_set_next(&mut self, at_head: bool, last: usize, next: Option<usize>) {
        if at_head {
            self.pq[last] = next;
        } else {
            self.halfedges[last].pqnext = next;
        }
    }

    /// `PQinsert` (heap.c:65-80).
    fn pq_insert(&mut self, he: usize, v: usize, offset: f64) {
        self.halfedges[he].vertex = Some(v);
        self.halfedges[he].ystar = self.coord(v).1 + offset;
        let bucket = self.pq_bucket(he);
        let mut last = bucket;
        let mut at_head = true;
        loop {
            let Some(next) = self.pq_next_of(at_head, last) else { break };
            let n = &self.halfedges[next];
            let nx = self.coord(n.vertex.expect("PQ entries carry a vertex")).0;
            if !Self::gt(
                self.halfedges[he].ystar,
                self.coord(v).0,
                n.ystar,
                nx,
            ) {
                break;
            }
            last = next;
            at_head = false;
        }
        // he->PQnext = last->PQnext; last->PQnext = he;
        self.halfedges[he].pqnext = self.pq_next_of(at_head, last);
        self.pq_set_next(at_head, last, Some(he));
        self.pq_count += 1;
    }

    /// `PQdelete` (heap.c:83-96): `last = &hash[PQbucket(he)];
    /// while (last->PQnext != he) last = last->PQnext; last->PQnext =
    /// he->PQnext;` — the walk reads the head's PQnext first, then real
    /// halfedges' (see [`Self::pq_next_of`]).
    fn pq_delete(&mut self, he: usize) {
        if self.halfedges[he].vertex.is_none() {
            return;
        }
        let bucket = self.pq_bucket(he);
        let mut last = bucket;
        let mut at_head = true;
        loop {
            if self.pq_next_of(at_head, last) == Some(he) {
                break;
            }
            match self.pq_next_of(at_head, last) {
                Some(n) => {
                    last = n;
                    at_head = false;
                }
                None => panic!(
                    "pq_delete({he}): he is in no chain from bucket \
                     {bucket} — the sweep's bookkeeping diverged"
                ),
            }
        }
        let next = self.halfedges[he].pqnext;
        self.pq_set_next(at_head, last, next);
        self.pq_count -= 1;
        self.halfedges[he].vertex = None;
    }

    /// `PQ_min` (heap.c:103-110) — the ADVANCING read: C's
    /// `while (pq->hash[pq->min].PQnext == NULL) ++pq->min;` moves the
    /// cursor, and `PQextractmin` drains from it.
    fn pq_min(&mut self) -> Pt {
        while self.pq[self.pq_min].is_none() {
            self.pq_min += 1;
        }
        let he = self.pq[self.pq_min].expect("checked");
        (
            self.coord(self.halfedges[he].vertex.expect("PQ entry")).0,
            self.halfedges[he].ystar,
        )
    }

    /// `PQextractmin` (heap.c:112-118).
    fn pq_extractmin(&mut self) -> usize {
        let curr = self.pq[self.pq_min].expect("min bucket non-empty");
        self.pq[self.pq_min] = self.halfedges[curr].pqnext;
        self.pq_count -= 1;
        curr
    }

    // ------------------------------------------------------------- info.c

    /// `addVertex` (info.c:81-107) — insert into the site's angle-sorted
    /// vertex list, dedup equal points.
    fn add_vertex(&mut self, s: usize, x: f64, y: f64) {
        let origin_point = self.sites[s].coord;
        let sitenbr = self.sites[s].sitenbr;
        let tmp = (x, y);
        let verts = &mut self.infos[sitenbr].verts;
        let mut at = verts.len();
        for (i, v) in verts.iter().enumerate() {
            match compare(origin_point, tmp, *v) {
                0 => return, // we already know this vertex; ignore
                n if n < 0 => {
                    at = i;
                    break;
                }
                _ => {}
            }
        }
        verts.insert(at, tmp);
    }
}

/// `compare` (info.c:32-79): the angle order about `o`, -1/0/1.
pub(crate) fn compare(o: Pt, p: Pt, q: Pt) -> i32 {
    if p == q {
        return 0;
    }
    let x0 = p.0 - o.0;
    let y0 = p.1 - o.1;
    let x1 = q.0 - o.0;
    let y1 = q.1 - o.1;
    if x0 >= 0.0 {
        if x1 < 0.0 {
            return -1;
        }
        if x0 > 0.0 {
            if x1 > 0.0 {
                let a = y1 / x1;
                let b = y0 / x0;
                if b < a {
                    -1
                } else if b > a {
                    1
                } else if x0 < x1 {
                    -1
                } else {
                    1
                }
            } else if y1 > 0.0 {
                -1
            } else {
                1
            }
        } else if x1 > 0.0 {
            if y0 <= 0.0 {
                -1
            } else {
                1
            }
        } else if y0 < y1 {
            if y1 <= 0.0 {
                1
            } else {
                -1
            }
        } else if y0 <= 0.0 {
            -1
        } else {
            1
        }
    } else if x1 >= 0.0 {
        1
    } else {
        let a = y1 / x1;
        let b = y0 / x0;
        if b < a {
            -1
        } else if b > a {
            1
        } else if x0 > x1 {
            -1
        } else {
            1
        }
    }
}

/// `endpoint` (edges.c:172-180) bound to the state.
fn endpoint_in(st: &mut Vstate, ei: usize, lr: usize, s: usize) {
    st.edges[ei].ep[lr] = Some(s);
    if st.edges[ei].ep[RE as usize - lr as usize].is_some() {
        let (a, b, c, r0, r1) = {
            let e = &st.edges[ei];
            (e.a, e.b, e.c, e.reg[0], e.reg[1])
        };
        let mut e2 = Edge { a, b, c, ep: st.edges[ei].ep, reg: [r0, r1] };
        clip_line_state(&mut e2, st);
        st.edges[ei].ep = e2.ep;
    }
}

/// `doSeg` + `clip_line` (edges.c:37-169) bound to the state.
fn clip_line_state(edge: &mut Edge, st: &mut Vstate) {
    let g = &st.geom;
    let (s1, s2) = if edge.a == 1.0 && edge.b >= 0.0 {
        (edge.ep[1], edge.ep[0])
    } else {
        (edge.ep[0], edge.ep[1])
    };
    let mut x1;
    let mut y1;
    let mut x2;
    let mut y2;
    if edge.a == 1.0 {
        match s1 {
            Some(s) => {
                y1 = st.coord(s).1;
                if y1 > g.pymax {
                    return;
                } else if y1 >= g.pymin {
                    x1 = st.coord(s).0;
                } else {
                    y1 = g.pymin;
                    x1 = edge.c - edge.b * y1;
                }
            }
            None => {
                y1 = g.pymin;
                x1 = edge.c - edge.b * y1;
            }
        }
        match s2 {
            Some(s) => {
                y2 = st.coord(s).1;
                if y2 < g.pymin {
                    return;
                } else if y2 <= g.pymax {
                    x2 = st.coord(s).0;
                } else {
                    y2 = g.pymax;
                    x2 = edge.c - edge.b * y2;
                }
            }
            None => {
                y2 = g.pymax;
                x2 = edge.c - edge.b * y2;
            }
        }
        if (x1 > g.pxmax && x2 > g.pxmax) || (x1 < g.pxmin && x2 < g.pxmin) {
            return;
        }
        if x1 > g.pxmax {
            x1 = g.pxmax;
            y1 = (edge.c - x1) / edge.b;
        }
        if x1 < g.pxmin {
            x1 = g.pxmin;
            y1 = (edge.c - x1) / edge.b;
        }
        if x2 > g.pxmax {
            x2 = g.pxmax;
            y2 = (edge.c - x2) / edge.b;
        }
        if x2 < g.pxmin {
            x2 = g.pxmin;
            y2 = (edge.c - x2) / edge.b;
        }
    } else {
        match s1 {
            Some(s) => {
                x1 = st.coord(s).0;
                if x1 > g.pxmax {
                    return;
                } else if x1 >= g.pxmin {
                    y1 = st.coord(s).1;
                } else {
                    x1 = g.pxmin;
                    y1 = edge.c - edge.a * x1;
                }
            }
            None => {
                x1 = g.pxmin;
                y1 = edge.c - edge.a * x1;
            }
        }
        match s2 {
            Some(s) => {
                x2 = st.coord(s).0;
                if x2 < g.pxmin {
                    return;
                } else if x2 <= g.pxmax {
                    y2 = st.coord(s).1;
                } else {
                    x2 = g.pxmax;
                    y2 = edge.c - edge.a * x2;
                }
            }
            None => {
                x2 = g.pxmax;
                y2 = edge.c - edge.a * x2;
            }
        }
        if (y1 > g.pymax && y2 > g.pymax) || (y1 < g.pymin && y2 < g.pymin) {
            return;
        }
        if y1 > g.pymax {
            y1 = g.pymax;
            x1 = (edge.c - y1) / edge.a;
        }
        if y1 < g.pymin {
            y1 = g.pymin;
            x1 = (edge.c - y1) / edge.a;
        }
        if y2 > g.pymax {
            y2 = g.pymax;
            x2 = (edge.c - y2) / edge.a;
        }
        if y2 < g.pymin {
            y2 = g.pymin;
            x2 = (edge.c - y2) / edge.a;
        }
    }
    // doSeg (edges.c:37-45): both endpoints into both region sites
    let (r0, r1) = (edge.reg[0], edge.reg[1]);
    st.add_vertex(r0, x1, y1);
    st.add_vertex(r0, x2, y2);
    st.add_vertex(r1, x1, y1);
    st.add_vertex(r1, x2, y2);
}

/// `voronoi` (voronoi.c:24-104): the sweep.  `nextone` is C's `nextsite`
/// callback (adjust.c:218-224's `nextOne`); `st` carries the arenas and the
/// geom.  The vertices land in `st.infos[*].verts`.
pub fn voronoi(st: &mut Vstate, mut nextone: impl FnMut() -> Option<usize>) {
    let mut newintstar: Pt = (0.0, 0.0);
    st.pq_initialize();
    st.bottomsite = nextone().expect("the sweep needs at least one site");
    st.el_initialize();
    let mut newsite = nextone();

    loop {
        if !st.pq_empty() {
            newintstar = st.pq_min();
        }
        let take_site = match newsite {
            Some(ns) => {
                st.pq_empty()
                    || st.coord(ns).1 < newintstar.1
                    || (st.coord(ns).1 == newintstar.1 && st.coord(ns).0 < newintstar.0)
            }
            None => false,
        };
        if take_site {
            // new site is smallest (voronoi.c:38-64)
            let ns = newsite.expect("checked");
            let lbnd = st.el_leftbnd(st.coord(ns));
            let rbnd = st.el_right(lbnd).expect("rbnd");
            let bot = st.rightreg(lbnd);
            let e = gvbisect_state(st, bot, ns);
            let bisector = st.he_create(Some(e), LE);
            st.el_insert(lbnd, bisector);
            if let Some(p) = st.hintersect(lbnd, bisector) {
                st.pq_delete(lbnd);
                let d = ngdist(st.coord(p), st.coord(ns));
                st.pq_insert(lbnd, p, d);
            }
            let lbnd2 = bisector;
            let bisector2 = st.he_create(Some(e), RE);
            st.el_insert(lbnd2, bisector2);
            if let Some(p) = st.hintersect(bisector2, rbnd) {
                let d = ngdist(st.coord(p), st.coord(ns));
                st.pq_insert(bisector2, p, d);
            }
            newsite = nextone();
        } else if !st.pq_empty() {
            // intersection is smallest (voronoi.c:65-97)
            let lbnd = st.pq_extractmin();
            let llbnd = st.el_left(lbnd).expect("llbnd");
            let rbnd = st.el_right(lbnd).expect("rbnd");
            let rrbnd = st.el_right(rbnd).expect("rrbnd");
            let bot = st.leftreg(lbnd);
            let top = st.rightreg(rbnd);
            let v = st.halfedges[lbnd].vertex.expect("a PQ event has a vertex");
            let (el_edge, el_pm) = (st.halfedges[lbnd].edge, st.halfedges[lbnd].pm);
            if let Some(e) = el_edge {
                endpoint_in(st, e, el_pm as usize, v);
            }
            let (rb_edge, rb_pm) = (st.halfedges[rbnd].edge, st.halfedges[rbnd].pm);
            if let Some(e) = rb_edge {
                endpoint_in(st, e, rb_pm as usize, v);
            }
            st.el_delete(lbnd);
            st.pq_delete(rbnd);
            st.el_delete(rbnd);
            let pm;
            let (bot, top) = if st.coord(bot).1 > st.coord(top).1 {
                pm = RE;
                (top, bot)
            } else {
                pm = LE;
                (bot, top)
            };
            let e = gvbisect_state(st, bot, top);
            let bisector = st.he_create(Some(e), pm);
            st.el_insert(llbnd, bisector);
            endpoint_in(st, e, (RE - pm) as usize, v);
            if let Some(p) = st.hintersect(llbnd, bisector) {
                st.pq_delete(llbnd);
                let d = ngdist(st.coord(p), st.coord(bot));
                st.pq_insert(llbnd, p, d);
            }
            if let Some(p) = st.hintersect(bisector, rrbnd) {
                let d = ngdist(st.coord(p), st.coord(bot));
                st.pq_insert(bisector, p, d);
            }
        } else {
            break;
        }
    }

    // clip the surviving edges (voronoi.c:99-104)
    let mut lbnd = st.el_right(0).expect("leftend's right");
    while lbnd != 1 {
        if let Some(e) = st.halfedges[lbnd].edge {
            let (a, b, c, r0, r1, ep) = {
                let edge = &st.edges[e];
                (edge.a, edge.b, edge.c, edge.reg[0], edge.reg[1], edge.ep)
            };
            let mut e2 = Edge { a, b, c, ep, reg: [r0, r1] };
            clip_line_state(&mut e2, st);
        }
        lbnd = st.el_right(lbnd).expect("the list terminates at rightend");
    }

    st.el_cleanup();
    // PQcleanup (voronoi.c:106-108)
    st.pq = Vec::new();
}

/// The state-bound `gvbisect` (the two-arg spelling the intersection arm
/// uses; the site arm above inlines the same push).
fn gvbisect_state(st: &mut Vstate, s1: usize, s2: usize) -> usize {
    let (c1, c2) = (st.coord(s1), st.coord(s2));
    let (dx, dy) = (c2.0 - c1.0, c2.1 - c1.1);
    let (adx, ady) = (dx.abs(), dy.abs());
    let mut c = c1.0 * dx + c1.1 * dy + (dx * dx + dy * dy) * 0.5;
    let (a, b) = if adx > ady {
        c /= dx;
        (1.0, dy / dx)
    } else {
        c /= dy;
        (dx / dy, 1.0)
    };
    st.edges.push(Edge { a, b, c, ep: [None, None], reg: [s1, s2] });
    st.edges.len() - 1
}

