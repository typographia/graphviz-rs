// Layout algorithm registry.  Every algorithm that may appear in
// `layout.graph.engine` / `pipeline.layout.engine` or select options for
// `layout_options` is declared here once; the IR enum, the verifier and the
// per-algorithm option schema are generated from these records.
//
// `provider` is the graphviz-rs feature implementing the algorithm ("core"
// = always compiled, "" = registered reference algorithm, not implemented
// by graphviz-rs yet).  `open = 1` algorithms accept undeclared options
// (graphviz / ELK engines carry hundreds of DOT/ELK attributes); closed ones
// reject anything not listed so an option the engine ignores cannot pass.
//
// Every algorithm declares the shared `profile` option (string enum):
//   "graphviz" = Graphviz pixel/byte-compatible reference behavior
//   "d2"       = d2 / ELK / TALA behavior
// Graphviz-native engines default to "graphviz"; d2/ELK/TALA-derived and
// graphviz-rs extra engines default to "d2" (their existing behavior).

// ---- Graphviz engines (implemented in graphviz-rs) ----------------------

def DotAlgorithm : Algorithm<"dot", "layered", ["hierarchical"],
    [(opt "profile", "profile", "graphviz"),
     (opt "rankdir", "str", "TB"),
     (opt "nodesep", "f64", "0.25"),
     (opt "ranksep", "f64", "0.5"),
     (opt "splines", "str", "spline"),
     (opt "concentrate", "bool", "false"),
     (opt "compound", "bool", "true"),
     (opt "newrank", "bool", "false"),
     (opt "ordering", "str", "")],
    ["clusters", "ports", "edge_labels", "rank_constraints"],
    ["layered", "curve_routing", "ortho_routing"],
    "layout-dot", 1, 0, [(schedPass "dot.prepare"),
                        (schedPass "dot.rank", (schedOpt "includes", "acyclic")),
                        (schedPass "dot.order", (schedOpt "algorithm", "mincross")),
                        (schedPass "dot.position"),
                        (schedPass "dot.route", (schedOpt "router", "splines")),
                        (schedPass "dot.postproc"),
                        (schedPass "dot.publish")]> {
  let summary = "Sugiyama hierarchical layout; graphviz dot engine";
}

def NeatoAlgorithm : Algorithm<"neato", "stress", [],
    [(opt "profile", "profile", "graphviz"),
     (opt "mode", "str", "major"),
     (opt "overlap", "str", "true"),
     (opt "overlap_scaling", "f64", "-4.0"),
     (opt "splines", "str", "true"),
     (opt "start", "str", "")],
    ["clusters"],
    ["stress", "curve_routing"],
    "layout-neato", 1, 0, [(schedPass "neato.prepare"),
                         (schedPass "neato.layout"),
                         (schedPass "neato.postproc"),
                         (schedPass "neato.publish")]> {
  let summary = "stress majorization / Kamada-Kawai spring layout; graphviz neato engine";
}

def FdpAlgorithm : Algorithm<"fdp", "force", [],
    [(opt "profile", "profile", "graphviz"),
     (opt "maxiter", "i64", "600"),
     (opt "K", "f64", "0.3"),
     (opt "start", "str", ""),
     (opt "splines", "str", "true")],
    ["clusters"],
    ["force", "curve_routing"],
    "layout-fdp", 1, 0, [(schedPass "fdp.prepare"),
                       (schedPass "fdp.layout"),
                       (schedPass "fdp.postproc"),
                       (schedPass "fdp.publish")]> {
  let summary = "Fruchterman-Reingold force-directed layout; graphviz fdp engine";
}

def SfdpAlgorithm : Algorithm<"sfdp", "multiscale", [],
    [(opt "profile", "profile", "graphviz"),
     (opt "maxiter", "i64", "1000"),
     (opt "K", "f64", "0.3"),
     (opt "repulsiveforce", "f64", "1.0"),
     (opt "smoothing", "str", "avg_dist"),
     (opt "overlap_scaling", "f64", "-4.0"),
     (opt "overlap_shrink", "bool", "true"),
     (opt "quad_method", "str", "4"),
     (opt "ngrid", "i64", "0")],
    [],
    ["multiscale", "curve_routing"],
    "layout-sfdp", 1, 0, [(schedPass "sfdp.prepare"),
                         (schedPass "sfdp.layout"),
                         (schedPass "sfdp.postproc"),
                         (schedPass "sfdp.publish")]> {
  let summary = "multiscale force-directed layout for large graphs; graphviz sfdp engine";
}

def TwopiAlgorithm : Algorithm<"twopi", "radial", [],
    [(opt "profile", "profile", "graphviz"),
     (opt "root", "str", ""),
     (opt "ranksep", "f64", "1.0"),
     (opt "overlap", "str", "true")],
    [],
    ["radial", "curve_routing"],
    "layout-twopi", 1, 0, [(schedPass "twopi.prepare"),
                          (schedPass "twopi.layout"),
                          (schedPass "twopi.postproc"),
                          (schedPass "twopi.publish")]> {
  let summary = "radial layout around a root node; graphviz twopi engine";
}

