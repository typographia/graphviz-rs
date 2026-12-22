use drawing_ir::{
    Attr, Module, Operation, SvgRenderError, Type, decode_bitcode, encode_bitcode, parse_generic,
    print_generic, render_svg, render_svg_str, verify_module,
};
use std::collections::BTreeMap;

fn vd(entries: Vec<(&str, Attr)>) -> Attr {
    let mut map = BTreeMap::new();
    for (k, v) in entries {
        map.insert(k.to_string(), v);
    }
    Attr::Dict(map)
}

fn with_result(mut op: Operation, next: &mut u32) -> Operation {
    let ty = op.name.clone();
    op.results.push((*next, Type::new(ty)));
    *next += 1;
    op
}

fn canvas(width: f64, height: f64, viewbox: Option<&str>) -> Attr {
    let mut entries = vec![
        ("width", Attr::float(width)),
        ("height", Attr::float(height)),
        ("unit", Attr::str("px")),
    ];
    if let Some(vb) = viewbox {
        entries.push(("viewBox", Attr::str(vb)));
    }
    vd(entries)
}

fn rect_geom(x: f64, y: f64, w: f64, h: f64) -> Attr {
    vd(vec![
        ("shape", Attr::str("rect")),
        ("x", Attr::float(x)),
        ("y", Attr::float(y)),
        ("width", Attr::float(w)),
        ("height", Attr::float(h)),
    ])
}

fn solid(color: &str) -> Attr {
    vd(vec![
        ("kind", Attr::str("solid")),
        ("color", Attr::str(color)),
    ])
}

fn stroke(color: &str, width: f64) -> Attr {
    vd(vec![
        ("color", Attr::str(color)),
        ("width", Attr::float(width)),
    ])
}

fn shape(id: &str, geom: Attr) -> Operation {
    Operation::new("draw.shape")
        .with_attr("id", Attr::str(id))
        .with_attr("geometry", geom)
}

fn scene_with(id: &str, canvas_attr: Option<Attr>, children: Vec<Operation>) -> Module {
    let mut next = 0u32;
    let children: Vec<Operation> = children
        .into_iter()
        .map(|op| with_result(op, &mut next))
        .collect();
    let mut scene = Operation::new("draw.scene")
        .with_attr("id", Attr::str(id))
        .with_region(children);
    if let Some(c) = canvas_attr {
        scene = scene.with_attr("canvas", c);
    }
    let scene = with_result(scene, &mut next);
    Module::new(vec![scene])
}

#[test]
fn scene_and_page_canvas_viewbox() {
    let mut next = 0u32;
    let page_shape = with_result(
        shape("page-shape", rect_geom(1.0, 2.0, 3.0, 4.0)),
        &mut next,
    );
    let page = with_result(
        Operation::new("draw.page")
            .with_attr("id", Attr::str("page 1"))
            .with_attr("canvas", canvas(300.0, 200.0, Some("0 0 600 400")))
            .with_region(vec![page_shape]),
        &mut next,
    );
    let scene = with_result(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("scene1"))
            .with_attr("canvas", canvas(1280.0, 720.0, Some("0 0 1280 720")))
            .with_attr("page_index", Attr::int(0))
            .with_region(vec![page]),
        &mut next,
    );
    let svg = render_svg_str(&Module::new(vec![scene])).expect("render scene");
    assert!(
        svg.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" id=\"scene1\" class=\"draw-scene\" width=\"1280\" height=\"720\" viewBox=\"0 0 1280 720\">"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<svg id=\"page_u20_1\" class=\"draw-page\" x=\"0\" y=\"0\" width=\"300\" height=\"200\" viewBox=\"0 0 600 400\">"
        ),
        "{svg}"
    );
    assert!(svg.contains("id=\"page-shape\""), "{svg}");
    assert!(svg.ends_with("</svg>\n"), "{svg}");

    // Root page without explicit viewBox derives viewBox from width/height.
    let mut next = 0u32;
    let child = with_result(shape("s", rect_geom(0.0, 0.0, 5.0, 5.0)), &mut next);
    let page = with_result(
        Operation::new("draw.page")
            .with_attr("id", Attr::str("root-page"))
            .with_attr("canvas", canvas(400.0, 300.0, None))
            .with_region(vec![child]),
        &mut next,
    );
    let svg = render_svg_str(&Module::new(vec![page])).expect("render root page");
    assert!(
        svg.contains(
            "id=\"root-page\" class=\"draw-page\" width=\"400\" height=\"300\" viewBox=\"0 0 400 300\""
        ),
        "{svg}"
    );

    // Missing canvas falls back to the deterministic 640x480 default.
    let shape_op = with_result(shape("only", rect_geom(0.0, 0.0, 5.0, 5.0)), &mut next);
    let scene = with_result(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("plain"))
            .with_region(vec![shape_op]),
        &mut next,
    );
    let svg = render_svg_str(&Module::new(vec![scene])).expect("default canvas");
    assert!(
        svg.contains("width=\"640\" height=\"480\" viewBox=\"0 0 640 480\""),
        "{svg}"
    );
}

