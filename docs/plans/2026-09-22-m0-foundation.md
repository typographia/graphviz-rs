# graphviz-rs M0(地基)Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 搭起 graphviz-rs 的地基:workspace + `dot` CLI、cgraph 模型与 DOT 解析、canon/dot 写出、glibc 兼容浮点格式化、textspan LUT、C 参考构建与 ε-diff 基建、nop 模式下的 SVG/plain 渲染——验收为 nop 与 canon 输出和 C 参考构建 ε=0 全等。

**Architecture:** 三目录 workspace(`graphviz/` 主 crate lib+bin、`web/` wasm、`cross-validate/` 非 crate 基建),移植策略 B(算法级、惯用 Rust),数据双层(RichResult → compat 投影)。C 源码(16.1.0,`~/src.svg/graphviz`,tag commit `e41c710710be080ad37af1b51c6e2f8beffa9ee5`)是唯一行为真值。

**Tech Stack:** Rust edition 2024、零运行时依赖(optional serde/json);C 侧工具链仅用于参考构建与对拍(gcc/autogen);wasm-bindgen 0.2(web crate)。

**Spec:** `docs/specs/2026-09-22-graphviz-rs-design.md`

## Global Constraints

- 上游锚点:graphviz **16.1.0**,commit `e41c710710be080ad37af1b51c6e2f8beffa9ee5`;C 参考源码在 `~/src.svg/graphviz`(任务里称 `$GV_C`)
- 参考构建 configure 核心开关:`--with-pangocairo=no`(文本测量走 `textspan_lut.c` 估算器);其余开关钉死进 `cross-validate/SETUP.md`
- 主 crate:package 名 `graphviz-rs`,`[lib] name = "graphviz"`,`[[bin]] name = "dot"`;license EPL-2.0;edition 2024
- workspace `[profile.release]`:opt-level="z", lto=true, codegen-units=1, strip=true
- graphviz crate 在 M0 **零运行时依赖**(dev-dependencies 与 optional serde 除外)
- 所有对拍测试在无 C 工具链时**跳过并打印提示**,不得失败(输出形如 `cc not found, skipping C-harness test`)
- 确定性禁令:任何输出路径不得迭代 `std::collections::HashMap`/`HashSet`;顺序一律来自本计划定义的有序结构
- 浮点文本形态:一律经 `render::fmt`,禁止 `format!("{}", f64)`/`{:.*}` 直接进输出
- 里程碑验收(M0):nop 与 canon 在全部语料上 ε=0 全等;fmt property test 全绿
- 提交信息带 `Co-Authored-By: Claude Code <noreply@anthropic.com>`

---

### Task 1: Workspace 骨架与 `dot -V`

**Files:**
- Create: `Cargo.toml`、`.gitignore`、`graphviz/Cargo.toml`、`graphviz/src/lib.rs`、`graphviz/src/bin/dot.rs`、`graphviz/src/cli.rs`、`web/Cargo.toml`、`web/src/lib.rs`、`cross-validate/.gitkeep`

**Interfaces:**
- Produces: `graphviz::run(argv: Vec<String>) -> i32`(CLI 入口,后续任务扩展);`graphviz::VERSION: &str = "16.1.0"`

- [ ] **Step 1: 建 workspace 与两个 crate 的最小骨架**

`Cargo.toml`:

```toml
# graphviz-rs workspace(spec 2026-09-22 §3)。graphviz 主 crate + web wasm 组件;
# cross-validate/ 为非 crate 基建目录。
[workspace]
resolver = "2"
members = ["graphviz", "web"]

[workspace.package]
edition = "2024"
license = "EPL-2.0"
authors = ["kookyleo <kookyleo@gmail.com>"]

# wasm 尺寸取向(沿 d2-rs profile)
[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
strip = true
```

`graphviz/Cargo.toml`:

```toml
[package]
name = "graphviz-rs"
version = "0.1.0"
edition.workspace = true
license.workspace = true
authors.workspace = true
description = "Pure-Rust port of Graphviz (dot CLI + lib), byte-compatible via compat projection"
repository = "https://github.com/Actrium/supramark"

[package.metadata.upstream]
project = "graphviz"
repository = "https://gitlab.com/graphviz/graphviz"
version = "16.1.0"
tag = "16.1.0"
commit = "e41c710710be080ad37af1b51c6e2f8beffa9ee5"

[lib]
name = "graphviz"

[[bin]]
name = "dot"
path = "src/bin/dot.rs"
```

`web/Cargo.toml`:`crate-type = ["cdylib", "rlib"]`,依赖 `wasm-bindgen = "0.2"` 与 `graphviz-rs = { path = "../graphviz" }`, `[package.metadata.wasm-pack.profile.release] wasm-opt = ["-O", "--enable-bulk-memory", "--enable-nontrapping-float-to-int"]`。`web/src/lib.rs` 先放空 `wasm-bindgen` 占位(编译即可,Task 16 实现)。