def CircoAlgorithm : Algorithm<"circo", "circular", [],
    [(opt "profile", "profile", "graphviz"),
     (opt "mindist", "f64", "1.0"),
     (opt "overlap", "str", "true")],
    [],
    ["circular"],
    "layout-circo", 1, 0, [(schedPass "circo.prepare"),
                          (schedPass "circo.layout"),
                          (schedPass "circo.postproc"),
                          (schedPass "circo.publish")]> {
  let summary = "circular layout for biconnected components; graphviz circo engine";
}

def OsageAlgorithm : Algorithm<"osage", "packing", [],
    [(opt "profile", "profile", "graphviz"),
     (opt "packmode", "str", "array"),
     (opt "pack", "f64", "8.0"),
     (opt "overlap", "str", "true"),
     (opt "overlap_scaling", "f64", "-4.0")],
    ["clusters"],
    ["packing"],
    "layout-osage", 1, 0, [(schedPass "osage.prepare"),
                          (schedPass "osage.layout"),
                          (schedPass "osage.postproc"),
                          (schedPass "osage.publish")]> {
  let summary = "recursive cluster layout packed into a grid; graphviz osage engine";
}

def PatchworkAlgorithm : Algorithm<"patchwork", "treemap", [],
    [(opt "profile", "profile", "graphviz")],
    [],
    ["treemap"],
    "layout-patchwork", 1, 0, [(schedPass "patchwork.prepare"),
                             (schedPass "patchwork.layout"),
                             (schedPass "patchwork.postproc"),
                             (schedPass "patchwork.publish")]> {
  let summary = "squarified treemap of disconnected components; graphviz patchwork engine";
}

def Nop1Algorithm : Algorithm<"nop1", "routing", ["nop"],
    [(opt "profile", "profile", "graphviz"),
     (opt "splines", "str", "spline")],
    [],
    ["routing"],
    "core", 1, 0, [(schedPass "nop.prepare"),
                   (schedPass "nop.layout"),
                   (schedPass "nop.publish")]> {
  let summary = "no placement; routes edges through the given coordinates";
}

def Nop2Algorithm : Algorithm<"nop2", "routing", [],
    [(opt "profile", "profile", "graphviz")],
    [],
    ["routing"],
    "core", 1, 0, [(schedPass "nop.prepare"),
                   (schedPass "nop.layout"),
                   (schedPass "nop.publish")]> {
  let summary = "no placement and no routing; checks positions only";
}

// ---- Eclipse Layout Kernel (reference: elkjs 0.12.0) --------------------

def ElkLayeredAlgorithm : Algorithm<"elk.layered", "layered", ["elk-layered"],
    [(opt "profile", "profile", "d2"),
     (opt "elk.direction", "elk_direction", "DOWN"),
     (opt "elk.edgeRouting", "elk_edge_routing", "ORTHOGONAL"),
     (opt "elk.portConstraints", "elk_port_constraints", "FREE"),
     (opt "elk.spacing.nodeNode", "f64", "20.0"),
     (opt "elk.layered.spacing.nodeNodeBetweenLayers", "f64", "20.0"),
     (opt "elk.spacing.edgeNode", "f64", "10.0"),
     (opt "elk.spacing.edgeEdge", "f64", "10.0"),
     (opt "elk.layered.spacing.edgeNodeBetweenLayers", "f64", "10.0"),
     (opt "elk.layered.spacing.edgeEdgeBetweenLayers", "f64", "10.0"),
     (opt "elk.spacing.portPort", "f64", "10.0"),
     (opt "elk.spacing.nodeSelfLoop", "f64", "50.0"),
     (opt "elk.padding", "str", "[top=12,left=12,bottom=12,right=12]"),
     (opt "elk.layered.cycleBreaking.strategy", "str", "GREEDY"),
     (opt "elk.layered.layering.strategy", "str", "NETWORK_SIMPLEX"),
     (opt "elk.layered.crossingMinimization.strategy", "str", "LAYER_SWEEP"),
     (opt "elk.layered.nodePlacement.strategy", "str", "BRANDES_KOEPF"),
     (opt "elk.layered.nodePlacement.bk.fixedAlignment", "str", "NONE"),
     (opt "elk.layered.considerModelOrder.strategy", "str", "NONE"),
     (opt "elk.layered.crossingMinimization.forceNodeModelOrder", "bool", "false"),
     (opt "elk.layered.layering.coffmanGraham.layerBound", "i64", "0")],
    ["clusters", "ports", "edge_labels", "rank_constraints"],
    ["layered", "ortho_routing", "port_anchors", "polyline_routing", "spline_routing", "edge_labels", "hierarchy"],
    "layout-elk-layered", 1, 0, [(schedPass "elk_layered.prepare"),
                                  (schedPass "elk_layered.layout"),
                                  (schedPass "elk_layered.postproc"),
                                  (schedPass "elk_layered.publish")]> {
  let summary = "ELK Layered 0.12 engine: cycle breaking, layering, crossing minimization, BK/linear/simple node placement, ports, orthogonal/polyline/spline routing and nested clusters";
}