#[test]
fn shapes_paths_fill_stroke_and_gradient() {
    let mut rect = shape("r1", rect_geom(10.0, 20.0, 100.0, 50.0))
        .with_attr(
            "fill",
            vd(vec![
                ("kind", Attr::str("solid")),
                ("color", Attr::str("#ff0000")),
                ("opacity", Attr::float(0.5)),
            ]),
        )
        .with_attr(
            "stroke",
            vd(vec![
                ("color", Attr::str("#000000")),
                ("width", Attr::float(2.0)),
                ("opacity", Attr::float(0.8)),
                (
                    "dash",
                    Attr::Array(vec![Attr::float(4.0), Attr::float(2.0)]),
                ),
                ("cap", Attr::str("round")),
                ("join", Attr::str("round")),
            ]),
        );
    rect = rect.with_attr("metadata", vd(vec![("tooltip", Attr::str("meta"))]));

    let ellipse = shape(
        "e1",
        vd(vec![
            ("shape", Attr::str("ellipse")),
            ("x", Attr::float(0.0)),
            ("y", Attr::float(0.0)),
            ("width", Attr::float(20.0)),
            ("height", Attr::float(10.0)),
        ]),
    )
    .with_attr("fill", solid("#00ff00"));

    let round_rect = shape(
        "rr",
        vd(vec![
            ("preset", Attr::str("roundRect")),
            ("x", Attr::float(0.0)),
            ("y", Attr::float(0.0)),
            ("width", Attr::float(100.0)),
            ("height", Attr::float(40.0)),
        ]),
    )
    .with_attr("fill", solid("#123456"));

    let polygon = shape(
        "poly",
        vd(vec![
            ("shape", Attr::str("polygon")),
            (
                "points",
                Attr::Array(vec![
                    Attr::Array(vec![Attr::float(0.0), Attr::float(0.0)]),
                    Attr::Array(vec![Attr::float(10.0), Attr::float(0.0)]),
                    Attr::Array(vec![Attr::float(5.0), Attr::float(10.0)]),
                ]),
            ),
        ]),
    )
    .with_attr("stroke", stroke("#0000ff", 1.0));

    let polyline = shape(
        "pl",
        vd(vec![
            ("shape", Attr::str("polyline")),
            (
                "points",
                Attr::Array(vec![
                    Attr::float(0.0),
                    Attr::float(0.0),
                    Attr::float(10.0),
                    Attr::float(10.0),
                ]),
            ),
        ]),
    )
    .with_attr("stroke", stroke("#111111", 1.0));

    let gradient = shape("g1", rect_geom(0.0, 0.0, 10.0, 10.0)).with_attr(
        "fill",
        vd(vec![
            ("kind", Attr::str("gradient")),
            (
                "stops",
                Attr::Array(vec![Attr::str("#000000:0.0"), Attr::str("#ffffff:1.0")]),
            ),
        ]),
    );

    let path = Operation::new("draw.path")
        .with_attr("id", Attr::str("p1"))
        .with_attr(
            "d",
            drawing_ir::path::encode(&[
                drawing_ir::path::PathSegment::new('M', vec![0.0, 0.0]),
                drawing_ir::path::PathSegment::new('L', vec![10.0, 10.0]),
            ]),
        )
        .with_attr("stroke", stroke("#000000", 1.5));

    let module = scene_with(
        "paint",
        Some(canvas(400.0, 300.0, None)),
        vec![rect, ellipse, round_rect, polygon, polyline, gradient, path],
    );
    let svg = render_svg_str(&module).expect("render shapes");
    assert!(
        svg.contains(
            "<rect id=\"r1\" class=\"draw-shape\" x=\"10\" y=\"20\" width=\"100\" height=\"50\" fill=\"#ff0000\" fill-opacity=\"0.5\" stroke=\"#000000\" stroke-width=\"2\" stroke-opacity=\"0.8\" stroke-dasharray=\"4 2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<ellipse id=\"e1\" class=\"draw-shape\" cx=\"10\" cy=\"5\" rx=\"10\" ry=\"5\" fill=\"#00ff00\"/>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<rect id=\"rr\" class=\"draw-shape\" x=\"0\" y=\"0\" width=\"100\" height=\"40\" rx=\"4\" ry=\"4\" fill=\"#123456\"/>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<polygon id=\"poly\" class=\"draw-shape\" points=\"0,0 10,0 5,10\" fill=\"none\" stroke=\"#0000ff\" stroke-width=\"1\"/>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<polyline id=\"pl\" class=\"draw-shape\" points=\"0,0 10,10\" fill=\"none\" stroke=\"#111111\" stroke-width=\"1\"/>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<linearGradient id=\"g1-fill\" x1=\"0%\" y1=\"0%\" x2=\"100%\" y2=\"0%\"><stop offset=\"0\" stop-color=\"#000000\"/><stop offset=\"1\" stop-color=\"#ffffff\"/></linearGradient>"
        ),
        "{svg}"
    );
    assert!(svg.contains("fill=\"url(#g1-fill)\""), "{svg}");
    assert!(
        svg.contains(
            "<path id=\"p1\" class=\"draw-path\" d=\"M 0 0 L 10 10\" fill=\"none\" stroke=\"#000000\" stroke-width=\"1.5\"/>"
        ),
        "{svg}"
    );
    // Metadata is not emitted into SVG.
    assert!(!svg.contains("meta"), "{svg}");
}

