use drawing_ir::schema_gen;
use drawing_ir::{
    Attr, Module, Operation, Type, decode_bitcode, encode_bitcode, parse_generic, print_generic,
    semantic_hash, verify_module,
};

struct B {
    ops: Vec<Operation>,
    next: u32,
}
impl B {
    fn new() -> Self {
        Self {
            ops: Vec::new(),
            next: 0,
        }
    }
    fn push(&mut self, op: Operation) {
        self.ops.push(op);
    }
    fn emit(&mut self, op: Operation, ty: &str) -> u32 {
        let id = self.next;
        self.next += 1;
        self.ops.push(op.with_result(id, Type::new(ty)));
        id
    }
    fn module(self) -> Module {
        Module::new(self.ops)
    }
}

fn vd(pairs: &[(&'static str, Attr)]) -> Attr {
    let mut map = std::collections::BTreeMap::new();
    for (k, v) in pairs {
        map.insert((*k).to_string(), v.clone());
    }
    Attr::Dict(map)
}

fn check(case: &str, module: Module) {
    verify_module(&module).unwrap_or_else(|e| panic!("{case}: verify failed: {e:?}"));
    let text = print_generic(&module);
    let parsed = parse_generic(&text).unwrap_or_else(|e| panic!("{case}: parse failed: {e}"));
    verify_module(&parsed).unwrap_or_else(|e| panic!("{case}: parsed verify failed: {e:?}"));
    assert_eq!(print_generic(&parsed), text, "{case}: text roundtrip");
    let bytes = encode_bitcode(&module).unwrap_or_else(|e| panic!("{case}: encode: {e}"));
    let decoded = decode_bitcode(&bytes).unwrap_or_else(|e| panic!("{case}: decode: {e}"));
    assert_eq!(decoded, module, "{case}: bitcode roundtrip");
    assert_eq!(
        semantic_hash(&parsed),
        semantic_hash(&decoded),
        "{case}: semantic hash"
    );
}

fn node(b: &mut B, kind: &str, extra: (&str, Attr)) -> u32 {
    b.emit(
        Operation::new("diagram.node")
            .with_attr("id", Attr::str(kind))
            .with_attr("element_kind", Attr::str("task"))
            .with_attr(extra.0, extra.1),
        "diagram.node",
    )
}

fn graph_case(kind: &str, extra: (&str, Attr)) -> Module {
    let mut b = B::new();
    let _page = b.emit(
        Operation::new("diagram.page")
            .with_attr("id", Attr::str(format!("page-{kind}")))
            .with_attr(
                "canvas",
                vd(&[
                    ("width", Attr::float(1280.0)),
                    ("height", Attr::float(720.0)),
                    ("unit", Attr::str("px")),
                ]),
            ),
        "diagram.page",
    );
    let _c = b.emit(
        Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str(format!("page-{kind}")))
            .with_attr("id", Attr::str("cluster"))
            .with_attr("label", Attr::str(kind))
            .with_attr("cluster_kind", Attr::str("group"))
            .with_attr(
                "body",
                vd(&[
                    ("kind", Attr::str(kind)),
                    ("raw_body", Attr::str("semantic payload")),
                ]),
            ),
        "diagram.cluster",
    );
    let a = b.emit(
        Operation::new("diagram.node")
            .with_attr("page_id", Attr::str(format!("page-{kind}")))
            .with_attr("parent_id", Attr::str("cluster"))
            .with_attr("id", Attr::str("a"))
            .with_attr("label", Attr::str("A"))
            .with_attr("element_kind", Attr::str("task"))
            .with_attr(extra.0, extra.1)
            .with_attr(
                "body",
                vd(&[
                    ("fields", Attr::Array(vec![Attr::str("id")])),
                    ("raw_body", Attr::str("details")),
                ]),
            ),
        "diagram.node",
    );
    let z = node(
        &mut b,
        "entity",
        (
            "body",
            vd(&[("kind", Attr::str("entity")), ("raw_body", Attr::str("child"))]),
        ),
    );
    b.emit(
        Operation::new("diagram.edge")
            .with_operand(a, Type::new("diagram.node"))
            .with_operand(z, Type::new("diagram.node"))
            .with_attr("id", Attr::str("e"))
            .with_attr("edge_kind", Attr::str("relation"))
            .with_attr("relation_kind", Attr::str("association"))
            .with_attr("label", Attr::str("link"))
            .with_attr(
                "body",
                vd(&[
                    ("multiplicity", Attr::str("1..*")),
                    ("role", Attr::str("target")),
                ]),
            ),
        "diagram.edge",
    );
    b.module()
}

fn chart_kind_for(kind: &str) -> &str {
    match kind {
        "Gantt" => "gantt",
        "Pie" => "pie",
        "XYChart" => "xy",
        "Journey" => "journey",
        "Timeline" => "timeline",
        "Quadrant" => "quadrant",
        "Sankey" => "sankey",
        "Radar" => "radar",
        "Treemap" => "treemap",
        other => other,
    }
}

fn chart_attr(kind: &str) -> Attr {
    let mut map = std::collections::BTreeMap::new();
    map.insert("kind".to_string(), Attr::str(kind));
    map.insert(
        "categories".to_string(),
        Attr::Array(vec![Attr::str("c1"), Attr::str("c2")]),
    );
    map.insert(
        "series".to_string(),
        Attr::Array(vec![vd(&[
            ("name", Attr::str("s1")),
            (
                "values",
                Attr::Array(vec![Attr::float(10.0), Attr::float(20.0)]),
            ),
            (
                "points",
                Attr::Array(vec![vd(&[
                    ("label", Attr::str("p1")),
                    ("x", Attr::float(1.0)),
                    ("y", Attr::float(2.0)),
                ])]),
            ),
            (
                "tasks",
                Attr::Array(vec![vd(&[
                    ("label", Attr::str("task")),
                    ("start", Attr::str("2026-01-01")),
                    ("duration", Attr::str("7d")),
                    ("status", Attr::str("done")),
                    ("after", Attr::str("t0")),
                    ("milestone", Attr::bool(false)),
                ])]),
            ),
            ("events", Attr::Array(vec![Attr::str("ev")])),
            ("periods", Attr::Array(vec![Attr::str("q1")])),
            ("actors", Attr::Array(vec![Attr::str("user")])),
            ("sections", Attr::Array(vec![Attr::str("sec")])),
        ])]),
    );
    map.insert(
        "flows".to_string(),
        Attr::Array(vec![vd(&[
            ("from", Attr::str("a")),
            ("to", Attr::str("b")),
            ("value", Attr::float(5.0)),
        ])]),
    );
    map.insert(
        "axes".to_string(),
        vd(&[
            ("x", Attr::str("x")),
            ("y", Attr::str("y")),
            ("x_left", Attr::str("low")),
            ("x_right", Attr::str("high")),
            ("y_bottom", Attr::str("low")),
            ("y_top", Attr::str("high")),
        ]),
    );
    map.insert("quadrants".to_string(), Attr::Array(vec![Attr::str("q1")]));
    map.insert(
        "hierarchy".to_string(),
        Attr::Array(vec![vd(&[
            ("name", Attr::str("root")),
            ("value", Attr::float(1.0)),
            ("children", Attr::Array(vec![])),
        ])]),
    );
    Attr::Dict(map)
}

#[test]
fn graphviz_dot_content_is_encodable() {
    let mut b = B::new();
    let _doc = b.emit(
        Operation::new("diagram.document")
            .with_attr("kind", Attr::str("dot"))
            .with_attr("source_frontend", Attr::str("graphviz-rs"))
            .with_attr(
                "canvas",
                vd(&[
                    ("width", Attr::float(640.0)),
                    ("height", Attr::float(480.0)),
                    ("unit", Attr::str("pt")),
                    ("viewBox", Attr::str("0 0 640 480")),
                ]),
            )
            .with_region(vec![]),
        "diagram.document",
    );
    let page = b.emit(
        Operation::new("diagram.page")
            .with_attr("document_id", Attr::str("board"))
            .with_attr("id", Attr::str("page"))
            .with_attr(
                "canvas",
                vd(&[
                    ("width", Attr::float(640.0)),
                    ("height", Attr::float(480.0)),
                    ("unit", Attr::str("pt")),
                ]),
            ),
        "diagram.page",
    );
    let cluster = b.emit(
        Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str("page"))
            .with_attr("id", Attr::str("cluster_a"))
            .with_attr("label", Attr::str("<<TABLE>HTML table</TABLE>>"))
            .with_attr("cluster_kind", Attr::str("cluster"))
            .with_attr("geometry_hint", vd(&[("shape", Attr::str("box"))]))
            .with_attr(
                "body",
                vd(&[("compound", Attr::bool(true)), ("margin", Attr::float(8.0))]),
            ),
        "diagram.cluster",
    );
    let a = b.emit(
        Operation::new("diagram.node")
            .with_attr("page_id", Attr::str("page"))
            .with_attr("parent_id", Attr::str("cluster_a"))
            .with_attr("id", Attr::str("a"))
            .with_attr("label", Attr::str("<<B>bold</B>>"))
            .with_attr("shape", Attr::str("record"))
            .with_attr(
                "ports",
                vd(&[("n", Attr::str("n")), ("compass", Attr::str("ne"))]),
            )
            .with_attr(
                "body",
                vd(&[
                    (
                        "record_fields",
                        Attr::Array(vec![Attr::str("<f0>left"), Attr::str("<f1>right")]),
                    ),
                    ("tooltip", Attr::str("tip &amp; more")),
                    ("href", Attr::str("https://example.test/a")),
                    ("gradient", Attr::str("linear")),
                ]),
            )
            .with_attr(
                "metadata",
                vd(&[
                    ("tooltip", Attr::str("tip")),
                    ("URL", Attr::str("https://example.test/a")),
                ]),
            )
            .with_attr(
                "geometry",
                vd(&[(
                    "rects",
                    Attr::Array(vec![vd(&[
                        ("x", Attr::float(0.0)),
                        ("w", Attr::float(10.0)),
                    ])]),
                )]),
            ),
        "diagram.node",
    );
    let n = b.emit(
        Operation::new("diagram.node")
            .with_attr("page_id", Attr::str("page"))
            .with_attr("id", Attr::str("d"))
            .with_attr("shape", Attr::str("box"))
            .with_attr(
                "geometry",
                vd(&[("width", Attr::float(54.0)), ("height", Attr::float(36.0))]),
            ),
        "diagram.node",
    );
    let e = b.emit(
        Operation::new("diagram.edge")
            .with_operand(a, Type::new("diagram.node"))
            .with_operand(n, Type::new("diagram.node"))
            .with_attr("id", Attr::str("a->d"))
            .with_attr("source_port", Attr::str("port:n"))
            .with_attr("target_port", Attr::str("compass:sw"))
            .with_attr("label", Attr::str("edge-label"))
            .with_attr(
                "constraints",
                vd(&[
                    ("rank", Attr::str("same")),
                    ("constraint", Attr::str("false")),
                    ("weight", Attr::int(2)),
                    ("minlen", Attr::int(2)),
                    ("splines", Attr::str("curved")),
                    ("overlap", Attr::str("voronoi")),
                ]),
            )
            .with_attr(
                "metadata",
                vd(&[
                    ("headlabel", Attr::str("h")),
                    ("taillabel", Attr::str("t")),
                    ("xlabel", Attr::str("x")),
                ]),
            ),
        "diagram.edge",
    );
    let graph = b.emit(
        Operation::new("layout.graph")
            .with_operand(page, Type::new("diagram.page"))
            .with_attr("engine", Attr::str("dot"))
            .with_attr("engine_version", Attr::str("16.1.3"))
            .with_attr(
                "options",
                vd(&[
                    ("rankdir", Attr::str("TB")),
                    ("nodesep", Attr::float(18.0)),
                    ("ranksep", Attr::float(36.0)),
                    ("splines", Attr::str("curved")),
                    ("overlap", Attr::str("voronoi")),
                ]),
            )
            .with_attr(
                "graph_size",
                vd(&[
                    ("width", Attr::float(640.0)),
                    ("height", Attr::float(480.0)),
                ]),
            )
            .with_region(vec![]),
        "layout.graph",
    );
    let la = b.emit(
        Operation::new("layout.node")
            .with_operand(a, Type::new("diagram.node"))
            .with_attr("id", Attr::str("a"))
            .with_attr("x", Attr::float(10.0))
            .with_attr("y", Attr::float(20.0))
            .with_attr("width", Attr::float(54.0))
            .with_attr("height", Attr::float(36.0))
            .with_attr(
                "bbox",
                vd(&[
                    ("x", Attr::float(0.0)),
                    ("y", Attr::float(0.0)),
                    ("w", Attr::float(54.0)),
                    ("h", Attr::float(36.0)),
                ]),
            )
            .with_attr(
                "geometry",
                vd(&[
                    ("shape", Attr::str("record")),
                    ("record_rects", Attr::Array(vec![])),
                ]),
            ),
        "layout.node",
    );
    let ld = b.emit(
        Operation::new("layout.node")
            .with_operand(n, Type::new("diagram.node"))
            .with_attr("id", Attr::str("d"))
            .with_attr("x", Attr::float(100.0))
            .with_attr("y", Attr::float(20.0))
            .with_attr("width", Attr::float(54.0))
            .with_attr("height", Attr::float(36.0)),
        "layout.node",
    );
    let _le = b.emit(
        Operation::new("layout.edge")
            .with_operand(e, Type::new("diagram.edge"))
            .with_operand(la, Type::new("layout.node"))
            .with_operand(ld, Type::new("layout.node"))
            .with_attr("id", Attr::str("a->d"))
            .with_attr(
                "spline",
                vd(&[
                    ("kind", Attr::str("curved")),
                    (
                        "beziers",
                        Attr::Array(vec![vd(&[(
                            "points",
                            Attr::Array(vec![vd(&[
                                ("x", Attr::float(37.0)),
                                ("y", Attr::float(20.0)),
                            ])]),
                        )])]),
                    ),
                ]),
            )
            .with_attr("routing_kind", Attr::str("ortho"))
            .with_attr(
                "label_pos",
                vd(&[("x", Attr::float(55.0)), ("y", Attr::float(10.0))]),
            )
            .with_attr(
                "head_label_pos",
                vd(&[("x", Attr::float(80.0)), ("y", Attr::float(20.0))]),
            )
            .with_attr(
                "tail_label_pos",
                vd(&[("x", Attr::float(30.0)), ("y", Attr::float(20.0))]),
            )
            .with_attr(
                "xlabel_pos",
                vd(&[("x", Attr::float(55.0)), ("y", Attr::float(40.0))]),
            ),
        "layout.edge",
    );
    let _lc = b.emit(
        Operation::new("layout.cluster")
            .with_operand(cluster, Type::new("diagram.cluster"))
            .with_attr("id", Attr::str("cluster_a"))
            .with_attr("path", Attr::str("0"))
            .with_attr(
                "bbox",
                vd(&[
                    ("x", Attr::float(0.0)),
                    ("y", Attr::float(0.0)),
                    ("w", Attr::float(140.0)),
                    ("h", Attr::float(60.0)),
                ]),
            )
            .with_attr(
                "label_pos",
                vd(&[("x", Attr::float(70.0)), ("y", Attr::float(55.0))]),
            ),
        "layout.cluster",
    );
    let _lp = b.emit(
        Operation::new("layout.page")
            .with_operand(page, Type::new("diagram.page"))
            .with_attr("id", Attr::str("page-0"))
            .with_attr(
                "canvas",
                vd(&[
                    ("width", Attr::float(640.0)),
                    ("height", Attr::float(480.0)),
                    ("unit", Attr::str("pt")),
                ]),
            )
            .with_attr("viewport", Attr::str("300x200"))
            .with_attr("zoom", Attr::float(1.5))
            .with_attr("rotation", Attr::float(0.0)),
        "layout.page",
    );
    let _ = graph;
    check("graphviz-dot", b.module());
}

