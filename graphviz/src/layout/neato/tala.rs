//! TALA layout engine for plain directed graphs (d2 \`d2talalayout\` core).
//!
//! This is a focused alignment of terrastruct/TALA's deterministic
//! multi-seed pipeline for plain leaf-node graphs, built on graphviz-rs's
//! measured node tables and the neato geometry scaffold:
//!
//! 1. Seed parsing (\`tala-seeds\` option / graph attribute): comma-separated
//!    signed 64-bit integers, capped at 64 raw entries and 16 unique seeds,
//!    de-duplicated first-seen; absent uses \`1,2,3\`.
//! 2. One independent attempt per seed with a per-seed \`Lcg48\` that jitters
//!    in-level ordering tie breaks.  Attempts compute ranks (input-order DFS
//!    back-edge breaking + stable longest-path/network-simplex-like ranking),
//!    deterministic layered placement, orthogonal visibility-grid routing and
//!    label placement for main, xlabel, headlabel and taillabel instances.
//! 3. Each attempt is scored like TALA: hard defects (node overlaps + route
//!    obstructions), soft penalty (0.5 per extra bend, 3 per diagonal segment,
//!    1 per route crossing, label overlaps with node/edge/label weights
//!    1/0.5/2), then BalancedArea = w*h*(1 + 0.04*(1-min/max)).  Lower wins;
//!    exact ties favour the later configured seed index.
//!
//! Spacing constants follow TALA's geometry policy: \`NodeGap = 20\` between
//! siblings, \`ConnectedNodeGap = 60\` between ranks and for disconnected
//! packing fallback, \`MinPortClearance = 20\` for the first/last route stub,
//! \`MinRouteNodeClearance = 20\` for inflating node obstacles in the routing
//! grid, and \`ContainerPadding = 60\` / \`IdealGapSize = 150\` are defined for
//! alignment (\`IdealGapSize\` is used as the outer grid detour margin); P6
//! uses \`ContainerPadding\` for cluster boxes (see item 8).  Routing uses Dijkstra on
//! a (point, arrival-axis) state space with cost = Manhattan length +
//! \`turnCost\` per turn, \`turnCost = 0.125 * E * maxEdgeLength\`, facing node
//! sides with centre ports, and axis-aligned L fallbacks if no visibility
//! path exists.
//!
//! 4. Placement optimizer (feature scope): a deterministic per-seed
//!    Freivalds-Glagolev annealing + compaction pass adapted to the layered
//!    rank bands.  Passes, temperature schedule, compaction cadence/factor,
//!    sized-phase work cap, quiet-pass stop, independent Lcg48 streams and the
//!    collision-free move set (cross-axis shifts, sibling reposition between
//!    existing neighbours, sibling swaps and adjacent-rank transposes) follow
//!    d2 placement/tuning.go + stages.go.  The placement objective uses TALA
//!    placementcost-inspired terms (boundary edge length, direction penalty,
//!    bent-edge proxy, straight-line crossing proxy, mirror-symmetry and
//!    alignment rewards).  Rank separation is preserved using the gap constants
//!    above plus a MinRouteNodeClearance/2 collision margin; the final route,
//!    label and candidate score are still computed after optimization and a
//!    seed never publishes a candidate worse than its unoptimized baseline.
//!
//! Optimizer schedule (d2 placement/tuning.go + stages.go): integer-ceil
//! 90*sqrt(n) passes, initial temperature 2*sqrt(n) cooled exponentially to
//! 0.2 (cooling factor (0.2/temp)^(1/passes)), compaction every 9th pass with
//! factor 3 (sizeless phase factor 3, then horizontal/vertical transition
//! inflation, then a sized-phase factor schedule from 3 down to 1), sized-phase
//! work cap 48000/(2*edges) passes, early stop after 20 consecutive quiet
//! sized passes, and up to 10 temperature-0 improving polish passes.  The
//! objective (evaluated with delta updates) sums boundary edge length,
//! 1.5*compassDelta*0.25 direction penalty, a turnCost=0.125*E*maxEdgeLength
//! bent-edge proxy, crossing proxies 0.110592*E*maxEdgeLength per crossing, a
//! mirror-symmetry reward (cellSize per mirrored neighbour pair) and an
//! aligned-edge reward (0.25*cellSize); cellSize follows TALA's
//! ComputeCellSize.  Optimized positions are accepted only when improving or
//! by Metropolis acceptance at the current temperature.
//!
//! 5. Connected-component bin packing and cleanup (P3): the graph is split into
//!    weakly connected components in deterministic input order (self loops do
//!    not connect nodes).  A single-component graph keeps the existing
//!    single-frame path.  Multi-component graphs lay out each component with
//!    the same per-seed pipeline, then pack component content bounding boxes
//!    with shelves using TALA's `IdealGapSize = 150` gap and
//!    `ContainerPadding = 60` outer padding.  Several deterministic orderings
//!    (height/width/area descending, input order) and width limits derived from
//!    aspect-ratio targets around 1.0 are tried; the best near-square footprint
//!    under a TALA-style footprint score wins, then the unified frame is
//!    recentered and normalized.  A deterministic swap/transpose pass traverses
//!    same-rank sibling pairs and adjacent-rank edge pairs, validates rank
//!    spacing/no overlaps, re-routes/scoring, and only commits strictly
//!    improving candidates (ties roll back like the polish passes).
//!
//! 6. Full OVG edge routing (P4): each node side exposes TALA-like snap ports
//!    (quarter/midpoint/three-quarter, pulled to MinPortClearance=20 from
//!    corners when the side allows), with P2 multi-edge slot assignment ordered
//!    by neighbour target coordinate then id. Shapes are resolved through a
//!    registry (`tala-shape-kind`) covering rect/box, ellipse/oval/circle,
//!    diamond, hexagon, record, table/sql_table, class, actor/person and
//!    image/icon: their SnapPointPercentages follow d2 TALA/d2ports policies
//!    (three per side or the shape equivalent; tables expose body-row side
//!    ports), non-rectangular routes start/end on the shape boundary clipped
//!    by the shape outline (ellipse, polygons/person, diamond, hexagon), and
//!    rect/box nodes keep the original rectangular offset path unchanged.
//!    Host nodes materialise deterministic width/height expansion for icon /
//!    image size, explicit font metrics, border spacing and explicit port
//!    banks; rectangle-only graphs without those attrs are untouched.  The OVG visibility grid is built
//!    from node boxes expanded by MinRouteNodeClearance=20, all snap/assigned
//!    port coordinates, node centres, edge halfway lines and three outer
//!    boundary layers (OVG padding 20); points strictly inside expanded node
//!    boxes are blocked and visibility edges connect consecutive open points on
//!    each line.  Routing searches Dijkstra over (grid point, arrival axis)
//!    with cost = Manhattan length + turnCost (0.125*E*maxEdgeLength) per turn
//!    + crossingCost (max(0.110592*E*maxEdgeLength, 1.5*turnCost)) per proper
//!    crossing with routed edges + nonCenterPortCost
//!    (max(0.042875*E*maxEdgeLength, minNodeDim/3)) at non-midpoint ports.
//!    quickRoute straight segments for aligned facing ports (>20 clearance)
//!    and L/slingshot candidates run first; Dijkstra resolves crossing trades,
//!    then a relaxed zero-clearance grid retry, orthogonal L fallback and
//!    obstacle-blind straight fallback (tracked as blind fallbacks).  Three
//!    deterministic edge orders (shortest-to-longest, longest-to-shortest,
//!    default input) are tried and the better blind-count/total-cost candidate
//!    wins.  Postprocessing simplifies collinear points, swaps same-side ports
//!    when length improves, converts unobstructed aligned edges to straight
//!    segments, spreads overlapping parallel interior segments and traces
//!    endpoints to node borders.
//!
//! 7. Labels, arrowhead labels and complex self loops (P5, d2
//!    internal/labeling, labelgeom, loops): each edge's present main, xlabel,
//!    headlabel and taillabel instances is a measured rectangle placed after
//!    routing.  Candidate positions come deterministically from the route
//!    midpoint, segment fractions 0.25/0.5/0.75, above/below/left/right and
//!    corner offsets with 5pt padding, centered inside candidates and
//!    preferred outside candidates; endpoint labels dock along the incident
//!    route and its normal near the corresponding endpoint.  Self-loop labels
//!    prefer the loop's outer/right segment midpoint.  Placement costs node
//!    overlaps (weight 1.0, padded 0.25), other-edge-route crossings (0.5,
//!    padded 0.2), label-label overlaps (2.0, padded 0.5) and a small
//!    distance-to-route/endpoint penalty, with endpoint nodes half-weighted
//!    for arrowhead labels.  Search is greedy in stable edge/kind order
//!    (2-point routes first, then shorter routes, input tie-break), followed
//!    by up to 4 deterministic refinement sweeps and an optional reversed
//!    perturbation trial, bounded by a 24000-candidate work budget.  Chosen
//!    centers are supplied through SuppliedRoutes for main/xlabel/head/tail
//!    labels and translated/grown into the published layout.  Self loops nest
//!    on the right side deterministically by input edge order: loop k reaches
//!    MinPortClearance + (k+1)*40pt (60pt for the first, preserving the old
//!    single-loop rectangle) with spread ports; if a non-endpoint node box
//!    blocks that side, the left side is tried and the cleaner side wins.
//!
//! 8. Clusters and containers (P6): graphviz cluster subgraphs (name prefix
//!    \`cluster\` or graph attr \`cluster=true\`) are discovered in deterministic
//!    preorder tree order.  Each cluster records direct child clusters and
//!    direct member nodes (\`iter_local_nodes\` minus child cluster nodes); a
//!    cluster with no members/children is allowed only when it has a label,
//!    becoming a label-only box with measured padding.  Cluster direction
//!    (own/inherited graph direction) drives a recursive hierarchical layout:
//!    each scope lays out direct nodes and already-laid-out child cluster boxes
//!    as items, with edges projected onto their containing direct item so child
//!    clusters act as one box for ranking, optimizer, polish, packing and
//!    swap/transpose; member boxes, routes and nested cluster boxes are then
//!    translated into the cluster's local frame.  A cluster bbox is the union
//!    of member boxes, child cluster boxes, proxy routes and labels plus
//!    \`ContainerPadding=60\` on left/right/bottom, and top padding
//!    \`60 + label_height + 5\` when labelled (min width also fits label + 120);
//!    the measured cluster label (graph font/label metrics, own \`label\` attr) is
//!    centered in that top band.  Clustered edge routing uses per-edge OVG
//!    grids over real node obstacles plus unrelated cluster boxes as soft
//!    obstacles (strict avoid, then relaxed, then blind orthogonal fallback,
//!    with deterministic flavor ordering and crossing costs).  Intra-cluster
//!    routes are bounded by their lowest common cluster bbox; cross-cluster
//!    routes add boundary waypoints on each exited/entered cluster side toward
//!    the target, with source/target-side segments bounded by their cluster
//!    box so the route stays in the padding until it exits/enters.  Cluster
//!    bboxes/labels are supplied through \`SuppliedRoutes.clusters\` so the
//!    neato scaffold translates and publishes them with nodes/routes/labels;
//!    \`g.layout.clusters\`/\`cluster_paths\` follow the renderer's preorder and
//!    \`g.layout.bb\` includes cluster boxes.  A graph without clusters takes
//!    the unchanged plain-graph path.  Limitations: containers are layout
//!    are layout regions plus the d2 endpoint/table/sequence extensions in
//!    item 12 (icons/images and the common shape registry are covered there;
//!    arbitrary user shapes and non-rectangle outlines outside the registry
//!    are still not ported); cluster
//!    membership shared by two sibling clusters is rejected; edge labels use
//!    the existing node-box label model (cluster boxes are not label
//!    obstacles).
//!
//! 9. Nested layout hints (P7, `tala-nested-hints`, d2 nestedhints/TALA nested
//!    hierarchy): cluster subgraphs marked `tala-hint-rigid`, `tala-hint-reuse`,
//!    or carrying `tala-hint-width`/`tala-hint-height` (points; `width`/`height`
//!    also accepted) are hint hosts.  Directives inherit through nested
//!    clusters from root defaults `tala-hint-rigid`/`tala-hint-reuse`,
//!    respecting `tala-hint-inherit=false`; sizes are explicit per cluster.
//!    Direct members with standard node `pos` attrs supply deterministic child
//!    anchors: a reuse-enabled leaf cluster places those nodes at their
//!    anchored relative boxes and a rigid host box enforces its hinted minimum
//!    size while containing the child layout (expanding only if content does
//!    not fit).  Cross-host edges act as proxy edges; their cluster-boundary
//!    waypoints aim through the target/source anchor fractions in the host box
//!    when anchors are present.  Limitations: hints cover cluster subgraphs
//!    (no graphviz node containers), sizes are minimums rather than shrinking
//!    hosts, and anchors must cover every direct node of a childless cluster;
//!    pipe/sequence extraction and detached-near placement are not ported.
//!
//! 10. Stateless board continuity/reuse (P7, `tala-continuity`,
//!    `tala-export-previous`; d2 ContinueBoard/TweenResize): supplied previous
//!    geometry is read from node `pos`/`tala-prev-pos` attrs (inches, y-up),
//!    edge `tala-prev-route` attrs (points, y-up), cluster `tala-prev-box`
//!    attrs (points, y-up), and optional graph metadata `tala-prev-seeds` /
//!    `tala-prev-direction`.  When continuity is eligible and at least one
//!    previous node box exists, surviving node boxes/routes are preserved
//!    exactly (continuity layouts skip the scaffold's final translation so
//!    add/remove edits keep absolute coordinates), new/surviving routes keep
//!    prior polylines and eventually new edges/leaves are placed
//!    deterministically adjacent to their host (or beyond the bounding box)
//!    with collision checks; pinned nodes (`!` pos marker, `pin=true`,
//!    `tala-pin=true`) keep their authored positions.  Cluster boxes reuse
//!    `tala-prev-box` when it still contains members and expand by union
//!    otherwise (nested clusters processed bottom-up).  Continuity declines
//!    to ordinary layout when direction or seed settings differ from the
//!    supplied previous metadata or when grid/sequence markers are authored
//!    (`tala-grid`, `tala-sequence`, or `layout`/`tala-layout` = grid/sequence
//!    on a graph/subgraph/node), mirroring d2's ordinary-layout fallbacks.
//!    `tala-export-previous=true` writes normalized `pos`, `tala-prev-route`,
//!    `tala-prev-box`, `tala-prev-direction` and `tala-prev-seeds` attrs after
//!    layout for the next stateless call.  Limitations: no in-process layout
//!    history cache and leaf-add placement is a single deterministic adjacent
//!    search rather than d2's full port/corridor search.
//!
//!    Deterministic tweening (d2 TweenResize/board_reveal alignment) is exposed
//!    both as `layout::neato::tala::{tween_layouts, tween_geometry, tween_graph}`
//!    and as the TALA graph attrs `tala-tween=<progress in [0,1]>` /
//!    `tala-tween-easing=linear|ease-in-out` (default ease-in-out).  A caller
//!    derives frames from two completed layouts: either lay out the start and
//!    end graphs separately and call `tween_layouts(&start, &end, t, easing)`
//!    (or `tween_graph` for a renderable cloned graph), or lay out the start
//!    graph with `tala-export-previous=true` and feed the emitted
//!    `pos`/`tala-prev-box`/`tala-prev-route`/`tala-prev-*-label` attrs into a
//!    second TALA layout carrying `tala-tween=t`.  Both layouts use the same
//!    graphviz point frame (y-up, node centers in `pos` are published in
//!    inches); matched nodes/edges/clusters interpolate by node name, edge
//!    identity and cluster path/name, cubic routes lerp control points when
//!    their segment shape matches and otherwise resample deterministically at
//!    bounded arc-length samples (<=64 segments), and cluster/root label
//!    positions interpolate while captions keep final authored dimensions.
//!    End-only nodes/edges use their final authored boxes/captions and final
//!    routes from the first frame ("new routes along final routes", d2
//!    reveal); start-only nodes/edges are reported as enter/exit records by
//!    `tween_geometry` with d2-style scale/anchor/opacity metadata.  Progress
//!    outside [0,1] or NaN is rejected with Aborted; missing previous geometry
//!    under `tala-tween` is Aborted.  Deviations from d2 TweenResize: there is
//!    no surrounding animation-sampling/track rewrite pass, no crossfade
//!    switching heuristic or per-frame opacity rendering channel, and
//!    graphviz-rs stores only geometric label centers (no percentage/anchor
//!    split), so edge captions interpolate in points rather than through a
//!    separate LabelPercentage channel.
//!
//! 11. Talapaint visibility postprocess (P7, `tala-paint`; d2 talapaint
//!    paint.go/visibility.go): deterministic paint classification parses
//!    style flags (`filled`, `invis`), `fillcolor`/`color`/`fontcolor` alpha
//!    (hex, named, transparent, colon gradients), `penwidth`, `opacity`,
//!    `fillpattern`/`tala-fill-pattern`, image/icon non-body visuals and
//!    enclosing cluster/root background fills.  Body-only unpainted objects,
//!    camouflaged leaves whose fill/outline match a painted ancestor (no
//!    incident edges), and fully hidden objects are ignored by a deterministic
//!    visibility pass that replaces detouring visible-edge routes with shorter
//!    orthogonal straight/L routes clear of remaining visible node boxes; all
//!    node, cluster and ignored-edge geometry stays otherwise unchanged and
//!    labels are recomputed when a route changes.  Limitations: graphviz has
//!    no d2 theme/icon/SQL-table paint model, gradient parsing is simplified,
//!    and the pass adjusts routes only (not placement, cluster boxes or label
//!    obstacle sets).
//!
//! 12. d2 container endpoints, table/class shapes and sequence roles:
//!    - Container endpoint edges: a Graphviz edge may carry
//!      \`tail-cluster\`/\`head-cluster\` (or \`tail-container\`/\`head-container\`;
//!      hyphen/underscore spellings accepted) naming a cluster subgraph by
//!      name, stripped \`cluster_\` name, preorder cluster id, path joined by
//!      \`.\`/\`-\`/\`/\`/\`:\`, or a node with \`shape=container\` or
//!      \`container=true\`/\`tala-container=true\`. Unknown names abort layout
//!      with \`LayoutFailure::Aborted\`. Container endpoints are routed to the
//!      facing side of the container box (cluster bbox retains its
//!      ContainerPadding), orthogonal on the cluster grid with all node boxes
//!      and unrelated cluster boxes as hard obstacles; layout/rank projection
//!      treats the container as one box endpoint. Explicit container nodes are
//!      used as ordinary node boxes at their boundary (and can be named by the
//!      same edge attrs). Limitations: nested child containers keep their
//!      outer bbox and there is no separate interior-border routing channel.
//!    - Table / SQL table / class-like nodes: node \`shape\` or \`tala-shape\`
//!      (or boolean \`tala-table\`/\`table\`) = \`table\`, \`sql_table\`, or
//!      \`class\`. Table data attrs are parsed as points with comma/pipe/semicolon
//!      lists: \`columns\`/\`cols\`, \`headers\`/\`header\`/\`column-labels\`,
//!      \`rows\`/\`cells\`/\`data\` (semicolon/newline row separator, comma/pipe
//!      cell separator), \`column-widths\`/\`col-widths\`/\`widths\`,
//!      \`row-heights\`/\`heights\`/\`header-height\`, and
//!      \`cell-padding\`/\`cell-padding-x\`/\`cell-padding-y\`. Widths/heights
//!      omitted are measured deterministically from text (fontsize*0.58/0.62
//!      per character plus padding, defaults 14pt font, 6/4pt cell padding,
//!      24pt min column/header, 22pt min row). Class nodes take a title from
//!      \`header\`/\`title\`/\`class-name\`/label/node name and one-column
//!      compartments from \`fields\`/\`attributes\`/\`members\` and
//!      \`methods\`/\`functions\`. The pre-pass materializes box dimensions as
//!      standard node \`width\`/\`height\` (inches) so RouterTables/node_geom
//!      agree; after the scaffold runs, cell rectangles are published to
//!      \`g.layout.record_rects\` (row-major header + body cells, final
//!      graphviz points) and as \`tala-table-kind\`,
//!      \`tala-table-column-count\`, \`tala-table-row-count\`,
//!      \`tala-table-compartments\`, \`tala-table-cells\` and
//!      \`tala-table-separators\` attrs. Edge \`tailport\`/\`headport\` names
//!      resolve to cells/columns (\`col:name\`, \`column:name\`, \`cell:r,c\`,
//!      \`row:r\`, plain column/header/cell names, \`field:\`/\`method:\`
//!      prefixes; optional compass suffix \`n/s/e/w/ne/...\`) and the edge
//!      attaches to that cell/column boundary with an orthogonal internal
//!      stub to the node border. Limitations: widths/heights are in points,
//!      text metrics are deterministic approximations rather than font
//!      rasterization. The rich SVG renderer consumes the published
//!      `tala-table-separators` / `tala-table-compartment-separators` lines
//!      (and `tala-label-box` for icon-reserved labels), so table header/grid
//!      lines and class compartment dividers render in `-Tsvg`. Icons/images
//!      (`icon`/`image`, `icon-width`/`image-width`, `icon-position`,
//!      `border-spacing`, explicit `ports` banks) reserve deterministic box
//!      space and publish `tala-icon-*` geometry without loading external
//!      image files; icon placement/label docking remains geometric rather
//!      than raster/theme based.
//!    - Sequence diagrams: graphs with node \`role\`/\`tala-role\`/
//!      \`sequence-role\` values \`actor|note|span|group|caption\` (or graph
//!      \`tala-sequence=true\`) dispatch to the shared sequence layout core
//!      (actors left-to-right, messages top-down with deterministic rows,
//!      edge label captions published through supplied splines/labels,
//!      cluster groups bounding members/messages, notes/span lifetimes and
//!      activation bars). Generic \`actor\`/\`lane\`, \`row\`, \`start\`/\`end\`
//!      and edge \`activation\`/\`lifetime\` aliases are normalized; node attrs
//!      \`tala-role\`, \`tala-role-resolved\`, \`tala-sequence-role\` and graph
//!      \`tala-sequence-layout=true\` are published alongside the sequence-*
//!      geometry attrs. \`group\`/\`caption\` role nodes are laid out as caption
//!      boxes attached to their actor lane (cluster subgraphs remain the
//!      spanning group mechanism). Limitations: no pixel raster caption
//!      packing, interval/bracket edge ordering is simplified to the shared
//!      sequence model, and d2 actor icons/groups are not synthesized.
//!
//! Honest deviations from full TALA (documented scope): the free 2D point-grid
//! annealing optimizer is adapted to rank bands (nodes move along the cross
//! axis; rank bands shift along flow axis during compaction), component packing
//! uses deterministic shelf layouts with aspect-target sweeps rather than
//! TALA's full corner-candidate 2D packer, swap/transpose is a conservative
//! single-node sibling/corner pass without full subtree relocation.  The label
//! optimizer is a bounded greedy/local-search model rather than TALA's grid
//! binning, route detour, co-evaluated arrowhead dock geometry, icon captions
//! and label-padding repair; self loops use deterministic nested rectangles
//! with left-side fallback against node boxes rather than full four-corner
//! rotation/table-row loop policy.  Full tunnel/corridor/container-interior
//! routing, directed face/elastic multiports, curve/spline post-processing,
//! d2 grids, arbitrary user shapes, named non-table ports and exact D2 pixel
//! parity are not ported (container endpoints, common shape registry/ports,
//! icons, table/class geometry/ports, renderer separator output and sequence
//! roles are covered in item 12).
//! Rendering goes through the neato scaffold with supplied splines/labels and
//! \`overlap=true\` so graphviz does not move the TALA coordinates.
use crate::cgraph::model::{AttrCat, Bezier, Graph, Layout, Spline};
use crate::common::rng::Lcg48;
use crate::common::shape::POINTS_PER_INCH;
use crate::layout::neato::router::RouterTables;
use crate::layout::{LayoutFailure, SuppliedCluster, SuppliedRoutes};
use drawing_ir::tween::{
    Easing as SharedEasing, TweenChunkError, enter_exit_opacity,
    interpolate_box as shared_interpolate_box, interpolate_optional_point,
    interpolate_point as shared_interpolate_point, interpolate_value as shared_interpolate_value,
    resample_polyline as shared_resample_polyline,
    tween_layout_chunks as shared_tween_layout_chunks,
};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

const NODE_GAP: f64 = 20.0;
const CONNECTED_NODE_GAP: f64 = 60.0;
const CONTAINER_PADDING: f64 = 60.0;
const MIN_PORT_CLEARANCE: f64 = 20.0;
const SIDE_EDGE_SPACING: f64 = 40.0;
const POLISH_SNAP_TOLERANCE: f64 = 4.0;
const MIN_ROUTE_NODE_CLEARANCE: f64 = 20.0;
const IDEAL_GAP_SIZE: f64 = 150.0;
const MAX_SEEDS: usize = 16;
const MAX_SEED_ENTRIES: usize = 64;
const DEFAULT_SEEDS: &str = "1,2,3";
const EPS: f64 = 1e-7;

// Placement optimizer tuning constants mirror d2 placement/tuning.go.
const OPT_NODE_PLACEMENT_ITERATIONS: f64 = 90.0;
const OPT_COMPACTION_FACTOR: f64 = 3.0;
const OPT_COMPACTION_ITERATION: usize = 9;
const OPT_MAX_SIZED_PHASE_WORK: usize = 48_000;
const OPT_MAX_QUIET_SIZED_PASSES: usize = 20;
const OPT_FINAL_TEMPERATURE: f64 = 0.2;
const OPT_SWAP_NEIGHBOURHOOD: usize = 6;
const OPT_FINAL_POLISH_PASSES: usize = 10;
const OPT_MAX_COORD: f64 = 1.0e6;
const OPT_ALIGN_EPS: f64 = 0.5;
// placementcost weights (d2 internal/placementcost/geometry.go, graph.go).
const OPT_CROSSING_COST_WEIGHT: f64 = 0.110592;
const OPT_TURN_COST_FACTOR: f64 = 0.125;
const OPT_DIRECTION_FACTOR: f64 = 1.5;
const OPT_DIRECTION_DELTA_FACTOR: f64 = 0.25;
const OPT_ALIGNMENT_REWARD_FACTOR: f64 = 0.25;
const OPT_SYMMETRY_REWARD_FACTOR: f64 = 1.0;
const OPT_BENT_EDGE_WEIGHT: f64 = 1.0;
// Free 2D placement moves and label/pass-through placement cost terms.
const OPT_LABEL_OVERLAP_WEIGHT: f64 = 0.6;
const OPT_LABEL_EDGE_WEIGHT: f64 = 0.25;
const OPT_PASS_THROUGH_WEIGHT: f64 = 0.5;
const OPT_FREE_GRID_NEIGHBOURS: usize = 8;
// Independent per-seed Lcg48 stream domain tags.
const STREAM_PLACEMENT: u64 = 0x5441_4c41_0000_0001;
const STREAM_COMPACTION: u64 = 0x5441_4c41_0000_0002;
const STREAM_JITTER: u64 = 0x5441_4c41_0000_0003;
// Packing / swap footprint tuning (P3).
const PACK_ASPECT_TARGETS: [f64; 5] = [0.65, 0.8, 1.0, 1.25, 1.6];
const PACK_WIDTH_FACTORS: [f64; 3] = [0.85, 1.0, 1.15];
const PACK_FOOTPRINT_TARGET: f64 = 1.0;
const PACK_FREE_ASPECT: f64 = 1.25;
const PACK_GENTLE_SLOPE: f64 = 0.08;
const PACK_EXCESS_WEIGHT: f64 = 0.50;
// Full OVG edge-routing tuning (P4, d2 internal/routing).
const ROUTING_TURN_COST_FACTOR: f64 = 0.125;
const ROUTING_CROSSING_COST_WEIGHT: f64 = 0.110592;
const ROUTING_CENTER_PORT_MULTIPLIER: f64 = 0.042875;
const ROUTING_CROSSING_TURN_FLOOR: f64 = 1.5;
const OVG_PADDING: f64 = 20.0;
const OVG_BOUNDARY_LAYERS: usize = 3;
const OVG_OVERSHOOT: f64 = 100.0;
const BALANCE_SEGMENT_SPACING: f64 = 10.0;
// P5 label placement + arrowhead labels + complex self loops (d2
// internal/labeling, labelgeom, loops).
const LABEL_PADDING: f64 = 5.0;
const LABEL_NODE_OVERLAP_WEIGHT: f64 = 1.0;
const LABEL_EDGE_CROSSING_WEIGHT: f64 = 0.5;
const LABEL_LABEL_OVERLAP_WEIGHT: f64 = 2.0;
const LABEL_NODE_PADDED_FACTOR: f64 = 0.25;
const LABEL_EDGE_PADDED_FACTOR: f64 = 0.2;
const LABEL_LABEL_PADDED_FACTOR: f64 = 0.25;
const LABEL_ENDPOINT_OVERLAP_FACTOR: f64 = 0.5;
const LABEL_ROUTE_DISTANCE_WEIGHT: f64 = 0.002;
const LABEL_ENDPOINT_DISTANCE_WEIGHT: f64 = 0.01;
const LABEL_ROUTE_FRACTIONS: [f64; 3] = [0.5, 0.25, 0.75];
const LABEL_MAX_CANDIDATES: usize = 128;
const LABEL_GRID_STEP: f64 = 20.0;
const LABEL_REPAIR_PASSES: usize = 3;
const LABEL_REFINE_PASSES: usize = 4;
const LABEL_SEARCH_WORK_LIMIT: usize = 24_000;
const SELF_LOOP_STEP: f64 = 40.0;
const SELF_LOOP_PORT_SPREAD: f64 = 0.06;
const CLUSTER_LABEL_PADDING: f64 = 5.0;

type Pt = (f64, f64);
type EdgeLabelDims = [Option<(f64, f64)>; 4];
type EdgeLabelRects = [Option<Rect>; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LabelKind {
    Main = 0,
    XLabel = 1,
    Head = 2,
    Tail = 3,
}

const LABEL_KINDS: [LabelKind; 4] = [
    LabelKind::Main,
    LabelKind::XLabel,
    LabelKind::Head,
    LabelKind::Tail,
];
// Greedy order within an edge: main caption first, then endpoint captions,
// then the auxiliary xlabel.  Obstacles/labels from earlier kinds are fixed
// when later kinds are placed; refinement revisits every kind.
const LABEL_KIND_ORDER: [LabelKind; 4] = [
    LabelKind::Main,
    LabelKind::Head,
    LabelKind::Tail,
    LabelKind::XLabel,
];

impl LabelKind {
    fn index(self) -> usize {
        self as usize
    }
}

fn fail(message: impl Into<String>) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: message.into().into(),
        anchor: "layout/tala",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Down,
    Up,
    Right,
    Left,
}

impl Direction {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "up" => Some(Direction::Up),
            "down" => Some(Direction::Down),
            "right" => Some(Direction::Right),
            "left" => Some(Direction::Left),
            _ => None,
        }
    }

    fn from_graph(g: &Graph) -> Self {
        g.attr(&[], AttrCat::Graph, "direction")
            .and_then(Self::parse)
            .unwrap_or(Direction::Down)
    }

    fn from_graph_at(g: &Graph, path: &[usize], inherited: Self) -> Self {
        let Some(raw) = g.attr(path, AttrCat::Graph, "direction") else {
            return inherited;
        };
        if raw.trim().is_empty() {
            return inherited;
        }
        Self::parse(raw).unwrap_or(Direction::Down)
    }

    fn vertical(self) -> bool {
        matches!(self, Direction::Down | Direction::Up)
    }

    fn as_str(self) -> &'static str {
        match self {
            Direction::Down => "down",
            Direction::Up => "up",
            Direction::Right => "right",
            Direction::Left => "left",
        }
    }
}

fn parse_bool_attr(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" | "on" => Some(true),
        "false" | "no" | "0" | "off" => Some(false),
        _ => None,
    }
}

fn graph_bool_attr(g: &Graph, name: &str) -> bool {
    g.attr(&[], AttrCat::Graph, name)
        .and_then(parse_bool_attr)
        .unwrap_or(false)
}

fn explicit_graph_attr<'a>(g: &'a Graph, path: &[usize], name: &str) -> Option<&'a str> {
    let sub = g.subgraph(path);
    sub.attrs.graph.get(name).or_else(|| {
        if path.is_empty() {
            sub.attrs.own.get(name)
        } else {
            None
        }
    })
}

fn own_bool_attr(g: &Graph, path: &[usize], name: &str) -> Option<bool> {
    explicit_graph_attr(g, path, name).and_then(parse_bool_attr)
}

fn node_bool_attr(g: &Graph, id: usize, name: &str) -> bool {
    g.node(id)
        .attrs
        .get(name)
        .and_then(parse_bool_attr)
        .unwrap_or(false)
}

fn parse_f64_attr(raw: &str) -> Option<f64> {
    let v = raw.trim().parse::<f64>().ok()?;
    v.is_finite().then_some(v)
}

fn parse_numbers(raw: &str) -> Vec<f64> {
    raw.split(|c: char| c == ',' || c.is_whitespace() || c == '!')
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect()
}

fn parse_point_list(raw: &str) -> Vec<Pt> {
    let values = parse_numbers(raw);
    let mut pts = Vec::with_capacity(values.len() / 2);
    let mut i = 0;
    while i + 1 < values.len() {
        pts.push((values[i], values[i + 1]));
        i += 2;
    }
    pts
}

fn parse_node_prev_pos(g: &Graph, id: usize) -> Option<(Pt, bool)> {
    let node = g.node(id);
    let (raw, pinned) = if let Some(raw) = node.attrs.get("tala-prev-pos") {
        (raw, raw.contains('!'))
    } else if let Some(raw) = node.attrs.get("pos") {
        (raw, raw.contains('!'))
    } else {
        return None;
    };
    let values = parse_numbers(raw);
    if values.len() < 2 {
        return None;
    }
    // Standard graphviz node positions are in inches (matching the neato
    // scaffold's inputscale handling); pinned nodes carry the `!` marker or
    // `pin=true`.
    let pin = pinned || node_bool_attr(g, id, "pin") || node_bool_attr(g, id, "tala-pin");
    Some(((values[0], values[1]), pin))
}

fn parse_edge_prev_route(g: &Graph, ei: usize) -> Option<Vec<Pt>> {
    let edge = g.edges.get(ei)?;
    let raw = edge.attrs.get("tala-prev-route")?;
    let pts = parse_point_list(raw);
    (pts.len() >= 2).then_some(pts)
}

fn parse_cluster_prev_box(g: &Graph, path: &[usize]) -> Option<Rect> {
    let raw = explicit_graph_attr(g, path, "tala-prev-box")
        .or_else(|| g.subgraph(path).attrs.own.get("tala-prev-box"))?;
    let values = parse_numbers(raw);
    if values.len() < 4 {
        return None;
    }
    let (min_x, min_y, max_x, max_y) = (values[0], values[1], values[2], values[3]);
    if max_x <= min_x || max_y <= min_y {
        return None;
    }
    // Previous boxes are stored in graphviz points, y-up. TALA works y-down.
    Some(Rect {
        x: min_x,
        y: -max_y,
        w: max_x - min_x,
        h: max_y - min_y,
    })
}

/// Deterministic easing curve for TALA geometry tweening.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TweenEasing {
    /// Constant progress: \`fraction(t) = t\`.
    Linear,
    /// Rest-to-rest cubic curve used by d2 (animation.EaseInOut).
    #[default]
    EaseInOut,
}

fn shared_easing(easing: TweenEasing) -> SharedEasing {
    match easing {
        TweenEasing::Linear => SharedEasing::Linear,
        TweenEasing::EaseInOut => SharedEasing::EaseInOut,
    }
}

impl TweenEasing {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "linear" => Some(Self::Linear),
            "ease-in-out" | "easeinout" | "ease_in_out" | "ease" => Some(Self::EaseInOut),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseInOut => "ease-in-out",
        }
    }

    /// Eased fraction in [0, 1] for raw (already validated) progress.
    ///
    /// Delegates to the shared, engine-independent tween easing so TALA and
    /// the shared pass stay numerically identical.
    pub fn fraction(self, progress: f64) -> f64 {
        shared_easing(self).fraction(progress)
    }
}

/// Geometry of a node that enters or leaves between the held layouts.
#[derive(Clone, Debug, PartialEq)]
pub struct TweenNodeGeometry {
    pub name: String,
    pub center: (f64, f64),
    pub size: (f64, f64),
    pub bb: ((f64, f64), (f64, f64)),
    pub opacity: f64,
    pub anchor: (f64, f64),
}

/// Start route of an edge that leaves between the held layouts.
#[derive(Clone, Debug, PartialEq)]
pub struct TweenEdgeGeometry {
    pub key: String,
    pub route: Option<Spline>,
}

/// Complete tween result: layout geometry for the end topology plus explicit
/// enter/leave records for objects that exist on only one side.
#[derive(Clone, Debug, PartialEq)]
pub struct TweenGeometry {
    pub layout: Layout,
    pub entering_nodes: Vec<TweenNodeGeometry>,
    pub exiting_nodes: Vec<TweenNodeGeometry>,
    pub exiting_edges: Vec<TweenEdgeGeometry>,
}

fn tween_fail(message: impl Into<String>) -> LayoutFailure {
    fail(message)
}

fn validate_tween_progress(progress: f64) -> Result<(), LayoutFailure> {
    if !progress.is_finite() || !(0.0..=1.0).contains(&progress) {
        return Err(tween_fail(
            "tala-tween progress must be a finite number within [0, 1]",
        ));
    }
    Ok(())
}

fn lerp_f64(a: f64, b: f64, u: f64) -> f64 {
    shared_interpolate_value(a, b, u)
}

fn lerp_pt(a: Pt, b: Pt, u: f64) -> Pt {
    let p = shared_interpolate_point(
        drawing_ir::Point::new(a.0, a.1),
        drawing_ir::Point::new(b.0, b.1),
        u,
    );
    (p.x, p.y)
}

fn lerp_box(
    a: ((f64, f64), (f64, f64)),
    b: ((f64, f64), (f64, f64)),
    u: f64,
) -> ((f64, f64), (f64, f64)) {
    let (p, q) = shared_interpolate_box(
        (
            drawing_ir::Point::new(a.0.0, a.0.1),
            drawing_ir::Point::new(a.1.0, a.1.1),
        ),
        (
            drawing_ir::Point::new(b.0.0, b.0.1),
            drawing_ir::Point::new(b.1.0, b.1.1),
        ),
        u,
    );
    ((p.x, p.y), (q.x, q.y))
}

fn lerp_opt_pt(a: Option<Pt>, b: Option<Pt>, u: f64) -> Option<Pt> {
    let opt = |p: Option<Pt>| p.map(|(x, y)| drawing_ir::Point::new(x, y));
    interpolate_optional_point(opt(a), opt(b), u).map(|p| (p.x, p.y))
}

fn lerp_opt_f64(a: Option<f64>, b: Option<f64>, u: f64) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(lerp_f64(a, b, u)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn channel_effective_opacity(ch: Option<crate::cgraph::model::RenderChannel>) -> Option<f64> {
    match ch {
        None => None,
        Some(c) if c.is_hidden() => Some(0.0),
        Some(c) => c.opacity,
    }
}

fn lerp_channel(
    a: Option<crate::cgraph::model::RenderChannel>,
    b: Option<crate::cgraph::model::RenderChannel>,
    u: f64,
) -> Option<crate::cgraph::model::RenderChannel> {
    match (a, b) {
        (None, None) => None,
        _ => {
            let oa = channel_effective_opacity(a);
            let ob = channel_effective_opacity(b);
            let opacity = match (oa, ob) {
                (None, None) => None,
                (Some(x), Some(y)) => Some(lerp_f64(x, y, u)),
                (Some(x), None) => Some(lerp_f64(x, 1.0, u)),
                (None, Some(y)) => Some(lerp_f64(1.0, y, u)),
            };
            let va = a.and_then(|c| c.visible);
            let vb = b.and_then(|c| c.visible);
            let visible = match (va, vb) {
                (None, None) => None,
                (Some(false), Some(false)) => Some(false),
                // A hidden endpoint fading toward a visible one stays rendered
                // through the transition (opacity carries the crossfade).
                (Some(false), None) | (None, Some(false)) => None,
                (Some(true), Some(false)) | (Some(false), Some(true)) => None,
                (Some(true), Some(true)) => None,
                (Some(true), None) | (None, Some(true)) => None,
            };
            Some(crate::cgraph::model::RenderChannel { opacity, visible })
        }
    }
}

fn lerp_anchor(
    a: Option<crate::cgraph::model::LabelAnchor>,
    b: Option<crate::cgraph::model::LabelAnchor>,
    u: f64,
) -> Option<crate::cgraph::model::LabelAnchor> {
    match (a, b) {
        (None, None) => None,
        (Some(a), Some(b)) => Some(crate::cgraph::model::LabelAnchor {
            percent: lerp_opt_f64(a.percent, b.percent, u),
            fixed: match (a.fixed, b.fixed) {
                (Some(a), Some(b)) => Some(lerp_pt(a, b, u)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            },
        }),
        (None, Some(b)) => Some(b),
        (Some(a), None) => Some(a),
    }
}

fn box_size(bb: ((f64, f64), (f64, f64))) -> (f64, f64) {
    ((bb.1.0 - bb.0.0).max(0.0), (bb.1.1 - bb.0.1).max(0.0))
}

fn box_center(bb: ((f64, f64), (f64, f64))) -> Pt {
    ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0)
}

fn box_from_center_size(center: Pt, size: Pt) -> ((f64, f64), (f64, f64)) {
    (
        (center.0 - size.0 / 2.0, center.1 - size.1 / 2.0),
        (center.0 + size.0 / 2.0, center.1 + size.1 / 2.0),
    )
}

fn parse_prev_box_str(raw: &str) -> Option<((f64, f64), (f64, f64))> {
    let values = parse_numbers(raw);
    if values.len() < 4 {
        return None;
    }
    let (mut x1, mut y1, mut x2, mut y2) = (values[0], values[1], values[2], values[3]);
    if !(x1.is_finite() && y1.is_finite() && x2.is_finite() && y2.is_finite()) {
        return None;
    }
    if x2 < x1 {
        std::mem::swap(&mut x1, &mut x2);
    }
    if y2 < y1 {
        std::mem::swap(&mut y1, &mut y2);
    }
    if x2 <= x1 || y2 <= y1 {
        return None;
    }
    Some(((x1, y1), (x2, y2)))
}

fn parse_prev_point_str(raw: &str) -> Option<Pt> {
    let values = parse_numbers(raw);
    if values.len() < 2 || !values[0].is_finite() || !values[1].is_finite() {
        return None;
    }
    Some((values[0], values[1]))
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TweenRequest {
    progress: f64,
    easing: TweenEasing,
}

fn parse_tween_request(g: &Graph) -> Result<Option<TweenRequest>, LayoutFailure> {
    let Some(raw) = g.attr(&[], AttrCat::Graph, "tala-tween") else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let progress = trimmed.parse::<f64>().map_err(|_| {
        tween_fail(format!(
            "invalid tala-tween progress {trimmed:?}: expected a finite number in [0, 1]"
        ))
    })?;
    validate_tween_progress(progress)?;
    let easing = match g.attr(&[], AttrCat::Graph, "tala-tween-easing") {
        Some(raw) if !raw.trim().is_empty() => TweenEasing::parse(raw).ok_or_else(|| {
            tween_fail(format!(
                "invalid tala-tween-easing {raw:?}: expected \"linear\" or \"ease-in-out\""
            ))
        })?,
        _ => TweenEasing::EaseInOut,
    };
    Ok(Some(TweenRequest { progress, easing }))
}

/// Previous geometry captured from \`pos\` / \`tala-prev-*\` attrs before a
/// layout run. Kept opaque so callers cannot accidentally rely on internals.
pub(crate) struct PrevGeometry {
    node_pos: Vec<Option<Pt>>,
    node_box: Vec<Option<((f64, f64), (f64, f64))>>,
    edge_routes: Vec<Option<Vec<Pt>>>,
    edge_labels: Vec<[Option<Pt>; 4]>,
    cluster_boxes: BTreeMap<Vec<usize>, ((f64, f64), (f64, f64))>,
    cluster_labels: BTreeMap<Vec<usize>, Pt>,
}

fn capture_cluster_attrs(
    g: &Graph,
    path: &mut Vec<usize>,
    boxes: &mut BTreeMap<Vec<usize>, ((f64, f64), (f64, f64))>,
    labels: &mut BTreeMap<Vec<usize>, Pt>,
) {
    let sub = g.subgraph(path);
    if let Some(raw) =
        explicit_graph_attr(g, path, "tala-prev-box").or_else(|| sub.attrs.own.get("tala-prev-box"))
    {
        if let Some(bb) = parse_prev_box_str(raw) {
            boxes.insert(path.clone(), bb);
        }
    }
    if let Some(raw) = explicit_graph_attr(g, path, "tala-prev-label")
        .or_else(|| sub.attrs.own.get("tala-prev-label"))
    {
        if let Some(p) = parse_prev_point_str(raw) {
            labels.insert(path.clone(), p);
        }
    }
    for i in 0..sub.subgraphs.len() {
        path.push(i);
        capture_cluster_attrs(g, path, boxes, labels);
        path.pop();
    }
}

fn parse_prev_edge_labels(edge: &crate::cgraph::model::Edge) -> [Option<Pt>; 4] {
    [
        edge.attrs
            .get("tala-prev-label")
            .and_then(parse_prev_point_str),
        edge.attrs
            .get("tala-prev-xlabel")
            .and_then(parse_prev_point_str),
        edge.attrs
            .get("tala-prev-head-label")
            .and_then(parse_prev_point_str),
        edge.attrs
            .get("tala-prev-tail-label")
            .and_then(parse_prev_point_str),
    ]
}

pub(crate) fn capture_previous_geometry(g: &Graph) -> Result<PrevGeometry, LayoutFailure> {
    let n_nodes = g.iter_nodes().count();
    let mut node_pos = Vec::with_capacity(n_nodes);
    let mut node_box = Vec::with_capacity(n_nodes);
    let mut any = false;
    for id in 0..n_nodes {
        let pos = parse_node_prev_pos(g, id)
            .map(|((xi, yi), _)| (xi * POINTS_PER_INCH, yi * POINTS_PER_INCH));
        let bb = g
            .node(id)
            .attrs
            .get("tala-prev-box")
            .and_then(parse_prev_box_str);
        if pos.is_some() || bb.is_some() {
            any = true;
        }
        node_pos.push(pos);
        node_box.push(bb);
    }
    let mut edge_routes = Vec::with_capacity(g.edges.len());
    let mut edge_labels = Vec::with_capacity(g.edges.len());
    for ei in 0..g.edges.len() {
        let route = parse_edge_prev_route(g, ei);
        if route.is_some() {
            any = true;
        }
        edge_routes.push(route);
        edge_labels.push(parse_prev_edge_labels(&g.edges[ei]));
    }
    let mut cluster_boxes = BTreeMap::new();
    let mut cluster_labels = BTreeMap::new();
    capture_cluster_attrs(g, &mut Vec::new(), &mut cluster_boxes, &mut cluster_labels);
    if !cluster_boxes.is_empty() {
        any = true;
    }
    if !any {
        return Err(tween_fail(
            "tala-tween requires previous geometry attrs (node pos/tala-prev-pos, edge tala-prev-route, or cluster tala-prev-box)",
        ));
    }
    Ok(PrevGeometry {
        node_pos,
        node_box,
        edge_routes,
        edge_labels,
        cluster_boxes,
        cluster_labels,
    })
}

fn spline_from_polyline(pts: &[Pt]) -> Option<Spline> {
    if pts.len() < 2 {
        return None;
    }
    let mut lo = (f64::MAX, f64::MAX);
    let mut hi = (f64::MIN, f64::MIN);
    for &p in pts {
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    let mut cubic: Vec<Pt> = vec![pts[0]];
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        cubic.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
        cubic.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
        cubic.push(b);
    }
    Some(Spline {
        list: vec![Bezier {
            list: cubic,
            sflag: 0,
            eflag: 0,
            sp: (0.0, 0.0),
            ep: (0.0, 0.0),
        }],
        bb: (lo, hi),
    })
}

fn layout_geometry_bb(layout: &Layout) -> Option<((f64, f64), (f64, f64))> {
    let mut have = false;
    let mut lo = (f64::MAX, f64::MAX);
    let mut hi = (f64::MIN, f64::MIN);
    let mut include = |p: Pt| {
        have = true;
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    };
    for g in layout.node_geom.iter().flatten() {
        include(g.bb.0);
        include(g.bb.1);
    }
    for s in layout.splines.iter().flatten() {
        for b in &s.list {
            for &p in &b.list {
                include(p);
            }
        }
    }
    for c in &layout.clusters {
        include(c.bb.0);
        include(c.bb.1);
    }
    for p in layout.pos.iter().flatten() {
        include(*p);
    }
    if !have || !lo.0.is_finite() || !lo.1.is_finite() {
        return None;
    }
    Some((lo, hi))
}

fn synthetic_prev_layout(_g: &Graph, end: &Layout, prev: &PrevGeometry) -> Layout {
    let mut start = end.clone();
    for i in 0..end.pos.len() {
        let pos = prev.node_pos.get(i).copied().flatten();
        let bb = prev.node_box.get(i).copied().flatten();
        match (pos, bb) {
            (Some(p), Some(bb)) => {
                start.pos[i] = Some(p);
                let (w, h) = box_size(bb);
                let (lw, rw) = end
                    .node_geom
                    .get(i)
                    .copied()
                    .flatten()
                    .map(|g| {
                        let total = g.lw + g.rw;
                        if total > 0.0 && w > 0.0 {
                            (w * g.lw / total, w * g.rw / total)
                        } else {
                            (w / 2.0, w / 2.0)
                        }
                    })
                    .unwrap_or((w / 2.0, w / 2.0));
                start.node_geom[i] = Some(crate::cgraph::model::NodeGeom { bb, ht: h, lw, rw });
            }
            (Some(p), None) => {
                start.pos[i] = Some(p);
                start.node_geom[i] = end.node_geom.get(i).copied().flatten().map(|g| {
                    let (w, h) = box_size(g.bb);
                    crate::cgraph::model::NodeGeom {
                        bb: box_from_center_size(p, (w, h)),
                        ht: g.ht,
                        lw: g.lw,
                        rw: g.rw,
                    }
                });
            }
            _ => {
                start.pos[i] = None;
                start.node_geom[i] = None;
            }
        }
    }
    for ei in 0..end.splines.len() {
        start.splines[ei] = prev
            .edge_routes
            .get(ei)
            .and_then(|r| r.as_deref())
            .and_then(spline_from_polyline)
            .map(|mut s| {
                s.bb = end
                    .splines
                    .get(ei)
                    .and_then(|e| e.as_ref())
                    .map_or(((0.0, 0.0), (0.0, 0.0)), |e| e.bb);
                s
            });
        start.edge_label_pos[ei] = prev.edge_labels.get(ei).and_then(|l| l[0]);
        start.edge_xlabel_pos[ei] = prev.edge_labels.get(ei).and_then(|l| l[1]);
        start.head_label_pos[ei] = prev.edge_labels.get(ei).and_then(|l| l[2]);
        start.tail_label_pos[ei] = prev.edge_labels.get(ei).and_then(|l| l[3]);
        start.edge_label_set[ei] = start.edge_label_pos[ei].is_some();
        start.head_label_set[ei] = start.head_label_pos[ei].is_some();
        start.tail_label_set[ei] = start.tail_label_pos[ei].is_some();
    }
    for (ci, path) in end.cluster_paths.iter().enumerate() {
        if let Some(&bb) = prev.cluster_boxes.get(path) {
            let label_pos = prev
                .cluster_labels
                .get(path)
                .copied()
                .or_else(|| end.clusters.get(ci).and_then(|c| c.label_pos));
            let label_dimen = end.clusters.get(ci).and_then(|c| c.label_dimen);
            start.clusters[ci] = crate::cgraph::model::ClusterGeom {
                bb,
                label_pos,
                label_dimen,
            };
        }
    }
    if let Some(bb) = layout_geometry_bb(&start) {
        start.bb = bb;
    }
    start
}

fn layout_same_topology(start: &Graph, end: &Graph) -> bool {
    let n = start.iter_nodes().count();
    if n != end.iter_nodes().count() {
        return false;
    }
    for id in 0..n {
        if start.node_name(id) != end.node_name(id) {
            return false;
        }
    }
    if start.edges.len() != end.edges.len() {
        return false;
    }
    for (a, b) in start.edges.iter().zip(end.edges.iter()) {
        if a.tail != b.tail
            || a.head != b.head
            || a.key != b.key
            || start.node_name(a.tail) != end.node_name(b.tail)
            || start.node_name(a.head) != end.node_name(b.head)
        {
            return false;
        }
    }
    start.layout.cluster_paths == end.layout.cluster_paths
}

fn edge_identity(g: &Graph, ei: usize) -> (String, String, String) {
    let e = &g.edges[ei];
    (
        g.node_name(e.tail).to_string(),
        g.node_name(e.head).to_string(),
        e.key.clone(),
    )
}

fn edge_label_key(g: &Graph, ei: usize) -> String {
    let e = &g.edges[ei];
    format!(
        "{}->{}[{}]",
        g.node_name(e.tail),
        g.node_name(e.head),
        e.key
    )
}

struct TweenMatches {
    end_to_start_node: Vec<Option<usize>>,
    start_to_end_node: Vec<Option<usize>>,
    end_to_start_edge: Vec<Option<usize>>,
    start_to_end_edge: Vec<Option<usize>>,
    end_to_start_cluster: Vec<Option<usize>>,
}

fn cluster_name(g: &Graph, path: &[usize]) -> String {
    g.subgraph(path).name().to_string()
}

fn match_tween_graphs(start: &Graph, end: &Graph) -> TweenMatches {
    let n_start = start.iter_nodes().count();
    let n_end = end.iter_nodes().count();
    let mut start_by_name: BTreeMap<String, usize> = BTreeMap::new();
    for id in 0..n_start {
        start_by_name
            .entry(start.node_name(id).to_string())
            .or_insert(id);
    }
    let mut end_to_start_node = vec![None; n_end];
    let mut start_to_end_node = vec![None; n_start];
    for id in 0..n_end {
        if let Some(&sid) = start_by_name.get(end.node_name(id)) {
            end_to_start_node[id] = Some(sid);
            start_to_end_node[sid] = Some(id);
        }
    }
    let mut start_edges_by_key: BTreeMap<(String, String, String), Vec<usize>> = BTreeMap::new();
    for ei in 0..start.edges.len() {
        start_edges_by_key
            .entry(edge_identity(start, ei))
            .or_default()
            .push(ei);
    }
    for bucket in start_edges_by_key.values_mut() {
        bucket.reverse();
    }
    let mut end_to_start_edge = vec![None; end.edges.len()];
    let mut start_to_end_edge = vec![None; start.edges.len()];
    for ei in 0..end.edges.len() {
        if let Some(bucket) = start_edges_by_key.get_mut(&edge_identity(end, ei)) {
            if let Some(si) = bucket.pop() {
                end_to_start_edge[ei] = Some(si);
                start_to_end_edge[si] = Some(ei);
            }
        }
    }
    let mut start_cluster_by_path: BTreeMap<Vec<usize>, usize> = BTreeMap::new();
    let mut start_cluster_by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (si, path) in start.layout.cluster_paths.iter().enumerate() {
        start_cluster_by_path.insert(path.clone(), si);
        start_cluster_by_name
            .entry(cluster_name(start, path))
            .or_default()
            .push(si);
    }
    let mut end_to_start_cluster = vec![None; end.layout.cluster_paths.len()];
    let mut used_start_clusters = vec![false; start.layout.cluster_paths.len()];
    for (ci, path) in end.layout.cluster_paths.iter().enumerate() {
        if let Some(&si) = start_cluster_by_path.get(path) {
            end_to_start_cluster[ci] = Some(si);
            used_start_clusters[si] = true;
        }
    }
    for (ci, path) in end.layout.cluster_paths.iter().enumerate() {
        if end_to_start_cluster[ci].is_some() {
            continue;
        }
        if let Some(candidates) = start_cluster_by_name.get(&cluster_name(end, path)) {
            if let Some(&si) = candidates.iter().find(|&&si| !used_start_clusters[si]) {
                end_to_start_cluster[ci] = Some(si);
                used_start_clusters[si] = true;
            }
        }
    }
    TweenMatches {
        end_to_start_node,
        start_to_end_node,
        end_to_start_edge,
        start_to_end_edge,
        end_to_start_cluster,
    }
}

fn sample_bezier(p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: f64) -> Pt {
    let mt = 1.0 - t;
    let a = mt * mt * mt;
    let b = 3.0 * mt * mt * t;
    let c = 3.0 * mt * t * t;
    let d = t * t * t;
    (
        a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
        a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
    )
}

fn flatten_spline(s: &Spline) -> Vec<Pt> {
    let mut out = Vec::new();
    let mut push = |p: Pt| {
        if out
            .last()
            .is_none_or(|last: &Pt| (last.0 - p.0).abs() > 1e-9 || (last.1 - p.1).abs() > 1e-9)
        {
            out.push(p);
        }
    };
    for bez in &s.list {
        let pts = &bez.list;
        if pts.len() >= 4 && (pts.len() - 1) % 3 == 0 {
            for seg in (0..pts.len() - 1).step_by(3) {
                let (p0, p1, p2, p3) = (pts[seg], pts[seg + 1], pts[seg + 2], pts[seg + 3]);
                for j in 0..=8 {
                    push(sample_bezier(p0, p1, p2, p3, j as f64 / 8.0));
                }
            }
        } else {
            for &p in pts {
                push(p);
            }
        }
    }
    out
}

/// Arc-length resampling delegates to the shared deterministic tween pass
/// (`drawing_ir::tween::resample_polyline`), which owns the algorithm and the
/// 64-segment cap.  TALA keeps `(f64, f64)` points on its side of the adapter.
fn resample_polyline(pts: &[Pt], segments: usize) -> Vec<Pt> {
    let shared: Vec<drawing_ir::Point> = pts
        .iter()
        .map(|&(x, y)| drawing_ir::Point::new(x, y))
        .collect();
    shared_resample_polyline(&shared, segments)
        .into_iter()
        .map(|p| (p.x, p.y))
        .collect()
}

fn spline_segment_count(s: &Spline) -> usize {
    s.list
        .iter()
        .map(|b| {
            if b.list.len() >= 4 && (b.list.len() - 1) % 3 == 0 {
                (b.list.len() - 1) / 3
            } else {
                1
            }
        })
        .sum::<usize>()
        .max(1)
}

fn interpolate_spline(a: &Spline, b: &Spline, u: f64) -> Spline {
    if u <= 0.0 {
        return a.clone();
    }
    if u >= 1.0 {
        return b.clone();
    }
    let same_shape = a.list.len() == b.list.len()
        && a.list
            .iter()
            .zip(b.list.iter())
            .all(|(x, y)| x.list.len() == y.list.len());
    if same_shape {
        let list = a
            .list
            .iter()
            .zip(b.list.iter())
            .map(|(x, y)| Bezier {
                list: x
                    .list
                    .iter()
                    .zip(y.list.iter())
                    .map(|(&p, &q)| lerp_pt(p, q, u))
                    .collect(),
                sflag: y.sflag,
                eflag: y.eflag,
                sp: lerp_pt(x.sp, y.sp, u),
                ep: lerp_pt(x.ep, y.ep, u),
            })
            .collect();
        let mut sp = Spline { list, bb: b.bb };
        sp.bb = spline_bbox(&sp);
        return sp;
    }
    let k = (spline_segment_count(a).max(spline_segment_count(b)) * 4).clamp(4, 64);
    let pa = resample_polyline(&flatten_spline(a), k);
    let pb = resample_polyline(&flatten_spline(b), k);
    let mut pts = Vec::with_capacity(k + 1);
    for i in 0..=k {
        let p = pa.get(i).copied().unwrap_or((0.0, 0.0));
        let q = pb.get(i).copied().unwrap_or((0.0, 0.0));
        pts.push(lerp_pt(p, q, u));
    }
    let mut spline = spline_from_polyline(&pts).unwrap_or_else(|| b.clone());
    spline.list[0].sflag = b.list.first().map_or(0, |x| x.sflag);
    spline.list[0].eflag = b.list.last().map_or(0, |x| x.eflag);
    spline.bb = spline_bbox(&spline);
    spline
}

fn spline_bbox(s: &Spline) -> ((f64, f64), (f64, f64)) {
    let mut lo = (f64::MAX, f64::MAX);
    let mut hi = (f64::MIN, f64::MIN);
    for b in &s.list {
        for &p in &b.list {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
    }
    if lo.0 > hi.0 {
        ((0.0, 0.0), (0.0, 0.0))
    } else {
        (lo, hi)
    }
}

fn interpolate_opt_spline(a: Option<&Spline>, b: Option<&Spline>, u: f64) -> Option<Spline> {
    match (a, b) {
        (Some(a), Some(b)) => Some(interpolate_spline(a, b, u)),
        (None, Some(b)) => Some(b.clone()),
        (Some(a), None) => Some(a.clone()),
        (None, None) => None,
    }
}

fn interpolate_record_rects(
    a: Option<&Vec<((f64, f64), (f64, f64))>>,
    b: Option<&Vec<((f64, f64), (f64, f64))>>,
    u: f64,
) -> Option<Vec<((f64, f64), (f64, f64))>> {
    match (a, b) {
        (Some(a), Some(b)) if a.len() == b.len() => Some(
            a.iter()
                .zip(b.iter())
                .map(|(&x, &y)| lerp_box(x, y, u))
                .collect(),
        ),
        (_, Some(b)) => Some(b.clone()),
        (Some(a), None) => Some(a.clone()),
        (None, None) => None,
    }
}

fn interpolate_polygon(
    a: Option<&crate::cgraph::model::PolyEmit>,
    b: Option<&crate::cgraph::model::PolyEmit>,
    u: f64,
) -> Option<crate::cgraph::model::PolyEmit> {
    match (a, b) {
        (Some(a), Some(b)) if a.vertices.len() == b.vertices.len() => {
            Some(crate::cgraph::model::PolyEmit {
                vertices: a
                    .vertices
                    .iter()
                    .zip(b.vertices.iter())
                    .map(|(&p, &q)| lerp_pt(p, q, u))
                    .collect(),
                sides: b.sides,
                width: lerp_f64(a.width, b.width, u),
                height: lerp_f64(a.height, b.height, u),
            })
        }
        (_, Some(b)) => Some(b.clone()),
        (Some(a), None) => Some(a.clone()),
        (None, None) => None,
    }
}

fn interpolate_label(
    a_pos: Option<Pt>,
    a_set: bool,
    b_pos: Option<Pt>,
    b_set: bool,
    u: f64,
) -> (Option<Pt>, bool) {
    match (a_pos, b_pos) {
        (Some(a), Some(b)) => (
            Some(lerp_pt(a, b, u)),
            if u >= 1.0 { b_set } else { a_set || b_set },
        ),
        (None, Some(b)) => (Some(b), b_set),
        (Some(a), None) => (Some(a), if u < 1.0 { a_set } else { false }),
        (None, None) => (None, false),
    }
}

fn incident_edge_pivot(g: &Graph, layout: &Layout, node_id: usize) -> Option<Pt> {
    for (ei, e) in g.edges.iter().enumerate() {
        if e.tail != node_id && e.head != node_id {
            continue;
        }
        let Some(spline) = layout.splines.get(ei).and_then(|s| s.as_ref()) else {
            continue;
        };
        let first_point = spline.list.first().and_then(|b| b.list.first()).copied();
        let last_point = spline.list.last().and_then(|b| b.list.last()).copied();
        if e.tail == node_id {
            if let Some(p) = first_point {
                return Some(p);
            }
        }
        if let Some(p) = last_point {
            return Some(p);
        }
    }
    None
}

fn collect_enter_exit(
    start: &Graph,
    start_layout: &Layout,
    end: &Graph,
    end_layout: &Layout,
    matches: &TweenMatches,
    progress: f64,
    easing: TweenEasing,
) -> (
    Vec<TweenNodeGeometry>,
    Vec<TweenNodeGeometry>,
    Vec<TweenEdgeGeometry>,
) {
    let mut entering = Vec::new();
    let mut exiting = Vec::new();
    let mut exiting_edges = Vec::new();
    let enter_opacity = enter_exit_opacity(progress, SharedEasing::EaseInOut, true);
    let exit_opacity = enter_exit_opacity(progress, SharedEasing::EaseInOut, false);
    for eid in 0..end.iter_nodes().count() {
        let Some(sid) = matches.end_to_start_node[eid] else {
            let Some(geom) = end_layout.node_geom.get(eid).copied().flatten() else {
                continue;
            };
            let center = end_layout
                .pos
                .get(eid)
                .copied()
                .flatten()
                .unwrap_or_else(|| box_center(geom.bb));
            let anchor = incident_edge_pivot(end, end_layout, eid).unwrap_or(center);
            entering.push(TweenNodeGeometry {
                name: end.node_name(eid).to_string(),
                center,
                size: box_size(geom.bb),
                bb: geom.bb,
                opacity: enter_opacity,
                anchor,
            });
            continue;
        };
        let has_start = start_layout.pos.get(sid).copied().flatten().is_some()
            && start_layout.node_geom.get(sid).copied().flatten().is_some();
        if !has_start {
            let Some(geom) = end_layout.node_geom.get(eid).copied().flatten() else {
                continue;
            };
            let center = end_layout
                .pos
                .get(eid)
                .copied()
                .flatten()
                .unwrap_or_else(|| box_center(geom.bb));
            let anchor = incident_edge_pivot(end, end_layout, eid).unwrap_or(center);
            entering.push(TweenNodeGeometry {
                name: end.node_name(eid).to_string(),
                center,
                size: box_size(geom.bb),
                bb: geom.bb,
                opacity: enter_opacity,
                anchor,
            });
        }
    }
    let u = easing.fraction(progress);
    for sid in 0..start.iter_nodes().count() {
        if matches
            .start_to_end_node
            .get(sid)
            .copied()
            .flatten()
            .is_some()
        {
            continue;
        }
        let Some(geom) = start_layout.node_geom.get(sid).copied().flatten() else {
            continue;
        };
        let center0 = start_layout
            .pos
            .get(sid)
            .copied()
            .flatten()
            .unwrap_or_else(|| box_center(geom.bb));
        let pivot = incident_edge_pivot(start, start_layout, sid).unwrap_or(center0);
        let scale = 0.32 + 0.68 * (1.0 - u);
        let center = (
            pivot.0 + (center0.0 - pivot.0) * scale,
            pivot.1 + (center0.1 - pivot.1) * scale,
        );
        let size0 = box_size(geom.bb);
        let size = (size0.0 * scale, size0.1 * scale);
        exiting.push(TweenNodeGeometry {
            name: start.node_name(sid).to_string(),
            center,
            size,
            bb: box_from_center_size(center, size),
            opacity: exit_opacity,
            anchor: pivot,
        });
    }
    for si in 0..start.edges.len() {
        if matches
            .start_to_end_edge
            .get(si)
            .copied()
            .flatten()
            .is_some()
        {
            continue;
        }
        exiting_edges.push(TweenEdgeGeometry {
            key: edge_label_key(start, si),
            route: start_layout.splines.get(si).cloned().flatten(),
        });
    }
    (entering, exiting, exiting_edges)
}

/// Interpolate geometry between two completed TALA layouts.
///
/// The returned layout is indexed by the end graph's nodes/edges/clusters.
/// Nodes and edges present in both layouts interpolate linearly in the eased
/// parameter \`u = easing.fraction(progress)\`. End-only nodes and edges use
/// their final geometry (authored box/caption size, final route), matching
/// d2's "new objects appear at their final authored size along their final
/// routes" rule; start-only nodes/edges are reported by [\`tween_geometry\`].
/// Progress outside [0, 1] or NaN is rejected with Aborted.
pub fn tween_layouts(
    start: &Graph,
    end: &Graph,
    progress: f64,
    easing: TweenEasing,
) -> Result<Layout, LayoutFailure> {
    Ok(tween_geometry(start, end, progress, easing)?.layout)
}

/// Tween two completed layout chunks with the shared chunk-level tween pass
/// (T-096).  Chunks are decoded, aligned by element id, interpolated with the
/// shared easing/geometry rules and re-encoded; TALA's easing names map onto
/// the shared `Easing` values.
pub fn tween_chunks(
    before: &drawing_ir::LayoutChunk,
    after: &drawing_ir::LayoutChunk,
    progress: f64,
    easing: TweenEasing,
) -> Result<drawing_ir::LayoutChunk, TweenChunkError> {
    shared_tween_layout_chunks(before, after, progress, shared_easing(easing))
}

/// Like [\`tween_layouts\`], also returning entering/exiting geometry.
pub fn tween_geometry(
    start: &Graph,
    end: &Graph,
    progress: f64,
    easing: TweenEasing,
) -> Result<TweenGeometry, LayoutFailure> {
    validate_tween_progress(progress)?;
    let matches = match_tween_graphs(start, end);
    let (entering_nodes, exiting_nodes, exiting_edges) = collect_enter_exit(
        start,
        &start.layout,
        end,
        &end.layout,
        &matches,
        progress,
        easing,
    );
    if progress >= 1.0 {
        return Ok(TweenGeometry {
            layout: end.layout.clone(),
            entering_nodes,
            exiting_nodes,
            exiting_edges,
        });
    }
    if progress <= 0.0 && layout_same_topology(start, end) {
        return Ok(TweenGeometry {
            layout: start.layout.clone(),
            entering_nodes,
            exiting_nodes,
            exiting_edges,
        });
    }
    let layout = tween_layout_geometries(
        start,
        &start.layout,
        end,
        &end.layout,
        &matches,
        progress,
        easing,
    );
    Ok(TweenGeometry {
        layout,
        entering_nodes,
        exiting_nodes,
        exiting_edges,
    })
}

/// Return a cloned end graph whose layout is the interpolated tween frame.
/// Rendering this graph headlessly (e.g. gvc::Job with Format::Svg) produces
/// an intermediate frame; no process-global state is touched.
pub fn tween_graph(
    start: &Graph,
    end: &Graph,
    progress: f64,
    easing: TweenEasing,
) -> Result<Graph, LayoutFailure> {
    let layout = tween_layouts(start, end, progress, easing)?;
    let mut frame = end.clone();
    frame.layout = layout;
    Ok(frame)
}

/// One sampled frame of an N-frame tween sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct TweenFrame {
    pub progress: f64,
    pub geometry: TweenGeometry,
}

/// Sample an N-frame sequence between two completed TALA layouts.
///
/// `frame_count` is the number of samples including both held endpoints:
/// `frame_count >= 2` produces progress values `i / (frame_count - 1)` in
/// `[0, 1]` in playback order (so 5 samples give 0, 0.25, 0.5, 0.75, 1).
/// A single-sample sequence returns progress 0. `frame_count == 0` is
/// rejected with Aborted. Every frame is the complete [TweenGeometry],
/// including entering/exiting crossfade records.
pub fn tween_frame_geometries<S: TweenFrameSpec>(
    start: &Graph,
    end: &Graph,
    spec: S,
    easing: TweenEasing,
) -> Result<Vec<TweenFrame>, LayoutFailure> {
    let progresses = spec.tween_progresses()?;
    let mut frames = Vec::with_capacity(progresses.len());
    for progress in progresses {
        frames.push(TweenFrame {
            progress,
            geometry: tween_geometry(start, end, progress, easing)?,
        });
    }
    Ok(frames)
}

/// Sample an N-frame tween sequence at explicit progress values (in [0, 1]).
pub fn tween_frames_at(
    start: &Graph,
    end: &Graph,
    progresses: &[f64],
    easing: TweenEasing,
) -> Result<Vec<Graph>, LayoutFailure> {
    if progresses.is_empty() {
        return Err(tween_fail(
            "tala tween frame sequence requires at least one progress",
        ));
    }
    let mut frames = Vec::with_capacity(progresses.len());
    for &progress in progresses {
        frames.push(tween_graph(start, end, progress, easing)?);
    }
    Ok(frames)
}

/// Frame sampling specification accepted by [tween_frames]: either a sample
/// count (including both endpoints) or an explicit progress slice.
pub trait TweenFrameSpec {
    fn tween_progresses(self) -> Result<Vec<f64>, LayoutFailure>;
}

impl TweenFrameSpec for usize {
    fn tween_progresses(self) -> Result<Vec<f64>, LayoutFailure> {
        if self == 0 {
            return Err(tween_fail(
                "tala tween frame sequence requires at least one frame",
            ));
        }
        if self == 1 {
            return Ok(vec![0.0]);
        }
        Ok((0..self).map(|i| i as f64 / (self - 1) as f64).collect())
    }
}

impl TweenFrameSpec for &[f64] {
    fn tween_progresses(self) -> Result<Vec<f64>, LayoutFailure> {
        if self.is_empty() {
            return Err(tween_fail(
                "tala tween frame sequence requires at least one progress",
            ));
        }
        Ok(self.to_vec())
    }
}

impl<const N: usize> TweenFrameSpec for [f64; N] {
    fn tween_progresses(self) -> Result<Vec<f64>, LayoutFailure> {
        self.as_slice().tween_progresses()
    }
}

impl<const N: usize> TweenFrameSpec for &[f64; N] {
    fn tween_progresses(self) -> Result<Vec<f64>, LayoutFailure> {
        self.as_slice().tween_progresses()
    }
}

/// Sample an N-frame sequence of renderable graphs (end topology plus the
/// interpolated layout for each sample). The spec can be a frame count
/// (`usize`, including both held endpoints) or an explicit progress slice /
/// array. With 5 samples the progress values are 0, 0.25, 0.5, 0.75, 1.
pub fn tween_frames<S: TweenFrameSpec>(
    start: &Graph,
    end: &Graph,
    spec: S,
    easing: TweenEasing,
) -> Result<Vec<Graph>, LayoutFailure> {
    let progresses = spec.tween_progresses()?;
    let mut frames = Vec::with_capacity(progresses.len());
    for progress in progresses {
        frames.push(tween_graph(start, end, progress, easing)?);
    }
    Ok(frames)
}

/// Alias for [tween_frames].
pub fn tween_sequence<S: TweenFrameSpec>(
    start: &Graph,
    end: &Graph,
    spec: S,
    easing: TweenEasing,
) -> Result<Vec<Graph>, LayoutFailure> {
    tween_frames(start, end, spec, easing)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TweenDimUnit {
    Point,
    Percent,
}

fn node_dim_attr(g: &Graph, id: usize, names: &[&str]) -> Option<(f64, TweenDimUnit)> {
    for name in names {
        for cand in attr_variants(name) {
            let Some(raw) = g
                .node(id)
                .attrs
                .get(&cand)
                .or_else(|| g.attr(&[], AttrCat::Node, &cand))
            else {
                continue;
            };
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(body) = trimmed.strip_suffix('%') {
                if body.trim().parse::<f64>().is_ok_and(|v| v.is_finite()) {
                    return Some((body.trim().parse::<f64>().ok()?, TweenDimUnit::Percent));
                }
            } else if let Ok(v) = trimmed.parse::<f64>() {
                if v.is_finite() {
                    return Some((v, TweenDimUnit::Point));
                }
            }
        }
    }
    None
}

fn tween_axis_interpolates(
    start: &Graph,
    sid: usize,
    end: &Graph,
    eid: usize,
    names: &[&str],
) -> bool {
    match (
        node_dim_attr(start, sid, names),
        node_dim_attr(end, eid, names),
    ) {
        (Some((_, ua)), Some((_, ub))) => ua == ub,
        (Some((_, TweenDimUnit::Percent)), None) | (None, Some((_, TweenDimUnit::Percent))) => {
            false
        }
        _ => true,
    }
}

fn tween_shape_equal_sided(start: &Graph, sid: usize, end: &Graph, eid: usize) -> bool {
    let end_shape = node_attr_any(end, eid, &["shape", "tala-shape"]).unwrap_or("");
    let start_shape = node_attr_any(start, sid, &["shape", "tala-shape"]).unwrap_or("");
    let is_equal = |raw: &str| {
        let norm = raw.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        matches!(
            norm.as_str(),
            "circle" | "doublecircle" | "mcircle" | "square"
        )
    };
    is_equal(end_shape) || is_equal(start_shape)
}

fn tween_layout_geometries(
    start: &Graph,
    start_layout: &Layout,
    end: &Graph,
    end_layout: &Layout,
    matches: &TweenMatches,
    progress: f64,
    easing: TweenEasing,
) -> Layout {
    let u = easing.fraction(progress);
    let n_nodes = end.iter_nodes().count();
    let n_edges = end.edges.len();
    let n_clusters = end.layout.cluster_paths.len();
    let mut out = end_layout.clone();
    out.pos.assign_filled(n_nodes, None);
    out.node_geom.assign_filled(n_nodes, None);
    out.node_xlabel_pos.assign_filled(n_nodes, None);
    out.record_rects.assign_filled(n_nodes, None);
    out.polygon.assign_filled(n_nodes, None);
    out.node_channel.assign_filled(n_nodes, None);
    out.node_label_channel.assign_filled(n_nodes, None);
    out.node_label_anchor.assign_filled(n_nodes, None);
    out.node_xlabel_anchor.assign_filled(n_nodes, None);
    let enter_opacity = enter_exit_opacity(progress, SharedEasing::EaseInOut, true);
    for eid in 0..n_nodes {
        let end_pos = end_layout.pos.get(eid).copied().flatten();
        let end_geom = end_layout.node_geom.get(eid).copied().flatten();
        let sid = matches.end_to_start_node.get(eid).copied().flatten();
        let start_pos = sid.and_then(|s| start_layout.pos.get(s).copied().flatten());
        let start_geom = sid.and_then(|s| start_layout.node_geom.get(s).copied().flatten());
        match (sid, start_pos, start_geom, end_pos, end_geom) {
            (Some(s), Some(sp), Some(sg), Some(ep), Some(eg)) => {
                out.pos[eid] = Some(lerp_pt(sp, ep, u));
                let (sw, sh) = box_size(sg.bb);
                let (ew, eh) = box_size(eg.bb);
                // d2 TweenResize rules: percentage and point values do not
                // mix, and equal-sided shapes hold their authored endpoint
                // size when the start dimensions are unequal so intermediate
                // circle/square frames stay valid.
                let authored_start_unequal = match (
                    node_dim_attr(start, s, &["width", "tala-width"]),
                    node_dim_attr(start, s, &["height", "tala-height"]),
                ) {
                    (Some((w0, uw)), Some((h0, uh))) => uw == uh && (w0 - h0).abs() > 1e-6,
                    _ => false,
                };
                let equal_hold = tween_shape_equal_sided(start, s, end, eid)
                    && ((sw - sh).abs() > 1e-6 || authored_start_unequal);
                let hold_w = equal_hold
                    || !tween_axis_interpolates(start, s, end, eid, &["width", "tala-width"]);
                let hold_h = equal_hold
                    || !tween_axis_interpolates(start, s, end, eid, &["height", "tala-height"]);
                let w = if hold_w { ew } else { lerp_f64(sw, ew, u) };
                let h = if hold_h { eh } else { lerp_f64(sh, eh, u) };
                let bb = box_from_center_size(lerp_pt(sp, ep, u), (w, h));
                out.node_geom[eid] = Some(crate::cgraph::model::NodeGeom {
                    bb,
                    ht: lerp_f64(sg.ht, eg.ht, u),
                    lw: lerp_f64(sg.lw, eg.lw, u),
                    rw: lerp_f64(sg.rw, eg.rw, u),
                });
                out.node_xlabel_pos[eid] = lerp_opt_pt(
                    start_layout.node_xlabel_pos.get(s).copied().flatten(),
                    end_layout.node_xlabel_pos.get(eid).copied().flatten(),
                    u,
                );
                out.record_rects[eid] = interpolate_record_rects(
                    start_layout.record_rects.get(s).and_then(|r| r.as_ref()),
                    end_layout.record_rects.get(eid).and_then(|r| r.as_ref()),
                    u,
                );
                out.polygon[eid] = interpolate_polygon(
                    start_layout.polygon.get(s).and_then(|p| p.as_ref()),
                    end_layout.polygon.get(eid).and_then(|p| p.as_ref()),
                    u,
                );
                out.node_channel[eid] = lerp_channel(
                    start_layout.node_channel.get(s).copied().flatten(),
                    end_layout.node_channel.get(eid).copied().flatten(),
                    u,
                );
                out.node_label_channel[eid] = lerp_channel(
                    start_layout.node_label_channel.get(s).copied().flatten(),
                    end_layout.node_label_channel.get(eid).copied().flatten(),
                    u,
                );
                out.node_label_anchor[eid] = lerp_anchor(
                    start_layout.node_label_anchor.get(s).copied().flatten(),
                    end_layout.node_label_anchor.get(eid).copied().flatten(),
                    u,
                );
                out.node_xlabel_anchor[eid] = lerp_anchor(
                    start_layout.node_xlabel_anchor.get(s).copied().flatten(),
                    end_layout.node_xlabel_anchor.get(eid).copied().flatten(),
                    u,
                );
            }
            _ => {
                // Entering node (or a node without previous geometry): final
                // authored geometry/anchor is used for the whole interval.
                out.pos[eid] = end_pos;
                out.node_geom[eid] = end_geom;
                out.node_xlabel_pos[eid] = end_layout.node_xlabel_pos.get(eid).copied().flatten();
                out.record_rects[eid] = end_layout.record_rects.get(eid).cloned().flatten();
                out.polygon[eid] = end_layout.polygon.get(eid).cloned().flatten();
                out.node_channel[eid] = Some(crate::cgraph::model::RenderChannel {
                    opacity: Some(enter_opacity),
                    visible: Some(true),
                });
                out.node_label_channel[eid] =
                    end_layout.node_label_channel.get(eid).copied().flatten();
                out.node_label_anchor[eid] =
                    end_layout.node_label_anchor.get(eid).copied().flatten();
                out.node_xlabel_anchor[eid] =
                    end_layout.node_xlabel_anchor.get(eid).copied().flatten();
            }
        }
    }
    out.splines.assign_filled(n_edges, None);
    out.edge_label_pos.assign_filled(n_edges, None);
    out.edge_label_set.assign_filled(n_edges, false);
    out.edge_xlabel_pos.assign_filled(n_edges, None);
    out.head_label_pos.assign_filled(n_edges, None);
    out.head_label_set.assign_filled(n_edges, false);
    out.tail_label_pos.assign_filled(n_edges, None);
    out.tail_label_set.assign_filled(n_edges, false);
    out.edge_channel.assign_filled(n_edges, None);
    out.edge_label_channel.assign_filled(n_edges, None);
    out.edge_label_anchor.assign_filled(n_edges, None);
    out.edge_xlabel_anchor.assign_filled(n_edges, None);
    out.head_label_anchor.assign_filled(n_edges, None);
    out.tail_label_anchor.assign_filled(n_edges, None);
    for ei in 0..n_edges {
        let si = matches.end_to_start_edge.get(ei).copied().flatten();
        let start_spline = si.and_then(|s| start_layout.splines.get(s).and_then(|x| x.as_ref()));
        let end_spline = end_layout.splines.get(ei).and_then(|x| x.as_ref());
        out.splines[ei] = if si.is_some() && start_spline.is_some() && end_spline.is_some() {
            interpolate_opt_spline(start_spline, end_spline, u)
        } else {
            // New/deleted route: end route (final) when present, otherwise
            // retain any start route only for the end-side interpolation.
            end_spline
                .cloned()
                .or_else(|| if u < 1.0 { start_spline.cloned() } else { None })
        };
        let labels = if let Some(s) = si {
            [
                interpolate_label(
                    start_layout.edge_label_pos.get(s).copied().flatten(),
                    start_layout.edge_label_set.get(s).copied().unwrap_or(false),
                    end_layout.edge_label_pos.get(ei).copied().flatten(),
                    end_layout.edge_label_set.get(ei).copied().unwrap_or(false),
                    u,
                ),
                interpolate_label(
                    start_layout.edge_xlabel_pos.get(s).copied().flatten(),
                    start_layout
                        .edge_xlabel_pos
                        .get(s)
                        .copied()
                        .flatten()
                        .is_some(),
                    end_layout.edge_xlabel_pos.get(ei).copied().flatten(),
                    end_layout
                        .edge_xlabel_pos
                        .get(ei)
                        .copied()
                        .flatten()
                        .is_some(),
                    u,
                ),
                interpolate_label(
                    start_layout.head_label_pos.get(s).copied().flatten(),
                    start_layout.head_label_set.get(s).copied().unwrap_or(false),
                    end_layout.head_label_pos.get(ei).copied().flatten(),
                    end_layout.head_label_set.get(ei).copied().unwrap_or(false),
                    u,
                ),
                interpolate_label(
                    start_layout.tail_label_pos.get(s).copied().flatten(),
                    start_layout.tail_label_set.get(s).copied().unwrap_or(false),
                    end_layout.tail_label_pos.get(ei).copied().flatten(),
                    end_layout.tail_label_set.get(ei).copied().unwrap_or(false),
                    u,
                ),
            ]
        } else {
            [
                (
                    end_layout.edge_label_pos.get(ei).copied().flatten(),
                    end_layout.edge_label_set.get(ei).copied().unwrap_or(false),
                ),
                (
                    end_layout.edge_xlabel_pos.get(ei).copied().flatten(),
                    end_layout
                        .edge_xlabel_pos
                        .get(ei)
                        .copied()
                        .flatten()
                        .is_some(),
                ),
                (
                    end_layout.head_label_pos.get(ei).copied().flatten(),
                    end_layout.head_label_set.get(ei).copied().unwrap_or(false),
                ),
                (
                    end_layout.tail_label_pos.get(ei).copied().flatten(),
                    end_layout.tail_label_set.get(ei).copied().unwrap_or(false),
                ),
            ]
        };
        out.edge_label_pos[ei] = labels[0].0;
        out.edge_label_set[ei] = labels[0].1;
        out.edge_xlabel_pos[ei] = labels[1].0;
        out.head_label_pos[ei] = labels[2].0;
        out.head_label_set[ei] = labels[2].1;
        out.tail_label_pos[ei] = labels[3].0;
        out.tail_label_set[ei] = labels[3].1;
        out.edge_channel[ei] = lerp_channel(
            si.and_then(|s| start_layout.edge_channel.get(s).copied().flatten()),
            end_layout.edge_channel.get(ei).copied().flatten(),
            u,
        );
        out.edge_label_channel[ei] = lerp_channel(
            si.and_then(|s| start_layout.edge_label_channel.get(s).copied().flatten()),
            end_layout.edge_label_channel.get(ei).copied().flatten(),
            u,
        );
        out.edge_label_anchor[ei] = lerp_anchor(
            si.and_then(|s| start_layout.edge_label_anchor.get(s).copied().flatten()),
            end_layout.edge_label_anchor.get(ei).copied().flatten(),
            u,
        );
        out.edge_xlabel_anchor[ei] = lerp_anchor(
            si.and_then(|s| start_layout.edge_xlabel_anchor.get(s).copied().flatten()),
            end_layout.edge_xlabel_anchor.get(ei).copied().flatten(),
            u,
        );
        out.head_label_anchor[ei] = lerp_anchor(
            si.and_then(|s| start_layout.head_label_anchor.get(s).copied().flatten()),
            end_layout.head_label_anchor.get(ei).copied().flatten(),
            u,
        );
        out.tail_label_anchor[ei] = lerp_anchor(
            si.and_then(|s| start_layout.tail_label_anchor.get(s).copied().flatten()),
            end_layout.tail_label_anchor.get(ei).copied().flatten(),
            u,
        );
    }
    out.clusters = end_layout.clusters.clone();
    out.cluster_label_channels.assign_filled(n_clusters, None);
    out.cluster_label_anchors.assign_filled(n_clusters, None);
    for ci in 0..n_clusters {
        let end_cluster = match end_layout.clusters.get(ci) {
            Some(c) => c,
            None => continue,
        };
        let si = matches.end_to_start_cluster.get(ci).copied().flatten();
        match si.and_then(|s| start_layout.clusters.get(s).map(|c| (s, c))) {
            Some((s, sc)) => {
                let sc_start = start_layout.clusters.get(s).unwrap_or(sc);
                out.clusters[ci] = crate::cgraph::model::ClusterGeom {
                    bb: lerp_box(sc_start.bb, end_cluster.bb, u),
                    label_pos: lerp_opt_pt(sc_start.label_pos, end_cluster.label_pos, u),
                    label_dimen: end_cluster.label_dimen.or(sc_start.label_dimen),
                };
                out.cluster_label_channels[ci] = lerp_channel(
                    start_layout
                        .cluster_label_channels
                        .get(s)
                        .copied()
                        .flatten(),
                    end_layout.cluster_label_channels.get(ci).copied().flatten(),
                    u,
                );
                out.cluster_label_anchors[ci] = lerp_anchor(
                    start_layout.cluster_label_anchors.get(s).copied().flatten(),
                    end_layout.cluster_label_anchors.get(ci).copied().flatten(),
                    u,
                );
            }
            None => {
                out.clusters[ci] = end_cluster.clone();
                out.cluster_label_channels[ci] =
                    end_layout.cluster_label_channels.get(ci).copied().flatten();
                out.cluster_label_anchors[ci] =
                    end_layout.cluster_label_anchors.get(ci).copied().flatten();
            }
        }
    }
    out.cluster_paths = end_layout.cluster_paths.clone();
    if start_layout.bb.0.0.is_finite() && end_layout.bb.0.0.is_finite() {
        out.bb = lerp_box(start_layout.bb, end_layout.bb, u);
    }
    out.root_label_pos = lerp_opt_pt(start_layout.root_label_pos, end_layout.root_label_pos, u);
    out.root_label_dimen = end_layout
        .root_label_dimen
        .or(start_layout.root_label_dimen);
    out.root_label_channel = lerp_channel(
        start_layout.root_label_channel,
        end_layout.root_label_channel,
        u,
    );
    out.root_label_anchor = lerp_anchor(
        start_layout.root_label_anchor,
        end_layout.root_label_anchor,
        u,
    );
    out
}

pub(crate) fn apply_saved_tween(
    g: &mut Graph,
    prev: &PrevGeometry,
    req: TweenRequest,
) -> Result<(), LayoutFailure> {
    if req.progress >= 1.0 {
        return Ok(());
    }
    let end_layout = g.layout.clone();
    let start_layout = synthetic_prev_layout(g, &end_layout, prev);
    let matches = match_tween_graphs(g, g);
    let layout = tween_layout_geometries(
        g,
        &start_layout,
        g,
        &end_layout,
        &matches,
        req.progress,
        req.easing,
    );
    g.layout = layout;
    Ok(())
}

pub(crate) fn tween_request(g: &Graph) -> Result<Option<TweenRequest>, LayoutFailure> {
    parse_tween_request(g)
}

#[derive(Clone, Copy, Debug, Default)]
struct TalaOptions {
    continuity: bool,
    paint: bool,
    nested_hints: bool,
    export_previous: bool,
}

impl TalaOptions {
    fn parse(g: &Graph) -> Self {
        TalaOptions {
            continuity: graph_bool_attr(g, "tala-continuity"),
            paint: graph_bool_attr(g, "tala-paint"),
            nested_hints: graph_bool_attr(g, "tala-nested-hints"),
            export_previous: graph_bool_attr(g, "tala-export-previous"),
        }
    }
}

fn parse_seeds(raw: Option<&str>) -> Result<Vec<i64>, LayoutFailure> {
    let raw = raw.unwrap_or(DEFAULT_SEEDS);
    let entries: Vec<&str> = raw.split(',').collect();
    if entries.len() > MAX_SEED_ENTRIES {
        return Err(fail(format!(
            "tala accepts at most {MAX_SEED_ENTRIES} seed entries"
        )));
    }
    let mut unique: Vec<i64> = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let trimmed = entry.trim();
        let seed: i64 = trimmed.parse().map_err(|_| {
            fail(format!(
                "invalid tala seed at index {i} ({entry:?}): must be a signed 64-bit integer"
            ))
        })?;
        if unique.contains(&seed) {
            continue;
        }
        if unique.len() >= MAX_SEEDS {
            return Err(fail(format!(
                "tala supports at most {MAX_SEEDS} unique seeds"
            )));
        }
        unique.push(seed);
    }
    if unique.is_empty() {
        return Err(fail("tala requires at least one seed"));
    }
    Ok(unique)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn right(self) -> f64 {
        self.x + self.w
    }
    fn bottom(self) -> f64 {
        self.y + self.h
    }
    fn cx(self) -> f64 {
        self.x + self.w / 2.0
    }
    fn cy(self) -> f64 {
        self.y + self.h / 2.0
    }
    fn inflated(self, by: f64) -> Rect {
        Rect {
            x: self.x - by,
            y: self.y - by,
            w: self.w + 2.0 * by,
            h: self.h + 2.0 * by,
        }
    }
    fn overlaps(self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TableKind {
    Table,
    SqlTable,
    Class,
}

impl TableKind {
    fn as_str(self) -> &'static str {
        match self {
            TableKind::Table => "table",
            TableKind::SqlTable => "sql_table",
            TableKind::Class => "class",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TableAnchor {
    fx: f64,
    fy: f64,
    fw: f64,
    fh: f64,
    side: Option<Side>,
}

#[derive(Clone, Copy, Debug)]
struct TableCell {
    row: usize,
    col: usize,
    fx: f64,
    fy: f64,
    fw: f64,
    fh: f64,
}

#[derive(Clone, Debug)]
struct TableModel {
    kind: TableKind,
    cols: usize,
    rows: usize,
    col_names: Vec<String>,
    column_types: Vec<String>,
    primary_key: Vec<String>,
    foreign_keys: Vec<String>,
    header_fill: Option<String>,
    compartment_fills: Vec<String>,
    compartment_rows: Vec<(usize, usize)>,
    cell_texts: Vec<Vec<String>>,
    cells: Vec<TableCell>,
    separator_x: Vec<f64>,
    separator_y: Vec<f64>,
    compartment_boundaries: Vec<f64>,
    compartments: usize,
    width: f64,
    height: f64,
}

fn attr_variants(name: &str) -> Vec<String> {
    let mut out = vec![name.to_string()];
    let underscore = name.replace('-', "_");
    if !out.contains(&underscore) {
        out.push(underscore);
    }
    let hyphen = name.replace('_', "-");
    if !out.contains(&hyphen) {
        out.push(hyphen);
    }
    out
}

fn node_attr_any<'a>(g: &'a Graph, id: usize, names: &[&str]) -> Option<&'a str> {
    for name in names {
        for cand in attr_variants(name) {
            if let Some(v) = g.node(id).attrs.get(&cand).filter(|v| !v.is_empty()) {
                return Some(v);
            }
        }
    }
    for name in names {
        for cand in attr_variants(name) {
            if let Some(v) = g.attr(&[], AttrCat::Node, &cand).filter(|v| !v.is_empty()) {
                return Some(v);
            }
        }
    }
    None
}

fn edge_attr_any<'a>(g: &'a Graph, ei: usize, names: &[&str]) -> Option<&'a str> {
    for name in names {
        for cand in attr_variants(name) {
            if let Some(v) = g.edges[ei].attrs.get(&cand).filter(|v| !v.is_empty()) {
                return Some(v);
            }
        }
    }
    None
}

fn node_kind_value(raw: &str) -> Option<TableKind> {
    match crate::layout::conventions::special_shape(raw)? {
        crate::layout::conventions::SpecialShape::Table => Some(TableKind::Table),
        crate::layout::conventions::SpecialShape::SqlTable => Some(TableKind::SqlTable),
        crate::layout::conventions::SpecialShape::Class => Some(TableKind::Class),
        crate::layout::conventions::SpecialShape::Container => None,
    }
}

fn node_table_kind(g: &Graph, id: usize) -> Option<TableKind> {
    for name in [
        "tala-shape",
        "tala-table-kind",
        "table-shape",
        "node-table-shape",
        "shape",
    ] {
        if let Some(raw) = node_attr_any(g, id, &[name]) {
            if let Some(kind) = node_kind_value(raw) {
                return Some(kind);
            }
        }
    }
    for name in [
        "tala-table",
        "table",
        "sql-table",
        "class-box",
        "tala-class",
    ] {
        if let Some(raw) = node_attr_any(g, id, &[name]) {
            if let Some(kind) = node_kind_value(raw) {
                return Some(kind);
            }
            if parse_bool_attr(raw) == Some(true) {
                return Some(if name.contains("class") {
                    TableKind::Class
                } else if name.contains("sql") {
                    TableKind::SqlTable
                } else {
                    TableKind::Table
                });
            }
        }
    }
    None
}

fn split_cell_text(raw: &str) -> Vec<String> {
    raw.split([',', '|'])
        .map(|s| s.trim().to_string())
        .collect()
}

fn split_row_text(raw: &str) -> Vec<String> {
    raw.split([';', '\n', '\r'])
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

fn parse_float_list(raw: &str) -> Vec<f64> {
    raw.split([',', '|', ';', ' ', '\t', '\n', '\r'])
        .filter_map(|p| p.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect()
}

fn numbered_row_attrs(g: &Graph, id: usize) -> Vec<String> {
    let mut rows: Vec<(usize, String)> = Vec::new();
    for def in g.node(id).attrs.iter() {
        let lower = def.name.to_ascii_lowercase();
        let rest = lower
            .strip_prefix("row")
            .or_else(|| lower.strip_prefix("tala-row"))
            .or_else(|| lower.strip_prefix("table-row"));
        if let Some(rest) = rest {
            if let Ok(ix) = rest.parse::<usize>() {
                if !def.defval.is_empty() {
                    rows.push((ix, def.defval.to_string()));
                }
            }
        }
    }
    rows.sort_by_key(|(ix, _)| *ix);
    rows.into_iter().map(|(_, text)| text).collect()
}

fn split_column_defs(raw: &str) -> Vec<(String, Option<String>)> {
    let sql_words = [
        "int",
        "integer",
        "bigint",
        "smallint",
        "tinyint",
        "serial",
        "bigserial",
        "varchar",
        "char",
        "character",
        "nvarchar",
        "nchar",
        "text",
        "boolean",
        "bool",
        "date",
        "time",
        "timestamp",
        "timestamptz",
        "datetime",
        "numeric",
        "decimal",
        "real",
        "double",
        "float",
        "uuid",
        "json",
        "jsonb",
        "blob",
        "bytea",
        "binary",
        "enum",
        "money",
    ];
    split_cell_text(raw)
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(|entry| {
            if let Some((name, ty)) = entry.split_once(':') {
                let name = name.trim();
                let ty = ty.trim();
                if !name.is_empty() && !ty.is_empty() {
                    return (name.to_string(), Some(ty.to_string()));
                }
            }
            let mut parts = entry.split_whitespace();
            if let (Some(first), Some(second)) = (parts.next(), parts.next()) {
                let second_l = second.to_ascii_lowercase();
                let rest_ok = parts.next().is_none();
                if rest_ok
                    && sql_words
                        .iter()
                        .any(|w| second_l == *w || second_l.starts_with(&format!("{w}(")))
                {
                    return (
                        first.to_string(),
                        Some(entry[first.len()..].trim().to_string()),
                    );
                }
            }
            (entry, None)
        })
        .collect()
}

fn rows_from_attr_text(raw: &str) -> Vec<Vec<String>> {
    let parts = if raw.contains([';', '\n', '\r']) {
        split_row_text(raw)
    } else {
        vec![raw.trim().to_string()]
    };
    parts
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(|s| split_cell_text(&s))
        .collect()
}

fn load_table_model(g: &Graph, id: usize) -> Option<TableModel> {
    let kind = node_table_kind(g, id)?;
    let fontsize = node_attr_any(g, id, &["fontsize"])
        .and_then(parse_f64_attr)
        .unwrap_or(14.0)
        .max(4.0);
    let mut pad_x = 6.0f64;
    let mut pad_y = 4.0f64;
    if let Some(raw) = node_attr_any(
        g,
        id,
        &["cell-padding", "table-padding", "cell_padding", "padding"],
    ) {
        let vals = parse_float_list(raw);
        if vals.len() == 1 {
            pad_x = vals[0].max(0.0);
            pad_y = vals[0].max(0.0);
        } else if vals.len() >= 2 {
            pad_x = vals[0].max(0.0);
            pad_y = vals[1].max(0.0);
        }
    }
    if let Some(v) = node_attr_any(g, id, &["cell-padding-x", "padding-x"]).and_then(parse_f64_attr)
    {
        pad_x = v.max(0.0);
    }
    if let Some(v) = node_attr_any(g, id, &["cell-padding-y", "padding-y"]).and_then(parse_f64_attr)
    {
        pad_y = v.max(0.0);
    }

    let column_defs: Vec<(String, Option<String>)> = node_attr_any(
        g,
        id,
        &[
            "columns",
            "cols",
            "tala-columns",
            "table-columns",
            "sql-columns",
        ],
    )
    .map(split_column_defs)
    .unwrap_or_default();
    let columns: Vec<String> = column_defs.iter().map(|(name, _)| name.clone()).collect();
    let mut column_types: Vec<String> = column_defs
        .iter()
        .map(|(_, ty)| ty.clone().unwrap_or_default())
        .collect();
    let explicit_types: Vec<String> = node_attr_any(
        g,
        id,
        &[
            "column-types",
            "column_types",
            "col-types",
            "sql-types",
            "sql-types-list",
            "types",
            "tala-column-types",
            "tala-table-types",
        ],
    )
    .map(split_cell_text)
    .unwrap_or_default();
    if !explicit_types.is_empty() {
        if column_types.len() < explicit_types.len() {
            column_types.resize(explicit_types.len(), String::new());
        }
        for (i, ty) in explicit_types.into_iter().enumerate() {
            column_types[i] = ty;
        }
    }
    let primary_key: Vec<String> = node_attr_any(
        g,
        id,
        &[
            "primary-key",
            "primary-keys",
            "primary_key",
            "pk",
            "tala-primary-key",
            "tala-table-primary-key",
        ],
    )
    .map(split_cell_text)
    .into_iter()
    .flatten()
    .filter(|s| !s.is_empty())
    .collect();
    let foreign_keys: Vec<String> = node_attr_any(
        g,
        id,
        &[
            "foreign-keys",
            "foreign_keys",
            "foreign-key",
            "fks",
            "sql-foreign-keys",
            "tala-foreign-keys",
            "tala-table-foreign-keys",
        ],
    )
    .map(split_cell_text)
    .into_iter()
    .flatten()
    .filter(|s| !s.is_empty())
    .collect();
    let header_fill = node_attr_any(
        g,
        id,
        &[
            "header-fill",
            "header-fillcolor",
            "header-fill-color",
            "header-background",
            "header-bgcolor",
            "tala-table-header-fill",
        ],
    )
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());
    let compartment_fill_attr = node_attr_any(
        g,
        id,
        &[
            "compartment-fills",
            "compartment-fillcolors",
            "compartment-fill",
            "section-fills",
            "tala-table-compartment-fills",
        ],
    )
    .map(|raw| {
        raw.split([';', ',', '|'])
            .map(|s| s.trim().to_string())
            .collect::<Vec<_>>()
    });
    let fields_fill = node_attr_any(g, id, &["fields-fill", "field-fill", "attributes-fill"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let methods_fill = node_attr_any(g, id, &["methods-fill", "method-fill", "operations-fill"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let body_fill = node_attr_any(g, id, &["body-fill", "body-fillcolor", "table-fill"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let headers: Vec<String> = node_attr_any(
        g,
        id,
        &[
            "headers",
            "header",
            "header-labels",
            "column-labels",
            "column-headers",
            "column-names",
        ],
    )
    .map(split_cell_text)
    .unwrap_or_default();

    let rows_attr = node_attr_any(
        g,
        id,
        &[
            "rows",
            "cells",
            "data",
            "table-rows",
            "tala-rows",
            "tala-cells",
            "body",
        ],
    );
    let mut grid: Vec<Vec<String>> = rows_attr.map(rows_from_attr_text).unwrap_or_default();
    if grid.is_empty() && rows_attr.is_none() && kind != TableKind::Class {
        for text in numbered_row_attrs(g, id) {
            grid.push(split_cell_text(&text));
        }
    }

    let mut compartments = 1usize;
    let mut class_sections: Vec<usize> = Vec::new();
    let mut header_row: Vec<String>;
    if kind == TableKind::Class {
        header_row = if !headers.is_empty() {
            headers
        } else if !columns.is_empty() {
            columns.clone()
        } else if let Some(v) = node_attr_any(g, id, &["title", "class-name", "name"]) {
            vec![v.trim().to_string()]
        } else if let Some(v) = g.node_attr(id, "label").filter(|v| !v.trim().is_empty()) {
            vec![v.trim().to_string()]
        } else {
            vec![g.node_name(id).to_string()]
        };
        if grid.is_empty() {
            let mut field_rows: Vec<Vec<String>> = Vec::new();
            if let Some(v) = node_attr_any(
                g,
                id,
                &[
                    "fields",
                    "attributes",
                    "members",
                    "properties",
                    "tala-fields",
                ],
            ) {
                field_rows.extend(rows_from_attr_text(v));
            }
            let mut method_rows: Vec<Vec<String>> = Vec::new();
            if let Some(v) = node_attr_any(
                g,
                id,
                &["methods", "functions", "operations", "tala-methods"],
            ) {
                method_rows.extend(rows_from_attr_text(v));
            }
            if let Some(v) = node_attr_any(g, id, &["compartments", "sections"]) {
                if field_rows.is_empty() && method_rows.is_empty() {
                    for part in split_row_text(v) {
                        field_rows.push(vec![part]);
                    }
                }
            }
            compartments =
                1usize + usize::from(!field_rows.is_empty()) + usize::from(!method_rows.is_empty());
            let field_count = field_rows.len();
            let method_count = method_rows.len();
            if field_count > 0 || method_count > 0 {
                class_sections.push(1);
                if field_count > 0 && method_count > 0 {
                    class_sections.push(1 + field_count);
                }
            }
            grid = field_rows;
            grid.extend(method_rows);
        } else {
            compartments = node_attr_any(g, id, &["compartments", "sections"])
                .and_then(|raw| parse_numbers(raw).into_iter().max_by(|a, b| a.total_cmp(b)))
                .map(|v| (v as usize).max(1))
                .unwrap_or(1);
            if compartments > 1 && !grid.is_empty() {
                class_sections.push(1);
                let body = grid.len();
                if compartments > 2 && body > compartments - 1 {
                    let per = body / (compartments - 1);
                    for k in 1..(compartments - 1) {
                        class_sections.push(1 + per * k);
                    }
                }
            }
        }
        if header_row.is_empty() {
            header_row.push(String::new());
        }
        header_row.truncate(1);
    } else {
        header_row = if !headers.is_empty() {
            headers
        } else if !columns.is_empty() {
            columns.clone()
        } else {
            Vec::new()
        };
    }

    let max_body = grid.iter().map(Vec::len).max().unwrap_or(0);
    let ncols = header_row.len().max(columns.len()).max(max_body).max(1);
    header_row.resize(ncols, String::new());
    for row in &mut grid {
        row.resize(ncols, String::new());
    }

    let total_rows = 1 + grid.len();
    let mut cell_texts: Vec<Vec<String>> = Vec::with_capacity(total_rows);
    cell_texts.push(header_row.clone());
    cell_texts.extend(grid.iter().cloned());

    let measure_width = |text: &str, header: bool| -> f64 {
        let chars = text.chars().count() as f64;
        let factor = if header { 0.62 } else { 0.58 };
        (chars * fontsize * factor).max(if text.is_empty() { 0.0 } else { 4.0 })
    };
    let text_height = fontsize * 1.25;

    let mut col_widths: Vec<f64> = vec![0.0; ncols];
    for c in 0..ncols {
        let mut w = measure_width(&header_row[c], true);
        for row in &grid {
            w = w.max(measure_width(&row[c], false));
        }
        col_widths[c] = (w + 2.0 * pad_x).max(24.0);
    }
    let explicit_cols = node_attr_any(
        g,
        id,
        &[
            "column-widths",
            "col-widths",
            "column-width",
            "col-width",
            "widths",
        ],
    )
    .map(parse_float_list)
    .unwrap_or_default();
    if explicit_cols.len() == 1 {
        let v = explicit_cols[0].max(1.0);
        col_widths.fill(v);
    } else if explicit_cols.len() > 1 {
        for (c, w) in col_widths.iter_mut().enumerate() {
            if let Some(&v) = explicit_cols.get(c) {
                *w = v.max(1.0);
            }
        }
    }

    let header_h =
        if let Some(v) = node_attr_any(g, id, &["header-height"]).and_then(parse_f64_attr) {
            v.max(1.0)
        } else {
            (text_height + 2.0 * pad_y).max(24.0)
        };
    let explicit_rows = node_attr_any(g, id, &["row-heights", "row-height", "heights"])
        .map(parse_float_list)
        .unwrap_or_default();
    let mut row_heights: Vec<f64> = Vec::with_capacity(total_rows);
    let measured_row_h = (text_height + 2.0 * pad_y).max(22.0);
    let body_count = grid.len();
    let header_explicit = if explicit_rows.len() == total_rows && total_rows > 1 {
        Some(explicit_rows[0])
    } else {
        None
    };
    let body_heights_start = if header_explicit.is_some() { 1 } else { 0 };
    let mut body_hs = vec![measured_row_h; body_count];
    if explicit_rows.len() == 1 && body_count > 0 && header_explicit.is_none() {
        let v = explicit_rows[0].max(1.0);
        body_hs.fill(v);
    } else if !explicit_rows.is_empty() {
        for (r, h) in body_hs.iter_mut().enumerate() {
            if let Some(&v) = explicit_rows.get(r + body_heights_start) {
                *h = v.max(1.0);
            } else if let Some(&v) = explicit_rows.get(r) {
                *h = v.max(1.0);
            }
        }
    }
    row_heights.push(header_explicit.unwrap_or(header_h).max(1.0));
    row_heights.extend(body_hs);

    let width: f64 = col_widths.iter().sum::<f64>().max(1.0);
    let height: f64 = row_heights.iter().sum::<f64>().max(1.0);
    let mut col_frac = Vec::with_capacity(ncols);
    let mut acc = 0.0;
    for &w in &col_widths {
        col_frac.push((acc / width, w / width));
        acc += w;
    }
    let mut row_frac = Vec::with_capacity(total_rows);
    let mut acc = 0.0;
    for &h in &row_heights {
        row_frac.push((acc / height, h / height));
        acc += h;
    }
    let mut cells = Vec::with_capacity(total_rows * ncols);
    for (r, (ry, rh)) in row_frac.iter().enumerate() {
        for (c, (cx, cw)) in col_frac.iter().enumerate() {
            cells.push(TableCell {
                row: r,
                col: c,
                fx: *cx,
                fy: *ry,
                fw: *cw,
                fh: *rh,
            });
        }
    }
    let separator_x = col_frac.iter().skip(1).map(|(x, _)| *x).collect::<Vec<_>>();
    let separator_y = row_frac.iter().skip(1).map(|(y, _)| *y).collect::<Vec<_>>();
    let compartment_boundaries: Vec<f64> = class_sections
        .iter()
        .filter(|&&rows_before| rows_before > 0 && rows_before < total_rows)
        .filter_map(|&rows_before| separator_y.get(rows_before - 1).copied())
        .collect();

    let col_names = if !columns.is_empty() {
        let mut names = columns;
        names.resize(ncols, String::new());
        names
    } else {
        header_row
    };
    column_types.resize(ncols, String::new());
    let compartments = compartments.max(1);
    // Compartment row ranges use half-open [start, end) rows over the cell
    // grid (row 0 is the header). Class ranges follow class_sections when
    // present; tables expose the header followed by the body.
    let mut compartment_rows: Vec<(usize, usize)> = Vec::new();
    if kind == TableKind::Class && compartments > 1 {
        let mut starts: Vec<usize> = vec![0];
        starts.extend(class_sections.iter().copied());
        starts.sort_unstable();
        starts.dedup();
        for i in 0..starts.len() {
            let end = starts.get(i + 1).copied().unwrap_or(total_rows);
            if starts[i] < end {
                compartment_rows.push((starts[i], end));
            }
        }
    } else {
        compartment_rows.push((0, 1));
        if total_rows > 1 {
            compartment_rows.push((1, total_rows));
        }
    }
    while compartment_rows.len() < compartments {
        let start = compartment_rows.last().map(|&(_, e)| e).unwrap_or(0);
        compartment_rows.push((start, total_rows));
    }
    compartment_rows.truncate(compartments);
    let mut compartment_fills = vec![String::new(); compartments];
    if let Some(fill) = &header_fill {
        compartment_fills[0] = fill.clone();
    }
    if let Some(list) = &compartment_fill_attr {
        for (i, fill) in list.iter().enumerate() {
            if i < compartment_fills.len() {
                compartment_fills[i] = fill.clone();
            }
        }
    }
    if kind == TableKind::Class {
        let field_idx = if compartments >= 3 { 1 } else { 1 };
        if let Some(fill) = &fields_fill {
            if field_idx < compartment_fills.len() {
                compartment_fills[field_idx] = fill.clone();
            }
        }
        if let Some(fill) = &methods_fill {
            let method_idx = field_idx + 1;
            if method_idx < compartment_fills.len() {
                compartment_fills[method_idx] = fill.clone();
            }
        }
    } else if compartments > 1 {
        if let Some(fill) = &body_fill {
            compartment_fills[1] = fill.clone();
        }
    }
    Some(TableModel {
        kind,
        cols: ncols,
        rows: total_rows,
        col_names,
        column_types,
        primary_key,
        foreign_keys,
        header_fill,
        compartment_fills,
        compartment_rows,
        cell_texts,
        cells,
        separator_x,
        separator_y,
        compartment_boundaries,
        compartments,
        width,
        height,
    })
}

fn split_port_compass(raw: &str) -> (String, Option<Side>) {
    let mut parts: Vec<&str> = raw.trim().split(':').collect();
    let mut side = None;
    let mut remove_last = false;
    if parts.len() > 1 {
        let last = parts
            .last()
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        match last.as_str() {
            "n" | "top" | "t" | "north" => {
                side = Some(Side::Top);
                remove_last = true;
            }
            "s" | "bottom" | "b" | "south" => {
                side = Some(Side::Bottom);
                remove_last = true;
            }
            "e" | "right" | "r" | "east" => {
                side = Some(Side::Right);
                remove_last = true;
            }
            "w" | "left" | "l" | "west" => {
                side = Some(Side::Left);
                remove_last = true;
            }
            "c" | "center" | "_" | "ne" | "nw" | "se" | "sw" => {
                remove_last = true;
            }
            _ => {}
        }
    }
    if remove_last {
        parts.pop();
    }
    (parts.join(":").trim().to_string(), side)
}

fn find_column_index(model: &TableModel, key: &str) -> Option<usize> {
    let lower = key.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if let Ok(ix) = lower.parse::<usize>() {
        if ix < model.cols {
            return Some(ix);
        }
    }
    for (c, name) in model.col_names.iter().enumerate() {
        if name.trim().to_ascii_lowercase() == lower {
            return Some(c);
        }
    }
    for (c, name) in model.cell_texts[0].iter().enumerate() {
        if name.trim().to_ascii_lowercase() == lower {
            return Some(c);
        }
    }
    None
}

fn find_cell_text(model: &TableModel, key: &str) -> Option<(usize, usize)> {
    let lower = key.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    for (r, row) in model.cell_texts.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            if text.trim().to_ascii_lowercase() == lower {
                return Some((r, c));
            }
        }
    }
    None
}

fn find_cell_text_prefix(model: &TableModel, key: &str) -> Option<(usize, usize)> {
    let lower = key.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    for (r, row) in model.cell_texts.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            let text_l = text.trim().to_ascii_lowercase();
            if text_l == lower
                || text_l.starts_with(&format!("{lower}:"))
                || text_l.starts_with(&format!("{lower}("))
                || text_l.starts_with(&format!("{lower} "))
            {
                return Some((r, c));
            }
        }
    }
    None
}

fn find_row_index(model: &TableModel, key: &str) -> Option<usize> {
    let lower = key.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if let Ok(ix) = lower.parse::<usize>() {
        if ix < model.rows {
            return Some(ix);
        }
    }
    for (r, row) in model.cell_texts.iter().enumerate() {
        for text in row {
            if text.trim().to_ascii_lowercase() == lower {
                return Some(r);
            }
        }
    }
    None
}

fn table_cell_anchor(
    model: &TableModel,
    row: usize,
    col: usize,
    side: Option<Side>,
) -> Option<TableAnchor> {
    let cell = model.cells.iter().find(|c| c.row == row && c.col == col)?;
    Some(TableAnchor {
        fx: cell.fx,
        fy: cell.fy,
        fw: cell.fw,
        fh: cell.fh,
        side,
    })
}

fn column_anchor(model: &TableModel, col: usize, side: Option<Side>) -> Option<TableAnchor> {
    let cell = model.cells.iter().find(|c| c.row == 0 && c.col == col)?;
    Some(TableAnchor {
        fx: cell.fx,
        fy: 0.0,
        fw: cell.fw,
        fh: 1.0,
        side,
    })
}

fn resolve_table_port(model: &TableModel, raw: &str) -> Option<TableAnchor> {
    let (name, side) = split_port_compass(raw);
    let key = name.trim();
    if key.is_empty() {
        return None;
    }
    let lower = key.to_ascii_lowercase();
    for prefix in [
        "column:",
        "col:",
        "field:",
        "method:",
        "member:",
        "attribute:",
    ] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            if let Some(col) = find_column_index(model, rest) {
                return column_anchor(model, col, side);
            }
            if let Some((r, c)) =
                find_cell_text(model, rest).or_else(|| find_cell_text_prefix(model, rest))
            {
                return table_cell_anchor(model, r, c, side);
            }
            if let Ok(ix) = rest.parse::<usize>() {
                if let Some(anchor) = column_anchor(model, ix, side) {
                    return Some(anchor);
                }
            }
            return None;
        }
    }
    if let Some(rest) = lower
        .strip_prefix("cell:")
        .or_else(|| lower.strip_prefix("cell-"))
    {
        let parts: Vec<&str> = rest.split([',', '/', '.']).collect();
        if parts.len() == 2 {
            let row = find_row_index(model, parts[0])?;
            let col = find_column_index(model, parts[1])?;
            return table_cell_anchor(model, row, col, side);
        }
    }
    if let Some(rest) = lower.strip_prefix("row:") {
        let row = find_row_index(model, rest)?;
        return table_cell_anchor(model, row, 0, side);
    }
    if let Some(col) = find_column_index(model, &lower) {
        return column_anchor(model, col, side);
    }
    if let Some((r, c)) = find_cell_text(model, &lower) {
        return table_cell_anchor(model, r, c, side);
    }
    if let Ok(ix) = lower.parse::<usize>() {
        if let Some(anchor) = column_anchor(model, ix, side) {
            return Some(anchor);
        }
    }
    None
}

fn format_num(v: f64) -> String {
    if v == 0.0 {
        "0".to_string()
    } else if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        format!("{v:.4}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

const ICON_PADDING: f64 = 5.0;
const ICON_DEFAULT_SIZE: f64 = 32.0;
const ICON_DEFAULT_IMAGE_SIZE: f64 = 64.0;
const PORT_BANK_SPACING: f64 = SIDE_EDGE_SPACING;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TalaShapeKind {
    Rect,
    Ellipse,
    Circle,
    Diamond,
    Hexagon,
    Record,
    Table,
    SqlTable,
    Class,
    Person,
    Image,
}

impl TalaShapeKind {
    fn canonical(self) -> &'static str {
        match self {
            TalaShapeKind::Rect => "rect",
            TalaShapeKind::Ellipse => "ellipse",
            TalaShapeKind::Circle => "circle",
            TalaShapeKind::Diamond => "diamond",
            TalaShapeKind::Hexagon => "hexagon",
            TalaShapeKind::Record => "record",
            TalaShapeKind::Table => "table",
            TalaShapeKind::SqlTable => "sql_table",
            TalaShapeKind::Class => "class",
            TalaShapeKind::Person => "person",
            TalaShapeKind::Image => "image",
        }
    }
    fn is_rect_boundary(self) -> bool {
        matches!(
            self,
            TalaShapeKind::Rect
                | TalaShapeKind::Record
                | TalaShapeKind::Table
                | TalaShapeKind::SqlTable
                | TalaShapeKind::Class
                | TalaShapeKind::Image
        )
    }
    fn is_ellipse(self) -> bool {
        matches!(self, TalaShapeKind::Ellipse | TalaShapeKind::Circle)
    }
    fn is_table_like(self) -> bool {
        matches!(
            self,
            TalaShapeKind::Table | TalaShapeKind::SqlTable | TalaShapeKind::Class
        )
    }
}

#[derive(Clone, Debug)]
struct ShapeSpec {
    kind: TalaShapeKind,
    row_y_fracs: Vec<f64>,
}

impl ShapeSpec {
    fn rect() -> Self {
        ShapeSpec {
            kind: TalaShapeKind::Rect,
            row_y_fracs: Vec::new(),
        }
    }
}

fn map_shape_name(raw: &str) -> TalaShapeKind {
    let norm = raw.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    match norm.as_str() {
        "table" | "table_node" | "table_node_shape" => TalaShapeKind::Table,
        "sql_table" | "sqltable" | "sql" | "sql_table_shape" => TalaShapeKind::SqlTable,
        "class" | "class_box" | "classbox" | "uml_class" | "class_shape" => TalaShapeKind::Class,
        "ellipse" | "oval" | "egg" => TalaShapeKind::Ellipse,
        "circle" | "doublecircle" | "mcircle" => TalaShapeKind::Circle,
        "diamond" | "mdiamond" => TalaShapeKind::Diamond,
        "hexagon" => TalaShapeKind::Hexagon,
        "record" | "mrecord" => TalaShapeKind::Record,
        "actor" | "person" | "c4person" | "c4_person" | "user" | "player" => TalaShapeKind::Person,
        "image" | "icon" | "picture" | "img" => TalaShapeKind::Image,
        _ => TalaShapeKind::Rect,
    }
}

fn tala_shape_kind(g: &Graph, id: usize, table: Option<&TableModel>) -> TalaShapeKind {
    if let Some(model) = table {
        return match model.kind {
            TableKind::Table => TalaShapeKind::Table,
            TableKind::SqlTable => TalaShapeKind::SqlTable,
            TableKind::Class => TalaShapeKind::Class,
        };
    }
    if let Some(raw) = node_attr_any(g, id, &["tala-shape", "tala_table_shape"]) {
        if let Some(kind) = node_kind_value(raw) {
            return match kind {
                TableKind::Table => TalaShapeKind::Table,
                TableKind::SqlTable => TalaShapeKind::SqlTable,
                TableKind::Class => TalaShapeKind::Class,
            };
        }
        return map_shape_name(raw);
    }
    if let Some(raw) = node_attr_any(g, id, &["shape"]) {
        return map_shape_name(raw);
    }
    TalaShapeKind::Rect
}

fn shape_spec_for_node(g: &Graph, id: usize, table: Option<&TableModel>) -> ShapeSpec {
    let kind = tala_shape_kind(g, id, table);
    let mut row_y_fracs = Vec::new();
    if kind.is_table_like() {
        if let Some(model) = table {
            if model.rows > 1 {
                for r in 1..model.rows {
                    if let Some(cell) = model.cells.iter().find(|c| c.row == r && c.col == 0) {
                        row_y_fracs.push(cell.fy + cell.fh * 0.5);
                    }
                }
            }
        }
        if row_y_fracs.is_empty() {
            row_y_fracs.push(0.5);
        }
    }
    ShapeSpec { kind, row_y_fracs }
}

fn shape_snap_rel(spec: &ShapeSpec, side: Side) -> Vec<(f64, f64)> {
    let three_top = || vec![(0.25, 0.0), (0.5, 0.0), (0.75, 0.0)];
    let three_left = || vec![(0.0, 0.25), (0.0, 0.5), (0.0, 0.75)];
    let three_bottom = || vec![(0.25, 1.0), (0.5, 1.0), (0.75, 1.0)];
    let three_right = || vec![(1.0, 0.25), (1.0, 0.5), (1.0, 0.75)];
    match spec.kind {
        TalaShapeKind::Rect | TalaShapeKind::Record | TalaShapeKind::Image => match side {
            Side::Top => three_top(),
            Side::Left => three_left(),
            Side::Bottom => three_bottom(),
            Side::Right => three_right(),
        },
        TalaShapeKind::Ellipse | TalaShapeKind::Circle => match side {
            Side::Top => vec![(0.25, 0.066), (0.5, 0.0), (0.75, 0.066)],
            Side::Left => vec![(0.066, 0.25), (0.0, 0.5), (0.066, 0.75)],
            Side::Bottom => vec![(0.25, 0.934), (0.5, 1.0), (0.75, 0.934)],
            Side::Right => vec![(0.934, 0.25), (1.0, 0.5), (0.934, 0.75)],
        },
        TalaShapeKind::Diamond => match side {
            Side::Top => vec![(0.5, 0.0)],
            Side::Left => vec![(0.0, 0.5)],
            Side::Bottom => vec![(0.5, 1.0)],
            Side::Right => vec![(1.0, 0.5)],
        },
        TalaShapeKind::Hexagon => match side {
            Side::Top => vec![(0.25, 0.0), (0.5, 0.0), (0.75, 0.0)],
            Side::Left => vec![(0.125, 0.25), (0.0, 0.5), (0.125, 0.75)],
            Side::Bottom => vec![(0.25, 1.0), (0.5, 1.0), (0.75, 1.0)],
            Side::Right => vec![(0.875, 0.25), (1.0, 0.5), (0.875, 0.75)],
        },
        TalaShapeKind::Person => match side {
            Side::Top => vec![(0.21, 0.122), (0.5, 0.0), (0.79, 0.122)],
            Side::Left => vec![(0.135, 0.35), (0.08, 0.75)],
            Side::Bottom => vec![(0.25, 0.985), (0.5, 1.0), (0.75, 0.985)],
            Side::Right => vec![(0.865, 0.35), (0.92, 0.75)],
        },
        TalaShapeKind::Table | TalaShapeKind::SqlTable | TalaShapeKind::Class => match side {
            Side::Top => three_top(),
            Side::Bottom => three_bottom(),
            Side::Left => spec.row_y_fracs.iter().map(|&y| (0.0, y)).collect(),
            Side::Right => spec.row_y_fracs.iter().map(|&y| (1.0, y)).collect(),
        },
    }
}

fn shape_center_index(kind: TalaShapeKind, side: Side, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    match (kind, side) {
        (TalaShapeKind::Person, Side::Left | Side::Right) => 0,
        _ => len / 2,
    }
}

const PERSON_POLY: &[(f64, f64)] = &[
    (0.5, 0.0),
    (0.79, 0.122),
    (0.865, 0.35),
    (0.92, 0.75),
    (0.75, 0.985),
    (0.5, 1.0),
    (0.25, 0.985),
    (0.08, 0.75),
    (0.135, 0.35),
    (0.21, 0.122),
];

fn shape_polygon(kind: TalaShapeKind) -> Option<&'static [(f64, f64)]> {
    const DIAMOND: &[(f64, f64)] = &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)];
    const HEXAGON: &[(f64, f64)] = &[
        (0.25, 0.0),
        (0.75, 0.0),
        (1.0, 0.5),
        (0.75, 1.0),
        (0.25, 1.0),
        (0.0, 0.5),
    ];
    match kind {
        TalaShapeKind::Diamond => Some(DIAMOND),
        TalaShapeKind::Hexagon => Some(HEXAGON),
        TalaShapeKind::Person => Some(PERSON_POLY),
        _ => None,
    }
}

fn polygon_y_at_x(poly: &[(f64, f64)], mut x: f64, want_max: bool) -> Option<f64> {
    let min_x = poly.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let max_x = poly.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    x = x.clamp(min_x, max_x);
    let mut hits: Vec<f64> = Vec::new();
    for i in 0..poly.len() {
        let (x0, y0) = poly[i];
        let (x1, y1) = poly[(i + 1) % poly.len()];
        if (x0 - x).abs() <= 1e-9 && (x1 - x).abs() <= 1e-9 {
            hits.push(y0);
            hits.push(y1);
        } else if (x0 - x) * (x1 - x) <= 0.0 && (x0 - x1).abs() > 1e-12 {
            let u = (x - x0) / (x1 - x0);
            if (-1e-9..=1.0 + 1e-9).contains(&u) {
                hits.push(y0 + u * (y1 - y0));
            }
        } else if (x0 - x).abs() <= 1e-9 {
            hits.push(y0);
        } else if (x1 - x).abs() <= 1e-9 {
            hits.push(y1);
        }
    }
    if want_max {
        hits.into_iter().max_by(|a, b| a.total_cmp(b))
    } else {
        hits.into_iter().min_by(|a, b| a.total_cmp(b))
    }
}

fn polygon_x_at_y(poly: &[(f64, f64)], mut y: f64, want_max: bool) -> Option<f64> {
    let min_y = poly.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let max_y = poly.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    y = y.clamp(min_y, max_y);
    let mut hits: Vec<f64> = Vec::new();
    for i in 0..poly.len() {
        let (x0, y0) = poly[i];
        let (x1, y1) = poly[(i + 1) % poly.len()];
        if (y0 - y).abs() <= 1e-9 && (y1 - y).abs() <= 1e-9 {
            hits.push(x0);
            hits.push(x1);
        } else if (y0 - y) * (y1 - y) <= 0.0 && (y0 - y1).abs() > 1e-12 {
            let u = (y - y0) / (y1 - y0);
            if (-1e-9..=1.0 + 1e-9).contains(&u) {
                hits.push(x0 + u * (x1 - x0));
            }
        } else if (y0 - y).abs() <= 1e-9 {
            hits.push(x0);
        } else if (y1 - y).abs() <= 1e-9 {
            hits.push(x1);
        }
    }
    if want_max {
        hits.into_iter().max_by(|a, b| a.total_cmp(b))
    } else {
        hits.into_iter().min_by(|a, b| a.total_cmp(b))
    }
}

fn shape_side_boundary_t(box_: &Rect, kind: TalaShapeKind, side: Side, t: f64) -> Pt {
    let t = t.clamp(0.0, 1.0);
    if kind.is_rect_boundary() {
        return side.point_at(box_, side.along_start(box_) + t * side.along_len(box_));
    }
    match kind {
        k if k.is_ellipse() => {
            let cx = box_.cx();
            let cy = box_.cy();
            let rx = box_.w / 2.0;
            let ry = box_.h / 2.0;
            match side {
                Side::Top | Side::Bottom => {
                    let x = box_.x + t * box_.w;
                    let dx = if rx > 0.0 { (x - cx) / rx } else { 0.0 }.clamp(-1.0, 1.0);
                    let dy = (1.0 - dx * dx).max(0.0).sqrt();
                    let y = if matches!(side, Side::Top) {
                        cy - ry * dy
                    } else {
                        cy + ry * dy
                    };
                    (x, y)
                }
                Side::Left | Side::Right => {
                    let y = box_.y + t * box_.h;
                    let dy = if ry > 0.0 { (y - cy) / ry } else { 0.0 }.clamp(-1.0, 1.0);
                    let dx = (1.0 - dy * dy).max(0.0).sqrt();
                    let x = if matches!(side, Side::Left) {
                        cx - rx * dx
                    } else {
                        cx + rx * dx
                    };
                    (x, y)
                }
            }
        }
        _ => {
            if let Some(poly) = shape_polygon(kind) {
                match side {
                    Side::Top | Side::Bottom => {
                        if let Some(y) = polygon_y_at_x(poly, t, matches!(side, Side::Bottom)) {
                            return (box_.x + t * box_.w, box_.y + y * box_.h);
                        }
                    }
                    Side::Left | Side::Right => {
                        if let Some(x) = polygon_x_at_y(poly, t, matches!(side, Side::Right)) {
                            return (box_.x + x * box_.w, box_.y + t * box_.h);
                        }
                    }
                }
            }
            side.point_at(box_, side.along_start(box_) + t * side.along_len(box_))
        }
    }
}

fn shape_side_boundary_coord(box_: &Rect, kind: TalaShapeKind, side: Side, coord: f64) -> Pt {
    if kind.is_rect_boundary() {
        return match side {
            Side::Top => (coord.clamp(box_.x, box_.right()), box_.y),
            Side::Bottom => (coord.clamp(box_.x, box_.right()), box_.bottom()),
            Side::Left => (box_.x, coord.clamp(box_.y, box_.bottom())),
            Side::Right => (box_.right(), coord.clamp(box_.y, box_.bottom())),
        };
    }
    if kind.is_ellipse() {
        let cx = box_.cx();
        let cy = box_.cy();
        let rx = box_.w / 2.0;
        let ry = box_.h / 2.0;
        return match side {
            Side::Top | Side::Bottom => {
                let x = coord.clamp(box_.x, box_.right());
                let dx = if rx > 0.0 { (x - cx) / rx } else { 0.0 }.clamp(-1.0, 1.0);
                let dy = (1.0 - dx * dx).max(0.0).sqrt();
                let y = if matches!(side, Side::Top) {
                    cy - ry * dy
                } else {
                    cy + ry * dy
                };
                (x, y)
            }
            Side::Left | Side::Right => {
                let y = coord.clamp(box_.y, box_.bottom());
                let dy = if ry > 0.0 { (y - cy) / ry } else { 0.0 }.clamp(-1.0, 1.0);
                let dx = (1.0 - dy * dy).max(0.0).sqrt();
                let x = if matches!(side, Side::Left) {
                    cx - rx * dx
                } else {
                    cx + rx * dx
                };
                (x, y)
            }
        };
    }
    if let Some(poly) = shape_polygon(kind) {
        return match side {
            Side::Top | Side::Bottom => {
                let x_frac = if box_.w > EPS {
                    ((coord - box_.x) / box_.w).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let y_frac =
                    polygon_y_at_x(poly, x_frac, matches!(side, Side::Bottom)).unwrap_or(0.5);
                (box_.x + x_frac * box_.w, box_.y + y_frac * box_.h)
            }
            Side::Left | Side::Right => {
                let y_frac = if box_.h > EPS {
                    ((coord - box_.y) / box_.h).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let x_frac =
                    polygon_x_at_y(poly, y_frac, matches!(side, Side::Right)).unwrap_or(0.5);
                (box_.x + x_frac * box_.w, box_.y + y_frac * box_.h)
            }
        };
    }
    match side {
        Side::Top => (coord.clamp(box_.x, box_.right()), box_.y),
        Side::Bottom => (coord.clamp(box_.x, box_.right()), box_.bottom()),
        Side::Left => (box_.x, coord.clamp(box_.y, box_.bottom())),
        Side::Right => (box_.right(), coord.clamp(box_.y, box_.bottom())),
    }
}

fn port_offset_point(
    shape: Option<&ShapeSpec>,
    box_: &Rect,
    port: Pt,
    side: Side,
    clearance: f64,
) -> Pt {
    if shape.is_none_or(|s| s.kind.is_rect_boundary()) {
        let n = side.normal();
        return (port.0 + n.0 * clearance, port.1 + n.1 * clearance);
    }
    match side {
        Side::Top => (port.0, box_.y - clearance),
        Side::Bottom => (port.0, box_.bottom() + clearance),
        Side::Left => (box_.x - clearance, port.1),
        Side::Right => (box_.right() + clearance, port.1),
    }
}

fn shape_snap_points_abs(spec: &ShapeSpec, box_: &Rect, side: Side) -> Vec<Pt> {
    shape_snap_rel(spec, side)
        .into_iter()
        .map(|(fx, fy)| (box_.x + fx * box_.w, box_.y + fy * box_.h))
        .collect()
}

fn shape_side_center_point(spec: &ShapeSpec, box_: &Rect, side: Side) -> Pt {
    if spec.kind == TalaShapeKind::Rect {
        side.point(box_)
    } else {
        shape_side_ports(spec, box_, side, 1)
            .into_iter()
            .next()
            .unwrap_or_else(|| side.point(box_))
    }
}

fn shape_side_ports(spec: &ShapeSpec, box_: &Rect, side: Side, count: usize) -> Vec<Pt> {
    if count == 0 {
        return Vec::new();
    }
    if spec.kind == TalaShapeKind::Rect {
        let offsets = port_offsets(side.along_len(box_), count);
        let base = side.along_start(box_);
        return offsets
            .into_iter()
            .map(|off| side.point_at(box_, base + off))
            .collect();
    }
    let snaps = shape_snap_points_abs(spec, box_, side);
    let len = snaps.len();
    if count <= len {
        if count == 1 {
            return vec![snaps[shape_center_index(spec.kind, side, len)]];
        }
        if count == 2 && len >= 2 {
            if len == 2 {
                return snaps;
            }
            return vec![snaps[0], snaps[len - 1]];
        }
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let idx = if count <= 1 {
                0
            } else {
                (i * (len - 1)) / (count - 1)
            };
            out.push(snaps[idx.min(len - 1)]);
        }
        return out;
    }
    let extent = side.along_len(box_);
    let offsets = port_offsets(extent, count);
    offsets
        .into_iter()
        .map(|off| {
            let t = if extent > EPS { off / extent } else { 0.5 };
            shape_side_boundary_t(box_, spec.kind, side, t)
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct IconSpec {
    w: f64,
    h: f64,
    outside: bool,
    v: i8,
    hpos: i8,
    body: bool,
}

fn parse_icon_pos(raw: &str) -> (bool, i8, i8) {
    let norm = raw.trim().to_ascii_lowercase().replace(['_', ' '], "-");
    let mut outside = norm.starts_with("outside") || norm.starts_with("out-");
    let cleaned = norm
        .trim_start_matches("outside-")
        .trim_start_matches("outside")
        .trim_start_matches("inside-")
        .trim_start_matches("inside")
        .trim_start_matches("out-")
        .trim_start_matches("in-");
    let mut v = 0i8;
    let mut h = 0i8;
    match cleaned {
        "tl" => {
            v = -1;
            h = -1;
        }
        "tc" => v = -1,
        "tr" => {
            v = -1;
            h = 1;
        }
        "ml" => h = -1,
        "mc" | "c" | "" => {}
        "mr" => h = 1,
        "bl" => {
            v = 1;
            h = -1;
        }
        "bc" => v = 1,
        "br" => {
            v = 1;
            h = 1;
        }
        _ => {
            for token in cleaned.split('-') {
                match token {
                    "top" | "t" | "n" | "north" | "upper" => v = -1,
                    "bottom" | "b" | "s" | "south" | "lower" => v = 1,
                    "middle" | "m" | "middle-center" => {}
                    "left" | "l" | "w" | "west" => h = -1,
                    "right" | "r" | "e" | "east" => h = 1,
                    "center" | "centre" => {}
                    _ => {}
                }
            }
        }
    }
    if norm.starts_with("outside") {
        outside = true;
    }
    (outside, v, h)
}

fn icon_pos_label(v: i8, h: i8, outside: bool) -> String {
    let vert = match v {
        -1 => "top",
        1 => "bottom",
        _ => "middle",
    };
    let horiz = match h {
        -1 => "left",
        1 => "right",
        _ => "center",
    };
    let prefix = if outside { "outside" } else { "inside" };
    if v == 0 {
        if h == 0 {
            format!("{prefix}-center")
        } else {
            format!("{prefix}-{horiz}")
        }
    } else if h == 0 {
        format!("{prefix}-{vert}-center")
    } else {
        format!("{prefix}-{vert}-{horiz}")
    }
}

fn parse_icon_spec(g: &Graph, id: usize, kind: TalaShapeKind) -> Option<IconSpec> {
    let image_attr =
        node_attr_any(g, id, &["image", "tala-image"]).filter(|s| !s.trim().is_empty());
    let icon_attr = node_attr_any(g, id, &["icon", "tala-icon"]).filter(|s| !s.trim().is_empty());
    let has_icon = image_attr.is_some() || icon_attr.is_some();
    if !has_icon && kind != TalaShapeKind::Image {
        return None;
    }
    if kind == TalaShapeKind::Image && !has_icon {
        return None;
    }
    let size_attr = node_attr_any(
        g,
        id,
        &[
            "icon-size",
            "image-size",
            "tala-icon-size",
            "tala-image-size",
        ],
    )
    .and_then(parse_f64_attr);
    let mut w_attr = node_attr_any(
        g,
        id,
        &[
            "icon-width",
            "image-width",
            "tala-icon-width",
            "tala-image-width",
        ],
    )
    .and_then(parse_f64_attr);
    let mut h_attr = node_attr_any(
        g,
        id,
        &[
            "icon-height",
            "image-height",
            "tala-icon-height",
            "tala-image-height",
        ],
    )
    .and_then(parse_f64_attr);
    if let Some(s) = size_attr {
        if w_attr.is_none() {
            w_attr = Some(s);
        }
        if h_attr.is_none() {
            h_attr = Some(s);
        }
    }
    let default_dims = if kind == TalaShapeKind::Image {
        let w = node_attr_any(g, id, &["width"])
            .and_then(parse_f64_attr)
            .map(|v| v * POINTS_PER_INCH)
            .unwrap_or(ICON_DEFAULT_IMAGE_SIZE);
        let h = node_attr_any(g, id, &["height"])
            .and_then(parse_f64_attr)
            .map(|v| v * POINTS_PER_INCH)
            .unwrap_or(ICON_DEFAULT_IMAGE_SIZE);
        (w, h)
    } else {
        (ICON_DEFAULT_SIZE, ICON_DEFAULT_SIZE)
    };
    let w = match (w_attr, h_attr) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w),
        (None, Some(h)) => (h, h),
        (None, None) => default_dims,
    };
    if !w.0.is_finite() || !w.1.is_finite() || w.0 <= 0.0 || w.1 <= 0.0 {
        return None;
    }
    let pos_raw = node_attr_any(
        g,
        id,
        &[
            "icon-position",
            "icon-pos",
            "image-position",
            "image-pos",
            "imagepos",
            "iconpos",
            "tala-icon-position",
        ],
    );
    let (outside, v, h) = match pos_raw {
        Some(raw) if !raw.trim().is_empty() => parse_icon_pos(raw),
        _ => {
            if kind == TalaShapeKind::Image {
                (false, 0, 0)
            } else {
                (false, -1, 0)
            }
        }
    };
    Some(IconSpec {
        w: w.0.max(1.0),
        h: w.1.max(1.0),
        outside,
        v,
        hpos: h,
        body: kind == TalaShapeKind::Image,
    })
}

fn parse_port_counts(g: &Graph, id: usize) -> Option<[usize; 4]> {
    fn add_count(counts: &mut [usize; 4], found: &mut bool, side: Side, n: usize) {
        if n > 0 {
            counts[side_key(side) as usize] = counts[side_key(side) as usize].max(n);
            *found = true;
        }
    }
    let mut counts = [0usize; 4];
    let mut found = false;
    let side_from_token = |tok: &str| -> Option<Side> {
        match tok.trim().to_ascii_lowercase().as_str() {
            "top" | "t" | "n" | "north" | "up" => Some(Side::Top),
            "bottom" | "b" | "s" | "south" | "down" => Some(Side::Bottom),
            "left" | "l" | "w" | "west" => Some(Side::Left),
            "right" | "r" | "e" | "east" => Some(Side::Right),
            _ => None,
        }
    };
    if let Some(raw) = node_attr_any(g, id, &["ports", "tala-ports", "node-ports", "port-list"]) {
        for item in raw.split([' ', '\t', ';', '\n', '\r', '|']) {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            if let Some((name, value)) = item.split_once('=') {
                if let Some(side) = side_from_token(name) {
                    if let Some(n) = parse_f64_attr(value) {
                        add_count(&mut counts, &mut found, side, n.max(0.0) as usize);
                    }
                }
                continue;
            }
            for field in item.split(':') {
                if let Some(side) = side_from_token(field) {
                    counts[side_key(side) as usize] += 1;
                    found = true;
                }
            }
        }
    }
    if let Some(raw) = node_attr_any(
        g,
        id,
        &[
            "port-banks",
            "tala-port-banks",
            "port-bank",
            "tala-port-bank",
        ],
    ) {
        for item in raw.split([',', ';', ' ', '\t', '|']) {
            if let Some((name, value)) = item.trim().split_once('=') {
                if let Some(side) = side_from_token(name) {
                    if let Some(n) = parse_f64_attr(value) {
                        add_count(&mut counts, &mut found, side, n.max(0.0) as usize);
                    }
                }
            }
        }
    }
    for (side, names) in [
        (
            Side::Top,
            [
                "ports-top",
                "port-count-top",
                "tala-ports-top",
                "port-top",
                "ports_top",
            ],
        ),
        (
            Side::Bottom,
            [
                "ports-bottom",
                "port-count-bottom",
                "tala-ports-bottom",
                "port-bottom",
                "ports_bottom",
            ],
        ),
        (
            Side::Left,
            [
                "ports-left",
                "port-count-left",
                "tala-ports-left",
                "port-left",
                "ports_left",
            ],
        ),
        (
            Side::Right,
            [
                "ports-right",
                "port-count-right",
                "tala-ports-right",
                "port-right",
                "ports_right",
            ],
        ),
    ] {
        if let Some(raw) = node_attr_any(g, id, &names) {
            if let Some(v) = parse_f64_attr(raw) {
                add_count(&mut counts, &mut found, side, v.max(0.0) as usize);
            }
        }
    }
    if found { Some(counts) } else { None }
}

fn parse_border_spacing(g: &Graph, id: usize) -> Option<(f64, f64)> {
    let mut out: Option<(f64, f64)> = None;
    if let Some(raw) = node_attr_any(
        g,
        id,
        &[
            "border-spacing",
            "tala-border-spacing",
            "node-border-spacing",
            "border-padding",
            "tala-border-padding",
        ],
    ) {
        let vals = parse_float_list(raw);
        if vals.len() >= 2 {
            out = Some((vals[0].max(0.0), vals[1].max(0.0)));
        } else if vals.len() == 1 {
            out = Some((vals[0].max(0.0), vals[0].max(0.0)));
        }
    }
    let bx = node_attr_any(
        g,
        id,
        &[
            "border-spacing-x",
            "tala-border-spacing-x",
            "border-padding-x",
        ],
    )
    .and_then(parse_f64_attr)
    .map(|v| v.max(0.0));
    let by = node_attr_any(
        g,
        id,
        &[
            "border-spacing-y",
            "tala-border-spacing-y",
            "border-padding-y",
        ],
    )
    .and_then(parse_f64_attr)
    .map(|v| v.max(0.0));
    if bx.is_some() || by.is_some() {
        let cur = out.unwrap_or((0.0, 0.0));
        out = Some((bx.unwrap_or(cur.0), by.unwrap_or(cur.1)));
    }
    out
}

fn has_explicit_font_attrs(g: &Graph, id: usize) -> bool {
    ["fontsize", "fontname", "font", "tala-fontsize", "tala-font"]
        .iter()
        .any(|name| {
            g.node(id).attrs.get(name).is_some_and(|v| !v.is_empty())
                || attr_variants(name)
                    .iter()
                    .any(|cand| g.node(id).attrs.get(cand).is_some_and(|v| !v.is_empty()))
        })
}

fn estimate_node_label_dims(g: &Graph, id: usize) -> (f64, f64) {
    let raw = match g.node_attr(id, "label") {
        Some(s) => s.to_string(),
        None => g.node_name(id).to_string(),
    };
    if raw.trim().is_empty() {
        return (0.0, 0.0);
    }
    let fontsize = node_attr_any(g, id, &["fontsize"])
        .and_then(parse_f64_attr)
        .unwrap_or(14.0)
        .max(1.0);
    let text = raw
        .replace("\\n", "\n")
        .replace("\\l", "\n")
        .replace("\\r", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let max_chars = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0) as f64;
    let line_count = lines.len().max(1) as f64;
    (
        max_chars * fontsize * 0.58 + 16.0,
        line_count * fontsize * 1.25 + 8.0,
    )
}

/// Pre-pass for TALA table/class node shapes, icons/images, explicit font
/// sizing and host port-bank expansion. RouterTables (and therefore the neato
/// geometry scaffold) measures node boxes before the engine runs, so the
/// computed dimensions are materialised as standard width/height attributes
/// in inches. Nodes without table/class shapes or icon/image/font/ports
/// sizing attributes are left untouched (preserving the rectangular
/// pure-graph path).
pub(crate) fn prepare_tala_shapes(g: &mut Graph) {
    let n = g.iter_nodes().count();
    let mut updates: Vec<(usize, f64, f64)> = Vec::new();
    for id in 0..n {
        let table = load_table_model(g, id);
        let kind = tala_shape_kind(g, id, table.as_ref());
        let icon = parse_icon_spec(g, id, kind);
        let port_counts = parse_port_counts(g, id);
        let border = parse_border_spacing(g, id);
        let has_font = has_explicit_font_attrs(g, id);
        let mut w_pt = 0.0f64;
        let mut h_pt = 0.0f64;
        let mut has_sizing = false;
        if let Some(model) = &table {
            w_pt = model.width;
            h_pt = model.height;
            has_sizing = true;
            if let Some(seed_w) = node_attr_any(g, id, &["width"]).and_then(parse_f64_attr) {
                w_pt = w_pt.max(seed_w * POINTS_PER_INCH);
            }
            if let Some(seed_h) = node_attr_any(g, id, &["height"]).and_then(parse_f64_attr) {
                h_pt = h_pt.max(seed_h * POINTS_PER_INCH);
            }
        }
        let trigger = icon.is_some() || port_counts.is_some() || border.is_some() || has_font;
        if trigger {
            let (lw, lh) = estimate_node_label_dims(g, id);
            let attr_w = node_attr_any(g, id, &["width"])
                .and_then(parse_f64_attr)
                .map(|v| v * POINTS_PER_INCH)
                .unwrap_or(0.0);
            let attr_h = node_attr_any(g, id, &["height"])
                .and_then(parse_f64_attr)
                .map(|v| v * POINTS_PER_INCH)
                .unwrap_or(0.0);
            let mut w = w_pt.max(attr_w).max(54.0).max(lw);
            let mut h = h_pt.max(attr_h).max(36.0).max(lh);
            if let Some(icon) = icon {
                if icon.body {
                    w = w.max(icon.w);
                    h = h.max(icon.h);
                } else {
                    let pad = ICON_PADDING;
                    match (icon.v, icon.hpos) {
                        (-1, 0) | (1, 0) => {
                            h += icon.h + pad;
                            w = w.max(icon.w + 2.0 * pad);
                        }
                        (0, -1) | (0, 1) => {
                            w += icon.w + pad;
                            h = h.max(icon.h + 2.0 * pad);
                        }
                        _ => {
                            if icon.v != 0 {
                                h += icon.h + pad;
                                w = w.max(icon.w + 2.0 * pad);
                            } else if icon.hpos != 0 {
                                w += icon.w + pad;
                                h = h.max(icon.h + 2.0 * pad);
                            } else {
                                w = w.max(icon.w + 2.0 * pad);
                                h = h.max(icon.h + 2.0 * pad);
                            }
                        }
                    }
                }
            }
            if let Some(counts) = port_counts {
                let req = |c: usize| -> f64 {
                    if c <= 1 {
                        0.0
                    } else {
                        2.0 * MIN_PORT_CLEARANCE + (c as f64 - 1.0) * PORT_BANK_SPACING
                    }
                };
                let req_w = req(counts[side_key(Side::Top) as usize])
                    .max(req(counts[side_key(Side::Bottom) as usize]));
                let req_h = req(counts[side_key(Side::Left) as usize])
                    .max(req(counts[side_key(Side::Right) as usize]));
                w = w.max(req_w);
                h = h.max(req_h);
            }
            if let Some((bx, by)) = border {
                w += 2.0 * bx;
                h += 2.0 * by;
            }
            updates.push((id, w / POINTS_PER_INCH, h / POINTS_PER_INCH));
        } else if has_sizing {
            updates.push((id, w_pt / POINTS_PER_INCH, h_pt / POINTS_PER_INCH));
        }
    }
    for (id, w, h) in updates {
        let node = g.node_mut(id);
        node.attrs.set("width", &format!("{w:.6}"));
        node.attrs.set("height", &format!("{h:.6}"));
    }
}

fn format_box_attr(x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "{},{},{},{}",
        format_num(x0),
        format_num(y0),
        format_num(x1),
        format_num(y1)
    )
}

/// Post-pass after the scaffold produced final node geometry: publish table /
/// class grid rectangles into g.layout.record_rects and deterministic
/// tala-table-* attrs, plus shape/port/icon geometry attrs (final graphviz
/// points, y-up).
pub(crate) fn publish_tala_geometry(g: &mut Graph) {
    let n = g.iter_nodes().count();
    if g.layout.record_rects.len() < n {
        g.layout.record_rects.resize(n, None);
    }
    // Collect all published attr updates first so we can borrow g.layout and
    // mutate nodes afterward.
    let mut table_attr_updates: Vec<(usize, Vec<(&'static str, String)>)> = Vec::new();
    for id in 0..n {
        let table = load_table_model(g, id);
        let spec = shape_spec_for_node(g, id, table.as_ref());
        let geom = g.layout.node_geom.get(id).cloned().flatten();
        let kind = spec.kind;
        let mut attr_updates: Vec<(&'static str, String)> = Vec::new();
        attr_updates.push(("tala-shape-kind", kind.canonical().to_string()));
        if let Some(model) = &table {
            let Some(geom) = geom else {
                continue;
            };
            let bb = geom.bb;
            let width = bb.1.0 - bb.0.0;
            let height = bb.1.1 - bb.0.1;
            let mut rects: Vec<crate::cgraph::model::Boxf> = Vec::with_capacity(model.cells.len());
            let mut cell_text = String::new();
            for cell in &model.cells {
                let x0 = bb.0.0 + cell.fx * width;
                let x1 = x0 + cell.fw * width;
                let top = bb.1.1 - cell.fy * height;
                let bottom = top - cell.fh * height;
                let (lo_y, hi_y) = (bottom.min(top), bottom.max(top));
                rects.push(((x0, lo_y), (x1, hi_y)));
                if !cell_text.is_empty() {
                    cell_text.push(';');
                }
                cell_text.push_str(&format_box_attr(x0, lo_y, x1, hi_y));
            }
            g.layout.record_rects[id] = Some(rects);
            let mut sep_text = String::new();
            for &fx in &model.separator_x {
                let x = bb.0.0 + fx * width;
                if !sep_text.is_empty() {
                    sep_text.push(';');
                }
                sep_text.push_str(&format!(
                    "{},{},{},{}",
                    format_num(x),
                    format_num(bb.0.1),
                    format_num(x),
                    format_num(bb.1.1)
                ));
            }
            for &fy in &model.separator_y {
                let y = bb.1.1 - fy * height;
                if !sep_text.is_empty() {
                    sep_text.push(';');
                }
                sep_text.push_str(&format!(
                    "{},{},{},{}",
                    format_num(bb.0.0),
                    format_num(y),
                    format_num(bb.1.0),
                    format_num(y)
                ));
            }
            let mut comp_text = String::new();
            let comp_rows: &[f64] =
                if model.kind == TableKind::Class && !model.compartment_boundaries.is_empty() {
                    &model.compartment_boundaries
                } else {
                    &model.separator_y
                };
            for &fy in comp_rows {
                let y = bb.1.1 - fy * height;
                if !comp_text.is_empty() {
                    comp_text.push(';');
                }
                comp_text.push_str(&format!(
                    "{},{},{},{}",
                    format_num(bb.0.0),
                    format_num(y),
                    format_num(bb.1.0),
                    format_num(y)
                ));
            }
            if model.kind == TableKind::Class {
                for &fx in &model.separator_x {
                    let x = bb.0.0 + fx * width;
                    if !comp_text.is_empty() {
                        comp_text.push(';');
                    }
                    comp_text.push_str(&format!(
                        "{},{},{},{}",
                        format_num(x),
                        format_num(bb.0.1),
                        format_num(x),
                        format_num(bb.1.1)
                    ));
                }
            }
            attr_updates.push(("tala-table-kind", model.kind.as_str().to_string()));
            attr_updates.push(("tala-table-column-count", model.cols.to_string()));
            attr_updates.push(("tala-table-row-count", model.rows.to_string()));
            attr_updates.push(("tala-table-compartments", model.compartments.to_string()));
            if model.column_types.iter().any(|t| !t.is_empty()) {
                attr_updates.push(("tala-table-column-types", model.column_types.join(",")));
            }
            if !model.primary_key.is_empty() {
                attr_updates.push(("tala-table-primary-key", model.primary_key.join(",")));
            }
            if !model.foreign_keys.is_empty() {
                attr_updates.push(("tala-table-foreign-keys", model.foreign_keys.join(",")));
            }
            if let Some(fill) = &model.header_fill {
                attr_updates.push(("tala-table-header-fill", fill.clone()));
            }
            if model.compartment_fills.iter().any(|f| !f.is_empty()) {
                attr_updates.push((
                    "tala-table-compartment-fills",
                    model.compartment_fills.join(";"),
                ));
            }
            if model.compartment_rows.len() > 1
                || model
                    .compartment_rows
                    .first()
                    .is_some_and(|&(s, e)| s != 0 || e != model.rows)
            {
                let ranges = model
                    .compartment_rows
                    .iter()
                    .map(|(s, e)| format!("{s}:{e}"))
                    .collect::<Vec<_>>()
                    .join(";");
                attr_updates.push(("tala-table-compartment-rows", ranges));
            }
            attr_updates.push(("tala-table-cells", cell_text));
            attr_updates.push(("tala-table-separators", sep_text.clone()));
            attr_updates.push((
                "tala-table-compartment-separators",
                if comp_text.is_empty() {
                    sep_text
                } else {
                    comp_text
                },
            ));
        }
        if let Some(geom) = geom {
            let bb = geom.bb;
            let width = bb.1.0 - bb.0.0;
            let height = bb.1.1 - bb.0.1;
            let mut snap_text = String::new();
            for (label, side) in [
                ("top", Side::Top),
                ("left", Side::Left),
                ("bottom", Side::Bottom),
                ("right", Side::Right),
            ] {
                if !snap_text.is_empty() {
                    snap_text.push('|');
                }
                snap_text.push_str(label);
                snap_text.push(':');
                let rel = shape_snap_rel(&spec, side);
                for (i, (fx, fy)) in rel.into_iter().enumerate() {
                    if i > 0 {
                        snap_text.push(';');
                    }
                    let x = bb.0.0 + fx * width;
                    let y = bb.1.1 - fy * height;
                    snap_text.push_str(&format!("{},{}", format_num(x), format_num(y)));
                }
            }
            attr_updates.push(("tala-port-snap-points", snap_text));
            if let Some(icon) = parse_icon_spec(g, id, kind) {
                let pad = ICON_PADDING;
                let (mut iw, mut ih) = (icon.w, icon.h);
                if !icon.body {
                    iw = iw.min((width - 2.0 * pad).max(1.0));
                    ih = ih.min((height - 2.0 * pad).max(1.0));
                } else {
                    iw = iw.min(width.max(1.0));
                    ih = ih.min(height.max(1.0));
                }
                let ix = match icon.hpos {
                    -1 => bb.0.0 + pad,
                    1 => bb.1.0 - pad - iw,
                    _ => bb.0.0 + (width - iw) / 2.0,
                };
                let iy_top = match icon.v {
                    -1 => bb.1.1 - pad,
                    1 => bb.0.1 + pad + ih,
                    _ => bb.0.1 + (height + ih) / 2.0,
                };
                let iy_bottom = iy_top - ih;
                let icon_box = (ix, iy_bottom, ix + iw, iy_bottom + ih);
                let (bx0, by0, bx1, by1) = (bb.0.0, bb.0.1, bb.1.0, bb.1.1);
                let body = if icon.body {
                    (bx0, by0, bx1, by1)
                } else if icon.v < 0 {
                    (bx0, by0, bx1, (iy_bottom - pad).max(by0))
                } else if icon.v > 0 {
                    (bx0, (iy_bottom + ih + pad).min(by1), bx1, by1)
                } else if icon.hpos < 0 {
                    ((ix + iw + pad).min(bx1), by0, bx1, by1)
                } else if icon.hpos > 0 {
                    (bx0, by0, (ix - pad).max(bx0), by1)
                } else {
                    (bx0, by0, bx1, by1)
                };
                let body_valid = body.2 > body.0 + 1e-6 && body.3 > body.1 + 1e-6;
                let label_box = if body_valid {
                    body
                } else {
                    (bx0, by0, bx1, by1)
                };
                attr_updates.push(("tala-icon-width", format_num(icon.w)));
                attr_updates.push(("tala-icon-height", format_num(icon.h)));
                attr_updates.push((
                    "tala-icon-position",
                    icon_pos_label(icon.v, icon.hpos, icon.outside),
                ));
                attr_updates.push((
                    "tala-icon-box",
                    format_box_attr(icon_box.0, icon_box.1, icon_box.2, icon_box.3),
                ));
                attr_updates.push((
                    "tala-label-box",
                    format_box_attr(label_box.0, label_box.1, label_box.2, label_box.3),
                ));
            }
        }
        if !attr_updates.is_empty() {
            table_attr_updates.push((id, attr_updates));
        }
    }
    for (id, attrs) in table_attr_updates {
        let node = g.node_mut(id);
        for (name, value) in attrs {
            node.attrs.set(name, &value);
        }
    }
}
#[derive(Clone, Copy)]
struct NodeSpec {
    w: f64,
    h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArrowKind {
    None,
    Arrow,
    Triangle,
    UnfilledTriangle,
    Diamond,
    FilledDiamond,
    Circle,
    FilledCircle,
    Cross,
    Box,
    FilledBox,
    Line,
    CfOne,
    CfMany,
}

impl ArrowKind {
    fn dimensions(self) -> (f64, f64) {
        // d2target Arrowhead.Dimensions with the default 1.5 stroke clipped to
        // the 2px minimum stroke width.
        let stroke = 2.0f64;
        let (bw, bh, wm, hm) = match self {
            ArrowKind::Arrow => (4.0, 4.0, 4.0, 4.0),
            ArrowKind::Triangle => (4.0, 4.0, 3.0, 4.0),
            ArrowKind::UnfilledTriangle => (7.0, 7.0, 3.0, 4.0),
            ArrowKind::Line => (0.0, 0.0, 5.0, 8.0),
            ArrowKind::FilledDiamond => (11.0, 7.0, 5.5, 3.5),
            ArrowKind::Diamond => (11.0, 9.0, 5.5, 4.5),
            ArrowKind::Cross => (7.0, 7.0, 5.0, 5.0),
            ArrowKind::FilledCircle | ArrowKind::Circle => (8.0, 8.0, 5.0, 5.0),
            ArrowKind::FilledBox | ArrowKind::Box => (6.0, 6.0, 5.0, 5.0),
            ArrowKind::CfOne | ArrowKind::CfMany => (9.0, 9.0, 4.5, 4.5),
            ArrowKind::None => return (0.0, 0.0),
        };
        (bw + stroke * wm, bh + stroke * hm)
    }
}

fn parse_arrow_kind(raw: &str) -> Option<ArrowKind> {
    let s = raw.trim().to_ascii_lowercase();
    Some(match s.as_str() {
        "none" | "" => ArrowKind::None,
        "arrow" => ArrowKind::Arrow,
        "triangle" | "normal" => ArrowKind::Triangle,
        "unfilled-triangle" | "empty" => ArrowKind::UnfilledTriangle,
        "diamond" | "odiamond" => ArrowKind::Diamond,
        "filled-diamond" | "diamond-filled" => ArrowKind::FilledDiamond,
        "circle" | "odot" => ArrowKind::Circle,
        "filled-circle" | "dot" => ArrowKind::FilledCircle,
        "cross" => ArrowKind::Cross,
        "box" | "obox" => ArrowKind::Box,
        "filled-box" | "box-filled" => ArrowKind::FilledBox,
        "line" => ArrowKind::Line,
        "cf-one" => ArrowKind::CfOne,
        "cf-many" | "cf-many-required" | "cf-one-required" => ArrowKind::CfMany,
        _ => return None,
    })
}

fn arrow_label_gap(head: ArrowKind, tail: ArrowKind) -> f64 {
    let stroke = 1.5f64;
    let src = tail.dimensions().1;
    let dst = head.dimensions().1;
    (stroke / 2.0 + LABEL_PADDING).max(src.max(dst) / 2.0 + 2.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct EdgeSpec {
    global: usize,
    u: usize,
    v: usize,
    // [main label, xlabel, headlabel, taillabel] measured dimensions in points.
    labels: EdgeLabelDims,
    tail_cluster: Option<usize>,
    head_cluster: Option<usize>,
    tail_anchor: Option<TableAnchor>,
    head_anchor: Option<TableAnchor>,
    tail_arrow: ArrowKind,
    head_arrow: ArrowKind,
    label_percent: Option<f64>,
    label_fixed: Option<Pt>,
}

impl EdgeSpec {
    fn plain(global: usize, u: usize, v: usize, labels: EdgeLabelDims) -> Self {
        EdgeSpec {
            global,
            u,
            v,
            labels,
            tail_cluster: None,
            head_cluster: None,
            tail_anchor: None,
            head_anchor: None,
            tail_arrow: ArrowKind::None,
            head_arrow: ArrowKind::Triangle,
            label_percent: None,
            label_fixed: None,
        }
    }
}

fn parse_label_anchor_point(raw: &str) -> Option<Pt> {
    let nums = parse_numbers(raw);
    if nums.len() >= 2 && nums[0].is_finite() && nums[1].is_finite() {
        Some((nums[0], nums[1]))
    } else {
        None
    }
}

#[derive(Clone)]
struct Candidate {
    boxes: Vec<Rect>,
    routes: Vec<Vec<Pt>>,
    labels: Vec<EdgeLabelRects>,
    score: Score,
}

#[derive(Clone, Copy)]
struct Score {
    hard: i64,
    penalty: f64,
    area: f64,
    skew: f64,
}

fn balanced_area(score: &Score) -> f64 {
    score.area * (1.0 + 0.04 * score.skew)
}

fn compare_scores(a: &Score, b: &Score) -> Ordering {
    let a_finite = a.penalty.is_finite();
    let b_finite = b.penalty.is_finite();
    if a_finite != b_finite {
        return if a_finite {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    if a_finite {
        let c = a
            .hard
            .cmp(&b.hard)
            .then_with(|| a.penalty.partial_cmp(&b.penalty).unwrap_or(Ordering::Equal));
        if c != Ordering::Equal {
            return c;
        }
    }
    balanced_area(a)
        .partial_cmp(&balanced_area(b))
        .unwrap_or(Ordering::Equal)
}

fn tala_sequence_role_value(raw: &str) -> Option<&'static str> {
    let norm = raw.trim().to_ascii_lowercase();
    match norm.as_str() {
        "actor" | "participant" | "lifeline" => Some("actor"),
        "note" => Some("note"),
        "span" | "activation" | "life" | "lifetime" => Some("span"),
        "group" | "caption" | "group-caption" | "group_caption" => Some("group"),
        "interval" | "bracket" => Some("interval"),
        _ => None,
    }
}

fn tala_is_sequence(g: &Graph, nlist: &[usize]) -> bool {
    if g.attr(&[], AttrCat::Graph, "tala-sequence")
        .or_else(|| g.attr(&[], AttrCat::Graph, "tala_sequence"))
        .and_then(parse_bool_attr)
        == Some(true)
    {
        return true;
    }
    for &id in nlist {
        if let Some(raw) = node_attr_any(
            g,
            id,
            &["role", "tala-role", "sequence-role", "sequence2-role"],
        ) {
            if tala_sequence_role_value(raw).is_some() {
                return true;
            }
        }
    }
    false
}

fn tala_sequence_solve(
    g: &mut Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    let n_nodes = g.iter_nodes().count();
    let mut original_roles: Vec<Option<String>> = vec![None; n_nodes];
    let mut updates: Vec<(usize, Vec<(&'static str, String)>)> = Vec::new();
    for &id in nlist {
        let raw_role = node_attr_any(
            g,
            id,
            &[
                "role",
                "tala-role",
                "sequence-role",
                "sequence2-role",
                "sequence_role",
            ],
        )
        .map(|s| s.trim().to_string());
        let resolved_role = raw_role
            .as_deref()
            .and_then(tala_sequence_role_value)
            .unwrap_or("actor");
        original_roles[id] = raw_role.clone();
        let mut attrs: Vec<(&'static str, String)> = Vec::new();
        let sequence_role = match resolved_role {
            "group" => "note",
            other => other,
        };
        attrs.push(("sequence-role", sequence_role.to_string()));
        if node_attr_any(g, id, &["sequence-actor"]).is_none() {
            if let Some(actor) = node_attr_any(
                g,
                id,
                &[
                    "actor",
                    "lane",
                    "tala-actor",
                    "participant",
                    "sequence-lane",
                ],
            ) {
                attrs.push(("sequence-actor", actor.trim().to_string()));
            }
        }
        if node_attr_any(g, id, &["sequence-row"]).is_none() {
            if let Some(row) = node_attr_any(g, id, &["row", "message-row", "sequence-at"]) {
                attrs.push(("sequence-row", row.trim().to_string()));
            }
        }
        if node_attr_any(g, id, &["sequence-start"]).is_none() {
            if let Some(v) = node_attr_any(g, id, &["start", "start-row", "sequence-start-row"]) {
                attrs.push(("sequence-start", v.trim().to_string()));
            }
        }
        if node_attr_any(g, id, &["sequence-end"]).is_none() {
            if let Some(v) = node_attr_any(g, id, &["end", "end-row", "sequence-end-row"]) {
                attrs.push(("sequence-end", v.trim().to_string()));
            }
        }
        if !attrs.is_empty() {
            updates.push((id, attrs));
        }
    }
    for (id, attrs) in updates {
        for (name, value) in attrs {
            g.node_mut(id).attrs.set(name, &value);
        }
    }
    for ei in 0..g.edges.len() {
        let activate =
            node_attr_or_edge_bool(g, ei, &["activation", "lifetime", "tala-activation"]);
        if activate && edge_attr_any(g, ei, &["sequence-activation"]).is_none() {
            g.edges[ei].attrs.set("sequence-activation", "true");
        }
    }
    crate::layout::neato::sequence::sequence_solve(g, tables, nlist, pos_by_id, ctx)?;
    for &id in nlist {
        let seq_role = g
            .node_attr(id, "sequence-role-resolved")
            .unwrap_or("actor")
            .to_string();
        let role = original_roles
            .get(id)
            .and_then(|r| r.clone())
            .unwrap_or_else(|| seq_role.clone());
        let normalized = tala_sequence_role_value(&role).unwrap_or("actor");
        let raw_lower = role.trim().to_ascii_lowercase();
        let resolved = if raw_lower == "caption" {
            "caption"
        } else if raw_lower == "group"
            || raw_lower == "group-caption"
            || raw_lower == "group_caption"
        {
            "group"
        } else {
            normalized
        };
        let node = g.node_mut(id);
        node.attrs.set("tala-role", &role);
        node.attrs.set("tala-role-resolved", resolved);
        node.attrs.set("tala-sequence-role", resolved);
        if resolved == "group" || resolved == "caption" {
            node.attrs.set("sequence-role-resolved", resolved);
        }
    }
    g.set_local_graph_attr(&[], "tala-sequence-layout", "true", false);
    Ok(())
}

fn node_attr_or_edge_bool(g: &Graph, ei: usize, names: &[&str]) -> bool {
    edge_attr_any(g, ei, names).is_some_and(|v| parse_bool_attr(v).unwrap_or(false))
}

/// Entry point called by the neato scaffold for \`-Ktala\`.
pub(crate) fn tala_solve(
    g: &mut Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    if tala_is_sequence(g, nlist) {
        return tala_sequence_solve(g, tables, nlist, pos_by_id, ctx);
    }
    let options = TalaOptions::parse(g);
    let mut export: Option<ExportPrev> = None;
    tala_solve_impl(g, tables, nlist, pos_by_id, options, &mut export, ctx)?;
    if options.export_previous {
        if let Some(exp) = export.as_ref() {
            apply_export_previous(g, exp);
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum ContainerResolved {
    Cluster(usize),
    Node(usize),
}

fn is_container_node(g: &Graph, id: usize) -> bool {
    if let Some(shape) = g.node_attr(id, "shape") {
        if crate::layout::conventions::is_container_shape(shape) {
            return true;
        }
    }
    node_bool_attr(g, id, "container")
        || node_bool_attr(g, id, "tala-container")
        || node_bool_attr(g, id, "tala_container")
}

fn cluster_name_matches(raw: &str, name: &str) -> bool {
    if name == raw {
        return true;
    }
    let lower_name = name.to_ascii_lowercase();
    let lower_raw = raw.to_ascii_lowercase();
    for prefix in ["cluster_", "cluster-", "cluster"] {
        if let Some(stripped) = lower_name.strip_prefix(prefix) {
            if !stripped.is_empty() && stripped == lower_raw {
                return true;
            }
        }
    }
    false
}

fn resolve_container_ref(
    g: &Graph,
    clusters: &[ClusterInfo],
    nlist: &[usize],
    raw: &str,
) -> Option<ContainerResolved> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    for (ci, c) in clusters.iter().enumerate() {
        let name = g.subgraph(&c.path).name();
        if name == raw || cluster_name_matches(raw, name) {
            return Some(ContainerResolved::Cluster(ci));
        }
    }
    for (ci, c) in clusters.iter().enumerate() {
        let components: Vec<String> = c.path.iter().map(|v| v.to_string()).collect();
        for sep in [".", "-", "/", ":"] {
            if components.join(sep) == raw {
                return Some(ContainerResolved::Cluster(ci));
            }
        }
        if raw.parse::<usize>().ok() == Some(ci) {
            return Some(ContainerResolved::Cluster(ci));
        }
    }
    for (li, &gid) in nlist.iter().enumerate() {
        if gid < g.iter_nodes().count() && g.node_name(gid) == raw && is_container_node(g, gid) {
            return Some(ContainerResolved::Node(li));
        }
    }
    None
}

fn resolve_edge_container_endpoints(
    g: &Graph,
    clusters: &[ClusterInfo],
    nlist: &[usize],
    edges: &mut [EdgeSpec],
) -> Result<(), LayoutFailure> {
    for edge in edges.iter_mut() {
        let ei = edge.global;
        for (is_tail, names) in [
            (
                true,
                [
                    "tail-cluster",
                    "tail-cluster-id",
                    "tail-container",
                    "tail-container-id",
                    "tailcluster",
                    "tailcontainer",
                ],
            ),
            (
                false,
                [
                    "head-cluster",
                    "head-cluster-id",
                    "head-container",
                    "head-container-id",
                    "headcluster",
                    "headcontainer",
                ],
            ),
        ] {
            let Some(raw) = edge_attr_any(g, ei, &names) else {
                continue;
            };
            let Some(resolved) = resolve_container_ref(g, clusters, nlist, raw) else {
                return Err(fail(format!(
                    "tala {} container \"{}\" is not a cluster subgraph or container node",
                    if is_tail { "tail" } else { "head" },
                    raw.trim()
                )));
            };
            match resolved {
                ContainerResolved::Cluster(ci) => {
                    if is_tail {
                        edge.tail_cluster = Some(ci);
                    } else {
                        edge.head_cluster = Some(ci);
                    }
                }
                ContainerResolved::Node(li) => {
                    if is_tail {
                        edge.u = li;
                        edge.tail_cluster = None;
                    } else {
                        edge.v = li;
                        edge.head_cluster = None;
                    }
                }
            }
        }
    }
    Ok(())
}

fn tala_solve_impl(
    g: &Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    options: TalaOptions,
    export: &mut Option<ExportPrev>,
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    let seeds = parse_seeds(g.attr(&[], AttrCat::Graph, "tala-seeds"))?;
    let n_nodes = nlist.len();
    let direction = Direction::from_graph(g);

    let n_all = g.iter_nodes().count();
    let mut local_of = vec![usize::MAX; n_all];
    for (i, &global) in nlist.iter().enumerate() {
        if global < n_all {
            local_of[global] = i;
        }
    }

    let node_specs: Vec<NodeSpec> = nlist
        .iter()
        .map(|&global| {
            let info = &tables.nodes[global];
            NodeSpec {
                w: info.dims.width * POINTS_PER_INCH,
                h: info.dims.height * POINTS_PER_INCH,
            }
        })
        .collect();

    let table_models: Vec<Option<TableModel>> = nlist
        .iter()
        .map(|&global| load_table_model(g, global))
        .collect();
    let shapes: Vec<ShapeSpec> = nlist
        .iter()
        .enumerate()
        .map(|(li, &global)| shape_spec_for_node(g, global, table_models[li].as_ref()))
        .collect();
    let mut edges: Vec<EdgeSpec> = Vec::new();
    for (ei, edge) in g.edges.iter().enumerate() {
        let (Some(&u), Some(&v)) = (local_of.get(edge.tail), local_of.get(edge.head)) else {
            continue;
        };
        if u == usize::MAX || v == usize::MAX {
            continue;
        }
        let labels = tables
            .edge_labels
            .get(ei)
            .map(|rec| {
                let one = |l: &Option<crate::common::shape::text::TextLabel>| {
                    l.as_ref()
                        .filter(|l| !l.text.is_empty())
                        .map(|l| (l.dimen.0, l.dimen.1))
                };
                [
                    one(&rec.label),
                    one(&rec.xlabel),
                    one(&rec.head),
                    one(&rec.tail),
                ]
            })
            .unwrap_or([None; 4]);
        let tail_anchor = table_models
            .get(u)
            .and_then(|m| m.as_ref())
            .zip(edge_attr_any(
                g,
                ei,
                &["tailport", "tail-port", "tail_port"],
            ))
            .and_then(|(model, raw)| resolve_table_port(model, raw));
        let head_anchor = table_models
            .get(v)
            .and_then(|m| m.as_ref())
            .zip(edge_attr_any(
                g,
                ei,
                &["headport", "head-port", "head_port"],
            ))
            .and_then(|(model, raw)| resolve_table_port(model, raw));
        let tail_arrow = edge_attr_any(
            g,
            ei,
            &[
                "arrowtail",
                "tail-arrowhead",
                "source-arrowhead",
                "arrow-tail",
            ],
        )
        .and_then(parse_arrow_kind)
        .unwrap_or(ArrowKind::None);
        let head_arrow = edge_attr_any(
            g,
            ei,
            &[
                "arrowhead",
                "head-arrowhead",
                "target-arrowhead",
                "arrow-head",
            ],
        )
        .and_then(parse_arrow_kind)
        .unwrap_or(ArrowKind::Triangle);
        let label_percent = edge_attr_any(
            g,
            ei,
            &["label-percent", "labelpercent", "tala-label-percent"],
        )
        .and_then(parse_f64_attr)
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.0, 1.0));
        let label_fixed = edge_attr_any(g, ei, &["label-fixed", "label-pos", "tala-label-fixed"])
            .and_then(parse_label_anchor_point);
        edges.push(EdgeSpec {
            global: ei,
            u,
            v,
            labels,
            tail_cluster: None,
            head_cluster: None,
            tail_anchor,
            head_anchor,
            tail_arrow,
            head_arrow,
            label_percent,
            label_fixed,
        });
    }

    let clusters = discover_clusters(g, nlist, &local_of)?;
    resolve_edge_container_endpoints(g, &clusters, nlist, &mut edges)?;
    let hints = if options.nested_hints && !clusters.is_empty() {
        discover_nested_hints(g, &clusters, nlist, &node_specs)
    } else {
        NestedHints::default()
    };
    let hints_opt = options.nested_hints.then_some(&hints);
    if !clusters.is_empty() {
        return tala_solve_clustered(
            g,
            pos_by_id,
            &seeds,
            direction,
            &node_specs,
            &edges,
            &clusters,
            nlist,
            &shapes,
            options,
            hints_opt,
            export,
            ctx,
        );
    }
    if n_nodes == 0 {
        return Ok(());
    }

    let components = connected_components(n_nodes, &edges);
    let mut best: Option<Candidate> = None;
    let mut reused_previous = false;
    if options.continuity && continuity_eligible(g, direction, &seeds) {
        let geo = collect_continuity(g, nlist, &node_specs, &edges);
        if geo.prev_present.iter().any(|&p| p) {
            let boxes = resolve_continuity_boxes(&geo, &node_specs, &edges, direction);
            let routes = continuity_routes(
                &boxes,
                &edges,
                direction,
                &[],
                &[],
                hints_opt,
                &geo,
                &shapes,
            );
            let labels = place_labels(&boxes, &routes, &edges);
            let score = score_candidate(&boxes, &routes, &labels, &edges);
            best = Some(Candidate {
                boxes,
                routes,
                labels,
                score,
            });
            reused_previous = true;
        }
    }
    if best.is_none() {
        let candidates: Vec<Candidate> = if seeds.len() > 1 && components.len() <= 1 {
            crate::common::datapar::par_map_exact(&seeds, |_, &seed| {
                layout_attempt(&node_specs, &edges, direction, seed, &components, &shapes)
            })
        } else {
            seeds
                .iter()
                .map(|&seed| {
                    layout_attempt(&node_specs, &edges, direction, seed, &components, &shapes)
                })
                .collect()
        };
        for candidate in candidates {
            let replace = match &best {
                None => true,
                Some(current) => {
                    compare_scores(&candidate.score, &current.score) != Ordering::Greater
                }
            };
            if replace {
                best = Some(candidate);
            }
        }
    }
    let mut best = best.expect("parse_seeds returns a non-empty seed list");
    if options.paint
        && paint_visibility_postprocess(g, nlist, &best.boxes, &mut best.routes, &edges, None, None)
    {
        best.labels = place_labels(&best.boxes, &best.routes, &edges);
        best.score = score_candidate(&best.boxes, &best.routes, &best.labels, &edges);
    }

    // Convert d2's y-down point frame to graphviz's y-up point frame, centred
    // on the placed node bounding box; positions are published in inches.
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for b in &best.boxes {
        min_x = min_x.min(b.x);
        max_x = max_x.max(b.right());
        min_y = min_y.min(b.y);
        max_y = max_y.max(b.bottom());
    }
    let (shift_x, shift_y) = if reused_previous {
        (0.0, 0.0)
    } else {
        ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0)
    };
    let to_gv = |p: Pt| -> Pt { (p.0 - shift_x, shift_y - p.1) };

    for (i, b) in best.boxes.iter().enumerate() {
        let center = to_gv((b.cx(), b.cy()));
        pos_by_id[i][0] = center.0 / POINTS_PER_INCH;
        pos_by_id[i][1] = center.1 / POINTS_PER_INCH;
    }

    let n_edges_all = g.edges.len();
    let mut splines: Vec<Option<Spline>> = (0..n_edges_all).map(|_| None).collect();
    let mut edge_label_pos: Vec<Option<Pt>> = (0..n_edges_all).map(|_| None).collect();
    let mut edge_label_set: Vec<bool> = vec![false; n_edges_all];
    let mut edge_xlabel_pos: Vec<Option<Pt>> = (0..n_edges_all).map(|_| None).collect();
    let mut edge_xlabel_set: Vec<bool> = vec![false; n_edges_all];
    let mut head_label_pos: Vec<Option<Pt>> = (0..n_edges_all).map(|_| None).collect();
    let mut head_label_set: Vec<bool> = vec![false; n_edges_all];
    let mut tail_label_pos: Vec<Option<Pt>> = (0..n_edges_all).map(|_| None).collect();
    let mut tail_label_set: Vec<bool> = vec![false; n_edges_all];
    let mut edge_label_anchor: Vec<Option<crate::cgraph::model::LabelAnchor>> =
        (0..n_edges_all).map(|_| None).collect();
    let mut edge_xlabel_anchor: Vec<Option<crate::cgraph::model::LabelAnchor>> =
        (0..n_edges_all).map(|_| None).collect();
    let mut head_label_anchor: Vec<Option<crate::cgraph::model::LabelAnchor>> =
        (0..n_edges_all).map(|_| None).collect();
    let mut tail_label_anchor: Vec<Option<crate::cgraph::model::LabelAnchor>> =
        (0..n_edges_all).map(|_| None).collect();
    for (li, edge) in edges.iter().enumerate() {
        let route = &best.routes[li];
        if route.len() >= 2 {
            let pts: Vec<Pt> = route.iter().map(|&p| to_gv(p)).collect();
            let mut lo = (f64::MAX, f64::MAX);
            let mut hi = (f64::MIN, f64::MIN);
            for &p in &pts {
                lo = (lo.0.min(p.0), lo.1.min(p.1));
                hi = (hi.0.max(p.0), hi.1.max(p.1));
            }
            let mut cubic: Vec<Pt> = vec![pts[0]];
            for seg in pts.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                cubic.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
                cubic.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
                cubic.push(b);
            }
            splines[edge.global] = Some(Spline {
                list: vec![Bezier {
                    list: cubic,
                    sflag: 0,
                    eflag: 0,
                    sp: (0.0, 0.0),
                    ep: (0.0, 0.0),
                }],
                bb: (lo, hi),
            });
        }
        for kind in LABEL_KINDS {
            let Some(label) = best.labels[li][kind.index()] else {
                continue;
            };
            let center = to_gv((label.cx(), label.cy()));
            let gi = edge.global;
            let percent = match kind {
                LabelKind::Head => Some(1.0),
                LabelKind::Tail => Some(0.0),
                LabelKind::Main | LabelKind::XLabel => edge
                    .label_percent
                    .or_else(|| route_nearest_fraction(route, (label.cx(), label.cy()))),
            };
            let fixed = if kind == LabelKind::Main {
                edge.label_fixed.map(to_gv).or(Some(center))
            } else {
                Some(center)
            };
            let anchor = crate::cgraph::model::LabelAnchor { percent, fixed };
            match kind {
                LabelKind::Main => {
                    edge_label_pos[gi] = Some(center);
                    edge_label_set[gi] = true;
                    edge_label_anchor[gi] = Some(anchor);
                }
                LabelKind::XLabel => {
                    edge_xlabel_pos[gi] = Some(center);
                    edge_xlabel_set[gi] = true;
                    edge_xlabel_anchor[gi] = Some(anchor);
                }
                LabelKind::Head => {
                    head_label_pos[gi] = Some(center);
                    head_label_set[gi] = true;
                    head_label_anchor[gi] = Some(anchor);
                }
                LabelKind::Tail => {
                    tail_label_pos[gi] = Some(center);
                    tail_label_set[gi] = true;
                    tail_label_anchor[gi] = Some(anchor);
                }
            }
        }
    }
    let (attr_node_channels, attr_edge_channels) = crate::layout::attr_visual_channels(g);
    ctx.supply_routes(SuppliedRoutes {
        splines,
        edge_label_pos,
        edge_label_set,
        edge_xlabel_pos: Some(edge_xlabel_pos),
        edge_xlabel_set: Some(edge_xlabel_set),
        head_label_pos: Some(head_label_pos),
        head_label_set: Some(head_label_set),
        tail_label_pos: Some(tail_label_pos),
        tail_label_set: Some(tail_label_set),
        edge_label_anchors: Some(edge_label_anchor),
        edge_xlabel_anchors: Some(edge_xlabel_anchor),
        head_label_anchors: Some(head_label_anchor),
        tail_label_anchors: Some(tail_label_anchor),
        node_channels: Some(attr_node_channels.clone()),
        edge_channels: Some(attr_edge_channels.clone()),
        root_label_channel: label_channel_for_graph(g, &[]),
        clusters: None,
        ..crate::layout::SuppliedRoutes::default()
    });
    let export_pt = |p: Pt| -> Pt {
        if reused_previous {
            (p.0, -p.1)
        } else {
            (p.0 - min_x, max_y - p.1)
        }
    };
    let mut exp_nodes = Vec::with_capacity(n_nodes);
    for (i, b) in best.boxes.iter().enumerate() {
        if let Some(&gid) = nlist.get(i) {
            exp_nodes.push((gid, export_pt((b.cx(), b.cy()))));
        }
    }
    let exp_node_boxes = export_node_boxes(export_pt, &best.boxes, nlist);
    let exp_edges = edges
        .iter()
        .enumerate()
        .filter_map(|(li, edge)| {
            let route = best.routes.get(li)?;
            (route.len() >= 2).then(|| {
                (
                    edge.global,
                    route.iter().map(|&p| export_pt(p)).collect::<Vec<Pt>>(),
                )
            })
        })
        .collect();
    let exp_edge_labels = export_edge_labels(export_pt, &best.labels, &edges);
    *export = Some(ExportPrev {
        nodes: exp_nodes,
        node_boxes: exp_node_boxes,
        edges: exp_edges,
        edge_labels: exp_edge_labels,
        clusters: Vec::new(),
        cluster_labels: Vec::new(),
        direction,
        seeds: seeds
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join(","),
    });
    Ok(())
}

fn layout_seed(
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
    direction: Direction,
    seed: i64,
    shapes: &[ShapeSpec],
) -> Candidate {
    let n = node_specs.len();
    let mut rng = Lcg48::new(seed);
    let jitter: Vec<f64> = (0..n).map(|_| rng.next_f64()).collect();

    // Deterministic DFS in node/edge input order marks cycle back edges.
    let mut out_edges: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u != edge.v {
            out_edges[edge.u].push((edge.v, ei));
        }
    }
    let mut state = vec![0u8; n];
    let mut back = vec![false; edges.len()];
    fn dfs(u: usize, out_edges: &[Vec<(usize, usize)>], state: &mut [u8], back: &mut [bool]) {
        state[u] = 1;
        for &(v, ei) in &out_edges[u] {
            match state[v] {
                0 => dfs(v, out_edges, state, back),
                1 => back[ei] = true,
                _ => {}
            }
        }
        state[u] = 2;
    }
    for u in 0..n {
        if state[u] == 0 {
            dfs(u, &out_edges, &mut state, &mut back);
        }
    }

    // Stable longest-path ranks over the DAG left after back-edge removal
    // (network-simplex-like ordering tie-broken by input node id).
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u != edge.v && !back[ei] {
            adj[edge.u].push(edge.v);
            indeg[edge.v] += 1;
        }
    }
    let mut ready: BinaryHeap<std::cmp::Reverse<usize>> = BinaryHeap::new();
    for (u, &d) in indeg.iter().enumerate() {
        if d == 0 {
            ready.push(std::cmp::Reverse(u));
        }
    }
    let mut rank = vec![0usize; n];
    while let Some(std::cmp::Reverse(u)) = ready.pop() {
        for &v in &adj[u] {
            if rank[v] < rank[u] + 1 {
                rank[v] = rank[u] + 1;
            }
            indeg[v] -= 1;
            if indeg[v] == 0 {
                ready.push(std::cmp::Reverse(v));
            }
        }
    }
    let max_rank = rank.iter().copied().max().unwrap_or(0);

    let mut levels: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
    for (u, &r) in rank.iter().enumerate() {
        levels[r].push(u);
    }

    let mut nbrs: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if edge.u != edge.v {
            nbrs[edge.u].push(edge.v);
            nbrs[edge.v].push(edge.u);
        }
    }
    for _ in 0..2 {
        for r in 1..levels.len() {
            let (left, right) = levels.split_at_mut(r);
            reorder_level(&mut right[0], &left[r - 1], &nbrs, &jitter, n);
        }
        for r in (0..levels.len().saturating_sub(1)).rev() {
            let (left, right) = levels.split_at_mut(r + 1);
            reorder_level(&mut left[r], &right[0], &nbrs, &jitter, n);
        }
    }

    let mut cross_center = vec![0.0f64; n];
    let mut flow_center = vec![0.0f64; n];
    let mut flow_cursor = 0.0f64;
    for level in &levels {
        if level.is_empty() {
            continue;
        }
        let mut cursor = 0.0f64;
        for &u in level {
            let extent = if direction.vertical() {
                node_specs[u].w
            } else {
                node_specs[u].h
            };
            cross_center[u] = cursor + extent / 2.0;
            cursor += extent + NODE_GAP;
        }
        let total = cursor - NODE_GAP;
        for &u in level {
            cross_center[u] -= total / 2.0;
        }
        let band = level
            .iter()
            .map(|&u| {
                if direction.vertical() {
                    node_specs[u].h
                } else {
                    node_specs[u].w
                }
            })
            .fold(0.0f64, f64::max);
        let fc = flow_cursor + band / 2.0;
        for &u in level {
            flow_center[u] = fc;
        }
        flow_cursor += band + CONNECTED_NODE_GAP;
    }

    let mut boxes: Vec<Rect> = (0..n)
        .map(|u| {
            let (cx, cy) = match direction {
                Direction::Down => (cross_center[u], flow_center[u]),
                Direction::Up => (cross_center[u], -flow_center[u]),
                Direction::Right => (flow_center[u], cross_center[u]),
                Direction::Left => (-flow_center[u], cross_center[u]),
            };
            Rect {
                x: cx - node_specs[u].w / 2.0,
                y: cy - node_specs[u].h / 2.0,
                w: node_specs[u].w,
                h: node_specs[u].h,
            }
        })
        .collect();
    normalize_boxes(&mut boxes);

    let baseline_boxes = boxes.clone();
    let optimized_boxes =
        optimize_placement(&baseline_boxes, node_specs, edges, direction, &rank, seed);
    let mut optimized_boxes = optimized_boxes;
    normalize_boxes(&mut optimized_boxes);
    // P2 geometry polish runs after the P1 placement optimizer and before the
    // final routing/scoring pass.  Every pass is deterministic and accepted
    // only when the TALA candidate objective does not worsen; otherwise the
    // best snapshot is kept (rollback).
    let polished = polish_geometry(&optimized_boxes, edges, direction, &rank, shapes);
    let baseline = finish_candidate(baseline_boxes, edges, direction, shapes);
    // Keep the candidate score contract (hard defects, soft penalty, balanced
    // area): only publish the polished placement when it beats the unoptimized
    // baseline for this seed (ties keep the baseline deterministically).
    let chosen = if compare_scores(&polished.score, &baseline.score) == Ordering::Less {
        polished
    } else {
        baseline
    };
    // P3 swap/transpose cleanup runs after optimization/polish.  Every trial is
    // re-routed and validated for rank spacing/no overlaps; only strictly
    // improving candidates are published, otherwise the input is kept.
    apply_swap_transpose(chosen, edges, direction, &rank, shapes)
}

fn connected_components(n: usize, edges: &[EdgeSpec]) -> Vec<Vec<usize>> {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if edge.u != edge.v {
            adj[edge.u].push(edge.v);
            adj[edge.v].push(edge.u);
        }
    }
    let mut seen = vec![false; n];
    let mut components = Vec::new();
    for start in 0..n {
        if seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let mut comp = Vec::new();
        while let Some(u) = stack.pop() {
            comp.push(u);
            for &v in &adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    stack.push(v);
                }
            }
        }
        comp.sort_unstable();
        components.push(comp);
    }
    components
}

struct ComponentLayout {
    nodes: Vec<usize>,
    edge_slots: Vec<usize>,
    candidate: Candidate,
    bounds: Rect,
}

fn layout_attempt(
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
    direction: Direction,
    seed: i64,
    components: &[Vec<usize>],
    shapes: &[ShapeSpec],
) -> Candidate {
    if components.len() <= 1 {
        return layout_seed(node_specs, edges, direction, seed, shapes);
    }
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    {
        return layout_attempt_parallel(node_specs, edges, direction, seed, components, shapes);
    }
    #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
    {
        let n = node_specs.len();
        let mut remap = vec![usize::MAX; n];
        let mut layouts = Vec::with_capacity(components.len());
        for comp in components {
            for (li, &global) in comp.iter().enumerate() {
                remap[global] = li;
            }
            let comp_specs: Vec<NodeSpec> = comp.iter().map(|&global| node_specs[global]).collect();
            let comp_shapes: Vec<ShapeSpec> =
                comp.iter().map(|&global| shapes[global].clone()).collect();
            let mut comp_edges = Vec::new();
            let mut edge_slots = Vec::new();
            for (slot, edge) in edges.iter().enumerate() {
                if remap[edge.u] != usize::MAX && remap[edge.v] != usize::MAX {
                    comp_edges.push(EdgeSpec {
                        global: edge.global,
                        u: remap[edge.u],
                        v: remap[edge.v],
                        labels: edge.labels,
                        tail_cluster: None,
                        head_cluster: None,
                        tail_anchor: None,
                        head_anchor: None,
                        tail_arrow: edge.tail_arrow,
                        head_arrow: edge.head_arrow,
                        label_percent: edge.label_percent,
                        label_fixed: edge.label_fixed,
                    });
                    edge_slots.push(slot);
                }
            }
            let candidate = layout_seed(&comp_specs, &comp_edges, direction, seed, &comp_shapes);
            let bounds = candidate_content_bounds(&candidate);
            layouts.push(ComponentLayout {
                nodes: comp.clone(),
                edge_slots,
                candidate,
                bounds,
            });
            for &global in comp {
                remap[global] = usize::MAX;
            }
        }
        pack_component_layouts(layouts, edges)
    }
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
struct TalaComponentTask {
    nodes: Vec<usize>,
    edge_slots: Vec<usize>,
    specs: Vec<NodeSpec>,
    shapes: Vec<ShapeSpec>,
    edges: Vec<EdgeSpec>,
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn layout_attempt_parallel(
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
    direction: Direction,
    seed: i64,
    components: &[Vec<usize>],
    shapes: &[ShapeSpec],
) -> Candidate {
    let n = node_specs.len();
    let mut remap = vec![usize::MAX; n];
    let mut tasks = Vec::with_capacity(components.len());
    for comp in components {
        for (li, &global) in comp.iter().enumerate() {
            remap[global] = li;
        }
        let specs: Vec<NodeSpec> = comp.iter().map(|&global| node_specs[global]).collect();
        let comp_shapes: Vec<ShapeSpec> =
            comp.iter().map(|&global| shapes[global].clone()).collect();
        let mut comp_edges = Vec::new();
        let mut edge_slots = Vec::new();
        for (slot, edge) in edges.iter().enumerate() {
            if remap[edge.u] != usize::MAX && remap[edge.v] != usize::MAX {
                comp_edges.push(EdgeSpec {
                    global: edge.global,
                    u: remap[edge.u],
                    v: remap[edge.v],
                    labels: edge.labels,
                    tail_cluster: None,
                    head_cluster: None,
                    tail_anchor: None,
                    head_anchor: None,
                    tail_arrow: edge.tail_arrow,
                    head_arrow: edge.head_arrow,
                    label_percent: edge.label_percent,
                    label_fixed: edge.label_fixed,
                });
                edge_slots.push(slot);
            }
        }
        for &global in comp {
            remap[global] = usize::MAX;
        }
        tasks.push(TalaComponentTask {
            nodes: comp.clone(),
            edge_slots,
            specs,
            shapes: comp_shapes,
            edges: comp_edges,
        });
    }
    let candidates = crate::common::datapar::par_map_exact(&tasks, |_, task| {
        layout_seed(&task.specs, &task.edges, direction, seed, &task.shapes)
    });
    let layouts = tasks
        .into_iter()
        .zip(candidates)
        .map(|(task, candidate)| {
            let bounds = candidate_content_bounds(&candidate);
            ComponentLayout {
                nodes: task.nodes,
                edge_slots: task.edge_slots,
                candidate,
                bounds,
            }
        })
        .collect();
    pack_component_layouts(layouts, edges)
}

fn candidate_content_bounds(candidate: &Candidate) -> Rect {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include = |p: Pt| {
        min_x = min_x.min(p.0);
        max_x = max_x.max(p.0);
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    };
    for b in &candidate.boxes {
        include((b.x, b.y));
        include((b.right(), b.bottom()));
    }
    for route in &candidate.routes {
        for &p in route {
            include(p);
        }
    }
    for labels in &candidate.labels {
        for label in labels.iter().flatten() {
            include((label.x, label.y));
            include((label.right(), label.bottom()));
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
    }
    Rect {
        x: min_x,
        y: min_y,
        w: (max_x - min_x).max(0.0),
        h: (max_y - min_y).max(0.0),
    }
}

fn component_orderings(layouts: &[ComponentLayout]) -> Vec<Vec<usize>> {
    let count = layouts.len();
    let mut orders = Vec::new();
    let mut push = |order: Vec<usize>| {
        if !orders.contains(&order) {
            orders.push(order);
        }
    };
    let mut by_height: Vec<usize> = (0..count).collect();
    by_height.sort_by(|&a, &b| {
        layouts[b]
            .bounds
            .h
            .total_cmp(&layouts[a].bounds.h)
            .then_with(|| a.cmp(&b))
    });
    push(by_height);
    let mut by_width: Vec<usize> = (0..count).collect();
    by_width.sort_by(|&a, &b| {
        layouts[b]
            .bounds
            .w
            .total_cmp(&layouts[a].bounds.w)
            .then_with(|| a.cmp(&b))
    });
    push(by_width);
    let mut by_area: Vec<usize> = (0..count).collect();
    by_area.sort_by(|&a, &b| {
        let area_a = layouts[a].bounds.w * layouts[a].bounds.h;
        let area_b = layouts[b].bounds.w * layouts[b].bounds.h;
        area_b.total_cmp(&area_a).then_with(|| a.cmp(&b))
    });
    push(by_area);
    push((0..count).collect());
    orders
}

fn shelf_pack(
    order: &[usize],
    layouts: &[ComponentLayout],
    width_limit: f64,
) -> (Vec<(f64, f64)>, f64, f64) {
    let count = layouts.len();
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut row_widths: Vec<f64> = Vec::new();
    for &idx in order {
        let w = layouts[idx].bounds.w;
        let mut placed = false;
        for r in 0..rows.len() {
            let needed = if rows[r].is_empty() {
                w
            } else {
                row_widths[r] + IDEAL_GAP_SIZE + w
            };
            if needed <= width_limit + EPS {
                rows[r].push(idx);
                row_widths[r] = needed;
                placed = true;
                break;
            }
        }
        if !placed {
            rows.push(vec![idx]);
            row_widths.push(w);
        }
    }
    let max_row_w = row_widths.iter().copied().fold(0.0f64, f64::max);
    let mut positions = vec![(0.0, 0.0); count];
    let mut y = CONTAINER_PADDING;
    for (r, row) in rows.iter().enumerate() {
        let row_h = row
            .iter()
            .map(|&idx| layouts[idx].bounds.h)
            .fold(0.0f64, f64::max);
        let mut x = CONTAINER_PADDING;
        for &idx in row {
            positions[idx] = (x, y);
            x += layouts[idx].bounds.w + IDEAL_GAP_SIZE;
        }
        y += row_h;
        if r + 1 < rows.len() {
            y += IDEAL_GAP_SIZE;
        }
    }
    let frame_w = max_row_w + 2.0 * CONTAINER_PADDING;
    let frame_h = y + CONTAINER_PADDING;
    (positions, frame_w, frame_h)
}

/// TALA-style footprint score with an aspect target near 1.0: area is primary
/// and extreme landscape/portrait ratios get a smooth log-slope plus squared
/// excess penalty so disconnected packing prefers compact near-square frames.
fn packing_footprint_score(w: f64, h: f64) -> f64 {
    if !w.is_finite() || !h.is_finite() || w < 0.0 || h < 0.0 {
        return f64::INFINITY;
    }
    if w == 0.0 || h == 0.0 {
        return w + h;
    }
    let area = w * h;
    let ratio = w / h;
    let d = (ratio / PACK_FOOTPRINT_TARGET).ln();
    let extreme = ratio.max(1.0 / ratio);
    let excess = (extreme - PACK_FREE_ASPECT).max(0.0);
    area * (1.0 + PACK_GENTLE_SLOPE * d.abs() + PACK_EXCESS_WEIGHT * excess * excess)
}

fn rescale_packed_geometry(
    boxes: &mut [Rect],
    routes: &mut [Vec<Pt>],
    labels: &mut [EdgeLabelRects],
) {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include = |p: Pt| {
        min_x = min_x.min(p.0);
        max_x = max_x.max(p.0);
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    };
    for b in boxes.iter() {
        include((b.x, b.y));
        include((b.right(), b.bottom()));
    }
    for route in routes.iter() {
        for &p in route {
            include(p);
        }
    }
    for labels in labels.iter() {
        for label in labels.iter().flatten() {
            include((label.x, label.y));
            include((label.right(), label.bottom()));
        }
    }
    if !min_x.is_finite() {
        return;
    }
    let dx = -(min_x + max_x) / 2.0;
    let dy = -(min_y + max_y) / 2.0;
    for b in boxes.iter_mut() {
        b.x += dx;
        b.y += dy;
    }
    for route in routes.iter_mut() {
        for p in route.iter_mut() {
            p.0 += dx;
            p.1 += dy;
        }
    }
    for labels in labels.iter_mut() {
        for label in labels.iter_mut().flatten() {
            label.x += dx;
            label.y += dy;
        }
    }
}

fn pack_component_layouts(layouts: Vec<ComponentLayout>, edges: &[EdgeSpec]) -> Candidate {
    let count = layouts.len();
    let orders = component_orderings(&layouts);
    let total_area: f64 = layouts
        .iter()
        .map(|l| (l.bounds.w + IDEAL_GAP_SIZE) * (l.bounds.h + IDEAL_GAP_SIZE))
        .sum::<f64>()
        .max(1.0);
    let base = total_area.sqrt();
    let mut best: Option<(f64, Vec<(f64, f64)>)> = None;
    for order in &orders {
        for &aspect in &PACK_ASPECT_TARGETS {
            for &factor in &PACK_WIDTH_FACTORS {
                let limit = base * aspect.sqrt() * factor;
                let (positions, frame_w, frame_h) = shelf_pack(order, &layouts, limit);
                let footprint = packing_footprint_score(frame_w, frame_h);
                let better = match &best {
                    None => true,
                    Some((current, _)) => footprint < *current - 1e-9,
                };
                if better {
                    best = Some((footprint, positions));
                }
            }
        }
    }
    let positions = best
        .map(|(_, positions)| positions)
        .unwrap_or_else(|| vec![(0.0, 0.0); count]);
    let n_nodes: usize = layouts.iter().map(|l| l.nodes.len()).sum();
    let mut boxes = vec![
        Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        n_nodes
    ];
    let mut routes: Vec<Vec<Pt>> = vec![Vec::new(); edges.len()];
    let mut labels: Vec<EdgeLabelRects> = vec![[None; 4]; edges.len()];
    for (ci, layout) in layouts.iter().enumerate() {
        let (target_x, target_y) = positions[ci];
        let dx = target_x - layout.bounds.x;
        let dy = target_y - layout.bounds.y;
        for (li, &global) in layout.nodes.iter().enumerate() {
            let b = layout.candidate.boxes[li];
            boxes[global] = Rect {
                x: b.x + dx,
                y: b.y + dy,
                w: b.w,
                h: b.h,
            };
        }
        for (k, &slot) in layout.edge_slots.iter().enumerate() {
            routes[slot] = layout.candidate.routes[k]
                .iter()
                .map(|&(x, y)| (x + dx, y + dy))
                .collect();
            let mut moved = [None; 4];
            for (kind, rect) in layout.candidate.labels[k].iter().enumerate() {
                moved[kind] = rect.map(|l| Rect {
                    x: l.x + dx,
                    y: l.y + dy,
                    w: l.w,
                    h: l.h,
                });
            }
            labels[slot] = moved;
        }
    }
    rescale_packed_geometry(&mut boxes, &mut routes, &mut labels);
    let score = score_candidate(&boxes, &routes, &labels, edges);
    Candidate {
        boxes,
        routes,
        labels,
        score,
    }
}

fn normalize_boxes(boxes: &mut [Rect]) {
    if boxes.is_empty() {
        return;
    }
    let bx = boxes.iter().map(|b| b.x).fold(f64::INFINITY, f64::min);
    let by = boxes.iter().map(|b| b.y).fold(f64::INFINITY, f64::min);
    for b in boxes {
        b.x -= bx;
        b.y -= by;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

fn named_rgba(name: &str) -> Option<Rgba> {
    let rgba = match name.trim().to_ascii_lowercase().as_str() {
        "transparent" | "none" => Rgba {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        },
        "white" => Rgba {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        },
        "black" => Rgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        "red" => Rgba {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        },
        "green" => Rgba {
            r: 0,
            g: 128,
            b: 0,
            a: 255,
        },
        "blue" => Rgba {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
        },
        "yellow" => Rgba {
            r: 255,
            g: 255,
            b: 0,
            a: 255,
        },
        "gray" | "grey" => Rgba {
            r: 128,
            g: 128,
            b: 128,
            a: 255,
        },
        "lightgray" | "lightgrey" => Rgba {
            r: 211,
            g: 211,
            b: 211,
            a: 255,
        },
        _ => return None,
    };
    Some(rgba)
}

fn parse_solid_rgba(raw: &str) -> Option<Rgba> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| c.to_digit(16).map(|v| v as u8))
            .collect::<Option<Vec<u8>>>()?;
        return match digits.len() {
            3 => Some(Rgba {
                r: digits[0] * 17,
                g: digits[1] * 17,
                b: digits[2] * 17,
                a: 255,
            }),
            4 => Some(Rgba {
                r: digits[0] * 17,
                g: digits[1] * 17,
                b: digits[2] * 17,
                a: digits[3] * 17,
            }),
            6 => Some(Rgba {
                r: digits[0] * 16 + digits[1],
                g: digits[2] * 16 + digits[3],
                b: digits[4] * 16 + digits[5],
                a: 255,
            }),
            8 => Some(Rgba {
                r: digits[0] * 16 + digits[1],
                g: digits[2] * 16 + digits[3],
                b: digits[4] * 16 + digits[5],
                a: digits[6] * 16 + digits[7],
            }),
            _ => None,
        };
    }
    named_rgba(s)
}

fn label_channel_for_graph(
    g: &Graph,
    path: &[usize],
) -> Option<crate::cgraph::model::RenderChannel> {
    let sub = g.subgraph(path);
    let get = |name: &str| -> Option<&str> { sub.attrs.graph.get(name) };
    let mut channel =
        crate::layout::channel_from_attrs(get("opacity"), get("style"), get("visible"));
    let label_opacity = get("label-opacity")
        .or_else(|| get("tala-label-opacity"))
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.0, 1.0));
    if let Some(lo) = label_opacity {
        let prev = channel.and_then(|c| c.opacity).unwrap_or(1.0);
        let c = channel.get_or_insert(crate::cgraph::model::RenderChannel {
            opacity: None,
            visible: None,
        });
        c.opacity = Some((prev * lo).clamp(0.0, 1.0));
    }
    let font_hidden = get("fontcolor").is_some_and(|c| paint_alpha_range(Some(c)).1 == 0);
    let label_hidden = get("visible")
        .map(|v| !crate::common::map_bool(v.trim()))
        .unwrap_or(false)
        || font_hidden
        || get("style").is_some_and(|s| {
            s.split(',').any(|w| {
                let w = w.trim();
                w == "invis" || w == "invisible"
            })
        });
    if label_hidden {
        let prev = channel.and_then(|c| c.opacity);
        channel = Some(crate::cgraph::model::RenderChannel {
            opacity: prev,
            visible: Some(false),
        });
    }
    channel
}

fn paint_alpha_range(raw: Option<&str>) -> (u8, u8) {
    let Some(raw) = raw else {
        return (255, 255);
    };
    let trim = raw.trim();
    if trim.is_empty() {
        return (255, 255);
    }
    if trim.contains(':') {
        let mut low = 255u8;
        let mut high = 0u8;
        for stop in trim.split(':') {
            let color = stop.split(';').next().unwrap_or(stop);
            match parse_solid_rgba(color) {
                Some(c) => {
                    low = low.min(c.a);
                    high = high.max(c.a);
                }
                None => {
                    high = 255;
                }
            }
        }
        return if high == 0 { (0, 0) } else { (low, high) };
    }
    match parse_solid_rgba(trim) {
        Some(c) => (c.a, c.a),
        None => (255, 255),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BgPaint {
    Transparent,
    Opaque(Rgba),
    Complex,
}

fn background_paint(g: &Graph, path: &[usize]) -> BgPaint {
    let attr = |name: &str| -> Option<&str> {
        if path.is_empty() {
            g.subgraph(path)
                .attrs
                .own
                .get(name)
                .or_else(|| g.subgraph(path).attrs.graph.get(name))
        } else {
            explicit_graph_attr(g, path, name)
        }
    };
    let raw = attr("bgcolor").or_else(|| {
        let style = attr("style").unwrap_or("");
        let filled = style
            .split(',')
            .any(|w| w.trim().eq_ignore_ascii_case("filled"));
        if filled { attr("fillcolor") } else { None }
    });
    let Some(raw) = raw else {
        return BgPaint::Transparent;
    };
    if raw.contains(':') {
        return BgPaint::Complex;
    }
    match parse_solid_rgba(raw) {
        None => BgPaint::Complex,
        Some(c) if c.a == 0 => BgPaint::Transparent,
        Some(c) if c.a == 255 => BgPaint::Opaque(c),
        Some(_) => BgPaint::Complex,
    }
}

fn matching_background(
    g: &Graph,
    local: usize,
    clusters: Option<&[ClusterInfo]>,
    fill: Rgba,
) -> bool {
    if fill.a != 255 {
        return false;
    }
    if let Some(clusters) = clusters {
        let mut chain: Vec<usize> = clusters
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.path.is_empty() && c.all_nodes.contains(&local))
            .map(|(i, _)| i)
            .collect();
        chain.sort_by_key(|&ci| std::cmp::Reverse(clusters[ci].path.len()));
        for ci in chain {
            match background_paint(g, &clusters[ci].path) {
                BgPaint::Transparent => continue,
                BgPaint::Opaque(c) => return c == fill,
                BgPaint::Complex => return false,
            }
        }
    }
    matches!(background_paint(g, &[]), BgPaint::Opaque(c) if c == fill)
}

fn edge_is_paint_hidden(g: &Graph, ei: usize) -> bool {
    let Some(edge) = g.edges.get(ei) else {
        return false;
    };
    let style = edge.attrs.get("style").unwrap_or("").to_ascii_lowercase();
    if style.split(',').any(|w| {
        let w = w.trim();
        w == "invis" || w == "invisible"
    }) {
        return true;
    }
    if edge
        .attrs
        .get("opacity")
        .and_then(parse_f64_attr)
        .is_some_and(|v| v <= 0.0)
    {
        return true;
    }
    paint_alpha_range(edge.attrs.get("color")).1 == 0
}

fn cluster_paint_hidden(g: &Graph, path: &[usize]) -> bool {
    let sub = g.subgraph(path);
    let get = |name: &str| -> Option<&str> { sub.attrs.graph.get(name) };
    let style = get("style").unwrap_or("").to_ascii_lowercase();
    let words: Vec<&str> = style.split(',').map(str::trim).collect();
    if words.iter().any(|w| *w == "invis" || *w == "invisible") {
        return true;
    }
    if get("opacity")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .is_some_and(|v| v <= 0.0)
    {
        return true;
    }
    if get("visible").is_some_and(|v| !crate::common::map_bool(v.trim())) {
        return true;
    }
    let stroke_clear = paint_alpha_range(get("color").or_else(|| get("pencolor"))).1 == 0;
    let fill_clear = !words.contains(&"filled") || paint_alpha_range(get("fillcolor")).1 == 0;
    let label_clear = get("label").is_none_or(|v| v.trim().is_empty());
    stroke_clear && fill_clear && label_clear
}

/// Deterministic talapaint-style visibility pass: an unpainted body-only
/// object, a body whose fill/outline match its enclosing painted background,
/// or a fully hidden object may be ignored by routing.  Visible edges are
/// simplified to shorter orthogonal straight/L routes when the only obstacles
/// in the way are such ignored objects; all other geometry is preserved.
fn paint_visibility_postprocess(
    g: &Graph,
    nlist: &[usize],
    boxes: &[Rect],
    routes: &mut [Vec<Pt>],
    edges: &[EdgeSpec],
    clusters: Option<&[ClusterInfo]>,
    cluster_boxes: Option<&[Rect]>,
) -> bool {
    let n_nodes = boxes.len();
    let mut has_edges = vec![false; n_nodes];
    for e in edges {
        if e.u < n_nodes {
            has_edges[e.u] = true;
        }
        if e.v < n_nodes {
            has_edges[e.v] = true;
        }
    }
    let mut ignored = vec![false; n_nodes];
    for local in 0..n_nodes {
        let Some(&gid) = nlist.get(local) else {
            continue;
        };
        let node = g.node(gid);
        let _ = gid;
        let style = node.attrs.get("style").unwrap_or("").to_ascii_lowercase();
        let words: Vec<&str> = style.split(',').map(str::trim).collect();
        let invis = words.iter().any(|w| *w == "invis" || *w == "invisible");
        let filled = words.contains(&"filled");
        let pattern = words
            .iter()
            .any(|w| *w == "striped" || *w == "wedged" || *w == "pattern")
            || node
                .attrs
                .get("fillpattern")
                .or_else(|| node.attrs.get("tala-fill-pattern"))
                .is_some_and(|v| {
                    let v = v.trim();
                    !v.is_empty() && !v.eq_ignore_ascii_case("none")
                });
        let fill = if invis {
            (0u8, 0u8)
        } else if filled {
            paint_alpha_range(Some(node.attrs.get("fillcolor").unwrap_or("lightgrey")))
        } else {
            (0u8, 0u8)
        };
        let penwidth_zero = node
            .attrs
            .get("penwidth")
            .and_then(parse_f64_attr)
            .is_some_and(|v| v <= 0.0);
        let outline_invisible = invis
            || penwidth_zero
            || paint_alpha_range(Some(node.attrs.get("color").unwrap_or("black"))).1 == 0;
        let label_visible = if invis {
            false
        } else {
            {
                let raw = match node.attrs.get("label") {
                    Some(l) => l,
                    None => g.node_name(gid),
                };
                !raw.trim().is_empty()
                    && paint_alpha_range(Some(node.attrs.get("fontcolor").unwrap_or("black"))).1 > 0
            }
        };
        let non_body_visual = node
            .attrs
            .get("image")
            .is_some_and(|v| !v.trim().is_empty())
            || node.attrs.get("icon").is_some_and(|v| !v.trim().is_empty())
            || node
                .attrs
                .get("shape")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("image"))
            || node_bool_attr(g, gid, "tala-nonbody");
        let body_only = !label_visible && !non_body_visual;
        let unpainted_body = fill.1 == 0 && outline_invisible && !pattern;
        let opacity = node
            .attrs
            .get("opacity")
            .and_then(parse_f64_attr)
            .unwrap_or(1.0);
        let hidden = invis
            || opacity <= 0.0
            || (fill.1 == 0 && outline_invisible && !label_visible && !non_body_visual);
        let solid_fill = if filled && !node.attrs.get("fillcolor").is_some_and(|v| v.contains(':'))
        {
            parse_solid_rgba(node.attrs.get("fillcolor").unwrap_or("lightgrey"))
        } else {
            None
        };
        let stroke_solid = parse_solid_rgba(node.attrs.get("color").unwrap_or("black"));
        let camouflaged = body_only
            && !has_edges[local]
            && !pattern
            && opacity >= 1.0
            && !words.iter().any(|w| *w == "shadow" || *w == "doubleborder")
            && solid_fill.is_some_and(|fill_c| {
                fill_c.a == 255
                    && (outline_invisible || stroke_solid.is_some_and(|s| s == fill_c))
                    && matching_background(g, local, clusters, fill_c)
            });
        let spacer = body_only && (unpainted_body || camouflaged);
        ignored[local] = hidden || spacer;
    }
    if !ignored.iter().any(|&b| b) {
        return false;
    }
    let visible_cluster_frames: Vec<Rect> = match (clusters, cluster_boxes) {
        (Some(clusters), Some(cbs)) => clusters
            .iter()
            .enumerate()
            .filter(|(ci, c)| cbs.get(*ci).is_some() && !cluster_paint_hidden(g, &c.path))
            .filter_map(|(ci, _)| cbs.get(ci).copied())
            .collect(),
        _ => Vec::new(),
    };
    let visible_clear = |pts: &[Pt], u: usize, v: usize| -> bool {
        let endpoint_centers = [
            (boxes[u].cx(), boxes[u].cy()),
            (boxes[v].cx(), boxes[v].cy()),
        ];
        let frames: Vec<Rect> = visible_cluster_frames
            .iter()
            .filter(|frame| {
                !endpoint_centers.iter().any(|&c| {
                    c.0 >= frame.x - EPS
                        && c.0 <= frame.right() + EPS
                        && c.1 >= frame.y - EPS
                        && c.1 <= frame.bottom() + EPS
                })
            })
            .copied()
            .collect();
        pts.windows(2).all(|seg| {
            boxes.iter().enumerate().all(|(ni, b)| {
                if ignored[ni] || ni == u || ni == v {
                    return true;
                }
                !segment_enters_box(seg[0], seg[1], &b.inflated(MIN_ROUTE_NODE_CLEARANCE))
            }) && frames
                .iter()
                .all(|frame| !segment_enters_box(seg[0], seg[1], frame))
        })
    };
    let mut changed = false;
    for (ei, route) in routes.iter_mut().enumerate() {
        let Some(edge) = edges.get(ei) else {
            continue;
        };
        if edge.u == edge.v
            || route.len() < 2
            || edge.u >= n_nodes
            || edge.v >= n_nodes
            || ignored[edge.u]
            || ignored[edge.v]
            || edge_is_paint_hidden(g, edge.global)
        {
            continue;
        }
        let first = route[0];
        let last = *route.last().unwrap();
        let old_len = route_length(route);
        let mut candidates: Vec<Vec<Pt>> = Vec::new();
        if (first.0 - last.0).abs() < EPS || (first.1 - last.1).abs() < EPS {
            candidates.push(vec![first, last]);
        }
        for mid in [(last.0, first.1), (first.0, last.1)] {
            let cand = simplify_polyline(vec![first, mid, last]);
            if cand.len() >= 2 {
                candidates.push(cand);
            }
        }
        let mut best: Option<Vec<Pt>> = None;
        for cand in candidates {
            let len = route_length(&cand);
            if len >= old_len - EPS {
                continue;
            }
            if !visible_clear(&cand, edge.u, edge.v) {
                continue;
            }
            let better = match &best {
                None => true,
                Some(b) => {
                    len < route_length(b) - EPS
                        || ((len - route_length(b)).abs() <= EPS && points_lex_less(&cand, b))
                }
            };
            if better {
                best = Some(cand);
            }
        }
        if let Some(cand) = best {
            *route = cand;
            changed = true;
        }
    }
    changed
}

struct ExportPrev {
    nodes: Vec<(usize, Pt)>,
    node_boxes: Vec<(usize, ((f64, f64), (f64, f64)))>,
    edges: Vec<(usize, Vec<Pt>)>,
    edge_labels: Vec<(usize, [Option<Pt>; 4])>,
    clusters: Vec<(Vec<usize>, ((f64, f64), (f64, f64)))>,
    cluster_labels: Vec<(Vec<usize>, Option<Pt>)>,
    direction: Direction,
    seeds: String,
}

fn apply_export_previous(g: &mut Graph, exp: &ExportPrev) {
    for &(gid, p) in &exp.nodes {
        let x_in = p.0 / POINTS_PER_INCH;
        let y_in = p.1 / POINTS_PER_INCH;
        g.node_mut(gid).attrs.set("pos", &format!("{x_in},{y_in}"));
    }
    for (gid, bb) in &exp.node_boxes {
        g.node_mut(*gid).attrs.set(
            "tala-prev-box",
            &format!("{},{},{},{}", bb.0.0, bb.0.1, bb.1.0, bb.1.1),
        );
    }
    for (ei, pts) in &exp.edges {
        if pts.len() < 2 {
            continue;
        }
        let mut parts = Vec::with_capacity(pts.len());
        for p in pts {
            parts.push(format!("{},{}", p.0, p.1));
        }
        if let Some(edge) = g.edges.get_mut(*ei) {
            edge.attrs.set("tala-prev-route", &parts.join(" "));
        }
    }
    for (ei, labels) in &exp.edge_labels {
        let names = [
            "tala-prev-label",
            "tala-prev-xlabel",
            "tala-prev-head-label",
            "tala-prev-tail-label",
        ];
        if let Some(edge) = g.edges.get_mut(*ei) {
            for (port, name) in names.iter().enumerate() {
                match labels[port] {
                    Some(p) => {
                        edge.attrs.set(name, &format!("{},{}", p.0, p.1));
                    }
                    None if edge.attrs.get(name).is_some() => {
                        edge.attrs.set(name, "");
                    }
                    None => {}
                }
            }
        }
    }
    for (path, (lo, hi)) in &exp.clusters {
        if path.is_empty() {
            continue;
        }
        g.subgraph_mut(path).attrs.own.set(
            "tala-prev-box",
            &format!("{},{},{},{}", lo.0, lo.1, hi.0, hi.1),
        );
    }
    for (path, label) in &exp.cluster_labels {
        if path.is_empty() {
            continue;
        }
        let sub = g.subgraph_mut(path);
        match label {
            Some(p) => sub
                .attrs
                .own
                .set("tala-prev-label", &format!("{},{}", p.0, p.1)),
            None if sub.attrs.own.get("tala-prev-label").is_some() => {
                sub.attrs.own.set("tala-prev-label", "");
            }
            None => {}
        }
    }
    let root = g.subgraph_mut(&[]);
    root.attrs
        .own
        .set("tala-prev-direction", exp.direction.as_str());
    root.attrs.own.set("tala-prev-seeds", &exp.seeds);
}

fn export_node_boxes(
    export_pt: impl Fn(Pt) -> Pt,
    boxes: &[Rect],
    nlist: &[usize],
) -> Vec<(usize, ((f64, f64), (f64, f64)))> {
    let mut out = Vec::with_capacity(boxes.len());
    for (i, b) in boxes.iter().enumerate() {
        if let Some(&gid) = nlist.get(i) {
            let c = export_pt((b.cx(), b.cy()));
            out.push((
                gid,
                (
                    (c.0 - b.w / 2.0, c.1 - b.h / 2.0),
                    (c.0 + b.w / 2.0, c.1 + b.h / 2.0),
                ),
            ));
        }
    }
    out
}

fn export_edge_labels(
    export_pt: impl Fn(Pt) -> Pt,
    labels: &[EdgeLabelRects],
    edges: &[EdgeSpec],
) -> Vec<(usize, [Option<Pt>; 4])> {
    let mut out = Vec::new();
    for (li, edge) in edges.iter().enumerate() {
        let Some(edge_labels) = labels.get(li) else {
            continue;
        };
        let mut arr: [Option<Pt>; 4] = [None; 4];
        for kind in LABEL_KINDS {
            if let Some(label) = edge_labels[kind.index()] {
                arr[kind.index()] = Some(export_pt((label.cx(), label.cy())));
            }
        }
        if arr.iter().any(Option::is_some) {
            out.push((edge.global, arr));
        }
    }
    out
}

fn export_cluster_labels(
    export_pt: impl Fn(Pt) -> Pt,
    clusters: &[ClusterInfo],
    cluster_boxes: &[Rect],
) -> Vec<(Vec<usize>, Option<Pt>)> {
    let mut out = Vec::with_capacity(clusters.len());
    for (ci, c) in clusters.iter().enumerate() {
        let label = match (c.label_dimen, cluster_boxes.get(ci)) {
            (Some(d), Some(cb)) => {
                let rel_y = cluster_label_rel_y(Some(d));
                Some(export_pt((cb.x + cb.w / 2.0, cb.y + rel_y)))
            }
            _ => None,
        };
        out.push((c.path.clone(), label));
    }
    out
}

/// Whether the current TALA invocation will reuse supplied previous geometry.
/// The neato scaffold skips its final translation in that case so surviving
/// boxes/routes keep their graphviz coordinates exactly on add/remove edits.
pub(crate) fn continuity_notranslate(g: &Graph) -> bool {
    let options = TalaOptions::parse(g);
    if !options.continuity {
        return false;
    }
    let direction = Direction::from_graph(g);
    let Ok(seeds) = parse_seeds(g.attr(&[], AttrCat::Graph, "tala-seeds")) else {
        return false;
    };
    if !continuity_eligible(g, direction, &seeds) {
        return false;
    }
    g.iter_nodes()
        .any(|(id, _)| parse_node_prev_pos(g, id).is_some())
}

fn graph_has_layout_marker(g: &Graph) -> bool {
    fn marked(g: &Graph, path: &[usize]) -> bool {
        let own = &g.subgraph(path).attrs.own;
        if own_bool_attr(g, path, "tala-grid").unwrap_or(false)
            || own_bool_attr(g, path, "tala-sequence").unwrap_or(false)
        {
            return true;
        }
        for name in ["layout", "tala-layout"] {
            if own.get(name).is_some_and(|v| {
                let v = v.trim();
                v.eq_ignore_ascii_case("grid") || v.eq_ignore_ascii_case("sequence")
            }) {
                return true;
            }
        }
        for i in 0..g.subgraph(path).subgraphs.len() {
            let mut child = path.to_vec();
            child.push(i);
            if marked(g, &child) {
                return true;
            }
        }
        false
    }
    if marked(g, &[]) {
        return true;
    }
    g.iter_nodes().any(|(id, node)| {
        for name in ["layout", "tala-layout"] {
            if node.attrs.get(name).is_some_and(|v| {
                let v = v.trim();
                v.eq_ignore_ascii_case("grid") || v.eq_ignore_ascii_case("sequence")
            }) {
                return true;
            }
        }
        node_bool_attr(g, id, "tala-grid") || node_bool_attr(g, id, "tala-sequence")
    })
}

struct ContinuityGeometry {
    prev_boxes: Vec<Option<Rect>>,
    prev_present: Vec<bool>,
    routes: Vec<Option<Vec<Pt>>>,
}

fn collect_continuity(
    g: &Graph,
    nlist: &[usize],
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
) -> ContinuityGeometry {
    let mut prev_boxes = Vec::with_capacity(nlist.len());
    let mut prev_present = Vec::with_capacity(nlist.len());
    for (local, spec) in node_specs.iter().enumerate() {
        let parsed = nlist
            .get(local)
            .and_then(|&gid| parse_node_prev_pos(g, gid))
            .map(|((xi, yi), _)| {
                let x = xi * POINTS_PER_INCH;
                let y = yi * POINTS_PER_INCH;
                Rect {
                    x: x - spec.w / 2.0,
                    y: -y - spec.h / 2.0,
                    w: spec.w,
                    h: spec.h,
                }
            });
        prev_present.push(parsed.is_some());
        prev_boxes.push(parsed);
    }
    let routes = edges
        .iter()
        .map(|e| {
            parse_edge_prev_route(g, e.global)
                .map(|pts| pts.into_iter().map(|(x, y)| (x, -y)).collect())
        })
        .collect();
    ContinuityGeometry {
        prev_boxes,
        prev_present,
        routes,
    }
}

fn continuity_eligible(g: &Graph, direction: Direction, seeds: &[i64]) -> bool {
    if graph_has_layout_marker(g) {
        return false;
    }
    if let Some(raw) = g.attr(&[], AttrCat::Graph, "tala-prev-direction") {
        match Direction::parse(raw) {
            Some(prev) if prev == direction => {}
            _ => return false,
        }
    }
    if let Some(raw) = g.attr(&[], AttrCat::Graph, "tala-prev-seeds") {
        match parse_seeds(Some(raw)) {
            Ok(prev) if prev == seeds => {}
            _ => return false,
        }
    }
    true
}

fn flow_vec(direction: Direction) -> Pt {
    match direction {
        Direction::Down => (0.0, 1.0),
        Direction::Up => (0.0, -1.0),
        Direction::Right => (1.0, 0.0),
        Direction::Left => (-1.0, 0.0),
    }
}

fn place_new_continuity_node(
    local: usize,
    boxes: &mut [Option<Rect>],
    specs: &[NodeSpec],
    edges: &[EdgeSpec],
    direction: Direction,
) -> Rect {
    let spec = specs[local];
    let flow = flow_vec(direction);
    let vertical = direction.vertical();
    let extent_along = |r: &Rect| if vertical { r.h } else { r.w };
    let cross_size = if vertical { spec.w } else { spec.h };
    let mut neighbor: Option<(usize, f64)> = None;
    for e in edges {
        if e.u == local && e.v != local && boxes.get(e.v).is_some_and(Option::is_some) {
            neighbor = Some((e.v, -1.0));
            break;
        }
        if e.v == local && e.u != local && boxes.get(e.u).is_some_and(Option::is_some) {
            neighbor = Some((e.u, 1.0));
            break;
        }
    }
    let overlaps_any = |cand: &Rect, boxes: &[Option<Rect>]| {
        boxes
            .iter()
            .flatten()
            .any(|existing| cand.overlaps(existing))
    };
    let place_at = |center: Pt| -> Rect {
        Rect {
            x: center.0 - spec.w / 2.0,
            y: center.1 - spec.h / 2.0,
            w: spec.w,
            h: spec.h,
        }
    };
    let new_extent = extent_along(&spec_rect(&spec));
    if let Some((nb, sign)) = neighbor {
        let nbox = boxes[nb].unwrap();
        let base_along = if vertical { nbox.cy() } else { nbox.cx() };
        let base_cross = if vertical { nbox.cx() } else { nbox.cy() };
        let step_along = extent_along(&nbox) / 2.0 + new_extent / 2.0 + CONNECTED_NODE_GAP;
        let cross_step = cross_size + NODE_GAP;
        let offsets = [
            0.0,
            cross_step,
            -cross_step,
            2.0 * cross_step,
            -2.0 * cross_step,
        ];
        let axis = flow_axis(flow, vertical);
        for expansion in 0..6 {
            let along = base_along
                + sign * axis * (step_along + expansion as f64 * (new_extent + CONNECTED_NODE_GAP));
            for &off in &offsets {
                let cross = base_cross + off;
                let center = if vertical {
                    (cross, along)
                } else {
                    (along, cross)
                };
                let cand = place_at(center);
                if !overlaps_any(&cand, boxes) {
                    return cand;
                }
            }
        }
    }
    let placed: Vec<Rect> = boxes.iter().flatten().copied().collect();
    let (min_x, max_x, min_y, max_y) = if placed.is_empty() {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (
            placed.iter().map(|r| r.x).fold(f64::INFINITY, f64::min),
            placed
                .iter()
                .map(|r| r.right())
                .fold(f64::NEG_INFINITY, f64::max),
            placed.iter().map(|r| r.y).fold(f64::INFINITY, f64::min),
            placed
                .iter()
                .map(|r| r.bottom())
                .fold(f64::NEG_INFINITY, f64::max),
        )
    };
    let axis = flow_axis(flow, vertical);
    let mut center = if vertical {
        ((min_x + max_x) / 2.0, max_y)
    } else {
        (max_x, (min_y + max_y) / 2.0)
    };
    let half_along = new_extent / 2.0;
    for expansion in 0..16 {
        let extra = expansion as f64 * (new_extent + CONNECTED_NODE_GAP);
        if vertical {
            center.1 = if axis >= 0.0 {
                max_y + CONNECTED_NODE_GAP + half_along + extra
            } else {
                min_y - CONNECTED_NODE_GAP - half_along - extra
            };
        } else {
            center.0 = if axis >= 0.0 {
                max_x + CONNECTED_NODE_GAP + half_along + extra
            } else {
                min_x - CONNECTED_NODE_GAP - half_along - extra
            };
        }
        let cand = place_at(center);
        if !overlaps_any(&cand, boxes) {
            return cand;
        }
    }
    place_at(center)
}

fn spec_rect(spec: &NodeSpec) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        w: spec.w,
        h: spec.h,
    }
}

fn flow_axis(flow: Pt, vertical: bool) -> f64 {
    if vertical { flow.1 } else { flow.0 }
}

fn resolve_continuity_boxes(
    geo: &ContinuityGeometry,
    specs: &[NodeSpec],
    edges: &[EdgeSpec],
    direction: Direction,
) -> Vec<Rect> {
    let mut boxes = geo.prev_boxes.clone();
    for local in 0..boxes.len() {
        if boxes[local].is_none() {
            let rect = place_new_continuity_node(local, &mut boxes, specs, edges, direction);
            boxes[local] = Some(rect);
        }
    }
    boxes.into_iter().map(|b| b.unwrap()).collect()
}

fn continuity_cluster_boxes(
    g: &Graph,
    clusters: &[ClusterInfo],
    boxes: &[Rect],
    hints: Option<&NestedHints>,
) -> Vec<Rect> {
    let mut out = vec![
        Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        clusters.len()
    ];
    for ci in (0..clusters.len()).rev() {
        let c = &clusters[ci];
        let host = hints.and_then(|h| h.host(ci));
        let mut content: Vec<Rect> = Vec::new();
        for &local in &c.direct_nodes {
            if let Some(r) = boxes.get(local) {
                content.push(*r);
            }
        }
        for &ch in &c.children {
            content.push(out[ch]);
        }
        let required = if content.is_empty() {
            let (width, height, _pad) = cluster_frame(0.0, 0.0, c.label_dimen, host);
            Rect {
                x: 0.0,
                y: 0.0,
                w: width,
                h: height,
            }
        } else {
            let min_x = content.iter().map(|r| r.x).fold(f64::INFINITY, f64::min);
            let max_x = content
                .iter()
                .map(|r| r.right())
                .fold(f64::NEG_INFINITY, f64::max);
            let min_y = content.iter().map(|r| r.y).fold(f64::INFINITY, f64::min);
            let max_y = content
                .iter()
                .map(|r| r.bottom())
                .fold(f64::NEG_INFINITY, f64::max);
            let content_w = (max_x - min_x).max(0.0);
            let content_h = (max_y - min_y).max(0.0);
            let (width, height, pad_top) = cluster_frame(content_w, content_h, c.label_dimen, host);
            Rect {
                x: (min_x + max_x) / 2.0 - width / 2.0,
                y: min_y - pad_top,
                w: width,
                h: height,
            }
        };
        out[ci] = match parse_cluster_prev_box(g, &c.path) {
            Some(prev) => {
                let min_x = prev.x.min(required.x);
                let min_y = prev.y.min(required.y);
                let max_x = prev.right().max(required.right());
                let max_y = prev.bottom().max(required.bottom());
                if (min_x - prev.x).abs() <= EPS
                    && (min_y - prev.y).abs() <= EPS
                    && (max_x - prev.right()).abs() <= EPS
                    && (max_y - prev.bottom()).abs() <= EPS
                {
                    prev
                } else {
                    Rect {
                        x: min_x,
                        y: min_y,
                        w: max_x - min_x,
                        h: max_y - min_y,
                    }
                }
            }
            None => required,
        };
    }
    out
}

fn continuity_routes(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    direction: Direction,
    clusters: &[ClusterInfo],
    cluster_boxes: &[Rect],
    hints: Option<&NestedHints>,
    geo: &ContinuityGeometry,
    shapes: &[ShapeSpec],
) -> Vec<Vec<Pt>> {
    let mut routes = if clusters.is_empty() {
        route_all_edges(boxes, edges, direction, shapes)
    } else {
        route_all_edges_clustered(
            boxes,
            edges,
            direction,
            clusters,
            cluster_boxes,
            hints,
            shapes,
        )
    };
    for (ei, edge) in edges.iter().enumerate() {
        if geo.prev_present.get(edge.u).copied().unwrap_or(false)
            && geo.prev_present.get(edge.v).copied().unwrap_or(false)
        {
            if let Some(prev) = geo.routes.get(ei).and_then(|r| r.as_ref()) {
                if prev.len() >= 2 {
                    routes[ei] = prev.clone();
                }
            }
        }
    }
    routes
}

fn finish_candidate(
    boxes: Vec<Rect>,
    edges: &[EdgeSpec],
    direction: Direction,
    shapes: &[ShapeSpec],
) -> Candidate {
    let mut routes = route_all_edges(&boxes, edges, direction, shapes);
    let mut labels = place_labels(&boxes, &routes, edges);
    if edges.iter().any(|e| e.labels.iter().any(Option::is_some)) {
        detour_routes_for_labels(&boxes, edges, &mut routes, &mut labels);
    }
    let score = score_candidate(&boxes, &routes, &labels, edges);
    Candidate {
        boxes,
        routes,
        labels,
        score,
    }
}

fn flow_start(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.y } else { b.x }
}

fn flow_end(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.bottom() } else { b.right() }
}

fn cross_start(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.x } else { b.y }
}

fn cross_end(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.right() } else { b.bottom() }
}

fn cross_center(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.cx() } else { b.cy() }
}

fn cross_extent(b: &Rect, vertical: bool) -> f64 {
    if vertical { b.w } else { b.h }
}

fn set_cross_center(b: &mut Rect, vertical: bool, center: f64) {
    if vertical {
        b.x = center - b.w / 2.0;
    } else {
        b.y = center - b.h / 2.0;
    }
}

fn shift_box_flow(b: &mut Rect, vertical: bool, delta: f64) {
    if vertical {
        b.y += delta;
    } else {
        b.x += delta;
    }
}

fn shift_box_cross(b: &mut Rect, vertical: bool, delta: f64) {
    if vertical {
        b.x += delta;
    } else {
        b.y += delta;
    }
}

fn box_sane(r: &Rect) -> bool {
    r.x.is_finite()
        && r.y.is_finite()
        && r.w.is_finite()
        && r.h.is_finite()
        && r.w >= 0.0
        && r.h >= 0.0
}

/// Validate that boxes keep at least the TALA target gaps and preserve the
/// sibling order of the input placement, rank bands staying separated along
/// the flow axis.
fn boxes_valid_in_order(old: &[Rect], new: &[Rect], ranks: &[usize], vertical: bool) -> bool {
    let n = new.len();
    if old.len() != n || ranks.len() != n {
        return false;
    }
    for b in new {
        if !box_sane(b) {
            return false;
        }
    }
    for i in 0..n {
        for j in i + 1..n {
            if ranks[i] == ranks[j] {
                let i_first = {
                    let (ci, cj) = (
                        cross_center(&old[i], vertical),
                        cross_center(&old[j], vertical),
                    );
                    ci < cj - EPS || ((ci - cj).abs() <= EPS && i < j)
                };
                let separated = if i_first {
                    cross_end(&new[i], vertical) + NODE_GAP <= cross_start(&new[j], vertical) + EPS
                } else {
                    cross_end(&new[j], vertical) + NODE_GAP <= cross_start(&new[i], vertical) + EPS
                };
                if !separated {
                    return false;
                }
            } else {
                let separated = flow_end(&new[i], vertical) + CONNECTED_NODE_GAP
                    <= flow_start(&new[j], vertical) + EPS
                    || flow_end(&new[j], vertical) + CONNECTED_NODE_GAP
                        <= flow_start(&new[i], vertical) + EPS;
                if !separated {
                    return false;
                }
            }
        }
    }
    true
}

fn boxes_changed(a: &[Rect], b: &[Rect]) -> bool {
    a.iter()
        .zip(b)
        .any(|(x, y)| (x.x - y.x).abs() > 1e-9 || (x.y - y.y).abs() > 1e-9)
}

/// Collapse excessive empty gaps toward the TALA targets: `ConnectedNodeGap`
/// between adjacent rank bands along the flow axis and `NodeGap` between
/// siblings within each rank, each without changing sibling order or
/// introducing overlaps.  Rank rows are recentered after cross compaction so
/// their original symmetry/alignment axis is preserved.
fn polish_gap_normalization(boxes: &[Rect], ranks: &[usize], vertical: bool) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n == 0 {
        return next;
    }
    let rank_max = ranks.iter().copied().max().unwrap_or(0);
    let mut rank_groups: Vec<Vec<usize>> = vec![Vec::new(); rank_max + 1];
    for (u, &r) in ranks.iter().enumerate() {
        if r < rank_groups.len() {
            rank_groups[r].push(u);
        }
    }
    // Flow-axis rank bands: collapse excessive gaps to ConnectedNodeGap.
    let mut bands: Vec<(usize, f64, f64)> = Vec::new();
    for (r, group) in rank_groups.iter().enumerate() {
        if group.is_empty() {
            continue;
        }
        let start = group
            .iter()
            .map(|&u| flow_start(&next[u], vertical))
            .fold(f64::INFINITY, f64::min);
        let end = group
            .iter()
            .map(|&u| flow_end(&next[u], vertical))
            .fold(f64::NEG_INFINITY, f64::max);
        bands.push((r, start, end));
    }
    bands.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let mut prev_end: Option<f64> = None;
    for (r, start, mut end) in bands {
        if let Some(prev) = prev_end {
            let target = prev + CONNECTED_NODE_GAP;
            if start > target + EPS {
                let delta = target - start;
                for &u in &rank_groups[r] {
                    shift_box_flow(&mut next[u], vertical, delta);
                }
                end += delta;
            }
        }
        prev_end = Some(end);
    }
    // Cross-axis sibling gaps: collapse excessive gaps to NodeGap and keep
    // the rank centred around its prior cross bounding-box centre.
    for group in &rank_groups {
        if group.len() < 2 {
            continue;
        }
        let old_center = {
            let lo = group
                .iter()
                .map(|&u| cross_start(&next[u], vertical))
                .fold(f64::INFINITY, f64::min);
            let hi = group
                .iter()
                .map(|&u| cross_end(&next[u], vertical))
                .fold(f64::NEG_INFINITY, f64::max);
            (lo + hi) / 2.0
        };
        let mut ordered = group.clone();
        ordered.sort_by(|&a, &b| {
            cross_start(&next[a], vertical)
                .total_cmp(&cross_start(&next[b], vertical))
                .then_with(|| {
                    cross_center(&next[a], vertical).total_cmp(&cross_center(&next[b], vertical))
                })
                .then_with(|| a.cmp(&b))
        });
        let mut prev_edge: Option<f64> = None;
        for &u in &ordered {
            let start = cross_start(&next[u], vertical);
            if let Some(prev) = prev_edge {
                let desired = prev + NODE_GAP;
                if start > desired + EPS {
                    shift_box_cross(&mut next[u], vertical, desired - start);
                }
            }
            prev_edge = Some(cross_end(&next[u], vertical));
        }
        let new_center = {
            let lo = group
                .iter()
                .map(|&u| cross_start(&next[u], vertical))
                .fold(f64::INFINITY, f64::min);
            let hi = group
                .iter()
                .map(|&u| cross_end(&next[u], vertical))
                .fold(f64::NEG_INFINITY, f64::max);
            (lo + hi) / 2.0
        };
        let shift = old_center - new_center;
        if shift.abs() > EPS {
            for &u in group {
                shift_box_cross(&mut next[u], vertical, shift);
            }
        }
    }
    next
}

/// Normalize spacing between consecutive non-empty rank bands (parallel bands)
/// and collapse empty-rank slack; skipped rank indices or empty bands cannot
/// leave oversized empty spacing behind.
fn polish_parallel_bands(boxes: &[Rect], ranks: &[usize], vertical: bool) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n == 0 {
        return next;
    }
    let mut indices: Vec<usize> = (0..n).collect();
    indices.sort_by(|&a, &b| {
        flow_start(&next[a], vertical)
            .total_cmp(&flow_start(&next[b], vertical))
            .then_with(|| ranks[a].cmp(&ranks[b]))
            .then_with(|| a.cmp(&b))
    });
    struct Band {
        rank: usize,
        members: Vec<usize>,
        start: f64,
        end: f64,
    }
    let mut bands: Vec<Band> = Vec::new();
    for u in indices {
        let r = ranks[u];
        let start = flow_start(&next[u], vertical);
        let end = flow_end(&next[u], vertical);
        if let Some(last) = bands.last_mut() {
            if last.rank == r && (start - last.end).abs() <= EPS * 100.0 + 1e-6 {
                last.members.push(u);
                last.end = last.end.max(end);
                last.start = last.start.min(start);
                continue;
            }
        }
        bands.push(Band {
            rank: r,
            members: vec![u],
            start,
            end,
        });
    }
    let mut prev_end: Option<f64> = None;
    for band in bands {
        let mut start = band.start;
        let mut end = band.end;
        if let Some(prev) = prev_end {
            let target = prev + CONNECTED_NODE_GAP;
            if start > target + EPS {
                let delta = target - start;
                for &u in &band.members {
                    shift_box_flow(&mut next[u], vertical, delta);
                }
                start += delta;
                end += delta;
            }
        }
        let _ = start;
        prev_end = Some(end);
    }
    next
}

/// Center each parent over its direct children along the perpendicular axis
/// (bottom-up so single-child chains propagate to their root).
fn polish_axis_alignment(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    ranks: &[usize],
    vertical: bool,
) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n == 0 {
        return next;
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if edge.u == edge.v {
            continue;
        }
        if ranks[edge.v] == ranks[edge.u] + 1 && !children[edge.u].contains(&edge.v) {
            children[edge.u].push(edge.v);
        }
    }
    let max_rank = ranks.iter().copied().max().unwrap_or(0);
    for r in (0..max_rank).rev() {
        let mut rank_nodes: Vec<usize> = (0..n).filter(|&u| ranks[u] == r).collect();
        rank_nodes.sort_unstable();
        for u in rank_nodes {
            let kids = &children[u];
            if kids.is_empty() {
                continue;
            }
            let mut centers: Vec<f64> = kids
                .iter()
                .map(|&v| cross_center(&next[v], vertical))
                .collect();
            centers.sort_by(|a, b| a.total_cmp(b));
            let target = median_of(&mut centers);
            if (cross_center(&next[u], vertical) - target).abs() <= EPS {
                continue;
            }
            let mut candidate = next.clone();
            set_cross_center(&mut candidate[u], vertical, target);
            if boxes_valid_in_order(&next, &candidate, ranks, vertical) {
                next = candidate;
            }
        }
    }
    next
}

/// Make sibling edge-to-edge gaps equal within each rank, preserving order,
/// rank band and the outer span of the row.
fn polish_equidistance(boxes: &[Rect], ranks: &[usize], vertical: bool) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n < 3 {
        return next;
    }
    let rank_max = ranks.iter().copied().max().unwrap_or(0);
    for r in 0..=rank_max {
        let mut group: Vec<usize> = (0..n).filter(|&u| ranks[u] == r).collect();
        if group.len() < 3 {
            continue;
        }
        group.sort_by(|&a, &b| {
            cross_start(&next[a], vertical)
                .total_cmp(&cross_start(&next[b], vertical))
                .then_with(|| a.cmp(&b))
        });
        let first_start = cross_start(&next[group[0]], vertical);
        let last_end = cross_end(&next[*group.last().unwrap()], vertical);
        let widths: f64 = group
            .iter()
            .map(|&u| cross_extent(&next[u], vertical))
            .sum();
        let gap = ((last_end - first_start - widths) / (group.len() - 1) as f64).max(NODE_GAP);
        let mut cursor = first_start;
        let mut candidate = next.clone();
        for &u in &group {
            let w = cross_extent(&candidate[u], vertical);
            set_cross_center(&mut candidate[u], vertical, cursor + w / 2.0);
            cursor += w + gap;
        }
        if boxes_valid_in_order(&next, &candidate, ranks, vertical) {
            next = candidate;
        }
    }
    next
}

/// Snap near-aligned cross coordinates within a small tolerance (clusters of
/// cross centres up to `POLISH_SNAP_TOLERANCE` apart collapse to their mean).
fn polish_snap_alignment(boxes: &[Rect], ranks: &[usize], vertical: bool) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n < 2 {
        return next;
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        cross_center(&next[a], vertical)
            .total_cmp(&cross_center(&next[b], vertical))
            .then_with(|| a.cmp(&b))
    });
    let mut i = 0usize;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len()
            && cross_center(&next[order[j]], vertical) - cross_center(&next[order[j - 1]], vertical)
                <= POLISH_SNAP_TOLERANCE + EPS
        {
            j += 1;
        }
        if j - i >= 2 {
            let sum: f64 = order[i..j]
                .iter()
                .map(|&u| cross_center(&next[u], vertical))
                .sum();
            let target = sum / (j - i) as f64;
            let mut candidate = next.clone();
            let mut moved = false;
            for &u in &order[i..j] {
                if (cross_center(&candidate[u], vertical) - target).abs() > EPS {
                    set_cross_center(&mut candidate[u], vertical, target);
                    moved = true;
                }
            }
            if moved && boxes_valid_in_order(&next, &candidate, ranks, vertical) {
                next = candidate;
            }
        }
        i = j;
    }
    next
}

/// Probe simple mirror-symmetric sibling subtrees: siblings whose node sizes
/// and descendant subtrees match pairwise are laid out with equal edge gaps
/// mirrored around the parent's perpendicular axis.
fn polish_symmetry_probe(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    ranks: &[usize],
    vertical: bool,
) -> Vec<Rect> {
    let mut next = boxes.to_vec();
    let n = next.len();
    if n == 0 {
        return next;
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if edge.u == edge.v {
            continue;
        }
        if ranks[edge.v] == ranks[edge.u] + 1 && !children[edge.u].contains(&edge.v) {
            children[edge.u].push(edge.v);
        }
    }
    // Bottom-up subtree signatures: node dimensions + ordered-multiset of
    // child signature ids.
    let mut sig = vec![0usize; n];
    let mut sig_keys: Vec<(i64, i64, Vec<usize>)> = Vec::new();
    let max_rank = ranks.iter().copied().max().unwrap_or(0);
    for r in (0..=max_rank).rev() {
        let mut rank_nodes: Vec<usize> = (0..n).filter(|&u| ranks[u] == r).collect();
        rank_nodes.sort_unstable();
        for u in rank_nodes {
            let mut kid_sigs: Vec<usize> = children[u].iter().map(|&v| sig[v]).collect();
            kid_sigs.sort_unstable();
            let key = (
                (next[u].w * 1000.0).round() as i64,
                (next[u].h * 1000.0).round() as i64,
                kid_sigs,
            );
            let id = sig_keys.iter().position(|k| *k == key).unwrap_or_else(|| {
                sig_keys.push(key.clone());
                sig_keys.len() - 1
            });
            sig[u] = id;
        }
    }
    for u in 0..n {
        let kids = &children[u];
        if kids.len() < 2 {
            continue;
        }
        let mut ordered = kids.clone();
        ordered.sort_by(|&a, &b| {
            cross_start(&next[a], vertical)
                .total_cmp(&cross_start(&next[b], vertical))
                .then_with(|| a.cmp(&b))
        });
        let k = ordered.len();
        let symmetric = (0..k / 2).all(|i| {
            let a = ordered[i];
            let b = ordered[k - 1 - i];
            sig[a] == sig[b]
                && (next[a].w - next[b].w).abs() <= EPS
                && (next[a].h - next[b].h).abs() <= EPS
        });
        if !symmetric {
            continue;
        }
        let axis = cross_center(&next[u], vertical);
        let first_start = cross_start(&next[ordered[0]], vertical);
        let last_end = cross_end(&next[ordered[k - 1]], vertical);
        let widths: f64 = ordered
            .iter()
            .map(|&v| cross_extent(&next[v], vertical))
            .sum();
        let gap = ((last_end - first_start - widths) / (k - 1) as f64).max(NODE_GAP);
        let total = widths + gap * (k - 1) as f64;
        let mut cursor = axis - total / 2.0;
        let mut candidate = next.clone();
        for &v in &ordered {
            let w = cross_extent(&candidate[v], vertical);
            set_cross_center(&mut candidate[v], vertical, cursor + w / 2.0);
            cursor += w + gap;
        }
        if boxes_valid_in_order(&next, &candidate, ranks, vertical) {
            next = candidate;
        }
    }
    next
}

fn consider_polish_candidate(
    current: &mut Vec<Rect>,
    best: &mut Candidate,
    candidate: Vec<Rect>,
    edges: &[EdgeSpec],
    direction: Direction,
    ranks: &[usize],
    vertical: bool,
    shapes: &[ShapeSpec],
) {
    if candidate.len() != current.len() || !boxes_changed(current, &candidate) {
        return;
    }
    if !boxes_valid_in_order(current, &candidate, ranks, vertical) {
        return;
    }
    let scored = finish_candidate(candidate.clone(), edges, direction, shapes);
    if compare_scores(&scored.score, &best.score) != Ordering::Greater {
        *current = candidate;
        *best = scored;
    }
}

/// Deterministic per-seed geometry polish chain.  Runs after P1 placement
/// optimization, before final routing/scoring, and accepts each pass only when
/// the candidate score does not worsen (otherwise rolls back to the best
/// snapshot kept so far).
fn polish_geometry(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    direction: Direction,
    ranks: &[usize],
    shapes: &[ShapeSpec],
) -> Candidate {
    let vertical = direction.vertical();
    let mut current = boxes.to_vec();
    let mut best = finish_candidate(current.clone(), edges, direction, shapes);
    let passes: [fn(&[Rect], &[EdgeSpec], &[usize], bool) -> Vec<Rect>; 7] = [
        |b, _e, r, v| polish_gap_normalization(b, r, v),
        |b, _e, r, v| polish_parallel_bands(b, r, v),
        polish_symmetry_probe,
        |b, _e, r, v| polish_equidistance(b, r, v),
        polish_axis_alignment,
        |b, _e, r, v| polish_snap_alignment(b, r, v),
        |b, _e, r, v| polish_gap_normalization(b, r, v),
    ];
    for pass in passes {
        let candidate = pass(&current, edges, ranks, vertical);
        consider_polish_candidate(
            &mut current,
            &mut best,
            candidate,
            edges,
            direction,
            ranks,
            vertical,
            shapes,
        );
    }
    best
}

fn route_total_length(routes: &[Vec<Pt>]) -> f64 {
    let mut total = 0.0;
    for route in routes {
        for seg in route.windows(2) {
            total += (seg[1].0 - seg[0].0).abs() + (seg[1].1 - seg[0].1).abs();
        }
    }
    total
}

/// Unordered TALA spacing validation for swap/transpose trials: rank siblings
/// keep at least NodeGap on the cross axis and distinct ranks keep at least
/// ConnectedNodeGap on the flow axis (which also guarantees no node overlap).
fn boxes_valid_spacing(boxes: &[Rect], ranks: &[usize], vertical: bool) -> bool {
    if boxes.len() != ranks.len() {
        return false;
    }
    for b in boxes {
        if !box_sane(b) {
            return false;
        }
    }
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            let separated = if ranks[i] == ranks[j] {
                cross_end(&boxes[i], vertical) + NODE_GAP <= cross_start(&boxes[j], vertical) + EPS
                    || cross_end(&boxes[j], vertical) + NODE_GAP
                        <= cross_start(&boxes[i], vertical) + EPS
            } else {
                flow_end(&boxes[i], vertical) + CONNECTED_NODE_GAP
                    <= flow_start(&boxes[j], vertical) + EPS
                    || flow_end(&boxes[j], vertical) + CONNECTED_NODE_GAP
                        <= flow_start(&boxes[i], vertical) + EPS
            };
            if !separated {
                return false;
            }
        }
    }
    true
}

fn swap_cross_centers(boxes: &mut [Rect], a: usize, b: usize, vertical: bool) {
    let ca = cross_center(&boxes[a], vertical);
    let cb = cross_center(&boxes[b], vertical);
    set_cross_center(&mut boxes[a], vertical, cb);
    set_cross_center(&mut boxes[b], vertical, ca);
}

fn swap_top_left(boxes: &mut [Rect], a: usize, b: usize) {
    let (xa, ya) = (boxes[a].x, boxes[a].y);
    let (xb, yb) = (boxes[b].x, boxes[b].y);
    boxes[a].x = xb;
    boxes[a].y = yb;
    boxes[b].x = xa;
    boxes[b].y = ya;
}

fn improves_without_worsening(trial: &Candidate, best: &Candidate) -> bool {
    match compare_scores(&trial.score, &best.score) {
        Ordering::Less => true,
        Ordering::Equal => {
            route_total_length(&trial.routes) + EPS < route_total_length(&best.routes)
        }
        Ordering::Greater => false,
    }
}

/// Deterministic swap/transpose cleanup (P3):
/// - same-rank sibling swaps try each node's nearest same-rank neighbours (up
///   to OPT_SWAP_NEIGHBOURHOOD) with both a cross-centre exchange and a plain
///   top-left exchange, accepting only spacing-valid strictly improving trials;
/// - adjacent-rank transpose tries the parent/child pair of each edge whose
///   ranks differ by one, exchanging cross positions while preserving flow
///   band coordinates (rank-preserving corner transpose) under the same gate.
/// Trials are re-routed/scored; rejected or tied moves roll back to the last
/// published candidate.
fn apply_swap_transpose(
    candidate: Candidate,
    edges: &[EdgeSpec],
    direction: Direction,
    ranks: &[usize],
    shapes: &[ShapeSpec],
) -> Candidate {
    let n = candidate.boxes.len();
    if n <= 1 || edges.is_empty() {
        return candidate;
    }
    let vertical = direction.vertical();
    let mut current = candidate.boxes.clone();
    let mut best = candidate;
    let mut seen_pairs: Vec<(usize, usize)> = Vec::new();
    for i in 0..n {
        let mut candidates: Vec<(f64, usize)> = (0..n)
            .filter(|&j| j != i && ranks[j] == ranks[i])
            .map(|j| {
                let dx = current[j].cx() - current[i].cx();
                let dy = current[j].cy() - current[i].cy();
                (dx * dx + dy * dy, j)
            })
            .collect();
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, j) in candidates.into_iter().take(OPT_SWAP_NEIGHBOURHOOD) {
            let pair = (i.min(j), i.max(j));
            if seen_pairs.contains(&pair) {
                continue;
            }
            seen_pairs.push(pair);
            for variant in 0..2 {
                let mut trial_boxes = current.clone();
                if variant == 0 {
                    swap_cross_centers(&mut trial_boxes, i, j, vertical);
                } else {
                    swap_top_left(&mut trial_boxes, i, j);
                }
                if !boxes_changed(&current, &trial_boxes)
                    || !boxes_valid_spacing(&trial_boxes, ranks, vertical)
                {
                    continue;
                }
                let trial = finish_candidate(trial_boxes.clone(), edges, direction, shapes);
                if improves_without_worsening(&trial, &best) {
                    current = trial_boxes;
                    best = trial;
                }
            }
        }
    }
    let mut seen_transpose: Vec<(usize, usize)> = Vec::new();
    for edge in edges {
        if edge.u == edge.v {
            continue;
        }
        if ranks[edge.u].abs_diff(ranks[edge.v]) != 1 {
            continue;
        }
        let pair = (edge.u.min(edge.v), edge.u.max(edge.v));
        if seen_transpose.contains(&pair) {
            continue;
        }
        seen_transpose.push(pair);
        let mut trial_boxes = current.clone();
        swap_cross_centers(&mut trial_boxes, edge.u, edge.v, vertical);
        if !boxes_changed(&current, &trial_boxes)
            || !boxes_valid_spacing(&trial_boxes, ranks, vertical)
        {
            continue;
        }
        let trial = finish_candidate(trial_boxes.clone(), edges, direction, shapes);
        if improves_without_worsening(&trial, &best) {
            current = trial_boxes;
            best = trial;
        }
    }
    best
}

fn derive_stream_seed(seed: i64, tag: u64) -> i64 {
    let mut z = (seed as u64) ^ tag.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31)) as i64
}

fn shuffle_fisher_yates<T>(values: &mut [T], rng: &mut Lcg48) {
    for i in (1..values.len()).rev() {
        let j = ((rng.next_f64() * (i + 1) as f64).floor() as usize).min(i);
        values.swap(i, j);
    }
}

fn median_of(values: &mut [f64]) -> f64 {
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}

fn compass_delta(first: i32, second: i32) -> i32 {
    let mut delta = second - first;
    if delta > 4 {
        delta -= 8;
    } else if delta < -4 {
        delta += 8;
    }
    delta
}

fn opposite_signs(a: f64, b: f64) -> bool {
    (a > EPS && b < -EPS) || (a < -EPS && b > EPS)
}

fn proper_cross(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let o1 = orientation(a, b, c);
    let o2 = orientation(a, b, d);
    if !opposite_signs(o1, o2) {
        return false;
    }
    let o3 = orientation(c, d, a);
    let o4 = orientation(c, d, b);
    opposite_signs(o3, o4)
}

/// Deterministic TALA-like placement optimizer for the layered boxes.
///
/// The optimizer runs inside each seed attempt before routing/scoring and
/// returns the best placement it visited (the unoptimized input when no
/// improving placement exists).  It preserves rank membership and the
/// TALA gap policy: siblings keep at least `NodeGap` (20, also the
/// `MinRouteNodeClearance` routing margin, tested as boxes expanded by half
/// the clearance) and different ranks keep at least `ConnectedNodeGap` (60)
/// along the flow axis.
struct PlacementOptimizer<'a> {
    edges: &'a [EdgeSpec],
    nbrs: Vec<Vec<usize>>,
    ranks: Vec<usize>,
    cross_order: Vec<usize>,
    rank_cross_anchor: Vec<f64>,
    flow_vertical: bool,
    flow_sign: f64,
    has_labels: bool,
    cell_unit: f64,
    pref_compass: i32,
    turn_unit: f64,
    crossing_unit: f64,
    alignment_reward: f64,
    symmetry_unit: f64,
}

impl<'a> PlacementOptimizer<'a> {
    fn new(
        specs: &'a [NodeSpec],
        edges: &'a [EdgeSpec],
        direction: Direction,
        ranks: &[usize],
        boxes: &[Rect],
    ) -> Self {
        let n = specs.len();
        let mut nbrs: Vec<Vec<usize>> = vec![Vec::new(); n];
        for edge in edges {
            if edge.u != edge.v {
                nbrs[edge.u].push(edge.v);
                nbrs[edge.v].push(edge.u);
            }
        }
        for list in &mut nbrs {
            list.sort_unstable();
            list.dedup();
        }
        let flow_vertical = direction.vertical();
        let flow_sign = match direction {
            Direction::Down | Direction::Right => 1.0,
            Direction::Up | Direction::Left => -1.0,
        };
        let has_labels = edges.iter().any(|e| e.labels.iter().any(Option::is_some));
        let min_len = specs
            .iter()
            .map(|s| s.w.min(s.h))
            .fold(f64::INFINITY, f64::min);
        let max_len = specs.iter().map(|s| s.w.max(s.h)).fold(0.0f64, f64::max);
        let cell_unit = if max_len < 3.0 * min_len {
            max_len.ceil()
        } else {
            (1.5 * min_len).ceil()
        }
        .max(10.0);
        let rank_count = ranks.iter().copied().max().map_or(0, |r| r + 1);
        let mut cross_sum = vec![0.0f64; rank_count];
        let mut cross_count = vec![0usize; rank_count];
        for (u, b) in boxes.iter().enumerate() {
            let r = ranks[u];
            let cross = if flow_vertical { b.cx() } else { b.cy() };
            cross_sum[r] += cross;
            cross_count[r] += 1;
        }
        let rank_cross_anchor: Vec<f64> = (0..rank_count)
            .map(|r| {
                if cross_count[r] > 0 {
                    cross_sum[r] / cross_count[r] as f64
                } else {
                    0.0
                }
            })
            .collect();
        let mut cross_order = vec![0usize; n];
        for r in 0..rank_count {
            let mut members: Vec<usize> = (0..n).filter(|&u| ranks[u] == r).collect();
            members.sort_by(|&a, &b| {
                let ca = if flow_vertical {
                    boxes[a].cx()
                } else {
                    boxes[a].cy()
                };
                let cb = if flow_vertical {
                    boxes[b].cx()
                } else {
                    boxes[b].cy()
                };
                ca.total_cmp(&cb).then_with(|| a.cmp(&b))
            });
            for (idx, u) in members.into_iter().enumerate() {
                cross_order[u] = idx;
            }
        }
        let max_edge_len = max_edge_length(boxes, edges);
        let edge_count = edges.len() as f64;
        let turn_unit = OPT_TURN_COST_FACTOR * edge_count * max_edge_len;
        let crossing_unit = OPT_CROSSING_COST_WEIGHT * edge_count * max_edge_len;
        let pref_compass = match direction {
            Direction::Down => 4,
            Direction::Up => 0,
            Direction::Right => 2,
            Direction::Left => -2,
        };
        Self {
            edges,
            nbrs,
            ranks: ranks.to_vec(),
            cross_order,
            rank_cross_anchor,
            flow_vertical,
            flow_sign,
            has_labels,
            cell_unit,
            pref_compass,
            turn_unit,
            crossing_unit,
            alignment_reward: OPT_ALIGNMENT_REWARD_FACTOR * cell_unit,
            symmetry_unit: OPT_SYMMETRY_REWARD_FACTOR * cell_unit,
        }
    }

    fn cross_center(&self, b: &Rect) -> f64 {
        if self.flow_vertical { b.cx() } else { b.cy() }
    }

    fn cross_start(&self, b: &Rect) -> f64 {
        if self.flow_vertical { b.x } else { b.y }
    }

    fn cross_end(&self, b: &Rect) -> f64 {
        if self.flow_vertical {
            b.right()
        } else {
            b.bottom()
        }
    }

    fn cross_extent(&self, b: &Rect) -> f64 {
        if self.flow_vertical { b.w } else { b.h }
    }

    fn rect_with_cross(&self, old: &Rect, cross_center: f64) -> Rect {
        if self.flow_vertical {
            Rect {
                x: cross_center - old.w / 2.0,
                y: old.y,
                w: old.w,
                h: old.h,
            }
        } else {
            Rect {
                x: old.x,
                y: cross_center - old.h / 2.0,
                w: old.w,
                h: old.h,
            }
        }
    }

    fn flow_center(&self, b: &Rect) -> f64 {
        if self.flow_vertical { b.cy() } else { b.cx() }
    }

    fn flow_start_of(&self, b: &Rect) -> f64 {
        if self.flow_vertical { b.y } else { b.x }
    }

    fn flow_end_of(&self, b: &Rect) -> f64 {
        if self.flow_vertical {
            b.bottom()
        } else {
            b.right()
        }
    }

    fn flow_extent(&self, b: &Rect) -> f64 {
        if self.flow_vertical { b.h } else { b.w }
    }

    fn rect_with_flow(&self, old: &Rect, flow_center: f64) -> Rect {
        if self.flow_vertical {
            Rect {
                x: old.x,
                y: flow_center - old.h / 2.0,
                w: old.w,
                h: old.h,
            }
        } else {
            Rect {
                x: flow_center - old.w / 2.0,
                y: old.y,
                w: old.w,
                h: old.h,
            }
        }
    }

    fn rect_sane(r: &Rect) -> bool {
        r.x.is_finite()
            && r.y.is_finite()
            && r.w.is_finite()
            && r.h.is_finite()
            && r.w >= 0.0
            && r.h >= 0.0
            && r.x.abs() <= OPT_MAX_COORD
            && r.y.abs() <= OPT_MAX_COORD
            && r.right().abs() <= OPT_MAX_COORD
            && r.bottom().abs() <= OPT_MAX_COORD
    }

    fn same_rank_separated(&self, a: &Rect, b: &Rect) -> bool {
        // 20pt sibling gap == MinRouteNodeClearance; testing boxes expanded
        // by half the clearance is equivalent to requiring this boundary gap.
        if self.flow_vertical {
            a.right() + NODE_GAP <= b.x + EPS || b.right() + NODE_GAP <= a.x + EPS
        } else {
            a.bottom() + NODE_GAP <= b.y + EPS || b.bottom() + NODE_GAP <= a.y + EPS
        }
    }

    fn same_rank_separated_ordered(&self, earlier: &Rect, later: &Rect) -> bool {
        if self.flow_vertical {
            earlier.right() + NODE_GAP <= later.x + EPS
        } else {
            earlier.bottom() + NODE_GAP <= later.y + EPS
        }
    }

    /// Free/compaction moves preserve the canonical sibling cross order;
    /// explicit Swap moves are allowed to exchange it and update the order.
    fn cross_order_preserved(&self, boxes: &[Rect], i: usize, cand: &Rect) -> bool {
        for (j, b) in boxes.iter().enumerate() {
            if j == i || self.ranks[j] != self.ranks[i] {
                continue;
            }
            if self.cross_order[i] < self.cross_order[j] {
                if !self.same_rank_separated_ordered(cand, b) {
                    return false;
                }
            } else if !self.same_rank_separated_ordered(b, cand) {
                return false;
            }
        }
        true
    }

    fn ordered_flow_separated(&self, earlier: &Rect, later: &Rect) -> bool {
        if self.flow_sign > 0.0 {
            if self.flow_vertical {
                earlier.bottom() + CONNECTED_NODE_GAP <= later.y + EPS
            } else {
                earlier.right() + CONNECTED_NODE_GAP <= later.x + EPS
            }
        } else if self.flow_vertical {
            earlier.y >= later.bottom() + CONNECTED_NODE_GAP - EPS
        } else {
            earlier.x >= later.right() + CONNECTED_NODE_GAP - EPS
        }
    }

    fn pair_separated(&self, i: usize, a: &Rect, j: usize, b: &Rect) -> bool {
        if self.ranks[i] == self.ranks[j] {
            self.same_rank_separated(a, b)
        } else if self.ranks[i] < self.ranks[j] {
            self.ordered_flow_separated(a, b)
        } else {
            self.ordered_flow_separated(b, a)
        }
    }

    fn node_valid(&self, boxes: &[Rect], i: usize, cand: Rect) -> bool {
        if !Self::rect_sane(&cand) {
            return false;
        }
        for (j, b) in boxes.iter().enumerate() {
            if j != i && !self.pair_separated(i, &cand, j, b) {
                return false;
            }
        }
        true
    }

    fn pair_valid(&self, boxes: &[Rect], changes: &[(usize, Rect)]) -> bool {
        for &(_, cand) in changes {
            if !Self::rect_sane(&cand) {
                return false;
            }
        }
        for &(i, a) in changes {
            for (j, b) in boxes.iter().enumerate() {
                if j == i {
                    continue;
                }
                let other = changes
                    .iter()
                    .find(|&&(idx, _)| idx == j)
                    .map_or(*b, |&(_, r)| r);
                if !self.pair_separated(i, &a, j, &other) {
                    return false;
                }
            }
        }
        true
    }

    fn all_valid(&self, boxes: &[Rect]) -> bool {
        for (i, a) in boxes.iter().enumerate() {
            if !Self::rect_sane(a) {
                return false;
            }
            for (j, b) in boxes.iter().enumerate().skip(i + 1) {
                if !self.pair_separated(i, a, j, b) {
                    return false;
                }
            }
        }
        true
    }

    fn edge_compass(&self, a: &Rect, b: &Rect) -> i32 {
        let dx = b.cx() - a.cx();
        let dy = b.cy() - a.cy();
        if dx.abs() <= EPS && dy.abs() <= EPS {
            return self.pref_compass;
        }
        let angle = dy.atan2(dx);
        let idx =
            ((angle + std::f64::consts::FRAC_PI_2) / std::f64::consts::FRAC_PI_4).round() as i32;
        let idx = idx.rem_euclid(8);
        if idx <= 4 { idx } else { idx - 8 }
    }

    /// Baseline edge cost used by explicit Swap/Transpose acceptance so the
    /// deterministic swap search keeps its historical decisions while free
    /// 2D moves and compaction use the full label/pass-through cost.
    fn edge_cost_basic(&self, boxes: &[Rect], edge: &EdgeSpec) -> f64 {
        if edge.u == edge.v {
            return 0.0;
        }
        let a = &boxes[edge.u];
        let b = &boxes[edge.v];
        let gap = box_gap_distance(a, b);
        let compass = self.edge_compass(a, b);
        let dir_delta = compass_delta(self.pref_compass, compass).abs() as f64;
        let dir_cost = OPT_DIRECTION_FACTOR * dir_delta * OPT_DIRECTION_DELTA_FACTOR;
        let cross_diff = if self.flow_vertical {
            (a.cx() - b.cx()).abs()
        } else {
            (a.cy() - b.cy()).abs()
        };
        if cross_diff <= OPT_ALIGN_EPS {
            gap + dir_cost - self.alignment_reward
        } else {
            gap + dir_cost + self.turn_unit * OPT_BENT_EDGE_WEIGHT
        }
    }

    fn local_cost_basic(
        &self,
        boxes: &[Rect],
        affected_edges: &[usize],
        affected_centers: &[usize],
    ) -> f64 {
        let mut cost = 0.0;
        for &ei in affected_edges {
            cost += self.edge_cost_basic(boxes, &self.edges[ei]);
        }
        for &u in affected_centers {
            cost += self.symmetry_node_cost(boxes, u);
        }
        let mut crossings = 0i64;
        for &ei in affected_edges {
            let edge_i = &self.edges[ei];
            if edge_i.u == edge_i.v {
                continue;
            }
            let seg_i = self.edge_segment(boxes, edge_i);
            for (ej, edge_j) in self.edges.iter().enumerate() {
                if ej == ei
                    || (affected_edges.binary_search(&ej).is_ok() && ej < ei)
                    || edge_j.u == edge_j.v
                    || Self::edges_share_endpoint(edge_i, edge_j)
                {
                    continue;
                }
                let seg_j = self.edge_segment(boxes, edge_j);
                if proper_cross(seg_i.0, seg_i.1, seg_j.0, seg_j.1) {
                    crossings += 1;
                }
            }
        }
        cost + crossings as f64 * self.crossing_unit
    }

    fn edge_cost(&self, boxes: &[Rect], edge: &EdgeSpec) -> f64 {
        if edge.u == edge.v {
            return 0.0;
        }
        let a = &boxes[edge.u];
        let b = &boxes[edge.v];
        let gap = box_gap_distance(a, b);
        // placementDistance: boundary gap plus a small centre-distance term.
        let centre_term = ((a.cx() - b.cx()).abs().min((a.cy() - b.cy()).abs())) / 20.0;
        let compass = self.edge_compass(a, b);
        let dir_delta = compass_delta(self.pref_compass, compass).abs() as f64;
        let dir_cost = OPT_DIRECTION_FACTOR * dir_delta * OPT_DIRECTION_DELTA_FACTOR;
        let cross_diff = if self.flow_vertical {
            (a.cx() - b.cx()).abs()
        } else {
            (a.cy() - b.cy()).abs()
        };
        let base = gap + centre_term + dir_cost;
        if cross_diff <= OPT_ALIGN_EPS {
            base - self.alignment_reward
        } else {
            base + self.turn_unit * OPT_BENT_EDGE_WEIGHT
        }
    }

    /// Approximate label boxes for placement scoring.  Labels are anchored on
    /// the straight centre-to-centre edge estimate at the same route fractions
    /// used by the final label placer.
    fn edge_label_rects(&self, boxes: &[Rect], edge: &EdgeSpec) -> Vec<Rect> {
        let mut out = Vec::new();
        if edge.labels.iter().all(Option::is_none) {
            return out;
        }
        let a = &boxes[edge.u];
        let b = &boxes[edge.v];
        let (ax, ay) = (a.cx(), a.cy());
        let (bx, by) = (b.cx(), b.cy());
        for (idx, dims) in edge.labels.iter().enumerate() {
            let Some((w, h)) = *dims else { continue };
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            let t = match idx {
                0 | 1 => 0.5,
                2 => 0.84,
                _ => 0.16,
            };
            let (px, py) = if edge.u == edge.v {
                (ax + a.w / 2.0 + w / 2.0 + LABEL_PADDING, ay)
            } else {
                (ax + (bx - ax) * t, ay + (by - ay) * t)
            };
            out.push(Rect {
                x: px - w / 2.0,
                y: py - h / 2.0,
                w,
                h,
            });
        }
        out
    }

    fn edge_segment(&self, boxes: &[Rect], edge: &EdgeSpec) -> (Pt, Pt) {
        let a = &boxes[edge.u];
        let b = &boxes[edge.v];
        ((a.cx(), a.cy()), (b.cx(), b.cy()))
    }

    fn pass_through_cost(&self, boxes: &[Rect], edge: &EdgeSpec) -> f64 {
        if edge.u == edge.v {
            return 0.0;
        }
        let (p, q) = self.edge_segment(boxes, edge);
        let mut cost = 0.0;
        for (ni, node) in boxes.iter().enumerate() {
            if ni == edge.u || ni == edge.v {
                continue;
            }
            if segment_enters_box(p, q, node) {
                cost += OPT_PASS_THROUGH_WEIGHT * self.cell_unit;
            }
        }
        cost
    }

    /// Label overlap cost.  When `affected_edges`/`affected_nodes` are given,
    /// only terms that can change with those edges/nodes are recomputed so the
    /// local delta matches the global cost.
    fn label_cost(
        &self,
        boxes: &[Rect],
        affected_edges: Option<&[usize]>,
        affected_nodes: Option<&[usize]>,
    ) -> f64 {
        if !self.has_labels {
            return 0.0;
        }
        let mut cost = 0.0;
        let scale = self.cell_unit;
        let edge_affected = |ei: usize| match affected_edges {
            Some(list) => list.contains(&ei),
            None => true,
        };
        let node_affected = |ni: usize| match affected_nodes {
            Some(list) => list.contains(&ni),
            None => true,
        };
        let rects: Vec<Vec<Rect>> = self
            .edges
            .iter()
            .map(|e| self.edge_label_rects(boxes, e))
            .collect();
        // Label vs node overlaps.  A term changes when either the label's
        // edge moved or the node moved.
        for (ei, list) in rects.iter().enumerate() {
            let edge = &self.edges[ei];
            for rect in list {
                for (ni, node) in boxes.iter().enumerate() {
                    if !edge_affected(ei) && !node_affected(ni) {
                        continue;
                    }
                    if rect.overlaps(node) {
                        let endpoint = ni == edge.u || ni == edge.v;
                        let factor = if endpoint { 0.5 } else { 1.0 };
                        cost += OPT_LABEL_OVERLAP_WEIGHT * factor * scale;
                    }
                }
            }
        }
        // Label vs other edge segments.
        for (ei, list) in rects.iter().enumerate() {
            if list.is_empty() {
                continue;
            }
            for (ej, edge_j) in self.edges.iter().enumerate() {
                if ej == ei || edge_j.u == edge_j.v {
                    continue;
                }
                if !edge_affected(ei) && !edge_affected(ej) {
                    continue;
                }
                let (p, q) = self.edge_segment(boxes, edge_j);
                for rect in list {
                    if segment_enters_box(p, q, rect) {
                        cost += OPT_LABEL_EDGE_WEIGHT * scale;
                    }
                }
            }
        }
        // Label vs label overlaps (count each pair once).
        for ei in 0..rects.len() {
            for ej in ei + 1..rects.len() {
                if !edge_affected(ei) && !edge_affected(ej) {
                    continue;
                }
                for ra in &rects[ei] {
                    for rb in &rects[ej] {
                        if ra.overlaps(rb) {
                            cost += OPT_LABEL_OVERLAP_WEIGHT * scale;
                        }
                    }
                }
            }
        }
        cost
    }

    fn symmetry_node_cost(&self, boxes: &[Rect], u: usize) -> f64 {
        let neigh = &self.nbrs[u];
        if neigh.len() < 2 {
            return 0.0;
        }
        let origin = &boxes[u];
        let tol = NODE_GAP;
        let mut reward = 0.0;
        for ai in 0..neigh.len() {
            for bi in ai + 1..neigh.len() {
                let a = &boxes[neigh[ai]];
                let b = &boxes[neigh[bi]];
                let area_a = a.w * a.h;
                let area_b = b.w * b.h;
                if area_a > 2.0 * area_b || area_b > 2.0 * area_a {
                    continue;
                }
                let mirror_x = ((a.cx() + b.cx()) / 2.0 - origin.cx()).abs() <= tol
                    && (a.cy() - b.cy()).abs() <= tol;
                let mirror_y = ((a.cy() + b.cy()) / 2.0 - origin.cy()).abs() <= tol
                    && (a.cx() - b.cx()).abs() <= tol;
                if mirror_x || mirror_y {
                    reward += 2.0;
                }
            }
        }
        -reward * self.symmetry_unit
    }

    fn edges_share_endpoint(a: &EdgeSpec, b: &EdgeSpec) -> bool {
        a.u == b.u || a.u == b.v || a.v == b.u || a.v == b.v
    }

    fn crossing_count_all(&self, boxes: &[Rect]) -> i64 {
        let mut count = 0i64;
        for i in 0..self.edges.len() {
            let ei = &self.edges[i];
            if ei.u == ei.v {
                continue;
            }
            let seg_i = self.edge_segment(boxes, ei);
            for j in i + 1..self.edges.len() {
                let ej = &self.edges[j];
                if ej.u == ej.v || Self::edges_share_endpoint(ei, ej) {
                    continue;
                }
                let seg_j = self.edge_segment(boxes, ej);
                if proper_cross(seg_i.0, seg_i.1, seg_j.0, seg_j.1) {
                    count += 1;
                }
            }
        }
        count
    }

    fn global_cost(&self, boxes: &[Rect]) -> f64 {
        let mut cost = 0.0;
        for edge in self.edges {
            cost += self.edge_cost(boxes, edge) + self.pass_through_cost(boxes, edge);
        }
        for u in 0..boxes.len() {
            cost += self.symmetry_node_cost(boxes, u);
        }
        cost += self.label_cost(boxes, None, None);
        cost + self.crossing_count_all(boxes) as f64 * self.crossing_unit
    }

    fn incident_edges(&self, nodes: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        for (ei, edge) in self.edges.iter().enumerate() {
            if nodes.contains(&edge.u) || nodes.contains(&edge.v) {
                out.push(ei);
            }
        }
        out
    }

    fn affected_centers(&self, nodes: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        for &u in nodes {
            if !out.contains(&u) {
                out.push(u);
            }
            for &v in &self.nbrs[u] {
                if !out.contains(&v) {
                    out.push(v);
                }
            }
        }
        out.sort_unstable();
        out
    }

    fn local_cost(
        &self,
        boxes: &[Rect],
        affected_edges: &[usize],
        affected_centers: &[usize],
    ) -> f64 {
        let mut cost = 0.0;
        for &ei in affected_edges {
            let edge = &self.edges[ei];
            cost += self.edge_cost(boxes, edge) + self.pass_through_cost(boxes, edge);
        }
        for &u in affected_centers {
            cost += self.symmetry_node_cost(boxes, u);
        }
        cost += self.label_cost(boxes, Some(affected_edges), Some(affected_centers));
        let mut crossings = 0i64;
        for &ei in affected_edges {
            let edge_i = &self.edges[ei];
            if edge_i.u == edge_i.v {
                continue;
            }
            let seg_i = self.edge_segment(boxes, edge_i);
            for (ej, edge_j) in self.edges.iter().enumerate() {
                if ej == ei
                    || (affected_edges.binary_search(&ej).is_ok() && ej < ei)
                    || edge_j.u == edge_j.v
                    || Self::edges_share_endpoint(edge_i, edge_j)
                {
                    continue;
                }
                let seg_j = self.edge_segment(boxes, edge_j);
                if proper_cross(seg_i.0, seg_i.1, seg_j.0, seg_j.1) {
                    crossings += 1;
                }
            }
        }
        cost + crossings as f64 * self.crossing_unit
    }

    fn cross_candidates(
        &self,
        boxes: &[Rect],
        i: usize,
        temp: f64,
        sized: bool,
        jitter_rng: &mut Lcg48,
        placement_rng: &mut Lcg48,
    ) -> Vec<f64> {
        let neighbors = &self.nbrs[i];
        if neighbors.is_empty() {
            return Vec::new();
        }
        let old = boxes[i];
        let extent = self.cross_extent(&old);
        let old_cross = self.cross_center(&old);
        let mut neighbor_values: Vec<f64> = neighbors
            .iter()
            .map(|&w| self.cross_center(&boxes[w]))
            .collect();
        let median = median_of(&mut neighbor_values);
        let jitter_amp = temp * if sized { extent } else { self.cell_unit };
        let jitter = -jitter_amp + jitter_rng.next_f64() * (2.0 * jitter_amp);
        // Sibling order defines the rank gap in which i may reposition
        // without changing sibling order or overlapping existing neighbours.
        let mut siblings: Vec<usize> = (0..boxes.len())
            .filter(|&j| j != i && self.ranks[j] == self.ranks[i])
            .collect();
        siblings.sort_by(|&a, &b| {
            self.cross_center(&boxes[a])
                .total_cmp(&self.cross_center(&boxes[b]))
                .then_with(|| a.cmp(&b))
        });
        let slot = siblings.partition_point(|&j| {
            self.cross_center(&boxes[j]) < old_cross - EPS
                || ((self.cross_center(&boxes[j]) - old_cross).abs() <= EPS && j < i)
        });
        let prev_sib = slot
            .checked_sub(1)
            .and_then(|idx| siblings.get(idx).copied());
        let next_sib = siblings.get(slot).copied();
        let lo = prev_sib.map(|p| self.cross_end(&boxes[p]) + NODE_GAP + extent / 2.0);
        let hi = next_sib.map(|n| self.cross_start(&boxes[n]) - NODE_GAP - extent / 2.0);
        let clamp_slot = |x: f64| -> f64 {
            let mut v = x;
            if let Some(l) = lo {
                v = v.max(l);
            }
            if let Some(h) = hi {
                v = v.min(h);
            }
            v
        };
        let mut raw: Vec<f64> = vec![
            old_cross,
            median,
            median + jitter,
            median - self.cell_unit,
            median + self.cell_unit,
            old_cross - self.cell_unit,
            old_cross + self.cell_unit,
        ];
        for &w in neighbors {
            raw.push(self.cross_center(&boxes[w]));
        }
        if let (Some(l), Some(h)) = (lo, hi) {
            if l <= h + EPS {
                raw.push((l + h) / 2.0);
            }
        }
        let mut candidates: Vec<f64> = Vec::with_capacity(raw.len());
        for value in raw {
            let value = clamp_slot(value);
            if value.is_finite() && candidates.iter().all(|c| (c - value).abs() > 1e-6) {
                candidates.push(value);
            }
        }
        shuffle_fisher_yates(&mut candidates, placement_rng);
        candidates
    }

    /// Free 2D candidate moves: flow-axis moves (neighbour/median/gap/row
    /// alignment), free point-grid steps in both axes, and diagonal
    /// aligned-neighbour moves.  Validity is checked by the caller.
    fn free_move_candidates(
        &self,
        boxes: &[Rect],
        i: usize,
        temp: f64,
        sized: bool,
        jitter_rng: &mut Lcg48,
    ) -> Vec<Rect> {
        let old = boxes[i];
        let mut out: Vec<Rect> = Vec::new();
        let push_unique = |out: &mut Vec<Rect>, r: Rect| {
            if !Self::rect_sane(&r) {
                return;
            }
            if out.iter().any(|x| {
                (x.x - r.x).abs() <= 1e-9
                    && (x.y - r.y).abs() <= 1e-9
                    && (x.w - r.w).abs() <= 1e-9
                    && (x.h - r.h).abs() <= 1e-9
            }) {
                return;
            }
            out.push(r);
        };
        let ext_flow = self.flow_extent(&old);
        let step_flow = if sized {
            ext_flow.max(self.cell_unit)
        } else {
            self.cell_unit
        };
        let step_cross = if sized {
            self.cross_extent(&old).max(self.cell_unit)
        } else {
            self.cell_unit
        };
        let old_flow = self.flow_center(&old);
        let rank_member_count = (0..boxes.len())
            .filter(|&j| self.ranks[j] == self.ranks[i])
            .count();
        let mut raw_flow: Vec<f64> = Vec::new();
        if rank_member_count <= 1 {
            raw_flow.push(old_flow - step_flow);
            raw_flow.push(old_flow + step_flow);
        }
        let mut neighbor_flow: Vec<f64> = self.nbrs[i]
            .iter()
            .map(|&w| self.flow_center(&boxes[w]))
            .collect();
        if rank_member_count <= 1 {
            if !neighbor_flow.is_empty() {
                let median = median_of(&mut neighbor_flow);
                raw_flow.push(median);
                raw_flow.push(median - step_flow);
                raw_flow.push(median + step_flow);
            }
            for &w in &self.nbrs[i] {
                let b = &boxes[w];
                raw_flow.push(self.flow_center(b));
                raw_flow.push(self.flow_end_of(b) + CONNECTED_NODE_GAP + ext_flow / 2.0);
                raw_flow.push(self.flow_start_of(b) - CONNECTED_NODE_GAP - ext_flow / 2.0);
            }
        }
        for fc in raw_flow {
            let r = self.rect_with_flow(&old, fc);
            push_unique(&mut out, r);
        }
        // Free 2D point-grid moves around the current centre.
        let _ = jitter_rng;
        let scale = 1.0 + 0.25 * temp.max(0.0);
        let dirs: [(i32, i32); 8] = [
            (-1, 0),
            (1, 0),
            (0, -1),
            (0, 1),
            (-1, -1),
            (-1, 1),
            (1, -1),
            (1, 1),
        ];
        let (old_cx, old_cy) = (old.cx(), old.cy());
        let (step_x, step_y) = if self.flow_vertical {
            (step_cross, step_flow)
        } else {
            (step_flow, step_cross)
        };
        for &(dx, dy) in dirs.iter().take(OPT_FREE_GRID_NEIGHBOURS) {
            let nx = old_cx + dx as f64 * step_x * scale;
            let ny = old_cy + dy as f64 * step_y * scale;
            push_unique(
                &mut out,
                Rect {
                    x: nx - old.w / 2.0,
                    y: ny - old.h / 2.0,
                    w: old.w,
                    h: old.h,
                },
            );
        }
        // Combined free moves: align one axis to a neighbour while closing
        // the flow gap to the target gap size.
        for &w in (&self.nbrs[i][..])
            .iter()
            .filter(|_| rank_member_count <= 1)
        {
            let b = &boxes[w];
            let cc = self.cross_center(b);
            let fc = self.flow_center(b);
            let f2 = if fc >= old_flow {
                self.flow_end_of(b) + CONNECTED_NODE_GAP + ext_flow / 2.0
            } else {
                self.flow_start_of(b) - CONNECTED_NODE_GAP - ext_flow / 2.0
            };
            let tmp = self.rect_with_flow(&old, f2);
            let aligned = self.rect_with_cross(&tmp, cc);
            push_unique(&mut out, aligned);
        }
        out
    }
}

struct OptimizerRun<'a> {
    opt: PlacementOptimizer<'a>,
    boxes: Vec<Rect>,
    current_cost: f64,
    best_boxes: Vec<Rect>,
    best_cost: f64,
}

impl<'a> OptimizerRun<'a> {
    fn new(
        boxes: &[Rect],
        specs: &'a [NodeSpec],
        edges: &'a [EdgeSpec],
        direction: Direction,
        ranks: &[usize],
    ) -> Self {
        let opt = PlacementOptimizer::new(specs, edges, direction, ranks, boxes);
        let current_cost = opt.global_cost(boxes);
        Self {
            opt,
            boxes: boxes.to_vec(),
            current_cost,
            best_boxes: boxes.to_vec(),
            best_cost: current_cost,
        }
    }

    fn note_best(&mut self) {
        if self.current_cost + EPS < self.best_cost {
            self.best_cost = self.current_cost;
            self.best_boxes = self.boxes.clone();
        }
    }

    fn accept_delta(&self, delta: f64, temp: f64, rng: &mut Lcg48) -> bool {
        if delta < -EPS {
            return true;
        }
        if delta <= EPS || temp <= EPS {
            return false;
        }
        let energy = temp * self.opt.cell_unit;
        if energy <= EPS {
            return false;
        }
        let probability = (-delta / energy).exp();
        rng.next_f64() < probability
    }

    fn optimize_pass(
        &mut self,
        temp: f64,
        sized: bool,
        placement_rng: &mut Lcg48,
        jitter_rng: &mut Lcg48,
    ) -> bool {
        let n = self.boxes.len();
        let mut order: Vec<usize> = (0..n).collect();
        shuffle_fisher_yates(&mut order, placement_rng);
        let mut changed = false;
        for i in order {
            if self.opt.nbrs[i].is_empty() {
                continue;
            }
            let cross_candidates =
                self.opt
                    .cross_candidates(&self.boxes, i, temp, sized, jitter_rng, placement_rng);
            let old_box = self.boxes[i];
            let mut candidates: Vec<Rect> = cross_candidates
                .into_iter()
                .map(|cross| self.opt.rect_with_cross(&old_box, cross))
                .collect();
            for cand in self
                .opt
                .free_move_candidates(&self.boxes, i, temp, sized, jitter_rng)
            {
                if candidates.iter().all(|c| {
                    (c.x - cand.x).abs() > 1e-9
                        || (c.y - cand.y).abs() > 1e-9
                        || (c.w - cand.w).abs() > 1e-9
                        || (c.h - cand.h).abs() > 1e-9
                }) {
                    candidates.push(cand);
                }
            }
            if candidates.is_empty() {
                continue;
            }
            let affected_edges = self.opt.incident_edges(&[i]);
            let affected_centers = self.opt.affected_centers(&[i]);
            let old_local = self
                .opt
                .local_cost(&self.boxes, &affected_edges, &affected_centers);
            let mut best: Option<(f64, Rect)> = None;
            for cand in candidates {
                if !self.opt.node_valid(&self.boxes, i, cand)
                    || !self.opt.cross_order_preserved(&self.boxes, i, &cand)
                {
                    continue;
                }
                if (cand.x - old_box.x).abs() <= 1e-9 && (cand.y - old_box.y).abs() <= 1e-9 {
                    continue;
                }
                self.boxes[i] = cand;
                let new_local =
                    self.opt
                        .local_cost(&self.boxes, &affected_edges, &affected_centers);
                self.boxes[i] = old_box;
                if best.is_none_or(|(c, _)| new_local < c - EPS) {
                    best = Some((new_local, cand));
                }
            }
            let mut moved = false;
            if let Some((new_local, cand)) = best {
                let delta = new_local - old_local;
                if self.accept_delta(delta, temp, placement_rng) {
                    self.boxes[i] = cand;
                    self.current_cost += delta;
                    self.note_best();
                    changed = true;
                    moved = true;
                }
            }
            // Sibling swaps are deferred to the full-candidate SwapStuff pass
            // (apply_swap_transpose) so free 2D moves do not flip the canonical
            // sibling order inside the annealing loop.
            let _ = moved;
            if !moved && sized && self.try_transpose(i, temp, placement_rng) {
                changed = true;
            }
        }
        changed
    }

    fn try_transpose(&mut self, i: usize, temp: f64, rng: &mut Lcg48) -> bool {
        let ci = self.opt.cross_center(&self.boxes[i]);
        let center = (self.boxes[i].cx(), self.boxes[i].cy());
        let mut candidates: Vec<usize> = self.opt.nbrs[i]
            .iter()
            .copied()
            .filter(|&j| j != i && self.opt.ranks[j].abs_diff(self.opt.ranks[i]) == 1)
            .collect();
        if candidates.is_empty() {
            return false;
        }
        candidates.sort_by(|&a, &b| {
            let da =
                (self.boxes[a].cx() - center.0).powi(2) + (self.boxes[a].cy() - center.1).powi(2);
            let db =
                (self.boxes[b].cx() - center.0).powi(2) + (self.boxes[b].cy() - center.1).powi(2);
            da.total_cmp(&db).then_with(|| a.cmp(&b))
        });
        candidates.truncate(OPT_SWAP_NEIGHBOURHOOD);
        let mut best: Option<(f64, usize, Rect, Rect)> = None;
        for j in candidates {
            let cj = self.opt.cross_center(&self.boxes[j]);
            let ni = self.opt.rect_with_cross(&self.boxes[i], cj);
            let nj = self.opt.rect_with_cross(&self.boxes[j], ci);
            if !self.opt.pair_valid(&self.boxes, &[(i, ni), (j, nj)]) {
                continue;
            }
            let old_i = self.boxes[i];
            let old_j = self.boxes[j];
            if (ni.x - old_i.x).abs() <= 1e-9
                && (ni.y - old_i.y).abs() <= 1e-9
                && (nj.x - old_j.x).abs() <= 1e-9
                && (nj.y - old_j.y).abs() <= 1e-9
            {
                continue;
            }
            let affected_edges = self.opt.incident_edges(&[i, j]);
            let affected_centers = self.opt.affected_centers(&[i, j]);
            let old_local =
                self.opt
                    .local_cost_basic(&self.boxes, &affected_edges, &affected_centers);
            self.boxes[i] = ni;
            self.boxes[j] = nj;
            let new_local =
                self.opt
                    .local_cost_basic(&self.boxes, &affected_edges, &affected_centers);
            self.boxes[i] = old_i;
            self.boxes[j] = old_j;
            let delta = new_local - old_local;
            if best.is_none_or(|(c, _, _, _)| delta < c - EPS) {
                best = Some((delta, j, ni, nj));
            }
        }
        if let Some((delta, j, ni, nj)) = best {
            if self.accept_delta(delta, temp, rng) {
                self.boxes[i] = ni;
                self.boxes[j] = nj;
                self.current_cost += delta;
                self.note_best();
                return true;
            }
        }
        false
    }

    fn compact(
        &mut self,
        axis_vertical: bool,
        factor: f64,
        include_sizes: bool,
        transition: bool,
        rng: &mut Lcg48,
    ) -> bool {
        let _ = include_sizes;
        if self.boxes.is_empty() || !factor.is_finite() || factor <= 0.0 {
            return false;
        }
        let factor = factor.max(1.0);
        // Consume the independent compaction stream for deterministic sweep
        // tie breaking (the geometric sweep below is otherwise order-stable).
        let _sweep_draw = rng.next_f64();
        let flow_axis = self.opt.flow_vertical == axis_vertical;
        let mut next = self.boxes.clone();
        let rank_count = self.opt.rank_cross_anchor.len();
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); rank_count];
        for (u, &r) in self.opt.ranks.iter().enumerate() {
            if r < rank_count {
                groups[r].push(u);
            }
        }
        if flow_axis {
            let axis_start = |b: &Rect| if axis_vertical { b.y } else { b.x };
            let axis_end = |b: &Rect| if axis_vertical { b.bottom() } else { b.right() };
            let mut bands: Vec<(usize, f64, f64)> = Vec::new();
            for (r, group) in groups.iter().enumerate() {
                if group.is_empty() {
                    continue;
                }
                let start = group
                    .iter()
                    .map(|&u| axis_start(&next[u]))
                    .fold(f64::INFINITY, f64::min);
                let end = group
                    .iter()
                    .map(|&u| axis_end(&next[u]))
                    .fold(f64::NEG_INFINITY, f64::max);
                bands.push((r, start, end));
            }
            bands.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            let min_gap = CONNECTED_NODE_GAP;
            let mut prev_end: Option<f64> = None;
            for (r, start, mut end) in bands {
                if let Some(prev) = prev_end {
                    let target = prev + min_gap * factor;
                    let shift = if transition {
                        if start < target - EPS {
                            target - start
                        } else {
                            0.0
                        }
                    } else if start > target + EPS {
                        target - start
                    } else {
                        0.0
                    };
                    if shift.abs() > EPS {
                        for &u in &groups[r] {
                            if axis_vertical {
                                next[u].y += shift;
                            } else {
                                next[u].x += shift;
                            }
                        }
                        end += shift;
                    }
                }
                prev_end = Some(end);
            }
        } else {
            let min_gap = NODE_GAP;
            let cross_coord = |b: &Rect| if axis_vertical { b.y } else { b.x };
            let cross_size = |b: &Rect| if axis_vertical { b.h } else { b.w };
            for group in &groups {
                if group.len() < 2 {
                    continue;
                }
                let mut ordered = group.clone();
                ordered.sort_by(|&a, &b| {
                    cross_coord(&next[a])
                        .total_cmp(&cross_coord(&next[b]))
                        .then_with(|| a.cmp(&b))
                });
                let mut prev_edge: Option<f64> = None;
                for &u in &ordered {
                    let old_start = cross_coord(&next[u]);
                    let size = cross_size(&next[u]);
                    let mut new_start = old_start;
                    if let Some(prev) = prev_edge {
                        if transition {
                            let desired = prev + min_gap * factor;
                            if old_start < desired - EPS {
                                new_start = desired;
                            }
                        } else {
                            let desired = prev + min_gap * factor;
                            if old_start > desired + EPS {
                                new_start = desired;
                            }
                        }
                    }
                    let delta = new_start - old_start;
                    if delta.abs() > EPS {
                        if axis_vertical {
                            next[u].y += delta;
                        } else {
                            next[u].x += delta;
                        }
                    }
                    prev_edge = Some(new_start + size);
                }
                // Recenter the rank around its original cross anchor so
                // compaction preserves sibling symmetry and centering.
                let r = self.opt.ranks[group[0]];
                let anchor = self.opt.rank_cross_anchor[r];
                let mean = group
                    .iter()
                    .map(|&u| {
                        if axis_vertical {
                            next[u].cy()
                        } else {
                            next[u].cx()
                        }
                    })
                    .sum::<f64>()
                    / group.len() as f64;
                let shift = anchor - mean;
                if shift.abs() > EPS {
                    for &u in group {
                        if axis_vertical {
                            next[u].y += shift;
                        } else {
                            next[u].x += shift;
                        }
                    }
                }
            }
        }
        if !self.opt.all_valid(&next) {
            return false;
        }
        let changed = next
            .iter()
            .zip(&self.boxes)
            .any(|(a, b)| (a.x - b.x).abs() > 1e-6 || (a.y - b.y).abs() > 1e-6);
        if !changed {
            return false;
        }
        self.boxes = next;
        self.current_cost = self.opt.global_cost(&self.boxes);
        self.note_best();
        true
    }

    /// Local gap/compaction sweep along one axis: each node tries closing to
    /// its neighbours' minimum/ideal gap or aligning to a neighbour, accepting
    /// only strictly improving valid positions.
    fn compact_local_axis(&mut self, axis_vertical: bool) -> bool {
        let n = self.boxes.len();
        if n <= 1 {
            return false;
        }
        let flow_axis = self.opt.flow_vertical == axis_vertical;
        let mut changed = false;
        for i in 0..n {
            if self.opt.nbrs[i].is_empty() {
                continue;
            }
            let old = self.boxes[i];
            let ext_flow = self.opt.flow_extent(&old);
            let ext_cross = self.opt.cross_extent(&old);
            let rank_member_count = (0..n)
                .filter(|&j| self.opt.ranks[j] == self.opt.ranks[i])
                .count();
            let mut targets: Vec<f64> = Vec::new();
            if flow_axis {
                if rank_member_count > 1 {
                    continue;
                }
                for &w in &self.opt.nbrs[i] {
                    let b = self.boxes[w];
                    let min_gap = if self.opt.ranks[w] == self.opt.ranks[i] {
                        NODE_GAP
                    } else {
                        CONNECTED_NODE_GAP
                    };
                    targets.push(self.opt.flow_end_of(&b) + min_gap + ext_flow / 2.0);
                    targets.push(self.opt.flow_start_of(&b) - min_gap - ext_flow / 2.0);
                    if self.opt.ranks[w] != self.opt.ranks[i] {
                        targets.push(self.opt.flow_end_of(&b) + IDEAL_GAP_SIZE + ext_flow / 2.0);
                        targets.push(self.opt.flow_start_of(&b) - IDEAL_GAP_SIZE - ext_flow / 2.0);
                    }
                }
            } else {
                for &w in &self.opt.nbrs[i] {
                    let b = self.boxes[w];
                    targets.push(self.opt.cross_end(&b) + NODE_GAP + ext_cross / 2.0);
                    targets.push(self.opt.cross_start(&b) - NODE_GAP - ext_cross / 2.0);
                }
                for j in 0..n {
                    if j != i && self.opt.ranks[j] == self.opt.ranks[i] {
                        targets.push(self.opt.cross_center(&self.boxes[j]));
                    }
                }
            }
            let affected_edges = self.opt.incident_edges(&[i]);
            let affected_centers = self.opt.affected_centers(&[i]);
            let old_local = self
                .opt
                .local_cost(&self.boxes, &affected_edges, &affected_centers);
            let mut best: Option<(f64, Rect)> = None;
            for t in targets {
                if !t.is_finite() {
                    continue;
                }
                let cand = if flow_axis {
                    self.opt.rect_with_flow(&old, t)
                } else {
                    self.opt.rect_with_cross(&old, t)
                };
                if (cand.x - old.x).abs() <= 1e-9 && (cand.y - old.y).abs() <= 1e-9 {
                    continue;
                }
                if !self.opt.node_valid(&self.boxes, i, cand)
                    || !self.opt.cross_order_preserved(&self.boxes, i, &cand)
                {
                    continue;
                }
                self.boxes[i] = cand;
                let new_local =
                    self.opt
                        .local_cost(&self.boxes, &affected_edges, &affected_centers);
                self.boxes[i] = old;
                let delta = new_local - old_local;
                if delta < -EPS && best.is_none_or(|(c, _)| delta < c) {
                    best = Some((delta, cand));
                }
            }
            if let Some((delta, cand)) = best {
                self.boxes[i] = cand;
                self.current_cost += delta;
                self.note_best();
                changed = true;
            }
        }
        changed
    }

    /// Alignment snapping: snap cross axes to connected/peer axes and snap
    /// same-rank rows onto a shared flow coordinate when that reduces cost.
    fn align_snap_pass(&mut self) -> bool {
        let n = self.boxes.len();
        if n <= 1 {
            return false;
        }
        let mut changed = false;
        for i in 0..n {
            let old = self.boxes[i];
            let mut targets: Vec<Rect> = Vec::new();
            let rank_member_count = (0..n)
                .filter(|&j| self.opt.ranks[j] == self.opt.ranks[i])
                .count();
            let old_cross = self.opt.cross_center(&old);
            let old_flow = self.opt.flow_center(&old);
            for &w in &self.opt.nbrs[i] {
                let b = self.boxes[w];
                let c = self.opt.cross_center(&b);
                if (c - old_cross).abs() <= POLISH_SNAP_TOLERANCE + EPS {
                    targets.push(self.opt.rect_with_cross(&old, c));
                }
                if rank_member_count <= 1 {
                    let f = self.opt.flow_center(&b);
                    if (f - old_flow).abs() <= POLISH_SNAP_TOLERANCE + EPS {
                        targets.push(self.opt.rect_with_flow(&old, f));
                    }
                }
            }
            for j in 0..n {
                if j != i && self.opt.ranks[j] == self.opt.ranks[i] {
                    let b = self.boxes[j];
                    let c = self.opt.cross_center(&b);
                    if (c - old_cross).abs() <= POLISH_SNAP_TOLERANCE + EPS {
                        targets.push(self.opt.rect_with_cross(&old, c));
                    }
                }
            }
            let affected_edges = self.opt.incident_edges(&[i]);
            let affected_centers = self.opt.affected_centers(&[i]);
            let old_local = self
                .opt
                .local_cost(&self.boxes, &affected_edges, &affected_centers);
            let mut best: Option<(f64, Rect)> = None;
            for cand in targets {
                if (cand.x - old.x).abs() <= 1e-9 && (cand.y - old.y).abs() <= 1e-9 {
                    continue;
                }
                if !self.opt.node_valid(&self.boxes, i, cand)
                    || !self.opt.cross_order_preserved(&self.boxes, i, &cand)
                {
                    continue;
                }
                self.boxes[i] = cand;
                let new_local =
                    self.opt
                        .local_cost(&self.boxes, &affected_edges, &affected_centers);
                self.boxes[i] = old;
                let delta = new_local - old_local;
                if delta < -EPS && best.is_none_or(|(c, _)| delta < c) {
                    best = Some((delta, cand));
                }
            }
            if let Some((delta, cand)) = best {
                self.boxes[i] = cand;
                self.current_cost += delta;
                self.note_best();
                changed = true;
            }
        }
        changed
    }

    fn normalize_row_equidistance(&self, boxes: &mut [Rect]) -> bool {
        let n = boxes.len();
        if n < 3 {
            return false;
        }
        let rank_max = self.opt.ranks.iter().copied().max().unwrap_or(0);
        let mut any = false;
        for r in 0..=rank_max {
            let mut group: Vec<usize> = (0..n).filter(|&u| self.opt.ranks[u] == r).collect();
            if group.len() < 3 {
                continue;
            }
            group.sort_by(|&a, &b| {
                self.opt
                    .cross_start(&boxes[a])
                    .total_cmp(&self.opt.cross_start(&boxes[b]))
                    .then_with(|| a.cmp(&b))
            });
            let first_start = self.opt.cross_start(&boxes[group[0]]);
            let last_end = self.opt.cross_end(&boxes[*group.last().unwrap()]);
            let widths: f64 = group
                .iter()
                .map(|&u| self.opt.cross_extent(&boxes[u]))
                .sum();
            let gap = ((last_end - first_start - widths) / (group.len() - 1) as f64).max(NODE_GAP);
            let mut cursor = first_start;
            let mut candidate = boxes.to_vec();
            for &u in &group {
                let w = self.opt.cross_extent(&candidate[u]);
                candidate[u] = self.opt.rect_with_cross(&candidate[u], cursor + w / 2.0);
                cursor += w + gap;
            }
            if self.opt.all_valid(&candidate)
                && candidate
                    .iter()
                    .zip(boxes.iter())
                    .any(|(a, b)| (a.x - b.x).abs() > 1e-9 || (a.y - b.y).abs() > 1e-9)
            {
                boxes.copy_from_slice(&candidate);
                any = true;
            }
        }
        any
    }

    fn run(&mut self, seed: i64) -> Vec<Rect> {
        let n = self.boxes.len();
        if n <= 1 || self.opt.edges.is_empty() {
            return self.best_boxes.clone();
        }
        let passes = (OPT_NODE_PLACEMENT_ITERATIONS * (n as f64).sqrt()).ceil() as usize;
        let passes = passes.max(2);
        let mut temp = 2.0 * (n as f64).sqrt();
        let mut cooling = (OPT_FINAL_TEMPERATURE / temp).powf(1.0 / passes as f64);
        let mut placement_rng = Lcg48::new(derive_stream_seed(seed, STREAM_PLACEMENT));
        let mut compaction_rng = Lcg48::new(derive_stream_seed(seed, STREAM_COMPACTION));
        let mut jitter_rng = Lcg48::new(derive_stream_seed(seed, STREAM_JITTER));
        let sizeless_passes = passes / 2;
        let mut axis_vertical = false;
        for i in 0..sizeless_passes {
            self.optimize_pass(temp, false, &mut placement_rng, &mut jitter_rng);
            if i % OPT_COMPACTION_ITERATION == 0 {
                self.compact(
                    axis_vertical,
                    OPT_COMPACTION_FACTOR,
                    false,
                    false,
                    &mut compaction_rng,
                );
                axis_vertical = !axis_vertical;
            }
            temp *= cooling;
        }
        // Transition compactions inflate along both axes before the sized
        // phase, exactly as placeNodesOrthogonally does.
        self.compact(
            false,
            OPT_COMPACTION_FACTOR,
            true,
            true,
            &mut compaction_rng,
        );
        self.compact(true, OPT_COMPACTION_FACTOR, true, true, &mut compaction_rng);
        let first_sized = passes / 2 + 1;
        let mut end_sized = passes;
        let edge_count = self.opt.edges.len();
        if edge_count > 0
            && end_sized.saturating_sub(first_sized) > OPT_MAX_SIZED_PHASE_WORK / (2 * edge_count)
        {
            let sized_passes = (OPT_MAX_SIZED_PHASE_WORK / (2 * edge_count)).max(1);
            end_sized = first_sized + sized_passes;
            cooling = (OPT_FINAL_TEMPERATURE / temp).powf(1.0 / sized_passes as f64);
        }
        let mut quiet_passes = 0usize;
        for i in first_sized..end_sized {
            let changed = self.optimize_pass(temp, true, &mut placement_rng, &mut jitter_rng);
            if changed {
                quiet_passes = 0;
            } else {
                quiet_passes += 1;
                if quiet_passes >= OPT_MAX_QUIET_SIZED_PASSES {
                    break;
                }
            }
            if i % OPT_COMPACTION_ITERATION == 0 {
                let vi = if end_sized < passes {
                    first_sized
                        + (i - first_sized) * (passes - first_sized) / (end_sized - first_sized)
                } else {
                    i
                };
                let factor = (1.0
                    + 2.0 * (passes as f64 - vi as f64 - 30.0) / (0.5 * passes as f64))
                    .max(1.0);
                self.compact(axis_vertical, factor, true, false, &mut compaction_rng);
                axis_vertical = !axis_vertical;
            }
            temp *= cooling;
        }
        self.compact(false, 1.0, true, false, &mut compaction_rng);
        self.compact(true, 1.0, true, false, &mut compaction_rng);
        // Complete local compaction and alignment snapping along both axes.
        for _ in 0..2 {
            self.compact_local_axis(self.opt.flow_vertical);
            self.compact_local_axis(!self.opt.flow_vertical);
            self.align_snap_pass();
        }
        for _ in 0..OPT_FINAL_POLISH_PASSES {
            if !self.optimize_pass(0.0, true, &mut placement_rng, &mut jitter_rng) {
                break;
            }
        }
        self.compact_local_axis(self.opt.flow_vertical);
        self.compact_local_axis(!self.opt.flow_vertical);
        self.align_snap_pass();
        let mut best = self.best_boxes.clone();
        if self.normalize_row_equidistance(&mut best) {
            self.best_boxes = best;
        }
        self.best_boxes.clone()
    }
}

fn optimize_placement(
    boxes: &[Rect],
    specs: &[NodeSpec],
    edges: &[EdgeSpec],
    direction: Direction,
    ranks: &[usize],
    seed: i64,
) -> Vec<Rect> {
    if boxes.len() <= 1 || edges.is_empty() {
        return boxes.to_vec();
    }
    let mut run = OptimizerRun::new(boxes, specs, edges, direction, ranks);
    let result = run.run(seed);
    if result.len() == boxes.len() && result.iter().all(PlacementOptimizer::rect_sane) {
        result
    } else {
        boxes.to_vec()
    }
}

fn reorder_level(
    level: &mut [usize],
    adjacent: &[usize],
    nbrs: &[Vec<usize>],
    jitter: &[f64],
    n: usize,
) {
    let mut adj_pos = vec![f64::NAN; n];
    for (i, &u) in adjacent.iter().enumerate() {
        adj_pos[u] = i as f64;
    }
    let current: Vec<(usize, f64)> = level
        .iter()
        .enumerate()
        .map(|(i, &u)| (u, i as f64))
        .collect();
    let current_pos = |u: usize| {
        current
            .iter()
            .find(|(v, _)| *v == u)
            .map(|(_, p)| *p)
            .unwrap_or(0.0)
    };
    let mut keyed: Vec<(usize, f64, f64)> = level
        .iter()
        .map(|&u| {
            let mut sum = 0.0;
            let mut count = 0usize;
            for &w in &nbrs[u] {
                if adj_pos[w].is_finite() {
                    sum += adj_pos[w];
                    count += 1;
                }
            }
            let bary = if count > 0 {
                sum / count as f64
            } else {
                current_pos(u)
            };
            (u, bary, jitter[u])
        })
        .collect();
    keyed.sort_by(|a, b| {
        a.1.total_cmp(&b.1)
            .then_with(|| a.2.total_cmp(&b.2))
            .then_with(|| a.0.cmp(&b.0))
    });
    for (slot, item) in level.iter_mut().zip(keyed) {
        *slot = item.0;
    }
}

fn box_gap_distance(a: &Rect, b: &Rect) -> f64 {
    let dx = if a.right() < b.x {
        b.x - a.right()
    } else if b.right() < a.x {
        a.x - b.right()
    } else {
        0.0
    };
    let dy = if a.bottom() < b.y {
        b.y - a.bottom()
    } else if b.bottom() < a.y {
        a.y - b.bottom()
    } else {
        0.0
    };
    if dx == 0.0 {
        dy
    } else if dy == 0.0 {
        dx
    } else {
        (dx * dx + dy * dy).sqrt()
    }
}

fn max_edge_length(boxes: &[Rect], edges: &[EdgeSpec]) -> f64 {
    if edges.is_empty() {
        return 0.0;
    }
    let mut max_len = 0.0f64;
    for edge in edges {
        let d = if edge.u == edge.v {
            0.0
        } else {
            box_gap_distance(&boxes[edge.u], &boxes[edge.v])
        };
        max_len = max_len.max(d);
    }
    max_len.max(CONNECTED_NODE_GAP)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    fn point(self, r: &Rect) -> Pt {
        match self {
            Side::Top => (r.x + r.w / 2.0, r.y),
            Side::Right => (r.right(), r.y + r.h / 2.0),
            Side::Bottom => (r.x + r.w / 2.0, r.bottom()),
            Side::Left => (r.x, r.y + r.h / 2.0),
        }
    }
    fn normal(self) -> Pt {
        match self {
            Side::Top => (0.0, -1.0),
            Side::Right => (1.0, 0.0),
            Side::Bottom => (0.0, 1.0),
            Side::Left => (-1.0, 0.0),
        }
    }
    fn axis(self) -> u8 {
        match self {
            Side::Left | Side::Right => 0,
            Side::Top | Side::Bottom => 1,
        }
    }
    fn along_start(self, r: &Rect) -> f64 {
        match self {
            Side::Top | Side::Bottom => r.x,
            Side::Left | Side::Right => r.y,
        }
    }
    fn along_len(self, r: &Rect) -> f64 {
        match self {
            Side::Top | Side::Bottom => r.w,
            Side::Left | Side::Right => r.h,
        }
    }
    fn point_at(self, r: &Rect, along: f64) -> Pt {
        match self {
            Side::Top => (along, r.y),
            Side::Right => (r.right(), along),
            Side::Bottom => (along, r.bottom()),
            Side::Left => (r.x, along),
        }
    }
}

fn side_key(s: Side) -> u8 {
    match s {
        Side::Top => 0,
        Side::Right => 1,
        Side::Bottom => 2,
        Side::Left => 3,
    }
}

fn side_from_key(k: u8) -> Side {
    match k {
        0 => Side::Top,
        1 => Side::Right,
        2 => Side::Bottom,
        _ => Side::Left,
    }
}

fn facing_sides(a: &Rect, b: &Rect, direction: Direction) -> (Side, Side) {
    match direction {
        Direction::Down => {
            if b.cy() >= a.cy() {
                (Side::Bottom, Side::Top)
            } else {
                (Side::Top, Side::Bottom)
            }
        }
        Direction::Up => {
            if b.cy() <= a.cy() {
                (Side::Top, Side::Bottom)
            } else {
                (Side::Bottom, Side::Top)
            }
        }
        Direction::Right => {
            if b.cx() >= a.cx() {
                (Side::Right, Side::Left)
            } else {
                (Side::Left, Side::Right)
            }
        }
        Direction::Left => {
            if b.cx() <= a.cx() {
                (Side::Left, Side::Right)
            } else {
                (Side::Right, Side::Left)
            }
        }
    }
}

#[derive(Clone, Copy)]
struct EdgePort {
    src_side: Side,
    dst_side: Side,
    src_port: Pt,
    dst_port: Pt,
}

#[derive(Clone, Copy, Debug, Default)]
struct EdgeEndpointExt {
    anchor: Pt,
    exit: Pt,
}

#[derive(Clone, Copy, Debug, Default)]
struct EdgeExtensions {
    src: Option<EdgeEndpointExt>,
    dst: Option<EdgeEndpointExt>,
}

fn apply_table_anchor_to_port(
    node_box: &Rect,
    anchor: &TableAnchor,
    target: Pt,
    port: &mut EdgePort,
    is_src: bool,
) -> Option<EdgeEndpointExt> {
    if anchor.fw <= 0.0 || anchor.fh <= 0.0 || node_box.w <= 0.0 || node_box.h <= 0.0 {
        return None;
    }
    let cell = Rect {
        x: node_box.x + anchor.fx * node_box.w,
        y: node_box.y + anchor.fy * node_box.h,
        w: anchor.fw * node_box.w,
        h: anchor.fh * node_box.h,
    };
    let side = anchor.side.unwrap_or_else(|| {
        let dx = target.0 - cell.cx();
        let dy = target.1 - cell.cy();
        if dx.abs() >= dy.abs() {
            if dx >= 0.0 { Side::Right } else { Side::Left }
        } else if dy >= 0.0 {
            Side::Bottom
        } else {
            Side::Top
        }
    });
    let anchor_pt = side.point(&cell);
    let exit_pt = match side {
        Side::Left => (node_box.x, anchor_pt.1),
        Side::Right => (node_box.right(), anchor_pt.1),
        Side::Top => (anchor_pt.0, node_box.y),
        Side::Bottom => (anchor_pt.0, node_box.bottom()),
    };
    if is_src {
        port.src_side = side;
        port.src_port = exit_pt;
    } else {
        port.dst_side = side;
        port.dst_port = exit_pt;
    }
    Some(EdgeEndpointExt {
        anchor: anchor_pt,
        exit: exit_pt,
    })
}

fn apply_table_anchors(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    ports: &mut [EdgePort],
    cluster_boxes: Option<&[Rect]>,
) -> Vec<EdgeExtensions> {
    let mut out = vec![EdgeExtensions::default(); edges.len()];
    for (ei, edge) in edges.iter().enumerate() {
        if ei >= ports.len() || edge.u == edge.v {
            continue;
        }
        let target_for_src = if let Some(ci) = edge.head_cluster {
            cluster_boxes
                .and_then(|cb| cb.get(ci))
                .map(|b| (b.cx(), b.cy()))
        } else {
            boxes.get(edge.v).map(|b| (b.cx(), b.cy()))
        };
        let target_for_dst = if let Some(ci) = edge.tail_cluster {
            cluster_boxes
                .and_then(|cb| cb.get(ci))
                .map(|b| (b.cx(), b.cy()))
        } else {
            boxes.get(edge.u).map(|b| (b.cx(), b.cy()))
        };
        if edge.tail_cluster.is_none() {
            if let (Some(anchor), Some(box_), Some(target)) =
                (edge.tail_anchor.as_ref(), boxes.get(edge.u), target_for_src)
            {
                out[ei].src =
                    apply_table_anchor_to_port(box_, anchor, target, &mut ports[ei], true);
            }
        }
        if edge.head_cluster.is_none() {
            if let (Some(anchor), Some(box_), Some(target)) =
                (edge.head_anchor.as_ref(), boxes.get(edge.v), target_for_dst)
            {
                out[ei].dst =
                    apply_table_anchor_to_port(box_, anchor, target, &mut ports[ei], false);
            }
        }
    }
    out
}

fn apply_port_extensions(
    routes: &mut [Vec<Pt>],
    edges: &[EdgeSpec],
    extensions: &[EdgeExtensions],
) {
    for (ei, _edge) in edges.iter().enumerate() {
        let Some(ext) = extensions.get(ei) else {
            continue;
        };
        let Some(route) = routes.get_mut(ei) else {
            continue;
        };
        if route.len() < 2 {
            continue;
        }
        if let Some(src) = ext.src {
            if !point_nearly_equal(src.anchor, src.exit) {
                let first = route[0];
                if point_nearly_equal(first, src.exit) {
                    route.insert(0, src.anchor);
                } else {
                    let mut with_ext = Vec::with_capacity(route.len() + 2);
                    with_ext.push(src.anchor);
                    with_ext.push(src.exit);
                    with_ext.extend(route.iter().copied());
                    *route = simplify_polyline(with_ext);
                }
            }
        }
        if let Some(dst) = ext.dst {
            if !point_nearly_equal(dst.anchor, dst.exit) {
                let last = *route.last().unwrap();
                if point_nearly_equal(last, dst.exit) {
                    route.push(dst.anchor);
                } else {
                    let mut with_ext = route.clone();
                    with_ext.push(dst.exit);
                    with_ext.push(dst.anchor);
                    *route = simplify_polyline(with_ext);
                }
            }
        }
    }
}

/// TALA-like snap positions on one node side: quarter, midpoint and
/// three-quarter positions, pulled inward to keep MinPortClearance from the
/// corners whenever the side is long enough for three distinct snap ports.
fn side_snap_offsets(side_len: f64) -> [f64; 3] {
    let raw = [side_len * 0.25, side_len * 0.5, side_len * 0.75];
    let avail = side_len - 2.0 * MIN_PORT_CLEARANCE;
    if avail > EPS {
        let lo = MIN_PORT_CLEARANCE;
        let hi = side_len - MIN_PORT_CLEARANCE;
        let clamped = [
            raw[0].clamp(lo, hi),
            raw[1].clamp(lo, hi),
            raw[2].clamp(lo, hi),
        ];
        if clamped[0] < clamped[1] - EPS && clamped[1] < clamped[2] - EPS {
            return clamped;
        }
    }
    raw
}

/// Slot assignment follows TALA's side spacing rule: single edges use the
/// midpoint, up to three edges use the side snap ports (ordered slots), and
/// larger fan-outs spread at most SideEdgeSpacing (40pt) apart while keeping
/// MinPortClearance (20pt) corner clearance whenever the side allows it.
fn port_offsets(side_len: f64, count: usize) -> Vec<f64> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![side_len / 2.0];
    }
    if count == 2 {
        let snap = side_snap_offsets(side_len);
        return vec![snap[0], snap[2]];
    }
    if count == 3 {
        return side_snap_offsets(side_len).to_vec();
    }
    let available = side_len - 2.0 * MIN_PORT_CLEARANCE;
    if available > EPS {
        let pitch = (available / (count - 1) as f64).min(SIDE_EDGE_SPACING);
        let span = pitch * (count - 1) as f64;
        let start = (side_len - span) / 2.0;
        (0..count).map(|i| start + pitch * i as f64).collect()
    } else {
        (1..=count)
            .map(|i| side_len * i as f64 / (count + 1) as f64)
            .collect()
    }
}

fn assign_edge_ports(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    direction: Direction,
    shapes: &[ShapeSpec],
) -> Vec<EdgePort> {
    let mut ports = vec![
        EdgePort {
            src_side: Side::Bottom,
            dst_side: Side::Top,
            src_port: (0.0, 0.0),
            dst_port: (0.0, 0.0),
        };
        edges.len()
    ];
    #[derive(Clone, Copy)]
    struct Slot {
        edge: usize,
        is_src: bool,
        other: usize,
        side: Side,
    }
    let mut groups: BTreeMap<(usize, u8), Vec<Slot>> = BTreeMap::new();
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u == edge.v || edge.tail_cluster.is_some() || edge.head_cluster.is_some() {
            continue;
        }
        let (src_side, dst_side) = facing_sides(&boxes[edge.u], &boxes[edge.v], direction);
        ports[ei] = EdgePort {
            src_side,
            dst_side,
            src_port: src_side.point(&boxes[edge.u]),
            dst_port: dst_side.point(&boxes[edge.v]),
        };
        groups
            .entry((edge.u, side_key(src_side)))
            .or_default()
            .push(Slot {
                edge: ei,
                is_src: true,
                other: edge.v,
                side: src_side,
            });
        groups
            .entry((edge.v, side_key(dst_side)))
            .or_default()
            .push(Slot {
                edge: ei,
                is_src: false,
                other: edge.u,
                side: dst_side,
            });
    }
    for ((node, _), mut slots) in groups {
        let side = slots[0].side;
        let node_box = &boxes[node];
        slots.sort_by(|a, b| {
            let oa = &boxes[a.other];
            let ob = &boxes[b.other];
            let ca = match side {
                Side::Top | Side::Bottom => oa.cx(),
                Side::Left | Side::Right => oa.cy(),
            };
            let cb = match side {
                Side::Top | Side::Bottom => ob.cx(),
                Side::Left | Side::Right => ob.cy(),
            };
            ca.total_cmp(&cb)
                .then_with(|| a.other.cmp(&b.other))
                .then_with(|| a.edge.cmp(&b.edge))
                .then_with(|| a.is_src.cmp(&b.is_src))
        });
        let spec = shapes.get(node);
        let mut points: Vec<Pt> = match spec {
            Some(s) if s.kind != TalaShapeKind::Rect => {
                shape_side_ports(s, node_box, side, slots.len())
            }
            _ => {
                let offsets = port_offsets(side.along_len(node_box), slots.len());
                let base = side.along_start(node_box);
                offsets
                    .into_iter()
                    .map(|off| side.point_at(node_box, base + off))
                    .collect()
            }
        };
        // With two edges on a side, an edge whose target is exactly aligned
        // with the side midpoint keeps the center port (straight route); the
        // other edge uses a spaced port on its target's side of the midpoint.
        if points.len() == 2 {
            let is_rect = spec.is_none_or(|s| s.kind == TalaShapeKind::Rect);
            if is_rect {
                let center_cross = match side {
                    Side::Top | Side::Bottom => node_box.cx(),
                    Side::Left | Side::Right => node_box.cy(),
                };
                let target_cross = |slot: &Slot| match side {
                    Side::Top | Side::Bottom => boxes[slot.other].cx(),
                    Side::Left | Side::Right => boxes[slot.other].cy(),
                };
                let aligned = slots
                    .iter()
                    .position(|slot| (target_cross(slot) - center_cross).abs() <= OPT_ALIGN_EPS);
                if let Some(ai) = aligned {
                    let oi = 1 - ai;
                    let mid = side.point(node_box);
                    let off = side_snap_offsets(side.along_len(node_box))[0]
                        .min(SIDE_EDGE_SPACING)
                        .max(MIN_PORT_CLEARANCE);
                    let base = side.along_start(node_box);
                    let len = side.along_len(node_box);
                    let mid_along = base + len / 2.0;
                    let other_cross = target_cross(&slots[oi]);
                    let other_along = if other_cross < center_cross {
                        (mid_along - off).max(base + MIN_PORT_CLEARANCE)
                    } else {
                        (mid_along + off).min(base + len - MIN_PORT_CLEARANCE)
                    };
                    points[ai] = mid;
                    points[oi] = side.point_at(node_box, other_along);
                }
            }
        }
        for (slot, p) in slots.iter().zip(points) {
            if slot.is_src {
                ports[slot.edge].src_port = p;
            } else {
                ports[slot.edge].dst_port = p;
            }
        }
    }
    ports
}

#[derive(Clone, Copy)]
struct RouteCosts {
    turn: f64,
    crossing: f64,
    non_center: f64,
}

fn routing_costs(boxes: &[Rect], edges: &[EdgeSpec]) -> RouteCosts {
    let max_len = max_edge_length(boxes, edges);
    let e = edges.len() as f64;
    let turn = ROUTING_TURN_COST_FACTOR * e * max_len;
    let crossing =
        (ROUTING_CROSSING_COST_WEIGHT * e * max_len).max(ROUTING_CROSSING_TURN_FLOOR * turn);
    let mut min_dim = f64::INFINITY;
    for b in boxes {
        if b.w > EPS {
            min_dim = min_dim.min(b.w);
        }
        if b.h > EPS {
            min_dim = min_dim.min(b.h);
        }
    }
    let base = ROUTING_CENTER_PORT_MULTIPLIER * e * max_len;
    let non_center = if min_dim.is_finite() {
        base.max(min_dim / 3.0)
    } else {
        base
    };
    RouteCosts {
        turn,
        crossing,
        non_center,
    }
}

fn port_is_center(box_: &Rect, side: Side, p: Pt) -> bool {
    let mid = side.point(box_);
    (mid.0 - p.0).abs() < 1e-6 && (mid.1 - p.1).abs() < 1e-6
}

fn noncenter_penalty(box_: &Rect, side: Side, p: Pt, costs: &RouteCosts) -> f64 {
    if port_is_center(box_, side, p) {
        0.0
    } else {
        costs.non_center
    }
}

fn route_length(points: &[Pt]) -> f64 {
    points
        .windows(2)
        .map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs())
        .sum()
}

fn route_bends(points: &[Pt]) -> usize {
    points.len().saturating_sub(2)
}

fn point_nearly_equal(a: Pt, b: Pt) -> bool {
    (a.0 - b.0).abs() <= 1e-7 && (a.1 - b.1).abs() <= 1e-7
}

fn routing_segments_cross(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    if point_nearly_equal(a, c)
        || point_nearly_equal(a, d)
        || point_nearly_equal(b, c)
        || point_nearly_equal(b, d)
    {
        return false;
    }
    let abc = orientation(a, b, c);
    let abd = orientation(a, b, d);
    if equal_signs(abc, abd) {
        return false;
    }
    let cda = orientation(c, d, a);
    let cdb = orientation(c, d, b);
    if equal_signs(cda, cdb) {
        return false;
    }
    if (a.0 - b.0).abs() < EPS && (a.0 - c.0).abs() < EPS && (a.0 - d.0).abs() < EPS {
        return false;
    }
    if (a.1 - b.1).abs() < EPS && (a.1 - c.1).abs() < EPS && (a.1 - d.1).abs() < EPS {
        return false;
    }
    true
}

fn crossing_count_polyline(points: &[Pt], routed_segments: &[(Pt, Pt)]) -> usize {
    let mut count = 0usize;
    for seg in points.windows(2) {
        for &(c, d) in routed_segments {
            if routing_segments_cross(seg[0], seg[1], c, d) {
                count += 1;
            }
        }
    }
    count
}

struct OvgGrid {
    xs: Vec<f64>,
    ys: Vec<f64>,
    nx: usize,
    ny: usize,
    open: Vec<bool>,
    neighbors: Vec<[u32; 4]>,
}

impl OvgGrid {
    fn build(
        boxes: &[Rect],
        edges: &[EdgeSpec],
        ports: &[EdgePort],
        shapes: &[ShapeSpec],
        clearance: f64,
    ) -> Self {
        let mut xs: Vec<f64> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        for b in boxes {
            let xsnap = side_snap_offsets(b.w);
            xs.push(b.x);
            for off in xsnap {
                xs.push(b.x + off);
            }
            xs.push(b.right());
            let ysnap = side_snap_offsets(b.h);
            ys.push(b.y);
            for off in ysnap {
                ys.push(b.y + off);
            }
            ys.push(b.bottom());
            xs.push(b.cx());
            ys.push(b.cy());
            // Perimeter nodes at the routing clearance boundary.
            let pad = if clearance > 0.0 {
                clearance
            } else {
                MIN_PORT_CLEARANCE
            };
            xs.push(b.x - pad);
            xs.push(b.right() + pad);
            ys.push(b.y - pad);
            ys.push(b.bottom() + pad);
        }
        // Count parallel edges per node pair for tunnel lane allocation.
        let mut pair_counts: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for edge in edges.iter() {
            if edge.u == edge.v {
                continue;
            }
            let key = (edge.u.min(edge.v), edge.u.max(edge.v));
            *pair_counts.entry(key).or_insert(0) += 1;
        }
        for (ei, edge) in edges.iter().enumerate() {
            if edge.u == edge.v {
                continue;
            }
            let p = &ports[ei];
            let ns = p.src_side.normal();
            let nt = p.dst_side.normal();
            let off_s = port_offset_point(
                shapes.get(edge.u),
                &boxes[edge.u],
                p.src_port,
                p.src_side,
                MIN_PORT_CLEARANCE,
            );
            let off_t = port_offset_point(
                shapes.get(edge.v),
                &boxes[edge.v],
                p.dst_port,
                p.dst_side,
                MIN_PORT_CLEARANCE,
            );
            let _ = (ns, nt);
            for pt in [p.src_port, p.dst_port, off_s, off_t] {
                xs.push(pt.0);
                ys.push(pt.1);
            }
            let a = &boxes[edge.u];
            let b = &boxes[edge.v];
            if a.right() < b.x - EPS {
                xs.push((a.right() + b.x) / 2.0);
            } else if b.right() < a.x - EPS {
                xs.push((b.right() + a.x) / 2.0);
            }
            if a.bottom() < b.y - EPS {
                ys.push((a.bottom() + b.y) / 2.0);
            } else if b.bottom() < a.y - EPS {
                ys.push((b.bottom() + a.y) / 2.0);
            }
            // Tunnel nodes: interior lanes through the open corridor between
            // the facing sides of the two endpoint nodes.
            let key = (edge.u.min(edge.v), edge.u.max(edge.v));
            let lanes = pair_counts.get(&key).copied().unwrap_or(1).clamp(1, 2);
            let push_tunnels = |lo: f64, hi: f64, out: &mut Vec<f64>| {
                if hi - lo > 2.0 * MIN_PORT_CLEARANCE + EPS {
                    for i in 1..=lanes {
                        let f = i as f64 / (lanes + 1) as f64;
                        out.push(lo + (hi - lo) * f);
                    }
                }
            };
            if a.right() < b.x - EPS {
                push_tunnels(a.right(), b.x, &mut xs);
            } else if b.right() < a.x - EPS {
                push_tunnels(b.right(), a.x, &mut xs);
            }
            if a.bottom() < b.y - EPS {
                push_tunnels(a.bottom(), b.y, &mut ys);
            } else if b.bottom() < a.y - EPS {
                push_tunnels(b.bottom(), a.y, &mut ys);
            }
        }
        sort_dedup(&mut xs);
        sort_dedup(&mut ys);
        let (min_x, max_x) = (xs[0], *xs.last().unwrap());
        let (min_y, max_y) = (ys[0], *ys.last().unwrap());
        for layer in 1..=OVG_BOUNDARY_LAYERS {
            let d = OVG_PADDING * layer as f64;
            xs.push(min_x - d);
            xs.push(max_x + d);
            ys.push(min_y - d);
            ys.push(max_y + d);
        }
        xs.push(min_x - OVG_OVERSHOOT);
        xs.push(max_x + OVG_OVERSHOOT);
        ys.push(min_y - OVG_OVERSHOOT);
        ys.push(max_y + OVG_OVERSHOOT);
        sort_dedup(&mut xs);
        sort_dedup(&mut ys);
        let nx = xs.len();
        let ny = ys.len();
        let obstacles: Vec<Rect> = boxes.iter().map(|b| b.inflated(clearance)).collect();
        let mut open = vec![true; nx * ny];
        for o in &obstacles {
            for ix in 0..nx {
                let x = xs[ix];
                if !(x > o.x + EPS && x < o.right() - EPS) {
                    continue;
                }
                for iy in 0..ny {
                    let y = ys[iy];
                    if y > o.y + EPS && y < o.bottom() - EPS {
                        open[ix * ny + iy] = false;
                    }
                }
            }
        }
        let mut neighbors = vec![[u32::MAX; 4]; nx * ny];
        for iy in 0..ny {
            let y = ys[iy];
            let mut prev: Option<(usize, f64)> = None;
            for ix in 0..nx {
                let id = ix * ny + iy;
                if !open[id] {
                    continue;
                }
                let x = xs[ix];
                if let Some((pid, px)) = prev {
                    if segment_clear((px, y), (x, y), &obstacles) {
                        neighbors[pid][1] = id as u32;
                        neighbors[id][0] = pid as u32;
                    }
                }
                prev = Some((id, x));
            }
        }
        for ix in 0..nx {
            let x = xs[ix];
            let mut prev: Option<(usize, f64)> = None;
            for iy in 0..ny {
                let id = ix * ny + iy;
                if !open[id] {
                    continue;
                }
                let y = ys[iy];
                if let Some((pid, py)) = prev {
                    if segment_clear((x, py), (x, y), &obstacles) {
                        neighbors[pid][3] = id as u32;
                        neighbors[id][2] = pid as u32;
                    }
                }
                prev = Some((id, y));
            }
        }
        OvgGrid {
            xs,
            ys,
            nx,
            ny,
            open,
            neighbors,
        }
    }
}

struct CrossingIndex {
    crossed_by_v: Vec<u16>,
    crossed_by_h: Vec<u16>,
    parallel_h: Vec<u16>,
    parallel_v: Vec<u16>,
    segments: Vec<(Pt, Pt)>,
    ny: usize,
}

impl CrossingIndex {
    fn new(nodes: usize, _nx: usize, ny: usize) -> Self {
        CrossingIndex {
            crossed_by_v: vec![0; nodes],
            crossed_by_h: vec![0; nodes],
            parallel_h: vec![0; nodes],
            parallel_v: vec![0; nodes],
            segments: Vec::new(),
            ny,
        }
    }
    fn add_route(&mut self, grid: &OvgGrid, route: &[Pt]) {
        let simplified = simplify_polyline(route.to_vec());
        for seg in simplified.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            if (a.0 - b.0).abs() < EPS && (a.1 - b.1).abs() > EPS {
                if let (Some(ix), Some(iy0), Some(iy1)) = (
                    coord_index(&grid.xs, a.0),
                    coord_index(&grid.ys, a.1),
                    coord_index(&grid.ys, b.1),
                ) {
                    let (lo, hi) = if iy0 < iy1 { (iy0, iy1) } else { (iy1, iy0) };
                    for iy in lo + 1..hi {
                        let id = ix * self.ny + iy;
                        self.crossed_by_v[id] = self.crossed_by_v[id].saturating_add(1);
                    }
                    for iy in lo..hi {
                        let id_low = ix * self.ny + iy;
                        if grid.neighbors[id_low][3] != u32::MAX {
                            self.parallel_v[id_low] = self.parallel_v[id_low].saturating_add(1);
                        }
                    }
                }
                self.segments.push((a, b));
            } else if (a.1 - b.1).abs() < EPS && (a.0 - b.0).abs() > EPS {
                if let (Some(iy), Some(ix0), Some(ix1)) = (
                    coord_index(&grid.ys, a.1),
                    coord_index(&grid.xs, a.0),
                    coord_index(&grid.xs, b.0),
                ) {
                    let (lo, hi) = if ix0 < ix1 { (ix0, ix1) } else { (ix1, ix0) };
                    for ix in lo + 1..hi {
                        let id = ix * self.ny + iy;
                        self.crossed_by_h[id] = self.crossed_by_h[id].saturating_add(1);
                    }
                    for ix in lo..hi {
                        let id_left = ix * self.ny + iy;
                        if grid.neighbors[id_left][1] != u32::MAX {
                            self.parallel_h[id_left] = self.parallel_h[id_left].saturating_add(1);
                        }
                    }
                }
                self.segments.push((a, b));
            } else if !point_nearly_equal(a, b) {
                self.segments.push((a, b));
            }
        }
    }
    fn crossing_at_vertex(&self, id: usize, arrival_axis: u8) -> u32 {
        if arrival_axis == 0 {
            self.crossed_by_v[id] as u32
        } else {
            self.crossed_by_h[id] as u32
        }
    }
    /// Exact crossing cost for one OVG grid step: perpendicular crossings at
    /// the arrival vertex plus parallel overlapping routed intervals on the
    /// grid edge.  Because the grid contains every coordinate, perpendicular
    /// intersections always happen at grid vertices; the arrival-vertex rule
    /// charges each crossing once (not again when departing the vertex).
    fn edge_crossings(&self, id: usize, nid: usize, slot: usize, arrival_axis: u8) -> u32 {
        let mut crossings = if arrival_axis == 0 {
            self.crossed_by_v[nid] as u32
        } else {
            self.crossed_by_h[nid] as u32
        };
        let key = match slot {
            1 => id,
            0 => nid,
            3 => id,
            2 => nid,
            _ => id,
        };
        if arrival_axis == 0 {
            crossings += self.parallel_h[key] as u32;
        } else {
            crossings += self.parallel_v[key] as u32;
        }
        crossings
    }
}

struct SearchScratch {
    dist: Vec<f64>,
    bends: Vec<u32>,
    parent: Vec<usize>,
    touched: Vec<usize>,
}

impl SearchScratch {
    fn new(nodes: usize) -> Self {
        let states = nodes * 2;
        SearchScratch {
            dist: vec![f64::INFINITY; states],
            bends: vec![u32::MAX; states],
            parent: vec![usize::MAX; states],
            touched: Vec::new(),
        }
    }
    fn reset(&mut self) {
        for &st in &self.touched {
            self.dist[st] = f64::INFINITY;
            self.bends[st] = u32::MAX;
            self.parent[st] = usize::MAX;
        }
        self.touched.clear();
    }
}

#[derive(Clone, Copy)]
struct HeapItem {
    cost: f64,
    priority: f64,
    bends: u32,
    state: usize,
}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost
            && self.priority == other.priority
            && self.bends == other.bends
            && self.state == other.state
    }
}
impl Eq for HeapItem {}
impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .priority
            .total_cmp(&self.priority)
            .then_with(|| other.cost.total_cmp(&self.cost))
            .then_with(|| other.bends.cmp(&self.bends))
            .then_with(|| other.state.cmp(&self.state))
    }
}
impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn route_respects_port_directions(route: &[Pt], p: &EdgePort) -> bool {
    if route.len() < 2 {
        return false;
    }
    let ns = p.src_side.normal();
    let nt = p.dst_side.normal();
    let d0 = (route[1].0 - route[0].0, route[1].1 - route[0].1);
    if d0.0 * ns.0 + d0.1 * ns.1 <= EPS {
        return false;
    }
    let last = route.len() - 1;
    let dl = (
        route[last].0 - route[last - 1].0,
        route[last].1 - route[last - 1].1,
    );
    dl.0 * nt.0 + dl.1 * nt.1 < -EPS
}

fn route_orthogonal_and_clear(
    route: &[Pt],
    boxes: &[Rect],
    edge_u: usize,
    edge_v: usize,
    inflate_non_endpoints: bool,
) -> bool {
    if route.len() < 2 {
        return false;
    }
    for seg in route.windows(2) {
        if (seg[0].0 - seg[1].0).abs() > EPS && (seg[0].1 - seg[1].1).abs() > EPS {
            return false;
        }
        if (seg[0].0 - seg[1].0).abs() < EPS && (seg[0].1 - seg[1].1).abs() < EPS {
            return false;
        }
    }
    for (ni, b) in boxes.iter().enumerate() {
        let check_box = if inflate_non_endpoints && ni != edge_u && ni != edge_v {
            b.inflated(MIN_ROUTE_NODE_CLEARANCE)
        } else {
            *b
        };
        for seg in route.windows(2) {
            if segment_enters_box(seg[0], seg[1], &check_box) {
                return false;
            }
        }
    }
    true
}

fn quick_straight_route(
    boxes: &[Rect],
    edge_u: usize,
    edge_v: usize,
    p: &EdgePort,
    costs: &RouteCosts,
    routed_segments: &[(Pt, Pt)],
) -> Option<(Vec<Pt>, f64)> {
    if edge_u == edge_v {
        return None;
    }
    let ns = p.src_side.normal();
    let nt = p.dst_side.normal();
    if (ns.0 + nt.0).abs() > EPS || (ns.1 + nt.1).abs() > EPS {
        return None;
    }
    let ps = p.src_port;
    let pt = p.dst_port;
    let horizontal = ns.0 != 0.0;
    if horizontal {
        if (ps.1 - pt.1).abs() > 1e-6 {
            return None;
        }
    } else if (ps.0 - pt.0).abs() > 1e-6 {
        return None;
    }
    let dx = pt.0 - ps.0;
    let dy = pt.1 - ps.1;
    let dist = dx.abs() + dy.abs();
    if dist <= MIN_PORT_CLEARANCE + EPS {
        return None;
    }
    if dx * ns.0 + dy * ns.1 <= EPS {
        return None;
    }
    for (ni, b) in boxes.iter().enumerate() {
        if ni == edge_u || ni == edge_v {
            if segment_enters_box(ps, pt, b) {
                return None;
            }
            continue;
        }
        if segment_enters_box(ps, pt, &b.inflated(MIN_ROUTE_NODE_CLEARANCE)) {
            return None;
        }
    }
    let route = vec![ps, pt];
    let crossings = crossing_count_polyline(&route, routed_segments);
    let non_center = noncenter_penalty(&boxes[edge_u], p.src_side, ps, costs)
        + noncenter_penalty(&boxes[edge_v], p.dst_side, pt, costs);
    let cost = dist + crossings as f64 * costs.crossing + non_center;
    Some((route, cost))
}

fn l_route_candidates(ps: Pt, off_s: Pt, pt: Pt, off_t: Pt) -> Vec<Vec<Pt>> {
    let mut out = Vec::new();
    let elbow1 = (off_t.0, off_s.1);
    out.push(simplify_polyline(vec![ps, off_s, elbow1, off_t, pt]));
    let elbow2 = (off_s.0, off_t.1);
    out.push(simplify_polyline(vec![ps, off_s, elbow2, off_t, pt]));
    out
}

fn points_lex_less(a: &[Pt], b: &[Pt]) -> bool {
    for (pa, pb) in a.iter().zip(b.iter()) {
        if pa.0 != pb.0 {
            return pa.0 < pb.0;
        }
        if pa.1 != pb.1 {
            return pa.1 < pb.1;
        }
    }
    a.len() < b.len()
}

fn best_l_route(
    boxes: &[Rect],
    edge_u: usize,
    edge_v: usize,
    p: &EdgePort,
    costs: &RouteCosts,
    routed_segments: &[(Pt, Pt)],
    inflate_non_endpoints: bool,
    shapes: &[ShapeSpec],
) -> Option<(Vec<Pt>, f64, usize)> {
    if edge_u == edge_v {
        return None;
    }
    let off_s = port_offset_point(
        shapes.get(edge_u),
        &boxes[edge_u],
        p.src_port,
        p.src_side,
        MIN_PORT_CLEARANCE,
    );
    let off_t = port_offset_point(
        shapes.get(edge_v),
        &boxes[edge_v],
        p.dst_port,
        p.dst_side,
        MIN_PORT_CLEARANCE,
    );
    let mut best: Option<(Vec<Pt>, f64, usize)> = None;
    for cand in l_route_candidates(p.src_port, off_s, p.dst_port, off_t) {
        if !route_respects_port_directions(&cand, p) {
            continue;
        }
        if !route_orthogonal_and_clear(&cand, boxes, edge_u, edge_v, inflate_non_endpoints) {
            continue;
        }
        let crossings = crossing_count_polyline(&cand, routed_segments);
        let non_center = noncenter_penalty(&boxes[edge_u], p.src_side, p.src_port, costs)
            + noncenter_penalty(&boxes[edge_v], p.dst_side, p.dst_port, costs);
        let cost = route_length(&cand)
            + route_bends(&cand) as f64 * costs.turn
            + crossings as f64 * costs.crossing
            + non_center;
        let better = match &best {
            None => true,
            Some((bc, bcost, _)) => {
                cost < *bcost - 1e-9
                    || ((cost - *bcost).abs() <= 1e-9 && points_lex_less(&cand, bc))
            }
        };
        if better {
            best = Some((cand, cost, crossings));
        }
    }
    best
}

fn fallback_route(
    boxes: &[Rect],
    edge_u: usize,
    edge_v: usize,
    p: &EdgePort,
    direction: Direction,
    costs: &RouteCosts,
    shapes: &[ShapeSpec],
) -> (Vec<Pt>, f64) {
    let ps = p.src_port;
    let pt = p.dst_port;
    let off_s = port_offset_point(
        shapes.get(edge_u),
        &boxes[edge_u],
        ps,
        p.src_side,
        MIN_PORT_CLEARANCE,
    );
    let off_t = port_offset_point(
        shapes.get(edge_v),
        &boxes[edge_v],
        pt,
        p.dst_side,
        MIN_PORT_CLEARANCE,
    );
    let mut route = if (ps.0 - pt.0).abs() < EPS || (ps.1 - pt.1).abs() < EPS {
        vec![ps, pt]
    } else {
        let mid = if direction.vertical() {
            (ps.0, pt.1)
        } else {
            (pt.0, ps.1)
        };
        simplify_polyline(vec![ps, mid, pt])
    };
    if route.len() < 2 {
        let mid = (off_s.0, off_t.1);
        route = simplify_polyline(vec![ps, off_s, mid, off_t, pt]);
    }
    if route.len() < 2 {
        route = vec![ps, pt];
    }
    let non_center = noncenter_penalty(&boxes[edge_u], p.src_side, ps, costs)
        + noncenter_penalty(&boxes[edge_v], p.dst_side, pt, costs);
    let cost = route_length(&route) + route_bends(&route) as f64 * costs.turn + non_center;
    (route, cost)
}

fn dijkstra_route(
    grid: &OvgGrid,
    crossing: &CrossingIndex,
    scratch: &mut SearchScratch,
    edge_u: usize,
    edge_v: usize,
    p: &EdgePort,
    boxes: &[Rect],
    costs: &RouteCosts,
    shapes: &[ShapeSpec],
) -> Option<(Vec<Pt>, f64)> {
    let ps = p.src_port;
    let pt = p.dst_port;
    let off_s = port_offset_point(
        shapes.get(edge_u),
        &boxes[edge_u],
        ps,
        p.src_side,
        MIN_PORT_CLEARANCE,
    );
    let off_t = port_offset_point(
        shapes.get(edge_v),
        &boxes[edge_v],
        pt,
        p.dst_side,
        MIN_PORT_CLEARANCE,
    );
    let ix_s = coord_index(&grid.xs, off_s.0)?;
    let iy_s = coord_index(&grid.ys, off_s.1)?;
    let id_s = ix_s * grid.ny + iy_s;
    if !grid.open[id_s] {
        return None;
    }
    let ix_t = coord_index(&grid.xs, off_t.0)?;
    let iy_t = coord_index(&grid.ys, off_t.1)?;
    let id_t = ix_t * grid.ny + iy_t;
    if !grid.open[id_t] {
        return None;
    }
    let start_axis = p.src_side.axis();
    let goal_axis = p.dst_side.axis();
    let start_state = id_s * 2 + start_axis as usize;
    let start_cost = MIN_PORT_CLEARANCE
        + noncenter_penalty(&boxes[edge_u], p.src_side, ps, costs)
        + crossing.crossing_at_vertex(id_s, start_axis) as f64 * costs.crossing;
    scratch.dist[start_state] = start_cost;
    scratch.bends[start_state] = 0;
    scratch.parent[start_state] = usize::MAX;
    scratch.touched.push(start_state);
    let mut heap: BinaryHeap<HeapItem> = BinaryHeap::new();
    heap.push(HeapItem {
        cost: start_cost,
        priority: start_cost + (off_t.0 - off_s.0).abs() + (off_t.1 - off_s.1).abs(),
        bends: 0,
        state: start_state,
    });
    let mut best_total = f64::INFINITY;
    let mut best_bends = u32::MAX;
    let mut best_state = usize::MAX;
    while let Some(item) = heap.pop() {
        let st = item.state;
        let cur_cost = scratch.dist[st];
        if item.cost > cur_cost + 1e-9 {
            continue;
        }
        if (item.cost - cur_cost).abs() <= 1e-9 && item.bends > scratch.bends[st] {
            continue;
        }
        if item.priority > best_total + 1e-9 {
            break;
        }
        let id = st / 2;
        let cur_axis = (st % 2) as u8;
        if id == id_t {
            let turn = if cur_axis == goal_axis {
                0.0
            } else {
                costs.turn
            };
            let bend_add = u32::from(cur_axis != goal_axis);
            let total = item.cost
                + turn
                + MIN_PORT_CLEARANCE
                + noncenter_penalty(&boxes[edge_v], p.dst_side, pt, costs);
            let total_bends = item.bends + bend_add;
            if total < best_total - 1e-9
                || ((total - best_total).abs() <= 1e-9 && total_bends < best_bends)
            {
                best_total = total;
                best_bends = total_bends;
                best_state = st;
            }
            continue;
        }
        let ix = id / grid.ny;
        let iy = id % grid.ny;
        for slot in 0..4usize {
            let nid = grid.neighbors[id][slot];
            if nid == u32::MAX {
                continue;
            }
            let nid = nid as usize;
            let axis: u8 = if slot < 2 { 0 } else { 1 };
            let nix = nid / grid.ny;
            let niy = nid % grid.ny;
            let len = (grid.xs[nix] - grid.xs[ix]).abs() + (grid.ys[niy] - grid.ys[iy]).abs();
            let turn = if axis == cur_axis { 0.0 } else { costs.turn };
            let bend_add = u32::from(axis != cur_axis);
            let cross = crossing.edge_crossings(id, nid, slot, axis) as f64 * costs.crossing;
            let nd = item.cost + len + turn + cross;
            let nb = item.bends + bend_add;
            let ns_state = nid * 2 + axis as usize;
            let old = scratch.dist[ns_state];
            let better = old.is_infinite()
                || nd < old - 1e-9
                || ((nd - old).abs() <= 1e-9 && nb < scratch.bends[ns_state]);
            if better {
                if old.is_infinite() {
                    scratch.touched.push(ns_state);
                }
                scratch.dist[ns_state] = nd;
                scratch.bends[ns_state] = nb;
                scratch.parent[ns_state] = st;
                let h = (off_t.0 - grid.xs[nix]).abs() + (off_t.1 - grid.ys[niy]).abs();
                heap.push(HeapItem {
                    cost: nd,
                    priority: nd + h,
                    bends: nb,
                    state: ns_state,
                });
            }
        }
    }
    if best_state == usize::MAX {
        scratch.reset();
        return None;
    }
    let mut states_path = Vec::new();
    let mut cur = best_state;
    loop {
        states_path.push(cur);
        if cur == start_state {
            break;
        }
        let parent = scratch.parent[cur];
        if parent == usize::MAX {
            scratch.reset();
            return None;
        }
        cur = parent;
    }
    states_path.reverse();
    let mut pts = Vec::with_capacity(states_path.len() + 2);
    pts.push(ps);
    for st in states_path {
        let id = st / 2;
        let ix = id / grid.ny;
        let iy = id % grid.ny;
        pts.push((grid.xs[ix], grid.ys[iy]));
    }
    pts.push(pt);
    let route = simplify_polyline(pts);
    scratch.reset();
    Some((route, best_total))
}

#[derive(Clone, Copy)]
enum RouteFlavor {
    ShortestToLongest,
    LongestToShortest,
    Default,
}

fn edge_euclidean_distance(boxes: &[Rect], edge: &EdgeSpec) -> f64 {
    if edge.u == edge.v {
        return 0.0;
    }
    let a = &boxes[edge.u];
    let b = &boxes[edge.v];
    let dx = a.cx() - b.cx();
    let dy = a.cy() - b.cy();
    (dx * dx + dy * dy).sqrt()
}

fn flavor_order(boxes: &[Rect], edges: &[EdgeSpec], flavor: RouteFlavor) -> Vec<usize> {
    let mut order: Vec<usize> = (0..edges.len()).collect();
    match flavor {
        RouteFlavor::Default => {}
        RouteFlavor::ShortestToLongest => {
            order.sort_by(|&a, &b| {
                edge_euclidean_distance(boxes, &edges[a])
                    .total_cmp(&edge_euclidean_distance(boxes, &edges[b]))
                    .then_with(|| a.cmp(&b))
            });
        }
        RouteFlavor::LongestToShortest => {
            order.sort_by(|&a, &b| {
                edge_euclidean_distance(boxes, &edges[b])
                    .total_cmp(&edge_euclidean_distance(boxes, &edges[a]))
                    .then_with(|| a.cmp(&b))
            });
        }
    }
    order
}

struct OvgRouter<'a> {
    boxes: &'a [Rect],
    edges: &'a [EdgeSpec],
    ports: &'a [EdgePort],
    shapes: &'a [ShapeSpec],
    direction: Direction,
    costs: RouteCosts,
    strict: Option<OvgGrid>,
    strict_crossing: Option<CrossingIndex>,
    strict_scratch: Option<SearchScratch>,
    relaxed: Option<OvgGrid>,
    relaxed_crossing: Option<CrossingIndex>,
    relaxed_scratch: Option<SearchScratch>,
    routed_routes: Vec<Vec<Pt>>,
    routed_segments: Vec<(Pt, Pt)>,
}

impl<'a> OvgRouter<'a> {
    fn new(
        boxes: &'a [Rect],
        edges: &'a [EdgeSpec],
        ports: &'a [EdgePort],
        shapes: &'a [ShapeSpec],
        direction: Direction,
        costs: RouteCosts,
    ) -> Self {
        OvgRouter {
            boxes,
            edges,
            ports,
            shapes,
            direction,
            costs,
            strict: None,
            strict_crossing: None,
            strict_scratch: None,
            relaxed: None,
            relaxed_crossing: None,
            relaxed_scratch: None,
            routed_routes: Vec::new(),
            routed_segments: Vec::new(),
        }
    }

    fn ensure_strict(&mut self) {
        if self.strict.is_some() {
            return;
        }
        let grid = OvgGrid::build(
            self.boxes,
            self.edges,
            self.ports,
            self.shapes,
            MIN_ROUTE_NODE_CLEARANCE,
        );
        let nodes = grid.nx * grid.ny;
        let mut crossing = CrossingIndex::new(nodes, grid.nx, grid.ny);
        for route in &self.routed_routes {
            crossing.add_route(&grid, route);
        }
        self.strict_scratch = Some(SearchScratch::new(nodes));
        self.strict = Some(grid);
        self.strict_crossing = Some(crossing);
    }

    fn ensure_relaxed(&mut self) {
        if self.relaxed.is_some() {
            return;
        }
        let grid = OvgGrid::build(self.boxes, self.edges, self.ports, self.shapes, 0.0);
        let nodes = grid.nx * grid.ny;
        let mut crossing = CrossingIndex::new(nodes, grid.nx, grid.ny);
        for route in &self.routed_routes {
            crossing.add_route(&grid, route);
        }
        self.relaxed_scratch = Some(SearchScratch::new(nodes));
        self.relaxed = Some(grid);
        self.relaxed_crossing = Some(crossing);
    }

    fn add_route(&mut self, route: &[Pt]) {
        self.routed_routes.push(route.to_vec());
        for seg in route.windows(2) {
            if !point_nearly_equal(seg[0], seg[1]) {
                self.routed_segments.push((seg[0], seg[1]));
            }
        }
        if let (Some(grid), Some(crossing)) = (&self.strict, &mut self.strict_crossing) {
            crossing.add_route(grid, route);
        }
        if let (Some(grid), Some(crossing)) = (&self.relaxed, &mut self.relaxed_crossing) {
            crossing.add_route(grid, route);
        }
    }

    fn route_edge(&mut self, ei: usize) -> (Vec<Pt>, f64, bool) {
        let edge = &self.edges[ei];
        let edge_u = edge.u;
        let edge_v = edge.v;
        if edge_u == edge_v {
            let route = simplify_polyline(self_loop_route_avoiding(
                self.boxes,
                self.edges,
                ei,
                edge_u,
                self.shapes,
            ));
            let cost = route_length(&route);
            return (route, cost, false);
        }
        let p = self.ports[ei];
        if let Some((route, cost)) = quick_straight_route(
            self.boxes,
            edge_u,
            edge_v,
            &p,
            &self.costs,
            &self.routed_segments,
        ) {
            return (route, cost, false);
        }
        let l_strict = best_l_route(
            self.boxes,
            edge_u,
            edge_v,
            &p,
            &self.costs,
            &self.routed_segments,
            true,
            self.shapes,
        );
        if let Some((route, cost, crossings)) = l_strict {
            if crossings == 0 || self.routed_segments.is_empty() {
                return (route, cost, false);
            }
            self.ensure_strict();
            let dijkstra = {
                let grid = self.strict.as_ref().unwrap();
                let crossing = self.strict_crossing.as_ref().unwrap();
                let scratch = self.strict_scratch.as_mut().unwrap();
                dijkstra_route(
                    grid,
                    crossing,
                    scratch,
                    edge_u,
                    edge_v,
                    &p,
                    self.boxes,
                    &self.costs,
                    self.shapes,
                )
            };
            if let Some((droute, dcost)) = dijkstra {
                if dcost < cost - 1e-9 {
                    return (droute, dcost, false);
                }
            }
            return (route, cost, false);
        }
        self.ensure_strict();
        let dijkstra = {
            let grid = self.strict.as_ref().unwrap();
            let crossing = self.strict_crossing.as_ref().unwrap();
            let scratch = self.strict_scratch.as_mut().unwrap();
            dijkstra_route(
                grid,
                crossing,
                scratch,
                edge_u,
                edge_v,
                &p,
                self.boxes,
                &self.costs,
                self.shapes,
            )
        };
        if let Some((route, cost)) = dijkstra {
            return (route, cost, false);
        }
        self.ensure_relaxed();
        let relaxed = {
            let grid = self.relaxed.as_ref().unwrap();
            let crossing = self.relaxed_crossing.as_ref().unwrap();
            let scratch = self.relaxed_scratch.as_mut().unwrap();
            dijkstra_route(
                grid,
                crossing,
                scratch,
                edge_u,
                edge_v,
                &p,
                self.boxes,
                &self.costs,
                self.shapes,
            )
        };
        if let Some((route, cost)) = relaxed {
            return (route, cost, false);
        }
        if let Some((route, cost, _)) = best_l_route(
            self.boxes,
            edge_u,
            edge_v,
            &p,
            &self.costs,
            &self.routed_segments,
            false,
            self.shapes,
        ) {
            return (route, cost, false);
        }
        let (route, cost) = fallback_route(
            self.boxes,
            edge_u,
            edge_v,
            &p,
            self.direction,
            &self.costs,
            self.shapes,
        );
        (route, cost, true)
    }
}

fn route_all_edges(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    direction: Direction,
    shapes: &[ShapeSpec],
) -> Vec<Vec<Pt>> {
    if edges.is_empty() {
        return Vec::new();
    }
    let costs = routing_costs(boxes, edges);
    let mut ports = assign_edge_ports(boxes, edges, direction, shapes);
    let extensions = apply_table_anchors(boxes, edges, &mut ports, None);
    let flavors: Vec<RouteFlavor> = if edges.len() < 2 {
        vec![RouteFlavor::ShortestToLongest]
    } else {
        vec![
            RouteFlavor::ShortestToLongest,
            RouteFlavor::LongestToShortest,
            RouteFlavor::Default,
        ]
    };
    let mut best: Option<(usize, f64, Vec<Vec<Pt>>)> = None;
    for flavor in flavors {
        let order = flavor_order(boxes, edges, flavor);
        let mut router = OvgRouter::new(boxes, edges, &ports, shapes, direction, costs);
        let mut routes: Vec<Vec<Pt>> = vec![Vec::new(); edges.len()];
        let mut blind = 0usize;
        let mut total_cost = 0.0f64;
        for &ei in &order {
            let (route, cost, is_blind) = router.route_edge(ei);
            router.add_route(&route);
            total_cost += cost;
            if is_blind {
                blind += 1;
            }
            routes[ei] = route;
        }
        let better = match &best {
            None => true,
            Some((best_blind, best_cost, _)) => {
                blind < *best_blind || (blind == *best_blind && total_cost < *best_cost - 1e-6)
            }
        };
        if better {
            best = Some((blind, total_cost, routes));
        }
    }
    let mut routes = best.unwrap().2;
    postprocess_routes(boxes, edges, &ports, &costs, &mut routes, shapes);
    apply_port_extensions(&mut routes, edges, &extensions);
    routes
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoopSide {
    Right,
    Left,
}

// A self-loop is a right-side rectangle.  Multiple loops on one node nest
// outward deterministically by input edge order: loop k reaches
// MIN_PORT_CLEARANCE + (k+1)*SELF_LOOP_STEP (60pt for k=0, preserving the
// single-loop route) with slightly spread ports so the rectangles stay
// distinct.  If the right-side route enters any non-endpoint node box, the
// left side is tried instead and the cleaner side wins (right on ties).
fn self_loop_route_with(r: &Rect, rank: usize, side: LoopSide, kind: TalaShapeKind) -> Vec<Pt> {
    let spread = (rank as f64 * SELF_LOOP_PORT_SPREAD).min(0.34);
    let y0 = r.y + r.h * (0.35 - spread);
    let y1 = r.y + r.h * (0.65 + spread);
    let offset = MIN_PORT_CLEARANCE + (rank as f64 + 1.0) * SELF_LOOP_STEP;
    let boundary_x = |y: f64, s: Side| -> f64 {
        if kind.is_rect_boundary() {
            match s {
                Side::Left => r.x,
                _ => r.right(),
            }
        } else {
            shape_side_boundary_coord(r, kind, s, y).0
        }
    };
    match side {
        LoopSide::Right => {
            let x0 = boundary_x(y0, Side::Right);
            let x1 = boundary_x(y1, Side::Right);
            let out = r.right() + offset;
            vec![(x0, y0), (out, y0), (out, y1), (x1, y1)]
        }
        LoopSide::Left => {
            let x0 = boundary_x(y0, Side::Left);
            let x1 = boundary_x(y1, Side::Left);
            let out = r.x - offset;
            vec![(out, y0), (x0, y0), (x1, y1), (out, y1)]
        }
    }
}

fn self_loop_clearance_score(route: &[Pt], boxes: &[Rect], host: usize) -> (usize, usize) {
    let mut hits = 0usize;
    let mut count = 0usize;
    for (ni, node) in boxes.iter().enumerate() {
        if ni == host {
            continue;
        }
        if route_enters_box(route, node) {
            hits += 1;
        }
        if route_enters_box(route, &node.inflated(MIN_PORT_CLEARANCE * 0.5)) {
            count += 1;
        }
    }
    (hits, count)
}

fn self_loop_route_avoiding(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    ei: usize,
    host: usize,
    shapes: &[ShapeSpec],
) -> Vec<Pt> {
    let rank = edges
        .iter()
        .take(ei)
        .filter(|e| e.u == host && e.v == host)
        .count();
    let kind = shapes
        .get(host)
        .map(|s| s.kind)
        .unwrap_or(TalaShapeKind::Rect);
    let right = self_loop_route_with(&boxes[host], rank, LoopSide::Right, kind);
    let right_score = self_loop_clearance_score(&right, boxes, host);
    if right_score == (0, 0) {
        return right;
    }
    let left = self_loop_route_with(&boxes[host], rank, LoopSide::Left, kind);
    let left_score = self_loop_clearance_score(&left, boxes, host);
    if left_score < right_score {
        left
    } else {
        right
    }
}

fn endpoint_side(p: Pt, r: &Rect) -> Option<Side> {
    let eps = 1e-4;
    if (p.0 - r.x).abs() <= eps && p.1 >= r.y - eps && p.1 <= r.bottom() + eps {
        return Some(Side::Left);
    }
    if (p.0 - r.right()).abs() <= eps && p.1 >= r.y - eps && p.1 <= r.bottom() + eps {
        return Some(Side::Right);
    }
    if (p.1 - r.y).abs() <= eps && p.0 >= r.x - eps && p.0 <= r.right() + eps {
        return Some(Side::Top);
    }
    if (p.1 - r.bottom()).abs() <= eps && p.0 >= r.x - eps && p.0 <= r.right() + eps {
        return Some(Side::Bottom);
    }
    None
}

fn route_proper_crossing_count(routes: &[Vec<Pt>]) -> usize {
    let mut count = 0usize;
    for i in 0..routes.len() {
        for j in i + 1..routes.len() {
            let (ra, rb) = (&routes[i], &routes[j]);
            for a in 1..ra.len() {
                for b in 1..rb.len() {
                    if routing_segments_cross(ra[a - 1], ra[a], rb[b - 1], rb[b]) {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

fn shortcut_candidate(points: &[Pt], start: usize, end: usize, horizontal: bool) -> Vec<Pt> {
    let mut out: Vec<Pt> = points[..=start].to_vec();
    let a = points[start];
    let b = points[end];
    if horizontal {
        if (a.1 - b.1).abs() > EPS {
            out.push((b.0, a.1));
        }
    } else if (a.0 - b.0).abs() > EPS {
        out.push((a.0, b.1));
    }
    out.extend_from_slice(&points[end..]);
    simplify_polyline(out)
}

/// ShortcutEdgeRoutes: replace internal detour spans with a direct L-shaped
/// connection when it reduces bends and does not add crossings, length, or
/// node obstructions.  Deterministic start/end/orientation order.
fn shortcut_edge_routes(boxes: &[Rect], edges: &[EdgeSpec], routes: &mut [Vec<Pt>]) {
    for ei in 0..routes.len() {
        let edge = &edges[ei];
        if edge.u == edge.v || routes[ei].len() < 5 {
            continue;
        }
        let original = routes[ei].clone();
        let before_len = route_length(&original);
        let before_bends = route_bends(&original);
        let before_cross = route_proper_crossing_count(routes);
        let mut best = original.clone();
        let mut best_bends = before_bends;
        let mut best_len = before_len;
        for start in 0..original.len().saturating_sub(3) {
            for end in start + 3..original.len() {
                for horizontal in [true, false] {
                    let cand = shortcut_candidate(&original, start, end, horizontal);
                    let bends = route_bends(&cand);
                    if bends >= best_bends {
                        continue;
                    }
                    let len = route_length(&cand);
                    if len > before_len + 1e-6 {
                        continue;
                    }
                    if !route_orthogonal_and_clear(&cand, boxes, edge.u, edge.v, true) {
                        continue;
                    }
                    if bends < best_bends || (bends == best_bends && len < best_len - 1e-6) {
                        best = cand;
                        best_bends = bends;
                        best_len = len;
                    }
                }
            }
        }
        if best_bends < before_bends {
            let saved = routes[ei].clone();
            routes[ei] = best;
            let after_cross = route_proper_crossing_count(routes);
            if after_cross > before_cross {
                routes[ei] = saved;
            }
        }
    }
}

fn swap_same_side_ports(boxes: &[Rect], edges: &[EdgeSpec], routes: &mut [Vec<Pt>]) {
    let mut groups: BTreeMap<(usize, u8), Vec<(usize, bool)>> = BTreeMap::new();
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u == edge.v || routes[ei].len() < 3 {
            continue;
        }
        let route = &routes[ei];
        if let Some(side) = endpoint_side(route[0], &boxes[edge.u]) {
            groups
                .entry((edge.u, side_key(side)))
                .or_default()
                .push((ei, true));
        }
        if let Some(side) = endpoint_side(route[route.len() - 1], &boxes[edge.v]) {
            groups
                .entry((edge.v, side_key(side)))
                .or_default()
                .push((ei, false));
        }
    }
    for ((_node, sk), mut endpoints) in groups {
        if endpoints.len() < 2 {
            continue;
        }
        let side = side_from_key(sk);
        let vertical_side = matches!(side, Side::Left | Side::Right);
        endpoints.sort_by(|&(ea, sa), &(eb, sb)| {
            let pa = if sa {
                routes[ea][0]
            } else {
                routes[ea][routes[ea].len() - 1]
            };
            let pb = if sb {
                routes[eb][0]
            } else {
                routes[eb][routes[eb].len() - 1]
            };
            let ca = if vertical_side { pa.1 } else { pa.0 };
            let cb = if vertical_side { pb.1 } else { pb.0 };
            ca.total_cmp(&cb)
                .then_with(|| ea.cmp(&eb))
                .then_with(|| sa.cmp(&sb))
        });
        // Full same-side port swap search: try every endpoint pair in the
        // sorted group, not only adjacent neighbours.
        let mut pair_count = 0usize;
        for k in 0..endpoints.len().saturating_sub(1) {
            for l in k + 1..endpoints.len() {
                if pair_count >= 256 {
                    break;
                }
                pair_count += 1;
                let (ea, sa) = endpoints[k];
                let (eb, sb) = endpoints[l];
                if ea == eb || routes[ea].len() < 3 || routes[eb].len() < 3 {
                    continue;
                }
                let mut ra = routes[ea].clone();
                let mut rb = routes[eb].clone();
                let ia1 = if sa { 0 } else { ra.len() - 1 };
                let ia2 = if sa { 1 } else { ra.len() - 2 };
                let ib1 = if sb { 0 } else { rb.len() - 1 };
                let ib2 = if sb { 1 } else { rb.len() - 2 };
                if vertical_side {
                    let a1 = ra[ia1].1;
                    let a2 = ra[ia2].1;
                    let b1 = rb[ib1].1;
                    let b2 = rb[ib2].1;
                    ra[ia1].1 = b1;
                    ra[ia2].1 = b2;
                    rb[ib1].1 = a1;
                    rb[ib2].1 = a2;
                } else {
                    let a1 = ra[ia1].0;
                    let a2 = ra[ia2].0;
                    let b1 = rb[ib1].0;
                    let b2 = rb[ib2].0;
                    ra[ia1].0 = b1;
                    ra[ia2].0 = b2;
                    rb[ib1].0 = a1;
                    rb[ib2].0 = a2;
                }
                let old_len = route_length(&routes[ea]) + route_length(&routes[eb]);
                let new_len = route_length(&ra) + route_length(&rb);
                if new_len >= old_len - 1e-9 {
                    continue;
                }
                if !route_orthogonal_and_clear(&ra, boxes, edges[ea].u, edges[ea].v, false)
                    || !route_orthogonal_and_clear(&rb, boxes, edges[eb].u, edges[eb].v, false)
                {
                    continue;
                }
                routes[ea] = ra;
                routes[eb] = rb;
            }
        }
    }
}

fn straight_fallback_routes(boxes: &[Rect], edges: &[EdgeSpec], routes: &mut [Vec<Pt>]) {
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u == edge.v || routes[ei].len() <= 2 {
            continue;
        }
        let first = routes[ei][0];
        let last = routes[ei][routes[ei].len() - 1];
        let Some(src_side) = endpoint_side(first, &boxes[edge.u]) else {
            continue;
        };
        let Some(dst_side) = endpoint_side(last, &boxes[edge.v]) else {
            continue;
        };
        let ns = src_side.normal();
        let nt = dst_side.normal();
        if (ns.0 + nt.0).abs() > EPS || (ns.1 + nt.1).abs() > EPS {
            continue;
        }
        let horizontal = ns.0 != 0.0;
        if horizontal {
            if (first.1 - last.1).abs() > 1e-6 {
                continue;
            }
        } else if (first.0 - last.0).abs() > 1e-6 {
            continue;
        }
        let dx = last.0 - first.0;
        let dy = last.1 - first.1;
        if dx * ns.0 + dy * ns.1 <= EPS {
            continue;
        }
        let cand = vec![first, last];
        let pp = EdgePort {
            src_side,
            dst_side,
            src_port: first,
            dst_port: last,
        };
        if !route_respects_port_directions(&cand, &pp) {
            continue;
        }
        if !route_orthogonal_and_clear(&cand, boxes, edge.u, edge.v, true) {
            continue;
        }
        if route_length(&cand) < route_length(&routes[ei]) - 1e-9 {
            routes[ei] = cand;
        }
    }
}

fn balance_parallel_segments(boxes: &[Rect], edges: &[EdgeSpec], routes: &mut [Vec<Pt>]) {
    #[derive(Clone, Copy)]
    struct Seg {
        ei: usize,
        si: usize,
        horizontal: bool,
        line: f64,
        lo: f64,
        hi: f64,
    }
    for _pass in 0..8 {
        let mut segs: Vec<Seg> = Vec::new();
        for (ei, route) in routes.iter().enumerate() {
            if edges[ei].u == edges[ei].v || route.len() < 4 {
                continue;
            }
            for si in 1..route.len() - 2 {
                let a = route[si];
                let b = route[si + 1];
                if (a.1 - b.1).abs() < EPS && (a.0 - b.0).abs() > EPS {
                    segs.push(Seg {
                        ei,
                        si,
                        horizontal: true,
                        line: a.1,
                        lo: a.0.min(b.0),
                        hi: a.0.max(b.0),
                    });
                } else if (a.0 - b.0).abs() < EPS && (a.1 - b.1).abs() > EPS {
                    segs.push(Seg {
                        ei,
                        si,
                        horizontal: false,
                        line: a.0,
                        lo: a.1.min(b.1),
                        hi: a.1.max(b.1),
                    });
                }
            }
        }
        segs.sort_by(|a, b| {
            a.ei.cmp(&b.ei)
                .then_with(|| a.si.cmp(&b.si))
                .then_with(|| a.horizontal.cmp(&b.horizontal))
        });
        let mut changed = false;
        for i in 0..segs.len() {
            for j in i + 1..segs.len() {
                let a = segs[i];
                let b = segs[j];
                if a.horizontal != b.horizontal || (a.line - b.line).abs() > EPS {
                    continue;
                }
                if !(a.lo < b.hi - EPS && b.lo < a.hi - EPS) {
                    continue;
                }
                let base = if b.line >= a.line {
                    BALANCE_SEGMENT_SPACING
                } else {
                    -BALANCE_SEGMENT_SPACING
                };
                for sign in [1.0, -1.0] {
                    let delta = base * sign;
                    if delta.abs() < EPS {
                        continue;
                    }
                    let mut cand = routes[b.ei].clone();
                    if b.horizontal {
                        cand[b.si].1 += delta;
                        cand[b.si + 1].1 += delta;
                    } else {
                        cand[b.si].0 += delta;
                        cand[b.si + 1].0 += delta;
                    }
                    if !route_orthogonal_and_clear(
                        &cand,
                        boxes,
                        edges[b.ei].u,
                        edges[b.ei].v,
                        false,
                    ) {
                        continue;
                    }
                    let old_len = route_length(&routes[b.ei]);
                    let new_len = route_length(&cand);
                    if new_len > old_len + 4.0 * BALANCE_SEGMENT_SPACING {
                        continue;
                    }
                    routes[b.ei] = cand;
                    segs[j].line += delta;
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

fn swap_route_targets(ra: &mut Vec<Pt>, rb: &mut Vec<Pt>, box_a: &Rect, box_b: &Rect) -> bool {
    if ra.len() < 3 || rb.len() < 3 {
        return false;
    }
    let la = ra.len() - 1;
    let lb = rb.len() - 1;
    let sa = endpoint_side(ra[la], box_a);
    let sb = endpoint_side(rb[lb], box_b);
    if sa.is_none() || sa != sb {
        return false;
    }
    match sa.unwrap() {
        Side::Left | Side::Right => {
            let na = rb[lb].1;
            let nb = ra[la].1;
            ra[la].1 = na;
            ra[la - 1].1 = na;
            rb[lb].1 = nb;
            rb[lb - 1].1 = nb;
        }
        Side::Top | Side::Bottom => {
            let na = rb[lb].0;
            let nb = ra[la].0;
            ra[la].0 = na;
            ra[la - 1].0 = na;
            rb[lb].0 = nb;
            rb[lb - 1].0 = nb;
        }
    }
    true
}

/// ReorderDuplicates: for duplicate parallel edges, keep source and target
/// port order consistent by swapping target-side endpoints when that reduces
/// proper crossings (or length at equal crossings).
fn reorder_duplicate_routes(boxes: &[Rect], edges: &[EdgeSpec], routes: &mut [Vec<Pt>]) {
    let mut groups: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u == edge.v || routes[ei].len() < 3 {
            continue;
        }
        groups.entry((edge.u, edge.v)).or_default().push(ei);
    }
    for members in groups.values() {
        if members.len() < 2 {
            continue;
        }
        let mut ordered = members.clone();
        ordered.sort_by(|&a, &b| {
            let pa = routes[a][0];
            let pb = routes[b][0];
            pa.0.total_cmp(&pb.0)
                .then_with(|| pa.1.total_cmp(&pb.1))
                .then_with(|| a.cmp(&b))
        });
        for i in 0..ordered.len() {
            for j in i + 1..ordered.len() {
                let ea = ordered[i];
                let eb = ordered[j];
                let mut ra = routes[ea].clone();
                let mut rb = routes[eb].clone();
                if !swap_route_targets(&mut ra, &mut rb, &boxes[edges[ea].v], &boxes[edges[eb].v]) {
                    continue;
                }
                if !route_orthogonal_and_clear(&ra, boxes, edges[ea].u, edges[ea].v, false)
                    || !route_orthogonal_and_clear(&rb, boxes, edges[eb].u, edges[eb].v, false)
                {
                    continue;
                }
                let before_cross = route_proper_crossing_count(routes);
                let before_len = route_length(&routes[ea]) + route_length(&routes[eb]);
                let after_len = route_length(&ra) + route_length(&rb);
                let saved_a = routes[ea].clone();
                let saved_b = routes[eb].clone();
                routes[ea] = ra;
                routes[eb] = rb;
                let after_cross = route_proper_crossing_count(routes);
                let better = after_cross < before_cross
                    || (after_cross == before_cross && after_len < before_len - 1e-6);
                if !better {
                    routes[ea] = saved_a;
                    routes[eb] = saved_b;
                }
            }
        }
    }
}

fn trace_route_endpoints(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    routes: &mut [Vec<Pt>],
    shapes: &[ShapeSpec],
    ports: &[EdgePort],
) {
    let snap = |p: Pt, r: &Rect| -> Pt {
        let dl = (p.0 - r.x).abs();
        let dr = (p.0 - r.right()).abs();
        let dt = (p.1 - r.y).abs();
        let db = (p.1 - r.bottom()).abs();
        let m = dl.min(dr).min(dt).min(db);
        if m > 1e-3 {
            return p;
        }
        if (m - dl).abs() < 1e-9 {
            (r.x, p.1.clamp(r.y, r.bottom()))
        } else if (m - dr).abs() < 1e-9 {
            (r.right(), p.1.clamp(r.y, r.bottom()))
        } else if (m - dt).abs() < 1e-9 {
            (p.0.clamp(r.x, r.right()), r.y)
        } else {
            (p.0.clamp(r.x, r.right()), r.bottom())
        }
    };
    for (ei, edge) in edges.iter().enumerate() {
        if edge.u == edge.v || routes[ei].len() < 2 {
            continue;
        }
        let n = routes[ei].len();
        let src_shape = shapes.get(edge.u);
        let dst_shape = shapes.get(edge.v);
        if src_shape.is_some_and(|s| !s.kind.is_rect_boundary())
            || dst_shape.is_some_and(|s| !s.kind.is_rect_boundary())
        {
            if let Some(s) = src_shape.filter(|s| !s.kind.is_rect_boundary()) {
                let side = ports.get(ei).map(|p| p.src_side).unwrap_or(Side::Right);
                let coord = if matches!(side, Side::Left | Side::Right) {
                    routes[ei][0].1
                } else {
                    routes[ei][0].0
                };
                let old = routes[ei][0];
                let new_pt = shape_side_boundary_coord(&boxes[edge.u], s.kind, side, coord);
                if (old.0 - routes[ei][1].0).abs() < EPS {
                    routes[ei][1].0 = new_pt.0;
                } else if (old.1 - routes[ei][1].1).abs() < EPS {
                    routes[ei][1].1 = new_pt.1;
                }
                routes[ei][0] = new_pt;
            }
            if let Some(s) = dst_shape.filter(|s| !s.kind.is_rect_boundary()) {
                let side = ports.get(ei).map(|p| p.dst_side).unwrap_or(Side::Left);
                let coord = if matches!(side, Side::Left | Side::Right) {
                    routes[ei][n - 1].1
                } else {
                    routes[ei][n - 1].0
                };
                let old = routes[ei][n - 1];
                let new_pt = shape_side_boundary_coord(&boxes[edge.v], s.kind, side, coord);
                if (old.0 - routes[ei][n - 2].0).abs() < EPS {
                    routes[ei][n - 2].0 = new_pt.0;
                } else if (old.1 - routes[ei][n - 2].1).abs() < EPS {
                    routes[ei][n - 2].1 = new_pt.1;
                }
                routes[ei][n - 1] = new_pt;
            }
            continue;
        }
        let new_first = snap(routes[ei][0], &boxes[edge.u]);
        if !point_nearly_equal(new_first, routes[ei][0]) {
            if (routes[ei][0].0 - routes[ei][1].0).abs() < EPS {
                routes[ei][1].0 = new_first.0;
            } else if (routes[ei][0].1 - routes[ei][1].1).abs() < EPS {
                routes[ei][1].1 = new_first.1;
            }
            routes[ei][0] = new_first;
        }
        let new_last = snap(routes[ei][n - 1], &boxes[edge.v]);
        if !point_nearly_equal(new_last, routes[ei][n - 1]) {
            if (routes[ei][n - 1].0 - routes[ei][n - 2].0).abs() < EPS {
                routes[ei][n - 2].0 = new_last.0;
            } else if (routes[ei][n - 1].1 - routes[ei][n - 2].1).abs() < EPS {
                routes[ei][n - 2].1 = new_last.1;
            }
            routes[ei][n - 1] = new_last;
        }
    }
}

fn postprocess_routes(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    ports: &[EdgePort],
    _costs: &RouteCosts,
    routes: &mut [Vec<Pt>],
    shapes: &[ShapeSpec],
) {
    for route in routes.iter_mut() {
        if route.len() > 2 {
            let simplified = simplify_polyline(std::mem::take(route));
            *route = simplified;
        }
    }
    shortcut_edge_routes(boxes, edges, routes);
    swap_same_side_ports(boxes, edges, routes);
    straight_fallback_routes(boxes, edges, routes);
    balance_parallel_segments(boxes, edges, routes);
    trace_route_endpoints(boxes, edges, routes, shapes, ports);
    reorder_duplicate_routes(boxes, edges, routes);
}

fn sort_dedup(values: &mut Vec<f64>) {
    values.sort_by(|a, b| a.total_cmp(b));
    values.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
}

fn coord_index(coords: &[f64], value: f64) -> Option<usize> {
    if coords.is_empty() {
        return None;
    }
    let idx = coords.partition_point(|&c| c < value);
    let mut best: Option<usize> = None;
    let mut best_d = f64::INFINITY;
    if idx > 0 {
        let d = (coords[idx - 1] - value).abs();
        best_d = d;
        best = Some(idx - 1);
    }
    if idx < coords.len() {
        let d = (coords[idx] - value).abs();
        if d < best_d {
            best_d = d;
            best = Some(idx);
        }
    }
    if best_d <= 1e-6 { best } else { None }
}

fn segment_clear(a: Pt, b: Pt, obstacles: &[Rect]) -> bool {
    if (a.0 - b.0).abs() < EPS {
        let x = a.0;
        let y0 = a.1.min(b.1);
        let y1 = a.1.max(b.1);
        for o in obstacles {
            if x > o.x + EPS && x < o.right() - EPS && y0 < o.bottom() - EPS && y1 > o.y + EPS {
                return false;
            }
        }
    } else {
        let y = a.1;
        let x0 = a.0.min(b.0);
        let x1 = a.0.max(b.0);
        for o in obstacles {
            if y > o.y + EPS && y < o.bottom() - EPS && x0 < o.right() - EPS && x1 > o.x + EPS {
                return false;
            }
        }
    }
    true
}

fn simplify_polyline(points: Vec<Pt>) -> Vec<Pt> {
    let mut pts: Vec<Pt> = Vec::with_capacity(points.len());
    for p in points {
        if pts
            .last()
            .is_none_or(|last| (last.0 - p.0).abs() > 1e-9 || (last.1 - p.1).abs() > 1e-9)
        {
            pts.push(p);
        }
    }
    let mut i = 1;
    while i + 1 < pts.len() {
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let collinear_x = (a.0 - b.0).abs() < 1e-9 && (b.0 - c.0).abs() < 1e-9;
        let collinear_y = (a.1 - b.1).abs() < 1e-9 && (b.1 - c.1).abs() < 1e-9;
        if collinear_x || collinear_y {
            pts.remove(i);
        } else {
            i += 1;
        }
    }
    pts
}
#[derive(Clone)]
struct LabelTask {
    edge: usize,
    kind: LabelKind,
    w: f64,
    h: f64,
    candidates: Vec<LabelCandidate>,
}

#[derive(Clone, Copy)]
struct LabelCandidate {
    rect: Rect,
    intrinsic: f64,
}

#[derive(Clone, Copy)]
struct LabelChoice {
    rect: Rect,
    intrinsic: f64,
}

#[derive(Clone, Copy, Debug, Default)]
struct LabelStats {
    candidates: usize,
    work: usize,
    work_limit: usize,
    refine_passes: usize,
    trials: usize,
}

struct LabelWork {
    used: usize,
    limit: usize,
}

impl LabelWork {
    fn new(limit: usize) -> Self {
        LabelWork { used: 0, limit }
    }
    fn spend(&mut self) -> bool {
        if self.used >= self.limit {
            return false;
        }
        self.used += 1;
        true
    }
    fn remaining(&self) -> usize {
        self.limit.saturating_sub(self.used)
    }
}

fn skip_node_for_label(edge: &EdgeSpec, kind: LabelKind) -> Option<usize> {
    match kind {
        LabelKind::Head => Some(edge.v),
        LabelKind::Tail => Some(edge.u),
        LabelKind::Main | LabelKind::XLabel => None,
    }
}

/// First endpoint/node inside a point, used by the label-cost helpers below.
fn loop_outer_anchor(route: &[Pt], host: &Rect) -> Option<(Pt, bool)> {
    if route.len() < 2 {
        return None;
    }
    let (hx, hy) = (host.cx(), host.cy());
    let mut best: Option<(f64, (Pt, bool))> = None;
    for seg in route.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let d = (mid.0 - hx) * (mid.0 - hx) + (mid.1 - hy) * (mid.1 - hy);
        if best.as_ref().is_none_or(|(bd, _)| d > *bd + 1e-9) {
            let horizontal = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
            best = Some((d, (mid, horizontal)));
        }
    }
    best.map(|(_, v)| v)
}

fn route_nearest_fraction(route: &[Pt], p: Pt) -> Option<f64> {
    if route.len() < 2 {
        return None;
    }
    let mut total = 0.0;
    for seg in route.windows(2) {
        total += ((seg[1].0 - seg[0].0).powi(2) + (seg[1].1 - seg[0].1).powi(2)).sqrt();
    }
    if total <= EPS {
        return None;
    }
    let mut acc = 0.0;
    let mut best: Option<(f64, f64)> = None;
    for seg in route.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len2 = dx * dx + dy * dy;
        let len = len2.sqrt();
        let t = if len2 > EPS * EPS {
            (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = (a.0 + dx * t, a.1 + dy * t);
        let d2 = (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2);
        let frac = (acc + len * t) / total;
        if best.is_none_or(|(bd, _)| d2 < bd) {
            best = Some((d2, frac));
        }
        acc += len;
    }
    best.map(|(_, f)| f.clamp(0.0, 1.0))
}

fn route_point_at_fraction(route: &[Pt], fraction: f64) -> Option<(Pt, bool)> {
    if route.is_empty() {
        return None;
    }
    if route.len() == 1 {
        return Some((route[0], true));
    }
    let mut total = 0.0;
    for seg in route.windows(2) {
        total += ((seg[1].0 - seg[0].0).powi(2) + (seg[1].1 - seg[0].1).powi(2)).sqrt();
    }
    if total <= EPS {
        return Some((route[0], true));
    }
    let target = total * fraction.clamp(0.0, 1.0);
    let mut acc = 0.0;
    for seg in route.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if len <= EPS {
            continue;
        }
        if acc + len >= target - EPS {
            let t = ((target - acc) / len).clamp(0.0, 1.0);
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let horizontal = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
            return Some((p, horizontal));
        }
        acc += len;
    }
    let a = route[route.len() - 2];
    let b = route[route.len() - 1];
    let horizontal = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
    Some((b, horizontal))
}

fn canonical_label_anchor(route: &[Pt], edge: &EdgeSpec, kind: LabelKind, boxes: &[Rect]) -> Pt {
    match kind {
        LabelKind::Head => route.last().copied().unwrap_or((0.0, 0.0)),
        LabelKind::Tail => route.first().copied().unwrap_or((0.0, 0.0)),
        LabelKind::Main | LabelKind::XLabel => {
            if edge.u == edge.v {
                if let Some(host) = boxes.get(edge.u) {
                    if let Some((point, _)) = loop_outer_anchor(route, host) {
                        return point;
                    }
                }
            }
            route_midpoint(route).0
        }
    }
}

fn push_label_rect(out: &mut Vec<Rect>, rect: Rect) {
    if out.len() >= LABEL_MAX_CANDIDATES {
        return;
    }
    if out.iter().any(|r| {
        (r.x - rect.x).abs() < 1e-6
            && (r.y - rect.y).abs() < 1e-6
            && (r.w - rect.w).abs() < 1e-6
            && (r.h - rect.h).abs() < 1e-6
    }) {
        return;
    }
    out.push(rect);
}

fn push_around_anchor(out: &mut Vec<Rect>, p: Pt, horizontal: bool, w: f64, h: f64) {
    let pad = LABEL_PADDING;
    let cx = p.0 - w / 2.0;
    let cy = p.1 - h / 2.0;
    let mut push = |x: f64, y: f64| {
        push_label_rect(out, Rect { x, y, w, h });
    };
    if horizontal {
        push(cx, p.1 - h - pad);
        push(cx, p.1 + pad);
        push(p.0 + pad, cy);
        push(p.0 - w - pad, cy);
    } else {
        push(p.0 + pad, cy);
        push(p.0 - w - pad, cy);
        push(cx, p.1 - h - pad);
        push(cx, p.1 + pad);
    }
    push(cx, cy);
    push(p.0 - w - pad, p.1 - h - pad);
    push(p.0 + pad, p.1 - h - pad);
    push(p.0 - w - pad, p.1 + pad);
    push(p.0 + pad, p.1 + pad);
    // Farther clearance candidates help dense labels avoid padding conflicts.
    let far = pad * 2.0;
    if horizontal {
        push(cx, p.1 - h - far);
        push(cx, p.1 + far);
    } else {
        push(p.0 + far, cy);
        push(p.0 - w - far, cy);
    }
}

fn route_point_at_distance(route: &[Pt], dist: f64) -> Option<(Pt, usize, bool)> {
    if route.len() < 2 {
        return None;
    }
    let mut acc = 0.0;
    for (i, seg) in route.windows(2).enumerate() {
        let (a, b) = (seg[0], seg[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if len <= EPS {
            continue;
        }
        if acc + len >= dist - EPS {
            let t = ((dist - acc) / len).clamp(0.0, 1.0);
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let horizontal = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
            return Some((p, i, horizontal));
        }
        acc += len;
    }
    let i = route.len() - 2;
    let a = route[i];
    let b = route[i + 1];
    Some((b, i, (b.0 - a.0).abs() >= (b.1 - a.1).abs()))
}

fn route_unit_normal(a: Pt, b: Pt) -> (f64, f64) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= EPS {
        (1.0, 0.0)
    } else {
        (-dy / len, dx / len)
    }
}

/// Exact renderer-compatible arrowhead label dock (labelgeom / labelgeom
/// ArrowheadLabelDock) evaluated on both sides of the route normal.
fn push_arrowhead_dock(
    out: &mut Vec<Rect>,
    route: &[Pt],
    edge: &EdgeSpec,
    kind: LabelKind,
    w: f64,
    h: f64,
) {
    if route.len() < 2 {
        return;
    }
    let dst = kind == LabelKind::Head;
    let seg_idx = if dst { route.len() - 2 } else { 0 };
    let (nx0, ny0) = route_unit_normal(route[seg_idx], route[seg_idx + 1]);
    let total: f64 = route
        .windows(2)
        .map(|s| ((s[1].0 - s[0].0).powi(2) + (s[1].1 - s[0].1).powi(2)).sqrt())
        .sum();
    let hw = w / 2.0;
    let hh = h / 2.0;
    let d = nx0.abs() * (hh + LABEL_PADDING) + ny0.abs() * (hw + LABEL_PADDING);
    let dist = if dst {
        (total - d).max(0.0)
    } else {
        d.min(total)
    };
    let Some((p, _, _)) = route_point_at_distance(route, dist) else {
        return;
    };
    let gap = arrow_label_gap(edge.head_arrow, edge.tail_arrow);
    for flip in [1.0, -1.0] {
        let nx = nx0 * flip;
        let ny = ny0 * flip;
        let offset = gap + nx.abs() * hw + ny.abs() * hh;
        push_label_rect(
            out,
            Rect {
                x: p.0 + nx * offset - hw,
                y: p.1 + ny * offset - hh,
                w,
                h,
            },
        );
    }
}

/// Grid-based candidate positions: a deterministic lattice over the route
/// bounding box plus perpendicular lanes along each route segment.
fn push_grid_candidates(out: &mut Vec<Rect>, route: &[Pt], w: f64, h: f64) {
    if route.is_empty() {
        return;
    }
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in route {
        min_x = min_x.min(p.0);
        max_x = max_x.max(p.0);
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    }
    let pad = LABEL_PADDING + w.max(h) / 2.0 + LABEL_GRID_STEP;
    let step_x = (((max_x - min_x) / 6.0).max(LABEL_GRID_STEP)).max(1.0);
    let step_y = (((max_y - min_y) / 6.0).max(LABEL_GRID_STEP)).max(1.0);
    let x0 = min_x - pad;
    let y0 = min_y - pad;
    let cols = (((max_x + pad - x0) / step_x).ceil() as usize + 1).clamp(1, 9);
    let rows = (((max_y + pad - y0) / step_y).ceil() as usize + 1).clamp(1, 9);
    for iy in 0..rows {
        for ix in 0..cols {
            let cx = x0 + ix as f64 * step_x;
            let cy = y0 + iy as f64 * step_y;
            push_label_rect(
                out,
                Rect {
                    x: cx - w / 2.0,
                    y: cy - h / 2.0,
                    w,
                    h,
                },
            );
        }
    }
    // Per-segment perpendicular lanes at regular grid samples.
    for seg in route.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if len <= EPS {
            continue;
        }
        let horizontal = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
        let samples = ((len / LABEL_GRID_STEP).ceil() as usize).clamp(1, 8);
        for s in 1..=samples {
            let t = s as f64 / (samples + 1) as f64;
            let px = a.0 + (b.0 - a.0) * t;
            let py = a.1 + (b.1 - a.1) * t;
            let lanes = [
                LABEL_PADDING + if horizontal { h / 2.0 } else { w / 2.0 },
                LABEL_PADDING * 2.0 + if horizontal { h / 2.0 } else { w / 2.0 },
            ];
            for lane in lanes {
                if horizontal {
                    push_label_rect(
                        out,
                        Rect {
                            x: px - w / 2.0,
                            y: py - h - lane,
                            w,
                            h,
                        },
                    );
                    push_label_rect(
                        out,
                        Rect {
                            x: px - w / 2.0,
                            y: py + lane,
                            w,
                            h,
                        },
                    );
                } else {
                    push_label_rect(
                        out,
                        Rect {
                            x: px + lane,
                            y: py - h / 2.0,
                            w,
                            h,
                        },
                    );
                    push_label_rect(
                        out,
                        Rect {
                            x: px - w - lane,
                            y: py - h / 2.0,
                            w,
                            h,
                        },
                    );
                }
            }
        }
    }
}

fn push_expanded_around(out: &mut Vec<Rect>, p: Pt, w: f64, h: f64) {
    let hw = w / 2.0;
    let hh = h / 2.0;
    for pad in [
        LABEL_PADDING * 2.0,
        LABEL_PADDING * 4.0,
        LABEL_PADDING * 6.0,
    ] {
        let mut push = |cx: f64, cy: f64| {
            push_label_rect(
                out,
                Rect {
                    x: cx - hw,
                    y: cy - hh,
                    w,
                    h,
                },
            );
        };
        push(p.0, p.1 - hh - pad);
        push(p.0, p.1 + hh + pad);
        push(p.0 + hw + pad, p.1);
        push(p.0 - hw - pad, p.1);
        push(p.0 + hw + pad, p.1 - hh - pad);
        push(p.0 - hw - pad, p.1 - hh - pad);
        push(p.0 + hw + pad, p.1 + hh + pad);
        push(p.0 - hw - pad, p.1 + hh + pad);
    }
}

fn push_endpoint_candidates(out: &mut Vec<Rect>, route: &[Pt], kind: LabelKind, w: f64, h: f64) {
    let endpoint = match kind {
        LabelKind::Head => route.last().copied(),
        LabelKind::Tail => route.first().copied(),
        _ => None,
    };
    let Some(endpoint) = endpoint else {
        return;
    };
    let neighbor = if route.len() >= 2 {
        if kind == LabelKind::Head {
            route[route.len() - 2]
        } else {
            route[1]
        }
    } else {
        endpoint
    };
    let (dx, dy) = (neighbor.0 - endpoint.0, neighbor.1 - endpoint.1);
    let len = (dx * dx + dy * dy).sqrt();
    let (inward_x, inward_y, horizontal) = if len > EPS {
        ((dx / len), (dy / len), dx.abs() >= dy.abs())
    } else {
        (-1.0, 0.0, true)
    };
    let (nx, ny) = if horizontal {
        (0.0, if inward_y >= 0.0 { 1.0 } else { -1.0 })
    } else {
        (if inward_x >= 0.0 { 1.0 } else { -1.0 }, 0.0)
    };
    let pad = LABEL_PADDING;
    let half_w = w / 2.0;
    let half_h = h / 2.0;
    let (along_half, perp_half) = if horizontal {
        (half_w, half_h)
    } else {
        (half_h, half_w)
    };
    let mut push_center = |cx: f64, cy: f64| {
        push_label_rect(
            out,
            Rect {
                x: cx - half_w,
                y: cy - half_h,
                w,
                h,
            },
        );
    };
    // Preferred: docked just inside the endpoint clearance along the route,
    // clear of the endpoint node, then beside the final segment.
    let dock_x = endpoint.0 + inward_x * (along_half + pad);
    let dock_y = endpoint.1 + inward_y * (along_half + pad);
    push_center(dock_x, dock_y);
    push_center(
        dock_x + nx * (perp_half + pad),
        dock_y + ny * (perp_half + pad),
    );
    push_center(
        dock_x - nx * (perp_half + pad),
        dock_y - ny * (perp_half + pad),
    );
    // Slightly farther out along the normal and with extra clearance.
    let far = pad * 2.0;
    push_center(
        dock_x + nx * (perp_half + far),
        dock_y + ny * (perp_half + far),
    );
    push_center(
        dock_x - nx * (perp_half + far),
        dock_y - ny * (perp_half + far),
    );
    // Directly beside the endpoint, then beyond the arrowhead/source end.
    push_center(
        endpoint.0 + nx * (perp_half + pad),
        endpoint.1 + ny * (perp_half + pad),
    );
    push_center(
        endpoint.0 - nx * (perp_half + pad),
        endpoint.1 - ny * (perp_half + pad),
    );
    let beyond_x = endpoint.0 - inward_x * (along_half + pad);
    let beyond_y = endpoint.1 - inward_y * (along_half + pad);
    push_center(
        beyond_x + nx * (perp_half + pad),
        beyond_y + ny * (perp_half + pad),
    );
    push_center(
        beyond_x - nx * (perp_half + pad),
        beyond_y - ny * (perp_half + pad),
    );
    // Four compass sides around the endpoint, plus corners.
    push_label_rect(
        out,
        Rect {
            x: endpoint.0 - half_w,
            y: endpoint.1 - h - pad,
            w,
            h,
        },
    );
    push_label_rect(
        out,
        Rect {
            x: endpoint.0 - half_w,
            y: endpoint.1 + pad,
            w,
            h,
        },
    );
    push_label_rect(
        out,
        Rect {
            x: endpoint.0 + pad,
            y: endpoint.1 - half_h,
            w,
            h,
        },
    );
    push_label_rect(
        out,
        Rect {
            x: endpoint.0 - w - pad,
            y: endpoint.1 - half_h,
            w,
            h,
        },
    );
    push_label_rect(
        out,
        Rect {
            x: endpoint.0 - w - pad,
            y: endpoint.1 - h - pad,
            w,
            h,
        },
    );
    push_label_rect(
        out,
        Rect {
            x: endpoint.0 + pad,
            y: endpoint.1 - h - pad,
            w,
            h,
        },
    );
    push_label_rect(
        out,
        Rect {
            x: endpoint.0 - w - pad,
            y: endpoint.1 + pad,
            w,
            h,
        },
    );
    push_label_rect(
        out,
        Rect {
            x: endpoint.0 + pad,
            y: endpoint.1 + pad,
            w,
            h,
        },
    );
}

fn label_candidates(
    route: &[Pt],
    edge: &EdgeSpec,
    kind: LabelKind,
    w: f64,
    h: f64,
    boxes: &[Rect],
) -> Vec<Rect> {
    let mut out = Vec::new();
    match kind {
        LabelKind::Head | LabelKind::Tail => {
            push_arrowhead_dock(&mut out, route, edge, kind, w, h);
            push_endpoint_candidates(&mut out, route, kind, w, h);
            let endpoint = if kind == LabelKind::Head {
                route.last().copied()
            } else {
                route.first().copied()
            };
            if let Some(p) = endpoint {
                push_expanded_around(&mut out, p, w, h);
            }
            push_grid_candidates(&mut out, route, w, h);
        }
        LabelKind::Main | LabelKind::XLabel => {
            if kind == LabelKind::Main {
                if let Some(fixed) = edge.label_fixed {
                    out.push(Rect {
                        x: fixed.0 - w / 2.0,
                        y: fixed.1 - h / 2.0,
                        w,
                        h,
                    });
                    out.truncate(LABEL_MAX_CANDIDATES);
                    return out;
                }
            }
            let mut anchors: Vec<(Pt, bool)> = Vec::new();
            if kind == LabelKind::Main {
                if let Some(pct) = edge.label_percent {
                    if let Some(anchor) = route_point_at_fraction(route, pct) {
                        anchors.push(anchor);
                    }
                }
            }
            if edge.u == edge.v {
                if let Some(host) = boxes.get(edge.u) {
                    if let Some(anchor) = loop_outer_anchor(route, host) {
                        // Prefer the outer side of the loop's outer segment.
                        let (p, horizontal) = anchor;
                        if horizontal {
                            let above = p.1 <= host.cy();
                            push_label_rect(
                                &mut out,
                                Rect {
                                    x: p.0 - w / 2.0,
                                    y: if above {
                                        p.1 - h - LABEL_PADDING
                                    } else {
                                        p.1 + LABEL_PADDING
                                    },
                                    w,
                                    h,
                                },
                            );
                        } else {
                            let right = p.0 >= host.cx();
                            push_label_rect(
                                &mut out,
                                Rect {
                                    x: if right {
                                        p.0 + LABEL_PADDING
                                    } else {
                                        p.0 - w - LABEL_PADDING
                                    },
                                    y: p.1 - h / 2.0,
                                    w,
                                    h,
                                },
                            );
                        }
                        anchors.push(anchor);
                    }
                }
            }
            for fraction in LABEL_ROUTE_FRACTIONS {
                if let Some(anchor) = route_point_at_fraction(route, fraction) {
                    let (p, _) = anchor;
                    if !anchors
                        .iter()
                        .any(|(q, _)| (q.0 - p.0).abs() < 1e-6 && (q.1 - p.1).abs() < 1e-6)
                    {
                        anchors.push(anchor);
                    }
                }
            }
            for (p, horizontal) in anchors.iter().copied() {
                push_around_anchor(&mut out, p, horizontal, w, h);
                push_expanded_around(&mut out, p, w, h);
            }
            push_grid_candidates(&mut out, route, w, h);
            // xlabels are auxiliary captions; offer farther outside variants.
            if kind == LabelKind::XLabel {
                if let Some((p, horizontal)) = route_point_at_fraction(route, 0.5) {
                    let far = LABEL_PADDING * 3.0;
                    let cx = p.0 - w / 2.0;
                    let cy = p.1 - h / 2.0;
                    if horizontal {
                        push_label_rect(
                            &mut out,
                            Rect {
                                x: cx,
                                y: p.1 - h - far,
                                w,
                                h,
                            },
                        );
                        push_label_rect(
                            &mut out,
                            Rect {
                                x: cx,
                                y: p.1 + far,
                                w,
                                h,
                            },
                        );
                    } else {
                        push_label_rect(
                            &mut out,
                            Rect {
                                x: p.0 + far,
                                y: cy,
                                w,
                                h,
                            },
                        );
                        push_label_rect(
                            &mut out,
                            Rect {
                                x: p.0 - w - far,
                                y: cy,
                                w,
                                h,
                            },
                        );
                    }
                }
            }
        }
    }
    if out.is_empty() {
        let p = canonical_label_anchor(route, edge, kind, boxes);
        out.push(Rect {
            x: p.0 - w / 2.0,
            y: p.1 - h / 2.0,
            w,
            h,
        });
    }
    out.truncate(LABEL_MAX_CANDIDATES);
    out
}

fn label_intrinsic_cost(
    rect: Rect,
    edge_idx: usize,
    kind: LabelKind,
    anchor: Pt,
    boxes: &[Rect],
    routes: &[Vec<Pt>],
    edge: &EdgeSpec,
) -> f64 {
    let padded = rect.inflated(LABEL_PADDING);
    let skip = skip_node_for_label(edge, kind);
    let mut cost = 0.0;
    for (ni, node) in boxes.iter().enumerate() {
        if Some(ni) == skip {
            if rect.overlaps(node) {
                cost += LABEL_NODE_OVERLAP_WEIGHT * LABEL_ENDPOINT_OVERLAP_FACTOR;
            }
            continue;
        }
        if rect.overlaps(node) {
            cost += LABEL_NODE_OVERLAP_WEIGHT;
        } else if padded.overlaps(node) {
            cost += LABEL_NODE_OVERLAP_WEIGHT * LABEL_NODE_PADDED_FACTOR;
        }
    }
    for (oi, route) in routes.iter().enumerate() {
        if oi == edge_idx {
            continue;
        }
        if route_enters_box(route, &padded) {
            if route_enters_box(route, &rect) {
                cost += LABEL_EDGE_CROSSING_WEIGHT;
            } else {
                cost += LABEL_EDGE_CROSSING_WEIGHT * LABEL_EDGE_PADDED_FACTOR;
            }
        }
    }
    let cx = rect.cx();
    let cy = rect.cy();
    let dist = ((cx - anchor.0).powi(2) + (cy - anchor.1).powi(2)).sqrt();
    let weight = match kind {
        LabelKind::Head | LabelKind::Tail => LABEL_ENDPOINT_DISTANCE_WEIGHT,
        LabelKind::Main | LabelKind::XLabel => LABEL_ROUTE_DISTANCE_WEIGHT,
    };
    cost + weight * dist
}

fn label_pair_cost(a: Rect, b: Rect) -> f64 {
    if a.overlaps(&b) {
        LABEL_LABEL_OVERLAP_WEIGHT
    } else if a.inflated(LABEL_PADDING).overlaps(&b) || b.inflated(LABEL_PADDING).overlaps(&a) {
        LABEL_LABEL_OVERLAP_WEIGHT * LABEL_LABEL_PADDED_FACTOR
    } else {
        0.0
    }
}

fn build_label_tasks(boxes: &[Rect], routes: &[Vec<Pt>], edges: &[EdgeSpec]) -> Vec<LabelTask> {
    let mut edge_order: Vec<usize> = edges
        .iter()
        .enumerate()
        .filter(|(ei, edge)| {
            routes.get(*ei).is_some_and(|r| !r.is_empty())
                && edge.labels.iter().any(Option::is_some)
        })
        .map(|(ei, _)| ei)
        .collect();
    edge_order.sort_by(|&a, &b| {
        let sa = routes[a].len() != 2;
        let sb = routes[b].len() != 2;
        let la = route_length(&routes[a]);
        let lb = route_length(&routes[b]);
        sa.cmp(&sb)
            .then_with(|| la.total_cmp(&lb))
            .then_with(|| a.cmp(&b))
    });
    let mut tasks = Vec::new();
    for ei in edge_order {
        let edge = &edges[ei];
        let route = &routes[ei];
        for kind in LABEL_KIND_ORDER {
            let Some((w, h)) = edge.labels[kind.index()] else {
                continue;
            };
            let anchor = canonical_label_anchor(route, edge, kind, boxes);
            let candidates = label_candidates(route, edge, kind, w, h, boxes);
            let mut evaluated = Vec::with_capacity(candidates.len());
            for rect in candidates {
                let intrinsic = label_intrinsic_cost(rect, ei, kind, anchor, boxes, routes, edge);
                evaluated.push(LabelCandidate { rect, intrinsic });
            }
            if evaluated.is_empty() {
                let rect = Rect {
                    x: anchor.0 - w / 2.0,
                    y: anchor.1 - h / 2.0,
                    w,
                    h,
                };
                let intrinsic = label_intrinsic_cost(rect, ei, kind, anchor, boxes, routes, edge);
                evaluated.push(LabelCandidate { rect, intrinsic });
            }
            tasks.push(LabelTask {
                edge: ei,
                kind,
                w,
                h,
                candidates: evaluated,
            });
        }
    }
    tasks
}

fn choose_best_label_candidate(
    task_idx: usize,
    tasks: &[LabelTask],
    placement: &[Option<LabelChoice>],
    work: &mut LabelWork,
) -> LabelChoice {
    let task = &tasks[task_idx];
    let fallback = LabelChoice {
        rect: task.candidates[0].rect,
        intrinsic: task.candidates[0].intrinsic,
    };
    let mut best: Option<(f64, LabelChoice)> = None;
    for cand in &task.candidates {
        if !work.spend() {
            break;
        }
        let mut cost = cand.intrinsic;
        let mut exhausted = false;
        for other in placement.iter().flatten() {
            if !work.spend() {
                exhausted = true;
                break;
            }
            cost += label_pair_cost(cand.rect, other.rect);
        }
        if best.as_ref().is_none_or(|(bc, _)| cost < *bc - 1e-9) {
            best = Some((
                cost,
                LabelChoice {
                    rect: cand.rect,
                    intrinsic: cand.intrinsic,
                },
            ));
        }
        if exhausted {
            break;
        }
    }
    best.map(|(_, c)| c).unwrap_or(fallback)
}

fn label_pair_sum(task_idx: usize, placement: &[Option<LabelChoice>]) -> f64 {
    let Some(current) = placement[task_idx] else {
        return 0.0;
    };
    let mut cost = 0.0;
    for (oi, other) in placement.iter().enumerate() {
        if oi == task_idx {
            continue;
        }
        if let Some(other) = other {
            cost += label_pair_cost(current.rect, other.rect);
        }
    }
    cost
}

fn label_placement_objective(placement: &[Option<LabelChoice>]) -> f64 {
    let mut total = 0.0;
    for (i, item) in placement.iter().enumerate() {
        let Some(item) = item else { continue };
        total += item.intrinsic;
        for other in placement.iter().skip(i + 1).flatten() {
            total += label_pair_cost(item.rect, other.rect);
        }
    }
    total
}

fn label_candidate_conflict(
    rect: Rect,
    task_idx: usize,
    tasks: &[LabelTask],
    placement: &[Option<LabelChoice>],
    boxes: &[Rect],
    routes: &[Vec<Pt>],
    edges: &[EdgeSpec],
) -> f64 {
    let task = &tasks[task_idx];
    let Some(edge) = edges.get(task.edge) else {
        return 0.0;
    };
    let skip = skip_node_for_label(edge, task.kind);
    let padded = rect.inflated(LABEL_PADDING);
    let mut conflict = 0.0;
    for (ni, node) in boxes.iter().enumerate() {
        if Some(ni) == skip {
            if rect.overlaps(node) {
                conflict += LABEL_ENDPOINT_OVERLAP_FACTOR;
            }
            continue;
        }
        if rect.overlaps(node) {
            conflict += LABEL_NODE_OVERLAP_WEIGHT;
        } else if padded.overlaps(node) {
            conflict += LABEL_NODE_OVERLAP_WEIGHT * LABEL_NODE_PADDED_FACTOR;
        }
    }
    for (oi, route) in routes.iter().enumerate() {
        if oi == task.edge {
            continue;
        }
        if route_enters_box(route, &rect) {
            conflict += LABEL_EDGE_CROSSING_WEIGHT;
        } else if route_enters_box(route, &padded) {
            conflict += LABEL_EDGE_CROSSING_WEIGHT * LABEL_EDGE_PADDED_FACTOR;
        }
    }
    for (oi, other) in placement.iter().enumerate() {
        if oi == task_idx {
            continue;
        }
        if let Some(other) = other {
            if rect.overlaps(&other.rect) {
                conflict += LABEL_LABEL_OVERLAP_WEIGHT;
            } else if padded.overlaps(&other.rect)
                || other.rect.inflated(LABEL_PADDING).overlaps(&rect)
            {
                conflict += LABEL_LABEL_OVERLAP_WEIGHT * LABEL_LABEL_PADDED_FACTOR;
            }
        }
    }
    conflict
}

fn greedy_label_trial(
    tasks: &[LabelTask],
    order: &[usize],
    work: &mut LabelWork,
) -> Vec<Option<LabelChoice>> {
    let mut placement: Vec<Option<LabelChoice>> = vec![None; tasks.len()];
    for &ti in order {
        let choice = choose_best_label_candidate(ti, tasks, &placement, work);
        placement[ti] = Some(choice);
    }
    placement
}

fn refine_label_trial(
    tasks: &[LabelTask],
    placement: &mut [Option<LabelChoice>],
    order: &[usize],
    boxes: &[Rect],
    routes: &[Vec<Pt>],
    edges: &[EdgeSpec],
    work: &mut LabelWork,
    passes: &mut usize,
) {
    for _ in 0..LABEL_REFINE_PASSES {
        if work.remaining() == 0 {
            break;
        }
        let mut changed = false;
        for &ti in order {
            if work.remaining() == 0 {
                break;
            }
            let Some(current) = placement[ti] else {
                continue;
            };
            let old_pair = label_pair_sum(ti, placement);
            let old_cost = current.intrinsic + old_pair;
            let old_conflict =
                label_candidate_conflict(current.rect, ti, tasks, placement, boxes, routes, edges);
            placement[ti] = None;
            let candidate = choose_best_label_candidate(ti, tasks, placement, work);
            let new_pair = {
                let mut cost = 0.0;
                for (oi, other) in placement.iter().enumerate() {
                    if oi == ti {
                        continue;
                    }
                    if let Some(other) = other {
                        cost += label_pair_cost(candidate.rect, other.rect);
                    }
                }
                cost
            };
            let new_cost = candidate.intrinsic + new_pair;
            let new_conflict = label_candidate_conflict(
                candidate.rect,
                ti,
                tasks,
                placement,
                boxes,
                routes,
                edges,
            );
            if new_cost < old_cost - 1e-9
                || (old_conflict > 1e-9 && new_conflict < old_conflict - 1e-9)
            {
                placement[ti] = Some(candidate);
                changed = true;
            } else {
                placement[ti] = Some(current);
            }
        }
        *passes += 1;
        if !changed {
            break;
        }
    }
}

fn place_labels_with_stats(
    boxes: &[Rect],
    routes: &[Vec<Pt>],
    edges: &[EdgeSpec],
) -> (Vec<EdgeLabelRects>, LabelStats) {
    let tasks = build_label_tasks(boxes, routes, edges);
    let mut labels: Vec<EdgeLabelRects> = vec![[None; 4]; edges.len()];
    if tasks.is_empty() {
        return (labels, LabelStats::default());
    }
    let mut work = LabelWork::new(LABEL_SEARCH_WORK_LIMIT);
    let base_order: Vec<usize> = (0..tasks.len()).collect();
    let mut placement = greedy_label_trial(&tasks, &base_order, &mut work);
    let mut refine_passes = 0usize;
    let mut trials = 1usize;
    refine_label_trial(
        &tasks,
        &mut placement,
        &base_order,
        boxes,
        routes,
        edges,
        &mut work,
        &mut refine_passes,
    );
    let base_objective = label_placement_objective(&placement);
    // Deterministic perturbation trial with reversed greedy order when the
    // greedy/refinement result still has conflicts and work budget permits.
    if base_objective > 1e-9 && work.remaining() > LABEL_SEARCH_WORK_LIMIT / 4 {
        let mut alt_order = base_order.clone();
        alt_order.reverse();
        let mut alt = greedy_label_trial(&tasks, &alt_order, &mut work);
        let mut alt_passes = 0usize;
        refine_label_trial(
            &tasks,
            &mut alt,
            &alt_order,
            boxes,
            routes,
            edges,
            &mut work,
            &mut alt_passes,
        );
        trials += 1;
        refine_passes += alt_passes;
        if label_placement_objective(&alt) < base_objective - 1e-9 {
            placement = alt;
        }
    }
    // Padding repair: prioritize removing exact/padded conflicts even when a
    // farther candidate slightly increases the distance term.
    for _ in 0..LABEL_REPAIR_PASSES {
        if work.remaining() == 0 {
            break;
        }
        let mut any_repaired = false;
        for &ti in &base_order {
            if work.remaining() == 0 {
                break;
            }
            let Some(current) = placement[ti] else {
                continue;
            };
            let conflict = label_candidate_conflict(
                current.rect,
                ti,
                &tasks,
                &placement,
                boxes,
                routes,
                edges,
            );
            if conflict <= 1e-9 {
                continue;
            }
            let old_pair = label_pair_sum(ti, &placement);
            let old_total = current.intrinsic + old_pair;
            placement[ti] = None;
            let mut best: Option<(f64, f64, LabelChoice)> = None;
            for cand in &tasks[ti].candidates {
                if !work.spend() {
                    break;
                }
                let c = label_candidate_conflict(
                    cand.rect, ti, &tasks, &placement, boxes, routes, edges,
                );
                let mut pair = 0.0;
                for (oi, other) in placement.iter().enumerate() {
                    if oi != ti {
                        if let Some(other) = other {
                            pair += label_pair_cost(cand.rect, other.rect);
                        }
                    }
                }
                let total = cand.intrinsic + pair;
                if best.is_none_or(|(bc, bt, _)| {
                    c < bc - 1e-9 || ((c - bc).abs() <= 1e-9 && total < bt - 1e-9)
                }) {
                    best = Some((
                        c,
                        total,
                        LabelChoice {
                            rect: cand.rect,
                            intrinsic: cand.intrinsic,
                        },
                    ));
                }
            }
            if let Some((best_conflict, best_total, choice)) = best {
                if best_conflict < conflict - 1e-9
                    || (best_conflict <= conflict + 1e-9 && best_total < old_total - 1e-9)
                {
                    placement[ti] = Some(choice);
                    any_repaired = true;
                    continue;
                }
            }
            placement[ti] = Some(current);
        }
        if !any_repaired {
            break;
        }
    }
    for (ti, task) in tasks.iter().enumerate() {
        if let Some(choice) = placement[ti] {
            labels[task.edge][task.kind.index()] = Some(Rect {
                x: choice.rect.x,
                y: choice.rect.y,
                w: task.w,
                h: task.h,
            });
        }
    }
    let stats = LabelStats {
        candidates: tasks.iter().map(|t| t.candidates.len()).sum(),
        work: work.used,
        work_limit: work.limit,
        refine_passes,
        trials,
    };
    (labels, stats)
}

fn place_labels(boxes: &[Rect], routes: &[Vec<Pt>], edges: &[EdgeSpec]) -> Vec<EdgeLabelRects> {
    let (labels, stats) = place_labels_with_stats(boxes, routes, edges);
    debug_assert!(stats.work <= stats.work_limit);
    debug_assert!(stats.refine_passes <= LABEL_REFINE_PASSES * stats.trials.max(1));
    debug_assert!(
        stats.candidates > 0
            || labels
                .iter()
                .all(|edge_labels| edge_labels.iter().all(Option::is_none))
    );
    labels
}

/// Grid-detour avoidance: when a placed label conflicts with a node, another
/// label, or another route, try offsetting an internal route segment around
/// the label and keep the detour only if the overall label penalty improves.
fn detour_routes_for_labels(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    routes: &mut Vec<Vec<Pt>>,
    labels: &mut Vec<EdgeLabelRects>,
) {
    let base_penalty = label_penalty(boxes, routes, labels, edges);
    if base_penalty <= 1e-9 {
        return;
    }
    let mut attempts = 0usize;
    for ei in 0..edges.len() {
        if attempts >= 8 {
            break;
        }
        if edges[ei].u == edges[ei].v || edges[ei].labels.iter().all(Option::is_none) {
            continue;
        }
        let mut max_dim = 0.0f64;
        for dims in edges[ei].labels.iter().flatten() {
            max_dim = max_dim.max(dims.0).max(dims.1);
        }
        if max_dim <= 0.0 || routes[ei].len() < 4 {
            continue;
        }
        let mut improved = false;
        let mut best_penalty = base_penalty;
        let mut best_routes = routes.clone();
        let mut best_labels = labels.clone();
        let n = routes[ei].len();
        for si in 1..n - 2 {
            if attempts >= 8 {
                break;
            }
            let a = routes[ei][si];
            let b = routes[ei][si + 1];
            let horizontal = (a.1 - b.1).abs() < EPS;
            let vertical = (a.0 - b.0).abs() < EPS;
            if !horizontal && !vertical {
                continue;
            }
            for sign in [1.0, -1.0] {
                attempts += 1;
                let delta = sign * (max_dim / 2.0 + LABEL_PADDING * 2.0);
                let mut cand_routes = routes.clone();
                if horizontal {
                    cand_routes[ei][si].1 += delta;
                    cand_routes[ei][si + 1].1 += delta;
                } else {
                    cand_routes[ei][si].0 += delta;
                    cand_routes[ei][si + 1].0 += delta;
                }
                if !route_orthogonal_and_clear(
                    &cand_routes[ei],
                    boxes,
                    edges[ei].u,
                    edges[ei].v,
                    true,
                ) {
                    continue;
                }
                let cand_labels = place_labels(boxes, &cand_routes, edges);
                let penalty = label_penalty(boxes, &cand_routes, &cand_labels, edges);
                if penalty < best_penalty - 1e-9 {
                    best_penalty = penalty;
                    best_routes = cand_routes;
                    best_labels = cand_labels;
                    improved = true;
                }
                if attempts >= 8 {
                    break;
                }
            }
        }
        if improved {
            *routes = best_routes;
            *labels = best_labels;
        }
    }
}

fn route_midpoint(route: &[Pt]) -> (Pt, bool) {
    if route.is_empty() {
        return ((0.0, 0.0), true);
    }
    if route.len() == 1 {
        return (route[0], true);
    }
    let mut total = 0.0;
    for seg in route.windows(2) {
        total += (seg[1].0 - seg[0].0).abs() + (seg[1].1 - seg[0].1).abs();
    }
    let target = total / 2.0;
    let mut acc = 0.0;
    for seg in route.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = (b.0 - a.0).abs() + (b.1 - a.1).abs();
        let horizontal = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
        if acc + len >= target - 1e-9 && len > 0.0 {
            let t = ((target - acc) / len).clamp(0.0, 1.0);
            return ((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), horizontal);
        }
        acc += len;
    }
    (route[route.len() - 1], true)
}

fn route_enters_box(route: &[Pt], box_: &Rect) -> bool {
    route
        .windows(2)
        .any(|seg| segment_enters_box(seg[0], seg[1], box_))
}

fn point_strictly_inside(p: Pt, r: &Rect) -> bool {
    p.0 > r.x + EPS && p.0 < r.right() - EPS && p.1 > r.y + EPS && p.1 < r.bottom() - EPS
}

fn segment_enters_box(a: Pt, b: Pt, r: &Rect) -> bool {
    let x0 = r.x + EPS;
    let x1 = r.right() - EPS;
    let y0 = r.y + EPS;
    let y1 = r.bottom() - EPS;
    if x0 >= x1 || y0 >= y1 {
        return false;
    }
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut tmin = 0.0f64;
    let mut tmax = 1.0f64;
    for (p, q) in [
        (dx, x1 - a.0),
        (-dx, a.0 - x0),
        (dy, y1 - a.1),
        (-dy, a.1 - y0),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > tmax {
                    return false;
                }
                if t > tmin {
                    tmin = t;
                }
            } else {
                if t < tmin {
                    return false;
                }
                if t < tmax {
                    tmax = t;
                }
            }
        }
    }
    tmax >= tmin
}

fn orientation(p: Pt, q: Pt, r: Pt) -> f64 {
    (q.1 - p.1) * (r.0 - p.0) - (q.0 - p.0) * (r.1 - p.1)
}

fn equal_signs(a: f64, b: f64) -> bool {
    (a > 0.0 && b > 0.0) || (a == 0.0 && b == 0.0) || (a < 0.0 && b < 0.0)
}

fn classify_crossing(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let abc = orientation(a, b, c);
    let abd = orientation(a, b, d);
    if equal_signs(abc, abd) {
        return false;
    }
    let cda = orientation(c, d, a);
    let cdb = orientation(c, d, b);
    if equal_signs(cda, cdb) {
        return false;
    }
    if abc != 0.0 && abd != 0.0 && cda != 0.0 && cdb != 0.0 {
        return true;
    }
    if (a.0 == b.0 && (a.0 == c.0 || a.0 == d.0)) || (a.1 == b.1 && (a.1 == c.1 || a.1 == d.1)) {
        return false;
    }
    true
}

fn crossing_count(routes: &[Vec<Pt>]) -> i64 {
    let mut count = 0i64;
    for i in 0..routes.len() {
        for j in i + 1..routes.len() {
            let ra = &routes[i];
            let rb = &routes[j];
            for a in 1..ra.len() {
                for b in 1..rb.len() {
                    if classify_crossing(ra[a - 1], ra[a], rb[b - 1], rb[b]) {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

fn label_penalty(
    boxes: &[Rect],
    routes: &[Vec<Pt>],
    labels: &[EdgeLabelRects],
    edges: &[EdgeSpec],
) -> f64 {
    let mut penalty = 0.0;
    let mut flat: Vec<(usize, Rect)> = Vec::new();
    for (ei, edge_labels) in labels.iter().enumerate() {
        for kind in LABEL_KINDS {
            let Some(rect) = edge_labels[kind.index()] else {
                continue;
            };
            let padded = rect.inflated(LABEL_PADDING);
            let skip = edges
                .get(ei)
                .and_then(|edge| skip_node_for_label(edge, kind));
            let mut node_score = 0.0;
            for (ni, node) in boxes.iter().enumerate() {
                if Some(ni) == skip {
                    continue;
                }
                if rect.overlaps(node) {
                    node_score += 1.0;
                } else if padded.overlaps(node) {
                    node_score += LABEL_NODE_PADDED_FACTOR;
                }
            }
            let mut edge_score = 0.0;
            for (oi, route) in routes.iter().enumerate() {
                if oi == ei {
                    continue;
                }
                if route_enters_box(route, &padded) {
                    if route_enters_box(route, &rect) {
                        edge_score += 1.0;
                    } else {
                        edge_score += LABEL_EDGE_PADDED_FACTOR;
                    }
                }
            }
            penalty +=
                LABEL_NODE_OVERLAP_WEIGHT * node_score + LABEL_EDGE_CROSSING_WEIGHT * edge_score;
            flat.push((ei, rect));
        }
    }
    for i in 0..flat.len() {
        for j in i + 1..flat.len() {
            let a = flat[i].1;
            let b = flat[j].1;
            if a.overlaps(&b) {
                penalty += LABEL_LABEL_OVERLAP_WEIGHT;
            } else if a.inflated(LABEL_PADDING).overlaps(&b)
                || b.inflated(LABEL_PADDING).overlaps(&a)
            {
                penalty += LABEL_LABEL_OVERLAP_WEIGHT * LABEL_LABEL_PADDED_FACTOR;
            }
        }
    }
    penalty
}
fn score_candidate(
    boxes: &[Rect],
    routes: &[Vec<Pt>],
    labels: &[EdgeLabelRects],
    edges: &[EdgeSpec],
) -> Score {
    let mut hard = 0i64;
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            if boxes[i].overlaps(&boxes[j]) {
                hard += 1;
            }
        }
    }
    for (ei, route) in routes.iter().enumerate() {
        let edge = &edges[ei];
        let tail_custom = edge.tail_cluster.is_some() || edge.tail_anchor.is_some();
        let head_custom = edge.head_cluster.is_some() || edge.head_anchor.is_some();
        for (ni, node) in boxes.iter().enumerate() {
            let mut obstructed = false;
            for j in 1..route.len() {
                if j == 1 && ni == edge.u && (tail_custom || !point_strictly_inside(route[0], node))
                {
                    continue;
                }
                if j == route.len() - 1
                    && ni == edge.v
                    && (head_custom || !point_strictly_inside(route[route.len() - 1], node))
                {
                    continue;
                }
                if segment_enters_box(route[j - 1], route[j], node) {
                    obstructed = true;
                    break;
                }
            }
            if obstructed {
                hard += 1;
            }
        }
    }
    let mut penalty = 0.0;
    for route in routes {
        penalty += route.len().saturating_sub(2) as f64 * 0.5;
        for seg in route.windows(2) {
            if seg[0].0 != seg[1].0 && seg[0].1 != seg[1].1 {
                penalty += 3.0;
            }
        }
    }
    penalty += crossing_count(routes) as f64;
    penalty += label_penalty(boxes, routes, labels, edges);

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include = |p: Pt| {
        min_x = min_x.min(p.0);
        max_x = max_x.max(p.0);
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    };
    for b in boxes {
        include((b.x, b.y));
        include((b.right(), b.bottom()));
    }
    for route in routes {
        for &p in route {
            include(p);
        }
    }
    for labels in labels.iter() {
        for label in labels.iter().flatten() {
            include((label.x, label.y));
            include((label.right(), label.bottom()));
        }
    }
    let (w, h) = if min_x.is_finite() {
        ((max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
    } else {
        (0.0, 0.0)
    };
    let area = w * h;
    let skew = if w == h || w.max(h) == 0.0 {
        0.0
    } else {
        1.0 - w.min(h) / w.max(h)
    };
    Score {
        hard,
        penalty,
        area,
        skew,
    }
}

// ---------------------------------------------------------------------------
// P6: clusters / containers
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct ClusterInfo {
    path: Vec<usize>,
    parent: Option<usize>,
    children: Vec<usize>,
    direct_nodes: Vec<usize>,
    all_nodes: Vec<usize>,
    label_text: Option<String>,
    label_dimen: Option<(f64, f64)>,
}

fn is_cluster_path(g: &Graph, path: &[usize]) -> bool {
    let name = g.subgraph(path).name().as_bytes();
    (name.len() >= 7 && name[..7].eq_ignore_ascii_case(b"cluster"))
        || g.attr(path, AttrCat::Graph, "cluster")
            .is_some_and(crate::common::map_bool)
}

fn discover_clusters(
    g: &Graph,
    nlist: &[usize],
    local_of: &[usize],
) -> Result<Vec<ClusterInfo>, LayoutFailure> {
    fn walk(g: &Graph, path: &[usize], parent: Option<usize>, out: &mut Vec<ClusterInfo>) {
        for i in 0..g.subgraph(path).subgraphs.len() {
            let mut child = path.to_vec();
            child.push(i);
            if is_cluster_path(g, &child) {
                let idx = out.len();
                out.push(ClusterInfo {
                    path: child.clone(),
                    parent,
                    children: Vec::new(),
                    direct_nodes: Vec::new(),
                    all_nodes: Vec::new(),
                    label_text: None,
                    label_dimen: None,
                });
                if let Some(p) = parent {
                    out[p].children.push(idx);
                }
                walk(g, &child, Some(idx), out);
            } else {
                walk(g, &child, parent, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(g, &[], None, &mut out);
    if out.is_empty() {
        return Ok(out);
    }
    let n_nodes = nlist.len();
    let mut raw: Vec<Vec<usize>> = vec![Vec::new(); out.len()];
    for (ci, c) in out.iter().enumerate() {
        let mut nodes = Vec::new();
        for (id, _) in g.iter_local_nodes(&c.path) {
            if let Some(&li) = local_of.get(id) {
                if li != usize::MAX && li < n_nodes {
                    nodes.push(li);
                }
            }
        }
        nodes.sort_unstable();
        nodes.dedup();
        raw[ci] = nodes;
    }
    for ci in 0..out.len() {
        out[ci].all_nodes = raw[ci].clone();
    }
    let mut direct: Vec<Vec<usize>> = Vec::with_capacity(out.len());
    for ci in 0..out.len() {
        let mut excluded = vec![false; n_nodes];
        for &ch in &out[ci].children {
            for &n in &out[ch].all_nodes {
                if n < n_nodes {
                    excluded[n] = true;
                }
            }
        }
        let mut d: Vec<usize> = out[ci]
            .all_nodes
            .iter()
            .copied()
            .filter(|&n| !excluded[n])
            .collect();
        d.sort_unstable();
        d.dedup();
        direct.push(d);
    }
    let mut owner = vec![usize::MAX; n_nodes];
    for ci in 0..out.len() {
        out[ci].direct_nodes = direct[ci].clone();
        for &n in &direct[ci] {
            if owner[n] != usize::MAX && owner[n] != ci {
                return Err(fail(format!(
                    "tala cluster member belongs to multiple clusters at paths {:?} and {:?}",
                    out[owner[n]].path, out[ci].path
                )));
            }
            owner[n] = ci;
        }
    }
    for ci in 0..out.len() {
        let raw_label = g
            .subgraph(&out[ci].path)
            .attrs
            .own
            .get("label")
            .unwrap_or("")
            .to_string();
        let label_text = if raw_label.is_empty() {
            None
        } else {
            Some(raw_label)
        };
        let label_dimen = label_text.as_ref().map(|raw| {
            let font = crate::common::shape::text::graph_font_at(g, &out[ci].path);
            let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
            let label = crate::common::shape::text::make_graph_label_at(
                g,
                &out[ci].path,
                raw,
                &font,
                &mut quiet,
            );
            label.dimen
        });
        if out[ci].direct_nodes.is_empty() && out[ci].children.is_empty() && label_text.is_none() {
            return Err(fail(format!(
                "tala cluster at path {:?} has no member nodes or label",
                out[ci].path
            )));
        }
        out[ci].label_text = label_text;
        out[ci].label_dimen = label_dimen;
    }
    Ok(out)
}

fn root_direct_nodes(n_nodes: usize, clusters: &[ClusterInfo]) -> Vec<usize> {
    let mut in_cluster = vec![false; n_nodes];
    for c in clusters {
        if c.parent.is_none() {
            for &n in &c.all_nodes {
                if n < n_nodes {
                    in_cluster[n] = true;
                }
            }
        }
    }
    (0..n_nodes).filter(|&n| !in_cluster[n]).collect()
}

fn shift_rect(r: Rect, dx: f64, dy: f64) -> Rect {
    Rect {
        x: r.x + dx,
        y: r.y + dy,
        w: r.w,
        h: r.h,
    }
}

fn cluster_label_rel_y(label_dimen: Option<(f64, f64)>) -> f64 {
    let lh = label_dimen.map(|d| d.1).unwrap_or(0.0);
    (CONTAINER_PADDING + lh + CLUSTER_LABEL_PADDING) / 2.0
}

#[derive(Clone, Copy, Debug)]
struct HostAnchorHint {
    rect: Rect,
    fx: f64,
    fy: f64,
}

#[derive(Clone, Default)]
struct HostHint {
    width: Option<f64>,
    height: Option<f64>,
    reuse_anchors: bool,
    anchors: BTreeMap<usize, HostAnchorHint>,
}

#[derive(Clone, Default)]
struct NestedHints {
    hosts: Vec<Option<HostHint>>,
}

impl NestedHints {
    fn host(&self, ci: usize) -> Option<&HostHint> {
        self.hosts.get(ci).and_then(|h| h.as_ref())
    }
}

/// Captured anchor inside a nested hint host (graphviz layout points, y-up).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NestedHintAnchor {
    pub node: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Captured frame + child anchors of one nested hint host container.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NestedHintHost {
    pub path: String,
    pub path_indices: Vec<usize>,
    pub width: f64,
    pub height: f64,
    pub rigid: bool,
    pub reuse: bool,
    pub anchors: Vec<NestedHintAnchor>,
}

/// Extracted nested-graph state that can be reused across layout runs
/// (`tala-nested-hints` attribute state or the explicit capture/apply API).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NestedGraphInfo {
    pub hosts: Vec<NestedHintHost>,
}

impl NestedGraphInfo {
    pub fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }

    pub fn host(&self, path: &str) -> Option<&NestedHintHost> {
        self.hosts.iter().find(|h| h.path == path)
    }
}

fn nested_path_name(g: &Graph, path: &[usize]) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(path.len());
    for (depth, &ix) in path.iter().enumerate() {
        let mut prefix = path[..depth].to_vec();
        prefix.push(ix);
        let name = g.subgraph(&prefix).name().to_string();
        if !name.is_empty() {
            parts.push(name);
        } else {
            parts.push(
                prefix
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join("."),
            );
        }
    }
    parts.join(".")
}

fn graph_path_exists(g: &Graph, path: &[usize]) -> bool {
    let mut cur = g;
    for &ix in path {
        let Some(sub) = cur.subgraphs.get(ix) else {
            return false;
        };
        cur = sub;
    }
    true
}

/// Extract nested hint host frames and anchor placements from a completed
/// TALA layout (or any graph with published node/cluster geometry).
pub fn extract_nested_graph_info(g: &Graph) -> NestedGraphInfo {
    let nlist: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
    let n_all = g.iter_nodes().count();
    let mut local_of = vec![usize::MAX; n_all];
    for (i, &gid) in nlist.iter().enumerate() {
        if gid < n_all {
            local_of[gid] = i;
        }
    }
    let Ok(clusters) = discover_clusters(g, &nlist, &local_of) else {
        return NestedGraphInfo::default();
    };
    let mut hosts = Vec::new();
    for (ci, c) in clusters.iter().enumerate() {
        let Some(cg) = g.layout.clusters.get(ci) else {
            continue;
        };
        let bb = cg.bb;
        let width = (bb.1.0 - bb.0.0).max(0.0);
        let height = (bb.1.1 - bb.0.1).max(0.0);
        let mut anchors = Vec::new();
        for &local in &c.direct_nodes {
            let Some(&gid) = nlist.get(local) else {
                continue;
            };
            let Some(geom) = g.layout.node_geom.get(gid).copied().flatten() else {
                continue;
            };
            let (x, y) = (
                (geom.bb.0.0 + geom.bb.1.0) / 2.0,
                (geom.bb.0.1 + geom.bb.1.1) / 2.0,
            );
            anchors.push(NestedHintAnchor {
                node: g.node_name(gid).to_string(),
                x,
                y,
                width: (geom.bb.1.0 - geom.bb.0.0).max(0.0),
                height: (geom.bb.1.1 - geom.bb.0.1).max(0.0),
            });
        }
        if width <= 0.0 && height <= 0.0 && anchors.is_empty() {
            continue;
        }
        hosts.push(NestedHintHost {
            path: nested_path_name(g, &c.path),
            path_indices: c.path.clone(),
            width,
            height,
            rigid: own_bool_attr(g, &c.path, "tala-hint-rigid").unwrap_or(false),
            reuse: own_bool_attr(g, &c.path, "tala-hint-reuse").unwrap_or(false),
            anchors,
        });
    }
    NestedGraphInfo { hosts }
}

/// Alias for capturing nested hint state for later reuse.
pub fn capture_nested_hint_state(g: &Graph) -> NestedGraphInfo {
    extract_nested_graph_info(g)
}

/// Apply captured nested hint state by authoring deterministic
/// `tala-hint-*` container attrs and child anchor `pos` attrs. Returns the
/// number of hosts matched in the target graph.
pub fn apply_nested_graph_info(g: &mut Graph, info: &NestedGraphInfo) -> usize {
    if info.hosts.is_empty() {
        return 0;
    }
    g.subgraph_mut(&[])
        .attrs
        .own
        .set("tala-nested-hints", "true");
    let mut applied = 0usize;
    for host in &info.hosts {
        if host.path_indices.is_empty() || !graph_path_exists(g, &host.path_indices) {
            continue;
        }
        {
            let sub = g.subgraph_mut(&host.path_indices);
            let mut set_hint = |name: &str, value: &str| {
                sub.attrs.graph.set(name, value);
                sub.attrs.own.set(name, value);
            };
            if host.width > 0.0 {
                set_hint("tala-hint-width", &format_num(host.width));
            }
            if host.height > 0.0 {
                set_hint("tala-hint-height", &format_num(host.height));
            }
            set_hint("tala-hint-rigid", if host.rigid { "true" } else { "false" });
            set_hint("tala-hint-reuse", "true");
            applied += 1;
        }
        let anchor_names: BTreeMap<&str, &NestedHintAnchor> =
            host.anchors.iter().map(|a| (a.node.as_str(), a)).collect();
        let node_ids: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
        for id in node_ids {
            let name = g.node_name(id).to_string();
            if let Some(anchor) = anchor_names.get(name.as_str()) {
                let x_in = anchor.x / POINTS_PER_INCH;
                let y_in = anchor.y / POINTS_PER_INCH;
                g.node_mut(id).attrs.set("pos", &format!("{x_in},{y_in}"));
            }
        }
    }
    applied
}

/// Alias for applying captured nested hint state.
pub fn restore_nested_hint_state(g: &mut Graph, info: &NestedGraphInfo) -> usize {
    apply_nested_graph_info(g, info)
}

fn own_f64_attr(g: &Graph, path: &[usize], names: &[&str]) -> Option<f64> {
    for name in names {
        if let Some(v) = explicit_graph_attr(g, path, name).and_then(parse_f64_attr) {
            if v > 0.0 {
                return Some(v);
            }
        }
    }
    None
}

fn discover_nested_hints(
    g: &Graph,
    clusters: &[ClusterInfo],
    nlist: &[usize],
    node_specs: &[NodeSpec],
) -> NestedHints {
    if clusters.is_empty() {
        return NestedHints::default();
    }
    let root_rigid = graph_bool_attr(g, "tala-hint-rigid");
    let root_reuse = graph_bool_attr(g, "tala-hint-reuse");
    let root_inherit = g
        .attr(&[], AttrCat::Graph, "tala-hint-inherit")
        .and_then(parse_bool_attr)
        .unwrap_or(true);
    let mut effective = vec![(false, false); clusters.len()];
    let mut hosts: Vec<Option<HostHint>> = vec![None; clusters.len()];
    for (ci, c) in clusters.iter().enumerate() {
        let parent_cfg = c
            .parent
            .map(|p| effective[p])
            .unwrap_or((root_rigid, root_reuse));
        let inherit = own_bool_attr(g, &c.path, "tala-hint-inherit").unwrap_or(root_inherit);
        let own_rigid = own_bool_attr(g, &c.path, "tala-hint-rigid");
        let own_reuse = own_bool_attr(g, &c.path, "tala-hint-reuse");
        let rigid = own_rigid.unwrap_or(if inherit { parent_cfg.0 } else { false });
        let reuse = own_reuse.unwrap_or(if inherit { parent_cfg.1 } else { false });
        effective[ci] = (rigid, reuse);
        let width = own_f64_attr(g, &c.path, &["tala-hint-width", "tala-host-width", "width"]);
        let height = own_f64_attr(
            g,
            &c.path,
            &["tala-hint-height", "tala-host-height", "height"],
        );
        let mut raw_boxes: BTreeMap<usize, Rect> = BTreeMap::new();
        for &local in &c.direct_nodes {
            if let Some(&gid) = nlist.get(local) {
                if let Some(((x_in, y_in), _)) = parse_node_prev_pos(g, gid) {
                    let (x, y) = (x_in * POINTS_PER_INCH, y_in * POINTS_PER_INCH);
                    let spec = node_specs[local];
                    raw_boxes.insert(
                        local,
                        Rect {
                            x: x - spec.w / 2.0,
                            y: -y - spec.h / 2.0,
                            w: spec.w,
                            h: spec.h,
                        },
                    );
                }
            }
        }
        let mut anchors: BTreeMap<usize, HostAnchorHint> = BTreeMap::new();
        if !raw_boxes.is_empty() {
            let min_x = raw_boxes
                .values()
                .map(|r| r.x)
                .fold(f64::INFINITY, f64::min);
            let min_y = raw_boxes
                .values()
                .map(|r| r.y)
                .fold(f64::INFINITY, f64::min);
            let max_x = raw_boxes
                .values()
                .map(|r| r.right())
                .fold(f64::NEG_INFINITY, f64::max);
            let max_y = raw_boxes
                .values()
                .map(|r| r.bottom())
                .fold(f64::NEG_INFINITY, f64::max);
            let content_w = (max_x - min_x).max(EPS);
            let content_h = (max_y - min_y).max(EPS);
            for (&local, &r) in &raw_boxes {
                let normalized = Rect {
                    x: r.x - min_x,
                    y: r.y - min_y,
                    w: r.w,
                    h: r.h,
                };
                anchors.insert(
                    local,
                    HostAnchorHint {
                        rect: normalized,
                        fx: normalized.cx() / content_w,
                        fy: normalized.cy() / content_h,
                    },
                );
            }
        }
        let reuse_anchors = (reuse || rigid)
            && !c.direct_nodes.is_empty()
            && c.children.is_empty()
            && anchors.len() == c.direct_nodes.len();
        if rigid || reuse || width.is_some() || height.is_some() || !anchors.is_empty() {
            hosts[ci] = Some(HostHint {
                width,
                height,
                reuse_anchors,
                anchors,
            });
        }
    }
    NestedHints { hosts }
}

fn cluster_frame(
    content_w: f64,
    content_h: f64,
    label_dimen: Option<(f64, f64)>,
    hint: Option<&HostHint>,
) -> (f64, f64, f64) {
    let lw = label_dimen.map(|d| d.0).unwrap_or(0.0);
    let lh = label_dimen.map(|d| d.1).unwrap_or(0.0);
    let pad_top = CONTAINER_PADDING
        + if label_dimen.is_some() {
            lh + CLUSTER_LABEL_PADDING
        } else {
            0.0
        };
    let min_width = if label_dimen.is_some() {
        lw + 2.0 * CONTAINER_PADDING
    } else {
        0.0
    };
    let mut width = (content_w + 2.0 * CONTAINER_PADDING).max(min_width);
    let mut height = content_h + pad_top + CONTAINER_PADDING;
    if let Some(h) = hint {
        if let Some(w) = h.width {
            width = width.max(w);
        }
        if let Some(ht) = h.height {
            height = height.max(ht);
        }
    }
    (width, height, pad_top)
}

struct ClusterLayout {
    bbox: Rect,
    node_boxes: BTreeMap<usize, Rect>,
    cluster_boxes: BTreeMap<usize, Rect>,
}

enum ScopeItem {
    Node(usize),
    Cluster(usize, usize),
}

fn map_cluster_tree(
    clusters: &[ClusterInfo],
    ci: usize,
    item: usize,
    map: &mut BTreeMap<usize, usize>,
) {
    map.insert(ci, item);
    for &ch in &clusters[ci].children {
        map_cluster_tree(clusters, ch, item, map);
    }
}

#[cfg(test)]
fn layout_cluster_recursive(
    ci: usize,
    g: &Graph,
    clusters: &[ClusterInfo],
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
    seed: i64,
    inherited_direction: Direction,
) -> Result<ClusterLayout, LayoutFailure> {
    let shapes: Vec<ShapeSpec> = vec![ShapeSpec::rect(); node_specs.len()];
    layout_cluster_recursive_hinted(
        ci,
        g,
        clusters,
        node_specs,
        edges,
        &shapes,
        seed,
        inherited_direction,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn layout_cluster_recursive_hinted(
    ci: usize,
    g: &Graph,
    clusters: &[ClusterInfo],
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
    shapes: &[ShapeSpec],
    seed: i64,
    inherited_direction: Direction,
    hints: Option<&NestedHints>,
) -> Result<ClusterLayout, LayoutFailure> {
    let direction = Direction::from_graph_at(g, &clusters[ci].path, inherited_direction);
    let host_hint = hints.and_then(|h| h.host(ci));
    let mut child_layouts: Vec<(usize, ClusterLayout)> = Vec::new();
    for &ch in &clusters[ci].children {
        let cl = layout_cluster_recursive_hinted(
            ch, g, clusters, node_specs, edges, shapes, seed, direction, hints,
        )?;
        child_layouts.push((ch, cl));
    }
    let label_dimen = clusters[ci].label_dimen;
    if let Some(h) = host_hint {
        if h.reuse_anchors && clusters[ci].children.is_empty() {
            let mut node_boxes: BTreeMap<usize, Rect> = BTreeMap::new();
            let mut content_max_x = 0.0f64;
            let mut content_max_y = 0.0f64;
            for (&local, anchor) in &h.anchors {
                node_boxes.insert(local, anchor.rect);
                content_max_x = content_max_x.max(anchor.rect.right());
                content_max_y = content_max_y.max(anchor.rect.bottom());
            }
            let (width, height, pad_top) =
                cluster_frame(content_max_x, content_max_y, label_dimen, Some(h));
            let content_x = (width - content_max_x) / 2.0;
            for r in node_boxes.values_mut() {
                r.x += content_x;
                r.y += pad_top;
            }
            return Ok(ClusterLayout {
                bbox: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: width,
                    h: height,
                },
                node_boxes,
                cluster_boxes: BTreeMap::new(),
            });
        }
    }
    let mut items: Vec<ScopeItem> = Vec::new();
    let mut specs: Vec<NodeSpec> = Vec::new();
    let mut scope_shapes: Vec<ShapeSpec> = Vec::new();
    let mut item_of_node: BTreeMap<usize, usize> = BTreeMap::new();
    for &local in &clusters[ci].direct_nodes {
        let idx = items.len();
        items.push(ScopeItem::Node(local));
        specs.push(node_specs[local]);
        scope_shapes.push(shapes[local].clone());
        item_of_node.insert(local, idx);
    }
    let mut cluster_item: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, &(ch, ref cl)) in child_layouts.iter().enumerate() {
        let idx = items.len();
        items.push(ScopeItem::Cluster(ch, k));
        specs.push(NodeSpec {
            w: cl.bbox.w,
            h: cl.bbox.h,
        });
        scope_shapes.push(ShapeSpec::rect());
        for &n in &clusters[ch].all_nodes {
            item_of_node.insert(n, idx);
        }
        map_cluster_tree(clusters, ch, idx, &mut cluster_item);
    }
    if items.is_empty() {
        let (width, height, _pad_top) = cluster_frame(0.0, 0.0, label_dimen, host_hint);
        return Ok(ClusterLayout {
            bbox: Rect {
                x: 0.0,
                y: 0.0,
                w: width,
                h: height,
            },
            node_boxes: BTreeMap::new(),
            cluster_boxes: BTreeMap::new(),
        });
    }
    let mut proj_edges = Vec::new();
    for edge in edges {
        let iu = if let Some(ci) = edge.tail_cluster {
            cluster_item.get(&ci).copied()
        } else {
            item_of_node.get(&edge.u).copied()
        };
        let iv = if let Some(ci) = edge.head_cluster {
            cluster_item.get(&ci).copied()
        } else {
            item_of_node.get(&edge.v).copied()
        };
        let (Some(iu), Some(iv)) = (iu, iv) else {
            continue;
        };
        if iu != iv {
            proj_edges.push(EdgeSpec::plain(edge.global, iu, iv, [None; 4]));
        }
    }
    let components = connected_components(items.len(), &proj_edges);
    let candidate = layout_attempt(
        &specs,
        &proj_edges,
        direction,
        seed,
        &components,
        &scope_shapes,
    );
    let mut node_boxes: BTreeMap<usize, Rect> = BTreeMap::new();
    let mut cluster_boxes: BTreeMap<usize, Rect> = BTreeMap::new();
    for (idx, item) in items.iter().enumerate() {
        let b = candidate.boxes[idx];
        match *item {
            ScopeItem::Node(local) => {
                node_boxes.insert(local, b);
            }
            ScopeItem::Cluster(ch, k) => {
                let cl = &child_layouts[k].1;
                for (&n, &r) in &cl.node_boxes {
                    node_boxes.insert(n, shift_rect(r, b.x, b.y));
                }
                for (&c, &r) in &cl.cluster_boxes {
                    cluster_boxes.insert(c, shift_rect(r, b.x, b.y));
                }
                cluster_boxes.insert(ch, b);
            }
        }
    }
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include = |p: Pt| {
        min_x = min_x.min(p.0);
        max_x = max_x.max(p.0);
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    };
    for r in node_boxes.values().chain(cluster_boxes.values()) {
        include((r.x, r.y));
        include((r.right(), r.bottom()));
    }
    for route in &candidate.routes {
        for &p in route {
            include(p);
        }
    }
    if !min_x.is_finite() {
        min_x = 0.0;
        max_x = 0.0;
        min_y = 0.0;
        max_y = 0.0;
    }
    let content_w = (max_x - min_x).max(0.0);
    let content_h = (max_y - min_y).max(0.0);
    let (width, height, pad_top) = cluster_frame(content_w, content_h, label_dimen, host_hint);
    let content_x = (width - content_w) / 2.0;
    let dx = content_x - min_x;
    let dy = pad_top - min_y;
    for r in node_boxes.values_mut() {
        r.x += dx;
        r.y += dy;
    }
    for r in cluster_boxes.values_mut() {
        r.x += dx;
        r.y += dy;
    }
    Ok(ClusterLayout {
        bbox: Rect {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        },
        node_boxes,
        cluster_boxes,
    })
}

struct RootLayout {
    node_boxes: Vec<Rect>,
    cluster_boxes: Vec<Rect>,
}

fn layout_root_clustered(
    g: &Graph,
    clusters: &[ClusterInfo],
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
    shapes: &[ShapeSpec],
    seed: i64,
    direction: Direction,
    hints: Option<&NestedHints>,
) -> Result<RootLayout, LayoutFailure> {
    let n_nodes = node_specs.len();
    let top_clusters: Vec<usize> = (0..clusters.len())
        .filter(|&c| clusters[c].parent.is_none())
        .collect();
    let mut child_layouts: Vec<(usize, ClusterLayout)> = Vec::new();
    for &ci in &top_clusters {
        let cl = layout_cluster_recursive_hinted(
            ci, g, clusters, node_specs, edges, shapes, seed, direction, hints,
        )?;
        child_layouts.push((ci, cl));
    }
    let direct = root_direct_nodes(n_nodes, clusters);
    let mut items: Vec<ScopeItem> = Vec::new();
    let mut specs: Vec<NodeSpec> = Vec::new();
    let mut scope_shapes: Vec<ShapeSpec> = Vec::new();
    let mut item_of_node: BTreeMap<usize, usize> = BTreeMap::new();
    for &local in &direct {
        let idx = items.len();
        items.push(ScopeItem::Node(local));
        specs.push(node_specs[local]);
        scope_shapes.push(shapes[local].clone());
        item_of_node.insert(local, idx);
    }
    let mut cluster_item: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, &(ch, ref cl)) in child_layouts.iter().enumerate() {
        let idx = items.len();
        items.push(ScopeItem::Cluster(ch, k));
        specs.push(NodeSpec {
            w: cl.bbox.w,
            h: cl.bbox.h,
        });
        scope_shapes.push(ShapeSpec::rect());
        for &n in &clusters[ch].all_nodes {
            item_of_node.insert(n, idx);
        }
        map_cluster_tree(clusters, ch, idx, &mut cluster_item);
    }
    let mut proj_edges = Vec::new();
    for edge in edges {
        let iu = if let Some(ci) = edge.tail_cluster {
            cluster_item.get(&ci).copied()
        } else {
            item_of_node.get(&edge.u).copied()
        };
        let iv = if let Some(ci) = edge.head_cluster {
            cluster_item.get(&ci).copied()
        } else {
            item_of_node.get(&edge.v).copied()
        };
        let (Some(iu), Some(iv)) = (iu, iv) else {
            continue;
        };
        if iu != iv {
            proj_edges.push(EdgeSpec::plain(edge.global, iu, iv, [None; 4]));
        }
    }
    let zero = Rect {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };
    let mut node_boxes = vec![zero; n_nodes];
    let mut cluster_boxes = vec![zero; clusters.len()];
    if items.is_empty() {
        return Ok(RootLayout {
            node_boxes,
            cluster_boxes,
        });
    }
    let components = connected_components(items.len(), &proj_edges);
    let candidate = layout_attempt(
        &specs,
        &proj_edges,
        direction,
        seed,
        &components,
        &scope_shapes,
    );
    for (idx, item) in items.iter().enumerate() {
        let b = candidate.boxes[idx];
        match *item {
            ScopeItem::Node(local) => {
                node_boxes[local] = b;
            }
            ScopeItem::Cluster(ch, k) => {
                let cl = &child_layouts[k].1;
                for (&n, &r) in &cl.node_boxes {
                    node_boxes[n] = shift_rect(r, b.x, b.y);
                }
                for (&c, &r) in &cl.cluster_boxes {
                    cluster_boxes[c] = shift_rect(r, b.x, b.y);
                }
                cluster_boxes[ch] = b;
            }
        }
    }
    Ok(RootLayout {
        node_boxes,
        cluster_boxes,
    })
}

fn cluster_boundary_point(bb: &Rect, toward: Pt) -> Pt {
    let dx = toward.0 - bb.cx();
    let dy = toward.1 - bb.cy();
    let clamp_along = |v: f64, lo: f64, hi: f64| {
        let margin = MIN_PORT_CLEARANCE.min((hi - lo).max(0.0) / 2.0);
        if hi - lo <= 2.0 * margin + EPS {
            (lo + hi) / 2.0
        } else {
            v.clamp(lo + margin, hi - margin)
        }
    };
    if dx.abs() >= dy.abs() {
        let y = clamp_along(toward.1, bb.y, bb.bottom());
        if dx >= 0.0 {
            (bb.right(), y)
        } else {
            (bb.x, y)
        }
    } else {
        let x = clamp_along(toward.0, bb.x, bb.right());
        if dy >= 0.0 {
            (x, bb.bottom())
        } else {
            (x, bb.y)
        }
    }
}

struct ClusterRouteGrid {
    xs: Vec<f64>,
    ys: Vec<f64>,
    nx: usize,
    ny: usize,
    open: Vec<bool>,
    neighbors: Vec<[u32; 4]>,
}

impl ClusterRouteGrid {
    fn build(obstacles: &[Rect], bounds: Option<Rect>, points: &[Pt], clearance: f64) -> Self {
        let inflated: Vec<Rect> = obstacles.iter().map(|b| b.inflated(clearance)).collect();
        let mut xs: Vec<f64> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        for b in obstacles {
            xs.push(b.x);
            xs.push(b.right());
            xs.push(b.x - clearance);
            xs.push(b.right() + clearance);
            xs.push(b.cx());
            ys.push(b.y);
            ys.push(b.bottom());
            ys.push(b.y - clearance);
            ys.push(b.bottom() + clearance);
            ys.push(b.cy());
        }
        for &p in points {
            xs.push(p.0);
            ys.push(p.1);
        }
        if let Some(b) = bounds {
            xs.push(b.x);
            xs.push(b.right());
            ys.push(b.y);
            ys.push(b.bottom());
            xs.retain(|&x| x >= b.x - 1e-6 && x <= b.right() + 1e-6);
            ys.retain(|&y| y >= b.y - 1e-6 && y <= b.bottom() + 1e-6);
        } else {
            let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
            let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
            let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            for layer in 1..=OVG_BOUNDARY_LAYERS {
                let d = OVG_PADDING * layer as f64;
                xs.push(min_x - d);
                xs.push(max_x + d);
                ys.push(min_y - d);
                ys.push(max_y + d);
            }
        }
        sort_dedup(&mut xs);
        sort_dedup(&mut ys);
        if xs.is_empty() {
            xs.push(0.0);
        }
        if ys.is_empty() {
            ys.push(0.0);
        }
        let nx = xs.len();
        let ny = ys.len();
        let mut open = vec![true; nx * ny];
        for o in &inflated {
            for ix in 0..nx {
                let x = xs[ix];
                if !(x > o.x + EPS && x < o.right() - EPS) {
                    continue;
                }
                for iy in 0..ny {
                    let y = ys[iy];
                    if y > o.y + EPS && y < o.bottom() - EPS {
                        open[ix * ny + iy] = false;
                    }
                }
            }
        }
        let mut neighbors = vec![[u32::MAX; 4]; nx * ny];
        for iy in 0..ny {
            let y = ys[iy];
            let mut prev: Option<(usize, f64)> = None;
            for ix in 0..nx {
                let id = ix * ny + iy;
                if !open[id] {
                    continue;
                }
                let x = xs[ix];
                if let Some((pid, px)) = prev {
                    if segment_clear((px, y), (x, y), &inflated) {
                        neighbors[pid][1] = id as u32;
                        neighbors[id][0] = pid as u32;
                    }
                }
                prev = Some((id, x));
            }
        }
        for ix in 0..nx {
            let x = xs[ix];
            let mut prev: Option<(usize, f64)> = None;
            for iy in 0..ny {
                let id = ix * ny + iy;
                if !open[id] {
                    continue;
                }
                let y = ys[iy];
                if let Some((pid, py)) = prev {
                    if segment_clear((x, py), (x, y), &inflated) {
                        neighbors[pid][3] = id as u32;
                        neighbors[id][2] = pid as u32;
                    }
                }
                prev = Some((id, y));
            }
        }
        ClusterRouteGrid {
            xs,
            ys,
            nx,
            ny,
            open,
            neighbors,
        }
    }
}

fn cluster_grid_route(
    grid: &ClusterRouteGrid,
    start: Pt,
    start_axis: Option<u8>,
    end: Pt,
    end_axis: Option<u8>,
    costs: &RouteCosts,
    routed_segments: &[(Pt, Pt)],
) -> Option<Vec<Pt>> {
    let ix_s = coord_index(&grid.xs, start.0)?;
    let iy_s = coord_index(&grid.ys, start.1)?;
    let id_s = ix_s * grid.ny + iy_s;
    if !grid.open[id_s] {
        return None;
    }
    let ix_t = coord_index(&grid.xs, end.0)?;
    let iy_t = coord_index(&grid.ys, end.1)?;
    let id_t = ix_t * grid.ny + iy_t;
    if !grid.open[id_t] {
        return None;
    }
    let nodes = grid.nx * grid.ny;
    let mut scratch = SearchScratch::new(nodes);
    let mut heap: BinaryHeap<HeapItem> = BinaryHeap::new();
    let init_axes: &[u8] = match &start_axis {
        Some(a) => std::slice::from_ref(a),
        None => &[0u8, 1u8],
    };
    for &axis in init_axes {
        let st = id_s * 2 + axis as usize;
        scratch.dist[st] = 0.0;
        scratch.bends[st] = 0;
        scratch.parent[st] = usize::MAX;
        scratch.touched.push(st);
        let h = (end.0 - start.0).abs() + (end.1 - start.1).abs();
        heap.push(HeapItem {
            cost: 0.0,
            priority: h,
            bends: 0,
            state: st,
        });
    }
    let mut best_total = f64::INFINITY;
    let mut best_state = usize::MAX;
    while let Some(item) = heap.pop() {
        let st = item.state;
        let cur_cost = scratch.dist[st];
        if item.cost > cur_cost + 1e-9 {
            continue;
        }
        if item.priority > best_total + 1e-9 {
            break;
        }
        let id = st / 2;
        let cur_axis = (st % 2) as u8;
        if id == id_t {
            let turn = match end_axis {
                Some(a) if a != cur_axis => costs.turn,
                _ => 0.0,
            };
            let total = item.cost + turn;
            if total < best_total - 1e-9 {
                best_total = total;
                best_state = st;
            }
            continue;
        }
        let ix = id / grid.ny;
        let iy = id % grid.ny;
        for slot in 0..4usize {
            let nid = grid.neighbors[id][slot];
            if nid == u32::MAX {
                continue;
            }
            let nid = nid as usize;
            let axis: u8 = if slot < 2 { 0 } else { 1 };
            let nix = nid / grid.ny;
            let niy = nid % grid.ny;
            let a = (grid.xs[ix], grid.ys[iy]);
            let b = (grid.xs[nix], grid.ys[niy]);
            let len = (b.0 - a.0).abs() + (b.1 - a.1).abs();
            let turn = if axis == cur_axis { 0.0 } else { costs.turn };
            let mut crosses = 0usize;
            for &(c, d) in routed_segments {
                if routing_segments_cross(a, b, c, d) {
                    crosses += 1;
                }
            }
            let nd = item.cost + len + turn + crosses as f64 * costs.crossing;
            let nb = item.bends + u32::from(axis != cur_axis);
            let ns_state = nid * 2 + axis as usize;
            let old = scratch.dist[ns_state];
            let better = old.is_infinite()
                || nd < old - 1e-9
                || ((nd - old).abs() <= 1e-9 && nb < scratch.bends[ns_state]);
            if better {
                if old.is_infinite() {
                    scratch.touched.push(ns_state);
                }
                scratch.dist[ns_state] = nd;
                scratch.bends[ns_state] = nb;
                scratch.parent[ns_state] = st;
                let h = (end.0 - grid.xs[nix]).abs() + (end.1 - grid.ys[niy]).abs();
                heap.push(HeapItem {
                    cost: nd,
                    priority: nd + h,
                    bends: nb,
                    state: ns_state,
                });
            }
        }
    }
    if best_state == usize::MAX {
        scratch.reset();
        return None;
    }
    let mut states_path = Vec::new();
    let mut cur = best_state;
    loop {
        states_path.push(cur);
        let parent = scratch.parent[cur];
        if parent == usize::MAX {
            break;
        }
        cur = parent;
    }
    states_path.reverse();
    let mut pts = Vec::with_capacity(states_path.len());
    for st in states_path {
        let id = st / 2;
        let ix = id / grid.ny;
        let iy = id % grid.ny;
        pts.push((grid.xs[ix], grid.ys[iy]));
    }
    scratch.reset();
    Some(pts)
}

fn axis_of_normal(n: Pt) -> u8 {
    if n.0.abs() > n.1.abs() { 0 } else { 1 }
}

fn fallback_segment_route(
    start: Pt,
    off_s: Pt,
    end: Pt,
    off_t: Pt,
    start_axis: Option<u8>,
    end_axis: Option<u8>,
) -> Vec<Pt> {
    let mut pts = Vec::new();
    pts.push(start);
    if !point_nearly_equal(start, off_s) {
        pts.push(off_s);
    }
    if !point_nearly_equal(off_s, off_t) {
        if (off_s.0 - off_t.0).abs() < EPS || (off_s.1 - off_t.1).abs() < EPS {
            pts.push(off_t);
        } else {
            let prefer_vertical = start_axis == Some(1);
            let elbow = if prefer_vertical {
                (off_s.0, off_t.1)
            } else {
                (off_t.0, off_s.1)
            };
            pts.push(elbow);
            pts.push(off_t);
        }
    }
    let _ = end_axis;
    if !point_nearly_equal(end, off_t) {
        pts.push(end);
    }
    simplify_polyline(pts)
}

fn route_segment(
    start: Pt,
    start_normal: Option<Pt>,
    end: Pt,
    end_normal: Option<Pt>,
    node_obstacles: &[Rect],
    soft_cluster_obstacles: &[Rect],
    bounds: Option<Rect>,
    costs: &RouteCosts,
    routed_segments: &[(Pt, Pt)],
) -> (Vec<Pt>, bool, bool) {
    let off_s = match start_normal {
        Some(n) => (
            start.0 + n.0 * MIN_PORT_CLEARANCE,
            start.1 + n.1 * MIN_PORT_CLEARANCE,
        ),
        None => start,
    };
    let off_t = match end_normal {
        Some(n) => (
            end.0 + n.0 * MIN_PORT_CLEARANCE,
            end.1 + n.1 * MIN_PORT_CLEARANCE,
        ),
        None => end,
    };
    let start_axis = start_normal.map(axis_of_normal);
    let end_axis = end_normal.map(axis_of_normal);
    let points = [off_s, off_t, start, end];
    let try_grid = |soft: &[Rect]| -> Option<Vec<Pt>> {
        let mut obstacles: Vec<Rect> = node_obstacles.to_vec();
        obstacles.extend_from_slice(soft);
        let grid = ClusterRouteGrid::build(&obstacles, bounds, &points, MIN_ROUTE_NODE_CLEARANCE);
        let grid_pts = cluster_grid_route(
            &grid,
            off_s,
            start_axis,
            off_t,
            end_axis,
            costs,
            routed_segments,
        )?;
        let mut pts = Vec::new();
        pts.push(start);
        pts.extend(grid_pts);
        if pts.last().is_none_or(|&p| !point_nearly_equal(p, end)) {
            pts.push(end);
        }
        Some(simplify_polyline(pts))
    };
    if let Some(route) = try_grid(soft_cluster_obstacles) {
        return (route, false, false);
    }
    if let Some(route) = try_grid(&[]) {
        return (route, true, false);
    }
    (
        fallback_segment_route(start, off_s, end, off_t, start_axis, end_axis),
        true,
        true,
    )
}

fn side_facing_center(box_: &Rect, target: Pt) -> Side {
    let dx = target.0 - box_.cx();
    let dy = target.1 - box_.cy();
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 { Side::Right } else { Side::Left }
    } else if dy >= 0.0 {
        Side::Bottom
    } else {
        Side::Top
    }
}

fn side_from_boundary_point(box_: &Rect, p: Pt) -> Side {
    if (p.0 - box_.x).abs() <= EPS {
        Side::Left
    } else if (p.0 - box_.right()).abs() <= EPS {
        Side::Right
    } else if (p.1 - box_.y).abs() <= EPS {
        Side::Top
    } else {
        Side::Bottom
    }
}

fn cluster_ancestor_chain(ci: usize, clusters: &[ClusterInfo]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut cur = Some(ci);
    while let Some(c) = cur {
        out.push(c);
        cur = clusters.get(c).and_then(|info| info.parent);
    }
    out
}

fn route_all_edges_clustered(
    boxes: &[Rect],
    edges: &[EdgeSpec],
    direction: Direction,
    clusters: &[ClusterInfo],
    cluster_boxes: &[Rect],
    hints: Option<&NestedHints>,
    shapes: &[ShapeSpec],
) -> Vec<Vec<Pt>> {
    if edges.is_empty() {
        return Vec::new();
    }
    let costs = routing_costs(boxes, edges);
    let mut ports = assign_edge_ports(boxes, edges, direction, shapes);
    let extensions = apply_table_anchors(boxes, edges, &mut ports, Some(cluster_boxes));
    let mut node_chains: Vec<Vec<usize>> = vec![Vec::new(); boxes.len()];
    for (ci, c) in clusters.iter().enumerate() {
        for &n in &c.all_nodes {
            if n < boxes.len() {
                node_chains[n].push(ci);
            }
        }
    }
    for chain in &mut node_chains {
        chain.sort_by(|&a, &b| {
            clusters[b]
                .path
                .len()
                .cmp(&clusters[a].path.len())
                .then_with(|| a.cmp(&b))
        });
    }
    let flavors: Vec<RouteFlavor> = if edges.len() < 2 {
        vec![RouteFlavor::ShortestToLongest]
    } else {
        vec![
            RouteFlavor::ShortestToLongest,
            RouteFlavor::LongestToShortest,
            RouteFlavor::Default,
        ]
    };
    let mut best: Option<(usize, usize, f64, Vec<Vec<Pt>>)> = None;
    for flavor in flavors {
        let order = flavor_order(boxes, edges, flavor);
        let mut routes: Vec<Vec<Pt>> = vec![Vec::new(); edges.len()];
        let mut routed_segments: Vec<(Pt, Pt)> = Vec::new();
        let mut blind = 0usize;
        let mut relaxed = 0usize;
        let mut total_cost = 0.0f64;
        for &ei in &order {
            let edge = &edges[ei];
            if edge.tail_cluster.is_some() || edge.head_cluster.is_some() {
                let tail_ci = edge.tail_cluster;
                let head_ci = edge.head_cluster;
                if tail_ci.is_some() && tail_ci == head_ci {
                    let ci = tail_ci.unwrap();
                    let route = simplify_polyline(self_loop_route_with(
                        &cluster_boxes[ci],
                        0,
                        LoopSide::Right,
                        TalaShapeKind::Rect,
                    ));
                    total_cost += route_length(&route);
                    for seg in route.windows(2) {
                        if !point_nearly_equal(seg[0], seg[1]) {
                            routed_segments.push((seg[0], seg[1]));
                        }
                    }
                    routes[ei] = route;
                    continue;
                }
                let src_chain = match tail_ci {
                    Some(ci) => cluster_ancestor_chain(ci, clusters),
                    None => node_chains.get(edge.u).cloned().unwrap_or_default(),
                };
                let dst_chain = match head_ci {
                    Some(ci) => cluster_ancestor_chain(ci, clusters),
                    None => node_chains.get(edge.v).cloned().unwrap_or_default(),
                };
                let lca = src_chain.iter().find(|c| dst_chain.contains(c)).copied();
                let src_center = if let Some(ci) = tail_ci {
                    cluster_boxes
                        .get(ci)
                        .map(|b| (b.cx(), b.cy()))
                        .unwrap_or((0.0, 0.0))
                } else {
                    boxes
                        .get(edge.u)
                        .map(|b| (b.cx(), b.cy()))
                        .unwrap_or((0.0, 0.0))
                };
                let dst_center = if let Some(ci) = head_ci {
                    cluster_boxes
                        .get(ci)
                        .map(|b| (b.cx(), b.cy()))
                        .unwrap_or((0.0, 0.0))
                } else {
                    boxes
                        .get(edge.v)
                        .map(|b| (b.cx(), b.cy()))
                        .unwrap_or((0.0, 0.0))
                };
                let anchor_point =
                    |ci: usize, node: usize, clusters_chain: &[usize]| -> Option<Pt> {
                        let host = hints?.host(ci)?;
                        let anchor = host.anchors.get(&node)?;
                        if !clusters_chain.contains(&ci) {
                            return None;
                        }
                        let bb = &cluster_boxes[ci];
                        Some((bb.x + anchor.fx * bb.w, bb.y + anchor.fy * bb.h))
                    };
                let dst_toward = if head_ci.is_some() {
                    dst_center
                } else {
                    dst_chain
                        .iter()
                        .find_map(|&ci| anchor_point(ci, edge.v, &dst_chain))
                        .unwrap_or(dst_center)
                };
                let src_toward = if tail_ci.is_some() {
                    src_center
                } else {
                    src_chain
                        .iter()
                        .find_map(|&ci| anchor_point(ci, edge.u, &src_chain))
                        .unwrap_or(src_center)
                };
                let (start, src_side, src_inward) = if let Some(ci) = tail_ci {
                    let bb = &cluster_boxes[ci];
                    let p = cluster_boundary_point(bb, dst_toward);
                    (p, side_from_boundary_point(bb, p), lca == Some(ci))
                } else if let Some(bb) = boxes.get(edge.u) {
                    if edge.tail_anchor.is_some() {
                        (ports[ei].src_port, ports[ei].src_side, false)
                    } else {
                        let side = side_facing_center(bb, dst_center);
                        let p = shapes
                            .get(edge.u)
                            .map(|s| shape_side_center_point(s, bb, side))
                            .unwrap_or_else(|| side.point(bb));
                        (p, side, false)
                    }
                } else {
                    ((0.0, 0.0), Side::Right, false)
                };
                let (end, dst_side, dst_inward) = if let Some(ci) = head_ci {
                    let bb = &cluster_boxes[ci];
                    let p = cluster_boundary_point(bb, src_toward);
                    (p, side_from_boundary_point(bb, p), lca == Some(ci))
                } else if let Some(bb) = boxes.get(edge.v) {
                    if edge.head_anchor.is_some() {
                        (ports[ei].dst_port, ports[ei].dst_side, false)
                    } else {
                        let side = side_facing_center(bb, src_center);
                        let p = shapes
                            .get(edge.v)
                            .map(|s| shape_side_center_point(s, bb, side))
                            .unwrap_or_else(|| side.point(bb));
                        (p, side, false)
                    }
                } else {
                    ((0.0, 0.0), Side::Left, false)
                };
                let exit_clusters: Vec<usize> = {
                    let base = match lca {
                        Some(l) => {
                            let pos = src_chain.iter().position(|&x| x == l).unwrap_or(0);
                            src_chain[..pos].to_vec()
                        }
                        None => src_chain.clone(),
                    };
                    base.into_iter().filter(|ci| Some(*ci) != tail_ci).collect()
                };
                let entry_clusters: Vec<usize> = {
                    let base = match lca {
                        Some(l) => {
                            let pos = dst_chain.iter().position(|&x| x == l).unwrap_or(0);
                            dst_chain[..pos].to_vec()
                        }
                        None => dst_chain.clone(),
                    };
                    base.into_iter()
                        .rev()
                        .filter(|ci| Some(*ci) != head_ci)
                        .collect()
                };
                let mut waypoints: Vec<Pt> = Vec::new();
                for &ci in &exit_clusters {
                    waypoints.push(cluster_boundary_point(&cluster_boxes[ci], dst_toward));
                }
                for &ci in &entry_clusters {
                    waypoints.push(cluster_boundary_point(&cluster_boxes[ci], src_toward));
                }
                let mut hard: Vec<Rect> = boxes.to_vec();
                for (ci, b) in cluster_boxes.iter().enumerate() {
                    let in_chain = src_chain.contains(&ci) || dst_chain.contains(&ci);
                    let container_endpoint_box =
                        (Some(ci) == tail_ci || Some(ci) == head_ci) && lca != Some(ci);
                    if !in_chain || container_endpoint_box {
                        hard.push(*b);
                    }
                }
                let mut anchors: Vec<(Pt, Option<Pt>)> = Vec::new();
                anchors.push((
                    start,
                    if src_inward {
                        None
                    } else {
                        Some(src_side.normal())
                    },
                ));
                for &w in &waypoints {
                    anchors.push((w, None));
                }
                anchors.push((
                    end,
                    if dst_inward {
                        None
                    } else {
                        Some(dst_side.normal())
                    },
                ));
                let n_segments = anchors.len() - 1;
                let contains_inclusive = |r: &Rect, p: Pt| -> bool {
                    p.0 >= r.x - 1e-4
                        && p.0 <= r.right() + 1e-4
                        && p.1 >= r.y - 1e-4
                        && p.1 <= r.bottom() + 1e-4
                };
                let mut seg_bounds: Vec<Option<Rect>> = Vec::with_capacity(n_segments);
                for k in 0..n_segments {
                    let pa = anchors[k].0;
                    let pb = anchors[k + 1].0;
                    let mut best: Option<(f64, Rect)> = None;
                    for cb in cluster_boxes.iter() {
                        if contains_inclusive(cb, pa) && contains_inclusive(cb, pb) {
                            let area = cb.w * cb.h;
                            if best
                                .as_ref()
                                .is_none_or(|(best_area, _)| area < *best_area - 1e-9)
                            {
                                best = Some((area, *cb));
                            }
                        }
                    }
                    seg_bounds.push(best.map(|(_, r)| r));
                }
                let mut full: Vec<Pt> = Vec::new();
                let mut edge_relaxed = false;
                let mut edge_blind = false;
                for k in 0..n_segments {
                    let (a, an) = anchors[k];
                    let (b, bn) = anchors[k + 1];
                    let (seg, rel, blind_seg) = route_segment(
                        a,
                        an,
                        b,
                        bn,
                        &hard,
                        &[],
                        seg_bounds[k],
                        &costs,
                        &routed_segments,
                    );
                    edge_relaxed |= rel;
                    edge_blind |= blind_seg;
                    for pt_ in seg {
                        if full
                            .last()
                            .is_none_or(|&last| !point_nearly_equal(last, pt_))
                        {
                            full.push(pt_);
                        }
                    }
                }
                let route = simplify_polyline(full);
                if edge_relaxed {
                    relaxed += 1;
                }
                if edge_blind {
                    blind += 1;
                }
                total_cost += route_length(&route) + route_bends(&route) as f64 * costs.turn;
                for seg in route.windows(2) {
                    if !point_nearly_equal(seg[0], seg[1]) {
                        routed_segments.push((seg[0], seg[1]));
                    }
                }
                routes[ei] = route;
                continue;
            }
            if edge.u == edge.v {
                let route =
                    simplify_polyline(self_loop_route_avoiding(boxes, edges, ei, edge.u, shapes));
                total_cost += route_length(&route);
                for seg in route.windows(2) {
                    if !point_nearly_equal(seg[0], seg[1]) {
                        routed_segments.push((seg[0], seg[1]));
                    }
                }
                routes[ei] = route;
                continue;
            }
            let p = ports[ei];
            let ps = p.src_port;
            let pt = p.dst_port;
            let ns = p.src_side.normal();
            let nt = p.dst_side.normal();
            let cs = &node_chains[edge.u];
            let ct = &node_chains[edge.v];
            let lca = cs.iter().find(|c| ct.contains(c)).copied();
            let src_below: Vec<usize> = match lca {
                Some(l) => {
                    let pos = cs.iter().position(|&x| x == l).unwrap_or(0);
                    cs[..pos].to_vec()
                }
                None => cs.clone(),
            };
            let dst_below: Vec<usize> = match lca {
                Some(l) => {
                    let pos = ct.iter().position(|&x| x == l).unwrap_or(0);
                    ct[..pos].to_vec()
                }
                None => ct.clone(),
            };
            let src_center = (boxes[edge.u].cx(), boxes[edge.u].cy());
            let dst_center = (boxes[edge.v].cx(), boxes[edge.v].cy());
            let anchor_point = |ci: usize, node: usize, clusters_chain: &[usize]| -> Option<Pt> {
                let host = hints?.host(ci)?;
                let anchor = host.anchors.get(&node)?;
                if !clusters_chain.contains(&ci) {
                    return None;
                }
                let bb = &cluster_boxes[ci];
                Some((bb.x + anchor.fx * bb.w, bb.y + anchor.fy * bb.h))
            };
            let dst_toward = ct
                .iter()
                .find_map(|&ci| anchor_point(ci, edge.v, ct))
                .unwrap_or(dst_center);
            let src_toward = cs
                .iter()
                .find_map(|&ci| anchor_point(ci, edge.u, cs))
                .unwrap_or(src_center);
            let mut waypoints: Vec<Pt> = Vec::new();
            let exit_clusters: Vec<usize> = src_below.clone();
            let entry_clusters: Vec<usize> = dst_below.iter().rev().copied().collect();
            for &ci in &exit_clusters {
                waypoints.push(cluster_boundary_point(&cluster_boxes[ci], dst_toward));
            }
            for &ci in &entry_clusters {
                waypoints.push(cluster_boundary_point(&cluster_boxes[ci], src_toward));
            }
            let soft_clusters: Vec<Rect> = (0..clusters.len())
                .filter(|&ci| !cs.contains(&ci) && !ct.contains(&ci))
                .map(|ci| cluster_boxes[ci])
                .collect();
            let mut hard_obstacles: Vec<Rect> = boxes.to_vec();
            hard_obstacles.extend_from_slice(&soft_clusters);
            let mut anchors: Vec<(Pt, Option<Pt>)> = Vec::new();
            anchors.push((ps, Some(ns)));
            for &w in &waypoints {
                anchors.push((w, None));
            }
            anchors.push((pt, Some(nt)));
            let n_segments = anchors.len() - 1;
            let mut seg_bounds: Vec<Option<Rect>> = Vec::with_capacity(n_segments);
            if let Some(l) = lca {
                for _ in 0..n_segments {
                    seg_bounds.push(Some(cluster_boxes[l]));
                }
            } else {
                let first_entry_anchor = 1 + exit_clusters.len();
                for seg in 0..n_segments {
                    let start_is_ps = seg == 0;
                    let end_is_pt = seg + 1 == n_segments;
                    let b = if start_is_ps && !exit_clusters.is_empty() {
                        Some(cluster_boxes[exit_clusters[0]])
                    } else if start_is_ps {
                        None
                    } else if end_is_pt && !ct.is_empty() {
                        Some(cluster_boxes[ct[0]])
                    } else if end_is_pt {
                        None
                    } else if seg < exit_clusters.len() {
                        Some(cluster_boxes[exit_clusters[seg]])
                    } else if seg >= first_entry_anchor {
                        let j = seg - first_entry_anchor;
                        entry_clusters.get(j).map(|&ci| cluster_boxes[ci])
                    } else {
                        None
                    };
                    seg_bounds.push(b);
                }
            }
            let mut full: Vec<Pt> = Vec::new();
            let mut edge_relaxed = false;
            let mut edge_blind = false;
            for k in 0..n_segments {
                let (a, an) = anchors[k];
                let (b, bn) = anchors[k + 1];
                let (seg, rel, blind_seg) = route_segment(
                    a,
                    an,
                    b,
                    bn,
                    &hard_obstacles,
                    &[],
                    seg_bounds[k],
                    &costs,
                    &routed_segments,
                );
                edge_relaxed |= rel;
                edge_blind |= blind_seg;
                for pt_ in seg {
                    if full
                        .last()
                        .is_none_or(|&last| !point_nearly_equal(last, pt_))
                    {
                        full.push(pt_);
                    }
                }
            }
            let route = simplify_polyline(full);
            if edge_relaxed {
                relaxed += 1;
            }
            if edge_blind {
                blind += 1;
            }
            total_cost += route_length(&route) + route_bends(&route) as f64 * costs.turn;
            for seg in route.windows(2) {
                if !point_nearly_equal(seg[0], seg[1]) {
                    routed_segments.push((seg[0], seg[1]));
                }
            }
            routes[ei] = route;
        }
        let better = match &best {
            None => true,
            Some((best_blind, best_relaxed, best_cost, _)) => {
                blind < *best_blind
                    || (blind == *best_blind && relaxed < *best_relaxed)
                    || (blind == *best_blind
                        && relaxed == *best_relaxed
                        && total_cost < *best_cost - 1e-6)
            }
        };
        if better {
            best = Some((blind, relaxed, total_cost, routes));
        }
    }
    let mut routes = best.map(|(_, _, _, routes)| routes).unwrap_or_default();
    apply_port_extensions(&mut routes, edges, &extensions);
    routes
}

fn score_candidate_with_clusters(
    boxes: &[Rect],
    routes: &[Vec<Pt>],
    labels: &[EdgeLabelRects],
    edges: &[EdgeSpec],
    extra_boxes: &[Rect],
) -> Score {
    let base = score_candidate(boxes, routes, labels, edges);
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include = |p: Pt| {
        min_x = min_x.min(p.0);
        max_x = max_x.max(p.0);
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    };
    for r in boxes.iter().chain(extra_boxes.iter()) {
        include((r.x, r.y));
        include((r.right(), r.bottom()));
    }
    for route in routes {
        for &p in route {
            include(p);
        }
    }
    for labels in labels {
        for label in labels.iter().flatten() {
            include((label.x, label.y));
            include((label.right(), label.bottom()));
        }
    }
    let (w, h) = if min_x.is_finite() {
        ((max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
    } else {
        (0.0, 0.0)
    };
    let area = w * h;
    let skew = if w == h || w.max(h) == 0.0 {
        0.0
    } else {
        1.0 - w.min(h) / w.max(h)
    };
    Score {
        hard: base.hard,
        penalty: base.penalty,
        area,
        skew,
    }
}

fn rect_to_gv_box(r: Rect, shift_x: f64, shift_y: f64) -> ((f64, f64), (f64, f64)) {
    (
        (r.x - shift_x, shift_y - r.bottom()),
        (r.right() - shift_x, shift_y - r.y),
    )
}

fn tala_solve_clustered(
    g: &Graph,
    pos_by_id: &mut [Vec<f64>],
    seeds: &[i64],
    direction: Direction,
    node_specs: &[NodeSpec],
    edges: &[EdgeSpec],
    clusters: &[ClusterInfo],
    nlist: &[usize],
    shapes: &[ShapeSpec],
    options: TalaOptions,
    hints: Option<&NestedHints>,
    export: &mut Option<ExportPrev>,
    ctx: &mut crate::layout::LayoutCtx,
) -> Result<(), LayoutFailure> {
    struct ClusteredResult {
        node_boxes: Vec<Rect>,
        cluster_boxes: Vec<Rect>,
        routes: Vec<Vec<Pt>>,
        labels: Vec<EdgeLabelRects>,
        score: Score,
    }
    let mut best: Option<ClusteredResult> = None;
    let mut reused_previous = false;
    if options.continuity && continuity_eligible(g, direction, seeds) {
        let geo = collect_continuity(g, nlist, node_specs, edges);
        if geo.prev_present.iter().any(|&p| p) {
            let node_boxes = resolve_continuity_boxes(&geo, node_specs, edges, direction);
            let cluster_boxes = continuity_cluster_boxes(g, clusters, &node_boxes, hints);
            let routes = continuity_routes(
                &node_boxes,
                edges,
                direction,
                clusters,
                &cluster_boxes,
                hints,
                &geo,
                shapes,
            );
            let labels = place_labels(&node_boxes, &routes, edges);
            let score =
                score_candidate_with_clusters(&node_boxes, &routes, &labels, edges, &cluster_boxes);
            best = Some(ClusteredResult {
                node_boxes,
                cluster_boxes,
                routes,
                labels,
                score,
            });
            reused_previous = true;
        }
    }
    if best.is_none() {
        let run_seed = |seed: i64| -> Result<ClusteredResult, LayoutFailure> {
            let layout = layout_root_clustered(
                g, clusters, node_specs, edges, shapes, seed, direction, hints,
            )?;
            let routes = route_all_edges_clustered(
                &layout.node_boxes,
                edges,
                direction,
                clusters,
                &layout.cluster_boxes,
                hints,
                shapes,
            );
            let labels = place_labels(&layout.node_boxes, &routes, edges);
            let score = score_candidate_with_clusters(
                &layout.node_boxes,
                &routes,
                &labels,
                edges,
                &layout.cluster_boxes,
            );
            Ok(ClusteredResult {
                node_boxes: layout.node_boxes,
                cluster_boxes: layout.cluster_boxes,
                routes,
                labels,
                score,
            })
        };
        let candidates: Vec<Result<ClusteredResult, LayoutFailure>> = if seeds.len() > 1 {
            crate::common::datapar::par_map_exact(seeds, |_, &seed| run_seed(seed))
        } else {
            seeds.iter().map(|&seed| run_seed(seed)).collect()
        };
        for candidate in candidates {
            let candidate = candidate?;
            let replace = match &best {
                None => true,
                Some(current) => {
                    compare_scores(&candidate.score, &current.score) != Ordering::Greater
                }
            };
            if replace {
                best = Some(candidate);
            }
        }
    }
    let mut best = best.expect("parse_seeds returns a non-empty seed list");
    if options.paint
        && paint_visibility_postprocess(
            g,
            nlist,
            &best.node_boxes,
            &mut best.routes,
            edges,
            Some(clusters),
            Some(&best.cluster_boxes),
        )
    {
        best.labels = place_labels(&best.node_boxes, &best.routes, edges);
        best.score = score_candidate_with_clusters(
            &best.node_boxes,
            &best.routes,
            &best.labels,
            edges,
            &best.cluster_boxes,
        );
    }
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include = |p: Pt| {
        min_x = min_x.min(p.0);
        max_x = max_x.max(p.0);
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    };
    for r in best.node_boxes.iter().chain(best.cluster_boxes.iter()) {
        include((r.x, r.y));
        include((r.right(), r.bottom()));
    }
    for route in &best.routes {
        for &p in route {
            include(p);
        }
    }
    for labels in &best.labels {
        for label in labels.iter().flatten() {
            include((label.x, label.y));
            include((label.right(), label.bottom()));
        }
    }
    let (shift_x, shift_y) = if reused_previous {
        (0.0, 0.0)
    } else {
        ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0)
    };
    let to_gv = |p: Pt| -> Pt { (p.0 - shift_x, shift_y - p.1) };
    for (i, b) in best.node_boxes.iter().enumerate() {
        let center = to_gv((b.cx(), b.cy()));
        pos_by_id[i][0] = center.0 / POINTS_PER_INCH;
        pos_by_id[i][1] = center.1 / POINTS_PER_INCH;
    }
    let n_edges_all = g.edges.len();
    let mut splines: Vec<Option<Spline>> = (0..n_edges_all).map(|_| None).collect();
    let mut edge_label_pos: Vec<Option<Pt>> = (0..n_edges_all).map(|_| None).collect();
    let mut edge_label_set: Vec<bool> = vec![false; n_edges_all];
    let mut edge_xlabel_pos: Vec<Option<Pt>> = (0..n_edges_all).map(|_| None).collect();
    let mut edge_xlabel_set: Vec<bool> = vec![false; n_edges_all];
    let mut head_label_pos: Vec<Option<Pt>> = (0..n_edges_all).map(|_| None).collect();
    let mut head_label_set: Vec<bool> = vec![false; n_edges_all];
    let mut tail_label_pos: Vec<Option<Pt>> = (0..n_edges_all).map(|_| None).collect();
    let mut tail_label_set: Vec<bool> = vec![false; n_edges_all];
    let mut edge_label_anchor: Vec<Option<crate::cgraph::model::LabelAnchor>> =
        (0..n_edges_all).map(|_| None).collect();
    let mut edge_xlabel_anchor: Vec<Option<crate::cgraph::model::LabelAnchor>> =
        (0..n_edges_all).map(|_| None).collect();
    let mut head_label_anchor: Vec<Option<crate::cgraph::model::LabelAnchor>> =
        (0..n_edges_all).map(|_| None).collect();
    let mut tail_label_anchor: Vec<Option<crate::cgraph::model::LabelAnchor>> =
        (0..n_edges_all).map(|_| None).collect();
    for (li, edge) in edges.iter().enumerate() {
        let route = &best.routes[li];
        if route.len() >= 2 {
            let pts: Vec<Pt> = route.iter().map(|&p| to_gv(p)).collect();
            let mut lo = (f64::MAX, f64::MAX);
            let mut hi = (f64::MIN, f64::MIN);
            for &p in &pts {
                lo = (lo.0.min(p.0), lo.1.min(p.1));
                hi = (hi.0.max(p.0), hi.1.max(p.1));
            }
            let mut cubic: Vec<Pt> = vec![pts[0]];
            for seg in pts.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                cubic.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
                cubic.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
                cubic.push(b);
            }
            splines[edge.global] = Some(Spline {
                list: vec![Bezier {
                    list: cubic,
                    sflag: 0,
                    eflag: 0,
                    sp: (0.0, 0.0),
                    ep: (0.0, 0.0),
                }],
                bb: (lo, hi),
            });
        }
        for kind in LABEL_KINDS {
            let Some(label) = best.labels[li][kind.index()] else {
                continue;
            };
            let center = to_gv((label.cx(), label.cy()));
            let gi = edge.global;
            let percent = match kind {
                LabelKind::Head => Some(1.0),
                LabelKind::Tail => Some(0.0),
                LabelKind::Main | LabelKind::XLabel => edge
                    .label_percent
                    .or_else(|| route_nearest_fraction(route, (label.cx(), label.cy()))),
            };
            let fixed = if kind == LabelKind::Main {
                edge.label_fixed.map(to_gv).or(Some(center))
            } else {
                Some(center)
            };
            let anchor = crate::cgraph::model::LabelAnchor { percent, fixed };
            match kind {
                LabelKind::Main => {
                    edge_label_pos[gi] = Some(center);
                    edge_label_set[gi] = true;
                    edge_label_anchor[gi] = Some(anchor);
                }
                LabelKind::XLabel => {
                    edge_xlabel_pos[gi] = Some(center);
                    edge_xlabel_set[gi] = true;
                    edge_xlabel_anchor[gi] = Some(anchor);
                }
                LabelKind::Head => {
                    head_label_pos[gi] = Some(center);
                    head_label_set[gi] = true;
                    head_label_anchor[gi] = Some(anchor);
                }
                LabelKind::Tail => {
                    tail_label_pos[gi] = Some(center);
                    tail_label_set[gi] = true;
                    tail_label_anchor[gi] = Some(anchor);
                }
            }
        }
    }
    let mut supplied_clusters: Vec<SuppliedCluster> = Vec::with_capacity(clusters.len());
    for (ci, c) in clusters.iter().enumerate() {
        let cb = best.cluster_boxes[ci];
        let bb = rect_to_gv_box(cb, shift_x, shift_y);
        let (label_pos, label_dimen) = match c.label_dimen {
            Some(d) => {
                let rel_y = cluster_label_rel_y(Some(d));
                let p = to_gv((cb.x + cb.w / 2.0, cb.y + rel_y));
                (Some(p), Some(d))
            }
            None => (None, None),
        };
        supplied_clusters.push(SuppliedCluster {
            path: c.path.clone(),
            bb,
            label_pos,
            label_dimen,
        });
    }
    let cluster_label_channels: Vec<Option<crate::cgraph::model::RenderChannel>> = clusters
        .iter()
        .map(|c| label_channel_for_graph(g, &c.path))
        .collect();
    let (attr_node_channels, attr_edge_channels) = crate::layout::attr_visual_channels(g);
    ctx.supply_routes(SuppliedRoutes {
        splines,
        edge_label_pos,
        edge_label_set,
        edge_xlabel_pos: Some(edge_xlabel_pos),
        edge_xlabel_set: Some(edge_xlabel_set),
        head_label_pos: Some(head_label_pos),
        head_label_set: Some(head_label_set),
        tail_label_pos: Some(tail_label_pos),
        tail_label_set: Some(tail_label_set),
        edge_label_anchors: Some(edge_label_anchor),
        edge_xlabel_anchors: Some(edge_xlabel_anchor),
        head_label_anchors: Some(head_label_anchor),
        tail_label_anchors: Some(tail_label_anchor),
        node_channels: Some(attr_node_channels),
        edge_channels: Some(attr_edge_channels),
        root_label_channel: label_channel_for_graph(g, &[]),
        cluster_label_channels: Some(cluster_label_channels),
        clusters: Some(supplied_clusters),
        ..crate::layout::SuppliedRoutes::default()
    });
    let export_pt = |p: Pt| -> Pt {
        if reused_previous {
            (p.0, -p.1)
        } else {
            (p.0 - min_x, max_y - p.1)
        }
    };
    let mut exp_nodes = Vec::with_capacity(best.node_boxes.len());
    for (i, b) in best.node_boxes.iter().enumerate() {
        if let Some(&gid) = nlist.get(i) {
            exp_nodes.push((gid, export_pt((b.cx(), b.cy()))));
        }
    }
    let exp_node_boxes = export_node_boxes(export_pt, &best.node_boxes, nlist);
    let exp_edges = edges
        .iter()
        .enumerate()
        .filter_map(|(li, edge)| {
            let route = best.routes.get(li)?;
            (route.len() >= 2).then(|| {
                (
                    edge.global,
                    route.iter().map(|&p| export_pt(p)).collect::<Vec<Pt>>(),
                )
            })
        })
        .collect();
    let exp_edge_labels = export_edge_labels(export_pt, &best.labels, edges);
    let mut exp_clusters = Vec::with_capacity(clusters.len());
    for (ci, c) in clusters.iter().enumerate() {
        let cb = best.cluster_boxes[ci];
        let lo = export_pt((cb.x, cb.bottom()));
        let hi = export_pt((cb.right(), cb.y));
        exp_clusters.push((
            c.path.clone(),
            (
                (lo.0.min(hi.0), lo.1.min(hi.1)),
                (lo.0.max(hi.0), lo.1.max(hi.1)),
            ),
        ));
    }
    let exp_cluster_labels = export_cluster_labels(export_pt, clusters, &best.cluster_boxes);
    *export = Some(ExportPrev {
        nodes: exp_nodes,
        node_boxes: exp_node_boxes,
        edges: exp_edges,
        edge_labels: exp_edge_labels,
        clusters: exp_clusters,
        cluster_labels: exp_cluster_labels,
        direction,
        seeds: seeds
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join(","),
    });
    Ok(())
}

#[cfg(test)]
mod optimizer_tests {
    use super::*;

    #[test]
    fn compaction_preserves_sibling_order_rank_order_and_ranks() {
        let specs = vec![NodeSpec { w: 54.0, h: 36.0 }; 4];
        let edges: Vec<EdgeSpec> = Vec::new();
        let ranks = vec![0usize, 0, 1, 1];
        let boxes = vec![
            Rect {
                x: 0.0,
                y: 0.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 300.0,
                y: 0.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 0.0,
                y: 400.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 300.0,
                y: 400.0,
                w: 54.0,
                h: 36.0,
            },
        ];
        let mut rng = Lcg48::new(7);
        let mut run = OptimizerRun::new(&boxes, &specs, &edges, Direction::Down, &ranks);
        assert!(run.compact(false, 1.0, true, false, &mut rng));
        let after_cross = run.boxes.clone();
        for (left, right) in [(0, 1), (2, 3)] {
            assert!(after_cross[left].cx() < after_cross[right].cx());
            assert!(after_cross[left].right() + NODE_GAP <= after_cross[right].x + EPS);
            assert!((after_cross[left].cy() - after_cross[right].cy()).abs() < EPS);
        }
        assert!(run.compact(true, 1.0, true, false, &mut rng));
        let after_flow = run.boxes.clone();
        assert_eq!(after_flow[0].cy(), after_flow[1].cy());
        assert_eq!(after_flow[2].cy(), after_flow[3].cy());
        assert!(after_flow[0].cy() < after_flow[2].cy());
        assert!(after_flow[0].bottom() + CONNECTED_NODE_GAP <= after_flow[2].y + EPS);
        assert!(after_flow[0].cx() < after_flow[1].cx());
        assert!(after_flow[2].cx() < after_flow[3].cx());
    }

    #[test]
    fn optimizer_result_never_worsens_placement_objective_or_overlaps() {
        let specs = vec![NodeSpec { w: 54.0, h: 36.0 }; 5];
        let ranks = vec![0usize, 1, 1, 2, 3];
        let edges: Vec<EdgeSpec> = [(0, 1), (0, 2), (1, 3), (3, 4)]
            .into_iter()
            .enumerate()
            .map(|(i, (u, v))| EdgeSpec::plain(i, u, v, [None; 4]))
            .collect();
        let boxes = vec![
            Rect {
                x: 37.0,
                y: 0.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 0.0,
                y: 96.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 74.0,
                y: 96.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 37.0,
                y: 192.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 37.0,
                y: 288.0,
                w: 54.0,
                h: 36.0,
            },
        ];
        let opt = PlacementOptimizer::new(&specs, &edges, Direction::Down, &ranks, &boxes);
        let before = opt.global_cost(&boxes);
        let result = optimize_placement(&boxes, &specs, &edges, Direction::Down, &ranks, 1);
        let after = opt.global_cost(&result);
        assert!(after <= before + EPS, "objective {after} > {before}");
        assert!(opt.all_valid(&result));
    }

    #[test]
    fn swap_transpose_phase_never_worsens_score_or_spacing() {
        let ranks = vec![0usize, 1, 1, 2];
        let edges: Vec<EdgeSpec> = [(0, 1), (0, 2), (1, 3), (2, 3)]
            .into_iter()
            .enumerate()
            .map(|(i, (u, v))| EdgeSpec::plain(i, u, v, [None; 4]))
            .collect();
        let boxes = vec![
            Rect {
                x: 60.0,
                y: 0.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 0.0,
                y: 96.0,
                w: 90.0,
                h: 36.0,
            },
            Rect {
                x: 160.0,
                y: 96.0,
                w: 54.0,
                h: 36.0,
            },
            Rect {
                x: 40.0,
                y: 192.0,
                w: 54.0,
                h: 36.0,
            },
        ];
        let shapes = vec![ShapeSpec::rect(); boxes.len()];
        let before = finish_candidate(boxes.clone(), &edges, Direction::Down, &shapes);
        let after = apply_swap_transpose(before.clone(), &edges, Direction::Down, &ranks, &shapes);
        assert_ne!(
            compare_scores(&after.score, &before.score),
            Ordering::Greater,
            "swap/transpose pass worsened candidate score"
        );
        assert!(boxes_valid_spacing(&after.boxes, &ranks, true));
        for i in 0..after.boxes.len() {
            for j in i + 1..after.boxes.len() {
                assert!(!after.boxes[i].overlaps(&after.boxes[j]));
            }
        }
        let again = apply_swap_transpose(before, &edges, Direction::Down, &ranks, &shapes);
        assert_eq!(
            after.boxes.iter().map(|b| (b.x, b.y)).collect::<Vec<_>>(),
            again.boxes.iter().map(|b| (b.x, b.y)).collect::<Vec<_>>()
        );
    }
}

#[cfg(test)]
mod cluster_tests {
    use super::*;

    fn parse_clusters(source: &str) -> (Graph, Vec<ClusterInfo>) {
        let g = crate::cgraph::parser::parse_dot(source).expect("parse");
        let nlist: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
        let n_all = g.iter_nodes().count();
        let mut local_of = vec![usize::MAX; n_all];
        for (i, &id) in nlist.iter().enumerate() {
            local_of[id] = i;
        }
        let clusters = discover_clusters(&g, &nlist, &local_of).expect("discover clusters");
        (g, clusters)
    }

    #[test]
    fn discovery_paths_membership_and_labels() {
        let (g, clusters) = parse_clusters(
            "digraph { subgraph cluster_outer { a; \
             subgraph cluster_inner { label=\"inner\"; b; c } } d }",
        );
        assert_eq!(clusters.len(), 2);
        assert_eq!(clusters[0].path, vec![0]);
        assert_eq!(clusters[1].path, vec![0, 0]);
        assert_eq!(clusters[0].parent, None);
        assert_eq!(clusters[1].parent, Some(0));
        assert_eq!(clusters[0].children, vec![1]);
        let nlist: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
        let name_of = |li: usize| g.node_name(nlist[li]);
        let direct = |c: &ClusterInfo| -> Vec<&str> {
            c.direct_nodes.iter().map(|&li| name_of(li)).collect()
        };
        let all =
            |c: &ClusterInfo| -> Vec<&str> { c.all_nodes.iter().map(|&li| name_of(li)).collect() };
        assert_eq!(direct(&clusters[0]), vec!["a"]);
        assert_eq!(direct(&clusters[1]), vec!["b", "c"]);
        assert_eq!(all(&clusters[0]), vec!["a", "b", "c"]);
        assert!(clusters[0].label_text.is_none());
        assert_eq!(clusters[1].label_text.as_deref(), Some("inner"));
        assert!(clusters[1].label_dimen.is_some());
        assert_eq!(root_direct_nodes(nlist.len(), &clusters), vec![3]);
    }

    #[test]
    fn discovery_rejects_empty_cluster_without_label() {
        let g = crate::cgraph::parser::parse_dot("digraph { subgraph cluster_empty { } a }")
            .expect("parse");
        let nlist: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
        let n_all = g.iter_nodes().count();
        let mut local_of = vec![usize::MAX; n_all];
        for (i, &id) in nlist.iter().enumerate() {
            local_of[id] = i;
        }
        assert!(
            discover_clusters(&g, &nlist, &local_of).is_err(),
            "empty unlabelled cluster must fail validation"
        );
    }

    #[test]
    fn cluster_bbox_union_padding_and_nesting() {
        let (g, clusters) = parse_clusters(
            "digraph { subgraph cluster_outer { label=\"outer\"; a -> b; \
             subgraph cluster_inner { label=\"inner\"; c -> d } } }",
        );
        let n_nodes = g.iter_nodes().count();
        let specs = vec![NodeSpec { w: 54.0, h: 36.0 }; n_nodes];
        let mut edges = Vec::new();
        for (ei, e) in g.edges.iter().enumerate() {
            if e.tail != e.head {
                edges.push(EdgeSpec::plain(ei, e.tail, e.head, [None; 4]));
            }
        }
        let inner = layout_cluster_recursive(1, &g, &clusters, &specs, &edges, 1, Direction::Down)
            .expect("inner layout");
        let outer = layout_cluster_recursive(0, &g, &clusters, &specs, &edges, 1, Direction::Down)
            .expect("outer layout");
        // Inner bbox encloses its member boxes with ContainerPadding on all sides.
        for r in inner.node_boxes.values() {
            assert!(r.x >= inner.bbox.x + CONTAINER_PADDING - 1e-6);
            assert!(r.right() <= inner.bbox.right() - CONTAINER_PADDING + 1e-6);
            assert!(r.y >= inner.bbox.y + CONTAINER_PADDING - 1e-6);
            assert!(r.bottom() <= inner.bbox.bottom() - CONTAINER_PADDING + 1e-6);
        }
        // Outer bbox treats the inner cluster as one box plus ContainerPadding.
        let ib = outer.cluster_boxes[&1];
        assert!(ib.x >= outer.bbox.x + CONTAINER_PADDING - 1e-6);
        assert!(ib.right() <= outer.bbox.right() - CONTAINER_PADDING + 1e-6);
        assert!(ib.y >= outer.bbox.y + CONTAINER_PADDING - 1e-6);
        assert!(ib.bottom() <= outer.bbox.bottom() - CONTAINER_PADDING + 1e-6);
        // The outer label reserves extra top padding beyond ContainerPadding.
        let lh = clusters[0].label_dimen.expect("outer label dims").1;
        assert!(
            outer.bbox.h >= ib.h + 2.0 * CONTAINER_PADDING + lh + CLUSTER_LABEL_PADDING - 1e-6,
            "outer height {} should include child {} plus padding and label {lh}",
            outer.bbox.h,
            ib.h
        );
        let rel = cluster_label_rel_y(clusters[0].label_dimen);
        assert!((rel - (CONTAINER_PADDING + lh + CLUSTER_LABEL_PADDING) / 2.0).abs() < 1e-9);
    }
}

#[cfg(test)]
mod routing_tests {
    use super::*;

    fn box_(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn edge(u: usize, v: usize) -> EdgeSpec {
        EdgeSpec::plain(0, u, v, [None; 4])
    }

    #[test]
    fn routing_cost_formulas_match_tala() {
        let boxes = vec![box_(0.0, 0.0, 40.0, 20.0), box_(140.0, 0.0, 40.0, 30.0)];
        let edges = vec![edge(0, 1), edge(0, 1)];
        let costs = routing_costs(&boxes, &edges);
        let max_len = max_edge_length(&boxes, &edges);
        assert!((max_len - 100.0).abs() < 1e-9);
        assert!((costs.turn - 0.125 * 2.0 * 100.0).abs() < 1e-9);
        assert!((costs.crossing - (0.110592_f64 * 2.0 * 100.0).max(1.5 * costs.turn)).abs() < 1e-9);
        let expected_nc = (0.042875_f64 * 2.0 * 100.0).max(20.0 / 3.0);
        assert!((costs.non_center - expected_nc).abs() < 1e-9);
    }

    #[test]
    fn snap_ports_and_spacing_follow_policy() {
        assert_eq!(port_offsets(36.0, 1), vec![18.0]);
        assert_eq!(port_offsets(36.0, 3), vec![9.0, 18.0, 27.0]);
        let wide = port_offsets(236.0, 3);
        assert!((wide[0] - 59.0).abs() < 1e-9);
        assert!((wide[1] - 118.0).abs() < 1e-9);
        assert!((wide[2] - 177.0).abs() < 1e-9);
        let fan = port_offsets(200.0, 5);
        assert!(fan[0] >= MIN_PORT_CLEARANCE - 1e-9);
        assert!(fan[4] <= 200.0 - MIN_PORT_CLEARANCE + 1e-9);
        for pair in fan.windows(2) {
            assert!(pair[1] - pair[0] <= SIDE_EDGE_SPACING + 1e-9);
        }
    }

    #[test]
    fn ovg_grid_blocks_expanded_node_interiors() {
        let boxes = vec![box_(0.0, 0.0, 54.0, 36.0), box_(0.0, 100.0, 54.0, 36.0)];
        let edges = vec![edge(0, 1)];
        let shapes = vec![ShapeSpec::rect(); boxes.len()];
        let ports = assign_edge_ports(&boxes, &edges, Direction::Down, &shapes);
        let grid = OvgGrid::build(&boxes, &edges, &ports, &shapes, MIN_ROUTE_NODE_CLEARANCE);
        let ix_mid = coord_index(&grid.xs, 27.0).expect("mid x line");
        let iy_inside = coord_index(&grid.ys, 18.0).expect("node interior y line");
        let iy_between = coord_index(&grid.ys, 68.0).expect("corridor y line");
        assert!(!grid.open[ix_mid * grid.ny + iy_inside]);
        assert!(grid.open[ix_mid * grid.ny + iy_between]);
        let p = ports[0];
        let off_s = (
            p.src_port.0,
            p.src_port.1 + p.src_side.normal().1 * MIN_PORT_CLEARANCE,
        );
        let ix = coord_index(&grid.xs, off_s.0).expect("port x");
        let iy = coord_index(&grid.ys, off_s.1).expect("expanded boundary y");
        assert!(grid.open[ix * grid.ny + iy]);
    }

    #[test]
    fn postprocess_swaps_ports_and_balances_parallel_segments() {
        let boxes = vec![
            box_(0.0, 0.0, 54.0, 36.0),
            box_(100.0, -60.0, 54.0, 36.0),
            box_(100.0, 60.0, 54.0, 36.0),
        ];
        let edges = vec![edge(0, 1), edge(0, 2)];
        let mut routes = vec![
            vec![(54.0, 27.0), (74.0, 27.0), (74.0, -42.0), (100.0, -42.0)],
            vec![(54.0, 9.0), (74.0, 9.0), (74.0, 78.0), (100.0, 78.0)],
        ];
        let before: f64 = routes.iter().map(|r| route_length(r)).sum();
        swap_same_side_ports(&boxes, &edges, &mut routes);
        let after: f64 = routes.iter().map(|r| route_length(r)).sum();
        assert!(after < before - 1e-6, "port swap should shorten routes");
        assert!((routes[0][0].1 - 9.0).abs() < 1e-6);
        assert!((routes[1][0].1 - 27.0).abs() < 1e-6);

        let boxes = vec![box_(0.0, 0.0, 54.0, 36.0), box_(200.0, -60.0, 54.0, 36.0)];
        let edges = vec![edge(0, 1), edge(0, 1)];
        let mut routes = vec![
            vec![(54.0, 9.0), (74.0, 9.0), (74.0, -40.0), (200.0, -40.0)],
            vec![(54.0, 27.0), (74.0, 27.0), (74.0, -20.0), (200.0, -20.0)],
        ];
        balance_parallel_segments(&boxes, &edges, &mut routes);
        assert!((routes[0][1].0 - 74.0).abs() < 1e-6);
        assert!((routes[1][1].0 - 74.0).abs() > 1e-6);
        assert!((routes[0][2].0 - routes[1][2].0).abs() > 1e-6);
    }

    #[test]
    fn label_cost_helpers_weight_overlaps_with_padding() {
        let a = box_(0.0, 0.0, 10.0, 10.0);
        let b = box_(12.0, 0.0, 10.0, 10.0);
        let c = box_(25.0, 0.0, 10.0, 10.0);
        assert_eq!(label_pair_cost(a, a), LABEL_LABEL_OVERLAP_WEIGHT);
        assert_eq!(
            label_pair_cost(a, b),
            LABEL_LABEL_OVERLAP_WEIGHT * LABEL_LABEL_PADDED_FACTOR
        );
        assert_eq!(label_pair_cost(a, c), 0.0);

        let boxes = vec![box_(0.0, 0.0, 20.0, 20.0)];
        let edges = [edge(0, 1), edge(1, 0)];
        let routes = vec![
            vec![(0.0, 10.0), (20.0, 10.0)],
            vec![(10.0, -10.0), (10.0, 30.0)],
        ];
        let overlapping = box_(5.0, 5.0, 10.0, 10.0);
        let cost = label_intrinsic_cost(
            overlapping,
            0,
            LabelKind::Main,
            (10.0, 10.0),
            &boxes,
            &routes,
            &edges[0],
        );
        assert!(
            cost >= LABEL_NODE_OVERLAP_WEIGHT + LABEL_EDGE_CROSSING_WEIGHT - 1e-9,
            "overlap cost {cost} should include node and other-route weights"
        );
        let free = box_(40.0, 40.0, 10.0, 10.0);
        let free_cost = label_intrinsic_cost(
            free,
            0,
            LabelKind::Main,
            (45.0, 45.0),
            &boxes,
            &routes,
            &edges[0],
        );
        assert_eq!(free_cost, 0.0);

        // Head/tail labels skip their own endpoint node when scoring.
        let head_rect = box_(11.0, 11.0, 10.0, 10.0);
        let head_cost = label_intrinsic_cost(
            head_rect,
            0,
            LabelKind::Head,
            (11.0, 11.0),
            &boxes,
            &routes,
            &edges[0],
        );
        assert!(
            head_cost < LABEL_NODE_OVERLAP_WEIGHT + LABEL_EDGE_CROSSING_WEIGHT,
            "endpoint node should be excluded for head labels: {head_cost}"
        );
    }

    #[test]
    fn label_search_is_bounded_and_deterministic() {
        let boxes = vec![box_(0.0, 0.0, 54.0, 36.0), box_(0.0, 90.0, 54.0, 36.0)];
        let dims: EdgeLabelDims = [
            Some((34.0, 16.0)),
            Some((24.0, 12.0)),
            Some((12.0, 10.0)),
            Some((12.0, 10.0)),
        ];
        let mut edges = Vec::new();
        let mut routes = Vec::new();
        for i in 0..18 {
            edges.push(EdgeSpec::plain(i, 0, 1, dims));
            let x = 20.0 + (i as f64);
            routes.push(vec![(27.0, 36.0), (x, 45.0), (x, 80.0), (27.0, 90.0)]);
        }
        let (first, stats) = place_labels_with_stats(&boxes, &routes, &edges);
        let (second, _) = place_labels_with_stats(&boxes, &routes, &edges);
        assert_eq!(first, second, "label placement must be deterministic");
        assert!(stats.candidates > 0);
        assert!(stats.work <= stats.work_limit);
        assert!(stats.work_limit == LABEL_SEARCH_WORK_LIMIT);
        assert!(stats.trials >= 1);
        assert!(stats.refine_passes <= LABEL_REFINE_PASSES * stats.trials);
        for edge_labels in &first {
            assert!(edge_labels.iter().all(Option::is_some));
        }
    }

    #[test]
    fn complex_self_loops_nest_and_avoid_neighbor_nodes() {
        let boxes = vec![box_(0.0, 0.0, 54.0, 36.0), box_(500.0, 0.0, 54.0, 36.0)];
        let shapes = vec![ShapeSpec::rect(); boxes.len()];
        let edges: Vec<EdgeSpec> = (0..3)
            .map(|i| EdgeSpec::plain(i, 0, 0, [None; 4]))
            .collect();
        let r0 = self_loop_route_avoiding(&boxes, &edges, 0, 0, &shapes);
        let r1 = self_loop_route_avoiding(&boxes, &edges, 1, 0, &shapes);
        let r2 = self_loop_route_avoiding(&boxes, &edges, 2, 0, &shapes);
        let max_x = |r: &[Pt]| r.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        assert!((max_x(&r0) - (54.0 + MIN_PORT_CLEARANCE + SELF_LOOP_STEP)).abs() < 1e-6);
        assert!((max_x(&r1) - max_x(&r0) - SELF_LOOP_STEP).abs() < 1e-6);
        assert!((max_x(&r2) - max_x(&r1) - SELF_LOOP_STEP).abs() < 1e-6);
        assert_ne!(r0[0].1, r1[0].1, "loop ports should be distinct");
        for route in [&r0, &r1, &r2] {
            assert!(!route_enters_box(route, &boxes[1]));
        }

        // A neighbor node immediately to the right forces the left side.
        let blocked = vec![box_(0.0, 0.0, 54.0, 36.0), box_(90.0, 0.0, 54.0, 36.0)];
        let blocked_shapes = vec![ShapeSpec::rect(); blocked.len()];
        let left = self_loop_route_avoiding(&blocked, &edges, 0, 0, &blocked_shapes);
        assert!(left.iter().all(|p| p.0 <= 1e-6));
        assert!(!route_enters_box(&left, &blocked[1]));
    }
    #[test]
    fn free_2d_candidates_and_label_cost_terms() {
        let boxes = vec![box_(0.0, 0.0, 54.0, 36.0), box_(0.0, 96.0, 54.0, 36.0)];
        let specs = vec![NodeSpec { w: 54.0, h: 36.0 }; 2];
        let dims: EdgeLabelDims = [Some((120.0, 160.0)), None, None, None];
        let edges = vec![EdgeSpec::plain(0, 0, 1, dims)];
        let opt = PlacementOptimizer::new(&specs, &edges, Direction::Down, &[0, 1], &boxes);
        // The oversized label overlaps both nodes at the edge midpoint.
        assert!(opt.label_cost(&boxes, None, None) > 0.0);
        let no_labels = vec![EdgeSpec::plain(0, 0, 1, [None; 4])];
        let opt_clean =
            PlacementOptimizer::new(&specs, &no_labels, Direction::Down, &[0, 1], &boxes);
        assert_eq!(opt_clean.label_cost(&boxes, None, None), 0.0);
        // Free candidates include moves on both the cross (x) and flow (y) axes.
        let mut rng = Lcg48::new(1);
        let cands = opt.free_move_candidates(&boxes, 1, 0.5, true, &mut rng);
        assert!(!cands.is_empty());
        assert!(cands.iter().any(|r| (r.x - boxes[1].x).abs() > 1e-6));
        assert!(cands.iter().any(|r| (r.y - boxes[1].y).abs() > 1e-6));
        // Pass-through cost charges an edge whose centre segment crosses a
        // third node.
        let three = vec![
            box_(0.0, 0.0, 54.0, 36.0),
            box_(0.0, 200.0, 54.0, 36.0),
            box_(0.0, 90.0, 54.0, 36.0),
        ];
        let specs3 = vec![NodeSpec { w: 54.0, h: 36.0 }; 3];
        let e = vec![EdgeSpec::plain(0, 0, 1, [None; 4])];
        let opt3 = PlacementOptimizer::new(&specs3, &e, Direction::Down, &[0, 2, 1], &three);
        assert!(opt3.pass_through_cost(&three, &e[0]) > 0.0);
    }

    #[test]
    fn ovg_grid_node_sets_and_exact_crossing_intervals() {
        let boxes = vec![box_(0.0, 0.0, 54.0, 36.0), box_(0.0, 140.0, 54.0, 36.0)];
        let shapes = vec![ShapeSpec::rect(); 2];
        let edges = vec![
            EdgeSpec::plain(0, 0, 1, [None; 4]),
            EdgeSpec::plain(1, 0, 1, [None; 4]),
        ];
        let ports = assign_edge_ports(&boxes, &edges, Direction::Down, &shapes);
        let grid = OvgGrid::build(&boxes, &edges, &ports, &shapes, MIN_ROUTE_NODE_CLEARANCE);
        // Perimeter nodes at the clearance boundary.
        assert!(
            grid.xs
                .iter()
                .any(|&x| (x - (-MIN_ROUTE_NODE_CLEARANCE)).abs() < 1e-6)
        );
        assert!(
            grid.xs
                .iter()
                .any(|&x| (x - (54.0 + MIN_ROUTE_NODE_CLEARANCE)).abs() < 1e-6)
        );
        assert!(
            grid.ys
                .iter()
                .any(|&y| (y - (-MIN_ROUTE_NODE_CLEARANCE)).abs() < 1e-6)
        );
        assert!(
            grid.ys
                .iter()
                .any(|&y| (y - (36.0 + MIN_ROUTE_NODE_CLEARANCE)).abs() < 1e-6)
        );
        // Tunnel lanes between the facing sides (gap 104 -> lanes at 62 and 114).
        assert!(
            grid.ys
                .iter()
                .any(|&y| (y - 36.0 - 104.0 / 3.0).abs() < 1e-6)
        );
        assert!(
            grid.ys
                .iter()
                .any(|&y| (y - 36.0 - 2.0 * 104.0 / 3.0).abs() < 1e-6)
        );
        // Exact crossing index charges perpendicular vertex crossings and
        // parallel overlapping intervals.
        let xs = vec![0.0, 10.0, 20.0];
        let ys = vec![0.0, 10.0, 20.0];
        let mut neighbors = vec![[u32::MAX; 4]; 9];
        // Row iy=1 horizontal edges: ids 1 -> 4 -> 7.
        neighbors[1][1] = 4;
        neighbors[4][0] = 1;
        neighbors[4][1] = 7;
        neighbors[7][0] = 4;
        // Column ix=1 vertical edge 3 -> 4.
        neighbors[3][3] = 4;
        neighbors[4][2] = 3;
        let grid = OvgGrid {
            xs,
            ys,
            nx: 3,
            ny: 3,
            open: vec![true; 9],
            neighbors,
        };
        let mut crossing = CrossingIndex::new(9, 3, 3);
        crossing.add_route(&grid, &[(0.0, 10.0), (20.0, 10.0)]);
        // Vertical step 3 -> 4 arrives at vertex 4 on the horizontal route.
        assert_eq!(crossing.edge_crossings(3, 4, 3, 1), 1);
        // Horizontal step 1 -> 4 overlaps the routed interval.
        assert!(crossing.edge_crossings(1, 4, 1, 0) >= 1);
    }

    #[test]
    fn shortcut_postprocess_and_arrowhead_dock_geometry() {
        let boxes = vec![box_(0.0, 0.0, 54.0, 36.0), box_(0.0, 200.0, 54.0, 36.0)];
        let edges = vec![EdgeSpec::plain(0, 0, 1, [None; 4])];
        let mut routes = vec![vec![
            (27.0, 36.0),
            (27.0, 90.0),
            (70.0, 90.0),
            (70.0, 160.0),
            (27.0, 160.0),
            (27.0, 200.0),
        ]];
        let before = route_bends(&routes[0]);
        shortcut_edge_routes(&boxes, &edges, &mut routes);
        assert!(
            route_bends(&routes[0]) < before,
            "shortcut should remove bends"
        );
        assert!(route_orthogonal_and_clear(&routes[0], &boxes, 0, 1, true));

        // Arrowhead dock: triangle gap = max(5.75, 12/2+2) = 8; half label 5x3.
        let mut out = Vec::new();
        let edge = EdgeSpec::plain(0, 0, 1, [None; 4]);
        push_arrowhead_dock(
            &mut out,
            &[(0.0, 0.0), (100.0, 0.0)],
            &edge,
            LabelKind::Head,
            10.0,
            6.0,
        );
        assert_eq!(out.len(), 2);
        assert!(
            out.iter()
                .any(|r| (r.x - 85.0).abs() < 1e-6 && (r.y - 8.0).abs() < 1e-6)
        );
        assert!(
            out.iter()
                .any(|r| (r.x - 85.0).abs() < 1e-6 && (r.y + 14.0).abs() < 1e-6)
        );
        // Diamond arrowhead increases the dock gap.
        let mut diamond = edge;
        diamond.head_arrow = ArrowKind::Diamond;
        let mut out_d = Vec::new();
        push_arrowhead_dock(
            &mut out_d,
            &[(0.0, 0.0), (100.0, 0.0)],
            &diamond,
            LabelKind::Head,
            10.0,
            6.0,
        );
        assert!(
            out_d
                .iter()
                .any(|r| (r.x - 85.0).abs() < 1e-6 && (r.y - 11.0).abs() < 1e-6)
        );
    }

    #[test]
    fn label_grid_candidates_padding_repair_and_fixed_anchor() {
        let boxes = vec![box_(0.0, 0.0, 54.0, 36.0), box_(0.0, 200.0, 54.0, 36.0)];
        let route = vec![(27.0, 36.0), (27.0, 200.0)];
        let mut edge = EdgeSpec::plain(0, 0, 1, [Some((40.0, 16.0)), None, None, None]);
        edge.label_percent = Some(0.25);
        let cands = label_candidates(&route, &edge, LabelKind::Main, 40.0, 16.0, &boxes);
        assert!(
            cands.len() >= 20,
            "grid/expanded candidates expected: {}",
            cands.len()
        );
        // Fixed anchor produces the exact centered candidate.
        edge.label_fixed = Some((77.0, 33.0));
        let fixed = label_candidates(&route, &edge, LabelKind::Main, 40.0, 16.0, &boxes);
        assert_eq!(fixed.len(), 1);
        assert!((fixed[0].cx() - 77.0).abs() < 1e-9 && (fixed[0].cy() - 33.0).abs() < 1e-9);
        // Padding repair: two labels on nearby parallel routes must not overlap.
        let edges = vec![
            EdgeSpec::plain(0, 0, 1, [Some((50.0, 18.0)), None, None, None]),
            EdgeSpec::plain(1, 0, 1, [Some((50.0, 18.0)), None, None, None]),
        ];
        let routes = vec![
            vec![(18.0, 36.0), (18.0, 200.0)],
            vec![(36.0, 36.0), (36.0, 200.0)],
        ];
        let labels = place_labels(&boxes, &routes, &edges);
        let a = labels[0][0].expect("label a");
        let b = labels[1][0].expect("label b");
        assert!(!a.overlaps(&b), "labels must not overlap: {a:?} {b:?}");
    }
}
