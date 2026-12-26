#![cfg(feature = "text-mermaid")]

use drawing_ir::{
    Attr, FrontendOptions, FrontendRegistry, Module, Operation, TextFrontend, text_to_ir,
    verify_module,
};
use graphviz::frontends::mermaid::{
    MermaidFrontend, parse_mermaid_to_module, register_mermaid_frontend, render_preview_svg,
};
use std::collections::BTreeMap;

fn parse(src: &str) -> Module {
    let module = parse_mermaid_to_module(src)
        .unwrap_or_else(|e| panic!("parse failed for source:\n{src}\nerror: {e}"));
    verify_module(&module).unwrap_or_else(|e| panic!("verify failed: {e:?}"));
    module
}

fn endpoint_id(module: &Module, op: &Operation, index: usize) -> Option<String> {
    let ids = drawing_ir::semantics::value_id_map(module);
    drawing_ir::semantics::edge_endpoint_id(op, index, &ids).map(str::to_string)
}

fn endpoint_id_in(ops: &[Operation], op: &Operation, index: usize) -> Option<String> {
    let mut ids = BTreeMap::new();
    drawing_ir::semantics::collect_value_ids(ops, &mut ids);
    drawing_ir::semantics::edge_endpoint_id(op, index, &ids).map(str::to_string)
}

fn flatten_ops(ops: &[Operation], out: &mut Vec<Operation>) {
    for op in ops {
        out.push(op.clone());
        for region in &op.regions {
            flatten_ops(&region.ops, out);
        }
    }
}

fn all_ops(module: &Module) -> Vec<Operation> {
    let mut out = Vec::new();
    flatten_ops(&module.ops, &mut out);
    out
}

fn ops_named<'a>(ops: &'a [Operation], name: &str) -> Vec<&'a Operation> {
    ops.iter().filter(|op| op.name == name).collect()
}

fn attr_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn attr_dict<'a>(op: &'a Operation, key: &str) -> Option<&'a BTreeMap<String, Attr>> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

fn body_dict<'a>(op: &'a Operation) -> &'a BTreeMap<String, Attr> {
    attr_dict(op, "body").expect("body dict")
}

fn mermaid_dict<'a>(op: &'a Operation) -> &'a BTreeMap<String, Attr> {
    attr_dict(op, "mermaid").expect("mermaid dict")
}

fn doc(module: &Module) -> &Operation {
    assert_eq!(module.ops.len(), 1, "expected single document op");
    let document = &module.ops[0];
    assert_eq!(document.name, "diagram.document");
    assert_eq!(attr_str(document, "kind"), Some("mermaid"));
    assert_eq!(attr_str(document, "source_frontend"), Some("mermaid"));
    let canvas = attr_dict(document, "canvas").expect("document canvas");
    assert_eq!(canvas.get("unit"), Some(&Attr::str("px")));
    assert!(matches!(canvas.get("width"), Some(Attr::Float(_))));
    assert!(matches!(canvas.get("height"), Some(Attr::Float(_))));
    document
}

fn extension_payload(ops: &[Operation]) -> &BTreeMap<String, Attr> {
    let sources = ops_named(ops, "mermaid.source");
    let source = sources.first().expect("mermaid source op");
    attr_dict(source, "source").expect("mermaid source payload")
}

fn feature_op_for<'a>(ops: &'a [Operation], name: &str, target_id: &str) -> &'a Operation {
    ops_named(ops, name)
        .into_iter()
        .find(|op| endpoint_id_in(ops, op, 0).as_deref() == Some(target_id))
        .unwrap_or_else(|| panic!("{name} for {target_id} not found"))
}

fn node_by_label<'a>(ops: &'a [Operation], label: &str) -> Option<&'a Operation> {
    ops_named(ops, "diagram.node")
        .into_iter()
        .find(|op| attr_str(op, "label") == Some(label))
}

const FLOWCHART: &str = r#"flowchart TD
    A[Start] -->|yes| B{Decide}
    B -.-> C([Done])
    subgraph SG [Group]
        D[Inside] --> C
    end
    classDef red fill:#f00
    class A red
    style B fill:#0f0
    linkStyle 0 stroke:#00f
    click A "https://example.test/a"
"#;

#[test]
fn flowchart_semantics_and_directives() {
    let module = parse(FLOWCHART);
    doc(&module);
    let ops = all_ops(&module);
    assert_eq!(doc(&module).regions.len(), 1);
    assert_eq!(ops_named(&ops, "diagram.page").len(), 1);
    let nodes = ops_named(&ops, "diagram.node");
    assert_eq!(nodes.len(), 4);
    let a = node_by_label(&ops, "Start").expect("A label");
    assert_eq!(attr_str(a, "id"), Some("node:A"));
    assert_eq!(attr_str(a, "element_kind"), Some("task"));
    assert!(
        matches!(mermaid_dict(a).get("classes"), Some(Attr::Array(items)) if items.contains(&Attr::str("red")))
    );
    assert!(matches!(mermaid_dict(a).get("click"), Some(Attr::Str(s)) if s.contains("example")));
    let b = node_by_label(&ops, "Decide").expect("B label");
    assert_eq!(attr_str(b, "shape"), Some("rhombus"));
    assert!(matches!(mermaid_dict(b).get("style"), Some(Attr::Str(s)) if s.contains("#0f0")));
    let c = node_by_label(&ops, "Done").expect("C label");
    assert_eq!(attr_str(c, "shape"), Some("stadium"));
    let clusters = ops_named(&ops, "diagram.cluster");
    assert_eq!(clusters.len(), 1);
    assert_eq!(attr_str(clusters[0], "label"), Some("Group"));
    assert_eq!(attr_str(clusters[0], "cluster_kind"), Some("group"));
    let d = node_by_label(&ops, "Inside").expect("D label");
    assert_eq!(attr_str(d, "parent_id"), Some("cluster:SG"));
    let edges = ops_named(&ops, "diagram.edge");
    assert_eq!(edges.len(), 3);
    let ab = edges
        .iter()
        .find(|e| endpoint_id(&module, e, 0).as_deref() == Some("node:A"))
        .expect("A->B");
    assert_eq!(endpoint_id(&module, ab, 1).as_deref(), Some("node:B"));
    assert_eq!(attr_str(ab, "label"), Some("yes"));
    assert_eq!(attr_str(ab, "edge_kind"), Some("directed"));
    assert_eq!(endpoint_id(&module, ab, 0).as_deref(), Some("node:A"));
    assert!(ab.operands.len() == 2);
    let bc = edges
        .iter()
        .find(|e| endpoint_id(&module, e, 0).as_deref() == Some("node:B"))
        .expect("B->C");
    assert_eq!(attr_str(bc, "edge_kind"), Some("directed"));
    assert_eq!(
        mermaid_dict(bc).get("line_style"),
        Some(&Attr::str("dotted"))
    );
    assert!(matches!(
        mermaid_dict(ab).get("style"),
        Some(Attr::Str(s)) if s.contains("#00f")
    ));
    let payload = extension_payload(&ops);
    assert_eq!(payload.get("kind"), Some(&Attr::str("flowchart")));
    assert_eq!(payload.get("direction"), Some(&Attr::str("TD")));
    let directives = match payload.get("attributes") {
        Some(Attr::Array(items)) => items.clone(),
        other => panic!("expected directives list, got {other:?}"),
    };
    assert!(
        directives
            .iter()
            .any(|d| matches!(d, Attr::Str(s) if s.contains("classDef red")))
    );
    assert!(
        payload
            .get("raw_body")
            .and_then(|p| match p {
                Attr::Str(s) => Some(s.as_str()),
                _ => None,
            })
            .is_some_and(|s| s.contains("flowchart TD"))
    );
}

