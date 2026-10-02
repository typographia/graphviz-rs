# Allocation-tier evidence audit (2026-10-02, post-T9)

Read-only DEV-008 evidence wave on master @ ddff5cb, kernel 7.0.0-34.
Nothing landed. Triggered by the user's question "考虑引入内存池?" after
T9 close. Raw DHAT artifacts in /tmp (volatile); this doc carries the
durable numbers.

## Measurement corrections (§7.7 discipline — both figures were recorded in ledger #34)

1. **The "30.7× malloc gap" was a symbol-scope artifact.** It compared our
   malloc() against C's malloc() — but C's discipline is calloc-heavy
   (`gv_calloc` is C's primary allocator: 563,607 callocs on wideflat-m).
   Apples-to-apples allocation calls: ours 3,696,109 vs ref 783,323 =
   **4.7×** (free-side family total 7.24M vs 1.70M = 4.3×). Cross-file
   alloc-call ratios: clusters 1.9-2.1, crossings 2.8-3.0, layered 2.8,
   htmltables 5.7, mixed 3.6, wideflat 4.7.
2. **"C pools its graph records via lib/cgraph/mem.c" is FALSE for
   16.1.0** — that file does not exist (historic cgraph pool removed
   upstream). `lib/util/arena.c` exists (16 KiB bump chunks) but is used
   only by lib/expr + neatogen Voronoi; **the dot path never touches
   it** — C's 783k calls on wideflat-m are raw calloc/malloc through
   gv_calloc/gv_strdup/gv_strndup. Consequence: matching C's allocation
   count is NOT parity work; the data models differ structurally (our
   Vec<NodeInfo>/Vec<EdgeInfo> is already allocation-wise better than
   C's per-object calloc). C's count is dominated by the same class as
   ours — string churn — just ~5× fewer of them (gvprintdouble formats
   floats into `char buf[50]` with zero heap per coordinate; labels are
   pointers, not deep clones; flex/bison hand out scanner-buffer
   pointers with one strdup at bind).

## DHAT attribution (whole-run, exact; block totals match uprobe within 100)

wideflat-m: 433.0 MB in 3,696,012 blocks; peak live 119.6 MB; ~72% of
bytes are churn. htmltables-m: 350.5 MB / 2.95M blocks. crossings-l:
148.5 MB / 0.67M. clusters-l: 449.7 MB / 1.39M.

Family rollup, % of blocks (wideflat / htmltables / crossings-l /
clusters-l):

| family | wideflat | htmltables | crossings-l | clusters-l |
|---|---|---|---|---|
| F1 float-format String churn | 30.7% | 16.8% | 37.8% | 18.8% |
| F3 label/text/shape churn | 26.4% | 63.7% | 15.0% | 15.4% |
| F5 dot layout state | 11.6% | 5.0% | 7.8% | 46.2% |
| F4 spline routing scratch | 11.4% | 3.0% | 22.1% | 8.0% |
| F6 rich/render emit | 9.2% | 5.9% | 6.9% | 4.9% |
| F2 lexer/parser strings | 6.2% | 3.2% | 6.3% | 3.1% |
| F7 cgraph model | 2.8% | 1.8% | 3.2% | 2.4% |
| F8 cdt dict | 1.6% | 0.3% | 1.0% | 1.1% |

F5 dominates BYTES everywhere (40-81%) but as per-graph records —
pooling-irrelevant. Top wideflat site: **every SVG coordinate allocates
2-3 Strings** (fmt::assemble render/fmt.rs:435 + fmt_finite fmt.rs:317 +
print_double rich/mod.rs:343/345 = 1,135,542 blocks), thrown away at
`.as_bytes()`.

## Classification verdict

- (a) per-graph-lifetime records: **already 1-2 allocations per graph —
  NOT the problem. C is worse here. No pool/arena justified.**
- (b) per-iteration temps (scratch/reuse): graph_out_edges/_in_edges
  (state.rs:1868), pathplan routespl/growops/loadtriangle, cdt pre-size.
- (c) string churn: F1 + html Lexer::peek Tok clones + lexer keyword
  lowercase + agcontains_node name clones + project_latin1/escape_xml
  Vec + edge_comment/edge_title.
- (d) intrinsic: EdgeInfo bytes (134.4 MB in 3 blocks — struct diet, its
  own pass), write_svg output Vec growth (streaming candidate).

## Win bounds (allocator family cycles share: wideflat 13.7%, htmltables
15.5%, corpus median ~2.9%, crossings ~0.7-0.9%)

Assuming 60-75% family-cycle removal: wideflat ~8-10% of 236 ms,
htmltables ~9-12% of 236 ms, remaining 8 files ~1-2% combined.
**Corpus total ~1.5-2.0%** (+≤0.5pp memmove/minor-faults, which are
peak-live-bound, not churn-bound).

## Proposed bounded wave ("alloc-churn", all safe-Rust, zero-dep, no
RULEBOOK amendment; byte gates protect fidelity throughout)

