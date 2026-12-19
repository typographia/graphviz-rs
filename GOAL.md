# GOAL（统一 Text → IR → SVG 绘图后端）

## 目标

把 graphviz-rs 建成绘图界的 **LLVM 式统一后端**：所有文本绘图方案（先是从当前 Graphviz DOT 兼容路径本身开始，再到 D2、Mermaid、PlantUML、Penrose、PaperDraw、TextUSM 等）都统一走 **Text → Drawing IR（可验证）→ Layout IR → DrawIR/SceneIR → SVG** 的主流程。

关键点：**Graphviz / DOT 本身也必须遵从 Text → IR → SVG 流程**——不是保留一条绕过 IR 的 Graph/rich 旁路，而是把 DOT 解析、布局、渲染都接入共享 Drawing IR 与流水线；同时默认 Graphviz 16.1.3 的字节/像素兼容基线保持不变。

多个不同绘图工具包共享同一套 IR、布局引擎（37 个已注册算法与 `profile=graphviz|d2`）和渲染后端；前端只需实现自己的 `TextFrontend`，不再各自重复布局/渲染基础设施。

## 范围

- **统一 text2ir 契约**：`crates/drawing-ir/src/frontend.rs` 的 `TextFrontend` / `FrontendRegistry` / `FrontendOptions` / `FrontendError`（含 span）/ `text_to_ir`；注册表完成 alias 归一化、原子注册、`verify_module` fail-closed。
- **DOT 自身进入主流程**：实现 `dot` TextFrontend（别名 `graphviz`/`gv`），DOT 文本解析为验证通过的 Drawing IR；桥接现有 cgraph/布局引擎/rich SVG 渲染器；默认 DOT→SVG 走同一 pipeline，同时保持 Graphviz 16.1.3 字节/像素基线。
- **共享流水线**：`pipeline.document / normalize / lower / layout / layerize / materialize / render` 的可执行驱动；DiagramIR ↔ cgraph Graph、LayoutIR ↔ 布局结果、DrawIR/SceneIR ↔ rich/SVG 适配；能力协商、诊断、确定性、错误 fail-closed。
- **共享布局后端**：布局只经 Drawing IR / 算法注册表消费，覆盖既有 Graphviz 10 引擎与 27 个扩展算法（37 个注册算法、`profile=graphviz|d2`），不破坏默认 `full` 特性列表与基线。
- **共享渲染后端**：DrawIR/SceneIR → SVG 统一渲染路径与主题/parity 模式，wasm 与 Markdown fence 入口 `render(frontend, source, options)`（返回 `{svg, error}`），同时兼容现有 `dot` CLI / library API。
- **外部前端/参考范围**：Mermaid、PlantUML、D2、Penrose（`~/src.svg/penrose` @ `d46d92b7b`）、PaperDraw（`~/src.svg/PaperDraw` @ `5de7daa`）、TextUSM（`~/src.diagram-port/textusm`）纳入参考范围与适配路线；其余见 `~/src.diagram-port`（mermaid-rs-renderer/pele/ondine/mermaid-little、plantuml-rs/plantuml-little、d2-rs/d2-little、graphviz-anywhere）。
- **LLVM 参考与自动解析器生成**：以 LLVM/MLIR 的 TableGen→IR/verifier/option/codegen 与声明式语法工具链为架构参考（github.com/llvm/llvm-project）；识别并落地可自动生成解析器的机会，复用自有项目 `dendro-peg`（github.com/dendrodb/dendro-peg，`~/src.db/dendro-db/dendro-peg` @ `494a8bb`，Apache-2.0）：PEG grammar IR/loader/overlay、Rust/C++ codegen、纯 Rust 运行时、packrat parse tree、确定性 `regen --check`；能用声明式文法生成的前端 parser 不手写，手写只保留语义作用域/属性回填/跨节点解析等生成器难以覆盖的部分。
- **质量与门禁**：schema/Allium、default/all-feature tests、clippy/fmt、feature-matrix、layout-oracle、perf-baseline、以及 CI 全绿。

## 非目标（当前不做）

- 不重写闭源/商业实现；不搬运不兼容许可证代码；不引入运行时外部服务/网络依赖。
- ~~不要求各外部前端与参考实现像素级逐字节一致~~（已被 2026-12-19 追加目标覆盖：PlantUML / Mermaid / D2 必须解析 100% 通过且输出与对应参考实现像素级一致，Penrose 与 PaperDraw 除外；禁止 adhoc fixture 特判）。
- 不做交互式 GUI 动画编辑器；只提供确定性 SVG/IR/wasm 入口（PPTX/DrawingML 保留扩展边界，不作为本轮主验收）。
- 不破坏默认 Graphviz 输出、不把 opt-in 布局/前端能力泄漏进默认 `full` 特性列表。
- 不做与绘图语义无关的业务逻辑。

## 成功标准（可度量）