#[test]
fn group_transform_clip_z_order_and_layers() {
    let mut next = 0u32;
    let inner_a = with_result(
        shape("g_a", rect_geom(0.0, 0.0, 1.0, 1.0)).with_attr("z", Attr::int(-1)),
        &mut next,
    );
    let inner_b = with_result(
        shape("g_b", rect_geom(0.0, 0.0, 1.0, 1.0)).with_attr("z", Attr::int(5)),
        &mut next,
    );
    let group = with_result(
        Operation::new("draw.group")
            .with_attr("id", Attr::str("grp"))
            .with_attr("z", Attr::int(1))
            .with_attr(
                "layer",
                vd(vec![
                    ("stack", Attr::str("page-layers")),
                    ("group", Attr::str("layer-background")),
                    ("role", Attr::str("background")),
                    ("z", Attr::int(1)),
                ]),
            )
            .with_attr(
                "transform",
                vd(vec![
                    (
                        "translate",
                        Attr::Array(vec![Attr::float(10.0), Attr::float(20.0)]),
                    ),
                    ("rotate", Attr::float(90.0)),
                    ("mirror", Attr::bool(false)),
                ]),
            )
            .with_attr(
                "clip",
                vd(vec![
                    ("bounds", Attr::str("0 0 100 100")),
                    ("shape", Attr::str("roundRect")),
                ]),
            )
            .with_region(vec![inner_b, inner_a]),
        &mut next,
    );
    let clipped = with_result(
        shape("clipped", rect_geom(0.0, 0.0, 100.0, 40.0))
            .with_attr("clip", vd(vec![("shape", Attr::str("roundRect"))]))
            .with_attr(
                "layer",
                vd(vec![
                    ("stack", Attr::str("page-layers")),
                    ("z", Attr::int(3)),
                ]),
            ),
        &mut next,
    );
    let z10 = with_result(
        shape("z10", rect_geom(0.0, 0.0, 1.0, 1.0)).with_attr("z", Attr::int(10)),
        &mut next,
    );
    let z0 = with_result(shape("z0", rect_geom(0.0, 0.0, 1.0, 1.0)), &mut next);
    let scene = with_result(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("zscene"))
            .with_attr("canvas", canvas(200.0, 200.0, None))
            .with_region(vec![z10, clipped, group, z0]),
        &mut next,
    );
    let svg = render_svg_str(&Module::new(vec![scene])).expect("render group");

    // Stable z sort: z0 (0), clipped layer.z=3, group (1)? Wait group z=1 < 3.
    let pos_z0 = svg.find("id=\"z0\"").unwrap();
    let pos_group = svg.find("id=\"grp\"").unwrap();
    let pos_clipped = svg.find("id=\"clipped\"").unwrap();
    let pos_z10 = svg.find("id=\"z10\"").unwrap();
    assert!(
        pos_z0 < pos_group && pos_group < pos_clipped && pos_clipped < pos_z10,
        "{svg}"
    );

    assert!(
        svg.contains(
            "<g id=\"grp\" class=\"draw-group\" data-layer-stack=\"page-layers\" data-layer-group=\"layer-background\" data-layer-role=\"background\" data-layer-z=\"1\" transform=\"translate(10 20) rotate(90)\" clip-path=\"url(#grp-clip)\">"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<clipPath id=\"grp-clip\"><rect x=\"0\" y=\"0\" width=\"100\" height=\"100\" rx=\"10\" ry=\"10\"/></clipPath>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "id=\"clipped\" class=\"draw-shape\" x=\"0\" y=\"0\" width=\"100\" height=\"40\" fill=\"none\" clip-path=\"url(#clipped-clip)\" data-layer-stack=\"page-layers\" data-layer-z=\"3\""
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<clipPath id=\"clipped-clip\"><rect x=\"0\" y=\"0\" width=\"100\" height=\"40\" rx=\"4\" ry=\"4\"/></clipPath>"
        ),
        "{svg}"
    );
    let ga = svg.find("id=\"g__a\"").unwrap();
    let gb = svg.find("id=\"g__b\"").unwrap();
    assert!(ga < gb, "group children sorted by z: {svg}");
}

