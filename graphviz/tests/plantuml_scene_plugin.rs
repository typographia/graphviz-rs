#![cfg(feature = "text-plantuml")]

fn check(source: &str) {
    let module = graphviz::frontends::plantuml::parse_plantuml_to_module(source).expect("parse");
    let old = graphviz::ir_lowering::render_diagram_svg_with_engine(
        &module,
        Some(graphviz::gvc::Engine::Dot),
    )
    .expect("old plantuml render");
    let new = graphviz::ir_lowering::render_plantuml_scene_plugin_svg(&module)
        .expect("scene plugin render");
    assert_eq!(new, old);
}

#[test]
fn plantuml_scene_plugin_matches_existing_path_for_sequence() {
    check("@startuml\nAlice -> Bob: Hello\n@enduml\n");
}

#[test]
fn plantuml_scene_plugin_matches_existing_path_for_activity() {
    check("@startuml\nstart\n:A;\nstop\n@enduml\n");
}
