# graphviz-rs

A pure-Rust port of [Graphviz](https://gitlab.com/graphviz/graphviz) **16.1.3**
with a byte-compatibility contract: where M0 renders, the bytes match a
pinned C reference build exactly. The C source is the behavioral oracle; any
unported feature fails loudly rather than rendering something silently
different.

```console
$ cargo run -p graphviz-rs --bin dot -- -Kgraph -Tsvg graph.gv
$ cargo run -p graphviz-rs --bin dot -- -V
dot - graphviz version 16.1.3
```

Status: **1.1.0 (2026-11-01) — port complete.** All eight layout engines
(`dot`, `neato`, `fdp`, `sfdp`, `twopi`, `circo`, `osage`, `patchwork`) plus
the `nop`/`nop1`/`nop2` reference engines, and every render/device format
the C build exposes except the three PostScript cores: `canon`, `cmap`,
`cmapx`, `cmapx_np`, `dot`, `dot_json`, `fig`, `gv`, `imap`, `imap_np`,
`ismap`, `json`, `json0`, `pic`, `plain`, `plain-ext`, `pov`, `svg`,
`svg_inline`, `svgz`, `tk`, `vt`, `vt-24bit`, `vt-4up`, `vt-6up`, `vt-8up`,
`vt-8up2`, `xdot`, `xdot1.2`, `xdot1.4` and `xdot_json`. The corpus runs at
ε = 0. Graph layers are carried too: `layers`/`layerselect`/`layer` are an
emit-side filter, so svg, svg_inline, svgz and pov walk one page per layer and
every other device warns `layers not supported in <lang> output` and prints a
single page, exactly as C does. One boundary is declared rather than faked:
the `ps`, `ps2` and `eps` render cores answer `Error: output format "ps" is
not implemented in this build` and exit 1 with zero stdout bytes, never a
silently different page.

Release battery (`1.1.0`):

| gate | result |
|---|---|
| `sweep_formats.sh` dot, 24 formats × 100 files | 2 201 / 2 400 byte-identical + 100 REF_NONDET + 95 REF_EQUIV + 2 REF_TRUNCATED + 2 DEV-004, **0 failures** |
| `sweep_formats.sh` 10 engines × 5 formats | 4 985 / 5 000 + 5 crash-for-crash + 10 DEV-004, 0 failures |
| `sweep_formats.sh` tk/fig/pic/pov | 300 / 400 + 100 REF_NONDET, 0 failures |
| tests | 524 debug (516 crate + 8 web) + 306 `--ignored`, clippy clean, wasm builds, `--no-default-features` builds |

Release battery (`1.0.0`):

| gate | result |
|---|---|
| `gate-all` (4 engines × 4 formats × 320 graphs) | 5 117 / 5 120 byte-identical + 3 REF_NONDET |
| `gate-fdp` | 636 / 640 + 4 REF_NONDET |
| `sweep_formats.sh` fdp neato sfdp dot | 1 996 / 2 000 + 4 DEV-004 skips, 0 failures |
| `sweep_formats.sh` twopi circo osage patchwork | 1 991 / 2 000 + 5 crash-for-crash + 4 DEV-004 skips, 0 failures |
| tests | 488 release + 194 `--ignored` + 489 debug + 8 web, clippy clean, wasm builds |

Every residual leg is a named **reference** defect, not a port divergence:
REF_NONDET (fdp reads heap addresses — `docs/specs/2026-10-22-rebuild-stderr-report.md` §6),
DEV-004 (C prints freed memory), and the crash-for-crash class. The production
gate is recorded in `docs/specs/2026-10-20-production-gate-report.md`; the
known deviations are listed at the end of this file.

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
| `rank_c`, `mincross_c`, `conc_c`, `ta_fix_c` | the dot pipeline's ordering, crossing and concentration pins |
| `neato_c`, `neato_math_c`, `neato_state_c`, `neato_splines_c`, `neato_postproc_c` | neato solver, state and postproc |
| `fdp_c`, `sfdp_c`, `twopi_c`, `circo_c`, `osage_c`, `patchwork_c` | the remaining engines vs the oracle |
| `margin_c`, `canvas_c`, `adjust_c`, `ccomps_c`, `pack_c` | page/canvas, margins, overlap adjustment, components, packing |
| `svg_c`, `plain_c` | SVG/plain renderers, byte-exact vs goldens |
| `fmt_c`, `textspan_c` | glibc `printf` forms, text metrics (C harnesses) |
| `cli` | flags, exit codes, diagnostics |
| `cross_validate` | the unified corpus runner (below) |

Zero runtime dependencies beyond the workspace; the C oracle harnesses under
`cross-validate/c_harness/` are compiled on the fly by the tests when a C
compiler is available.

### Performance lint & profiling toolbox

The shared [`coreseekdev/rust-perf-lint`](https://github.com/coreseekdev/rust-perf-lint)
toolbox is mounted as the `tools/rust-perf-lint` submodule (fetch it with
`git submodule update --init` — every cargo command needs the checkout,
because the optional `alloc-stats` dependency resolves into it). The gate and
recipes live in [docs/PERF-TOOLBOX.md](docs/PERF-TOOLBOX.md); the short form:

```bash
bash judge/gates/perf-lint.sh --mode report --tier all                 # audit (L1+L2+L3)
bash judge/gates/perf-lint.sh --mode enforce --tier all \
     --baseline perf-lint-baseline.json                                # full L1+L2+L3 gate (ci.sh leg 5, CI)
bash tools/rust-perf-lint/scripts/flamegraph.sh -o profile-out/cpu \
     -- target/perf/dot -Tsvg -o /dev/null bench.gv                    # CPU flamegraph
cargo build -p graphviz-rs --features alloc-stats --profile perf
DOT_ALLOC_STATS=1 target/perf/dot -Tsvg -o /dev/null bench.gv          # allocation ledger
```

## Cross-validation (the oracle)

`cross-validate/` builds and drives a pinned C reference — 16.1.3 at commit
`31c6e75`, configured without pango so text metrics use the estimator the port
transcribes, and with GTS (`libgts-dev`) enabled so sfdp's prism overlap mode,
triangular smoothing and the GTS multi-edge router match upstream.
`cross-validate/SETUP.md` records the exact configuration.

```bash
bash cross-validate/build-ref.sh        # C reference -> cross-validate/ref-root/
bash cross-validate/generate_corpus.sh  # corpus + goldens -> cross-validate/golden/
bash cross-validate/ci.sh               # the whole CI chain, cached
```

`ci.sh` chains the cached reference build, golden regeneration, the full test
suite (debug + release + web), and the wasm builds with their artifact sizes
enforced against the 2,000,000-byte release budget.  The wasm/web build
compiles only the dot/nop engines and canon/dot/gv/svg/plain devices its API
exposes; the native build retains every engine and output format.

### The ε baseline

`graphviz/tests/cross_validate.rs` sweeps every `corpus.list` file through all
five M0 modes — canon, dot, svg-nop1, svg-nop2, plain — against the generated
goldens. canon/dot/plain compare bytes; SVG goes through
`diff_svg_eps(a, b, eps)`, which splits the text into structure tokens and
numeric slots (attribute numbers, path data, transforms): structure tokens must
be strictly equal, numeric slots must satisfy `|a − b| ≤ eps`.

**The corpus runs at ε = 0** — it matches byte-for-byte, and the comparator's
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
* The `-V` banner and SVG header comment pin the reference's
  `16.1.3 (20261206.1658)` so both stay byte-identical.

## Acceptance (2026-10-20)

- [x] All eight engines plus the nop family; the 100-file corpus × 5 formats
      × 8 engines sweep: **3 987/4 000 byte-identical, 5 crash-for-crash
      named passes, 8 DEV-004 skips, 0 failures**
- [x] `cross_validate` at ε = 0 (100 files, 247 comparisons); the whitelist
      is frozen empty
- [x] debug, release and `--ignored` suites green; clippy clean; the wasm
      target builds
- [x] production gate — mutation self-test, semantics differential and
      obedience audit: `docs/specs/2026-10-20-production-gate-report.md`

## Known deviations

The contract is byte-exact output. These are the only known places where the
port is not byte-identical; everything else either matches or fails loudly
(exit 1, zero stdout, a message naming the feature and its C anchor). The
gate report carries the evidence.

**`-Tsvgz`'s deflate body.** `svgz` is a *device*: the 10-byte gzip header,
the CRC-32 + length trailer and the decompressed payload are the `-Tsvg`
page byte for byte, and those three parts match the reference on every
corpus leg (the sweep's REF_EQUIV class). The *compressed* bytes are not
reproducible: C deflates at zlib's `MAX_MEM_LEVEL` = 9 while the pure-Rust
encoders pin 8, and `lit_bufsize = 1 << (mem_level + 6)` moves the block
boundaries (a C probe of one body diverges at byte 5 653 at 8 and matches
exactly at 9). Chunking does not matter. Linking `libz-sys` would close it
but needs a C toolchain and so cannot build the wasm member.

**PostScript.** `ps`, `ps2` and `eps` are the three render cores the port
does not carry (excluded by instruction). They are registered formats, so
the failure is a named message and exit 1, never a different page.

**`-v`'s plugin registry dump.** C's `-v` lists the loaded plugin table
(`Using layout: …`, `Demand loading of plugins is disabled.` and the five
`render`/`layout`/`textlayout`/`device`/`loadimage` rows). The port prints
the version banner and nothing else: there is no plugin registry to dump —
formats, engines and image loaders are compiled in and named by the
`-T`/`-K` errors instead. `-V` is byte-identical; `-?`/`--help` differ only
in the program path.

**Spline kinds.** All four are ported and byte-identical over the corpus:
`splines=curved` (800 legs, 8 engines), `splines=ortho` (1 000 legs, dot and
the neato family's fallback, svg/plain/dot/canon), `splines=polyline` and
`splines=line`.

**nop2 edge `pos`.** `user_spline`'s reuse path is ported: a 3n+1 `pos` is
installed verbatim (translated with the drawing, growing the page), a
malformed one warns once per process with C's text and the edge is routed.
The nop family's `-Tdot` also attaches the placed geometry now — C's
`attach_attrs` reads the same `ND_coord`/`ED_spl`/`GD_bb` records the
`-Tplain` page carries. 600 nop legs (nop1/nop2 × 100 graphs × plain/dot/svg)
are byte-identical; the root graph label is placed and drawn on both pipelines
(see below), and `-Tplain-ext` - the same page with each edge endpoint's
`tailport`/`headport` appended (`write_plain`'s `extend` arm,
output.c:129/:176-181) - is byte-identical over the corpus too.

**Overlap adjustment.** `adjustNodes` (adjust.c:999) runs under `-Knop1`
only, after the edge scan and before `compute_bb`, and the nop path now uses
the same `layout::neato::adjust` port the placed engines do. `normalize` and
`scale` apply before the mode is consulted, so they move the drawing under
the default `overlap` too. `overlap=true|false|voronoi|scale|compress|scalexy|
ipsep|oscale` (plus `sep`/`esep`/`voro_margin`) are byte-identical on
`-Tplain` and `-Tdot`; `prism` takes C's warn-and-rebind-to-voronoi path and
an unknown spelling its warn-and-use-false path. `overlap=vpsc` runs the same
VPSC solver as `mode=ipsep`; its block order is the reference's
pointer-order `std::set` iteration, so the shapes whose reference bytes move
under `GLIBC_TUNABLES` are REF_NONDET. The `ortho*`/`portho*` family stays a
loud boundary — its solver is the same W5c gap the placed engines carry.
The emit-side `-Tsvg` path builds its own rows and has no copy of the solver,
so it refuses `overlap` (non-default), `normalize` and `scale` loudly rather
than drawing unadjusted positions.

**Aspect ratio.** `_neato_set_aspect` (neatosplines.c:1019-1102) runs on
both nop levels, after `compute_bb` and before the splines are routed:
`ratio=fill`/`expand`/`<number>` scale the node positions and the page by
the same factors, with the `size` target read through `getdoubles2ptf`
(`sscanf("%lf,%lf%c")`, one value for both axes, inches). `ratio=auto` and
`compress` keep the box untransformed, a non-positive or unparsable value
leaves the ratio off, and `size` alone is inert. The shift also makes
`init_nop` throw away every user edge spline (`freeEdgeInfo`) and re-route
it, while the edge label survives at its `scaleEdge`-scaled position.
`notranslate` gates the outer `neato_translate` but not the one inside the
aspect, so a ratio drawing still moves to the origin. Byte-identical on
`-Tplain`, `-Tdot`, `-Tsvg`, `-Tgv` and `-Tcanon`; the reference
SIGSEGVs on `-Tplain`/`-Tplain-ext`/`-Tsvg` for a nop2 graph that combines
a user spline, an edge label and a ratio shift (a use-after-free of the
freed label), which is out of the byte contract.

**Page viewport.** `init_job_viewport`'s `viewport` attribute
(emit.c:3394-3416) replaces the page's view size, zoom and focus. Its three
`sscanf` forms (two numbers, three, a quoted or bare node name, then the
focus pair) read through `strtod`'s full grammar, so `inf`/`nan` spellings
convert like C; the `size` fit's zoom survives a spelling that converts fewer
than three numbers, and `-Tplain`'s `graph` line reports it. The svg core's
whole page transform - width/height, viewBox, translate, the background box
and the clip - follows the overridden view/zoom/focus. 4 188 probe legs over
both nop levels and the dot engine (names, junk, inf/nan, zero and negative
zoom, `size`/`rotate`/`margin`/`center`/`dpi`/`pad` combinations) are
byte-identical.

**Gradient fills.** `setFill`'s gradient arm (shapes.c:2982-3000,
emit.c:3857-3866, htmltable.c:348-368) turns a `fillcolor`/`bgcolor` color
list into the svg core's `<linearGradient>`/`<radialGradient>`
(gvrender_core_svg.c:559-646) on every fill site: node shapes (through
`poly_gencode`/`record_gencode`, the `point` shape excepted, as in C), cluster
boxes, the canvas background box, and HTML table/cell backgrounds.
`parseSegs`' fraction and extra-stop grammar, the `gradientangle` rotation
(including the radial focus point), alpha stops, colorschemes and the
`GRADIENT`/`RGRADIENT` split all follow C, and the gradient line is computed
from the very point array the shape prints. The `<defs>` ids come from C's
file-scope counters, so they continue across objects and across documents in
one process; an HTML label's pushed `obj_state_t` has no `id`
(htmltable.c:676-712), so its defs carry the bare `l_0`. A color list that
`findStopColor` rejects stays a flat `set_fillcolor`, which resolves its first
`:`-separated element but prints the user's whole spelling - C restores the
`:` it truncated for the lookup, and the stored `COLOR_STRING` points into the
same buffer (gvrender.c:450-465). 489 probe legs over both nop levels and
the dot engine (every builtin shape, the list grammar, clusters, the canvas
box, HTML backgrounds, id numbering, and the `size`/`rotate`/`margin`/`dpi`/
`pad`/`viewport` page transforms) are byte-identical.

**Fills and outlines.** An arrowhead fills with the edge's `fillcolor`,
which defaults to the pen color (`fillcolor = late_nnstring(e, E_fillcolor,
color)`, emit.c:2412-2416), and a `peripheries=0` node draws the
penwidth-expanded outline C keeps in the base vertex slots (shapes.c:254-296)
- so it is half a penwidth *larger* than its nominal box, matching the
reference.

**Root graph label.** `do_graph_label` (input.c:830-874) builds the root's
label in `init_graph`, before the engine runs, so its `no hard-coded
metrics` notice precedes every node label's. `gv_postprocess`
(postproc.c:617-660) then pads the label's dimen by `4*GAP`/`2*GAP`
(GAP = 4), grows `GD_bb` (the TOP bit adds to `UR.y`, otherwise `LL.y`
loses it; a label wider than the box centres both x edges), and
`place_root_label` centres it on the chosen border. The root defaults to
`labelloc=b`; `labelloc=t` and `labeljust=l|r` select the others.
Byte-identical on `-Tplain`, `-Tdot`, `-Tsvg`, `-Tgv` and `-Tcanon`
for both nop levels, including a failed `init_nop`: C returns before
`gv_postprocess`, so the reference draws the label at its calloc'd (0,0)
on the degenerate page and the port matches that page byte for byte.

**Loud refusals (P24).** An unported output format with `-o f` leaves an **empty `f`**
behind (C opens the file before rendering; exit 1, error on stderr). `-O`, `-c` and `-P` are
implemented: `-O` writes `<input>.<fmt>` (`.n` for the n-th graph of one
input, `noname.gv` for stdin, the `-o` name ignored), `-P` renders the plugin
graph instead of the inputs (`'<internal>'` as the input name), and `-c`
stops before the flag loop: C runs `gvconfig()` and `graphviz_exit(0)` at
input.c:246-250, before `-T`/`-K`/`-V`/`-?` are examined and before any input
is opened, so the run prints nothing (only the 46-byte `-v` banner) and exits
0 whatever else is on the line — even an unknown flag or a bad `-T`. In this
static build `gvconfig` writes no configuration file, so there is nothing to
emit.

**Diagnostics (DEV-005).** The M1-era stderr subset is closed: the
font-metrics fallback, the character-width fallback (C's doubled
`Warning: Warning:` included), the unknown-arrow-type and charset notices
print C's text at the same point in the run, and the exterior-label count
summary is implemented at both postproc call sites. Probed individually and
across 800 corpus engine×graph legs, stderr and exit codes are identical.
An unparseable record label is likewise closed: `Error: bad label format` is
raised at layout time, the label re-parses as `\N`, the fallback page matches
byte for byte and the run exits 1 like C (DEV-006, 2026-10-22). An HTML
label or xlabel is parsed once, at init - the nop family in
`neato_init_node`/`neato_init_edge` (both before `init_nop`'s position
check), dot in `dotinit` - so a failing one prints its diagnostic once, at
C's point in the run, followed by the `in label of node ...` continuation
and the recorded exit level; the render leg re-parses silently. A label
that fails to parse also stops before the size walk, so it keeps zero
dimensions: a failing `xlabel` is never placed and nothing is drawn, rather
than the raw source reaching the page (DEV-023). Unrecognized port names
(`a:foo->b`) warn on every engine: neato and fdp replay the same `chkPort`
walk as dot and nop, in `agfstout` order (DEV-024).

The emit walk's draw-time diagnostics reach every writer: @@-Tdot@@/@@-Tgv@@/@@-Tcanon@@/@@-Tplain@@ run the same walk as @@-Tsvg@@ before writing, so the unknown-color notice, @@parseSegs@@' messages and the @@in cluster@@/@@in edge@@ continuations print there too, and a malformed color list exits 1 (DEV-013). The setup follows @@emit_graph@@'s breadth-first order, an `invis` node never resolves its colors, the background and root label resolve before the objects, and the device `knowncolors` table is modelled per format. An edge color carrying both `;` and `:` is `multicolor`: one pen color per arc-length fraction (the segmented draw, `Bezier`/`splitBSpline`), the arrows in the first and last color, and the `in edge` continuation with the DEFAULT_COLOR fallback when the list is malformed. Cluster diagnostics are the one ordering residue (DEV-026).

**Nondeterministic reference (DEV-004).** `-Tplain` after a non-ASCII first
quoted character prints freed-buffer garbage in C; the port prints the
decoded text. Shape-matched, not byte-matched; the sweep's 8 skips are this
class.

**Allocator-dependent reference (REF_NONDET).** `fdp` orders derived-graph
edges by comparing raw `node_t*` addresses (`lib/fdpgen/layout.c`:466, :501,
:634), so its geometry depends on the allocator: the pinned reference produces
seven distinct layouts for `g027` across `glibc.malloc.tcache_count` settings,
and twelve of 160 corpus graphs change under jemalloc. `fdp g027`
(svg/dot/plain) and `fdp -Tdot g047` therefore have no byte oracle; they are
counted as REF_NONDET, never as passes. Evidence and reproduction:
`docs/specs/2026-10-22-rebuild-stderr-report.md` §6 and
`cross-validate/ref_nondet_probe.sh`.

**Version and wasm (DEV-001, DEV-003).** `dot -V` omits C's build-date suffix
(the SVG header still pins the reference's stamp). The wasm `convert` returns
the failure reason only and crosses the JS-string boundary (Latin-1 bytes
re-encode as UTF-8).

**The clock corner.** With `start=random` (neato) or the self/regular seed
corners (fdp), C reads `time(NULL)` and writes the epoch back into `start`.
The port does the same, so bytes match only when both run in the same second —
the one deliberate exception to "no time in output paths", and C's own
behavior.

**neato `mode=hier` and `mode=ipsep` (DIGCOLA/IPSEPCOLA).** Both
constrained-majorization modes are ported end to end: the hierarchy solver
(`constrained_majorization.c`, `compute_hierarchy.c`, `quad_prog_solve.c`,
`smart_ini_x.c`, `opt_arrangement.c`) and the IPSEPCOLA chain
(`constrained_majorization_ipsep.c`, `quad_prog_vpsc.c`, `lib/vpsc`) with
`overlap=ipsep|vpsc`, `diredgeconstraints`, clusters, `sep`/`esep` and
`dim=3`. Every allocator-stable shape is byte-identical on the six emit
surfaces. Two corners are not bytes: (1) IPSEPCOLA's `IncVPSC` iterates a
`std::set<Block*>` in POINTER order, so a `splitBlocks` pass visits a
different number of blocks when the allocator changes — the reference's own
bytes move under `GLIBC_TUNABLES=glibc.malloc.tcache_count=0` (measured on
random ipsep shapes and on six corpus files), which is REF_NONDET; (2) a
cluster that reaches outside the component being laid out makes C's
`bitarray_set` (neatoinit.c:230, util/bitarray.h:81) abort, and the port
mirrors it with a named abort (rc 101).

**C's crashes and failure classes (DEV-009).** neato `mode=KK` with
`model=circuit`/`mds` segfaults in C when an edge touches the last-created
node; the port raises a named abort (rc 101, anchor on stderr). The
negative-margin `gv_trim_zeros` assert is the same class. C's three failure
classes (continue / abort / invariant panic) are mirrored.

**Bytes vs text (P13, DEV-007).** Invalid UTF-8 inside quoted strings cannot
be held by the model: C echoes the raw bytes, the port refuses. An
unterminated quote as the whole input is silently accepted by C and refused
loudly by the port; every other placement matches C.

**Arrow types.** `arrow_length`'s `Arrowtypes` table walk is ported in
full — `normal`, `crow`, `tee`, `box`, `diamond`, `dot`, `curve` and the
`gap`/none sentinel, each with its own penwidth term — and the name grammar
is C's `Arrowsynonyms`/`Arrowmods`/`Arrownames` chain, so `vee`, `pen`,
`empty`, `inv`, `icurve`, `invempty`, `odot`/`obox`/`odiamond`,
`ediamond`, `ltee`/`rtee`/`lcrow`/`rcrow` and the rest clip the routed
spline identically on `-Tplain` and `-Tdot` (1 280 pinned legs over both nop
levels × five formats × four edge shapes, plus a 1 220-leg penwidth/arrowsize
sweep). An unknown spelling warns `Warning: Arrow type "…" unknown - ignoring`
and keeps the slots that matched, like C. `crow` with `penwidth=0` is the one
remaining shape: the reference aborts on `full_base_width > 0`
(arrows.c:1353), so it is a Graphviz crash and out of the byte contract — the
port renders.

**Label geometry.** Named entities outside HTML labels, `\L` in record
fields, and record-vs-HTML precedence follow the same rules as the M1 label
work. The nop family's `xlabel` placement is ported on both pipelines:
`addXLabels` (postproc.c:399-583) builds the object array - node boxes,
set-label obstacles (the cluster labels included, `addClusterObj`,
postproc.c:371-386) and midpoint anchors for unset edge labels - runs the
shared solver and attaches `xlp` (output.c:309-313, :382-386) on `-Tplain`,
`-Tdot` and `-Tsvg`, `forcelabels=false` included. Registered clusters draw
in full: `nop_init_graphs` (neatoinit.c:448-495) registers every subgraph
whose own `bb` parses, `do_graph_label` sizes its label, `place_graph_label`
(postproc.c:734-759) positions it (`labelloc`/`labeljust`/`lp`), and
`emit_view`'s `emit_clusters` lays down the box and label on `-Tsvg` while
`rec_attach_bb` (output.c:229-252) attaches `bb`/`lp`/`lwidth`/`lheight` on
`-Tdot`. The cluster `style` words follow `checkClusterStyle` (emit.c:367-409):
`rounded` draws the box through `round_corners` (the Bézier perimeter, the pen
turned transparent when `peripheries=0` leaves only the fill), `striped` fills
it with `stripedBox`'s `THIN_LINE` stripe polygons parsed from the `fillcolor`
color list and then outlines the box, and `radial` turns a color list into a
radial gradient. A root `lp` is honoured
too (`nop_init_graphs`'s root arm, neatoinit.c:483-488): the label keeps that
position, `compute_bb` folds its box into the page (utils.c:698-700) and
`gv_postprocess` skips the growth.
Edge `headlabel`/`taillabel` place on the same path: `makePortLabels`
(splines.c:1203-1218) puts them `labeldistance` from the spline end at
`labelangle` whenever the spline pass runs (`spline_edges0` is skipped under
`posEdges == AllEdges`, neatoinit.c:578-582), the rest become `addXLabels`
slots anchored on `edgeHeadpoint`/`edgeTailpoint` (postproc.c:523-535), and
`head_lp`/`tail_lp` from a parsed nop2 `pos` position them before
`compute_bb`; `-Tdot` attaches both and `-Tsvg` draws them. A record node's
fields attach their `rects` (`set_record_rects`, output.c:213-227). `tailclip=false`/`headclip=false` are honoured by every
engine, `normalize` and `pad` are modelled, and the graph-level `margin`
attribute is ported including its C crash corner. The production-gate
report's HTML cell-port sub-point residue does not reproduce on this build:
495 generated graphs that combine HTML/record labels, cell ports, compass
ports and `splines=line` are byte-identical across neato/fdp/sfdp/dot, and no
corpus file exhibits it.

**Map data.** Every object's SVG anchor follows `initObjMapData`/`initMapData`
(emit.c:163-197, :320-341): `href` then `URL`, `target`, and `tooltip` whose
default is the object's own label text - an HTML table body's text is the
literal `<TABLE>` (htmltable.c:1937-1940), an HTML string keeps its source and
a plain label its substituted, entity-decoded text. An explicit `tooltip`
attribute runs `preprocessTooltip` first (emit.c:299-317): the root graph's
charset picks `latin1ToUTF8` or `htmlEntityUTF8`, then `interpretCRNL` turns
`\n`/`\l` into newlines, `\r` into a carriage return and drops the backslash
of every other dyad - so `tooltip="t\G"` prints `tG`, not the graph name.
Inside an HTML label expat substitutes attribute values before the element
callbacks run (htmllex.c:1048-1091), so `HREF="a&amp;b"` reaches the anchor as
`a&b` and prints `xlink:href="a&amp;b"`: the five predefined XML names and
numeric character references decode in one left-to-right pass
(`&#x26;#38;` becomes the literal `&#38;`), a character reference yields its
UTF-8 bytes whatever the graph charset, and an undefined name stays a parse
error. The
root `id` attribute is `GD_drawing(root)->id` (input.c:787-788) and prefixes
every non-root object id (`foo_node1`, `foo_edge1`, `foo_clust1`, `a_foo`,
`<g id="foo" class="graph">`), while an object's own `id` still wins. The
whole getObjId spelling then goes through the object's own substitution
(emit.c:176), so a `\N` in the root prefix resolves to each node's name and
a graph object drops `\E` entirely (labels.c:306-322).
`svg_print_id_class`'s `class` attribute appends to every group
(gvrender_core_svg.c:98-114). The root anchor wraps the canvas box and the
root label and closes before the clusters (emit.c:3652-3665); registered
clusters get their own anchor around box and label, reading the map
attributes through `agget` so a root `URL` reaches every cluster and a nested
cluster inherits its nearest ancestor's value (emit.c:3799-3803, :3923-3932);
a node's `xlabel` is drawn after the shape's anchor has closed
(emit.c:1829-1830). Verified: 484 probe legs (graph label forms x map
attributes x cluster shapes, node/edge map slots, HTML label text and tooltip
spellings) plus 34 attribute-substitution legs byte-identical, 138 pins.

**Other.** A `-Glayout=` injection lands after the parse, so a subgraph's
first `layout=` warning count can differ by one stderr line; stdout is
unaffected.

## License

EPL-2.0, like upstream Graphviz. This project reads upstream's source for a
behavioral port and is therefore a derivative work.
