# Drawing IR 覆盖论证与验证

> 结论：`crates/drawing-ir` 的 TableGen 方言（`plan/diagram/layout/draw/pptx/sysml/opm/
> penrose/paperdraw/pipeline/layer`，112 ops / 109 named types / 183 named attrs）可以编码
> 当前本地生态中各类 text2graph / 建模 / PPT 绘图的**全部语义内容**，以及统一流水线
> 与图层管理本身。本文件给出逐类映射论证与自动化验证入口；
> 验证测试见 `crates/drawing-ir/tests/coverage.rs` 与 `tests/roundtrip.rs`。

## 1. 验证方法与契约

每个覆盖样例都走同一条闭合验证链：

1. 构造 IR `Module`（全部通过 schema 定义的类型/属性/operand 表达）；
2. `verify_module`：检查未知 op、SSA value 定义顺序与 region 作用域、按位置的
   operand/result 类型约束、必需属性、未知属性（除 `discardable.*`）、属性值种类、
   结构化属性的键 schema、枚举值、递归的非有限浮点、region 数量，以及 op 级 verifier；
3. `print_generic` -> `parse_generic` -> 再 verify，断言 canonical 文本 round-trip；
4. `encode_bitcode` -> `decode_bitcode`，断言结构完全相等（LLVM-bitstream 风格容器）；
5. `semantic_hash` 对文本与解码结果一致。

自动测试覆盖：

| 测试 | 范围 |
|---|---|
| `roundtrip.rs: tablegen_schema_registry_is_generated` | generated schema 有 112 ops；关键 dialect/type/attr 可查 |
| `roundtrip.rs: diagram_graph_ops_have_no_dialect_specific_semantic_columns` | `diagram.node/edge/cluster` 无 Mermaid/PlantUML 专属语义列；`diagram.extension` 退役、方言 feature op 已登记 |
| `roundtrip.rs: verifier_checks_port_types_positionally` | 端口约束按位置检查（并集成员不够） |
| `roundtrip.rs: verifier_enforces_definition_before_use` | 定义先于使用 |
| `roundtrip.rs: verifier_scopes_values_to_enclosing_regions` | region 内定义不外泄 |
| `roundtrip.rs: verifier_rejects_nested_non_finite_floats` | 数组/字典内的 NaN/Inf |
| `roundtrip.rs: bytes_attr_roundtrips_and_stays_distinct_from_str` | `Attr::Bytes` 文本/bitcode roundtrip，与 Str 严格区分 |
| `roundtrip.rs: structured_attrs_enforce_their_key_schema` | 键 schema：未声明键、缺必需键、键值种类、开放结构体、枚举键 |
| `roundtrip.rs: enum_attrs_reject_undeclared_values` | 封闭/开放枚举 |
| `roundtrip.rs: op_verifiers_reject_self_reference_and_endpoint_disagreement` | op 级 verifier：自引用、edge 两套端点表示一致性 |
| `roundtrip.rs: open_structs_type_known_keys_and_per_op_kinds_are_enums` | 开放结构体校验已知键的类型并接受未知键；逐 op `*kind` 枚举的封闭/开放行为；必需键 |
| `roundtrip.rs: layout_algorithms_are_registered_and_options_checked` | 布局算法注册表：engine 只接受登记名（别名可查不可作 IR 值）；选项按算法参数表校验，封闭算法拒绝未知选项和类型错误，开放算法放行；`layout.graph` 和 `pipeline.layout` 共用同一注册表 |
| `roundtrip.rs: verifier_declarations_are_consistent_and_every_attr_is_classified` | hasVerifier 声明一致性；每个命名属性恰好是基础类型、已复核的 opaque 或带 schema 的 Enum/Struct |
| `coverage.rs: graphviz_dot_content_is_encodable` | DOT/cgraph 全部绘图要素 |
| `coverage.rs: mermaid_all_23_kinds_are_encodable` | Mermaid 23 种图型逐一编码验证 |
| `coverage.rs: plantuml_all_supported_kinds_are_encodable` | PlantUML FEATURES.md 全部行（含明确不支持项）逐一编码验证 |
| `coverage.rs: d2_content_is_encodable` | D2 board/container/shape/style/image/connection/theme 等 |
| `coverage.rs: sysml2_kerml_modeling_content_is_encodable` | SysML v2/KerML（SysMD）12 类建模 op + 9 种 view |
| `coverage.rs: opm_designer_content_is_encodable` | OPM 设计器（`~/src.opm`）thing/state/link/opd/opl 全套语义 |
| `coverage.rs: ppt_master_drawingml_content_is_encodable` | mix PlanIR + DrawIR + PPTX/DrawingML package 全套 |
| `coverage.rs: penrose_content_is_encodable` | Penrose Domain/Substance/Style/optimize/shape/label/render 全套 |
| `coverage.rs: paperdraw_content_is_encodable` | PaperDraw preference/plan/figure/table/reference/artist/proofread/install 全套 |
| `coverage.rs: unified_pipeline_and_layers_are_encodable` | 统一流水线全链（document→normalize→lower→layout→layerize→materialize→render→package）+ 图层 stack/group/item/ref/order |
| `coverage.rs: pipeline_layer_fail_closed_cases_are_rejected` | 流水线/图层 fail-closed 负面用例：normalize 拒绝 layer.* source、layer.item 拒绝 pipeline.* operand、缺 region/必需属性、render 结果类型锁定、未知属性、未验证 IR 拒绝编码 |

