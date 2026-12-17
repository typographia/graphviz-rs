//! `lib/neatogen/quad_prog_vpsc.c` — the VPSC-constrained majorization the
use crate::common::rng::GlibcRand;
use crate::layout::Diagnostics;
use crate::layout::neato::compute_hierarchy::compute_hierarchy;
use crate::layout::neato::quad_prog_solve::unpack_matrix;
use crate::layout::neato::state::VtxData;
use crate::layout::neato::vpsc::{Rect, Vpsc};
const QUAD_PROG_TOL: f32 = 1e-4;
#[derive(Clone, Debug, Default)]
pub struct ClusterData {
    pub nvars: usize,
    pub nclusters: usize,
    pub clusters: Vec<Vec<usize>>,
    pub clustersizes: Vec<usize>,
    pub ntoplevel: usize,
    pub toplevel: Vec<usize>,
    pub bb: Vec<Rect>,
}
impl ClusterData {
    pub fn is_empty(&self) -> bool {
        self.nclusters == 0
    }
}
#[derive(Clone, Debug, Default)]
pub struct IpsSepOptions {
    pub diredges: i32,
    pub edge_gap: f64,
    pub noverlap: i32,
    pub gap: (f64, f64),
    pub nsize: Vec<(f64, f64)>,
    pub clusters: ClusterData,
}
pub struct CMajEnvVpsc {
    pub a: Option<Vec<Vec<f32>>>,
    pub nv: usize,
    pub nldv: usize,
    pub ndv: usize,
    pub m: usize,
    pub gm: usize,
    pub cs: Vec<usize>,
    pub gcs: Vec<usize>,
    pub vpsc: Vpsc,
    solver_n: usize,
    pub f1: Vec<f32>,
    pub f2: Vec<f32>,
    pub f3: Vec<f32>,
}
fn assign_digcola_levels(
    ordering: &[i32],
    n: usize,
    level_inds: &[i32],
    num_divisions: usize,
) -> Vec<Vec<usize>> {
    let mut levels: Vec<Vec<usize>> = Vec::with_capacity(num_divisions + 1);
    let first = level_inds.first().map_or(n, |&v| v as usize);
    levels.push((0..first).map_collect(|i| ordering[i] as usize));
    for i in 1..num_divisions {
        let start = level_inds[i - 1] as usize;
        let stop = level_inds[i] as usize;
        levels.push((start..stop).map_collect(|j| ordering[j] as usize));
    }
    if num_divisions > 0 {
        let start = level_inds[num_divisions - 1] as usize;
        levels.push((start..n).map_collect(|i| ordering[i] as usize));
    }
    levels
}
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
        cs.clone_from(&gcs);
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
    let a =
        e.a.as_ref()
            .expect("constrained majorization needs the Laplacian");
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
        let alpha = if denominator != 0.0 {
            numerator / denominator
        } else {
            1.0
        };
        for i in 0..n {
            place[i] -= alpha * e.f1[i];
        }
        if e.m > 0 {
            for i in 0..n {
                e.vpsc.set_desired(i, place[i] as f64);
            }
            e.vpsc.satisfy_vpsc();
            for i in 0..n {
                place[i] = e.vpsc.pos(i) as f32;
            }
        }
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
        let beta = if denominator.to_bits() != 0 && denominator.to_bits() != (-0.0f32).to_bits() {
            numerator / denominator
        } else {
            1.0
        };
        let mut test = 0.0f32;
        for i in 0..n {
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
        n -= 2 * opt.clusters.nclusters;
    }
    let mut nsize_scale = nsize_scale_in;
    if k == 0 {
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
        let cn = opt.clusters.ntoplevel + opt.clusters.nclusters;
        let mut cvs: Vec<usize> = Vec::with_capacity(cn);
        let mut cbb: Vec<Rect> = Vec::with_capacity(cn);
        for i in 0..opt.clusters.ntoplevel {
            let iv = opt.clusters.toplevel[i];
            cvs.push(iv);
            cbb.push(bb[iv]);
        }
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
        for i in opt.clusters.ntoplevel..cn {
            let j = i - opt.clusters.ntoplevel;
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
        let vars: Vec<usize> = (0..n).collect_vec();
        if k == 0 {
            e.vpsc.generate_x(&bb, &vars, transitive_closure)
        } else {
            e.vpsc.generate_y(&bb, &vars)
        }
    };
    let mut cs = e.gcs.clone();
    cs.extend(csol);
    e.m = cs.len();
    e.cs.clone_from(&cs);
    e.vpsc.new_inc(e.solver_n, cs);
}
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
use crate::common::iter::IteratorExt as _;
