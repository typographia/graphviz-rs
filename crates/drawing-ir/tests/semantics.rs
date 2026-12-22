//! Cross-dialect shared semantic view tests (semantically consistent subset).
use drawing_ir::semantics::{
    Cardinality, LabelFormat, SequenceMessageKind, chart_info, class_members, entity_fields,
    label_format, relation_info, sequence_model, table_info,
};
use drawing_ir::{Attr, Module, Operation, Type};
use std::collections::BTreeMap;

fn dict(pairs: &[(&str, Attr)]) -> Attr {
    let mut map = BTreeMap::new();
    for (key, value) in pairs {
        map.insert((*key).to_string(), value.clone());
    }
    Attr::Dict(map)
}

fn node(id: &str, extra: &[(&str, Attr)]) -> Operation {
    let mut op = Operation::new("diagram.node")
        .with_attr("id", Attr::str(id))
        .with_result(0, Type::new("diagram.node"));
    for (key, value) in extra {
        op = op.with_attr(*key, value.clone());
    }
    op
}

fn edge(id: &str, extra: &[(&str, Attr)]) -> Operation {
    let mut op = Operation::new("diagram.edge")
        .with_attr("id", Attr::str(id))
        .with_result(0, Type::new("diagram.edge"));
    for (key, value) in extra {
        op = op.with_attr(*key, value.clone());
    }
    op
}

#[test]
fn class_members_normalize_mermaid_plantuml_and_d2_conventions() {
    let plantuml = node(
        "node:p",
        &[(
            "member",
            Attr::Array(vec![
                dict(&[
                    ("kind", Attr::str("field")),
                    ("raw", Attr::str("+name : String")),
                    ("name", Attr::str("name")),
                    ("type", Attr::str("String")),
                    ("visibility", Attr::str("public")),
                ]),
                dict(&[
                    ("kind", Attr::str("method")),
                    ("raw", Attr::str("+swim() void")),
                    ("name", Attr::str("swim")),
                    ("params", Attr::str("")),
                    ("return_type", Attr::str("void")),
                    ("visibility", Attr::str("public")),
                ]),
            ]),
        )],
    );
    let mermaid = node(
        "node:m",
        &[(
            "member",
            Attr::Array(vec![
                dict(&[
                    ("kind", Attr::str("member")),
                    ("raw", Attr::str("+name String")),
                    ("name", Attr::str("name")),
                    ("type", Attr::str("String")),
                    ("visibility", Attr::str("public")),
                    ("static", Attr::bool(false)),
                    ("abstract", Attr::bool(false)),
                ]),
                dict(&[
                    ("kind", Attr::str("method")),
                    ("raw", Attr::str("+swim() void")),
                    ("name", Attr::str("swim")),
                    ("params", Attr::str("")),
                    ("return", Attr::str("void")),
                    ("visibility", Attr::str("public")),
                    ("static", Attr::bool(false)),
                    ("abstract", Attr::bool(false)),
                ]),
            ]),
        )],
    );
    let p = class_members(&plantuml);
    let m = class_members(&mermaid);
    assert_eq!(p.len(), 2);
    assert_eq!(m.len(), 2);
    assert_eq!(p[0].kind_name(), "field");
    assert_eq!(m[0].kind_name(), "field"); // Mermaid "member" -> canonical field
    assert_eq!(p[0].name, m[0].name);
    assert_eq!(p[0].ty, m[0].ty);
    assert_eq!(p[0].visibility, m[0].visibility);
    assert_eq!(p[1].kind_name(), "method");
    assert_eq!(m[1].kind_name(), "method");
    assert_eq!(p[1].return_type, Some("void".to_string()));
    assert_eq!(m[1].return_type, Some("void".to_string())); // "return" -> return_type

    // D2 class fields live only in body d2_class_members (no member attr).
    let d2 = node(
        "node:d2",
        &[(
            "member",
            Attr::Array(vec![dict(&[
                ("name", Attr::str("count")),
                ("type", Attr::str("int")),
                ("constraints", Attr::Array(vec![Attr::str("not_null")])),
            ])]),
        )],
    );
    let d = class_members(&d2);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].kind_name(), "field");
    assert_eq!(d[0].name.as_deref(), Some("count"));
    assert_eq!(d[0].ty.as_deref(), Some("int"));
    assert_eq!(d[0].constraints, vec!["not_null"]);
    assert_eq!(d[0].visibility, None);
}

