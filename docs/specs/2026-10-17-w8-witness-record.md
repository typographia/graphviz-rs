# W8 (sfdp) witness record — independent falsification attempt
Branch `w8-sfdp` @ 59f5403, worktree `/home/nzinfo/worktrees/w8-sfdp`. Port binary rebuilt: `cargo build -p graphviz-rs` → Finished (no work). Ref: `cross-validate/ref-root/bin/dot` (16.1.0). All commands run first-hand 2026-10-17.

## C1 — the central stub contract: CONFIRMED (one nuance)
- `target/debug/dot -Ksfdp -Tplain cross-validate/corpus/ER.gv` → rc 1, 1 stderr line `Error: remove_overlap: Graphviz not built with triangulation library`, stdout 2090 bytes, byte-identical to ref (cmp clean).
- `cross-validate/corpus/custom/custom-empty.gv` → rc 0, 0 stderr lines, 17 bytes stdout, byte-identical to ref.
- Latin1.gv → rc 1, correct stub line + the charset width warning on BOTH binaries; stdout DIFFERS from ref at byte 50. This is DEV-004 (ref nondeterminism), NOT a port bug: 3 consecutive port runs → 3 identical md5s (`563373e3…`); 5 consecutive ref runs → 5 distinct md5s (see C2).
- Nuance vs claim wording: "exactly one stderr line" holds only for pure-ASCII inputs; Latin1 adds the pre-existing `Warning: no value for width of non-ASCII character 195` line — ref prints the same 2 lines. Matches ref exactly, so contract = "identical to ref", which holds.
- Once-flag scope: `printf 'graph a { a -- b }\ngraph c { c -- d }\n' | dot -Ksfdp -Tplain` prints the Error line exactly once, rc 1 — byte-identical to ref on the same input. Code: `graphviz/src/layout/sfdp/mod.rs:78` `static OVERLAP_STUB_FIRED: Cell<bool>` with reset at `cli::run` start via `crate::layout::sfdp::reset_overlap_stub()` (`graphviz/src/cli.rs:1090`, added by this branch). Per-invocation, not process-static. CONFIRMED.

## C2 — the gates: all re-run; sfdp sweep does NOT reproduce on the branch tree
- `MINE=$PWD/target/debug/dot bash cross-validate/sweep_formats.sh sfdp` → **484/485 byte-identical, 0 CRASH_FOR_CRASH, 0 DEV-004 skips, 1 FAILURE**: `FAIL -Ksfdp -Tplain Latin1.gv (rc 1 vs 1)`. The claimed "named `sfdp|plain|Latin1.gv` DEV-004 skip" is NOT on the committed branch tree: `grep sfdp cross-validate/sweep_formats.sh` — the NONDETERMINISTIC array has 7 entries, no sfdp. Explanation (not an excuse invented by me): the branch base is 832a9a9; master is 2 commits ahead (6fcfd95 = "the sfdp|plain|Latin1.gv DEV-004 row (W8 close, controller-side)" + e592b21 ledger). `git merge-base master HEAD` = 832a9a9. The skip exists only on master; the claimed 484+1skip+0fail is the POST-REBASE tree, not the committed tree. Arithmetic 97×5=485, 484+1=485 checks out.
- DEV-004 premise verified live: 5× `ref-root/bin/dot -Ksfdp -Tplain corpus/Latin1.gv` → 5 distinct md5s (a828f217…, 146afbbb…, 5d7d3016…, 9d4cdf2a…, 195346dc…). The skip is factually justified; it is just not on this tree.
- `MINE=… sweep_formats.sh fdp neato dot` → 1452/1455, 3 DEV-004 skips, 0 failures. CONFIRMED exactly as claimed.
- `bash cross-validate/c_harness/randiff_batch.sh sfdp` → 600/600 byte-identical, 0 failures. CONFIRMED.
- `cargo test --workspace --no-fail-fast` (debug) → every result line 0 failed. CONFIRMED. `--release --no-fail-fast` → all 0 failed. CONFIRMED. `-- --ignored` → all 0 failed. CONFIRMED.
- `cargo clippy --workspace --all-targets` → 0 warning/error lines, Finished clean. CONFIRMED.

## C3 — the load-bearing quirk: CONFIRMED
- C ground truth `/home/nzinfo/src.svg/graphviz-16.1.0/lib/sfdpgen/spring_electrical.c:163`: `d += (coord[dim*(int)i+k] - coord[dim*ja[j]])*(…)` — second term has NO `+k` inside the dim loop. Read directly.
- Port `graphviz/src/layout/sfdp/spring_electrical.rs:174-193`: `let xj = coord[dim * jj];` hoisted outside the k loop, `t = coord[dim*i+k] - xj`. Verbatim transcription with a do-not-repair doc comment naming the oracle value 0.34823282245360243.
- No repaired duplicate: `grep -rn "dim \* jj|dim\*jj|average_edge" graphviz/src/` outside spring_electrical.rs → zero hits. CONFIRMED.

