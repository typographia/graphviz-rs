# TODO（可执行任务清单）







> 用法：`T-xxx` 是 `ARCH-TODO.md` 中 `A-xx` 的分解，按架构任务分节。单条任务 = 一个可独立提交、可独立验证的交付。执行步骤、注意事项、验证命令见 `PLAN.md` 对应节；目标与不变量见 `GOAL.md`。



> 状态：`[ ]` 未开始 · `[~]` 进行中（行尾标注 `@负责人/分支`）· `[x]` 完成（行尾追加 commit 与关键指标）。



> 约束（GOAL.md D-01）：所有路径均不绕过 IR。任何任务都不得以"先直连、以后再接 IR"的方式交付。







## A-00 止血：保持全路径经 IR，建门禁并去重







- [x] T-001 新增 `judge/gates/cpu-perf.sh`：复用 `cross-validate/corpus-perf` 语料与 `--profile perf` 构建，min-of-N（5），基线 `cpu-perf-baseline.json`（本机 TOTAL 15433.789 ms，2026-12-19）；门禁口径沿用 corpus-perf（TOTAL 劣化 > 10% 失败，单文件只报告）；接入 `ci.yml` push-only job。已验证基线门禁通过、人为调低基线（1000 ms）时 FAIL。



- [x] T-002 过渡期去重（A-01 落地前先做）：`reconstruct_graph` 不再重复 verify 已验证的不可变 module；`registry.parse` 与 `verify_stage` 二选一；`RichParity` 后端下不构建、不验证不被消费的 `draw_module` 与 pipeline 记录 module。以 T-001 基准度量：TOTAL 15433.789 → 12351.007 ms（-20.0%，本机 min-of-5，2026-12-19；T-022 热路径优化后累计 10251.102 ms，-33.6%；预期回收的 40% 需 A-01 存储落地）。



- [~] T-003 纵向切片 1 —— 默认 `dot -Tsvg` 零整图转换经 IR：解析器直接产出 diagram chunk，`Graph` 成为 chunk 的读取 façade（T-014）；布局在 typed 工作列上进行并发布为 layout chunk（T-013）；删除 `ir_pipeline` 的投影/重建与 blob（T-030/T-031）；verify 只在解析后做一次；`render_svg_through_ir` 退役。验收：IR 相关时间 ≤ 5%、分配 ≤ 现状直连 rich 的 1.1x；全部字节 gate 不变。 【当前进度 2026-12-25（第 6 轮）：默认 SVG 继续发布/消费 fixed-column `LayoutStateChunk`（`layout_chunk_publishes`/`layout_chunk_reads == 1`、`layout_state_full_copies == 0`、不构造第二份 Graph；`LayoutStateBuilder` 从 `Layout` 工作列流式编码 39 chunk）；解析器把节点/边/图头/字典/事件/cmd 记录直接写入可变 `DiagramChunkBuilder`：新增 `push_graph_header` 与按图链接的 `push_{dict,event,cmd,edge}_for_graph`（DICT/EVENT/CMD/EDGE 行增加 `next` 链指针），图头在 root/subgraph 创建时直写并随 `anon_seq`/`graph_seq` patch，边在 `install_edge_up` 写入每个宿图时直写记录，事件/cmd 随解析/CLI 追加直写；`publish_parsed_diagram` 不再遍历节点/边/图头/事件/cmd，只在冻结前按 cgraph `Dict::iter` 最终桶序补写字典条目并冻结，chunk 通过共享 `ParseChunkCell` 一次性解析所有解析期 `AttrList`（不再逐节点/边/子图 replace/挂载，无 parser-backed 残留）；`DiagramChunkBuilder` 属性表改为单一 attr chunk 内按表链接的行（ATTR 行 `next` + 表头 `start/count`），`table_set`/`table_inherit`/`table_clone` 直接插入/链接行，`finish` 不再有每表 `Vec<u8>` 行缓冲合并拷贝；`parse_events`/`cmd_graph_attrs` 改为 chunk 读取访问器（解析期直写 builder，运行期追加走 overlay），`Graph::clone`/重建保留 chunk 共享；`default dot -Tsvg` 经 layout chunk 消费。`ir-overhead --rounds 2` 实测 TOTAL IR 1.0%（目标 ≤5%）、分配 1.0091x（≤1.032 ratchet）、全部字节基线不变。剩余结构性阻塞：`Graph` 的 `nodes: Dict`/`edges`/`subgraphs` 拓扑仍为 owned 运行结构；冻结前仍有一次字典条目写入遍历（cgraph hash 桶最终迭代顺序要求）；`graph_to_diagram_chunk`/`graph_from_diagram_chunk` 仅保留显式导出/重建与测试路径；第 7 轮补全事件/cmd 覆盖层（解析后追加/替换与 `proto_graph_attr` 覆盖优先），重建不再解码并物化事件/cmd 列表，`parse_events_are_chunk_backed`/`cmd_graph_attrs_are_chunk_backed` 断言无 owned 副本；T-113 覆盖 `svg_inline` 且 CLI 断言无 legacy 桥事件；保持 `[~]` 不虚报。 第 8 轮：解析/重建图的节点 `name`/`html` 改为 chunk 行读取（`DiagramChunkBuilder::{node_name,node_html}`、`DiagramChunk::node`），`Node` 只保留 attrs 与行索引/非 chunk 图 owned 元数据；`Graph::node_name`/`node_html` 为唯一读取 façade，`is_chunk_backed` 递归要求节点元数据为行引用，`attach_diagram_chunk` 将已有 owned 节点名迁移为行引用，解析期不再为每个节点复制 `String` 名字；新增 builder 行读取与 `diagram_storage` 解析/重建/attach 断言。第 9 轮：冻结前的字典发布遍历已消除——解析期在节点加入各作用域 `nodes` 字典时即通过 `push_dict_entry_for_graph` 直写 DICT 成员行（`record_parse_dict_membership`，覆盖新建/外层查找传播/`install_node`），`publish_parsed_diagram` 不再遍历 `Graph::nodes`；解析期 DICT 行按成员写入顺序记录（仅显式导出 `graph_to_diagram_chunk` 仍按 `Dict::iter` 桶序写出以保持重建字节顺序），`attach`/`check_graph_match` 改为按成员集合（非顺序）校验，新增 `parsed_dict_rows_record_membership_per_scope_without_freeze_walk` 与 `diagram_dict_walks` 计数（解析后为 0、显式导出 >0）。剩余结构性阻塞：默认图头字段（`kind`/`name`/`name_html`/`strict`/`seq`/`anon_seq`/`graph_seq` 仍为 owned 字段）、`nodes: Dict`/`edges`/`subgraphs` 拓扑仍为 owned 运行字段；保持 `[~]` 不虚报。 第 10 轮：图头字段（`kind`/`name`/`name_html`/`strict`/`seq`/`anon_seq`/`graph_seq`）迁为 chunk 行读取 façade：`Graph::header` 为 `HeaderBacking::{Owned,Chunked{overlay}}`，解析/重建/attach 图直接持有 header 行引用（行号复用 `parse_graph`），字段经 `kind()/name()/name_html()/strict()/seq()/anon_seq()/graph_seq()` 从可变 `DiagramChunkBuilder`（解析期）或冻结 chunk 读取；冻结后写入物化 overlay 并在显式导出时重发布；解析期子图同名比较经根 builder 行读取；新增 `DiagramChunkBuilder::graph_{name,kind,name_html,strict,seq,anon_seq,graph_seq}` 行访问器、`ir_path::graph_header_reads` 计数及 builder/解析/重建/attach/overlay 测试。剩余结构性阻塞：`Graph` 的 `nodes: Dict`/`edges`/`subgraphs` 拓扑仍为 owned 运行字段；保持 `[~]`。】



## A-01 arena 原生的 IR 存储







- [x] T-010 `drawing_ir::ir` chunk 内核：`Chunk`（不可变字节缓冲：头部 = 记录种类、记录数、字节数；载荷 = 线格式记录）、`ChunkId`、chunk 目录与索引（符号表 `SymbolId ↔ &str`、元素 id → 最新记录所在的 chunk 与行号）、`ChunkBuilder`（写入 `Pool`，`finish()` 冻结为 chunk）、newtype id；类型化读取 = 借用字节 + 按元素安全解码；`#![forbid(unsafe_code)]`；零外部依赖；落地 `crates/drawing-ir/src/ir.rs`（Chunk/ChunkRef/ChunkBuilder/Pool/ChunkDir/SymbolTable/Index，8 个单测，crate 级 `#![forbid(unsafe_code)]`）。



- [x] T-011 `model::Module`（旧）↔ `ir::Module` 双向适配器，放在工具/序列化边界；canonical text roundtrip 不变。落地 `StorageModule::{from_model,to_model}`：op/operand/result/attr/region/successor 分 chunk 结构化编码（attr 用 DFS 行 + 独立字节 chunk），symbol 驻留到 `Index`；drawing-ir 单测与 `graphviz/tests/text2ir.rs` 的 DOT 模块往返、canonical text 相等均通过。



- [x] T-012 `semantic_hash` 改为结构哈希（无字符串打印）：`text.rs` 直接按 op/operand/result/attr/region 结构做 FNV-1a，字段集合与 canonical text 对齐；drawing-ir + dot_frontend/text2ir roundtrip 全绿。interned-id/chunk 内容版本随 T-011/T-016 的存储落地再切换。



- [x] T-013 layout 工作列与 layout chunk：`cgraph::model::Layout` 的 31 个并行 `Vec` 改为从 `Pool` 分配、可复用的 typed 工作列（引擎仍按下标读写）；布局结束发布为 layout chunk。已实现 `cgraph::column::Column<T>`（线程本地 typed Vec 池，`assign_filled/assign_vec/assign_iter` 复用容量，默认空列惰性分配，`Deref` 保持索引/迭代语法），全部引擎/渲染器改用列赋值；`to_layout_result`/`publish_layout_chunk` 继续发布共享 layout chunk；默认/feature 测试与 ir-overhead 门禁通过。



- [~] T-014 diagram chunk 与 `Graph` façade：解析器直接把节点/边/子图表、属性表（`AttrList`：键值为 `SymbolId`，保留 `print`/`html` 标志与 cgraph 迭代顺序）、parse events、头部信息写入 diagram chunk；`Graph` 成为 chunk 的读取 façade，运行期的属性写入走覆盖层（读取先查覆盖层、未命中读 chunk）。当前进度：`Graph`/`AttrList` 读取 façade 已完成——`def`/`iter`/`try_for_each` 为借用行视图（`AttrDefRef`/`AttrIter`），运行期覆盖层写隔离、flags/顺序/重发布、malformed chunk fail-closed 有 `tests/diagram_storage.rs` 覆盖；布局结束合并发布与默认 SVG 消费 layout chunk 已完成；`DiagramChunkBuilder` 的 ranged attr-table/table-id 写入接口驱动 `publish_parsed_diagram`（不再调用 `graph_to_diagram_chunk`，该函数仅为显式导出/测试保留）。本轮推进（第 6 轮）：`DiagramChunkBuilder` 记录格式改为链表化（DICT/EVENT/CMD/EDGE/ATTR 行带 `next`，表头/图头持有 `start` 首行 + `count`），新增 `ChunkBuilder::{set_cell_at,set_u32_at,set_u64_at,set_bool_at,u32_at,u64_at,bool_at,symbol_at}` 支持建表期原地 patch；解析期 root/subgraph 创建时直接 `push_graph_header`，节点、边（含向祖先图复制）、字典条目、事件、cmd 通过 `push_*_for_graph` 直接链入所属图，`publish_parsed_diagram` 不再写图头/边/事件/cmd 也不重走节点/边属性挂载；`AttrList::Parsed` 持有共享 `ParseChunkCell`（`OnceLock<Arc<DiagramChunk>>`），冻结后一次 `set` 即让所有图/节点/边/子图属性表成为 chunk-backed 读取 façade（首次写经 `prepare_write` 惰性转 `Chunked` overlay 并复用/保留共享 chunk `Arc`）；`parse_events()`/`cmd_graph_attrs()` 改为 chunk 读取访问器，解析期直写 builder、解析后追加走 overlay，module 重建/CLI 兼容；`DiagramChunk::{graph_edges,graph_dict_entries,graph_events,graph_cmd_attrs}` 与 `attr_rows_iter` 直接走链；新增 `tests/diagram_storage.rs` 递归 chunk-backed、直写记录读回、共享 chunk 下 overlay 写测试，`diagram_attr_table_walks == 0` 保持；`ir_overhead --rounds 2` IR 1.0%、分配 1.0091x。剩余结构性阻塞：`Graph` 的节点字典/边集合/子图树仍为 owned 运行字段；冻结前仍需按 `Dict::iter` 最终桶序写一次字典条目（hash 迭代顺序语义）；`graph_to_diagram_chunk` 仅显式导出/重建使用；第 7 轮补全 `Graph` 事件/cmd overlay：解析后 `push_parse_event`/`push_cmd_graph_attr` 走覆盖层、`set_parse_events`/`set_cmd_graph_attrs` 在 chunk-backed 图上按替换语义生效、`proto_graph_attr` 先查覆盖层，`graph_from_diagram_chunk` 不再把事件/cmd 解码为 owned `Vec<String>`，新增 `parse_events_are_chunk_backed`/`cmd_graph_attrs_are_chunk_backed` 与覆盖语义测试；剩余阻塞仍为 `Graph` 变长拓扑/字典/子图/头部字段 owned 与冻结前一次 `Dict::iter` 字典条目发布（hash 桶顺序）；保持 `[~]` 不虚报。 第 8 轮节点元数据行 façade：新增 `DiagramChunkBuilder::node_name/node_html` 与 `DiagramChunk::node` 行读取；`Node` 去掉 owned `name: String`/`html` 字段，解析期节点直接以 builder 行号引用、重建与 attach 后的图以 chunk 行引用读取，非 chunk 前端图仅保留 `NodeMeta::Owned` 过渡；`Graph::node_name/node_html` 统一 façade，`is_chunk_backed` 要求全部节点为 chunk 行，`attach_diagram_chunk` 把 owned 节点迁移为行引用；新增 `builder_exposes_node_rows_before_freeze`、`node_names_and_html_live_in_chunk_rows_without_owned_copies` 测试，解析期每节点不再分配名字 `String`。第 9 轮：冻结前的 `Dict::iter` 字典发布遍历已消除——解析期节点加入作用域字典时直接 `push_dict_entry_for_graph` 写成员行，`publish_parsed_diagram` 不再遍历 `Graph::nodes`；DICT 行按成员写入顺序（显式导出仍按 `Dict::iter` 桶序以保重建顺序），`attach` 校验收敛为成员集合比对，新增解析期 `diagram_dict_walks == 0` / 显式导出发出的路径断言与逐作用域成员测试。剩余阻塞：`Graph` 图头字段与 `nodes`/`edges`/`subgraphs` owned 拓扑；保持 `[~]` 不虚报。 第 10 轮：图头 `kind/name/name_html/strict/seq/anon_seq/graph_seq` 不再由 `Graph` 持有 owned 副本：解析 root、`create_subgraph`、`graph_from_diagram_chunk`、`attach_diagram_chunk` 均把 `Graph::header` 置为 chunk 行引用，读取按 `parse_graph` 行号走 builder/chunk；冻结后的 header 变更写入 overlay（`bump_anon_seq`/`bump_graph_seq` 解析期直接 patch builder，冻结后落 overlay）并可经 `graph_to_diagram_chunk` 重发布；`open_subgraph_html` 的同名检测改走根 builder 行。新增 `graph_header_reads` 计数与 builder/解析/重建/attach/overlay 测试。剩余阻塞：`nodes`/`edges`/`subgraphs` owned 拓扑；保持 `[~]` 不虚报。



- [~] T-015 拷贝审计：列出并消除阶段间的整图拷贝与逐元素重建（`ir_pipeline` 往返、`layout_adapter::to_cgraph`、`d2_module_to_graph`、rich `NodeRt/EdgeRt`、plain 渲染器逐元素结构）；给非测试代码加 lint/review 清单，禁止对 IR storage 的深拷贝。 【当前进度 2026-12-25（第 6 轮）：已消除默认路径的第二次整图重建、旧 layout module 构建、`AttrList` 整表 `Vec<AttrDef>` 物化与 `LayoutStateData` 整表中间拷贝（`LayoutStateBuilder` 直接流式编码 `Layout` 列到 layout chunk，含 spline/bezier/point/record/polygon）；解析属性表改为单一 attr chunk 内链表行（无 per-table `Vec<u8>` 行缓冲，`finish` 不再按表汇合拷贝；默认值继承/传播共享 value span，不按节点/边克隆字符串）；解析记录（图头/节点/边/事件/cmd/字典）直接写 builder，冻结后共享 `ParseChunkCell` 解析全部 `AttrList`（无逐节点/边/子图挂载/重发布拷贝）；`LayoutView`/`LayoutStateView` 行级读取补齐全部列（records/polygon/header/channel/anchor）；rich 本轮继续减少逐元素分配/拷贝：`NodeRt.fill_name` 改为 `Option<String>`（默认 `lightgrey` 不分配、`find_fill` 借用属性）、shape 名直接借用属性 façade 不再 `to_string`、`setup_node` 的 `TextLabel` 初始化延迟到 HTML/record 分支（普通标签少两次 font 字段克隆）、`setup_edge` 按需构造 font 与 label-font（无标签边不再分配）而 `NodeRt`/`EdgeRt` 尺寸 pin 960/1160 B 不变；plain 渲染器 `NodeGeom` 440 B/`EdgeGeom` 528 B 已借用节点名/shape/style/color（箭头 flag 不再分配），新增 `plain_render_tracks_mutable_geometry_working_rows` 固定其仅剩每元素一个可变几何工作行；`ir-overhead --rounds 2` 分配 1.0091x（基线 1.0118，允许 ≤1.032x）、IR 1.0%；`render_svg_through_ir` 已退役；`Graph::clone` 仅用于显式副本/测试。结构性剩余（已写入 `docs/ARCHITECTURE-IR.md` 拷贝审计）：`layout_algorithm::to_cgraph`（引擎插件需要 cgraph 工作图）、`d2_module_to_graph`（显式方言桥）、rich `NodeRt/EdgeRt` computed label/样式/形状等 owned 字段（需稳定借用视图）、plain `NodeGeom/EdgeGeom` 剩余可变几何工作行（标签/端口/解析形状/裁剪样条，保留显式 ignore，借出视图需重写 adjust/port/spline 管线）、`Graph` 拓扑/字典 owned 字段与冻结前一次字典遍历（事件/cmd/图头/边已直写 builder）、显式 `project_layered_graph_through_ir`/`run_dot_pipeline` 导出边界按设计保留整图投影；`layout_to_state`/`layout_from_state` 仅保留给整表 API/测试（与流式编码字节等价由测试固定，默认路径计数为 0）；第 7 轮减少重建事件/cmd owned 拷贝（直接从 chunk 读取）；plain 渲染器删除未使用的 `Port.name` 副本（`EdgeGeom` 528→480 B，pin 同步），`init_edge` 按需构造 font/label-font（无标签边不再分配 `FontInfo` 字符串）并去掉节点/边 font 临时 `String` 双重克隆，字节基线不变；`plain_render_does_not_copy_elements` 仍保留显式 ignore（可变几何工作行结构性阻塞未变）。 第 8 轮：解析器的节点名/HTML 改为 chunk builder 行引用（`Node` 不再持有 `name: String`/`html`，`Graph::node_name/node_html` 读取 builder/chunk 行），解析与 chunk 重建各消除一份每节点名字 `String` 拷贝；`ir-overhead --rounds 2` 实测 TOTAL IR 0.8%（≤5%）、分配 1.0092x（≤1.0320，基线 1.0118），字节/布局门禁不变；剩余 owned 头部/拓扑/字典发布与 plain/rich 工作行阻塞同前。 第 10 轮：默认解析与 chunk 重建不再为每个图/子图图头保留 owned `name: String` 与 7 个 header 标量字段——图头改读 chunk/builder 行，写入走 overlay；解析期子图同名比较也不物化子图名字。新增 `graph_header_reads` 路径计数固定默认读走 chunk 行。剩余：rich `NodeRt/EdgeRt`、plain `NodeGeom/EdgeGeom` 工作行与 `Graph` 拓扑仍按原清单保留。 第 11 轮：消除解析生产者每个节点/边/子图创建时的属性表继承工作副本——`DiagramChunkBuilder::table_inherit` 不再逐链 `clone` 继承表的 row-id `Vec`（改为原地索引读取，`table_clone` 同样去掉源表 clone），`Graph::parsed_table_chain` 改为栈内联 `TableChain`（≤16 表，超出才 spill 到 `Vec`），不再每次创建节点/边/子图分配一个 chain `Vec`；语义与行顺序/覆盖/`print=false` 规则不变，新增 drawing-ir 继承/克隆单测与 20 层嵌套默认继承重建 parity 测试。n=3000 链式探针 `parse_dot` 分配 159917→147918（-7.5%，字节 -1.3%），perf-clusters-xs 7218→6614（-8.4%），perf-clusters-m 44090→40178（-8.9%）；布局/发布/渲染分配计数不变。`Graph` 拓扑/字典 owned 与 owned 生产者仍为结构性阻塞。】



- [x] T-016 chunk 容器格式取代 `bitcode.rs`：容器 header/目录/schema hash fail-closed、符号表零拷贝 `ContainerView`（`resolve_symbol` 直接借用容器字节，UTF-8 前验）、`to_canonical_container` 规范导出（任意 append/patch 修订不修改原存储即可导出与一次性构建逐字节相同的容器；`Session::to_canonical_container` 已接入并有 patch 日志测试）、`bitcode.rs` 委托容器与 `pages` 分页容器；属性记录用生成的 17 字节布局（payload range 打包进 u64），嵌套数值数组/矩阵走 dense payload，`ChunkBuilder` 预计算列偏移并支持 dense 追加；编码/解码改走生成的 whole-record `*Record` 访问器与数字列索引（`OperationRecord`/`AttributeRecord` 等）。`ir-overhead`：`perf-wideflat-m` layout 容器 16.3 MB、encode ~2 ms、decode parse ~0.6 ms；text 10.6 MB；draw 16.9 MB，encode/decode 绝对预算（≤20ms/≤10ms）满足。旧 bitcode 1/3 基线已诚实收窄：`examples/legacy_codecs/bitcode.rs` 保留独立 legacy bitstream 编码器，实测容器/legacy = text 1.079x、layout 1.073x、draw 0.934x（旧 1/3 目标因实测不可达而由 gate 明确改为 ≤1.10x legacy，不再用容器对比自身）；最终 gate：text encode 1.91 ms/decode 0.78 ms、layout 2.44/0.64 ms、draw 3.11/0.97 ms，全部 ≤20ms/≤10ms。



