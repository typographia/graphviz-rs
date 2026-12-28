#![cfg(feature = "text-plantuml")]
//! Regression tests for the opt-in PlantUML text2ir frontend (G-T2I-05).

use drawing_ir::{
    Attr, FrontendOptions, FrontendRegistry, Module, Operation, TextFrontend, decode_bitcode,
    encode_bitcode, parse_generic, print_generic, semantic_hash, verify_module,
};
use graphviz::frontends::plantuml::{
    FRONTEND_ALIASES, FRONTEND_DIALECT, FRONTEND_ID, PLANTUML_KINDS, PlantUmlFrontend,
    materialize_draw_module, parse_and_render_svg, parse_plantuml_to_module, register_plantuml,
    render_diagram_module_svg,
};
use std::collections::BTreeMap;

fn parse_ok(src: &str) -> Module {
    match parse_plantuml_to_module(src) {
        Ok(module) => {
            verify_module(&module).unwrap_or_else(|e| panic!("IR must verify: {e:?}"));
            module
        }
        Err(err) => panic!("PlantUML parse failed: {err}"),
    }
}

fn endpoint_id(module: &Module, op: &Operation, index: usize) -> Option<String> {
    let ids = drawing_ir::semantics::value_id_map(module);
    drawing_ir::semantics::edge_endpoint_id(op, index, &ids).map(str::to_string)
}

fn document(module: &Module) -> &Operation {
    module
        .ops
        .iter()
        .find(|op| op.name == "diagram.document")
        .expect("diagram.document root")
}

fn body_ops(module: &Module) -> &[Operation] {
    document(module)
        .regions
        .first()
        .expect("document body region")
        .ops
        .as_slice()
}

fn named<'a>(module: &'a Module, name: &str) -> Vec<&'a Operation> {
    body_ops(module)
        .iter()
        .filter(|op| op.name == name)
        .collect()
}

fn op_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn extension_kind<'a>(op: &'a Operation) -> Option<&'a str> {
    match op.attrs.get("extension") {
        Some(Attr::Dict(map)) => match map.get("kind") {
            Some(Attr::Str(kind)) => Some(kind.as_str()),
            _ => None,
        },
        _ => None,
    }
}

fn op_body<'a>(op: &'a Operation) -> &'a BTreeMap<String, Attr> {
    match op.attrs.get("body") {
        Some(Attr::Dict(map)) => map,
        _ => panic!("{} missing body dict", op.name),
    }
}

fn sem_dict<'a>(op: &'a Operation, key: &str) -> &'a BTreeMap<String, Attr> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => map,
        other => panic!("{} missing semantic dict '{key}': {other:?}", op.name),
    }
}

fn find_label<'a>(module: &'a Module, label: &str) -> &'a Operation {
    body_ops(module)
        .iter()
        .find(|op| op.name == "diagram.node" && op_str(op, "label") == Some(label))
        .unwrap_or_else(|| panic!("node with label '{label}' not found"))
}

fn node_id<'a>(module: &'a Module, label: &str) -> &'a str {
    op_str(find_label(module, label), "id").expect("node id")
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

#[test]
fn registry_id_aliases_dialect_and_duplicate_rejection() {
    let mut reg = FrontendRegistry::new();
    register_plantuml(&mut reg).expect("register plantuml");
    for name in ["plantuml", "PlantUML", " PUML ", "puml"] {
        let frontend = reg
            .resolve(name)
            .unwrap_or_else(|| panic!("resolve {name}"));
        assert_eq!(frontend.id(), FRONTEND_ID);
        assert_eq!(frontend.id(), "plantuml");
        assert_eq!(frontend.dialect(), FRONTEND_DIALECT);
        assert_eq!(frontend.dialect(), "diagram");
        assert_eq!(frontend.aliases(), FRONTEND_ALIASES);
        assert!(frontend.aliases().contains(&"puml"));
    }
    let err = register_plantuml(&mut reg).expect_err("duplicate registration");
    assert_eq!(err.frontend, "plantuml");
    assert!(
        err.message.contains("already registered"),
        "{}",
        err.message
    );
    assert_eq!(reg.len(), 1);

    let direct = PlantUmlFrontend;
    assert_eq!(direct.id(), "plantuml");
    let module = reg
        .parse(
            "puml",
            "@startuml\nclass A\n@enduml",
            &FrontendOptions::default(),
        )
        .expect("registry parse through alias");
    verify_module(&module).expect("verified");
    assert_eq!(op_str(document(&module), "kind"), Some("plantuml"));
    assert_eq!(
        op_str(document(&module), "source_frontend"),
        Some("plantuml")
    );
}

#[test]
fn class_diagram_fields_methods_relations_and_inheritance() {
    let src = r#"@startuml
package "Domain" {
  class Animal {
    +name : String
    #age : int
    +speak(msg: String) : void
    {static} +count : int
  }
  class Dog
}
class Cat
Animal <|-- Dog
Animal <|-- Cat : inherits
Dog --> Food : eats
@enduml
"#;
    let module = parse_ok(src);
    let doc = document(&module);
    assert_eq!(op_str(doc, "kind"), Some("plantuml"));
    assert_eq!(op_str(doc, "source_frontend"), Some("plantuml"));
    let page = named(&module, "diagram.page");
    assert_eq!(page.len(), 1);
    assert_eq!(op_str(page[0], "id"), Some("page:0"));
    assert!(matches!(page[0].attrs.get("canvas"), Some(Attr::Dict(_))));
    assert!(matches!(doc.attrs.get("canvas"), Some(Attr::Dict(_))));

    let clusters = named(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 1);
    let domain = clusters[0];
    assert_eq!(op_str(domain, "label"), Some("Domain"));
    assert_eq!(op_str(domain, "cluster_kind"), Some("package"));
    let domain_id = op_str(domain, "id").unwrap().to_string();

    let animal = find_label(&module, "Animal");
    assert_eq!(op_str(animal, "element_kind"), Some("class"));
    assert_eq!(op_str(animal, "parent_id"), Some(domain_id.as_str()));
    let dog = find_label(&module, "Dog");
    assert_eq!(op_str(dog, "parent_id"), Some(domain_id.as_str()));
    assert!(
        body_ops(&module)
            .iter()
            .any(|op| op.name == "diagram.node" && op_str(op, "label") == Some("Cat"))
    );
    assert!(
        body_ops(&module)
            .iter()
            .any(|op| op.name == "diagram.node" && op_str(op, "label") == Some("Food"))
    );

    let members = match animal.attrs.get("member") {
        Some(Attr::Array(items)) => items,
        other => panic!("expected class member array, got {other:?}"),
    };
    assert_eq!(members.len(), 4, "two fields and two methods");
    let mut method_count = 0;
    let mut field_count = 0;
    for member in members {
        let Attr::Dict(map) = member else {
            panic!("member entry is not dict");
        };
        match dict_str(map, "kind") {
            Some("method") => {
                method_count += 1;
                assert_eq!(dict_str(map, "name"), Some("speak"));
                assert_eq!(dict_str(map, "return_type"), Some("void"));
                assert_eq!(dict_str(map, "visibility"), Some("public"));
            }
            Some("field") => {
                field_count += 1;
                if dict_str(map, "name") == Some("count") {
                    assert_eq!(map.get("static"), Some(&Attr::Bool(true)));
                }
            }
            _ => {}
        }
    }
    assert_eq!(field_count, 3);
    assert_eq!(method_count, 1);
    assert_eq!(members.len(), field_count + method_count);

    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 3);
    let gen_edge = edges
        .iter()
        .find(|op| {
            endpoint_id(&module, op, 0).as_deref() == Some(node_id(&module, "Dog"))
                && endpoint_id(&module, op, 1).as_deref() == Some(node_id(&module, "Animal"))
        })
        .expect("Dog -> Animal generalization (arrow points at Animal)");
    assert_eq!(op_str(gen_edge, "relation_kind"), Some("generalization"));
    assert_eq!(op_str(gen_edge, "edge_kind"), Some("directed"));
    let cat_edge = edges
        .iter()
        .find(|op| op_str(gen_edge, "label").is_none() && op_str(op, "label") == Some("inherits"))
        .expect("Cat inheritance labeled edge");
    assert_eq!(op_str(cat_edge, "relation_kind"), Some("generalization"));
    let eats = edges
        .iter()
        .find(|op| op_str(op, "label") == Some("eats"))
        .expect("eats edge");
    assert_eq!(op_str(eats, "relation_kind"), Some("association"));
    assert_eq!(
        endpoint_id(&module, eats, 0).as_deref(),
        Some(node_id(&module, "Dog"))
    );
    assert_eq!(
        endpoint_id(&module, eats, 1).as_deref(),
        Some(node_id(&module, "Food"))
    );
}

