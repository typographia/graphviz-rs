# Data-parallel audit (T-141)

Status: T-141 landed.  This document classifies every layout stage and IR
render phase for the deterministic `par_map_exact` framework (T-140), and
inventories all thread-local / global mutable state that a parallel path
would cross.  It is the map T-142 and T-143 must follow.

T-142 progress (2026-12-24): in addition to the plain-renderer node/edge rows,
`common::text_metrics::measure_label_blocks` measures pure label blocks in
input order with `par_map_exact` (serial without `datapar` / on wasm), and the
neato obstacle router parallelizes independent non-ortho spline edges from
Sync task snapshots (`layout/neato/router.rs`), merging bounds in edge order.
T-142 also added TALA component layout and the first chunk/emission points:

- **Component layout**: TALA's `layout_attempt` (`layout/neato/tala.rs`)
  splits connected components into Sync tasks, runs the pure deterministic
  `layout_seed` per component with `par_map_exact`, and merges candidates in
  component order before packing.  Non-TALA component layouts are classified
  in §1.3 and stay serial.
- **SVG emission**: `RichResult::write_page` (`rich/mod.rs`) splits top-level
  prims into fixed contiguous chunks; a serial simulation of the `obj_id`
  stack and gradient counters yields each chunk's start state, then chunks
  render independently with `par_map_exact` and concatenate in order.
  `GRAD_IDS` was removed structurally: gradient counters now live in the
  per-render `SvgState::gradients` (`GradientIds`).
- **Chunk encoding**: `LayoutStateChunk::encode` runs 32 independent chunk
  jobs in parallel and concatenates the fixed 39 chunks in order.
  `LayoutChunk::encode` does a deterministic serial string-intern pass, then
  encodes its 8 chunks in parallel from immutable symbol ids (no shared
  mutable symbol table on the parallel path).

A-14 follow-up (2026-12-25) closes the remaining deterministic parallelism
items:

- **IR verification**: `verify_at_boundary` no longer uses a thread-local
  scratch; each call owns isolated state (`VerifyScratch`).  Under `datapar`
  (non-wasm) a serial planning pass resolves operand scopes, duplicate SSA
  marks and block identity errors, then per-op schema verification tasks run
  through `par_map_exact` with frozen operand scopes and concatenate in exact
  serial error order.  Without `datapar` / on wasm the same serial reference
  path is compiled.
- **Rich construction context**: every rich `thread_local!` was removed.
  `rich::RenderContext` now owns device colors, truecolor/no-white-background,
  pad/dpi, layer/language settings, image-plugin state and the per-render
  anchor counter; `gvc::Job::render` builds one explicit context per render,
  `ColorScheme` carries its `DeviceColors`, and `RichResult` retains the
  device colors for fig/pov.  SVG prim emission remains parallel; `RichResult`
  construction itself stays serial (shared object/diagnostic ordering) but is
  now reentrant and deterministic across repeated/concurrent renders.
- **Chunk encoding**: `LayoutDeltaChunk::encode` interns element ids in a
  deterministic serial pre-pass, then encodes its 5 chunks in parallel from
  immutable inputs.  `DiagramChunkBuilder::finish` builds the header/blob, then
  freezes all 11 fixed chunks in parallel from borrowed immutable builders
  (`ChunkBuilder::finish_ref`); row construction and interning remain serial.
- **Parity coverage**: `datapar_parity` additionally hashes IR verification
  diagnostics, `DiagramChunk` and `LayoutDeltaChunk`; drawing-ir unit tests
  compare verification at 1/2/4 threads and test concurrent
  `verify_at_boundary` calls; `parallel_reentrancy.rs` checks repeated,
  concurrent and cross-format rich renders.

`datapar_parity` hashes label metrics, plain output, neato splines,
`LayoutStateChunk`, `LayoutChunk`, `DiagramChunk`, `LayoutDeltaChunk`,
IR verification, rich SVG, and a TALA multi-component graph;
`graphviz/tests/datapar_determinism.rs` compares `dot -Kneato -Tplain`,
`dot -Tsvg`, and `dot -Ktala -Tplain` bytes at 1/2/4 threads, and drawing-ir
unit tests compare chunk/verifier outputs at 1/2/4 threads.  Edges with
port-label declarations, multi-edge chains, self-loops, and ortho routing
stay on the serial path.

