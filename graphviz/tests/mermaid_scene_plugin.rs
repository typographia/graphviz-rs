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

#[test]
fn mermaid_scene_plugin_matches_existing_path_for_autonumber_sequence() {
    let source = "sequenceDiagram\n  autonumber\n  Alice->>Bob: Hello\n  Bob-->>Alice: Hi\n";
    let module = graphviz::frontends::mermaid::parse_mermaid_to_module(source).expect("parse");
    let old = graphviz::ir_lowering::render_diagram_svg_with_engine(&module, None)
        .expect("old mermaid render");
    let new = graphviz::ir_lowering::render_mermaid_scene_plugin_svg(&module)
        .expect("scene plugin render");
    assert_eq!(new, old);
    assert!(new.contains("seq-number-0"));
    assert!(new.contains("seq-number-marker-1"));
}

#[test]
fn mermaid_scene_plugin_matches_existing_path_for_activation_and_self_message() {
    let source = "sequenceDiagram\n  participant A\n  participant B\n  A->>B: Hi\n  activate B\n  B-->>B: Self\n  deactivate B\n";
    let module = graphviz::frontends::mermaid::parse_mermaid_to_module(source).expect("parse");
    let old = graphviz::ir_lowering::render_diagram_svg_with_engine(&module, None)
        .expect("old mermaid render");
    let new = graphviz::ir_lowering::render_mermaid_scene_plugin_svg(&module)
        .expect("scene plugin render");
    assert_eq!(new, old);
    assert!(new.contains("seq-activation-0"));
    assert!(new.contains("seq-message-1"));
}

#[test]
fn mermaid_scene_plugin_matches_existing_path_for_fragment_frames() {
    let source = "sequenceDiagram\n  participant A\n  participant B\n  A->>B: Hi\n  alt ok\n    B-->>A: Yes\n  else fail\n    B-->>A: No\n  end\n  loop retry\n    A->>B: Again\n  end\n";
    let module = graphviz::frontends::mermaid::parse_mermaid_to_module(source).expect("parse");
    let old = graphviz::ir_lowering::render_diagram_svg_with_engine(&module, None)
        .expect("old mermaid render");
    let new = graphviz::ir_lowering::render_mermaid_scene_plugin_svg(&module)
        .expect("scene plugin render");
    assert_eq!(new, old);
    assert!(new.contains("seq-frame-0-top"));
    assert!(new.contains("seq-frame-0-guard-1"));
    assert!(new.contains("seq-frame-1-top"));
}