#[test]
fn mermaid_all_23_kinds_are_encodable() {
    let kinds = [
        "Flowchart",
        "Class",
        "State",
        "Sequence",
        "Er",
        "Pie",
        "Mindmap",
        "Journey",
        "Timeline",
        "Gantt",
        "Requirement",
        "GitGraph",
        "C4",
        "Sankey",
        "Quadrant",
        "ZenUML",
        "Block",
        "Packet",
        "Kanban",
        "Architecture",
        "Radar",
        "Treemap",
        "XYChart",
    ];
    assert_eq!(kinds.len(), 23);
    for kind in kinds {
        let m = match kind {
            "Sequence" | "ZenUML" => {
                let mut b = B::new();
                let p = node(
                    &mut b,
                    "lifeline",
                    (
                        "sequence",
                        vd(&[
                            ("participant", Attr::str("Alice")),
                            ("activation", Attr::str("0..1")),
                            ("destroy", Attr::bool(false)),
                        ]),
                    ),
                );
                let q = b.emit(
                    Operation::new("diagram.node")
                        .with_attr("id", Attr::str("lifeline:2"))
                        .with_attr("element_kind", Attr::str("lifeline"))
                        .with_attr(
                            "sequence",
                            vd(&[("kind", Attr::str("participant"))]),
                        ),
                    "diagram.node",
                );
                let _frag = b.emit(
                    Operation::new("diagram.cluster")
                        .with_attr("id", Attr::str("alt"))
                        .with_attr("cluster_kind", Attr::str("combined_fragment"))
                        .with_attr(
                            "fragment",
                            vd(&[
                                ("kind", Attr::str("alt")),
                                (
                                    "guards",
                                    Attr::Array(vec![Attr::str("c"), Attr::str("else")]),
                                ),
                                ("operands", Attr::int(2)),
                            ]),
                        ),
                    "diagram.cluster",
                );
                let _note = b.emit(
                    Operation::new("diagram.node")
                        .with_attr("id", Attr::str("note"))
                        .with_attr("element_kind", Attr::str("note")),
                    "diagram.node",
                );
                b.emit(
                    Operation::new("diagram.edge")
                        .with_operand(p, Type::new("diagram.node"))
                        .with_operand(q, Type::new("diagram.node"))
                        .with_attr("id", Attr::str("m1"))
                        .with_attr("edge_kind", Attr::str("message"))
                        .with_attr("label", Attr::str("request"))
                        .with_attr(
                            "sequence",
                            vd(&[
                                ("kind", Attr::str("sync")),
                                ("arrow", Attr::str("->>")),
                                ("activation", Attr::bool(true)),
                                ("number", Attr::int(1)),
                                ("reply", Attr::bool(false)),
                            ]),
                        ),
                    "diagram.edge",
                );
                b.module()
            }
            "Pie" | "XYChart" | "Quadrant" | "Sankey" | "Radar" | "Treemap" | "Journey"
            | "Gantt" | "Timeline" => {
                let mut b = B::new();
                b.emit(
                    Operation::new("diagram.chart")
                        .with_attr("id", Attr::str(kind))
                        .with_attr("chart_kind", Attr::str(chart_kind_for(kind)))
                        .with_attr("title", Attr::str(kind))
                        .with_attr("chart", chart_attr(kind))
                        .with_attr(
                            "metadata",
                            vd(&[
                                ("native_data_ref", Attr::str("data")),
                                ("fidelity", Attr::str("NativeStable")),
                            ]),
                        ),
                    "diagram.chart",
                );
                b.module()
            }
            "Packet" => {
                let mut b = B::new();
                b.emit(
                    Operation::new("diagram.table")
                        .with_attr("id", Attr::str("packet"))
                        .with_attr("table_kind", Attr::str("packet"))
                        .with_attr(
                            "table",
                            vd(&[
                                (
                                    "columns",
                                    Attr::Array(vec![vd(&[
                                        ("name", Attr::str("bits")),
                                        ("width", Attr::int(8)),
                                    ])]),
                                ),
                                ("rows", Attr::Array(vec![Attr::str("field")])),
                            ]),
                        ),
                    "diagram.table",
                );
                b.module()
            }
            "Kanban" => {
                let mut b = B::new();
                b.emit(
                    Operation::new("diagram.board")
                        .with_attr("id", Attr::str("kanban"))
                        .with_attr(
                            "board",
                            vd(&[(
                                "columns",
                                Attr::Array(vec![Attr::str("todo"), Attr::str("done")]),
                            )]),
                        ),
                    "diagram.board",
                );
                b.module()
            }
            "Class" => graph_case(
                kind,
                (
                    "member",
                    vd(&[
                        ("fields", Attr::Array(vec![Attr::str("x:int")])),
                        ("methods", Attr::Array(vec![Attr::str("m():void")])),
                    ]),
                ),
            ),
            "State" => graph_case(
                kind,
                (
                    "state",
                    vd(&[
                        ("kind", Attr::str("composite")),
                        ("entry", Attr::str("/entry")),
                        ("do", Attr::str("/do")),
                        ("exit", Attr::str("/exit")),
                        ("history", Attr::bool(true)),
                    ]),
                ),
            ),
            "Er" => graph_case(
                kind,
                (
                    "entity",
                    vd(&[
                        ("fields", Attr::Array(vec![Attr::str("id:PK")])),
                        ("keys", Attr::Array(vec![Attr::str("id")])),
                    ]),
                ),
            ),
            "Requirement" | "GitGraph" | "C4" | "Architecture" | "Mindmap" | "Block" => {
                graph_case(
                    kind,
                    (
                        "body",
                        vd(&[
                            ("kind", Attr::str(kind)),
                            ("raw_body", Attr::str("semantic payload")),
                        ]),
                    ),
                )
            }
            _ => graph_case(
                kind,
                (
                    "body",
                    vd(&[
                        ("kind", Attr::str(kind)),
                        ("raw_body", Attr::str("semantic payload")),
                    ]),
                ),
            ),
        };
        check(&format!("mermaid:{kind}"), m);
    }
}

#[test]
fn plantuml_all_supported_kinds_are_encodable() {
    let kinds = [
        "Class",
        "Sequence",
        "Activity v3",
        "State",
        "Component/Deployment",
        "UseCase",
        "Object",
        "Timing",
        "ERD (Chen)",
        "Gantt",
        "JSON",
        "YAML",
        "Mindmap",
        "WBS",
        "NWDiag",
        "Salt/Wireframe",
        "DOT",
        "EBNF",
        "Regex",
        "BPM",
        "Board",
        "Chronology",
        "Chart",
        "Pie",
        "HCL",
        "Flow",
        "Wire",
        "Archimate",
        "Packet",
        "Creole",
        "Def",
        "Math",
        "LaTeX",
        "Git",
        "Files",
        "DITAA",
        "JCCKit",
        "Project",
    ];
    for kind in kinds {
        let m = match kind {
            "Sequence" | "Timing" => {
                let mut b = B::new();
                let p = node(
                    &mut b,
                    "participant",
                    (
                        "sequence",
                        vd(&[
                            ("kind", Attr::str("participant")),
                            ("participant", Attr::str("lifeline")),
                        ]),
                    ),
                );
                b.emit(
                    Operation::new("diagram.edge")
                        .with_operand(p, Type::new("diagram.node"))
                        .with_operand(p, Type::new("diagram.node"))
                        .with_attr("id", Attr::str("m"))
                        .with_attr("edge_kind", Attr::str("message"))
                        .with_attr(
                            "sequence",
                            vd(&[("kind", Attr::str("async")), ("arrow", Attr::str("->"))]),
                        ),
                    "diagram.edge",
                );
                b.module()
            }
            "Gantt" | "Chronology" | "Chart" | "Pie" => {
                let mut b = B::new();
                b.emit(
                    Operation::new("diagram.chart")
                        .with_attr("id", Attr::str(kind))
                        .with_attr("chart_kind", Attr::str(chart_kind_for(kind)))
                        .with_attr("chart", chart_attr(kind)),
                    "diagram.chart",
                );
                b.module()
            }
            "JSON" | "YAML" | "EBNF" | "Regex" | "HCL" | "Creole" | "Def" | "DITAA" | "JCCKit"
            | "Project" => {
                let mut b = B::new();
                b.emit(
                    Operation::new("diagram.text")
                        .with_attr("id", Attr::str(kind))
                        .with_attr("text_kind", Attr::str(kind))
                        .with_attr("content", Attr::str("source content")),
                    "diagram.text",
                );
                b.module()
            }
            "Salt/Wireframe" | "Wire" => {
                let mut b = B::new();
                b.emit(
                    Operation::new("diagram.ui")
                        .with_attr("id", Attr::str(kind))
                        .with_attr(
                            "ui",
                            vd(&[
                                ("kind", Attr::str(kind)),
                                ("tree", Attr::Array(vec![Attr::str("field:input")])),
                            ]),
                        ),
                    "diagram.ui",
                );
                b.module()
            }
            "Board" => {
                let mut b = B::new();
                b.emit(
                    Operation::new("diagram.board")
                        .with_attr("id", Attr::str("board"))
                        .with_attr(
                            "board",
                            vd(&[("columns", Attr::Array(vec![Attr::str("todo")]))]),
                        ),
                    "diagram.board",
                );
                b.module()
            }
            "Packet" => {
                let mut b = B::new();
                b.emit(
                    Operation::new("diagram.table")
                        .with_attr("id", Attr::str("packet"))
                        .with_attr("table_kind", Attr::str("packet"))
                        .with_attr(
                            "table",
                            vd(&[
                                ("columns", Attr::Array(vec![Attr::str("bits")])),
                                ("rows", Attr::Array(vec![Attr::str("field")])),
                            ]),
                        ),
                    "diagram.table",
                );
                b.module()
            }
            "Math" | "LaTeX" => {
                let mut b = B::new();
                b.emit(
                    Operation::new("diagram.formula")
                        .with_attr("id", Attr::str(kind))
                        .with_attr(
                            "formula",
                            vd(&[
                                ("source", Attr::str("x^2")),
                                ("engine", Attr::str(kind)),
                                ("display", Attr::bool(true)),
                            ]),
                        ),
                    "diagram.formula",
                );
                b.module()
            }
            "Class" | "Activity v3" | "BPM" => graph_case(
                kind,
                (
                    "activity",
                    vd(&[
                        ("action", Attr::str("act")),
                        ("guard", Attr::str("ok")),
                        ("event", Attr::str("e")),
                        ("gateway", Attr::str("xor")),
                        ("partition", Attr::str("p")),
                    ]),
                ),
            ),
            "State" => graph_case(
                kind,
                (
                    "state",
                    vd(&[
                        ("kind", Attr::str("state")),
                        ("entry", Attr::str("/e")),
                        ("exit", Attr::str("/x")),
                    ]),
                ),
            ),
            "Component/Deployment"
            | "Object"
            | "UseCase"
            | "ERD (Chen)"
            | "Mindmap"
            | "WBS"
            | "NWDiag"
            | "DOT"
            | "Flow"
            | "Archimate"
            | "Git"
            | "Files" => graph_case(
                kind,
                (
                    "body",
                    vd(&[
                        ("kind", Attr::str(kind)),
                        ("raw_body", Attr::str("content")),
                    ]),
                ),
            ),
            _ => graph_case(
                kind,
                (
                    "body",
                    vd(&[
                        ("kind", Attr::str(kind)),
                        ("raw_body", Attr::str("semantic payload")),
                    ]),
                ),
            ),
        };
        check(&format!("plantuml:{kind}"), m);
    }
}

