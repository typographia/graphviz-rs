//! Mermaid scene extraction (T-153 migration, first slice).

use crate::dialect::emit::{attr_dict, attr_str_opt_from, collect_ops};
use crate::dialect::scene::{DiagramFamily, DialectLayout, DialectScene};
use crate::dialect_profile::DialectProfile;
use drawing_ir::{Attr, Module, RankDir};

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

pub(crate) fn mermaid_root_rankdir(module: &Module) -> Option<RankDir> {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    for op in ops {
        if op.name == "mermaid.source"
            && let Some(source) = attr_dict(op, "source")
            && let Some(dir) = attr_str_opt_from(source, "direction")
        {
            return Some(match dir.trim().to_ascii_uppercase().as_str() {
                "LR" => RankDir::Lr,
                "RL" => RankDir::Rl,
                "BT" => RankDir::Bt,
                _ => RankDir::Tb,
            });
        }
    }
    None
}

pub(crate) fn layout_options(
    module: &Module,
    base: &drawing_ir::LayoutEngineOptions,
) -> drawing_ir::LayoutEngineOptions {
    let mut options = base.clone();
    options.nodesep = 50.0;
    options.edgesep = 20.0;
    options.ranksep = 50.0;
    if let Some(rankdir) = mermaid_root_rankdir(module) {
        options.rankdir = rankdir;
    }
    options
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


pub(crate) fn mermaid_exact_non_graph_canvas(
    profile: DialectProfile,
    has_graph: bool,
    exact_canvas: Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    if profile == DialectProfile::Mermaid && has_graph {
        exact_canvas
    } else {
        None
    }
}


pub(crate) fn mermaid_skips_packet_node(
    profile: DialectProfile,
    op: Option<&drawing_ir::Operation>,
) -> bool {
    profile == DialectProfile::Mermaid
        && op.and_then(|op| match op.attrs.get("element_kind") {
            Some(Attr::Str(kind)) => Some(kind.as_str()),
            _ => None,
        }) == Some("packet")
}


pub(crate) fn materialize_non_graph_chart(
    profile: DialectProfile,
    ops: &[&drawing_ir::Operation],
    builder: &mut crate::frontends::common::DrawBuilder,
) -> Option<crate::dialect::emit::ContentLayout> {
    if profile == DialectProfile::Mermaid {
        sequence::materialize(ops, builder).or_else(|| chart::materialize(ops, builder))
    } else {
        None
    }
}

pub fn render_scene_plugin_svg(
    module: &Module,
) -> Result<String, crate::ir_lowering::DiagramLoweringError> {
    let scene = scene(module);
    let plugin = layout::MermaidFamilyLayout::for_family(scene.family);
    let placed = plugin
        .layout(&scene)
        .map_err(|error| crate::ir_lowering::DiagramLoweringError::Layout(error.to_string()))?;
    let verified = drawing_ir::VerifiedModule::verify_ref(module)
        .map_err(|errors| crate::ir_lowering::layout_input_error(&errors))?;
    let draw = crate::dialect::emit::materialize_diagram_draw_verified_with_profile_and_flip(
        &verified,
        &placed.layout,
        DialectProfile::Mermaid,
        None,
    )?;
    drawing_ir::render_svg_str_verified(&draw)
        .map_err(|err| crate::ir_lowering::DiagramLoweringError::Render(err.to_string()))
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