Constraints (GOAL.md D-05):

- no data-parallel dependency; only `std::thread::scope`;
- `datapar` is opt-in, and wasm or a build without the feature executes the
  same serial reference loop;
- a parallel point is allowed only when 1 / 2 / 4 threads and the serial
  build produce identical bytes.

## 1. Stage classification

Legend:

| Class | Meaning | Parallel rule |
|---|---|---|
| ① per-item independent | every item writes its own slot; no cross-item reduction | safe for `par_map_exact` once its state is per-run (see §3) |
| ② floating-point reduction | sum / norm / matrix accumulation whose order changes bytes | serial unless an order-preserving reduction is proven |
| ③ inherently serial | order-dependent sweeps, shared mutation, packing, routing around obstacles | serial |

### 1.1 Layout stages

| Stage / phase | Class | Notes |
|---|---|---|
| Text metrics (`common::text_metrics`, `TextMetrics`, T-100) | ① | pure per-label measurement; first T-142 target |
| Non-orthogonal spline routing (`neato::splines`, `splineEdges`) | ① | per-edge output slots; shared `RouterTables` is read-only |
| Orthogonal routing (`layout/support/ortho`, VPSC) | ③ | edges avoid each other; shared channel use is order-dependent |
| Per-connected-component layout | ① only when engines are ① | TALA `layout_attempt` is ① and parallel (pure `layout_seed` tasks, component-order merge). Non-TALA component loops are classified in §1.3 and remain ②/③ serial. |
| SVG / DrawIR emission (per element) | ① | rich SVG prim chunks are parallel with serial state simulation; gradient ids are per-render `SvgState::gradients` and device/anchor settings live in explicit `RenderContext`. DrawIR SVG fragments stay serial. Rich construction itself is serial (shared diagnostic/object order) but context-reentrant. |
| IR verification | ① | serial planning pass resolves scopes/duplicate SSA/identity errors; per-op schema verifiers run as independent `par_map_exact` tasks with frozen scopes and isolated scratch (serial reference without `datapar`/wasm). |
| IR chunk encoding / delta computation | ① | `LayoutStateChunk` (32 jobs -> 39 chunks), `LayoutChunk` (8 chunks), `DiagramChunkBuilder::finish` (11 chunk finalizations) and `LayoutDeltaChunk` (5 chunks) are parallel from immutable inputs after deterministic serial prep/intern; row construction stays serial. |
| dot `acyclic` (FAS) | ③ | cycle-breaking order depends on prior choices |
| dot `rank` (network simplex) | ③ | pivot order and tolerance are order-dependent |
| dot `order` / mincross | ③ | layer sweeps reuse the previous layer's ordering |
| dot `position` (priority / network simplex) | ③ | serial constraint solve |
| dot non-ortho `route` | ① | per-edge splines |
| dot ortho `route` | ③ | maze/VPSC avoidance |
| neato KK / majorization / stress | ② | force and stress terms are floating-point reductions |
| neato IPSEP / overlap removal | ③ | pairwise displacement is applied in scan order |
| sfdp spring-electrical | ② | quadtree force accumulation and `fnorm` are reductions |
| fdp / x-layout | ③ | greedy in-place overlap removal and allocator-shadow order; asynchronous positional updates |
| forceatlas2 / linlog / elk force / elk stress | ② | global force/norm reductions; serial unless order-preserving |
| maxent-stress / pivot-MDS / FM3 | ② | synchronous per iteration, but the attraction/norm terms are reductions |
| twopi placement | ① | per-node polar placement after the root is chosen |
| circo component ordering | ③ | ordering around the circle depends on prior placements |
| osage / patchwork / bin packing | ③ | packing order is the algorithm |
| dagre (acyclic, rank, order, position) | ③ | crossing minimization and Brandes-Köpf positioning |
| elk layered (cycle breaking, layering, crossing, placement, routing) | ③ | crossing passes and placement are order-dependent |
| tala placement / containers / tween | ③ | global constraint and continuity state |
| sequence / sequence2 / grid / tidy-tree | ③ | lane, row and contour placement share running state |

