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

### 2. Pixel-level identical — 187/274 PlantUML, 37/78 Mermaid, 168/306 D2

Shared `DialectProfile` backends now drive the shared `diagram -> layout ->
draw` lowering with embedded DejaVu/Source font metrics, theme tokens, shape
mapping and per-profile layout-engine preference.  PlantUML `latex`, `math`,
`def`, `creole` and suppressed-`dot` diagrams match pixel-for-pixel, and the
2026-12-25 PlantUML profile pass raised the total to **41/274**: shared
preprocessor macro expansion for simple `!procedure`/`!function`/`!unquoted`
definitions, the unsupported `project` release page, wire/flow/regex/files/
HCL/WBS/BPM profile materializers, single-node state/component/rectangle
profiles, multiline activity actions with Java line metrics, and activity
Creole table cells (including `%newline()`/escaped newlines and leading blank
rows).  A further shared activity pass adds start/stop/action/fork/join layout
with PlantUML action metrics, fork/join bars (12px side margins, 28px gap for
two branches and 10px otherwise) and recursive partition wrappers (36.2969px
title band, 10px outer top offset), raising PlantUML to **41/274**.  A shared sequence pass then adds participant/message materialization (participant frames from text metrics, dashed lifelines, solid/dashed message arrows, multi-line labels and leftward/rightward routing), raising PlantUML to **48/274** (221 size_diff, 2 pixel_diff, 3 reference raster errors). A further sequence pass adds autonumber-prefixed bold message labels, sequence note boxes (left/right/over placement with horizontal scene shift to keep notes inside the margin) and self-message loops, raising PlantUML to **54/274** (215 size_diff, 2 pixel_diff, 3 reference raster errors); a further sequence refinement then integer-rounds over-note placement against the participant center and applies `skinparam monochrome true` to implicit/explicit participant fills, raising PlantUML to **56/274** (214 size_diff, 1 pixel_diff, 3 reference raster errors); the remaining activity gaps are decision/merge/loop routing and swimlane lanes.
PlantUML DrawIR scenes opt into Java-style half-up 4-decimal number
formatting through shared scene metadata while other dialects keep
D2/Mermaid scene six-decimal emission and Graphviz's default shared `format_double`
emission, preserving DOT/D2 emission baselines.  All parse corpora
remain 286/286, 1637/1637 and 363/363.  D2
improved from 61/306 to 83/306 via shared SVG emission and profile fixes:
reference-coordinate viewport origin with the outer/inner viewport wrapper,
source-order node/cluster emission, non-rectangular shape border tracing for
edge endpoints, outside-label and connection-icon route clipping, marker
round cap/join, border-radius clipping of class/table separators, and dot
fill-pattern overlays in the shared SVG renderer.  A second pass raised D2
to 103/306: shared IR now carries gradient fill/stroke stops, path masks,
group opacity and the common shadow filter, and the shared SVG renderer emits
lines/grain/paper D2 pattern definitions behind an opt-in feature; the D2
profile gained the Go theme palette catalog (default/terminal/origami/dark
with overrides), Go post-layout cross-rank spacing adjustment, icon/label
position and size rules, node-extent flip height, parser encounter-order
node/cluster emission, dagre compound-order interleaving, pattern-overlay
target filtering and double-border inner-radius clamping.  A third pass
raised D2 to 149/306: ported D2 markdown block/inline parsing and measurement
with semibold and geometric-symbol font tables, code-label light fill and
1.3em line advance, block-property label kinds and label escape decoding,
CJK/emoji grapheme width fallback (ZWJ/FE0F/regional-indicator sequences),
0.8.5 legacy self-edge point sets with centered label defaults, animated edge
dashes and bidirectional path splitting, and edge-label language measurement.
A fourth pass raised D2 to 159/306 with zero pixel_diff cases remaining (all
147 remaining reference mismatches are size_diff): D2 flip height now uses the
real dagre working-graph height, cluster-edge layout endpoints resolve to
longest-chain leaf descendants, edge routes are chopped against raw cluster
boxes and adjusted to fitted container bounds before final outside-label/shape
tracing, outside-label walkback handles merged label segments, cluster outside
label boxes/modifier shifts and 3D/double-border cluster rendering are ported,
dotted class property definitions and class expansion on property assignment
are supported, non-remote links are stripped, tooltip/link appendix icons use
shape-aware placement and are emitted after edges, and raw-body markers use
6-decimal attribute precision.  A fifth pass raised D2 to **162/306**:
D2 root containers with `grid-rows`/`grid-columns` now route to the shared
grid engine through the common lowering (it was already a port of
`d2layouts/d2grid` but unwired), dynamic grid tracks resize objects to their
row/column tracks like d2 instead of distributing leftover into gaps,
dotted `classes.Name: {...}` definitions merge into node styles, and appendix
icon bounds only reserve space for links that the cleaned-link rule actually
emits.  A sixth pass raised D2 to **163/306** by wiring nested grid panels
through the shared grid engine: a board whose only child is a single grid
container now selects the grid engine, cluster-level grid track/gap props are
carried on `ProblemCluster` through the layout bridge into cgraph cluster
attributes, nested panel node sizes propagate back to the root grid outcome
(so every object fills its track like d2), grid-panel boxes are trusted
instead of re-fitted to content, and an inside-container name that repeats the
container's own name now creates the child object instead of capturing the
container.  A seventh pass raised D2 to **164/306**: grid containers publish
their nesting-level font size through the shared layout problem, grid panels
with an explicit `width`/`height` center their tracks inside the requested box
below an inside-top label band, and D2 `shape: sequence_diagram` roots select
the shared sequence engine.  An eighth pass raised D2 to **168/306**: top-level board children that are all
grid panels now route through a synthetic one-row root grid (gap 60) while the
grid engine recursively lays out each panel from its own local tracks/gaps
(root grid attributes are published after cluster creation so they are not
snapshotted into nested panels); D2 cluster labels publish their D2-measured
width/height into the grid engine, panel padding follows the D2 spacing rule
(`top = max(v-pad, label height + 2*padding)`, side padding from label
overflow), and D2 grid tracks grow the thinnest cells to equalize rows/columns
(flooring resized node dimensions) like d2.  A ninth pass raised D2 to
**169/306**, a tenth pass to **170/306** (D2 resize grid row cell positions floor to
integer origins, matching d2 row track placement), an eleventh pass to **171/306**
(grid edges crossing container boundaries use raw centre-to-centre routes with the
half-pixel odd-width node alignment, letting D2 trace/clip the endpoints), and a
twelfth pass to **172/306** (snap near-half floating noise before D2 adjust-layout
node rounding, fixing grid_nested panel0 node y by 1px), and a thirteenth pass
to **173/306** (`shape: sequence_diagram` nodes use zero stroke geometry and a
zero root-canvas pad, matching D2 sequence node bounds and edge caps), and a
fourteenth pass to **175/306** (sql_table `int` type metric width aligned with D2
text measurement, fixing ent2d2 basic/right), and a fifteenth pass to
**176/306** (cluster fit includes horizontal route extent of node-bound edges
leaving/entering the container itself, fixing one_container_loop without
changing container-to-container edges in md-tables): D2 grid containers default their label/icon to
`INSIDE_TOP_CENTER`/`INSIDE_TOP_LEFT` unless explicitly placed, grid panel icon
margins follow D2's container-icon rule (`max(label height, MAX_ICON_SIZE+2*pad)`
top and side overflow spacing), D2 cluster boxes round to integer bounds, and
fractional panel side padding floors its content origin.  The remaining
reference mismatches are 130 size_diff with zero pixel_diff; size
gaps are still concentrated in nested grids with edges/icons, sequence
lifeline/note geometry, near, legend, sketch, and markdown/code label
metrics.  D2 parse remains 363/363.
Mermaid advanced from 29/78 to **37/78**: a shared Mermaid sequence
materializer now emits actor boxes, mirrored foot boxes, lifelines, message
lines (solid/dashed), and the sequence arrowhead marker at the reference
coordinates for the participant/message-only subset (sequence_basic,
sequence_collab); the layout follows the reference sequence algorithm
(150x65 actors, 50px actor margin with label-driven widening, 10px message
bump plus per-message text height, 20px footer gap, diagram margins).  The
same materializer handles sequence notes with the reference `buildNoteModel`
geometry: note-over single/multi-actor spans, left/right placement from actor
margins, `noteMargin` height and theme colors (`#fff5ad` fill, `#aaaa33`
stroke, black note text), so sequence_notes is pixel-identical.  The shared
sequence message metrics now use Mermaid's `calculateTextDimensions` model
(whole-pixel rounded Times/serif advance table with kerning, chosen because
the configured browser font family falls back to the default serif face),
which fixes actor-margin widening for long labels and makes sequence_oauth
pixel-identical.  Sequence autonumber now emits the reference marker-start
number badge and makes sequence_autonumber pixel-identical, raising Mermaid
to **35/78**; combined-fragment frames (alt/else, loop, opt, par/and) with
label boxes, dashed dividers, section guards and activation frame boundaries
then complete Mermaid sequence parity at **37/78** (sequence 8/8).  The
remaining 41 are 3 official error-SVG references (pie_basic/radar_basic/
treemap_basic) plus 38 graph references: flowchart 15, state 7, class 6,
er 4, mindmap 4, architecture 1, requirement 1.  These need the corresponding
Mermaid layout/shape geometry and CSS-resolved emission.
PlantUML (110/274) was re-measured after the shared changes with no
regression; sequence participant shape layout (actor/boundary/control/entity/
database/collections/queue) with path-aware canvas bounds made
`seq_participants001`, `component/svg0001` and `preprocessor/svg0002`
pixel-identical.  The sequence teoz/arrow pass then added full arrow
decorations (circles, crosses, bidirectional and half/open heads), self-message
loops, Creole monospace labels, directional activation spacing, boundary/short
gates, hidden messages, `hide footbox`, teoz parallel/fragment layout and
polygon-HACK canvas widths, making `sequencearrows_0001/0002`,
`teozaltelseparallel_0001–0006` (plus nonreg mirrors), `sequencelayout_0004/
0005/0005b` and additional `teoztimelineissues_*` fixtures pixel-identical
(sequence 68/118).  A teoz colored-group/parallel-note/divider and activation-bar
state-machine pass then made `teoztimelineissues_0002/0004/0009` pixel-identical
(sequence 68/118).  A Creole rich-text pass next added the PlantUML inline
markup parser/measurement, OpenIconic icon rendering, colored background
flood filters, classic message size/subscript line heights, rich note
blocks/tables/bullets and on-message note arrow centering; together with
`teozaltelseparallel_0004` note placement these made `creole_back001`,
`creole_font001`, `creole_mixed001`, `creole_sup_sub001`, `creole_note001`
and `openiconic` pixel-identical, raising PlantUML to **117/274**
(sequence **75/118**).  A `!theme plain` pass then added plain-theme
skinparam expansion (Verdana font, participant padding, root margin, white
participant fill and black 1px borders) and made `jaws6` in `preprocessor/`
and `dev/jaws/` pixel-identical, raising PlantUML to **119/274**
(sequence **77/118**).  A WIP sprite-placement pass then added PlantUML
sprite definitions (`sprite NAME <svg>...</svg>`), active-sprite lookup,
scaled SVG conversion/rendering through DrawIR, creole/note sprite metrics,
note line-height/trailing-space fixes, sequence sprite baseline placement and
activity document titles plus sprite-only activity actions, raising PlantUML
to **155/274** (sequence **108/115**, activity **17/32**; parse 286/286).
Shared DrawIR text attributes `text_length`/`length_adjust` now emit SVG
`textLength`/`lengthAdjust` so sprite text spacing matches the reference,
raising PlantUML to **156/274** (sequence **109/115**; schema hash
`0x24a42eab`).  A PlantUML `<style>` block parser (nested selector rules into
style tokens) and document chrome wrapper (title/header/footer/caption/legend
with document/background/color/font style hooks) followed, plus plain-arrow
sequence inference and participant font/line-color styling, making
`styleFontWeightRoboto` and `a0006` pixel-identical and raising PlantUML to
**158/274** (sequence **111/116**; zero pixel_diff cases).  Handwritten
sequence support (deprecation banner, Java-compatible jittered polygons and
paths, layout shift) and activity swimlanes (lane columns, headers, dividers,
cross-lane orthogonal routing) then made `skinparam_handwritten001/_seq` and
`swimlane001` pixel-identical, raising PlantUML to **161/274** (sequence
**113/116**, activity **18/32**).  PlantUML class single-entity boxes
(circle glyphs, visibility icons, member sections, gradients, stereotypes,
hide/show) and the `skin rose` sequence theme then raised PlantUML to
**167/274** (class **5/25**, sequence **114/116**, activity **18/32**; schema
hash `0xb618a999`).  Activity control-flow materialization followed: hexagon
`if`/`while`/`switch` diamonds, switch case spreading, repeat diamonds and
hexagons with East/South labels, backward boxes, break exit diamonds/edges,
and goto/label loop-back lines, making `if_else_endif`, `while_loop`,
`switch_webhook`, `switch_nested`, `backward`, `break` and `goto_label`
pixel-identical and raising PlantUML to **174/274** (activity **25/32**);
repeat East/South label layout (multi-line labels, extra vertical clearance,
east-label canvas widening) and start-less repeat roots then made
`preprocessor/jaws8` and `preprocessor/jaws9` pixel-identical, raising PlantUML
to **185/274** (activity **27/32**).
Mermaid parse remains 1637/1637 and PlantUML parse remains 286/286.  No
fixture exceptions or hard-coded reference dimensions were added.

