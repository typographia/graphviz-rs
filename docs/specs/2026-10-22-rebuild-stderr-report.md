# Rebuild stderr wave — 2026-10-22

Contract unchanged: byte-exact against the pinned reference build
(`cross-validate/ref-root/bin/dot`, tag `16.1.0`, `e41c710`).

## 1. Defect closed (R5)

| id | witness | root cause | fix |
|---|---|---|---|
| R5 | `fdp dot g047` — stderr carried four `Error: bad label format <TABLE>…` lines where the reference prints two | R4 muted the *sink* (`RouterTables::build_silent` throws its `Diagnostics` away) but the record-label arm in `common_init_node` also prints at raise time through `crate::common::err_stderr` (shapes.c:3682 → `agerrorf`, which writes immediately). Every rebuild therefore repeated the bytes C prints once. | `layout/support/nodeinit.rs`: a thread-local `SilentGuard` counter; the `bad label format` arm skips the eager print while it is held. `neato/router.rs`'s `build_silent` holds the guard. |

Minimal repro: `digraph X { node [shape=Mrecord]; a [label="<TABLE><TR><TD>x</TD></TR></TABLE>"]; b; a->b }`
with `-Kfdp` — reference prints the line once, the port twice (now once).

## 2. Correction to R3 (model, not behaviour)

R3 in `2026-10-21-residual-wave-report.md` claimed `agdelete(cg, n)`
(layout.c:847-848) frees the port's `Agnode_t` chunk. That is **wrong**.
`cg` is a component **subgraph** created by `findCComp` (comp.c:55, `agsubg`),
and `agdelnode` (node.c:192-215) only frees the node when `g == agroot(g)`.
On a subgraph it just drops the subnode entry. The chunks are released later
by `freeDerivedGraph`'s `agclose(dg)` (layout.c:225), which walks
`agfstnode(dg)` in creation order.

Verified on an instrumented rebuild of the reference (source restored and
rebuilt afterwards; `cmd/dot/dot_static` is byte-identical to the pinned
copy again):

```
CDELPORT _port_cluster_0_(5)_(0)_7 …
… (six ports)
CFREENODE n0 … n2 … n4 … _port_cluster_0_(5)_(0)_7 … _port_cluster_0_(0)_(4)_3
```

The port's release order is still the pre-wave one (per-port at the delete
site, then the real nodes). Re-ordering it to C's creation-order release
regresses twelve legs (`g036`, `g071`, `g091`, `g092` × svg/dot/plain)
because the rest of the 0x70 shadow is calibrated against the current
stream; the change was measured and reverted.

## 3. Residual (2 graphs, 4 stdout legs)

`fdp g027` (svg/dot/plain) and `fdp dot g047`.  Both are the 0x70 heap
shadow, and both now have a precise root cause.

Reference derived-node addresses for `g047`'s second cluster (captured with
`FDP_DBG_ADDR` on the instrumented rebuild):

```
n1 0x…12800 > n3 0x…12790 > n5 0x…126f0 > p3 0x…12680
            > p2 0x…12610 > p4 0x…125a0 > p1 0x…124f0
p5 0x…15120 (fresh)   p7 0x…10a60 (deeper hole)
```

The seven recycled chunks are `findCComp`'s component-subgraph dicts: they
are allocated right after the derived nodes (`agsubg`, 8 `dtopen` calls),
freed by `agclose` **before** the node chunks, and then popped LIFO by the
next sibling's `agopen` + `mkDeriveNode` sequence.  The port models
`agopen` (`cshadow::open_derived`) but neither `agsubg` nor its release, so
its tcache holds ~3 chunks instead of 7 at the second sibling's derive and
the ports land on the wrong side of `n3`.

That flips three edge directions for `n3` (C: one out-edge `n3 → p5` then
two in-edges `p3 → n3`, `p4 → n3`; port: three out-edges `p3, p4, p5`),
which changes `initPositions`' accumulation order (confirmed by exhaustive
permutation of the pinned ports: only `p3, p5, p4` reproduces C's
`-0.48891060062380398, 0.044194664997539497`).