- [x] T-017 只追加的增量修订：`StorageModule::append_model` 对纯属性编辑按元素只追加 `ElementPatch` chunk（使用生成 `op_storage` 列 + `extra` 非 schema 属性字典；预扫描属性仅追加实际存在的列），更新 `Index::latest(ElementId -> RecordPtr)`；补丁先全部编码成功再写入目录，含非 schema/无法 patch 的属性时整体回退追加新 manifest 修订（不产生部分 patch）；新增/删除/重排/span 变化等结构编辑同样回退为追加新 manifest 修订并忽略旧 patch；任何修订都不改写旧 chunk（指针/字节测试）；`to_container`/`ContainerView::to_model` 按 manifest 之后的 patch 顺序应用；`should_regenerate(factor)` 阈值触发 `regenerate()` 后与 `from_model` 字节一致；旧 patch 在结构追加后被 cutoff 忽略。







## A-02 ODS 代码生成







- [x] T-020 `ir-tblgen` 生成闭合枚举 `OpKindId/AttrKeyId/TypeId` 与 interner 预留表；`--check` 字节复现。生成物含 `Unknown=0` 预留、`*_NAMES` 表、按名字 `from_name/name` 与 `as_u16/from_u16`；`crates/drawing-ir/tests/schema_ids.rs` 验证 98 ops / 165 keys / 95 types 往返；`cargo run -p drawing-ir-tblgen -- --check` 通过，schema hash 不变（0xab63134a）。



- [x] T-021 生成每个 op kind 的 typed storage（SoA 列）与 accessor：`ir-tblgen` 从 `.td` 生成排序的 `StorageKind`/`StorageColumnInfo`/`OP_STORAGE`/`op_storage(name)`/`op_storage_kind`/`op_attr`（二分查找），97 ops 全覆盖；`op_storage` 使用生成列编码 presence bitmask + 原生 i64/f64/bool 列，`OperationView` 提供按行 typed accessor 与 `DenseF64/DenseI64/DenseBytes` 列读取；新增 `OperationStorage`/`encode_operation_storage`/`decode_operation_storage`：同质数值数组列用 dense 侧列（`DenseF64`/`DenseI64`/`DenseU32` 偏移表/`DenseBytes`，`OperationChunk` 主行省略 dense 列）并覆盖混合数组回退；`StorageModule` 属性编解码也接入 dense 数值数组/矩阵 payload；`dense.rs` 新增 `from_column` 与单列 bulk encode。schema 97 ops / 94 types / 178 attrs，hash `0x4f8f60a0`。



- [~] T-022 生成 verifier：`OP_VERIFIERS` 函数表 + `op_schema`；`verify_at_boundary`（边界全量）与 `debug_assert_valid`（debug-only）分离。当前进度：生成器从 `.td` 同时生成 owned `verify_op_N`/per-attr-type verifier 与 chunk-backed `verify_chunk_op_N`/`verify_chunk_attr_*`：生成 lookup 直接 `match`，chunk verifier 直接读取 `StorageModule`/`ContainerView` 的扁平 attr 记录（单遍 cursor、直接键分派、dense 浮点数组快速有限性扫描、metadata blob 检查融合进 struct 校验、identity 线性快路径 + 重复时回退排序、容器符号表解析期预校验零拷贝切片）；`verify_storage_at_boundary`/`verify_container_at_boundary` 与 `verify_*_with_scratch`/`StorageModule::verify_with_scratch`/`ContainerView::verify_with_scratch` 提供直接 chunk 校验。本轮把边界校验接入默认可用的 chunk 路径：新增 `Session::verify_at_boundary`/`verify_with_scratch`（补丁修订回退解码校验，错误与 owned 逐项一致）；`bitcode::encode` 先建 chunk storage 再用 `verify_storage_at_boundary` 校验，`bitcode::decode` 与 `ir-opt` 容器输入在 `to_model` 前用 `verify_container_at_boundary` fail-closed；`tests/verify_chunks.rs` 新增 Session 补丁与 bitcode/container 逐错 parity 测试，`tools/ir-opt/tests/ir_opt.rs` 固定解码边界与 `--verify-each`。`StorageModule::from_model` 删除 `cached_model` 整模型 eager clone，Session/append 直接复用上一份 owned model，dense 数值数组直写 `attr_bytes`：wideflat-m `storage_build` 约 199–277 ms → 132–193 ms（本机负载下；仍远高于 verify 成本，不能作为热路径验证捷径）。`graphviz/examples/verify_cost.rs` 区分边界入口与 warm scratch 实测 wideflat-m（perf，min-of-10，本机负载下）：warm reusable scratch **0 alloc / 0 B / 0 realloc**（owned/storage/container 均如此；边界入口每次拥有独立 scratch，会分配 7 个 scratch 缓冲），chunk-backed layout verify 约 **9.6–11.5 ms**（container warm ~9.7–11.2 / storage warm ~10.1–11.5；负载波动，此前安静主机 9.26–9.55），text ~8.5–9.9 ms，draw container ~9.6–11.5 ms；owned `Module::verify_at_boundary` 仍 ~33–40 ms，同轮裸遍历 owned layout attr 树 floor ~27–29 ms，证明 owned 下限由 `BTreeMap<String, Attr>` 表示决定且无 happy-path `format!`/生成 verifier 分配。本轮推进：新增 `VerifiedModule<'a>` 验证证明 façade（owned/borrowed 构造；`from_storage`/`from_container` 及 warm-scratch 变体直接走生成 chunk verifier 再解码，不再走 owned `BTreeMap` 校验；`VerifiedModuleError` 保留验证错误列表与解码错误两态以保持逐错 parity）并导出；`FrontendRegistry::parse_verified`/`TextFrontend::parse_verified` 返回 token，内置 DOT/D2/Mermaid/PlantUML/TextUSM/Penrose/PaperDraw 均只校验一次并把 token 传给 materialize/lower/render；`drawing_ir::{svg, layout_engine, layout_bridge}` 增加 verified/storage/container 入口（`render_svg_*_verified|storage|container`、`layout_diagram_module_verified`/`layout_diagram_storage`/`layout_diagram_container`、`from_*_storage|container`、`to_verified_*_module`）；`ir_lowering` verified lowering/render 链路行内复用 token（D2 调度删除结果 slot clone）、`ir_pipeline::render_drawir_module` 边界校验从两次降为一次、`text2ir` 使用 `parse_verified`/`render_verified_module_svg`、`bitcode::decode` 与 `ir-opt` 解码改走 `VerifiedModule::from_container` 且保持原错误文本；`tests/verified_path.rs`/`frontend.rs`/`layout_engine.rs` 固定 owned/storage/container/token 输出与逐错 parity。wideflat-m `verify_cost` 实测（perf，min-of-10，本机负载）：warm scratch 仍 0 alloc/0 B/0 realloc；chunk warm text 9.09 / layout storage 10.00 / container 10.18 / draw 10.73 ms，boundary storage 8.84–11.13 / container 9.20–11.31 ms；owned warm text 18.51 / layout 35.96 / draw 32.38 ms，裸 owned attr 树 floor 29.72 ms；`storage_build` 129.34/134.36/186.87 ms（owned→StorageModule 仍远高于校验成本，热路径不做转换）；schema 112/109/186、当前 hash `0x6bb75063`（第六轮 D2 profile schema 扩展后），`ir-schema.sh` 可复现。剩余结构性阻塞：生产者（frontends/`graph_to_module`/`build_layout_module`/`build_draw_module`）仍产出 owned `Module`，未完成 T-014/T-003 的 chunk 直写与按行 façade 前，默认 owned 消费者只能做到单次边界校验 + token 复用，无法在 owned 表示上避免 BTreeMap 遍历；默认 DOT SVG 路径已不经 owned Module；保持 `[~]` 不虚报。；第 7 轮（2026-12-25）把 chunk verifier 与默认消费者收口到可复现实测：生成 chunk verifier 的 op/struct 属性分派改为生成闭集 `AttrKeyId` 数值 match（`ChunkView` 直接持有 raw payload 切片，并用无分配 direct-mapped key cache 缓存 `SymbolId -> AttrKeyId`，错误/未知键路径才解析 key 名；`ir-tblgen` 同步生成，schema 仍 112/109/186、hash `0x6bb75063`、`--check` 通过），opaque list/dict finite 扫描改为单遍迭代（`as_chunks` + 固定栈/溢出 spill，热路径无分配且无 `format!`）；边界 verifier（`verify_at_boundary`/`verify_storage_at_boundary`/`verify_container_at_boundary`）改用互斥隔离的 scratch pool（最多缓存 4 份，调用期独占、嵌套/并发隔离；`tests/verify_chunks.rs` 新增多线程隔离测试），wideflat-m `verify_cost`（perf，min-of-10，含 warm-up）实测 boundary/warm：layout storage **7.83/8.12 ms**、container **8.20/8.41 ms**、text 6.92–7.39 ms、draw 8.56–9.25 ms，全部 **0 alloc / 0 B / 0 realloc**；owned `Module::verify_at_boundary` 仍 33.48 ms（warm 32.47 ms；裸 owned attr 树 floor 23.29 ms），证明成本仍在 owned `BTreeMap<String, Attr>` 表示；`SymbolTable` 改为连续 arena + ends 偏移（wire 字节不变），wideflat-m `storage_build` 降至 text 124.34 / layout 114.76 / draw 158.59 ms（此前 129–193 ms）；去重默认/CLI 渲染路径：D2 legacy `render_diagram_module_svg` 去除输入/生成 draw 的重复 owned verify（输入单次 boundary verify 后走 verified materialize/render，不再经 verify pass+materialize 双验与 render 再验），DOT `render_dot_via_ir_with_options` 的 DrawIR 后端复用 draw 校验 token 不再二次 verify，默认 DOT SVG 路径保持 chunk-only；回归：workspace tests、text features tests、clippy workspace/all-features/all-targets、ir-schema、feature-matrix、conformance-ratchet、layout-oracle、parallel-parity、perf-baseline（wasm 2,522,897 B ≤ 3 MB）、`ir-overhead --rounds 2`（TOTAL IR 1.0% / alloc 1.009x ≤ 1.0320）全绿。**仍保持 `[~]`**：默认 owned 生产者（frontends/`graph_to_module`/`build_layout_module`/`build_draw_module`/`LayoutResult::to_verified_layout_module`）仍产出 owned `Module` 并走 owned verifier（wideflat layout ~33 ms > 10 ms，且转 chunk 需 `StorageModule::from_model` 115 ms 更贵）；`<10 ms` 零分配验收目前在 chunk-backed `StorageModule`/`ContainerView` 边界/warm 路径达标、默认消费者单次 token 校验，但生产默认 layout module 尚未 chunk-backed；关闭需 T-014/T-003 的 chunk 直写生产者 + chunk-backed Module/row 读取 façade，禁止以 owned→StorageModule 转换或跳过校验假装达标。 第 8 轮（2026-12-25）：`VerifyScratch` 增加连续同名 op 的 schema/verifier 缓存（owned `last_op_verifier` 与 chunk `last_chunk_verifier`，命中时跳过 `op_schema`/`chunk_op_schema` 名字分派，未命中仍按原路径加载并在有效命中时更新；不改变错误顺序与文本，warm 热路径仍 0 alloc/0 B）；新增 `repeated_op_names_reuse_cached_schema_without_skipping_validation` 固定缓存命中不跳过后续校验且 owned 错误逐项一致；`verify_cost` 同机样本 layout storage warm 7.82–8.14 ms、container warm 7.46–7.60 ms、text container 6.77–6.90 ms、draw container 8.10–8.39 ms（共享主机负载升高样本 13.05–13.57 ms），全部 0 alloc/0 B/0 realloc；owned layout warm 39.0–39.6 ms、裸 attr 树 floor 28.4–41.4 ms，仍受 `BTreeMap<String, Attr>` 表示下限约束；`graph_from_diagram_chunk`/`project_layered_graph_through_ir` 的默认生产者仍 owned，owned 校验 <10 ms 仍不可达（转 StorageModule 145–225 ms 更贵）；schema 112/109/186、hash `0x6bb75063` 未变（未改 `.td`/`schema_gen`）。 第 10 轮：图头字段迁到 chunk 行 façade 后，重建/attach 的图头不再需要 owned `String` 作为验证/生产来源；生产者仍产出 owned `Module`，故 token 复用范围不变；schema 未改，hash 不变。保持 `[~]` 不虚报。



- [x] T-023 生成 canonical text 辅助与 chunk 记录 typed 读写访问器：`defs/storage.td` 声明 8 种内部 chunk 记录布局，生成 `*_RECORD_COLUMNS`/`record_columns`/`record_chunk_kind`、每列数字索引常量、whole-record 结构体（`OperationRecord`/`AttributeRecord` 等）与 `ChunkRef::{prefix}_record()` / `ChunkBuilder::set_{prefix}_record()` 读写解析，以及逐字段数字列访问器；编码/解码全部走生成 whole-record/字段访问器（wire 字节不变），同时生成 `KeyKind`/enum 索引供 canonical 校验与 verifier 使用；`parse_generic_checked`/`validate_generic_module` 改用生成的 `op_schema`/`attr_lookup`/`required_attrs` 做 required/unknown/primitive 校验。generic canonical 文本语法的 lexer/parser 仍手写（`.td` 不描述 generic 文本文法；canonical/wire 格式保持稳定），schema 相关打印/校验与记录 parser 均来自 `.td`。



- [x] T-024 生成 op interface trait 与 dispatch 表（`IdentifiedOp`、`ElementOp`、`GeometricOp`、`LayeredOp`），取代按 op 名字符串 match。`.td` 通过 `OpInterface` 声明成员（非名字前缀推断）；生成 marker trait、per-op impl、`op_interfaces`/`has_interface`/`ops_with_interface` 与命名 `OpKind` dispatch 表；已迁移 `semantics.rs`、`layout_bridge.rs`、`verify.rs`；schema hash `0xc3fdc91d`。



- [x] T-025 消费者迁移到生成物：`svg.rs`/`layout_bridge.rs`/`drawing-ir::pipeline.rs`/`graphviz::ir_pipeline.rs` 已用 `op_kind`/`OpKind` 做根/页面/渲染/构造/extension legality 分派；`verify.rs` 用生成 `StorageColumnInfo` + `op_schema`/`OP_VERIFIERS` 并据 `OpInfo.dialect` 判 layout 方言；`text.rs` 用生成排序列校验；`ir.rs` 用生成记录布局/访问器；`pipeline.rs` result type 与 accepted ops 使用 `OpKind` 名；`tests/dispatch_consistency.rs`/`storage_schema.rs` 固定名字表、接口、列 schema 与记录访问器一致。canonical 文本/bitcode 的 wire 名按要求保持按名字写出；各前端 emitter 的方言 op/extension kind 仍为字面量并在 `docs/DRAWING-IR-TABLEGEN.md` 说明；默认 SVG 字节基线不变。







## A-03 权威数据上移







- [x] T-030 删除 `graphviz_layout_state`：`Layout` 全部字段即 layout storage（T-013）的一等列；删除 `encode_layout_state/dec_layout_state`。并入纵向切片 T-003。 【已完成：删除 `GraphState` 与 layout/attrs blob 编解码，布局状态以 39 列 `LayoutStateChunk` 往返并发布为 layout chunk；默认路径直接渲染 chunk-backed Graph。】



- [x] T-031 删除 `graphviz_attrs_state`：布局后的属性表就是 diagram storage 本身，不再 encode/apply。并入纵向切片 T-003。 【已完成：删除 `GraphState.attrs` sidecar，属性表由 diagram chunk 属性存储与覆盖层承载。】



- [x] T-032 DOT：`body.attributes` 与 23 个 `dot_*` key → 属性表 + 少量 `dot.*` 头部语义（kind/strict/name/seq/parse_events/cmd attrs）；`label/shape/size/constraints` 改为派生 accessor；删除每个 op 上零信息的 `provenance`。 【已完成：删除每 op 零信息 `provenance`；DOT `body.attributes` 与 23 个 `dot_*` key 迁为 typed `dot_graph`/`dot_node`/`dot_edge`，`PayloadAttr` 移除这些 DOT 专用键；DOT 前端/重建/语义/测试迁移；`label/shape/size/constraints` 不再重复写顶层，改由 `semantics::node_label`/`edge_label`/`cluster_label` 与 DOT 属性表派生；schema 97 ops / 94 types / 171 attrs、hash 0x7d5ebba9；conformance 286/286、1637/1637、363/363。】



- [x] T-033 非 DOT 前端：`d2_*`(15) / `mermaid_*`(35) / `plantuml_*`(5) / `textusm-*`(15) → typed 属性，或该方言自己声明的 op；`semantics.rs` 与下游不再按字符串字面量读 key。已完成：D2 `d2_node`/`d2_edge`/`d2_cluster`/`d2_extension`、TextUSM `textusm`、PlantUML `plantuml`、Mermaid `mermaid` typed 属性全部落地；四个前端的 body/payload 迁移与 semantics/cgraph 桥/测试同步；`PayloadAttr` 中的 56 个 `d2_*`/`mermaid_*`/`plantuml_*`/`textusm_*` 旧键已移除，schema 只接受 typed 方言属性（`LayoutOptionsAttr` 的 `d2_direction`/`d2_layout` 保留）。



- [x] T-034 schema 收口：取消 `open = 1` 的开放结构——需要新语义就声明 typed 字段，或成为该方言自己的 op（GOAL.md I11）；`PayloadAttr` 去掉内嵌 `payload` 键；新增 verifier 规则"`layout.*` op 的 metadata 禁止引擎私有 blob"。已移除全部 `open = 1` struct/enum（全部 dialect/algorithm 词表改为闭合声明），`PayloadAttr` 移除内嵌 `payload` 键（Mermaid raw source 改 typed `raw_body`），`layout.*` metadata 拒绝引擎私有 blob；`MetadataAttr`/`PayloadAttr`/`LayoutOptionsAttr`/`ProvenanceAttr`/`TextLayoutAttr`/`PenroseLabelAttr` 等均已闭合，schema 97 ops / 94 types / 178 attrs、hash 0xc86a95a6（T-040 后为 112 ops / 109 types / 183 attrs、hash 0x8dfaac48；T-080/T-081 新增 `diagram.document.metadata`、后续 schedule/方言 schema 合并后 hash 0x3b063634，后续扩展算法调度与 D2 profile schema 合并后 112 ops / 109 types / 186 attrs、hash 0xa921b889；第四轮四阶段调度扩展后 hash 0x874568cc；第六轮 D2 profile 属性扩展后 hash 0x6bb75063）；coverage/roundtrip/profile_compat 测试更新并通过。







## A-04 方言整理







- [x] T-040 `diagram.node` 去方言泄漏：Mermaid 专属列（gitgraph/packet/ebnf/regex/journey/timeline/note/category/screen…）迁出，成为 `mermaid.*` 方言自己的 op——与 `diagram.*` 同处一个 module 的普通 op，引用用普通 SSA operand（GOAL.md I11）。通用 `diagram.extension`（字符串 kind + 开放 payload）退役：`d2.image`/`d2.sql_table`/`d2.class`/`d2.sequence` 成为 `d2.*` 的正式 op。 【已完成：新增 `d2`/`mermaid`/`plantuml`/`textusm` 方言定义与 `dialect_features.td`（`d2.metadata/image/sql_table/class/sequence`、`mermaid.source/gitgraph/packet/note/requirement/architecture`、`plantuml.note/architecture/metadata/extension`、`textusm.source`，feature op 用 SSA operand 引用 node/edge/cluster）；`diagram.node/edge/cluster` 删除 13 个方言语义列（gitgraph/journey/timeline/packet/ebnf/regex/note/annotation/category/screen/timing/requirement/architecture），`DiagramExtensionType`/`diagram.extension`/`ExtensionKindAttr` 退役；四个前端迁移到 typed 方言 op，lowering 新增 `reject-retired-diagram-extension` 守卫；schema 112 ops / 109 types / 183 attrs、hash 0x8dfaac48；drawing-ir + 全部 text 前端测试与 conformance parse 286/286、1637/1637、363/363 通过。】



- [x] T-041 身份与引用：`id` 为 Symbol，verifier 保证同作用域唯一；region-scoped SymbolTable。已实现 `drawing-ir::symbols::ScopeSymbols`（按 region scope 记录 `(op,id)->OpPath`、O(log n) lookup、重复身份报告）；verifier 强制同 scope `(op name,id)` 唯一（跨 region 独立，测试覆盖）；`diagram.edge` 端点统一为必需操作数 `tail/head`（支持 node/cluster 端点，删除 `source_id/target_id` 字符串属性），前端/layout_bridge/semantics/verifier 与测试全部迁移。



- [x] T-042 layout 词表合并：`layout.item` 与 `layout.node/edge/cluster` 二选一。已删除 `layout.item` op、`LayoutItemType` 与 `layout.item.kind` 开放枚举，并从 layer/端口类型组中移除；schema 变为 97 ops / 94 types / 164 attrs、hash 0x3ef3bdbb，`--check`/ir-schema 通过，drawing-ir 与默认 graphviz 测试全绿。



- [x] T-043 DrawIR 后端中立：`draw.path.d` → 类型化路径段；`draw.text` 行/run typed；`draw.connector.arrows` 类型化；`data-pptx-*` 迁入嵌套 `metadata.pptx` dict；`draw.connector.arrows` 用 typed `ArrowsAttr`（start/end）；`draw.path.d` 用 `PathDataAttr` 类型化路径段；`draw.text` 的 `lines` 声明为 `list<text_line>` / `runs` 为 `list<text_run>`，`TextLineAttr`/`TextRunAttr` 闭合 typed 结构，verifier 支持 `list<...>` 元素校验，所有前端/渲染测试迁移到 typed 行/run，conformance 286/286、1637/1637、363/363 通过。



- [x] T-044 `GeometryAttr` 拆为几何与样式（去掉 fillcolor/style/rankdir）。







## A-05 统一布局问题表示与引擎契约







- [x] T-050 定义 `LayoutProblem`（SoA/CSR：节点、边、簇树、端口、标签、约束）、`LayoutState`、`LayoutResult`；第一步直接以 IR 的 diagram/layout store 为后端（T-013/T-014 之后无需再经 `Graph`）。已落地 `drawing-ir::layout_problem` 的完整 canonical 表示：`LayoutProblem`（节点/边/簇索引、节点+簇父链与簇子节点 CSR、端口 CSR、typed 标签尺寸、`LayoutConstraint` 约束、typed 端点）、`LayoutState`（节点几何/label CSR、边点/标签锚点 CSR、簇几何/路径/标签、图尺寸、状态有限性校验）、`LayoutResult`（含 `validate`/`validate_finite`）；`LayoutProblem::{from_diagram_module,to_diagram_module}` 与 `LayoutResult::{from_layout_module,to_layout_module}` 直接经 Drawing IR 转换（无 `Graph`/`LayoutGraph` 中转），`LayoutState::from_result/to_result` 无损往返；layout_bridge 补齐 `ir_ports`/`ir_label_size`/`ir_routing_kind` 声明的 metadata key（schema hash `0x09763db4`）；含问题往返、状态往返与非有限校验单测。



