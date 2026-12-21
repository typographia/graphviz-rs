// Primitive attributes.
def StrAttr : Attr<"str"> { let summary = "UTF-8 string"; }
def BoolAttr : Attr<"bool"> { let summary = "boolean"; }
def I64Attr : Attr<"i64"> { let summary = "64-bit signed integer"; }
def F64Attr : Attr<"f64"> { let summary = "IEEE-754 binary64"; }
def UnitAttr : Attr<"unit"> { let summary = "unit marker"; }

// Structured drawing/PPT attributes.
def GeometryAttr : StructAttr<"geometry", [(key "d", "str", 0), (key "height", "f64", 0), (key "points", "list", 0), (key "preset", "str", 0), (key "record_rects", "list", 0), (key "rects", "list", 0), (key "shape", "str", 0), (key "width", "f64", 0), (key "x", "f64", 0), (key "y", "f64", 0)]> { let summary = "node/item geometry (bbox, shape, record rects, polygon)"; }
def PointAttr : StructAttr<"point", [(key "x", "f64", 1), (key "y", "f64", 1)]> { let summary = "2D point (x,y) in logical units"; }
def SizeAttr : StructAttr<"size", [(key "width", "f64", 1), (key "height", "f64", 1)]> { let summary = "width/height in logical units"; }
def BoxAttr : StructAttr<"box", [(key "x", "f64", 1), (key "y", "f64", 1), (key "w", "f64", 1), (key "h", "f64", 1)]> { let summary = "axis-aligned bounding box (x, y, w, h)"; }
def TransformAttr : StructAttr<"transform", [(key "center_x", "f64", 0), (key "center_y", "f64", 0), (key "cx", "f64", 0), (key "cy", "f64", 0), (key "matrix", "any", 0), (key "mirror", "bool", 0), (key "rotate", "f64", 0), (key "scale", "any", 0), (key "scale_x", "f64", 0), (key "scale_y", "f64", 0), (key "skew_x", "f64", 0), (key "skew_y", "f64", 0), (key "skewx", "f64", 0), (key "skewy", "f64", 0), (key "sx", "f64", 0), (key "sy", "f64", 0), (key "translate", "any", 0), (key "translate_x", "f64", 0), (key "translate_y", "f64", 0), (key "tx", "f64", 0), (key "ty", "f64", 0)]> { let summary = "affine transform (translate/rotate/scale/mirror)"; }
def CanvasAttr : StructAttr<"canvas", [(key "emu_per_px", "i64", 0), (key "height", "f64", 1), (key "unit", "str", 1), (key "viewBox", "str", 0), (key "width", "f64", 1)]> { let summary = "viewBox + physical size + unit (px/pt/emu); open: frontends may add viewBox/page attributes"; }
def FillAttr : StructAttr<"fill", [(key "alpha", "f64", 0), (key "color", "str", 0), (key "kind", "str", 0), (key "opacity", "f64", 0), (key "paint", "str", 0), (key "stops", "list", 0), (key "value", "str", 0)]> { let summary = "solid/gradient/pattern fill"; }
def StrokeAttr : StructAttr<"stroke", [(key "alpha", "f64", 0), (key "cap", "str", 0), (key "color", "str", 0), (key "dash", "any", 0), (key "dash_array", "any", 0), (key "dasharray", "any", 0), (key "join", "str", 0), (key "line_cap", "str", 0), (key "line_join", "str", 0), (key "linecap", "str", 0), (key "linejoin", "str", 0), (key "miterlimit", "f64", 0), (key "opacity", "f64", 0), (key "paint", "str", 0), (key "value", "str", 0), (key "width", "f64", 0)]> { let summary = "stroke paint/width/dash/cap/join/arrows"; }
def FontAttr : StructAttr<"font", [(key "anchor", "str", 0), (key "baseline_shift", "str", 0), (key "color", "str", 0), (key "decoration", "str", 0), (key "dx", "f64", 0), (key "dy", "f64", 0), (key "fallback", "str", 0), (key "family", "str", 0), (key "font-family", "str", 0), (key "font-fallback", "str", 0), (key "font_family", "str", 0), (key "font_fallback", "str", 0), (key "font_size", "any", 0), (key "font_style", "str", 0), (key "font_weight", "any", 0), (key "letter_spacing", "f64", 0), (key "line_height", "f64", 0), (key "opacity", "f64", 0), (key "size", "any", 0), (key "strike", "bool", 0), (key "style", "any", 0), (key "underline", "bool", 0), (key "weight", "any", 0), (key "width", "f64", 0), (key "x", "f64", 0), (key "y", "f64", 0)]> { let summary = "font stack/roles/sizes/fallback"; }
def ArrowsAttr : StructAttr<"arrows", [(key "end", "str", 0), (key "start", "str", 0)], open = 0> { let summary = "connector arrowheads at start and end"; }
def PathDataAttr : Attr<"path_data"> { let summary = "typed path segments: compact command/argument byte payload"; }
def TextRunAttr : Attr<"text_run"> { let summary = "single text run: text + style + x/y baseline"; }
def TextLayoutAttr : StructAttr<"text_layout", [(key "align", "str", 0), (key "anchor", "str", 0), (key "baseline-shift", "str", 0), (key "baseline_shift", "str", 0), (key "color", "str", 0), (key "content", "str", 0), (key "decoration", "str", 0), (key "dx", "f64", 0), (key "dy", "f64", 0), (key "fallback", "str", 0), (key "family", "str", 0), (key "fill-opacity", "f64", 0), (key "fill_opacity", "f64", 0), (key "font", "dict", 0), (key "font-fallback", "str", 0), (key "font-family", "str", 0), (key "font-size", "any", 0), (key "font-style", "any", 0), (key "font-weight", "any", 0), (key "font_fallback", "str", 0), (key "font_family", "str", 0), (key "font_size", "any", 0), (key "font_style", "any", 0), (key "font_weight", "any", 0), (key "height", "f64", 0), (key "kind", "str", 0), (key "label", "str", 0), (key "letter-spacing", "f64", 0), (key "letter_spacing", "f64", 0), (key "line-height", "f64", 0), (key "line_height", "f64", 0), (key "lines", "list", 0), (key "opacity", "f64", 0), (key "overflow", "str", 0), (key "size", "any", 0), (key "strike", "bool", 0), (key "strike_through", "bool", 0), (key "strikethrough", "bool", 0), (key "style", "any", 0), (key "text", "str", 0), (key "text-decoration", "str", 0), (key "text_anchor", "str", 0), (key "text_color", "str", 0), (key "text_decoration", "str", 0), (key "text_flow", "str", 0), (key "tracking", "f64", 0), (key "underline", "bool", 0), (key "value", "str", 0), (key "weight", "any", 0), (key "width", "f64", 0), (key "x", "f64", 0), (key "y", "f64", 0)]> { let summary = "text lines/frames + text_flow"; }
def SplineAttr : StructAttr<"spline", [(key "beziers", "list", 0), (key "eflag", "bool", 0), (key "kind", "spline_kind", 0), (key "points", "list", 0), (key "sflag", "bool", 0)]> { let summary = "Bezier spline list + arrow endpoints"; }
def PortAttr : StructAttr<"port", [(key "compass", "str", 0), (key "n", "str", 0)]> { let summary = "port/compass anchor reference"; }
def StyleAttr : StructAttr<"style", [(key "fill", "str", 0), (key "font", "str", 0), (key "opacity", "f64", 0), (key "stroke", "str", 0)]> { let summary = "resolved style tokens + optional theme references"; }
def MetadataAttr : StructAttr<"metadata", [(key "URL", "str", 0), (key "bbox", "dict", 0), (key "constraints", "list", 0), (key "diagram_type", "str", 0), (key "dot_label_kind", "str", 0), (key "dot_order", "i64", 0), (key "element_id", "str", 0), (key "fidelity", "str", 0), (key "frontend", "str", 0), (key "graphviz_engine", "str", 0), (key "graphviz_version", "str", 0), (key "headlabel", "str", 0), (key "ir_index", "i64", 0), (key "ir_source_port", "str", 0), (key "ir_target_port", "str", 0), (key "label", "str", 0), (key "label_role", "str", 0), (key "native_data_ref", "str", 0), (key "objectives", "list", 0), (key "page_role", "str", 0), (key "pptx", "dict", 0), (key "pts", "list", 0), (key "semantic_role", "str", 0), (key "source_frontend", "str", 0), (key "source_id", "str", 0), (key "source_port", "str", 0), (key "style", "str", 0), (key "taillabel", "str", 0), (key "target_id", "str", 0), (key "target_port", "str", 0), (key "text_policy", "str", 0), (key "tooltip", "str", 0), (key "unsupported_shape_kinds", "list", 0), (key "variation", "str", 0), (key "xlabel", "str", 0)]> { let summary = "rendering-neutral semantic metadata; PPTX-specific hints live in the nested pptx dict"; }
def ProvenanceAttr : StructAttr<"provenance", [(key "auto_labels", "list", 0), (key "bindings", "list", 0), (key "calls", "list", 0), (key "col", "i64", 0), (key "command", "str", 0), (key "constructor_signatures", "list", 0), (key "constructors", "list", 0), (key "declarations", "list", 0), (key "file", "str", 0), (key "format", "str", 0), (key "frontend", "str", 0), (key "function_signatures", "list", 0), (key "functions", "list", 0), (key "input", "str", 0), (key "label_kinds", "dict", 0), (key "line", "i64", 0), (key "metadata", "dict", 0), (key "namespaces", "list", 0), (key "nolabel", "any", 0), (key "predicate_signatures", "list", 0), (key "raw_program", "str", 0), (key "raw_source", "str", 0), (key "source", "str", 0), (key "symmetric_predicates", "list", 0), (key "tool", "str", 0), (key "type_hierarchy", "dict", 0), (key "warnings", "list", 0)]> { let summary = "where a value came from: source file/line/col and frontend id for parsed content; input artifact, command and tool version for pipeline stages (open: dialects may add keys)"; }
def BindingAttr : StructAttr<"binding", [(key "kind", "str", 0), (key "required", "bool", 0), (key "target", "str", 0)]> { let summary = "PlanIR binding kind/target/required"; }
def RelationshipsAttr : StructAttr<"relationships", [(key "order", "str", 0), (key "parent", "str", 0), (key "satisfy", "str", 0), (key "verify", "str", 0)]> { let summary = "semantic relationships: order/link/parent/membership/contrast/overlap"; }
def ThemeAttr : StructAttr<"theme", [(key "colors", "str", 0), (key "roles", "str", 0)]> { let summary = "theme color roles + typography/spacing anchors"; }
def TypographyAttr : StructAttr<"typography", [(key "body", "str", 0), (key "roles", "str", 0), (key "title", "str", 0)]> { let summary = "font stack + size hierarchy anchors"; }
def CropPolicyAttr : StructAttr<"crop_policy", [(key "policy", "str", 1)]> { let summary = "adaptive | no-crop"; }
def FidelityLevelAttr : EnumAttr<"fidelity_level", ["NativeStable", "NativeNormalized", "Approximate", "BakeRequired", "SidecarPackage", "DirectPreservation", "Unsupported"]> { let summary = "ppt-master fidelity vocabulary (closed)"; }
def FidelityAttr : StructAttr<"fidelity", [(key "level", "fidelity_level", 1)]> { let summary = "render fidelity of an element; level is a closed fidelity_level"; }
def MediaKindAttr : EnumAttr<"media_kind", ["audio", "video"]> { let summary = "media kind (closed)"; }
def StructureModeAttr : EnumAttr<"structure_mode", ["flat", "structured", "baseline", "preserve"]> { let summary = "PPTX package structure mode (closed)"; }
def PackageKindAttr : EnumAttr<"package_kind", ["pptx"], open = 1> { let summary = "package kind: pptx today, extensible (open)"; }
def MotionAttr : StructAttr<"motion", [(key "autoplay", "bool", 0), (key "duration", "f64", 0), (key "effect", "str", 0), (key "order", "i64", 0), (key "purpose", "str", 0), (key "start", "f64", 0), (key "start_silence_ms", "i64", 0), (key "trigger", "str", 0)]> { let summary = "animation/transition semantic hints"; }
def NativeDataRefAttr : StructAttr<"native_data_ref", [(key "kind", "str", 0), (key "sidecar", "str", 0)]> { let summary = "chart/table/formula sidecar data reference"; }
def FallbackHashAttr : StructAttr<"fallback_hash", [(key "sha256", "str", 1)]> { let summary = "canonical sha256 of the visible fallback subtree"; }
def ConstraintAttr : StructAttr<"constraint", [(key "constraint", "str", 0), (key "minlen", "i64", 0), (key "overlap", "str", 0), (key "rank", "str", 0), (key "splines", "str", 0), (key "weight", "i64", 0)]> { let summary = "layout constraints (rank/constraint/weight/align/pin)"; }
def LayoutOptionsAttr : StructAttr<"layout_options", [(key "d2_direction", "str", 0), (key "d2_layout", "str", 0), (key "grid_columns", "f64", 0), (key "grid_gap", "f64", 0), (key "grid_rows", "f64", 0), (key "horizontal_gap", "f64", 0), (key "nodesep", "f64", 0), (key "overlap", "str", 0), (key "profile", "profile", 0), (key "rankdir", "str", 0), (key "ranksep", "f64", 0), (key "splines", "str", 0), (key "vertical_gap", "f64", 0)], open = 1> { let summary = "engine options common denominator + engine_specific map (profile: graphviz | d2)"; }
def SplineKindAttr : EnumAttr<"spline_kind", ["line", "polyline", "curved", "ortho", "spline"]> { let summary = "line/polyline/curved/ortho routing kind"; }