运行：

```bash
cargo test -p drawing-ir
cargo run -p drawing-ir-tblgen -- --td crates/drawing-ir/defs/ir.td \
  --out crates/drawing-ir/src/schema_gen.rs --check
```

## 2. Graphviz DOT / graphviz-rs

| DOT 内容 | IR 编码 |
|---|---|
| graph/digraph、严格/非严格、多图流、canon 属性顺序/默认值 | `diagram.document/pages` + `body` 保存 raw attrs/order/spelling；`diagram.page.canvas` |
| cluster/subgraph、嵌套、compound、cluster 边 | `diagram.cluster`（`parent_id`/`page_id` id 弱引用层级）+ `cluster_kind`/`body`/`metadata` |
| 节点 shape/box/record/HTML label、record fields/rects、gradient、xlabel | `diagram.node.shape/label/geometry/body=record_fields/gradient/metadata`；layout 侧 `layout.node.geometry` 保存 record_rects/polygon/bbox/xlabel_pos |
| 边端口/compass、箭头、约束（rank/constraint/weight/minlen）、style | `diagram.edge.source_port/target_port/constraints/style`；layout 侧 `spline`（Bezier、sflag/eflag/sp/ep）、routing_kind（line/polyline/curved/ortho）、label/head/tail/xlabel pos |
| 边标签/头尾标签/xlabel/root label/cluster label | `layout.edge.*_label_pos`、`layout.cluster.label_pos/label_dimen`、`layout.page` viewport/zoom/rotation |
| fill/gradient/color/pen/arrowhead/字体/样式 | `style/fill/stroke/font/gradient/pattern/effect` 结构化属性 |
| 页面/viewport/size/ratio/overlap/normalize/scale/页面方向 | `layout.options` + `layout.page` + 引擎产物几何；`layout.graph.graph_size` |
| href/tooltip/URL/map/xdot/json | `metadata`（href/URL/tooltip/data 等结构化键）+ `draw.metadata` |
| 多格式输出（canon/dot/gv/plain/json/xdot/svg/svgz/map/fig/pic/pov/tk） | `draw.scene/page` + 对应绘制图元/layout 属性；render 后端再投影 |

测试覆盖了 cluster + HTML/record label + ports/compass + constraints + spline/labels +
viewport/zoom/rotation + layout.node/edge/cluster/page 的完整链。

## 3. Mermaid（23 种图型，mermaid-rs-renderer/pele 12.1.0 全集）

