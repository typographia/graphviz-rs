# M1 design — the engine contract and the dot layout engine

Status: REVISED v2 — adversarial design review (fable) incorporated: findings
C1–C2, I1–I6, M1–M5; notes N1–N6 confirmed the surviving claims. The review
substitutes for the kit's Step 2 bakeoff (RULEBOOK §0.1). Controller:
2026-09-27. Grounded in: Graphviz 16.1.0 (`~/src.svg/graphviz-16.1.0`), the
M0 codebase (`master` @ 0971bca), `migration/RULEBOOK.md`, the M0 ledger
rulings (P1–P25, P14/P19/P20 corrections included).

## 1. Scope

M1 delivers, in order:

1. **The unified engine trait** (Ruling P25) — every layout engine M1–M3 plugs
   into one Rust contract mirroring C's single-entry plugin vtable
   (`gvlayout_engine_s`, gvc/gvplugin_layout.h:24-27: `layout(graph_t*)`,
   `cleanup(graph_t*)`).
2. **The stack relocation that unblocks it** (review C1) — the
   shape/port/label-measure stack moves from `rich` down below the engines
   (§4/§5, task T1.5), because dotgen calls it during layout
   (`common_init_node` → `bind_shape`/`make_label`/`poly_init`,
   dotinit.c:48 + utils.c:427-454; `chkPort` utils.c:488-506;
   `clip_and_install` → `poly_inside`, dotsplines.c:982+ / splines.c:160-208)
   and `rich` must not be an engine dependency (it reaches `gvc`).
3. **The dot engine** — a faithful port of `lib/dotgen` (16 .c files), the
   first real engine behind the trait; nop remains implementation #0.
4. **The dot render core** (review C2) — the post-layout attribute attach
   pass (`attach_attrs`, common/output.c:151-284: `bb`, `pos`, `lp`,
   `lheight/lwidth`, per-cluster `lp/lw/lh`, `GD_has_labels`-gated
   xlp/headlabel/taillabel) so `-Tdot` output is byte-real. This is what
   `golden/dot/` (87 true post-layout `-Tdot` goldens) gates.
5. **The post-layout gates** — `golden/dot` hard (§6.1), post-layout
   SVG/plain goldens, `-Kdot` default dispatch, cross_validate floors to
   `corpus.len()`, and the enumerated failure matrix (§6.4).

