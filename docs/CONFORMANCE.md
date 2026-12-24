# Dialect conformance (parse + pixel)

> 2026-12-19. Scope per user requirement: **PlantUML, Mermaid, D2** must
> parse 100% of the reference corpora and render pixel-identically to the
> reference implementations. **Penrose and PaperDraw are excluded.** No
> ad-hoc per-fixture handling or hard-coded expected output is allowed.

## Harness

```sh
python3 tools/conformance/run.py                 # parse + pixel report
python3 tools/conformance/run.py --no-pixel      # parse-only fast pass
python3 tools/conformance/run.py --dialect d2    # one dialect
```

The harness builds `graphviz/examples/dialect2svg.rs` and drives it over the
reference projects under `/home/nzinfo/src.diagram-port` (override with
`--root`). For fixtures with a reference SVG it rasterizes both SVGs with
`resvg` at fixed DPI and compares RGBA pixels exactly. Reports are written to
`target/conformance/report.json` and `target/conformance/errors_*.tsv`.

Reference corpora (current run):

| Dialect | Parse corpus | Reference SVG pairs |
|---|---|---|
| PlantUML | 286 `.puml` fixtures (plantuml-rs/crate/tests/fixtures) | 274 (INDEX + direct reference/) |
| Mermaid | 1637 `.mmd` (tests/fixtures, comparison_sources, benches, mermaid-little ext_fixtures) | 78 (docs/comparisons/*_official.svg) |
| D2 | 57 `.d2` files + 306 e2e Go cases (e2e_dagre_svg_cases.json) | 306 |
| TextUSM | no upstream golden corpus yet | - |

## Status (2026-12-19)

### 1. Parse 100% — achieved

- PlantUML: **286/286** (100%)
- Mermaid: **1637/1637** (100%)
- D2: **363/363** (100%)
- No panics; invalid inputs return structured FrontendError spans.

General parser extensions added (not fixture-specific):

- PlantUML: sprite/SVG multi-line blocks, raw multi-line bracket labels,
  preprocessor macro calls, Teoz `&` prefix, generic sequence arrow scanner
  (colors, half-heads, `[->`/`->]`, circles, activation suffixes), activity
  repeat/switch/goto/label/break/backward, state descriptions/continuations,
  note `as` blocks, class qualifiers/modifiers, component class/port declarations,
  passthrough start tags (ditaa/jcckit/project) as extension payloads.
- Mermaid: multi-line quoted/backtick strings and directives, venn-beta /
  ishikawa-beta / wardley-beta / info headers, flowchart multi-line
  statements and inline edge labels, dotted labeled edges, edge ids, block
  diagram spans/arrow shapes, requirement reverse relations and shorthand
  classes, ER entity aliases/inline blocks/textual cardinalities, radar
  named/non-numeric values, xychart named series and axis ranges, packet
  single-bit fields, treemap/quadrant class markers, gitGraph frontmatter
  mainBranchName, C4 deployment boundaries.
- D2: `...${var}` spread expansion for statements and arrays, edge groups
  `(a -> b)[*].prop`, `(``)` / numeric / escaped / unicode keys, class method
  signatures, textual/word keys.

### 2. Pixel-level identical — 5/274 PlantUML, 0/78 Mermaid, 61/306 D2

Shared `DialectProfile` backends now drive the shared `diagram -> layout ->
draw` lowering with embedded DejaVu/Source font metrics, theme tokens, shape
mapping and per-profile layout-engine preference.  PlantUML `latex`, `math`,
`def`, `creole` and suppressed-`dot` diagrams match pixel-for-pixel
(5/274); all parse corpora remain 286/286, 1637/1637 and 363/363.  Mermaid
and D2 still differ in canvas size/geometry; no fixture exceptions or
hard-coded reference dimensions were added.

Next milestones (must stay general, shared-pipeline based):

1. **D2 render parity**: port complete D2 layout/theme/shape/font/sketch/
   SVG emission semantics into the shared IR/profile pipeline; verify
   against the 306 reference SVGs pixel-exactly.
2. **Mermaid render parity**: port dagre/layout geometry, theme, label
   metrics and SVG emission for the 78 official reference pairs and the
   full fixture render-validity suite.
3. **PlantUML render parity**: extend the profile from text/title/Creole
   diagrams to Java PlantUML-equivalent layout, style, sprite rendering and
   font metrics for the remaining reference SVGs (currently 5/274).
4. Keep the harness as the only acceptance gate; empty/skipped results are
   not counted as passes.

## Non-goals

- No per-fixture special cases, no hard-coded reference dimensions, no
  reading reference SVGs at runtime.
- Penrose and PaperDraw are excluded from the new pixel-parity criterion.

## Shared layout pipeline port (2026-12-19)

Started the shared layout pipeline milestone by porting the layout-core v1
contract onto Drawing IR:

- crates/drawing-ir/src/layout_engine.rs:
  - Feature / Capabilities / LayoutEngine / LayoutError / EngineOptions
  - PostPass / PostPassChain (ordered, short-circuiting)
  - required_features + check_capabilities (feature negotiation)
  - validate_input, run_layout_pipeline (validate -> capabilities -> engine ->
    finite validation -> post-passes -> finite validation)
  - layout_diagram_module (verified DiagramIR -> LayoutGraph -> engine ->
    verified layout.* Drawing IR)
  - contract submodule: 5-property suite (finite, deterministic, bad-input
    rejection, capability honesty, trivial cases)
- graphviz/src/layout_adapter.rs:
  - CgraphLayoutEngine wraps any registered gvc Engine and implements the
    shared drawing_ir::LayoutEngine contract
  - LayoutGraph -> cgraph Graph (clusters, labels, sizes, edges, ports),
    gvc layout/profile dispatch, geometry readback to LayoutResult
  - declared capabilities: SelfLoops + EdgeLabels; v1 node-container
    features reject with UnsupportedFeature
- graphviz/tests/shared_layout_pipeline.rs: D2, Mermaid and PlantUML modules
  run through the shared layout pipeline and emit verified layout IR.
