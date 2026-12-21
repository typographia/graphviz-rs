//! Evaluate 16 KiB / 32 KiB / 64 KiB page layouts for the chunk container.
//!
//! Run: cargo run --release -p drawing-ir --example paged_sizes [nodes]
use drawing_ir::{Attr, Module, Operation, PageSize, StorageModule, Type, encode_paged};
use std::time::Instant;

fn main() {
    let nodes: usize = std::env::args()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(4000);
    let mut module = Module::new(vec![]);
    for i in 0..nodes {
        let mut op = Operation::new("diagram.node");
        op.attrs.insert("id".into(), Attr::str(format!("n{i}")));
        op.attrs
            .insert("label".into(), Attr::str(format!("label {i}")));
        op.attrs.insert("shape".into(), Attr::str("box"));
        op.results.push((i as u32 + 1, Type::new("diagram.node")));
        module.ops.push(op);
    }
    let storage = StorageModule::from_model(&module).expect("storage");
    let flat = storage.to_container();
    println!(
        "nodes={} modules_bytes={} symbols={}",
        nodes,
        flat.len(),
        storage.index.symbols().len()
    );
    for size in PageSize::ALL {
        let mut best_encode = u128::MAX;
        let mut best_assemble = u128::MAX;
        let mut paged_len = 0usize;
        let mut pages = 0usize;
        let mut resources = 0usize;
        for _ in 0..10 {
            let start = Instant::now();
            let paged = encode_paged(&flat, size).expect("page");
            best_encode = best_encode.min(start.elapsed().as_nanos());
            let start = Instant::now();
            let assembled = paged.assemble();
            best_assemble = best_assemble.min(start.elapsed().as_nanos());
            assert_eq!(assembled, flat);
            paged_len = paged.byte_len();
            pages = paged.page_count();
            resources = paged.resource_pages();
        }
        println!(
            "page={} page_bytes={} pages={} resource_pages={} paged_bytes={} encode_us={} assemble_us={}",
            size.as_str(),
            size.bytes(),
            pages,
            resources,
            paged_len,
            best_encode / 1000,
            best_assemble / 1000
        );
    }
}
