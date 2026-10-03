//! Live-oracle pins for the patchwork engine (M2 W2) — one pin per §3.6
//! quirk of the signed design plus the two toolchain gates (allium
//! patchwork.allium rulings 1-2).  Every byte expectation comes from the
//! reference build (`cross-validate/ref-root/bin/dot`, 16.1.0), NOT from the
//! port; a pin that fails here is a port defect (or a probe drift — verify
//! against the C first, RULEBOOK §0.4).
//!
//! Oracle contract (RULEBOOK §7.6, the rng_c.rs pattern): these gates are
//! oracle-REQUIRED — an absent reference binary is a panic with
//! instructions, never a silent skip.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const REF: &[&str] = &["cross-validate", "ref-root", "bin", "dot"];
const PROBE_SRC: &[&str] = &["cross-validate", "c_harness", "qsort_probe.c"];

/// The reference binary, resolved under the repo root; PANICS when absent
/// (oracle-required gate).
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push(".."); // cross-validate lives at the repo root, beside graphviz/
    for part in REF {
        path.push(part);
    }
    assert!(
        path.is_file(),
        "the patchwork pins are oracle-required: reference binary {} not found \
         (build it with `bash cross-validate/build-ref.sh`)",
        path.display()
    );
    path
}

fn run_ref(dot: &Path, args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(dot), args, stdin)
}

fn run_mine(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(env!("CARGO_BIN_EXE_dot")), args, stdin)
}

fn run_in(mut cmd: Command, args: &[&str], stdin: &[u8]) -> std::process::Output {
    use std::io::Write as _;
    cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}

fn code(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

/// Asserts the port's bytes equal the reference's for one (args, source)
/// pair — the ε = 0 byte gate.
fn assert_same(args: &[&str], src: &str) {
    let theirs = run_ref(&oracle(), args, src.as_bytes());
    let ours = run_mine(args, src.as_bytes());
    assert_eq!(code(&theirs), code(&ours), "exit code differs for {args:?}");
    assert_eq!(
        String::from_utf8_lossy(&theirs.stdout),
        String::from_utf8_lossy(&ours.stdout),
        "stdout differs for {args:?}"
    );
}

/// §3.6 quirk 1 (the canon-visible DEFAULT): even a NODE-LESS graph carries
/// `node [label="\N", shape=box]` — the label half from graph_init's
/// built-in default (P11), the shape half from patchwork_init_graph's
/// `agattr_text(g, AGNODE, "shape", "box")` (patchworkinit.c:108).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn empty_graph_canon_carries_the_shape_box_default() {
    let src = "graph {}\n";
    assert_same(&["-Kpatchwork", "-Tcanon"], src);
    // and the exact bytes, so a both-sides-agree-but-drifted pair still
    // trips here
    let theirs = run_ref(&oracle(), &["-Kpatchwork", "-Tcanon"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(text.contains("node [label=\"\\N\",\n\t\tshape=box\n\t];"), "{text}");
}

/// §3.6 quirk 1b (the per-node agset): patchwork_init_node (patchworkinit.c
/// :74-77) overwrites every node's shape to "box" — a user `shape=ellipse`
/// is GONE from canon (the model mutation leaks, design §726), and the
/// per-node write suppresses (same value as the default).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn user_shape_is_overwritten_by_the_per_node_agset() {
    assert_same(
        &["-Kpatchwork", "-Tcanon"],
        "graph { a [shape=ellipse]; b [shape=box] }\n",
    );
    let theirs = run_ref(
        &oracle(),
        &["-Kpatchwork", "-Tcanon"],
        b"graph { a [shape=ellipse] }\n",
    );
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(!text.contains("ellipse"), "user shape must not survive: {text}");
}

/// §3.6 quirk 2 (area/inset): absent / empty / garbage / negative / zero
/// `area` all become DFLT_SZ 1.0 × SCALE 1000.0 (getArea, patchwork.c
/// :64-70 + late_double utils.c:55-69); `inset` is additive side length per
/// level (fullArea :57-62); non-cluster subgraph nodes lay out at the root
/// level (mkTree's SPARENT protocol).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn area_inset_value_semantics_byte_match() {
    let src = concat!(
        "graph {\n",
        " graph [area=2.5, inset=0.3]\n",
        " subgraph { n1 [area=3]; n2; n2a }\n",
        " subgraph cluster_c { graph [inset=0.6, label=\"C\"]\n",
        "   c1 [area=0.5]; c2\n",
        "   subgraph cluster_d { d1 [area=2] } }\n",
        " n3 [area=0]\n",
        " n4 [area=\"\"]\n",
        " n5 [area=-7]\n",
        " n3 -- n5\n",
        "}\n",
    );
    assert_same(&["-Kpatchwork", "-Tcanon"], src);
    assert_same(&["-Kpatchwork", "-Tsvg"], src);
    assert_same(&["-Kpatchwork", "-Tdot"], src);
    assert_same(&["-Kpatchwork", "-Tplain"], src);
}

