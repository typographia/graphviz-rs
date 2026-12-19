//! Cross-dialect semantic alignment checks using the shared Drawing IR views.
#![cfg(all(
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2",
    feature = "text-textusm"
))]

use drawing_ir::semantics::{
    ClassMemberKind, LabelFormat, SequenceMessageKind, chart_info, class_members, entity_fields,
    label_format, sequence_model,
};
use drawing_ir::{Attr, Module, Operation};
use graphviz::frontends::d2::{parse_d2_to_module, render_diagram_module_svg};
use graphviz::frontends::mermaid::parse_mermaid_to_module;
use graphviz::frontends::plantuml::parse_plantuml_to_module;
use graphviz::frontends::textusm::parse_textusm_to_module;

fn collect_named<'a>(ops: &'a [Operation], name: &str, out: &mut Vec<&'a Operation>) {
    for op in ops {
        if op.name == name {
            out.push(op);
        }
        for region in &op.regions {
            collect_named(&region.ops, name, out);
        }
    }
}

fn ops_named<'a>(module: &'a Module, name: &str) -> Vec<&'a Operation> {
    let mut out = Vec::new();
    collect_named(&module.ops, name, &mut out);
    out
}

fn find_node<'a>(module: &'a Module, label: &str) -> &'a Operation {
    ops_named(module, "diagram.node")
        .into_iter()
        .find(|op| matches!(op.attrs.get("label"), Some(Attr::Str(value)) if value == label))
        .unwrap_or_else(|| panic!("node {label} not found"))
}

#[test]
fn class_members_align_between_mermaid_and_plantuml() {
    let mermaid = parse_mermaid_to_module(
        "classDiagram\nclass Animal {\n  +String name\n  +swim() void\n}\n",
    )
    .expect("mermaid class");
    let plantuml = parse_plantuml_to_module(
        "@startuml\nclass Animal {\n  +name : String\n  +swim() : void\n}\n@enduml\n",
    )
    .expect("plantuml class");
    let m = class_members(find_node(&mermaid, "Animal"));
    let p = class_members(find_node(&plantuml, "Animal"));
    assert_eq!(m.len(), 2);
    assert_eq!(p.len(), 2);
    for (mm, pp) in m.iter().zip(p.iter()) {
        assert_eq!(mm.kind, pp.kind, "kind for {:?} vs {:?}", mm, pp);
        assert_eq!(mm.name, pp.name);
        assert_eq!(mm.ty, pp.ty);
        assert_eq!(mm.visibility, pp.visibility);
        assert_eq!(mm.params, pp.params);
        assert_eq!(mm.return_type, pp.return_type);
        assert_eq!(mm.is_static, pp.is_static);
        assert_eq!(mm.is_abstract, pp.is_abstract);
    }
    assert_eq!(m[0].kind, ClassMemberKind::Field);
    assert_eq!(m[1].kind, ClassMemberKind::Method);
}

#[test]
fn entity_fields_align_between_mermaid_d2_and_textusm() {
    let mermaid =
        parse_mermaid_to_module("erDiagram\n  USERS {\n    int id PK\n    varchar email UK\n  }\n")
            .expect("mermaid er");
    let d2 = parse_d2_to_module(
        "users: Users {\n  shape: sql_table\n  id: int {constraint: primary_key}\n  email: varchar {constraint: UNQ}\n}\n",
    )
    .expect("d2 sql_table");
    let textusm = parse_textusm_to_module(
        "#er\nrelations\n    Users - Orders\ntables\n    Users\n        id int pk\n        email varchar uk\n    Orders\n        id int pk\n",
    )
    .expect("textusm er");
    let m = entity_fields(find_node(&mermaid, "USERS"));
    let d = entity_fields(
        ops_named(&d2, "diagram.node")
            .into_iter()
            .find(|op| matches!(op.attrs.get("shape"), Some(Attr::Str(s)) if s == "sql_table"))
            .expect("d2 sql_table node"),
    );
    let t = entity_fields(find_node(&textusm, "Users"));
    for fields in [&m, &d, &t] {
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].name, "id");
        assert_eq!(fields[0].ty.as_deref(), Some("int"));
        assert_eq!(fields[0].keys, vec!["primary_key"], "fields: {fields:?}");
        assert_eq!(fields[1].name, "email");
        assert_eq!(fields[1].ty.as_deref(), Some("varchar"));
        assert_eq!(fields[1].keys, vec!["unique"], "fields: {fields:?}");
    }
}