1. **DOT 全流程（核心）**
   - `dot` TextFrontend 已注册（id `dot`，别名 `graphviz`/`gv`），任意受支持 DOT 输入经 `TextFrontend::parse` 产出通过 `verify_module` 的 Drawing IR（含 pipeline/provenance）。
   - 新增 IR pipeline 执行路径：DOT → Drawing IR → Layout IR → DrawIR/SceneIR → SVG；默认 `dot` 输出/SVG 经该主流程或在修复期间以 parity 适配层等价，最终默认路径不绕过 IR。
   - 现有 Graphviz 16.1.3 基线语料与 `self_loop_snapshots`、SVG/默认测试保持字节/像素基线，无回归。
2. **通用 text2ir 机制**
   - `crates/drawing-ir/src/frontend.rs` 契约完善：注册/解析/别名/重复冲突/错误 span/options 透传/verify fail-closed 全部有回归测试。
   - 新前端只需实现 `TextFrontend` 并注册即可接入共享后端；前端实现纯函数、确定性、无 panic、错误为值。
3. **共享流水线与布局/渲染**
   - `pipeline.normalize/lower/layout/layerize/materialize/render` 存在可执行 API 与测试；`layout.graph` 只引用算法注册表，37 个算法与 `profile` 能力协商继续通过；不支持能力返回类型化 Aborted/Unsupported。
   - DrawIR/SceneIR → SVG 渲染路径可被多个前端复用；parity 模式保持 Graphviz 输出不变；统一主题/SVG 快照可验证。
   - Markdown fence / wasm facade `render(frontend, source, options) -> {svg, error}` 可调用至少 DOT + 已接入外部前端；错误带结构化信息；wasm size/perf 基线门禁通过。
4. **外部前端落地（按 PLAN 优先级）**
   - Mermaid、PlantUML、D2、Penrose、PaperDraw、TextUSM 各有 `TextFrontend`/适配层与夹具/测试；每个前端至少有 PLAN 规定数量的代表性图型产出验证通过的 IR 并渲染 SVG；共用的图/表格/序列/容器等经共享后端；源语义差异与未支持语法显式报错。
5. **自动化 parser/IR 生成（LLVM 式）**
   - 形成解析器生成机会矩阵（哪些前端文法/词法/表达式/属性列表可由 `dendro-peg` PEG 文法生成，哪些必须手写语义层），记录在 PLAN/`docs/TEXT2IR.md`。
   - 以 `dendro-peg`（或从其中抽取/泛化的共享 crate）接入至少 DOT 的声明式文法/生成 parser 试点，并延续到后续前端的可行部分；生成产物提交入库且 `regen --check` 字节一致；生成 parser 通过合法性/错误定位/确定性/与基线语义一致测试。
   - IR/op/option/verifier/枚举/schema 持续由 TableGen 生成（`drawing-ir-tblgen --check`），TableGen/生成器脚本不放宽 verifier fail-closed。
6. **工程质量与 CI**
   - `cargo fmt`/`cargo clippy`（默认与相关全部 feature，`--all-targets -D warnings`）通过；`cargo test -p graphviz-rs` 默认与全部 opt-in 特性 0 failed；`cargo test -p drawing-ir` 全绿。
   - `judge/gates/ir-schema.sh`、`feature-matrix.sh`、`layout-oracle.sh`、`perf-baseline.sh` 通过；新增 text2ir/conformance 门禁通过。
   - 最新提交的 GitHub Actions CI（`ci.yml`）全绿——修复当前 `cross_validate` 因缺少 reference build/goldens 导致的既有 CI 失败（通过生成/固化基线或按环境显式门控，不掩盖真实基线测试）。
   - 工作区干净、提交已推送；`PLAN.md` 的每个 G-T2I-* 标注关闭证据（commit/测试名/指标）；相关 docs 与 schema hash 同步。

## 约束

- **Graphviz 基线优先**：默认 Graphviz 16.1.3 行为/字节/像素不变；opt-in 特性（布局与前端）不进入默认 `full` 引擎列表。
- **IR 为唯一边界**：前端只产出 Drawing IR；布局只消费/产出 IR（经算法注册表）；渲染只消费 DrawIR/SceneIR；禁止继续新增绕过 IR 的 Graph→SVG 旁路。
- **确定性/安全**：无时间/线程/系统随机依赖；种子显式；几何有限；verifier fail-closed；错误为值无 panic；不引入外部运行时依赖。
- **修改同步**：改动 TableGen defs 后重新生成 `schema_gen.rs` 且 `--check` 通过；更新 `docs/TEXT2IR.md`、`docs/ARCHITECTURE-IR.md`、`docs/IR-COVERAGE.md`、`docs/LAYOUT-ALGORITHM-INDEX.md`、`docs/PLAN-TALA-OPTIMIZERS.md`、`PLAN.md`、`GOAL.md` 中受影响内容。
- **提交规则**：小步提交并推送；每次提交前 fmt、相关测试、clippy、schema gate；不得修改 `tools/rust-perf-lint` 等未授权子模块内容；worktree/子 agent 改动合并后由 lead 复核全量测试。
- **参考位置固定**：Graphviz 16.1.3、d2 `3c8f51c`、elkjs 0.12.0、dagre 3.1.1、Penrose `d46d92b7b`、PaperDraw `5de7daa`、LLVM/MLIR（github.com/llvm/llvm-project，TableGen/MLIR ODS 参考）、dendro-peg（`~/src.db/dendro-db/dendro-peg` @ `494a8bb`，github.com/dendrodb/dendro-peg，Apache-2.0，自有项目可直接复用）、`~/src.diagram-port` 家族；新增参考须记录版本/commit/许可证。
- **生成优先/确定性**：可声明式生成的部分优先用 TableGen 或 `dendro-peg` 生成（parser/IR/verifier/枚举/分派），生成器输入与产物均提交且 `--check`/`regen --check` 字节一致；运行时不得读取 grammar 文件；生成代码遵循与手写相同的安全/错误/determinism 约束。

