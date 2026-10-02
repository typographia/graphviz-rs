# T11 — six-dimension exhaustion audit (2026-10-02)

Read-only evidence audit on master @ `4ce47d5` (clean; only this doc
written). Kernel 7.0.0-34, `kernel.perf_event_paranoid=1`, `taskset -c 2,3`
throughout. Binding constraints honored in every proposal below: zero-dep,
no-unsafe, no-threads (RULEBOOK §1), P13 projection, P15 no-static-mut,
§6 LayoutCtx two-member freeze.

**The question (user ruling 8):** performance work continues until the six
dimensions — (1) architecture/data-flow, (2) memory allocation, (3) lock
contention → audited as its single-threaded analog *interior-mutability
overhead*, (4) constant strings, (5) stack data structures, (6) cache
optimization — are each genuinely exhausted (难以突破). Only then may M2
(all other engines) start.

## Method

1. Wall baseline re-confirmed: interleaved min-of-3, all ten
   `cross-validate/corpus-perf/perf-*.gv`, port `target/perf/dot` (rebuilt
   `--profile perf` from HEAD) vs `cross-validate/ref-root/bin/dot`:
   per-file 0.58–0.93, **TOTAL 0.768** — matches the official 0.79/0.78
   (BASELINE.tsv runs of 2026-10-02T03:49/03:51Z).
2. `perf record -F 997 --call-graph dwarf` on BOTH binaries (port: throwaway
   symbolized build under /tmp via
   `CARGO_TARGET_DIR=/tmp/... CARGO_PROFILE_PERF_STRIP=false
   CARGO_PROFILE_PERF_DEBUG=true`; the gate binary was never touched), seven
   bands each: crossings-l/m, clusters-l, layered-l, mixed-m, wideflat-m,
   htmltables-m.
3. `perf stat` on crossings-l: 7.13G instr / 4.32G cyc (**IPC 1.65**),
   26.8M L1-dcache-load-misses, 9.0M LLC misses — the crossing loops are
   compute/bounds bound, **not** DRAM-bound.
4. Live experiments in a throwaway /tmp copy of the crate (three build
   variants, byte-verified each), counters wired through a scratch module.
   Nothing outside /tmp and this doc was written.
5. Static sweeps: full RefCell/Cell inventory, `format!`/`to_string` audit
   on emit paths, struct size probes, struct-diet arithmetic.

The port's profile now **matches C's algorithmic profile band-by-band** —
the T9 Phase-B excess bands (per-node O(E) table rebuilds, lexer rescans,
per-node edge filters) are gone from every top-20. What remains is C's own
cost shape: crossings loops, network simplex, spline routing, float
formatting.

## Band-by-band profile (port vs C reference, % of own wall)

| band | port top (share) | ref top (share) | reading |
|---|---|---|---|
| crossings-l | out_cross 47.7 + in_cross 41.7 = 89.4% | 46.0 + 41.6 = 87.6% | same algorithm, same share; port loops **absolutely faster** (733 ms vs 783 ms) |
| crossings-m | 88.7% | ~87% | same |
| mixed-m | ns rerank 26.3 + rank2 24.7 + enter_edge 22.8 = 73.8% | ns 63.2% + gv_list_* 20.6% | port's Vec ops replaced C's list ops; port faster (ratio 0.58) |
| htmltables-m | ns 40.9%, allocator family ~13.4%, Lexer::produce 3.6, AttrList::get 2.5 | ns 44.5% + list 14.4% | same shape |
| wideflat-m | routing family ~24%, fmt_f_into 4.9, alloc/free/memmove ~9.6 | same families | same shape |
| clusters-l | ns::rank2 15.4, mincross family ~49.8 (incl. left2right 7.0) | rank2 25.4, mincross ~24, list 14.8 | same shape |

## Dimension verdicts

### (1) Architecture / data-flow — **FINDINGS** (one item above the bar)

The phase split holds no structural excess: every band's top symbols are
C's own hot functions at C-like shares, and the port is absolutely faster
in the biggest band. One measured lever remains.