const CLASS: &str = r#"classDiagram
    class Animal {
        +String name
        -int age
        +eat() bool
        <<abstract>>
    }
    class Duck
    Animal <|-- Duck : inherits
    Duck : +swim() void
    <<interface>> Flyable
    Duck ..|> Flyable : implements
    note for Duck "can fly"
    namespace Birds {
        class Swan
    }
"#;

#[test]
fn class_diagram_semantics() {
    let module = parse(CLASS);
    let ops = all_ops(&module);
    let nodes = ops_named(&ops, "diagram.node");
    assert!(nodes.len() >= 4);
    let animal = nodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("Animal"))
        .expect("Animal");
    assert_eq!(attr_str(animal, "element_kind"), Some("class"));
    let fields = match body_dict(animal).get("fields") {
        Some(Attr::Array(items)) => items,
        other => panic!("fields: {other:?}"),
    };
    assert_eq!(fields.len(), 3);
    let members = match animal.attrs.get("member") {
        Some(Attr::Array(items)) => items,
        other => panic!("member: {other:?}"),
    };
    assert_eq!(members.len(), 3);
    assert!(
        matches!(body_dict(animal).get("annotations"), Some(Attr::Array(a)) if a.contains(&Attr::str("abstract")))
    );
    let duck = nodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("Duck"))
        .expect("Duck");
    let duck_fields = match body_dict(duck).get("fields") {
        Some(Attr::Array(items)) => items,
        _ => panic!("duck member field"),
    };
    assert_eq!(duck_fields.len(), 1);
    let flyable = nodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("Flyable"))
        .expect("Flyable");
    assert!(
        matches!(body_dict(flyable).get("annotations"), Some(Attr::Array(a)) if a.contains(&Attr::str("interface")))
    );
    let swan = nodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("Swan"))
        .expect("Swan");
    assert_eq!(attr_str(swan, "parent_id"), Some("cluster:namespace:Birds"));
    assert_eq!(ops_named(&ops, "diagram.cluster").len(), 1);
    let edges = ops_named(&ops, "diagram.edge");
    assert_eq!(edges.len(), 2);
    let inherits = edges
        .iter()
        .find(|e| attr_str(e, "label") == Some("inherits"))
        .expect("inherits");
    assert_eq!(attr_str(inherits, "relation_kind"), Some("generalization"));
    assert_eq!(
        endpoint_id(&module, inherits, 0).as_deref(),
        Some("node:Duck")
    );
    assert_eq!(
        endpoint_id(&module, inherits, 1).as_deref(),
        Some("node:Animal")
    );
    let implements = edges
        .iter()
        .find(|e| attr_str(e, "label") == Some("implements"))
        .expect("implements");
    assert_eq!(attr_str(implements, "relation_kind"), Some("realize"));
    assert_eq!(
        endpoint_id(&module, implements, 0).as_deref(),
        Some("node:Duck")
    );
    assert_eq!(
        endpoint_id(&module, implements, 1).as_deref(),
        Some("node:Flyable")
    );
    let note = nodes
        .iter()
        .find(|n| attr_str(n, "element_kind") == Some("note"))
        .expect("note");
    let note_id = attr_str(note, "id").expect("note id");
    let note_op = feature_op_for(&ops, "mermaid.note", note_id);
    assert_eq!(
        endpoint_id_in(&ops, note_op, 1).as_deref(),
        Some("node:Duck")
    );
    assert!(matches!(
        body_dict(duck).get("cardinality_source"),
        Option::None
    ));
}

const STATE: &str = r#"stateDiagram-v2
    [*] --> Idle
    Idle --> Running : start
    state Running {
        [*] --> Sub
        Sub --> [*]
    }
    Running --> [*]
    state fork_state <<fork>>
    note right of Idle : waiting
    direction LR
"#;

#[test]
fn state_diagram_semantics() {
    let module = parse(STATE);
    let ops = all_ops(&module);
    let clusters = ops_named(&ops, "diagram.cluster");
    assert_eq!(clusters.len(), 1);
    assert_eq!(attr_str(clusters[0], "label"), Some("Running"));
    assert_eq!(attr_str(clusters[0], "cluster_kind"), Some("state"));
    assert_eq!(attr_str(clusters[0], "id"), Some("cluster:state:Running"));
    let nodes = ops_named(&ops, "diagram.node");
    assert!(nodes.iter().any(|n| attr_str(n, "label") == Some("Idle")));
    let sub = nodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("Sub"))
        .expect("Sub");
    assert_eq!(attr_str(sub, "parent_id"), Some("cluster:state:Running"));
    let fork = nodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("fork_state"))
        .expect("fork");
    assert_eq!(attr_str(fork, "shape"), Some("fork"));
    assert!(matches!(mermaid_dict(fork).get("stereotype"), Some(Attr::Str(s)) if s == "fork"));
    let note = nodes
        .iter()
        .find(|n| attr_str(n, "element_kind") == Some("note"))
        .expect("note");
    let note_id = attr_str(note, "id").expect("note id");
    let note_op = feature_op_for(&ops, "mermaid.note", note_id);
    assert_eq!(
        endpoint_id_in(&ops, note_op, 1).as_deref(),
        Some("node:Idle")
    );
    assert!(
        matches!(attr_dict(note_op, "note").and_then(|m| m.get("position")), Some(Attr::Str(p)) if p == "right")
    );
    let edges = ops_named(&ops, "diagram.edge");
    assert_eq!(edges.len(), 5);
    let start = edges
        .iter()
        .find(|e| attr_str(e, "label") == Some("start"))
        .expect("labeled transition");
    assert_eq!(endpoint_id(&module, start, 0).as_deref(), Some("node:Idle"));
    assert_eq!(
        endpoint_id(&module, start, 1).as_deref(),
        Some("node:Running")
    );
    assert!(
        matches!(start.attrs.get("state"), Some(Attr::Dict(m)) if m.get("kind") == Some(&Attr::str("transition")))
    );
    let to_final = edges
        .iter()
        .filter(|e| {
            endpoint_id(&module, e, 1)
                .as_deref()
                .is_some_and(|t| t.contains("final"))
        })
        .count();
    assert_eq!(to_final, 2);
    let payload = extension_payload(&ops);
    assert!(matches!(payload.get("direction"), Some(Attr::Str(s)) if s == "LR"));
}

