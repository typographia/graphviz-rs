//! Generic text2ir registry/frontend contract regression tests.
use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span, TextFrontend,
    Type, text_to_ir, verify_module,
};

struct MockFrontend;

impl TextFrontend for MockFrontend {
    fn id(&self) -> &'static str {
        "mock"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["mocklang", "mk"]
    }

    fn dialect(&self) -> &'static str {
        "diagram"
    }

    fn parse(&self, source: &str, options: &FrontendOptions) -> Result<Module, FrontendError> {
        match source.trim() {
            "syntax-error" => Err(FrontendError::at(
                self.id(),
                "unexpected token",
                Span {
                    file: Some("input.mock".to_string()),
                    line: 2,
                    column: 7,
                },
            )),
            "bad-ir" => Ok(Module::new(vec![Operation::new("diagram.unknown_op")])),
            "needs-determinism" if !options.deterministic => {
                Err(FrontendError::new(self.id(), "deterministic mode required"))
            }
            other => Ok(Module::new(vec![
                Operation::new("diagram.node")
                    .with_attr("id", Attr::str(other))
                    .with_result(0, Type::new("diagram.node")),
            ])),
        }
    }
}

struct ConflictingAliasFrontend;

impl TextFrontend for ConflictingAliasFrontend {
    fn id(&self) -> &'static str {
        "other"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[" MOCK "]
    }

    fn dialect(&self) -> &'static str {
        "diagram"
    }

    fn parse(&self, _source: &str, _options: &FrontendOptions) -> Result<Module, FrontendError> {
        Ok(Module::new(vec![]))
    }
}

struct BadNamesFrontend(&'static str, &'static [&'static str]);

impl TextFrontend for BadNamesFrontend {
    fn id(&self) -> &'static str {
        self.0
    }

    fn aliases(&self) -> &'static [&'static str] {
        self.1
    }

    fn dialect(&self) -> &'static str {
        "diagram"
    }

    fn parse(&self, _source: &str, _options: &FrontendOptions) -> Result<Module, FrontendError> {
        Ok(Module::new(vec![]))
    }
}

fn registry() -> FrontendRegistry {
    let mut reg = FrontendRegistry::new();
    reg.register(Box::new(MockFrontend)).expect("register mock");
    reg
}

#[test]
fn registry_resolves_canonical_id_and_aliases_case_insensitively() {
    let reg = registry();
    assert_eq!(reg.len(), 1);
    assert!(!reg.is_empty());
    assert_eq!(reg.canonical_ids(), vec!["mock"]);
    for name in ["mock", " MOCK ", "mocklang", "MockLang", "mk"] {
        let frontend = reg
            .resolve(name)
            .unwrap_or_else(|| panic!("resolve {name}"));
        assert_eq!(frontend.id(), "mock", "{name}");
        assert_eq!(frontend.dialect(), "diagram", "{name}");
    }
    assert!(reg.resolve("missing").is_none());
}

#[test]
fn text_to_ir_parses_and_verifies_module() {
    let reg = registry();
    let module = text_to_ir(&reg, " MOCK ", " node-1 ").expect("parse node-1");
    verify_module(&module).expect("verified IR");
    assert_eq!(module.ops.len(), 1);
    assert_eq!(module.ops[0].name, "diagram.node");
    assert_eq!(module.ops[0].attrs.get("id"), Some(&Attr::str("node-1")));
}

#[test]
fn frontend_errors_propagate_with_span() {
    let reg = registry();
    let err = text_to_ir(&reg, "mock", "syntax-error").expect_err("syntax failure");
    assert_eq!(err.frontend, "mock");
    assert_eq!(err.message, "unexpected token");
    assert_eq!(
        err.span,
        Some(Span {
            file: Some("input.mock".to_string()),
            line: 2,
            column: 7,
        })
    );
    assert_eq!(err.to_string(), "mock:input.mock:2:7: unexpected token");
    assert_eq!(
        FrontendError::at(
            "x",
            "bad",
            Span {
                file: None,
                line: 3,
                column: 1
            }
        )
        .to_string(),
        "x:3:1: bad"
    );
}

#[test]
fn registry_rejects_schema_invalid_frontend_output() {
    let reg = registry();
    let err = text_to_ir(&reg, "mock", "bad-ir").expect_err("invalid IR must fail closed");
    assert_eq!(err.frontend, "mock");
    assert!(
        err.message.contains("invalid Drawing IR"),
        "{}",
        err.message
    );
    assert!(
        err.message.contains("diagram.unknown_op"),
        "{}",
        err.message
    );
}

#[test]
fn frontend_options_are_forwarded() {
    let reg = registry();
    let strict_det = FrontendOptions {
        deterministic: true,
        strict: true,
    };
    let ok = reg
        .parse("mock", "needs-determinism", &strict_det)
        .expect("default deterministic option");
    verify_module(&ok).expect("verified");
    let relaxed = FrontendOptions {
        deterministic: false,
        strict: true,
    };
    let err = reg
        .parse("mock", "needs-determinism", &relaxed)
        .expect_err("non-deterministic option must reach frontend");
    assert!(err.message.contains("deterministic mode required"), "{err}");
    assert_eq!(FrontendOptions::default(), strict_det);
}

#[test]
fn unknown_frontend_lists_available_ids() {
    let empty = FrontendRegistry::new();
    let err = text_to_ir(&empty, "nope", "x").expect_err("unknown frontend");
    assert!(
        err.message.contains("unknown text2ir frontend 'nope'"),
        "{err}"
    );
    assert!(err.message.contains("<none>"), "{err}");
    let reg = registry();
    let err = text_to_ir(&reg, "nope", "x").expect_err("unknown frontend");
    assert!(err.message.contains("available: mock"), "{err}");
}

#[test]
fn registration_rejects_conflicts_and_bad_names_atomically() {
    let mut reg = registry();
    let err = reg
        .register(Box::new(ConflictingAliasFrontend))
        .expect_err("alias conflict");
    assert!(err.message.contains("already registered"), "{err}");
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.canonical_ids(), vec!["mock"]);
    assert!(reg.resolve("other").is_none());

    let err = reg
        .register(Box::new(BadNamesFrontend("  ", &[])))
        .expect_err("empty id");
    assert!(err.message.contains("id must not be empty"), "{err}");
    let err = reg
        .register(Box::new(BadNamesFrontend("fresh", &["  "])))
        .expect_err("empty alias");
    assert!(err.message.contains("alias must not be empty"), "{err}");
    let err = reg
        .register(Box::new(BadNamesFrontend("dup", &["DUP"])))
        .expect_err("self duplicate");
    assert!(err.message.contains("duplicated"), "{err}");
    assert_eq!(reg.len(), 1);
}

#[test]
fn registry_parse_verified_returns_a_verified_module_token() {
    let reg = registry();
    let verified = reg
        .parse_verified("mock", "node-token", &FrontendOptions::default())
        .expect("parse_verified");
    verify_module(verified.as_module()).expect("verified token module");
    assert_eq!(verified.into_module().ops.len(), 1);
}