#[test]
fn sequence_diagram_participants_messages_activations_notes_and_blocks() {
    let src = r#"@startuml
actor User
participant "API Server" as API
database DB
autonumber
User -> API : GET /users
activate API
API -> DB : query
DB --> API : rows
note right of API : cache miss
alt found
  API --> User : 200 JSON
else missing
  API --> User : 404
end
deactivate API
@enduml
"#;
    let module = parse_ok(src);
    assert_eq!(op_str(document(&module), "kind"), Some("plantuml"));
    let user = find_label(&module, "User");
    assert_eq!(op_str(user, "element_kind"), Some("actor"));
    let api = find_label(&module, "API Server");
    assert_eq!(op_str(api, "element_kind"), Some("lifeline"));
    assert_eq!(op_str(api, "label"), Some("API Server"));
    let db = find_label(&module, "DB");
    assert_eq!(op_str(db, "element_kind"), Some("database"));
    let seq_db = sem_dict(db, "sequence");
    assert_eq!(dict_str(seq_db, "kind"), Some("participant"));
    assert_eq!(dict_str(seq_db, "participant"), Some("database"));

    let events = dict_array(sem_dict(api, "sequence"), "activation");
    let actions: Vec<&str> = events
        .iter()
        .map(|ev| match ev {
            Attr::Dict(map) => dict_str(map, "action").unwrap_or(""),
            _ => "",
        })
        .collect();
    assert_eq!(actions, vec!["activate", "deactivate"]);

    let note = find_label(&module, "cache miss");
    assert_eq!(op_str(note, "element_kind"), Some("note"));
    let note_id = op_str(note, "id").expect("note id").to_string();
    let note_op = named(&module, "plantuml.note")
        .into_iter()
        .find(|op| endpoint_id(&module, op, 0).as_deref() == Some(note_id.as_str()))
        .expect("plantuml note op");
    let note_data = sem_dict(note_op, "note");
    assert_eq!(dict_str(note_data, "kind"), Some("sequence_note"));
    assert_eq!(dict_str(note_data, "position"), Some("right"));
    let api_id = op_str(api, "id").expect("api id");
    assert_eq!(endpoint_id(&module, note_op, 1).as_deref(), Some(api_id));

    let fragments: Vec<&Operation> = named(&module, "diagram.cluster")
        .into_iter()
        .filter(|op| op_str(op, "cluster_kind") == Some("combined_fragment"))
        .collect();
    assert_eq!(fragments.len(), 1);
    let frag_op = fragments[0];
    assert_eq!(op_str(frag_op, "label"), Some("alt found"));
    let frag = match frag_op.attrs.get("fragment") {
        Some(Attr::Dict(map)) => map,
        other => panic!("missing fragment attr: {other:?}"),
    };
    assert_eq!(dict_str(frag, "kind"), Some("alt"));
    assert_eq!(
        dict_array(frag, "guards"),
        &[Attr::str("found"), Attr::str("missing")]
    );
    assert_eq!(frag.get("operands"), Some(&Attr::Int(2)));
    let frag_id = op_str(frag_op, "id").unwrap();

    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 5);
    let get_users = edges
        .iter()
        .find(|op| op_str(op, "label") == Some("GET /users"))
        .expect("first message");
    let seq = sem_dict(get_users, "sequence");
    assert_eq!(dict_str(seq, "kind"), Some("message"));
    assert_eq!(dict_str(seq, "arrow"), Some("->"));
    assert_eq!(seq.get("number"), Some(&Attr::Int(1)));
    assert_eq!(seq.get("reply"), Some(&Attr::Bool(false)));
    let rows = edges
        .iter()
        .find(|op| op_str(op, "label") == Some("rows"))
        .expect("reply message");
    assert_eq!(
        sem_dict(rows, "sequence").get("reply"),
        Some(&Attr::Bool(true))
    );
    let inside = edges
        .iter()
        .find(|op| op_str(op, "label") == Some("200 JSON"))
        .expect("message inside alt");
    assert_eq!(
        op_body(inside).get("fragment_id"),
        Some(&Attr::str(frag_id))
    );
}

#[test]
fn activity_diagram_actions_branches_loops_and_terminators() {
    let src = r#"@startuml
start
:Collect input;
if (valid?) then (yes)
  :Process;
  while (more?)
    :Step;
  endwhile
else (no)
  :Reject;
endif
stop
@enduml
"#;
    let module = parse_ok(src);
    let start = find_label(&module, "start");
    assert_eq!(dict_str(sem_dict(start, "activity"), "kind"), Some("start"));
    let stop = find_label(&module, "stop");
    assert_eq!(dict_str(sem_dict(stop, "activity"), "kind"), Some("stop"));
    let collect = find_label(&module, "Collect input");
    assert_eq!(
        dict_str(sem_dict(collect, "activity"), "kind"),
        Some("action")
    );
    let process = find_label(&module, "Process");
    assert_eq!(
        dict_str(sem_dict(process, "activity"), "kind"),
        Some("action")
    );
    let step = find_label(&module, "Step");
    assert_eq!(dict_str(sem_dict(step, "activity"), "kind"), Some("action"));
    let reject = find_label(&module, "Reject");
    assert_eq!(
        dict_str(sem_dict(reject, "activity"), "kind"),
        Some("action")
    );

    let decision = body_ops(&module)
        .iter()
        .find(|op| {
            op.name == "diagram.node"
                && dict_str(sem_dict(op, "activity"), "kind") == Some("decision")
        })
        .expect("decision node");
    let act = sem_dict(decision, "activity");
    assert_eq!(dict_str(act, "condition"), Some("valid?"));
    assert_eq!(
        dict_array(act, "branches"),
        &[Attr::str("yes"), Attr::str("no")]
    );
    let loop_node = body_ops(&module)
        .iter()
        .find(|op| {
            op.name == "diagram.node" && dict_str(sem_dict(op, "activity"), "kind") == Some("loop")
        })
        .expect("loop node");
    assert_eq!(
        dict_str(sem_dict(loop_node, "activity"), "condition"),
        Some("more?")
    );

    let edges = named(&module, "diagram.edge");
    assert!(edges.len() >= 7, "expected flow edges, got {}", edges.len());
    for edge in &edges {
        assert_eq!(op_str(edge, "edge_kind"), Some("activity_flow"));
        assert_eq!(dict_str(sem_dict(edge, "activity"), "kind"), Some("flow"));
    }
    assert!(edges.iter().any(|e| op_str(e, "label") == Some("yes")));
    assert!(edges.iter().any(|e| op_str(e, "label") == Some("no")));
    assert!(edges.iter().any(|e| op_str(e, "label") == Some("more?")));

    let legacy = parse_ok("@startuml\n(*) --> \"First Action\"\n\"First Action\" --> (*)\n@enduml");
    assert_eq!(
        op_str(find_label(&legacy, "First Action"), "element_kind"),
        Some("task")
    );
    let legacy_edges = named(&legacy, "diagram.edge");
    assert_eq!(legacy_edges.len(), 2);
    assert!(
        legacy_edges
            .iter()
            .all(|e| op_str(e, "edge_kind") == Some("activity_flow"))
    );
}

