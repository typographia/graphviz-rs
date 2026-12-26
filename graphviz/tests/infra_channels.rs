//! G-INF-02 publishing-channel tests: layout channel/anchor roundtrip and
//! SVG opacity/visibility/anchor rendering, with default byte parity checks.
use graphviz::cgraph::model::{LabelAnchor, RenderChannel};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};

fn layout(source: &str, engine: Engine) -> graphviz::cgraph::model::Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, engine).expect("layout");
    g
}

fn svg(g: &graphviz::cgraph::model::Graph) -> String {
    let mut out = Vec::new();
    graphviz::render::svg::render_svg(g, &mut out, false).expect("render svg");
    String::from_utf8(out).expect("utf8 svg")
}

fn text_line<'a>(svg: &'a str, text: &str) -> &'a str {
    let needle = format!(">{text}<");
    svg.lines()
        .find(|line| line.contains(&needle))
        .unwrap_or_else(|| panic!("missing text {text:?} in svg: {svg}"))
}
fn line_attr(line: &str, name: &str) -> f64 {
    let needle = format!("{name}=\"");
    let start = line
        .find(&needle)
        .unwrap_or_else(|| panic!("missing attr {name} in {line:?}"))
        + needle.len();
    let rest = &line[start..];
    let end = rest.find('"').expect("closing quote");
    rest[..end].parse::<f64>().expect("numeric attr")
}

#[test]
fn default_channels_render_byte_identically() {
    #[cfg(feature = "layout-dot")]
    let engine = Engine::Dot;
    #[cfg(not(feature = "layout-dot"))]
    let engine = Engine::Nop1;
    let base = layout("digraph G { a -> b }", engine);
    assert!(
        base.layout.node_channel.is_empty() || base.layout.node_channel.iter().all(|c| c.is_none())
    );
    assert!(
        base.layout.edge_channel.is_empty() || base.layout.edge_channel.iter().all(|c| c.is_none())
    );
    let first = svg(&base);
    assert!(
        !first.contains("opacity="),
        "default svg has no opacity attrs"
    );
    let mut explicit = layout("digraph G { a -> b }", engine);
    explicit
        .layout
        .node_channel
        .assign_filled(explicit.iter_nodes().count(), None);
    explicit
        .layout
        .edge_channel
        .assign_filled(explicit.edges.len(), None);
    explicit
        .layout
        .node_label_channel
        .assign_filled(explicit.iter_nodes().count(), None);
    explicit
        .layout
        .edge_label_channel
        .assign_filled(explicit.edges.len(), None);
    explicit.layout.root_label_channel = None;
    explicit.layout.root_label_anchor = None;
    explicit
        .layout
        .cluster_label_channels
        .assign_filled(explicit.layout.cluster_paths.len(), None);
    explicit
        .layout
        .cluster_label_anchors
        .assign_filled(explicit.layout.cluster_paths.len(), None);
    explicit
        .layout
        .node_label_anchor
        .assign_filled(explicit.iter_nodes().count(), None);
    explicit
        .layout
        .edge_label_anchor
        .assign_filled(explicit.edges.len(), None);
    assert_eq!(
        first,
        svg(&explicit),
        "explicit None channels/anchors preserve bytes"
    );
}