// Typed layout option vocabularies (G-INF-01).  Algorithms may name any
// declared EnumAttr as an option kind so verifier errors report the declared
// vocabulary (open enums still accept extra values).
def ProfileAttr : EnumAttr<"profile", ["graphviz", "d2"]> { let summary = "layout compatibility profile: graphviz (pixel/byte baseline) or d2 (d2/ELK/TALA behavior)"; }
def LayoutDirectionAttr : EnumAttr<"layout_direction", ["TB", "BT", "LR", "RL", "down", "right", "up", "left", "DOWN", "RIGHT", "UP", "LEFT", "UNDEFINED"], open = 1> { let summary = "layout direction vocabulary across dot/dagre/layered/TALA/d2-ports"; }
def PortConstraintsAttr : EnumAttr<"port_constraints", ["free", "fixed_side", "fixed_order", "fixed_pos"]> { let summary = "layered port constraint mode"; }
def EdgeRoutingAttr : EnumAttr<"edge_routing", ["spline", "orthogonal"]> { let summary = "layered edge routing mode"; }
def DagreRankerAttr : EnumAttr<"dagre_ranker", ["network-simplex", "tight-tree", "longest-path"]> { let summary = "dagre ranker algorithm"; }
def DagreAcyclicerAttr : EnumAttr<"dagre_acyclicer", ["greedy", "dfs"]> { let summary = "dagre cycle-breaking mode"; }
def DagreRankalignAttr : EnumAttr<"dagre_rankalign", ["center", "top", "bottom", "left", "right", "TL", "TR", "BL", "BR"], open = 1> { let summary = "dagre rank alignment vocabulary (open for graphviz/dagre extensions)"; }
def TweenEasingAttr : EnumAttr<"tween_easing", ["linear", "ease-in-out"]> { let summary = "deterministic tween easing function"; }
def ElkDirectionAttr : EnumAttr<"elk_direction", ["DOWN", "RIGHT", "UP", "LEFT", "UNDEFINED"], open = 1> { let summary = "ELK direction vocabulary (open for ELK extensions)"; }
def ElkEdgeRoutingAttr : EnumAttr<"elk_edge_routing", ["UNDEFINED", "ORTHOGONAL", "POLYLINE", "SPLINES"], open = 1> { let summary = "ELK edge routing vocabulary"; }
def ElkPortConstraintsAttr : EnumAttr<"elk_port_constraints", ["FREE", "FIXED_SIDE", "FIXED_ORDER", "FIXED_POS"], open = 1> { let summary = "ELK port constraint vocabulary"; }