def ElkForceAlgorithm : Algorithm<"elk.force", "force", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.force.model", "elk_force_model", "FRUCHTERMAN_REINGOLD"),
     (opt "elk.force.iterations", "i64", "300"),
     (opt "elk.force.repulsivePower", "i64", "0"),
     (opt "elk.force.temperature", "f64", "0.001"),
     (opt "elk.force.repulsion", "f64", "5.0"),
     (opt "elk.priority", "i64", "1"),
     (opt "elk.spacing.nodeNode", "f64", "80.0"),
     (opt "elk.spacing.edgeLabel", "f64", "5.0"),
     (opt "elk.aspectRatio", "f64", "1.6"),
     (opt "elk.randomSeed", "i64", "1"),
     (opt "elk.separateConnectedComponents", "bool", "true"),
     (opt "elk.interactive", "bool", "false"),
     (opt "elk.omitNodeMicroLayout", "bool", "false"),
     (opt "elk.edgeLabels.inline", "bool", "false"),
     (opt "elk.padding", "str", "[top=50,left=50,bottom=50,right=50]"),
     (opt "elk.direction", "elk_direction", "UNDEFINED")], [], ["force"],
    "layout-elk-graph", 1, 0, [(schedPass "elk_force.prepare"),
                        (schedPass "elk_force.layout"),
                        (schedPass "elk_force.postproc"),
                        (schedPass "elk_force.publish")]> {
  let summary = "ELK 0.12.0 force layout: FR/Eades models, iterations, repulsion, temperature, priority, fixed seed, connected-component splitting and packing";
}

def ElkStressAlgorithm : Algorithm<"elk.stress", "stress", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.stress.fixed", "bool", "false"),
     (opt "elk.stress.desiredEdgeLength", "f64", "100.0"),
     (opt "elk.stress.dimension", "elk_stress_dimension", "XY"),
     (opt "elk.stress.epsilon", "f64", "0.001"),
     (opt "elk.stress.iterationLimit", "i64", "2147483647"),
     (opt "elk.spacing.nodeNode", "f64", "80.0"),
     (opt "elk.aspectRatio", "f64", "1.6"),
     (opt "elk.randomSeed", "i64", "1"),
     (opt "elk.separateConnectedComponents", "bool", "true"),
     (opt "elk.interactive", "bool", "false"),
     (opt "elk.padding", "str", "[top=50,left=50,bottom=50,right=50]"),
     (opt "elk.direction", "elk_direction", "UNDEFINED")], [], ["stress"],
    "layout-elk-graph", 1, 0, [(schedPass "elk_stress.prepare"),
                        (schedPass "elk_stress.layout"),
                        (schedPass "elk_stress.postproc"),
                        (schedPass "elk_stress.publish")]> {
  let summary = "ELK 0.12.0 stress layout: force initial layout + localized stress majorization with dimension, desired edge length, epsilon, iteration limit and fixed nodes";
}

def ElkRadialAlgorithm : Algorithm<"elk.radial", "radial", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.spacing.nodeNode", "f64", "20.0"),
     (opt "elk.padding", "str", "[top=12,left=12,bottom=12,right=12]"),
     (opt "elk.omitNodeMicroLayout", "bool", "false"),
     (opt "elk.radial.orderId", "i64", "0"),
     (opt "elk.radial.radius", "f64", "0.0"),
     (opt "elk.radial.compactor", "elk_radial_compactor", "NONE"),
     (opt "elk.radial.compactionStepSize", "i64", "1"),
     (opt "elk.radial.sorter", "elk_radial_sorter", "NONE"),
     (opt "elk.radial.wedgeCriteria", "elk_radial_wedge_criteria", "NODE_SIZE"),
     (opt "elk.radial.optimizationCriteria", "elk_radial_optimization_criteria", "NONE"),
     (opt "elk.radial.centerOnRoot", "bool", "false"),
     (opt "elk.radial.rotate", "bool", "false"),
     (opt "elk.radial.rotation.targetAngle", "f64", "0.0"),
     (opt "elk.radial.rotation.computeAdditionalWedgeSpace", "bool", "false"),
     (opt "elk.radial.rotation.outgoingEdgeAngles", "bool", "false"),
     (opt "elk.direction", "elk_direction", "UNDEFINED")], [], ["radial"],
    "layout-elk-graph", 1, 0, [(schedPass "elk_radial.prepare"),
                        (schedPass "elk_radial.layout"),
                        (schedPass "elk_radial.postproc"),
                        (schedPass "elk_radial.publish")]> {
  let summary = "ELK 0.12.0 radial layout: wedge allocation, sibling sorting, overlap removal, radial/wedge compaction, rotation optimization and straight clipped edge routing";
}