const SEQUENCE: &str = r#"sequenceDiagram
    autonumber
    participant A as Alice
    actor B as Bob
    A->>+B: Hello
    B-->>-A: Hi
    Note over A,B: shared note
    alt ok
        A-)B: async
    else fail
        B->>A: retry
    end
    activate A
    deactivate A
"#;

#[test]
fn sequence_diagram_semantics() {
    let module = parse(SEQUENCE);
    let ops = all_ops(&module);
    let nodes = ops_named(&ops, "diagram.node");
    let alice = nodes
        .iter()
        .find(|n| attr_str(n, "id") == Some("node:A"))
        .expect("A");
    assert_eq!(attr_str(alice, "label"), Some("Alice"));
    assert_eq!(attr_str(alice, "element_kind"), Some("lifeline"));
    let bob = nodes
        .iter()
        .find(|n| attr_str(n, "id") == Some("node:B"))
        .expect("B");
    assert_eq!(attr_str(bob, "label"), Some("Bob"));
    assert_eq!(attr_str(bob, "element_kind"), Some("actor"));
    let note = nodes
        .iter()
        .find(|n| attr_str(n, "element_kind") == Some("note"))
        .expect("note");
    assert_eq!(attr_str(note, "label"), Some("shared note"));
    let note_id = attr_str(note, "id").expect("note id");
    let note_op = feature_op_for(&ops, "mermaid.note", note_id);
    assert!(
        matches!(attr_dict(note_op, "note").and_then(|m| m.get("position")), Some(Attr::Str(p)) if p == "over")
    );
    assert_eq!(endpoint_id_in(&ops, note_op, 1).as_deref(), Some("node:A"));
    assert_eq!(endpoint_id_in(&ops, note_op, 2).as_deref(), Some("node:B"));
    let clusters = ops_named(&ops, "diagram.cluster");
    assert_eq!(clusters.len(), 1);
    assert_eq!(
        attr_str(clusters[0], "cluster_kind"),
        Some("combined_fragment")
    );
    let fragment = attr_dict(clusters[0], "fragment").expect("fragment attr");
    assert_eq!(fragment.get("kind"), Some(&Attr::str("alt")));
    assert!(
        matches!(fragment.get("guards"), Some(Attr::Array(g)) if g.contains(&Attr::str("ok")) && g.contains(&Attr::str("fail")))
    );
    let edges = ops_named(&ops, "diagram.edge");
    assert_eq!(edges.len(), 4);
    let hello = edges
        .iter()
        .find(|e| attr_str(e, "label") == Some("Hello"))
        .expect("Hello");
    assert_eq!(endpoint_id(&module, hello, 0).as_deref(), Some("node:A"));
    assert_eq!(endpoint_id(&module, hello, 1).as_deref(), Some("node:B"));
    assert_eq!(attr_str(hello, "edge_kind"), Some("message"));
    let seq = attr_dict(hello, "sequence").expect("sequence attr");
    assert_eq!(seq.get("kind"), Some(&Attr::str("message")));
    assert_eq!(seq.get("arrow"), Some(&Attr::str("->>")));
    assert_eq!(seq.get("number"), Some(&Attr::int(0)));
    assert_eq!(seq.get("activation"), Some(&Attr::str("activate")));
    let hi = edges
        .iter()
        .find(|e| attr_str(e, "label") == Some("Hi"))
        .expect("Hi");
    let seq_hi = attr_dict(hi, "sequence").expect("sequence hi");
    assert_eq!(seq_hi.get("kind"), Some(&Attr::str("reply")));
    assert_eq!(seq_hi.get("reply"), Some(&Attr::bool(true)));
    assert_eq!(seq_hi.get("activation"), Some(&Attr::str("deactivate")));
    let async_edge = edges
        .iter()
        .find(|e| attr_str(e, "label") == Some("async"))
        .expect("async");
    assert_eq!(
        attr_dict(async_edge, "sequence").expect("seq").get("kind"),
        Some(&Attr::str("async"))
    );
    let activations = match attr_dict(alice, "sequence").and_then(|seq| seq.get("activation")) {
        Some(Attr::Array(items)) => items,
        other => panic!("alice activations {other:?}"),
    };
    assert!(activations.len() >= 2);
    let ext = ops_named(&ops, "mermaid.source")[0];
    assert!(
        matches!(attr_dict(ext, "source").and_then(|s| s.get("metadata")), Some(Attr::Dict(m)) if m.get("autonumber") == Some(&Attr::bool(true)))
    );
}

const ER: &str = r#"erDiagram
    CUSTOMER {
        string name PK "customer name"
        string custNumber PK
    }
    ORDER {
        int id PK
    }
    CUSTOMER ||--o{ ORDER : places
    CUSTOMER }|..|{ DELIVERY-ADDRESS : receives
"#;

#[test]
fn er_diagram_semantics() {
    let module = parse(ER);
    let ops = all_ops(&module);
    let nodes = ops_named(&ops, "diagram.node");
    assert_eq!(nodes.len(), 3);
    let customer = nodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("CUSTOMER"))
        .expect("CUSTOMER");
    assert_eq!(attr_str(customer, "element_kind"), Some("entity"));
    let entity = attr_dict(customer, "entity").expect("entity attr");
    let attrs = match entity.get("fields") {
        Some(Attr::Array(items)) => items,
        other => panic!("attributes {other:?}"),
    };
    assert_eq!(attrs.len(), 2);
    assert!(
        matches!(&attrs[0], Attr::Dict(m) if m.get("name") == Some(&Attr::str("name")) && m.get("type") == Some(&Attr::str("string")))
    );
    assert!(
        matches!(&attrs[0], Attr::Dict(m) if matches!(m.get("keys"), Some(Attr::Array(k)) if k.contains(&Attr::str("PK"))))
    );
    let edges = ops_named(&ops, "diagram.edge");
    assert_eq!(edges.len(), 2);
    let places = edges
        .iter()
        .find(|e| attr_str(e, "label") == Some("places"))
        .expect("places");
    assert_eq!(attr_str(places, "relation_kind"), Some("association"));
    assert_eq!(
        endpoint_id(&module, places, 0).as_deref(),
        Some("node:CUSTOMER")
    );
    assert_eq!(
        endpoint_id(&module, places, 1).as_deref(),
        Some("node:ORDER")
    );
    let body = body_dict(places);
    assert_eq!(
        body.get("cardinality_from"),
        Some(&Attr::str("exactly_one"))
    );
    assert_eq!(body.get("cardinality_to"), Some(&Attr::str("zero_or_more")));
    assert_eq!(body.get("identifying"), Some(&Attr::bool(true)));
    assert_eq!(attr_str(places, "source_multiplicity"), Some("||"));
    assert_eq!(attr_str(places, "target_multiplicity"), Some("o{"));
    assert_eq!(places.attrs.get("identifying"), Some(&Attr::bool(true)));
    let receives = edges
        .iter()
        .find(|e| attr_str(e, "label") == Some("receives"))
        .expect("receives");
    assert_eq!(attr_str(receives, "relation_kind"), Some("dependency"));
    assert_eq!(
        endpoint_id(&module, receives, 1).as_deref(),
        Some("node:DELIVERY-ADDRESS")
    );
    assert_eq!(
        body_dict(receives).get("identifying"),
        Some(&Attr::bool(false))
    );
}

