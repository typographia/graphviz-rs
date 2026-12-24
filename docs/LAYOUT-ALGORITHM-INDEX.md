# 布局算法 repo 索引与对比

本机上的布局算法仓库，以及它们相对 Graphviz 还缺什么。事实来自各仓库的 README、
类型定义和源码目录（没有运行这些仓库）；Graphviz 一侧以 16.1.3 为准，即
graphviz-rs 移植所对应的参考版本。

## 1. 索引

| 仓库 | 本机路径 | 上游 / 版本 | 语言 | 算法 | 定位 |
|---|---|---|---|---|---|
| graphviz | `~/src.note/cardnote/.refer-src/graphviz` | gitlab graphviz，main 快照 | C | dot、neato、fdp、sfdp、twopi、circo、osage、patchwork、nop | 基准：8 个布局引擎加 nop 参考族 |
| graphviz-rs | `~/src.svg/graphviz-rs` | typographia/graphviz-rs 1.1.0 | Rust | 与 16.1.3 相同的 8 个引擎加 nop | 字节兼容的移植，已包含全部引擎 |
| dagre | `~/src.note/cardnote/.refer-src/dagre` | dagrejs/dagre 3.1.1 | TypeScript | 分层布局（Sugiyama 框架） | 浏览器端的 dot 式布局 |
| dagro | `~/src.note/cardnote/.refer-src/d2-dagro` | d2lang/dagro | Go | dagre 3.1.1 的原生移植 | D2 使用的 dagre 子集 |
| elkjs | `~/src.note/cardnote/.refer-src/elkjs` | kieler/elkjs 0.12.0 | JS（ELK 经 GWT 编译） | Fixed、Box、Random、Layered、Stress、MR Tree、Radial、Force、SPOrE Overlap、SPOrE Compaction、Rectangle Packing | Eclipse Layout Kernel 的 JS 发布包，共 11 个算法 |
| elk-go | `~/src.note/cardnote/.refer-src/d2-elk-go` | d2lang/elk-go | Go | 同上的 11 个算法 | D2 所用 ELK 选项面的移植，Layered 是完整契约 |
| d2 | `~/src.note/cardnote/.refer-src/d2` | d2lang/d2 | Go | dagre、ELK（默认）、Tala、grid、sequence、near | 图语言及其布局适配层 |
| layout-rs | `~/src.svg/layout` | nadavrot/layout 0.1.2 | Rust | 分层布局，带 BK 对齐 | DOT 解析加 SVG 输出的小型库 |
| layout-core | `~/src.diagram-port/layout-core` | 本地仓库，无远端 | Rust | 无算法，只有接口 | d2-rs 与 dot2rust 共用的布局 IR、`LayoutEngine` trait 和契约测试 |
| TALA | d2 参考仓内嵌：`~/src.note/cardnote/.refer-src/d2/d2layouts/d2talalayout`（上游 https://github.com/terrastruct/TALA ，介绍 https://d2lang.com/tour/tala/ 与 https://d2lang.com/blog/tala-is-open-source/） | terrastruct/TALA（已开源；d2 2026-09-20 快照内嵌完整引擎） | Go | 分层布局 + 装箱 + 可见图路由 + 标签放置，多随机种子择优（`tala-seeds`） | D2 的 TALA 布局引擎；约 420 个 Go 文件、10.8 万行（含测试），分 hierarchy、placement、packing、routing、labeling、quality 等内部包 |

`d2` 在 `~/src.diagram-port/reference/d2` 另有一份检出。其余仓库只此一份。

布局算法之外，text2ir / 绘图 IR 参考范围还包括：

| 参考 | 本机路径 | 上游 / 版本 | 定位 |
|---|---|---|---|
| Penrose | `~/src.svg/penrose` | github.com/penrose/penrose @ `d46d92b7b` | Domain/Substance/Style 三段 DSL + 能量优化/渲染；无独立图布局引擎；`penrose.*` IR dialect |
| PaperDraw | `~/src.svg/PaperDraw` | git@github.com:xzx34/PaperDraw.git @ `5de7daa` | 研究论文图表（first-figure/experiment/table/appendix）agent harness；无布局引擎；`paperdraw.*` IR dialect |

