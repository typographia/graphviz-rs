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
    dialects.td       # plan / diagram / layout / draw / pptx / sysml / opm / penrose / paperdraw / pipeline / layer
    types.td          # 95 个 named types（含匿名约束）
    attrs.td          # primitive + structured drawing/PPT attributes
    plan.td           # PlanIR ops（deck/slide/theme/resource/binding）
    diagram.td        # DiagramIR/GraphIR（document/page/node/edge/cluster/text/chart/table/formula/board/ui/extension）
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

当前生成规模：**98 ops / 95 named types / 122 named attrs**，schema hash
`0xf24d04c0`（改写 `.td` 后 hash 与生成物都会更新）。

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

所有 op 的 operand/result/region/attr 约束通过生成的
`schema_gen::OpInfo` 供 verifier 校验；未知 op/非法类型/缺必需属性/
未知属性（除非 `discardable.*`）/region 数量不符均报错。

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
    transform/shape/path/image/metadata（`data-pptx-*` 渲染中立）；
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

- 字符串/数值/类型/数组/dict attr 确定格式；dict 按 key 排序；
- 浮点 IEEE bit 语义由 verifier 拒绝非有限值，打印采用 round-trip 最短表示；
- `semantic_hash` 基于 canonical 文本 FNV-1a，不含 source span（span 仅
  存在于内存/二进制，不参与结构等价）。

### 5.2 二进制（`bitcode.rs`）

借鉴 LLVM bitstream 与 dendro `dendro.bc` 的容器原则（**不是 LLVM IR**）：

- magic：`DR C0 DE`（`0x44 0x52 0xC0 0xDE`），`FORMAT_VERSION = 1`，
  `VersionPolicy { current, min_read }` fail-closed 版本检查；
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
