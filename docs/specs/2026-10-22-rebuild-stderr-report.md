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
