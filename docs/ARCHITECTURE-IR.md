# 统一绘图 IR 与目标架构（core / engine / render）

> 状态：设计对齐（2026-12-17）。本文件合并三条线的既有设计与约束：
> - graphviz-rs 的 core / engine / render 目标架构（Phase 1 feature 拆分已落地）；
> - `~/src.diagram-port` 的统一 Markdown 绘图工作区与
>   `layout-core` v1（`LayoutGraph`/`LayoutResult`/`LayoutEngine` trait/契约测试，
>   见 `~/src.diagram-port/layout-core` 与 `~/src.note/cardnote/docs/superpowers/specs/2026-09-27-crates-layout-core-v1-design.md`）；
> - `~/src.note/ppt-master` 的规划 IR（`design-spec/v1`/`spec-lock/v1`）、canonical SVG
>   语义规则和 `svg_to_pptx` DrawingML 编译器契约（`ppt-master-planning-ir-spec.md`、
>   `ppt-master-svg-analysis.md`、`skills/ppt-master/references/*`）。

## 1. 分层与数据流

```
[可选] PlanIR（PPT/演示规划层：design_spec / spec_lock、绑定义务、deck 锚点）
                        │  仅 PPT/演示类前端消费
                        ▼
text / markup 前端          DiagramIR / GraphIR（语义绘图 IR）
  DOT / GV ───────────┐
  Mermaid/PlantUML/D2 ┼──►  parse + normalize（core 只解析/规范化，不布局）
  PPT DrawingML 导入 ─┘               │
                                      ▼
                       engine（只做布局，只回传几何）
                                      │
                                      ▼
                         LayoutIR（laid-out 几何 IR；兼容并扩展 layout-core v1）
                                      │
                                      ▼
        render 后端 ◄──────── DrawIR / SceneIR（绘制 IR：页面/元素树/primitive/语义元数据）
          ├─ SVG / DOT / plain / JSON / xdot / fig / pic / pov / tk
          ├─ PPT DrawingML / PPTX package（DrawingML + sidecar + package writer）
          └─ 其他 text2graph / 图形后端
```

硬约束：

1. **core 只解析/规范化**：输入语法 → `DiagramIR`；不包含布局算法、不写文件、不依赖具体 render 后端。
2. **engine 只回传几何**：`DiagramIR` + `EngineOptions` → `LayoutIR`；不接触 render/格式/主题解析。
3. **render 只接收 laid-out IR**：`DrawIR`/`SceneIR` 或 `LayoutIR` → 目标字节/包；不依赖 parser/engine 内部类型。
4. **同构 (isomorphism)**：不同 text2graph 前端共享语义 IR；不同布局引擎共享几何 IR；不同输出后端共享 `DrawIR`；PPT DrawingML 既是 render 后端也是（lossy）前端。
5. **verifier fail-closed**：端口按位置检查、定义先于使用且受 region 作用域约束、结构化属性
   按从 TableGen 生成的键 schema 逐键校验、枚举拒绝未声明值、携带 id 引用的 op 运行 op 级
   检查；未通过 verify 的 IR 不能编码。
6. **确定性/错误为值/无 panic**：沿用 `layout-core` contract 测试族的性质（有限性、确定性、非法输入、能力协商、无 panic）与 diagram-port 的错误行/列结构化输出。

## 2. IR 层次

### 2.1 PlanIR（可选，仅演示/文档规划类输入）

对应 `ppt-master` 的规划 IR，**不混入几何 IR**：

- `design-spec/v1`（Project/Canvas/Theme/Typography/Layout/Icon/Visualization/Images/Content Outline/Speaker Notes）
  与 `spec-lock/v1`（跨页锚点与执行锁）两份投影；
- 五类绑定语义：`Literal requirement` / `Semantic requirement` /
  `Identity anchor` / `Reference` / `Permission/default`，支持 `(binding)` 强化；
- 记录语义关系（`order/link/parent/membership/contrast/overlap`）、画布/字阶/色角色/间距锚点、
  资源清单与 `Content Outline` 冻结的 ids/count/order；
- 规划产物只声明"意图与约束"，不写死元素坐标；几何由执行/布局阶段产生。
- graphviz-rs 这类 text2graph 管线不需要 PlanIR；未来 PPT/演示前端可选用它。

### 2.2 DiagramIR / GraphIR（语义绘图 IR）

由前端 parse/normalize 产生，表达"画什么"，不含最终坐标：

- **通用图模型**（与 `layout-core` `LayoutGraph` 保持字段可映射/可扩展）：
  - `DiagramDocument`：pages/boards（多页 PPT/多画布）、canvas、theme/style tokens、
    metadata/source provenance（file/line/col）、warnings；
  - `nodes`：id / parent_id（扁平结构，容器层级用 id 弱引用，无 operand 回边）/ width / height / label /
    shape / ports / style token refs / semantic role / data refs；
  - `edges`：id / source / target / name（平行边）/ source_port / target_port /
    label / style / routing hints（constraint/weight/rank）；
  - **扩展面**：非纯节点图（sequence/activity/state/ER/甘特等）通过 `DiagramKind` +
    extension payload 或专门布局适配器承载，不强迫所有语义压成普通 node/edge；
  - **Graphviz 映射**：cgraph 的 DOT 属性、HTML/record label、cluster/subgraph、
    compass/port、rankdir/rank/constraint/weight、fill/gradient、页面 viewport 等保留
    字节兼容所需的属性默认值/顺序/spelling；前端需可输出 canonical/dot/plain 所需的原样信息。
