// Unified drawing pipeline: a frontend-agnostic lowering contract.
//
// Source dialects (DOT/Mermaid/PlantUML/D2/Penrose/PaperDraw/SysML/OPM) lower
// to DiagramIR, then LayoutIR, LayerIR and DrawIR.  Pipeline ops pin the
// stage boundaries, artifact types and deterministic options; they never
// bypass the normalized IR layers.

def PipelineDocumentOp : Op<PipelineDialect, "document", [Symbol]> {
  let arguments = (ins StrAttr:$id,
                       FrontendAttr:$frontend,
                       PipelineOptionsAttr:$options,
                       OptionalAttr<StageProvenanceAttr>:$provenance);
  let regions = (region AnyRegion:$stages);
  let results = (outs PipelineDocumentType:$result);
}

def PipelineStageOp : Op<PipelineDialect, "stage", [Terminator]> {
  let arguments = (ins StrAttr:$id,
                       PipelineStageAttr:$stage,
                       OptionalAttr<StageProvenanceAttr>:$provenance);
  let regions = (region AnyRegion:$body);
  let results = (outs PipelineStageType:$result);
}

def PipelineArtifactOp : Op<PipelineDialect, "artifact", [Pure]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$artifact_kind,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs PipelineArtifactType:$result);
}

def PipelineNormalizeOp : Op<PipelineDialect, "normalize", [Pure]> {
  let arguments = (ins Optional<AnyOf<[PipelineDocumentType, PipelineArtifactType, DiagramDocumentType, DiagramPageType, DiagramNodeType, DiagramEdgeType, DiagramClusterType, DiagramTextType, DiagramTableType, DiagramChartType, DiagramFormulaType, DiagramBoardType, DiagramUiType, DiagramExtensionType]>>:$source,
                       StrAttr:$id,
                       FrontendAttr:$frontend,
                       LoweringRuleAttr:$rule,
                       PipelineOptionsAttr:$options,
                       OptionalAttr<StageProvenanceAttr>:$provenance);
  let results = (outs PipelineArtifactType:$result);
}

def PipelineLowerOp : Op<PipelineDialect, "lower", [Pure]> {
  let arguments = (ins Optional<AnyOf<[PipelineArtifactType, DiagramDocumentType, DiagramPageType, DiagramNodeType, DiagramEdgeType, DiagramClusterType, DiagramTextType, DiagramTableType, DiagramChartType, DiagramFormulaType, DiagramBoardType, DiagramUiType, DiagramExtensionType, LayoutGraphType, LayoutNodeType, LayoutEdgeType, LayoutClusterType, LayoutPageType, LayoutItemType, DrawSceneType, DrawPageType, DrawGroupType, DrawShapeType, DrawPathType, DrawTextType, DrawImageType, DrawConnectorType, DrawTableType, DrawChartType, DrawFormulaType, DrawMediaType, DrawMetadataType]>>:$source,
                       StrAttr:$id,
                       LoweringRuleAttr:$rule,
                       PipelineOptionsAttr:$options,
                       OptionalAttr<StageProvenanceAttr>:$provenance);
  let results = (outs PipelineArtifactType:$result);
}

def PipelineLayoutOp : Op<PipelineDialect, "layout", [Geometry]> {
  let arguments = (ins Optional<AnyOf<[PipelineArtifactType, DiagramDocumentType, DiagramPageType, DiagramNodeType, DiagramEdgeType, DiagramClusterType, DiagramTextType, DiagramTableType, DiagramChartType, DiagramFormulaType, DiagramBoardType, DiagramUiType, DiagramExtensionType]>>:$source,
                       StrAttr:$id,
                       StrAttr:$engine,
                       StrAttr:$engine_version,
                       LayoutOptionsAttr:$options,
                       PipelineOptionsAttr:$pipeline_options,
                       OptionalAttr<StageProvenanceAttr>:$provenance);
  let results = (outs PipelineArtifactType:$result);
}

def PipelineLayerizeOp : Op<PipelineDialect, "layerize", [Scene]> {
  let arguments = (ins Optional<AnyOf<[PipelineArtifactType, DiagramPageType, DiagramNodeType, DiagramEdgeType, DiagramClusterType, LayoutGraphType, LayoutNodeType, LayoutEdgeType, LayoutClusterType, LayoutPageType, LayoutItemType, DrawSceneType, DrawPageType, DrawGroupType, DrawShapeType, DrawPathType, DrawTextType, DrawImageType, DrawConnectorType, DrawTableType, DrawChartType, DrawFormulaType, DrawMediaType, DrawMetadataType]>>:$source,
                       StrAttr:$id,
                       LayerStackAttr:$stack,
                       PipelineOptionsAttr:$options,
                       OptionalAttr<StageProvenanceAttr>:$provenance);
  let results = (outs PipelineLayerStackType:$result);
}

def PipelineMaterializeOp : Op<PipelineDialect, "materialize", [Scene]> {
  let arguments = (ins Optional<AnyOf<[PipelineArtifactType, PipelineLayerStackType, LayerStackType, LayerGroupType, LayerItemType, LayerRefType, DiagramPageType, LayoutGraphType, LayoutPageType, LayoutNodeType, LayoutEdgeType, LayoutClusterType, LayoutItemType]>>:$source,
                       StrAttr:$id,
                       PipelineOptionsAttr:$options,
                       OptionalAttr<StageProvenanceAttr>:$provenance);
  let results = (outs DrawSceneType:$result);
}

def PipelineRenderOp : Op<PipelineDialect, "render", [Effectful]> {
  let arguments = (ins Optional<AnyOf<[PipelineArtifactType, PipelineLayerStackType, DrawSceneType, DrawPageType, DrawGroupType, DrawShapeType, DrawPathType, DrawTextType, DrawImageType, DrawConnectorType, DrawTableType, DrawChartType, DrawFormulaType, DrawMediaType, DrawMetadataType]>>:$source,
                       StrAttr:$id,
                       StrAttr:$renderer,
                       StrAttr:$format,
                       OptionalAttr<FidelityAttr>:$fidelity,
                       PipelineOptionsAttr:$options,
                       OptionalAttr<StageProvenanceAttr>:$provenance);
  let results = (outs PipelineArtifactType:$result);
}

def PipelinePackageOp : Op<PipelineDialect, "package", [Effectful]> {
  let arguments = (ins Optional<AnyOf<[PipelineArtifactType, PipelineLayerStackType, DrawSceneType, DrawPageType, PptxDeckType, PptxSlideType]>>:$source,
                       StrAttr:$id,
                       StrAttr:$package_kind,
                       PipelineOptionsAttr:$options,
                       OptionalAttr<StageProvenanceAttr>:$provenance);
  let results = (outs PipelineArtifactType:$result);
}
