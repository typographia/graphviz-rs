use drawing_ir::incremental::{IncrementalError, ModuleEditor, operation_identity};
use drawing_ir::{
    Attr, ChunkId, ChunkKind, ElementId, LayoutGraph, LayoutNode, Operation, StorageModule, Type,
    parse_generic, print_generic, verify_module,
};

fn canvas() -> Attr {
    Attr::dict([
        ("width", Attr::float(320.0)),
        ("height", Attr::float(200.0)),
        ("unit", Attr::str("px")),
        ("viewBox", Attr::str("0 0 320 200")),
    ])
}

fn document_op(ssa: u32) -> Operation {
    Operation::new("diagram.document")
        .with_attr("kind", Attr::str("d2"))
        .with_attr("name", Attr::str("root"))
        .with_attr("source_frontend", Attr::str("incremental-test"))
        .with_attr("canvas", canvas())
        .with_region(Vec::new())
        .with_result(ssa, Type::new("diagram.document"))
}

fn page_op() -> Operation {
    Operation::new("diagram.page")
        .with_attr("id", Attr::str("page:0"))
        .with_attr("document_id", Attr::str("root"))
        .with_attr("canvas", canvas())
}

fn node_op(id: &str, label: &str) -> Operation {
    Operation::new("diagram.node")
        .with_attr("page_id", Attr::str("page:0"))
        .with_attr("id", Attr::str(id))
        .with_attr("label", Attr::str(label))
        .with_attr(
            "size",
            Attr::dict([("width", Attr::float(40.0)), ("height", Attr::float(20.0))]),
        )
}

#[test]
fn incremental_build_preserves_identity_order_and_ssa() {
    let mut editor = ModuleEditor::new();
    let doc_ssa = editor.alloc_value();
    editor.upsert_root(document_op(doc_ssa));
    let page_ssa = editor
        .upsert_in_region("diagram.document", "root", 0, page_op())
        .expect("insert page");
    assert_eq!(page_ssa, 1);
    let n1_ssa = editor
        .upsert_in_region("diagram.document", "root", 0, node_op("n1", "Alpha"))
        .expect("insert n1");
    let n2_ssa = editor
        .upsert_in_region("diagram.document", "root", 0, node_op("n2", "Beta"))
        .expect("insert n2");
    assert_eq!((n1_ssa, n2_ssa), (2, 3));

    let module = editor.module().clone();
    verify_module(&module).expect("incremental module verifies");
    assert_eq!(
        editor
            .find("diagram.node", "n1")
            .and_then(|op| match op.attrs.get("label") {
                Some(Attr::Str(s)) => Some(s.as_str()),
                _ => None,
            }),
        Some("Alpha")
    );
    assert_eq!(
        editor.find("diagram.document", "root").unwrap().regions[0]
            .ops
            .len(),
        3
    );

    // Replace an existing operation by identity: position and SSA stay stable.
    let replaced = editor
        .upsert_in_region("diagram.document", "root", 0, node_op("n1", "Alpha 2"))
        .expect("replace n1");
    assert_eq!(replaced, 2, "replacement inherits old result SSA id");
    let doc = editor.find("diagram.document", "root").unwrap();
    assert_eq!(
        doc.regions[0].ops[1].results,
        vec![(2, Type::new("diagram.node"))]
    );
    match doc.regions[0].ops[1].attrs.get("label") {
        Some(Attr::Str(s)) => assert_eq!(s, "Alpha 2"),
        other => panic!("label missing: {other:?}"),
    }

    // Attribute-level edits and removals do not renumber or reorder.
    editor
        .set_attr("diagram.node", "n1", "shape", Attr::str("circle"))
        .expect("set attr");
    assert_eq!(
        operation_identity(editor.find("diagram.node", "n1").unwrap()),
        Some(("diagram.node".into(), "n1".into()))
    );
    editor
        .remove_attr("diagram.node", "n1", "shape")
        .expect("remove attr");
    assert!(
        !editor
            .find("diagram.node", "n1")
            .unwrap()
            .attrs
            .contains_key("shape")
    );

    // Removing a middle op keeps siblings' SSA ids; next allocation stays monotonic.
    let removed = editor.remove("diagram.node", "n2").expect("remove n2");
    assert_eq!(removed.results[0].0, 3);
    assert!(editor.find("diagram.node", "n2").is_none());
    let n3_ssa = editor
        .upsert_in_region("diagram.document", "root", 0, node_op("n3", "Gamma"))
        .expect("insert n3");
    assert_eq!(n3_ssa, 4, "removed SSA id is not reused");

    let mut module = editor.into_module();
    verify_module(&module).expect("edited module verifies");
    module.clear_spans();
    let text = print_generic(&module);
    let mut roundtrip = parse_generic(&text).expect("canonical roundtrip");
    roundtrip.clear_spans();
    assert_eq!(roundtrip, module);
}