#[test]
fn d2_content_is_encodable() {
    let mut b = B::new();
    let _doc = b.emit(
        Operation::new("diagram.document")
            .with_attr("kind", Attr::str("d2"))
            .with_attr("source_frontend", Attr::str("d2-rs"))
            .with_attr(
                "canvas",
                vd(&[
                    ("unit", Attr::str("px")),
                    ("width", Attr::float(1280.0)),
                    ("height", Attr::float(720.0)),
                ]),
            )
            .with_region(vec![]),
        "diagram.document",
    );
    let _board = b.emit(
        Operation::new("diagram.page")
            .with_attr("document_id", Attr::str("doc"))
            .with_attr("id", Attr::str("board"))
            .with_attr("theme_ref", Attr::str("dark")),
        "diagram.page",
    );
    let _cont = b.emit(
        Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str("board"))
            .with_attr("id", Attr::str("container"))
            .with_attr("cluster_kind", Attr::str("container"))
            .with_attr(
                "body",
                vd(&[
                    ("direction", Attr::str("right")),
                    ("label", Attr::str("container")),
                    ("icon", Attr::str("icon.svg")),
                ]),
            ),
        "diagram.cluster",
    );
    let n = b.emit(
        Operation::new("diagram.node")
            .with_attr("page_id", Attr::str("board"))
            .with_attr("parent_id", Attr::str("container"))
            .with_attr("id", Attr::str("node"))
            .with_attr("shape", Attr::str("cylinder"))
            .with_attr("label", Attr::str("markdown/code label"))
            .with_attr(
                "style",
                vd(&[
                    ("fill", Attr::str("#fff")),
                    ("stroke", Attr::str("#000")),
                    ("font", Attr::str("mono")),
                    ("opacity", Attr::float(0.9)),
                ]),
            ),
        "diagram.node",
    );
    let img = b.emit(
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("image"))
            .with_attr("element_kind", Attr::str("task")),
        "diagram.node",
    );
    b.emit(
        Operation::new("diagram.edge")
            .with_operand(n, Type::new("diagram.node"))
            .with_operand(img, Type::new("diagram.node"))
            .with_attr("id", Attr::str("conn"))
            .with_attr("edge_kind", Attr::str("connection"))
            .with_attr("relation_kind", Attr::str("association"))
            .with_attr(
                "body",
                vd(&[
                    ("arrowhead", Attr::str("triangle")),
                    ("multiplicity", Attr::str("1..1")),
                    ("label", Attr::str("uses")),
                    ("ports", Attr::str("source: top")),
                ]),
            ),
        "diagram.edge",
    );
    check("d2", b.module());
}

#[test]
fn dialect_feature_ops_are_encodable() {
    let mut b = B::new();
    let node = b.emit(
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("n"))
            .with_attr("element_kind", Attr::str("task")),
        "diagram.node",
    );
    b.emit(
        Operation::new("d2.metadata").with_attr(
            "metadata",
            vd(&[
                ("direction", Attr::str("right")),
                ("vars", vd(&[("accent", Attr::str("#fff"))])),
                ("classes", vd(&[])),
                ("root_props", vd(&[("grid-rows", Attr::str("2"))])),
            ]),
        ),
        "d2.metadata",
    );
    b.emit(
        Operation::new("d2.image")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "image",
                vd(&[
                    ("key", Attr::str("n")),
                    ("href", Attr::str("img.png")),
                    ("width", Attr::float(64.0)),
                    ("height", Attr::float(64.0)),
                ]),
            ),
        "d2.image",
    );
    b.emit(
        Operation::new("d2.sql_table")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "table",
                vd(&[
                    ("name", Attr::str("Users")),
                    ("key", Attr::str("users")),
                    ("columns", Attr::Array(vec![])),
                ]),
            ),
        "d2.sql_table",
    );
    b.emit(
        Operation::new("d2.class")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "class",
                vd(&[
                    ("name", Attr::str("C")),
                    ("key", Attr::str("c")),
                    ("members", Attr::Array(vec![])),
                ]),
            ),
        "d2.class",
    );
    b.emit(
        Operation::new("d2.sequence")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "sequence",
                vd(&[
                    ("shape", Attr::str("sequence_diagram")),
                    ("key", Attr::str("seq")),
                ]),
            ),
        "d2.sequence",
    );
    b.emit(
        Operation::new("mermaid.source").with_attr(
            "source",
            vd(&[
                ("kind", Attr::str("flowchart")),
                ("raw_body", Attr::str("flowchart TD")),
                ("direction", Attr::str("TD")),
                (
                    "attributes",
                    Attr::Array(vec![Attr::str("1: autonumber")]),
                ),
                ("metadata", vd(&[("autonumber", Attr::bool(true))])),
            ]),
        ),
        "mermaid.source",
    );
    b.emit(
        Operation::new("mermaid.gitgraph")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "gitgraph",
                vd(&[
                    ("id", Attr::str("c1")),
                    ("type", Attr::str("normal")),
                    ("branch", Attr::str("main")),
                    ("kind", Attr::str("commit")),
                    ("order", Attr::int(0)),
                    ("parents", Attr::Array(vec![])),
                    ("tags", Attr::Array(vec![Attr::str("v1")])),
                ]),
            ),
        "mermaid.gitgraph",
    );
    b.emit(
        Operation::new("mermaid.packet")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "packet",
                vd(&[
                    ("kind", Attr::str("packet-beta")),
                    ("title", Attr::str("TCP")),
                    ("bits", Attr::int(16)),
                    ("fields", Attr::Array(vec![])),
                ]),
            ),
        "mermaid.packet",
    );
    b.emit(
        Operation::new("mermaid.note")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "note",
                vd(&[
                    ("text", Attr::str("note")),
                    ("position", Attr::str("over")),
                ]),
            ),
        "mermaid.note",
    );
    b.emit(
        Operation::new("mermaid.requirement")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "requirement",
                vd(&[
                    ("kind", Attr::str("requirement")),
                    ("id", Attr::str("1")),
                    ("text", Attr::str("must")),
                    ("risk", Attr::str("high")),
                    ("verify_method", Attr::str("test")),
                    ("verifyMethod", Attr::str("test")),
                    ("fields", Attr::Array(vec![])),
                ]),
            ),
        "mermaid.requirement",
    );
    b.emit(
        Operation::new("mermaid.architecture")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "architecture",
                vd(&[
                    ("c4_type", Attr::str("Person")),
                    ("args", Attr::Array(vec![Attr::str("Customer")])),
                ]),
            ),
        "mermaid.architecture",
    );
    b.emit(
        Operation::new("plantuml.note")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "note",
                vd(&[
                    ("kind", Attr::str("sequence_note")),
                    ("text", Attr::str("note")),
                    ("position", Attr::str("right")),
                ]),
            ),
        "plantuml.note",
    );
    b.emit(
        Operation::new("plantuml.architecture")
            .with_operand(node, Type::new("diagram.node"))
            .with_attr(
                "architecture",
                vd(&[
                    ("kind", Attr::str("archimate")),
                    ("layer", Attr::str("tech")),
                ]),
            ),
        "plantuml.architecture",
    );
    b.emit(
        Operation::new("plantuml.metadata").with_attr(
            "metadata",
            vd(&[
                ("diagram_kind", Attr::str("class")),
                ("direction", Attr::str("left")),
                ("title", Attr::str("T")),
            ]),
        ),
        "plantuml.metadata",
    );
    b.emit(
        Operation::new("plantuml.extension").with_attr(
            "extension",
            vd(&[
                ("kind", Attr::str("ditaa")),
                ("source", Attr::str("+---+")),
                ("diagram_kind", Attr::str("ditaa")),
            ]),
        ),
        "plantuml.extension",
    );
    b.emit(
        Operation::new("textusm.source").with_attr(
            "source",
            vd(&[
                ("kind", Attr::str("userstorymap")),
                ("raw", Attr::str("#userstorymap")),
                ("body", Attr::str("")),
                ("lines", Attr::int(1)),
                ("header_line", Attr::int(1)),
                ("comments", Attr::Array(vec![])),
                ("properties", vd(&[("title", Attr::str("Map"))])),
            ]),
        ),
        "textusm.source",
    );
    check("dialect-feature-ops", b.module());
}

#[test]
fn sysml2_kerml_modeling_content_is_encodable() {
    for op_name in [
        "sysml.package",
        "sysml.definition",
        "sysml.usage",
        "sysml.feature",
        "sysml.port",
        "sysml.connection",
        "sysml.requirement",
        "sysml.constraint",
        "sysml.calculation",
        "sysml.state",
        "sysml.transition",
        "sysml.view",
    ] {
        assert!(schema_gen::lookup(op_name).is_some(), "missing {op_name}");
    }
    let mut b = B::new();
    let pkg = b.emit(
        Operation::new("sysml.package")
            .with_attr("id", Attr::str("pkg"))
            .with_attr("name", Attr::str("AmplifierModel"))
            .with_attr("qualified_name", Attr::str("tutorial::sysml::amplifier"))
            .with_attr("visibility", Attr::str("public"))
            .with_attr("imports", Attr::str("ScalarValues::*; ISQ::*"))
            .with_region(vec![]),
        "sysml.package",
    );
    let def = b.emit(
        Operation::new("sysml.definition")
            .with_operand(pkg, Type::new("sysml.package"))
            .with_attr("id", Attr::str("OpAmp"))
            .with_attr("name", Attr::str("OpAmp"))
            .with_attr("kind", Attr::str("part_def"))
            .with_attr("is_abstract", Attr::bool(false))
            .with_attr("specializes", Attr::str("Base::Anything"))
            .with_attr(
                "multiplicity",
                vd(&[("lower", Attr::int(0)), ("upper", Attr::int(1))]),
            )
            .with_attr(
                "body",
                vd(&[
                    ("features", Attr::Array(vec![Attr::str("slewRate")])),
                    ("ports", Attr::Array(vec![Attr::str("p_in")])),
                ]),
            )
            .with_attr("doc", Attr::str("op amp"))
            .with_region(vec![]),
        "sysml.definition",
    );
    let _usage = b.emit(
        Operation::new("sysml.usage")
            .with_operand(def, Type::new("sysml.definition"))
            .with_attr("id", Attr::str("myOpAmp"))
            .with_attr("name", Attr::str("myOpAmp"))
            .with_attr("kind", Attr::str("part_usage"))
            .with_attr("type_ref", Attr::str("OpAmp"))
            .with_attr(
                "multiplicity",
                vd(&[("lower", Attr::int(1)), ("upper", Attr::int(1))]),
            )
            .with_attr("redefines", Attr::str("slewRate"))
            .with_attr(
                "range",
                vd(&[
                    ("expr", Attr::str("oneOf(15.0..20.0 [dB])")),
                    ("unit", Attr::str("dB")),
                ]),
            )
            .with_attr("unit", vd(&[("unit", Attr::str("V/ms"))]))
            .with_attr(
                "expression",
                vd(&[("source", Attr::str("productOverParts(gain)"))]),
            ),
        "sysml.usage",
    );
    let feature = b.emit(
        Operation::new("sysml.feature")
            .with_attr("owner_id", Attr::str("myOpAmp"))
            .with_attr("id", Attr::str("f_gain"))
            .with_attr("name", Attr::str("gain"))
            .with_attr("kind", Attr::str("attribute"))
            .with_attr("type_ref", Attr::str("DimensionOneValue"))
            .with_attr("direction", Attr::str("in"))
            .with_attr("visibility", Attr::str("private")),
        "sysml.feature",
    );
    let port_in = b.emit(
        Operation::new("sysml.port")
            .with_attr("owner_id", Attr::str("myOpAmp"))
            .with_attr("id", Attr::str("p_in"))
            .with_attr("name", Attr::str("input"))
            .with_attr("direction", Attr::str("in"))
            .with_attr("type_ref", Attr::str("SignalPort"))
            .with_attr("is_conjugated", Attr::bool(true)),
        "sysml.port",
    );
    let port_out = b.emit(
        Operation::new("sysml.port")
            .with_attr("owner_id", Attr::str("myOpAmp"))
            .with_attr("id", Attr::str("p_out"))
            .with_attr("name", Attr::str("output"))
            .with_attr("direction", Attr::str("out"))
            .with_attr("type_ref", Attr::str("SignalPort")),
        "sysml.port",
    );
    let conn = b.emit(
        Operation::new("sysml.connection")
            .with_operand(port_in, Type::new("sysml.port"))
            .with_operand(port_out, Type::new("sysml.port"))
            .with_attr("id", Attr::str("c1"))
            .with_attr("kind", Attr::str("connection"))
            .with_attr("source_port", Attr::str("input"))
            .with_attr("target_port", Attr::str("output"))
            .with_attr("interface_def", Attr::str("SignalInterface"))
            .with_attr(
                "connection",
                vd(&[
                    ("kind", Attr::str("interface_connection")),
                    ("flow", Attr::str("V/ms")),
                ]),
            ),
        "sysml.connection",
    );
    let req = b.emit(
        Operation::new("sysml.requirement")
            .with_attr("id", Attr::str("req"))
            .with_attr("name", Attr::str("SlewRateRequirement"))
            .with_attr("req_id", Attr::str("R1"))
            .with_attr("text", Attr::str("slewRate >= minSlewRate"))
            .with_attr("risk", Attr::str("high"))
            .with_attr("verify_method", Attr::str("test"))
            .with_attr("rationale", Attr::str("design safety"))
            .with_attr("constraint", Attr::str("dut::slewRate > minSlewRate"))
            .with_attr(
                "relationships",
                vd(&[
                    ("verify", Attr::str("verificationOfVolume")),
                    ("satisfy", Attr::str("myOpAmp")),
                ]),
            ),
        "sysml.requirement",
    );
    let cons = b.emit(
        Operation::new("sysml.constraint")
            .with_attr("id", Attr::str("c_slew"))
            .with_attr("name", Attr::str("minSlewRateConstraint"))
            .with_attr(
                "expression",
                vd(&[
                    ("source", Attr::str("dut::slewRate > minSlewRate")),
                    ("kind", Attr::str("set_constraint")),
                ]),
            )
            .with_attr("unit", vd(&[("unit", Attr::str("V/ms"))]))
            .with_attr(
                "range",
                vd(&[("lower", Attr::str("0.0")), ("upper", Attr::str("100.0"))]),
            ),
        "sysml.constraint",
    );
    let calc = b.emit(
        Operation::new("sysml.calculation")
            .with_attr("id", Attr::str("calc_gain"))
            .with_attr("name", Attr::str("totalGain"))
            .with_attr(
                "expression",
                vd(&[
                    ("source", Attr::str("productOverParts(gain)")),
                    ("unit", Attr::str("dB")),
                ]),
            )
            .with_attr("inputs", Attr::str("lna.gain,stage2.gain,driver.gain"))
            .with_attr("result", Attr::str("gain")),
        "sysml.calculation",
    );
    let state = b.emit(
        Operation::new("sysml.state")
            .with_attr("id", Attr::str("status"))
            .with_attr("name", Attr::str("status"))
            .with_attr("kind", Attr::str("composite"))
            .with_attr("entry", Attr::str("entryAction"))
            .with_attr("do_action", Attr::str("doAction"))
            .with_attr("exit", Attr::str("exitAction"))
            .with_attr(
                "state_machine",
                vd(&[
                    ("initial", Attr::str("state1")),
                    ("final", Attr::str("state2")),
                ]),
            )
            .with_region(vec![]),
        "sysml.state",
    );
    let st1 = b.emit(
        Operation::new("sysml.state")
            .with_attr("owner_id", Attr::str("OpAmp"))
            .with_attr("id", Attr::str("state1"))
            .with_attr("name", Attr::str("state1"))
            .with_attr("kind", Attr::str("state"))
            .with_region(vec![]),
        "sysml.state",
    );
    let st2 = b.emit(
        Operation::new("sysml.state")
            .with_attr("owner_id", Attr::str("OpAmp"))
            .with_attr("id", Attr::str("state2"))
            .with_attr("name", Attr::str("state2"))
            .with_attr("kind", Attr::str("state"))
            .with_region(vec![]),
        "sysml.state",
    );
    let trans = b.emit(
        Operation::new("sysml.transition")
            .with_operand(st1, Type::new("sysml.state"))
            .with_operand(st2, Type::new("sysml.state"))
            .with_attr("id", Attr::str("tr1"))
            .with_attr("trigger", Attr::str("accept e1"))
            .with_attr("guard", Attr::str("e1 == true"))
            .with_attr("effect", Attr::str("/update"))
            .with_attr("state_machine", vd(&[("owner", Attr::str("status"))])),
        "sysml.transition",
    );
    for kind in [
        "BDD",
        "IBD",
        "state",
        "activity",
        "requirement",
        "parametric",
        "sequence",
        "use_case",
        "timing",
    ] {
        b.emit(
            Operation::new("sysml.view")
                .with_operand(pkg, Type::new("sysml.package"))
                .with_attr("id", Attr::str(format!("view-{kind}")))
                .with_attr("name", Attr::str(kind))
                .with_attr("view_kind", Attr::str(kind))
                .with_attr("frame", Attr::str("frame"))
                .with_attr("exposes", Attr::str("all model elements"))
                .with_attr("projection", Attr::str("semantic graph + layout rules"))
                .with_attr(
                    "view",
                    vd(&[
                        ("kind", Attr::str(kind)),
                        (
                            "filters",
                            Attr::Array(vec![Attr::str("parts"), Attr::str("ports")]),
                        ),
                    ]),
                )
                .with_attr("metadata", vd(&[("diagram_type", Attr::str(kind))])),
            "sysml.view",
        );
    }
    let _ = (feature, conn, req, cons, calc, state, trans);
    check("sysml2", b.module());
}

