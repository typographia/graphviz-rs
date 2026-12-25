# Drawing IR：TableGen 方言定义与 LLVM 风格序列化

> 状态：Phase 2 IR 基础设施已落地（2026-12-17）。参考
> `~/src.db/dendro-db/dendro-ir` 的 TableGen/llvm-tblgen 生成机制与
> LLVM-bitstream 序列化思路；IR 本体定义在 `crates/drawing-ir/`，
> 生成器在 `tools/ir-tblgen/`。

## 1. 为什么用真正的 TableGen + LLVM 生态思路

- **定义生成，运行时手写**：`Module/Operation/Region/Type/Attr` 运行时是
  纯 Rust 手写（零外部依赖）；op/type/attr/verifier schema 从
  `crates/drawing-ir/defs/ir.td` 由真正的 `llvm-tblgen --dump-json`
  生成到 `crates/drawing-ir/src/schema_gen.rs`。
- 生成物提交仓库，普通 `cargo build/test` **不依赖 LLVM**；只有修改
  `.td` 或生成器时才需要 `llvm-tblgen`（当前验证版本 LLVM 21.1.8）。
- 使用 TableGen 的 class/继承/`let`/`dag`/匿名 record（`Variadic`、
  `AnyOf`、`ListAttr`、`OptionalAttr`、`DefaultValuedAttr`），后续可扩展
  `multiclass`/`foreach` 与 typed view/parser/printer 代码生成。
- 方言化 IR 让 **lowering / 转写** 成为显式 pass：同一套 `Module` 上
  按 dialect op 逐步 `diagram.* -> layout.* -> draw.* -> pptx.*`（PlanIR
  可选独立层），wasm/原生插件之间通过 schema 版本 + 文本/bitcode envelope
  通信，不依赖 Rust ABI。

## 2. 目录与再生成

```text
crates/drawing-ir/
  defs/
    ir.td             # 入口（include 所有定义）
    base.td           # ODS-like 基类：Op/Dialect/Type/Attr/Variadic/Optional/AnyOf/ListAttr...
                       #   + StructAttr（键 schema）/EnumAttr（枚举）
    types.td          # 值类型 + TypeGroup（按语义家族命名的类型组，端口引用组而非逐个枚举）
    dialects.td       # plan / d2 / mermaid / plantuml / textusm / diagram / layout / draw / pptx / sysml / opm / penrose / paperdraw / pipeline / layer
    attrs.td          # primitive + structured drawing/PPT attributes
                       #   + 共享参数片段 Fragment（arg_id/arg_provenance/arg_parent_id/…，op 用 !con 组合）
    plan.td           # PlanIR ops（deck/slide/theme/resource/binding）
    diagram.td        # DiagramIR/GraphIR（document/page/node/edge/cluster/text/chart/table/formula/board/ui）
    dialect_features.td # 方言专属 feature op（d2.*/mermaid.*/plantuml.*/textusm.*，同 module + SSA operand 引用）
    layout.td         # LayoutIR（graph/node/edge/cluster/page/diagnostic）
    draw.td           # DrawIR/SceneIR（scene/page/group/shape/path/text/image/connector/table/chart/formula/media/metadata；全部图元统一 `layer` 归属）
    pptx.td           # PPTX/DrawingML package（deck/slide/master/layout/placeholder/native_object/notes/motion/hyperlink/transition/media/theme）
    sysml.td          # SysML v2/KerML modeling
    opm.td            # OPM（thing/state/link/opd/opl）
    penrose.td        # Penrose（domain/substance/style/program/shape/label/render）
    paperdraw.td      # PaperDraw（plan/figure/table/artist/proofread/install/reference/preference/latex_source）
    pipeline.td       # 统一绘图流水线（document/stage/artifact/normalize/lower/layout/layerize/materialize/render/package）
    layer.td          # 图层管理 IR（stack/group/item/ref/order：visibility/compositing/inheritance/z）
  src/
    schema_gen.rs     # 生成器产物（提交）
    model.rs          # Module/Operation/Region/Type/Attr/Span（零依赖）
    verify.rs         # schema/结构 verifier
    text.rs           # MLIR generic 风格 canonical 文本 parser/printer
    bitcode.rs        # LLVM-bitstream 风格二进制容器 encoder/decoder
    lib.rs
  tests/roundtrip.rs  # schema / 文本 roundtrip / bitcode roundtrip / verifier / 分层示例
  tests/coverage.rs   # 各前端语义内容可编码性（含统一 pipeline/layer 链）

tools/ir-tblgen/
  src/main.rs         # 调 llvm-tblgen --dump-json -> 解析记录 -> 生成 Rust schema
```