/// §3.6 quirk 3 (the root rectangle): `root->r = {{0,0},
/// {sqrt(total+0.1), sqrt(total+0.1)}}` (patchwork.c:278) — one default
/// node (total = 1000.0 after SCALE) gives side = sqrt(1000.1), and the
/// -Tdot `bb` attribute must carry exactly the reference's bytes of that
/// round trip.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_rect_is_sqrt_total_plus_fudge() {
    let src = "graph { n }\n";
    assert_same(&["-Kpatchwork", "-Tdot"], src);
    let theirs = run_ref(&oracle(), &["-Kpatchwork", "-Tdot"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    // sqrt(1000.1) = 31.62435…; the %.5g-style attach prints "31.624"
    assert!(
        text.contains("bb=\"0,0,31.624,31.624\""),
        "root rect fudge drifted: {text}"
    );
}

/// §3.6 quirk 4 (the comparator): nodecmp sorts by computed area DESCENDING
/// (patchwork.c:137-147) — NOT sortv (the design doc's marker, refuted by
/// the distill).  With all-default areas (every key exactly 1000.0) the
/// layout order is the CREATION order (the glibc mergesort is stable on
/// this box — ruling 1); with distinct areas the largest takes the first
/// strip slot, so x-coordinates run non-increasing by area.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn tie_order_is_creation_order_and_areas_sort_descending() {
    // all-equal: the visual order is the creation order
    let mut src = String::from("graph {\n");
    for i in 0..12 {
        src.push_str(&format!(" n{i};\n"));
    }
    src.push_str("}\n");
    {
        let theirs = run_ref(&oracle(), &["-Kpatchwork", "-Tdot"], src.as_bytes());
        let ours = run_mine(&["-Kpatchwork", "-Tdot"], src.as_bytes());
        assert_eq!(theirs.stdout, ours.stdout, "all-equal tie bytes");
        let text = String::from_utf8_lossy(&ours.stdout);
        // n0..n11 appear with non-decreasing x within the top row: assert
        // the pair n0 (earliest) sits left of n11 in the emitted pos order
        let x0 = pos_x(&text, "n0");
        let x11 = pos_x(&text, "n11");
        assert!(
            x11 >= x0,
            "ties must preserve creation order (stable qsort): n0.x={x0} n11.x={x11}"
        );
    }
    // distinct: layout order = descending area
    let mut src = String::from("graph {\n");
    for (i, a) in [1usize, 5, 3, 9, 2].iter().enumerate() {
        src.push_str(&format!(" n{i} [area={a}];\n"));
    }
    src.push_str("}\n");
    assert_same(&["-Kpatchwork", "-Tdot"], &src);
    assert_same(&["-Kpatchwork", "-Tsvg"], &src);
}

/// The `pos="x,…"` x of one node from a -Tdot page (the attribute block is
/// multi-line: find the node's line, then the next `pos="` within it).
fn pos_x(dot_text: &str, name: &str) -> f64 {
    let needle = format!("{name}\t[");
    let at = dot_text
        .find(&needle)
        .unwrap_or_else(|| panic!("no attr block for {name} in\n{dot_text}"));
    let end = (at + needle.len() + 200).min(dot_text.len());
    let window = &dot_text[at..end];
    let i = window.find("pos=\"").expect("pos in the attr block");
    let tail = &window[i + 5..];
    let x: String = tail
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    x.parse().expect("pos x")
}

