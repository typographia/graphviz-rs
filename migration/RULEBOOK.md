# Translation Rulebook — C (Graphviz 16.1.0) → Rust

> **The meta-rule: if two agents could answer a question differently, the
> answer goes in this file.** This document is read by every implementer,
> reviewer, and fixer before they touch code. It is read-only inside any loop —
> amendments are queued for the controller and applied between batches.
>
> Distilled from the M0 SDD ledger (rulings P1–P25, 16 tasks + T14b, final
> review SHIP @ `m0-foundation` 7f7521b). Where this file and a task brief
> disagree, **the oracle wins** — see §0.4; then this file; then the brief.

Read this whole document before writing any code.

## 0. Scope and posture

0.1 **This is a behavioral port, not a structure-preserving transcription**
(kit class: *redesign*). Idiomatic Rust module boundaries are chosen by us;
the C source (`~/src.svg/graphviz-16.1.0`, tag e41c710710be080ad37af1b51c6e2f8beffa9ee5)
is the **behavioral oracle**. Strategy B: rewrite at algorithm level, but
enumeration order, tie-break semantics, error text, and escaping must match C
exactly.

0.2 **Compat bar: nominal byte equality.** Output bytes equal C's; coordinates
allow ε (default 0.25 pt; M0 shipped ε = 0 across the whole corpus). Structure,
attribute order, quoting, and float *text forms* are byte-exact — never
"semantically equal".

0.3 **SVG is the only required output path** (target: web/wasm). pdf/ps/etc.
fail loudly (§3). CJK is not this project's concern.

0.4 **The oracle wins over every document.** M0 overturned its own briefs four
times on oracle/source evidence: keywords are case-**insensitive** (flex
`--case-insensitive`, Makefile.am:34 — the ledger's original P14 said the
opposite and was wrong), `-Tcanon` runs a *mutating* rank prefix (`node_induce`,
dot.c:63-72), `-n` does **not** select the nop engine, and plain output is
`write_plain` (output.c:129) fed by the xlabel solver. When a probe or C source
contradicts a brief, the brief loses; record the correction in the task report.

0.5 **Never silently wrong (Ruling P24).** A known-unported C feature must fail
**loudly**: exit 1, zero stdout bytes, a message naming the feature and the C
anchor (e.g. `the root graph label is not implemented …`). A genuinely unknown
name takes C's warning + fallback shape. A guard must never fire on the
accepted corpus. Silent divergence is the one unforgivable defect class.

## 1. Ecosystem adoption — what we use and what we ban

| Area | Decision | Why |
|---|---|---|
| Runtime dependencies | **ZERO** in the lib crate; `wasm-bindgen` only in `web/` | C has none; supply-chain and wasm size. Any new dep needs a rulebook amendment |
| `unsafe` | **BANNED** (M0 shipped zero) | Nothing in Graphviz needs it |
| Async / threads | **BANNED** — single-threaded, C's execution model | Fidelity; wasm target |
| Hash containers | `std::collections::HashMap`/`HashSet` **BANNED** on any path that influences enumeration or output order. All keyed lookup goes through `cdt::Dict` (a structural port of dthash/dtview: HSLOT 256, rehash, move-to-front lookup) | C's dict order is observable in output; Rust hash iteration order is not |
| Float → text | **Only** `render::fmt::{fmt_f, fmt_e, fmt_g}` (glibc `%.*f`/`%.*e`/`%.*g` transcriptions, bignum-backed). Rust's `Display`/`LowerExp` on `f64` is banned in output paths | Rust and glibc disagree on rounding/exponent forms; the bar is C's bytes |
| Bytes ↔ text | **P13 projection**: input boundary reads raw bytes → one `char` per byte (Latin-1); output boundary projects `char` → byte, `> 0xFF` is a bug (`debug_assert!`). Never `read_to_string`/`fs::read` on graph input | C is byte-oriented; ISO-8859 corpus must round-trip byte-exactly while staying valid `&str` |
| Error model | C's exit codes (0 ok, 1 error, 2 missing file, 3 multiple) and stderr text **verbatim**; internally `io::Result`/`Result` with C-text errors | The CLI is a drop-in |
| C globals (`Nop`, `verbose`, …) | Fields on `Job` / `Layout` / parsed options — no `static mut` | Ruling P15: documented field additions to the model are fine |

## 2. Constructs with no equivalent — one canonical mapping each

| C construct | Canonical Rust translation | Notes / evidence |
|---|---|---|
| `agfstnode`/`agnxtnode` enumeration | **AGSEQ creation order** (Ruling P16). Canon node order = creation order, *not* Dict bucket order | Oracle-proven; Dict/MTF kept for semantic alignment only |
| Out-edge walk `agfstout`/`agnxtout` | Edges grouped by tail in node order, within a tail sorted by **(head AGSEQ, edge AGSEQ)** | edge.c:381-396; `a->c;a->b;a->a` prints `a->a; a->b; a->c` |
| Attribute enumeration | Sorted by attribute name, built-in `label` mixed in alphabetically | agwrite |
| C pointer identity (shared subgraphs, mirrored edges) | Model nodes/edges shared via `Rc`-like structure in `cgraph/model.rs`; ancestor-chain fan-out on `set_edge_attr` (`all_graph_paths`) | T7; write side suppresses ancestor-mirror repeats |
| C out-params / `Agrec_t` side records | Rust side-tables on `Graph` (`g.layout: Layout { pos, ndim, nop_level }`) | P15/P23 |
| `atoi`/`strtol`/`strtod`/`sscanf` | C-semantics transcriptions in `gvc.rs` (LONG saturation + 32-bit truncation for `-n`; hex floats `0x1.8p3` consumed at C's exact length) | Oracle probes: `-n2147483648` rejected; `0xA.8p1,2` rc 0 |
| C UB / OOB | Loud Rust failure or documented internal-invariant panic — **never** a silent substitute | Panic sites are on internally constructed data only; M1 fuzz checklist tracks them (`model.rs:366,377`, `parser.rs:641`, `plain.rs:3814`) |
| `isalpha()` & friends | Explicit ASCII byte sets; never Rust's `is_alphabetic` (locale/Unicode diverge) | lexer |
| Keyword case | **Case-insensitive** (`Graph` == `graph`) | flex `--case-insensitive`; P14 as originally ledgered was **wrong** |
| Flex/bison error behavior | Per-class oracle probes; `@@@` garbage → exit 0 silent (bison error productions); unclosed brace → `Error: <stdin>: syntax error in line 1` rc 1; 3332-deep nesting → C's `memory exhausted` text | T9 error table; do *not* apply "invalid input must error" intuition |
| Built-in defaults | `digraph {}` canon prints `node [label="\N"];` — seeded from gvc's proto graph (gvc.c:25) | P11 (corrected: the empty graph *does* print the line) |
| `print` bit | Declarations via node/edge statements set values with print **off**; `attrstmt` sets print **on**; an attr prints iff its value differs from the default under the (content, html) pair — comparison is **symmetric** (write.c:494) | T10 |
| `-Tcanon` | parse → **dot_rank prefix mutation** (`collapse_sets`/`node_induce` on clusters) → write. Not a pure parse→write | P19; dot.c:63-72, rank.c:186-368 |
| nop layout | `nop_init_edges` (neatoinit.c:535→552) installs edge splines from `pos` **before** `compute_bb`; nop≥2 reuses user splines verbatim, nop1 routes | P10 |
| xlabel placement | The C solver's *order*, not just its result: objs interleaved per node (node, its xlabel, its out-edge labels by e_seq; postproc.c:444-556); candidate scan = Hilbert-key asc, equal keys in reverse-insert, RTree leaf scan reversed; >64 objects (NODECARD) → loud refusal. Implemented **once**, shared | P22; the M0 copies (rich/xlabel.rs ↔ plain.rs) were deduped into `common/xlabel.rs` at M1 T1.5 (behavior-identity proved in the T1.5 review) |
| Ports | `chkPort` first-colon split (poly aims by pre-colon); `resolvePort` re-runs `compassPort` with NULL compass when closest side is NULL (shapes.c:4326-4331); `compassPoint` IS_BOX exact corners; record unknown field passes `portname` (shapes.c:3751-3753); self-edge router family `selfRight/selfLeft/selfTop/selfBottom` incl. the pair-32/65 `tp.y==hp.y` flip (splines.c:1005-1010) | ~40 review-chain fixes in T14/T14b came from these exact sites — re-porting any port code without these anchors will regress them |

**The BUG rule:** reproduce C defects bug-for-bug when they are deterministic
and observable (e.g. `-Tcanon`'s rank-prefix mutation). When a C behavior is
*nondeterministic* (plain-format edge labels read a freed refstr — C prints
garbage bytes of stable width), byte-matching is impossible by construction:
document the deviation, match the *shape* (quoting/width), and say so in the
README known-gaps list.

**The UNKNOWN rule:** when neither this table nor the C source decides a case,
probe the oracle binary first (`cross-validate/ref-root/bin/dot`), then read
the C source, then ask. Never invent plausible behavior. Mark residual
uncertainty `TODO(port):` with the open question and keep moving.

## 3. The sanctioned escape hatch

There is no `unsafe`. The pressure valve for unportable-or-unported behavior is
**the loud boundary** (§0.5): `LayoutFailure::Unimplemented(feature)` naming the
feature + C anchor, exit 1, zero stdout. Deferred work uses greppable markers:

- `TODO(port):` — open question / deferred decision (the queue for later milestones)
- `PERF(port):` — correct but slow; one line on the fast version (e.g. the
  quadratic deep-nesting model walk, documented at the two `#[ignore]`d tests)
- `BUG(port):` — C defect reproduced deliberately, with repro
- Every documented user-visible deviation also gets a bullet in README's
  "Known gaps (M0 boundary)" list — that list is the public deviation log.
- Review-report corrections are annotated in place: `[Corrected in fix round N]`.
  A report line that was never true is a ledger incident (false-probe class).

## 4. Naming and output paths

- C concept names are preserved in Rust so port↔source diffing stays
  mechanical: `ND_coord`→`ND_coord`-documented fields, `ED_spl`, `agwrite`,
  `agfstout`, `compute_bb`, `chkPort`, … Every nontrivial helper's doc comment
  cites its C file:line anchor (`init_nop (neatoinit.c:526-534)`).
- Module map (amended at T1/T1.5): `cgraph/` (cdt, model, lexer, parser,
  write) · `common/` (engine-reachable shared code: textspan, shape/ = the
  shape/port/label-measure stack incl. text+html+bezier, strconv = the
  c_strtod family, xlabel = the one solver, warn_stderr) · `render/` (fmt,
  svg, plain — engine-blind) · `rich/` (SVG page model: mod, color,
  color_names, spline) · `layout/` (mod = trait + ctx; nop.rs = the nop
  engine) · `gvc.rs` (Engine/Format/Job selection + the plugin objects) ·
  `cli.rs` (argv, exit codes, stdio).
- **Renderers are engine-blind** (P23): they consume `g.layout` state only,
  never engine identity. `Job::layout` is the single pluggable seam.
- Cross-renderer algorithms (xlabel solver, entity tables, port geometry) exist
  **once**. M0 shipped two xlabel copies as an emergency; the T1.5 dedup
  collapsed them into `common/xlabel.rs` — do not add a second anywhere.
- Tests live in `graphviz/tests/*_c.rs`, one suite per C surface
  (`canon_c`, `nop_c`, `svg_c`, `plain_c`, `fmt_c`, `lexer_c`, `cdt_c`,
  `textspan_c`, `cross_validate`). Floats in assertions go through
  `render::fmt`, never Rust default formatting.

## 5. The gap inventory

The corpus + oracle goldens are the executable inventory:

- `cross-validate/corpus/` + `corpus.list` — **committed** (97 files: 61
  upstream + 36 custom; order-sensitive pins for every fixed bug. The
  "87 files" of the earlier closes was the M0-era count — corrected at
  the W7 close.)
- `cross-validate/golden/` — **gitignored, oracle-regenerated**; never commit,
  never hand-edit (`generate_corpus.sh`).
- `cross-validate/ref-root/` — the C reference build (`build-ref.sh`, built
  from `~/src.svg/graphviz-16.1.0`, P6 worktree). **Read-only.** `dot -V` must
  be `16.1.0 (20260904.0139)`.
- `cross-validate/cross_validate.rs` — live gate: 97 files × 5 modes, ε = 0,
  whitelist **frozen empty**. Golden-missing contract: a wholly absent
  directory skips with a printed hint (fresh-clone must stay green); present
  directories enforce per-group counts against absolute floors.
- New behavior fixes must add a corpus pin whose golden demonstrably fails on
  the pre-fix binary (the "pin fails on BASE" rule).

## 6. The engine contract (Ruling P25 — binding from M1)

All layout engines sit behind **one unified pluggable trait**, mirroring C's
single-entry `gvlayout` plugin API:

- `Engine` enum does selection/validation only (`-K`, `layout=` two-way
  override, `NO_SUPPORT` text shapes).
- The trait, **formalized at T1** (2026-09-28, `graphviz/src/layout/mod.rs`),
  mirrors `gvlayout_engine_s` (gvplugin_layout.h:24-27) exactly:
  `fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure>`
  + `fn cleanup(&self, g: &mut Graph)`. It is a **cross-engine contract**:
  8 engines (dot/neato/fdp/sfdp/twopi/circo/osage/patchwork) + nop plug in
  via `Engine::plugin()` (the name→impl map, gvc.rs); nop is the reference
  implementation; `Job::layout` is pure trait dispatch.
- `LayoutCtx` carries exactly the two process facts dotgen consumes
  (design §2): the verbose/diagnostics sink (`diagnostics: Diagnostics` —
  the agerr analogue — plus `verbose: i32`, C's `Verbose` unsigned char
  widened) and `concentrate: bool`. A member beyond these two is a
  ledgered ruling.
- Renderers stay engine-blind (P23). Engine-specific data reaches them only as
  `Layout` state fields.
- Interface may evolve; every evolution is ledgered with its reason.
  **T1 evolution ledger (2026-09-28, controller-adopted at the fix gate):**
  1. *The `ctx` parameter* — C's vtable takes only `graph_t*`; the port
     has neither process globals nor GD_drawing, so ctx is the sanctioned
     carrier (design §2).
  2. *`LayoutFailure` moved gvc.rs → `crate::layout`*; `Unimplemented`'s
     payload `Engine` → `&'static str` (the engine spelling; printed bytes
     unchanged), plus `UnimplementedFeature{feature,anchor}` (P24 loud
     boundaries) and `Aborted{message,anchor}` (DEV-009 class 2; message
     is C's literal **including its trailing newline** — printers add
     nothing). Forced: ABORT Errs rise inside engine modules, so the type
     must sit below the engines (design §5 DAG). One strength-preserving
     test adaptation (tests/nop_c.rs, same 8-engine exact-equality loop).
  3. *Dispatch-table home* — `Engine::plugin()` + the plugin objects live
     in gvc.rs, not layout/mod.rs as design §4 sketched; the §5 DAG
     (engines don't import gvc/rich) governs over the module sketch.
  4. *Diagnostics transport* — `Job::diagnostics: RefCell<Diagnostics>`;
     `Job::layout` moves the ctx sink onto the Job after the plugin call
     (interior mutability because `&self` signatures are frozen; Job lost
     `Copy`). T8's DEV-009 consumption reads it there. The free fn
     `gvc::layout` drops its sink until T2 routes dot through Job.
  5. *Nop body relocation deferred to T1.5* — the trait impl (`NopEngine`)
     is live at T1; the physical move to `layout/nop.rs` needs the
     T1.5-relocated shape stack + c_strtod family (design §5 DAG).
  6. *§3.2's single `xlabel_pos` row landed as two fields*
     (`node_xlabel_pos`/`edge_xlabel_pos`) — C has two records
     (ND_xlabel types.h:424, ED_xlabel types.h:551), two `GD_has_labels`
     gates, two print sites (output.c:309-313, 382-386). Producer ruled
     ENGINE-SIDE for both dot and nop (dotinit.c:517; gv_postprocess
     neatoinit.c:1360 → addXLabels postproc.c:616, probe-verified).
  7. *P15 annotation — pos units split* (design §3.2 review M3, ruled at
     T1): `pos_attr` = the raw `pos`-attribute cache in points (nop path;
     rich's /72-then-×72 PSinputscale detour, neatoinit.c:1352, is
     nop-path arithmetic that must never touch placed coordinates —
     1-ulp drift = byte-gate failure); `pos` = the placed `ND_coord` in
     points, `None` until placed, producer "all placed engines".
     Renderers are engine-blind (P23) and cannot branch on the writer.

  **T1.5 ledger (2026-09-28):**
  8. *`layout → render::fmt` edge* — `layout/nop.rs`'s addZ formats with
     `render::fmt::fmt_f` (C's `%lf`). Sanctioned exception to the
     engines-depend-downward rule: RULEBOOK §1 names `render::fmt` the
     only float→text channel and the once-rule forbids duplicating it
     into common; `render::fmt` is a leaf (zero `crate::` imports), so
     no cycle. Design §5's own clause: "a ruling, not a workaround".

  **T2 ledger (2026-09-29, controller-adopted at the fix gate):**
  9. *`common/spline.rs` is a new common module* — `arrow_flags` + the
     arrow-name grammar (arrows.c:160-225) and `user_spline`
     (neatoinit.c:263) moved out of `rich/spline.rs` (re-exported there)
     so the engines can build `Layout::splines` without an upward
     layout→rich edge (same cut as T1.5's c_strtod → common move; design §4 module
     map gains the row). nop2's user-spline capture now lands in
     `Layout::splines` and rich consumes it — the design §3.2 splines
     row's "nop2 today feeds rich's EdgeRt" state is closed.
  10. *DotState schema: `graphs` is a flat preorder arena* (root = 0,
     P16 creation order, each entry holding its model path), not the
     design §3.1 sketch's single `graph: GraphInfo` — C's GD_ record is
     per graph and cluster.c addresses GD_rank(subg)/GD_rankleader/
     GD_expanded on subgraphs, so a per-graph index is forced. T3/T4/T5
     scaffold against this shape.
  11. *Canon gate pipeline rewired* (§7.5-discipline, report-declared):
     `canon_c.rs`'s helper + corpus gate and `canon_fuzz.rs`'s run_mine
     now run the dot engine between parse and write — matching C's
     `dot -Tcanon` (dot.c:63-72, gvLayoutJobs before render). Mandatory
     once the §3.3 mode matrix moved the mutation engine-side and
     `Prefix::DotRank` was deleted: the write-time application was M0's
     stand-in for the engine's rank phase.
  12. *`make_node_label` arm order mirrors M0 rich, not C* — the port
     checks HTML before record; C's `make_label` (labels.c:110-150)
     checks record first and keeps `html=true` on record text. A
     record-shaped node with an HTML-like label is html-parsed/sized
     here where C keeps the raw text. Byte-gate safety (M0-pinned rich
     behavior); RULEBOOK §10.5 owns the flip at T7a.
  13. *Two `mapBool` transcriptions coexist* — `dotinit::mapbool` is the
     exact utils.c:325-344 transcription (unknown non-numeric → default
     false); `common::shape::mapbool` (M0, M0-pinned callers) returns
     true for unknown non-empty text. graph_init's center/landscape read
     via the exact one; shape::mapbool's fallthrough is a **T5 flag** for
     its own callers (review A5, unfixed by design — touching it would
     move M0 bytes).
  14. *Controller gate-fix authority exercised in-wave* — 6 mechanical
     compile errors (2 missing imports, 1 `&mut` param, 1 unstable
     `str::as_str`, 2 doc-path) + the dead `Structure<'a>.root` field
     (orphaned by the Prefix deletion) were fixed by the controller at
     the gate, not bounced to a fix round: zero design content, and the
     no-compile loop contract makes first-compile friction expected.
     `Mode`'s writer param is underscore-silenced, NOT deleted — it is
     the designed T7a seam (write.rs module docs).

  **T3 ledger (2026-09-29, controller-adopted at the fix gate):**
  15. *T3-R2 executed: `collapse.rs` is DELETED* — `rank.rs` absorbs the
      §3.3 mutation wholly (`collapse_sets` + `CL_type`, rank.c:361-434);
      do not resurrect the module or its doc pointers (the T3 review
      caught two stale `super::collapse` references).  T3-R1 stands: ns.c
      → `layout/dot/ns.rs` despite its lib/common placement in C — it
      operates purely on dotgen node_t/edge_t and nothing else will.
  16. *DFS pop-before-process idiom* — ns.c's explicit-frame loops pop the
      todo frame BEFORE processing on the add_tree_edge failure path
      (ns.c:224/:258, LIST_DROP_BACK); processing first, popping after
      loops forever (the T3 review's one blocker).  Any future port of a
      C `LIST(tst_t)`-style walk must keep this order.
  17. *C's three-name Slack discipline* — `int Slack = INT_MAX` (minimum
      accumulator), `const int slack = SLACK(e)` (per-edge), and the
      SLACK macro are distinct in ns.c; the port names the accumulator
      `best_slack` and never shadows the `slack()` fn.
  18. *Order/tie pins for T3* — `edge_ptr_cmp` sorts by edge arena index
      (C sorts by edge ADDRESS; its only consumer, cleanup1's dedup-free
      walk, is order-insensitive — proof in rank.rs module docs);
      TB_balance's LIST_SORT ties are reachable and depend on glibc's
      stable mergesort (documented dependency, glibc ≥ 2.39 verified);
      `leave_edge` takes the first minimum; `init_rank` is FIFO with
      duplicates allowed.
  19. *DEV-009 boundaries now live* — x_cutval's `sadd_overflow` sites are
      ABORT (`Err(LayoutFailure::Aborted)`, message = C literal with
      trailing newline, ns.c:1060-1068); rank.c:780's CONTINUE sinks a
      record (printing is T8's); the GV_INFO sites (rank.c:561, ns.c:961/
      :997/:1020) are the T2-R1 documented-unported trace channel — never
      emitted.
  20. *rank_c.rs oracle pins: first activation GREEN 7/7* — the phase=1
      attach (dotinit.c:279-293) is what makes canon carry `rank=` bytes;
      `newrank_canon_matches_oracle` is deliberately phase-less and
      vacuous about ranks (byte-stability guard for the attribute's canon
      emission) — the rank-bearing twin is `newrank_phase1_…`.  Warning
      triage rule re-exercised: every underscore was verified against the
      C body first (tight_subtree_search receives the subtree record, not
      the array; STsetUnion touches only subtree_t; x_cutval's ctx is the
      ABORT class needing no sink) — a warning may be a port bug, never
      silenced blind.  Controller gate-fix authority (item 14) exercised
      again: 11 mechanical compile errors + the verified-unused
      underscores.

  **T4∥T5 scaffold ledger (2026-09-29, controller-adopted at adjudication):**
  21. *Scaffold-wave shape*: mincross.rs (2463 lines) + position.rs
      (1577 lines) ported in parallel lanes against the T3-frozen
      DotState; wiring is the serial integration task (dotinit.c:312
      dot_mincross / :322 dot_position, the cluster.rs
      allocate_ranks/build_ranks stub flip, mod.rs declarations at the
      gate per the T2 class2.rs precedent).  Lane contracts: no shared
      file edits (the one exception, state.rs, was T5-R1's pre-named
      additive coord/pos landing, reviewers verified additivity).
  22. *Mcc replaces mincross.c's file statics* (mincross.c:159-166): an
      explicit context constructed in dot_mincross and threaded; and the
      GD_rank(subg)[r].v aliasing (cluster.c:242) is modeled as Mcc.vwin
      `(graph, rank) → (storage, base)` windows installed at
      mincross_clust entry — every rank-array access in mincross goes
      through v_get/v_set.  Do not index `rank[r].v` directly in
      mincross.rs.
  23. *T4-R2 executed, verdicts*: mincross.c:346 = CONTINUE(Warn);
      :501/:524 = CONTINUE(Err) — C falls out of a void function, no rc
      propagates; :1157/:1177/:1183/:1188 = ABORT.  *T4-R4*: `Aborted.
      message` is `Cow<'static, str>` — C renders agerrorf format
      arguments at abort time, so sites with format args carry
      Cow::Owned rendered text (install_in_rank inlines C's __LINE__
      constants) and literal sites stay Cow::Borrowed; the variant doc's
      first-site is ns.c:1061, not mincross.c:1726.
  24. *T4-R3 (ports debt, §10 item 10)*: port-aware crossing evaluation
      is not ported — ND_has_port (utils.c:555/:563) and port.order
      (types.h:58) have no writer in this build, so Mcc::has_port /
      port_order stand-ins are coherent zeros; they MUST become loud
      UnimplementedFeature boundaries the moment a writer lands
      (consumers: rcross mincross.c:1532-1538, VAL :1611).
  25. *T5-R3: ND_mval is a real additive NodeInfo field* (types.h:466/
      :508) — dotsplines' resetRW swap (dotsplines.c:186-192, :313-320,
      T6) reads it after the phase, so phase-local tables lose state;
      Mcc::mval and PosTables::mval are thin accessors over it.  The
      parallel-wave stand-in collision (both lanes built zero-filled
      tables) is the recorded argument for controller-owned schema
      rulings over per-lane stand-ins.
  26. *C-UB translation policy, extended*: unguarded C writes into sized
      buffers (allocate_ranks' cn[] mincross.c:1131/:1139) and rank-slot
      reads (position.c v[0] sites) are LOUD index panics in the port —
      never silent skips or zero-substitutes.  DEBUG-only mincross
      functions (check_order/check_vlists/node_in_root_vlist and
      install_in_rank's nlist walk) are documented-not-ported; the two
      UnimplementedFeature boundaries this item originally named are both
      PORTED now — flat_edges (position.c:139, guarded by has_flat_edge) at
      T5, and realFillRanks' filler arm (mincross.c:988-999) in the FILLER
      WAVE below.
  27. *class2 backward-shadow transcription inversion (T4 integration,
      found by canon_fuzz)*: the port skipped C's `aghead(opp) !=
      agtail(e)` first clause backwards — class2.c:279-281 proceeds ONLY
      when `aghead(opp) == agtail(e)` (the true reverse shadow), not for
      every third-node out-edge of the backward edge's head.  The bug
      early-chained arbitrary out-edges (silent wrong chains) and panicked
      `make_chain`'s post-assert (class2.c:95) when ranks were equal.
      Fixed in class2.rs with the C condition restored; regression pins in
      tests/mincross_c.rs (`class2_shadow_backward_edge_regression`), full
      fuzz input = canon_fuzz seed 0x5EED600D + i.  Lesson: differential
      fuzz is a reviewer of record — class2.rs predated the 2-reviewer
      scaffold waves, and the fuzz caught what no scaffold review lens
      covered.
  28. *map_path's dead chain-next read (T4 integration)*: C's final loop
      iteration reads `ND_out(aghead(ve)).list[0]` after the chain is
      consumed (cluster.c:113-125) — benign NULL via alloc_elist's
      calloc (types.h:267), `ve` dead afterwards.  The port advances only
      under the loop-continue condition; the parallel C loop in map_path's
      `count <= 1` arm (cluster.c:129) USES the read in its condition, so
      its ported expect() is C-faithful (C would segfault too).
  29. *flat.c + selfRightSpace pulled forward into T5 (T5 integration)*:
      the T5 gate surfaced 14 corpus files at the flat_edges P24 boundary;
      per the realFillRanks precedent the feature is PORTED, not the
      corpus widened — flat.c (336 lines) landed as `layout/dot/flat.rs`
      and position.c:257's `selfRightSpace` (common/splines.c:1137-1157)
      came with it (self-loop graphs reach it live once flat_edges
      proceeds).  **`abomination` (flat.c:186-204) is PORTED (T5 gate,
      fuzz-forced)**: the initial "unreachable in corpus" ruling held for
      the 87 files but NOT for the fuzz generator's space — the 900-seed
      sweep hit it on 0x5EED600D+239/+240/+823/+824 with the reference
      accepting all four.  The port models C's rebase exactly:
      `state::RankVec` carries `rows` + `base` behind `Index<i32>` (every
      `GD_rank(g)[r]` ports verbatim, `−1` included; the `as usize` site
      casts dissolved into it), `abomination` prepends the calloc'd row
      (ht1=ht2=pht1=pht2=1) and decrements base + `GD_minrank`; minrank
      itself goes negative with values otherwise untouched, so cluster
      rank Vecs and all materialized mincross windows stay aligned with
      zero translation.  flat.rs carries NO P24 boundary any more.  The
      `checkLabelOrder` Mcc gap resolved via `Mcc::with_identity_windows`
      — C has no windowing at flat time; identity windows (storage=g,
      base=0) reproduce the raw array reads exactly (window-table slots
      are row-indexed: `r − rank.base()`), cluster rank Vecs already
      holding their materialized copies.  `ND_label(vn) = ED_label(e)` is
      cloned (the owned Label carries no identity); revisit at T6 if
      dotsplines grows a label-pointer comparison.  Opus review (T5 gate,
      APPROVE) adds one RISK-grade record: `flat_node`'s ypos else-arm /
      `flat_limits` at r−1 < minrank read a row C never allocated
      (allocate_ranks, mincross.c:1141-1145, covers minrank..=maxrank
      only) — flat.c:154 dereferences the NULL and segfaults; the port's
      RankVec default row takes the empty-rank arm and lays out fine.
      Unreachable (dot pins sources at rank 0 ⇒ minrank == 0) and C-side
      UB; the port is silently MORE robust, a deliberate deviation from
      the DEV-009 loud-translation rule for UB-only corners.
  30. *handback gate lists must be complete — witness caught an undisclosed
      red test (T7a handback)*: the T7a implementer's gate list omitted
      `e2e_canon`, whose stale M0 pin `tdot_and_tgv_take_the_same_writer_in_m0`
      failed at HEAD (obsoleted by the -Tdot flip) — the controller's own
      pre-verification had also not run that binary.  Allium:witness rerun
      caught it; the pin was rewritten to the T7a contract (-Tgv is a byte
      alias of -Tdot, gvrender_core_dot.c:773, oracle-probed).  Lesson: a
      handback's claimed-gate list is a model claim, not coverage evidence;
      the witness reruns the FULL suite inventory, and "green" means every
      binary passed, not every claimed binary passed.
  31. *allium pre-check layer, two cycles of payoff (T7a, T7a-3)*: the
      standing pre-check (distill C→spec at brief time, corrections
      mid-flight, weed/tend at review, witness at handback) paid twice.
      Distill caught 4/7 (T7a) then 4/4 (T7a-3) brief anchor/semantic
      errors BEFORE handback (chkPort site, \L escape class, html color
      inheritance, htmltable.c vs emit.c anchors, diagonals_port
      nonexistence, alloc_interpolation_points lines); the implementer
      confirmed one spec note (SBOLv mid_y pointer slide) saved an oracle
      round mid-flight.  Weed's spec-first reading found 2 real code bugs
      in T7a-2 (\L stage-1 substitution, html item substitution) and 6
      divergences in T7a-3 (1 fixed inline: the wave's own gradient P24
      predicate refused node labels but silently flat-filled edge labels
      where C paints a linearGradient).  Witness honesty rounds verified:
      full-CLI-sweep reruns, goldens live-ref sha256 + corrupted-copy
      catch, loud-refusal exit/stdout/stderr shape, no-test-weakening
      diffs, corpus identity.  Lesson: specs distilled from C before the
      implementer finishes are a third independent reader; brief errors
      are the norm, not the exception.
  32. *transcribe C's pointer/order semantics, not surface arithmetic
      (T7a batch)*: three cases where the C spelling encodes evaluation
      order or pointer identity that the port must model explicitly —
      (a) `sscanf("%lf,%lf")`'s literal comma must match the byte right
      after the first `%lf`'s consumption (count 1 pads BOTH axes with
      marginx; "1x,2" → count 1, byte-equal verified on 8 probes);
      (b) `\L` stage-1 substitution reads `ND_label`/`ED_label` only if
      the record exists at the surface's creation time (own labels never
      see theirs; record fields, node xlabels and edge sublabels do —
      labels.c:306-325 creation-order matrix);
      (c) THREEPOVERHANG's `d3x` reads the second rectangle's D[3].x in C
      (shapes.c:1257) but is provably equal to the first's under
      alloc_interpolation_points' construction — the port keeps its
      spelling and documents the equivalence at the site.  Lesson: when
      two spellings provably coincide, keep the port's and pin the proof
      in a comment; when they don't, transcribe C's order verbatim.
      Adjacent probe discipline (T7a-3): a malformed probe input made
      port and oracle error byte-identically — verify the probe is
      well-formed (and that BOTH binaries agree it is) before recording
      a divergence.
  33. *T8 ledger (2026-09-30, controller-adopted at the fix gate):* wave =
      html-table draw internals + lexer/diagnostics parity — the first
      post-acceptance round (M1 -Tsvg bar MET at T7a-3). Weed's 13 findings
      triaged: F1+F10 controller-inline (emit side), F3-F9 implementer
      branch c12dc77 (parse side, isolated worktree), F2/F12 resolved by a
      dedicated distill pass (html-draw.allium now carries the 8-rule
      "Anchor / map-state inheritance" section), F11/F13 documented debt.
      The wave's discovery is F1's root cause: allocObj (htmltable.c:684-
      713) pushes a FRESH obj copying url/tooltip/target/explicit_tooltip
      but NOT label, so initMapData's `else if (obj->label)` tooltip
      fallback (emit.c:184) is unreachable inside an html draw — a
      tooltip-less element inherits the nearest anchored ancestor's
      effective url/tooltip/target; endAnchor's RESET (htmltable.c:419-
      443) is the restore. Six oracle probes falsified two simpler models
      before the allocObj reading made every observation consistent. F10
      exposed emit-time escBackslash=1 (labels.c:386-390) where the port
      had transcribed the label-creation spelling. Implementer surprises
      beyond its report, each oracle-probed red→green: case-sensitive
      expat element stack (raw spellings; `</table>` ≠ `<TABLE>` →
      mismatched tag; explicit `</HTML>` + the artificial close →
      not-well-formed with `... </HTML></HTML> ...` context), lexer Err =
      T_error abort (nothing re-enters the lexer past a dead unit),
      MAX(sz,WIDTH/HEIGHT) after fixed zeroing with the HTML_IMAGE-only
      exemption (htmltable.c:1169). Rulings: OQ1 moot (rebase), OQ2 = YES
      mirror the mutation-and-restore (implemented + pinned), OQ3 = BIG-5
      validation is documented debt. Witness PASS 7/7 at 761d684 (pinned
      git-archive checkout — the witness itself caught a mid-run
      concurrent modification and re-anchored every decisive gate).
      Gates at merge ea09dc3, controller-personal: build clean; svg_c
      59/59 (18-case anchor pin); html_diag_c 37 live-oracle cases;
      tracker 87/87 byte-exact; fuzz 542/900 baseline unshifted (identical
      at base, handback, and merge); clippy 0; ci.sh exit 0 (48 suites);
      plus byte-identical spot-probes beyond the pins (explicit `</HTML>`;
      raw `FoO` attribute echo + `</table>` mismatch context). Debts
      recorded: BIG-5 validation; IMG usershape diagnostics cluster
      (strerror text, quiet-pass bypass, missing exit fold); nop-pipeline
      sizing-warning order; preprocessTooltip/htmlEntityUTF8 on tooltip
      attrs; graph page-level `<g id>` group not honoring the graph id
      attr (the anchor base does); cluster attrs.own default fallthrough;
      decorate/emit_attachment re-verify; expat residuals (DOCTYPE, PIs/
      CDATA, `]]>`); lexer #line diagnostics; -q/agseterr/-v channels;
      unreachable-path parity (OQ5). Lessons: (a) probe-model
      contradictions usually mean C has a second mechanism the first
      reading missed — keep probing until ONE model explains every
      observation; (b) cited line numbers drift — the distill caught four
      stale citations (emit.c:19 → :181/:2817, labels.c:393-395 → :386-
      390, initObjMapData :199-216 → :319-340, emit_edge_label :2885-2931
      → :2881-2928) because every spec claim was re-verified against the
      oracle source before writing.
  34. *T9 ledger (2026-10-01, controller-adopted at wave close):* the
      performance wave, Phases A→D, ruling 6 stop rule (every
      corpus-perf file ratio_perf < 1.0 reproducibly) **MET at close** —
      two consecutive official min-of-5 runs, all ten files 0.55-0.94,
      TOTAL 0.77/0.78 (was 1.75 at baseline). Phase A: corpus-perf (10
      seeded classes) + min-of-5 interleaved harness + [profile.perf]
      gate build + record+filled stroke fix. Phase B: opus read-only
      architecture audit (docs/specs/2026-09-30-t9-phase-b-audit.md, F1-
      F8 + 4 falsified hypotheses) BEFORE any flamegraph. Phase C: C1 =
      cgraph O(deg) edge enumeration (lazy per-graph index + CSR +
      pair bands; 4 mutation touch-sites) 1.75→1.10; C2 = lexer O(1)
      token byte offsets (#line-saturation fallback verbatim) →1.03;
      C3 = model EdgeProbe (cdt::Dict, NodeId-decimal-digit injective
      key; attr_def caching REFUSED — cold path) + ns.rs 28 clone sites
      by-ref + mincross transpose left-carry/reorder hoisted window/
      restore_best shared scratch + class2.rs Walk::build pair-table
      →0.79-0.80. Phase D: D1 = flat_edges live-elist walks (the
      checkFlatAdjacent rank-row clone was an O(row-width) memmove per
      flat edge; flat.c:269-276/:298/:313) −5.2%; D2 = solve3
      direct-mapped 2^14 memo keyed on full coefficient bit patterns
      (pure function; hit returns bit-identical results by
      construction; wideflat repeat rate 92%) −15%; wideflat-m
      1.00→0.78-0.79. Wave discoveries worth keeping: (a) **toolchain
      fact** — rustc 1.98.1 lowers `f64::cbrt` to compiler_builtins'
      pure-Rust libm port, NOT glibc (hypot/sin/cos/atan2 DO hit glibc);
      per-call cost ~3× glibc __cbrt at identical call counts
      (1,600,704 == 1,600,704, uprobe-counted); (b) **ULP-drift
      corollary** — that port disagrees with glibc cbrt in the last ULP
      on 57% of exercised inputs (37.3M calls, 4.78M unique inputs
      bit-compared; exercised domain: finite positive normals
      6.9e-18..5.5e11) and the corpus is byte-exact because the drift
      washes out in spline arithmetic — ANY future proposal to swap
      cbrt/atan2/cos implementations must first re-run the bit-compare
      gate; the M0-era module-doc claim "f64 methods lower to the same
      system libm" was FALSE for cbrt and is corrected in D2 (§7.7
      incident: a recorded claim stood unverified since M0); (c) the
      M0-era pathplan module doc said exactly that false claim — lesson:
      toolchain-behavior claims need a symbol-level probe at record
      time, not assumption. Debug-leg catch (C3→4297f32): the new
      reorder pin fired only under debug_assertions because it omitted
      the window base — C aliases cluster rank arrays into the root
      array at ipos (cluster.c:242 `GD_rank(subg)[r].v = GD_rank(root)
      [r].v + ipos`), so ND_order == window base + slot, not slot; a
      pin asserting pointer-alias invariants must be derived from C's
      aliasing arithmetic, and worktree legs that run release-only will
      not compile debug_asserts — the debug leg is mandatory at wave
      gates. Refusals: glibc-__cbrt pure-Rust transcription REFUSED
      (bit-exactness unprovable against the path that produces today's
      bytes); algorithmic Cardano reassociation REFUSED (byte risk,
      zero proof gain post-D2). Next perf tier (NOT started, needs user
      ruling): allocation-volume pass — ours 3.50M malloc calls vs ref
      114k (30.7×) on wideflat-m, allocator family ~10-12% of runtime
      share; crossings-l/m is now out_cross+in_cross ~90% (47.7+42.2%)
      — the only remaining big band if more margin is ever wanted.
      **CORRECTED 2026-10-02 (alloc audit,
      docs/specs/2026-10-02-alloc-audit.md): both tier figures above
      were artifacts — the 30.7× compared malloc-vs-malloc while C is
      calloc-heavy (gv_calloc); apples-to-apples alloc calls are 4.7×
      on wideflat-m (corpus 1.9-5.7×), and the family share is a
      two-file problem (wideflat 13.7%, htmltables 15.5%, corpus median
      ~2.9%, crossings ~0.7%). "C pools graph records via lib/cgraph/
      mem.c" is FALSE for 16.1.0 (no such file; lib/util/arena.c exists
      but the dot path never touches it — C's 783k calls are raw
      gv_calloc/gv_strdup). User question "考虑引入内存池?" answered by
      the audit: NO pool (per-graph records are already 1-2 allocs); a
      bounded 7-item alloc-churn wave (~1.5-2.0% corpus, all safe-Rust
      zero-dep) is the honest lever, pending user ratification.**
      Allium: no spec covers the perf-touched modules (flat/pathplan/
      mincross/ns/model are layout internals; specs are render-side)
      and behavior is byte-identical across all gates — weed/tend N/A
      this wave, recorded here per the standing pre-check process.
  35. *T10 ledger (2026-10-02, controller-adopted at wave close):* the
      alloc-churn wave (user-ratified "立项，7 项全做" + ruling 7:
      pool option stays alive; small fragmented strings → safe stack
      buffers). Landed 6/7 items (t10-churn, ff-merged at a62f79b):
      (1) fmt_f/print_double → `fmt_f_into`/`print_double_into`
      writing the page buffer directly, `[u8;64]` stack digit scratch
      (`write_u128_msd`), `assemble_into` byte twin of the old String
      assemble; (2) html `Lexer::peek` borrows the lookahead — grammar
      classifies via a Copy `Head` discriminant (Wrapper = exactly the
      five table-wrapping tags, StyleText = Strike/Sup/Sub which wrap
      text but never a table; `next()` pops the very token peek
      cached, so payload extraction from `next` is infallible), −134k
      htmltables; (3) token_name graphType fixup `eq_ignore_ascii_case`
      (exact ASCII-fold equivalence; the audit's Cow/&str token-text
      half DROPPED on numbers — the port retains nearly every text
      token into the model, non-retained slice is keywords only);
      (4) agcontains_node borrowed-&str Dict probe, −107k wideflat;
      (6) `RouteScratch{ops,opl,tnas}` hosted on DotState (route.c
      file statics under P15: per state, not `static mut`; tnas reuse
      is a full rewrite — clear+resize-from-zero; pinned by a debug
      NaN poison of carried-over bytes + finite-result assert, and the
      debug corpus byte gates make any stale read fail loudly);
      (7) escape_xml walks `char_indices` with per-char P13 projection
      (debug ≤0xFF boundary kept), the `&`-entity lookahead reads the
      &str tail from the byte offset — sound because xml_isentity's
      accept-set is ASCII-only, so UTF-8 and projected bytes give
      identical verdicts at the same char position; emit_edge moves
      the title. Item 5 (graph_out_edges scratch) DROPPED on measured
      numbers — the audit's "−100k+ wideflat" was misattributed (the
      110k calls mostly enumerate EMPTY out-lists; real win −9,324 =
      −0.4%, below the no-pay-no-complexity bar; correction recorded
      in the audit doc §Outcome, §7.7 discipline). Net alloc delta
      (counting allocator, perf build): wideflat-m 3,696,012 →
      2,211,848 (−40%), crossings-l 670k → 358,251 (−47%), htmltables
      -m 2.95M → 2,262,320 (−23%); ~−34% blocks summed. **Measured
      elasticity data point (the wave's honest yield): wall time
      FLAT** — official min-of-5 on master a62f79b: 2026-10-02T03:49Z
      all ten 0.58-0.93 TOTAL 0.79, rerun TOTAL 0.78 (T9 close was
      0.77/0.78 — within noise). The audit's wideflat/htmltables
      8-12% projection did NOT materialize: below the glibc-tcache
      floor, block-count reduction is not a wall-time proxy (−40%
      blocks ≈ 0% wall). Future alloc-shaped waves need a peak-live/
      bytes goal or a proven allocator bottleneck — the only
      remaining big bytes lever is EdgeInfo (134.4 MB in 3 blocks,
      struct diet, deferred). Pool verdict post-T10 (kept alive per
      ruling 7): remaining blocks are 92-93% <256 B short-lived
      strings/vecs; a realistic scoped-arena pass over the render
      phase's small-String churn buys ~1-2% corpus (~3-6% wideflat/
      htmltables) — recommendation stands: NO general pool; scoped
      arena only if the last cycles are ever wanted. Ruling 7
      disposition: stack buffers landed where values are transient
      ([u8;64] digits); retained-&str sites exempted with
      justification (token text is retained into the model). Gates
      (controller re-run on master): clippy 0; debug suites green;
      oracle pins `-- --ignored` exit 0; release exit 0; FULL ci.sh
      incl wasm leg exit 0 (wasm 787,646 B, −1,350 B vs T9); the two
      official runs above; byte-exact svg+canon --check 10/10 in every
      run. Allium: N/A — no spec covers render-emit internals; behavior
      byte-identical across all gates.

  36. *T11a ledger (2026-10-03, controller-adopted at wave close):* the
      T11 exhaustion audit's sole bar-clearing item (F-1 crossings SoA)
      landed on master @ 3b2a995 (t11a-soa, rebased over the weed-A
      docs batch 6b9e202, ff-merged). Per-transpose_step compact
      adjacency triples `(order: i32, xpen: i32, port: f64)` hosted on
      Mcc beside the T9 count/row/best scratch (`Xt`), buffers taken
      out per step and put back (exchange needs `&mut Mcc`),
      full-rewrite-before-read reuse (ledger #35 item-6 discipline),
      zero steady-state allocs. **Enablement deviation ACCEPTED by the
      controller**: the audit's min-rank gate was replaced by a
      per-graph mean-out-degree ≥ 8 gate (`XT_MIN_MEAN_DEG`, decided at
      the two row-fill points build_ranks-end + merge2-end) — the
      audit's own per-rank variants priced +3.6…+9.0% on
      clusters/layered/mixed, and the per-graph rule switches the path
      off entirely for those shapes (corpus: crossings 15-17 mean
      out-degree, every other class ≤ 2; threshold 8 mid-band).
      Gated-off shapes execute C's verbatim loop in a separate twin
      function (no in-loop branch — codegen isolation, the gated-off
      classes keep their original machine code). Falsifier knob
      (threshold 0) forced the SoA path on for the full fuzz (1800) +
      174-corpus sweep with the debug aliasing pins live (ND_order ==
      window base + slot at build; every tabled endpoint outside rank
      r — flat edges live in ND_other, so this holds by construction).
      Tables are pure lookup, never iterated for output; no RULEBOOK
      amendment (engine-local). Official runs 2026-10-02T18:48/18:50Z
      (machine quiet, load 0.16): **10/10 files < 1.0 (0.57-0.87),
      TOTAL 0.74/0.74** (T10 close was 0.79/0.78); crossings-l
      0.71-0.72 (was 0.93), crossings-m 0.72 (was 0.91) — the audit's
      ~0.72 projection hit exactly. Gates re-run personally on master:
      clippy 0; debug suite + 20 oracle pins; canon_fuzz 1800;
      174-sweep 0 diffs; perf --check 10/10; FULL ci.sh incl wasm leg
      exit 0 (wasm 790,915 B, +3,269 B vs T10). Allium: N/A — no spec
      covers mincross internals (same disposition as T9/T10). Process
      repair riding this close: the TA distill-time `ruling "…"`
      blocks were never valid allium syntax (check had only run before
      the appends) — converted to comments, all 11 specs validate 0
      errors, and post-append validation is now mandatory before any
      spec commit.

  37. *TA fix-wave ledger (2026-10-03, controller-adopted at wave close):*
      ruling 10 (全修) executed. All seven weed-A divergences (A1-A7) plus
      the adjacent portlabel cluster plus three follow-up findings landed
      on ta-fix (11 commits, rebased over the controller's cgraph-core
      ratification 2418612 with one expected cgraph-core.allium conflict
      resolved, ff-merged @ **ae76acb**; docs-only anon-name correction
      0ecb801 on top). Item summary rides the cost-log; the substantive
      records: **A3's clobber-alias discovery** (strdup_and_subst_obj0
      holds agnameof pointers over the ONE static buffer → every
      fallback-derived slot reads the LAST fallback; `"%1"->"%2"` SVG
      title = `%5->%5`) ratified by the controller @ 2418612 — the
      2026-10-02 fresh-strings ruling is WITHDRAWN, the clobber is the
      contract, the port models it (clobber_alias). **A6 + (b)
      crash-for-crash class**: the two C-UB sites (dotsplines.c:1559-1562
      vspace; flat.c:110 flat_limits at rank −1) are now intentional
      named aborts (rc 101, C anchor on stderr) with pins asserting the
      reference's silent rc 139 as the missing byte oracle — witness
      re-probed all three seeds live. **(a)** emit_clusters walks the
      CLUSTER tree, not the model-path tree (collapse_sets recurses with
      rg UNCHANGED through non-cluster subgraph levels, rank.c:351-366;
      emit iterates GD_clust, emit.c:3940-3943) — cluster under
      non-cluster subgraph now emitted. **LEDGER #29 CORRECTION**: the
      item-29 description "the port's default row lays out fine" /
      empty-rank-arm robustness NEVER held for the fail-1038/fail-5092
      shapes — the port panicked on a RankVec index underflow there (ref
      rc 139); the flat_limits intentional abort supersedes, and the
      superseded silent-robustness ruling in dot-rank-order.allium is
      annotated in place. Residuals documented in-repo: (c) nop-pipeline
      node-xlabel producer gap (README known-gaps + rich field doc);
      (d) html-like node xlabel raw-text shape (dotinit module docs).
      Gates re-run personally on master: clippy 0; debug suites green;
      oracle pins 36/36 (witness's authoritative count: 34 ignored fns +
      2 doc-tests; the wave claim's "27" was stale bookkeeping — 18
      pre-wave + 16 ta_fix_c; coverage EXCEEDED the claim); canon_fuzz
      1800; 174-sweep 0 diffs; perf --check 10/10; FULL ci.sh exit 0
      (wasm 793,769 B). Official runs 2026-10-02T23:44:42Z / 23:46:50Z
      (load 1.42): **10/10 files < 1.0 (0.56-0.82), TOTAL 0.71/0.71** —
      best official to date; no fix-wave regression (crossings-l
      0.68-0.69, crossings-m 0.69-0.70). **TA witness PASS 8/8 @
      0ecb801** (docs/specs/2026-10-03-ta-witness.md; pinned git-archive
      snapshot; crash-pin honesty re-verified live against the
      reference; 11/11 C anchors exact; no weakened tests — the parser.rs
      A3 value corrections are strengthenings). Allium: spec rulings
      appended through the wave all validate 0 errors ×11 (post-append
      validation per #36 honored). **M2 GATE NOW MET** (rulings 8 + 9 +
      10): T11a landed, fix wave landed, witness verdict delivered — M2
      self-authorization stands; ta-fix worktree removed, branch
      deleted at this close.

  38. *W1 (shared plumbing) close ledger (2026-10-04, controller-adopted
      at wave close):* W1 landed as 12 commits (10 wave commits + review
      fix commit + controller fixups), rebased over the b052abb docs
      commit, ff-merged @ **4ae2261**; w1-plumbing worktree removed,
      branch deleted at this close. **Review cycle**: opus hunk review +
      allium:weed over the wave handback produced rulings **6b**
      (adjust.c:923-932's eight ortho/portho ABORT arms are sanctioned —
      cAdjust RUNS in this build (constraint.c is not GTS-gated) — but
      the AM_IPSEP arm returns `nret` with NO solver (adjust.c:943-945;
      IPSEPCOLA DEFINED config.h:258): port the arms faithfully, vpsc
      waits for W5c), **12** (dense vAdjust: C's PQinitialize leaves
      pq->min AND count uninitialized, heap.c:121-126, but the
      ref-binary output is byte-stable over 5 runs — deterministic UB,
      gate on pins not on luck), **12a AMENDMENT** (the stale `min`
      self-heals — PQbucket lowers it on every insert, heap.c:44-52 —
      so the port's dense PANIC was NOT the UB: the implementer found
      the real defect, a `pq[chain_index]` cross-arena splice where
      heap.c is pointer-uniform; fixed, dense fixture now UNGATED and
      bit-exact), **13** (removeOverlapWith returns int 0..2 in C; port
      bool — W5 callers treat it as boolean), plus **ccomps-pack ruling
      4** (the entry-time unmark walks the DECOMPOSED graph's nodes,
      ccomps.c:197-198 — a full clear would wipe foreign marks).
      **Probe-ratified facts** (adjust_probe.c links the ref build's own
      .o files): scAdjust builds plain boxf doubles (constraint.c
      :780-798 — the integer POINTS/SCALE machinery belongs to cAdjust's
      nitem); simpleScale's `i == 1` arm is DEFINED (sscanf("2,",
      "%lf,%lf") = 1 → scales by (x,x)); unseeded drand48 = zero-init
      X=0 (first draw 11/2^48; probe: z=0.141897 = 72×nG×draw2) — three
      init-time drand48 consumer sites added to rng-contract.allium
      (user_pos jitter3d/jitter_d, drawn BEFORE checkStart's reseed,
      solver stream unperturbed); RADIANS = deg/180.0*M_PI ≠
      to_radians() (last-ulp at deg=17). **Fix commit** (13abcc1→rebased
      a91951a): B1 perf_harness.sh TOTAL assignments re-split (the ≤2.0
      ceiling had degenerated); B2 translate_drawing maps each edge on
      its TAIL's turn (postproc.c:168) + new failing-then-passing pin;
      B3 sc_adjust boxf + six 0.861"/0.862" boundary fixtures (the gate
      now discriminates the overlap verdict); M1 user_pos z-jitter wired
      (stuff.c:298-307, one Lcg48 draw per pos-bearing node, creation
      order, PSinputscale=72 on the nop path); M2 setEdgeLen one-floor;
      M3 Damping; M4 integer xstep/dx (routespl.c:1006); M5 to_virt
      walk; M6 aspect restructure (translate-first, post-arm flip swap,
      scaleBB); S1-S8 (incl. sortSites/qsort tie-order = port-choice
      notes, hypot). **Controller fixups**: MarkStore::sync is a TRUE
      gi-scoped unmark (the fix commit's clear()+resize still wiped
      foreign marks); nop.rs doc corrected to the zero-init stream (a
      stale "srand48(1)" comment contradicted the probed fact).
      **Gates re-run personally on master**: clippy 0; FULL ci.sh exit 0
      (debug + release + web + wasm legs); oracle pins sweep 0 — adjust
      gate **88 position values bit-identical over 18 fixtures** (dense
      ungated), rng bit-compare, dot router ×2, canon/rank ×12, fmt
      fuzz 1800 (76s), deep-nesting probes, ta_fix_c 16/16, 2
      doc-tests; 174-sweep green (the corpus.list channel legs in the
      ci.sh debug suite); perf --check 10/10. **Officials**
      2026-10-03T19:36:28Z (load 0.51): **10/10 files ratio_perf < 1.0
      (0.57-0.86), TOTAL 0.73** — the first officials run with the
      repaired TOTAL ≤ 2.0 ceiling check ACTIVE (M2 signature ruling 3);
      best official to date. W1 CLOSED. Next: W2 (dot patchwork) per the
      signed order, allium pre-check cycle per wave; W5 entrance items
      parked in-spec (dense-corpus probe per ruling 12/12a; sep=""/
      esep="" stability probes per the SepFactorRule note).

  39. *W2 (patchwork) close ledger (2026-10-04, controller-adopted at
      wave close):* W2 landed as 5 commits (4 wave + fix), rebased over
      the 6eed44d docs commit, ff-merged @ **846039c**; w2-patchwork
      worktree removed, branch deleted at this close.
      **Staffing deviation (quota-forced)**: the hunk review ran
      CONTROLLER-INLINE — the session's opus reviewer died twice
      mid-review; quota recovered 2026-10-04, so W3-W5 reviews return
      to opus. **Review cycle**: engine hunks verdict FAITHFUL
      (glibc_qsort's msort_with_tmp transcription, tree_map 1:1, the
      set_edge_type/addXLabels/do_graph_label folds, mkTree/layoutTree/
      walkTree); verdict FAIL carried five shared-surface blockers,
      all fixed in one fix commit and controller-reverified against
      the C anchors: **B1** mapBool case-sensitivity (strcasecmp every
      arm; the digit gate is FIRST-CHAR gv_isdigit → `(int)strtol`
      wrap: 4294967296 → false) — one shared `common::map_bool` now
      serves both patchwork readers; **B2** strtod specials
      (whitespace skip, inf/infinity/nan, C99 hex, overflow →
      ±HUGE_VAL; only a zero-consumption `p == endp` takes the
      default) — getArea/late_double_graph/late_double_node/
      late_int_node all re-routed through `common::strconv` (SPEC FIX
      5); **B3** empty-graph label (C's do_graph_label runs inside
      graph_init BEFORE the patchworkinit.c:123 guard; the port folds
      it pre-guard, html diagnostics drained pre-guard, the attach
      gates on the label RECORD not the placed bit, output.c:239-252);
      **B4** plain zoom (output.c:141 prints job->zoom =
      init_job_viewport's size-fit — settled by gdb on the DWARF-bearing
      ref binary after a probe misread cost hours; apply_job_zoom on
      BOTH plain arms; the old size-driven refusal superseded by the
      byte gate per §7.5); **B5** plain charset (labels.c:172-179:
      CHAR_LATIN1 byte-translates silently, everything else
      htmlEntityUTF8 — one shared switch). **Addenda**: A1 the
      strconv routing for late_double_node/late_int_node (C's
      `if (d < min)` RETURNS NaN — the port's former `f64::max` would
      have clamped it); A2 the shared map_bool + the set_edge_type
      fold to neato::state; A3 dead prefix scanners deleted.
      **Ruling 1a lesson** (qsort tie permutation): an
      whole-engine-output divergence class — every default-area node
      sorts equal and glibc's mergesort permutation decides the
      tiling; pinned by the committed qsort_probe.c bit-gate.
      **Probe-misread lesson**: `graph 1 0.9821 0.9821` — the 1 IS
      the zoom field; hours of source-chasing collapsed to one gdb
      query; recorded: probe output gets read verbatim or not at
      all. **DEV-004 sanctioned skips** (witness-verified honest):
      Latin1.gv -Tplain's label line is reference-nondeterministic
      (5 runs/5 md5s; freed-buffer return at output.c:103-108 +
      write.c:203) — named skip consts (sweep_formats.sh 2 entries,
      cross_validate 1), loud SKIP lines, floors subtract exactly.
      **Witness: PASS** (21 oracle pins all carry ref-binary or
      committed-C-probe legs; the fix commit is additive on tests; no
      new todos). **Gates re-run personally** (worktree pre-merge AND
      master post-merge): clippy 0; 33/33 suites × {debug,
      ignored-debug, release, ignored-release}; sweep 878/880 (dot +
      patchwork, 2 DEV-004 skips, 0 failures); ci.sh 0 (wasm
      823,480 B). Master merge needed a goldens regen (the corpus
      seed's dot-engine goldens live only in the worktree — the known
      P1 gitignored-goldens shape; generate_corpus.sh + M2_ENGINES=
      patchwork --engines, then 33/33 × 2 re-confirmed). **Officials**
      2026-10-04T05:29:55Z (ENGINE=patchwork, cores 2,3, rounds 5,
      load 4.23 decaying): per-file ratio_perf 0.96-1.15, **TOTAL 1.02**
      — under the 2.0 ceiling, first M2 per-engine officials.
      **Parked addenda**: AD-1 diagnostic-ORDER corner (the engine's
      unknown-splines warning hits stderr immediately while C's html
      label error prints in graph_init BEFORE the engine — reversed
      order on doubly-pathological graphs; latent since W1, not a W2
      regression; pin + fix ride a later wave); AD-2 the SVG
      translate(nan) SIGN on area=inf/nan (2 bytes; C's pagination
      expression tree not reproduced — README known-gaps, the
      inf/nan pins keep everything else honest); witness advisory 1:
      generate_corpus.sh's M4 engine-spelling whitelist validates
      AFTER the generation loop (regeneration-repairable; reorder
      next pass); advisory 2: plain_c.rs "twelve" comment drift
      (assertion correctly requires 14). Deferred unchanged: fuzz
      ATTRS-space extension, the snprintf(40) corner. **Next**: Tier
      A dispatch — W5 implementer FIRST (the long pole;
      neato.allium 1434 lines + rulings; DegType measure-then-decide
      is its step 0), then W3 (osage; OWNS the ortho router) and W4
      (twopi) staggered; W6∥W7 after W5; W8 last.

  40. *W3 (osage + ortho router) close ledger (2026-10-05, controller-run
      close):* W3 landed as 17 commits over 50a2fb5 (the wave + the
      W3.1 fix wave together) plus one controller merge commit, rebased
      over 429e416 (zero intersection:
      master carried only docs + the daf2bcd script law), ff-merged @
      **cd2a146**; w3-osage worktree removed, branch deleted at this
      close. **Review cycle** (opus hunks → fix wave → controller
      re-run → allium:witness): the witness's randomized differential
      (720 graphs × svg/canon/plain → 0 byte diffs) peeled THREE stacked
      divergence layers the corpus gates could not see (W3.1/F1): every
      per-tail out-edge walk now follows cgraph's agfstout order
      ((head AGSEQ, edge AGSEQ), cgraph/edge.c:388-402) via one shared
      `out_edge_walk` helper at 7 sites; maze updateWts reads a
      fixed-per-loop isBend (maze.c:175/:189); and add_p_edges' dtflatten
      walk reads the LIVE spine (dtmatch inside the walk splay-rewrites
      the followed chain — the port's snapshot walk was "too correct").
      Plus B3 fixedsize cluster, B4 curved verbatim (routespl.c:773-931),
      B5 debug residue, A4 pack-sort stability note. **Dispatch-seam
      ruling landed at merge** (merge-notes item 3, W4 convention): the
      free `gvc::layout()` routes through `engine.plugin()` — which
      repaired W2's patchwork freeze in passing (the free fn never grew
      a Patchwork arm; nop_c's Unimplemented list had been green for the
      wrong reason since W2) — nop_c's list now names only the truly
      unported {neato fdp sfdp circo}, and patchwork/osage/twopi carry
      landed pins. **F2**: `goldens_corpus_sync_no_true_orphans` turns
      the loud-skip comments into an enforced test. **Shared-golden law
      proven live**: the controller's earlier cleanup had deleted W3's
      legitimate osage groups with W4's over-gen trash; regenerated
      from master (88/88/88) — daf2bcd's additive engines-mode held
      (meta corpus:91 untouched, W4's twopi seeds intact); W5's
      golden-clobber incident is the case this law closes. **Gates
      re-run personally** (worktree pre-merge AND master post-merge):
      clippy 0; debug --no-fail-fast 473/0 → 475/0 (+2 landed pins);
      release 472/0 → 474/0; ignored 72/0; sweep osage 439/440 + 1
      DEV-004 skip + 0 failures. **Witness: PASS**. **Officials**
      2026-10-05T07:50 CST (ENGINE=osage, cores 2,3, rounds 5): per-file
      ratio_perf 0.78–1.16, **TOTAL 0.91** — under the 2.0 ceiling
      (M2 signature ruling 3), osage's first run FASTER than C overall.
      **Recorded for W4/W5 rebases**: the ngk10_4 root cause was NOT
      vAdjust — it is the poly.rs Round-kind gate (shapes.c:1953
      regular = template ∥ `regular` attr; poly.c:140/:236 kind =
      CIRCLE iff regular, else 0 → 20-gon SAT); W4's fix landed
      (d4beff1), W5's pin12_poly_kind_svg is the master baseline;
      per-tail walks must adopt out_edge_walk (item 3b); equivEdge
      substrate = W3's field-wise comparator; R-tree = W4's
      label_index.rs. **Next**: W4 rebase+adopt (in flight), then
      margin-fix rebase+close, then W6∥W7 briefs.

  41. *margin-fix (render attrs) close ledger + four controller items
      (2026-10-06, controller-run close):* the graph-level render
      attribute wave — `margin` (emit.c:3229-3320, the full
      init_job_pagination/setup_page consumer chain + gvprintdouble's
      50-byte buffer incl. the SIGABRT regime) and round 2 `pad`
      (emit.c:3290-3307, GRAPH units moving the whole pagination chain),
      `pagedir` (pagecode's exactly-two-spelling read; the ignored-warning
      fires at gvRenderJobs:4294 BEFORE every emit-time warning —
      order-pinned), `dpi`/`resolution` (emit.c:3334-3353;
      PageInfo.scale = zoom×dpi/72; the three ROUND chains take real dpi),
      `-y`/Y_invert (-Tplain flips inside PS2INCH, -Tdot wraps the M0
      yDir seam, -Tsvg byte-INVARIANT under Y_GOES_DOWN — probed
      md5-identical), plus C's one-flag-per-token flag consumption
      (input.c:279-280; `-y=1` rendered rc 0 where the port errored). 6
      commits, rebased zero-conflict onto the W4 merge point, ff-merged @
      **1b50cfe**; worktree removed, branch deleted at this close. 36
      live-oracle pins (margin_c 16 + canvas_c 20); BASE evidence 16
      red / 4 green (each item's red set proves its fix). Deferred +
      README'd: -O auto output filename (gvdevice.c:84-115; the pin
      asserts the divergence identity), -c/-P unported families. Gates
      re-run personally on master @ 6ecd329: clippy 0; debug 481/0;
      release 480/0; **ignored 127/0** (+36); sweep dot 454/455 + 1
      DEV-004 + 0 failures. Witness: none (fix-wave class; the pin sets
      + BASE evidence carry attestation).
      **Erratum to #40**: the master-side "sweep osage 439/440" citation
      was VACUOUS — sweep_formats.sh resolved corpus.list paths against
      the INVOCATION cwd, so a run from the repo root turned every leg
      into "can't open" on BOTH sides (rc 2 == rc 2, empty == empty) and
      the byte tally passed at the full count (my run; W3's worktree-side
      numbers were real, and the 720×3 witness differential carried the
      substance). Fixed with $HERE resolution + a loud hard error on any
      missing corpus file (W4 close commit 3fb3f06), verified
      cwd-independent from `/`; real osage numbers on the 91-list:
      **454/455 + 1 DEV-004 + 0**. The CRASH_FOR_CRASH named list
      (merge-notes item 6) landed in the same commit: twopi
      single-node-root ×5 formats judge PASS only on (ref rc 139 silent ∧
      port rc 101 loud ∧ both stdouts empty); any other shape stays FAIL.
      **generate_corpus.sh law bug (daf2bcd debt, found by margin-fix)**:
      the mode tests were `[ -z "$ENGINES" ]` against a NUMERIC flag —
      "0" is non-empty, so the default-mode M0 wipe and meta rewrite were
      DEAD CODE and every run fell into the engines-mode meta-append that
      cites M2_ENGINES before its default assignment (set -u abort on
      plain `--engines`; the default path would have aborted at the next
      full regen). Fixed @ **6ecd329** (`-eq 0` idiom + default hoisted);
      default-mode regen verified live (meta rewritten corpus:91; canon
      119 / dot 91 / svg 28 / plain 14; engine groups untouched).
      **AD-3 (parked)**: the DOT engine panics on some random graphs —
      mincross.rs:2385 `ND_order == window base + slot` (T11a's aliasing
      debug pin), port rc 101 vs ref rc 0. Pre-existing (witness ruling-2
      flag; invisible to W4's gates). Reproducer preserved at
      /home/nzinfo/w4-witness-evidence/randiff/g004.gv. Either the
      aliasing derivation missed a C case (cluster.c:242 class) or a real
      port bug — a dot-owner fix task, not a wave regression.
      **AD-4 (parked)**: the double-transcription collision. W4's twopi
      carries its own neato-family stack (legal.rs 444 lines; the
      obstacle family in its splines.rs 671) while W5's branch carries an
      independent one (router/stress/matrix/kkdist + its legal variant).
      Law: ONE transcription per C family; W5's is the correctness
      baseline (probe-verified field-sides mask + swap_ends_p-constant-
      false); the alignment round fires after W4's perf wave settles.
      Two known C-source misreadings flagged to both sides to self-check:
      dijkstra's 0-based "even slot = right child" parent formula
      (dijkstra.c:36 — a 1-based (i-1)/2 misread yields FLT_MAX distances
      on len-attributed graphs) and swap_ends_p ≡ false
      (neatosplines.c:39-42 — the sflag/eflag swap is dotsplines.c:113's
      dot-only mechanism).
      **W4 state at this close**: merged @ 4ee4e52 with witness PASS
      (3rd ruling: the implementer's root-cause REVERSAL verified against
      C first-hand — agfstout reads out_seq only (edge.c:26-37), so
      init.rs's out-image walk was correct and Comp::new already matched
      agfstedge's block order; the true defect was the equiv-map
      arena-order walk, fixed by shared `per_tail_edge_walk` at the four
      per-tail loops; differential 460 graphs / 1380 legs → 0 diff with
      162 refusal legs rc+stdout+stderr byte-equal; the concentrate
      global (input.c:700-701 → postproc.c:104) wiring landed as the
      differential's 4th find) — but **OFFICIALS BLOCKED**: ENGINE=twopi
      TOTAL ratio_perf **8.00** (ceiling 2.0; wideflat-m 30.6, real by
      single-shot probe under equal load — an algorithmic-complexity gap,
      not noise). Perf-fix round in flight; W4's own ledger entry lands
      with its green officials (#42). Master merged W4's full gate
      battery: debug 481/0, release 480/0, ignored 91/0, sweep
      twopi+osage 903/910 + 5 CRASH_FOR_CRASH + 2 DEV-004 + 0.

  42. *W4 (twopi) close ledger (2026-10-06, controller-run close):* the
      long close — d4beff1 (ngk10_4 poly-kind) → rebase+adopt over the
      W3 merge → witness FAIL (walk-order differential) → fix e3127eb
      with the root-cause reversal (see #41) → witness PASS → ff @
      4ee4e52 → **officials FAIL 8.00** → perf round → officials
      **TOTAL 0.71**. The perf round (8dbe5ac, +63/−38 in twopi/
      splines.rs + Cargo.toml): `perf record --call-graph dwarf` pinned
      33.5% in `end_shape_data` + ~45% malloc/free — make_straight_edge
      ran an O(nodes) `ShapeData` precompute with deep PolyInfo/Field/
      TextLabel clones PER EQUIVALENCE CHAIN = O(E×N), where C reads
      `ND_shape(n)->fns->insidefn`'s live pointers per edge, O(1), zero
      copies. Fix = `ShapeData<'a>` borrowed views (`&PolyInfo`+scalar
      dims, `&Field`) + per-edge live resolution inside the clip closure
      (C's shape); [profile.perf] gained debug symbols (codegen
      unchanged). Byte-neutrality proven: perf-corpus 50/50 (rc+stdout+
      stderr), the witness differential 220+400 graphs 0 diff, all
      suites (my re-run on master @ 8dbe5ac: debug 481/0, release
      480/0, ignored 127/0, clippy 0, sweep twopi+osage+dot 1357/1365 +
      5 CRASH_FOR_CRASH + 3 DEV-004 + 0). **Officials**
      2026-10-05T16:54:33Z (ENGINE=twopi, cores 2,3, rounds 5,
      controller-run): per-file 0.29–1.89, **TOTAL 0.71** — under the
      2.0 ceiling, twopi FASTER than C overall (layered 0.29–0.42,
      clusters 0.60–0.67, crossings 0.85–0.91, htmltables 0.95; the two
      >1.0 legs wideflat-m 1.89 / mixed-m 1.12 trace to the reported
      item below). **Process violation recorded**: the implementer ran
      perf_harness.sh (officials are controller-only per the perf
      chain); its BASELINE section stays (append-only history), the
      OFFICIAL row is the controller's 16:54:33Z run, and implementer
      diagnostics go through profiling only, never the harness.
      **Reported, not fixed (next perf item)**: `support/ccomps::dfs`
      searches every node's edges by full-list scan (`edges.iter().find`
      per node) = O(N×E) where C walks agfstout lists = O(N+E) — shared
      W2/W3/W4 surface; byte-neutral fix shaped (one-time per-tail
      bucket index keeping arena order = DFS discovery order unchanged);
      projected wideflat-m ~1.3 after. Self-checks clean: no
      dijkstra/heap transcription in the twopi surface (BFS is a FIFO
      list), no swap_ends/spline_merge arms (C's neato sinfo hardcodes
      both false, neatosplines.c:33-42). Worktree removed, branch
      deleted at this close. **Tier B (W6 circo ∥ W7 fdp) stays PARKED
      until W5 lands + the AD-4 alignment round settles — dispatching
      them earlier would create a third parallel neato-family
      transcription.**

  43. *t-perf-ccomps close ledger (2026-10-06, controller-run close):*
      the #42 reported shared-surface item, fixed as its own mini-wave @
      **5558767** (+145/−22 support/ccomps.rs, +16 twopi/mod.rs). Three
      O(N·E) full-list scans became O(N+E): `dfs` (a CSR `WalkIndex`
      built once per `scan`), `node_induce` (one O(E) position index),
      and twopi's multi-CC induced build (per-tail arena-order buckets).
      The semantic trap was audited BEFORE coding (as instructed): the
      retired form's per-node filter block ran to completion atomically
      (mark-on-push pops each node once, no cursor reuse, no
      restart-from-head), so bucket+sequential consumption is EXACTLY
      the old candidate sequence, and C's agnxtout cursor never re-asks
      a node either — contract documented on WalkIndex. Byte-neutrality:
      perf-corpus 30/30 per step, all suites (my re-run on master:
      debug 481/0, release 480/0, ignored 127/0, clippy 0), randiff
      220+400 graphs 0 diff, sweep twopi/dot/osage/patchwork clean.
      Perf: wideflat-m -Ktwopi wall 0.565s → 0.263s stepwise (dfs →
      node_induce → induced; now UNDER ref's 0.289s; profile has no
      scan-class symbol above 2%). **Officials** (controller,
      2026-10-06): ENGINE=twopi **TOTAL 0.50** (was 0.71), ENGINE=dot
      **TOTAL 0.73** (no regression) — both appended to BASELINE.
      Worktree removed, branch deleted at this close. Note: a fresh
      worktree's first debug run shows 2 environmental reds
      (goldens_corpus_sync + the adjust reference) until the gitignored
      ref-root/golden links are populated from the master checkout —
      recorded so the next worktree opener doesn't chase it as a
      regression.

  44. *AD-3 close ledger (2026-10-06, controller-run close):* the dot
      engine's random-graph panic RESOLVED — root cause: the T11a
      aliasing derivation missed a window PHASE, not a port algorithm
      bug. C stamps ND_order WINDOW-LOCALLY during the multi-component
      phase (install_in_rank, mincross.c:1163, inside init_mccomp's
      advanced window, mincross.c:429-433); base+offset holds only for
      the CLUSTER windows (merge_ranks stamps at ipos, cluster.c:236-242)
      and after merge2 (mincross.c:826-828 re-stamp). Runtime probe at
      the panic: gi=root, window storage=root, base=4 (init_mccomp had
      advanced), r=1, ND_order=0/1 — slot-local values the old pin read
      as base+slot violations. Release builds (assertion compiled out)
      had been byte-identical to the reference on g004 ALL ALONG — the
      algorithm was right, the debug invariant was wrong. Fix @
      **11cc612**: the three reorder pins + the F-1 snapshot build are
      PHASE-AWARE (window storage == the walked graph's own array →
      slot-local; window into the root's array → base+offset), pure
      debug code, release bytes unchanged by construction. Pins:
      `ad3_pin` + 4 ignored pins (g004 + three neighbor shapes, canon+
      svg+plain byte-compare, both sides rc 0 — the oracle the panic had
      been denying) — ignored 127→131. Gates re-run personally on
      master: debug 481/0, release 480/0, ignored 131/0, clippy 0,
      sweep dot+twopi+osage 1357/1365 + 5 CRASH_FOR_CRASH + 3 DEV-004 +
      0. Worktree removed, branch deleted at this close.
      **AD-5 (new, routed to a round)**: 4 randiff graphs (g038/g132/
      g143/g154) diverge from the reference on **-Kdot svg/plain**
      (canon clean) — a spline-geometry class; three carry weight=0
      edges (flat_reorder's constrained-flat-edge exclusion is the
      suspect), g154 has none (self-loop + point-shape class). Verified
      pre-existing at d76c894 (per-graph release-binary comparison);
      reproducers live in /home/nzinfo/w4-witness-evidence/randiff/ —
      copy them into a committed c_harness fixture at the round's
      start.

  45. *AD-5 close ledger (2026-10-06, controller-run close):* the
      -Kdot svg/plain spline divergence on the 4 randiff graphs
      RESOLVED — one line: the port's `interclexp` flat arm passed
      `subg` to `flat_edge` where C binds `g = dot_root(subg)`
      (cluster.c:163) and passes THAT (cluster.c:193) — so C's
      `GD_has_flat_edges` lands on the ROOT, never the cluster, and
      every cluster pass's flat_reorder gates on its OWN flag
      (mincross.c:1331) and early-returns: the LR-fix NEVER runs in a
      cluster pass, the two cross-cluster flat edges stay unmerged in
      flat_out, dotsplines splits them at `le0 != le1` into two cnt=1
      groups, and makeSimpleFlat(cnt=1) draws two overlapping straight
      lines — which is the reference output. The port's subg mistake
      armed the cluster's flag, ran the LR-fix, flat_rev'd a
      cross-cluster pair backward, merge_oneway'd to_virt, and fanned
      what C draws straight. Plus the accompanying transcription bit:
      C's `elist_append(e, ND_other(agtail(e)))` in flat_rev ALLOCATES
      the other-list (pointer non-NULL) — the port's `other_list` bit
      was not set there; supplied. g154 (no weight=0) fixed by the same
      line — one class, one root cause; the weight=0 suspicion from
      #44 was wrong. Fixtures committed (g038/g132/g143/g154 in
      c_harness) + `ad5_cross_cluster_flat_edge_fixtures` pin (4 ×
      svg/plain byte-compare). Gates re-run personally on master @
      **94daa82**: debug 481/0, release 480/0, ignored 132/0, clippy 0,
      sweep dot+twopi 903/910 + 5 CRASH_FOR_CRASH + 2 DEV-004 + 0;
      implementer's DOT-leg differential went 652/660 → **660/660**.
      Worktree removed, branch deleted at this close.
      **AD-6 (new, routed)**: g197 diverges on -Kdot svg/plain (canon
      clean), minimized to two lines:
      `digraph{ n2 -> n1 [tailport=w]; n1 -> n2; }` — a cross-rank
      reversed edge pair whose tailport fails ports_eq so the pair
      stays unchained, and the two regular chains' box-routed bends
      differ (base==fixed on both sides of the ranking); verified
      pre-existing at 6d1c9e2. Reproducer at
      /tmp/randiff/g197.gv — commit it as a fixture at the round's
      start (same class of action as AD-5's).

  46. *AD-6 close ledger (2026-10-07, controller-run close):* the g197
      tailport-pair divergence RESOLVED by one default value —
      `EdgeInfo::default().tree_index` was **-1, must be 0** (state.rs,
      @ **85bef5c** on 08e3a12). Mechanism (three gdb sessions to
      close): C's model-edge records are calloc-zeroed (agbindrec), so
      a MODEL edge's ED_tree_index stays 0 forever — ns's -1 sweep
      (ns.c:905-913) walks only the fast ND_in lists (chain images),
      never the model edge (gdb at dotsplines.c:353: the model
      n2→n1[tailport=w] edge carries ti=0, ns's tree slot 0). The
      port's -1 default made dotsplines' `edge_cmp_ports` read
      `(-1) & 32 = 32` = spurious BWDEDGE on the uncollected main edge
      → it swapped one comparison object's port view and not the
      other's → edgecmp sorted [bwd, fwd] where C sorts [fwd, bwd] →
      the MAINGRAPH carrier became the group CANDIDATE → the "-C is
      on" split arm (dotsplines.c:377-379) fired → C's one cnt=2
      Multisep fan became two cnt=1 independent routes → bent where C
      draws straight. Three honest handbacks preceded the fix (the
      tree_index-lifecycle hypothesis → the fast-table membership
      hypothesis → the calloc-zero fact); the fixture (c_harness/
      g197.gv) landed first, the fix last. Safety: ns's own sweep
      overwrites the fast images to -1 before tree building (default
      invisible there); collected edges are setflags-stamped (81/161);
      the ONLY reader of the default is the uncollected main edge —
      exactly the divergent behavior. Verified: g197 svg/plain
      byte-identical; AD-5's four fixtures regression-free; DOT-leg
      differentials 220+400 graphs × 3 formats = **1860 legs 0
      mismatch**; witness differ (twopi) 220+400 = 0 diff; all suites
      (my re-run on master: debug 481/0, release 480/0, ignored
      **133/0** — the ad6 pin ×4 shapes, clippy 0, sweep dot+twopi+
      osage 1357/1365 + 5 CRASH_FOR_CRASH + 3 DEV-004 + 0). Worktree
      removed, branch deleted at this close.

  47. *W5 (neato) close ledger (2026-10-07, controller-run close):* the
      biggest wave — the solver-driven engine (stress majorization,
      KK, sgd; the DIGCOLA/IPSEPCOLA boundary per the W5b/W5c ruling)
      + the shared neato-family stack, landed as ~30 linear commits
      over efe4de7 (ff @ 6c360d6), then the controller close set @
      **884cd60**. **Staffing rotation (recorded)**: the original
      implementer delivered increments 1-9 + the pin suite, then
      context-rotated over ~1000 tool uses and many 429-wall
      resumes (handbacks became restatements); a FRESH class finisher
      was seeded with a distilled state brief and closed the last
      five classes in one long round. **The alignment round**
      (69c41d0, merge-notes items 1/2/3b executed): legal.rs = ONE
      transcription (W5's, the correctness baseline: field-sides
      mask + swap_ends_p ≡ false), the obstacle/spline family = W4's
      splines.rs with W5's router semantics folded in, the solver
      stack survives whole, the six fix set landed at its mapped
      spots. **The five close classes** (fresh finisher, each with C
      anchors): (1) multiedge — the real root cause was C's
      compute_bb (neatoinit.c:1415) running for BOTH n_cc arms and
      REPLACING GD_bb from node boxes + RAW ED_spl list points (the
      router's curve cover excludes a parallel-edge bulge's inner
      control points); (2) pgram — gen_poly_nodes' dy read bb.X where
      C reads LL.y (pack.c:294-295), shifting the whole cell raster;
      pack bbs = fresh compute_bb per component (pack.c:800-824);
      (3) self-loop edge labels placed DURING routing
      (splines.c:861-873) + makeSelfArcs updateBB/makePortLabels
      (neatosplines.c:218-243); (4) ratio=fill — the postprocess bb
      merge must not floor LL at the origin (C's translate-entry bb is
      strictly positive after the fill scale, utils.c:641-647); (5)
      html-table edge ports (shapes.c:2892-2897) + edge labels sized
      through the parsed-HTML path. Plus the mid-wave finds: C's
      map_edge keeps spl->sp/ep PRE-translate (the arrow mixed-frame
      bug-for-bug, output.c), the chain walks must follow ED_to_virt's
      forward LIFO (a position scan hang), pack shiftGraphs moves the
      bezier-embedded endpoints. **Witness: PASS** (randiff batch B
      600/600 reproduced personally; the Latin1 leg PROVEN DEV-004 —
      5 ref runs 5 md5s, port deterministic with identical positions;
      all 5 C anchors verified first-hand; zero test loosening) with
      three close conditions, all executed: the neato|plain|Latin1
      DEV-004 row (sweep + cross_validate), the master default-mode
      regen over the 93-file corpus (healed the three disclosed
      golden-absence reds; canon 123 / dot 93 / svg 30 / plain 15),
      and landed(Neato) + neato groups 93/93/93 (my flip commit also
      added the free gvc::layout Neato arm — the freeze class's third
      instance, this time caught by the controller's own
      neato_layout_is_landed pin before any merge). **Gates re-run
      personally on master**: debug **488/0**, release **487/0**,
      ignored 157/0, clippy 0, sweep dot+neato+twopi+osage 1851/1860
      + 5 CRASH_FOR_CRASH + 4 DEV-004 + 0 failures. **Officials**
      2026-10-07T02:23:07Z (ENGINE=neato, cores 2,3, rounds 5): per-
      file 0.99–1.31, **TOTAL 1.04** — under the 2.0 ceiling; neato
      essentially at parity on arrival (the 1.31 wideflat leg = the
      stress solver's dense path, an optimization-phase target).
      Worktree removed, branches deleted (w5-neato,
      w5-neato-prealign) at this close. **Tier B (W6 circo ∥ W7 fdp)
      UNLOCKED** — briefs + distills next; then W8 (sfdp) closes M2.

  48. *W7 (fdp) in-flight ledger (2026-10-07, implementer round)*:
      three entries. (a) **forcelabels** — gv_postprocess's label_params_t
      .force = late_bool(gp, "forcelabels", true) (postproc.c:568); the
      fdp port's PostState originally hardcoded force=false and the xlabel
      placer dropped crowded edge labels (dfa: 12/20 placed + the
      "exterior labels" warning vs the reference's silent 20/20); fixed
      in the fdp post build with the twopi twin's spelling — recorded
      because EVERY neato-family engine landing must re-derive this read,
      the third instance of the class. (b) **P11's single-edge ED_count
      mystery** — on `cluster_a -- x; ... splines=compound` (ONE clone
      edge after processClusterEdges), the reference enters
      compoundEdges' routing arm with ED_count(clone) = 1 although the
      equivalence walk provably runs once with leader == e (which leaves
      the count 0); gdb-verified count=1 at clusteredges.c:227 with
      to_virt NULL; the source-level writer was not found in one session.
      The R2 pin uses the MULTIEDGE spelling where both sides' counts
      agree (2) and the arm is taken. (c) **the W7 malloc-order
      question** — layout.c's `hd > tl` (:466-469) and genPorts' `n <
      other` (:634) compare glibc heap addresses of the DERIVED graph's
      nodes; the order is byte-observable (float accumulation order →
      ulps → amplified positions) and is a deterministic function of the
      run's allocation stream, whose tcache state at deriveGraph carries
      PARSE-era chunks (traced: Heawood's two 0x70-class holes were
      allocated at parse time, freed, re-alloc'd and re-freed before the
      derived-node allocations consume them LIFO). The controller ruled
      (b) a bounded allocator model; the one-session time-box could not
      close it — the bin state at deriveGraph depends on the PARSER's
      allocation/free stream, which the engine transcription does not
      bound (the model mechanics themselves FIT: given the bin state, the
      tcache LIFO + fresh-ascending pattern reproduced the traced
      derived-node order exactly). Status: W7 unmerged pending the
      controller's next ruling on (b)'s scope.
      (d) *implementer round 2026-10-08*: classes 1-3 closed and the
      repairs are in (commit 4cad6fd): (i) the **level-epoch DNODE** —
      `DNODE(x) == dn` compares Agnode_t pointers which cannot alias
      across recursion levels, but per-level INDEX tables can (clust2's
      level-1 collapse: the stale internal a1 image index equalled the
      parent's cluster-image index, genPorts stored the port's node as
      a1, cluster_c1's whole interior collapsed); fixed with a parallel
      write-epoch table.  (ii) **final_cc's label box** reads
      `GD_label(rg)` — every level's OWN graph label, not the root's
      (layout.c:123-131; nested-cluster bb collapse).  (iii) two ulp
      repairs in poly_init: the orient hypotenuse is glibc hypot
      (shapes.c:2262) and RADIANS is `(deg)/180.0 * M_PI` (arith.h:49,
      divide first) — either alone flips fdp's INCLUSIVE overlap test
      (crazy: 16/41 widths 1 ulp off, root bb 44in vs 32in).  (iv) AGSEQ
      pre-increments (root edge seq = index+1).  **class 4 evidence
      (crazy/ldbxtried/oldarrows/sdh)**: the shadow's pop for crazy's
      first derived node is wrong — mtrace shows the reference's
      derived-node `Agnode_t` chunk (0x6f3280) NEVER APPEARS in the
      0x70-class trace (sizeof(Agnode_t) = 48 → the 0x40 class), i.e.
      the model's size-class premise holds only where a proxy
      correlation was validated (Heawood/Petersen/NaN/star/ER/h086/
      jsort/clust2 — still 600/600 randiff); for crazy the bin at derive
      carries 2 phantom chunks (the PCE 10-alloc/10-free burst replayed
      unconditionally) where reality's 0x40-class stream leaves one
      hole.  The refinement needs a second mtrace pass over the
      0x40-class stream (the tracer's size filter is a parameter) and a
      per-class bin in cshadow — tooling committed in w7-probes.
      REFINEMENT of the evidence (same session, gdb on the reference's
      OWN heap — no LD_PRELOAD, whose library shifts the heap map and
      changes hole availability): **the 0x70 tcache is EMPTY (count=0,
      head=NULL, read from the tcache struct at heap_base+0x10) at
      agopen("derived") AND at every mkDeriveNode, for clust2 AND crazy
      alike** — the derived chunks are served from the ARENA's
      unsorted/small bins and the top, not the tcache.  The model's
      tcache LIFO matched the validated graphs because the arena-bin
      serving order coincided with it there (clust2: two descending
      holes 0x...4270 > 0x...4170).  crazy/ldbxtried/oldarrows/sdh share
      ONE signature: the first derived node pops an arena hole (crazy
      0x6f3280, chunk header 0x71 verified in place), the rest carve
      fresh ascending — the model's two-chunk tcache residue inverts the
      first pair.  Extending cshadow to exactness means modeling the
      arena's free-chunk set and _int_malloc's serving order (unsorted
      scan / smallbin FIFO / best-fit split) — a step beyond the bounded
      tcache replay the ruling (b) authorized; controller call needed.
      State: sweep fdp 468/485 + 1 DEV-004 skip, randiff 600/600 both
      configs, all gates green, branch w7-fdp @ 4cad6fd.
      RULING 2 (2026-10-08, the arena-bins layer authorized) — the
      round's outcome (commit a3946d6): the mechanism is **the arena
      fastbin LIFO and NOTHING else** — glibc 2.43's tcache never
      engages on this program's stream (the 0x70 tcache measured empty
      at every mkDeriveNode on the reference's own heap; the full
      5892-alloc crazy stream reproduces under plain fastbin discipline
      175/176, the one deviation the post-derive consolidation class).
      cshadow's tcache/overflow pair is REPLACED by the hole-stack +
      fresh model, with the phase vocabulary calibrated on complete
      marked traces (the fixed-return-site tracer — per-call temporary
      breakpoints lose ~85% of events on big graphs; the recipe in
      w7-probes' history).  **crazy and clust2 are byte-identical on all
      formats**; randiff 600/600 both configs (no regression on the fuzz
      200).  The label-strdup rule: the label text's strdup lands in the
      class when the length does (ldbxtried's and sdh's long labels —
      one KEPT chunk per such node); the estimate-measure churn = the
      get_metrics_for_font_family fallback (textspan_lut.c:776) — three
      pops, two pushes on the first miss (the font-metrics row cached),
      one pop+push per node after, gated on a NON-EMPTY label attribute
      (oldarrows' label="") and a non-Times family.  **the residue
      (oldarrows/ldbxtried/sdh)**: the PCE's dict trees — dtclose frees
      Dttree cells in the tree's SORTED walk order, not the alloc order,
      and the tree cell count scales with the content — my fixed-shape
      PCE encoding matches crazy's and clust2's trees but not theirs;
      the fix = model the dict inserts as a sorted collection and
      dtclose as its in-order walk.  Also open: crazy -Tplain's viewport
      zoom — the layout coords are byte-identical and only the size-fit's
      sz differs (the root graph label's bb widening feeding
      init_job_viewport — the svg/dot/gv outputs never print it).  State:
      sweep fdp 469/485 accounted (crazy 3/4 formats), randiff 600/600
      both configs, all gates green, branch w7-fdp @ a3946d6.
      RULING 2's FINAL SLICE (2026-10-08, commits 7dbf754+): crazy -Tplain
      CLOSED — the viewport zoom read the bb's UR instead of the SPAN
      (UR − LL): the C's sz = job->bb.UR − job->bb.LL (emit.c:3367-3377)
      and the root graph label's postproc space (postproc.c:646, the
      multi-line label's padded 266.4pt) drives bb.LL.y NEGATIVE — the
      span then exceeds the UR by exactly that space.  crazy =
      byte-identical on ALL FIVE formats.  THE OLDARROWS/LDBXTRIED/SDH
      RESIDUE — the boundary evidence, measured on complete fixed-site
      traces (msfix_*.txt recipe): the derives carve FRESH-ASCENDING
      (oldarrows' DNs 0x708b60, 0x716bc0, ... ascending) while the
      traced 0x70 fastbin holds TEN UNPOPPED holes — the real malloc
      skipped a non-empty same-class fastbin — the only glibc mechanism =
      malloc_consolidate fired by the UNTRACED cross-class allocations
      (every >0x80-byte request consolidates the fastbin into the
      unsorted bin, where the holes merge with adjacent chunks and leave
      the class), which the 0x70-only tracer cannot observe — the
      consolidation-timing boundary of the ruling's escape hatch, with
      the trigger class identified.  The exact model requires the full
      cross-class stream per input (an every-malloc gdb trace with size
      conditions — feasible but a fresh calibration campaign).  State:
      sweep fdp 472/485 + 1 DEV-004 skip + 12 failures (the 3 files × 4),
      randiff 600/600 both configs, all gates green, branch w7-fdp @
      7dbf754.  THE CONSOLIDATION CALIBRATION (ruling 3, same day,
      commit 9612945): the full cross-class all-class traces captured
      (msall_oldarrows 5856 events — the complete malloc/calloc/free
      stream with chunk sizes) and the full glibc state machine built
      and validated in simulation: the per-class tcache (cap 7) + the
      per-class fastbins + malloc_consolidate fired at every >0x80-byte
      request + the fastbin refill (the head served direct, the
      remainder pushed to the tcache in walk order) — **all 35 oldarrows
      derives serve FRESH under the simulation, matching the truth**;
      crazy's derives pop the PCE hole (no consolidation trigger between
      its PCE frees and derives: its churn = 90-byte = in-class).
      LANDED: the empty-label consolidation trigger (oldarrows' 144-byte
      per-node label allocations, >0x80, clear the fastbin) — ldbxtried
      and sdh byte-identical on all formats (their long-label strdups
      pop the holes; the simulation zero DN mismatches); NET +4 legs
      (sweep 476/485).  **the residue**: biological regressed to 4 legs
      — its single `label=""` node does not fire the consolidation in
      the reference while oldarrows' identical-shape nodes do (35×) —
      the trigger's per-construct condition is the open calibration
      (the current hypothesis: the width attribute's presence —
      oldarrows width=0.5 vs biological shape=oval — needs one marked
      all-class trace of biological to pin).  oldarrows itself remains
      4 legs (its divergence = the x-layout/overlap-removal class — the
      t-layout is byte-identical, verified against the reference's
      post-t-layout coords; NOT the allocator class).  State: sweep fdp
      476/485 + 1 DEV-004 skip + 8 failures (oldarrows 4 + biological
      4), randiff 600/600 both configs, clippy 0, tests 42/0 both
      configs, branch w7-fdp @ 9612945.  THE PRISM-ARM DIAGNOSIS (the
      next ruling's slice, same day): the oldarrows/biological common
      residual is NOT the allocator and NOT an arithmetic slip — the
      landed adjust stack's AM_PRISM arm is a deliberate no-op
      (adjust.rs:1119-1122 'compiled out in this build'), and the landed
      ADJUSTMODE table assumed the no-GTS build (the prism row
      print=NULL → 'Overlap value unsupported - ignored' → the mode
      falls to none).  The reference build is GTS+SFDP: adjustMode[1] =
      {AM_PRISM, "prism"} (adjust.c:786), so overlap=false → AM_PRISM →
      fdpAdjust (adjust.c:587-630) → remove_overlap (neatogen/overlap.c,
      609 lines: the OverlapSmoother CG machine + the overlap graph +
      overlap_scaling).  Evidence: the t-layout byte-identical
      coord-by-coord against the reference's post-t-layout dump
      (oldarrows a=-1.5291698930724862 both sides); the component
      structure identical (one fdp_xLayout call, 35 nodes — an earlier
      '2 components' reading was a trace miscount); the divergence
      starts exactly at the prism arm's output.  The port = the
      prism-arm port (overlap.c ~600 lines + the OverlapSmoother CG +
      the matrix calls — the W1 matrix module provides the bases).
      State: sweep fdp 476/485 + 1 DEV-004 skip + 8 failures
      (oldarrows 4 + biological 4), randiff 600/600 both configs,
      clippy 0, tests 42/0 both configs, branch w7-fdp @ 9612945+.
      THE PRISM-PORT SCOPE INVENTORY (ruling 4 authorization
      acknowledged, 2026-10-08): the prism arm's dependency cone
      measured — remove_overlap (neatogen/overlap.c 609 lines:
      ideal_distance_avoid_overlap, the get_overlap_graph interval-sweep
      via RBTree, overlap_scaling bisection, the OverlapSmoother CG
      machine) + **call_tri.c (105 lines: the Delaunay triangulation
      B = call_tri(m, x) feeding the smoother)** + **lib/rbtree/
      red_black_tree.c (567 lines: RBTreeCreate/Insert/ExactQuery/
      Delete/Predecessor for the sweep)** + the
      StressMajorizationSmoother_smooth integration (maxit_sm=1) —
      ≈1280 C lines across three modules plus the sparse-matrix ops
      (the W1 matrix/lu/solve modules provide the bases).  This is a
      fresh W1-class transcription slice, not a final-slice calibration
      — the next session executes it with fresh budget; the branch's
      landed state (7 files byte-exact, randiff 600/600, the prism
      diagnosis + the traces + the simulator harness committed) is the
      safe handoff point.  CORRECTED SCOPE (same day, the dependency
      walk completed): the cone also includes **neatogen/delaunay.c
      (665 lines — call_tri's delaunay_tri feeds the smoother's
      graph)** on top of call_tri.c (105) and red_black_tree.c (567) —
      **≈1950 C lines across four modules** plus the sparse ops and
      the stress-majorization smoother integration (OverlapSmoother_
      smooth → maxit_sm=1 stress majorization).  The next session
      executes the port with fresh budget in dependency order
      (red_black_tree → delaunay → overlap.c → the fdpAdjust feed);
      the branch's landed state (7 files byte-exact, randiff 600/600,
      the prism diagnosis + the traces + the simulator harness
      committed) is the safe handoff point.  **CORRECTION OF THE PRISM
      DIAGNOSIS (same day, the FDPADJ gdb probe)**: the earlier
      'GTS+SFDP build' claim was WRONG — the probe 'No compiled code
      for line 588 in adjust.c' proves the reference has NO GTS+SFDP
      prism (fdpAdjust never compiled): overlap=false → adjustMode[1] =
      AM_VOR (the no-GTS table's second row) → **the landed voronoi
      stack (v_adjust) IS the reference's x-layout path for these
      graphs, on both sides**.  The oldarrows/biological divergence is
      therefore INSIDE the landed voronoi arm's execution on the fdp
      inputs (the positions identical at the arm's entry — the t-layout
      verified) — the next investigation (v_adjust's makeInfo/sizes/SC
      params on the fdp feed), NOT a port; the authorized overlap.c
      port is MOOT for these two files (remove_overlap is the #else
      error stub in the reference — 'Graphviz not built with
      triangulation library').
      THE FDP RESIDUE CLOSED (next session, 2026-10-08): **the root
      cause was NOT the voronoi machine's arithmetic** — the mandated
      geominit/sweep/clip walk-up found it one level above.  fdp's
      derived nodes INHERIT the original node's shape (layout.c:446-447
      `ND_shape(dn) = ND_shape(n); ND_shape_info(dn) = ND_shape_info(n);`),
      and `makeInfo` reads it to build the polygon: the port's
      `remove_overlap_as_fdp` passed a HARDCODED stub
      (`NodeShape::Round { regular: false }`, `is_cluster: false`), so a
      circle-derived node got poly.kind 0 instead of CIRCLE (poly.c:20-21
      `CIRCLE = 2`), `polyOverlap` (poly.c:408-435) took the polygonal
      branch (a 20-gon inscribed in the circle) instead of the exact
      `dx²+dy² <= d²/4` test, the initial `countOverlap` came out 47
      where the reference's is 49, and the vAdjust loop's
      `cnt >= overlapCnt` test (adjust.c:439) flipped `badLevel` →
      `increaseBoundBox` (INCR 0.05) fired → the clip window grew
      (pymin −2.2318 → −2.4295) → every later voronoi clipped against a
      different region.  FIX: read the shape from the per-node row
      `fdp_init_node_edge` already builds (`st.node_shape[dg.dn[n]
      .anode]`, fdpinit.c:77-81 = the same `poly_init` product) and
      `is_cluster` from `dg.dn[n].clust.is_some()`.  **oldarrows is now
      byte-identical in all five formats on both sides** (the count
      reads 49) — the residue was never in the machine.  The SECOND
      residue (biological) is NOT the voronoi arm either: biological
      never reaches vAdjust at all.  Its offset is the ALLOCATOR model:
      the reference's own derived-node addresses (dnaddr7.py, gdb at
      mkDeriveNode, ASLR off) show biological's first two derives at
      DESCENDING hole addresses (cluster_0 0x6f4be0, product 0x6f4ac0 —
      a popped fastbin pair — then a jump to the fresh region), i.e. the
      `processClusterEdges` holes SURVIVE to the derives, while
      oldarrows/sdh/ldbxtried derive fresh-ascending.  The committed
      `label_len == 0 → holes.clear()` heuristic was a curve-fit whose
      premise is false (a 1-byte strdup is a 32-byte minimum chunk and
      consolidates nothing); it happened to match oldarrows (which is
      order-insensitive: no clusters, one fdp_xLayout call) and broke
      biological.  LANDED — the principled replacement: glibc's
      consolidation rule (any request whose chunk size reaches the
      large-bin range, `nb >= MIN_LARGE_SIZE` = 1024, runs
      `malloc_consolidate` and empties the fastbin) fired at the C sites
      the ≥512-byte LD_PRELOAD traces show — `fdp_init_node_edge`'s node
      list (`gv_calloc(nn+1, 8)`, fdpinit.c:96), `fdp_tLayout`'s grid
      (`gv_calloc(agnnodes, sizeof(cell))` = 32·n and
      `gv_calloc(nnodes, sizeof(node_list))` = 16·n; grid.c:45/178 —
      the traces factor exactly: oldarrows 1120 = 35·32, ldbxtried 1632 =
      51·32 and 816 = 51·16, sdh 2400 = 75·32 and 1200 = 75·16) and
      `expandCluster`'s port array (`gv_calloc(sz+1, sizeof(bport_t))`,
      layout.c:674, sizeof 24 — ldbxtried 1032 = 43·24) — plus the
      per-graph empty-label-default consolidation: a graph whose NODE
      DEFAULT sets `label=""` (a `node [...] label=""` statement:
      oldarrows 35 nodes, sdh 75, ldbxtried 6) consolidates before its
      derives, while biological's single per-node `product [label=""]`
      does not.  State: **sweep fdp 484/485 byte-identical + 1 DEV-004
      skip + 0 failures** (all four named residues green in all
      formats); the W1 side is UNMOVED — neato 484/485 and dot 484/485
      with the same single DEV-004 skip each, 0 failures; clippy 0;
      `W7_DEBUG_*`/`W7_DBG_*` instrumentation and the prism cone residue
      (the drafted rbtree.rs + delaunay.rs and their `pub mod` lines)
      STRIPPED in the same commit.  Remaining refinements (recorded, not
      blocking — both named by the W7 witness, 2026-10-08): (1) the
      per-graph hole BUDGET — ldbxtried's first derive pops one hole and
      biological's two — needs the real serve order beyond the LIFO
      fastbin (the same unsorted/smallbin semantics the earlier ledger
      entry named); the corpus is green with the boundary as measured.
      (2) `empty_label_consolidate`'s `empty_label_nodes >= 2` threshold
      is itself a narrow fit — pinned only by biological (1 explicit
      per-node empty label) vs ldbxtried (6, via node-default blocks);
      a hypothetical graph with >= 2 EXPLICIT per-node `label=""` (not a
      node default) would consolidate in the port where the reference
      provably does not — the same curve-fit class the round's own
      anti-heuristic argument flags.  The boundary lands in the
      optimization phase's fuzz watch if such a graph ever generates;
      the corpus + randiff 600 are green as measured.

  49. *W7 (fdp) close ledger (2026-10-08, controller-run close):* the
      wave = the fdpgen family (~2.7k C lines) behind the P25 plugin +
      the cshadow allocator model (the bounded-shadow ruling) + the
      strip.  31 commits over 6ea47e1, ff-merged @ **0abccf3** (the
      witness fixups rode the tip).  **Witness: PASS, all six claims
      confirmed** (/tmp/w7-witness-record.md) — every gate number
      reproduced exactly (debug 490/0, release 489/0, ignored 190/0,
      clippy 0, sweep fdp 484/485 + 1 DEV-004 with the arithmetic
      verified 484+1=485=97×5, sweep neato+dot 968/970 unmoved, randiff
      600/600 + neato 600/600, DEV-004 re-proven live 5 runs/5 md5s);
      the C anchors read first-hand; zero removed assertions; the
      nop_c flips are strengthenings.  Three undisclosed findings, all
      executed at close: (1) the `empty_label_consolidate >= 2`
      threshold's blind spot ledgered in 48's refinements; (2) the
      cshadow instrumentation-era dead surface stripped (the mod.rs/
      layout.rs transcription-completeness allows are deliberate and
      stayed); (3) §5's stale "87 files" corrected to 97.  **The
      controller's own lesson (ledgered here because it generalizes):
      a liveness grep capped with `| head` declared `grid_close` dead —
      layout.rs:441 calls it; the head budget had filled on
      same-name-different-function comment matches.  Never cap a
      liveness grep.**  Close chain: rebase (31 commits, zero
      conflicts) → worktree gates green → ff-merge → master battery
      green (debug 490/0, release 489/0, ignored 190/0, clippy 0, sweep
      fdp+neato+dot 1452/1455 + 3 DEV-004 skips + 0 failures) →
      M2_ENGINES=fdp goldens regen (97/97/97; the fdp engine_groups gate
      live and green on master).  **The freeze class's ledger**: W7
      landed the FDP_PLUGIN flip + the free gvc::layout fdp arm + the
      nop_c unported list drops to {sfdp} — the W8 wave empties it.
      **Officials PENDING** (the detached supervisor runs
      ENGINES="circo fdp" strictly serially; circo's precondition alone
      is multi-hour — the fdp leg's BASELINE row + the worktree/branch
      cleanup close on its completion; circo's #48 likewise).  **W8
      (sfdp) is IN FLIGHT** (the last M2 engine) — spec + rulings
      R1-R5 @ e6d06b0, the pre-srand shuffle folded into rng-contract
      @ 2412366, brief @ 4407df1, implementer dispatched on
      w8-sfdp; its landing closes M2 → the optimization phase.

  50. *W8 (sfdp) close ledger (2026-10-17, controller-run close):* the
      wave that CLOSES M2 — lib/sfdpgen (six .c files) + the lib/sparse
      slices sfdp alone drives (QuadTree 690, the CSR SparseMatrix
      core, general.c) + Multilevel + post_process, 17 commits ff'd @
      **97e3717** (the branch predates W7's merge; the rebase sequence
      resolved the gvc.rs FdpEngine×SfdpEngine seam in both engines'
      favor).  **The restart**: the first implementer died at the 429
      wall mid-plugin-wiring; the reboot severed it; the fresh
      implementer inherited 4 commits + a 6-file WIP and found **8 real
      divergences in the WIP** (all C-anchored fixes: the sparse row-
      pointer law, the PATTERN arms, the SIGNED mask compares, copy's
      ia[m] sizing, solve_at's real dim, multilevel's nz0-after-chunk +
      the last-successful-*cA accumulate) plus transcribed VERBATIM the
      **average_edge_length missing-`+k` upstream quirk**
      (spring_electrical.c:163 `coord[dim*ja[j]]` — gdb-verified K on
      the 3-cycle; DO NOT REPAIR).  **Review + witness in parallel**
      (the W7 pattern): reviewer 1 BLOCKER + 1 MUST + 1 spec SHOULD;
      witness PASS all claims.  The BLOCKER: the interact ladder's
      `!l2` arm had its debug-assert polarity INVERTED —
      `-Gquadtree=fast Heawood` panicked rc 101 on a C-reachable,
      C-handled state; fixed 6d87528→7f3a2b6 with a live-oracle
      fast-kernel pin PROVEN pin-fails-on-BASE (the pre-fix binary
      fails it).  Why it survived: the fast/hybrid kernels were never
      run under debug assertions — the corpus legs all take NORMAL.
      The MUST: a W8_DEBUG eprintln leftover, stripped.  The SHOULD
      (controller-tended @ 59e3840): sfdp.allium's RNG rule claimed
      srand sits outside the random_start guard — FALSE at all four
      sites, corrected with the first-hand verification.  **The
      DEV-004 row** `sfdp|plain|Latin1.gv` landed controller-side
      @ 6fcfd95 (5 runs/5 md5s re-verified).  **Gates (controller
      re-run, rebased branch + master battery, identical numbers)**:
      debug 491/0, release 490/0, ignored 192/0, clippy 0, sweep
      sfdp+fdp+neato+dot **1936/1940 + 4 DEV-004 skips + 0 failures**
      (sfdp 484/485 + 1 named skip = fully accounted), randiff sfdp
      600/600.  **The sfdp golden groups are 1/1/1 BY C'S OWN EXIT
      CODES** — the stub makes every non-empty graph exit rc 1, and
      generate_corpus.sh lands rc-0 outputs only (the M0 nop-era
      convention); the sweep + randiff are sfdp's live byte gates;
      recorded so nobody mistakes 1/1/1 for a generation failure.
      **UnportedEngine RETIRED** — the dispatch is total over all 8
      engines; nop_c's unported list pin asserts EMPTY; the M2 close
      condition is code, not a doc claim.  **M2 CODE STATE: COMPLETE.**
      Remaining before the optimization phase: the officials rows
      (circo → fdp → sfdp, the supervisor runs them serially; circo's
      crossings-l ref leg ~66 min, the timing phase is multi-day per
      engine) + per-engine TOTAL ≤ 2.0 checks.  Then the optimization
      phase (every engine ratio_perf ≤ 1.0; patchwork 1.02 the known
      offender) → the production gate.
- 2026-10-22 **REBUILD-STDERR WAVE** — follow-up on the residual wave
  (`9dc42f0`), contract unchanged.  Closed (R5): `RouterTables::build_silent`
  muted the sink but not the record-label arm's raise-time
  `crate::common::err_stderr` (shapes.c:3682 → `agerrorf` writes at once), so
  every rebuild repeated the `bad label format` line — `fdp g047` printed
  four where the reference prints two.  A thread-local `SilentGuard` in
  `layout/support/nodeinit.rs` gates the eager print; `build_silent` holds it.
  Correction to the R3 entry: `agdelete(cg, n)` (layout.c:847-848) does
  **not** free the port's `Agnode_t` — `cg` is a `findCComp` component
  subgraph, and `agdelnode` (node.c:198-212) frees only when `g == agroot(g)`.
  An instrumented rebuild of the reference (source restored, `dot_static`
  byte-identical to the pinned copy again) shows the six `agdelete` calls
  followed by `freeDerivedGraph`'s `agclose` releasing all nine derived nodes
  in creation order.  Re-ordering the port's release to match regresses
  twelve legs (`g036/g071/g091/g092` x svg/dot/plain) and was reverted; the
  pre-wave stream stays and the gap is documented as a model limitation.
  Residual unchanged in substance: `fdp g027` (svg/dot/plain) and
  `fdp dot g047`, both the 0x70 shadow.  Root cause now pinned: the seven
  recycled chunks at the second sibling's derive are `findCComp`'s
  component-subgraph dicts (allocated by `agsubg` right after the derived
  nodes, freed by `agclose` before the node chunks, popped LIFO by the next
  `agopen` + `mkDeriveNode`); the port models `agopen` but neither `agsubg`
  nor its release, so the ports land on the wrong side of `n3` and three
  edge directions flip (C: `n3 -> p5` out, `p3 -> n3` / `p4 -> n3` in).  For
  `g027` the same flip hits the intra-cluster edge `n13 -> n11` and changes
  the layout structurally.  Measured-and-reverted candidates:
  `agclose(dg)`'s eight dict frees (breaks `g092`), creation-order node
  release (breaks four graphs), a component-subgraph dict model (breaks
  `g036`).  Report: `docs/specs/2026-10-22-rebuild-stderr-report.md`.
  Battery: release + `--ignored` green, clippy 0, wasm builds, `gate-fdp`
  4/640 (stdout), `gate-all` 3/5 120 (g047 now byte-equal on stderr and both
  sides exit 1).

      **2026-10-22 ALLOCATOR-MODEL WAVE.**  The residual 0x70 shadow was
      re-measured from the reference's own heap instead of inferred.  Method:
      gdb breakpoints on `malloc`/`calloc` filtered to requests 89..104 (the
      112-byte class) plus a `free` filtered by the chunk header's size word,
      with `FinishBreakpoint` for the returned address and a six-frame
      backtrace for attribution — `dot_static` carries full DWARF, so no
      source instrumentation was needed.  **Two model facts corrected.**
      (a) `tcache_count` is **16**, not 7: the reference's
      `tcache->num_slots[5]` reaches 16, and a host control program returns 16
      chunks LIFO where `tcache_count=7` returns 7 and `0` returns 1.
      (b) Consolidation is `nb >= 1024` and clears only the **fastbin**.  With
      tcache(16)+fastbin(LIFO)+clear-on-large the full 112-byte address stream
      of `g047` (296 events), `g036` (379) and `g092` (295) reproduces with
      **zero** mismatches; without the consolidation each diverges at 10-16
      events.  **Vocabulary the port never had**: `graph_init`'s one chunk;
      `processClusterEdges`'s `cmap`/`map`/`clg` (1+1+8 allocs, then `map`,
      `clg`'s 8 in `0,2,1,3,4,5,6,7`, `cmap`); the per-HTML-label libxml pair
      (2 allocs + 2 frees) in `common_init_node` **and** `common_init_edge`;
      `agopen`'s id-map 8192 and the first `mkDeriveNode`'s `n_id` 8192;
      `findCComp`'s 8 per component plus its `n_id` 8192;
      `freeDerivedGraph`'s `agclose` ordering (component dicts, then **all**
      derived nodes in creation order — ports included — then the level's 8
      dicts); the `splineEdges`/`xlnew` no-op pairs.  **Transcribed and
      measured**: the faithful replay closes `g047` in all four formats and
      keeps `g027` at its three legs, but breaks `g092`'s three — `gate-fdp`
      **6/640**, `gate-all` **6/5120** against the current 4/640 and 3/5120 —
      so it was reverted.  The measured A/F *pattern* then matches the
      reference exactly (only the two no-op dtopens differ), which pins the
      residual on the post-consolidation **unsorted bin** (glibc merges the
      fastbin into it and splits the merged region; reproducing that needs
      real chunk sizes and adjacency for every allocation in the process) and,
      for `g027`, on `splines=ortho`'s channel graph (147 extra 112-byte
      chunks from `extractVChans`/`extractHChans`/`addChan` that the port
      does not model).  Four unsorted-bin orderings (drop, ascending,
      descending, FIFO, LIFO) were each implemented and measured; none moves
      the gate.  **The calibrated stream therefore stays**, and the last four
      stdout legs are recorded as out of the shadow's reach rather than as an
      untried idea.  Report: `docs/specs/2026-10-22-rebuild-stderr-report.md`
      §5.  Battery unchanged: release + `--ignored` green, clippy 0, wasm
      builds, `gate-fdp` 4/640, `gate-all` 3/5120.

      **2026-10-22 REF_NONDET RULING.**  The four residual stdout legs
      (`fdp g027` svg/dot/plain, `fdp -Tdot g047`) are reclassified from
      "port defect under investigation" to **REF_NONDET**: the reference's
      output depends on the allocator, so no byte oracle exists for them.
      **The code says so**: `lib/fdpgen/layout.c` orders derived-graph edges
      by raw `node_t*` comparison at :466 (`hd > tl`), :501 (`dn > m`) and
      :634 (`n < other`), and the comment above :634 admits the intent ("add
      them in order if address of n is smaller than other node address").
      **Proof 1, tunable**: same static binary, same input, only
      `GLIBC_TUNABLES=glibc.malloc.tcache_count` varied — `g027 -Tsvg` has
      **seven** distinct md5s (0/1/2/5-8 → 06aff8, 3 → 29a6f8, 4 → 17d958,
      12/48/64/96/128 → 2aab17, 16/20 → 0d7cc8, 24 → 6b9b3d, 32 → 6ffa06),
      and the tc16-vs-tc0 diff changes the canvas from 968x330 to 853x322
      (200 lines), not just attribute order.  **Proof 2, different malloc**:
      a dynamically linked build of e41c710 (source copy without `.git`, so
      `gen_version.py` takes its "cannot query Git ⇒ STABLE" branch and still
      reports 16.1.0) is byte-identical to the pinned static reference under
      default glibc on all 160 corpus graphs (**control 0/160**), and with
      `LD_PRELOAD=libjemalloc.so.2` it differs on **fdp 12/160**
      (g016 g017 g022 g027 g036 g047 g091 g092 g112 g124 g127 g137) and
      **0/160** for dot, neato, sfdp — the defect is fdp-only, exactly where
      the three comparisons live.  jemalloc's `g027` bytes equal glibc's
      `tcache_count=0` bytes, i.e. one of the layouts glibc itself produces.
      **Scope**: reference vs itself (default vs tc0), 160 graphs — fdp svg
      11/160, dot 12/160, plain 11/160, canon 0/160 (canon carries no
      coordinates); other engines 0/160 in every format.  **Ruling**: the
      four legs are subtracted from the gate tally and named, never folded
      into "byte-identical" — `gate-fdp` **636/640 + 4 REF_NONDET**,
      `gate-all` **5117/5120 + 3 REF_NONDET**; the port's answers sit inside
      the reference's own output envelope (`fdp -Tdot g047` is byte-identical
      to the reference at `tcache_count=64`).  Chunk-level glibc emulation is
      explicitly **not** pursued: it would reproduce a defect, not a
      behaviour.  Artifacts: report §6, `cross-validate/ref_nondet_probe.sh`.

- 2026-10-22 **DEV-006 CLOSED** (post-M3 residual work, item B).
  `digraph{a[shape=record,label="{a|b"]}` — the reference exits 1 with
  `Error: bad label format {a|b`, re-parses the label as `\N` and draws the
  62x45pt fallback page; the port exited 0 and drew the *unterminated* group
  as if it had closed (two fields, 62x59pt).  The diagnostic plumbing was
  never the problem — `dotinit`/`nodeinit`/`twopi`/`osage` all raise
  `agerrorf`'s line at layout time — the parse itself was: C's
  `parse_reclbl` rejects EOF unless it is the top-level call
  (`(!*reclblp && !flag) || (mode & INPORT)`, shapes.c:3423), and the port's
  copy carried the parameter as `_flag` and returned success on every EOF.
  With the guard in place the parse fails, the layout call site prints, and
  the `\N` tree drives both the sizing and the render re-derivation.  Pinned:
  `-Tsvg/-Tplain/-Tdot/-Tcanon` byte-identical (815/96/170/67 B) with rc 1 and
  identical stderr, plus 11 malformed-label shapes x dot/neato/fdp/twopi all
  matching.  Pins: `canvas_c::record_unterminated_group_is_a_bad_label_format`
  and `record_syntax_errors_fall_back_to_the_node_name`.

- 2026-10-22 **DEV-005 CLOSED** (same batch).  The M1-era "ordered subset"
  of C's success-path stderr has no unported member left: the font-metrics
  fallback (`no hard-coded metrics for '<font>'.  Falling back to 'Times'
  metrics`, textspan_lut.c:776), the character-width fallback
  (`no value for width of non-ASCII character %u…`, textspan_lut.c:811-823 —
  the reference's *doubled* `Warning: Warning:` reproduced), the unknown
  arrow type (`Arrow type "%s" unknown - ignoring`, arrows.c:206) and
  `Unsupported charset "%s" - assuming utf-8` (input.c:571) were probed
  one by one against the reference and match byte for byte; the
  exterior-label count summary (postproc.c:586) is implemented at both
  `dot` and `neato` call sites.  Measured scope: 800 engine×graph legs
  (8 engines × 100 corpus graphs, `-Tsvg`) compare **stderr and exit code
  with 0 differences**.  The README's "stderr subset" paragraph and the
  §9 DEV-005 row are updated.

- 2026-10-22 **`splines=curved` CENTROID FIXED** (post-M3 residual, item B).
  The last curved residual (`neato/sfdp` on `arrows.gv`/`pgram.gv`, ~0.01-0.4 pt
  in the bend control point) is gone: `-Gsplines=curved` over the 100-graph
  corpus × 8 engines is **800/800 byte-identical**.  Root cause: C's
  `clip_and_install` grows `GD_bb(agraphof(tail))` (splines.c:318), and for an
  induced component subgraph `agraphof` is the ROOT graph — so installing one
  edge never moves the *component's* box, which is what `get_centroid`
  (routespl.c:776) hands to `bend`.  The port passed its per-component `bb`
  (the one `clip_and_install` grows) into `cycle_centroid`, so each curved edge
  bent toward a box shifted by the previous edges' arrowheads: `gdb` on the
  static reference showed `_neato_cc3`'s box at (0,0)-(40.440861,287.117844)
  while the port's had already become (-1.883997,0)-(40.440861,287.117844).
  The router now freezes the component box at pass entry (`frozen_bb`) and
  keeps the live box for the root scope, where the two are the same object and
  the growth is legitimate.  Pin:
  `canvas_c::curved_centroid_keeps_the_component_box` (two components; a lone
  component routes on the root and cannot see the bug).

- 2026-10-22 **`tailclip`/`headclip` IN THE NEATO FAMILY** (post-M3 residual,
  item B).  `graph{node[shape=box]; a--b[tailclip=false]}` with `-Kneato`
  clipped the tail anyway (the path started on the box instead of at the node
  center).  `noClip` (utils.c:476-486) is applied by `common_init_edge`
  (utils.c:558-566), which dot/osage/twopi call but the neato family does not
  — its ports come from `RouterTables::build`.  The clear is now in that
  builder (so neato, sfdp and fdp all inherit it), and the eight-case matrix
  (`tailclip`/`headclip`/both/true/0/port-bearing, three engines, svg+plain)
  matches the reference.  `normalize` and `pad` were re-probed across all
  eight engines and already match; the README's "unmodeled" list is down to
  the HTML cell-port sub-point residual.  Pin:
  `canvas_c::neato_honours_tailclip_and_headclip`.

- 2026-10-22 **A/B BACKLOG CLOSED — `splines=ortho` was already ported.**
  The post-M3 plan carried "port dot's `splines=ortho`" as the one remaining
  functional gap (the 4 514-line `lib/ortho` router).  It is not a gap:
  `layout/support/ortho/` holds the transcription (mod.rs = ortho.c, maze.rs,
  partition.rs; 4 406 lines) and `dotsplines.rs:800-818` runs the live
  `#ifdef ORTHO` block, including `setEdgeLabelPos` + the
  `Orthogonal edges do not currently handle edge labels` warning.  Verified:
  `-Gsplines=ortho` over 100 corpus graphs × {dot, neato, fdp, sfdp} ×
  {svg} = **400/400**, and dot/neato × {plain, dot, canon} = **600/600**,
  all byte-identical (rc and stderr included).  The stale doc claims were
  the only real defect: README's "loud refusals" paragraph and the
  `dotsplines` module header (which still said curved was unported and that
  the reference build does not define `ORTHO`) are corrected.  Also
  re-probed and clean: 495 generated HTML/record cell-port graphs
  (neato/fdp/sfdp/dot, `splines=line`) — the production-gate report's
  "sub-point residual" does not reproduce on this build.

- 2026-10-22 **nop2 edge-`pos` REUSE CLOSED** (post-M3 residual, backlog
  item 4).  `-Knop2` with an edge `pos` used to be the last loud refusal in
  the plain renderer.  The reuse now follows C's order: `nop_init_edges`
  parses each `pos` into `Layout::splines`; `build` installs those splines
  into the model *before* `compute_bb` (neatoinit.c:549), so their points
  grow the page (utils.c:651-658); `set_label` reads `lp` into the edge
  label and marks it set (neatoinit.c:186-193, :334-341);
  `neato_translate`/`translateE` move points, anchors and set labels by
  `ll` while the nodes move by `PS2INCH(ll)`; `spline_edges_`'s
  `useEdges = Nop > 1` arm (neatosplines.c:592, :655) leaves the edge
  alone, and a spline-bearing edge keeps its own equivalence class
  (neatosplines.c:754-759).  `user_spline`'s two warnings ride one
  `static atomic_flag` (neatoinit.c:271): the first malformed value in the
  process raises `doesn't have 3n+1 points` or `syntax error`, later ones
  are silent — `common::once` reproduces that, across graphs in one run.
  Verified: 100 corpus graphs × {nop1,nop2} × {plain,dot,svg,canon,gv} =
  **1 000/1 000** byte-identical (rc + stderr), plus a 72-leg hand matrix
  (mixed pos/no-pos parallels, self loops, multi-group `;` splines,
  `s,/e,` anchors, `splines=""`, `notranslate`, ports, negative coords,
  `-y`).  `-Tdot` for the nop family was silently echoing the *input*
  attributes (`bb="0,0,0,0"`, raw `pos`): C's `attach_attrs` reads
  `ND_coord`/`ED_spl`/`GD_bb`, which the nop engine leaves to the render
  pass, so `publish_nop_geometry` now feeds the same rows `attach_attrs`
  reads and `has_labels` gains the `EDGE_LABEL`/`NODE_XLABEL` bits
  `common_init_edge`/`common_init_node` set for every engine.  Pins:
  `canvas_c::nop2_reuses_the_edge_pos_spline`,
  `::nop2_rejects_a_non_3n1_edge_pos`,
  `::nop2_user_spline_warning_is_once_per_process`,
  `::nop_dot_attaches_the_placed_geometry`, `::nop2_dot_attaches_the_edge_lp`.
  The same pass found and closed two silent nop drops: `-Tdot` now attaches
  the registered clusters' boxes (`dfs` + `translateG`), and `xlabel`
  placement / cluster labels are refused loudly instead of vanishing
  (DEV-012; a node `xlp` *is* attached because the plain model places it,
  and the nop `-Tsvg` emit walk has no cluster leg, so a registered cluster
  refuses there too).  Remaining nop boundary: the root graph label (loud
  on `-Tsvg`, ignored by `-Tplain`'s page, so `-Tdot` prints the unexpanded
  bb there).

## 7. Process rules (learned the hard way — M0 incident record)

1. **Parallel worktrees, serial merges** (P1): each task branches `t<N>` from
   the integration branch in its own worktree; the controller fast-forward
   merges after review. Run `git status` on the main checkout **before every
   merge**; worktree convenience symlinks and goldens-regen scripts can write
   into the main checkout through shared paths (M0 incidents #1–#4).
2. **`.gitignore` must cover ignored dirs in ANY file form** — a trailing-slash
   pattern does not match a symlink. `cross-validate/golden` and
   `cross-validate/ref-root` are listed slash-less for exactly this reason.
   Worktree convenience links must never be committed — reviewers check.
3. **Dispatch hygiene**: the task brief file must exist before dispatch (two M0
   tasks ran brief-less); every in-flight agent's ID goes in the ledger the
   moment it is spawned (one agent was lost to context compaction without it).
4. **Fix rounds**: R ≤ 3 resume the original implementer; R ≥ 4 goes fresh with
   a more capable model; R = 5 is the hard cap — remaining findings are
   adjudicated (fix / park with C anchor / document), never absorbed silently.
5. **Gate discipline**: acceptance gates are byte-exact counts (canon 87/87,
   nop 28/28, plain 14/14, svg 28/28 at M0 close) plus the live
   cross_validate sweep. A killed failure must become a *failing* test, never a
   "known divergence" whitelist entry. Tests only ever get stronger; a removed
   assertion must come back stronger (final review audited the whole branch
   history for this).
6. **Oracle-required deep tests** (`#[ignore]`) must **panic when the oracle is
   absent** — a skip that can pass silently is a fake gate.
7. Report claims are audited: any "probed/verified" line the reviewer cannot
   reproduce is an incident, and the correction is annotated in place.

## 8. Deterministic-output rules

- `-V` banner omits the build date (`dot - graphviz version 16.1.0`); C appends
  `(20260904.0139)` — deliberate deviation (Ruling P7, determinism first). The
  SVG header pins the reference-build stamp via `BUILD_DATE` (maintained by
  hand when the reference build is regenerated).
- No `HashMap` iteration, no time, no cwd, no environment in output paths.
- Enumeration order questions are settled by §2's table, never by Rust's
  iteration defaults.

## 9. Deviation log

| ID | Date | Deviation | Sanctioned by |
|---|---|---|---|
| DEV-001 | 2026-09-22 | `-V` banner omitted C's build-date suffix (`dot - graphviz version 16.1.0` against `... (20260904.0139)`, input.c:240/:267).  CLOSED 2026-10-24 (BANNER WAVE): `BUILD_DATE` moved to `lib.rs` (one constant for the banner and the SVG header) and the banner prints the parenthesized stamp - determinism comes from pinning the reference's date, not from dropping it | P7 (controller), closed by the 2026-10-24 sweep of the open rows |
| DEV-002 | 2026-09-24 | `-Tps -o f` (and any unported format with `-o`) creates an empty output file before refusing — matches C's open-early timing (gvc.rs:239-242) | T12, oracle-faithful |
| DEV-003 | 2026-09-25 | wasm `convert` error path carries the failure reason only (chkPort warnings dropped) and returns a JS string: a JS consumer re-encodes the Latin-1-decoded text as UTF-8 (`E9` → `C3 A9`); lone JS surrogates arrive as U+FFFD. Inherent to the JS-string boundary | T16 + final review (doc nits) |
| DEV-004 | 2026-09-25 | `-Tplain` edge-label text after a non-ASCII first quoted char: C prints freed-buffer garbage (nondeterministic); the port prints the decoded text. Shape-matched, not byte-matched | T14b I-4, controller |
| DEV-005 | 2026-09-25 | ~~Renderer-warning stderr on success paths asserts an *ordered subset* of C's stderr (charset/entity/label-count warnings unported)~~ — **CLOSED**: the font-metrics and character-width fallbacks, the unknown-arrow-type and charset notices and the exterior-label count summary all print C's text; 800 corpus engine×graph legs compare stderr + rc with 0 differences (2026-10-22) | T11 #9, closed post-M3 |
| DEV-006 | 2026-09-26 | ~~`Error: bad label format` (unparseable record label): C exits 1 after rendering the full page; the port renders the identical page with exit 0~~ — **CLOSED 2026-10-22**: the port's `parse_reclbl` ignored C's `flag` (EOF is an error unless top-level, shapes.c:3423), so it accepted an unterminated group; the guard makes the layout-time agerrorf fire and the `\N` page byte-identical | T14b N-2, closed post-M3 |
| DEV-007 | 2026-09-26 | ``First-token unterminated quote: C **silently accepts** (exit 0, zero bytes); the port fails loudly with the scanning error`` - **CLOSED 2026-10-27 (LEXER-EOF WAVE)**: flex ends the scan at EOF inside a string or comment, so C's parser accepts the empty graph (exit 0, no bytes) and the note only appears when a body is still open and the parser rejects the EOF lookahead. The port does the same: `Lexer::eof_detail` carries aagerror's start-condition note and `Parser::syntax_error` prints it | Final review Minor-1; closed by the 2026-10-27 lexer/id sweep |
| DEV-014 | 2026-10-23 | A node with `peripheries=0` drew its base periphery instead of the penwidth-expanded outline, so the shape was half a penwidth small (`rx="27"` where C prints `27.5` for a default 1pt pen).  C's `poly_init` computes `outp` (`peripheries < 1 -> 1`) and then *overwrites* the base vertices with the outline when `outp > peripheries` (shapes.c:254-296), so the zero-periphery node has only the outline to draw.  CLOSED 2026-10-23 (FILL-RESIDUE WAVE): the ellipse branch writes the outline at `sides * peripheries` (an existing slot when there is no periphery) instead of appending, matching the polygon branch.  Flat and gradient fills alike | GRADIENT WAVE discovery, controller |
| DEV-015 | 2026-10-23 | The root graph's HTML label is placed and drawn, but two map/emit details differ: its §xlink:title§ keeps the raw table source where C replaces a table body's text with §<TABLE>§ (htmltable.c:1936-1938, the node path already does this), and the root anchor closes after the label instead of right after the canvas box (§emit_graph§'s §begin_anchor -> gvrender_box -> end_anchor§ precede every object).  Independent of fills (probed without a gradient).  CLOSED 2026-10-23 (MAP-DATA WAVE): the root label record's text (table body -> `<TABLE>`, HTML string -> source, plain -> substituted and entity-decoded) now feeds the map tooltip, and a `CloseGraphAnchor` marker in the emit prefix closes the anchor after the canvas box AND the label (emit.c:3664-3665) | GRADIENT WAVE discovery, controller |
| DEV-016 | 2026-10-23 | An edge arrowhead filled with the pen color where C fills it with the edge's `fillcolor` (which defaults to the pen: `fillcolor = late_nnstring(e, E_fillcolor, color)`, emit.c:2412-2416); `a->b [fillcolor=red]` printed `fill="black"` instead of `fill="red"`, `style=filled` not required in C.  CLOSED 2026-10-23 (FILL-RESIDUE WAVE): the non-parallel arrow style takes `e.colors.fill`; the parallel-Bézier path already used the per-segment color, as C does | GRADIENT WAVE discovery, controller |
| DEV-017 | 2026-10-23 | A `cylinder` node with `peripheries > 1` started its outline path at the wrong point (`M58,-36.73` where C prints `M62,-36.73`) - every periphery drew the base ring.  The port's bisector walk compared each vertex with its ARRAY neighbour and seeded `beta` from stale loop variables, where C scans backwards for the first distinct predecessor, seeds `beta` from it, compares against the PREVIOUS iteration's Q, and keeps the previous offset when the points repeat (shapes.c:2291-2338) - exactly the cylinder's repeated control points.  CLOSED 2026-10-23 (FILL-RESIDUE WAVE) | FILL-RESIDUE WAVE discovery, controller |
| DEV-018 | 2026-10-23 | Registered clusters emitted no anchor at all: `emit_clusters` wraps the box and the label in `begin_anchor`/`end_anchor` whenever `obj->url || obj->explicit_tooltip` (emit.c:3799-3803, :3923-3932), and the map attributes are read through `agget(sg, …)` - so a ROOT `URL` reaches every cluster, and a nested cluster inherits its nearest ancestor's value.  CLOSED 2026-10-23 (MAP-DATA WAVE): the cluster's map state reads the inherited `attr()` chain, the tooltip is preprocessed, and the box+label prims are wrapped in `Prim::Anchor` inside the cluster group | MAP-DATA WAVE discovery, controller |
| DEV-019 | 2026-10-23 | Explicit `tooltip` attributes skipped `preprocessTooltip` (emit.c:299-317): the value must run the charset conversion (`latin1ToUTF8` or `htmlEntityUTF8`) and then `interpretCRNL` (`\n`/`\l` -> newline, `\r` -> CR, any other `\x` loses the backslash) BEFORE `strdup_and_subst_obj`.  The port printed `xlink:title="a&amp;amp;b"` for `tooltip="a&amp;b"`, a literal `\n` for a line break, and `t%1` where C prints `tG` for `tooltip="t\G"`.  CLOSED 2026-10-23 (MAP-DATA WAVE) for graphs, nodes, edges (all four `<part>tooltip` slots) and clusters; a label-derived tooltip stays `gv_strdup(obj->label)` | MAP-DATA WAVE discovery, controller |
| DEV-020 | 2026-10-23 | Two object-identity attributes were ignored.  `id` on the ROOT graph is `GD_drawing(root)->id` (input.c:787-788, substituted at graph init) and `getObjId` prefixes EVERY non-root object with it (`foo_node1`, `a_foo`, `<g id="foo" class="graph">`), while the port always spelled `graph0`/`node1`/`edge1`/`clust1`; and `svg_print_id_class` appends `agget(obj, "class")` to every group's class (gvrender_core_svg.c:98-114) - inherited for clusters, own-only for nodes/edges.  CLOSED 2026-10-23 (MAP-DATA WAVE): `drawing_id`/`prefixed_obj_id`/`root_obj_id` carry the prefix (`\L` re-derives the root label text, `\G` is the graph name), `RichResult::graph_id`/`graph_class` spell the page group, and `group_class` adds the class tail.  getObjId's result is substituted as a WHOLE with the object as gobj (emit.c:176), so a `\N` inside the root's prefix resolves to each node's own name (`x\N` -> `xz_node1`); C's AGRAPH arm drops `\E` entirely (labels.c:306-322), which the port's graph substitution kept | MAP-DATA WAVE discovery, controller |
| DEV-021 | 2026-10-23 | A node's `xlabel` was drawn INSIDE the node's anchor: the shape's gencode closes the anchor before returning (shapes.c:3089-3095), so C's `emit_label(EMIT_NLABEL)` (emit.c:1829-1830) lands after `</a>` but inside `<g id="node1">`.  With a URL the port wrapped the xlabel in the same `<a>`.  CLOSED 2026-10-23 (MAP-DATA WAVE): `emit_node_prims` no longer draws the xlabel; `emit_node` appends it after the anchor | MAP-DATA WAVE discovery, controller |
| DEV-022 | 2026-10-23 | The edge render-side HTML label (and the edge `xlabel`) never set `lp.text`, so the map tooltip's `obj->label` fallback was empty: `a->b [URL=u, label=<<TABLE>…>]` printed `<a xlink:href="u">` where C prints `xlink:title="&lt;TABLE&gt;"` (labels.c:146 keeps the source, htmltable.c:1937-1940 rewrites a table body).  CLOSED 2026-10-23 (MAP-DATA WAVE) | MAP-DATA WAVE discovery, controller |
| DEV-023 | 2026-10-24 | Three HTML-diagnostic defects around the label/xlabel init, all on malformed input only.  (a) The neato/nop leg parsed a NODE label twice - `layout/nop.rs`'s `common_init_node` and `from_graph_post_nop`'s `setup_node` with `loud=true` - printing the 3-line block twice (215 B against C's 142 B).  (b) An EDGE label/xlabel/headlabel/taillabel was first parsed by the render leg, so on a graph that also failed `init_nop`'s position check its diagnostic landed AFTER the `has no position` pair, where C raises it in `neato_init_edge` first.  (c) A failing node `xlabel` lost the `in label of node a` AGPREV continuation, the error level (`dot -Tsvg` exited 0 where C exits 1) and - because the port's fallback sized the raw source as a plain label - drew `<<B>x</I>>` where C draws nothing.  CLOSED 2026-10-24 (INIT-DIAG WAVE): `layout/nop.rs` runs C's `neato_init_edge` label slice (`common_init_edge_records` - all four records) in `agfstout` order before `init_nop`'s check and before the port warnings; `nodeinit`'s xlabel build is loud (`!silent()`) and counted; `dotinit` records the error level after the xlabel (the check used to sit between the two `make_label` calls); `make_node_xlabel` appends the continuation through the new per-call `HtmlDiag::mark`/`since`; both render legs re-parse silently; and `make_html_or_plain_label`'s fatal arm now keeps `dimen` zero like `make_html_label`'s rv==3 branch (htmltable.c:1886-1890), so the xlabel placer never sets the record and nothing is drawn.  45 probe legs (e1/e5/e9/e10/h1-h6/t5/x1-x4 x dot/nop1/nop2) all byte-identical | ENTITY-DECODE WAVE discovery + INIT-DIAG WAVE, controller |
| DEV-024 | 2026-10-24 | The neato and fdp legs never raised `common_init_edge`'s `chkPort`/`portfn` warnings (utils.c:556/:564): `digraph{a[pos="0,0!"]; b[pos="1,0!"]; a:foo->b}` printed `Warning: node a, port foo unrecognized` (39 B) under dot and nop, nothing under `-Kneato`/`-Kfdp`.  Their `common_init_edge` transcription (`common_init_edge_records`) covered only the four label records, and neither engine called the shared `collect_unrecognized_ports` walk.  CLOSED 2026-10-24 (PORT-WARN WAVE): both init paths now replay that walk right after the label records - neato after `RouterTables::build`, fdp after its `init_edge` loop - and record each line as a warning.  45 probe legs (bad tail port, both ends, compass suffix, repeated edges, the `headport` attribute, undirected edges, record fields and recognized ports as silent controls, x neato/fdp/nop1/nop2/dot) all byte-identical | INIT-DIAG WAVE follow-up, controller |
| DEV-025 | 2026-10-24 | `-v` prints only C's banner; the rest of C's verbose channel is absent (the plugin list, `Using render/device/layout`, the `[Graphviz] file:line: <timestamp> Starting phase N` traces, the network-simplex/mincross/routesplines statistics and the `gvRenderJobs ... secs` line).  The reference's own output is nondeterministic (wall-clock stamps and timings), so byte equality is unattainable even for C against itself - this belongs with DEV-004's nondeterministic-reference class rather than a byte gate.  OPEN (reference-nondeterministic) - the banner half is fixed by DEV-001 | BANNER WAVE discovery, controller |
| DEV-026 | 2026-10-24 | Cluster draw diagnostics are ordered after the node/edge ones, where C emits them first.  `emit_view` lays clusters down before the objects (emit.c:3513-3515), so `digraph{subgraph cluster_x{style=filled;fillcolor="red;x:blue"; c}; d[color=nosuchcolor]}` prints the cluster's `Illegal value` before the node's unknown-color notice in C, while the port prints the node notice first: the cluster Prim build runs after `setup_objects` because the prefix needs the bb grown by label placement.  The background and root-label phases were hoisted in DRAW-DIAG WAVE; the cluster phase needs the same split (its fill/pen/gradient resolution extracted from `emit_clusters_prims`).  No corpus file carries two draw-time diagnostics, so the 8-engine sweep is unaffected | DRAW-DIAG WAVE discovery, controller  CLOSED 2026-10-24: `emit_view`'s cluster phase is a plan pass now (`cluster_draw`/`cluster_draw_pass`) that runs right after the root-label resolution and before `setup_objects`, resolving each cluster's style words and their `gvrender_set_style` notices, fill/pen/gradient colors, striped segments and label record in `GD_clust` order (parent before child); the prim build only paints.  The label's pen and html table colors run through `emit_plain_label` into a scratch buffer in that phase, and `color::resolve`'s per-name dedupe keeps the real draw silent.  `-Knop1` needed the same split: `layout_ok` and `nop_init_graphs`' registration moved above `setup_objects`.  Pinned by svg_c's `cluster_draw_diagnostics_precede_objects` (6 sources x 2 engines x 2 formats) |
| DEV-027 | 2026-10-24 | The reference SIGSEGVs (rc -11, empty stdout/stderr) on an edge color whose first segment is empty: `digraph{a->b[color=";0.5:blue"]}`.  Graphviz crashes are out of scope by contract, so this is a CRASH_FOR_CRASH-class leg, not a byte gate; the port draws the segments and exits 0 | DRAW-DIAG WAVE discovery, controller |
| DEV-028 | 2026-10-24 | The arrow-name warning is a ROUTING-time diagnostic in C (splines.c:79 `arrow_clip`, neatogen/neatoinit.c:278 `user_spline`), so it precedes every render-time warning; the port raises it in the shared render setup.  The count matches (one per edge, and none when the layout routed no splines is a port over-report), but a graph with both an unknown arrow name and, say, an unsupported node style prints them in the opposite order: `digraph{n0[style=striped,color="red;0.5:green;0.3:blue"]; n0->n1[arrowhead=zzz]}` puts both Arrow lines first in C.  Moving it needs a warning call at every router site (dot/neato/osage/twopi/circo/patchwork) plus the nop exception, because the nop family routes render-side in this port; the corpus has no such combination | DRAW-DIAG WAVE discovery, controller  CLOSED 2026-10-24: the notice prints where C raises it - `dotsplines::arrow_flags_of`, the neato router's per-member clip (`member_arrow_flags`), osage's two installers, the nop router (`run_splines` per member, plus the plain build's clip for `-Tdot`/`-Tplain`) and `user_spline` (`layout/nop.rs`, only for a non-empty `pos`) - and the render walk and the `-Tplain` replay are quiet.  The count now follows the routed splines: patchwork and a failed nop route nothing and stay silent, circo/twopi no longer double-report, and nop2's failed `pos` shows both notices around the pos warning.  Pinned by svg_c's `arrow_name_notice_precedes_render_diagnostics` (3 sources x 9 engines x 2 formats) |
| DEV-008 | 2026-09-27 | M1 loop staffing is role-based, not session-inherited (the kit flags inheritance as a deviation): reviewers = opus, implementers = sonnet, critical/final reviews = fable; the controller authors RULEBOOK/design docs/inventory rows itself. Sampling seeds and reviewer samples are regenerated fresh each verification round (round 1 ≠ round 2 files) | Kit Step 1 consolidation, controller at feasibility gate (P18) |
| DEV-009 | 2026-09-28 | C's dot failure model is THREE-class, probe-proven: CONTINUE (agerrorf prints, layout finishes, output written, exit 1 via the recorded-error counter — ordering/edge-length sites), ABORT (agerrorf + graphviz_exit, zero stdout — mincross virtual_weight), INVARIANT-PANIC (agerrorf + assert(0) with asserts live in the ref build → SIGABRT — compound). Port mirror: diagnostics-sink record + finish + emit + exit max(rc, recorded-count); `Err(LayoutFailure)` only for ABORT + P24 boundaries; unreachable internal guards (install_in_rank family) stay invariant-translations with the annotated unreachable-path observable, never oracle-probed gates | Joint audit A (oracle-probed), kit Step 2 close, controller |
| DEV-010 | 2026-09-28 | kit prompts 03/04 gate: `.claude/settings.json` was absent from the repo; the kit forbids agent self-install. User explicitly delegated the install at the gate question (answer: 授权 Claude 代装) — kit template installed verbatim (cargo/git deny rules as-is, no adaptation; JSON validated). The denies bind fan-out loops AND the controller; wave gates and batch commits require a user dissolve or further authorization | User delegation at Step-4 kickoff, controller |
| DEV-011 | 2026-09-28 | Standing user authorization (2026-09-28, in-session): the CONTROLLER may (a) toggle the settings.json cargo deny rules at wave gates to run the referee (cargo build + golden byte-compare suites), restoring the denies immediately after the gate, and (b) run batch-boundary `git commit`s (the kit's orchestrator-commits-at-batch-boundaries act) despite the git commit deny. Loop agents (implementers/reviewers/fixers) remain bound — the in-loop no-compile contract (kit: drafts don't compile) and no-agent-commits rule are unchanged | User messages "授权你可无视…deny 规则…正常执行" + "授权 git commit", controller |
| DEV-012 | 2026-10-22 | nop-family `xlabel` placement and cluster drawing were unported.  CLOSED 2026-10-23 except one residue.  `addXLabels`' node/edge xlabel legs now feed the solver on both nop pipelines (XLABEL WAVE), and the nop `-Tsvg` emit walk now carries `emit_clusters` with the cluster label placed and attached (CLUSTER WAVE: `common::cluster`, `do_graph_label(subg)`, `place_graph_label`, `addClusterObj`, the `lp` arms, `compute_bb`'s SET-root-label fold).  The exterior labels (`headlabel`/`taillabel`) now place too (PORT-LABEL WAVE: `makePortLabels`/`place_portlabel`, the `addXLabels` head/tail legs, `head_lp`/`tail_lp`, `translateE`/`scaleEdge`, the attach rows).  The cluster `style=radial|striped|rounded` fills draw as well (CLUSTER-STYLE WAVE), and the gradient fill that was DEV-012's last residue draws too (GRADIENT WAVE) - DEV-012 is closed.  No corpus file carries an `xlabel` or a registered cluster | Post-M3 residual wave, controller |

| DEV-013 | 2026-10-23 | Emit-time draw diagnostics print only on the `-Tsvg` path.  `-Tdot`/`-Tgv`/`-Tcanon`/`-Tplain` write from the model without running the emit walk, so the unknown-color notice, `parseSegs`' two messages and the `in cluster` continuation never appear there - and a malformed fill color list (`"red;x:blue"`) exits 0 instead of C's 1.  Probed on nodes (`setFill`) as well as clusters, so the gap predates the cluster-style wave; output bytes are unaffected | CLUSTER-STYLE WAVE discovery, controller  CLOSED 2026-10-24 (DRAW-DIAG WAVE): every writer now runs the emit walk (`Job::render`'s `emit_walk`) and drops the display list, so the notice/`parseSegs`/continuation bytes and the exit bit match on `-Tdot`/`-Tgv`/`-Tcanon`/`-Tplain` too; the setup follows the breadth-first walk, `invis` nodes skip the color work, the background and root-label resolutions precede the objects, `color::resolve` models the per-device `knowncolors` table, and the edge `multicolor` arm (parseSegs + the segmented draw) is ported.  the cluster ordering residue (DEV-026) closed 2026-10-24 | CLUSTER-STYLE WAVE discovery, controller |

- 2026-10-23 **GRADIENT WAVE** - the port-wide gradient fill kind lands.  C's
  `setFill` (`findStopColor` -> `gvrender_set_fillcolor` +
  `gvrender_set_gradient_vals`) is ported at every fill site - node shapes
  (shapes.c:2982-3000, `point` excepted as in C), record bodies (:3889-3905),
  cluster boxes (emit.c:3855-3866), the canvas background box (emit.c:1497-1519)
  and HTML table/cell backgrounds (htmltable.c:348-370) - and the svg core's
  writer reproduces `svg_gradstyle`/`svg_rgradstyle`/`svg_print_stop`/
  `svg_grstyle`/`get_gradient_points` byte for byte: the gradient line from the
  shape's own point array (a two-point array is the ellipse centre/corner pair),
  the `%.03f` stops with the two ends collapsing to `0`/`1`, the
  `gradient_frac > 0` shift, the radial focus at whole percent, the
  `transparent -> black` stop color and the `l_<n>`/`r_<n>` id counters, which
  are C's file-scope statics (a second graph in the same process continues the
  numbering).  `emit_html_label`'s `allocObj` pushes an `obj_state_t` that
  inherits the object but not its `id`, so html-label defs carry the bare
  `l_0`; the writer keeps that id stack (`PushObjId`/`PopObjId` markers).
  `render::viewport_override`'s sibling `color::resolve` grew C's
  truncate-resolve-restore rule (gvrender.c:450-465): a color list resolves its
  first element but the stored `COLOR_STRING` is the whole list in the user's
  spelling, which is what the renderer prints (this also fixes the same
  pre-existing divergence for pen colors).  Three loud refusals removed (node
  gradient fill, cluster gradient fill, HTML label gradient background) and
  the `html_tree_uses_gradient` predicate deleted.  Verified: 489 probe legs
  (57 node-shape/list/angle/scheme/page-transform files + 11 cluster + 7 canvas
  + 16 HTML + 4 id-numbering/multi-graph, each on dot/nop1/nop2 where the nop
  engine can place it, plus the other four formats on a sample), 0 differences
  outside the pre-existing DEV-014/DEV-015/DEV-016 findings.  Corpus nop sweep
  unchanged at 998/1 000 (2 DEV-004), 8-engine sweep unchanged at 3 987/4 000 +
  5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins: `nop_gradient_fills_draw` (54 legs)
  and svg_c's `edge_html_gradient_draws` (replacing
  `edge_html_gradient_fails_loudly`).

- 2026-10-23 **FILL-RESIDUE WAVE** - the two fill defects the gradient probes
  turned up are fixed.  `peripheries=0` nodes now draw C's outline: `poly_init`
  writes the penwidth-expanded ring at `sides * peripheries` (`0` when there is
  no periphery, i.e. over the base pair, shapes.c:287-291) instead of
  appending it, so `poly_gencode`'s "no boundary but filled" rule
  (shapes.c:3012-3015) draws a shape half a penwidth *larger*.  Edge
  arrowheads now fill with `e.colors.fill` - C's `fillcolor` defaulting to the
  pen (emit.c:2412-2416) - rather than the pen unconditionally; the
  parallel-Bézier path was already right.  Verified: 422 probe legs
  (peripheries 0-3 x 18 shapes x 4 penwidths, 13 arrow types x 2 ends x 5
  fill/pen spellings, self-loops and the parallel-color case), 0 differences;
  the cylinder's multi-periphery bisector walk was rewritten to C's full
  contract in the same wave (DEV-017, shapes.c:2291-2338), which took the
  matrix from 8 failures to 0.  Corpus nop sweep
  unchanged at 998/1 000 (2 DEV-004), 8-engine sweep unchanged at 3 987/4 000 +
  5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `nop_zero_periphery_and_arrow_fill` (133 legs).

- 2026-10-23 **MAP-DATA WAVE** - the SVG map data and the object identity
  the core prints with it.  The root label's record text now feeds
  `initObjMapData`'s default tooltip (`<TABLE>` for a table body,
  htmltable.c:1937-1940) and the root anchor wraps the canvas box AND that
  label before closing ahead of the clusters (emit.c:3652-3665) - a
  `CloseGraphAnchor` marker in the emit prefix, not the old "close after the
  second prim" heuristic.  `preprocessTooltip` (emit.c:299-317: charset
  conversion then `interpretCRNL`) runs on every explicit tooltip attribute
  (graph, node, all four edge slots, cluster), so entities decode, `\n`/`\l`
  become newlines and other dyads lose their backslash before the object
  substitution.  Registered clusters get the anchor they never had
  (emit.c:3799-3803, :3923-3932) with the `agget` inheritance chain, so a
  root `URL` reaches every cluster and a nested cluster its nearest
  ancestor.  `getObjId`'s root `id` prefix (input.c:787-788,
  emit.c:219-247) and `svg_print_id_class`'s `class` tail
  (gvrender_core_svg.c:98-114) now spell every group.  A node's `xlabel`
  moved outside the shape's anchor (emit.c:1829-1830), and the edge/xlabel
  HTML records finally set `lp.text`, which the tooltip fallback needs.
  Verified: 324 graph-label x map-attribute x cluster legs, 110 node/edge
  map legs and 50 HTML-label-text/tooltip legs, 0 differences; the node
  xlabel and cluster anchors were found by those matrices and fixed in the
  same wave.  Corpus nop sweep unchanged at 998/1 000 (2 DEV-004),
  8-engine sweep unchanged at 3 987/4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004
  + 0.  Pins: `nop_map_data_and_anchors_draw` (70 legs).

- 2026-10-24 **ENTITY-DECODE WAVE** - HTML attribute values now pass through
  expat's reference substitution.  `htmllex.c:1048-1091` hands each tag to
  `XML_Parse`, so the five predefined XML names and numeric character
  references are decoded BEFORE the element callbacks (`hreffn`, `tooltipfn`,
  `targetfn`, `idfn`, `titlefn`) see them: `HREF="a&amp;b"` reaches the anchor
  as `a&b` and prints `xlink:href="a&amp;b"`, where the port printed
  `a&amp;amp;b`; `TOOLTIP="&#233;"` prints `é`, `TOOLTIP="&#38;b"` prints
  `&amp;b`.  The pass is left-to-right and single (`&#x26;#38;` becomes the
  literal `&#38;`), the value scan already folded literal newlines/tabs to
  spaces before it, a character reference yields its UTF-8 bytes whatever the
  graph charset (`charset=latin1` decodes the reference while a literal byte
  goes through `latin1ToUTF8` first), and an undefined name stays a parse
  error (both binaries exit 1 with the same `undefined entity` text).
  Verified: 34 attribute legs (table/TD/inline-element HREF/TOOLTIP/TITLE/ID/
  TARGET over `&amp;`, `&#38;`, `&#x26;`, `&quot;`, `&lt;`, `&apos;`,
  `&#233;`, `&#xe9;`, raw UTF-8, the double-escape and the latin1 pair), 0
  differences.  The same probes exposed DEV-023 (the label/xlabel html
  diagnostics on malformed input), which stays open with the probe set
  e1/e5/e9/e10/h1-h6/t5.  Corpus nop sweep unchanged at 998/1 000 (2 DEV-004),
  8-engine sweep unchanged at 3 987/4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004
  + 0.  Pins: `html_map_attributes_decode_entities` (68 legs).
- 2026-10-24 **INIT-DIAG WAVE** - the html label/xlabel diagnostics now
  raise where C raises them.  `layout/nop.rs` runs C's `neato_init_edge`
  label slice (`common_init_edge_records`, all four records) in `agfstout`
  order between the node loop and the port warnings, i.e. before `init_nop`'s
  position check; `nodeinit`'s xlabel build is loud (`!silent()`, so the
  `SilentGuard` rebuilds stay muted) and records its error level; `dotinit`
  records the level after the xlabel instead of between the two `make_label`
  calls; `make_node_xlabel` appends the `in label of node ...` continuation
  through a new per-call `HtmlDiag::mark`/`since` pair (the sticky flags could
  not tell a second parse from the first); and both render legs
  (`from_graph_post_nop`, `from_graph_post_dot`) re-parse silently.  A node
  label error no longer prints twice, an edge label's diagnostic precedes the
  `has no position` pair, and a failing node xlabel exits 1 with its
  continuation.  A fatal parse also stops before the size walk
  (htmltable.c:1886-1890), so the label keeps `dimen` zero and the xlabel
  placer never sets it - C draws nothing where the port used to draw the raw
  source text; `make_html_or_plain_label`'s fatal arm now does the same.
  Verified: 45 probe legs (node label, bogus entity, edge
  label/xlabel/head/tail, positioned and unpositioned, table and text
  xlabels, x dot/nop1/nop2), 0 differences.  Corpus nop sweep unchanged at
  998/1 000 (2 DEV-004), 8-engine sweep unchanged at 3 987/4 000 +
  5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `html_diagnostics_are_raised_at_init` (html_diag_c, 42 legs).
- 2026-10-24 **PORT-WARN WAVE** - the neato and fdp legs now raise
  `common_init_edge`'s `chkPort`/`portfn` warnings (utils.c:556/:564), the
  last engine-blind gap in the port diagnostic family.  Both init paths
  replay the shared `collect_unrecognized_ports` walk right after their
  label records (neato after `RouterTables::build`, fdp after its
  `init_edge` loop), so `a:foo->b` prints `Warning: node a, port foo
  unrecognized` once, in `agfstout` order, on every engine.  Verified: 45
  probe legs (bad tail port, both ends, compass suffix, repeated edges, the
  `headport` attribute, undirected edges, record fields and recognized
  ports as silent controls, x neato/fdp/nop1/nop2/dot), 0 differences.
  Corpus nop sweep unchanged at 998/1 000 (2 DEV-004), 8-engine sweep
  unchanged at 3 987/4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `chk_port_warnings_match_the_reference` (neato_c, 45 legs).
- 2026-10-24 **BANNER WAVE** - `-V`/`--version`/`-v` print C's parenthesized
  build stamp (input.c:240/:267): `BUILD_DATE` moved to `lib.rs` so the
  banner and the SVG header share one constant, and the banner prints
  `dot - graphviz version 16.1.0 (20260904.0139)` byte-for-byte.  The rest of
  C's `-v` tracing stays out (wall-clock stamps make it
  reference-nondeterministic, DEV-025).  Corpus sweeps unchanged.

- 2026-10-24 **DRAW-DIAG WAVE** - the emit walk's diagnostics now reach every
  writer, and the edge multicolor draw lands.  `gvRenderJobs` always runs
  `emit_graph`/`emit_page` (emit.c:3717/:3620); the device callbacks only
  choose the bytes, so the port's `Job::render` now runs the display-list
  build (`emit_walk`) for `-Tdot`/`-Tgv`/`-Tcanon`/`-Tplain` too and drops
  the list, keeping stderr and the exit code.  The setup order follows
  `emit_graph`'s breadth-first walk (node, then each out-edge's head node and
  the edge, emit.c:3555-3562), an `invis` node no longer resolves its colors
  (emit.c:1816-1821), the background fill/pen resolves before every object and
  the root label's fontcolor before `emit_view`, and `color::resolve` models
  the device `knowncolors` table (SVG has one, the other devices do not), which
  is observable under a colorscheme that cannot resolve `transparent`.
  The cluster phase is hoisted the same way: `cluster_draw`/`cluster_draw_pass`
  resolve every cluster's style words, colors, striped segments and label record
  in `GD_clust` order (parent before child) before `setup_objects`, and the
  label's pen and html table colors run through the painter into a scratch
  buffer there, so a cluster's notices precede every object's on `-Kdot` and
  `-Knop1` alike.  The arrow-name notice moved to the routing sites
  (DEV-028): C raises it from `arrow_flags` inside `arrow_clip`
  (splines.c:79) and `user_spline` (neatoinit.c:278), so the dot, neato,
  osage, twopi and nop routers print it and the render walk is quiet.
  The style list now goes through `gvrender_set_style`
  (gvrender.c:483-516): `checkStyle` (shapes.c:422-523) strips the
  shape-specific words first (rounded/diagonals/radial always, striped on a
  box, wedged on an ellipse) and every remaining spelling the renderer does
  not know warns `gvrender_set_style: unsupported style X - ignoring`
  and is ignored, and no style painter is refused any more — the striped
  box, the wedged ellipse and the tapered edge all draw.  The
  striped box is drawn: `stripedBox` (emit.c:595-641) runs for the first
  periphery with `rotate=1` (shapes.c:3029-3036) and the outline follows
  unfilled, sharing the cluster painter with the node geometry.  The
  wedged ellipse is drawn too: `ellipse.rs` carries C's Maisonobe cubic
  approximation (`genEllipticPath`, ellipse.c:190-283 — the doubling `n`
  search, the `estimateError` coefficient tables split at `b/a = 1/4`, the
  degenerate `lineTo` to the centre), `wedged_ellipse` walks `parseSegs`'
  segments like `wedgedEllipse` (emit.c:549-590) at THIN_LINE with a plain
  fill per wedge, and `poly_gencode` then clears `filled` for good
  (shapes.c:3031), so the outline follows unfilled on every periphery.
  A `point` keeps its own painter (point_gencode, shapes.c:3232-3318): it
  fills with the raw list and never wedges.  The tapered edge is drawn by
  `common/taper.rs`, a verbatim `taper.c`: 20 samples per cubic
  (`pathtolines`), the `dir`-selected half-width profile
  (`for`/`rev`/`both`/`none`, default forward on a directed graph),
  miter joins capped at 10x the half-width with the bevel fallback, then the
  two offsets closed into one filled polygon in the edge's pen colour with a
  transparent outline (emit.c:2420-2441).  Only the first Bézier tapers and
  only its arrows follow; `tapered` outranks the parallel-colour draw but
  not a successful `multicolor`.  The striped/wedged fill arm
  also skips the color resolution (C passes the raw list to the painter)
  and forces `filled = 1`, which is what the `peripheries == 0` rule and
  the transparent pen key off; that arm never calls
  `gvrender_set_fillcolor`, so the object keeps the job's current fill —
  the canvas colour `emit_background` left behind (emit.c:1522), which is
  why `style=wedged` without a ':' fills white (or the `bgcolor`).  The edge `multicolor` arm (emit.c:1973-2050) is ported: a color with both
  `;` and `:` goes through `parseSegs`, a bad fraction is the ERROR class with
  the `in edge` continuation, and a good list draws one pen color per
  arc-length fraction (`Bezier`/`splitBSpline`, utils.c:175, emit.c:1917) with
  the arrows in the first/last color; a failed list keeps the raw `:` count for
  the parallel fallback.  Verified: the 130-leg pin (26 sources x 5 formats), the 24-leg cluster-phase ordering pin (6 sources x 2 engines x 2 formats), the 54-leg arrow-phase pin (3 sources x 9 engines x 2 formats), the earlier 40-leg
  diagnostic matrix, and the multicolor variants (3-4 colors, multi-cubic
  splines, `dir=both`, undirected, unknown segment names), plus a 1 200-leg randomized color/style probe whose only remaining class is DEV-028 (arrow-warning phase).  The wedged ellipse was probed on 16 sources x 5 formats (2-4 wedges, explicit fractions, `peripheries=0`, a doublecircle, the malformed and overfull lists with their `in node` continuations, a non-ellipse, a point, a wide `b/a < 1/4` ellipse, `bgcolor` inheritance, `transparent` background, a colorscheme list) and matches byte for byte.  8-engine sweep unchanged at
  4985/5000 + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0 (all ten engines).  Pins: svg_c's `draw_diagnostics_reach_every_writer` (130 legs), `cluster_draw_diagnostics_precede_objects` (24 legs), `arrow_name_notice_precedes_render_diagnostics` (54 legs), `wedged_ellipse_draws` (10 sources x 3 formats) and `tapered_edge_draws` (8 sources x 2 engines x 2 formats).

**2026-10-25 REF_NONDET (wedged fill on a gradient background).**  A
`style=wedged` node whose `fillcolor` has no ':' never sets a fill of its
own, so it inherits the job's — which after `emit_background` is
`obj->fillcolor.u.string`, a bare pointer (`gvrender_resolve_color`,
gvrender.c:193).  With a plain `bgcolor` that points at the attribute
string and the wedge outline prints it; with a *gradient* `bgcolor`
`emit_background` frees `clrs[0]` right after storing it
(emit.c:1506-1518), so the reference reads freed memory: the pinned static
build prints `fill="a"` where the value was `red`, and that byte comes
from the allocator, not from the input.  The port prints the colour the
pointer held before the free (`red`); the leg is named here rather than
folded into the sweep.  Not emulated (a defect, not a behaviour).

Amendments to this file are made by the controller between batches, with the
ruling ID of the deciding conversation.

- 2026-10-25 **IMAGE WAVE** - the user-shape size parsers and the svg image
  draw land, and `bind_shape`'s shapefile rewrite closes the last
  `shape=custom` refusal.  `common/usershape.rs` is
  `gvusershape.c`'s size half: the `imagetype` sniff's two
  refinements (`<?xml` → `svg` after the declaration's `>`, `RIFF` →
  `webp` when the form type at offset 8 is `WEBP`) and one
  parser per type - `png_size` (IHDR at 16), `gif_size` (the screen
  descriptor), `bmp_size` (C's `msw << 16 | lsw` pair), `jpeg_size`
  (the marker walk to `0xc0`/`0xc2`, `Parsing of "…" failed` at
  EOF), `webp_size`, `ico_size`, `svg_size` (`find_attribute`'s
  `[a-z][a-zA-Z]*="…"` scan, the unit table, `viewBox` as the per-line
  fallback), `ps_size` (`%%BoundingBox:`, dpi 72) and `pdf_size`
  (`/MediaBox`, digits-and-dot tokens only).  `gvusershape_size` turns the
  record into points with `(int)(w * 72 / dpi)`, dpi = the record's own
  (PS) else the graph's `dpi`/`resolution` when >= 1 else
  `DEFAULT_DPI` 96, and `poly_init` now adds the 2pt pad and
  starts `bb` at `max(dimen, imagesize)` (shapes.c:2021-2049) in
  both poly_init copies.  The draw side is `gvrender_usershape`
  (gvrender.c:670-799) at the JOB dpi - the svg device's 72 unless the
  graph overrides it, so a 32px image lays out at 24pt and draws at 32px -
  with `imagescale`'s four fits, `imagepos`'s nine
  placements, and C's final LL/UR swap (the bottom/right arms invert the
  box).  `core_loadimage_svg`'s bytes go through `gvprintf("%g")`
  (not `gvprintdouble`'s trimmed two decimals), and the rotated branch
  swaps width/height and adds the `rotate(...)` transform.
  `gvloadimage`'s plugin table decides what draws: `png/gif/jpeg/svg`
  on `svg`, `png/gif/jpeg/ps/eps/svg` on `dot` (which is
  also the plain writer's target - it is the dot renderer plugin), and
  every other pair prints `No loadimage plugin for "<type>:<lang>"`
  once per draw.  `job->loadimage.engine` is sticky: only a hit installs an
  engine, so a miss keeps the previous image's engine and still draws
  through it (a gif followed by a bmp prints the `No loadimage plugin`
  warning and then the bmp's `<image>` from the svg engine), which the
  port models with a per-render thread-local reset at the top of both
  `from_graph_post_*` entries.  SVG does not do pages, so each graph
  is a fresh job and a fresh engine.  `bind_shape`'s name rewrite
  (shapes.c:3975-3979) is ported as
  `common::shape::effective_shape_name`: a `safefile`-resolvable
  `shapefile` binds `custom` for every name but `epsf`,
  so `shape=box, shapefile=x` is a box with the image on top,
  `shape=record` loses its record label (shapeOf reads the BOUND
  shape), and an unknown name keeps `usershape = false`
  (shapes.c:3958-3966) so its `image` attribute still draws.  The
  svg writer's clip LL now uses C's spelling
  (`focus + pageSize * (0 - 1/2)`) and the translation x its
  folded form (`canvas/zoom - clip.LL.x`), which is exact for
  finite/inf operands and reproduces the reference's `nan` (not
  `-nan`) on `viewport="nan,nan"`.  Verified: 333 probe
  legs (every format x 5 writers, the scale/pos matrices, dpi 36-150,
  rotate, imagepath, clusters, anchors, all eight placed engines plus
  nop/nop1/nop2, and the missing/empty/non-image/short/broken files)
  byte-identical in stdout+stderr+rc except the three pre-existing `epsf`
  P24 legs; the pin's 31 sources x 5 engine/format legs.  Corpus
  ten-engine sweep unchanged at 4985/5000 + 5 CRASH_FOR_CRASH + 10
  DEV-004 + 0.  Pins: `image_nodes_draw_and_size`.

- 2026-10-25 **EPSF WAVE** - `shape=epsf` is the last `ShapeBind::Unported`
  and now lands whole: sizing, the raw PostScript line, the inside test,
  and the obstacle arm, on all eight placed engines plus nop.  The file
  half is `common/epsf.rs` (`psusershape.c`): `EPSF_contents` is a
  process-global cache keyed by the `safefile` result, so the first
  successful parse assigns the macro id (`N_EPSF_files++`) and every later
  node with that name reuses it (a failure is not cached, so it warns
  again).  `user_init` scans with C's `sscanf(line, "%%%%BoundingBox: %d %d
  %d %d")` - the literal's four percents are two scanf escapes, so the line
  must START with exactly `%%BoundingBox:` (a single `%` gives `BoundingBox
  not found`), the scan stops at the first line where the box and the
  `must_inline` marker (`line[0] != '%'` and a `read` substring) are both
  found, and the three failure texts are `couldn't open epsf file %s`,
  `BoundingBox not found in epsf file %s`, `couldn't read from epsf file
  %s`.  `epsf_init` (psusershape.c:100-120) sizes the node with `PS2INCH`
  (w/72, h/72) and stores `desc->offset = (-x - dx/2, -y - dy/2)` + the
  macro id; a failure leaves the `width`/`height` attributes in place, which
  is why a failed epsf still has the 0.75x0.5 constructor box (and why
  `-Ksfdp` on a failed epsf prints the tiny page - `initfn` never runs).
  `safefile` now returns NULL for an absent/empty name BEFORE the
  SERVER_NAME check (utils.c:268-269), which is what makes `shape=epsf`
  with no `shapefile` warn `shapefile not set or not found for epsf node
  %s` instead of trying to open the empty path.  The draw half is
  `epsf_gencode` (shapes.c:4003-4033): `fprintf(job->output_file, "%.5g
  %.5g translate newpath user_shape_%d\n", ...)` bypasses the renderer, so
  the bytes are format-independent and, on the devices whose graph text
  lands at `end_job`, they are the file's FIRST line (`-Tdot`/`-Tcanon`/
  `-Tplain`/`-Tgv`) and precede the body in `-Tsvg`.  The port models it as
  `Prim::Raw` in the display list, with `RichResult::raw_lines` walking
  through groups/anchors and `gvc::write_raw` draining the lines before the
  writer's body; a NULL desc returns before the line AND the label.  The
  inside test is `epsf_inside` (shapes.c:3992-4001), the `ND_lw`/`ND_rw`/
  `ND_ht` box with no polygon, wired through `EndShape::Epsf` in the dot
  router, sameport, neato, twopi and osage, and through `port_of` in the
  rich walk (`poly_port` with the epsf inside test, `IS_BOX` false).
  `makeObstacle`'s SH_EPSF arm (neatosplines.c:458-482) is transcribed
  literally, including C's `-ND_ht` (full height, not `ht/2`) in the
  `doAdd` branch.  `bind_shape`'s shapefile rewrite now also reaches
  patchwork/twopi/osage through `effective_shape_name`; patchwork's forced
  `shape=box` therefore binds `custom` for a resolvable shapefile and
  prints the usershape probe's warnings (`No or improper shapefile=...`).
  `-Tplain`'s Epsf arm reads the same cache for the node's width/height
  instead of failing.  Diagnostics: sfdp's `remove_overlap` stub now calls
  `Diagnostics::flush_stderr` before printing its own error, because C
  raises the epsf warning during `init_node_edge` (before the solver) and
  the port's channel is deferred to the CLI drain - without the flush the
  `-Ksfdp` failed-epsf legs inverted the two lines.  Verified: a 360-leg
  probe (15 sources x svg/dot/plain/canon/gv x {plain, -Knop1} + 7 placed
  engines x svg/plain) byte-identical in stdout+stderr+rc; the corpus
  ten-engine sweep unchanged at 4985/5000 + 5 CRASH_FOR_CRASH + 10 DEV-004
  + 0.  Pins: `epsf_shapes_size_and_draw` (replacing
  `unported_shape_fails_loudly`).

- 2026-10-25 **ORTHO / cAdjust WAVE** - the eight `overlap=ortho*`/
  `portho*` modes are the last W5c solver except vpsc, and now land whole
  in `layout/neato/constraint.rs` (`constraint.c`).  `cAdjust` builds an
  integer point box per node (`SCALE` = 10, `round`/`points`/`d2i`), then
  solves ONE axis at a time: the ortho family (`mkConstraintG`) gets one
  cg node per distinct coordinate, chained with `minlen = SCALE`, and every
  visible overlapping pair raises that edge's `minlen`; the portho family
  (`mkNConstraintG`) gets one cg node per item and an edge per intersecting
  pair, weighted 100 when the original graph has that edge (`agfindedge`,
  direction-sensitive in a digraph and symmetric in an undirected one).
  The solve is the dot network simplex itself - `rank(cg, 2, INT_MAX)` =
  `ns::rank2(.., balance 2, maxiter INT_MAX, searchsize -1)` - and the
  result is written back as `ND_pos = PS2INCH(pt) / SCALE` (C spells it as
  two divisions, not one by 720).  The eight switch arms map mode ->
  ordered (axis, intersectfn, ortho) pairs; `ret` is hard-set 0, so
  `didAdjust` stays 0 for a pure ortho move: the root label is NOT unset
  and `freeEdgeInfo` does NOT throw the user splines away (`render/plain`
  now copies the solved positions back unconditionally instead of keying
  the copy on `moved`).  The sort that decides the item order is libcdt's
  `Dtobag`: a splay tree keyed on the coordinate PLUS the bag duplicate
  chain, so the order of EQUAL keys is part of the contract (probed:
  `-685,846,1370,0,685,0,2054,0,0,0,-423,-1370` flattens as
  `11 0 10 5 9 8 7 3 4 1 2 6`, neither insertion nor reverse-insertion
  order).  The port transcribes `dttree.c`'s insert (rotations, the
  duplicate link list, `dtflatten`/`dtlink`) verbatim; two unit tests pin
  the probed orders - an "approximate" ordering left four twopi legs
  divergent.  `makeInfo` (adjust.c:142-143) reads `ND_pos` AFTER
  `normalize`/`simpleScale`, so `make_info` now takes the position slice
  instead of the row's pre-normalize copy (the Voronoi path silently lost
  the rotation/scaling before).  The emit-side `-Tsvg` path no longer
  refuses an adjusting attribute: `rich::adjust_nop_positions` rebuilds the
  same `AdjustNode` rows from the `NodeRt` records and runs the shared
  solver in init_nop's slot (before `compute_bb`).  Because the generic
  emit walk is also the diagnostics-only pass for -Tplain/-Tdot/-Tgv (they
  build their own model, which adjusts and reports) it stays quiet there;
  only `-Tsvg` and `-Tcanon` (no model build of its own) report from the
  walk.  Verified: an 11360-leg probe (71 overlap sources x {nop1, nop2} x
  {svg, plain, dot, canon} x the 14 overlap spellings + six
  normalize/scale/sep combinations) byte-identical in stdout+stderr+rc;
  the corpus ten-engine sweep unchanged at 4985/5000 + 5 CRASH_FOR_CRASH +
  10 DEV-004 + 0.  Pins: `overlap_ortho_modes_match_the_reference`,
  `nop_svg_applies_the_adjustment` (replacing
  `nop_svg_refuses_the_adjustment`),
  `scale_and_viewport_fitting_follows_the_reference` (replacing the
   boundary pin), and `pin9_boundaries_canon`'s ortho arm now asserts byte
   equality (its vpsc arm still expected the W5c abort there; the VPSC wave
   below flipped it).

- 2026-10-25 **VPSC WAVE** - `overlap=vpsc` (`vpscAdjust`, adjust.c:637-692)
  now runs the block solver in `layout/neato/vpsc.rs`, a transcription of
  `lib/vpsc` (generate-constraints / block / blocks / solve_VPSC) driven the
  way `removeoverlaps` (quad_prog_vpsc.c:564-579) drives it: one x pass with
  the neighbour-list heuristic (`transitiveClosure = true`), then a y pass
  with the plain first-above/first-below links, over a `float` view of
  `ND_pos` (both casts are part of the result) and `opt.gap = 2*PS2INCH(sep)`
  (or twice `DFLT_MARGIN`).  `IncVPSC::solve` alternates `satisfy` (merge
  across the most violated inactive constraint, splitting first when it is
  internal) with `splitBlocks` (split on the most negative Lagrange
  multiplier) until `|dCost| <= 0.0001`; `Block::merge`'s tie-break is the
  `vars.size() < b->vars.size()` comparison and `Block::split` re-populates
  the two halves from the active-constraint tree, so both are transcribed
  with their traversal orders intact.

  Three things the first draft got wrong and the probes caught:
  (a) the blocks must be built AFTER the constraint generator has set every
  desired position - C's `newIncVPSC` runs at the end of
  `generateNonoverlapConstraints`, so `Block::Block` seeds `posn` from the
  real coordinate; building them in `Vpsc::new` from `newVariable`'s
  placeholder 1.0 left every block at 1.0 and silently disabled `cost` and
  `splitBlocks` (the initial blocks were also missing from the set-order
  vector, so the solver ran `satisfy` only).  (b) both passes share the
  variables: C reuses one `CMajEnvVPSC`, and the previous pass's overlap
  constraints are deleted first (`deleteConstraint` does not unlink them
  from `Variable::in/out`, so C leaves dangling pointers there - the port
  models the intended removal by starting each pass with empty lists).
  (c) `vpscAdjust` and `cAdjust`'s `initItem` both read the row's
  pre-adjust position instead of the live `positions` slice, so any
  `normalize`/`scale` before the solve was lost: the ortho family had the
  same bug and it was only visible once a graph whose `normalize` rotates a
  near-tie was probed (`-Goverlap=ortho -Gnormalize=true` on a five-node
  chain diverged in both solvers before the fix).  `init_item` now takes
  the position explicitly.

  **REF_NONDET ruling.**  The scanline's `NodeSet` is ordered by
  `CmpNodePos`, which falls back to `u < v` on the `Node*` - and
  `genXConstraints` frees its `Node`s while `genYConstraints` reuses those
  chunks, so two nodes with EXACTLY equal scan positions can come out in
  either order.  Minimal reproducer (`cross-validate/ref_nondet_vpsc.sh`):
  two boxes, `n2 [pos="-0.203,0.361!"]` and `n11 [pos="-1.215,0.361!"]` —
  same y, so the y scanline ties, and `-Knop1 -Tplain -Goverlap=vpsc` gives
  n2 above n11 by default and below it when `GLIBC_TUNABLES` is set AT ALL
  (even `tcache_count=7`); the port follows the tunable-set column.
  `s15graph14`/`s15digraph14` are the same pair inside 15 nodes.  Flipping
  the port's tie-break to descending index fixes those two graphs and
  breaks `s20graph14`/`s20digraph14` instead.  The 24 affected legs of the
  2272-leg probe are therefore named REF_NONDET and subtracted, exactly
  like the fdp address-order legs (§9, 2026-10-22); chunk-level glibc
  emulation is still not pursued.  `std::set<Block*>` order was checked and
  IS creation order for these graphs, so it needs no shadow.

  Verified: the 2272-leg vpsc probe (71 sources x {nop1, nop2} x
  {svg, plain, dot, canon} x four sep/esep forms) = 2248 byte-identical +
  24 named REF_NONDET; 1920 legs over 60 random graphs (2-60 nodes, random
  sizes, `fixedsize`) = 0; 80 cluster/normalize legs = 77 + 3 REF_NONDET
  (one adjacent pair with equal normalized y); 1674 ortho/vpsc x
  normalize/scale legs = 0; the 11360-leg ortho probe still 0; `cargo test`
  and `-- --ignored` green; clippy clean; the corpus ten-engine sweep
  unchanged at 4985/5000 + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0.  Pins:
  `overlap_vpsc_matches_the_reference` (one five-node graph x nop1/nop2 x
  four devices x five sep forms) and `pin9_boundaries_canon`'s vpsc arm,
  now byte equality.
- 2026-10-25 **FILLER WAVE** - `realFillRanks` (mincross.c:967-1002), the
  last loud refusal on the dot path.  With `newrank=true` the ranks come
  from the dot2 constraint graph, so a cluster can own ranks it has neither
  a node nor an edge on; `fillRanks` (called from `init_mincross` when
  `GD_flags & NEW_RANK`) walks every cluster, marks the ranks its members
  and member edges cover, and for each hole creates a REAL model node in
  the root's `_new_rank` subgraph: `ND_rank = i`, `ND_lw = ND_rw = 0.5`,
  `ND_ht = 1`, `ND_UF_size = 1`, `agsubnode(cluster, n, 1)`.  The fillers
  take part in class2/decompose/expand_cluster/position like any cluster
  member and `removeFill` (dotinit.c:258-274) drops them after
  `dot_position`, before sameports/splines/emit.

  Four shapes the probes caught:
  (a) C's `agsubnode` recurses through `agparent` (node.c:254-272), so the
  filler is installed in EVERY ancestor dict, not just the cluster's.  The
  first draft installed it in the cluster only; a nested cluster's filler
  then never got `ND_clust` at the root level, so `build_ranks(root)`
  installed it directly in the root rank array and `merge_ranks` inserted
  it again - a duplicate row entry, caught by `transpose_step`'s
  `assert(ND_order(v) < ND_order(w))` (mincross.c:645).  The port now uses
  `add_node`'s ancestor walk, which is exactly `agsubnode`.
  (b) `removeFill` must also drop the records: the fillers are the node
  table's tail (nothing else creates model nodes during dot layout), so the
  table truncates back to `n_real_nodes`.  Without it the renderers'
  `iter_nodes` walk still printed them.  `DotState::node` keeps the arena
  slots - virtual nodes were allocated after the fillers - and nothing reads
  a dead filler's record.
  (c) the `n_real_nodes` bound in `members_of`'s index, `agcontains`
  (mincross and conc) and `agnameof_node` had to become the node table's
  length: an `agfstnode` walk between fillRanks and removeFill sees the
  fillers.  `attach_phase_attrs` likewise walks the table.
  (d) `removeFill`'s `agdelsubg` removes a ROOT subgraph, so every later
  root child's `GraphInfo::path` shifts down one: the paths are rebased and
  the removed subtree's records marked dead (postproc/dotsplines walk
  `children` by GraphIx, not by path).

  **The pathplan `prerror` channel.**  The filler's extra cluster width made
  a new class of routing failures reachable: `Ptriangulate` cannot ear-clip
  the constraint polygon, and C prints
  `lib/pathplan/shortest.c:333: triangulation failed` and
  `:203: cannot find triangle path` (shortest.c:26-27's `prerror`) before
  falling back to a straight line.  Those four reachable sites (182, 193,
  203, 333) now record on a new `DiagLevel::Raw`, which prints the text
  verbatim, rides the same ordered channel as the `agerr` records (C prints
  at raise time) and never folds into `agmaxerr`.  The realloc `prerror`s
  (95/100/110/352/441) stay unported: `Vec` cannot fail.

  **phase=2/3.**  With fillers alive the reference segfaults in
  `attach_attrs_and_arrows` (output.c:314, `ND_shape(n)` is NULL for a
  filler - `common_init_node` never ran): out of contract.  The port emits a
  valid page there (the filler prints as `%_new_rank_<n>`); no oracle
  exists.

  **Named boundary.**  A user who spells a subgraph `_new_rank` gets it
  reused by `agsubg(..., 1)`; C's `removeFill` then deletes that subgraph's
  user nodes as collateral.  At the time of this wave the model had no
  deleted-node representation (the renderers walked the node table), so the
  port refused loudly (`UnimplementedFeature`, dotinit.c:263-271) instead of
  publishing an extra node.  A `_new_rank` that realFillRanks created holds
  only fillers and is handled exactly.  The REDUCE WAVE below adds the live
  view (`Graph::node_live`) that makes this shape expressible, and the
  NEWRANK-USER WAVE lifts the boundary with it (narrowed to the shape where
  the reference itself segfaults).

  Verified: 180 legs over 15 hand-built shapes x {plain, dot, canon, svg} x
  {plain, ratio=compress, rankdir=BT} = 0; 800 legs over 200 random graphs
  (1-3 clusters, nested clusters, LR/BT/RL, concentrate, compound, rank=same,
  labels) = 0; the whole 100-file corpus with `-Gnewrank=true` forced x five
  formats = 499/500 byte-identical with the one DEV-004 leg (Latin1.gv
  `-Tplain`); `cargo test` (44 groups) and `-- --ignored` green; clippy
  clean; the ten-engine sweep unchanged at 4985/5000 + 5 CRASH_FOR_CRASH +
  10 DEV-004 + 0.  Pins: `newrank_filler_nodes_canon_matches_oracle` (five
  gap shapes) and `newrank_filler_pathplan_errors_match_oracle` (the
  `prerror` bytes plus the page, `-Tplain`).

- 2026-10-25 **REDUCE WAVE** - neato's `-x` (`Reduce`, input.c:412-414)
  was already transcribed (`scan_graph_mode`'s loop, stuff.c:216-227: a
  degree-0 node and a degree-1 node plus `prune`'s whole tree leave the ROOT
  graph through `agdelete(G->root, np)`), but three of the surfaces that
  read the result still walked the ARENA instead of `agfstnode`:

  (a) `-Tplain`'s node loop and `-Tsvg`'s emit walk printed every deleted
  node with its init geometry, and rich's `compute_bb` sized the page from
  them, so a fully reduced graph rendered as one dead node's 54x36 box
  instead of the empty 8x8 page;
  (b) `compute_bb_engine` (neato) folded the dead rows' (0,0) boxes into
  `GD_bb`, giving `bb="0,0,54,36"` where C prints `0,0,0,0`;
  (c) `addXLabels`' two walks (postproc.c:428/:477) collected a dead node's
  xlabel, placed it, and grew the page by its box (`c [xlabel="xx"]` in an
  otherwise fully reduced graph was the last 4-format divergence).

  C frees the record, so the port models the distinction explicitly:
  `Graph::iter_live_nodes` / `Graph::node_live` are the root dict's
  membership in creation order (`agfstnode`), while `iter_nodes` / `n_nodes`
  stay arena-shaped because every engine side table is `NodeId`-indexed.
  The mask is threaded where a walk needs it - `Model::node_live`,
  `PostState::live`, `compute_bb_engine`'s `live` argument - with an EMPTY
  slice meaning "nothing was ever deleted", the state every other engine is
  in.

  Why not compact the arena instead: the deletion runs inside
  `scan_graph_mode`, i.e. after `neato_init_node_edge` (whose `NodeInit`
  `pos`/`z`/`pins` are `NodeId`-indexed) and after `pccomps` built the
  component member lists the pack path re-uses.  C re-derives membership
  from the dicts at each walk, so it can delete mid-flight; renumbering
  here would stale those tables.  Note the deletion must stay where it is:
  the reference prints `user_pos`'s `node c, position junk, expected two
  doubles` for a node it deletes immediately afterwards, so moving the
  reduce before `neato_init_node_edge` would drop that stderr line.

  Verified: 90 legs over 15 shapes x {plain, plain-ext, dot, svg, canon, gv}
  and 25 legs over 5 pack shapes (pack/packmode x reduced components) = 0;
  `cargo test` and `-- --ignored` green; clippy clean; the corpus ten-engine
  sweep unchanged at 4985/5000 + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0.  Pins:
  `reduce_x_deletes_nodes_match_the_reference` (13 shapes x five devices)
  and `delete_node_leaves_the_arena_but_not_the_live_view` (the model
  contract).

  Follow-up this unlocked: `removeFill`'s named boundary (FILLER WAVE
  above) is lifted in the NEWRANK-USER WAVE below.

- 2026-10-25 **NEWRANK-USER WAVE** - the `removeFill` boundary the FILLER
  WAVE left behind.  A user who writes `subgraph _new_rank { u }` gets that
  subgraph reused by `agsubg(g, "_new_rank", 1)` in `realFillRanks`, and
  `removeFill` (dotinit.c:258-274) then deletes its USER nodes as collateral:
  it walks `agfstnode(sg)` and calls `agdelnode` on everything it finds.
  The port refused loudly because the model had no deleted-node
  representation; the REDUCE WAVE's live view is exactly that representation,
  so the refusal is gone and the deletion loop (already written for the
  fillers) now also covers user nodes: `delete_node_everywhere` clears every
  dict, the renderers and the rank walks read `Graph::node_live`, and the
  arena keeps the record because `DotState::node` is `NodeId`-indexed.

  Two shapes the reference cannot answer, both out of contract:
  (a) a deleted user node with an incident edge (`subgraph _new_rank {u}
  a->u`) — C segfaults, and the port's positional edge arena would go stale,
  so this stays a NAMED abort, narrowed to
  "removeFill's deletion of a user node with incident edges"
  (dotinit.c:263-271), rc 1 and no stdout;
  (b) a graph whose only node is deleted — C segfaults as well; the port
  publishes an empty page (no oracle exists).

  `attach_phase_attrs` (dotinit.c:283-300) now walks `iter_live_nodes`:
  phase 3 attaches AFTER `dot_position` ran `removeFill`, so a collateral
  node must not print `rank`/`order` there, while the fillers of phase 1/2
  are still live and do.

  Verified: 8 shapes x {plain, plain-ext, dot, svg, canon, gv} = 0 on the
  in-contract set (plus the two crash shapes checked for a loud shape), the
  four crash-free probe shapes from the boundary hunt, `cargo test` and
  `-- --ignored` green, clippy clean, ten-engine sweep unchanged at
  4985/5000 + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0.  Pin:
  `user_new_rank_subgraph_deletion_matches_oracle` (8 shapes, canon).

- 2026-10-25 **PACK-GATE WAVE** - `doDot`'s pack branch (dotinit.c:449-504)
  no longer refuses wholesale.  The gate is `ncc`: with pack information in
  play C decomposes the graph with `cccomps` (ccomps.c:437-499 — components
  joined by an edge OR by sharing a top-level cluster) and then runs the
  PLAIN `dotLayout(g)` whenever `ncc <= 1` (dotinit.c:466-472) or a `ratio`
  kind is set (:488-493); only `ncc > 1` with `R_NONE` reaches the per
  component layout + `packSubgraphs` (:473-487).

  The decomposition half is ported (`support::ccomps::cccomps`):
  `deriveGraph`'s cluster nodes (`deriveClusters`, ccomps.c:250-280 — a node
  claimed by two non-nested clusters keeps the SECOND claim and reports the
  first, `Error: node "x" belongs to two non-nested clusters "cluster_b" and
  "cluster_a"`), the strict-undirected edge classes, `dfs`'s LIFO
  mark-on-push walk and `unionNodes`' expansion.  The SUBGRAPH half
  (`agsubg` + `projectG`/`subgInduce`/`mapClust`) is deliberately not built:
  every component subgraph is deleted again at :501-504, so the model never
  shows one — it belongs to the multi-component pack wave, which is now the
  only `pack` boundary left ("pack/packmode with multiple components and no
  ratio", dotinit.c:473-487).

  Shape notes the probes forced:
  (a) the two gate arms are byte-identical to the no-pack path — probed on
  `pack=true` over a connected graph and on `pack=true ratio=fill` over a
  disconnected one, five devices each;
  (b) the collision line prints BEFORE the refusal.  C prints at raise time;
  the port defers the whole diagnostics channel to the CLI's drain, which
  only runs on the success path, so the boundary arm flushes the channel
  first (`Diagnostics::flush_stderr`), keeping the two lines in C's order;
  (c) `pack=t` takes `getPack`'s default margin (CL_OFFSET), `pack=0` is a
  real margin (0) rather than "absent" — `get_pack` already read both, and
  `pack=0` therefore enters the gate, exactly like C.

  Verified: 16 hand-built pack shapes x {plain, dot, svg, canon, gv} = 80
  legs, 0; the `cccomps` count cross-checked on the collision shapes (`w1`
  is ncc=2 — the second cluster's claim moves `x` out of the first, so the
  two clusters never join); `cargo test` and `-- --ignored` green; clippy
  clean; the corpus ten-engine sweep unchanged at 4985/5000 +
  5 CRASH_FOR_CRASH + 10 DEV-004 + 0.  Pin: `pack_gate_matches_the_reference`
  (12 shapes x five devices).

- 2026-10-26 **PACK-MULTI WAVE** - the last `pack` boundary is gone:
  `ncc > 1` with `ratio_kind == R_NONE` (dotinit.c:473-487) now runs the
  per-component `dotLayout(sg)` + `packSubgraphs` path.  The `_cc_<i>`
  subgraphs C creates (`agsubg`, ccomps.c:471-479), induces
  (`graphviz_node_induce`, `subGInduce`) and deletes again (:501-504) ARE
  built in the model, because `dotLayout(sg)` reads a component through its
  node list, its induced edges and its projected cluster tree; they are
  dropped by `ccomps::delete_components` before anything else observes the
  graph, so `-Tcanon` never shows one (the pin asserts it).

  (a) `projectG`/`subgInduce`/`mapClust` (ccomps.c:368-410) are ported: a
  cluster projects the members the component holds plus their induced edges
  and copies its own attributes (`agcopyattr`); an empty cluster is still
  created when `in_cluster`, so the nesting survives; `GD_cc_subg` (:397)
  keeps a component from projecting into itself or an earlier component; the
  map records `(projected path, original path)` for `copyClusterInfo`.
  (b) `initSubg` (dotinit.c:343-360) gives each component a FRESH zeroed
  `Agraphinfo_t`: no `size`/`page`/`showboxes`, `GD_has_labels(sg) = 0`
  (class2 therefore builds no edge-label vnodes for a component — a C quirk,
  kept) and its OWN `GD_bb`.  `root_has_labels`/`note_labels` carry the
  other half of that quirk, that `agraphof` writes land on the main record.
  (c) every walk C does over the LAYOUT graph is scoped in the port — each of
  these was a live probe failure, not a precaution: `attach_phase_attrs`
  walks `agfstnode(g)` (:279-293), so a component stamps only its own nodes
  (phase=1 used to overwrite component 0's ranks); `cluster::incident_edges`
  is `agfstedge(dot_root(subg), n)` (cluster.c:160), so a root edge the
  component did not induce is invisible (the non-nested-collision shape
  indexed past the arena); `ortho_edges`' maze walks `agfstnode(g)` /
  `agfstout(g, n)`, so gcell indices are positions in THAT walk
  (splines=ortho used to emit spurious "trapezoid segment construction
  failed" lines).
  (d) `GD_bb` is ONE record per graph, not per run: `graph_t` holds no
  layout fields, geometry lives in `Agraphinfo_t` (types.h:354), and
  `clip_and_install` grows `GD_bb(agraphof(agtail(e)))` (splines.c:243/:310)
  — under `dotLayout(sg)` that is the MAIN root's box in the component's
  local coordinates.  The port keeps it in `DotState::main_root_bb`,
  accumulated by every non-root `clip_and_install_impl` and folded onto the
  merged root before `attachPos`.  It is invisible on the success path
  (`packSubgraphs`' `compute_bb(root)` overwrites the box, pack.c:1116) but
  not on the failed one: `packmode=aspect` returns NULL from `putGraphs`
  before `shiftGraphs`, and the only `compute_bb` bypasses there are the
  `ng == 0` / `l_graph` arms (pack.c:897-909) — the root therefore keeps the
  grown box (ref `0,0,0,71.697` vs our `0,0,0,0`, found with gdb
  watchpoints on `dot_static`).
  (e) `copyClusterInfo` lists the same ORIGINAL cluster in every component
  that sees it (`GD_clust(root)[nclust++] = cg`, unconditional) and
  `translate_bb` recurses over `GD_clust(g)[1..GD_n_cluster(g)]`
  (postproc.c:145-146), so a doubly listed cluster is translated twice; the
  port iterates the cluster list, not the subgraph tree (the collision shape
  lost one translation before).
  (f) the merged root: `DotState` is per component, C's record set is not, so
  `merge_component_graphs` moves each component's graph records — the
  component, its projected clusters, their boxes, label records, label
  positions and border allowances — into the merged tree by model path before
  the packer walks it, and the arena is truncated back to the root tree once
  the model subgraphs are deleted.
  (g) `pack.rs`: `shift_edge_state` translates the label positions of every
  edge the graph holds (`label`/`xlabel`/`head_label`/`tail_label`), and
  `compute_bb` reads splines and label sizes from the edge state, so the
  packed boxes match C's `ED_spl`/label geometry.

  Verified: `cargo test` 509 passed / 247 ignored, `--release` 508 / 247,
  `-- --ignored` 247 / 0, clippy clean, corpus ten-engine sweep unchanged at
  4985/5000 + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0.  Probes: 16 shapes x five
  devices = 0; a 60-shape x seven-device sweep differs only on the `xdot`
  legs, which are out of contract (the CLI refuses "output format xdot" with
  "is not implemented in this build").  Pin: `pack_multi_components_match_the_reference`
  (25 shapes x five devices).

- 2026-10-27 **HIER-MODE WAVE** - `mode=hier` (DIGCOLA) is no
  longer a boundary.  `stress_majorization_with_hierarchy`
  (constrained_majorization.c:35-445) runs end to end: the dense stress loop
  with the hierarchy-constrained y axis (`constrained_majorization_new_with_gaps`,
  quad_prog_solve.c), the smart y init (`compute_y_coords`, opt_arrangement.c:
  `construct_b` + a uniform-weight Laplacian + sparse CG seeded by
  `init_vec_orth1`'s `n` rand() draws), the level partition
  (`compute_hierarchy`, compute_hierarchy.c) and the 2-D x init
  (`IMDS_given_dim`, smart_ini_x.c: `compute_apsp` x256, `uniLength`,
  `CMDS_orthog`/`power_iteration_orthog` with `rand()%100` guesses, the
  float32 `compute_Bij`, a balance vector, up to 200 dense-CG rounds).  New
  modules: `compute_hierarchy.rs`, `constrained_majorization.rs`,
  `opt_arrangement.rs`, `quad_prog_solve.rs`, `smart_ini_x.rs`; the sparse
  trio `init_vec_orth1`/`right_mult_with_vector`/`conjugate_gradient`
  (matrix_ops.c:250-274, conjgrad.c:23-85) and `quicksort_place(f)`
  (kkutils.c:125-163) were unported only because their sole callers sat
  behind this boundary, and landed with it.

  (a) **float width is part of the contract.**  C's `int * float` product is
  evaluated in FLOAT and only then widened: `Dij[i][j]*(-lap[i][j])` in
  IMDS' balance vector and `-ewgts[j]*dist_list[j]` in the subspace stress
  loop.  Computing either in `f64` moves the last spline digit (seed 13:
  `0.498` vs `0.49801`); both sites now multiply `f32` and cast the product.
  `vectors_inner_productf` sums float products into a `double`.
  (b) **closest.c's heap is not a textbook heap.**  `parent(i)` is `i/2`
  (closest.c:56), not `(i-1)/2` — BOTH the `greaterPriority(h,i,parent(i))`
  test and the `i = parent(i)` descent.  The heap shape decides how many
  `rand()%2` distance-tie draws `greaterPriority` burns (C: 59 draws inside
  `closest_pairs2graph` for the n=12 probe, the port: 55 before the fix), and
  with them the 1-D closest-pair graph, the `coords*L^T*coords^T` matrix and
  the PCA direction's SIGN (port `+0.99659` vs C `-0.99610` — the same
  eigenvector, a different iteration count).
  (c) **`makeGraphData`'s `haveDir` arm ends with `acyclic`** (neatoinit.c:
  884-886; `dfsCycle` :676-705).  A back edge `i->j` becomes `x` at `i`'s
  slot and `-1` at `j`'s mirror slot, with `x = +1` for `mode=hier` and
  `-1` for `mode=ipsep` (whose comment: an in-edge at both ends stops an
  edge constraint from being generated).  Without it every cyclic digraph
  diverges.  `haveDir` is `mode == MODE_HIER || mode == MODE_IPSEP`, so the
  pass also runs on UNDIRECTED graphs (their `edists` are still ±1 from the
  head/tail walk); only `dir=none` tags zero them, and then
  `directionalityExist` stays false and the solver falls back to
  `stress_majorization_kD_mkernel` (constrained_majorization.c:74-80) —
  the port keeps that early-out and it is pinned.
  (d) **`d_coords` starts at ZERO, never at `ND_pos`.**  neatoinit.c:1094-1098
  is `gv_calloc(nv*dim)`; the `pos` values are read only by `initLayout`
  (stress.c:131-162) in the NON-smart branch, while the smart paths write y
  themselves and leave x at zero.  The port used to pre-fill `d_coords` from
  the node view, which is invisible when both axes are overwritten and wrong
  exactly where they are not: `mode=hier dim=3` leaves x untouched (the
  `dim > 2` arm solves `d_coords[1..]` for 15 iterations and copies y into
  z), so the reference emits one collapsed x for
  `corpus/custom/custom-neato-dim3-z.gv` and the port emitted three.
  (e) **the levels ride glibc qsort.**  `compute_hierarchy` sorts the y
  values through `quicksort_place`/`quicksort_placef` = C's `gv_sort`
  (sort.h:24-38), so the tie order is glibc's mergesort and it decides every
  level boundary; the transcription is `common::glibc_qsort`.  Breaks happen
  where a gap exceeds `MAX(abs_tol=1e-2, 0.1*span/(n-1))`, `num_levels`
  counts STARTS, and 0 levels yields `levels = [n]` (the "no hierarchy"
  fallback).
  (f) **the empty-block corner is a crash-for-crash shape.**  C reads
  `LIST_GET(&block, LIST_SIZE(&block) - 1)` (quad_prog_solve.c:365/:395) on
  an EMPTY block, i.e. `gv_list_get_(block, SIZE_MAX)`, tripping the LIVE
  bounds assert (util/list.c:211) and SIGABRTing.  It is reachable from real
  input — `levelsgap=1` plus a `len=0.5` edge collapses the blocks; 10 of
  200 random hier shapes hit it.  The port raises the loud named abort
  (rc 101, empty stdout) citing `quad_prog_solve.c:365` + `util/list.c:211`.
  (g) `compute_y_coords`/`compute_hierarchy` returning non-zero (the sparse
  CG's `r_r == 0` arm records C's `agerrorf`) and the `num_levels < 1` arm
  both leave the port where C leaves it: the first aborts the layout
  (`iterations = -1` -> `rv < 0` -> "layout aborted", coords kept), the
  second re-enters `stress_majorization_kD_mkernel`.

  `mode=ipsep` (IPSEPCOLA: `cluster_map`, the overlap constraints, the VPSC
  post-pass) was then the ONLY DIGCOLA boundary: `LayoutFailure::UnimplementedFeature`
  at `neatoinit.c:1119`, rc 1, empty stdout, the anchor on stderr.
  (Superseded: the IPSEP WAVE entry below landed it.)

  Verified: `cargo test` 517 passed / 0 failed / 249 ignored, `--release`
  516 / 0 / 249, `-- --ignored` 249 / 0, clippy clean; corpus ten-engine
  sweep unchanged at 4985/5000 + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0; a
  `-Gmode=hier` pass over the same corpus 499/500 + 1 DEV-004 skip + 0 (the
  one non-skip is the `dim=3` find above, now byte-identical).  Probes: 200
  random shapes x 6 formats = 1200/1200 byte-identical, 54 crash legs shaped
  (ref SIGABRT / port rc 101), 12 hand shapes x 6 formats = 72/72.  Pins:
  `hier_mode_matches_the_reference` (13 shapes x 6 formats) and
  `hier_mode_empty_block_crash_pin`; `pin9_boundaries_canon` now asserts
  `mode=hier` BYTES and keeps the `mode=ipsep` abort.

- 2026-10-27 **IPSEP WAVE** - `mode=ipsep` (IPSEPCOLA) is no longer a
  boundary: `stress_majorization_cola`
  (constrained_majorization_ipsep.c:59-469) runs end to end and the port's
  bytes match the reference on every allocator-stable shape.  New modules:
  `constrained_majorization_ipsep.rs` (the majorization driver) and
  `quad_prog_vpsc.rs` (`initCMajVPSC`, `constrained_majorization_vpsc`,
  `generateNonoverlapConstraints`, `removeoverlaps`).  `vpsc.rs` - until now
  the `overlap=vpsc` solver - gains the `IncVPSC` lifecycle (`cs`/`inactive`
  across `satisfy()` calls, a public `Rect`/`Vpsc` surface) and the crash
  anchors; `engine.rs`'s MODE_IPSEP arm builds
  `IpsSepOptions { diredges, edge_gap, noverlap, gap, nsize, clusters }`,
  with `cluster_map` and `ipsep_node_sizes` (`common_init_node`) new.

  (a) **the variables outlive the solver.**  C builds a fresh `IncVPSC`
  every time the constraint set changes (`newIncVPSC`) but the `Variable`
  objects and their in/out lists persist for the whole run.  The port keeps
  ONE `Vpsc` and re-seeds its block set (`new_inc`), which is what makes the
  split order match.  `initCMajVPSC` must also end with `m = gm`
  (quad_prog_vpsc.c:307-311): without the seed the first
  `constrained_majorization_vpsc` call skips its initial `satisfyVPSC` and
  every later block differs.
  (b) **the previous pass's overlap links are dropped BEFORE this pass's
  constraints are generated.**  C generates the new set into a fresh `csol`
  array and only then deletes the old overlap constraints
  (`deleteVPSC(e->vpsc)`, `for (i = e->gm; i < e->m; i++)
  deleteConstraint(e->cs[i])`, quad_prog_vpsc.c:521-528), which never
  touches `csol`.  The port keeps every constraint in one arena, so "the old
  overlap set" is the id range that existed on entry: `clear_links_from(gm)`
  must run before `generate_x`/`generate_y`, otherwise it also strips the new
  constraints' links and leaves singletons `findMinLM` can never split (seed
  29 panicked `Unsatisfied constraint`, geometry off by points).  With the
  cleanup first, the block dumps match C call for call.
  (c) **`nsizeScale` grows 0 -> 1.0 in 0.1 steps, and each growth restarts
  the majorization loop.**  Only `noverlap == 1` grows it, and only after a
  converged (or `maxi`-truncated) round; the growth resets `iterations = 0;
  converged = false`.  Constraints are generated only once `nsizeScale >
  0.001`, so the first round has none and each axis falls back to plain
  conjugate gradient; `k == 0` grows x by 1.0001 so a horizontal resolution
  is not read as a y overlap, and the transitive closure turns on at
  `nsizeScale >= 0.5`.
  (d) **`is_exactly_zero` is a BIT test.**  The line search's `beta` uses
  `is_exactly_equal(denominator, 0.0) || is_exactly_equal(denominator,
  -0.0)`; `denominator.to_bits() != 0 && != (-0.0f32).to_bits()`
  reproduces it.  Everything in the chain is float32, including the 1.0001
  growth and the `1/maxEdgeLen^2` cluster Laplacian entries.
  (e) **`cluster_map` is COMPONENT-scoped, and it is a crash corner.**  C
  indexes each cluster member by scanning `agfstnode(g)` - `g` is the
  COMPONENT being laid out - and `bitarray_set` (neatoinit.c:230) asserts on
  `ind == agnnodes(g)`.  A cluster that reaches outside the component
  therefore aborts the reference, and EVERY multi-component graph that
  carries a cluster is such a shape (`custom-nested-cluster.gv`,
  `custom-pos-cluster.gv`, and a two-cluster probe).  The port stores
  component-local indices (also what the VPSC variable set expects - root
  ids would index the second component's variables past `n`) and raises the
  loud named abort (rc 101, empty stdout) citing neatoinit.c:230 +
  util/bitarray.h:81.  A multi-component graph with NO cluster lays out
  normally.
  (f) **the ROOT graph label's font notice precedes the nodes'.**  C's
  `gvLayoutJobs` runs `graph_init` -> `do_graph_label` before the engine
  (input.c:711), so `crazy.gv`'s `Helvetica-Oblique` notice comes before
  `Helvetica-Outline`.  The port measured the root label only in the
  postproc pass, which swapped those two lines under `-Kneato` in EVERY
  mode; `note_graph_label_metrics` (already the nop path's) now runs at the
  top of `neato_layout_inner`.
  (g) **the crash pair.**  `IncVPSC::satisfy` throws
  `std::runtime_error("Cycle Error!")` (solve_VPSC.cpp:190) and
  `"Unsatisfied constraint: ..."` (:208); `satisfyVPSC` catches only
  `const char*`, so both escape -> `terminate()` -> SIGABRT (rc 134).  The
  port's asserts name both anchors (rc 101, empty stdout).

  Verified: `cargo test` 517 / 0 / 252, `--release` 516 / 0 / 252,
  `-- --ignored` 252 / 0, clippy clean.  Corpus `-Gmode=ipsep`: `-Tcanon`
  97/100 + 3 CRASH_FOR_CRASH + 0, `-Tplain` 91/100 + 3 + 6 REF_NONDET,
  `-Tsvg` 92/100 + 3 + 5 REF_NONDET - every plain/svg divergence is a
  file whose reference bytes move under
  `GLIBC_TUNABLES=glibc.malloc.tcache_count=0` (KW91, Latin1, biological,
  clust4, ldbxtried, proc3d; the svg leg matches on Latin1).  The ten-engine sweep is unchanged at
  4985/5000 + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0.  Probes: 12 hand shapes x
  6 formats = 72/72; 40 random seeds x 6 = 237/240 (the three are the
  REF_NONDET corner).  Pins: `ipsep_mode_matches_the_reference` (17 shapes x
  6 formats), `ipsep_cycle_error_crash_pin`,
  `ipsep_cluster_component_crash_pin`; `pin9_boundaries_canon` now asserts
  the `mode=ipsep` BYTES.

  REF_NONDET: `IncVPSC::splitBlocks` iterates `for (Block *b : bs)` over a
  `std::set<Block*>` - POINTER order - and the merge appends new blocks to
  the vector model, so how many blocks one pass examines depends on the
  allocator.  Measured: with `GLIBC_TUNABLES=glibc.malloc.tcache_count=0`
  the reference's own bytes change on random ipsep shapes (seeds 29/36/45,
  the 8-node `diredgeconstraints=hier` shape) and on the six corpus files
  above; the divergence point is a two-block `findMinLM` split order.  The
  port's lazy `while i < order.len()` is one of the two legal reference
  answers; a fixed-limit transcription was measured too (15 vs 13 bad legs
  of 600) and is not universally better.  This corner is out of the byte
  contract; the pins use shapes whose reference bytes are stable under the
  perturbation.


- 2026-10-27 **LEXER/ID WAVE** - four lexer/parser divergences and the
  HTML-identifier identity model.  (a) **flex ends the scan at EOF inside a
  start condition.**  `scan_qstring`/`scan_hstring`/`skip_block_comment` used to
  raise a scanner error at end of input; C's flex rules fall through to
  `<*><<EOF>>` -> `yyterminate()`, so the scanner returns token 0 and the
  PARSER decides: `"abc` alone is an empty graph (exit 0, zero bytes), while
  `digraph G { "abc` makes the parser reject the EOF lookahead and
  `aagerror` adds the start-condition note (`scanning a quoted string
  (missing endquote? longer than 16384?)` + `String starting:"...`).
  `Lexer::eof_detail` carries the note and `Parser::syntax_error` prints
  it (scan.l:136-193, grammar.y:494-530).  (b) **`yytext` is the LAST matched
  pattern, not the token.**  A qatom's closing `"` is its own rule
  (`<qstring>["]`) and an hstring's closing `>` likewise, so `""abc` reports
  `near '"'` and `<b>>` reports `near '>'`; `Parser::lexeme` now
  returns the one-character delimiter for `Tok::Str`/`Tok::Html` instead
  of the accumulated text.  (c) **`chkNum` runs during the scan**, so its
  warning precedes a syntax error raised on the same token; `advance()`
  drains the scanner's warning queue a second time after `next_tok()`
  (scan.l:196-215, grammar.y:618-628).  (d) **`aglexeof`/`endgraph`**: the
  parser unputs the `@` sentinel right after the root `}`, so the scanner
  never reads past a closed graph - text after it belongs to the next
  `agconcat` call and cannot raise warnings inside this parse
  (`body(root: bool)` no longer advances past the root brace; subgraph
  bodies still do).  The sentinel is a real consumed character with its
  own position (`Lexer::eof_sentinel`), which `cur_col()` respects so
  `near '@'` keeps the literal column.

  (e) **HTML identifiers are distinct C objects.**  `agstrdup_internal`
  keys the string table on (text, is_html) (refstr.c:340-412) and
  `agmapnametoid` -> `idmap` re-dups by pointer (id.c:76-169), so `<b>` and
  `"b"` get different IDs and are two nodes; `agstrcanon` writes an HTML
  id back as `<b>` (write.c:209-213) and `write_plain` uses
  `agstrcanon(agnameof(n))` (output.c:146-148).  The port's `Node`/`Graph`
  carry `html: bool`, the model's node dict is keyed by a private-prefixed
  `id_key` (`Graph::node_key`/`install_node`), every membership probe goes
  through it (dot's class2/cluster/rank/position/decomp/conc/state,
  mincross, neato state, fdp clustmap, ccomps), and the writers print the
  bracketed form (`write.rs`'s `graph_name`/`write_nodename`, `plain.rs`'s
  `canon_name`).

  (f) **circo's derived graph is keyed by `agnameof` alone**, so an HTML id and
  its plain spelling COLLIDE there even though they are two originals:
  `agnode(dg, name, 1)` re-dups the raw text as a PLAIN string
  (circularinit.c:108-113), and the second `makeDerivedNode` re-runs on the
  existing node - `agbindrec` no-ops (rec.c:99-107), `ND_alg`/`ND_pos` are
  reallocated (a fresh zeroed position) and `ORIGN` is OVERWRITTEN
  (circularinit.c:76-83).  The derived node therefore represents the LAST
  original of that name; `copyPosns` writes ORIGN only (:179-189) and the
  earlier aliases keep their init (0,0).  `ccomps` returns node-only
  subgraphs (pack/ccomps.c:172), so the component's edge set is rebuilt
  from each member's ORIGN out-edges (:129-147) - a shadowed tail drops the
  edge and the block falls apart.  `circomps` now models all of it
  (`dn_of`/`by_name`, the per-tail induce, `DNode.orig` = the last
  original), which fixes `-Kcirco` on `digraph { b; <b> }` (126x96 ->
  the reference's 54x36) and on `digraph { <b>; b; c; b -> c }`.

  `-Tplain` with an HTML-spelled name stays out of the byte gate: the
  reference's label column substitutes `\N` with `agstrcanon` and then
  prints a FREED buffer (three consecutive runs, three md5s; also changes
  under `GLIBC_TUNABLES=glibc.malloc.tcache_count=0`) - the DEV-004
  class.

  Verified: `cargo test` 517 passed / 0 failed / 258 ignored,
  `--release` 516 / 0 / 258, `-- --ignored` 258 / 0, clippy clean;
  ten-engine corpus sweep unchanged at 4985/5000 + 5 CRASH_FOR_CRASH + 10
  DEV-004 + 0; circo-only sweep 499/500 + 1 DEV-004 + 0.  Probes: 440 legs
  (10 HTML shapes x 11 engines x canon/dot/gv/svg) all byte-identical; 550
  legs (10 shapes x 11 engines x canon/dot/gv/svg/plain) identical except
  63 `-Txdot` legs (that format is unimplemented in this build, rc 1)
  and 12 `-Tplain` label columns (DEV-004).  Pins:
  `parse_c::unterminated_input_matches_the_reference`,
  `parse_c::quoted_atom_near_text_matches_the_reference`,
  `parse_c::badly_delimited_number_warning_precedes_the_error`,
  `parse_c::root_brace_stops_the_scan`,
  `parse_c::html_identifiers_are_distinct_and_print_bracketed` and
  `circo_c::html_and_plain_names_collapse_in_the_derived_graph`.

- 2026-10-27 **EXPAT-ENCODING WAVE** - the HTML label parser now enforces
  expat's encoding contract.  (a) **The character check read the wrong
  bytes.**  The model stores one char per input byte (P13), so
  `text.as_bytes()` is the UTF-8 ENCODING of that projection: a raw 0xFF
  arrived as U+00FF (C3 BF) and passed `from_utf8`.  `Lexer::expat_bytes`
  projects back to the source bytes, and `validate_characters` runs on
  every unit (`feed_text` AND `feed_tag`), so a lone 0xFF, an overlong
  `C0 80`, a lone continuation and a surrogate all raise `not well-formed
  (invalid token)` where expat does (htmllex.c:757, :1093-1102).
  (b) **An incomplete tail is deferred, not rejected.**  C feeds every unit
  with `isFinal=0`, so expat carries an incomplete trailing sequence into
  the next chunk and only the artificial `</HTML>` (`isFinal=1`) rejects
  it - the reported context is `\xc3</HTML>`, not `<HTML>\xc3`.
  `Lexer::utf8_pending` holds the tail.
  (c) **`charset=big5` is an encoding error.**  `charsetToStr` spells it
  `"BIG-5"` (input.c:806-826) while the reference build's expat registers
  its builtin as `"Big5"`, so the FIRST `XML_Parse` answers `unknown
  encoding` before any element is seen.  A graph with no HTML label is
  unaffected, and plain text keeps treating Big5 as UTF-8 bytes (C only
  branches on CHAR_LATIN1).
  (d) **The root graph label's error never reached the exit code.**
  `graph_init_at` called `do_graph_label(g, st, DOT_ROOT, &mut
  Default::default())`, so `HtmlDiag::error` was recorded into a throwaway
  `Diagnostics`; it now passes `ctx.diagnostics`, like the cluster arm
  (rank.c:246).  `digraph{label=<\xff>; a}` printed the error but exited 0
  where C exits 1.

  `-Tplain` stays out of the gate on these legs: a failed label prints a
  freed buffer there (DEV-004; three runs, three md5s).

  Verified: `cargo test` 518 passed / 0 failed / 258 ignored,
  `--release` 517 / 0 / 258, `-- --ignored` 258 / 0, clippy clean;
  ten-engine corpus sweep unchanged at 4985/5000 + 5 CRASH_FOR_CRASH + 10
  DEV-004 + 0.  Probes: 72 byte-level legs (18 sources x canon/dot/svg/plain)
  identical except the 10 `-Tplain` DEV-004 label columns; 15 diagnostic
  ordering legs (root label error beside an unknown colour, a node label
  error, an edge colour and a cluster label error) all byte-identical.  Pin:
  `html_diag_c::expat_rejects_invalid_utf8_and_unknown_encodings` (14 byte
  sources x canon/svg).


- 2026-11-01 **SVGZ DEVICE + FORMAT AUDIT WAVE** - `-Tsvgz` is a *device*,
  not a renderer: `gvrender_core_svg.c:823-840` registers `svgz:svg` with
  the svg plugin as its dependency (behind `HAVE_LIBZ`), so the bytes are
  the `-Tsvg` page wrapped in a gzip container and `svg_engine`,
  `render_features_svg`, the pad (4) and the 148-name known-colour table
  are shared verbatim.  `device_features_svgz` is
  `DOES_TRUECOLOR|DOES_LAYERS|BINARY_FORMAT|COMPRESSED_FORMAT`, dpi 72.
  The port adds its first runtime dependency behind an optional feature:
  `flate2` with `rust_backend` (miniz_oxide), default-on as `svgz`, so
  `--no-default-features` removes `svgz` from the
  `Format: "..." not recognized` list exactly like a `--without-libz` C
  build.  `render/svgz.rs`'s `GzWriter` reproduces the container by hand:
  the fixed 10-byte header (`1f 8b 08 00 00000000 00 03`; `OS_CODE` 0x03 on
  Unix, mtime zeroed so the header is reproducible), raw deflate, then the
  CRC-32 and `total_in` as the little-endian trailer.
  **The 117-byte buffer.**  `gvwrite` sizes its output buffer from
  `deflateBound(z, len)` of the largest single write (gvdevice.c:189-192);
  every data-dependent svg string goes through a per-character escaper or
  a per-number printer, so the longest literal write is 109 bytes and the
  buffer is `deflateBound(109)+1 = 117` - probed constant across the
  corpus, all ten engines, a 500-char label and a 300-char URL.
  **The 101-round cap.**  `while ((ret = deflate(z, Z_FINISH)) == Z_OK &&
  (cnt++ <= 100))` over that 117-byte buffer truncates any page whose
  remaining deflate output exceeds 101x117 = 11817 bytes: the member stops
  at `10 + 11817 = 11827` and the run exits 1 with
  `Error: deflation finish problem 0 cnt=102`.  This is a routine corpus
  condition, not a corner case (`NaN.gv`, `polypoly.gv`, `arrows.gv`,
  `awilliams.gv`, a 300-node graph).  `GzWriter::finish` models it
  literally: same offset, same message, no trailer.
  **The body is not reproducible.**  C passes `MAX_MEM_LEVEL` = 9;
  flate2's C backend hardcodes 8, and `lit_bufsize = 1 << (mem_level + 6)`
  moves the block boundaries - a C probe of one 7189-byte body diverges at
  byte 5653 at 8 and matches the reference exactly at 9.  zlib-rs and
  miniz_oxide choose different matches regardless, and zlib-rs's mem_level
  is only reachable through its private `c_api`.  Chunking does *not*
  matter (probed at 1, 4, 16, 109 and one-shot sizes: all five agree).  So
  the sweep compares the header, the trailer and the decompressed payload
  under a new REF_EQUIV class, and a member truncated at the same offset
  is a REF_TRUNCATED named pass.  A `libz-sys` feature was tried,
  verified and dropped: it needs a C toolchain (not wasm-compatible) and
  flate2's C backend still pins memLevel 8.  A job is one member, so a
  two-graph input is two concatenated members and `-o` keeps only the
  first.
  **`-G`/`-N`/`-E` chain through the default dict.**  C sets the *default*
  dict, and an object that never assigned the name reads the new default
  through the chain; the port's `Attrs::get` reads the object's own list
  only, so `apply_global_defs` now writes the value through to every
  object slot that is empty *or* still holds the old default - including
  every subgraph's `own` slot (`-Glabel=x` labels every cluster).
  **A bare `-` truncates its own message.**  `c = argv[i][1]` is `\0`, so
  `agerrorf("%s: option -%c unrecognized\n\n", ...)` writes a NUL and the
  rest (both newlines included) is cut: C prints
  `Error: dot: option -Usage: ...` on one line (od-verified).
  **xdot/json length projection.**  `strlen` counts the bytes of the
  Latin-1 string, i.e. one per *model character*: `xdot::push_str` now uses
  `s.chars().count()`, and `xdot::parse` projects the attribute to
  Latin-1 before the byte walk so `parseString`'s count (`n` characters)
  stops at the right place - walking a Rust `&str` by byte truncated every
  non-ASCII `-Tjson` text to a third of its length.  `scan_string` rebuilds
  the byte-as-char convention instead of `from_utf8_lossy`.
  **A degenerate drawing takes the user's `size` as its page.**
  `init_job_viewport` (emit.c:3378-3382) replaces a 0 axis of the job box
  with `GD_drawing(g)->size` *before* scaling the view; the dot core's pad
  is 0, so a nop run with no layout measures 0x0 and
  `size="7,7"` makes the background polygon +-252 instead of collapsing to
  the origin (`paginate_view` now takes the parsed size; the svg core's
  pad 4 never reaches the branch, which is why `-Tsvg` was already right).
  `plain-ext` joins the DEV-004 list: it is the `-Tplain` writer, so all
  eleven engines print a freed label buffer there (five runs, five md5s).
  `ps`, `ps2` and `eps` stay out of scope by instruction - the port answers
  `Error: output format "ps" is not implemented in this build` and exits 1.

  **The `size` fit reads the padded job box, and the device-pad table was
  wrong.**  `init_job_viewport` measures `job->bb` = the graph box grown by
  `job->pad` (emit.c:3371-3372).  The plain writer's `apply_job_zoom` used
  the bare bb, which is invisible whenever the graph sets no `pad` (the dot
  core's `default_pad` is 0) but wrong as soon as it does: `pad=0.5;
  size="1,1"` printed `graph 0.66667` against the reference's `graph 0.4`.
  Fixing that exposed the second half: `set_device_pad` handed
  `DEFAULT_PAD` (4) to `dot`/`gv`/`canon`/`plain`/`plain-ext` as well as to
  the cores that really declare it.  C's `gvrender_features_t` says 4 only
  for svg (gvrender_core_svg.c:810), map (:241), tk (:351), fig (:489),
  pic (:474) and pov (:744); dot (:734) and json (:744) declare 0, and
  plain/canon share the dot core's.  Nothing read the table until the plain
  zoom did, which is why the corpus never caught it.
  **Graph layers** were a loud boundary for one revision only — see the
  LAYERS WAVE entry below, which replaces that stub with the real emit-side
  implementation.

  Verified: `cargo test` 521 passed / 0 failed / 296 ignored,
  `--release -- --ignored` 296 / 0, clippy clean.  All-format sweep
  (24 formats x 100 files, dot): 2201/2400 byte-identical + 100 REF_NONDET
  + 95 REF_EQUIV + 2 REF_TRUNCATED + 2 DEV-004 + **0 failures**; ten-engine
  five-format sweep 4985/5000 + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0;
  four-device sweep (tk/fig/pic/pov) 300/400 + 100 REF_NONDET + 0.  Pins:
  `xdot_c::non_ascii_text_spans_count_model_characters`,
  `xdot_c::a_degenerate_drawing_takes_the_user_size_as_its_page`,
  `svgz_c::*` (container, per-graph members, `-o` first-member rule, the
  finalize cap) and `canon_fuzz::generated_graphs_match_the_svgz_device`
  (60 seeds x 4 engines, container compared).


- 2026-11-01 **LAYERS WAVE** - graph layers are an emit-side filter, not a
  layout input, so no engine changes: the placement is computed once and
  `layers`/`layerselect`/`layer` only decide which objects each output page
  draws and how the page is wrapped.  The port now carries the whole
  machinery; the previous revision's loud boundary was wrong twice over (C
  succeeds with a warning on eight of the eleven formats, and really emits
  layer pages on four).
  **Parsing.**  `rich::layers::Layers` mirrors `init_layering`
  (emit.c:1093-1117).  `parse_layers` (:1039-1076) splits `layers` on every
  character of `layersep` — a *set*, default `":\t "` (const.h:82) — with
  strtok semantics, so "a b", "a:b" and "a\tb" all give two layers and
  consecutive separators collapse; `layers=""` gives zero.  A character
  shared by `layersep` and `layerlistsep` (default ",") drops the list
  separator with `The character '%c' appears in both the layersep and
  layerlistsep attributes - layerlistsep ignored.`.  `layerselect`
  (:957-1031) is a comma-separated list of names, natural numbers, `all` or
  `from-to` ranges; a range with one unknown end still counts (`n0 >= 0 ||
  n1 >= 0`) and the -1 then widens it, and a specification that matches
  nothing warns `The layerselect attribute "%s" does not match any layer
  specifed by the layers attribute - ignored.` (C's typo) and is dropped.
  **The walk.**  `firstlayer`/`validlayer`/`nextlayer` (:1125-1168) with the
  device bit `GVDEVICE_DOES_LAYERS`: svg, svg_inline, svgz
  (gvrender_core_svg.c:817,824) and pov (gvrender_core_pov.c:735) declare it
  and walk one page per selected layer; every other core warns `layers not
  supported in <output_langname> output` and collapses `job->numLayers` to
  1, so every object passes the filter and the page carries no prefix.  A
  `layerselect` with exactly one entry is the exception: C takes the
  `layerlist` branch, does NOT warn and does NOT reset `numLayers`, so the
  object filter and the id prefix still apply (probed with `-Txdot`: only
  that layer's `_draw_` attributes attach).  `job->numLayers` and the
  `layerIDs` list are also what pov prints as `i/n`.
  **The filter.**  `node_in_layer` (:1585-1601): an object's own `layer`
  wins; a node with none follows its incident edges (drawn when any edge has
  no `layer` or names this one), and an isolated node is drawn everywhere.
  `edge_in_layer` (:1604-1618) and `clust_in_layer` (:1621-1635) are the
  mirror images, and an out-of-layer cluster takes its whole subtree with it
  because `emit_clusters` recurses *below* the check (:3792).
  **Ids and wrappers.**  `layerPagePrefix` (:196-205) prepends
  `"<layer>_"` to every object id on a page past the first — nodes, edges,
  clusters and the page's own `graph0` (`b_graph0`), and the root anchor
  therefore reads `a_b_graph0`.  svg's `begin_layer`/`end_layer`
  (gvrender_core_svg.c:290-305) wrap each page in `<g id="<layer>"
  class="layer">`, and `svg_begin_node`'s `idx` (:355-364) appends
  `_<layer>` to *node* ids only (edges and clusters pass NULL); the first
  layer never gets it.  pov prints `//*** begin_layer: <id>, i/n` and
  re-seeds its static `layerz` to `layerNum * -10` (:434-439), which is the
  whole z axis of the scene; `//*** end_layer` closes.
  **Zero layers** emit no page at all: `validlayer` is false for every
  number, so svg writes header + `</svg>`, pov header + `end_graph`, the map
  devices nothing (their block is per page) and pic only its troff header
  and footer.
  **Warning order.**  C runs `init_layering` once per GVC, before
  `init_job_pagination`, so the `layerselect` warning precedes the pagedir
  one and the "not supported" one.  `-Tjson` owns two GVCs — the cloned
  xdot job and the json job — and therefore prints the `layerselect`
  warning twice, then `xdot`, then `json` (gvrender_core_json.c:44-52);
  `rich::layers::Layers::announce` is called once per GVC in
  `Job::render` and once more in the json arm.  json0/dot_json/xdot_json
  never run the emit walk but the device still walks its layers, so
  `rich::announce_layer_support` fires the warning for them.
  Verified against the reference: a 16-case × 23-format matrix (368 legs)
  and a 7-spelling × 8-selection × 5-format sweep (280 legs), all
  byte-identical, plus ten engines × 4 formats on a three-layer graph.
  Pins: `layers_c::*` (8 oracle tests including
  `every_layer_spelling_matches_the_reference`) and
  `cli::graph_layers_wrap_one_page_each`.
  Gates: `cargo test` 521 passed / 0 failed / 305 ignored,
  `--release -- --ignored` 305 / 0, clippy clean; all-format sweep
  2201/2400 + 100 REF_NONDET + 95 REF_EQUIV + 2 REF_TRUNCATED + 2 DEV-004,
  0 failures; ten-engine five-format sweep 4985/5000 + 5 CRASH_FOR_CRASH +
  10 DEV-004, 0 failures.

## 10. M1 entry backlog (parked at M0 close, with C anchors where they exist)

Ordered entry work, from the M0 ledger / final review:

1. **kit Step 1 (redesign variant)**: C-header dependency map, gap inventory
   (`migration/inventory.tsv`), `manifest.tsv` mechanical queue; stress-test
   this rulebook against them; formalize the §6 engine trait as the
   cross-engine contract **before** dotgen porting. Bakeoff is invalid for a
   redesign — an adversarial design-doc review + pilot instead.
2. **cross_validate floor hardening** (ledger N-F1): canon/dot floors →
   `corpus.len()`; flip `golden/dot` from reference-only to a real byte gate.
3. **xlabel solver dedup** — DONE at M1 T1.5: one algorithm in
   `common/xlabel.rs` (the C-faithful rich variant kept — RTreeSearch
   grown-rect pre-filter, xlabels.c:525-530; behavior-identity with
   plain's deleted copy proved in the T1.5 review). Any order-semantics
   fix lands once, there (P22).
4. **~~`plain` nop2 edge-pos context~~ DONE 2026-10-22**: the reuse landed
   on the "carry splines in `Layout`" arm — `build` installs the parsed
   `ED_spl` before `compute_bb` (where C's `user_spline` runs), `translateE`
   moves it, `spline_edges_` skips it, and `user_spline`'s two `agwarningf`s
   print once per process. The nop family's `-Tdot` attaches the placed
   geometry too (`publish_nop_geometry` feeds `attach_attrs`' Layout rows).
5. **Label subsystem** (one M1 work package): `\L` record-field substitution
   (labels.c:302-305), record-vs-HTML label precedence, HTML cell-port
   geometry, `Error: bad label format` exit-code fidelity (DEV-006) — DONE
   2026-10-22.
6. **Diagnostics completion**: charset/`latin1ToUTF8` notices and the
   once-per-process renderer warnings; then upgrade DEV-005's stderr
   subset-matching to full equality.
7. **Hygiene burn-down** at the branch point: 25 clippy warnings (allow with
   reasons where C-mirroring is deliberate); `Pt` alias dedup + doc
   (`rich/spline.rs:16`, `common/xlabel.rs`, plus the T1 instance at
   `cgraph/model.rs`); lexer `#line` near-lexeme
   diagnostics + `ParseError::col`; subgraph-level `layout=` setattr warning.
8. **Perf/fuzz watchlist**: deep-nesting quadratic model walk (before M1
   ranking); panic-capable invariant sites on the fuzzing checklist
   (`model.rs:366,377`, `parser.rs:641`, `plain.rs:3814`).
9. Subgraph `layout=` warning (T12 residual, model-layer setattr).
10. **Port-aware crossing evaluation** (T4 debt, ledger item 24): when a
    writer for ND_has_port (utils.c:555/:563) or port.order
    (types.h:58, shapes.c:2865/:2871) lands, Mcc::has_port / port_order
    must flip from coherent-zero stand-ins to loud UnimplementedFeature
    boundaries.
11. **~~Label-cycle oracle pin at T4 integration~~ DONE (T4
    integration)**: `tests/mincross_c.rs` pins three `rank=same` +
    edge-label cycle shapes plus the interclexp/map_path cluster 2-cycle.
    The full `fix_label_order` bite (`checkLabelOrder`, mincross.c:298)
    stays T6-owned — flat.c:332 is its only caller and flat.c:183 sets the
    ND_alg markers it scans.
12. **~~flat-free rec_save_vlists coverage~~ RESOLVED (T5
    integration)**: flat-free, C's `flat_edges` reduces to the
    unconditional `rec_save_vlists(g)` (flat.c:294) — rankleader[r] =
    rank[r].v[0] — and `reset` stays false, so rec_reset_vlists never
    runs.  Every rankleader reader downstream of that save lives in T6
    files (conc.c:lead/rebuild, flat.c's labeled-flat reset path) that
    arrive together with flat.c; nothing in position.c or the T5-visible
    suffix of dotLayout reads it.  The port's has_flat_edge skip is
    therefore observationally exact flat-free; T6's flat.c port MUST
    include the unconditional rec_save_vlists + the reset-path
    rec_reset_vlists (ledger note, not a separate task).
13. **~~Dangling flat-matrix test~~ RESOLVED (T5 integration)**: C's
    cleanup2 frees rank[r].flat WITHOUT clearing the field (mincross.c:865,
    free_matrix takes the matrix by value and doesn't NULL it), and
    flat.c:279 then tests `GD_rank(g)[0].flat` — C reads a dangling
    non-NULL and takes the rank-0 label-scan branch whenever rank 0 ever
    had a flat matrix.  The port's `Option` frees to None, so
    `RankInfo::flat_allocated` (set where `flat_breakcycles` stores the
    matrix, never cleared) carries the dangling pointer's truth; flat.rs's
    gate reads the bit.
14. **flat_out elist pointer lifecycle (found at the T5
    integration)**: C's flat.c `if (ND_flat_out(n).list)` gates are
    *pointer-allocation* tests, not emptiness tests: dot_init_node
    (dotinit.c:53) eagerly `alloc_elist(2, ND_flat_out(n))`s every REAL
    node, virtual nodes get the list on their first `flat_edge` append
    (fastgr.c:217 elist_append recallocs NULL = malloc), and zapinlist
    (fastgr.c:96-106) shrinks the size while keeping the buffer.  The
    port models the bit as `NodeInfo::flat_out_list` (set in dot_init_node
    and flat_edge, never cleared); flat.rs pass 3 gates the label+other
    scan on it.  T6's dotsplines gates (dotsplines.c:189/:307/:312) must
    re-check this class when they land.

## In-flight agents (recorded at spawn per §7 rule 3)

- 2026-10-16 **REBOOT INCIDENT (process law added)**: the 2026-10-08
  machine reboot (kernel -34 → -38) killed the detached officials
  supervisor AND wiped /tmp — the circo/fdp officials runs in flight
  were lost with zero BASELINE rows written; the W8 implementer agent
  (`aaa1b56df791645d7`, dead at the 429 wall since 10-08 17:04) was
  unreachable from the post-reboot session.  **Law**: a detached
  process survives a session teardown but NOT a power loss — any
  multi-day controller job must be RECONCILED at session start
  (check uptime/kernel, /proc/sys/kernel/perf_event_paranoid,
  BASELINE rows, worktree state) before trusting any "in flight"
  belief.  perf_event_paranoid re-applied =1 (the standing
  after-reboot rule).
- 2026-10-17 **W8 close chain** — handback #2 ACCEPTED (484/485 + 1
  named DEV-004 skip + 0 unexplained; randiff 600/600; all gates
  green; the DEV-004 row landed controller-side @ 6fcfd95).  Branch
  `w8-sfdp` @ 59f5403, 15 commits over 832a9a9 (one trivial rebase
  over 6fcfd95 lands at merge).  Opus hunk reviewer + independent
  witness dispatched in parallel; then controller gates → ff-merge →
  master battery → M2_ENGINES=sfdp goldens → ledger #50.  The sfdp
  officials run queues after fdp in the supervisor.  **W8 landing
  closes M2** — the unported list is EMPTY (UnportedEngine retired).
- closed 2026-10-17: W8 sfdp implementer (fresh dispatch) — fix
  round R1 closed all 14 open legs (the geometry_stage inch-space
  translate + scaleBB, the QuadTree counts++ before the null check
  with the 1<<dim NULL-children walk, the UnportedEngine retirement).
- 2026-10-17 **PROTOCOL AMENDMENT (user directive) + a NEW DIVERGENCE CLASS
  caught**: circo's reference runtime is inherently multi-hour on 7 of the 10
  perf files (two monsters 1-2.5h/LEG) — the full close protocol cannot feed
  a dev loop.  Amended @ eef3b5f: HEAVY_FILES/HEAVY_ROUNDS (per-file round
  split, corpus never skipped in the close bar, BASELINE records the split)
  + SKIP_FILES (DEV-tier only, loud, close bar must cover).  The amended
  precondition's FIRST-EVER walk of perf-mixed-m/wideflat-m under -Kcirco
  caught: **perf-mixed-m — ref SIGABRT at xlabels.c:514 `xlhdxload` assert
  `y >= INT_MIN && y <= INT_MAX`** (circo's coordinates overflow the xlabel
  R-tree's int load) vs **the port panicking rc 101 at label_index.rs:237
  (a DIFFERENT site — the missing int gate lets the layout run to the wrong
  invariant)** = a real fix (translate the gate, named abort, fail-on-BASE
  pin); **perf-wideflat-m — ref dies of glibc heap corruption (`double free
  or corruption (!prev)`, deterministic 134 on 3 runs) while the port
  COMPLETES rc 0 with full 10.5MB SVG** = C's own memory bug, adjudication
  in flight (mirror-as-named-abort iff the site is deterministic and
  identifiable, else a named no-oracle DEV class).  Fix round dispatched to
  the W8 implementer (branch circo-xlabel-fix); the precondition now carries
  the sweep's CRASH_FOR_CRASH named shape (ref 134/139 silent + port 101
  loud + empty stdouts = named pass).
- 2026-10-17 **circo-xlabel-fix MERGED @ master (ff, controller-run)** —
  b6d0c0b the xlabel int-range gate (C xlabels.c:513-514 mirrored as a
  named abort; pin proven fails-on-BASE; engine matrix: only circo trips —
  dot/neato/twopi/fdp/sfdp/osage/patchwork legs 0/0 or 1/1 unmoved) +
  4b2e6b1 the wideflat heap-corruption NO-ORACLE adjudication (ref dies at
  agclose graph.c:146 free via remove_pair_edges blockpath.c:219 — a
  VICTIM chunk of diffuse clone-mutation UB; glibc's detection is
  libc/heap-layout-accidental, not an algorithmic precondition; documented
  as the circo remove_pair_edges DEV class with a documentation pin; the
  port completes rc 0).  Controller gates: debug 491/0, release 490/0,
  ignored 194/0, clippy 0, sweep circo+dot+neato 1452/1455 + 3 skips +
- 2026-10-18 **THE PRODUCTION GATE IS FIRED (user's continue = the
  call)** — three checkers dispatched in parallel per the brief
  (45efac9): **Checker J** (gate-scratch worktree, /tmp/gate-j-record.md)
  — the judge's mutation self-test: ≥15 deliberate mutations across
  defect classes, every one must be caught by some gate; **Checker A**
  (gate-a-readout worktree, /tmp/gate-a-record.md) — fresh-eyes
  randomized differential (≥300 random graphs × 8 engines × 3 formats,
  rc+bytes) + ~20 adversarial hand-crafted shapes; **Checker B**
  (read-only on master, /tmp/gate-b-record.md) — the §1 laws vs the
  tree, the banned-container/float-format classifications, the
  #[ignore]-panic sampling, the no-weakening history sample, the ledger
  spot-reproduction, the DEV-class cross-check vs README.  Controller
  verifies every finding first-hand before accepting; the 生产可用
  verdict is the user's alone.  Pre-gate bundle:
  ~/graphviz-rs-backups/graphviz-rs-pregate-20261018.bundle.
- 2026-10-18 **opt-sfdp2 MERGED + sfdp CLOSED AT 0.89 — UNDER 1.0**
  (f8dd87f; trajectory 2.22 → 1.18 → 0.89 over two rounds).  The
  "flat" post-fix profile actually had structure the second look
  found: 11.2% BTreeMap insert (scope_from_path rebuilt per component
  resolve), 21%+ quadtree deep-clone churn, 17% malloc spread, and the
  SHARED translate_drawing O(n·e) find (9.6% — benefits every engine).
  Seven classes: borrowed quadtree kids/averages, the hoisted edge
  identity map (node_induce mutates the arena — the per-component
  rebuild stays, justified by a borrow-checker trip recorded in the
  commit), the pooled quadtree arena + node_data pool, monotone
  scratch growth, the has_child flag, translate_drawing's hoisted
  out-edge lists.  Officials: per-file 0.77-1.04, TOTAL 0.89.
  **FINAL OPTIMIZATION-PHASE SCOREBOARD**: dot 0.73 / twopi 0.50 / fdp
  0.32 / circo 0.17 / osage 0.91 / **sfdp 0.89** / neato 1.00 (exact
  parity) / patchwork 1.01-1.05 across three runs (parity within
  noise — the legs are 20-130 ms; chasing it chases measurement error,
  three rows append-only recorded).  **THE USER'S STOP RULE — 性能不弱
  于 C — IS MET ON EVERY ENGINE WITHIN MEASUREMENT PRECISION.**  The
  production gate (brief @ 45efac9) fires on the user's call.
- 2026-10-18 **quiet-machine re-measures (81cc46b): neato 1.00 EXACT
  PARITY** (the 1.04 was machine noise; wideflat 1.31→1.09), patchwork
  1.01 (legs 20-130 ms — a statistical tie), sfdp 1.18 reproduced
  exactly (the one real gap).  The ≤1.0 aspiration's remaining set is
  sfdp alone + the two statistical ties.  **opt-sfdp2 dispatched (the
  final sfdp round)** — allocation churn in the multilevel ladder (the
  flat profile's malloc/free spread; leads: C's SparseMatrix reuse vs
  the port's per-level reallocs, the prolongate loops, the quadtree
  pooling).  Worktree /home/nzinfo/worktrees/opt-sfdp2.
- 2026-10-18 **M2 FORMALLY COMPLETE — circo closed on the user-directed
  reduced-scale close set: TOTAL 0.17 (11bd710)**.  The user amended the
  protocol: circo's close does not need full-size data (the reference's
  multi-hour legs are its own superlinear block-cut minimization).
  Three deterministic -xs variants added ADDITIVELY to the perf corpus
  (~10% scale, fixed seeds; the originals byte-unchanged through the
  regen assert): clusters-xs 0.19, crossings-xs 0.26, layered-xs 0.16,
  htmltables-m 0.51, mixed-m 0.46 — the port ~6x faster than the
  reference on the set.  **THE FINAL M2 SCOREBOARD (all rows under the
  2.0 ceiling)**: dot 0.73 · patchwork 1.02 · osage 0.91 · twopi 0.50 ·
  neato 1.04 · fdp 0.32 · sfdp 1.18 · **circo 0.17**.  The optimization
  phase continues toward the ≤1.0 aspiration with the over-parity set
  sfdp 1.18 / neato 1.04 (the known wideflat stress-solver leg) /
  patchwork 1.02 (20-130 ms legs — noise-level; re-measure on a quiet
  machine before chasing); the production-gate brief is committed
  (45efac9) and fires on the user's call.
- 2026-10-18 **opt-sfdp MERGED (f78d8f6) + sfdp officials CLOSED: TOTAL
  1.18** (was 2.22 refused) — per-file 0.92-1.49; the real culprit was
  NOT the solver loops but the shared `run_adjust` surface: scope_id()
  did full scope.nodes dict walks PER NODE (~4 O(N) walks per node =
  O(N²) probes — the 37.6%+26.1% profile cliff) + makeMatrix's O(N·E)
  out_edges rescans.  C1 hoists the ND_id map; C2 buckets the adjacency
  once per solve unit (same sort key list ⇒ row[i] ≡ out_edges by
  construction).  Byte-parity proven directly (identical SVGs from
  different binaries); gates 492/491/194 + clippy 0 + sweeps 0 failures.
  Officials on cores 4,5 (2,3 owned by the circo pass; recorded in the
  row): wideflat 3.71→1.49, layered-l 2.02→1.14, crossings parity.
  **ALL 8 ENGINES NOW UNDER THE 2.0 CEILING** (circo's full close pass
  pending — its fast tier is 0.49).  Post-fix sfdp profile is FLAT
  (top 2.8% pow) — diffuse solver math, deep-optimization territory.
  Remaining >1.0 engines for the ≤1.0 aspiration: sfdp 1.18,
  patchwork 1.02, neato 1.04.
- 2026-10-18 **opt-sfdp dispatched (optimization task #2)** — the sfdp
  profile pinned **~64% in Scope::nodes (37.6%) + Dict::get (26.1%)**:
  the per-level solver loops walk the graph through per-node cdt probes
  where C indexes flat arrays — the T9-C1 class (already solved for dot:
  1.75→1.10).  Implementer caching the node order/ids at the
  multilevel boundaries with an equality debug pin (the RNG consumption
  order must not move).  Worktree /home/nzinfo/worktrees/opt-sfdp.
- 2026-10-18 **fdp CLOSED: TOTAL 0.32 (e87fe01)** — per-file 0.29-0.96,
  all ten < 1.0; ~3x faster than C end to end.  Scoreboard: dot 0.73 /
  patchwork 1.02 / osage 0.91 / twopi 0.50 / neato 1.04 / fdp 0.32 /
  circo fast-tier 0.49 post-fix (6486d41; was 14.80) / sfdp **2.22 OVER
  CEILING** (sfdp officials ran 2026-10-17, ~4 minutes total; wideflat-m
  3.71 + layered-l 2.02 are the offenders; the ceiling check refused —
  no BASELINE row — so sfdp joins patchwork-1.02 and circo in the
  optimization-phase queue).  Harness: NO_ORACLE named-skip list landed
  (circo|perf-wideflat-m — the reference heap-corrupts, the port
  completes; an abort time is not a layout time).  The circo full
  amended close pass (all 10 files, heavy 7 at 1 round) runs as the
  officials-circo systemd unit (~a day).  The sfdp profile is being
  taken for its opt round.
- 2026-10-17 **opt-fmt-f MERGED @ f661d68 (optimization phase task #1
  DONE, controller-run close)** — the binary-limb fast path for the
  exact formatter's shifted fixed-notation class.  Characterization:
  circo's htmltables-m writes ~2.4e48-magnitude coords at prec 2
  (rich/mod.rs:371 print_double_into → fmt_f_into(_, v, 2), ~11k
  distinct writes); s=m·5^prec fits u128 but t=e+prec ~160+ makes
  s<<t overflow → EVERY coordinate took the decimal bignum (~160
  mul_small passes each) — the 87.9% profile.  The fix: when prec ≤ 20
  (s < 2^100) and the shift overflows, build s·2^t as a BINARY bignum
  (two-limb seed, one shl_limbs word+bit pass, ≤ 2^1091, stack-only
  [u64;19] + [u8;340]) and convert to decimal ONCE by repeated
  division by 10^19 in u128 (rem < 10^19 keeps (rem<<64)|limb in u128 —
  every digit exact); the decimal bignum now serves ONLY prec > 20.
  Byte-identity: both paths render the same exact integer
  round(|v|·10^prec).  PROOF: a 200k-pair differential test + t=960..991
  tie exponents + f64::MAX/2.38e48/1e300 boundary anchors, byte-equality
  through BOTH paths; 7-engine sweeps 0 failures; output `cmp`-identical
  to the pre-change binary.  Measured: htmltables-m -Kcirco 24.3s →
  0.54-0.65s (**~40x**); wideflat-m 3.2s (layout-bound, not fmt) —
  the circo monster files are layout-bound and unaffected.  Controller
  battery: debug 492/0, release 491/0, ignored 194/0, clippy 0, sweep
  circo+fdp 968/970 + 2 skips + 0 failures.  NEXT: the official circo
  fast-tier re-measure (expect ~0.8 where 17.46 stood), then the circo
  heavy pass (1-round monsters) queued after sfdp's officials.
  0 failures; the agent's full 8-engine fence 3867/3880 + 5 CRASH_FOR_CRASH
  + 8 DEV-004 + 0 failures.  Observations parked: (i) the port's DEBUG
  build panics at pack.rs:731 (i32 mul overflow) where C wraps silently —
  a pre-existing robustness decision for the optimization phase's fuzz
  watch; (ii) a stash `fmt churn + xlabel fix mixed` preserves the
  rejected whole-crate rustfmt churn (adopting rustfmt wholesale = a user
  ruling, not taken).  **fdp officials IN THE TIMING PHASE: crossings-m
  ratio 0.49 — fdp is ~2x FASTER than C and does NOT hit the formatter
  wall.**
- 2026-10-17 **opt-fmt-f dispatched (optimization phase task #1)** — a
  second implementer on worktree `/home/nzinfo/worktrees/opt-fmt-f`
  (branch opt-fmt-f @ f10a5c5): accelerate the exact formatter's
  fixed-notation path (the 97.9% fmt_f_into hot spot) with a provably
  exact fast path (Grisu-class integer computation + bignum fallback),
  byte-exactness as the non-negotiable law, full 5-format sweeps for all
  7 engines as the fence.  Runs IN PARALLEL with the circo-xlabel-fix
  branch (2 concurrent implementers, within the max-3 ruling).
- 2026-10-17 **THE CIRCO EVALUATION NUMBER (the fast tier delivered)**:
  htmltables-m **ratio_perf 17.46** (ours 11935 ms vs ref 684 ms), TOTAL
  14.80 > 2.0 → the ceiling check correctly refused (no BASELINE row;
  append-only hygiene held).  **The profile: 97.92% of cycles in
  `render::fmt::fmt_f_into`** — NOT the circogen layout.  circo's output
  shape on this file (huge coordinates + thousands of html-table numeric
  fields) drives the exact glibc `%.*f` transcription into its
  bignum worst path; dot never hits it (0.73 TOTAL).  **The optimization
  phase's first target = accelerate the exact formatter's fixed-notation
  path inside the byte-exactness law** (the layout itself is ~2% of the
  run).  The heavy 7-file pass is DEFERRED until after that fix — measuring
  pre-optimization monsters burns a day for numbers that must be re-taken.
  The officials-sup unit now runs ENGINES="fdp sfdp" (circo re-queues
  post-optimization).  Fast-tier log: /tmp/officials-circo-fast.log.
- 2026-10-17 **officials supervisor v3 — systemd user unit** — the
  10-16 setsid supervisor (ENGINES="circo fdp" then widened to
  "circo fdp sfdp") + its in-flight circo harness DIED with the
  overnight session interruption (not a reboot — the detached tree
  was reaped at teardown; ~11h of precondition progress lost, still
  pre-BASELINE).  Relaunched as `systemd-run --user
  --unit=officials-sup` (ENGINES="circo fdp sfdp") — a transient
  user unit survives session teardowns and harness restarts;
  liveness = `systemctl --user status officials-sup`, NOT `pgrep -f`
  (the pattern matches the polling shell's own wrapper command line
  — the false-positive class this incident exposed).
- closed 2026-10-08: W7 fdp implementer (residue @ 92a3af3), W7
  witness (PASS, ledger #49), sfdp distill (spec + rulings @
  e6d06b0), W8 implementer #1 (died at the 429 wall mid-plugin-
  wiring; WIP inherited by the fresh dispatch).
- 2026-10-20 **PRODUCTION GATE RE-DISPATCHED (the 10-18 dispatch died
  with the session teardown before any checker wrote a report)** — three
  checkers running in parallel, each in its own worktree at d124434:
  Checker J (mutation self-test) `gate-j`
  agent-cbdb446e-b63c-4a87-a928-99bee8a26e07 in
  /home/nzinfo/worktrees/gate-j; Checker A (semantics) `gate-a`
  agent-a459f8d7-e555-4854-ad2f-4d5b5159f2dc in
  /home/nzinfo/worktrees/gate-a; Checker B (obedience) `gate-b`
  agent-a382df52-5396-4c5b-be88-07ca152e8373 in
  /home/nzinfo/worktrees/gate-b (new branch gate-b-readout).  Reports
  land as GATE-{A,B,J}-REPORT.md in each worktree; the controller
  verifies every finding first-hand before the gate report.
- 2026-10-20 **PRODUCTION GATE COMPLETE (controller-run; the three
  dispatched checkers all died on provider 429 before writing a report)**
  — the controller executed the three protocols itself and verified every
  finding first-hand.  Checker J: 15 mutations; 8 caught (M01-M04, M08,
  M12-M14), 2 refuted (M06 is an equivalent mutation - the rank in-edge
  scan's early return is order-independent; M15 is caught by
  `cgraph_model` under the full battery, the first harness only compared
  `-Tdot`), 1 harness error (M09's text is the `-Glayout=` site, not
  `-K`), 5 real gate holes closed with fail-on-BASE pins:
  `parser::header_keywords_are_case_insensitive` (M05),
  `position::gate_tests::c_round_is_half_away_from_zero` (M07),
  `cli::glayout_unknown_engine_reports_the_layout_type_and_writes_nothing`
  (M09), `pack::gate_tests::compute_step_counts_the_margin_on_both_sides`
  (M10), `mincross::gate_tests::ordercmpf_sorts_ascending` (M11).
  Checker A: 160 random graphs x 8 engines x 4 formats = 5 120 legs;
  1 212 mismatches triaged (680 rc 0/0 + 312 rc 1/1 geometry residue,
  132 P24 boundaries, 72 C-fails/port-succeeds, 16 reference SIGABRTs);
  the geometry class is sub-point (median 0.06 pt, ~0.5 pt observed) and
  corpus-invisible.  Seven real defects fixed: node `ND_xlabel` wiring in
  neato/sfdp (utils.c:427-455, postproc.c:405-587), HTML-like xlabel via
  `text::make_node_xlabel`, cluster bgcolor inheritance (emit.c:3777-3947),
  `conc.rs` `rebuild_vlists` NULL-sentinel bounds (conc.c:160-188), the
  wasm parse-thread cfg split, fdp's `GD_has_labels` OR (postproc.c:405),
  and two fake gates made loud (RULEBOOK 7.6: `parser`'s oracle pin,
  `lexer_c`'s deep sweep).  Checker B: no unsafe, no runtime deps, no
  thread/time in output paths (the transcribed clock corner excepted), all
  HashMap/HashSet sites lookup/membership/count-only, float text only via
  `render::fmt`, the no-oracle ignored run fails everywhere it should,
  360-commit history audit found no weakened test (4 net-assert-loss
  commits all stronger rewrites), 8 ledger claims reproduced, two
  assert-free scratch test modules removed.  Docs:
  `docs/specs/2026-10-20-production-gate-report.md`; README's stale M0
  status/known-gaps replaced by the final deviation list.  Final battery:
  release + `--ignored` green, debug 238 passed, sweep 3 987/4 000 + 5
  CRASH_FOR_CRASH + 8 DEV-004 + 0, cross_validate 247 comparisons at
  epsilon = 0, clippy 0, wasm builds.  The 生产可用 verdict is the user's.

- 2026-10-21 **POST-GATE RESIDUAL WAVE (neato/fdp/sfdp)** — the
  residual-defect hunt on top of `4b79dcc`, contract unchanged (byte
  exact vs the pinned reference).  Closed: (R1) neato's pack shift now
  moves `ND_pos` (inches) as well as `ND_coord` — C's `shiftGraphs`
  (pack.c:1060-1065) moves both and `addCluster`'s `compute_bb`
  (utils.c:650) reads `72*ND_pos`, so the ~2^-47 round-trip residue is
  load-bearing (g143's cluster LLx); (R2) sfdp's pre-abort stderr —
  `agerrorf`/`agwarningf` print at raise time, so the sink now prints
  eagerly and counts only (g099's prism warning, g111's bad label
  format); (R3) fdp's port release — `agdelete(cg,n)` frees the port
  chunk between sibling recursions and `freeDerivedGraph` must skip it
  (per-port free + `deleted_ports` filter); (R4) fdp no longer re-runs
  `common_init_node` from `RouterTables::build` (the duplicate bad
  label format).  Residual: **4 / 5 120** — fdp g027 (svg/dot/plain)
  and fdp g047 (dot), both the 0x70 heap-address shadow's cluster-level
  ordering: `initPositions` averages positioned neighbours in
  `agfstedge` order, the shadow's derived-node addresses order the
  edges differently than the reference, and 300 tLayout iterations
  amplify the few-ULP difference into the cluster `bb` residue
  (`-1.5987e-14` vs `0`).  The `agclose(dg)` dict-chunk free was
  measured as a candidate fix: it closes g047 but opens g092 (three
  legs) and no chunk count 0/2/4/6/8 satisfies both, so the model is
  left unchanged rather than trading one witness for three.  Report:
  `docs/specs/2026-10-21-residual-wave-report.md`.  Battery: sweep
  3 987/4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004 + 0; random differential
  4/5 120; debug 497 passed; release + `--ignored` (194) green; clippy
  0; wasm builds.
- 2026-10-22 **REBUILD-STDERR WAVE** — follow-up on the residual wave
  (`9dc42f0`), contract unchanged.  Closed (R5): `RouterTables::build_silent`
  muted the sink but not the record-label arm's raise-time
  `crate::common::err_stderr` (shapes.c:3682 → `agerrorf` writes at once), so
  every rebuild repeated the `bad label format` line — `fdp g047` printed
  four where the reference prints two.  A thread-local `SilentGuard` in
  `layout/support/nodeinit.rs` gates the eager print; `build_silent` holds it.
  Correction to the R3 entry: `agdelete(cg, n)` (layout.c:847-848) does
  **not** free the port's `Agnode_t` — `cg` is a `findCComp` component
  subgraph, and `agdelnode` (node.c:198-212) frees only when `g == agroot(g)`.
  An instrumented rebuild of the reference (source restored, `dot_static`
  byte-identical to the pinned copy again) shows the six `agdelete` calls
  followed by `freeDerivedGraph`'s `agclose` releasing all nine derived nodes
  in creation order.  Re-ordering the port's release to match regresses
  twelve legs (`g036/g071/g091/g092` x svg/dot/plain) and was reverted; the
  pre-wave stream stays and the gap is documented as a model limitation.
  Residual unchanged in substance: `fdp g027` (svg/dot/plain) and
  `fdp dot g047`, both the 0x70 shadow.  Root cause now pinned: the seven
  recycled chunks at the second sibling's derive are `findCComp`'s
  component-subgraph dicts (allocated by `agsubg` right after the derived
  nodes, freed by `agclose` before the node chunks, popped LIFO by the next
  `agopen` + `mkDeriveNode`); the port models `agopen` but neither `agsubg`
  nor its release, so the ports land on the wrong side of `n3` and three
  edge directions flip (C: `n3 -> p5` out, `p3 -> n3` / `p4 -> n3` in).  For
  `g027` the same flip hits the intra-cluster edge `n13 -> n11` and changes
  the layout structurally.  Measured-and-reverted candidates:
  `agclose(dg)`'s eight dict frees (breaks `g092`), creation-order node
  release (breaks four graphs), a component-subgraph dict model (breaks
  `g036`).  Report: `docs/specs/2026-10-22-rebuild-stderr-report.md`.
  Battery: release + `--ignored` green, clippy 0, wasm builds, `gate-fdp`
  4/640 (stdout), `gate-all` 3/5 120 (g047 now byte-equal on stderr and both
  sides exit 1).
- 2026-10-22 **ARROW-LENGTH WAVE** — the last loud refusal on the plain
  renderer's routed edges.  `plain.rs` carried an M0 reduction of
  `arrow_length` that knew only `normal` and the `gap` sentinel and returned
  `NaN` for everything else (the caller turned that into `arrow type is not
  ported`), so `arrowhead=dot|vee|box|crow|tee|diamond|odot|…` refused on
  `-Tplain`/`-Tdot`; `inv` also clipped silently wrong because the local
  `arrow_normal_length` hard-coded `overlap_at_base`.  Replaced with the
  shared transcription already in `common/spline.rs` (the full
  `Arrowtypes[]` walk: `normal`, `crow`, `tee` with its
  `polygon_extend_over_polyline` double-count, `box`/`curve` `penwidth/2`,
  `dot` `penwidth`, `diamond`'s `2*full_length`, and the `ARR_MOD_INV`
  `overlap_at_tip` arm), and the local flattened name table with
  `common::spline::arrow_flags_warned` — so `vee`, `pen`, `icurve`,
  `invempty`, `ediamond`, `ltee`/`rtee`/`lcrow`/`rcrow`, `halfopen` and
  the deprecated `empty`/`mpty` spellings all resolve, `dir` is matched
  case-sensitively like C's `streq`, and an unknown spelling prints C's
  `Warning: Arrow type "…" unknown - ignoring` on stderr (the same
  `warn_stderr` the `-Tsvg` path uses) instead of refusing.  Verified:
  1 280 legs (nop1/nop2 × plain/dot/svg/gv/canon × 32 spellings ×
  head/tail/both/self) byte-identical in stdout, stderr and rc; 270-leg and
  1 220-leg penwidth/arrowsize sweeps identical except `crow`+`penwidth=0`,
  where the reference dies on `full_base_width > 0` (arrows.c:1353, SIGABRT
  — a Graphviz crash, out of contract; the port renders and the pin records
  the reference's shape).  Corpus: nop sweep unchanged at 924/1 000 (its 76
  legs are the pre-existing `rects`/cluster/xlabel boundaries), 8-engine
  sweep 3 987/4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `nop_clips_every_arrow_type`, `nop_inv_arrow_uses_the_tip_overlap`,
  `nop_unknown_arrow_name_warns_and_renders`,
  `nop_crow_penwidth_zero_is_a_reference_abort`.
- 2026-10-22 **NOP ADJUST WAVE** — `adjustNodes` (adjust.c:999) was a loud
  refusal on the plain renderer and a silent divergence on the emit path.
  `init_nop(g, 1)` reaches it only under `Nop == 1` with no background
  (neatoinit.c:539), after the edge scan and before `compute_bb`, and
  `removeOverlapWith` runs `normalize` + `simpleScale` *before* the mode is
  consulted (adjust.c:905-907) — so `-Knop1 -Gnormalize=45` was silently
  wrong (no refusal, different page) and `-Gscale=2` refused.  The whole
  family was already ported for the placed engines
  (`layout/neato/adjust.rs`, W5); `plain::build` now calls the same
  `adjust_nodes` with rows built from the model (width/height in inches,
  `NodeShape` from the node's `PolyInfo`/`Field`, `|edgelabel|` names,
  `first_out_edge` for `normalize`), prints the mode diagnostics eagerly
  through `warn_stderr`/`err_stderr` (C raises them at parse time) and
  writes the moved positions back into `ND_pos`.  `PolyInfo` gained
  `regular` (`poly->regular`, shapes.c:1953/:3170) for `makePoly`'s CIRCLE
  kind.  Closed: `overlap=true|false|voronoi|scale|compress|scalexy|ipsep|
  oscale`, `prism` (warn + rebind to voronoi), unknown spellings (warn +
  use false), `normalize`, `scale`, `sep`/`esep`/`voro_margin`.  Still
  loud: `overlap=vpsc` and the eight `ortho*`/`portho*` modes (the W5c
  solvers, the same boundary the placed engines carry).  The emit-side
  `-Tsvg` path builds its own rows and has no solver copy, so it now refuses
  any adjusting attribute (`overlap` non-default, `normalize`, `scale`)
  instead of silently drawing the unadjusted page — gated on the layout
  having placed, because `init_nop` returns before the adjust on a missing
  `pos` and C still renders that failure page.  Verified: 308/312 random
  overlap legs (4 = C's own `inf` coordinates, caught by the existing
  non-finite guard, and one reference SIGABRT on `scalexy`), 72-leg
  engine×format×mode edge matrix (one-node early return, failed layout,
  nop2 inertness, prism warnings), nop sweep unchanged at 924/1 000 and the
  8-engine sweep at 3 987/4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `nop1_applies_the_overlap_adjustment`, `nop1_applies_normalize_and_scale`,
  `nop2_ignores_the_adjustment`, `nop1_overlap_warnings_follow_the_c_order`,
  `nop_svg_refuses_the_adjustment`.
- 2026-10-23 **ASPECT-RATIO WAVE** — `_neato_set_aspect`
  (neatosplines.c:1019-1102) was a loud refusal on `-Tplain`/`-Tdot`
  (`ratio scaling is not ported`) and a *silent* divergence everywhere else:
  `-Tsvg` ignored `ratio` entirely, and `notranslate` was ignored by the
  emit path too (probed: `-Knop1 -Tsvg -Gnotranslate=true` shifted the page
  by the bb LL where C keeps the origin).  `init_nop(g, 1)` runs the aspect
  for BOTH nop levels (only the later spline decision looks at `Nop`), after
  `compute_bb` and before `spline_edges0`.  Closed on the plain model
  (`nop_set_aspect` + the extracted `ratio_kind`/`size_pt` helpers) and on
  the emit rows (`rich::nop_aspect`, `rich::nop_translate`, with the outer
  translate now gated on `notranslate`).  Details that had to be matched:
  `setRatio`'s case-sensitive `streq` spellings and `atof > 0` test;
  `getdoubles2ptf`'s `sscanf("%lf,%lf%c")` with its single-value fallback
  (so `size="4,abc"` is 4×4, not "no size"); `R_FILL`'s two-axis stretch
  rule; `R_AUTO`/`R_COMPRESS` returning only `translated`; the aspect's own
  `neato_translate` that ignores `notranslate`.  `didShift` also drives
  `freeEdgeInfo` (neatoinit.c:578-582): a ratio shift throws away every
  user edge spline and re-routes it.  `freeEdgeInfo` calls
  `free_label(ED_label(e))` WITHOUT clearing the pointer, so the label's
  `scaleEdge`-scaled position and `set` survive in the dangling block and
  `attach_attrs` prints them — the port keeps the label and drops only the
  spline.  `scaleEdge`'s spline arm is unobservable (any `ED_spl` there
  implies `posEdges != NoEdges`, so it is freed right after).  Verified:
  156-leg corpus-free ratio matrix (nop1/nop2 × plain/dot × 13 ratio/size
  spellings × 3 graph shapes), 100-leg cluster/label/format matrix
  (plain/dot/svg/gv/canon × `-y` × `notranslate`), 216-leg mixed matrix —
  all byte-identical in stdout, stderr and rc; the only diffs are the
  pre-existing `-Tplain-ext` stub and the DEV-012 cluster/xlabel and P24
  overlap refusals on the emit path.  The reference SIGSEGVs on
  `-Tplain`/`-Tplain-ext`/`-Tsvg` for a nop2 graph combining a user spline,
  an edge label and a ratio shift (use-after-free of the freed label's
  `text` field) — a Graphviz crash, out of the byte contract; the port
  renders and the pin records the reference's shape.  Corpus: nop sweep
  unchanged at 924/1 000, 8-engine sweep unchanged at 3 987/4 000 +
  5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `nop_applies_the_ratio_aspect`,
  `nop_ratio_drops_the_user_spline_but_keeps_the_label`,
  `nop_notranslate_is_gated_but_the_aspect_translate_is_not`,
  `nop_ratio_with_a_user_spline_label_is_a_reference_crash`.
- 2026-10-23 **ROOT-LABEL / RECORD-RECTS WAVE** - the root graph label was
  a loud refusal on `-Tsvg` and absent from the nop emit walk entirely:
  `do_graph_label` (input.c:830-874) builds `GD_label(root)` in
  `init_graph`, before the engine, and `gv_postprocess` (postproc.c:617-660)
  pads its dimen (`XPAD += 4*GAP`, `YPAD += 2*GAP`, GAP = 4), grows
  `GD_bb` (TOP adds to `UR.y`, otherwise `LL.y` loses it; a wider label
  centres both x edges) and calls `place_root_label` (postproc.c:180-200).
  Closed on the plain model (`make_graph_label` + `gv_postprocess` via the
  shared `common::postproc::grow_bb_for_root_label`/`place_root_label_pos`)
  and on the emit rows (`rich::root_label_side` + `rich::graph_label_prims`,
  the latter extracted from `from_graph_post_dot` so both pipelines draw the
  same prefix).  Two order details: the root's metrics notice precedes every
  node label's (`note_graph_label_metrics` now runs at the top of
  `layout::nop::nop`, standing in for `init_graph`), and the ROOT defaults
  to `LABEL_AT_BOTTOM` with case-sensitive `t`/`l`/`r` tests.
  A failed `init_nop` returns before `gv_postprocess`, so C still draws the
  label at its calloc'd (0,0) on the degenerate page - the port does the same
  and the `-Tsvg` refusals for `headlabel`/`taillabel`, `xlabel` and
  registered clusters are now gated on the layout having placed, which also
  fixes `honda-tokoro.gv`/`oldarrows.gv` (failure pages, previously
  refused).  `rec_attach_bb`'s `set_record_rects` (output.c:213-227) had
  already landed with the same wave: each record field's
  `rects="%.5g,%.5g,%.5g,%.5g"` from `f->b + ND_coord`.  Verified:
  140-leg label matrix (nop1/nop2 x plain/dot/gv/canon/svg x 14
  label/labelloc/labeljust/fontsize/fontname/escape/HTML spellings), 112-leg
  plain-only rerun, and the corpus legs that used to differ.  Corpus: nop
  sweep 924 -> 984 (root label) -> 998/1 000 with the two `Latin1.gv -Tplain`
  legs named DEV-004 (the reference prints freed-buffer bytes: 5 runs, 5
  md5s, now listed for `nop1`/`nop2` too); 8-engine sweep unchanged at
  3 987/4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `nop_places_the_root_graph_label`,
  `graph_label_metrics_warning_precedes_node_labels`,
  `nop_attach_emits_record_rects`,
  `nop_failure_page_still_draws_the_root_label`.
- 2026-10-23 **XLABEL WAVE** - DEV-012's xlabel half is closed on both nop
  pipelines.  `addXLabels` (postproc.c:399-583) was unported: `-Tsvg`
  refused any `xlabel`, the nop `-Tdot` attach refused the edge leg, and
  the plain model had no edge `xlabel` record at all.  Ported: the object
  array in C's interleaved order (node box, then the node's `xlabel`
  attached to it, then per out-edge `ED_label` and `ED_xlabel` - a set
  label as its own obstacle, an unset one as a zero-size anchor at
  `edgeMidpoint` when `HAVE_EDGE` holds), the shared
  `common::xlabel::place_labels` solver, the centre write-back and
  `addLabelBB` growth, and `forcelabels`.  `rich::place_nop_xlabels`
  replaces the older edge-label-only `rich::add_xlabels` (whose placer box
  started at `f64::MIN` instead of `-f64::MAX` and which had no node leg);
  `plain::add_xlabels` gained the `ED_xlabel` arm, `EdgeGeom` the
  `xlabel` record (same `initFontEdgeAttr` font as the label, made after
  it), `publish_nop_geometry` the `edge_xlabel_pos` row and the
  `-Tdot` refusal dropped `xlabel` (head/tail labels stay loud).  The
  emit-side spline pass is now gated on `edge_type`, so `splines=none`
  draws no edges and a non-`line` spelling is a loud boundary instead of a
  silent straight-line page.  Verified: 100-leg matrix (nop1/nop2 x
  plain/dot/svg/gv/canon x node/edge/HTML xlabels, `forcelabels=false`,
  `label`+`lp`, `splines=none`, self loops, both directions) byte-identical
  in stdout, stderr and rc; corpus nop sweep unchanged at 998/1 000 (2
  DEV-004), 8-engine sweep unchanged at 3 987/4 000 + 5 CRASH_FOR_CRASH +
  8 DEV-004 + 0.  Pins: `nop_places_node_and_edge_xlabels`,
  `nop_head_and_tail_labels_are_refused_loudly` (replacing the old
  `nop_xlabel_placement_is_refused_loudly`).
- 2026-10-23 **PLAIN-EXT WAVE** - `-Tplain-ext` was `Format::Other` (a loud
  "not implemented" boundary) although C's writer is the same function with
  one flag: `write_plain(job, g, job, true)` (output.c:129).  The only
  difference is `writenodeandport` (output.c:110-127): `-Tplain` passes
  empty ports, `-Tplain-ext` the raw `agget(e,"tailport")`/
  `agget(e,"headport")` values, appended as `name:port` after
  `agstrcanon`.  `Format::PlainExt` now routes to
  `render_plain(..., ext)`; the two `nop_c` pins that used `plain-ext`
  as the stub probe (`stub_formats_fail_loudly`, the `-o` empty-file leg)
  moved to `-Tps`.  Verified: 7-leg x 4-engine matrix (nop1/nop2/dot/neato;
  no port, both ports, `n:s`/`s:n`, empty port, record port, labels,
  self loop) and the whole corpus x nop1/nop2/dot (297/300 - the three
  diffs are `Latin1.gv`'s DEV-004 freed-buffer label bytes).  Pin:
  `plain_ext_appends_the_endpoint_ports`.
- 2026-10-23 **CLUSTER WAVE** - DEV-012's remaining nop half is closed: a
  registered cluster draws on both nop pipelines.  `nop_init_graphs`
  (neatoinit.c:448-495) was ported only far enough to fold the declared
  `bb` into `compute_bb`; the emit walk had no cluster leg (`-Tsvg`
  refused the whole page) and the `-Tdot` attach had no
  `lp`/`lwidth`/`lheight` rows.  Ported: `common::cluster` (the
  `is_a_cluster` + `chkBB` + `dfs` walk, shared with the engine because
  `layout::nop` must print the per-cluster `do_graph_label` font-metrics
  notice between the node records and `nop_init_edges`);
  `make_cluster_label` on both pipelines (the subgraph's OWN `label` - a
  root label set after the subgraph does not reach it - its own font, TOP by
  default, `labelloc`/`labeljust`); the `lp` arm; `place_graph_label`
  (postproc.c:734-759) with the PAD'd dimen `do_graph_label` stored in
  `GD_border`; `translateG`/`scaleBB` over the boxes and set labels;
  `addClusterObj` (postproc.c:371-386) as xlabel obstacles in post-order;
  `emit_clusters` via the shared `emit_cluster_prefix` (the tree code
  lifted out of the dot path) and the `rec_attach_bb` label rows.  Two
  latent bugs surfaced and were fixed: `compute_bb` (utils.c:698-700) must
  fold a SET root graph label into the page, and `gv_postprocess` must skip
  the growth/placement for it - so a root `lp` is now honoured
  (`nop_init_graphs`'s root arm, neatoinit.c:483-488) instead of being
  silently overridden, and `translateG`/`scaleBB` move the root label
  with the drawing.  `chkBB` now uses C's `sscanf("%lf,...")` comma
  grammar (`common::strconv::c_scan_lf_pair`, no whitespace skip before the
  literal comma), which also tightens the edge/graph `lp` reads.  Verified:
  120-leg matrix (nop1/nop2 x svg/dot/plain x 20 cluster cases:
  label/labelloc/labeljust/lp/fontsize/HTML/filled/peripheries/nested/
  hoisted/unregistered/no-bb/bb-swap/bb-junk/root-lp/cluster-lp-outside/
  xlabel/ratio/size/notranslate/escape) plus 240 more legs over
  gv/canon/plain-ext and `-y`, all byte-identical in stdout, stderr and rc;
  corpus nop sweep unchanged at 998/1 000 (2 DEV-004), 8-engine sweep
  unchanged at 3 987/4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `nop_draws_registered_clusters`, `nop_cluster_labels_enter_the_attach`,
  `nop_root_lp_places_the_graph_label`,
  `nop_cluster_label_metrics_follow_the_node_records`,
  `nop_cluster_labels_are_xlabel_obstacles` (replacing
  `nop_cluster_geometry_is_refused_loudly`).  Remaining in DEV-012: cluster
  `style=radial|striped|rounded` fills and edge
  `headlabel`/`taillabel`.
- 2026-10-23 **PORT-LABEL WAVE** - DEV-012's edge `headlabel`/`taillabel`
  half is closed on the nop family, on both pipelines.  Ported: the
  `ED_head_label`/`ED_tail_label` records through `initFontLabelEdgeAttr`
  (utils.c:464-471, :532-545); `makePortLabels` (splines.c:1203-1218) +
  `place_portlabel` (splines.c:1314-1364) at every C call site - the
  straight-edge class loop and its single-edge arm (routespl.c:1038), the
  per-member self-arc call (neatosplines.c:229/241) and the reused user
  spline (neatosplines.c:655) - all gated on the spline pass running at all
  (`posEdges != AllEdges`, neatoinit.c:578-582); `addXLabels`' head/tail legs
  (postproc.c:509-535), which turn the rest into solver slots anchored on
  `edgeTailpoint`/`edgeHeadpoint` (postproc.c:243-279) and a SET record into
  an obstacle, in C's label/tail/head/xlabel object order; `compute_bb`'s
  utils.c:672-679 arms; `translateE` (neatosplines.c:954-978) and
  `scaleEdge`'s endpoint-displacement arms (neatosplines.c:857-905, `Nop >
  1`); `set_label` for `head_lp`/`tail_lp` (neatoinit.c:334-341); the
  `head_lp`/`tail_lp` attach rows (output.c:387-396 - printed whenever the
  record EXISTS, unlike the `set`-gated `xlp`) and the emit draw.  Two
  adjacent gaps surfaced and were fixed: the input `xlp` was ignored
  (`set_label` only ran for `lp`, so a nop2 `xlp` echoed the raw attribute
  instead of the translated position), and `\L` never substituted for the
  exterior records or the node `xlabel` - C's `strdup_and_subst_obj0` reads
  `ED_label`/`ND_label`'s text when the record already exists
  (labels.c:302-329), which the port always passed `None` for.  Verified:
  388 probe legs (18 label shapes x nop1/nop2 x svg/dot/plain/plain-ext/
  gv/canon, `-y` included: HTML, `\L`, `labelfont*`, empty and junk
  attribute values, self loops, parallels, clusters, edge defaults,
  `splines=none`, failed layout, size/ratio) - 385 byte-identical in
  stdout, stderr and rc; the other three are the pre-existing C freed-label
  crash class (`ratio=fill` + a SET exterior label: `freeEdgeInfo` frees the
  record, `addXLabels`/emit then read it, SIGSEGV - the same UB a SET main
  `lp` already triggers), which the port renders instead.  Corpus nop sweep
  unchanged at 998/1 000 (2 DEV-004), 8-engine sweep unchanged at 3 987/
  4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `nop_places_head_and_tail_labels`, `nop_port_labels_follow_labelangle`,
  `nop_head_lp_sets_the_exterior_labels`,
  `nop_port_labels_are_xlabel_obstacles` (replacing
  `nop_head_and_tail_labels_are_refused_loudly`).

- 2026-10-23 **CLUSTER-STYLE WAVE** - DEV-012's last draw residue is closed:
  cluster `style=rounded|striped|radial` render on both pipelines.  Ported
  `checkClusterStyle`'s word handling (emit.c:367-409: `filled` stays in the
  renderer list, `radial` also sets the fill, `striped`/`rounded` are removed)
  and emit.c:3867-3918's three arms: `rounded` -> `round_corners` over C's AF
  corner order (LL, LR, UR, UL) gated on `doPerim || filled`, the pen forced
  transparent when no periphery draws; `striped` -> `stripedBox`
  (emit.c:595-641: `parseSegs`, the `THIN_LINE` 0.5 penwidth clamp, each stripe
  polygon advancing `pts[0].x`/`pts[3].x` and the last one closing on the box
  edge) followed by the unfilled `gvrender_box` at the object's own penwidth;
  `radial` without a color list is the plain filled box C draws (the
  `RGRADIENT` arm needs a real gradient, which stays unported and is refused
  loudly like every other gradient fill).  `parseSegs` was rewritten to C's
  full contract - a faithful `tok` clone (a leading empty token is kept, runs
  of `:` skipped, a trailing `:` yields one), the remainder distributed into
  the zero-length slots or the last segment, trailing-zero trimming, the
  process-wide `once` flag both messages share, and `findStopColor`'s
  `rv != 0 -> false` - and `stripedBox`'s status drives C's `agerr(AGPREV,
  "in cluster %s\n")` continuation: an ERROR for a malformed `;` value (output
  written, exit 1) and a glued tail on the oversize warning.  Two adjacent
  bugs fixed: `peripheries` now reads through `late_int`'s default/0 clamp (a
  `peripheries="junk"` cluster drew with a transparent pen, and a negative one
  still drew a box), and the fill/pen resolve only where C calls
  `gvrender_set_fillcolor`/`gvrender_set_pencolor`, so a striped cluster no
  longer warns `<color> is not a known color` about the raw list.  Verified:
  714 probe legs (34 style shapes x nop1/nop2 x svg/dot/plain/plain-ext/gv/
  canon = 408; 15 nesting/scheme/peripheries/alpha files x 2 engines x 6
  formats = 180; 15 files x `-y`/`size`/`ratio`/`rotate` = 90; 6 real-layout
  files x 6 formats = 36), 699 byte-identical in
  stdout+stderr+rc; the other 15 differ only in the emit-diagnostics gap now
  recorded as DEV-013.  Corpus nop sweep unchanged at 998/1 000 (2 DEV-004),
  8-engine sweep unchanged at 3 987/4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004 + 0.
  Pins: `nop_cluster_styles_draw`.

- 2026-10-23 **VIEWPORT WAVE** - `init_job_viewport`'s `viewport` attribute
  (emit.c:3394-3416) is ported on both render pipelines and both nop levels.
  The sscanf forms go through `render::viewport_override`, which now takes
  the `size` fit's Z as the default (C's sscanf keeps the value it did not
  assign), and `scan_lf` now delegates to `common::strconv::c_strtod` so
  `inf`/`nan`/hex spellings convert like C.  `paginate_view` takes the
  resolved (view, zoom, focus): the default view is the padded span x the
  fit and the focus the *unpadded* bb's center, and the clip derives its UR
  from the LL (`LL + pageSize`, emit.c:1552-1565) - the spelling that makes
  the inf/nan page bytes match.  `-Tplain`'s `graph` line keeps the fit's Z
  when the viewport does not override it (`apply_job_zoom` passes
  `model.zoom`).  Both P24 refusals ("the viewport attribute's page
  transform is not implemented") are gone.  Verified: 4 188 probe legs
  (3 graphs x 18 viewport spellings x nop1/nop2 x
  svg/plain/plain-ext/dot/gv/canon, plus the dot engine and
  `size`/`ratio`/`rotate`/`margin`/`center`/`dpi`/`pad`/`page`
  combinations) all byte-identical in stdout+stderr+rc.  Corpus nop sweep
  unchanged at 998/1 000 (2 DEV-004), 8-engine sweep unchanged at 3 987/
  4 000 + 5 CRASH_FOR_CRASH + 8 DEV-004 + 0.  Pins:
  `nop_viewport_transforms_the_page` (svg_c's
  `scale_and_viewport_fitting_is_a_boundary` now asserts the oracle's page
  instead of the refusal).

- 2026-10-28 **STYLE / EDGE-GATE / POLYGON-RING WAVE** - the last
  layout-family divergences driven by the style surface and the derived-graph
  geometry.  `parse_style` (emit.c:4010-4070) + `style_token`
  (emit.c:3974-3999) now follow C's token grammar exactly: whitespace is NOT
  a delimiter (`is_style_delim` is only `(`, `)`, `,`, `\0`), so
  `style="filled rounded"` is ONE unknown word that warns whole and fills
  nothing; parenthesised text lands in the NUL-separated buffer but never in
  the word list; the three malformed-list errors (`nesting not allowed in
  style: %s`, `unmatched ')' in style: %s`, `unmatched '(' in style: %s`)
  and the `truncating style '%s'` cap at FUNLIMIT-1 = 63 words are
  reproduced verbatim.  A node's error prints TWICE - once from
  `emit_node`'s own parse before the `invis` short-circuit (emit.c:1816-1821)
  and once from `checkStyle`'s (shapes.c:476) - and the second one only
  exists where C calls `stylenode`: `poly_gencode` (shapes.c:2953) and
  `record_gencode`/`gen_fields` (:3882), never `point_gencode` (:3255) or
  `epsf_gencode` (:4003).  The pen-word warning
  (`gvrender_set_style: unsupported style %s - ignoring`, gvrender.c:481-518,
  with `setlinewidth` walking past its NUL into the next buffer string and
  `atof`-ing it) is gated the same way, and the whole edge-side style and
  colour resolution now sits inside C's `ED_spl(e)` gates: the style warning
  under `if (styles && ED_spl(e))` (emit.c:2725-2726) and `emit_edge_graphics`
  entire body under `if (ED_spl(e))` (emit.c:2364), so an unrouted edge never
  resolves `color`/`fillcolor`/`colorscheme` and never warns about an unknown
  colour.  Beyond the style surface the wave closes five layout gaps:
  `star`/`cylinder` now reach `poly_init`'s `pd->size_gen` arm
  (shapes.c:2075-2078) in `-Tplain` and in the neato family, so their
  bounding boxes stop being the plain ellipse box; twopi/circo's polyline arm
  draws each equivalence-class MEMBER from its own `ED_path` instead of the
  representative's (neatosplines.c:690-700); `State = GVSPLINES` is set only
  at `spline_edges_`' tail (:775), so `splines=none` returns at :805 before
  `translate_drawing`'s `map_edge` and the `lost %s %s edge` diagnostic
  (postproc.c:98-106) never fires; `-Gname=value` writes the PROTO-graph dict
  (input.c:190) and therefore reaches every derived graph as a default while
  an in-source `graph [name=value]` only sets the root object's own value
  (the only other route is `copyAttr`, layout.c:356-370) - circo's multi-CC
  `adjustNodes(sg)` (adjust.c:999-1002, circularinit.c:213) reads the derived
  dict, so `-Goverlap=prism` adjusts and warns there while the file's
  `overlap=prism` does not, and its NULL `ND_shape` images reproduce the
  reference's SIGSEGV crash-for-crash.  Two more, found by the closing fuzz:
  `makeAddPoly`/`makePoly` read `poly->vertices[0..poly->sides]`
  (poly.c:153/:225) - ring 0 of the periphery-major table, which carries an
  EXTRA outline ring at `sides * peripheries` whenever `penwidth > 0`
  (shapes.c:2168-2175), so taking the whole vector turned that outline into
  eight more polygon sides and inflated the voronoi bbox (the legacy
  `overlap=false` -> `adjustMode[1]` mapping, adjust.c:775-790, is AM_VOR in a
  build without GTS+SFDP, so the polygon voronoi runs even for
  `overlap=false`); and `setRatio` records the numeric target in
  `GD_drawing->ratio` (input.c:586-590) which `_neato_set_aspect`'s R_VALUE
  arm divides by (neatosplines.c:1062-1070) - fdp passed `ratio: None` and
  silently kept the natural aspect.  The wave also lands the PORT-LABEL
  WAVE's code (its rulebook row was already written): `common_init_edge`'s
  four label records are built once by `init_edges` and ride
  `RouterTables::edge_labels` into every neato-family PostState,
  `head_lp`/`tail_lp` emit the RECORD's post-`gv_postprocess` pos
  (output.c:387-396), `compute_bb` folds all three edge-label boxes
  (utils.c:674-682), and `GD_has_labels`' HEAD/TAIL bits ride the records'
  existence (utils.c:537-548); plus `Diagnostics::flush_stderr` now returns
  the flushed max level with `flush_stderr_keep_level` re-recording it
  count-only (C's `agerrors` never forgets a level), `fdp_layout_body`
  reports its failure so the pre-layout attach surface (zero `ND_coord`,
  init `width`/`height`, `bb="0,0,0,0"`) is emitted like C's, and fdp's
  xLayout copy-back is unconditional (`moved` is removeOverlapWith's return
  value, not a write-back gate - C's arms write `ND_pos` in place).
  Verified: 4 500 fuzz legs (seeds 0-90 x 10 engines x 5 formats) byte
  identical in stdout+stderr+rc, 0 bad; the targeted probes unchanged
  (84 style legs, 280 attr, 1 040 overlap with 30 reference crashes, 336
  margin, 60 failure, 640 in-source-attr, 40 `-G`-vs-file); corpus sweep
  4 985/5 000 byte-identical + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0 failures;
  `cargo test`, `cargo test --release`, `cargo test -- --ignored` and
  `cargo clippy --all-targets` clean.  Pins:
  `polygon_ring_zero_is_poly_sides`, `numeric_ratio_scales_the_box`, and
  `portlabel_c.rs`'s three.

- 2026-10-28 **CLIP-PENWIDTH / CHARSET-CONVERTER WAVE** - the fuzz-closing
  follow-ups to the style/edge-gate wave.  Four behaviours, each found by a
  fuzz seed and each pinned:
  (1) `emit_edge_graphics` re-applies the edge style list for a multi-Bezier
  edge whose arc carries an arrow (`ED_spl(e)->size > 1 && (bz.sflag ||
  bz.eflag) && styles`, emit.c:2677-2678) because `arrow_gen` resets the pen
  to the default before drawing each arrow (arrows.c:1157); the port's prims
  carry their own style, so only the re-emitted WARNING is modelled -
  `EdgeRt::style_warn` stores the words `emit_begin_edge` warns about and the
  main Bezier loop replays them.  Only the dot engine reaches it: the neato
  family's `ED_spl` holds one entry per edge (seed 96, `style=rounded` with
  `concentrate`).
  (2) `State = GVSPLINES` (`#define GVSPLINES 1`, const.h:164) is set only at
  `spline_edges_`' tail (neatosplines.c:775), and `spline_edges0` returns at
  :806 when `et == EDGETYPE_NONE` before `splineEdges` runs - so with
  `splines=none` `State` stays 0, `translate_drawing`'s `if (State ==
  GVSPLINES)` (postproc.c:167) never calls `map_edge`, and the `lost %s %s
  edge` diagnostic (postproc.c:98-106) never prints (seed 98).
  (3) `latin1ToUTF8` (utils.c:1260-1288) translates `&entity;` through
  `htmlEntity` (keeping a bare `&` on failure) and uses the bound `v < 0x7F`
  for the single-byte branch, `v < 0x07FF` for two bytes, else three.  The
  port's version only widened bytes, so `tooltip="a&amp;b"` under
  `charset=latin1` reached the renderer as `a&amp;amp;b` (seed 138).  The
  HTML lexer's expat emulation needs the OLD body and NOT this one: expat's
  ISO-8859-1 decoder widens every high byte and leaves character references
  to `decode_entities`/`decode_attr_entities` (htmllex.c:1048-1091), so the
  two converters are now separate functions - `latin1_to_utf8` (C's label
  converter) and `expat_latin1_to_utf8` (the lexer's).  Sharing one function
  turned `TOOLTIP="&#233;"` into a real `é` before the model's byte
  projection, which re-narrowed it to a single 0xE9 byte.
  (4) osage's end-shape clip read a hardcoded penwidth.  `record_inside`
  grows the root field's box by `penwidth/2` on all four sides
  (shapes.c:3776-3787) and `poly_inside` picks its ring with the same live
  value (shapes.c:2474), both from `late_double(n, N_penwidth,
  DEFAULT_NODEPENWIDTH, MIN_NODEPENWIDTH)`; `shape_clip`/`shape_clip0`
  (splines.c:160-210) binary-search against that inside test, so the
  attribute moves the edge endpoints and the node spacing.  osage's
  `node_dims` set `penwidth: 1.0` and `end_shape` passed `1.0` into
  `EndShape::Record`; both now read `shape::node_penwidth(g, id)` (seed 176,
  `shape=record,penwidth=P` - only `P=1` matched before).
  One reference behaviour stays outside the contract: `-Tplain` on a
  non-ASCII label under `charset=latin1` prints an unterminated buffer in C
  (two reference runs give different bytes), the same DEV-004 class the
  corpus sweep already names for `Latin1.gv -Tplain`; the new charset pin
  therefore drives `-Tsvg` only.
  Verified: 9 000 fuzz legs (seeds 0-180 x 10 engines x 5 formats) byte
  identical in stdout+stderr+rc, 0 bad; corpus sweep 4 985/5 000
  byte-identical + 5 CRASH_FOR_CRASH + 10 DEV-004 + 0 failures;
  `cargo test`, `cargo test --release`, `cargo test -- --ignored` and
  `cargo clippy --all-targets` clean.  Pins:
  `record_penwidth_grows_the_clip_box`,
  `latin1_label_converter_translates_entities`.

- 2026-10-29 **JSON OBJECT-MODEL WAVE** - `-Tjson0` and `-Tdot_json` enter the
  byte contract (gvrender_core_json.c's `write_graph`, :342-705).  The two
  formats share one serializer and differ only in when the attributes exist:
  `json0`'s begin hook is `attach_attrs(job->gvc->g)` (:63) and its device
  row is layout-REQUIRED (:773), so `Job::render` runs the same
  `publish_nop_geometry` + `attach_attrs` pair the dot core does (minus
  `attach_attrs_and_arrows`' tail); `dot_json` is `LAYOUT_NOT_REQUIRED`
  (:778) and dumps the parse-time attributes only.  The byte rules, all
  oracle-verified: the root writes `name`, `directed`, `strict`, its own
  attributes, `_subgraph_cnt`, `objects`, `edges` in that order, with two
  spaces per level and the closing `}\n`; `stoj` (:77-123) runs
  `latin1ToUTF8` under a latin1 charset and escapes `"`, `\\`, `/`, `\b`,
  `\f`, `\n`, `\r`, `\t`, passing every other byte through; `write_attrs`
  (:342-362) walks each object's dict in NAME order and drops empty values
  except `label` (so a node inherits `label="\\N"` and an explicit
  `label=""` still prints); `agnxtattr` is the graph's declared table, and
  cgraph's `attrwf` write-back means a node carries only the defaults in
  effect when it was CREATED (`a; node [color=red]; b` gives `a` no color).
  Gids (:626-650): `label_subgs` numbers every subgraph in preorder, root
  excluded, so `_subgraph_cnt` is the recursive count and the first cluster
  is 0; nodes get `sgcnt + creation index`; edges get `ecnt++` in NODE-major
  order over `agfstout`, whose sequence tree sorts a node's out list by
  (head node seq, edge seq) - so `a->c; b->c; a->b` prints edge gids
  `0,2,1` while the array itself stays in AGSEQ order.  `write_subgs`
  (:383-428) flattens the subgraph tree in preorder as SIBLINGS of one
  `objects` array, each subgraph object carrying `name`, attrs, `_gvid`,
  and then bare-id `subgraphs`/`nodes`/`edges` arrays; an all-cluster (or
  empty) node set skips `nodes` and, at the top, closes the open `objects`
  array.  Two port-specific findings: the model does not materialize
  cluster synthetic nodes, so "all members are cluster nodes" reduces to
  "no members"; and a subgraph's edge images are installed in node-major
  order while C's sequence tree keeps creation order, so the writer sorts
  the membership list by the ROOT edge index before printing.
  `-Tjson` and `-Txdot_json` stay loud failures: they need the six XDot
  attributes projected into operation arrays (`write_xdots`, :309-340),
  which requires draw events that carry an object identity and a
  `_draw_`/`_ldraw_`/`_hdraw_`/`_tdraw_` role - the Rich display list has
  neither today.
  Verified: 2 000 corpus legs (100 files x 10 engines x 2 formats)
  byte-identical in stdout+stderr+rc, 0 bad, 2 reference crashes skipped;
  `cargo test` 518 passed / 0 failed; `cargo clippy --all-targets` clean.
  Pins: `json_c.rs`'s six (`object_model_matches_the_reference`,
  `gvid_assignment_follows_the_sequence_trees`,
  `subgraphs_flatten_in_preorder`, `attributes_escape_and_sort_like_stoj`,
  `latin1_values_convert_before_escaping`, `json0_attaches_the_layout_rows`).

- 2026-10-30 **XDOT DRAW-EVENT WAVE** — `-Txdot`, `-Txdot1.2`, `-Txdot1.4`
  and `-Tjson` enter the byte contract (plugin/core/gvrender_core_dot.c's
  `xdot_*` engine and gvrender_core_json.c's `write_xdots`).  The display
  list gained the draw state C keeps on `obj_state_t`: `Prim::Role`
  switches the emit buffer (`emit_state_t`, gvcjob.h:173-176), `Prim::Group`
  names the object it paints (`XdotTarget`), `Prim::NodeShape` carries
  `checkStyle`'s `isBox`/`isEllipse` and the point/epsf "no filtered list"
  bit, and `Prim::RawStyle` carries a `gvrender_set_style` that is not the
  object's own list.  None of them write bytes for any other device.
  Buffer rules, all oracle-verified: `xdot_end_*` stores a non-empty buffer
  as its attribute and `safe_dcl` must declare the six names before
  `agwrite` will print them (`xdot_begin_graph`); a labelled graph/cluster
  sets `_ldraw_` even when the label drew nothing.  Op grammar:
  `xdot_fmt_num` is `%.02f` then `agxbuf_trim_zeros` — which also turns a
  leftover `-0` into `0` (agxbuf.h:419-433), the fdp cluster box's
  `-3.9968e-15` case; `xdot_str_xbuf` is `%s%zu -%s `; colours are
  `%s7 -#rrggbb ` / `%s9 -#rrggbbaa `; `E`/`e` is `x y w h`; `P`/`p`,
  `L` and `b`/`B` are `op n x1 y1 ...` with the FILLED bezier as `b` and
  the unfilled one as `B` (C's own note); `T x y align width n -text `;
  `F size n -face `; `S n -style `; `t bits `; `I x y w h -name `;
  `c `/`C ` plus the optional `2 frac color frac color` gradient form.
  `xdot_style` prints `setlinewidth(...)` only when the penwidth moved by
  `>= 0.0005`, then every `rawstyle` word except `filled`/`bold`/
  `setlinewidth`.  Style filtering: `checkStyle` (shapes.c:465-523) strips
  `rounded`/`diagonals`/`radial` always and `striped` only on a box,
  `wedged` only on an ellipse — the leftover reaches `rawstyle` AND warns;
  `point_gencode` installs `point_style` and `epsf_gencode` installs
  nothing, so neither prints an `S` word; `checkClusterStyle` strips
  `radial`/`striped`/`rounded` and the cluster box is drawn unfilled.
  Records: `record_gencode` runs `gen_fields` with `emit_state ==
  EMIT_NDRAW` (emit.c:1657), so the field SEPARATORS are `_draw_` ops while
  each field label switches to `EMIT_NLABEL` for its text (labels.c:217-273
  restores per label).  HTML labels: `emit_html_label` sets
  `defaultlinestyle` (htmltable.c:780) and each `doBorder` sets its
  dashed/dotted word (:262-269), so every table box is preceded by
  `S 5 -solid` or the border's own word.  Gradients use
  `get_gradient_points` with flags 2/3 — the RHS variant, unlike the svg
  core's 0 (:538-595).  `xdotversion` is `1.7`, pinned by `-Txdot1.2`/
  `-Txdot1.4` or by an attribute parsing above 10, and `textflags` prints
  only from 1.5.  `-Tjson` = `json_begin_graph`'s `gvCloneGVC` +
  `gvRender(gvc, g, "xdot", NULL)` (gvrender_core_json.c:44-52) followed by
  the model dump with `sp->doXDot` (:703): `write_xdots` (:309-340) parses
  each attribute into `ops`, an empty value prints nothing and an
  unparseable one warns `Could not parse xdot "..."`; images emit no field;
  and C's gradient arms indent twice before `p0` (:267-269 + :190).  The
  clone render runs BEFORE the json job's own emit pass, so every
  `gvrender_set_style` warning fires twice (colours do not: `emit_once`
  caches them, gvrender.c:203), while the clone's error counter never
  reaches the job.  `xdot_json` stays `LAYOUT_NOT_REQUIRED` and only
  re-parses attributes already present.  Device pad: the dot/xdot/json
  family declares `0.` (emit.c:3355-3370), so `rich::set_device_pad` is
  stamped per format — the port's hardcoded 4 shifted every xdot bb.
  Verified: 5 500 corpus legs (100 files x 11 engines x xdot/json/xdot1.2/
  xdot1.4/json0) byte-identical in stdout+stderr+rc, 0 bad; the 5-format
  ten-engine sweep stays 5 484/5 500 with 5 CRASH_FOR_CRASH and 11 DEV-004
  skips, 0 failures (the `nop|plain|Latin1.gv` row joins DEV-004: five
  reference runs, five md5s); `cargo test` 518 passed / 0 failed, the eight
  new oracle pins in the ignored gate; `cargo test --release -- --ignored`
  clean; `cargo clippy --all-targets` clean.  Pins: `xdot_c.rs`'s eight (`draw_events_match_the_reference`,
  `style_words_follow_check_style`, `record_separators_land_in_draw`,
  `clusters_keep_their_own_buffers`, `gradients_use_the_rhs_point_variant`,
  `html_labels_emit_text_runs`, `xdotversion_and_textflags`,
  `json_structures_the_draw_attributes`).
  The two loud-boundary messages now name what the build implements: the
  format refusal listed only "canon, dot and gv" and the layout refusal
  "dot, nop and nop2", both stale since the M2/M3 waves.

- 2026-10-31 **MAP DEVICE WAVE** — `-Tcmap`, `-Tcmapx`, `-Tcmapx_np`, `-Timap`,
  `-Timap_np`, `-Tismap` enter the byte contract (plugin/core/gvrender_core_map.c,
  278 lines).  The engine draws nothing: `map_begin_page`, `map_begin_anchor`
  and `map_end_page` are its whole surface, and they print the clickable
  region C keeps on `obj_state_t` (`url_map_shape`/`url_map_p`/`url_map_n`).
  The display list carries it on `Prim::Anchor` as `MapArea { poly, rect,
  last }` — the polygon-capable region and the rectangle a device without
  polygon support falls back to — and `render/map.rs` walks the list.
  Two device classes: `device_features_map` (cmap, cmapx, imap) declares
  `GVRENDER_DOES_MAP_CIRCLE|GVRENDER_DOES_MAP_POLYGON`, so nodes map their
  real outline and edges their offset spline; `device_features_map_nopoly`
  (ismap, cmapx_np, imap_np) declares nothing, so `emit_begin_node` falls
  back to the bounding rectangle and `emit_begin_edge` builds no area at all
  (emit.c:2849-2873) — those devices print no edge region.  C keys the
  OUTPUT on `job->render.id`, not on the device name, and the `_np` devices
  share their twin's renderer id (`cmapx_np:map` -> FORMAT_CMAPX,
  `imap_np:map` -> FORMAT_IMAP, gvrender_core_map.c:228-235): `cmapx_np`
  prints `<area ... />` and `imap_np` prints the imap lines, only the
  geometry differs.  Node geometry (`emit_begin_node`, emit.c:1668-1779):
  `isRect(poly) && (peripheries || filled)` -> the bounding rectangle;
  `peripheries == 0 && !filled` -> the label's own box (`P2RECT(coord, p,
  ND_lw, ND_ht/2)`); `sides < 3 && skew == 0 && distortion == 0` -> a
  `MAP_CIRCLE` when `poly->regular` (center plus `vertices[2*peripheries-1]`)
  else `pEllipse(a, b, nump)`; otherwise the real vertices with
  `offset = (peripheries-1)*sides`, decimated by `delta = sides/nump` when
  `sides >= nump`.  `nump` is `samplepoints` (4..=60 accepted, else
  `DFLT_SAMPLE` = 20, const.h:105).  `isRect` (emit.c:694-698) is the same
  predicate as `checkStyle`'s `isBox`.  Edge geometry (`emit_begin_edge`,
  :2849-2873): `w2 = fmax(penwidth/2, 2)`, `approx_bezier` splits each
  Bezier until `check_control_points` (HW = 2.0), `mkSegPts`/`bisect`
  offset the polyline both ways, and `map_bspline_poly` prints 50-segment
  chunks (100 points) with the remainder flushed by `emit_end_edge`.
  Clusters map `GD_bb(sg)`; an edge label maps its own box; an HTML
  table/cell anchor maps the table's box (htmltable.c:404-411).
  Emit order: every map device declares `EMIT_CLUSTERS_LAST`, whose walk is
  a post-order (emit.c:3789-3791), so cluster regions print last and in
  that order (`Prim::ClusterRank` records the rank; the svg pre-order stays
  in the list).  A node's, a cluster's and a label's anchor open at the END
  of their gencode (shapes.c:2935-2940, emit.c:3923-3932) while an edge's
  opens up front (emit.c:2876-2878) — `MapArea::last` selects which side of
  the children the region prints on.  Device details: the map devices'
  `default_dpi` is 96 (`device_features_map`), so coordinates scale by 4/3
  and `GVRENDER_Y_GOES_DOWN` flips `devscale.y` (`gvrender_ptf_A`,
  gvrender.c:154-173) — a rectangle's `UR.y` therefore prints `-0`;
  coordinates are `%.0f`; `href`/`id` go through `gv_xml_escape` with no
  flags, `target`/`title` through `gvputs_xml` (dash/nbsp); ismap prints
  `(null)` for a missing tooltip; `map_end_page` prints the page region from
  `job->pageBox` when the root carries a URL/tooltip.  Two model fixes the
  wave needed: `Layout::user_splines` keeps the attribute's own numbers
  (`publish_nop_geometry` replaces `splines` with the emitted, translated
  copy, and a second emit pass would translate twice — the nop2 `pos`
  spline printed `81.33,36` against C's `54.33,18`), and
  `Layout::geometry_published` keeps the emit walk from repeating the
  routing-time arrow-name notice the publishing pass already printed
  (splines.c:79): `-Knop1 -Tdot` printed it twice where C prints it once.
  Verified: 360 hand legs (12 URL-bearing sources x 5 engines x 6 formats,
  stdout + stderr + exit code) byte-identical; 6 594 corpus legs (100 files
  x 11 engines x 6 formats) byte-identical, 0 bad, 6 legs where the
  reference SIGSEGVs; 1 440 map-fuzz legs (60 seeds x 4 engines x 6 formats)
  byte-identical; the five-format ten-engine sweep unchanged at 5 484/5 500
  with 5 CRASH_FOR_CRASH and 11 DEV-004 skips, 0 failures; `cargo test`,
  `cargo test --release -- --ignored` and `cargo clippy --all-targets`
  clean.  Pins: `map_c.rs`'s seven (`node_shapes_map_like_emit_begin_node`,
  `edges_map_their_spline_polygon`, `clusters_print_last_in_post_order`,
  `html_anchors_map_their_boxes`, `the_page_region_uses_the_96dpi_transform`,
  `attributes_escape_like_the_map_core`,
  `routing_notices_print_once_per_device`) and `canon_fuzz.rs`'s
  `generated_graphs_match_the_map_devices_byte_for_byte`.

- 2026-10-31 **SVG-INLINE DEVICE** — `-Tsvg_inline` enters the byte contract.
  C runs it through the svg engine and keys the standalone header on
  `job->render.id != FORMAT_SVG_INLINE` (`emit_standalone_headers`,
  gvrender_core_svg.c:61-63): the XML declaration, the stylesheet PI and the
  DOCTYPE (:225-234) and the `xmlns`/`xmlns:xlink` pair on the `<svg>` tag
  (:271-279) are dropped; every other byte is the svg page.  The port threads
  an `inline` flag through `to_svg_compat`/`write_svg` and registers the
  device on the same renderer, the 4pt pad and the svg known-colours table.
  `-Tsvgz` stays out: it is the same page through zlib's deflate, and the
  port has no dependencies to reproduce zlib's exact compressed bytes.
  Verified: 803 legs (73 files x 11 engines, stdout + stderr + rc)
  byte-identical; the five-format ten-engine sweep unchanged at 5 484/5 500;
  `cargo test`, `--release -- --ignored` and clippy clean.  Pin:
  `svg_c::svg_inline_drops_only_the_standalone_header` (4 sources x 4
  engines, plus the byte-level header identity against `-Tsvg`).

- 2026-10-31 **TK / FIG / PIC / POV DEVICES + THE `vt*` PLUGIN TRAP** — the
  last four output cores enter the byte contract, and the device registry
  learns to reproduce `gvplugin_load`'s failure modes.
  *Plugin semantics* (`gvplugin.c:262-417`): a device name splits at `:` into
  type / dependency / package.  `gvplugin_list` has two arms — with a `:` it
  prints the `typestr:package` of every matching entry (case-insensitive type
  compare, duplicates skipped, falling through to the plain arm when nothing
  matched); without one it prints one instance of every type, in plugin-config
  order.  `gvplugin_load` resolves the name and then loads the *dependency*
  through `API_render`: `vt` and its five siblings declare `cairo`, which is
  not an installed render type, so the six names are listed by
  `gvplugin_list` yet never load — `Format: "vt" not recognized. Use one of:
  <full list>`, and for any name containing `:`,
  `Format: "vt:cairo" not recognized. Use one of: vt:cairo:vt`.  A
  fully-qualified `svg:svg:core` / `json:json:core` / `fig:fig:core` does
  load and render (probed byte counts), while `Svg:svg:core`,
  `svg:SVG:core` and `svg:svg:CORE` do not (type compare is
  case-insensitive, the package compare is not).  The port models this with
  `DEVICE_PLUGINS` (34 entries, plugin-config order),
  `device_plugin_loadable` and `plugin_list`; `Format::parse` now takes the
  text before the first `:`, so `-Tfig:fig:core` renders fig.
  *Object-state contract*: `emit_background` (emit.c:1476-1524) leaves the
  page `pencolor` at the resolved `transparent` (rgba 255,255,255,254) and
  `fillcolor` at the resolved background; every node/edge/cluster
  `push_obj_state` inherits them (emit.c:108-130), so an unfilled shape's
  displayed pen/fill in fig and pov is the *inherited page* pair.
  `span->yoffset_centerline` (0.1 × fontsize for a plain span,
  htmltable.c:178-181 flat 1 for a non-simple table) is added only by the
  svg/ps/dot cores: tk, fig, pic and pov subtract it from `Prim::Text.pos`
  before placing the text.  The model stores one `char` per input byte, so
  `devfmt::push_latin1` writes one byte per `char` and `puts_nonascii`
  iterates `chars()` (`%03o` of the sign-extended byte), which is what keeps
  a non-ASCII label from being re-encoded as UTF-8.
  *tk*: `GVRENDER_Y_GOES_DOWN | GVRENDER_NO_WHITE_BG`, `COLOR_STRING` (the
  fourth colour slot is the index into `color_lst`), `-tags {<flag><type>0x%p}`
  carries the object's address → REF_NONDET: the port prints a synthetic
  stable address and the sweep masks `0x[0-9a-f]*` before comparing.
  *fig*: `EMIT_COLORS | GVRENDER_Y_GOES_DOWN`, pad 4, dpi 1440,
  `RGBA_BYTE`, known colours `{black,blue,cyan,green,magenta,red,white,yellow}`.
  The `emit_colors` pre-pass prints `0 <idx> #rrggbb` for every colour the
  draw will name, so a draw-time `COLOR_STRING` for a non-`figcolor` name
  (lightgrey, the transparent placeholders) resolves through `colorxlate` to
  a slot ≥ 32.  `Depth` is 1 in a node, 0 in an edge, 2 otherwise;
  `fig_bezier` uses a literal `fill_color = 0` for an open spline;
  `fig_textspan`'s `length` is `strlen(span->str)`.  The `# Title:` line
  prints `agnameof(obj->u.g)` verbatim (`%1` for an anonymous graph), and
  `comment` prints before `#FIG 3.2`.
  *pic*: `HSVA_DOUBLE`, pad 4, dpi 72, no y-down, and **no** `TRANSPARENT`
  colour list at all — so the `.PS` preamble takes the "10th Edition" arm
  (`boxrad > 1.0 && dashwid > 0.075`) and `setfillval Y fillval = Y`.  A
  font outside its troff table goes through `agerrorf`, i.e.
  `Error: dot pic plugin: <name> is not a troff font` with no `Warning:`
  prefix.
  *pov*: `GVDEVICE_DOES_TRUECOLOR | GVRENDER_NO_WHITE_BG |
  GVRENDER_DOES_TRANSFORM | DOES_LAYERS | DOES_MAP_*`, pad 4, dpi 72,
  `RGBA_BYTE`.  `layerz` starts at 0, clusters stay at −2, edges sit at −5
  for their duration, text at −9, ellipse −6, bezier −4, polygon −2,
  polyline −6.  `pov_color_as_str` renames `red`/`green`/`blue` to
  `Red`/`Green`/`Blue` and prints `RGB_TRANSPARENT` / `RGB` / `RGB255`
  per the known-colour table; the `TRANSPARENT` list is present, so the sky
  block uses `color_map { [0.05 …] }`.
  *Four general rules the fuzz forced out*: (1) `gvrender_polygon`,
  `gvrender_ellipse`, `gvrender_beziercurve`, `gvrender_polyline` and
  `gvrender_textspan` all return early on `job->obj->pen == PEN_NONE`
  (gvrender.c:520-604, :414-427), and `gvrender_set_style` maps `invis` to
  `PEN_NONE` (:497).  A node and an edge short-circuit before their group, so
  the *cluster* is the one object whose box and label vanish under
  `style=invis` while its group, its `CDraw` role and its map anchor still
  emit.  (2) `point_gencode` (shapes.c:3255-3261) never hands the node's
  style list to `gvrender_set_style` — it passes the fixed `point_style`
  (`["invis"]` or `["filled"]`), so `bold`, `setlinewidth` and `dashed`
  never reach a `shape=point` pen; only the `penwidth` attribute does, and
  otherwise `push_obj_state`'s 1.0 stands.  (3) `Bezier` (utils.c:175-198) is
  de Casteljau, not the polynomial `a·V0 + b·V1 + c·V2 + d·V3`: the two are
  algebraically equal but round differently, and a subdivision point that
  lands on a `%.0f` tie then rounds the other way (probed: a rounded
  diamond's leftmost point, `192` against `193`).  (4) `ED_spl(e) != NULL`
  is what gates `emit_begin_edge`'s `gvrender_set_style` (:2725): the nop
  path routes render-side, so every nop edge has a spline — unless
  `init_nop` failed (a non-cluster node without `pos`), in which case
  nothing was routed and the style list never reaches the renderer
  (`nop_layout_ok`).
  Also: `setup_page`'s rotated branch tests `GVRENDER_Y_GOES_DOWN` only on x
  and the unrotated branch only on y (emit.c:1566-1582) — C's rotated y has no
  flag test — so `translation_for(y_down)` flips only the flag-tested term.
  fig's `%.0f` sites must print the raw double (the `fmt` module reproduces
  glibc's half-to-even), not `f64::round`, which is half-away-from-zero.
  Verified: hand legs for all four formats byte-identical (tk after masking
  `0x…`); the 100-file corpus 100/100 byte-identical per format for fig, pic
  and pov and 100/100 for tk after masking; the four-format sweep (100 files ×
  4 formats × 10 engines) 300/400 byte-identical + 100 REF_NONDET named
  passes per engine, `-Ktwopi` 297/400 + 99 REF_NONDET + 4 CRASH_FOR_CRASH,
  0 failures; the five-format ten-engine sweep unchanged at 499/500 with the
  one DEV-004 skip; the new paint fuzz
  (`generated_graphs_match_the_paint_devices_byte_for_byte`, 60 seeds × 4
  formats × 4 engines = 960 legs, stdout + stderr + exit code) byte-identical;
  `cargo test`, `cargo test --release -- --ignored` and
  `cargo clippy --all-targets` clean.  `sweep_formats.sh` gained
  `SWEEP_FORMATS`, the `REF_NONDET_FORMATS` mask and the four twopi crash
  rows.  Still out: `ps`/`ps2`/`eps`/`svgz`, and the runtime plugin
  registry unification.

- 2026-11-01 **CONFIG FLAG (`-c`) + THE TODO AUDIT** — the last open CLI
  surface, and the close-out of the residual ledger.
  *`-c` is an early exit, not a no-op.*  `config_extra_args` (args.c:81-119)
  only records `gvc->common.config` (any argument whose `arg[1]` is `c`,
  wherever it sits); the effect lives in `dotneato_args_initialize`, which
  runs `gvconfig(gvc, true); graphviz_exit(0);` (input.c:246-250) **before**
  its flag loop.  So a `-c` run ends before `-T`/`-K`/`-V`/`-?` are
  examined and before any input is opened: `dot -c -Tbogus`, `dot -c -Z`,
  `dot -c -V`, `dot -c -?`, `dot -c missing.gv` and `-Tbogus -c` are all
  rc 0 with empty stdout and stderr, and `dot -c -Tsvg t.gv` writes no page.
  The static build's `gvconfig` writes no configuration file, so the only
  bytes `-c` can emit are the 46-byte `-v` banner, printed above the check
  (input.c:239-243).  `cli::run` now calls `config_pre_pass` right after
  that banner and returns 0, so the flag loop, its `-L`/`-q` warnings and the
  input list are never reached; the `'c'` arm in `scan_args` stays only so
  the flag is not an unknown option (and `parse_args` still accepts it for
  the in-process tests).  The previous port rendered the input and the README
  called the flag "the reference's own no-op in this static build" — both
  wrong, both corrected.
  Verified: 15 argv shapes byte-identical on rc + stdout + stderr, plus a
  rendered-bytes control; `tests/cli_c.rs` pins them behind the oracle
  (`#[ignore]`).  `-vc` is untouched — it is verbose, not config, and still
  prints only the banner (the plugin-registry dump is DEV-002, unchanged).
  *Residual ledger closed (#18).*  `fdp g027` (svg/dot/plain) and
  `fdp -Tdot g047` stay REF_NONDET: `deriveGraph`'s edge direction
  (layout.c:466-469) and `genPorts`' walk (:634) compare `node_t*`, so the
  reference's geometry depends on the allocator.  The post-gate wave
  (`docs/specs/2026-10-21-residual-wave-report.md` §2) tried modelling
  `agclose(dg)`'s eight dict-chunk frees: it fixes `g047` and breaks `g092`
  (three legs), and no chunk count (0/2/4/6/8) satisfies both, so the shadow
  keeps its pre-wave shape (4/5 120).  README already declares the class and
  names the reproduction (`cross-validate/ref_nondet_probe.sh`); the ledger
  is closed as a bounded **reference** defect, not port work.
  *Audit of the remaining task list*: #6 (xdot json draw events), #7
  (float→text law), #15 (`-Knop2 -Tplain` edge `pos`), #16 (dot ortho),
  #17 (twopi curved), #19 (nop cluster drawing/labels) and #21 (json output +
  the static plugin table) were each re-probed against the reference and
  closed.  The port's task list is empty apart from this wave.
  Gates: `cargo test` **524 passed / 0 failed / 306 ignored** (516 + 8 web),
  `cargo test --release -- --ignored` **306 / 0**, `cargo clippy
  --all-targets` clean.
