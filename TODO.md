# TODO（可执行任务清单）

> 用法：`T-xxx` 是 `ARCH-TODO.md` 中 `A-xx` 的分解，按架构任务分节。单条任务 = 一个可独立提交、可独立验证的交付。执行步骤、注意事项、验证命令见 `PLAN.md` 对应节；目标与不变量见 `GOAL.md`。
> 状态：`[ ]` 未开始 · `[~]` 进行中（行尾标注 `@负责人/分支`）· `[x]` 完成（行尾追加 commit 与关键指标）。
> 约束（GOAL.md D-01）：所有路径均不绕过 IR。任何任务都不得以"先直连、以后再接 IR"的方式交付。

## A-00 止血：保持全路径经 IR，建门禁并去重

- [x] T-001 新增 `judge/gates/cpu-perf.sh`：复用 `cross-validate/corpus-perf` 语料与 `--profile perf` 构建，min-of-N（5），基线 `cpu-perf-baseline.json`（本机 TOTAL 15433.789 ms，2026-12-19）；门禁口径沿用 corpus-perf（TOTAL 劣化 > 10% 失败，单文件只报告）；接入 `ci.yml` push-only job。已验证基线门禁通过、人为调低基线（1000 ms）时 FAIL。
- [x] T-002 过渡期去重（A-01 落地前先做）：`reconstruct_graph` 不再重复 verify 已验证的不可变 module；`registry.parse` 与 `verify_stage` 二选一；`RichParity` 后端下不构建、不验证不被消费的 `draw_module` 与 pipeline 记录 module。以 T-001 基准度量：TOTAL 15433.789 → 12351.007 ms（-20.0%，本机 min-of-5，2026-12-19；T-022 热路径优化后累计 10251.102 ms，-33.6%；预期回收的 40% 需 A-01 存储落地）。
- [ ] T-003 纵向切片 1 —— 默认 `dot -Tsvg` 零整图转换经 IR：解析器直接产出 diagram chunk，`Graph` 成为 chunk 的读取 façade（T-014）；布局在 typed 工作列上进行并发布为 layout chunk（T-013）；删除 `ir_pipeline` 的投影/重建与 blob（T-030/T-031）；verify 只在解析后做一次；`render_svg_through_ir` 退役。验收：IR 相关时间 ≤ 5%、分配 ≤ 现状直连 rich 的 1.1x；全部字节 gate 不变。

## A-01 arena 原生的 IR 存储

- [x] T-010 `drawing_ir::ir` chunk 内核：`Chunk`（不可变字节缓冲：头部 = 记录种类、记录数、字节数；载荷 = 线格式记录）、`ChunkId`、chunk 目录与索引（符号表 `SymbolId ↔ &str`、元素 id → 最新记录所在的 chunk 与行号）、`ChunkBuilder`（写入 `Pool`，`finish()` 冻结为 chunk）、newtype id；类型化读取 = 借用字节 + 按元素安全解码；`#![forbid(unsafe_code)]`；零外部依赖；落地 `crates/drawing-ir/src/ir.rs`（Chunk/ChunkRef/ChunkBuilder/Pool/ChunkDir/SymbolTable/Index，8 个单测，crate 级 `#![forbid(unsafe_code)]`）。
- [x] T-011 `model::Module`（旧）↔ `ir::Module` 双向适配器，放在工具/序列化边界；canonical text roundtrip 不变。落地 `StorageModule::{from_model,to_model}`：op/operand/result/attr/region/successor 分 chunk 结构化编码（attr 用 DFS 行 + 独立字节 chunk），symbol 驻留到 `Index`；drawing-ir 单测与 `graphviz/tests/text2ir.rs` 的 DOT 模块往返、canonical text 相等均通过。
- [x] T-012 `semantic_hash` 改为结构哈希（无字符串打印）：`text.rs` 直接按 op/operand/result/attr/region 结构做 FNV-1a，字段集合与 canonical text 对齐；drawing-ir + dot_frontend/text2ir roundtrip 全绿。interned-id/chunk 内容版本随 T-011/T-016 的存储落地再切换。
- [ ] T-013 layout 工作列与 layout chunk：`cgraph::model::Layout` 的 31 个并行 `Vec` 改为从 `Pool` 分配、可复用的 typed 工作列（引擎仍按下标读写）；布局结束发布为 layout chunk；稀疏通道（xlabel/anchor/channel）首次写入才分配。
- [ ] T-014 diagram chunk 与 `Graph` façade：解析器直接把节点/边/子图表、属性表（`AttrList`：键值为 `SymbolId`，保留 `print`/`html` 标志与 cgraph 迭代顺序）、parse events、头部信息写入 diagram chunk；`Graph` 成为 chunk 的读取 façade，运行期的属性写入走覆盖层（读取先查覆盖层、未命中读 chunk），布局结束合并发布。
- [ ] T-015 拷贝审计：列出并消除阶段间的整图拷贝与逐元素重建（`ir_pipeline` 往返、`layout_adapter::to_cgraph`、`d2_module_to_graph`、rich `NodeRt/EdgeRt`、plain 渲染器逐元素结构）；给非测试代码加 lint/review 清单，禁止对 IR storage 的深拷贝。
- [~] T-016 chunk 容器格式取代 `bitcode.rs`：容器 = 目录（chunk 种类、数量、偏移、schema hash、字节序与字长标记）+ 符号表 + chunk 字节。写出 = 目录 + chunk 直出；解码 = 包装字节 + 建索引（零拷贝、纯安全，D-06）。导出时按规范化顺序写出存活记录，保证增量修订与从头构建写出相同字节。修复大 module 解码失败。当前进度：`ir::encode_container` / `ContainerView::parse` 已落地（header + 目录 + 符号表 blob + chunk 直出，读取仅包装字节建索引，schema hash fail-closed，无 `unsafe`），有单元测试与 DOT 模块往返测试；尚待：替换 `bitcode.rs` 消费者、按规范化顺序导出增量修订、以及用 corpus 大 module 实测 ≤20ms 写 / ≤10ms 读与 ≤1/3 体积（过渡适配器当前偏大，待 T-021 生成记录布局）。
- [~] T-017 只追加的增量修订：编辑只追加新 chunk（新记录 + 被修改记录的新版本），索引指向最新版本，已有 chunk 不改；累计追加量达到阈值后整体重生成（D-07）。当前进度：`StorageModule::append_model` 以共享 symbol table 编码新修订并只向 `ChunkDir` 追加 chunk、manifest/索引指向新修订；旧 chunk 字节不被改写（单测按指针验证）；`should_regenerate(factor)` 与 `regenerate()` 提供阈值重生成，重生成后 `to_container` 与 `from_model` 字节一致。尚待：按元素只追加新记录（现在按整修订追加）、索引的 element→latest 迁移（T-090）、阈值取值（T-094）。

