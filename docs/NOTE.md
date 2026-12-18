 找到的本地项目

  - ~/src.diagram-port：统一 Markdown 绘图工作区
    - docs/ARCHITECTURE.md：DiagramEngine（parse/layout/render_svg）、共享 crate 划分、fence 路由、parity vs 统一主题、wasm 分包。
    - layout-core/：已有的零依赖布局公共 IR v1：
        - LayoutGraph/LayoutNode/LayoutEdge/LayoutEdgeLabel/EngineOptions
      - LayoutResult/PlacedNode/PlacedEdge/Point
      - LayoutEngine trait（id/version/capabilities/layout）
      - Feature 能力协商、LayoutError、PostPassChain
      - contract::run_full_suite 契约测试（有限性/确定性/非法输入/能力诚实/无 panic）
    - 引擎集合：mermaid（mermaid-rs-renderer / pele / ondine / mermaid-little）、plantuml-rs、d2-rs、graphviz-anywhere、supramark 等。
    - 相关设计：~/src.note/cardnote/docs/superpowers/specs/2026-09-27-crates-layout-core-v1-design.md。
  - Penrose / PaperDraw（新增参考范围）
    - `~/src.svg/penrose`：github.com/penrose/penrose @ `d46d92b7b`；Domain/Substance/Style 三段文本 DSL + 优化器/渲染器；Drawing IR `penrose.*` dialect。
    - `~/src.svg/PaperDraw`：git@github.com:xzx34/PaperDraw.git @ `5de7daa`；研究论文 Figure/Table 规划-绘制-校订-安装 agent harness；Drawing IR `paperdraw.*` dialect。
    - 通用 text2ir 契约（`crates/drawing-ir/src/frontend.rs`）与接入路线见 `docs/TEXT2IR.md`。
    - LLVM/MLIR：TableGen→IR/verifier/codegen 与声明式语法参考；自有 `dendro-peg`（`~/src.db/dendro-db/dendro-peg` @ `494a8bb`，github.com/dendrodb/dendro-peg）可直接复用其 grammar/codegen/runtime 做 PEG parser 自动生成（G-T2I-13）。
  - PPT 参考
    - ~/src.note/ppt-master-planning-ir-spec.md：design-spec/v1 / spec-lock/v1 规划 IR、五类绑定语义、冻结 roster、Canvas/Typography/Theme/Content Outline/Speaker Notes 字段。
    - ~/src.note/ppt-master-svg-analysis.md：SVG 唯一页面真相、semantic metadata、svg→pptx 三级流水线、契约网。
    -
  ~/src.note/ppt-master/skills/ppt-master/：references/semantic-svg.md、references/shared-standards-core.md、references/canvas-formats.md、references/svg-effects.md、scripts/docs/svg-contract.md、docs/powerpoint-svg-mapping.md（从
   ~/src.note/ppt-master/docs/ 读取）等。

  已合并进 docs/ARCHITECTURE-IR.md 的要点

  1. 四层 IR 分工
    - PlanIR：可选，仅 PPT/演示规划层（design-spec/spec-lock、绑定语义、锚点、页面职责），不写几何。
    - DiagramIR / GraphIR：前端 parse/normalize 的语义绘图 IR，兼容 Markdown fence（mermaid/plantuml/d2/dot）及 Graphviz cgraph 的字节兼容细节。
    - LayoutIR：复用并扩展 layout-core v1，不另造平行布局接口；保留 LayoutGraph/LayoutResult/LayoutEngine/Contract/PostPass，增量补 Bezier 样条、箭头端点、cluster/root label、xlabel、页面变换、能力协商等。
    - DrawIR / SceneIR：render 唯一输入，包括多页/画布/元素树、文本 line/run/frame、shape/path/paint/image/gradient/metadata。
  2. render 后端契约
    - RenderBackend trait + 能力/保真度声明：NativeStable / NativeNormalized / Approximate / BakeRequired / SidecarPackage / DirectPreservation / Unsupported。
    - 未列能力 fail-closed，不静默跳过/降级；输出 trace；保留 parity 模式与统一主题模式两档。
  3. PPT / DrawingML 专项约束
    - 单位契约：1 SVG px = 9,525 EMU、1 pt = 12,700 EMU，Decimal + ROUND_HALF_UP 集中换算。
    - DrawingML 文本 run 模型：tspan x/y/dy 升格为独立文本/行 frame，text_flow preserve|reflow|split。
    - 语义元数据（类似 data-pptx-*）与视觉分离；<use>/group 展开不复制宿主语义元数据。
    - native chart/table/formula 走显式 opt-in + sidecar；fallback 带可见子树 canonical sha256 新鲜度校验。
    - Master/Layout/placeholder/notes/hyperlinks/媒体/动画属于 package 层，不从页面外观推断结构。
    - PPTX→SVG/IR 是语义投影（不保证恢复原始 <defs>/<use>），精确编辑保留 direct-PPTX 路径。
  4. 与 Phase 1 / wasm 的衔接
    - 当前 feature 拆分（core / layout-* / render-extra / tools，dot 已独立为 layout-dot）是编译期边界；Phase 2 再抽 DiagramIR/LayoutIR/DrawIR 适配层，并让 wasm 侧模块按 parse -> engine(geometry) -> render 的 IR envelope 通信。
    - 其他 text2graph 前端统一产出 DiagramIR；PPT DrawingML 作为 render 后端消费 DrawIR/SceneIR。

  当前只是文档对齐，尚未开始把现有 Graph + Layout 代码迁移到这些 IR（Phase 2）。

