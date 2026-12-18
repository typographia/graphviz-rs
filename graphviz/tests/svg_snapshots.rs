//! SVG snapshot regression suite for key TALA/rich scenarios (G-ORACLE-02):
//! labels, containers, table/sql/class shapes, icon placeholders and tween
//! frames.  Snapshots live in `tests/data/svg_snapshots/` and are blessed via
//! `UPDATE_SVG_SNAPSHOTS=1 cargo test -p graphviz-rs --features layout-tala
//! --test svg_snapshots`.
#![cfg(feature = "layout-tala")]

use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use graphviz::layout::neato::tala::{TweenEasing, tween_graph};
use std::cell::RefCell;
use std::path::PathBuf;

fn render_svg(g: &mut Graph) -> String {
    let job = gvc::Job {
        engine: Engine::Tala,
        format: gvc::Format::Svg,
        diagnostics: RefCell::new(graphviz::layout::Diagnostics::default()),
        y_invert: false,
        subgraph_layouts: false,
    };
    let mut out = Vec::new();
    job.render(g, &mut out).expect("render svg");
    String::from_utf8(out).expect("utf8 svg")
}

fn layout(source: &str) -> Graph {
    let mut g = parse_dot(source).expect("parse dot");
    gvc::layout(&mut g, Engine::Tala).expect("tala layout");
    g
}

fn render_layout(source: &str) -> String {
    render_svg(&mut layout(source))
}

fn render_tween(start: &str, end: &str, t: f64) -> String {
    let start = layout(start);
    let end = layout(end);
    let mut frame = tween_graph(&start, &end, t, TweenEasing::Linear).expect("tween frame");
    render_svg(&mut frame)
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/svg_snapshots")
}

fn check_snapshot(name: &str, svg: &str) {
    assert!(svg.contains("<svg"), "{name}: not an SVG document");
    assert!(
        !svg.contains("NaN") && !svg.contains("inf"),
        "{name}: non-finite geometry in SVG"
    );
    let path = fixture_dir().join(format!("{name}.svg"));
    if std::env::var_os("UPDATE_SVG_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(fixture_dir()).expect("create snapshot dir");
        std::fs::write(&path, svg).expect("write snapshot");
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "missing snapshot {}: {e} (run with UPDATE_SVG_SNAPSHOTS=1)",
            path.display()
        )
    });
    if svg != expected {
        let first_diff = svg
            .lines()
            .zip(expected.lines())
            .position(|(a, b)| a != b)
            .map(|i| i + 1);
        panic!(
            "{name}: SVG differs from {} (first differing line: {first_diff:?}); re-bless with UPDATE_SVG_SNAPSHOTS=1 if intended",
            path.display()
        );
    }
}

const LABELS_SRC: &str = r#"digraph G {
    "tala-seeds"="1";
    label="graph title";
    direction=right;
    a [label="Alpha", xlabel="node xl", width=1.0, height=0.6];
    b [label="Beta", width=1.0, height=0.6];
    a -> b [label="edge cap", xlabel="edge xl", headlabel="head lbl", taillabel="tail lbl"];
}"#;

const CONTAINERS_SRC: &str = r#"digraph G {
    "tala-seeds"="1";
    direction=down;
    subgraph cluster_a {
        label="Left group";
        a1 [label="A1"];
        a2 [label="A2"];
        a1 -> a2;
    }
    box [shape=container, label="Container"];
    other [label="Other"];
    a2 -> other [label="out"];
    box -> a1 [label="into"];
}"#;

const TABLE_SRC: &str = r#"digraph G {
    "tala-seeds"="1";
    t [shape=sql_table, columns="id,name,email",
       headers="ID,Name,Email",
       rows="1,Alice,alice@example.com;2,Bob,bob@example.com",
       "column-widths"="40,120,160", "row-heights"="26,26", "cell-padding"="6,4",
       style=filled, fillcolor=lightblue];
    person [shape=class, label="Person", fields="name:string;age:int",
            methods="greet();sleep()", style=filled, fillcolor=lightyellow];
    out [label="consumer"];
    t -> out [tailport="name", label="consume"];
    person -> t [label="uses"];
}"#;

const ICON_SRC: &str = r#"digraph G {
    "tala-seeds"="1";
    a [label="Node", icon="missing.png", "icon-width"="40", "icon-height"="24"];
    b [label="Image", shape=image, image="photo.png", "image-width"="64", "image-height"="48"];
    a -> b;
}"#;

const TWEEN_START: &str = r#"digraph G {
    "tala-seeds"="1";
    a [label="alpha"];
    b [label="beta"];
    a -> b [label="one"];
}"#;

const TWEEN_END: &str = r#"digraph G {
    "tala-seeds"="1";
    a [label="alpha"];
    b [label="beta"];
    c [label="gamma"];
    a -> b [label="one"];
    b -> c [label="two"];
}"#;