**F-1. Crossings SoA: per-transpose-step adjacency tables for
in_cross/out_cross.**
- Rust anchor: `graphviz/src/layout/dot/mincross.rs:1081-1116`
  (`in_cross`/`out_cross`), `:1135` (`transpose_step`). C anchor:
  `lib/dotgen/mincross.c:588-622` (`in_cross`/`out_cross`), `:636-675`
  (`transpose_step`).
- Idea: the inner loops walk `edge arena → EdgeInfo.head/tail →
  NodeInfo.order` (three dependent touches over a 1072-byte EdgeInfo /
  936-byte NodeInfo, see dimension 6) per iteration. Precomputing, once per
  `transpose_step`, a compact `(order: i32, xpen: i32, port: f64)` triple
  array per node (in-lists and out-lists of the rank's row) turns each
  inner iteration into one sequential 16-byte-record load.
- **Measured** (min-of-4 interleaved vs base, byte-exact binary): crossings-l
  829.1→649.6 ms (**−21.6%**), crossings-m 516.8→416.6 ms (**−19.4%**).
  Variants: unguarded per-step rebuild −24.7/−21.0% (clusters-l +20%);
  per-rank adaptive 8× density −20.1/−21.3% (TOTAL −3.20%); +buffer-reuse
  −18.0/−17.0% (TOTAL −1.67%); +min-rank gate −21.6/−19.4% (TOTAL −2.09%).
  The crossings win is stable at −17…−25% across all four variants; the
  clusters/layered/mixed regressions (+3.6…+9.0%) persist under every
  static per-rank enablement rule tried (they are rebuild-churn +
  density-check overhead, not the O(global-V) zeroing — that was ruled out
  by the buffer-reuse variant).
- Expected wall impact: **crossings class −90…−180 ms/file; corpus net
  −1.7…−2.1% TOTAL as measured with sound naive policies; ceiling ~−4…−6%
  corpus contingent on an online enablement policy (unproven)**. Post-landing
  projection: crossings-l ratio 0.92→~0.72, crossings-m 0.93→~0.75,
  TOTAL ~0.75-0.76.
- Risk class: LOW byte-parity (pure-churn). The transform preserves
  iteration order and arithmetic exactly (same i32 products, same i64/i32
  accumulators, same tie-break compares). **Verified byte-exact + exit-code
  exact vs the oracle on all 10 perf files AND the full 87-file corpus in
  both -Tsvg and -Tcanon (174 runs, 0 diffs) at every variant.**
- Falsifier: keep both paths behind a flag; sweep fuzz seeds (canon_fuzz
  0x5EED600D+i) + corpus with SoA forced on; any byte or exit-code diff
  kills it. Perf falsifier: the −17% crossings file win disappearing under
  `perf diff` (out_cross/in_cross cycle counts unchanged) would mean the
  gain was elsewhere.
- RULEBOOK amendment: **not needed** (no new dep, no unsafe, no threads;
  the tables are never iterated — pure lookup/transform; engine-local; §6
  untouched).
- Open engineering question (the wave's actual content): an enablement
  policy that keeps the crossings win without the +3-9% regressions on
  cluster/layered/mixed shapes. Static per-rank density rules (8×, 64×,
  min-width gates) all fail; the sound options are (a) accept the measured
  net −1.7…−2.1% with a simple rule, or (b) an online per-(graph,rank)
  heuristic tuned on rebuild/evaluation history — more risk, more reward.

**F-5. write_svg streaming** — `graphviz/src/render/svg.rs:222` builds the
whole page in one `Vec<u8>`; C streams via `gvwrite`. Priced: non-lever for
wall. The buffer grows amortized-doubling (a few MB memmove ≈ ~1 ms);
the port already beats C on the output-heavy file (mixed-m 0.58). Bytes/
peak-live item only (~page-size peak reduction). **No wall headroom;
exhausted for this audit's purpose.**

### (2) Memory allocation — **EXHAUSTED** (for wall time)

- The decisive measurement predates this audit and was re-confirmed here as
  the governing data point: **T10 landed −34% allocation blocks and wall
  time did not move** (ledger #35: wideflat-m 3.70M→2.21M blocks = −40%,
  crossings-l −47%, htmltables-m −23%; ratio_perf 0.79/0.78 vs 0.77/0.78 —
  within noise). Below the glibc-tcache floor, block-count is not a
  wall-time proxy. This elasticity result discounts every remaining
  block-count proposal, including the pre-elasticity "~1-2% corpus" scoped-
  arena projection in the alloc-audit doc (its 60-75%-family-cycle-removal
  assumption is precisely what T10 falsified) — corrected estimate: **<1%
  corpus, below the bar**.
- Remaining alloc items, priced for wall:
  - **F-2. EdgeInfo struct diet** — `state.rs:697-766`: EdgeInfo measures
    **1072 B**, of which four inline `Option<Label>` (Label = **184 B**,
    `state.rs` label record) contribute ~736 B. Boxing them → ~380 B/edge
    (−65%): wideflat-m's edge table 134.4 MB → ~48 MB. Wall effect ≤0.5%
    (the hot crossing-loop prefix `tail/head/weight/xpenalty` already sits
    in the first cache line; routing is compute-bound). This is a
    **bytes/peak-live** play. Risk MEDIUM (mechanical but wide syntax churn
    on every `ED_label`-family site). Below the ~1% wall bar. Needs its own
    pass if a peak-live goal is ever set.
  - **F-4. TextLabel → Rc/Cow** (−290k blocks wideflat, alloc-audit doc) —
    wall ≈0 by the elasticity data point; MEDIUM aliasing risk. Below bar.
- Verdict: **exhausted as a wall-time dimension**; the honest future alloc
  work has a bytes goal (EdgeInfo diet first), not a wall goal. Pool
  disposition unchanged (ruling 7: no general pool; per-graph records
  already 1-2 allocs; C doesn't pool either on the dot path).

### (3) Lock contention → interior-mutability overhead — **EXHAUSTED**

Complete inventory (grep of `RefCell|Cell<|UnsafeCell` over
`graphviz/src/`), with the hot ones priced:

| site | hot? | price |
|---|---|---|
| `layout/support/pathplan.rs:1211` solve3 memo (`RefCell<Vec<Solve3Line>>`) | yes (solve3 4.6-4.9% wideflat/clusters-l) | borrow_mut = 2 flag ops inside a ~100+-cycle float routine → <0.1% file |
| `layout/dot/state.rs:870` `edge_index: RefCell<EdgeIndex>` (T9 CSR) | warm | absent from every top-20 profile; per-walk, not per-edge |
| `cgraph/model.rs:368` `edge_probe: RefCell<EdgeProbe>` (T9 C3) | warm | absent from top-20 profiles on all seven bands |
| `gvc.rs:245` `diagnostics: RefCell<Diagnostics>` | cold | per-diagnostic only |
| `common/mod.rs:72/94-102`, `common/shape/html.rs:413/422` warning-once cells | cold | once-per-process |
| `rich/mod.rs:4605` `ANCHOR_ID: Cell<usize>` | warm-cold | one increment per anchor |

P15's C-globals-on-state pattern is plain struct fields — zero runtime
overhead; no `static mut` anywhere. No hot-path branch/mask cost above the
noise floor exists. **Nothing to remove.**

### (4) Constant strings — **EXHAUSTED**

T10 landed the material items (fmt_f_into into the page buffer,
escape_xml &str walk, token_name without a per-id lowercase copy,
agcontains borrowed probes). Residual audit of the 26 `format!` sites in
`rich/mod.rs` and the 42 `.to_string()/.to_owned()` sites: they are
- id/anchor generation (`rich/mod.rs:5893` `format!("node{}", seq)`,
  `:6010` `format!("edge{}", …)`, `:2529/:2541` `clust{}`,
  `:5026/:5178` `{obj}_{n}`, `:5563-5608` `{obj}-label/-headlabel/
  -taillabel`) — **C-parity work**: C's `getObjId` sprintfs the same ids
  per element (emit.c). ~20-30k calls on wideflat ≈ 3-6 ms ≈ 1.5-2.5% of
  that one file ≈ **≤0.15% corpus**. Below the bar; a `[u8;N]`
  transcription (ruling 7's small-strings preference) is available if ever
  wanted.
- diagnostics/error text (cold), color hex emits (`:495/:513`, small).
**No runtime-built String on a hot path where `&'static` (or a stack
buffer) would do, above the noise floor.**

### (5) Stack data structures — **EXHAUSTED**

T10's `[u8;64]` digit scratch (`write_u128_msd`) covers the float→text
channel; RouteScratch hosts the routing scratch (T10-6); html peek is
borrowed (T10-2). The remaining candidates found are exactly the id-format
sites priced in dimension 4 (≤0.15% corpus). No further fixed-array
scratch candidate above the bar exists on any profiled hot path.

### (6) Cache optimization — **FINDINGS**

- **F-1 (the cache item)** is the crossings SoA above: it removes the
  EdgeInfo→NodeInfo indirection chain from the single hottest loop in the
  port, and its measured win (−17…−25% on the crossings files) is the
  direct measurement of that indirection's cost. IPC 1.65 with modest LLC
  misses says the loops were latency/bounds bound, not bandwidth bound —
  consistent with a dependent-load chain, and with the measured effect of
  shortening it.
- **F-2** EdgeInfo diet (dimension 2) is the layout half of the same story;
  priced below the wall bar (bytes play).
- Memoization beyond the solve3 precedent: probed live. A pair-count memo
  for transpose (keyed (graph, rank, node, node), invalidated by
  neighbor-rank order versions) is byte-exact and **caps at the measured
  repeat rate: 8.0% of evaluations on crossings-l, 3.1% on clusters-l** —
  HashMap-memo measured −5.0% on crossings-l but **+32% on clusters-l** /
  +24% layered-l (probe cost at low hit rate). Even a zero-cost memo is
  bounded by the hit rate, so the crossings band's evaluations are genuinely
  fresh work under C's algorithm. **Negative result, kept.**
- AoS→SoA beyond crossings, solve3-style memos elsewhere, and windowing
  beyond T9's: no other hot loop in any profile has an indirection chain
  or repeat rate worth a candidate above the bar.

## Ranked findings

| # | finding | expected wall impact | risk | above ~1% corpus bar? | RULEBOOK amendment |
|---|---|---|---|---|---|
| F-1 | crossings SoA + enablement policy (mincross.rs:1081-1116 / mincross.c:588-622) | crossings-l −180 ms, crossings-m −100 ms; corpus net −1.7…−2.1% measured, ~−4…−6% ceiling | LOW byte-parity (174-run corpus + 10-file sweep byte-exact) | **YES** | no |
| F-2 | EdgeInfo diet, box the 4 inline labels (state.rs:697-766; C types.h:588-596) | wall ≤0.5%; bytes −65% of edge table (134.4→~48 MB wideflat) | MEDIUM (wide mechanical churn) | no (bytes play) | no |
| F-3 | id/anchor format! → stack buffers (rich/mod.rs:5893/:6010/:2529/:5026/:5178/:5563-5608; C emit.c getObjId) | ≤0.15% corpus | LOW | no | no |
| F-4 | TextLabel → Rc/Cow (common/shape/text.rs:21; C textlabel_t) | wall ≈0 (elasticity); −290k blocks wideflat | MEDIUM aliasing | no | no |
| F-5 | write_svg streaming (render/svg.rs:222; C gvwrite) | wall ≈0; page-size peak-live | LOW | no | no |

Negative results (priced, keep): crossings pair-memo (hit rate caps the
win; HashMap form regresses clusters +32%); scoped render arena
(<1% corpus post-elasticity); general pool (ruling 7 disposition stands);
glibc-__cbrt transcription and Cardano reassociation (T9 refusals stand).

## Recommendation

- **Clears the ~1% corpus wall bar: F-1 only** — measured net −1.7…−2.1%
  TOTAL with a sound naive policy, with an identified (unproven) path to
  ~−4…−6%. Everything else is below the bar for wall time; F-2 is the one
  item worth doing under a *bytes/peak-live* goal instead.
- **Realistic total remaining headroom: ~2% corpus wall as proven today,
  at most ~5% with the unproven online policy** — after which every
  dimension is at the noise floor: the port's profile is C's profile, the
  port is absolutely faster in the biggest band, allocation is at the
  tcache floor, interior mutability is priced at <0.1%, and the string/
  stack residuals are ≤0.15% corpus.
- **M2 verdict: not self-authorizable quite yet.** Dimension 1/6 carry one
  measured, bar-clearing, low-risk item (F-1) that is fully specified with
  its evidence in hand — the six dimensions are not *genuinely exhausted*
  while it stands unlanded. The honest sequence per ruling 8 is: one small
  bounded wave (T11a: crossings SoA — decide the enablement policy, host
  the scratch on `Mcc` beside the `count/row/best` precedent, gates =
  fuzz + 174-run corpus byte sweep + perf-corpus `--check` + official
  min-of-5), **then** M2 starts with dimensions 1-6 closed. If the user
  judges ~2% wall not worth that wave, overruling is the user's call
  against their own ruling — but the audit's recommendation is the wave
  first: it is a two-function change with every gate already rehearsed in
  this audit.

## Summary

Six-dimension exhaustion audit of graphviz-rs at `4ce47d5` (byte-exact,
TOTAL ratio_perf 0.77-0.79): profiles of both binaries now show the port
spending its time exactly where C does — crossings loops (~89% of the
crossings files), network simplex, spline routing, float formatting — with
the port absolutely faster in the largest band, allocation at the glibc
tcache floor (T10's −34% blocks ≈ 0% wall remains the governing
elasticity datum), interior-mutability overhead priced below 0.1%, and the
constant-string/stack residuals ≤0.15% corpus. One measured lever survives
above the ~1% bar: a crossings-loop SoA transform (compact per-step
( order, xpenalty, port ) adjacency tables replacing the
EdgeInfo→NodeInfo dependent-load chain), byte-exact on 174 corpus runs and
all ten perf files, worth −17…−25% on the two crossings files and a
proven net of −1.7…−2.1% corpus total (ceiling ~−5% with an unproven
online enablement policy) — everything else (EdgeInfo diet, id-format
stack buffers, TextLabel Rc, svg streaming, pair-memoization, scoped
arena) prices below the bar for wall time. Verdict: five of six dimensions
exhausted; architecture/cache carry exactly one bounded, low-risk,
bar-clearing item — land it as a small T11a wave and M2 is honestly
self-authorized under ruling 8.

## Outcome (2026-10-03, post-landing)

F-1 landed on master @ 3b2a995 (t11a-soa, ff-merged). Enablement
deviation ACCEPTED by the controller: the audit's min-rank gate became a
per-graph mean-out-degree ≥ 8 gate refreshed at the two row-fill points
— this audit's own per-rank density variants priced +3.6…+9.0% on
clusters/layered/mixed, and the per-graph rule switches the path off
entirely for those shapes (corpus separation: crossings 15-17, all
other classes ≤ 2). The "online heuristic" open engineering question is
CLOSED-UNNEEDED: the static rule measured at or beyond the heuristic's
projected ceiling. Official runs 2026-10-02T18:48/18:50Z (quiet
machine): 10/10 files < 1.0 (0.57-0.87), TOTAL 0.74/0.74 (T10 close:
0.79/0.78); crossings-l 0.71-0.72, crossings-m 0.72 — the "~0.72"
projection above hit exactly. Full record: RULEBOOK ledger #36.
With F-1 landed, all six dimensions' verdicts stand as written and the
architecture/cache findings are discharged; M2 authorization now waits
only on the TA fix wave (ruling 10) and the TA witness verdict.
