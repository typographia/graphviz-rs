# 统一 Text → IR → SVG 计划（PLAN v2）

> 本文件覆盖上一版布局算法对齐 PLAN；上一版 P0-P6/TALA/ELK/dagre/d2 布局交付已作为基线保留。
> 本轮目标见 `GOAL.md`：graphviz-rs 作为绘图界 LLVM 式共享后端，**包括 Graphviz DOT 本身**在内的所有输入都走 Text → Drawing IR → Layout IR → DrawIR/SceneIR → SVG；多前端共享布局与渲染。

## 0. 现状基线（2026-12-18）

- 仓库：`~/src.svg/graphviz-rs`，master 基线提交 `5ae1b00`（`test/profile`、`text2ir` 前端注册表与参考范围已完成）。
- 布局注册表：`crates/drawing-ir/defs/algorithms.td` 共 37 个算法、provider 全非空；16 个 opt-in layout feature 不在默认 `full`；schema `98 ops / 95 types / 165 attrs`，hash `0xab63134a`。
- 回归：默认 `cargo test -q -p graphviz-rs` 80 suites / 557 passed / 0 failed；全部 opt-in 特性 823 passed / 0 failed；`drawing-ir` 14+7+17 passed；`layout-oracle.sh` 100 夹具 pass=7 resolved=36 known-gap=57 fail=0；`perf-baseline.sh` 通过；`ir-schema.sh`/`feature-matrix.sh` 通过。
- 已知 CI 问题：`ci.yml` 的 `test (linux)` 在未提供 reference build/共享 golden 目录时，`cross_validate` 两个环境用例失败（最近多次提交均如此，非代码回归）；本轮纳入 G-T2I-11 修复。
- Drawing IR：`crates/drawing-ir` 已有 plan/diagram/layout/draw/pptx/pipeline/layer TableGen dialects、生成 `schema_gen.rs`、canonical text + LLVM-bitstream、verifier；`defs/penrose.td`、`defs/paperdraw.td` 与 `diagram.document.kind`（dot/d2/mermaid/plantuml，open）已建模；coverage 测试覆盖 Mermaid 23 图型、PlantUML 29 图型可编码性。
- Text2IR：`crates/drawing-ir/src/frontend.rs` 已实现 `TextFrontend`（id/aliases/dialect/parse）、`FrontendRegistry`（归一化/原子注册/解析列表）、`FrontendOptions`、`FrontendError`（span）、`text_to_ir`，解析后强制 `verify_module`；当前仅有 mock 测试，尚无任何真实前端注册。
- 当前 DOT 路径：`graphviz` crate 仍是 `parse_dot → cgraph::Graph → gvc::layout → rich SVG` 直连；`drawing-ir` 与 `graphviz` 之间还没有 Graph↔DiagramIR、Layout↔LayoutIR、DrawIR↔rich 适配层；DOT 尚未经过 Drawing IR，rich SVG 也不是 DrawIR 渲染器。
- 外部参考：`~/src.svg/penrose`（`d46d92b7b`）、`~/src.svg/PaperDraw`（`5de7daa`）、`~/src.diagram-port`（mermaid-rs-renderer/pele/ondine/mermaid-little、plantuml-rs/plantuml-little、d2-rs/d2-little、graphviz-anywhere、textusm）、d2 `3c8f51c`、elkjs 0.12.0、dagre 3.1.1、Graphviz 16.1.3。

## 1. 架构约定（本轮必须遵守）

```
text 前端(TextFrontend) ──► Drawing IR Module ──verify──► pipeline.normalize/lower
                                                            │
                        算法注册表 + profile ──► layout ──► LayoutIR（几何）
                                                            │
                                                 layerize / materialize
                                                            ▼
                                       DrawIR/SceneIR ──► SVG（parity / unified theme）
```

- 新增功能不得在 `Graph → SVG` 上再开旁路；Graphviz 兼容数据（cgraph 属性/Label/端口/record/HTML/cluster/rank 约束）通过适配层进入/离开 Drawing IR，不能在流水线中间丢失语义。
- `pipeline` dialect op 表达阶段边界；`layout.graph`/`pipeline.layout` 的 `engine` 仍必须来自 37 个注册算法表；`profile=graphviz|d2` 能力协商不降级。
- 默认 Graphviz 16.1.3 输出基线是硬约束：新增 opt-in 能力不进默认 `full` 引擎列表；IR 主路径的 parity 模式必须通过既有字节/像素与快照门禁。
- 前端/IR/布局/渲染都需确定性、有限几何、错误为值、verifier fail-closed。

## 2. 缺口清单（G-T2I-*）

