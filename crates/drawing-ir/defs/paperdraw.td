// PaperDraw: research-paper figure/table planning/artist/proofread/install harness.

def PaperDrawDialect : Dialect<"paperdraw">;

def PaperDrawPlanOp : Op<PaperDrawDialect, "plan", [Planning]> {
  let arguments = !con(
                       (ins Optional<PaperDrawLaTeXSourceType>:$latex_source_operand),
                       arg_id.args,
                       (ins PaperDrawPlanAttr:$plan,
                            OptionalAttr<PaperDrawLaTeXSourceAttr>:$latex_source,
                            OptionalAttr<PaperDrawPreferenceAttr>:$preferences),
                       arg_provenance.args);
  let regions = (region AnyRegion:$body);
  let results = (outs PaperDrawPlanType:$result);
}

def PaperDrawFigureOp : Op<PaperDrawDialect, "figure", [Geometry]> {
  let arguments = !con(
                       (ins Optional<PaperDrawPlanType>:$plan),
                       arg_id.args,
                       (ins PaperDrawKindAttr:$kind,
                            OptionalAttr<PaperDrawFigurePlanAttr>:$figure_plan,
                            OptionalAttr<PaperDrawReferenceAttr>:$reference,
                            OptionalAttr<PaperDrawPreferenceAttr>:$preferences,
                            OptionalAttr<PayloadAttr>:$content),
                       arg_provenance.args);
  let results = (outs PaperDrawFigureType:$result);
}

def PaperDrawTableOp : Op<PaperDrawDialect, "table", [Geometry]> {
  let arguments = !con(
                       (ins Optional<PaperDrawPlanType>:$plan),
                       arg_id.args,
                       (ins PaperDrawKindAttr:$kind,
                            PaperDrawTablePlanAttr:$table_plan,
                            OptionalAttr<PaperDrawPreferenceAttr>:$preferences,
                            OptionalAttr<PayloadAttr>:$content),
                       arg_provenance.args);
  let results = (outs PaperDrawTableType:$result);
}

def PaperDrawArtistOp : Op<PaperDrawDialect, "artist", [Effectful]> {
  let arguments = !con(
                       (ins Optional<PaperDrawFigureType>:$figure,
                            Optional<PaperDrawTableType>:$table),
                       arg_id.args,
                       (ins PaperDrawArtistVariantAttr:$variant,
                            OptionalAttr<PaperDrawPreferenceAttr>:$preferences,
                            OptionalAttr<PaperDrawReferenceAttr>:$reference));
  let results = (outs PaperDrawArtistType:$result);
}

def PaperDrawProofreadOp : Op<PaperDrawDialect, "proofread", [Effectful]> {
  let arguments = !con(
                       (ins Optional<PaperDrawFigureType>:$figure,
                            Optional<PaperDrawTableType>:$table),
                       arg_id.args,
                       (ins PaperDrawProofreadAttr:$proofread));
  let results = (outs PaperDrawProofreadType:$result);
}

def PaperDrawInstallOp : Op<PaperDrawDialect, "install", [Effectful]> {
  let arguments = !con(
                       (ins Optional<PaperDrawFigureType>:$figure,
                            Optional<PaperDrawTableType>:$table),
                       arg_id.args,
                       (ins PaperDrawInstallAttr:$install,
                            OptionalAttr<PaperDrawLaTeXSourceAttr>:$latex_source));
  let results = (outs PaperDrawInstallType:$result);
}

def PaperDrawReferenceOp : Op<PaperDrawDialect, "reference", [Pure]> {
  let arguments = !con(
                       arg_id.args,
                       (ins PaperDrawReferenceAttr:$reference,
                            OptionalAttr<PaperDrawPreferenceAttr>:$preferences));
  let results = (outs PaperDrawReferenceType:$result);
}

def PaperDrawPreferenceOp : Op<PaperDrawDialect, "preference", [Planning]> {
  let arguments = !con(arg_id.args, (ins PaperDrawPreferenceAttr:$preferences));
  let results = (outs PaperDrawPreferenceType:$result);
}

def PaperDrawLaTeXSourceOp : Op<PaperDrawDialect, "latex_source", [Pure]> {
  let arguments = !con(
                       arg_id.args,
                       (ins PaperDrawLaTeXSourceAttr:$latex_source,
                            OptionalAttr<StrAttr>:$content));
  let results = (outs PaperDrawLaTeXSourceType:$result);
}