`graphviz/src/lib.rs`:

```rust
pub mod cli;
pub const VERSION: &str = "16.1.0";
pub fn run(argv: Vec<String>) -> i32 { cli::run(argv) }
```

`graphviz/src/cli.rs`(本任务只实现 `-V`):解析到 `-V` 时向 **stderr** 打印 `dot - graphviz version 16.1.0`(对照 C:`$GV_C/cmd/dot` 行为)并返回 0;无参数且无 stdin 文件时同 C 打印 usage 到 stderr 返回 1。

`graphviz/src/bin/dot.rs`:

```rust
fn main() { std::process::exit(graphviz::run(std::env::args().collect())); }
```

- [ ] **Step 2: 测试**

`graphviz/tests/cli.rs`:

```rust
#[test]
fn version_flag_matches_c() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg("-V").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stderr),
               "dot - graphviz version 16.1.0\n");
}
```

- [ ] **Step 3: `cargo build && cargo test -p graphviz-rs` 通过;`cargo build -p graphviz-rs-web --target wasm32-unknown-unknown` 通过(未装 target 则跳过并记录)**

- [ ] **Step 4: Commit** `feat: workspace skeleton + dot -V`

---

### Task 2: CLI 参数解析(getopt 兼容子集)

**Files:**
- Modify: `graphviz/src/cli.rs`
- Test: `graphviz/tests/cli.rs`

**Interfaces:**
- Produces: `pub struct Options { pub engine: Option<String>, pub format: String, pub graph_attrs: Vec<(String,String)>, pub node_attrs: Vec<(String,String)>, pub edge_attrs: Vec<(String,String)>, pub no_layout: u8, pub outfile: Option<String>, pub files: Vec<String>, pub verbose: bool }`,`pub fn parse_args(argv: &[String]) -> Result<Options, String>`
- 语义来源:`$GV_C/lib/gvc/gvc.c:gvParseArgs` 与 `lib/common/timing.c` 附近 getopt 串;支持:`-T<fmt>`/`-T <fmt>`、`-K<eng>`、`-Gk=v`(值可省)、`-Nk=v`、`-Ek=v`、`-n[0-9]?`、`-y`、`-o<file>`/`-o <file>`、`-V`、`-v`、`-q`;`--` 终止选项;非选项参数为输入文件

- [ ] **Step 1: 失败测试**(放进 `tests/cli.rs`,覆盖:`-Tsvg`、`-T canon`、`-Kneato`、`-Gsize=1,2`、`-Gdpi`(无值→"")、`-n2`→no_layout=2、`-n`→1、`-oout.svg`、`--` 后文件、多个文件聚合、未知选项报错文本含 `Usage:`)

- [ ] **Step 2: 跑测试确认失败**(模块未实现)

- [ ] **Step 3: 实现 `parse_args`**(手写循环,单字符选项聚合如 `-vy` 也支持;对照 C getopt 行为)

- [ ] **Step 4: 测试通过**

- [ ] **Step 5: Commit** `feat: dot CLI argument parsing`

---

### Task 3: C 参考构建 + 语料 + golden 生成

**Files:**
- Create: `cross-validate/SETUP.md`、`cross-validate/build-ref.sh`、`cross-validate/corpus.list`、`cross-validate/generate_corpus.sh`
- Create: `cross-validate/c_harness/fmt_harness.c`(Task 4 用)、`cross-validate/c_harness/cdt_order.c`(Task 6 用)

**Interfaces:**
- Produces: `cross-validate/ref-root/`(C 安装根,gitignore);`cross-validate/corpus/`(语料副本,提交);`cross-validate/golden/{canon,dot,svg,plain}/`(真值,gitignore,CI 再生);`cross-validate/corpus.list`(语料相对路径清单,提交)

- [ ] **Step 1: `build-ref.sh`**

```bash
#!/usr/bin/env bash
# C 参考构建(spec §4/§7)。钉死配置,产物仅本目录。
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
GV_C="${GV_C:-$HOME/src.svg/graphviz}"
VER=16.1.0 COMMIT=e41c710710be080ad37af1b51c6e2f8beffa9ee5
cd "$GV_C"
git fetch --depth 1 origin tag "$VER" 2>/dev/null || true
git -c advice.detachedHead=false checkout "$COMMIT"
./autogen.sh
./configure --with-pangocairo=no --disable-shared --enable-static \
  --without-x --prefix="$HERE/ref-root"
make -j"$(nproc)" && make install
"$HERE/ref-root/bin/dot" -V  # 预期输出 dot - graphviz version 16.1.0
```

若 configure 因可选依赖(rsvg/gdk/webp 等)探测失败,在 SETUP.md 记录追加的 `--without-*` 开关——原则:**pangocairo 必须为 no**,其余以最小可构建为准。SETUP.md 写明:构建环境、全部 configure 参数、`dot -V` 输出、验证估算器生效的方法(`dot -V -v 2>&1 | grep -i textlayout` 显示无 textlayout 插件,或跑 `fontname` 解析日志)。