In scope because C dot itself implements them (review M2 corrected the
boundary list): `newrank` (rank.c:529 — dot2_rank path, T3),
`clusterrank` (CL_type, input.c:698-701 — collapse_sets honors it, T3),
`phase` (dotinit.c:279 `attach_phase_attrs`, attr read :297, calls
:308/:317/:328 — writes rank/order node attrs, canon-observable, T2),
`aspect` (setAspect, aspect.c:26-35 — a warn-and-ignore stub printing
"the aspect attribute has been disabled due to implementation flaws -
attribute ignored."; port it, stderr parity rides T2's dotinit).

Out of scope: neato/fdp/sfdp (M2), twopi/circo/osage/patchwork (M3), the
`splines=ortho` orthogonal router (`ortho/` — P24 loud boundary naming
`splines=ortho` + dotsplines.c:32; leaf-shaped, may land late in M1 without
touching the trait). A boundary claim must be re-derived from actual
attribute reads before it is ledgered — the v2 draft's `mode=healy`/
`mode=contant` did not exist in 16.1.0 and were struck (review M2).

## 2. The engine contract (trait)

C: `gvLayoutJobs` (gvc/gvlayout.c) looks up the engine plugin by name and calls
`gve->layout_engine->layout(g)`; `Engine` selection is string→plugin. M0
already mirrors the selection half (`Engine` enum, `-K`/`layout=` two-way,
`NO_SUPPORT` shapes — T12) and the seam (`Job::layout`, one `match`).

M1 replaces the `match` arms with the trait:

```rust
/// Mirrors gvlayout_engine_s (gvplugin_layout.h:24-27). One impl per engine.
pub trait LayoutEngine {
    /// gvlayout_engine_s.layout — compute geometry for one root graph.
    /// Must leave the emit surface (§3.2) filled for every node/edge/cluster.
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure>;

    /// gvlayout_engine_s.cleanup — vtable fidelity + gvevent re-layout
    /// parity. C calls it only from gvFreeLayout (gvlayout.c:113-115) and
    /// gvevent.c:470, both after emit; it prints nothing. Rust ownership
    /// makes it a no-op for dot; it exists so the plugin surface matches C.
    fn cleanup(&self, g: &mut Graph);
}
```

Decisions and their anchors:

- **Selection stays in `Engine`** (P25): the enum maps name → impl; the trait
  never knows about CLI names. `layout=` attribute override semantics are
  T12-frozen and do not move.
- **`LayoutCtx` is what dotgen actually consumes from the process** (review
  I3 replaced the draft's GD_gvc rationale — dotgen only *copies* GD_gvc/
  GD_charset, dotinit.c:350-351, dotsplines.c:793,1205; it never reads them):
  1. the verbose/diagnostics sink, preserving C's `agerr` text and order
     (rank.c:535, mincross.c:726,822,867,1014 use Verbose);
  2. the process globals C reads at layout time: `Concentrate`
     (input.c:701; class2.c:214,269; position.c:132).
  Per-graph facts C reaches via `GD_drawing` — quantum/dpi/size/page/ratio/
  margin parsed by `graph_init` (input.c:600-711), consumed in
  position.c:506-950,1110-1131 — are **DotState::graph fields initialized by
  dotinit (T2)**, not ctx: they hang off the graph in C too. Charset stays
  Job-side (emit reads it). Adding a third ctx member later = ledgered
  ruling; the ctx parameter itself is the first RULEBOOK §6 interface
  evolution beyond the two C vtable methods (ledger at T1).
- **Failure shape — the three-class agerr model** (audit A's oracle probes
  replaced the v2 single-`LayoutFailure` sketch): C's vtable returns `void`
  and gvLayoutJobs ignores engine errors (gvlayout.c:84 `gvle->layout(g);`,
  returns 0) — failures flow through the **agerr channel**, and C's dot has
  THREE observable failure classes:
  1. **CONTINUE** — `agerrorf` prints to stderr, the layout finishes, output
     is written, exit 1 comes from the recorded-error counter
     (`agreseterrors()` at cmd/dot/dot.c:74 → `graphviz_exit(MAX(rc,r))`
     :81). Probe-proven for `ordering=bogus`: full layout output + `Error:`
     line + exit 1. Sites: mincross.c:501/:524 (ordering), rank.c:780,
     position.c:66 (returns INT_MAX clamp — layout continues).
     *Port*: record in the `LayoutCtx` diagnostics sink (the agerr
     analogue), finish the layout, emit normally, exit from the recorded
     count — NOT `Err(LayoutFailure)`, which would suppress C's output.
  2. **ABORT** — `agerrorf` + immediate `graphviz_exit(EXIT_FAILURE)`
     (mincross.c:1723-1727 virtual_weight): zero stdout, exit 1. *Port*:
     `Err(LayoutFailure)` mapping is correct here.
  3. **INVARIANT-PANIC** — `agerrorf` + `assert(0)` with asserts LIVE in the
     reference build (compound.c:64-67): C dies by SIGABRT. *Port*: a
     documented internal-invariant panic (mirrors C's abort; not an
     exit-1 layout failure).
  Plus the **unreachable-guard family** (install_in_rank etc., guards rows
  57-63): unreachable from valid input (allocate_ranks mincross.c:1141-1145
  makes `an >= 1`; audit A needed gdb injection to fire). Ruling: keep
  `Err(LayoutFailure)`/panic as internal-invariant translation, annotated
  with C's actual unreachable-path observable (agerr text on stderr, skip
  `dotneato_postprocess`, still emit partial output, exit 1) — the stdout
  divergence is on an unobservable path; these are NOT oracle-probed gates.
  `Unimplemented(Engine)` (gvc.rs:283) grows a feature-string variant for
  the P24 loud boundaries — `Unimplemented(&'static str)` naming the
  feature + C anchor. Exact variant set fixed at T1; the recorded-error →
  exit-code wiring is T8's diagnostics completion.
