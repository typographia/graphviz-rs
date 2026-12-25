//! drawing-ir: unified Drawing IR for graphviz-rs and the wider text2graph /
//! presentation ecosystem.
//!
//! Layers (dialects) are defined in TableGen (crates/drawing-ir/defs/ir.td)
//! and validated against a generated schema (src/schema_gen.rs):
//! - plan.*     optional presentation planning IR (PPT design_spec/spec_lock)
//! - diagram.*  semantic graph/drawing IR produced by frontends
//! - layout.*   geometry-only output of layout engines
//! - draw.*     backend-neutral primitives / SceneIR consumed by renderers
//! - pptx.*     DrawingML/PPTX package structure (render backend contract)
//! - frontend:: generic text2ir contract/registry (`TextFrontend`, `FrontendRegistry`).
//!
//! Runtime has zero external dependencies; llvm-tblgen is only used at
//! generation time (cargo run -p drawing-ir-tblgen).  Canonical text is an
//! MLIR-generic-style form and binary serialization is an LLVM-bitstream-style
//! container (blocks/records/VBR, magic + format version).

#![forbid(unsafe_code)]

pub mod bitcode;
pub mod cache;
pub mod continuity;
pub mod datapar;
pub mod delta;
pub mod delta_chunk;
pub mod dense;
pub mod diagram_chunk;
pub mod diff;
pub mod emit;
pub mod features;
pub mod frontend;
pub mod incremental;
pub mod ir;
pub mod layout_bridge;
pub mod layout_chunk;
pub mod layout_engine;
pub mod layout_problem;
pub mod layout_state;
pub mod model;
pub mod op_storage;
pub mod pages;
pub mod pass;
pub mod path;
pub mod pipeline;
pub mod schema_gen;
pub mod semantics;
pub mod session;
pub mod slo;
pub mod svg;
pub mod symbols;
pub mod text;
pub mod text_metrics;
pub mod tween;
pub mod verify;

