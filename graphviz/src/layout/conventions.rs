//! Named layout attribute conventions registry (G-INF-04).
//!
//! Frontends and engines share a small vocabulary of DOT attributes that are
//! not part of core cgraph: table/class/container shapes, sequence roles,
//! named ports, TALA hints/continuity/tween attrs, and d2 grid/sequence/ports
//! options.  This module is the single code-level registry of those names and
//! enum vocabularies; engines and tests use the constants/validation helpers
//! instead of scattering string literals.

/// Attribute scope in a DOT graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrScope {
    Graph,
    Node,
    Edge,
}

/// Special node shape family handled by d2/TALA shape models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecialShape {
    Table,
    Class,
    SqlTable,
    Container,
}

/// Canonical special shape names (aliases accepted by special_shape).
pub const SPECIAL_SHAPES: &[&str] = &["table", "class", "sql_table", "container"];
/// Canonical sequence roles.
pub const ROLES: &[&str] = &["actor", "note", "span", "group", "caption"];
pub const TALA_HINT_PREFIX: &str = "tala-hint-";
pub const TALA_PREV_PREFIX: &str = "tala-prev-";
pub const TALA_TWEEN_PREFIX: &str = "tala-tween";

/// Parse a special table/class/sql/container shape name or supported alias.
pub fn special_shape(raw: &str) -> Option<SpecialShape> {
    let norm = raw.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    match norm.as_str() {
        "table" | "table_node" | "table_node_shape" => Some(SpecialShape::Table),
        "sql_table" | "sqltable" | "sql" | "sql_table_shape" => Some(SpecialShape::SqlTable),
        "class" | "class_box" | "classbox" | "uml_class" | "class_shape" => {
            Some(SpecialShape::Class)
        }
        "container" => Some(SpecialShape::Container),
        _ => None,
    }
}

pub fn is_container_shape(raw: &str) -> bool {
    special_shape(raw) == Some(SpecialShape::Container)
}

/// Canonical sequence role value (captions/groups remain distinct roles).
pub fn canonical_role(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "actor" | "participant" | "lifeline" => Some("actor"),
        "note" => Some("note"),
        "span" | "activation" | "life" | "lifetime" => Some("span"),
        "group" | "group-caption" | "group_caption" => Some("group"),
        "caption" => Some("caption"),
        _ => None,
    }
}

/// Graph-level attributes accepted by shared convention-aware engines.
pub const GRAPH_ATTRS: &[&str] = &[
    "style",
    "opacity",
    "visible",
    "direction",
    "layout",
    "rankdir",
    "nodesep",
    "ranksep",
    "overlap",
    "splines",
    "profile",
    "tail-cluster",
    "head-cluster",
    "tail-container",
    "head-container",
    "tala-shape",
    "shape",
];

/// Node-level attributes accepted by shared convention-aware engines.
pub const NODE_ATTRS: &[&str] = &[
    "shape",
    "tala-shape",
    "tala-table",
    "tala-table-kind",
    "table-shape",
    "node-table-shape",
    "tala-class",
    "class",
    "sql-table",
    "tala-container",
    "container",
    "role",
    "tala-role",
    "sequence-role",
    "sequence2-role",
    "sequence_role",
    "sequence-role-resolved",
    "tala-role-resolved",
    "tala-sequence-role",
    "ports",
    "port",
    "port_owner",
    "port_of",
    "port_side",
    "port_marker",
    "port_markers",
    "port_labels",
    "style",
    "opacity",
    "visible",
    "xlabel",
    "cell-label-pos",
    "grid-panel",
    "tala-pin",
    "tala-fill-pattern",
    "tala-nonbody",
    "tala-host-width",
    "tala-host-height",
    "tala-nested-hints",
    "tala-continuity",
    "tala-export-previous",
    "tala-paint",
    "tala-seeds",
    "tala-tween",
    "tala-tween-easing",
    "tala-layout",
    "tala-grid",
    "tala-sequence",
    "tala-sequence-layout",
];

/// Edge-level attributes accepted by shared convention-aware engines.
pub const EDGE_ATTRS: &[&str] = &[
    "label",
    "xlabel",
    "headlabel",
    "taillabel",
    "tailport",
    "headport",
    "tail-port",
    "head-port",
    "tail_port",
    "head_port",
    "ports",
    "tail-cluster",
    "head-cluster",
    "tail-container",
    "head-container",
    "style",
    "opacity",
    "visible",
    "dir",
    "branch",
    "cycle",
    "cycle_group",
    "grid-route",
    "tala-hint-rigid",
    "tala-hint-reuse",
    "tala-hint-width",
    "tala-hint-height",
    "tala-hint-inherit",
    "tala-prev-pos",
    "tala-prev-route",
    "tala-prev-box",
    "tala-prev-seeds",
    "tala-prev-direction",
    "tala-prev-label",
    "tala-prev-xlabel",
    "tala-prev-head-label",
    "tala-prev-tail-label",
    "tala-tween",
    "tala-tween-easing",
    "tala-continuity",
    "tala-export-previous",
    "tala-paint",
    "sequence-role",
    "sequence2-role",
    "sequence-kind",
    "sequence-type",
    "sequence-actor",
    "sequence-lane",
    "sequence-row",
    "sequence-rows",
    "sequence-note",
    "sequence-span",
    "sequence-group",
    "sequence-activation",
    "sequence-start",
    "sequence-end",
    "sequence-lifeline-top",
    "sequence-lifeline-bottom",
    "sequence-caption-position",
    "sequence-caption-gap",
    "sequence-caption-shift",
    "sequence-label-position",
    "sequence-label-offset",
    "sequence-width",
    "sequence-orthogonal",
    "sequence-slanted",
    "sequence-in-flight",
    "sequence-overtaking",
    "sequence-shared-row",
    "sequence-balance",
    "sequence-delay",
    "sequence-drop",
];