- **Engine state is not in the trait signature**: engines own their working
  tables (§3.1) locally to `layout()`. Two methods, matching the C vtable
  exactly (review N2: gvlayout.c:84 + gvlayout.c:113-115/gvevent.c:470 are
  the only consumers).

## 3. State model — the fat-record problem

C keeps layout state in per-object records shared by all engines:
`Agnodeinfo_t` (common/types.h:410-481, `#ifndef DOT_ONLY` sections),
`Agraphinfo_t` (types.h:278-349: rank arrays, `GD_bb`, clusters, `nlist`),
`Agedgeinfo_t` (types.h:543-576: splines, label, ports). Every engine
reads/writes the same struct; emit reads the subset it draws.

### 3.1 The rule

**Engine-internal state never enters the model or `Layout`.** Each engine
declares its own working tables, local to its `layout()` call:

```rust
// layout/dot/state.rs — mirrors the ND_/GD_/ED_ fields dotgen actually uses
pub struct DotState {
    pub node: Vec<NodeInfo>,   // indexed by NodeId, exactly like Layout::pos
    pub edge: Vec<EdgeInfo>,   // indexed by EdgeId
    pub graph: GraphInfo,      // GD_rank (Vec<rank_t>), GD_nlist order,
                               // GD_bb, cluster table, mincross scratch,
                               // GD_drawing facts (quantum/dpi/size/... §2)
}
```

This is the same pattern M0 established (the NodeId-indexed
`Vec<Option<...>>` fields — since the T1 pos-split ruling, `pos_attr` /
`pos`, model.rs ~:310-355) extended to engine-private data.
Keying is the model's stable index (creation sequence — P16); no `HashMap`
(RULEBOOK §1).

### 3.2 The emit surface (P23 boundary) — complete list, review I2/C2/M3

Renderers stay engine-blind. The shared `Layout` grows **documented fields
only** (P15 pattern) for what emit reads. The draft's table was incomplete;
this is the corrected one:

| Layout field | C anchor | Producer |
|---|---|---|
| `pos` (placed) + `pos_attr` (raw attribute cache) | `ND_coord` | all placed engines write `pos`; nop writes only `pos_attr` — **T1 ruling, see review-M3 paragraph below** |
| `splines: Vec<Option<Spline>>` | `ED_spl` (types.h:545) | engines. **Does not exist yet** — nop2 today feeds rich's `EdgeRt` (rich/mod.rs:1290), not a Layout field; T1 creates the field and nop keeps working through it |
| `edge_label_pos` | `ED_label->pos` (output.c:200-205 reads it) | engines via xlabel solver |
| `head_label_pos`, `tail_label_pos` | `ED_head_label`/`ED_tail_label` (types.h:587,596) | engines |
| `xlabel_pos` | `ND_xlabel`/`ED_xlabel` (types.h:551; output.c:274-284, `GD_has_labels`-gated) | **ruled at T1, engine-side** — probe-confirmed for BOTH dot (dotinit.c:517) and nop (gv_postprocess on init_nop success, neatoinit.c:1360 → addXLabels postproc.c:616). **Landed as two fields** (`node_xlabel_pos`/`edge_xlabel_pos`) — C has two records, two `GD_has_labels` gates, two print sites (output.c:309-313, 382-386) |
| `bb` (root; rides the cluster table) | `GD_bb` (output.c:220-250 `rec_attach_bb`) | dot position phase |
| `cluster_bb`, cluster `lp/lw/lh` | `GD_bb(clust)`, `GD_label(clust)` (output.c:220-250) | dot cluster code |
| `root_label_pos` (+`lheight`/`lwidth` dimen) | `GD_label(root)` pos/dimen (output.c:239-243) | dot label code |
| `cluster_label_side` | `GD_label_pos` (copied at dotinit.c:395) | dotinit |
| `has_labels: u8` bitmask | `GD_has_labels` (types.h:368; gates output.c:274-284) | dotinit |
| `node_bb`, `ht/lw/rw` (shape geometry emit reuses) | `ND_bb`, `ND_ht`… | shape init — **T1.5-relocated stack** computes it; Layout gets the emit-readable projection; dedup, don't duplicate |