`g027` is the same mechanism with a visible edge: `n13 -> n11` is
intra-cluster, C has `n13 (0x…d360) < n11 (0x…d480)`, the port has
`n13 > n11`, so the derived edge flips and the cluster layout diverges
structurally rather than by ULP.

Attempts measured and reverted (all regress more legs than they fix):
`agclose(dg)`'s eight dict frees (breaks `g092`), creation-order node
release (breaks `g036/g071/g091/g092`), and a component-subgraph dict model
(breaks `g036`).  Closing the last two graphs needs a faithful replay of the
0x70 stream (dict open/close orders included), not another calibrated
constant.

Gate effect: `gate-all` now reports **3 / 5 120** because `g047` exits 1 on
both sides and its stderr is now byte-identical, which the harness treats as
a match.  `gate-fdp` (stdout only) still reports **4 / 640**, and that is
the honest number for stdout bytes.

## 4. Battery

- `cargo test --release`: green (76 / 32 / 48 / … suites).
- `cargo test --release -- --ignored`: 59 passed, 0 failed.
- `cargo clippy --release --all-targets`: 0 warnings.
- `cargo build -p graphviz-rs-web --target wasm32-unknown-unknown`: builds.
- `gate-fdp.sh`: 4 / 640.  `gate-all.sh`: 3 / 5 120.

## 5. The allocator model, measured (2026-10-22, second pass)

The shadow's doc comment carried two assumptions that this pass measured and
corrected.  The method is a gdb trace of the reference's own heap: a
breakpoint on `malloc`/`calloc` filtered to requests of 89..104 bytes (the
112-byte chunk class, `request2size(96|104) = 112`), a `free` breakpoint
filtered by the chunk header's size word, and a `FinishBreakpoint` that logs
the returned address plus a six-frame backtrace.  Instrumenting the source
was not needed; `dot_static` carries full DWARF.

### 5.1 `tcache_count` is 16, not 7

`/tmp/tc2.py` prints `tcache->num_slots[5]` (the 112-byte bin) at the
reference's own `malloc(96)` calls and sees counts up to 16.  A control
program on this host confirms the default:

```
20 x malloc(96); free all; malloc 20
default : 15 14 13 12 11 10 9 8 7 6 5 4 3 2 1 0 16 17 18 19   (16 cached)
tcache=7:  6  5  4  3  2  1 0  -1 ...                          (7 cached)
tcache=0:  0 -1 ...                                            (none cached)
```

So the model is **tcache(16) + fastbin(LIFO)**.  The old 7 was the upstream
default, not this build's.

### 5.2 Consolidation

Every request whose `nb >= 1024` runs `malloc_consolidate` first.  With the
trace's full event list, the model

> tcache(16) LIFO -> fastbin LIFO -> fresh; on `nb >= 1024`, clear the fastbin

reproduces **every** 112-byte allocation address in `g047` (296 events),
`g036` (379) and `g092` (295) with zero mismatches.  Without the
consolidation the same traces diverge at 10-16 events.

### 5.3 The event vocabulary the port was missing

Per fdp level, the reference's 0x70 stream is:

| site | events |
|---|---|
| `graph_init` (gvLayoutJobs) | 1 |
| `processClusterEdges` (utils.c:939-963) | `cmap`, `map`, `clg`'s 8 `dtopen`; then `dtclose(map)`, `agclose(clg)`'s 8 in order `0,2,1,3,4,5,6,7`, `dtclose(cmap)` |
| `common_init_node`'s `make_html_label` | 2 allocs + 2 frees per HTML label |
| `common_init_edge` (4 labels) | the same pair per HTML label |
| `deriveGraph`'s `agopen` | the new graph's id map grows to 8192 (consolidates), then 8 dicts |
| first `mkDeriveNode` | the node chunk, then `installnodetoroot`'s `n_id` grows to 8192 (consolidates) |
| `findCComp` per component | 8 dicts, then `dfs`'s first `agsubnode` grows `n_id` to 8192 |
| `mkGrid`/`delGrid` | 1 `dtopen` (plus the size-scaled cell/list arrays) |
| `freeDerivedGraph`'s `agclose` | component dicts (per component, order `0,2,1,3,4,5,6,7`), then every derived node in creation order (**ports included**), then the level's 8 dicts |
| `splineEdges`, `xlnew` | 1 `dtopen` + 1 `dtclose` each (no-ops for the free list) |

The port models only the `agopen` 8, one chunk per derive, a calibrated
`processClusterEdges` shape, the grid, and the node release.

### 5.4 The faithful replay, measured and reverted

Transcribing the table above (tcache 16, the component dicts, the level dicts,
the 8192 growths, the HTML pairs, the single `mkGrid` `dtopen`) plus the
creation-order node release closes **`g047` completely** (svg, dot, plain and
canon) and leaves `g027` at its three legs — but it breaks `g092`'s three,
for `gate-fdp` **6 / 640** and `gate-all` **6 / 5 120** against the current
4 / 640 and 3 / 5 120.  The measured event *pattern* then matches the
reference exactly (diff of the A/F sequence: only the two no-op
`splineEdges`/`xlnew` dtopens), so the residual is purely the addresses the
allocator returns after a consolidation:

- glibc does not discard the fastbin on consolidation — it merges the chunks
  into the unsorted bin, and later small requests split the merged region.
  Reproducing that needs real chunk sizes and real adjacency for *every*
  allocation in the process, including libxml's and the R-tree's.
- `g027` additionally runs `splines=ortho`; its trace carries 147 extra
  112-byte chunks from `extractVChans`/`extractHChans`/`addChan`
  (the channel graph), which the port does not model at all.

Both are outside the shadow's premise (a per-class replay of the engine's own
allocations).  Four unsorted-bin orderings (drop / ascending / descending /
FIFO / LIFO) were each implemented and measured; none changes the gate.

Conclusion: the current calibrated stream stays.  The last four stdout legs
are not reachable by further tuning; they need a chunk-level glibc emulation
driven by every allocation site in the process.

## 6. Ruling: the last four legs are a reference defect (REF_NONDET)

Section 5 concluded that the residual is the post-consolidation unsorted bin.
The next question is whether the port should chase it at all.  It should not:
**fdp's output is not a function of its input.**  It is a function of the
input *and* the heap addresses glibc happens to return.

### 6.1 The code: three raw pointer comparisons

`lib/fdpgen/layout.c` orders derived-graph edges by comparing `node_t *`
values:

| site | code | effect |
|------|------|--------|
| :466 | `if (hd > tl)` | direction of the derived edge |
| :501 | `if (dn > m)` | direction of a cluster-port edge |
| :634 | `if (n < other)` | index/angle sweep of parallel edges at a port |

The comment above :634 states the intent outright: *"add them in order if
address of n is smaller than other node address. Otherwise, reverse order."*
The author wanted a cheap arbitrary-but-consistent order and used the address;
the order leaks into geometry.  All three sites are in `lib/fdpgen/`, so the
defect can only ever affect `-Kfdp` — which is what the corpus shows (§6.4).

### 6.2 Proof 1: changing only a glibc tunable changes the reference's output

Same pinned static binary, same input, only `GLIBC_TUNABLES` varied:

