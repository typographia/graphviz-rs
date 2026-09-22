# graphviz-rs 设计规格

- 日期:2026-09-22
- 状态:已终审待实施(终审通过后进入 writing-plans)
- 上游锚点:Graphviz **16.1.0**,tag `16.1.0`,commit `e41c710710be080ad37af1b51c6e2f8beffa9ee5`(gitlab.com/graphviz/graphviz)
- 参考结构:`~/src.note/cardnote/crates/d2-rs`(workspace 组织、cross-validate 方法论、wasm profile)、`~/src.svg/layout`(nadavrot/layout,Rust 图渲染先行案例)
- C 参考源码:`~/src.svg/graphviz`(主干克隆,M0 起切至 16.1.0 tag)

## 0 决策记录

| # | 决策 | 内容 |
|---|---|---|
| D1 | 范围 | 全部 8 个布局引擎:dot、neato、fdp、sfdp、twopi、circo、osage、patchwork,另含 nop1/nop2 |
| D2 | 位置 | `/home/nzinfo/src.svg/graphviz-rs/`,独立 workspace;后续并入 cardnote/crates |
| D3 | 兼容基准 | 名义字节级:SVG 结构/属性序/转义/数值文本形态完全复刻;坐标计算允许 ε 浮点误差(默认 0.25pt 绝对值) |
| D4 | 移植策略 | B:算法级、惯用 Rust 重写。C 源码为行为 oracle;算法阶段顺序、枚举顺序、tie-break 语义必须对齐 C |
| D5 | 输出模型 | 双层:RichResult(结构化丰富结果)+ compat 投影(确定性序列化,CLI `-Tsvg` 默认走此路径) |
| D6 | 文本测量 | 移植 `textspan_lut.c` ASCII 宽度表(含 >127 fallback 语义);CJK 不在本项目范围 |
| D7 | 渲染格式 | SVG 为产品路径;`-Tplain`/`-Tcanon`/`-Tdot` 作为测试基建;无 png/pdf/ps |
| D8 | 目标平台 | 原生 + web/wasm;wasm 体积优先(profile 同 d2-rs) |

## 1 目标与非目标

### 目标

- `dot` CLI 的行为兼容移植:读 DOT 语言,`-K<engine>` 全引擎,`-T{svg,plain,canon,dot,json}`,`-G/-N/-E` 属性注入,输出与自建 C 参考构建满足 D3 基准
- lib API:`layout(text, opts) -> RichResult`;`RichResult::to_svg_compat() / to_plain() / to_canon() / to_json()`
- wasm API:同 lib 的 `convert`,供 TS 消费层使用
- 确定性:同输入必同输出(无 HashMap 迭代序泄漏)

### 非目标

- CJK/中文排版(其他项目已探索方案,经 rich 层接入)
- png/pdf/ps 等渲染格式;svg2png 由下游模块负责
- gvpr、gvedit、smyrna、mingle、edgepaint 等 dot 管道之外的工具
- 与官方发行版构建(pango 文本测量)字节一致——真值仅以自建参考构建为准

## 2 总体架构

```
DOT 文本 → cgraph(词法/语法→图模型+属性)
        → gvc(属性声明/默认值/作业上下文)
        → 引擎布局(-K 选择;纯 f64;阶段与枚举序对齐 C)
        → RichResult
             ├─ 图元流:begin_graph/node/ellipse/bezier/textspan/polygon+样式,f64 坐标
             ├─ 布局数据:节点坐标尺寸、rank、端口、样条控制点
             └─ 阶段调试:rank 解、mincross 轮次与交叉计数、simplex 迭代量
        → 出口
             ├─ compat 投影(纯函数):fmt.rs(glibc 兼容浮点格式化)+ svg.c 语义 → 字节流
             └─ rich:lib/wasm 结构化 API、-Tjson
```

要点:

- **compat 投影是唯一 SVG 产生者**。CLI `-Tsvg` 即 compat,不存在第二种 SVG 形态;数值通过 fmt.rs 按 C 的 printf 精度规范输出,保证数值相等 ⇒ 字节相等
- **ε 只容忍数值漂移,不容忍定性分叉**(交叉数不同、节点换位等)。防线在 D4 的枚举序/tie-break 对齐,不在比较器
- cdt(C 字典容器)不移植;以有序结构(BTreeMap/索引向量)复刻 cgraph 语义要求的**确定性枚举序**(M0 以 nop/canon 全等验证该假设)

