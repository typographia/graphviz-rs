# IR 架构强化执行计划（PLAN v3.1）

> 本文件是 `ARCH-TODO.md` / `TODO.md` 的执行计划：迁移策略、依赖与波次、每个架构任务的步骤与注意事项、验证命令。目标与不变量见 `GOAL.md`。
> 上一版（统一 text2ir，G-T2I-01..13 全部关闭）原样归档在 `docs/plans/2026-12-19-text2ir-plan-v2.md`；它留下的验证命令并入本文件 §15。
> 任务编号 `T-xxx` 对应 `TODO.md`；`A-xx` 对应 `ARCH-TODO.md`。

## 0. 总则

### 0.1 迁移策略

- **所有路径经 IR（GOAL.md D-01）。** 任何任务都不得以"先直连、以后再接 IR"的方式交付。让路径"经过 IR"的方式是把 IR 做成存储本身，而不是在每个边界做一次转换。
- **先切片，后铺开。** 第一刀是纵向切片 1（T-003）：只做默认 `dot -Tsvg` 这一条路径，把 `Graph`/`Layout` 的后备存储换成 IR 存储，做到零整图转换。切片跑通、字节 gate 全绿之后，再把同一存储铺到其余格式、前端与工具。
- **新旧并存，逐个切换，每步可回滚。** 新内核先以旁路模块落地（`drawing_ir::ir`），旧 `model::Module` 保留到所有消费者迁完；消费者按清单逐个迁移，每迁一个跑全量门禁。
- **字节/像素 parity 是安全网。** 任何触及 `Graph`/`Layout`/rich/引擎的改动，以下 gate 必须保持全绿才算完成：`cross-validate`（有 C 参考构建时 ε=0，无则用已提交 golden）、默认与全 opt-in 测试、`layout-oracle`、conformance 解析 100%。不要为了"先合进去"放宽任何 gate。
- **先度量再优化。** 每个性能类任务开工前用 T-001 的基准取数，完成后用同一基准报告前后对比，写进 `TODO.md` 的勾选行。
- **opt-in 不泄漏。** 新模块若影响体积，默认不进 `full`，直到 T-121 证明 wasm 预算内。
- **并行**：按 GOAL.md 的 D-05（已决策），不引入 `rayon` 等数据并行依赖；数据并行只在结果逐位不变的地方做，用 `std::thread::scope` + 固定分块，feature 门控（`A-14`）。

### 0.2 依赖与波次

```
波次 0  T-001、T-002、T-122                              （门禁 + 过渡期去重）
波次 1  纵向切片 1：T-010 → T-013、T-014 → T-030、T-031 → T-003
波次 2  T-011、T-012、T-015、T-016、T-017                 A-02 余下（T-020~T-025）
        A-03 余下（T-032~T-034）  A-04  A-07（T-070~T-073）  A-11（T-110、T-113）
波次 3  A-05 ──► A-06 ──► T-074        A-09
波次 4  A-08 ──► A-10        A-14（T-140、T-141 可提前到波次 2）
波次 5  A-13                  A-12 收口（T-121）
```

| 波次 | 内容 | 说明 |
|---|---|---|
| 0 | T-001 ∥ T-002 ∥ T-122 | 都不阻塞；T-002 是过渡期措施，T-003 完成后复核是否还需要 |
| 1 | 纵向切片 1 | 评审中实测回归最大的路径；切片完成 = 默认 `dot -Tsvg` 的 IR 相关开销 ≤ 5% |
| 2 | A-02 余下 ∥ A-03 余下 ∥ A-04 ∥ A-07（T-070~T-073） ∥ A-11 | A-03 与 A-04 都改 `.td`，各自独立 worktree，合并时由 lead 处理 schema hash |
| 3 | (A-05→A-06→T-074) ∥ A-09（T-090~T-098） | A-05 依赖 A-01/A-03；A-09 依赖 A-07，T-017 在波次 2 已起步；T-074 的 (a) 依赖 T-060 与 T-070/T-071，(b)(c) 依赖 A-08 / A-05，可顺延到波次 4；T-065 在 T-074(a) 之后 |
| 4 | A-08 → A-10 | A-08 依赖 A-04/A-05/A-07；`TextMetrics` 接口可提前到波次 2 定义；A-14 依赖 T-054（跨引擎 thread_local 清理）；其框架与审计可以提前开始 |
| 5 | A-13 ∥ T-121 | 像素 parity 是最大的产品目标，依赖前四波的基础设施 |

同一波次内不依赖彼此的任务可以在独立 worktree 中由不同 agent 并行；合并后由 lead 复核全量测试（沿用 GOAL.md 的提交规则）。

### 0.3 每次提交的最低验证

```bash
cargo fmt --all -- --check
cargo test -q -p drawing-ir
cargo test -q -p graphviz-rs
bash judge/gates/ir-schema.sh
```

提交信息里写明任务编号（如 `T-021: …`），方便回溯。

---

## 1. A-00 止血：保持全路径经 IR，建门禁并去重

**涉及任务**：T-001、T-002、T-003

### 步骤

1. **T-001 先行**。新建 `judge/gates/cpu-perf.sh`：
   - 复用 `cross-validate/corpus-perf/*.gv` 与 `gen_corpus_perf.py`；构建用 `--profile perf`；
   - 每个文件 min-of-5，`taskset` 固定两个核心（与 `corpus-perf/BASELINE.md` 的做法一致）；
   - 基线文件 `cpu-perf-baseline.json`（文件名 → ms）；门禁 = TOTAL 劣化 > 10% 失败，单文件只报告（powersave 下单文件抖动可达 40%）；
   - 接入 `.github/workflows/ci.yml`（至少 push 触发；若 CI 机器噪声大，降级为 nightly + 本地强制）。
2. **验证门禁能拦住回归**：临时在 `render_svg_with_engine` 里加一个人为延迟，确认门禁失败，再撤掉。
3. **T-002 过渡期去重**（路径仍然经 IR，只是不做无用功）：
   - `reconstruct_graph` 不再重复 verify 已验证的不可变 module；
   - `registry.parse` 与 `verify_stage` 二选一；
   - `RichParity` 后端下不构建、不验证不被消费的 `draw_module` 与 pipeline 记录 module。
4. 用 T-001 的基准重测，把结果写进 `TODO.md` T-002 的勾选行。
5. **T-003 纵向切片 1** 是 A-00 的真正收口，步骤见 §2。

### 注意事项

- 所有路径继续经 IR；T-002 只删重复工作，不改路径。预计只回收约 40%，T-003 完成前默认路径仍有 2x 级开销，这是决策 A 下已接受的过渡状态，要在 `GOAL.md` 里程碑里如实记录。
- 评审用的测量方法：仓库外 scratch 基准，对 `corpus-perf` 每个文件分别计时 `parse_dot`、`gvc::layout`、`project_layered_graph_through_ir`、`reconstruct_graph`、`rich::from_graph_post_dot(...).to_svg_compat(...)`，并用计数分配器统计分配次数与字节数。T-001 落地时把这套度量收进仓库。

### 验证

```bash
bash judge/gates/cpu-perf.sh
cargo test -q -p graphviz-rs --test ir_pipeline
cargo test -q -p graphviz-rs --test svg_c          # 有 C 参考时字节比对
bash cross-validate/ci.sh                           # 有参考构建时
bash judge/gates/perf-baseline.sh
```

---

## 2. A-01 IR 本身就是 chunk

**涉及任务**：T-003、T-010 ~ T-017

### 目标形态（草图，细节由 T-010 的设计笔记定）

