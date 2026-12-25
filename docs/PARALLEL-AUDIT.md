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

A-14 completion round (2026-12-25, this commit): the explicit `RenderContext`
is now `Sync` (mutex-protected anchor/image-plugin state, atomic `max_error`),
`Graph::edge_probe` is a `Mutex`, HTML sizing state is per-`HtmlDiag`, and the
remaining diagnostics/run-flag thread-locals were replaced structurally (see
§3.4 and §2.1).  `setup_objects` and `cluster_draw_pass` now run parallel
node/edge setup and per-cluster drawing under `datapar` with traversal-order
merges; per-element prim emission remains serial (anchor ids, image plugin
state and stderr ordering), while prim-chunk SVG serialization stays parallel.
`judge/gates/parallel-bench.sh` plus `graphviz/examples/datapar_bench.rs`
record reproducible ≥4-core benchmark evidence with host-load gating; results
and methodology are in §6.

A-14 sixth round (2026-12-25, `feat/todo6-agent-5`): the last eight
`thread_local!` sites are gone (zero declarations remain under
`graphviz/src`) and the remaining rich per-element work is parallel where
parity is provable:

- **Thread-local resolution**: `cgraph/column.rs` uses a synchronized
  process-wide typed allocation pool; `ir_path.rs` keeps per-thread snapshots
  in a synchronized `ThreadId` map; the EPSF file registry is per-`Graph`
  (`epsf::Registry`); RNG streams travel in `LayoutCtx::process_streams`;
  `pathplan::solve3` keeps a synchronized memo with a deterministic cold
  fallback on contention; fdp's allocator shadow, node chunks, real edge
  endpoints, level epoch and overlap-expansion parameters live explicitly on
  `Fdp`.  Rich setup/cluster/emission keep serial fallbacks for EPSF/
  `shapefile` nodes and split color specs (`;`) in attributes or labels.
- **Rich per-element emission**: `emit_prefixed` plans the exact serial
  traversal order (`plan_emit_tasks`) and maps node/edge prim emission
  through `par_map_exact` from per-task forked `RenderContext`s.  Image
  nodes run sequentially in traversal order to preserve the loadimage-engine
  carry; generated HTML anchor ids are marked and renumbered in task order;
  prims concatenate in exact order and `max_error` is ORed.  Clusters remain
  serial DFS emission; prim-chunk SVG serialization stays parallel.
- **Rich geometry placement**: `run_splines` maps independent spline classes
  through `par_map_exact` (local bbox merge and ordered warning replay);
  `make_port_labels` maps edges; `place_cluster_labels` maps clusters;
  layout node/edge anchor application maps nodes/edges.  `place_nop_xlabels`,
  overlap adjustment, layout transforms and `compute_bb` remain serial
  (③/②).
- **Verification and benchmark**: `datapar_parity` now also hashes parallel
  rich HTML-anchor emission and rich nop geometry/emission; the added
  `datapar_determinism` case covers nop spline/port-label/xlabel SVG at
  1/2/4 threads.  `judge/gates/parallel-bench.sh` passed on 3 rounds (load1
  13.24–15.33); `rich_build` 1.073x → 1.349x, `rich_nop` recorded honestly
  at 0.987x (no net gain; bounded by serial xlabel/label placement and
  overlap path), detailed in §6.

