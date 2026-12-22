//! Unified text2ir facade tests: fence/alias routing, custom registry mock
//! frontends, DOT pipeline parity, structured errors and DrawIR backend route.

use drawing_ir::{
    Attr, ContainerView, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span,
    StorageModule, TextFrontend, Type, decode_bitcode, encode_bitcode, parse_generic,
    print_generic, semantic_hash, verify_module,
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

fn expected_builtin_ids() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = Vec::new();
    ids.extend(std::iter::once("dot"));
    #[cfg(feature = "text-d2")]
    ids.extend(std::iter::once("d2"));
    #[cfg(feature = "text-mermaid")]
    ids.extend(std::iter::once("mermaid"));
    #[cfg(feature = "text-paperdraw")]
    ids.extend(std::iter::once("paperdraw"));
    #[cfg(feature = "text-penrose")]
    ids.extend(std::iter::once("penrose"));
    #[cfg(feature = "text-plantuml")]
    ids.extend(std::iter::once("plantuml"));
    #[cfg(feature = "text-textusm")]
    ids.extend(std::iter::once("textusm"));
    ids.sort_unstable();
    ids
}

#[allow(clippy::match_like_matches_macro)]
fn frontend_compiled(canonical: &str) -> bool {
    match canonical {
        "d2" => cfg!(feature = "text-d2"),
        "mermaid" => cfg!(feature = "text-mermaid"),
        "paperdraw" => cfg!(feature = "text-paperdraw"),
        "penrose" => cfg!(feature = "text-penrose"),
        "plantuml" => cfg!(feature = "text-plantuml"),
        "textusm" => cfg!(feature = "text-textusm"),
        _ => false,
    }
}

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
        (
            "lines",
            Attr::Array(vec![Attr::dict([("text", Attr::str(label))])]),
        ),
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
    assert_eq!(registry.canonical_ids(), expected_builtin_ids());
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
    assert_eq!(default.canonical_ids(), expected_builtin_ids());
    assert_eq!(default.len(), expected_builtin_ids().len());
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
    let mut expected_ids = expected_builtin_ids();
    expected_ids.push("diamond");
    expected_ids.sort_unstable();
    assert_eq!(registry.canonical_ids(), expected_ids);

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
    let available = format!("available: {}", expected_builtin_ids().join(", "));
    let err = render_text("does-not-exist", "x", &options).expect_err("unknown");
    assert_eq!(err.code, ERROR_UNKNOWN_FRONTEND);
    assert_eq!(err.frontend, "does-not-exist");
    assert!(err.span.is_none());
    assert!(err.message.contains(&available), "message: {}", err.message);

    let err = parse_text("", MINIMAL, &options).expect_err("empty frontend");
    assert_eq!(err.code, ERROR_UNKNOWN_FRONTEND);
    assert_eq!(err.frontend, "");
    assert!(err.message.contains("must not be empty"));
    assert!(err.message.contains(&available), "message: {}", err.message);

    for (canonical, aliases) in RESERVED_FRONTEND_ALIASES {
        for alias in std::iter::once(canonical).chain(aliases.iter()) {
            let expected_frontend = reserved_frontend_canonical(alias).expect("reserved canonical");
            assert_eq!(expected_frontend, *canonical);
            if frontend_compiled(canonical) {
                let default = default_registry();
                let resolved = resolve_frontend(&default, alias)
                    .unwrap_or_else(|| panic!("compiled alias {alias} must resolve"));
                assert_eq!(resolved.id(), *canonical, "{alias}");
                continue;
            }
            let err = render_text(alias, "whatever", &options).expect_err("reserved");
            assert_eq!(err.code, ERROR_UNSUPPORTED_FRONTEND, "{alias}: {err:?}");
            assert_eq!(err.frontend, expected_frontend, "{alias}");
            assert!(err.span.is_none());
            assert!(err.message.contains("not compiled"), "{}", err.message);
            assert!(err.message.contains(&available), "{}", err.message);

            let fenced = format!("```{canonical}\nwhatever\n```");
            let err = parse_text("dot", &fenced, &options).expect_err("reserved fence");
            assert_eq!(err.code, ERROR_UNSUPPORTED_FRONTEND, "{canonical} fence");
            assert_eq!(err.frontend, expected_frontend);
        }
    }
    assert_eq!(reserved_frontend_canonical("PUML"), Some("plantuml"));
    assert_eq!(reserved_frontend_canonical("MMD"), Some("mermaid"));
    assert_eq!(reserved_frontend_canonical("d2lang"), Some("d2"));
    assert_eq!(reserved_frontend_canonical("Pdraw"), Some("paperdraw"));
    assert_eq!(reserved_frontend_canonical("pen"), Some("penrose"));
    assert_eq!(reserved_frontend_canonical("usm"), Some("textusm"));
    assert_eq!(reserved_frontend_canonical(" GraphViz "), None);
    assert_eq!(reserved_frontend_canonical("unknown"), None);
}

