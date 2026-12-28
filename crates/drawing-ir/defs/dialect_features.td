// Dialect-owned feature ops (T-040).  These live in the same module as
// diagram.* ops and reference graph elements through ordinary SSA operands.

// --- D2 ------------------------------------------------------------------

def D2MetadataAttr : StructAttr<"d2_metadata", [
  (key "direction", "str", 0),
  (key "layout", "str", 0),
  (key "shape", "str", 0),
  (key "width", "str", 0),
  (key "height", "str", 0),
  (key "vars", "dict", 0),
  (key "classes", "dict", 0),
  (key "root_props", "dict", 0)
]> { let summary = "D2 root metadata: direction/layout/shape/size/vars/classes/root_props"; }

def D2SqlTableAttr : StructAttr<"d2_sql_table", [
  (key "name", "str", 0),
  (key "key", "str", 0),
  (key "columns", "list", 0)
]> { let summary = "D2 sql_table columns/name/key"; }

def D2ClassAttr : StructAttr<"d2_class", [
  (key "name", "str", 0),
  (key "key", "str", 0),
  (key "members", "list", 0)
]> { let summary = "D2 class members/name/key"; }

def D2ImageAttr : StructAttr<"d2_image", [
  (key "key", "str", 0),
  (key "href", "str", 1),
  (key "icon", "str", 0),
  (key "width", "f64", 0),
  (key "height", "f64", 0)
]> { let summary = "D2 image/icon href and dimensions"; }

def D2SequenceAttr : StructAttr<"d2_sequence", [
  (key "key", "str", 0),
  (key "shape", "str", 1)
]> { let summary = "D2 sequence diagram group kind/key"; }

def D2MetadataOp : Op<D2Dialect, "metadata", [SemanticMetadata]> {
  let arguments = !con((ins D2MetadataAttr:$metadata), arg_provenance.args);
  let results = (outs D2MetadataType:$result);
}

def D2ImageOp : Op<D2Dialect, "image", [SemanticMetadata]> {
  let arguments = !con(
      (ins DiagramNodeType:$target),
      (ins D2ImageAttr:$image),
      arg_provenance.args);
  let results = (outs D2ImageType:$result);
}

def D2SqlTableOp : Op<D2Dialect, "sql_table", [SemanticMetadata]> {
  let arguments = !con(
      (ins DiagramNodeType:$target),
      (ins D2SqlTableAttr:$table),
      arg_provenance.args);
  let results = (outs D2SqlTableType:$result);
}

def D2ClassOp : Op<D2Dialect, "class", [SemanticMetadata]> {
  let arguments = !con(
      (ins DiagramNodeType:$target),
      (ins D2ClassAttr:$class),
      arg_provenance.args);
  let results = (outs D2ClassType:$result);
}

def D2SequenceOp : Op<D2Dialect, "sequence", [SemanticMetadata]> {
  let arguments = !con(
      (ins Variadic<AnyOf<[DiagramNodeType, DiagramEdgeType]>>:$members,
           Optional<DiagramClusterType>:$scope),
      (ins D2SequenceAttr:$sequence),
      arg_provenance.args);
  let results = (outs D2SequenceType:$result);
}

// --- Mermaid -------------------------------------------------------------

def MermaidSourceKindAttr : EnumAttr<"mermaid_source_kind", [
  "flowchart", "class", "state", "sequence", "er", "pie", "mindmap",
  "journey", "timeline", "gantt", "requirement", "gitgraph", "c4", "sankey",
  "quadrant", "zenuml", "block", "packet", "kanban", "architecture", "radar",
  "treemap", "xychart", "venn", "ishikawa", "wardley", "info"
]> { let summary = "Mermaid diagram kind token"; }

def MermaidSourceMetadataAttr : StructAttr<"mermaid_source_metadata", [
  (key "autonumber", "bool", 0),
  (key "columns", "i64", 0),
  (key "mainBranchName", "str", 0)
]> { let summary = "Mermaid header/directive metadata"; }