def ElkForceModelAttr : EnumAttr<"elk_force_model", ["FRUCHTERMAN_REINGOLD", "EADES"], open = 1> { let summary = "ELK force model vocabulary"; }
def ElkStressDimensionAttr : EnumAttr<"elk_stress_dimension", ["XY", "X", "Y"], open = 1> { let summary = "ELK stress majorization dimension vocabulary"; }
def ElkRadialCompactorAttr : EnumAttr<"elk_radial_compactor", ["NONE", "RADIAL_COMPACTION", "WEDGE_COMPACTION"], open = 1> { let summary = "ELK radial compactor vocabulary"; }
def ElkRadialSorterAttr : EnumAttr<"elk_radial_sorter", ["NONE", "POLAR_COORDINATE", "ID"], open = 1> { let summary = "ELK radial sibling sorter vocabulary"; }
def ElkRadialWedgeCriteriaAttr : EnumAttr<"elk_radial_wedge_criteria", ["LEAF_NUMBER", "NODE_SIZE"], open = 1> { let summary = "ELK radial wedge allocation criteria"; }
def ElkRadialOptimizationCriteriaAttr : EnumAttr<"elk_radial_optimization_criteria", ["NONE", "EDGE_LENGTH", "EDGE_LENGTH_BY_POSITION", "CROSSING_MINIMIZATION_BY_POSITION"], open = 1> { let summary = "ELK radial rotation optimization criteria"; }
def ElkMrTreeWeightingAttr : EnumAttr<"elk_mrtree_weighting", ["MODEL_ORDER", "DESCENDANTS", "FAN", "CONSTRAINT"], open = 1> { let summary = "ELK Mr. Tree node ordering weighting"; }
def ElkMrTreeSearchOrderAttr : EnumAttr<"elk_mrtree_search_order", ["DFS", "BFS"], open = 1> { let summary = "ELK Mr. Tree treeification search order"; }
def ElkMrTreeEdgeRoutingModeAttr : EnumAttr<"elk_mrtree_edge_routing_mode", ["NONE", "MIDDLE_TO_MIDDLE", "AVOID_OVERLAP"], open = 1> { let summary = "ELK Mr. Tree edge routing mode"; }
def ElkSporeStructureAttr : EnumAttr<"elk_spore_structure", ["DELAUNAY_TRIANGULATION"], open = 1> { let summary = "ELK SPOrE structure extraction strategy"; }
def ElkSporeTreeConstructionAttr : EnumAttr<"elk_spore_tree_construction", ["MINIMUM_SPANNING_TREE", "MAXIMUM_SPANNING_TREE"], open = 1> { let summary = "ELK SPOrE spanning tree construction"; }
def ElkSporeSpanningTreeCostAttr : EnumAttr<"elk_spore_spanning_tree_cost", ["CENTER_DISTANCE", "CIRCLE_UNDERLAP", "RECTANGLE_UNDERLAP", "INVERTED_OVERLAP", "MINIMUM_ROOT_DISTANCE"], open = 1> { let summary = "ELK SPOrE spanning tree cost function"; }
def ElkSporeRootSelectionAttr : EnumAttr<"elk_spore_root_selection", ["FIXED", "CENTER_NODE"], open = 1> { let summary = "ELK SPOrE preferred root selection"; }
def ElkSporeCompactionAttr : EnumAttr<"elk_spore_compaction", ["DEPTH_FIRST"], open = 1> { let summary = "ELK SPOrE compaction strategy"; }
def ElkRectPackingOptimizationGoalAttr : EnumAttr<"elk_rectpacking_optimization_goal", ["MAX_SCALE_DRIVEN", "ASPECT_RATIO_DRIVEN", "AREA_DRIVEN"], open = 1> { let summary = "ELK rectangle packing width approximation goal"; }
def ElkRectPackingWidthStrategyAttr : EnumAttr<"elk_rectpacking_width_strategy", ["GREEDY", "TARGET_WIDTH"], open = 1> { let summary = "ELK rectangle packing width approximation strategy"; }
def ElkRectPackingStrategyAttr : EnumAttr<"elk_rectpacking_strategy", ["COMPACTION", "SIMPLE", "NONE"], open = 1> { let summary = "ELK rectangle packing strategy"; }
def ElkRectPackingWhiteSpaceAttr : EnumAttr<"elk_rectpacking_white_space", ["EQUAL_BETWEEN_STRUCTURES", "TO_ASPECT_RATIO", "NONE"], open = 1> { let summary = "ELK rectangle packing whitespace elimination strategy"; }
def ElkBoxPackingModeAttr : EnumAttr<"elk_box_packing_mode", ["SIMPLE", "GROUP_DEC", "GROUP_MIXED", "GROUP_INC"], open = 1> { let summary = "ELK box packing mode"; }

