# Layout phase reuse evaluation (T-061)

Decision rule (GOAL.md I5): share an implementation only when the algorithms
differ **only by parameters**; otherwise keep the implementation and share
infrastructure. Every shared phase must keep the byte/oracle gate of every
engine that uses it green. No `if profile == ...` branching inside a shared
phase.

| phase | implementations (evidence) | assessment | decision |
|---|---|---|---|
| acyclic | `dot/acyclic.rs`, `dagre/acyclic.rs`, `neato/elk_layered.rs`, `neato/tala.rs` | different heuristics/ordering (DFS/greedy, several tie-breaks) | keep implementations; share traversal/graph helpers only after per-engine equivalence gates |
| rank | `dot/rank.rs` + `dot/ns.rs`, `dagre/rank.rs`, `elk_layered.rs`, `tala.rs` | dot and dagre network-simplex look related but ordering/tie-breaks must be proven; ELK/TALA differ | infra-only for now; candidate for a gated shared network-simplex core in a later slice |
| order / crossing | `dot/mincross.rs`, `dagre/order.rs`, `elk_layered.rs`, `tala.rs` | layer sweep, barycenter/median, transpose and random restarts differ | keep; share crossing counters / barycenter / stable sort helpers only with gates |
| position | `dot/position.rs`, `dagre/position.rs`, `elk_layered.rs` | Brandes–Köpf implementations are the strongest sharing candidate (dagre ported from the Graphviz family) | evaluate with dot `cross-validate` (ε=0) and dagre oracle before sharing |
| route | `neato/router.rs`, `osage/route.rs`, `twopi/splines.rs` | same-name same-responsibility copies (T-062); also `neato/router.rs` has internal variants | merge into one mode-parameterised router, then run neato/osage/twopi gates |
| pack | `circo/pack.rs`, `twopi/pack.rs`, `twopi/mod.rs`, `neato/elk_mrtree.rs` | four glue copies over the same packer | merge glue, keep engine-specific component order |
| postproc | `dot/postproc.rs`, `neato/postproc.rs` | different attribute/geometry publishing | share infrastructure (attribute iteration/geometry writing), not the driver |
| cluster label bootstrap | `dagre/mod.rs`, `elk_layered.rs`, `grid.rs` | same three-step bootstrap, different defaults | merge after oracles prove equal output |
| TALA | `tala.rs` phases | engine-private continuity/tween behavior | keep; consume shared tween/delta passes (T-095/T-096) |

Current status: all 37 registered algorithms declare layout schedules in
`algorithms.td`. `layout(dot)` expands to `prepare → rank → order → position →
route → postproc → publish` with a byte-equivalence gate; on non-wasm the
production single-graph entry now executes that schedule, while the atomic
entry remains the wasm path and the equivalence reference plus the component
pack kernel. `layout(layered)` declares prepare → layout → apply,
`nop1`/`nop2` declare prepare → layout → publish, and
`neato`/`fdp`/`sfdp`/`twopi`/`circo`/`osage`/`patchwork` plus the dagre/ELK/
TALA/structured/extra engines declare four-phase `prepare → layout → postproc
→ publish` schedules with atomic-vs-schedule Layout row equality tests.
On non-wasm builds the production entry points for `dot`, `nop1`/`nop2`,
`layered`, `neato`, all 26 neato scaffold extensions, `fdp`, `sfdp`, `twopi`,
`circo`, `osage` and `patchwork` delegate to those schedules; their direct
phase sequences are kept as `*_layout_direct` / `dot_layout_entry` / `nop` /
`layered_layout` for the wasm path and for the equivalence gates (which
compare direct phases against the scheduled path), and `GraphvizAlgorithm`
consumes the per-engine `*_layout_state_via_schedule` result directly
(including nop1/nop2 and layered).  nop1/nop2 publish `LayoutState` from the
scheduled `NopPrep` positions and the publish pass's parsed user splines
(`nop_state_to_layout_state`); layered keeps its working `DotState` in the
schedule scope, applies port/routing rewrites on that state, and publishes
the typed columns directly (`dot_state_to_layout_state_box_geometry`), also
used by the dot pack/no-node state fallback.  Their atomic-vs-scheduled
layout-row gates and direct-vs-published/typed-state hash gates are in
`layout::schedule::typed_layout_state_hash`, `nop_schedule` and
`dot::schedule::layered_schedule`.
`dot/phase.rs` gives all dot phases the unified `(problem, state,
phase_opts)` signature; rank is split into eleven nano-passes including a
standalone `acyclic` pass, with an atomic-vs-nano state-hash gate.

