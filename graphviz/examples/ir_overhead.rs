//! T-120 IR overhead / container budget measurement binary.
//!
//! Built only with `--features ir-stats` (never default/full).  Emits one JSON
//! document on stdout for `judge/gates/ir-overhead.sh`; the gate compares it
//! against the committed `ir-overhead-baseline.json` and enforces the absolute
//! SC-A1/SC-A12 targets that are already met.
//!
//! Usage:
//!   cargo run --profile perf -p graphviz-rs --features ir-stats \
//!     --example ir_overhead -- [--rounds N] [--update?] FILE...
//!
//! With no files, the `cross-validate/corpus-perf` directory next to the
//! workspace is scanned.  Timings are min-of-N; allocation counts are taken
//! from one additional pass per path.

#[path = "legacy_codecs/bitcode.rs"]
mod legacy_bitcode;

use drawing_ir::ir::{ContainerView, StorageModule, encode_container};
use drawing_ir::{Module, semantic_hash};
use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use graphviz::ir_pipeline::{DotIrOptions, project_layered_graph_through_ir};
use graphviz::render::svg::render_svg;
use graphviz::rich::{self, ImageTarget};
use std::fmt::Write as _;
use std::hint::black_box;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[global_allocator]
static GLOBAL: alloc_probe::CountingAlloc = alloc_probe::CountingAlloc;

const FALLBACK_CORPUS: &str = "cross-validate/corpus-perf";

fn main() {
    let mut rounds = 3usize;
    let mut files: Vec<PathBuf> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--rounds" => {
                rounds = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .filter(|value: &usize| *value > 0)
                    .unwrap_or(rounds);
            }
            "-h" | "--help" => {
                println!("usage: ir_overhead [--rounds N] FILE...");
                return;
            }
            other => files.push(PathBuf::from(other)),
        }
    }
    if files.is_empty() {
        files = scan_corpus();
    }
    files.sort();
    if files.is_empty() {
        eprintln!("ir_overhead: no corpus files found");
        std::process::exit(2);
    }

    let mut reports = Vec::new();
    let mut corpus_roundtrip = true;
    let mut wideflat: Option<PathBuf> = None;
    for file in &files {
        match measure_file(file, rounds) {
            Ok(report) => {
                corpus_roundtrip &= report.roundtrip;
                if file.file_stem().and_then(|s| s.to_str()) == Some("perf-wideflat-m") {
                    wideflat = Some(file.clone());
                }
                reports.push(report);
            }
            Err(message) => {
                eprintln!("ir_overhead: {}: {message}", file.display());
                std::process::exit(1);
            }
        }
    }

    let container = match wideflat.as_ref() {
        Some(file) => measure_container(file, rounds),
        None => Err("perf-wideflat-m not present".to_string()),
    };
    let incremental = measure_incremental(&files);

    print_json(rounds, &reports, &container, corpus_roundtrip, &incremental);
}

fn scan_corpus() -> Vec<PathBuf> {
    let dir = Path::new(FALLBACK_CORPUS);
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("gv") {
                files.push(path);
            }
        }
    }
    files
}

fn parse_and_layout(source: &str) -> Result<Graph, String> {
    let mut graph = parse_dot(source).map_err(|err| format!("parse: {err:?}"))?;
    gvc::layout(&mut graph, Engine::Dot).map_err(|err| format!("layout: {err:?}"))?;
    Ok(graph)
}

fn render_default(graph: &Graph) -> Result<(), String> {
    let mut sink = io::sink();
    render_svg(graph, &mut sink, false)
        .map(|_| ())
        .map_err(|err| format!("default svg: {err}"))
}

fn render_direct(graph: &Graph) -> Result<(), String> {
    let rich = if graph.layout.nop_level == 0 {
        rich::from_graph_post_dot(graph, ImageTarget::Svg)
    } else {
        rich::from_graph_post_nop(graph, ImageTarget::Svg, true)
    };
    let mut sink = io::sink();
    rich.to_svg_compat(&mut sink, false)
        .map_err(|err| format!("direct svg: {err}"))
}