#[test]
fn incremental_editor_matches_layout_bridge_modules() {
    let graph = LayoutGraph {
        nodes: vec![
            LayoutNode {
                id: "a".into(),
                parent: None,
                width: 100.0,
                height: 50.0,
                label: Some("A".into()),
                ports: Vec::new(),
            },
            LayoutNode {
                id: "b".into(),
                parent: None,
                width: 100.0,
                height: 50.0,
                label: Some("B".into()),
                ports: Vec::new(),
            },
        ],
        edges: Vec::new(),
        clusters: Vec::new(),
    };
    let module = graph.to_diagram_module().expect("layout bridge module");
    verify_module(&module).expect("bridge module verifies");
    let mut editor = ModuleEditor::from_module(module);
    let next = editor.alloc_value();
    assert_eq!(next, 4, "allocator continues above existing SSA ids");
    // Root-level upsert of a layout-bridge node by id keeps its SSA/order.
    let node_ssa = editor.upsert_root(
        Operation::new("diagram.node")
            .with_attr("page_id", Attr::str("page"))
            .with_attr("id", Attr::str("a"))
            .with_attr("label", Attr::str("A updated")),
    );
    assert_eq!(node_ssa, 2);
    verify_module(editor.module()).expect("root edit verifies");
}

#[test]
fn incremental_errors_are_structured() {
    let mut editor = ModuleEditor::new();
    let doc_ssa = editor.alloc_value();
    editor.upsert_root(document_op(doc_ssa));
    assert_eq!(
        editor.edit("diagram.node", "missing", |_| {}),
        Err(IncrementalError::OpNotFound {
            name: "diagram.node".into(),
            id: "missing".into()
        })
    );
    assert_eq!(
        editor.upsert_in_region("diagram.document", "root", 5, page_op()),
        Err(IncrementalError::RegionNotFound {
            name: "diagram.document".into(),
            id: "root".into(),
            region: 5
        })
    );
    assert_eq!(
        editor.remove("diagram.node", "missing"),
        Err(IncrementalError::OpNotFound {
            name: "diagram.node".into(),
            id: "missing".into()
        })
    );
}

#[test]
fn incremental_index_stays_correct_after_remove_and_identity_edit() {
    let mut doc = document_op(0);
    doc.regions[0].ops = (0..6)
        .map(|i| node_op(&format!("n{i}"), &format!("N{i}")))
        .collect();
    let mut editor = ModuleEditor::from_module(drawing_ir::Module::new(vec![doc]));

    // Removing a middle sibling shifts later child indices: the index must
    // still resolve every surviving op to its new path.
    let removed = editor.remove("diagram.node", "n2").expect("remove n2");
    assert_eq!(removed.attrs.get("id"), Some(&Attr::str("n2")));
    assert!(editor.find("diagram.node", "n2").is_none());
    for i in [0, 1, 3, 4, 5] {
        let op = editor
            .find("diagram.node", &format!("n{i}"))
            .unwrap_or_else(|| panic!("n{i} must remain addressable"));
        assert_eq!(op.attrs.get("label"), Some(&Attr::str(format!("N{i}"))));
    }
    let doc = editor.find("diagram.document", "root").unwrap();
    assert_eq!(doc.regions[0].ops.len(), 5);
    assert_eq!(
        doc.regions[0].ops[2].attrs.get("id"),
        Some(&Attr::str("n3"))
    );

    // Editing identity through the generic closure path re-derives the index.
    editor
        .edit("diagram.node", "n3", |op| {
            op.attrs.insert("id".into(), Attr::str("n3-renamed"));
        })
        .expect("rename n3");
    assert!(editor.find("diagram.node", "n3").is_none());
    assert!(editor.find("diagram.node", "n3-renamed").is_some());

    // Nested regions still index and address correctly after all of the above.
    editor
        .set_attr("diagram.node", "n5", "shape", Attr::str("circle"))
        .expect("set attr on shifted op");
    assert_eq!(
        editor
            .find("diagram.node", "n5")
            .unwrap()
            .attrs
            .get("shape"),
        Some(&Attr::str("circle"))
    );
}

