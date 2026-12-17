// OPM (Object-Process Methodology, ISO 19450) modeling dialect.
// Shared semantic model for OPM/SysML designer (~/src.opm): OPM things,
// states, structural/procedural links with modifiers, OPD views and OPL text.

def OpmThingKindAttr : EnumAttr<"opm.thing.kind", ["object", "process"]> {
  let summary = "OPM thing kind (closed: OPM defines exactly these two)";
}

def OpmThingOp : Op<OpmDialect, "thing", [Symbol]> {
  let arguments = !con(
                       arg_id.args,
                       (ins StrAttr:$name,
                            OpmThingKindAttr:$kind,
                            OptionalAttr<StrAttr>:$essence,
                            OptionalAttr<StrAttr>:$affiliation,
                            OptionalAttr<StrAttr>:$perseverance,
                            OptionalAttr<StrAttr>:$value_type,
                            OptionalAttr<BoolAttr>:$states_open,
                            OptionalAttr<OpmDurationAttr>:$duration,
                            OptionalAttr<OpmAttributesAttr>:$opm_attributes,
                            OptionalAttr<PayloadAttr>:$body),
                       arg_provenance.args);
  let results = (outs OpmThingType:$result);
}

def OpmStateOp : Op<OpmDialect, "state", [Symbol]> {
  let arguments = !con(
                       arg_owner_id.args,
                       arg_id.args,
                       (ins StrAttr:$name,
                            OptionalAttr<I64Attr>:$ordinal,
                            OptionalAttr<OpmStateMarkerAttr>:$markers,
                            OptionalAttr<OpmDurationAttr>:$duration,
                            OptionalAttr<StrAttr>:$value,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let results = (outs OpmStateType:$result);
  let hasVerifier = 1;
}

def OpmLinkKindAttr : EnumAttr<"opm.link.kind", ["agent", "instrument", "event", "consumption", "result", "effect"], open = 1> {
  let summary = "OPM transformation link kind (open)";
}

def OpmLinkOp : Op<OpmDialect, "link", [Effectful]> {
  let arguments = !con(
                       (ins Optional<OpmThingType>:$source,
                            Optional<OpmThingType>:$target,
                            Optional<OpmStateType>:$source_state_operand,
                            Optional<OpmStateType>:$target_state_operand),
                       arg_id.args,
                       (ins OpmLinkKindAttr:$kind,
                            OptionalAttr<StrAttr>:$source_state,
                            OptionalAttr<StrAttr>:$target_state,
                            OptionalAttr<StrAttr>:$cardinality,
                            OptionalAttr<StrAttr>:$label,
                            OptionalAttr<StrAttr>:$blabel,
                            OptionalAttr<StrAttr>:$prob,
                            OptionalAttr<StrAttr>:$where,
                            OptionalAttr<StrAttr>:$path,
                            OptionalAttr<BoolAttr>:$cond,
                            OptionalAttr<BoolAttr>:$evt,
                            OptionalAttr<BoolAttr>:$not,
                            OptionalAttr<BoolAttr>:$bi,
                            OptionalAttr<StrAttr>:$logic,
                            OptionalAttr<OpmDurationAttr>:$duration,
                            OptionalAttr<OpmLinkModifiersAttr>:$modifiers,
                            OptionalAttr<StrAttr>:$tag,
                            OptionalAttr<PayloadAttr>:$payload),
                       arg_provenance.args);
  let results = (outs OpmLinkType:$result);
}

def OpmOpdOp : Op<OpmDialect, "opd", [Scene]> {
  let arguments = !con(
                       arg_id.args,
                       (ins StrAttr:$name,
                            OptionalAttr<StrAttr>:$root_view),
                       arg_parent_id.args,
                       (ins OptionalAttr<StrAttr>:$visible,
                            OptionalAttr<OpmZoomAttr>:$zoom,
                            OptionalAttr<PayloadAttr>:$layout),
                       arg_provenance.args);
  let results = (outs OpmOpdType:$result);
  let hasVerifier = 1;
}

def OpmOplOp : Op<OpmDialect, "opl", [Effectful]> {
  let arguments = !con(
                       arg_id.args,
                       (ins StrAttr:$sentence,
                            OptionalAttr<StrAttr>:$source,
                            OptionalAttr<OpmSentenceAttr>:$projection),
                       arg_provenance.args);
  let results = (outs OpmOplType:$result);
}
