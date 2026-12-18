//! Minimal vendored subset of `dendro-peg-grammar` (crates/grammar in
//! dendro-peg @ 494a8bb, Apache-2.0): only the generic PEG rule/expression
//! IR and the DuckDB-derived `parse_peg_rules` parser.  DuckDB-specific
//! loader/keyword/overlay modules are intentionally omitted so the parser
//! generator stays self-contained and zero-dependency.
//!
//! `grammar.rs` is copied verbatim from dendro-peg; see PROVENANCE.md.
#![forbid(unsafe_code)]
// Vendored verbatim from dendro-peg @ 494a8bb; keep the upstream spelling.
#![allow(
    clippy::enum_variant_names,
    reason = "vendored unmodified dendro-peg grammar parser keeps upstream enum names"
)]

pub mod grammar;

pub use grammar::{Expr, Grammar, GrammarError, Rule, parse_peg_rules, parse_single_rule};