#[test]
fn rich_renderer_fixed_and_percent_anchors_resolve_and_prefer_fixed() {
    #[cfg(feature = "layout-dot")]
    let engine = Engine::Dot;
    #[cfg(not(feature = "layout-dot"))]
    let engine = Engine::Nop1;
    let mut g = layout(
        "digraph G { a [label=\"alpha\", xlabel=\"axl\"]; b [label=\"beta\"]; a -> b [label=\"cap\", xlabel=\"exl\", headlabel=\"hd\", taillabel=\"tl\"] }",
        engine,
    );
    let (Some(spline), Some(pos_a), Some(pos_b)) = (
        g.layout.splines.first().cloned().flatten(),
        g.layout.pos.first().copied().flatten(),
        g.layout.pos.get(1).copied().flatten(),
    ) else {
        // Nop1 without positions cannot resolve a route; fixed anchors still work.
        return;
    };
    let first = spline.list.first().map(|b| b.list[0]).unwrap_or(pos_a);
    let last = spline
        .list
        .last()
        .and_then(|b| b.list.last().copied())
        .unwrap_or(pos_b);

    // Fixed wins over percent when both are present on an edge label.
    g.layout.edge_label_pos[0] = None;
    g.layout.edge_label_set[0] = false;
    g.layout
        .edge_label_anchor
        .assign_vec(vec![Some(LabelAnchor::both(0.25, (111.0, 222.0)))]);
    let fixed = svg(&g);
    let line = text_line(&fixed, "cap");
    assert!((line_attr(line, "x") - 111.0).abs() < 1e-3, "{line}");
    assert!(
        (line_attr(line, "y") + 222.0).abs() < 20.0,
        "label should sit near fixed y: {line}"
    );

    // Percent-only anchors resolve along the routed spline.
    g.layout
        .edge_label_anchor
        .assign_vec(vec![Some(LabelAnchor::percent(0.25))]);
    let pct = svg(&g);
    let line = text_line(&pct, "cap");
    let expect_x = first.0 + 0.25 * (last.0 - first.0);
    assert!(
        (line_attr(line, "x") - expect_x).abs() < 2.0,
        "percent label x {} expected near {expect_x} ({first:?}..{last:?})",
        line_attr(line, "x")
    );

    // Fixed/percent anchors on the extra edge labels and node/root labels.
    g.layout
        .edge_xlabel_anchor
        .assign_vec(vec![Some(LabelAnchor::both(0.75, (133.0, 44.0)))]);
    g.layout
        .head_label_anchor
        .assign_vec(vec![Some(LabelAnchor::fixed((150.0, 55.0)))]);
    g.layout
        .tail_label_anchor
        .assign_vec(vec![Some(LabelAnchor::fixed((90.0, 66.0)))]);
    g.layout
        .node_label_anchor
        .assign_vec(vec![Some(LabelAnchor::both(0.5, (77.0, 21.0))), None]);
    g.layout
        .node_xlabel_anchor
        .assign_vec(vec![Some(LabelAnchor::fixed((60.0, 30.0))), None]);
    let anchored = svg(&g);
    for (text, x) in [
        ("exl", 133.0),
        ("hd", 150.0),
        ("tl", 90.0),
        ("alpha", 77.0),
        ("axl", 60.0),
    ] {
        let line = text_line(&anchored, text);
        assert!(
            (line_attr(line, "x") - x).abs() < 1e-3,
            "{text}: expected fixed x {x}, got {line}"
        );
    }

    // Non-finite anchors must not leak NaN/inf into SVG geometry.
    g.layout
        .edge_label_anchor
        .assign_vec(vec![Some(LabelAnchor::fixed((f64::NAN, f64::INFINITY)))]);
    g.layout.node_label_anchor[0] = Some(LabelAnchor::fixed((f64::NAN, 10.0)));
    let finite = svg(&g);
    assert!(
        !finite.contains("NaN") && !finite.contains("inf"),
        "non-finite anchor leaked: {finite}"
    );
    assert!(
        finite.contains(">alpha<"),
        "invalid node anchor falls back to default label placement: {finite}"
    );
}

#[test]
fn rich_renderer_honors_manual_opacity_visibility_and_anchor_channels() {
    #[cfg(feature = "layout-dot")]
    let engine = Engine::Dot;
    #[cfg(not(feature = "layout-dot"))]
    let engine = Engine::Nop1;
    let mut g = layout(
        "digraph G { a [label=\"alpha\"]; b [label=\"beta\"]; a -> b [label=\"cap\"] }",
        engine,
    );
    let n = g.iter_nodes().count();
    let nb = g.layout.node_channel.len().max(n);
    g.layout.node_channel.resize(nb, None);
    g.layout.node_label_channel.resize(nb, None);
    g.layout.node_channel[0] = Some(RenderChannel {
        opacity: Some(0.5),
        visible: None,
    });
    g.layout.node_label_channel[1] = Some(RenderChannel::hidden());
    g.layout.edge_channel.assign_vec(vec![Some(RenderChannel {
        opacity: Some(0.25),
        visible: None,
    })]);
    let rendered = svg(&g);
    assert!(
        rendered.contains("opacity=\"0.5\""),
        "node opacity: {rendered}"
    );
    assert!(
        rendered.contains("opacity=\"0.25\""),
        "edge opacity: {rendered}"
    );
    assert!(
        !rendered.contains(">beta<"),
        "hidden node label must not be emitted"
    );
    assert!(rendered.contains(">alpha<"), "visible node label remains");

    // Percent anchor resolves through the renderer when only a channel anchor
    // is published (no explicit edge label position).
    let mut anchored = layout("digraph G { a -> b [label=\"cap\"] }", engine);
    if let Some(sp) = anchored.layout.splines.first().cloned().flatten() {
        anchored.layout.splines[0] = Some(sp);
        anchored.layout.edge_label_pos[0] = None;
        anchored.layout.edge_label_set[0] = false;
        anchored
            .layout
            .edge_label_anchor
            .assign_vec(vec![Some(LabelAnchor::percent(0.25))]);
        let out = svg(&anchored);
        assert!(
            out.contains(">cap<"),
            "percent-anchored label rendered: {out}"
        );
    }
}