| 图型 | IR 编码（全部经测试） |
|---|---|
| Flowchart | `diagram.document/page/node/edge/cluster` + element_kind/relation_kind/style/body |
| Class | node `element_kind=class` + `member`（fields/methods/visibility/static/abstract） + edge `relation_kind` + package/namespace cluster + note |
| State | node `element_kind=state` + `state`（composite/entry/do/exit/history/choice） + transition edge guard/effect |
| Sequence / ZenUML | participant/lifeline/activation node + `sequence`（sync/async/reply/self/create/destroy/delay/number）message edge + `fragment`（alt/opt/loop/par/ref/critical/break/rect）cluster + note/divider |
| Er | node `entity`（fields/keys/types/nullable/relationships）+ edge cardinality/role + attribute/relationship shapes |
| Pie / XYChart / Quadrant / Sankey / Radar / Treemap / Journey | `diagram.chart` + `chart_kind` + `chart`（categories/series/points/axes/quadrants/flows/hierarchy/journey sections/values/colors） |
| Gantt / Timeline | `diagram.chart`（tasks/start/duration/status/after/milestone/sections/events/periods） |
| Requirement | node/`mermaid.requirement`（req_id/text/risk/verify_method/rationale/relationships，目标 node 为 operand）+ cluster container |
| GitGraph | node/edge + `mermaid.gitgraph` op（branch/commit/parents/merge/cherry-pick/tags/type，目标 node 为 operand） |
| C4 / Architecture | node/edge/cluster + `mermaid.architecture` op（c4_type/args/kind/icon，group cluster 为 operand） |
| Mindmap / Block | node/cluster（root/branch/depth/icon/columns/block）+ tree parent/edge |
| Packet | `diagram.table`（columns/rows/packet fields/width）+ `mermaid.packet` op |
| Kanban | `diagram.board`（columns/cards/actions） |

所有 23 个字符串在 `tests/coverage.rs` 中逐一构造、verify、text/bitcode round-trip。

## 4. PlantUML（plantuml-rs FEATURES.md 全部支持面）

逐行覆盖（测试中逐一编码）：

| PlantUML 行列 | IR 编码 |
|---|---|
| Class / Object / ERD (Chen) | graph ops + `member/entity/relation_kind/body`（字段、方法、可见性、多重度、泛化/组合/聚合/依赖、注释） |
| Sequence / Timing | lifeline/participant node + message edge `sequence` + chart/table timing（lanes/intervals/values）+ fragment/`plantuml.note` |
| Activity v3 / BPM | node `activity`（action/decision/merge/fork/join/start/end/event/gateway/partition） + edge guard/effect + cluster swimlane |
| State | `state/transition`（entry/do/exit/trigger/guard/effect/history/choice/composite） |
| Component/Deployment / UseCase / NWDiag / Flow / Archimate / DOT | graph node/edge/cluster + `plantuml.architecture`/body/relation_kind（component/interface/artifact/node/database/actor/usecase/system boundary/network/group/icon） |
| Mindmap / WBS / Files | tree/cluster hierarchy + `body`（WBS parent/child/order/icon；files tree；mindmap branch/icon） |
| Gantt / Chronology / Chart / Pie | `diagram.chart`（tasks/dates/dependencies/sections/events/series/pie slices） |
| JSON / YAML / HCL / EBNF / Regex / Creole / Def | `diagram.text`（`text_kind`、content/language/style）或 `plantuml.extension` |
| Salt/Wireframe / Wire | `diagram.ui`（`ui` 树：fields/tabs/buttons/trees/scroll/wireframe 元素） |
| Board | `diagram.board` |
| Packet | `diagram.table`（packet fields/offset/width） |
| Math / LaTeX | `diagram.formula`（source/engine/display） |
| Git | `plantuml.extension` + timeline chart |
| DITAA / JCCKit / Project（上游不支持项） | `diagram.text` / `plantuml.extension`（保留原始文本或错误说明，不静默丢弃） |

## 5. D2（d2-rs v0.8.1）

| D2 内容 | IR 编码 |
|---|---|
| board/pages、容器（container/class/package） | `diagram.document/pages/cluster`（cluster_kind/body/layer）+ `d2.metadata` |
| 187 shapes/自定义形状、style/theme/class/vars | `diagram.node.shape/style/body` + `draw.shape geometry/style/theme` |
| connection/arrowhead/multiplicity/ports/labels/sequence/class 图 | `diagram.edge.relation_kind/body/source_port/target_port`（箭头、1..1、方向、label、sequence message） |
| markdown/code/text/icon/image | `diagram.node.label/icon` + `diagram.text` + `draw.text/image`（crop/scale） |
| layout engines（dagre/elk/graphviz） | `diagram.page.layout_options` + `layout.*`（engine 无关几何） |

## 6. SysML v2 / KerML（`~/src.note/SysMD`）与 OPM 设计器（`~/src.opm`）

### SysML v2 / KerML（SysMD）

