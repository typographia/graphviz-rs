#![cfg(all(
    feature = "layout-dot",
    feature = "text-plantuml",
    feature = "text-mermaid",
    feature = "text-d2"
))]
//! Shared layout pipeline integration across external dialect frontends:
//! verified DiagramIR -> LayoutProblem -> GraphvizAlgorithm -> verified LayoutIR.

use drawing_ir::LayoutEngineOptions;
use drawing_ir::layout_engine::{contract, layout_diagram_module};
use graphviz::gvc::Engine;
use graphviz::layout_algorithm::GraphvizAlgorithm;

fn run_shared_layout(module: &drawing_ir::Module) -> drawing_ir::LayoutPipelineOutput {
    let output = layout_diagram_module(
        &GraphvizAlgorithm::new(Engine::Dot),
        module,
        &LayoutEngineOptions::default(),
        None,
    )
    .expect("shared layout pipeline");
    drawing_ir::verify_module(&output.layout_module).expect("verified layout IR");
    output
}

#[test]
fn shared_pipeline_layouts_d2_diagram_module() {
    let module =
        graphviz::frontends::d2::parse_d2_to_module("a -> b\na -> c: label").expect("d2 parse");
    let output = run_shared_layout(&module);
    assert_eq!(output.problem.nodes.len(), 3);
    assert_eq!(output.problem.edges.len(), 2);
    assert_eq!(output.result.nodes.len(), 3);
    assert_eq!(output.result.edges.len(), 2);
}

#[test]
fn shared_pipeline_layouts_mermaid_diagram_module() {
    let module = graphviz::frontends::mermaid::parse_mermaid_to_module(
        "flowchart LR\n  A[Start] --> B[End]\n  B --> C\n",
    )
    .expect("mermaid parse");
    let output = run_shared_layout(&module);
    assert_eq!(output.problem.nodes.len(), 3);
    assert_eq!(output.problem.edges.len(), 2);
    assert!(
        output
            .result
            .nodes
            .iter()
            .all(|n| n.x.is_finite() && n.y.is_finite())
    );
}

#[test]
fn shared_pipeline_layouts_plantuml_diagram_module() {
    let module = graphviz::frontends::plantuml::parse_plantuml_to_module(
        "@startuml\nclass A\nclass B\nA --> B : uses\n@enduml",
    )
    .expect("plantuml parse");
    let output = run_shared_layout(&module);
    assert_eq!(output.problem.nodes.len(), 2);
    assert_eq!(output.problem.edges.len(), 1);
    assert!(output.result.graph_size.x.is_finite());
}

#[test]
fn shared_pipeline_adapter_passes_layout_core_contract() {
    let engine = GraphvizAlgorithm::new(Engine::Dot);
    assert_eq!(contract::run_full_suite(&engine), Ok(()));
}
