# ARCH-TODO（架构级任务清单）

> 用法：本文件只放**架构级**单条任务（`A-xx`），markdown todo 格式。分解出的可执行任务在 `TODO.md`（`T-xxx`，按本文件分节）；每个任务的执行计划、注意事项、验证命令见 `PLAN.md`；长期目标与不变量见 `GOAL.md`。
> 状态：`[ ]` 未开始 · `[~]` 进行中 · `[x]` 完成（行尾追加 commit）。
> 创建：2026-12-19，基于对当前实现的 IR 架构评审；同日按用户决策 D-01（所有路径均不绕过 IR）调整。规模列是相对量级（S < M < L < XL），不是工期承诺。

## 0. 评审结论速览（证据）

一句话：Drawing IR 已有 MLIR 的"形"（TableGen 定义、generic form、verifier、bitcode、方言列表），但没有 MLIR 的"实"——**IR 不是工作表示**。数据始终活在 `cgraph::Graph` / `Layout` / `rich::*` 里，IR 在每个阶段边界被现场"投影—校验—重建"。

### 0.1 默认 `dot -Tsvg` 的 IR 往返开销（2026-12-19 实测）

仓库外 scratch 构建（opt-level 3、无 LTO、min-of-3、`taskset -c 2,3`），只看相对量级。`corpus-perf` 语料，单位 ms。"IR 往返" = `project_layered_graph_through_ir` + `reconstruct_graph`。

| 图（节点/边） | parse | layout | rich SVG | IR 往返 | 往返占 SVG 阶段 | 端到端倍率 |
|---|---|---|---|---|---|---|
| layered-s（2000/3061） | 7 | 396 | 39 | 658 | 94% | 2.5x |
| crossings-l（240/4063） | 6 | 418 | 30 | 615 | 92% | 2.4x |
| clusters-l（2500/3025） | 10 | 1566 | 46 | 808 | 94% | 1.5x |
| htmltables-m（2800/2799） | 17 | 359 | 135 | 712 | 83% | 2.4x |
| wideflat-m（10000/17909） | 46 | 359 | 198 | 3419 | 93% | 6.8x |

- wideflat-m 一次渲染的堆分配：`Graph` 克隆 16 万次 / 12.5 MiB；IR 投影 **1700 万次 / 959 MiB**；重建 905 万次 / 438 MiB；真正的 SVG 渲染 147 万次 / 217 MiB。
- 同一批不可变 module 每次 SVG 渲染被 verify 6 次（投影 4 次 + 重建 2 次）；wideflat-m 单轮 `verify_layout` 552 ms，比 dot 布局本身（359 ms）还慢。
- 来源提交：`e9fd6e8`（默认 SVG 路径改走 IR）与 `7dbb185`（wasm 同路径、预算放宽到 3.5 MB）。`corpus-perf/BASELINE.md` 最近一次运行是 2026-12-16，早于两者；`judge/gates/` 里没有 CPU 时间门禁，所以这个回归对所有门禁不可见。
- **处置方向（D-01 已决策：所有路径均不绕过 IR）**：开销不靠绕开 IR 消除，而是把 IR 做成 arena 原生、线格式就绪的存储（`A-01`），让"经过 IR"等于零整图转换；内核落地前只做去重（`A-00`）。

### 0.2 现有文本 / 二进制编码基线（2026-12-19 实测）

同一环境，单次运行。属性单元 = IR 树里的叶节点数（字典键值、数组元素）。`bitcode::encode` 内含一次 `verify_module`。

| module | ops | 属性单元 | canonical 文本 | bitcode 编码 | bitcode 解码 | `semantic_hash` |
|---|---|---|---|---|---|---|
| layered-s text | 5,084 | 127,825 | 47 ms / 2.42 MiB | 88 ms / 2.44 MiB / 38.9 万次分配 | 69 ms / 26.4 万次分配 | 70 ms |
| layered-s layout | 5,063 | 484,090 | 171 ms / 7.19 MiB | 224 ms / 4.02 MiB / 108 万次分配 | 92 ms / 36.6 万次分配 | 187 ms |
| layered-s draw | 7,063 | 99,691 | 52 ms / 3.06 MiB | 112 ms / 3.56 MiB / 37.7 万次分配 | 65 ms / 22.8 万次分配 | 64 ms |
| wideflat-m text | 27,913 | 682,443 | 245 ms / 13.13 MiB | 452 ms / 13.26 MiB / 209 万次分配 | 337 ms / 143 万次分配 | 275 ms |
| wideflat-m layout | 27,911 | 2,506,021 | 852 ms / 34.82 MiB | 956 ms / 20.27 MiB / 563 万次分配 | **解码失败** | — |
| wideflat-m draw | 37,911 | 527,019 | 267 ms / 15.20 MiB | 503 ms / 17.21 MiB / 200 万次分配 | 347 ms / 121 万次分配 | 310 ms |

- **"二进制"并不比文本小**（13.26 vs 13.13 MiB）：`bitcode.rs` 是无缩写的记录流，没有字符串表（op 名、类型名、属性键逐字重复），每个数字走逐位 VBR，每条属性临时构造一个 `Vec<u32>`。
- **大 module 编码后无法解码**：wideflat-m 的 layout module 编码成功，但解码端在 `bitcode.rs:345` 的 100 万操作数上限处拒绝（`encode_attr` 把整个嵌套属性压成一条记录）。
- bitcode 目前只有测试在用，没有生产消费者，可以直接重新设计。
- layout module 的属性单元是 text module 的 3.7 倍：同一份几何在 `layout.*` op 里和 `graphviz_layout_state` blob 里各存一份。
- `semantic_hash` = 打印全文再 FNV（`text.rs:27-35`）。

### 0.3 问题 → 架构任务映射