```rust
pub struct Pool { /* bump 分配；只用于构建新 chunk 与引擎工作列 */ }

pub struct Chunk { /* 不可变字节缓冲：头部（记录种类、记录数、字节数）+ 线格式记录 */ }

pub struct Module {
    chunks: ChunkDir,   // ChunkId -> chunk 句柄；&[u8]、Arc<[u8]>、mmap 都可以
    index: Index,       // 符号表 SymbolId <-> &str；元素 id -> 最新记录所在的 (chunk, row)
    base: usize,        // 上次整体重生成时的 chunk 序号；其后的 chunk 都是追加的（修订日志）
}
```

**读取：零拷贝、纯安全、不涉及所有权。**

```rust
impl Chunk {
    pub fn f64_at(&self, col: ColId, row: u32) -> f64 {
        let o = self.offset(col, row);
        f64::from_le_bytes(self.bytes[o..o + 8].try_into().unwrap())
    }
    pub fn str_at(&self, col: ColId, row: u32) -> &str { /* 符号表里的切片 */ }
}
```

- 借用字节、按元素解码：不 reinterpret、不 `align_to`、不 `from_utf8_unchecked`（D-06）；
- 字节序固定为小端，`from_le_bytes` 在小端目标上就是一次非对齐加载；
- 没有对齐要求，所以 chunk 可以位于任意缓冲的任意偏移：mmap、`Bytes`、wasm 内存、网络报文都直接读；
- 读者只持有借用；chunk 句柄与 `Module` 廉价克隆、可跨修订共享，不转移所有权。

**写入：只在构建新 chunk 时。** `ChunkBuilder` 提供 typed setter（`to_le_bytes` 写进 `Pool`），`finish()` 冻结为不可变 chunk。已有 chunk 永不修改。

**引擎工作列。** 迭代数值计算必须就地修改，不在 chunk 上做。`LayoutState` 是从 `Pool` 分配的 typed 列（`Vec<f64>` 等），阶段开始从 chunk 读入一次，结束写出 chunk 一次。

**增量（D-07）。** 编辑 = 追加 chunk（新记录 + 被修改记录的新版本），索引指向最新版本；`base..` 之间的 chunk 就是变更日志；累计追加量达到阈值后整体重生成。

**容器格式（T-016）。**

```
header     magic | 格式版本 | schema hash | 字节序与字长标记
directory  每个 chunk：种类 | 记录数 | 字节偏移
strings    符号表：一个 blob + 偏移数组
chunks     原始字节
```

写出 = 目录 + chunk 直出；解码 = 校验 header 与 schema hash → 包装字节 → 建索引。没有任何按元素的解码或拷贝。

### 迁移做法：façade 迁移，而不是重写消费者

`cgraph::Graph` / `Layout` 的使用方式保持不变：

- `Graph` 成为 diagram chunk 的读取 façade：节点/边/子图/属性的读操作落到 chunk 与索引上，按名字二分查找的字符串比较次数与现状相同；
- 布局期间的属性写入（引擎会改节点/边/图属性）走覆盖层：读取先查覆盖层，未命中读 chunk；布局结束把覆盖层合并发布为新 chunk；
- `Layout` 就是引擎的 typed 工作列（结构基本不变，改为从 `Pool` 分配、可复用），`g.layout.pos[i]` 语法不变；布局结束发布为 layout chunk；
- 引擎（layout 目录约 10.8 万行）、rich（约 8.9 千行）、各格式渲染器、CLI 工具都不需要改调用方式，就自然"经 IR"；
- `ir_pipeline.rs` 的投影/重建（`graph_to_module` → `module_to_graph`、`build_layout_module` → `extract_layout_state`）整体删除，因为不再有"Graph 与 IR 两个东西"；
- `layout.*` / `draw.*` 与文本、二进制成为**按需导出**（chunk 直出），不再是默认路径上的必经步骤。

### 步骤

1. **T-010 chunk 内核**：`Pool`、`Chunk`、`ChunkBuilder`、目录与索引、类型化读取；`#![forbid(unsafe_code)]`；附微基准（见下方目标表）。
2. **T-014 diagram chunk**：解析器直接写 diagram chunk。**必须保留**：按名字的二分查找语义、`print`/`html` 标志、cgraph 的迭代顺序（`canon`/`dot`/`plain` 的字节依赖它）。`Graph` 改为读取 façade + 覆盖层。
3. **T-013 layout 工作列**：`Layout` 的列改为 `Pool` 分配的 typed 工作列；稀疏通道（`*_xlabel_*`、`*_anchor`、`*_channel`）首次写入才分配；布局结束发布为 layout chunk。
4. **T-030 / T-031**：删除 `graphviz_layout_state` / `graphviz_attrs_state` 及 41 对 `enc_*/dec_*`——它们存在的唯一理由是"Graph 与 IR 是两个东西"。
5. **T-022 的最小版**：对 diagram / layout chunk 的生成式校验（typed，零分配），解析后跑一次，取代对旧 `model::Module` 的 `verify_module`。
6. **T-003 收口**：`render::svg::render_svg` 直接调用 `render_svg_raw`，`render_svg_through_ir` 退役。IR 工件改为按需导出，`render_dot_via_ir*` 等显式 API 改为从 chunk 导出。
7. **波次 2**：T-011 适配器、T-012 结构哈希、T-015 拷贝审计、T-016 容器格式、T-017 只追加修订。

### 目标（首测后校准；基线见 `ARCH-TODO.md` §0.1、§0.2）

| 指标（wideflat-m） | 现状 | 目标 |
|---|---|---|
| Graph → IR text module 构建 | 196 ms / 133 万次分配 | 不再单独发生（解析直接写 chunk） |
| verify layout module | 552 ms | < 10 ms，零分配 |
| 二进制写出（三个 module 合计） | 约 1.9 s / 约 972 万次分配 / 50.7 MiB，layout 解码失败 | ≤ 20 ms / 目录级分配 / ≤ 17 MiB |
| 二进制解码（三个 module 合计） | ≥ 0.68 s，layout 不可解 | ≤ 10 ms（包装 + 建索引） |
| `semantic_hash`（text module） | 275 ms | < 5 ms |
| 阶段间整表/逐元素拷贝（P16） | 6 处 | 只剩解析写 chunk、chunk 读入工作列、工作列写出 chunk |
| 默认 `dot -Tsvg` 的 IR 相关时间 | 约 93% 的 SVG 阶段 | ≤ 5% 端到端 |

### 注意事项

- **interned id 的数值不能影响输出。** `SymbolId` 按首次出现分配，因此输出顺序、哈希、相等判断只能按名字比较或显式按名字排序。这是确定性的硬约束。
- **读取路径不做批量转 typed。** 每元素解码对零散读取足够快（小端上就是一次加载），但热点循环一律走工作列，不要在 chunk 上做迭代计算。
- **覆盖层的读路径必须与现状同阶。** 未命中时直接读 chunk；命中时多一次小表查找。覆盖层只活在一次布局运行内，运行结束即合并发布。
- **`edge_probe` 这类解析期缓存不是 IR 数据**，留在 chunk 之外（不参与序列化、不参与哈希）；`seq`/`parse_events`/`cmd_graph_attrs` 等 canon 字节语义所需的头部信息进 document 的 typed 字段。
- **导出规范化。** 增量修订的 chunk 排列不是规范的。导出时按规范顺序写出存活记录（或先整体重生成再导出），保证"增量到第 N 步"与"从头构建"写出相同字节。
- **阈值。** 由 T-094 的基线确定度量（追加字节占存活字节的比例、chunk 数等）与取值；在此之前不写死。
- **可参照的成熟做法**：MLIR（`Operation` 的紧凑存储与 ODS、bytecode）、LLVM（`BumpPtrAllocator`、bitcode 缩写）、Cranelift（`PrimaryMap`/`SecondaryMap`/`EntityRef`）、rustc（arena + `IndexVec`）、rust-analyzer 的 rowan（不可变树、O(1) clone、子树共享）、salsa（按查询失效的增量计算）。只借鉴设计，不引入依赖。
- **容器格式**：现有 bitcode 只有测试在用，直接替换。schema hash 不匹配时 fail-closed；读取路径保持 `#![forbid(unsafe_code)]`。
- 迁移期间旧的 `Operation::new(...).with_attr(...)` 构造方式仍可经适配器（T-011）使用，避免一次性大爆炸。

