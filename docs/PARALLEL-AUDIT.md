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
This round adds the remaining candidate points:

- **Component layout**: TALA's `layout_attempt` (`layout/neato/tala.rs`)
  splits connected components into Sync tasks, runs the pure deterministic
  `layout_seed` per component with `par_map_exact`, and merges candidates in
  component order before packing.  dot/neato/fdp/circo component layouts
  mutate shared `Graph`/`DotState`/`RouterTables`/RNG streams and stay serial.
- **SVG emission**: `RichResult::write_page` (`rich/mod.rs`) splits top-level
  prims into fixed contiguous chunks; a serial simulation of the `obj_id`
  stack and gradient counters yields each chunk's start state, then chunks
  render independently with `par_map_exact` and concatenate in order.
  `GRAD_IDS` was removed structurally: gradient counters now live in the
  per-render `SvgState::gradients` (`GradientIds`).  Device settings and
  `ANCHOR_ID` remain construction-time thread-locals, so `RichResult`
  construction stays serial.
- **Chunk encoding**: `LayoutStateChunk::encode` runs 32 independent chunk
  jobs in parallel and concatenates the fixed 39 chunks in order.
  `LayoutChunk::encode` does a deterministic serial string-intern pass, then
  encodes its 8 chunks in parallel from immutable symbol ids (no shared
  mutable symbol table on the parallel path).  `DiagramChunkBuilder` and
  `LayoutDeltaChunk::encode` keep shared mutable interning/point builders and
  remain serial.

`datapar_parity` hashes label metrics, plain output, neato splines,
`LayoutStateChunk`, `LayoutChunk`, rich SVG, and a TALA multi-component graph;
`graphviz/tests/datapar_determinism.rs` compares `dot -Kneato -Tplain`,
`dot -Tsvg`, and `dot -Ktala -Tplain` bytes at 1/2/4 threads, and drawing-ir
unit tests compare chunk encoders at 1/2/4 threads.  Edges with port-label
declarations, multi-edge chains, self-loops, and ortho routing stay on the
serial path.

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
| Per-connected-component layout | ① only when engines are ① | TALA `layout_attempt` is ① and parallel (pure `layout_seed` tasks, component-order merge). dot/neato/fdp/circo component layout mutate shared graph/engine/RNG state and remain ②/③ serial. |
| SVG / DrawIR emission (per element) | ① after the device/render context is explicit (§3) | rich SVG prim chunks are parallel with serial state simulation; gradient ids are per-render `SvgState::gradients`. Device settings/`ANCHOR_ID` still block parallel construction; DrawIR SVG fragments stay serial. |
| IR verification | ① | one result per op/module chunk; still serial (remaining A-14 work) |
| IR chunk encoding / delta computation | ① | `LayoutStateChunk` (39 chunks) and `LayoutChunk` (8 chunks after deterministic string intern) are parallel; `DiagramChunkBuilder`/`LayoutDeltaChunk` keep shared mutable builders and stay serial |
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

### 1.2 IR / render phases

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
- `thread_local!` declarations: **17 files** with declarations (27
  declaration lines), including `cgraph/column.rs` (per-thread allocation
  pool), `ir_path.rs`/`ir_stats.rs` (diagnostics), layout engine scratch and
  the rich device/loader/anchor settings.  T-141 removed the two port-endpoint
  files; T-142 removed `rich/mod.rs::GRAD_IDS` (moved to per-render
  `SvgState::gradients`).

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

### 2.3 rich (2 files, 9 declarations)

All rich thread-locals are device/render settings or output id counters.  They
are set at the start of `Job::render` (`graphviz/src/gvc.rs:725-760`) and are
the blocker called out in PLAN.md §15 for parallel SVG emission.

| Site | Purpose | Disposition |
|---|---|---|
| `rich/color.rs:21` `DEVICE_COLORS`, `DEVICE_TRUECOLOR`, `DEVICE_NO_WHITE_BG` | output device color model | construction-time render context; blocks parallel `RichResult` construction, not `write_svg` emission. Deferred. |
| `rich/mod.rs` `GRAD_IDS` | monotonic linear/radial gradient ids | **Removed in T-142.** Gradient counters now live in per-render `SvgState::gradients` (`GradientIds`); `write_page` chunks carry start counters from the serial state simulation. |
| `rich/mod.rs:1471` `LOADIMAGE_ENGINE` | per-device image loader selection | render context; construction-time. Deferred. |
| `rich/mod.rs:4575`, `:4580`, `:4585` `DEVICE_PAD`, `DEVICE_DPI`, `DEVICE_LAYERS` | device geometry/layer settings | render context; construction-time. Deferred. |
| `rich/mod.rs:4593` `OUTPUT_LANGNAME` | current output language | render context; construction-time. Deferred. |
| `rich/mod.rs:6516` `ANCHOR_ID` | monotonic anchor ids | output ids for HTML table cells; needs per-emission context before parallel construction. Deferred. |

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

## 4. Exact cleanup order

1. Freeze the serial baseline: SVG snapshots, `parallel-parity.sh`, and the
   feature-matrix gates must be green before each step.
2. Convert the remaining cross-engine **parameters** into `LayoutCtx`
   (`SUPPLIED_ROUTES`, `FDP_PARMS`, `PSINPUTSCALE`, `REDUCE`), one channel at
   a time, each with a byte-equality gate.  Extend `LayoutCtx` only when a
   producer/consumer pair can be fully migrated in the same step.
3. Convert the **run/device context**: rich color/truecolor/background,
   pad/dpi/layers/language, `FILEPATH`, and the output id counters
   (`GRAD_IDS`, `ANCHOR_ID`).  Parallel SVG emission uses one context per
   chunk and assigns ids deterministically before or after emission.
4. Convert the **run flags and diagnostics**: `RENDER_ERROR` to shared
   per-run state; warning mute/de-dup caches to a per-run diagnostics object.
5. Keep pure caches (`pathplan::MEMO`, `EPSF CONTENTS`, `USER_SHAPES`) as
   context-owned caches; never share a mutable cache across parallel items
   without proving the function pure.
6. T-142 points enabled so far: text metrics, non-ortho spline routing, TALA
   per-component layout, rich SVG prim emission, `LayoutStateChunk` and
   `LayoutChunk` encoding.  Still serial: IR verification, `DiagramChunk` /
   `LayoutDeltaChunk` encoding, rich construction (device settings and
   `ANCHOR_ID`), and non-TALA component layout engines.
7. T-143 enforces byte equality for 1 / 2 / 4 threads.  No claim of a
   speed-up is made by T-141.

## 5. Verification for the removed state

- `graphviz/tests/parallel_reentrancy.rs` (feature-gated) lays out two
  distinct port-endpoint graphs concurrently and compares each result with
  its serial snapshot.
- The existing SVG snapshots, default suite and `datapar` parity gate prove
  that the port-endpoint conversion did not change bytes.
