use drawing_ir::layout_bridge::LayoutEngineOptions;
use drawing_ir::{
    Attr, EngineValue, FidelityLevel, FrontendError, FrontendOptions, FrontendRegistry,
    LayerStackSpec, LayoutBridgeError, LayoutCluster, LayoutEdge, LayoutEdgeLabel, LayoutGraph,
    LayoutNode, LayoutOptions, LayoutPort, LayoutResult, LayoutSize, LoweringRule,
    LoweringRuleRegistry, PipelineBuilder, PipelineError, PipelineOptions, PipelineStage,
    PlacedCluster, PlacedEdge, PlacedNode, Point, Provenance, RankDir, Span, SplineKind,
    TextFrontend, decode_bitcode, encode_bitcode, parse_generic, print_generic, semantic_hash,
    text_to_ir, verify_module,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

fn assert_ir_roundtrip(module: &drawing_ir::Module) {
    verify_module(module).unwrap_or_else(|errors| panic!("verify failed: {errors:?}"));
    let text = print_generic(module);
    let parsed = parse_generic(&text).unwrap_or_else(|err| panic!("parse failed: {err}"));
    verify_module(&parsed).unwrap_or_else(|errors| panic!("parsed verify failed: {errors:?}"));
    assert_eq!(print_generic(&parsed), text, "canonical text roundtrip");
    let bytes = encode_bitcode(module).unwrap_or_else(|err| panic!("encode failed: {err}"));
    let decoded = decode_bitcode(&bytes).unwrap_or_else(|err| panic!("decode failed: {err}"));
    assert_eq!(&decoded, module, "bitcode roundtrip");
    assert_eq!(
        semantic_hash(&parsed),
        semantic_hash(&decoded),
        "semantic hash after text/bitcode"
    );
}

fn full_pipeline(with_span: bool) -> drawing_ir::Module {
    let mut builder = PipelineBuilder::new("dot", PipelineOptions::default())
        .unwrap()
        .with_aliases(["gv", "graphviz"])
        .unwrap()
        .with_document_id("pipe-1")
        .unwrap()
        .with_provenance(
            Provenance::new()
                .with_tool("test-tool")
                .with_frontend("dot")
                .with_input("graph.gv")
                .with_command("dot -Tsvg"),
        );
    if with_span {
        builder = builder.with_span(Span {
            file: Some("graph.gv".to_string()),
            line: 3,
            column: 5,
        });
    }
    builder
        .normalize("dot-to-diagram")
        .unwrap()
        .lower("diagram-to-layout")
        .unwrap()
        .layout(
            "dot",
            "16.1.3",
            LayoutOptions::new()
                .rankdir("TB")
                .nodesep(18.0)
                .ranksep(36.0),
        )
        .unwrap()
        .layerize(
            LayerStackSpec::new(["background", "diagram", "annotation"])
                .with_default_visibility("visible"),
        )
        .unwrap()
        .materialize()
        .unwrap()
        .render("svg", "svg", Some(FidelityLevel::NativeStable))
        .unwrap()
        .package("pptx")
        .unwrap()
        .artifact(
            PipelineStage::Parse,
            Some(Attr::dict([
                ("kind", Attr::str("source")),
                ("payload", Attr::str("dot source")),
            ])),
        )
        .unwrap()
        .build()
        .unwrap()
}

fn stage_ops(module: &drawing_ir::Module) -> &[drawing_ir::Operation] {
    assert_eq!(module.ops.len(), 1);
    assert_eq!(module.ops[0].name, "pipeline.document");
    &module.ops[0].regions[0].ops
}

#[test]
fn builder_emits_verified_roundtrip_pipeline() {
    let module = full_pipeline(true);
    assert_ir_roundtrip(&module);

    let doc = &module.ops[0];
    assert_eq!(doc.name, "pipeline.document");
    assert_eq!(
        doc.results,
        vec![(0, drawing_ir::Type::new("pipeline.document"))]
    );
    assert_eq!(doc.span.as_ref().unwrap().line, 3);
    assert_eq!(doc.span.as_ref().unwrap().column, 5);
    let frontend = match doc.attrs.get("frontend").unwrap() {
        Attr::Dict(map) => map,
        other => panic!("frontend attr: {other:?}"),
    };
    assert_eq!(frontend.get("id"), Some(&Attr::str("dot")));
    assert_eq!(
        frontend.get("aliases"),
        Some(&Attr::Array(vec![Attr::str("gv"), Attr::str("graphviz")]))
    );
    let options = match doc.attrs.get("options").unwrap() {
        Attr::Dict(map) => map,
        other => panic!("options attr: {other:?}"),
    };
    assert_eq!(options.get("deterministic"), Some(&Attr::bool(true)));
    assert_eq!(options.get("diagnostics"), Some(&Attr::str("fail-closed")));
    let provenance = match doc.attrs.get("provenance").unwrap() {
        Attr::Dict(map) => map,
        other => panic!("provenance attr: {other:?}"),
    };
    assert_eq!(provenance.get("tool"), Some(&Attr::str("test-tool")));
    assert_eq!(provenance.get("input"), Some(&Attr::str("graph.gv")));
    assert_eq!(provenance.get("file"), Some(&Attr::str("graph.gv")));
    assert_eq!(provenance.get("line"), Some(&Attr::int(3)));

    let ops = stage_ops(&module);
    let names: Vec<&str> = ops.iter().map(|op| op.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "pipeline.normalize",
            "pipeline.lower",
            "pipeline.layout",
            "pipeline.layerize",
            "pipeline.materialize",
            "pipeline.render",
            "pipeline.package",
            "pipeline.artifact",
        ]
    );
    assert_eq!(
        ops.iter()
            .map(|op| op.attrs.get("id").cloned())
            .collect::<Vec<_>>(),
        (1..=8)
            .map(|i| Some(Attr::str(format!(
                "{}-{i}",
                names[i - 1].trim_start_matches("pipeline.")
            ))))
            .collect::<Vec<_>>()
    );
    assert_eq!(ops[0].operands, vec![0]);
    assert_eq!(
        ops[0].operand_types,
        vec![drawing_ir::Type::new("pipeline.document")]
    );
    assert_eq!(ops[1].operands, vec![1]);
    assert_eq!(ops[2].operands, vec![2]);
    assert_eq!(ops[3].operands, vec![3]);
    assert_eq!(ops[4].operands, vec![4]);
    assert_eq!(ops[5].operands, vec![5]);
    assert_eq!(ops[6].operands, vec![6]);
    assert!(ops[7].operands.is_empty());
    for (i, op) in ops.iter().enumerate() {
        assert_eq!(op.results[0].0, i as u32 + 1);
        assert_eq!(op.span.as_ref().unwrap().line, 3);
        let prov = match op.attrs.get("provenance").unwrap() {
            Attr::Dict(map) => map,
            other => panic!("stage provenance: {other:?}"),
        };
        assert_eq!(prov.get("tool"), Some(&Attr::str("test-tool")));
    }
    assert_eq!(
        ops[1].results[0].1,
        drawing_ir::Type::new("pipeline.artifact")
    );
    assert_eq!(
        ops[3].results[0].1,
        drawing_ir::Type::new("pipeline.layer_stack")
    );
    assert_eq!(ops[4].results[0].1, drawing_ir::Type::new("draw.scene"));
    assert_eq!(ops[2].attrs.get("engine"), Some(&Attr::str("dot")));
    assert_eq!(
        ops[2].attrs.get("engine_version"),
        Some(&Attr::str("16.1.3"))
    );
    assert_eq!(ops[5].attrs.get("renderer"), Some(&Attr::str("svg")));
    assert_eq!(ops[6].attrs.get("package_kind"), Some(&Attr::str("pptx")));
    assert_eq!(ops[7].attrs.get("artifact_kind"), Some(&Attr::str("parse")));
    assert_eq!(
        ops[7].attrs.get("payload"),
        Some(&Attr::dict([
            ("kind", Attr::str("source")),
            ("payload", Attr::str("dot source")),
        ]))
    );
}

