# Upstream Graphviz pytest acceptance baseline

- upstream: /home/nzinfo/src.svg/graphviz-16.1.3 (16.1.3)
- command: `python -m pytest -q -m 'not slow' tests/test_regression.py tests/test_misc.py tests/test_tools.py tests/test_examples.py tests/test_c_utils.py`
- outcome: passed=2382, known_failures=45, new_failures=0, skipped=227, xfailed=53, xpassed=1
- plugin scope skips: unsupported formats/tools, C ABI/plugin tests, Tcl (`tclsh` blocked; see ../tcl/README.md), and allocator-sensitive byte oracles
- python gv compatibility (upstream tclpkg/gv/test.py): OK

## Allocator-dependent reference (REF_NONDET)

REF_NONDET: C fdp derived-node edge ordering and IncVPSC splitBlocks depend on glibc malloc/tcache address order. Those outputs are not byte oracles and are not port defects; see README.md and docs/specs/2026-10-22-rebuild-stderr-report.md.

## Known failures (explicit baseline)

- `tests/test_regression.py::test_1879` — usershape/<IMG> embedding is an explicit unimplemented loud boundary; image file is present and cwd handling is correct
- `tests/test_regression.py::test_2168_2` — fdp runtime panic/exit 101 on upstream issue 2168 fixture
- `tests/test_regression.py::test_2168_5` — fdp missing warning when bounding boxes of nodes touch (fallback straight-line path)
- `tests/test_regression.py::test_2179` — pinned C reference 16.1.3 (no-pango build) emits the same double-prefixed warning; upstream test assumes different font metrics/config
- `tests/test_regression.py::test_2179_1` — pinned C reference 16.1.3 (no-pango build) emits the same double-prefixed warning; upstream test assumes different font metrics/config
- `tests/test_regression.py::test_2257` — legacy GV_FILE_PATH refusal behavior not implemented
- `tests/test_regression.py::test_2396[--filepath]` — --filepath/imagepath image lookup option not implemented
- `tests/test_regression.py::test_2413[2413_2.dot]` — pinned C reference 16.1.3 emits the same non-ASCII width warning; upstream test assumes a different font/encoding config
- `tests/test_regression.py::test_2436` — upstream strict xfail (issue 2436); our nop/canon shim satisfies the assertion, so pytest reports strict XPASS
- `tests/test_regression.py::test_2643` — twopi runtime panic/exit 101 on upstream issue 2643 fixture
- `tests/test_regression.py::test_2717` — fdp runtime panic/exit 101 on upstream issue 2717 fixture
- `tests/test_regression.py::test_2750` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2759[2759.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2759[2759_1.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2762[2762.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2762[2762_1.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2764[2764.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2764[2764_1.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2765[2765.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2765[2765_1.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2773[2773.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2773[2773_1.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2774[2774.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2774[2774_1.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2776[2776.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2776[2776_1.dot]` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2778` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2780` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2783` — runtime panic/exit 101 on upstream adversarial/edge-case fixture (known port hardening gap)
- `tests/test_regression.py::test_2821[2821_0.dot]` — usershape/<IMG> embedding is an explicit unimplemented loud boundary
- `tests/test_regression.py::test_2821[2821_1.dot]` — HTML-like label parser rejects whitespace around <IMG .../>; upstream issue 2821 whitespace acceptance gap
- `tests/test_regression.py::test_2821[2821_2.dot]` — HTML-like label parser rejects whitespace around <IMG .../>; upstream issue 2821 whitespace acceptance gap
- `tests/test_regression.py::test_2835` — upstream strict xfail (issue 2835); graphviz-rs clone keeps cluster attrs scoped to the subgraph, so pytest reports strict XPASS
- `tests/test_regression.py::test_2884` — SVG _background replay on a gradient bgcolor does not emit the background fill polygon
- `tests/test_regression.py::test_827` — runtime panic in dot conc (conc.rs index 0 on empty list) on upstream b15.gv fixture
- `tests/test_regression.py::test_MR_5107[5107_1.svg]` — SVG user image intrinsic width/height parsing not implemented
- `tests/test_regression.py::test_MR_5107[5107_2.svg]` — SVG user image intrinsic width/height parsing not implemented
- `tests/test_regression.py::test_MR_5107[5107_3.svg]` — SVG user image intrinsic width/height parsing not implemented
- `tests/test_regression.py::test_MR_5107[5107_4.svg]` — SVG user image intrinsic width/height parsing not implemented
- `tests/test_regression.py::test_MR_5107[5107_5.svg]` — SVG user image intrinsic width/height parsing not implemented
- `tests/test_regression.py::test_MR_5107[5107_6.svg]` — SVG user image intrinsic width/height parsing not implemented
- `tests/test_regression.py::test_MR_5107[5107_7.svg]` — SVG user image intrinsic width/height parsing not implemented
- `tests/test_regression.py::test_MR_5107[5107_8.svg]` — SVG user image intrinsic width/height parsing not implemented
- `tests/test_regression.py::test_control_characters_in_error` — error diagnostic sanitization differs for control characters in image attribute values
- `tests/test_regression.py::test_xdot_slash_span` — xdot T-string backslash escaping/length for _background text differs

## Fixed baseline entries (baseline can shrink)

- none in this run