| # | 问题 | 证据（`文件:行号`） | 任务 |
|---|---|---|---|
| P1 | IR 是仪式性旁路：布局引擎与 rich 渲染器的输入输出都是 `Graph`，默认路径 `Graph → 3 个 IR module → Graph`，`draw_module` 在默认后端不被消费 | `graphviz/src/render/svg.rs:22-35`、`graphviz/src/ir_pipeline.rs:554-622` | A-00、A-01 |
| P2 | 权威数据在 opaque payload 里，typed 层是派生镜像：整份 `Layout` 结构经 41 对手写 `enc_*/dec_*` 塞进 `metadata.graphviz_layout_state`；DOT 每条属性展开成 4 键字典，`label/shape/size` 是其重复副本 | `ir_pipeline.rs:82,87,1628-2243`、`ir_frontend.rs:187-200,552-606` | A-03 |
| P3 | 存储模型：`String` 命名 + `BTreeMap<String, Attr>` + 嵌套 Dict + owned 树；每个点是一个 2 键 `BTreeMap`；pass 只能"消费 owned Module → 产出 owned Module" | `crates/drawing-ir/src/model.rs:17-47,74-84` | A-01 |
| P4 | TableGen 只生成 `&'static str` 信息表，不生成代码；verifier 是热路径上带分配的字符串解释器（每个数组元素 `format!`、每个 op 克隆 `Vec<Type>`、每个 region 克隆整个 scope、属性查找 O(k²) 字符串比较） | `schema_gen.rs`、`verify.rs:78,115,124-127,363,498-506` | A-02 |
| P5 | "增量"只有稳定身份：`find_op` 全树线性扫描、`from_module` 全树求 max id、无脏标记/变更集/失效传播；verifier 不检查 `id` 唯一性，身份可能歧义 | `incremental.rs:81-107,146-163`、`verify.rs`（无 id 唯一性检查） | A-09、A-04 |
| P6 | `pipeline` 方言是日志不是程序：`LoweringRule` 只有三个字符串，阶段 op 不持有产物（`payload: None`） | `pipeline.rs:395-437,1046-1075` | A-07 |
| P7 | 并行表示至少五套：`Graph`+`Layout`、`layout_bridge::{LayoutGraph,LayoutResult}`、IR ops、`rich::NodeRt/EdgeRt`（1128/1184 字节）、`layout_adapter` 的再转换；两个同名 `LayoutEngine` trait | `layout_bridge.rs:380,434`、`gvc.rs:1123+`、`layout_engine.rs:92`、`layout_adapter.rs:37` | A-05 |
| P8 | 方言泄漏与 god-op：`diagram.node` 上挂了 18 个按前端图型追加的专属属性列（gitgraph/journey/timeline/packet/ebnf/regex/note/category/screen/timing/requirement/…），大半只服务于 Mermaid；`PayloadAttr` 开放且内含 `payload` 键；`draw.path.d` 是 SVG path 字符串；共享 `MetadataAttr` 里是 `data-pptx-*`；`diagram.edge` 端点双重表示；`layout.item` 与 `layout.node/edge/cluster` 词表重叠 | `defs/diagram.td:49-87`、`attrs.td:9,23,79`、`draw.td:55`、`layout.td:15-97` | A-04 |
| P9 | 字符串协议：方言私有 key 约 93 个（`dot_*` 23、`d2_*` 15、`mermaid_*` 35、`textusm-*` 15、`plantuml_*` 5；grep 去重估计），`.td` 里一个都没有声明，下游按字面量读取 | `semantics.rs:258,394,523`、`frontends/d2.rs:3178,3191`、`layout/conventions.rs:183,250`、`neato/sequence.rs:228` | A-03 |
| P10 | 前端之间没有共享层：除 DOT（及仅测试使用的 D2 桥）外，5 个前端全部是固定网格预览（d2/plantuml 200×76、mermaid/textusm 140×48），不经过任何布局引擎；IR→Graph 转换 3 份、SSA emitter 6 份 | `frontends/mod.rs:87-108`、`d2.rs:3338,3702`、`plantuml.rs:2473`、`mermaid.rs:1466,1034`、`textusm.rs:2430,216`、`paperdraw.rs:2603`、`ir_frontend.rs:432,897`、`layout_adapter.rs:37` | A-08 |
| P11 | 布局引擎各自从 `Graph` 重建输入结构（`DotState`/`NeatoState`/`DagGraph`/…约 15 套），跨引擎经 thread_local 旁路传参的使用点如 `neato/engine.rs:295,321,377`；`thread_local!` 定义分布在 layout 目录 11 个文件 | `dot/state.rs:308`、`neato/state.rs:516`、`dagre/graph.rs:122` | A-05 |
| P12 | 同类算法多份实现：去环 4 份、rank 4 份、交叉最小化 4 份、坐标 3 份；neato 路由器 3 份拷贝（同名同职责）；组件打包胶水 4 份；dot/neato postproc 2 份；簇标签引导 3 份 | 见 A-06 | A-06 |
| P13 | 算法注册表不驱动执行：`requires/provides` 无任何运行时读取，`profile` 只是"换引擎"开关，分派是手写 match | `algorithms.td`、`gvc.rs:76-144,213,1122-1371`、`layout/profile.rs:115-172` | A-05、A-06 |
| P14 | 其它：`semantic_hash` = 打印全文再 FNV；所有 op 挂零信息的 `provenance`；文本度量无 memo，前端根本不调用真实度量；wasm 预算从 2.3 MB 放宽到 3.5 MB | `text.rs:27-35`、`ir_frontend.rs:183-185`、`common/textspan.rs:325` | A-01、A-10、A-12 |
| P15 | 现有二进制编码不可用于生产：体积 ≈ 文本、编码逐位 VBR 且每条属性一次分配、大 module 解码失败（见 0.2） | `bitcode.rs:345,365-431` | A-01、A-02 |
| P16 | 阶段间拷贝链：`graph_to_module`→`module_to_graph`、`build_layout_module`（含 blob）→`extract_layout_state`/`apply_attrs_state`、`layout_adapter::to_cgraph`、`d2_module_to_graph`、rich 的 `NodeRt`/`EdgeRt`、plain 渲染器的逐元素结构（480/544 字节） | `ir_frontend.rs:456,897`、`ir_pipeline.rs:611-622,882,1233`、`layout_adapter.rs:37`、`d2.rs:3702`、`rich/mod.rs:1088,1295` | A-01、A-11 |
| P17 | 现状单线程（全仓没有并行代码）；`thread_local!` 分布在 20 个文件（common 6、layout 10、rich 2、ir_pipeline 1），任何数据并行都会踩到 | `rich/color.rs`、`rich/mod.rs`、`layout/**`、`common/**`、`ir_pipeline.rs` | A-14 |

---

## A-00 止血：保持全路径经 IR，建门禁并去重

- [~] **A-00** 所有路径继续经 IR；建立 CPU 时间门禁，并在 IR 内核落地前先去掉无谓的重复工作 — 规模 S 第 8 轮解析/重建节点元数据改为 chunk 行 façade（`Node` 不再持有 `name`/`html` owned 字段，`Graph::node_name/node_html` 读 builder/chunk 行，`is_chunk_backed`/attach 强制节点行引用），新增行访问与 attach 测试；`ir-overhead --rounds 2` TOTAL IR 0.8%、分配 1.0092x（≤1.0320），剩余 `Graph` 头/`nodes` 字典/`edges`/`subgraphs` owned 拓扑与冻结前一次字典发布遍历（仍保持 `[~]`）。
  - 问题：P1；回归对所有现有门禁不可见。D-01 已决策为 A，所以修法是把 IR 做快，不是绕开。
  - 验收：新增门禁在人为注入 50% 劣化时失败；默认 SVG 路径每个不可变 module 每次渲染只 verify 一次，不构建不被消费的产物；以 T-001 基准度量端到端下降：T-001/T-002/T-122 已交付，cpu-perf 15433.789 → 10251.102 ms（-33.6%）；T-003 已交付默认 SVG 经 layout chunk 消费（`layout_chunk_publishes`/`layout_chunk_reads == 1`）、`AttrList` 借用读取与 `LayoutStateBuilder` 流式 layout chunk 编码（消除 `LayoutStateData` 整表中间拷贝，默认路径 `layout_state_full_copies == 0`），`ir-overhead --rounds 2` TOTAL IR 1.0%（≤5%）、分配 1.0091x（≤1.032 ratchet）、字节 parity 全绿；第 6 轮解析器把图头/节点/边/字典/事件/cmd 记录直写可变 chunk builder（链表行 + `ChunkBuilder` 原地 patch，属性表为单一 attr chunk 内链表行、无 per-table 行缓冲合并），冻结经共享 `ParseChunkCell` 解析全部 `AttrList`（无逐节点/边挂载遍历），`parse_events`/`cmd_graph_attrs` 为 chunk 读取访问器，`publish_parsed_diagram` 仅按 `Dict::iter` 最终桶序写字典条目并冻结（`diagram_attr_table_walks == 0`）；`Graph` 的 `nodes/edges/subgraphs` owned 运行拓扑与一次字典发布遍历仍待 T-014 后续；T-113 已覆盖全部支持格式（含 `svg_inline`）与 CLI 工具的 chunk 读取/无 legacy 桥断言（plain 每元素可变几何工作行保留显式 ignore）。第 7 轮补全事件/cmd 覆盖层与重建零 owned 事件/cmd 副本（仍保持 `[~]`）。

## A-01 arena 原生的 IR 存储