#[test]
fn pipeline_is_deterministic_and_reports_artifacts() {
    let a = full_pipeline(false);
    let b = full_pipeline(false);
    assert_eq!(print_generic(&a), print_generic(&b));
    assert_eq!(semantic_hash(&a), semantic_hash(&b));
    assert_ir_roundtrip(&a);

    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let build = PipelineBuilder::new("dot", PipelineOptions::default())
        .unwrap()
        .with_callback(
            move |stage: PipelineStage, artifact: &drawing_ir::ArtifactMetadata| {
                sink.borrow_mut()
                    .push((stage, artifact.ssa_id, artifact.result_type.clone()));
                Ok(())
            },
        )
        .normalize("dot-to-diagram")
        .unwrap()
        .lower("diagram-to-layout")
        .unwrap()
        .layout("dot", "16.1.3", LayoutOptions::new())
        .unwrap()
        .layerize(LayerStackSpec::default())
        .unwrap()
        .materialize()
        .unwrap()
        .render("svg", "svg", None)
        .unwrap()
        .build_with_artifacts()
        .unwrap();
    assert_eq!(build.artifacts.len(), 6);
    assert_eq!(build.artifacts[0].kind, PipelineStage::Normalize);
    assert_eq!(build.artifacts[0].ssa_id, 1);
    assert_eq!(build.artifacts[0].dialect.as_deref(), Some("diagram"));
    assert_eq!(build.artifacts[2].dialect.as_deref(), Some("layout"));
    assert_eq!(build.artifacts[3].result_type, "pipeline.layer_stack");
    assert_eq!(build.artifacts[4].result_type, "draw.scene");
    assert_eq!(build.artifacts[5].kind, PipelineStage::Render);
    let captured = seen.borrow();
    assert_eq!(captured.len(), 6);
    assert_eq!(
        captured
            .iter()
            .map(|(stage, _, _)| *stage)
            .collect::<Vec<_>>(),
        vec![
            PipelineStage::Normalize,
            PipelineStage::Lower,
            PipelineStage::Layout,
            PipelineStage::Layerize,
            PipelineStage::Materialize,
            PipelineStage::Render,
        ]
    );
    assert_ir_roundtrip(&build.module);
}