再生成（需要 llvm-tblgen 在 PATH 或 `LLVM_TBLGEN=/path`）：

```bash
cargo run -p drawing-ir-tblgen -- \
  --td crates/drawing-ir/defs/ir.td \
  --out crates/drawing-ir/src/schema_gen.rs

# CI/本地漂移门禁（生成物字节比较）
cargo run -p drawing-ir-tblgen -- --td crates/drawing-ir/defs/ir.td \
  --out crates/drawing-ir/src/schema_gen.rs --check
```

当前生成规模：**112 ops / 109 named types / 186 named attrs**，schema hash
`0x6bb75063`（改写 `.td` 后 hash 与生成物都会更新）。

## 3. 方言与 lowering 契约

| dialect | 语义 | 不变量 | 下游 |
|---|---|---|---|
| `plan` | PPT/演示规划 IR（design_spec/spec_lock 投影、绑定类型、锚点、资源、页面职责） | 不写坐标/几何；五类绑定语义与冻结 roster | 可选输入给执行/布局 |
| `diagram` | 统一语义绘图 IR（DOT/Mermaid/PlantUML/D2/DrawingML 导入的前端产物） | 只含图/绘图语义与约束，不含最终坐标 | engine 只消费此层 |
| `layout` | 引擎几何输出（节点坐标/shape、Bezier 样条、cluster bbox、标签锚点、页面/画布） | 只回传几何，不依赖 render；能力协商与诊断 | render 接收 `draw` 前由 lowering 转成绘制图元 |
| `draw` | 后端中立绘制 IR / SceneIR（text line/run/frame、shape/path/paint/transform/image/connector、metadata） | 只接收 laid-out IR；semantic metadata 与视觉分离；text_flow 显式 | SVG/DrawingML/fig/pic/pov 等后端 |
| `pptx` | DrawingML/PPTX package 语义（master/layout/placeholder、native chart/table/formula sidecar、fallback hash、notes/motion） | package 结构声明而非外观推断；未映射能力 fail-closed | DrawingML backend / PPTX package writer |
| `pipeline` | 统一绘图流水线（frontend-agnostic lowering contract）：`document`（前端声明）→ `normalize`（规范化为 DiagramIR）→ `lower`（dialect 转写）→ `layout`（引擎几何）→ `layerize`（图层划分）→ `materialize`（SceneIR 组装）→ `render` → `package`；另有 `stage`/`artifact` 表达阶段与产物 | 只钉住阶段边界、产物类型与确定性选项；不绕过/复制任何具体 dialect 的语义；全链 deterministic 选项显式 | 所有前端与后端的统一编排层 |
| `layer` | 图层管理 IR（stack/group/item/ref/order）：可见性、锁定、blend/compositing、transform/clip/style 继承、z-order、共享图层引用 | 与 DrawIR 图元正交：图层引用图元（operand）而不拥有绘制语义；继承/混合规则显式声明 | render 后端与编辑器的图层操作 |

示例 lowering 链（见 `tests/roundtrip.rs` 的 `demo_document`）：

```
pipeline.document（声明前端：dot/mermaid/plantuml/d2/penrose/paperdraw/...）
  --(pipeline.normalize)--> pipeline.artifact（承载 DiagramIR）
  --(pipeline.lower)-->     pipeline.artifact（dialect 转写）
  --(pipeline.layout)-->    pipeline.artifact（LayoutIR 几何）
  --(pipeline.layerize)-->  pipeline.layer_stack（LayerIR）
  --(pipeline.materialize)--> draw.scene（组装图层 + 图元）
  --(pipeline.render)-->    pipeline.artifact（SVG/DOT/... 字节）
  --(pipeline.package)-->   pipeline.artifact（pptx 等包）
```

