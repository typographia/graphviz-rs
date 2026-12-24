# GOAL（统一 Text → IR → SVG 绘图后端）

## 目标

把 graphviz-rs 建成绘图界的 **LLVM 式统一后端**：所有文本绘图方案（先是从当前 Graphviz DOT 兼容路径本身开始，再到 D2、Mermaid、PlantUML、Penrose、PaperDraw、TextUSM 等）都统一走 **Text → Drawing IR（可验证）→ Layout IR → DrawIR/SceneIR → SVG** 的主流程。

关键点：**Graphviz / DOT 本身也必须遵从 Text → IR → SVG 流程**——不是保留一条绕过 IR 的 Graph/rich 旁路，而是把 DOT 解析、布局、渲染都接入共享 Drawing IR 与流水线；同时默认 Graphviz 16.1.3 的字节/像素兼容基线保持不变。

多个不同绘图工具包共享同一套 IR、布局引擎（37 个已注册算法与 `profile=graphviz|d2`）和渲染后端；前端只需实现自己的 `TextFrontend`，不再各自重复布局/渲染基础设施。

## 当前焦点与阅读顺序（2026-12-19 IR 架构评审后）

- **活动目标**：① 追加目标中的 PlantUML / Mermaid / D2 像素级一致；② 架构强化目标（见文末）：让 Drawing IR 成为工作存储、复用同类操作、支持增量计算。两者由同一条主链交付，② 是 ① 的前置。
- **任务入口**：`ARCH-TODO.md`（架构级任务 `A-xx`，含评审证据）→ `TODO.md`（编号任务 `T-xxx`，按 `A-xx` 分节）→ `PLAN.md`（依赖波次、各任务步骤与注意事项、验证命令）。
- **Agent 工作方式**：读本节与「架构强化目标」→ 领取 `TODO.md` 中未勾选、依赖已满足的最小任务 → 按 `PLAN.md` 对应节执行 → 提交前跑该节验证命令 → 勾选并附 commit 与指标。
- **已知硬伤（评审实测）**：默认 `dot -Tsvg` 自 `e9fd6e8` 起在每个边界做 Graph→IR→Graph 全量往返，IR 往返占 SVG 阶段 83–97%、端到端慢 1.5–6.8x，现有门禁不度量 CPU 时间。处置（D-01 已决策：所有路径均不绕过 IR）：不绕开 IR，而是把 IR 做成 arena 原生、线格式就绪的存储（I9/I10、`ARCH-TODO.md` A-00/A-01），第一刀是纵向切片 T-003。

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
- **M8+（进行中，2026-12-19 起；首批波次 0 + 波次 2 切片已交付）**：IR 架构强化，对应 `PLAN.md §0.2` 的波次 0–5（`A-00`…`A-14`），已完成：T-001 cpu-perf、T-002 去重、T-010 chunk 内核、T-011 StorageModule、T-012 结构哈希、T-016 容器、T-017 append 修订、T-020 闭合 id、T-022 verifier 优化、T-024 op interface、T-025 消费者迁移、T-050 LayoutProblem、T-051 LayoutAlgorithm 契约、T-070 PassManager、T-071 pipeline 退出默认路径、T-072 lowering 规则、T-073 ir-opt、T-074a dot 布局级调度表、T-074b D2 lowering 局部调度表、T-042 layout 词表合并、T-050/T-051 LayoutProblem/LayoutAlgorithm、T-061 phase 复用评估、T-074c component 调度、T-013 layout chunk 发布、T-014 parsed-graph→storage 边界、T-021 storage accessor（复用 OpInfo.attrs，无重复表）/typed 单多记录 accessor/Dense 数组、T-023 canonical printer 生成表 dispatch/checked parser/生成列 verifier、T-043 metadata.pptx 迁移、T-041 ScopeSymbols 身份分析、T-142 plain 节点/边确定性并行、16K/32K/64K 分页容器（代码页/资源页分表，默认 16K 匹配 Apple Silicon VM 页）、T-083 facade 表驱动、T-090 编辑器索引、T-091 结构 diff、T-092 chunk 缓存失效、T-093/T-094/T-097/T-098 增量会话与 continuity、T-095 delta、T-096 tween、T-100~T-103 TextMetrics/memo、T-110/T-111/T-112 渲染、T-113 路径断言、T-120 IR 开销门禁、T-133 conformance ratchet、T-140/T-141/T-143 并行框架（见 `TODO.md` 与 commits）。默认路径 cpu-perf 15433.789 → 8067.168 ms（-47.7%）；IR 相关时间 31.9%→~9%（8.9–9.1%）、分配 2.685x→1.353x（layout chunk 取代 layout module + 去除第二次整图重建）；conformance 解析保持 286/286、1637/1637、363/363。剩余主链：T-003/T-013/T-014 存储 façade、T-021/T-023 生成式存储/verifier/printer、T-030~T-034、T-040~T-044、T-052/T-053/T-054、T-060~T-065、T-074(b)(c)、T-080~T-084、T-121、T-130~T-132、T-142。完成定义见 SC-A1…SC-A13。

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

