// DiagramIR / GraphIR: semantic drawing model produced by frontends.
// Frontends: DOT/GV, Mermaid, PlantUML, D2, PPTX/DrawingML import, etc.

def DocumentKindAttr : EnumAttr<"diagram.document.kind", ["dot", "d2", "mermaid", "plantuml", "paperdraw", "textusm", "generic"]> {
  let summary = "source notation of a diagram document (frontend id; open)";
}

def DiagramDocumentOp : Op<DiagramDialect, "document", [Symbol]> {
  let arguments = !con(
                       (ins DocumentKindAttr:$kind,
                            OptionalAttr<StrAttr>:$name,
                            OptionalAttr<StrAttr>:$source_frontend),
                       arg_provenance.args,
                       (ins OptionalAttr<CanvasAttr>:$canvas));
  let regions = (region AnyRegion:$body);
  let results = (outs DiagramDocumentType:$result);
}

def DiagramPageOp : Op<DiagramDialect, "page", [Geometry], [IdentifiedOp, GeometricOp]> {
  let arguments = !con(
                       arg_document_id.args,
                       arg_id.args,
                       (ins OptionalAttr<CanvasAttr>:$canvas,
                            OptionalAttr<StrAttr>:$theme_ref),
                       arg_provenance.args);
  let results = (outs DiagramPageType:$result);
  let hasVerifier = 1;
}

def DiagramClusterOp : Op<DiagramDialect, "cluster", [Geometry], [IdentifiedOp, ElementOp, GeometricOp]> {
  let arguments = !con(
                       arg_page_id.args,
                       arg_id.args,
                       arg_parent_id.args,
                       (ins OptionalAttr<StrAttr>:$label,
                            OptionalAttr<ElementKindAttr>:$cluster_kind,
                            OptionalAttr<FragmentAttr>:$fragment,
                            OptionalAttr<PayloadAttr>:$body,
                            OptionalAttr<DotGraphAttr>:$dot_graph,
                            OptionalAttr<D2ClusterAttr>:$d2_cluster,
                            OptionalAttr<TextusmAttr>:$textusm,
                            OptionalAttr<PlantumlAttr>:$plantuml,
                            OptionalAttr<MermaidAttr>:$mermaid,
                            OptionalAttr<ScreenAttr>:$screen),
                       arg_layer.args,
                       (ins OptionalAttr<LayoutOptionsAttr>:$layout_options,
                            OptionalAttr<StyleAttr>:$style,
                            OptionalAttr<GeometryAttr>:$geometry_hint),
                       arg_provenance.args);
  let results = (outs DiagramClusterType:$result);
  let hasVerifier = 1;
}

def DiagramNodeOp : Op<DiagramDialect, "node", [Geometry], [IdentifiedOp, ElementOp, GeometricOp]> {
  let arguments = !con(
                       arg_page_id.args,
                       arg_id.args,
                       arg_parent_id.args,
                       (ins OptionalAttr<StrAttr>:$label,
                            OptionalAttr<SizeAttr>:$size,
                            OptionalAttr<GeometryAttr>:$geometry,
                            OptionalAttr<StrAttr>:$shape,
                            OptionalAttr<ElementKindAttr>:$element_kind,
                            OptionalAttr<PayloadAttr>:$body,
                            OptionalAttr<DotNodeAttr>:$dot_node,
                            OptionalAttr<D2NodeAttr>:$d2_node,
                            OptionalAttr<TextusmAttr>:$textusm,
                            OptionalAttr<PlantumlAttr>:$plantuml,
                            OptionalAttr<MermaidAttr>:$mermaid,
                            OptionalAttr<StrAttr>:$icon,
                            OptionalAttr<SequenceAttr>:$sequence,
                            OptionalAttr<ActivityAttr>:$activity,
                            OptionalAttr<StateAttr>:$state,
                            OptionalAttr<ClassMemberAttr>:$member,
                            OptionalAttr<EntityAttr>:$entity,
                            OptionalAttr<ArchitectureAttr>:$architecture,
                            OptionalAttr<TimingAttr>:$timing,
                            OptionalAttr<RequirementAttr>:$requirement,
                            OptionalAttr<GitGraphAttr>:$gitgraph,
                            OptionalAttr<JourneyAttr>:$journey,
                            OptionalAttr<TimelineAttr>:$timeline,
                            OptionalAttr<PacketAttr>:$packet,
                            OptionalAttr<EbnfAttr>:$ebnf,
                            OptionalAttr<RegexAttr>:$regex,
                            OptionalAttr<NoteAttr>:$note,
                            OptionalAttr<AnnotationAttr>:$annotation,
                            OptionalAttr<CategoryAttr>:$category,
                            OptionalAttr<ScreenAttr>:$screen),
                       arg_layer.args,
                       (ins OptionalAttr<PortAttr>:$ports,
                            OptionalAttr<StyleAttr>:$style),
                       arg_metadata.args,
                       (ins OptionalAttr<StrAttr>:$semantic_role),
                       arg_provenance.args);
  let results = (outs DiagramNodeType:$result);
  let hasVerifier = 1;
}