**Per-engine `pos` semantics — RULED at T1 (P15 entry landed, RULEBOOK §6)**,
review M3: M0's field stored raw `pos` attribute values (rich divides by 72
at render — the user_pos/PSinputscale inches detour, neatoinit.c:1352 —
which is *nop-path arithmetic*, 1-ulp-lossy on the round-trip), while C's
`ND_coord` is the engine's placed coordinate and never routes through it.
**Split**: `pos_attr` keeps the raw attribute cache (today's contents,
renamed); `pos` is the placed `ND_coord` in points, `None` until placed.
Renderers are engine-blind (P23) and cannot branch on the writing engine —
a single engine-conditional field is what the ruling rejects.

Every new field documents its C anchor and its producer engine. If two
engines would disagree about a field's producer semantics, that's a design
review finding, not an implementer decision.

### 3.3 Rank-phase mutation: the mode matrix (review I1 replaces the draft)

C's `dot_rank` has two paths (rank.c:528-562): `newrank=false` → `dot1_rank`;
`newrank=true` → `dot2_rank` with its own `set_parent`/`make_new_cluster`/
`node_induce`. `collapse_sets` honors `CL_type` (rank.c:361: only
`clusterrank=local` collapses clusters; `global`/`none` go to
`collapse_rankset` — no cluster registration), `CL_type` from the
`clusterrank` attribute (input.c:698-701). M0's write-time replication
(gvc.rs:209-215 keys `Prefix::DotRank` on engine==Dot; write.rs:366-418)
implements only dot1's mutation and **ignores CL_type** — correct only under
the corpus envelope (no corpus file sets newrank/clusterrank; verified by
scan).

M1 mode matrix:

| Mode | Mutation happens |
|---|---|
| engine = dot, layout runs (always — dot ignores `-n`) | in the engine's rank phase, physically on the model; `CL_type` honored; dot1/dot2 per `newrank` |
| any other engine / no engine | no dot rank mutation |

Consequences, all owned by T2:
- The write-time `Prefix::DotRank` application is **deleted** (gvc.rs:209-215,
  write.rs:366-418), not "kept as fallback": after M1 every dot write follows
  a real engine run, so keeping both = double application on an
  already-mutated model, and the fallback is unreachable dead code in every
  CLI mode.
- The draft's "-n-style no-layout runs" sentence was wrong (dot ignores `-n`,
  probed) and is struck.
- Byte-stability claim, corpus-bounded: M0's 87/87 canon gate must not move
  *on the corpus*; outside it, M1 is **more** C-faithful than M0
  (`newrank`, `clusterrank=global/none` become engine-correct). Add a
  gate pin: corpus files setting `newrank=true` or non-default `clusterrank`
  byte-compare against the live oracle (improvement over M0, §6.6).

## 4. Module layout (naming rules for the manifest)

