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

/// Asserts the port's exit code, stdout AND stderr equal the reference's for
/// one (args, source) pair — the ε = 0 byte gate, stderr included (the
/// splines=banana warning is a pinned byte surface, not a side channel).
fn assert_same(args: &[&str], src: &str) {
    let theirs = run_ref(&oracle(), args, src.as_bytes());
    let ours = run_mine(args, src.as_bytes());
    assert_eq!(code(&theirs), code(&ours), "exit code differs for {args:?}");
    assert_eq!(
        String::from_utf8_lossy(&theirs.stdout),
        String::from_utf8_lossy(&ours.stdout),
        "stdout differs for {args:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&theirs.stderr),
        String::from_utf8_lossy(&ours.stderr),
        "stderr differs for {args:?}"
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

/// §3.6 quirk 2 (area/inset): absent / empty / negative / zero `area` all
/// become DFLT_SZ 1.0 × SCALE 1000.0 (getArea, patchwork.c:64-70 + late_double
/// utils.c:55-69), and a numeric PREFIX parses as its prefix ("3abc" → 3.0 —
/// see the specials pin for the full-grammar half); `inset` is additive side
/// length per level (fullArea :57-62); non-cluster subgraph nodes lay out at
/// the root level (mkTree's SPARENT protocol).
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

// ---------------------------------------------------------------------------
// M3 (the W2 review's coverage findings): every probe that caught a fix-wave
// defect becomes a pin.
// ---------------------------------------------------------------------------

/// B1's net: `cluster=TRUE` / `cluster=Yes` — mapBool's word arms are
/// strcasecmp (utils.c:325-339), so an upper-case spelling MAKES a plain
/// subgraph a cluster.  (The fix-wave port compared case-sensitively and
/// treated the subgraph as plain.)
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_attr_is_case_insensitive() {
    assert_same(
        &["-Kpatchwork", "-Tdot"],
        "graph { subgraph { cluster=TRUE; a } b }\n",
    );
    assert_same(
        &["-Kpatchwork", "-Tsvg"],
        "graph { subgraph { cluster=Yes; a; b } c }\n",
    );
}

/// mapBool's digit arm is `(int)strtol(p, NULL, 10) != 0` (utils.c:335):
/// 2^32 truncates to 0 and reads FALSE — the subgraph stays plain.  (An
/// i64-widening reader would call it a cluster.)
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_attr_int_wrap_is_false() {
    assert_same(
        &["-Kpatchwork", "-Tdot"],
        "graph { subgraph { cluster=4294967296; a } b }\n",
    );
}

/// B2's net: getArea/late_double read the FULL strtod grammar (utils.c:64) —
/// the specials, the hex floats, the leading-whitespace skip, and the
/// numeric prefix.  `0x10` must be QUOTED (the lexer splits a bare `0x10`).
/// `1e999` overflows to HUGE_VAL = +inf (transcribed arithmetic propagates
/// it).  The -Tsvg page of the inf/nan shapes carries C's own undefined
/// INT_MIN page-box casts (arith.h:48's ROUND through cvttsd2si) — pinned on
/// the transcribed -Tcanon/-Tdot surfaces, whose bytes are deterministic.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn area_specials_read_through_the_full_strtod() {
    for area in ["\"3abc\"", "\" 5\"", "-0", "1e999", "\"0x10\"", "nan", "\"INF\"", "infinity"] {
        let src = format!("graph {{ n [area={area}] }}\n");
        assert_same(&["-Kpatchwork", "-Tcanon"], &src);
        assert_same(&["-Kpatchwork", "-Tdot"], &src);
    }
}

/// The load-bearing comparator's helper surface: `splines=banana` warns with
/// utils.c:1407's exact text and the layout proceeds — the stderr bytes are
/// pinned (assert_same compares all three channels).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn unknown_splines_value_warns_and_proceeds() {
    assert_same(
        &["-Kpatchwork", "-Tcanon"],
        "graph { splines=banana; a; b }\n",
    );
}

/// rankdir under patchwork is INERT: use_rankdir is false (the engine's
/// feature flags are 0, gvlayout_neato_layout.c:107-119), so graph_init
/// stores `rankdir << 2` (input.c:655) — GD_flip reads 0, gv_nodesize runs
/// unflipped, and the post translate offset is the bb's LL whatever the
/// attribute says.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn rankdir_is_inert_under_patchwork() {
    for rd in ["LR", "RL", "BT"] {
        let src = format!("graph {{ rankdir={rd}; a -- b; c }}\n");
        assert_same(&["-Kpatchwork", "-Tsvg"], &src);
        assert_same(&["-Kpatchwork", "-Tdot"], &src);
        assert_same(&["-Kpatchwork", "-Tplain"], &src);
    }
}

/// The SPARENT claim protocol under a double listing: a node named in TWO
/// clusters lands in exactly ONE leaf — the EARLIEST cluster in discovery
/// order (mkTree recurses clusters first, patchwork.c:106-121) — and the
/// root-level loop skips it.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn doubly_listed_node_claims_once() {
    assert_same(
        &["-Kpatchwork", "-Tdot"],
        "graph { subgraph cluster_a { a; b } subgraph cluster_b { a; c } d }\n",
    );
    assert_same(
        &["-Kpatchwork", "-Tsvg"],
        "graph { subgraph cluster_a { subgraph cluster_inner { a } } subgraph cluster_b { a } }\n",
    );
}

/// forcelabels' reader is mapBool too — `TRUE` (upper case) is true, and the
/// xlabel solve proceeds (postproc.c:568's late_bool over mapBool(p, false),
/// hoisted to the PostState build).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn forcelabels_reader_is_case_insensitive() {
    assert_same(
        &["-Kpatchwork", "-Tsvg"],
        "graph { forcelabels=TRUE; subgraph cluster_c { a [xlabel=\"X\"] } b }\n",
    );
}

