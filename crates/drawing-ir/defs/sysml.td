// SysML v2 / KerML semantic modeling dialect (SysMD executable model subset).
// Models are executable semantic graphs; views/diagrams are explicit lowerings
// from model elements to diagram/layout/draw ops.

def SysmlPackageOp : Op<SysmlDialect, "package", [Symbol]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$name,
                       OptionalAttr<QualifiedNameAttr>:$qualified_name,
                       OptionalAttr<VisibilityAttr>:$visibility,
                       OptionalAttr<StrAttr>:$imports,
                       OptionalAttr<StrAttr>:$doc,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let regions = (region AnyRegion:$body);
  let results = (outs SysmlPackageType:$result);
}

def SysmlDefinitionOp : Op<SysmlDialect, "definition", [Symbol]> {
  let arguments = (ins Optional<SysmlPackageType>:$package,
                       StrAttr:$id,
                       StrAttr:$name,
                       StrAttr:$kind,
                       OptionalAttr<QualifiedNameAttr>:$qualified_name,
                       OptionalAttr<VisibilityAttr>:$visibility,
                       OptionalAttr<BoolAttr>:$is_abstract,
                       OptionalAttr<BoolAttr>:$is_variadic,
                       OptionalAttr<StrAttr>:$specializes,
                       OptionalAttr<StrAttr>:$redefines,
                       OptionalAttr<StrAttr>:$subsets,
                       OptionalAttr<MultiplicityAttr>:$multiplicity,
                       OptionalAttr<StrAttr>:$value_type,
                       OptionalAttr<UnitMeasureAttr>:$unit,
                       OptionalAttr<ExpressionAttr>:$expression,
                       OptionalAttr<PayloadAttr>:$body,
                       OptionalAttr<StrAttr>:$doc,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let regions = (region AnyRegion:$body);
  let results = (outs SysmlDefinitionType:$result);
}

def SysmlUsageOp : Op<SysmlDialect, "usage", [Symbol]> {
  let arguments = (ins Optional<SysmlDefinitionType>:$type,
                       StrAttr:$id,
                       StrAttr:$name,
                       StrAttr:$kind,
                       OptionalAttr<StrAttr>:$type_ref,
                       OptionalAttr<StrAttr>:$owner,
                       OptionalAttr<VisibilityAttr>:$visibility,
                       OptionalAttr<MultiplicityAttr>:$multiplicity,
                       OptionalAttr<DirectionAttr>:$direction,
                       OptionalAttr<StrAttr>:$redefines,
                       OptionalAttr<StrAttr>:$subsets,
                       OptionalAttr<StrAttr>:$default_value,
                       OptionalAttr<RangeAttr>:$range,
                       OptionalAttr<UnitMeasureAttr>:$unit,
                       OptionalAttr<ExpressionAttr>:$expression,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs SysmlUsageType:$result);
}

def SysmlFeatureOp : Op<SysmlDialect, "feature"> {
  let arguments = (ins Optional<SysmlUsageType>:$owner,
                       StrAttr:$id,
                       StrAttr:$name,
                       StrAttr:$kind,
                       OptionalAttr<StrAttr>:$type_ref,
                       OptionalAttr<MultiplicityAttr>:$multiplicity,
                       OptionalAttr<DirectionAttr>:$direction,
                       OptionalAttr<VisibilityAttr>:$visibility,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs SysmlFeatureType:$result);
}

def SysmlPortOp : Op<SysmlDialect, "port"> {
  let arguments = (ins Optional<SysmlUsageType>:$owner,
                       StrAttr:$id,
                       StrAttr:$name,
                       OptionalAttr<DirectionAttr>:$direction,
                       OptionalAttr<StrAttr>:$type_ref,
                       OptionalAttr<BoolAttr>:$is_conjugated,
                       OptionalAttr<MultiplicityAttr>:$multiplicity,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs SysmlPortType:$result);
}

def SysmlConnectionOp : Op<SysmlDialect, "connection", [Effectful]> {
  let arguments = (ins Optional<AnyOf<[SysmlFeatureType, SysmlPortType, SysmlUsageType]>>:$source,
                       Optional<AnyOf<[SysmlFeatureType, SysmlPortType, SysmlUsageType]>>:$target,
                       StrAttr:$id,
                       StrAttr:$kind,
                       OptionalAttr<StrAttr>:$source_port,
                       OptionalAttr<StrAttr>:$target_port,
                       OptionalAttr<StrAttr>:$interface_def,
                       OptionalAttr<ConnectionAttr>:$connection,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs SysmlConnectionType:$result);
}

def SysmlRequirementOp : Op<SysmlDialect, "requirement", [Symbol]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$name,
                       OptionalAttr<StrAttr>:$req_id,
                       OptionalAttr<StrAttr>:$text,
                       OptionalAttr<StrAttr>:$risk,
                       OptionalAttr<StrAttr>:$verify_method,
                       OptionalAttr<StrAttr>:$rationale,
                       OptionalAttr<StrAttr>:$constraint,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<RelationshipsAttr>:$relationships,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs SysmlRequirementType:$result);
}

def SysmlConstraintOp : Op<SysmlDialect, "constraint", [Effectful]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$name,
                       ExpressionAttr:$expression,
                       OptionalAttr<UnitMeasureAttr>:$unit,
                       OptionalAttr<RangeAttr>:$range,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs SysmlConstraintType:$result);
}

def SysmlCalculationOp : Op<SysmlDialect, "calculation", [Effectful]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$name,
                       ExpressionAttr:$expression,
                       OptionalAttr<StrAttr>:$inputs,
                       OptionalAttr<StrAttr>:$result,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs SysmlCalculationType:$result);
}

def SysmlStateOp : Op<SysmlDialect, "state", [Symbol]> {
  let arguments = (ins Optional<SysmlDefinitionType>:$owner,
                       StrAttr:$id,
                       StrAttr:$name,
                       OptionalAttr<StrAttr>:$kind,
                       OptionalAttr<StrAttr>:$entry,
                       OptionalAttr<StrAttr>:$do_action,
                       OptionalAttr<StrAttr>:$exit,
                       OptionalAttr<StateMachineAttr>:$state_machine,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let regions = (region AnyRegion:$body);
  let results = (outs SysmlStateType:$result);
}

def SysmlTransitionOp : Op<SysmlDialect, "transition", [Effectful]> {
  let arguments = (ins Optional<SysmlStateType>:$source,
                       Optional<SysmlStateType>:$target,
                       StrAttr:$id,
                       OptionalAttr<StrAttr>:$trigger,
                       OptionalAttr<StrAttr>:$guard,
                       OptionalAttr<StrAttr>:$effect,
                       OptionalAttr<StateMachineAttr>:$state_machine,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs SysmlTransitionType:$result);
}

def SysmlViewOp : Op<SysmlDialect, "view", [Symbol]> {
  let arguments = (ins Optional<SysmlPackageType>:$package,
                       StrAttr:$id,
                       StrAttr:$name,
                       StrAttr:$view_kind,
                       OptionalAttr<StrAttr>:$frame,
                       OptionalAttr<StrAttr>:$exposes,
                       OptionalAttr<StrAttr>:$projection,
                       OptionalAttr<ViewAttr>:$view,
                       OptionalAttr<MetadataAttr>:$metadata,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs SysmlViewType:$result);
}