#[test]
fn state_diagram_states_composites_transitions_and_specials() {
    let src = r#"@startuml
[*] --> Idle
state Idle
state "Running" as Run {
  state Sub1
  state Sub2
  [*] --> Sub1
  Sub1 --> Sub2 : go
}
Idle --> Run : start
Run --> [*] : finish
@enduml
"#;
    let module = parse_ok(src);
    let idle = find_label(&module, "Idle");
    assert_eq!(op_str(idle, "element_kind"), Some("state"));
    assert_eq!(dict_str(sem_dict(idle, "state"), "kind"), Some("state"));
    let run = find_label(&module, "Running");
    assert_eq!(dict_str(sem_dict(run, "state"), "kind"), Some("composite"));
    let clusters = named(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 1);
    let run_cluster = clusters[0];
    assert_eq!(op_str(run_cluster, "label"), Some("Running"));
    assert_eq!(op_str(run_cluster, "cluster_kind"), Some("state"));
    let cluster_id = op_str(run_cluster, "id").unwrap();
    let sub1 = find_label(&module, "Sub1");
    assert_eq!(op_str(sub1, "parent_id"), Some(cluster_id));

    let initial_count = body_ops(&module)
        .iter()
        .filter(|op| {
            op.name == "diagram.node" && dict_str(sem_dict(op, "state"), "kind") == Some("initial")
        })
        .count();
    let final_count = body_ops(&module)
        .iter()
        .filter(|op| {
            op.name == "diagram.node" && dict_str(sem_dict(op, "state"), "kind") == Some("final")
        })
        .count();
    assert_eq!(initial_count, 2);
    assert_eq!(final_count, 1);

    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 5);
    for edge in &edges {
        assert_eq!(op_str(edge, "edge_kind"), Some("transition"));
        assert_eq!(
            dict_str(sem_dict(edge, "state"), "kind"),
            Some("transition")
        );
    }
    let start_edge = edges
        .iter()
        .find(|e| op_str(e, "label") == Some("start"))
        .expect("Idle -> Run transition");
    assert_eq!(
        endpoint_id(&module, start_edge, 0).as_deref(),
        Some(op_str(idle, "id").unwrap())
    );
    assert_eq!(
        endpoint_id(&module, start_edge, 1).as_deref(),
        Some(op_str(run, "id").unwrap())
    );
    assert_eq!(
        dict_str(sem_dict(start_edge, "state"), "guard"),
        Some("start")
    );
}

#[test]
fn component_deployment_diagram_components_containers_interfaces_and_dependencies() {
    let src = r#"@startuml
node "Web Server" as web {
  component Proxy
  artifact "app.war" as war
}
database "MySQL" as db
interface "REST" as rest
web --> db : jdbc
Proxy ..> rest : exposes
@enduml
"#;
    let module = parse_ok(src);
    let web = find_label(&module, "Web Server");
    assert_eq!(op_str(web, "element_kind"), Some("node"));
    let web_cluster = named(&module, "diagram.cluster")
        .into_iter()
        .find(|op| op_str(op, "label") == Some("Web Server"))
        .expect("web container cluster");
    let cluster_id = op_str(web_cluster, "id").unwrap();
    let proxy = find_label(&module, "Proxy");
    assert_eq!(op_str(proxy, "element_kind"), Some("component"));
    assert_eq!(op_str(proxy, "parent_id"), Some(cluster_id));
    let war = find_label(&module, "app.war");
    assert_eq!(op_str(war, "element_kind"), Some("artifact"));
    assert_eq!(op_str(war, "parent_id"), Some(cluster_id));
    let db = find_label(&module, "MySQL");
    assert_eq!(op_str(db, "element_kind"), Some("database"));
    let rest = find_label(&module, "REST");
    assert_eq!(op_str(rest, "element_kind"), Some("interface"));

    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 2);
    let jdbc = edges
        .iter()
        .find(|e| op_str(e, "label") == Some("jdbc"))
        .unwrap();
    assert_eq!(op_str(jdbc, "relation_kind"), Some("association"));
    assert_eq!(
        endpoint_id(&module, jdbc, 0).as_deref(),
        Some(op_str(web, "id").unwrap())
    );
    assert_eq!(
        endpoint_id(&module, jdbc, 1).as_deref(),
        Some(op_str(db, "id").unwrap())
    );
    let exposes = edges
        .iter()
        .find(|e| op_str(e, "label") == Some("exposes"))
        .unwrap();
    assert_eq!(op_str(exposes, "relation_kind"), Some("dependency"));
    assert_eq!(
        endpoint_id(&module, exposes, 0).as_deref(),
        Some(op_str(proxy, "id").unwrap())
    );
    assert_eq!(
        endpoint_id(&module, exposes, 1).as_deref(),
        Some(op_str(rest, "id").unwrap())
    );
}

#[test]
fn usecase_diagram_actors_usecases_groups_and_include() {
    let src = r#"@startuml
actor Customer
actor Admin
usecase "Login" as UC1
usecase "Manage Users" as UC2
rectangle "Shop" {
  usecase "Browse" as UC3
}
Customer --> UC1
Admin --> UC2
UC1 ..> UC2 : <<include>>
Customer --> UC3
@enduml
"#;
    let module = parse_ok(src);
    let customer = find_label(&module, "Customer");
    assert_eq!(op_str(customer, "element_kind"), Some("actor"));
    let login = find_label(&module, "Login");
    assert_eq!(op_str(login, "element_kind"), Some("usecase"));
    let admin = find_label(&module, "Admin");
    assert!(
        body_ops(&module)
            .iter()
            .any(|op| op.name == "diagram.node" && op_str(op, "label") == Some("Admin"))
    );
    assert_eq!(op_str(admin, "element_kind"), Some("actor"));
    let shop = named(&module, "diagram.cluster")
        .into_iter()
        .find(|op| op_str(op, "label") == Some("Shop"))
        .expect("Shop boundary");
    assert_eq!(op_str(shop, "cluster_kind"), Some("rectangle"));
    let browse = find_label(&module, "Browse");
    assert_eq!(
        op_str(browse, "parent_id"),
        Some(op_str(shop, "id").unwrap())
    );

    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 4);
    let include = edges
        .iter()
        .find(|e| op_str(e, "relation_kind") == Some("include"))
        .expect("include dependency");
    assert_eq!(op_str(include, "label"), Some("<<include>>"));
    assert_eq!(
        endpoint_id(&module, include, 0).as_deref(),
        Some(op_str(login, "id").unwrap())
    );
    let manage = find_label(&module, "Manage Users");
    assert_eq!(
        endpoint_id(&module, include, 1).as_deref(),
        Some(op_str(manage, "id").unwrap())
    );
    let assoc = edges
        .iter()
        .find(|e| endpoint_id(&module, e, 0).as_deref() == Some(op_str(customer, "id").unwrap()))
        .expect("Customer association");
    assert_eq!(op_str(assoc, "relation_kind"), Some("association"));
}

