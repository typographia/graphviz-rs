//! Conventions registry tests (G-INF-04): constants/validation helpers and
//! drift checks against the engine sources that consume the attributes.
use graphviz::layout::conventions::{
    self, AttrScope, D2PORTS_ATTRS, EDGE_ATTRS, GRAPH_ATTRS, GRID_ATTRS, NODE_ATTRS, ROLES,
    SEQUENCE_ATTRS, SPECIAL_SHAPES, SpecialShape, TALA_HINT_ATTRS, TALA_PREV_ATTRS,
    TALA_TWEEN_ATTRS, canonical_role, is_container_shape, is_known_attr, known_attrs,
    special_shape, validate_attr, validate_role, validate_shape,
};

#[test]
fn vocabulary_constants_and_validation_helpers_are_typed() {
    assert_eq!(
        SPECIAL_SHAPES,
        &["table", "class", "sql_table", "container"]
    );
    assert_eq!(ROLES, &["actor", "note", "span", "group", "caption"]);
    assert_eq!(special_shape("table"), Some(SpecialShape::Table));
    assert_eq!(special_shape("SQL-TABLE"), Some(SpecialShape::SqlTable));
    assert_eq!(special_shape("class"), Some(SpecialShape::Class));
    assert_eq!(special_shape("container"), Some(SpecialShape::Container));
    assert!(is_container_shape("Container"));
    assert_eq!(validate_shape("table"), Ok(SpecialShape::Table));
    assert!(validate_shape("hexagon").is_err());
    for role in ROLES {
        assert_eq!(validate_role(role), Ok(*role), "role {role}");
    }
    assert_eq!(canonical_role("participant"), Some("actor"));
    assert_eq!(canonical_role("caption"), Some("caption"));
    assert!(validate_role("decoration").is_err());
    for scope in [AttrScope::Graph, AttrScope::Node, AttrScope::Edge] {
        for name in known_attrs(scope) {
            assert_eq!(
                validate_attr(scope, name),
                Ok(()),
                "registered {scope:?} attr {name}"
            );
            assert!(is_known_attr(scope, name));
        }
        assert!(validate_attr(scope, "totally_unrelated").is_err());
    }
    assert!(is_known_attr(AttrScope::Node, "tala-hint-custom"));
    assert!(is_known_attr(AttrScope::Edge, "tala-prev-custom"));
    assert!(is_known_attr(AttrScope::Graph, "sequence-custom"));
    assert_eq!(conventions::TALA_HINT_PREFIX, "tala-hint-");
    assert_eq!(conventions::TALA_PREV_PREFIX, "tala-prev-");
    assert_eq!(conventions::TALA_TWEEN_PREFIX, "tala-tween");
}

#[test]
fn registry_covers_required_families() {
    for name in ["shape", "tala-shape", "tala-table", "tala-container"] {
        assert!(NODE_ATTRS.contains(&name), "node attr {name}");
    }
    for name in ["role", "tala-role", "sequence-role", "sequence2-role"] {
        assert!(NODE_ATTRS.contains(&name), "role attr {name}");
    }
    for name in ["ports", "port_owner", "port_side", "tailport", "headport"] {
        assert!(
            NODE_ATTRS.contains(&name) || EDGE_ATTRS.contains(&name),
            "port attr {name}"
        );
    }
    for name in TALA_HINT_ATTRS
        .iter()
        .chain(TALA_PREV_ATTRS)
        .chain(TALA_TWEEN_ATTRS)
    {
        assert!(name.starts_with("tala-"), "tala attr {name}");
    }
    for name in ["grid-rows", "grid-columns", "grid-gap", "grid-route"] {
        assert!(GRID_ATTRS.contains(&name), "grid attr {name}");
    }
    for name in ["sequence-kind", "sequence-row", "sequence-caption-position"] {
        assert!(SEQUENCE_ATTRS.contains(&name), "sequence attr {name}");
    }
    for name in ["direction", "spacing", "paint", "port_markers"] {
        assert!(D2PORTS_ATTRS.contains(&name), "d2ports attr {name}");
    }
    for name in ["style", "opacity", "visible", "profile"] {
        assert!(GRAPH_ATTRS.contains(&name), "graph attr {name}");
    }
}

fn assert_in_source(source: &str, attr: &str, label: &str) {
    let needle = format!("\"{attr}\"");
    assert!(
        source.contains(&needle),
        "{label}: registered attr {attr} not found as a literal in engine source"
    );
}

#[test]
fn registry_matches_engine_code_usage() {
    let tala = include_str!("../src/layout/neato/tala.rs");
    let grid = include_str!("../src/layout/neato/grid.rs");
    let sequence = include_str!("../src/layout/neato/sequence.rs");
    let sequence2 = include_str!("../src/layout/neato/sequence2.rs");
    let ports = include_str!("../src/layout/neato/ports.rs");
    let layout_mod = include_str!("../src/layout/mod.rs");
    let sequence_all = format!("{sequence}\n{sequence2}\n{tala}");
    for attr in TALA_HINT_ATTRS
        .iter()
        .chain(TALA_PREV_ATTRS)
        .chain(TALA_TWEEN_ATTRS)
    {
        assert_in_source(tala, attr, "tala");
    }
    for attr in GRID_ATTRS {
        assert_in_source(grid, attr, "grid");
    }
    for attr in SEQUENCE_ATTRS {
        assert_in_source(&sequence_all, attr, "sequence");
    }
    for attr in D2PORTS_ATTRS {
        assert_in_source(ports, attr, "d2ports");
    }
    for attr in ["style", "opacity", "visible"] {
        assert_in_source(layout_mod, attr, "layout channels");
    }
    for shape in SPECIAL_SHAPES {
        assert!(
            tala.contains(shape) || conventions::special_shape(shape).is_some(),
            "special shape {shape}"
        );
    }
    for role in ROLES {
        assert!(
            sequence_all.contains(role) || tala.contains(role),
            "role {role}"
        );
    }
}
