// Primitive attributes.
def StrAttr : Attr<"str"> { let summary = "UTF-8 string"; }
def BoolAttr : Attr<"bool"> { let summary = "boolean"; }
def I64Attr : Attr<"i64"> { let summary = "64-bit signed integer"; }
def F64Attr : Attr<"f64"> { let summary = "IEEE-754 binary64"; }
def UnitAttr : Attr<"unit"> { let summary = "unit marker"; }

// Structured drawing/PPT attributes.
def GeometryAttr : Attr<"geometry"> { let summary = "node/item geometry (bbox, shape, record rects, polygon)"; }
def PointAttr : StructAttr<"point", [(key "x", "f64", 1), (key "y", "f64", 1)]> { let summary = "2D point (x,y) in logical units"; }
def SizeAttr : StructAttr<"size", [(key "width", "f64", 1), (key "height", "f64", 1)]> { let summary = "width/height in logical units"; }
def BoxAttr : StructAttr<"box", [(key "x", "f64", 1), (key "y", "f64", 1), (key "w", "f64", 1), (key "h", "f64", 1)]> { let summary = "axis-aligned bounding box (x, y, w, h)"; }
def TransformAttr : Attr<"transform"> { let summary = "affine transform (translate/rotate/scale/mirror)"; }
def CanvasAttr : StructAttr<"canvas", [(key "width", "f64", 1), (key "height", "f64", 1), (key "unit", "str", 1), (key "dpi", "f64", 0)], open = 1> { let summary = "viewBox + physical size + unit (px/pt/emu); open: frontends may add viewBox/page attributes"; }
def ColorAttr : Attr<"color"> { let summary = "color token or RGBA"; }
def FillAttr : Attr<"fill"> { let summary = "solid/gradient/pattern fill"; }
def StrokeAttr : Attr<"stroke"> { let summary = "stroke paint/width/dash/cap/join/arrows"; }
def FontAttr : Attr<"font"> { let summary = "font stack/roles/sizes/fallback"; }
def TextRunAttr : Attr<"text_run"> { let summary = "single text run: text + style + x/y baseline"; }
def TextLayoutAttr : Attr<"text_layout"> { let summary = "text lines/frames + text_flow"; }
def SplineAttr : Attr<"spline"> { let summary = "Bezier spline list + arrow endpoints"; }
def PortAttr : Attr<"port"> { let summary = "port/compass anchor reference"; }
def StyleAttr : Attr<"style"> { let summary = "resolved style tokens + optional theme references"; }
def MetadataAttr : Attr<"metadata"> { let summary = "rendering-neutral semantic metadata (data-pptx-* equivalent)"; }
def ProvenanceAttr : StructAttr<"provenance", [(key "file", "str", 0), (key "line", "i64", 0), (key "col", "i64", 0), (key "frontend", "str", 0), (key "input", "str", 0), (key "command", "str", 0), (key "tool", "str", 0)], open = 1> { let summary = "where a value came from: source file/line/col and frontend id for parsed content; input artifact, command and tool version for pipeline stages (open: dialects may add keys)"; }
def BindingAttr : Attr<"binding"> { let summary = "PlanIR binding kind/target/required"; }
def RelationshipsAttr : Attr<"relationships"> { let summary = "semantic relationships: order/link/parent/membership/contrast/overlap"; }
def ImageResourceAttr : Attr<"image_resource"> { let summary = "image resource row: path/dimensions/purpose/type/crop/acquire/status"; }
def ThemeAttr : Attr<"theme"> { let summary = "theme color roles + typography/spacing anchors"; }
def TypographyAttr : Attr<"typography"> { let summary = "font stack + size hierarchy anchors"; }
def CropPolicyAttr : Attr<"crop_policy"> { let summary = "adaptive | no-crop"; }
def FidelityLevelAttr : EnumAttr<"fidelity_level", ["NativeStable", "NativeNormalized", "Approximate", "BakeRequired", "SidecarPackage", "DirectPreservation", "Unsupported"]> { let summary = "ppt-master fidelity vocabulary (closed)"; }
def FidelityAttr : StructAttr<"fidelity", [(key "level", "fidelity_level", 1)]> { let summary = "render fidelity of an element; level is a closed fidelity_level"; }
def MediaKindAttr : EnumAttr<"media_kind", ["audio", "video"]> { let summary = "media kind (closed)"; }
def StructureModeAttr : EnumAttr<"structure_mode", ["flat", "structured", "baseline", "preserve"]> { let summary = "PPTX package structure mode (closed)"; }
def PackageKindAttr : EnumAttr<"package_kind", ["pptx"], open = 1> { let summary = "package kind: pptx today, extensible (open)"; }
def MotionAttr : Attr<"motion"> { let summary = "animation/transition semantic hints"; }
def NativeDataRefAttr : Attr<"native_data_ref"> { let summary = "chart/table/formula sidecar data reference"; }
def FallbackHashAttr : Attr<"fallback_hash"> { let summary = "canonical sha256 of the visible fallback subtree"; }
def ConstraintAttr : Attr<"constraint"> { let summary = "layout constraints (rank/constraint/weight/align/pin)"; }
def DiagnosticAttr : Attr<"diagnostic"> { let summary = "diagnostic level/message/anchor"; }
def LayoutOptionsAttr : Attr<"layout_options"> { let summary = "engine options common denominator + engine_specific map"; }
def SplineKindAttr : Attr<"spline_kind"> { let summary = "line/polyline/curved/ortho routing kind"; }

