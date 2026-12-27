//! Mermaid scene extraction (T-153 migration, first slice).

use crate::dialect::scene::{DiagramFamily, DialectScene};
use crate::dialect_profile::DialectProfile;
use drawing_ir::{Attr, Module};

pub(crate) mod chart;
pub mod layout;
pub(crate) mod sequence;

pub fn scene(module: &Module) -> DialectScene {
    let mut scene = DialectScene::from_module(DialectProfile::Mermaid, module);
    scene.family = family(module);
    scene
}

fn family(module: &Module) -> DiagramFamily {
    let Some(kind) = mermaid_kind(module) else {
        return DiagramFamily::Graph;
    };
    match kind.trim().to_ascii_lowercase().as_str() {
        "flowchart" | "graph" => DiagramFamily::Flowchart,
        "sequence" | "sequencediagram" => DiagramFamily::Sequence,
        "class" | "classdiagram" => DiagramFamily::Class,
        "state" | "statediagram" | "statediagram-v2" | "statediagram_v2" => DiagramFamily::State,
        "er" | "erdiagram" => DiagramFamily::Er,
        "mindmap" => DiagramFamily::Mindmap,
        "architecture" | "architecture-beta" => DiagramFamily::Architecture,
        "requirement" | "requirementdiagram" => DiagramFamily::Requirement,
        "pie" | "journey" | "timeline" | "gantt" | "gitgraph" | "sankey" | "block" | "kanban"
        | "c4" | "quadrant" | "packet" | "radar" | "treemap" | "xychart" | "venn" | "ishikawa"
        | "wardley" | "info" => DiagramFamily::Chart,
        "zenuml" => DiagramFamily::Sequence,
        _ => DiagramFamily::Graph,
    }
}

fn mermaid_kind(module: &Module) -> Option<&str> {
    let mut stack: Vec<&drawing_ir::Operation> = module.ops.iter().collect();
    while let Some(op) = stack.pop() {
        if op.name == "mermaid.source"
            && let Some(Attr::Dict(source)) = op.attrs.get("source")
            && let Some(Attr::Str(kind)) = source.get("kind")
        {
            return Some(kind);
        }
        for region in &op.regions {
            stack.extend(region.ops.iter());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use drawing_ir::{Attr, Module, Operation, Type};

    fn module_with_kind(kind: &str) -> Module {
        let source = Operation::new("mermaid.source")
            .with_attr("source", Attr::dict([("kind", Attr::str(kind))]));
        Module::new(vec![source.with_result(0, Type::new("mermaid.source"))])
    }

    #[test]
    fn mermaid_family_detects_flowchart_sequence_and_class() {
        assert_eq!(
            family(&module_with_kind("flowchart")),
            DiagramFamily::Flowchart
        );
        assert_eq!(
            family(&module_with_kind("sequence")),
            DiagramFamily::Sequence
        );
        assert_eq!(family(&module_with_kind("class")), DiagramFamily::Class);
    }

    #[test]
    fn mermaid_scene_uses_source_family_and_retains_source_module() {
        let scene = scene(&module_with_kind("state"));
        assert_eq!(scene.family, DiagramFamily::State);
        assert!(scene.source.is_some());
    }
}
