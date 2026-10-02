# Witness record — TA fix wave (ruling-9 spec-semantic parity)

- date: 2026-10-03
- witness: allium:witness (independent, non-interactive)
- witnessed HEAD: master `0ecb8013e46dbd1844175458c7c7bbea07eccd41` (13 commits,
  `cf728a1..0ecb801`); unchanged during the witness run. Working tree carried only
  `.allium-loop/timings.jsonl` and `migration/cost-log.tsv` modifications (the
  controller's perf-baseline appends) — outside the witnessed snapshot.
- claim witnessed: the port holds the same specification semantics as the C oracle
  (Graphviz 16.1.0 reference build) on every surface covered by the 11
  `docs/specs/allium/*.allium` specs, with the documented residuals (c) nop-pipeline
  node-xlabel producer gap, (d) html-like node xlabel raw-text shape, and two
  intentional crash-for-crash aborts (`flat.c:110`, `dotsplines.c:1559-1562`).
- method: pinned snapshot of master (`git archive` → /tmp/ta-witness, oracle
  symlinked in); every check re-derived from runner/source ground truth, not prose.

## Checks

1. snapshot — PASS. Snapshot built; oracle resolves (`dot -V`: graphviz version
   16.1.0 (20260904.0139)); commit list matches the claimed 13.
2. spec validity — PASS. `allium check` on 11/11 specs: **0 errors**. One
   warning (`allium.definition.unused`, `DiagnosticLevel`, cgraph-core.allium:63) —
   warning severity, not an error; recorded, no action.
3. oracle pins — PASS, one bookkeeping discrepancy. `cargo test --release --
   --ignored` (snapshot, exit 0): **34 ignored test fns + 2 doc-tests = 36 passed,
   0 failed**. Breakdown: ta_fix_c 16, rank_c 7, mincross_c 5, parser 2,
   dotsplines.rs unit pins 2, fmt_c 1 (34.4s), lexer_c 1. ta_fix_c.rs declares
   exactly 16 fns / 55 pin invocations — declared = ran = passed. DISCREPANCY: the
   wave claim's "27 = 20 pre-wave + 7 new" is stale; actual 18 pre-wave (16
   tests-dir + 2 src unit pins), 16 new, 34 fns total. Coverage exceeds the claim;
   nothing fails. Bookkeeping-only.
4. crash-for-crash honesty — PASS. Reference run by the witness on the three exact
   ta_fix_c.rs seeds, -Tplain: vspace seed and both flat_limits seeds → **rc 139
   (SIGSEGV), 0 stdout bytes, 0 stderr bytes** — the pins' ref-side assertion is
   real. Port on the same seeds → rc 101, 0 stdout bytes, stderr anchors
   `dotsplines.c:1559-1562` / `flat.c:110`. Both anchors verified at exactly those
   lines in graphviz-16.1.0 (flat.c:110 `rank = GD_rank(g)[r].v;`;
   dotsplines.c:1559-1562 the `prevr` selection whose `v[0]` read underflows at
   r==1 with EDGE_LABEL).
5. no weakened tests — PASS. Wave diff on `graphviz/tests/`: ta_fix_c.rs (new) +
   parser.rs only — 7 assertion lines whose expected values were corrected
   (%2→%3, ["%2","%3"]→["%3","%5"], %2→%3; the A3 shared-odd-counter fix), all
   still strict equalities, oracle-backed by the passing A3 pins. `pin_cluster_ids`
   (added mid-wave a3fca7d) replaced by whole-file `pin_fmt` pins (291f3d7, ruling
   e) — a strengthening. No `#[test]` deleted; no loosened assertion; no moves.
6. C-anchor spot-checks — PASS (11 anchors read in the C tree):
   dot-rank-order: rank.c:170-182/:179/:180 (edgelabel_ranks, minlen doubling,
   integer ranksep halving) exact; mincross.c:159-160/:1754-1755 (MinQuit 8,
   MaxIter 24, Convergence .995) exact; rank.c:545-546 (BACKWARD_PENALTY,
   STRONG_CLUSTER_WEIGHT = 1000) exact; rank.c:512/:1088 (dot1_rank/dot2_rank
   edgelabel_ranks call sites) exact; rank.c:352-369 (collapse_sets) exact.
   dot-position-routing-emit: dotsplines.c:36/:38/:39 (NSUB 9, MINW 16, HALFMINW 8)
   exact; emit.c:2364 (SEP 2.0) exact; position.c:127-154 (dot_position) exact;
   dotsplines.c:1783 straight-run thresholds — statement starts 1783, the
   (4+1 : 2+1) constant sits on continuation line 1784 (granularity note only).
7. residual documentation — PASS. README known-gaps carries the nop node-xlabel
   residual (README.md:157-162) and matches the code (rich/mod.rs:802-807 "the nop
   pipeline has no producer for it"; rich/mod.rs:1142-1161 plain-arm-only node
   xlabel). The html-xlabel raw-text shape is documented (dotinit.rs:261-265;
   cross-ref rich/mod.rs:1147-1148); both paths feed the raw string to
   `make_plain_label` (no html parse) — docs match code.
8. independent byte sweep — PASS. Witness's own sweep over `corpus.list` (87 files)
   × {-Tsvg, -Tcanon} from the snapshot's cross-validate/, comparing rc + stdout +
   stderr byte-exactly vs the ref: **174/174, 0 mismatches**.

Supplementary convergence evidence: full non-ignored release suite in the snapshot
**424 passed / 0 failed (exit 0, 26 suites)**. No blocking question parked:
cgraph-core's four open questions all carry explicit controller rulings, and the
two the wave falsified (counter observability; static-buffer freshness) are
superseded with new rulings + pins — re-verified live by the witness (ref and port
both print `%3`/`%5` for `digraph{ "%1" -> "%2" }`, byte-identical). Not counted:
red-before-green (code-first fix wave — no red log exists to witness).

## Violations / discrepancies

- [bookkeeping, minor] Wave claim's pin-count figures (27 = 20 pre-wave + 7 new)
  understate the actual suite (34 pin fns + 2 doc-tests; 16 new in ta_fix_c.rs).
  Ground truth: runner counts, cf728a1/master `#[ignore]` tallies. Routing:
  correct the claim text / record keeper only — no loop action; every pin passes
  and coverage exceeds the claim.
- [granularity, informational] dotsplines.c:1783's threshold constants sit on
  continuation line 1784. Routing: none required.

## Verdict

PASS — the ruling-9 TA parity claim holds on this evidence: 36/36 ignored runner
passes, full suite 424/0, corpus sweep 174/174 byte-exact, 11/11 specs at 0 errors,
crash-for-crash pins verified against a real silent reference segfault with the
port's defined rc-101 anchored aborts, anchors accurate, residuals documented and
matching the code — with the named residuals and the pin-count bookkeeping
correction above.

witness: PASS · checks 8/8 · pins 34 fns + 2 doctests, 0 failed (claim text said 27 — stale, coverage larger) · tampering none · anchors 11/11 · sweep 174/174 · suite 424/0 · record docs/specs/2026-10-03-ta-witness.md
