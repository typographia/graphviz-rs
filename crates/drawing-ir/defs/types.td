// Shared SSA value types.  Type names print as !<typeName>.
def AnyType : Type<"any"> { let summary = "any value"; }
def TokenType : Type<"token"> { let summary = "effect token"; }

// PlanIR (presentation/document planning layer).
def PlanDeckType : Type<"plan.deck">;
def PlanSlideType : Type<"plan.slide">;
def PlanThemeType : Type<"plan.theme">;
def PlanResourceType : Type<"plan.resource">;
def PlanBindingType : Type<"plan.binding">;

// DiagramIR / GraphIR (DOT, Mermaid, PlantUML, D2, DrawingML import).
def DiagramDocumentType : Type<"diagram.document">;
def DiagramPageType : Type<"diagram.page">;
def DiagramNodeType : Type<"diagram.node">;
def DiagramEdgeType : Type<"diagram.edge">;
def DiagramClusterType : Type<"diagram.cluster">;

// LayoutIR (engines return geometry only).
def LayoutGraphType : Type<"layout.graph">;
def LayoutPageType : Type<"layout.page">;
def LayoutNodeType : Type<"layout.node">;
def LayoutEdgeType : Type<"layout.edge">;
def LayoutClusterType : Type<"layout.cluster">;
def LayoutDiagnosticType : Type<"layout.diagnostic">;

// DrawIR / SceneIR (render backends consume only laid-out drawing IR).
def DrawSceneType : Type<"draw.scene">;
def DrawPageType : Type<"draw.page">;
def DrawGroupType : Type<"draw.group">;
def DrawTextType : Type<"draw.text">;
def DrawShapeType : Type<"draw.shape">;
def DrawPathType : Type<"draw.path">;
def DrawImageType : Type<"draw.image">;
def DrawConnectorType : Type<"draw.connector">;
def DrawMetadataType : Type<"draw.metadata">;
def DrawItemType : Type<"draw.item">;

// PPTX / DrawingML package layer.
def PptxDeckType : Type<"pptx.deck">;
def PptxSlideType : Type<"pptx.slide">;
def PptxMasterType : Type<"pptx.master">;
def PptxLayoutType : Type<"pptx.layout">;
def PptxPlaceholderType : Type<"pptx.placeholder">;
def PptxNativeObjectType : Type<"pptx.native_object">;
def PptxNotesType : Type<"pptx.notes">;
def PptxMotionType : Type<"pptx.motion">;

// Semantic content types for non-graph diagram families.
def DiagramTextType : Type<"diagram.text">;
def DiagramChartType : Type<"diagram.chart">;
def DiagramTableType : Type<"diagram.table">;
def DiagramFormulaType : Type<"diagram.formula">;
def DiagramBoardType : Type<"diagram.board">;
def DiagramUiType : Type<"diagram.ui">;
def DrawTableType : Type<"draw.table">;
def DrawChartType : Type<"draw.chart">;
def DrawFormulaType : Type<"draw.formula">;
def DrawMediaType : Type<"draw.media">;
def PptxThemeType : Type<"pptx.theme">;
def PptxHyperlinkType : Type<"pptx.hyperlink">;
def PptxTransitionType : Type<"pptx.transition">;
def PptxMediaType : Type<"pptx.media">;

// SysML v2 / KerML modeling dialect (SysMD-style executable models).
def SysmlPackageType : Type<"sysml.package">;
def SysmlDefinitionType : Type<"sysml.definition">;
def SysmlUsageType : Type<"sysml.usage">;
def SysmlFeatureType : Type<"sysml.feature">;
def SysmlPortType : Type<"sysml.port">;
def SysmlConnectionType : Type<"sysml.connection">;
def SysmlRequirementType : Type<"sysml.requirement">;
def SysmlConstraintType : Type<"sysml.constraint">;
def SysmlCalculationType : Type<"sysml.calculation">;
def SysmlStateType : Type<"sysml.state">;
def SysmlTransitionType : Type<"sysml.transition">;
def SysmlViewType : Type<"sysml.view">;

// OPM (Object-Process Methodology, ISO 19450) dialect shared with the OPM/SysML editor.
def OpmThingType : Type<"opm.thing">;
def OpmStateType : Type<"opm.state">;
def OpmLinkType : Type<"opm.link">;
def OpmOpdType : Type<"opm.opd">;
def OpmOplType : Type<"opm.opl">;