struct FileReport {
    name: String,
    total_ns: u64,
    ir_ns: u64,
    phases_ns: [u64; graphviz::ir_stats::PHASE_COUNT],
    direct_ns: u64,
    alloc_default: u64,
    alloc_direct: u64,
    roundtrip: bool,
    roundtrip_failed: usize,
}

fn measure_file(path: &Path, rounds: usize) -> Result<FileReport, String> {
    let source =
        std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("unknown")
        .to_string();

    let mut best_total = u64::MAX;
    let mut best_ir = u64::MAX;
    let mut best_phases = [0u64; graphviz::ir_stats::PHASE_COUNT];
    let mut best_direct = u64::MAX;
    let mut last_graph: Option<Graph> = None;
    for _ in 0..rounds {
        let start = Instant::now();
        graphviz::ir_stats::reset();
        let graph = parse_and_layout(&source)?;
        let render_start = Instant::now();
        render_default(&graph)?;
        let render_ns = render_start.elapsed().as_nanos() as u64;
        let total_ns = start.elapsed().as_nanos() as u64;
        let ir_ns = graphviz::ir_stats::total_ns();
        black_box(render_ns);
        best_total = best_total.min(total_ns);
        if ir_ns < best_ir {
            best_phases = graphviz::ir_stats::snapshot_ns();
        }
        best_ir = best_ir.min(ir_ns);
        last_graph = Some(graph);

        let direct_start = Instant::now();
        let direct_graph = parse_and_layout(&source)?;
        render_direct(&direct_graph)?;
        best_direct = best_direct.min(direct_start.elapsed().as_nanos() as u64);
    }

    alloc_probe::reset_counts();
    let alloc_before = alloc_probe::stats();
    {
        let graph = parse_and_layout(&source)?;
        render_default(&graph)?;
    }
    let alloc_default = alloc_probe::stats().delta_since(&alloc_before).alloc_count;

    alloc_probe::reset_counts();
    let alloc_before = alloc_probe::stats();
    {
        let graph = parse_and_layout(&source)?;
        render_direct(&graph)?;
    }
    let alloc_direct = alloc_probe::stats().delta_since(&alloc_before).alloc_count;

    let graph = last_graph.ok_or_else(|| "no timing rounds".to_string())?;
    let projection = project_layered_graph_through_ir(&graph, "dot", &DotIrOptions::new("dot"))
        .map_err(|err| format!("projection: {err}"))?;
    let modules: [(&str, &Module); 3] = [
        ("text", &projection.text_module),
        ("layout", &projection.layout_module),
        ("draw", &projection.draw_module),
    ];
    let mut roundtrip = true;
    let mut failed = 0usize;
    for (_, module) in modules {
        if !container_roundtrips(module).map_err(|err| format!("roundtrip: {err}"))? {
            roundtrip = false;
            failed += 1;
        }
    }

    Ok(FileReport {
        name,
        total_ns: best_total,
        ir_ns: best_ir,
        phases_ns: best_phases,
        direct_ns: best_direct,
        alloc_default,
        alloc_direct,
        roundtrip,
        roundtrip_failed: failed,
    })
}

fn container_roundtrips(module: &Module) -> Result<bool, String> {
    let storage = StorageModule::from_model(module).map_err(|err| format!("encode: {err}"))?;
    let bytes = encode_container(&storage);
    let view = ContainerView::parse(&bytes).map_err(|err| format!("parse: {err}"))?;
    let decoded = view.to_model().map_err(|err| format!("decode: {err}"))?;
    Ok(semantic_hash(module) == semantic_hash(&decoded))
}

struct ModuleBudget {
    name: &'static str,
    encode_ns: u64,
    decode_ns: u64,
    container_bytes: usize,
    legacy_bitcode_bytes: usize,
    roundtrip: bool,
}

