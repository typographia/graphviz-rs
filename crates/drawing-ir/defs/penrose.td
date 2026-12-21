// Penrose: domain/substance/style trio with deterministic optimization.

def PenroseDomainDialect : Dialect<"penrose">;

def PenroseDomainOp : Op<PenroseDomainDialect, "domain", [Pure, Symbol]> {
  let arguments = !con(arg_id.args, (ins PenroseDomainProgramAttr:$program), arg_provenance.args);
  let results = (outs PenroseDomainType:$result);
}

def PenroseSubstanceOp : Op<PenroseDomainDialect, "substance", [Pure, Symbol]> {
  let arguments = !con(
                       (ins Optional<PenroseDomainType>:$domain),
                       arg_id.args,
                       (ins PenroseSubstanceProgramAttr:$program,
                            OptionalAttr<PenroseLabelsAttr>:$labels),
                       arg_provenance.args);
  let results = (outs PenroseSubstanceType:$result);
}

def PenroseStyleOp : Op<PenroseDomainDialect, "style", [Geometry]> {
  let arguments = !con(
                       (ins Optional<PenroseSubstanceType>:$substance),
                       arg_id.args,
                       (ins PenroseStyleProgramAttr:$program,
                            OptionalAttr<CanvasAttr>:$canvas,
                            OptionalAttr<PenroseVariationAttr>:$variation),
                       arg_provenance.args);
  let regions = (region AnyRegion:$body);
  let results = (outs PenroseStyleType:$result);
}

def PenroseStyleRuleOp : Op<PenroseDomainDialect, "style_rule", [Geometry]> {
  let arguments = !con(
                       (ins Optional<PenroseStyleType>:$style),
                       arg_id.args,
                       (ins PenroseSelectorAttr:$selector,
                            PenroseBlockAttr:$block));
  let results = (outs PenroseStyleType:$result);
}

def PenroseOptimizeOp : Op<PenroseDomainDialect, "optimize", [Effectful]> {
  let arguments = !con(
                       (ins Optional<PenroseStyleType>:$style),
                       arg_id.args,
                       (ins PenroseOptimizationAttr:$optimization,
                            OptionalAttr<PenroseVariationAttr>:$variation));
  let results = (outs PenroseOptimizationType:$result);
}

def PenroseShapeOp : Op<PenroseDomainDialect, "shape", [Geometry]> {
  let arguments = !con(
                       arg_id.args,
                       (ins PenroseShapeAttr:$shape,
                            OptionalAttr<StyleAttr>:$style),
                       arg_transform.args,
                       arg_z.args,
                       arg_metadata.args);
  let results = (outs PenroseShapeType:$result);
}

def PenroseLabelOp : Op<PenroseDomainDialect, "label", [Geometry]> {
  let arguments = !con(
                       arg_id.args,
                       (ins PenroseLabelAttr:$label,
                            OptionalAttr<PointAttr>:$center,
                            OptionalAttr<StyleAttr>:$style),
                       arg_metadata.args);
  let results = (outs PenroseLabelType:$result);
}

def PenroseRenderOp : Op<PenroseDomainDialect, "render", [Scene]> {
  let arguments = !con(
                       (ins Optional<PenroseOptimizationType>:$state),
                       arg_id.args,
                       (ins OptionalAttr<CanvasAttr>:$canvas,
                            OptionalAttr<StrAttr>:$renderer),
                       arg_metadata.args);
  let regions = (region AnyRegion:$body);
  let results = (outs DrawSceneType:$result);
}
