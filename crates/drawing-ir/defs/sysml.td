// SysML v2 / KerML semantic modeling dialect (SysMD executable model subset).
// Models are executable semantic graphs; views/diagrams are explicit lowerings
// from model elements to diagram/layout/draw ops.

def SysmlPackageOp : Op<SysmlDialect, "package", [Symbol]> {
  let arguments = !con(
                       arg_id.args,
                       (ins StrAttr:$name,
                            OptionalAttr<QualifiedNameAttr>:$qualified_name,
                            OptionalAttr<VisibilityAttr>:$visibility,
                            OptionalAttr<StrAttr>:$imports,
                            OptionalAttr<StrAttr>:$doc),
                       arg_provenance.args);
  let regions = (region AnyRegion:$body);
  let results = (outs SysmlPackageType:$result);
}

def DefinitionKindAttr : EnumAttr<"sysml.definition.kind", ["part_def", "item_def", "action_def", "port_def", "attribute_def", "package", "requirement"], open = 1> {
  let summary = "SysML definition kind (open)";
}

def SysmlDefinitionOp : Op<SysmlDialect, "definition", [Symbol]> {
  let arguments = !con(
                       (ins Optional<SysmlPackageType>:$package),
                       arg_id.args,
                       (ins StrAttr:$name,
                            DefinitionKindAttr:$kind,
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
                            OptionalAttr<StrAttr>:$doc),
                       arg_provenance.args);
  let regions = (region AnyRegion:$body);
  let results = (outs SysmlDefinitionType:$result);
}

def UsageKindAttr : EnumAttr<"sysml.usage.kind", ["part_usage", "item_usage", "action_usage", "port_usage", "connection", "allocation"], open = 1> {
  let summary = "SysML usage kind (open)";
}

