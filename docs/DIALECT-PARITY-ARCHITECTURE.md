# 方言 parity：从逐像素修补转向场景化布局架构

状态：设计提案（2026-12-27）。适用于 D2 / Mermaid / PlantUML，不改变 Graphviz 原生输出契约。

## 1. 为什么要停止逐像素开发循环

当前实现把“方言兼容”压在两个大入口上：

- `DialectProfile::engine()` 为整个方言选择一个全局 Graphviz 引擎；
- `ir_lowering.rs` 的 `materialize_diagram_draw_verified_with_profile*` 和
  `plantuml_profile.rs` 在同一个 lowering 里按 profile 分支，直接拼节点、边、
  标签、主题和 SVG/viewBox 细节。

结果是每修一个参考差异，就往同一个函数里加一段“这个方言/这个图种”的坐标或样式
补丁。像素差异只是症状，真正的结构问题有三类：

1. **布局语义没有一等表示。** D2 的 dagre + 嵌套 grid、Mermaid 的
   flowchart/sequence/class/ER/state/mindmap/C4、PlantUML 的 activity/sequence/
   class/state/component 是不同约束系统的图族，却被压进一个通用引擎选择。
2. **样式、度量、发射策略混在 materializer 中。** 主题、CSS、skinparam、
   D2 classes、字体回退、数值精度、viewBox 原点相互纠缠，任何一处差异都要
   在 lowering 里做局部判断。
3. **没有能力级验收。** 测试主要按 fixture 像素计数，缺少“图族 / 布局能力 /
   样式能力”的结构断言，因此无法证明一个图族已经移植完整，只能靠逐例试错。

继续按当前方式加条件分支，会让 lowering 变成不可审计的方言补丁仓库，而不是
可复用的布局/渲染架构。左移的做法是先把**语义场景**和**图族布局**分开，再让像素
parity 成为架构正确后的验收指标，而不是开发手段。

## 2. 两个候选形状

### 形状 A：把方言语义塞进通用 `LayoutProblem`

把 grid track、actor/lifeline、activity fork、class compartment、sequence note 等
都编码成 `LayoutProblem` 的约束字段/约束名，由现有引擎解释。

- 优点：只保留一条 layout/render 管线；chunk/增量/校验架构直接复用。
- 缺点：约束词表会膨胀成“方言 DSL 的另一种写法”；引擎必须理解多种图族语义，
  `LayoutProblem` 成为上帝对象；D2 grid 与 Mermaid sequence 的约束几乎没有共同
  语义，仍然会在引擎内部形成大量方言分支。
- 结论：不采用。共享的应是几何与基础设施，不是所有方言的布局语义。

### 形状 B：共享 Scene IR + 图族布局插件（采用）

前端仍然产出 `diagram.*` 语义 IR；新增一层 **DialectScene**（图族语义场景），
每个方言/图族一个 **布局插件**，输出统一的 `PlacedScene`；共享的 DrawIR 发射器
负责把 `PlacedScene` 变成 `draw.*`。布局插件只关心几何，样式解析和文本度量由
独立服务提供，SVG 数值/坐标框架由渲染 profile 决定。

- 优点：每个图族有单一所有者；D2 grid、Mermaid sequence、PlantUML activity
  可以分别按参考算法移植；Graphviz 原生路径和 chunks 不需要跟着改。
- 代价：多一层类型和适配器；用共享 Scene/几何/样式原语避免重复。
- 结论：采用。像素 parity 由“正确的图族布局 + 正确的样式/度量 + 发射策略”
  自然得到，而不是由 fixture 补丁得到。

## 3. 目标边界与所有权

| 层 | 所有者 | 输入 | 输出 | 禁止 |
|---|---|---|---|---|
| Frontend | 各文本前端 | source text | `diagram.*` / dialect ops | 布局坐标、SVG 字符串 |
| Scene builder | `graphviz::dialect::*::scene` | module + profile + options | `DialectScene` | 具体引擎坐标、像素修补 |
| Style resolver | `graphviz::dialect::style` | scene + theme/config/CSS/skinparam | resolved `SceneStyle` | 布局几何 |
| Layout plugin | `graphviz::dialect::*::layout` | `DialectScene` + `LayoutOptions` | `PlacedScene` | 主题硬编码、SVG |
| Draw emitter | shared `drawing_ir` + profile policy | `PlacedScene` | verified `draw.*` | 方言专用几何修补 |
| Conformance | `tools/conformance` | scene/pixel/semantic invariants | capability report | 以 fixture 名分支 |