- [ ] **Step 2: 选语料**

`generate_corpus.sh`:从 `$GV_C/graphs/{directed,undirected,large}` 拷贝全部 `.gv` 到 `corpus/`,再叠加自造专项 `corpus/custom/`(手写最小图,逐个覆盖:空图 `digraph {}`、单节点、自环、平行边、匿名子图、命名嵌套 cluster、record 标签、HTML-like 标签、端口 `a:ne`、UTF-8 名、长 ID 引号规则、属性缺省值)。`corpus.list` = 最终清单(每行 `corpus/` 相对路径)。规模控制在 ≤300 个(M0 语料,custom 必须全含)。

- [ ] **Step 3: golden 生成**

```bash
# generate_corpus.sh 尾部
REF="$HERE/ref-root/bin/dot"
while IFS= read -r f; do
  "$REF" -Tcanon "$f" > "$HERE/golden/canon/$(basename "$f").canon"
  "$REF" -Tdot    "$f" > "$HERE/golden/dot/$(basename "$f").dot.out"
  "$REF" -Knop1 -Tsvg   "$f" > "$HERE/golden/svg/$(basename "$f").svg"
  "$REF" -Knop2 -Tsvg   "$f" > "$HERE/golden/svg/$(basename "$f").nop2.svg"
  "$REF" -Knop1 -Tplain "$f" > "$HERE/golden/plain/$(basename "$f").plain"
done < "$HERE/corpus.list"
```

- [ ] **Step 4: 验收**:`golden/` 四目录非空;`head golden/canon/custom-empty.gv.canon` 输出 `digraph "" {` 形态合理;`.gitignore` 加 `cross-validate/ref-root/`、`cross-validate/golden/`

- [ ] **Step 5: Commit** `build: cross-validate reference build + corpus + golden generation`

---

### Task 4: fmt.rs — glibc 兼容 `%.*f`

**Files:**
- Create: `graphviz/src/render/mod.rs`、`graphviz/src/render/fmt.rs`
- Create: `cross-validate/c_harness/fmt_harness.c`(内容见下)
- Test: `graphviz/tests/fmt_c.rs`、`graphviz/src/render/fmt.rs` 内单元测试

**Interfaces:**
- Produces: `pub fn fmt_f(v: f64, prec: usize) -> String`(`%.*f` 语义:舍入 half-even,由二进制精确值出发);`pub fn fmt_d(v: i64) -> String`(便捷)
- 后续任务禁止在输出路径用 Rust 原生浮点格式化(Global Constraints)

- [ ] **Step 1: C harness**

`cross-validate/c_harness/fmt_harness.c`:

```c
#include <stdio.h>
#include <stdlib.h>
// 用法: fmt_harness f|e|g prec v1 v2 ...  → 每行一个结果
int main(int argc, char **argv) {
    int prec = atoi(argv[2]);
    char spec[8];
    snprintf(spec, sizeof spec, "%%.%d%s", prec, argv[1]);
    for (int i = 3; i < argc; i++)
        printf(spec, strtod(argv[i], NULL));
    return 0;
}
```

- [ ] **Step 2: 失败测试**(先定已知值,后 property)

单元(精确二进制已知的 half-even 案例):`fmt_f(0.5,0)=="0"`、`fmt_f(1.5,0)=="2"`、`fmt_f(2.5,0)=="2"`、`fmt_f(0.125,2)=="0.12"`、`fmt_f(-0.125,2)=="-0.12"`、`fmt_f(0.0,3)=="0.000"`、`fmt_f(-0.0,1)=="-0.0"`、`fmt_f(72.0,2)=="72.00"`、`fmt_f(1e17,0)=="100000000000000000"`。

集成 `tests/fmt_c.rs`:用 `std::process::Command` 调 `cc` 现编译 harness(无 cc 则跳过),对 ~200 个随机 f64(`rand` 不引入,用线性同余自造 + 边界值集合:0、±denormal、±1e300、0.5 的各次幂邻域)× prec∈{0,2,3,6} 逐个断言与 C 输出字节相等。

- [ ] **Step 3: 跑测试确认失败**

- [ ] **Step 4: 实现**