#[test]
fn rich_renderer_honors_root_label_anchor_and_channel() {
    #[cfg(feature = "layout-dot")]
    let engine = Engine::Dot;
    #[cfg(not(feature = "layout-dot"))]
    let engine = Engine::Nop1;
    let mut g = layout(
        "digraph G { label=\"root title\"; a [label=\"alpha\"]; }",
        engine,
    );
    g.layout.root_label_anchor = Some(LabelAnchor::both(0.4, (140.0, 88.0)));
    g.layout.root_label_channel = Some(RenderChannel::opacity(0.3));
    let out = svg(&g);
    let line = text_line(&out, "root title");
    assert!(
        (line_attr(line, "x") - 140.0).abs() < 1e-3,
        "root label fixed anchor x: {line}"
    );
    assert!(out.contains("opacity=\"0.3\""), "root label channel: {out}");
    g.layout.root_label_channel = Some(RenderChannel::hidden());
    let hidden = svg(&g);
    assert!(
        !hidden.contains(">root title<"),
        "hidden root label must not render"
    );
}

#[cfg(feature = "layout-tala")]
mod tala_channels {
    use super::*;
    use graphviz::cgraph::model::AttrCat;

    #[test]
    fn tala_layout_publishes_opacity_visibility_and_label_anchors() {
        let g = layout(
            r#"digraph G {
                "tala-seeds"="1";
                a [label="alpha", opacity=0.5];
                b [label="hidden", visible=false];
                a -> b [label="cap", xlabel="xl", headlabel="hd", taillabel="tl", opacity=0.25];
            }"#,
            Engine::Tala,
        );
        let na = g
            .iter_nodes()
            .find(|(id, _)| g.node_name(*id) == "a")
            .map(|(id, _)| id)
            .expect("node a");
        let nb = g
            .iter_nodes()
            .find(|(id, _)| g.node_name(*id) == "b")
            .map(|(id, _)| id)
            .expect("node b");
        let ch_a = g.layout.node_channel[na].expect("node a channel");
        assert_eq!(ch_a.opacity, Some(0.5));
        let ch_b = g.layout.node_channel[nb].expect("node b channel");
        assert_eq!(ch_b.visible, Some(false));
        let edge_ch = g.layout.edge_channel[0].expect("edge channel");
        assert_eq!(edge_ch.opacity, Some(0.25));
        assert!(g.layout.edge_label_anchor[0].is_some(), "main label anchor");
        assert!(g.layout.edge_xlabel_anchor[0].is_some(), "xlabel anchor");
        assert!(g.layout.head_label_anchor[0].is_some(), "head label anchor");
        assert!(g.layout.tail_label_anchor[0].is_some(), "tail label anchor");
        let anchor = g.layout.edge_label_anchor[0].unwrap();
        assert!(anchor.fixed.is_some() && anchor.percent.is_some());

