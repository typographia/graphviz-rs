//! `ir-opt` (T-073): a host-only pass-pipeline driver over Drawing IR.
//!
//! The tool reads and writes the columnar chunk container format
//! ([`drawing_ir::StorageModule`] / [`drawing_ir::ContainerView`]) by default
//! and can fall back to canonical text for debugging (`--text`,
//! `--emit-text`).  It exercises the T-070 [`drawing_ir::pass`] machinery:
//! recursive schedules, scope anchors, analysis invalidation, the ChangeLog
//! provenance tree and boundary verification.
//!
//! This crate is deliberately *not* a dependency of the web/wasm bindings and
//! must never be added to a wasm feature list.  It is a native host binary
//! with no external dependencies.

#![forbid(unsafe_code)]

pub mod cli;
pub mod driver;
pub mod pass_catalog;
pub mod pipeline;
