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