### 1.2 Non-TALA component layout classification

All remaining component loops share mutable engine state or perform
order-dependent accumulation, so they stay serial (`datapar` does not change
them).  They are listed here so future work starts from the blocker rather
than re-auditing:

| Engine path | Class | Serial-only reason / possible route |
|---|---|---|
| dot pack (`dotinit::pack_layout`, `DotComponentLayoutPass`) | ③ | builds and mutates induced subgraphs on the shared `Graph`, runs `dot_layout_at` sequentially with shared `LayoutCtx` diagnostics, then packs in component order; parallel work needs detached component graphs plus merged diagnostics/state. |
| neato pack (`pack_path`, `neato_layout_component`) | ②/③ | mutates shared `Graph`, `NodeInit`/`NeatoState`, `RouterTables`, `ProcessStreams` and `LayoutCtx`; inside components KK/majorization/force stages are floating-point reductions; packing follows component order. |
| fdp (`fdp_x_layout` loop) | ③ | iterates shared derived graph, overlap-removal `XParams`, allocator-shadow scratch and RNG streams in component order; later pack depends on prior component results. |
| sfdp (`sfdp_prepare`/component loop) | ②/③ | `ccomps::node_induce` mutates shared `Graph`, reuses shared control state, position tables and `rand` stream; spring-electrical forces and `rand` updates are reductions/order-dependent. |
| twopi (`twopi_init` loop) | ③ | `node_induce`/root attribute writes mutate shared `Graph`, shared radial table and diagnostics; root choice and component order affect packing. |
| circo (`circo_layout_components`) | ③ | `circular_layout`/`adjust_derived` mutate shared derived graph, block counter and positions; packing order depends on earlier components. |
| osage / patchwork / dagre / elk layered / sequence / grid / tidy-tree | ③ | no independent component output: packing/lane/order state is global to the algorithm. |

### 1.3 IR / render phases

| Phase | Class | Notes |
|---|---|---|
| frontend parse → Text IR | ① per declaration once the parser state is per-run | not a T-142 target |
| Text IR / LayoutIR / DrawIR / SceneIR verification | ① | T-140's first trial point |
| stage hashing / schema checks | ① | pure functions |
| DrawIR → SVG element fragments | ① | requires per-render ids and device settings (§3) |
| final ordered concatenation | ③ | by definition ordered |

## 2. Global mutable state inventory

The audit covered `thread_local!`, `static mut`, `OnceLock` / `LazyLock` /
`OnceCell` and other `static` mutable state under `graphviz/src`.

- `static mut`: **none**.
- `OnceLock` / `LazyLock` / `lazy_static` / `OnceCell`: 2 read-only tables,
  both safe for concurrent readers after initialization.
- `Atomic*`: **none**.
- `thread_local!` declarations: **15 files** remaining under `graphviz/src`
  (rich and verifier 3 files removed), including `cgraph/column.rs`
  (per-thread allocation pool), `ir_path.rs`/`ir_stats.rs` (diagnostics) and
  layout engine scratch.  T-141 removed the two port-endpoint files; T-142
  removed `rich/mod.rs::GRAD_IDS`; the A-14 follow-up removed every rich
  thread-local (color/device/loader/anchor) and `drawing-ir::verify`'s
  `VERIFY_SCRATCH`.  Remaining entries are diagnostics, pure caches or
  engine-local scratch on serial-only engines.

`graphviz/src/common/shape/text.rs:544` (`ENTITIES`) and
`graphviz/src/rich/color_names.rs:25` (`COLOR_TABLES`) are `LazyLock`
tables that are never mutated after construction.  They are read-only and
parallel-safe.

### 2.1 common (6 files)