// Unified semantic/coverage attributes (all structured values are Attr::Dict).
def ElementKindAttr : Attr<"element_kind"> { let summary = "semantic element kind (actor/class/state/entity/lifeline/note/task/...)" ; }
def PayloadAttr : Attr<"payload"> { let summary = "structured semantic payload (fields/methods/actions/notes/attrs)" ; }
def SequenceAttr : Attr<"sequence"> { let summary = "sequence message metadata (kind/arrow/activation/number/participant refs)" ; }
def FragmentAttr : Attr<"fragment"> { let summary = "combined fragment (alt/opt/loop/par/ref/critical/break/rect) guards/operands" ; }
def ActivityAttr : Attr<"activity"> { let summary = "activity/BPM node metadata (action/decision/fork/join/event/gateway/partition)" ; }
def StateAttr : Attr<"state"> { let summary = "state/transition metadata (entry/exit/do/guard/effect/history/choice)" ; }
def ClassMemberAttr : Attr<"class_member"> { let summary = "class/object/entity member (visibility/static/abstract/type/params/return)" ; }
def RelationKindAttr : Attr<"relation_kind"> { let summary = "relation kind (association/aggregation/composition/generalization/include/extend/...)"; }
def ChartAttr : Attr<"chart"> { let summary = "chart data/style (pie/xy/quadrant/gantt/timeline/sankey/radar/treemap/journey/git/...)"; }
def TableAttr : Attr<"table"> { let summary = "table/grid/erd/strip/table-like UI data (columns/rows/cells/spans/styles)"; }
def UiAttr : Attr<"ui"> { let summary = "salt/wireframe UI mockup tree (fields/buttons/tabs/trees/scroll/scrollable)"; }
def BoardAttr : Attr<"board"> { let summary = "kanban/board columns/cards/actions"; }
def FormulaAttr : Attr<"formula"> { let summary = "math/LaTeX/formula source and display mode"; }
def TextKindAttr : Attr<"text_kind"> { let summary = "text/structured content kind (json/yaml/ebnf/regex/creole/hcl/code/markdown/plain)"; }
def EffectAttr : Attr<"effect"> { let summary = "shadow/glow/reflection/blur/filter/mask effects + BakeRequired policy"; }
def HyperlinkAttr : Attr<"hyperlink"> { let summary = "hyperlink target (slide ref or URI) + label/anchor"; }
def ClipAttr : Attr<"clip"> { let summary = "clip path/region and shape clip"; }
def GradientAttr : Attr<"gradient"> { let summary = "linear/radial gradient stops/angle/focus"; }
def PatternAttr : Attr<"pattern"> { let summary = "pattern/hatch/tile fill"; }
def LayerAttr : StructAttr<"layer", [(key "stack", "str", 0), (key "group", "str", 0), (key "role", "str", 0), (key "z", "i64", 0)]> { let summary = "per-primitive layer attribution; stack/group are id references into the LayerIR tree (weak symbol refs, no SSA operand edge); role is a soft fallback when no LayerIR tree exists"; }
def UpgradeAttr : Attr<"upgrade"> { let summary = "typography/font upgrade reference (non-binding stack replacement)"; }
def NoteAttr : Attr<"note"> { let summary = "speaker/annotator note and positioning"; }
def CategoryAttr : Attr<"category"> { let summary = "category/classifier/section/group label"; }
def TimingAttr : Attr<"timing"> { let summary = "timing diagram lanes/intervals/values/messages"; }
def PacketAttr : Attr<"packet"> { let summary = "packet/bitfield rows and width metadata"; }
def EbnfAttr : Attr<"ebnf"> { let summary = "EBNF rule/expression payload"; }
def RegexAttr : Attr<"regex"> { let summary = "regex railroad diagram payload"; }
def ArchitectureAttr : Attr<"architecture"> { let summary = "architecture/C4/deployment boundary/icon/technology metadata"; }
def EntityAttr : Attr<"entity"> { let summary = "ER/class entity fields/keys/types/relations"; }
def RequirementAttr : Attr<"requirement"> { let summary = "requirement id/text/risk/verifyMethod"; }
def GitGraphAttr : Attr<"gitgraph"> { let summary = "git graph commit/branch/tag/merge/cherry-pick metadata"; }
def JourneyAttr : Attr<"journey"> { let summary = "user journey task/score/actors metadata"; }
def TimelineAttr : Attr<"timeline"> { let summary = "timeline period/events/sections metadata"; }
def ScreenAttr : Attr<"screen"> { let summary = "UI screen/board/slide/canvas grouping metadata"; }
def AnnotationAttr : Attr<"annotation"> { let summary = "visual annotation/comment/badge/tag"; }
def TransitionAttr : Attr<"transition"> { let summary = "slide transition semantic hint"; }