def ElkMrTreeAlgorithm : Algorithm<"elk.mrtree", "tree", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.direction", "elk_direction", "DOWN"),
     (opt "elk.spacing.nodeNode", "f64", "20.0"),
     (opt "elk.spacing.edgeNode", "f64", "3.0"),
     (opt "elk.aspectRatio", "f64", "1.6"),
     (opt "elk.priority", "i64", "1"),
     (opt "elk.separateConnectedComponents", "bool", "true"),
     (opt "elk.omitNodeMicroLayout", "bool", "false"),
     (opt "elk.interactive", "bool", "false"),
     (opt "elk.padding", "str", "[top=20,left=20,bottom=20,right=20]"),
     (opt "elk.mrtree.weighting", "elk_mrtree_weighting", "MODEL_ORDER"),
     (opt "elk.mrtree.searchOrder", "elk_mrtree_search_order", "DFS"),
     (opt "elk.mrtree.positionConstraint", "i64", "-1"),
     (opt "elk.mrtree.edgeRoutingMode", "elk_mrtree_edge_routing_mode", "AVOID_OVERLAP"),
     (opt "elk.mrtree.treeLevel", "i64", "0"),
     (opt "elk.mrtree.compaction", "bool", "false"),
     (opt "elk.mrtree.edgeEndTextureLength", "f64", "7.0")], [], ["tree"],
    "layout-elk-graph", 1, 0, [(schedPass "elk_mrtree.prepare"),
                        (schedPass "elk_mrtree.layout"),
                        (schedPass "elk_mrtree.postproc"),
                        (schedPass "elk_mrtree.publish")]> {
  let summary = "ELK 0.12.0 multi-rooted tree layout: treeification DFS/BFS, FAN/DESCENDANTS/CONSTRAINT ordering, contour placement, compaction, component packing and edge routing";
}

def ElkBoxAlgorithm : Algorithm<"elk.box", "packing", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.spacing.nodeNode", "f64", "15.0"),
     (opt "elk.aspectRatio", "f64", "1.3"),
     (opt "elk.padding", "str", "[top=15,left=15,bottom=15,right=15]"),
     (opt "elk.priority", "i64", "0"),
     (opt "elk.expandNodes", "bool", "false"),
     (opt "elk.interactive", "bool", "false"),
     (opt "elk.box.packingMode", "elk_box_packing_mode", "SIMPLE")],
    [], ["packing"], "layout-elk-pack", 1, 0, [(schedPass "elk_box.prepare"),
                        (schedPass "elk_box.layout"),
                        (schedPass "elk_box.postproc"),
                        (schedPass "elk_box.publish")]> {
  let summary = "ELK 0.12.0 box packing: priority/area shelf rows with aspect target, grouping modes and optional expansion";
}

def ElkFixedAlgorithm : Algorithm<"elk.fixed", "packing", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.padding", "str", "[top=15,left=15,bottom=15,right=15]"),
     (opt "elk.edgeRouting", "elk_edge_routing", "UNDEFINED")],
    [], ["packing"], "layout-elk-pack", 1, 0, [(schedPass "elk_fixed.prepare"),
                        (schedPass "elk_fixed.layout"),
                        (schedPass "elk_fixed.postproc"),
                        (schedPass "elk_fixed.publish")]> {
  let summary = "ELK fixed layout: keeps each node's ELK point position from the pos attribute (origin when missing)";
}

def ElkRandomAlgorithm : Algorithm<"elk.random", "packing", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.randomSeed", "i64", "0"),
     (opt "elk.spacing.nodeNode", "f64", "15.0"),
     (opt "elk.aspectRatio", "f64", "1.6"),
     (opt "elk.padding", "str", "[top=15,left=15,bottom=15,right=15]")],
    [], ["packing"], "layout-elk-pack", 1, 0, [(schedPass "elk_random.prepare"),
                        (schedPass "elk_random.layout"),
                        (schedPass "elk_random.postproc"),
                        (schedPass "elk_random.publish")]> {
  let summary = "ELK 0.12.0 random placement: seeded java.util.Random scatter in an aspect-sized drawing";
}

