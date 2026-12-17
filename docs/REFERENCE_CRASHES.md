# Reference-crash inputs: reported as errors

This file records inputs where the upstream Graphviz 16.1.3 C build hits
undefined behavior or a live `assert` (SIGSEGV/SIGABRT). **graphviz-rs does
not crash-match these inputs.** It stops the operation with a normal error
instead:

- exit code `1`;
- zero bytes on stdout;
- a clean `Error: ...` line on stderr that names the C anchor/site;
- no Rust `thread 'main' panicked` output and no signal death.

This is a deliberate divergence from the C reference. Previously these legs
were tracked as `CRASH_FOR_CRASH` (reference rc 139/134 vs port rc 101
panic); the sweep now records them separately as `REF_CRASH_REPORTED` in
`cross-validate/sweep_formats.sh`.

## Implementation

- Plumbed layout failures return `LayoutFailure::Aborted` (for example the
  two `twopi` NULL-center / NULL-`circleLayout` paths in
  `graphviz/src/layout/twopi/mod.rs`), which the CLI prints as
  `Error: ...` with exit code 1.
- Deeply embedded C-crash parity panics and `common::c_assert_fail` /
  `common::c_unreachable` panic sites are caught at the CLI boundary in
  `graphviz/src/cli.rs` (`run` wraps `run_inner` in
  `catch_unwind` with a suppressed panic hook) and converted to the same
  `Error: ...` exit-1 shape.

## Known reachable instances

| Input / condition | C reference site | Reference behavior | graphviz-rs |
|---|---|---|---|
| `twopi` with `root="x"` (missing/empty/unresolvable root) on a single-node graph | `twopiinit.c:151 + id.c:145` (`agnameof(NULL)`) | SIGSEGV, rc 139, silent | `Error: twopi: root node could not be resolved ...`, rc 1 |
| `twopi` with `node [root=x]` and no local root on a single-node component | `twopiinit.c:112` / `:134` | SIGSEGV, rc 139, silent | `Error: twopi: cannot mark a root ...`, rc 1 |
| `osage -Gpackmode=aspect` | `osageinit.c:143-146` / `pack.c:930-940` (NULL `putRects`) | SIGSEGV, rc 139, silent | `Error: ...`, rc 1 |
| `patchwork` area overflow (`area=1000000000000`, etc.) | `patchwork.c:177-178` / `tree_map.c:110-111` | SIGSEGV, rc 139, silent | `Error: ...`, rc 1 |
| `dot` `vspace` rank underflow (root edge-label shape) | `dotsplines.c:1559-1562` | SIGSEGV, rc 139, silent | `Error: ...`, rc 1 |
| `dot` `flat_limits` rank-0 flat edge guard | `flat.c:110` | C segfault path | `Error: ...`, rc 1 |
| `neato` `mode=ipsep` cycle error | `solve_VPSC.cpp:190` (uncaught throw) | SIGABRT, rc 134 | `Error: ...Cycle Error!...`, rc 1 |
| `neato` `mode=ipsep` / `overlap=ipsep` clustered component | `neatoinit.c:230` / `util/bitarray.h:81` | SIGABRT, rc 134 | `Error: ...`, rc 1 |
| `neato -Gmode=hier` empty block | `quad_prog_solve.c:365` / `util/list.c:211` | SIGABRT, rc 134 | `Error: ...`, rc 1 |
| `neato` KK model `circuit`/`mds` OOB matrix write | AGSEQ-indexed matrix write | SIGSEGV | `Error: ...`, rc 1 |
| `fdp` cluster name collision (`graph { subgraph cluster_x { c } cluster_x; }`) | `comp.c:70-131` / `util/bitarray.h:66` | SIGABRT, rc 134 | `Error: ...`, rc 1 |
| `fdp` `splines=compound` cluster port list-front | `clusteredges.c:227` / `util/list.c:211` | SIGABRT, rc 134 | `Error: ...`, rc 1 |
| `circo` `overlap=voronoi`/`scale` derived image without `ND_shape` | `circularinit.c:213` / `poly.c:189` | SIGSEGV, rc 139 | `Error: ...`, rc 1 |
| `circo` xlabel center outside `int` range (`perf-mixed-m.gv`) | `xlabels.c:513-514` | SIGABRT, rc 134 | `Error: ...`, rc 1 |
| Huge `margin` overflowing C's `gv_trim_zeros` buffer (`1e45`/`1e46`/`-1e45`) | `gvdevice.c:500` | SIGABRT, rc 134 | `Error: ...`, rc 1 |
| `Knop1` crow arrowhead with `penwidth=0` | reference SIGABRT path | SIGABRT, rc 134 | `Error: ...`, rc 1 |
| `ortho` internal `chanSearch` assert / degenerate shortest path | `ortho.c:141, 389-390, 760` | SIGABRT/SIGSEGV path | `Error: ...`, rc 1 |
| `sfdp` invalid ideal-dist scheme, remaining live asserts | corresponding C asserts | SIGABRT path | `Error: ...`, rc 1 |

The six previously pinned instances in `twopi_c.rs`, `osage_c.rs`,
`patchwork_c.rs`, `ta_fix_c.rs`, `neato_ipsep_c.rs`, `neato_hier_c.rs`,
`fdp_c.rs`, `margin_c.rs` and `circo_c.rs` now assert rc `1` and the clean
`Error:` output while still documenting the reference's signal death as the
missing byte oracle.