核心算法(`%.*f`):`v = m * 2^e`(IEEE754 尾数/指数,`m: i128`,`e: i32`)。目标小数位 `p`:
- `s = m * 5^p`(u128 大数,`p ≤ 17` 时 53+3.3*17≈110 bit 放得下;否则 Vec<u32> 十进制大数,但本计划 prec ≤ 9,取 u128 路径并 `debug_assert!(p<=20)`)
- 若 `e + p >= 0`:`scaled = s << (e+p)`,`den = 1`;否则 `scaled = s >> (-e-p)` 且记录移出的低位 `rem_bits` 与 `den_shift = -e-p`(余数 = 移出部分 / 2^den_shift)
- 舍入:`r = 余数 * 2` 与 `1`(即 2^den_shift)比较:大于则进位;等于(half)时看 `scaled` 最低位,奇进偶舍;进位用十进制字符串进位实现(先转十进制字符串再舍入亦可:`scaled_str` + `rem` 判定后修字符串)
- 负号、零、inf/nan 走 C 语义(`inf`/`-inf`/`nan`/`-nan`,SVG 路径不应出现,debug_assert)
- 十进制转换:`scaled` 的 u128 → String(自写,不用 `format!` 也行,但整数 `format!` 与 C `%d` 无舍入差异,允许 `format!("{}", u128)` 用于整数位——**仅整数**,浮点禁令不涉及)

- [ ] **Step 5: 测试通过(含 property 全绿)**

- [ ] **Step 6: Commit** `feat: glibc-compatible %.*f formatter`

---

### Task 5: fmt.rs — `%.*e` 与 `%.*g`

**Files:**
- Modify: `graphviz/src/render/fmt.rs`
- Test: 同 Task 4 两个文件

**Interfaces:**
- Produces: `pub fn fmt_e(v: f64, prec: usize) -> String`(指数 ≥100 时 C 输出**三位**指数,如 `1e+100`;`prec` 为小数位数);`pub fn fmt_g(v: f64, prec: usize) -> String`(`%g` 规则:P=prec 有效数字;按舍入后的十进制指数 X:`X>=-4 && X<P` 用 `%f` 精度 `P-1-X` 再**去尾零**;否则 `%e` 精度 `P-1` 去尾零;`prec==0` 视作 1)

- [ ] **Step 1: 失败测试**:已知值(`fmt_g(100000.0,6)=="100000"`、`fmt_g(1000000.0,6)=="1e+06"`、`fmt_g(0.0001,6)=="0.0001"`、`fmt_g(0.00001,6)=="1e-05"`、`fmt_e(0.0,0)=="0e+00"`、`fmt_g(256.5,4)` 对照 C)+ property(随机值 × `%e` prec∈{0,2,6}、`%g` prec∈{1,2,6,9})

- [ ] **Step 2-4: 失败 → 实现(复用 Task 4 的十进制展开做有效数字舍入)→ 通过**

- [ ] **Step 5: Commit** `feat: %e/%g formatters`

---

### Task 6: cdt.rs — dtstrhash 与确定性字典

**Files:**
- Create: `graphviz/src/cdt.rs`
- Create: `cross-validate/c_harness/cdt_order.c`
- Test: `graphviz/tests/cdt_c.rs`

**Interfaces:**
- Produces: `pub fn dtstrhash(s: &[u8]) -> u32`;`pub struct Dict<T>`:`new()/len()/insert(key,&str,val)->Option<T>/get(&str)->Option<&T>/contains_key/remove/iter() -> impl Iterator<Item=(&str,&T)>`
- `iter()` 顺序 = cdt 哈希桶遍历序(本任务钉死并测试)
- 后续 cgraph 的节点表/边表/子图表一律用 `Dict`

- [ ] **Step 1: C harness(枚举序真值)**

```c
// cdt_order.c: 读 stdin 每行一个 key,按 cgraph 同款 disc 建 dict,输出遍历序
#include <cdt/cdt.h>
#include <stdio.h>
#include <string.h>
static unsigned hashf(Dt_t*, void*key, Dt_disc_t*){ return dtstrhash(key, -1); }
int main(void) {
    Dt_disc_t disc = {.keyf = NULL, .size = -1, .hashf = hashf};
    Dt_t *d = dtopen(&disc, Dtset);
    char line[256];
    while (fgets(line, sizeof line, stdin)) {
        line[strcspn(line, "\n")] = 0;
        dtinsert(d, strdup(line));
    }
    for (void *k = dtfirst(d); k; k = dtnext(d, k)) puts((char*)k);
    return 0;
}
```

编译时 include/library 路径指向 `cross-validate/ref-root` 安装头(即 C graphviz 自带 cdt)。

- [ ] **Step 2: 失败测试**:固定 key 集(含空串、单字符、长串、hash 碰撞对——测试里先用 Rust 版哈希找两 key 同桶)断言 `Dict::iter` 序 == harness 输出;再对 100 个合成 key(自造 LCG 生成)同样对拍

- [ ] **Step 3: 实现**

`dtstrhash` 照抄语义(源:`$GV_C/lib/cdt/dtstrhash.c`):

```rust
pub const DT_PRIME: u32 = 17109811;
pub fn dtstrhash(s: &[u8]) -> u32 {
    let n = s.len();
    let mut h: u32 = 0;
    let mut i = 0;
    while i + 1 < n { h = h.wrapping_add(((s[i] as u32) << 8) | s[i+1] as u32).wrapping_mul(DT_PRIME); i += 2; }
    // 尾部单字节与 n<=0 分支按 C:逐对推进,最后可能剩一个字节
    if i < n { h = h.wrapping_add((s[i] as u32) << 8).wrapping_mul(DT_PRIME); }
    h.wrapping_add(n as u32).wrapping_mul(DT_PRIME)
}
```

