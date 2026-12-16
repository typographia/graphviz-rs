//! The RNG bit-compare gate (design `2026-10-03-m2-all-engines-design.md`
use graphviz::common::rng::{GlibcRand, Lcg48, RkState};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
const PROBE_SRC: &str = "cross-validate/c_harness/rng_probe.c";
const STREAMS: &[(&str, StreamKind)] = &[
    ("rand-default", StreamKind::Rand { seed: None }),
    ("rand-1", StreamKind::Rand { seed: Some(1) }),
    ("rand-123", StreamKind::Rand { seed: Some(123) }),
    ("rand-42", StreamKind::Rand { seed: Some(42) }),
    (
        "rand-4294967295",
        StreamKind::Rand {
            seed: Some(0xffff_ffff),
        },
    ),
    ("drand48-1", StreamKind::Drand48 { seed: 1 }),
    ("drand48-123", StreamKind::Drand48 { seed: 123 }),
    ("rk-0-raw", StreamKind::RkRaw),
    ("rk-0-interval-i", StreamKind::RkIntervalI),
    ("rk-0-interval-big", StreamKind::RkIntervalBig),
];
#[derive(Clone, Copy)]
enum StreamKind {
    Rand { seed: Option<u32> },
    Drand48 { seed: i64 },
    RkRaw,
    RkIntervalI,
    RkIntervalBig,
}
impl StreamKind {
    fn rust_stream(&self, n: usize) -> Vec<u64> {
        match *self {
            StreamKind::Rand { seed } => {
                let mut rng = match seed {
                    Some(s) => GlibcRand::new(s),
                    None => GlibcRand::default(),
                };
                (0..n).map(|_| rng.rand() as u64).collect()
            }
            StreamKind::Drand48 { seed } => {
                let mut rng = Lcg48::new(seed);
                (0..n).map(|_| rng.next_f64().to_bits()).collect()
            }
            StreamKind::RkRaw => {
                let mut rk = RkState::new(0);
                (0..n).map(|_| rk.random() as u64).collect()
            }
            StreamKind::RkIntervalI => {
                let mut rk = RkState::new(0);
                (0..n).map(|i| rk.interval(i as u64)).collect()
            }
            StreamKind::RkIntervalBig => {
                let mut rk = RkState::new(0);
                (0..n)
                    .map(|i| rk.interval(0xffff_ffff_ffff_fffeu64 - i as u64))
                    .collect()
            }
        }
    }
}
fn probe_streams() -> BTreeMap<String, Vec<u64>> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(PROBE_SRC);
    if !src.exists() {
        panic!(
            "the RNG oracle probe is missing: {} (it is committed; \
             restore it from git)",
            src.display()
        );
    }
    let exe = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("rng_probe");
    match Command::new("cc")
        .arg("-O2")
        .arg(&src)
        .arg("-o")
        .arg(&exe)
        .output()
    {
        Err(err) => panic!(
            "the RNG bit-compare gate needs a C compiler to build the \
             committed probe {} (it types this machine's glibc \
             streams, which the spring engines' bytes reproduce); \
             install gcc/cc and re-run `cargo test -- --ignored rng_c`. \
             Manual check: cc -O2 <probe> -o /tmp/rng_probe && \
             /tmp/rng_probe.  (build error: {err})",
            src.display()
        ),
        Ok(out) if !out.status.success() => panic!(
            "cc is available but failed to build the RNG probe {}: {}",
            src.display(),
            String::from_utf8_lossy(&out.stderr)
        ),
        Ok(_) => {}
    }
    let out = Command::new(&exe)
        .output()
        .expect("the freshly built rng_probe must run");
    assert!(
        out.status.success(),
        "rng_probe failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut streams: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(name) = line.strip_prefix("# ") {
            current = Some(name.to_string());
            streams.entry(name.to_string()).or_default();
        } else if let Some(name) = &current {
            let v = u64::from_str_radix(line, 16)
                .unwrap_or_else(|e| panic!("bad probe line {line:?}: {e}"));
            streams.get_mut(name).unwrap().push(v);
        }
    }
    streams
}
#[test]
#[ignore]
fn rng_bit_compare_against_libc_probe() {
    let streams = probe_streams();
    let counts: BTreeMap<&str, usize> = [
        ("rand-default", 100_000),
        ("rand-1", 100_000),
        ("rand-123", 100_000),
        ("rand-42", 100_000),
        ("rand-4294967295", 100_000),
        ("drand48-1", 100_000),
        ("drand48-123", 100_000),
        ("rk-0-raw", 100_000),
        ("rk-0-interval-i", 99_999),
        ("rk-0-interval-big", 1_000),
    ]
    .into_iter()
    .collect();
    let mut total = 0usize;
    for (name, kind) in STREAMS {
        let want_n = counts[name];
        let c = streams
            .get(*name)
            .unwrap_or_else(|| panic!("probe output has no stream {name}"));
        assert_eq!(
            c.len(),
            want_n,
            "probe stream {name}: expected {want_n} values, got {}",
            c.len()
        );
        let r = kind.rust_stream(want_n);
        let mut first_diff: Option<usize> = None;
        for (i, (&cv, &rv)) in c.iter().zip(r.iter()).enumerate() {
            if cv != rv {
                first_diff = Some(i);
                break;
            }
            total += 1;
        }
        if let Some(i) = first_diff {
            panic!(
                "stream {name} DIVERGES at index {i}: libc {:#x} vs rust \
                 {:#x} — the transcription is wrong; fix common/rng.rs, \
                 never the expectation",
                c[i], r[i]
            );
        }
        assert_eq!(c.len(), r.len(), "stream {name}: length mismatch");
        total += 0;
    }
    assert_eq!(total, 900_999, "the gate must compare the full streams");
}
#[test]
fn rand_default_state_is_srand_1() {
    let mut a = GlibcRand::default();
    let mut b = GlibcRand::new(1);
    for i in 0..1000 {
        assert_eq!(a.rand(), b.rand(), "divergence at draw {i}");
    }
}
#[test]
fn rand_known_first_values() {
    let mut r = GlibcRand::new(1);
    assert_eq!(r.rand() as u32, 0x6b8b_4567);
    assert_eq!(r.rand() as u32, 0x327b_23c6);
    assert_eq!(r.rand() as u32, 0x643c_9869);
    let mut r = GlibcRand::new(0xffff_ffff);
    assert_eq!(r.rand() as u32, 0x0f31_db3b);
    let mut r = GlibcRand::new(123);
    assert_eq!(r.rand() as u32, 0x07af_c3a1);
}
#[test]
fn drand48_known_first_bits() {
    let mut r = Lcg48::new(1);
    assert_eq!(r.next_f64().to_bits(), 0x3fa5_5092_92a2_0200);
    assert_eq!(r.next_f64().to_bits(), 0x3fdd_1667_7a98_de00);
}
#[test]
fn rk_known_first_values() {
    let mut rk = RkState::new(0);
    assert_eq!(rk.random(), 0x8c7f_0aac);
    assert_eq!(rk.random(), 0x97c4_aa2f);
    let mut rk = RkState::new(0);
    assert_eq!(rk.interval(0), 0);
    assert_eq!(rk.random(), 0x8c7f_0aac);
    let mut rk = RkState::new(0);
    assert_eq!(rk.interval(0xffff_ffff_ffff_fffe), 0x8c7f_0aac_97c4_aa2f);
}