#[test]
fn object_diagram_instances_fields_maps_and_links() {
    let src = r#"@startuml
object User {
  name = "John"
  id = 42
}
map "Errors" as errors {
  404 => Not Found
  500 => Internal Error
}
User o-- "4" errors : has
@enduml
"#;
    let module = parse_ok(src);
    let user = find_label(&module, "User");
    assert_eq!(op_str(user, "element_kind"), Some("object"));
    let members = match user.attrs.get("member") {
        Some(Attr::Array(items)) => items,
        other => panic!("expected object members: {other:?}"),
    };
    assert_eq!(members.len(), 2);
    let name_member = match &members[0] {
        Attr::Dict(m) => m,
        _ => panic!("member not dict"),
    };
    assert_eq!(dict_str(name_member, "kind"), Some("field"));
    assert_eq!(dict_str(name_member, "name"), Some("name"));
    assert_eq!(dict_str(name_member, "value"), Some("John"));
    let errors = find_label(&module, "Errors");
    assert_eq!(op_str(errors, "element_kind"), Some("map"));
    let entries = match errors.attrs.get("member") {
        Some(Attr::Array(items)) => items,
        _ => panic!("expected map entries"),
    };
    assert_eq!(entries.len(), 2);
    let first_entry = match &entries[0] {
        Attr::Dict(m) => m,
        _ => panic!("entry not dict"),
    };
    assert_eq!(dict_str(first_entry, "kind"), Some("entry"));
    assert_eq!(dict_str(first_entry, "key"), Some("404"));
    assert_eq!(dict_str(first_entry, "value"), Some("Not Found"));

    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 1);
    let edge = edges[0];
    assert_eq!(op_str(edge, "relation_kind"), Some("aggregation"));
    assert_eq!(op_str(edge, "label"), Some("has"));
    assert_eq!(
        endpoint_id(&module, edge, 0).as_deref(),
        Some(op_str(user, "id").unwrap())
    );
    assert_eq!(
        endpoint_id(&module, edge, 1).as_deref(),
        Some(op_str(errors, "id").unwrap())
    );
    assert_eq!(
        op_body(edge).get("target_multiplicity"),
        Some(&Attr::str("4"))
    );
}

#[test]
fn er_diagrams_chen_and_crowfoot_entities_fields_and_relationships() {
    let chen = r#"@startchen movies
entity DIRECTOR {
  Number <<key>>
  Name {
    Fname
    Lname
  }
  Born : DATE
}
entity MOVIE {
  Code
}
relationship RENTED_TO {
  Date
}
RENTED_TO -1- DIRECTOR
RENTED_TO -N- MOVIE
@endchen
"#;
    let module = parse_ok(chen);
    let director = find_label(&module, "DIRECTOR");
    assert_eq!(op_str(director, "element_kind"), Some("entity"));
    assert_eq!(op_str(director, "shape"), Some("rect"));
    let ent = sem_dict(director, "entity");
    assert_eq!(dict_str(ent, "kind"), Some("entity"));
    let fields = dict_array(ent, "fields");
    assert_eq!(fields.len(), 3);
    let name_field = fields
        .iter()
        .find_map(|f| match f {
            Attr::Dict(m) if dict_str(m, "name") == Some("Name") => Some(m),
            _ => None,
        })
        .expect("nested Name field");
    let children = dict_array(name_field, "children");
    assert_eq!(children.len(), 2);
    let rel = find_label(&module, "RENTED_TO");
    assert_eq!(op_str(rel, "element_kind"), Some("relation"));
    assert_eq!(op_str(rel, "shape"), Some("diamond"));
    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 2);
    assert!(
        edges
            .iter()
            .any(|e| op_body(e).get("cardinality") == Some(&Attr::str("1")))
    );
    assert!(
        edges
            .iter()
            .any(|e| op_body(e).get("cardinality") == Some(&Attr::str("N")))
    );

    let crow = r#"@startuml
entity Customer {
  * id : int
  name : string
}
entity Order {
  * id : int
}
Customer ||--o{ Order : places
@enduml
"#;
    let module = parse_ok(crow);
    assert_eq!(op_str(document(&module), "kind"), Some("plantuml"));
    let customer = find_label(&module, "Customer");
    assert_eq!(op_str(customer, "element_kind"), Some("entity"));
    let fields = dict_array(sem_dict(customer, "entity"), "fields");
    assert_eq!(fields.len(), 2);
    let id_field = match &fields[0] {
        Attr::Dict(m) => m,
        _ => panic!("field dict"),
    };
    assert_eq!(dict_str(id_field, "name"), Some("id"));
    assert_eq!(dict_str(id_field, "type"), Some("int"));
    assert_eq!(id_field.get("key"), Some(&Attr::Bool(true)));
    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 1);
    let e = edges[0];
    assert_eq!(op_str(e, "relation_kind"), Some("association"));
    assert_eq!(op_str(e, "label"), Some("places"));
    assert_eq!(op_body(e).get("source_cardinality"), Some(&Attr::str("||")));
    assert_eq!(op_body(e).get("target_cardinality"), Some(&Attr::str("o{")));
    assert_eq!(op_body(e).get("erd_flavor"), Some(&Attr::str("crowfoot")));
}