## A-02 ODS 代码生成

- [x] T-020 `ir-tblgen` 生成闭合枚举 `OpKindId/AttrKeyId/TypeId` 与 interner 预留表；`--check` 字节复现。生成物含 `Unknown=0` 预留、`*_NAMES` 表、按名字 `from_name/name` 与 `as_u16/from_u16`；`crates/drawing-ir/tests/schema_ids.rs` 验证 98 ops / 165 keys / 95 types 往返；`cargo run -p drawing-ir-tblgen -- --check` 通过，schema hash 不变（0xab63134a）。
- [ ] T-021 生成每个 op kind 的 typed storage（SoA 列）与 accessor：数值字段内联 typed，新增稠密数组属性类型（`DenseF64/DenseU32/DenseI64/Bytes`）。
- [~] T-022 生成 verifier：按 op kind 的函数表；能由类型系统保证的检查不再运行时执行；热路径零分配。`verify_module` 拆为边界全量校验与可选 debug 校验。当前进度（手写 verifier 的热路径先行优化）：删除 happy path 上对每个数组/字典元素 `format!` 键路径（改为先 `contains_non_finite` 无分配扫描，仅失败时重建精确路径）；`verify_block` 的每 region 整 scope `clone()` 改为块内 introduced 列表回滚，语义等价。cpu-perf 累计 TOTAL 15433.789 → 10251.102 ms（-33.6%，min-of-5，2026-12-19；wideflat-m 3415.761 → 1788.749 ms）；基线已按优化后状态重录，门禁继续守护）。生成式按 op kind 函数表、零分配与边界/debug 拆分仍待 T-020/T-021 生成物。
- [ ] T-023 生成 canonical text printer/parser（调试与交换格式）与 chunk 记录的类型化读写访问器（按 `.td` 的记录布局生成安全的按元素读/写方法）。
- [x] T-024 生成 op interface trait 与 dispatch 表（`IdentifiedOp`、`ElementOp`、`GeometricOp`、`LayeredOp`），取代按 op 名字符串 match。`.td` 通过 `OpInterface` 声明成员（非名字前缀推断）；生成 marker trait、per-op impl、`op_interfaces`/`has_interface`/`ops_with_interface` 与命名 `OpKind` dispatch 表；已迁移 `semantics.rs`、`layout_bridge.rs`、`verify.rs`；schema hash `0xc3fdc91d`。
- [~] T-025 消费者迁移到生成物：`verify.rs`、`text.rs`、`bitcode.rs`、`svg.rs`、`semantics.rs`、`incremental.rs`、`pipeline.rs`、`layout_bridge.rs`、已完成：`svg.rs` 根/页面/渲染 dispatch、`layout_bridge` emit/construct、`pipeline` extension legality、`graphviz::ir_pipeline` 的 diagram/layout/draw 构造迁移到 `op_kind`/`OpKind`；新增 `dispatch_consistency` 测试（OpKindId↔OPS↔lookup↔interfaces 一致、未知 op 不 panic）。文本/bitcode 仍按名字写出（wire 格式要求），前端 emitter 的方言 op/extension kind 保持字面量并在 `docs/DRAWING-IR-TABLEGEN.md` 说明。默认 SVG 与 master 字节一致（SHA-256 9ddb713b…）。当前进度：`svg.rs` 的 root/render dispatch、`layout_bridge.rs` 的读路径与 `diagram.*`/`layout.*` 构造、`drawing-ir/src/pipeline.rs` 与 `graphviz/src/ir_pipeline.rs` 的 extension/node/cluster/layout/draw 识别与构造已改用 `op_kind`/`OpKind`，`tests/dispatch_consistency.rs` 固定名字表、接口与未知名行为；`text.rs`/`bitcode.rs` 保持按名字写 canonical 文本/bitcode 字节。尚余各前端 emitter 按方言名构造 op/extension kind（`d2.*`、`mermaid.*`、`penrose.*`、`paperdraw.*` 等，部分为开放 kind，见 T-033/T-034），原因记录于 `docs/DRAWING-IR-TABLEGEN.md` §Consumer migration。

## A-03 权威数据上移