## 架构强化目标（2026-12-19 评审后新增）

目标：把 Drawing IR 从"边界上的序列化格式"变成"进程内唯一的工作存储"，在此之上复用同类操作并支持增量计算。沿用 MLIR 的架构思路（ODS 生成、op 作为工作表示、pass 管理器与分析保持、dialect conversion、op interface），不引入 MLIR/LLVM 运行时依赖（保持零依赖、wasm 可构建）。任务与证据见 `ARCH-TODO.md`。

### 架构原则（不变量 I1–I12）

- **I1 IR 是存储，不是格式。** 进程内各阶段读写同一个 IR 实例；canonical text 与 bitcode 只在工具、跨语言、落盘边界按需发生。默认路径全量 Graph↔IR 转换次数为 0。
- **I2 `.td` 是唯一真相源，并且生成代码。** op 种类、属性键、类型、枚举是闭合的 interned id；typed storage/accessor/verifier/printer 由 `ir-tblgen` 生成；手写只保留 `.td` 表达不了的部分。
- **I3 权威数据在一等字段里。** 引擎私有状态、方言私有 key 不得以开放字典或 metadata blob 的形式穿过 IR；typed 字段是派生 accessor，不是重复副本。
- **I4 程序用 op，数据用稠密表。** 元素身份、层次、语义是 op；逐元素数值几何是稠密类型数组。布局引擎读 SoA，不读逐元素字典。
- **I5 复用由 gate 证明。** 同类算法只在"仅参数不同"时共享实现，否则共享基础设施；每个被共享的 phase 由使用它的每个引擎自己的字节/黄金 gate 证明。禁止用 `if profile == …` 把多份实现揉成一份。
- **I6 增量是唯一的模式：只追加 + 阈值重生成。** 没有"默认模式"与"增量模式"之分，只有一条增量路径（D-07、D-08）：会话从空基准开始，每次修订追加 chunk、不改已有 chunk，未变的 chunk 在修订之间直接共享；累计追加量达到阈值后整体重生成一次。增量状态按会话界定，确定性按修订序列定义。缓存与失效的结果与重算逐位相同；每次整体重生成后的输出与从头计算一致。
- **I7 verify 只在信任边界。** 解析后、反序列化后、外部输入后全量校验；进程内阶段之间依赖类型系统与生成代码保证；debug 构建可开逐阶段校验。
- **I8 确定性优先于并行。** interned id 的数值不得影响输出顺序、哈希、相等判断；浮点不做重结合；只有顺序无关的阶段允许确定性数据并行。
- **I9 所有路径经 IR，且 IR 不是瓶颈。** 全部输出格式、前端、wasm、CLI 工具、库 API 都读写 IR 存储；任何路径上 IR 相关（构建、校验、编码）时间占比 ≤ 5%。IR 慢是表示方式的缺陷——修表示，不绕路。
- **I10 IR 本身就是 chunk：arena 原生、线格式即内存格式、零拷贝读取。** IR 由不可变 chunk 组成，每个 chunk 是一段按线格式存放的同类记录——内存里是什么样，写出去就是什么样。chunk 内存全部来自 pool/arena。读取零拷贝、纯安全：借用字节、按元素解码，不做字节重解释，不用 `unsafe`，不涉及所有权转移，所以 chunk 可以直接从 mmap、`Bytes`、wasm 内存读取（D-06）。写入只发生在构建新 chunk 时。引擎的迭代数值计算在自己的 typed 工作列上进行，在阶段边界从 chunk 读入、向 chunk 写出；除了解析写入 chunk，这是仅有的两次整表数据通过，其余阶段之间只传 chunk 引用。
- **I11 单一 IR，所有 IR 过所有 pass。** 进程内只有一个 module，各前端方言的 op 与 `diagram.*` 同处其中，是同一 block 里的普通 op，引用就是普通 SSA operand；不设"挂载到宿主元素""通用 extension 槽""payload 字典"之类的旁路通道。每个 pass（含 verifier）拿到完整 IR 并遍历全部 op：认识的按 op interface 处理，不认识的原样保留；只有显式需要时才按嵌套作用域锚定（例如逐个 `diagram.page`）。方言差异靠 lowering pass 逐步转写消除。
- **I12 调度表是数据，而且可以嵌套。** 顶层流程、布局算法内部的 phase 序列、前端 lowering 序列、按作用域（page / cluster / 连通分量）重复执行的子流程，都用同一种调度表表示：条目是原子 pass 或子调度表加作用域锚点，嵌套深度不限（stage → 算法 → phase → nano-pass，类比 Chez Scheme 的 nanopass）。调度表不是 IR op，也不写成硬编码的函数调用序列；循环、分支、择优属于 pass 内部逻辑，不进调度表。pass 分两级：IR module 级与布局级（类比 LLVM 的 IR pass 与 MachineFunction 级的寄存器分配 pass）；一个布局算法既可以是一个原子 pass，也可以拆成布局级的子调度表；每拆一步，都要用 gate 证明拆开前后输出逐字节相同（I5）。

