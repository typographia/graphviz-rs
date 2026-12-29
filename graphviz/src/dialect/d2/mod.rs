//! D2 scene extraction (T-152 migration, first slice).
//!
//! D2 graph/grid/sequence layout will be implemented as family plugins over
//! [`DialectScene`].  This module translates D2 root/cluster metadata into the
//! typed scene fields those plugins need, without changing the existing
//! lowering output path yet.

#[cfg(feature = "text-d2")]
pub mod bridge;
pub mod layout;
pub(crate) mod markdown;
pub(crate) mod render;

use crate::dialect::scene::{
    DiagramFamily, DialectScene, SceneContainer, SceneGridTracks, SceneLabel, SceneRole,
};
#[cfg(feature = "text-d2")]
use crate::dialect::scene::DialectLayout;
use crate::dialect::style::DialectStyleResolver;
use crate::dialect_profile::DialectProfile;
use drawing_ir::{Attr, Module, Operation};
use std::collections::BTreeMap;

pub fn scene(module: &Module) -> DialectScene {
    let mut scene = DialectScene::from_module(DialectProfile::D2, module);
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let clusters: BTreeMap<String, &Operation> = ops
        .iter()
        .filter(|op| op.name == "diagram.cluster")
        .filter_map(|op| attr_str(op, "id").map(|id| (id.to_string(), *op)))
        .collect();

    for container in &mut scene.containers {
        let Some(op) = clusters.get(&container.id) else {
            continue;
        };
        let props = d2_props(op, "d2_cluster");
        let tracks = grid_tracks(&props);
        if tracks.is_some() {
            container.role = SceneRole::GridCell;
            container.tracks = tracks;
        }
        for (key, value) in props {
            container.attrs.insert(key, value);
        }
    }

    let mut root_props = d2_root_props(&ops);
    let mut root_grid = grid_tracks(&root_props);
    if root_grid.is_none() {
        // Mirror the layout engine selection for boards whose top-level children
        // are grid panels: the synthetic root receives one grid row so the
        // scene family matches the grid engine chosen by the lowering.
        let fallback = render::d2_root_grid_props(module);
        let fallback_tracks = grid_tracks(&fallback);
        if fallback_tracks.is_some() {
            root_grid = fallback_tracks;
            for (key, value) in fallback {
                root_props.entry(key).or_insert(value);
            }
        }
    }
    let sequence = d2_root_is_sequence(&ops);
    if root_grid.is_some() || sequence {
        let style = DialectStyleResolver::new(DialectProfile::D2)
            .container_style(&Operation::new("diagram.cluster"));
        let label = ops
            .iter()
            .find(|op| op.name == "diagram.document")
            .and_then(|op| attr_str(op, "name"))
            .map(SceneLabel::new);
        let mut attrs = root_props;
        if sequence {
            attrs.insert("shape".to_string(), "sequence_diagram".to_string());
        }
        scene.root = Some(SceneContainer {
            id: "d2-root".to_string(),
            role: if root_grid.is_some() {
                SceneRole::GridCell
            } else {
                SceneRole::Container
            },
            parent: None,
            label,
            style,
            tracks: root_grid,
            attrs,
        });
        scene.family = if sequence {
            DiagramFamily::Sequence
        } else {
            DiagramFamily::Grid
        };
    }
    scene
}

fn d2_props(op: &Operation, key: &str) -> BTreeMap<String, String> {
    let Some(Attr::Dict(map)) = op.attrs.get(key) else {
        return BTreeMap::new();
    };
    let Some(Attr::Dict(props)) = map.get("props") else {
        return BTreeMap::new();
    };
    props
        .iter()
        .filter_map(|(key, value)| attr_text(value).map(|value| (key.clone(), value)))
        .collect()
}

fn d2_root_props(ops: &[&Operation]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for op in ops {
        if op.name != "d2.metadata" {
            continue;
        }
        let Some(Attr::Dict(meta)) = op.attrs.get("metadata") else {
            continue;
        };
        let Some(Attr::Dict(root)) = meta.get("root_props") else {
            continue;
        };
        for (key, value) in root {
            if key == "shape" || key.ends_with("gap") || key.starts_with("grid-") {
                if let Some(value) = attr_text(value) {
                    out.insert(key.clone(), value);
                }
            }
        }
    }
    out
}

fn d2_root_is_sequence(ops: &[&Operation]) -> bool {
    ops.iter().any(|op| {
        if op.name != "d2.metadata" {
            return false;
        }
        let Some(Attr::Dict(meta)) = op.attrs.get("metadata") else {
            return false;
        };
        let shape = match meta.get("shape") {
            Some(value) => attr_text(value),
            None => match meta.get("root_props") {
                Some(Attr::Dict(root)) => root.get("shape").and_then(attr_text),
                _ => None,
            },
        };
        shape.is_some_and(|shape| {
            matches!(
                shape.trim().replace('-', "_").to_ascii_lowercase().as_str(),
                "sequence_diagram" | "sequence"
            )
        })
    })
}

