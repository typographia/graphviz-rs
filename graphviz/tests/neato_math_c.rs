//! The W5 transcendental bit-compare gate (neato.allium FloatLawNotes note
//! 2, extending the T9 ledger #34 cbrt lesson): `f64::exp`, `f64::ln`,
//! `f64::powf(., 1.5)`, `f64::hypot`, `f64::cos` and `f64::sin` are compared
//! BIT-FOR-BIT against this machine's libm through the committed C probe
//! `cross-validate/c_harness/math_probe.c` before the W5 solvers trust them.
//!
//! Oracle-required (RULEBOOK §7.6): the probe is compiled on the fly and its
//! absence is a panic with instructions, never a skip.  Outputs are
//! regenerables (gitignored); the test re-runs the committed probe source
//! every time.

use std::path::{Path, PathBuf};
use std::process::Command;

const PROBE_SRC: &str = "cross-validate/c_harness/math_probe.c";
const N: usize = 10_000;

/// The fixed LCG of the probe (`degtype_probe`'s generator); every input the
/// C side fed its libm call is regenerated here bit-identically.
struct Lcg(u64);

impl Lcg {
    fn next_f64(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / 9007199254740992.0
    }
}

fn build_probe() -> PathBuf {
    let out = std::env::temp_dir().join(format!("math_probe_w5_{}", std::process::id()));
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(PROBE_SRC);
    assert!(src.exists(), "the committed probe source {PROBE_SRC} is missing");
    let out_s = out.to_str().expect("temp path");
    let status = Command::new("cc")
        .args(["-O2", &src.to_string_lossy(), "-lm", "-o", out_s])
        .status()
        .expect("failed to spawn `cc` — the W5 math gate needs a C compiler");
    assert!(status.success(), "`cc math_probe.c` failed");
    out
}

fn run_probe() -> Vec<(String, Vec<(u64, u64, Option<u64>)>)> {
    let exe = build_probe();
    let out = Command::new(&exe).output().expect("probe run failed");
    let _ = std::fs::remove_file(&exe);
    assert!(out.status.success(), "probe exited {:?}", out.status);
    let mut sections: Vec<(String, Vec<(u64, u64, Option<u64>)>)> = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(name) = line.strip_prefix("# ") {
            sections.push((name.to_string(), Vec::new()));
        } else if !line.trim().is_empty() {
            let mut parts = line.split_whitespace();
            let a = u64::from_str_radix(parts.next().expect("in"), 16).expect("in hex");
            let b = u64::from_str_radix(parts.next().expect("out"), 16).expect("out hex");
            let c = parts.next().map(|p| u64::from_str_radix(p, 16).expect("out2 hex"));
            sections.last_mut().expect("section").1.push((a, b, c));
        }
    }
    sections
}

/// One bit-compare leg: regenerate the battery, apply the Rust function,
/// compare against the recorded libm bits.
fn compare(section: &str, recorded: &[(u64, u64, Option<u64>)], f: impl Fn(f64) -> f64) {
    assert_eq!(recorded.len(), N, "section {section}: sample count drift");
    let mut lcg = Lcg(0x243F_6A88_85A3_08D3);
    let mut mismatches = 0usize;
    let mut first: Option<(u64, u64)> = None;
    for (i, (_, expect_bits, _)) in recorded.iter().enumerate() {
        let x = f64::from_bits(recorded[i].0); // the exact input bits
        let _ = lcg.next_f64(); // keep the generator aligned with the C walk
        let got = f(x).to_bits();
        if got != *expect_bits {
            mismatches += 1;
            if first.is_none() {
                first = Some((x.to_bits(), got));
            }
        }
    }
    assert!(
        mismatches == 0,
        "{section}: {mismatches}/{N} inputs disagree with this machine's libm \
         in the last bits (first: input {:016x} libm {:016x} rust {:016x}) — \
         the W5 solver transcription needs a glibc-faithful spelling, not \
         f64::{}",
        first.map(|f| f.0).unwrap_or(0),
        first.map(|f| f.1).unwrap_or(0),
        0,
        section
    );
}

#[test]
fn w5_transcendentals_match_libm_bit_for_bit() {
    let sections = run_probe();
    let get = |name: &str| {
        sections
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("probe section {name} missing"))
            .1
            .clone()
    };
    compare("exp", &get("exp"), |x| x.exp());
    compare("log", &get("log"), |x| x.ln());
    compare("pow15", &get("pow15"), |x| x.powf(1.5));
    compare("cos", &get("cos"), |x| x.cos());
    compare("sin", &get("sin"), |x| x.sin());
    // hypot is binary: two input columns
    let recorded = get("hypot");
    assert_eq!(recorded.len(), N, "hypot: sample count drift");
    // leg 1: the toolchain fact (A1 corrected) — f64::hypot IS glibc here
    let mut mismatches = 0usize;
    for rec in recorded.iter() {
        let x = f64::from_bits(rec.0);
        let y = f64::from_bits(rec.1);
        let got = x.hypot(y).to_bits();
        if got != rec.2.expect("hypot result column") {
            mismatches += 1;
        }
    }
    assert_eq!(
        mismatches, 0,
        "f64::hypot: {mismatches}/{N} inputs disagree with libm — the          toolchain fact this gate pins has moved; re-verify before trusting          f64::hypot in the solvers"
    );
    // leg 2: the common::math transcription (drift insurance — the W5
    // solvers call it, so a toolchain move cannot shift corpus bytes)
    let mut mismatches = 0usize;
    for rec in recorded.iter() {
        let x = f64::from_bits(rec.0);
        let y = f64::from_bits(rec.1);
        let got = graphviz::common::math::hypot(x, y).to_bits();
        if got != rec.2.expect("hypot result column") {
            mismatches += 1;
        }
    }
    assert_eq!(mismatches, 0, "common::math::hypot: {mismatches}/{N} drift");
}