### 成功标准（可度量）

- **SC-A1 默认路径开销**：`corpus-perf` TOTAL `ratio_perf` ≤ 0.41（2026-12-16 基线 0.39 × 1.05），由 CPU 时间门禁守护；默认路径 IR 相关时间 ≤ 5%，分配 ≤ 直连路径 1.1x。
- **SC-A2 零转换**：默认 `dot -Tsvg` 进程内全量 Graph↔IR 转换 0 次；每次渲染的 verify 次数等于信任边界数。
- **SC-A3 无 opaque 通道**：`graphviz_layout_state`、`graphviz_attrs_state`、`body.attributes` 与约 93 个方言私有 key 清零；`layout.*` op 的 metadata 不含引擎私有 blob（verifier 强制）。
- **SC-A4 身份**：verifier 拒绝同作用域重复 `id`；编辑器寻址 O(1)。
- **SC-A5 复用**：路由器、组件打包胶水、postproc、前端 lowering、前端 emitter 各 1 份；分层 phase 的每一处共享都有对应引擎的 gate 证据；`algorithms.td` 的 `requires/provides` 参与运行时协商；布局算法每拆成一层 sub / nano-pass，都有"原子 pass ↔ 拆分后调度表"逐字节等价的 gate 证据。
- **SC-A6 增量**：任何修订都只追加 chunk，不改写已有 chunk；1k 节点图单节点属性编辑，编辑 + 失效判定 < 1 ms；无变更时下游 0 重算；累计追加量达到阈值后自动整体重生成，重生成后的输出与从头计算逐位一致；未声明 `continuity` 的引擎在会话内每次修订的输出都与参考逐字节一致；一次性 API 的输出与会话历史无关。
- **SC-A7 共享度量**：所有前端与引擎的标签尺寸经 `TextMetrics`，内容寻址 memo 生效。
- **SC-A8 体积**：wasm release ≤ 3,000,000 B（2026-12-24 上限调整为 3 MB）。
- **SC-A9 像素一致**：以 `docs/CONFORMANCE.md` 的数字为准，只升不降，ratchet 进 CI。
- **SC-A10 基线与门禁**：Graphviz 16.1.3 字节/像素基线全程不变；既有门禁全绿且只增不删；`ARCH-TODO.md` / `TODO.md` 每项关闭附 commit 与指标，docs 与 schema hash 同步。
- **SC-A11 全路径经 IR**：所有输出格式、前端、wasm、CLI 工具都有"读写 IR storage"的断言测试；进程内不存在与 IR 并存的第二份图副本。
- **SC-A12 二进制可用**：chunk 容器格式对 corpus 全量可往返；解码是零拷贝包装 + 建索引，时间只与 chunk 数和符号数有关（wideflat-m 三个 module < 10 ms，目标待首测）；写出的字节 ≤ 现有 bitcode 的 1/3；读取路径无 `unsafe`。
- **SC-A13 数据并行**：开启 `datapar` 后，同一输入在 1 / 2 / 4 线程下的输出逐字节相同（gate）；首批并行点在 ≥4 核上有可测加速；wasm 与未开 feature 时走同一条串行路径。

