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
    [(opt "profile", "str", "graphviz"),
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
    "layout-dot", 1> {
  let summary = "Sugiyama hierarchical layout; graphviz dot engine";
}

def NeatoAlgorithm : Algorithm<"neato", "stress", [],
    [(opt "profile", "str", "graphviz"),
     (opt "mode", "str", "major"),
     (opt "overlap", "str", "true"),
     (opt "overlap_scaling", "f64", "-4.0"),
     (opt "splines", "str", "true"),
     (opt "start", "str", "")],
    ["clusters"],
    ["stress", "curve_routing"],
    "layout-neato", 1> {
  let summary = "stress majorization / Kamada-Kawai spring layout; graphviz neato engine";
}

def FdpAlgorithm : Algorithm<"fdp", "force", [],
    [(opt "profile", "str", "graphviz"),
     (opt "maxiter", "i64", "600"),
     (opt "K", "f64", "0.3"),
     (opt "start", "str", ""),
     (opt "splines", "str", "true")],
    ["clusters"],
    ["force", "curve_routing"],
    "layout-fdp", 1> {
  let summary = "Fruchterman-Reingold force-directed layout; graphviz fdp engine";
}

def SfdpAlgorithm : Algorithm<"sfdp", "multiscale", [],
    [(opt "profile", "str", "graphviz"),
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
    "layout-sfdp", 1> {
  let summary = "multiscale force-directed layout for large graphs; graphviz sfdp engine";
}

def TwopiAlgorithm : Algorithm<"twopi", "radial", [],
    [(opt "profile", "str", "graphviz"),
     (opt "root", "str", ""),
     (opt "ranksep", "f64", "1.0"),
     (opt "overlap", "str", "true")],
    [],
    ["radial", "curve_routing"],
    "layout-twopi", 1> {
  let summary = "radial layout around a root node; graphviz twopi engine";
}

def CircoAlgorithm : Algorithm<"circo", "circular", [],
    [(opt "profile", "str", "graphviz"),
     (opt "mindist", "f64", "1.0"),
     (opt "overlap", "str", "true")],
    [],
    ["circular"],
    "layout-circo", 1> {
  let summary = "circular layout for biconnected components; graphviz circo engine";
}

def OsageAlgorithm : Algorithm<"osage", "packing", [],
    [(opt "profile", "str", "graphviz"),
     (opt "packmode", "str", "array"),
     (opt "pack", "f64", "8.0"),
     (opt "overlap", "str", "true"),
     (opt "overlap_scaling", "f64", "-4.0")],
    ["clusters"],
    ["packing"],
    "layout-osage", 1> {
  let summary = "recursive cluster layout packed into a grid; graphviz osage engine";
}

def PatchworkAlgorithm : Algorithm<"patchwork", "treemap", [],
    [(opt "profile", "str", "graphviz")],
    [],
    ["treemap"],
    "layout-patchwork", 1> {
  let summary = "squarified treemap of disconnected components; graphviz patchwork engine";
}

def Nop1Algorithm : Algorithm<"nop1", "routing", ["nop"],
    [(opt "profile", "str", "graphviz"),
     (opt "splines", "str", "spline")],
    [],
    ["routing"],
    "core", 1> {
  let summary = "no placement; routes edges through the given coordinates";
}

def Nop2Algorithm : Algorithm<"nop2", "routing", [],
    [(opt "profile", "str", "graphviz")],
    [],
    ["routing"],
    "core", 1> {
  let summary = "no placement and no routing; checks positions only";
}

// ---- Eclipse Layout Kernel (reference: elkjs 0.12.0) --------------------

def ElkLayeredAlgorithm : Algorithm<"elk.layered", "layered", ["elk-layered"],
    [(opt "profile", "str", "d2"),
     (opt "elk.direction", "str", "DOWN"),
     (opt "elk.edgeRouting", "str", "ORTHOGONAL"),
     (opt "elk.portConstraints", "str", "FREE"),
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
    "layout-elk-layered", 1> {
  let summary = "ELK Layered 0.12 engine: cycle breaking, layering, crossing minimization, BK/linear/simple node placement, ports, orthogonal/polyline/spline routing and nested clusters";
}

def ElkForceAlgorithm : Algorithm<"elk.force", "force", [],
    [(opt "profile", "str", "d2"),
     (opt "elk.direction", "str", "UNDEFINED"),
     (opt "elk.spacing.nodeNode", "f64", "72.0"),
     (opt "elk.force.iterations", "i64", "300")], [], ["force"],
    "layout-elk-graph", 1> {
  let summary = "ELK force layout: deterministic Fruchterman-Reingold";
}

def ElkStressAlgorithm : Algorithm<"elk.stress", "stress", [],
    [(opt "profile", "str", "d2"),
     (opt "elk.direction", "str", "UNDEFINED"),
     (opt "elk.spacing.nodeNode", "f64", "72.0")], [], ["stress"],
    "layout-elk-graph", 1> {
  let summary = "ELK stress minimization layout on the stress-majorization path";
}

def ElkRadialAlgorithm : Algorithm<"elk.radial", "radial", [],
    [(opt "profile", "str", "d2"),
     (opt "elk.direction", "str", "UNDEFINED"),
     (opt "elk.spacing.nodeNode", "f64", "72.0")], [], ["radial"],
    "layout-elk-graph", 1> {
  let summary = "ELK radial layout: BFS depth rings with evenly spaced angles";
}

def ElkMrTreeAlgorithm : Algorithm<"elk.mrtree", "tree", [],
    [(opt "profile", "str", "d2"),
     (opt "elk.direction", "str", "DOWN"),
     (opt "elk.spacing.nodeNode", "f64", "20.0"),
     (opt "elk.spacing.nodeNodeBetweenLayers", "f64", "40.0")],
    ["tree_input"], ["tree"], "layout-elk-graph", 1> {
  let summary = "ELK multi-rooted tree layout: forest of trees, roots side by side";
}

def ElkBoxAlgorithm : Algorithm<"elk.box", "packing", [],
    [(opt "profile", "str", "d2"),
     (opt "elk.spacing.nodeNode", "f64", "20.0"),
     (opt "elk.aspectRatio", "f64", "1.0")],
    [], ["packing"], "layout-elk-pack", 1> {
  let summary = "ELK box packing: shelf rows wrapped near-square in input order";
}

def ElkFixedAlgorithm : Algorithm<"elk.fixed", "packing", [],
    [(opt "profile", "str", "d2")], [], ["packing"], "layout-elk-pack", 1> {
  let summary = "ELK fixed layout: keeps each node's pos attribute (0 when missing)";
}

def ElkRandomAlgorithm : Algorithm<"elk.random", "packing", [],
    [(opt "profile", "str", "d2"),
     (opt "elk.randomSeed", "i64", "1"),
     (opt "elk.spacing.nodeNode", "f64", "20.0")],
    [], ["packing"], "layout-elk-pack", 1> {
  let summary = "ELK random placement: deterministic LCG scatter over a square";
}

def ElkSporeOverlapAlgorithm : Algorithm<"elk.spore-overlap", "packing", [],
    [(opt "profile", "str", "d2"),
     (opt "elk.spacing.nodeNode", "f64", "20.0")],
    [], ["packing"], "layout-elk-pack", 1> {
  let summary = "ELK SPOrE overlap removal: iterative axis separation from pos or grid";
}

def ElkSporeCompactionAlgorithm : Algorithm<"elk.spore-compaction", "packing", [],
    [(opt "profile", "str", "d2"),
     (opt "elk.spacing.nodeNode", "f64", "20.0")],
    [], ["packing"], "layout-elk-pack", 1> {
  let summary = "ELK SPOrE compaction: pull toward centroid preserving non-overlap";
}

def ElkRectanglePackingAlgorithm : Algorithm<"elk.rectangle-packing", "packing", [],
    [(opt "profile", "str", "d2"),
     (opt "elk.spacing.nodeNode", "f64", "20.0"),
     (opt "elk.aspectRatio", "f64", "1.0")],
    [], ["packing"], "layout-elk-pack", 1> {
  let summary = "ELK rectangle packing: shelf pack sorted by height into a near-square";
}

// ---- dagre (reference: dagrejs/dagre 3.1.1) ----------------------------

def DagreAlgorithm : Algorithm<"dagre", "layered", ["sugiyama"],
    [(opt "profile", "str", "d2"),
     (opt "rankdir", "str", "TB"),
     (opt "align", "str", "TB"),
     (opt "ranker", "str", "network-simplex"),
     (opt "acyclicer", "str", "greedy"),
     (opt "nodesep", "f64", "50.0"),
     (opt "edgesep", "f64", "20.0"),
     (opt "ranksep", "f64", "50.0"),
     (opt "marginx", "f64", "0.0"),
     (opt "marginy", "f64", "0.0"),
     (opt "rankalign", "str", "center")],
    ["clusters", "edge_labels"],
    ["layered"],
    "layout-dagre", 1> {
  let summary = "dagre hierarchical layout mapped onto the dot pipeline: rankdir, point spacing and margins; ranker/acyclicer/align/rankalign accepted no-ops";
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
    [(opt "profile", "str", "d2"),
     (opt "tala-seeds", "str", "1,2,3"),
     (opt "tala-continuity", "bool", "false"),
     (opt "tala-paint", "bool", "false"),
     (opt "tala-nested-hints", "bool", "false"),
     (opt "tala-export-previous", "bool", "false"),
     (opt "tala-tween", "str", ""),
     (opt "tala-tween-easing", "str", "ease-in-out")],
    ["clusters", "ports", "edge_labels"],
    ["layered", "ortho_routing", "label_placement"],
    "layout-tala", 1> {
  let summary = "TALA (terrastruct/TALA): D2 layered layout engine with deterministic multi-seed placement, visibility-grid orthogonal routing, simple labeling, seed scoring, nested cluster hints, stateless board continuity, deterministic layout tweening and optional talapaint visibility postprocessing";
}

// ---- New algorithms implemented by graphviz-rs --------------------------
// Closed option sets: these are exactly the options the engine reads.

def ForceAtlas2Algorithm : Algorithm<"forceatlas2", "force", ["fa2"],
    [(opt "profile", "str", "d2"),
     (opt "iterations", "i64", "300"),
     (opt "gravity", "f64", "1.0"),
     (opt "scaling_ratio", "f64", "2.0"),
     (opt "prevent_overlap", "bool", "true")],
    [],
    ["force"],
    "layout-force", 0> {
  let summary = "ForceAtlas2 force-directed layout (gravity + scaling ratio + overlap removal)";
}

def LinLogAlgorithm : Algorithm<"linlog", "force", [],
    [(opt "profile", "str", "d2"),
     (opt "iterations", "i64", "300"),
     (opt "gravity", "f64", "1.0"),
     (opt "prevent_overlap", "bool", "true")],
    [],
    ["force"],
    "layout-force", 0> {
  let summary = "LinLog layout: linear attraction, logarithmic repulsion";
}

def TreeAlgorithm : Algorithm<"tree", "tree", [],
    [(opt "profile", "str", "d2"),
     (opt "direction", "str", "TB"),
     (opt "layer_gap", "f64", "40.0"),
     (opt "sibling_gap", "f64", "20.0"),
     (opt "subtree_gap", "f64", "20.0")],
    ["tree_input"],
    ["tree"],
    "layout-tree", 0> {
  let summary = "tidy tree layout (subtree contours, variable node sizes); input must be a tree per component";
}

def LayeredAlgorithm : Algorithm<"layered", "layered", [],
    [(opt "profile", "str", "d2"),
     (opt "direction", "str", "TB"),
     (opt "spacing_node_node", "f64", "20.0"),
     (opt "spacing_layer_layer", "f64", "40.0"),
     (opt "spacing_edge_node", "f64", "15.0"),
     (opt "port_constraints", "str", "free"),
     (opt "edge_routing", "str", "orthogonal")],
    ["clusters", "ports", "edge_labels"],
    ["layered"],
    "layout-layered", 0> {
  let summary = "ELK-style layered layout: direction and spacing on the dot pipeline, port_constraints free/fixed_side/fixed_order/fixed_pos with declared ordered ports, edge_routing spline/orthogonal";
}

def GridAlgorithm : Algorithm<"grid", "grid", [],
    [(opt "profile", "str", "d2"),
     (opt "rows", "i64", "0"),
     (opt "columns", "i64", "0"),
     (opt "gap", "f64", "20.0")],
    ["clusters"],
    ["grid", "ortho_routing"],
    "layout-structured", 0> {
  let summary = "2D grid placement of cells (d2 grid layout): bar routes, blocked-route avoidance, captions, cell labels, clearance, gridspacing face spacing, nested panel grids and hints";
}

def NearAlgorithm : Algorithm<"near", "near", [],
    [(opt "profile", "str", "d2")],
    ["clusters"],
    ["near", "placement"],
    "layout-near", 1> {
  let summary = "constant near placement: nodes tagged near=top-left/top-center/top-right/center-left/center-right/bottom-left/bottom-center/bottom-right are placed around the main graph bounds with 20pt padding (d2 d2near)";
}

def SequenceAlgorithm : Algorithm<"sequence", "sequence", [],
    [(opt "profile", "str", "d2"),
     (opt "actor_gap", "f64", "60.0"),
     (opt "message_gap", "f64", "20.0")],
    ["ports", "edge_labels"],
    ["sequence"],
    "layout-structured", 0> {
  let summary = "sequence diagram layout: lifelines left to right, messages down (d2 sequence layout)";
}

def Sequence2Algorithm : Algorithm<"sequence2", "sequence", [],
    [(opt "profile", "str", "d2"),
     (opt "actor_gap", "f64", "16.0"),
     (opt "message_gap", "f64", "12.0"),
     (opt "lane_step", "f64", "122.0"),
     (opt "max_width", "f64", "0.0")],
    ["ports", "edge_labels"],
    ["sequence", "ortho_routing"],
    "layout-sequence2", 1> {
  let summary = "extended sequence diagram layout (d2 d2sequence2): concurrent/in-flight messages, intervals, inward lanes, lifetimes, overtaking, captions, slanted edges, shared rows and width fitting";
}
def D2PortsAlgorithm : Algorithm<"d2.ports", "ports", [],
    [(opt "profile", "str", "d2"),
     (opt "direction", "str", "down"),
     (opt "spacing", "f64", "60.0"),
     (opt "paint", "str", "off"),
     (opt "cycle_radius", "f64", "120.0"),
     (opt "branch_gap", "f64", "28.0")],
    ["ports", "clusters", "edge_labels"],
    ["ports", "ortho_routing", "visibility_routing", "label_placement"],
    "layout-d2-ports", 1> {
  let summary = "d2 port-aware layout/routing engine: named ports on node sides (PAVA placement), branch alignment, cycle rings, visibility-grid orthogonal routing, port-adjacent labels, optional talapaint visibility";
}
