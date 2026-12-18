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
    explicit.layout.node_channel = vec![None; explicit.iter_nodes().count()];
    explicit.layout.edge_channel = vec![None; explicit.edges.len()];
    explicit.layout.node_label_channel = vec![None; explicit.iter_nodes().count()];
    explicit.layout.edge_label_channel = vec![None; explicit.edges.len()];
    assert_eq!(
        first,
        svg(&explicit),
        "explicit None channels preserve bytes"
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
    g.layout.edge_channel = vec![Some(RenderChannel {
        opacity: Some(0.25),
        visible: None,
    })];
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
        anchored.layout.edge_label_anchor = vec![Some(LabelAnchor::percent(0.25))];
        let out = svg(&anchored);
        assert!(
            out.contains(">cap<"),
            "percent-anchored label rendered: {out}"
        );
    }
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
            .find(|(_, n)| n.name == "a")
            .map(|(id, _)| id)
            .expect("node a");
        let nb = g
            .iter_nodes()
            .find(|(_, n)| n.name == "b")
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
            .find(|(_, n)| n.name == "c")
            .map(|(id, _)| id)
            .expect("entering node c");
        let ch = frame.layout.node_channel[cid].expect("entering channel");
        let opacity = ch.opacity.expect("entering opacity");
        assert!(opacity > 0.0 && opacity < 1.0, "fade opacity {opacity}");
        let frame_svg = svg(&frame);
        assert!(frame_svg.contains("opacity=\""), "tween opacity in SVG");
    }
}