#[test]
fn entity_fields_normalize_er_sql_conventions() {
    let mermaid = node(
        "node:m",
        &[(
            "entity",
            dict(&[
                ("name", Attr::str("CUSTOMER")),
                (
                    "fields",
                    Attr::Array(vec![dict(&[
                        ("raw", Attr::str("string name PK \"customer name\"")),
                        ("name", Attr::str("name")),
                        ("type", Attr::str("string")),
                        ("keys", Attr::Array(vec![Attr::str("PK")])),
                        ("comment", Attr::str("customer name")),
                    ])]),
                ),
            ]),
        )],
    );
    let plantuml = node(
        "node:p",
        &[(
            "entity",
            dict(&[
                ("kind", Attr::str("entity")),
                (
                    "fields",
                    Attr::Array(vec![dict(&[
                        ("raw", Attr::str("*name : string")),
                        ("name", Attr::str("name")),
                        ("type", Attr::str("string")),
                        ("key", Attr::bool(true)),
                        ("label", Attr::str("customer name")),
                    ])]),
                ),
            ]),
        )],
    );
    let d2 = node(
        "node:d",
        &[(
            "entity",
            dict(&[(
                "fields",
                Attr::Array(vec![dict(&[
                    ("name", Attr::str("name")),
                    ("type", Attr::str("string")),
                    ("constraints", Attr::Array(vec![Attr::str("primary_key")])),
                ])]),
            )]),
        )],
    );
    let textusm = node(
        "node:t",
        &[(
            "entity",
            dict(&[(
                "fields",
                Attr::Array(vec![dict(&[
                    ("name", Attr::str("name")),
                    ("data_type", Attr::str("string")),
                    ("qualifiers", Attr::Array(vec![Attr::str("PK")])),
                    ("raw", Attr::str("name string PK")),
                ])]),
            )]),
        )],
    );
    let m = entity_fields(&mermaid);
    let p = entity_fields(&plantuml);
    let d = entity_fields(&d2);
    let t = entity_fields(&textusm);
    for fields in [&m, &p, &d, &t] {
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].name, "name");
        assert_eq!(fields[0].ty.as_deref(), Some("string"));
    }
    // PK/primary_key tokens align across Mermaid, D2 and TextUSM.
    assert_eq!(m[0].keys, vec!["primary_key"]);
    assert_eq!(d[0].keys, vec!["primary_key"]);
    assert_eq!(t[0].keys, vec!["primary_key"]);
    // PlantUML crowfoot `*` is only known as a neutral key token; raw kept.
    assert_eq!(p[0].keys, vec!["key"]);
    assert_eq!(p[0].label.as_deref(), Some("customer name"));
    assert_eq!(m[0].comment.as_deref(), Some("customer name"));
}