#[test]
fn opm_designer_content_is_encodable() {
    for op_name in ["opm.thing", "opm.state", "opm.link", "opm.opd", "opm.opl"] {
        assert!(schema_gen::lookup(op_name).is_some(), "missing {op_name}");
    }
    let mut b = B::new();
    let obj = b.emit(
        Operation::new("opm.thing")
            .with_attr("id", Attr::str("car"))
            .with_attr("name", Attr::str("Car"))
            .with_attr("kind", Attr::str("object"))
            .with_attr("essence", Attr::str("physical"))
            .with_attr("affiliation", Attr::str("systemic"))
            .with_attr("perseverance", Attr::str("persistent"))
            .with_attr("value_type", Attr::str("number"))
            .with_attr("states_open", Attr::bool(true))
            .with_attr(
                "duration",
                vd(&[
                    ("min", Attr::float(0.0)),
                    ("nominal", Attr::float(1.0)),
                    ("max", Attr::float(2.0)),
                    ("unit", Attr::str("s")),
                ]),
            )
            .with_attr(
                "body",
                vd(&[
                    ("attributes", Attr::Array(vec![Attr::str("speed")])),
                    ("in_zoom", Attr::str("engine")),
                ]),
            ),
        "opm.thing",
    );
    let proc = b.emit(
        Operation::new("opm.thing")
            .with_attr("id", Attr::str("drive"))
            .with_attr("name", Attr::str("Drive"))
            .with_attr("kind", Attr::str("process"))
            .with_attr("essence", Attr::str("physical"))
            .with_attr("body", vd(&[("in_zoom", Attr::str("ignite"))])),
        "opm.thing",
    );
    let st = b.emit(
        Operation::new("opm.state")
            .with_attr("owner_id", Attr::str("car"))
            .with_attr("id", Attr::str("moving"))
            .with_attr("name", Attr::str("moving"))
            .with_attr("ordinal", Attr::int(0))
            .with_attr("markers", Attr::Array(vec![Attr::str("initial")]))
            .with_attr(
                "duration",
                vd(&[("nominal", Attr::float(1.0)), ("unit", Attr::str("s"))]),
            ),
        "opm.state",
    );
    let link = b.emit(
        Operation::new("opm.link")
            .with_operand(obj, Type::new("opm.thing"))
            .with_operand(proc, Type::new("opm.thing"))
            .with_attr("id", Attr::str("l1"))
            .with_attr("kind", Attr::str("agent"))
            .with_attr("source_state", Attr::str("stopped"))
            .with_attr("target_state", Attr::str("moving"))
            .with_attr("cardinality", Attr::str("1..1"))
            .with_attr("label", Attr::str("drives"))
            .with_attr("blabel", Attr::str("b"))
            .with_attr("prob", Attr::str("0.9"))
            .with_attr("where", Attr::str("speed > 0"))
            .with_attr("path", Attr::str("path-tag"))
            .with_attr("cond", Attr::bool(true))
            .with_attr("evt", Attr::bool(false))
            .with_attr("not", Attr::bool(false))
            .with_attr("bi", Attr::bool(true))
            .with_attr("logic", Attr::str("and"))
            .with_attr(
                "duration",
                vd(&[
                    ("min", Attr::float(1.0)),
                    ("max", Attr::float(3.0)),
                    ("unit", Attr::str("s")),
                ]),
            )
            .with_attr("modifiers", vd(&[("probability", Attr::str("0.9"))])),
        "opm.link",
    );
    let opd = b.emit(
        Operation::new("opm.opd")
            .with_attr("id", Attr::str("SD"))
            .with_attr("name", Attr::str("System Diagram"))
            .with_attr("root_view", Attr::str("car"))
            .with_attr("visible", Attr::str("all"))
            .with_attr(
                "zoom",
                vd(&[
                    ("in_zoom", Attr::str("engine")),
                    ("unfold", Attr::str("true")),
                ]),
            ),
        "opm.opd",
    );
    let opl = b.emit(
        Operation::new("opm.opl")
            .with_attr("id", Attr::str("s1"))
            .with_attr("sentence", Attr::str("Car handles Drive."))
            .with_attr("source", Attr::str("opd:SD")),
        "opm.opl",
    );
    let _ = (st, link, opd, opl);
    check("opm", b.module());
}

