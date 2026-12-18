# 布局引擎对齐计划（PLAN）

本文件详细记录 graphviz-rs 布局移植相对各参考实现（Graphviz 16.1.3、d2 最新快照 3c8f51c 内嵌的 TALA/ELK/dagre/d2layouts、elkjs 0.12.0、dagre 3.1.1）的**对齐缺口**，以及把缺口补到可验收状态的计划。状态与优先级对应 GOAL.md。

## 0. 现状快照

- 注册表：crates/drawing-ir/defs/algorithms.td 共 37 个命名算法（新增 pivot-mds、maxent-stress、radial-tree、strip-treemap、fm3），provider 全部非空；profile 选项（graphviz / d2）已覆盖全部算法；schema hash `0x91243de3`（见 docs/DRAWING-IR-TABLEGEN.md）。
- 引擎/特性（均为 opt-in，不在默认 full）：layout-force（forceatlas2、linlog + Barnes-Hut approx/theta）、layout-tree、layout-structured（grid、sequence）、layout-layered、layout-elk-pack（elk.box/fixed/random/spore-overlap/spore-compaction/rectangle-packing）、layout-elk-graph（elk.force/stress/radial/mrtree）、layout-elk-layered（独立 ELK Layered 引擎）、layout-dagre（独立 dagre 3.1.1 流水线）、layout-tala（含 shape 注册表/表格 SVG 渲染/发布通道）、layout-near、layout-sequence2、layout-d2-ports、layout-stress-extra（pivot-mds、maxent-stress）、layout-tree-extra（radial-tree）、layout-treemap-extra（strip-treemap）、layout-fm3（fm3）。
- 默认 Graphviz 引擎（dot/neato/fdp/sfdp/twopi/circo/osage/patchwork/nop1/nop2）保持 16.1.3 字节/像素基线。
- 参考源码：/home/nzinfo/gv-rs-work/ref/d2/d2layouts/d2talalayout（160k 行 Go 引擎 + d2 适配层）；/home/nzinfo/gv-rs-work/tala-analysis/spec.md 与 fixtures/（4 个参考图）；/home/nzinfo/src.note/cardnote/.refer-src/{dagre,d2,graphviz}；/home/nzinfo/src.svg/graphviz-16.1.3。
- 基线回归（合并 P0-P6 后）：默认 `cargo test -q -p graphviz-rs` 全部通过、0 失败；全部 opt-in 特性下 tala/tala_tween/tala_containers/tala_shapes/d2_*/elk_*/dagre_full/new_algos/extra_layout/profile_compat/conventions/infra_channels/self_loop_snapshots 全部通过；judge/gates/ir-schema.sh、layout-oracle.sh（100 夹具，pass=7 resolved=9 known-gap=84 fail=0，结构约束 100/100）、feature-matrix.sh 均通过。

## 1. 对齐缺口清单

### 1.1 TALA 引擎（graphviz/src/layout/neato/tala.rs，feature layout-tala）

参考：/home/nzinfo/gv-rs-work/ref/d2/d2layouts/d2talalayout/internal/{engine,placement,placementcost,hierarchy,routing,labeling,labelgeom,grouping,packing,trees,proximity,quality,nodeshape,loops,graphjson}；规划与阶段记录见 docs/PLAN-TALA-OPTIMIZERS.md。

- G-TALA-01 [未关闭：自由 2D 放置/完整 cost 仍是分层近似] 放置优化器（P1 仅分层受限版）
  - 现状：退火/紧缩、温度、阶段常数已实现，但移动集限定分层行/列（跨轴移动、同层兄弟交换、邻层 transpose、rank band 紧缩）。
  - 缺口：d2 的自由 2D 点网格退火与完整移动集；placementcost 完整性（bend/crossing/mirror/alignment 权重为近似项，label 项未进目标）；完整 compaction（d2 shiftSubgraphs/VPSc）与对齐吸附剪辑。
  - 目标：自由 2D 放置与完整 cost 项，保持确定性种子流；用 4 个参考夹具及新增复杂图对比 placement 打分与几何。
  - 验收：diff 夹具中 placement 代价不高于 Go oracle；全部 TALA 测试保持；无重叠/出界。