#[test]
fn tala_label_svg_snapshot() {
    let svg = render_layout(LABELS_SRC);
    assert_eq!(svg, render_layout(LABELS_SRC), "labels: deterministic");
    for needle in [
        ">Alpha<",
        ">Beta<",
        ">edge cap<",
        ">edge xl<",
        ">head lbl<",
        ">tail lbl<",
        ">node xl<",
        ">graph title<",
    ] {
        assert!(svg.contains(needle), "labels: missing {needle} in SVG");
    }
    check_snapshot("tala_labels", &svg);
}

#[test]
fn tala_container_svg_snapshot() {
    let svg = render_layout(CONTAINERS_SRC);
    assert_eq!(
        svg,
        render_layout(CONTAINERS_SRC),
        "containers: deterministic"
    );
    assert!(
        svg.contains(">Left group<"),
        "container: cluster label missing"
    );
    assert!(
        svg.contains(">Container<"),
        "container: container label missing"
    );
    check_snapshot("tala_containers", &svg);
}

#[test]
fn tala_table_sql_class_svg_snapshot() {
    let svg = render_layout(TABLE_SRC);
    assert_eq!(svg, render_layout(TABLE_SRC), "tables: deterministic");
    assert!(
        svg.matches("<polyline").count() >= 5,
        "table/class grid lines"
    );
    assert!(svg.contains(">Person<") && svg.contains(">consumer<"));
    // Filled table/class header cells are rendered as styled polygons.
    assert!(svg.contains("fill=\"lightblue\""), "sql header styled fill");
    assert!(
        svg.contains("fill=\"lightyellow\""),
        "class header styled fill"
    );
    check_snapshot("tala_tables_class", &svg);
}

#[test]
fn tala_icon_placeholder_svg_snapshot() {
    let svg = render_layout(ICON_SRC);
    assert_eq!(svg, render_layout(ICON_SRC), "icons: deterministic");
    assert!(
        svg.contains("<!-- tala icon missing.png -->"),
        "icon placeholder marker missing: {svg}"
    );
    assert!(
        svg.contains("<!-- tala icon photo.png -->"),
        "image placeholder marker missing: {svg}"
    );
    // Geometric placeholder only: never emits an <image> raster reference.
    assert!(!svg.contains("<image"), "placeholder must not load rasters");
    assert!(
        svg.matches("<polyline").count() >= 4,
        "icon X markers missing"
    );
    check_snapshot("tala_icons", &svg);
}

#[test]
fn tala_tween_frames_svg_snapshots() {
    for (name, t) in [
        ("tala_tween_025", 0.25),
        ("tala_tween_050", 0.50),
        ("tala_tween_075", 0.75),
    ] {
        let svg = render_tween(TWEEN_START, TWEEN_END, t);
        assert_eq!(
            svg,
            render_tween(TWEEN_START, TWEEN_END, t),
            "{name}: deterministic"
        );
        assert!(
            svg.contains("opacity=\""),
            "{name}: entering node fade channel missing"
        );
        check_snapshot(name, &svg);
    }
}

const NESTED_CONTAINERS_SRC: &str = r#"digraph G {
    "tala-seeds"="1";
    direction=down;
    subgraph cluster_outer {
        label="outer";
        subgraph cluster_mid {
            label="mid";
            subgraph cluster_inner {
                label="inner";
                a; b; a -> b;
            }
            c; c -> a;
        }
        d; d -> c;
    }
    subgraph cluster_other { label="other"; x -> y; }
    e; e -> d;
    a -> x ["tail-cluster"="cluster_inner", "head-cluster"="cluster_other"];
    b -> e ["tail-cluster"="cluster_mid"];
    e -> a ["head-cluster"="cluster_inner"];
}"#;

const PAINT_SRC: &str = r#"digraph G {
    "tala-seeds"="1";
    "tala-continuity"=true;
    "tala-paint"=true;
    bgcolor="white";
    subgraph cluster_frame {
        label="Frame";
        opacity=0.5;
        a [pos="0,2"];
        b [pos="0,0"];
        s [pos="0,1", label="", style=filled, fillcolor="transparent", color="transparent", penwidth=0];
        a -> s -> b;
    }
    h [pos="2,1", style=invis, label=""];
    c [pos="2,2"];
    d [pos="2,0"];
    c -> d;
}"#;

#[test]
fn tala_nested_containers_svg_snapshot() {
    let svg = render_layout(NESTED_CONTAINERS_SRC);
    assert_eq!(
        svg,
        render_layout(NESTED_CONTAINERS_SRC),
        "nested containers: deterministic"
    );
    for name in ["outer", "mid", "inner", "other"] {
        assert!(
            svg.contains(&format!(">{name}<")),
            "missing cluster label {name}"
        );
    }
    check_snapshot("tala_nested_containers", &svg);
}

#[test]
fn tala_paint_visibility_svg_snapshot() {
    let svg = render_layout(PAINT_SRC);
    assert_eq!(svg, render_layout(PAINT_SRC), "paint: deterministic");
    assert!(
        svg.contains(r#"opacity="0.5""#),
        "cluster label opacity missing"
    );
    assert!(!svg.contains("NaN"));
    check_snapshot("tala_paint_visibility", &svg);
}