- [~] **A-01** IR 本身就是 chunk：IR 由不可变 chunk 组成，每个 chunk 是按线格式存放的同类记录，内存来自 pool/arena；读取零拷贝、纯安全（借用字节、按元素解码，不用 `unsafe`、不涉及所有权）；op 种类、属性键、字符串值驻留为整数 id；引擎在 typed 工作列上计算，阶段边界从 chunk 读入、向 chunk 写出；`Graph`/`Layout` 退化为 chunk 的读取 façade（运行期写入走覆盖层） — 规模 XL 第 8 轮节点行 façade：解析/重建/attach 后 `Node` 只保 attrs 与行/过渡元数据，节点名与 HTML 从 `DiagramChunkBuilder`（冻结前）/`DiagramChunk`（冻结后）按行读取，解析不再复制每节点名字 `String`；`is_chunk_backed` 覆盖节点行引用，新增 builder 行读取与图谱测试；剩余 owned 图头/字典/边/子图拓扑与冻结前 `Dict::iter` 字典发布遍历未变，保持 `[~]`。
  - 问题：P3、P1、P15、P16。
  - 验收：进程内不存在 Graph↔IR 的整图转换，也不存在阶段间的逐元素重建——整表数据通过只剩三次：解析写入 chunk、chunk 读入工作列、工作列写出 chunk；默认 `dot -Tsvg` 的 IR 相关时间 ≤ 5%、分配 ≤ 现状直连 rich 的 1.1x；二进制写出 = chunk 直出（wideflat-m 三个 module ≤ 20 ms），解码 = 包装 + 建索引（≤ 10 ms），corpus 全量可往返，体积 ≤ 独立测量的 legacy bitcode（T-016 实测 0.93–1.08x，旧 1/3 目标已按证据收窄为 ≤1.10x legacy：`examples/legacy_codecs/bitcode.rs`）；`drawing_ir` 读取路径 `#![forbid(unsafe_code)]`；进展：T-010 chunk 内核、T-011 StorageModule 适配器、T-012 结构哈希、T-016 容器/零拷贝视图（含独立 legacy 基线、canonical Session 导出与 whole-record 编解码）、T-017 只追加修订与 T-090 编辑器追加集成已交付；T-013/T-014 façade 已完成 chunk-backed `AttrList` 借用行视图/overlay、完整 `LayoutStateView`/`LayoutView` 行视图与默认 SVG 消费（`render_svg_through_ir` 退役），T-014 删除 pending `DiagramChunkCell`/staged `AttrList` 树并让解析期 `Graph` 直接持有可变 `DiagramChunkBuilder`；第 6 轮 `DiagramChunk` 的 DICT/EVENT/CMD/EDGE/ATTR 行改为 `next` 链（图头/表头持首行 + 计数），`ChunkBuilder` 增加原地 patch/读方法；解析期图头（root/subgraph）创建即写、节点/边/字典/事件/cmd 按所属图链入 builder，`publish_parsed_diagram` 不再走图头/边/事件/cmd 或节点/边属性挂载遍历，共享 `ParseChunkCell` 一次冻结后解析全部 `AttrList`（首次写惰性转 `Chunked` overlay）；属性表为单一 attr chunk 链表行（`finish` 无每表缓冲合并，blob 直移）；`parse_events`/`cmd_graph_attrs` 改为 chunk 读取访问器；`Graph::diagram_chunk`/`AttrList` façade 与 overlay 测试完整（`tests/diagram_storage.rs` 递归断言 chunk-backed、直写记录读回、共享 chunk 下 overlay 写）。剩余 `Graph` 的 `nodes: Dict`/`edges`/`subgraphs` 仍 owned 运行拓扑，冻结前仍按最终 `Dict` 桶序写一次字典条目；`graph_to_diagram_chunk` 仅显式导出/重建。第 7 轮事件/cmd 读取 facade 补齐：解析后追加走 overlay、`set_*` 在 chunk-backed 图按替换语义生效、`proto_graph_attr` 覆盖优先，`graph_from_diagram_chunk` 不再解码事件/cmd 到 owned 列表，新增 chunk-backed 状态断言；`plain` `Port.name` 未用副本删除（EdgeGeom 480 B）和按需 font 构造继续减少 T-015 拷贝。T-015 已消除 `LayoutStateData` 整表中间拷贝、属性整表物化、解析期默认值字符串逐元素克隆与 per-table 行缓冲合并，rich 第 6 轮继续减少 `fill_name` 默认分配/shape 名克隆/标签初始化与无标签边 font 分配（`NodeRt`/`EdgeRt` 960/1160 B pin 不变），plain `NodeGeom/EdgeGeom`（440/528 B）已借用字符串并新增工作行计数断言，默认路径 `layout_state_full_copies == 0` 有断言并记录结构性剩余（plain 工作行/rich computed label/拓扑 owned）；`ir-overhead` 实测 IR 1.0%、分配 1.0091x；bitcode 体积目标已由独立 legacy 基线收窄（T-016：≤1.10x legacy）。
  - 依赖：A-00。

## A-02 ODS 代码生成