def DiagramEdgeOp : Op<DiagramDialect, "edge", [Geometry], [IdentifiedOp, ElementOp, GeometricOp]> {
  let arguments = !con(
                       arg_page_id.args,
                       (ins AnyOf<DiagramEdgeEndpointTypes.types>:$tail,
                            AnyOf<DiagramEdgeEndpointTypes.types>:$head),
                       arg_id.args,
                       (ins OptionalAttr<StrAttr>:$name,
                            OptionalAttr<StrAttr>:$source_port,
                            OptionalAttr<StrAttr>:$target_port,
                            OptionalAttr<StrAttr>:$label,
                            OptionalAttr<StrAttr>:$style,
                            OptionalAttr<StrAttr>:$source_multiplicity,
                            OptionalAttr<StrAttr>:$target_multiplicity,
                            OptionalAttr<StrAttr>:$fragment_id,
                            OptionalAttr<ElementKindAttr>:$edge_kind,
                            OptionalAttr<RelationKindAttr>:$relation_kind,
                            OptionalAttr<PayloadAttr>:$body,
                            OptionalAttr<DotEdgeAttr>:$dot_edge,
                            OptionalAttr<D2EdgeAttr>:$d2_edge,
                            OptionalAttr<TextusmAttr>:$textusm,
                            OptionalAttr<PlantumlAttr>:$plantuml,
                            OptionalAttr<MermaidAttr>:$mermaid,
                            OptionalAttr<SequenceAttr>:$sequence,
                            OptionalAttr<StateAttr>:$state,
                            OptionalAttr<ActivityAttr>:$activity,
                            OptionalAttr<SequenceAttr>:$sequence_style,
                            OptionalAttr<CategoryAttr>:$category,
                            OptionalAttr<AnnotationAttr>:$annotation,
                            OptionalAttr<ConstraintAttr>:$constraints),
                       arg_metadata.args,
                       arg_provenance.args);
  let results = (outs DiagramEdgeType:$result);
  let hasVerifier = 1;
}

def ExtensionKindAttr : EnumAttr<"diagram.extension.kind", ["d2.class", "d2.image", "d2.metadata", "d2.sequence", "d2.sql_table", "mermaid.architecture", "mermaid.block", "mermaid.c4", "mermaid.class", "mermaid.er", "mermaid.flowchart", "mermaid.gantt", "mermaid.gitgraph", "mermaid.info", "mermaid.ishikawa", "mermaid.journey", "mermaid.kanban", "mermaid.mindmap", "mermaid.packet", "mermaid.pie", "mermaid.quadrant", "mermaid.radar", "mermaid.requirement", "mermaid.sankey", "mermaid.sequence", "mermaid.state", "mermaid.timeline", "mermaid.treemap", "mermaid.venn", "mermaid.wardley", "mermaid.xychart", "mermaid.zenuml", "plantuml.activity", "plantuml.archimate", "plantuml.board", "plantuml.bpm", "plantuml.chart", "plantuml.chronology", "plantuml.class", "plantuml.component", "plantuml.creole", "plantuml.def", "plantuml.ditaa", "plantuml.dot", "plantuml.ebnf", "plantuml.erd", "plantuml.files", "plantuml.flow", "plantuml.gantt", "plantuml.git", "plantuml.hcl", "plantuml.jcckit", "plantuml.json", "plantuml.latex", "plantuml.math", "plantuml.metadata", "plantuml.mindmap", "plantuml.nwdiag", "plantuml.object", "plantuml.packet", "plantuml.pie", "plantuml.project", "plantuml.regex", "plantuml.salt", "plantuml.sequence", "plantuml.sequence.divider", "plantuml.state", "plantuml.state.concurrent", "plantuml.timing", "plantuml.usecase", "plantuml.wbs", "plantuml.wire", "plantuml.yaml", "textusm.er", "textusm.freeform", "textusm.kanban", "textusm.mindmap", "textusm.sequence", "textusm.table", "textusm.userstorymap"]> {
  let summary = "frontend-specific extension kind (open)";
}

