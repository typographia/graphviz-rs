# graphviz-rs

A pure-Rust port of [Graphviz](https://gitlab.com/graphviz/graphviz) **16.1.3**, built around one hard contract: **byte-for-byte compatibility with the pinned C reference**. The C source is the behavioral oracle; unported features fail loudly (exit 1, zero stdout) instead of silently producing different output.

**Status: 1.1.0 — port complete.** All eight layout engines plus the `nop` reference family and every loadable render/device format of the reference build except the three PostScript cores are implemented and cross-validated at ε = 0. (`vt*` device names appear in the plugin list like C, but their `cairo` renderer dependency is absent, so they never load in either build.)

## Features

- **Layout engines**: `dot`, `neato`, `fdp`, `sfdp`, `twopi`, `circo`, `osage`, `patchwork`, plus `nop`, `nop1`, `nop2`.
- **Output formats**: `canon`, `cmap`, `cmapx`, `cmapx_np`, `dot`, `dot_json`, `fig`, `gv`, `imap`, `imap_np`, `ismap`, `json`, `json0`, `pic`, `plain`, `plain-ext`, `pov`, `svg`, `svg_inline`, `svgz`, `tk`, `xdot`, `xdot1.2`, `xdot1.4`, `xdot_json`.
- **DOT language**: full cgraph lexer/parser/writer, HTML-like and record labels, clusters, ports, compass points, splines (`curved`, `ortho`, `polyline`, `line`), gradients, layers, map data, overlap removal (`voronoi`, `scale`, `compress`, `scaleXY`, `ortho*`/`portho*`, `vpsc`, `ipsep`, `prism`), `normalize`/`scale`, `viewport`/`size`/`ratio` page transforms.
- **Byte-exact details**: glibc-compatible `printf` transcription, x86/glibc-compatible `qsort` and `rand`, C-order stable iteration over hash tables, exact diagnostic text and exit codes.
- **Tools**: `dot` plus compatible CLIs `gvgen`, `ccomps`, `edgepaint`, `gvmap`.
- **WebAssembly**: `graphviz-rs-web` (`wasm-bindgen`), pure Rust with no C toolchain; full-engine release wasm stays under 2.3 MB (2 MB baseline + 0.3 MB exemption for the optional per-subgraph layout feature).
- **No default heavy deps**: only pure-Rust `flate2` (`miniz_oxide`) for the `svgz` device; `--no-default-features --features core,svgz` builds the minimal core with svgz and no engines.

## Quick start

```bash
git clone --recurse-submodules https://github.com/typographia/graphviz-rs.git
cd graphviz-rs

cargo run -p graphviz-rs --bin dot -- -Tsvg graph.gv -o graph.svg
echo 'digraph { a -> b }' | cargo run -p graphviz-rs --bin dot -- -Tsvg
cargo run -p graphviz-rs --bin dot -- -V
# dot - graphviz version 16.1.3
```

The submodule (`tools/rust-perf-lint`) must be checked out because every cargo command resolves an optional path dependency inside it:

```bash
git submodule update --init
```

### CLI

`dot` accepts the standard Graphviz driver flags, including `-K<engine>`, `-T<format>`, `-o <file>`, `-O`, `-P`, `-c`, `-v`, `-V`, `-?`, and `-l`/`-L` limits. Unsupported options and formats report named errors and fail with exit 1.

### WebAssembly

```bash
cargo build -p graphviz-rs-web --release --target wasm32-unknown-unknown
# or, with wasm-pack:
wasm-pack build web --release --target web
```

The wasm module exposes:

- `version() -> String`
- `convert(text: &str, format: &str) -> Result<String, JsValue>` with formats `canon`, `dot`/`gv`, `plain`, `svg`/`svg-dot`, `svg-nop`, `svg-nop1`, `svg-nop2` (default instance, optional feature off)
- `class Graphviz`: `new Graphviz(subgraphLayouts: boolean)`, `version()`, `convert(text, format)` — the caller explicitly declares at construction whether optional per-subgraph layout engines are enabled.

### Optional per-subgraph layout engines

Reference Graphviz 16.1.3 only honours `layout=` on the root graph (subgraph `layout=` is invalid/ignored). graphviz-rs can optionally treat an explicit subgraph `layout=<engine>` as a nested layout override:

- **Off by default**: with the feature off, parsing, diagnostics and output remain byte-compatible with the reference.
- **Explicit opt-in**: construct a library/wasm instance with the flag set, or pass the CLI flag:
  - Rust: `Graphviz::new(true)` (or `Graphviz::with_options(GraphvizOptions { subgraph_layouts: true })`); `Graphviz::new(false)` keeps reference behaviour.
  - CLI: `dot --subgraph-layouts ...` or environment `GRAPHVIZ_RS_SUBGRAPH_LAYOUTS=1`.
  - WebAssembly: `const v = new Graphviz(true); v.convert(dot, "svg");` (legacy module-level `convert` defaults to off).
- **Semantics**: each explicitly-declared subgraph `layout=` different from its parent engine is extracted and laid out independently with that engine (recursively for nested overrides), fitted/centered into its parent slot or cluster box, and external edges are re-routed to the new node positions. The root engine is still selected by the root `layout` attribute, `-K`, or argv[0]. An unknown subgraph engine reports `Error: Layout type: "..." not recognized`.
- **Note**: outputs with the feature enabled are a deliberate extension and are not expected to be byte-identical to the C reference.

Release wasm is CI-gated at `<= 2,300,000` bytes (2 MB baseline plus a 300 KB exemption for the optional per-subgraph layout feature) with all engines and formats compiled in. Feature-split release sizes are listed in the Feature split section below.

### Feature split (Phase 1)

The crate is split into compile-time features; `full` (the default) preserves the complete reference-compatible build, while `core` is the minimal base without any layout engine:

| Feature / group | Contents | Depends on |
|---|---|---|
| `core` | cgraph/model/parser/write, cdt, common, gvc dispatch, nop/nop1/nop2, rich SVG pipeline, canon/dot/gv/plain/svg/json/xdot, nop/render shared support | — |
| `layout-dot` | dot engine (dot-exclusive files; shared `dot::state`/`dot::ns` stay in core) | — |
| `layout-neato` | neato engine plugin (neato/sfdp shared support stays in core for now) | — |
| `layout-fdp` / `layout-sfdp` / `layout-twopi` / `layout-osage` / `layout-patchwork` | corresponding engine plugins (modules gated) | `layout-neato` |
| `layout-circo` | circo engine plugin/module | `layout-neato`, `layout-twopi` |
| `render-extra` | fig, pic, pov, tk, map renderers | — |
| `tool-gvgen` / `tool-ccomps` / `tool-edgepaint` / `tool-gvmap` | optional CLI tools (`tools` = all four) | — |
| `svgz` | pure-Rust flate2 compressed SVG device (in `full`, can be disabled) | `dep:flate2` |
| `full` | `svgz` + all `layout-*` + `render-extra` + `tools` | — |

Examples:

```bash
cargo build -p graphviz-rs --no-default-features --features core          # parser + nop + base formats
cargo build -p graphviz-rs --no-default-features --features core,layout-dot  # core + dot
cargo build -p graphviz-rs --no-default-features --features core,layout-dot,render-extra
cargo build -p graphviz-rs-web --no-default-features --features core     # slim wasm
```

With `core` alone, requesting an uncompiled engine fails with the normal loud error `Error: layout engine "dot" is not implemented in this build (implemented: nop, nop1, nop2)`; uncompiled `render-extra` formats are rejected as unrecognized formats. `dot` is split out first as `layout-dot`; it can later be made default-enabled or merged into `core` if it becomes the mandatory default engine. Measured release wasm sizes (same profile): `full` 2,015,460 B, `core` 871,647 B, `core,layout-dot` 1,322,417 B.

`judge/gates/feature-matrix.sh` checks the core/dot/extra-render/full-engine feature combinations in CI.

### Target architecture: core / engine / render with laid-out IR

Phase 1 is the compile-time boundary only; the target architecture separates **core (parse → GraphIR)**, **engine (GraphIR → LayoutIR geometry only)** and **render (laid-out IR → backend)**, allowing additional text2graph frontends and PPT DrawingML as a renderer behind the same IR. See [docs/ARCHITECTURE-IR.md](docs/ARCHITECTURE-IR.md), docs/DRAWING-IR-TABLEGEN.md and docs/IR-COVERAGE.md. Allium formal coverage specs live in crates/drawing-ir/specs/ (allium check + analyse).

## Repository layout

| Path | Contents |
|---|---|
| `graphviz/` | main `graphviz-rs` crate: cgraph parser/model, layout engines, renderers, rich SVG pipeline, CLI library, `dot`/`gvgen`/`ccomps`/`edgepaint`/`gvmap` binaries |
| `web/` | `graphviz-rs-web` wasm-bindgen crate |
| `cross-validate/` | C reference build script, 100-file corpus, oracle harnesses, golden generator, CI chain |
| `acceptance/` | upstream pytest suite adapter, Python `gv` binding compatibility layer, frozen baselines |
| `judge/`, `perf-lint.toml` | performance-lint ratchet gates and type-size audits |
| `docs/` | design specs, milestone briefs, production-gate reports, perf toolbox guide |
| `migration/` | porting rulebook and migration notes |

## Build and test

```bash
cargo test -p graphviz-rs                # main suite (debug)
cargo test -p graphviz-rs --release      # main suite (release)
cargo test -p graphviz-rs -- --ignored   # heavy oracle sweeps, run before releases
cargo test -p graphviz-rs-web            # wasm binding via native path
cargo build -p graphviz-rs-web --target wasm32-unknown-unknown
cargo clippy --all-targets -- -D warnings
```

Suites that compare against the locally built C reference or generated goldens skip with a printed notice when those artifacts are absent; tests pinned by literals always run. Desktop tests that use the C harnesses compile them on the fly when a C compiler is available.

CI also runs the compatibility layers and the perf-lint gate:

```bash
python3 acceptance/python/test_gv.py
python3 acceptance/python/test_gvpr.py
bash judge/gates/perf-lint.sh --mode enforce --tier all --baseline perf-lint-baseline.json
```

## Cross-validation against the C oracle

`cross-validate/` builds and drives a pinned Graphviz 16.1.3 C reference (commit `31c6e75`), configured without pango so text metrics use the estimator the port transcribes, and with GTS enabled for `sfdp` and the GTS multi-edge router. Exact setup is recorded in `cross-validate/SETUP.md`.

```bash
bash cross-validate/build-ref.sh        # build C reference -> cross-validate/ref-root/
bash cross-validate/generate_corpus.sh  # generate corpus goldens -> cross-validate/golden/
bash cross-validate/ci.sh               # full cached CI chain
```

The unified runner sweeps the committed `corpus.list` through all five M0 modes (canon, dot, svg-nop1, svg-nop2, plain) against the reference. `canon`/`dot`/`plain` are compared byte-for-byte; SVG uses a structural comparator where structure tokens must match exactly and numeric slots tolerate ε. **The corpus runs at ε = 0**, and the deviation whitelist (`cross-validate/whitelist.toml`) is frozen empty: known divergences are either fixed or classified as reference defects (REF_NONDET / REF_EQUIV / REF_CRASH_REPORTED / DEV-004).

Release 1.1.0 battery summary:

| Gate | Result |
|---|---|
| `sweep_formats.sh` dot, 24 formats × 100 files | 2,201 byte-identical + 100 REF_NONDET + 95 REF_EQUIV + 2 REF_TRUNCATED + 2 DEV-004, 0 failures |
| `sweep_formats.sh` 10 engines × 5 formats | 4,985 / 5,000 + 5 reference-crash errors + 10 DEV-004, 0 failures |
| `sweep_formats.sh` tk/fig/pic/pov | 300 / 400 + 100 REF_NONDET, 0 failures |
| Tests | 524 debug (516 crate + 8 web) + 306 `--ignored`, clippy clean, wasm builds, `--no-default-features` builds |

Earlier 1.0.0 gates and the production-gate audit are recorded in `docs/specs/2026-10-20-production-gate-report.md`.

## Performance tooling

The shared [`coreseekdev/rust-perf-lint`](https://github.com/coreseekdev/rust-perf-lint) toolbox is mounted as the `tools/rust-perf-lint` submodule. Gates and recipes live in [docs/PERF-TOOLBOX.md](docs/PERF-TOOLBOX.md).

```bash
bash judge/gates/perf-lint.sh --mode report --tier all
bash tools/rust-perf-lint/scripts/flamegraph.sh -o profile-out/cpu \
     -- target/perf/dot -Tsvg -o /dev/null bench.gv
cargo build -p graphviz-rs --features alloc-stats --profile perf
DOT_ALLOC_STATS=1 target/perf/dot -Tsvg -o /dev/null bench.gv
```

## Known deviations and boundaries

Everything not listed here is byte-identical or fails loudly with a named error and exit 1.

- **`-Tsvgz` compressed bytes (REF_EQUIV)**: the 10-byte gzip header, CRC-32/length trailer and decompressed SVG page match the reference exactly, but the deflate body differs because flate2's pure-Rust `miniz_oxide` encoder makes different match/block choices than C zlib. The sweep counts these as named `REF_EQUIV` passes. Pages large enough to hit C's 101-round finalize cap are classified `REF_TRUNCATED` (both members truncate at the same offset, or the port's encoder finishes inside the cap).
- **PostScript**: `ps`, `ps2`, `eps` are registered formats but their render cores are not ported; they fail with `Error: output format "..." is not implemented in this build (...)`, exit 1 and zero stdout. With `-o file`, an empty `file` is left behind because C opens the output before rendering.
- **`vt*` devices**: `vt`, `vt-24bit`, `vt-4up`, `vt-6up`, `vt-8up`, `vt-8up2` appear in the plugin list (and therefore in unknown-format messages), but their declared `cairo` renderer dependency is not an installed render type, so `-Tvt*` is rejected with `Format: "vt" not recognized...`. This mirrors the reference's `gvplugin_load` failure, not a missing port.
- **`-v` verbose output**: the port prints the version banner only; C also dumps the loaded plugin registry (`Using layout: ...`, `Demand loading of plugins is disabled.` and the five plugin-category rows). Engines, formats and loaders are compiled in, so there is no runtime registry to dump. `-V` is byte-identical. `-?`/`--help` print C's usage block to stdout, differing only in the argv[0] program path.
- **Reference crashes are reported as errors (deliberate divergence)**: inputs where the reference C build dies by SIGSEGV/SIGABRT (undefined behavior or a live `assert`) are not crash-matched. graphviz-rs converts them into a normal error: exit 1, zero stdout, and a clean `Error: ...` line on stderr naming the C anchor, with no Rust panic output and no signal death. Examples: `twopi` with `root="x"` on a single-node graph, `osage -Gpackmode=aspect`, `patchwork` area overflow, `dot` `vspace` rank underflow, neato IPSEP cycle/cluster failures, fdp cluster-name/compound-port assertions, and `margin` values that overflow C's `gv_trim_zeros` buffer. These legs are tracked separately by the sweep as `REF_CRASH_REPORTED`, never as byte-identical output. See [docs/REFERENCE_CRASHES.md](docs/REFERENCE_CRASHES.md) for the full list.
- **Allocator-dependent reference output (REF_NONDET)**: `tk` prints raw `%p` pointers in `-tags` (the sweep masks `0x...` tokens against the port's stable synthetic addresses); C `fdp` derives edges in pointer order and `IncVPSC::splitBlocks` iterates a pointer-ordered `std::set`, so changing malloc behavior (`GLIBC_TUNABLES`) moves the reference's own bytes. These legs are named passes, not port failures.
- **Freed-memory reference output (DEV-004)**: for `-Tplain`/`-Tplain-ext` on `Latin1.gv` (a non-ASCII first quoted label), C prints freed-buffer garbage with a different result on every run; the port prints decoded text. Tracked as named DEV-004 skips.
- **Global `-Glayout=` override**: injecting `-Glayout=...` on a graph whose subgraphs carry `layout=` attributes makes the port print `Warning: layout attribute is invalid except on the root graph` twice where the reference prints it once (see `graphviz/tests/nop_c.rs`). stdout is identical. (Subgraph `layout=` never selects a layout engine in Graphviz or the port; only the root graph `layout` attribute, `-K`, or the executable name does.)

Detailed probe counts and reports live under `docs/` and in the git history.

## License

EPL-2.0, same as upstream Graphviz. This project reads upstream source for a behavioral port and is therefore a derivative work. See [LICENSE](LICENSE).