## 3 Workspace 结构

```
/home/nzinfo/src.svg/graphviz-rs/
├── Cargo.toml            # workspace: members = ["graphviz", "web"]
│                         # [profile.release] opt-level="z", lto=true, codegen-units=1, strip=true
├── graphviz/             # 主 crate "graphviz-rs",lib + bin "dot",edition 2024,EPL-2.0
│   ├── Cargo.toml        # [package.metadata.upstream] project/repo/tag/commit(见文首锚点)
│   ├── src/
│   │   ├── bin/dot.rs    # CLI:参数兼容 dot(-K/-T/-G/-N/-E/-n/-o 等)
│   │   ├── cgraph/       # 图模型、DOT lexer/parser(bison 文法→手写递归下降)、属性读写
│   │   ├── gvc/          # 内建属性声明、默认值、job 生命周期
│   │   ├── common/       # textspan_lut、shapes(node 形状)、utils、HTML-like 标签(lib/label)
│   │   ├── engines/
│   │   │   ├── dotgen/   # rank/mincross/position/splines/cluster/compound/class1..2/acyclic/decomp/conc
│   │   │   ├── neatogen/ # stress majorization、KK、adaptive;fdpgen、sfdpgen 作为子模块组
│   │   │   └── small/    # twopigen、circogen、osage、patchwork
│   │   ├── support/      # pack、pathplan、sparse、ortho、vpsc、rbtree、util(agxbuf 等)
│   │   ├── render/       # compat 序列化:svg.rs、plain.rs、canon.rs、dotfmt.rs、fmt.rs(glibc 浮点)
│   │   └── rich/         # RichResult IR;JSON 序列化(feature "json",optional serde,照 dagro)
│   └── tests/            # 集成测试(语料子集快速回归)
├── web/                  # crate "graphviz-rs-web":cdylib+rlib,wasm-bindgen
│                         # convert(text, opts) -> {svg|json};wasm-opt 同 d2-rs web
└── cross-validate/       # 非 crate:基础设施(见 §6)
```

## 4 兼容性定义(D3 的精确化)

- **真值来源**:自建 C 参考构建。源码 16.1.0,configure 关闭 pango 系文本测量(具体开关由 M0 钉死并写入 cross-validate/SETUP.md,构建脚本固定、可复现)
- **字节相等**要求:元素/属性顺序、转义与实体、数值的 printf 文本形态(如 `%.2f` 位数、`%g` 短形态)
- **ε 容差**:坐标与尺寸默认 0.25pt 绝对值;strict 模式 ε=0;`-Tcanon`/`-Tdot`/nop 模式恒为 ε=0(它们不经过布局浮点路径)
- **fmt.rs**:纯 Rust 实现 glibc `snprintf` 的 `%f/%e/%g` 族舍入(含 half-even 边界),property test 对拍 C;不依赖 libc(wasm 可用)
- 比较器:cross-validate diff runner 将 SVG 规范化为「结构 token 流 + 数值槽」,结构 token 严格相等,数值槽按 ε 判等

## 5 移植映射与规模基线(C 行数为 16.1.0 实测)

| C 源 | 行数 | Rust 模块 | 里程碑 |
|---|---|---|---|
| lib/cgraph + lib/cdt + parser | 8,167 | cgraph/ | M0 |
| lib/common 子集 + lib/label | ~17,000(全集 26,249+1,746,dot 路径取子集) | common/ | M0–M1 |
| lib/gvc 子集 + cmd/dot | ~3,500(全集 6,281+124) | gvc/ + bin | M0 |
| plugin/core svg 渲染器 + xdot | ~2,700 | render/ | M0 |
| lib/dotgen | 9,547 | engines/dotgen/ | M1 |
| lib/pathplan + lib/sparse | 14,592 | support/ | M1 |
| lib/pack | 1,939 | support/ | M1/M3 |
| lib/neatogen + fdpgen + sfdpgen + ortho + vpsc | 29,052 | engines/neatogen/ + support/ortho,vpsc | M2 |
| twopigen/circogen/osage/patchwork | 3,949 | engines/small/ | M3 |
| **合计(非重叠)** | **~90k** | | |