一个状态只有一个所有者：场景的角色/父子关系归 scene builder；坐标/路径/容器框
归 layout plugin；颜色/字体 token 归 style resolver；数值格式/viewBox 归 renderer
profile；chunk/verify 归 drawing-ir。

## 4. 目标模块与类型草图

新增（名称可调整，但边界保持）：

```text
graphviz/src/dialect/
  mod.rs                 // 入口：module -> scene -> layout -> draw
  scene.rs               // DialectScene / SceneNode / SceneEdge / SceneContainer / SceneLabel
  style.rs               // DialectStyleResolver / SceneStyle / token resolution
  plan.rs                // DiagramFamily / LayoutPlan / capability requirements
  layout/
    mod.rs               // trait DialectLayout; PlacedScene; shared primitives
    grid.rs              // GridTracks, track sizing/placement
    timeline.rs          // actors, lifelines, message slots, notes
    layered.rs           // rank/order/route primitives shared by graph families
  d2/
    scene.rs
    layout/{graph,grid,sequence}.rs
  mermaid/
    scene.rs
    layout/{flowchart,sequence,class,er,state,mindmap,architecture,requirement}.rs
  plantuml/
    scene.rs
    layout/{activity,sequence,class,state,component}.rs
```

核心类型：

```rust
pub enum DiagramFamily {
    Graph, Grid, Sequence, Activity, Class, State, Er, Mindmap,
    Architecture, Requirement, Component, Chart, Table, Text,
}

pub enum SceneRole {
    Container, GridCell, Actor, Action, State, ClassNode, Note, Lane,
    Message, Transition, Dependency, Signal, Label,
}

pub struct SceneNode {
    pub id: String,
    pub role: SceneRole,
    pub parent: Option<u32>,
    pub label: Option<SceneLabel>,
    pub style: SceneStyle,
    pub size: Option<Size>,
    pub ports: Vec<ScenePort>,
}

pub struct SceneEdge {
    pub id: String,
    pub role: SceneRole,          // Message / Transition / Dependency / Signal
    pub source: SceneEndpoint,
    pub target: SceneEndpoint,
    pub label: Option<SceneLabel>,
    pub style: SceneStyle,
    pub route_hint: Option<RouteHint>, // ortho / curved / self-loop / sequence
}

pub struct SceneContainer {
    pub id: String,
    pub role: SceneRole,          // Container / GridCell / Lane / Partition / Cluster
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub tracks: Option<GridTracks>,
    pub label: Option<SceneLabel>,
    pub style: SceneStyle,
}

pub struct DialectScene {
    pub family: DiagramFamily,
    pub nodes: Vec<SceneNode>,
    pub edges: Vec<SceneEdge>,
    pub containers: Vec<SceneContainer>,
    pub labels: Vec<SceneLabel>,
    pub metrics: SceneMetrics, // resolved text/box measurements
}

pub struct PlacedScene {
    pub scene: DialectScene,
    pub nodes: Vec<PlacedNodeBox>,   // shared geometry record
    pub edges: Vec<PlacedRoute>,     // polyline/bezier + label anchors
    pub containers: Vec<PlacedBox>,
    pub canvas: Size,
    pub view_origin: Point,
}

pub trait DialectLayout {
    fn family(&self) -> DiagramFamily;
    fn layout(&self, scene: &DialectScene, opts: &LayoutOptions)
        -> Result<PlacedScene, LayoutError>;
}
```

`DialectScene` 不直接持有 `draw.*` op，也不持有 SVG 字符串。`PlacedScene` 只含
几何；共享 emitter 负责把它变成 DrawIR。这样 sequence 的 note、activity 的
partition、D2 的 grid 都可以在各自插件中实现，但最终走同一套验证/发射。

## 5. 图族布局分工

- **D2 graph**：dagre 工作图 + 容器/子容器 + 端口/自环 + label/index 顺序；
  grid 作为独立子布局（轨道尺寸、gap、显式宽高、label band）。
- **D2 grid**：`GridTracks` 一等输入，负责 track 分配、对象缩放、容器框拟合；
  不再把 grid 属性塞进 cgraph 后靠 dagre 后处理猜测。
