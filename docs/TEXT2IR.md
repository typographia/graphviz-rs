# 通用 text2ir 机制（Text → Drawing IR → 共享后端）

> 状态：机制与参考范围落地（2026-12-18）。目标：多种 text2graph / 绘图工具包的
> 文本语法各自实现 `TextFrontend`，统一产出经验证的 Drawing IR；布局引擎与渲染后端
> 只消费 IR，不依赖具体语法。graphviz-rs 作为共享布局/渲染后端，类比 LLVM：
> 前端 → 统一 IR → verifier → 优化/布局 passes → 目标后端（SVG / DOT / PPTX / wasm）。

## 1. 参考范围（含新增）

| 参考 | 本机路径 | 上游 / 版本 | 定位 |
|---|---|---|---|
| Penrose | `~/src.svg/penrose` | github.com/penrose/penrose @ `d46d92b7b` | TypeScript/Node monorepo（core/roger/edgeworth/solids/bloom…）：Domain/Substance/Style 三段 DSL + 数值能量优化与渲染；无 Graphviz 式布局引擎；对应 Drawing IR `penrose.*` dialect |
| PaperDraw | `~/src.svg/PaperDraw` | git@github.com:xzx34/PaperDraw.git @ `5de7daa` | Python agent harness：论文 Figure 1 / experiment figures & tables / appendix 的规划、绘制、校订与 LaTeX 安装；kinds=`first-figure/experiment/table/appendix`；无布局引擎；对应 `paperdraw.*` dialect |
| diagram-port 家族 | `~/src.diagram-port/` | 见该目录 README | Mermaid（mmdr/pele/ondine/mermaid-little）、PlantUML（plantuml-rs/plantuml-little）、D2（d2-rs/d2-little）、graphviz-anywhere、TextUSM 等现有前端/引擎 |
| LLVM / MLIR | github.com/llvm/llvm-project | TableGen → IR/op/option/verifier/枚举/codegen 与声明式语法工具链；`drawing-ir-tblgen` 已使用 `llvm-tblgen` 生成 schema | 自动生成 parser/IR 的架构与 TableGen 参考 |
| dendro-peg | `~/src.db/dendro-db/dendro-peg` | github.com/dendrodb/dendro-peg @ `494a8bb`（自有项目，Apache-2.0） | PEG grammar IR/loader/overlay/profile → Rust/C++ codegen → 纯 Rust runtime（tokenizer/matcher/packrat parse tree/offset 错误）；`regen.sh --check` 字节复现 |

Penrose/PaperDraw 的 Drawing IR dialect 定义见 `crates/drawing-ir/defs/penrose.td`、
`paperdraw.td`，覆盖测试见 `docs/IR-COVERAGE.md` §10。

## 2. 前端契约（已实现）

代码：`crates/drawing-ir/src/frontend.rs`（零外部依赖，随 `drawing-ir` 导出）。

```rust
pub trait TextFrontend {
    fn id(&self) -> &'static str;                         // 规范名，如 "dot"/"mermaid"/"d2"/"penrose"
    fn aliases(&self) -> &'static [&'static str] { &[] }  // fence/拼写别名
    fn dialect(&self) -> &'static str;                    // "diagram" | "penrose" | "paperdraw" | "pipeline" ...
    fn parse(&self, source: &str, options: &FrontendOptions) -> Result<Module, FrontendError>;
}

pub struct FrontendRegistry { /* atomic register / resolve / parse */ }
pub fn text_to_ir(reg: &FrontendRegistry, name: &str, source: &str) -> Result<Module, FrontendError>;
```

约束：

1. **纯函数**：frontend 不读文件/环境/网络，不持有全局可变状态；同一 source + options 输出同一 IR。
2. **错误为值**：语法错误返回 `FrontendError { frontend, message, span }`，禁止 panic；
   `Span{file,line,column}` 保留行列定位（后续 fence 层可直接映射到 Markdown 行号）。
3. **确定性/严格选项**：`FrontendOptions { deterministic, strict }` 默认均 `true`，
   由 registry 透传给 frontend；不支持构造必须 fail-closed 返回错误。
4. **注册表原子性**：id 与 aliases 经 `trim + ASCII lowercase` 归一化；重复/空名字
   注册失败且不留下半注册状态；未知 frontend 错误列出可用 canonical ids。
5. **验证门禁**：`FrontendRegistry::parse` / `text_to_ir` 在返回前执行
   `verify_module`（TableGen schema 逐 op/attr/枚举/端口/键 schema 校验），
   前端产出但未通过 verifier 的 IR 不会流出。

## 3. 分层与共享后端