#[test]
fn all_29_plantuml_kinds_parse_to_verified_ir() {
    assert_eq!(PLANTUML_KINDS.len(), 29);
    let cases: &[(&str, &str)] = &[
        ("class", "@startuml\nclass A\nA --> B\n@enduml"),
        ("sequence", "@startuml\nAlice -> Bob : hi\n@enduml"),
        ("activity", "@startuml\nstart\n:Hello;\nstop\n@enduml"),
        ("state", "@startuml\nstate A\n[*] --> A\nA --> [*]\n@enduml"),
        ("component", "@startuml\ncomponent A\nA --> B\n@enduml"),
        (
            "usecase",
            "@startuml\nactor A\nusecase \"U\" as U1\nA --> U1\n@enduml",
        ),
        ("object", "@startuml\nobject A\n@enduml"),
        (
            "timing",
            "@startuml\nrobust \"DNS\" as DNS\n@0\nDNS is Idle\n@enduml",
        ),
        ("erd", "@startchen\nentity A {\n  X\n}\n@endchen"),
        ("gantt", "@startgantt\n[T] lasts 5 days\n@endgantt"),
        ("json", "@startjson\n{\"a\": 1}\n@endjson"),
        ("yaml", "@startyaml\nname: demo\n@endyaml"),
        ("mindmap", "@startmindmap\n* Root\n** Child\n@endmindmap"),
        ("wbs", "@startwbs\n* Root\n@endwbs"),
        ("nwdiag", "@startnwdiag\nnwdiag {\n}\n@endnwdiag"),
        ("salt", "@startsalt\n| A | B |\n| 1 | 2 |\n@endsalt"),
        ("dot", "@startdot\ndigraph G { a -> b }\n@enddot"),
        ("ebnf", "@startebnf\nletter = \"A\" ;\n@endebnf"),
        ("regex", "@startregex\n(a|b)+\n@endregex"),
        ("bpm", "@startbpm\n:Task A;\n@endbpm"),
        ("board", "@startboard\n+ Task 1\n@endboard"),
        (
            "chronology",
            "@startchronology\n[2020-01-01] Task A\n@endchronology",
        ),
        (
            "chart",
            "@startchart\nh-axis \"Q1\", \"Q2\"\nv-axis \"Revenue\" 0 --> 100\nbar \"A\" : 10, 20\n@endchart",
        ),
        (
            "pie",
            "@startpie\n\"Chrome\" : 65\n\"Firefox\" : 35\n@endpie",
        ),
        ("hcl", "@starthcl\nresource \"x\" \"y\" {\n}\n@endhcl"),
        ("flow", "@startflow\none \"Start\"\n@endflow"),
        ("wire", "@startwire\n* CPU\n@endwire"),
        (
            "archimate",
            "@startuml\narchimate #Technology \"App Server\" <<archimate-node>> as app\n@enduml",
        ),
        ("packet", "@startpacket\n0-15: Source Port\n@endpacket"),
    ];
    for (kind, source) in cases {
        assert!(
            PLANTUML_KINDS.contains(kind),
            "case kind {kind} must be in PLANTUML_KINDS"
        );
        let module = parse_ok(source);
        assert_eq!(
            op_str(document(&module), "kind"),
            Some("plantuml"),
            "{kind}"
        );
        assert_eq!(
            op_str(document(&module), "source_frontend"),
            Some("plantuml"),
            "{kind}"
        );
        let ops = body_ops(&module);
        assert!(ops.iter().any(|op| op.name == "diagram.page"), "{kind}");
        match *kind {
            "json" | "yaml" => {
                let texts = named(&module, "diagram.text");
                assert_eq!(texts.len(), 1, "{kind}");
                assert_eq!(op_str(texts[0], "text_kind"), Some(*kind));
            }
            "salt" | "packet" => {
                let tables = named(&module, "diagram.table");
                assert_eq!(tables.len(), 1, "{kind}");
                assert!(tables[0].attrs.contains_key("table"), "{kind}");
            }
            "chart" | "pie" => {
                let charts = named(&module, "diagram.chart");
                assert_eq!(charts.len(), 1, "{kind}");
                let expected = if *kind == "pie" { "pie" } else { "bar" };
                assert_eq!(op_str(charts[0], "chart_kind"), Some(expected));
            }
            "gantt" | "mindmap" | "wbs" | "nwdiag" | "dot" | "ebnf" | "regex" | "bpm" | "board"
            | "chronology" | "hcl" | "flow" | "wire" | "timing" => {
                let exts = named(&module, "plantuml.extension");
                assert!(
                    exts.iter().any(|op| extension_kind(op) == Some(*kind)),
                    "{kind} should be preserved as extension"
                );
            }
            _ => {
                assert!(!named(&module, "diagram.node").is_empty(), "{kind}");
            }
        }
    }
}

#[test]
fn syntax_and_unsupported_errors_carry_structured_spans() {
    let unknown = parse_plantuml_to_module("@startbogus\nfoo\n@endbogus").unwrap_err();
    assert_eq!(unknown.frontend, "plantuml");
    assert!(
        unknown.message.contains("unknown PlantUML start tag"),
        "{}",
        unknown.message
    );
    let span = unknown.span.expect("unknown tag span");
    assert_eq!((span.line, span.column), (1, 1));

    let passthrough = parse_plantuml_to_module("@startditaa\n+---+\n@endditaa")
        .expect("ditaa passthrough parses as extension");
    let pext = named(&passthrough, "plantuml.extension");
    assert_eq!(pext.len(), 1);
    assert_eq!(extension_kind(pext[0]), Some("ditaa"));
    let jcckit =
        parse_plantuml_to_module("@startjcckit(320,180)\ndata/curves = curve1\n@endjcckit")
            .expect("jcckit passthrough parses as extension");
    assert_eq!(
        extension_kind(named(&jcckit, "plantuml.extension")[0]),
        Some("jcckit")
    );
    let project = parse_plantuml_to_module("@startproject\nProject starts 2020-10-15\n@endproject")
        .expect("project passthrough parses as extension");
    assert_eq!(
        extension_kind(named(&project, "plantuml.extension")[0]),
        Some("project")
    );

    let unclosed_class =
        parse_plantuml_to_module("@startuml\nclass A {\n  +x : int\n@enduml").unwrap_err();
    assert!(
        unclosed_class.message.contains("unterminated class"),
        "{}",
        unclosed_class.message
    );
    let span = unclosed_class.span.expect("unclosed class span");
    assert_eq!(span.line, 2);

    let stray_brace = parse_plantuml_to_module("@startuml\nclass A\n}\n@enduml").unwrap_err();
    assert!(
        stray_brace.message.contains("unmatched '}'"),
        "{}",
        stray_brace.message
    );
    let span = stray_brace.span.expect("stray brace span");
    assert_eq!((span.line, span.column), (3, 1));

    let stray_end =
        parse_plantuml_to_module("@startuml\nAlice -> Bob : hi\nend\n@enduml").unwrap_err();
    assert!(
        stray_end.message.contains("unmatched 'end'"),
        "{}",
        stray_end.message
    );
    let span = stray_end.span.expect("stray end span");
    assert_eq!((span.line, span.column), (3, 1));

    let bad_action =
        parse_plantuml_to_module("@startuml\nstart\n:unterminated\n@enduml").unwrap_err();
    assert!(
        bad_action.message.contains("unterminated activity action"),
        "{}",
        bad_action.message
    );
    let span = bad_action.span.expect("action span");
    assert_eq!((span.line, span.column), (3, 1));

    let unclosed_alt =
        parse_plantuml_to_module("@startuml\nAlice -> Bob : hi\nalt missing\n@enduml").unwrap_err();
    assert!(
        unclosed_alt.message.contains("unterminated sequence alt"),
        "{}",
        unclosed_alt.message
    );
    let span = unclosed_alt.span.expect("alt span");
    assert_eq!(span.line, 3);
}

#[test]
fn deterministic_and_canonical_roundtrip() {
    let sources = [
        "@startuml\nclass A {\n +x : int\n}\nclass B\nA <|-- B\n@enduml",
        "@startuml\nAlice -> Bob : hello\nnote right of Bob : note\n@enduml",
        "@startuml\nstart\n:Do;\nstop\n@enduml",
        "@startuml\nstate A\n[*] --> A\nA --> [*]\n@enduml",
    ];
    for src in sources {
        let a = parse_ok(src);
        let b = parse_ok(src);
        assert_eq!(print_generic(&a), print_generic(&b));
        assert_eq!(semantic_hash(&a), semantic_hash(&b));
        let text = print_generic(&a);
        let parsed = parse_generic(&text).expect("canonical text parses");
        assert_eq!(print_generic(&parsed), text);
        assert_eq!(semantic_hash(&parsed), semantic_hash(&a));
        let bytes = encode_bitcode(&a).expect("encode bitcode");
        let decoded = decode_bitcode(&bytes).expect("decode bitcode");
        assert_eq!(semantic_hash(&decoded), semantic_hash(&a));
    }
}