### 验证

```bash
cargo test -q -p drawing-ir                      # roundtrip / coverage / incremental
cargo test -q -p graphviz-rs                     # 默认全量
cargo test -q -p graphviz-rs --release -- --ignored   # 重 oracle sweep，合并前跑一次
bash judge/gates/feature-matrix.sh
bash judge/gates/cpu-perf.sh
```

---

## 3. A-02 ODS 代码生成

**涉及任务**：T-020 ~ T-025

### 步骤

1. **T-020**：`tools/ir-tblgen` 增加输出：`OpKindId`/`AttrKeyId`/`TypeId` 枚举与名字表；`--check` 覆盖新生成物。
2. **T-021**：生成每种记录的类型化布局与读写访问器（记录布局由 `.td` 决定）：
   - 数值/枚举/引用字段 → 定长字段；字符串与嵌套记录 → 符号表或偏移引用；
   - 逐元素数值序列（样条控制点、多边形顶点、record 矩形）→ 稠密数组 chunk；
   - 不再支持开放结构：需要新语义就加 typed 字段，或者成为该方言自己的 op（GOAL.md I11；见 T-033、T-034）。
3. **T-022 verifier**：
   - 按 op kind 生成检查函数与函数表；类型系统能保证的（属性种类、必需键存在）不再运行时检查；
   - 错误信息只在失败路径构造——现在 `verify.rs:363` 与 `:498-506` 在 happy path 上对每个数组元素做 `format!`；
   - `verify.rs:78` 每个 region 克隆整个 scope、`:115` 每个 op 克隆 `Vec<Type>`、`:124-127` 属性查找 O(k²)——这三处随新内核自然消失，迁移时确认；
   - 拆成 `verify_at_boundary`（解析后、反序列化后、外部输入）与 `debug_assert_valid`（debug 构建）。
4. **T-023**：生成 canonical text printer/parser（调试与交换格式，格式不变）与 chunk 记录的类型化读写访问器（读 = 借用字节 + 按元素安全解码，写 = `ChunkBuilder` 的 typed setter；增删字段时自动同步）。
5. **T-024**：`.td` 增加 `OpInterface` 定义；生成 trait 与 dispatch 表。
6. **T-025**：按清单迁移消费者（每迁一个跑 `cargo test -p drawing-ir -p graphviz-rs`）。

### 注意事项

- 生成器输入仍用 `llvm-tblgen --dump-json`（不链接 LLVM C++）；普通 `cargo build` 依旧不依赖 LLVM，生成物提交入库。
- 现有 `base.td` 是手写的迷你 ODS。扩展时优先复用 MLIR `OpBase.td` 的概念与命名（`ins/outs`、`Attr`、`OpInterface`、traits），但不要直接 include MLIR 的 `.td`（会拉入大量无关定义且需要 `mlir-tblgen`）。
- schema hash 与 `docs/DRAWING-IR-TABLEGEN.md` 中的规模数字（98 ops / 95 types / 165 attrs）在 `.td` 变动后同步更新。

### 验证

```bash
cargo run -q -p drawing-ir-tblgen -- --td crates/drawing-ir/defs/ir.td --out crates/drawing-ir/src/schema_gen.rs --check
bash judge/gates/ir-schema.sh
cargo test -q -p drawing-ir
cargo clippy -q -p drawing-ir -p drawing-ir-tblgen --all-targets -- -D warnings
```

---

## 4. A-03 权威数据上移

**涉及任务**：T-030 ~ T-034

### 步骤

1. **T-030 / T-031**：随纵向切片完成（§2 步骤 4）。`ir_pipeline.rs:1628-2243` 约 600 行手写编解码清零。
2. **T-032 DOT**：
   - `attrlist_to_attr`（`ir_frontend.rs:187-200`）把每条属性展开成 `{name, value, print, html}` 四键字典，wideflat-m 仅 text module 就 133 万次分配 / 116 MiB（`Graph` 克隆是 16 万次 / 12.5 MiB）；改为属性表后这一项应降到与 `Graph` 同量级；
   - `graph_to_module` 里的 `label`/`shape`/`size`/`style` 与 `body.attributes` 是同一数据的两份副本——只留属性表，其余改为 accessor；
   - `parse_events`/`cmd_graph_attrs`/`dot_seq`/`dot_name_html` 等 canon 字节语义所需的头部信息，放进 document 的 typed 属性。
3. **T-033 非 DOT 前端**：按 DIALECT-IR-ALIGNMENT.md 已有的原则——"语义一致才共享，方言差异保留"。语义一致的（类成员、ER 字段、序列参与者/消息/片段、基数）落为 typed 共享属性；方言独有的进各自的扩展 op。
4. **T-034**：收紧 `open = 1`；加 verifier 规则禁止 `layout.*` 的 metadata 出现引擎私有 blob。

### 注意事项

- 这一步是 A-13（像素 parity）的前置：布局引擎和渲染器只有拿到 typed 的一等数据，才可能被多个前端共享。
- layout module 现在把同一份几何存两遍（`layout.*` op 与 blob，属性单元数是 text module 的 3.7 倍）；T-030 之后用 T-016 的基准确认体积回落。
- 改 `.td` 会改 schema hash，注意与 A-04 的并行分支协调（见 0.2）。

### 验证

```bash
cargo test -q -p graphviz-rs --test ir_pipeline --test dot_frontend
cargo test -q -p graphviz-rs --features text-plantuml,text-mermaid,text-d2,text-paperdraw,text-penrose,text-textusm --test dialect_alignment
python3 tools/conformance/run.py --no-pixel      # 解析 conformance 保持 100%
bash judge/gates/cpu-perf.sh
```

---

## 5. A-04 方言整理

**涉及任务**：T-040 ~ T-044

### 步骤

1. **T-040**：`diagram.td:49-87` 中 `GitGraphAttr/PacketAttr/EbnfAttr/RegexAttr/JourneyAttr/TimelineAttr/NoteAttr/CategoryAttr/ScreenAttr` 等 Mermaid 专属列迁出 `diagram.node`，成为 `mermaid.*` 方言自己的 op。按 GOAL.md I11（所有 IR 过所有 pass）：这些 op 与 `diagram.*` 同处一个 module、是同一 block 里的普通 op，引用用普通 SSA operand；不设"挂载到宿主元素"的特例。通用 `diagram.extension`（字符串 kind + 开放 payload）退役，`d2.image`/`d2.sql_table`/`d2.class`/`d2.sequence` 成为 `d2.*` 的正式 op。
2. **T-041**：verifier 加"同作用域 `id` 唯一"；SymbolTable 作为分析结果缓存（A-09 复用）；`diagram.edge` 以 operand 为准，`source_id/target_id` 降级为可选的调试信息或删除（`verify.rs:470-488` 的对齐检查随之消失）。
3. **T-042**：`layout.item` 与 `layout.node/edge/cluster` 词表合并。
4. **T-043**：`draw.path.d: StrAttr`（`draw.td:55`）改为类型化路径段；`draw.text` 的 lines/runs typed；`draw.connector.arrows` typed；`data-pptx-*` 迁出 `MetadataAttr`（`attrs.td:23`）到 `pptx` 命名空间。
5. **T-044**：`GeometryAttr`（`attrs.td:9`）拆分。