#[test]
fn sequence_model_aligns_participants_messages_and_fragments() {
    let plantuml_actor = node(
        "node:p_actor",
        &[
            ("label", Attr::str("Alice")),
            ("element_kind", Attr::str("actor")),
            (
                "sequence",
                dict(&[
                    ("kind", Attr::str("participant")),
                    ("participant", Attr::str("actor")),
                    (
                        "activation",
                        Attr::Array(vec![dict(&[
                            ("action", Attr::str("activate")),
                            ("line", Attr::int(2)),
                        ])]),
                    ),
                ]),
            ),
            ("body", dict(&[("participant_kind", Attr::str("actor"))])),
        ],
    );
    let mermaid_actor = node(
        "node:m_actor",
        &[
            ("label", Attr::str("Alice")),
            ("element_kind", Attr::str("actor")),
            (
                "sequence",
                dict(&[
                    ("kind", Attr::str("participant")),
                    ("participant", Attr::str("actor")),
                ]),
            ),
        ],
    );
    let d2_actor = node(
        "node:d2_actor",
        &[
            ("label", Attr::str("Alice")),
            ("element_kind", Attr::str("actor")),
            (
                "sequence",
                dict(&[
                    ("kind", Attr::str("participant")),
                    ("participant", Attr::str("Alice")),
                ]),
            ),
        ],
    );
    let mermaid_participant = node(
        "node:m_p",
        &[
            ("label", Attr::str("Bob")),
            ("element_kind", Attr::str("lifeline")),
            (
                "sequence",
                dict(&[
                    ("kind", Attr::str("participant")),
                    ("participant", Attr::str("lifeline")),
                ]),
            ),
        ],
    );
    let textusm_participant = node(
        "node:t_p",
        &[
            ("label", Attr::str("Bob")),
            ("element_kind", Attr::str("lifeline")),
            (
                "sequence",
                dict(&[
                    ("kind", Attr::str("participant")),
                    ("participant", Attr::str("lifeline")),
                ]),
            ),
        ],
    );
    let fragment_cluster = Operation::new("diagram.cluster")
        .with_attr("id", Attr::str("cluster:0"))
        .with_attr("cluster_kind", Attr::str("combined_fragment"))
        .with_attr(
            "fragment",
            dict(&[
                ("kind", Attr::str("alt")),
                (
                    "guards",
                    Attr::Array(vec![Attr::str("ok"), Attr::str("else")]),
                ),
                ("operands", Attr::int(2)),
            ]),
        )
        .with_result(1, Type::new("diagram.cluster"));
    let mermaid_fragment_cluster = Operation::new("diagram.cluster")
        .with_attr("id", Attr::str("cluster:0"))
        .with_attr("cluster_kind", Attr::str("fragment"))
        .with_attr(
            "fragment",
            dict(&[
                ("kind", Attr::str("alt")),
                (
                    "guards",
                    Attr::Array(vec![Attr::str("ok"), Attr::str("else")]),
                ),
            ]),
        )
        .with_result(2, Type::new("diagram.cluster"));

    let mermaid_sync = edge(
        "edge:m1",
        &[
            ("label", Attr::str("call")),
            ("source_id", Attr::str("node:m_actor")),
            ("target_id", Attr::str("node:m_p")),
            ("edge_kind", Attr::str("message")),
            (
                "sequence",
                dict(&[
                    ("kind", Attr::str("message")),
                    ("arrow", Attr::str("->>")),
                    ("reply", Attr::bool(false)),
                    ("number", Attr::int(1)),
                ]),
            ),
            ("fragment_id", Attr::str("cluster:0")),
        ],
    );
    let plantuml_sync = edge(
        "edge:p1",
        &[
            ("label", Attr::str("call")),
            ("source_id", Attr::str("node:p_actor")),
            ("target_id", Attr::str("node:p_bob")),
            ("edge_kind", Attr::str("message")),
            (
                "sequence",
                dict(&[
                    ("kind", Attr::str("message")),
                    ("arrow", Attr::str("->")),
                    ("reply", Attr::bool(false)),
                    ("number", Attr::int(1)),
                    ("activation", Attr::str("activate")),
                ]),
            ),
            ("fragment_id", Attr::str("cluster:0")),
        ],
    );
    let mermaid_reply = edge(
        "edge:m2",
        &[(
            "sequence",
            dict(&[
                ("kind", Attr::str("reply")),
                ("arrow", Attr::str("-->>")),
                ("reply", Attr::bool(true)),
                ("number", Attr::int(2)),
            ]),
        )],
    );
    let plantuml_reply = edge(
        "edge:p2",
        &[(
            "sequence",
            dict(&[
                ("kind", Attr::str("message")),
                ("arrow", Attr::str("-->")),
                ("reply", Attr::bool(true)),
                ("number", Attr::int(2)),
            ]),
        )],
    );
    let textusm_found = edge(
        "edge:t1",
        &[(
            "sequence",
            dict(&[
                ("kind", Attr::str("found")),
                ("arrow", Attr::str("o->")),
                ("reply", Attr::bool(false)),
                ("number", Attr::int(3)),
            ]),
        )],
    );
    let mermaid_destroy = edge(
        "edge:m3",
        &[(
            "sequence",
            dict(&[
                ("kind", Attr::str("destroy")),
                ("destroy", Attr::str("target")),
                ("reply", Attr::bool(false)),
            ]),
        )],
    );

    let module = Module::new(vec![
        plantuml_actor,
        mermaid_actor,
        d2_actor,
        mermaid_participant,
        textusm_participant,
        fragment_cluster,
        mermaid_fragment_cluster,
        mermaid_sync,
        plantuml_sync,
        mermaid_reply,
        plantuml_reply,
        textusm_found,
        mermaid_destroy,
    ]);
    let model = sequence_model(&module);
    assert_eq!(model.participants.len(), 5);
    let kinds: BTreeMap<&str, Option<&str>> = model
        .participants
        .iter()
        .map(|p| (p.id.as_str(), p.kind.as_deref()))
        .collect();
    assert_eq!(kinds["node:p_actor"], Some("actor"));
    assert_eq!(kinds["node:m_actor"], Some("actor"));
    assert_eq!(kinds["node:d2_actor"], Some("actor"));
    assert_eq!(kinds["node:m_p"], Some("participant"));
    assert_eq!(kinds["node:t_p"], Some("participant"));
    let events = model
        .participants
        .iter()
        .find(|p| p.id == "node:p_actor")
        .expect("p actor");
    assert_eq!(events.activation_events, vec!["activate"]);

    let msg = |id: &str| model.messages.iter().find(|m| m.id == id).expect(id);
    assert_eq!(msg("edge:m1").kind, SequenceMessageKind::Sync);
    assert_eq!(msg("edge:p1").kind, SequenceMessageKind::Sync);
    assert_eq!(msg("edge:m1").number, Some(1));
    assert_eq!(msg("edge:p1").number, Some(1));
    assert_eq!(msg("edge:m1").fragment_id.as_deref(), Some("cluster:0"));
    assert_eq!(msg("edge:p1").fragment_id.as_deref(), Some("cluster:0"));
    assert_eq!(msg("edge:m2").kind, SequenceMessageKind::Reply);
    assert_eq!(msg("edge:p2").kind, SequenceMessageKind::Reply);
    assert_eq!(msg("edge:m2").number, Some(2));
    assert_eq!(msg("edge:p2").number, Some(2));
    assert_eq!(msg("edge:t1").kind, SequenceMessageKind::Found);
    assert_eq!(msg("edge:m3").kind, SequenceMessageKind::Destroy);
    assert!(msg("edge:m3").destroy);

    assert_eq!(model.fragments.len(), 2);
    for fragment in &model.fragments {
        assert_eq!(fragment.kind, "alt");
        assert_eq!(fragment.guards, vec!["ok", "else"]);
        assert_eq!(fragment.operands, 2);
    }
}

