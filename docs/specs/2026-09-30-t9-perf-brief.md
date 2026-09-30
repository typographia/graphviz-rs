# T9 wave brief — performance (2026-09-30)

User rulings in force (2026-09-29/30): stop target **≤2× ref-C wall time**;
order is **baseline → architecture/data-flow audit → flamegraph only after
structural exhaustion**; perf never trades correctness (every optimization
keeps the byte-exactness gates green).

Machine (record verbatim in the baseline): AMD Ryzen AI 9 H 365, 20 cores,
governor `powersave` (noise source — mitigate, don't fix), Linux
7.0.0-31-generic. `perf` and `taskset` present; `hyperfine`/flamegraph/pprof
absent (Phase C may `cargo install inferno` — do not block Phase A on it).
CAVEAT (pre-check verified): `kernel.perf_event_paranoid=4` blocks
unprivileged `perf record`/`perf stat` — RESOLVED 2026-09-30: the user
authorized passwordless sudo for this purpose; paranoid=1 applied and
verified (perf stat collected cycles on a real ref run). The sysctl is
RUNTIME-ONLY: re-apply after any reboot (`sudo sysctl -w
kernel.perf_event_paranoid=1`), which Phase C's dispatch prompt must
include as its step 0.

## Pre-check amendments (distill, 2026-09-30 — binding)

1. **Layered class sizes**: 200/1000/5000 misses the 0.3-3 s ref window
   (5000 ≈ 4.3-4.8 s measured). Use ~1000/2000/3500, generator calibrates
   final counts empirically. Observed single-file spread under powersave
   reached ~40% (first run consistently slowest) — the ~10% acceptance is
   TOTALS-level only.
2. **Build profile ruling (controller, USER-APPROVED 2026-09-30 "先执行性能
   取向")**: root `[profile.release]` is the
   WASM size profile (`opt-level="z"`, commented 沿 d2-rs). Measuring the
   ≤2× gate against a size-tuned build would strawman ourselves. ADD
   `[profile.perf]` (inherits release, `opt-level = 3`; `[profile.release]`
   untouched — M3 wasm budget). Ours is timed via `cargo build --profile
   perf`; BASELINE records BOTH columns (perf profile = the gate number;
   as-is release z = the profile-lever footnote for Phase C).
3. **`--check` wiring**: standalone script mode in Phase A; NO ci.sh leg
   (every ci.sh pass already pays `generate_corpus.sh --golden-only` ≈ 600
   ref invocations). Phase C revisits gating.
4. **Placement is load-bearing**: `corpus-perf/` stays a SIBLING of
   `corpus/` — corpus.list's `find corpus -name '*.gv'` is RECURSIVE and
   ci.sh re-runs generate_corpus.sh every pass; sources under corpus/ would
   silently join the 87-count.
5. **Gitignore**: add BOTH `cross-validate/corpus-perf/golden` (no trailing
   slash — worktree-symlink safety, mirroring .gitignore:9) AND
   `cross-validate/corpus-perf/golden/` (:10). Nothing broader.
6. **ref-root/golden in worktrees**: both are gitignored, not committed.
   Without them, SKIP_REF_BUILD=1 cargo oracle pins HARD-FAIL
   (plain_dot_c.rs:59, html_diag_c.rs:46 panic; rank_c/mincross_c
   expect-fail) — the `ln -s` into the main checkout (step 0) is required,
   not optional. Golden-missing tests skip gracefully; ref-missing do not.
7. **Golden flags**: perf goldens are plain `-Tsvg` + `-Tcanon` (post-M1
   lane); the legacy `golden/svg/` is `-Knop1 -Tsvg` — document the
   difference in the generator header.

## Phase A — corpus-perf + timing harness + committed baseline (this dispatch)

**New dir `cross-validate/corpus-perf/`** — strictly additive. MUST NOT touch
`corpus.list`, the 87-file `corpus/`, `golden/` layout, or the existing
`generate_corpus.sh` outputs (extension = a new script or an additive
subcommand).

**Corpus** (~10-12 deterministic seeded sources, committed `.gv` + a
generator that recreates them byte-identically; sizes calibrated so the
REFERENCE takes ~0.3-3 s per file):

| class | file stem | stress target |
|---|---|---|
| layered DAG, ~1000/2000/3500 nodes, forward edges | `perf-layered-{s,m,l}` | rank (network simplex) + mincross |
| many clusters (nested + siblings, intra/inter edges) | `perf-clusters-{m,l}` | collapse_sets / cluster rank aliasing |
| dense bipartite-ish crossings | `perf-crossings-{m,l}` | dotsplines router + flat |
| html-like table labels on a subset of nodes | `perf-htmltables-{m}` | html parse/size/draw |
| single huge rank (wide + flat) | `perf-wideflat-{m}` | position + coordinates |
| record shapes + ports + styles mix | `perf-mixed-{m}` | shapes + emit |

Determinism: fixed seeds, no clock/entropy; two generator runs must be
byte-identical (assert in the script).

**Correctness lane**: for every perf file, generate C goldens once
(`-Tsvg`, plus `-Tcanon` as the cheap invariant) into
`corpus-perf/golden/` (gitignored, regenerable — mirror the `golden/`
convention). A check mode (`--check`) runs OUR release `dot` over the perf
corpus and requires byte-exact vs goldens (exit non-zero on any drift).
This joins the standing gate set for T9; it does NOT enter `corpus.list`.

**Timing protocol** (committed script `cross-validate/perf_harness.sh`):
speed-profile build of ours (`cargo build --profile perf -p graphviz-rs`,
per pre-check amendment 2) vs the reference `cross-validate/ref-root/bin/dot`;
both pinned to the same core set via `taskset -c 2,3` (verified online —
record the choice);
per file: 1 warmup + 5 timed runs **interleaved A/B** (ours/ref alternating
to cancel thermal drift), take the MIN wall time (report median too);
feed input by file argument (same invocation shape for both binaries:
`dot -Tsvg -o /dev/null file.gv` — verify the ref accepts `-o /dev/null`
the same way before pinning the shape). Output: per-file table (ours_ms,
ref_ms, ratio) + totals, written to `cross-validate/corpus-perf/BASELINE.tsv`
plus a human summary in `BASELINE.md` with the machine header. Commit both.

**Acceptance (Phase A)**: baseline committed; a second harness run
reproduces totals within ~10%; perf-corpus byte-exact check green;
`SKIP_WASM ci.sh` still exit 0 (nothing existing touched).

## Phase B — architecture/data-flow audit (NEXT dispatch; ruled BEFORE flamegraph)

Read the hot pipeline (parse → dotinit → rank/ns → mincross → position →
dotsplines → emit) against the baseline: which classes are slowest RELATIVE
to ref (ratio per class, not absolute), and what structural/data-flow
causes exist — repeated passes, allocation/clone churn per node/edge,
O(n²) where C is O(n)/O(n log n), unnecessary intermediates. Deliverable:
a ranked findings list with file:line anchors and an expected-impact
estimate per finding. No code changes.

## Phase C — profile + optimization loop (after structural exhaustion)

`perf record`/`perf report` (and inferno flamegraphs if installed) to
confirm/refute the Phase B ranking; then optimization loop. **Gate per
change**: corpus 87/87 ε=0 + fuzz + perf-corpus byte-exact stay green;
re-measure the baseline after each landed change (append a column/row to
BASELINE — history is part of the deliverable).

## Gate definition (the ≤2×)

TOTAL wall time over corpus-perf, ours ≤ 2.0× ref (sum of per-file mins).
Per-file ratios are reported; per-file outliers >2× get individual
attention in Phase C but the wave gate is the total. Rationale: the corpus
classes deliberately weight different subsystems; a total bound with
per-file visibility prevents gaming by one class while keeping the stop
rule simple.