// Unified semantic/coverage attributes (all structured values are Attr::Dict).
def ElementKindAttr : EnumAttr<"element_kind", ["actor", "class", "state", "entity", "lifeline", "note", "task", "cluster", "container", "group", "combined_fragment", "connection", "message", "relation", "packet"], open = 1> { let summary = "semantic element kind (actor/class/state/entity/lifeline/note/task/...)" ; }
def PayloadAttr : StructAttr<"payload", [(key "arrowhead", "str", 0), (key "attributes", "list", 0), (key "compound", "bool", 0), (key "direction", "str", 0), (key "features", "list", 0), (key "fields", "list", 0), (key "gradient", "str", 0), (key "height", "i64", 0), (key "href", "str", 0), (key "icon", "str", 0), (key "in_zoom", "str", 0), (key "kind", "str", 0), (key "label", "str", 0), (key "latex_source", "str", 0), (key "margin", "f64", 0), (key "multiplicity", "str", 0), (key "ports", "any", 0), (key "raw_body", "str", 0), (key "record_fields", "list", 0), (key "role", "str", 0), (key "tooltip", "str", 0), (key "variant_count", "i64", 0), (key "width", "i64", 0)], open = 1> { let summary = "structured semantic payload (fields/methods/actions/notes/attrs)" ; }
def SequenceAttr : StructAttr<"sequence", [(key "activation", "any", 0), (key "arrow", "str", 0), (key "destroy", "any", 0), (key "kind", "str", 0), (key "number", "i64", 0), (key "participant", "any", 0), (key "reply", "bool", 0)]> { let summary = "sequence message metadata (kind/arrow/activation/number/participant refs)" ; }
def FragmentAttr : StructAttr<"fragment", [(key "guards", "list", 0), (key "kind", "str", 0), (key "operands", "i64", 0)]> { let summary = "combined fragment (alt/opt/loop/par/ref/critical/break/rect) guards/operands" ; }
def ActivityAttr : Attr<"activity"> { let summary = "activity/BPM node metadata (action/decision/fork/join/event/gateway/partition)" ; }
def StateAttr : Attr<"state"> { let summary = "state/transition metadata (entry/exit/do/guard/effect/history/choice)" ; }
def ClassMemberAttr : Attr<"class_member"> { let summary = "class/object/entity member (visibility/static/abstract/type/params/return)" ; }
def RelationKindAttr : EnumAttr<"relation_kind", ["association", "aggregation", "composition", "generalization", "include", "extend", "realize", "dependency"], open = 1> { let summary = "relation kind (association/aggregation/composition/generalization/include/extend/...)"; }
def ChartAttr : StructAttr<"chart", [(key "actors", "list", 0), (key "axes", "any", 0), (key "categories", "list", 0), (key "data", "list", 0), (key "dateFormat", "str", 0), (key "details", "list", 0), (key "edges", "list", 0), (key "events", "list", 0), (key "flows", "list", 0), (key "hierarchy", "list", 0), (key "kind", "str", 0), (key "links", "list", 0), (key "max", "any", 0), (key "nodes", "list", 0), (key "periods", "list", 0), (key "points", "list", 0), (key "quadrants", "any", 0), (key "sections", "list", 0), (key "series", "list", 0), (key "sets", "list", 0), (key "showData", "bool", 0), (key "slices", "list", 0), (key "statements", "list", 0), (key "styles", "list", 0), (key "tasks", "list", 0), (key "unions", "list", 0), (key "v_axis", "list", 0), (key "values", "list", 0), (key "xAxis", "any", 0), (key "yAxis", "any", 0)]> { let summary = "chart data/style (pie/xy/quadrant/gantt/timeline/sankey/radar/treemap/journey/git/...)"; }
def TableAttr : StructAttr<"table", [(key "caption", "str", 0), (key "columns", "list", 0), (key "header", "bool", 0), (key "notes", "str", 0), (key "rows", "list", 0)]> { let summary = "table/grid/erd/strip/table-like UI data (columns/rows/cells/spans/styles)"; }
def UiAttr : StructAttr<"ui", [(key "kind", "str", 0), (key "tree", "list", 0)]> { let summary = "salt/wireframe UI mockup tree (fields/buttons/tabs/trees/scroll/scrollable)"; }
def BoardAttr : StructAttr<"board", [(key "columns", "list", 1)]> { let summary = "kanban/board columns/cards/actions"; }
def FormulaAttr : StructAttr<"formula", [(key "display", "bool", 0), (key "engine", "str", 0), (key "omml", "str", 0), (key "source", "str", 0)]> { let summary = "math/LaTeX/formula source and display mode"; }
def TextKindAttr : EnumAttr<"text_kind", ["json", "yaml", "ebnf", "regex", "creole", "hcl", "code", "markdown", "plain", "JSON", "YAML", "EBNF", "Regex", "HCL", "Creole", "Def", "DITAA", "JCCKit", "Project"], open = 1> { let summary = "text/structured content kind (json/yaml/ebnf/regex/creole/hcl/code/markdown/plain)"; }
def EffectAttr : StructAttr<"effect", [(key "blur", "str", 0), (key "reflection", "str", 0), (key "shadow", "str", 0), (key "text_bake", "str", 0)]> { let summary = "shadow/glow/reflection/blur/filter/mask effects + BakeRequired policy"; }
def HyperlinkAttr : StructAttr<"hyperlink", [(key "target", "str", 1), (key "text", "str", 0)]> { let summary = "hyperlink target (slide ref or URI) + label/anchor"; }
def ClipAttr : StructAttr<"clip", [(key "bounds", "str", 0), (key "shape", "str", 0)]> { let summary = "clip path/region and shape clip"; }
def PatternAttr : StructAttr<"pattern", [(key "kind", "str", 1)]> { let summary = "pattern/hatch/tile fill"; }
def LayerAttr : StructAttr<"layer", [(key "stack", "str", 0), (key "group", "str", 0), (key "role", "str", 0), (key "z", "i64", 0)]> { let summary = "per-primitive layer attribution; stack/group are id references into the LayerIR tree (weak symbol refs, no SSA operand edge); role is a soft fallback when no LayerIR tree exists"; }
def NoteAttr : Attr<"note"> { let summary = "speaker/annotator note and positioning"; }
def CategoryAttr : Attr<"category"> { let summary = "category/classifier/section/group label"; }
def TimingAttr : Attr<"timing"> { let summary = "timing diagram lanes/intervals/values/messages"; }
def PacketAttr : Attr<"packet"> { let summary = "packet/bitfield rows and width metadata"; }
def EbnfAttr : Attr<"ebnf"> { let summary = "EBNF rule/expression payload"; }
def RegexAttr : Attr<"regex"> { let summary = "regex railroad diagram payload"; }
def ArchitectureAttr : Attr<"architecture"> { let summary = "architecture/C4/deployment boundary/icon/technology metadata"; }
def EntityAttr : Attr<"entity"> { let summary = "ER/class entity fields/keys/types/relations"; }
def RequirementAttr : Attr<"requirement"> { let summary = "requirement id/text/risk/verifyMethod"; }
def GitGraphAttr : Attr<"gitgraph"> { let summary = "git graph commit/branch/tag/merge/cherry-pick metadata"; }
def JourneyAttr : Attr<"journey"> { let summary = "user journey task/score/actors metadata"; }
def TimelineAttr : Attr<"timeline"> { let summary = "timeline period/events/sections metadata"; }
def ScreenAttr : Attr<"screen"> { let summary = "UI screen/board/slide/canvas grouping metadata"; }
def AnnotationAttr : Attr<"annotation"> { let summary = "visual annotation/comment/badge/tag"; }
def TransitionAttr : StructAttr<"transition", [(key "duration", "f64", 0), (key "kind", "str", 0)]> { let summary = "slide transition semantic hint"; }

