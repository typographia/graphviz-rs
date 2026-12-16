//! The neato family's shared machinery — `lib/neatogen`'s init half, the
pub mod adjust; pub mod closest; pub mod compute_hierarchy; pub mod constrained_majorization; pub mod constrained_majorization_ipsep; pub mod constraint; pub mod embed; pub mod engine; pub mod kk; pub mod kkdist;
pub mod kkutils; pub mod legal; pub mod lu; pub mod matrix; pub mod opt_arrangement; pub mod overlap; pub(crate) mod multispline; pub mod poly; pub mod postproc;
pub mod quad_prog_solve; pub mod quad_prog_vpsc; pub mod router; pub mod sgd; pub mod smart_ini_x; pub mod solve; pub mod splines; pub mod state; pub mod stress; pub mod voronoi; pub mod vpsc;
