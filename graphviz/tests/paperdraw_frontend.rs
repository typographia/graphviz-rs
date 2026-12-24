#![cfg(feature = "text-paperdraw")]

use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, TextFrontend,
    decode_bitcode, encode_bitcode, parse_generic, print_generic, semantic_hash, text_to_ir,
    verify_module,
};
use graphviz::frontends::paperdraw::{
    FRONTEND_ALIASES, FRONTEND_DIALECT, FRONTEND_ID, PAPERDRAW_KINDS, PaperDrawFrontend,
    lower_paperdraw_to_diagram, lower_paperdraw_to_draw, materialize_draw_module,
    paperdraw_registry, parse_paperdraw_and_render_svg, parse_paperdraw_to_diagram_module,
    parse_paperdraw_to_draw_module, parse_paperdraw_to_module,
    parse_paperdraw_to_module_with_options, register_paperdraw, render_paperdraw_svg,
};
use std::collections::BTreeMap;

const PLAN_JSON: &str = include_str!("fixtures/paperdraw/plan.json");
const FIRST_FIGURE_JSON: &str = include_str!("fixtures/paperdraw/first_figure.json");
const EXPERIMENT_TABLE_JSON: &str = include_str!("fixtures/paperdraw/experiment_table.json");
const TABLE_JSON: &str = include_str!("fixtures/paperdraw/table.json");
const FIRST_FIGURE_MD: &str = include_str!("fixtures/paperdraw/first_figure.md");

fn parse_ok(src: &str) -> Module {
    let module =
        parse_paperdraw_to_module(src).unwrap_or_else(|e| panic!("PaperDraw parse failed: {e}"));
    verify_module(&module).unwrap_or_else(|e| panic!("IR must verify: {e:?}"));
    module
}

fn named<'a>(module: &'a Module, name: &str) -> Vec<&'a Operation> {
    module.ops.iter().filter(|op| op.name == name).collect()
}

fn attr_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn attr_dict<'a>(op: &'a Operation, key: &str) -> &'a BTreeMap<String, Attr> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => map,
        other => panic!("{} missing dict attr '{key}': {other:?}", op.name),
    }
}

fn dict_str<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn dict_array<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> &'a [Attr] {
    match map.get(key) {
        Some(Attr::Array(items)) => items.as_slice(),
        other => panic!("missing array '{key}': {other:?}"),
    }
}

fn assert_roundtrip(module: &Module, label: &str) {
    verify_module(module).unwrap_or_else(|e| panic!("{label}: verify failed: {e:?}"));
    let text = print_generic(module);
    let parsed =
        parse_generic(&text).unwrap_or_else(|e| panic!("{label}: parse_generic failed: {e}"));
    verify_module(&parsed).unwrap_or_else(|e| panic!("{label}: parsed verify failed: {e:?}"));
    assert_eq!(
        print_generic(&parsed),
        text,
        "{label}: canonical text roundtrip"
    );
    let bytes =
        encode_bitcode(module).unwrap_or_else(|e| panic!("{label}: bitcode encode failed: {e:?}"));
    let decoded =
        decode_bitcode(&bytes).unwrap_or_else(|e| panic!("{label}: bitcode decode failed: {e:?}"));
    assert_eq!(&decoded, module, "{label}: bitcode roundtrip");
    assert_eq!(
        semantic_hash(&parsed),
        semantic_hash(&decoded),
        "{label}: semantic hash"
    );
}

fn body_ops<'a>(module: &'a Module) -> &'a [Operation] {
    let doc = &module.ops[0];
    assert_eq!(doc.name, "diagram.document");
    assert_eq!(doc.regions.len(), 1);
    doc.regions[0].ops.as_slice()
}

fn scene_children(module: &Module) -> &[Operation] {
    assert_eq!(module.ops.len(), 1);
    let scene = &module.ops[0];
    assert_eq!(scene.name, "draw.scene");
    assert_eq!(scene.regions.len(), 1);
    scene.regions[0].ops.as_slice()
}

fn count_ops(ops: &[Operation], name: &str) -> usize {
    ops.iter().filter(|op| op.name == name).count()
}

