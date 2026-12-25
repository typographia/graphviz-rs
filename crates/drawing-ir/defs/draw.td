// DrawIR / SceneIR: backend-neutral drawing primitives + scene tree.
// Render backends consume this dialect only (SVG, DrawingML, fig/pic/pov, ...).

def DrawSceneOp : Op<DrawDialect, "scene", [Scene], [IdentifiedOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins OptionalAttr<CanvasAttr>:$canvas,
                            OptionalAttr<I64Attr>:$page_index,
                            OptionalAttr<StrAttr>:$theme_ref,
                            OptionalAttr<StrAttr>:$page_role),
                       arg_metadata.args);
  let regions = (region AnyRegion:$body);
  let results = (outs DrawSceneType:$result);
}

def DrawPageOp : Op<DrawDialect, "page", [Scene], [IdentifiedOp]> {
  let arguments = !con(arg_id.args, (ins OptionalAttr<CanvasAttr>:$canvas), arg_metadata.args);
  let regions = (region AnyRegion:$body);
  let results = (outs DrawPageType:$result);
}

def DrawGroupOp : Op<DrawDialect, "group", [Scene], [IdentifiedOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       arg_transform.args,
                       arg_clip.args,
                       (ins OptionalAttr<F64Attr>:$opacity,
                            OptionalAttr<EffectAttr>:$effect),
                       arg_z.args,
                       arg_layer.args,
                       arg_metadata.args);
  let regions = (region AnyRegion:$body);
  let results = (outs DrawGroupType:$result);
}

def DrawShapeOp : Op<DrawDialect, "shape", [Scene], [IdentifiedOp, GeometricOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins GeometryAttr:$geometry,
                            OptionalAttr<FillAttr>:$fill,
                            OptionalAttr<StrokeAttr>:$stroke),
                       arg_transform.args,
                       arg_clip.args,
                       (ins OptionalAttr<EffectAttr>:$effect,
                            OptionalAttr<HyperlinkAttr>:$hyperlink,
                            OptionalAttr<PatternAttr>:$pattern,
                            OptionalAttr<PathMaskAttr>:$mask),
                       arg_z.args,
                       arg_layer.args,
                       arg_metadata.args,
                       arg_fidelity.args);
  let results = (outs DrawShapeType:$result);
}

def DrawPathOp : Op<DrawDialect, "path", [Scene], [IdentifiedOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins PathDataAttr:$d,
                            OptionalAttr<FillAttr>:$fill,
                            OptionalAttr<StrokeAttr>:$stroke,
                            OptionalAttr<PathMarkersAttr>:$markers,
                            OptionalAttr<PathMaskAttr>:$mask,
                            OptionalAttr<StrAttr>:$blend_mode),
                       arg_transform.args,
                       arg_z.args,
                       arg_layer.args,
                       arg_metadata.args,
                       arg_fidelity.args);
  let results = (outs DrawPathType:$result);
}

def DrawTextOp : Op<DrawDialect, "text", [Scene], [IdentifiedOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins TextLayoutAttr:$text_layout,
                            OptionalAttr<TextRunAttr>:$run_style,
                            OptionalAttr<FontAttr>:$font),
                       arg_transform.args,
                       arg_clip.args,
                       (ins OptionalAttr<EffectAttr>:$effect,
                            OptionalAttr<HyperlinkAttr>:$hyperlink),
                       arg_z.args,
                       arg_layer.args,
                       arg_metadata.args,
                       arg_fidelity.args);
  let results = (outs DrawTextType:$result);
}

def DrawImageOp : Op<DrawDialect, "image", [Scene], [IdentifiedOp, GeometricOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins StrAttr:$source,
                            OptionalAttr<BytesAttr>:$embedded,
                            BoxAttr:$bbox,
                            OptionalAttr<CropPolicyAttr>:$crop_policy,
                            OptionalAttr<StrAttr>:$shape_clip),
                       arg_transform.args,
                       (ins OptionalAttr<EffectAttr>:$effect,
                            OptionalAttr<HyperlinkAttr>:$hyperlink),
                       arg_clip.args,
                       (ins OptionalAttr<StrAttr>:$image_fit,
                            OptionalAttr<StrAttr>:$image_scale),
                       arg_z.args,
                       arg_layer.args,
                       arg_metadata.args,
                       arg_fidelity.args);
  let results = (outs DrawImageType:$result);
}

def DrawConnectorOp : Op<DrawDialect, "connector", [Scene], [IdentifiedOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins OptionalAttr<SplineAttr>:$spline,
                            OptionalAttr<PointAttr>:$source_anchor,
                            OptionalAttr<PointAttr>:$target_anchor,
                            OptionalAttr<ArrowsAttr>:$arrows,
                            OptionalAttr<StrokeAttr>:$stroke),
                       arg_layer.args,
                       arg_metadata.args);
  let results = (outs DrawConnectorType:$result);
}

def DrawMetadataOp : Op<DrawDialect, "metadata", [SemanticMetadata], [IdentifiedOp]> {
  let arguments = !con(arg_id.args, (ins MetadataAttr:$metadata));
  let results = (outs DrawMetadataType:$result);
}

def DrawTableOp : Op<DrawDialect, "table", [Scene], [IdentifiedOp, GeometricOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins TableAttr:$table,
                            BoxAttr:$bbox),
                       arg_transform.args,
                       arg_clip.args,
                       (ins OptionalAttr<StrAttr>:$style),
                       arg_z.args,
                       arg_layer.args,
                       arg_metadata.args,
                       arg_fidelity.args);
  let results = (outs DrawTableType:$result);
}

def DrawChartOp : Op<DrawDialect, "chart", [Scene], [IdentifiedOp, GeometricOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins ChartAttr:$chart,
                            BoxAttr:$bbox),
                       arg_transform.args,
                       (ins OptionalAttr<EffectAttr>:$effect),
                       arg_z.args,
                       arg_layer.args,
                       arg_metadata.args,
                       (ins OptionalAttr<NativeDataRefAttr>:$native_data_ref,
                            OptionalAttr<FallbackHashAttr>:$fallback_hash),
                       arg_fidelity.args);
  let results = (outs DrawChartType:$result);
}

def DrawFormulaOp : Op<DrawDialect, "formula", [Scene], [IdentifiedOp, GeometricOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins FormulaAttr:$formula,
                            BoxAttr:$bbox),
                       arg_transform.args,
                       arg_z.args,
                       arg_layer.args,
                       arg_metadata.args,
                       arg_fidelity.args);
  let results = (outs DrawFormulaType:$result);
}

def DrawMediaOp : Op<DrawDialect, "media", [Scene], [IdentifiedOp, GeometricOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       (ins MediaKindAttr:$media_kind,
                            StrAttr:$source,
                            BoxAttr:$bbox),
                       arg_transform.args,
                       (ins OptionalAttr<StrAttr>:$poster,
                            OptionalAttr<MotionAttr>:$timing),
                       arg_z.args,
                       arg_layer.args,
                       arg_metadata.args);
  let results = (outs DrawMediaType:$result);
}
