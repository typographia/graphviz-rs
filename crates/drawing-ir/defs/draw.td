// DrawIR / SceneIR: backend-neutral drawing primitives + scene tree.
// Render backends consume this dialect only (SVG, DrawingML, fig/pic/pov, ...).

def DrawSceneOp : Op<DrawDialect, "scene", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       OptionalAttr<CanvasAttr>:$canvas,
                       OptionalAttr<I64Attr>:$page_index,
                       OptionalAttr<StrAttr>:$theme_ref,
                       OptionalAttr<StrAttr>:$page_role,
                       OptionalAttr<MetadataAttr>:$metadata);
  let regions = (region AnyRegion:$body);
  let results = (outs DrawSceneType:$result);
}

def DrawPageOp : Op<DrawDialect, "page", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       OptionalAttr<CanvasAttr>:$canvas,
                       OptionalAttr<MetadataAttr>:$metadata);
  let regions = (region AnyRegion:$body);
  let results = (outs DrawPageType:$result);
}

def DrawGroupOp : Op<DrawDialect, "group", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<ClipAttr>:$clip,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata);
  let regions = (region AnyRegion:$body);
  let results = (outs DrawGroupType:$result);
}

def DrawShapeOp : Op<DrawDialect, "shape", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       GeometryAttr:$geometry,
                       OptionalAttr<FillAttr>:$fill,
                       OptionalAttr<StrokeAttr>:$stroke,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<ClipAttr>:$clip,
                       OptionalAttr<EffectAttr>:$effect,
                       OptionalAttr<HyperlinkAttr>:$hyperlink,
                       OptionalAttr<PatternAttr>:$pattern,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<FidelityAttr>:$fidelity);
  let results = (outs DrawShapeType:$result);
}

def DrawPathOp : Op<DrawDialect, "path", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$d,
                       OptionalAttr<FillAttr>:$fill,
                       OptionalAttr<StrokeAttr>:$stroke,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<FidelityAttr>:$fidelity);
  let results = (outs DrawPathType:$result);
}

def DrawTextOp : Op<DrawDialect, "text", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       TextLayoutAttr:$text_layout,
                       OptionalAttr<TextRunAttr>:$run_style,
                       OptionalAttr<FontAttr>:$font,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<ClipAttr>:$clip,
                       OptionalAttr<EffectAttr>:$effect,
                       OptionalAttr<HyperlinkAttr>:$hyperlink,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<FidelityAttr>:$fidelity);
  let results = (outs DrawTextType:$result);
}

def DrawImageOp : Op<DrawDialect, "image", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$source,
                       OptionalAttr<BytesAttr>:$embedded,
                       BoxAttr:$bbox,
                       OptionalAttr<CropPolicyAttr>:$crop_policy,
                       OptionalAttr<StrAttr>:$shape_clip,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<EffectAttr>:$effect,
                       OptionalAttr<HyperlinkAttr>:$hyperlink,
                       OptionalAttr<ClipAttr>:$clip,
                       OptionalAttr<StrAttr>:$image_fit,
                       OptionalAttr<StrAttr>:$image_scale,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<FidelityAttr>:$fidelity);
  let results = (outs DrawImageType:$result);
}

def DrawConnectorOp : Op<DrawDialect, "connector", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       OptionalAttr<SplineAttr>:$spline,
                       OptionalAttr<PointAttr>:$source_anchor,
                       OptionalAttr<PointAttr>:$target_anchor,
                       OptionalAttr<StrAttr>:$arrows,
                       OptionalAttr<StrokeAttr>:$stroke,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs DrawConnectorType:$result);
}

def DrawMetadataOp : Op<DrawDialect, "metadata", [SemanticMetadata]> {
  let arguments = (ins StrAttr:$id,
                       MetadataAttr:$metadata);
  let results = (outs DrawMetadataType:$result);
}

def DrawTableOp : Op<DrawDialect, "table", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       TableAttr:$table,
                       BoxAttr:$bbox,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<ClipAttr>:$clip,
                       OptionalAttr<StrAttr>:$style,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<FidelityAttr>:$fidelity);
  let results = (outs DrawTableType:$result);
}

def DrawChartOp : Op<DrawDialect, "chart", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       ChartAttr:$chart,
                       BoxAttr:$bbox,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<EffectAttr>:$effect,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<NativeDataRefAttr>:$native_data_ref,
                       OptionalAttr<FallbackHashAttr>:$fallback_hash,
                       OptionalAttr<FidelityAttr>:$fidelity);
  let results = (outs DrawChartType:$result);
}

def DrawFormulaOp : Op<DrawDialect, "formula", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       FormulaAttr:$formula,
                       BoxAttr:$bbox,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<FidelityAttr>:$fidelity);
  let results = (outs DrawFormulaType:$result);
}

def DrawMediaOp : Op<DrawDialect, "media", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$media_kind,
                       StrAttr:$source,
                       BoxAttr:$bbox,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<StrAttr>:$poster,
                       OptionalAttr<MotionAttr>:$timing,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<LayerAttr>:$layer,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs DrawMediaType:$result);
}
