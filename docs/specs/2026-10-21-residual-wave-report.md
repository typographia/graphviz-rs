# Post-gate residual wave — 2026-10-21

Scope: the residual-defect hunt after the production gate (`4b79dcc`),
concentrated on neato/fdp/sfdp — the engines the previous migration period
left least settled.  Contract unchanged: byte-exact output against the
pinned reference build (`cross-validate/ref-root/bin/dot`).

## 1. Defects closed

| id | witness | root cause | fix |
|---|---|---|---|
| R1 | `neato dot g143` — cluster_0 `bb` LLx `7.1054e-15` vs `0` | C's `shiftGraphs` (pack.c:1060-1065) moves **both** `ND_pos` (inches, by `PS2INCH(dx)`) and `ND_coord` (points, by `dx`). The two diverge by ~2^-47, and `addCluster`'s `compute_bb` (utils.c:650) reads `coord(n) = POINTS_PER_INCH * ND_pos(n)`, not the `ND_coord` copy. The port moved only the point copy. | `neato/engine.rs`: `pack_path` also shifts the inch copy; the root `compute_bb` and the cluster-bb loop read it. |
| R2 | `sfdp g099`, `sfdp g111` — stderr missing `Warning: Overlap value "prism" unsupported - ignored` / `Error: bad label format <TABLE>…` | C's `agerrorf`/`agwarningf` print at raise time; the port's sink-drain design dropped the text when a later `abort()` (splines.c:1277) ended the run. | `sfdp/mod.rs` (both drain loops) and `support/nodeinit.rs`: print eagerly, keep the level count only. |
| R3 | `fdp` port-node frees | `agdelete(cg, n)` (layout.c:847-848) frees a port's `Agnode_t` chunk between sibling recursions; `freeDerivedGraph`'s `agclose` must not free it again. The port freed all nodes at the end only. | `fdp/layout.rs` + `fdp/cshadow.rs`: per-port free at the delete site, `deleted_ports` filter on the end-of-level release. |
| R4 | `fdp` duplicated `bad label format` | `RouterTables::build` re-ran `common_init_node`, which `fdp_init_node_edge` (fdpinit.c:99) already ran once. | `RouterTables::build_silent` on the fdp call sites. |

## 2. Residual (4 / 5 120)

`fdp` `g027` (svg/dot/plain) and `fdp` `g047` (dot).  Both are the same
class: the 0x70-class heap-address shadow that fdp's `deriveGraph` edge
direction (`hd > tl`, layout.c:466-469) and `genPorts` walk direction
(`n < other`, :634) read.

For `g047` the first divergence is the **initial** tLayout position of one
node in the second cluster's derived graph: `initPositions` averages a
node's positioned neighbours in `agfstedge` order, and the order differs
because the port's shadow gives the cluster-level derived nodes a different
relative address order than the reference (C: `n1 > n3 > n5 > p3 > p4 > p5 >
p6`; port: `n3 < n1 < n5 < p3 < …`).  The accumulation then differs by a
few ULP, tLayout amplifies it over 300 iterations, and the cluster's
`ND_pos − ND_height/2` residue surfaces as `bb` LLy `-1.5987e-14` vs `0`.

Modeling experiment (not kept): `agclose(dg)` does free the derived graph's
eight dict chunks (layout.c:225), and adding that to the shadow fixes
`g047` — but it moves `g092` (three legs) because the same model then
over-supplies the free list for a larger cluster.  No single dict-chunk
count (0/2/4/6/8) satisfies both graphs, so the model is left at its
pre-wave shape (4/5 120) rather than trading one witness for three.

## 3. Battery

- `sweep_formats.sh` (8 engines × 5 formats × 100 corpus): **3 987/4 000
  byte-identical**, 5 CRASH_FOR_CRASH, 8 DEV-004, **0 failures**.
- 160-graph random differential (8 engines × 4 formats): **4/5 120**
  (the two fdp witnesses above).
- `cargo test` (debug): **497 passed, 0 failed**.
- `cargo test --release`: green; `-- --ignored`: **194 passed, 0 failed**.
- `cargo clippy --release --all-targets`: **0 warnings**.
- `cargo build -p graphviz-rs-web --target wasm32-unknown-unknown`: builds.
