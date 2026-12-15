# C 参考构建 — 钉死配置与复现步骤

graphviz-rs 的兼容性 oracle 是自建 C 参考构建:源码钉在 **graphviz 16.1.3**
(commit `31c6e755eec2dab1fdc048e9ba6b03be920b8e7a`,即 tag `16.1.3` 指向的 commit)。
本文记录确切的构建环境、configure 参数、产物版本,以及 golden 的生成约定。
一键复现:`bash cross-validate/build-ref.sh && bash cross-validate/generate_corpus.sh`。

## 1. 源码获取(Controller Ruling P6)

共享浅克隆 `~/src.svg/graphviz` 被多个并行任务共用,**禁止在其中 checkout tag**。
因此 16.1.3 用一次性 git worktree 构建(不影响共享克隆的检出状态):

```bash
cd ~/src.svg/graphviz
git fetch --depth 1 origin tag 16.1.3
git worktree add ../graphviz-16.1.3 31c6e755eec2dab1fdc048e9ba6b03be920b8e7a
```

- 构建目录:`~/src.svg/graphviz-16.1.3`,可用 `GV_C_REF` 覆盖;共享克隆路径可用 `GV_C` 覆盖。
- `build-ref.sh` 会在 worktree 缺失时自行执行以上两步。
- **浅克隆会破坏版本号探测**:`gen_version.py` 依赖 `git blame`/父提交信息判断 stable;
  depth=1 时它把 16.1.3 误报为 `16.1.4~dev.20261206.1658`,而该字符串会写进 `-V`
  和 `-Tsvg` 输出头部。`build-ref.sh` 因此在浅克隆上先 `git fetch --deepen=60 origin`
  (仅加深历史,不改检出)。加深后 `gen_version.py` 输出 `16.1.3` + 日期 `20261206.1658`
  (日期来自 tag commit 的 committer date,是确定性的,可复现)。
- **漂移核对**(构建后执行,三个文件全部一致才有效):

```bash
diff -r ~/src.svg/graphviz-16.1.3/lib/cdt ~/src.svg/graphviz/lib/cdt
diff ~/src.svg/graphviz-16.1.3/lib/cgraph/scan.l ~/src.svg/graphviz/lib/cgraph/scan.l
diff ~/src.svg/graphviz-16.1.3/lib/common/textspan_lut.c ~/src.svg/graphviz/lib/common/textspan_lut.c
```

  本机结果:`scan.l`、`textspan_lut.c` 完全一致;`lib/cdt` 的 `diff -r` 输出全部为
  "Only in <16.1.3 树>" 的构建产物(`Makefile`、`*.o`、`*.lo`、`.libs`、`.deps`、
  生成的 `cdt.3.pdf`、`libcdt.la`/`libcdt.pc` 等),0 个文件内容不同;`git status
  --porcelain` 仅一条 untracked `debian/graphviz.install`(autogen 生成)。**无漂移。**

## 2. 构建环境

| 项 | 值 |
|---|---|
| OS | Ubuntu 26.04.1 LTS, x86_64, Linux 7.0.0-31-generic |
| cc | gcc (Ubuntu 15.2.0-16ubuntu1) 15.2.0 |
| make | GNU Make 4.4.1 |
| autoconf / automake | 2.72 / 1.18.1 |
| flex / bison | 2.6.4 / 3.8.2 |
| libtoolize | 2.5.4 (Debian-2.5.4-9) |
| python3 / git | 3.14.4 / 2.53.0 |

需要先安装的包:`sudo apt-get install autoconf automake libtool flex bison libgts-dev`
(`autogen.sh` 依赖它们;expat/zlib 用系统自带的即可)。

## 3. configure(最终钉死参数)

`pangocairo` 必须为 no(→ 无 textlayout 插件,文本度量走 gvc 内置估算器,
与本仓库的 textspan LUT 移植对齐)。GTS 必须可用(`libgts-dev`)以启用
`HAVE_GTS`(sfdp prism/三角平滑、多边与端口路由);其余可选插件显式 `no` = 最小可构建集:

```bash
./autogen.sh
./configure --with-pangocairo=no --disable-shared --enable-static \
  --without-x --prefix="$REF_ROOT" \
  --with-rsvg=no --with-gdk=no --with-gdk-pixbuf=no --with-libgd=no \
  --with-webp=no --with-poppler=no --with-ghostscript=no --with-lasi=no \
  --with-glade=no --with-qt=no --with-smyrna=no --with-glut=no \
  --with-gtk=no --with-gtkgl=no --with-gtkglext=no \
  --with-ann=no --with-devil=no --enable-swig=no
make -j"$(nproc)"
make install
```

(`$REF_ROOT` = `cross-validate/ref-root` 解析软链后的绝对路径,见 `build-ref.sh`。
本机环境 rsvg/gdk/libgd/webp/poppler/ghostscript 本来就缺,这里显式写 `no` 是为了让
配置不随环境漂移;swig 关掉避免生成语言绑定。)

## 4. 产物与版本

```console
$ ./ref-root/bin/dot -V
dot - graphviz version 16.1.3 (20261206.1658)
```

- `--disable-shared` 时 autotools 只安装 `dot_static`(所有插件静态内联,
  `DEMAND_LOADING=0`,不需要 `config6` 插件配置)。`build-ref.sh` 额外创建
  `bin/dot -> dot_static` 软链,保持 `dot -V` 的惯例用法;两者行为一致。
- `-V` 输出里的 `(20261206.1658)` 是构建日期,取自 tag commit 的 committer date,
  确定性可复现;graphviz-rs 同样输出该版本与日期串,`-V` 与 `-Tsvg` 头部逐字节一致。