1. `fmt_f`/`print_double` → caller-owned buffer (`fmt_f_into(&mut
   Vec<u8>, …)`); render::fmt stays the only float→text channel. −1.14M
   blocks wideflat / −495k htmltables. LOW risk.
2. html `Lexer::peek` → borrow the lookahead Tok (html.rs:1265). ~−180k
   htmltables. LOW-MED.
3. lexer `token_name` no-alloc lowercase + `Cow`/&str token text where
   not retained (lexer.rs:847/:689, parser.rs:601). ~−90k. LOW.
4. `agcontains_node` borrowed name lookup (mincross.rs:432). −107k
   wideflat. LOW-MED (Dict lookup by &str).
5. `graph_out_edges`/`graph_in_edges` → DotState scratch host or
   iterator (state.rs:1868). −100k+ wideflat. LOW-MED (RefCell shape).
6. pathplan/routespl routing scratch host (pathplan.rs:779/:1682/:738).
   ~−115k. LOW-MED.
7. `edge_comment`/`edge_title` + `project_latin1`/`escape_xml` no-Vec
   paths (rich/mod.rs:5931/:5951/:362, text.rs:51). ~−190k. LOW.

Deferred (flagged, not bundled): `TextLabel` → `Rc`/`Cow` (~−290k
wideflat; MEDIUM aliasing risk vs later label placement); EdgeInfo
struct diet (bytes/minor-faults; needs its own pass); write_svg
streaming (C streams via gvwrite).

## Recommendation

NO general memory-pool wave (per-graph records already 1-2 allocs; C's
dot path doesn't pool either). A bounded alloc-churn wave (items 1-7)
is the honest lever: ~1.5-2.0% corpus, ~8-12% on the two hottest
files, pushing wideflat 0.78→~0.71 and htmltables 0.76→~0.68. Ruling 6
is already met; this wave is beyond the stop rule → user ratification
required.

## Outcome (2026-10-02 wave close — controller correction + measured yield)

The wave ran as T10 (user-ratified; 6 of 7 items landed, RULEBOOK
ledger #35). Two corrections to this document, per §7.7:

1. **Item 5's "−100k+ wideflat" was misattributed.** The 110k
   `graph_out_edges` calls mostly enumerate EMPTY out-lists (zero
   allocations); the implementer measured the real conversion win at
   −9,324 blocks = −0.4% wideflat and dropped the item
   (no-pay-no-complexity).
2. **The wall-time projection above did not materialize.** Measured on
   master @ a62f79b (two official min-of-5 runs, 2026-10-02): blocks
   −34% summed (wideflat-m 3,696,012→2,211,848 = −40%; crossings-l
   −47%; htmltables-m −23%) bought **≈0% wall time** (TOTAL ratio_perf
   0.79/0.78 vs 0.77/0.78 at T9 close — within noise). Below the
   glibc-tcache floor, block-count reduction is not a wall-time proxy:
   the 60-75%-family-cycle-removal assumption behind the 8-12%
   projection over-attributed cycles to the allocation calls
   themselves. Any future alloc-shaped wave needs a peak-live/bytes
   goal (EdgeInfo 134.4 MB in 3 blocks is the remaining big lever) or
   a proven allocator bottleneck.

Pool verdict post-T10 (kept open per ruling 7): remaining blocks are
92-93% <256 B short-lived strings/vecs; a scoped arena over the render
phase's small-String churn would realistically buy ~1-2% corpus
(~3-6% wideflat/htmltables). Recommendation unchanged: no general pool;
the scoped arena is the highest-density target if the last cycles are
ever wanted.
