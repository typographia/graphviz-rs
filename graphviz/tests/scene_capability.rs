#![cfg(all(
    feature = "text-d2",
    feature = "text-mermaid",
    feature = "text-plantuml"
))]

use graphviz::dialect::d2::layout::D2FamilyLayout;
use graphviz::dialect::mermaid::layout::MermaidFamilyLayout;
use graphviz::dialect::plantuml::layout::PlantUmlFamilyLayout;
use graphviz::dialect::scene::{DiagramFamily, DialectLayout};
use graphviz::dialect::style::DialectStyleResolver;
use graphviz::gvc::Engine;
use std::collections::BTreeSet;

fn assert_svg(svg: &str, label: &str) {
    assert!(svg.contains("<svg"), "{label}: missing svg root");
    assert!(svg.contains("</svg>"), "{label}: missing svg close");
}

#[test]
fn capability_registry_advertises_layout_style_and_emitter_for_each_plugin_family() {
    let caps = graphviz::dialect::capabilities();
    assert!(!caps.is_empty());
    let mut seen = BTreeSet::new();
    for cap in caps {
        assert!(
            seen.insert((cap.dialect, cap.family.as_str())),
            "duplicate capability {}/{}",
            cap.dialect,
            cap.family.as_str()
        );
        for (name, value) in [
            ("layout_plugin", cap.layout_plugin),
            ("layout_status", cap.layout_status),
            ("layout_invariant", cap.layout_invariant),
            ("style_resolver", cap.style_resolver),
            ("emitter", cap.emitter),
        ] {
            assert!(
                !value.trim().is_empty(),
                "{}/{}: empty {name}",
                cap.dialect,
                cap.family.as_str()
            );
        }
        assert!(
            matches!(cap.layout_status, "migration_shim" | "native"),
            "{}/{}: unknown layout_status {}",
            cap.dialect,
            cap.family.as_str(),
            cap.layout_status
        );
        let plugin_family = match cap.dialect {
            "d2" => D2FamilyLayout::for_family(cap.family)
                .expect("d2 plugin")
                .family(),
            "mermaid" => MermaidFamilyLayout::for_family(cap.family).family(),
            "plantuml" => PlantUmlFamilyLayout::for_family(cap.family).family(),
            other => panic!("unknown capability dialect {other}"),
        };
        assert_eq!(
            plugin_family,
            cap.family,
            "{}/{}: plugin family mismatch",
            cap.dialect,
            cap.family.as_str()
        );
        // Style ownership: the resolver exists for every profile and the
        // plugin boundary has no separate palette path.
        let _ = DialectStyleResolver::new(match cap.dialect {
            "d2" => graphviz::dialect_profile::DialectProfile::D2,
            "mermaid" => graphviz::dialect_profile::DialectProfile::Mermaid,
            "plantuml" => graphviz::dialect_profile::DialectProfile::PlantUml,
            other => panic!("unknown capability dialect {other}"),
        });
    }
}

fn check_d2(source: &str, family: DiagramFamily) {
    let module = graphviz::frontends::d2::parse_d2_to_module(source).expect("d2 parse");
    let scene = graphviz::dialect::d2::scene(&module);
    assert_eq!(scene.family, family, "d2 scene family for {source:?}");
    let plugin = D2FamilyLayout::for_family(scene.family).expect("d2 plugin");
    let placed = plugin.layout(&scene).expect("d2 scene layout");
    placed.validate_finite().expect("d2 finite layout");
    let old = graphviz::frontends::d2::render_diagram_module_svg(&module).expect("d2 old render");
    let new = graphviz::ir_lowering::render_d2_scene_plugin_svg(&module).expect("d2 scene render");
    assert_eq!(new, old, "d2 scene render parity for {source:?}");
    assert_svg(&new, "d2");
}

fn check_mermaid(source: &str, family: DiagramFamily) {
    let module =
        graphviz::frontends::mermaid::parse_mermaid_to_module(source).expect("mermaid parse");
    let scene = graphviz::dialect::mermaid::scene(&module);
    assert_eq!(scene.family, family, "mermaid scene family for {source:?}");
    let plugin = MermaidFamilyLayout::for_family(scene.family);
    let placed = plugin.layout(&scene).expect("mermaid scene layout");
    placed.validate_finite().expect("mermaid finite layout");
    let old = graphviz::ir_lowering::render_diagram_svg_with_engine(&module, None)
        .expect("mermaid old render");
    let new = graphviz::ir_lowering::render_mermaid_scene_plugin_svg(&module)
        .expect("mermaid scene render");
    assert_eq!(new, old, "mermaid scene render parity for {source:?}");
    assert_svg(&new, "mermaid");
}

fn check_plantuml(source: &str, family: DiagramFamily) {
    let module =
        graphviz::frontends::plantuml::parse_plantuml_to_module(source).expect("plantuml parse");
    let scene = graphviz::dialect::plantuml::scene(&module);
    assert_eq!(scene.family, family, "plantuml scene family for {source:?}");
    let plugin = PlantUmlFamilyLayout::for_family(scene.family);
    let placed = plugin.layout(&scene).expect("plantuml scene layout");
    placed.validate_finite().expect("plantuml finite layout");
    let old = graphviz::ir_lowering::render_diagram_svg_with_engine(&module, Some(Engine::Dot))
        .expect("plantuml old render");
    let new = graphviz::ir_lowering::render_plantuml_scene_plugin_svg(&module)
        .expect("plantuml scene render");
    assert_eq!(new, old, "plantuml scene render parity for {source:?}");
    assert_svg(&new, "plantuml");
}