#[test]
fn shared_drawir_materializer_and_svg_smoke() {
    let class_src = "@startuml\nclass Animal\nclass Dog\nAnimal <|-- Dog\n@enduml";
    let class_module = parse_ok(class_src);
    let draw = materialize_draw_module(&class_module).expect("materialize class");
    verify_module(&draw).expect("materialized DrawIR verifies");
    let draw_ops = &draw.ops;
    assert_eq!(draw_ops[0].name, "draw.scene");
    let body = &draw_ops[0].regions[0].ops;
    assert!(body.iter().any(|op| op.name == "draw.shape"));
    assert!(body.iter().any(|op| op.name == "draw.text"));
    assert!(body.iter().any(|op| op.name == "draw.path"));
    let svg = render_diagram_module_svg(&class_module).expect("render class SVG");
    assert!(
        svg.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"),
        "{svg}"
    );
    assert!(svg.contains("<svg"), "{svg}");
    assert!(svg.contains("Animal"), "{svg}");
    assert!(svg.contains("Dog"), "{svg}");
    let svg_again = parse_and_render_svg(class_src).expect("render via parse_and_render_svg");
    assert_eq!(svg, svg_again, "SVG output must be deterministic");

    let seq_src = "@startuml\nparticipant Alice\nparticipant Bob\nAlice -> Bob : hello\n@enduml";
    let seq_module = parse_ok(seq_src);
    let draw_seq = materialize_draw_module(&seq_module).expect("materialize sequence");
    verify_module(&draw_seq).expect("materialized sequence DrawIR verifies");
    let svg_seq = render_diagram_module_svg(&seq_module).expect("render sequence SVG");
    assert!(svg_seq.contains("Alice"), "{svg_seq}");
    assert!(svg_seq.contains("Bob"), "{svg_seq}");
    assert!(svg_seq.contains("hello"), "{svg_seq}");
    assert!(
        svg_seq.contains("sequence-message-line") || svg_seq.contains("draw-path"),
        "{svg_seq}"
    );

    let usecase_src =
        "@startuml\nactor Customer\nusecase \"Login\" as UC1\nCustomer --> UC1\n@enduml";
    let svg_uc = parse_and_render_svg(usecase_src).expect("render usecase SVG");
    assert!(svg_uc.contains("Customer"), "{svg_uc}");
    assert!(svg_uc.contains("Login"), "{svg_uc}");
}

#[test]
fn extended_constructs_parse() {
    for src in [
        "@startuml\n!pragma svgparser sax\nsprite s <svg viewBox=\"0 0 10 10\">\n  <circle cx=\"5\" cy=\"5\" r=\"4\"/>\n</svg>\nAlice -> Bob : hi <$s>\n@enduml",
        "@startuml\nstart\nrepeat\n  :A;\nrepeat while (more?) is (yes)\nswitch (x?)\ncase (a)\n  :B;\nendswitch\nlabel lab1\ngoto lab1\n@enduml",
        "@startuml\nstate s1\ns1 : line1\nnote as PARAMETERS\nlocalparam MAX 10\nend note\n@enduml",
        "@startuml\nAlice -> Bob: init\nAlice -[#green]> Bob: color\nalice o<- bob\n[-> bob : entry\n@enduml",
        "@startditaa\n+---+\n| A |\n+---+\n@endditaa",
        "@startuml\nclass C {\n  +x : int\n}\nA [key1] *- \"1\" B : holds\n@enduml",
    ] {
        let module = parse_ok(src);
        assert!(!module.ops.is_empty());
    }
}

#[test]
fn plantuml_text_profile_layouts_math_latex_def_and_creole() {
    let cases = [
        (
            "@startlatex\nE = mc^2\n@endlatex",
            "width=\"74\" height=\"21\"",
        ),
        (
            "@startmath\nf(x) = x^2 + 1\n@endmath",
            "width=\"125\" height=\"21\"",
        ),
        (
            "@startdef\nHello World\n@enddef",
            "width=\"71\" height=\"16\"",
        ),
        (
            "@startcreole\n= Title\n* bullet 1\n* bullet 2\n@endcreole",
            "width=\"68\" height=\"53\"",
        ),
    ];
    for (source, dims) in cases {
        let svg = parse_and_render_svg(source).expect("text profile svg");
        assert!(svg.contains(dims), "{source}: {svg}");
    }
    let math = parse_and_render_svg("@startmath\nE = mc^2\n@endmath").expect("math");
    assert!(math.contains("font-family=\"monospace\""));
    let creole = parse_and_render_svg("@startcreole\n= Title\n* bullet 1\n* bullet 2\n@endcreole")
        .expect("creole");
    assert!(creole.contains("font-family=\"Serif\""));
    assert_eq!(
        creole.matches("<ellipse").count(),
        2,
        "one bullet ellipse per item: {creole}"
    );
}

#[test]
fn plantuml_shared_profile_renderers_have_reference_dimensions() {
    let cases = [
        ("@startwire\n* A\n* B\n@endwire", 131, 261),
        (
            "@startflow\none \"Start\"\ns two \"Second\"\n@endflow",
            201,
            141,
        ),
        (
            "@starthcl\nresource \"aws_instance\" \"web\" {\n  ami = \"abc-123\"\n  instance_type = \"t2.micro\"\n}\n@endhcl",
            209,
            62,
        ),
        ("@startbpm\n:Task A;\n:Task B;\n@endbpm", 251, 85),
        ("@startregex\na{2,3}[bc]+(xy)?\n@endregex", 234, 97),
        (
            "@startfiles\n/etc\n  /nginx\n    nginx.conf\n  /ssh\n    sshd_config\n/var\n  /log\n    syslog\n@endfiles",
            65,
            67,
        ),
        (
            "@startwbs\n* r\n** \"Teamlead\\nTeam A\" as TLA\n**(TLB) Teamlead\\nTeam B\n\nTLB -> TLA\n@endwbs",
            199,
            142,
        ),
        (
            "@startproject\nProject starts 2020-10-15\n[Task] lasts 5 days\n@endproject",
            402,
            47,
        ),
    ];
    for (source, width, height) in cases {
        let svg = parse_and_render_svg(source).expect("profile SVG renders");
        assert!(
            svg.contains(&format!("width=\"{width}\" height=\"{height}\"")),
            "{source}: {svg}"
        );
        assert_eq!(
            svg,
            parse_and_render_svg(source).expect("re-render"),
            "profile rendering is deterministic"
        );
    }
}

#[test]
fn plantuml_macro_and_activity_newline_profiles() {
    let macro_src = "@startuml\n!unquoted procedure $f($x)\ntitle $x\n!endfunction\n\n$f(xxxx\\\nddada\\\nok\\\n)\n@enduml";
    let svg = parse_and_render_svg(macro_src).expect("macro SVG renders");
    assert!(svg.contains("xxxxddadaok"), "{svg}");

    let multiline = "@startuml\n:Here is the line executed:\na  \\n fprintf(\"hello\\n\", %s);\n:Here is the line executed:a  \\n fprintf(\"hello\\n\", %s);\n@enduml";
    let svg = parse_and_render_svg(multiline).expect("multiline activity renders");
    assert!(svg.contains("width=\"211\" height=\"151\""), "{svg}");
    assert!(svg.contains("a  \\n fprintf"), "{svg}");
    assert!(svg.contains("fprintf(\"hello"), "{svg}");
    assert_eq!(svg.matches("rx=\"12.5\"").count(), 2, "{svg}");
}