def QualifiedNameAttr : Attr<"qualified_name"> { let summary = "qualified name / namespace path"; }
def MultiplicityAttr : StructAttr<"multiplicity", [(key "lower", "i64", 0), (key "upper", "i64", 0)]> { let summary = "lower..upper multiplicity bounds"; }
def ExpressionAttr : StructAttr<"expression", [(key "kind", "str", 0), (key "source", "str", 0), (key "unit", "str", 0)]> { let summary = "expression/calculation/constraint source and evaluation metadata"; }
def VisibilityAttr : EnumAttr<"visibility", ["public", "protected", "private", "package"]> { let summary = "public/protected/private/package visibility"; }
def DirectionAttr : EnumAttr<"direction", ["in", "out", "inout"]> { let summary = "in/out/inout direction for ports/flows"; }
def UnitMeasureAttr : StructAttr<"unit_measure", [(key "dimension", "str", 0), (key "unit", "str", 0)]> { let summary = "measurement unit and unit dimension"; }
def RangeAttr : StructAttr<"range", [(key "expr", "str", 0), (key "lower", "str", 0), (key "unit", "str", 0), (key "upper", "str", 0)]> { let summary = "value/quantity range and oneOf/productOverParts expression metadata"; }
def ViewAttr : StructAttr<"view", [(key "filters", "list", 0), (key "kind", "str", 0)]> { let summary = "SysML view/diagram kind (BDD/IBD/state/activity/requirement/parametric/sequence/use_case/timing) and projection rules"; }
def ConnectionAttr : StructAttr<"connection", [(key "flow", "str", 0), (key "kind", "str", 0)]> { let summary = "connection/interface/flow/allocation endpoints, ports and payload"; }
def StateMachineAttr : StructAttr<"state_machine", [(key "final", "str", 0), (key "initial", "str", 0), (key "owner", "str", 0)]> { let summary = "state machine/transition entry/do/exit/trigger/guard/effect"; }