- **Markdown 围栏层**（参考 `src.diagram-port`）：`diagram-md`/fence routing 负责
  `mermaid/plantuml/d2/dot` 及别名到前端的映射、缓存与错误展示；各前端只产出 DiagramIR。
- **主题模式**：保持 `parity`（字节级参考，固定字体/主题/数值格式）与
  `unified theme`（共享 Theme token，视觉一致但非字节 parity）两档，不把主题解析混入引擎。

### 2.3 LayoutIR（laid-out 几何 IR）

**复用并版本化扩展 `layout-core` v1 的 `LayoutGraph`/`LayoutResult`/`LayoutEngine`**，
不另起炉灶。v1 已有字段（保留兼容）：

- 输入：`LayoutNode { id, parent, width, height, label }`、
  `LayoutEdge { id, source, target, name, label{text,width,height} }`、
  `EngineOptions { rankdir, nodesep, edgesep, ranksep, engine_specific }`；
- 输出：`PlacedNode { id,x,y,width,height }`（x/y 中心）、
  `PlacedEdge { id,points,label_pos }`、`graph_size`；
- 契约：`LayoutEngine { id, version, capabilities, layout } click`、
  `Capabilities/Feature` 能力协商、`LayoutError`、`PostPassChain`、
  `contract::run_full_suite`（有限/确定/非法输入/能力诚实/无 panic）。

Graphviz/DrawingML 需要的 v2 增量（additive，带默认值/可选字段）：

- 节点：shape/record rects/polygon、node geometry bbox、xlabel anchor；
- 边：Bezier 样条（非仅 polyline）、箭头端点 `sflag/eflag/sp/ep`、
  edge/head/tail/xlabel 位置与 set 标志、orthogonal/curved 路由种类；
- 容器/簇：cluster path、bbox、label pos/dimen、root graph label、页面 bb、
  viewport/zoom/rotation；嵌套容器可映射为 parent 链；
- 单位/坐标：逻辑单位（Graphviz pt、SVG px）在 IR 明确声明；后端负责换算
  （PPT：`1 SVG px = 9,525 EMU`，`1 pt = 12,700 EMU`，Decimal + ROUND_HALF_UP），
  IR 本身不做物理单位截断；
- 能力 `Feature` 扩展：`Ports/Compass`、`Clusters/ContainerLabels`、
  `OrthogonalRouting`、`CurvedSplines`、`OverlapRemoval`、`RankConstraints`、
  `PageTransforms`、`Gradients` 等；引擎必须按能力声明，不支持时返回类型化
  `UnsupportedFeature`（禁止静默降级/假装支持）。

### 2.4 DrawIR / SceneIR（绘制 IR）

render 后端的统一输入，与解析/布局引擎完全解耦：

- **SceneIR**：pages/slides（多页）、每页 canvas（`viewBox`/物理尺寸/DPI）、
  z-order、元素树（group/clip/transform）、主题 token（解析值 + 可选引用）、
  per-page metadata；
- **DrawIR 元素/primitive**：
  - text：显式 line/run/frame 模型（兼容 DrawingML 的 run 模型；`tspan` 的
    x/y/dy 在生成 DrawIR 时行化/升格，避免 "4-line dy block collapses onto a
    single baseline"）、字体栈/回退、基线/锚点、text_policy；
  - shape/path：rect/ellipse/polygon/polyline/Bezier/freeform/custom geometry，
    统一绘制类型（参考 Graphviz rich 的 `Prim`/`Paint`/`Pen`）；
  - paint/effect：solid/gradient/alpha/pattern/shadow/glow/clip；
  - image：source/embedded bytes/href、crop policy（adaptive/no-crop）、shape clip；
  - connector/arrow/group/placeholder/hyperlink；
  - `metadata`：渲染中立的语义字段（类似 ppt-master `data-pptx-*`：
    page-role/ master/layout/layer/placeholder/carrier/binding/role 等），
    删除 metadata 不改变画面；group/`use` 展开不复制宿主语义 metadata；
  - 稳定 `id` 与确定性编号；源 `element_id` 保留供 trace/反向链接。

### 2.5 统一流水线调度表与图层管理 IR（T-071 起调度表是数据）

各前端方言（DOT/Mermaid/PlantUML/D2/Penrose/PaperDraw/SysML/OPM）统一经
**调度表（schedule）**编排，而不是把流水线阶段写成 IR：

- 调度表是递归数据（`pass::Schedule` / `pass::Entry`）：条目是原子 pass
  （名称 + 确定性选项）或"子调度表 + 作用域锚点"（module / page / cluster /
  connected component），嵌套深度不限。它不是 IR op，也不进 verifier。