层内 lowering 仍按 dialect 显式转写：

```
diagram.node/diagram.edge
  --(engine layout)--> layout.node/layout.edge（只带几何 attrs/Bezier）
  --(draw lowering)--> draw.shape/draw.text/...（仅绘制图元 + metadata）
  --(layer lowering)--> layer.stack/group/item（图层归属/可见性/混合）
  --(pptx lowering)--> pptx.slide/pptx.native_object/...（package 层）
```

所有 op 的 operand/result/region/attr 约束通过生成的 `schema_gen::OpInfo` 供
verifier 校验。verifier 是 fail-closed 的：

- **按位置的端口约束**：第 i 个实际类型必须满足第 i 个 schema 端口，而不是
  落在所有端口的并集里；
- **SSA 顺序与作用域**：定义必须先于使用；值只在所在 block 及其嵌套 region
  可见，region 内的定义不会外泄；SSA id 全模块唯一；
- **属性**：未知 op、缺必需属性、未知属性（除非 `discardable.*`）、region 数量、
  非有限浮点（递归到数组/字典内部）均报错；
- **键 schema**：`StructAttr` 声明了键的结构化属性必须是字典，只允许声明的键，
  必需键必须存在，键值种类必须匹配（键也可用 `EnumAttr` 命名，如
  `fidelity.level`、`spline.kind`）；`open = 1` 的结构体允许额外键，但已声明的
  键仍然校验种类；
- **枚举**：封闭的 `EnumAttr` 拒绝未声明的值，开放枚举只记录已知值；
- **布局算法注册表**：`layout.graph.engine` 和 `pipeline.layout.engine` 是 `AlgorithmAttr`，只接受 `defs/algorithms.td` 里登记过的算法名（枚举值由生成器从注册表填出，别名只在工具查询时解析，不是 IR 值）；选项按被引用算法的参数表校验：已声明的参数检查类型，未声明的参数对封闭算法报错、对开放算法（graphviz/ELK/dagre 这类属性繁多但语义开放的引擎）放行；
- **三态形状**：每个命名属性恰好是 `Opaque`（普通 `Attr`，只校验基础种类）、
  `Enum` 或 `Struct` 之一。`EnumAttr`/`StructAttr` 即使没有声明任何值/键也是
  严格的，不会退回宽松字典；
- **op 级 verifier**：声明了 `hasVerifier` 的 op（当前 27 个携带 id 引用的 op）
  会运行额外检查：id 引用不能指向 op 自身；`diagram.edge` 的 operand 与
  `source_id`/`target_id` 两套表示必须指向同一元素。
- **chunk-backed verifier**：`ir-tblgen` 除 owned `verify_op_N` 外还生成直接
  读取 `StorageModule`/`ContainerView` 扁平 attr 记录的 `verify_chunk_op_N`
  与 `verify_chunk_attr_*`；属性键分发使用生成闭集 `AttrKeyId` 数值 match
  （`ChunkView` 持有 raw payload 切片并用无分配 direct-mapped cache 缓存
  `SymbolId -> AttrKeyId`，仅错误/未知键路径解析 key 名），不透明 list/dict
  的有限性检查走单遍迭代扫描，热路径无分配且无 `format!`；dense 数组快速
  有限性检查与 metadata blob/struct 校验融合。`verify_storage_at_boundary`
  与 `verify_container_at_boundary`（以及 `StorageModule`/`ContainerView`/
  `Session` 上的 `verify_at_boundary`/`verify_with_scratch` 方法）复用调用方
  owned `VerifyScratch`（warm 后 0 alloc）；边界入口通过互斥隔离的 scratch
  pool（最多缓存 4 份，调用期独占、嵌套/并发隔离）做到稳态 0 alloc。容器
  解析期预校验符号 UTF-8 并暴露零拷贝切片；`bitcode::encode`/`decode` 与
  `ir-opt` 容器解码在边界走 chunk verifier（解码在 `to_model` 前 fail-closed），
  patch 修订回退解码校验并保持错误 parity；`tests/verify_chunks.rs` 固定
  owned/storage/container/Session/bitcode 逐错 parity 与多线程 scratch 隔离。
  wideflat-m `verify_cost`：layout storage boundary/warm 7.83/8.12 ms、
  container 8.20/8.41 ms，全部 0 alloc/0 B/0 realloc；owned layout 仍
  33.48 ms（`BTreeMap<String, Attr>` 表示下限，非生成 verifier 成本）。