#[test]
fn registry_id_aliases_dialect_and_duplicate_rejection() {
    let mut reg = FrontendRegistry::new();
    register_paperdraw(&mut reg).expect("register paperdraw");
    assert_eq!(FRONTEND_ID, "paperdraw");
    assert_eq!(FRONTEND_DIALECT, "paperdraw");
    assert_eq!(FRONTEND_ALIASES, &["pdraw", "paper-draw"]);
    assert_eq!(
        PAPERDRAW_KINDS,
        &["first-figure", "experiment", "table", "appendix"]
    );
    for name in ["paperdraw", "PaperDraw", " pdraw ", "paper-draw"] {
        let frontend = reg
            .resolve(name)
            .unwrap_or_else(|| panic!("resolve {name}"));
        assert_eq!(frontend.id(), FRONTEND_ID);
        assert_eq!(frontend.dialect(), FRONTEND_DIALECT);
        assert_eq!(frontend.aliases(), FRONTEND_ALIASES);
    }
    let err = register_paperdraw(&mut reg).expect_err("duplicate registration");
    assert_eq!(err.frontend, FRONTEND_ID);
    assert!(
        err.message.contains("already registered"),
        "{}",
        err.message
    );
    assert_eq!(reg.len(), 1);

    let module = reg
        .parse("PDRAW", PLAN_JSON, &FrontendOptions::default())
        .expect("parse via alias");
    verify_module(&module).expect("verified");
    assert_eq!(named(&module, "paperdraw.plan").len(), 1);
    let via_facade = text_to_ir(&reg, "paperdraw", PLAN_JSON).expect("text_to_ir");
    assert_eq!(via_facade, module);

    let registry = paperdraw_registry();
    assert_eq!(registry.canonical_ids(), vec!["paperdraw"]);
    let direct = PaperDrawFrontend;
    assert_eq!(direct.id(), FRONTEND_ID);
    let from_direct = direct
        .parse(PLAN_JSON, &FrontendOptions::default())
        .expect("direct parse");
    assert_eq!(from_direct, module);
}

#[test]
fn fixtures_cover_plan_first_figure_experiment_table_and_markdown() {
    let cases: [(&str, &str, &str, &[&str]); 5] = [
        (
            "plan",
            PLAN_JSON,
            "json",
            &[
                "paperdraw.latex_source",
                "paperdraw.preference",
                "paperdraw.reference",
                "paperdraw.plan",
            ],
        ),
        (
            "first-figure",
            FIRST_FIGURE_JSON,
            "json",
            &[
                "paperdraw.preference",
                "paperdraw.reference",
                "paperdraw.plan",
                "paperdraw.figure",
            ],
        ),
        (
            "experiment-table",
            EXPERIMENT_TABLE_JSON,
            "json",
            &[
                "paperdraw.preference",
                "paperdraw.plan",
                "paperdraw.figure",
                "paperdraw.table",
                "paperdraw.artist",
                "paperdraw.proofread",
                "paperdraw.install",
            ],
        ),
        (
            "table",
            TABLE_JSON,
            "json",
            &["paperdraw.preference", "paperdraw.plan", "paperdraw.table"],
        ),
        (
            "markdown",
            FIRST_FIGURE_MD,
            "markdown",
            &[
                "paperdraw.latex_source",
                "paperdraw.preference",
                "paperdraw.reference",
                "paperdraw.plan",
                "paperdraw.figure",
                "paperdraw.table",
                "paperdraw.artist",
                "paperdraw.proofread",
                "paperdraw.install",
            ],
        ),
    ];
    for (label, source, format, expected) in cases {
        let module = parse_ok(source);
        for op_name in expected {
            assert!(
                !named(&module, op_name).is_empty(),
                "{label}: missing {op_name}"
            );
        }
        assert_eq!(named(&module, "paperdraw.plan").len(), 1, "{label}");
        let plan = named(&module, "paperdraw.plan")[0];
        let prov = attr_dict(plan, "provenance");
        assert_eq!(dict_str(prov, "frontend"), Some("paperdraw"));
        assert_eq!(dict_str(prov, "format"), Some(format));
        assert_eq!(
            dict_str(prov, "raw_source"),
            Some(source),
            "{label}: raw source"
        );
        assert_roundtrip(&module, label);
    }
}