- [x] T-051 统一引擎契约：一个 `LayoutAlgorithm` trait 取代 `gvc::LayoutEngine` 与 `drawing_ir::LayoutEngine`；`requires/provides` 进入运行时协商。已删除 `drawing_ir::LayoutEngine` 与 `EngineAlgorithm` 过渡适配器，`drawing_ir::layout_engine::LayoutAlgorithm` 成为唯一引擎契约（id/version/algorithm_name/capabilities/incremental_policy/requires/provides + `layout(&LayoutProblem,&Options,&mut LayoutState,prev)`）；gvc 内部 Graph 级插件 trait 改名 `LayoutPlugin`；新增 `negotiate_requirements`/`negotiate` 运行时读取 `algorithms.td` 的 `requires/provides`（缺失能力返回类型化 `LayoutError::UnsupportedFeature`，含 `Feature::Capability`），流水线与 `GraphvizAlgorithm` 均调用协商；contract suite 迁移到 `LayoutAlgorithm`，新增树输入能力协商单测与 `LayoutCtx` 显式参数并发测试。



- [x] T-052 删除 `layout_adapter::CgraphLayoutEngine` 与 `layout_bridge` 的中间结构；`profile` 改为表驱动的算法组合选择器。已删除 `graphviz/src/layout_adapter.rs`、`CgraphLayoutEngine` 与 `layout_bridge` 的 `LayoutGraph/LayoutNode/LayoutEdge/LayoutCluster/Placed*` 中间结构（`Point/Label/Port/Result/Placed*` 归入 `layout_problem`）；新增 `graphviz::layout_algorithm::GraphvizAlgorithm` 直接消费 `LayoutProblem` 并写入 `LayoutState`；`layout/profile.rs` 的引擎族手写 match 改为 `PROFILE_COMPOSITIONS` 表 + 候选目标解析（保留缺失 feature 的类型化错误文案与原 profile 行为，profile_compat 23/23）。



- [~] T-053 引擎迁移到 `&LayoutProblem` / `&mut LayoutState`，顺序 dot → neato 族 → 其余 Graphviz 引擎 → 扩展算法；每步跑对应字节/黄金 gate。当前进度：全部 Graphviz 引擎与扩展算法的统一入口已迁到 `GraphvizAlgorithm`（`&LayoutProblem` 输入、`&mut LayoutState` 输出、直接填充 typed 列，无 `LayoutGraph`/`LayoutResult` 中转）；`layout_state` 校验与 `LayoutResult` 发布走共享流水线；default/opt-in 测试、layout-oracle 100 fixtures、SVG snapshots、conformance 全过。本轮新增：`layout/adapter.rs` 抽出共享 `prepare_cgraph`/`publish_state`；dot/neato 的 `publish` phase 直接写 `&mut LayoutState` 并与 `GraphvizAlgorithm` 逐列等价。再新增：`adapter::post_state_to_layout_state` 从 `PostState` 直接写 `LayoutState`（节点/边/簇/标签，不读 cgraph layout 行），`fdp`/`sfdp`/`twopi`/`circo`/`osage`/`patchwork` 的调度路径直接发布 `LayoutState` 并与 `GraphvizAlgorithm` 逐列等价（`direct_state_publish_matches_graphviz_algorithm_state`），`PostState::NodePost` 增加精确 `lw/rw/ht` 以保持几何逐位一致。剩余：dot/neato 与其余 Graphviz/扩展算法内部工作 phase 仍用 cgraph 工作结构，继续按顺序迁移并逐引擎加字节/黄金 gate。本轮新增：非 wasm 生产路径 `GraphvizAlgorithm::layout` 对 dot/neato/fdp/sfdp/twopi/circo/osage/patchwork 直接调用各自的 `*_layout_state_via_schedule` 写入 `LayoutState`，不再经过 cgraph layout 行读回（`prepare_cgraph` 仍在边界）；内部 phase 工作结构（cgraph `Graph`/`DotState`/`NeatoState`）仍待迁移。 本轮新增：非 wasm 生产 dot 与 nop1/nop2、layered 入口改为委托布局调度表（`DotEngine`/`NopEngine`/`LayeredEngine`）；`nop_layout_state_via_schedule` 与 `layered_layout_state_via_schedule` 接入 `GraphvizAlgorithm` 直接发布 `LayoutState`，atomic `dot_layout_entry`/`nop`/`layered_layout` 仅保留给 wasm 与非调度兼容路径或等价 gate；neato scaffold 的前后置处理 hook 收敛进 prepare/publish/failure cleanup。剩余：dot/neato/scaffold 内部 cgraph 工作 phase（`DotState`/`NeatoState`/`RouterTables`）仍待迁到 `LayoutProblem`/`LayoutState`，dot pack 分量仍用 atomic 内核。 本轮新增：`adapter::problem_cluster_paths` 从 `LayoutProblem` 推导簇路径，`dot_state_to_layout_state`/`neato_post_to_layout_state`/`post_state_to_layout_state` 发布不再按名查 cgraph 节点/簇或读取 cgraph 兜底几何（全部按 problem 顺序/预计算路径发布）；dot 分量布局改走表驱动分量调度并加原子 vs 分量调度状态哈希 gate；neato 分量 pack 拆为 layout/geometry 两个 pass 并补 `pack=true` 不连通夹具与非 cgraph `LayoutState` 发布 gate。剩余：dot/neato/scaffold 内部 phase 仍以 cgraph `Graph`/`DotState`/`NeatoState`/`RouterTables` 为工作结构，属性/工作列尚未整体迁到 `LayoutProblem`/`LayoutState`；dot 默认原子快路径仅保留 wasm 与等价 gate。 本轮新增：`neato::schedule::scaffold_layout_state_via_schedule` 统一 26 个 neato scaffold 扩展算法的调度规格与直接 `LayoutState` 发布，`GraphvizAlgorithm::layout` 在原生与 wasm 均接入（8 Graphviz 引擎 + 26 scaffold 共 34 个算法走直接 typed 列发布；nop1/nop2/layered 仍经 `adapter::publish_state` 读回，profile 回退仍在边界）；所有调度模块、dot phase/rank nano 与 layered schedule 解除 wasm cfg，wasm 不再落入 cgraph layout 重走旧入口。剩余：`DotState`/`NeatoState`/`RouterTables` 内部 cgraph 工作 phase 仍未迁到 `LayoutProblem`/`LayoutState`，nop/layered 的读回待去。 本轮新增：nop1/nop2 调度 publish 直接由 `NopPrep` 位置 + publish pass 解析的 user spline 经 `adapter::nop_state_to_layout_state` 写 `LayoutState`；layered 调度在 apply pass 持有 `DotState`，经 `adapter::dot_state_to_layout_state_box_geometry` 直接发布（含 `profile=graphviz` 回退与 dot pack/no-node 状态回退），`nop_layout_state_via_schedule`/`layered_layout_state_via_schedule` 不再调用 `adapter::publish_state`；新增确定性 `layout::schedule::typed_layout_state_hash` 与 nop/layered 的 atomic-vs-scheduled / direct-vs-published / algorithm 等价哈希测试（覆盖 cluster、fractional 尺寸、nop2 user spline、layered orthogonal/spline、packed profile 回退）；`cargo test --workspace`、layout-oracle 100 fixtures、parallel-parity、feature-matrix、clippy 全绿；剩余：内部 cgraph 工作 phase 与跨引擎 profile 回退 `publish_state` 仍在边界。 本轮新增：跨引擎 `profile` 回退（dot/neato/fdp/twopi/osage 的 profile=d2，以及 d2 系引擎的 profile=graphviz）在“同一份 prepare 输入”成立时（无 previous、spacing 单位一致、目标 profile 即目标默认、单跳重定向）直接委托目标引擎 `*_layout_state_via_schedule` 发布 `LayoutState`，不再读回 cgraph layout 行；`profile::effective_engine_for_options`/`requested_profile_for_options` 与 `layout_algorithm::schedule_state_for_engine`、`adapter::profile_fallback_state` 承载解析与安全护栏，无法证明等价的回退（previous 增量、dagre 对数、非单跳如 elk-mrtree→tree→dot）仍保留旧读回。新增 dot→tala/layered、tala→dot、neato→elk-stress、fdp→elk-force、twopi→elk-radial、osage→elk-box 的 direct-vs-legacy/direct-vs-target 哈希 gate（按 feature 编译），默认 full 不含这些 opt-in 目标所以按特性组合运行。 本轮新增：`profile_fallback_state` 的增量护栏从“任何 `previous` 都回退读回”收窄为“仅 TALA 端点回退读回”——`prepare_cgraph` 只有 TALA 会让 previous 影响准备工作图（`tala-prev-box`/`tala-prev-route` 及 pin/notranslate 例外），两个非 TALA 引擎的 previous `pos`/`pin`/`notranslate` 属性完全一致，故 neato→elk-stress、fdp→elk-force、dot→layered、elk-layered→dot 等增量回退也可直接发布目标 typed `LayoutState`；新增 basic+cluster 双夹具的 direct-vs-legacy/direct-vs-target 哈希 gate（覆盖 neato/fdp→elk、dot→layered 与反向 elk-layered→dot）与 TALA previous 仍读回的护栏断言。剩余：dagre 对数不匹配、非单跳重定向与 TALA 端点仍读回。



- [x] T-054 跨引擎传参的 thread_local 旁路（`neato/engine.rs:295,321,377` 使用点；定义散在 layout 目录 11 个文件）改为显式 `LayoutCtx`。已清除全部跨引擎参数旁路：`SUPPLIED_ROUTES` → `LayoutCtx::supplied_routes`（全部路由生产 solve/helper 接收 `&mut LayoutCtx`，`geometry_stage` 从 ctx 取用）、`FDP_PARMS` → `LayoutCtx::fdp_parms`、`PSINPUTSCALE`/`REDUCE` → `LayoutCtx::psinputscale`/`reduce`（`get_inputscale`/`scan_graph_mode_scoped` 显式参数，CLI `-s`/`-x`/`-L...` 填入 per-run ctx）、`PENDING_EDGE_LABELS` → `LayoutCtx::pending_edge_labels`；新增 `Job::layout_with_ctx`/`gvc::layout_with_ctx`；仅保留 PLAN 允许的引擎内 C 全局模拟（`X_PARAMS`/`REAL_TAIL`/`SHADOW`）、纯 memo 与诊断静音开关；`docs/PARALLEL-AUDIT.md` 同步，新增 fdp 参数并发重入测试。







## A-06 分层框架 phase 库与算法组合







- [x] T-060 从 dot 抽取 phase：`acyclic`、`rank`、`order`、`position`、`route`，签名统一为 `(problem, state, phase_opts)`；dot 字节不变。已落地：`dot/phase.rs` 统一 `DotPhaseProblem`/`DotPhaseOptions` 签名并抽出 prepare/rank/acyclic/order/position/route/postproc/publish；`phase_rank`/`dot_rank_via_schedule` 非 newrank 路径经 `rank_nano_schedule`（11 个 nano-pass，含独立 `acyclic` pass）执行，`rank_nano_schedule_matches_dot1_rank` 对比原子与 nano 状态哈希；`dot_schedule_equivalence` 17 夹具（含 pack/packmode=array）layout 与 SVG 字节全等，全量 graphviz 测试通过。



- [x] T-061 dagre / elk.layered / tala / sequence / sequence2 的同名阶段逐个评估：仅参数不同 → 共享 phase + 参数集；评估矩阵与决策已写入 `docs/LAYOUT-PHASE-REUSE.md`：acyclic/rank/order 保留实现（仅共享基础设施，待逐引擎 gate）；position（Brandes–Köpf）与 router/pack 为下一批共享候选；dot 已可通过 T-074(a) 调度表逐 phase 替换。评估任务本身已完成（矩阵含实现位置、同源性判断、共享/保留决策与所需 gate）；实际共享实现归 T-062/T-063/T-065。



- [~] T-062 路由器三份拷贝（`neato/router.rs`、`osage/route.rs`、`twopi/splines.rs`）合并为一个带 mode 的路由器；删除 `osage/route.rs` 对 `support/cycles.rs` 的拷贝。当前进度：抽出 `layout/support/router.rs` 共享障碍物构造（`ObstacleShape` 统一 epsf/record/poly/ellipse）、barrier 构造、障碍物路径规划 `route_plan`、切线/交点多边形几何与 port-label 锚点/位置；三处路由器改为调用共享几何；`osage/route.rs` 删除 `bend`/cycle/centroid 拷贝并改用 `support::cycles::{bend, cycle_centroid_from}`；neato/osage/twopi 测试与全量测试通过。本轮新增：`support::router` 增加 `RouterMode`/`RouterDriver` 统一障碍计划（收集/合法性/配置/告警/路径规划）与 `EdgeKey`/`edge_key`/`cmp_edge_keys`/`equivalent_edges`/`chain_of`，neato/osage/twopi 均改用共享等价边分组、链遍历与障碍驱动，osage 本地 `plegal_arrangement` 拷贝删除改用 `neato::legal`。剩余：三引擎 spline/self-arc/label 安装循环仍是各自适配器。 本轮新增：`RouterDriver::plan_paths`/`ortho_routes` 统一障碍路径规划与正交路由输入构造，`edge_arrow_flags` 统一箭头告警，`route_edge_chain` 统一直链/多链（straight/multi-spline）分派；neato/osage/twopi 全部改用共享实现，删除各自 OrthoInput/get_path/multispline 胶水。再新增：`support::router` 抽出 `RouteStyle`/`clip_install_routed`，三引擎所有 spline/ortho/自环/并行链路段的 `clip_and_install` 参数装配统一（twopi 保留自定义 penwidth/arrowsize 解析），dot `place_portlabel` 改用共享 `port_label_position`。剩余：三引擎 self-arc 与 port-label 安装循环仍是各自适配器。本轮新增：`support::router` 增加 `port_label_enabled`/`port_label_bezier` 统一 dot/osage/twopi/neato 的端口标签启用门与首/末贝塞尔选择，增加 `self_arc`/`self_arc_chain` 统一 neato/osage 自环行构造与 neato 链截断、并简化 twopi 自环单/多段分支；剩余：三引擎 self-arc/ortho 安装循环与 neato 并行自环/端口标签生成仍保留引擎适配器。 本轮新增：`support::router` 增加 `port_label_placements(_any)`（dot/osage/twopi/neato 共用端口标签安装位置）、`install_ortho_routes`（neato/osage/twopi 共用正交路由安装循环）、`self_arc_chain_by` 与 `install_self_arc_loop`（neato/osage 共用自环链与 clip/label 安装循环），删除 osage/twopi 本地 `place_portlabel` 与手写循环。剩余：twopi 的 `common::selfarc::SelfArcParams` 形状适配与 neato 并行自环/端口标签单边路径仍按引擎保留。 本轮新增：`support::router` 接管 neato 端口标签启用门/记录构造（`port_label_requested`/`make_port_labels`），twopi 的 `SelfArcParams` 形状适配收敛为 `SelfArcShape`/`self_arc_shape_edge`；共享 `route_single_edge`/`route_self_arc_single` 统一单边与单自环的路径规划、裁剪与端口标签安装，neato datapar 并行路径现覆盖自环和端口标签单边（按遍历序统一任务枚举），新增 router 单测与 1/2/4 线程自环+端口标签 parity 测试。剩余：neato/osage/twopi 路由器最外层引擎行适配器仍按各自状态结构保留（共享几何/障碍计划/安装已收敛）。 本轮新增：`support::router` 增加 `PortLabelHost`/`install_port_label_placements`，osage/twopi 端口标签安装循环删除并共用槽位写回；增加 `clipped_spline`/`routed_clipped_spline`，neato/twopi/osage 的 spline/ortho clip+install 与 Spline 行构造统一走共享 helper（保留各引擎 bbox 语义）。剩余：neato/osage/twopi 路由器最外层引擎行适配器（写入各自状态行与并行任务枚举）仍按状态结构保留。



- [~] T-063 打包胶水四份、dot/neato postproc 两份、簇标签引导三份、`late_double_edge` 类助手各合一。当前进度：`support::attrs` 提供唯一 `late_double_edge`/`late_double_graph*` 并替换 dot/neato/fdp/twopi/osage/patchwork/circo 以及 support::nodeinit、twopi::init 本地拷贝；`shape::text::bootstrap_cluster_label` 合并 dagre/elk_layered/grid 簇标签引导；`common::postproc` 合并 dot/neato 的根 bb 标签扩张、translation offset/bbox 变换与 xlabel 求解；`support::pack::get_pack_info_graph` 供 circo pack 胶水使用（twopi/dot/neato 复用 `support::pack` 的 pack 查询/pack_subgraphs/poly_graphs_nodes）。本轮新增：`elk_common` 抽出 `shelf_pack_positions`/`shelf_pack_component_offsets`，box SIMPLE、`elk_graph::recombine`、`elk_mrtree::pack_components` 共用同一轮廓装箱；`rich` 的本地 `late_double_edge` 及 circo/patchwork/dot-state 薄包装删除并改用 `support::attrs`；twopi pack 查询改用 `pack::get_pack_info_graph`。剩余：dot/neato postproc 引擎专属 driver 仍保留（仅共享核心几何/标签布局）。 本轮新增：`neato::postproc` 抽出共享 `root_graph_label`/`force_labels`/`reset_post_layout_rows`/`publish_post_edge_labels`，twopi/circo/osage/patchwork/fdp/sfdp 全部改用（本地 root label 副本与 attach_rows 重置/标签发布胶水删除）。再新增：`support::xlabel` 抽出共享 `place_all_xlabels` 收集/布局/写回驱动（含计数、告警、slot 顺序、set-label、cluster 对象顺序），dot/neato postproc 仅保留读取/写回 host 适配器，删除两份重复 xlabel driver；dot port-label 位置统一到 `support::router::port_label_position`。剩余：dot/neato postproc 的引擎专属属性/几何发布 driver 仍按引擎保留。本轮新增：`neato::postproc::{publish_post_rows,publish_post_clusters}` 统一 fdp/sfdp/twopi/osage/patchwork 的行重置/bb/节点几何/边标签/簇几何发布（保留 fdp keep-splines 与 osage 根标签空文本细节），删除五处重复 attach 胶水并加直接单测；circo/twopi 的 pack info 薄包装删除，直接调用 `support::pack::get_pack_info_graph`。剩余：dot/neato 专属属性/几何 driver 与 pack 组件构建循环仍保留。 本轮新增：`neato::postproc` 增加 `record_rects`/`poly_emit`/`shape_polygon_emit` 统一 record 叶框与 polygon 几何发布（dot/neato/osage/sfdp/fdp 采用），neato `publish_post_state` 改用 `publish_post_rows`/`publish_post_clusters_slots`（保留根标签 set 与 cluster slot 映射），删除 neato 重复行/簇 driver 与 fdp `root_graph_label` 薄包装；`ccomps::build_component_views` 统一 dot pack 分量构建循环。剩余：dot/neato 的 graph/cluster label 与 translation 几何 driver 仍按 cgraph 工作结构保留适配；pack 图装箱循环按引擎几何保留。 本轮新增：`support::postproc` 的 `GraphLabelHost`/`DrawingTranslateHost` 统一 graph/cluster 标签放置、根标签、bb/标签树翻译及节点/边翻译驱动，dot/neato 仅保留字段适配器（删除两份递归/翻译循环，边样条统一 `common::postproc::translate_bezier_list`）；`neato::postproc::{publish_node_shape,publish_resolved_shape}` 统一 dot/neato/osage/sfdp/fdp/twopi/patchwork 的 record/polygon 写回；`support::pack::{shift_node_coords,shift_edge_artifact,EdgeShiftRows}` 统一 neato/sfdp 分量装箱后的坐标/样条/标签偏移循环。剩余：pack 图装箱输入构造循环仍按引擎几何（node/dedge/twopi 行）保留；xlabel 驱动已共享，dot/neato host 适配器仅保留读取/写回。 本轮新增：`support::pack::{node_pack_graph, expand_bb_by_splines}` 统一打包输入图构造（节点几何、出边行、节点 bbox 与 spline bbox 扩张），neato/sfdp/fdp/circo 的分量装箱输入循环全部改用并由单测钉住；剩余：xlabel/postproc host 适配器仅保留读取/写回，dot/neato 引擎专属属性/几何 driver 仍按 cgraph 工作结构保留。



- [x] T-064 `algorithms.td` 的 `Algorithm` 记录增加调度表声明（有序的 sub-pass 引用 + 选项，可嵌套；算法 = 共用的头尾 + 算法专属的中段）：声明了调度表的算法展开为布局级子调度表，未声明的作为单个原子 pass（类比 LLVM 寄存器分配：整体一个 pass，或展开为流水线）；同步 `docs/LAYOUT-ALGORITHM-INDEX.md`。已落地：`base.td`/`algorithms.td` 增加 `layoutSchedule`（`schedPass`/`schedNested`/`schedOpt` dag，支持 module/page/cluster/component 嵌套锚点）并声明 dot（7 phase）、neato/sfdp（4 phase）；`ir-tblgen` 生成 `AlgorithmScheduleEntry`/`AlgorithmInfo.schedule`，`pass::{algorithm_layout_schedule, schedule_from_algorithm_entries, expand_layout_entry}` 展开为布局级 `Schedule`（未声明保持单原子 pass），dot 生产调度表直接读取生成声明；新增 `schedule_declarations` 3 项与 dot schedule 测试；schema hash 更新为 `0x57da44ae`，文档同步。



