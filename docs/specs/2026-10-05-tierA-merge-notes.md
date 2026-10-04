# Tier A merge notes — controller checklist (2026-10-05)

Unification jobs at the W3/W4(/W5) merges. Law: first merger rebases
nothing; the second rebases and adopts. Merge order = witness completion
order; jobs below apply at the SECOND of the two, unless noted.

1. **lib/label R-tree — two copies in flight.** W3: `Rtree` inside
   `common/xlabel.rs`; W4: `common/label_index.rs`. Both now carry the two
   semantic fixes (combine = fmin on BOTH sides, rectangle.c:96-101;
   equal-hilbert-key insert NEWER-first, Dtobag/dttree.c:229-235). Keep
   ONE (prefer the standalone file, W4's, moved to shared; W3's CandidateScan
   consumers re-pointed). Delete the other. Both corpora byte-proven.
2. **equivEdge — three implementations.** W3: sorted-Vec + field-wise
   comparator (faithful; cmpitems is TOTAL). W5: BTreeMap bit-key
   (DIVERGES: to_bits splits ±0.0 that C merges). W4: linear scan in arena
   order (empirically byte-exact, leader choice unproven for mixed
   classes). Ruling: W3's field-wise version is the substrate; W5/W4
   consume it at rebase. NaN-port cmpitems note (W4 advisory A7) folds in
   here: C treats NaN slots as EQUAL.
3. **Dispatch seam — W4's convention wins.** The free `gvc::layout()`
   (the pre-Job entry nop_c pins) routes through `engine.plugin()`; the
   nop_c unimplemented list SHRINKS as engines land. W4 already flips
   Twopi (its fix wave updates the pin). W3 must do the same for Osage at
   rebase (today W3's CLI dispatches via the plugin table while the free
   fn still freezes Osage at the M0 boundary — nop_c green for the wrong
   reason). Also fold in W4's `landed()` helper (gvc.rs, gate-sweep use).
3b. **Per-tail walk order (W3.1 F1 class) — audit W4/W5 at rebase.** W3.1
   converted all seven per-tail out-edge walks to the cgraph
   agfstout order ((head AGSEQ, edge AGSEQ), edge.c:388-402) via a shared
   out_edge_walk helper, plus the maze updateWts fixed-isBend and the LIVE
   (self-disturbing) dtflatten walk. W4's twopi per-tail walks (self-arc
   chains, equivalence classes) and W5's neato equivalents must adopt the
   same helper at rebase and re-run a randomized differential batch —
   these gaps are corpus-unreachable and invisible to the standard gates.
4. **DFLT_SAMPLE 8→20.** W4 has 20 (C const.h:105 — correct; W1's 8 was
   stale). W5 still carries 8: at W5's rebase resolve to 20 and FULLY
   re-gate (the poly sample stream feeds genRound paths).
5. **Advisory fold-ins (W4 review A2/A5/A6).** pack.rs compute_bb mixes
   scratch/model label rows — document or unify before W5/W6 reuse.
   chkPort warning order (AD-1 class) stays parked. A3: after W3 merges,
   re-point splines=ortho's loud-refusal anchor/dispatch at W3's router;
   CURVED anchor cites the bend site (routespl.c:989), not a dispatch site.
6. **Sweep CRASH_FOR_CRASH named list** (W4 reviewer proposal, adopted):
   sweep_formats.sh judges engine|format|file legs PASS only when
   ref rc 139 ∧ port rc 101 ∧ both stdouts empty, printed as an explicit
   named line, subtracted like DEV-004. Lands on master with the first
   close that needs it (W4). Consistent with user-contract Ruling 1.
7. **nop_c lesson (process).** Wave gates MUST run
   `cargo test --workspace --no-fail-fast` — fail-fast hid a wave-caused
   red (the stale Twopi-refusal pin) from implementer, controller re-run,
   and first witness pass alike.
8. **W5 parked voronoi twin seed** lands with W5's close; merge-time
   golden regen on master uses M2_ENGINES=neato (now additive-safe per
   daf2bcd) + a default-mode full regen by the controller at the close.

## Interim states (2026-10-05, deliberate + self-healing)

- **master's engine_groups gate is RED right now**: the shared golden/
  carries sibling-wave groups (twopi/neato/osage) that master@329d232
  doesn't implement. corpus_canon stays green (88-corpus direction).
  Self-heals at the FIRST Tier A merge (W3 brings the orphan-golden
  filter + engine-refused probe; W4 brings landed()). No close gates on
  master until then. Deliberate, documented — not a regression to fix
  on master directly.
- **Merge order**: W3 first (its W3.1 F1 fix is the only gate left),
  then margin-fix may rebase (heals its 2 cross_validate reds the same
  way) but its CLOSE waits for W4 too (needs landed() for the neato/
  twopi groups). W4's merge waits for W5's vAdjust (ngk10_4 ×2 —
  master keeps its all-green-at-close invariant).
- **arith.h:48 ROUND is sign-branched** (`(f>=0)?(int)(f+.5):(int)(f-.5)`)
  — margin-fix's round_up transcribes it incl. the C-UB overflow →
  i32::MIN x86-64 determinism (pinned). The W4 review's "(int)(f+.5)"
  quote was the positive arm only (B4's input is clamped-positive — no
  impact). Prefer the general round_up at any merge collision.