#[test]
fn plan_fixture_preserves_plan_preferences_reference_and_latex() {
    let module = parse_ok(PLAN_JSON);
    let plan = named(&module, "paperdraw.plan")[0];
    assert_eq!(attr_str(plan, "id"), Some("experiment-plan"));
    let plan_attrs = attr_dict(plan, "plan");
    assert_eq!(
        dict_str(plan_attrs, "conclusion"),
        Some("attention beats baselines")
    );
    assert_eq!(dict_str(plan_attrs, "figure_type"), Some("architecture"));
    assert_eq!(dict_str(plan_attrs, "layout_width"), Some("double-column"));
    assert_eq!(dict_str(plan_attrs, "palette"), Some("muted"));
    assert_eq!(plan.regions.len(), 1, "paperdraw.plan has body region");

    let plan_prefs = attr_dict(plan, "preferences");
    assert_eq!(plan_prefs.get("avoid_ai_habits"), Some(&Attr::bool(true)));
    assert_eq!(dict_str(plan_prefs, "density"), Some("medium"));
    assert_eq!(dict_str(plan_prefs, "icons"), Some("minimal"));
    let colors: Vec<&str> = dict_array(plan_prefs, "colors")
        .iter()
        .map(|a| match a {
            Attr::Str(s) => s.as_str(),
            other => panic!("color attr: {other:?}"),
        })
        .collect();
    assert_eq!(colors, vec!["#123456", "#654321"]);
    let typefaces: Vec<&str> = dict_array(plan_prefs, "typefaces")
        .iter()
        .map(|a| match a {
            Attr::Str(s) => s.as_str(),
            other => panic!("typeface attr: {other:?}"),
        })
        .collect();
    assert_eq!(typefaces, vec!["Source Sans Pro", "Lexend"]);

    let pref_op = named(&module, "paperdraw.preference")[0];
    assert_eq!(attr_str(pref_op, "id"), Some("preference:0"));
    assert_eq!(
        attr_dict(pref_op, "preferences").get("avoid_ai_habits"),
        Some(&Attr::bool(true))
    );

    let reference = named(&module, "paperdraw.reference")[0];
    assert_eq!(attr_str(reference, "id"), Some("reference-f1"));
    let ref_attrs = attr_dict(reference, "reference");
    assert_eq!(
        dict_str(ref_attrs, "standard"),
        Some("colour depth/layout density/detail")
    );
    assert_eq!(dict_array(ref_attrs, "paths").len(), 1);
    assert_eq!(
        attr_dict(reference, "preferences").get("density"),
        Some(&Attr::str("medium"))
    );

    let latex = named(&module, "paperdraw.latex_source")[0];
    assert_eq!(attr_str(latex, "id"), Some("paper-source"));
    assert_eq!(
        attr_str(latex, "content"),
        Some("\\includegraphics{attention-figure-1.pdf}")
    );
    let latex_attrs = attr_dict(latex, "latex_source");
    assert_eq!(dict_str(latex_attrs, "file"), Some("paper.tex"));
    assert_eq!(dict_str(latex_attrs, "figure_env"), Some("figure*"));
    assert_eq!(dict_str(latex_attrs, "section"), Some("Introduction"));
    assert_eq!(plan.operands.len(), 1, "plan consumes latex_source operand");
    assert_eq!(plan.operand_types[0].name(), "paperdraw.latex_source");

    let prov = attr_dict(plan, "provenance");
    let metadata = match prov.get("metadata") {
        Some(Attr::Dict(map)) => map,
        other => panic!("metadata provenance: {other:?}"),
    };
    assert_eq!(dict_str(metadata, "paper"), Some("attention"));
    assert_eq!(
        dict_str(metadata, "source"),
        Some("PaperDraw planner guide")
    );

    let rendered = render_paperdraw_svg(&module).expect("plan SVG");
    assert!(rendered.contains("<svg"), "plan SVG missing root");
    assert!(
        rendered.contains("attention beats baselines"),
        "plan text missing"
    );
}