### 2.1 共享 IR 主链与 DOT 前端（M1）

- **G-T2I-01 DOT TextFrontend 与 DOT→Drawing IR 投影**
  - 现状：`TextFrontend` 契约已有，但无注册的真实前端；`parse_dot` 只产出 cgraph `Graph`。
  - 缺口：实现 `DotFrontend`（id=`dot`，aliases=`graphviz`,`gv`），把 DOT 解析结果投影为经验证的 Drawing IR（`pipeline.document`/`diagram.*`，保留 graph/node/edge 属性、默认值/顺序/spelling、cluster/subgraph、rank 约束、ports、record/HTML 标签、provenance span）；提供 Graph↔DiagramIR 双向/保真适配与语义哈希/一致性测试。
  - 目标：`FrontendRegistry` 注册 dot；`text_to_ir(registry,"dot",src)` 返回通过 verifier 的 Module；无效 DOT 返回带 span 的 `FrontendError`；关键语义不可丢失（有字段映射表与 roundtrip 测试）。
  - 验收：DOT 语料（含 cluster/ports/record/HTML/rank/属性默认值/字节标签）全量投影与 verifier 通过；`cargo test -p drawing-ir` 新增回归；错误用例无 panic。

- **G-T2I-02 DOT 的 Text → IR → Layout → DrawIR → SVG 主路径与 Graphviz parity**
  - 现状：`gvc::layout` + rich SVG 直接消费 `Graph`/`Layout`，未经过 Drawing IR；default Graphviz 基线已存在。
  - 缺口：实现 IR pipeline 执行器/适配层（DiagramIR→布局输入→LayoutIR→DrawIR/SceneIR→SVG）；让 DOT 默认/兼容路径走同一流程（或在 parity 验证阶段由 IR 驱动并保留旧渲染作为字节参考），保持 16.1.3 输出不变；将 37 个布局引擎接入 IR 路径（至少 Graphviz 10 个先接入，d2/TALA/ELK/dagre 后续接入）。
  - 目标：`dot` 默认 SVG 经 Text-IR-SVG 流程可达；IR 中间产物可打印/编码/验证；新增 API 如 `render_via_ir(frontend, source, options)` 或 `Job` IR 路径；不改变默认 `full` engine list。
  - 验收：现有默认全量测试、SVG/自环快照、Graphviz 参考基线全部通过（字节/像素不变）；新增 IR 路径 e2e 测试覆盖 DOT→IR→SVG 与错误路径；`feature-matrix.sh`/`ir-schema.sh`/`layout-oracle.sh` 通过。

- **G-T2I-03 通用 pipeline 执行/适配与 layout-core 对齐**
  - 现状：`pipeline.*` 仅为 TableGen schema/coverage 样例；`layout-core` v1 在 `~/src.diagram-port/layout-core`，尚无 bridge；没有执行 pipeline 的 Rust API、lowering 规则注册、阶段选项/diagnostics/trace。
  - 缺口：实现可执行 pipeline（document/normalize/lower/layout/layerize/materialize/render）、lowering pass 注册与规则表（含 source/target dialect）、LayoutIR↔layout-core v1/v2 字段映射（Bezier/cluster/ports/anchors 等增量）、capability 协商与 fail-closed 错误；提供 mocked frontend + DOT 的端到端测试。
  - 验收：pipeline API 测试覆盖各阶段、未知 stage/rule/选项报错、验证失败拒绝；文档记录 layout-core 映射与 v2 增量；`drawing-ir`/workspace clippy/tests 通过。

### 2.2 共享渲染、wasm/fence 与工程门禁（M2）

- **G-T2I-10 DrawIR/SceneIR → SVG 共享渲染器与统一入口**
  - 现状：rich SVG 消费 `Graph`/`Layout`；draw dialect 有 schema/coverage，但没有 DrawIR 渲染器；无 `render(frontend, source, options)` wasm/fence 入口；现有 wasm 仅 Graphviz 基线。
  - 缺口：实现 DrawIR/SceneIR→SVG 渲染（text line/run/frame、shape/path/paint、connector/group/metadata/layer，parity 与 unified theme 两档）；把 Graphviz rich 输出迁到/对齐该渲染器（或经 DrawIR 适配）；提供 JSON/错误结构化的 wasm/API facade；Markdown fence 别名路由（dot/graphviz/gv、d2、mermaid、plantuml/puml、penrose、paperdraw、textusm）。
  - 验收：DOT parity 快照通过；DrawIR 直接单测/SVG 快照；wasm 构建与 size/perf 基线通过；fence 路由/错误 JSON/未知前端测试通过；不破坏现有 `graphviz` API。