#[test]
fn incremental_editor_large_module_lookups_and_edits_are_fast() {
    const N: usize = 10_000;
    let nodes: Vec<Operation> = (0..N)
        .map(|i| node_op(&format!("n{i}"), &format!("N{i}")))
        .collect();
    let mut doc = document_op(0);
    doc.regions[0].ops = nodes;

    let build_started = std::time::Instant::now();
    let mut editor = ModuleEditor::from_module(drawing_ir::Module::new(vec![doc]));
    let build_elapsed = build_started.elapsed();

    // Correctness: every op is reachable through the index with the right label.
    for i in [0, 1, N / 2, N - 2, N - 1] {
        let op = editor
            .find("diagram.node", &format!("n{i}"))
            .unwrap_or_else(|| panic!("n{i} must be addressable"));
        assert_eq!(op.attrs.get("label"), Some(&Attr::str(format!("N{i}"))));
    }

    let lookups = 50_000usize;
    let lookup_started = std::time::Instant::now();
    let mut found = 0usize;
    for k in 0..lookups {
        if editor
            .find("diagram.node", &format!("n{}", k % N))
            .is_some()
        {
            found += 1;
        }
    }
    let lookup_elapsed = lookup_started.elapsed();
    assert_eq!(found, lookups);

    let edits = 10_000usize;
    let edit_started = std::time::Instant::now();
    for k in 0..edits {
        editor
            .set_attr(
                "diagram.node",
                &format!("n{}", k % N),
                "shape",
                Attr::str("circle"),
            )
            .expect("set_attr on indexed op");
    }
    let edit_elapsed = edit_started.elapsed();

    // Spot-check the edits actually landed.
    assert_eq!(
        editor
            .find("diagram.node", &format!("n{}", (edits - 1) % N))
            .unwrap()
            .attrs
            .get("shape"),
        Some(&Attr::str("circle"))
    );

    let lookup_per = lookup_elapsed.as_nanos() as f64 / lookups as f64;
    let edit_per = edit_elapsed.as_nanos() as f64 / edits as f64;
    eprintln!(
        "T-090 perf: from_module({N})={build_elapsed:?}, \
         lookup avg={lookup_per:.0} ns ({lookups} lookups), \
         set_attr avg={edit_per:.0} ns ({edits} edits)"
    );

    // Generous anti-regression bound: indexed edits must not degrade to a
    // full-tree scan (which is milliseconds per edit at this size).
    assert!(
        edit_per < 1_000_000.0,
        "set_attr average {edit_per:.0} ns exceeds 1 ms per edit"
    );
    assert!(
        lookup_per < 1_000_000.0,
        "lookup average {lookup_per:.0} ns exceeds 1 ms per lookup"
    );
}

#[test]
fn editor_edits_append_element_patches_and_preserve_old_chunks() {
    let mut editor = ModuleEditor::new();
    let doc_ssa = editor.alloc_value();
    editor.upsert_root(document_op(doc_ssa));
    editor
        .upsert_in_region("diagram.document", "root", 0, page_op())
        .expect("page");
    editor
        .upsert_in_region("diagram.document", "root", 0, node_op("n1", "Alpha"))
        .expect("node");

    let mut storage = StorageModule::from_model(editor.module()).expect("storage");
    let chunks_before = storage.dir.len();
    let first_ptr = storage.dir.get(ChunkId(0)).unwrap().as_bytes().as_ptr();
    let first_bytes = storage.dir.get(ChunkId(0)).unwrap().as_bytes().to_vec();

    editor
        .set_attr("diagram.node", "n1", "label", Attr::str("Beta"))
        .expect("edit");
    editor.append_to_storage(&mut storage).expect("append");
    assert_eq!(storage.dir.len(), chunks_before + 1);
    let patch_id = ChunkId(chunks_before as u32);
    assert_eq!(
        storage.dir.get(patch_id).unwrap().kind(),
        ChunkKind::ElementPatch
    );
    assert!(storage.appended_bytes < storage.live_bytes);
    assert_eq!(
        storage.dir.get(ChunkId(0)).unwrap().as_bytes().as_ptr(),
        first_ptr
    );
    assert_eq!(storage.dir.get(ChunkId(0)).unwrap().as_bytes(), first_bytes);
    assert_eq!(storage.to_model().expect("decode"), *editor.module());
    // Flat preorder: document=0, page=1, node=2.
    let latest = storage.index.latest(ElementId(2)).expect("node latest");
    assert_eq!(latest.chunk, patch_id);
    assert_eq!(latest.row, 0);
}