fn measure_container(path: &Path, rounds: usize) -> Result<Vec<ModuleBudget>, String> {
    let source =
        std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let graph = parse_and_layout(&source)?;
    let projection = project_layered_graph_through_ir(&graph, "dot", &DotIrOptions::new("dot"))
        .map_err(|err| format!("projection: {err}"))?;
    let modules: [(&'static str, &Module); 3] = [
        ("text", &projection.text_module),
        ("layout", &projection.layout_module),
        ("draw", &projection.draw_module),
    ];
    let mut budgets = Vec::new();
    for (name, module) in modules {
        let storage = StorageModule::from_model(module).map_err(|err| format!("encode: {err}"))?;
        let bytes = encode_container(&storage);
        let legacy_bitcode_bytes = legacy_bitcode::encoded_len(module);
        let mut best_encode = u64::MAX;
        let mut best_decode = u64::MAX;
        for _ in 0..rounds {
            let start = Instant::now();
            let encoded = encode_container(&storage);
            best_encode = best_encode.min(start.elapsed().as_nanos() as u64);
            black_box(encoded);

            let start = Instant::now();
            let view = ContainerView::parse(&bytes).map_err(|err| format!("parse: {err}"))?;
            black_box(view.chunks());
            best_decode = best_decode.min(start.elapsed().as_nanos() as u64);
        }
        let view = ContainerView::parse(&bytes).map_err(|err| format!("parse: {err}"))?;
        let decoded = view.to_model().map_err(|err| format!("decode: {err}"))?;
        let roundtrip = semantic_hash(module) == semantic_hash(&decoded);
        budgets.push(ModuleBudget {
            name,
            encode_ns: best_encode,
            decode_ns: best_decode,
            container_bytes: bytes.len(),
            legacy_bitcode_bytes,
            roundtrip,
        });
    }
    Ok(budgets)
}

struct IncrementalReport {
    old_chunks_rewritten: bool,
    checked: bool,
}

fn measure_incremental(files: &[PathBuf]) -> IncrementalReport {
    let Some(path) = files
        .iter()
        .find(|path| path.file_stem().and_then(|s| s.to_str()) == Some("perf-wideflat-m"))
        .or_else(|| files.first())
    else {
        return IncrementalReport {
            old_chunks_rewritten: false,
            checked: false,
        };
    };
    let Ok(source) = std::fs::read_to_string(path) else {
        return IncrementalReport {
            old_chunks_rewritten: false,
            checked: false,
        };
    };
    let Ok(graph) = parse_and_layout(&source) else {
        return IncrementalReport {
            old_chunks_rewritten: false,
            checked: false,
        };
    };
    let Ok(projection) = project_layered_graph_through_ir(&graph, "dot", &DotIrOptions::new("dot"))
    else {
        return IncrementalReport {
            old_chunks_rewritten: false,
            checked: false,
        };
    };
    let module = &projection.text_module;
    let Ok(mut storage) = StorageModule::from_model(module) else {
        return IncrementalReport {
            old_chunks_rewritten: false,
            checked: false,
        };
    };
    let before: Vec<(*const u8, usize)> = storage
        .dir
        .iter()
        .map(|(_, chunk)| (chunk.as_bytes().as_ptr(), chunk.byte_len()))
        .collect();
    if storage.append_model(module).is_err() {
        return IncrementalReport {
            old_chunks_rewritten: false,
            checked: false,
        };
    }
    let after: Vec<(*const u8, usize)> = storage
        .dir
        .iter()
        .take(before.len())
        .map(|(_, chunk)| (chunk.as_bytes().as_ptr(), chunk.byte_len()))
        .collect();
    IncrementalReport {
        old_chunks_rewritten: before != after,
        checked: true,
    }
}

fn ratio(numerator: u64, denominator: u64) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        numerator as f64 / denominator as f64
    }
}

