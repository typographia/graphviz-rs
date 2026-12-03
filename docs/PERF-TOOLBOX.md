# PERF-TOOLBOX — 性能 lint 门禁与剖析工具箱（tools/rust-perf-lint）

> 2026-12-03 接入。共享工具箱 [`coreseekdev/rust-perf-lint`](https://github.com/coreseekdev/rust-perf-lint)
> 以 git submodule 形式挂在 `tools/rust-perf-lint`（rtcl 同款接入方式）。
> 任何 cargo 命令都要求 submodule 已 checkout（graphviz 的可选 `alloc-stats`
> 依赖解析进它）：`git submodule update --init --recursive`。

## 分层一览（本仓库用到的层）

| 层 | 组件 | 在 graphviz-rs 的角色 |
|---|---|---|
| L1 | `config/{strict,relaxed}/clippy.toml` + 严格/宽松 clippy 旗标 | **enforce（0 债务）**——经 `perf-lint.toml` 3 项策略排除后全量清零，CI 与 `ci.sh` 已切为全 enforce |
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

# 强门禁：L1（strict/relaxed Clippy）+ L2（AST 棘轮，172 条冻结基线）+ L3 自检全开
bash judge/gates/perf-lint.sh --mode enforce --tier all \
     --baseline perf-lint-baseline.json
```

- **分级**：`graphviz` 归 strict（整条引擎就是热路径），`web` 归 relaxed（wasm-bindgen
  薄边界，0 违例）——见根目录 `perf-lint.toml`。scope integrity 要求 workspace 每个
  member 都显式归类，新增 crate 不归类会直接 exit 2。
- **棘轮基线**：`perf-lint-baseline.json` 当前仅冻结 **1 条** L2 AST 现状（`graphviz/src/cdt.rs:60` 的 `Slot.key: Box<str>` `PERF001`；接入时 195 条 → 波次 4a 清除 `Box::leak`×2 与 `W5_DEBUG_*` 探针降至 172 → 波次 L2-1/2 引入零依赖 `common::fxhash` + `cdt::Dict` 清零 `PERF006/007/009/017` 降至 121 → 波次 L2-3 清除 49 处热循环 `format!`、配置冷诊断 sink 与 15 处 `#[cold]`/`stderr().lock()` 清零全部 `PERF012` 140→0 降至 **1**）。此后**新增**任何违例或豁免 → gate 失败；**只还不增**（计数单调下降）自动放行。
- **豁免**：行内 `// perf-lint:expect(RULE, reason = "...")` 记账不隐藏——以
  `<RULE>-SUPPRESSED` 伪条目进报告与基线，喷豁免本身就是可计数的回归。
  本仓库当前零豁免；若日后需要，再引入 `perf-lint-suppressions.json` 索引
  （gate 自动检测并在 enforce 时交叉审计）。
- **L1 strict clippy：误报走排除（检测基线），真债走普查**。 Census 原始面
  1276 条（去重；raw 发射 1619），其中三类属"lint 前提与本仓设计冲突"的误报，
  已通过 `perf-lint.toml` 的 `[clippy] strict_excluded_lints` 从检测面移除
  （上游 13292d6 配置化：exclusions 是策略文件，受 gate 的 policy-drift 守卫
  审计；clippy.toml 表自动启用的 lint 由 gate 以 `-A` 显式压制）：

  | 排除的 lint | 去重数 | 裁定依据 |
  |---|---|---|
  | `suboptimal_flops` | 546 | mul_add/FMA 建议会**改变浮点结果**（"更准确"=不同字节）——字节等价红线（RULEBOOK §0.1/§0.2）下每条修复建议都不可采纳 |
  | `disallowed_types` | 150 | RefCell×146 已被 T11 六维审计的维度3完备盘点并定价（结论 "Nothing to remove"）；HashMap/HashSet 是 RULEBOOK §1 裁定（输出序路径用 cdt::Dict，其余合法）且 AST 层 PERF006/007 棘轮已覆盖 |
  | `allow_attributes` | 184 | 本仓的豁免机制是 graphviz/Cargo.toml 的 `[lints.clippy]` 表（D1 卫生波次，逐 lint 注释理由）——Cargo 表无法携带 reason 字符串，该 lint 与设计冲突。其下位的 `without_reason` **保留**（见下表） |

  排除后的普查（`bash judge/lint-census.sh`）已于 2026-12-03 **五波清零**（1276 →
  396 → 199 → 93 → 72 → 52 → 29 → **0**），CI 与 `cross-validate/ci.sh` 已正式
  升级为不带 `--skip-clippy` 的全量 `--tier all` 强门禁：
  - 波次一：`allow_attributes_without_reason` 195 → 0（删 127 死属性、60 处 reason 转正/补全、4 处 expect、2 处已失效 landed-ahead 模块允许退场）
  - 波次二：`disallowed_macros` 47、`assigning_clones` 37、`format_push_string` 20 清零
  - 波次三：`result_large_err` 171 发射点（装箱 `LayoutFailure::Nop`）、`missing_const_for_thread_local` 6、`redundant_clone` 7、`ptr_arg` 4+2、`collection_is_never_read` 2（删死分配 `xold`/`comp_views`）清零
  - 波次四a：根除 `circo`/`twopi` 2 处真实 `Box::leak`、清理 17 处遗留 `W5_DEBUG_*` 探针并撤回 6 个模块级放行（仅 `cli.rs` 与 `safefile` 保留 `#[expect]`），同步将 L2 基线单调下调 195 → 172
  - 波次四b：装箱 3 个大枚举（`PortIds` 320→16B、`CandidateSource` 224→32B、`ObjRef` 128→56B）、消除 9 处循环/BFS `needless_collect`、11 处 `copy_from_slice`
  - 波次五：`trivially_copy_pass_by_ref` 14、`needless_pass_by_value` 15（含 `layout_and_adjust` 消 3 次 `Scope::clone`）与 `web` 2 处 `format_push_string` 清零

  现有 `cargo clippy --all-targets -- -D warnings` 腿**不受影响**（gate 用
  `CLIPPY_CONF_DIR` 指向 submodule 配置，与裸 clippy 完全隔离；这也是本仓库
  **不放**根 `clippy.toml` 的原因——它会把阈值泄漏进裸 clippy 腿）。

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
