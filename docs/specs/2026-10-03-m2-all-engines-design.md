# M2 design — the remaining layout engines (neato, fdp, sfdp, twopi, circo, patchwork, osage)

Status: **SIGNED 2026-10-03** (controller-reviewed; user signature §10 — no
engine T-wave dispatches before the signature, per the M1 pattern).
Grounded in:

* the C reference `~/src.svg/graphviz-16.1.0` (16.1.0, commit
  `e41c710710be080ad37af1b51c6e2f8beffa9ee5`), **read file:line by file:line
  for every claim marked VERIFIED**; claims the waves must confirm are marked
  UNVERIFIED and are the first duty of the owning wave's allium distill;
* **live oracle probes** against `cross-validate/ref-root/bin/dot`
  (16.1.0 (20260904.0139), x86_64, HAVE_GTS undef — Appendix A lists every
  probe and its result; probing the oracle is part of the evidence, not an
  afterthought);
* the port at `m2-design` @ `6591e54` (post ta-fix: ledger #37, M2 gate MET),
  `migration/RULEBOOK.md` rulings P1–P25 / DEV-001..011 / §6 #1–37.

The M1 design (`2026-09-27-m1-dot-engine-design.md`) is the shape template:
job plumbing, per-wave gates, three-class failure model. M2 mirrors its bar
per engine: **`-Tsvg` FULL byte parity with the reference binary, ε = 0**.

## 1. Scope

M2 delivers, in dependency order (§7):

1. **Shared plumbing first** (wave W1) — the pieces every engine consumes but
   no engine owns: the glibc RNG transcriptions, `ccomps`/`pccomps`, the
   neato-family post-layout pass, the `adjust` family as reachable in THIS
   build, the EDGETYPE_LINE spline path, the gate harness per engine, and the
   canon pipeline's engine parameterization.
2. **Seven engines behind the P25 trait** — each flips its
   `UnportedEngine` stub (gvc.rs:371–377) into a real plugin object, each
   targeting `-Tsvg` byte parity, `-Tcanon` parity (engine model mutations are
   canon-observable — §3), and `-Tplain` parity, over the full corpus.

In scope because the C engines themselves implement them (the M1 rule: a
boundary claim must be re-derived from actual attribute reads before it is
ledgered):

* `dim`/`dimen` up to `MAXDIM` — the solvers run in N dimensions and `addZ`
  writes the `z` node attribute back (canon-observable, probed); `-Tsvg`
  stays 2D (probed rc 0) — §3.8.
* the `-n`/nop family *interacting with a real engine* (`-n2 -Kneato`),
  `Nop = 3`'s spline-reuse special case (neatosplines.c:656) — §3.1's
  `-n` bullet.
* the `overlap`/`sep`/`normalize`/`scale` adjustment family **as reachable in
  the reference build** — which is not the family upstream documents: this
  build has `HAVE_GTS` undef (config.h:123), so `overlap=false` maps to
  **Voronoi** removal (AM_VOR), probe-verified byte-identical with
  `overlap=voronoi` and byte-identical to "unset" only for `overlap=true`
  (Appendix A probe A9). The Fortune Voronoi stack is therefore **required**,
  not optional — corpus files `ngk10_4.gv`/`oldarrows.gv` set
  `overlap=false` and their layouts demonstrably move under neato and twopi
  (probe A10).
* the CLI flags the engines own: `-x` (Reduce, args.c:46 — recognized but
  ignored at cli.rs:415 today) and the fdp `-L<name>=<value>` family
  (args.c:197–220, setFDPAttr).
* engine-side **model mutations** — patchwork writes `shape=box` onto every
  node (patchworkinit.c:74-77; canon-probed), twopi writes the chosen root
  back into the `root` graph attr (twopiinit.c:150-151; canon-probed),
  neato writes `z` (addZ, neatoinit.c:1303-1315; canon-probed). These are
  the same class as dot's rank-phase mutation (M1 design §3.3) and ride the
  same engine-side ownership rule.

Out of scope (unchanged from M1, restated for the signature): `splines=ortho`
stays its P24 loud boundary; pdf/ps/etc. stay unported (§3 of the RULEBOOK);
CJK is not this project's concern. §9 lists the three decisions this doc
explicitly refuses to make (perf bars, wave reordering, feature subsetting)
and the two build-flag-driven scope questions the signature must ratify
(DIGCOLA/IPSEPCOLA, `overlap=vpsc|ortho*|compress`).

## 2. Engine selection and dispatch — what completes

Selection is T12-frozen and does not move (gvc.rs:70–140: `Engine::parse`
names all 10 spellings, `LAYOUT_PLUGIN_LIST` is the probed
`gvplugin_list` tail, `layout=` re-selection lives in cli). What M2 completes:

* **The seven stubs become real plugins.** C installs all of them from ONE
  plugin file (plugin/neato_layout/gvlayout_neato_layout.c:111–124: neato,
  fdp, sfdp (`#ifdef SFDP` — config.h:313 `#define SFDP 1`), twopi, circo,
  patchwork, **osage under the enum name LAYOUT_CLUSTER**, nop, nop1, nop2),
  each as a `gvlayout_engine_t {layout, cleanup}` pair (:60–105). The port
  mirrors: one `struct` per engine in `layout/<engine>/`, plugin statics in
  gvc.rs, `Engine::plugin()` arms flip from `UnportedEngine` to the real
  objects. `cleanup` stays the documented no-op (M1 design §2: C calls it
  only post-emit, gvlayout.c:113–115).
* **`graph_init`'s `use_rankdir` argument is engine-dependent** — VERIFIED:
  gvlayout.c:81 `graph_init(g, !!(gvc->layout.features->flags &
  LAYOUT_USES_RANKDIR))`, and only dot's feature struct sets that flag
  (gvlayout_dot_layout.c:26–28; neato family installs
  `gvlayout_features_t {0}`, gvlayout_neato_layout.c:107–109). The port's
  charset slice of `graph_init` (gvc.rs:269) is already engine-blind; if the
  M1 port grew any rankdir-dependent `graph_init` behavior, it is dot-only
  and stays dot-only. UNVERIFIED (cheap): whether anything else in the
  port's `Job::layout` reads rankdir — the W1 audit greps it.
* **No "multiple plugins" warning exists in 16.1.0.** VERIFIED:
  `gvplugin_list` (gvplugin.c:358+) only renders the available-plugin list
  for the error text; `gvlayout_select` (gvlayout.c:31–46) loads one plugin
  or returns `NO_SUPPORT`. The port's single
  `LAYOUT_PLUGIN_LIST: &str` (gvc.rs:152–153) is exact.
* **Per-command defaults**: the reference build ships one layout-capable
  binary (`bin/dot`; `bin/nop`, `bcomps`, … are graph tools, not layout
  engines — bin listing in Appendix A). The port's `dot` default engine
  (cli) already matches. `neato`/`fdp`/… as argv[0]-selected binaries are a
  packaging feature upstream implements in cmd/, and neither the reference
  build nor the port has them; M2 does not add them.
* **`-K` × `-n` × `layout=` dispatch diagnostics**: T12-frozen texts
  (`There is no layout engine support for "…"`, `Layout type: "…" not
  recognized. Use one of:…` + emit.c's `Layout was not done.  Missing
  layout plugins? `). Re-pinned per engine in W1 (the same NO_SUPPORT shape
  must hold for every `-K` spelling — probed for neato, Appendix A probe
  A12; the other six spellings are the same code path).

## 3. Per-engine inventory

Pipeline order is C's. Every "shared hook" name in these subsections is a §5
work item. Diagnostics classes follow DEV-009 (CONTINUE = record + finish +
emit + exit 1; ABORT = `Err(LayoutFailure::Aborted)`; INVARIANT-PANIC =
documented panic with the C anchor).

### 3.1 neato — lib/neatogen

Entry: `neato_layout` (neatoinit.c:1341–1440). Plugin: `neatogen_engine`
(gvlayout_neato_layout.c:60–63).

Pipeline (Nop = 0 branch, neatoinit.c:1362–1438):

1. `notranslate` mapbool (:1362) → `noTranslate`;
2. `PSinputscale = get_inputscale(g)` (:1363) — the `inputscale` attr read
   the nop path already models (RULEBOOK §6 ledger 7: `pos_attr` vs `pos`
   split);
3. `neato_init_graph` (:592–602): `setEdgeType(EDGETYPE_LINE)`, `dim`/`dimen`
   → `Ndim` (min MAXDIM), `GD_odim`, then `neato_init_node_edge`
   (`common_init_node` — the relocated shape stack — and `user_pos`, the
   `pos` parse the nop path already ports);
4. `neatoMode` (:632–660): `mode` attr → MODE_MAJOR (default) / MODE_KK /
   MODE_SGD / (DIGCOLA: MODE_HIER, MODE_IPSEP — config.h:17/:258 both
   defined; §9); unknown → `Illegal value %s for attribute "mode"…`
   warning, MODE_MAJOR;
5. `graphAdjustMode` (:1366; adjust.c:863–866), `neatoModel` (:604–630):
   `model` attr → MODEL_SHORTPATH (default) / CIRCUIT / SUBSET / MDS, with
   the two two-line AGPREV warnings for mds-without-len (:620–623);
6. pack decision (:1368–1379): `getPackModeInfo`, `getPack(g, -1,
   CL_OFFSET)`; `mode == l_undef && layoutMode` ⇒ Pack = CL_OFFSET (packing
   ON by default under the new neato — with pinfo.mode forced l_node);
7. `pccomps` (:1386) per-component layout (`neatoLayout` → solver →
   `removeOverlapWith` → `spline_edges`) + `packGraphs`, or the single-CC
   path (:1410–1415);
8. `compute_bb` (:1416), `addZ` (:1417/:1433), `gv_postprocess(g,
   !noTranslate)` (:1437).

Solver dispatch (`neatoLayout`, neatoinit.c:1274–1298): `maxiter` attr else
MODE_MAJOR ⇒ `DFLT_ITERATIONS` = **200** (stress.h:23), MODE_SGD ⇒ 30, else
MODE_KK ⇒ `100 * agnnodes`. `scan_graph_mode` (stuff.c:203–276+) assigns
`ND_id` in creation order and sets per-mode `Epsilon`: KK `.0001 * nV`
(stuff.c:234), SGD `.01` (:248), major `DFLT_TOLERANCE` (:257), each
overridable by the `epsilon` attr; `defaultdist`/`Initial_dist` (:267–270).
nG < 2 or MaxIter < 0 ⇒ no-op layout (:1290–1291).

* **MODE_MAJOR (default) — stress majorization**:
  `stress_majorization_kD_mkernel` (stress.c:782–1116). All-pairs shortest
  paths (`compute_apsp_packed` / weighted / subset / circuit / mds variants,
  :833–859); init: `smart_ini` only when `start=self`
  (`opt_smart_init`, stress.h:30) ⇒ the pivot/PCA subspace path
  (`sparse_stress_subspace_majorization_kD`, stress.c:229–~500: pivot
  selection `rand() % n` at :347, `rand() % (j+1)` tie-break at :379,
  `embed_graph`+`center_coordinate`+`PCA_alloc` at :300–304, iterative-PCA
  2D at :503–528) then noise `1e-6 * (drand48() - 0.5)` per coord (:897);
  otherwise `initLayout` (stress.c:131–176): `pos`-bearing nodes keep their
  positions, the rest draw `drand48()` per axis, then `orthog1` per axis.
  **The optimization core is float32** (`float **coords`, stress.c:797,
  :916–923 casts d_coords→float; `lap2`/`lap1`/`dist_accumulator` all
  float) — the double `d_coords` are output only. Convergence
  `change/old_stress < Epsilon || new_stress < Epsilon` (:1059), checked
  every iteration; max `maxi` iterations.
* **MODE_KK — Kamada-Kawai**: `kkNeato` (neatoinit.c:1241–1270) = model
  tables (shortest_path/circuit/mds/subset, circuit falling back with the
  three-line AGPREV warning :1247–1254) → `initial_positions` (PCA /
  smart_ini_x.c) → `diffeq_model` → `solve_model` (stuff.c; the
  `Epsilon = .01` loop, `Damping` default .99 stuff.c:240–241).
* **MODE_SGD**: `sgd` (sgd.c:139+, 255 lines; circuit/mds fall back to
  shortpath with warnings :141–150). Its randomness rides a THIRD RNG —
  numpy's randomkit (MT19937), **hard-seeded `rk_seed(0, &rstate)`**
  (sgd.c:213, "TODO: get seed from graph" — so no graph attribute can
  move it), consumed by `rk_interval(i, rstate)` pivot picks (sgd.c:32).
  Deterministic; see §4.1's third stream.
* **DIGCOLA/IPSEPCOLA** (compiled in, config.h:17/:258): `mode=hier` ⇒
  `stress_majorization_with_hierarchy` (neatoinit.c:1114–1119,
  constrained_majorization.c); `mode=ipsep` ⇒
  `stress_majorization_cola` (:1120–1181, constrained_majorization_ipsep.c
  + quad_prog_vpsc.c + lib/vpsc). Reachable surface — see §9 for the
  signature question.
* Failure matrix additions (all probe-class, to be pinned per wave):
  `checkExp` warning (`stresswt` outside 1..2 → "must be 1 or 2 - ignoring",
  neatoinit.c:959–968); majorization `rv < 0` ⇒ `agerr(AGPREV, "layout
  aborted\n")` (:1188–1190, CONTINUE — layout continues with whatever
  coords hold); the conjugate-gradient failure sets `iterations = -1` and
  jumps to finish (stress.c:593–598) — the same "layout aborted" class.
  UNVERIFIED: whether CG can actually fail on corpus inputs (guards only).
* `-n` interaction: with `Nop != 0` the whole solver is skipped
  (neatoinit.c:1350–1360: PSinputscale=72, init, addZ, `init_nop(g,1)`,
  `gv_postprocess(g,0)`) — this is the ported nop path, reached through the
  SAME plugin (`-Kneato -n2` ≡ `-Knop2` at the C dispatch level). The
  spline family reads `Nop` at four sites (neatosplines.c:594 `useEdges =
  Nop > 1`, :656 `Nop == 3` first-bezier reuse + the
  "set more than one spline. First used, other dropped." warning, :758,
  :1083) — so `-n2 -Kneato` (user splines reused) and `-n3` (first bezier
  re-clipped) are engine-reachable behaviors, not nop-only ones.

### 3.2 fdp — lib/fdpgen

Entry: `fdp_layout` (layout.c:1063–1078). Pipeline:

1. `PSinputscale` (:1067), `fdp_init_graph` (:1002–1012):
   EDGETYPE_LINE, `dim` → Ndim, `mkClusters` (fdpgen's own, layout.c via
   patchwork-style LIST), `fdp_initParams` (tlayout.c:153–198: defaults
   `DFLT_maxIters` = **600**, `DFLT_K` = 0.3, `T_seed` = **1**, `T_smode`
   = setSeed(g, INIT_RANDOM, &T_seed); `start=self` ⇒ warning "fdp does not
   support start=self - ignoring" + the C BUG `T_seed = DFLT_smode`
   (tlayout.c:172 — assigns the mode constant 2 as the seed; reproduce
   bug-for-bug per the RULEBOOK BUG rule)), `fdp_init_node_edge`
   (fdpinit.c:83–111: `processClusterEdges`, ND_id by creation order,
   `len`/`weight` edge attrs, `initialPositions` pos parse with
   `!`-pinning fdpinit.c:34–65);
2. `fdpLayout` (:1014–1033): recursive `layout` (:800–923) —
   `deriveGraph` (clusters → derived nodes + port nodes), `findCComp`
   (fdpgen/comp.c — fdp's own component finder, NOT pack/ccomps),
   per-component `fdp_tLayout` → cluster recursion (`expandCluster` →
   `layout(sg,…)`) → `fdp_xLayout` (overlap removal, xlayout.c) →
   `putGraphs` packing → `finalCC` → positions copied back; then
   `setClustNodes`, `evalPositions`, `setBB`;
3. `neato_set_aspect` (:1072, neatosplines.c:1023+ ratio handling — shared);
4. `fdpSplines` (:1035–1061) — note `Nop = 0` at :1057: **fdp resets the
   global Nop** (probed: `dot -n2 -Kfdp` renders normally, Appendix A
   A11);
5. `gv_postprocess(g, 0)` (:1076).

Solver: **Fruchterman-Reingold-style with grid acceleration** —
tlayout.c `fdp_tLayout` (per-component, temperature schedule `cool(t) =
T_T0 * (T_maxIters - t)/T_maxIters` tlayout.c:103, pass1/loopcnt split
:140–158), `doRep`/`allRep` force pairs with the **`rand()`-driven
zero-distance jitter** (`xdelta = 5 - rand() % 10`, tlayout.c:195–196;
xlayout.c:128–129 same), grid.c cell decomposition (248 lines);
`position` (tlayout.c:~400–570) places cluster interiors on ellipses with
`drand48()` at :539–540/:554–561 after `srand48(local_seed)` at :487 —
`local_seed = T_seed` (=1) when `T_smode == INIT_RANDOM` else
**(long)time(NULL)** (:482–486). So `start=regular` (and any non-random
smode other than the warned self) is **nondeterministic in C** — the
nondeterministic-in-C clause (§4.4) applies, corpus pins it never.
Diagnostics: `Overlap value "prism" unsupported - ignored` (adjust.c:828,
GTS-less; probed on awilliams.gv); cluster-edge warning "splines and
cluster edges not supported - using line segments" (layout.c:1050–1052).

### 3.3 sfdp — lib/sfdpgen

Entry: `sfdp_layout` (sfdpinit.c:226–295). Pipeline: `sfdp_init_graph`
(:50–60: EDGETYPE_LINE, dimen/dim → Ndim/odim) → `tuneControl` (:200–224:
`setSeed(g, INIT_RANDOM, &seed)` with `ctrl->random_seed` = **123**
(spring_electrical.c:62); non-random start ⇒ "sfdp only supports
start=random" warning; `K`, `repulsiveforce` (-p), `levels`, `smoothing`
(late_smooth :119–163 — HAVE_GTS undef caps it at SMOOTHING_SPRING :132),
`quadtree` (default QUAD_TREE_NORMAL :215), `beautify`, `overlap_shrink`,
`rotation`, `label_scheme` (>4 ⇒ warning :220–223)) → `graphAdjustMode(g,
&am, 0)` (:243; GTS branch :240–244 not taken) → since am ≠ AM_PRISM,
`ctrl.overlap = -1` (:259–262) → `ccomps` (:268) → per-component
`sfdpLayout` (:85–117: `makeMatrix`, `getSizes` when overlap ≥ 0 — not by
default, `getPos`, **`multilevel_spring_electrical_embedding`**
(spring_electrical.c:1055+)) → `removeOverlapWith` (doAdjust = Ndim==2,
:271) → `spline_edges` → `packSubgraphs` (multi-CC) →
`dotneato_postprocess` (:294).

Solver: **multilevel spring-electrical** — Multilevel.c coarsen
(306 lines: HeavyNodeMatching/scale matching; UNVERIFIED wave distill:
matching tie-breaks), spring_electrical.c per-level solve (K = average
edge length when < 0 :279–281, `KP = pow(K, 1-p)`, adaptive cooling,
Barnes-Hutt quadtree via lib/sparse/QuadTree.c, maxiter **500**
(:59)); `post_process.c` (1017 lines: smoothing iterations,
`x[jd[j]*dim+k] += 0.0001 * (drand() + .0001) * dij` :643, and the `72 *
drand()` site :330); `stress_model.c` (49 lines, SMOOTHING stress pass).
RNG: `srand(ctrl->random_seed)` then `drand()` per coordinate
(spring_electrical.c:283–284, :423–424, :558–559, :719–720) where
`drand()` = `rand()/(double)RAND_MAX` (lib/sparse/general.c:25–27 — distill nudge).

**The reference build fails loudly on sfdp's default path** — but in C's
CONTINUE class: `remove_overlap` is compiled to a stub that fires
`agerrorf("remove_overlap: Graphviz not built with triangulation
library\n")` **once per process** (`static atomic_flag once` at :591, the
`atomic_flag_test_and_set` guard :605, stub body overlap.c:597–616) and
does nothing. Probed (A6/A7): every corpus file
except `custom-empty.gv` exits rc 1 with that stderr line and **complete
SVG output** (2300–9000 bytes). The port models the stub verbatim: one
recorded error per run (a `Job`-scoped once flag, not engine-static),
layout continues, exit 1 through the recorded-error counter. This is the
first DEV-009 CONTINUE site that is *always* on the engine's default path.

### 3.4 twopi — lib/twopigen

Entry: `twopi_layout` (twopiinit.c:71–153). No RNG anywhere (grep,
Appendix B). Pipeline: root resolution (:82–96: `root` graph attr names a
node; empty ⇒ setRoot; `root` NODE attr ⇒ per-component local roots);
`twopi_init_graph` (:55–59: **Ndim forced 2**); `ccomps` (:102);
per-component `circleLayout` (circle.c:312–343): `initLayout` (BFS ranks),
`findCenterNode` (ties by node order — UNVERIFIED body, wave distill),
`setParentNodes`/`setSubtreeSize`/`setSubtreeSpans`/`setPositions`
(radian spans proportional to subtree sizes), `setAbsolutePos`
(ranksep ring radii — `ranksep` attr parsing incl. `:`-lists, circle.c
~270–310; DEF_RANKSEP fallback), then `adjustNodes` (:116/:135 — the
overlap family), `packSubgraphs` (multi-CC), `spline_edges`,
`dotneato_postprocess`. Failure: `weight=0` disconnect ⇒
`agerrorf("twopi: use of weight=0 creates disconnected component.\n")`
(circle.c:331) — CONTINUE (layout proceeds with the partial tree).
Model mutation: `agset(g, "root", agnameof(ctr))` (twopiinit.c:150–151)
and per-node `root` writes (:112/:134) — canon-observable (probe A5).

### 3.5 circo — lib/circogen

Entry: `circo_layout` (circularinit.c:227–236). No RNG. Pipeline:
`circo_init_graph` (:58–64: Ndim forced 2) → `circoLayout` (:191–225):
`circomps` (:95–158 — builds a DERIVED strict undirected graph, block
nodes then replaced by block contents), per-component `circularLayout`
(circular.c:67–95: `oneblock` attr ⇒ `createOneBlock`, else
`createBlocktree` (blocktree.c — DFS block-cut tree, `find_blocks`
:113–179), then `circPos` (circpos.c:423+: recursive
`doBlock`/`position`/`positionChildren` — the ring placement including
`getRotation` :50)) → `copyPosns` → `adjustNodes` → `spline_edges` →
`dotneato_postprocess`. Block numbering state is threaded via `blockCount`
across components (circular.c:81, :93–94) — a determinism carrier the port
must hold in engine state, not a global. UNVERIFIED (wave distill):
`blockpath.c`'s degree-list ordering (cmpDegree :78) and the
`edgelist.c`/`nodelist.c` dt-ordering — the wave's distill owns them.

### 3.6 patchwork — lib/patchwork

Entry: `patchwork_layout` (patchworkinit.c:119–128). No RNG, no solver, no
component split, **edges are never routed** (comment at :115–118; probed:
no `class="edge"` groups in the SVG, A4). Pipeline: `patchwork_init_graph`
(:106–113: `N_shape = agattr_text(g, AGNODE, "shape","box")` **creates the
node-default `shape=box`** and `patchwork_init_node` agsets it per node
(:74–77) — canon-probed `node [label="\N", shape=box]`), `mkClusters`
(:37–72), `patchworkLayout` (patchwork.c:268–281: `area` node/graph attrs
via `agfind*` (existing attrs only), `inset` graph attr, `mkTree`
(nodecmp :137–147 — RESOLVED at W2 distill: descending computed area,
ties → glibc qsort permutation, NOT sortv; "sortv" appears nowhere in
lib/patchwork; see patchwork.allium NodecmpDescendingArea + ruling 1)),
root rectangle `(0,0)-(sqrt(total+0.1), sqrt(total+0.1))`,
`layoutTree` (squarify, tree_map.c:19+), `walkTree` (positions +
`finishNode` sizes)), `dotneato_postprocess`. Smallest surface of the
seven; deliberately first.

### 3.7 osage — lib/osage

Entry: `osage_layout` (osageinit.c:317–337). No RNG. Pipeline:
`cluster_init_graph` (:46–63) → `mkClusters` (:281–315, with
`do_graph_label(subg)` per cluster :297) → `layout(g, 0)` (:67–234:
recursive; per level, subcluster bbs + node bbs packed by **`putRects`**
(:135–137 — the pack primitive the port already ships,
support/pack.rs:1233), label-width growth (:168–181), margin = `depth > 0
? pinfo.margin/2 : 0` (:183), translate-to-origin (:194–223)) →
`reposition` (:236–278) → ratio branch (`spline_edges0(g, true)`) or
`spline_edges1(g, et)` (:324–335) → `dotneato_postprocess`. Diagnostics:
"some nodes with margin (%.02f,%.02f) touch - falling back to straight
line edges" (neatosplines.c:625 — probed on custom-attr-defaults,
ngk10_4, oldarrows under osage). array-packing `sortv` warning (:100–106).

### 3.8 Cross-engine facts

* **Dimensions.** neato/fdp/sfdp read `dim`/`dimen` (MAXDIM-capped —
  neato_init_graph neatoinit.c:597–600, fdp_init_graph layout.c:1006–1007,
  sfdp_init_graph sfdpinit.c:55–58); twopi/circo/patchwork/osage force
  `Ndim = 2` (twopiinit.c:57, circularinit.c:62, patchworkinit.c:110,
  osageinit.c:52). `addZ` (neatoinit.c:1303–1315) writes `z` = `%lf` of
  `POINTS_PER_INCH * ND_pos(n)[2]` when `Ndim >= 3 && N_z` — probed
  canon-visible (`z=33.678597`), and `-Tsvg` with `dim=3` renders rc 0 in
  2D (probe A3). M2 scope: solver in Ndim, emit in 2D, `z` writeback on
  the model — no 3D output surface exists to port.
* **Shared post-hooks** (every engine ends in some of these):
  `spline_edges*` (neatosplines.c), `adjustNodes`/`removeOverlapWith`
  (adjust.c:985–1002, :898–984), `normalize`/`simpleScale`
  (adjust.c:722–770, :870–896), `compute_bb`, `dotneato_postprocess` /
  `gv_postprocess` (postproc.c:592–693), `pack` family (putGraphs /
  putRects / packSubgraphs). The port's `layout/dot/postproc.rs` is
  DotState-bound; the neato-family flavor is a §5 W1 item, sharing
  `common::xlabel` (addXLabels is the SAME solver — P22 once-rule).
* **Emit is unchanged.** All seven engines emit through the same
  render path as dot/nop (P23): they fill `pos`, `splines`, `bb`, cluster
  bbs, label positions on `cgraph::model::Layout`; svg/plain/canon/dot
  renderers already consume exactly that (M1 design §3.2 table). Probed:
  the seven engines' SVG differs from nop's only in geometry bytes
  (Appendix A A4). No new `Layout` field is expected; one that turns out
  needed is a ledgered ruling (RULEBOOK §6).
* **ND_id ↔ NodeId.** Engines index their tables by `ND_id`, assigned in
  creation order by scan_graph_mode (stuff.c:243–247 etc.) or the per-init
  loops (fdpinit.c:98–102). The port's `NodeId` IS creation order (P16) —
  the mapping is identity; state tables are `Vec` indexed by it, per
  M1 design §3.1.

## 4. The RNG contract — the load-bearing risk

Byte parity for the spring family requires reproducing glibc's RNG
sequences exactly. The good news from the C reading: **every site is
accounted for, the default seeds are fixed constants, and only three
transcriptions are needed.**

### 4.1 Three streams — two glibc, one numpy randomkit

The reference build defines `HAVE_DRAND48`/`HAVE_SRAND48` (config.h:90,
:195), so neatogen's `#define srand48 srand` fallback (neatoinit.c:50–52)
and utils.c's `drand48 = rand()/RAND_MAX` fallback (utils.c:1548–1557) are
**both compiled out**: the reference uses glibc's real
`srand48`/`drand48` (48-bit LCG: X ← (0x5DEECE66D·X + 0xB) mod 2⁴⁸,
drand48 = 48-bit X assembled into an IEEE double) AND glibc's
`rand()`/`srand()` (TYPE_3 additive-feedback generator: r[i] = r[i−3] +
r[i−31] mod 2³², output = (unsigned)r[i] >> 1, seeded via the 16807 LCG
warmup + 310 discards). The two streams are independent — `srand48` never
touches `rand()` state, so an engine that seeds one leaves the other at its
process-start state (glibc implicitly seeds rand with 1). Each CLI run lays
out one graph, so process-lifetime state is per-run deterministic.

The port transcribes all three, once, into `common/rng.rs` (zero-dep, no
unsafe): `srand`/`rand` (TYPE_3), `srand48`/`drand48` (the 48-bit LCG
family, only as far as consumed), and randomkit's MT19937 (`rk_seed`/
`rk_interval`, 169-line randomkit.c — needed only by `mode=sgd`, W5).
Gate: a C probe program (compiled against the same glibc, committed under
cross-validate/c_harness/) prints N = 100k outputs of each stream from
several seeds; a `#[ignore]`d Rust test bit-compares (`u64`/`f64` bits) —
the ledger #34 cbrt lesson applied *before* the first engine lands, not
after a byte-gate failure. All consumed sites:

| Stream | Seed site | Consumers (all VERIFIED sites) |
|---|---|---|
| `srand48`/`drand48` | neatoinit.c:989 `srand48(seed)` (seed default **1**, checkStart :978–991) | stress.c:154–158 (`initLayout`, per pos-less node per axis), :897 (smart-ini noise); stuff.c:302, :312–313 (KK initial positions), :544 (Damping damping); tlayout.c:487 + :539–540, :554–561 (fdp cluster interiors) |
| `rand()` (glibc default state) | never reseeded on these paths (fdp seeds only its drand48; sfdp reseeds the rand stream itself, row below) | stress.c:347, :379 (pivots), :534 (random directions); smart_ini_x.c:95, :148; matrix_ops.c:44, :91, :256; embed_graph.c:58; closest.c:78 (`rand()%2` heap tie-break); fdpgen tlayout.c:195–196, :296–297, xlayout.c:128–129 (zero-dist jitter) |
| `srand(seed)`/`drand()`=`rand()/RAND_MAX` (lib/sparse/general.c:25–28) | sfdp only: `srand(ctrl->random_seed)` with default **123** (spring_electrical.c:62; seeded at :283/:423/:558/:719 per solver entry) | spring_electrical.c:284 etc. (per-coordinate), :848; post_process.c:330, :643 |
| randomkit MT19937 (`rk_seed`/`rk_interval`, randomkit.c:77/:140) | **hard-coded 0** (sgd.c:213) | sgd.c:32 (`rk_interval` pivot pick) — `mode=sgd` only |