#[test]
fn text_lines_runs_anchor_font_and_escaping() {
    let text = Operation::new("draw.text")
        .with_attr("id", Attr::str("t1"))
        .with_attr(
            "text_layout",
            vd(vec![
                (
                    "lines",
                    Attr::Array(vec![
                        vd(vec![("text", Attr::str("Hello <world>"))]),
                        vd(vec![(
                            "runs",
                            Attr::Array(vec![
                                vd(vec![
                                    ("text", Attr::str("A & B")),
                                    (
                                        "style",
                                        vd(vec![
                                            ("font_weight", Attr::str("bold")),
                                            ("color", Attr::str("#ff0000")),
                                        ]),
                                    ),
                                ]),
                                vd(vec![("text", Attr::str(" tail"))]),
                            ]),
                        )]),
                    ]),
                ),
                ("overflow", Attr::str("reflow")),
                ("text_flow", Attr::str("split")),
            ]),
        )
        .with_attr(
            "font",
            vd(vec![
                ("family", Attr::str("Inter")),
                ("fallback", Attr::str("sans-serif")),
            ]),
        )
        .with_attr(
            "run_style",
            vd(vec![
                ("anchor", Attr::str("middle")),
                ("size", Attr::float(20.0)),
                ("x", Attr::float(100.0)),
                ("y", Attr::float(50.0)),
                ("color", Attr::str("#111111")),
            ]),
        );

    // Nested style dictionary in a run (opaque text_run is a dict with font).
    let styled_runs = Operation::new("draw.text")
        .with_attr("id", Attr::str("t2"))
        .with_attr(
            "text_layout",
            vd(vec![(
                "lines",
                Attr::Array(vec![vd(vec![(
                    "runs",
                    Attr::Array(vec![
                        vd(vec![
                            ("text", Attr::str("Big ")),
                            (
                                "font",
                                vd(vec![
                                    ("family", Attr::str("Mono")),
                                    ("size", Attr::float(30.0)),
                                ]),
                            ),
                        ]),
                        vd(vec![("text", Attr::str("small"))]),
                    ]),
                )])]),
            )]),
        )
        .with_attr(
            "run_style",
            vd(vec![
                ("anchor", Attr::str("end")),
                ("underline", Attr::bool(true)),
                ("strike", Attr::bool(true)),
                ("letter_spacing", Attr::float(1.0)),
            ]),
        )
        .with_attr(
            "hyperlink",
            vd(vec![(
                "target",
                Attr::str("https://example.test/a?b=1&c=\"q\""),
            )]),
        );

    let module = scene_with(
        "text-scene",
        Some(canvas(400.0, 200.0, None)),
        vec![text, styled_runs],
    );
    let svg = render_svg_str(&module).expect("render text");
    assert!(
        svg.contains(
            "<text id=\"t1\" class=\"draw-text\" x=\"100\" y=\"50\" font-family=\"Inter, sans-serif\" font-size=\"20\" fill=\"#111111\" text-anchor=\"middle\">"
        ),
        "{svg}"
    );
    assert!(
        svg.contains("<tspan x=\"100\" y=\"50\">Hello &lt;world&gt;</tspan>"),
        "{svg}"
    );
    // Second baseline = 50 + 20 * 1.2 = 74.
    assert!(svg.contains("<tspan x=\"100\" y=\"74\">"), "{svg}");
    assert!(
        svg.contains("<tspan font-weight=\"bold\" fill=\"#ff0000\">A &amp; B</tspan> tail"),
        "{svg}"
    );
    assert!(!svg.contains("<world>"), "{svg}");

    assert!(
        svg.contains("<a href=\"https://example.test/a?b=1&amp;c=&quot;q&quot;\">"),
        "{svg}"
    );
    assert!(
        svg.contains("font-family=\"Mono\" font-size=\"30\""),
        "{svg}"
    );
    assert!(
        svg.contains("text-decoration=\"underline line-through\""),
        "{svg}"
    );
    assert!(svg.contains("letter-spacing=\"1\""), "{svg}");
    assert!(svg.contains("text-anchor=\"end\""), "{svg}");
}

