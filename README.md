# graphviz-rs

A pure-Rust port of [Graphviz](https://gitlab.com/graphviz/graphviz) **16.1.0**
with a byte-compatibility contract: where M0 renders, the bytes match a
pinned C reference build exactly. The C source is the behavioral oracle; any
unported feature fails loudly rather than rendering something silently
different.

```console
$ cargo run -p graphviz-rs --bin dot -- -Kgraph -Tsvg graph.gv
$ cargo run -p graphviz-rs --bin dot -- -V
dot - graphviz version 16.1.0
```

Status: **M0 (foundation) complete** — the `dot` CLI, the cgraph model and DOT
parser, `-Tcanon`/`-Tdot`, the neato family's `nop`/`nop1`/`nop2` engines with
the SVG and plain renderers, and the cross-validation machinery. M1 (the real
`dot` layout engine) starts from here.

## Build & test

```bash
cargo test -p graphviz-rs            # the whole suite (debug)
cargo test -p graphviz-rs --release  # the whole suite (release)
cargo test -p graphviz-rs-web        # the wasm binding's native path
cargo build -p graphviz-rs-web --target wasm32-unknown-unknown   # wasm leg
```

Suites that compare against the C reference (`cross-validate/ref-root/bin/dot`)
or its generated goldens skip with a printed notice when those are absent;
everything pinned by literals always runs. Two heavier sweeps are `#[ignore]`d
and run before releases:

```bash
cargo test -p graphviz-rs -- --ignored
```

| suite | what it pins |
|---|---|
| `cdt_c`, `cgraph_model` | dict order, model semantics vs C harnesses |
| `lexer`, `parser` | scan.l / grammar.y behavior, error shapes |
| `lexer_c` | **differential**: the token stream vs the reference scanner |
| `canon_c`, `e2e_canon`, `canon_fuzz` | `-Tcanon`/`-Tdot` bytes vs the oracle |
| `nop_c` | `-Knop1`/`-Knop2` selection, layout failures, canon bytes |
| `svg_c`, `plain_c` | SVG/plain renderers, byte-exact vs goldens |
| `fmt_c`, `textspan_c` | glibc `printf` forms, text metrics (C harnesses) |
| `cli` | flags, exit codes, diagnostics |
| `cross_validate` | the unified corpus runner (below) |

Zero runtime dependencies beyond the workspace; the C oracle harnesses under
`cross-validate/c_harness/` are compiled on the fly by the tests when a C
compiler is available.

## Cross-validation (the oracle)

`cross-validate/` builds and drives a pinned C reference — 16.1.0 at commit
`e41c710`, configured without pango so text metrics use the estimator the port
transcribes. `cross-validate/SETUP.md` records the exact configuration.

```bash
bash cross-validate/build-ref.sh        # C reference -> cross-validate/ref-root/
bash cross-validate/generate_corpus.sh  # corpus + goldens -> cross-validate/golden/
bash cross-validate/ci.sh               # the whole CI chain, cached
```

`ci.sh` chains the cached reference build, golden regeneration, the full test
suite (debug + release + web), and the wasm builds with their artifact sizes
logged (the M3 milestone sets the size budget; no threshold is enforced yet).

### The ε baseline

`graphviz/tests/cross_validate.rs` sweeps every `corpus.list` file through all
five M0 modes — canon, dot, svg-nop1, svg-nop2, plain — against the generated
goldens. canon/dot/plain compare bytes; SVG goes through
`diff_svg_eps(a, b, eps)`, which splits the text into structure tokens and
numeric slots (attribute numbers, path data, transforms): structure tokens must
be strictly equal, numeric slots must satisfy `|a − b| ≤ eps`.

**M0 runs at ε = 0** — the corpus matches byte-for-byte, and the comparator's
only latitude is numeric spelling (`82` vs `82.0`). The whitelist
(`cross-validate/whitelist.toml`) is frozen at zero entries; a future entry
needs its own justification and the list may only shrink (spec §7).

## Byte-compatibility contract

* Output is produced through a glibc-compatible `printf` transcription
  (`render::fmt`), property-tested against a C harness.
* Input is read as bytes and projected one character per byte (ruling P13);
  output projects the characters back, so byte streams round-trip. Text
  metrics count characters of that projection, matching C's byte-oriented
  estimator.
* The `-V` banner intentionally omits the reference build's date stamp; the
  SVG header comment pins the reference's `16.1.0 (20260904.0139)` so the
  pages stay byte-identical.

## M0 acceptance (spec §6)

- [x] Workspace + `dot` CLI (`graphviz/`, `web/`, `dot` binary, flag/exit-code
      compatibility)
- [x] `graphviz/` skeleton behind one pluggable-engine seam (renderers stay
      engine-blind; M1's engines plug into the same `Job::layout` interface)
- [x] cgraph model + DOT lexer/parser (enumeration order, dict semantics,
      `chkNum`, `%`-keys, error shapes)
- [x] `-Tcanon` / `-Tdot` byte-exact (87/87 corpus)
- [x] `fmt.rs` + property test (glibc `%.*f`/`%.*e`/`%.*g`, clamps anchored)
- [x] `textspan_lut` transcription (bit-equal vs the C harness)
- [x] C reference build pinned and reproducible (`build-ref.sh`, SETUP.md)
- [x] Corpus + goldens (87 files: 61 upstream + 26 custom; regenerate with
      `generate_corpus.sh`)
- [x] ε-diff runner + frozen-empty whitelist (this milestone)
- [x] SVG renderer byte-exact on the nop path (28/28 goldens)
- [x] `nop1`/`nop2` engines byte-exact (canon 28/28, plain 14/14, SVG 28/28)
- [x] Acceptance: nop & canon ε=0 over the whole corpus; fmt property tests
      green — both profiles, `cargo test -- --ignored` included

## Known gaps (M0 boundary)

Unported features fail loudly (the CLI reports the boundary and writes
nothing to stdout); the silent-wrong class is the exception and is listed
here. One timing nuance: because C opens the `-o` output file before
rendering, an unported format with `-o f` leaves an **empty `f`** behind
(exit 1, error on stderr) — the port matches this (gvc.rs, format dispatch).

* Real layout engines (`fdp`, `sfdp`, `twopi`, `circo`, `osage`) are M2 work:
  `-Tdot` renders the pre-layout canonical form (C's post-layout `bb`/`pos`/
  `width` attributes are not produced; `golden/dot/` holds them for M1).
  `neato` landed at W5 (mode=KK/major/sgd; canon surface byte-exact over the
  whole corpus); the placed-geometry surfaces (`-Tsvg`/`-Tplain`/`-Tdot` for
  neato) and the `splines=true` obstacle router are the W5 svg increment.
* neato's `start=random` (the clock corner): C writes `(unsigned)time(NULL)`
  back into the `start` attribute (canon-visible, nondeterministic bytes);
  the port writes the deterministic `0` — the shape (a decimal writeback)
  matches, the digits never byte-match by construction
  (rng-contract.allium NeatoStartRandomUnseededCorner; pinned as a shape in
  tests/neato_c.rs `pin2_start_clock_corner_shape`).
* neato's mode=KK + model=circuit/mds index their matrices by the global
  AGSEQ: the reference SEGFAULTS (rc 139, zero stdout) whenever an edge
  touches the last-created node; the port raises the crash-for-crash named
  abort (rc 101, the C anchor on stderr) at that shape and transcribes the
  shifted indexing bit-exactly on the safe shapes (gdb-pinned; the ledger
  #37 A6 class).
* Diagnostics C prints but the port does not: the once-per-process renderer
  warnings (entity width fallback, unknown arrow type, "0 out of N labels
  positioned"), the charset/`latin1ToUTF8` notices, and
  `Error: bad label format` for a record label that fails to parse — C then
  renders the full page with exit 1; the port renders the identical page with
  exit 0 (both renderers document this at the record-parse fallback).
* Invalid UTF-8 inside quoted strings: C echoes the raw bytes, the port's
  model cannot hold them (P13 boundary); `<open`-style lexer errors match C's
  error text but abort at the lexer rather than the parser.
* An unterminated quoted string as the *whole input* (or as the first token
  with nothing else following) is **silently accepted by C** — exit 0, zero
  bytes of stdout and stderr — while the port fails loudly with
  `syntax error in line N scanning a quoted string`. The port is deliberately
  on the safe side of this divergence; every other placement of an
  unterminated quote matches C's error bytes.
* The wasm `convert`'s error text carries the failure reason only; the
  `chkPort` warnings the CLI prints alongside a nop failure are not part of
  it (the CLI remains the diagnostics-exact surface).
* `-Knop2 -Tplain` on an edge-`pos` graph refuses loudly (nop2's spline reuse
  is not modeled for plain; the renderers stay engine-blind by design).
* A `-Glayout=` injection lands after the parse (M0's pinned `-G` timing), so a
  subgraph's first `layout=` warning count differs by one stderr line; stdout
  is unaffected.
* HTML cell-port geometry has a sub-point residual (M1, with the label
  subsystem); named-entity handling outside HTML-like labels, `\L` in record
  field labels, and record-vs-HTML label precedence land with the same M1
  label work.
* `tailclip=false`/`headclip=false`, `normalize`, `pad` are unmodeled; none
  are corpus-visible.  The graph-level `margin` render attribute IS ported
  (page width/height, viewBox and translate all expand by it; negative
  margins shrink the page; `center` centers a negative-margin canvas) — its
  one reachable crash corner reproduces C bug-for-bug: a margin whose
  `%.02f` translate rendering truncates inside `gvprintdouble`'s 50-byte
  buffer trips `gv_trim_zeros`' live assert (gvdevice.c:500) — C SIGABRTs
  (rc 134, zero stdout bytes), the port aborts loudly with the same anchor
  and rc 101 (the DEV-009 crash-for-crash class).
* `-O`'s auto output filename (args.c:97-99; `auto_output_filename`,
  gvdevice.c:84-115 — input filename + `.` + the format spelling,
  `"noname.gv"` for stdin; consumed at gvdevice_initialize,
  gvdevice.c:126-141) is not ported: the reference writes the bytes into
  `<input>.<fmt>` beside the input with empty stdout, the port keeps the
  M0 single-`-o` shape and prints to stdout (the file content and the
  port's stdout are byte-identical — pinned in `canvas_c`).  The same
  deferred family, each flag recognized with its tail dropped but carrying
  its own unported behavior: `-c` (writes the plugin config) and `-P`
  (renders the plugin-configuration graph).
* Node `xlabel` placement is engine-side for the dot engine (the SVG renders
  the solver's `xlp` row).  The nop pipeline has no producer for it, so there
  an HTML-page box does not grow by a placed node xlabel and `-Tdot` prints
  no `xlp` — the same gap the nop path already had for `-Tplain`; rc matches
  C either way.  An HTML-like node `xlabel` value keeps the engine's
  documented raw-text shape on every path (dotinit's module docs).

## License

EPL-2.0, like upstream Graphviz. This project reads upstream's source for a
behavioral port and is therefore a derivative work.