#[test]
fn d2_capability_families_render_through_scene_plugins() {
    check_d2("a -> b\n", DiagramFamily::Graph);
    check_d2(
        "direction: down\ngrid-rows: 1\ngrid-columns: 2\na\nb\n",
        DiagramFamily::Grid,
    );
    check_d2(
        "grid: {\n  grid-rows: 1\n  grid-columns: 2\n  a\n  b\n}\n",
        DiagramFamily::Grid,
    );
    check_d2(
        "shape: sequence_diagram\na -> b: hello\n",
        DiagramFamily::Sequence,
    );
}

#[test]
fn mermaid_capability_families_render_through_scene_plugins() {
    check_mermaid("flowchart LR\n  A --> B\n", DiagramFamily::Flowchart);
    check_mermaid(
        "sequenceDiagram\n  Alice->>Bob: Hello\n",
        DiagramFamily::Sequence,
    );
    check_mermaid("classDiagram\n  class A\n", DiagramFamily::Class);
    check_mermaid("stateDiagram-v2\n  [*] --> A\n", DiagramFamily::State);
    check_mermaid("erDiagram\n  A ||--o{ B : has\n", DiagramFamily::Er);
    check_mermaid(
        "mindmap\n  root((root))\n    child\n",
        DiagramFamily::Mindmap,
    );
    check_mermaid(
        "architecture-beta\n  group api(cloud)[API]\n  service db(database)[DB] in api\n",
        DiagramFamily::Architecture,
    );
    check_mermaid(
        "requirementDiagram\n  requirement test {\n    id: 1\n    text: \"x\"\n    risk: high\n    verifymethod: test\n  }\n",
        DiagramFamily::Requirement,
    );
    check_mermaid("pie\n  \"A\": 1\n", DiagramFamily::Chart);
    check_mermaid(
        "xychart-beta\n  title \"x\"\n  x-axis [a, b]\n  bar [1, 2]\n",
        DiagramFamily::Chart,
    );
    check_mermaid("packet-beta\n  0-7: A\n", DiagramFamily::Chart);
    for family in [DiagramFamily::Chart, DiagramFamily::Sequence] {
        let capability = graphviz::dialect::capabilities()
            .into_iter()
            .find(|cap| cap.dialect == "mermaid" && cap.family == family)
            .expect("mermaid capability");
        assert_eq!(capability.layout_status, "native", "{family:?}");
    }
}

#[test]
fn plantuml_capability_families_render_through_scene_plugins() {
    check_plantuml(
        "@startuml\nstart\n:A;\nstop\n@enduml\n",
        DiagramFamily::Activity,
    );
    check_plantuml(
        "@startuml\nAlice -> Bob: Hello\n@enduml\n",
        DiagramFamily::Sequence,
    );
    check_plantuml("@startuml\nclass A\n@enduml\n", DiagramFamily::Class);
    check_plantuml("@startuml\nstate A\n@enduml\n", DiagramFamily::State);
    check_plantuml(
        "@startuml\ncomponent A\n@enduml\n",
        DiagramFamily::Component,
    );
    check_plantuml("@startuml\nentity E\n@enduml\n", DiagramFamily::Er);
    check_plantuml(
        "@startsalt\n{\nTitle\n[X] Feature A\n}\n@endsalt\n",
        DiagramFamily::Chart,
    );
    check_plantuml(
        "@startuml\ntitle Only title\n@enduml\n",
        DiagramFamily::Graph,
    );
    let sequence = graphviz::dialect::capabilities()
        .into_iter()
        .find(|cap| cap.dialect == "plantuml" && cap.family == DiagramFamily::Sequence)
        .expect("plantuml sequence capability");
    assert_eq!(sequence.layout_status, "native");
}

#[test]
fn native_materializer_families_skip_legacy_layout_core() {
    let mermaid_cases = [
        ("sequenceDiagram\n  Alice->>Bob: Hello\n", DiagramFamily::Sequence),
        ("pie\n  \"A\": 1\n", DiagramFamily::Chart),
    ];
    for (source, family) in mermaid_cases {
        let module = graphviz::frontends::mermaid::parse_mermaid_to_module(source)
            .expect("mermaid parse");
        let scene = graphviz::dialect::mermaid::scene(&module);
        assert_eq!(scene.family, family);
        let placed = MermaidFamilyLayout::for_family(scene.family)
            .layout(&scene)
            .expect("mermaid native layout");
        assert!(placed.layout.nodes.is_empty(), "mermaid {family:?} ran layout core");
        assert!(placed.layout.edges.is_empty(), "mermaid {family:?} ran layout core");
        assert!(
            placed.layout.clusters.is_empty(),
            "mermaid {family:?} ran layout core"
        );
    }
    let plantuml_cases = [
        ("@startuml\nAlice -> Bob: Hello\n@enduml\n", DiagramFamily::Sequence),
        (
            "@startchart\nh-axis \"Q1\", \"Q2\"\nv-axis \"V\" 0 --> 10\nbar \"A\" : 1, 2\n@endchart\n",
            DiagramFamily::Chart,
        ),
    ];
    for (source, family) in plantuml_cases {
        let module = graphviz::frontends::plantuml::parse_plantuml_to_module(source)
            .expect("plantuml parse");
        let scene = graphviz::dialect::plantuml::scene(&module);
        assert_eq!(scene.family, family);
        let placed = PlantUmlFamilyLayout::for_family(scene.family)
            .layout(&scene)
            .expect("plantuml native layout");
        assert!(placed.layout.nodes.is_empty(), "plantuml {family:?} ran layout core");
        assert!(placed.layout.edges.is_empty(), "plantuml {family:?} ran layout core");
        assert!(
            placed.layout.clusters.is_empty(),
            "plantuml {family:?} ran layout core"
        );
    }
}