### 注意事项

- `tests/coverage.rs`（3199 行）与 `specs/*.allium` 覆盖了每个属性的"可编码性"；每迁一个属性同步改覆盖用例，不要用 `open` 结构蒙混。
- `diagram.edge` 的双重端点表示目前被 `verify_edge_endpoints` 保护；改单一表示前先统计有多少前端依赖 `source_id/target_id` 字符串。

### 验证

```bash
cargo test -q -p drawing-ir --test coverage --test roundtrip --test semantics
bash judge/gates/ir-schema.sh
cargo test -q -p graphviz-rs --features text-plantuml,text-mermaid,text-d2,text-paperdraw,text-penrose,text-textusm
```

---

## 6. A-05 统一布局问题表示与引擎契约

**涉及任务**：T-050 ~ T-054

### 步骤

1. **T-050**：定义 `LayoutProblem`/`LayoutState`/`LayoutResult`。纵向切片之后 diagram/layout store 就是现成的 SoA 后端，`LayoutProblem` 直接以它为存储，不再经 `Graph` 中转。
2. **T-051**：新 trait（示意）：

   ```rust
   pub trait LayoutAlgorithm: Sync {
       fn id(&self) -> AlgorithmId;                    // 来自 algorithms.td 生成表
       fn capabilities(&self) -> &'static Capabilities;
       fn incremental(&self) -> IncrementalPolicy;
       fn layout(&self, problem: &LayoutProblem, opts: &Options,
                 state: &mut LayoutState, prev: Option<&LayoutResult>) -> Result<(), LayoutError>;
   }
   ```

   `algorithms.td` 的 `requires/provides`（目前零运行时读取）用于组合前的能力协商；缺能力 → 类型化 `UnsupportedFeature`，不静默降级。

   `LayoutAlgorithm` 同时是布局级 pass 的契约（§8）：一个算法可以整体是一个 pass，也可以是一张布局级子调度表。
3. **T-052**：删除 `layout_adapter.rs`（`LayoutGraph → Graph → LayoutResult` 的再转换）与 `layout_bridge.rs` 的 `LayoutGraph/PlacedNode/…`；`layout/profile.rs:172-299` 的手写引擎族映射改为表数据。
4. **T-053**：按引擎迁移，顺序 dot → neato/sfdp/fdp → twopi/circo → osage/patchwork → 扩展算法。每个引擎：迁完 → 跑它的 gate → 提交。
5. **T-054**：thread_local 改显式 `LayoutCtx`。使用点如 `neato/engine.rs:295,321,377`（`elk_layered::set_port_ends`、`dagre::take_pending_edge_labels`、`ports::set_pending_ends`），`thread_local!` 定义散在 layout 目录 11 个文件。只需处理"跨引擎传参"这一类；用于模拟 C 全局状态的 memo/静音开关（如 `support/pathplan.rs:919`、`support/nodeinit.rs:17`）可以保留，但要确认它们不阻碍重入。

### 注意事项

- 这是改动面最大的一步（layout 目录约 10.8 万行）。纵向切片已经让引擎通过 façade 读写 IR 列，所以这里的迁移只是"换入口类型"，不再涉及存储替换。
- dot 的字节 parity 最严（`cross-validate` 24 格式 × 100 文件）；dot 迁完必须全量跑一次 sweep 再继续。
- 扩展算法（ELK/dagre/TALA/sequence2 等）的"正确"由 `layout-oracle` 与各自 e2e 黄金定义，迁移前确认这些 gate 在本机可运行。
- `LayoutAlgorithm` 契约要能同时承载"整体一个 pass"和"一张子调度表"两种形态（类比 LLVM 寄存器分配），A-06 拆出的 phase 才能不改上层调用方式就接入（§8）。

### 验证

```bash
bash cross-validate/ci.sh                       # 有 C 参考构建
bash judge/gates/layout-oracle.sh
cargo test -q -p graphviz-rs --features <全部 opt-in layout features>
cargo test -q -p graphviz-rs --test tala --test extra_layout --test new_algos --test profile_compat --test shared_layout_pipeline
```

---

## 7. A-06 布局 sub / nano-pass 库与算法组合

**涉及任务**：T-060 ~ T-065

### 步骤

1. **T-060**：从 dot 抽 phase（`dot/acyclic.rs`、`dot/rank.rs`+`dot/ns.rs`、`dot/mincross.rs`、`dot/position.rs`、`dot/dotsplines.rs`），统一签名 `(problem, state, phase_opts) -> Result<…>`。dot 的行为字节不变。
2. **T-061**：对 dagre / elk.layered / tala / sequence / sequence2 的每个同名阶段写一张评估表：算法是否同源、差异在参数还是在启发式本身、迭代次数与平局打破顺序是否一致。
   - 仅参数不同 → 改用共享 phase + 参数集；
   - 启发式不同（例如 ELK 的 layer-sweep 与 dot 的 mincross、TALA 自带的 levels）→ 保留实现，共享基础设施：层工具、交叉计数、barycenter/median、network simplex 求解器、Brandes–Köpf、稳定排序。
   - dot 与 dagre 的 network simplex、Brandes–Köpf 定位很可能同源（dagre 的这两段移植自 Graphviz 系），是最有把握的两个共享点；先用 gate 验证等价，再共享实现。
3. **T-062**：合并三份 neato 路由器（`neato/router.rs:540,699,713`、`osage/route.rs:920,350,377`、`twopi/splines.rs:1156,1028`，函数同名同职责）。
4. **T-063**：打包胶水（`circo/pack.rs:21`、`twopi/pack.rs:10`、`twopi/mod.rs:357`、`neato/elk_mrtree.rs:1528`）、postproc（`dot/postproc.rs`、`neato/postproc.rs`）、簇标签引导（`dagre/mod.rs:272`、`elk_layered.rs:981`、`grid.rs:1577`）各合一。
5. **T-064**：`algorithms.td` 的 `Algorithm` 记录（目前只有 options / requires / provides）增加调度表声明：有序的 sub-pass 引用 + 选项，可嵌套。声明了调度表的算法展开为布局级子调度表，未声明的作为单个原子 pass（类比 LLVM 寄存器分配：整体一个 pass，或展开为流水线；执行机制见 §8）；`docs/LAYOUT-ALGORITHM-INDEX.md` 同步。
6. **T-065**：布局 stage 拆为 sub / nano-pass。先把共用的头尾从各引擎里抽出来——`prepare`（diagram → `LayoutProblem`）与 `publish`（`LayoutState` → layout chunk）；再在 T-074(a)（dot 展开为五个 phase）之上，把分层族（dot）与力导向族（neato / sfdp）各写成"共用头尾 + 专属中段"的调度表；最后选一个 phase（rank）试拆 nano-pass。每一步拆分都跑"原子 pass ↔ 拆分后调度表"的逐字节等价 gate。切入点：dot 的驱动 `dot_layout_at`（`dot/dotinit.rs:602`）本来就是直线调用 `dot_rank → dot_mincross → dot_position → dot_splines`，最容易先拆；力导向族的驱动 `neato_layout_inner`（`neato/engine.rs:544`）是整体式的，头尾（路由表、pack、postprocess）与中段（按 mode 选初始化和迭代）混在一起，是"共用头尾 + 专属中段"要拆的对象。

### 注意事项