通用 text2ir 机制与接入矩阵见 [docs/TEXT2IR.md](TEXT2IR.md)。

## 2. IR 算法注册表

`crates/drawing-ir/defs/algorithms.td` 是 IR 里布局算法的唯一名单。`layout.graph.engine` 和 `pipeline.layout.engine` 只接受登记的规范名，`options` 按被引用算法的参数表校验。

### 2.1 布局调度表声明（T-064）

`Algorithm` 记录有可选的 `layoutSchedule` 字段：有序的 sub-pass 引用加选项，可嵌套。
声明格式是 TableGen dag 列表：

- `(schedPass "dot.prepare")`、`(schedPass "dot.rank", (schedOpt "includes", "acyclic"))`：原子 pass + 确定选项；
- `(schedNested "component", ...entries)`：嵌套子调度表；锚点只能是 `module` / `page` / `cluster` / `component`。

生成器把声明生成为 `schema_gen::AlgorithmScheduleEntry` 表，`drawing_ir::pass::algorithm_layout_schedule(name)`
返回可执行的 `pass::Schedule`，`expand_layout_entry(pass)` 对声明的 `layout(<engine>{…})` 展开为布局级子调度表，
未声明的算法原样作为单个原子 pass。当前 37 个注册算法全部声明了调度表：
`dot`（prepare → rank[includes=acyclic] → order → position → route → postproc → publish）；
`layered`（prepare → layout → apply）；`nop1`/`nop2`（prepare → layout → publish）；
其余算法（`neato`、`fdp`、`sfdp`、`twopi`、`circo`、`osage`、`patchwork`、`dagre`、`elk.layered`、`tala`、`grid`、`near`、
`sequence`、`sequence2`、`forceatlas2`、`linlog`、`pivot-mds`、`maxent-stress`、`radial-tree`、`strip-treemap`、`fm3`、
`tree`、`d2.ports`、`elk.force`、`elk.stress`、`elk.radial`、`elk.mrtree`、`elk.box`、`elk.fixed`、`elk.random`、
`elk.spore-overlap`、`elk.spore-compaction`、`elk.rectangle-packing`）声明 prepare → layout → postproc → publish 四阶段。
每个声明都有原子 vs 调度 Layout 行等价测试；`fdp`/`sfdp`/`twopi`/`circo`/`osage`/`patchwork` 的状态发布另有
`post_state_to_layout_state` 直接写 `LayoutState` 的等价 gate（与 `GraphvizAlgorithm` 逐列比对）。
调度表由 `drawing_ir/tests/schedule_declarations.rs`、`graphviz/tests/dot_schedule_equivalence.rs` 以及各引擎
`schedule` 模块的等价测试覆盖。