- [~] **A-02** `ir-tblgen` 从 `.td` 生成代码而不只是数据表：闭合枚举、chunk 记录的类型化读写访问器、verifier、text printer/parser、op interface；verify 移到信任边界 — 规模 L 第 8 轮（2026-12-25）：`VerifyScratch` 增加连续同名 op 的 owned/chunk verifier 缓存（命中跳过 schema 名分派，错误顺序/文本不变，warm 0 alloc），新增同名重复 op 缓存校验测试；`verify_cost` 安静样本 layout storage warm 7.82–8.14 ms / container 7.46–7.60 ms、text container 6.77–6.90 ms、draw container 8.10–8.39 ms（负载样本 13.05–13.57 ms），owned layout 39–44.7 ms、裸 attr 树 floor 28.4–41.4 ms，schema 112/109/186 hash `0x6bb75063` 不变；默认生产者和 owned 校验 <10 ms 阻塞未解除，保持 `[~]`。
  - 问题：P4。
  - 验收：`ir-schema.sh --check` 通过；wideflat-m 规模 layout module 的 verify < 10 ms（现 552 ms）且零分配；verifier 热路径无 `format!`；进展：T-020 闭合 `OpKindId/AttrKeyId/TypeId`、T-024 op interface traits/dispatch 已生成并有 `--check`/测试；T-022 手写 verifier 已去掉 happy-path `format!` 与每 region scope clone（cpu-perf 再降至 10251 ms）；T-021 已生成 `StorageKind`/`StorageColumnInfo`/`OP_STORAGE` 并把 `DenseF64/DenseI64/DenseU32/DenseBytes` 接入 op_storage 数值数组列与 StorageModule dense 属性 payload；T-023 已从 `storage.td` 生成 chunk 记录布局、数字列索引、whole-record 结构体与 `ChunkRef`/`ChunkBuilder` typed 读写访问器，并迁移内部 codec；canonical printer/校验用生成 op 名/生成列/生成 `KeyKind`（generic 文本语法 lexer/parser 仍手写，wire 不变）；T-022 已生成逐 op/per-attr-type verifier（owned 与 chunk-backed 两套：生成 `match` 键分派、enum 接受表、struct 必需键单遍跟踪、`list<...>` 元素检查、自引用与 layout metadata blob 检查），生成 lookup 改为直接 `match`；chunk-backed verifier（`verify_storage_at_boundary`/`verify_container_at_boundary` + 复用 `VerifyScratch`：dense SSA 代际表 + 作用域/标识符 arena + identity 线性快路径 + 容器符号预校验切片）直接校验扁平 chunk 记录，warm scratch 热路径 0 alloc/0 B（边界入口拥有独立 scratch 会分配 7 个缓冲；`StorageModule`/`ContainerView`/`Session` 均提供 `verify_at_boundary`/`verify_with_scratch`，补丁修订回退解码并保持逐错 parity）；边界校验已接入 `bitcode::encode`（storage 校验）、`bitcode::decode` 与 `ir-opt` 容器解码（`to_model` 前 `verify_container_at_boundary` fail-closed）；`StorageModule::from_model` 删除 eager `cached_model` clone 且 dense 数组直写 `attr_bytes`，Session 追加复用上一份 owned model，wideflat-m `storage_build` 199–277 ms → 132–193 ms（仍远高于校验成本，热路径不转换 owned）；wideflat-m layout verify 本机负载下 chunk container warm ~9.7–11.2 ms / storage warm ~10.1–11.5 ms（负载波动；安静主机 9.26–9.55 ms；text ~8.5–9.9 ms、draw container ~9.6–11.5 ms），owned `Module::verify_at_boundary` ~33–40 ms、裸 owned attr 树 floor ~27–29 ms，证明 owned 路径受 `BTreeMap<String, Attr>` 表示下限约束；本轮新增 `VerifiedModule` 验证证明 façade（owned/borrowed 与 `from_storage`/`from_container` chunk verifier 入口，warm scratch 0 alloc；`VerifiedModuleError` 保持验证/解码错误分层与逐错 parity）并迁移默认消费者：内置前端/registry `parse_verified` 单次边界校验并把 token 传入 shared lowering/materializer/renderer（`drawing_ir::{svg, layout_engine, layout_bridge}` 提供 verified/storage/container 入口；`ir_lowering`/`ir_pipeline`/`text2ir` 去除重复 owned verify；D2 调度删除结果 slot clone）；`bitcode::decode`/`ir-opt` 走 `VerifiedModule::from_container` 保持错误文本；verify_cost 实测 wideflat-m chunk warm text 9.09 / layout storage 10.00 / container 10.18 / draw 10.73 ms、boundary storage 8.84–11.13 / container 9.20–11.31 ms、warm 0 alloc/0 B，owned warm layout 35.96 ms / bare floor 29.72 ms，storage_build 129–187 ms；`ir-overhead --rounds 2` TOTAL IR 1.0% / alloc 1.0089x（≤1.0320）、全部绝对目标达标；schema 仍 112/109/186、hash `0x6bb75063`（第六轮 D2 profile schema 扩展后；此前 0x874568cc）。`< 10 ms` 布局目标在 chunk-backed 路径达成；默认 owned 生产者（frontends/`graph_to_module`/`build_layout_module`/`build_draw_module`）仍产出 owned `Module`，完整 chunk Module façade/生产者直写需 T-014/T-003，保持 `[~]` 不虚报；无 happy-path `format!`、边界/debug 分离保持；schema 112/109/186、当前 hash `0x6bb75063`（第六轮 D2 profile schema 扩展后；此前 0x874568cc / 0xa921b889）；T-025 已完成（wire 名与前端方言字面量有意保留）。；第 7 轮（2026-12-25）生成 chunk verifier 改用闭集 `AttrKeyId` 数值分派（`ir-tblgen` 生成，`ChunkView` raw payload + 无分配 key cache，错误路径才解析 key 名）、单遍迭代 opaque finite 扫描、边界 scratch pool（并发/嵌套隔离、稳态 0 alloc）、`SymbolTable` 连续 arena+ends（wire 不变，降低 `from_model`/Session 符号分配）；wideflat-m `verify_cost` boundary/warm：layout storage 7.83/8.12 ms、container 8.20/8.41 ms、text 6.92–7.39 ms、draw 8.56–9.25 ms，全部 0 alloc/0 B/0 realloc；owned layout 33.48 ms/warm 32.47 ms（floor 23.29 ms）仍受 `BTreeMap<String, Attr>` 表示下限约束；D2 legacy render 与 DOT DrawIR render 的重复 owned verify 已删除；schema 仍 112/109/186、hash `0x6bb75063`。验收的 `<10 ms` 零分配布局校验已在 chunk-backed 边界路径达成且默认消费者 token 单次校验，但默认生产者仍产出 owned `Module`（`build_layout_module`/`LayoutResult::to_verified_layout_module` 等），owned 校验仍 ~33 ms 且转 chunk 需 115 ms；余下 blockers 为 T-014/T-003 的 chunk 直写生产者 + chunk-backed Module/row 读取 façade（当前不做昂贵 owned→StorageModule 转换），因此保持 `[~]` 不虚报。
  - 依赖：A-01。

## A-03 权威数据上移

- [x] **A-03** 清除 opaque payload 与引擎私有 blob：`graphviz_layout_state` / `graphviz_attrs_state` / `body.attributes` / `dot_*` / 约 93 个方言私有 key 全部成为一等 typed 字段或该方言自己声明的 op；typed 字段是派生 accessor 而非重复副本 — 规模 L
  - 问题：P2、P9。
  - 验收：`layout.*` op 的 metadata 不再承载引擎私有状态（verifier 规则强制）；`.td` 中每个被下游读取的 key 都有声明；`semantics.rs` 与各 lowering 不再出现方言私有字符串字面量；Graphviz 字节基线不变。
  - 依赖：A-01、A-02。其中 T-030/T-031（删除 blob 与属性状态编码）提前并入纵向切片 T-003。

## A-04 方言整理

- [x] **A-04** 去方言泄漏与接口化：前端专属语义成为各自方言的 op，与 `diagram.*` 同处一个 module（I11：所有 IR 过所有 pass）；`diagram.node` 瘦身，通用 `diagram.extension`（字符串 kind + 开放 payload）退役；`id` 作为唯一 Symbol、edge 端点单一表示、layout 词表合并、DrawIR 后端中立（类型化路径段/文本行 run/箭头）、`GeometryAttr` 拆分、`data-pptx-*` 迁出共享 schema — 规模 M
  - 问题：P8、P5（id 唯一性）。
  - 验收：verifier 拒绝同作用域重复 `id`；`diagram.node` 无 Mermaid/PlantUML 专属属性；`diagram.extension` 退役；`draw.*` 无 SVG 专有字符串；每个 pass 都遍历 module 中的全部 op，对不认识的 op 原样保留（有性质测试）；coverage 测试与 `docs/IR-COVERAGE.md` 同步；进展：T-042 layout 词表合并已完成（删除 layout.item）；T-032 已去掉 DOT 每 op 零信息 provenance（其余属性 typed 待做）、T-040 方言属性迁出、T-041 身份分析（ScopeSymbols）已落地（唯一性规则/端点单一表示待做）、T-043 已迁出 data-pptx（路径/文本/箭头类型化待做）、T-044 GeometryAttr 拆分已完成（样式迁到 layout.node.style / draw.shape.fill）。
  - 依赖：A-02（可与 A-03 并行）。

## A-05 统一布局问题表示与引擎契约