def DiagramExtensionOp : Op<DiagramDialect, "extension", [Geometry]> {
  let arguments = !con(
      (ins ExtensionKindAttr:$kind,
           OptionalAttr<PayloadAttr>:$payload,
           OptionalAttr<D2ExtensionAttr>:$d2_extension,
           OptionalAttr<MermaidAttr>:$mermaid),
      arg_provenance.args);
  let results = (outs DiagramExtensionType:$result);
}

// Non-graph content families used by Mermaid/PlantUML/D2/DrawingML import.
def DiagramTextOp : Op<DiagramDialect, "text", [Geometry], [IdentifiedOp]> {
  let arguments = !con(
                       arg_page_id.args,
                       arg_id.args,
                       (ins TextKindAttr:$text_kind,
                            StrAttr:$content,
                            OptionalAttr<StrAttr>:$language,
                            OptionalAttr<StrAttr>:$style),
                       arg_metadata.args,
                       arg_provenance.args);
  let results = (outs DiagramTextType:$result);
  let hasVerifier = 1;
}

def ChartKindAttr : EnumAttr<"diagram.chart.chart_kind", ["pie", "xy", "quadrant", "gantt", "timeline", "sankey", "radar", "treemap", "journey", "git", "bar", "Chronology", "Chart", "Pie", "venn", "ishikawa", "wardley"]> {
  let summary = "chart kind (open)";
}

def DiagramChartOp : Op<DiagramDialect, "chart", [Geometry], [IdentifiedOp]> {
  let arguments = !con(
                       arg_page_id.args,
                       arg_id.args,
                       (ins ChartKindAttr:$chart_kind,
                            ChartAttr:$chart,
                            OptionalAttr<StrAttr>:$title,
                            OptionalAttr<StrAttr>:$style),
                       arg_metadata.args,
                       arg_provenance.args);
  let results = (outs DiagramChartType:$result);
  let hasVerifier = 1;
}

def DiagramTableOp : Op<DiagramDialect, "table", [Geometry], [IdentifiedOp]> {
  let arguments = !con(
                       arg_page_id.args,
                       arg_id.args,
                       (ins TableAttr:$table,
                            OptionalAttr<ElementKindAttr>:$table_kind,
                            OptionalAttr<StrAttr>:$style),
                       arg_metadata.args,
                       arg_provenance.args);
  let results = (outs DiagramTableType:$result);
  let hasVerifier = 1;
}

def DiagramFormulaOp : Op<DiagramDialect, "formula", [Geometry], [IdentifiedOp]> {
  let arguments = !con(
                       arg_page_id.args,
                       arg_id.args,
                       (ins FormulaAttr:$formula,
                            OptionalAttr<StrAttr>:$style),
                       arg_metadata.args,
                       arg_provenance.args);
  let results = (outs DiagramFormulaType:$result);
  let hasVerifier = 1;
}

def DiagramBoardOp : Op<DiagramDialect, "board", [Geometry], [IdentifiedOp]> {
  let arguments = !con(
                       arg_page_id.args,
                       arg_id.args,
                       (ins BoardAttr:$board,
                            OptionalAttr<StrAttr>:$style),
                       arg_metadata.args,
                       arg_provenance.args);
  let results = (outs DiagramBoardType:$result);
  let hasVerifier = 1;
}

def DiagramUiOp : Op<DiagramDialect, "ui", [Geometry], [IdentifiedOp]> {
  let arguments = !con(
                       arg_page_id.args,
                       arg_id.args,
                       (ins UiAttr:$ui,
                            OptionalAttr<StrAttr>:$style),
                       arg_metadata.args,
                       arg_provenance.args);
  let results = (outs DiagramUiType:$result);
  let hasVerifier = 1;
}
