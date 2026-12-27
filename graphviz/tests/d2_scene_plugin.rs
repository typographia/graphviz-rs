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
