# PERF-TOOLBOX — 性能 lint 门禁与剖析工具箱（tools/rust-perf-lint）

> 2026-12-03 接入。共享工具箱 [`coreseekdev/rust-perf-lint`](https://github.com/coreseekdev/rust-perf-lint)
> 以 git submodule 形式挂在 `tools/rust-perf-lint`（rtcl 同款接入方式）。
> 任何 cargo 命令都要求 submodule 已 checkout（graphviz 的可选 `alloc-stats`
> 依赖解析进它）：`git submodule update --init --recursive`。

## 分层一览（本仓库用到的层）

| 层 | 组件 | 在 graphviz-rs 的角色 |
|---|---|---|
| L1 | `config/{strict,relaxed}/clippy.toml` + 严格 clippy 旗标 | **report-only**（见下"分级与门禁强度"） |
| L2 | `tools/perf-lint`（syn AST 检查器，PERF001–019） | **enforce + 棘轮基线** —— CI 与 ci.sh 的门禁 |
| L4 | `scripts/type-size-audit.sh` | 手动/夜间审计 |
| L5 | `scripts/flamegraph.sh` + `scripts/perf-compare.sh` + `crates/alloc-probe` + `docs/PROFILING.md` | 剖析（本文件的 §2–§4） |
| L3 | `crates/perf-guard`（布局断言/Arena） | **未采用**（见下"明确不采纳项"） |

## 1. 门禁（L2 AST + 棘轮基线）

```bash
# 工具箱自检（红绿夹具，验证 submodule 完整性顺带自证）
bash judge/gates/perf-lint.sh --self-test

# 审计模式（摸底/复查；strict + relaxed 两层全扫，跳过 L1 clippy）
bash judge/gates/perf-lint.sh --mode report --tier all --skip-clippy

# 强门禁：任何新违例/新豁免即失败（现有 195 条冻结在基线里）
bash judge/gates/perf-lint.sh --mode enforce --tier strict --skip-clippy \
     --baseline perf-lint-baseline.json
```

- **分级**：`graphviz` 归 strict（整条引擎就是热路径），`web` 归 relaxed（wasm-bindgen
  薄边界，0 违例）——见根目录 `perf-lint.toml`。scope integrity 要求 workspace 每个
  member 都显式归类，新增 crate 不归类会直接 exit 2。
- **棘轮基线**：`perf-lint-baseline.json` 冻结接入时的 195 条现状
  （PERF012×140、PERF007×42、PERF009×5、PERF006×3、PERF008×2、PERF017×2、
  PERF001×1）。此后**新增**违例或豁免 → gate 失败；**只还不增**（计数单调下降）
  自动放行。整改波次按规则批量清债即可，基线跟着 `--write-baseline` 刷新。
- **豁免**：行内 `// perf-lint:expect(RULE, reason = "...")` 记账不隐藏——以
  `<RULE>-SUPPRESSED` 伪条目进报告与基线，喷豁免本身就是可计数的回归。
  本仓库当前零豁免；若日后需要，再引入 `perf-lint-suppressions.json` 索引
  （gate 自动检测并在 enforce 时交叉审计）。
- **L1 strict clippy 为何先 report-only**：strict 配置在现状上的完整债务以
  `judge/lint-census.sh` 普查为准（2026-12-03，1276 条——此前粗估 ~450 漏掉了
  restriction 类 lint，它们需要显式 `-W` 才浮现）：

  | lint | 条数 | 说明 |
  |---|---|---|
  | `suboptimal_flops` | 644 | C 转写的算术原样保留（RULEBOOK §0.1 bug-for-bug），多为此 lint 的误报面 |
  | `disallowed_types` | 213 | 模型层 `Rc` 共享（RULEBOOK §2 明文设计）+ std HashMap（§1 裁定合法的路径） |
  | `allow_attributes(_without_reason)` | 379 | graphviz 自带 `[lints.clippy]` allow 表 + 行内 allow——`expect(reason)` 风格迁移面 |
  | `result_large_err` | 171 | `LayoutFailure` 等大错误枚举（需装箱或阈值裁定） |
  | 其余（assigning_clones 37、trivially_copy_pass_by_ref 26、format_push_string 20、disallowed_methods 20 等） | ~69 | 真正的逐条整改面 |

  三大块（flops/allow/disallowed）本质是**策略形状**而非性能缺陷——整改波次先做
  策略裁定（该 lint 是否豁免于本移植的保真约束），再逐条清剩余小类，最后升级
  enforce。现有 `cargo clippy --all-targets -- -D warnings` 腿**不受影响**
  （gate 用 `CLIPPY_CONF_DIR` 指向 submodule 配置，与裸 clippy 完全隔离；这也是
  本仓库**不放**根 `clippy.toml` 的原因——它会把阈值泄漏进裸 clippy 腿）。

  ```bash
  bash judge/lint-census.sh   # 旗标/包名均从 submodule + perf-lint.toml 提取，无本地副本可漂移
  ```

## 2. CPU 火焰图（L5）

`[profile.perf]`（根 Cargo.toml）已经是 `strip=false, debug=true`——剖析二进制
现成，无需重建：

```bash
cargo build --profile perf -p graphviz-rs          # target/perf/dot，带符号
bash tools/rust-perf-lint/scripts/flamegraph.sh -o profile-out/cpu \
     -- target/perf/dot -Tsvg -o /dev/null <bench.gv>
# 产物：profile-out/cpu/cpu_flame.svg + cpu_collapsed.txt + cpu_perf.data
```

三通道自适应（perf → gdb SIGABRT → 指引），perf 通道默认
`PERF_CALL_GRAPH=dwarf`（无 call graph 折叠栈只剩单帧）、`PERF_FREQ=997`。
collapsed 栈可 diff 两个版本做回归对比。`kernel.perf_event_paranoid>2` 时
perf 不可用——`sudo sysctl -w kernel.perf_event_paranoid=1`（T9 的既知事项，
重启后需重打）。

## 3. 分配记账（L5，alloc-stats feature）

```bash
cargo build -p graphviz-rs --features alloc-stats --profile perf
DOT_ALLOC_STATS=1 target/perf/dot -Tsvg -o /dev/null <bench.gv>
# ALLOC_STATS allocs=… alloc_bytes=… reallocs=… peak_bytes=… buckets=[<=16:…,…]
```

可选 feature（同 `svgz`/flate2 的 opt-in 先例），默认与 wasm 构建零影响，
`Cargo.lock` 只多一个零依赖条目。读数指南与**红线**（分配计数 ≠ 墙钟时间：
T10 的 −34% blocks ≈ 0% wall 是本仓库自己的判例）见工具箱
`docs/PROFILING.md` §3。堆剖析（jemalloc + jeprof）配方见同文 §2——
需要时给 graphviz 加 jemalloc feature 再说，当前未接。

## 4. 双二进制墙钟对比

本仓库的权威门禁仍是 `cross-validate/perf_harness.sh`（C 参照、≤2× 总门、
BASELINE.tsv/md 追加历史）——它懂 `-K<engine>`、goldens 前置与 `NO_ORACLE`。
工具箱泛化版 `scripts/perf-compare.sh` 服务于**任意** A/B 对比（优化前后的
两个 commit、lib-vs-bin、不同 profile）：

```bash
bash tools/rust-perf-lint/scripts/perf-compare.sh \
  -a 'target/perf/dot -Tsvg -o /dev/null {file}' \
  -b 'target/release/dot -Tsvg -o /dev/null {file}' \
  --files cross-validate/corpus-perf/perf-layered-*.gv \
  -r 5 -c 2,3 --ceiling 2.0
# 产物：profile-out/compare/COMPARE.{tsv,md}（追加式，机器头，历史即交付物）
```

协议（交错 min-of-N 的原理、powersave 噪声、验收口径只对 TOTAL 谈）见工具箱
`docs/PROFILING.md` §5。

## 5. 类型尺寸审计（L4）

```bash
bash judge/gates/type-size-audit.sh graphviz-rs 30     # Top-N + padding（需 nightly）
```

候选对象：`EdgeInfo`（1072 B，T11 的 F-2 struct-diet 待办）、`NodeInfo` 等布局态。

## 明确不采纳项（及理由）

- **perf-guard（L3）**：T10/T11 已裁定本仓库不需要池化/Arena——per-graph 记录
  本就 1-2 次分配，C 的 dot 路径同样不池化；且零运行时依赖是 RULEBOOK §1 红线。
  若日后 EdgeInfo struct-diet 落地，布局断言宏可以再议。
- **根 `clippy.toml` / `[workspace.lints.clippy]`**：会把 strict 阈值
  （`result_large_err`=64 等）泄漏进现有裸 clippy CI 腿；workspace.lints 在
  crate 未 opt-in 前也是死配置。留待 L1 整改波次一并决定。