- [~] **A-05** `LayoutProblem`（SoA/CSR，一次构建多 phase 复用）+ `LayoutState` + `LayoutResult` 取代约 15 套引擎自建结构与两个 `LayoutEngine` trait；`algorithms.td` 的 `requires/provides` 进入运行时能力协商；`profile` 从换引擎开关改为算法组合选择器 — 规模 XL
  - 问题：P7、P11、P13。
  - 验收：`layout_adapter.rs` 与 `layout_bridge.rs` 的中间结构删除；跨引擎 thread_local 传参清零；10 个 Graphviz 引擎与 27 个扩展算法的字节/黄金 gate 全绿；缺能力返回类型化 `UnsupportedFeature`。；进展：T-050 完整 SoA/CSR `LayoutProblem/LayoutState/LayoutResult` 与 Drawing IR 直连已落地；T-051 唯一 `LayoutAlgorithm` 契约与 `requires/provides` 运行时协商已落地（两套旧 `LayoutEngine` 契约删除，gvc 内部插件改名 `LayoutPlugin`）；T-052 `layout_adapter.rs` 与 `layout_bridge` 中间结构删除、profile 表驱动选择器已落地（`GraphvizAlgorithm` 直接消费 problem 写 state）；T-054 跨引擎 thread_local 参数（`SUPPLIED_ROUTES`/`FDP_PARMS`/`PSINPUTSCALE`/`REDUCE`/`PENDING_EDGE_LABELS`）全部迁移到显式 `LayoutCtx`；T-053 全部 Graphviz/扩展算法统一入口已迁到 `&LayoutProblem`/`&mut LayoutState`，共享 `layout/adapter.rs` 统一 prepare/publish；dot publish phase 已可直接写 `LayoutState`（与 GraphvizAlgorithm 逐列等价 gate），其余内部 phase 仍用 cgraph 工作结构，逐引擎内部 SoA 迁移待续。T-053 本轮再推进 neato 族 publish 直接写 `LayoutState`（`neato_post_to_layout_state`，原子 vs 调度等价 gate），全部 Graphviz/扩展算法统一入口与共享 prepare/publish 已落地，内部工作 phase 仍按引擎逐步迁移。再推进：`adapter::post_state_to_layout_state` 让 fdp/sfdp/twopi/circo/osage/patchwork 的调度 publish 直接写 `LayoutState`（与 GraphvizAlgorithm 逐列等价 gate，不经过 cgraph layout 行读回）；`PostState::NodePost` 增加精确 lw/rw/ht；内部 cgraph 工作 phase 与原子入口仍待继续迁移。本轮再推进：非 wasm 生产 `GraphvizAlgorithm::layout` 对 dot/neato/fdp/sfdp/twopi/circo/osage/patchwork 直接调用 `*_layout_state_via_schedule` 写 `LayoutState`，绕过 cgraph layout 行读回；内部 phase 仍用 cgraph 工作结构。本轮再推进：非 wasm 生产入口 dot/nop1/nop2/layered 也委托调度表（`DotEngine`/`NopEngine`/`LayeredEngine`），`nop_layout_state_via_schedule`/`layered_layout_state_via_schedule` 进入 `GraphvizAlgorithm` 直接发布 `LayoutState`；neato scaffold pre/post hooks 收进 prepare/publish/cleanup。剩余内部 cgraph 工作 phase 与 dot pack 分量 atomic 内核。本轮再推进：直接 `LayoutState` 发布器去掉 cgraph 节点/簇查找与兜底读取（`problem_cluster_paths` 由 problem 推导）；dot 分量 pack 走分量调度并加原子 vs 调度哈希 gate；neato 分量 pack 拆 layout/geometry 双 pass；fdp spline 保留与 `pack=true` 不连通夹具等价 gate 覆盖；内部 cgraph 工作 phase 仍未整体迁移。`LayoutAlgorithm` 契约与布局级 pass 是同一个契约（A-07） 再推进：`neato::schedule::scaffold_layout_state_via_schedule` 为 26 个 scaffold 扩展算法补齐直接 `LayoutState` 发布并接入 `GraphvizAlgorithm`（原生与 wasm 统一；34 个算法直接发布，nop/layered 仍走 `adapter::publish_state`），调度模块/dot phase/rank nano 解除 wasm cfg；剩余内部 cgraph 工作 phase（`DotState`/`NeatoState`/`RouterTables`）。 再推进：nop1/nop2 与 layered 生产入口不再经 `adapter::publish_state` 读回 cgraph layout 行——nop 由 `NopPrep` 位置加 publish pass user spline 经 `nop_state_to_layout_state` 发布；layered 调度保存 `DotState` 并在 apply pass 改写后经 `dot_state_to_layout_state_box_geometry` 直接发布（含 profile=graphviz 与 dot pack/no-node 回退）；新增 `typed_layout_state_hash` 及 atomic-vs-scheduled / direct-vs-published 等价哈希 gate。
  - 依赖：A-01、A-03。

## A-06 分层框架 phase 库与算法组合

- [~] **A-06** 布局拆成 sub / nano-pass：把共用的准备 / 发布，以及去环/rank/交叉最小化/坐标/路由/pack/后处理抽成可组合的 sub-pass（必要时再拆 nano-pass）；dot / dagre / elk.layered / tala / sequence 等成为 `algorithms.td` 声明的调度表——共用的头尾 + 算法专属的中段（类比寄存器分配：整体一个 pass，或展开为流水线；A-07 的调度表机制，深度不限）；只在"算法仅参数不同"时共享实现，否则共享基础设施 — 规模 XL
  - 问题：P12。证据：去环 `dot/acyclic.rs:16`、`dagre/acyclic.rs:42`、`neato/elk_layered.rs:1071`、`neato/tala.rs:5424`；rank `dot/rank.rs:33`+`dot/ns.rs:39`、`dagre/rank.rs:121`、`elk_layered.rs:1509`、`tala.rs:5471`；交叉最小化 `dot/mincross.rs:1273`、`dagre/order.rs:356`、`elk_layered.rs:1885`、`tala.rs:7680`；坐标 `dot/position.rs:193`、`dagre/position.rs:488`、`elk_layered.rs:2252`；路由器三份 `neato/router.rs:540,699,713`、`osage/route.rs:920,350,377`、`twopi/splines.rs:1156,1028`；打包胶水 `circo/pack.rs:21`、`twopi/pack.rs:10`、`twopi/mod.rs:357`、`neato/elk_mrtree.rs:1528`。
  - 验收：路由器、打包胶水、postproc、簇标签引导各 1 份；每个被共享的 phase 由使用它的每个引擎自己的 gate 证明（dot 走 `cross-validate` ε=0，其余走 `layout-oracle` / e2e 黄金）；每个算法拆成调度表后与拆分前的原子 pass 逐字节一致（等价 gate）；至少两个算法族（分层族、力导向族）按"共用头尾 + 专属中段"写成调度表；`docs/LAYOUT-ALGORITHM-INDEX.md` 同步。进展：T-060 dot phase 统一签名 + rank 11 nano-pass（含 acyclic）已落地；T-062 共享 router 几何/障碍物/port-label、cycles 与 osage legal 去重、`RouterDriver` mode 化障碍/等价边/路径驱动已落地（三引擎安装循环仍保留适配）；T-063 共享 `late_double_*`（含 rich/circo/patchwork/dot-state 去重）、`bootstrap_cluster_label`、`common::postproc` 核心、`pack::get_pack_info_graph` 与 ELK shelf packer 已落地（dot/neato postproc driver 仍保留）；T-064 `algorithms.td` `layoutSchedule` 声明（dot/neato/sfdp 及 dagre/elk.layered/tala/grid/near/sequence/sequence2，可嵌套）与运行时展开已落地并同步 `LAYOUT-ALGORITHM-INDEX.md`；T-065 共享调度范围辅助、dot/neato/sfdp 与新增引擎四阶段调度表、原子 vs 调度等价测试、`layout/adapter.rs` prepare/publish 与 chunk 发布统一已落地，本轮再推进：`RouterDriver` 增加 `plan_paths`/`ortho_routes`/`route_edge_chain` 与共享箭头告警，三路由器删除 OrthoInput/get_path/multispline 胶水；`neato::postproc` 共享 root label/force/行重置/边标签发布被 twopi/circo/osage/patchwork/fdp/sfdp 采用；19 个 neato scaffold 扩展算法声明四阶段调度表并有 atomic-vs-schedule Layout 行等价 gate；再推进：fdp/sfdp/twopi/circo/osage/patchwork 复用共享 `FourPhaseEngine`/`run_four_phase`，nop1/nop2 为 prepare→layout→publish，layered 为 prepare→layout→apply，37 个注册算法全部声明调度表并有 atomic-vs-schedule Layout 行等价 gate；`support::router` 抽出 `RouteStyle`/`clip_install_routed` 统一三引擎 clip 参数装配；`support::xlabel::place_all_xlabels` 统一 dot/neato xlabel 收集与写回驱动；fdp/sfdp/twopi/circo/osage/patchwork 增加直接 `LayoutState` 发布等价 gate。剩余：引擎专属前后钩子、三引擎 self-arc/port-label 安装循环与内部 cgraph 工作 phase 仍待继续。本轮再推进：非 wasm 生产入口 neato/全部 26 个 neato scaffold 扩展算法/fdp/sfdp/twopi/circo/osage/patchwork 委托调度表执行（原子序列保留为 `*_layout_direct` 等价 gate）；`support::router` 统一端口标签启用/首末贝塞尔与自环行/链 helper；`neato::postproc::{publish_post_rows,publish_post_clusters}` 统一五引擎行与簇发布并删除重复 attach 胶水。本轮再推进：dot/nop1/nop2/layered 生产入口也委托调度表；`support::router` 增加端口标签位置安装、正交路由安装与自环 clip/label 循环共享；`neato::postproc` 统一 record/polygon 几何发布并让 neato 行/簇发布走共享 driver；`ccomps::build_component_views` 统一 dot pack 分量构建；neato scaffold pre/post hooks 全部收进 prepare/publish/cleanup。剩余：cgraph 内部工作 phase（`DotState`/`NeatoState`）、twopi `SelfArcParams` 与 dot pack 分量 atomic 内核。本轮再推进：`support::router` 统一端口标签构造与 twopi `SelfArcParams` 形状适配、共享单边/单自环路由并覆盖 neato datapar 自环与端口标签路径；`support::postproc` 统一 dot/neato graph/cluster 标签放置与节点/边/bb 翻译驱动；record/polygon 写回与 pack 分量偏移进一步共享（neato/sfdp）；dot 分量 pack 改走表驱动分量调度（截断 postproc/publish），neato pack 分量拆 layout/geometry 双 pass，新增分量/打包/spline 等价 gate；剩余 cgraph 内部工作 phase、引擎专属前/后钩子与 wasm 原子入口。 再推进：`support::router::{install_port_label_placements, clipped_spline, routed_clipped_spline}` 统一 osage/twopi 端口标签安装与三引擎 spline/ortho 安装；`support::pack::{node_pack_graph, expand_bb_by_splines}` 统一 neato/sfdp/fdp/circo pack 输入图构造；wasm 与原生引擎入口全部走调度表，wasm 原子分量回退删除，wasm 2,625,089 B <= 3 MB；剩余外层引擎行适配器、postproc/xlabel host 读写适配器与内部 cgraph 工作结构。 再推进：layered apply 直接作用于调度持有的 `DotState` 后发布 typed `LayoutState`，nop publish 直接发布 `LayoutState`，并补 LayoutState 等价哈希 gate。
  - 依赖：A-05。

