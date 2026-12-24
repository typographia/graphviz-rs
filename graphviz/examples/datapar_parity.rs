//! Fixed deterministic workload for the T-143 parallel-parity gate.
//!
//! Run under `DATAPAR_THREADS=1`, `2` and `4`; the printed line must be
//! byte-identical because [`par_map_exact`] decomposes work by item count
//! only and never reduces across items.
//!
//! ```text
//! cargo run -q -p graphviz-rs --example datapar_parity --features datapar
//! ```

use drawing_ir::text_metrics::{FontSpec, TextMetrics};
use graphviz::cgraph::parser::parse_dot;
use graphviz::common::datapar::par_map_exact;
use graphviz::common::text_metrics::{
    DEFAULT_FONT_FAMILY, GraphvizTextMetrics, measure_label_blocks, measure_label_lines,
};
use graphviz::gvc::{self, Engine};
use graphviz::render::plain::render_plain;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const ITEMS: usize = 4099;

fn mix(index: usize, value: &u64) -> u64 {
    let mut x = value
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(index as u64 + 1);
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x.wrapping_mul(0x94d0_49bb_1331_11eb) ^ (x >> 31)
}

fn main() {
    let items: Vec<u64> = (0..ITEMS as u64)
        .map(|i| i.wrapping_mul(0x2545_f491_4f6c_dd1d ^ 0xa5a5_a5a5))
        .collect();
    let results = par_map_exact(&items, mix);
    let mut hash = FNV_OFFSET;
    for (index, value) in results.iter().enumerate() {
        for byte in (index as u64).to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(FNV_PRIME);
        }
        for byte in value.to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(FNV_PRIME);
        }
    }
    println!("items={} hash={hash:016x}", results.len());

    // Renderer-level parity: plain text output must not depend on thread count.
    let mut source = String::from("digraph par {\n");
    for i in 0..300 {
        source.push_str(&format!("  n{i} [label=\"node {i}\"];\n"));
        if i > 0 {
            source.push_str(&format!("  n{} -> n{i};\n", i - 1));
        }
    }
    source.push_str("}\n");
    let mut graph = parse_dot(&source).expect("parse parity graph");
    gvc::layout(&mut graph, Engine::Dot).expect("layout parity graph");
    let mut plain = Vec::new();
    render_plain(&graph, &mut plain, false, false).expect("plain");
    let mut plain_hash = FNV_OFFSET;
    for byte in &plain {
        plain_hash = (plain_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
    println!("plain bytes={} hash={plain_hash:016x}", plain.len());

    // Text-metrics batch parity: deterministic input order across threads.
    let font = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, false, false).expect("font");
    let blocks: Vec<Vec<String>> = (0..257)
        .map(|i| vec![format!("node {i}"), format!("label {i} ✓")])
        .collect();
    let batch = measure_label_blocks(&blocks, &font);
    let serial: Vec<_> = blocks
        .iter()
        .map(|lines| measure_label_lines(&GraphvizTextMetrics, &font, lines))
        .collect();
    assert_eq!(batch, serial);
    let mut text_hash = FNV_OFFSET;
    for extent in &batch {
        for byte in extent.width.to_bits().to_le_bytes() {
            text_hash = (text_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
        }
        for byte in extent.height.to_bits().to_le_bytes() {
            text_hash = (text_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
        }
        for byte in (extent.line_count as u64).to_le_bytes() {
            text_hash = (text_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
        }
    }
    let _ = GraphvizTextMetrics.measure("probe", &font);
    println!("text_metrics blocks={} hash={text_hash:016x}", batch.len());

    // Non-orthogonal neato spline routing: obstacle routes are computed per
    // independent edge and merged in edge order, so the geometry bytes are
    // identical at every thread count.
    let mut neato_source = String::from("graph par { splines=true; overlap=false;\n");
    for i in 0..64 {
        let row = i % 8;
        let col = i / 8;
        neato_source.push_str(&format!(
            "  n{i} [pos=\"{},{}\"];\n",
            col as f64 * 90.0,
            row as f64 * 90.0
        ));
    }
    for i in 0..63 {
        if i % 8 != 7 {
            neato_source.push_str(&format!("  n{i} -- n{};\n", i + 1));
        }
        if i % 8 == 3 {
            neato_source.push_str(&format!("  n{i} -- n{};\n", i + 11));
        }
    }
    neato_source.push_str("}\n");
    let mut neato = parse_dot(&neato_source).expect("parse neato parity graph");
    gvc::layout(&mut neato, Engine::Neato).expect("layout neato parity graph");
    let mut spline_count = 0usize;
    let mut neato_hash = FNV_OFFSET;
    for spline in neato.layout.splines.iter().flatten() {
        for bezier in &spline.list {
            spline_count += 1;
            for point in &bezier.list {
                for byte in point.0.to_bits().to_le_bytes() {
                    neato_hash = (neato_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
                }
                for byte in point.1.to_bits().to_le_bytes() {
                    neato_hash = (neato_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
                }
            }
        }
    }
    assert!(spline_count > 0, "neato parity graph must route splines");
    println!(
        "neato_splines beziers={} hash={neato_hash:016x}",
        spline_count
    );
}