- [ ] T-030 删除 `graphviz_layout_state`：`Layout` 全部字段即 layout storage（T-013）的一等列；删除 `encode_layout_state/dec_layout_state`。并入纵向切片 T-003。
- [ ] T-031 删除 `graphviz_attrs_state`：布局后的属性表就是 diagram storage 本身，不再 encode/apply。并入纵向切片 T-003。
- [ ] T-032 DOT：`body.attributes` 与 23 个 `dot_*` key → 属性表 + 少量 `dot.*` 头部语义（kind/strict/name/seq/parse_events/cmd attrs）；`label/shape/size/constraints` 改为派生 accessor；删除每个 op 上零信息的 `provenance`。
- [ ] T-033 非 DOT 前端：`d2_*`(15) / `mermaid_*`(35) / `plantuml_*`(5) / `textusm-*`(15) → typed 属性，或该方言自己声明的 op；`semantics.rs` 与下游不再按字符串字面量读 key。
- [ ] T-034 schema 收口：取消 `open = 1` 的开放结构——需要新语义就声明 typed 字段，或成为该方言自己的 op（GOAL.md I11）；`PayloadAttr` 去掉内嵌 `payload` 键；新增 verifier 规则"`layout.*` op 的 metadata 禁止引擎私有 blob"。

## A-04 方言整理

- [ ] T-040 `diagram.node` 去方言泄漏：Mermaid 专属列（gitgraph/packet/ebnf/regex/journey/timeline/note/category/screen…）迁出，成为 `mermaid.*` 方言自己的 op——与 `diagram.*` 同处一个 module 的普通 op，引用用普通 SSA operand（GOAL.md I11）。通用 `diagram.extension`（字符串 kind + 开放 payload）退役：`d2.image`/`d2.sql_table`/`d2.class`/`d2.sequence` 成为 `d2.*` 的正式 op。
- [ ] T-041 身份与引用：`id` 为 Symbol，verifier 保证同作用域唯一；region-scoped SymbolTable；`diagram.edge` 端点单一表示。
- [ ] T-042 layout 词表合并：`layout.item` 与 `layout.node/edge/cluster` 二选一。
- [ ] T-043 DrawIR 后端中立：`draw.path.d` → 类型化路径段；`draw.text` 行/run typed；`draw.connector.arrows` 类型化；`data-pptx-*` 迁出共享 `MetadataAttr`。
- [ ] T-044 `GeometryAttr` 拆为几何与样式（去掉 fillcolor/style/rankdir）。

## A-05 统一布局问题表示与引擎契约

- [ ] T-050 定义 `LayoutProblem`（SoA/CSR：节点、边、簇树、端口、标签、约束）、`LayoutState`、`LayoutResult`；第一步直接以 IR 的 diagram/layout store 为后端（T-013/T-014 之后无需再经 `Graph`）。
- [ ] T-051 统一引擎契约：一个 `LayoutAlgorithm` trait 取代 `gvc::LayoutEngine` 与 `drawing_ir::LayoutEngine`；`requires/provides` 进入运行时协商；该契约同时是布局级 pass 的契约（T-070）——一个算法是一个原子 pass，或一张布局级子调度表。
- [ ] T-052 删除 `layout_adapter::CgraphLayoutEngine` 与 `layout_bridge` 的中间结构；`profile` 改为表驱动的算法组合选择器。
- [ ] T-053 引擎迁移到 `&LayoutProblem` / `&mut LayoutState`，顺序 dot → neato 族 → 其余 Graphviz 引擎 → 扩展算法；每步跑对应字节/黄金 gate。
- [ ] T-054 跨引擎传参的 thread_local 旁路（`neato/engine.rs:295,321,377` 使用点；定义散在 layout 目录 11 个文件）改为显式 `LayoutCtx`。

## A-06 分层框架 phase 库与算法组合

- [ ] T-060 从 dot 抽取 phase：`acyclic`、`rank`、`order`、`position`、`route`，签名统一为 `(problem, state, phase_opts)`；dot 字节不变。
- [ ] T-061 dagre / elk.layered / tala / sequence / sequence2 的同名阶段逐个评估：仅参数不同 → 共享 phase + 参数集；否则保留实现但共享基础设施。
- [ ] T-062 路由器三份拷贝（`neato/router.rs`、`osage/route.rs`、`twopi/splines.rs`）合并为一个带 mode 的路由器；删除 `osage/route.rs` 对 `support/cycles.rs` 的拷贝。
- [ ] T-063 打包胶水四份、dot/neato postproc 两份、簇标签引导三份、`late_double_edge` 类助手各合一。
- [ ] T-064 `algorithms.td` 的 `Algorithm` 记录增加调度表声明（有序的 sub-pass 引用 + 选项，可嵌套；算法 = 共用的头尾 + 算法专属的中段）：声明了调度表的算法展开为布局级子调度表，未声明的作为单个原子 pass（类比 LLVM 寄存器分配：整体一个 pass，或展开为流水线）；同步 `docs/LAYOUT-ALGORITHM-INDEX.md`。
- [ ] T-065 布局 stage 拆为 sub / nano-pass：从各引擎抽出共用的 `prepare`（diagram → `LayoutProblem`）与 `publish`（`LayoutState` → layout chunk）；在 T-074(a)（dot 展开）之上，把分层族（dot）与力导向族（neato / sfdp）各写成"共用头尾 + 专属中段"的调度表；选一个 phase（rank）试拆 nano-pass；每一步拆分都有"原子 pass ↔ 拆分后调度表"的逐字节等价 gate。

## A-07 Pass 管理器与 lowering