| 注册名 | 类别 | 实现（`provider`） | 选项校验 |
|---|---|---|---|
| dot、neato、fdp、sfdp、twopi、circo、osage、patchwork | layered、stress、force、multiscale、radial、circular、packing、treemap | graphviz-rs 对应 `layout-*` feature | 开放 |
| nop1（别名 nop）、nop2 | routing | `core` | 开放 |
| elk.layered | layered | graphviz-rs layout-elk-layered（已实现独立 ELK Layered 引擎：破环 GREEDY/DFS/SCC/BFS/MODEL、分层 NETWORK_SIMPLEX/LONGEST_PATH/COFFMAN_GRAHAM/BF/DF、交叉最小化 LAYER_SWEEP/MEDIAN/NONE、节点放置 BRANDES_KOEPF/LINEAR_SEGMENTS/SIMPLE、端口约束 FREE..FIXED_RATIO、正交/折线/样条路由、嵌套簇） | 开放 |
| elk.force、elk.stress、elk.radial、elk.mrtree | force、stress、radial、tree | graphviz-rs layout-elk-graph（已实现 ELK 0.12 对应引擎：FR/Eades+应力 majorization、楔形分配径向+重叠移除/旋转、树化 Mr.Tree 轮廓放置与排序；固定节点/间距/迭代等选项） | 开放 |
| elk.box、elk.fixed、elk.random、elk.spore-overlap、elk.spore-compaction、elk.rectangle-packing | packing | graphviz-rs layout-elk-pack（已实现 ELK 0.12：固定/装箱分组、Java LCG 随机、SPOrE scanline+三角剖分+生长压缩、rectpacking 紧凑/简单/无放置与迭代/宽高比） | 开放 |
| tala | layered | graphviz-rs `layout-tala`（P1-P6 + 自由 2D 退火/完整 placement cost/OVG 节点集与后处理/标签网格避让与 labelgeom 锚点 + 嵌套 hints 状态 API/连续性/talapaint 标签簇框可见性/N 帧 tween 帧序列/嵌套容器边界路由与 compound 端点/表格 SQL 类几何与 rich SVG 网格线隔间样式/图标占位渲染/shape 注册表与端口边界/序列角色；残余几何差异记录于 oracle known-gaps） | 开放 |
| dagre（别名 sugiyama） | layered | graphviz-rs layout-dagre（已实现独立 dagre 3.1.1 流水线：greedy/DFS 破环、longest-path/tight-tree/network-simplex 分层、barycenter/子图约束排序、Brandes-Koepf 四向定位、rankalign、compound/自环/多重边/边标签/margin；43 个金样精确一致） | 开放 |
| forceatlas2（别名 fa2）、linlog | force | graphviz-rs `layout-force`（已实现） | 封闭 |
| tree | tree | graphviz-rs `layout-tree`（已实现） | 封闭 |
| layered | layered | graphviz-rs `layout-layered`（direction、三种间距、端口约束 free/fixed_side/fixed_order/fixed_pos 与 edge_routing spline/orthogonal 均可用，正交路由在膨胀节点盒的 Hanan 网格上做 BFS 避障，自环绕行有 SVG 快照回归（graphviz/tests/data/self_loop_snapshots/，含 index.html）；分层阶段仍用 dot 管线） | 封闭 |
| grid | grid | graphviz-rs `layout-structured`（已实现并扩展至最新 d2grid：行/列均匀与动态搜索 + grid-map 映射布局、自适应 detour、bar/blocked routes、captions 全局避让、cell labels、clearance、gridspacing 面间距、嵌套面板/簇与 grid-hints、容器端点） | 封闭 |
| sequence | sequence | graphviz-rs `layout-structured`（已实现 d2sequence：演员与消息 + 注释、span、分组簇、生命线几何、源码行号排序、文本换行、图标/头像预留） | 封闭 |
| near | near | graphviz-rs `layout-near`（已实现 d2near 常量近邻布局：中心近邻顺序、组 bbox、外部标签偏移与确定性基网格、混合显式位置回退、continuity/pin、图标 footprint） | 封闭 |
| sequence2 | sequence | graphviz-rs `layout-sequence2`（已实现 d2sequence2 核心：并发/in-flight、区间括号、内向泳道、生命周期、超车、captions 装箱、斜边、共享行、宽度压缩、源码排序/换行/图标、frames/checkpoints/actor groups/branch lifetimes） | 封闭 |
| d2.ports | ports | graphviz-rs `layout-d2-ports`（已实现 d2ports 核心：命名端口与 PAVA 放置、branch 对齐、cycle 环、可见性网格正交路由、端口标签、talapaint 可见性；宿主端口组扩张、SQL 列端口、容器投影、mid-edge branch taps、bent-route 精修） | 封闭 |
| pivot-mds | stress | graphviz-rs `layout-stress-extra`（farthest-point 地标 + 经典 MDS + Jacobi 特征向量 + 最小二乘拟合） | 封闭 |
| maxent-stress | stress | graphviz-rs `layout-stress-extra`（确定性 stress-majorization + 熵/斥力近似） | 封闭 |
| radial-tree | tree | graphviz-rs `layout-tree-extra`（同心环径向树） | 封闭 |
| strip-treemap | treemap | graphviz-rs `layout-treemap-extra`（方向/目标宽高比/内边距条带树图） | 封闭 |
| fm3 | force | graphviz-rs `layout-fm3`（多级 Fruchterman-Reingold，确定性） | 封闭 |