#[test]
fn experiment_fixture_links_figures_tables_artists_proofreads_installs() {
    let module = parse_ok(EXPERIMENT_TABLE_JSON);
    let figure = named(&module, "paperdraw.figure")[0];
    assert_eq!(attr_str(figure, "kind"), Some("experiment"));
    let fig_plan = attr_dict(figure, "figure_plan");
    assert_eq!(dict_str(fig_plan, "content"), Some("BLEU score comparison"));
    assert_eq!(dict_str(fig_plan, "composition"), Some("grouped bars"));
    assert_eq!(dict_array(fig_plan, "labels").len(), 2);

    let table = named(&module, "paperdraw.table")[0];
    assert_eq!(attr_str(table, "id"), Some("experiment-table"));
    let table_plan = attr_dict(table, "table_plan");
    assert_eq!(dict_str(table_plan, "caption"), Some("BLEU scores"));
    assert_eq!(dict_str(table_plan, "notes"), Some("best in bold"));
    assert_eq!(dict_array(table_plan, "columns").len(), 2);
    assert_eq!(dict_array(table_plan, "rows").len(), 2);
    assert_eq!(
        attr_dict(table, "preferences").get("density"),
        Some(&Attr::str("dense"))
    );
    assert_eq!(table.operands.len(), 1, "table consumes plan operand");

    let artist = named(&module, "paperdraw.artist")[0];
    assert_eq!(artist.operands.len(), 2);
    assert_eq!(artist.operand_types[0].name(), "paperdraw.figure");
    assert_eq!(artist.operand_types[1].name(), "paperdraw.table");
    let variant = attr_dict(artist, "variant");
    assert_eq!(dict_str(variant, "model"), Some("claude"));
    assert_eq!(variant.get("selected"), Some(&Attr::bool(true)));

    let proof = named(&module, "paperdraw.proofread")[0];
    assert_eq!(proof.operands.len(), 1);
    assert_eq!(proof.operand_types[0].name(), "paperdraw.figure");
    let proof_attrs = attr_dict(proof, "proofread");
    assert!(dict_array(proof_attrs, "fact_errors").is_empty());
    assert_eq!(dict_array(proof_attrs, "technical_errors").len(), 1);

    let install = named(&module, "paperdraw.install")[0];
    assert_eq!(install.operands.len(), 2);
    let install_attrs = attr_dict(install, "install");
    assert_eq!(dict_str(install_attrs, "target"), Some("paper.tex"));
    assert_eq!(dict_str(install_attrs, "figure_env"), Some("figure*"));
    assert_eq!(install_attrs.get("installed"), Some(&Attr::bool(true)));
    let latex_attrs = attr_dict(install, "latex_source");
    assert_eq!(dict_str(latex_attrs, "file"), Some("paper.tex"));
    assert_eq!(dict_str(latex_attrs, "section"), Some("Experiments"));
}

#[test]
fn table_and_figure_lower_to_diagram_drawir_and_svg() {
    let module = parse_ok(EXPERIMENT_TABLE_JSON);
    let diagram = lower_paperdraw_to_diagram(&module).expect("diagram lowering");
    verify_module(&diagram).expect("diagram verify");
    let doc = &diagram.ops[0];
    assert_eq!(attr_str(doc, "kind"), Some("paperdraw"));
    assert_eq!(attr_str(doc, "source_frontend"), Some("paperdraw"));
    let body = body_ops(&diagram);
    assert_eq!(count_ops(body, "diagram.page"), 1);
    assert_eq!(count_ops(body, "diagram.text"), 1);
    assert_eq!(count_ops(body, "diagram.node"), 2);
    assert_eq!(count_ops(body, "diagram.edge"), 1);
    assert_eq!(count_ops(body, "diagram.table"), 1);
    let dtable = body.iter().find(|op| op.name == "diagram.table").unwrap();
    assert_eq!(attr_str(dtable, "id"), Some("experiment-table"));
    let tattrs = attr_dict(dtable, "table");
    assert_eq!(dict_array(tattrs, "columns").len(), 2);
    let drowss = dict_array(tattrs, "rows");
    assert_eq!(drowss.len(), 2);
    assert!(matches!(&drowss[1], Attr::Array(cells) if cells.len() == 2));
    let node_labels: Vec<&str> = body
        .iter()
        .filter(|op| op.name == "diagram.node")
        .filter_map(|op| attr_str(op, "label"))
        .collect();
    assert_eq!(node_labels, vec!["Baseline", "Ours"]);

    let draw = lower_paperdraw_to_draw(&module).expect("draw lowering");
    verify_module(&draw).expect("draw verify");
    assert_eq!(materialize_draw_module(&module).unwrap(), draw);
    let children = scene_children(&draw);
    assert!(count_ops(children, "draw.shape") >= 9);
    assert!(count_ops(children, "draw.text") >= 10);
    assert!(
        count_ops(children, "draw.path") >= 1,
        "edges lower through the shared edge-path materializer"
    );
    assert!(children.iter().any(|op| {
        op.name == "draw.path"
            && matches!(op.attrs.get("id"), Some(Attr::Str(id)) if id.starts_with("edge-path:"))
    }));
    let svg = render_paperdraw_svg(&module).expect("render SVG");
    assert!(svg.contains("<svg"), "missing svg root");
    assert!(svg.contains("</svg>"), "missing svg close");
    assert!(svg.contains("BLEU scores"), "table caption missing");
    assert!(svg.contains("Model"), "table header missing");
    assert!(svg.contains("27.5"), "table cell missing");
    assert!(svg.contains("Baseline"), "figure node missing");

    let parsed_draw = parse_paperdraw_to_draw_module(EXPERIMENT_TABLE_JSON).expect("direct draw");
    assert_eq!(parsed_draw, draw);
    let parsed_diagram =
        parse_paperdraw_to_diagram_module(EXPERIMENT_TABLE_JSON).expect("direct diagram");
    assert_eq!(parsed_diagram, diagram);
    let direct_svg = parse_paperdraw_and_render_svg(EXPERIMENT_TABLE_JSON).expect("direct svg");
    assert_eq!(direct_svg, svg);
}