```
graphviz/src/common/shape.rs (or common/shape/)   T1.5: relocated stack —
                             bind_shape, poly_init/record_init, html-table
                             sizing, chk_port/compass/resolve_port/poly_port,
                             poly/record inside fns, bezier_clip, c_strtod
                             (moved here so rich loses its gvc edge)
graphviz/src/layout/mod.rs        trait LayoutEngine, LayoutCtx
                                  (dispatch table ruled to gvc.rs at T1 —
                                  the §5 DAG governs over this sketch)
graphviz/src/layout/nop.rs        the M0 nop logic, relocated behind the trait
graphviz/src/common/spline.rs     T2: arrow_flags grammar + user_spline parse
                                  (moved from rich so engines build splines
                                  without an upward edge — T2 ledger item 9)
graphviz/src/layout/dot/mod.rs    dot.h/dotprocs.h: entry fn; state.rs holds
                                  DotState (graphs = flat preorder arena,
                                  T2 ledger item 10); collapse.rs hosts the
                                  §3.3 mutation until T3's rank.rs supersedes
graphviz/src/layout/dot/{acyclic,aspect,class1,class2,cluster,compound,conc,
                         decomp,dotinit,dotsplines,fastgr,flat,mincross,
                         position,rank,sameport}.rs   # 1:1 with lib/dotgen/*.c
graphviz/src/layout/support/pack.rs     lib/pack (compound.c closure)
```

- **1:1 C file → Rust file inside dotgen** (redesign-class freedom is NOT
  used here deliberately: per-file mapping keeps oracle diffing mechanical —
  RULEBOOK §4 spirit; dotsplines.c (~2.3k lines) may split internally but its
  public fns stay in one module).
- C concept names preserved (`rank_t`, `mincross`, `GD_bb` in doc comments).
- `layout::support::ortho` appears only if `splines=ortho` is ported in M1.
- The manifest's substitutions encode: `dotgen/` →
  `graphviz/src/layout/dot/`, `pack/` → `graphviz/src/layout/support/pack/`,
  `.c` → `.rs`; only dotgen/pack `.c` files are M1 units (18 expected). All
  other C dirs have no M1 target rows (M0-done, M2/M3, or non-portable
  platform code — the manifest marks them by absence, not by hiding).
- **T1.5 relocation rule** (review C1): the relocated stack keeps its M0
  behavior byte-for-byte — nop svg 28/28, plain 14/14, canon 87/87 re-run
  green after the move; `rich` consumes the stack from `common` for emit;
  the once-rule (RULEBOOK §4) means engines and emit share one
  implementation, no duplicate sizing.

## 5. The package cycle and how the design cuts it