#[test]
fn image_href_embedded_placeholder_and_clip() {
    let bbox = vd(vec![
        ("x", Attr::float(5.0)),
        ("y", Attr::float(6.0)),
        ("w", Attr::float(100.0)),
        ("h", Attr::float(50.0)),
    ]);
    let href_img = Operation::new("draw.image")
        .with_attr("id", Attr::str("img1"))
        .with_attr("source", Attr::str("hero.png"))
        .with_attr("bbox", bbox.clone())
        .with_attr("crop_policy", vd(vec![("policy", Attr::str("adaptive"))]))
        .with_attr(
            "hyperlink",
            vd(vec![("target", Attr::str("https://example.test/hero"))]),
        );
    let embedded = Operation::new("draw.image")
        .with_attr("id", Attr::str("img2"))
        .with_attr("source", Attr::str("a.png"))
        .with_attr("bbox", bbox.clone())
        .with_attr("embedded", Attr::bytes(b"hello".to_vec()));
    let placeholder = Operation::new("draw.image")
        .with_attr("id", Attr::str("img3"))
        .with_attr("source", Attr::str(""))
        .with_attr("bbox", bbox.clone());
    let clipped = Operation::new("draw.image")
        .with_attr("id", Attr::str("img4"))
        .with_attr("source", Attr::str("p.png"))
        .with_attr("bbox", bbox)
        .with_attr("shape_clip", Attr::str("roundRect"));
    let module = scene_with(
        "img-scene",
        Some(canvas(300.0, 200.0, None)),
        vec![href_img, embedded, placeholder, clipped],
    );
    let svg = render_svg_str(&module).expect("render images");
    assert!(
        svg.contains("<a href=\"https://example.test/hero\">"),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<image id=\"img1\" class=\"draw-image\" x=\"5\" y=\"6\" width=\"100\" height=\"50\" href=\"hero.png\" preserveAspectRatio=\"xMidYMid slice\"/>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<image id=\"img2\" class=\"draw-image\" x=\"5\" y=\"6\" width=\"100\" height=\"50\" href=\"data:image/png;base64,aGVsbG8=\"/>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<rect id=\"img3\" class=\"draw-image\" x=\"5\" y=\"6\" width=\"100\" height=\"50\" fill=\"#f2f2f2\" stroke=\"#999999\" stroke-width=\"1\" data-placeholder=\"image\"/>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<clipPath id=\"img4-shape-clip\"><rect x=\"5\" y=\"6\" width=\"100\" height=\"50\" rx=\"5\" ry=\"5\"/></clipPath>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<image id=\"img4\" class=\"draw-image\" x=\"5\" y=\"6\" width=\"100\" height=\"50\" href=\"p.png\" clip-path=\"url(#img4-shape-clip)\"/>"
        ),
        "{svg}"
    );
}