#[test]
fn first_figure_lowering_preserves_nodes_edges_and_svg_labels() {
    let module = parse_ok(FIRST_FIGURE_JSON);
    let diagram = lower_paperdraw_to_diagram(&module).expect("first figure diagram");
    verify_module(&diagram).expect("verify diagram");
    let body = body_ops(&diagram);
    assert_eq!(count_ops(body, "diagram.node"), 3);
    assert_eq!(count_ops(body, "diagram.edge"), 2);
    let edges: Vec<&Operation> = body.iter().filter(|op| op.name == "diagram.edge").collect();
    assert_eq!(attr_str(edges[0], "label"), Some("queries/keys/values"));
    let node_ids: Vec<&str> = body
        .iter()
        .filter(|op| op.name == "diagram.node")
        .filter_map(|op| attr_str(op, "id"))
        .collect();
    assert_eq!(
        node_ids,
        vec![
            "figure-1:node:input",
            "figure-1:node:attn",
            "figure-1:node:out"
        ]
    );
    let draw = lower_paperdraw_to_draw(&module).expect("first figure draw");
    verify_module(&draw).expect("verify draw");
    let children = scene_children(&draw);
    assert_eq!(
        count_ops(children, "draw.shape") - 1,
        3,
        "3 nodes + plan card"
    );
    assert_eq!(count_ops(children, "draw.path"), 2);
    assert!(
        children
            .iter()
            .filter(|op| op.name == "draw.path")
            .all(|op| {
                matches!(op.attrs.get("id"), Some(Attr::Str(id)) if id.starts_with("edge-path:"))
            })
    );
    let svg = render_paperdraw_svg(&module).expect("first figure svg");
    assert!(svg.contains("Input Embedding"));
    assert!(svg.contains("Multi-Head Attention"));
    assert!(svg.contains("Output Probabilities"));
    assert!(svg.contains("queries/keys/values"));
}

