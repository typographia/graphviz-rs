# 方言特性对齐与共享 IR 机会（PlantUML / Mermaid / D2 / TextUSM / DOT / Penrose / PaperDraw）

> 状态：2026-12-19。基于当前已验证的 Text → IR → Layout → DrawIR → SVG 主链，逐个检查
> `graphviz/src/frontends/*` 与 `graphviz/src/ir_frontend.rs` 的实际 IR 发射约定，识别
> **语义一致时** 可共享的 IR，并把可复用的规范化视图实现为
> `crates/drawing-ir/src/semantics.rs`。原则：**语义一致才共享；方言差异保留在 raw/body/metadata**，
> 不把不同含义强行压成同一字段。

## 1. 结论摘要

1. **已经共享且语义一致的主干**（无需改动）：`diagram.document/page` + `CanvasAttr`/`ProvenanceAttr`，
   `diagram.node/edge/cluster` 拓扑（`id`/`parent_id`/`source_id`/`target_id` + 强操作数）、节点
   `label`/`shape`/`size`/`style`/`icon`、边 `label`/`style`/`relation_kind`（UML 子集）、
   `diagram.chart/table/text/formula`、`draw.*`（`draw.scene/shape/path/text/connector`）。
2. **可新增共享语义视图（语义一致，已实现）**：类成员、ER/SQL 字段、序列图参与者/消息/片段、
   关系基数/多重度、饼图/柱状图数据、表格数据、标签标记格式。`drawing_ir::semantics` 已提供
   `class_members`、`entity_fields`、`sequence_model`、`relation_info`、`chart_info`、
   `table_info`、`label_format`，保留 raw 拼写与方言独有字段。
3. **发现的具体不一致/机会**：同一语义在各方言使用了不同的 key/包装/词表（见 §3），已由
   `semantics` 统一读取；其中 Mermaid 类成员 `kind="member"` vs PlantUML `"field"`、
   `return` vs `return_type`、5 种 ER/类基数 key、参与者 `sequence` attr 缺失、Mermaid pie
   `slices` vs PlantUML `data` 是最明确的共享化候选。
4. **不能/不应共享的部分**（见 §4）：DOT record/HTML 字节语义、D2 props/style/classes、
   PlantUML preprocessor/skinparam/archimate/salt、Mermaid 图型专属 chart 数据、
   各 ER 方言的 `relation_kind` 语义范围、Penrose/PaperDraw 源程序/规划语义等。它们保留
   各自方言 IR，仅在 lowering 后共享 `diagram.*`/`draw.*`。

## 2. 方言特性矩阵

图例：✅ 语义一致且已共享；🟡 语义一致但语法表示不同（已由 `semantics` 归一化，可继续迁移存储形态）；
➖ 该方言不支持；⚠️ 同名但语义不同，**不共享**。