#[test]
fn relation_cardinality_harmonizes_key_spellings_and_preserves_raw() {
    let mermaid_class = edge(
        "edge:m",
        &[
            ("relation_kind", Attr::str("generalization")),
            (
                "body",
                dict(&[
                    ("cardinality_source", Attr::str("\"1\"")),
                    ("cardinality_target", Attr::str("\"0..*\"")),
                ]),
            ),
        ],
    );
    let plantuml_class = edge(
        "edge:p",
        &[
            ("relation_kind", Attr::str("generalization")),
            (
                "body",
                dict(&[
                    ("source_multiplicity", Attr::str("1")),
                    ("target_multiplicity", Attr::str("0..* ")),
                ]),
            ),
        ],
    );
    let m = relation_info(&mermaid_class);
    let p = relation_info(&plantuml_class);
    assert_eq!(m.uml_relation_kind.as_deref(), Some("generalization"));
    assert_eq!(p.uml_relation_kind.as_deref(), Some("generalization"));
    assert_eq!(
        m.source.as_ref().map(|v| v.semantic),
        Some(Some(Cardinality::ExactlyOne))
    );
    assert_eq!(
        p.source.as_ref().map(|v| v.semantic),
        Some(Some(Cardinality::ExactlyOne))
    );
    assert_eq!(
        m.target.as_ref().map(|v| v.semantic),
        Some(Some(Cardinality::ZeroOrMore))
    );
    assert_eq!(
        p.target.as_ref().map(|v| v.semantic),
        Some(Some(Cardinality::ZeroOrMore))
    );
    assert_eq!(m.source.expect("m source").raw, "\"1\"");
    assert_eq!(p.source.expect("p source").raw, "1");

    let mermaid_er = edge(
        "edge:mer",
        &[
            ("relation_kind", Attr::str("association")),
            (
                "body",
                dict(&[
                    ("cardinality_from", Attr::str("exactly_one")),
                    ("cardinality_to", Attr::str("zero_or_more")),
                    ("raw_cardinality_from", Attr::str("||")),
                    ("raw_cardinality_to", Attr::str("}o")),
                    ("identifying", Attr::bool(true)),
                ]),
            ),
        ],
    );
    let plantuml_er = edge(
        "edge:per",
        &[
            ("relation_kind", Attr::str("association")),
            (
                "body",
                dict(&[
                    ("source_cardinality", Attr::str("||")),
                    ("target_cardinality", Attr::str("}o")),
                    ("identifying", Attr::bool(true)),
                    ("erd_flavor", Attr::str("crowfoot")),
                ]),
            ),
        ],
    );
    let mer = relation_info(&mermaid_er);
    let per = relation_info(&plantuml_er);
    assert_eq!(
        mer.source.expect("mer s").semantic,
        Some(Cardinality::ExactlyOne)
    );
    assert_eq!(
        per.source.expect("per s").semantic,
        Some(Cardinality::ExactlyOne)
    );
    assert_eq!(
        mer.target.expect("mer t").semantic,
        Some(Cardinality::ZeroOrMore)
    );
    assert_eq!(
        per.target.expect("per t").semantic,
        Some(Cardinality::ZeroOrMore)
    );
    assert_eq!(mer.identifying, Some(true));
    assert_eq!(per.identifying, Some(true));
    assert_eq!(per.notation.as_deref(), Some("crowfoot"));

    let textusm_er = edge(
        "edge:ter",
        &[
            ("relation_kind", Attr::str("one_to_many")),
            (
                "body",
                dict(&[
                    ("left_cardinality", Attr::str("1")),
                    ("right_cardinality", Attr::str("*")),
                ]),
            ),
        ],
    );
    let ter = relation_info(&textusm_er);
    assert_eq!(
        ter.source.expect("ter s").semantic,
        Some(Cardinality::ExactlyOne)
    );
    assert_eq!(ter.target.expect("ter t").semantic, Some(Cardinality::Many));
    // ER cardinality-named relation kind is not a UML relation kind.
    assert_eq!(ter.uml_relation_kind, None);
    assert_eq!(ter.relation_kind.as_deref(), Some("one_to_many"));

    let canonical = edge(
        "edge:c",
        &[
            ("source_multiplicity", Attr::str("1")),
            ("target_multiplicity", Attr::str("0..*")),
            ("identifying", Attr::bool(false)),
            ("notation", Attr::str("crowfoot")),
            (
                "body",
                dict(&[
                    ("source_cardinality", Attr::str("0..1")),
                    ("identifying", Attr::bool(true)),
                    ("erd_flavor", Attr::str("chen")),
                ]),
            ),
        ],
    );
    let c = relation_info(&canonical);
    assert_eq!(
        c.source.as_ref().map(|v| v.semantic),
        Some(Some(Cardinality::ExactlyOne))
    );
    assert_eq!(
        c.target.as_ref().map(|v| v.semantic),
        Some(Some(Cardinality::ZeroOrMore))
    );
    assert_eq!(c.identifying, Some(false));
    assert_eq!(c.notation.as_deref(), Some("crowfoot"));
}