#[test]
fn lowering_registry_resolve_validate_and_duplicate() {
    let registry = LoweringRuleRegistry::with_defaults();
    registry.validate().unwrap();
    assert_eq!(registry.rules().len(), 9);
    let rule = registry.resolve("  DOT-TO-DIAGRAM ").unwrap();
    assert_eq!(rule.name, "dot-to-diagram");
    assert_eq!(rule.source, "dot");
    assert_eq!(rule.target, "diagram");
    assert_eq!(registry.get("diagram-to-layout").unwrap().target, "layout");
    assert_eq!(
        registry.resolve("missing-rule"),
        Err(PipelineError::UnknownRule {
            name: "missing-rule".to_string()
        })
    );

    let mut custom = LoweringRuleRegistry::new();
    custom
        .register(LoweringRule::new("mock-to-diagram", "mock", "diagram"))
        .unwrap();
    assert_eq!(
        custom
            .register(LoweringRule::new("MOCK-TO-DIAGRAM", "mock", "diagram"))
            .unwrap_err(),
        PipelineError::DuplicateRule {
            name: "MOCK-TO-DIAGRAM".to_string()
        }
    );
    assert!(matches!(
        custom
            .register(LoweringRule::new("bad", "", "diagram"))
            .unwrap_err(),
        PipelineError::InvalidRule { .. }
    ));
    custom.validate().unwrap();

    let err = PipelineBuilder::new("dot", PipelineOptions::default())
        .unwrap()
        .normalize("unknown-rule")
        .unwrap_err();
    assert_eq!(
        err,
        PipelineError::UnknownRule {
            name: "unknown-rule".to_string()
        }
    );

    // Rule source dialect must match the current artifact dialect.
    let err = PipelineBuilder::new("dot", PipelineOptions::default())
        .unwrap()
        .normalize("mermaid-to-diagram")
        .unwrap_err();
    assert!(
        matches!(err, PipelineError::InvalidArtifact { .. }),
        "{err:?}"
    );
}