#[test]
fn ppt_master_drawingml_content_is_encodable() {
    let mut b = B::new();
    let deck = b.emit(
        Operation::new("plan.deck")
            .with_attr("title", Attr::str("Deck"))
            .with_attr("canvas", Attr::str("PPT 16:9"))
            .with_attr("primary_language", Attr::str("en-US"))
            .with_attr("page_count", Attr::int(1))
            .with_attr("reading_mode", Attr::str("balanced"))
            .with_attr("theme", vd(&[("colors", Attr::str("8 roles"))]))
            .with_attr(
                "typography",
                vd(&[
                    ("title", Attr::str("Inter 42")),
                    ("body", Attr::str("Inter 24")),
                ]),
            )
            .with_region(vec![]),
        "plan.deck",
    );
    let plan_theme = b.emit(
        Operation::new("plan.theme")
            .with_attr("mode", Attr::str("preset"))
            .with_attr("visual_style", Attr::str("custom"))
            .with_attr(
                "theme",
                vd(&[("roles", Attr::str("primary,accent,background"))]),
            )
            .with_attr("typography", vd(&[("roles", Attr::str("title/body"))]))
            .with_attr("spacing_anchors", Attr::str("margin=72,gap=24")),
        "plan.theme",
    );
    let binding = b.emit(
        Operation::new("plan.binding")
            .with_attr("name", Attr::str("core_message"))
            .with_attr(
                "binding",
                vd(&[
                    ("kind", Attr::str("Literal")),
                    ("required", Attr::bool(true)),
                    ("target", Attr::str("slide-title")),
                ]),
            ),
        "plan.binding",
    );
    let res = b.emit(
        Operation::new("plan.resource")
            .with_attr("filename", Attr::str("hero.png"))
            .with_attr("dimensions", Attr::str("1920x1080"))
            .with_attr("crop_policy", vd(&[("policy", Attr::str("adaptive"))]))
            .with_attr("acquire_via", Attr::str("ai"))
            .with_attr("status", Attr::str("Ready")),
        "plan.resource",
    );
    b.push(
        Operation::new("plan.slide")
            .with_attr("id", Attr::str("slide1"))
            .with_attr("index", Attr::int(0))
            .with_attr("page_role", Attr::str("content"))
            .with_attr("title", Attr::str("Title"))
            .with_attr("audience_move", Attr::str("know -> act"))
            .with_attr("core_message", Attr::str("Message"))
            .with_attr("content", Attr::str("content"))
            .with_attr(
                "relationships",
                vd(&[
                    ("order", Attr::str("left-to-right")),
                    ("parent", Attr::str("section")),
                ]),
            )
            .with_attr("motion_suggestion", Attr::str("fade")),
    );
    let shape = b.emit(
        Operation::new("draw.shape")
            .with_attr("id", Attr::str("title-shape"))
            .with_attr(
                "geometry",
                vd(&[
                    ("preset", Attr::str("roundRect")),
                    ("x", Attr::float(72.0)),
                    ("y", Attr::float(48.0)),
                    ("width", Attr::float(1136.0)),
                    ("height", Attr::float(72.0)),
                ]),
            )
            .with_attr(
                "fill",
                vd(&[
                    ("kind", Attr::str("gradient")),
                    ("stops", Attr::Array(vec![Attr::str("#123456:1.0")])),
                ]),
            )
            .with_attr(
                "stroke",
                vd(&[("color", Attr::str("#000")), ("width", Attr::float(1.5))]),
            )
            .with_attr(
                "transform",
                vd(&[("rotate", Attr::float(0.0)), ("mirror", Attr::bool(false))]),
            )
            .with_attr("clip", vd(&[("shape", Attr::str("roundRect"))]))
            .with_attr(
                "effect",
                vd(&[
                    ("shadow", Attr::str("outer")),
                    ("reflection", Attr::str("BakeRequired")),
                ]),
            )
            .with_attr("pattern", vd(&[("kind", Attr::str("hatch"))]))
            .with_attr("hyperlink", vd(&[("target", Attr::str("#slide-2"))]))
            .with_attr("layer", vd(&[("role", Attr::str("layout"))]))
            .with_attr(
                "metadata",
                vd(&[(
                    "pptx",
                    vd(&[
                        ("master", Attr::str("master-default")),
                        ("layout", Attr::str("content-two-column")),
                        ("placeholder", Attr::str("title")),
                        ("carrier", Attr::bool(true)),
                        ("role", Attr::str("header")),
                    ]),
                )]),
            )
            .with_attr("fidelity", vd(&[("level", Attr::str("NativeNormalized"))])),
        "draw.shape",
    );
    let text = b.emit(
        Operation::new("draw.text")
            .with_attr("id", Attr::str("title-text"))
            .with_attr(
                "text_layout",
                vd(&[
                    (
                        "lines",
                        Attr::Array(vec![Attr::dict([("text", Attr::str("Title"))])]),
                    ),
                    ("text_flow", Attr::str("split")),
                    ("overflow", Attr::str("reflow")),
                ]),
            )
            .with_attr(
                "font",
                vd(&[
                    ("family", Attr::str("Inter")),
                    ("fallback", Attr::str("sans-serif")),
                ]),
            )
            .with_attr("effect", vd(&[("text_bake", Attr::str("BakeRequired"))]))
            .with_attr("hyperlink", vd(&[("target", Attr::str("#slide-2"))]))
            .with_attr(
                "metadata",
                vd(&[
                    ("semantic_role", Attr::str("title")),
                    ("text_policy", Attr::str("verbatim")),
                ]),
            )
            .with_attr("fidelity", vd(&[("level", Attr::str("NativeStable"))])),
        "draw.text",
    );
    let path = b.emit(
        Operation::new("draw.path")
            .with_attr("id", Attr::str("rule"))
            .with_attr(
                "d",
                drawing_ir::path::encode(&[
                    drawing_ir::path::PathSegment::new('M', vec![72.0, 132.0]),
                    drawing_ir::path::PathSegment::new('H', vec![1208.0]),
                ]),
            )
            .with_attr(
                "stroke",
                vd(&[("color", Attr::str("#CBD5E1")), ("width", Attr::float(1.0))]),
            )
            .with_attr(
                "metadata",
                vd(&[("pptx", vd(&[("layer", Attr::str("layout"))]))]),
            ),
        "draw.path",
    );
    let image = b.emit(
        Operation::new("draw.image")
            .with_attr("id", Attr::str("hero"))
            .with_attr("source", Attr::str("hero.png"))
            .with_attr(
                "bbox",
                vd(&[
                    ("x", Attr::float(72.0)),
                    ("y", Attr::float(160.0)),
                    ("w", Attr::float(1136.0)),
                    ("h", Attr::float(480.0)),
                ]),
            )
            .with_attr("crop_policy", vd(&[("policy", Attr::str("adaptive"))]))
            .with_attr("shape_clip", Attr::str("roundRect"))
            .with_attr("image_fit", Attr::str("cover"))
            .with_attr("image_scale", Attr::str("slice"))
            .with_attr("effect", vd(&[("blur", Attr::str("BakeRequired"))]))
            .with_attr(
                "metadata",
                vd(&[("pptx", vd(&[("role", Attr::str("background"))]))]),
            )
            .with_attr("fidelity", vd(&[("level", Attr::str("NativeStable"))])),
        "draw.image",
    );
    let conn = b.emit(
        Operation::new("draw.connector")
            .with_attr("id", Attr::str("conn1"))
            .with_attr(
                "spline",
                vd(&[("beziers", Attr::Array(vec![Attr::str("M0 0")]))]),
            )
            .with_attr(
                "source_anchor",
                vd(&[("x", Attr::float(1.0)), ("y", Attr::float(2.0))]),
            )
            .with_attr(
                "target_anchor",
                vd(&[("x", Attr::float(3.0)), ("y", Attr::float(4.0))]),
            )
            .with_attr(
                "arrows",
                Attr::dict([("start", Attr::str("oval")), ("end", Attr::str("triangle"))]),
            ),
        "draw.connector",
    );
    let table = b.emit(
        Operation::new("draw.table")
            .with_attr("id", Attr::str("tbl1"))
            .with_attr(
                "table",
                vd(&[
                    ("columns", Attr::Array(vec![Attr::str("A")])),
                    ("rows", Attr::Array(vec![Attr::str("a1")])),
                    ("header", Attr::bool(true)),
                ]),
            )
            .with_attr(
                "bbox",
                vd(&[
                    ("x", Attr::float(72.0)),
                    ("y", Attr::float(480.0)),
                    ("w", Attr::float(400.0)),
                    ("h", Attr::float(120.0)),
                ]),
            )
            .with_attr(
                "metadata",
                vd(&[("pptx", vd(&[("replace-with", Attr::str("table"))]))]),
            )
            .with_attr("fidelity", vd(&[("level", Attr::str("NativeStable"))])),
        "draw.table",
    );
    let chart = b.emit(
        Operation::new("draw.chart")
            .with_attr("id", Attr::str("chart1"))
            .with_attr(
                "chart",
                vd(&[
                    ("kind", Attr::str("bar")),
                    ("categories", Attr::Array(vec![Attr::str("Q1")])),
                    ("series", Attr::Array(vec![Attr::str("Revenue:10")])),
                ]),
            )
            .with_attr(
                "bbox",
                vd(&[
                    ("x", Attr::float(500.0)),
                    ("y", Attr::float(480.0)),
                    ("w", Attr::float(400.0)),
                    ("h", Attr::float(200.0)),
                ]),
            )
            .with_attr(
                "native_data_ref",
                vd(&[
                    ("kind", Attr::str("chart")),
                    ("sidecar", Attr::str("chart1.json")),
                ]),
            )
            .with_attr("fallback_hash", vd(&[("sha256", Attr::str("abcdef"))]))
            .with_attr("fidelity", vd(&[("level", Attr::str("SidecarPackage"))])),
        "draw.chart",
    );
    let formula = b.emit(
        Operation::new("draw.formula")
            .with_attr("id", Attr::str("formula1"))
            .with_attr(
                "formula",
                vd(&[
                    ("source", Attr::str("E=mc^2")),
                    ("omml", Attr::str("<m:oMath/>")),
                ]),
            )
            .with_attr(
                "bbox",
                vd(&[
                    ("x", Attr::float(72.0)),
                    ("y", Attr::float(640.0)),
                    ("w", Attr::float(200.0)),
                    ("h", Attr::float(60.0)),
                ]),
            )
            .with_attr("fidelity", vd(&[("level", Attr::str("NativeStable"))])),
        "draw.formula",
    );
    let media = b.emit(
        Operation::new("draw.media")
            .with_attr("id", Attr::str("audio1"))
            .with_attr("media_kind", Attr::str("audio"))
            .with_attr("source", Attr::str("narration.mp3"))
            .with_attr(
                "bbox",
                vd(&[
                    ("x", Attr::float(0.0)),
                    ("y", Attr::float(0.0)),
                    ("w", Attr::float(1.0)),
                    ("h", Attr::float(1.0)),
                ]),
            )
            .with_attr("poster", Attr::str("poster.png"))
            .with_attr(
                "timing",
                vd(&[
                    ("autoplay", Attr::bool(true)),
                    ("start_silence_ms", Attr::int(500)),
                ]),
            ),
        "draw.media",
    );
    let group = b.emit(
        Operation::new("draw.group")
            .with_attr("id", Attr::str("title-slot"))
            .with_attr("clip", vd(&[("bounds", Attr::str("72 48 1136 72"))]))
            .with_attr(
                "metadata",
                vd(&[(
                    "pptx",
                    vd(&[
                        ("placeholder", Attr::str("title")),
                        ("bounds", Attr::str("72 48 1136 72")),
                    ]),
                )]),
            )
            .with_region(vec![]),
        "draw.group",
    );
    let meta = b.emit(
        Operation::new("draw.metadata")
            .with_attr("id", Attr::str("meta1"))
            .with_attr(
                "metadata",
                vd(&[(
                    "pptx",
                    vd(&[
                        ("master", Attr::str("m1")),
                        ("layout", Attr::str("l1")),
                        ("carrier", Attr::bool(true)),
                    ]),
                )]),
            ),
        "draw.metadata",
    );
    let scene = b.emit(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("scene1"))
            .with_attr(
                "canvas",
                vd(&[
                    ("width", Attr::float(1280.0)),
                    ("height", Attr::float(720.0)),
                    ("unit", Attr::str("px")),
                    ("emu_per_px", Attr::int(9525)),
                ]),
            )
            .with_attr("page_index", Attr::int(0))
            .with_attr("theme_ref", Attr::str("theme1"))
            .with_attr("page_role", Attr::str("content"))
            .with_region(vec![]),
        "draw.scene",
    );
    let pptx_deck = b.emit(
        Operation::new("pptx.deck")
            .with_attr("structure_mode", Attr::str("structured"))
            .with_attr(
                "canvas",
                vd(&[
                    ("width", Attr::float(1280.0)),
                    ("height", Attr::float(720.0)),
                    ("unit", Attr::str("px")),
                ]),
            )
            .with_attr("theme", Attr::str("theme1"))
            .with_attr("slide_width_emu", Attr::int(12192000))
            .with_attr("slide_height_emu", Attr::int(6858000))
            .with_region(vec![]),
        "pptx.deck",
    );
    let slide = b.emit(
        Operation::new("pptx.slide")
            .with_attr("id", Attr::str("slide1"))
            .with_attr("index", Attr::int(0))
            .with_attr("master", Attr::str("master-default"))
            .with_attr("layout", Attr::str("content-two-column"))
            .with_attr("structure_mode", Attr::str("structured"))
            .with_attr(
                "motion",
                vd(&[("purpose", Attr::str("fade-in")), ("order", Attr::int(1))]),
            )
            .with_attr(
                "transition",
                vd(&[("kind", Attr::str("fade")), ("duration", Attr::float(0.5))]),
            )
            .with_attr("notes_ref", Attr::str("notes/slide1.md"))
            .with_attr(
                "hyperlinks",
                vd(&[
                    ("target", Attr::str("#slide-2")),
                    ("text", Attr::str("next")),
                ]),
            )
            .with_attr("metadata", vd(&[("page_role", Attr::str("content"))]))
            .with_region(vec![]),
        "pptx.slide",
    );
    let master = b.emit(
        Operation::new("pptx.master")
            .with_attr("id", Attr::str("master-default"))
            .with_attr("name", Attr::str("Default Master")),
        "pptx.master",
    );
    let layout = b.emit(
        Operation::new("pptx.layout")
            .with_attr("id", Attr::str("content-two-column"))
            .with_attr("master_id", Attr::str("master-default"))
            .with_attr("name", Attr::str("Two Column")),
        "pptx.layout",
    );
    let placeholder = b.emit(
        Operation::new("pptx.placeholder")
            .with_attr("id", Attr::str("title-slot"))
            .with_attr("kind", Attr::str("title"))
            .with_attr(
                "bounds",
                vd(&[
                    ("x", Attr::float(72.0)),
                    ("y", Attr::float(48.0)),
                    ("w", Attr::float(1136.0)),
                    ("h", Attr::float(72.0)),
                ]),
            )
            .with_attr("binding", Attr::str("proxy"))
            .with_attr("carrier", Attr::str("true")),
        "pptx.placeholder",
    );
    let native = b.emit(
        Operation::new("pptx.native_object")
            .with_attr("id", Attr::str("chart-native"))
            .with_attr("kind", Attr::str("chart"))
            .with_attr("data_ref", vd(&[("sidecar", Attr::str("chart1.json"))]))
            .with_attr("fidelity", vd(&[("level", Attr::str("SidecarPackage"))]))
            .with_attr("fallback_hash", vd(&[("sha256", Attr::str("abcdef"))]))
            .with_attr("replace_with_opt_in", Attr::bool(true)),
        "pptx.native_object",
    );
    let pptx_theme = b.emit(
        Operation::new("pptx.theme")
            .with_attr("id", Attr::str("theme1"))
            .with_attr(
                "theme",
                vd(&[("roles", Attr::str("primary,accent,background"))]),
            )
            .with_attr(
                "typography",
                vd(&[
                    ("title", Attr::str("Inter 42")),
                    ("body", Attr::str("Inter 24")),
                ]),
            )
            .with_attr("font_plan", Attr::str("Title/Body")),
        "pptx.theme",
    );
    let hyperlink = b.emit(
        Operation::new("pptx.hyperlink")
            .with_attr("id", Attr::str("h1"))
            .with_attr("hyperlink", vd(&[("target", Attr::str("#slide-2"))]))
            .with_attr("text", Attr::str("next"))
            .with_attr("target", Attr::str("#slide-2")),
        "pptx.hyperlink",
    );
    let transition = b.emit(
        Operation::new("pptx.transition")
            .with_attr("slide_id", Attr::str("slide1"))
            .with_attr("transition", Attr::str("fade")),
        "pptx.transition",
    );
    let pptx_media = b.emit(
        Operation::new("pptx.media")
            .with_attr("id", Attr::str("audio-native"))
            .with_attr("slide_id", Attr::str("slide1"))
            .with_attr("media_kind", Attr::str("audio"))
            .with_attr("source", Attr::str("narration.mp3"))
            .with_attr(
                "narration",
                vd(&[("start", Attr::float(0.0)), ("duration", Attr::float(12.0))]),
            )
            .with_attr("timing", Attr::str("after-previous")),
        "pptx.media",
    );
    let notes = b.emit(
        Operation::new("pptx.notes")
            .with_attr("slide_id", Attr::str("slide1"))
            .with_attr("content", Attr::str("speaker notes")),
        "pptx.notes",
    );
    let motion = b.emit(
        Operation::new("pptx.motion")
            .with_attr("slide_id", Attr::str("slide1"))
            .with_attr(
                "motion",
                vd(&[
                    ("effect", Attr::str("fade")),
                    ("trigger", Attr::str("after-previous")),
                    ("order", Attr::int(1)),
                ]),
            ),
        "pptx.motion",
    );
    for name in [
        "NativeStable",
        "NativeNormalized",
        "Approximate",
        "BakeRequired",
        "SidecarPackage",
        "DirectPreservation",
        "Unsupported",
    ] {
        assert!(schema_gen::ATTRS.iter().any(|a| a.name == "fidelity"));
        let _ = vd(&[("fidelity", Attr::str(name))]);
    }
    let _ = (
        deck,
        plan_theme,
        binding,
        res,
        shape,
        text,
        path,
        image,
        conn,
        table,
        chart,
        formula,
        media,
        group,
        meta,
        scene,
        pptx_deck,
        slide,
        master,
        layout,
        placeholder,
        native,
        pptx_theme,
        hyperlink,
        transition,
        pptx_media,
        notes,
        motion,
    );
    check("ppt-master", b.module());
}

