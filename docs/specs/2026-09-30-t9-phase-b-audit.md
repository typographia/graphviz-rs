# T9 Phase B — architecture/data-flow audit (2026-09-30)

Auditor: opus, read-only, master @ 62e8005. Method: perf record (-F 997,
dwarf callchains) on BOTH binaries (port: throwaway symbolized build in
/tmp, `CARGO_PROFILE_PERF_STRIP=false CARGO_PROFILE_PERF_DEBUG=true`; the
committed gate binary was never touched — `[profile.perf]` inherits
strip/lto), plus wall-clock probes and per-call-site arithmetic. Corpus-perf
taskset -c 2,3 throughout. No repo file edited; tree clean at close.

**Executive summary.** The four slow bands are NOT explained by the
subsystems the brief suspected. The port loses its time in the **cgraph
model layer and the lexer**, which in C are O(1)-per-element dict/list
walks and in the port are linear scans with per-call allocations:

1. **F1** `graph_out_edges`/`root_out_edges`/`members_of` — every
   `agfstnode`/`agfstout` walk rebuilds an O(E_root) identity table (and
   allocates it) per node. 61.7 % of wideflat, 9-17 % of every other band;
   owns most of the port's malloc/cfree/memmove share.
2. **F2** lexer/parser per-token O(line-length) rescans — quadratic on
   long lines; wideflat's single 10000-node `rank=same` line pays ~0.5 s.
3. **F3** postproc/dotinit per-node all-edge filters — `gv_postprocess`
   5.3-5.8 % self-time on all four slow bands vs **0.17-0.34 %** in C
   (same files).

Top-3 landed → estimated total ≈ 6.5-6.9 s vs ref 5.91 s →
**ratio_perf ≈ 1.10-1.17** (from 1.75), ~80-85 % of the honest gap.

## Findings (ranked by expected total-gap closure)

Each finding: (b) port anchors + C contrast, (c) classes/impact,
(d) confidence + falsifier, (e) correctness risk. Gates for any fix:
corpus 87/87 ε=0 + fuzz + perf-corpus `--check` byte-exact + diagnostics
bytes byte-exact (DEV-009).

### F1 — cgraph enumeration: per-node O(E_root) scan + allocation (HIGH)