- **G-T2I-11 测试/CI 门禁补齐**
  - 现状：`layout-oracle`/perf 等门禁已存在；GitHub Actions `ci.yml` 的 `test (linux)` 因 `cross_validate` 缺少 reference build/共享 golden 目录失败（最近多次提交重复）。
  - 缺口：修复 CI（在 CI 中准备/固化参考 fixture，或把环境依赖用例显式门控并把纯 Rust 基线纳入可重复 golden；不得掩盖真实字节回归）；把 text2ir/前端契约/pipeline/DrawIR 测试纳入门禁；保证默认/all-feature clippy/fmt/test 与 `ir-schema`/`feature-matrix`/`layout-oracle`/`perf-baseline` 全绿。
  - 验收：最新提交 GitHub Actions `ci.yml` 两个 job 均 success（记录 run id/结论）；本地全套命令与门禁全绿；回归清单写入 PLAN。

### 2.3 外部 text2ir 前端（M3-M5）

- **G-T2I-04 Mermaid 前端适配**
  - 现状：Drawing IR 文档 kind/23 图型可编码覆盖；`~/src.diagram-port` 有 mermaid-rs-renderer(mmdr)/pele/ondine/mermaid-little，但 graphviz-rs 无 Mermaid parser/adapter。
  - 缺口：实现/桥接 Mermaid `TextFrontend`（id=`mermaid`，别名 `mmd`）；优先覆盖图类 Flowchart、Class、State、ER、Sequence（以及至少 Pie/Gantt/Timeline/Mindmap 等扩展）+ 其余 23 类以 `diagram.kind`/extension payload 显式承载；错误带行号；输出经验证 Module。
  - 目标/验收：至少 8 个优先级图型夹具从 Mermaid 源码 → 验证通过 IR → SVG（经共享布局/渲染或保留参考后端校验）；全部 23 图型至少能编码/解析为验证通过 IR 或有结构化 unsupported 错误；确定性/错误测试；与 mermaid 参考 crate 的语义/视觉对比记录。

- **G-T2I-05 PlantUML 前端适配**
  - 现状：文档 kind/29 图型 IR 覆盖；`plantuml-rs`/`plantuml-little` 在 diagram-port；本仓无 PlantUML parser。
  - 缺口：`plantuml` TextFrontend（别名 `puml`）适配/桥接；优先 Class/Sequence/Activity/State/Component/Deployment/UseCase/Object/ERD（及 Table/JSON/YAML?）转 `diagram.*`；输出验证 Module；共享 SVG/表格/序列后端或参考 parity 校验。
  - 验收：至少 8 个核心图型端到端 SVG 通过新主链；全部 29 类可解析编码或有显式 unsupported 错误；夹具/错误/确定性测试；参考差异记录。

- **G-T2I-06 D2 前端与共享布局集成**
  - 现状：d2 布局算法（TALA/ELK/dagre/grid/near/sequence2/d2ports + profile）已在 graphviz-rs 实现；D2 语法前端在 `~/src.diagram-port/d2-rs`/`d2-little`，本仓无 D2 parser。
  - 缺口：实现/桥接 D2 `TextFrontend`（id=`d2`）；D2 对象/容器/连接/样式/sequence/table 语法 → `diagram.*`；经共享布局注册表（默认 `profile=d2`，TALA/ELK/dagre/grid/sequence2 等）与 DrawIR→SVG 渲染；编排参考 oracle/golden。
  - 验收：D2 代表性夹具（flow/container/sequence/table/ports）端到端 IR→SVG；结构约束与 known-gaps 记录；D2 布局引擎通过 IR 路径调用的测试；确定性/错误 span。

- **G-T2I-07 Penrose 参考与前端/IR 桥**
  - 现状：`penrose.*` dialect/类型/coverage 已建模；参考 `~/src.svg/penrose` @ `d46d92b7b`；无 TextFrontend/adapter/optimizer 桥。
  - 缺口：Penrose `domain/substance/style` trio → `penrose.*` Module（保留程序文本/selector/optimization/variation），并提供 shape/label/optimize → DiagramIR/DrawIR lowering 的适配层（可选外部 Penrose optimizer 或已有 IR 结果导入；不要求复刻完整 OCaml/TS solver）。
  - 验收：至少 3 个参考示例（set theory/Euler、graph/edgeworth 类）解析为验证通过 `penrose.*` IR；形状/标签/约束投影到 DiagramIR/DrawIR 并渲染 SVG；确定性/错误测试；参考版本与许可证记录。