Next milestones (must stay general, shared-pipeline based):

1. **D2 render parity**: port complete D2 layout/theme/shape/font/sketch/
   SVG emission semantics into the shared IR/profile pipeline; verify
   against the 306 reference SVGs pixel-exactly (currently 176/306).
2. **Mermaid render parity**: port dagre/layout geometry, theme, label
   metrics and SVG emission for the 78 official reference pairs and the
   full fixture render-validity suite.
3. **PlantUML render parity**: extend the profile from text/title/Creole and
   simple shared profiles to Java PlantUML-equivalent layout, style, sprite
   rendering and font metrics for the remaining reference SVGs (currently
   185/274).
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

## 3. 能力级报告与剩余差异（2026-12-27）

`tools/conformance/run.py` 现在把 `dialect2svg` 场景构建器返回的
`DiagramFamily` 写入每例状态，报告在 `report.json` 中按
`dialect × DiagramFamily` 汇总 parse/pixel，并生成 `capabilities.json`
（`SceneCapability` 注册表 + observed 计数 + unregistered/incomplete）。
能力注册表来源是 `graphviz::dialect::capabilities()`（D2 3、Mermaid 10、
PlantUML 8 个 family），每项声明 layout plugin/invariant、style resolver 与
shared emitter。`judge/gates/scene-capability.sh` 运行
`tests/scene_capability.rs` 和 parse-only 报告，要求所有被语料触达的 scene
family 都有注册能力；`conformance-ratchet.sh` 同时 ratchet 总量和 family
级 pixel_ok。

