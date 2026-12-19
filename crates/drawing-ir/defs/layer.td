// Layer management IR: stack/tree/order, visibility, compositing, inheritance
// and shared layer references.  This is independent from DrawIR primitives so
// render backends and editors can manipulate layers without duplicating scene
// ownership rules.

def LayerStackOp : Op<LayerDialect, "stack", [Scene], [IdentifiedOp, LayeredOp]> {
  let arguments = !con(
                       arg_id.args,
                       arg_owner_id.args,
                       (ins LayerStackAttr:$stack,
                            OptionalAttr<LayerVisibilityAttr>:$defaults,
                            OptionalAttr<CompositingAttr>:$compositing,
                            OptionalAttr<LayerInheritanceAttr>:$inheritance),
                       arg_metadata.args);
  let regions = (region AnyRegion:$body);
  let results = (outs LayerStackType:$result);
  let hasVerifier = 1;
}

def LayerGroupOp : Op<LayerDialect, "group", [Scene], [IdentifiedOp, LayeredOp]> {
  let arguments = !con(
                       arg_parent_id.args,
                       arg_id.args,
                       (ins StrAttr:$name,
                            OptionalAttr<StrAttr>:$kind,
                            OptionalAttr<LayerGroupAttr>:$group,
                            OptionalAttr<LayerVisibilityAttr>:$visibility,
                            OptionalAttr<BlendAttr>:$blend,
                            OptionalAttr<CompositingAttr>:$compositing,
                            OptionalAttr<LayerInheritanceAttr>:$inheritance),
                       arg_transform.args,
                       arg_clip.args,
                       arg_z.args,
                       arg_metadata.args);
  let regions = (region AnyRegion:$body);
  let results = (outs LayerGroupType:$result);
  let hasVerifier = 1;
}

def LayerItemOp : Op<LayerDialect, "item", [Scene], [IdentifiedOp, ElementOp, GeometricOp, LayeredOp]> {
  let arguments = !con(
                       arg_parent_id.args,
                       arg_id.args,
                       (ins AnyOf<[DrawShapeType, DrawPathType, DrawTextType, DrawImageType, DrawConnectorType, DrawTableType, DrawChartType, DrawFormulaType, DrawMediaType, DrawMetadataType, DiagramNodeType, DiagramEdgeType, DiagramClusterType, LayoutNodeType, LayoutEdgeType, LayoutClusterType, LayoutItemType]>:$item,
                            OptionalAttr<LayerItemAttr>:$binding,
                            OptionalAttr<LayerVisibilityAttr>:$visibility,
                            OptionalAttr<BlendAttr>:$blend,
                            OptionalAttr<CompositingAttr>:$compositing,
                            OptionalAttr<LayerInheritanceAttr>:$inheritance),
                       arg_transform.args,
                       arg_clip.args,
                       arg_z.args,
                       arg_metadata.args);
  let results = (outs LayerItemType:$result);
  let hasVerifier = 1;
}

def LayerRefOp : Op<LayerDialect, "ref", [Symbol], [IdentifiedOp, LayeredOp]> {
  let arguments = !con(
                       arg_parent_id.args,
                       arg_id.args,
                       (ins LayerRefAttr:$ref),
                       arg_transform.args,
                       (ins OptionalAttr<LayerVisibilityAttr>:$visibility,
                            OptionalAttr<BlendAttr>:$blend,
                            OptionalAttr<CompositingAttr>:$compositing,
                            OptionalAttr<LayerInheritanceAttr>:$inheritance),
                       arg_metadata.args);
  let results = (outs LayerRefType:$result);
  let hasVerifier = 1;
}

def LayerOrderOp : Op<LayerDialect, "order", [Effectful], [IdentifiedOp]> {
  let arguments = !con(arg_parent_id.args, arg_id.args, (ins LayerOrderAttr:$order));
  let results = (outs LayerOrderType:$result);
  let hasVerifier = 1;
}