#[test]
fn id_sanitization_escaping_and_determinism() {
    let mut next = 0u32;
    let mut children = Vec::new();
    for id in ["a b", "a_b", "1shape", "dup", "dup-2", "sh\"ape"] {
        children.push(with_result(
            shape(id, rect_geom(0.0, 0.0, 1.0, 1.0)),
            &mut next,
        ));
    }
    let text = with_result(
        Operation::new("draw.text")
            .with_attr("id", Attr::str("txt"))
            .with_attr(
                "text_layout",
                vd(vec![(
                    "lines",
                    Attr::Array(vec![vd(vec![("text", Attr::str("R&D <x> \"q\" 'a'"))])]),
                )]),
            ),
        &mut next,
    );
    let scene = with_result(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("esc"))
            .with_attr("canvas", canvas(100.0, 100.0, None))
            .with_region(children.into_iter().chain(std::iter::once(text)).collect()),
        &mut next,
    );
    let module = Module::new(vec![scene.clone()]);
    let a = render_svg_str(&module).expect("render escaping");
    let b = render_svg_str(&module).expect("render again");
    assert_eq!(a, b, "renderer must be deterministic");
    assert_eq!(render_svg(&module).unwrap(), a.as_bytes());
    for expected in [
        "id=\"a_u20_b\"",
        "id=\"a__b\"",
        "id=\"_1shape\"",
        "id=\"dup\"",
        "id=\"dup-2\"",
        "id=\"sh_u22_ape\"",
    ] {
        assert!(a.contains(expected), "missing {expected} in {a}");
    }
    assert!(a.contains("R&amp;D &lt;x&gt; \"q\" 'a'"), "{a}");
    assert!(!a.contains("<x>"), "{a}");

    // Metadata and metadata ops do not alter rendered output.
    let mut metadata_scene = scene.clone();
    metadata_scene.attrs.insert(
        "metadata".into(),
        vd(vec![("tooltip", Attr::str("changed"))]),
    );
    let meta_op = with_result(
        Operation::new("draw.metadata")
            .with_attr("id", Attr::str("meta1"))
            .with_attr("metadata", vd(vec![("tooltip", Attr::str("ignored"))])),
        &mut next,
    );
    metadata_scene.regions[0].ops.push(meta_op);
    let with_meta = render_svg_str(&Module::new(vec![metadata_scene])).expect("render metadata");
    assert_eq!(a, with_meta, "metadata must not affect output");
}

#[test]
fn connector_splines_and_anchors() {
    let spline_conn = Operation::new("draw.connector")
        .with_attr("id", Attr::str("c1"))
        .with_attr(
            "spline",
            vd(vec![(
                "points",
                Attr::Array(vec![
                    Attr::Array(vec![Attr::float(0.0), Attr::float(0.0)]),
                    Attr::Array(vec![Attr::float(10.0), Attr::float(10.0)]),
                    Attr::Array(vec![Attr::float(20.0), Attr::float(0.0)]),
                ]),
            )]),
        )
        .with_attr("stroke", stroke("#00ff00", 2.0))
        .with_attr("layer", vd(vec![("group", Attr::str("edges"))]));
    let anchor_conn = Operation::new("draw.connector")
        .with_attr("id", Attr::str("c2"))
        .with_attr(
            "source_anchor",
            vd(vec![("x", Attr::float(1.0)), ("y", Attr::float(2.0))]),
        )
        .with_attr(
            "target_anchor",
            vd(vec![("x", Attr::float(3.0)), ("y", Attr::float(4.0))]),
        );
    let module = scene_with(
        "conn-scene",
        Some(canvas(200.0, 200.0, None)),
        vec![spline_conn, anchor_conn],
    );
    let svg = render_svg_str(&module).expect("render connector");
    assert!(
        svg.contains(
            "<path id=\"c1\" class=\"draw-connector\" d=\"M0 0 L10 10 L20 0\" fill=\"none\" stroke=\"#00ff00\" stroke-width=\"2\" data-layer-group=\"edges\"/>"
        ),
        "{svg}"
    );
    assert!(
        svg.contains(
            "<path id=\"c2\" class=\"draw-connector\" d=\"M1 2 L3 4\" fill=\"none\" stroke=\"#000000\" stroke-width=\"1\"/>"
        ),
        "{svg}"
    );
}

