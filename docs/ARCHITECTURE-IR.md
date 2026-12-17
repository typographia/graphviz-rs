# 目标架构：core / engine / render 与 laid-out IR

> 状态：长期目标架构（2026-12-17 确认）。当前仓库已完成 Phase 1 的
> Cargo feature 拆分（见 README "Feature split"）；Phase 2 起按本文
> 的 IR 边界迁移，最终支持其他 text2graph 前端和 PPT DrawingML 等
> 渲染后端。

## 1. 分层与数据流

```
text / markup 前端              parse / normalize        core
  DOT / GV  ───────────────┐
  Mermaid / PlantUML / ... ─┼──►  GraphIR（规范化图模型）
  PPT DrawingML (import) ───┘              │
                                           ▼
                                 engine：只做布局，只回传几何
                                           │
                                           ▼
                                  LayoutIR（laid-out IR）
                        节点几何 / 边样条 / 簇 bb / 标签锚点 / 页面
                                           │
                                           ▼
                 render：只接收 laid-out IR，不依赖 parser/engine
                     ├─ SVG / DOT / plain / JSON / xdot / ...
                     ├─ PPT DrawingML (DrawingML XML / pptx)
                     └─ 其他图形后端（同构 DrawIR → backend）
```

核心原则：

1. **core 只解析/规范化**：不包含布局算法，也不绑定具体输出格式；
   前端把 DOT 或其他 text2graph 语法解析为统一的 `GraphIR`。
2. **engine 只回传几何**：输入 `GraphIR`，输出 `LayoutIR`
   （节点中心/包围盒、边 Bezier 样条、簇包围盒、标签位置与尺寸、
   画布 bb/viewport），不接触 render、不写文件、不依赖格式枚举。
3. **render 只接收 laid-out IR**：消费 `LayoutIR`（及其样式/标签
   属性）生成目标产物；PPT DrawingML 只是其中一个 render 后端。
4. **同构 (isomorphism)**：不同前端共享 `GraphIR`，不同后端共享
   `LayoutIR`/`DrawIR`；新增 text2graph 前端或 DrawingML 后端不需要
   修改 engine。

## 2. 三阶段 IR

### GraphIR（前端 → core）

- 节点、边、子图/簇、层级与顺序、属性表、标签（纯文本/HTML/record）、
  端口/compass、样式（fill/color/pen/arrowhead/font）、布局约束
  （rank/same/constraint/weight/pos/pin）、画布/页面属性。
- 保留 Graphviz 的字节兼容语义所需细节（属性默认值、顺序、HTML
  label 结构、数字/字符串 spelling）。
- 其他 text2graph 前端只需产出同一 `GraphIR`；无法表达的特性在
  normalize 阶段显式降级/报错，而不是偷偷丢弃。

### LayoutIR（engine → render）

- 节点：center/coord、width/height、shape/geometry、record rects、
  polygon vertices、xlabel/anchor。
- 边：Bezier 列表与箭头端（sflag/eflag/sp/ep）、
  edge/head/tail/xlabel 位置与 set 标志。
- 图/簇：cluster path、cluster bb、cluster label pos/dimen、
  root label、页面 bb、viewport/zoom/rotation。
- 可选诊断/错误列表；不包含渲染格式、不包含输出字节。

### DrawIR（render 内部可选共享层）

- 面向矢量后端的统一 drawing primitive：text run、ellipse、polygon、
  polyline、bezier、image、clip/transform、style/paint。
- 现有 `rich` 模块已接近这一形态（`Prim`/`Paint`/`Pen`）；
  Phase 2 将其抽成不依赖 Graph 的 `DrawIR`，让 SVG、DrawingML、
  PDF/fig/pov/pic 等后端同构渲染。

## 3. DrawingML / PPT 后端方向

- 目标：把 `LayoutIR` → `DrawIR` → DrawingML（`a:` / `p:`
  XML，坐标单位 EMU：1 pt = 12700 EMU 等）映射为独立 render 插件。
- 共享绘制语义：shape/text/line/bezier/gradient/arrow/group/cluster，
  映射到 `p:sp` / `p:cxnSp` / `a:ln` / `a:custGeom` / `a:blip`。
- 保持不依赖 Graphviz 内部类型，便于被其他 engine/frontend 复用；
  PPT 导入方向也可以把 DrawingML 解析回 `GraphIR`（显式标注为
  lossy/结构化子集）。

## 4. 与 Phase 1 feature 拆分的关系

Phase 1 先落地编译面边界：

| 层 | 当前 feature / 边界 |
|---|---|
| core + 解析 | 常驻库；`core` profile |
| 布局引擎 | `layout-dot`（已拆开，先不进 core）、`layout-neato`、`layout-fdp`、`layout-sfdp`、`layout-twopi`、`layout-circo`、`layout-osage`、`layout-patchwork` |
| 渲染器 | core：canon/dot/gv/plain/svg（rich）/json/xdot；`render-extra`：fig/pic/pov/tk/map |
| CLI 工具 | `tool-gvgen` / `tool-ccomps` / `tool-edgepaint` / `tool-gvmap`（`tools`） |

Phase 1 仍是现有 `Graph`/`Layout` 结构的编译期裁剪：engine 仍读写
`Graph.layout`，render 仍读取 `Graph + Layout`。Phase 2 才把
`GraphIR` / `LayoutIR` / `DrawIR` 抽成独立 crate 与显式 DTO，并让
wasm 侧模块只通过 IR envelope 通信（参考 rtcl 的侧模块 ABI 思路）。
dot 在当前 feature 图中是独立 `layout-dot`；后续若确定作为默认
必备引擎，可将其并入 `core` 或由 `full`/默认 profile 默认启用。