#[cfg(any(
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2",
    feature = "text-paperdraw",
    feature = "text-penrose",
    feature = "text-textusm"
))]
const MERMAID_SOURCE: &str = "flowchart TD\n    A[Start] --> B{Decide}\n    B --> C[Done]\n";
#[cfg(any(
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2",
    feature = "text-paperdraw",
    feature = "text-penrose",
    feature = "text-textusm"
))]
const PLANTUML_SOURCE: &str =
    "@startuml\nclass Animal\nclass Dog\nAnimal <|-- Dog : inherits\n@enduml\n";
#[cfg(any(
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2",
    feature = "text-paperdraw",
    feature = "text-penrose",
    feature = "text-textusm"
))]
const D2_SOURCE: &str = "direction: right\na: Alpha -> b: Beta\n";
#[cfg(any(
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2",
    feature = "text-paperdraw",
    feature = "text-penrose",
    feature = "text-textusm"
))]
const PAPERDRAW_SOURCE: &str = include_str!("fixtures/paperdraw/plan.json");
#[cfg(any(
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2",
    feature = "text-paperdraw",
    feature = "text-penrose",
    feature = "text-textusm"
))]
const TEXTUSM_SOURCE: &str = "#userstorymap\n# title: Demo\nRoot\n    Child\n";
#[cfg(any(
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2",
    feature = "text-paperdraw",
    feature = "text-penrose",
    feature = "text-textusm"
))]
const PENROSE_SOURCE: &str = r####"--- domain ---
type Set
predicate Subset(Set, Set)
--- substance ---
Set A, B
Subset(B, A)
AutoLabel All
--- style ---
canvas {
  width = 400
  height = 400
}
forall Set x {
  shape x.icon = Circle { }
  shape x.text = Equation {
    string : x.label
    fontSize : "20px"
  }
}
"####;

#[cfg(any(
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2",
    feature = "text-paperdraw",
    feature = "text-penrose",
    feature = "text-textusm"
))]
fn check_compiled_frontend(
    registry: &FrontendRegistry,
    canonical: &str,
    aliases: &[&str],
    source: &str,
    malformed: &str,
) {
    let options = Text2IrOptions::default();
    for alias in aliases {
        let resolved = registry
            .resolve(alias)
            .unwrap_or_else(|| panic!("resolve {alias}"));
        assert_eq!(resolved.id(), canonical, "alias {alias}");
    }
    let parsed = parse_text(aliases[0], source, &options)
        .unwrap_or_else(|err| panic!("parse {canonical}: {err}"));
    verify_module(&parsed).unwrap_or_else(|err| panic!("verify {canonical}: {err:?}"));

    let rendered = render_text(aliases[0], source, &options)
        .unwrap_or_else(|err| panic!("render {canonical}: {err}"));
    assert_eq!(rendered.frontend, canonical);
    assert!(
        rendered
            .svg
            .starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg "),
        "{canonical}: {}",
        rendered.svg
    );
    assert!(
        rendered.svg.contains("http://www.w3.org/2000/svg"),
        "{canonical}: {}",
        rendered.svg
    );
    assert!(rendered.svg.trim_end().ends_with("</svg>"), "{canonical}");
    assert!(
        !rendered.svg.contains("NaN") && !rendered.svg.contains("inf"),
        "{canonical}"
    );

    for alias in &aliases[1..] {
        let via_alias = render_text(alias, source, &options)
            .unwrap_or_else(|err| panic!("render {canonical} alias {alias}: {err}"));
        assert_eq!(via_alias.frontend, canonical);
        assert_eq!(via_alias.svg, rendered.svg, "alias {alias}");
    }

    let fenced = format!("prose\n```{}\n{source}\n```\n", aliases[1]);
    let fenced_rendered = render_text("", &fenced, &options)
        .unwrap_or_else(|err| panic!("fenced {canonical}: {err}"));
    assert_eq!(fenced_rendered.frontend, canonical);
    assert_eq!(fenced_rendered.svg, rendered.svg);

    let inline = render_text(aliases[0], source, &options.clone().with_inline_svg(true))
        .unwrap_or_else(|err| panic!("inline {canonical}: {err}"));
    assert!(
        inline.svg.starts_with("<svg "),
        "{canonical}: {}",
        inline.svg
    );
    assert!(!inline.svg.starts_with("<?xml"), "{canonical}");

    let repeat = render_text(aliases[0], source, &options).expect("repeat");
    assert_eq!(repeat, rendered, "deterministic {canonical}");

    let err = render_text(aliases[0], malformed, &options).expect_err("malformed input must fail");
    assert_eq!(err.frontend, canonical);
    assert_eq!(err.code, ERROR_PARSE, "{canonical}: {err:?}");
    assert!(!err.message.is_empty(), "{canonical}");
    let span = err
        .span
        .unwrap_or_else(|| panic!("{canonical}: missing span"));
    assert!(span.line >= 1 && span.column >= 1, "{canonical}: {span:?}");
}

