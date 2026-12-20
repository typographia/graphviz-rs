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

Current status: T-074(a) already runs the dot driver as a layout-level schedule
(prepare → rank(includes acyclic) → order → position → route → postproc →
publish) with a byte-equivalence gate. That schedule is the integration point:
a phase can be replaced by a shared implementation only after its own
equivalence gate passes.

Next concrete sharing candidates, in order: T-062 router merge, pack glue
merge, then the Brandes–Köpf position core.