#[test]
fn pie_gantt_timeline_journey_charts() {
    let pie = parse("pie showData\n    title Pets\n    \"Dogs\" : 386\n    \"Cats\" : 85\n");
    let pie_ops = all_ops(&pie);
    let charts = ops_named(&pie_ops, "diagram.chart");
    assert_eq!(charts.len(), 1);
    assert_eq!(attr_str(charts[0], "chart_kind"), Some("pie"));
    assert_eq!(attr_str(charts[0], "title"), Some("Pets"));
    let chart = attr_dict(charts[0], "chart").expect("chart");
    assert_eq!(chart.get("kind"), Some(&Attr::str("pie")));
    assert!(
        matches!(chart.get("categories"), Some(Attr::Array(c)) if c == &vec![Attr::str("Dogs"), Attr::str("Cats")])
    );
    assert!(matches!(chart.get("slices"), Some(Attr::Array(s)) if s.len() == 2));
    assert_eq!(chart.get("showData"), Some(&Attr::bool(true)));

    let gantt = parse(
        "gantt\n    title Plan\n    dateFormat YYYY-MM-DD\n    section Build\n      Core :done, a1, 2026-01-01, 10d\n      Milestone :milestone, m1, 2026-01-11, 0d\n      Docs :active, 2026-01-12, 5d\n    section Ship\n      Release :crit, r1, 2026-01-17, 1d\n",
    );
    let gops = all_ops(&gantt);
    let gchart = ops_named(&gops, "diagram.chart")[0];
    assert_eq!(attr_str(gchart, "chart_kind"), Some("gantt"));
    assert_eq!(attr_str(gchart, "title"), Some("Plan"));
    let gm = attr_dict(gchart, "chart").expect("gantt chart");
    assert_eq!(gm.get("dateFormat"), Some(&Attr::str("YYYY-MM-DD")));
    assert!(matches!(gm.get("tasks"), Some(Attr::Array(t)) if t.len() == 4));
    assert!(matches!(gm.get("categories"), Some(Attr::Array(c)) if c.len() == 2));
    let tasks = match gm.get("tasks") {
        Some(Attr::Array(t)) => t,
        _ => panic!("tasks"),
    };
    let milestone = tasks
        .iter()
        .find_map(|t| match t {
            Attr::Dict(m) if m.get("label") == Some(&Attr::str("Milestone")) => Some(m),
            _ => None,
        })
        .expect("milestone task");
    assert_eq!(milestone.get("milestone"), Some(&Attr::bool(true)));
    assert_eq!(milestone.get("id"), Some(&Attr::str("m1")));

    let timeline = parse(
        "timeline\n    title History\n    section Early\n      2002 : LinkedIn\n      2004 : Facebook\n             : Google\n    section Later\n      2005 : YouTube\n",
    );
    let tops = all_ops(&timeline);
    let tchart = ops_named(&tops, "diagram.chart")[0];
    assert_eq!(attr_str(tchart, "chart_kind"), Some("timeline"));
    let tm = attr_dict(tchart, "chart").expect("timeline chart");
    assert_eq!(tm.get("kind"), Some(&Attr::str("timeline")));
    assert!(matches!(tm.get("events"), Some(Attr::Array(e)) if e.len() == 4));
    assert!(matches!(tm.get("periods"), Some(Attr::Array(p)) if p.len() == 3));

    let journey = parse(
        "journey\n    title Day\n    section Work\n      Code: 5: Me, Cat\n      Review: 3: Me\n    section Home\n      Rest: 5: Me\n",
    );
    let jops = all_ops(&journey);
    let jchart = ops_named(&jops, "diagram.chart")[0];
    assert_eq!(attr_str(jchart, "chart_kind"), Some("journey"));
    assert_eq!(attr_str(jchart, "title"), Some("Day"));
    let jm = attr_dict(jchart, "chart").expect("journey chart");
    let sections = match jm.get("sections") {
        Some(Attr::Array(s)) => s,
        other => panic!("sections {other:?}"),
    };
    assert_eq!(sections.len(), 2);
    assert!(
        matches!(&sections[0], Attr::Dict(m) if matches!(m.get("tasks"), Some(Attr::Array(t)) if t.len() == 2))
    );
}