- [x] T-070 `PassManager` / `AnalysisManager` / `ChangeLog` 骨架：pass 分两级——IR module 级（遍历其作用域内的全部 op）与布局级（作用于完整的 `LayoutProblem` / `LayoutState`，类比 LLVM 的 MachineFunction pass）——共用调度表、分析依赖 / preserved、ChangeLog；调度表可嵌套：条目是原子 pass，或子调度表加作用域锚点（module / page / cluster / 连通分量）；落地 `drawing-ir::pass`：递归 `Schedule`（原子 pass / `Nested{anchor}`，Anchor=Module/Page/Cluster/Component）、泛型 `PassManager<S>` 共享 IR module 级与布局级两套实例（`IrModulePass`/`LayoutPass`，无 level 分支）、`AnalysisManager`（required/preserved + 变更哈希失效）、`ChangeLog` 溯源树（名称/选项/锚点/前后哈希）、`IRMapping` 递归重映射、仅信任边界 verify。60 个 drawing-ir lib 测试通过，含未知 op 原样保留性质测试、嵌套锚点、分析复用/失效、确定性 trace。
- [x] T-071 `pipeline` 方言退出 IR：调度表 = 递归的表数据（内置默认由 TableGen 或 Rust 表生成，也可从文本加载）；provenance trace 记录实际执行的整棵调度树（含布局级 phase；名称、选项、作用域、阶段前后的内容哈希）；落地：默认路径不再产出/校验 `pipeline.*` module；`DotPipelineArtifacts`/`GraphIrProjection` 改携带 `pass::Schedule` + `pass::ChangeLog` trace（pass 名/确定性选项/anchor/前后内容哈希，含 layout 阶段），内置 `pipeline::dot_default_schedule` Rust 表；`PipelineBuilder` 退役，`pipeline.rs` 缩为 lowering registry + options/schedule helpers；`tests/pipeline.rs`/`test ir_pipeline` 改断言 trace，schema hash 不变（.td 未动，legacy pipeline ops 仍留在 schema 但默认路径不产出）。
- [x] T-072 lowering pattern 注册：`LoweringRule` 带可执行体与 legality；落地 `LoweringRule{name,source,target,legality,body}`（纯 fn pointer）+ `LoweringRuleRegistry::apply/apply_sequence`（resolve→legality→body→边界 verify），typed errors `LoweringIllegal/LoweringRewrite/LoweringVerification`；内置 `dot-to-diagram` 标识规则、`diagram-extension-kind-alias` 重写规则、`reject-retired-pipeline-dialect` legality 拒绝规则；`lowering_schedule()` 可生成 `pass::Schedule`；8 个 lowering 单测通过。
- [x] T-073 `ir-opt` 工具：`--pass-pipeline`、`--run-pass`（只跑指定的 pass，含布局级 phase）、`--print-ir-after-all`、`--verify-each`、`--dump-timing`；读写列式二进制；不进 wasm。落地 `tools/ir-opt`（package `drawing-ir-opt`，bin `ir-opt`，零外部依赖、非 wasm 依赖）：递归调度表文本解析（module/page/cluster/component 锚点、确定性选项表）、`PassManager` 驱动 `count`/`noop`/`stats` 与布局 phase 桩、容器/规范文本双向、未知 pass 带可用列表报错、`--verify-each` 边界验证；crate 测试覆盖容器往返/嵌套锚点/验证失败/文本往返/计时 stderr，13 个测试通过，clippy 与 workspace 构建通过。
- [~] T-074 局部调度表落地：(a) `layout(dot)` 条目展开为布局级子调度表（去环 → rank → 交叉最小化 → 坐标 → 路由 五个 pass），同时保留"整体当一个 pass"的调用方式，行为字节不变；(b) 至少一个前端（D2）的 lowering 序列是局部调度表；当前进度 (a)：`graphviz::layout::dot::schedule` 用数据 `pass::Schedule` 展开 `dot.prepare → rank(includes=acyclic) → order → position → route → postproc → publish`，`PassManager` 布局级执行，同时保留原子 `dot_layout_entry`；`dot_schedule_equivalence` 在 15 个夹具（cluster/self-loop/multi-edge/flat/ports/phase=1..3/newrank/ortho）上原子 vs 调度输出 `Graph::layout` 与 SVG 字节全等。(b) D2 lowering 局部调度表、(c) component 锚定子流程仍待做。进度：`dot::schedule` 落地 `prepare → rank(includes=acyclic) → order(mincross) → position → route(splines/compound) → postproc → publish` 的 `pass::Schedule` 数据表与 `PassManager` 执行；原子 `dot_layout_entry` 保持默认；`dot_schedule_equivalence` 对 15 个 fixture（clusters/self-loop/labels/flat/multi/ports/phase=1,2,3/newrank/ortho/多连通分量）验证 layout 行与 SVG 字节一致。阻塞：本移植的 `acyclic` 在 `dot1_rank` 内部与 rank-set/ns 状态耦合，尚无独立驱动级 phase；待 (b)(c)。

## A-08 前端共享 lowering 层

- [ ] T-080 唯一的 `diagram → layout → draw` lowering；删除 6 份网格 materializer（d2/plantuml 200×76、mermaid/textusm 140×48、paperdraw/penrose √n）。
- [ ] T-081 IR→Graph 三份转换（`ir_frontend.rs:897`、`d2.rs:3702`、`layout_adapter.rs:37`）合一；T-003 之后 `Graph` 是 IR storage 的 façade，它们退化为视图构造。
- [ ] T-082 前端 emitter 合一：生成 builder 取代 `ModuleBuilder`×2、`Emitter`×2、`DrawBuilder`、`BodyBuilder`；`attr_str`×6、`provenance`×5、`JsonParser`×2 收敛。
- [x] T-083 facade 分派表驱动：落地 `BUILTIN_FRONTENDS` 静态表（canonical id/aliases/dialect/constructor/render route，DOT 的 rich-parity 作为 `BuiltinRender::RichParityDot` 路由项），`frontends::register`、`compiled_external_frontend_ids`、`render_module_svg` 与 `text2ir::register_builtin_frontends`/`render_text_with_registry` 全部改为查表；保留 reserved aliases 对 compiled-out 特性的识别、自定义 registry 的 DrawIR 通用渲染回退。新增 id/alias/重复/空 id/DOT 路由测试；默认与全部 text 特性 text2ir/dialect_alignment 全绿，clippy 两套 feature 通过。
- [ ] T-084 同类图型共享语义 lowering：序列 / 类 / ER 的"解析后 → 共享 diagram 语义"只有一份。

