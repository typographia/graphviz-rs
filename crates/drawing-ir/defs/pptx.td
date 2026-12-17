// PPTX / DrawingML package dialect.  DrawingML is a render backend target;
// package-level structure stays explicit rather than inferred from appearance.

def PptxDeckOp : Op<PptxDialect, "deck", [Presentation, Symbol]> {
  let arguments = (ins StructureModeAttr:$structure_mode,
                       CanvasAttr:$canvas,
                       OptionalAttr<StrAttr>:$theme,
                       OptionalAttr<I64Attr>:$slide_width_emu,
                       OptionalAttr<I64Attr>:$slide_height_emu);
  let regions = (region AnyRegion:$body);
  let results = (outs PptxDeckType:$result);
}

def PptxSlideOp : Op<PptxDialect, "slide", [Presentation]> {
  let arguments = !con(
                       arg_id.args,
                       (ins I64Attr:$index,
                            OptionalAttr<StrAttr>:$master,
                            OptionalAttr<StrAttr>:$layout,
                            OptionalAttr<StrAttr>:$page_role,
                            OptionalAttr<StructureModeAttr>:$structure_mode,
                            OptionalAttr<MotionAttr>:$motion,
                            OptionalAttr<TransitionAttr>:$transition,
                            OptionalAttr<StrAttr>:$notes_ref,
                            OptionalAttr<HyperlinkAttr>:$hyperlinks),
                       arg_layer.args,
                       arg_metadata.args);
  let regions = (region AnyRegion:$body);
  let results = (outs PptxSlideType:$result);
}

def PptxMasterOp : Op<PptxDialect, "master", [Presentation]> {
  let arguments = !con(arg_id.args, (ins OptionalAttr<StrAttr>:$name));
  let results = (outs PptxMasterType:$result);
}

def PptxLayoutOp : Op<PptxDialect, "layout", [Presentation]> {
  let arguments = !con(
                       arg_id.args,
                       (ins OptionalAttr<StrAttr>:$master_id,
                            OptionalAttr<StrAttr>:$name));
  let results = (outs PptxLayoutType:$result);
  let hasVerifier = 1;
}

def PlaceholderKindAttr : EnumAttr<"pptx.placeholder.kind", ["title", "body", "subtitle", "ctrTitle", "pic", "obj"], open = 1> {
  let summary = "slide placeholder kind (open)";
}

def PptxPlaceholderOp : Op<PptxDialect, "placeholder", [Presentation]> {
  let arguments = !con(
                       arg_id.args,
                       (ins PlaceholderKindAttr:$kind,
                            BoxAttr:$bounds,
                            OptionalAttr<StrAttr>:$binding,
                            OptionalAttr<StrAttr>:$carrier));
  let results = (outs PptxPlaceholderType:$result);
}

def NativeObjectKindAttr : EnumAttr<"pptx.native_object.kind", ["chart", "table", "formula"], open = 1> {
  let summary = "kind of object preserved as native DrawingML (open)";
}

def PptxNativeObjectOp : Op<PptxDialect, "native_object", [Presentation, Effectful]> {
  let arguments = !con(
                       arg_id.args,
                       (ins NativeObjectKindAttr:$kind,
                            OptionalAttr<NativeDataRefAttr>:$data_ref),
                       arg_fidelity.args,
                       (ins OptionalAttr<FallbackHashAttr>:$fallback_hash,
                            OptionalAttr<BoolAttr>:$replace_with_opt_in));
  let results = (outs PptxNativeObjectType:$result);
}

def PptxNotesOp : Op<PptxDialect, "notes", [Presentation]> {
  let arguments = (ins StrAttr:$slide_id,
                       StrAttr:$content);
  let results = (outs PptxNotesType:$result);
  let hasVerifier = 1;
}

def PptxMotionOp : Op<PptxDialect, "motion", [Presentation]> {
  let arguments = (ins StrAttr:$slide_id,
                       MotionAttr:$motion);
  let results = (outs PptxMotionType:$result);
  let hasVerifier = 1;
}

def PptxThemeOp : Op<PptxDialect, "theme", [Presentation]> {
  let arguments = !con(
                       arg_id.args,
                       (ins ThemeAttr:$theme,
                            OptionalAttr<TypographyAttr>:$typography,
                            OptionalAttr<StrAttr>:$font_plan,
                            OptionalAttr<StrAttr>:$upgrade,
                            OptionalAttr<StrAttr>:$color_roles));
  let results = (outs PptxThemeType:$result);
}

def PptxHyperlinkOp : Op<PptxDialect, "hyperlink", [Presentation]> {
  let arguments = !con(
                       arg_id.args,
                       (ins HyperlinkAttr:$hyperlink,
                            OptionalAttr<StrAttr>:$text,
                            OptionalAttr<StrAttr>:$target));
  let results = (outs PptxHyperlinkType:$result);
}

def PptxTransitionOp : Op<PptxDialect, "transition", [Presentation]> {
  let arguments = (ins StrAttr:$slide_id,
                       StrAttr:$transition,
                       OptionalAttr<MotionAttr>:$payload);
  let results = (outs PptxTransitionType:$result);
  let hasVerifier = 1;
}

def PptxMediaOp : Op<PptxDialect, "media", [Presentation, Effectful]> {
  let arguments = !con(
                       arg_id.args,
                       (ins StrAttr:$slide_id,
                            MediaKindAttr:$media_kind,
                            StrAttr:$source,
                            OptionalAttr<StrAttr>:$poster,
                            OptionalAttr<MotionAttr>:$narration,
                            OptionalAttr<StrAttr>:$timing));
  let results = (outs PptxMediaType:$result);
  let hasVerifier = 1;
}
