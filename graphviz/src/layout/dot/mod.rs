//! The dot engine — `lib/dotgen`, one Rust module per C file (design §4's
//! 1:1 rule, which keeps oracle diffing mechanical).  [`dotinit`] is the
//! wired entry ([`dotinit::dot_layout_entry`], called by
//! `crate::gvc::DotEngine`); the phase modules below are complete, compiled,
//! and unwired at T2, each with its caller anchor:
//!
//! | module | C file | wired at T2 | first wired caller |
//! |---|---|---|---|
//! | [`acyclic`] | acyclic.c | no | `dot1_rank` (rank.c:514, T3) |
//! | [`aspect`] | aspect.c | **yes** | `dotLayout` (dotinit.c:300) |
//! | [`class1`] | class1.c | no | `dot1_rank` (rank.c:513, T3) |
//! | [`class2`] | class2.c | no | `expand_cluster` (cluster.c:282, T4) |
//! | [`cluster`] | cluster.c | mark only, via [`collapse`] | `class1`/`class2`/mincross (T3/T4) |
//! | [`collapse`] | rank.c's mutation slice | **yes** | `dotLayout` (dotinit.c:306) |
//! | [`decomp`] | decomp.c | no | `dot1_rank` (rank.c:515, T3) |
//! | [`dotinit`] | dotinit.c | **yes** | `DotEngine::layout` (gvc.rs) |
//!
//! T6's `dotsplines`/`conc`/`flat`/`fastgr`/`sameport` and T7's
//! `compound` do not exist yet; the fast-graph primitives they share live on
//! [`state`] (C's one `edge_t`/`node_t` pool).

pub mod acyclic;
pub mod aspect;
pub mod class1;
pub mod class2;
pub mod cluster;
pub mod collapse;
pub mod decomp;
pub mod dotinit;
pub mod state;
