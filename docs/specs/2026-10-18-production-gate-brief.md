# Production gate brief — the Glean-style checker dispatch ( drafted 2026-10-18 )

The user's directive (2026-10-07): after ALL functionality ports, follow
`/home/nzinfo/src.parser/Glean`'s process — dispatch checkers to verify
migration quality, then the final 生产可用 determination **(user-owned
verdict)**. This brief pre-structures that dispatch so it can fire the
moment the user calls the gate.

## Trigger precondition

- M2 formally complete: the circo full close pass lands ≤ 2.0 (running;
  all other 7 engines already have BASELINE rows under the ceiling).
- The optimization phase's endpoint is the user's call: the standing
  aspiration is every engine ≤ 1.0; the measured state at drafting is
  sfdp 1.18 / neato 1.04 / patchwork 1.02 over parity — with patchwork's
  legs at 20-130 ms (noise-level; a re-measure on a quiet machine is
  required before chasing), neato's known real gap = the wideflat leg
  (1.31; the stress solver's dense path, ledger #47), and sfdp's
  post-fix profile FLAT (diffuse solver math).

## The three checkers (dispatch in parallel, foreground, per Glean)

### Checker J — the judge's mutation self-test (the gate audit)

Glean's law: *the judge is not trusted until every mutation is CAUGHT.*
Our judge is the byte-exact cross-validation battery; its self-test has
never been run. The checker:

1. Inventories the gate surface: `sweep_formats.sh` (5 formats × 97
   corpus × 8 engines), `cross_validate.rs` (the golden gates),
   `canon_fuzz`, `randiff_batch.sh`, the `#[ignore]` oracle pins, and
   the per-engine `*_c.rs` pin suites.
2. Applies N (target ≥ 15, drawn by lot across layers) DELIBERATE
   mutations to a scratch build of the port — e.g. flip a rounding
   operand in `render::fmt`, drop one emit row, swap an edge-walk order
   key, change one error text, off-by-one a rank bound, perturb an RNG
   consumption site — each a *different defect class*.
3. Verifies EVERY mutation is caught by at least one gate, and records
   WHICH gate caught it. Any surviving mutation = a gate hole = a
   required gate addition (fail-on-BASE proven) before the gate can
   pass.
4. Restores the tree; the mutations never land.

Verdict: PASS = the battery demonstrably cannot miss the defect classes
it claims to cover.

### Checker A — semantics review (opus)

Adversarial read of the migration against the C oracle: sample the
hazard classes the ledgers name (enumeration orders, tie-breaks, error
texts verbatim, RNG stream shapes, the DEV classes' documentation
honesty, the float-formatting exactness law) across ALL eight engines —
not re-reading the waves' own review trails, but fresh-eyes probing of
the binary vs `ref-root/bin/dot` on adversarial inputs (the W3 witness's
randomized-differential method: hundreds of random graphs × 3 formats).

### Checker B — obedience review (opus)

Adversarial read of the PROCESS artifacts: RULEBOOK laws vs the tree
(§1 zero-dep/no-unsafe/no-threads; the banned-container and
float-formatting laws), every "known divergence" claim traced to its
DEV-class documentation, every `#[ignore]` pin panic-when-oracle-absent,
no weakened tests in the branch history (the W7/W8 witness method, run
once over the whole history), ledger claims spot-reproduced (the
"report claims are audited" law).

## Controller duties during the gate

- Verify every checker finding's evidence FIRST-HAND before accepting
  (Glean's recorded lesson: reviewers' cites have been wrong before).
- Refute wrong findings publicly in the gate report.
- The gate report lands in `docs/specs/` with the checkers' raw outputs.

## The verdict

生产可用 or not — **the user's alone**, on the gate report. The port's
known-gaps document (README) must be final at that point: every
documented deviation (DEV-001..012 classes, the no-oracle legs, the
clock-corner BUG-rule shapes) restated in user-facing terms.