- provenance trace（`pass::ChangeLog`）记录实际执行的整棵调度树：每个 pass 的
  名称、选项、作用域、阶段前后内容哈希；它是执行后的旁路输出，不在渲染路径上
  verify。
- DOT rich-parity 默认路由的内置调度表由 Rust 表数据给出
  （`pipeline::dot_default_schedule`）：
  `normalize(dot→diagram) → lower(diagram→layout) → layout(<engine>{…}) →
  materialize → render(<backend>, svg)`；`algorithms.td` 声明的算法（当前 dot /
  neato / sfdp）通过 `expand_layout_entry` 展开为布局级 phase 子调度表，未声明的
  算法仍是单个原子 pass。调度表文本形式（ir-opt 的 pass-pipeline）可加载同一
  数据结构。
- `DotPipelineArtifacts` 返回 `schedule` + `trace`（以及真实 IR artifacts），不再
  返回 `pipeline.document` 模块；默认/渲染路径不再调用
  `verify_stage(pipeline_module)`。
- `pipeline.*` 方言的 TableGen 定义暂时保留在 schema 中（供历史 IR 读取与覆盖
  测试），但不再由默认路径产出，属于待删除的遗留定义。`PipelineBuilder` 已退役；
  `pipeline.rs` 仅保留 lowering 规则注册表（T-072）与调度表/选项辅助代码。

图层管理是独立的 IR 关注点（`layer` 方言），与 DrawIR 图元正交：

- `layer.stack / group / item / ref / order`：堆叠结构、可见性/锁定/可打印/可导出、
  blend/compositing（isolation/clip/mask）、transform/style/clip 继承、z-order；
- `layer.item` 通过 operand **引用** DrawIR/LayoutIR/DiagramIR 图元而不拥有其绘制语义，
  删除/重排图层不改变图元本身；`layer.ref` 支持共享图层跨页实例化；
- 反向地，每个绘制图元统一携带可选 `layer` 归属（`LayerAttr`：`stack`/`group`
  键为 **id 弱引用**，指向 LayerIR 的 op id；`role` 为无图层树时的软回退）。
  **引用方向固定**：图元 → 图层走 id（不产生 SSA operand 边），图层 → 图元走
  operand（`layer.item` use-def）——Module 保持扁平 arena、单向边，Rust 侧无
  所有权环；render 后端（SVG `data-pptx-layer`、DrawingML 图层、编辑器图层面板）
  据此把绘制操作按图层分组；悬挂 id 由图层树的 id 完整性检查负责；
- render 后端与编辑器以 LayerIR 为图层操作的统一入口，SVG（`data-pptx-layer`）、
  DrawingML、编辑器 UI 共享同一套图层语义。

### 2.6 拷贝审计与 IR storage 借用规则（T-015）

默认路径不得为“经过 IR”在阶段边界重建整图或整表；IR storage 是不可变 chunk，工作列是引擎私有 arena。评审/实现检查清单：

- **唯一允许的 chunk 写边界**：解析结束（diagram chunk）、布局结束（layout chunk）与显式导出（`project_layered_graph_through_ir` / `run_dot_pipeline`）。默认 `dot -Tsvg` 不构建/验证/重建 text/layout module，也不构造第二份 `Graph`；布局结束经 `LayoutStateBuilder` 从 `Layout` 工作列流式编码 fixed-column `LayoutStateChunk`（不创建 `LayoutStateData` 整表中间副本），默认 SVG 通过 `LayoutView`/`LayoutStateView` 零整表解码消费该 chunk（`render_svg_through_ir` 已退役；`LayoutView` 已覆盖 header/records/polygon/channel/anchor 全字段）。`ir_path` 记录 `layout_chunk_publishes` / `layout_chunk_reads`，默认 SVG 断言各为 1，且 `layout_state_full_copies == 0`。
- **验证边界与证明 token**：`drawing_ir::VerifiedModule` 是唯一的验证证明
  （只能由边界校验构造：owned/borrowed 校验，或 `from_storage`/`from_container`
  直接走生成 chunk verifier 后解码）。默认前端/registry 一次边界校验后把 token
  传入 shared lowering/materializer/renderer，`ir_lowering`/`ir_pipeline`/
  `text2ir` 不再对同一不可变模块重复 owned verify（D2 legacy render 与 DOT
  DrawIR render 的重复 verify 已删除）；`svg`/`layout_engine`/
  `layout_bridge` 同时提供 storage/container 入口以在已有 chunk 存储的消费者上
  避免 owned 属性树校验。生成 chunk verifier 使用闭集 `AttrKeyId` 数值分派、
  raw payload 行读取与单遍有限性扫描，warm scratch 与隔离 pool 的边界入口均
  0 alloc；wideflat-m layout storage/container verify 7.83/8.20 ms（warm
  8.12/8.41 ms）。owned 生产者仍需 T-014/T-003 的 chunk 直写与按行 façade
  才能消除 owned `BTreeMap` 遍历成本（owned layout verify 仍 ~33 ms，且
  `StorageModule::from_model` 115 ms 更贵），当前不做 owned→StorageModule 的
  昂贵转换。
