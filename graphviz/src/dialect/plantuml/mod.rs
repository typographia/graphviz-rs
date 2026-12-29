//! PlantUML scene extraction (T-154 migration, first slice).

use crate::dialect::scene::{DiagramFamily, DialectLayout, DialectScene};
use crate::dialect_profile::DialectProfile;
use drawing_ir::{Attr, Module, Operation};

pub(crate) mod creole;
pub mod layout;
pub(crate) mod openiconic;
pub(crate) mod profile;
pub(crate) mod sprite;

pub fn scene(module: &Module) -> DialectScene {
    let mut scene = DialectScene::from_module(DialectProfile::PlantUml, module);
    scene.family = family(module);
    scene
}

fn family(module: &Module) -> DiagramFamily {
    if let Some(kind) = diagram_kind(module) {
        return family_from_kind(kind);
    }
    let ops = all_ops(module);
    // Standard PlantUML modules do not carry diagram-kind metadata unless a
    // title/direction exists.  Infer the family from semantic ops before
    // falling back to the document name or a generic graph.
    if ops.iter().any(|op| {
        op.name == "diagram.node"
            && (op.attrs.contains_key("activity") || attr_str(op, "element_kind") == Some("action"))
    }) {
        return DiagramFamily::Activity;
    }
    if ops
        .iter()
        .any(|op| op.name == "diagram.node" && attr_str(op, "element_kind") == Some("state"))
    {
        return DiagramFamily::State;
    }
    if ops
        .iter()
        .any(|op| op.name == "diagram.node" && attr_str(op, "element_kind") == Some("usecase"))
    {
        return DiagramFamily::Component;
    }
    if ops.iter().any(|op| {
        (op.name == "diagram.node"
            && matches!(
                attr_str(op, "element_kind"),
                Some("lifeline") | Some("actor")
            ))
            || (op.name == "diagram.edge" && op.attrs.contains_key("sequence"))
    }) {
        return DiagramFamily::Sequence;
    }
    if ops.iter().any(|op| {
        op.name == "diagram.node"
            && op.attrs.get("body").is_some_and(|body| match body {
                Attr::Dict(body) => attr_str_from(body, "uml_kind") == Some("entity"),
                _ => false,
            })
    }) {
        return DiagramFamily::Er;
    }
    if ops.iter().any(|op| {
        op.name == "diagram.node"
            && matches!(
                attr_str(op, "element_kind"),
                Some(
                    "component"
                        | "object"
                        | "usecase"
                        | "deployment"
                        | "artifact"
                        | "node"
                        | "frame"
                )
            )
    }) {
        return DiagramFamily::Component;
    }
    if ops
        .iter()
        .any(|op| op.name == "diagram.node" && attr_str(op, "element_kind") == Some("class"))
    {
        return DiagramFamily::Class;
    }
    if let Some(kind) = document_kind(module)
        && family_from_kind(kind) == DiagramFamily::Chart
    {
        return DiagramFamily::Chart;
    }
    for op in &ops {
        if op.name != "plantuml.extension" {
            continue;
        }
        let Some(Attr::Dict(map)) = op.attrs.get("extension") else {
            continue;
        };
        let kind = attr_str_from(map, "kind").unwrap_or("");
        let family = family_from_kind(kind);
        if family != DiagramFamily::Graph {
            return family;
        }
    }
    DiagramFamily::Graph
}

fn family_from_kind(kind: &str) -> DiagramFamily {
    let kind = kind.trim().to_ascii_lowercase();
    let base = kind.split(['.', '-']).next().unwrap_or("");
    match base {
        "activity" => DiagramFamily::Activity,
        "sequence" => DiagramFamily::Sequence,
        "class" => DiagramFamily::Class,
        "state" => DiagramFamily::State,
        "component" | "object" | "usecase" | "deployment" => DiagramFamily::Component,
        "er" | "entity" | "erd" => DiagramFamily::Er,
        "mindmap" | "wbs" | "gantt" | "json" | "yaml" | "salt" | "ditaa" | "chart"
        | "chronology" | "timing" | "pie" | "ebnf" | "nwdiag" => DiagramFamily::Chart,
        _ => DiagramFamily::Graph,
    }
}

fn all_ops<'a>(module: &'a Module) -> Vec<&'a Operation> {
    let mut out = Vec::new();
    let mut stack: Vec<&Operation> = module.ops.iter().rev().collect();
    while let Some(op) = stack.pop() {
        out.push(op);
        for region in op.regions.iter().rev() {
            stack.extend(region.ops.iter().rev());
        }
    }
    out
}

fn diagram_kind(module: &Module) -> Option<&str> {
    // Metadata `diagram_kind` is the parser's default start-kind (`class` for
    // plain `@startuml`) and is not proof of a semantic family; only explicit
    // extension metadata is authoritative here.
    for op in all_ops(module) {
        if op.name != "plantuml.extension" {
            continue;
        }
        if let Some(Attr::Dict(map)) = op.attrs.get("extension")
            && let Some(Attr::Str(kind)) = map.get("diagram_kind")
        {
            return Some(kind);
        }
    }
    None
}

fn document_kind(module: &Module) -> Option<&str> {
    module.ops.iter().find_map(|op| {
        (op.name == "diagram.document")
            .then(|| attr_str(op, "name"))
            .flatten()
    })
}

fn attr_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    attr_str_from(&op.attrs, key)
}

fn attr_str_from<'a>(
    attrs: &'a std::collections::BTreeMap<String, Attr>,
    key: &str,
) -> Option<&'a str> {
    match attrs.get(key) {
        Some(Attr::Str(value)) => Some(value),
        _ => None,
    }
}

pub fn render_scene_plugin_svg(
    module: &Module,
) -> Result<String, crate::ir_lowering::DiagramLoweringError> {
    let scene = scene(module);
    let plugin = layout::PlantUmlFamilyLayout::for_family(scene.family);
    let placed = plugin
        .layout(&scene)
        .map_err(|error| crate::ir_lowering::DiagramLoweringError::Layout(error.to_string()))?;
    let verified = drawing_ir::VerifiedModule::verify_ref(module)
        .map_err(|errors| crate::ir_lowering::layout_input_error(&errors))?;
    let draw = crate::dialect::emit::materialize_diagram_draw_verified_with_profile_and_flip(
        &verified,
        &placed.layout,
        DialectProfile::PlantUml,
        None,
    )?;
    drawing_ir::render_svg_str_verified(&draw)
        .map_err(|err| crate::ir_lowering::DiagramLoweringError::Render(err.to_string()))
}


pub(crate) fn layout_options(base: &drawing_ir::LayoutEngineOptions) -> drawing_ir::LayoutEngineOptions {
    let mut options = base.clone();
    options.nodesep = 35.0;
    options.ranksep = 60.0;
    options.engine_specific.insert(
        "fixed_node_sizes".to_string(),
        drawing_ir::EngineValue::Bool(true),
    );
    options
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
