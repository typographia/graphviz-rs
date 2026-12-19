//! T-072: executable lowering rules with legality.
//!
//! Each rule is exercised directly: legality accepts/rejects, the body output
//! is exact, untouched ops are preserved, execution is deterministic, errors
//! carry the rule name, and sequences preserve order.

use drawing_ir::pass::{Entry, Pass};
use drawing_ir::text::semantic_hash;
use drawing_ir::{
    Attr, LegalityReport, LoweringBodyFn, LoweringContext, LoweringLegalityFn, LoweringRule,
    LoweringRuleRegistry, Module, Operation, PipelineError, Type,
};

fn extension(kind: &str, id: u32) -> Operation {
    Operation::new("diagram.extension")
        .with_attr("kind", Attr::str(kind))
        .with_result(id, Type::new("diagram.extension"))
}

fn text_op(id: u32) -> Operation {
    Operation::new("diagram.text")
        .with_attr("id", Attr::str(format!("text{id}")))
        .with_attr("text_kind", Attr::str("plain"))
        .with_attr("content", Attr::str("kept"))
        .with_result(id, Type::new("diagram.text"))
}

#[test]
fn dialect_tag_rule_is_a_deterministic_no_op() {
    let registry = LoweringRuleRegistry::with_builtin_patterns();
    let module = Module::new(vec![extension("d2.image", 1)]);
    let out = registry.apply("dot-to-diagram", &module).expect("tag rule");

    assert_eq!(out.module, module);
    assert_eq!(out.steps.len(), 1);
    assert_eq!(out.steps[0].rule, "dot-to-diagram");
    assert_eq!(out.steps[0].source, "dot");
    assert_eq!(out.steps[0].target, "diagram");
    assert_eq!(out.steps[0].legality, LegalityReport::default());
    assert_eq!(out.steps[0].before_hash, semantic_hash(&module));
    assert_eq!(out.steps[0].after_hash, semantic_hash(&module));
}

#[test]
fn extension_alias_rule_rewrites_exactly_and_preserves_other_ops() {
    let registry = LoweringRuleRegistry::with_builtin_patterns();
    let module = Module::new(vec![
        extension("d2.sql-table", 1),
        extension("d2.image", 2),
        text_op(3),
    ]);

    let out = registry
        .apply("diagram-extension-kind-alias", &module)
        .expect("alias rule");

    let kinds: Vec<&str> = out
        .module
        .ops
        .iter()
        .map(|op| match op.attrs.get("kind") {
            Some(Attr::Str(kind)) => kind.as_str(),
            _ => "",
        })
        .collect();
    assert_eq!(kinds, vec!["d2.sql_table", "d2.image", ""]);

    // Ops the rule does not recognise are preserved byte-for-byte.
    assert_eq!(out.module.ops[1], module.ops[1]);
    assert_eq!(out.module.ops[2], module.ops[2]);
    assert_eq!(
        out.steps[0].legality.accepted_ops,
        vec!["diagram.extension".to_string()]
    );
}

#[test]
fn extension_alias_legality_accepts_canonical_and_rejects_malformed() {
    let registry = LoweringRuleRegistry::with_builtin_patterns();

    // Canonical plus alias values are legal.
    let legal = Module::new(vec![
        extension("d2.sql_table", 1),
        extension("sql_table", 2),
    ]);
    registry
        .apply("diagram-extension-kind-alias", &legal)
        .expect("canonical and alias kinds are legal");

    // Missing `kind` fails closed with the offending op and dialect.
    let missing = Module::new(vec![
        Operation::new("diagram.extension").with_result(1, Type::new("diagram.extension")),
    ]);
    let err = registry
        .apply("diagram-extension-kind-alias", &missing)
        .expect_err("missing kind must fail");
    match err {
        PipelineError::LoweringIllegal {
            rule,
            dialect,
            op,
            message,
        } => {
            assert_eq!(rule, "diagram-extension-kind-alias");
            assert_eq!(dialect, "diagram");
            assert_eq!(op, "diagram.extension");
            assert!(message.contains("kind"), "message: {message}");
        }
        other => panic!("expected LoweringIllegal, got {other:?}"),
    }
}

#[test]
fn retired_pipeline_guard_fails_legality_and_names_the_rule() {
    let registry = LoweringRuleRegistry::with_builtin_patterns();
    let module = Module::new(vec![Operation::new("pipeline.document")]);

    let err = registry
        .apply("reject-retired-pipeline-dialect", &module)
        .expect_err("pipeline.* must be rejected");
    match err {
        PipelineError::LoweringIllegal {
            rule, dialect, op, ..
        } => {
            assert_eq!(rule, "reject-retired-pipeline-dialect");
            assert_eq!(dialect, "pipeline");
            assert_eq!(op, "pipeline.document");
        }
        other => panic!("expected LoweringIllegal, got {other:?}"),
    }

    // A clean diagram module passes the guard unchanged.
    let clean = Module::new(vec![extension("d2.image", 1)]);
    let out = registry
        .apply("reject-retired-pipeline-dialect", &clean)
        .expect("guard accepts clean module");
    assert_eq!(out.module, clean);
}