def OpmAttributesAttr : Attr<"opm_attributes"> { let summary = "OPM essence/affiliation/perseverance/valueType/statesOpen/duration"; }
def OpmStateMarkerAttr : Attr<"opm_state_marker"> { let summary = "OPM state markers (initial/final/default/successive/partial)"; }
def OpmLinkModifiersAttr : StructAttr<"opm_link_modifiers", [(key "condition", "str", 0), (key "probability", "str", 0)]> { let summary = "OPM link modifiers (card/label/blabel/prob/where/path/cond/evt/not/bi/logic/duration)"; }
def OpmDurationAttr : StructAttr<"opm_duration", [(key "max", "f64", 0), (key "min", "f64", 0), (key "nominal", "f64", 0), (key "unit", "str", 0)]> { let summary = "OPM duration bounds min/nominal/max/unit"; }
def OpmZoomAttr : StructAttr<"opm_zoom", [(key "in_zoom", "str", 0), (key "unfold", "str", 0)]> { let summary = "OPM OPD zoom/unfold/fold/visible configuration"; }
def OpmSentenceAttr : Attr<"opm_sentence"> { let summary = "OPM OPL sentence projection"; }

// Penrose attributes.
def PenroseDomainProgramAttr : StructAttr<"penrose_domain_program", [(key "functions", "list", 0), (key "predicates", "list", 0), (key "types", "list", 0)]> { let summary = "Penrose domain DSL: types/predicates/functions"; }
def PenroseSubstanceProgramAttr : StructAttr<"penrose_substance_program", [(key "autolabel", "str", 0), (key "declarations", "list", 0), (key "predicates", "list", 0)]> { let summary = "Penrose substance DSL: declarations/predicates/autolabel"; }
def PenroseStyleProgramAttr : StructAttr<"penrose_style_program", [(key "assignments", "list", 0), (key "canvas", "dict", 0), (key "namespace_assignments", "dict", 0), (key "namespaces", "list", 0), (key "raw", "str", 0), (key "selectors", "list", 0), (key "shape_kinds", "list", 0), (key "unsupported", "list", 0), (key "warnings", "list", 0)]> { let summary = "Penrose style DSL: canvas/forall/where/shape assignments"; }
def PenroseSelectorAttr : Attr<"penrose_selector"> { let summary = "Penrose style selector forall/where clause"; }
def PenroseBlockAttr : StructAttr<"penrose_block", [(key "assignments", "list", 0), (key "encourage", "list", 0), (key "ensure", "list", 0), (key "layer", "str", 0), (key "layers", "list", 0), (key "path_assignments", "list", 0), (key "shape_assignments", "list", 0), (key "unsupported", "list", 0), (key "warnings", "list", 0)]> { let summary = "Penrose style block: shape assignments/constraints/objectives/layering"; }
def PenroseOptimizationAttr : StructAttr<"penrose_optimization", [(key "constraints", "list", 0), (key "method", "str", 0), (key "objectives", "list", 0)]> { let summary = "Penrose ensure/encourage objective and optimizer state"; }
def PenroseVariationAttr : StructAttr<"penrose_variation", [(key "name", "str", 0), (key "seed", "i64", 0)]> { let summary = "Penrose deterministic variation seed/name"; }
def PenroseShapeAttr : StructAttr<"penrose_shape", [(key "center", "list", 0), (key "kind", "str", 0), (key "r", "f64", 0)]> { let summary = "Penrose rendered shape properties (circle/rectangle/path/equation/group/image)"; }
def PenroseLabelAttr : StructAttr<"penrose_label", [(key "A", "str", 0), (key "B", "str", 0), (key "fontSize", "str", 0), (key "kind", "str", 0), (key "string", "str", 0)], open = 1> { let summary = "Penrose equation/text label and LaTeX/MathJax metadata"; }

