# GOAL（布局能力目标）

## 目标

把 graphviz-rs 建成覆盖 Graphviz 16.1.3 与 d2/TALA/ELK/dagre 全生态的统一布局后端：在**保持默认 Graphviz 字节/像素基线不变**的前提下，以 Drawing IR 注册表统一描述全部布局算法、选项与 profile，按参考实现补齐移植缺口，并通过可重复的 oracle/快照/结构测试验证对齐程度。

## 范围

- 覆盖算法：注册表全部 37 个（Graphviz 10、ELK 11、dagre、tala、forceatlas2/linlog、pivot-mds、maxent-stress、radial-tree、strip-treemap、fm3、tree、layered、grid、near、sequence、sequence2、d2.ports），以及后续扩展的大图力导向、应力/降维、树/径向/树图变体等。
- 覆盖特性：TALA P1-P6 + nested hints/continuity/talapaint/TweenResize/容器端点/表格类/序列；d2grid 与 near；sequence/sequence2；d2ports；profile=graphviz|d2；IR 类型化选项/属性；发布通道与渲染支持。
- 所有布局引擎以 opt-in feature 提供，不在默认 full；默认构建的引擎列表和字节/像素输出与参考 Graphviz 保持一致。

## 非目标（当前不做）

- 商业化/闭源 TALA 二进制内部实现（只对齐 d2 内嵌开源 TALA 引擎）。
- 即时交互式 GUI 动画渲染管线（只提供几何 Tween/帧 API 与可选的帧输出）。
- 与 Graphviz/d2 语义无关的图表类型（纯绘图/配色/主题生成等）和不改变布局拓扑的业务逻辑。
- 在不兼容许可证下搬运代码；不引入运行时外部依赖或非确定性全局状态。

## 成功标准（可度量）

1. **注册完整性**：defs/algorithms.td 覆盖所有目标算法，provider 全部非空（当前 37/37）；每个算法有 family、别名、选项表、requires/provides；ir-schema.sh 通过；schema hash 与文档同步。
2. **基线不回退**：默认构建 cargo test -p graphviz-rs 与 feature-matrix.sh 全部通过，Graphviz 引擎保持字节/像素基线；新增特性开关不影响默认输出。
3. **对齐验证**：
   - Oracle 差分：TALA、ELK 11、dagre、d2grid/near、sequence2、d2ports 均有可重跑 oracle 夹具与对比报告；结构约束 100% 通过，几何/像素差异在既定容差或记录清单内。
   - 视觉/快照：关键场景（自环、标签、容器、表格、tween 帧）有 SVG 快照回归；差异可定位。
   - 每项缺口在 PLAN.md 标记关闭并附测试名与基线数据。
4. **特性完整**：
   - TALA：P1-P6 + hints/continuity/talapaint/tween/容器端点/表格类/序列角色通过验收；PLAN.md 的 G-TALA-01..09 关闭。
   - ELK：11 个算法按 elkjs 0.12.0 对齐；G-ELK-01..03 关闭。
   - dagre：ranker/acyclicer/align/rankalign/margin 行为落地；G-DAGRE-01 关闭。
   - d2grid/near/sequence2/d2ports：G-GRID/G-NEAR/G-SEQ2/G-PORTS/G-PAINT 关闭。
   - profile：共享算法 profile=graphviz|d2 均有对应行为与差分测试；G-PROF-01 关闭。
   - 基础设施：G-INF 与 G-ORACLE 关闭（类型化选项、发布通道、渲染支持、oracle/CI 门禁）。
5. **工程质量**：cargo fmt/clippy（默认与全部相关 feature）零警告；全量测试（含新 oracle）无失败；确定性（同输入同几何）；所有几何有限；大图工作预算有界；wasm/包大小通过既有门禁。

## 约束

- 默认 Graphviz 行为优先；opt-in 特性不得改变默认 full 的引擎列表/输出。
- 确定性优先：禁止时间/线程/系统随机；种子由算法参数/种子流决定。
- 修改同步：TableGen 定义、生成 schema_gen.rs（--check 通过）、Allium 规格、docs/LAYOUT-ALGORITHM-INDEX.md、docs/PLAN-TALA-OPTIMIZERS.md、PLAN.md、GOAL.md。
- 提交规则：分阶段独立提交；每次提交前 fmt、相关测试、clippy、ir-schema gate；不得修改未授权子模块内容。
- 参考源码位置固定记录在 PLAN.md §0；新参考实现需记录版本/commit hash 与许可证声明。

## 里程碑（对应 PLAN.md 工作包）

- **M0 已达成**：32 个算法注册并实现初版；默认 Graphviz 基线通过；TALA P1-P6 + profile + Tween + 容器/表格/序列初版；d2 layouts 初版接入；全量回归 1321 通过/0 失败。
- **M1 已达成**（d5baab7）：oracle 夹具/金样/对比门禁落地；100 夹具结构 100/100，pass=7 resolved=9 known-gap=84 fail=0。
- **M2 已达成**（741c60b、ece9877、1391550）：TALA G-TALA-01..09 全部关闭（shape/table 渲染、自由 2D 放置/完整 OVG/标签、嵌套容器路由、嵌套状态 API、N 帧 tween）；残余几何/主题差异记入 oracle known-gaps 与测试限制。
- **M3 已达成**（a5462d7、09993aa、d3c3973）：ELK 11 个算法与 dagre 独立实现落地；G-ELK-01/02/03 与 G-DAGRE-01 全部关闭；oracle 中 elk_force/elk_stress 10/10、elk_layered chain 精确、dagre 9/10 resolved。
- **M4 已达成**（852903f、3c57d41）：d2grid/near/sequence/sequence2/d2ports/talapaint 残余缺口关闭（G-GRID/NEAR/SEQ/SEQ2/PORTS/PAINT）。
- **M5 已达成**（599bc09、70d3b32、1391550）：类型化选项、发布通道、簇标签锚点、图标/表格样式渲染、conventions、profile 矩阵与 perf-baseline 门禁落地；G-INF-01..04 与 G-PROF-01 关闭。
- **M0-M6 全部达成**：37/37 算法注册、16 个 opt-in 特性、oracle 100 夹具 fail=0、SVG 快照 7 项、全部默认与特性测试/门禁通过。
- **M6 已达成**（c7bc4a2）：新增 pivot-mds、maxent-stress、radial-tree、strip-treemap、fm3 与 Barnes-Hut 选项，注册表 37 项。
- **M1（P0）**：Oracle/夹具/CI 基础设施落地（d2 Go harness、elkjs/dagre 脚本、对比规则、门禁扩展）。
- **M2（P1）**：TALA G-TALA-01..09 关闭，oracle 差分与 SVG 快照通过。
- **M3（P2/P3）**：ELK 11 与 dagre 选项/算法对齐，oracle 通过。
- **M4（P4）**：d2grid/near/sequence2/d2ports/talapaint 缺口关闭。
- **M5（P5）**：profile 矩阵、IR 类型化属性/发布通道/渲染器支持关闭。
- **M6（P6）**：注册表外扩展算法族（大图力导向、应力/降维、树/径向/树图变体、一般图正交/边捆绑等）按新增注册项逐个交付。

## 完成定义（每项移植/缺口关闭）

- 注册表/选项/provider 更新并重新生成 schema；特性 opt-in 并可渲染。
- 新增或扩展的针对性测试 + oracle/快照验证；既有测试全绿。
- PLAN.md 对应 G-xx 标注关闭（附 commit/测试名/基线数据）；文档同步。
- clippy（默认与特性）、fmt、drawing-ir、相关 graphviz 套件、ir-schema.sh、oracle gate 全部通过。
