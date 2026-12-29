//! Shared migration-shim helpers for PlantUML family layout modules.

use crate::dialect::scene::{DialectScene, PlacedScene, SceneLayoutError};
use crate::dialect_profile::DialectProfile;
use crate::gvc::Engine;
use crate::layout_algorithm::GraphvizAlgorithm;
use drawing_ir::layout_engine::{layout_diagram_module, layout_diagram_module_verified};
use drawing_ir::{LayoutEngineOptions, LayoutResult, Module, Point, VerifiedModule};

pub(super) fn empty_layout(scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
    let placed = PlacedScene::new(scene.clone(), LayoutResult::default());
    placed.validate_finite()?;
    Ok(placed)
}

pub(super) fn shim_layout(
    scene: &DialectScene,
    engine: Engine,
) -> Result<PlacedScene, SceneLayoutError> {
    let source = scene.source.as_ref().ok_or_else(|| {
        SceneLayoutError::InvalidGeometry("PlantUML migration shim needs source module".into())
    })?;
    let layout = layout_module_with_plantuml_core(source, engine)?;
    Ok(PlacedScene::new(scene.clone(), layout))
}

fn layout_module_with_plantuml_core(
    module: &Module,
    engine: Engine,
) -> Result<LayoutResult, SceneLayoutError> {
    let driver = GraphvizAlgorithm::new(engine);
    let options = crate::dialect::profile_layout_options(
        module,
        DialectProfile::PlantUml,
        &LayoutEngineOptions::default(),
    );
    let layout_input = crate::dialect::layout_input_module(module, DialectProfile::PlantUml);
    let output = match layout_input.as_ref() {
        Some(input) => layout_diagram_module(&driver, input, &options, None)
            .map_err(|error| SceneLayoutError::InvalidGeometry(error.to_string()))?,
        None => {
            let verified = VerifiedModule::verify_ref(module).map_err(|errors| {
                SceneLayoutError::InvalidGeometry(
                    errors
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; "),
                )
            })?;
            layout_diagram_module_verified(&driver, &verified, &options, None)
                .map_err(|error| SceneLayoutError::InvalidGeometry(error.to_string()))?
        }
    };
    Ok(output.result)
}

pub(super) fn shim_layout_component(
    scene: &DialectScene,
    engine: Engine,
) -> Result<PlacedScene, SceneLayoutError> {
    let source = scene.source.as_ref().ok_or_else(|| {
        SceneLayoutError::InvalidGeometry("PlantUML migration shim needs source module".into())
    })?;
    let mut layout = layout_module_with_plantuml_core(source, engine)?;
    // Java PlantUML Svek moves the LF minimum to 6 (x) / 5 (y) and adds
    // document margins, rounding the viewport up.
    const MARGIN: f64 = 5.0;
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for node in &layout.nodes {
        min_x = min_x.min(node.x - node.width / 2.0);
        min_y = min_y.min(node.y - node.height / 2.0);
        max_y = max_y.max(node.y + node.height / 2.0);
    }
    for edge in &layout.edges {
        for pt in &edge.points {
            min_x = min_x.min(pt.x);
            min_y = min_y.min(pt.y);
            max_y = max_y.max(pt.y);
        }
    }
    for cluster in &layout.clusters {
        min_x = min_x.min(cluster.x);
        min_y = min_y.min(cluster.y);
        max_y = max_y.max(cluster.y + cluster.height);
    }
    let mut node_kinds = Vec::new();
    fn collect_kinds(ops: &[drawing_ir::Operation], out: &mut Vec<String>) {
        for op in ops {
            if op.name == "diagram.node" {
                let kind = op
                    .attrs
                    .get("element_kind")
                    .and_then(|attr| match attr {
                        drawing_ir::Attr::Str(text) => Some(text.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                out.push(kind);
            }
            for region in &op.regions {
                collect_kinds(&region.ops, out);
            }
        }
    }
    collect_kinds(&source.ops, &mut node_kinds);
    let has_object = node_kinds.iter().any(|kind| kind == "object");
    let only_objects = !node_kinds.is_empty() && node_kinds.iter().all(|kind| kind == "object");
    let x_origin = if has_object && only_objects { 7.0 } else { 6.0 };
    let dx = if min_x.is_finite() { x_origin - min_x } else { 0.0 };
    let dy = if min_y.is_finite() { 5.12 + if has_object && only_objects { 0.286 } else { 0.0 } - min_y } else { 0.0 };
    let mut max_x: f64 = 0.0;
    for node in &mut layout.nodes {
        node.x += dx;
        node.y += dy;
        max_x = max_x.max(node.x + node.width / 2.0);
    }
    for edge in &mut layout.edges {
        for pt in &mut edge.points {
            pt.x += dx;
            pt.y += dy;
            max_x = max_x.max(pt.x);
        }
        for pt in [
            &mut edge.label_pos,
            &mut edge.head_label_pos,
            &mut edge.tail_label_pos,
            &mut edge.xlabel_pos,
        ]
        .into_iter()
        .flatten()
        {
            pt.x += dx;
            pt.y += dy;
            max_x = max_x.max(pt.x);
        }
    }
    for cluster in &mut layout.clusters {
        cluster.x += dx;
        cluster.y += dy;
        max_x = max_x.max(cluster.x + cluster.width);
    }
    let height = if max_y.is_finite() {
        (max_y + dy + 5.88 + if has_object && only_objects { 1.0 } else { 0.0 }).ceil()
    } else {
        0.0
    };
    layout.graph_size = Point::new((max_x + MARGIN).ceil(), height);
    let placed = PlacedScene::new(scene.clone(), layout);
    placed.validate_finite()?;
    Ok(placed)
}