#[cfg(any(
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2",
    feature = "text-paperdraw",
    feature = "text-penrose",
    feature = "text-textusm"
))]
#[test]
fn compiled_frontends_register_route_render_and_report_errors() {
    let registry = default_registry();
    #[cfg(feature = "text-mermaid")]
    {
        check_compiled_frontend(
            &registry,
            "mermaid",
            &["mermaid", "mmd", "MMD"],
            MERMAID_SOURCE,
            "bogus\nA --> B",
        );
    }
    #[cfg(feature = "text-plantuml")]
    {
        check_compiled_frontend(
            &registry,
            "plantuml",
            &["plantuml", "puml", "PUML"],
            PLANTUML_SOURCE,
            "@startbogus\nfoo\n@endbogus",
        );
    }
    #[cfg(feature = "text-d2")]
    {
        check_compiled_frontend(
            &registry,
            "d2",
            &["d2", "d2lang", "d2-lang", "D2Lang"],
            D2_SOURCE,
            "a: {\n",
        );
    }
    #[cfg(feature = "text-paperdraw")]
    {
        check_compiled_frontend(
            &registry,
            "paperdraw",
            &["paperdraw", "pdraw", "paper-draw", "PDRAW"],
            PAPERDRAW_SOURCE,
            "{\n  \"plan\": [1,\n}",
        );
    }
    #[cfg(feature = "text-penrose")]
    {
        check_compiled_frontend(
            &registry,
            "penrose",
            &["penrose", "pen", "penrose-dsl", "PEN"],
            PENROSE_SOURCE,
            "--- domain ---\ntype A\n--- substance ---\nA x\n",
        );
    }
    #[cfg(feature = "text-textusm")]
    {
        check_compiled_frontend(
            &registry,
            "textusm",
            &["textusm", "usm", "text-usm", "USM"],
            TEXTUSM_SOURCE,
            "#mindmap\nRoot\n  Child\n",
        );
    }
}

#[cfg(feature = "text-mermaid")]
#[test]
fn mermaid_render_stage_errors_are_structured_and_spanned() {
    let options = Text2IrOptions::default();
    let chart_only = "pie\n  \"A\" : 1\n  \"B\" : 2\n";
    let err = render_text("mermaid", chart_only, &options).expect_err("chart-only render");
    assert_eq!(err.frontend, "mermaid");
    assert_eq!(err.code, graphviz::text2ir::ERROR_RENDER);
    assert!(
        err.message.contains("at least one diagram node"),
        "{}",
        err.message
    );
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

#[test]
fn dot_module_roundtrips_through_chunk_storage() {
    let module = parse_text("dot", MINIMAL, &Text2IrOptions::default()).expect("parse dot");
    let stored = StorageModule::from_model(&module).expect("encode chunks");
    let decoded = stored.to_model().expect("decode chunks");
    assert_eq!(decoded, module);
    assert_eq!(semantic_hash(&decoded), semantic_hash(&module));
    assert_eq!(print_generic(&decoded), print_generic(&module));
}

#[test]
fn dot_module_container_roundtrips_without_copying_chunks() {
    let module = parse_text("dot", MINIMAL, &Text2IrOptions::default()).expect("parse dot");
    let stored = StorageModule::from_model(&module).expect("encode chunks");
    let bytes = stored.to_container();
    let view = ContainerView::parse(&bytes).expect("parse container");
    let decoded = view.to_model().expect("decode container");
    assert_eq!(decoded, module);
    let legacy = encode_bitcode(&module).expect("bitcode encode");
    // The transitional adapter is intentionally verbose (fixed-width rows,
    // one row per byte); the T-016 size target (<= 1/3 bitcode) is tracked
    // after T-021 generates per-op record layouts.
    assert!(!bytes.is_empty());
    println!(
        "chunk container {} bytes vs bitcode {} bytes",
        bytes.len(),
        legacy.len()
    );
}
