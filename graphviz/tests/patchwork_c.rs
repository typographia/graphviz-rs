//! Live-oracle pins for the patchwork engine (M2 W2) — one pin per §3.6
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
const REF: &[&str] = &["cross-validate", "ref-root", "bin", "dot"];
const PROBE_SRC: &[&str] = &["cross-validate", "c_harness", "qsort_probe.c"];
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("..");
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
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn empty_graph_canon_carries_the_shape_box_default() {
    let src = "graph {}\n";
    assert_same(&["-Kpatchwork", "-Tcanon"], src);
    let theirs = run_ref(&oracle(), &["-Kpatchwork", "-Tcanon"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(
        text.contains("node [label=\"\\N\",\n\t\tshape=box\n\t];"),
        "{text}"
    );
}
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
    assert!(
        !text.contains("ellipse"),
        "user shape must not survive: {text}"
    );
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_rect_is_sqrt_total_plus_fudge() {
    let src = "graph { n }\n";
    assert_same(&["-Kpatchwork", "-Tdot"], src);
    let theirs = run_ref(&oracle(), &["-Kpatchwork", "-Tdot"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(
        text.contains("bb=\"0,0,31.624,31.624\""),
        "root rect fudge drifted: {text}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn tie_order_is_creation_order_and_areas_sort_descending() {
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
        let x0 = pos_x(&text, "n0");
        let x11 = pos_x(&text, "n11");
        assert!(
            x11 >= x0,
            "ties must preserve creation order (stable qsort): n0.x={x0} n11.x={x11}"
        );
    }
    let mut src = String::from("graph {\n");
    for (i, a) in [1usize, 5, 3, 9, 2].iter().enumerate() {
        src.push_str(&format!(" n{i} [area={a}];\n"));
    }
    src.push_str("}\n");
    assert_same(&["-Kpatchwork", "-Tdot"], &src);
    assert_same(&["-Kpatchwork", "-Tsvg"], &src);
}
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
    assert!(
        text.contains("cluster_inner"),
        "hoisted cluster present: {text}"
    );
    assert!(
        !text.contains("lp="),
        "no cluster label record under patchwork: {text}"
    );
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_label_places_through_the_post_pass() {
    let src = "graph { label=\"G\"; subgraph cluster_a { a; b } c }\n";
    assert_same(&["-Kpatchwork", "-Tcanon"], src);
    assert_same(&["-Kpatchwork", "-Tsvg"], src);
    assert_same(&["-Kpatchwork", "-Tdot"], src);
    assert_same(&["-Kpatchwork", "-Tplain"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn layout_attr_and_kflag_select_the_same_engine() {
    let by_k = run_mine(&["-Kpatchwork", "-Tcanon"], b"graph { a; b }\n");
    let by_attr = run_mine(&["-Tcanon"], b"graph { layout=\"patchwork\" a; b }\n");
    let ref_k = run_ref(&oracle(), &["-Kpatchwork", "-Tcanon"], b"graph { a; b }\n");
    let ref_attr = run_ref(
        &oracle(),
        &["-Tcanon"],
        b"graph { layout=\"patchwork\" a; b }\n",
    );
    assert_eq!(by_k.stdout, ref_k.stdout, "-K route matches the reference");
    assert_eq!(
        by_attr.stdout, ref_attr.stdout,
        "layout= route matches the reference"
    );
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn treemap_overflow_is_a_loud_defined_abort() {
    let src = "graph { n [area=1000000000000] }\n";
    let theirs = run_ref(&oracle(), &["-Kpatchwork", "-Tcanon"], src.as_bytes());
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
        65, 100, 127, 128, 129, 130, 191, 255, 256, 257, 341, 511, 512, 513, 1000, 1024, 2048, 5000,
    ]
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn glibc_qsort_tie_permutation_bit_matches_this_libc() {
    let mut probe = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    probe.push("qsort_probe");
    let mut src = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    src.push("..");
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
    assert!(
        out.status.success(),
        "probe failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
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
        graphviz::common::glibc_qsort::glibc_qsort(&mut order, |a, b| {
            nodecmp(&areas[*a], &areas[*b])
        });
        assert_eq!(
            order, perm,
            "qsort permutation drift at n={n} pattern={pattern} — the glibc contract moved; \
             re-verify the reference build and re-transcribe (see the module docs)"
        );
        cases += 1;
    }
    assert_eq!(
        cases,
        64 * PATTERNS.len() + big_sizes().len() * PATTERNS.len()
    );
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_attr_int_wrap_is_false() {
    assert_same(
        &["-Kpatchwork", "-Tdot"],
        "graph { subgraph { cluster=4294967296; a } b }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn area_specials_read_through_the_full_strtod() {
    for area in [
        "\"3abc\"", "\" 5\"", "-0", "1e999", "\"0x10\"", "nan", "\"INF\"", "infinity",
    ] {
        let src = format!("graph {{ n [area={area}] }}\n");
        assert_same(&["-Kpatchwork", "-Tcanon"], &src);
        assert_same(&["-Kpatchwork", "-Tdot"], &src);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn unknown_splines_value_warns_and_proceeds() {
    assert_same(
        &["-Kpatchwork", "-Tcanon"],
        "graph { splines=banana; a; b }\n",
    );
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn forcelabels_reader_is_case_insensitive() {
    assert_same(
        &["-Kpatchwork", "-Tsvg"],
        "graph { forcelabels=TRUE; subgraph cluster_c { a [xlabel=\"X\"] } b }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn empty_graph_label_attaches_lp() {
    assert_same(&["-Kpatchwork", "-Tdot"], "graph { label=\"x\" }\n");
    assert_same(&["-Kpatchwork", "-Tsvg"], "graph { label=\"x\" }\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn plain_graph_line_carries_the_size_fit_zoom() {
    let crazy = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../cross-validate/corpus/crazy.gv"),
    )
    .expect("crazy.gv in the corpus");
    for engine in ["-Kpatchwork", ""] {
        let args: Vec<&str> = engine.split(' ').chain(["-Tplain"]).collect();
        let args = if engine.is_empty() {
            vec!["-Tplain"]
        } else {
            args
        };
        assert_same(&args, std::str::from_utf8(&crazy).expect("utf8"));
        assert_same(&args, "graph { size=\"0.9,0.9\"; a -- b -- c -- d -- e }\n");
        assert_same(&args, "graph { size=\"20,20\"; a -- b -- c -- d -- e }\n");
        assert_same(&args, "graph { size=\"20,20!\"; a -- b -- c -- d -- e }\n");
    }
}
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