- **禁止整图转换**：默认 SVG 渲染路径不得调用 `graph_to_module` / `module_to_graph` / `graph_from_diagram_chunk` / `graph_to_diagram_chunk`（这些只在显式 artifacts 导出/重建与测试中使用）。解析期 `Graph` 直接持有可变的 chunk builder（`DiagramChunkBuilder` 记录格式为链表行：DICT/EVENT/CMD/EDGE/ATTR 行带 `next`，图头/表头持首行与计数；属性表位于单一 attr chunk 内按表排序链接，默认值继承/传播共享已驻留 value span，不按节点/边克隆属性字符串，无 per-table 行缓冲合并）。`ChunkBuilder` 提供 `set_cell_at`/typed `*_at` 原地 patch/读接口；解析期 root/subgraph 图头在创建时直写并随 `anon_seq`/`graph_seq` patch，节点、边（含向祖先图复制）、字典条目、事件、cmd 通过 `push_*_for_graph` 直接链入所属图。解析完成边界 `publish_parsed_diagram` 不再遍历属性表、节点/边/图头/事件/cmd，也不再遍历 `Graph::nodes` 补写字典条目——第 9 轮起解析期在节点加入各作用域 `nodes` 字典时通过 `push_dict_entry_for_graph` 直写 DICT 成员行（新建、外层查找传播与 `install_node` 均覆盖；`record_parse_dict_membership`），`publish_parsed_diagram` 只校验节点行数并冻结；解析期 DICT 行按成员写入顺序记录，仅显式导出 `graph_to_diagram_chunk` 仍按 `Dict::iter` 桶序写出以保持重建顺序，`attach` 校验改为成员集合比对（非顺序）。`tests/diagram_storage.rs` 固定 `diagram_attr_table_walks == 0`、`diagram_dict_walks == 0`（显式导出 >0），并新增逐作用域成员测试；chunk 通过共享 `ParseChunkCell`（`OnceLock<Arc<DiagramChunk>>`）一次 `set` 即解析全部解析期 `AttrList`（无逐节点/边/子图挂载，不再经 `DiagramChunkCell`/pending/staged 树；首次写经 `prepare_write` 惰性转 `Chunked` overlay 并保留共享 chunk `Arc`）；`parse_events()`/`cmd_graph_attrs()` 是 chunk 读取访问器（解析期直写 builder，解析后追加走 overlay；`set_parse_events`/`set_cmd_graph_attrs` 在 chunk-backed 图上按替换语义生效，`proto_graph_attr` 优先返回 overlay）；`graph_from_diagram_chunk` 不再把事件/cmd 解码成 owned `Vec<String>`，`parse_events_are_chunk_backed`/`cmd_graph_attrs_are_chunk_backed` 有测试固定；`DiagramChunkBuilder::finish` 将 blob 直移入 byte chunk；`tests/ir_path.rs` 断言解析期 `diagram_chunk_exports == 0`。结构性剩余：`Graph` 的 `nodes: Dict`/`edges`/`subgraphs` 拓扑与布局工作字段仍由 owned 运行结构承载（属性表/解析事件/cmd/节点名与 HTML 为 chunk 读取 façade，重建图的事件/cmd 与节点行直接读 chunk）；第 10 轮把图头 `kind`/`name`/`name_html`/`strict`/`seq`/`anon_seq`/`graph_seq` 也改为 chunk 行 façade（`Graph::header` 为 `Owned` 或 `Chunked{overlay}`，解析/重建/attach 图按 `parse_graph` 行号读 builder/chunk，冻结后写入落 overlay 并可重发布；`ir_path::graph_header_reads` 计数，解析与重建不再保留每图名字 `String` 与 header 标量副本）；冻结前不再写字典条目（解析期直写 DICT 成员行）；`graph_to_diagram_chunk`/`graph_from_diagram_chunk` 仅保留显式导出/重建与测试，显式导出仍按 `Dict` 最终桶序写出以保持重建字节顺序。第 11 轮进一步去掉解析期每节点/边/子图创建时的属性表继承工作副本：`DiagramChunkBuilder::table_inherit`/`table_clone` 不再 clone 继承表的 row-id `Vec`，`parsed_table_chain` 用栈内联 `TableChain`（超过 16 层才 spill），默认解析路径不再为每次创建分配 chain `Vec`；值 span 共享与表行顺序/覆盖语义不变。第 8 轮节点名/HTML 改为 chunk builder/chunk 行 façade（`Node` 仅保留 attrs 与行/过渡元数据，解析与重建不再持有每节点名字 `String`；`Graph::node_name/node_html` 统一读取，`is_chunk_backed`/`attach_diagram_chunk` 强制行引用，新增 builder 行读取与解析/重建/attach 测试）；验证热路径增加连续同名 op 的 owned/chunk schema verifier 缓存（不改变错误顺序，warm 仍 0 alloc）。
- **布局状态拷贝**：`publish_layout_state_chunk` 与 `ir_pipeline::build_layout_module` 走 `LayoutStateBuilder` 流式编码，直接消费 `Layout` 的 typed 列；`layout_to_state`/`layout_from_state` 仅保留给整表 API/测试（并由 `layout_state_full_copies` 计数，默认渲染断言 0），`tests/layout_storage.rs` 固定流式编码与 `LayoutStateChunk::encode` 字节等价。
- **禁止对 IR storage 深拷贝**：chunk 句柄通过 `Arc`/`&Chunk` 共享；`Graph::diagram_chunk`/`AttrList::is_chunk_backed` 暴露读取 façade 身份；`AttrList` 读取按元素借用行视图（`AttrDefRef`/`AttrIter`、`def`/`iter`/`try_for_each`），不再 `Vec<AttrDef>` 整表物化；运行期属性写入只进小型 overlay，且 `set_with_html` 不再为只读 print 标志物化整条 base `AttrDef`；clone 共享 chunk `Arc`，覆盖层写经 `Arc::make_mut` 隔离。`Graph::clone()` 仅用于显式副本/测试，不得在渲染路径重建整图。
- **渲染器借用而非重建**：rich/格式后端直接借用 `Graph` 的 chunk-backed `AttrList` 与 `LayoutView`（工作列或 `LayoutStateChunk` 行视图）；`NodeRt`/`EdgeRt` 只保留渲染必要状态，不得持久化属性字符串整表副本。`ColorScheme` 改为 `Arc<str>` 共享非默认 scheme，`setup_node`/`setup_edge` 的原始 label/color 直接借用属性 façade（仅最终渲染标签文本保留 owned），避免逐节点/边复制原始属性字符串；第 6 轮进一步让 `NodeRt.fill_name` 为 `Option<String>`（默认 `lightgrey` 不分配）、shape 名直接借用、`TextLabel` 初始化延迟到 HTML/record 分支、无标签边的 font/label-font 按需构造（`NodeRt`/`EdgeRt` 960/1160 B 尺寸 pin 不变）；plain 渲染器的 `NodeGeom`（440 B）/`EdgeGeom`（480 B，第 7 轮删除未使用的 `Port.name` 副本）已把节点名、shape 名与 style/pencolor/fillcolor/edge color 改为借用 `Graph` 属性 façade 的 `&str`，箭头 flag 查询不再分配临时 `String`，`init_edge` 按需构造 font/label-font（无标签边不分配 `FontInfo` 字符串）并去掉节点/边 font 临时 `String` 双重克隆；但仍是可变逐元素几何工作行（标签/端口/解析形状/裁剪样条）；把它们改成借用视图需要重写 plain adjust/port/spline 管线，因此 `tests/ir_path.rs` 的零拷贝断言保持显式 ignore（结构性阻塞，未伪造绿色），另有非 ignore 的 `plain_render_tracks_mutable_geometry_working_rows` 固定剩余拷贝数量。
- **拷贝审计清单（非测试）**：默认 SVG 路径只剩“解析期记录/属性/字典成员直写 chunk builder（链表行）→ 冻结（不再遍历 Dict）→ layout 工作列 → layout chunk（流式直接编码）→ 渲染借用行视图”；rich `NodeRt`/`EdgeRt` 仍保留 computed label 文本/样式/样条等 owned 逐元素渲染状态（T-110 已注明完整借用需稳定 attr/layout 借用视图）；plain `NodeGeom`/`EdgeGeom` 剩余几何工作行（显式 ignore）；`layout_algorithm::to_cgraph`/`d2_module_to_graph` 是显式引擎/方言桥；`ir_pipeline` 的 `graph_to_module`/`module_to_graph`/`graph_to_diagram_chunk`/`graph_from_diagram_chunk` 只出现在按需 artifacts 导出/重建与测试中，默认渲染路径与 CLI 零调用（`ir_path::snapshot` 与 trace 负向断言）；重建不再复制事件/cmd owned 列表；第 10 轮起图头字段同样按 chunk/builder 行读取，解析与重建不为每图/子图保留 owned 名字与 header 标量副本。
- **可验证信号**：`ir_path::snapshot()` 的 `graph_constructions` / `plain_element_copies` / `diagram_chunk_exports` / `diagram_attr_table_walks` / `diagram_chunk_reconstructions` / `graph_to_module_calls` / `module_to_graph_calls` / `chunk_attr_reads` / `diagram_chunk_reads` / `layout_chunk_publishes` / `layout_chunk_reads` / `layout_state_full_copies` / `format_ir_reads` 与 `ir_stats` 的 phase 计时、`ir_overhead.sh` 的分配比/时间比必须在每个切片中可复现；禁止通过删除或放宽断言来“变绿”。CLI 首次 chunk 读取发出 `event=read-chunk` trace，显式 chunk 行读取另发 `event=diagram-chunk-read`，layout chunk 发布/读取发 `layout-chunk-publish`/`layout-chunk-read`（`dot` 全部支持格式含 `svg_inline` 与全部工具测试断言；SVG 族断言出现，非 SVG 断言不出现；legacy 导出/重建/整表拷贝 trace 在所有 CLI 路径断言不出现）。
- **允许的逐元素工作副本**：布局引擎工作列、chunk builder 冻结新 chunk 前的临时行、渲染器为单个元素构造的临时几何；这些不得跨阶段保存为第二套权威存储。