- G-TALA-02 [未关闭：缺完整 OVG 节点/可见边与后处理链] OVG 路由
  - 现状：矩形膨胀 20 的 Hanan 网格 + 端口/中心/中线/外扩层；对 (点,到达轴) Dijkstra，转向 0.125*E*maxEdgeLength、交叉 max(0.110592*E*maxEdgeLength,1.5*turnCost)、偏心端口 max(0.042875*E*maxEdgeLength,minNodeDim/3)；quickRoute/L/slingshot 简化、blind fallback、3 种 flavor 顺序取优、后处理含共线简化/端口交换/平行段平衡/端点贴边。
  - 缺口：d2 OVG 完整节点集（perimeter/halfway/corner/tunnel 节点、sweep-line 可见边）；交叉代价按顶点索引近似而非精确区间/多交叉链；slingshot 仅 Z/L 简洁式；后处理缺 shortcutEdgeRoutes/simplifyEdgeRoutes 链、SwapEdgePorts 全面搜索、BalanceEdgeSegments 完整平衡、TraceEdgesToShapeBorder 形状边界精确映射、ReorderDuplicates 并行边完整规则；无 hyperedge/容器穿越通道。
  - 目标：按 d2 OVG 结构补齐网格节点/可见边与完整路由后处理顺序；保留确定性。
  - 验收：OVG 单测覆盖端口穿越/角点/隧道/多交叉；夹具路由总长与交叉数不劣于当前且不超 oracle 上限；全部路由轴对齐、不穿非端点节点。
- G-TALA-03 [未关闭：缺网格装箱/grid-detour/精确 dock] 标签/箭头标签
  - 现状：每条边 4 类标签（main/xlabel/head/tail），有界贪心 + 局部精修，候选沿线路分位/内外/端点法线，代价含节点/他边/标签/距离，逐边确定性；发布到 SuppliedRoutes 与 g.layout。
  - 缺口：d2 label 网格装箱、grid-detour 检测、label padding 修复/扩张、精确箭头标签 dock 几何（labelgeom）、标签百分比/固定锚点语义（graphviz Layout 只有中心点通道）、caption/frame/icon 标签完整排序与避让。
  - 目标：补齐网格候选/绕行避让与 padding 修复；必要时扩展 Layout 发布通道保存百分比/固定锚点（见 G-INF-02）。
  - 验收：标签无节点/他边/互相重叠；与 d2 oracle 的标签位置差异有记录；SVG 渲染验证。
- G-TALA-04 [未关闭：深嵌套边界路由与 compound 通道未完整] 容器/簇与容器端点边
  - 现状：cluster 子图递归发现/嵌套布局；ContainerPadding=60 + 标签带；簇作为父级单盒参与布局/装箱/swap；跨簇边经部分簇边界航点、分级避让；新增 edge 属性 tail-cluster/head-cluster（及 underscore 写法）按簇名/路径/显式容器节点解析，未知簇 Aborted，路由接外框。
  - 缺口：无 d2 风格一等容器对象端点（容器作为节点参与拓扑/多级边界）；嵌套子簇边界通道/compound 内部路由（目前走外框）；共享成员/重叠簇不支持（拒绝）；容器标签精确测量/多行/图标；容器内路由边界约束仅最低公共簇盒近似；grid/nested panel 的 rigid hints 与 TALA nested_hierarchy 只覆盖简单场景。
  - 目标：完整嵌套边界路由与容器端点拓扑，支持 d2 nested_hierarchy/compound_candidate/compound_routes 规则。
  - 验收：嵌套 3 层簇、容器-容器边、容器-节点跨层边、跨簇路由不穿无关簇且出入边界正确；对应 SVG 快照。
- G-TALA-05 [部分关闭：p1 交付表格/类几何+rich SVG 网格线/隔间与单元格端口；SQL 外键/图标绘制/序列精确对齐未完成] 表/SQL/类形状与序列角色
  - 现状：shape/tala-shape=table|sql_table|class；解析 columns/rows/cells/widths/heights/padding（点），缺省确定性文本测量；发布 record_rects 与 tala-table-* 属性；端口支持 col:/cell:r,c/row:/field:/method: + 方位；sequence 角色 actor/note/span/group/caption 归一化后复用现有 sequence 核心。
  - 缺口：渲染器不绘制表格单元格/分隔线/类隔间（仅发布属性）；精确 TALA 形状/字体/图标/多行文本度量；SQL 列类型/表头样式/外键；类 compartments 样式；序列核心非 d2 精确对齐（无源码行号排序、caption 装箱、分组、activation 保留精确规则）；表格/序列与 TALA OVG/标签/端口模型深度集成。
  - 目标：为表格/类发布可渲染几何（或扩展 rich 渲染），序列接入 d2 sequence2 精确模型；统一到 TALA 形状/端口体系。
  - 验收：--Tsvg 画出表头行线、网格线、类隔间；单元格端口几何精确；序列角色测试含 caption/note/span/group 顺序。
