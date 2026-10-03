//! The RNG bit-compare gate (design `2026-10-03-m2-all-engines-design.md`
//! §4/§5 item 1, W1 headline acceptance): [`graphviz::common::rng`]'s three
//! transcriptions — glibc `srand`/`rand` (TYPE_3 additive feedback), glibc
//! `srand48`/`drand48` (the 48-bit LCG) and the bundled randomkit MT19937 —
//! are compared BIT-FOR-BIT against this machine's libc through the
//! committed C probe `cross-validate/c_harness/rng_probe.c`.
//!
//! The probe is compiled on the fly with `cc` (no build-system wiring, per
//! the zero-runtime-dependency rule) and its stream dump is parsed by the
//! stable `# name` section headers.  Unlike `fmt_c.rs` — whose oracle rides
//! a sanctioned skip when no compiler exists — THIS gate is
//! oracle-required (RULEBOOK §7.6): the spring engines' bytes ARE these
//! streams, so an absent probe is a panic with instructions, never a skip.
//!
//! Probe outputs are regenerables (gitignored, like the goldens): the test
//! re-runs the committed probe source every time.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use graphviz::common::rng::{GlibcRand, Lcg48, RkState};

const PROBE_SRC: &str = "cross-validate/c_harness/rng_probe.c";

/// Stream names → (kind, expected sample count).  The probe is the source of
/// truth for the counts; a mismatch is a probe drift and fails loudly.
const STREAMS: &[(&str, StreamKind)] = &[
    ("rand-default", StreamKind::Rand { seed: None }),
    ("rand-1", StreamKind::Rand { seed: Some(1) }),
    ("rand-123", StreamKind::Rand { seed: Some(123) }),
    ("rand-42", StreamKind::Rand { seed: Some(42) }),
    (
        "rand-4294967295",
        StreamKind::Rand { seed: Some(0xffff_ffff) },
    ),
    ("drand48-1", StreamKind::Drand48 { seed: 1 }),
    ("drand48-123", StreamKind::Drand48 { seed: 123 }),
    ("rk-0-raw", StreamKind::RkRaw),
    ("rk-0-interval-i", StreamKind::RkIntervalI),
    ("rk-0-interval-big", StreamKind::RkIntervalBig),
];

#[derive(Clone, Copy)]
enum StreamKind {
    /// `srand(seed)` then N draws; `None` = the implicit libc state.
    Rand { seed: Option<u32> },
    /// `srand48(seed)` then N draws, compared as f64 BIT PATTERNS.
    Drand48 { seed: i64 },
    /// N raw `rk_random` words after `rk_seed(0)`.
    RkRaw,
    /// `rk_interval(i)` for i = 0..N-1 after `rk_seed(0)` (the sgd
    /// fisheryates_shuffle consumption shape).
    RkIntervalI,
    /// 1000 `rk_interval` draws with descending >32-bit maxima (the
    /// `rk_ulong` path).
    RkIntervalBig,
}

impl StreamKind {
    fn rust_stream(&self, n: usize) -> Vec<u64> {
        match *self {
            StreamKind::Rand { seed } => {
                // `None` rides the process-start state, which glibc defines
                // as the srand(1) state; the port's Default is new(1).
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
                // probe: `for (i = 0; i < N-1; i++)` — maxes 0..=N-2, N-1 values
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

/// Compile the committed probe with `cc` and run it to a name→values map.
fn probe_streams() -> BTreeMap<String, Vec<u64>> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(PROBE_SRC);
    if !src.exists() {
        panic!(
            "the RNG oracle probe is missing: {} (it is committed; \
             restore it from git)",
            src.display()
        );
    }
    let exe = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("rng_probe");
    match Command::new("cc").arg("-O2").arg(&src).arg("-o").arg(&exe).output() {
        // No compiler at all: this gate is oracle-REQUIRED (RULEBOOK 7.6) —
        // panic with instructions rather than skip.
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

/// THE gate: every probe stream bit-compares against the Rust
/// transcription.  `#[ignore]`d (oracle-required deep test, RULEBOOK 7.6):
/// run with `cargo test --test rng_c -- --ignored`.
#[test]
#[ignore]
fn rng_bit_compare_against_libc_probe() {
    let streams = probe_streams();
    // 100k draws per rand/drand48/rk-raw stream; 99999 interval-i; 1000
    // interval-big.  Exact expectations pinned here.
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
    // The hand-computed total (5×100k rand + 2×100k drand48 + 100k rk-raw
    // + 99,999 interval-i + 1,000 interval-big).
    assert_eq!(total, 900_999, "the gate must compare the full streams");
}

/// The probe's own invariant, asserted on the RUST side too: glibc's
/// implicit rand() state IS the srand(1) state, so the port's
/// `GlibcRand::default()` must be `new(1)`.  Cheap non-ignored sanity pin.
#[test]
fn rand_default_state_is_srand_1() {
    let mut a = GlibcRand::default();
    let mut b = GlibcRand::new(1);
    for i in 0..1000 {
        assert_eq!(a.rand(), b.rand(), "divergence at draw {i}");
    }
}

/// Hand-verified first values (cross-checked against the glibc probe the
/// first time this suite ran): a no-oracle smoke pin so a plain
/// `cargo test` still exercises the transcription shape.
#[test]
fn rand_known_first_values() {
    let mut r = GlibcRand::new(1);
    assert_eq!(r.rand() as u32, 0x6b8b_4567);
    assert_eq!(r.rand() as u32, 0x327b_23c6);
    assert_eq!(r.rand() as u32, 0x643c_9869);

    let mut r = GlibcRand::new(0xffff_ffff); // negative seed word path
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
    // interval(0) burns no draws
    let mut rk = RkState::new(0);
    assert_eq!(rk.interval(0), 0);
    assert_eq!(rk.random(), 0x8c7f_0aac);
    // the wide path concatenates two words (first = high)
    let mut rk = RkState::new(0);
    assert_eq!(rk.interval(0xffff_ffff_ffff_fffe), 0x8c7f_0aac_97c4_aa2f);
}