| Site | Purpose | Disposition |
|---|---|---|
| `common/epsf.rs:18` `CONTENTS`, `NEXT_MACRO` | EPSF user-shape cache and macro counter | cache + monotonic ids affect output; needs a per-run shape registry. Deferred. |
| `common/mod.rs:78` `FILEPATH` | CLI file path used by server-shape lookup | run-level configuration; make explicit `LayoutCtx`/render context. Deferred (T-054-scale). |
| `common/mod.rs:106` `RENDER_ERROR` | run-level "max error" flag consumed by the CLI exit path | must become shared/atomic per-run state before parallel rendering. Deferred. |
| `common/mod.rs:113`, `:117` `GRAPH_ONCE`, `SEEN` | warning de-duplication caches | diagnostics-only, no byte effect; per-thread copies may duplicate a warning. Quarantine as per-run diagnostic cache. |
| `common/rng.rs:170` `DRAND48`, `GLIBC_RAND` | process RNG streams | layout already moves them through `ProcessStreams`; parallel paths need explicit streams. Deferred. |
| `common/shape/html.rs:305`, `:307` `QUIET_PASSES`, `SIZING_RAISED` | HTML sizing warning mute counters | diagnostics-only nesting guards. Quarantine as per-run diagnostic state. |
| `common/shape/mod.rs:122` `USER_SHAPES` | user shape registry | mutable registry tied to `FILEPATH`; needs per-run context. Deferred. |
| `common/shape/mod.rs:154` `SERVER_WARNED` | once-per-process server warning | diagnostics-only. Quarantine. |
| `common/spline.rs:87` `SUPPRESS_ARROW_WARNINGS` | arrow warning mute switch | diagnostics-only. Quarantine as per-run diagnostic state. |

### 2.2 layout (11 files; 2 removed by T-141)

| Site | Purpose | Disposition |
|---|---|---|
| `layout/neato/ports.rs:59` `PENDING_ENDS` | d2-ports endpoint snapshot handed from the engine wrapper into `d2_ports_solve` | **Removed in T-141.** Snapshot now travels in `LayoutCtx::port_ends` and is passed explicitly to `d2_ports_solve`. |
| `layout/neato/elk_layered.rs:48` `PORT_ENDS` | elk-layered endpoint snapshot | **Removed in T-141.** Same explicit `LayoutCtx::port_ends` channel. |
| `layout/mod.rs` `SUPPLIED_ROUTES` | opt-in engines publish splines/labels to the neato scaffold | **Removed in T-054.** Routes travel in `LayoutCtx::supplied_routes`; producers take `&mut LayoutCtx`. |
| `layout/neato/state.rs` `PSINPUTSCALE`, `REDUCE` | CLI/engine parameters read by neato and fdp | **Removed in T-054.** Explicit `LayoutCtx::psinputscale` / `LayoutCtx::reduce`; CLI `-s`/`-x` populate the per-run context. |
| `layout/fdp/mod.rs` `FDP_PARMS` | `--fdpparams`/`FdpParams`, set by the CLI and read across fdp modules | **Removed in T-054.** Explicit `LayoutCtx::fdp_parms`, populated by the CLI per run. |
| `layout/fdp/layout.rs:993` `REAL_TAIL`, `REAL_HEAD`, `LEVEL_EPOCH` | fdp edge endpoints and level-generation scratch | engine-local, serial fdp (③). Quarantine until fdp is restructured. |
| `layout/fdp/xlayout.rs:153` `X_PARAMS` | fdp overlap-removal scratch | engine-local, serial fdp (③). Could become a local struct, but no parallel benefit today. Deferred. |
| `layout/fdp/cshadow.rs:48` `SHADOW`, `NODE_CHUNKS` | simulated allocator replay | order-sensitive engine-local state (③); must stay serial. |
| `layout/dagre/mod.rs` `PENDING_EDGE_LABELS` | dagre edge-label scratch consumed by the wrapper | **Removed in T-054.** Explicit `LayoutCtx::pending_edge_labels`. |
| `layout/support/nodeinit.rs:17` `SILENT_INIT` | warning mute counter around node init | diagnostics-only. Quarantine as per-run diagnostic state. |
| `layout/support/pathplan.rs:919` `MEMO` | memo cache for `solve3` keyed by coefficient bits | pure cache of a deterministic function; safe if thread-local or context-owned, bytes unchanged. Keep; document as a pure cache. |