#[test]
fn builder_rejects_invalid_stage_engine_options_and_artifacts() {
    assert_eq!(
        "bogus".parse::<PipelineStage>().unwrap_err(),
        PipelineError::UnknownStage {
            stage: "bogus".to_string()
        }
    );
    assert_eq!(
        "materialize".parse::<PipelineStage>().unwrap(),
        PipelineStage::Materialize
    );
    assert_eq!(PipelineStage::Layerize.to_string(), "layerize");

    assert!(matches!(
        PipelineBuilder::new(" ", PipelineOptions::default()).unwrap_err(),
        PipelineError::InvalidFrontend { .. }
    ));
    assert!(matches!(
        PipelineBuilder::new("dot", PipelineOptions::default().diagnostics("   ")).unwrap_err(),
        PipelineError::InvalidOption { .. }
    ));
    assert!("bogus".parse::<FidelityLevel>().is_err());

    let unknown_engine = PipelineBuilder::new("dot", PipelineOptions::default())
        .unwrap()
        .normalize("dot-to-diagram")
        .unwrap()
        .lower("diagram-to-layout")
        .unwrap()
        .layout("does-not-exist", "1", LayoutOptions::new())
        .unwrap_err();
    assert_eq!(
        unknown_engine,
        PipelineError::UnknownEngine {
            engine: "does-not-exist".to_string()
        }
    );

    // Engine aliases are canonicalized before being written as IR values.
    let module = PipelineBuilder::new("dot", PipelineOptions::default())
        .unwrap()
        .normalize("dot-to-diagram")
        .unwrap()
        .lower("diagram-to-layout")
        .unwrap()
        .layout("sugiyama", "3.1.1", LayoutOptions::new())
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(
        stage_ops(&module)[2].attrs.get("engine"),
        Some(&Attr::str("dagre"))
    );
    assert_ir_roundtrip(&module);

    // Closed algorithm rejects undeclared options with a structured error.
    let bad_option = PipelineBuilder::new("dot", PipelineOptions::default())
        .unwrap()
        .normalize("dot-to-diagram")
        .unwrap()
        .lower("diagram-to-layout")
        .unwrap()
        .layout(
            "grid",
            "1",
            LayoutOptions::new().set("bogus_option", Attr::int(1)),
        )
        .unwrap_err();
    assert_eq!(
        bad_option,
        PipelineError::UnknownEngineOption {
            engine: "grid".to_string(),
            option: "bogus_option".to_string()
        }
    );

    // Invalid artifact type for a stage.
    let invalid_artifact = PipelineBuilder::new("dot", PipelineOptions::default())
        .unwrap()
        .normalize("dot-to-diagram")
        .unwrap()
        .lower("diagram-to-layout")
        .unwrap()
        .layout("dot", "16.1.3", LayoutOptions::new())
        .unwrap()
        .layerize(LayerStackSpec::default())
        .unwrap()
        .materialize()
        .unwrap()
        .layout("dot", "16.1.3", LayoutOptions::new())
        .unwrap_err();
    assert!(matches!(
        invalid_artifact,
        PipelineError::InvalidArtifact { .. }
    ));

    let empty_stack = LayerStackSpec::new(Vec::<String>::new());
    assert!(matches!(
        empty_stack.validate().unwrap_err(),
        PipelineError::InvalidOption { .. }
    ));
}