当前剩余差异（`pixel_ok/pixel_total`）：

| Dialect | Family | Pixel | Remaining focus |
|---|---|---|---|
| PlantUML | activity | 27/32 | decision/merge/loop routing, swimlane lanes |
| PlantUML | sequence | 114/116 | 2 blocked (remote creole image, Java-crash reference) |
| PlantUML | graph | 23/36 | component/usecase/deployment graph geometry |
| PlantUML | chart | 13/19 | salt/mindmap/wbs/gantt/chart profiles |
| PlantUML | class | 5/25 | compartment/relation geometry and markers |
| PlantUML | component | 1/20 | component/object/deployment symbols |
| PlantUML | er | 0/9 | entity compartments/cardinality markers |
| PlantUML | state | 4/17 | composite/parallel state routing |
| Mermaid | chart | 29/32 | 3 official error-SVG references plus chart styling |
| Mermaid | sequence | 8/8 | complete (participants/messages/notes/autonumber/activation/self/fragments) |
| Mermaid | flowchart | 0/15 | flowchart shape/edge/subgraph geometry |
| Mermaid | class | 0/6 | compartment/relationship geometry |
| Mermaid | er | 0/4 | entity/cardinality geometry |
| Mermaid | mindmap | 0/4 | tree layout and node shapes |
| Mermaid | state | 0/7 | state/composite geometry |
| Mermaid | architecture | 0/1 | architecture boundary/icon geometry |
| Mermaid | requirement | 0/1 | requirement node/relation geometry |
| D2 | graph | 174/246 | nested grid boards, near/legend/sketch, markdown/code labels |
| D2 | grid | 14/26 | nested grid tracks/label bands |
| D2 | sequence | 0/34 | actor/lifeline/message/note geometry |