## 3. render 后端契约

```rust
pub trait RenderBackend {
    fn id(&self) -> &'static str;
    fn version(&self) -> &'static str;
    fn capabilities(&self) -> RenderCapabilities;
    fn render(&self, scene: &SceneIR, opts: &RenderOptions) -> Result<RenderOutput, RenderError>;
}
```

- **能力/保真度声明**：每个能力按 PPT-master 的保真度词汇标注：
  `NativeStable` / `NativeNormalized` / `Approximate` / `BakeRequired` /
  `SidecarPackage` / `DirectPreservation` / `Unsupported`；未列能力不得猜测/静默跳过，
  要么 fail-closed 报错，要么显式走 bake/sidecar 路径（参考 ppt-master
  "没有列的能力不许猜"、"带病输入不降级、直接拒绝"）。
- **文本/效果烘焙**：无法原生映射的文字/效果按 backend 能力输出
  `BakeRequired`（字体轮廓 path / raster fallback），并标注 fidelity 与 trace。
- **tables/charts/formulas**：PPT 原生对象通过 DrawIR metadata 中的显式
  `data-pptx-replace-with` 等价引用 + sidecar/数据引用 opt-in；fallback 子树带
  canonical sha256 新鲜度戳，源变更后拒绝静默替换（fallback freshness 契约）。