- G-TALA-06 [部分关闭：p1 交付 shape 注册表、形状感知端口边界、图标/图片占位与端口组扩张；d2 精确 snap 百分比/图标绘制未完成] 形状与端口/图标
  - 现状：所有节点按实测矩形盒处理；TALA 端口简化为矩形边 3 snap 槽 + 多边 40 点展开；节点本身不按端口数扩张。
  - 缺口：d2 shape 集合与各自端口百分比（圆/菱形/多边形/record/class/table/SQL/icon/image/sequence actor 等）；shape-aware port 边界求交与 SnapPointPercentages；图标/图片尺寸与标签布局；宿主节点因端口组扩张；border spacing/padding 计算。
  - 目标：引入形状注册表（与 graphviz 形状/节点最终尺寸衔接），端口锚点按形状边界计算，节点可扩张；默认矩形路径不变。
  - 验收：至少 8 个常用形状端口与尺寸测试；图标/标签/端口混合夹具；不影响现有测试。
- G-TALA-07 [未关闭：缺节点容器级 hints/状态复用 API 与 paint 标签/簇框模型] 嵌套 hints / 布局连续性 / talapaint
  - 现状：tala-nested-hints 支持 cluster 级 tala-hint-rigid/reuse/inherit 与 leaf anchor 复用；tala-continuity 无状态保存/恢复节点盒/线路/cluster 框（属性 tala-prev-*），方向/seed 变化回退，pinned 固定；tala-paint 做可见性过滤并缩短穿可见网格的线路。
  - 缺口：d2 节点容器级 hints、NestedGraphInfo 提取、detached-near；continuity 无进程内缓存/历史版本、无增量布局/部分状态复用与完整端口走廊搜索、无标签版本化；talapaint 未覆盖 d2 主题/图标/SQL 表绘制模型，只做路线缩短。
  - 目标：补足嵌套 hints 的节点容器与状态复用 API（可选图属性/显式缓存接口），talapaint 扩展至标签/簇框并保持确定性。
  - 验收：增删/改父/方向/seed 切换覆盖；talapaint 前后可见性过滤快照。
- G-TALA-08 [未关闭：缺 N 帧采样 API/百分比混合拆分/完整 opacity 通道] TweenResize 插值
  - 现状：公共 API tween_layouts/tween_geometry/tween_graph 与属性 tala-tween/tala-tween-easing，节点/边/簇/标签线性或 easing 插值，进入/离开节点语义、端点还原、SVG 可达。
  - 缺口：d2 完整逐帧采样序列与动画计划（含 opacity/显隐通道）、resize 百分比/point 混合拆分规则、交叉兄弟 crossfade 启发式、caption 出现策略、起点属性导出完整性（导出仅部分几何）。
  - 目标：增加帧序列 API（按 d2 规则生成 N 帧），扩展发布通道表达百分比/透明度/显隐；补齐 resize 规则。
  - 验收：两布局间 0/0.25/0.5/0.75/1 帧快照与单调性；缩放/新增/删除/移父场景测试。
- G-TALA-09 [已关闭：m1 交付 100 夹具（含 50 个 d2 harness 夹具）+ goldens + compare/门禁] 参考夹具与差分基础设施
  - 现状：仅 4 个纯图夹具（chain/diamond/right_branch/fork_skip）来自 Go harness。
  - 缺口：d2 TALA 自带 internal/engine/testdata（ovg、layout、regression、fuzz corpus）未纳入持续差分；缺少自动生成/对比 oracle 的脚本与阈值（像素/结构/代价）。
  - 目标：建立按类别抽取的夹具库与差分测试（结构严格 + 几何容差可配置），CI 可运行。
  - 验收：新增不少于 20 个 d2 夹具的差分报告；回归门禁可区分优化性改进与真实退化。

