//! `lib/neatogen/quad_prog_vpsc.c` — the VPSC-constrained majorization the
//! IPSEPCOLA (`mode=ipsep`) arm runs.
//!
//! `CMajEnvVPSC` holds the unpacked Laplacian, the variable set (real nodes,
//! the two dummy variables every cluster contributes, and the DiG-CoLa level
//! dummies) and the persistent GLOBAL constraint set (directed-edge or level
//! constraints, plus cluster containment).  `constrained_majorization_vpsc`
//! is gradient projection: a steepest-descent step, a projection back onto
//! the constraint boundary (`satisfyVPSC`) and the exact line search along
//! the projected direction.  Everything is float32.
//!
//! The variables OUTLIVE the solver instance: C builds a fresh `IncVPSC`
//! every time the constraint set changes (`newIncVPSC`), while the
//! `Variable` objects and their in/out constraint lists persist across the
//! whole run.  The port keeps one `Vpsc` and re-seeds its block set
//! (`new_inc`), which reproduces that split exactly.

use crate::common::rng::GlibcRand;
use crate::layout::neato::compute_hierarchy::compute_hierarchy;
use crate::layout::neato::quad_prog_solve::unpack_matrix;
use crate::layout::neato::state::VtxData;
use crate::layout::neato::vpsc::{Rect, Vpsc};
use crate::layout::Diagnostics;

/// quad_prog_vpsc.c:43 — `quad_prog_tol`.
const QUAD_PROG_TOL: f32 = 1e-4;

/// `cluster_data` (neatoinit.c:198-245): the cluster membership the
/// constraint generators read.  `nvars` is the total member count,
/// `ntoplevel` the number of nodes outside every cluster.
#[derive(Clone, Debug, Default)]
pub struct ClusterData {
    pub nvars: usize,
    pub nclusters: usize,
    pub clusters: Vec<Vec<usize>>,
    pub clustersizes: Vec<usize>,
    pub ntoplevel: usize,
    pub toplevel: Vec<usize>,
    /// `boxf bb[]` — the cluster bounding boxes, filled by
    /// `generateNonoverlapConstraints`.
    pub bb: Vec<Rect>,
}

impl ClusterData {
    pub fn is_empty(&self) -> bool {
        self.nclusters == 0
    }
}

/// `ipsep_options` (digcola.h:30-40).
#[derive(Clone, Debug, Default)]
pub struct IpsSepOptions {
    /// 0 = none, 1 = one separation constraint per directed edge,
    /// 2 = DiG-CoLa level constraints.
    pub diredges: i32,
    pub edge_gap: f64,
    /// 0 = none, 1 = constraints during majorization, 2 = post-process.
    pub noverlap: i32,
    /// the GAP (not the margin) the non-overlap constraints enforce.
    pub gap: (f64, f64),
    pub nsize: Vec<(f64, f64)>,
    pub clusters: ClusterData,
}

/// `CMajEnvVPSC` (quad_prog_vpsc.h:38-51).
pub struct CMajEnvVpsc {
    /// `e->A` — the unpacked Laplacian (absent in the `removeoverlaps` env,
    /// which passes `packedMat == NULL`).
    pub a: Option<Vec<Vec<f32>>>,
    /// number of actual variables
    pub nv: usize,
    /// dummy variables included in the Laplacian (2 per cluster)
    pub nldv: usize,
    /// dummy variables NOT in the Laplacian (the DiG-CoLa levels)
    pub ndv: usize,
    /// total constraints for the current iteration
    pub m: usize,
    /// number of global constraints
    pub gm: usize,
    pub cs: Vec<usize>,
    pub gcs: Vec<usize>,
    pub vpsc: Vpsc,
    /// `e->nv + e->nldv + e->ndv` — the solver's block count
    solver_n: usize,
    pub f1: Vec<f32>,
    pub f2: Vec<f32>,
    pub f3: Vec<f32>,
}

/// `assign_digcola_levels` (quad_prog_vpsc.c:584-615).
fn assign_digcola_levels(
    ordering: &[i32],
    n: usize,
    level_inds: &[i32],
    num_divisions: usize,
) -> Vec<Vec<usize>> {
    let mut levels: Vec<Vec<usize>> = Vec::with_capacity(num_divisions + 1);
    // first level
    let first = level_inds.first().map_or(n, |&v| v as usize);
    levels.push((0..first).map(|i| ordering[i] as usize).collect());
    // second through second last
    for i in 1..num_divisions {
        let start = level_inds[i - 1] as usize;
        let stop = level_inds[i] as usize;
        levels.push((start..stop).map(|j| ordering[j] as usize).collect());
    }
    // last level
    if num_divisions > 0 {
        let start = level_inds[num_divisions - 1] as usize;
        levels.push((start..n).map(|i| ordering[i] as usize).collect());
    }
    levels
}