`datapar_parity` hashes label metrics, plain output, neato splines,
`LayoutStateChunk`, `LayoutChunk`, `DiagramChunk`, `LayoutDeltaChunk`,
IR verification, rich SVG, and a TALA multi-component graph;
`graphviz/tests/datapar_determinism.rs` compares `dot -Kneato -Tplain`,
`dot -Tsvg`, rich clustered/HTML `dot -Tsvg`, and `dot -Ktala -Tplain` bytes
at 1/2/4 threads, and drawing-ir unit tests compare chunk/verifier outputs at
1/2/4 threads.  Edges with port-label declarations, multi-edge chains,
self-loops, and ortho routing stay on the serial path.  Rich setup falls back
to the same serial reference loop for EPSF/`shapefile` nodes and fractionated
color specs (`;`), preserving single-threaded EPSF macro ids and `once`
diagnostic-driven color fallback order.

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
| Rich construction (setup/cluster) | ① | `setup_objects` precomputes the serial traversal order, maps node/edge setup tasks through `par_map_exact` from Sync graph/layout/RenderContext snapshots, then merges in task order (boundary/error OR, deduped unknown-shape warnings). `cluster_draw_pass` maps clusters in DFS order. Serial fallback covers EPSF/`shapefile` nodes and fractionated color specs (`;`) in attributes or labels. |
| Rich geometry placement | ① | `run_splines` maps independent spline classes with per-class bbox merge and ordered warning replay; `make_port_labels`, `place_cluster_labels`, `apply_layout_node_anchors` and `apply_layout_edge_anchors` map independent elements and merge in index order. `place_nop_xlabels`, overlap removal, nop transforms and `compute_bb` remain ③/② serial. |
| SVG / DrawIR emission (per element) | ① | rich per-element `Prim` construction plans the exact traversal order and maps node/edge tasks with per-task forked `RenderContext`s, sequential image-plugin carry, ordered generated-anchor renumbering and ordered merge; rich setup fallback still applies to EPSF/`shapefile`/split colors. Cluster prim emission stays serial DFS. Rich SVG prim chunks are parallel with serial state simulation; gradient ids are per-render `SvgState::gradients` and device settings live in explicit `RenderContext`. DrawIR SVG fragments stay serial. |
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
| sfdp spring-electrical | ③ (re-evaluated) | default `spring_electrical_embedding` updates `x[i]` inside the per-node loop, so later nodes read updated earlier coordinates (asynchronous); quadtree force accumulation and `fnorm` are also reductions. The opt-in `QUAD_TREE_FAST` / hybrid-`>10000` variant computes a snapshot force pass followed by independent updates, but remains serial today (future ① candidate with serial `fnorm` fold). |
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
| sfdp (`sfdp_prepare`/component loop) | ③ (re-evaluated) | `ccomps::node_induce` mutates shared `Graph`, reuses shared control state, position tables and `rand` stream; default spring-electrical loop is asynchronous (updates `x` while iterating), so per-component parallel tasks would change coordinates. The opt-in fast embedding's snapshot force passes are not enough to detach the shared component state. |
| twopi (`twopi_init` loop) | ③ (re-evaluated) | `node_induce`/root attribute writes mutate shared `Graph`, `prep.rad` radial tables are shared across components, `circle_layout` writes diagnostics and `adjust_component` mutates derived rows in component order; root choice/packing depends on prior components. Per-node polar placement after ring choice is ① but cannot cross the shared Graph/rad mutation without detached component snapshots. |
| circo (`circo_layout_components`) | ③ (re-evaluated) | `circular_layout`/`adjust_derived` mutate shared derived graph, block counter, node attributes and positions; packing order depends on earlier components. |
| osage / patchwork / dagre / elk layered / sequence / grid / tidy-tree | ③ (re-evaluated) | no independent component output: packing/lane/order state is global to the algorithm. Re-checked entry loops; none became independent after T-054/T-142 state extraction. |

Re-evaluation in T-146 (after moving fdp's allocator/epoch/xparams scratch
into explicit `Fdp` state) again found no new non-TALA component parallel
point: dot pack mutates shared induced subgraphs/`Graph` and `LayoutCtx`
diagnostics through `dot_layout_at`; neato pack shares `Graph`, `NeatoState`,
`RouterTables`, `ProcessStreams` and `LayoutCtx`; fdp still mutates shared
derived graph, allocator shadow and RNG streams component-by-component and
packs in order; sfdp/twopi/circo/osage/patchwork/dagre/elk/sequence/grid/
tidy-tree keep shared Graph/derived/packing/lane state or order-dependent
updates.  The safe parallel work inside those engines remains the shared
non-ortho spline router (already parallel for independent simple edges) and
TALA component layout; further engine splits are blocked on detached
per-component graph/state ownership.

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
- `OnceLock` / `LazyLock` / `lazy_static` / `OnceCell`: 2 read-only tables
  (`ENTITIES`, `COLOR_TABLES`) plus synchronized state slots (`FILEPATH`,
  warning de-dup sets, per-thread IR projection counts, `ir_path` per-thread
  state map, the column allocation pool, and the pathplan `solve3` memo);
  all safe for concurrent access.
- `Atomic*`: `SERVER_WARNED`, `ir_stats` phase counters and
  `RenderContext::max_error`.