## 里程碑（对应 PLAN.md 工作包）

- **M0 基线**：现有 37 算法/16 opt-in 特性/TALA+ELK+dagre+d2 布局与 oracle 已交付；`TextFrontend`/`FrontendRegistry` 契约初版与参考范围（Penrose/PaperDraw）已落地。
- **M1 已达成（a3bf4b8、cefc85c、b8ee776、e9fd6e8）**：DotFrontend/Graph↔IR、pipeline/layout_bridge、原生默认 SVG 路径经 verified IR 投影/reconstruct parity（CLI/Job/library、10 引擎、字节一致，wasm 同路径（预算已放宽到 3.5MB））；G-T2I-01/02/03 关闭。
- **M2 已达成（408542d、80e0480、21fd988、b0414de）**：DrawIR→SVG 渲染器、ir_pipeline DrawIr backend、统一 text2ir facade/fence 与 wasm render_text JSON、6 前端的 facade 注册/路由与共享 SVG smoke 落地；wasm 默认也使用完整 IR pipeline（预算放宽 3.5MB）且 web 转发 6 个 opt-in text feature；G-T2I-10/11 关闭（CI 见 run 50347511818 等）。
- **M3 已达成（5141f08、089ed9e、3fe9a03）**：Mermaid 23 图型（header 由 dendro-peg 生成 parser 驱动）与 PlantUML 29 图型 TextFrontend 落地；G-T2I-04/05/13（含 Mermaid 外部生成 grammar pilot）关闭。
- **M4 已达成（8eac1d5、a3614e8）**：D2 TextFrontend（`text-d2`）解析 flow/container/sequence/sql_table/ports 等为验证 IR，并经 profile=d2/共享布局/rich SVG 端到端（16 tests）；G-T2I-06 关闭。
- **M5 已达成（d780924、8e60cfd、6344ef0）**：Penrose（10 tests）、PaperDraw（9 tests）、TextUSM（11 tests）opt-in TextFrontend + verified IR + DrawIR/SVG smoke 落地；G-T2I-07/08/09 关闭。
- **M6 已达成**：文档/测试/性能/wasm/CI 全绿、全部 G-T2I-01..13 关闭、文档同步；最终验证记录见 PLAN.md 与最新提交 Actions run。
- **M7 已达成（d2c960b、a53323d、3fe9a03）**：LLVM/TableGen 参考对齐与 `dendro-peg` 集成决策、机会矩阵、DOT+Mermaid 生成语法表/parser 试点与 `--check` 门禁落地（G-T2I-13 关闭）。

## 完成定义（每个 G-T2I 缺口关闭）

- 对应前端/流水线/渲染代码落地，opt-in/feature 边界正确，默认基线无回归。
- 新增或扩展针对性测试 + 夹具/快照/差分验证；既有测试与门禁全绿。
- `PLAN.md` 中该 G-T2I 项标注关闭（附 commit、测试名、指标/基线数据）；`docs/*` 与 schema hash 同步。
- clippy（默认与 all-feature）、fmt、drawing-ir、graphviz 全量（默认与全部 opt-in）、ir-schema、layout-oracle、perf-baseline、feature-matrix 通过；最新提交 CI 可见并确认结果。


## 追加目标（2026-12-19）

用户指定的一致性验收（Penrose、PaperDraw 除外）：

1. **解析 100% 通过**：PlantUML / Mermaid / D2 对上游参考仓库夹具语料零失败、零 panic。
2. **输出图片像素级一致**：同一输入经各自渲染路径输出 PNG 与参考实现逐像素相同（统一 resvg 光栅化口径）。
3. **禁止 adhoc**：禁止逐夹具特判、禁止硬编码期望输出/尺寸/路径；语法覆盖必须是通用文法/构造支持，验证必须走可复现的 conformance harness。

当前状态（见 docs/CONFORMANCE.md）：第 1 项目前达成（PlantUML 286/286、Mermaid 1637/1637、D2 363/363）；第 2 项已建立像素级基线门禁，当前 0% 匹配，渲染/layout/theme 对齐为下一里程碑。
