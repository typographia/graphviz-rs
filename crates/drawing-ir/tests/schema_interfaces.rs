use drawing_ir::schema_gen::{
    self, ElementOp, GeometricOp, IdentifiedOp, LayeredOp, OpDiagramNodeOp, OpDrawShapeOp,
    OpInterfaceId, OpKind, op_interfaces, op_kind, ops_with_interface,
};

const IDENTIFIED: &[&str] = &[
    "diagram.board",
    "diagram.chart",
    "diagram.cluster",
    "diagram.edge",
    "diagram.formula",
    "diagram.node",
    "diagram.page",
    "diagram.table",
    "diagram.text",
    "diagram.ui",
    "draw.chart",
    "draw.connector",
    "draw.formula",
    "draw.group",
    "draw.image",
    "draw.media",
    "draw.metadata",
    "draw.page",
    "draw.path",
    "draw.scene",
    "draw.shape",
    "draw.table",
    "draw.text",
    "layer.group",
    "layer.item",
    "layer.order",
    "layer.ref",
    "layer.stack",
    "layout.cluster",
    "layout.edge",
    "layout.item",
    "layout.node",
    "layout.page",
];

const ELEMENT: &[&str] = &[
    "diagram.cluster",
    "diagram.edge",
    "diagram.node",
    "layer.item",
    "layout.cluster",
    "layout.edge",
    "layout.item",
    "layout.node",
];

const GEOMETRIC: &[&str] = &[
    "diagram.cluster",
    "diagram.edge",
    "diagram.node",
    "diagram.page",
    "draw.chart",
    "draw.formula",
    "draw.image",
    "draw.media",
    "draw.shape",
    "draw.table",
    "layer.item",
    "layout.cluster",
    "layout.edge",
    "layout.graph",
    "layout.item",
    "layout.node",
    "layout.page",
];

const LAYERED: &[&str] = &[
    "draw.chart",
    "draw.connector",
    "draw.formula",
    "draw.group",
    "draw.image",
    "draw.media",
    "draw.path",
    "draw.shape",
    "draw.table",
    "draw.text",
    "layer.group",
    "layer.item",
    "layer.ref",
    "layer.stack",
];

fn expected(interface: OpInterfaceId) -> &'static [&'static str] {
    match interface {
        OpInterfaceId::ElementOp => ELEMENT,
        OpInterfaceId::GeometricOp => GEOMETRIC,
        OpInterfaceId::IdentifiedOp => IDENTIFIED,
        OpInterfaceId::LayeredOp => LAYERED,
    }
}

fn assert_identified<T: IdentifiedOp>() {}
fn assert_element<T: ElementOp>() {}
fn assert_geometric<T: GeometricOp>() {}
fn assert_layered<T: LayeredOp>() {}

#[test]
fn interfaces_list_exactly_the_declared_ops() {
    assert_eq!(OpInterfaceId::ALL.len(), 4);
    for interface in OpInterfaceId::ALL {
        assert_eq!(
            ops_with_interface(*interface),
            expected(*interface),
            "interface {}",
            interface.name()
        );
        assert_eq!(interface.info().name, interface.name());
        assert_eq!(OpInterfaceId::from_name(interface.name()), Some(*interface));
    }
}

#[test]
fn dispatch_agrees_with_schema() {
    for op in schema_gen::OPS {
        let set = op_interfaces(op.name);
        let kind = op_kind(op.name).expect("schema op has a generated kind");
        assert_eq!(kind.name(), op.name);
        assert_eq!(kind.info().name, op.name);
        assert_eq!(kind.interfaces(), set, "{}", op.name);
        for interface in OpInterfaceId::ALL {
            let expected = expected(*interface).contains(&op.name);
            assert_eq!(
                set.contains(*interface),
                expected,
                "{} {:?}",
                op.name,
                interface
            );
            assert_eq!(
                kind.has_interface(*interface),
                expected,
                "{} {:?}",
                op.name,
                interface
            );
            assert_eq!(
                ops_with_interface(*interface).contains(&op.name),
                expected,
                "{} {:?}",
                op.name,
                interface
            );
        }
    }
}

#[test]
fn unknown_ops_have_no_interfaces() {
    assert!(op_interfaces("diagram.bogus").is_empty());
    assert!(op_kind("diagram.bogus").is_none());
    for interface in OpInterfaceId::ALL {
        assert!(!drawing_ir::schema_gen::has_interface(
            "diagram.bogus",
            *interface
        ));
    }
}

#[test]
fn marker_impls_track_declarations() {
    assert_identified::<OpDiagramNodeOp>();
    assert_element::<OpDiagramNodeOp>();
    assert_geometric::<OpDiagramNodeOp>();
    assert_identified::<OpDrawShapeOp>();
    assert_geometric::<OpDrawShapeOp>();
    assert_layered::<OpDrawShapeOp>();
    assert_eq!(op_kind("diagram.node"), Some(OpKind::DiagramNode));
}