fn grid_tracks(props: &BTreeMap<String, String>) -> Option<SceneGridTracks> {
    let rows = parse_u32(props.get("grid-rows"));
    let columns = parse_u32(props.get("grid-columns"));
    let row_gap = parse_f64(props.get("vertical-gap").or_else(|| props.get("grid-gap")));
    let column_gap = parse_f64(
        props
            .get("horizontal-gap")
            .or_else(|| props.get("grid-gap")),
    );
    if rows.is_none() && columns.is_none() && row_gap.is_none() && column_gap.is_none() {
        None
    } else {
        Some(SceneGridTracks {
            rows,
            columns,
            row_gap,
            column_gap,
        })
    }
}

fn parse_u32(value: Option<&String>) -> Option<u32> {
    value?.trim().parse().ok()
}

fn parse_f64(value: Option<&String>) -> Option<f64> {
    let value = value?.trim().trim_end_matches("px").trim();
    value.parse().ok().filter(|value: &f64| value.is_finite())
}

fn attr_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value),
        _ => None,
    }
}

fn attr_text(value: &Attr) -> Option<String> {
    match value {
        Attr::Str(value) if !value.trim().is_empty() => Some(value.trim().to_string()),
        Attr::Int(value) => Some(value.to_string()),
        Attr::Float(value) if value.is_finite() => Some(value.to_string()),
        _ => None,
    }
}

fn collect_ops<'a>(ops: &'a [Operation], out: &mut Vec<&'a Operation>) {
    for op in ops {
        out.push(op);
        for region in &op.regions {
            collect_ops(&region.ops, out);
        }
    }
}

#[cfg(feature = "text-d2")]
pub fn render_scene_plugin_svg(
    module: &Module,
) -> Result<String, crate::ir_lowering::DiagramLoweringError> {
    let scene = scene(module);
    let plugin = layout::D2FamilyLayout::for_family(scene.family).ok_or_else(|| {
        crate::ir_lowering::DiagramLoweringError::Layout(format!(
            "no D2 layout plugin compiled for family {:?}",
            scene.family
        ))
    })?;
    let placed = plugin
        .layout(&scene)
        .map_err(|error| crate::ir_lowering::DiagramLoweringError::Layout(error.to_string()))?;
    let verified = drawing_ir::VerifiedModule::verify_ref(module)
        .map_err(|errors| crate::ir_lowering::layout_input_error(&errors))?;
    let d2_flip = crate::dialect::layout_flip(DialectProfile::D2, &placed.layout);
    let draw = crate::dialect::emit::materialize_diagram_draw_verified_with_profile_and_flip(
        &verified,
        &placed.layout,
        DialectProfile::D2,
        d2_flip,
    )?;
    drawing_ir::render_svg_str_verified(&draw)
        .map(crate::frontends::d2::wrap_d2_viewport)
        .map_err(|err| crate::ir_lowering::DiagramLoweringError::Render(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use drawing_ir::Type;

    fn op(name: &str, attrs: Vec<(&str, Attr)>) -> Operation {
        let mut op = Operation::new(name);
        for (key, value) in attrs {
            op = op.with_attr(key, value);
        }
        op.with_result(0, Type::new(name))
    }

    #[test]
    fn d2_root_grid_props_become_root_container_tracks() {
        let meta = op(
            "d2.metadata",
            vec![(
                "metadata",
                Attr::dict([(
                    "root_props",
                    Attr::dict([
                        ("grid-rows", Attr::str("2")),
                        ("grid-columns", Attr::str("3")),
                        ("grid-gap", Attr::str("10")),
                    ]),
                )]),
            )],
        );
        let scene = scene(&Module::new(vec![meta]));
        assert_eq!(scene.family, DiagramFamily::Grid);
        let root = scene.root.expect("root container");
        assert_eq!(root.role, SceneRole::GridCell);
        assert_eq!(
            root.tracks,
            Some(SceneGridTracks {
                rows: Some(2),
                columns: Some(3),
                row_gap: Some(10.0),
                column_gap: Some(10.0),
            })
        );
    }

    #[test]
    fn d2_cluster_grid_props_become_typed_container_tracks() {
        let cluster = op(
            "diagram.cluster",
            vec![
                ("id", Attr::str("panel")),
                (
                    "d2_cluster",
                    Attr::dict([(
                        "props",
                        Attr::dict([
                            ("grid-rows", Attr::str("2")),
                            ("grid-columns", Attr::str("4")),
                            ("horizontal-gap", Attr::str("6")),
                        ]),
                    )]),
                ),
            ],
        );
        let scene = scene(&Module::new(vec![cluster]));
        let panel = scene
            .containers
            .iter()
            .find(|container| container.id == "panel")
            .expect("panel container");
        assert_eq!(panel.role, SceneRole::GridCell);
        assert_eq!(panel.tracks.expect("tracks").columns, Some(4));
    }

    #[test]
    fn d2_sequence_root_is_classified_before_graph_layout() {
        let meta = op(
            "d2.metadata",
            vec![(
                "metadata",
                Attr::dict([("shape", Attr::str("sequence-diagram"))]),
            )],
        );
        let scene = scene(&Module::new(vec![meta]));
        assert_eq!(scene.family, DiagramFamily::Sequence);
        assert_eq!(
            scene.root.expect("sequence root").role,
            SceneRole::Container
        );
    }
}