#[test]
fn penrose_content_is_encodable() {
    let mut b = B::new();
    let domain = b.emit(
        Operation::new("penrose.domain")
            .with_attr("id", Attr::str("set-theory"))
            .with_attr(
                "program",
                vd(&[
                    ("types", Attr::Array(vec![Attr::str("Set")])),
                    (
                        "predicates",
                        Attr::Array(vec![
                            Attr::str("Disjoint"),
                            Attr::str("Intersecting"),
                            Attr::str("Subset"),
                        ]),
                    ),
                    ("functions", Attr::Array(vec![])),
                ]),
            )
            .with_attr(
                "provenance",
                vd(&[("source", Attr::str("penrose/examples/setTheory.domain"))]),
            ),
        "penrose.domain",
    );
    let substance = b.emit(
        Operation::new("penrose.substance")
            .with_operand(domain, Type::new("penrose.domain"))
            .with_attr("id", Attr::str("tree"))
            .with_attr(
                "program",
                vd(&[
                    ("declarations", Attr::Array(vec![Attr::str("Set A..G")])),
                    (
                        "predicates",
                        Attr::Array(vec![Attr::str("Subset(B,A)"), Attr::str("Disjoint(E,D)")]),
                    ),
                    ("autolabel", Attr::str("All")),
                ]),
            )
            .with_attr(
                "labels",
                vd(&[("A", Attr::str("A")), ("B", Attr::str("B"))]),
            ),
        "penrose.substance",
    );
    let style = b.emit(
        Operation::new("penrose.style")
            .with_operand(substance, Type::new("penrose.substance"))
            .with_attr("id", Attr::str("euler"))
            .with_attr(
                "program",
                vd(&[
                    (
                        "canvas",
                        vd(&[
                            ("width", Attr::float(800.0)),
                            ("height", Attr::float(700.0)),
                        ]),
                    ),
                    (
                        "selectors",
                        Attr::Array(vec![
                            Attr::str("forall Set x"),
                            Attr::str("forall Set x; Set y where Subset(x,y)"),
                        ]),
                    ),
                    (
                        "shape_kinds",
                        Attr::Array(vec![Attr::str("Circle"), Attr::str("Equation")]),
                    ),
                ]),
            )
            .with_attr(
                "canvas",
                vd(&[
                    ("width", Attr::float(800.0)),
                    ("height", Attr::float(700.0)),
                    ("unit", Attr::str("px")),
                ]),
            )
            .with_attr(
                "variation",
                vd(&[
                    ("name", Attr::str("MonsoonCaterpillar95943")),
                    ("seed", Attr::int(1)),
                ]),
            )
            .with_region(vec![]),
        "penrose.style",
    );
    let selector = vd(&[
        ("pattern", Attr::str("forall Set x; Set y")),
        ("where", Attr::str("Subset(x,y)")),
    ]);
    let _rule = b.emit(
        Operation::new("penrose.style_rule")
            .with_operand(style, Type::new("penrose.style"))
            .with_attr("id", Attr::str("subset-rule"))
            .with_attr("selector", selector)
            .with_attr(
                "block",
                vd(&[
                    (
                        "ensure",
                        Attr::Array(vec![
                            Attr::str("disjoint(y.text,x.icon,10)"),
                            Attr::str("contains(y.icon,x.icon,5)"),
                        ]),
                    ),
                    ("layer", Attr::str("x.icon above y.icon")),
                ]),
            ),
        "penrose.style",
    );
    let _opt = b.emit(
        Operation::new("penrose.optimize")
            .with_operand(style, Type::new("penrose.style"))
            .with_attr("id", Attr::str("lbfgs"))
            .with_attr(
                "optimization",
                vd(&[
                    ("method", Attr::str("LBFGS")),
                    (
                        "objectives",
                        Attr::Array(vec![Attr::str("norm(x.text.center-x.icon.center)")]),
                    ),
                    (
                        "constraints",
                        Attr::Array(vec![Attr::str("contains(x.icon,x.text)")]),
                    ),
                ]),
            )
            .with_attr(
                "variation",
                vd(&[("name", Attr::str("MonsoonCaterpillar95943"))]),
            ),
        "penrose.optimization",
    );
    let _penrose_shape = b.emit(
        Operation::new("penrose.shape")
            .with_attr("id", Attr::str("A.icon"))
            .with_attr(
                "shape",
                vd(&[
                    ("kind", Attr::str("Circle")),
                    (
                        "center",
                        Attr::Array(vec![Attr::float(100.0), Attr::float(200.0)]),
                    ),
                    ("r", Attr::float(40.0)),
                ]),
            )
            .with_attr(
                "style",
                vd(&[("fill", Attr::str("#fff")), ("stroke", Attr::str("#000"))]),
            ),
        "penrose.shape",
    );
    let _label = b.emit(
        Operation::new("penrose.label")
            .with_attr("id", Attr::str("A.text"))
            .with_attr(
                "label",
                vd(&[
                    ("kind", Attr::str("Equation")),
                    ("string", Attr::str("A")),
                    ("fontSize", Attr::str("32px")),
                ]),
            )
            .with_attr(
                "center",
                vd(&[("x", Attr::float(100.0)), ("y", Attr::float(200.0))]),
            ),
        "penrose.label",
    );
    b.emit(
        Operation::new("penrose.render")
            .with_attr("id", Attr::str("render"))
            .with_attr(
                "canvas",
                vd(&[
                    ("width", Attr::float(800.0)),
                    ("height", Attr::float(700.0)),
                    ("unit", Attr::str("px")),
                ]),
            )
            .with_attr("renderer", Attr::str("svg"))
            .with_attr(
                "metadata",
                vd(&[("variation", Attr::str("MonsoonCaterpillar95943"))]),
            )
            .with_region(vec![]),
        "draw.scene",
    );
    check("penrose", b.module());
}

#[test]
fn paperdraw_content_is_encodable() {
    let mut b = B::new();
    let latex = b.emit(
        Operation::new("paperdraw.latex_source")
            .with_attr("id", Attr::str("paper"))
            .with_attr(
                "latex_source",
                vd(&[
                    ("file", Attr::str("paper.tex")),
                    ("figure_env", Attr::str("figure*")),
                    ("section", Attr::str("Introduction")),
                ]),
            )
            .with_attr(
                "content",
                Attr::str("\\includegraphics{attention-figure-1.pdf}"),
            ),
        "paperdraw.latex_source",
    );
    let prefs = b.emit(
        Operation::new("paperdraw.preference")
            .with_attr("id", Attr::str("author-prefs"))
            .with_attr(
                "preferences",
                vd(&[
                    (
                        "colors",
                        Attr::Array(vec![Attr::str("#123456"), Attr::str("#654321")]),
                    ),
                    ("typefaces", Attr::Array(vec![Attr::str("Source Sans Pro")])),
                    ("icons", Attr::str("minimal")),
                    ("density", Attr::str("medium")),
                    ("avoid_ai_habits", Attr::bool(true)),
                ]),
            ),
        "paperdraw.preference",
    );
    let plan = b.emit(
        Operation::new("paperdraw.plan")
            .with_operand(latex, Type::new("paperdraw.latex_source"))
            .with_attr("id", Attr::str("experiment-plan"))
            .with_attr(
                "plan",
                vd(&[
                    ("conclusion", Attr::str("attention beats baselines")),
                    ("figure_type", Attr::str("architecture")),
                    ("layout_width", Attr::str("double-column")),
                    ("palette", Attr::str("muted")),
                ]),
            )
            .with_attr(
                "preferences",
                vd(&[
                    ("palette", Attr::str("muted")),
                    ("density", Attr::str("medium")),
                ]),
            )
            .with_region(vec![]),
        "paperdraw.plan",
    );
    let reference = b.emit(
        Operation::new("paperdraw.reference")
            .with_attr("id", Attr::str("reference-f1"))
            .with_attr(
                "reference",
                vd(&[
                    (
                        "paths",
                        Attr::Array(vec![Attr::str("kinds/first-figure/pool/trustgen-f1.png")]),
                    ),
                    ("standard", Attr::str("colour depth/layout density/detail")),
                ]),
            )
            .with_attr("preferences", vd(&[("density", Attr::str("medium"))])),
        "paperdraw.reference",
    );
    let figure = b.emit(
        Operation::new("paperdraw.figure")
            .with_operand(plan, Type::new("paperdraw.plan"))
            .with_attr("id", Attr::str("figure-1"))
            .with_attr("kind", Attr::str("first-figure"))
            .with_attr(
                "figure_plan",
                vd(&[
                    ("content", Attr::str("encoder/decoder attention")),
                    ("composition", Attr::str("two-column")),
                    ("colors", Attr::str("muted")),
                    (
                        "labels",
                        Attr::Array(vec![Attr::str("Multi-Head Attention")]),
                    ),
                ]),
            )
            .with_attr(
                "reference",
                vd(&[(
                    "paths",
                    Attr::Array(vec![Attr::str("kinds/first-figure/pool/trustgen-f1.png")]),
                )]),
            )
            .with_attr("preferences", vd(&[("density", Attr::str("medium"))]))
            .with_attr(
                "content",
                vd(&[
                    ("latex_source", Attr::str("paper.tex")),
                    ("variant_count", Attr::int(4)),
                ]),
            )
            .with_attr(
                "provenance",
                vd(&[("source", Attr::str("PaperDraw README example"))]),
            ),
        "paperdraw.figure",
    );
    let table = b.emit(
        Operation::new("paperdraw.table")
            .with_operand(plan, Type::new("paperdraw.plan"))
            .with_attr("id", Attr::str("experiment-table"))
            .with_attr("kind", Attr::str("experiment"))
            .with_attr(
                "table_plan",
                vd(&[
                    ("caption", Attr::str("BLEU scores")),
                    (
                        "columns",
                        Attr::Array(vec![Attr::str("Model"), Attr::str("BLEU")]),
                    ),
                    (
                        "rows",
                        Attr::Array(vec![Attr::str("baseline"), Attr::str("ours")]),
                    ),
                    ("notes", Attr::str("best in bold")),
                ]),
            )
            .with_attr("preferences", vd(&[("density", Attr::str("dense"))])),
        "paperdraw.table",
    );
    let artist = b.emit(
        Operation::new("paperdraw.artist")
            .with_operand(figure, Type::new("paperdraw.figure"))
            .with_operand(table, Type::new("paperdraw.table"))
            .with_attr("id", Attr::str("artist-variant-1"))
            .with_attr(
                "variant",
                vd(&[
                    ("model", Attr::str("claude")),
                    ("variant", Attr::str("1")),
                    ("selected", Attr::bool(true)),
                ]),
            )
            .with_attr("preferences", vd(&[("density", Attr::str("medium"))]))
            .with_attr(
                "reference",
                vd(&[(
                    "paths",
                    Attr::Array(vec![Attr::str("kinds/first-figure/pool/trustgen-f1.png")]),
                )]),
            ),
        "paperdraw.artist",
    );
    let proof = b.emit(
        Operation::new("paperdraw.proofread")
            .with_operand(figure, Type::new("paperdraw.figure"))
            .with_attr("id", Attr::str("proof-1"))
            .with_attr(
                "proofread",
                vd(&[
                    ("fact_errors", Attr::Array(vec![])),
                    (
                        "technical_errors",
                        Attr::Array(vec![Attr::str("arrow mismatch")]),
                    ),
                ]),
            ),
        "paperdraw.proofread",
    );
    b.emit(
        Operation::new("paperdraw.install")
            .with_operand(figure, Type::new("paperdraw.figure"))
            .with_operand(table, Type::new("paperdraw.table"))
            .with_attr("id", Attr::str("install-1"))
            .with_attr(
                "install",
                vd(&[
                    ("target", Attr::str("paper.tex")),
                    ("figure_env", Attr::str("figure*")),
                    ("installed", Attr::bool(true)),
                ]),
            )
            .with_attr(
                "latex_source",
                vd(&[
                    ("file", Attr::str("paper.tex")),
                    ("section", Attr::str("Introduction")),
                ]),
            ),
        "paperdraw.install",
    );
    let _ = (prefs, reference, artist, proof);
    check("paperdraw", b.module());
}

