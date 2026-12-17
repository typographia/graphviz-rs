//! The sfdp layout engine (M2 W8) — `lib/sfdpgen` behind the P25
//! The wasm/web build only needs the shared sparse matrix and stress-smoother
//! helpers reachable from nop overlap adjustment, so the engine body and its
//! native helpers are compiled out there.
#[cfg(not(target_family = "wasm"))]
pub(crate) mod engine;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod multilevel;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod postprocess;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod quadtree;
pub(crate) mod smoother;
pub(crate) mod sparse;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod spring_electrical;
#[cfg(not(target_family = "wasm"))]
pub(crate) use engine::sfdp_layout;
