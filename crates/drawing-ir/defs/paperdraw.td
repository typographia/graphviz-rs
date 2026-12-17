// PaperDraw: research-paper figure/table planning/artist/proofread/install harness.

def PaperDrawDialect : Dialect<"paperdraw">;

def PaperDrawPlanOp : Op<PaperDrawDialect, "plan", [Planning]> {
  let arguments = (ins Optional<PaperDrawLaTeXSourceType>:$latex_source_operand,
                       StrAttr:$id,
                       PaperDrawPlanAttr:$plan,
                       OptionalAttr<PaperDrawLaTeXSourceAttr>:$latex_source,
                       OptionalAttr<PaperDrawPreferenceAttr>:$preferences,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let regions = (region AnyRegion:$body);
  let results = (outs PaperDrawPlanType:$result);
}

def PaperDrawFigureOp : Op<PaperDrawDialect, "figure", [Geometry]> {
  let arguments = (ins Optional<PaperDrawPlanType>:$plan,
                       StrAttr:$id,
                       PaperDrawKindAttr:$kind,
                       OptionalAttr<PaperDrawFigurePlanAttr>:$figure_plan,
                       OptionalAttr<PaperDrawReferenceAttr>:$reference,
                       OptionalAttr<PaperDrawPreferenceAttr>:$preferences,
                       OptionalAttr<PayloadAttr>:$content,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs PaperDrawFigureType:$result);
}

def PaperDrawTableOp : Op<PaperDrawDialect, "table", [Geometry]> {
  let arguments = (ins Optional<PaperDrawPlanType>:$plan,
                       StrAttr:$id,
                       PaperDrawKindAttr:$kind,
                       PaperDrawTablePlanAttr:$table_plan,
                       OptionalAttr<PaperDrawPreferenceAttr>:$preferences,
                       OptionalAttr<PayloadAttr>:$content,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs PaperDrawTableType:$result);
}

def PaperDrawArtistOp : Op<PaperDrawDialect, "artist", [Effectful]> {
  let arguments = (ins Optional<PaperDrawFigureType>:$figure,
                       Optional<PaperDrawTableType>:$table,
                       StrAttr:$id,
                       PaperDrawArtistVariantAttr:$variant,
                       OptionalAttr<PaperDrawPreferenceAttr>:$preferences,
                       OptionalAttr<PaperDrawReferenceAttr>:$reference);
  let results = (outs PaperDrawArtistType:$result);
}

def PaperDrawProofreadOp : Op<PaperDrawDialect, "proofread", [Effectful]> {
  let arguments = (ins Optional<PaperDrawFigureType>:$figure,
                       Optional<PaperDrawTableType>:$table,
                       StrAttr:$id,
                       PaperDrawProofreadAttr:$proofread);
  let results = (outs PaperDrawProofreadType:$result);
}

def PaperDrawInstallOp : Op<PaperDrawDialect, "install", [Effectful]> {
  let arguments = (ins Optional<PaperDrawFigureType>:$figure,
                       Optional<PaperDrawTableType>:$table,
                       StrAttr:$id,
                       PaperDrawInstallAttr:$install,
                       OptionalAttr<PaperDrawLaTeXSourceAttr>:$latex_source);
  let results = (outs PaperDrawInstallType:$result);
}

def PaperDrawReferenceOp : Op<PaperDrawDialect, "reference", [Pure]> {
  let arguments = (ins StrAttr:$id,
                       PaperDrawReferenceAttr:$reference,
                       OptionalAttr<PaperDrawPreferenceAttr>:$preferences);
  let results = (outs PaperDrawReferenceType:$result);
}

def PaperDrawPreferenceOp : Op<PaperDrawDialect, "preference", [Planning]> {
  let arguments = (ins StrAttr:$id,
                       PaperDrawPreferenceAttr:$preferences);
  let results = (outs PaperDrawPreferenceType:$result);
}

def PaperDrawLaTeXSourceOp : Op<PaperDrawDialect, "latex_source", [Pure]> {
  let arguments = (ins StrAttr:$id,
                       PaperDrawLaTeXSourceAttr:$latex_source,
                       OptionalAttr<StrAttr>:$content);
  let results = (outs PaperDrawLaTeXSourceType:$result);
}