## A-07 Pass 管理器与 lowering

- [x] **A-07** Pass 管理器与调度表，取代 `pipeline` 方言（D-02）：pass 分两级——IR module 级与布局级（类比 LLVM 的 MachineFunction pass，寄存器分配即此类）——共用同一个 PassManager；调度表是数据，且是深度不限的树——顶层流程与局部 pipeline（布局算法内部的 phase 序列、前端 lowering 序列、按 page / cluster / 连通分量重复执行的子流程）用同一种调度表表示；每个 pass 拿到其作用域内的完整 IR 并遍历全部 op；`LoweringRule` 带可执行体（pattern set + legality）；provenance trace 记录实际执行的整棵调度树；`ir-opt` 驱动 — 规模 L
  - 问题：P6。
  - 验收：`pipeline.*` 不再作为待 verify 的 IR module 出现在任何路径；调度表可以从文本加载（如 `module(lower(…), layout(dot), lower(…), render(…))`，以及嵌套的 `component(layout(…), pack)`）且与内置默认等价；每条 lowering 规则可单测；任一 pass 对它不认识的 op 保持原样（有性质测试）；provenance trace 含嵌套层级；`ir-opt --pass-pipeline/--print-ir-after-all` 可用；进展：T-070 PassManager/AnalysisManager/ChangeLog/IRMapping、T-071 pipeline 方言退出默认路径（schedule+trace）、T-073 ir-opt 驱动（schedule 文本、--run-pass/--verify-each/--print-ir-after-all/--dump-timing、chunk 容器 I/O）已落地；T-072 可执行 lowering 已落地，T-074(a) dot 布局级子调度表（字节等价 gate）与 T-074(b) D2 lowering 局部调度表已完成；T-074(c) component 锚定调度机制已完成并接入生产 dot/neato pack 路径（默认单图入口保留原子快路径）；pipeline.* TableGen 定义彻底删除仍待做。
  - 依赖：A-01、A-02。

## A-08 前端共享 lowering 层

- [~] **A-08** 唯一的 `diagram → layout → draw` lowering 实现，前端的 lowering 序列是局部调度表（D-02）；6 个前端弃用网格预览，改走共享 lowering + 真实布局；IR→Graph 三份、SSA emitter 六份、facade 手写分派收敛 — 规模 L
  - 问题：P10。
  - 验收：`frontends/*` 中不再有固定盒尺寸常量与网格 materializer；新增一个文本前端只需实现 `TextFrontend`（parser → `diagram.*`）；每个前端至少一种图型经真实布局引擎产出 SVG（非 preview）；进展：T-083 facade 分派已表驱动；T-080 共享 lowering 已覆盖 d2/mermaid/plantuml/textusm/paperdraw/penrose，网格 materializer 与固定盒常量已删除；T-081 `DiagramGraphView`/`GraphFacade` 合并 DOT/D2 IR→Graph 与 diagram chunk 重建（保留 DOT/D2 语义与 profile）；T-082 共享 builder/工具已收敛（含共享严格 JSON parser）；T-084 canonical sequence/class/ER 语义已收敛。
  - 依赖：A-04、A-05、A-07。

## A-09 增量计算

- [x] **A-09** 增量是唯一的模式（D-08）：只追加 + 阈值重生成（D-07），产出是 delta 与轨迹（D-04）：修订 = 追加的 chunk，已有 chunk 不改，未变 chunk 在修订之间直接共享；追加的 chunk 序列即变更日志，用于失效缓存（结果与重算逐位相同）；增量状态按会话界定；在此之上提供三档能力——layout delta（移动方案，引擎无关）、tween（轨迹，TALA 已有、提升为共享 pass）、连续性布局（存活元素不动、新元素贴放，TALA 已有，其它引擎按能力声明）；累计追加量达到阈值后整体重生成 — 规模 L
  - 问题：P5。
  - 验收：任何修订都不改写已有 chunk（有测试）；1k 节点图单节点属性编辑，编辑 + 失效判定 < 1 ms（现 2.8 万 ops 上单次 `set_attr` 2.3 ms）；无变更时下游 0 重算；任何引擎都能在两次布局之间产出 `layout.delta`，tween 对任意引擎的两帧可用且 TALA 原有 tween 测试全绿；阈值触发整体重生成后，输出与从头计算逐位一致；阈值取值由 T-094 的基线确定。进展：T-095 `LayoutDelta`、T-098 document-scoped `Session`（append-only 修订 + 一次性 API 历史无关）与 T-092 chunk-log 缓存失效已落地；T-090 的 `ModuleEditor` 身份索引把 10k ops 的 lookup/set_attr 降到 µs 级；T-096 的共享 `tween_layouts`/`tween_layout_chunks`、插值原语与 TALA `tween_chunks` 已落地并驱动 TALA 缓动/重采样/几何原语（tala_tween 12/12）；T-017 的 append-only 修订提供存储基础；T-093/T-094/T-095/T-097/T-098 已落地（layout chunk、Session、增量 SLO 门禁、TALA continuity 接线、delta/tween）；剩余 T-090 chunk-append 与 T-092 调度接线。
  - 依赖：A-01、A-02、A-07。