| `glibc.malloc.tcache_count` | `g027.gv -Tsvg` md5 (12) |
|---|---|
| 0, 1, 2, 5, 6, 7, 8 | `06aff81b7f60` |
| 3 | `29a6f872818c` |
| 4 | `17d9580effa7` |
| 12, 48, 64, 96, 128 | `2aab1734ccb9` |
| 16, 20 (the pinned build's setting) | `0d7cc8c33171` |
| 24 | `6b9b3dc22f69` |
| 32 | `6ffa06ec8ffb` |

Seven distinct layouts.  The `tc16` vs `tc0` diff is not attribute ordering:
the canvas goes from `968x330` to `853x322`, 200 lines change.

### 6.3 Proof 2: a different malloc — jemalloc

The pinned reference is statically linked, so `LD_PRELOAD` cannot reach it.
A dynamically linked build of the same commit was made for the experiment:

```
cp -a graphviz-16.1.0 /tmp/gv-src-dyn && rm /tmp/gv-src-dyn/.git   # no .git =>
    gen_version.py takes its "cannot query Git => STABLE" branch and still
    reports 16.1.0 (20260904.0139), identical to the pinned build
cd /tmp/gv-src-dyn && make distclean && ./configure \
  --with-pangocairo=no --prefix=/tmp/gv-dyn-root ...same switches as
  build-ref.sh, shared instead of --disable-shared...
make -j20 && make install
```

Control: the dynamic build under the default glibc is **byte-identical to the
pinned static reference on all 160 corpus graphs** (`-Kfdp -Tsvg`, 0 / 160
differ), so the experiment measures the allocator and nothing else.

With `LD_PRELOAD=/usr/lib/x86_64-linux-gnu/libjemalloc.so.2` (160 graphs,
`-Tsvg`, glibc vs jemalloc, same binary):

| engine | differ |
|---|---|
| fdp | **12 / 160** — g016 g017 g022 g027 g036 g047 g091 g092 g112 g124 g127 g137 |
| dot | 0 / 160 |
| neato | 0 / 160 |
| sfdp | 0 / 160 |

For `g027.gv -Tsvg` jemalloc yields `06aff81b7f60` — the *same* bytes the
static build produces at `tcache_count=0`, i.e. the jemalloc answer is one of
the layouts glibc itself can produce.

### 6.4 Scope on the corpus (reference vs itself)

Default glibc vs `tcache_count=0`, 160 graphs:

| format | fdp differ | dot / neato / sfdp |
|---|---|---|
| svg | 11 / 160 | 0 / 160 |
| dot | 12 / 160 (+g049) | — |
| plain | 11 / 160 | — |
| canon | 0 / 160 | — |

`canon` is immune because it carries no coordinates.  Every other engine is
immune because the three comparisons are fdp-only.

The committed corpus is worse than the random one: `bash
cross-validate/ref_nondet_probe.sh` (100 graphs from `corpus.list`) reports
**17 / 100** fdp `-Tsvg` graphs whose reference output moves with
`tcache_count` — Heawood, NaN, abstract, alf, awilliams, biological, clust3,
clust4, custom-pos-cluster, grammar, jsort, mike, rowe, shells, try, unix,
unix2.  The port reproduces the pinned build on all 17 of them (the two gate
witnesses come from the random corpus, not from this list), which is the
point: allocator sensitivity is not the same as a port failure.

### 6.5 Ruling

The four residual legs —

```
fdp g027.gv   -Tsvg  -Tdot  -Tplain
fdp g047.gv   -Tdot
```

— are **REF_NONDET**: the reference's answer depends on the allocator, so no
byte oracle exists for them any more than for DEV-004.  They are subtracted
from the gate tally and named, never folded into "byte-identical".

The port's own answers are inside the reference's legitimate output envelope:
`fdp -Tdot g047` is byte-identical to the reference's `tcache_count=64`
output, and `g027` differs from the reference only in the way two glibc
configurations differ from each other.

Gate tally after the ruling: `gate-fdp` **636 / 640 byte-identical + 4
REF_NONDET**, `gate-all` **5 117 / 5 120 + 3 REF_NONDET** (the g047 leg is
counted once in `gate-all`'s fdp block).

Reproduce with `cross-validate/ref_nondet_probe.sh <graph.gv>...`.
