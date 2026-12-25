//! T-022 verifier cost probe: wideflat-m module verification CPU time and
//! allocation counts for the owned `Module` path, the chunk-backed
//! `StorageModule` / `ContainerView` path, and a bare attribute walk floor for
//! the owned `BTreeMap<String, Attr>` representation.
//!
//! Reports both the boundary entry points (`verify_at_boundary`, which own a
//! fresh scratch) and the warm caller-owned [`VerifyScratch`] variants (zero
//! allocations after warm-up).  Chunk verification runs on an already built
//! `StorageModule` / parsed `ContainerView`; the owned-to-chunk build time is
//! reported separately (`storage_build_cpu`) and is not part of the verify
//! measurement.
//!
//! Built with `--features ir-stats` because the counting allocator lives in
//! the shared perf toolbox; never part of default/wasm artifacts.

use drawing_ir::{
    Attr, ContainerView, Module, StorageModule, VerifyError, VerifyScratch, encode_container,
    verify_at_boundary, verify_container_with_scratch, verify_storage_with_scratch,
    verify_with_scratch,
};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use graphviz::ir_pipeline::{DotIrOptions, project_layered_graph_through_ir};
use std::collections::BTreeMap;
use std::hint::black_box;

#[global_allocator]
static GLOBAL: alloc_probe::CountingAlloc = alloc_probe::CountingAlloc;

struct Timer(std::time::Instant);

impl Timer {
    fn start() -> Timer {
        Timer(std::time::Instant::now())
    }
    fn elapsed_ns(&self) -> u64 {
        self.0.elapsed().as_nanos() as u64
    }
}

fn walk_attr(attr: &Attr) -> u64 {
    match attr {
        Attr::Float(value) => value.to_bits(),
        Attr::Array(items) => items.iter().map(walk_attr).fold(0, u64::wrapping_add),
        Attr::Dict(map) => map.values().map(walk_attr).fold(0, u64::wrapping_add),
        _ => 0,
    }
}

fn walk_attrs(attrs: &BTreeMap<String, Attr>) -> u64 {
    attrs.values().map(walk_attr).fold(0, u64::wrapping_add)
}

fn walk_module(module: &Module) -> u64 {
    let mut hash = 0u64;
    module.visit(|op| hash = hash.wrapping_add(walk_attrs(&op.attrs)));
    hash
}

fn count_attr(attr: &Attr) -> usize {
    match attr {
        Attr::Array(items) => 1 + items.iter().map(count_attr).sum::<usize>(),
        Attr::Dict(map) => 1 + map.values().map(count_attr).sum::<usize>(),
        _ => 1,
    }
}

fn module_shape(module: &Module) -> (usize, usize, usize) {
    let mut ops = 0usize;
    let mut roots = 0usize;
    let mut values = 0usize;
    module.visit(|op| {
        ops += 1;
        roots += op.attrs.len();
        values += op.attrs.values().map(count_attr).sum::<usize>();
    });
    (ops, roots, values)
}

fn normalize(result: Result<(), Vec<VerifyError>>) -> Vec<(String, String)> {
    match result {
        Ok(()) => Vec::new(),
        Err(errors) => errors
            .into_iter()
            .map(|error| (error.op, error.message))
            .collect(),
    }
}

fn measure(
    rounds: usize,
    mut verify: impl FnMut() -> Result<(), Vec<VerifyError>>,
) -> (u64, alloc_probe::Stats) {
    verify().expect("module verifies");
    let mut best = u64::MAX;
    for _ in 0..rounds {
        let start = Timer::start();
        verify().expect("module verifies");
        best = best.min(start.elapsed_ns());
    }
    let before = alloc_probe::stats();
    verify().expect("module verifies");
    let stats = alloc_probe::stats().delta_since(&before);
    (best, stats)
}

fn measure_warm_scratch(
    rounds: usize,
    scratch: &mut VerifyScratch,
    mut verify: impl FnMut(&mut VerifyScratch) -> Result<(), Vec<VerifyError>>,
) -> (u64, alloc_probe::Stats) {
    verify(scratch).expect("warm-up verifies");
    let mut best = u64::MAX;
    for _ in 0..rounds {
        let start = Timer::start();
        verify(scratch).expect("module verifies");
        best = best.min(start.elapsed_ns());
    }
    let before = alloc_probe::stats();
    verify(scratch).expect("module verifies");
    let stats = alloc_probe::stats().delta_since(&before);
    (best, stats)
}