### 2.3 rich (2 files, all declarations removed)

All rich thread-locals were device/render settings or output counters.  They
are now owned by the explicit per-render `rich::RenderContext` (built by
`gvc::Job::render` or `RenderContext::default()` for direct library calls).
`ColorScheme` carries its copied `DeviceColors`; `RichResult` keeps the
device colors for fig/pov; the image-plugin choice and anchor counter live in
the per-context `Cell`s, so repeated/concurrent renders do not share state.

| Site | Purpose | Disposition |
|---|---|---|
| `rich/color.rs` `DEVICE_COLORS`, `DEVICE_TRUECOLOR`, `DEVICE_NO_WHITE_BG` | output device color model | **Removed in A-14 follow-up.** Part of `RenderContext`; `ColorScheme` carries `DeviceColors` into pure `color::resolve`. |
| `rich/mod.rs` `GRAD_IDS` | monotonic linear/radial gradient ids | **Removed in T-142.** Per-render `SvgState::gradients` (`GradientIds`). |
| `rich/mod.rs` `LOADIMAGE_ENGINE` | per-device image loader selection | **Removed in A-14 follow-up.** Per-context `RenderContext` state, reset on each construction. |
| `rich/mod.rs` `DEVICE_PAD`, `DEVICE_DPI`, `DEVICE_LAYERS` | device geometry/layer settings | **Removed in A-14 follow-up.** `RenderContext` fields; passed to rich/plain geometry and layer planning. |
| `rich/mod.rs` `OUTPUT_LANGNAME` | current output language | **Removed in A-14 follow-up.** `RenderContext::langname`. |
| `rich/mod.rs` `ANCHOR_ID` | monotonic anchor ids | **Removed in A-14 follow-up.** Per-render `RenderContext` counter (starts at 0 for each construction). |

### 2.4 ir_pipeline (1 file)

| Site | Purpose | Disposition |
|---|---|---|
| `ir_pipeline.rs:546` `DEFAULT_SVG_IR_PROJECTIONS` | per-thread diagnostic counter for tests | not on the byte path. Keep for now; a parallel test harness must aggregate counts. |

### 2.5 other declaration sites

| Site | Purpose | Disposition |
|---|---|---|
| `cgraph/column.rs:17` `POOL` | per-thread typed `Vec` allocation reuse pool | per-thread cache; safe for parallel paths, bytes unchanged. Keep. |
| `ir_path.rs:36` `STATE`, `GRAPH_CONSTRUCTIONS`, `PLAIN_ELEMENT_COPIES` | per-thread IR path observation counters | diagnostics-only, not on the byte path. Keep for now. |
| `ir_stats.rs:49` `PHASES_NS` | per-thread phase timing counters | diagnostics-only (`ir-stats` feature). Keep. |

## 3. What T-141 actually changed

Removed the two endpoint snapshots that were unambiguously cross-engine
parameters on the parallel-eligible routing path:

1. `layout/neato/ports.rs`: `PENDING_ENDS`, `set_pending_ends`,
   `clear_pending_ends`, `take_pending_ends` are gone.  `d2_ports_solve`
   takes `pending_ends: Option<&[(String, String)]>`.
2. `layout/neato/elk_layered.rs`: `PORT_ENDS`, `set_port_ends`,
   `take_port_ends` are gone.  `solve` takes `port_ends:
   Option<&[(String, String)]>`.
3. `layout/mod.rs`: `LayoutCtx` gained `port_ends: Option<Vec<(String,
   String)>>`.  `neato/engine.rs` snapshots/restores it around
   `neato_layout_inner`, and the mode dispatch passes
   `ctx.port_ends.as_deref()` into both solves.

This is a complete conversion of those channels, not a half-change: no
`thread_local!` remains for endpoint snapshots and the engine wrapper owns the
state for exactly one synchronous layout call.  Bytes are unchanged because
the same snapshot is consumed in the same call.

