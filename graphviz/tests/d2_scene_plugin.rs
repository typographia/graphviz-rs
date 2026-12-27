#![cfg(feature = "text-d2")]

#[test]
fn d2_scene_plugin_renders_a_verified_svg() {
    let source = "a -> b\n";
    let module = graphviz::frontends::d2::parse_d2_to_module(source).expect("d2 parse");
    let svg =
        graphviz::ir_lowering::render_d2_scene_plugin_svg(&module).expect("d2 scene plugin render");
    assert!(svg.contains("<svg"));
    assert!(svg.contains("shared-scene"));
}

#[test]
fn d2_default_render_routes_through_scene_plugin() {
    let source = "a -> b\n";
    let module = graphviz::frontends::d2::parse_d2_to_module(source).expect("d2 parse");
    let default =
        graphviz::frontends::d2::render_diagram_module_svg(&module).expect("default d2 render");
    let scene =
        graphviz::ir_lowering::render_d2_scene_plugin_svg(&module).expect("scene plugin render");
    assert_eq!(scene, default);
}