- **verified-module 路径**：`VerifiedModule<'a>` 只能由边界校验构造
  （`verify`/`verify_ref` owned 路径，或 `from_storage`/`from_container` 及
  warm-scratch 变体直接走 chunk verifier 后再解码，不在 owned 属性树上重复
  校验；`VerifiedModuleError` 区分验证错误与解码错误以保持原有错误文本）。
  `FrontendRegistry::parse_verified`/`TextFrontend::parse_verified` 让内置
  前端单次边界校验并把 token 沿 lowering/materializer/renderer 传递；
  `drawing_ir::{svg, layout_engine, layout_bridge}` 提供 verified/storage/
  container 入口，`bitcode::decode`/`ir-opt` 解码使用 `from_container`。
  `tests/verified_path.rs` 固定 owned/storage/container/token 输出与逐错 parity。
  默认 owned 生产者仍需 T-014/T-003 chunk 直写与按行 façade 才能避免 owned
  `BTreeMap` 遍历下限；当前策略是单次边界校验并禁止阶段间重复校验（D2
  legacy render 与 DOT DrawIR render 的重复 verify 已删除；默认 DOT SVG
  保持 chunk-only 路径）。`SymbolTable` 使用连续 arena + ends（wire 不变），
  降低 `StorageModule::from_model`/Session 的符号分配；wideflat-m
  `storage_build` 约 115–159 ms，仍远高于 chunk verifier 成本，不能把
  owned→StorageModule 转换当作校验捷径。

### 3.1 公共部分如何抽取

| 重复模式 | 抽取方式 |
|---|---|
| 每个 op 重复书写 `id`/`provenance`/`metadata`/`z`/`layer` 等属性 | `attrs.td` 的 `Fragment<dag>`（`arg_id`、`arg_provenance`、`arg_parent_id` …），op 用 `!con(arg_id.args, (ins …), arg_provenance.args)` 组合（88 个 op、242 处引用） |
| 端口逐个枚举类型成员 | `types.td` 的 `TypeGroup`：`DiagramContentTypes`、`LayoutContentTypes`、`DrawContentTypes`、`LayerContentTypes` 等；pipeline 每个阶段的 source 是一个类型组，不再有七份各自漂移的手写列表 |
| 结构化属性只有名字 | `StructAttr` 键 schema，由生成器输出 `KeyInfo` 并被 verifier 执行；字段集由 IR 规范固定的记录用封闭结构体（43 个），字段会随前端扩展的用开放结构体（36 个，已知键仍有类型） |
| 字符串充当枚举 | `EnumAttr`（封闭或开放）：共享词汇（`direction`、`visibility`、`spline_kind`、`text_kind`…）与逐 op 的 `*kind`（`diagram.document.kind`、`opm.thing.kind`、`sysml.view.view_kind`…）都在各自 dialect 的 `.td` 里命名；词汇由标准固定的封闭，由前端扩展的开放 |
| 引擎名和参数散落各处 | `Algorithm` 注册表（`defs/algorithms.td`）+ `AlgorithmRefAttr`：一条记录写清类别、别名、参数表（名/类型/默认值）、需要和提供的能力、由哪个 graphviz-rs feature 实现；IR 枚举值、verifier 参数校验和 `schema_gen::algorithm()` 都从它生成 |
| 容器层级用 operand 回边 | 统一为 `*_id` 弱引用片段（`arg_page_id`/`arg_parent_id`/`arg_owner_id`/`arg_document_id`） |

## 4. 统一 IR 与既有项目对齐

- **graphviz-rs core/engine/render**：`core` parse -> `diagram` ops；
  layout feature -> `layout` ops（几何）；render feature -> `draw`/`pptx`
  ops -> 目标字节；`drawing-ir` crate 作为 Phase 2 公共 IR 依赖（编译期
  feature 继续控制 wasm 体积）。