⚠️ 注意 C 的 n<=0(NUL 结尾)分支按 `(h + s[i]<<8 + s[i+1(为0)]) * prime` 双字节推进——Rust 版以显式长度覆盖两分支并**用 harness 对拍钉平差异**(空串:`(0+0)*prime`?以 harness 结果为准修实现)。

`Dict`:`Vec<Bucket>` 桶数组 + 链地址;容量/扩容/桶内序照抄 `$GV_C/lib/cdt/dthash.c`(执行时读该文件,复刻其桶数(2 的幂)与 rehash 时机);`iter` 依桶序、桶内插入序(与 dtfirst/dtnext 一致,以 harness 为准)。

- [ ] **Step 4: 对拍通过(含 100 随机 key)**

- [ ] **Step 5: Commit** `feat: cdt-compatible deterministic dict`

---

### Task 7: cgraph 模型

**Files:**
- Create: `graphviz/src/cgraph/mod.rs`、`graphviz/src/cgraph/model.rs`
- Modify: `graphviz/src/lib.rs`(挂模块)
- Test: `graphviz/tests/cgraph_model.rs`

**Interfaces:**
- Produces:

```rust
pub enum GraphKind { Digraph, Graph }
pub struct Graph { pub kind: GraphKind, pub name: String, pub strict: bool,
    pub nodes: Dict<NodeId>, pub edges: Vec<Edge>, pub subgraphs: Vec<Graph>,
    pub attrs: AttrLists, /* graph/node/edge/default 四张 */ }
pub struct Node { pub name: String, /* 端口与 label 等皆为 attr */ }
pub type NodeId = usize;              // 在所属图的 nodes Dict 中,value 为 Node
pub struct Edge { pub tail: NodeId, pub head: NodeId, pub key: String }
```

属性读写(供引擎与渲染):`g.attr(cat,name)->Option<&str>`、`g.set_attr(cat,name,val)`、默认值合并次序:graph 默认 < subgraph 默认 < 节点/边自身(C 的 `agget` 语义)。语义对照 `$GV_C/lib/cgraph/{cgraph.c,attr.c,graph.c,imap.c}`:strict 图去重边规则(同 tail/head/key)、自环、`hierarchy` 不涉及。
- Consumes: Task 6 `Dict`

- [ ] **Step 1: 失败测试**:建 strict digraph 两次 add 同向边只留一条;非 strict 保留两条且顺序稳定;节点枚举序 = Dict 序;属性默认值覆盖次序;subgraph 嵌套查节点(先本层后父层)

- [ ] **Step 2-4: 失败 → 实现 → 通过**

- [ ] **Step 5: Commit** `feat: cgraph model with cdt-ordered node table`

---

### Task 8: DOT 词法器

**Files:**
- Create: `graphviz/src/cgraph/lexer.rs`
- Test: `graphviz/tests/lexer.rs`

**Interfaces:**
- Produces: `pub enum Tok { Id(String), Num(f64, String/*原样*/), Str(String), Html(String), EdgeOp(EdgeOp), LBrace, RBrace, LBracket, RBracket, Comma, Semi, Colon, Eq, Eof }` 与 `pub struct Lexer<'a>{...}`:`new(&str)`、`next_tok() -> Result<Tok, LexError>`(记录行列)
- 语义源:`$GV_C/lib/cgraph/scan.l`(312 行,逐条规则移植):`//`、`/* */` 注释;`#` 行首 CPP 行(丢弃);双引号字符串含 `\"` 转义与拼接(`"a" "b"` 相邻合并,由 parser 做或 lexer 做——按 scan.l 实际行为);HTML `<...>`(配对尖括号,内含引号);数字(`-?.5`、`1.`、`1e-3` 按其 NUMBER 规则);ID 字符集 `[a-zA-Z\200-\377_][a-zA-Z\200-\377_0-9]*` 与关键字大小写不敏感

- [ ] **Step 1: 失败测试**:`a b_1 →`、`1.5 -.5 1e-3`、`"q\"uote"`、`<<b>hi</b>>`、`//c\n/*b*/x`、`a--b`、`a->b`、`--`、非法字符报错含行列

- [ ] **Step 2-4: 失败 → 实现 → 通过**

- [ ] **Step 5: Commit** `feat: dot lexer`

---

### Task 9: DOT 解析器(递归下降)

**Files:**
- Create: `graphviz/src/cgraph/parser.rs`
- Test: `graphviz/tests/parser.rs`

