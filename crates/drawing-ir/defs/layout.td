// LayoutIR: geometry-only result produced by layout engines.
// Engines are dialect plugins; they consume DiagramIR and emit only geometry.

def LayoutGraphOp : Op<LayoutDialect, "graph", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$source,
                       StrAttr:$engine,
                       StrAttr:$engine_version,
                       LayoutOptionsAttr:$options,
                       OptionalAttr<BoxAttr>:$graph_size,
                       OptionalAttr<CanvasAttr>:$canvas);
  let regions = (region AnyRegion:$body);
  let results = (outs LayoutGraphType:$result);
}

def LayoutNodeOp : Op<LayoutDialect, "node", [Geometry]> {
  let arguments = (ins Optional<DiagramNodeType>:$source,
                       StrAttr:$id,
                       F64Attr:$x,
                       F64Attr:$y,
                       F64Attr:$width,
                       F64Attr:$height,
                       OptionalAttr<GeometryAttr>:$geometry,
                       OptionalAttr<BoxAttr>:$bbox,
                       OptionalAttr<PointAttr>:$xlabel_pos,
                       OptionalAttr<StrAttr>:$shape,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs LayoutNodeType:$result);
}

def LayoutEdgeOp : Op<LayoutDialect, "edge", [Geometry]> {
  let arguments = (ins Optional<DiagramEdgeType>:$source,
                       Optional<LayoutNodeType>:$tail,
                       Optional<LayoutNodeType>:$head,
                       StrAttr:$id,
                       OptionalAttr<SplineAttr>:$spline,
                       OptionalAttr<SplineKindAttr>:$routing_kind,
                       OptionalAttr<PointAttr>:$label_pos,
                       OptionalAttr<PointAttr>:$head_label_pos,
                       OptionalAttr<PointAttr>:$tail_label_pos,
                       OptionalAttr<PointAttr>:$xlabel_pos,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs LayoutEdgeType:$result);
}

def LayoutClusterOp : Op<LayoutDialect, "cluster", [Geometry]> {
  let arguments = (ins Optional<DiagramClusterType>:$source,
                       StrAttr:$id,
                       OptionalAttr<StrAttr>:$path,
                       BoxAttr:$bbox,
                       OptionalAttr<PointAttr>:$label_pos,
                       OptionalAttr<SizeAttr>:$label_dimen);
  let results = (outs LayoutClusterType:$result);
}

def LayoutPageOp : Op<LayoutDialect, "page", [Geometry]> {
  let arguments = (ins Optional<DiagramPageType>:$source,
                       StrAttr:$id,
                       OptionalAttr<CanvasAttr>:$canvas,
                       OptionalAttr<BoxAttr>:$bbox,
                       OptionalAttr<StrAttr>:$viewport,
                       OptionalAttr<F64Attr>:$zoom,
                       OptionalAttr<F64Attr>:$rotation,
                       OptionalAttr<StrAttr>:$spline_kind,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs LayoutPageType:$result);
}

def LayoutDiagnosticOp : Op<LayoutDialect, "diagnostic", [Effectful]> {
  let arguments = (ins StrAttr:$level,
                       StrAttr:$message,
                       OptionalAttr<StrAttr>:$anchor);
  let results = (outs LayoutDiagnosticType:$result);
}

def LayoutItemOp : Op<LayoutDialect, "item", [Geometry]> {
  let arguments = (ins AnyOf<[DiagramNodeType, DiagramTextType, DiagramTableType, DiagramChartType, DiagramFormulaType, DiagramBoardType, DiagramUiType, DiagramExtensionType]>:$source,
                       StrAttr:$id,
                       StrAttr:$kind,
                       BoxAttr:$bbox,
                       OptionalAttr<GeometryAttr>:$geometry,
                       OptionalAttr<SplineAttr>:$spline,
                       OptionalAttr<PointAttr>:$anchor,
                       OptionalAttr<PointAttr>:$label_pos,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<PayloadAttr>:$layout,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs LayoutItemType:$result);
}