- **package/结构**：多页 PPTX 的 master/layout/placeholder/notes/hyperlinks/
  media/relationship/动画/过渡属于 package 层（`SidecarPackage`/`DirectPreservation`
  语义），不是图形 primitive；`pptx_structure.mode`（flat/structured/baseline/preserve）
  由声明决定，不从页面外观推断。
- **trace/质量门**：转换产出逐元素 trace（tag/decision/id/bounds/fidelity），
  质量门校验 schema/fingerprint/blocking/verdict；错误是可携带值。
- **字节 parity vs 统一主题**：SVG/DOT/plain 等 Graphviz 参考后端保留独立 parity 模式；
  DrawingML 等统一主题后端不承诺与 Graphviz 字节或 PowerPoint 像素一致。

## 4. PPT / DrawingML 专项考虑（对齐 skill ppt-master）

- **canonical SVG 作为页面真相**：ppt-master 主线是
  `PPT intent ↔ project-canonical SVG (+ sidecar) ↔ DrawingML/PPTX package`；
  DrawIR 可直接对接这一模型：SVG backend 渲染 DrawIR，DrawingML backend 从同一
  DrawIR 生成 `p:sp/p:cxnSp/p:grpSp/p:pic/p:graphicFrame` + OOXML 包。
- **画布/单位契约**：viewBox 零原点、正整数 W/H、支持的幻灯片尺寸范围
  （914,400–51,206,400 EMU/边）；转换集中在一处，用 Decimal（≥28 精度）+ ROUND_HALF_UP，
  保持 EMU 整数，不在各转换器里散落浮点换算。
- **文本模型**：DrawingML run 模型不支持段内 x/y 跳变 → DrawIR text 生成时即区分
  视觉行/run frame；text_flow 策略 `preserve|reflow|split` 在后端声明；
  字体缺字/复杂效果走 text-outline bake；CJK/字体栈按 ppt-master 的
  ≤1 拉丁 + ≤1 CJK 栈/角色锚点约定。
- **语义标记**：Master/Layout/placeholder/layer/carrier/binding/role、
  `data-pptx-replace-with`、native chart/table/formula、page-role 与
  specialized metadata 的优先级（专门元数据胜出）；禁止用 `data-pptx-role`
  重复表达已有专门语义；metadata 只声明不推断结构。
- **保真度与拒绝**：`NativeStable/NativeNormalized/Approximate/BakeRequired/
  SidecarPackage/DirectPreservation/Unsupported` 七级（skill references 用词），
  生成端与导出端共享 validator；未知 inline 属性/未映射 conditional 契约报错，
  不因"recipe"扩张支持面。
- **import 边界**：PPTX→SVG/IR 是语义投影（semantic projection），不保证恢复原始
  `<defs>`/`<use>`/path/tspan；源 PPTX 的精确保留走 direct-PPTX/edit-native 路径。
- **规划 vs 执行**：PPT 规划（design_spec/spec_lock）只做语义/锚点/资源/页面职责，
  不写坐标；执行层才产生 DrawIR/几何；这两个 IR 分离，避免把语义约束伪装成几何。

## 5. 与 Phase 1 feature 拆分的关系