### 1.2 ELK 11 算法（layout-elk-*）

- G-ELK-01 [已关闭：p2 独立 ELK Layered 引擎（破环/分层/交叉/放置/端口/路由/嵌套簇），elk_layered_full 13 测试；偏离项见测试注释] elk.layered 目前映射到 dot/layered 管线（elk.direction/edgeRouting/spacing/portConstraints 映射），不是 ELK Layered 算法本体。
  - 缺口：破环策略（GREEDY/SCC_CONNECTIVITY/BFS_NODE_ORDER）、分层（NETWORK_SIMPLEX/LONGEST_PATH/LONGEST_PATH_SOURCE/COFFMAN_GRAHAM/BF/DF_MODEL_ORDER）、交叉最小化（LAYER_SWEEP/MEDIAN/MEDIAN_LAYER_SWEEP）、节点放置（BRANDES_KOEPF/LINEAR_SEGMENTS/SIMPLE）、层内排序/固定模型顺序、正交/折线/样条路由策略、端口约束 FIXED_SIDE/ORDER/POS/RATIO 完整语义、hyperedge/容器/端口标签、选项校验边界与默认值。
  - 目标：按 ELK 0.12.0 分层阶段重构为独立引擎（复用现有 dot passes 仅作 fallback），逐阶段可选项；选项校验按实现范围封闭或明确开放。
  - 验收：elkjs 0.12.0 oracle 夹具（方向/间距/端口/破环/分层策略）几何一致或结构性约束达标；选项矩阵测试。
- G-ELK-02 [未关闭：仍为简化实现，缺 ELK 特定选项/迭代策略/标签放置与 oracle 对齐] elk.force/stress/radial/mrtree：简化实现（FR/应力 majorization 复用 neato；radial 同心环分角；mrtree 森林 tidy）。缺口：ELK 特定选项/初始布局/固定节点/迭代策略、ELK 标签放置与层间间距选项、精确 oracle 对齐。目标/验收：按 elkjs oracle 补差分与选项。
- G-ELK-03 [未关闭：仍为简化 SPOrE/装箱，缺精确 overlap removal/compaction 与装箱优化] elk.box/fixed/random/spore-overlap/spore-compaction/rectangle-packing：确定性简化（货架、LCG、迭代分离、向心紧缩、按高排序装箱），缺口：ELK SPOrE 精确 overlap removal/compaction、rectangle packing 最优/目标宽高比/间距、随机种子选项、packed graph 的 anchor/尺寸规则。验收：ELK oracle 对照 + 无重叠/面积指标门限。

### 1.3 dagre（layout-dagre）

- G-DAGRE-01 [已关闭：p3 独立 dagre 3.1.1 流水线，43 个金样精确一致，dagre_full 7 测试] 目前映射到 dot 管线；ranker/acyclicer/align/rankalign 是声明但空操作；edgesep 映射 esep 未被 dot 分层有效使用；marginx/marginy 为纯平移；无 dagre 3.1.1 行为一致。
  - 目标：实现 dagre 自身管线（acyclic greedy/DFS、network-simplex/tight-tree/longest-path ranker、order barycenter/sort-subgraph、position BK 四向、边标签/自环/compound、rankalign）。
  - 验收：20+ dagre 参考图对比（坐标/尺寸/路由容差），选项逐项改变结果。

### 1.4 d2grid 与 near（layout-structured / layout-near）

- G-GRID-01 [部分关闭：p4 交付 grid-map、自适应 detour、caption 全局避让、cell-label 朝向、嵌套边界/容器端点；完整 reflow/span-lane/loop-gutter 未完成] 已加入 bar/blocked routes、captions、cell labels、clearance、gridspacing、嵌套面板、grid-hints；缺口：d2grid 全量 clearance/loop 优化栈、grid-map/mapped grids、动态 bar 轨道严格自然盒相交、blocked 路由 24 障碍/56 线搜索上限扩展到完整、caption 全局避让走线、cell-label 自动朝向仅显式行列、面板嵌套边界路由、grid 与 TALA/容器端点边集成。
- G-NEAR-01 [部分关闭：p4 交付混合显式位置/continuity pin/图标 footprint；容器 nested-hint 与像素 oracle 未完成] near 引擎 217 行逻辑已移植（中心近邻顺序/组盒/标签偏移/确定性基网格）；缺口：输入显式 pos 与非 near 混合时 d2 精确回退、近邻与外部标签/图标/容器组合、与 TALA nested layout 的 hints/continuity 整合、像素级 oracle。
- 验收：最新 d2grid/d2near 的 Go golden 夹具差分（坐标/尺寸/路由/标签）。