- **"复用"的判据是 gate，不是代码相似。** 两份实现看起来一样，但平局打破顺序、迭代上限、浮点累加顺序差一点，输出就不同。每次共享都必须让使用该 phase 的每个引擎的 gate 保持全绿；证明不了就不共享实现，只共享基础设施。
- 不要为了共享而给 phase 加大量 `if profile == …` 分支——那是把三份实现变成一份难读的实现。差异应体现在参数集与策略对象上。
- phase 是布局级的 pass（类比 LLVM 寄存器分配流水线里的各个 MachineFunction pass，D-02），跑在 `LayoutProblem` / `LayoutState` 上；phase 之间传递的中间结果是布局级 analysis（依赖 / preserved）。共享与否只影响 phase 的实现，不影响调度表的形式。
- **拆分的每一步由 gate 证明**：把一个原子 pass 拆成子调度表后，输出必须与拆开前逐字节相同才能合入。由此得到迁移阶梯：整体原子 pass → 抽出共用的 `prepare` / `publish` → 拆 phase → 拆 nano-pass，每一步可停、可回滚；还没拆的引擎就是原子 pass，不阻塞别人。
- **拆到多细**：以"能被 gate 证明，并且带来复用、增量或并行收益"为准，不为纳米而纳米。sub-pass 之间传递的中间结果是布局级 analysis（依赖 / preserved）；pass 越细，preserved 得越多，A-09 能跳过的重算越多，A-14 能并行的单元也越明确。
- 浮点：禁止任何重结合（reassociation）；顺序敏感的求和不要并行化。

### 验证

```bash
bash cross-validate/ci.sh
bash judge/gates/layout-oracle.sh
cargo test -q -p graphviz-rs --features <全部 opt-in layout features> --test tala --test dagre_full --test elk_layered_full --test elk_layer_dagre --test mincross_c --test rank_c --test pack_c
```

---

## 8. A-07 Pass 管理器与调度表

**涉及任务**：T-070 ~ T-074

### 模型（GOAL.md D-02、I12）

- `pipeline` 方言退出 IR。它现在是一条"按顺序记录阶段名"的日志：`LoweringRule` 只有 `name/source/target` 三个字符串，`finish_stage` 的 `payload: None`，不持有数据、不驱动执行，默认 SVG 渲染还要 verify 它一次（`ir_pipeline.rs:688-719` 是在解析、布局、渲染都跑完之后才补写它）。
- 取而代之的是**调度表**：有序的 pass 条目列表。条目有两种：
  - 原子 pass：名称 + 选项（即尚未拆分的子调度表）；
  - 子调度表 + 作用域锚点：对该作用域下的每个锚点（module / page / cluster / 连通分量）各执行一遍。
- 调度表是数据，不是 IR：内置默认由 TableGen 或 Rust 表生成，也可以从文本加载。文本形式只表达"顺序 + 嵌套"，不引入 SSA 值，也不进 verifier。示意：

  ```
  module(
    lower(dot→diagram),
    layout(dot{rankdir=TB}),
    lower(layout→draw),
    render(rich, svg))
  ```

  嵌套的写法（子调度表 + 作用域锚点），例如逐连通分量布局再打包：`component( layout(neato), pack )`。

- **局部 pipeline 用同一种调度表表示**（D-02 的要点）。三类局部 pipeline：
  1. 算法内部：`layout(dot)` 拆成 `prepare, acyclic, rank, order, position, route, postproc, publish`，phase 之下还可再拆 nano-pass（A-06，T-064 / T-065）。
  2. 前端内部：某个前端的 lowering pass 序列（`mermaid.* → diagram.*`）。
  3. 作用域锚定：对每个 page / cluster / 连通分量各跑一遍的子流程。
- MLIR 的对应物：嵌套的 `OpPassManager`（`builtin.module(func.func(...))`），以及把一条 pipeline 注册成 pass、在另一条 pipeline 里使用。
- **布局 phase 类比 LLVM 的寄存器分配**：pass 分两级——IR module 级的 pass 遍历其作用域内的 IR op；布局级的 pass 作用于完整的 `LayoutProblem` / `LayoutState`（类比作用在 MachineFunction 上的 regalloc 及其前后各 pass）。两级共用同一个 PassManager、分析依赖 / preserved、ChangeLog 与 provenance trace。
  调度表是深度不限的树，原子 pass 只是尚未拆分的子调度表。一个布局算法在顶层调度表里始终是同一个条目 `layout(dot{…})`：没拆时是原子 pass（黑盒实现），拆开后是一张布局级子调度表——共用的头尾（`prepare`：diagram → `LayoutProblem`；`publish`：`LayoutState` → layout chunk）加算法专属的中段；中段的每个 phase 还可以再拆 nano-pass。由 `algorithms.td` 的调度表声明决定。不同算法就是不同的 sub-pass 组合。示意（实际划分由 T-065 按代码定）：

  ```
  layout(dot)   = prepare, acyclic, rank, order, position, route, postproc, publish
  layout(neato) = prepare, init(stress), optimize(force{maxiter}), route(spline), postproc, publish
  ```

  算法可以先以原子 pass 进入调度机制，拆一层、证明一层，上层调度表不变（T-065）。
- **provenance trace** 记录实际执行的整棵调度树：每个 pass 的名称、选项、作用域、执行顺序、阶段前后的内容哈希。它是执行后的输出（挂在模块元数据上或写成旁路文件），不在渲染路径上 verify。

### 步骤

1. **T-070**：`PassManager` / `AnalysisManager` / `ChangeLog` / `IRMapping` 骨架，按作用域类型分两级实例化：IR module 级（遍历全部 op）与布局级（作用于完整的 `LayoutProblem` / `LayoutState`，类比 LLVM 的 MachineFunction pass）。调度表是递归结构：`Schedule = [Entry]`，`Entry = Pass{name, options} | Nested{anchor, schedule}`。pass 拿到其作用域内的完整 IR 并遍历其中全部 op：认识的按 op interface 处理，不认识的原样保留（GOAL.md I11，有性质测试）。pass 声明它依赖的分析与它 preserved 的分析。
2. **T-071**：`pipeline` 方言退出 IR；调度表的默认值（每个前端 × profile 的顶层流程）由 TableGen 或 Rust 表生成，并支持从文本加载；provenance trace；`PipelineBuilder` 退役。
3. **T-072**：lowering pattern：`LoweringRule` 带函数体与 legality（源方言 / 目标方言 / 哪些 op 合法）；前端方言 → `diagram` → `layout` → `draw` 的每条规则可单测。
4. **T-073**：`ir-opt`（独立 bin，不进 wasm）：`--pass-pipeline='…'`（文本形式见上）、`--run-pass`（只跑指定的 pass，含布局级 phase）、`--print-ir-after-all`、`--verify-each`、`--dump-timing`；输入输出用列式二进制。
5. **T-074**：局部调度表落地三例：(a) `layout(dot)` 条目展开为布局级子调度表（dot 的五个 phase），同时保留"整体当一个 pass"的调用方式，行为字节不变；(b) D2 前端的 lowering 序列写成局部调度表；(c) 一个作用域锚定的子流程（按连通分量 `component(layout(…), pack)`）。

### 注意事项

