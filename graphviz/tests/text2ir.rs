//! Unified text2ir facade tests: fence/alias routing, custom registry mock
//! frontends, DOT pipeline parity, structured errors and DrawIR backend route.

use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span, TextFrontend,
    Type, decode_bitcode, encode_bitcode, parse_generic, print_generic, semantic_hash,
    verify_module,
};
use graphviz::ir_pipeline::{
    DotIrOptions, SvgRenderBackend, render_dot_via_ir, render_dot_via_ir_with_options,
};
use graphviz::text2ir::{
    ERROR_INVALID_FENCE, ERROR_PARSE, ERROR_UNKNOWN_FRONTEND, ERROR_UNSUPPORTED_FRONTEND,
    RESERVED_FRONTEND_ALIASES, Text2IrOptions, default_registry, extract_fence, parse_text,
    parse_text_with_registry, register_builtin_frontends, render_text, render_text_with_registry,
    reserved_frontend_canonical, resolve_frontend,
};
use std::collections::BTreeMap;

const MINIMAL: &str = "digraph G { a -> b }";

fn vd(entries: Vec<(&str, Attr)>) -> Attr {
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    Attr::Dict(map)
}

fn with_result(mut op: Operation, next: &mut u32) -> Operation {
    let ty = op.name.clone();
    op.results.push((*next, Type::new(ty)));
    *next += 1;
    op
}

fn canvas(width: f64, height: f64, viewbox: &str) -> Attr {
    vd(vec![
        ("width", Attr::float(width)),
        ("height", Attr::float(height)),
        ("unit", Attr::str("px")),
        ("viewBox", Attr::str(viewbox)),
    ])
}

fn mock_draw_module(label: &str) -> Module {
    let mut next = 0u32;
    let geometry = vd(vec![
        ("shape", Attr::str("rect")),
        ("x", Attr::float(1.0)),
        ("y", Attr::float(2.0)),
        ("width", Attr::float(30.0)),
        ("height", Attr::float(10.0)),
    ]);
    let shape = with_result(
        Operation::new("draw.shape")
            .with_attr("id", Attr::str("mock-shape"))
            .with_attr("geometry", geometry)
            .with_attr(
                "fill",
                vd(vec![
                    ("kind", Attr::str("solid")),
                    ("color", Attr::str("#ffffff")),
                ]),
            ),
        &mut next,
    );
    let text_layout = vd(vec![
        ("lines", Attr::Array(vec![Attr::str(label)])),
        ("x", Attr::float(1.0)),
        ("y", Attr::float(2.0)),
        ("width", Attr::float(30.0)),
        ("height", Attr::float(10.0)),
    ]);
    let text = with_result(
        Operation::new("draw.text")
            .with_attr("id", Attr::str("mock-label"))
            .with_attr("text_layout", text_layout)
            .with_attr("font", vd(vec![("family", Attr::str("sans-serif"))])),
        &mut next,
    );
    let page = with_result(
        Operation::new("draw.page")
            .with_attr("id", Attr::str("mock-page"))
            .with_attr("canvas", canvas(64.0, 32.0, "0 0 64 32"))
            .with_region(vec![shape, text]),
        &mut next,
    );
    let scene = with_result(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("mock-scene"))
            .with_attr("canvas", canvas(64.0, 32.0, "0 0 64 32"))
            .with_attr("page_index", Attr::int(0))
            .with_region(vec![page]),
        &mut next,
    );
    Module::new(vec![scene])
}

struct MockFrontend;

impl TextFrontend for MockFrontend {
    fn id(&self) -> &'static str {
        "diamond"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["diamond-mock"]
    }

    fn dialect(&self) -> &'static str {
        "draw"
    }

    fn parse(&self, source: &str, _options: &FrontendOptions) -> Result<Module, FrontendError> {
        let source = source.trim();
        if source == "fail" {
            return Err(FrontendError::at(
                "diamond",
                "mock syntax error",
                Span {
                    file: None,
                    line: 2,
                    column: 3,
                },
            ));
        }
        Ok(mock_draw_module(source))
    }
}

fn registry_with_mock() -> FrontendRegistry {
    let mut registry = default_registry();
    registry
        .register(Box::new(MockFrontend))
        .expect("register mock");
    registry
}

#[test]
fn default_registry_registers_dot_and_aliases() {
    let mut registry = FrontendRegistry::new();
    register_builtin_frontends(&mut registry).expect("builtin registration");
    assert_eq!(registry.canonical_ids(), vec!["dot"]);
    assert_eq!(
        resolve_frontend(&registry, "dot").map(|f| f.id()),
        Some("dot")
    );
    assert_eq!(
        resolve_frontend(&registry, "graphviz").map(|f| f.id()),
        Some("dot")
    );
    assert_eq!(
        resolve_frontend(&registry, " GV ").map(|f| f.id()),
        Some("dot")
    );
    assert!(resolve_frontend(&registry, "nope").is_none());

    let default = default_registry();
    assert_eq!(default.canonical_ids(), vec!["dot"]);
    assert_eq!(default.len(), 1);
}

