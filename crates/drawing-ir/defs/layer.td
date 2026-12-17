// Layer management IR: stack/tree/order, visibility, compositing, inheritance
// and shared layer references.  This is independent from DrawIR primitives so
// render backends and editors can manipulate layers without duplicating scene
// ownership rules.

def LayerStackOp : Op<LayerDialect, "stack", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       Optional<AnyOf<[DiagramPageType, DrawSceneType, DrawPageType]>>:$owner,
                       LayerStackAttr:$stack,
                       OptionalAttr<LayerVisibilityAttr>:$defaults,
                       OptionalAttr<CompositingAttr>:$compositing,
                       OptionalAttr<LayerInheritanceAttr>:$inheritance,
                       OptionalAttr<MetadataAttr>:$metadata);
  let regions = (region AnyRegion:$body);
  let results = (outs LayerStackType:$result);
}

def LayerGroupOp : Op<LayerDialect, "group", [Scene]> {
  let arguments = (ins Optional<AnyOf<[LayerStackType, LayerGroupType]>>:$parent,
                       StrAttr:$id,
                       StrAttr:$name,
                       OptionalAttr<StrAttr>:$kind,
                       OptionalAttr<LayerGroupAttr>:$group,
                       OptionalAttr<LayerVisibilityAttr>:$visibility,
                       OptionalAttr<BlendAttr>:$blend,
                       OptionalAttr<CompositingAttr>:$compositing,
                       OptionalAttr<LayerInheritanceAttr>:$inheritance,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<ClipAttr>:$clip,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<MetadataAttr>:$metadata);
  let regions = (region AnyRegion:$body);
  let results = (outs LayerGroupType:$result);
}

def LayerItemOp : Op<LayerDialect, "item", [Scene]> {
  let arguments = (ins Optional<AnyOf<[LayerStackType, LayerGroupType]>>:$parent,
                       StrAttr:$id,
                       AnyOf<[DrawShapeType, DrawPathType, DrawTextType, DrawImageType, DrawConnectorType, DrawTableType, DrawChartType, DrawFormulaType, DrawMediaType, DrawMetadataType, DiagramNodeType, DiagramEdgeType, DiagramClusterType, LayoutNodeType, LayoutEdgeType, LayoutClusterType, LayoutItemType]>:$item,
                       OptionalAttr<LayerItemAttr>:$binding,
                       OptionalAttr<LayerVisibilityAttr>:$visibility,
                       OptionalAttr<BlendAttr>:$blend,
                       OptionalAttr<CompositingAttr>:$compositing,
                       OptionalAttr<LayerInheritanceAttr>:$inheritance,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<ClipAttr>:$clip,
                       OptionalAttr<I64Attr>:$z,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs LayerItemType:$result);
}

def LayerRefOp : Op<LayerDialect, "ref", [Symbol]> {
  let arguments = (ins Optional<AnyOf<[LayerStackType, LayerGroupType]>>:$parent,
                       StrAttr:$id,
                       LayerRefAttr:$ref,
                       OptionalAttr<TransformAttr>:$transform,
                       OptionalAttr<LayerVisibilityAttr>:$visibility,
                       OptionalAttr<BlendAttr>:$blend,
                       OptionalAttr<CompositingAttr>:$compositing,
                       OptionalAttr<LayerInheritanceAttr>:$inheritance,
                       OptionalAttr<MetadataAttr>:$metadata);
  let results = (outs LayerRefType:$result);
}

def LayerOrderOp : Op<LayerDialect, "order", [Effectful]> {
  let arguments = (ins Optional<AnyOf<[LayerStackType, LayerGroupType]>>:$parent,
                       StrAttr:$id,
                       LayerOrderAttr:$order);
  let results = (outs LayerOrderType:$result);
}