#[test]
fn mindmap_gitgraph_requirement_semantics() {
    let mindmap = parse(
        "mindmap\n  root((mindmap))\n    Origins\n      Long history\n      ::icon(fa fa-book)\n    Tools\n      Mermaid\n",
    );
    let mops = all_ops(&mindmap);
    let mnodes = ops_named(&mops, "diagram.node");
    assert_eq!(mnodes.len(), 5);
    let root = mnodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("mindmap"))
        .expect("root");
    assert_eq!(attr_str(root, "shape"), Some("circle"));
    let origins = node_by_label(&mops, "Origins").expect("origins");
    assert!(matches!(mermaid_dict(origins).get("parent"), Some(Attr::Str(s)) if s == "root"));
    let medges = ops_named(&mops, "diagram.edge");
    assert_eq!(medges.len(), 4);
    assert!(
        medges
            .iter()
            .all(|e| attr_str(e, "edge_kind") == Some("hierarchy"))
    );

    let git = parse(
        "gitGraph\n    commit id: \"c1\"\n    branch feature\n    checkout feature\n    commit id: \"f1\" tag: \"v0.1\"\n    checkout main\n    commit id: \"c2\"\n    merge feature id: \"m1\"\n    cherry-pick id: \"f1\"\n",
    );
    let gops = all_ops(&git);
    let gnodes = ops_named(&gops, "diagram.node");
    assert_eq!(gnodes.len(), 5);
    let gclusters = ops_named(&gops, "diagram.cluster");
    assert_eq!(gclusters.len(), 2);
    assert!(
        gclusters
            .iter()
            .any(|c| attr_str(c, "label") == Some("feature"))
    );
    let merge_edge = ops_named(&gops, "diagram.edge")
        .into_iter()
        .find(|e| attr_str(e, "edge_kind") == Some("merge"))
        .expect("merge edge");
    assert!(attr_str(merge_edge, "label").is_some_and(|l| l.contains("feature")));
    let gitgraph_ops = ops_named(&gops, "mermaid.gitgraph");
    assert!(gitgraph_ops.iter().any(|op| matches!(attr_dict(op, "gitgraph").and_then(|m| m.get("kind")), Some(Attr::Str(k)) if k == "merge")));
    assert!(gitgraph_ops.iter().any(|op| matches!(attr_dict(op, "gitgraph").and_then(|m| m.get("kind")), Some(Attr::Str(k)) if k == "cherry-pick")));
    assert!(
        gitgraph_ops
            .iter()
            .all(|op| endpoint_id_in(&gops, op, 0).is_some())
    );

    let req = parse(
        "requirementDiagram\n    requirement test_req {\n      id: 1\n      text: the test text.\n      risk: high\n      verifymethod: test\n    }\n    element test_entity {\n      type: simulation\n    }\n    test_entity - verifies -> test_req\n",
    );
    let rops = all_ops(&req);
    let rnodes = ops_named(&rops, "diagram.node");
    assert_eq!(rnodes.len(), 2);
    let requirement = rnodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("test_req"))
        .expect("req");
    assert_eq!(attr_str(requirement, "element_kind"), Some("requirement"));
    let req_id = attr_str(requirement, "id").expect("requirement id");
    let req_op = feature_op_for(&rops, "mermaid.requirement", req_id);
    assert!(
        matches!(attr_dict(req_op, "requirement"), Some(m) if m.get("risk") == Some(&Attr::str("high")) && m.get("verifyMethod") == Some(&Attr::str("test")))
    );
    let element = rnodes
        .iter()
        .find(|n| attr_str(n, "label") == Some("test_entity"))
        .expect("element");
    assert_eq!(attr_str(element, "element_kind"), Some("element"));
    let redges = ops_named(&rops, "diagram.edge");
    assert_eq!(redges.len(), 1);
    assert_eq!(
        endpoint_id_in(&rops, redges[0], 0).as_deref(),
        Some("node:test_entity")
    );
    assert_eq!(
        endpoint_id_in(&rops, redges[0], 1).as_deref(),
        Some("node:test_req")
    );
    assert_eq!(attr_str(redges[0], "relation_kind"), Some("verifies"));
}

const ALL_23: &[(&str, &str)] = &[
    ("flowchart", FLOWCHART),
    ("classDiagram", CLASS),
    ("stateDiagram", STATE),
    ("sequenceDiagram", SEQUENCE),
    ("erDiagram", ER),
    ("pie", "pie\n  \"A\" : 1\n  \"B\" : 2\n"),
    (
        "gantt",
        "gantt\n  title T\n  section S\n  Task :done, a1, 2026-01-01, 2d\n",
    ),
    ("timeline", "timeline\n  title T\n  2020 : Event\n"),
    ("mindmap", "mindmap\n  root((Root))\n    Child\n"),
    (
        "journey",
        "journey\n  title J\n  section S\n  Task: 5: Me\n",
    ),
    (
        "gitGraph",
        "gitGraph\n  commit\n  branch dev\n  checkout dev\n  commit\n",
    ),
    (
        "requirementDiagram",
        "requirementDiagram\n  requirement r1 {\n    id: 1\n    text: hi\n  }\n  element e1 {\n    type: simulation\n  }\n  e1 - verifies -> r1\n",
    ),
    (
        "C4Context",
        "C4Context\n  title C4\n  Person(u, \"User\", \"A user\")\n  System(s, \"System\", \"A system\")\n  Rel(u, s, \"Uses\")\n",
    ),
    ("sankey-beta", "sankey-beta\nA,B,10\nB,C,5\n"),
    (
        "quadrantChart",
        "quadrantChart\n  title Q\n  x-axis Low --> High\n  y-axis Low --> High\n  quadrant-1 Expand\n  quadrant-2 Promote\n  quadrant-3 Re-evaluate\n  quadrant-4 Improve\n  Point A: [0.3, 0.6]\n",
    ),
    (
        "zenuml",
        "zenuml\n  title Z\n  Alice -> Bob: Hello\n  Bob --> Alice: Hi\n",
    ),
    (
        "block-beta",
        "block-beta\n  columns 2\n  A[\"A\"] B[\"B\"]\n  A --> B\n",
    ),
    (
        "packet-beta",
        "packet-beta\n  title TCP\n  0-15: \"Source Port\"\n  16-31: \"Destination Port\"\n",
    ),
    (
        "kanban",
        "kanban\n  Todo[Todo]\n    t1[Task one]\n  Done[Done]\n    t2[Task two]\n",
    ),
    (
        "architecture-beta",
        "architecture-beta\n  group api(cloud)[API]\n  service db(database)[DB] in api\n  service srv(server)[Server] in api\n  db:R -- L:srv\n",
    ),
    (
        "radar-beta",
        "radar-beta\n  title R\n  axis a[\"A\"], b[\"B\"]\n  curve c1[\"Curve 1\"]{1,2}\n  max 10\n",
    ),
    (
        "treemap-beta",
        "treemap-beta\n  \"Root\"\n    \"A\": 10\n    \"B\": 20\n",
    ),
    (
        "xychart-beta",
        "xychart-beta\n  title X\n  x-axis [jan, feb]\n  y-axis \"Sales\" 0 --> 100\n  bar [10, 20]\n  line [15, 25]\n",
    ),
];

#[test]
fn all_23_kinds_parse_to_verified_ir() {
    assert_eq!(ALL_23.len(), 23);
    for (name, source) in ALL_23 {
        let module = parse(source);
        let document = doc(&module);
        assert_eq!(document.regions.len(), 1, "{name}");
        let ops = all_ops(&module);
        assert_eq!(ops_named(&ops, "diagram.page").len(), 1, "{name}");
        let payload = extension_payload(&ops);
        let expected_token = match *name {
            "classDiagram" => "class",
            "stateDiagram" => "state",
            "sequenceDiagram" => "sequence",
            "erDiagram" => "er",
            "requirementDiagram" => "requirement",
            "gitGraph" => "gitgraph",
            "C4Context" => "c4",
            "sankey-beta" => "sankey",
            "quadrantChart" => "quadrant",
            "block-beta" => "block",
            "packet-beta" => "packet",
            "architecture-beta" => "architecture",
            "radar-beta" => "radar",
            "treemap-beta" => "treemap",
            "xychart-beta" => "xychart",
            other => other,
        };
        assert_eq!(
            payload.get("kind"),
            Some(&Attr::str(expected_token)),
            "{name}: extension kind"
        );
        assert!(
            payload
                .get("raw_body")
                .is_some_and(|p| matches!(p, Attr::Str(_))),
            "{name}: raw payload"
        );
    }
}

