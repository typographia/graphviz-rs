# Provenance

Source: `dendro-peg`, commit `494a8bb` (repository
`https://github.com/dendrodb/dendro-peg`), crate `crates/grammar`
(`dendro-peg-grammar`), licensed under Apache-2.0 (see `LICENSE`).

The vendored file `src/grammar.rs` is an unmodified copy of
`crates/grammar/src/grammar.rs` from that commit.  It is itself a faithful port
of DuckDB v2.0.1's `PEGParser::ParseRules` (`src/parser/peg/peg_parser.cpp`,
MIT); see `NOTICE` for the upstream DuckDB notice.

`src/lib.rs` and `Cargo.toml` are a minimal extraction exposing only the
generic PEG grammar IR/parser (no DuckDB loader, keyword maps, overlays,
filesystem access, or runtime).  No files are read at runtime by the generated
parser; the generator tool runs only at development/check time.

Local adaptation: moved the existing `#[cfg(test)] mod tests` block to the end of `src/grammar.rs` (items unchanged) so workspace clippy `--all-targets -D warnings` accepts the vendored crate; see harness clippy gate.
