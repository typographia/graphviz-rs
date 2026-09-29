//! The dot engine — `lib/dotgen`, one Rust module per C file (design §4's
//! 1:1 rule, which keeps oracle diffing mechanical).  [`dotinit`] is the
//! wired entry ([`dotinit::dot_layout_entry`], called by
//! `crate::gvc::DotEngine`); since T3 the rank phase is real
//! ([`rank::dot_rank`] at dotinit.c:306, with [`ns`] behind it):
//!
//! | module | C file | wired | first wired caller |
//! |---|---|---|---|
//! | [`acyclic`] | acyclic.c | **yes (T3)** | `dot1_rank` (rank.c:514) |
//! | [`aspect`] | aspect.c | **yes (T2)** | `dotLayout` (dotinit.c:300) |
//! | [`class1`] | class1.c | **yes (T3)** | `dot1_rank` (rank.c:513) |
//! | [`class2`] | class2.c | no | `expand_cluster` (cluster.c:282, T4) |
//! | [`cluster`] | cluster.c | **yes (T3), `mark_clusters`** | `class1` (class1.c:68) |
//! | [`compound`] | compound.c | no (T7 library module) | `dotLayout` (dotinit.c:339, T6's sequencer) |
//! | [`conc`] | conc.c | **yes (T6)** | `dot_position` (position.c:133, concentrate) |
//! | [`decomp`] | decomp.c | **yes (T3)** | `dot1_rank` (rank.c:515/:519) |
//! | [`dotinit`] | dotinit.c | **yes (T2)** | `DotEngine::layout` (gvc.rs) |
//! | [`dotsplines`] | dotsplines.c | no (T6b router) | `dot_layout` (dotinit.c:334) |
//! | [`flat`] | flat.c | **yes (T5)** | `dot_position` (position.c:139) |
//! | [`mincross`] | mincross.c | **yes (T4)** | `dot_mincross` (dotinit.c:312) |
//! | [`ns`] | lib/common/ns.c | **yes (T3)** | `rank1`/`dot2_rank` (rank.c:462/:1107) |
//! | [`position`] | position.c | **yes (T5)** | `dot_position` (dotinit.c:322) |
//! | [`rank`] | rank.c | **yes (T3)** | `dotLayout` (dotinit.c:306) |
//! | [`sameport`] | sameport.c | **yes (T6)** | `dot_layout` (dotinit.c:333) |
//!
//! T6 landed [`dotsplines`]/[`conc`]/[`sameport`]; the integration wired
//! [`conc`] (position.c:133) and [`sameport`] (dotinit.c:333), while
//! [`dotsplines`] stays unwired — the lib/common router stack behind it
//! (routespl.c/pathplan) is the recorded T6b boundary set.  fastgr.c
//! has no module: its primitives landed on [`state`] at T2 (C's one
//! `edge_t`/`node_t` pool), and the one T6 gap there — `delete_flat_edge`'s
//! canonical transcription — is mincross.rs's (state.rs's module docs).
//! (T2's `collapse.rs` — the reduced §3.3 mutation — was deleted at T3 per
//! controller pre-ruling T3-R2: [`rank`] absorbs it, keeping the mutation
//! single-application.)  T7's [`compound`] landed as a callable library
//! module (its `dot_compoundEdges` caller is dotinit.c:339, the T6
//! sequencer's tail) and `crate::layout::support::pack` hosts lib/pack —
//! the two unwired T7 units.

pub mod acyclic;
pub mod aspect;
pub mod class1;
pub mod class2;
pub mod cluster;
pub mod compound;
pub mod conc;
pub mod decomp;
pub mod dotinit;
pub mod dotsplines;
pub mod flat;
pub mod mincross;
pub mod ns;
pub mod position;
pub mod rank;
pub mod sameport;
pub mod state;