不移植:lib/ast、lib/expr、lib/gvpr、lib/mingle、lib/edgepaint、lib/topfish、lib/glcomp、smyrna/gvedit(gvpr 家族与 GUI,不在 dot 管道)。

## 6 里程碑与验收

| 阶段 | 内容 | 验收 | 估时(单人全职) |
|---|---|---|---|
| **M0 地基** | workspace+CLI;graphviz/ 骨架;cgraph+parser;`-Tcanon`/`-Tdot`;fmt.rs+property test;textspan_lut;C 参考构建钉配置;语料生成;diff runner;SVG 渲染器;**nop1/nop2** | nop 与 canon:ε=0 全量全等;fmt property test 全绿 | 3–4 周 |
| **M1 dot** | dotgen 全管道 + pathplan/sparse + cluster/compound + HTML-like 标签 | 官方 graphs/ 语料 dot 子集 SVG ε-diff ≥99%,白名单冻结只减不增 | 6–10 周 |
| **M2 force 系** | neatogen(+fdp、sfdp)、ortho/vpsc | 同上,覆盖 force 语料 | 6–9 周 |
| **M3 小引擎** | twopi/circo/osage/patchwork、pack 全路径、收尾 | 全 8 引擎语料通过;rich/wasm API 冻结 v0.1 | 2–3 周 |

总估 17–26 周;M1 结束即主力可用(dot 语料)。

## 7 测试基建(cross-validate/)

```
cross-validate/
├── SETUP.md               # C 参考构建的钉死配置与构建脚本(可复现)
├── build-ref.sh           # 取 16.1.0 源码、configure(无 pango 系)、make、安装到本目录
├── generate_corpus.(sh/rs)# 用 C ref 跑语料 → golden/(逐引擎目录 + _meta 记录锚点与配置)
├── corpus/                # 语料:graphviz 仓库 graphs/ 全集 + 自造逐引擎专项(小/空图/自环/平行边/cluster 嵌套/record 与 HTML 标签/端口)
├── golden/                # C 输出真值(svg/plain/canon)
├── run_diff.rs            # ε-结构 diff runner;白名单 whitelist.toml(冻结;移除需 PR 说明)
└── instrument/            # C 侧插桩补丁:导出 rank 解/mincross 计数/simplex 中间量(分阶段 oracle)
```

- 分阶段 oracle:Rust 各引擎按阶段对拍 C 中间量,是策略 B 下定位定性偏差的主手段
- CI:语料通过率、白名单长度只减不增、fmt property test、wasm 构建与体积预算(M3 定阈值)

## 8 风险与对策

| 风险 | 对策 |
|---|---|
| 定性分叉(枚举序/tie-break 不一致 → 布局分叉,ε 管不住) | D4 语义对齐;M0 首先验证枚举序假设;分阶段 oracle 快速定位 |
| cdt/cgraph 遍历序复刻失真 | nop/canon ε=0 全等是 M0 硬验收,不过不放行 |
| glibc 浮点文本形态差异 | fmt.rs property test 对拍;盘点 svg.c/plain 全部 printf 调用点(M0 任务) |
| 参考构建配置漂移 | build-ref.sh 钉死、SETUP.md 记录、golden/_meta 记录 |
| sparse/voronoi(样条路由底层数值)规模超预期 | M1 允许先以折线样条放行语料子集,voronoi 完成后收紧;白名单管理 |
| 上游演进 | 锚定 16.1.0;后续 release 按增量跟随(单独计划) |

## 9 许可证

上游 Graphviz 为 EPL-2.0。本项目读取其源码进行行为移植,视为衍生,主 crate 与 web crate 一律 **EPL-2.0**。

## 10 开放验证点(M0 内闭环,非设计缺口)

1. C 参考构建的精确 configure 参数(目标:SVG 渲染器可用 + 文本测量走 textspan_lut 估算器)
2. cgraph 枚举序的确定性复刻方式(哈希函数与桶序的等价 Rust 表达)
3. svg.c/plain 输出中 printf 格式符全集盘点 → fmt.rs 覆盖清单