/// TALA nested hint attrs (cluster/node/edge hints).
pub const TALA_HINT_ATTRS: &[&str] = &[
    "tala-hint-rigid",
    "tala-hint-reuse",
    "tala-hint-width",
    "tala-hint-height",
    "tala-hint-inherit",
    "tala-host-width",
    "tala-host-height",
    "tala-nested-hints",
];

/// TALA continuity/export previous attrs.
pub const TALA_PREV_ATTRS: &[&str] = &[
    "tala-prev-pos",
    "tala-prev-route",
    "tala-prev-box",
    "tala-prev-seeds",
    "tala-prev-direction",
    "tala-prev-label",
    "tala-prev-xlabel",
    "tala-prev-head-label",
    "tala-prev-tail-label",
];

/// TALA tween/continuity option attrs.
pub const TALA_TWEEN_ATTRS: &[&str] = &[
    "tala-tween",
    "tala-tween-easing",
    "tala-continuity",
    "tala-export-previous",
];

/// Grid engine graph/node/edge attrs.
pub const GRID_ATTRS: &[&str] = &[
    "grid-rows",
    "grid-columns",
    "grid-gap",
    "gap",
    "horizontal-gap",
    "vertical-gap",
    "grid-bar-routes",
    "grid-blocked-routes",
    "grid-captions",
    "grid-cell-labels",
    "grid-clearance",
    "grid-hints",
    "grid-panel",
    "grid-route",
    "cell-label-pos",
];

/// Sequence / sequence2 engine attrs.
pub const SEQUENCE_ATTRS: &[&str] = &[
    "sequence-role",
    "sequence2-role",
    "sequence-role-resolved",
    "tala-sequence-role",
    "sequence-kind",
    "sequence-type",
    "sequence-actor",
    "sequence-lane",
    "sequence-row",
    "sequence-rows",
    "sequence-note",
    "sequence-span",
    "sequence-group",
    "sequence-activation",
    "sequence-start",
    "sequence-end",
    "sequence-lifeline-top",
    "sequence-lifeline-bottom",
    "sequence-caption-position",
    "sequence-caption-side",
    "sequence-caption-gap",
    "sequence-caption-shift",
    "sequence-label-position",
    "sequence-label-offset",
    "sequence-label-offset-y",
    "sequence-width",
    "sequence2-width",
    "sequence-orthogonal",
    "sequence-slanted",
    "sequence-in-flight",
    "sequence-overtaking",
    "sequence-shared-row",
    "sequence-balance",
    "sequence-delay",
    "sequence-drop",
    "actor_gap",
    "message_gap",
    "lane_step",
    "max-width",
    "sequence-actor-gap",
    "sequence-message-gap",
    "sequence-lane-step",
    "sequence-row-step",
    "sequence-inward",
    "sequence-concurrent",
];

/// d2-ports engine attrs.
pub const D2PORTS_ATTRS: &[&str] = &[
    "direction",
    "spacing",
    "paint",
    "cycle_radius",
    "branch_gap",
    "ports",
    "port",
    "port_owner",
    "port_of",
    "port_side",
    "port_marker",
    "port_markers",
    "port_labels",
    "cycle",
    "cycle_group",
    "branch",
    "dir",
    "shape",
];

pub fn known_attrs(scope: AttrScope) -> &'static [&'static str] {
    match scope {
        AttrScope::Graph => GRAPH_ATTRS,
        AttrScope::Node => NODE_ATTRS,
        AttrScope::Edge => EDGE_ATTRS,
    }
}

/// True when name is in the scope registry or one of the documented prefixed
/// families (tala-hint-*, tala-prev-*, sequence-*, grid-*).
pub fn is_known_attr(scope: AttrScope, name: &str) -> bool {
    known_attrs(scope).contains(&name)
        || name.starts_with("tala-hint-")
        || name.starts_with("tala-prev-")
        || name.starts_with("grid-")
        || name.starts_with("sequence-")
        || name.starts_with("port_")
}

/// Validation helper: reject names outside the documented conventions for a
/// scope.  Engines that pass arbitrary DOT attributes through may use this
/// only for the convention families they interpret.
pub fn validate_attr(scope: AttrScope, name: &str) -> Result<(), String> {
    if is_known_attr(scope, name) {
        return Ok(());
    }
    Err(format!(
        "attribute '{name}' is not in the {scope:?} conventions registry"
    ))
}

pub fn validate_shape(raw: &str) -> Result<SpecialShape, String> {
    special_shape(raw).ok_or_else(|| {
        format!(
            "shape '{raw}' is not one of the special shape family ({})",
            SPECIAL_SHAPES.join(", ")
        )
    })
}

pub fn validate_role(raw: &str) -> Result<&'static str, String> {
    canonical_role(raw).ok_or_else(|| {
        format!(
            "role '{raw}' is not one of the sequence roles ({})",
            ROLES.join(", ")
        )
    })
}
