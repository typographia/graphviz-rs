use drawing_ir::pass::{Anchor, Entry, Pass, Schedule};
use drawing_ir::{
    Attr, FidelityLevel, LayoutOptions, LoweringRule, LoweringRuleRegistry, PipelineError,
    PipelineStage, StageHashes, dot_default_schedule, trace_schedule, validate_layout_options,
};

#[test]
fn lowering_registry_resolves_builtin_rules() {
    let registry = LoweringRuleRegistry::with_defaults();
    registry.validate().expect("defaults validate");
    let rule = registry
        .resolve("DOT-TO-DIAGRAM")
        .expect("case-insensitive");
    assert_eq!(rule.source, "dot");
    assert_eq!(rule.target, "diagram");
    assert_eq!(registry.rules().len(), 9);
}

#[test]
fn lowering_registry_rejects_duplicates_and_unknowns() {
    let mut registry = LoweringRuleRegistry::new();
    registry
        .register(LoweringRule::new("dot-to-diagram", "dot", "diagram"))
        .expect("first register");
    let duplicate = registry
        .register(LoweringRule::new("DOT-TO-DIAGRAM", "dot", "diagram"))
        .expect_err("duplicate");
    assert!(matches!(duplicate, PipelineError::DuplicateRule { .. }));
    let unknown = registry.resolve("missing").expect_err("unknown");
    assert!(matches!(unknown, PipelineError::UnknownRule { .. }));
    let invalid = registry
        .register(LoweringRule::new("", "dot", "diagram"))
        .expect_err("invalid");
    assert!(matches!(invalid, PipelineError::InvalidRule { .. }));
}

#[test]
fn default_schedule_is_data_with_deterministic_options() {
    let options = LayoutOptions::new().rankdir("TB").nodesep(18.0);
    let schedule = dot_default_schedule("dot", "16.1.3", &options, true, "graphviz-rich-svg");
    let names: Vec<&str> = schedule
        .entries
        .iter()
        .map(|entry| match entry {
            Entry::Pass(pass) => pass.name.as_str(),
            Entry::Nested { .. } => panic!("default schedule has no nesting yet"),
        })
        .collect();
    assert_eq!(
        names,
        vec!["normalize", "lower", "layout", "materialize", "render"]
    );
    let layout = match &schedule.entries[2] {
        Entry::Pass(pass) => pass,
        _ => unreachable!(),
    };
    assert_eq!(layout.options.get("engine"), Some("dot"));
    assert_eq!(layout.options.get("engine_version"), Some("16.1.3"));
    assert_eq!(layout.options.get("options"), Some("nodesep=18,rankdir=TB"));
    let render = match &schedule.entries[4] {
        Entry::Pass(pass) => pass,
        _ => unreachable!(),
    };
    assert_eq!(render.options.get("renderer"), Some("graphviz-rich-svg"));
    assert_eq!(render.options.get("fidelity"), Some("NativeStable"));

    // Without a render stage the schedule is the four-stage layout route.
    let no_render = dot_default_schedule("dot", "16.1.3", &options, false, "ignored");
    assert_eq!(no_render.entries.len(), 4);
    assert_eq!(
        schedule,
        dot_default_schedule("dot", "16.1.3", &options, true, "graphviz-rich-svg")
    );
}

#[test]
fn provenance_trace_records_names_options_scopes_and_hashes() {
    let schedule = dot_default_schedule(
        "dot",
        "16.1.3",
        &LayoutOptions::new(),
        true,
        "graphviz-rich-svg",
    );
    let hashes = vec![
        StageHashes {
            stage: PipelineStage::Normalize,
            before_hash: 11,
            after_hash: 22,
        },
        StageHashes {
            stage: PipelineStage::Lower,
            before_hash: 22,
            after_hash: 22,
        },
        StageHashes {
            stage: PipelineStage::Layout,
            before_hash: 22,
            after_hash: 33,
        },
        StageHashes {
            stage: PipelineStage::Materialize,
            before_hash: 33,
            after_hash: 44,
        },
        StageHashes {
            stage: PipelineStage::Render,
            before_hash: 44,
            after_hash: 44,
        },
    ];
    let trace = trace_schedule(&schedule, &hashes);
    assert_eq!(trace.pass_count(), 5);
    assert_eq!(trace.nodes.len(), 5);
    assert_eq!(trace.nodes[0].name, "normalize");
    assert_eq!(trace.nodes[0].anchor, Anchor::Module);
    assert_eq!(trace.nodes[0].before_hash, 11);
    assert_eq!(trace.nodes[0].after_hash, 22);
    assert_eq!(trace.nodes[2].options.get("engine"), Some("dot"));
    // Deterministic: same inputs produce the same trace.
    assert_eq!(trace, trace_schedule(&schedule, &hashes));
}

#[test]
fn nested_schedule_traces_scope_nodes() {
    let schedule = Schedule {
        entries: vec![
            Entry::Pass(Pass::new("prepare")),
            Entry::Nested {
                anchor: Anchor::component("*"),
                schedule: Schedule {
                    entries: vec![
                        Entry::Pass(Pass::new("layout")),
                        Entry::Pass(Pass::new("pack")),
                    ],
                },
            },
        ],
    };
    let hashes = vec![
        StageHashes {
            stage: PipelineStage::Parse,
            before_hash: 1,
            after_hash: 2,
        },
        StageHashes {
            stage: PipelineStage::Layout,
            before_hash: 2,
            after_hash: 3,
        },
        StageHashes {
            stage: PipelineStage::Package,
            before_hash: 3,
            after_hash: 4,
        },
    ];
    let trace = trace_schedule(&schedule, &hashes);
    assert_eq!(trace.nodes.len(), 2);
    let scope = &trace.nodes[1];
    assert_eq!(scope.name, "component");
    assert_eq!(scope.anchor, Anchor::component("*"));
    assert_eq!(
        scope
            .children
            .iter()
            .map(|node| node.name.as_str())
            .collect::<Vec<_>>(),
        vec!["layout", "pack"]
    );
    assert_eq!(trace.pass_count(), 3);
}

#[test]
fn layout_options_are_validated_against_the_algorithm_schema() {
    let options = LayoutOptions::new().rankdir("TB");
    validate_layout_options("dot", &options).expect("dot declares rankdir");
    let unknown_engine = validate_layout_options("no-such-engine", &options).expect_err("engine");
    assert!(matches!(
        unknown_engine,
        PipelineError::UnknownEngine { .. }
    ));
    let unknown_option = LayoutOptions::new().set("not_a_fm3_option", Attr::int(1));
    let err = validate_layout_options("fm3", &unknown_option).expect_err("option");
    assert!(matches!(err, PipelineError::UnknownEngineOption { .. }));
}

#[test]
fn stage_and_fidelity_vocabularies_roundtrip() {
    for stage in [
        "parse",
        "normalize",
        "lower",
        "layout",
        "layerize",
        "materialize",
        "render",
        "package",
    ] {
        assert_eq!(stage.parse::<PipelineStage>().unwrap().as_str(), stage);
    }
    assert!(matches!(
        "bogus".parse::<PipelineStage>(),
        Err(PipelineError::UnknownStage { .. })
    ));
    assert_eq!(
        "NativeStable".parse::<FidelityLevel>().unwrap().as_str(),
        "NativeStable"
    );
}