- **`~/src.diagram-port/layout-core`**：`layout` 方言的字段与
  `LayoutGraph/LayoutResult/EngineOptions/LayoutEngine` 保持一一映射；
  现有 `layout-core` v1 继续作为布局引擎 API 适配层，新增 Bezier 样条、
  cluster/label、页面变换、能力/诊断等字段在 lowering 层补齐。
- **`~/src.diagram-port` Markdown 绘图**：mermaid/plantuml/d2/dot 前端统一
  产出 `diagram` ops；共享 theme tokens 与 parity 模式保留在渲染/主题层。
- **`~/src.note/ppt-master`**：
  - `plan` 方言字段对齐 design-spec/spec-lock：五类绑定、relationships、
    canvas/theme/typography、image resources、page role/notes/motion；
  - `draw` 方言对齐 canonical SVG 语义：text line/run/frame（tspan 升格）、
    transform/shape/path/image/metadata（`metadata.pptx` 嵌套 dict 承载 PPTX 提示）；
  - `pptx` 方言承载 DrawingML/package 契约：`NativeStable/NativeNormalized/
    Approximate/BakeRequired/SidecarPackage/DirectPreservation/Unsupported`
    保真度、native object sidecar opt-in、fallback canonical sha256 新鲜度、
    flat/structured/baseline/preserve structure mode。

## 5. 序列化：MLIR 风格文本 + LLVM-bitstream 风格二进制

### 5.1 Canonical 文本（`text.rs`）

MLIR generic form 风格，唯一 canonical、可 round-trip：

```text
// drawing-ir 0.1
module {
  %0 = "diagram.node"() {id = "a"} : () -> !diagram.node
  %1 = "layout.node"(%0) {height = 36.0 : f64, id = "a", width = 54.0 : f64, x = 10.0 : f64, y = 20.0 : f64} : (!diagram.node) -> !layout.node
}
```

- 字符串/数值/类型/数组/dict/bytes attr 确定格式；dict 按 key 排序；
- `Attr::Bytes` 原样承载非 UTF-8 字节（DOT 标签/ID 在 Graphviz 中是任意字节），
  文本形式为 `bytes"<小写十六进制>"`，与 `Str` 永不相等；字符串字面量必须是合法 UTF-8；
- 浮点 IEEE bit 语义由 verifier 拒绝非有限值，打印采用 round-trip 最短表示；
- `semantic_hash` 基于 canonical 文本 FNV-1a，不含 source span（span 仅
  存在于内存/二进制，不参与结构等价）。

### 5.2 二进制（`bitcode.rs`）

借鉴 LLVM bitstream 与 dendro `dendro.bc` 的容器原则（**不是 LLVM IR**）：

- magic：`DR C0 DE`（`0x44 0x52 0xC0 0xDE`），`FORMAT_VERSION = 2`（v2 增加
  `bytes` 属性 tag 9；`VersionPolicy { current: 2, min_read: 1 }`，v1 数据仍可读），
  未知版本 fail-closed；
- root block id 8；LLVM 风格 `ENTER_SUBBLOCK` / `END_BLOCK` /
  `UNABBREV_RECORD` 编码，VBR6 操作数，32-bit 对齐，block 长度回填；
- 确定性记录流：
  - `HEADER`（format version / schema version / schema source hash）
  - `OP_BEGIN`（op 名、operand ids/types、result ids/types、attrs/regions/span）
  - `ATTR`（key + recursive tagged attr：Unit/Bool/Int/Float/Str/Type/Array/Dict）
  - `REGION_BEGIN/REGION_END`、嵌套 op、`OP_END`
- 解码对坏 magic、未知/不支持版本、未知 record/attr tag、截断/尾随操作数、
  未知 op 等均返回 `Err`（fail-closed）；编码前强制 `verify_module`。
- v1 只写 unabbreviated records；abbreviation table 是后续兼容扩展位。
- 将来 wasm 插件/跨语言宿主可直接交换 bitcode（或 canonical 文本）而
  不暴露 Rust ABI；C ABI 侧只搬运字节 envelope。

覆盖全部估算/验证见 docs/IR-COVERAGE.md；Penrose 与 PaperDraw 已纳入支持范围。

## 6. 后续工作

1. lower pass 生成器/框架：在 `Module` 上实现 dialect lowering 规则
   （`diagram -> layout -> draw -> pptx`），按 pattern 注册/重写；