def ElkSporeOverlapAlgorithm : Algorithm<"elk.spore-overlap", "packing", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.spacing.nodeNode", "f64", "8.0"),
     (opt "elk.padding", "str", "[top=8,left=8,bottom=8,right=8]"),
     (opt "elk.randomSeed", "i64", "1"),
     (opt "elk.underlyingLayoutAlgorithm", "str", ""),
     (opt "elk.structure.structureExtractionStrategy", "elk_spore_structure", "DELAUNAY_TRIANGULATION"),
     (opt "elk.overlapRemoval.maxIterations", "i64", "64"),
     (opt "elk.overlapRemoval.runScanline", "bool", "true"),
     (opt "elk.debugMode", "bool", "false")],
    [], ["packing"], "layout-elk-pack", 1, 0, [(schedPass "elk_spore_overlap.prepare"),
                        (schedPass "elk_spore_overlap.layout"),
                        (schedPass "elk_spore_overlap.postproc"),
                        (schedPass "elk_spore_overlap.publish")]> {
  let summary = "ELK 0.12.0 SPOrE overlap removal: scanline detection, Delaunay triangulation and spanning-tree growth";
}

def ElkSporeCompactionAlgorithm : Algorithm<"elk.spore-compaction", "packing", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.spacing.nodeNode", "f64", "8.0"),
     (opt "elk.padding", "str", "[top=8,left=8,bottom=8,right=8]"),
     (opt "elk.randomSeed", "i64", "1"),
     (opt "elk.underlyingLayoutAlgorithm", "str", ""),
     (opt "elk.structure.structureExtractionStrategy", "elk_spore_structure", "DELAUNAY_TRIANGULATION"),
     (opt "elk.processingOrder.treeConstruction", "elk_spore_tree_construction", "MINIMUM_SPANNING_TREE"),
     (opt "elk.processingOrder.spanningTreeCostFunction", "elk_spore_spanning_tree_cost", "CIRCLE_UNDERLAP"),
     (opt "elk.processingOrder.preferredRoot", "str", ""),
     (opt "elk.processingOrder.rootSelection", "elk_spore_root_selection", "CENTER_NODE"),
     (opt "elk.compaction.compactionStrategy", "elk_spore_compaction", "DEPTH_FIRST"),
     (opt "elk.compaction.orthogonal", "bool", "false"),
     (opt "elk.debugMode", "bool", "false")],
    [], ["packing"], "layout-elk-pack", 1, 0, [(schedPass "elk_spore_compaction.prepare"),
                        (schedPass "elk_spore_compaction.layout"),
                        (schedPass "elk_spore_compaction.postproc"),
                        (schedPass "elk_spore_compaction.publish")]> {
  let summary = "ELK 0.12.0 SPOrE compaction: spanning-tree selection and depth-first non-overlap compaction with deterministic coincident fallback";
}

def ElkRectanglePackingAlgorithm : Algorithm<"elk.rectangle-packing", "packing", [],
    [(opt "profile", "profile", "d2"),
     (opt "elk.spacing.nodeNode", "f64", "15.0"),
     (opt "elk.aspectRatio", "f64", "1.3"),
     (opt "elk.padding", "str", "[top=15,left=15,bottom=15,right=15]"),
     (opt "elk.interactive", "bool", "false"),
     (opt "elk.omitNodeMicroLayout", "bool", "false"),
     (opt "elk.rectpacking.widthApproximation.optimizationGoal", "elk_rectpacking_optimization_goal", "MAX_SCALE_DRIVEN"),
     (opt "elk.rectpacking.widthApproximation.lastPlaceShift", "bool", "true"),
     (opt "elk.rectpacking.widthApproximation.strategy", "elk_rectpacking_width_strategy", "GREEDY"),
     (opt "elk.rectpacking.widthApproximation.targetWidth", "f64", "-1.0"),
     (opt "elk.rectpacking.packing.strategy", "elk_rectpacking_strategy", "COMPACTION"),
     (opt "elk.rectpacking.packing.compaction.rowHeightReevaluation", "bool", "false"),
     (opt "elk.rectpacking.packing.compaction.iterations", "i64", "1"),
     (opt "elk.rectpacking.whiteSpaceElimination.strategy", "elk_rectpacking_white_space", "NONE"),
     (opt "elk.rectpacking.orderBySize", "bool", "false"),
     (opt "elk.rectpacking.trybox", "bool", "false"),
     (opt "elk.rectpacking.currentPosition", "i64", "-1"),
     (opt "elk.rectpacking.desiredPosition", "i64", "-1"),
     (opt "elk.rectpacking.inNewRow", "bool", "false")],
    [], ["packing"], "layout-elk-pack", 1, 0, [(schedPass "elk_rectangle_packing.prepare"),
                        (schedPass "elk_rectangle_packing.layout"),
                        (schedPass "elk_rectangle_packing.postproc"),
                        (schedPass "elk_rectangle_packing.publish")]> {
  let summary = "ELK 0.12.0 rectangle packing: greedy aspect width approximation, row compaction/compaction iterations, simple/none strategies, whitespace elimination and target width";
}

// ---- dagre (reference: dagrejs/dagre 3.1.1) ----------------------------