/// §3.6 quirk 5 (cluster recursion + hoisting): clusters recurse
/// (mkClusters/mkTree), clusters nested in plain subgraphs HOIST to the
/// nearest cluster ancestor, and a cluster's label ATTRIBUTE prints in
/// -Tdot while NO `lp` lands (patchwork never creates cluster labels —
/// do_graph_label runs on the root only, input.c:709).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_recursion_hoisting_and_the_labelless_cluster() {
    let src = concat!(
        "graph {\n",
        " subgraph cluster_a { a; b;\n",
        "   subgraph { subgraph cluster_inner { x } }\n",
        "   c }\n",
        " d;\n",
        "}\n",
    );
    assert_same(&["-Kpatchwork", "-Tcanon"], src);
    assert_same(&["-Kpatchwork", "-Tsvg"], src);
    assert_same(&["-Kpatchwork", "-Tdot"], src);
    let theirs = run_ref(&oracle(), &["-Kpatchwork", "-Tdot"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(text.contains("cluster_inner"), "hoisted cluster present: {text}");
    assert!(
        !text.contains("lp="),
        "no cluster label record under patchwork: {text}"
    );
}

/// §3.6 quirk 6 (the fontsize auto-fill): with `N_fontsize` BOUND and a
/// node's effective fontsize EMPTY, finishNode writes
/// `snprintf("%.03f", ND_ht*0.7)` back (patchwork.c:201-207) — a
/// canon-visible per-node attribute of the SAME run whose round-tripped
/// TEXT (not the double) feeds the label metrics.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn fontsize_autofill_round_trips_through_text() {
    let src = "graph { node [fontsize=\"\"]; a; b }\n";
    assert_same(&["-Kpatchwork", "-Tcanon"], src);
    let theirs = run_ref(&oracle(), &["-Kpatchwork", "-Tcanon"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(
        text.contains("fontsize="),
        "the auto-filled fontsize must be canon-visible: {text}"
    );
}

/// §726 (the root label rides the post pass): label growth +
/// place_root_label + the `lp`/`lwidth`/`lheight` attach under patchwork.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_label_places_through_the_post_pass() {
    let src = "graph { label=\"G\"; subgraph cluster_a { a; b } c }\n";
    assert_same(&["-Kpatchwork", "-Tcanon"], src);
    assert_same(&["-Kpatchwork", "-Tsvg"], src);
    assert_same(&["-Kpatchwork", "-Tdot"], src);
    assert_same(&["-Kpatchwork", "-Tplain"], src);
}

/// The dispatch flip: `layout=patchwork` (the gvLayoutJobs re-selection,
/// gvlayout.c:66-74) and `-Kpatchwork` land on the same engine bytes.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn layout_attr_and_kflag_select_the_same_engine() {
    // -Kpatchwork on a bare graph vs `layout=patchwork` on an otherwise
    // identical graph: C's canon prints the layout attribute itself (a
    // declared graph attr), so the two pages differ by exactly that line —
    // each must match the REFERENCE on its own input, and the geometry
    // rows must agree.
    let by_k = run_mine(&["-Kpatchwork", "-Tcanon"], b"graph { a; b }\n");
    let by_attr = run_mine(&["-Tcanon"], b"graph { layout=\"patchwork\" a; b }\n");
    let ref_k = run_ref(&oracle(), &["-Kpatchwork", "-Tcanon"], b"graph { a; b }\n");
    let ref_attr = run_ref(&oracle(), &["-Tcanon"], b"graph { layout=\"patchwork\" a; b }\n");
    assert_eq!(by_k.stdout, ref_k.stdout, "-K route matches the reference");
    assert_eq!(by_attr.stdout, ref_attr.stdout, "layout= route matches the reference");
    let strip_layout = |b: &[u8]| -> Vec<u8> {
        String::from_utf8_lossy(b)
            .lines()
            .filter(|l| !l.contains("layout="))
            .map(|l| format!("{l}\n"))
            .collect::<String>()
            .into_bytes()
    };
    assert_eq!(
        strip_layout(&by_attr.stdout),
        strip_layout(&by_k.stdout),
        "the two routes lay out identically"
    );
}

/// Allium ruling 2 (the A6 crash-for-crash class): the treemap overflow
/// makes `tree_map` return NULL (tree_map.c:110-111) and C dereferences it
/// UNCHECKED at patchwork.c:177-178 — the reference SIGSEGVs (rc 139,
/// silent).  The port's intentional named abort names the C anchor and
/// exits 101 with zero stdout bytes.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn treemap_overflow_is_a_loud_defined_abort() {
    // area=1e12 → scaled 1e15: the (sqrt(S))² round trip lands BELOW the
    // sorted child sum by more than the 0.001 tolerance.  (area=2e12 lands
    // high and layouts fine — the same arithmetic, the other rounding.)
    let src = "graph { n [area=1000000000000] }\n";
    let theirs = run_ref(&oracle(), &["-Kpatchwork", "-Tcanon"], src.as_bytes());
    // a signal death carries no exit code (the shell reports 128+11 = 139)
    assert!(
        theirs.status.code().is_none(),
        "the reference must die on a SIGNAL (SIGSEGV, rc 139) — the missing byte oracle"
    );
    assert!(
        format!("{}", theirs.status).contains("signal: 11"),
        "expected SIGSEGV (signal 11), got {}",
        theirs.status
    );
    assert!(
        theirs.stdout.is_empty(),
        "the reference's crash emits no stdout bytes"
    );
    let ours = run_mine(&["-Kpatchwork", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&ours), 101, "the port aborts loudly (rc 101)");
    assert!(ours.stdout.is_empty(), "zero stdout on the abort");
    let err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        err.contains("patchwork.c:177-178") && err.contains("tree_map.c:110-111"),
        "the abort names both C anchors: {err}"
    );
}