T-054 subsequently converted the remaining cross-engine parameter channels
(see §3.1).  Deferred with precise reasons:

- rich device settings and output id counters: PLAN.md §15 requires them to
  become explicit parameters; that touches every rich emit function and is a
  dedicated change, not a mechanical T-141 edit.
- `RENDER_ERROR`: a run-level flag that must be shared, not per-thread.  Make
  it part of the same explicit run context.
- warning mute/de-dup caches (`once`, `graph_once`, `SILENT_INIT`,
  `SUPPRESS_ARROW_WARNINGS`, `QUIET_PASSES`, `SIZING_RAISED`): diagnostics
  only; parallel runs may duplicate warnings until they share a diagnostic
  context.  They cannot change SVG bytes.
- engine-local scratch (`X_PARAMS`, `REAL_TAIL`/`REAL_HEAD`/`LEVEL_EPOCH`,
  `PENDING_EDGE_LABELS`, `SHADOW`/`NODE_CHUNKS`): only these engines are ③;
  do not parallelize them, and do not churn their code before then.
- `pathplan::MEMO`: a pure cache, safe per thread/context; keep.
- `EPSF CONTENTS` and `USER_SHAPES`: per-run registries; move with the render
  context, not with a mechanical thread-local removal.

## 3.1 What T-054 changed

Converted every cross-engine parameter channel to explicit `LayoutCtx`:

1. `SUPPLIED_ROUTES` -> `LayoutCtx::supplied_routes`; all route producers
   (tala/sequence/sequence2/grid/ports/d2-ports/elk-layered/elk-*/dagre)
   take `&mut LayoutCtx`, `geometry_stage` consumes it from the context.
2. `FDP_PARMS` -> `LayoutCtx::fdp_parms`; CLI `-L...` options populate the
   per-run context and `fdp_layout` reads `Fdp::new(ctx.fdp_parms.clone())`.
3. `PSINPUTSCALE`/`REDUCE` -> `LayoutCtx::psinputscale`/`LayoutCtx::reduce`;
   `get_inputscale(g, ps_override)` takes the explicit scale and
   `scan_graph_mode_scoped(..., reduce, ...)` takes the flag.
4. `PENDING_EDGE_LABELS` -> `LayoutCtx::pending_edge_labels`; dagre writes and
   the neato wrapper consumes it from the same context.
5. `gvc::layout_with_ctx` / `Job::layout_with_ctx` accept the explicit context;
   the CLI builds one context from its parsed options.

Only engine-local C-global simulations (`X_PARAMS`, `REAL_TAIL`/`REAL_HEAD`/
`LEVEL_EPOCH`, `SHADOW`/`NODE_CHUNKS`), the pure `pathplan::MEMO` cache and
diagnostics-only mute switches remain thread-local, as permitted by PLAN.md
§6 T-054.  Layout results are byte-identical (layout-oracle, conformance,
SVG snapshots and default/opt-in tests).

## 3.2 What T-142 changed

1. Shared `par_map_exact` moved to `drawing_ir::datapar` (feature `datapar`);
   `graphviz` re-exports it and enables `drawing-ir/datapar` from its own
   `datapar` feature.  Serial/wasm builds compile the same reference loop.
2. `rich/mod.rs`: removed `GRAD_IDS` thread-local; gradient counters are
   owned by `SvgState` (`GradientIds`) for one render (continuing across layer
   pages).  `write_page` simulates state serially per fixed prim chunk and
   renders chunks in parallel; `write_page_prim`/`simulate_prim` share
   `gradient_of` so gradient allocation decisions cannot diverge.
3. `drawing-ir/layout_state.rs`: `LayoutStateChunk::encode` maps 32 independent
   chunk jobs through `par_map_exact`; `EncodedChunks` avoids per-job heap
   vectors; results concatenate in the fixed 39-chunk order.
4. `drawing-ir/layout_chunk.rs`: `LayoutChunk::encode` interns strings in a
   deterministic serial pre-pass, then encodes 8 chunks in parallel from
   immutable ids; output bytes and error order match the serial reference.