fn measure_build(rounds: usize, module: &Module) -> (u64, StorageModule) {
    let mut best = u64::MAX;
    let mut storage = None;
    for _ in 0..rounds {
        let start = Timer::start();
        let built = StorageModule::from_model(module).expect("encode storage");
        let elapsed = start.elapsed_ns();
        best = best.min(elapsed);
        storage = Some(built);
    }
    (best, storage.expect("at least one build round"))
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "cross-validate/corpus-perf/perf-wideflat-m.gv".to_string());
    let source = std::fs::read_to_string(&path).expect("read DOT source");
    let mut graph = parse_dot(&source).expect("parse DOT");
    gvc::layout(&mut graph, Engine::Dot).expect("layout");
    let projection =
        project_layered_graph_through_ir(&graph, "dot", &DotIrOptions::new("dot")).expect("IR");
    let modules = [
        ("text", &projection.text_module),
        ("layout", &projection.layout_module),
        ("draw", &projection.draw_module),
    ];
    let mut best_walk = u64::MAX;
    for _ in 0..3 {
        let start = Timer::start();
        black_box(walk_module(&projection.layout_module));
        best_walk = best_walk.min(start.elapsed_ns());
    }
    let (ops, roots, values) = module_shape(&projection.layout_module);
    println!("layout shape: ops={ops} attr_roots={roots} attr_values={values}");
    for (name, module) in modules {
        let (ns, stats) = measure(10, || verify_at_boundary(module));
        println!(
            "{name}: owned_cpu={:.2}ms allocs={} alloc_bytes={} reallocs={}",
            ns as f64 / 1e6,
            stats.alloc_count,
            stats.alloc_bytes,
            stats.realloc_count
        );
        let mut scratch = VerifyScratch::default();
        let (owned_warm_ns, owned_warm_stats) = measure_warm_scratch(10, &mut scratch, |scratch| {
            verify_with_scratch(module, scratch)
        });
        println!(
            "{name}: owned_warm_cpu={:.2}ms allocs={} alloc_bytes={} reallocs={}",
            owned_warm_ns as f64 / 1e6,
            owned_warm_stats.alloc_count,
            owned_warm_stats.alloc_bytes,
            owned_warm_stats.realloc_count
        );
        let (build_ns, storage) = measure_build(3, module);
        println!("{name}: storage_build_cpu={:.2}ms", build_ns as f64 / 1e6);
        let bytes = encode_container(&storage);
        let view = ContainerView::parse(&bytes).expect("parse container");
        let expected = normalize(verify_at_boundary(module));
        assert_eq!(
            expected,
            normalize(storage.verify_at_boundary()),
            "{name}: storage verifier parity"
        );
        assert_eq!(
            expected,
            normalize(view.verify_at_boundary()),
            "{name}: container verifier parity"
        );
        let (storage_ns, storage_stats) = measure(10, || storage.verify_at_boundary());
        println!(
            "{name}: storage_verify_cpu={:.2}ms allocs={} alloc_bytes={} reallocs={}",
            storage_ns as f64 / 1e6,
            storage_stats.alloc_count,
            storage_stats.alloc_bytes,
            storage_stats.realloc_count
        );
        let (storage_warm_ns, storage_warm_stats) =
            measure_warm_scratch(10, &mut scratch, |scratch| {
                verify_storage_with_scratch(&storage, scratch)
            });
        println!(
            "{name}: storage_warm_cpu={:.2}ms allocs={} alloc_bytes={} reallocs={}",
            storage_warm_ns as f64 / 1e6,
            storage_warm_stats.alloc_count,
            storage_warm_stats.alloc_bytes,
            storage_warm_stats.realloc_count
        );
        let (container_ns, container_stats) = measure(10, || view.verify_at_boundary());
        println!(
            "{name}: container_verify_cpu={:.2}ms allocs={} alloc_bytes={} reallocs={}",
            container_ns as f64 / 1e6,
            container_stats.alloc_count,
            container_stats.alloc_bytes,
            container_stats.realloc_count
        );
        let (container_warm_ns, container_warm_stats) =
            measure_warm_scratch(10, &mut scratch, |scratch| {
                verify_container_with_scratch(&view, scratch)
            });
        println!(
            "{name}: container_warm_cpu={:.2}ms allocs={} alloc_bytes={} reallocs={}",
            container_warm_ns as f64 / 1e6,
            container_warm_stats.alloc_count,
            container_warm_stats.alloc_bytes,
            container_warm_stats.realloc_count
        );
        println!("{name}: container_bytes={}", bytes.len());
    }
    println!(
        "layout bare attr walk floor: cpu={:.2}ms",
        best_walk as f64 / 1e6
    );
}