#[test]
fn deterministic_ir_and_registry_aliases_and_fences() {
    let first = parse(FLOWCHART);
    let second = parse(FLOWCHART);
    assert_eq!(first, second, "flowchart determinism");
    let seq1 = parse(SEQUENCE);
    let seq2 = MermaidFrontend
        .parse(
            SEQUENCE,
            &FrontendOptions {
                deterministic: true,
                strict: true,
            },
        )
        .expect("direct trait parse");
    assert_eq!(seq1, seq2);
    let relaxed = MermaidFrontend
        .parse(
            SEQUENCE,
            &FrontendOptions {
                deterministic: false,
                strict: false,
            },
        )
        .expect("relaxed parse");
    assert_eq!(seq1, relaxed);

    let mut registry = FrontendRegistry::new();
    register_mermaid_frontend(&mut registry).expect("register mermaid");
    assert_eq!(registry.canonical_ids(), vec!["mermaid"]);
    for name in ["mermaid", "Mermaid", " MMD ", "mmd"] {
        let resolved = registry.resolve(name).expect("resolve alias");
        assert_eq!(resolved.id(), "mermaid");
        let module = text_to_ir(&registry, name, FLOWCHART).expect("parse through registry");
        verify_module(&module).expect("registry verified");
    }
    let dup = registry.register(Box::new(MermaidFrontend));
    assert!(dup.is_err(), "duplicate registration must fail");

    let fenced = format!("```mermaid\n{FLOWCHART}```\n");
    let fenced_mod = parse(&fenced);
    let fenced_ops = all_ops(&fenced_mod);
    assert_eq!(ops_named(&fenced_ops, "diagram.node").len(), 4);
    assert_eq!(ops_named(&fenced_ops, "diagram.edge").len(), 3);
    assert_eq!(
        ops_named(&all_ops(&parse(FLOWCHART)), "diagram.node").len(),
        4
    );
    let alias_fence = "~~~mmd\ngraph LR\n  X --> Y\n~~~\n";
    let alias_mod = parse(alias_fence);
    let alias_ops = all_ops(&alias_mod);
    assert_eq!(ops_named(&alias_ops, "diagram.node").len(), 2);
    assert_eq!(ops_named(&alias_ops, "diagram.edge").len(), 1);

    let with_frontmatter = "---\ntitle: Demo\n---\nflowchart LR\n  A --> B\n";
    let fm_mod = parse(with_frontmatter);
    assert_eq!(ops_named(&all_ops(&fm_mod), "diagram.edge").len(), 1);
}

#[test]
fn syntax_errors_carry_line_and_column_spans() {
    let err = parse_mermaid_to_module("bogus\nA --> B").expect_err("unknown header");
    let span = err.span.expect("span");
    assert_eq!((span.line, span.column), (1, 1));
    assert!(err.message.contains("unrecognized Mermaid diagram header"));

    let err = parse_mermaid_to_module("flowchart TD\n  A[broken").expect_err("bad shape");
    let span = err.span.expect("span");
    assert_eq!(span.line, 2);
    assert_eq!(span.column, 4);
    assert!(err.message.contains("unterminated node shape"));

    let err = parse_mermaid_to_module("flowchart TD\nA --> |oops B").expect_err("edge label");
    let span = err.span.expect("span");
    assert_eq!(span.line, 2);
    assert!(span.column >= 1);

    let err = parse_mermaid_to_module("flowchart TD\nsubgraph S\nA --> B").expect_err("subgraph");
    let span = err.span.expect("span");
    assert_eq!((span.line, span.column), (2, 1));
    assert!(err.message.contains("unclosed subgraph"));

    let err = parse_mermaid_to_module("pie\n  \"x\" : nope").expect_err("pie value");
    let span = err.span.expect("span");
    assert_eq!(span.line, 2);
    assert_eq!(span.column, 8);
    assert!(err.message.contains("invalid pie value"));

    let err = parse_mermaid_to_module("sequenceDiagram\nA->>: hi").expect_err("sequence msg");
    let span = err.span.expect("span");
    assert_eq!(span.line, 2);
    assert!(
        err.message
            .contains("unrecognized sequenceDiagram statement")
    );

    let err = parse_mermaid_to_module("classDiagram\nclass A {\n  +x").expect_err("class block");
    let span = err.span.expect("span");
    assert_eq!((span.line, span.column), (2, 1));
    assert!(err.message.contains("unclosed class body"));

    let err =
        parse_mermaid_to_module("```mermaid\nflowchart TD\nA[bad\n```").expect_err("fenced span");
    let span = err.span.expect("span");
    assert_eq!(span.line, 3);
    assert_eq!(span.column, 2);

    let err = parse_mermaid_to_module("```python\nprint(1)\n```").expect_err("bad fence");
    let span = err.span.expect("span");
    assert_eq!(span.line, 1);
    assert!(err.message.contains("unsupported code fence language"));

    let err = parse_mermaid_to_module("").expect_err("empty input");
    let span = err.span.expect("span");
    assert_eq!((span.line, span.column), (1, 1));
}

#[test]
fn shared_svg_preview_path_for_flowchart_and_sequence() {
    let flowchart = parse(FLOWCHART);
    let svg = render_preview_svg(&flowchart).expect("flowchart preview svg");
    assert!(svg.contains("<svg"));
    assert!(svg.contains("http://www.w3.org/2000/svg"));
    assert!(svg.contains("draw-scene"));
    assert!(svg.contains("draw-shape"));
    assert!(svg.contains("draw-path") || svg.contains("draw-connector"));
    assert!(svg.contains("Start"));
    assert!(svg.ends_with("</svg>\n"));

    let sequence = parse(SEQUENCE);
    let svg = render_preview_svg(&sequence).expect("sequence preview svg");
    assert!(svg.contains("draw-scene"));
    assert!(svg.contains("Alice"));
    assert!(svg.contains("Bob"));
    assert!(svg.contains("draw-text"));

    let chart_only = parse("pie\n  \"A\" : 1\n  \"B\" : 2\n");
    let svg = render_preview_svg(&chart_only).expect("chart-only shared lowering svg");
    assert!(svg.contains("<svg"));
    assert!(svg.contains("A"));
}