## C4 — shared-surface surgery: CONFIRMED
- `graphviz/src/layout/neato/engine.rs:2147` `geometry_stage`: the inch-space translate (`positions.pos[n] -= bb.LL/72`, coords recomputed as 72×translated inches) matches the documented rounding rationale; `neato_set_aspect_engine` (:2287) parses `ratio`, and `if ratio_kind == RatioKind::None { return false; }` (:2327) precedes the size parse, the (xf,yf) computation, the coords scale and the scaleBB (:2400-2407). No mutation before the early return. CONFIRMED.
- Sanity: covered first-hand by the full fdp/neato/dot sweep above — 1452/1455, 0 failures, incl. every neato corpus leg. No behavior change detectable.

## C5 — no weakening: CONFIRMED
- `git diff master..HEAD --stat -- graphviz/tests/` → only `graphviz/tests/nop_c.rs` (28+/12−). Full diff read: the old `assert_eq!(layout(&mut g, Engine::Sfdp), Err(Unimplemented(…)))` was replaced by a loop asserting NO engine returns Unimplemented for all 8 engines + a new `sfdp_layout_is_landed` test asserting sfdp layout succeeds on a 3-cycle. Per the law (killed failure → failing test), this is the correct shape; the stub-refusal assertion died with the stub and its replacement (`sfdp_layout_is_landed` + the assert_ne loop) fails if sfdp regresses. No new `#[ignore]`, no whitelist/silent-pass entries anywhere in `git diff master..HEAD`. CONFIRMED.

## C6 — UnportedEngine retirement: CONFIRMED
- `grep -rn "UnportedEngine" graphviz/src/` → 2 hits, both doc comments (`gvc.rs:53`, `gvc.rs:150`) referencing the retired type; no type definition, no consumer, no silenced expectation.
- `gvc.rs`: `struct SfdpEngine` replaces `UnportedEngine(Engine)`; dispatch `Engine::Sfdp => &SFDP_PLUGIN` replaces `other => Err(Unimplemented)`; the `other =>` catch-all arm is GONE (all 8 engines enumerated).
- The pin exists and runs (passed in the debug test run): `nop_c.rs:720 layout_reports_unimplemented_engines` walks Dot/Patchwork/Osage/Twopi/Circo/Neato/Fdp/Sfdp asserting none is Unimplemented. CONFIRMED.

## C7 — the RNG contract: CONFIRMED
- C ground truth read directly: `spring_electrical.c:62` `ctrl.random_seed = 123`; srand sites :283/:423/:558/:719; `Multilevel.c:104` `gv_permutation(m)` before any srand → draws the process-start (srand(1)) stream via `gv_random` → `rand()` (`lib/util/random.c:55`).
- Port: `spring_electrical.rs:90` `random_seed: 123`; `rng.srand(ctrl.random_seed as u32)` at exactly :301/:410/:552/:709 (the four kernel entries); `mod.rs:435` `take_process_streams()` threads the process rand stream into `sfdp_layout_scoped` → Multilevel; `multilevel.rs:66 gv_permutation(rng, …)` / :132 draws from that pre-srand stream. Wiring matches C. CONFIRMED.

## C8 — the ledger claim vs reality: CONFIRMED with one precision
- Branch tree's RULEBOOK lacks the close-chain entry (branch is behind master; master's e592b21 holds it). Master's ledger claims: handback #2 accepted, 484/485 + 1 named DEV-004 skip + 0 unexplained, branch 15 commits over 832a9a9, "one trivial rebase over 6fcfd95 lands at merge", witness dispatched.
- Reality: 15 commits over 832a9a9 — TRUE (`git log master..HEAD` would be 17 over current master tip; merge-base = 832a9a9 exactly). Witness dispatched — TRUE (this document). The 484+skip+0fail numbers are true ONLY of the post-rebase tree; on the branch tree itself the sfdp sweep is 484/485 + 1 FAIL (see C2). The ledger DOES disclose the rebase, so this is a precision issue in the gate claim as handed to me, not a dishonest ledger.

## Not disclosed by the implementer's report / findings
1. **The sfdp sweep gate does not pass on the committed branch tree** — 1 real failure (`-Ksfdp -Tplain Latin1.gv`) because the DEV-004 skip lives in master's 6fcfd95, not in this branch. Benign (skip premise independently verified: 5 runs 5 md5s; rebase disclosed in ledger) but the claim as written is un-reproducible on the tree I was told to test.
2. **Debug leftovers in W8 code**: `graphviz/src/layout/neato/engine.rs:2207` has an env-gated `W8_DEBUG` eprintln inside geometry_stage, added by branch commit 8636a34 (the commit 59f5403 claims to have "stripped the last debug leftover" — it only cleaned quadtree.rs). Also ~20 pre-existing `W5_DEBUG_SOLVER` hooks, inert without the env var. Cosmetic, not correctness.
3. Everything else reproduced exactly as claimed, first-hand.