- 调度表只有"顺序"和"嵌套"两种结构，与 MLIR 一致。循环、分支、择优（例如 TALA 多种子尝试后取最优）是 pass 内部的逻辑，不进调度表。
- 布局级 pass 不是 IR module 级 pass：它不遍历 IR op，作用对象是布局作用域内完整的工作列。不要把两级揉成一个 trait 再用 `if level == …` 分支——按作用域类型分别实例化（LLVM 的新 PassManager 也是按 IR 单元类型分别实例化的）。
- phase 之间传递的中间结果（rank 分配、层内次序等）是布局级的 analysis：后面的 phase 声明依赖，前面的 phase 声明 preserved。这既是组合 phase 的接口，也是 A-09 判断"哪些 phase 可以跳过重算"的依据。
- 作用域锚定的子流程对每个锚点拿到的是该锚点下的完整 IR，仍然遵守"所有 IR 过所有 pass"（I11）。
- 退役 `pipeline` 方言会改 schema hash 与 `tests/pipeline.rs`、`specs/coverage-pipeline-layers.allium`；与 A-04 并行时注意合并顺序（建议 A-07 的 `.td` 改动最后合）。
- pass 的"preserved"声明是 A-09 增量生效的前提，设计时就按"每个 pass 声明它读什么、写什么"来做，不要事后补。
- **所有 IR 过所有 pass**：不要为某类 op 另开"只处理自己人"的遍历入口。一个 pass 如果只关心 `diagram.*`，它仍然要走过 module 里的 `mermaid.*`、`d2.*` op 并保持它们不变；需要处理它们时，再加对应的方言 lowering pass。

### 验证

```bash
cargo test -q -p drawing-ir --test pipeline
cargo test -q -p graphviz-rs --test ir_pipeline
bash judge/gates/ir-schema.sh
```

---

## 9. A-08 前端共享 lowering 层

**涉及任务**：T-080 ~ T-084

### 现状

除 DOT（以及只有测试在用的 D2 桥 `d2.rs:3960`）之外，其余前端的 SVG 全部是固定网格预览：`d2.rs:3338` 与 `plantuml.rs:2473` 都是 200×76 盒、`mermaid.rs:1466` 与 `textusm.rs:2430` 都是 140×48 盒；不经过任何布局引擎；标签尺寸不调用 `common/textspan.rs`。这也是 conformance 像素一致率为 0% 的直接原因。

### 步骤

1. **T-080**：在共享层实现唯一的 `diagram → layout → draw` lowering（输入 `diagram.*` + 算法名，输出 layout store + `draw.*`）。这条 lowering 的 pass 序列、以及各前端自己的 lowering 序列，都是局部调度表（D-02，§8）。先让一个前端的一个图型（D2 flowchart，已有 cgraph 桥与 dagre/TALA）跑通，再推广。
2. **T-081**：三份 IR→Graph 转换合一；纵向切片之后 `Graph` 是 IR storage 的 façade，它们退化为视图构造。
3. **T-082**：用 T-021 生成的 builder 取代六份手写 emitter（`mermaid.rs:1034`、`textusm.rs:216`、`d2.rs:2492`、`plantuml.rs:2011`、`paperdraw.rs:2603`、`ir_frontend.rs:432`）；`attr_str`×6、`provenance`×5、`JsonParser`×2 收敛到共享 util。
4. **T-083**：facade 分派改注册表驱动（`frontends/mod.rs:87-108`、`text2ir.rs:558-584`）。
5. **T-084**：序列/类/ER 的共享语义 lowering（解析各做各的，解析后的 lowering 只有一份）。
6. 删除网格 materializer；各前端测试改为断言"经真实布局产出的 SVG 满足结构性质"（节点不重叠、边端点落在节点边界等），不断言具体坐标。

### 注意事项

- 解析 conformance 100% 是硬底线（`tools/conformance/run.py --no-pixel`），本任务只动解析之后的部分。
- 各前端的"默认布局引擎"选择写在 schedule 里（D2：dagre/TALA；Mermaid：dagre；PlantUML：其自有布局，A-13 落地），不要写在前端代码里。
- 推广顺序：D2 → Mermaid → PlantUML → TextUSM；Penrose / PaperDraw 不在像素 parity 范围，只做"能走共享 lowering"。

### 验证

```bash
python3 tools/conformance/run.py --no-pixel
cargo test -q -p graphviz-rs --features text-plantuml,text-mermaid,text-d2,text-paperdraw,text-penrose,text-textusm --test text2ir --test dialect_alignment
```

---

## 10. A-09 增量：只追加 + 阈值重生成，产出 delta 与轨迹

**涉及任务**：T-090 ~ T-098

### 模型（GOAL.md D-07、D-08）

- 增量是唯一的模式：没有"默认模式 / 增量模式"的切换。会话从空基准开始，第一次修订就是从空开始。
- IR 只追加：每次修订追加新 chunk（新记录，以及被修改记录的新版本），已有 chunk 不改；索引指向每个元素的最新版本。
- `base`（上次整体重生成）之后追加的 chunk 就是变更日志，不需要另外维护一份。
- 未变的 chunk 在修订之间直接共享：旧修订仍然完整可读，克隆一个修订是 O(1)。
- 增量状态按会话（文档）界定：一次性 API（CLI、`render(source)`、wasm `convert`）每次新建会话，输出与调用历史无关；跨会话只允许结果与重算逐位相同的缓存。
- 每次修订的布局按引擎能力决定：声明了 `continuity` 的引擎保留存活元素的几何、只算新增元素（两次整体重生成之间不保证与参考一致）；未声明的引擎对当前内容重新布局，输出逐字节等于参考。两种引擎都产出 delta。
- 累计追加量达到阈值后整体重新生成一次：对当前源码从头跑完整流程。重生成后的输出与从头计算逐位一致。
- 产出不只是新的一帧，还有 delta：哪些元素移动了、从哪到哪（移动方案），以及可选的中间帧（轨迹）。见 GOAL.md D-04。

### 步骤

1. **T-090**：`ModuleEditor` 重写——编辑 = 追加 chunk（现在 `find_op` 是全树线性扫描并就地改 `Operation`，`incremental.rs:81-107`；`from_module` 全树求 max id，`:146-163`）。寻址走索引，O(1)。
2. **T-091**：结构 diff。取 `base..` 的追加 chunk 即可；一次性调用（新会话）或从头解析得到的新修订（例如重新打开文件）用 chunk 内容哈希与旧修订对齐、共享未变 chunk。
3. **T-092 缓存失效**：AnalysisManager 以追加的 chunk 序列为变更日志，失效 `TextMetrics`、`NodeSizes`、`LabelLayout`、`LayoutResult` 等依赖它们的缓存。这一类缓存命中与重新计算逐位一致，是 A-09 的主体。布局拆成 sub / nano-pass（T-065）之后，pass 越细、preserved 的分析越多，能跳过的重算越多。
4. **T-093 每次修订的布局**：按引擎能力决定。声明了 `continuity` 的引擎把布局结果作为 chunk——未变部分直接复用，追加部分只算新增元素（新节点的位置、新边的路由）；未声明的引擎对当前内容重新布局（输出逐字节等于从头计算）。两种引擎都产出 delta。累计追加量达到阈值后整体重生成，重生成后的输出与从头计算逐位一致（D-07、D-08）。
5. **T-094**：增量 SLO 基准：1k 节点图连续编辑，测量单次"编辑 + 失效判定"、重生成前的最大延迟、整体重生成耗时；据此确定阈值的度量与取值。
6. **T-095 layout delta**：对齐新旧修订的 layout chunk，产出 `layout.delta` chunk——每个元素的 `moved / resized / rerouted / added / removed` 与前后几何。只追加的修订让这件事很便宜：共享的 chunk 内容哈希相同，直接跳过；只比较真正新写的 chunk。引擎无关。
7. **T-096 tween 共享 pass**：现有实现在 `neato/tala.rs:1647-1717`（`tween_layouts` / `tween_geometry` / `tween_graph`）——按节点名、边身份、簇路径对齐；曲线段形状一致时插值控制点，否则按弧长重采样（≤ 64 段）；给出进入/退出记录。它只依赖两个已完成的布局，规则是通用几何操作，但目前放在 TALA 模块里、只按 TALA 口径测试（`tests/tala_tween.rs`）。把对齐与插值抽到共享层，输入改为两个 layout chunk；TALA 改为调用它，原有测试作为等价性 gate。
8. **T-097 连续性布局**：TALA 已有（`tala.rs:188-211`）——上一帧几何经 `pos` / `tala-prev-route` / `tala-prev-box` 属性传入，存活节点与路由原样保留，新边/新叶子贴着宿主放置，`tala-export-previous=true` 把当前几何写成下一轮的输入。它现在是无状态的字符串属性协议，改为读取上一修订的 layout chunk。其它引擎按能力声明推进（见注意事项）。
9. **T-098 会话 API**：`Session` 持有文档级增量状态（基准、chunk 目录、缓存），`Session::apply(edit)` 追加修订；一次性 API（CLI、`render(source)`、wasm `convert`）每次新建会话。这一条是"全部为增量模式"之下保住"同一输入同一输出"的前提：增量状态不能按进程全局存放。测试：同一内容经一次性 API 与经若干次编辑到达——未声明 `continuity` 的引擎输出逐字节相同；声明了的引擎在整体重生成后逐字节相同。