Shared implementation slices landed:
- T-062: shared `layout/support/router.rs` owns obstacle construction
  (normalized `ObstacleShape` for epsf/record/poly/ellipse), barrier building,
  path planning through obstacles, circumscribed-corner geometry and port-label
  anchor/position math used by neato/osage/twopi.  `RouterDriver`/
  `RouterMode` now drives the shared obstacle plan (collection, legality,
  vconfig opening, warnings, path planning/`path_between`); shared
  `EdgeKey`/`edge_key`/`cmp_edge_keys`/`equivalent_edges`/`chain_of` replace
  the three equivalence-grouping and chain copies, and `osage/route.rs` uses
  `neato::legal::plegal_arrangement` instead of its local 300-line copy.  The
  engine-specific spline/self-arc/ortho installation loops remain adapters
  over the shared driver; their repeated `clip_and_install` argument assembly
  now runs through `RouteStyle`/`clip_install_routed` in `support::router`
  (including twopi's custom penwidth/arrowsize parsing), and dot port-label
  placement delegates to the shared `port_label_position`.  `port_label_enabled`
  and `port_label_bezier` now own the port-label gate and first/last bezier
  choice for dot/osage/twopi/neato; `self_arc`/`self_arc_chain` own the shared
  self-arc row and chain construction used by neato/osage.  `RouterDriver::
  plan_paths`/`ortho_routes` now own obstacle path planning and ortho route
  input construction, `edge_arrow_flags` owns arrow warning logic, and
  `route_edge_chain` owns straight/multi-spline chain dispatch; neato/osage/
  twopi call these shared helpers.  `port_label_placements(_any)` owns the
  installed port-label positions for dot/osage/twopi/neato,
  `install_ortho_routes` owns the ortho route installation walk for all three
  obstacle routers, and `self_arc_chain_by`/`install_self_arc_loop` share the
  self-arc chain changes and clip/label loop between neato and osage.
  Port-label construction/gating moved into `support::router`
  (`port_label_requested`, `make_port_labels`), twopi's
  `common::selfarc::SelfArcParams` adapter is the shared
  `SelfArcShape`/`self_arc_shape_edge`, and `route_single_edge`/
  `route_self_arc_single` own single-edge and single-self-arc routing plus
  port-label installation; neato's datapar path now covers self-arcs and
  port-label single edges in encounter order with a 1/2/4-thread parity test.
- T-063: shared postproc helpers in `neato::postproc` (`root_graph_label`,
  `force_labels`, `reset_post_layout_rows`, `publish_post_edge_labels`) are
  used by twopi/circo/osage/patchwork/fdp/sfdp; the local root-label copies
  and attach-row reset/label glue were removed.  Dot/neato exterior-label
  collection and writeback now share `support::xlabel::place_all_xlabels`
  through two thin host adapters (`DotXLabelHost`/`NeatoXLabelHost`); the
  before/after counts, warning text, slot order, set-label handling and
  cluster object order stay engine-specific only through host reads/writes.
  Dot port-label placement delegates to `support::router::port_label_position`.
  `publish_post_rows`/`publish_post_clusters` own the reset/bb/node-geometry/
  edge-label/cluster publication used by fdp/sfdp/twopi/osage/patchwork (with
  fdp's keep-splines and osage's empty-root-label details preserved), removing
  five duplicate attach-row blocks; circo/twopi pack info wrappers call
  `support::pack::get_pack_info_graph` directly.  `record_rects`, `poly_emit`
  and `shape_polygon_emit` own the record-leaf and polygon emission used by
  dot/neato/osage/sfdp/fdp; neato `publish_post_state` uses the shared rows and
  `publish_post_clusters_slots` driver (with its root-label `set` flag and
  cluster slot map preserved), and `ccomps::build_component_views` owns the
  dot pack component build loop.  `support::postproc` now owns the graph-label placement, root-label and
  graph-tree translation recursion (`GraphLabelHost`) and the node/edge/bb
  translation driver (`DrawingTranslateHost`); dot/neato keep only field
  adapters and share `common::postproc::translate_bezier_list`.
  `neato::postproc::{publish_node_shape,publish_resolved_shape}` own the
  record/polygon writeback used by dot/neato/osage/sfdp/fdp/twopi/patchwork,
  and `support::pack::{shift_node_coords,shift_edge_artifact,EdgeShiftRows}`
  own component placement shifts in neato/sfdp. Remaining engine-specific
  pieces are pack input-graph construction over engine geometry rows and the
  dot/neato xlabel host read/write adapters.
- T-063: one shared `support::attrs` late-value helper (`late_double_edge`,
  `late_double_graph*`) replaces the local copies across dot/neato/fdp/twopi/
  osage/patchwork/circo/rich and thin wrappers in dot-state/patchwork-tree;
  one `bootstrap_cluster_label` helper replaces the dagre/elk_layered/grid
  copies; postprocess root-bb/label/translation/xlabel arithmetic lives once
  in `common::postproc`; circo and twopi pack config use
  `support::pack::get_pack_info_graph`; `elk_common::shelf_pack_positions` /
  `shelf_pack_component_offsets` is the single ELK shelf/outline packer used
  by `elk_pack` (box SIMPLE), `elk_graph::recombine` and
  `elk_mrtree::pack_components`.  Engine-specific postproc attribute drivers
  remain thin adapters over those shared primitives.
- T-065: `layout/schedule.rs` provides the shared scope hasher, module anchor
  helpers, failure recording and the `FourPhaseEngine`/`run_four_phase`
  driver; fdp/sfdp/twopi/circo/osage/patchwork share that driver with
  atomic-vs-schedule equality tests, while dot/neato/scaffold extensions keep
  their engine-specific hooks. `layout/adapter.rs` owns `prepare_cgraph`/
  `publish_state` and adds `post_state_to_layout_state`; the dot/neato
  `publish` phases plus the fdp/sfdp/twopi/circo/osage/patchwork schedules
  can publish `LayoutState` directly from their working state, each with an
  equivalence gate against `GraphvizAlgorithm`. On non-wasm the production
  engine entries delegate to these schedules and keep `*_layout_direct` for
  wasm and direct-vs-scheduled equivalence tests; `GraphvizAlgorithm` routes
  dot/neato/fdp/sfdp/twopi/circo/osage/patchwork through their direct
  `LayoutState` schedule publishers. `LayoutState::to_layout_chunk`/
  `LayoutResult::to_layout_chunk` own chunk publication, and all 37 algorithms
  now declare schedules. Shared `drawing_ir::tween` primitives are used by
  TALA tweening and layout chunks have a shared tween pass;
  `tala::tween_chunks` drives the shared chunk tween.  The dot component
  pack path now runs the table-driven dot phases truncated before
  postproc/publish with an atomic-vs-component-schedule hash gate, and the
  neato pack component is split into scheduled `layout` and `geometry` passes
  (atomic wrapper retained for wasm) with pack/label and fdp spline
  preservation gates; `post_state_to_layout_state` no longer takes a cgraph
  argument.  Cross-engine `profile` fallbacks now publish the target engine's
  typed `LayoutState` directly when the fallback is provably one-step and
  reuses the same prepared input (fresh layout, same spacing unit): dot
  `profile=d2` (tala/layered), neato/fdp/twopi/osage `profile=d2`
  (elk-stress/force/radial/box) and d2 engines' `profile=graphviz` targets
  delegate through `adapter::profile_fallback_state` ->
  `layout_algorithm::schedule_state_for_engine` instead of reading cgraph rows
  back; `profile::{requested,effective}_..._for_options` resolve the redirect
  before the cgraph is built.  Incremental (`previous`) fallbacks now publish
  directly too when neither endpoint is TALA, because `prepare_cgraph` only
  makes the previous state engine-dependent through TALA continuity
  (`tala-prev-box`/`tala-prev-route` and its `pin`/`notranslate` exception);
  for two non-TALA engines the previous `pos`/`pin`/`notranslate` attributes
  are identical, so the source- and target-prepared graphs match.  TALA on
  either side, dagre's point-spacing mismatch and non-one-step redirects keep
  the cgraph readback.  Each delegated pair has a direct-vs-legacy and
  direct-vs-target state-hash gate under its opt-in feature; incremental
  (previous-state) gates cover neato→elk-stress, fdp→elk-force, dot→layered
  and the reverse elk-layered→dot redirect.

Next concrete sharing candidates: the remaining router outer engine-row
adapters, dot/neato graph/cluster property attribute publishers, pack input
construction over engine geometry rows, and the Brandes–Köpf position core.
Every shared phase still needs each using engine's gate to stay green before
merge.