## A-09 增量计算

- [~] T-090 `ModuleEditor` 重写：当前进度：内部 `IdentityIndex`（name→id→address）在 `from_module` 单次遍历建立并同步计算 next_value；`find/edit/set_attr/remove_attr/upsert/remove` 经索引寻址（O(log n + depth)），remove 后重建以修正兄弟位移；10k ops 实测 lookup 1.077 µs、set_attr 6.845 µs（原约 2.3 ms）、from_module 18.44 ms，新增索引正确性/大模块测试。尚待：编辑产出并追加 chunk（依赖 T-091/T-092 与 per-element append）。
- [x] T-091 结构 diff：按 Symbol 对齐新旧修订，输出 added / removed / modified / moved。它就是"上次基准以来追加的 chunk 序列"；落地 `drawing-ir::diff`：按 `operation_identity` 对齐模型 op，输出 added/removed/modified/moved 与稳定 path/parent（嵌套 region 确定性展平）；`ChunkDiff` 以 FNV-1a 内容哈希对齐两个 `StorageModule` 的 chunk，报告共享/变更 chunk 与字节数，一次性与 append-only 到达同一内容时零变更；42 个 drawing-ir lib 测试全绿。剩余：chunk-record 级语义 diff（当前 model 级 + chunk 内容级）。
- [x] T-092 缓存失效（结果与重算逐位相同）：落地 `drawing-ir::cache`：`ChunkChangeLog` 快照 `StorageModule` 的追加 chunk 序列，给出 `RevisionToken`、每 chunk 内容哈希与 `since(previous)` 增量；`ChunkDependency` 按 `Any` / `ChunkKind` / 内容哈希 / chunk id 声明依赖，`ChunkAnalysisCache` 仅在追加 chunk 命中依赖时失效，无追加 0 失效、非追加重写 fail-closed；内置 `TextMetrics` 支撑的 `label_sizes` 分析，重算与从零计算逐位相同；会话级缓存隔离。尚待：接入 `PassManager` 调度器与 `NodeSizes` / `LabelLayout` / `LayoutResult` 具体分析。
- [x] T-093 每次修订的布局按引擎能力决定：声明了 `continuity` 的引擎把布局结果作为 chunk——未变部分直接复用，追加部分只算新增元素（新节点的位置、新边的路由）；未声明的引擎对当前内容重新布局（输出逐字节等于从头计算）。两者都产出 delta；累计追加量达到阈值后整体重生成，落地 `layout_chunk`（LayoutResult 的固定列 chunk，往返逐位一致）与 `continuity`（存活 id 复用几何、新元素贴邻放置；非 continuity 走共享布局并逐字节等于从头；两者产出 LayoutDelta；阈值/无上一 chunk 全量重算）；`algorithms.td` 增加 `supportsContinuity`→`AlgorithmInfo.continuity`，`IncrementalPolicy::{Fresh,Continuity}` 从注册表读取（当前 tala 声明 continuity）；`Session::apply_with_layout/layout_chunk/set_layout_chunk` 保留上一 chunk，`regenerate` 清空。85 lib 测试通过。剩余 T-097 具体引擎连续行为接线。当前进度：新增 `drawing-ir::layout_chunk`（nodes/ports/edges/points/clusters + 字符串表，固定列、确定性、往返逐位一致）；`defs/algorithms.td` 增加 `supportsContinuity` 并生成到 `AlgorithmInfo`，`IncrementalPolicy::for_algorithm` 与 `LayoutEngine::incremental_policy` 从注册表读取，当前 `tala` 声明 continuity；`continuity::layout_with_continuity` 对 continuity 引擎复用存活 id 几何、按宿主/邻居确定性放置新节点与新边路由，对未声明引擎走 `run_layout_pipeline` 全量重算并可对照参考 chunk，阈值触发或无上一 chunk 时丢弃连续性并重算，两者均经 `LayoutDelta::compute` 产出 delta；`Session::apply_with_layout`/`layout_chunk`/`set_layout_chunk` 保留上一 layout chunk，`regenerate` 清空。测试覆盖 chunk 往返、存活几何复用、新元素确定性、非连续路径等于 fresh/参考、delta、阈值重生成、双会话隔离。剩余：T-097 将连续行为接入具体引擎（TALA 读上一 layout chunk、力导向族上次坐标+pin、分层族实验），T-094 阈值基线。
- [x] T-094 增量 SLO 基准（进 T-001 门禁体系）：1k 节点图连续编辑，测量单次"编辑 + 失效判定"、重生成前的最大延迟、整体重生成耗时；落地 `drawing-ir::slo`（确定性 1k 节点 LCG 工作负载）+ `incremental_slo` example + `incremental-slo-baseline.json` + `judge/gates/incremental-slo.sh`（进 cpu-perf CI job）：200 次单节点编辑，edit+invalidation median 0.593 ms / p95 0.605 ms（<1 ms）；cache sync p95 0.596 ms；revision p95 8.98 ms；regeneration 22 次 total 170 ms、max 8.81 ms；无变更 0 失效/0 重算；重生成容器与 one-shot 字节一致。阈值取 appended/live=8.0（默认常量 `DEFAULT_REGENERATE_APPEND_FACTOR`），依据 288 KB live 下上限约 9 修订、22 次重生成、编辑摊销 ~0.85 ms。落地 `drawing_ir::slo`（固定种子 1k 节点 + 1k 边、200 次单节点编辑）、`examples/incremental_slo.rs` 与 `judge/gates/incremental-slo.sh`；`ChunkChangeLog::update` 按目录 append lineage 只哈希追加 chunk（旧前缀零重哈希，修正后失效判定 ~0.59 ms/编辑）；默认阈值 `DEFAULT_REGENERATE_APPEND_FACTOR = 8`（appended/live），基线 `incremental-slo-baseline.json`：live 288,546 B、每次追加 288,546 B、22 次重生成共 170.1 ms，edit+invalidation median 0.59 ms / p95 0.62 ms（SLO <1 ms），重生成与一次性容器逐字节一致、旧 chunk 不变。CI 在 cpu-perf job 增加 gate step。
- [~] T-095 layout delta：对齐新旧修订的 layout chunk（按 Symbol；先比 chunk 内容哈希，共享的 chunk 直接跳过），产出 `layout.delta` chunk——每个元素的 `moved / resized / rerouted / added / removed` 与前后几何；引擎无关。当前进度：`drawing-ir::delta::LayoutDelta::compute(before,after)` 已按 Symbol(id) 对齐 node/edge/cluster，输出 `added/removed/moved/resized/rerouted` 与前后几何，确定性排序（kind,id），含单测；尚待：从 layout chunk 直接产出 `layout.delta` chunk 并接入会话 API（依赖 T-093/T-098）。
- [~] T-096 tween 提升为共享 pass：把 TALA 的 `tween_geometry`（节点名/边身份/簇路径对齐、控制点插值、弧长重采样、enter/exit 记录）抽到共享层，输入两个 layout chunk + 进度 + 缓动；TALA 改为调用它，当前进度：新增 `drawing-ir::tween`（`tween_layouts`：按 id 对齐 nodes/edges/clusters，节点中心/尺寸、标签锚点、簇盒与 graph size 插值；点数不同时确定性弧长重采样 ≤64 段；enter/exit 记录；progress clamp/NaN/非有限几何防护；Easing Linear/EaseInOut；30 个 lib 测试）。TALA 的 `TweenEasing::fraction` 与 `resample_polyline` 已委托共享实现，`tala_tween` 11/11 通过且测试文件未改。剩余：TALA 的完整 Layout（render channels/anchors/bezier/record 多边形/引擎专属 resize 策略）无法用 LayoutResult 无损表示，因此只共享可移植原语；layout-chunk 级替换待 T-097/存储集成。
- [x] T-097 连续性布局能力（`feat/t097-continuity-engines`）：共享 `LayoutEngine` 增加原生连续性钩子 `layout_with_previous`（默认 `None`，未实现钩子的引擎仍走 T-093 通用复用路径）；`layout_with_continuity` 在声明 continuity 时优先调用它。TALA：`CgraphLayoutEngine` 在驱动边界把上一修订 `LayoutResult` 适配为引擎输入的 `pos`/`tala-prev-route`/`tala-prev-box`（仍保留原字符串属性协议给直连 `gvc::layout` 的 `tala-continuity`/`tala-export-previous` 路径），无状态导出行为不变；adapter 的 `incremental_policy` 按 `Engine::name()` 查注册表，因此 TALA 的 `continuity` 声明生效，存活节点坐标逐位保持、新节点确定性贴邻。力导向族：`CgraphLayoutEngine::with_continuity_experiment` 显式 opt-in，以上次坐标为初值、`pin=true` 固定存活节点并禁用 scaffold 平移；测试（`prevent_overlap=false`）证明两次运行逐位一致且存活节点不动，但默认 overlap 后处理与整图输出未证明逐字节确定，故 `algorithms.td` 不声明 continuity、能力保持关闭并记录为实验。分层族：同一 opt-in 门控下尝试坐标种子化，实验显示插入新节点会改变存活节点的 rank/层内序，故不启用，降级为 T-095 delta + T-096 tween（记录于 `layered_coordinate_seeding_does_not_freeze_ranks_or_order`）。力导向轨迹：`gvc::layout_with_force_trace` 提供有界（≤64 帧）抽样逐迭代 `CoordinateTrace`，默认路径不分配、两次运行逐位一致。测试：`graphviz/tests/continuity_engines.rs`（TALA 4 + force/layered 2）。
- [x] T-098 会话 API：`Session` 持有文档级增量状态（基准、chunk 目录、缓存），`Session::apply(edit)` 追加修订；一次性 API（CLI、`render(source)`、wasm `convert`）每次新建会话，输出与调用历史无关；跨会话只允许结果与重算逐位相同的内容寻址缓存。测试：同一内容经一次性 API 与经若干次编辑到达，未声明 `continuity` 的引擎输出逐字节相同，落地 `drawing-ir::session::Session`：per-session 的当前模型/revision/base 状态，`apply` 走 StorageModule append-only（旧 chunk 字节不变），`one_shot` 每次新建会话，`to_container`/`fingerprint`（semantic_hash + 容器 FNV）、`should_regenerate`/`regenerate`；6 个单测覆盖首次修订、增改删、chunk 不变性、阈值重生成、一次性 vs 多次编辑收敛、两个会话交错与无全局状态。remaining: T-093 continuity 布局按引擎能力接入。落地 `drawing-ir::session`：`Session`（`new/from_model/one_shot/apply/current_model/revision/revisions/base_revision/to_container/should_regenerate/regenerate/fingerprint`）以 `StorageModule` 承载只追加修订并记录文档级基准，无进程全局状态；`RenderFingerprint`（`semantic_hash` + 容器字节哈希/长度）；6 个单测覆盖空会话、增改删与旧 chunk 指针/字节不变、阈值重生成、一次性 vs 增量重生成后逐字节一致、双会话交错与一次性可重复性。