Note the asymmetry: sfdp RESEEDS the rand stream per solver entry (each
component restarts from seed 123 — and per multilevel level, which is why
the seed sites number four); neato/fdp seed only the drand48 stream and
ride rand()'s implicit state. Ordering effects across the corpus are
therefore per-graph deterministic and probe-reproducible.

### 4.2 Defaults are deterministic

* neato: `checkStart` seeds `seed = 1` unless `start` says otherwise
  (neatoinit.c:983 — distill nudge). Probed: two runs of `-Kneato -Tsvg` are byte-identical
  (A1); same for fdp, twopi, circo, patchwork, osage (A2).
* fdp: `DFLT_seed = 1`, `DFLT_smode = INIT_RANDOM` (tlayout.c:100–101).
* sfdp: `ctrl->random_seed = 123` (spring_electrical.c:62).

### 4.3 Iteration-count determinism

Convergence loops are float-comparison-terminated, so the *count* is a
function of the arithmetic — same ops, same order, same widths ⇒ same
count. Defaults: neato major 200 (stress.h:23), KK `100·n`
(neatoinit.c:1287), SGD 30 (:1285), fdp 600 (tlayout.c:97), sfdp 500
(spring_electrical.c:59) + multilevel coarsening; `maxiter` attr overrides
(neato at neatoinit.c:1280-1281, fdp at tlayout.c:161-162; sfdp does NOT —
RESOLVED by the W1 distill: tuneControl sfdpinit.c:200–224 reads no
maxiter, spring_electrical.c:59's 500 governs every run; no probe needed).

### 4.4 Nondeterministic-in-C corners (the BUG rule's boundary)

Two reachable C paths seed from the wall clock. Byte parity is impossible
by construction there; per RULEBOOK §2's BUG rule the port matches the
shape and documents the deviation in README's known-gaps:

* neato `start=random` (or any digit-led start) **without** a numeric seed
  ⇒ `seed = (unsigned)time(NULL)` and C writes that seed back into the
  graph (neatoinit.c:941–948; time+write-back are :946-947 — distill
  nudge).
* fdp with `T_smode != INIT_RANDOM` after parsing (`start=regular`; self is
  warned back) ⇒ `local_seed = (long)time(NULL)` (tlayout.c:482–486).

Everything else is deterministic; the corpus and fuzz never set these
combinations, and the oracle pins assert the *warning text* shape where one
is printed, not bytes.

## 5. Shared infrastructure plan (build once, before/with the first engine)

Exists already (no new work, listed to stop re-porting): the trait + ctx +
failure type (layout/mod.rs); the Layout emit surface (M1 design §3.2, all
rows already producer-general); `common::xlabel` (the one solver —
postproc's addXLabels is shared); `common::shape` (node sizing/ports/labels
— `common_init_node`'s work, already run by nop and dot); pack's
putGraphs/putRects/packInfo family (support/pack.rs:1182–1604);
pathplan + routespl (support/, T6b); render::fmt; the nop engine's
`user_pos`/`sscanf` pos machinery (layout/nop.rs).

New, owned by W1 (everything downstream depends on these):

1. **`common/rng.rs`** — §4's three RNG transcriptions + the C-probe
   bit-compare gate. No engine wave starts before this gate is green.
2. **`layout/support/ccomps.rs`** — lib/pack/ccomps.c (519 lines):
   `ccomps`, `pccomps` (+ `isConnected`, `nodeInduce` =
   `graphviz_node_induce`). pack.rs:48–50 documents the gap today. neato
   needs pccomps (neatoinit.c:1386), sfdp/twopi/circo need ccomps
   (sfdpinit.c:268, twopiinit.c:102, circularinit.c:126), fdp keeps its
   own findCComp (fdpgen/comp.c, its own wave item).
3. **The neato-family state tables + init** — `layout/neato/state.rs`
   (per design §3.1: `Ndim`, `PSinputscale`, `Epsilon`, `MaxIter`,
   `Reduce`, the vtx_data graph, ND_id mirrors) and the init half of
   neatoinit.c (`neato_init_graph`/`_node_edge`, `scan_graph_mode`,
   `makeGraphData` neatoinit.c:747–887 — the vtx_data adjacency build
   with the acyclic/dfsCycle pre-pass under DIGCOLA). nop.rs's pieces
   (addZ, ndim parse) move here under the once-rule; nop then calls them.
4. **`layout/neato/postproc.rs`** — lib/common/postproc.c's
   `gv_postprocess`/`dotneato_postprocess`/`translate_drawing`/
   `place_graph_label`/`addXLabels` over the neato-family state. The dot
   flavor (layout/dot/postproc.rs) keeps its rankdir-flip specifics; the
   shared xlabel/bb arithmetic is extracted so both consume ONE copy
   (once-rule; the extraction is behavior-identity-proved like T1.5's).
5. **The adjust family, build-scoped** (adjust.c is lib/neatogen/adjust.c —
   distill path correction; no such file under lib/common): `normalize`
   (adjust.c:722–770),
   `simpleScale` (:870–896), `angleSet` (:694–720), `getAdjustMode` /
   `graphAdjustMode` / `removeOverlapAs` / `removeOverlapWith`
   (:776–1002) with the GTS-less table (AM_PRISM row absent ⇒ prism warns
   and falls to AM_VOR, adjust.c:828–829 — probed A8), `scAdjust`
   (constraint.c:764, scale/compress), **`vAdjust` + the Fortune Voronoi
   stack**
   (voronoi.c/site.c/heap.c/hedges.c/poly.c/edges.c/info.c/solve.c ≈ 1.4k
   lines — REQUIRED by the corpus, §1) and `sAdjust` (`overlap=oscale`).
   `getSizes` (adjust.c:512+, label-aware node sizes). The remaining arms
   are §9's signature question: `cAdjust` (constraint.c, 838 lines,
   AM_ORTHO*) and `vpscAdjust` (lib/vpsc) are compiled in; no corpus file
   reaches them. Loud `UnimplementedFeature` boundaries until (unless) the
   signature says otherwise — with the corpus-pin rule (a boundary must
   never fire on the accepted corpus) verified per wave.
6. **`spline_edges` for the neato family** — neatosplines.c's
   `spline_edges_` (:586–785): EDGETYPE_LINE straight segments + clip +
   `makeSelfArcs` (:218+, shared with dot's router), the
   Plegal_arrangement/Pobsopen obstacle path (pathplan reuse) for
   LINE/PLINE/SPLINE with `splines=true` (corpus: ngk10_4.gv,
   oldarrows.gv), the margin-touch warnings (:623/:625), `Nop>1`/`Nop==3`
   reuse (:594/:656/:758), `scaleEdge`/`translateE`/`neato_translate`
   (:856–1021), `neato_set_aspect` (:1023+). This is the wave where fdp's
   `splines and cluster edges not supported` warning (layout.c:1050)
   also lands.
7. **Gate harness** (§6): per-engine goldens + sweep groups + the canon
   pipeline's engine parameterization (canon_c.rs:28/:788 and
   canon_fuzz.rs:228 hardwire `Engine::Dot` today — VERIFIED; they gain an
   engine parameter, dot's 87/87 staying byte-identical).
8. **CLI**: `-x` → `Reduce` (cli.rs:415's placeholder arm), fdp `-L*`
   (args.c:197–220 setFDPAttr — parsed in W1's dispatch table, consumed by
   W7), `-n*` already parsed (cli.rs:352) — its plumbing to engines rides
   the existing `nop_level` field plus W5's Nop-readers. `-v` levels
   already exist (ctx.verbose).

Deliberately NOT in W1: any solver. W1's only acceptance bar beyond its own
gates is "all M0/M1 suites + 174-sweep byte-identical" (the T1.5 relocation
discipline).

## 6. Corpus and gates

### 6.1 Baseline measured today (Appendix A A6/A7/A13)

87-file corpus × `-Tsvg`: neato 87/87 rc0 · fdp 87/87 rc0 · sfdp 1/87
(custom-empty.gv; 86× rc1 + the once-per-process remove_overlap stub error
**with complete SVG output**) · twopi 87/87 rc0 · circo 87/87 rc0 ·
patchwork 87/87 rc0 · osage 87/87 rc0. Corpus stderr beyond the known
renderer warnings: fdp/awilliams prism warning; osage margin-touch
warnings ×3; the chkPort "node plain, port right unrecognized" line under
every engine that runs common_init_edge (already ported).

### 6.2 The per-engine gate chain (mirrors dot's)

Per engine E, all byte-exact ε=0 against the live reference:

1. **Goldens**: `golden/<E>/` (svg) + `golden/<E>-canon/` — oracle
   regenerated via `generate_corpus.sh`, per-group count floors like the
   dot groups; never committed, never hand-edited.
2. **Sweep**: `cross_validate.rs` gains per-engine groups
   (canon+svg+plain over the 87; sfdp's expected stderr + rc1 pins in the
   same group). The dot groups stay byte-identical (no-narrowing rule).
3. **Canon fuzz**: the engine-parameterized fuzz (canon_fuzz.rs) run per
   engine at its wave's close (900 seeds; RNG determinism makes this the
   main tie-break net). The 0x5EED600D seed family stays fixed.
4. **Oracle pins**: `tests/<E>_c.rs`, `#[ignore]`d live-oracle tests that
   panic when the oracle is absent (§7.6), one pin per §3 quirk: patchwork
   shape=box canon; twopi root writeback + weight=0 CONTINUE; neato z
   writeback + `-n2`/`-n3` spline reuse + start=warnings; fdp prism
   warning + start=self warning; sfdp stub-error triple (stderr/rc/output);
   osage margin-touch warning; circo oneblock.
5. **Perf, measurement only**: at each engine's close, run the 10 perf
   corpus files × that engine through the existing min-of-5 harness and
   commit the numbers to the wave report. **No bar** — a perf bar for M2
   needs a user ruling (§9); what W1 builds is the table, not a gate.

M0/M1 gates never move: canon 87/87, svg/plain suites, fuzz 1800, the
official perf runs (dot), wasm leg in ci.sh.

### 6.3 Corpus gaps → proposed seeds (each fails today on the pre-wave
binary per the pin-fails-on-BASE rule)

| Seed file | Exercises | Engines |
|---|---|---|
| `custom-engine-layout-attr.gv` | `layout=` attribute re-selection + `-K` interplay | dispatch (W1) |
| `custom-twopi-root.gv` | `root` graph attr (empty ⇒ writeback pin) + `root` node attr | twopi |
| `custom-neato-dim3-z.gv` | `dim=3` + `z` attr: solver 3D, `z` writeback, svg 2D | neato |
| `custom-neato-start.gv` | `start=<seed>` + `start=self` (PCA init) + the warnings | neato |
| `custom-fdp-clusters.gv` | nested clusters + ports (deriveGraph recursion) + `start` default | fdp |
| `custom-sfdp-stub.gv` | the remove_overlap stub triple + `quadtree`/`smoothing` attrs | sfdp |
| `custom-circo-blocks.gv` | articulation points (multi-block) + `oneblock=true` | circo |
| `custom-osage-labels.gv` | cluster labels + `sortv` array packing warning | osage |
| `custom-patchwork-area.gv` | `area` node/graph + `inset` + non-cluster subgraphs | patchwork |
| `custom-overlap-voronoi.gv` | explicit `overlap=voronoi` + `overlap=false` twin (vAdjust movement) | neato/twopi/circo |
| `custom-engine-splines.gv` | `splines=true` under a non-dot engine (obstacle routing) | neato family |

Corpus list grows only by additions (never narrowed, §5 RULEBOOK); every
addition lands with its golden group floors.

## 7. Wave breakdown and order

Dependency rule: a wave may only consume what earlier waves froze. The
order below is derived from the C dependency reading, with the two places
it DEVIATES from the controller's sketch flagged.

* **W1 shared plumbing** (§5 items 1–8). Everything depends on it.
  Acceptance: RNG bit-gate; ccomps unit pins; neato postproc via the nop
  path byte-identical (nop is the first consumer — relocation discipline);
  all M0/M1 gates unchanged; dispatch flip for NO engine yet (stubs stay
  until their wave).
* **W2 patchwork** — no solver, no edges, no components, no RNG (§3.6).
  Forces the neato-family postproc + cluster bb plumbing to completion
  with the smallest algorithmic surface. Its treemap is pure
  double-geometry (sqrt/compare), so float risk is minimal and the gate
  chain gets exercised end-to-end on something simple.
* **W3 osage** — recursive cluster packing on putRects (already ported);
  adds do_graph_label on clusters and the margin-touch spline warning.
  Still solver-free; byte risk concentrates in box arithmetic.
* **W4 twopi** — radial math (rings from a root), no RNG, but introduces
  ccomps + packSubgraphs + adjustNodes on a live engine, and the root
  writeback canon pin. Simple math, real shared-stack stress.
* **W5 neato** — the foundation spring engine: scan_graph_mode,
  vtx_data/makeGraphData, apsp family, stress majorization (float32
  core), KK + SGD + smart-init/PCA paths, the full RNG interplay (§4),
  `-n` spline reuse, pccomps + packGraphs, `z` writeback. DEVIATION from
  the sketch: the sketch put circo before neato "because it builds on
  neato infra" — the C reading says circo does NOT consume neatogen's
  solver (it shares only the §5 hooks: neato_init_node, adjustNodes,
  spline_edges, postproc — circularinit.c:20–26 includes and the entry
  body), so circo has no dependency on W5. Neato goes first because (a)
  every remaining engine (fdp/sfdp) builds on ITS machinery
  (setSeed/graphAdjustMode are neatogen files fdp and sfdp both call),
  and (b) it is the deepest float+RNG surface — landing it before the
  other springs maximizes the time the RNG/float gates have to catch
  drift. If the signature prefers circo first, only W5/W6 swap — no other
  wave moves.
* **W6 circo** — the derived-graph + block-cut-tree machinery
  (blocktree/blockpath/circpos ≈ 1.6k lines), independent of W5's solver
  per above.
* **W7 fdp** — FR solver + grid + cluster recursion + xlayout; depends on
  W5's shared neatogen init/adjust/spline stack and W1's RNG (srand48(1)
  + rand() jitter).
* **W8 sfdp** — multilevel spring-electrical + QuadTree + post_process +
  the stub-error triple. Hardest: largest code (≈2.9k lines across
  spring_electrical/post_process/Multilevel/sparse_solve/stress_model
  plus lib/sparse QuadTree/SparseMatrix slices), reseeding RNG per level
  (§4.1), float-heavy. Every shared piece it needs exists by W7.

Each wave runs the standing allium pre-check cycle (RULEBOOK process, as
amended through #31/#36): **distill C→spec at brief time** (the wave's §3
subsection + the engine's C files are the distill input; brief-time
distillation caught 4/7 and 4/4 brief errors in T7a — budget for it),
**weed/tend at review**, **witness at handback** with the full-suite
inventory (ledger #30's lesson: the claimed-gate list is a model claim).
Handback lists every gate binary actually run, in both profiles (ledger
#34 debug-leg catch).

## 8. Risk register

1. **glibc RNG sequence parity** (§4) — the spring family's bytes ARE the
   RNG stream. Mitigation: `common/rng.rs` + the C-probe bit-compare gate
   before W5; per-engine first-probe diff of a 3-node graph against the
   oracle before any sweep. Residual risk: none identified in the C
   reading (all three generators are stable, published algorithms — glibc
   TYPE_3, the 48-bit LCG, MT19937), but the gate is
   the proof, not the reading.
2. **float32 solver arithmetic (neato majorization)** — the core loops are
   `float` (stress.c:797+); parity needs same op order, same widths, no
   FMA contraction. The reference build's CFLAGS are `-g -O2 …` with no
   `-march` (Makefile:282 — VERIFIED), i.e. baseline x86-64 SSE2, so gcc
   had no FMA to contract into on THIS machine; UNVERIFIED (W5 pre-check,
   mechanical): `objdump -d stress.o | grep -c vfmadd` == 0 on the
   reference objects. Any future rebuild must re-run this check plus the
   bit-compare gates (ledger #34's corollary, generalized: a toolchain
   claim needs a symbol-level probe at record time).
3. **ε=0 with 2-decimal printing** — SVG prints coordinates at 2 decimals
   (rich/mod.rs:347 `fmt_f_into(out, v, 2)`), so sub-millipoint drift
   usually washes out — the cbrt lesson's "drift washes out" clause. But
   drift that crosses a rounding boundary moves a printed digit; the
   mitigation is the same as M1's: replicate C's op order exactly, and
   treat any surviving last-ulp divergence as a ledgered ruling with a
   measured ε, never a whitelist entry (M1 design §6 gate 1 discipline).
4. **sfdp multilevel determinism** — coarsening matchings and quadtree
   construction must reproduce C's tie-breaks (Multilevel.c, QuadTree.c —
   UNVERIFIED internals, the wave's distill owns them); plus per-level
   reseeding makes the sequence order-sensitive in a way the other
   engines are not. Highest single-engine risk; scheduled last.
5. **The once-per-process stub** (sfdp) — `static atomic_flag once`
   (overlap.c:591) is process state, not engine state; the port models it
   as a Job-scoped (per-run) flag. Risk: accidentally making it per-graph
   in the multi-graph `-o` path. Pin: a two-graph input file where only
   the first gets the error line. UNVERIFIED by probe (multi-graph stdin
   not probed — W8 pins it live).
6. **`-K`/`layout=` diagnostics** — T12-frozen and probe-backed (A12);
   low risk; re-pinned per spelling in W1.
7. **dim > 2** — solver-side only; `z` writeback is canon-observable;
   svg stays 2D (A3). Risk is forgetting `addZ`'s `N_z` gate (only when
   the `z` attr is DECLARED — neatoinit.c:1308 `Ndim >= 3 && N_z`) and
   `GD_odim`'s effect on emit. UNVERIFIED: `dim`/`dimen` mismatches
   (dim=2, dimen=3) — wave pins.
8. **nop/`-n` interactions** — `Nop` is process-global in C, reset by
   fdpSplines (layout.c:1057), read by neatosplines at 4 sites; the port
   carries it as `Layout::nop_level` today. Risk: level 3's first-bezier
   reuse clipping path (neatosplines.c:656–668) and the interplay with
   `-Kfdp -n2` (Nop reset before splines). Pinned in W5/W7.
9. **DIGCOLA/IPSEPCOLA reach** (§9 decision): `mode=hier`/`mode=ipsep`
   pull constrained_majorization*.c + quad_prog_vpsc.c + lib/vpsc; the
   corpus never sets them, but full-functionality parity says they are in
   scope — cost ≈ 2.5k lines if ratified, deferred to a post-signature
   wave (W5b) if the signature says "port", or P24 loud boundaries with
   the anchor if not.
10. **`overlap=` non-Voronoi arms** (§9 decision): `cAdjust`
    (constraint.c, AM_ORTHO*) and `vpscAdjust` (lib/vpsc, AM_VPSC) are
    compiled in; AM_COMPRESS/AM_NSCALE (scAdjust) are small and IN W1.
    Same boundary-vs-port decision as 9.
11. **Model mutations leaking into canon** (patchwork shape, twopi root,
    neato z) — the same class M1 §3.3 handled for dot's rank mutation;
    risk is forgetting one (the write side must see them as ordinary
    attribute state). The canon sweep per engine (§6.2 gate 2) is the net.
12. **Corpus-size effects on goldens** — engines run the whole 87 on every
    wave (8 groups × 87 × 3 formats); goldens are oracle-regenerated and
    gitignored, floors per group; the sweep cost is minutes, not hours
    (the dot sweep is the same size today).

## 9. Explicitly NOT decided by this doc

1. **Perf bars** — M2 records per-engine perf tables at each close
   (§6.2 item 5) and sets no bar. A bar needs a user ruling.
2. **Wave reordering** — §7's order is a proposal with dependency
   reasoning; the signature owns the order. The only order-sensitivity in
   the plan itself is W1-first (hard) and neato-before-the-other-springs
   (strong but swappable per §7's DEVIATION note).
3. **Feature subsetting** — NONE, per the M1 bar: every feature the
   reference build's engines actually execute on reachable input is in
   scope. Two cost questions nevertheless need the signature because they
   change the wave count, not the bar:
   * **DIGCOLA/IPSEPCOLA** (`mode=hier`, `mode=ipsep`; config.h:17/:258
     both defined): port in a W5b (≈2.5k lines: constrained
     majorization + vpsc), or hold at the P24 loud boundary naming the
     anchor? The corpus never reaches them (0 files set `mode=`).
   * **`overlap=` constraint arms** (`ortho*`, `vpsc`; cAdjust +
     lib/vpsc): same question. The corpus reaches only AM_NONE and
     AM_VOR (`overlap=false` → Voronoi in this build, probe-verified).
   The doc's default, if the signature is silent: port both, sequenced as
   W5b/W5c after sfdp — the full-functionality reading — at the stated
   cost.
4. **Per-tool binaries** (`neato`, `fdp`, … as argv[0]) — neither build
   has them; out of scope (§2).

## Appendix A — probe log (all against ref-root/bin/dot, 2026-10-03)

* **A1** `-Kneato -Tsvg t1.gv` (4-node undirected) twice → byte-identical.
* **A2** all seven engines, same protocol → byte-identical per engine.
* **A3** `-Kneato -Gdim=3 -Tcanon/-Tsvg` on `node [z=5]; a--b`: canon
  prints `graph [dim=3]`, `z=5` default and per-node `z=33.678597` /
  `z=-33.678597` (the addZ writeback, `%lf` form); svg rc 0, 2D geometry.
  Pinned pos (`pos="0,0!"`) still receives solver z values.
* **A4** `-Tsvg` per engine on t1.gv: neato/fdp/sfdp/twopi/circo/osage
  emit 4 edge groups; **patchwork emits none**; geometry-only
  differences otherwise.
* **A5** `-Ktwopi -Tcanon` digraph: no `root` in output without the attr;
  `-Groot=b` ⇒ `graph [root=b]` in canon (the agset writeback).
* **A6** corpus sweep rc (svg): neato 87/87, fdp 87/87, sfdp 1/87,
  twopi 87/87, circo 87/87, patchwork 87/87, osage 87/87.
* **A7** sfdp: stderr `Error: remove_overlap: Graphviz not built with
  triangulation library`, rc 1, **full SVG written** (2300–9000 B);
  only `custom-empty.gv` exits 0 (0 nodes ⇒ the `agnnodes(g)` guard,
  sfdpinit.c:232).
* **A8** `-Kfdp corpus/awilliams.gv` (`overlap=prism`): `Warning: Overlap
  value "prism" unsupported - ignored`, rc 0 — adjust.c:828 + the
  GTS-less table fallthrough to AM_VOR (adjust.c:797–799).
* **A9** 3-node forced-overlap graph (`width=3` boxes): `-Goverlap=false`
  ≡ `-Goverlap=voronoi` (byte-identical svg), `-Goverlap=true` ≡ unset
  (byte-identical), false/vor differ from true/none (1732 vs 1808 bytes)
  — **overlap=false runs Voronoi removal in this build**.
* **A10** ngk10_4.gv with vs without `overlap=false`: neato svg 34940 vs
  32501 B, twopi 35828 vs 32514 B (vAdjust moves nodes ⇒ the Voronoi
  stack is corpus-required); circo 34338 == 34338 (no movement there).
* **A11** `dot -n2 -Kneato` on a pos-less graph: `Error: node a in graph
  %1 has no position` + `as required by the -n flag` (the `%1` anonymous
  graph name — the A3 clobber-alias class, ledger #37), output still
  written; `dot -n2 -Kfdp`: normal output, no error (fdp ignores Nop;
  layout.c:1057 resets it).
* **A12** `-Glayout=neato` ⇒ canon echoes `graph [layout=neato]`;
  `-Glayout=bogus` ⇒ the two frozen error lines, rc 1.
* **A13** corpus stderr per engine: only the known renderer warnings plus
  fdp prism (A8), osage margin-touch ×3 (neatosplines.c:625), and the
  chkPort port warning under every engine (already ported).
* **A14** reference `bin/` contents: one layout binary (`dot`) + graph
  tools (`nop`, `ccomps`, `gc`, …); no `neato`/`fdp`/… binaries.

## Appendix B — RNG grep (VERIFIED complete for the seven engine dirs +
shared files)

`grep -rn "srand|rand_r|drand48|rand()"` over lib/{neatogen,fdpgen,
sfdpgen,twopigen,circogen,patchwork,osage,common,pack,sparse}: the only
hits are the §4.1 table's rows plus sgd.c's `#include <neatogen/
randomkit.h>` — which is why a SECOND grep for the `rk_` namespace ran:
`rk_seed`/`rk_interval`/`rk_double`/`rk_ulong` across all engine dirs hits
only randomkit.c itself and sgd.c:32/:213. twopigen, circogen, patchwork,
osage have **zero** RNG sites under either spelling. `random()`,
`rand_r`, `getrandom`: no hits. The only drand48 definition sites are
utils.c's fallback (compiled out) and lib/sparse/general.c's `drand()`
(the rand()/RAND_MAX one-liner).

## 10. Signature (2026-10-03)

The three §9 questions, answered:

1. **Wave order**: §7's order ADOPTED as documented — W1 plumbing → W2
   patchwork → W3 osage → W4 twopi → W5 neato → W6 circo → W7 fdp →
   W8 sfdp. (The §7 DEVIATION stands: circo does not depend on neato's
   solver; neato is sequenced first as the deepest float+RNG surface on
   which fdp/sfdp build. W5/W6 remain swappable by future ruling.)
2. **DIGCOLA/IPSEPCOLA + overlap= constraint arms**: PORT — W5b
   (constrained majorization + lib/vpsc, ≈2.5k lines) and W5c (cAdjust +
   vpscAdjust) after W8, the full-functionality reading. No loud
   boundaries for these surfaces.
3. **Perf**: measurement-only during M2 — per-engine 10-file min-of-5
   tables at each close, PLUS a loose sanity ceiling: per-engine TOTAL
   ratio_perf ≤ 2.0 gates the close (the T9-original bar; nothing
   pathological may land). NO per-file < 1.0 bar for M2 — a dedicated
   optimization phase (the dot T9/T10/T11 pattern) follows M2's
   functional completion, with its stop rule set when that phase is
   chartered.
