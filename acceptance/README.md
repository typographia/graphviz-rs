# Graphviz compatibility acceptance layers

Three complementary layers live here; none replaces the byte-exact golden
pipeline in `../cross-validate/`.

1. **Upstream pytest acceptance** (`upstream/`) — adapts the pinned Graphviz
   16.1.3 Python regression suite to `graphviz-rs` (unmodified upstream tests,
   compatibility `nop` shim, engine argv[0] wrappers, `gvgen` Rust tool,
   `gvpr` Python compatibility tool, explicit scope skips, frozen
   `baseline.json`, generated `BASELINE.md`).  Run:
   `python3 acceptance/upstream/run_upstream_tests.py --python <venv-python>`.
   Tcl tests are explicit skips; see `tcl/README.md` for the planned
   `coreseekdev/rtcl` reuse.
2. **Python binding compatibility** (`python/gv.py`) — pure-Python `gv` module
   mirroring the Graphviz SWIG binding surface (`digraph`, `graph`, `read`,
   `readstring`, `node`, `edge`, `setv`/`getv`, iterators, `layout`, `render`)
   and backed by the Rust CLI.  Self-test: `python3 acceptance/python/test_gv.py`.
   Upstream `tclpkg/gv/test.py` also runs with `PYTHONPATH=acceptance/python`.
3. **Byte-exact corpus parity** (`../cross-validate/`) — the primary oracle
   against the locally built C reference 16.1.3 (with GTS) plus named REF_NONDET
   allocator-dependent exclusions.

Do not turn allocator-dependent C outputs into failure targets: C `fdp` orders
derived edges by raw pointer address and `IncVPSC::splitBlocks` walks a
pointer-order `std::set`, so `GLIBC_TUNABLES=glibc.malloc.tcache_count` moves the
reference's own bytes (`README.md` REF_NONDET section,
`docs/specs/2026-10-22-rebuild-stderr-report.md`).  The upstream plugin records
that policy and centralizes such exclusions in `_ALLOCATOR_DEPENDENT_PREFIXES`.