#[test]
fn plantuml_activity_creole_table_profiles() {
    let simple = "@startuml\n:|Creole Table Line1|\\n|Line2|;\n@enduml";
    let svg = parse_and_render_svg(simple).expect("activity table renders");
    assert!(svg.contains("width=\"154\" height=\"73\""), "{svg}");
    assert_eq!(svg.matches("activity-table-line").count(), 5, "{svg}");
    assert!(!svg.contains("|Creole"), "{svg}");

    let multiline = "@startuml\n:| Creole Table \\\\n multi-line1| a |\\n| Line2| b |;\n:\n| Creole Table \\n multi-line1| a |\n| Line2| b |;\n:\n| Creole Table %newline() multi-line1| a |\n| Line2| b |;\n@enduml";
    let svg = parse_and_render_svg(multiline).expect("multiline activity table renders");
    assert!(svg.contains("width=\"140\" height=\"287\""), "{svg}");
    assert_eq!(svg.matches("activity-node").count(), 3, "{svg}");
    assert_eq!(svg.matches("activity-table-line").count(), 18, "{svg}");
}
#[test]
fn plantuml_sequence_arrow_precedes_keyword_participant_names() {
    let module = parse_ok("@startuml\nAlice -> Database : write\nDatabase -> Bob : ack\n@enduml");
    let nodes = named(&module, "diagram.node");
    assert_eq!(nodes.len(), 3, "all endpoints are sequence participants");
    for node in nodes {
        assert_eq!(op_str(node, "element_kind"), Some("lifeline"), "{node:?}");
    }
    let edges = named(&module, "diagram.edge");
    assert_eq!(
        edges.len(),
        2,
        "Database -> Bob must parse as a message edge"
    );
    for edge in edges {
        assert_eq!(op_str(edge, "edge_kind"), Some("message"));
    }
}

#[test]
fn plantuml_sequence_fragment_tracks_end_line_and_separators() {
    let module = parse_ok(
        "@startuml\nAlice -> Bob : request\nalt ok\nBob -> Alice : yes\nelse error\nBob -> Alice : no\nend\n@enduml",
    );
    let clusters = named(&module, "diagram.cluster");
    assert_eq!(clusters.len(), 1);
    let cluster = clusters[0];
    let body = match cluster.attrs.get("body") {
        Some(Attr::Dict(body)) => body,
        other => panic!("cluster body: {other:?}"),
    };
    assert_eq!(body.get("end_line"), Some(&Attr::int(7)));
    let fragment = match cluster.attrs.get("fragment") {
        Some(Attr::Dict(fragment)) => fragment,
        other => panic!("fragment: {other:?}"),
    };
    let sep = match fragment.get("separators") {
        Some(Attr::Array(items)) => items,
        other => panic!("separators: {other:?}"),
    };
    assert_eq!(sep.len(), 1);
    let first = match &sep[0] {
        Attr::Dict(map) => map,
        other => panic!("separator: {other:?}"),
    };
    assert_eq!(first.get("line"), Some(&Attr::int(5)));
    assert_eq!(first.get("label"), Some(&Attr::str("error")));
}

#[test]
fn plantuml_sequence_self_arrow_decorations_keep_endpoints() {
    let module = parse_ok(
        "@startuml\nparticipant Bob as b\nparticipant Alice as a\na o<-o a\na /- a\na \\- a\na\\\\- a\n@enduml",
    );
    let nodes = named(&module, "diagram.node");
    assert_eq!(
        nodes.len(),
        2,
        "decorated self arrows must not create endpoints"
    );
    let labels: Vec<_> = nodes
        .iter()
        .filter_map(|node| op_str(node, "label"))
        .collect();
    assert_eq!(labels, vec!["Bob", "Alice"]);
    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 4);
    for edge in edges {
        assert_eq!(op_str(edge, "edge_kind"), Some("message"));
        let body = match edge.attrs.get("body") {
            Some(Attr::Dict(body)) => body,
            other => panic!("edge body: {other:?}"),
        };
        assert_eq!(body.get("reversed"), Some(&Attr::bool(true)));
    }
}

#[test]
fn plantuml_sequence_create_destroy_marks_participants() {
    let module = parse_ok(
        "@startuml\nparticipant Client\nparticipant Worker\ncreate Job\nWorker -> Job : new()\ndestroy Job\n@enduml",
    );
    let nodes = named(&module, "diagram.node");
    assert_eq!(nodes.len(), 3);
    let job = nodes
        .iter()
        .find(|node| op_str(node, "label") == Some("Job"))
        .expect("Job participant");
    let body = match job.attrs.get("body") {
        Some(Attr::Dict(body)) => body,
        other => panic!("Job body: {other:?}"),
    };
    assert_eq!(body.get("created"), Some(&Attr::bool(true)));
    assert_eq!(body.get("destroyed"), Some(&Attr::bool(true)));
}

#[test]
fn plantuml_sequence_fragment_color_and_inline_destroy_suffix() {
    let module = parse_ok(
        "@startuml\nparticipant A\nparticipant B\ngroup #ffa Group 1\nA -> B : hi\nA -> B !!\nend\n@enduml",
    );
    let cluster = named(&module, "diagram.cluster")[0];
    let fragment = match cluster.attrs.get("fragment") {
        Some(Attr::Dict(fragment)) => fragment,
        other => panic!("fragment: {other:?}"),
    };
    assert_eq!(fragment.get("kind"), Some(&Attr::str("group")));
    assert_eq!(fragment.get("color"), Some(&Attr::str("#ffa")));
    let guards = match fragment.get("guards") {
        Some(Attr::Array(items)) => items,
        other => panic!("guards: {other:?}"),
    };
    assert_eq!(guards, &vec![Attr::str("Group 1")]);
    let nodes = named(&module, "diagram.node");
    let b = nodes
        .iter()
        .find(|node| op_str(node, "label") == Some("B"))
        .expect("B participant");
    let seq = match b.attrs.get("sequence") {
        Some(Attr::Dict(seq)) => seq,
        other => panic!("sequence: {other:?}"),
    };
    let events = match seq.get("activation") {
        Some(Attr::Array(items)) => items,
        other => panic!("activation: {other:?}"),
    };
    let actions: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Attr::Dict(map) => map.get("action").and_then(|value| match value {
                Attr::Str(action) => Some(action.as_str()),
                _ => None,
            }),
            _ => None,
        })
        .collect();
    assert_eq!(actions, vec!["destroy"]);
}

#[test]
fn plantuml_sequence_multiline_link_participant_label() {
    let module = parse_ok(
        "@startuml\nparticipant \"[[http://example.test Line 1\\nLine 2]]\" as P\n@enduml",
    );
    let nodes = named(&module, "diagram.node");
    assert_eq!(nodes.len(), 1);
    assert_eq!(op_str(nodes[0], "label"), Some("Line 1\nLine 2"));
    let seq = match nodes[0].attrs.get("sequence") {
        Some(Attr::Dict(seq)) => seq,
        other => panic!("sequence attrs: {other:?}"),
    };
    assert_eq!(seq.get("link"), Some(&Attr::bool(true)));
}