`sysml` 方言提供 12 个建模 op，覆盖 SysMD README 的 supported subset：

| 构造 | IR |
|---|---|
| package/import/alias/visibility | `sysml.package`（qualified_name/imports/doc/region） |
| part/action/state/requirement/constraint/calculation/interface/item/attribute/block/part_def 等 definition/usage | `sysml.definition` + `sysml.usage`（specializes/redefines/subsets/multiplicity/visibility/value_type/unit/range/expression/body） |
| feature/port/interface/flow/connection/allocation | `sysml.feature/sysml.port/sysml.connection`（direction/conjugates/multiplicity/source_port/target_port/interface_def/connection） |
| requirement/satisfy/verify/derives | `sysml.requirement`（req_id/text/risk/verify_method/rationale/relationships）+ `sysml.view` |
| constraint/calculation/expression/unit/range（可执行求解模型） | `sysml.constraint/sysml.calculation`（expression AST/原文、unit、range；`PayloadAttr` 保存 quantity/value 约束） |
| state/transition/state machine | `sysml.state`（kind/entry/do/exit/state_machine/region）+ `sysml.transition`（trigger/guard/effect） |
| SysML 图形视图（BDD/IBD/state/activity/requirement/parametric/sequence/use_case/timing） | `sysml.view`（view_kind/frame/exposes/projection/view）+ lowering 到 `diagram/layout/draw` |
| KerML 表达式 | `ExpressionAttr` / `RangeAttr` / `UnitMeasureAttr` 结构化；`sysml.text`? `diagram.text`/formula 兜底 |

### OPM（`~/src.opm`，ISO 19450）

对齐 `~/src.opm/src/ir/types.ts` 的 `core/opm/sysml/view/expr` 方言：

| OPM/OPMIR 构造 | IR |
|---|---|
| object/process thing、essence/affiliation/perseverance/valueType/statesOpen/duration | `opm.thing` + `opm_attributes`/`duration`/`body` |
| state（ordinal/markers/duration/value，owner 层级） | `opm.state` |
| structural/procedural link（aggregation/exhibition/characterization/generalization/classification；consumption/result/effect/agent/instrument/invocation/condition/event）、端点 state、card/label/blabel/prob/where/path/cond/evt/not/bi/logic/duration/tag | `opm.link`（operands + `modifiers` 展开字段） |
| OPD 视图树、in-zoom/unfold/fold/visible、布局 sidecar | `opm.opd`（root_view/parent_id/visible/zoom/layout） |
| OPL 句子投影/导出文本 | `opm.opl`（sentence/source/projection） |
| SysML aspect 共享模型/双向投影 | `sysml.*` 与 `opm.*` 共存于同一 `Module`，通过共享 id/value 引用；`discardable.*` 保存语言私有 metadata |

## 7. PPT Master / DrawingML（`~/src.note/ppt-master`）

| PPT/DrawingML 内容 | IR 编码 |
|---|---|
| design_spec/spec_lock 规划、五类绑定/冻结 roster/relationships/canvas/theme/typography/image resources/page role/notes/motion | `plan.deck/theme/slide/resource/binding` + structured attrs |
| 画布/viewBox/EMU（9525/12700/Decimal half-up） | `plan.deck.canvas`、`pptx.deck.canvas/slide_width_emu/slide_height_emu`、`draw.scene.canvas` |
| 形状/187 preset/custom geometry/freeform/connector/path/group | `draw.shape/path/connector/group` + `geometry/transform/clip/pattern` |
| 文本 run/tspan 行升格/paragraph/alignment/font/fallback/underline/strike/color/size | `draw.text` + `text_layout`（lines/runs、text_flow preserve/reflow/split、overflow、spacing）+ `font` |
| fill solid/gradient/alpha、stroke/dash/cap/join/arrows、shadow/glow/reflection/blur（含 BakeRequired） | `draw.shape/path/connector` 的 `fill/stroke/effect/gradient/pattern` 属性 |
| image/crop adaptive/no-crop/shape clip/image scale/fit/poster/media | `draw.image`（crop_policy/shape_clip/image_fit/image_scale/effect）+ `draw.media`（audio/video/notes） |
| table/grid、chart（bar/line/pie/...）、formula（LaTeX/OMML）、sidecar native object | `draw.table/chart/formula` + `pptx.native_object`（data_ref/replace_with_opt_in/fallback_hash/fidelity） |
| Master/Layout/placeholder/layer/carrier/binding/page-role/metadata（`metadata.pptx` 嵌套 dict） | `pptx.master/layout/placeholder/slide` + `metadata/layer`（`draw.*` 元素 metadata 保留渲染中立语义） |
| notes、hyperlink、transition、animation/motion、narration/media、package 结构 flat/structured/baseline/preserve | `pptx.notes/hyperlink/transition/motion/media/deck`（structure_mode）+ `plan.slide.speaker_notes` |
| 保真度七级（NativeStable/NativeNormalized/Approximate/BakeRequired/SidecarPackage/DirectPreservation/Unsupported） | `FidelityAttr` 结构化值；renderer 能力/保真度契约 |
| fallback 新鲜度哈希、trace、质量门 | `fallback_hash`（canonical sha256）+ `metadata`（trace/fidelity/quality）；不通过 verifier 的 IR 被拒绝编码 |