#[test]
fn extended_kinds_semantic_details() {
    let c4 = parse(
        "C4Context\n  title Banking\n  Person(customer, \"Customer\", \"A user\")\n  System_Boundary(bank, \"Bank\") {\n    Container(web, \"Web App\", \"Java\", \"Delivers\")\n  }\n  Rel(customer, web, \"Uses\", \"HTTPS\")\n",
    );
    let c4ops = all_ops(&c4);
    let c4nodes = ops_named(&c4ops, "diagram.node");
    let customer = c4nodes
        .iter()
        .find(|n| attr_str(n, "id") == Some("node:customer"))
        .expect("customer");
    assert_eq!(attr_str(customer, "element_kind"), Some("actor"));
    let customer_id = attr_str(customer, "id").expect("customer id");
    let customer_arch = feature_op_for(&c4ops, "mermaid.architecture", customer_id);
    assert_eq!(
        attr_dict(customer_arch, "architecture").and_then(|m| m.get("c4_type")),
        Some(&Attr::str("Person"))
    );
    let web = c4nodes
        .iter()
        .find(|n| attr_str(n, "id") == Some("node:web"))
        .expect("web");
    assert_eq!(attr_str(web, "parent_id"), Some("cluster:bank"));
    let c4clusters = ops_named(&c4ops, "diagram.cluster");
    assert_eq!(c4clusters.len(), 1);
    assert_eq!(attr_str(c4clusters[0], "cluster_kind"), Some("container"));
    let c4edges = ops_named(&c4ops, "diagram.edge");
    assert_eq!(c4edges.len(), 1);
    assert_eq!(
        endpoint_id_in(&c4ops, c4edges[0], 0).as_deref(),
        Some("node:customer")
    );
    assert_eq!(
        endpoint_id_in(&c4ops, c4edges[0], 1).as_deref(),
        Some("node:web")
    );
    assert_eq!(attr_str(c4edges[0], "label"), Some("Uses"));

    let sankey = parse("sankey-beta\nA,B,10\nB,C,5\n");
    let sops = all_ops(&sankey);
    assert_eq!(ops_named(&sops, "diagram.node").len(), 3);
    assert_eq!(ops_named(&sops, "diagram.edge").len(), 2);
    let schart = ops_named(&sops, "diagram.chart")[0];
    assert_eq!(attr_str(schart, "chart_kind"), Some("sankey"));
    assert!(
        matches!(attr_dict(schart, "chart").and_then(|m| m.get("flows")), Some(Attr::Array(f)) if f.len() == 2)
    );

    let quadrant = parse(
        "quadrantChart\n  title Reach\n  x-axis Low --> High\n  y-axis Low --> High\n  quadrant-1 Expand\n  quadrant-2 Promote\n  quadrant-3 Re-evaluate\n  quadrant-4 Improve\n  Campaign A: [0.3, 0.6]\n",
    );
    let qops = all_ops(&quadrant);
    let qchart = attr_dict(ops_named(&qops, "diagram.chart")[0], "chart").expect("quadrant chart");
    assert!(matches!(qchart.get("points"), Some(Attr::Array(p)) if p.len() == 1));
    assert!(matches!(qchart.get("quadrants"), Some(Attr::Dict(d)) if d.len() == 4));

    let block = parse(
        "block-beta\n  columns 2\n  A[\"A\"] B[\"B\"]\n  block:grp\n    C[\"C\"]\n  end\n  A --> C\n",
    );
    let bops = all_ops(&block);
    let bclusters = ops_named(&bops, "diagram.cluster");
    assert_eq!(bclusters.len(), 1);
    assert_eq!(attr_str(bclusters[0], "id"), Some("cluster:block:grp"));
    let cn = node_by_label(&bops, "C").expect("C");
    assert_eq!(attr_str(cn, "parent_id"), Some("cluster:block:grp"));
    assert_eq!(ops_named(&bops, "diagram.edge").len(), 1);
    assert_eq!(
        attr_dict(ops_named(&bops, "mermaid.source")[0], "source").and_then(|s| s.get("metadata")),
        Some(&Attr::Dict(BTreeMap::from([(
            "columns".to_string(),
            Attr::int(2)
        )])))
    );

    let packet = parse("packet-beta\n  title TCP\n  0-7: \"Type\"\n  8-15: \"Flags\"\n");
    let pops = all_ops(&packet);
    let pnode = ops_named(&pops, "diagram.node")[0];
    let pnode_id = attr_str(pnode, "id").expect("packet node id");
    let packet_op = feature_op_for(&pops, "mermaid.packet", pnode_id);
    let packet_attr = attr_dict(packet_op, "packet").expect("packet attr");
    assert_eq!(packet_attr.get("bits"), Some(&Attr::int(16)));
    assert!(matches!(packet_attr.get("fields"), Some(Attr::Array(f)) if f.len() == 2));

    let kanban = parse("kanban\n  Todo[Todo]\n    t1[Task one]\n  Done[Done]\n    t2[Task two]\n");
    let kops = all_ops(&kanban);
    let kclusters = ops_named(&kops, "diagram.cluster");
    assert_eq!(kclusters.len(), 2);
    let task = kops
        .iter()
        .find(|op| op.name == "diagram.node" && attr_str(op, "id") == Some("node:t1"))
        .expect("task t1");
    assert_eq!(attr_str(task, "parent_id"), Some("cluster:column-0"));

    let arch = parse(
        "architecture-beta\n  group api(cloud)[API]\n  service db(database)[DB] in api\n  service srv(server)[Server] in api\n  db:R -- L:srv\n",
    );
    let aops = all_ops(&arch);
    let aclusters = ops_named(&aops, "diagram.cluster");
    assert_eq!(aclusters.len(), 1);
    assert_eq!(attr_str(aclusters[0], "label"), Some("API"));
    let anodes = ops_named(&aops, "diagram.node");
    assert_eq!(anodes.len(), 2);
    let adb = anodes
        .iter()
        .find(|n| attr_str(n, "id") == Some("node:db"))
        .expect("db");
    assert_eq!(attr_str(adb, "parent_id"), Some("cluster:arch-group:api"));
    let adb_id = attr_str(adb, "id").expect("db id");
    let adb_arch = feature_op_for(&aops, "mermaid.architecture", adb_id);
    assert_eq!(
        endpoint_id_in(&aops, adb_arch, 1).as_deref(),
        Some("cluster:arch-group:api")
    );
    let aedge = ops_named(&aops, "diagram.edge")[0];
    assert_eq!(endpoint_id_in(&aops, aedge, 0).as_deref(), Some("node:db"));
    assert_eq!(endpoint_id_in(&aops, aedge, 1).as_deref(), Some("node:srv"));
    assert_eq!(attr_str(aedge, "source_port"), Some("R"));
    assert_eq!(attr_str(aedge, "target_port"), Some("L"));

    let radar = parse(
        "radar-beta\n  title R\n  axis a[\"A\"], b[\"B\"]\n  curve c1[\"Curve 1\"]{1,2}\n  max 10\n",
    );
    let rops = all_ops(&radar);
    let rchart = attr_dict(ops_named(&rops, "diagram.chart")[0], "chart").expect("radar chart");
    assert_eq!(rchart.get("max"), Some(&Attr::float(10.0)));
    assert!(matches!(rchart.get("series"), Some(Attr::Array(s)) if s.len() == 1));
    assert!(matches!(rchart.get("categories"), Some(Attr::Array(c)) if c.len() == 2));

    let treemap = parse("treemap-beta\n  \"Root\"\n    \"A\": 10\n    \"B\": 20\n");
    let tops = all_ops(&treemap);
    let tchart = attr_dict(ops_named(&tops, "diagram.chart")[0], "chart").expect("treemap chart");
    assert!(matches!(tchart.get("nodes"), Some(Attr::Array(n)) if n.len() == 3));

    let xy = parse(
        "xychart-beta\n  title X\n  x-axis [jan, feb]\n  y-axis \"Sales\" 0 --> 100\n  bar [10, 20]\n  line [15, 25]\n",
    );
    let xops = all_ops(&xy);
    let xchart = attr_dict(ops_named(&xops, "diagram.chart")[0], "chart").expect("xy chart");
    assert!(matches!(xchart.get("series"), Some(Attr::Array(s)) if s.len() == 2));
    assert!(matches!(xchart.get("categories"), Some(Attr::Array(c)) if c.len() == 2));

    let zen = parse("zenuml\n  title Z\n  Alice -> Bob: Hello\n");
    let zops = all_ops(&zen);
    assert_eq!(ops_named(&zops, "diagram.node").len(), 2);
    assert_eq!(ops_named(&zops, "diagram.edge").len(), 1);
}

