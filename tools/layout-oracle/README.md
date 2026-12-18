# Layout Oracle (`tools/layout-oracle`)

Repeatable, offline-friendly differential harness for the opt-in layout
engines in `graphviz-rs`.  It keeps **default Graphviz behavior untouched**:
the Rust dump is an example (`graphviz/examples/layout_dump.rs`) built only
when the layout features are requested, and the gate never changes the
default `full` feature set or the Graphviz byte/pixel baselines.

## Corpus

`fixtures/` contains 100 normalized JSON graph specs, 10 per reference family:

| family | engine(s) | count | reference oracle |
|---|---|---:|---|
| `tala` | `tala` | 10 | pinned d2 TALA via Go harness |
| `elk-layered` | `elk-layered` | 10 | elkjs 0.12.0 (`layered`) |
| `elk-force` | `elk-force` | 10 | elkjs 0.12.0 (`force`) |
| `elk-stress` | `elk-stress` | 10 | elkjs 0.12.0 (`stress`) |
| `elk-packing` | `elk-box`, `elk-fixed`, `elk-random`, `elk-spore-overlap`, `elk-spore-compaction`, `elk-rectangle-packing` | 10 | elkjs 0.12.0 (`box`, `fixed`, `random`, `sporeOverlap`, `sporeCompaction`, `rectpacking`) |
| `dagre` | `dagre` | 10 | @dagrejs/dagre 3.1.1 |
| `d2-grid` | `grid` | 10 | pinned d2 `d2grid` via Go harness |
| `d2-sequence2` | `sequence2` | 10 | pinned d2 v2 sequence (`layout: sequence`) via Go harness |
| `d2-ports` | `d2-ports` | 10 | pinned d2 `d2ports` via Go harness |
| `near` | `near` | 10 | pinned d2 `d2near` via Go harness |

Fixtures are generated deterministically by `scripts/make_fixtures.py` (small
constructed graphs adapted from d2 TALA/sequence/grid/ports/near testdata
patterns and the four TALA analysis fixtures chain/diamond/right_branch/
fork_skip).  Each fixture carries the normalized graph spec (`graph`) plus
the equivalent reference input under `oracle` (`d2_source`/`layout` for d2,
`options` for elkjs/dagre); graphviz-rs consumes only `graph`/`engine`.

### Fixture JSON

```json
{
  "schema": 1,
  "id": "tala_01_chain",
  "family": "tala",
  "engine": "tala",
  "description": "...",
  "graph": {
    "name": "G", "directed": true,
    "attrs": {"tala-seeds": "1", "direction": "down"},
    "nodes": [{"id": "a", "width": 72, "height": 36}],
    "edges": [{"tail": "a", "head": "b", "label": "optional", "attrs": {}}]
  },
  "oracle": {"tool": "d2-go-harness", "version": "3c8f51c...", "layout": "tala", "d2_source": "..."},
  "acyclic": true,
  "orthogonal": false,
  "tolerances": {"node_center": 0.5}
}
```

Node `width`/`height` are points (converted to inches for DOT and set
`fixedsize=true` so all engines see the same boxes).  Edge endpoints may be
`"node:port"`; the DOT writer emits quoted port endpoints.  `oracle` is only
used by golden regeneration.

### Normalized layout JSON

All scripts, the Go harness, `layout_dump`, and goldens emit the same shape:

```json
{
  "fixture": "...", "family": "...", "tool": "...", "version": "...", "engine": "...",
  "nodes": {"a": {"x": 36, "y": 23, "width": 72, "height": 36,
                  "x0": 0, "y0": 5, "x1": 72, "y1": 41}},
  "edges": [{"id": "e0", "tail": "a", "head": "b",
             "label": {"text": "hi", "x": 108, "y": 8.5, "width": 10, "height": 17, "has_position": true},
             "route": [[72, 23], [144, 23]]}]
}
```

Coordinates are in points, **x right / y down** (SVG/d2 convention).  The
Rust dump flips graphviz's y-up coordinates; d2/elkjs/dagre already use
y-down.  Routes from graphviz cubic splines are flattened to polylines.
D2 sequence lifeline-end synthetic connections are filtered out; extra
reference shapes (e.g. d2 port child shapes) may appear in golden `nodes`
but comparisons only use fixture node ids.

## Pinned references