**(b)** `graphviz/src/layout/dot/state.rs:1612-1634` (`graph_out_edges`:
builds `identity` = all root edges `(tail,head,key,idx)`, filters the
subgraph's edge list, linear-`find`s each hit, plus a `path.clone()`),
`state.rs:1601-1605` (`root_out_edges`: full edge filter per node),
`state.rs:1590-1596` (`members_of`: O(V_root) membership probes).
Per-node callers: class1.rs:66-69; rank.rs:147-148, :216-217+:236-247
(cleanup1, two passes), :1173-1183; mincross.rs:1594, :2348;
dotsplines.rs:455-456; postproc.rs:606/:684; sameport.rs:80-82; conc.rs:267;
pack.rs:641/649/693/1373; dotinit.rs:212-214; rank.rs:574.
**C**: lib/cgraph/edge.c:28-58 — `agfstout`/`agnxtout` walk the per-node
out-sequence dict, O(1) per edge, ordered by `agedgeseqcmpf`
(edge.c:381-396) = (head AGSEQ, edge AGSEQ).

**(c)** wideflat ~2.2-2.4 s of its 3.35 s gap; layered ~240-290 ms;
clusters ~195 ms; htmltables ~75 ms. **Total ≈ 2.7-3.0 s ≈ 60-68 % of the
4.43 s gap**, plus most of the allocator share (each call allocates
32 B/edge × ~10⁴-10⁵ calls).

**(d)** HIGH — profile + call-site arithmetic close the wideflat gap to
~5 %. Falsifier: crossings-m/mixed-m at parity ✓ consistent (V×E 10²-10³×
smaller).

**(e)** LOW-MED, mechanical but two exactness constraints: (i) cached
per-tail lists sorted by `(head arena index, edge arena index)` — the
arena index IS the edge AGSEQ; (ii) the model IS mutated during layout
(rank.rs:672-689 `install_edge_up` pushes images, rank.rs:663-670
`delete_node` retains) — a safe shape is a lazily built per-(graph, stamp)
index with a stamp that every mutation site bumps. Keep the identity-triple
→ root-index mapping exactly. No diagnostics path goes through this code.

### F2 — lexer/parser per-token O(line-length) rescan (HIGH)

**(b)** `graphviz/src/cgraph/lexer.rs:303-306` (`scan()` calls
`column_at(self.pos)` per token), `lexer.rs:816-822` (`column_at` =
`from_utf8_lossy(...).chars().count()`), `graphviz/src/cgraph/parser.rs:296-306`
(`advance()` calls `offset(token_line, cur_col)` per token),
`parser.rs:329-340` (`offset` re-walks chars from line start). **C**: flex
maintains yylloc incrementally, O(1) per token.

**(c)** wideflat ~0.45-0.55 s (Utf8Chunks 7.89 % + parser::offset 6.64 %).
Isolated 10000-node no-edge variant still shows 14.7 % + 7.5 % — the
quadratic survives with zero edges. Negligible elsewhere.

**(d)** HIGH (profile symbol + exact loop shape). Falsifier: short-line
classes show no share ✓ observed.

**(e)** LOW-MED. `offset(token_line, token_column)` provably equals the
token's byte start — recording the token byte offset in the lexer is
byte-identical on normal input. MUST keep: the `#line`-renumber saturation
path's best-effort behavior (parser.rs:329-339) and `lexeme()`'s EOF `@`
special case (parser.rs:310-318). Observable = diagnostics bytes only;
lexer_c/canon_fuzz/html_diag_c cover them.

### F3 — postproc/dotinit per-node all-edge filters (HIGH)

**(b)** `graphviz/src/layout/dot/postproc.rs:375-383` (`translate_drawing`
filters ALL edges per node, sorts per node), `postproc.rs:606`/`:684`
(`addXLabels` two walks, `root_out_edges` per node),
`dotinit.rs:212-218` (identical per-tail filter+sort). **C**: postproc.c:153-175,
postproc.c:428-464 walk `agfstout` lists — O(E) total.

**(c)** flat ~5.3-5.8 % on all four bands: wideflat ~212 ms, layered-m ~45 ms,
htmltables ~26 ms, clusters ~85 ms l. **Total ≈ 0.35-0.45 s ≈ 8-10 %.**

**(d)** HIGH — present on every band; C contrast 15-25×.

**(e)** LOW — bucket edges by tail once (O(E log E) total, same
`(head, index)` sort key), reuse across the three consumers. No
output-visible state.

### F4 — model layer has no edge dict: O(E²) install/lookup (MED-HIGH)

**(b)** `graphviz/src/cgraph/model.rs:819-823` (`edge_position` linear),
:831-886 (`add_edge` up to 4 `find_edge` scans), :887-902 (`install_edge_up`
one scan per ancestor level + clone), :1071-1078 (`attr_def` O(depth)
re-descents), :1093-1108 (`default_attrs_html` O(depth²) + merge). Mirror:
rank.rs:690-694 (`holds_edge`), rank.rs:663-670. **C**: edge.c:126-140
(`agedge` probes the DT dict O(1); `installedge` edge.c:160-175).

**(c)** wideflat ~0.2 s; clusters ~20-40 ms; the term that grows
quadratically if the corpus grows.

**(d)** MED-HIGH (profile-backed on wideflat). Falsifier: mixed-m parity ✓.

**(e)** LOW for a lookup-only side index — RULEBOOK §1: a table never
iterated (pure lookup) does not influence enumeration order; the
concrete choice (dict vs HashMap) is a controller ruling, recorded in the
C3 dispatch. Strict-graph refusal order, `EdgeSlot` semantics,
`ok_to_make_edge` behavior preserved (canon 87/87 + fuzz gate it).
`default_attrs_html` caching preserves bytes iff merge order + final
name-sort (model.rs:1106) kept.

### F5 — ns.rs gratuitous per-visit Vec clones (MED)

**(b)** `graphviz/src/layout/dot/ns.rs:316/:332/:358/:370/:1485/:1497`
(clone from shared `&DotState`), `:1016/:1022` (`rerank` needs an index
loop — `&mut`). **C**: ns.c iterates `ND_out(v).list` in place.

**(c)** ~0.1-0.2 s, mostly allocator share (port malloc/cfree/memmove
10-27 %/band vs <3 % C). **(d)** MED — falsifier: if a clone-removal patch
moves >0.3 s on layered, ranking was wrong; absolute `enter_edge` times
are C-parity (probe: C 0.43 s vs port 0.43 s). **(e)** NONE (borrow
splitting; iteration order/visited sets unchanged).

### F6 — mincross accessor overhead + restore_best scratch sorts (MED-LOW)

**(b)** `mincross.rs:213-224` (`v_get`/`v_set` vs C's `GD_rank(g)[r].v[i]`),
`:1265-1296` (`restore_best` allocates+sorts per rank per call). Consumers:
medians :2243, reorder :1965, transpose_step :1118, rcross :2125.
**(c)** ~0.1-0.25 s, mostly clusters-l (mincross block 2.2× C absolute;
attribution confounded by LTO inlining). **(d)** MED-LOW — falsifier: hoist
the rank slice in the four consumers; if clusters-l moves <50 ms, drop.
**(e)** LOW — slice-hoisting semantics-identical; keys unique within a rank,
stability unobservable (documented at site).

### F7 — position.rs borrow-driven rank-row/children clones (hygiene)

position.rs:369/:781/:1308/:1622 (whole `RankInfo` rows), :997/:1170/
:1512/:1533 (rank `v` Vecs), :735/:818/:875/:1061/:1116/:1340/:1360/:1370
(recursive walks). Negligible—listed so Phase C does not mistake these for
the cause. Risk NONE.

### F8 — RULEBOOK §6 item 8 lead root-caused: `Graph::attr` O(depth²) (NOT T9)

Profiled 77 k samples on the 3331-deep input: `Graph::attr` 66.2 % +
`default_attrs_html` 33.1 % (model.rs:1113-1125 → subgraph(path) O(depth),
:1071-1078, :1093-1108). The `#[ignore]`d pins: tests/parser.rs:656/:879
(3331 parses; 3332 → "memory exhausted"). Corpus depth ≤ 3 — NOT a T9
factor; fuzz/CLI latency only (35 s vs C sub-second). A per-graph cached
effective-attr table preserves bytes iff merge order + name-sort kept.
Flagged, not proposed for T9.

## Falsified brief hypotheses (negative results, keep)

- **wideflat ≠ position/coordinates**: port `dot_position` 0.05 %;
  C's wideflat run is dominated by spline routing + emit (Pshortestpath
  5.2 %, reallyroutespline 5.1 %, limitBoxes 4.6 %, fwrite 5.2 %) — the
  port matches those absolute costs; its excess is F1-F4, all upstream.
- **dotsplines not implicated**: crossings at parity; wideflat
  dotsplines ≈ 0.4 %.
- **htmltables ≠ html parse/size/draw**: `html::Lexer::produce` 1.79 %,
  `AttrList::get` 1.26 % — the band's gap is F1 + allocator + F3.
- **ns is not a port defect**: absolute `enter_edge` times are equal;
  ns *shares* look smaller in the port because F1 inflates the denominator.

## Measurement notes

- HEAD 62e8005; `target/perf/dot` postdates every graphviz/src file
  (`find -newer` verified). taskset -c 2,3; powersave noise (one 8.9 s
  outlier in 6 wideflat timings — min-of-N used).
- perf record on wideflat (×3 stripped + ×1 symbolized), layered-m,
  clusters-m/l, htmltables-m, wideflat-no-edges, deep-3331 (port,
  symbolized) and the same set on the C reference (has symbols);
  `perf stat` instruction counts port 19.2 G vs ref 7.6 G on the no-edge
  probe.
- Wall probes: no-edge 10000-node wideflat port 0.86-0.96 s vs ref
  0.474-0.498 s; full wideflat port 3.68 s vs ref 0.317-0.942 s.
  Gap accounting F1+F2+F3+F4 ≈ 3.3 s of the 3.35 s wideflat gap.