def DagreAlgorithm : Algorithm<"dagre", "layered", ["sugiyama"],
    [(opt "profile", "profile", "d2"),
     (opt "rankdir", "str", "TB"),
     (opt "align", "str", "TB"),
     (opt "ranker", "dagre_ranker", "network-simplex"),
     (opt "acyclicer", "dagre_acyclicer", "greedy"),
     (opt "nodesep", "f64", "50.0"),
     (opt "edgesep", "f64", "20.0"),
     (opt "ranksep", "f64", "50.0"),
     (opt "marginx", "f64", "0.0"),
     (opt "marginy", "f64", "0.0"),
     (opt "rankalign", "dagre_rankalign", "center")],
    ["clusters", "edge_labels"],
    ["layered"],
    "layout-dagre", 1, 0, [(schedPass "dagre.prepare"),
                           (schedPass "dagre.layout"),
                           (schedPass "dagre.postproc"),
                           (schedPass "dagre.publish")]> {
  let summary = "dagre 3.1.1 hierarchical layout: greedy/DFS cycle removal, network-simplex/tight-tree/longest-path ranking, barycenter crossing minimization, Brandes-Koepf positioning with align/rankalign, edge labels/self-loops/multigraph/compound clusters, rankdir TB/BT/LR/RL and point spacing/margins";
}

// ---- TALA (terrastruct/TALA, open-sourced; vendored in d2 refer-src under
// d2layouts/d2talalayout).  Plain-graph core implemented in graphviz-rs.
// Stages: hierarchy/ranking, placement, packing, visibility-graph routing,
// labeling, multi-seed selection (tala-seeds), nested cluster hints
// (tala-nested-hints), stateless board continuity (tala-continuity,
// tala-export-previous) and optional talapaint visibility postprocessing
// (tala-paint).  Continuity reads standard node `pos` attrs and
// `tala-prev-route` / `tala-prev-box` attrs plus `tala-prev-seeds` /
// `tala-prev-direction` metadata; it declines to ordinary layout when
// direction or seeds change or when grid/sequence markers are authored.
// Deterministic tweening (tala-tween, tala-tween-easing) interpolates from
// saved tala-prev-* geometry to the freshly laid-out end geometry, including
// node boxes, routes, clusters and labels.
def TalaAlgorithm : Algorithm<"tala", "layered", [],
    [(opt "profile", "profile", "d2"),
     (opt "tala-seeds", "str", "1,2,3"),
     (opt "tala-continuity", "bool", "false"),
     (opt "tala-paint", "bool", "false"),
     (opt "tala-nested-hints", "bool", "false"),
     (opt "tala-export-previous", "bool", "false"),
     (opt "tala-tween", "str", ""),
     (opt "tala-tween-easing", "tween_easing", "ease-in-out")],
    ["clusters", "ports", "edge_labels"],
    ["layered", "ortho_routing", "label_placement"],
    "layout-tala", 1, 0, [(schedPass "tala.prepare"),
                          (schedPass "tala.layout"),
                          (schedPass "tala.postproc"),
                          (schedPass "tala.publish")]> {
  let summary = "TALA (terrastruct/TALA): D2 layered layout engine with deterministic multi-seed placement, visibility-grid orthogonal routing, simple labeling, seed scoring, nested cluster hints, stateless board continuity, deterministic layout tweening and optional talapaint visibility postprocessing";
  // T-093/T-097: TALA has board continuity; the shared driver can reuse a
  // previous layout chunk for surviving elements.
  let supportsContinuity = 1;
}

// ---- New algorithms implemented by graphviz-rs --------------------------
// Closed option sets: these are exactly the options the engine reads.

def ForceAtlas2Algorithm : Algorithm<"forceatlas2", "force", ["fa2"],
    [(opt "profile", "profile", "d2"),
     (opt "iterations", "i64", "300"),
     (opt "gravity", "f64", "1.0"),
     (opt "scaling_ratio", "f64", "2.0"),
     (opt "prevent_overlap", "bool", "true"),
     (opt "approx", "str", "exact"),
     (opt "theta", "f64", "0.5")],
    [],
    ["force"],
    "layout-force", 0, 0, [(schedPass "forceatlas2.prepare"),
                        (schedPass "forceatlas2.layout"),
                        (schedPass "forceatlas2.postproc"),
                        (schedPass "forceatlas2.publish")]> {
  let summary = "ForceAtlas2 force-directed layout (gravity + scaling ratio + overlap removal; exact pairwise or Barnes-Hut repulsion via approx/theta)";
}