#[test]
fn fence_extraction_handles_info_body_prose_and_errors() {
    let fenced = "intro\n```graphviz\ndigraph { a -> b }\n```\noutro\n";
    let fence = extract_fence(fenced)
        .expect("extract")
        .expect("fence present");
    assert_eq!(fence.info, "graphviz");
    assert_eq!(fence.body, "digraph { a -> b }\n");
    assert_eq!(fence.line_offset, 2);

    let no_lang = "```\nbody\n```\n";
    let fence = extract_fence(no_lang).expect("extract").expect("fence");
    assert_eq!(fence.info, "");
    assert_eq!(fence.body, "body\n");
    assert_eq!(fence.line_offset, 1);

    assert!(extract_fence(MINIMAL).expect("no fence").is_none());

    let err = extract_fence("```dot\nunterminated\n").expect_err("unterminated");
    assert_eq!(err.code, ERROR_INVALID_FENCE);
    assert_eq!(err.frontend, "dot");
    let span = err.span.expect("fence span");
    assert_eq!((span.line, span.column), (1, 1));
}

#[test]
fn mock_frontend_parses_verifies_serializes_and_renders_svg() {
    let registry = registry_with_mock();
    assert_eq!(registry.canonical_ids(), vec!["diamond", "dot"]);

    let options = Text2IrOptions::default();
    let module =
        parse_text_with_registry(&registry, "diamond", "hello", &options).expect("parse mock");
    verify_module(&module).expect("verified IR");
    let text = print_generic(&module);
    let parsed = parse_generic(&text).expect("parse generic");
    assert_eq!(print_generic(&parsed), text, "canonical text roundtrip");
    let bytes = encode_bitcode(&module).expect("bitcode encode");
    let decoded = decode_bitcode(&bytes).expect("bitcode decode");
    assert_eq!(decoded, module, "bitcode roundtrip");
    assert_eq!(semantic_hash(&module), semantic_hash(&decoded));

    let rendered = render_text_with_registry(&registry, "diamond-mock", "hello", &options)
        .expect("render mock");
    assert_eq!(rendered.frontend, "diamond");
    assert!(
        rendered
            .svg
            .starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg "),
        "{}",
        rendered.svg
    );
    assert!(rendered.svg.contains("id=\"mock-scene\""));
    assert!(rendered.svg.contains("class=\"draw-shape\""));
    assert!(rendered.svg.contains("class=\"draw-text\""));
    assert!(rendered.svg.contains(">hello</text>"), "{}", rendered.svg);
    assert!(rendered.svg.trim_end().ends_with("</svg>"));
    assert_eq!(
        render_text_with_registry(&registry, "diamond", "hello", &options).unwrap(),
        rendered,
        "deterministic rendering"
    );

    let err = render_text_with_registry(&registry, "diamond", "fail", &options)
        .expect_err("mock parse failure");
    assert_eq!(err.code, ERROR_PARSE);
    assert_eq!(err.frontend, "diamond");
    assert_eq!(err.message, "mock syntax error");
    let span = err.span.expect("parse error span");
    assert_eq!((span.line, span.column), (2, 3));
}

#[test]
fn fence_and_alias_route_to_mock_frontend() {
    let registry = registry_with_mock();
    let options = Text2IrOptions::default();
    let plain = render_text_with_registry(&registry, "diamond", "hello", &options).unwrap();

    // Fence language overrides the requested frontend parameter.
    let fenced = "```diamond-mock\nhello\n```\n";
    let routed = render_text_with_registry(&registry, "dot", fenced, &options).unwrap();
    assert_eq!(routed.frontend, "diamond");
    assert_eq!(routed.svg, plain.svg);

    // Empty fence info falls back to the explicit frontend parameter.
    let no_info = "```\nhello\n```\n";
    let routed = render_text_with_registry(&registry, "diamond-mock", no_info, &options).unwrap();
    assert_eq!(routed.frontend, "diamond");
    assert_eq!(routed.svg, plain.svg);

    // Disabling fence stripping passes raw source to the frontend.
    let raw = parse_text_with_registry(
        &registry,
        "diamond",
        "hello",
        &options.clone().with_strip_fences(false),
    )
    .expect("raw parse");
    assert!(print_generic(&raw).contains("hello"));
}

#[test]
fn dot_facade_matches_ir_pipeline_for_aliases_and_fences() {
    let source = "digraph G { a -> b; b -> c [label=\"x\"]; }";
    let options = Text2IrOptions::default();
    let expected = render_dot_via_ir(source, "dot").expect("pipeline baseline");
    for alias in ["dot", "graphviz", "gv", " GraphViz "] {
        let rendered = render_text(alias, source, &options)
            .unwrap_or_else(|err| panic!("alias {alias}: {err}"));
        assert_eq!(rendered.frontend, "dot", "alias {alias}");
        assert_eq!(rendered.svg, expected, "alias {alias} must match rich");
    }
    let fenced = format!("prose\n```gv\n{source}\n```\n");
    let rendered = render_text("dot", &fenced, &options).expect("fenced dot");
    assert_eq!(rendered.frontend, "dot");
    assert_eq!(rendered.svg, expected);
    let auto = format!("```graphviz\n{source}\n```");
    assert_eq!(
        render_text("", &auto, &options).expect("auto fence").svg,
        expected
    );

    let parsed = parse_text("graphviz", source, &options).expect("parse alias");
    verify_module(&parsed).expect("verified dot IR");
    assert_eq!(
        print_generic(&parsed),
        print_generic(&parse_text("gv", source, &options).expect("parse gv"))
    );

    let repeat = render_text("dot", source, &options).expect("repeat");
    assert_eq!(repeat, rendered, "deterministic facade output");
}

