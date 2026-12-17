// DiagramIR / GraphIR: semantic drawing model produced by frontends.
// Frontends: DOT/GV, Mermaid, PlantUML, D2, PPTX/DrawingML import, etc.

def DiagramDocumentOp : Op<DiagramDialect, "document", [Symbol]> {
  let arguments = (ins StrAttr:$kind,
                       OptionalAttr<StrAttr>:$name,
                       OptionalAttr<StrAttr>:$source_frontend,
                       OptionalAttr<ProvenanceAttr>:$provenance,
                       OptionalAttr<CanvasAttr>:$canvas);
  let regions = (region AnyRegion:$body);
  let results = (outs DiagramDocumentType:$result);
}

def DiagramPageOp : Op<DiagramDialect, "page", [Geometry]> {
  let arguments = (ins Optional<DiagramDocumentType>:$document,
                       StrAttr:$id,
                       OptionalAttr<CanvasAttr>:$canvas,
                       OptionalAttr<StrAttr>:$theme_ref,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramPageType:$result);
}

def DiagramClusterOp : Op<DiagramDialect, "cluster", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$page,
                       StrAttr:$id,
                       OptionalAttr<StrAttr>:$parent_id,
                       OptionalAttr<StrAttr>:$label,
                       OptionalAttr<ElementKindAttr>:$cluster_kind,
                       OptionalAttr<FragmentAttr>:$fragment,
                       OptionalAttr<PayloadAttr>:$body,
                       OptionalAttr<ScreenAttr>:$screen,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<LayoutOptionsAttr>:$layout_options,
                       OptionalAttr<StyleAttr>:$style,
                       OptionalAttr<GeometryAttr>:$geometry_hint,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramClusterType:$result);
}

def DiagramNodeOp : Op<DiagramDialect, "node", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$page,
                       Optional<DiagramClusterType>:$parent,
                       StrAttr:$id,
                       OptionalAttr<StrAttr>:$parent_id,
                       OptionalAttr<StrAttr>:$label,
                       OptionalAttr<SizeAttr>:$size,
                       OptionalAttr<GeometryAttr>:$geometry,
                       OptionalAttr<StrAttr>:$shape,
                       OptionalAttr<ElementKindAttr>:$element_kind,
                       OptionalAttr<PayloadAttr>:$body,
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
                       OptionalAttr<ScreenAttr>:$screen,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<PortAttr>:$ports,
                       OptionalAttr<StyleAttr>:$style,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<StrAttr>:$semantic_role,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramNodeType:$result);
}

def DiagramEdgeOp : Op<DiagramDialect, "edge", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$page,
                       Optional<AnyOf<[DiagramNodeType, DiagramExtensionType, DiagramTextType, DiagramTableType, DiagramChartType, DiagramFormulaType, DiagramBoardType, DiagramUiType]>>:$tail,
                       Optional<AnyOf<[DiagramNodeType, DiagramExtensionType, DiagramTextType, DiagramTableType, DiagramChartType, DiagramFormulaType, DiagramBoardType, DiagramUiType]>>:$head,
                       StrAttr:$id,
                       OptionalAttr<StrAttr>:$source_id,
                       OptionalAttr<StrAttr>:$target_id,
                       OptionalAttr<StrAttr>:$name,
                       OptionalAttr<StrAttr>:$source_port,
                       OptionalAttr<StrAttr>:$target_port,
                       OptionalAttr<StrAttr>:$label,
                       OptionalAttr<StrAttr>:$style,
                       OptionalAttr<ElementKindAttr>:$edge_kind,
                       OptionalAttr<RelationKindAttr>:$relation_kind,
                       OptionalAttr<PayloadAttr>:$body,
                       OptionalAttr<SequenceAttr>:$sequence,
                       OptionalAttr<StateAttr>:$state,
                       OptionalAttr<ActivityAttr>:$activity,
                       OptionalAttr<SequenceAttr>:$sequence_style,
                       OptionalAttr<CategoryAttr>:$category,
                       OptionalAttr<AnnotationAttr>:$annotation,
                       OptionalAttr<ConstraintAttr>:$constraints,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramEdgeType:$result);
}

def DiagramExtensionOp : Op<DiagramDialect, "extension", [Geometry]> {
  let arguments = (ins StrAttr:$kind,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramExtensionType:$result);
}

// Non-graph content families used by Mermaid/PlantUML/D2/DrawingML import.
def DiagramTextOp : Op<DiagramDialect, "text", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$page,
                       StrAttr:$id,
                       TextKindAttr:$text_kind,
                       StrAttr:$content,
                       OptionalAttr<StrAttr>:$language,
                       OptionalAttr<StrAttr>:$style,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramTextType:$result);
}

def DiagramChartOp : Op<DiagramDialect, "chart", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$page,
                       StrAttr:$id,
                       StrAttr:$chart_kind,
                       ChartAttr:$chart,
                       OptionalAttr<StrAttr>:$title,
                       OptionalAttr<StrAttr>:$style,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramChartType:$result);
}

def DiagramTableOp : Op<DiagramDialect, "table", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$page,
                       StrAttr:$id,
                       TableAttr:$table,
                       OptionalAttr<ElementKindAttr>:$table_kind,
                       OptionalAttr<StrAttr>:$style,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramTableType:$result);
}

def DiagramFormulaOp : Op<DiagramDialect, "formula", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$page,
                       StrAttr:$id,
                       FormulaAttr:$formula,
                       OptionalAttr<StrAttr>:$style,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramFormulaType:$result);
}

def DiagramBoardOp : Op<DiagramDialect, "board", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$page,
                       StrAttr:$id,
                       BoardAttr:$board,
                       OptionalAttr<StrAttr>:$style,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramBoardType:$result);
}

def DiagramUiOp : Op<DiagramDialect, "ui", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$page,
                       StrAttr:$id,
                       UiAttr:$ui,
                       OptionalAttr<StrAttr>:$style,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs DiagramUiType:$result);
}