def LinLogAlgorithm : Algorithm<"linlog", "force", [],
    [(opt "profile", "profile", "d2"),
     (opt "iterations", "i64", "300"),
     (opt "gravity", "f64", "1.0"),
     (opt "prevent_overlap", "bool", "true"),
     (opt "approx", "str", "exact"),
     (opt "theta", "f64", "0.5")],
    [],
    ["force"],
    "layout-force", 0, 0, [(schedPass "linlog.prepare"),
                        (schedPass "linlog.layout"),
                        (schedPass "linlog.postproc"),
                        (schedPass "linlog.publish")]> {
  let summary = "LinLog layout: linear attraction, logarithmic repulsion; exact pairwise or Barnes-Hut repulsion via approx/theta";
}

// ---- Extra registered algorithm families (opt-in graphviz-rs features) ----
// Each engine is deterministic and independent of the Graphviz 16.1.3
// byte/pixel baselines; none is part of the default `full` feature.

def PivotMdsAlgorithm : Algorithm<"pivot-mds", "stress", [],
    [(opt "profile", "profile", "d2"),
     (opt "pivots", "i64", "20"),
     (opt "iterations", "i64", "100"),
     (opt "prevent_overlap", "bool", "true")],
    [],
    ["stress", "mds"],
    "layout-stress-extra", 0, 0, [(schedPass "pivot_mds.prepare"),
                        (schedPass "pivot_mds.layout"),
                        (schedPass "pivot_mds.postproc"),
                        (schedPass "pivot_mds.publish")]> {
  let summary = "PivotMDS stress-MDS layout: landmark distance matrix C/(r*c), deterministic Jacobi eigenvectors and least-squares landmark embedding";
}

def MaxentStressAlgorithm : Algorithm<"maxent-stress", "stress", [],
    [(opt "profile", "profile", "d2"),
     (opt "iterations", "i64", "300"),
     (opt "entropy", "f64", "0.1"),
     (opt "spacing", "f64", "72.0"),
     (opt "prevent_overlap", "bool", "true")],
    [],
    ["stress"],
    "layout-stress-extra", 0, 0, [(schedPass "maxent_stress.prepare"),
                        (schedPass "maxent_stress.layout"),
                        (schedPass "maxent_stress.postproc"),
                        (schedPass "maxent_stress.publish")]> {
  let summary = "Maxent-stress layout: stress majorization with an entropy/repulsion term, deterministic iterations";
}

def RadialTreeAlgorithm : Algorithm<"radial-tree", "tree", [],
    [(opt "profile", "profile", "d2"),
     (opt "root", "str", ""),
     (opt "ring_gap", "f64", "60.0"),
     (opt "node_gap", "f64", "20.0"),
     (opt "start_angle", "f64", "0.0")],
    ["tree_input"],
    ["tree", "radial"],
    "layout-tree-extra", 0, 0, [(schedPass "radial_tree.prepare"),
                        (schedPass "radial_tree.layout"),
                        (schedPass "radial_tree.postproc"),
                        (schedPass "radial_tree.publish")]> {
  let summary = "polar tidy tree layout: depth rings with non-overlapping angular wedges proportional to subtree leaf extent; input must be a tree per component";
}

def StripTreemapAlgorithm : Algorithm<"strip-treemap", "treemap", [],
    [(opt "profile", "profile", "d2"),
     (opt "orientation", "str", "horizontal"),
     (opt "aspect", "f64", "1.0"),
     (opt "padding", "f64", "0.0"),
     (opt "area", "f64", "0.0")],
    [],
    ["treemap"],
    "layout-treemap-extra", 0, 0, [(schedPass "strip_treemap.prepare"),
                        (schedPass "strip_treemap.layout"),
                        (schedPass "strip_treemap.postproc"),
                        (schedPass "strip_treemap.publish")]> {
  let summary = "strip treemap layout: nodes weighted by area/size attr packed into non-overlapping strip rectangles filling the target area";
}

def Fm3Algorithm : Algorithm<"fm3", "force", [],
    [(opt "profile", "profile", "d2"),
     (opt "iterations", "i64", "200"),
     (opt "scale", "f64", "1.0"),
     (opt "max_levels", "i64", "8"),
     (opt "prevent_overlap", "bool", "true")],
    [],
    ["force", "multiscale"],
    "layout-fm3", 0, 0, [(schedPass "fm3.prepare"),
                        (schedPass "fm3.layout"),
                        (schedPass "fm3.postproc"),
                        (schedPass "fm3.publish")]> {
  let summary = "FM3 multilevel force-directed layout: heavy-edge coarsening, initial placement, per-level force iterations and refinement";
}

def TreeAlgorithm : Algorithm<"tree", "tree", [],
    [(opt "profile", "profile", "d2"),
     (opt "direction", "layout_direction", "TB"),
     (opt "layer_gap", "f64", "40.0"),
     (opt "sibling_gap", "f64", "20.0"),
     (opt "subtree_gap", "f64", "20.0")],
    ["tree_input"],
    ["tree"],
    "layout-tree", 0, 0, [(schedPass "tree.prepare"),
                        (schedPass "tree.layout"),
                        (schedPass "tree.postproc"),
                        (schedPass "tree.publish")]> {
  let summary = "tidy tree layout (subtree contours, variable node sizes); input must be a tree per component";
}