- `thread_local!` declarations: **0 files** under `graphviz/src`.  T-141
  removed the two port-endpoint snapshots; T-142 removed `GRAD_IDS`; the A-14
  follow-ups removed all rich state, `VERIFY_SCRATCH`, the run-flag/warning
  caches (`FILEPATH`, `RENDER_ERROR`, `GRAPH_ONCE`, `SEEN`, `QUIET_PASSES`,
  `SIZING_RAISED`, `USER_SHAPES`, `SERVER_WARNED`,
  `SUPPRESS_ARROW_WARNINGS`), `SILENT_INIT`, `ir_stats::PHASES_NS` and
  `ir_pipeline::DEFAULT_SVG_IR_PROJECTIONS`; T-146 converted the last eight
  files (`cgraph/column.rs`, `common/epsf.rs`, `common/rng.rs`, `ir_path.rs`,
  `layout/fdp/{cshadow,layout,xlayout}.rs`, `layout/support/pathplan.rs`).

`graphviz/src/common/shape/text.rs:544` (`ENTITIES`) and
`graphviz/src/rich/color_names.rs:25` (`COLOR_TABLES`) are `LazyLock`
tables that are never mutated after construction.  They are read-only and
parallel-safe.

### 2.1 common (0 files remain)

| Site | Purpose | Disposition |
|---|---|---|
| `common/epsf.rs` `CONTENTS`, `NEXT_MACRO` | EPSF user-shape cache and macro counter | **Removed in T-146.** Registry is owned per `Graph` (`Graph::epsf: Mutex<RegistryInner>`); macro ids are per graph and cache hits stay deterministic. Rich setup/cluster/emission keep the serial fallback whenever an EPSF/`shapefile` node exists. |
| `common/rng.rs` `DRAND48`, `GLIBC_RAND` | process RNG streams | **Removed in T-146.** `ProcessStreams` lives in `LayoutCtx::process_streams`; neato/fdp/sfdp swap it into their local `ProcessStreams` and write it back; CLI/library layouts start from a fresh per-run context. Engines using streams remain serial-only (②/③). |
| `common/mod.rs` `FILEPATH` | CLI file path used by server-shape lookup | **Removed in prior A-14 round.** Synchronized `OnceLock<Mutex<Option<String>>>` run configuration; shared reads are parallel-safe. |
| `common/mod.rs` `RENDER_ERROR` | run-level "max error" flag consumed by the CLI exit path | **Removed in prior A-14 round.** `RenderContext::max_error: AtomicBool`; `Job::render` records a diagnostics error when set, and the CLI reads diagnostics instead of a thread-local flag. |
| `common/mod.rs` `GRAPH_ONCE`, `SEEN` | warning de-duplication caches | **Removed in prior A-14 round.** Synchronized `OnceLock<Mutex<OrderedSet<String>>>` caches; diagnostics-only, no byte effect. |
| `common/shape/html.rs` `QUIET_PASSES`, `SIZING_RAISED` | HTML sizing warning mute counters | **Removed in prior A-14 round.** Per-`HtmlDiag` `sizing_raised: Cell<bool>` and `Env::diag: &HtmlDiag`; behavior is explicit per label. |
| `common/shape/mod.rs` `USER_SHAPES` | user shape registry | **Removed in prior A-14 round.** Synchronized `OnceLock<Mutex<FxHashSet<String>>>`; rich setup merges unknown-shape warnings in task order. |
| `common/shape/mod.rs` `SERVER_WARNED` | once-per-process server warning | **Removed in prior A-14 round.** `AtomicBool` swap; diagnostics-only. |
| `common/spline.rs` `SUPPRESS_ARROW_WARNINGS` | arrow warning mute switch | **Removed in prior A-14 round.** Plain render carries an explicit `quiet_arrows` flag; `arrow_match_name_warned` returns the warning message and the caller decides whether to emit it. |

### 2.2 layout (0 files remain)

