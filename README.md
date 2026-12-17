# graphviz-rs

A pure-Rust port of [Graphviz](https://gitlab.com/graphviz/graphviz) **16.1.3**, built around one hard contract: **byte-for-byte compatibility with the pinned C reference**. The C source is the behavioral oracle; unported features fail loudly (exit 1, zero stdout) instead of silently producing different output.

**Status: 1.1.0 — port complete.** All eight layout engines plus the `nop` reference family and every render/device format the C build exposes except the three PostScript cores are implemented and cross-validated at ε = 0.

## Features

- **Layout engines**: `dot`, `neato`, `fdp`, `sfdp`, `twopi`, `circo`, `osage`, `patchwork`, plus `nop`, `nop1`, `nop2`.
- **Output formats**: `canon`, `cmap`, `cmapx`, `cmapx_np`, `dot`, `dot_json`, `fig`, `gv`, `imap`, `imap_np`, `ismap`, `json`, `json0`, `pic`, `plain`, `plain-ext`, `pov`, `svg`, `svg_inline`, `svgz`, `tk`, `vt`, `vt-24bit`, `vt-4up`, `vt-6up`, `vt-8up`, `vt-8up2`, `xdot`, `xdot1.2`, `xdot1.4`, `xdot_json`.
- **DOT language**: full cgraph lexer/parser/writer, HTML-like and record labels, clusters, ports, compass points, splines (`curved`, `ortho`, `polyline`, `line`), gradients, layers, map data, overlap removal, `viewport`/`size`/`ratio` page transforms.
- **Byte-exact details**: glibc-compatible `printf` transcription, x86/glibc-compatible `qsort` and `rand`, C-order stable iteration over hash tables, exact diagnostic text and exit codes.
- **Tools**: `dot` plus compatible CLIs `gvgen`, `ccomps`, `edgepaint`, `gvmap`.
- **WebAssembly**: `graphviz-rs-web` (`wasm-bindgen`), pure Rust with no C toolchain; full-engine release wasm stays under 2 MB.
- **No default heavy deps**: only pure-Rust `flate2` (`miniz_oxide`) for the `svgz` device, and it can be disabled with `--no-default-features`.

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
- `convert(text: &str, format: &str) -> Result<String, JsValue>` with formats `canon`, `dot`/`gv`, `plain`, `svg-nop`, `svg-nop1`, `svg-nop2`.

Release wasm is CI-gated at `<= 2,000,000` bytes with all engines and formats compiled in.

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

The unified runner sweeps the committed `corpus.list` through all five M0 modes (canon, dot, svg-nop1, svg-nop2, plain) against the reference. `canon`/`dot`/`plain` are compared byte-for-byte; SVG uses a structural comparator where structure tokens must match exactly and numeric slots tolerate ε. **The corpus runs at ε = 0**, and the deviation whitelist (`cross-validate/whitelist.toml`) is frozen empty: known divergences are either fixed or classified as reference defects (REF_NONDET / REF_EQUIV / crash-for-crash / DEV-004).

Release 1.1.0 battery summary:

| Gate | Result |
|---|---|
| `sweep_formats.sh` dot, 24 formats × 100 files | 2,201 byte-identical + 100 REF_NONDET + 95 REF_EQUIV + 2 REF_TRUNCATED + 2 DEV-004, 0 failures |
| `sweep_formats.sh` 10 engines × 5 formats | 4,985 / 5,000 + 5 crash-for-crash + 10 DEV-004, 0 failures |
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

- **`-Tsvgz` compressed bytes**: the gzip header, CRC/length trailer and decompressed SVG payload match the reference exactly, but the deflate payload differs because C zlib uses `MAX_MEM_LEVEL = 9` while pure-Rust encoders cap at 8 (`libz-sys` would require a C toolchain and block wasm). Classified as REF_EQUIV.
- **PostScript**: `ps`, `ps2`, `eps` are registered but not ported; they return `Error: output format "ps" is not implemented in this build` with zero stdout.
- **`-v` plugin dump**: the port prints the version banner but has no runtime plugin registry, since engines/formats/loaders are compiled in. `-V` is byte-identical; `-?`/`--help` differ only in program path.
- **Allocator-dependent C output (REF_NONDET)**: C `fdp` and `IncVPSC::splitBlocks` iterate in raw pointer order, so changing malloc behavior (`GLIBC_TUNABLES`) moves the reference's own bytes. These legs are tracked as reference nondeterminism, not port failures.
- **Freed-memory reference output (DEV-004)**: e.g. `-Tplain` after a non-ASCII first quoted character prints freed-buffer garbage in C; the port prints decoded text.
- **Root `-Glayout=` injection**: lands after parse, so a subgraph's first `layout=` warning count can differ by one stderr line; stdout is unaffected.
- **`ortho*`/`portho*` overlap solver** and emit-side `-Tsvg` handling of `overlap`/`normalize`/`scale` are loud boundaries rather than silent approximations.

More detailed notes and probe counts are maintained in `docs/` and in the git history.

## License

EPL-2.0, same as upstream Graphviz. This project reads upstream source for a behavioral port and is therefore a derivative work. See [LICENSE](LICENSE).

