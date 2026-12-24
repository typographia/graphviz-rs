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

Current status: `layout(dot)` is declared in algorithms.td as a layout-level schedule (`prepare
→ rank → order → position → route → postproc → publish`) with a
byte-equivalence gate; the default single-graph entry keeps the atomic fast
path for the CPU budget, while pack paths use component-anchored schedules.  `layout(neato)` / `layout(sfdp)` have
four-phase schedules (`prepare → layout → postproc → publish`) with their own
equivalence tests, and `dot`/`neato` per-component packing runs through
component-anchored schedules.  `dot/phase.rs` gives all dot phases the unified
`(problem, state, phase_opts)` signature; rank is split into eleven nano-passes
including a standalone `acyclic` pass, with an atomic-vs-nano state-hash gate.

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
  engine-specific spline/self-arc/label installation loops remain adapters
  over the shared driver.  `RouterDriver::plan_paths`/`ortho_routes` now own
  obstacle path planning and ortho route input construction, `edge_arrow_flags`
  owns arrow warning logic, and `route_edge_chain` owns straight/multi-spline
  chain dispatch; neato/osage/twopi call these shared helpers.
- T-063: shared postproc helpers in `neato::postproc` (`root_graph_label`,
  `force_labels`, `reset_post_layout_rows`, `publish_post_edge_labels`) are
  used by twopi/circo/osage/patchwork/fdp/sfdp; the local root-label copies
  and attach-row reset/label glue were removed.  Dot/neato exterior-label
  collection/writeback drivers remain separate.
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
- T-065: `layout/schedule.rs` provides the shared schedule scope hasher,
  module anchor helpers and failure recording used by dot/neato/sfdp; the
  shared neato-family `NamedPhasePass`/`run_schedule_with` driver executes the
  declared four-phase schedules for dagre/elk.layered/tala/grid/near/sequence/
  sequence2 with atomic-vs-schedule Layout row equality tests.  The shared
  `layout/adapter.rs` owns `prepare_cgraph`/`publish_state` for Graphviz
  engines, `LayoutState::to_layout_chunk`/`LayoutResult::to_layout_chunk` own
  chunk publication, and the dot/neato `publish` phases can write
  `LayoutState` directly from `DotState`/`NeatoPostState` (equivalence gates
  against `GraphvizAlgorithm`).  The 19 neato-scaffold extension algorithms
  now declare four-phase schedules with atomic-vs-schedule Layout-row
  equality tests.
  Shared `drawing_ir::tween` primitives are used by TALA tweening and layout
  chunks have a shared tween pass; `tala::tween_chunks` drives the shared
  chunk tween.

Next concrete sharing candidates: the remaining router spline/self-arc/label
installation adapters, dot/neato exterior-label drivers, fdp/twopi/circo/
osage/patchwork schedules, then the Brandes–Köpf position core. Every shared
phase still needs each using engine's gate to stay green before merge.
