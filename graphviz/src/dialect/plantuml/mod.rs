//! PlantUML scene extraction (T-154 migration, first slice).

use crate::dialect::scene::{DiagramFamily, DialectScene};
use crate::dialect_profile::DialectProfile;
use drawing_ir::{Attr, Module, Operation};

pub mod layout;

pub fn scene(module: &Module) -> DialectScene {
    let mut scene = DialectScene::from_module(DialectProfile::PlantUml, module);
    scene.family = family(module);
    scene
}

fn family(module: &Module) -> DiagramFamily {
    match diagram_kind(module)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "activity" => DiagramFamily::Activity,
        "sequence" => DiagramFamily::Sequence,
        "class" => DiagramFamily::Class,
        "state" => DiagramFamily::State,
        "component" => DiagramFamily::Component,
        "object" | "usecase" | "deployment" => DiagramFamily::Component,
        "er" | "entity" => DiagramFamily::Er,
        "mindmap" | "wbs" | "gantt" | "json" | "yaml" | "salt" | "ditaa" => DiagramFamily::Chart,
        _ => DiagramFamily::Graph,
    }
}

fn diagram_kind(module: &Module) -> Option<&str> {
    let mut stack: Vec<&Operation> = module.ops.iter().collect();
    while let Some(op) = stack.pop() {
        let attr = match op.name.as_str() {
            "plantuml.extension" => Some("extension"),
            "plantuml.metadata" => Some("metadata"),
            _ => None,
        };
        if let Some(attr) = attr
            && let Some(Attr::Dict(map)) = op.attrs.get(attr)
            && let Some(Attr::Str(kind)) = map.get("diagram_kind")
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
        let op = Operation::new("plantuml.extension")
            .with_attr("extension", Attr::dict([("diagram_kind", Attr::str(kind))]));
        Module::new(vec![op.with_result(0, Type::new("plantuml.extension"))])
    }

    #[test]
    fn plantuml_family_detects_activity_sequence_and_class() {
        assert_eq!(
            family(&module_with_kind("activity")),
            DiagramFamily::Activity
        );
        assert_eq!(
            family(&module_with_kind("sequence")),
            DiagramFamily::Sequence
        );
        assert_eq!(family(&module_with_kind("class")), DiagramFamily::Class);
    }

    #[test]
    fn plantuml_scene_preserves_source_for_migration() {
        let scene = scene(&module_with_kind("state"));
        assert_eq!(scene.family, DiagramFamily::State);
        assert!(scene.source.is_some());
    }
}