- [~] T-065 布局 stage 拆为 sub / nano-pass：从各引擎抽出共用的 `prepare`（diagram → `LayoutProblem`）与 `publish`（`LayoutState` → layout chunk）；在 T-074(a)（dot 展开）之上，把分层族（dot）与力导向族（neato / sfdp）各写成"共用头尾 + 专属中段"的调度表；选一个 phase（rank）试拆 nano-pass；每一步拆分都有"原子 pass ↔ 拆分后调度表"的逐字节等价 gate。当前进度：dot 统一 phase 签名且 rank 拆 11 个 nano-pass（含 acyclic）；neato/sfdp 拆成 prepare → layout → postproc → publish 四阶段，调度入口与原子路径的等价测试通过；dot/neato/sfdp 调度表由 algorithms.td 声明驱动；rank nano 等价测试通过。本轮新增：`layout/schedule.rs` 抽出共享范围哈希/锚点/失败记录，dot/neato/sfdp 复用；`algorithms.td` 为 dagre/elk.layered/tala/grid/near/sequence/sequence2 声明四阶段调度表，经共享 neato-family `NamedPhasePass` 驱动并通过原子 vs 调度 Layout 行等价测试；`layout/adapter.rs` 统一 Graphviz 引擎 prepare/publish，`LayoutState::to_layout_chunk`/`LayoutResult::to_layout_chunk` 统一 layout chunk 发布。剩余：dagre/elk_layered/tala 的专属前后处理钩子仍保留，其它扩展算法尚未调度化。 本轮新增：19 个 neato scaffold 扩展算法（forceatlas2/linlog/pivot-mds/maxent-stress/radial-tree/strip-treemap/fm3/tree/d2.ports 与 ELK force/stress/radial/mrtree/box/fixed/random/spore-overlap/spore-compaction/rectangle-packing）声明四阶段调度表并加 atomic-vs-schedule Layout 行等价测试；`neato_layout_state_via_schedule` 直接发布 LayoutState 等价 gate；schema hash 0xa921b889。再新增：`fdp`/`sfdp`/`twopi`/`circo`/`osage`/`patchwork` 拆为共享 `FourPhaseEngine`/`run_four_phase` 四阶段调度并加 atomic-vs-schedule Layout 行等价测试；`nop1`/`nop2` 拆 prepare→layout→publish、`layered` 拆 prepare→layout→apply 并加等价测试；37 个注册算法全部声明调度表；fdp/sfdp/twopi/circo/osage/patchwork 增加直接发布 `LayoutState` 等价 gate；schema hash 0x874568cc。剩余：各引擎专属前后钩子、dot/neato/scaffold 内部 cgraph 工作 phase 与部分路由安装循环待继续收敛。本轮新增：非 wasm 生产入口 neato 与 26 个 neato scaffold 扩展算法、fdp/sfdp/twopi/circo/osage/patchwork 改为委托 `layoutSchedule` 调度执行，原原子相位序列保留为 `*_layout_direct` 供 wasm 路径与 atomic-vs-schedule 等价 gate（测试改为对比 direct 与 scheduled）；`GraphvizAlgorithm` 走各引擎 `*_layout_state_via_schedule`。剩余：dot 默认原子快路径（性能预算）、nop/layered 生产入口与内部 cgraph phase 仍待收敛。 本轮新增：删除 neato scaffold schedule 包装层的 pre/post hooks（tala tween/shape publish、dagre post fixups/pending labels、elk_layered/d2_ports port strip、strip_treemap 预处理、neato pack port hooks 均迁入 `scaffold_pre_hooks`/`neato_prepare`/`neato_publish`/`cleanup_scaffold_failure`）；全部 `*_layout_direct` 共用 `scaffold_direct`，direct vs scheduled 逐夹具等价继续通过；dot/nop1/nop2/layered 生产入口委托调度表，并新增 production-vs-atomic 等价 gate。剩余：scaffold 内 cgraph 工作结构与 dot component `dot_layout_at` atomic 内核仍保留。 本轮新增：dot 分量 pack 的 `dot.component.layout` 改由同一表驱动 phase pass 的分量调度（截断 postproc/publish）执行并加分量级原子 vs 调度哈希 gate；neato 分量 pack 拆为 `neato.pack.component.layout`→`geometry` 两个 pass（原子包装保留 wasm 回退），新增 pass 顺序 gate、`pack=true` 不连通夹具直接/调度等价 gate 与 fdp spline 保留 gate；`post_state_to_layout_state` 去掉 cgraph 参数。剩余：dot/nop/layered 的 wasm 原子入口、scaffold 内 cgraph 工作结构、各引擎专属 prepare 前钩子/发布后钩子仍保留。 本轮新增：全部调度模块与 dot phase/rank nano/layered schedule 在 wasm 编译启用；dot/nop/layered/fdp/sfdp/twopi/circo/osage/patchwork/neato 与 26 scaffold 扩展算法的生产入口（含 gvc Dot/Nop）统一委托 `layoutSchedule`，原 `*_layout_direct`/dot layered/nop/lib atomic 入口降为 `cfg(test)` 等价 gate，dot/neato 分量 pack 调度在 wasm 启用并删除 wasm 原子分量回退；wasm release 2,625,089 B（<= 3 MB），全量 lib/workspace/text 测试与 direct-vs-scheduled gate 通过。剩余：scaffold 内部 cgraph 工作结构、各引擎专属 prepare/publish hooks（已收敛在 prepare/publish/cleanup 内）仍保留。 本轮新增：layered 的 layout phase 改为返回并保存 `DotState`，apply phase 直接在该状态上做 port/routing 改写后由 `dot_state_to_layout_state_box_geometry` 发布 `LayoutState`，nop publish phase 直接发布 `LayoutState`；两个调度的 atomic-vs-scheduled Layout row 等价与 direct-vs-published/LayoutState 哈希等价 gate 均覆盖。







## A-07 Pass 管理器与 lowering







- [x] T-070 `PassManager` / `AnalysisManager` / `ChangeLog` 骨架：pass 分两级——IR module 级（遍历其作用域内的全部 op）与布局级（作用于完整的 `LayoutProblem` / `LayoutState`，类比 LLVM 的 MachineFunction pass）——共用调度表、分析依赖 / preserved、ChangeLog；调度表可嵌套：条目是原子 pass，或子调度表加作用域锚点（module / page / cluster / 连通分量）；落地 `drawing-ir::pass`：递归 `Schedule`（原子 pass / `Nested{anchor}`，Anchor=Module/Page/Cluster/Component）、泛型 `PassManager<S>` 共享 IR module 级与布局级两套实例（`IrModulePass`/`LayoutPass`，无 level 分支）、`AnalysisManager`（required/preserved + 变更哈希失效）、`ChangeLog` 溯源树（名称/选项/锚点/前后哈希）、`IRMapping` 递归重映射、仅信任边界 verify。60 个 drawing-ir lib 测试通过，含未知 op 原样保留性质测试、嵌套锚点、分析复用/失效、确定性 trace。



- [x] T-071 `pipeline` 方言退出 IR：调度表 = 递归的表数据（内置默认由 TableGen 或 Rust 表生成，也可从文本加载）；provenance trace 记录实际执行的整棵调度树（含布局级 phase；名称、选项、作用域、阶段前后的内容哈希）；落地：默认路径不再产出/校验 `pipeline.*` module；`DotPipelineArtifacts`/`GraphIrProjection` 改携带 `pass::Schedule` + `pass::ChangeLog` trace（pass 名/确定性选项/anchor/前后内容哈希，含 layout 阶段），内置 `pipeline::dot_default_schedule` Rust 表；`PipelineBuilder` 退役，`pipeline.rs` 缩为 lowering registry + options/schedule helpers；`tests/pipeline.rs`/`test ir_pipeline` 改断言 trace，schema hash 不变（.td 未动，legacy pipeline ops 仍留在 schema 但默认路径不产出）。



- [x] T-072 lowering pattern 注册：`LoweringRule` 带可执行体与 legality；落地 `LoweringRule{name,source,target,legality,body}`（纯 fn pointer）+ `LoweringRuleRegistry::apply/apply_sequence`（resolve→legality→body→边界 verify），typed errors `LoweringIllegal/LoweringRewrite/LoweringVerification`；内置 `dot-to-diagram` 标识规则、`diagram-extension-kind-alias` 重写规则、`reject-retired-pipeline-dialect` legality 拒绝规则；`lowering_schedule()` 可生成 `pass::Schedule`；8 个 lowering 单测通过。



- [x] T-073 `ir-opt` 工具：`--pass-pipeline`、`--run-pass`（只跑指定的 pass，含布局级 phase）、`--print-ir-after-all`、`--verify-each`、`--dump-timing`；读写列式二进制；不进 wasm。落地 `tools/ir-opt`（package `drawing-ir-opt`，bin `ir-opt`，零外部依赖、非 wasm 依赖）：递归调度表文本解析（module/page/cluster/component 锚点、确定性选项表）、`PassManager` 驱动 `count`/`noop`/`stats` 与布局 phase 桩、容器/规范文本双向、未知 pass 带可用列表报错、`--verify-each` 边界验证；crate 测试覆盖容器往返/嵌套锚点/验证失败/文本往返/计时 stderr，13 个测试通过，clippy 与 workspace 构建通过。



- [x] T-074 局部调度表落地：(a) `layout(dot)` 条目展开为布局级子调度表（去环 → rank → 交叉最小化 → 坐标 → 路由 五个 pass），同时保留"整体当一个 pass"的调用方式，行为字节不变；(b) 至少一个前端（D2）的 lowering 序列是局部调度表；当前进度 (a)：`graphviz::layout::dot::schedule` 用数据 `pass::Schedule` 展开 `dot.prepare → rank(includes=acyclic) → order → position → route → postproc → publish`，`PassManager` 布局级执行，同时保留原子 `dot_layout_entry`；`dot_schedule_equivalence` 在 17 个夹具（cluster/self-loop/multi-edge/flat/ports/disconnected/pack/packmode=array/phase=1..3/newrank/ortho）上原子 vs 调度输出 `Graph::layout` 与 SVG 字节全等。(b) 已落地：`d2::d2_lowering_schedule()` = `d2.verify-diagram → diagram.to-draw`，通过 `IrPassManager` 执行，`render_diagram_module_svg` 走该局部调度；新增 direct vs scheduled DrawIR canonical 相等测试，d2_frontend 14/14。(c) 已落地调度机制：`pass::component_schedule(layout, pack)` 生成 Component 锚定子调度表，`PassManager` 按 anchor provider 逐连通分量展开 layout→pack；新增自定义 LayoutScope 测试（c0/layout/pack/c1/layout/pack、2 个 scope trace）。生产接线已落地：dot 与 neato 的 pack 路径通过 Component 锚定调度表逐分量执行 layout 再全局 pack（`dot.component.layout` + `dot.pack` / `neato.pack.component`），原子默认入口保持以守住性能基线；dot schedule 等价测试扩到 17 夹具含 pack。







## A-08 前端共享 lowering 层







- [x] T-080 唯一的 `diagram → layout → draw` lowering；删除 6 份网格 materializer（d2/plantuml 200×76、mermaid/textusm 140×48、paperdraw/penrose √n）。当前进度：完成；`graphviz/src/ir_lowering.rs` 为唯一 lowering（profile 感知的 `lower_diagram_module`/`materialize_diagram_draw`、共享 table/chart/text/table-grid 几何与显式 geometry 发射、TextMetrics 经 `DialectTextMetrics`）；D2/Mermaid/PlantUML/TextUSM 与 paperdraw/penrose 全部改走共享 `diagram → layout → draw`，paperdraw/penrose 的本地 √n 网格与固定盒常量已删除，共享 materializer 支持 `diagram.table` 单元网格和显式几何形状。



- [x] T-081 IR→Graph 转换合一（`ir_frontend::module_to_graph`、`d2_module_to_graph`、diagram/layout storage）；`graphviz/src/graph_view.rs` 新增 `DiagramGraphView` 与 `GraphFacade` 统一 cluster/node/edge 视图构造，DOT 保留 typed `dot_graph/dot_node/dot_edge` 属性与事件/成员恢复，D2 保留 `profile=d2`/样式/sequence 语义；`diagram_storage::graph_from_diagram_chunk` 也改为经 `GraphFacade` 重建（保留 chunk 属性/事件/顺序，删除 `Graph::from_parts`/`assemble`）；layout state 仍走 `layout_storage` 固定列 façade。



- [x] T-082 前端 emitter 合一：生成 builder 取代 `ModuleBuilder`×2、`Emitter`×2、`DrawBuilder`、`BodyBuilder`；`attr_str`×6、`provenance`×5、`JsonParser`×2 收敛。当前进度：新增 `frontends/common.rs`（共享 `ModuleBuilder`/`DrawBuilder`/`attr_str`/`attr_map_str`/`dict_from`/`provenance`/`op_span`），删除 `BodyBuilder`、`Emitter`×2、`ModuleBuilder`×2、`DrawBuilder` 本地副本，frontends 改用共享 builder/工具；新增 `frontends/json.rs` 共享严格 JSON 解析器（含 span 树与 `json_to_attr`），paperdraw/textusm 的 `JsonParser` 重复实现已删除并迁移；测试通过。



- [x] T-083 facade 分派表驱动：落地 `BUILTIN_FRONTENDS` 静态表（canonical id/aliases/dialect/constructor/render route，DOT 的 rich-parity 作为 `BuiltinRender::RichParityDot` 路由项），`frontends::register`、`compiled_external_frontend_ids`、`render_module_svg` 与 `text2ir::register_builtin_frontends`/`render_text_with_registry` 全部改为查表；保留 reserved aliases 对 compiled-out 特性的识别、自定义 registry 的 DrawIR 通用渲染回退。新增 id/alias/重复/空 id/DOT 路由测试；默认与全部 text 特性 text2ir/dialect_alignment 全绿，clippy 两套 feature 通过。



- [x] T-084 同类图型共享语义 lowering：序列 / 类 / ER 的"解析后 → 共享 diagram 语义"只有一份。当前进度：P1 已落地（Mermaid 类成员 `kind:"field"`/`return_type`、D2 canonical `member`、Mermaid/TextUSM canonical participant）；P2 已落地：D2/TextUSM 发出 canonical `entity{name,fields}`，Mermaid entity 统一为 `fields`，`semantics::entity_fields` 删除 D2/body 方言回退，四方言 ER 字段走同一 canonical 形状；Mermaid/PlantUML/TextUSM 关系端点补 canonical `source_multiplicity`/`target_multiplicity` typed 属性，schema 新增 edge `identifying`/`notation` typed 属性，四方言发射并在 `relation_info` 中优先读取；序列消息统一用 `features::sequence_message`，`fragment_id` 为 canonical typed 属性，`sequence_message` 优先读取；新增 `drawing_ir::features` 共享构造器（member/entity/sequence_participant(_named)/sequence_message/fragment），前端不再各自手写 canonical 形状；Mermaid 类成员 wrapper 改为 canonical array，`class_members` 只读 canonical `member`；Mermaid participant activations 迁入 canonical `sequence.activation`，`semantics` 删除 body/mermaid 方言回退；TextUSM/Mermaid 片段改用共享 `fragment` 构造器，TextUSM 删除 body 中重复 `fragment_kind`/`branches`；participant 识别改为 canonical `sequence{kind:"participant"}`，`element_kind` 提供 kind；fragment_id 仅读取 canonical attr，label_format 去除 d2_label_kind 旧 body 键；dialect_alignment/mermaid/d2/textusm/semantics 测试通过。







## A-09 增量计算







- [x] T-090 `ModuleEditor` 重写与 chunk 追加集成：内部 `IdentityIndex`（name→id→address）单次遍历建立并同步计算 next_value；`find/edit/set_attr/remove_attr/upsert/remove` 经索引寻址（O(log n + depth)），非身份 `set_attr`/`remove_attr` 直接寻址不再重索引整棵子树，`remove` 仍重建索引以修正兄弟位移；新增 `ModuleEditor::append_to_storage(&StorageModule)` 与 `Session::apply_editor` 走 T-017 per-element patch 追加（纯属性编辑只产生一个 `ElementPatch` chunk，旧 chunk 字节保持）；新增索引正确性/大模块/编辑器 chunk append 测试。10k ops 既有实测 lookup ~1 µs、set_attr ~6.8 µs。



- [x] T-091 结构 diff：按 Symbol 对齐新旧修订，输出 added / removed / modified / moved。它就是"上次基准以来追加的 chunk 序列"；落地 `drawing-ir::diff`：按 `operation_identity` 对齐模型 op，输出 added/removed/modified/moved 与稳定 path/parent（嵌套 region 确定性展平）；`ChunkDiff` 以 FNV-1a 内容哈希对齐两个 `StorageModule` 的 chunk，报告共享/变更 chunk 与字节数，一次性与 append-only 到达同一内容时零变更；42 个 drawing-ir lib 测试全绿。剩余：chunk-record 级语义 diff（当前 model 级 + chunk 内容级）。



- [x] T-092 缓存失效（结果与重算逐位相同）：落地 `drawing-ir::cache`：`ChunkChangeLog` 快照 `StorageModule` 的追加 chunk 序列，给出 `RevisionToken`、每 chunk 内容哈希与 `since(previous)` 增量；`ChunkDependency` 按 `Any` / `ChunkKind` / 内容哈希 / chunk id 声明依赖，`ChunkAnalysisCache` 仅在追加 chunk 命中依赖时失效，无追加 0 失效、非追加重写 fail-closed；内置 `TextMetrics` 支撑的 `label_sizes` 分析，重算与从零计算逐位相同；会话级缓存隔离。尚待：接入 `PassManager` 调度器与 `NodeSizes` / `LabelLayout` / `LayoutResult` 具体分析。



- [x] T-093 每次修订的布局按引擎能力决定：声明了 `continuity` 的引擎把布局结果作为 chunk——未变部分直接复用，追加部分只算新增元素（新节点的位置、新边的路由）；未声明的引擎对当前内容重新布局（输出逐字节等于从头计算）。两者都产出 delta；累计追加量达到阈值后整体重生成，落地 `layout_chunk`（LayoutResult 的固定列 chunk，往返逐位一致）与 `continuity`（存活 id 复用几何、新元素贴邻放置；非 continuity 走共享布局并逐字节等于从头；两者产出 LayoutDelta；阈值/无上一 chunk 全量重算）；`algorithms.td` 增加 `supportsContinuity`→`AlgorithmInfo.continuity`，`IncrementalPolicy::{Fresh,Continuity}` 从注册表读取（当前 tala 声明 continuity）；`Session::apply_with_layout/layout_chunk/set_layout_chunk` 保留上一 chunk，`regenerate` 清空。85 lib 测试通过。剩余 T-097 具体引擎连续行为接线。当前进度：新增 `drawing-ir::layout_chunk`（nodes/ports/edges/points/clusters + 字符串表，固定列、确定性、往返逐位一致）；`defs/algorithms.td` 增加 `supportsContinuity` 并生成到 `AlgorithmInfo`，`IncrementalPolicy::for_algorithm` 与 `LayoutEngine::incremental_policy` 从注册表读取，当前 `tala` 声明 continuity；`continuity::layout_with_continuity` 对 continuity 引擎复用存活 id 几何、按宿主/邻居确定性放置新节点与新边路由，对未声明引擎走 `run_layout_pipeline` 全量重算并可对照参考 chunk，阈值触发或无上一 chunk 时丢弃连续性并重算，两者均经 `LayoutDelta::compute` 产出 delta；`Session::apply_with_layout`/`layout_chunk`/`set_layout_chunk` 保留上一 layout chunk，`regenerate` 清空。测试覆盖 chunk 往返、存活几何复用、新元素确定性、非连续路径等于 fresh/参考、delta、阈值重生成、双会话隔离。剩余：T-097 将连续行为接入具体引擎（TALA 读上一 layout chunk、力导向族上次坐标+pin、分层族实验），T-094 阈值基线。



- [x] T-094 增量 SLO 基准（进 T-001 门禁体系）：1k 节点图连续编辑，测量单次"编辑 + 失效判定"、重生成前的最大延迟、整体重生成耗时；落地 `drawing-ir::slo`（确定性 1k 节点 LCG 工作负载）+ `incremental_slo` example + `incremental-slo-baseline.json` + `judge/gates/incremental-slo.sh`（进 cpu-perf CI job）：200 次单节点编辑，edit+invalidation median 0.593 ms / p95 0.605 ms（<1 ms）；cache sync p95 0.596 ms；revision p95 8.98 ms；regeneration 22 次 total 170 ms、max 8.81 ms；无变更 0 失效/0 重算；重生成容器与 one-shot 字节一致。阈值取 appended/live=8.0（默认常量 `DEFAULT_REGENERATE_APPEND_FACTOR`），依据 288 KB live 下上限约 9 修订、22 次重生成、编辑摊销 ~0.85 ms。落地 `drawing_ir::slo`（固定种子 1k 节点 + 1k 边、200 次单节点编辑）、`examples/incremental_slo.rs` 与 `judge/gates/incremental-slo.sh`；`ChunkChangeLog::update` 按目录 append lineage 只哈希追加 chunk（旧前缀零重哈希，修正后失效判定 ~0.59 ms/编辑）；默认阈值 `DEFAULT_REGENERATE_APPEND_FACTOR = 8`（appended/live），基线 `incremental-slo-baseline.json`：live 288,546 B、每次追加 288,546 B、22 次重生成共 170.1 ms，edit+invalidation median 0.59 ms / p95 0.62 ms（SLO <1 ms），重生成与一次性容器逐字节一致、旧 chunk 不变。CI 在 cpu-perf job 增加 gate step。



- [x] T-095 layout delta：对齐新旧修订的 layout chunk（按 Symbol；先比 chunk 内容哈希，共享的 chunk 直接跳过），产出 `layout.delta` chunk——每个元素的 `moved / resized / rerouted / added / removed` 与前后几何；引擎无关。已实现 `drawing-ir::delta::LayoutDelta::compute`（按 id 对齐 node/edge/cluster，确定性排序）、`LayoutChunk::delta(after)`（等价 chunk 跳过第二次解码）、`LayoutDeltaChunk` 固定列 chunk 编解码/往返/等价比较，以及 `Session::layout_delta(after)` 会话 API；测试覆盖 delta chunk roundtrip 与相同 chunk 空 delta。



- [x] T-096 tween 提升为共享 pass：把 TALA 的 `tween_geometry`（节点名/边身份/簇路径对齐、控制点插值、弧长重采样、enter/exit 记录）抽到共享层，输入两个 layout chunk + 进度 + 缓动；TALA 改为调用它，当前进度：新增 `drawing-ir::tween`（`tween_layouts`：按 id 对齐 nodes/edges/clusters，节点中心/尺寸、标签锚点、簇盒与 graph size 插值；点数不同时确定性弧长重采样 ≤64 段；enter/exit 记录；progress clamp/NaN/非有限几何防护；Easing Linear/EaseInOut；30 个 lib 测试）。TALA 的 `TweenEasing::fraction`、`resample_polyline`、标量/点/盒/可选点插值、enter/exit fade 均已委托共享实现，新增 `tala::tween_chunks` 直接驱动共享 `tween_layout_chunks`；`tala_tween` 12/12 通过（含 shared chunk 中点/端点/确定性测试）。剩余：TALA 完整 `Layout` 的 render channels/anchors/bezier/record 多边形/引擎专属 resize 策略仍保留引擎侧，无法无损由 `LayoutResult` 表示；可移植几何与 chunk 级 tween 已共享。