```
text 前端（TextFrontend）──► Module（Drawing IR：diagram.* / penrose.* / paperdraw.* / pipeline.*）
                                        │ verify_module（fail-closed）
                                        ▼
                          pipeline.normalize → lower → DiagramIR（语义图）
                                        │
                          layout 算法注册表（37 个算法 / profile=graphviz|d2）
                                        ▼
                                LayoutIR（几何）
                                        │
                               layerize / materialize
                                        ▼
                          DrawIR / SceneIR → SVG / DOT / PPTX / wasm
```

- 前端可先产出自身 dialect（如 `penrose.*` / `paperdraw.*`），通过 `pipeline` dialect 的
  `normalize/lower` 阶段（`LoweringRuleAttr{name,source,target}`）归一到共享 `diagram.*`；
  纯图类前端可直接产出 `diagram.*`。非图内容（sequence/activity/ER/Penrose 程序/表格）
  用 `DiagramKind` + extension payload 承载，不压扁成普通 node/edge。
- 布局与渲染零语法知识：`layout.graph` / `pipeline.layout` 只引用算法注册表与
  `layout_options`；渲染后端只消费 DrawIR/rich primitives（含类型化发布通道：
  锚点百分比/固定、opacity/visible、图标/表格/容器样式）。
- 前端与后端通过 capability/profile 协商：共享算法用 `profile=graphviz|d2` 选择语义，
  目标引擎未编译/无对应实现时返回带 feature/引擎名的 Aborted，不静默降级。

## 4. 现有前端/引擎与接入状态

| 语法 / fence | 解析与 IR | 共享布局/渲染后端 | 状态 |
|---|---|---|---|
| `dot` / `graphviz` | graphviz-rs 原生 parser/renderer（字节兼容 16.1.3） | graphviz-rs 原生 | 端到端；后续可包一层 `dot` TextFrontend 产出 `diagram.*`/`pipeline` |
| `d2` | `src.diagram-port/d2-rs` / `d2-little` | 布局算法已实现（TALA/ELK/dagre/grid/near/sequence2/d2ports），gap 见 PLAN/oracle | 前端不在本仓；可经 TextFrontend 接入 |
| `mermaid` | `mermaid-rs-renderer` / `pele` / `ondine` / `mermaid-little` | 尚无统一接入 | 仅 Drawing IR 文档种类/23 图型可编码覆盖 |
| `plantuml` / `puml` | `plantuml-rs` / `plantuml-little` | 尚无统一接入 | 仅 Drawing IR 文档种类/29 图型可编码覆盖 |
| Penrose | Penrose core（Domain/Substance/Style + optimizer） | optimizer 独立；图/形状可经 `penrose.*` → `diagram.*` 共享渲染 | 参考范围 + IR dialect 已建模（`penrose.td`） |
| PaperDraw | PaperDraw harness（plan/figure/table/artist…） | 规划/表格/图表输出可经 `paperdraw.*` → `diagram.*`/DrawIR | 参考范围 + IR dialect 已建模（`paperdraw.td`） |
| TextUSM | 缩进文本编辑器（Elm/TS/Go，非 Rust） | 可产出 Mermaid/Markdown 或自身 SVG | 仅交互/语法参考，不纳入 Rust 前端 |

## 5. 落地顺序

1. **DOT 适配层**：把现有 DOT parser 的语义结果投影为 `diagram.*`（保留 Graphviz 字节兼容
   默认路径），作为第一个注册的 `TextFrontend` 参考实现；
2. **Mermaid / PlantUML / D2 适配器**：各自在 `src.diagram-port` 内实现 `TextFrontend`，
   通过 `pipeline.lower` 归一到 `diagram.*`，共享 graphviz-rs 布局与 SVG 后端；
3. **Penrose / PaperDraw**：Penrose 输出形状/约束经 `penrose.shape/label/optimize` 转
   DrawIR；PaperDraw 的 figure/table 规划与表格输出经 `paperdraw.*` 转 DrawIR（后续由
   共享渲染器输出 SVG/PPTX）；
4. **统一入口**：Markdown fence 路由 + wasm `render(frontend, source, options)` 返回
   `{svg, error}`；共享 fixture/契约测试（`layout-core` contract + `tools/layout-oracle`）。

## 6. 测试

- `crates/drawing-ir/tests/frontend.rs`：别名/大小写解析、模块解析并验证、
  带 span 错误传播、非法 IR fail-closed、options 透传、未知 frontend 列表、原子重复/空名字注册。
- `cargo test -p drawing-ir`、`bash judge/gates/ir-schema.sh`。


## 7. LLVM 参考与自动解析器生成机会（G-T2I-13）

架构参考 LLVM/MLIR：TableGen 生成 IR/op/option/枚举/verifier/schema（现有 `drawing-ir-tblgen`），以及可声明式语法工具链。自有项目 `dendro-peg` 可直接复用（`~/src.db/dendro-db/dendro-peg` @ `494a8bb`）：