The depmap's package-level SCC (one cycle, 9 packages):
`{common, fdpgen, gvc, label, neatogen, ortho, pack, sfdpgen, sparse}` —
C aggregates everything through `common/types.h` + `gvc` plugin
registration, so every engine and `gvc` itself form one header soup. The Rust
module DAG (review N1 confirmed the cycle claim and pack's membership in
dotgen's closure via dotinit.c:17,441-487):

```
cdt → cgraph(model) → common(geometry, textspan, entities,
                             shape/port/label-measure ← T1.5)
                    → render/{svg,plain} + rich        (emit, engine-blind;
                                                        rich now gvc-free)
                    → layout/{trait, nop, dot, support} (engines; downward
                                                          deps only)
gvc: selection + failure text (imports rich for emit; no engine imports;
     engines don't import gvc — c_strtod's move to common closes the leak)
```

The cut that M1 formalizes: **common stops being a kitchen sink** — the
engine-reachable geometry AND the shape/port/label-measure stack live in
`common`; emit-reachable pieces stay in `rich`/`render` from M0; engines
depend downward only (model, common, their support dirs); `render` depends
on model + `Layout` only. If a porting task finds it needs an edge the DAG
forbids, that's a ruling, not a workaround.

**The C cycle needs multiple cut points, not one** (round-2 skeptic B): the
9-package SCC has no Hamiltonian cycle — the shortest closed walk covering
all 9 packages is 16 edges — and removing any single package still leaves
cycles (without `common`, a `neatogen↔sfdpgen` 2-cycle remains). M1
performs the cuts dotgen needs (the common split, gvc-free rich, engines
downward-only, dotgen+pack outside the residual tangle); the
fdpgen/neatogen/sfdpgen/sparse side of the tangle is M2's to dissolve, and
the same multiple-cut-points rule applies there.

## 6. Acceptance gates (all byte-exact, live-oracle-derived)

1. `golden/dot/` (87 true post-layout `-Tdot` goldens, on disk from M0)
   flips to a hard gate (backlog §10.2) — gated by the **attach pass**
   (T7a, output.c:151-284), not by layout alone. ε = 0 target: C dot is
   deterministic and our floats go through `render::fmt` with C op order
   replicated (review N3: rank is pure ints; the ledgered-ε hedge is for
   position/dotsplines doubles); a genuine last-ulp survivor is a ledgered
   ruling with a measured ε, never a whitelist entry.
2. New post-layout SVG + plain goldens for the corpus (oracle-regenerated;
   adds the 26 custom pins' laid-out variants). Order-sensitive xlabel pins
   from M0 must stay green — the dot engine feeds the same solver real
   layouts now (xlabel dedup scheduled before T6, §7, so P22's two-copy
   hazard is closed first).
3. `-Kdot` default: `dot -Tcanon/-Tdot/-Tsvg` on the corpus = byte-exact
   (gate 1–2 from the CLI, not just the library).
4. **Failure matrix** (v3 per audit A's oracle probes — C dot accepts
   cycles; acyclic.c reverses them; and 3 of v2's five sites are
   CONTINUE-class, not aborts). Three classes, each oracle-probed for
   stderr text + stdout shape + exit code:
   - **CONTINUE** (record + finish + emit + exit 1):
     mincross.c:501/:524 — `ordering '%s' not recognized`
     (corpus-exercised: jcctree.gv:4, trapeziumlr.gv:18, awilliams.gv:2,
     grammar.gv:3, pgram.gv:28; `ordering=bogus` probe: full output + Error
     line + exit 1); rank.c:780 — `ranking: failure to create strong
     constraint edge…`; position.c:66 — `Edge length %f larger than maximum
     %d…` (INT_MAX clamp, layout continues).
   - **ABORT** (zero stdout, exit 1): mincross.c:1726 — `overflow when
     calculating virtual weight` (agerrorf + graphviz_exit).
   - **INVARIANT-PANIC** (SIGABRT in C, asserts live in the ref build):
     compound.c:65 — `segment […] does not intersect box…` + assert(0).
   The unreachable-guard family (install_in_rank, guards rows 57-63) is
   NOT in this matrix — it cannot be fired from valid input (audit A:
   gdb injection required); pinned as internal-invariant translation with
   the annotated unreachable-path observable (§2).
5. M0 gates stay green: canon 87/87, nop 28/28, plain 14/14, svg 28/28,
   cross_validate ε=0, 354-test suite + deep sweeps, zero deps, no HashMap
   in output paths, P13 symmetric. T1.5's relocation re-runs all of them
   before T2 starts.
6. **M1 improvement pins**: inputs setting `newrank=true` or non-default
   `clusterrank`, and `phase`-observable canon output
   (`attach_phase_attrs`), byte-compare against the live oracle — M0 got
   these wrong only outside the corpus envelope (§3.3).

## 7. SDD task decomposition (v2 waves — review I6 re-sequenced)

- **T1** trait + ctx (§2) + dispatch refactor (nop behind the trait;
  `Unimplemented` shape change, M1) + the Layout emit-surface fields (§3.2)
  with the `pos`-semantics ruling — small, everything depends on it.
- **T1.5** stack relocation (review C1): shape/port/label-measure from
  `rich` → `common`; c_strtod → common; xlabel solver dedup
  (RULEBOOK §10.3 — the two place_labels copies, rich/xlabel.rs:580 +
  render/plain.rs:4238 — must land before T6 feeds them real layouts);
  the nop body's physical move to `layout/nop.rs` (deferred from T1 —
  needs the relocated stack + c_strtod; RULEBOOK §6 ledger item 5);
  all M0 gates re-run green.
- **T2** DotState tables + dotinit/class1/class2/acyclic/decomp/cluster +
  the §3.3 mutation as its own module + `Prefix::DotRank` deletion +
  `phase` attach (dotinit.c:297) + aspect stub (aspect.c:14-24) + nop2
  through the Layout splines field. *(LANDED 2026-09-29: + NodeGeom
  projection wiring, ruled to T2 at the T1.5 review; ledger items 9-14;
  the §6.6 phase oracle-pin moves to T3 with ND_rank — T2-R4.)*
- **T3** rank.c **wholly** (network simplex + Tight tree + cut values +
  collapse_sets/CL_type + node_induce; rank.c:252,353,514,528-562) — the
  numeric core; T2 and T3 do not share file ownership. *(LANDED
  2026-09-29: rank.rs + ns.rs wholly; collapse.rs DELETED per T3-R2 —
  supersedes the §4 map's collapse.rs row; ns.c hosts at layout/dot/
  despite lib/common per T3-R1; DEV-009 ABORT live at ns.c:1060-1068;
  7/7 rank_c.rs oracle pins GREEN first activation; canon 87/87.)*
- **T4** mincross.c — ordering; consumes T3's ND_rank/GD_rank. *(SCAFFOLDED
  2026-09-29: mincross.rs 2580 lines wholly, unwired — Mcc replaces the C
  file statics, vwin windows model the cluster rank aliasing.  INTEGRATED
  2026-09-29: wired at dotinit.c:312, cluster.rs stubs flipped to mincross's
  allocate_ranks/build_ranks/install_in_rank/enqueue_neighbors with Mcc
  threaded through expand_cluster/install_cluster; canon 87×5 ε=0 through
  the physical pipeline, 5 new mincross_c.rs oracle pins GREEN, fuzz
  differential caught + fixed the class2 shadow inversion (§6 ledger 27);
  maxphase==3 keeps its interim attach(2) until T5 lands.)*
  *(T5 follow-up: the interim attach(2) moved to its dotinit.c:327-329
  position at the T5 integration.)*