## 8. 扩展与边界

- 新类型/属性必须先加 `.td` 定义并重新生成 `schema_gen.rs`；`--check` 门禁防止 drift；
- 语言私有/未知扩展只能通过已声明的结构化 `PayloadAttr/body` 或 `discardable.*` 携带，
  不允许绕过 schema 的任意字段；
- **键 schema 覆盖度**：135 个命名属性全部归类：43 个封闭结构体（字段集由 IR 规范固定，
  如 pipeline/layer 契约、fidelity、共享几何 point/size/box、penrose/paperdraw 记录）、
  36 个开放结构体（已知键有类型，未知键允许，如 geometry/style/payload/metadata）、
  25 个枚举（7 个封闭：`fidelity_level`、`media_kind`、`structure_mode`、`direction`、
  `visibility`、`spline_kind`、`opm.thing.kind`；其余 18 个是前端可扩展的开放词汇）。
  剩下 24 个结构化属性（`category`、`state`、
  `color`、`requirement` 等）是**有意保持 opaque**：测试只把它们当作普通字符串使用，
  没有任何字典形态的用法可据以声明 schema。`verifier_declarations_are_consistent_and_every_attr_is_classified`
  用具名清单钉住这 24 个，新增属性必须进入 schema 或显式加入清单。封闭/开放的取舍规则：
  字段集由 IR 规范固定才封闭，会随前端扩展的一律开放，避免把单一测试取样的键集误当成完整契约；
- **布局算法注册**：`defs/algorithms.td` 共登记 28 个算法（graphviz 10、ELK 11、dagre 1，加上新增的 forceatlas2、linlog、tree、layered、grid、sequence）；`provider` 指出 graphviz-rs 里的实现 feature，目前除 nop 为 `core`、graphviz 引擎为 `layout-*` 外，新增算法随第二阶段逐个补齐。`layout.graph`/`pipeline.layout` 的 `engine` 只能是登记过的规范名；选项按算法参数表校验（封闭算法拒绝未知选项，开放算法放行）；
- **所有权方向策略**：容器层级（child → parent/page/document/owner）一律用
  `*_id` 字符串弱引用表达，禁止 operand 回边；关系/数据依赖（edge 的
  source/target 与 tail/head、layout/pipeline 的 `source` operand）保留 operand
  use-def。Module 保持扁平 arena、单向边，Rust 侧无所有权环；
  schema 测试 `child_parent_references_are_id_based` 钉住该约束；
- 覆盖测试证明的是**可编码性 + IR 契约**（schema/verifier/序列化），不是各前端 parser 已完成；
  新前端（Mermaid/PlantUML/D2/SysML/OPM/DrawingML 导入）只需产出上述 op/attrs，
  engine/render 不需要了解输入语言。


## 9. Allium 形式化论证（skill allium v3）

上述覆盖矩阵同时用 Allium 行为规格分别建模论证，位于 crates/drawing-ir/specs/：

- core-ir.allium：schema 生成权威性、verify 契约、canonical text roundtrip、
  LLVM-bitstream roundtrip、非法 IR fail-closed、diagram -> layout -> draw -> pptx lowering。
- coverage-graphviz.allium：Graphviz DOT 文档/画布、cluster、节点与 HTML/record label、
  边/端口/约束、几何与 Bezier spline、格式投影到 DrawIR。