| Site | Purpose | Disposition |
|---|---|---|
| `layout/neato/ports.rs` `PENDING_ENDS` | d2-ports endpoint snapshot | **Removed in T-141.** Travels in `LayoutCtx::port_ends` and is passed explicitly to `d2_ports_solve`. |
| `layout/neato/elk_layered.rs` `PORT_ENDS` | elk-layered endpoint snapshot | **Removed in T-141.** Same explicit `LayoutCtx::port_ends` channel. |
| `layout/mod.rs` `SUPPLIED_ROUTES` | opt-in engines publish splines/labels to the neato scaffold | **Removed in T-054.** Routes travel in `LayoutCtx::supplied_routes`; producers take `&mut LayoutCtx`. |
| `layout/neato/state.rs` `PSINPUTSCALE`, `REDUCE` | CLI/engine parameters read by neato and fdp | **Removed in T-054.** Explicit `LayoutCtx::psinputscale` / `LayoutCtx::reduce`. |
| `layout/fdp/mod.rs` `FDP_PARMS` | `--fdpparams`/`FdpParams` | **Removed in T-054.** Explicit `LayoutCtx::fdp_parms`. |
| `layout/fdp/layout.rs` `REAL_TAIL`, `REAL_HEAD`, `LEVEL_EPOCH` | fdp edge endpoints and level-generation scratch | **Removed in T-146.** Stored explicitly on `Fdp` (`real_tail`, `real_head`, `level_epoch`); `do_layout` wraps the inner body to increment and restore the epoch on every return path. Serial ③ fdp output is unchanged. |
| `layout/fdp/xlayout.rs` `X_PARAMS` | fdp overlap-expansion parameters | **Removed in T-146.** Stored on `Fdp::x_params` with the same initial values; `x_layout` updates a local copy, writes it back, and threads the current `x.k` into `apply_attr`. Serial ③ fdp output is unchanged. |
| `layout/fdp/cshadow.rs` `SHADOW`, `NODE_CHUNKS` | simulated allocator replay | **Removed in T-146.** Explicit `cshadow::Scratch` on `Fdp`, passed to every allocator replay helper; serial ③ fdp output is unchanged. |
| `layout/dagre/mod.rs` `PENDING_EDGE_LABELS` | dagre edge-label scratch | **Removed in T-054.** Explicit `LayoutCtx::pending_edge_labels`. |
| `layout/support/nodeinit.rs` `SILENT_INIT` | warning mute counter around node init | **Removed in prior A-14 round.** Explicit `silent: bool` parameter on `common_init_node`. |
| `layout/support/pathplan.rs` `MEMO` | memo cache for `solve3` keyed by coefficient bits | **Removed in T-146.** Synchronized `OnceLock<Mutex<Vec<Solve3Line>>>`; `solve3` uses `try_lock` and falls back to the identical cold deterministic solver on contention. Pure cache, bytes unchanged. |

### 2.3 rich (0 files remain)

All rich thread-locals were device/render settings or output counters.  They
are now owned by the explicit per-render `rich::RenderContext` (built by
`gvc::Job::render` or `RenderContext::default()` for direct library calls).
`ColorScheme` carries its copied `DeviceColors`; `RichResult` keeps the
device colors for fig/pov; the image-plugin choice and anchor counter live in
the per-context `Mutex` fields, `max_error` is an `AtomicBool`, and
`RenderContext` is `Sync` for parallel construction tasks.  Parallel prim
emission forks a task-local context with a fresh anchor counter and isolated
`max_error`/image engine; generated anchors are marked and renumbered in
task order.

| Site | Purpose | Disposition |
|---|---|---|
| `rich/color.rs` `DEVICE_COLORS`, `DEVICE_TRUECOLOR`, `DEVICE_NO_WHITE_BG` | output device color model | **Removed in prior A-14 round.** Part of `RenderContext`; `ColorScheme` carries `DeviceColors` into pure `color::resolve`. |
| `rich/mod.rs` `GRAD_IDS` | monotonic linear/radial gradient ids | **Removed in T-142.** Per-render `SvgState::gradients` (`GradientIds`). |
| `rich/mod.rs` `LOADIMAGE_ENGINE` | per-device image loader selection | **Removed in prior A-14 round.** Per-context `RenderContext` state; parallel image nodes run sequentially to preserve engine carry. |
| `rich/mod.rs` `DEVICE_PAD`, `DEVICE_DPI`, `DEVICE_LAYERS` | device geometry/layer settings | **Removed in prior A-14 round.** `RenderContext` fields; passed to rich/plain geometry and layer planning. |
| `rich/mod.rs` `OUTPUT_LANGNAME` | current output language | **Removed in prior A-14 round.** `RenderContext::langname`. |
| `rich/mod.rs` `ANCHOR_ID` | monotonic anchor ids | **Removed in prior A-14 round.** Per-render `RenderContext` counter; parallel tasks renumber generated anchor ids in order. |