### 1.5 sequence / sequence2（layout-structured / layout-sequence2）

- G-SEQ-01 [部分关闭：p4 交付源码行号排序/换行/图标预留；分组度量/生命线合成边未完成] legacy sequence 已补 notes/spans/clusters/lifelines 几何属性；缺口：actor/message 排序不按 d2 源码行号（用输入顺序/显式 attrs）、group/caption 精确度量、生命线作为合成边输出（当前发布几何 attrs）、文字换行/样式。
- G-SEQ2-01 [部分关闭：p4 交付排序/换行/图标/frames/checkpoints/actor groups/branch lifetimes/装箱；像素一致与嵌套对象模型未完成] 已覆盖 concurrent/inflight/intervals/inward/overtaking/lifetime/captions/slanted/shared rows/width compress；缺口：目标宽度文本换行、图标/头像、frames/checkpoints、actor groups、branch lifetimes、pipeline caption 装箱、activation 精确留白、z-index/样式与 d2 sequence2 输出像素一致。
- 验收：按 d2sequence2 测试夹具（internal/d2layouts/d2sequence2 testdata）差分；无法直接对齐的语义显式列出。

### 1.6 d2ports 与 talapaint（layout-d2-ports / layout-tala）

- G-PORTS-01 [部分关闭：p4 交付宿主扩张/SQL 列端口/容器投影/tap/bent-route/cycle 槽位；完整 direct-wire/cycle 外面与像素 oracle 未完成] 已实现命名端口 PAVA 放置、branch 对齐、cycle 环、可见性网格 A*（形状间隙 12/wireGap 12/turn 36/交叉代价）、端口标签、paint=visibility 过滤。
  - 缺口：宿主节点按端口组扩张尺寸；容器投影/后代边；grid-frame title insets；SQL 表列；directWire/bentWire 接触精修；mid-edge branch taps；cycle 接触槽/外侧面完整；端口 markers 与端点偏移；d2ports 全部选项与 oracle 像素一致。
- G-PAINT-01 [部分关闭：p4 交付可见性谓词/色彩表/图标视觉与 d2-ports paint 过滤；TALA 默认与完整 paint 模型未完成] talapaint 仅 visibility 过滤 + 路线缩短；缺完整 alpha 样式/填充/背景匹配/图标/SQL 表 paint 模型与标签/簇框可见性。

### 1.7 profile 兼容选项

- G-PROF-01 [部分关闭：p5 交付类型化 profile 选项、19 项矩阵测试与文档；共享算法跨 profile 仍为委托映射而非原生逐像素实现] 已注册 profile=graphviz|d2，支持跨引擎委托与无对应实现 fail-closed。
  - 缺口：映射不等价于参考实现本身（dot+d2→tala/layered 而非 dagre/elk 精确输出；各 d2 引擎→Graphviz 对应不只是映射）；缺少 profile 矩阵的系统性验收（每个共享算法 × 两个 profile × 关键选项 oracle 比对）；某些 d2-only 引擎拒绝 graphviz 是设计而非缺口需在文档明确。
  - 目标：为共享算法定义 profile 差分基线，逐步把委托替换为对应 profile 的原生实现；文档矩阵化。

### 1.8 IR / 发布通道 / 渲染器基础设施