- coverage-markdown-diagrams.allium：Mermaid 全部 23 图型逐条 rule、PlantUML FEATURES.md
  全部行逐条 rule、D2 board/container/shape/connection/image/markdown。
- coverage-sysml-opm.allium：SysMD SysML v2/KerML（package/definition/usage/feature/port/
  connection/requirement/constraint/calculation/state/transition/view）与 src.opm OPM
  （thing/state/link/opd/opl + 与 sysml 共享模型/双向投影）；src.opm 的 STATUS 显示
  M1-M28、1841 测试，是 OPM + SysML2 联合设计 Web 应用（原型/实现比“做了一半”更完整）。
- coverage-ppt-drawingml.allium：ppt-master PlanDeck/PlanTheme/PlanBinding、canvas/EMU 契约、
  DrawText text_flow、DrawShape/Path/Image/Effect、native table/chart/formula/sidecar、
  PPTX package metadata/fidelity 七级。
- coverage-pipeline-layers.allium：统一流水线阶段契约（document/normalize/lower/layout/
  layerize/materialize/render/package + artifact）、确定性选项、图层 stack/group/item/
  ref/order 的可见性/继承/混合/z-order 契约、图层与 DrawIR 图元的引用正交性；
  另含 stage trait 语义（Symbol/Terminator/Pure/Geometry/Scene/Effectful）与
  阶段边界/operand union 的 fail-closed 负面用例。

验证命令（本地 allium CLI 已安装；CI/脚本无该工具时跳过并打印提示）：

    allium check crates/drawing-ir/specs
    allium analyse crates/drawing-ir/specs

当前 6 份规格 allium check 与 allium analyse 均为 diagnostics=[] / findings=[]（exit 0）。


## 10. Penrose 与 PaperDraw（新增参考范围）

本地参考源码：

- `/home/nzinfo/src.svg/penrose`（Penrose：Domain/Substance/Style 三段 DSL + optimizer/renderer；github.com/penrose/penrose @ `d46d92b7b`）
- `/home/nzinfo/src.svg/PaperDraw`（PaperDraw：研究论文图表的 agent harness；git@github.com:xzx34/PaperDraw.git @ `5de7daa`）

### Penrose

| Penrose 内容 | IR 编码 |
|---|---|
| Domain DSL（types/predicates/functions） | `penrose.domain` + `PenroseDomainProgramAttr` |
| Substance DSL（declarations/predicates/autolabel/labels） | `penrose.substance` + `PenroseSubstanceProgramAttr` / `PenroseLabelAttr` |
| Style DSL（canvas/forall/where/block/layering） | `penrose.style` + `PenroseStyleProgramAttr` / `PenroseSelectorAttr` / `PenroseBlockAttr` |
| ensure/encourage objectives、LBFGS/optimizer state | `penrose.optimize` + `PenroseOptimizationAttr` |
| deterministic variation seed/name | `PenroseVariationAttr` |
| rendered Circle/Ellipse/Rectangle/Path/Polyline/Equation/Group/Image | `penrose.shape` + `PenroseShapeAttr` |
| equation/text label and LaTeX/MathJax | `penrose.label` + `PenroseLabelAttr` |
| SVG render/scene assembly | `penrose.render` -> `draw.scene` |

### PaperDraw

| PaperDraw 内容 | IR 编码 |
|---|---|
| LaTeX paper/source and figure environment | `paperdraw.latex_source` + `PaperDrawLaTeXSourceAttr` |
| aesthetic preferences（color/typeface/icons/density/anti-AI habits） | `paperdraw.preference` + `PaperDrawPreferenceAttr` |
| experiment figure/table overall plan | `paperdraw.plan` + `PaperDrawPlanAttr` |
| first figure / experiment figure / appendix figure | `paperdraw.figure` + `PaperDrawKindAttr` / `PaperDrawFigurePlanAttr` |
| experiment table plan | `paperdraw.table` + `PaperDrawTablePlanAttr` |
| reference figures and learned standard | `paperdraw.reference` + `PaperDrawReferenceAttr` |
| independent artist/model variants | `paperdraw.artist` + `PaperDrawArtistVariantAttr` |
| proofreading findings/fixes | `paperdraw.proofread` + `PaperDrawProofreadAttr` |
| install into LaTeX paper | `paperdraw.install` + `PaperDrawInstallAttr` |