// PaperDraw attributes.
def PaperDrawKindAttr : EnumAttr<"paperdraw_kind", ["first-figure", "experiment", "table", "appendix"], open = 1> { let summary = "first-figure/experiment/table/appendix figure kind"; }
def PaperDrawPlanAttr : StructAttr<"paperdraw_plan", [(key "conclusion", "str", 0), (key "figure_type", "str", 0), (key "layout_width", "str", 0), (key "palette", "str", 0)]> { let summary = "experiment figure/table overall plan: conclusion/data/type/width/color"; }
def PaperDrawFigurePlanAttr : StructAttr<"paperdraw_figure_plan", [(key "colors", "str", 0), (key "composition", "str", 0), (key "content", "str", 0), (key "labels", "list", 0)]> { let summary = "single figure plan: content/composition/colors/labels"; }
def PaperDrawTablePlanAttr : StructAttr<"paperdraw_table_plan", [(key "caption", "str", 0), (key "columns", "list", 0), (key "notes", "str", 0), (key "rows", "list", 0)]> { let summary = "experiment table plan: columns/rows/caption/notes"; }
def PaperDrawReferenceAttr : StructAttr<"paperdraw_reference", [(key "paths", "list", 0), (key "standard", "str", 0)]> { let summary = "reference figure(s) and learned aesthetic standard"; }
def PaperDrawPreferenceAttr : StructAttr<"paperdraw_preference", [(key "avoid_ai_habits", "bool", 0), (key "colors", "list", 0), (key "density", "str", 0), (key "icons", "str", 0), (key "palette", "str", 0), (key "typefaces", "list", 0)]> { let summary = "aesthetic preferences: color/typeface/icons/density/anti-AI-habits"; }
def PaperDrawArtistVariantAttr : StructAttr<"paperdraw_artist_variant", [(key "model", "str", 0), (key "selected", "bool", 0), (key "variant", "str", 0)]> { let summary = "independent artist/model variant and selection status"; }
def PaperDrawProofreadAttr : StructAttr<"paperdraw_proofread", [(key "fact_errors", "list", 0), (key "technical_errors", "list", 0)]> { let summary = "fact/technical proofread findings and fixes"; }
def PaperDrawInstallAttr : StructAttr<"paperdraw_install", [(key "figure_env", "str", 0), (key "installed", "bool", 0), (key "target", "str", 0)]> { let summary = "LaTeX install target/source file/figure environment"; }
def PaperDrawLaTeXSourceAttr : StructAttr<"paperdraw_latex_source", [(key "figure_env", "str", 0), (key "file", "str", 0), (key "section", "str", 0)]> { let summary = "LaTeX paper/source excerpt and figure environment metadata"; }