- **G-T2I-08 PaperDraw 参考与前端/IR 桥**
  - 现状：`paperdraw.*` dialect/类型/coverage 已建模；参考 `~/src.svg/PaperDraw` @ `5de7daa`；无 adapter。
  - 缺口：PaperDraw plan/figure/table/artist/proofread/install 的 `TextFrontend`/桥接（JSON/YAML/规划文件格式按参考实现定）；figure/table 规划 → DiagramIR/DrawIR（复用表格/渲染能力）；保留 paperdraw kinds/provenance。
  - 验收：至少 plan/first-figure/experiment/table 4 类夹具导入验证通过的 `paperdraw.*` Module；table/figure lowering → DrawIR/SVG；错误/确定性测试；与参考规格映射文档。

- **G-T2I-09 TextUSM 前端（缩进文本）**
  - 现状：`~/src.diagram-port/textusm` 仅作交互/语法参考（Elm/TS/Go，非 Rust）；本仓无缩进文本前端。
  - 缺口：实现 TextUSM 风格缩进文本 `TextFrontend`（id=`textusm`）；优先覆盖 User Story Map/Mind Map/Sequence/Table/ER Diagram/Kanban 等至少 6 类图型 → DiagramIR；输出验证 Module；未知图型/缩进错误结构化报错。
  - 验收：至少 6 类样例端到端 IR→SVG；错误 span/确定性/roundtrip 测试；限制（其余图型 unsupported 清单）文档化。

### 2.4 文档/验收（M6）

- **G-T2I-12 文档、参考登记与最终验收**
  - 现状：`docs/TEXT2IR.md`/`ARCHITECTURE-IR.md`/`IR-COVERAGE.md`/`NOTE.md`/`LAYOUT-ALGORITHM-INDEX.md` 已更新到本轮启动状态；旧版 PLAN/GOAL 已由本文件覆盖。
  - 缺口/验收：每完成一个缺口更新对应 docs、schema hash、测试/夹具清单；`GOAL.md` 成功标准逐项有 transcript 证据；最终全量回归 + 门禁 + CI 绿色 + 推送。

## 3. 工作计划与优先级

### P0（M1，先做）：共享 IR 主链 + DOT 自身进入流程
1. 实现 pipeline 执行/适配骨架与 Graph↔DiagramIR / Layout↔LayoutIR / DrawIR↔rich 映射（G-T2I-03 部分）。
2. 实现 `DotFrontend` 注册与 DOT→Drawing IR 投影（G-T2I-01）。
3. 建立 DOT Text→IR→Layout→DrawIR→SVG 主路径与 parity 对比测试（G-T2I-02）；保持默认 Graphviz 基线。

### P1（M2）：共享渲染/wasm/门禁
1. DrawIR→SVG 统一渲染器与 parity/unified 模式（G-T2I-10）。
2. fence/wasm `render(frontend, source, options)` 与别名路由。
3. 修复 CI 环境用例门禁/基线并纳入新测试（G-T2I-11）。

### P2（M3）：Mermaid + PlantUML
按 G-T2I-04/05 优先图型→全图型编码覆盖；先用适配桥接与共享后端，补夹具/对比。

### P3（M4）：D2
按 G-T2I-06 接入 D2 语法前端→Drawing IR→共享布局（profile=d2）；使用已有 TALA/ELK/dagre/d2 布局算法。

### P4（M5）：Penrose / PaperDraw / TextUSM
按 G-T2I-07/08/09 依次完成 IR 适配/夹具/共享 SVG；不要求复刻全部外部进程，优先结构化 IR 与共享渲染。

### P5（M6）：收敛与验收
实施 G-T2I-12；逐项关闭 G-T2I 清单、同步文档、跑全量门禁/CI、更新 PLAN 状态并推送。

## 4. 每阶段必须通过的验证命令

```bash
cargo fmt -p drawing-ir -- --check
cargo fmt -p graphviz-rs --check
cargo test -q -p drawing-ir
cargo test -q -p graphviz-rs                    # 默认 full 基线
cargo test -q -p graphviz-rs --features <全部 opt-in layout features>
cargo clippy -q -p graphviz-rs --all-targets -- -D warnings
cargo clippy -q -p graphviz-rs --features <全部 opt-in layout features> --all-targets -- -D warnings
cargo clippy -q -p drawing-ir -p drawing-ir-tblgen --all-targets -- -D warnings
bash judge/gates/ir-schema.sh
bash judge/gates/feature-matrix.sh
bash judge/gates/layout-oracle.sh
bash judge/gates/perf-baseline.sh
# 以及本轮新增的 text2ir/pipeline/DrawIR 门禁
```

并在每轮结束时检查最新提交的 GitHub Actions `ci.yml` 状态（目标：全部 success；若仍失败须记录 job/日志/原因与修复计划）。