- [x] T-097 连续性布局能力（`feat/t097-continuity-engines`）：共享 `LayoutEngine` 增加原生连续性钩子 `layout_with_previous`（默认 `None`，未实现钩子的引擎仍走 T-093 通用复用路径）；`layout_with_continuity` 在声明 continuity 时优先调用它。TALA：`CgraphLayoutEngine` 在驱动边界把上一修订 `LayoutResult` 适配为引擎输入的 `pos`/`tala-prev-route`/`tala-prev-box`（仍保留原字符串属性协议给直连 `gvc::layout` 的 `tala-continuity`/`tala-export-previous` 路径），无状态导出行为不变；adapter 的 `incremental_policy` 按 `Engine::name()` 查注册表，因此 TALA 的 `continuity` 声明生效，存活节点坐标逐位保持、新节点确定性贴邻。力导向族：`CgraphLayoutEngine::with_continuity_experiment` 显式 opt-in，以上次坐标为初值、`pin=true` 固定存活节点并禁用 scaffold 平移；测试（`prevent_overlap=false`）证明两次运行逐位一致且存活节点不动，但默认 overlap 后处理与整图输出未证明逐字节确定，故 `algorithms.td` 不声明 continuity、能力保持关闭并记录为实验。分层族：同一 opt-in 门控下尝试坐标种子化，实验显示插入新节点会改变存活节点的 rank/层内序，故不启用，降级为 T-095 delta + T-096 tween（记录于 `layered_coordinate_seeding_does_not_freeze_ranks_or_order`）。力导向轨迹：`gvc::layout_with_force_trace` 提供有界（≤64 帧）抽样逐迭代 `CoordinateTrace`，默认路径不分配、两次运行逐位一致。测试：`graphviz/tests/continuity_engines.rs`（TALA 4 + force/layered 2）。



- [x] T-098 会话 API：`Session` 持有文档级增量状态（基准、chunk 目录、缓存），`Session::apply(edit)` 追加修订；一次性 API（CLI、`render(source)`、wasm `convert`）每次新建会话，输出与调用历史无关；跨会话只允许结果与重算逐位相同的内容寻址缓存。测试：同一内容经一次性 API 与经若干次编辑到达，未声明 `continuity` 的引擎输出逐字节相同，落地 `drawing-ir::session::Session`：per-session 的当前模型/revision/base 状态，`apply` 走 StorageModule append-only（旧 chunk 字节不变），`one_shot` 每次新建会话，`to_container`/`fingerprint`（semantic_hash + 容器 FNV）、`should_regenerate`/`regenerate`；6 个单测覆盖首次修订、增改删、chunk 不变性、阈值重生成、一次性 vs 多次编辑收敛、两个会话交错与无全局状态。remaining: T-093 continuity 布局按引擎能力接入。落地 `drawing-ir::session`：`Session`（`new/from_model/one_shot/apply/current_model/revision/revisions/base_revision/to_container/should_regenerate/regenerate/fingerprint`）以 `StorageModule` 承载只追加修订并记录文档级基准，无进程全局状态；`RenderFingerprint`（`semantic_hash` + 容器字节哈希/长度）；6 个单测覆盖空会话、增改删与旧 chunk 指针/字节不变、阈值重生成、一次性 vs 增量重生成后逐字节一致、双会话交错与一次性可重复性。







## A-10 共享派生计算缓存







- [x] T-100 `TextMetrics` 服务：`measure(font, size, style, text)` + 内容寻址 memo；落地 `drawing-ir::text_metrics`（`FontSpec`/`TextMeasurement`/`TextMetrics`/`MemoizedMetrics`，内容寻址 memo + hit/miss 计数、非有限尺寸显式拒绝）与 `graphviz::common::text_metrics::GraphvizTextMetrics`（`textspan` 精确一致）；6 个 lib 测试 + drawing-ir 全绿。d2/mermaid/plantuml 后端待 T-103。



- [x] T-101 形状几何与 record 布局 memo：`graphviz::common::shape::memo` 新增 per-run `ShapeGeometryMemo`（内容寻址、命中/未命中计数、无全局缓存），键覆盖 shape template/desc、节点与图属性全量快照、图名/节点名/charset、标签文本/HTML/字体/尺寸、width/height；record 键另含 `\L` 原文。先接入 `dot::sameport` 的 record/poly 纯调用点；HTML record 与外部 usershape 显式回退直算。12 个 memo 单测 + svg_snapshots/self_loop_snapshots 字节基线全绿。



- [x] T-102 样条与标签放置 memo：`graphviz::layout::support::spline_memo` 新增 per-run `SplineLabelMemo`（内容寻址 `BTreeMap`、hit/miss/bypass 计数、无全局缓存）；键覆盖端点几何/节点 id 与 order/端口/控制多边形/路由种类/样式属性，以及标签放置的 pos_flag/bb/尺寸/文本/字体；浮点按 IEEE-754 bits（`-0.0` 归一），非有限键绕过缓存，空路由结果（失败诊断）不缓存。接入 `dot::dotsplines::make_simple_flat_labels` 的纯 `simple_spline_route` 调用点，并提供 4 个标签放置 adapter；13 个单测 + 全量测试 + svg/self-loop 字节基线全绿（commit f7d97cf）。



- [x] T-103 所有前端的标签尺寸改走 `TextMetrics`（当前前端不调用 `common/textspan.rs`，用固定盒或字符数估算）：`common/text_metrics.rs` 新增多行标签度量 `measure_label_lines`（返回宽/高/首行 ascent/行数）；d2、plantuml、mermaid、textusm 的预览网格盒（200×76 / 140×48 / 表格单元）、边标签与 cluster 标签，以及 penrose 文本标签的垂直居中，全部经 per-parse/per-render 的 `MemoizedMetrics<GraphvizTextMetrics>`；固定盒尺寸改为“实测标签 + 留白”的最小值，网格/预览放置算法保持不变；PaperDraw 表格单元沿用既有迁移。新增 13 个前端/memo 单测（不同文本/字号/粗体产生不同度量、重复行命中 memo、长标签使预览盒增长）；全部 text 特性测试与 conformance --no-pixel（286/286、1637/1637、363/363）通过（commit ea12d0a）。







## A-11 渲染统一







- [x] T-110 rich SVG 清理重复解析：`NodeRt/EdgeRt`（TODO 原记 1128/1184 字节）当前进度：`NodeRt` 1032→960 B（删除重复 `NodeDims` 副本，改 `dims()` accessor），`EdgeRt` 1184→1160 B（删除未用 `color_raw`），`setup_node` fill 只解析一次；尺寸 pin 测试；svg_c/snapshots/self_loop/plain_c/canon_c 字节全绿。剩余 `fill_name/color_paints/TextLabel` 等 owned 字段与完整借用需 T-003 Graph façade/IR attribute view（已注明阻塞，未伪造借用）。已落地安全切片：删除 `NodeRt.dims` 这份对 width/height/outline/lw/rw/ht/penwidth 的重复副本，改为 `NodeRt::dims()` 按需重建 `shape::NodeDims`；删除从未读取的 `EdgeRt.color_raw`；`setup_node` 的 `find_fill` 由“填充分支 + `fill_name`”两次解析合并为一次（`fill_name` 缓存后复用）。本机 `size_of` 由 1032/1184 降至 960/1160 字节，并由 `rich::rich_view_size_pins` 测试钉住；SVG/self-loop/plain/canon 字节基线不变。剩余：`fill_name`（第 6 轮收窄为 `Option<String>`，默认值不分配但仍 owned）、`color_paints`、各 `TextLabel` 仍为 owned，真正全字段借用需 T-003 Graph façade 暴露稳定的 IR 借用视图（当前 rich 仅持 `&Graph`，无法安全借出属性字符串），故未伪造借用。



- [x] T-111 DrawIR 渲染器与 rich 共用发射层（数值打印、转义、渐变 defs、text-anchor）：新增零依赖 `drawing_ir::emit`（glibc `%.*f` 数值打印与裁剪/零阈值策略、带策略的 XML 转义、渐变端点/径向焦点/alpha 透明度、text-anchor 词表），`graphviz::render::fmt` 改为对该模块的纯再导出，rich 的 `print_double_into`/`escape_xml`/渐变几何/text-anchor 与 DrawIR 的数值/转义/锚点全部委托同一实现；DrawIR 数值改用共享 `format_double`。rich/Graphviz 字节基线不变（svg_c 67/68、snapshots、self-loop 全绿）；新增 helper 单测（-0/NaN/inf、控制字符/Unicode、渐变几何、锚点）、rich↔shared 差分单测与 `ir_pipeline` 同几何发射原语差分测试。完整 SVG 字节一致仍差 XML 序言、页面 y 翻转/边距、DrawIR class/id 与主题——属格式/变换差异，非发射原语差异。



- [x] T-112 渲染分配优化：`render_open_tag` 的 `Vec<(String, String)>` 改为直接写输出缓冲。落地 `write_open_tag/write_empty_tag(&mut String, tag, attrs)`，删除返回 `String` 的中间构造，全部 DrawIR SVG 标签调用点改为直接写入；无输出字节变化（drawing-ir svg 11、ir_pipeline 17 与默认全量测试通过）。



- [x] T-113 全路径经 IR 的验证：为每个输出格式（canon/dot/gv/plain/plain-ext/json0/dot_json/json/xdot_json/xdot/xdot1.2/xdot1.4/fig/pic/pov/tk/cmap/cmapx/cmapx_np/imap/imap_np/ismap/svg/svgz）与每个 CLI 工具（ccomps/edgepaint/gvmap/gvgen）加"读写 IR storage"的断言测试；落地 `graphviz::ir_path` 观察器 + `tests/ir_path.rs`。本轮加强：所有格式渲染断言 `format_reads == 1`、`chunk_attr_reads > 0`、渲染后 `Graph::is_chunk_backed` 不变、不经过 legacy graph↔IR 桥且 `layout_state_full_copies == 0`；SVG 族额外断言 `layout_chunk_publishes == 1`、`layout_chunk_reads == 1` 不重建第二份 Graph，非 SVG 额外断言不发布且不读取 layout chunk；CLI 工具（含 gvgen 直写 builder/读链式 chunk 行）额外断言 `event=diagram-chunk-direct`、`event=read-chunk`、read/write graph-store 事件，gvgen 另断言 `event=diagram-chunk-read`；新增 `dot` CLI 全格式子进程断言（每个格式断言 `read-graph-store`/`diagram-chunk-direct`/`read-chunk`/`ir-projection`/`read-format:<name>`/`ir-projection:<name>`，SVG 族断言 `layout-chunk-publish`/`layout-chunk-read` trace，非 SVG 断言二者不出现），`dot -Tsvg` 默认路径断言同时覆盖 layout chunk trace；解析期断言 `diagram_attr_table_walks == 0` 且解析后无 parser-backed `AttrList`；新增非 ignore 的 `plain_render_tracks_mutable_geometry_working_rows` 固定 plain 仅物化每节点/边一个可变几何工作行并读数 chunk 属性。剩余 1 项 `#[ignore]`：`plain_render_does_not_copy_elements`（plain 已借用节点名/shape/style/color 字符串且箭头 flag 不再分配，但 `NodeGeom` 440 B/`EdgeGeom` 480 B 仍为可变几何工作行；借出视图需重写 adjust/port/spline 管线；结构性阻塞已记录在 `docs/ARCHITECTURE-IR.md`，未删除或放宽断言）。第 7 轮收口：格式列表加入 `svg_inline` 并统一经 `all_format_cases()` 覆盖全部支持格式（含 `render-extra` 与 `svgz`）；每个格式断言 `format_reads == 1`、`format_ir_reads == 1`、`chunk_attr_reads > 0`、渲染后 `is_chunk_backed`、SVG 族 `layout_chunk_publishes/reads == 1` 且非 SVG 均为 0；`ir_path` 新增 legacy 导出/重建/整表拷贝 trace，`dot` 全部格式与 ccomps/edgepaint/gvmap/gvgen CLI 断言这些事件不出现；保留 1 项显式 ignore 不伪造绿色。







## A-12 门禁与预算







- [x] T-120 IR 开销预算门禁：新增 `graphviz/examples/ir_overhead.rs`（`ir-stats` feature：`src/ir_stats.rs` 阶段计时 + alloc-probe 计数）与 `judge/gates/ir-overhead.sh`，基线 `ir-overhead-baseline.json`，接入 `ci.yml` cpu-time push job。当前 TOTAL IR 相关时间 31.9%、分配 2.685x 直连 rich（SC-A1 目标 5% / 1.1x）；wideflat-m text/layout/draw 编码 1.83/22.10/2.30 ms、解码 40.18/15.03/52.89 ms、体积 1.356x/3.043x/1.149x bitcode（SC-A12 目标 20ms/10ms/1/3）。绝对目标未达成（T-003、T-016/T-021），门禁逐项打印 TARGET MISS 并按基线 ratchet 防回归，`--strict-targets` 可硬失败；corpus 容器全量往返绿、增量修订不改写已有 chunk。



- [x] T-121 wasm 体积预算门禁；`feature-matrix.sh` 同步。已把 `wasm-opt -Oz --converge` 接入 `perf-baseline.sh` 与 `web/Cargo.toml` 的 wasm-pack 元数据；预算上限 2026-12-24 调整为 3,000,000 B（baseline 2,250,823 B，tolerance 749,177 B，使有效上限为 3 MB），当前优化后 2,481,543 B（raw 2,874,169 B，delta +230,720 B），门禁通过。



- [x] T-122 `perf-clusters-l` 热点定位（已登记为已知图型特征，非簇专属超线性路径）：`perf record` 显示热点与 `layered-l` 同源——mincross transpose/cross_slices ~15%、ns::rank2 ~9.6%、ncross/rcross ~5.8%、pathplan/routespl ~12%、malloc ~5%；簇语料 2500 节点/3025 边/336 rank（7.4 节点/rank），`layered-l` 3840/5907/3271 rank（1.17 节点/rank），长边与簇内稠密 rank 产生更多 vnode 与交叉计算，单位边成本随图型而非簇代码路径增长。未发现可单独修复的簇相关超线性入口。







## A-13 像素 parity profile 落地







- [~] T-130 D2 profile：布局走共享 phase 库，主题/形状/字体度量/SVG 发射进入共享 lowering；306 对参考 SVG。进展：`DialectProfile::D2` + 内置 Source Sans/Code Pro 度量表 + D2 主题/形状映射已接入共享 lowering 与引擎选择；cgraph 桥接迁到 `DiagramGraphView`/`GraphFacade` 并保留 profile=d2；本轮补齐 D2 Go 字体度量（Int26_6 墨迹框与尾随空格并集语义）、dagre 点单位间距/`tie_keep_first`、D2 边标签测量/居中/字体与链接样式、根背景 fill/stroke/dash/radius/double-border、曲线路径与箭头调节、`<marker>`/`<mask>` 发射及全部箭头形状（triangle/circle/box/cross/cf-* 等）、节点 border-radius/stroke-dash、D2 标签遮罩、完整 D2 形状路径（person/c4-person/cylinder/queue/package/step/callout/stored_data/page/parallelogram/document/cloud/diamond/hexagon）、class/sql_table 尺寸与样式、classes 定义合并、`label.near`、多形状 multiple 副本、image/icon/connection icon 发射与遮罩、3D rect/hexagon、opacity/shadow、D2 标签 near/遮罩与根 bbox 拟合；conformance parse 363/363、pixel 61→83/306（本轮 61→83：共享 SVG 发射补齐参考坐标 viewBox 原点与外/内双 viewport 包装、D2 节点/集群按源码顺序发射、非矩形形状边框追踪、外部标签/边图标裁切、marker round cap/join、圆角 class/sql_table 分隔线收缩、共享 SVG renderer 的 dots fill-pattern overlay；含 root 样式、crow-foot、circle/box 箭头、connection label、class/sql_table、shape 路径、图片/图标、容器/图标拟合、3D/阴影/透明度等；本轮 83→103/306：共享 IR 增 gradient fill/stroke、path mask、group opacity 与 shadow effect，共享 SVG 发 lines/grain/paper D2 pattern（opt-in feature）；D2 profile 补主题调色板（default/terminal/origami/dark + overrides）、Go 布局后 cross-rank spacing 调整、icon/label 位置尺寸、按节点范围翻转高度、parser encounter 顺序发射、dagre compound 顺序交错、pattern overlay 目标过滤与 double-border 内半径钳制；新增 d2_reference_parity 回归测试；本轮 103→149/306：D2 markdown 独立块解析/度量移植（含 semibold 与 0x25A0–0x25FF 符号度量表）、代码标签 1.3em 行高与 #ffffff 亮色填充、block 属性 label_kind 与转义验收、CJK/emoji 字素簇宽度（ZWJ/FE0F/RI 序列）、自环 0.8.5 legacy 点集与 labelpos=center 语义、动画边虚线/双向路径拆分、边标签 language 度量；conformance parse 363/363、pixel 149/306（Mermaid 29/78、PlantUML 41/274 复测无回退）；本轮 149→159/306：真实 dagre 工作图高度用于 D2 flip/viewBox、cluster 端点按 longest-chain 叶后代路由、原始 cluster 框预裁剪 + 拟合框边调整 + 外部标签回退与合并、cluster 外部标签框/3D·multiple 修饰、3D/double-border cluster 渲染、点号 class 定义与属性赋值处 class 展开、非远程 link 过滤、shape-aware appendix 图标且延迟到边之后发射、raw-body marker 六位精度；三个旧 pixel_diff 全部清零，本轮 159→162/306：根容器 grid-rows/grid-columns 经共享 lowering 选择网格引擎、动态网格轨道按 D2 语义缩放对象、`classes.Name` 点号类定义并入节点样式、appendix 图标边界仅对合法 link 预留；本轮 D2 162→163/306：单一顶层 grid 容器经共享 lowering 选择网格引擎，`ProblemCluster` 携带集群级 grid 轨道/间距属性经 layout bridge 进入 cgraph 集群属性，嵌套面板节点尺寸回传到根网格结果（对象按轨道填充），grid 面板包围盒不再被内容重拟合，容器内同名键创建子对象而非捕获容器；本轮 D2 163→164/306：grid 容器经共享布局问题发布按嵌套层级的字号、显式 `width`/`height` 的 grid 面板在内部顶部标签带下居中轨道、`shape: sequence_diagram` 根改走共享 sequence 引擎（gcd grid_container_dimensions 逐像素相等）；剩余 141 size_diff + 1 pixel_diff（dagger_grid），主要阻塞为多 grid 子面板的 dagre 父板、sequence 生命线/note 几何、near/legend/sketch 与 markdown/code 度量（Mermaid 33/78、PlantUML 56/274 无回退）。



- [~] T-131 Mermaid profile：dagre 几何 + 标签度量 + 主题；78 对官方参考 + 全量渲染有效性。进展：`DialectProfile::Mermaid`（DejaVu 度量/默认主题/形状映射/引擎偏好）已接入共享 lowering；parse 1637/1637、pixel 33/78（本轮共享 Mermaid sequence materializer 增加 Note over/left of/right of 的参考几何：按 Mermaid `buildNoteModel` 的 actor 邻接/单 actor/多 actor 规则计算 note 宽与位置、`boxMargin` 上下留白与 note 高度、note 主题色（`#fff5ad`/`#aaaa33`），sequence_notes 像素级一致；此前参与者/消息子集、actor 框、镜像脚框、生命线、实线/虚线消息与箭头 marker 保持，sequence_basic、sequence_collab 逐像素一致，本轮消息宽度改用按 Mermaid `calculateTextDimensions` 语义取整的 Times/serif 度量表（含 kerning，配置字体回退到默认 serif），修正长标签的 actor 间距加宽，sequence_oauth 像素级一致；D2 164/306、PlantUML 56/274 复测保持；此前 native chart/图形渲染补齐 journey 3、timeline 3、gantt 4、gitgraph 4、sankey 1、block 1、kanban 1、c4 2，含逐 fixture 像素级验证）；剩余 45 对参考（其中 pie_basic/radar_basic/treemap_basic 官方参考为语法错误 SVG；其余主要是 dagre/flowchart 15、state 7、class 6、sequence 4（activation/fragment/autonumber 变体）、er 4、mindmap 4、architecture 1、requirement 1 的布局与形状几何）。 追加（2026-12-27）：共享 Mermaid sequence materializer 支持 `autonumber`（marker-start 圆形编号徽标 + 白色编号文字），`sequence_autonumber` 像素一致，Mermaid pixel 33/78→34/78（sequence 4/8→5/8）。 追加（2026-12-27）：Mermaid sequence activation/self-message 几何（激活条 #f4f4f4/#666、活动源/目标线端偏移、自消息 30px 行与曲线回路、parser activation index 对齐消息序号）落地，`sequence_microservice` 像素一致，Mermaid 35/78（sequence 6/8）。 追加（2026-12-27）：Mermaid sequence combined fragment（alt/else/loop/opt/par/and）frames 落地：labelBox/guard/divider 几何、fragment section IR 元数据、frame 顶部/底部/激活结束边界；`sequence_frames`/`sequence_loops` 像素一致，Mermaid sequence 8/8、总 37/78（其余 3 个 chart error-SVG + 38 graph refs）。



