# Upstream Graphviz pytest acceptance baseline

- upstream: /home/nzinfo/src.svg/graphviz-16.1.3 (16.1.3)
- command: `python -m pytest -q -m 'not slow' tests/test_regression.py tests/test_misc.py tests/test_tools.py tests/test_examples.py tests/test_c_utils.py`
- outcome: passed=2442, known_failures=5, new_failures=0, skipped=207, xfailed=12, xpassed=2
- plugin scope skips: unsupported formats/tools, C ABI/plugin tests, Tcl (`tclsh` blocked; see ../tcl/README.md), and allocator-sensitive byte oracles
- python gv compatibility (upstream tclpkg/gv/test.py): OK

## Allocator-dependent reference (REF_NONDET)

REF_NONDET: C fdp derived-node edge ordering and IncVPSC splitBlocks depend on glibc malloc/tcache address order. Those outputs are not byte oracles and are not port defects; see README.md and docs/specs/2026-10-22-rebuild-stderr-report.md.

## Known failures (explicit baseline)

- `tests/test_regression.py::test_2179` — pinned C reference 16.1.3 (no-pango build) emits the same double-prefixed warning; upstream test assumes different font metrics/config
- `tests/test_regression.py::test_2179_1` — pinned C reference 16.1.3 (no-pango build) emits the same double-prefixed warning; upstream test assumes different font metrics/config
- `tests/test_regression.py::test_2413[2413_2.dot]` — pinned C reference 16.1.3 emits the same non-ASCII width warning; upstream test assumes a different font/encoding config
- `tests/test_regression.py::test_2436` — upstream strict xfail (issue 2436); our nop/canon shim satisfies the assertion, so pytest reports strict XPASS
- `tests/test_regression.py::test_2835` — upstream strict xfail (issue 2835); graphviz-rs clone keeps cluster attrs scoped to the subgraph, so pytest reports strict XPASS

## Fixed baseline entries (baseline can shrink)

- none in this run