#[test]
fn chart_info_aligns_mermaid_slices_and_plantuml_data() {
    let mermaid = Operation::new("diagram.chart")
        .with_attr("id", Attr::str("chart:0"))
        .with_attr("chart_kind", Attr::str("pie"))
        .with_attr("title", Attr::str("Shares"))
        .with_attr(
            "chart",
            dict(&[
                ("kind", Attr::str("pie")),
                (
                    "categories",
                    Attr::Array(vec![Attr::str("A"), Attr::str("B")]),
                ),
                (
                    "series",
                    Attr::Array(vec![dict(&[
                        ("name", Attr::str("values")),
                        (
                            "values",
                            Attr::Array(vec![Attr::float(1.0), Attr::float(2.0)]),
                        ),
                    ])]),
                ),
                (
                    "slices",
                    Attr::Array(vec![
                        dict(&[("label", Attr::str("A")), ("value", Attr::float(1.0))]),
                        dict(&[("label", Attr::str("B")), ("value", Attr::float(2.0))]),
                    ]),
                ),
                ("showData", Attr::bool(false)),
            ]),
        );
    let plantuml = Operation::new("diagram.chart")
        .with_attr("id", Attr::str("chart:0"))
        .with_attr("chart_kind", Attr::str("pie"))
        .with_attr("title", Attr::str("Shares"))
        .with_attr(
            "chart",
            dict(&[
                ("kind", Attr::str("pie")),
                (
                    "categories",
                    Attr::Array(vec![Attr::str("A"), Attr::str("B")]),
                ),
                (
                    "series",
                    Attr::Array(vec![dict(&[
                        ("name", Attr::str("values")),
                        (
                            "values",
                            Attr::Array(vec![Attr::float(1.0), Attr::float(2.0)]),
                        ),
                    ])]),
                ),
                (
                    "data",
                    Attr::Array(vec![
                        dict(&[("label", Attr::str("A")), ("value", Attr::float(1.0))]),
                        dict(&[("label", Attr::str("B")), ("value", Attr::float(2.0))]),
                    ]),
                ),
            ]),
        );
    let m = chart_info(&mermaid).expect("mermaid chart");
    let p = chart_info(&plantuml).expect("plantuml chart");
    assert_eq!(m, p);
    assert_eq!(m.kind, "pie");
    assert_eq!(m.title.as_deref(), Some("Shares"));
    assert_eq!(m.categories, vec!["A", "B"]);
    assert_eq!(m.series.len(), 1);
    assert_eq!(m.series[0].values, vec![1.0, 2.0]);
    assert_eq!(m.slices.len(), 2);
    assert_eq!(m.slices[1].label, "B");
    assert_eq!(m.slices[1].value, 2.0);
}