def QualifiedNameAttr : Attr<"qualified_name"> { let summary = "qualified name / namespace path"; }
def MultiplicityAttr : Attr<"multiplicity"> { let summary = "lower..upper multiplicity bounds"; }
def ExpressionAttr : Attr<"expression"> { let summary = "expression/calculation/constraint source and evaluation metadata"; }
def VisibilityAttr : Attr<"visibility"> { let summary = "public/protected/private/package visibility"; }
def DirectionAttr : Attr<"direction"> { let summary = "in/out/inout direction for ports/flows"; }
def UnitMeasureAttr : Attr<"unit_measure"> { let summary = "measurement unit and unit dimension"; }
def RangeAttr : Attr<"range"> { let summary = "value/quantity range and oneOf/productOverParts expression metadata"; }
def ViewAttr : Attr<"view"> { let summary = "SysML view/diagram kind (BDD/IBD/state/activity/requirement/parametric/sequence/use_case/timing) and projection rules"; }
def ConnectionAttr : Attr<"connection"> { let summary = "connection/interface/flow/allocation endpoints, ports and payload"; }
def StateMachineAttr : Attr<"state_machine"> { let summary = "state machine/transition entry/do/exit/trigger/guard/effect"; }

def OpmKindAttr : Attr<"opm_kind"> { let summary = "OPM thing/link kind (object/process; structural/procedural link)"; }
def OpmAttributesAttr : Attr<"opm_attributes"> { let summary = "OPM essence/affiliation/perseverance/valueType/statesOpen/duration"; }
def OpmStateMarkerAttr : Attr<"opm_state_marker"> { let summary = "OPM state markers (initial/final/default/successive/partial)"; }
def OpmLinkModifiersAttr : Attr<"opm_link_modifiers"> { let summary = "OPM link modifiers (card/label/blabel/prob/where/path/cond/evt/not/bi/logic/duration)"; }
def OpmDurationAttr : Attr<"opm_duration"> { let summary = "OPM duration bounds min/nominal/max/unit"; }
def OpmZoomAttr : Attr<"opm_zoom"> { let summary = "OPM OPD zoom/unfold/fold/visible configuration"; }
def OpmSentenceAttr : Attr<"opm_sentence"> { let summary = "OPM OPL sentence projection"; }