pub use bitcode::{decode as decode_bitcode, encode as encode_bitcode};
pub use cache::{
    ChunkAnalysisCache, ChunkChangeLog, ChunkChanges, ChunkDependency, ChunkFingerprint,
    InvalidationReport, LABEL_SIZES_ANALYSIS, LabelSizes, RevisionToken,
};
pub use continuity::{ContinuityOutput, ContinuityRequest, layout_with_continuity};
pub use delta::{ElementDelta, ElementGeometry, ElementKind, LayoutDelta};
pub use delta_chunk::LayoutDeltaChunk;
pub use dense::{DenseBytes, DenseF64, DenseI64, DenseU32};
pub use diagram_chunk::{
    AttrRow, AttrRowSpan, AttrTableRange, AttrValue, DiagramChunk, DiagramChunkBuilder,
    DiagramChunkError, DiagramEdge, DiagramEvent, DiagramGraph, DiagramHeader, DiagramNode,
    GraphRecord,
};
pub use diff::{
    ChunkDiff, OpLocation, PathStep, StructuralChange, StructuralDiff, chunk_content_hash,
};
pub use features::{
    entity, fragment, members, sequence_message, sequence_participant, sequence_participant_named,
};
pub use frontend::{FrontendError, FrontendOptions, FrontendRegistry, TextFrontend, text_to_ir};
pub use incremental::{IncrementalError, ModuleEditor, append_region, operation_identity};
pub use ir::{
    Cell, Chunk, ChunkBuilder, ChunkDir, ChunkError, ChunkId, ChunkKind, ChunkRef, ColumnSpec,
    ColumnType, ContainerView, ElementId, Index, Manifest, Pool, RecordPtr, StorageModule,
    SymbolId, SymbolTable, encode_container,
};
pub use layout_bridge::{EngineValue, LayoutBridgeError, LayoutEngineOptions, RankDir};
pub use layout_chunk::{LayoutChunk, LayoutChunkError};
pub use layout_engine::{
    Capabilities, EngineOptions, Feature, IncrementalPolicy, LayoutAlgorithm, LayoutError,
    LayoutPipelineOutput, PostPass, PostPassChain, check_capabilities, layout_diagram_container,
    layout_diagram_module, layout_diagram_module_verified, layout_diagram_storage, negotiate,
    negotiate_composition, negotiate_requirements, required_features, run_layout_pipeline,
    validate_input,
};
pub use layout_problem::{
    ConstraintTarget, ConstraintValue, CsrRange, LayoutConstraint, LayoutEndpoint, LayoutLabel,
    LayoutPort, LayoutProblem, LayoutResult, LayoutSize, LayoutState, PlacedCluster, PlacedEdge,
    PlacedNode, Point, ProblemCluster, ProblemEdge, ProblemNode, SplineKind,
};
pub use layout_state::{
    LayoutBoxSink, LayoutPolygonSink, LayoutSplineSink, LayoutStateBuilder, LayoutStateChunk,
    LayoutStateData, LayoutStateMeta, LayoutStateView, StateAnchor, StateBezier, StateBox,
    StateChannel, StateCluster, StateNodeGeom, StatePoint, StatePolygon, StateSpline,
};
pub use model::{Attr, Module, Operation, Region, Span, Type, ValueId};
pub use op_storage::{
    DenseArrayColumn, DenseArrayValues, OperationStorage, OperationView, StorageError,
    decode_operation, decode_operation_storage, decode_operations, decode_operations_storage,
    decode_patch, encode_operation, encode_operation_storage, encode_operations,
    encode_operations_storage, encode_patch, op_column_spec, patch_column_spec,
};
pub use pages::{PageEntry, PageError, PageKind, PageSize, PagedContainer, encode_paged};
pub use pass::{
    AnalysisManager, Anchor, AnchorKind, AtomicPass, ChangeLog, Entry, ExecutionScope, IRMapping,
    IrModulePass, IrPassManager, LayoutPass, LayoutPassManager, LayoutScope, Pass, PassContext,
    PassError, PassManager, PassOptions, Schedule, TraceKind, TraceNode, algorithm_layout_schedule,
    expand_layout_entry, layout_scope_hash, schedule_from_algorithm_entries,
};
pub use pipeline::{
    ArtifactMetadata, FidelityLevel, LayoutOptions, LegalityReport, LoweringBodyFn,
    LoweringContext, LoweringLegalityFn, LoweringResult, LoweringRule, LoweringRuleRegistry,
    LoweringStep, PipelineError, PipelineStage, StageCallback, StageHashes, dot_default_schedule,
    trace_schedule, validate_layout_options,
};
pub use semantics::{
    Cardinality, CardinalityValue, ChartInfo, ChartSeries, ClassMember, ClassMemberKind,
    EntityField, LabelFormat, PieSlice, RelationInfo, SequenceFragment, SequenceMessage,
    SequenceMessageKind, SequenceModel, SequenceParticipant, TableColumn, TableInfo, chart_info,
    class_members, entity_fields, label_format, relation_info, sequence_model, table_info,
};
pub use session::{DEFAULT_REGENERATE_APPEND_FACTOR, RenderFingerprint, RevisionInfo, Session};
pub use slo::{DEFAULT_NODE_COUNT, DEFAULT_REVISION_COUNT, LatencyStats, SloReport};
pub use svg::{
    SvgRenderError, render_svg, render_svg_container, render_svg_container_str, render_svg_storage,
    render_svg_storage_str, render_svg_str, render_svg_str_verified, render_svg_verified,
};
pub use symbols::{DuplicateIdentity, OpPath, ScopeSymbols};
pub use text::{
    parse_attr_canonical, parse_generic, parse_generic_checked, print_attr_canonical,
    print_generic, semantic_hash, validate_generic_module,
};
pub use text_metrics::{FontSpec, FontSpecError, MemoizedMetrics, TextMeasurement, TextMetrics};
pub use tween::{
    ClusterFrame, Easing, EdgeFrame, MAX_RESAMPLE_SEGMENTS, NodeFrame, TweenChunkError, TweenFrame,
    enter_exit_opacity, interpolate_box, interpolate_optional_point, interpolate_point,
    interpolate_route, interpolate_value, resample_polyline, sanitize_progress,
    tween_layout_chunks, tween_layouts,
};
pub use verify::{
    VerifiedModule, VerifiedModuleError, VerifyError, VerifyScratch, debug_assert_valid,
    verify_at_boundary, verify_container_at_boundary, verify_container_with_scratch, verify_module,
    verify_storage_at_boundary, verify_storage_with_scratch, verify_with_scratch,
};

pub const FORMAT_VERSION: u32 = bitcode::FORMAT_VERSION;