**Interfaces:**
- Produces: `pub fn parse_dot(input: &str) -> Result<Graph, ParseError>`(`ParseError{line,col,msg}`);图级语句:`graph|digraph|strict` 头、`{ stmt_list }`;stmt:`stmt ;`、node_stmt(id port?)、edge_stmt(chain:id port? (op id port?)+ attrs?)、attr_stmt(`graph|node|edge` attrs)、`id= id`、subgraph(`{...}` 或 `subgraph id {...}`,**匿名 subgraph 保留**)
- 语义源:`$GV_C/lib/cgraph/grammar.y`(655 行):边链左右结合、属性作用域(attr_stmt 语义 = 设置到当前(sub)graph 的默认表)、重复边合并(strict/key)、端口仅存属性(端口 `ne`、`n:ne`、`n:"port"` 语义进 attr `port`/`compass`)
- Consumes: Task 7 Graph、Task 8 Tok

- [ ] **Step 1: 失败测试**(每个语法特性一条断言,错误样例含行列):空图、链式 `a -> b -> c`、`a -> {b c}`、左右混合 op 报错/语义、`x=y` 顶层、默认属性作用域(node 默认作用于其后同 subgraph 新节点——按 grammar.y 行为)、`subgraph cluster_x` 嵌套、HTML 标签进 `label`

- [ ] **Step 2-4: 失败 → 实现 → 通过**

- [ ] **Step 5: Commit** `feat: dot parser`

---

### Task 10: write.rs — agwrite(canonical 输出,ε=0)

**Files:**
- Create: `graphviz/src/cgraph/write.rs`
- Test: `graphviz/tests/canon_c.rs`

**Interfaces:**
- Produces: `pub fn agwrite(g: &Graph, w: &mut dyn std::io::Write)`(= `-Tcanon` 输出;`-Tdot` 在 M0 与 canon 同源,差异(layout 注入的属性序)留 M1,常量开关 `mode: Canon|Dot`)
- 语义源:`$GV_C/lib/cgraph/write.c`(785 行):缩进(2 空格/层)、**ID 引用规则**(`write_canonstr`:数字/普通 ID 裸写,其余 `"..."` 转义;空名写作 `""`)、属性块换行与折叠、节点段/边段顺序(节点 = Dict 枚举序;边 = 录入序)、subgraph 递归、默认属性段形态
- Consumes: Task 7 Graph

- [ ] **Step 1: 失败测试(黄金对拍)**:从 `corpus.list` 取 custom 全集 + graphs 抽样 30 个:Rust `parse_dot → agwrite` 的字节 == `golden/canon/*.canon`。定点单测:`digraph {a->b}` 的 canon 精确字符串(从 golden 摘录写入断言)

- [ ] **Step 2-4: 失败 → 实现(逐规则对照 write.c;引用判定函数照抄其 `write_canonstr` 谓词)→ 通过(抽样全绿)**

- [ ] **Step 5: 全量 corpus 对拍**:`for f in corpus.list: dot($f,-Tcanon) == golden/canon`。**这是 M0 验收的核心关卡,不过不许进下一任务;失败逐个修(引用规则/顺序/空白)**

- [ ] **Step 6: Commit** `feat: cgraph canonical writer (byte-exact -Tcanon)`

---

### Task 11: CLI 端到端(-Tcanon/-Tdot 文件与管道)

**Files:**
- Modify: `graphviz/src/cli.rs`、`graphviz/src/lib.rs`
- Test: `graphviz/tests/e2e_canon.rs`

**Interfaces:**
- Produces: `run(argv)` 完整读入(files 或 stdin)→ `parse_dot` → 按 `Options.format` 分发到 writer;未知格式报错文本对齐 C(`Format: "xxx" not recognized. Warning: ...`);`-G/-N/-E` 注入(M0:注入 graph 默认属性表即可,对齐 C 的 `agsafeset` 时机——属性在解析后注入)
- Consumes: Task 2、9、10

- [ ] **Step 1: 失败测试**:进程级:`echo 'digraph{a->b}' | dot -Tcanon` 输出 == C 同命令输出(现算 golden 或引用 Task 3 产物);`dot -Tcanon file.gv -o out` 落盘;`dot -Tbogus` 退出码非 0;`dot -Gsize=1,2 -Tcanon` 属性注入体现在输出

- [ ] **Step 2-4: 失败 → 实现 → 通过**

- [ ] **Step 5: Commit** `feat: e2e -Tcanon/-Tdot via dot CLI`

---

### Task 12: nop1/nop2 与 gvc 分发

**Files:**
- Create: `graphviz/src/gvc.rs`
- Modify: `graphviz/src/cli.rs`、`graphviz/src/lib.rs`
- Test: `graphviz/tests/nop_c.rs`

