//! The neato family's shared machinery — `lib/neatogen`'s init half, the
//! post-layout pass, the adjust/overlap family and the spline router — the
//! pieces every M2 engine (neato, fdp, sfdp, twopi, circo, patchwork, osage)
//! consumes and no engine owns (design `2026-10-03-m2-all-engines-design.md`
//! §5).  W1 lands the state tables + the init half ([`state`]) with the nop
//! path as its first (once-rule) consumer; the waves add their halves here
//! rather than forking copies.

pub mod adjust;
pub mod closest;
pub mod compute_hierarchy;
pub mod constrained_majorization;
pub mod constrained_majorization_ipsep;
pub mod constraint;
pub mod vpsc;
pub mod embed;
pub mod engine;
pub mod kk;
pub mod legal;
pub mod kkdist;
pub mod kkutils;
pub mod lu;
pub mod matrix;
pub mod opt_arrangement;
pub mod postproc;
pub mod quad_prog_solve;
pub mod quad_prog_vpsc;
pub mod router;
pub mod poly;
pub mod solve;
pub mod splines;
pub mod sgd;
pub mod smart_ini_x;
pub mod state;
pub mod stress;
pub mod voronoi;