## 5. 估算器(无 textlayout 插件)生效的验证

`dot -v` 打印的插件表里 `textlayout` 一行为空即表示没有文本测量插件,gvc 会退到
`lib/common/textspan_lut.c` 的估算路径(`est_width`):

```console
$ ./ref-root/bin/dot -v -Tsvg corpus/custom/custom-pos-ellipse.gv >/dev/null
Using render: svg:core
Using layout: dot:dot_layout
Demand loading of plugins is disabled.
    render	:  dot dot_json fig json json0 map pic pov ps svg svg_inline tk xdot xdot_json
    layout	:  circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi
    textlayout	:
```

(`textlayout` 行后无任何插件。)`layout` 行同样确认 nop/nop1/nop2 引擎存在。
另可用 `grep -i textlayout <(./ref-root/bin/dot -v -Tcanon any.gv 2>&1)` 快速核对:
只应命中空的表项,不应出现 `textlayout:pango` 之类。

## 6. 语料与 golden 约定(`generate_corpus.sh`)

- **语料**:上游 `graphs/{directed,undirected}/*.gv` 共 61 个平铺拷入 `corpus/`
  (两目录 basename 无冲突);`graphs/large` 在 16.1.3 源树中不存在(旧版本才有,
  内容是独立 tarball),脚本跳过。手写专项在 `corpus/custom/`(源文件入库,
  脚本只校验覆盖清单,不生成)。合计 85 个 ≤ 300,清单在 `corpus.list`
  (每行相对 `cross-validate/` 的路径,`LC_ALL=C` 排序)。
- **手写专项覆盖**(brief Step 2 逐项):空图、单节点、自环、平行边、匿名子图、
  命名嵌套 cluster、record 标签、HTML-like 标签、端口 `a:ne`、UTF-8 名、
  长 ID 引号规则、属性缺省值,另补无向图 `--`。
  额外 11 个 `custom-pos-*.gv` **带 `pos` 属性** + 形状 + 标签 —— 这是对拍 nop
  渲染路径的关键(见下),M0 Task 14 也依赖它们。
- **golden 命令**(每语料文件):

```bash
"$REF" -Tcanon        "$f" > golden/canon/$(basename "$f").canon
"$REF" -Knop1 -Tcanon "$f" > golden/canon/$(basename "$f").nop1.canon   # Task 12 对拍
"$REF" -Knop2 -Tcanon "$f" > golden/canon/$(basename "$f").nop2.canon   # Task 12 对拍
"$REF" -Tdot          "$f" > golden/dot/$(basename "$f").dot.out
"$REF" -Knop1 -Tsvg   "$f" > golden/svg/$(basename "$f").svg
"$REF" -Knop2 -Tsvg   "$f" > golden/svg/$(basename "$f").nop2.svg
"$REF" -Knop1 -Tplain "$f" > golden/plain/$(basename "$f").plain
```

  `-K nop1`/`-K nop2` 拼写与 16.1.3 一致(`dot -Kbogus` 报错列表:
  `circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi`;`nop` 是 `nop1` 的别名)。
- **失败即不落盘**:C 可能先写出部分输出再报错退出,因此脚本把 stdout 写到临时文件,
  仅当退出码为 0 才改名为 golden;失败条目记入 `golden/_meta.txt`(含锚点、参考版本、
  逐条失败原因)。golden 全目录 gitignore,CI 可用同样两脚本再生。

## 7. C 行为事实(移植侧必读)

1. **nop 系引擎要求节点已有 `pos`**。`nop`/`nop1`(= `neato -n1`)与 `nop2`
   (= `neato -n2`)不布局,`lib/neatogen/neatoinit.c` 的 `init_nop()` 对无 `pos`
   节点 `agerrorf("node %s in graph %s has no position\n")` 并以非 0 退出(此时
   stdout 已写出部分头部)。所以 85 个语料中只有 12 个能产出 nop golden
   (11 个带 `pos` 的 custom + `custom-empty.gv` 零节点平凡通过),其余 73 个的
   失败记录在 `golden/_meta.txt`。M0 的 nop SVG/plain 对拍面就是这 12 个;
   M1 起可用 `golden/dot/` + dot 引擎扩展全量对拍。
2. **nop 路径并非“无样条”**:带 `pos` 时 `init_nop()` 会补边样条,
   `-Knop1 -Tplain` 输出里 edge 行含控制点(见 `golden/plain/custom-pos-ellipse.gv.plain`)。
   Task 14「nop 下无样条则不画」的假设不成立,请以 golden 为准。
3. **`-Tcanon` 对空图的形态**:`digraph {}` 输出 `digraph {\n\tnode [label="\\N"];\n}`
   —— 匿名图的 canon 不打印 `""` 名(brief 预期的 `digraph "" {` 与 16.1.3 实际行为不符,
   以 C 实际输出为准)。
4. `-Tsvg` 头部含 `<!-- Generated by graphviz version 16.1.3 (20261206.1658) -->`;
   graphviz-rs 同样输出该版本串与日期,原始字节对拍即一致。

## 8. 目录约定

```
cross-validate/
├── SETUP.md            # 本文
├── build-ref.sh        # 构建入口(P6 worktree 方式;GV_C_REF/GV_C 可覆盖)
├── generate_corpus.sh  # 语料 + corpus.list + golden(+ _meta)生成;--golden-only 可只再生 golden
├── corpus.list         # 85 行语料清单(入库)
├── corpus/             # 语料(入库):上游 61 + custom 24
├── golden/             # C 真值(gitignore):canon/ dot/ svg/ plain/ + _meta.txt
└── ref-root/           # C 安装根(gitignore):bin/dot(→dot_static) lib include
```