def MermaidSourceAttr : StructAttr<"mermaid_source", [
  (key "kind", "mermaid_source_kind", 1),
  (key "raw_body", "str", 1),
  (key "title", "str", 0),
  (key "direction", "str", 0),
  (key "header_rest", "str", 0),
  (key "attributes", "list", 0),
  (key "metadata", "mermaid_source_metadata", 0)
]> { let summary = "Mermaid lossless raw source, directives and header metadata"; }

def MermaidGitGraphAttr : StructAttr<"mermaid_gitgraph", [
  (key "id", "str", 0),
  (key "type", "str", 0),
  (key "branch", "str", 0),
  (key "kind", "str", 0),
  (key "order", "i64", 0),
  (key "parents", "list", 0),
  (key "tags", "list", 0),
  (key "merged_branch", "str", 0),
  (key "source", "str", 0)
]> { let summary = "Mermaid gitGraph commit/merge/cherry-pick metadata"; }

def MermaidPacketAttr : StructAttr<"mermaid_packet", [
  (key "kind", "str", 0),
  (key "title", "str", 0),
  (key "fields", "list", 0),
  (key "bits", "i64", 0)
]> { let summary = "Mermaid packet-beta field table"; }

def MermaidNoteAttr : StructAttr<"mermaid_note", [
  (key "text", "str", 1),
  (key "position", "str", 0),
  (key "index", "i64", 0)
]> { let summary = "Mermaid note text/position/index (targets are operands)"; }

def MermaidRequirementAttr : StructAttr<"mermaid_requirement", [
  (key "kind", "str", 1),
  (key "id", "str", 0),
  (key "text", "str", 0),
  (key "risk", "str", 0),
  (key "verify_method", "str", 0),
  (key "verifyMethod", "str", 0),
  (key "rationale", "str", 0),
  (key "fields", "list", 0)
]> { let summary = "Mermaid requirement fields (key/value records preserved)"; }

def MermaidArchitectureAttr : StructAttr<"mermaid_architecture", [
  (key "c4_type", "str", 0),
  (key "args", "list", 0),
  (key "kind", "str", 0),
  (key "icon", "str", 0)
]> { let summary = "Mermaid C4/architecture element metadata (group is an operand)"; }

def MermaidSourceOp : Op<MermaidDialect, "source", [SemanticMetadata]> {
  let arguments = !con((ins MermaidSourceAttr:$source), arg_provenance.args);
  let results = (outs MermaidSourceType:$result);
}

def MermaidGitGraphOp : Op<MermaidDialect, "gitgraph", [SemanticMetadata]> {
  let arguments = !con(
      (ins Optional<DiagramNodeType>:$target),
      (ins MermaidGitGraphAttr:$gitgraph),
      arg_provenance.args);
  let results = (outs MermaidGitGraphType:$result);
}

def MermaidPacketOp : Op<MermaidDialect, "packet", [SemanticMetadata]> {
  let arguments = !con(
      (ins DiagramNodeType:$target),
      (ins MermaidPacketAttr:$packet),
      arg_provenance.args);
  let results = (outs MermaidPacketType:$result);
}

def MermaidNoteOp : Op<MermaidDialect, "note", [SemanticMetadata]> {
  let arguments = !con(
      (ins DiagramNodeType:$note_node,
           Variadic<DiagramNodeType>:$targets),
      (ins MermaidNoteAttr:$note),
      arg_provenance.args);
  let results = (outs MermaidNoteType:$result);
}

def MermaidRequirementOp : Op<MermaidDialect, "requirement", [SemanticMetadata]> {
  let arguments = !con(
      (ins DiagramNodeType:$target),
      (ins MermaidRequirementAttr:$requirement),
      arg_provenance.args);
  let results = (outs MermaidRequirementType:$result);
}

def MermaidArchitectureOp : Op<MermaidDialect, "architecture", [SemanticMetadata]> {
  let arguments = !con(
      (ins DiagramNodeType:$target, Optional<DiagramClusterType>:$group),
      (ins MermaidArchitectureAttr:$architecture),
      arg_provenance.args);
  let results = (outs MermaidArchitectureType:$result);
}

// --- PlantUML ------------------------------------------------------------