| reference | pin | local default / env | license |
|---|---|---|---|
| d2 (`d2talalayout`, `d2grid`, `d2sequence2`, `d2ports`, `d2near`, `d2lib`) | git commit `3c8f51c680eb46ef77df3c001bdef6d8070c4fb7` (Go 1.27.4, go.mod/go.sum checked in at `go/d2-harness/`) | `D2_REF` (default `/home/nzinfo/gv-rs-work/ref/d2`); harness binary `D2_HARNESS_BIN` | MPL-2.0 |
| elkjs | npm `elkjs@0.12.0` (bundle sha256 `1222e44f953ce7746af23801e723708f8e6f436b8b377a6a5fc7552f34a307b3`) | `ELK_BUNDLED` env, `node/node_modules/elkjs/lib/elk.bundled.js`, fallback local `.refer-src/elkjs/lib/elk.bundled.js` | EPL-2.0 |
| dagre / graphlib | npm `@dagrejs/dagre@3.1.1` (`70b9a4367932dd436075d98892a7968d65cf66ae83263f995e0531823b59b671` for `dist/dagre.cjs`), `@dagrejs/graphlib@4.0.5` | `DAGRE_MODULE` env or `node/node_modules/@dagrejs/dagre` (`npm ci --prefix tools/layout-oracle/node`) | MIT |
| graphviz-rs | workspace `16.1.3` | built by gate | EPL-2.0 |

The Go harness module (`go/d2-harness`) pins d2 and its dependency graph in
`go.mod`/`go.sum`; `scripts/build_d2_harness.sh` verifies `D2_REF` is at the
pinned commit, copies the module to a temp dir, adds a local `replace`, and
builds with `GOPROXY=off` by default (works from the warmed Go module cache;
set `GOPROXY=https://proxy.golang.org` to warm it, or
`ORACLE_ALLOW_D2_REV=1` only for deliberate reference updates).  Node
dependencies are pinned by `node/package-lock.json`; `npm ci --prefix
node` uses the local npm cache/registry only when regenerating goldens.

## Regenerating fixtures and goldens

Goldens are checked in (`goldens/<fixture-id>.json`) so the CI gate needs no
network, Node, or Go.  To regenerate after an intentional reference update:

```bash
# 1. Optional: regenerate static fixtures from the generator
python3 tools/layout-oracle/scripts/make_fixtures.py

# 2. Build the pinned Go d2 harness (offline with cached modules)
D2_REF=/home/nzinfo/gv-rs-work/ref/d2 bash tools/layout-oracle/scripts/build_d2_harness.sh
# -> tools/layout-oracle/.cache/d2-harness

# 3. Install pinned Node packages for regeneration (offline if cached)
npm ci --prefix tools/layout-oracle/node

# 4. Regenerate all 100 goldens
D2_HARNESS_BIN=$PWD/tools/layout-oracle/.cache/d2-harness \
  python3 tools/layout-oracle/scripts/generate_goldens.py
```

Override individual sources with `ELK_BUNDLED=/path/elk.bundled.js` or
`DAGRE_MODULE=/path/@dagrejs/dagre` when using the local reference trees.

## Running the gate

```bash
bash judge/gates/layout-oracle.sh
# default report: target/layout-oracle/report.md
bash judge/gates/layout-oracle.sh --report /tmp/layout-report.md
```

The gate builds `graphviz/examples/layout_dump.rs` with all opt-in layout
features (`--no-default-features --features ...`), dumps every fixture, checks
byte-identical deterministic re-runs on a representative subset, then runs
`compare.py` over all 100 fixtures.

`compare.py` checks two layers:

1. **Strict structural constraints** on every graphviz-rs candidate:
   - all fixture nodes present, finite coordinates, positive box sizes;
   - edge count/endpoint topology matches; every route has >= 2 finite points;
   - route endpoints attach to tail/head boxes, allowing the renderer's
     arrowhead trim (up to `max(18pt, 0.3*min(w,h))` outside, `max(8pt,
     0.2*min(w,h))` inside);
   - no node-node overlap (`elk-random` fixtures are exempt because random
     placement intentionally permits overlap); explicit baseline overlap pairs
     may be listed per known-gap fixture and new pairs still fail;
   - direction/rank ordering for acyclic `tala`, `elk-layered`, `dagre`
     fixtures (`direction`, `elk.direction`, `rankdir`);
   - `orthogonal: true` fixtures: every route segment axis-aligned;
   - route clearance from unrelated node interiors for `d2-grid` / `d2-ports`
     (`containment`/obstacle avoidance);
   - `d2-grid`: row/column center alignment and row/column ordering;
   - `d2-ports`: route endpoint lies on the declared port side;
   - `d2-sequence2`: lifelines have distinct x, regular messages are
     horizontal and start/end on the actor lifeline x;
   - `near`: each `near` node lies on the requested side/corner outside the
     base-node bounding box;
   - declared edge labels exist with matching text and finite positions.