// Penrose attributes.
def PenroseDomainProgramAttr : Attr<"penrose_domain_program"> { let summary = "Penrose domain DSL: types/predicates/functions"; }
def PenroseSubstanceProgramAttr : Attr<"penrose_substance_program"> { let summary = "Penrose substance DSL: declarations/predicates/autolabel"; }
def PenroseStyleProgramAttr : Attr<"penrose_style_program"> { let summary = "Penrose style DSL: canvas/forall/where/shape assignments"; }
def PenroseSelectorAttr : Attr<"penrose_selector"> { let summary = "Penrose style selector forall/where clause"; }
def PenroseBlockAttr : Attr<"penrose_block"> { let summary = "Penrose style block: shape assignments/constraints/objectives/layering"; }
def PenroseOptimizationAttr : Attr<"penrose_optimization"> { let summary = "Penrose ensure/encourage objective and optimizer state"; }
def PenroseVariationAttr : Attr<"penrose_variation"> { let summary = "Penrose deterministic variation seed/name"; }
def PenroseShapeAttr : Attr<"penrose_shape"> { let summary = "Penrose rendered shape properties (circle/rectangle/path/equation/group/image)"; }
def PenroseLabelAttr : Attr<"penrose_label"> { let summary = "Penrose equation/text label and LaTeX/MathJax metadata"; }

// PaperDraw attributes.
def PaperDrawKindAttr : Attr<"paperdraw_kind"> { let summary = "first-figure/experiment/table/appendix figure kind"; }
def PaperDrawPlanAttr : Attr<"paperdraw_plan"> { let summary = "experiment figure/table overall plan: conclusion/data/type/width/color"; }
def PaperDrawFigurePlanAttr : Attr<"paperdraw_figure_plan"> { let summary = "single figure plan: content/composition/colors/labels"; }
def PaperDrawTablePlanAttr : Attr<"paperdraw_table_plan"> { let summary = "experiment table plan: columns/rows/caption/notes"; }
def PaperDrawReferenceAttr : Attr<"paperdraw_reference"> { let summary = "reference figure(s) and learned aesthetic standard"; }
def PaperDrawPreferenceAttr : Attr<"paperdraw_preference"> { let summary = "aesthetic preferences: color/typeface/icons/density/anti-AI-habits"; }
def PaperDrawArtistVariantAttr : Attr<"paperdraw_artist_variant"> { let summary = "independent artist/model variant and selection status"; }
def PaperDrawProofreadAttr : Attr<"paperdraw_proofread"> { let summary = "fact/technical proofread findings and fixes"; }
def PaperDrawInstallAttr : Attr<"paperdraw_install"> { let summary = "LaTeX install target/source file/figure environment"; }
def PaperDrawLaTeXSourceAttr : Attr<"paperdraw_latex_source"> { let summary = "LaTeX paper/source excerpt and figure environment metadata"; }