测试：`coverage.rs: penrose_content_is_encodable`、`coverage.rs: paperdraw_content_is_encodable`。

## 11. 统一流水线调度表与图层管理

各前端是方言，但统一管线不是方言的堆叠：自 T-071 起，**实际执行的流水线是调度表
数据**（`pass::Schedule`，递归的原子 pass / 子调度表 + 作用域锚点），执行结果由
provenance trace（`pass::ChangeLog`：名称、选项、作用域、前后内容哈希）记录；两者都
不是 IR，也不进 verifier。DOT rich-parity 默认路由的内置调度表见
`pipeline::dot_default_schedule`，`DotPipelineArtifacts` 返回 `schedule` + `trace`。
`layer` 方言把图层管理从 DrawIR 中拆出，供 render 后端与编辑器共享。

### pipeline 方言（遗留，默认路径不再产出）

`pipeline.*` 的 TableGen 定义仍保留在 schema 中，用于读取历史 IR 与覆盖测试；默认
渲染路径与 `PipelineBuilder` 已不再生成它，后续可整体删除。下表描述的是这些遗留 op
的编码能力：

| 流水线要素 | IR 编码 |
|---|---|
| 前端声明（id/aliases）、deterministic、diagnostics fail-closed、provenance | `pipeline.document`（frontend/options/provenance + stages region） |
| 阶段表达（stage kind + body region） | `pipeline.stage`（Terminator） |
| 阶段产物（artifact_kind/payload/provenance） | `pipeline.artifact`（Pure） |
| 规范化：前端原始文档 → DiagramIR | `pipeline.normalize`（source: pipeline.document/diagram.*，rule=dot-to-diagram 等） |
| dialect 转写（diagram/layout/draw/pptx 间显式 pass） | `pipeline.lower`（source 允许 artifact/diagram/layout/draw 全部类型） |
| 引擎布局（engine/engine_version/options/rankdir 等） | `pipeline.layout`（Geometry trait） |
| 图层划分（stack order/default visibility） | `pipeline.layerize` → `pipeline.layer_stack` |
| SceneIR 组装 | `pipeline.materialize` → `draw.scene`（source 允许 artifact/layer_stack/layer.*/layout.*） |
| 渲染（renderer/format/fidelity） | `pipeline.render`（Effectful）→ `pipeline.artifact` |
| 打包（pptx 等 package_kind） | `pipeline.package`（Effectful）→ `pipeline.artifact` |

### layer 方言

| 图层要素 | IR 编码 |
|---|---|
| 图层堆叠（order、visible/locked/printable/exportable 默认值、isolation、继承规则） | `layer.stack`（`owner_id` id 弱引用 + stack/defaults/compositing/inheritance + body region） |
| 图层分组（kind、expanded、blend/compositing、z） | `layer.group`（`parent_id` id 弱引用） |
| 图元归属（引用 draw./layout./diagram. 图元，不拥有绘制语义） | `layer.item`（parent + item operand + binding/visibility/blend/compositing/inheritance/transform/clip/z） |
| 共享图层跨页实例化 | `layer.ref`（ref target/instance） |
| 重排（before/after/z） | `layer.order`（Effectful） |
| 绘制操作按图层区分（uniform layer attribution） | 全部绘制图元 `draw.shape/path/text/image/connector/table/chart/formula/media/group` 统一携带 `layer` attr；**引用方向固定**：图元 → 图层用 **id 弱引用**（`LayerAttr.stack/group` 引用 LayerIR 的 op id，不产生 SSA operand 边），图层 → 图元用 operand（`layer.item` use-def）；Module 保持扁平 arena、单向边、Rust 侧无所有权环；悬挂 id 由图层树自身的 id 完整性检查负责（schema verifier 不做符号解析）；render 后端按 `layer` attr 分组渲染操作 |

测试：`coverage.rs: unified_pipeline_and_layers_are_encodable` 全链构造 + verify +
canonical 文本 roundtrip + bitcode roundtrip + semantic hash；
`coverage.rs: pipeline_layer_fail_closed_cases_are_rejected` 负面用例；
`coverage.rs: draw_ops_carry_layer_attribution` 全部绘制图元的统一图层归属；
`coverage.rs: layer_references_are_id_based` 图层引用方向与 id 完整性。