#[test]
fn verifier_fail_closed_and_invalid_geometry_errors() {
    // Invalid module: draw.shape missing required geometry attr.
    let bad = Module::new(vec![
        Operation::new("draw.shape")
            .with_attr("id", Attr::str("bad"))
            .with_result(0, Type::new("draw.shape")),
    ]);
    match render_svg_str(&bad) {
        Err(SvgRenderError::Verify(errors)) => {
            assert!(
                errors
                    .iter()
                    .any(|e| e.message.contains("missing required attribute 'geometry'")),
                "{errors:?}"
            );
        }
        other => panic!("expected Verify error, got {other:?}"),
    }

    // Unknown op is rejected by the verifier, not silently skipped.
    let unknown = Module::new(vec![
        Operation::new("draw.unknown")
            .with_attr("id", Attr::str("u"))
            .with_result(0, Type::new("draw.shape")),
    ]);
    assert!(matches!(
        render_svg_str(&unknown),
        Err(SvgRenderError::Verify(_))
    ));

    // Non-finite float in geometry rejected by verifier.
    let nan_geom = shape(
        "nan",
        vd(vec![
            ("shape", Attr::str("rect")),
            ("x", Attr::float(f64::NAN)),
            ("y", Attr::float(0.0)),
            ("width", Attr::float(1.0)),
            ("height", Attr::float(1.0)),
        ]),
    );
    let module = scene_with("nan-scene", None, vec![nan_geom]);
    assert!(matches!(
        render_svg_str(&module),
        Err(SvgRenderError::Verify(_))
    ));

    // Non-finite typed path coordinates are rejected at render time.
    let bad_path = Module::new(vec![with_result(
        Operation::new("draw.path")
            .with_attr("id", Attr::str("p"))
            .with_attr(
                "d",
                drawing_ir::path::encode(&[
                    drawing_ir::path::PathSegment::new('M', vec![0.0, 0.0]),
                    drawing_ir::path::PathSegment::new('L', vec![f64::NAN, 10.0]),
                ]),
            ),
        &mut 0,
    )]);
    match render_svg_str(&bad_path) {
        Err(e @ SvgRenderError::InvalidGeometry { .. }) => {
            assert!(e.to_string().contains("path"), "{e}");
        }
        other => panic!("expected InvalidGeometry, got {other:?}"),
    }

    let mut next = 0u32;
    let scene = with_result(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("vb"))
            .with_attr(
                "canvas",
                vd(vec![
                    ("width", Attr::float(100.0)),
                    ("height", Attr::float(100.0)),
                    ("unit", Attr::str("px")),
                    ("viewBox", Attr::str("0 0 NaN 100")),
                ]),
            )
            .with_region(vec![]),
        &mut next,
    );
    match render_svg_str(&Module::new(vec![scene])) {
        Err(SvgRenderError::InvalidAttribute { attribute, .. }) => {
            assert_eq!(attribute, "canvas.viewBox");
        }
        other => panic!("expected InvalidAttribute canvas.viewBox, got {other:?}"),
    }
}

#[test]
fn unsupported_and_missing_geometry_errors() {
    // Schema-valid but not implemented op => UnsupportedOp.
    let chart = Operation::new("draw.chart")
        .with_attr("id", Attr::str("ch"))
        .with_attr("chart", vd(vec![("kind", Attr::str("bar"))]))
        .with_attr(
            "bbox",
            vd(vec![
                ("x", Attr::float(0.0)),
                ("y", Attr::float(0.0)),
                ("w", Attr::float(10.0)),
                ("h", Attr::float(10.0)),
            ]),
        );
    let module = scene_with("chart-scene", None, vec![chart]);
    match render_svg_str(&module) {
        Err(e @ SvgRenderError::UnsupportedOp { .. }) => {
            assert!(e.to_string().contains("draw.chart"), "{e}");
        }
        other => panic!("expected UnsupportedOp, got {other:?}"),
    }

    // Unsupported shape vocabulary.
    let weird = shape(
        "weird",
        vd(vec![
            ("shape", Attr::str("hourglass")),
            ("x", Attr::float(0.0)),
            ("y", Attr::float(0.0)),
            ("width", Attr::float(1.0)),
            ("height", Attr::float(1.0)),
        ]),
    );
    let module = scene_with("weird-scene", None, vec![weird]);
    match render_svg_str(&module) {
        Err(e @ SvgRenderError::UnsupportedGeometry { .. }) => {
            assert!(e.to_string().contains("hourglass"), "{e}");
        }
        other => panic!("expected UnsupportedGeometry, got {other:?}"),
    }

    // Missing geometry dimensions.
    let missing = shape(
        "missing",
        vd(vec![
            ("shape", Attr::str("rect")),
            ("x", Attr::float(0.0)),
            ("y", Attr::float(0.0)),
            ("width", Attr::float(10.0)),
        ]),
    );
    let module = scene_with("missing-scene", None, vec![missing]);
    assert!(matches!(
        render_svg_str(&module),
        Err(SvgRenderError::MissingGeometry { .. })
    ));

    // Layout-only missing outputs for other primitives.
    let empty_path = Module::new(vec![with_result(
        Operation::new("draw.path")
            .with_attr("id", Attr::str("p"))
            .with_attr("d", drawing_ir::path::encode(&[])),
        &mut 0,
    )]);
    assert!(matches!(
        render_svg_str(&empty_path),
        Err(SvgRenderError::MissingGeometry { .. })
    ));

    let empty_text = Module::new(vec![with_result(
        Operation::new("draw.text")
            .with_attr("id", Attr::str("t"))
            .with_attr("text_layout", vd(vec![])),
        &mut 0,
    )]);
    assert!(matches!(
        render_svg_str(&empty_text),
        Err(SvgRenderError::MissingGeometry { .. })
    ));

    let empty_connector = Module::new(vec![with_result(
        Operation::new("draw.connector").with_attr("id", Attr::str("c")),
        &mut 0,
    )]);
    assert!(matches!(
        render_svg_str(&empty_connector),
        Err(SvgRenderError::MissingGeometry { .. })
    ));

    // Invalid module shape: no root, or multiple roots.
    assert!(matches!(
        render_svg_str(&Module::new(vec![])),
        Err(SvgRenderError::InvalidModule { .. })
    ));
    let mut next = 0u32;
    let root_one = with_result(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("one"))
            .with_region(vec![]),
        &mut next,
    );
    let root_two = with_result(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("two"))
            .with_region(vec![]),
        &mut next,
    );
    assert!(matches!(
        render_svg_str(&Module::new(vec![root_one, root_two])),
        Err(SvgRenderError::InvalidModule { .. })
    ));
}