#[test]
fn table_fixture_svg_and_markdown_lowering() {
    let table_module = parse_ok(TABLE_JSON);
    let svg = render_paperdraw_svg(&table_module).expect("table svg");
    assert!(svg.contains("<svg"));
    for needle in [
        "Ablation results",
        "Variant",
        "full",
        "27.5",
        "-9.3",
        "higher is better",
    ] {
        assert!(svg.contains(needle), "table SVG missing {needle}");
    }
    let diagram = lower_paperdraw_to_diagram(&table_module).expect("table diagram");
    let dtable = diagram.ops[0].regions[0]
        .ops
        .iter()
        .find(|op| op.name == "diagram.table")
        .expect("diagram.table");
    let rows = dict_array(attr_dict(dtable, "table"), "rows");
    assert_eq!(rows.len(), 2);
    assert!(matches!(&rows[1], Attr::Array(cells) if cells.len() == 3));

    let md_module = parse_ok(FIRST_FIGURE_MD);
    let md_svg = render_paperdraw_svg(&md_module).expect("markdown svg");
    assert!(md_svg.contains("Input Embedding"));
    assert!(md_svg.contains("experiment-table") || md_svg.contains("BLEU scores"));
    assert!(md_svg.contains("BLEU scores"));
    assert!(md_svg.contains("27.5"));
    let md_diagram = lower_paperdraw_to_diagram(&md_module).expect("markdown diagram");
    assert_eq!(count_ops(body_ops(&md_diagram), "diagram.table"), 1);
    assert_eq!(count_ops(body_ops(&md_diagram), "diagram.node"), 2);
    let md_plan = named(&md_module, "paperdraw.plan")[0];
    assert_eq!(attr_str(md_plan, "id"), Some("paperdraw-markdown"));
    assert_eq!(named(&md_module, "paperdraw.latex_source").len(), 1);
    assert_eq!(named(&md_module, "paperdraw.artist").len(), 1);
    assert_eq!(named(&md_module, "paperdraw.proofread").len(), 1);
    assert_eq!(named(&md_module, "paperdraw.install").len(), 1);
    // Front matter reference/preferences are inherited by the figure.
    let figure = named(&md_module, "paperdraw.figure")[0];
    assert_eq!(
        attr_dict(figure, "preferences").get("density"),
        Some(&Attr::str("medium"))
    );
    let ref_attrs = attr_dict(figure, "reference");
    assert_eq!(
        dict_str(ref_attrs, "standard"),
        Some("colour depth/layout density/detail")
    );
}

#[test]
fn malformed_and_unsupported_inputs_return_spanned_errors() {
    let ok_module = parse_ok(PLAN_JSON);
    assert_eq!(parse_ok(PLAN_JSON), ok_module, "deterministic parse");

    let bad_json = "{
  \"plan\": [1,
}";
    let err = parse_paperdraw_to_module(bad_json).expect_err("malformed JSON");
    assert!(err.span.is_some(), "JSON error must carry span");
    assert_eq!(err.frontend, FRONTEND_ID);
    assert!(err.message.contains("expected"), "{}", err.message);

    let trailing = "{\"plan\": {\"conclusion\": \"x\"},}";
    let err = parse_paperdraw_to_module(trailing).expect_err("trailing comma");
    assert!(err.span.is_some());
    assert!(err.message.contains("trailing comma"), "{}", err.message);

    let duplicate_key = "{\"plan\": {}, \"plan\": {}}";
    let err = parse_paperdraw_to_module(duplicate_key).expect_err("duplicate key");
    assert!(err.span.is_some());
    assert!(
        err.message.contains("duplicate JSON key"),
        "{}",
        err.message
    );

    let bad_kind = "{\"kind\": \"poster\", \"plan\": {\"conclusion\": \"x\"}}";
    let err = parse_paperdraw_to_module(bad_kind).expect_err("bad kind");
    let span = err.span.expect("kind span");
    assert_eq!(span.line, 1);
    assert!(
        err.message.contains("unsupported PaperDraw kind 'poster'"),
        "{}",
        err.message
    );

    let bad_fig_kind = "{\"plan\": {}, \"figures\": [{\"kind\": \"poster\"}]}";
    let err = parse_paperdraw_to_module(bad_fig_kind).expect_err("bad figure kind");
    assert!(err.span.is_some());

    let unknown = "{\"plan\": {}, \"bogus\": 1}";
    let err = parse_paperdraw_to_module(unknown).expect_err("unknown top-level field");
    assert!(err.span.is_some());
    assert!(
        err.message
            .contains("unknown top-level PaperDraw field 'bogus'"),
        "{}",
        err.message
    );
    let relaxed = parse_paperdraw_to_module_with_options(
        unknown,
        &FrontendOptions {
            deterministic: true,
            strict: false,
        },
    )
    .expect("non-strict ignores unknown top-level field");
    verify_module(&relaxed).expect("relaxed module verifies");

    let duplicate_id =
        "{\"id\": \"dup\", \"plan\": {}, \"figure\": {\"id\": \"dup\", \"kind\": \"experiment\"}}";
    let err = parse_paperdraw_to_module(duplicate_id).expect_err("duplicate id");
    assert!(err.span.is_some());
    assert!(
        err.message.contains("duplicate PaperDraw id 'dup'"),
        "{}",
        err.message
    );

    let missing_table_plan = "{\"kind\": \"table\", \"table\": {\"id\": \"t\"}}";
    let err = parse_paperdraw_to_module(missing_table_plan).expect_err("missing table_plan");
    assert!(err.span.is_some());
    assert!(err.message.contains("table_plan"), "{}", err.message);

    let missing_figure_kind = "{\"figure\": {\"id\": \"f\"}}";
    let err = parse_paperdraw_to_module(missing_figure_kind).expect_err("missing kind");
    assert!(err.span.is_some());
    assert!(err.message.contains("kind"), "{}", err.message);

    let unknown_field = "{\"plan\": {\"conclusion\": \"x\", \"mood\": \"bold\"}}";
    let err = parse_paperdraw_to_module(unknown_field).expect_err("unknown struct field");
    assert!(err.span.is_some());
    assert!(
        err.message.contains("unknown field 'mood'"),
        "{}",
        err.message
    );

    let unclosed_fm = "---\nid: broken\n## plan\nconclusion: x\n";
    let err = parse_paperdraw_to_module(unclosed_fm).expect_err("unterminated front matter");
    assert!(err.span.is_some());
    assert!(
        err.message.contains("unterminated front matter"),
        "{}",
        err.message
    );

    let unknown_section = "## poster\nid: x\n";
    let err = parse_paperdraw_to_module(unknown_section).expect_err("unknown section");
    let span = err.span.expect("section span");
    assert_eq!(span.line, 1);
    assert!(
        err.message
            .contains("unsupported PaperDraw section 'poster'"),
        "{}",
        err.message
    );

    let bad_line = "## plan\nconclusion\n";
    let err = parse_paperdraw_to_module(bad_line).expect_err("malformed markdown line");
    let span = err.span.expect("line span");
    assert_eq!(span.line, 2);

    let bad_md_kind = "## figure figure-1 poster\nfigure_plan.content: x\n";
    let err = parse_paperdraw_to_module(bad_md_kind).expect_err("bad markdown kind");
    assert!(err.span.is_some());

    let plain = "not paperdraw";
    let err = parse_paperdraw_to_module(plain).expect_err("unsupported input");
    assert!(err.span.is_some());
    assert!(
        err.message.contains("unsupported PaperDraw input"),
        "{}",
        err.message
    );

    let empty = "   \n";
    let err = parse_paperdraw_to_module(empty).expect_err("empty input");
    assert!(err.message.contains("empty PaperDraw input"));
}