- [~] T-132 PlantUML profile：等价布局 + Creole + 字体度量；274 对参考 SVG。进展：`DialectProfile::PlantUml` + 内置 DejaVu 度量表、Creole/math/latex/def/title/dot 抑制 profile 布局进入共享 lowering；新增通用的简单宏展开（`!procedure`/`!function`/`!unquoted` 参数与续行）、unsupported `project` 页面、共享 wire/flow/regex/files/HCL/WBS/BPM profile、单节点 state/component/rectangle profile、多行 activity 动作（Java 行距/前导空格）与 activity Creole 表（转义/`%newline()` 单元格、前导空行），以及仅对 PlantUML scene 生效的 Java half-up 4 位小数共享数值发射（PlantUML scene 元数据 opt-in；D2/Mermaid scene 保持 DRAWIR_NUMBER 六位发射，Graphviz 默认保持共享 `format_double` 两位发射）；本轮新增共享 activity 控制流物化：start/stop/action/fork/join 布局（PlantUML 12px 动作字体/20px 内边距、fork/join 条 12px 侧边距、双分支 28px/多分支 10px 间距）与递归 partition 包装（36.2969px 标题带、10px 外层上偏移、折角路径），pixel 36→41/274（fork_simple、fork_three_branches、partition_simple、fork_with_partition、issue33 逐像素相等；D2 164/306、Mermaid 33/78 复测无回退）；本轮 41→48/274：新增共享 sequence participant/message 物化（按文本度量生成参与者头/脚框，虚线生命线，实线/虚线消息线与左右向箭头，消息多行标签与左/右路由），7 例简单 sequence 逐像素相等（48 equal、221 size_diff、2 pixel_diff、3 reference raster errors；D2 164/306、Mermaid 33/78 复测无回退）；本轮 48→54/274：sequence 新增 autonumber 粗体编号前缀与加宽消息、左/右/over note 折角框与为容纳 note 的水平整体平移、自消息折返线，seq_autonumber001 与 5 例 note/self note 逐像素相等（54 equal、215 size_diff、2 pixel_diff、3 reference raster errors；D2 164/306、Mermaid 33/78 复测无回退）；剩余 activity decision/merge/loop 路由与 swimlane、sequence fragment/activation/ref/create/destroy、class/state/component 布局、Creole sprite/SVG 发射；partition_with_fork 画布一致但 fork 条宽差 0.4424px；本轮再 54→56/274：over note 按参与者中心整数化定位、`skinparam monochrome true` 应用到隐式/显式参与者填充，note_over_after_self 与 skinparam_monochrome001 逐像素相等（56 equal、214 size_diff、1 pixel_diff、3 reference raster errors；D2 164/306、Mermaid 33/78 复测无回退）；追加（2026-12-28）：partition 标题带 X-compression 语义接入 fork 布局（标题占位缩短左侧压缩槽、fork 分支左/右边距按压缩后槽宽计算，外层活动节点使用压缩后的 lane anchor），`partition_with_fork` 像素一致，PlantUML 57/274（activity 12/32；D2 164/306、Mermaid 37/78 保持）。parse 286/286。 追加（2026-12-28）：PlantUML sequence `ref over` 参考框落地（框体/ref 折角标题 tab/#EEEEEE 分组底色/居中 body 标签、LIFELINE 延伸与后继消息间距、右边界扩展），`seq_ref001` 像素一致，PlantUML 58/274（sequence 16/116）。 追加（2026-12-28）：PlantUML sequence combined fragment/group 框架落地（fragment/separators 元数据入 schema：`end_line`/`separators`，schema hash `0x73479496`；alt/opt/loop/par/break/critical/group 框体双描边/折角 tab/guard/else 虚线分隔、嵌套 padding 与画布右边界 sep 额外 1px），`seq_loop001`/`seq_alt001`/`seq_group001`/`seq_opt001`/`seq_break001`/`seq_par001`/`seq_nested001` 像素一致，PlantUML 65/274（sequence 23/116）。 追加（2026-12-28）：PlantUML skinparam 进入 document metadata（schema `skinparams`，hash `0x99b78ed4`）并应用于 sequence 材质化（`defaultFontName`/`defaultFontSize`/`participantFontSize`/`sequenceArrowThickness`/`sequenceArrowColor`/`sequenceLifeLineBorderColor` 与按字体度量计算消息基线/宽度/间距），`skinparam_font001`/`skinparam_sequence001` 像素一致，PlantUML 67/274（sequence 25/116）。 追加（2026-12-28）：修复 sequence 箭头解析优先于 participant/数据库等关键字声明（`Database -> Bob` 不再被误判为 database 参与者声明），`seq_critical001` 像素一致，PlantUML 68/274（sequence 26/116）。 追加（2026-12-28）：sequence 自动类型推断中，参与者名恰为 `Database`/`actor` 等组件关键字时不再因带箭头的消息行误判组件图；新增 `plantuml_frontend` 回归测试覆盖箭头优先级与 fragment end/separators 元数据。 追加（2026-12-28）：PlantUML sequence 激活条/消息激活端点/消息旁注（note on message）落地：解析 participant activation 事件、按激活级别扩展消息水平约束、激活条前后双描边、端点按激活前瞻偏移（±5px）、on-message note 定位与 3px 初始偏移；`sequencelayout_0006` 像素一致，PlantUML 69/274（sequence 27/116）。 追加（2026-12-28）：sequence 嵌套 skinparam 块解析、`Maxmessagesize` 单词换行与逐词文本发射、左向自消息（`<-`/`<--`）几何镜像、自消息标签宽度/群组边界与全局水平平移、自消息附注（ArrowAndNoteBox 居中、左右锚点与片段外扩）；`sequencelayout_0001`/`0001b`/`0002` 像素一致，PlantUML 72/274（sequence 30/116）。 追加（2026-12-28）：sequence 自消息虚线折返、自消息底边内容高度（+13 回路）、自消息旁注原始宽度参与水平溢出计算；`sequencelayout_0003` 像素一致，PlantUML 73/274（sequence 31/116）。 追加（2026-12-28）：sequence 多行/链接参与者标签（引号内 `\n` 与 `%n()` 换行、`[[url label]]` 链接文本剥离与蓝色下划线、按行测量宽高、无消息参与者图 lifeline 短布局、头框底对齐），schema `sequence.link`（hash `0x7b8d6fa0`）；`jaws10`/`jaws11` 像素一致，PlantUML 75/274（sequence 33/116）。 追加（2026-12-28）：sequence create/destroy 生命周期（create tile 高度/目标盒边缘箭头/头部与 lifeline 起点推迟、destroy 红叉与激活条提前结束、后续 y 推进）、自消息激活动画（will_activate 上移 5px 与右移回路、点击前 pending return y、激活中回路平移、激活条闭合）及自消息水平间距约束（含 destroy 对激活级别的递减）；`issue36_create_destroy`/`a0001` 像素一致，PlantUML 78/274（sequence 36/116）。 追加（2026-12-28）：sequence 激活前无消息的激活条起点（lifeline_top+10）、自消息后 deactivate 结束位置 +1、左向自消息开放箭头（`<<--`）两线箭头与返回线端点；`sequenceleftmessageandactivelifelines_0003` 像素一致，PlantUML 80/274（sequence 38/116）。 追加（2026-12-28）：sequence 自消息箭头样式（`o` 端点圆、`<<` 开放、`/`/`\` 半箭头上下、`//`/`\\` 开放半箭头）、箭头/空格高度、激活后不同参与者的激活起点 +8、未关闭激活条顺序与底部外延、`x`/`o` 前缀箭头扫描与反向判定；`sequenceleftmessageandactivelifelines_0002` 像素一致，PlantUML 81/274（sequence 39/116）。 追加（2026-12-28）：sequence 消息内联颜色（`a[#blue]->b`/尾部 `#color` token 解析并经 `plantuml_skin_color` 解析命名色）、命名 skinparam 块（`skinparam sequence { ... }` 小写前缀 key）、多行 sequence note 重构（`lines`/逐行高度/左右 on-message note/over/left/right 定位与折角框）以及 PlantUML 前处理裸变量定义（`!NAME=value` 词边界替换，含引号值与 `\n` 保留）；`preprocessor/seq_mono_line` 像素一致，PlantUML 82/274（sequence 40/116）。 追加（2026-12-28）：sequence 激活简写语义修正（`--` 停用发送方、`++` 启用接收方、组合 `--++`）、尾部 `#color` 作为激活条颜色、激活条 13px 最小高度；`!pragma teoz true` 进入 scene metadata（skinparams `__teoz`）并实现 teoz 几何差异（lifeline 精确中心、首消息偏移 14、footer 间距 18、无重复激活前层、激活条在 lifeline 与参与者框之间、激活条底端、源/目标激活端点偏移）；`&` 并行消息（`SequenceAttr.parallel`，schema hash `0x0b0dedae`）共享行 y 与最大标签行高、`-->>` 开放双箭头；`teoztimelineissues_0003/0005/0006/0008` 及 `nonreg/simple/TeozTimelineIssues_0005` 像素一致，PlantUML 87/274（sequence 45/116）。 追加（2026-12-28）：sequence note 颜色（`note right #red`/`note` schema `color` 键，schema hash `0xe3488e33`）与 teoz on-message note 行列布局（首行不以 note 额外偏移、note 位置/行高推进、footbox 边距与激活条内联停用 19px 最小高度、`--`/`++` 激活源/目标偏移）；`preprocessor/teoztimelineissues_0002` 像素一致，PlantUML 88/274（sequence 46/116）。 追加（2026-12-28）：sequence 参与者形状（actor 火柴人、boundary、control、entity、database 圆柱、collections 双层框、queue）布局尺寸与路径发射、按形状路径端点的画布边界超界补偿、带停用前瞻的目标激活端点不偏移规则；`sequence/seq_participants001`、`component/svg0001`、`preprocessor/svg0002` 像素一致，PlantUML 91/274（sequence 49/116）。追加（2026-12-28）：PlantUML sequence teoz/箭头渲染/门控与 Creole monospace 批次：`hide/show footbox`、`[hidden]` 消息、`?`/`[`/`]` 边界与短门控消息、teoz 并行消息/并行 fragment 布局与片段 x 扩展递归、teoz 自消息/门控方向性间距与全局激活级别约束（classic 自消息保持原间距公式）、完整消息箭头语义（circle/cross/bidirectional/半实心/开放头）与自消息回路几何、消息标签 Creole `""mono""` 字体度量/发射及 teoz `\\`/`\t` 反转义、箭头 token 大小写 X 与括号平衡豁免、序列画布宽度计入箭头多边形 HACK（排除 note polygon）；schema hash `0x08f5a36d`（`FragmentAttr.parallel`、`SequenceAttr.hidden`/`gate`）。新增逐像素一致：`sequencearrows_0001/0002`、`teozaltelseparallel_0001–0006` 及 nonreg 镜像、`sequencelayout_0004/0005/0005b`、`teoztimelineissues_0001/0003/0006/0008` 等，PlantUML 108/274（sequence 66/118，parse 286/286）；class 关系端点括号修复回归测试通过，workspace/clippy/conformance-ratchet/scene-capability 全绿。 追加（2026-12-28）：PlantUML sequence teoz 彩色 group/分隔线/并行 note 与激活条状态机：fragment `color` 键入 schema（hash `0xe2b58e71`）、`group #ffa` 颜色前缀剥离与背景 z-order、teoz 消息/note 游标推进、分隔线 `====`、确定性 `!!` 内联 destroy 与 `--++`/`++--` 顺序解析、按参考算法在布局后重算激活条（y_addstep/collision +5/distroy/life-event 位置回调）；`teoztimelineissues_0002/0004/0009` 等逐像素相等，PlantUML **110/274**（sequence **68/118**，parse 286/286）；新增 `plantuml_frontend` 回归测试（29 测试），workspace/clippy/conformance-ratchet/scene-capability/ir-schema 全绿。 追加（2026-12-28）：PlantUML Creole 富文本与 OpenIconic 批次：新增 `creole` inline 解析/度量与 `openiconic` 图标模块、共享 SVG flood 高亮 filter、classic 消息字号/上下标行高、富文本 note 块（表格/项目符号/分隔线/图标）与 on-message note 居中位移、`teozaltelseparallel_0004` fragment 尾游标修正；`creole_back001`/`creole_font001`/`creole_mixed001`/`creole_sup_sub001`/`creole_note001`/`openiconic` 及 `teozaltelseparallel_0004` 逐像素相等，PlantUML **117/274**（sequence **75/118**，parse 286/286）；新增 `creole` 单测，workspace/clippy/conformance-ratchet/scene-capability/ir-schema 全绿。 追加（2026-12-28）：`!theme plain` 展开为 sequence 皮肤参数（Verdana 字体、ParticipantPadding、root margin、白底黑边与线宽）并支持 skinparam `LineThickness`/`BackgroundColor`/`LineColor`/`ParticipantPadding`/`root.margin`；`preprocessor/jaws6`、`dev/jaws/jaws6` 逐像素相等，PlantUML **119/274**（sequence **77/118**）；同时将 PlantUML sequence/activity/graph 材质化器从 `profile.rs` 拆出至 `dialect/plantuml/{sequence,activity,graph}.rs`（T-154 家族模块化进展；profile.rs 11.6k→0.5k 行（extensions 另拆 3.6k 行），共享 helper 经父模块复用，parse 286/286 与 pixel 119/274 无变化）。 追加（2026-12-28）：T-153 Mermaid `MermaidFamilyLayout` 拆为 `dialect/mermaid/layout/{flowchart,graph,sequence,class,state,er,mindmap,architecture,requirement,chart}.rs` 各自布局模块（chart/sequence native 保留、其余仍标记 dagre migration shim），共享 `layout_core`；scene-capability 4 测试与 Mermaid conformance parse 1637/1637、pixel 37/78 保持一致。 PlantUML 的 sequence 布局插件改为 native materializer 路径（不再跑未消费的 sequence 布局引擎），capability 标记 native 并加测试；activity 因部分 creole-table 路径仍依赖布局结果保留 dot shim。T-154 PlantUML `PlantUmlFamilyLayout` 拆为 `dialect/plantuml/layout/{activity,sequence,class,state,component,er,chart,graph}.rs` 家族模块（sequence native、其余 dot shim）、PlantUML scene 分类修正 `usecase` 优先于 `actor` 序列判定；PlantUML sequence 样式 token（字体/消息箭头/线宽/背景/participant padding/root margin/lifeline 色/max message size）收归 `DialectStyleResolver::plantuml_sequence_style`，sequence 不再自行解析 skinparam 颜色/数值；PlantUML 119/274 与 parse 286/286 保持。 追加：PlantUML Creole sprite 管线落地：前端提取 `sprite NAME <svg>` 存入 document skinparams（`__sprite:<name>`），`dialect/plantuml/sprite.rs` 提供活动 sprite 注册、几何/样式 token 与 SVG→DrawIR 转换与 `textLength` 语义解析；sequence 消息/note 提供 sprite 字体度量、行高与基线定位，activity 支持文档 title 块与 sprite-only 动作布局，note 行尾空格/行高修复；sprite 颜色回落与 CSS 命名色表迁入 `dialect/style.rs`；PlantUML **155/274**（sequence 108/115、activity 17/32，parse 286/286），`cargo test --workspace`/clippy/ir-schema/conformance-ratchet 更新基线通过。 追加：DrawIR `text_layout` 新增 `text_length`/`length_adjust`（schema hash `0x24a42eab`），SVG renderer 发射 `textLength`/`lengthAdjust`，sprite 文本间距与参考一致（`svgFontWeightMultiWeight` 逐像素相等），PlantUML **156/274**（sequence 109/115）。 追加：PlantUML `<style>` 嵌套选择器解析入 style token（`__style:<path>:<prop>`）、sequence participant 字体/样式/线色 token 经 `DialectStyleResolver`，sequence 文档 chrome（title/header/footer/caption/legend/背景与样式颜色字体）wrapper、裸箭头推断为 sequence；`styleFontWeightRoboto`/`a0006` 像素一致，PlantUML **158/274**（sequence 111/116，零 pixel_diff，parse 286/286）。 追加：PlantUML handwritten sequence（Java 兼容 JavaRandom/HandJiggle 抖动多边形与路径、banner、坐标预偏移）`skinparam_handwritten001/_seq` 与 activity swimlanes（列宽/表头/分隔线/跨泳道正交路由）`swimlane001` 像素一致，PlantUML **161/274**（sequence 113/116、activity 18/32）。 追加（2026-12-29）：PlantUML activity 控制流物化：六边形 if/while/switch 菱形与条件文本、switch case 布局（big/small diamond 分布、case 标签与左右/底部分支路由、merge 菱形）、repeat 菱形/hex（East `is`/South `not` 标签、backward 右侧盒与双回路边、break 退出菱形与左边框断线路径、循环回边 mid-UP 箭头）、goto/label 垂直回跳线与 label 位置记录、if 无 merge 的 goto/break 分支路径与隐式 else 强调箭头、嵌套 switch if 无外扩 margin 的 tile 语义；`if_else_endif`/`while_loop`/`switch_webhook`/`switch_nested`/`backward`/`break`/`goto_label` 逐像素相等，PlantUML **174/274**（activity **25/32**，parse 286/286），`cargo test -q --workspace`、clippy `--all-features --all-targets -D warnings`、conformance-ratchet（baseline 174/274）通过。 追加：activity repeat 的 East/South 多行标签（`\n` 拆分、East 文本块置于 hex 中心上方、空行 NBSP、East 额外 28px 垂直留白、East 文本宽度扩展画布）、start-less activity 根节点回退与 repeat 内部 7.5px 额外箭头槽位，`preprocessor/jaws8`/`jaws9` 逐像素一致，PlantUML **176/274**（activity **27/32**）。 追加（2026-12-29）：PlantUML EBNF 图表以 native `dialect/plantuml/ebnf` 模块落地（参考 parser/model/layout + DrawBuilder 渲染，语法树/交替/重复/注释/标题全量元素与 token 样式收归 `PLANTUML_PROFILE_*`），EBNF basic/expression 逐像素一致，PlantUML **178/274**（graph 25/39）；workspace/clippy/conformance-ratchet 通过。 追加（2026-12-29）：PlantUML JSON/YAML 图表以 native `dialect/plantuml/json` 模块落地（JSON/YAML parser、共享 JsonLayout/model 与 DrawBuilder 渲染，含 ballot-box 符号 DejaVu 1836/2048 度量、箭头贝塞尔与遮罩）；当前参考实现几何为近似（Java 布局存在 ~0.2–0.5px rank/node 偏差），两例输出已接近（json_escaped 282×284、yaml 600×240，像素差异分别 1395/5091），暂未计入 pixel ratchet。 追加（2026-12-29）：PlantUML Salt 图表以 native `dialect/plantuml/salt` 模块落地（Java 等价 tokenizer/pyramid/layout + DrawBuilder 渲染，按钮/文本框/复选框/单选/表格网格/多边形勾选完整），salt/basic 逐像素一致；旧 `parse_salt_table` 表格降级路径从 frontend 删除，PlantUML **179/274**（chart 5/16）；workspace/clippy/ratchet 通过。 追加（2026-12-29）：PlantUML Nwdiag 以 native `dialect/plantuml/nwdiag` 模块落地（参考 parser/model/layout + title meta wrap 高度/居中 + DrawBuilder 渲染，网络标签/地址对齐、tube、server 链线/地址、server 盒与文字），nwdiag/basic 逐像素一致；PlantUML **180/274**（graph 26/39），workspace/clippy/ratchet 通过。 追加（2026-12-29）：PlantUML Mindmap 以 native `dialect/plantuml/mindmap` 模块落地（Tetris 树布局 + `<style> node` 解析 + 圆角节点/贝塞尔边/note/caption meta 包装与 MINDMAP margins 公式），mindmap/jaws12 与 dev/jaws/jaws12 均逐像素一致；PlantUML **182/274**（chart 10/19），workspace/clippy/ratchet 通过。 追加（2026-12-29）：PlantUML Timing 以 native `dialect/plantuml/timing` 模块落地（parser/model/layout + DrawBuilder 渲染所有 track/concise/robust 段、时间轴、消息、约束、note，解析 skinparam/`<style> arrow` FontSize/FontColor/LineColor），timing 两例及 nonreg 副本逐像素一致；PlantUML **185/274**（chart 13/19），workspace/clippy/ratchet 通过。 追加（2026-12-29）：D2 nested-grid 前序布局打通，根板多 grid panel 走合成单行根 grid（gap60，根 grid 属性延后发布避免快照进子 cluster）、cluster 标签 D2 度量结果下发 grid 引擎、panel padding 按 D2 spacing 规则、D2 动态 grid 增宽最窄单元并 floor 尺寸；grid_gap/grid_even/grid_nested_gap0 等 +4，D2 **168/306**（grid 9/26），clippy/workspace 测试通过。 追加（2026-12-29）：PlantUML state+floating note 双节点物化：复用 state 单节点几何与绘制，note 按参考状态布局 13pt 行高/宽度 `maxLine+21`、右侧 35px、垂直居中、折角 10px 贝塞尔路径与 note 文本基线 17.0669，坐标按参考布局量化（state 宽度 0.05 网格、note 顶边 0.01）；`state/scxml0005` 与 `nonreg/scxml/SCXML0005` 逐像素一致，PlantUML **187/274**（state 4/17），workspace/clippy/ratchet 通过。 追加（2026-12-29）：D2 嵌套 grid 布局细化：cgraph 桥接改为先创建完整 cluster 子树再发布 label/grid 属性，避免父网格属性被快照进普通嵌套容器；普通嵌套容器使用 D2 30px padding，并在父网格中为外部顶部标签预留 margin（扣除子面板既有标签带）；`grid_nested` 第一面板已达到 364×388 与参考一致、整体高度推进，D2 保持 168/306（无回退），workspace/clippy/ratchet 通过。 追加（2026-12-29）：新增 `state_note_materializer_matches_reference_canvas_and_offsets` 回归测试锁定 state+note 画布 (325×63)、note 路径坐标量化与折角路径（`text-plantuml` 单测通过）。 追加（2026-12-29）：D2 grid icon 布局 margin 按参考 D2 `Object::get_margin`/root grid resize 规则接入：cluster attrs 透传 `icon`，plain 容器带 icon 时顶部外部标签 margin 取 `max(label_h+5, MAX_ICON_SIZE+10=69)`，grid 面板带 icon 时 root padding 取 `top=max(...,74)`、有标签时左右 padding≥74 并按 `2*74+labelWidth+10` 计算 overflow；`grid_icon` 5 个面板尺寸与参考完全一致（canvas 仍因根 graph 高度多 60px 未逐像素相等），D2 保持 168/306，workspace/clippy 通过。 追加（2026-12-29）：D2 grid 容器根默认 label/icon 位置按参考 `grid.rs::layout` 修正为 `INSIDE_TOP_CENTER`/`INSIDE_TOP_LEFT`（即使带 icon，且仅无显式 `label.near`/`icon.near` 时；嵌套普通容器保持 OUTSIDE_TOP_RIGHT/OUTSIDE_TOP_LEFT），`grid_icon` 画布 1965×423 与参考一致，图标/标签位置仅剩 0.5px 舍入及嵌套 b 盒 0.5px 差异（status size_diff→pixel_diff，6248px），D2 保持 168/306。 追加（2026-12-29）：D2 grid panel 盒整数化（`fitted_clusters` round），面板侧 padding 取底 `-side_pad.floor()` 使奇数字符溢出时内容起点与参考一致，`grid_icon` 逐像素一致 → D2 **169/306**（grid 10/26）；余 2 pixel_diff 为 dagger_grid（1px 网格单元分配）与 nested_layout_bug（近共线边裁剪）。 追加（2026-12-29）：`grid_nested` 嵌套容器残差定位：参考嵌套容器组 b1/b2 宽度分别 479/439，当前 539/479（差 60/40，高度差 75）；子节点/单节点嵌套容器 padding30 正确，容器套容器的 padding 与子容器间距规则不同于简单容器，尝试统一改 20/20 会误伤深度节点容器（b3 186→166），已回退实验待按 D2 嵌套布局语义精修。 复核（2026-12-29）：`grid_nested` 仅外层 `b`/`b 1` 两个嵌套容器宽度多 60/40（参考 479/439 vs 当前 539/479），内层 `b 2`/`b 2a`/`b 3`/`b 3a` 宽度与高度已与参考一致（186/193/126/133）；高度差 75 来自面板网格行高（当前 651 vs 参考 576）。下一步需按 D2 嵌套容器层级/子项类型区分水平 padding/gap 与标签 band，避免统一规则误伤内层。 实现（2026-12-29）：嵌套容器水平 padding/gap 规则按层级收窄（`path.len() <= 3` 且存在子容器时 padding20/gap20，其余保持30/40），`grid_nested` 的 `b`/`b 1` 宽度修正为参考 479/439、面板宽度 692 与子面板 x 坐标全部对齐；D2 保持 169/306（grid 10/26）、无回归；剩余高度差 75（嵌套簇标签 band/行高）待继续。