最新 d2 `internal/d2layouts/` 的布局组件已全部接入 graphviz-rs（`near`、扩展 `grid` 与 `gridspacing`、`sequence`/`sequence2`、`d2.ports`、`nestedhints`、`talapaint`、无状态布局连续性与 TALA P1-P6）；P6 又扩展了 `pivot-mds`、`maxent-stress`、`radial-tree`、`strip-treemap`、`fm3` 与 forceatlas2/linlog 的 Barnes-Hut `approx/theta` 选项。P5 把 37 个算法的 profile 与主要枚举选项接入类型化 schema，并扩展了发布通道（透明度/显隐/标签百分比与固定锚点）；P0 的 `tools/layout-oracle` 提供 100 个归一化夹具、金样与可重跑门禁（`judge/gates/layout-oracle.sh`，当前 pass=7 resolved=36 known-gap=57 fail=0，结构约束 100% 通过），7 个 SVG 快照与 `perf-baseline.sh`（perf-lint/wasm 尺寸/type-size）纳入门禁；几何差异以 `known-gaps.json` 基线记录。仍属简化/非像素级对齐的部分与各模块文档一致。


封闭指 `open = 0`：引擎实际会读的参数才登记，多写一个参数 verifier 就拒绝，避免上层写了引擎不认识的选项。开放是 graphviz、ELK、dagre 这类本身属性繁多的引擎。

别名的用途是工具层查询（`schema_gen::algorithm("fa2")`），IR 里的 `engine` 值必须是规范名。

graphviz-rs 新增的引擎都放在默认关闭的 feature 后面，不进 `full`，保证引擎列表输出与参考 Graphviz 逐字节一致。`graphviz/tests/extra_layout.rs` 检查两边一致：编进当前构建的引擎名必须出现在注册表里，注册表里 `provider` 非空的算法必须对应 Cargo.toml 里声明的 feature。

### 兼容 profile（graphviz / d2）

共用算法统一提供 profile 选项（graph 属性，取值 graphviz 或 d2，非法值报错；layout_options 也声明该键），默认值：Graphviz 原生引擎为 graphviz（保持参考字节/像素一致），ELK/TALA/d2 派生引擎为 d2。

- profile=d2：dot→tala/layered、neato→elk-stress、fdp→elk-force、twopi→elk-radial、osage→elk-box；sfdp/circo/patchwork/nop 无对应实现时明确拒绝。
- profile=graphviz：layered/elk-layered/dagre/tala→dot、elk-force/forceatlas2/linlog→fdp、elk-stress→neato、elk-radial→twopi、elk-mrtree/tree→dot、ELK 装箱族→osage；grid/sequence/sequence2/near/d2-ports 无对应实现时拒绝。
- 目标 feature 未编译时返回指明 feature 的错误；目标插件直接调用，不递归分派。elk-stress 默认 overlap=false 以便与 neato 区分（显式 overlap 优先）。

## 3. 常用布局算法

按类别列出常用算法，最后一列是本机仓库里已有的实现。标“无”的算法，
本机索引里的仓库都没有实现。

| 类别 | 代表算法 | 核心思想 | 本机实现 |
|---|---|---|---|
| 分层 | Sugiyama 框架 | 破环、分层、同层排序、坐标分配四步 | dot、dagre、dagro、ELK Layered、layout-rs |
| 分层 | Brandes–Köpf 坐标分配 | 分层布局最后一步的坐标算法 | dagre、dagro、layout-rs |
| 力导向 | Fruchterman–Reingold | 节点之间同时有引力和斥力，迭代到平衡 | fdp |
| 力导向 | Kamada–Kawai | 让节点间的图上距离和画出来的距离尽量一致 | neato 的一种模式 |
| 力导向 | ForceAtlas2、LinLog、d3-force | 力导向的变体，用于社交网络等场景 | 无 |
| 应力最小化 | 应力优化（stress majorization） | 最小化所有节点对的距离误差 | neato（默认模式）、ELK Stress |
| 大图 | 多尺度布局 | 先粗化图，再逐层细化 | sfdp |
| 径向 | 径向布局 | 从中心节点向外一圈圈排布 | twopi、ELK Radial |
| 环形 | 环形布局 | 节点排在同心圆上 | circo |
| 树 | 整齐树布局（tidy tree） | 同层对齐，子树互不重叠 | ELK MR Tree |
| 树图 | squarified treemap | 把矩形面积按权重分给子节点 | patchwork |
| 装箱 | 矩形装箱 | 把互不重叠的矩形排进尽量小的区域 | osage、ELK Rectangle Packing |