def LayeredAlgorithm : Algorithm<"layered", "layered", [],
    [(opt "profile", "profile", "d2"),
     (opt "direction", "layout_direction", "TB"),
     (opt "spacing_node_node", "f64", "20.0"),
     (opt "spacing_layer_layer", "f64", "40.0"),
     (opt "spacing_edge_node", "f64", "15.0"),
     (opt "port_constraints", "port_constraints", "free"),
     (opt "edge_routing", "edge_routing", "orthogonal")],
    ["clusters", "ports", "edge_labels"],
    ["layered"],
    "layout-layered", 0, 0, [(schedPass "layered.prepare"),
                            (schedPass "layered.layout"),
                            (schedPass "layered.apply")]> {
  let summary = "ELK-style layered layout: direction and spacing on the dot pipeline, port_constraints free/fixed_side/fixed_order/fixed_pos with declared ordered ports, edge_routing spline/orthogonal";
}

def GridAlgorithm : Algorithm<"grid", "grid", [],
    [(opt "profile", "profile", "d2"),
     (opt "rows", "i64", "0"),
     (opt "columns", "i64", "0"),
     (opt "gap", "f64", "20.0")],
    ["clusters"],
    ["grid", "ortho_routing"],
    "layout-structured", 0, 0, [(schedPass "grid.prepare"),
                                (schedPass "grid.layout"),
                                (schedPass "grid.postproc"),
                                (schedPass "grid.publish")]> {
  let summary = "2D grid placement of cells (d2 grid layout): bar routes, blocked-route avoidance, captions, cell labels, clearance, gridspacing face spacing, nested panel grids and hints";
}

def NearAlgorithm : Algorithm<"near", "near", [],
    [(opt "profile", "profile", "d2")],
    ["clusters"],
    ["near", "placement"],
    "layout-near", 1, 0, [(schedPass "near.prepare"),
                          (schedPass "near.layout"),
                          (schedPass "near.postproc"),
                          (schedPass "near.publish")]> {
  let summary = "constant near placement: nodes tagged near=top-left/top-center/top-right/center-left/center-right/bottom-left/bottom-center/bottom-right are placed around the main graph bounds with 20pt padding (d2 d2near)";
}

def SequenceAlgorithm : Algorithm<"sequence", "sequence", [],
    [(opt "profile", "profile", "d2"),
     (opt "actor_gap", "f64", "60.0"),
     (opt "message_gap", "f64", "20.0")],
    ["ports", "edge_labels"],
    ["sequence"],
    "layout-structured", 0, 0, [(schedPass "sequence.prepare"),
                                (schedPass "sequence.layout"),
                                (schedPass "sequence.postproc"),
                                (schedPass "sequence.publish")]> {
  let summary = "sequence diagram layout: lifelines left to right, messages down (d2 sequence layout)";
}

def Sequence2Algorithm : Algorithm<"sequence2", "sequence", [],
    [(opt "profile", "profile", "d2"),
     (opt "actor_gap", "f64", "16.0"),
     (opt "message_gap", "f64", "12.0"),
     (opt "lane_step", "f64", "122.0"),
     (opt "max_width", "f64", "0.0")],
    ["ports", "edge_labels"],
    ["sequence", "ortho_routing"],
    "layout-sequence2", 1, 0, [(schedPass "sequence2.prepare"),
                               (schedPass "sequence2.layout"),
                               (schedPass "sequence2.postproc"),
                               (schedPass "sequence2.publish")]> {
  let summary = "extended sequence diagram layout (d2 d2sequence2): concurrent/in-flight messages, intervals, inward lanes, lifetimes, overtaking, captions, slanted edges, shared rows and width fitting";
}
def D2PortsAlgorithm : Algorithm<"d2.ports", "ports", [],
    [(opt "profile", "profile", "d2"),
     (opt "direction", "layout_direction", "down"),
     (opt "spacing", "f64", "60.0"),
     (opt "paint", "str", "off"),
     (opt "cycle_radius", "f64", "120.0"),
     (opt "branch_gap", "f64", "28.0")],
    ["ports", "clusters", "edge_labels"],
    ["ports", "ortho_routing", "visibility_routing", "label_placement"],
    "layout-d2-ports", 1, 0, [(schedPass "d2_ports.prepare"),
                        (schedPass "d2_ports.layout"),
                        (schedPass "d2_ports.postproc"),
                        (schedPass "d2_ports.publish")]> {
  let summary = "d2 port-aware layout/routing engine: named ports on node sides (PAVA placement), branch alignment, cycle rings, visibility-grid orthogonal routing, port-adjacent labels, optional talapaint visibility";
}