### 2.4 ir_pipeline / ir_stats (no thread-local declarations remain)

| Site | Purpose | Disposition |
|---|---|---|
| `ir_pipeline.rs` `DEFAULT_SVG_IR_PROJECTIONS` | per-thread diagnostic counter for tests | **Removed in prior A-14 round.** Synchronized `OnceLock<Mutex<HashMap<ThreadId, u64>>>`; per-thread semantics preserved without a thread-local. |
| `ir_stats.rs` `PHASES_NS` | per-thread phase timing counters | **Removed in prior A-14 round.** Static `[AtomicU64; PHASE_COUNT]`; diagnostics-only (`ir-stats` feature). |

### 2.5 other declaration sites (0 files remain)

| Site | Purpose | Disposition |
|---|---|---|
| `cgraph/column.rs` `POOL` | per-thread typed `Vec` allocation reuse pool | **Removed in T-146.** Synchronized process-wide `Mutex<TypeId -> Vec<Box<dyn Any + Send>>>` pool with the same size/count caps; allocation reuse is not on the byte path. |
| `ir_path.rs` `STATE`, scalar counters | per-thread IR path observation counters | **Removed in T-146.** Synchronized `Mutex<HashMap<ThreadId, ThreadState>>` preserves per-thread `reset`/`snapshot` isolation without a thread-local; diagnostics-only, not on the byte path. |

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

## 3.4 What the A-14 completion round changed

1. `drawing_ir::datapar::run` dispatches to the serial reference loop when
   `threads <= 1` or `items.len() <= 2`, so 5-job delta and 8-job layout chunk
   encoders actually reach the parallel path and `DATAPAR_THREADS=1` is the
   true serial reference.  `LayoutChunk`/`LayoutDeltaChunk` string interning
   uses a hash lookup (insertion-order `Vec` still defines ids/bytes) to cut
   the serial pre-pass.
2. Rich construction parallelization (`graphviz/src/rich/mod.rs`):
   - `RenderContext` is `Sync` (`Mutex` anchor/loader state, `AtomicBool`
     max-error flag); `Graph::edge_probe` is a `Mutex`; `HtmlDiag` carries
     sizing state explicitly through `Env::diag`.
   - `setup_objects` precomputes the exact serial traversal order (nodes and
     edges first-seen by tail/head ordering), maps setup tasks through
     `par_map_exact` when there are at least 32 tasks and the graph is safe,
     then merges in task order: first boundary error, OR of error-seen, and
     deduped unknown-shape warnings via `user_shape_first_bind`.  Graphs with
     EPSF/`shapefile` nodes or fractionated color specs (`;`) use the same
     serial reference loop to preserve EPSF macro ids and `once`-gated color
     fallback semantics.
   - `cluster_draw_pass` preserves the DFS cluster-tree order while mapping
     `cluster_draw` tasks in parallel (threshold 8 clusters); error flags OR
     in traversal order.
   - Per-element `Prim` emission and layout/geometry placement remain serial;
     prim-chunk SVG serialization remains parallel as before.
3. Diagnostics/run-flag thread-local removal (see §2.1/§2.2/§2.4):
   `FILEPATH`, `RENDER_ERROR`, `GRAPH_ONCE`, `SEEN`, `QUIET_PASSES`,
   `SIZING_RAISED`, `USER_SHAPES`, `SERVER_WARNED`,
   `SUPPRESS_ARROW_WARNINGS`, `SILENT_INIT`, `ir_stats::PHASES_NS` and
   `ir_pipeline::DEFAULT_SVG_IR_PROJECTIONS` are gone.  Run flags use explicit
   `RenderContext`/`Job` diagnostics; plain arrow warning silence is an
   explicit `render_plain_with_pad_mode` flag threaded through the model and
   spline helpers; node-init silence is an explicit `silent: bool`; IR stats
   use atomics; IR projection counts use a per-thread map.  Remaining
   `thread_local!` sites and reasons are listed in §2.1–§2.5.
4. Non-TALA component layout classifications were re-evaluated (§1.2); sfdp's
   default embedding loop is asynchronous (corrected from a pure ② reduction
   label to ③), and all remaining component loops still share mutable Graph /
   derived state, so none is enabled.  The opt-in sfdp fast embedding remains
   a future ① candidate.