## A-10 共享派生计算缓存

- [x] T-100 `TextMetrics` 服务：`measure(font, size, style, text)` + 内容寻址 memo；落地 `drawing-ir::text_metrics`（`FontSpec`/`TextMeasurement`/`TextMetrics`/`MemoizedMetrics`，内容寻址 memo + hit/miss 计数、非有限尺寸显式拒绝）与 `graphviz::common::text_metrics::GraphvizTextMetrics`（`textspan` 精确一致）；6 个 lib 测试 + drawing-ir 全绿。d2/mermaid/plantuml 后端待 T-103。
- [x] T-101 形状几何与 record 布局 memo：`graphviz::common::shape::memo` 新增 per-run `ShapeGeometryMemo`（内容寻址、命中/未命中计数、无全局缓存），键覆盖 shape template/desc、节点与图属性全量快照、图名/节点名/charset、标签文本/HTML/字体/尺寸、width/height；record 键另含 `\L` 原文。先接入 `dot::sameport` 的 record/poly 纯调用点；HTML record 与外部 usershape 显式回退直算。12 个 memo 单测 + svg_snapshots/self_loop_snapshots 字节基线全绿。
- [x] T-102 样条与标签放置 memo：`graphviz::layout::support::spline_memo` 新增 per-run `SplineLabelMemo`（内容寻址 `BTreeMap`、hit/miss/bypass 计数、无全局缓存）；键覆盖端点几何/节点 id 与 order/端口/控制多边形/路由种类/样式属性，以及标签放置的 pos_flag/bb/尺寸/文本/字体；浮点按 IEEE-754 bits（`-0.0` 归一），非有限键绕过缓存，空路由结果（失败诊断）不缓存。接入 `dot::dotsplines::make_simple_flat_labels` 的纯 `simple_spline_route` 调用点，并提供 4 个标签放置 adapter；13 个单测 + 全量测试 + svg/self-loop 字节基线全绿（commit f7d97cf）。
- [x] T-103 所有前端的标签尺寸改走 `TextMetrics`（当前前端不调用 `common/textspan.rs`，用固定盒或字符数估算）：`common/text_metrics.rs` 新增多行标签度量 `measure_label_lines`（返回宽/高/首行 ascent/行数）；d2、plantuml、mermaid、textusm 的预览网格盒（200×76 / 140×48 / 表格单元）、边标签与 cluster 标签，以及 penrose 文本标签的垂直居中，全部经 per-parse/per-render 的 `MemoizedMetrics<GraphvizTextMetrics>`；固定盒尺寸改为“实测标签 + 留白”的最小值，网格/预览放置算法保持不变；PaperDraw 表格单元沿用既有迁移。新增 13 个前端/memo 单测（不同文本/字号/粗体产生不同度量、重复行命中 memo、长标签使预览盒增长）；全部 text 特性测试与 conformance --no-pixel（286/286、1637/1637、363/363）通过（commit ea12d0a）。