/// `initCMajVPSC` (quad_prog_vpsc.c:196-322).
#[allow(clippy::too_many_arguments)]
pub fn init_cmaj_vpsc(
    n: usize,
    packed_mat: Option<&[f32]>,
    graph: &mut [VtxData],
    opt: &IpsSepOptions,
    diredges: i32,
    rand: &mut GlibcRand,
    diag: &mut Diagnostics,
) -> Option<CMajEnvVpsc> {
    let nldv = 2 * opt.clusters.nclusters;
    let nv = n - nldv;
    let mut vpsc = Vpsc::new(n);
    let mut gcs: Vec<usize> = Vec::new();
    let mut ndv = 0usize;

    if diredges == 1 {
        for i in 0..nv {
            for j in 1..graph[i].edges.len() {
                if graph[i].edists.as_ref().is_some_and(|d| d[j] > 0) {
                    let v = graph[i].edges[j] as usize;
                    let c = vpsc.new_constraint(i, v, opt.edge_gap);
                    gcs.push(c);
                }
            }
        }
    } else if diredges == 2 {
        let h = compute_hierarchy(graph, nv, 1e-2, 1e-1, None, rand, diag)?;
        let levels = assign_digcola_levels(&h.ordering, nv, &h.levels, h.num_levels);
        ndv = h.num_levels;
        // dummy vars should have 0 weight
        for i in 0..ndv {
            let id = vpsc.new_var(1.0, 0.000001);
            debug_assert_eq!(id, n + i);
        }
        let halfgap = opt.edge_gap;
        for i in 0..ndv {
            let cvar = n + i;
            for &node in &levels[i] {
                let c = vpsc.new_constraint(node, cvar, halfgap);
                gcs.push(c);
            }
            for &node in &levels[i + 1] {
                let c = vpsc.new_constraint(cvar, node, halfgap);
                gcs.push(c);
            }
        }
        for i in 0..ndv.saturating_sub(1) {
            let c = vpsc.new_constraint(n + i, n + i + 1, 0.0);
            gcs.push(c);
        }
    }

    if opt.clusters.nclusters > 0 {
        for i in 0..opt.clusters.nclusters {
            for j in 0..opt.clusters.clustersizes[i] {
                let v = opt.clusters.clusters[i][j];
                let cl = nv + 2 * i;
                let cr = nv + 2 * i + 1;
                let c = vpsc.new_constraint(cl, v, 0.0);
                gcs.push(c);
                let c = vpsc.new_constraint(v, cr, 0.0);
                gcs.push(c);
            }
        }
    }

    let gm = gcs.len();
    let solver_n = n + ndv;
    let mut m = 0usize;
    let mut cs: Vec<usize> = Vec::new();
    if gm > 0 {
        vpsc.new_inc(solver_n, gcs.clone());
        m = gm;
        cs = gcs.clone();
    }

    let a = packed_mat.map(|p| unpack_matrix(p, n));

    Some(CMajEnvVpsc {
        a,
        nv,
        nldv,
        ndv,
        m,
        gm,
        cs,
        gcs,
        vpsc,
        solver_n,
        f1: vec![0.0; n],
        f2: vec![0.0; n],
        f3: vec![0.0; n],
    })
}