5. Added `graphviz/examples/datapar_bench.rs` and
   `judge/gates/parallel-bench.sh`; methodology and recorded results are in
   §6.  New parity tests cover clustered/HTML rich SVG at 1/2/4 threads and
   concurrent parallel rich construction.

## 3.5 What the A-14 sixth round changed

1. **Remaining thread-local elimination**:
   - `cgraph/column.rs`: `POOL` is a synchronized process-wide typed
     allocation pool (`Mutex<HashMap<TypeId, Vec<Box<dyn Any + Send>>>>`) with
     the existing per-type byte/count caps; `Column<T>` now bounds `T: Send`.
   - `ir_path.rs`: `STATE` and all scalar counters moved into a synchronized
     `Mutex<HashMap<ThreadId, ThreadState>>`; per-thread `reset`/`snapshot`
     semantics and trace behavior are preserved, diagnostics remain off the
     byte path.
   - `common/epsf.rs`: `CONTENTS`/`NEXT_MACRO` became `epsf::Registry`
     (`Mutex<RegistryInner>`) owned by `Graph`; clones copy the registry;
     macro ids are deterministic per graph and the rich EPSF/`shapefile`
     serial fallback remains.
   - `common/rng.rs`: `DRAND48`/`GLIBC_RAND` thread-locals deleted; explicit
     `ProcessStreams` lives in `LayoutCtx::process_streams` and is swapped
     into/out of neato/fdp/sfdp engines.  CLI/library layouts start each run
     from a fresh context.
   - `layout/support/pathplan.rs`: `MEMO` is a synchronized global cache;
     `solve3` uses `try_lock` and computes identically via `solve3_cold` on
     contention.
   - `layout/fdp`: `REAL_TAIL`/`REAL_HEAD`/`LEVEL_EPOCH` became fields on
     `Fdp` (epoch saved/restored across recursive `do_layout`);
     `X_PARAMS` became `Fdp::x_params` with a local copy and explicit `x.k`
     into `apply_attr`; `SHADOW`/`NODE_CHUNKS` became explicit
     `cshadow::Scratch` passed on `Fdp`.  The fdp engine remains serial ③ and
     all layout-oracle/snapshot bytes are unchanged.
2. **Rich per-element prim emission** (`rich/mod.rs`):
   - `plan_emit_tasks` materializes the exact serial node/edge traversal
     (first-seen node order, sorted out-edges, clip/layer filters).
   - `emit_prefixed` renders tasks through `par_map_exact` with a per-task
     forked `RenderContext` (fresh anchor counter and `max_error`, copied
     device settings).  Image nodes run sequentially in traversal order to
     preserve the load-image engine carry; remaining tasks run in parallel.
   - `Prim::Anchor` carries a generated-anchor marker; task results return
     anchor counts, and the ordered merge renumbers generated HTML anchor ids
     by cumulative task offsets before concatenating prims.  `max_error` is
     ORed and the main context's anchor counter/load-image state are updated
     after the block.  Serial builds/fallbacks use the same planned order.
   - `setup_needs_serial` now also treats labels containing `;` as serial,
     alongside EPSF/`shapefile`/fractionated color attrs; `cluster_draw_pass`
     uses the same serial fallback.  Warnings remain process stderr; output
     bytes and diagnostics flags are deterministic.
3. **Rich geometry placement**:
   - `run_splines` computes independent spline classes through
     `par_map_exact`; each class returns edge assignments, label positions,
     warning strings and a local bbox; results apply in class order with
     ordered warning replay and componentwise bbox merge.
   - `make_port_labels` computes per-edge head/tail label positions in
     parallel and merges positions/bbox in edge order.
   - `place_cluster_labels` and `apply_layout_node_anchors` /
     `apply_layout_edge_anchors` compute per-item updates in parallel and
     apply them in input order.  `adjust_nop_positions`, nop transforms,
     `place_nop_xlabels` and `compute_bb` stay serial (③/②).
4. **Non-TALA component layouts**: re-evaluated after the fdp state
   extraction (§1.2); no new provably independent component loop appeared, so
   dot/neato/fdp/sfdp/twopi/circo/osage/patchwork/dagre/elk/sequence/grid/
   tidy-tree stay serial.
5. **Parity coverage**: `datapar_parity` adds hashes for rich HTML-anchor
   emission (`rich_html`) and rich nop geometry/emission (`rich_nop`);
   `datapar_determinism` adds a 1/2/4-thread `-Knop1 -Tsvg` geometry test
   (spline classes, port labels, xlabels, arrows).