#[test]
fn sequence_messages_and_participants_align_across_dialects() {
    let mermaid = parse_mermaid_to_module(
        "sequenceDiagram\n  actor Alice\n  actor Bob\n  Alice->>Bob: call\n  Bob-->>Alice: reply\n",
    )
    .expect("mermaid seq");
    let plantuml = parse_plantuml_to_module(
        "@startuml\nactor Alice\nactor Bob\nAlice -> Bob : call\nBob --> Alice : reply\n@enduml\n",
    )
    .expect("plantuml seq");
    let d2 =
        parse_d2_to_module("shape: sequence_diagram\nalice: Alice\nbob: Bob\nalice -> bob: call\n")
            .expect("d2 seq");
    let textusm = parse_textusm_to_module(
        "#sequence\nparticipant\n    Alice\n    Bob\nAlice -> Bob\n    call\nBob --> Alice\n    reply\n",
    )
    .expect("textusm seq");

    let m = sequence_model(&mermaid);
    let p = sequence_model(&plantuml);
    let d = sequence_model(&d2);
    let t = sequence_model(&textusm);

    // Participants: actor kinds align Mermaid/PlantUML/D2; TextUSM default
    // lifeline normalizes to participant.
    for model in [&m, &p, &d] {
        assert_eq!(model.participants.len(), 2, "{model:?}");
        assert!(
            model
                .participants
                .iter()
                .all(|p| p.kind.as_deref() == Some("actor")),
            "{model:?}"
        );
    }
    assert_eq!(t.participants.len(), 2);
    assert!(
        t.participants
            .iter()
            .all(|p| p.kind.as_deref() == Some("participant"))
    );

    let message_view = |model: &drawing_ir::semantics::SequenceModel| -> Vec<(Option<String>, SequenceMessageKind, bool)> {
        model
            .messages
            .iter()
            .map(|m| (m.label.clone(), m.kind.clone(), m.reply))
            .collect()
    };
    assert_eq!(
        message_view(&m),
        vec![
            (Some("call".to_string()), SequenceMessageKind::Sync, false),
            (Some("reply".to_string()), SequenceMessageKind::Reply, true),
        ]
    );
    assert_eq!(message_view(&m), message_view(&p));
    assert_eq!(message_view(&t), message_view(&m));
    assert_eq!(message_view(&d).len(), 1);
    assert_eq!(
        message_view(&d)[0],
        (Some("call".to_string()), SequenceMessageKind::Sync, false)
    );
}

#[test]
fn pie_chart_data_aligns_between_mermaid_and_plantuml() {
    let mermaid = parse_mermaid_to_module("pie\n  \"A\" : 1\n  \"B\" : 2\n").expect("mermaid pie");
    let plantuml = parse_plantuml_to_module("@startpie\n\"A\" : 1\n\"B\" : 2\n@endpie\n")
        .expect("plantuml pie");
    let m = chart_info(ops_named(&mermaid, "diagram.chart")[0]).expect("mermaid chart");
    let p = chart_info(ops_named(&plantuml, "diagram.chart")[0]).expect("plantuml chart");
    assert_eq!(m.kind, "pie");
    assert_eq!(m, p);
    assert_eq!(m.categories, vec!["A", "B"]);
    assert_eq!(m.slices.len(), 2);
    assert_eq!(m.slices[0].value, 1.0);
    assert_eq!(m.slices[1].value, 2.0);
}

#[test]
fn label_format_aligns_markdown_and_html_across_d2_dot() {
    let d2 = parse_d2_to_module("a: |md # Title |\n").expect("d2 markdown label");
    let d2_node = find_node(&d2, "# Title");
    assert_eq!(label_format(d2_node), Some(LabelFormat::Markdown));

    let dot = graphviz::ir_frontend::parse_dot_to_module("digraph { a [label=<<b>hi</b>>] }")
        .expect("dot html");
    let dot_node = ops_named(&dot, "diagram.node")
        .into_iter()
        .find(|op| matches!(op.attrs.get("id"), Some(Attr::Str(s)) if s.starts_with("node:")))
        .expect("dot node");
    assert_eq!(label_format(dot_node), Some(LabelFormat::Html));
}

#[test]
fn shared_ir_views_do_not_break_preview_rendering() {
    let mermaid = parse_mermaid_to_module("flowchart TD\n A[Start] --> B[Done]\n").expect("flow");
    let d2 = parse_d2_to_module("a -> b\n").expect("d2");
    let plantuml =
        parse_plantuml_to_module("@startuml\nclass A\nA --> B\n@enduml").expect("plantuml");
    assert!(
        render_diagram_module_svg(&d2)
            .expect("d2 svg")
            .contains("<svg")
    );
    let _ = (mermaid, plantuml);
}