#[test]
fn raw_pipeline_ir_missing_attrs_and_options_are_rejected() {
    // pipeline.document with options missing the mandatory deterministic key.
    let doc = drawing_ir::Operation::new("pipeline.document")
        .with_attr("id", Attr::str("doc"))
        .with_attr("frontend", Attr::dict([("id", Attr::str("dot"))]))
        .with_attr(
            "options",
            Attr::dict([("diagnostics", Attr::str("fail-closed"))]),
        )
        .with_region(vec![])
        .with_result(0, drawing_ir::Type::new("pipeline.document"));
    let module = drawing_ir::Module::new(vec![doc]);
    let errors = verify_module(&module).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|err| err.message.contains("deterministic")),
        "{errors:?}"
    );

    // pipeline.normalize missing required rule and options attributes.
    let doc = drawing_ir::Operation::new("pipeline.document")
        .with_attr("id", Attr::str("doc"))
        .with_attr("frontend", Attr::dict([("id", Attr::str("dot"))]))
        .with_attr("options", Attr::dict([("deterministic", Attr::bool(true))]))
        .with_region(vec![])
        .with_result(0, drawing_ir::Type::new("pipeline.document"));
    let normalize = drawing_ir::Operation::new("pipeline.normalize")
        .with_operand(0, drawing_ir::Type::new("pipeline.document"))
        .with_attr("id", Attr::str("n"))
        .with_attr("frontend", Attr::dict([("id", Attr::str("dot"))]))
        .with_result(1, drawing_ir::Type::new("pipeline.artifact"));
    let module = drawing_ir::Module::new(vec![doc, normalize]);
    let errors = verify_module(&module).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|err| err.message.contains("missing required attribute 'rule'")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|err| err.message.contains("missing required attribute 'options'")),
        "{errors:?}"
    );
    assert!(encode_bitcode(&module).is_err());
}

struct MockFrontend;

impl TextFrontend for MockFrontend {
    fn id(&self) -> &'static str {
        "mock"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["mk"]
    }

    fn dialect(&self) -> &'static str {
        "diagram"
    }

    fn parse(
        &self,
        source: &str,
        _options: &FrontendOptions,
    ) -> Result<drawing_ir::Module, FrontendError> {
        if source.trim().is_empty() {
            return Err(FrontendError::at(
                "mock",
                "empty mock source",
                Span {
                    file: Some("mock.txt".to_string()),
                    line: 1,
                    column: 1,
                },
            ));
        }
        let graph = LayoutGraph {
            nodes: vec![
                LayoutNode {
                    id: "a".to_string(),
                    width: 40.0,
                    height: 20.0,
                    label: Some("A".to_string()),
                    ..LayoutNode::default()
                },
                LayoutNode {
                    id: "b".to_string(),
                    width: 40.0,
                    height: 20.0,
                    label: Some("B".to_string()),
                    ..LayoutNode::default()
                },
            ],
            edges: vec![LayoutEdge {
                id: "e".to_string(),
                source: "a".to_string(),
                target: "b".to_string(),
                ..LayoutEdge::default()
            }],
            clusters: Vec::new(),
        };
        graph
            .to_diagram_module()
            .map_err(|err| FrontendError::new("mock", err.to_string()))
    }
}