### 注意事项

- **与参考一致性的保证点**（D-08）：新会话的第一次修订；未声明 `continuity` 的引擎的每一次修订；任何引擎在整体重生成之后。只有声明了 `continuity` 的引擎在两次整体重生成之间会偏离参考——需要与参考一致的导出，在导出前触发整体重生成即可。
- verifier 目前不检查 `id` 唯一性——同 id 的两个 op 能通过校验，而 `find_op` 返回第一个匹配。T-041 修掉之前，不要在任何生产路径上依赖 `(op 名, id)` 寻址。
- 稳定身份的来源是索引里的 Symbol；`OpId`/行号在整体重生成后会变。对齐靠 Symbol + 内容哈希。
- 被覆盖的旧版本记录在重生成前一直占着内存，这是有意的：用空间换取"只追加"。阈值决定这笔空间的上限。
- **现有可利用的基础**：输入带位置与路由（`Layout.pos_attr` / `user_splines`，`cgraph/model.rs:288-293`；`nop` 引擎读取 `pos`，`layout/nop.rs`）；neato 力导向的 `pin`（`neato/force.rs:14`）；ELK 移植的 `elk.interactive`（非 interactive 时随机初始位置，`neato/elk_graph.rs:591`）；为动画/连续性保留的 `LabelAnchor { percent, fixed }`（`cgraph/model.rs:256-265`）。
- **分层族为什么难**：dot / dagre / elk.layered 的结果是全局启发式（rank → 层内序 → 坐标）的整体解，加一个节点可能让大量既有节点移位。可行的实验方向是"固定存活节点的 rank 与层内序，只把新节点插入现有层"，需要逐引擎验证；验证不了就用 delta + tween（元素会移动，动画平滑）。
- **轨迹的来源**：渲染端用 delta 的起止点插值；tween pass 给出中间帧；力导向引擎可以额外暴露抽样的逐迭代坐标作为关键帧。时序与缓动策略属于 tween pass，不属于布局引擎。

### 验证

```bash
cargo test -q -p drawing-ir --test incremental
cargo test -q -p graphviz-rs --test ir_pipeline
bash judge/gates/cpu-perf.sh          # T-094 的增量基准并入此门禁
cargo test -q -p graphviz-rs --features layout-tala --test tala_tween   # T-096 的等价性 gate
```

---

## 11. A-10 共享派生计算缓存

**涉及任务**：T-100 ~ T-103

### 步骤

1. **T-100**：`TextMetrics` trait + 内容寻址 memo（键 = `(FontSpec, text)` 的哈希）。后端按 profile：graphviz（现有 `common/textspan.rs` 估算器）、d2、mermaid、plantuml——三个参考实现各有自己的字体栈与度量方式，像素 parity 需要各自的等价实现。
2. **T-101**：形状几何与 record 布局 memo。
3. **T-102**：样条与标签放置 memo（键 = 端点几何 + 端口 + 路由种类 + 样式的哈希）。
4. **T-103**：前端标签尺寸全部改走 `TextMetrics`。

### 注意事项

- memo 的键必须包含影响结果的全部输入（字体、字号、粗斜体、文本、转义模式），否则会出现难以复现的错误命中。
- 缓存的生命周期挂在一次 pipeline 运行（或 AnalysisManager）上，不做跨文档全局缓存，避免破坏确定性论证。
- 节点标签尺寸在 Graphviz 引擎侧已经统一走 `common/shape/text.rs`（这一项是共享的，不要重做）；例外是 `tala.rs:4154` 自测标签尺寸。

### 验证

```bash
cargo test -q -p graphviz-rs --features text-plantuml,text-mermaid,text-d2,text-textusm
python3 tools/conformance/run.py
```

---

## 12. A-11 渲染统一

**涉及任务**：T-110 ~ T-113

### 步骤

1. **T-113 全路径经 IR 的验证**（随纵向切片即可做）：为每个输出格式（canon/dot/plain/json/xdot/fig/pic/pov/tk/cmap/imap/svgz）与每个 CLI 工具（ccomps/edgepaint/gvmap/gvgen）加一条断言测试：其读写的数据后端是 IR storage（`Graph` 的 façade），不存在另一份图副本。plain 渲染器的逐元素结构（480/544 字节）改为借用视图。
2. **T-110**：`rich::from_graph_post_dot` 清理对属性字符串的重复解析；`NodeRt`/`EdgeRt`（1128/1184 字节）瘦身为借用视图。
3. **T-111**：DrawIR 渲染器（`crates/drawing-ir/src/svg.rs`）与 rich 共用发射层：数值打印（`print_double_into`）、XML 转义、渐变 defs、text-anchor。目标是 parity profile 下 `SvgRenderBackend::DrawIr` 与 `RichParity` 字节一致——现在两者在 XML 序言、页面 y 翻转、文本锚点上故意不同（`ir_pipeline.rs:36-48`）。
4. **T-112**：`render_open_tag` 的 `Vec<(String, String)>` 改为直接写输出缓冲。

### 注意事项

- rich 的 SVG 输出有字节基线，是整个仓库最硬的 gate。T-113 只加断言不改行为；T-110 先做"读 IR 列"（行为不变），每步全量跑 SVG 快照。
- 两个后端统一后，`SvgRenderBackend` 的差异应只剩主题模式（parity vs unified theme），不再是格式差异。

### 验证

```bash
cargo test -q -p graphviz-rs --test svg_c --test svg_snapshots --test self_loop_snapshots --test plain_c --test canon_c
cargo test -q -p drawing-ir --test svg
bash cross-validate/ci.sh
```

---

## 13. A-12 门禁与预算

**涉及任务**：T-120 ~ T-122（T-001/T-002 见 §1）

### 步骤

1. **T-120 IR 开销预算门禁**：
   - "IR 相关时间" = 默认路径上 verify、IR 导出（若被调用）以及一切不存在于直连 rich 路径上的 IR 工作；阈值 ≤ 端到端 5%；
   - 分配：≤ 现状直连 rich 的 1.1x（用 `alloc-stats` feature 或计数分配器）；
   - 二进制：写出 ≤ 20 ms，解码（包装 + 建索引）≤ 10 ms，分配为目录级，体积 ≤ 现有 bitcode 的 1/3，且 corpus 全量可往返（修复现状的解码失败）；
   - 增量：修订不产生对已有 chunk 的改写。
   - "IR 相关时间" = 默认路径上 verify、IR 导出/编码（若被调用）以及一切不存在于直连 rich 路径上的 IR 工作；阈值 ≤ 端到端 5%；
   - 分配：≤ 现状直连 rich 的 1.1x（用 `alloc-stats` feature 或计数分配器）；
   - 二进制：wideflat-m 三个 module 编码、解码各 ≤ 20 ms，分配次数为 chunk 数量级，体积 ≤ 现有 bitcode 的 1/3，且 corpus 全量可往返（修复现状的解码失败）。