2. **Golden geometry comparison** after aligning node-bbox top-left
   translation: node center delta, node size delta, route Hausdorff distance
   (sampled polyline), route endpoint delta, label center delta, total route
   length delta.  Default tolerances: node center 0.5pt, size 0.5pt, route
   2.0pt, label 2.0pt, total route length 2%; overridable per fixture via
   `tolerances`.  When a reference oracle emits no route (ELK box/fixed/random
   packing), route geometry is unscored while the candidate route is still
   structurally checked.

### Known gaps and baselines

`known-gaps.json` lists the currently failing golden geometry fixtures by id
with an explicit reason and recorded baseline metrics (93 entries: 91
geometry-only deviations plus 2 `elk-force` fixtures with one baseline overlap
pair each).  Behaviour:

- fixture **not** in `known-gaps.json`: any structural issue or geometry over
  tolerance fails the gate;
- fixture listed: structural checks still run (only listed baseline overlap
  pairs are tolerated); geometry may differ from the golden but must stay
  within `max_regression_pct` (10%) + `max_regression_abs` (2pt)/ratio of the
  recorded baseline — new regressions fail, improvements pass;
- a listed entry that comes back within tolerance reports `resolved`.

Workflow after an intentional engine improvement:

```bash
# Refresh recorded baselines for known-gap entries (does not add new gaps)
bash judge/gates/layout-oracle.sh --update-known-gaps
# Add/update one explicit gap baseline with a reason
bash judge/gates/layout-oracle.sh --record-gap <fixture-id> --reason "why"
```

Current status (M1): 100 fixtures, structural checks 100/100 pass (with the
2 documented force overlap-pair baselines), golden geometry 7 pass, 93 known
gaps, 0 unexpected failures.  Passing fixtures are 6 `d2-grid` cases and
`elk_layered_01_chain` (exact node/route match).

## Limitations / documented adaptations

- TALA, d2grid, d2sequence2, d2ports, and near are approximate ports in
  graphviz-rs; their geometry differs from the pinned d2 implementation.  The
  fixtures/gate currently enforce topology, direction/rank, grid alignment,
  port attachment, sequence lifelines, near placement, orthogonality and
  obstacle clearance; exact geometry is tracked by baselines until later
  milestones close the gaps.
- The reference d2 port fixtures declare ports as child shapes, so d2 expands
  the host box around them; graphviz-rs exposes ports on the fixed host box.
  Node sizes/routes therefore differ (baseline).
- `near` reference goldens use d2 TALA placement for the base graph, while
  graphviz-rs near places an unpositioned base graph with its deterministic
  grid; relative near constraints are what is compared structurally.
- `d2-sequence2` D2 sources express the core message/self-call sequence; some
  graphviz-rs-specific attributes (async/interval/caption metadata) are
  reflected in fixtures as metadata but not all have a direct D2 source
  equivalent; reference synthetic lifeline-end connections are filtered.
- ELK layered/force/stress/packing currently map to graphviz-rs's
  dot/neato-based implementations rather than native ELK algorithms; `dagre`
  maps onto the dot pipeline.  Exact geometry remains a known gap.
- Graphviz-rs routes are trimmed by the renderer's arrowhead gap (~12pt) at
  the head; endpoint attachment tolerance and route metrics reflect that.
- elkjs 0.12.0 `sporeOverlap`/`sporeCompaction` draw from unseeded
  `Math.random`; `elk_oracle.js` installs a deterministic Mulberry32 PRNG
  (seeded from `elk.randomSeed` or 1) before `layout()` so goldens reproduce
  byte-for-byte.
- Goldens are deterministic for the pinned versions; changing font/DPI,
  reference commit, or Node package versions requires regenerating goldens
  and refreshing known-gap baselines deliberately.