| 特性/语义 | DOT | PlantUML | Mermaid | D2 | TextUSM | Penrose / PaperDraw | 共享结论 |
|---|---|---|---|---|---|---|---|
| document/page/canvas/provenance | ✅ | ✅ | ✅ | ✅ | ✅ | PaperDraw ✅ / Penrose 自有 dialect | ✅ 共享 op/attr |
| 节点/边/簇拓扑与 parent_id | ✅ | ✅ | ✅ | ✅ | ✅ | PaperDraw lowering ✅ | ✅ 共享 |
| 节点 label/shape/size/style/icon | ✅ | ✅ | ✅ | ✅ | ✅ 基础 label | Penrose/Draw lower ✅ | ✅ 共享基础字段；方言专属样式留 body |
| 类成员（field/method/visibility/static/abstract/type/params/return） | ➖ | 🟡 array `member`（field/method, `return_type`） | 🟡 wrapper dict `member.class-members`（field 用 `member`, `return`） | 🟡 body `d2_class_members`（name/type/constraints） | ➖ | ➖ | 🟡→共享视图 `class_members`；建议后续统一 `member` canonical |
| ER/SQL 字段（name/type/keys/comment/label/stereotype/raw） | ➖ | 🟡 `entity.fields`（`key:bool`,`label`,`stereotype`） | 🟡 `entity.attributes`（`keys:["PK"]`,`comment`） | 🟡 `body.d2_columns`（`constraints`） | 🟡 `body.columns`（`data_type`,`qualifiers`） | PaperDraw table ✅ | 🟡→共享视图 `entity_fields`；key token 归一化，原始 token/raw 保留 |
| 序列参与者 | ➖ | 🟡 `sequence{kind:participant,participant}` + body `participant_kind` | 🟡 body `mermaid_participant_kind` + element_kind | 🟡 `sequence{kind:participant,participant:label}` + element_kind actor | 🟡 body `textusm-sequence-participant` + element_kind lifeline | ➖ | 🟡→共享视图 `sequence_model().participants` |
| 序列消息（arrow/reply/number/activation/destroy/label） | ➖ | 🟡 `sequence` attr；kind 固定 `message` + reply bool | 🟡 `sequence` attr；kind `message/reply/async/destroy` | 🟡 `sequence` attr；kind `message` + reply bool | 🟡 `sequence` attr；kind `sync/async/reply/found/lost` | ➖ | 🟡 核心字段一致 → `SequenceMessage` 规范 kind + raw_kind |
| 序列 combined fragment（kind/guards/operands） | ➖ | 🟡 cluster `fragment{kind,guards,operands}` | 🟡 cluster `fragment{kind,guards}`（operands 推导） | ➖ | 🟡 cluster `fragment{kind,guards,operands}` | ➖ | 🟡→共享视图 `SequenceFragment` |
| UML 类关系 kind（association/composition/generalization/...） | ➖ | ✅ canonical 映射 | ✅ canonical 映射 | ✅ 部分（dependency/association/hierarchy 语义待扩展） | ➖ | ➖ | ✅ UML 子集共享 `relation_kind`/`uml_relation_kind` |
| 关系多重度/基数 | ➖ | 🟡 `source_multiplicity`/`target_multiplicity`；ER `source_cardinality`/`target_cardinality`（crowfoot） | 🟡 类 `cardinality_source/target`；ER `cardinality_from/to`（词表 + raw marker） | ➖ | 🟡 ER `left_cardinality`/`right_cardinality`（`1`/`*`） | ➖ | 🟡→`RelationInfo` 统一语义基数 + raw 保留 |
| ER 关系语义（identifying / cardinality） | ➖ | ⚠️ `relation_kind` 恒 association + `identifying` | ⚠️ `relation_kind` association/dependency 表 identifying，另有 cardinality_from/to | ➖ | ⚠️ `relation_kind` = `one_to_many` 等基数名 | ➖ | ⚠️ **不统一 relation_kind**；用 `RelationInfo` 视图，保留方言值 |
| Chart（pie/bar/xy 等） | ➖ | ✅ pie `categories`+`series`+`data`；bar `kind`/`categories`/`series`/`v_axis` | ✅ pie `categories`+`series`+`slices`；xy/bar `categories`/`series`；其余图型专属 keys | ➖ | ➖ | ➖ | ✅ 共享 `diagram.chart` 容器；🟡 pie slices 归一化；图型专属 data 留 attr |
| Table（columns/rows/header/caption/notes） | ➖ | ✅ `diagram.table` | ➖（ER/cell 在 node/entity） | 🟡 SQL 表在 node+`d2.sql_table` extension | ✅ `diagram.table` | PaperDraw ✅ | ✅ `table_info` 归一化 table op；ER/SQL 表字段走 `entity_fields` |
| Label 标记格式 | ⚠️ `dot_label_kind` plain/record/html | 🟡 creole 等（未显式统一） | 文本内嵌标记（未单独标记格式） | 🟡 `d2_label_kind` plain/quoted/array/markdown/block:tag | plain | Penrose Equation/Text 自有 | 🟡 `LabelFormat` 共享 plain/markdown/html；record/block:tag 方言专属 |
| State / Activity / Architecture(C4, archimate) | ➖ | 🟡 state/activity/archimate 语义丰富 | 🟡 stateDiagram / C4 / architecture-beta | ➖ | ➖ | ➖ | 暂只共享 node/edge/cluster + `state`/`activity`/`architecture` opaque attr；不强行统一细粒度语义 |
| Board / UI（kanban/salt） | ➖ | salt table/extension | kanban/block 等 chart/node | ➖ | `diagram.board` | ➖ | 共享 `board`/`table`/cluster 容器；UI 细节保持方言 |
| 源程序/规划（Domain/Substance/Style, paper plan） | ➖ | ➖ | ➖ | ➖ | ➖ | Penrose `penrose.*` / PaperDraw `paperdraw.*` | ✅ 保留源 dialect；仅 lowering 后共享 `diagram.*`/`draw.*` |