**Interfaces:**
- Produces: `pub struct Job{ engine: Engine, format: Format, ... }`;`pub enum Engine{ Dot, Neato, Fdp, Sfdp, Twopi, Circo, Osage, Patchwork, Nop1, Nop2 }`;`pub fn layout(g: &mut Graph, engine: Engine)`(M0:仅 Nop1=无操作、Nop2=将 `pos` 属性解释进节点坐标缓存 `ND_pos`,语义源 `$GV_C/plugin/neato_layout/gvlayout_neato_layout.c` 的 nop1/nop2 引擎条目与 `$GV_C/lib/neatogen` 相应 init;其余引擎 M0 返回明确 `unimplemented` 错误);`pub fn render(g, format, w)`
- `-n` CLI 标志语义(nop2 + `-Tsvg` 的等价组合,含 `ndim` 后缀)对照 C
- Consumes: Task 11

- [ ] **Step 1: 失败测试**:`-Knop1 -Tcanon` 全 corpus ε=0 对拍(golden 由本任务脚本补充生成:`ref dot -Knop1 -Tcanon`);`-Knop2 -Tcanon` 同;带 `pos` 属性图 `-Knop2 -Tsvg` 渲染路径调用成功(渲染字节断言留 Task 14,此处只验坐标缓存:`layout()` 后内部查询节点坐标等于 pos 解析值)

- [ ] **Step 2-4: 失败 → 实现 → 通过**

- [ ] **Step 5: Commit** `feat: nop1/nop2 engines + gvc dispatch`

---

### Task 13: textspan LUT 移植

**Files:**
- Create: `graphviz/src/common/mod.rs`、`graphviz/src/common/textspan.rs`、`graphviz/src/common/textspan_lut.rs`(纯表)
- Create: `cross-validate/c_harness/tspan_harness.c`
- Test: `graphviz/tests/textspan_c.rs`

**Interfaces:**
- Produces: `pub fn estimate_text_width_1pt(fontname: &str, s: &str, bold: bool, italic: bool) -> f64`;`pub const LINESPACING: f64`(值照抄 `$GV_C/lib/common/const.h`);`pub struct TextSpan{ size: (f64,f64), yoffset_layout: f64, yoffset_centerline: f64 }` 与 `pub fn textspan_size(text: &str, font: &Font) -> TextSpan`(估算器路径;`gvtextlayout` 恒 false)
- 表源:`$GV_C/lib/common/textspan_lut.c` 的 `all_font_metrics[]`(逐字节转录:freeserif/times 族、helvetica/arial/nimbus 族等全部族条目 + `est_width` 选择逻辑:族名大小写不敏感匹配,未匹配走默认;`-1` 未知字符 fallback 语义照抄);PostScript 别名表 `ps_font_equiv.h` 一并转录(用于族名归一)
- C harness:读 `fontname bold italic text`(stdin 行),打 `%.17g` 宽度——Rust 对拍(随机文本 × 字体表全体族名 × 4 风格)

- [ ] **Step 1: 失败测试**:三点:表转录完整性(族条目数、每族 128×4 宽度抽样哈希 == C 编译期生成值,harness 输出全表校验和);`estimate_text_width_1pt("Helvetica","hello",false,false)` 与 C 一致;未知字符 fallback 与 C 一致

- [ ] **Step 2-4: 失败 → 实现 → 通过**

- [ ] **Step 5: Commit** `feat: textspan LUT estimator port`

---

### Task 14: SVG 渲染器(nop 路径,ε=0)

**Files:**
- Create: `graphviz/src/render/svg.rs`、`graphviz/src/rich/mod.rs`
- Modify: `graphviz/src/gvc.rs`(render 分发)
- Test: `graphviz/tests/svg_c.rs`

**Interfaces:**
- Produces: `pub fn render_svg(g: &Graph, w: &mut dyn Write)`;`rich::RichResult`(M0 最小:`prims: Vec<Prim>`、`fn from_graph_post_nop(&Graph) -> RichResult`、`fn to_svg_compat(&self) -> Vec<u8>`——**双层数据流的第一次落地**:render 走 RichResult → compat 投影,不直接从 Graph 写 SVG)
- 语义源:`$GV_C/plugin/core/gvrender_core_svg.c` + `lib/common/render.c` 的 emit 序:graph 头(`<?xml ...?>`、`<!DOCTYPE svg PUBLIC ...>`、`<svg width=... height=... viewBox="0 0 %d %d" ...>`、`<!--%s-->` graph 名注释)、背景、节点形状(nop 路径实际会发出的:box/ellipse/none + text + fill/stroke 颜色与样式类)、边(nop 下无样条则不画,验证与 C 一致)。全部数值经 Task 4/5 fmt(C 侧格式盘点:`%f`、`%.2f`、`%.03f`、`%g %g`、`%d.00 %d.00 %d.00 %d.00`)
- 颜色:移植 `lib/common/colxlate.c` 的命名色表子集 + `#rgb` 直通(nop 语料覆盖到的)