## 决策记录与待决策

### 已决策

- **D-01（2026-12-19，用户）：所有路径均不绕过 IR。** 要点：① 所有路径均不绕过 IR；② 类似的 IR 表示在编译器领域非常成熟，没有理由成为性能瓶颈；③ 考虑二进制编码、可序列化的形式；④ 尽可能使用 memory pool/arena 的形式，避免数据复制。
  - 含义：实测的往返开销是当前 IR 表示的缺陷，修法是把 IR 做成 arena 原生、线格式就绪的存储（I9、I10；`A-00`、`A-01`），不是绕开 IR。过渡期（纵向切片 T-003 落地前）只做去重（T-002），默认路径仍有 2x 级开销，属已接受的过渡状态。
  - "所有路径"覆盖：全部输出格式、全部前端、wasm、CLI 工具、库 API。
- **D-02（2026-12-19，用户）：`pipeline` 方言尊重 MLIR 的路线——退出 IR，改为 schedule + provenance trace；但局部可以存在 pipeline，用实际的调度表模式表示。**
  - `pipeline.*` 不再是被校验的 IR op（现状是一条没有数据、不驱动执行、每次渲染还要 verify 一遍的阶段链）。
  - 顶层流程与局部流程是同一种东西——**调度表**：有序的 pass 条目列表；每个条目要么是原子 pass（带选项），要么是一个子调度表（局部 pipeline）加作用域锚点。MLIR 的对应物是嵌套的 `OpPassManager`，以及"把一条 pipeline 注册成 pass"。
  - 局部 pipeline 的例子：布局算法内部的 phase 序列（dot = 去环 → rank → 交叉最小化 → 坐标 → 路由）；前端 lowering 的 pass 序列；按 page / cluster / 连通分量各自重复执行的子流程。
  - 布局算法类比 LLVM 的寄存器分配：既可以整体当作一个 pass，也可以展开为一条流水线（phase 序列）。两者在调度表里是同一个条目（`layout(dot{…})`）的两种粒度，由 `algorithms.td` 的声明决定。phase 是布局级的 pass，作用在 `LayoutProblem` / `LayoutState` 上，与 IR module 级的 pass 共用同一个 PassManager、分析保持与 provenance trace。
  - 布局本身也可以拆成多个 sub / nano-pass：不同布局算法是不同的 sub-pass 组合——共用的准备 / 发布，加上算法专属的中段；phase 之下还可以再拆 nano-pass。调度表是深度不限的树，原子 pass 只是尚未拆分的子调度表。
  - provenance trace 记录实际执行的整棵调度树，包括每个局部 pipeline。