// Unified pipeline attributes.
def PipelineStageAttr : Attr<"pipeline_stage"> { let summary = "pipeline stage: parse/normalize/lower/layout/layerize/materialize/render/package"; }
def FrontendAttr : StructAttr<"frontend", [(key "id", "str", 1), (key "aliases", "list", 0)]> { let summary = "frontend id and aliases"; }
def LoweringRuleAttr : StructAttr<"lowering_rule", [(key "name", "str", 1), (key "source", "str", 1), (key "target", "str", 1)]> { let summary = "named lowering pass with source and target dialects"; }
def PipelineOptionsAttr : StructAttr<"pipeline_options", [(key "deterministic", "bool", 1), (key "diagnostics", "str", 0)]> { let summary = "pipeline stage options: deterministic is mandatory, diagnostics policy (fail-closed)"; }
def AlgorithmAttr : AlgorithmRefAttr<"algorithm"> { let summary = "layout algorithm name registered in defs/algorithms.td (closed set, aliases accepted by schema_gen::algorithm)"; }
def BytesAttr : Attr<"bytes"> { let summary = "raw bytes payload (non-UTF-8 text, embedded media, opaque body); canonical text form bytes\"..\" (lowercase hex)"; }

// Layer management attributes.
def LayerStackAttr : StructAttr<"layer_stack", [(key "order", "str", 1), (key "default_visibility", "str", 0)]> { let summary = "layer stack order (comma-separated bottom-to-top) and default visibility"; }
def LayerGroupAttr : StructAttr<"layer_group", [(key "expanded", "bool", 0), (key "label", "str", 0)]> { let summary = "layer group tree metadata"; }
def LayerItemAttr : StructAttr<"layer_item", [(key "element", "str", 1), (key "kind", "str", 1)]> { let summary = "layer item binding to a DrawIR/diagram element (element id and op kind)"; }
def LayerRefAttr : StructAttr<"layer_ref", [(key "target", "str", 1), (key "instance", "str", 0)]> { let summary = "shared layer reference: target layer id and instance id"; }
def BlendAttr : StructAttr<"blend", [(key "mode", "str", 1), (key "opacity", "f64", 0)]> { let summary = "blend mode and opacity"; }
def LayerVisibilityAttr : StructAttr<"layer_visibility", [(key "visible", "bool", 0), (key "locked", "bool", 0), (key "printable", "bool", 0), (key "exportable", "bool", 0)]> { let summary = "visible/hidden/locked/printable/exportable flags"; }
def CompositingAttr : StructAttr<"compositing", [(key "isolation", "bool", 0), (key "clip", "str", 0), (key "mask", "str", 0), (key "alpha", "f64", 0)]> { let summary = "isolation, clip, mask and alpha compositing"; }
def LayerInheritanceAttr : StructAttr<"layer_inheritance", [(key "transform", "str", 0), (key "style", "str", 0), (key "clip", "str", 0)]> { let summary = "inherited transform/style/clip policy"; }
def LayerOrderAttr : StructAttr<"layer_order", [(key "kind", "str", 1), (key "target", "str", 0), (key "z", "i64", 0)]> { let summary = "explicit ordering constraint (kind: before/after/inside; target layer; z)"; }

// Shared argument fragments, composed with !con.  An op that has an id, a
// provenance, or an id-based container reference pulls the same fragment, so
// spelling and kind are defined exactly once (the id-ref family also encodes
// the ownership policy: child->parent is always an id weak reference).
class Fragment<dag d> { dag args = d; }
def arg_id          : Fragment<(ins StrAttr:$id)>;
def arg_page_id     : Fragment<(ins OptionalAttr<StrAttr>:$page_id)>;
def arg_parent_id   : Fragment<(ins OptionalAttr<StrAttr>:$parent_id)>;
def arg_owner_id    : Fragment<(ins OptionalAttr<StrAttr>:$owner_id)>;
def arg_document_id : Fragment<(ins OptionalAttr<StrAttr>:$document_id)>;
def arg_metadata    : Fragment<(ins OptionalAttr<MetadataAttr>:$metadata)>;
def arg_provenance  : Fragment<(ins OptionalAttr<ProvenanceAttr>:$provenance)>;
def arg_z           : Fragment<(ins OptionalAttr<I64Attr>:$z)>;
def arg_transform   : Fragment<(ins OptionalAttr<TransformAttr>:$transform)>;
def arg_clip        : Fragment<(ins OptionalAttr<ClipAttr>:$clip)>;
def arg_layer       : Fragment<(ins OptionalAttr<LayerAttr>:$layer)>;
def arg_fidelity    : Fragment<(ins OptionalAttr<FidelityAttr>:$fidelity)>;