#[test]
fn mocked_frontend_pipeline_carries_artifact_payload() {
    let mut registry = FrontendRegistry::new();
    registry.register(Box::new(MockFrontend)).unwrap();
    assert!(
        registry
            .parse("mock", "", &FrontendOptions::default())
            .is_err()
    );
    let ir = text_to_ir(&registry, "mk", "a -> b").unwrap();
    verify_module(&ir).unwrap();
    let payload = Attr::dict([
        ("kind", Attr::str("diagram-ir")),
        ("payload", Attr::str(print_generic(&ir))),
    ]);

    let module = PipelineBuilder::new("mock", PipelineOptions::default())
        .unwrap()
        .with_rule(LoweringRule::new("mock-to-diagram", "mock", "diagram"))
        .unwrap()
        .artifact(PipelineStage::Parse, Some(payload.clone()))
        .unwrap()
        .normalize("mock-to-diagram")
        .unwrap()
        .lower("diagram-to-layout")
        .unwrap()
        .layout("dot", "16.1.3", LayoutOptions::new())
        .unwrap()
        .layerize(LayerStackSpec::default())
        .unwrap()
        .materialize()
        .unwrap()
        .render("svg", "svg", None)
        .unwrap()
        .build()
        .unwrap();
    assert_ir_roundtrip(&module);
    let ops = stage_ops(&module);
    assert_eq!(ops[0].name, "pipeline.artifact");
    assert_eq!(ops[0].attrs.get("kind"), None);
    assert_eq!(ops[0].attrs.get("payload"), Some(&payload));
    assert_eq!(ops[1].name, "pipeline.normalize");
    assert_eq!(ops[1].operands, vec![0]);
    // Verify the mock frontend 'a -> b' graph carries the expected node ids.
    let graph = LayoutGraph::from_diagram_module(&ir).unwrap();
    assert_eq!(graph.nodes.len(), 2);
    assert_eq!(graph.edges[0].source, "a");
    assert_eq!(graph.edges[0].target, "b");
}

fn sample_graph() -> LayoutGraph {
    LayoutGraph {
        nodes: vec![
            LayoutNode {
                id: "a".to_string(),
                parent: None,
                width: 100.0,
                height: 50.0,
                label: Some("A".to_string()),
                ports: vec![
                    LayoutPort {
                        name: "out".to_string(),
                        compass: Some("east".to_string()),
                    },
                    LayoutPort {
                        name: "in".to_string(),
                        compass: Some("west".to_string()),
                    },
                ],
            },
            LayoutNode {
                id: "b".to_string(),
                parent: Some("cluster-c".to_string()),
                width: 80.0,
                height: 40.0,
                label: None,
                ports: Vec::new(),
            },
        ],
        edges: vec![LayoutEdge {
            id: "e1".to_string(),
            source: "a".to_string(),
            target: "b".to_string(),
            name: Some("p1".to_string()),
            label: Some(LayoutEdgeLabel {
                text: "edge".to_string(),
                width: 12.0,
                height: 8.0,
            }),
            source_port: Some("out".to_string()),
            target_port: Some("in".to_string()),
            routing_kind: Some(SplineKind::Ortho),
        }],
        clusters: vec![LayoutCluster {
            id: "cluster-c".to_string(),
            parent: None,
            label: Some("Cluster C".to_string()),
        }],
    }
}

#[test]
fn layout_graph_diagram_bridge_roundtrip_and_determinism() {
    let graph = sample_graph();
    graph.validate().unwrap();
    graph.validate_finite().unwrap();
    let module = graph.to_diagram_module().unwrap();
    assert_ir_roundtrip(&module);
    let again = graph.to_diagram_module().unwrap();
    assert_eq!(print_generic(&module), print_generic(&again));
    assert_eq!(semantic_hash(&module), semantic_hash(&again));

    let back = LayoutGraph::from_diagram_module(&module).unwrap();
    assert_eq!(back, graph);
    assert_eq!(
        back.nodes[0].ports,
        vec![
            LayoutPort {
                name: "out".to_string(),
                compass: Some("east".to_string()),
            },
            LayoutPort {
                name: "in".to_string(),
                compass: Some("west".to_string()),
            },
        ]
    );
    assert_eq!(back.edges[0].label.as_ref().unwrap().width, 12.0);
    assert_eq!(back.edges[0].routing_kind, Some(SplineKind::Ortho));
    assert_eq!(back.clusters[0].label.as_deref(), Some("Cluster C"));

    // Also roundtrip through canonical text and bitcode before re-reading.
    let text = print_generic(&module);
    let parsed = parse_generic(&text).unwrap();
    let from_text = LayoutGraph::from_diagram_module(&parsed).unwrap();
    assert_eq!(from_text, graph);
    let bytes = encode_bitcode(&module).unwrap();
    let decoded = decode_bitcode(&bytes).unwrap();
    let from_bitcode = LayoutGraph::from_diagram_module(&decoded).unwrap();
    assert_eq!(from_bitcode, graph);
}