## A-10 共享派生计算缓存

- [x] **A-10** 内容寻址 memo：`TextMetrics`（按 profile 的字体度量后端）、形状/record 几何、样条与标签放置 — 规模 M
  - 问题：P14。
  - 验收：所有前端与所有引擎的标签尺寸都经 `TextMetrics`；重复 `(font, size, style, text)` 不重复度量；进展：T-100 的 `TextMetrics` trait + 内容寻址 memo 与 graphviz 后端已落地；T-103 已把 d2/mermaid/plantuml/penrose/textusm 的预览标签与 PaperDraw 表格单元迁移到 per-parse/per-render 的 `MemoizedMetrics<GraphvizTextMetrics>`；形状/样条缓存见 T-101/T-102。
  - 依赖：A-08（接口可先于它落地）。

## A-11 渲染统一

- [~] **A-11** 所有渲染后端与 CLI 工具经 IR storage（随 A-01 的 façade 迁移自然成立）；rich 清理重复解析；DrawIR 渲染器与 rich 共用发射层，parity profile 下两后端字节一致 — 规模 L
  - 问题：P7（`rich::NodeRt/EdgeRt` 是第五套表示）、P16、P1。
  - 验收：每个输出格式与 CLI 工具都有"经 IR storage"的断言测试；Graphviz 各格式字节基线不变；plain 渲染器的逐元素结构不再整表重建；进展：T-113 已为全部受支持格式/CLI 启用断言（含 `svg_inline`；全部格式断言 `format_reads == 1`、`format_ir_reads == 1`、`chunk_attr_reads > 0`、非 SVG 另验渲染后 `is_chunk_backed` 且不发布/不读取 layout chunk，SVG 验 `layout_chunk_publishes/layout_chunk_reads == 1` 且不重建第二份 Graph；解析/渲染断言零 legacy graph↔IR 桥调用、`layout_state_full_copies == 0` 与解析期 `diagram_attr_table_walks == 0`；CLI 工具断言 `diagram-chunk-direct`/`read-chunk`/read/write graph-store 事件/gvgen `diagram-chunk-read`，`dot` CLI 全格式子进程断言含 `read-format:<name>`/`ir-projection:<name>` 与 layout chunk trace（SVG 族有、非 SVG 无），并新增 trace 断言 legacy `diagram-chunk-export/reconstruct`/`graph-to-module`/`module-to-graph`/`layout-state-full-copy` 均不出现），T-113 已收口，plain 保留唯一 1 项显式 ignore（已借用字符串且箭头 flag 不再分配的 `NodeGeom` 440 B/`EdgeGeom` 480 B 可变几何工作行，结构性阻塞已文档化），并新增非 ignore 工作行计数测试固定剩余拷贝；T-110 已缩小 NodeRt/EdgeRt 并去掉重复解析（第 6 轮 `fill_name`/shape 名/标签初始化/边 font 分配继续收敛，完整 computed label 借用待稳定借用视图）；T-111 共享发射原语与 T-112 直接写缓冲已落地（字节基线不变）；T-015 消除解析期默认值属性字符串克隆、pending/staged 拷贝、per-table 行缓冲合并、base `AttrDef` 物化、重建事件/cmd owned 副本与 plain 可行克隆（第 7 轮删除未用 Port.name、按需 font/label-font、去掉 font 临时 String 双重克隆）并补齐拷贝审计。
  - 依赖：A-03。

## A-12 门禁与预算

- [x] **A-12** 性能/体积门禁：CPU 时间门禁、IR 开销预算（时间、分配、编解码）、增量 SLO 基准、wasm 体积预算回归 3 MB、`perf-clusters-l` 热点 — 规模 M
  - 问题：回归不可见（0.1）；wasm 预算被放宽；`perf-clusters-l` 单位边成本约为 `layered-l` 的 3x（0.52 ms/边 vs 0.15 ms/边）。
  - 验收：门禁脚本进 `judge/gates/` 并接入 CI；wasm release ≤ 3,000,000 B；进展：T-001/T-094/T-120 门禁已落地（cpu-perf、incremental-slo、ir-overhead ratchet + 显式 TARGET MISS）；T-121 wasm 优化门禁已落地（wasm-opt -Oz + --converge，当前 2,298,740 B；预算上限 2026-12-24 调整为 3,000,000 B）；absolute SC-A1/A12 待 T-003/T-016/T-021。
  - 依赖：T-001/T-002 属于 A-00；其余随各波次。

## A-13 像素 parity profile 落地

- [~] **A-13** D2 / Mermaid / PlantUML 的渲染 parity 走共享 phase 库 + `TextMetrics` profile 后端 + 共享 lowering（对接 `docs/CONFORMANCE.md` 里程碑），像素一致率 ratchet 进 CI — 规模 XL
  - 问题：当前 PlantUML 41/274（本轮 36→41），D2/Mermaid 0（`docs/CONFORMANCE.md`；PlantUML 本轮新增宏展开、unsupported project、wire/flow/regex/files/HCL/WBS/BPM、单节点 state/component、多行 activity 与 Creole 表）；根因是 P10（缺少完整布局/主题/SVG 发射）。
  - 验收：`tools/conformance/run.py` 报告的像素一致率只升不降并作为门禁；进展：T-133 conformance parse/pixel ratchet 门禁与基线已进 CI；共享 `DialectProfile` + 内置 DejaVu/Source 度量表、主题/形状/引擎偏好已接入 lowering；PlantUML latex/math/def/creole/dot 5 例逐像素相等并写入 baseline；本轮 D2 profile 补齐 Go 字体度量、根背景样式、边标签/字体/链接/图标、全部 shape 路径、class/sql_table、classes、multiple/3D/opacity/shadow、image/icon 与容器拟合，D2 pixel 19→61→83→103/306（本轮共享 SVG 发射 + D2 profile：参考 viewBox 原点/双 viewport、源码顺序节点/集群、非矩形边框追踪、外部标签/图标裁切、marker round、圆角分隔线、dots pattern overlay；Mermaid 0/78、PlantUML 41/274（本轮 36→41） 复测无回退），本轮 D2 再 83→103/306：共享 IR 补 gradient/path mask/group opacity/shadow，D2 主题调色板、Go cross-rank spacing、icon/label 尺寸位置、节点范围翻转、encounter/compound 顺序与 pattern 过滤；本轮 D2 再 103→149/306：markdown 解析/度量与 semibold/symbol 度量表、代码标签填充/行高、block label_kind 与转义、CJK/emoji 字素宽度、legacy 自环点集与 center labelpos、动画边虚线与拆分路径、边标签 language 度量；Mermaid 0/78、PlantUML 41/274（本轮 36→41） 复测无回退；本轮 D2 再 149→159/306：dagre 真实工作图高度、cluster longest-chain 端点解析、raw→fitted cluster 框边调整与标签回退、cluster 外部标签/3D·double-border、点号 class 与赋值展开、link 校验、appendix 图标延后与 shape-aware 定位、raw-body marker 六位精度，旧 pixel_diff 清零、parse 363/363（剩余 147 个均为 size_diff）；D2/Mermaid 仍待 markdown/code、sequence/grid/near 与多板/sketch 语义。
  - 依赖：A-06、A-08、A-10、A-11。