2. **T-121**：wasm 体积预算回归 2,300,000 B。当前预算被放宽到 3.5 MB（`perf-baseline.json`），基线 2,606,824 B。纵向切片完成后先重测；若体积回落到预算内，收紧预算并更新 `feature-matrix.sh` 与 README。
3. **T-122**：`perf-clusters-l`（1566 ms / 3025 边 ≈ 0.52 ms/边）单位边成本约为 `layered-l`（908 ms / 5907 边 ≈ 0.15 ms/边）的 3x。用 `docs/PERF-TOOLBOX.md` 的 flamegraph 流程定位簇相关的超线性路径；修复或登记为已知。

### 注意事项

- 门禁只增不删：现有的 `perf-baseline.sh`（perf-lint + wasm + 类型大小）、`layout-oracle`、`ir-schema`、`parser-generation`、`feature-matrix` 全部保留。
- `tools/rust-perf-lint` 是子模块，不得修改（GOAL.md 约束）。

### 验证

```bash
bash judge/gates/cpu-perf.sh
bash judge/gates/perf-baseline.sh
bash judge/gates/feature-matrix.sh
```

---

## 14. A-13 像素 parity profile 落地

**涉及任务**：T-130 ~ T-133

### 步骤

1. **T-130 D2**：布局（dagre/TALA 经共享 phase 库）、主题、形状、字体度量（`TextMetrics` d2 后端）、SVG 发射语义进入共享 lowering。验收 = `tools/conformance/run.py --dialect d2` 的 306 对参考 SVG。
2. **T-131 Mermaid**：dagre 几何 + 标签度量 + 主题；78 对官方参考 + 全量渲染有效性。
3. **T-132 PlantUML**：等价布局 + Creole + 字体度量；274 对参考 SVG。
4. **T-133**：conformance 像素一致率 ratchet 进 CI（只升不降）。

### 注意事项

- **禁止 adhoc**（GOAL.md 追加目标）：不做逐夹具特判、不硬编码期望尺寸、不在运行时读参考 SVG。
- 参考实现的迭代顺序、平局打破、数值格式（有效位数、取整）都会影响像素；每个 profile 的差异只能体现在参数集与 `TextMetrics` 后端，不能在共享 lowering 里写 `if frontend == …`。
- 每提升一个图型的像素一致率就提交一次，并在 `docs/CONFORMANCE.md` 记录数字；不要积累到"全部做完"。

### 验证

```bash
python3 tools/conformance/run.py
python3 tools/conformance/run.py --dialect d2
```

---

## 15. A-14 数据并行

**涉及任务**：T-140 ~ T-143

### 原则（GOAL.md D-05，已决策）

- 不引入 `rayon` 等数据并行依赖，只用 `std::thread::scope`。
- 只在结果逐位不变的地方并行：并行与串行、与线程数无关地输出相同字节。
- feature `datapar` 门控；wasm 与未开 feature 时是同一条顺序代码。

### 三类阶段

| 类别 | 例子 | 处理 |
|---|---|---|
| ① 逐项独立 | 标签度量、非 ortho 样条路由、按连通分量布局、SVG 发射、IR 校验与 chunk 编码、delta 计算 | 可并行，结果逐位不变 |
| ② 带浮点归约 | 力导向的受力求和、stress majorization 的矩阵运算 | 并行会改变求和顺序，字节 gate 会挂；保持串行，除非能证明与串行同序 |
| ③ 固有串行 | 网络单纯形、交叉最小化的层间扫描、VPSC、bin packing、ortho 迷宫路由（边与边互相避让） | 不并行 |

### 步骤

1. **T-140 框架**：`par_map_exact(items, f) -> Vec<结果>`。固定分块（分块只由元素数决定，不由线程数决定），每项写自己的槽位，没有跨项归约。`f` 必须是纯函数且可重入。先在 IR 校验上试用（最简单、最容易验证逐字节相同）。
2. **T-141 审计**：给每个阶段 / phase 标类别；列出并行路径会经过的 `thread_local!` 与全局可变状态并清除。现有分布：common 6 个文件（`epsf.rs`、`mod.rs`、`rng.rs`、`shape/html.rs`、`shape/mod.rs`、`spline.rs`）、layout 10 个、rich 2 个（`color.rs`、`mod.rs`）、`ir_pipeline.rs` 1 个。
3. **T-142 首批并行点**：按"收益确定、风险最低"排序——标签度量（T-100 之后）、非 ortho 样条路由、按连通分量布局、SVG 发射（按元素产出片段、按序拼接）、chunk 编码。
4. **T-143 gate**：同一输入在 1 / 2 / 4 线程下的输出逐字节相同；进 `judge/gates/` 与 CI。

### 注意事项

- **现状是单线程**：全仓没有并行代码。rich 在 `Job::render` 开头通过 thread_local 设置设备颜色与边距（`gvc.rs:725-728` 调 `rich::color::set_device_colors` 等），工作线程看不到这些设置——并行渲染前必须改成显式参数。
- layout 目录的 11 个 thread_local 文件里，跨引擎传参的那一类先按 T-054 清掉；模拟 C 全局状态的 memo / 静音开关要确认是纯缓存，否则不能进并行路径。
- 力导向的更新方式要逐引擎确认：如果所有节点都基于上一轮坐标更新（同步更新），每个节点的计算互相独立，属于第 ① 类；如果用到了本轮已经更新过的邻居坐标（异步更新），属于第 ③ 类。
- 增量路径本身已经减少了工作量；并行优先用在批量与首次修订的大图上。
- 收益用 `cpu-perf` 基准在 ≥4 核上实测，单文件与 TOTAL 都报告；没有可测加速的并行点不合并。

### 验证

```bash
bash judge/gates/parallel-parity.sh          # T-143 新增：1 / 2 / 4 线程逐字节比对
bash judge/gates/cpu-perf.sh
cargo test -q -p graphviz-rs --features datapar
```

---
## 16. 验证命令总表

每个波次结束、以及每次合并 worktree 分支之后，由 lead 跑一遍全量：

```bash
cargo fmt --all -- --check
cargo test -q -p drawing-ir
cargo test -q -p graphviz-rs                                             # 默认 full 基线
cargo test -q -p graphviz-rs --features <全部 opt-in layout + text features>
cargo clippy -q -p graphviz-rs --all-targets -- -D warnings
cargo clippy -q -p graphviz-rs --features <全部 opt-in> --all-targets -- -D warnings
cargo clippy -q -p drawing-ir -p drawing-ir-tblgen --all-targets -- -D warnings
bash judge/gates/ir-schema.sh
bash judge/gates/parser-generation.sh
bash judge/gates/feature-matrix.sh
bash judge/gates/layout-oracle.sh
bash judge/gates/perf-baseline.sh
bash judge/gates/cpu-perf.sh                                              # T-001 新增
bash judge/gates/parallel-parity.sh                                         # T-143 新增（开 datapar 时）
bash cross-validate/ci.sh                                                 # 有 C 参考构建时
python3 tools/conformance/run.py                                          # 解析 + 像素
```

并检查最新提交的 GitHub Actions `ci.yml` 状态。

波次完成时同步文档：`GOAL.md` 的里程碑、`ARCH-TODO.md`/`TODO.md` 的勾选与指标、`docs/ARCHITECTURE-IR.md`、`docs/DRAWING-IR-TABLEGEN.md`、`docs/IR-COVERAGE.md`、`docs/LAYOUT-ALGORITHM-INDEX.md`、`docs/CONFORMANCE.md`、`perf-baseline.json`、schema hash。