## 3. 已实现的可共享 IR 视图（`crates/drawing-ir/src/semantics.rs`）

| API / 类型 | 语义边界 | 归一化内容 | 保留/不共享 |
|---|---|---|---|
| `class_members(&Operation) -> Vec<ClassMember>` | 类/对象成员（field/method/separator/stereotype） | Mermaid `member` wrapper / PlantUML array / D2 `d2_class_members`；`member`→`field`；`return`→`return_type`；visibility 大小写 | raw、constraints、visibility/static/abstract 缺失时保持缺失 |
| `entity_fields(&Operation) -> Vec<EntityField>` | ER/SQL 字段（name/type/keys/comment/label/stereotype/raw） | Mermaid `entity.attributes`、PlantUML `entity.fields`、D2 `d2_columns`、TextUSM `columns`；`type`/`data_type`；`PK`/`primary_key`→`primary_key`、`FK`→`foreign_key`、`UK`/`UNQ`/`unique`→`unique`、`NOT NULL`→`not_null` | 原始 key token 未逐字保存的按语义标签给出并保留 `raw`；PlantUML `*` 保持中性 `key`，不误判为 PK；comment vs label 不强行互换 |
| `sequence_model(&Module) -> SequenceModel` | 序列图参与者/消息/片段 | 参与者 kind 归一（actor/participant/boundary/control/entity/database/collections/queue）；消息规范 kind（Sync/Async/Reply/Destroy/Found/Lost/Other）+ raw_kind；`reply`/`number`/`activation`/`destroy`；片段 kind/guards/operands（缺失 operands 用 guards.len().max(1)），解析 `fragment_id`（含 Mermaid `mermaid_scope` 对应 fragment cluster） | `arrow` 原样、消息 kind_raw 原样、参与者 activation_events 仅共享 action 序列；`found`/`lost` 无对应方言时保持差异 |
| `relation_info(&Operation) -> RelationInfo` | 关系 kind/多重度/ER 基数 | 读取 `source_cardinality/target_cardinality`、`cardinality_source/target`、`cardinality_from/to`、`source/target_multiplicity`、`left/right_cardinality`；解析 `||`/`1`/`*`/crowfoot/Mermaid 词表；`identifying`/`erd_flavor` | `relation_kind` 保留 raw；仅 UML 词表值进入 `uml_relation_kind`；ER 的 `one_to_many`/identifying 语义不混入 UML；`CardinalityValue.raw` 保留原拼写 |
| `chart_info(&Operation) -> Option<ChartInfo>` | 共享 chart 数据（pie/bar/xy 的 kind/categories/series） | Mermaid `slices` 或 PlantUML `data` 或 categories+first series 归一为 `slices`；series `name/kind/values` | gantt `tasks`、timeline `periods/events`、sankey `flows`、radar/quadrant/xy axis 专属键保留在 chart attr |
| `table_info(&Operation) -> Option<TableInfo>` | `diagram.table` 的列/行/header/caption/notes | PlantUML/TextUSM/PaperDraw 的 columns（字符串或字段 dict）、rows 字符串二维数组 | D2/ER 实体以 `entity_fields` 处理；列样式/单元格样式保持原 attr |
| `label_format(&Operation) -> Option<LabelFormat>` | 标签 markup 类型 | DOT `dot_label_kind` / D2 `d2_label_kind` 的 plain/markdown/html；D2 quoted/array→Plain；DOT record→Record；D2 `block:tag`→Other（保留） | DOT record/HTML 字节实现与 D2 style/theme 不共享 |

### 规范语义类型

- `ClassMemberKind` / `ClassMember`、`EntityField`、`SequenceMessageKind` / `SequenceParticipant` /
  `SequenceMessage` / `SequenceFragment` / `SequenceModel`、`Cardinality` / `CardinalityValue` /
  `RelationInfo`、`PieSlice` / `ChartSeries` / `ChartInfo`、`TableColumn` / `TableInfo`、`LabelFormat`。
