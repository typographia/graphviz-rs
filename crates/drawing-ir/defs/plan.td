// PlanIR: optional presentation/document planning layer (ppt-master design_spec/spec_lock projection).
// It carries semantic intent, anchors, bindings and page obligations, never geometry.

def PlanDeckOp : Op<PlanDialect, "deck", [Planning, Symbol]> {
  let arguments = (ins StrAttr:$title,
                       StrAttr:$canvas,
                       StrAttr:$primary_language,
                       I64Attr:$page_count,
                       OptionalAttr<StrAttr>:$reading_mode,
                       OptionalAttr<StrAttr>:$generation_mode,
                       OptionalAttr<StrAttr>:$content_strategy,
                       OptionalAttr<StrAttr>:$design_style,
                       OptionalAttr<ThemeAttr>:$theme,
                       OptionalAttr<TypographyAttr>:$typography);
  let regions = (region AnyRegion:$body);
  let results = (outs PlanDeckType:$result);
}

def PlanSlideOp : Op<PlanDialect, "slide", [Planning, Symbol]> {
  let arguments = !con(
                       arg_id.args,
                       (ins I64Attr:$index,
                            OptionalAttr<StrAttr>:$page_role,
                            OptionalAttr<StrAttr>:$title,
                            OptionalAttr<StrAttr>:$audience_move,
                            OptionalAttr<StrAttr>:$core_message,
                            OptionalAttr<StrAttr>:$content,
                            OptionalAttr<RelationshipsAttr>:$relationships,
                            OptionalAttr<StrAttr>:$composition,
                            OptionalAttr<StrAttr>:$visualization,
                            OptionalAttr<StrAttr>:$images,
                            OptionalAttr<StrAttr>:$motion_suggestion,
                            OptionalAttr<StrAttr>:$hyperlinks,
                            OptionalAttr<StrAttr>:$fact_ids,
                            OptionalAttr<StrAttr>:$data_class,
                            OptionalAttr<StrAttr>:$speaker_notes));
}

def PlanThemeOp : Op<PlanDialect, "theme", [Planning]> {
  let arguments = (ins StrAttr:$mode,
                       StrAttr:$visual_style,
                       OptionalAttr<StrAttr>:$tone,
                       ThemeAttr:$theme,
                       TypographyAttr:$typography,
                       OptionalAttr<StrAttr>:$spacing_anchors);
  let results = (outs PlanThemeType:$result);
}

def PlanResourceOp : Op<PlanDialect, "resource", [Planning]> {
  let arguments = (ins StrAttr:$filename,
                       StrAttr:$dimensions,
                       OptionalAttr<StrAttr>:$purpose,
                       OptionalAttr<StrAttr>:$type,
                       OptionalAttr<CropPolicyAttr>:$crop_policy,
                       OptionalAttr<StrAttr>:$acquire_via,
                       OptionalAttr<StrAttr>:$status,
                       OptionalAttr<StrAttr>:$reference);
  let results = (outs PlanResourceType:$result);
}

def PlanBindingOp : Op<PlanDialect, "binding", [Planning]> {
  let arguments = (ins StrAttr:$name,
                       BindingAttr:$binding,
                       OptionalAttr<StrAttr>:$target);
  let results = (outs PlanBindingType:$result);
}
