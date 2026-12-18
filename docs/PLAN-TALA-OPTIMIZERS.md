# TALA 剩余优化器移植计划

Status: P1-P6 初版已全部合并（P1 81c0b1a、P2 36cc5c7、P3 c38e02a、P4 7d7bc02、P5 371aae0、P6 99a0117）；第二轮按 d2 3c8f51c 补齐剩余对齐项：P1 自由 2D 退火移动/完整 placement cost（含标签/穿节点/居中项）/双轴紧缩与对齐吸附，P4 完整 OVG 节点集（clearance perimeter/halfway/tunnel）、sweep 可见边、精确交叉区间代价、后处理链（shortcut/simplify、全对端口交换、平行段平衡、边界追踪、重复边重排），P5 标签网格/通道候选、padding 扩张修复、grid-detour 避让与 labelgeom 箭头标签 dock、percent/fixed 锚点，P6 嵌套容器边界路由、compound/容器端点跨层拓扑、SQL/table/class 几何与 rich SVG 网格线/隔间样式、图标/图片几何占位渲染、shape 注册表与形状感知端口/端口组扩张（ece9877、1391550、70d3b32）。残余几何/主题近似差异已记录在 tools/layout-oracle/known-gaps.json 与测试限制中。

Current state: crate graphviz-rs has engine tala (feature layout-tala) aligned with d2 TALA（seed 解析/选择/评分、自由 2D 放置与退火、OVG 网格/可见边路由、标签网格/避让与锚点、嵌套 hints/continuity/paint、N 帧 tween、容器/簇/表格类/序列角色）；oracle 夹具 100 个、SVG 快照 7 个。Reference: d2 clone 3c8f51c at /home/nzinfo/gv-rs-work/ref/d2/d2layouts/d2talalayout, analysis at /home/nzinfo/gv-rs-work/tala-analysis/spec.md.

## P1 Placement optimizer (highest value)
Source: internal/placement/tuning.go, internal/placement/stages.go:48-315, internal/lazyrand, internal/placementcost.
Port Freivalds-Glagolevs annealing + compaction into graphviz/src/layout/neato/tala.rs: deterministic per-seed Lcg48, 90*sqrt(n) passes, temperature 2*sqrt(n) -> 0.2, compaction every 9 passes factor 3, sizeless then sized phase (48000 work cap, 20 quiet passes), 自由 2D 移动（flow/cross/grid/diagonal 候选、兄弟顺序规范保持）与完整 placementcost（边长、bend/crossing、对称/对齐、标签重叠、穿节点、居中项）、局部双轴紧缩与对齐吸附。Acceptance: determinism/no overlaps/tests green（ece9877）。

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