- **T5** position.c (its depmap closure; convenience.c does not exist in
  16.1.0 — the closure is whatever the depmap says) — consumes T4's
  ND_order. *(INTEGRATED 2026-09-29: wired at dotinit.c:322 with the
  maxphase==3 attach moved after it per dotinit.c:327-329; the gate pulled
  T6's flat.c forward into `layout/dot/flat.rs` — 14 corpus files hit the
  flat_edges boundary, ported per the realFillRanks precedent (§6 ledger
  29) — plus selfRightSpace (splines.c:1137) from position.c:257; the
  dangling flat-matrix test and the flat_out elist pointer lifecycle are
  modeled as dedicated state bits (§10 items 13/14). GATE: the 900-seed
  canon fuzz reached `abomination` (flat.c:186) on 4 seeds the corpus
  never hits with the reference accepting them, so the "loud P24
  refusal" ruling was reversed and the feature ported: `state::RankVec`
  (rows + base behind `Index<i32>`) models C's `GD_rank(g)` pointer —
  abomination is a row prepend + `GD_minrank--`, minrank goes to −1 with
  all indexing verbatim, cluster Vecs/windows need no translation (§6
  ledger 29). flat.rs now carries no P24 boundary. Evidence: 347/346
  tests green, corpus 87/87 ε=0 vs live ref both profiles, 12/12 oracle
  pins, CI exit 0, fuzz 596/596 byte-exact (304 ref-rejected parses).)*
