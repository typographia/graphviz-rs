#![cfg(feature = "text-d2")]

use graphviz::frontends::d2::{parse_d2_to_module, render_diagram_module_svg};

fn render(source: &str) -> String {
    let module = parse_d2_to_module(source).expect("D2 source parses");
    render_diagram_module_svg(&module).expect("D2 diagram renders")
}

fn count(svg: &str, needle: &str) -> usize {
    svg.match_indices(needle).count()
}

fn element<'a>(svg: &'a str, needle: &str) -> &'a str {
    let start = svg
        .find(needle)
        .unwrap_or_else(|| panic!("missing {needle}"));
    let rest = &svg[start..];
    let end = rest.find('>').map(|idx| idx + 1).unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn label_near_outside_icon_reserves_reference_space() {
    let svg = render(
        "direction: right\nx -> y\n\nx: worker {\n  label.near: top-center\n  icon: https://icons.terrastruct.com/essentials%2F005-programmer.svg\n  icon.near: outside-top-right\n}\n\ny: profits {\n  label.near: bottom-right\n  icon: https://icons.terrastruct.com/essentials%2Fprofits.svg\n  icon.near: outside-bottom-center\n}\n",
    );
    assert!(svg.contains("viewBox=\"0 0 343 254\""));
    let first_shape = element(&svg, "<rect id=\"node-shape_u3A_node_u3A_0\"");
    assert!(first_shape.contains("width=\"123\" height=\"123\""));
    let first_icon = element(&svg, "<image id=\"node-icon_u3A_node_u3A_0\"");
    assert!(first_icon.contains("width=\"62\" height=\"62\""));
    let second_shape = element(&svg, "<rect id=\"node-shape_u3A_node_u3A_1\"");
    assert!(second_shape.contains("width=\"118\" height=\"123\""));
    let second_icon = element(&svg, "<image id=\"node-icon_u3A_node_u3A_1\"");
    assert!(second_icon.contains("width=\"59\" height=\"59\""));
}

#[test]
fn theme_origami_colors_and_paper_overlay_match_reference() {
    let svg = render(
        "vars: {\n  d2-config: {\n    theme-id: 302\n  }\n}\na.style.fill-pattern: none\nb\n",
    );
    assert!(svg.contains("viewBox=\"0 0 168 68\""));
    assert_eq!(count(&svg, "fill=\"#FFFBF8\""), 2);
    assert_eq!(count(&svg, "stroke=\"#170206\""), 2);
    assert!(svg.contains("id=\"paper-d2pat\""));
    assert_eq!(count(&svg, "class=\"pattern-overlay\""), 1);
}

#[test]
fn paper_pattern_applies_to_every_default_shape() {
    let svg = render(
        r##"rectangle: {shape: "rectangle"; style.fill: "#8F5A3C"; style.fill-pattern: paper}
square: {shape: "square"; style.fill: "#D0104C"; style.fill-pattern: paper}
page: {shape: "page"; style.fill-pattern: paper}
parallelogram: {shape: "parallelogram"; style.fill-pattern: paper}
document: {shape: "document"; style.fill-pattern: paper}
cylinder: {shape: "cylinder"; style.fill-pattern: paper}
queue: {shape: "queue"; style.fill-pattern: paper}
package: {shape: "package"; style.fill-pattern: paper}
step: {shape: "step"; style.fill-pattern: paper}
callout: {shape: "callout"; style.fill-pattern: paper}
stored_data: {shape: "stored_data"; style.fill-pattern: paper}
person: {shape: "person"; style.fill-pattern: paper}
diamond: {shape: "diamond"; style.fill-pattern: paper}
oval: {shape: "oval"; style.fill-pattern: paper}
circle: {shape: "circle"; style.fill-pattern: paper}
hexagon: {shape: "hexagon"; style.fill-pattern: paper}
cloud: {shape: "cloud"; style.fill-pattern: paper}

rectangle -> square -> page
parallelogram -> document -> cylinder
queue -> package -> step
callout -> stored_data -> person
diamond -> oval -> circle
hexagon -> cloud
"##,
    );
    assert!(svg.contains("viewBox=\"0 0 1138 506\""));
    assert!(svg.contains("id=\"paper-d2pat\""));
    assert_eq!(count(&svg, "class=\"pattern-overlay\""), 20);
    assert!(svg.contains("fill=\"#8F5A3C\""));
}

#[test]
fn container_source_order_keeps_cluster_before_trailing_nodes() {
    let svg = render(
        "a: {\n  a: {\n    shape: step\n  }\n  b: {\n    shape: step\n  }\n  a -> b\n}\n\nc: {\n  shape: step\n}\nd: {\n  shape: step\n}\nc -> d\n",
    );
    assert!(svg.contains("viewBox=\"0 0 299 404\""));
    let cluster = element(&svg, "<rect id=\"cluster-shape_u3A_cluster_u3A_0\"");
    assert!(cluster.contains("x=\"10\""));
    assert!(cluster.contains("width=\"153\""));
    let first = element(&svg, "<path id=\"node-shape_u3A_node_u3A_0\"");
    assert!(first.contains("M 40 "));
    let outside = element(&svg, "<path id=\"node-shape_u3A_node_u3A_2\"");
    assert!(outside.contains("M 214 "));
}

#[test]
fn gradient_group_opacity_shadow_and_3d_mask_render_in_shared_drawir() {
    let svg = render(
        "x: {\n  style.opacity: 0.6\n  style.shadow: true\n  style.fill: \"linear-gradient(red, blue)\"\n}\ny: {\n  shape: hexagon\n  style.3d: true\n}\nx -> y\n",
    );
    assert!(svg.contains("<linearGradient"));
    assert!(svg.contains("opacity=\"0.6\""));
    assert!(svg.contains("shadow-filter"));
    assert!(svg.contains("-3d-main"));
    assert!(svg.contains("-3d-main-mask"));
}