// Unified pipeline attributes.
def PipelineStageAttr : Attr<"pipeline_stage"> { let summary = "pipeline stage: parse/normalize/lower/layout/layerize/materialize/render/package"; }
def FrontendAttr : StructAttr<"frontend", [(key "id", "str", 1), (key "aliases", "list", 0)]> { let summary = "frontend id and aliases"; }
def LoweringRuleAttr : StructAttr<"lowering_rule", [(key "name", "str", 1), (key "source", "str", 1), (key "target", "str", 1)]> { let summary = "named lowering pass with source and target dialects"; }
def PipelineOptionsAttr : StructAttr<"pipeline_options", [(key "deterministic", "bool", 1), (key "diagnostics", "str", 0)]> { let summary = "pipeline stage options: deterministic is mandatory, diagnostics policy (fail-closed)"; }
def BytesAttr : Attr<"bytes"> { let summary = "raw bytes payload (non-UTF-8 text, embedded media, opaque body); canonical text form bytes\"..\" (lowercase hex)"; }

// Layer management attributes.
def LayerStackAttr : StructAttr<"layer_stack", [(key "order", "str", 1), (key "default_visibility", "str", 0)]> { let summary = "layer stack order (comma-separated bottom-to-top) and default visibility"; }
def LayerGroupAttr : StructAttr<"layer_group", [(key "expanded", "bool", 0)]> { let summary = "layer group tree metadata"; }
def LayerItemAttr : StructAttr<"layer_item", [(key "element", "str", 1), (key "kind", "str", 1)]> { let summary = "layer item binding to a DrawIR/diagram element (element id and op kind)"; }
def LayerRefAttr : StructAttr<"layer_ref", [(key "target", "str", 1), (key "instance", "str", 0)]> { let summary = "shared layer reference: target layer id and instance id"; }
def BlendAttr : StructAttr<"blend", [(key "mode", "str", 1), (key "opacity", "f64", 0)]> { let summary = "blend mode and opacity"; }
def LayerVisibilityAttr : StructAttr<"layer_visibility", [(key "visible", "bool", 0), (key "locked", "bool", 0), (key "printable", "bool", 0), (key "exportable", "bool", 0)]> { let summary = "visible/hidden/locked/printable/exportable flags"; }
def CompositingAttr : StructAttr<"compositing", [(key "isolation", "bool", 0), (key "clip", "str", 0), (key "mask", "str", 0), (key "alpha", "f64", 0)]> { let summary = "isolation, clip, mask and alpha compositing"; }
def LayerInheritanceAttr : StructAttr<"layer_inheritance", [(key "transform", "str", 0), (key "style", "str", 0), (key "clip", "str", 0)]> { let summary = "inherited transform/style/clip policy"; }
def LayerOrderAttr : StructAttr<"layer_order", [(key "kind", "str", 1), (key "target", "str", 0), (key "z", "i64", 0)]> { let summary = "explicit ordering constraint (kind: before/after/inside; target layer; z)"; }

// Shared argument fragments, composed with !con.  An op that has an id, a
// provenance, or an id-based container reference pulls the same fragment, so
// spelling and kind are defined exactly once (the id-ref family also encodes
// the ownership policy: child->parent is always an id weak reference).
class Fragment<dag d> { dag args = d; }
def arg_id          : Fragment<(ins StrAttr:$id)>;
def arg_page_id     : Fragment<(ins OptionalAttr<StrAttr>:$page_id)>;
def arg_parent_id   : Fragment<(ins OptionalAttr<StrAttr>:$parent_id)>;
def arg_owner_id    : Fragment<(ins OptionalAttr<StrAttr>:$owner_id)>;
def arg_document_id : Fragment<(ins OptionalAttr<StrAttr>:$document_id)>;
def arg_metadata    : Fragment<(ins OptionalAttr<MetadataAttr>:$metadata)>;
def arg_provenance  : Fragment<(ins OptionalAttr<ProvenanceAttr>:$provenance)>;
def arg_z           : Fragment<(ins OptionalAttr<I64Attr>:$z)>;
def arg_transform   : Fragment<(ins OptionalAttr<TransformAttr>:$transform)>;
def arg_clip        : Fragment<(ins OptionalAttr<ClipAttr>:$clip)>;
def arg_layer       : Fragment<(ins OptionalAttr<LayerAttr>:$layer)>;
def arg_fidelity    : Fragment<(ins OptionalAttr<FidelityAttr>:$fidelity)>;