- [ ] **Step 1: 失败测试**:custom 语料中 10 个含 `pos`+形状+label 的图,`dot -Knop1/-Knop2 -Tsvg` 输出 == golden/svg(Task 3 已生成);失败时 diff 定位到元素级

- [ ] **Step 2-4: 失败 → 实现(RichResult 图元流:`Prim::{Ellipse{cx,cy,rx,ry,fill,stroke}, Poly{pts}, TextSpan{x,y,anchor,content,font,size}, Group}`;compat 投影逐元素对照 C)→ 通过**

- [ ] **Step 5: 全 nop 语料 svg 对拍**(含 nop2 变体)通过

- [ ] **Step 6: Commit** `feat: SVG renderer via RichResult→compat (nop path, byte-exact)`

---

### Task 15: plain 渲染器

**Files:**
- Create: `graphviz/src/render/plain.rs`
- Test: `graphviz/tests/plain_c.rs`

**Interfaces:**
- Produces: `pub fn render_plain(g: &Graph, w: &mut dyn Write)`;格式源 `$GV_C/plugin/core/gvrender_core_plain.c`:`graph scale width height`、节点行 `node name x y w h ...`、`stop` 行;nop1 下节点坐标/尺寸的取值行为照抄(无 pos 时 C 输出什么就输出什么——以 golden 为准)

- [ ] **Step 1: 失败测试**:custom 全集 `-Knop1 -Tplain` == golden/plain

- [ ] **Step 2-4: 失败 → 实现 → 通过**

- [ ] **Step 5: Commit** `feat: plain renderer (byte-exact)`

---

### Task 16: ε-diff runner、白名单、CI、web crate

**Files:**
- Create: `graphviz/tests/cross_validate.rs`、`cross-validate/whitelist.toml`、`cross-validate/ci.sh`、`.github/workflows/ci.yml`(或仓库外 CI 脚本,以 cardnote 惯例为准——先 `ci.sh`)
- Modify: `web/src/lib.rs`
- Test: `graphviz/tests/cross_validate.rs` 本身 + wasm 构建检查

**Interfaces:**
- Produces:
- `tests/cross_validate.rs`:遍历 `../cross-validate/corpus.list`,四种模式(canon、dot、svg-nop1、svg-nop2、plain)与 golden 对拍;比较器 `fn diff_svg_eps(a: &str, b: &str, eps: f64) -> Result<(), String>`:先按「结构 token / 数值槽」切分(数值槽 = 标签属性中的数字),结构 token 严格相等,数值槽 `|a-b| <= eps`;`whitelist.toml`(M0 应为空:`[[skip]] path=... reason=...`,任何加入需单独说明);CI:`ci.sh` 串联 build-ref(缓存)→ generate_corpus → `cargo test` 全套 + `cargo build -p graphviz-rs-web --target wasm32-unknown-unknown` + wasm 体积记录(`ls -l web/pkg*/*.wasm` 打进日志,M3 定阈值)
- `web/src/lib.rs`:`#[wasm_bindgen] pub fn convert(text: &str, format: &str) -> Result<String, JsString>`(M0 支持 canon/dot/svg-nop/plain;SVG 字节一致性在 wasm 上同样成立——返回按字节)

- [ ] **Step 1: 失败测试**:cross_validate 集成测试(M0 验收):corpus 全集 canon/dot/nop-svg/plain ε=0 全绿,白名单为空;wasm convert 冒烟(wasm 测试在本机用 `wasm-bindgen-test` 可选,最低要求:编译通过 + native 路径单测覆盖同一函数)

- [ ] **Step 2-4: 失败 → 实现 → 通过;golden 缺失(cc/ref 未构建)时整组 skip 并打印提示**

- [ ] **Step 5: Commit** `feat: cross-validate runner, whitelist, CI, wasm convert`

- [ ] **Step 6: M0 收尾**:README.md(构建、测试、cross-validate 用法、ε 基准声明);对照 spec §6 M0 验收逐项打勾;Commit `docs: M0 completion notes`

---

## Self-Review 记录

- **Spec 覆盖**:spec §3 结构(Task 1)、§4 fmt/ε(4/5/16)、§5 cgraph 行(Task 7-10)、§6 M0 内容逐项(1-16)、§7 基建(3/16)、§10 三个开放验证点(configure 参数→Task 3、枚举序→Task 6、printf 盘点→Task 4/14)。covered。
- **占位符扫描**:无 TBD/TODO;大转录任务(13 LUT、10 write.c、14 svg)以「源文件路径 + 结构 + 对拍验收」为内容,非占位。
- **类型一致性**:`run/VERSION`(1)、`Options/parse_args`(2)、`fmt_f/fmt_e/fmt_g`(4/5/14)、`Dict/dtstrhash`(6/7)、`Graph/NodeId/Edge`(7/9/10)、`Tok/Lexer`(8/9)、`agwrite`(10/11)、`Engine/layout/render`(12/14/15)、`RichResult/to_svg_compat`(14/16)已对齐。