#[test]
fn unsupported_lowering_constructs_fail_closed() {
    // Preference/reference-only modules have IR but no visual display to lower.
    let metadata_only = parse_ok(
        "{\"preferences\": {\"density\": \"medium\"}, \"reference\": {\"paths\": [\"pool/a.png\"]}}",
    );
    assert!(lower_paperdraw_to_diagram(&metadata_only).is_err());
    assert!(lower_paperdraw_to_draw(&metadata_only).is_err());
    assert!(render_paperdraw_svg(&metadata_only).is_err());

    // An edge referring to an unknown node is preserved by the parser but
    // rejected fail-closed by the lowering bridge.
    let bad_edge = r#"{
      "plan": {"conclusion": "c"},
      "figure": {
        "id": "f",
        "kind": "experiment",
        "nodes": [{"id": "a", "label": "A"}],
        "edges": [{"from": "a", "to": "ghost"}]
      }
    }"#;
    let module = parse_ok(bad_edge);
    let err = lower_paperdraw_to_diagram(&module).expect_err("unknown edge node");
    assert!(
        err.message.contains("unknown node 'ghost'"),
        "{}",
        err.message
    );
    let err = lower_paperdraw_to_draw(&module).expect_err("unknown edge node draw");
    assert!(
        err.message.contains("unknown node 'ghost'"),
        "{}",
        err.message
    );

    // Empty non-paperdraw modules are rejected by lowering, never panic.
    let empty = Module::new(vec![]);
    assert!(lower_paperdraw_to_diagram(&empty).is_err());
    assert!(lower_paperdraw_to_draw(&empty).is_err());

    // Non-strict unknown fields still cannot smuggle bad schema into IR.
    let err =
        parse_paperdraw_to_module("{\"plan\": {\"conclusion\": 5}}").expect_err("type mismatch");
    assert!(err.span.is_some());
    let _: Result<Module, FrontendError> = Ok(parse_ok(PLAN_JSON));
}