- G-INF-01 [已关闭：p5 类型化 profile/端口/路由/dagre/ELK/tween 枚举选项并纳入 verifier] TALA 表格/序列/容器 meta（tala-table-*、tala-role*、tala-prev-*、tala-tween、profile 等）大量以开放属性承载，未进 drawing-ir TableGen 类型化 schema；布局 alg 的 options 多为开放结构（ELK/开放算法），封闭校验不足。
- G-INF-02 [部分关闭：p5 扩展发布通道（节点/边/标签 opacity/visible/percent/fixed anchor）并接入 rich SVG；簇标签 SVG 消费部分完成] Layout 发布通道只有标签中心点，没有百分比/固定锚点/opacity/显隐/边框样式等；限制 TALA label/Tween/talapaint 精确对齐。
- G-INF-03 [部分关闭：p1 rich SVG 支持表格网格/表头/类隔间线；图标仅几何占位未绘制] 渲染器不支持表格单元格分隔线/类隔间/图标（只画节点框/标签）；需扩展 rich/render 或输出组合图元。
- G-INF-04 [已关闭：p5 conventions 注册表 + 漂移测试] 具名前端属性约定（shape=table/class/sql_table、role=actor/note/span/group、ports=、tala-hint-* 等）需要规范化并在文档/IR 中登记，避免散落字符串魔法。

### 1.9 参考 oracle、夹具与 CI 缺口

- G-ORACLE-01 [已关闭：m1 100 夹具/金样/Go harness/elkjs+dagre 脚本/compare 与 CI 门禁] 只有 4 个 TALA 参考夹具，没有 elkjs/dagre/d2grid/d2sequence2/d2ports 的持续差分 oracle；Go harness 未进仓库，无法 CI 重跑。
- G-ORACLE-02 [部分关闭：结构规则与已知缺口基线门禁已落地；仅 layered 自环有 SVG 快照，TALA 标签/容器/tween 帧快照未补齐] 没有像素/字节级 TALA/ELK/dagre 回归门禁；现有 self_loop_snapshots 只覆盖 layered 自环。
- G-ORACLE-03 [部分关闭：feature-matrix 覆盖全部 opt-in 特性与 core-only 修复；wasm size/性能基线门禁未纳入本门禁] feature-matrix.sh 只检查 core/dot/extra-render/full-engine 组合，需要纳入新增 opt-in 布局特性与 wasm size/性能基线的回归门禁。
- 目标：建立 /tests/oracle 或脚本目录（Go harness 固定依赖、Node elkjs/dagre 版本锁文件），按夹具类别 output diff（结构严格/几何容差）；CI 任务化并记录基线。

## 2. 工作计划（按优先级）

### P0. Oracle 与夹具基础设施（先做）
1. 固化 Go d2 harness 与固定 fixture 抽取脚本（TALA/sequence2/d2grid/d2ports/near）。
2. 引入 elkjs@0.12.0、dagre@3.1.1 的 Node 差分脚本（离线锁定），生成金样 JSON。
3. 定义对比规则：字节/像素严格项 vs 结构约束项 vs 几何容差（可配置阈值）；报告输出到 test artifacts。
4. CI gates 扩展：oracle 差分、feature matrix 新特性、wasm size、格式化/clippy/ir-schema。
验收：3 类参考引擎各有可重跑脚本与 >=10 夹具；失败可定位到字段/边/标签。

### P1. TALA 精确对齐（最高价值）
按 G-TALA-01..09：先补放置自由 2D 退火/完整 placementcost/compaction，再补 OVG 节点/可见边/后处理，形状/端口与图标，标签/箭头标签网格算法，容器嵌套边界/端点，表格/类渲染与序列，hints/continuity/talapaint，Tween 全帧。
验收：TALA oracle 夹具结构一致、打分不劣化、SVG 快照校验；性能在预算内（wasm/大图有界）。

### P2. ELK 11 算法忠实化
按 G-ELK-01..03：先 elk.layered 独立实现（策略选项与端口/模型顺序），后 force/stress/radial/mrtree，再 packing/SPOrE/rectangle packing。
验收：elkjs 0.12.0 oracle 对照（结构+容差）；选项矩阵覆盖。

### P3. dagre 忠实化
实现 dagre 自管线与选项；20+ 图对比。

### P4. d2grid / near / sequence2 / d2ports 补齐
按 G-GRID、G-NEAR、G-SEQ2、G-PORTS、G-PAINT 逐项补缺；接入 oracle。

### P5. profile 矩阵与 IR/渲染基础设施
按 G-PROF、G-INF 完成类型化属性/选项校验、发布通道扩展（label 锚点/透明度/显隐）、表格/类渲染、profile 差分与文档矩阵。