/// B3's net: the root label survives the EMPTY-graph early return — the
/// record exists (do_graph_label ran in graph_init, before the guard) and
/// the -Tdot attach prints lp="0,0" + lwidth/lheight from its dimen
/// (output.c:239-252 gates on the record, not the placed bit).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn empty_graph_label_attaches_lp() {
    assert_same(&["-Kpatchwork", "-Tdot"], "graph { label=\"x\" }\n");
    assert_same(&["-Kpatchwork", "-Tsvg"], "graph { label=\"x\" }\n");
}

/// B4's net: -Tplain's `graph <zoom>` field prints the size-fit zoom
/// (output.c:141's job->zoom, init_job_viewport emit.c:3376-3425) — the
/// plain bb as the drawing, no shrink keeping 1, for the dot engine and
/// patchwork alike.  crazy.gv is the corpus's largest drawing.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn plain_graph_line_carries_the_size_fit_zoom() {
    let crazy = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../cross-validate/corpus/crazy.gv"),
    )
    .expect("crazy.gv in the corpus");
    for engine in ["-Kpatchwork", ""] {
        let args: Vec<&str> = engine.split(' ').chain(["-Tplain"]).collect();
        let args = if engine.is_empty() { vec!["-Tplain"] } else { args };
        assert_same(&args, std::str::from_utf8(&crazy).expect("utf8"));
        // a shrinking size (both axes below the drawing) applies…
        assert_same(
            &args,
            "graph { size=\"0.9,0.9\"; a -- b -- c -- d -- e }\n",
        );
        // …and a non-shrinking one keeps zoom 1 (`!` only grows)
        assert_same(
            &args,
            "graph { size=\"20,20\"; a -- b -- c -- d -- e }\n",
        );
        assert_same(
            &args,
            "graph { size=\"20,20!\"; a -- b -- c -- d -- e }\n",
        );
    }
}

// ---------------------------------------------------------------------------
// W6 (joint spec circogen.allium controller ruling 2): cmpDegree
// (blockpath.c:78-88) sorts the degree list under plain glibc qsort — the
// same 8-byte element, the same 0-on-ties two-sided comparator — so the
// battery above extends here with the DEGREE-flavored duplicate-key
// patterns (descending i32 keys; all-equal is the common corpus case).
// No separate gate: the same probe-vs-transcription protocol.
// ---------------------------------------------------------------------------

/// The degree-flavored probe: `cmpDegree`'s comparator shape over
/// duplicate-heavy i32 keys, printing each case's permutation.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn glibc_qsort_degree_battery_matches_this_libc() {
    let src = r##"
#include <stdlib.h>
#include <stdio.h>
static int cmpDegree(const void *x, const void *y) {
  const int *a = x, *b = y;
  if (*a < *b) return 1;
  if (*a > *b) return -1;
  return 0;
}
int main(void) {
    for (int n = 1; n <= 64; n++) {
        for (int pat = 0; pat < 4; pat++) {
            int a[64];
            for (int i = 0; i < n; i++) {
                switch (pat) {
                case 0: a[i] = 3; break;                    /* all-equal degrees */
                case 1: a[i] = (i % 3); break;              /* few distinct keys */
                case 2: a[i] = n - i; break;                /* descending (sorted) */
                default: a[i] = (i * 7) % 5; break;         /* stride ties */
                }
            }
            qsort(a, n, sizeof(int), cmpDegree);
            printf("# %d %d\n", n, pat);
            for (int i = 0; i < n; i++) printf(" %d", a[i]);
            printf("\n");
        }
    }
    return 0;
}
"##;
    let probe = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("qsort_degree_probe");
    let src_path = probe.with_extension("c");
    std::fs::write(&src_path, src).expect("write probe source");
    let build = Command::new("cc")
        .arg("-O2")
        .arg(&src_path)
        .arg("-o")
        .arg(&probe)
        .output()
        .expect("run cc");
    assert!(
        build.status.success(),
        "compiling the degree probe failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let out = Command::new(&probe).output().expect("run the probe");
    assert!(out.status.success(), "probe failed");

    let text = String::from_utf8(out.stdout).expect("probe output utf-8");
    let mut lines = text.lines();
    let mut cases = 0usize;
    while let Some(header) = lines.next() {
        let header = header.strip_prefix("# ").expect("probe header");
        let (n_str, pat_str) = header.split_once(' ').expect("header fields");
        let n: usize = n_str.parse().expect("n");
        let pat: usize = pat_str.parse().expect("pat");
        let keys: Vec<i32> = lines
            .next()
            .expect("permutation line")
            .split_whitespace()
            .map(|t| t.parse().expect("key"))
            .collect();
        assert_eq!(keys.len(), n, "probe permutation length for {header}");

        let mut input: Vec<i32> = (0..n)
            .map(|i| match pat {
                0 => 3,
                1 => (i % 3) as i32,
                2 => (n - i) as i32,
                _ => ((i * 7) % 5) as i32,
            })
            .collect();
        graphviz::common::glibc_qsort::glibc_qsort(&mut input, |a: &i32, b: &i32| {
            if a < b {
                1
            } else if a > b {
                -1
            } else {
                0
            }
        });
        assert_eq!(
            input, keys,
            "degree-permutation drift at n={n} pattern={pat} — the glibc \
             contract moved; re-transcribe (see the module docs)"
        );
        cases += 1;
    }
    assert_eq!(cases, 64 * 4);
}