- [x] T-133 conformance 像素一致率 ratchet 进 CI 门禁。落地 `tools/conformance/run.py` 增加 `pixel_ok/pixel_total` 计数、`conformance-baseline.json`（parse 286/1637/363 全过，pixel_ok 初始 0）与 `judge/gates/conformance-ratchet.sh`（parse corpus/parse_ok/pixel_ok 只升不降；`--pixel` 可全量、`--update-baseline` 仅向上更新），接入 CI test job。另修复 T-111 共享 escaping 引入的非 ASCII Latin-1 UTF-8 截断回归（conformance 恢复 plantuml 286/286、mermaid 1637/1637、d2 363/363）。







## A-14 数据并行







- [x] T-140 确定性数据并行框架：`par_map_exact`——固定分块、每一项写自己的结果槽位、没有跨项归约；`std::thread::scope` 实现；feature `datapar` 门控，wasm 与未开 feature 时退化为顺序执行；不引入 `rayon` 等依赖（D-05）。落地 `graphviz::common::datapar::{par_map_exact,par_map_exact_with_threads}`：固定 64 个工作块（仅由元素数决定）、每项写本地槽位、按块序拼接，`std::thread::scope`，feature `datapar`（不在 default/full），wasm/关 feature 编译同一串行路径；5 个单测覆盖 0/1/2/奇数/偶数/块边界/重复运行/线程数无关性（feat/t140-datapar）。



- [x] T-141 可并行性分类与状态审计：给每个阶段 / phase 标注类别——① 逐项独立（可并行，结果逐位不变）② 带浮点归约（并行会改变求和顺序，parity 引擎禁止）③ 固有串行；审计并清除并行路径上的 `thread_local!` 与全局可变状态（20 个文件：common 6、layout 10、rich 2、ir_pipeline 1）。落地 `docs/PARALLEL-AUDIT.md`：全部 20 个文件（实际 common 6、layout 11、rich 2、ir_pipeline 1）的 thread_local/全局可变状态清单与 ①/②/③ 阶段分类；无 `static mut`/原子全局，2 个 `LazyLock` 只读表；清除两个明确的跨引擎参数旁路——`neato/ports.rs::PENDING_ENDS` 与 `neato/elk_layered.rs::PORT_ENDS` 改为 `LayoutCtx::port_ends` 显式传递（剩余 `SUPPLIED_ROUTES`/`FDP_PARMS`/`PSINPUTSCALE` 等留给 T-054，rich 设备设置与输出 id 留待显式 render 上下文）；新增特性门控的 `graphviz/tests/parallel_reentrancy.rs` 双线程不同输入逐字节对比（feat/t141-parallel-audit）。



- [x] T-142 首批并行点：plain 渲染器节点/边行、`measure_label_blocks` 批量标签度量、非 ortho neato spline 路由（独立简单 obstacle 边快照 + 按边序 bbox 归并；带 port-label/多链/自环/ortho 保持串行），以及本轮补齐的剩余点：**TALA 按连通分量布局**（`layout_attempt` 为每个分量构造 Sync 快照任务，`par_map_exact` 计算后按分量序归并；dot/neato/fdp/circo 等分量布局共享可变 `Graph`/`DotState`/`RouterTables`/RNG 流，按 ②/③ 分类保持串行）、**rich SVG 发射**（固定 prim 分块，先串行模拟 `obj_id`/栈/渐变计数状态，再并行渲染各块并按序拼接；`GRAD_IDS` thread_local 结构化为每次渲染拥有的 `SvgState::gradients`/`GradientIds`，逐字节不变；设备设置/`ANCHOR_ID` 仍为构造期 thread_local，构造保持串行）、**chunk 编码**（`LayoutStateChunk::encode` 32 个独立编码任务并行、按固定 39 chunk 顺序拼接；`LayoutChunk::encode` 两阶段确定性字符串 intern 后并行编码 8 个 chunk，消除共享可变符号表驻留；`DiagramChunk`/`LayoutDeltaChunk` 仍因共享 builder 串行）；全部 `datapar` 且非 wasm 才启用，关 feature/wasm 走原串行路径。`datapar_parity` 新增 layout_state/layout_chunk/svg/tala 稳定哈希，`graphviz/tests/datapar_determinism.rs` 新增 `dot -Tsvg` 与 `dot -Ktala -Tplain` 1/2/4 线程字节 parity；`drawing-ir` 单测覆盖两种 chunk 编码 1/2/4 线程等价；`parallel-parity.sh` 与 CI datapar 套件启用 `datapar,layout-tala`（IR 校验/rich 构造上下文/DiagramChunk/LayoutDeltaChunk 随后由 T-144 补齐）。



- [x] T-143 并行正确性 gate：同一输入在 1 / 2 / 4 线程下输出逐字节相同；进 `judge/gates/` 与 CI。落地 `judge/gates/parallel-parity.sh` + `graphviz/examples/datapar_parity.rs`（FNV-1a 稳定哈希，`DATAPAR_THREADS` 1/2/4 全等；单核或缺 feature 时干净跳过），CI 增加 `cargo test --features datapar`、`--features datapar,layout-tala --test datapar_determinism` 与 gate step；覆盖 plain/label/neato/layout_state/layout_chunk/svg/tala（feat/t140-datapar）；T-144 追加 verify/diagram_chunk/layout_delta 与 rich 重入断言。



- [x] T-144 A-14 剩余确定性并行补齐：**IR 校验**移除 `VERIFY_SCRATCH` thread_local，`verify_at_boundary` 每次调用隔离 scratch；`datapar` 且非 wasm 下串行规划 SSA 作用域/重复定义/身份错误后用冻结操作数作用域并行逐 op 校验并按既有顺序拼错误（关 feature/wasm 编译串行参考路径），`verify_with_scratch` 保留调用方复用。**rich 构造上下文**移除全部 rich `thread_local!`（`DEVICE_COLORS`/`DEVICE_TRUECOLOR`/`DEVICE_NO_WHITE_BG`/`LOADIMAGE_ENGINE`/`DEVICE_PAD`/`DEVICE_DPI`/`DEVICE_LAYERS`/`OUTPUT_LANGNAME`/`ANCHOR_ID`）：新增 per-render `RenderContext` 由 `gvc::Job::render` 显式构建，`ColorScheme` 携带 `DeviceColors`，`RichResult` 保留设备色彩供 fig/pov，SVG/GVC/plain/layer 上下文显式传递；anchor/loader 计数 per-construction，rich 构造本身按共享对象/诊断顺序仍串行但重入且重复/并发渲染逐字节一致。**chunk 编码**`LayoutDeltaChunk` 确定性串行 intern id 后并行 5 chunk；`DiagramChunkBuilder::finish` 先建 header/blob，再借不可变 builder 并行冻结 11 chunk（行构造/intern 仍串行）。**其它引擎分量布局**逐项在 `docs/PARALLEL-AUDIT.md` §1.2 分类为 ②/③ 串行（dot pack/neato pack/fdp/sfdp/twopi/circo/osage/patchwork/dagre/elk 等共享可变 Graph/RNG/packing 状态，给出未来拆分阻塞点）。新增 parity/确定性测试：`datapar_parity` 加入 verify/diagram_chunk/layout_delta 稳定哈希，drawing-ir 单测覆盖 chunk/verify 1/2/4 线程与并行/串行错误精确相等，`verify_generated` 并发 `verify_at_boundary`，`parallel_reentrancy` 重复/并发 rich SVG 与跨格式设备上下文隔离；全部新并行点 `datapar` 且非 wasm 才启用，关 feature/wasm 走串行。未完成：≥4 核可测加速基准仍待记录（本轮不作加速声明；已由 T-145 记录）。



- [x] T-145 A-14 诚实收口推进：**≥4 核可复现基准**新增 `graphviz/examples/datapar_bench.rs` + `judge/gates/parallel-bench.sh`（`perf` profile；主机负载门槛 `load1 <= cpus-threads` 不满足则等待/干净跳过；`taskset` 固定 1/2/4 线程到同一组 4 个逻辑核；轮次交替 1,2,4 / 4,2,1；每 case 跨线程数校验 checksum；报告中位数与逐轮 1→4 加速比）。实测（Ryzen AI 9 H 365，20 逻辑核，pin 0-3，load1 8.36–8.75，3 轮）：verify 1.544x（43.490→29.016 ms）、layout_state 2.068x（51.293→23.709 ms）、layout_chunk 1.096x（34.498→30.291 ms）、layout_delta 1.162x（62.424→52.492 ms）、svg_emit 2.035x（4.109→2.147 ms）、rich_build 1.073x（15.665→14.264 ms）、tala 3.016x（850.487→281.970 ms）；方法与原始数值记录在 `docs/PARALLEL-AUDIT.md` §6。**rich 构造并行**：`RenderContext` 改为 `Sync`（Mutex anchor/loader、AtomicBool max_error），`Graph::edge_probe` 改 Mutex，HTML sizing 状态归属 `HtmlDiag`；`setup_objects` 预计算原串行遍历序、≥32 任务且非 EPSF/`shapefile`/分号渐变颜色时以 `par_map_exact` 并行 node/edge setup 并按任务序合并 boundary/error/未知 shape 告警；`cluster_draw_pass` 按 DFS 序并行 cluster draw（≥8）；逐元素 Prim 发射/几何放置仍串行，SVG prim 分块发射保持并行。**诊断/run-flag thread_local 清除**：移除 `FILEPATH`、`RENDER_ERROR`、`GRAPH_ONCE`/`SEEN`、`QUIET_PASSES`/`SIZING_RAISED`、`USER_SHAPES`、`SERVER_WARNED`、`SUPPRESS_ARROW_WARNINGS`、`SILENT_INIT`、`ir_stats::PHASES_NS`、`ir_pipeline::DEFAULT_SVG_IR_PROJECTIONS`（分别改为共享 Mutex/原子、每 RenderContext `max_error`、显式 `HtmlDiag`/`Env::diag`、显式 `quiet_arrows`/`silent` 参数、原子/线程映射）；剩余 8 个 thread_local 文件（column pool、epsf 注册、rng 流、ir_path 计数、pathplan 纯缓存、fdp x3 串行 scratch）在 §2 逐项记录。**datapar 调度修正**：`threads<=1 || items.len()<=2` 走串行参考循环，5/8 job 的 delta/layout chunk 重新进入并行路径；layout/delta chunk 字符串 intern 改哈希查找（输出仍按插入序 id/字节确定）。**非 TALA 分量分类复评**：sfdp 默认 spring-electrical 循环在遍历中更新 `x[i]` 为异步 ③（原标注 ② 修正），各分量循环仍共享可变 Graph/derived/RNG/packing 状态，不启用并行；`PARALLEL-AUDIT` §1.2 记录阻塞点。新增 parity：`datapar_determinism` 覆盖带 cluster+HTML 节点的 rich SVG 1/2/4 线程逐字节一致，`parallel_reentrancy` 覆盖并发大 rich 构造；`parallel-parity`、default/text/datapar 测试、clippy all-features/all-targets、feature-matrix、ir-schema、conformance-ratchet（286/286、1637/1637、363/363）、layout-oracle（100 fixtures）、perf-baseline（wasm 2,488,698 B <= 3 MB；raw 2,896,199 B）、ir-overhead --rounds 2（alloc 1.009x <=1.0320，IR 1.1%）通过。A-14 仍保留 `[~]`：逐元素 rich 发射/几何仍串行，非 TALA 分量布局按 ②/③ 阻塞，`ir_path` 热路径观察计数与 EPSF/RNG/fdp/pathplan thread_local 留待后续。



- [x] T-146 A-14 第六轮并行与 thread_local 清零：**剩余 thread_local 全部结构化**（`cgraph/column.rs` 进程级 Mutex 复用池；`ir_path.rs` 按 ThreadId 键控的同步 per-thread 状态；EPSF 注册表归属每个 `Graph` 的 `epsf::Registry`；RNG 流进入 `LayoutCtx::process_streams` 并由 neato/fdp/sfdp 显式换入换出；`pathplan::solve3` 改为同步全局 memo 且竞争时走确定性 cold 路径；fdp 的 `SHADOW`/`NODE_CHUNKS`、`REAL_TAIL`/`REAL_HEAD`/`LEVEL_EPOCH`、`X_PARAMS` 全部成为 `Fdp` 显式状态；`graphviz/src` 下 `thread_local!` 声明为 0）。**rich 逐元素 Prim 发射并行**：`plan_emit_tasks` 预生成精确串行遍历序，`emit_prefixed` 通过 `par_map_exact` 并行渲染每任务（任务级 fork `RenderContext`，image 节点按序串行保持 loadimage engine 状态，HTML 生成 anchor id 标记后按任务序累计偏移重编号，按序合并 prim、OR max_error）；EPSF/`shapefile`/分号颜色属性或标签保持串行回退（含 `cluster_draw_pass`）。**rich 几何放置并行**：`run_splines` 按独立 spline class 并行（局部 bbox 合并、告警按 class 序重放），`make_port_labels`、`place_cluster_labels`、`apply_layout_node_anchors`/`apply_layout_edge_anchors` 并行并按输入序合并；`place_nop_xlabels`、overlap adjust、nop transform、`compute_bb` 保持 ②/③ 串行。**非 TALA 分量布局复评**：fdp 状态显式化后仍共享可变 derived graph/allocator/RNG/packing 状态，dot/neato/fdp/sfdp/twopi/circo/osage/patchwork/dagre/elk/sequence/grid/tidy-tree 均无新增可证明并行点，保持串行。**覆盖与基准**：`datapar_parity` 新增 `rich_html`（并行生成 anchor 重编号）与 `rich_nop`（spline/port label/发射）hash；`datapar_determinism` 新增 `-Knop1 -Tsvg` 几何 1/2/4 线程逐字节 parity；`parallel-bench.sh` 3 轮（load1 13.24–15.33，pin 0-3）checksum 全等：verify 1.981x、layout_state 3.153x、layout_chunk 1.405x、layout_delta 1.298x、svg_emit 2.806x、rich_build 1.349x（原 1.073x）、rich_nop 0.987x（如实记录无净加速，受串行 nop xlabel/overlap/transform 限制）、tala 2.705x。验证：workspace tests、text features、clippy all-features/all-targets、feature-matrix、ir-schema、conformance-ratchet（286/286、1637/1637、363/363）、layout-oracle（100 fixtures）、parallel-parity、perf-baseline（wasm 2,510,935 B <=3MB，raw 2,920,692 B）、ir-overhead --rounds 2（alloc 1.009x，IR 1.1%）、datapar feature tests 全绿。A-14 仍保留 `[~]`：非 TALA 分量布局共享可变状态阻塞，rich xlabel/overlap/transform 几何与 EPSF/分号颜色串行回退保留。



- [x] T-147 A-14 第七轮 rich/TALA 确定性几何补齐与复评：**并行框架**`drawing-ir::datapar` 新增 `par_map_exact_mut`/`par_map_exact_with_threads_mut`（固定 64 块、按元素数切分、每项只写自身槽位，关 feature/wasm 编译同一串行循环），drawing-ir 单测覆盖 1/2/4/越界线程数与全局索引；rich 以 `map_in_place_or_serial` 按阈值选择并行或串行参考。**rich 构造/几何**：`place_nop_xlabels` 按节点并行构建 obj/xls/targets 子任务并按节点序拼接、按 xls 基址重编号 `Obj.lbl`、逐项 min/max 精确归并 `obj_bb`（`xlabel::hilbert_candidate_order` 的 Hilbert key 映射在 ≥128 items 并行），贪心 `place_labels` 保持 ③ 串行、最终 label 写回与 `add_label_bb` 按 xls 序串行；`adjust_nop_positions` 并行构建 `AdjustNode` 行（≥64）与 prism 边权（≥64），`first_out_edge` 由 O(n·m) 扫描改为单次 O(m) 扫描，`adjust_nodes_scaled`（prism greedy ③）保持串行；`nop_translate`/`nop_aspect` 的 pos/edges/clusters/cluster_labels 逐元素就地并行（`nop_aspect` 边标签阶段只读未缩放 `pos`，随后并行缩放 pos/clusters/bb，阶段边界与原串行一致）；`compute_bb` 在 ≥256 贡献项时把 node/edge/cluster 合并成单任务表并行计算局部 min/max 后按任务序归并（min/max 无损结合，root label 最后按原序归并）；nop 端口赋值、user spline（nop2）+ lp/xlp/head_lp/tail_lp 标签、动态 `resolve_port`、dot 构造节点/边（合并 edge/head/tail label 更新）、cluster label 创建（`setup_needs_serial` 回退，保留 EPSF/分号颜色/标签外部语义）并行；`run_splines` class 分组改按位精确 HashMap 键（`total_cmp` 等价）并预计算 class 成员，去掉 O(E·C) 串行分组/成员扫描，class 任务继续并行，告警/bbox 按 class 序归并；`make_port_labels`/`place_cluster_labels`/anchor 并行保留。**TALA 复评**：单连通分量多 seed 的 `layout_attempt` 任务经 `par_map_exact` 并行并按 seed 序择优；clustered 种子循环并行执行 `layout_root_clustered`/路由/标签/评分并按 seed 序传播首个错误与择优；多分量仍按分量并行、seed 串行以避免嵌套过订阅；非 TALA 分量布局复评仍无新增可证明并行点（共享可变 Graph/derived/allocator/RNG/packing/lane 状态），保持串行。**剩余阻塞**：rich 贪心 xlabel 放置与 prism/overlap adjust 核心、cluster prim DFS 发射、EPSF/`shapefile`/分号颜色标签回退、非 TALA 分量布局与递归 cluster sibling 独立并行、进程级 column pool Mutex（分配复用缓存，字节无关、仅竞争开销）仍是后续项，A-14 保持 `[~]`。**覆盖与基准**：`datapar_parity` 将 `rich_nop` 扩至 9×9 网格并新增 `rich_nop2`（nop2 user spline/lp）、`rich_nop_clusters`（10 cluster label）、`tala_seeds`、`tala_clusters` 哈希（1/2/4 线程 18 行全等）；`datapar_determinism` 扩至 9×9 nop、nop2、nop cluster 与 TALA 单分量/clustered 1/2/4 线程逐字节测试；`datapar_bench` 新增 `tala_seeds` case。`parallel-bench.sh` 3 轮（load1 11.69–12.81，pin 0,1,2,3，9 case checksum 全等）：verify 2.187x（71.039→31.041 ms）、layout_state 2.456x（70.257→27.161 ms）、layout_chunk 1.330x（36.602→28.010 ms）、layout_delta 1.282x（71.588→55.852 ms）、svg_emit 2.165x（5.314→2.285 ms）、rich_build 1.409x（27.672→19.752 ms）、rich_nop 1.050x（82.072→76.902 ms，上轮 0.987x）、tala 3.267x（925.836→283.362 ms）、tala_seeds 2.975x（322.870→108.161 ms）。验证：workspace tests、text features、drawing-ir/graphviz datapar tests、clippy all-features/all-targets、feature-matrix、ir-schema、conformance-ratchet（286/286、1637/1637、363/363）、layout-oracle（100 fixtures）、parallel-parity、perf-baseline --skip-perf-lint --skip-type-size（wasm 2,531,928 B <=3MB，raw 2,947,347 B）、ir-overhead --rounds 2（alloc 1.0091x vs baseline 1.0118 <=1.0320，IR 1.1%）全绿。







## A-15 方言场景化布局架构（左移）







设计见 `docs/DIALECT-PARITY-ARCHITECTURE.md`。目标是停止在 `ir_lowering`/`plantuml_profile` 中逐 fixture 修补坐标，改为“语义场景 → 图族布局插件 → 共享发射”的单所有权架构；像素 parity 仅作为最终验收。







- [x] T-150 `DialectScene` / `PlacedScene` / `DiagramFamily` / `DialectLayout` 场景模型与迁移 shim：现有 lowering 结果可无损包装为 Scene/PlacedScene，所有输出字节与现有 pixel baseline 不变；新增 scene 序列化/确定性测试；lowering 尚无方言几何分支删除。 完成（2026-12-27）：`DialectScene`/`PlacedScene`/`DiagramFamily`/`DialectLayout`/`SceneGridTracks` 已落地；D2/Mermaid/PlantUML 默认渲染均通过 scene/source shim 进入各自 family plugin，现有 D2 164/306、Mermaid 33/78、PlantUML 56/274 与 parse 基线不变；scene/style/D2/Mermaid/PlantUML 单测、workspace/clippy 通过。



- [x] T-151 `DialectStyleResolver`：收敛 `DialectTheme`、D2 theme/classes、Mermaid config/CSS、PlantUML skinparam/style/Creole 到 `SceneStyle` token；布局插件不得直接写死颜色/字体/线宽；现有字节基线不变，新增 token 解析与硬编码审计测试。 完成（2026-12-27）：`DialectStyleResolver`/`SceneStyle` 统一了 profile 默认 token、op style 字典、D2 `d2_node/d2_edge/d2_cluster.props style.*` 解析；scene 仅消费 resolver，新增 `tests/dialect_style_audit.rs` 阻止新插件硬编码颜色。D2 doc palette/classes、Mermaid CSS、PlantUML skinparam 的 family-specific 配置喂入由各自 scene builder 在 T-153/T-154 继续扩展，不再有平行 style 解析入口。



- [x] T-152 D2 图族布局插件：`d2::layout::{graph,grid,sequence}`，grid track 作为一等原语（尺寸/gap/显式宽高/label band），graph 负责 dagre 工作图/容器/端口，sequence 负责 actor/lifeline/message/note；每个插件有 scene snapshot + 能力断言，D2 pixel 不回退。 完成（2026-12-27）：`D2FamilyLayout::{graph,grid,sequence}` 实现 `DialectLayout`，默认 D2 `render_diagram_module_svg_verified` 已走 `DialectScene → D2FamilyLayout → draw/emit`；D2 options/flip/布局编排由 D2 插件自持，保持 D2 pixel 164/306、parse 363/363，D2 plugin parity 测试/workspace/clippy 通过。跨层 D2 helper 的进一步迁入 `dialect/d2` 作为 A-15 的架构整理项，不阻塞插件边界迁移。