// Penrose (domain/substance/style + optimizer/renderer).
def PenroseDomainType : Type<"penrose.domain">;
def PenroseSubstanceType : Type<"penrose.substance">;
def PenroseStyleType : Type<"penrose.style">;
def PenroseProgramType : Type<"penrose.program">;
def PenroseShapeType : Type<"penrose.shape">;
def PenroseLabelType : Type<"penrose.label">;
def PenroseOptimizationType : Type<"penrose.optimization">;
def PenroseVariationType : Type<"penrose.variation">;

// PaperDraw (research-paper figures/tables harness).
def PaperDrawPlanType : Type<"paperdraw.plan">;
def PaperDrawFigureType : Type<"paperdraw.figure">;
def PaperDrawTableType : Type<"paperdraw.table">;
def PaperDrawArtistType : Type<"paperdraw.artist">;
def PaperDrawProofreadType : Type<"paperdraw.proofread">;
def PaperDrawInstallType : Type<"paperdraw.install">;
def PaperDrawReferenceType : Type<"paperdraw.reference">;
def PaperDrawPreferenceType : Type<"paperdraw.preference">;
def PaperDrawLaTeXSourceType : Type<"paperdraw.latex_source">;

// Unified pipeline IR (frontend-agnostic lowering contract).
def PipelineDocumentType : Type<"pipeline.document">;
def PipelineStageType : Type<"pipeline.stage">;
def PipelineArtifactType : Type<"pipeline.artifact">;
def PipelineLayerStackType : Type<"pipeline.layer_stack">;

// Layer management IR (stack/tree/order/compositing/inheritance).
def LayerStackType : Type<"layer.stack">;
def LayerGroupType : Type<"layer.group">;
def LayerItemType : Type<"layer.item">;
def LayerRefType : Type<"layer.ref">;
def LayerOrderType : Type<"layer.order">;

// Type groups: one named definition per semantic family.  Ports reference a
// group instead of re-enumerating its members, so contracts that must agree
// (pipeline stage sources, edge endpoints, lowering inputs) cannot drift.
class TypeGroup<list<Type> ts> { list<Type> types = ts; }
def DiagramElementTypes : TypeGroup<[DiagramNodeType, DiagramTextType, DiagramTableType, DiagramChartType, DiagramFormulaType, DiagramBoardType, DiagramUiType]>;

// Dialect-owned feature ops (same module as diagram.*, referenced by SSA operands).
def D2MetadataType : Type<"d2.metadata">;
def D2ImageType : Type<"d2.image">;
def D2SqlTableType : Type<"d2.sql_table">;
def D2ClassType : Type<"d2.class">;
def D2SequenceType : Type<"d2.sequence">;
def MermaidSourceType : Type<"mermaid.source">;
def MermaidGitGraphType : Type<"mermaid.gitgraph">;
def MermaidPacketType : Type<"mermaid.packet">;
def MermaidNoteType : Type<"mermaid.note">;
def MermaidRequirementType : Type<"mermaid.requirement">;
def MermaidArchitectureType : Type<"mermaid.architecture">;
def PlantumlNoteType : Type<"plantuml.note">;
def PlantumlArchitectureType : Type<"plantuml.architecture">;
def PlantumlMetadataType : Type<"plantuml.metadata">;
def PlantumlExtensionType : Type<"plantuml.extension">;
def TextusmSourceType : Type<"textusm.source">;
def DiagramEdgeEndpointTypes : TypeGroup<!listconcat([DiagramClusterType], DiagramElementTypes.types)>;
def DiagramContentTypes : TypeGroup<!listconcat([DiagramDocumentType, DiagramPageType, DiagramEdgeType, DiagramClusterType], DiagramElementTypes.types)>;
def LayoutContentTypes : TypeGroup<[LayoutGraphType, LayoutPageType, LayoutNodeType, LayoutEdgeType, LayoutClusterType, LayoutDiagnosticType]>;
def DrawContentTypes : TypeGroup<[DrawSceneType, DrawPageType, DrawGroupType, DrawShapeType, DrawPathType, DrawTextType, DrawImageType, DrawConnectorType, DrawTableType, DrawChartType, DrawFormulaType, DrawMediaType, DrawMetadataType]>;
def LayerContentTypes : TypeGroup<[LayerStackType, LayerGroupType, LayerItemType, LayerRefType, LayerOrderType]>;
def PptxPackageTypes : TypeGroup<[PptxDeckType, PptxSlideType]>;
def SysmlFeatureLikeTypes : TypeGroup<[SysmlFeatureType, SysmlPortType, SysmlUsageType]>;