#[test]
fn layout_graph_validation_rejects_bad_inputs_and_non_finite() {
    let mut duplicate = sample_graph();
    duplicate.nodes.push(LayoutNode {
        id: "a".to_string(),
        width: 10.0,
        height: 10.0,
        ..LayoutNode::default()
    });
    assert_eq!(
        duplicate.validate(),
        Err(LayoutBridgeError::DuplicateNode {
            id: "a".to_string()
        })
    );

    let mut dangling = sample_graph();
    dangling.edges[0].target = "zz".to_string();
    assert_eq!(
        dangling.validate(),
        Err(LayoutBridgeError::DanglingEndpoint {
            edge: "e1".to_string(),
            endpoint: "zz".to_string()
        })
    );

    let mut dangling_parent = sample_graph();
    dangling_parent.nodes[0].parent = Some("missing".to_string());
    assert_eq!(
        dangling_parent.validate(),
        Err(LayoutBridgeError::DanglingParent {
            node: "a".to_string(),
            parent: "missing".to_string()
        })
    );

    let mut nan = sample_graph();
    nan.nodes[0].width = f64::NAN;
    assert!(matches!(
        nan.validate_finite(),
        Err(LayoutBridgeError::NonFinite { .. })
    ));
    assert!(nan.to_diagram_module().is_err());

    let mut bad_label = sample_graph();
    bad_label.edges[0].label.as_mut().unwrap().height = f64::INFINITY;
    assert!(matches!(
        bad_label.validate_finite(),
        Err(LayoutBridgeError::NonFinite { .. })
    ));
}

#[test]
fn layout_engine_options_attr_roundtrip_and_finite() {
    let mut options = LayoutEngineOptions {
        rankdir: RankDir::Lr,
        nodesep: 12.5,
        edgesep: 4.0,
        ranksep: 30.0,
        engine_specific: BTreeMap::new(),
    };
    options.engine_specific.insert(
        "rank_align".to_string(),
        EngineValue::Str("center".to_string()),
    );
    options
        .engine_specific
        .insert("iterations".to_string(), EngineValue::Int(7));
    options
        .engine_specific
        .insert("compact".to_string(), EngineValue::Bool(true));
    options
        .engine_specific
        .insert("gravity".to_string(), EngineValue::Float(1.5));
    options.validate_finite().unwrap();
    let attr = options.to_attr();
    let back = LayoutEngineOptions::from_attr(&attr).unwrap();
    assert_eq!(back, options);

    let pipeline_options = LayoutOptions::from_engine_options(&options);
    assert_eq!(
        pipeline_options.entries().get("rankdir"),
        Some(&Attr::str("LR"))
    );
    assert_eq!(
        pipeline_options.entries().get("iterations"),
        Some(&Attr::int(7))
    );
    let from_attr = LayoutOptions::from_attr(&pipeline_options.to_attr()).unwrap();
    assert_eq!(from_attr, pipeline_options);

    let mut bad = options.clone();
    bad.nodesep = f64::NAN;
    assert!(matches!(
        bad.validate_finite(),
        Err(LayoutBridgeError::NonFinite { .. })
    ));
    assert!(LayoutEngineOptions::from_attr(&Attr::str("nope")).is_err());
}