def PlantumlNoteAttr : StructAttr<"plantuml_note", [
  (key "kind", "str", 0),
  (key "text", "str", 1),
  (key "position", "str", 0),
  (key "floating", "bool", 0),
  (key "color", "str", 0),
  (key "line", "i64", 0),
  (key "parallel", "bool", 0)
]> { let summary = "PlantUML note kind/text/position/line (targets are operands)"; }

def PlantumlArchitectureAttr : StructAttr<"plantuml_architecture", [
  (key "kind", "str", 1),
  (key "layer", "str", 0),
  (key "stereotype", "str", 0)
]> { let summary = "PlantUML archimate element metadata"; }

def PlantumlMetadataAttr : StructAttr<"plantuml_metadata", [
  (key "diagram_kind", "str", 1),
  (key "direction", "str", 0),
  (key "title", "str", 0)
]> { let summary = "PlantUML diagram kind/direction/title metadata"; }

def PlantumlExtensionKindAttr : EnumAttr<"plantuml_extension_kind", [
  "class", "sequence", "activity", "state", "component", "usecase", "object",
  "timing", "erd", "gantt", "json", "yaml", "mindmap", "wbs", "nwdiag",
  "salt", "dot", "ebnf", "regex", "bpm", "board", "chronology", "chart",
  "pie", "hcl", "flow", "wire", "archimate", "packet", "creole", "def",
  "math", "latex", "git", "files", "ditaa", "jcckit", "project",
  "sequence.divider", "state.concurrent"
]> { let summary = "PlantUML passthrough/extension kind"; }

def PlantumlExtensionAttr : StructAttr<"plantuml_extension", [
  (key "kind", "plantuml_extension_kind", 1),
  (key "source", "str", 0),
  (key "diagram_kind", "str", 0),
  (key "title", "str", 0),
  (key "direction", "str", 0),
  (key "separator", "str", 0),
  (key "text", "str", 0),
  (key "line", "i64", 0)
]> { let summary = "PlantUML passthrough/extension payload"; }

def PlantumlNoteOp : Op<PlantumlDialect, "note", [SemanticMetadata]> {
  let arguments = !con(
      (ins DiagramNodeType:$note_node,
           Variadic<DiagramNodeType>:$targets),
      (ins PlantumlNoteAttr:$note),
      arg_provenance.args);
  let results = (outs PlantumlNoteType:$result);
}

def PlantumlArchitectureOp : Op<PlantumlDialect, "architecture", [SemanticMetadata]> {
  let arguments = !con(
      (ins DiagramNodeType:$target),
      (ins PlantumlArchitectureAttr:$architecture),
      arg_provenance.args);
  let results = (outs PlantumlArchitectureType:$result);
}

def PlantumlMetadataOp : Op<PlantumlDialect, "metadata", [SemanticMetadata]> {
  let arguments = !con((ins PlantumlMetadataAttr:$metadata), arg_provenance.args);
  let results = (outs PlantumlMetadataType:$result);
}

def PlantumlExtensionOp : Op<PlantumlDialect, "extension", [SemanticMetadata]> {
  let arguments = !con((ins PlantumlExtensionAttr:$extension), arg_provenance.args);
  let results = (outs PlantumlExtensionType:$result);
}

// --- TextUSM -------------------------------------------------------------

def TextusmKindAttr : EnumAttr<"textusm_kind", [
  "userstorymap", "mindmap", "sequence", "table", "er", "kanban", "freeform"
]> { let summary = "TextUSM document kind"; }

def TextusmSourceAttr : StructAttr<"textusm_source", [
  (key "kind", "textusm_kind", 1),
  (key "raw", "str", 1),
  (key "body", "str", 1),
  (key "lines", "i64", 0),
  (key "header_line", "i64", 0),
  (key "comments", "list", 0),
  (key "properties", "dict", 0)
]> { let summary = "TextUSM lossless raw source/comments/properties"; }

def TextusmSourceOp : Op<TextusmDialect, "source", [SemanticMetadata]> {
  let arguments = !con((ins TextusmSourceAttr:$source), arg_provenance.args);
  let results = (outs TextusmSourceType:$result);
}