#[test]
fn unified_pipeline_and_layers_are_encodable() {
    for op_name in [
        "pipeline.document",
        "pipeline.stage",
        "pipeline.artifact",
        "pipeline.normalize",
        "pipeline.lower",
        "pipeline.layout",
        "pipeline.layerize",
        "pipeline.materialize",
        "pipeline.render",
        "pipeline.package",
        "layer.stack",
        "layer.group",
        "layer.item",
        "layer.ref",
        "layer.order",
    ] {
        assert!(schema_gen::lookup(op_name).is_some(), "missing {op_name}");
    }
    let mut b = B::new();
    let doc = b.emit(
        Operation::new("pipeline.document")
            .with_attr("id", Attr::str("pipeline-1"))
            .with_attr(
                "frontend",
                vd(&[
                    ("id", Attr::str("dot")),
                    (
                        "aliases",
                        Attr::Array(vec![Attr::str("gv"), Attr::str("graphviz")]),
                    ),
                ]),
            )
            .with_attr(
                "options",
                vd(&[
                    ("deterministic", Attr::bool(true)),
                    ("diagnostics", Attr::str("fail-closed")),
                ]),
            )
            .with_attr(
                "provenance",
                vd(&[
                    ("input", Attr::str("graph.gv")),
                    ("tool", Attr::str("drawing-ir 0.1")),
                ]),
            )
            .with_region(vec![]),
        "pipeline.document",
    );
    let normalized = b.emit(
        Operation::new("pipeline.normalize")
            .with_operand(doc, Type::new("pipeline.document"))
            .with_attr("id", Attr::str("normalized"))
            .with_attr("frontend", vd(&[("id", Attr::str("dot"))]))
            .with_attr(
                "rule",
                vd(&[
                    ("name", Attr::str("dot-to-diagram")),
                    ("source", Attr::str("dot")),
                    ("target", Attr::str("diagram")),
                ]),
            )
            .with_attr("options", vd(&[("deterministic", Attr::bool(true))])),
        "pipeline.artifact",
    );
    let lowered = b.emit(
        Operation::new("pipeline.lower")
            .with_operand(normalized, Type::new("pipeline.artifact"))
            .with_attr("id", Attr::str("lowered"))
            .with_attr(
                "rule",
                vd(&[
                    ("name", Attr::str("diagram-to-layout")),
                    ("source", Attr::str("diagram")),
                    ("target", Attr::str("layout")),
                ]),
            )
            .with_attr("options", vd(&[("deterministic", Attr::bool(true))])),
        "pipeline.artifact",
    );
    let laid_out = b.emit(
        Operation::new("pipeline.layout")
            .with_operand(lowered, Type::new("pipeline.artifact"))
            .with_attr("id", Attr::str("laid-out"))
            .with_attr("engine", Attr::str("dot"))
            .with_attr("engine_version", Attr::str("16.1.3"))
            .with_attr("options", vd(&[("rankdir", Attr::str("TB"))]))
            .with_attr(
                "pipeline_options",
                vd(&[("deterministic", Attr::bool(true))]),
            ),
        "pipeline.artifact",
    );
    let layerized = b.emit(
        Operation::new("pipeline.layerize")
            .with_operand(laid_out, Type::new("pipeline.artifact"))
            .with_attr("id", Attr::str("layerized"))
            .with_attr(
                "stack",
                vd(&[
                    ("order", Attr::str("background,diagram,annotation")),
                    ("default_visibility", Attr::str("visible")),
                ]),
            )
            .with_attr("options", vd(&[("deterministic", Attr::bool(true))])),
        "pipeline.layer_stack",
    );
    let _stack = b.emit(
        Operation::new("layer.stack")
            .with_attr("id", Attr::str("layers"))
            .with_attr(
                "stack",
                vd(&[("order", Attr::str("background,diagram,annotation"))]),
            )
            .with_attr(
                "defaults",
                vd(&[
                    ("visible", Attr::bool(true)),
                    ("locked", Attr::bool(false)),
                    ("printable", Attr::bool(true)),
                    ("exportable", Attr::bool(true)),
                ]),
            )
            .with_attr("compositing", vd(&[("isolation", Attr::bool(false))]))
            .with_attr(
                "inheritance",
                vd(&[
                    ("transform", Attr::str("page")),
                    ("style", Attr::str("page")),
                    ("clip", Attr::str("page")),
                ]),
            )
            .with_region(vec![]),
        "layer.stack",
    );
    let _group = b.emit(
        Operation::new("layer.group")
            .with_attr("id", Attr::str("layer-diagram"))
            .with_attr("name", Attr::str("Diagram"))
            .with_attr("kind", Attr::str("content"))
            .with_attr("group", vd(&[("expanded", Attr::bool(true))]))
            .with_attr(
                "visibility",
                vd(&[("visible", Attr::bool(true)), ("locked", Attr::bool(false))]),
            )
            .with_attr(
                "blend",
                vd(&[("mode", Attr::str("normal")), ("opacity", Attr::float(1.0))]),
            )
            .with_attr(
                "compositing",
                vd(&[("clip", Attr::str("page")), ("mask", Attr::str("none"))]),
            )
            .with_attr(
                "inheritance",
                vd(&[
                    ("transform", Attr::str("page")),
                    ("style", Attr::str("theme")),
                ]),
            )
            .with_attr("z", Attr::int(1))
            .with_region(vec![]),
        "layer.group",
    );
    let shape = b.emit(
        Operation::new("draw.shape")
            .with_attr("id", Attr::str("pipeline-shape"))
            .with_attr(
                "geometry",
                vd(&[
                    ("shape", Attr::str("box")),
                    ("x", Attr::float(10.0)),
                    ("y", Attr::float(20.0)),
                    ("width", Attr::float(54.0)),
                    ("height", Attr::float(36.0)),
                ]),
            ),
        "draw.shape",
    );
    let _item = b.emit(
        Operation::new("layer.item")
            .with_attr("parent_id", Attr::str("layer-diagram"))
            .with_attr("id", Attr::str("item-shape"))
            .with_operand(shape, Type::new("draw.shape"))
            .with_attr(
                "binding",
                vd(&[
                    ("element", Attr::str("pipeline-shape")),
                    ("kind", Attr::str("draw.shape")),
                ]),
            )
            .with_attr(
                "visibility",
                vd(&[
                    ("visible", Attr::bool(true)),
                    ("printable", Attr::bool(true)),
                ]),
            )
            .with_attr(
                "blend",
                vd(&[("mode", Attr::str("normal")), ("opacity", Attr::float(1.0))]),
            )
            .with_attr("compositing", vd(&[("clip", Attr::str("none"))]))
            .with_attr(
                "inheritance",
                vd(&[
                    ("transform", Attr::str("group")),
                    ("style", Attr::str("group")),
                ]),
            )
            .with_attr("z", Attr::int(2)),
        "layer.item",
    );
    let _ref = b.emit(
        Operation::new("layer.ref")
            .with_attr("id", Attr::str("shared-grid"))
            .with_attr(
                "ref",
                vd(&[
                    ("target", Attr::str("grid-layer")),
                    ("instance", Attr::str("page-1")),
                ]),
            )
            .with_attr("visibility", vd(&[("visible", Attr::bool(true))])),
        "layer.ref",
    );
    let _order = b.emit(
        Operation::new("layer.order")
            .with_attr("id", Attr::str("order-1"))
            .with_attr(
                "order",
                vd(&[
                    ("kind", Attr::str("before")),
                    ("target", Attr::str("annotation")),
                    ("z", Attr::int(3)),
                ]),
            ),
        "layer.order",
    );
    let scene = b.emit(
        Operation::new("pipeline.materialize")
            .with_operand(layerized, Type::new("pipeline.layer_stack"))
            .with_attr("id", Attr::str("materialized"))
            .with_attr("options", vd(&[("deterministic", Attr::bool(true))])),
        "draw.scene",
    );
    let rendered = b.emit(
        Operation::new("pipeline.render")
            .with_operand(scene, Type::new("draw.scene"))
            .with_attr("id", Attr::str("rendered"))
            .with_attr("renderer", Attr::str("svg"))
            .with_attr("format", Attr::str("svg"))
            .with_attr("fidelity", vd(&[("level", Attr::str("NativeStable"))]))
            .with_attr("options", vd(&[("deterministic", Attr::bool(true))])),
        "pipeline.artifact",
    );
    b.emit(
        Operation::new("pipeline.package")
            .with_operand(rendered, Type::new("pipeline.artifact"))
            .with_attr("id", Attr::str("packaged"))
            .with_attr("package_kind", Attr::str("pptx"))
            .with_attr("options", vd(&[("deterministic", Attr::bool(true))])),
        "pipeline.artifact",
    );
    check("pipeline-layers", b.module());
}
/// Fail-closed negative cases for the pipeline/layer dialects: stage
/// boundaries, operand unions, required attrs and region counts are all
/// enforced by the shared verifier, not by dialect-specific code.
#[test]
fn pipeline_layer_fail_closed_cases_are_rejected() {
    fn assert_rejected(case: &str, module: Module, expected: &str) {
        let errs = match verify_module(&module) {
            Err(errs) => errs,
            Ok(()) => panic!("{case}: expected rejection, got Ok"),
        };
        assert!(
            errs.iter().any(|e| e.message.contains(expected)),
            "{case}: expected '{expected}' in {errs:?}"
        );
        // Rejected IR must also refuse to encode (fail-closed at the boundary).
        assert!(
            encode_bitcode(&module).is_err(),
            "{case}: encoding must fail for unverified IR"
        );
    }

    // pipeline.normalize only consumes pipeline.document / pipeline.artifact /
    // diagram.* sources; a layer.order source is outside the stage contract.
    let mut b = B::new();
    let order = b.emit(
        Operation::new("layer.order")
            .with_attr("id", Attr::str("o"))
            .with_attr("order", vd(&[("kind", Attr::str("after"))])),
        "layer.order",
    );
    let normalize = Operation::new("pipeline.normalize")
        .with_operand(order, Type::new("layer.order"))
        .with_attr("id", Attr::str("n"))
        .with_attr("frontend", vd(&[("id", Attr::str("dot"))]))
        .with_attr(
            "rule",
            vd(&[
                ("name", Attr::str("x")),
                ("source", Attr::str("dot")),
                ("target", Attr::str("diagram")),
            ]),
        )
        .with_attr("options", vd(&[("deterministic", Attr::bool(true))]))
        .with_result(1, Type::new("pipeline.artifact"));
    assert_rejected(
        "normalize-source",
        Module::new(vec![b.ops[0].clone(), normalize]),
        "operand type !layer.order not allowed",
    );

    // layer.item references drawing primitives; a pipeline.artifact operand
    // (neither parent nor item type) is rejected.
    let mut b = B::new();
    let artifact = b.emit(
        Operation::new("pipeline.artifact")
            .with_attr("id", Attr::str("a"))
            .with_attr("artifact_kind", Attr::str("layout")),
        "pipeline.artifact",
    );
    let item = Operation::new("layer.item")
        .with_operand(artifact, Type::new("pipeline.artifact"))
        .with_attr("id", Attr::str("i"))
        .with_result(1, Type::new("layer.item"));
    assert_rejected(
        "item-operand",
        Module::new(vec![b.ops[0].clone(), item]),
        "operand type !pipeline.artifact not allowed",
    );

    // pipeline.document declares a stages region; dropping it is a schema error.
    let doc = || {
        Operation::new("pipeline.document")
            .with_attr("id", Attr::str("d"))
            .with_attr("frontend", vd(&[("id", Attr::str("dot"))]))
            .with_attr("options", vd(&[("deterministic", Attr::bool(true))]))
            .with_result(0, Type::new("pipeline.document"))
    };
    assert_rejected(
        "document-region",
        Module::new(vec![doc()]),
        "expected at least 1 region",
    );

    // Required stage attrs (frontend) cannot be omitted.
    let no_frontend = Operation::new("pipeline.document")
        .with_attr("id", Attr::str("d"))
        .with_attr("options", vd(&[("deterministic", Attr::bool(true))]))
        .with_result(0, Type::new("pipeline.document"))
        .with_region(vec![]);
    assert_rejected(
        "document-frontend",
        Module::new(vec![no_frontend]),
        "missing required attribute 'frontend'",
    );

    // pipeline.render always produces pipeline.artifact; any other result type
    // breaks the stage contract.
    let render = Operation::new("pipeline.render")
        .with_attr("id", Attr::str("r"))
        .with_attr("renderer", Attr::str("svg"))
        .with_attr("format", Attr::str("svg"))
        .with_attr("options", vd(&[("deterministic", Attr::bool(true))]))
        .with_result(0, Type::new("layer.stack"));
    assert_rejected(
        "render-result",
        Module::new(vec![render]),
        "result type !layer.stack not allowed",
    );

    // layer.order requires its order attribute.
    let bare_order = Operation::new("layer.order")
        .with_attr("id", Attr::str("o"))
        .with_result(0, Type::new("layer.order"));
    assert_rejected(
        "order-attr",
        Module::new(vec![bare_order]),
        "missing required attribute 'order'",
    );

    // layer.stack rejects unknown attrs outside discardable.*.
    let mut b = B::new();
    let stack = b.emit(
        Operation::new("layer.stack")
            .with_attr("id", Attr::str("s"))
            .with_attr("stack", vd(&[("order", Attr::str("base"))]))
            .with_attr("secret_note", Attr::str("private"))
            .with_region(vec![]),
        "layer.stack",
    );
    assert_rejected(
        "stack-unknown-attr",
        Module::new(vec![b.ops[0].clone()]),
        "unknown attribute 'secret_note'",
    );
    let _ = stack;

    // The same document with a *valid* frontend is accepted, proving the
    // negative cases isolate the violation.
    verify_module(&Module::new(vec![doc().with_region(vec![])])).expect("valid document verifies");
}
/// Every drawing primitive carries a uniform `layer` attribution so render
/// backends can group drawing operations by layer without re-deriving
/// ownership from layer.item operands alone.
#[test]
fn draw_ops_carry_layer_attribution() {
    fn layer(stack: &str, group: &str, role: &str, z: i64) -> Attr {
        vd(&[
            ("stack", Attr::str(stack)),
            ("group", Attr::str(group)),
            ("role", Attr::str(role)),
            ("z", Attr::int(z)),
        ])
    }
    fn bbox() -> Attr {
        vd(&[
            ("x", Attr::float(0.0)),
            ("y", Attr::float(0.0)),
            ("w", Attr::float(10.0)),
            ("h", Attr::float(10.0)),
        ])
    }
    // Minimal required attrs per drawing primitive (beyond id).
    fn required(name: &str) -> Vec<(&'static str, Attr)> {
        match name {
            "draw.shape" => vec![(
                "geometry",
                vd(&[
                    ("preset", Attr::str("rect")),
                    ("x", Attr::float(0.0)),
                    ("y", Attr::float(0.0)),
                    ("width", Attr::float(10.0)),
                    ("height", Attr::float(10.0)),
                ]),
            )],
            "draw.path" => vec![(
                "d",
                drawing_ir::path::encode(&[
                    drawing_ir::path::PathSegment::new('M', vec![0.0, 0.0]),
                    drawing_ir::path::PathSegment::new('L', vec![10.0, 10.0]),
                ]),
            )],
            "draw.text" => vec![(
                "text_layout",
                vd(&[(
                    "lines",
                    Attr::Array(vec![Attr::dict([("text", Attr::str("t"))])]),
                )]),
            )],
            "draw.image" => vec![("source", Attr::str("img.png")), ("bbox", bbox())],
            "draw.table" => vec![
                (
                    "table",
                    vd(&[("columns", Attr::Array(vec![Attr::str("A")]))]),
                ),
                ("bbox", bbox()),
            ],
            "draw.chart" => vec![
                ("chart", vd(&[("kind", Attr::str("bar"))])),
                ("bbox", bbox()),
            ],
            "draw.formula" => vec![
                ("formula", vd(&[("source", Attr::str("E=mc^2"))])),
                ("bbox", bbox()),
            ],
            "draw.media" => vec![
                ("media_kind", Attr::str("audio")),
                ("source", Attr::str("a.mp3")),
                ("bbox", bbox()),
            ],
            _ => vec![],
        }
    }

    let mut b = B::new();
    let _stack = b.emit(
        Operation::new("layer.stack")
            .with_attr("id", Attr::str("page-layers"))
            .with_attr(
                "stack",
                vd(&[("order", Attr::str("background,content,annotation"))]),
            )
            .with_region(vec![]),
        "layer.stack",
    );
    let _bg = b.emit(
        Operation::new("layer.group")
            .with_attr("id", Attr::str("layer-background"))
            .with_attr("name", Attr::str("Background"))
            .with_region(vec![]),
        "layer.group",
    );
    let _ann = b.emit(
        Operation::new("layer.group")
            .with_attr("id", Attr::str("layer-annotation"))
            .with_attr("name", Attr::str("Annotation"))
            .with_region(vec![]),
        "layer.group",
    );
    let bg_shape = b.emit(
        Operation::new("draw.shape")
            .with_attr("id", Attr::str("draw.shape-bg"))
            .with_attr(
                "layer",
                layer("page-layers", "layer-background", "background", 0),
            )
            .with_attr(
                "geometry",
                vd(&[
                    ("preset", Attr::str("rect")),
                    ("x", Attr::float(0.0)),
                    ("y", Attr::float(0.0)),
                    ("width", Attr::float(10.0)),
                    ("height", Attr::float(10.0)),
                ]),
            ),
        "draw.shape",
    );
    let _item = b.emit(
        Operation::new("layer.item")
            .with_operand(bg_shape, Type::new("draw.shape"))
            .with_attr("parent_id", Attr::str("layer-background"))
            .with_attr("id", Attr::str("item-bg"))
            .with_attr(
                "binding",
                vd(&[
                    ("element", Attr::str("draw.shape-bg")),
                    ("kind", Attr::str("draw.shape")),
                ]),
            ),
        "layer.item",
    );
    let layers = [
        layer("page-layers", "layer-background", "background", 0),
        layer("page-layers", "layer-annotation", "annotation", 9),
    ];
    for (name, ty) in [
        ("draw.shape", "draw.shape"),
        ("draw.path", "draw.path"),
        ("draw.text", "draw.text"),
        ("draw.image", "draw.image"),
        ("draw.connector", "draw.connector"),
        ("draw.table", "draw.table"),
        ("draw.chart", "draw.chart"),
        ("draw.formula", "draw.formula"),
        ("draw.media", "draw.media"),
        ("draw.group", "draw.group"),
    ] {
        for (i, layer_attr) in layers.iter().enumerate() {
            let mut op = Operation::new(name)
                .with_attr("id", Attr::str(format!("{name}-{i}")))
                .with_attr("layer", layer_attr.clone());
            for (k, v) in required(name) {
                op = op.with_attr(k, v);
            }
            if name == "draw.group" {
                op = op.with_region(vec![]);
            }
            b.emit(op, ty);
        }
    }
    check("draw-layer-attribution", b.module());

    // Negative: layer attribution must be a structured value, not a bare int.
    let bad = Operation::new("draw.shape")
        .with_attr("id", Attr::str("bad"))
        .with_attr("layer", Attr::int(3))
        .with_attr(
            "geometry",
            vd(&[
                ("preset", Attr::str("rect")),
                ("x", Attr::float(0.0)),
                ("y", Attr::float(0.0)),
                ("width", Attr::float(1.0)),
                ("height", Attr::float(1.0)),
            ]),
        )
        .with_result(0, Type::new("draw.shape"));
    let errs =
        verify_module(&Module::new(vec![bad])).expect_err("bare int layer attr must be rejected");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("attribute 'layer' expects")),
        "expected layer attr kind error in {errs:?}"
    );
}