#[test]
fn generated_header_parser_drives_classification_and_preserves_rest() {
    use graphviz::mermaid_syntax::{header_keywords, parse_header};

    assert_eq!(header_keywords().len(), 35);
    let module = parse("  FLOWCHART LR\n  A --> B\n");
    let ops = all_ops(&module);
    let payload = extension_payload(&ops);
    assert_eq!(payload.get("kind"), Some(&Attr::str("flowchart")));
    assert_eq!(payload.get("header_rest"), Some(&Attr::str("LR")));
    assert_eq!(ops_named(&ops, "diagram.edge").len(), 1);

    let parsed = parse_header("C4Container title Banking").expect("generated header parse");
    assert_eq!(parsed.keyword_rule, "C4");
    assert_eq!(parsed.rest, "title Banking");

    for bad in ["bogus", "flowchartX TD", "classDiagramFoo"] {
        let err = parse_mermaid_to_module(&format!("{bad}\nA --> B"))
            .expect_err("unsupported header must fail with a span");
        let span = err.span.expect("header error span");
        assert_eq!((span.line, span.column), (1, 1), "{bad}");
        assert!(
            err.message.contains("unrecognized Mermaid diagram header"),
            "{bad}: {}",
            err.message
        );
    }
    let err = parse_header("flowchartX TD").expect_err("mutated header fails generated parser");
    assert_eq!(err.column, 1);
    assert!(!err.expected.is_empty());
}

#[test]
fn extended_headers_multiline_quotes_and_diagrams_parse() {
    for src in [
        "venn-beta\n  title Skills\n  set Frontend[\"Frontend\"]\n    text \"React\"\n  set Backend\n  union Frontend, Backend[\"Fullstack\"]\n  style Frontend fill:#ff6b6b\n",
        "ishikawa-beta\n  Problem\n    Cause\n      Subcause\n",
        "wardley-beta\ntitle Map\ncomponent Cup of Tea [0.79, 0.61] label [19, -4]\nCup of Tea -> Cup\nevolve Cup 0.6\nnote \"note\" [0.2, 0.3]\n",
        "classDiagram\n  note \"line one\nline two\"\n  class `Du\nck` {\n    +String beak\n  }\n",
        "flowchart LR\n  a[\"multi\nline\"] -.retry lane.-> b\n",
        "block-beta\n  columns 2\n  A[\"One\"]:2 B[\"Two\"]\n  C<[\"Arrow\"]>(right)\n",
        "erDiagram\n  CUSTOMER ||--o{ 1 : places\n  c[CUSTOMER]\n  EMPLOYEE { bool officer }\n",
        "radar-beta\n  axis A, B\n  curve C1 {A 1, B: 2, zz}\n",
        "xychart-beta\n  x-axis 0 --> 2\n  bar \"S\" [1, 0, 1]\n",
        "treemap-beta\n  \"Root\"\n    \"A\": 30:::red\n",
    ] {
        let module =
            parse_mermaid_to_module(src).unwrap_or_else(|e| panic!("parse failed for {src}: {e}"));
        assert!(matches!(
            module.ops.first().map(|o| o.name.as_str()),
            Some("diagram.document")
        ));
    }
}

#[test]
fn sequence_materializer_uses_reference_actor_geometry() {
    let svg = render_preview_svg(&parse(
        "sequenceDiagram\n  participant Alice\n  participant Bob\n  Alice->>Bob: Hello Bob\n  Bob-->>Alice: Hi Alice\n",
    ))
    .expect("sequence svg");
    assert!(svg.contains("width=\"450\""), "{svg}");
    assert!(svg.contains("height=\"259\""), "{svg}");
    assert_eq!(svg.matches("seq-actor-top-label-").count(), 2, "{svg}");
    assert_eq!(svg.matches("seq-actor-bottom-label-").count(), 2, "{svg}");
    assert_eq!(svg.matches("seq-actor-line-").count(), 2, "{svg}");
    assert!(svg.contains("id=\"seq-message-0\""), "{svg}");
    assert!(svg.contains("id=\"seq-message-1\""), "{svg}");
    assert!(svg.contains("auto-start-reverse"), "{svg}");
}

#[test]
fn sequence_with_notes_uses_note_geometry() {
    let svg = render_preview_svg(&parse(
        "sequenceDiagram\n  participant A\n  participant B\n  Note over A: hi\n  A->>B: go\n",
    ))
    .expect("sequence svg");
    assert!(svg.contains("seq-actor-top-"), "{svg}");
    assert!(svg.contains("id=\"seq-note-0\""), "{svg}");
    assert!(svg.contains("width=\"150\" height=\"37\""), "{svg}");
}