- **D-03（2026-12-19，用户指正）：方言专属语义按 MLIR 的方式承载——所有 IR 过所有 pass。** 前端方言的 op 与 `diagram.*` 同处一个 module，是普通 op；不设"扩展 op 挂到宿主元素"或"通用 extension 槽"的特例（见 I11）。原先写的"扩展 op 经 operand 挂到宿主 `diagram.node`"作废。

- **D-04（2026-12-19，用户确认）：增量模式的产出是 delta（移动方案/轨迹）。** 三档：① layout delta——对齐新旧两次布局，输出每个元素的 `moved / resized / rerouted / added / removed` 与前后几何，引擎无关；② tween——在 delta 之上按进度与缓动插值出中间帧并给出进入/退出记录（TALA 已有，提升为共享 pass）；③ 连续性布局——引擎以上一帧几何为输入，存活元素不动、新元素贴着宿主放（TALA 已有；力导向族易加；分层族先实验，不成立则降级为前两档）。按 ① → ② → ③ 推进；引擎在 `algorithms.td` 里声明是否支持第 ③ 档。

- **D-05（2026-12-19，用户同意，并要求考虑数据并行）：不引入 `rayon` 等数据并行依赖；只用 `std::thread::scope` + 确定性归并，feature 门控。** 数据并行作为正式需求列入 `A-14`：只在结果逐位不变的地方并行，并行与串行、与线程数无关地输出相同字节。

- **D-06（2026-12-19，用户）：二进制读取允许零拷贝，且读取不需要 `unsafe`、不涉及所有权。** 解码 = 包装字节 + 建索引；类型化读取是借用字节、按元素安全解码，不做字节重解释。默认同时给 `drawing-ir` 加 `#![forbid(unsafe_code)]` 作为护栏（T-010）。

- **D-07（2026-12-19，用户）：增量模式下 IR 仅追加，达到阈值后整体重新生成。** 含义：修订 = 追加的 chunk，已有 chunk 不改；累计追加量达到阈值后做一次整体重生成（阈值的度量与取值由 T-094 立基线后定）。派生数据（布局结果）同样是 chunk，照此处理：未变部分直接复用，追加部分只算新增元素；整体重生成后的输出与从头计算逐位一致。这一条取代了原先的待决策"增量布局是否必须与从头布局相同"。
  - D-08 之后只有增量模式，本条对所有路径成立。

- **D-08（2026-12-19，用户）：不再提供默认模式，全部为增量模式。** 只有一条增量路径，不存在"默认模式 / 增量模式"的切换。规则 1、3 是 Agent 的推导（如有不符请指正）；规则 2 已经用户确认是用户的意图：
  1. **从空开始就是第一次修订。** 会话从空基准开始；批量 CLI 与一次性 API（`render(source)`、wasm `convert`）每次新建会话，所以它们的输出与今天的从头计算逐位一致，Graphviz 16.1.3 字节/像素基线与全部既有 gate 不受影响。
  2. **增量状态按会话（文档）界定，不按进程。**（用户确认） 否则同一输入的输出会依赖之前的调用，违反"同一输入同一输出"，现有同一进程内多次调用的测试与 golden 也会失效。确定性按修订序列定义：同一修订序列产生同一输出。跨会话只允许结果与重算逐位相同的内容寻址缓存；依赖历史的连续性布局只在会话内。
  3. **引擎按能力决定每次修订怎么算。** 声明了 `continuity` 的引擎保留存活元素的几何、只算新增元素（两次整体重生成之间不保证与参考一致）；未声明的引擎每次修订对当前内容重新布局，输出逐字节等于参考，同样产出 delta 与轨迹。

### 待决策（未确认前按“默认”执行）

（当前没有待决策项。D-01 ~ D-08 均已决策，见上。）
