# TALA 剩余优化器移植计划

Status: P1 (81c0b1a, placement annealing/compaction), P2 (36cc5c7, geometry polish: gap normalization, parallel bands, symmetry probe, equidistance, axis alignment, snap; multi-edge port spreading with SideEdgeSpacing=40 and MinPortClearance=20), and P3 (c38e02a, weakly connected component shelf bin packing with IdealGapSize=150/ContainerPadding=60, rescale, gated swap/transpose cleanup), P4 (7d7bc02, OVG visibility grid with snap ports, Dijkstra on (point, arrival axis), turn/crossing/non-center-port costs, quickRoute/L/slingshot heuristics, route flavors, postprocess swap/balance/trace), P5 (371aae0, label model for main/xlabel/head/tail labels, bounded greedy+refinement label placement with node/route/label penalties, SuppliedRoutes extended for xlabel/head/tail positions, nested multi-self-loops with left-side fallback and loop label anchoring), and P6 container/cluster support (99a0117, nested cluster discovery, hierarchical recursive layout with cluster-as-box, ContainerPadding=60 + label band, cross-cluster segment routing with soft cluster obstacles, published g.layout.clusters/cluster_paths) done, merged to master. P6 d2-specific extras (tables/SQL/sequence/ports/continuity) remain out of scope.

Current state: crate graphviz-rs has engine tala (feature layout-tala) aligned with d2 TALA plain-graph core (seed parsing/selection/scoring, layered ordering/placement, grid Dijkstra orthogonal routing, label centers). Reference: d2 clone 3c8f51c at /home/nzinfo/gv-rs-work/ref/d2/d2layouts/d2talalayout, analysis at /home/nzinfo/gv-rs-work/tala-analysis/spec.md, fixtures chain/diamond/right_branch/fork_skip.

## P1 Placement optimizer (highest value)
Source: internal/placement/tuning.go, internal/placement/stages.go:48-315, internal/lazyrand, internal/placementcost.
Port Freivalds-Glagolevs annealing + compaction into graphviz/src/layout/neato/tala.rs: deterministic per-seed Lcg48, 90*sqrt(n) passes, temperature 2*sqrt(n) -> 0.2, compaction every 9 passes factor 3, sizeless then sized phase (48000 work cap, 20 quiet passes), move set (swap/shift/transpose between adjacent ranks and siblings) limited to collision-free candidates, cost from placementcost (edge length, bent-per-edge proxy, crossings, symmetry/alignment terms). Acceptance: fixture scores improve or equal vs current placement; determinism kept; no overlaps; 13 existing tests stay green + new optimizer tests.

## P2 Geometry polish and prescale
Source: internal/engine/geometry_polish.go, elastic_stretch.go, prescale_trim.go, parallel_bands.go; layoutgraph/snapping.
Gap normalization, axis alignment, equidistance, symmetry probing and reviewing; prescale multi-edge side growth ((edgesPerSide+1)*40 points) and font snap {13,14,16,20,24,28,32} when labels are present; parallel band packing.

## P3 Bin packing and inventory packing
Source: internal/packing, internal/engine/inventory_packing.go.
Connected-component / cluster packing into near-square frames, aspect targets, inventory bins, preserve margins and swap nodes/transpose passes with rollback and score gate.

## P4 Full OVG edge routing
Source: internal/routing/ovg.go, ovg_edge_router.go, coordinator.go, visibility/port rules.
Ports 3 per side from shape percentages; OVG grid with perimeter/halfway/corner/tunnel nodes; Dijkstra over (node, arrival axis) with Manhattan + turnCost 0.125*E*maxEdgeLength + crossingCost max(0.110592*E*maxEdgeLength, 1.5*turnCost) + nonCenterPortCost max(0.042875*E*maxEdgeLength, minNodeDim/3); quickRoute/slingshot heuristics, route flavors order, obstruction retries and blind fallback; route postprocess simplify/swap ports/balance/trace/reorder.

## P5 Label, arrowhead and extra-shape placement
Source: internal/labeling, internal/labelgeom, internal/nodeshape, internal/loops.
Label preferred/exact positions, padding repair, overlap scoring, arrowhead label obstacles and snap geometry, complex self loops; only when graph carries labels/arrows outside the plain subset.

## P6 Containers, clusters, sequences and non-plain extras
Source: internal/grouping, internal/hierarchy nested, internal/engine nested_hierarchy.go, compound_candidate.go, compound_routes.go, sequence/grid/table/SQL policies.
Only if the D2 feature profile is required; largest remaining delta and lowest priority for plain graphviz-rs layouts.

## Verification gates for every phase
- cargo fmt -p graphviz-rs; revert tools/rust-perf-lint submodule fmt side-effect.
- cargo test -q -p graphviz-rs --features layout-tala --test tala and --test extra_layout; cargo test -q -p drawing-ir.
- cargo clippy -q -p graphviz-rs --all-targets (default and --features layout-tala) -- -D warnings; clippy drawing-ir + ir-tblgen.
- bash judge/gates/ir-schema.sh.
- Structural and score comparison against the four harness fixtures under /home/nzinfo/gv-rs-work/tala-analysis/fixtures; record intentional deviations in module docs and docs/LAYOUT-ALGORITHM-INDEX.md.
