//! The sfdp layout engine (M2 W8) — `lib/sfdpgen` behind the P25
//! [`LayoutEngine`](crate::layout::LayoutEngine) trait.  One Rust file per
//! C file: [`sparse`] = the `lib/sparse` slices (SparseMatrix.c + general.c)
//! sfdp alone drives, [`quadtree`] = QuadTree.c, [`multilevel`] =
//! Multilevel.c, [`spring_electrical`] = spring_electrical.c,
//! [`postprocess`] = post_process.c + sparse_solve.c, and this file =
//! sfdpinit.c.  Everything else — setSeed, graphAdjustMode, ccomps, pack,
//! spline_edges, the post pass — is the landed shared stack consumed at
//! sfdp's call shape, never a fork (the AD-4 law).

pub(crate) mod multilevel;
pub(crate) mod quadtree;
pub(crate) mod sparse;
