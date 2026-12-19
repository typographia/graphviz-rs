// LayoutIR: geometry-only result produced by layout engines.
// Engines are dialect plugins; they consume DiagramIR and emit only geometry.

def LayoutGraphOp : Op<LayoutDialect, "graph", [Geometry], [GeometricOp]> {
  let arguments = (ins Optional<DiagramPageType>:$source,
                       AlgorithmAttr:$engine,
                       StrAttr:$engine_version,
                       LayoutOptionsAttr:$options,
                       OptionalAttr<SizeAttr>:$graph_size,
                       OptionalAttr<CanvasAttr>:$canvas);
  let regions = (region AnyRegion:$body);
  let results = (outs LayoutGraphType:$result);
}

def LayoutNodeOp : Op<LayoutDialect, "node", [Geometry], [IdentifiedOp, ElementOp, GeometricOp]> {
  let arguments = !con(
                       (ins Optional<DiagramNodeType>:$source),
                       arg_id.args,
                       (ins F64Attr:$x,
                            F64Attr:$y,
                            F64Attr:$width,
                            F64Attr:$height,
                            OptionalAttr<GeometryAttr>:$geometry,
                            OptionalAttr<BoxAttr>:$bbox,
                            OptionalAttr<PointAttr>:$xlabel_pos,
                            OptionalAttr<StrAttr>:$shape),
                       arg_metadata.args);
  let results = (outs LayoutNodeType:$result);
}

def LayoutEdgeOp : Op<LayoutDialect, "edge", [Geometry], [IdentifiedOp, ElementOp, GeometricOp]> {
  let arguments = !con(
                       (ins Optional<DiagramEdgeType>:$source,
                            Optional<LayoutNodeType>:$tail,
                            Optional<LayoutNodeType>:$head),
                       arg_id.args,
                       (ins OptionalAttr<SplineAttr>:$spline,
                            OptionalAttr<SplineKindAttr>:$routing_kind,
                            OptionalAttr<PointAttr>:$label_pos,
                            OptionalAttr<PointAttr>:$head_label_pos,
                            OptionalAttr<PointAttr>:$tail_label_pos,
                            OptionalAttr<PointAttr>:$xlabel_pos),
                       arg_metadata.args);
  let results = (outs LayoutEdgeType:$result);
}

def LayoutClusterOp : Op<LayoutDialect, "cluster", [Geometry], [IdentifiedOp, ElementOp, GeometricOp]> {
  let arguments = !con(
                       (ins Optional<DiagramClusterType>:$source),
                       arg_id.args,
                       (ins OptionalAttr<StrAttr>:$path,
                            BoxAttr:$bbox,
                            OptionalAttr<PointAttr>:$label_pos,
                            OptionalAttr<SizeAttr>:$label_dimen));
  let results = (outs LayoutClusterType:$result);
}

def LayoutPageOp : Op<LayoutDialect, "page", [Geometry], [IdentifiedOp, GeometricOp]> {
  let arguments = !con(
                       (ins Optional<DiagramPageType>:$source),
                       arg_id.args,
                       (ins OptionalAttr<CanvasAttr>:$canvas,
                            OptionalAttr<BoxAttr>:$bbox,
                            OptionalAttr<StrAttr>:$viewport,
                            OptionalAttr<F64Attr>:$zoom,
                            OptionalAttr<F64Attr>:$rotation,
                            OptionalAttr<StrAttr>:$spline_kind),
                       arg_metadata.args);
  let results = (outs LayoutPageType:$result);
}

def LayoutDiagnosticOp : Op<LayoutDialect, "diagnostic", [Effectful]> {
  let arguments = (ins StrAttr:$level,
                       StrAttr:$message,
                       OptionalAttr<StrAttr>:$anchor);
  let results = (outs LayoutDiagnosticType:$result);
}

def LayoutItemKindAttr : EnumAttr<"layout.item.kind", ["node", "edge", "cluster", "label"], open = 1> {
  let summary = "layout item kind (open)";
}

def LayoutItemOp : Op<LayoutDialect, "item", [Geometry], [IdentifiedOp, ElementOp, GeometricOp]> {
  let arguments = !con(
                       (ins AnyOf<DiagramElementTypes.types>:$source),
                       arg_id.args,
                       (ins LayoutItemKindAttr:$kind,
                            BoxAttr:$bbox,
                            OptionalAttr<GeometryAttr>:$geometry,
                            OptionalAttr<SplineAttr>:$spline,
                            OptionalAttr<PointAttr>:$anchor,
                            OptionalAttr<PointAttr>:$label_pos),
                       arg_z.args,
                       (ins OptionalAttr<PayloadAttr>:$layout),
                       arg_metadata.args);
  let results = (outs LayoutItemType:$result);
}