### P6. 注册表外新算法族（规划项）
见 GOAL.md 的扩展目标：大图力导向加速（Barnes-Hut ForceAtlas2/LinLog）、PivotMDS/Maxent/OpenOrd/FM3、径向整齐树/balloon、树图变体、一般图正交/Tutte/边捆绑、PlantUML Smetana 等；每项先增注册表定义+选项+夹具再实现。

## 3. 约束与验收通例

- 默认 Graphviz 16.1.3 行为/字节输出不变；所有新算法/特性 opt-in，不在 full。
- 所有布局确定性（固定种子流，无时间/线程随机）；坐标有限；输出可渲染（SVG）。
- 每个阶段必跑：cargo fmt -p graphviz-rs（并还原 tools/rust-perf-lint 子模块）；cargo test -p drawing-ir；相关 graphviz 测试；clippy 默认与相关 feature -D warnings；clippy drawing-ir/ir-tblgen；bash judge/gates/ir-schema.sh；新增 oracle 门禁。
- 文档同步：docs/LAYOUT-ALGORITHM-INDEX.md（缺口/已支持矩阵）、docs/DRAWING-IR-TABLEGEN.md（schema hash）、docs/PLAN-TALA-OPTIMIZERS.md（阶段状态）、PLAN.md/GOAL.md 更新。
- 许可证：TALA/d2 衍生文件保留 MPL-2.0 声明；graphviz-rs 主体 EPL-2.0；新增参考实现移植不得引入不兼容依赖。


## 4. M1-M6 交付记录（2026-12-18）

| 工作包 | 分支/提交 | 交付 | 测试/门禁 |
|---|---|---|---|
| P0/M1 | feat/m1-oracle d5baab7 | tools/layout-oracle（100 夹具：tala/elk-layered/elk-force/elk-stress/elk-packing/dagre/d2-grid/d2-sequence2/d2-ports/near 各 10，goldens、Go harness、elkjs 0.12.0/dagre 3.1.1 脚本、compare.py、known-gaps.json）、judge/gates/layout-oracle.sh、feature-matrix 扩展、core-only dot conc 修复 | layout-oracle pass=7 resolved=9 known-gap=84 fail=0，结构 100/100；feature-matrix pass；重生成金样字节一致 |
| P1/M2 | feat/p1-tala-shapes 741c60b | TALA shape 注册表（rect/ellipse/circle/diamond/hexagon/record/actor/table/sql_table/class/image）、形状感知端口边界与 snap 策略、端口组/边距扩张、图标图片占位与标签偏移、字体度量、表格/类几何发布、rich SVG 表格网格线/隔间渲染 | tala 52、tala_shapes 5、tala_containers 12、tala_tween 8、d2_extras 5 通过 |
| P2/M3a | feat/p2-elk-layered a5462d7 | 独立 ELK Layered 引擎（破环/分层/交叉最小化/BK·线性·简单放置/端口 FREE..FIXED_RATIO/正交·折线·样条/嵌套簇） | elk_layered_full 13 通过；chain/diamond/fan 间距 <=0.5pt；偏离记录于测试 |
| P3/M3b | feat/p3-dagre 09993aa | 独立 dagre 3.1.1 流水线（greedy/DFS FAS、3 种 ranker、order 约束、BK 四向、rankalign、compound/自环/多重边/边标签/margin） | dagre_full 7 测试 + 43 金样 f64 精确一致（maxdiff 0） |
| P4/M4 | feat/p4-d2-gaps 852903f | grid/near/sequence/sequence2/d2-ports/talapaint 缺口补齐（见各 G 状态） | d2_full 13 通过；d2_grid/seq2/ports 原测试全绿 |
| P5/M5 | feat/p5-infra 599bc09 | 类型化选项/枚举、发布通道（opacity/visible/label percent+fixed anchor）、conventions 注册表、profile 矩阵 | conventions 3、infra_channels 4、profile_compat 19 通过；feature-matrix 扩展全部 opt-in 特性 |
| P6/M6 | feat/p6-newalgos c7bc4a2 | pivot-mds、maxent-stress、radial-tree、strip-treemap、fm3；forceatlas2/linlog Barnes-Hut approx/theta；注册表 37 项 | new_algos 9 通过；默认 exact 分支位级等价、300 节点确定性 |
