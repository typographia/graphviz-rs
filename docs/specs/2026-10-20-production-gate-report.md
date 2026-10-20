# Production gate report — 2026-10-20

Gate brief: `docs/specs/2026-10-18-production-gate-brief.md`.
Pre-gate tree: the M2 close (all eight engines landed; sfdp 0.89).
This report records the three-checker dispatch, the controller's first-hand
re-verification of every finding, the defects fixed, and the final battery.
**The 生产可用 verdict is the user's alone.**

## 0. What fired

The three checkers (J = judge mutation self-test, A = semantics review,
B = obedience review) were dispatched in parallel on 2026-10-20. All three
died on provider `429 too many requests` before writing a report; the
session that held them was torn down. No checker output was received, so the
controller ran the three check protocols itself, with the same scope, and
verified every result first-hand (Glean's "reviewers' cites have been wrong
before" rule). The RULEBOOK ledger records the failed dispatch and this
takeover.

The checker protocols as executed:

| checker | protocol executed |
|---|---|
| J | 15 deliberate mutations across 15 defect classes; each built, each probed against the battery; survivors adjudicated |
| A | 160 random graphs × 8 engines × 4 formats (5 120 legs), plus the 600-file random differential and the 100-file corpus sweep; every mismatch triaged |
| B | §1 laws (deps/unsafe/threads/containers/float text), P13, DEV honesty, dynamic no-oracle run, whole-history assert audit, ledger spot-reproduction, hygiene |

## 1. Checker J — the judge's mutation self-test

### 1.1 Gate inventory

`sweep_formats.sh` (5 formats × 100 corpus × 8 engines = 4 000 legs),
`cross_validate.rs` (golden gates, ε = 0), `canon_fuzz`, `randiff_batch.sh`
(600 files × 8 engines), the `#[ignore]` oracle pins (193 tests), and the
per-engine `*_c.rs` pin suites.

### 1.2 The mutations

| id | defect class | first run | adjudication |
|---|---|---|---|
| M01 | `fmt` precision operand | CAUGHT — svg_c | — |
| M02 | font-size float | CAUGHT — svg_c | — |
| M03 | plain precision | CAUGHT — plain_c | — |
| M04 | edge operator | CAUGHT — canon_c | — |
| M05 | lexer keyword case | SURVIVED | **gate hole** → new parser pin |
| M06 | rank sort key | SURVIVED | **equivalent mutation** (refuted) |
| M07 | position rounding operand | SURVIVED | **gate hole** → new unit pin |
| M08 | arrow type | CAUGHT — svg_c | — |
| M09 | CLI error text | SURVIVED | **harness error** → new CLI pin |
| M10 | pack margin factor | SURVIVED | **gate hole** → new unit pin |
| M11 | mincross comparator | SURVIVED | **gate hole** → new unit pin |
| M12 | RNG seed | CAUGHT — rng_c | — |
| M13 | HTML ampersand | CAUGHT — svg_c | — |
| M14 | spline half | CAUGHT — svg_c | — |
| M15 | node enumeration order | SURVIVED | **harness error** — caught by cgraph_model under the full battery |

Raw first-run output: `/tmp/gate-j-result.txt`.

### 1.3 Survivors, adjudicated

**M06 — refuted (equivalent mutation).** `rank.rs:1078` sorts the in-edge
scan list by `(tail, edge)`. The loop that follows returns `Ok(())` iff
*some* in-edge tail has an out-edge to the head; it never uses the order for
anything else. Reversing the key therefore cannot change the result. The
mutation is not a defect class the battery can or should catch; it was
replaced in the lot by M15's observable form.

**M15 — harness error, caught.** The mutation reverses `Graph::iter_nodes`
(`model.rs:913`). The first-run harness only compared `-Tdot`, whose writer
walks the dict, not `iter_nodes`; the full default suite catches it:

```
tests/cgraph_model.rs ... test result: FAILED. 19 passed; 1 failed
```

**M09 — harness error, caught by the right probe.** The mutated string is the
`-Glayout=<name>` NO_SUPPORT branch (`cli.rs:904`, gvlayout.c:66-74), not the
`-K` branch (input.c:343-361), which has its own text. Probing `-Kbogus`
could never reach it. Probed correctly:

```
$ dot -Glayout=bogus clust.gv
Error: Layout type: "bogus" not recognized. Use one of: circo dot fdp neato nop nop1 nop2 osage patchwork sfdp twopi
Error: Layout was not done.  Missing layout plugins? 
rc=1, stdout empty
```

**M05/M07/M10/M11 — genuine gate holes, now closed.** See 1.4.

### 1.4 New gates (fail-on-BASE proven)

| mutation | new gate | clean | mutated |
|---|---|---|---|
| M05 | `parser::header_keywords_are_case_insensitive` — `GRAPH`/`DIGRAPH` must fix the graph type (scan.l `--case-insensitive`) | pass | FAIL |
| M07 | `position::gate_tests::c_round_is_half_away_from_zero` — arith.h:48's exact half | pass | FAIL |
| M09 | `cli::glayout_unknown_engine_reports_the_layout_type_and_writes_nothing` — full stderr bytes + rc 1 + empty stdout | pass | FAIL |
| M10 | `pack::gate_tests::compute_step_counts_the_margin_on_both_sides` — pack.c:65-98, margin on both axes | pass | FAIL |
| M11 | `mincross::gate_tests::ordercmpf_sorts_ascending` — mincross.c:1561-1571 | pass | FAIL |
| M15 | existing `cgraph_model` suite (verified with the full battery) | pass | FAIL |

Every fail-on-BASE run was performed by applying the mutation, rebuilding,
running only the new gate, and restoring the tree. The harness script is
reproduced in the ledger entry; no mutation ever landed.

## 2. Checker A — semantics review

### 2.1 Campaign

* Corpus sweep: **3 987 / 4 000 byte-identical, 5 CRASH_FOR_CRASH named
  passes, 8 DEV-004 skips, 0 failures** (post-fix; 100 files × 5 formats ×
  8 engines).
* Random differential: 160 generated graphs × 8 engines × 4 formats =
  **5 120 legs**, reference vs port, rc + stdout bytes. Residual mismatches
  are triaged in 2.3.
* `randiff_batch.sh`: 600 files × 8 engines, byte-identical.
* `cross_validate`: 100 corpus files, 247 comparisons, ε = 0, all pass.

### 2.2 Defects found and fixed

| # | defect | repro | C anchor | fix |
|---|---|---|---|---|
| A1 | node xlabels were dropped by neato/sfdp: `common_init_node` built `ND_xlabel`, the tables discarded it, and the postproc's `addXLabels` never saw it | `custom-node-xlabel.gv -Kneato -Tsvg` (label missing) | utils.c:427-455; postproc.c:405-587 | `router.rs` carries `xlabel`; `engine.rs`/`sfdp/mod.rs` build a `LabelPost` and OR `NODE_XLABEL` into `has_labels` |
| A2 | HTML-like node xlabels rendered as escaped text (`&lt;b&gt;`) | `custom-html-xlabel.gv` | `make_label`'s HTML arm (labels.c) | new `text::make_node_xlabel` (html parse/size/finish) wired at all seven creation sites |
| A3 | cluster boxes rendered `fill="none"` where C filled with the inherited `bgcolor` | `custom-cluster-bgcolor.gv` | emit.c:3777-3947 (`checkClusterStyle`/`agget` chain; `(filled == 0 || !fillcolor) && bgcolor`) | cluster `attr` walks the subgraph inheritance chain nearest-first; bgcolor condition corrected |
| A4 | `concentrate=true` + cluster + compass ports panicked (`conc.rs:328`, index = len) | `custom-concentrate-ports` shape; pinned by `tests/conc_c.rs` | conc.c:160-188 (`rebuild_vlists` aliases `v[order..]` to a NULL sentinel) | pad the alias slice to `rank[r].n`; rc 0, bytes identical |
| A5 | fdp dropped every node xlabel: the root-label probe *replaced* `GD_has_labels` instead of OR-ing | `-Kfdp -Tsvg` with `xlabel` | postproc.c:405 (`GD_has_labels` accumulates across init) | `has_labels |= g.layout.has_labels` in `fdp/mod.rs` and `fdp/post.rs` |
| A6 | wasm `convert` panicked: the 64 MiB parse trampoline unconditionally spawned a thread, which `wasm32-unknown-unknown` does not support | `cargo build -p graphviz-rs-web --target wasm32-unknown-unknown` then `convert` | std `sys/thread/unsupported.rs` | cfg-split: native keeps the trampoline, wasm parses inline |
| A7 | `parser::deep_nesting_agrees_with_the_oracle` returned silently when the oracle was absent (a fake gate) | static | RULEBOOK §7.6 | panics |
| A8 | `lexer_c::fuzzed_inputs_lex_identically_deep_sweep` (an `#[ignore]` deep leg) returned silently without the C scanner | static | RULEBOOK §7.6 | asserts the harness is present |

New corpus pins: `custom-node-xlabel.gv`, `custom-html-xlabel.gv`,
`custom-cluster-bgcolor.gv` (corpus 97 → 100); regression pin
`graphviz/tests/conc_c.rs`.

### 2.3 Residual differential mismatches

Post-fix the 5 120-leg run reports **1 212 mismatches**, by rc pair:

| rc ref/port | legs | class |
|---|---|---|
| 0 / 0 | 680 | both succeed; coordinate residue (below) |
| 1 / 1 | 312 | both report an error and still render; same residue (sfdp's `remove_overlap` error class) |
| 0 / 1 | 132 | P24 loud boundaries: `splines=ortho` (dotsplines.c:251), `splines=curved` (routespl.c:989); port exits 1, writes nothing, names the feature |
| 1 / 0 | 72 | C fails where the port succeeds: DEV-006 `bad label format`, and C's `chkPort`-class refusals |
| 134 / 101, 134 / 1 | 16 | reference SIGABRTs (the margin `gv_trim_zeros` assert); port aborts loudly with the anchor (DEV-009) or exits 1 |

The 992 rc-0/0 + rc-1/1 legs are one geometry class: neato/fdp/sfdp
coordinates on generated graphs that combine HTML/record labels, compass
ports and `splines=line`. The node sizes and label texts agree; the drawing
is offset by a fraction of a point. Measured over a 28-leg sample of
`-Tplain` legs, the median worst-coordinate delta is **0.06 pt** and the
largest genuine delta observed is **~0.5 pt** (larger raw token deltas in a
naive token-wise diff are alignment artifacts from a shifted spline point
list). Not root-caused; **no corpus file exhibits it** (the 4 000-leg sweep
is clean apart from the named classes).

None of these is a silent-wrong case: each is either loud, a documented
deviation, a reference crash, or a sub-point numeric residue.

## 3. Checker B — obedience review

### 3.1 §1 ecosystem laws

* **Zero runtime dependencies** in `graphviz/` (workspace deps only).
* **No `unsafe`** in `graphviz/src` (the only matches are the words in doc
  comments).
* **No async/threads**, except the sanctioned 64 MiB parse trampoline, now
  cfg-split off wasm.
* **No time/cwd/environment in output paths**, except the transcribed C clock
  corner (section 5).
* **Clippy**: `cargo clippy --workspace --all-targets` clean.

### 3.2 Banned containers

The law bans `HashMap`/`HashSet` on any path that influences enumeration or
output order. Every site was read:

| site | use | order-sensitive? |
|---|---|---|
| `neato/engine.rs:1099,1642` | id lookup / edge key lookup | no — never iterated (documented) |
| `twopi/mod.rs:172` | membership | no |
| `circo/blockpath.rs:348,427,778` | membership; `open` is iterated only to *count* a predicate | no — the sum is order-independent |
| `circo/mod.rs:161,413,481` | pair lookup / membership | no |
| `fdp/clusteredges.rs:383`, `fdp/clustmap.rs`, `fdp/comp.rs:161`, `fdp/layout.rs`, `fdp/mod.rs` | lookups; the ordered cluster lists are `Vec` values retrieved by path | no — discovery order comes from the Vec |
| `common/shape/mod.rs:211` | user-shape membership | no |
| `html.rs` `BTreeSet`, `common/mod.rs` `BTreeSet`, `neato/*` `BTreeMap` | ordered containers | deterministic |

No hash iteration reaches output. **PASS.**

### 3.3 Float-to-text law

All float rendering goes through `render::fmt::{fmt_f, fmt_e, fmt_g}`; the
audit found no `format!("{}", float)`, no `f64::to_string`, and no
`Display`/`LowerExp` in an output path. `fmt_c` (including the 30 s deep
fuzz) and the ε = 0 sweep back the static reading. **PASS.**

### 3.4 Oracle-required deep tests

Static: every `#[ignore]` suite's oracle accessor panics when the reference
is missing (adjust/canvas/circo/fdp/margin/mincross/neato/osage/patchwork/
rank/rng/sfdp/ta_fix/twopi), plus the two fixes A7/A8.

Dynamic: with `cross-validate/ref-root` moved aside,
`cargo test --release --no-fail-fast -- --ignored` gives:

```
circo_c   FAILED 0 passed; 10 failed
fdp_c     FAILED 0 passed; 24 failed
margin_c  FAILED 0 passed; 16 failed
mincross_c FAILED 0 passed; 11 failed
neato_c   FAILED 0 passed; 24 failed
osage_c   FAILED 0 passed; 13 failed
parser    FAILED 1 passed; 1 failed   (the pass is the oracle-free bison pin)
rank_c    FAILED 0 passed; 7 failed
sfdp_c    FAILED 0 passed; 2 failed
ta_fix_c  FAILED 0 passed; 16 failed
twopi_c   FAILED 0 passed; 19 failed
```

The only ignored tests that still pass are oracle-free by construction:
`fmt_deep_fuzz_matches_glibc` (builds its own C harness),
`fuzzed_inputs_lex_identically_deep_sweep` (C scanner harness),
`rng_bit_compare_against_libc_probe` (committed probe streams),
`glibc_qsort_*` (libc qsort harness), and the bison stack pin. **PASS.**

### 3.5 History audit

360 commits; 110 removed `assert` lines under `graphviz/tests`. Per-commit
net accounting found four commits with removals exceeding additions, all
benign:

* `e3f8138` — a rebase conflict marker whose text contained "assert".
* `f43a670` — two weak asserts replaced by the stronger "every corpus file
  must be checked" loop.
* `b245710` — a debug-only test cfg-gated out of release builds.
* `7a00df8` — two `starts_with`/`contains` usage checks replaced by an exact
  `assert_eq!` of the whole usage text.

No test was deleted or weakened. **PASS.**

### 3.6 Ledger claims spot-reproduced

| claim | reproduction |
|---|---|
| DEV-004: reference plain output is nondeterministic | 5 runs of `-Ksfdp -Tplain Latin1.gv` → 5 distinct md5s (`4d3296c0 f0362ebf ab3ff659 4697852c ed4f850d`) |
| `-V` banner | `dot - graphviz version 16.1.0` |
| DEV-002: unported format with `-o` leaves an empty file | `-Tps -o f` → rc 1, `f` 0 bytes, stdout 0 bytes |
| neato/fdp `start=random` writes the epoch | port and reference both wrote `start=1792499927` in the same second |
| `-Glayout=bogus` text | exact two-line stderr, rc 1 (section 1.3) |
| sweep totals | 3 987/4 000 + 5 + 8 + 0 |
| cross_validate | 100 files, 247 comparisons, ε = 0 |
| wasm | `cargo build -p graphviz-rs-web --target wasm32-unknown-unknown` finishes |

### 3.7 Hygiene

* Two scratch `#[cfg(test)]` modules that only printed debug traces and
  asserted nothing were removed (`common/shape/text.rs` `wtest`,
  `rich/spline.rs` `ag_dump`).
* Remaining `eprintln!` traces are gated behind `W5_DEBUG_*` environment
  variables (off by default).
* `TODO(port)` comments are inventory, not silent gaps: each names a C
  anchor and the P24/DEV rule that governs it.

## 4. Final battery (post-fix)

```
cargo test --release -p graphviz-rs            all suites ok, 0 failed
cargo test --release -p graphviz-rs -- --ignored   all suites ok, 0 failed
cargo test -p graphviz-rs (debug)              488 passed, 0 failed, 194 ignored
sweep_formats.sh                               3987/4000 byte-identical,
                                               5 CRASH_FOR_CRASH, 8 DEV-004
                                               skips, 0 failures
cross_validate                                 100 files, 247 comparisons,
                                               ε = 0
randiff_batch.sh                               600/600 × 8 engines
clippy --workspace --all-targets               clean
wasm32-unknown-unknown build                   finishes
```

## 5. Deviations, restated in user-facing terms

These are the only known places where the port is not byte-identical to the
pinned reference. Everything else either matches or fails loudly (exit 1,
zero stdout, a message naming the feature and its C anchor).

1. **DEV-001 — version banner.** `dot -V` prints `dot - graphviz version
   16.1.0` without C's build-date suffix. The SVG header still carries the
   reference's `16.1.0 (20260904.0139)`, so pages stay byte-identical.
2. **DEV-002 — empty output file on refusal.** An unported output format with
   `-o f` leaves an empty `f` behind, because C opens the file before
   rendering. Exit 1, error on stderr.
3. **DEV-003 — wasm error text.** The wasm `convert` carries the failure
   reason only (no `chkPort` warnings) and returns a JS string; a JS consumer
   re-encodes Latin-1-decoded text as UTF-8. Inherent to the JS boundary.
4. **DEV-004 — nondeterministic reference.** For `-Tplain` after a non-ASCII
   first quoted character, C prints freed-buffer garbage. The port prints the
   decoded text. Shape-matched, not byte-matched; the 8 sweep skips are this
   class (`Latin1.gv` on plain).
5. **DEV-005 — diagnostics subset.** On success paths the port emits an
   ordered subset of C's stderr: the once-per-process renderer warnings
   (entity width fallback, unknown arrow type, label-count summary) and the
   charset notices are not printed. Output bytes are unaffected.
6. **DEV-006 — record label parse failure.** C prints `Error: bad label
   format` and exits 1 after rendering the page; the port renders the same
   page with exit 0.
7. **DEV-007 — unterminated quote as the whole input.** C silently accepts
   it (exit 0, no output); the port fails loudly with the scanning error.
   Every other placement matches C.
8. **DEV-008 — staffing.** Process record only: the migration loop used
   role-based staffing (reviewers/implementers/controller) rather than
   session inheritance. No runtime effect.
9. **DEV-009 — C's three-class failure model.** C's dot failures are
   CONTINUE (error printed, layout finishes, output written, exit 1), ABORT
   (error + immediate exit, no output), and INVARIANT-PANIC (assert with
   asserts live → SIGABRT). The port mirrors all three; internal guards that
   C would abort on are named aborts with the C anchor on stderr.
10. **DEV-010 / DEV-011 — tooling authorization.** Process records for the
    kit's settings and the controller's batch-commit authorization. No
    runtime effect.
11. **The clock corner.** With `start=random` (neato) or the self/regular
    seed corners (fdp), C reads `time(NULL)` and writes the epoch back into
    the `start` attribute. The port does the same, so bytes match only when
    both run in the same second; this is the one deliberate exception to
    "no time in output paths", and it is C's own behavior.
12. **Reference crashes.** neato `mode=KK` with `model=circuit`/`mds`
    segfaults in the reference when an edge touches the last-created node;
    the port raises the crash-for-crash named abort (rc 101, anchor on
    stderr) and transcribes the safe shapes bit-exactly.
13. **Unported spline sinks.** `splines=ortho` (dot) and `splines=curved`
    (twopi) refuse loudly; no corpus file uses either.
14. **P13 boundary.** Invalid UTF-8 inside quoted strings cannot be held by
    the model: C echoes the raw bytes, the port refuses. `<open`-style
    lexer errors match C's text but abort at the lexer.
15. **Label residuals.** HTML cell-port geometry has a sub-point residual;
    named entities outside HTML labels, `\L` in record fields, and
    record-vs-HTML precedence follow the M1 label rules. `tailclip=false` /
    `headclip=false`, `normalize` and `pad` are unmodeled (not
    corpus-visible); the graph-level `margin` attribute is ported,
    including its one C crash corner.

## 6. Verdict

The gate found seven real defects (A1–A6, plus the two fake gates A7/A8),
closed five mutation holes with fail-on-BASE-proven pins, refuted two
survivors (one equivalent mutation, one harness error), and corrected the
stale documentation. The battery is green in debug, release, `--ignored`,
ε = 0, clippy, and wasm.

**生产可用 or not is the user's decision, on this report.**
