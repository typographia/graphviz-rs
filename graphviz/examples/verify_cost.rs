//! T-022 verifier cost probe: wideflat-m layout module verification CPU time
//! and allocation counts (warm reusable scratch) plus a bare attribute walk
//! floor for the owned `BTreeMap<String, Attr>` representation.
//!
//! Built with `--features ir-stats` because the counting allocator lives in
//! the shared perf toolbox; never part of default/wasm artifacts.

use drawing_ir::{Attr, Module, verify_at_boundary};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use graphviz::ir_pipeline::{DotIrOptions, project_layered_graph_through_ir};
use std::collections::BTreeMap;
use std::hint::black_box;

#[global_allocator]
static GLOBAL: alloc_probe::CountingAlloc = alloc_probe::CountingAlloc;

fn cpu_ns() -> u64 {
    std::fs::read_to_string("/proc/self/schedstat")
        .ok()
        .and_then(|text| text.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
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

fn measure(module: &Module, rounds: usize) -> (u64, alloc_probe::Stats) {
    verify_at_boundary(module).expect("module verifies");
    let mut best = u64::MAX;
    for _ in 0..rounds {
        let start = cpu_ns();
        verify_at_boundary(module).expect("module verifies");
        best = best.min(cpu_ns().saturating_sub(start));
    }
    let before = alloc_probe::stats();
    verify_at_boundary(module).expect("module verifies");
    let stats = alloc_probe::stats().delta_since(&before);
    (best, stats)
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
        let start = cpu_ns();
        black_box(walk_module(&projection.layout_module));
        best_walk = best_walk.min(cpu_ns().saturating_sub(start));
    }
    for (name, module) in modules {
        let (ns, stats) = measure(module, 10);
        println!(
            "{name}: cpu={:.2}ms allocs={} alloc_bytes={} reallocs={}",
            ns as f64 / 1e6,
            stats.alloc_count,
            stats.alloc_bytes,
            stats.realloc_count
        );
    }
    println!(
        "layout bare attr walk floor: cpu={:.2}ms",
        best_walk as f64 / 1e6
    );
}