5. `layout/neato/tala.rs`: `layout_attempt` maps component tasks through
   `par_map_exact` (pure `layout_seed`), then merges candidates and packs in
   component order.  dot/neato/fdp/circo component layouts remain serial by
   classification.

## 3.3 What the A-14 follow-up changed

1. `drawing-ir/src/verify.rs`: removed `VERIFY_SCRATCH`; `verify_at_boundary`
   owns isolated scratch and uses a feature-gated serial planning pass plus
   parallel per-op verifier tasks with frozen operand scopes; errors are
   replayed in exact serial order.  `verify_with_scratch` stays caller-owned.
2. `rich`: added `RenderContext` and threaded it through `gvc::Job::render`,
   `render::svg`, plain pad handling, setup/cluster/label/emit helpers; no
   rich `thread_local!` remains.  `anchor_id` and `loadimage_engine` are
   per-construction state.
3. `drawing-ir/src/delta_chunk.rs`: deterministic serial id-intern pre-pass,
   then 5 parallel chunk jobs; `diagram_chunk.rs` finalizes its 11 chunks in
   parallel from borrowed immutable builders (`ChunkBuilder::finish_ref`).
4. `datapar_parity` now hashes verification, diagram and delta chunks;
   drawing-ir unit tests cover 1/2/4-thread parity for all parallel chunk
   encoders and the verifier; `parallel_reentrancy.rs` covers reentrant rich
   construction and format-context isolation.

## 4. Exact cleanup order

1. Freeze the serial baseline: SVG snapshots, `parallel-parity.sh`, and the
   feature-matrix gates must be green before each step.
2. Convert the remaining cross-engine **parameters** into `LayoutCtx`
   (`SUPPLIED_ROUTES`, `FDP_PARMS`, `PSINPUTSCALE`, `REDUCE`), one channel at
   a time, each with a byte-equality gate.  Extend `LayoutCtx` only when a
   producer/consumer pair can be fully migrated in the same step.
3. Convert the **run/device context**: rich color/truecolor/background,
   pad/dpi/layers/language, `FILEPATH`, and the output id counters
   (`GRAD_IDS`, `ANCHOR_ID`).  Rich is done via `RenderContext`; `FILEPATH`
   and warning/error run flags remain deferred.
4. Convert the **run flags and diagnostics**: `RENDER_ERROR` to shared
   per-run state; warning mute/de-dup caches to a per-run diagnostics object.
5. Keep pure caches (`pathplan::MEMO`, `EPSF CONTENTS`, `USER_SHAPES`) as
   context-owned caches; never share a mutable cache across parallel items
   without proving the function pure.
6. Parallel points enabled: text metrics, non-ortho spline routing, TALA
   per-component layout, rich SVG prim emission, IR verification,
   `LayoutStateChunk`, `LayoutChunk`, `DiagramChunk` finalization and
   `LayoutDeltaChunk` encoding.  Still serial: rich object construction
   (shared diagnostic/object order; context is explicit/reentrant), non-TALA
   component layout engines (§1.3), and diagnostics/run flags (`RENDER_ERROR`,
   warning caches, `FILEPATH`, EPSF/USER_SHAPES registries).
7. T-143 enforces byte equality for 1 / 2 / 4 threads.  No claim of a
   speed-up is made by T-141; the remaining acceptance item is a recorded
   ≥4-core speed-up benchmark for the first batch of points.

## 5. Verification for the removed state

- `graphviz/tests/parallel_reentrancy.rs` lays out two distinct port-endpoint
  graphs concurrently and compares each result with its serial snapshot; it
  also renders HTML-anchor/rich SVGs repeatedly and concurrently and checks
  cross-format device isolation.
- `crates/drawing-ir/tests/verify_generated.rs` calls `verify_at_boundary`
  concurrently on valid/invalid modules; unit tests compare parallel and
  serial verifier error vectors at 1/2/4 threads and repeated runs.
- `datapar_parity`, `datapar_determinism`, `parallel-parity.sh`, SVG
  snapshots, layout-oracle and the default suite prove the context/scratch
  removals and new parallel points preserve bytes.
