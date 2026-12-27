#![cfg(feature = "text-mermaid")]

#[test]
fn mermaid_scene_plugin_matches_existing_path_for_simple_flowchart() {
    let source = "flowchart LR\n  A --> B\n";
    let module = graphviz::frontends::mermaid::parse_mermaid_to_module(source).expect("parse");
    let old = graphviz::ir_lowering::render_diagram_svg_with_engine(&module, None)
        .expect("old mermaid render");
    let new = graphviz::ir_lowering::render_mermaid_scene_plugin_svg(&module)
        .expect("scene plugin render");
    assert_eq!(new, old);
}

#[test]
fn mermaid_scene_plugin_matches_existing_path_for_sequence() {
    let source = "sequenceDiagram\n  Alice->>Bob: Hello\n";
    let module = graphviz::frontends::mermaid::parse_mermaid_to_module(source).expect("parse");
    let old = graphviz::ir_lowering::render_diagram_svg_with_engine(&module, None)
        .expect("old mermaid render");
    let new = graphviz::ir_lowering::render_mermaid_scene_plugin_svg(&module)
        .expect("scene plugin render");
    assert_eq!(new, old);
}