/// `constrained_majorization_vpsc` (quad_prog_vpsc.c:54-176) — gradient
/// projection on the constrained quadratic form, returning the iteration
/// count.  `place` is `coords[k]`.
pub fn constrained_majorization_vpsc(
    e: &mut CMajEnvVpsc,
    b: &[f32],
    place: &mut [f32],
    max_iterations: i32,
) -> i32 {
    if max_iterations == 0 {
        return 0;
    }
    let n = e.nv + e.nldv;
    let a = e.a.as_ref().expect("constrained majorization needs the Laplacian");
    if e.m > 0 {
        for i in 0..n {
            e.vpsc.set_desired(i, place[i] as f64);
        }
        e.vpsc.satisfy_vpsc();
        for i in 0..n {
            place[i] = e.vpsc.pos(i) as f32;
        }
    }

    let mut counter = 0i32;
    let mut converged = false;
    while counter < max_iterations && !converged {
        converged = true;
        let mut numerator = 0.0f32;
        let mut denominator = 0.0f32;
        // find steepest descent direction
        for i in 0..n {
            e.f2[i] = place[i];
            let mut g = 2.0f32 * b[i];
            for j in 0..n {
                g -= 2.0f32 * a[i][j] * place[j];
            }
            e.f1[i] = g;
        }
        for i in 0..n {
            numerator += e.f1[i] * e.f1[i];
            let mut r = 0.0f32;
            for j in 0..n {
                r += 2.0f32 * a[i][j] * e.f1[j];
            }
            denominator -= r * e.f1[i];
        }
        let alpha = if denominator != 0.0 { numerator / denominator } else { 1.0 };
        for i in 0..n {
            place[i] -= alpha * e.f1[i];
        }
        if e.m > 0 {
            // project to constraint boundary
            for i in 0..n {
                e.vpsc.set_desired(i, place[i] as f64);
            }
            e.vpsc.satisfy_vpsc();
            for i in 0..n {
                place[i] = e.vpsc.pos(i) as f32;
            }
        }
        // d = the vector from the intersection point to the projection
        for i in 0..n {
            e.f3[i] = place[i] - e.f2[i];
        }
        numerator = 0.0;
        denominator = 0.0;
        for i in 0..n {
            numerator += e.f1[i] * e.f3[i];
            let mut r = 0.0f32;
            for j in 0..n {
                r += 2.0f32 * a[i][j] * e.f3[j];
            }
            denominator += r * e.f3[i];
        }
        // is_exactly_equal(denominator, 0.0) || is_exactly_equal(denominator, -0.0)
        let beta = if denominator.to_bits() != 0 && denominator.to_bits() != (-0.0f32).to_bits() {
            numerator / denominator
        } else {
            1.0
        };
        let mut test = 0.0f32;
        for i in 0..n {
            // beta > 1 takes us back outside the feasible region, beta < 0 is
            // not useful and may happen through numerical imprecision
            if beta > 0.0 && beta < 1.0 {
                place[i] = e.f2[i] + beta * e.f3[i];
            }
            test += (place[i] - e.f2[i]).abs();
        }
        if test > QUAD_PROG_TOL {
            converged = false;
        }
        counter += 1;
    }
    counter
}