// ---------------------------------------------------------------------------
// The toolchain gate (allium ruling 1): the qsort tie permutation is a
// libc contract, bit-compared against this machine's glibc through the
// committed C probe.
// ---------------------------------------------------------------------------

/// Fixed LCG twin of the probe's `next_area` — identical constants, so the
/// Rust side regenerates the probe's exact case inputs.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let mant = (self.0 >> 12) | (1u64 << 52);
        mant as f64 / (1u64 << 20) as f64
    }
    fn tied(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % 4) as f64 * 1000.0
    }
}

/// nodecmp (patchwork.c:137-147).
fn nodecmp(a: &f64, b: &f64) -> i32 {
    if a < b {
        1
    } else if a > b {
        -1
    } else {
        0
    }
}

const PATTERNS: &[&str] = &[
    "all-equal",
    "some-equal",
    "sorted",
    "reverse",
    "random",
    "random-tied",
];

fn case_areas(n: usize, pattern: &str) -> Vec<f64> {
    let mut lcg = Lcg(0x2545_F491_4F6C_DD1D);
    (0..n)
        .map(|i| match pattern {
            "all-equal" => 1000.0,
            "some-equal" => (i % 3) as f64 * 1000.0,
            "sorted" => (i + 1) as f64 * 1000.0,
            "reverse" => (n - i) as f64 * 1000.0,
            "random" => lcg.next(),
            "random-tied" => lcg.tied(),
            other => unreachable!("unknown pattern {other}"),
        })
        .collect()
}

fn big_sizes() -> Vec<usize> {
    vec![
        65, 100, 127, 128, 129, 130, 191, 255, 256, 257, 341, 511, 512, 513, 1000, 1024, 2048,
        5000,
    ]
}

/// The qsort bit-compare: compile the committed probe (the rng_c.rs
/// pattern), then re-run every case through
/// [`graphviz::common::glibc_qsort`] and require the IDENTICAL permutation.
/// The reference binary links THIS glibc, so its patchwork tie order is
/// exactly this contract.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn glibc_qsort_tie_permutation_bit_matches_this_libc() {
    let mut probe = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    probe.push("qsort_probe");
    let mut src = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    src.push(".."); // the repo root
    for part in PROBE_SRC {
        src.push(part);
    }
    assert!(
        src.is_file(),
        "the committed probe {} is missing (oracle-required gate)",
        src.display()
    );
    let build = Command::new("cc")
        .arg("-O2")
        .arg(&src)
        .arg("-o")
        .arg(&probe)
        .output()
        .expect("run cc");
    assert!(
        build.status.success(),
        "compiling the qsort probe failed: {}\nManual check: cc -O2 {src:?} -o /tmp/qsort_probe",
        String::from_utf8_lossy(&build.stderr)
    );
    let out = Command::new(&probe).output().expect("run the probe");
    assert!(out.status.success(), "probe failed: {}", String::from_utf8_lossy(&out.stderr));

    let text = String::from_utf8(out.stdout).expect("probe output utf-8");
    let mut cases = 0usize;
    let mut lines = text.lines().peekable();
    while let Some(header) = lines.next() {
        let header = header.strip_prefix("# ").expect("probe header");
        let (n_str, pattern) = header.split_once(' ').expect("header fields");
        let n: usize = n_str.parse().expect("n");
        let perm: Vec<usize> = lines
            .next()
            .expect("permutation line")
            .split_whitespace()
            .map(|t| t.parse().expect("id"))
            .collect();
        assert_eq!(perm.len(), n, "probe permutation length for {header}");

        let areas = case_areas(n, pattern);
        let mut order: Vec<usize> = (0..n).collect();
        graphviz::common::glibc_qsort::glibc_qsort(&mut order, |a, b| nodecmp(&areas[*a], &areas[*b]));
        assert_eq!(
            order, perm,
            "qsort permutation drift at n={n} pattern={pattern} — the glibc contract moved; \
             re-verify the reference build and re-transcribe (see the module docs)"
        );
        cases += 1;
    }
    // the battery must be whole: every size 1..=64 × 6 patterns + the
    // 18 threshold sizes × 6
    assert_eq!(cases, 64 * PATTERNS.len() + big_sizes().len() * PATTERNS.len());
}