6. **Validation recorded for this round**: workspace tests; text-feature
   tests; clippy `--all-features --all-targets -D warnings`;
   feature-matrix; ir-schema; conformance-ratchet (286/286, 1637/1637,
   363/363); layout-oracle (100 fixtures); parallel-parity (1/2/4 threads,
   all hashes equal); perf-baseline `--skip-perf-lint --skip-type-size`
   (wasm 2,510,935 B <= 3 MB; raw 2,920,692 B); ir-overhead `--rounds 2`
   (IR 1.1%, alloc 1.009x <= 1.0320); `parallel-bench.sh` 3 rounds (8 cases,
   all checksums equal across 1/2/4 threads); datapar feature tests for
   graphviz-rs and drawing-ir.

## 4. Exact cleanup order

1. Freeze the serial baseline: SVG snapshots, `parallel-parity.sh`, and the
   feature-matrix gates must be green before each step.
2. Convert the remaining cross-engine **parameters** into `LayoutCtx`
   (`SUPPLIED_ROUTES`, `FDP_PARMS`, `PSINPUTSCALE`, `REDUCE`), one channel at
   a time, each with a byte-equality gate.  Extend `LayoutCtx` only when a
   producer/consumer pair can be fully migrated in the same step.
3. Convert the **run/device context**: rich color/truecolor/background,
   pad/dpi/layers/language, `FILEPATH`, and the output id counters
   (`GRAD_IDS`, `ANCHOR_ID`).  Rich is done via `RenderContext`; `FILEPATH` is
   synchronized run config; `RENDER_ERROR` is `RenderContext::max_error`.
4. Convert the **run flags and diagnostics**: `RENDER_ERROR` is per
   `RenderContext`/`Job` diagnostics; warning mute/de-dup caches are
   synchronized or explicit (`HtmlDiag` sizing state, `quiet_arrows`,
   `silent`); EPSF state is per-`Graph` with rich serial fallback.
5. Keep pure caches synchronized (`pathplan::solve3` memo, column pool, IR
   observation state); never share a mutable cache across parallel items
   without proving the function pure or isolating per-call state.
6. Parallel points enabled: text metrics, non-ortho spline routing, TALA
   per-component layout, rich setup/cluster construction, rich per-element
   prim emission, rich spline-class/port-label/cluster-label/anchor geometry
   placement, SVG prim serialization, IR verification, `LayoutStateChunk`,
   `LayoutChunk`, `DiagramChunk` finalization and `LayoutDeltaChunk`
   encoding.  Still serial: rich `place_nop_xlabels`, overlap adjustment,
   nop transforms and `compute_bb`, non-TALA component layout engines
   (§1.2), serial ②/③ engine internals, and process diagnostics.
7. T-143 enforces byte equality for 1 / 2 / 4 threads; §6 records the
   reproducible ≥4-core benchmark evidence for verification, layout chunks,
   SVG emission, TALA and rich construction.

## 5. Verification for the removed state

- `graphviz/tests/parallel_reentrancy.rs` lays out two distinct port-endpoint
  graphs concurrently and compares each result with its serial snapshot; it
  also renders HTML-anchor/rich SVGs repeatedly and concurrently and checks
  cross-format device isolation.
- `crates/drawing-ir/tests/verify_generated.rs` calls `verify_at_boundary`
  concurrently on valid/invalid modules; unit tests compare parallel and
  serial verifier error vectors at 1/2/4 threads and repeated runs.
- `datapar_parity` adds `rich_html` (40 HTML anchor nodes across parallel
  emission tasks) and `rich_nop` (spline classes, port labels, emission)
  checksums; `datapar_determinism` adds `-Knop1 -Tsvg` geometry parity and
  continues to cover clustered/HTML rich SVG at 1/2/4 threads;
  `parallel_reentrancy` covers concurrent rich construction; `parallel-parity.sh`,
  SVG snapshots, layout-oracle (100 fixtures) and the workspace suite prove
  the context/scratch/cache removals and new parallel points preserve bytes.
- `judge/gates/parallel-bench.sh` is the reproducible benchmark harness; it
  verifies every case checksum across 1/2/4 threads and skips cleanly when the
  host lacks 4 CPUs or is above the quiet-load threshold.  The rich_nop case
  is recorded without claiming a gain when its end-to-end ratio is ~1.0.