| 层 | 当前 feature / 边界 |
|---|---|
| core + 解析 | 常驻库；`core` profile（不含布局引擎） |
| 布局引擎 | `layout-dot`（已拆开，先不进 core）、`layout-neato`、`layout-fdp`、`layout-sfdp`、`layout-twopi`、`layout-circo`、`layout-osage`、`layout-patchwork` |
| 渲染器 | core：canon/dot/gv/plain/svg（rich）/json/xdot；`render-extra`：fig/pic/pov/tk/map |
| CLI 工具 | `tool-gvgen` / `tool-ccomps` / `tool-edgepaint` / `tool-gvmap`（`tools`） |

Phase 1 已落地编译期边界；当前内部仍以 `Graph + Layout` 交互。Phase 2 起：
1. 抽取 `DiagramIR / LayoutIR / DrawIR`（先与 `layout-core` 对齐字段，再增量扩展）；
2. 增加 Graphviz `Graph ↔ DiagramIR`、`Graph.layout ↔ LayoutIR` 适配层，默认 full 构建
   保持现有字节 parity 门；
3. engine 只依赖 IR，renderer 只依赖 `LayoutIR/DrawIR`（或 `DrawIR` 中间的 rich），
   wasm/原生可按 `core -> engine 模块 -> render 模块` 的数值/序列化 ABI 按需加载；
4. 接入其他 text2graph 前端（`src.diagram-port` 的 mermaid/plantuml/d2 等）走同一
   `DiagramIR`；新增 DrawingML renderer 走同一 `DrawIR`/SceneIR。

通用 text2ir 前端机制已落地为 `crates/drawing-ir/src/frontend.rs`
（`TextFrontend` / `FrontendRegistry` / `text_to_ir`，注册表解析后强制 `verify_module`
fail-closed）；参考范围与接入矩阵（含 Penrose、PaperDraw、Mermaid、PlantUML、D2、TextUSM）
见 [docs/TEXT2IR.md](TEXT2IR.md)。


全量覆盖论证与自动化测试见 [docs/IR-COVERAGE.md](IR-COVERAGE.md)：覆盖 Graphviz DOT、Mermaid 23 图型、PlantUML 全支持面、D2、SysML v2/KerML（SysMD）、OPM 设计器、PPT Master/DrawingML、Penrose、PaperDraw，以及统一流水线调度表/provenance trace 与 `layer` 图层 IR 本身。

## Incremental construction (2026-12-19)

Drawing IR must support incremental producers (live editors, continuity /
incremental layout, frontends streaming entities as they parse) in addition
to whole-module rebuilds.  The incremental contract is implemented by
crates/drawing-ir/src/incremental.rs (ModuleEditor):

- Stable identity: operations are addressed by (op name, id/name string
  attribute), never by positional index or freshly allocated SSA id.
- Stable SSA: new operations allocate monotonic ValueIds above the current
  maximum (from_module seeds the allocator from all nested results/operands);
  replacing an operation in place inherits its old result SSA ids when the
  replacement declares none; removing an operation does not renumber siblings
  or reuse its SSA id.
- Order preservation: upsert replaces at the existing slot; insert appends at
  the deterministic end of the target region; remove keeps sibling order.
- Region addressing: upsert_root for module root ops, upsert_in_region for a
  named parent region (for example diagram.document + region 0), edit /
  set_attr / remove_attr / remove for nested operations.
- Determinism and verification: incremental edits consume/produce owned
  Modules, preserve canonical-text/bitcode round-trip equality (after span
  normalization), and callers verify with verify_module before layout/render.
- Continuity-enabling property: because element identities and SSA values stay
  stable across edits, LayoutIR / DrawIR consumers can cache and reuse
  geometry/style by id and apply incremental layout patches instead of
  rebuilding the scene.

## Chunk kernel (2026-12-19, T-010)

`crates/drawing-ir/src/ir.rs` is the arena-native storage kernel that the
Graph↔IR round-trip removal (A-01) builds on.  It is independent of the
current owned `model::Module` until the T-011 adapters land:

- `Pool` is an append-only byte arena; builders reserve zeroed rows and patch
  cells by range, then `freeze()` copies one contiguous region into a chunk.
- `Chunk` / `ChunkRef<'a>` carry a self-describing header (magic `DICH`,
  version, `ChunkKind`, record count, row length, column descriptors follow
  the header) and fixed-stride, little-endian records.  `ChunkRef` borrows an
  arbitrary byte slice and decodes cells with `from_le_bytes`; reading never
  reinterprets bytes, transfers ownership, or uses `unsafe` (the crate has
  `#![forbid(unsafe_code)]`).
- `ChunkDir` is the append-only directory of one module revision; `ChunkId`
  is stable within that revision.
- `SymbolTable` interns `&str <-> SymbolId`; ids are first-insertion order and
  must not affect output ordering or hashing.
- `Index` maps `ElementId -> RecordPtr { chunk, row }`.  An edit appends a new
  chunk and moves the index entry; earlier chunks keep the previous record,
  which is the D-07 revision log with no rewriting.

`semantic_hash` no longer prints the module: it walks the same semantic fields
(op name, operands/types, results, sorted attributes, regions) and hashes the
typed values directly (T-012).