/// Ownership policy for layer references: primitives reference layers by id
/// (weak symbol refs in LayerAttr, no SSA operand edge), layers reference
/// primitives by operand (layer.item use-def). The Module stays a flat arena
/// with one-directional edges and no ownership cycles on the Rust side.
#[test]
fn layer_references_are_id_based() {
    // Schema-level: no draw.* op may consume a layer.* operand type; the only
    // layer -> primitive SSA edge is layer.item.
    for op in schema_gen::OPS {
        if op.dialect == "draw" {
            for port in op.operands {
                for t in port.types {
                    assert!(
                        !t.starts_with("layer."),
                        "{} consumes layer operand type {t}",
                        op.name
                    );
                }
            }
        }
    }
    let item = schema_gen::lookup("layer.item").expect("layer.item in schema");
    assert!(
        item.operands
            .iter()
            .any(|p| p.types.iter().any(|t| t.starts_with("draw."))),
        "layer.item must be the layer->primitive operand edge"
    );

    // Weak-ref integrity: every stack/group id referenced by LayerAttr must
    // resolve to an op id in the same module.
    fn layer_targets(module: &Module) -> Vec<String> {
        let mut out = Vec::new();
        for op in &module.ops {
            if let Some(Attr::Dict(d)) = op.attrs.get("layer") {
                for key in ["stack", "group"] {
                    if let Some(Attr::Str(s)) = d.get(key) {
                        out.push(s.clone());
                    }
                }
            }
        }
        out
    }
    fn op_ids(module: &Module) -> Vec<String> {
        module
            .ops
            .iter()
            .filter_map(|op| match op.attrs.get("id") {
                Some(Attr::Str(s)) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }
    fn dangling_refs(module: &Module) -> Vec<String> {
        let ids = op_ids(module);
        layer_targets(module)
            .into_iter()
            .filter(|t| !ids.contains(t))
            .collect()
    }

    let mut b = B::new();
    let _stack = b.emit(
        Operation::new("layer.stack")
            .with_attr("id", Attr::str("page-layers"))
            .with_attr("stack", vd(&[("order", Attr::str("base"))]))
            .with_region(vec![]),
        "layer.stack",
    );
    let _group = b.emit(
        Operation::new("layer.group")
            .with_attr("id", Attr::str("layer-content"))
            .with_attr("name", Attr::str("Content"))
            .with_region(vec![]),
        "layer.group",
    );
    let _shape = b.emit(
        Operation::new("draw.shape")
            .with_attr("id", Attr::str("shape-1"))
            .with_attr(
                "layer",
                vd(&[
                    ("stack", Attr::str("page-layers")),
                    ("group", Attr::str("layer-content")),
                    ("role", Attr::str("content")),
                ]),
            )
            .with_attr(
                "geometry",
                vd(&[
                    ("preset", Attr::str("rect")),
                    ("x", Attr::float(0.0)),
                    ("y", Attr::float(0.0)),
                    ("width", Attr::float(1.0)),
                    ("height", Attr::float(1.0)),
                ]),
            ),
        "draw.shape",
    );
    let ops = b.ops;
    let module = Module::new(ops.clone());
    verify_module(&module).expect("module verifies");
    assert!(
        dangling_refs(&module).is_empty(),
        "well-formed module must have no dangling layer refs"
    );

    // A dangling layer id is still schema-valid (verifier does no symbol
    // resolution) - the id-integrity check is the layer tree's own contract.
    let dangling = Operation::new("draw.shape")
        .with_attr("id", Attr::str("shape-2"))
        .with_attr(
            "layer",
            vd(&[
                ("stack", Attr::str("page-layers")),
                ("group", Attr::str("layer-missing")),
            ]),
        )
        .with_attr(
            "geometry",
            vd(&[
                ("preset", Attr::str("rect")),
                ("x", Attr::float(0.0)),
                ("y", Attr::float(0.0)),
                ("width", Attr::float(1.0)),
                ("height", Attr::float(1.0)),
            ]),
        )
        .with_result(3, Type::new("draw.shape"));
    let module = Module::new([ops, vec![dangling]].concat());
    verify_module(&module).expect("schema still accepts the shape");
    // The id-integrity check is the layer tree's own contract: it detects the
    // dangling ref that the schema verifier (no symbol resolution) accepts.
    assert_eq!(
        dangling_refs(&module),
        vec!["layer-missing".to_string()],
        "dangling ref must be detectable by id resolution"
    );
}

/// Ownership policy, generalized: container edges (child -> parent) are
/// always id-based weak references (`*_id` string attrs), never SSA operand
/// edges. Relation/data edges (edge tail/head, layout/pipeline sources) stay
/// operands because they are genuine use-def dependencies, not containment.
#[test]
fn child_parent_references_are_id_based() {
    /// Actionable context shared by every diagnostic in this test.
    const POLICY: &str = "ownership policy: child->parent container edges \
must be id-based weak refs (parent_id/owner_id/page_id/document_id), never \
SSA operands; see docs/IR-COVERAGE.md section 8";
    const CONTAINER_PORTS: [&str; 4] = ["parent", "owner", "page", "document"];

    for op in schema_gen::OPS {
        for port in op.operands {
            assert!(
                !CONTAINER_PORTS.contains(&port.name),
                "{}: forbidden container operand '{}' (child->parent must be an \
id attr, expected replacement '{}_id'). {POLICY}",
                op.name,
                port.name,
                port.name
            );
        }
    }
    // The id-based duals exist as optional str attrs on the container ops.
    for (op_name, attr) in [
        ("diagram.page", "document_id"),
        ("diagram.cluster", "page_id"),
        ("diagram.cluster", "parent_id"),
        ("diagram.node", "page_id"),
        ("diagram.node", "parent_id"),
        ("diagram.edge", "page_id"),
        ("diagram.text", "page_id"),
        ("diagram.chart", "page_id"),
        ("diagram.table", "page_id"),
        ("diagram.formula", "page_id"),
        ("diagram.board", "page_id"),
        ("diagram.ui", "page_id"),
        ("layer.stack", "owner_id"),
        ("layer.group", "parent_id"),
        ("layer.item", "parent_id"),
        ("layer.ref", "parent_id"),
        ("layer.order", "parent_id"),
        ("opm.state", "owner_id"),
        ("sysml.feature", "owner_id"),
        ("sysml.port", "owner_id"),
        ("sysml.state", "owner_id"),
        ("sysml.usage", "owner_id"),
        ("opm.opd", "parent_id"),
    ] {
        let info = schema_gen::lookup(op_name)
            .unwrap_or_else(|| panic!("{op_name}: op missing from generated schema ({POLICY})"));
        let a = info
            .attrs
            .iter()
            .find(|a| a.name == attr)
            .unwrap_or_else(|| {
                panic!(
                    "{op_name}: missing id-ref attr '{attr}' - the container edge \
has no id-based dual. {POLICY}"
                )
            });
        assert!(
            a.optional,
            "{op_name}.{attr}: must be OptionalAttr<StrAttr> (optional), \
found optional={}. {POLICY}",
            a.optional
        );
        assert_eq!(
            a.kind, "str",
            "{op_name}.{attr}: must be a StrAttr id reference (kind \"str\"), \
found kind '{}'. {POLICY}",
            a.kind
        );
    }
    // Generalized: every id-reference attr in the whole schema is a string
    // (container edges and relation ids alike).  Whether it is required is
    // per-op semantics (pptx.media.slide_id is required).
    for op in schema_gen::OPS {
        for a in op.attrs {
            if a.name.ends_with("_id") {
                assert_eq!(
                    a.kind, "str",
                    "{}.{}: id references must be StrAttr, found kind='{}'. {POLICY}",
                    op.name, a.name, a.kind
                );
            }
        }
    }
    // Negative: a node still wired to its page by operand is rejected. The
    // schema has no such port, so the verifier rejects via operand arity.
    let page = Operation::new("diagram.page")
        .with_attr("id", Attr::str("page-x"))
        .with_result(0, Type::new("diagram.page"));
    let node = Operation::new("diagram.node")
        .with_operand(0, Type::new("diagram.page"))
        .with_attr("id", Attr::str("n"))
        .with_result(1, Type::new("diagram.node"));
    let errs = verify_module(&Module::new(vec![page, node])).expect_err(
        "diagram.node wired to its page by operand must be rejected - \
container edges are id attrs only",
    );
    assert!(
        errs.iter().any(|e| e
            .message
            .contains("operand count 1 outside schema range 0..=0")),
        "expected the operand-arity rejection for the container edge \
(schema has no such port), got {errs:?}. {POLICY}"
    );
}