- **T6** dotsplines.c + conc.c/flat.c/fastgr.c/sameport.c — spline routing;
  feeds the (T1.5-relocated) clip/inside stack and the emit surface.
  T1.5-review note: consume `common::shape`'s bezier/bezier_clip — NOT
  plain.rs's pre-existing local variants (:186/:2818/:2848, M0-era struct-Pt
  implementations that stay for the plain renderer until the T6 flip).
  *(Integration discovery 2026-09-29: dotsplines.c's router dependency —
  `lib/common/routespl.c` + `lib/pathplan/*` + splines.c's
  `beginpath`/`endpath` half — is NOT a manifest row (the manifest covers
  only dotgen/pack units) and is NOT covered by rich's M0 stack, which is
  the nop EDGETYPE_LINE straight router. This spawns T6b.)*
- **T6b** the spline router: routespl.c (1042) + pathplan (~2000: route/
  shortest/triang/visibility/cvt/solvers) + the unported splines.c halves
  → `layout/support/{routespl,pathplan}`, bridged into dotsplines.rs's
  loud scaffolds; then wire dot_splines (dotinit.c:334) and persist
  ED_spl/GD_bb. Rich's straight-edge/clip stack promotes to `common` under
  the once-rule as part of the same flip. Gate: -Tsvg/-Tplain spline
  geometry vs the live ref (the first mode that can see ED_spl).
- **T7** compound.c + support/pack.rs.
- **T7a** the dot render core: attach_attrs (output.c:151-284) + root/
  cluster label attach + `\L` label handling (RULEBOOK §10.5, labels.c:302-
  305, closes DEV-006) — owns gate 1 (review C2).
- **T8** inventory follow-through + P24 boundary audit + DEV-005 stderr
  equality (RULEBOOK §10.6) + docs.
- **T9** performance (user-added 2026-09-29): construct a complex-dot
  corpus (`cross-validate/corpus-perf/` + generator extension), e2e
  C-vs-Rust timing through the real CLIs
  (`cross-validate/ref-root/bin/dot` vs `graphviz/src/bin/dot.rs`), a
  committed baseline table, profiling infrastructure (perf + flamegraphs,
  pprof format), then an optimization loop on the Rust side. Gate: every
  optimization keeps the byte-exactness gates green (corpus 87/87 ε=0 +
  fuzz) — perf never trades correctness.
- Waves: T1 → T1.5 → T2 → T3 → T4 ∥ T5 (parallel **as scaffolding against
  the T3-frozen DotState schema + signatures only**; integration is serial
  T3→T4→T5 — rank_t is mutated by both rank.c and mincross.c and read by
  position.c, so file ownership cannot fork) → T6 ∥ T7 → T6b → T7a → T8 → T9
  (T9's harness authoring may start once T7a lands; the optimization loop
  needs the full emit surface). Controller-defined micro-tasks as review
  rounds demand.

## 8. Risks

1. **mincross/position ordering sensitivity** — M0's xlabel lesson (P22)
   generalizes: enumeration and tie-break replication is the whole game.
   Every sort needs its C comparator transcribed, not approximated.
2. **dotsplines.c size** — the largest single port (~2.3k lines); split
   review into per-function packages, keep module whole.
3. **Float op order** — position/dotsplines solve chains accumulate;
   replicate C's operation order and integral types (`ND_rank` is `int`,
   keep i32 semantics where C overflows or truncates; rank is pure ints —
   review N3).
4. **Cluster semantics** — cluster borders/labels interact with emit (M0's
   cluster-bb folding); the emit surface (§3.2) must match what rich already
   consumes, including the `clust[1..n_cluster]` one-indexing (types.h:311).
5. **The `agxbuf`/elist idioms** — C's intrusive lists (`elist`, `nlist`
   pointers `next/prev`) become Vec indices + explicit order vectors in
   DotState; every walk that C does via pointers must be re-derived from the
   vectors *in the same order* (this is where the review rounds will live).
6. **Relocation regression risk (T1.5)** — moving the shape stack touches
   every renderer path at once; the mitigation is the gate re-run (§4) and
   keeping the move purely mechanical (no signature changes beyond module
   paths).