fn print_json(
    rounds: usize,
    reports: &[FileReport],
    container: &Result<Vec<ModuleBudget>, String>,
    corpus_roundtrip: bool,
    incremental: &IncrementalReport,
) {
    let mut out = String::new();
    let total_ns: u64 = reports.iter().map(|report| report.total_ns).sum();
    let ir_ns: u64 = reports.iter().map(|report| report.ir_ns).sum();
    let direct_ns: u64 = reports.iter().map(|report| report.direct_ns).sum();
    let alloc_default: u64 = reports.iter().map(|report| report.alloc_default).sum();
    let alloc_direct: u64 = reports.iter().map(|report| report.alloc_direct).sum();

    let _ = writeln!(out, "{{");
    let _ = writeln!(out, "  \"schema\": 1,");
    let _ = writeln!(out, "  \"rounds\": {rounds},");
    let _ = writeln!(out, "  \"files\": {{");
    for (index, report) in reports.iter().enumerate() {
        let comma = if index + 1 == reports.len() { "" } else { "," };
        let _ = writeln!(
            out,
            "    \"{}\": {{\"total_ms\": {:.3}, \"ir_ms\": {:.3}, \"ir_ratio\": {:.4}, \
             \"phases_ns\": [{},{},{},{},{}], \
             \"direct_ms\": {:.3}, \"alloc_default\": {}, \"alloc_direct\": {}, \
             \"alloc_ratio\": {:.4}, \"roundtrip\": {}, \"roundtrip_failed\": {}}}{comma}",
            json_escape(&report.name),
            report.total_ns as f64 / 1.0e6,
            report.ir_ns as f64 / 1.0e6,
            ratio(report.ir_ns, report.total_ns),
            report.phases_ns[0],
            report.phases_ns[1],
            report.phases_ns[2],
            report.phases_ns[3],
            report.phases_ns[4],
            report.direct_ns as f64 / 1.0e6,
            report.alloc_default,
            report.alloc_direct,
            ratio(report.alloc_default, report.alloc_direct),
            report.roundtrip,
            report.roundtrip_failed,
        );
    }
    let _ = writeln!(out, "  }},");
    let _ = writeln!(
        out,
        "  \"total\": {{\"total_ms\": {:.3}, \"ir_ms\": {:.3}, \"ir_ratio\": {:.4}, \
         \"direct_ms\": {:.3}, \"alloc_default\": {}, \"alloc_direct\": {}, \
         \"alloc_ratio\": {:.4}}},",
        total_ns as f64 / 1.0e6,
        ir_ns as f64 / 1.0e6,
        ratio(ir_ns, total_ns),
        direct_ns as f64 / 1.0e6,
        alloc_default,
        alloc_direct,
        ratio(alloc_default, alloc_direct),
    );
    match container {
        Ok(budgets) => {
            let _ = writeln!(out, "  \"container\": {{");
            let _ = writeln!(out, "    \"wideflat-m\": {{");
            for (index, budget) in budgets.iter().enumerate() {
                let comma = if index + 1 == budgets.len() { "" } else { "," };
                let _ = writeln!(
                    out,
                    "      \"{}\": {{\"encode_ms\": {:.4}, \"decode_ms\": {:.4}, \
                     \"container_bytes\": {}, \"legacy_bitcode_bytes\": {}, \"size_ratio\": {:.4}, \
                     \"roundtrip\": {}}}{comma}",
                    budget.name,
                    budget.encode_ns as f64 / 1.0e6,
                    budget.decode_ns as f64 / 1.0e6,
                    budget.container_bytes,
                    budget.legacy_bitcode_bytes,
                    ratio(
                        budget.container_bytes as u64,
                        budget.legacy_bitcode_bytes as u64
                    ),
                    budget.roundtrip,
                );
            }
            let _ = writeln!(out, "    }}");
            let _ = writeln!(out, "  }},");
        }
        Err(message) => {
            let _ = writeln!(
                out,
                "  \"container\": {{\"skipped\": \"{}\"}},",
                json_escape(message)
            );
        }
    }
    let _ = writeln!(out, "  \"corpus_roundtrip\": {corpus_roundtrip},");
    let _ = writeln!(
        out,
        "  \"incremental\": {{\"checked\": {}, \"old_chunks_rewritten\": {}}}",
        incremental.checked, incremental.old_chunks_rewritten
    );
    let _ = writeln!(out, "}}");
    print!("{out}");
}

fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}