def SysmlUsageOp : Op<SysmlDialect, "usage", [Symbol]> {
  let arguments = !con(
                       (ins Optional<SysmlDefinitionType>:$type),
                       arg_id.args,
                       (ins StrAttr:$name,
                            UsageKindAttr:$kind,
                            OptionalAttr<StrAttr>:$type_ref),
                       arg_owner_id.args,
                       (ins OptionalAttr<VisibilityAttr>:$visibility,
                            OptionalAttr<MultiplicityAttr>:$multiplicity,
                            OptionalAttr<DirectionAttr>:$direction,
                            OptionalAttr<StrAttr>:$redefines,
                            OptionalAttr<StrAttr>:$subsets,
                            OptionalAttr<StrAttr>:$default_value,
                            OptionalAttr<RangeAttr>:$range,
                            OptionalAttr<UnitMeasureAttr>:$unit,
                            OptionalAttr<ExpressionAttr>:$expression,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let results = (outs SysmlUsageType:$result);
  let hasVerifier = 1;
}

def FeatureKindAttr : EnumAttr<"sysml.feature.kind", ["attribute", "reference", "enumeration", "literal"], open = 1> {
  let summary = "SysML feature kind (open)";
}

def SysmlFeatureOp : Op<SysmlDialect, "feature"> {
  let arguments = !con(
                       arg_owner_id.args,
                       arg_id.args,
                       (ins StrAttr:$name,
                            FeatureKindAttr:$kind,
                            OptionalAttr<StrAttr>:$type_ref,
                            OptionalAttr<MultiplicityAttr>:$multiplicity,
                            OptionalAttr<DirectionAttr>:$direction,
                            OptionalAttr<VisibilityAttr>:$visibility,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let results = (outs SysmlFeatureType:$result);
  let hasVerifier = 1;
}

def SysmlPortOp : Op<SysmlDialect, "port"> {
  let arguments = !con(
                       arg_owner_id.args,
                       arg_id.args,
                       (ins StrAttr:$name,
                            OptionalAttr<DirectionAttr>:$direction,
                            OptionalAttr<StrAttr>:$type_ref,
                            OptionalAttr<BoolAttr>:$is_conjugated,
                            OptionalAttr<MultiplicityAttr>:$multiplicity,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let results = (outs SysmlPortType:$result);
  let hasVerifier = 1;
}

def ConnectionKindAttr : EnumAttr<"sysml.connection.kind", ["connection", "interface", "flow", "allocation"], open = 1> {
  let summary = "SysML connection kind (open)";
}

def SysmlConnectionOp : Op<SysmlDialect, "connection", [Effectful]> {
  let arguments = !con(
                       (ins Optional<AnyOf<SysmlFeatureLikeTypes.types>>:$source,
                            Optional<AnyOf<SysmlFeatureLikeTypes.types>>:$target),
                       arg_id.args,
                       (ins ConnectionKindAttr:$kind,
                            OptionalAttr<StrAttr>:$source_port,
                            OptionalAttr<StrAttr>:$target_port,
                            OptionalAttr<StrAttr>:$interface_def,
                            OptionalAttr<ConnectionAttr>:$connection,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let results = (outs SysmlConnectionType:$result);
}

def SysmlRequirementOp : Op<SysmlDialect, "requirement", [Symbol]> {
  let arguments = !con(
                       arg_id.args,
                       (ins StrAttr:$name,
                            OptionalAttr<StrAttr>:$req_id,
                            OptionalAttr<StrAttr>:$text,
                            OptionalAttr<StrAttr>:$risk,
                            OptionalAttr<StrAttr>:$verify_method,
                            OptionalAttr<StrAttr>:$rationale,
                            OptionalAttr<StrAttr>:$constraint,
                            OptionalAttr<PayloadAttr>:$payload,
                            OptionalAttr<RelationshipsAttr>:$relationships),
                       arg_provenance.args);
  let results = (outs SysmlRequirementType:$result);
  let hasVerifier = 1;
}

def SysmlConstraintOp : Op<SysmlDialect, "constraint", [Effectful]> {
  let arguments = !con(
                       arg_id.args,
                       (ins StrAttr:$name,
                            ExpressionAttr:$expression,
                            OptionalAttr<UnitMeasureAttr>:$unit,
                            OptionalAttr<RangeAttr>:$range,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let results = (outs SysmlConstraintType:$result);
}

def SysmlCalculationOp : Op<SysmlDialect, "calculation", [Effectful]> {
  let arguments = !con(
                       arg_id.args,
                       (ins StrAttr:$name,
                            ExpressionAttr:$expression,
                            OptionalAttr<StrAttr>:$inputs,
                            OptionalAttr<StrAttr>:$result,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let results = (outs SysmlCalculationType:$result);
}

def SysmlStateOp : Op<SysmlDialect, "state", [Symbol]> {
  let arguments = !con(
                       arg_owner_id.args,
                       arg_id.args,
                       (ins StrAttr:$name,
                            OptionalAttr<StrAttr>:$kind,
                            OptionalAttr<StrAttr>:$entry,
                            OptionalAttr<StrAttr>:$do_action,
                            OptionalAttr<StrAttr>:$exit,
                            OptionalAttr<StateMachineAttr>:$state_machine,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let regions = (region AnyRegion:$body);
  let results = (outs SysmlStateType:$result);
  let hasVerifier = 1;
}

def SysmlTransitionOp : Op<SysmlDialect, "transition", [Effectful]> {
  let arguments = !con(
                       (ins Optional<SysmlStateType>:$source,
                            Optional<SysmlStateType>:$target),
                       arg_id.args,
                       (ins OptionalAttr<StrAttr>:$trigger,
                            OptionalAttr<StrAttr>:$guard,
                            OptionalAttr<StrAttr>:$effect,
                            OptionalAttr<StateMachineAttr>:$state_machine),
                       arg_provenance.args);
  let results = (outs SysmlTransitionType:$result);
}

def ViewKindAttr : EnumAttr<"sysml.view.view_kind", ["BDD", "IBD", "state", "activity", "requirement", "parametric", "sequence", "use_case", "timing"], open = 1> {
  let summary = "SysML view kind (open)";
}

def SysmlViewOp : Op<SysmlDialect, "view", [Symbol]> {
  let arguments = !con(
                       (ins Optional<SysmlPackageType>:$package),
                       arg_id.args,
                       (ins StrAttr:$name,
                            ViewKindAttr:$view_kind,
                            OptionalAttr<StrAttr>:$frame,
                            OptionalAttr<StrAttr>:$exposes,
                            OptionalAttr<StrAttr>:$projection,
                            OptionalAttr<ViewAttr>:$view),
                       arg_metadata.args,
                       arg_provenance.args);
  let results = (outs SysmlViewType:$result);
}