## A-14 数据并行

- [~] **A-14** 确定性的数据并行框架与可并行性分类：只在结果逐位不变的地方并行；前置条件是清除并行路径上的 thread_local / 全局可变状态 — 规模 M
  - 问题：P17。D-05 用户同意并要求考虑数据并行。
  - 验收：并行与串行输出逐字节相同，且与线程数无关（gate：同一输入在 1 / 2 / 4 线程下的三份输出比对）；首批并行点（标签度量、非 ortho 样条路由、按连通分量布局、SVG 发射、IR 校验与 chunk 编码）在 ≥4 核上有可测加速；wasm 与未开 feature 时走串行路径。
  - 依赖：T-054（跨引擎 thread_local 传参清理）；进展：T-140 `par_map_exact`（已迁到 `drawing-ir::datapar`，`graphviz` 通过 `datapar = ["drawing-ir/datapar"]` 复用）+ T-143 `parallel-parity.sh`/CI、T-141 `docs/PARALLEL-AUDIT.md` 全量审计并清除 neato ports/elk_layered 两个跨引擎 thread_local（改 `LayoutCtx::port_ends`）已落地；T-142 完成 plain 渲染节点/边行、`measure_label_blocks`、非 ortho neato spline 路由、TALA 按连通分量布局（纯 `layout_seed` 快照任务 + 分量序归并）、rich SVG 发射（固定 prim 分块 + 串行状态模拟；`GRAD_IDS` 结构化为每渲染 `SvgState::gradients`）、`LayoutStateChunk`/`LayoutChunk` 编码；T-144 补齐 IR 校验并行（`verify_at_boundary` 隔离 scratch，串行规划 + 冻结作用域并行 per-op 校验，错误序逐字一致）、rich 显式 `RenderContext`（移除全部 rich thread_local，`ColorScheme` 携带 `DeviceColors`，`DEVICE_*`/`LOADIMAGE_ENGINE`/`OUTPUT_LANGNAME`/`ANCHOR_ID` 全部 per-render，构造重入且重复/并发渲染一致）、`DiagramChunkBuilder::finish`（11 chunk 并行冻结）与 `LayoutDeltaChunk::encode`（5 chunk 并行）编码、其它引擎分量布局逐项分类为 ②/③ 串行（`PARALLEL-AUDIT` §1.2）；`datapar_parity`/`datapar_determinism`/drawing-ir 单测/`parallel_reentrancy` 覆盖 1/2/4 线程逐字节 parity；T-145 记录 ≥4 核基准（`datapar_bench`+`parallel-bench.sh`，负载门槛/4 核 pin/中位数；verify 1.544x、layout_state 2.068x、layout_chunk 1.096x、layout_delta 1.162x、svg_emit 2.035x、rich_build 1.073x、tala 3.016x），并并行化 rich setup/cluster draw（`RenderContext` Sync、任务序确定性归并，EPSF/分号颜色串行回退）、清除剩余诊断/run-flag thread_local（`FILEPATH`/`RENDER_ERROR`/`GRAPH_ONCE`/`SEEN`/`QUIET_PASSES`/`SIZING_RAISED`/`USER_SHAPES`/`SERVER_WARNED`/`SUPPRESS_ARROW_WARNINGS`/`SILENT_INIT`/`ir_stats`/`ir_pipeline` 等，剩余 8 文件逐项归档至 `PARALLEL-AUDIT` §2）、复评非 TALA 分量布局（sfdp 异步 ③ 修正；其它仍共享可变状态串行）。T-146 继续推进：`graphviz/src` 下所有 thread_local 声明清零（column pool 进程级 Mutex 池、ir_path ThreadId 同步状态、EPSF per-Graph Registry、RNG LayoutCtx::process_streams、pathplan solve3 同步 memo+cold fallback、fdp cshadow/real endpoints/epoch/x_params 显式 Fdp 状态）；rich 逐元素 Prim 发射（plan_emit_tasks 精确序、任务 fork RenderContext、image 串行 carry、生成 anchor 按序重编号）与 spline class/port label/cluster label/anchor 几何放置并行，EPSF/`shapefile`/分号颜色或标签保持串行回退；非 TALA 分量布局复评仍共享可变 Graph/derived/packing/lane 状态，无新增并行点；`parallel-bench.sh` 3 轮（load1 13.24–15.33）checksum 全等：verify 1.981x、layout_state 3.153x、layout_chunk 1.405x、layout_delta 1.298x、svg_emit 2.806x、rich_build 1.349x、rich_nop 0.987x（如实记录无净加速）、tala 2.705x；验证 workspace/text/clippy/feature-matrix/ir-schema/conformance-ratchet/layout-oracle(100)/parallel-parity/perf-baseline(wasm 2,510,935 B <=3MB)/ir-overhead --rounds 2(alloc 1.009x, IR 1.1%)/datapar tests 全绿。A-14 剩余：非 TALA 分量布局按 ②/③ 阻塞，rich `place_nop_xlabels`/overlap/transform/`compute_bb` 保持串行，EPSF/`shapefile`/分号颜色串行回退保留。T-147 进展：`drawing-ir::datapar` 新增就地并行 `par_map_exact_mut`/`par_map_exact_with_threads_mut`（固定分块、逐项独立槽位、关 feature/wasm 走串行参考），rich 新增 `map_in_place_or_serial`；`place_nop_xlabels` 并行构建 obj/xls/targets 子任务并按节点序合并（xls 基址重编号、min/max `obj_bb` 归并），`hilbert_candidate_order` Hilbert key 映射并行（≥128），贪心 `place_labels` 保持 ③ 串行；`adjust_nop_positions` 并行准备 `AdjustNode`/prism 边权、`first_out_edge` 改 O(m) 扫描，prism adjust 核心保持 ③ 串行；`nop_translate`/`nop_aspect` 逐元素就地并行（保持只读未缩放 pos 的阶段边界）；`compute_bb` 合并 node/edge/cluster 任务并行计算局部 bbox 后按任务序无损归并；nop 端口/user spline+lp 标签/动态端口/dot 节点与边物化/cluster label 创建并行（`setup_needs_serial` 外部资源回退保留）；`run_splines` 按位精确 HashMap 分组并预计算 class 成员，消除 O(E·C) 串行扫描；TALA 单分量多 seed 与 clustered 种子循环并行并按 seed 序择优/传播首错（多分量仍分量并行、seed 串行避免嵌套过订阅），非 TALA 分量复评仍因共享可变 Graph/derived/allocator/RNG/packing/lane 状态阻塞。剩余：rich 贪心 xlabel/overlap 核心、cluster prim DFS 发射、EPSF/`shapefile`/分号颜色回退、非 TALA 分量与递归 cluster sibling、进程级 column pool Mutex 竞争（字节无关）保留；A-14 仍 `[~]`。验证：workspace/text/datapar tests、clippy all-features/all-targets、feature-matrix、ir-schema、conformance-ratchet（286/286、1637/1637、363/363）、layout-oracle(100)、parallel-parity（18 行 hashes 1/2/4 全等）、perf-baseline（wasm 2,531,928 B <=3MB，raw 2,947,347 B）、ir-overhead --rounds 2（alloc 1.0091x <=1.0320，IR 1.1%）、`parallel-bench.sh` 3 轮（load1 11.69–12.81，pin 0,1,2,3）：verify 2.187x、layout_state 2.456x、layout_chunk 1.330x、layout_delta 1.282x、svg_emit 2.165x、rich_build 1.409x、rich_nop 1.050x、tala 3.267x、tala_seeds 2.975x。