- **分层布局是同一套框架**：dot、dagre、ELK Layered 都是 Sugiyama 框架，区别在每一步用的策略不同，例如破环用贪心还是 DFS，分层用网络单纯形还是最长路径。
- **neato 不只有 Kamada–Kawai**：它有多种模式，应力优化是默认模式。

## 4. Graphviz 的能力基准

- **引擎**：
  - dot：分层布局。
  - neato：应力优化。
  - fdp：力导向。
  - sfdp：多尺度，面向大图。
  - twopi：径向。
  - circo：环形。
  - osage：递归排布 cluster，再把各 cluster 的矩形按网格装箱。
  - patchwork：squarified 树图。
  - nop：不布局，只做路由。
- **边路由**：spline、line、polyline、ortho、curved 五种样式的曲线或正交线路由，并支持 ports（罗盘方向）。
- **标签**：record 与 HTML 标签，内置文字度量，自动换行，边上的 xlabel、headlabel、taillabel。
- **约束**：rank=same/min/max/source/sink，`minlen`、`weight`、`constraint`，cluster 分组与 pack 组装。
- **渲染**：大量形状、样式、箭头、配色方案，多种输出格式。

## 5. 能力对比

| 能力 | Graphviz | dagre / dagro | ELK（elkjs、elk-go） | layout-rs | layout-core |
|---|---|---|---|---|---|
| 分层布局 | dot | 有 | Layered | 有 | 接口层，无算法 |
| 力导向 / 应力 | neato、fdp | 无 | Force、Stress | 无 | 无 |
| 大图多尺度 | sfdp | 无 | 无 | 无 | 无 |
| 径向 / 环形 | twopi、circo | 无 | Radial | 无 | 无 |
| 树图 | patchwork | 无 | 无（Rectangle Packing 是装箱，不是树图） | 无 | 无 |
| cluster 装箱 | osage | 无专门处理 | Rectangle Packing（按节点装箱） | 无 | 无 |
| 树布局 | dot | 有 | MR Tree | 有 | 无 |
| 其他布局 | nop | 无 | Fixed、Box、Random、SPOrE ×2、Rectangle Packing | 无 | 无 |
| 曲线边 | spline、curved | 无，仅折线 | 无，折线或正交 | 有贝塞尔曲线 | 结果只记录点列 |
| 正交路由 | ortho | 无 | 有 | 无 | 无 |
| 端口（ports） | 罗盘方向端口 | 无 | 有，带端口约束 | 无 | `Feature` 中没有 |
| record / HTML 标签 | 有 | 无 | 无 | record；无 HTML | 无 |
| 文字度量 | 按字体度量 | 无，由调用方给尺寸 | 无，由调用方给尺寸 | 按字符数估算，不读字体 | 节点尺寸由调用方给 |
| 边标签 | 多种位置和类型 | 左、中、右三种位置 | 多种标签模型 | 有 | `EdgeLabels` |
| rank 约束 | same/min/max/source/sink | 仅手工指定 rank | 通过 model order 固定顺序 | 无 | 无 |
| 嵌套子图（cluster） | 有 | 有（compound） | 有（compound） | 无 | `ContainerEdges`、`ContainerDimensions` |
| 不连通分量处理 | pack | 无专门处理 | 有 compaction | 无 | 无 |
| 渲染输出 | 多种格式 | 无 | 无 | SVG | 无 |