## A-11 渲染统一

- [x] T-110 rich SVG 清理重复解析：`NodeRt/EdgeRt`（TODO 原记 1128/1184 字节）当前进度：`NodeRt` 1032→960 B（删除重复 `NodeDims` 副本，改 `dims()` accessor），`EdgeRt` 1184→1160 B（删除未用 `color_raw`），`setup_node` fill 只解析一次；尺寸 pin 测试；svg_c/snapshots/self_loop/plain_c/canon_c 字节全绿。剩余 `fill_name/color_paints/TextLabel` 等 owned 字段与完整借用需 T-003 Graph façade/IR attribute view（已注明阻塞，未伪造借用）。已落地安全切片：删除 `NodeRt.dims` 这份对 width/height/outline/lw/rw/ht/penwidth 的重复副本，改为 `NodeRt::dims()` 按需重建 `shape::NodeDims`；删除从未读取的 `EdgeRt.color_raw`；`setup_node` 的 `find_fill` 由“填充分支 + `fill_name`”两次解析合并为一次（`fill_name` 缓存后复用）。本机 `size_of` 由 1032/1184 降至 960/1160 字节，并由 `rich::rich_view_size_pins` 测试钉住；SVG/self-loop/plain/canon 字节基线不变。剩余：`fill_name`、`color_paints`、各 `TextLabel` 仍为 owned，真正全字段借用需 T-003 Graph façade 暴露稳定的 IR 借用视图（当前 rich 仅持 `&Graph`，无法安全借出属性字符串），故未伪造借用。
- [x] T-111 DrawIR 渲染器与 rich 共用发射层（数值打印、转义、渐变 defs、text-anchor）：新增零依赖 `drawing_ir::emit`（glibc `%.*f` 数值打印与裁剪/零阈值策略、带策略的 XML 转义、渐变端点/径向焦点/alpha 透明度、text-anchor 词表），`graphviz::render::fmt` 改为对该模块的纯再导出，rich 的 `print_double_into`/`escape_xml`/渐变几何/text-anchor 与 DrawIR 的数值/转义/锚点全部委托同一实现；DrawIR 数值改用共享 `format_double`。rich/Graphviz 字节基线不变（svg_c 67/68、snapshots、self-loop 全绿）；新增 helper 单测（-0/NaN/inf、控制字符/Unicode、渐变几何、锚点）、rich↔shared 差分单测与 `ir_pipeline` 同几何发射原语差分测试。完整 SVG 字节一致仍差 XML 序言、页面 y 翻转/边距、DrawIR class/id 与主题——属格式/变换差异，非发射原语差异。
- [ ] T-112 渲染分配优化：`render_open_tag` 的 `Vec<(String, String)>` 改为直接写输出缓冲。
- [~] T-113 全路径经 IR 的验证：为每个输出格式（canon/dot/plain/json/xdot/fig/pic/pov/tk/cmap/imap/svgz）与每个 CLI 工具（ccomps/edgepaint/gvmap/gvgen）加"读写 IR storage"的断言测试；落地 `graphviz::ir_path` 观察器 + `tests/ir_path.rs`：canon/dot/plain/json/xdot/fig/pic/pov/tk/cmap/imap/svgz 与 ccomps/edgepaint/gvmap/gvgen 均有断言（svg 另验 IR projection）；plain `NodeGeom/EdgeGeom` 的 480/544 B 尺寸 pin 与字节不变。当前非 SVG 格式仍直接读 cgraph::Graph、SVG 仍重建第二份 Graph、plain 仍物化逐元素副本、CLI 直接读写 Graph（4 项 `#[ignore]` 断言明确标记 T-003/T-014 façade 为阻塞）；因此借用视图未完成。