`tests/scene_capability.rs` covers representative sources for every registered
family (scene detection, plugin family, finite geometry, shared scene render
byte-parity with the legacy path).  Shared emitter (`dialect/emit.rs`) no longer
contains `DialectProfile` branches: non-graph profile dispatch and D2 geometry
helpers live in their dialect modules; `plantuml_profile.rs` has been migrated
to `dialect/plantuml/profile.rs`.  Remaining T-155 work is deleting legacy
scene shim paths per family and migrating graph-family layout modules off the
dot migration shim.

第 16 轮（2026-12-30）：D2 `empty_nested_grid` 像素一致：空 `grid-rows` block 降级为嵌套 grid 容器（标签 24px bold、按标签宽 +48/高 +45 计算尺寸、20px 面板边距），grid 布局允许无节点但存在 grid 容器的图继续产出 cluster boxes，D2 flip height 在无节点布局中复用 `d2_flip_height(layout)` 修正 cluster 翻转。D2 达到 **177/306**（graph 163/246、grid 14/26、sequence 0/34），parse 363/363。

第 17 轮（2026-12-30）：D2 `source-arrowhead.label` / `target-arrowhead.label` 端点标签实现（斜体 16px、沿路由端点法向偏移与箭头避让、画布边界计入标签盒），`centered_horizontal_connections` 像素一致，D2 达到 **178/306**（graph 164/246、grid 14/26、sequence 0/34），parse 363/363。