#[test]
fn table_info_aligns_table_conventions() {
    let plantuml = Operation::new("diagram.table")
        .with_attr("id", Attr::str("table:0"))
        .with_attr(
            "table",
            dict(&[
                (
                    "columns",
                    Attr::Array(vec![Attr::str("name"), Attr::str("score")]),
                ),
                (
                    "rows",
                    Attr::Array(vec![
                        Attr::Array(vec![Attr::str("Alice"), Attr::str("10")]),
                        Attr::Array(vec![Attr::str("Bob"), Attr::str("20")]),
                    ]),
                ),
                ("header", Attr::bool(true)),
                ("caption", Attr::str("Scores")),
            ]),
        );
    let paperdraw = Operation::new("diagram.table")
        .with_attr("id", Attr::str("table:0"))
        .with_attr(
            "table",
            dict(&[
                (
                    "columns",
                    Attr::Array(vec![Attr::str("name"), Attr::str("score")]),
                ),
                (
                    "rows",
                    Attr::Array(vec![
                        Attr::Array(vec![Attr::str("Alice"), Attr::str("10")]),
                        Attr::Array(vec![Attr::str("Bob"), Attr::str("20")]),
                    ]),
                ),
                ("header", Attr::bool(true)),
                ("caption", Attr::str("Scores")),
                ("notes", Attr::str("n")),
            ]),
        );
    let p = table_info(&plantuml).expect("plantuml table");
    let d = table_info(&paperdraw).expect("paperdraw table");
    assert_eq!(p.columns.len(), 2);
    assert_eq!(p.columns[0].name, "name");
    assert_eq!(p.rows, vec![vec!["Alice", "10"], vec!["Bob", "20"]]);
    assert!(p.header);
    assert_eq!(p.caption.as_deref(), Some("Scores"));
    assert_eq!(p.notes, None);
    assert_eq!(d.notes.as_deref(), Some("n"));
    assert_eq!(p.columns, d.columns);
    assert_eq!(p.rows, d.rows);
}

#[test]
fn label_format_normalizes_shared_formats_and_preserves_dialect_specific() {
    let dot_html = node(
        "node:d",
        &[("metadata", dict(&[("dot_label_kind", Attr::str("html"))]))],
    );
    let d2_md = node(
        "node:m",
        &[("d2_node", dict(&[("label_kind", Attr::str("markdown"))]))],
    );
    let d2_block = node(
        "node:b",
        &[("d2_node", dict(&[("label_kind", Attr::str("block:tex"))]))],
    );
    assert_eq!(label_format(&dot_html), Some(LabelFormat::Html));
    assert_eq!(label_format(&d2_md), Some(LabelFormat::Markdown));
    assert_eq!(
        label_format(&d2_block),
        Some(LabelFormat::Other("block:tex".to_string()))
    );
    let dot_record = node(
        "node:r",
        &[("metadata", dict(&[("dot_label_kind", Attr::str("record"))]))],
    );
    assert_eq!(label_format(&dot_record), Some(LabelFormat::Record));
    let plain = node(
        "node:p",
        &[("metadata", dict(&[("dot_label_kind", Attr::str("plain"))]))],
    );
    assert_eq!(label_format(&plain), Some(LabelFormat::Plain));
}