## A-12 门禁与预算

- [ ] T-120 IR 开销预算门禁：默认路径 IR 相关时间 ≤ 5%，分配 ≤ 现状直连 rich 的 1.1x；二进制写出 ≤ 20 ms、解码（包装 + 建索引）≤ 10 ms（wideflat-m 三个 module），体积 ≤ 现有 bitcode 的 1/3，corpus 全量可往返；增量修订不产生对已有 chunk 的改写。
- [ ] T-121 wasm 体积预算回归 2,300,000 B（当前 3.5 MB，基线 2.61 MB）；`feature-matrix.sh` 同步。
- [x] T-122 `perf-clusters-l` 热点定位（已登记为已知图型特征，非簇专属超线性路径）：`perf record` 显示热点与 `layered-l` 同源——mincross transpose/cross_slices ~15%、ns::rank2 ~9.6%、ncross/rcross ~5.8%、pathplan/routespl ~12%、malloc ~5%；簇语料 2500 节点/3025 边/336 rank（7.4 节点/rank），`layered-l` 3840/5907/3271 rank（1.17 节点/rank），长边与簇内稠密 rank 产生更多 vnode 与交叉计算，单位边成本随图型而非簇代码路径增长。未发现可单独修复的簇相关超线性入口。

## A-13 像素 parity profile 落地

- [ ] T-130 D2 profile：布局走共享 phase 库，主题/形状/字体度量/SVG 发射进入共享 lowering；306 对参考 SVG。
- [ ] T-131 Mermaid profile：dagre 几何 + 标签度量 + 主题；78 对官方参考 + 全量渲染有效性。
- [ ] T-132 PlantUML profile：等价布局 + Creole + 字体度量；274 对参考 SVG。
- [ ] T-133 conformance 像素一致率 ratchet 进 CI 门禁。

## A-14 数据并行

- [x] T-140 确定性数据并行框架：`par_map_exact`——固定分块、每一项写自己的结果槽位、没有跨项归约；`std::thread::scope` 实现；feature `datapar` 门控，wasm 与未开 feature 时退化为顺序执行；不引入 `rayon` 等依赖（D-05）。落地 `graphviz::common::datapar::{par_map_exact,par_map_exact_with_threads}`：固定 64 个工作块（仅由元素数决定）、每项写本地槽位、按块序拼接，`std::thread::scope`，feature `datapar`（不在 default/full），wasm/关 feature 编译同一串行路径；5 个单测覆盖 0/1/2/奇数/偶数/块边界/重复运行/线程数无关性（feat/t140-datapar）。
- [x] T-141 可并行性分类与状态审计：给每个阶段 / phase 标注类别——① 逐项独立（可并行，结果逐位不变）② 带浮点归约（并行会改变求和顺序，parity 引擎禁止）③ 固有串行；审计并清除并行路径上的 `thread_local!` 与全局可变状态（20 个文件：common 6、layout 10、rich 2、ir_pipeline 1）。落地 `docs/PARALLEL-AUDIT.md`：全部 20 个文件（实际 common 6、layout 11、rich 2、ir_pipeline 1）的 thread_local/全局可变状态清单与 ①/②/③ 阶段分类；无 `static mut`/原子全局，2 个 `LazyLock` 只读表；清除两个明确的跨引擎参数旁路——`neato/ports.rs::PENDING_ENDS` 与 `neato/elk_layered.rs::PORT_ENDS` 改为 `LayoutCtx::port_ends` 显式传递（剩余 `SUPPLIED_ROUTES`/`FDP_PARMS`/`PSINPUTSCALE` 等留给 T-054，rich 设备设置与输出 id 留待显式 render 上下文）；新增特性门控的 `graphviz/tests/parallel_reentrancy.rs` 双线程不同输入逐字节对比（feat/t141-parallel-audit）。
- [ ] T-142 首批并行点：标签度量（`TextMetrics`）、非 ortho 的样条路由、按连通分量布局、SVG 发射（按元素产出片段、按序拼接）、IR 校验与 chunk 编码。
- [x] T-143 并行正确性 gate：同一输入在 1 / 2 / 4 线程下输出逐字节相同；进 `judge/gates/` 与 CI。落地 `judge/gates/parallel-parity.sh` + `graphviz/examples/datapar_parity.rs`（FNV-1a 稳定哈希，`DATAPAR_THREADS` 1/2/4 全等；单核或缺 feature 时干净跳过），CI 增加 `cargo test --features datapar` 与 gate step（feat/t140-datapar）。