#[test]
fn plantuml_sequence_preprocessor_vars_and_message_color() {
    let module = parse_ok(
        "@startuml\n!WORD=hello\nparticipant A\nparticipant B\nA[#red]->B : WORD\nnote right of A : WORD\n@enduml",
    );
    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 1);
    assert_eq!(op_str(edges[0], "label"), Some("hello"));
    let body = match edges[0].attrs.get("body") {
        Some(Attr::Dict(body)) => body,
        other => panic!("edge body: {other:?}"),
    };
    assert_eq!(body.get("color"), Some(&Attr::str("#red")));
    let note = find_label(&module, "hello");
    assert_eq!(op_str(note, "element_kind"), Some("note"));
}

#[test]
fn plantuml_sequence_activation_shorthand_source_target_and_color() {
    let module = parse_ok(
        "@startuml\n!pragma teoz true\nactivate b\nb -> a --++ #red : hello\ndeactivate a\n@enduml",
    );
    let nodes = named(&module, "diagram.node");
    let activation = |label: &str| -> Vec<(String, Option<String>)> {
        let node = nodes
            .iter()
            .find(|node| op_str(node, "label") == Some(label))
            .unwrap_or_else(|| panic!("node {label}"));
        let seq = match node.attrs.get("sequence") {
            Some(Attr::Dict(seq)) => seq,
            other => panic!("sequence attrs for {label}: {other:?}"),
        };
        let Some(Attr::Array(events)) = seq.get("activation") else {
            return Vec::new();
        };
        events
            .iter()
            .map(|event| {
                let Attr::Dict(event) = event else {
                    panic!("activation event");
                };
                (
                    dict_str(event, "action").unwrap_or("").to_string(),
                    dict_str(event, "color").map(str::to_string),
                )
            })
            .collect()
    };
    assert_eq!(
        activation("b"),
        vec![
            ("activate".to_string(), None),
            ("deactivate".to_string(), None)
        ]
    );
    assert_eq!(
        activation("a"),
        vec![
            ("activate".to_string(), Some("#red".to_string())),
            ("deactivate".to_string(), None)
        ]
    );
    let doc = document(&module);
    let metadata = match doc.attrs.get("metadata") {
        Some(Attr::Dict(metadata)) => metadata,
        other => panic!("metadata: {other:?}"),
    };
    let skinparams = match metadata.get("skinparams") {
        Some(Attr::Dict(skinparams)) => skinparams,
        other => panic!("skinparams: {other:?}"),
    };
    assert_eq!(skinparams.get("__teoz"), Some(&Attr::str("true")));
}

#[test]
fn plantuml_sequence_parallel_message_flag() {
    let module = parse_ok("@startuml\nA -> B : first\n& B -> C : second\n@enduml");
    let edges = named(&module, "diagram.edge");
    assert_eq!(edges.len(), 2);
    let parallel = |edge: &Operation| {
        let seq = match edge.attrs.get("sequence") {
            Some(Attr::Dict(seq)) => seq,
            other => panic!("sequence attrs: {other:?}"),
        };
        seq.get("parallel")
            .is_some_and(|value| matches!(value, Attr::Bool(true)))
    };
    assert!(!parallel(edges[0]));
    assert!(parallel(edges[1]));
}

#[test]
fn plantuml_sequence_participant_shapes_emit_kind_accessors() {
    let module = parse_ok(
        "@startuml\nactor A\nboundary B\ncontrol C\nentity E\ndatabase D\ncollections K\nqueue Q\nparticipant P\nA -> P : hello\n@enduml",
    );
    let nodes = named(&module, "diagram.node");
    let kind = |label: &str| {
        let node = nodes
            .iter()
            .find(|node| op_str(node, "label") == Some(label))
            .unwrap_or_else(|| panic!("node {label}"));
        body_ops(&module);
        let body = op_body(node);
        dict_str(body, "participant_kind")
            .unwrap_or("participant")
            .to_string()
    };
    assert_eq!(kind("A"), "actor");
    assert_eq!(kind("B"), "boundary");
    assert_eq!(kind("C"), "control");
    assert_eq!(kind("E"), "entity");
    assert_eq!(kind("D"), "database");
    assert_eq!(kind("K"), "collections");
    assert_eq!(kind("Q"), "queue");
    assert_eq!(kind("P"), "participant");
    let svg = render_diagram_module_svg(&module).expect("render sequence shapes");
    assert!(svg.contains("sequence-head-actor-body"));
    assert!(svg.contains("sequence-head-boundary-path"));
    assert!(svg.contains("sequence-head-icon"));
    assert!(svg.contains("sequence-head-database"));
    assert!(svg.contains("sequence-head-collections-shadow"));
    assert!(svg.contains("sequence-head-queue"));
}

#[test]
fn plantuml_sequence_arrow_decorations_creole_gates_and_footbox() {
    let module = parse_ok(
        "@startuml\n!pragma teoz true\nhide footbox\nparticipant A\nparticipant B\nA x->o B : \"\"mono\"\"\nA <-> B : both\nA -[hidden]> B : hidden\n[-> B : left gate\nA ->] : right gate\n@enduml",
    );
    let svg = render_diagram_module_svg(&module).expect("render decorated arrows");
    assert!(svg.contains("font-family=\"monospace\""));
    assert!(svg.contains("sequence-message-circle"));
    assert!(svg.contains("sequence-message-cross"));
    assert!(svg.contains("sequence-message-head-left"));
    assert!(!svg.contains("sequence-tail"));
    let edges = named(&module, "diagram.edge");
    let seq_hidden = |edge: &Operation| match edge.attrs.get("sequence") {
        Some(Attr::Dict(map)) => map
            .get("hidden")
            .is_some_and(|value| matches!(value, Attr::Bool(true))),
        other => panic!("sequence attrs: {other:?}"),
    };
    let seq_gate = |edge: &Operation| match edge.attrs.get("sequence") {
        Some(Attr::Dict(map)) => dict_str(map, "gate").map(str::to_string),
        other => panic!("sequence attrs: {other:?}"),
    };
    assert!(seq_hidden(edges[2]));
    assert_eq!(seq_gate(edges[3]), Some("left_border".to_string()));
    assert_eq!(seq_gate(edges[4]), Some("right_border".to_string()));
    let doc = document(&module);
    let metadata = match doc.attrs.get("metadata") {
        Some(Attr::Dict(metadata)) => metadata,
        other => panic!("metadata: {other:?}"),
    };
    let skinparams = match metadata.get("skinparams") {
        Some(Attr::Dict(skinparams)) => skinparams,
        other => panic!("skinparams: {other:?}"),
    };
    assert_eq!(skinparams.get("__hide_footbox"), Some(&Attr::str("true")));
}

#[test]
fn plantuml_theme_plain_sets_sequence_style_tokens() {
    let module = parse_ok("@startuml\n!theme plain\nAlice -> Bob : hello\n@enduml");
    let doc = document(&module);
    let metadata = match doc.attrs.get("metadata") {
        Some(Attr::Dict(metadata)) => metadata,
        other => panic!("metadata: {other:?}"),
    };
    let skinparams = match metadata.get("skinparams") {
        Some(Attr::Dict(skinparams)) => skinparams,
        other => panic!("skinparams: {other:?}"),
    };
    assert_eq!(
        skinparams.get("defaultfontname"),
        Some(&Attr::str("Verdana"))
    );
    assert_eq!(skinparams.get("participantpadding"), Some(&Attr::str("10")));
    let svg = render_diagram_module_svg(&module).expect("render theme plain sequence");
    assert!(svg.contains("font-family=\"Verdana\""));
    assert!(svg.contains("stroke-width=\"1\""));
}
