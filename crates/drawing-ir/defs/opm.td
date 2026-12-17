// OPM (Object-Process Methodology, ISO 19450) modeling dialect.
// Shared semantic model for OPM/SysML designer (~/src.opm): OPM things,
// states, structural/procedural links with modifiers, OPD views and OPL text.

def OpmThingOp : Op<OpmDialect, "thing", [Symbol]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$name,
                       StrAttr:$kind,
                       OptionalAttr<StrAttr>:$essence,
                       OptionalAttr<StrAttr>:$affiliation,
                       OptionalAttr<StrAttr>:$perseverance,
                       OptionalAttr<StrAttr>:$value_type,
                       OptionalAttr<BoolAttr>:$states_open,
                       OptionalAttr<OpmDurationAttr>:$duration,
                       OptionalAttr<OpmAttributesAttr>:$opm_attributes,
                       OptionalAttr<PayloadAttr>:$body,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs OpmThingType:$result);
}

def OpmStateOp : Op<OpmDialect, "state", [Symbol]> {
  let arguments = (ins OptionalAttr<StrAttr>:$owner_id,
                       StrAttr:$id,
                       StrAttr:$name,
                       OptionalAttr<I64Attr>:$ordinal,
                       OptionalAttr<OpmStateMarkerAttr>:$markers,
                       OptionalAttr<OpmDurationAttr>:$duration,
                       OptionalAttr<StrAttr>:$value,
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs OpmStateType:$result);
}

def OpmLinkOp : Op<OpmDialect, "link", [Effectful]> {
  let arguments = (ins Optional<OpmThingType>:$source,
                       Optional<OpmThingType>:$target,
                       Optional<OpmStateType>:$source_state_operand,
                       Optional<OpmStateType>:$target_state_operand,
                       StrAttr:$id,
                       StrAttr:$kind,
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
                       OptionalAttr<PayloadAttr>:$payload,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs OpmLinkType:$result);
}

def OpmOpdOp : Op<OpmDialect, "opd", [Scene]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$name,
                       OptionalAttr<StrAttr>:$root_view,
                       OptionalAttr<StrAttr>:$parent_opd,
                       OptionalAttr<StrAttr>:$visible,
                       OptionalAttr<OpmZoomAttr>:$zoom,
                       OptionalAttr<PayloadAttr>:$layout,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs OpmOpdType:$result);
}

def OpmOplOp : Op<OpmDialect, "opl", [Effectful]> {
  let arguments = (ins StrAttr:$id,
                       StrAttr:$sentence,
                       OptionalAttr<StrAttr>:$source,
                       OptionalAttr<OpmSentenceAttr>:$projection,
                       OptionalAttr<ProvenanceAttr>:$provenance);
  let results = (outs OpmOplType:$result);
}