- `crates/grammar`：PEG 文法 IR/loader/关键字/overlay/profile 展开；
- `crates/codegen`：`Backend` trait + Rust/C++ backend，固定 profile 生成确定产物与 `--check`；
- `crates/runtime`：纯 std、`#![forbid(unsafe_code)]` tokenizer/matcher/packrat PEG 引擎/parse tree/错误 byte offset；
- `crates/parser`：生成的 Rust parser 示例与 `peg-cli-rust`。

基本原则：**能声明式生成的前端 parser 不手写**；手写仅保留语义作用域/端口/属性回填/跨节点解析/HTML- record 等生成器难覆盖边界；生成器仅在开发/构建期运行，生成产物提交且 `--check` 字节一致，运行时不得读取 `.gram` 文件。

| 前端 | 可自动生成机会 | 手写边界/语义层 |
|---|---|---|
| DOT / Graphviz | token/关键字/属性列表/端口/子图/edge/rank 约束/引号与转义/record 字面量 | HTML/record 复杂标签字节语义、Graphviz 历史拼写/defaults 保真、cgraph 错误消息兼容 |
| Mermaid | 图型头/关键字/缩进与块结构、flowchart/class/state/sequence/ER 核心规则、overlay 方言 | 模板字符串/CSS 主题/表达式、部分非图型 payload 与布局属性回填 |
| PlantUML | `@startuml` 外壳、关键字/块、成员/箭头修饰、核心图型规则、overlay | preprocessor/macro/脚本/主题与 29 图型中复杂扩展语义 |
| D2 | 对象/容器/连接/属性/描述/sequence/table 块、词法/缩进与字符串 | D2 语义继承/布局属性/容器解析后的 lowering 与布局 profile |
| Penrose | domain/substance/style 词法/程序块/where 子句语法 | 类型检查/语义求解/optimizer 与数值优化 |
| PaperDraw | 若输入为 JSON/YAML/固定规划格式，schema 驱动解析/结构化导入 | 自由文本/agent 指令语义、图表规划与 proofread 流程 |
| TextUSM | 缩进层级/列表项/图表类型头/表格/序列块 | 图型语义映射与共享渲染 geometry |

落地门禁：机会矩阵与集成决策文档；DOT（及至少 1 个外部前端）的生成 parser 试点与 `regen --check` 字节一致；合法性/错误 span/确定性/Graphviz 基线不回归；TableGen schema `--check` 持续通过。


## 8. 实现进展（持续同步）

- DOT TextFrontend/IR 桥：`graphviz/src/ir_frontend.rs`（a3bf4b8）；DOT IR 主链 `ir_pipeline`（b8ee776）；pipeline/layout_bridge（cefc85c）。
- 统一 facade/fence/wasm：`graphviz/src/text2ir.rs`、`web/src/lib.rs`（80e0480）；wasm 与 native 共用完整 IR pipeline；预算已放宽到 3.5MB，web 转发 6 个 opt-in text feature。
- opt-in 外部前端（feature 默认关、不在 full）：`text-plantuml` 089ed9e、`text-mermaid` 5141f08、`text-d2` 8eac1d5、`text-paperdraw` 8e60cfd、`text-penrose` d780924、`text-textusm` 6344ef0；统一共享 `drawing_ir::render_svg` 做 SVG smoke，完整布局引擎接入按各模块限制记录。
- 自动解析器生成：`docs/PARSER-GENERATION.md`、`tools/parser-gen`（vendored dendro-peg-grammar）、`graphviz/src/dot_syntax.rs`（d2c960b）。
- 默认 DOT 主路径：`render_svg_with_engine` 发布并消费 fixed-column `LayoutStateChunk`（`LayoutView` 行视图），不再经 `render_svg_through_ir` 重建/验证 text/layout module；`AttrList` 经 diagram chunk 借用行读取，native+wasm CLI/Job/library SVG 均保持字节 parity（预算放宽 3.5MB）。
- 统一 facade 接入：`frontends::render_module_svg`/`text2ir` 按 cfg 注册并路由全部 6 个编译入前端（21fd988、b0414de）；Mermaid header 由 `tools/parser-gen` 生成 parser 驱动（3fe9a03），机会矩阵与 DOT/Mermaid 试点见 `docs/PARSER-GENERATION.md`。
- 门禁：默认 90 suites/604 passed/0 failed、all-feature 测试、clippy/fmt、ir-schema/feature-matrix/parser-generation/layout-oracle/perf-baseline 全绿；CI 修复见 PLAN G-T2I-11。
- 方言语义对齐：`docs/DIALECT-IR-ALIGNMENT.md` 汇总 PlantUML/Mermaid/D2/TextUSM/DOT/Penrose/PaperDraw 的具体特性共享矩阵；`crates/drawing-ir/src/semantics.rs` 提供 `class_members`/`entity_fields`/`sequence_model`/`relation_info`/`chart_info`/`table_info`/`label_format` 只读共享语义视图，7 个 drawing-ir 测试 + 6 个真实前端跨方言集成测试。