- 所有 view 均不修改/丢失原 op 的 body/metadata；它们是对已验证 Drawing IR 的**只读语义投影**，
  可用于工具、跨方言比较、测试和后续 layout/rendering pass。

## 4. 语义不一致（明确不共享）与原因

1. **ER `relation_kind` 同名不同义**：Mermaid ER 的 `association`/`dependency` 表示 identifying 线型；
   PlantUML crowfoot 恒 `association` + `identifying`；TextUSM 用 `one_to_many`/`many_to_one` 等直接编码基数。
   不能把它们映射为同一个 UML `relation_kind`；`RelationInfo` 将 UML kind 与 ER identifying/cardinality 分开。
2. **序列消息 kind 词表粒度不同**：Mermaid 有 `destroy`；TextUSM 有 `found`/`lost`；PlantUML/D2
   只有 `message` + `reply` flag。共享消息语义字段（reply/number/arrow/activation/destroy/fragment），
   但不声称所有方言的 `kind` 字符串一一对应；`kind_raw` 保留。
3. **State/Activity/Architecture 细粒度语义**：PlantUML activity beta/state/archimate 与 Mermaid
   state/C4/requirement 的语义集合与层次不同，当前只共享 `diagram.node/edge/cluster` 外壳及
   opaque `state`/`activity`/`architecture` attr；待各方言给出对齐的语义子集后再建模。
4. **Graphviz/DOT 字节语法**：record/HTML label、隐式属性/defaults、端口/rank 约束的字节兼容细节
   是 DOT 特有；D2 的 style/props/classes、PlantUML skinparam/preprocessor、Mermaid 非图型数据的
   专属 payload 不作为通用 IR。
5. **Penrose / PaperDraw 源语义**：Penrose Domain/Substance/Style/优化器与 PaperDraw
   plan/preference/reference/artist/proofread/install 是程序/规划语义，保留在
   `penrose.*`/`paperdraw.*` dialect；只在 lowering 后共享 `diagram.*`、`diagram.table`、`draw.*`。

## 5. 后续迁移建议（在保证语义一致前提下）

- **P1（已落地）**：Mermaid 类成员已发射 `kind="field"` 与 `return_type`；D2 class 节点已补
  canonical `member` 数组（来源 `d2_class_members`）；Mermaid/TextUSM 序列参与者已补
  canonical `sequence` attr（`{kind:"participant", participant:<kind>}`），D2/PlantUML 原本具备。
- **P2（进行中）**：ER 字段已统一为 canonical `entity{name,fields}`（D2/TextUSM 新增发射，Mermaid 由
  `attributes` 改为 `fields`，`semantics` 删除 D2/body 回退）；关系端点已补 canonical
  `source_multiplicity`/`target_multiplicity` typed 属性（Mermaid/PlantUML/TextUSM 发射，`relation_info` 优先读取）；
  序列消息已补 canonical `fragment_id` typed 属性（Mermaid `mermaid_scope`、PlantUML/TextUSM fragment 归属），`sequence_message` 优先读取；
  下一步继续收敛片段本体/参与者存储。ER `relation_kind` 与方言专属数据仍不迁移。
- **P3（工具化）**：把 `semantics` view 作为 layout/materialize/比较测试的统一入口；oracle/对比测试
  可基于 canonical 语义判断跨方言等价而非字符串 diff。

## 6. 测试

- `crates/drawing-ir/tests/semantics.rs`（7 tests）：类成员/ER 字段/序列/基数/图表/表格/标签格式的跨方言
  规范化与 raw 保留、非共享边界（ER one_to_many 非 UML kind、PlantUML `*`→key 等）。
- `graphviz/tests/dialect_alignment.rs`（6 tests，需 `text-plantuml,text-mermaid,text-d2,text-textusm`）：
  用真实 PlantUML/Mermaid/D2/TextUSM 前端解析结果比较 canonical 语义视图，验证 Mermaid↔PlantUML 类成员、
  Mermaid↔D2↔TextUSM ER 字段、四方言序列参与者/消息、Mermaid↔PlantUML pie、D2↔DOT label format。
- 运行：`cargo test -q -p drawing-ir --test semantics`；
  `cargo test -q -p graphviz-rs --features text-plantuml,text-mermaid,text-d2,text-paperdraw,text-penrose,text-textusm --test dialect_alignment`。