- **D2 sequence**：actor 列、lifeline、message slot、note 独立布局，不复用 graph。
- **Mermaid flowchart**：dagre 节点/边 + 子图；**sequence**：actor/message/note/
  activation/fragment；**class/ER/state**：图节点 + compartment/关系符号；
  **mindmap/architecture/requirement**：各自树/边界/需求布局。
- **PlantUML activity**：顺序流、fork/join、partition、decision/merge/loop、
  swimlane；**sequence**：participant/message/note/fragment/activation；
  **class/state/component**：各自 compartment/状态/组件布局。

共享原语只放几何和算法基础设施：`GridTracks`、`ActorTimeline`、`LabelPlacement`、
`BoxFitting`、`RouteClip`、`OrthogonalRoute`。图族插件不能因为“共享”而被迫走
另一种图族的错误语义。

## 6. 样式、度量与发射策略

- `DialectStyleResolver` 统一解析：D2 theme/classes、Mermaid config/CSS、
  PlantUML skinparam/style/creole，输出 `SceneStyle` token（fill/stroke/font/
  line/size/opacity/pattern），布局插件只消费 token。
- 字体度量仍走 `TextMetrics`，但按“字体角色”而不是在 materializer 里临时选表：
  browser sans/serif、D2 Go、PlantUML Java 各自由 profile 声明。
- 数值精度、viewBox 原点、背景发射、marker 定义、markerUnits 等属于
  `SvgRenderPolicy`（按方言 scene metadata），不属于布局插件；PlantUML 4 位、
  D2/Mermaid 6 位、Graphviz 2 位继续由现有精度策略承接。
- 所有硬编码颜色/尺寸必须来自 theme/config/spec 解析结果或共享常量；插件中
  出现 `"#..."`/magic fudge 需要代码审查拒绝。

## 7. 迁移计划（每一步都可回滚）

1. **能力清点**：把当前 fixture 按 `DiagramFamily × capability` 分组，输出
   `target/conformance/capabilities.json`；记录每个能力的布局、样式、发射
   断言，而不是只记录 pixel_ok。
2. **Scene shim**：新增 `DialectScene`/`PlacedScene`/`DialectLayout`，先写适配器
   把现有 `LoweredDiagram` 包装成 Scene；要求所有现有输出字节不变。
3. **Style resolver**：把 `DialectTheme` + D2 theme/classes、Mermaid config、
   PlantUML skinparam 收敛到 resolver；旧 materializer 改为读取 token，字节不变。
4. **首批图族插件**：D2 graph/grid、Mermaid sequence、PlantUML sequence 先迁移；
   每个插件配 scene snapshot + 现有 pixel baseline；旧分支保留到等价测试通过。
5. **其余图族**：D2 sequence、Mermaid flowchart/class/er/state/mindmap/c4、
   PlantUML activity/class/state/component 逐个迁移。
6. **删除旧路径**：`materialize_non_graph` 的方言分支、`plantuml_profile.rs` 中
   直接拼 DrawBuilder 的图族代码删除；lowering 只负责选择 scene builder +
   layout plugin + shared emitter。
7. **门禁升级**：新增 scene/capability gate；pixel ratchet 仍保留，但只作为最终
   验收，不允许通过 fixture 名或硬编码尺寸提分。

每一步的硬约束：现有 Graphviz 字节基线不变；D2/Mermaid/PlantUML parse 不降；
pixel 不降；wasm ≤ 3 MB；chunk/verify/perf 门禁不退化。

## 8. 验收标准

- lowering 中不再出现按方言的节点/边/标签几何分支；只允许选择 scene builder /
  layout plugin / style profile。
- 每个 `DiagramFamily` 有独立 layout 模块、scene 单测和至少一个能力级集成测试。
- 所有主题/字体/颜色/数值策略来自 resolver/profile；插件不直接写死样式。
- 现有 pixel baseline 不回退；新能力由 capability 测试先变绿，再影响 pixel。
- `docs/CONFORMANCE.md` 的“剩余差异”按图族/能力分类，而不是按 fixture 名堆叠。

## 9. 非目标

- 不重写 Graphviz 原生 dot/neato 等布局算法；它们通过现有 `LayoutAlgorithm`
  继续服务 Graphviz profile。
- 不为通过像素测试引入 fixture 名称、参考尺寸或条件常量。
- 不改变 drawing-ir 的 chunk/verify 表示；Scene 是 graphviz 侧 lowering 层。