fn sample_result() -> LayoutResult {
    LayoutResult {
        nodes: vec![
            PlacedNode {
                id: "a".to_string(),
                x: 100.0,
                y: 80.0,
                width: 60.0,
                height: 40.0,
                xlabel_pos: Some(Point::new(100.0, 60.0)),
                ports: vec![LayoutPort {
                    name: "out".to_string(),
                    compass: Some("east".to_string()),
                }],
            },
            PlacedNode {
                id: "b".to_string(),
                x: 220.0,
                y: 80.0,
                width: 50.0,
                height: 30.0,
                xlabel_pos: None,
                ports: Vec::new(),
            },
        ],
        edges: vec![PlacedEdge {
            id: "e1".to_string(),
            points: vec![
                Point::new(130.0, 80.0),
                Point::new(160.0, 80.0),
                Point::new(195.0, 80.0),
            ],
            label_pos: Some(Point::new(162.5, 70.0)),
            head_label_pos: Some(Point::new(185.0, 75.0)),
            tail_label_pos: Some(Point::new(140.0, 75.0)),
            xlabel_pos: Some(Point::new(162.5, 95.0)),
            routing_kind: Some(SplineKind::Curved),
            source_port: Some("out".to_string()),
            target_port: Some("in".to_string()),
        }],
        clusters: vec![PlacedCluster {
            id: "cluster-c".to_string(),
            path: Some("root/cluster-c".to_string()),
            x: 10.0,
            y: 20.0,
            width: 280.0,
            height: 120.0,
            label_pos: Some(Point::new(150.0, 30.0)),
            label_size: Some(LayoutSize {
                width: 80.0,
                height: 12.0,
            }),
        }],
        graph_size: Point::new(320.0, 240.0),
    }
}

#[test]
fn layout_result_bridge_roundtrip_geometry_and_labels() {
    let result = sample_result();
    result.validate().unwrap();
    result.validate_finite().unwrap();
    let module = result.to_layout_module().unwrap();
    assert_ir_roundtrip(&module);
    let again = result.to_layout_module().unwrap();
    assert_eq!(print_generic(&module), print_generic(&again));
    assert_eq!(semantic_hash(&module), semantic_hash(&again));

    // Center coordinates are converted to top-left layout.node x/y.
    let graph_op = &module.ops[0];
    assert_eq!(graph_op.name, "layout.graph");
    let children = &graph_op.regions[0].ops;
    let node_a = children
        .iter()
        .find(|op| op.name == "layout.node" && op.attrs.get("id") == Some(&Attr::str("a")))
        .unwrap();
    assert_eq!(node_a.attrs.get("x"), Some(&Attr::float(70.0)));
    assert_eq!(node_a.attrs.get("y"), Some(&Attr::float(60.0)));

    let back = LayoutResult::from_layout_module(&module).unwrap();
    assert_eq!(back, result);

    let text = print_generic(&module);
    let parsed = parse_generic(&text).unwrap();
    assert_eq!(LayoutResult::from_layout_module(&parsed).unwrap(), result);
    let bytes = encode_bitcode(&module).unwrap();
    let decoded = decode_bitcode(&bytes).unwrap();
    assert_eq!(LayoutResult::from_layout_module(&decoded).unwrap(), result);
}

#[test]
fn layout_result_rejects_non_finite_and_duplicates() {
    let mut nan_node = sample_result();
    nan_node.nodes[0].x = f64::NAN;
    assert!(matches!(
        nan_node.validate_finite(),
        Err(LayoutBridgeError::NonFinite { .. })
    ));
    assert!(nan_node.to_layout_module().is_err());

    let mut nan_point = sample_result();
    nan_point.edges[0]
        .points
        .push(Point::new(1.0, f64::INFINITY));
    assert!(matches!(
        nan_point.validate_finite(),
        Err(LayoutBridgeError::NonFinite { .. })
    ));

    let mut nan_cluster = sample_result();
    nan_cluster.clusters[0].width = f64::NEG_INFINITY;
    assert!(matches!(
        nan_cluster.validate_finite(),
        Err(LayoutBridgeError::NonFinite { .. })
    ));

    let mut duplicate = sample_result();
    duplicate.edges.push(PlacedEdge {
        id: "e1".to_string(),
        ..PlacedEdge::default()
    });
    assert_eq!(
        duplicate.validate(),
        Err(LayoutBridgeError::DuplicateEdge {
            id: "e1".to_string()
        })
    );
}