#[test]
fn dot_facade_drawir_backend_route_and_inline() {
    let options = Text2IrOptions::default().with_render_backend(SvgRenderBackend::DrawIr);
    let rendered = render_text("dot", MINIMAL, &options).expect("drawir facade");
    assert_eq!(rendered.frontend, "dot");
    assert!(rendered.svg.contains("class=\"draw-scene\""));
    assert!(rendered.svg.contains("class=\"draw-shape\""));
    assert!(rendered.svg.contains("class=\"draw-path\""));
    assert!(!rendered.svg.contains("NaN") && !rendered.svg.contains("inf"));

    let direct = render_dot_via_ir_with_options(
        MINIMAL,
        &DotIrOptions::new("dot").with_render_backend(SvgRenderBackend::DrawIr),
    )
    .expect("direct drawir");
    assert_eq!(rendered.svg, direct.svg);
    assert_eq!(
        render_text("dot", MINIMAL, &options).expect("repeat"),
        rendered
    );

    let rich = render_text("dot", MINIMAL, &Text2IrOptions::default()).expect("rich");
    assert_ne!(rendered.svg, rich.svg);

    let inline =
        render_text("dot", MINIMAL, &options.clone().with_inline_svg(true)).expect("inline drawir");
    assert!(inline.svg.starts_with("<svg "));
}

#[test]
fn unknown_and_reserved_frontends_return_structured_errors() {
    let options = Text2IrOptions::default();
    let err = render_text("does-not-exist", "x", &options).expect_err("unknown");
    assert_eq!(err.code, ERROR_UNKNOWN_FRONTEND);
    assert_eq!(err.frontend, "does-not-exist");
    assert!(err.span.is_none());
    assert!(
        err.message.contains("available: dot"),
        "message: {}",
        err.message
    );

    let err = parse_text("", MINIMAL, &options).expect_err("empty frontend");
    assert_eq!(err.code, ERROR_UNKNOWN_FRONTEND);
    assert_eq!(err.frontend, "");
    assert!(err.message.contains("must not be empty"));

    for (canonical, aliases) in RESERVED_FRONTEND_ALIASES {
        for alias in std::iter::once(canonical).chain(aliases.iter()) {
            let expected_frontend = reserved_frontend_canonical(alias).expect("reserved canonical");
            assert_eq!(expected_frontend, *canonical);
            let err = render_text(alias, "whatever", &options).expect_err("reserved");
            assert_eq!(err.code, ERROR_UNSUPPORTED_FRONTEND, "{alias}: {err:?}");
            assert_eq!(err.frontend, expected_frontend, "{alias}");
            assert!(err.span.is_none());
            assert!(err.message.contains("not compiled"), "{}", err.message);
            assert!(err.message.contains("available: dot"), "{}", err.message);

            let fenced = format!("```{canonical}\nwhatever\n```");
            let err = parse_text("dot", &fenced, &options).expect_err("reserved fence");
            assert_eq!(err.code, ERROR_UNSUPPORTED_FRONTEND, "{canonical} fence");
            assert_eq!(err.frontend, expected_frontend);
        }
    }
    assert_eq!(reserved_frontend_canonical("PUML"), Some("plantuml"));
    assert_eq!(reserved_frontend_canonical(" GraphViz "), None);
    assert_eq!(reserved_frontend_canonical("unknown"), None);
}

#[test]
fn malformed_dot_reports_span_and_fenced_line_offset() {
    let options = Text2IrOptions::default();
    let plain = render_text("dot", "digraph { a -> }", &options).expect_err("plain malformed");
    assert_eq!(plain.code, ERROR_PARSE);
    assert_eq!(plain.frontend, "dot");
    let plain_span = plain.span.expect("plain span");
    assert!(plain_span.line >= 1 && plain_span.column >= 1);
    assert!(!plain.message.is_empty());

    let fenced = "intro line\n```dot\ndigraph { a -> }\n```\n";
    let err = render_text("dot", fenced, &options).expect_err("fenced malformed");
    assert_eq!(err.code, ERROR_PARSE);
    assert_eq!(err.frontend, "dot");
    let span = err.span.expect("fenced span");
    assert_eq!(
        span.line,
        plain_span.line + 2,
        "fence body starts two lines into the document"
    );
    assert_eq!(span.column, plain_span.column);
    assert_eq!(err.message, plain.message);
}
