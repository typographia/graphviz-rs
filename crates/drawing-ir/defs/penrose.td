// Penrose: domain/substance/style trio with deterministic optimization.

def PenroseDomainDialect : Dialect<"penrose">;

def PenroseDomainOp : Op<PenroseDomainDialect, "domain", [Pure, Symbol]> {
  let arguments = (ins StrAttr:$id,
                       PenroseDomainProgramAttr:$program,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs PenroseDomainType:$result);
}

def PenroseSubstanceOp : Op<PenroseDomainDialect, "substance", [Pure, Symbol]> {
  let arguments = (ins Optional<PenroseDomainType>:$domain,
                       StrAttr:$id,
                       PenroseSubstanceProgramAttr:$program,
                       OptionalAttr<PenroseLabelAttr>:$labels,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs PenroseSubstanceType:$result);
}

def PenroseStyleOp : Op<PenroseDomainDialect, "style", [Geometry]> {
  let arguments = (ins Optional<PenroseSubstanceType>:$substance,
                       StrAttr:$id,
                       PenroseStyleProgramAttr:$program,
                       OptionalAttr<CanvasAttr>:$canvas,
                       OptionalAttr<PenroseVariationAttr>:$variation,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let regions = (region AnyRegion:$body);
  let results = (outs PenroseStyleType:$result);
}

def PenroseStyleRuleOp : Op<PenroseDomainDialect, "style_rule", [Geometry]> {
  let arguments = (ins Optional<PenroseStyleType>:$style,
                       StrAttr:$id,
                       PenroseSelectorAttr:$selector,
                       PenroseBlockAttr:$block);
  let results = (outs PenroseStyleType:$result);
}

def PenroseOptimizeOp : Op<PenroseDomainDialect, "optimize", [Effectful]> {
  let arguments = (ins Optional<PenroseStyleType>:$style,
                       StrAttr:$id,
                       PenroseOptimizationAttr:$optimization,
                       OptionalAttr<PenroseVariationAttr>:$variation);
  let results = (outs PenroseOptimizationType:$result);
}

def PenroseShapeOp : Op<PenroseDomainDialect, "shape", [Geometry]> {
  let arguments = (ins StrAttr:$id,
                       PenroseShapeAttr:$shape,
                       OptionalAttr<StyleAttr>:$style,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs PenroseShapeType:$result);
}

def PenroseLabelOp : Op<PenroseDomainDialect, "label", [Geometry]> {
  let arguments = (ins StrAttr:$id,
                       PenroseLabelAttr:$label,
                       OptionalAttr<PointAttr>:$center,
                       OptionalAttr<StyleAttr>:$style,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs PenroseLabelType:$result);
}

def PenroseRenderOp : Op<PenroseDomainDialect, "render", [Scene]> {
  let arguments = (ins Optional<PenroseOptimizationType>:$state,
                       StrAttr:$id,
                       OptionalAttr<CanvasAttr>:$canvas,
                       OptionalAttr<StrAttr>:$renderer,
                       OptionalAttr<MetadataAttr>:$metadata);
  let regions = (region AnyRegion:$body);
  let results = (outs DrawSceneType:$result);
}