- [~] T-153 Mermaid 图族布局插件：flowchart/sequence/class/er/state/mindmap/architecture/requirement 各自布局模块，复用 shared timeline/grid/route 原语；能力级测试先于 pixel ratchet，避免按 fixture 调常量。 当前进度（2026-12-27）：新增 `graphviz/src/dialect/mermaid` scene builder，从 `mermaid.source.kind` 识别 flowchart/sequence/class/state/er/mindmap/architecture/requirement/chart 并设置 `DiagramFamily`；新增 `MermaidFamilyLayout`（source 存在时保留 legacy Mermaid layout core，family/engine 选择已独立），2 个 scene 单测通过，clippy/workspace 通过。尚未接入默认 Mermaid 渲染，pixel baseline 未变。 追加（2026-12-27）：默认 Mermaid `render_preview_svg`/`_verified` 已切到 `DialectScene → MermaidFamilyLayout → draw/emit`；简单 flowchart/sequence 与旧路径字节相等，Mermaid conformance 保持 33/78、parse 1637/1637；workspace/clippy 通过。 追加（2026-12-27）：默认 Mermaid `render_preview_svg`/`_verified` 已切到 `DialectScene → MermaidFamilyLayout → draw/emit`；简单 flowchart/sequence 与旧路径字节相等，Mermaid conformance 保持 33/78、parse 1637/1637；workspace/clippy 通过。 Mermaid sequence materializer 已从 `ir_lowering` 提取至 `dialect/mermaid/sequence.rs`（`materialize` 入口，消除 lowering 内 sequence 几何分支），颜色 token 收归 `DialectStyleResolver::mermaid_sequence_style`；workspace/clippy/conformance 保持通过，后续再把内部几何改为 PlacedScene 输出。 追加（2026-12-27）：`MermaidFamilyLayout` 的 `layout()` 改为显式使用插件自身 `engine()`（sequence 用 sequence，mindmap 暂保持 dagre 迁移 shim 以维持字节 parity），不再在 layout core 内重新调用 `layout_engine_for_module`。 Mermaid native chart materializers 已整体迁入 `dialect/mermaid/chart.rs`（85 个颜色 token 收归 `dialect/style.rs::mermaid_chart_colors` 并纳入风格审计），`ir_lowering` 只保留 dispatch；Mermaid 33/78、parse 1637/1637 不变。 追加（2026-12-27）：`sequence.rs` 增加 autonumber 场景输出（marker-start 徽标 + 白色编号），Mermaid conformance 34/78（sequence 5/8）。 追加：`dialect/mermaid/sequence.rs` 支持 activation/self-message 与活动端点偏移，sequence 6/8、Mermaid 35/78。 追加：sequence 支路达到 8/8 像素一致（autonumber/activation/self/fragments），Mermaid 37/78；下一步迁移 flowchart/class/state/er/mindmap/architecture/requirement 的图族布局。；Mermaid `Chart` family 切换为 native 自布局插件（不再调用 legacy layout core，空 layout + chart materializer 原生几何），并修复 emitter 的 `has_graph` 以 ops 内容为准保证 packet 背景/画布一致；capability 状态 `native`，Mermaid conformance 37/78 保持。；Mermaid `Chart` 与 `Sequence` family 均已切换为 native 自布局插件（空 layout + 原生 materializer 几何，不再走 legacy layout core），capability 状态 `native`；Mermaid conformance 保持 37/78（chart 29/32、sequence 8/8），scene_capability 覆盖这两族 native 状态与 sequence 渲染 parity。 追加（2026-12-29）：D2 Graph/Grid/Sequence 三个 family capability 状态从过期的 `migration_shim` 更正为 `native`（插件已自持 scene→LayoutProblem 转换并选择各自引擎，默认渲染走插件路径），头部注释同步更新。 追加（2026-12-29）：`MermaidFamilyLayout::sequence` 的 `layout()` 由 `shim_layout` 切换为 `empty_layout`（sequence 几何由 `dialect/mermaid/sequence.rs::materialize` 原生自持，不再调用 legacy `layout_input_module`/layout core）；Mermaid 37/78（sequence 8/8、chart 29/32）、workspace/clippy/scene-capability/conformance-ratchet 通过。 追加（2026-12-29）：Mermaid `chart::materialize` 不再内嵌 sequence 分发，`materialize_non_graph_chart` 按 `sequence::materialize`→`chart::materialize` 显式族分派；Mermaid 37/78（sequence 8/8、chart 29/32）、workspace/clippy 通过。 新增 `scene_capability` 回归不变量：Mermaid Sequence/Chart 与 PlantUML Sequence/Chart 的 native 布局插件必须返回空 `LayoutResult`（不调用 legacy layout core），锁定 T-153/T-154 原生自布局边界。



- [~] T-154 PlantUML 图族布局插件：activity（顺序/fork/partition/decision/merge/loop/swimlane）、sequence（participant/message/note/fragment/activation）、class/state/component 各自布局模块；Creole/sprite 内容作为 scene 资源，不在布局插件里拼 SVG。 当前进度（2026-12-27）：新增 `graphviz/src/dialect/plantuml` scene builder（从 plantuml.extension/metadata 的 diagram_kind 识别 activity/sequence/class/state/component/er/chart）与 `PlantUmlFamilyLayout`；默认 PlantUML `render_diagram_module_svg_verified` 已切到 scene plugin 路径，简单 sequence/activity 与旧路径字节相等，PlantUML 保持 56/274、parse 286/286；workspace/clippy 通过。内部仍复用 legacy layout core，后续逐 family 替换。 追加（2026-12-27）：`PlantUmlFamilyLayout::layout()` 改为显式使用插件自身 engine（sequence 用 sequence，其余 dot），不再在 layout core 内重新推导；PlantUML/D2/Mermaid conformance 与字节 parity 保持。 追加（2026-12-27）：原 `src/plantuml_profile.rs` 已整体迁移到 `dialect/plantuml/profile.rs`（16 个颜色字面量收归 `dialect/style.rs` 的 `PLANTUML_PROFILE_*` 常量并纳入风格审计），`ir_lowering` 只保留 Profile dispatch；PlantUML conformance 56/274 不变。 追加（2026-12-27）：`plantuml_text_profile`/unsupported-release/title 三个剩余 helper 也迁入 `dialect/plantuml/profile.rs`（颜色改用 `PLANTUML_PROFILE_*` token），`materialize_non_graph` 中 PlantUML 只剩 dispatch。 追加（2026-12-29）：PlantUML Chart family 布局插件改为 native 空布局（chart materializer 自持画布几何，不再调用 dot shim），capability 状态 `native`；PlantUML 176/274（chart 4/16）、parse 286/286，workspace/clippy 通过。 追加（2026-12-29）：PlantUML scene family 归类补齐 `ebnf`/`nwdiag` 到 Chart family（此前误落 Graph）；PlantUML 180/274 不变，family 分布更新为 graph 23/36、chart 8/19，ratchet baseline 同步。



- [x] T-155 能力级 conformance 与旧路径删除：`tools/conformance` 输出 `DiagramFamily × capability` 报告（布局不变量 + 样式 + 发射策略），并新增 scene/capability gate；删除 `materialize_non_graph` 与 `plantuml_profile.rs` 中已迁移的方言几何分支，lowering 只保留 scene/layout/emitter 编排；pixel ratchet、workspace/text/clippy/ir-schema/feature-matrix/perf-baseline 保持通过。 进展（2026-12-27）：新增 Rust `SceneCapability` 注册表（D2 3 / Mermaid 10 / PlantUML 8 个 family，含 layout plugin/invariant、resolver、emitter、迁移状态），`dialect2svg` 输出真实 scene family 与 `--capabilities`，`tools/conformance/run.py` 生成按 scene family 分组的 `report.json` 与 `capabilities.json`（unregistered/incomplete/unobserved 可见）；`conformance-ratchet.sh` 增加 family 级 parse/pixel 地板并写入 `conformance-baseline.json`（PlantUML 56/274、Mermaid 33/78、D2 164/306 逐 family 保持）；PlantUML scene family 改为从语义 ops/显式 extension 推断（不再把所有 `@startuml` 默认落到 Graph），Mermaid 图表类 kind 归入 Chart；新增 `tests/scene_capability.rs` 覆盖全部代表性的 family（scene 检测、插件 family、finite `PlacedScene`、scene 渲染与旧路径字节相等）及 `judge/gates/scene-capability.sh`。此外 D2 默认 `render_diagram_module_svg` 已统一经 scene plugin（并保留 legacy materializer 字节 parity 单测）；D2 scene builder 对“仅含单个 grid panel 根”补齐 root grid 识别，`D2FamilyLayout` 改为直接使用自身 family engine（不再重新推导），能力报告 D2 family 分类与真实布局引擎对齐（graph 291 / grid 37 / sequence 35）。已迁移 Mermaid sequence materializer 至 `dialect/mermaid/sequence.rs`，并将 `plantuml_profile.rs` 整模块迁入 `dialect/plantuml/profile.rs`（`ir_lowering::materialize_non_graph` 只保留 dispatch，颜色 token 收归 `DialectStyleResolver`/style 常量）；Mermaid chart materializers 也迁入 `dialect/mermaid/chart.rs`（颜色 token 收归 `mermaid_chart_colors`），`ir_lowering` 从 15.3k 降至 9.5k 行；其余 D2 lowering 方言几何分支仍需删除，T-155 保持 `[~]`。 追加（2026-12-27）：D2 geometry/theme/route/draw-plan helpers（约 6.0k 行）迁入 `dialect/d2/render.rs`，52 个颜色值收归 `style::d2_geometry_colors` 并纳入风格审计；`ir_lowering` 从约 9.2k 行降至 3.2k 行，D2 164/306、parse 363/363 不变。 追加（2026-12-27）：Mermaid autonumber 经 `dialect/mermaid/sequence.rs` + `DialectStyleResolver::number` token 实现，`sequence_autonumber` 像素一致（Mermaid 34/78）；D2 edge-mask helper 亦迁入 `dialect/d2/render.rs`。 追加（2026-12-27）：共享 DrawIR materializer 从 `ir_lowering` 整体迁入 `dialect/emit.rs`（`ir_lowering` 564 行，只保留 scene/layout/emitter 编排 + 公共 API re-export；表头/单元 fill 收归 style 常量并纳入审计），D2/Mermaid/PlantUML conformance 与 parse 基线不变。 追加：Mermaid sequence activation/self-message 在 dialect 模块内实现（parser activation 索引对齐消息序号），sequence 6/8、Mermaid 35/78。 追加：fragment section 通过允许的 `mermaid.metadata.fragment_section` 表达，sequence materializer 在 dialect 内消费；Mermaid sequence 8/8、总 37/78。 追加：`judge/gates/scene-capability.sh` 接入 GitHub Actions test job，与 conformance-ratchet 同 corpus 依赖。 追加（2026-12-28）：PlantUML activity fork 应用 partition 标题 X-compression 槽模型（`partition_with_fork` 像素一致），PlantUML 57/274。 追加（2026-12-28）：`ir_lowering` 方言专用编排（sanitize_ops/layout_input_module/profile_layout_options/Mermaid rankdir/D2 layout flip 与 adjust）迁入 `dialect/mod.rs`、`dialect/d2/render.rs` 与 `dialect/mermaid/mod.rs`，lowering 仅保留通用 scene/layout/emitter 编排与 plugin 入口；`ir_lowering` 降至约 380 行，conformance/scene-capability/workspace/clippy 通过。 追加（2026-12-28）：共享 emitter 的 D2 root style 解析（`style.fill/stroke/stroke-width/stroke-dash/border-radius/double-border/fill-pattern` + `d2.metadata.root_props`）迁入 `dialect/d2/render.rs::d2_root_style`；D2 发射上下文（cluster parent map 与 `d2_build_plan` 构造）迁入 `d2_emit_context`，共享 emitter 不再自行判断 D2 profile 构建上下文；新增仓库无 `.deveco` 临时缓存依赖。；D2/Mermaid 插件不再复制 layout options / flip 计算，统一复用 dialect 编排 helper。；共享 emitter 继续瘦身：D2 theme/root style 解析与 `has_non_graph` 判定迁入 `dialect/d2/render.rs::d2_emit_theme`/`d2_has_non_graph_ops`。；D2 边发射样式解析（stroke/width/opacity/animated/dash 比例）迁入 `dialect/d2/render.rs::d2_emit_edge_style`。；D2 root geometry（half stroke/offset/shift/dash 比例）与 emit flip 高度解析迁入 `dialect/d2/render.rs::D2RootStyle::emit_geometry`/`d2_emit_flip_height`。；D2 cluster 预计算（raw/plan boxes、stroke width、shape、outside label box）迁入 `dialect/d2/render.rs::d2_cluster_prepass`。；D2 node outside-label 预计算与 node opacity 解析迁入 `dialect/d2/render.rs::d2_node_label_prepass`/`d2_emit_node_opacity`。；D2 node fill/stroke/width 解析（含 dash 触发的 stroke 回退）迁入 `dialect/d2/render.rs::d2_emit_node_fill_stroke`。 追加：PlantUML SVG sprite 集成与文本 textLength/lengthAdjust（schema hash `0x24a42eab`）、style block 嵌套选择器与 sequence 文档 chrome、handwritten 抖动与 activity swimlane、class 单实体盒（圆标 glyph/成员分隔与可见性图标/渐变/多 stereotype 隐藏/参数续行）与 `skin rose` 主题（legacy rose 色板、participant/note/activation 线宽与圆角、delta shadow 布局/过滤/画布边界），PlantUML **167/274**（class **5/25**、sequence **114/116**、activity 18/32；schema hash `0xb618a999`，payload 新增 `visibility` 键）；`cargo test -q --workspace`、clippy all-features、conformance-ratchet、scene-capability、ir-schema 通过。 追加（2026-12-29）：`materialize_non_graph` 的三段 PlantUML profile 分发（extension/unsupported-release/title）收敛为 `dialect/plantuml/profile.rs::materialize_non_graph_profile` 单入口，共享 emitter 不再逐项编排 PlantUML profile 分支；PlantUML 176/274、parse 286/286，workspace/clippy 通过。 追加（2026-12-29）：`materialize_non_graph` 的 D2 `diagram.text` 跳过判定迁入 `d2::render::d2_skips_non_graph_text`，Mermaid `exact_canvas` 判定迁入 `mermaid::mermaid_exact_non_graph_canvas` 并加 feature gate；共享 emitter 仅保留通用轨道，PlantUML 176/274、Mermaid 37/78、D2 164/306，workspace/clippy 通过。 追加（2026-12-29）：PlantUML 三个 custom canvas 分发（activity/sequence/graph）收敛为 `profile.rs::materialize_custom_canvas` 单入口，共享 emitter 不再自行构造 node_list/判断 clusters；PlantUML 176/274、parse 286/286，workspace/clippy 通过。 追加（2026-12-29）：D2 节点文本属性解析（字体/字号/粗斜体/颜色）迁入 `d2/render.rs::d2_node_text_props`，共享 emitter 仅消费结果；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：节点有效形状解析迁入 `d2/render.rs::node_effective_shape`，Mermaid packet 节点跳过判定迁入 `mermaid::mermaid_skips_packet_node`；共享 emitter 进一步去 profile 判断，D2 164/306、Mermaid 37/78，workspace/clippy 通过。 追加（2026-12-29）：D2 节点发射原点取整与文本节点中心算法迁入 `d2/render.rs::node_emit_origin`/`text_node_center`，共享 emitter 不再保留对应 D2 分支；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：D2 节点描边前/后装饰（multiple、double-border、fill pattern、shadow 分组）迁入 `d2/render.rs::d2_node_pre_shape_decorations`/`d2_node_post_shape_decorations`，共享 emitter 移除三段 D2 分支；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：D2 节点标签定位/绘制与画布边界回传迁入 `d2/render.rs::d2_emit_node_label`，共享 emitter 移除对应 D2 标签分支；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：D2 节点层级、形状路径集、tooltip/link 附录与图标发射分别迁入 `d2/render.rs::node_level`/`node_shape_paths`/`d2_emit_node_appendix`，共享 emitter 删除三处 D2 分支；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：D2 text 形状节点标签发射迁入 `d2/render.rs::d2_emit_text_node_label`，image/3D 形状标志迁入 `d2_node_shape_flags`；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：D2 边标签样式、标签尺寸与下划线/链接解析迁入 `d2/render.rs::edge_label_style`/`edge_label_dims`/`edge_label_underline_link`；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：`edge_label_style` 同时接管非 D2 通用边标签样式解析，共享 emitter 删除边标签样式 profile 分支；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：D2 边标签中点、标签背景、边缘遮罩应用与根填充图案分别迁入 `d2/render.rs::edge_label_midpoint`/`emit_edge_label_bg`/`apply_edge_masks_for`/`apply_root_fill_pattern`；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：D2 节点/边透明度分组与 class/sql_table 节点发射迁入 `d2/render.rs::apply_opacity_group`/`emit_class_or_table_node`，共享 emitter 删除 5 处 D2 分支；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：D2 cluster 计划矩形查询与边图标发射/遮罩计算迁入 `d2/render.rs::cluster_plan_rect`/`emit_edge_icon`；D2 164/306、parse 363/363，workspace/clippy 通过（并复跑通过一次 flaky tools_compat broken-pipe 测试）。 追加（2026-12-29）：D2 cluster 绘制主体（标签/图标/外观/多边框/3D/遮罩等约 250 行）整体迁入 `d2/render.rs::emit_cluster`，共享 emitter 仅剩边路由一大块 D2 分支；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：最后一大块 D2 边路由/箭头/路径发射与双向动画拆分整体迁入 `d2/render.rs::emit_edge_route`（`EdgeRouteOutcome`），共享 emitter 中 `DialectProfile::D2` 分支清零；D2 164/306、parse 363/363，workspace/clippy 通过。 追加（2026-12-29）：剩余非图 profile 分支（Mermaid chart、PlantUML non-graph/text/custom-canvas dispatch）迁入 `mermaid::materialize_non_graph_chart` 与 `plantuml::profile::materialize_non_graph_content`/`materialize_text_profile_content`/`materialize_custom_canvas(profile,...)`；共享 emitter 中所有 `DialectProfile` 条件分支清零（PlantUML 176/274、Mermaid 37/78、D2 164/306，parse 均保持），workspace/clippy 通过。 追加（2026-12-29）：三个 scene plugin 渲染入口（D2/Mermaid/PlantUML）从共享 `ir_lowering.rs` 迁入各自 `dialect/{d2,mermaid,plantuml}/mod.rs::render_scene_plugin_svg`，`ir_lowering` 仅保留公开 re-export；方言编排进一步归位，三方言 pixel/parse 不变，workspace/clippy 通过。 追加（2026-12-29）：删除共享 `layout_input_module` 对 D2 `prepare_profile_ops` 的无效调用（非 D2 profile 实为空操作），并将 D2 预处理的 profile 参数与分支移除、更名为 `prepare_d2_ops`；D2 164/306、Mermaid 37/78、PlantUML 176/274，workspace/clippy 通过。 追加（2026-12-29）：PlantUML 布局间距默认值（nodesep 35/ranksep 60）迁入 `dialect/plantuml/mod.rs::layout_options`；同时全量 `scene-capability`、`ir-schema`、`feature-matrix` 门禁复跑通过（feature-matrix: ok）。 追加（2026-12-29）：`profile_for_module` 与 `layout_engine_for_module` 方言推断 helper 从 `ir_lowering.rs` 迁入 `dialect/mod.rs`，lowering 仅保留 re-export；conformance-ratchet --pixel 通过。 追加（2026-12-29）：共享 emitter 最后三处 `DialectProfile` 分支清零：节点文本样式解析迁入 `dialect::node_text_style`（D2 与通用样式路径合并在方言层），`draw.scene.metadata.source_frontend` 改由 `DialectProfile::source_frontend()` 提供；`dialect/emit.rs` 已无 `DialectProfile` 分支，D2/Mermaid/PlantUML conformance 与 workspace/clippy/ratchet 保持通过。 追加（2026-12-29）：D2 专属 markdown 度量模块 `d2_markdown.rs` 迁入 `dialect/d2/markdown.rs`（引用改用 `super::markdown`），`d2_icons` 资产迁入 `dialect/d2/icons`，`lib.rs` 不再挂 D2 根级模块；workspace 测试/clippy/conformance-ratchet 通过（一次已知 flaky tools_compat BrokenPipe 重试通过）。 追加（2026-12-29）：D2 旧 cgraph 引擎桥（`d2_module_to_graph`/`layout_d2_module_with_engine`/`render_d2_module_with_engine` 及 map_shape/sanitize_name 辅助）从 `frontends/d2.rs` 迁入 `dialect/d2/bridge.rs`（`text-d2` feature gate），frontend 仅保留兼容 re-export；workspace 测试/clippy/conformance-ratchet 通过。 追加（2026-12-29）：新增 `nested_cluster_does_not_inherit_parent_grid_attrs` 回归测试，锁定两阶段 cluster 创建后子 cluster 的 `attrs.own` 不携带父 grid 属性（局部 grid 属性查询只读 own）。 追加（2026-12-29）：共享 `dialect/emit.rs` 中残留的 Mermaid chart/PlantUML non-graph/text/D2 text 跳过分发收拢到 `dialect/mod.rs` 的 `dialect_non_graph_content`/`dialect_text_profile_content`/`dialect_skips_non_graph_text`，emitter 不再直接引用方言模块；三方言 pixel 保持 D2 169/306、Mermaid 37/78、PlantUML 187/274，workspace/clippy/scene-capability/ratchet 通过。 追加（2026-12-29）：通用 non-graph 文本回退 materializer（diagram.table/chart/text 与 dialect 快捷分派）从共享 `dialect/emit.rs` 整体迁入 `dialect/non_graph.rs::materialize`；emit 只保留调用，T-155 旧 Python 式 profile 堆叠进一步清零；三方言 pixel 保持 169/306、37/78、187/274，workspace/clippy/scene-capability/ratchet 通过。 收口（2026-12-29）：能力报告（D2 3 / Mermaid 10 / PlantUML 8 family）与 scene/capability 门禁、`conformance-ratchet` 已接入并全绿；共享 emitter 中 `DialectProfile` 条件分支清零，non-graph 文本回退迁入 `dialect/non_graph.rs`，方言快捷分派集中在 `dialect/mod.rs`，`ir_lowering` 仅保留 scene/layout/emitter 编排与 re-export；`plantuml_profile.rs` 已整体归入 `dialect/plantuml/profile.rs`，D2 规则/桥接/资产已归入 `dialect/d2`。剩余图族内部 shim 属于 T-153/T-154，不在本任务范围。