第 18 轮（2026-12-30）：D2 `style.multiple` 容器装饰与拟合实现：输出 +10/-10 偏移副本，子 cluster 的 multiple/3D 偏移纳入父级拟合并向上传播扩展，`multiple_box_selection` 像素一致，D2 达到 **179/306**（graph 165/246、grid 14/26、sequence 0/34）。

第 19 轮（2026-12-30）：D2 平行边空隙支持无标签边：`apply_d2_parallel_edge_gaps` 为无标签平行边创建 `ir_label_size`（宽/高 +20），layout bridge 消费空文本 IR 标签尺寸，`self-referencing` 像素一致，D2 达到 **180/306**（graph 166/246、grid 14/26、sequence 0/34）。


第 20 轮（2026-12-30）：D2 反向箭头 `<-`/`*--` 在布局输入交换操作数端点（与参考 `get_edge_endpoints` 的 `src_arrow && !dst_arrow` 一致），布局回读再反转为逻辑端点顺序；`animated` 实现 `stroke-dashoffset = -10*(dash+gap)`，DrawIR stroke 新增 `dash_offset`/`dashoffset` 并输出 `stroke-dashoffset`。`animated` 像素一致，D2 达到 **182/306**（graph 168/246、grid 14/26、sequence 0/34），workspace/clippy/ir-schema 通过。


第 21 轮（2026-12-30）：D2 cluster 拟合改用布局阶段 preliminary-chop 路由与标签中点计算（`d2_chop_route_once` + `fit_route`/`fit_label_tl`），并按参考 `shift_reachable_down` 将 margin/padding 调整扩展到完整对象树（节点 + cluster 参与、父子可达传播、祖先容器增长）。`elk_shim`、`cycle-order`、`straight_hierarchy_container_direction_right`、`disconnect_direction_right` 像素一致，D2 达到 **186/306**（graph 172/246、grid 14/26、sequence 0/34），workspace/clippy 通过。


第 22 轮（2026-12-30）：D2 间距调整对象按出处顺序（cluster/node 交错，与参考 graph 对象序一致）参与 spacing；cluster fit 增加参考 `adjust_delta_for_edges` / `adjust_edges` 收缩限制与边端点随边界移动。`multiple_offset`、`multiple_offset_left` 像素一致，D2 达到 **188/306**（graph 174/246、grid 14/26、sequence 0/34），workspace/clippy 通过。