/// `generateNonoverlapConstraints` (quad_prog_vpsc.c:359-561).
pub fn generate_nonoverlap_constraints(
    e: &mut CMajEnvVpsc,
    nsize_scale_in: f32,
    coords: &mut [Vec<f32>],
    k: usize,
    transitive_closure: bool,
    opt: &mut IpsSepOptions,
) {
    let mut n = e.nv + e.nldv;
    let genclusters = opt.clusters.nclusters > 0;
    if genclusters {
        // n is the number of real variables, not the dummy cluster vars
        n -= 2 * opt.clusters.nclusters;
    }
    let mut nsize_scale = nsize_scale_in;
    if k == 0 {
        // grow a bit in x so a horizontal resolution does not look like an
        // overlap in y
        nsize_scale *= 1.0001f32;
    }
    let mut bb = vec![Rect::default(); n];
    for i in 0..n {
        let hw = nsize_scale as f64 * opt.nsize[i].0 / 2.0;
        let hh = nsize_scale as f64 * opt.nsize[i].1 / 2.0;
        bb[i] = Rect {
            min_x: coords[0][i] as f64 - hw - opt.gap.0 / 2.0,
            max_x: coords[0][i] as f64 + hw + opt.gap.0 / 2.0,
            min_y: coords[1][i] as f64 - hh - opt.gap.1 / 2.0,
            max_y: coords[1][i] as f64 + hh + opt.gap.1 / 2.0,
        };
    }

    // "remove constraints from previous iteration": C deletes the previous
    // pass's overlap constraints without unlinking them, so the variables'
    // in/out lists keep stale pointers; the port models the intended removal
    // by dropping every overlap constraint's links (the global ones, ids
    // below `gm`, are never deleted and keep theirs).  This has to happen
    // BEFORE this pass's constraints are generated: they are appended with
    // ids at or above `gm` as well.
    if e.m > 0 {
        e.vpsc.clear_links_from(e.gm);
    }

    let csol: Vec<usize> = if genclusters {
        let mut csol: Vec<usize> = Vec::new();
        for i in 0..opt.clusters.nclusters {
            let cn = opt.clusters.clustersizes[i];
            let mut cvs: Vec<usize> = Vec::with_capacity(cn + 2);
            let mut cbb: Vec<Rect> = Vec::with_capacity(cn + 2);
            let mut container = Rect {
                min_x: f64::MAX,
                min_y: f64::MAX,
                max_x: -f64::MAX,
                max_y: -f64::MAX,
            };
            for j in 0..cn {
                let iv = opt.clusters.clusters[i][j];
                cvs.push(iv);
                cbb.push(bb[iv]);
                container.min_x = container.min_x.min(bb[iv].min_x);
                container.min_y = container.min_y.min(bb[iv].min_y);
                container.max_x = container.max_x.max(bb[iv].max_x);
                container.max_y = container.max_y.max(bb[iv].max_y);
            }
            opt.clusters.bb[i] = container;
            cvs.push(n + 2 * i);
            cvs.push(n + 2 * i + 1);
            cbb.push(container);
            cbb.push(container);
            if k == 0 {
                cbb[cn].max_x = container.min_x + 0.0001;
                cbb[cn + 1].min_x = container.max_x - 0.0001;
                csol.extend(e.vpsc.generate_x(&cbb, &cvs, transitive_closure));
            } else {
                cbb[cn].max_y = container.min_y + 0.0001;
                cbb[cn + 1].min_y = container.max_y - 0.0001;
                csol.extend(e.vpsc.generate_y(&cbb, &cvs));
            }
        }
        // generate top level constraints
        let cn = opt.clusters.ntoplevel + opt.clusters.nclusters;
        let mut cvs: Vec<usize> = Vec::with_capacity(cn);
        let mut cbb: Vec<Rect> = Vec::with_capacity(cn);
        for i in 0..opt.clusters.ntoplevel {
            let iv = opt.clusters.toplevel[i];
            cvs.push(iv);
            cbb.push(bb[iv]);
        }
        // make dummy variables for clusters
        for i in opt.clusters.ntoplevel..cn {
            let id = e.vpsc.new_var(1.0, 1.0);
            cvs.push(id);
            let j = i - opt.clusters.ntoplevel;
            cbb.push(opt.clusters.bb[j]);
        }
        if k == 0 {
            csol.extend(e.vpsc.generate_x(&cbb, &cvs, transitive_closure));
        } else {
            csol.extend(e.vpsc.generate_y(&cbb, &cvs));
        }
        // remap the constraints from the temporary dummy vars to the cluster
        // left/right vars
        for i in opt.clusters.ntoplevel..cn {
            let j = i - opt.clusters.ntoplevel;
            // the change in the required gap: from a source rectangle the
            // size of the cluster bounding box to a zero-width (in x; zero
            // height in y) rectangle is half the bb extent
            let dgap = if k == 0 {
                -(cbb[i].max_x - cbb[i].min_x) / 2.0
            } else {
                -(cbb[i].max_y - cbb[i].min_y) / 2.0
            };
            e.vpsc.remap_in(cvs[i], n + 2 * j, dgap);
            e.vpsc.remap_out(cvs[i], n + 2 * j + 1, dgap);
        }
        csol
    } else {
        let vars: Vec<usize> = (0..n).collect();
        if k == 0 {
            e.vpsc.generate_x(&bb, &vars, transitive_closure)
        } else {
            e.vpsc.generate_y(&bb, &vars)
        }
    };

    let mut cs = e.gcs.clone();
    cs.extend(csol);
    e.m = cs.len();
    e.cs = cs.clone();
    e.vpsc.new_inc(e.solver_n, cs);
}

/// `removeoverlaps` (quad_prog_vpsc.c:564-582) — the `noverlap == 2`
/// post-pass: solve x then y, statically.
pub fn remove_overlaps(
    n: usize,
    coords: &mut [Vec<f32>],
    opt: &mut IpsSepOptions,
    rand: &mut GlibcRand,
    diag: &mut Diagnostics,
) {
    let mut e = init_cmaj_vpsc(n, None, &mut [], opt, 0, rand, diag).expect("removeoverlaps env");
    generate_nonoverlap_constraints(&mut e, 1.0, coords, 0, true, opt);
    e.vpsc.solve_vpsc();
    for i in 0..n {
        coords[0][i] = e.vpsc.pos(i) as f32;
    }
    generate_nonoverlap_constraints(&mut e, 1.0, coords, 1, false, opt);
    e.vpsc.solve_vpsc();
    for i in 0..n {
        coords[1][i] = e.vpsc.pos(i) as f32;
    }
}