### Chunk storage and container (T-011 / T-016 / T-017)

`ir::StorageModule` encodes the owned `model::Module` structurally into
chunks (operations, operands, operand types, results, attributes, attribute
bytes, region tables, successors) and decodes it back without canonical text;
`StorageModule::from_model` / `to_model` are the serialization-boundary bridge
used by tests.  Attribute records use the compact 17-byte generated layout
(`storage.td`): nested numeric arrays/matrices become dense payloads in the
byte chunk (`ATTR_F64_ARRAY`/`ATTR_I64_ARRAY`/`ATTR_U32_ARRAY`/`ATTR_BOOL_ARRAY`/
`ATTR_F64_MATRIX`), with the old payload ranges packed into the u64 field.

`ir::encode_container` writes header + chunk directory + interned symbol blob
+ raw chunk bytes; `bitcode.rs` entry points delegate to it.  `ContainerView::parse`
validates magic/version/schema hash and every chunk header, retains borrowed
slices for both chunks and the symbol strings (zero-copy `resolve_symbol`, no
per-symbol `String` copy), and validates UTF-8 up front.  `to_canonical_container`
re-encodes the live model in canonical order.

`StorageModule::from_model` no longer retains a cloned owned model: dense
numeric arrays are written straight into the attribute byte chunk, and
`append_model` derives the previous revision by decoding unless the caller
already owns it (`Session::apply` passes its current model directly).  On
`perf-wideflat-m` this halves the storage build (about 199–277 ms with the old
eager clone to 132–193 ms under local load); it is still far more expensive
than verification itself, so hot paths verify chunk-backed artifacts directly
instead of converting an owned `Module`.

`StorageModule::append_model` is append-only: attribute-only edits of an
existing tree append one `ElementPatch` chunk per changed element (generated
`op_storage` columns plus a canonical extras dict for non-schema attributes)
and update `Index::latest(ElementId -> RecordPtr)`; structural edits append a
new manifest revision.  Old chunks are never rewritten, patch chunks before the
latest manifest are ignored when decoding, and threshold regeneration collapses
the log to the one-shot bytes.  `StorageModule`, `ContainerView`, and `Session`
expose `verify_at_boundary` (owning an isolated scratch) and
`verify_with_scratch` (zero allocations after warm-up); `bitcode::decode` and
`ir-opt` verify a borrowed `ContainerView` before `to_model`, and patched
storage falls back to the decoded verifier so error output matches
`verify_at_boundary(Module)` exactly.  Measured on `perf-wideflat-m` (perf profile,
wideflat-m layout module before the final record compaction): layout container
64.7 MB -> 20.5 MB, encode 25.0 ms -> 5.6 ms, decode 15.0 ms -> 0.9 ms; text
decode 39.4 ms -> 1.9 ms, draw decode 52.8 ms -> 2.4 ms.  The legacy-bitcode
1/3 size target remains open because `bitcode` now emits the same container
bytes; absolute encode/decode budgets (<=20 ms / <=10 ms) are met.

### Layout delta (T-095, first cut)

`drawing-ir::delta` computes an engine-independent `LayoutDelta` from two
`layout_bridge::LayoutResult`s: elements are aligned by id, and each record
reports added/removed/moved/resized/rerouted plus before/after geometry for
nodes, edges (rerouted when spline points change; moved when label anchors
move) and clusters. Output order is deterministic (cluster, edge, node, then
id).  Producing the delta as an append-only `layout.delta` chunk and wiring it
into the session API is still open.

### Paged container: code pages vs resource pages (2026-12-20)

`drawing-ir::pages` wraps the flat chunk container in fixed-size pages behind
a page table so code (ops/attrs/SSA records) and resources (the interned
symbol/string blob) live in separate page classes.  Each page table entry
records `PageKind::{Code,Resources}`, page index, stored offset, length and
original offset; code pages are stored first, resource pages after, and
`PagedContainer::read_original(offset, len)` reads any byte range touching
only its pages (e.g. symbol lookup touches resource pages without mapping the
code pages).  `assemble()` is the exact inverse for full materialization and
`StorageModule::to_paged_container(PageSize)` is the public entry.

`PageSize` supports 16 KiB / 32 KiB / 64 KiB.  Measured on a 4000-node module
(698,597 B flat container, 8,005 symbols), min of 10 runs:

| page | pages | resource pages | paged bytes | encode | assemble |
|---|---|---|---|---|---|
| 16 KiB | 43 | 6 | 699,489 | 120 us | 167 us |
| 32 KiB | 22 | 3 | 699,069 | 138 us | 165 us |
| 64 KiB | 11 | 2 | 698,849 | 141 us | 164 us |

Default is **16 KiB**: the overhead versus 64 KiB is only ~640 B / ~2 us
assemble, while 16 KiB matches Apple Silicon's 16 KiB VM page size and keeps
string/resource lookups from faulting a 64 KiB page into cache.  Large
resource-only archives can opt into 64 KiB explicitly via the header's page
size; the choice is always recorded in the file, never inferred.
