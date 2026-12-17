// Unified drawing pipeline: a frontend-agnostic lowering contract.
//
// Source dialects (DOT/Mermaid/PlantUML/D2/Penrose/PaperDraw/SysML/OPM) lower
// to DiagramIR, then LayoutIR, LayerIR and DrawIR.  Pipeline ops pin the
// stage boundaries, artifact types and deterministic options; they never
// bypass the normalized IR layers.

// Stage source types: which IR families each stage accepts (package reuses the render set).
def PipelineNormalizeSourceTypes : TypeGroup<!listconcat([PipelineDocumentType, PipelineArtifactType], DiagramContentTypes.types)>;
def PipelineLowerSourceTypes : TypeGroup<!listconcat([PipelineArtifactType], DiagramContentTypes.types, LayoutContentTypes.types, DrawContentTypes.types)>;
def PipelineLayoutSourceTypes : TypeGroup<!listconcat([PipelineArtifactType], DiagramContentTypes.types)>;
def PipelineLayerizeSourceTypes : TypeGroup<!listconcat([PipelineArtifactType], DiagramContentTypes.types, LayoutContentTypes.types, DrawContentTypes.types)>;
def PipelineMaterializeSourceTypes : TypeGroup<!listconcat([PipelineArtifactType, PipelineLayerStackType], LayerContentTypes.types, LayoutContentTypes.types)>;
def PipelineRenderSourceTypes : TypeGroup<!listconcat([PipelineArtifactType, PipelineLayerStackType], DrawContentTypes.types, PptxPackageTypes.types)>;

def PipelineDocumentOp : Op<PipelineDialect, "document", [Symbol]> {
  let arguments = !con(
                       arg_id.args,
                       (ins FrontendAttr:$frontend,
                            PipelineOptionsAttr:$options),
                       arg_provenance.args);
  let regions = (region AnyRegion:$stages);
  let results = (outs PipelineDocumentType:$result);
}

def PipelineStageOp : Op<PipelineDialect, "stage", [Terminator]> {
  let arguments = !con(arg_id.args, (ins PipelineStageAttr:$stage), arg_provenance.args);
  let regions = (region AnyRegion:$body);
  let results = (outs PipelineStageType:$result);
}

def ArtifactKindAttr : EnumAttr<"pipeline.artifact.artifact_kind", ["parse", "normalize", "lower", "layout", "layerize", "materialize", "render", "package"], open = 1> {
  let summary = "producing pipeline stage (open)";
}

def PipelineArtifactOp : Op<PipelineDialect, "artifact", [Pure]> {
  let arguments = !con(
                       arg_id.args,
                       (ins ArtifactKindAttr:$artifact_kind,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let results = (outs PipelineArtifactType:$result);
}

def PipelineNormalizeOp : Op<PipelineDialect, "normalize", [Pure]> {
  let arguments = !con(
                       (ins Optional<AnyOf<PipelineNormalizeSourceTypes.types>>:$source),
                       arg_id.args,
                       (ins FrontendAttr:$frontend,
                            LoweringRuleAttr:$rule,
                            PipelineOptionsAttr:$options),
                       arg_provenance.args);
  let results = (outs PipelineArtifactType:$result);
}

def PipelineLowerOp : Op<PipelineDialect, "lower", [Pure]> {
  let arguments = !con(
                       (ins Optional<AnyOf<PipelineLowerSourceTypes.types>>:$source),
                       arg_id.args,
                       (ins LoweringRuleAttr:$rule,
                            PipelineOptionsAttr:$options),
                       arg_provenance.args);
  let results = (outs PipelineArtifactType:$result);
}

def PipelineLayoutOp : Op<PipelineDialect, "layout", [Geometry]> {
  let arguments = !con(
                       (ins Optional<AnyOf<PipelineLayoutSourceTypes.types>>:$source),
                       arg_id.args,
                       (ins AlgorithmAttr:$engine,
                            StrAttr:$engine_version,
                            LayoutOptionsAttr:$options,
                            PipelineOptionsAttr:$pipeline_options),
                       arg_provenance.args);
  let results = (outs PipelineArtifactType:$result);
}

def PipelineLayerizeOp : Op<PipelineDialect, "layerize", [Scene]> {
  let arguments = !con(
                       (ins Optional<AnyOf<PipelineLayerizeSourceTypes.types>>:$source),
                       arg_id.args,
                       (ins LayerStackAttr:$stack,
                            PipelineOptionsAttr:$options),
                       arg_provenance.args);
  let results = (outs PipelineLayerStackType:$result);
}

def PipelineMaterializeOp : Op<PipelineDialect, "materialize", [Scene]> {
  let arguments = !con(
                       (ins Optional<AnyOf<PipelineMaterializeSourceTypes.types>>:$source),
                       arg_id.args,
                       (ins PipelineOptionsAttr:$options),
                       arg_provenance.args);
  let results = (outs DrawSceneType:$result);
}

def PipelineRenderOp : Op<PipelineDialect, "render", [Effectful]> {
  let arguments = !con(
                       (ins Optional<AnyOf<PipelineRenderSourceTypes.types>>:$source),
                       arg_id.args,
                       (ins StrAttr:$renderer,
                            StrAttr:$format),
                       arg_fidelity.args,
                       (ins PipelineOptionsAttr:$options),
                       arg_provenance.args);
  let results = (outs PipelineArtifactType:$result);
}

def PipelinePackageOp : Op<PipelineDialect, "package", [Effectful]> {
  let arguments = !con(
                       (ins Optional<AnyOf<PipelineRenderSourceTypes.types>>:$source),
                       arg_id.args,
                       (ins PackageKindAttr:$package_kind,
                            PipelineOptionsAttr:$options),
                       arg_provenance.args);
  let results = (outs PipelineArtifactType:$result);
}