2. 更多 typed builder/accessor 从 TableGen 生成（目前先手写 `model.rs`
   通用 arena；schema 已可供 verifier/未来 codegen 使用）；
3. graphviz-rs 的 `Graph`/`layout`/`rich Prim` 与 `diagram/layout/draw`
   ops 的双向适配层；
4. MLIR/LLVM 生态可选互操作：保持 canonical 文本与 LLVM bitstream 风格，
   后续评估 MLIR bytecode 兼容子集或 `melior` 作为可选 bridge；
5. 其他 text2graph 前端与 DrawingML 后端接入上述 dialect schema。

## Generated interned ids (T-020, 2026-12-19)

`drawing-ir-tblgen` now also emits closed `OpKindId`, `AttrKeyId` and
`TypeId` enums plus `OP_KIND_NAMES` / `ATTR_KEY_NAMES` / `TYPE_NAMES`
interning tables.  `Unknown = 0` is reserved; `from_name`/`name` map by the
sorted name table and `as_u16`/`from_u16` provide the wire handle.  The
numeric value is a handle only: deterministic output ordering and hashing must
continue to compare names (GOAL.md I8).  `--check` covers the new output.

## Generated op interfaces (T-024, 2026-12-19)

`base.td` declares `OpInterface` records; an op opts in through the fourth
argument of `Op<Dialect, "mnemonic", [Traits], [Interfaces]>`.  Membership is
declared in `.td` and never inferred from an op-name prefix in Rust.

`drawing-ir-tblgen` emits:

- `OpInterfaceId` / `InterfaceSet` / `INTERFACES` plus `op_interfaces(name)`
  and `has_interface(name, interface)`;
- one marker trait per interface and per-op marker impls
  (`impl ElementOp for OpDiagramNodeOp {}`);
- `ops_with_interface(interface)` lists, sorted by op name;
- a named `OpKind` enum with `from_name`/`name`/`info`/`interfaces` and
  `op_kind(name)`, used by semantics/layout_bridge/verify as the dispatch
  table instead of matching op-name string literals.

Unknown op names return `InterfaceSet::EMPTY` / `None` rather than panicking.
`--check` covers the generated interfaces as well.

## Consumer migration (T-025, 2026-12-20)

Consumers now dispatch on the generated products instead of matching op-name
string literals:

- `svg.rs` classifies roots and dispatches `draw.*` rendering through
  `op_kind` / `OpKind` (`DrawScene`/`DrawPage`/`DrawGroup`/`DrawShape`/...);
  unknown `draw.*` names still take the existing loose/unsupported paths.
- `layout_bridge.rs` reads via `op_kind` and emits `diagram.*` / `layout.*`
  ops using `OpKind::*.name()`; the names are byte-identical to the previous
  literals.
- `pipeline.rs` (drawing-ir) and `graphviz/src/ir_pipeline.rs` recognize and
  construct `diagram.node`, `diagram.cluster`, `layout.*` and `draw.*`
  through `op_kind` / `OpKind::*.name()`; `diagram.extension` was retired by
  T-040 in favor of typed `d2.*`/`mermaid.*`/`plantuml.*`/`textusm.*` ops.
- `verify.rs` and `semantics.rs` already used the schema tables/interfaces
  from T-024.
- `tests/dispatch_consistency.rs` pins name-table/enum/`OPS` agreement,
  interface agreement, representative consumer handling and defensive
  unknown-name behavior (deterministic property sweep, no panic).

Intentionally remaining op-name literals:

- `graphviz/src/frontends/{d2,mermaid,plantuml,textusm,penrose,paperdraw}.rs`
  are producers (and local recognizers) of dialect operations. They construct
  typed dialect ops (`d2.*`, `mermaid.*`, `plantuml.*`, `textusm.source`,
  `penrose.*`, `paperdraw.*`) whose results the verifier checks afterwards;
  the generic `diagram.extension` payload is retired (T-040).
- `text.rs` and `bitcode.rs` still write `op.name` / `ty.name()` verbatim:
  the canonical text and bitcode wire formats are name-based and must not
  change bytes, so there is no name-free dispatch to generate here.