## 6. 各仓库相对 Graphviz 需要补全的部分

**dagre**

- 曲线边：只有折线，没有 spline、curved，也没有 ortho。
- 端口：没有 `tailport`、`headport`，边只能连到节点中心。
- 标签：没有 record 和 HTML，也没有文字度量。
- 边标签：只有左、中、右三种位置，没有 xlabel 和两端标签。
- rank 约束：只能手工指定 rank，没有 same、min、max 这类相对约束。
- 其他引擎：没有力导向、径向、树图。

**dagro**

除 dagre 的全部缺口外，它比 dagre 本身还少这些（README 明确列为不在验证范围内）：

- 增量布局时保留上一次布局状态
- 每个 cluster 单独设置方向
- 手工或自定义的 rank 与顺序
- 约束
- `rankalign`

**ELK（elkjs、elk-go）**

- 曲线边：没有 spline 和 curved。
- 环形与大图：没有 circo 的环形布局，也没有 sfdp 那样的多尺度大图布局。
- 树图与 cluster 装箱：没有 patchwork 的树图，也没有 osage 的 cluster 装箱。
- 标签：没有 record 和 HTML，也没有文字度量。
- elk-go 相对完整 ELK 还缺：
  - 两种破环策略（`SCC_CONNECTIVITY`、`BFS_NODE_ORDER`）
  - 三种分层策略（`LONGEST_PATH_SOURCE`、`BF_MODEL_ORDER`、`DF_MODEL_ORDER`）
  - 一种交叉最小化策略（`MEDIAN_LAYER_SWEEP`）
  - DisCo（0.8.2 之后已从 elkjs 中移除）

**layout-rs**

- cluster：不支持嵌套子图，这是 README 自己写明的缺口。
- HTML 标签：不支持。
- 正交路由：边只走折线或贝塞尔曲线，没有 ortho。
- 端口与 rank 约束：没有。
- 文字度量：按字符数估算标签宽度，不读字体，和 Graphviz 的实际字体度量结果不同。
- 引擎：只有分层布局一种。
- 输出：只有 SVG。

**layout-core**

它不是算法，缺口在接口表达力上：

- `Feature` 只有自环、容器边、容器尺寸、边标签四项，没有端口、rank 约束、边路由样式。
- `EngineOptions` 只有 rankdir、nodesep、edgesep、ranksep，其余全部塞进 `engine_specific`。
- `LayoutResult` 只记录节点位置、边点列和一个标签位置，表达不了正交路由、端口锚点或多标签。

## 7. 反过来，Graphviz 缺少而它们有的

- **端口约束**：ELK 可以固定端口所在的边和位置，并围绕端口路由。Graphviz 的端口只能指定在节点的某个方向或 record 的某个字段上，不能约束端口在边上的位置。
- **正交路由**：ELK 的正交路由比 Graphviz 的 ortho 选项可控性更强，分层间距、边与节点的间距都可以单独设置。
- **固定输入顺序**：ELK 的 model order 可以让节点顺序与输入顺序一致，也支持固定部分节点位置。
- **拆分布局选项**：ELK 把破环、分层、交叉最小化、节点放置、路由拆成可单独替换的策略，Graphviz 的 dot 不开放这些阶段。
- **其他布局**：装箱、重叠移除、位置固定这些，Graphviz 没有对应引擎。
- **体量**：dagre 和 layout-rs 体量小，适合嵌入。

## 8. 对本机这一套仓库的含义

- graphviz-rs 已经有全部 8 个引擎，能力上覆盖了第 4 节里除 ELK 端口约束、model order、装箱和重叠移除之外的所有项。
- dagre、dagro、layout-rs 三者都只实现分层布局，彼此的能力接近，差距主要在 cluster 和 record 标签的有无。
- 如果要让 d2-rs 和 dot2rust 通过 layout-core 接入 Graphviz 的能力，至少需要在接口里补上端口、rank 约束、边路由样式这三类表达，否则上层即使接了 graphviz-rs 也用不上这些能力。