        let out = svg(&g);
        assert!(
            out.contains("opacity=\"0.5\""),
            "node opacity in SVG: {out}"
        );
        assert!(out.contains("opacity=\"0.25\""), "edge opacity in SVG");
        assert!(
            !out.contains(">hidden<"),
            "visible=false node hidden in SVG"
        );
        assert!(out.contains(">alpha<"));
        assert!(
            out.contains(">cap<")
                && out.contains(">xl<")
                && out.contains(">hd<")
                && out.contains(">tl<")
        );
        let _ = AttrCat::Graph;
    }

    #[test]
    fn tala_label_percent_anchor_and_tween_channel_roundtrip() {
        let g = layout(
            r#"digraph G { "tala-seeds"="1"; a [label="A"]; b [label="B"]; a -> b [label="mid"]; }"#,
            Engine::Tala,
        );
        let anchor = g.layout.edge_label_anchor[0].expect("anchor");
        let pct = anchor.percent.expect("percent");
        assert!((0.0..=1.0).contains(&pct));
        let out = svg(&g);
        assert!(out.contains(">mid<"));

        // Continuity/tween: an entering node gets a per-frame opacity channel
        // that the SVG renderer emits as an opacity group.
        let start = layout(
            r#"digraph G { "tala-seeds"="1"; a [label="A"]; b [label="B"]; a -> b; }"#,
            Engine::Tala,
        );
        let end = layout(
            r#"digraph G { "tala-seeds"="1"; a [label="A"]; b [label="B"]; c [label="C"]; a -> b; b -> c; }"#,
            Engine::Tala,
        );
        let frame = graphviz::layout::neato::tala::tween_graph(
            &start,
            &end,
            0.1,
            graphviz::layout::neato::tala::TweenEasing::Linear,
        )
        .expect("tween frame");
        let cid = frame
            .iter_nodes()
            .find(|(id, _)| frame.node_name(*id) == "c")
            .map(|(id, _)| id)
            .expect("entering node c");
        let ch = frame.layout.node_channel[cid].expect("entering channel");
        let opacity = ch.opacity.expect("entering opacity");
        assert!(opacity > 0.0 && opacity < 1.0, "fade opacity {opacity}");
        let frame_svg = svg(&frame);
        assert!(frame_svg.contains("opacity=\""), "tween opacity in SVG");
    }

    #[test]
    fn tala_cluster_label_anchor_and_channel_render_in_svg() {
        let mut g = layout(
            r#"digraph G {
                "tala-seeds"="1";
                subgraph cluster_0 { label="group box"; a [label="A"]; }
                b [label="B"];
                a -> b;
            }"#,
            Engine::Tala,
        );
        let ci = g
            .layout
            .cluster_paths
            .iter()
            .position(|p| g.subgraph(p).name() == "cluster_0")
            .expect("cluster index");
        let nc = g.layout.cluster_paths.len();
        let baseline = svg(&g);
        assert!(baseline.contains(">group box<"), "cluster label rendered");
        let base_line = text_line(&baseline, "group box").to_string();

        // Explicit None channel/anchor vectors must preserve default bytes.
        let mut none = layout(
            r#"digraph G {
                "tala-seeds"="1";
                subgraph cluster_0 { label="group box"; a [label="A"]; }
                b [label="B"];
                a -> b;
            }"#,
            Engine::Tala,
        );
        none.layout.cluster_label_channels.assign_filled(nc, None);
        none.layout.cluster_label_anchors.assign_filled(nc, None);
        assert_eq!(
            baseline,
            svg(&none),
            "explicit None cluster channels preserve bytes"
        );

        // Fixed anchor overrides the layout-published cluster label position.
        g.layout.cluster_label_anchors.assign_vec({
            let mut v = vec![None; nc];
            v[ci] = Some(LabelAnchor::both(0.25, (123.0, 77.0)));
            v
        });
        let anchored = svg(&g);
        let line = text_line(&anchored, "group box");
        assert_ne!(line, base_line, "anchor should move the cluster label");
        assert!(
            (line_attr(line, "x") - 123.0).abs() < 1e-3,
            "cluster label x: {line}"
        );

        // Opacity channel wraps the cluster label prims.
        g.layout.cluster_label_channels.assign_vec({
            let mut v = vec![None; nc];
            v[ci] = Some(RenderChannel::opacity(0.4));
            v
        });
        let faded = svg(&g);
        assert!(faded.contains(">group box<"), "opacity keeps label");
        assert!(
            faded.contains("opacity=\"0.4\""),
            "cluster label opacity emitted: {faded}"
        );

        // Hidden channel suppresses just the cluster label text.
        g.layout.cluster_label_channels[ci] = Some(RenderChannel::hidden());
        let hidden = svg(&g);
        assert!(
            !hidden.contains(">group box<"),
            "hidden cluster label must not be emitted: {hidden}"
        );
        assert!(hidden.contains(">A<") && hidden.contains(">B<"));
    }
}