fn sample_module() -> Module {
    let mut next = 0u32;
    let shape_op = with_result(
        shape("s1", rect_geom(10.0, 20.0, 40.0, 30.0))
            .with_attr("fill", solid("#abcdef"))
            .with_attr("stroke", stroke("#123456", 1.0)),
        &mut next,
    );
    let text = with_result(
        Operation::new("draw.text")
            .with_attr("id", Attr::str("t1"))
            .with_attr(
                "text_layout",
                vd(vec![(
                    "lines",
                    Attr::Array(vec![vd(vec![("text", Attr::str("label"))])]),
                )]),
            ),
        &mut next,
    );
    let page = with_result(
        Operation::new("draw.page")
            .with_attr("id", Attr::str("pg"))
            .with_attr("canvas", canvas(200.0, 100.0, None))
            .with_region(vec![shape_op, text]),
        &mut next,
    );
    let scene = with_result(
        Operation::new("draw.scene")
            .with_attr("id", Attr::str("sc"))
            .with_attr("canvas", canvas(200.0, 100.0, Some("0 0 200 100")))
            .with_region(vec![page]),
        &mut next,
    );
    Module::new(vec![scene])
}

#[test]
fn canonical_text_and_bitcode_roundtrip_render_identically() {
    let module = sample_module();
    verify_module(&module).expect("sample verifies");
    let svg = render_svg_str(&module).expect("render sample");

    let text = print_generic(&module);
    let parsed = parse_generic(&text).expect("parse canonical text");
    verify_module(&parsed).expect("parsed module verifies");
    assert_eq!(render_svg_str(&parsed).unwrap(), svg);

    let bytes = encode_bitcode(&module).expect("encode bitcode");
    let decoded = decode_bitcode(&bytes).expect("decode bitcode");
    verify_module(&decoded).expect("decoded module verifies");
    assert_eq!(render_svg_str(&decoded).unwrap(), svg);
    assert_eq!(render_svg(&module).unwrap(), svg.as_bytes());
}

#[test]
fn root_group_and_nested_page_groups() {
    let mut next = 0u32;
    let child = with_result(shape("c", rect_geom(0.0, 0.0, 1.0, 1.0)), &mut next);
    let group = with_result(
        Operation::new("draw.group")
            .with_attr("id", Attr::str("rootgroup"))
            .with_attr("transform", vd(vec![("mirror", Attr::bool(true))]))
            .with_region(vec![child]),
        &mut next,
    );
    let svg = render_svg_str(&Module::new(vec![group])).expect("render root group");
    assert!(
        svg.contains("<g id=\"rootgroup\" class=\"draw-group\" transform=\"scale(-1 1)\">"),
        "{svg}"
    );
    assert!(svg.contains("id=\"c\""), "{svg}");
}