#[test]
fn application_is_deterministic() {
    let registry = LoweringRuleRegistry::with_builtin_patterns();
    let module = Module::new(vec![extension("d2.sqlTable", 1), text_op(2)]);

    let first = registry
        .apply("diagram-extension-kind-alias", &module)
        .expect("first");
    let second = registry
        .apply("diagram-extension-kind-alias", &module)
        .expect("second");
    assert_eq!(first, second);
    assert_eq!(first.steps[0].before_hash, semantic_hash(&module));
}

fn mark_legality(
    _context: &LoweringContext,
    _module: &Module,
) -> Result<LegalityReport, PipelineError> {
    Ok(LegalityReport::default())
}

fn mark_letter(module: &Module, letter: &str) -> Module {
    fn walk(ops: &[Operation], letter: &str) -> Vec<Operation> {
        ops.iter()
            .map(|op| {
                let mut next = op.clone();
                if next.name == "diagram.extension" {
                    let mut trace = match next.attrs.get("discardable.trace") {
                        Some(Attr::Str(value)) => value.clone(),
                        _ => String::new(),
                    };
                    trace.push_str(letter);
                    next.attrs
                        .insert("discardable.trace".to_string(), Attr::str(trace));
                }
                for region in &mut next.regions {
                    region.ops = walk(&region.ops, letter);
                }
                next
            })
            .collect()
    }
    Module::new(walk(&module.ops, letter))
}

fn mark_a_body(_context: &LoweringContext, module: &Module) -> Result<Module, PipelineError> {
    Ok(mark_letter(module, "a"))
}

fn mark_b_body(_context: &LoweringContext, module: &Module) -> Result<Module, PipelineError> {
    Ok(mark_letter(module, "b"))
}

fn trace_of(module: &Module) -> String {
    match module.ops[0].attrs.get("discardable.trace") {
        Some(Attr::Str(value)) => value.clone(),
        other => panic!("missing trace: {other:?}"),
    }
}

#[test]
fn sequence_respects_order_and_reports_steps_in_execution_order() {
    let mut registry = LoweringRuleRegistry::with_builtin_patterns();
    registry
        .register(LoweringRule::with_body(
            "mark-a",
            "diagram",
            "diagram",
            mark_legality as LoweringLegalityFn,
            mark_a_body as LoweringBodyFn,
        ))
        .expect("register mark-a");
    registry
        .register(LoweringRule::with_body(
            "mark-b",
            "diagram",
            "diagram",
            mark_legality as LoweringLegalityFn,
            mark_b_body as LoweringBodyFn,
        ))
        .expect("register mark-b");

    let module = Module::new(vec![extension("d2.image", 1)]);

    let ab = registry
        .apply_sequence(["mark-a", "mark-b"], &module)
        .expect("a then b");
    assert_eq!(trace_of(&ab.module), "ab");
    assert_eq!(
        ab.steps
            .iter()
            .map(|step| step.rule.as_str())
            .collect::<Vec<_>>(),
        vec!["mark-a", "mark-b"]
    );

    let ba = registry
        .apply_sequence(["mark-b", "mark-a"], &module)
        .expect("b then a");
    assert_eq!(trace_of(&ba.module), "ba");
}

#[test]
fn sequence_stops_on_the_failing_rule() {
    let registry = LoweringRuleRegistry::with_builtin_patterns();
    let module = Module::new(vec![Operation::new("pipeline.document")]);

    let err = registry
        .apply_sequence(
            ["reject-retired-pipeline-dialect", "dot-to-diagram"],
            &module,
        )
        .expect_err("first rule rejects");
    match err {
        PipelineError::LoweringIllegal { rule, .. } => {
            assert_eq!(rule, "reject-retired-pipeline-dialect");
        }
        other => panic!("expected LoweringIllegal, got {other:?}"),
    }
}

#[test]
fn lowering_schedule_preserves_rule_order_for_t074() {
    let registry = LoweringRuleRegistry::with_builtin_patterns();
    let schedule = registry
        .lowering_schedule(&["dot-to-diagram", "diagram-extension-kind-alias"])
        .expect("schedule");

    let entries: Vec<&Pass> = schedule
        .entries
        .iter()
        .map(|entry| match entry {
            Entry::Pass(pass) => pass,
            Entry::Nested { .. } => panic!("flat lowering schedule"),
        })
        .collect();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        entries
            .iter()
            .map(|pass| pass.options.get("rule").unwrap())
            .collect::<Vec<_>>(),
        vec!["dot-to-diagram", "diagram-extension-kind-alias"]
    );
    assert_eq!(
        entries
            .iter()
            .map(|pass| pass.options.get("target").unwrap())
            .collect::<Vec<_>>(),
        vec!["diagram", "diagram"]
    );

    assert!(matches!(
        registry.lowering_schedule(&["no-such-rule"]),
        Err(PipelineError::UnknownRule { .. })
    ));
}