## 6. ≥4-core benchmark methodology and recorded results

Harness: `graphviz/examples/datapar_bench.rs`, driven by
`judge/gates/parallel-bench.sh --rounds 3 --threads 4`.  Build profile is
`perf` (`opt-level=3`), features `datapar,layout-tala`.  Workloads:

- `verify`: 80,000 valid + 8 invalid `draw.text` operations through
  `verify_at_boundary` (timed min of 2 passes; checksum over diagnostic
  order).
- `layout_state`: synthetic 24,000-node `LayoutStateData` with splines,
  polygons, rectangles, channels and anchors through
  `LayoutStateChunk::encode` (32 jobs / 39 chunks).
- `layout_chunk`: 20,000 nodes, 20,000 edges with 16 points each and 2,500
  clusters through `LayoutChunk::encode` (8 chunk jobs; serial string-intern
  pre-pass included).
- `layout_delta`: 3,000-node moved/added delta through
  `LayoutDeltaChunk::encode` (5 chunk jobs; serial intern pre-pass included).
- `svg_emit`: 1,200-node gradient graph; `RichResult::to_svg_compat` only
  (prim construction excluded, construction cached; 64 prim chunks; 4
  repeated serializations per timed sample).
- `rich_build`: 1,200-node gradient graph through
  `rich::from_graph_post_dot` only (parallel setup/clusters and per-element
  prim emission; serial geometry/label fallback stages; 3 repeated builds per
  timed sample).
- `rich_nop`: 16×16 positioned grid with xlabels, labels and port-label edge
  attrs through `rich::from_graph_post_nop` only (parallel setup, spline
  classes, port-label placement and prim emission; serial nop
  adjust/xlabel/transform stages; 2 repeated builds per timed sample).
- `tala`: 64 four-node components through `gvc::layout(Engine::Tala)`
  (component `layout_seed` tasks parallel; packing serial).

Host-load handling: before each child the gate reads `/proc/loadavg` and waits
until `load1 <= cpus - threads` (at least 4 idle logical CPUs; timeout
`--wait`, default 180 s); if the host never becomes quiet it exits cleanly
with a skipped message and no speedup claim.  Runs are pinned with `taskset`
to the first 4 allowed CPUs (`0,1,2,3` on the recorded host; `1` runs pin to
`0`), round order alternates `1,2,4` / `4,2,1`, each case checksum must match
across all thread counts, and the reported speedup is the median of paired
per-round `t1 / t4` ratios (median ms also printed).  No speedup is claimed
without a completed quiet run.

Recorded host: AMD Ryzen AI 9 H 365, 20 logical CPUs (10 physical),
`available_parallelism=20`; judge run on 2026-12-25 with `load1` range
13.24–15.33 (threshold 16), 3 rounds, 4 threads pinned to CPUs `0,1,2,3`:

| case | 1 thread | 2 threads | 4 threads | median speedup (1→4) |
|---|---:|---:|---:|---:|
| verify | 67.885 ms | 34.670 ms | 34.266 ms | 1.981x |
| layout_state | 90.224 ms | 42.349 ms | 28.613 ms | 3.153x |
| layout_chunk | 50.106 ms | 32.030 ms | 31.334 ms | 1.405x |
| layout_delta | 87.140 ms | 62.558 ms | 58.498 ms | 1.298x |
| svg_emit | 6.510 ms | 2.776 ms | 2.465 ms | 2.806x |
| rich_build | 20.281 ms | 16.282 ms | 14.970 ms | 1.349x |
| rich_nop | 69.197 ms | 69.839 ms | 70.084 ms | 0.987x |
| tala | 859.674 ms | 473.584 ms | 322.838 ms | 2.705x |

Every case hashes identically across 1/2/4 threads.  `rich_build` improves
from the prior 1.073x to 1.349x with parallel per-element prim emission;
`rich_nop` is recorded honestly at 0.987x (no net gain) because its
end-to-end time is bounded by serial nop geometry (`place_nop_xlabels`,
adjust/transform stages) and label work, so parallel spline/port-label/prim
work is masked.  `layout_chunk`/`layout_delta` remain bounded by their serial
string-intern pre-pass and uneven chunk jobs.  The 4-core ratio is a
measurement on this shared host, not a portable guarantee; rerun the gate to
reproduce or update the recorded numbers.
