//! The adjust-family differential gate (W1 work item 5): the Rust
#![allow(
    clippy::possible_missing_else,
    reason = "compacted layout joins block ends and follow-up statements on one line"
)]
use graphviz::layout::neato::adjust::{AdjustAttrs, AdjustNode, adjust_nodes, get_adjust_mode};
use graphviz::layout::neato::poly::NodeShape;
use std::path::{Path, PathBuf};
use std::process::Command;
const PROBE: &str = "cross-validate/c_harness/adjust_probe.c";
struct Fixture {
    body: String,
    graph_attrs: String,
    nodes: &'static [(&'static str, f64, f64, f64, f64)],
    attr: AdjustAttrs<'static>,
    overlap: Option<&'static str>,
}
fn fixture(body: String, nodes: &'static [(&'static str, f64, f64, f64, f64)]) -> Fixture {
    Fixture {
        body,
        graph_attrs: String::new(),
        nodes,
        attr: AdjustAttrs::default(),
        overlap: None,
    }
}
fn probe() -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(PROBE);
    if !src.exists() {
        panic!(
            "the adjust oracle probe is missing: {} (committed; restore from git)",
            src.display()
        );
    }
    let gv_c = shellexpand::home(
        &std::env::var("GV_C_REF").unwrap_or_else(|_| "~/src.svg/graphviz-16.1.0".to_string()),
    );
    if !Path::new(&gv_c).join("lib/neatogen/adjust.o").exists() {
        panic!(
            "the adjust differential gate needs the graphviz 16.1.0 C tree \
             with its built objects at {} (its .o objects ARE the oracle; \
             set GV_C_REF if the checkout lives elsewhere)",
            gv_c
        );
    }
    let ref_lib = Path::new(env!("CARGO_MANIFEST_DIR")).join("../cross-validate/ref-root/lib");
    if !ref_lib.exists() {
        panic!(
            "the adjust differential gate needs the reference build \
             (cross-validate/ref-root; run cross-validate/build-ref.sh)"
        );
    }
    let exe = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("adjust_probe");
    let objects = [
        "lib/neatogen/adjust.o",
        "lib/neatogen/voronoi.o",
        "lib/neatogen/geometry.o",
        "lib/neatogen/site.o",
        "lib/neatogen/heap.o",
        "lib/neatogen/hedges.o",
        "lib/neatogen/poly.o",
        "lib/neatogen/edges.o",
        "lib/neatogen/info.o",
        "lib/neatogen/constraint.o",
        "lib/common/libcommon_C_la-utils.o",
        "lib/common/libcommon_C_la-pointset.o",
        "lib/common/libcommon_C_la-globals.o",
        "lib/common/libcommon_C_la-geom.o",
        "lib/sparse/SparseMatrix.o",
        "lib/sparse/general.o",
    ];
    let mut cmd = Command::new("cc");
    cmd.arg("-O2")
        .arg(format!("-I{}/lib", gv_c))
        .arg(format!("-I{}/lib/common", gv_c))
        .arg(format!("-I{}/lib/cgraph", gv_c))
        .arg(format!("-I{}/lib/gvc", gv_c))
        .arg(format!("-I{}/lib/pathplan", gv_c))
        .arg(format!("-I{}/lib/cdt", gv_c))
        .arg(format!("-I{}/include/graphviz", ref_lib.display()))
        .arg(&src)
        .arg(src.with_file_name("adjust_probe_shims.c"))
        .arg(src.with_file_name("adjust_probe_shims2.c"));
    for o in objects {
        cmd.arg(Path::new(&gv_c).join(o));
    }
    cmd.arg("-o")
        .arg(&exe)
        .arg(format!("-L{}", ref_lib.display()))
        .args(["-lcgraph", "-lcdt", "-lm"]);
    let out = cmd.output().unwrap_or_else(|err| {
        panic!(
            "the adjust bit-compare gate needs a C compiler to build the \
             committed probe {} against the reference objects; install \
             gcc/cc and re-run `cargo test -- --ignored adjust_c` (build \
             error: {err})",
            src.display()
        )
    });
    assert!(
        out.status.success(),
        "cc failed to build the adjust probe: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}
mod shellexpand {
    pub fn home(p: &str) -> String {
        if let Some(rest) = p.strip_prefix("~/") {
            if let Ok(home) = std::env::var("HOME") {
                return format!("{home}/{rest}");
            }
        }
        p.to_string()
    }
}
fn run_probe(exe: &Path, f: &Fixture, which: usize) -> Vec<(String, f64, f64)> {
    let mut src = format!("graph{{{}\n", f.body);
    for (name, x, y, w, h) in f.nodes {
        src.push_str(&format!("{name} [pos=\"{x},{y}\" width={w} height={h}]\n"));
    }
    if !f.graph_attrs.is_empty() {
        src.push_str(&f.graph_attrs);
        src.push('\n');
    }
    src.push('}');
    use std::io::Write;
    let mut child = Command::new(exe)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn adjust_probe");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(src.as_bytes())
        .unwrap();
    let out = child.wait_with_output().expect("wait for adjust_probe");
    assert!(
        out.status.success(),
        "fixture {which}: adjust_probe failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| {
            let mut it = l.split_whitespace();
            let name = it.next().expect("name").to_string();
            let x = it.next().and_then(|v| v.parse().ok()).expect("x");
            let y = it.next().and_then(|v| v.parse().ok()).expect("y");
            (name, x, y)
        })
        .collect()
}
fn run_rust(f: &Fixture) -> Result<Vec<(f64, f64)>, String> {
    let nodes: Vec<AdjustNode> = f
        .nodes
        .iter()
        .map(|(_, x, y, w, h)| AdjustNode {
            pos: (*x, *y),
            width_in: *w,
            height_in: *h,
            shape: NodeShape::Round {
                width_in: *w,
                height_in: *h,
                samplepoints: None,
                regular: true,
            },
            is_cluster: false,
            is_lnode: false,
        })
        .collect();
    let mut positions: Vec<(f64, f64)> = f.nodes.iter().map(|(_, x, y, _, _)| (*x, *y)).collect();
    let mut diag = Vec::new();
    adjust_nodes(&nodes, &mut positions, f.overlap, &f.attr, &mut diag)
        .map_err(|e| format!("{e:?}"))?;
    Ok(positions)
}
#[test]
#[ignore]
fn adjust_positions_bit_compare_against_reference_objects() {
    let exe = probe();
    let mut fixtures = fixtures();
    fixtures.push(dense_fixture());
    assert!(
        fixtures.len() >= 8,
        "the fixture family must cover the paths"
    );
    let mut total = 0usize;
    let mut diverged: Vec<String> = Vec::new();
    for (i, f) in fixtures.iter().enumerate() {
        let theirs = run_probe(&exe, f, i);
        let mine = run_rust(f).unwrap_or_else(|e| panic!("fixture {i}: the port refused: {e}"));
        assert_eq!(theirs.len(), mine.len(), "fixture {i}: node count diverged");
        for (k, ((tname, tx, ty), (mx, my))) in theirs.iter().zip(mine.iter()).enumerate() {
            assert_eq!(*tname, f.nodes[k].0, "fixture {i}: node order");
            let mut ulps = 0usize;
            if tx.to_bits() != mx.to_bits() {
                ulps += 1;
                diverged.push(format!(
                    "fixture {i} node {tname}.x: {tx:.17e} vs {mx:.17e} ({:x} vs {:x})",
                    tx.to_bits(),
                    mx.to_bits()
                ));
            }
            if ty.to_bits() != my.to_bits() {
                ulps += 1;
                diverged.push(format!(
                    "fixture {i} node {tname}.y: {ty:.17e} vs {my:.17e} ({:x} vs {:x})",
                    ty.to_bits(),
                    my.to_bits()
                ));
            }
            if ulps == 0 {
                total += 2;
            }
        }
    }
    assert!(
        diverged.is_empty(),
        "{} of {} position values bit-identical; divergences:\n{}",
        total,
        total + diverged.len(),
        diverged.join("\n")
    );
    eprintln!(
        "adjust gate: {total} position values bit-identical over {} fixtures",
        fixtures.len()
    );
}
fn fixtures() -> Vec<Fixture> {
    let mut v = Vec::new();
    let mut f = fixture(
        "a [width=3] b [width=3] a--b [len=1]".to_string(),
        &[("a", 0.0, 0.0, 3.0, 0.5), ("b", 1.4, 0.2, 3.0, 0.5)],
    );
    f.overlap = Some("voronoi");
    f.graph_attrs = "overlap=voronoi;".to_string();
    v.push(f);
    let mut f = fixture(
        "a [width=3] b [width=3] a--b".to_string(),
        &[("a", 0.0, 0.0, 3.0, 0.5), ("b", 1.4, 0.2, 3.0, 0.5)],
    );
    f.overlap = Some("oscale");
    f.graph_attrs = "overlap=oscale;".to_string();
    v.push(f);
    let mut f = fixture(
        "a [width=3] b [width=3] a--b".to_string(),
        &[("a", 0.0, 0.0, 3.0, 0.5), ("b", 1.4, 0.2, 3.0, 0.5)],
    );
    f.overlap = Some("true");
    f.graph_attrs = "overlap=true;".to_string();
    v.push(f);
    let mut f = fixture(
        "a [width=2] b [width=2] c [width=2] a--b--c".to_string(),
        &[
            ("a", 1.0, 1.0, 2.0, 1.0),
            ("b", 1.0, 1.0, 2.0, 1.0),
            ("c", 3.0, 1.0, 2.0, 1.0),
        ],
    );
    f.overlap = Some("voronoi");
    f.graph_attrs = "overlap=voronoi;".to_string();
    v.push(f);
    let mut f = fixture(
        "a b c a--b b--c".to_string(),
        &[
            ("a", 1.0, 2.0, 0.75, 0.5),
            ("b", 3.0, 1.0, 0.75, 0.5),
            ("c", 5.0, 3.0, 0.75, 0.5),
        ],
    );
    f.overlap = Some("none");
    f.graph_attrs = "normalize=45; scale=\"2,3\";".to_string();
    f.attr.normalize = Some("45");
    f.attr.scale = Some("2,3");
    f.attr.first_out_edge = Some((0, 1));
    v.push(f);
    for (spelling, mode) in [("scale", 1), ("scalexy", 0)] {
        let mut f = fixture(
            "a [width=2] b [width=2] c [width=2] a--b b--c".to_string(),
            &[
                ("a", 0.0, 0.0, 2.0, 1.0),
                ("b", 0.9, 0.3, 2.0, 1.0),
                ("c", 1.8, 0.6, 2.0, 1.0),
            ],
        );
        f.overlap = Some(mode_name(mode));
        f.graph_attrs = format!("overlap={spelling};");
        v.push(f);
    }
    let mut f = fixture(
        "a [width=1] b [width=1] a--b".to_string(),
        &[("a", 0.0, 0.0, 1.0, 0.75), ("b", 5.0, 0.0, 1.0, 0.75)],
    );
    f.overlap = Some("compress");
    f.graph_attrs = "overlap=compress;".to_string();
    v.push(f);
    let mut f = fixture(
        "a [width=2] b [width=2] a--b".to_string(),
        &[("a", 0.0, 0.0, 2.0, 1.0), ("b", 1.2, 0.3, 2.0, 1.0)],
    );
    f.overlap = Some("voronoi");
    f.graph_attrs = "overlap=voronoi; sep=0.2;".to_string();
    f.attr.sep = Some("0.2");
    v.push(f);
    let mut f = fixture(
        "a [width=2] b [width=2] a--b".to_string(),
        &[("a", 0.0, 0.0, 2.0, 1.0), ("b", 1.2, 0.3, 2.0, 1.0)],
    );
    f.overlap = Some("voronoi");
    f.graph_attrs = "overlap=voronoi; sep=2;".to_string();
    f.attr.sep = Some("2");
    v.push(f);
    for spelling in ["compress", "scale", "scalexy"] {
        let mut f = fixture(
            "a [width=0.75] b [width=0.75] a--b".to_string(),
            &[("a", 0.0, 0.0, 0.75, 0.5), ("b", 0.862, 0.0, 0.75, 0.5)],
        );
        f.overlap = Some(spelling);
        f.graph_attrs = format!("overlap={spelling};");
        v.push(f);
    }
    for spelling in ["compress", "scale", "scalexy"] {
        let mut f = fixture(
            "a [width=0.75] b [width=0.75] a--b".to_string(),
            &[("a", 0.0, 0.0, 0.75, 0.5), ("b", 0.861, 0.0, 0.75, 0.5)],
        );
        f.overlap = Some(spelling);
        f.graph_attrs = format!("overlap={spelling};");
        v.push(f);
    }
    let mut f = fixture(
        "a [width=3] b [width=3] a--b".to_string(),
        &[("a", 0.0, 0.0, 3.0, 0.5), ("b", 1.4, 0.2, 3.0, 0.5)],
    );
    f.graph_attrs = "scale=banana;".to_string();
    f.attr.scale = Some("banana");
    v.push(f);
    v
}
fn dense_fixture() -> Fixture {
    let mut f = fixture(
        "a [width=1.5] b [width=1.5] c [width=1.5] d [width=1.5] e [width=1.5] f [width=1.5]"
            .to_string(),
        &[
            ("a", 0.0, 0.0, 1.5, 1.0),
            ("b", 0.8, 0.4, 1.5, 1.0),
            ("c", 1.6, 0.0, 1.5, 1.0),
            ("d", 0.4, 1.2, 1.5, 1.0),
            ("e", 1.2, 1.4, 1.5, 1.0),
            ("f", 2.0, 0.8, 1.5, 1.0),
        ],
    );
    f.overlap = Some("voronoi");
    f.graph_attrs = "overlap=voronoi;".to_string();
    f
}
fn mode_name(mode: i32) -> &'static str {
    match mode {
        1 => "scale",
        0 => "scalexy",
        _ => unreachable!(),
    }
}
#[test]
fn no_corpus_file_sets_the_w5c_overlap_modes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../cross-validate");
    let list = root.join("corpus.list");
    let text = std::fs::read_to_string(&list).expect("corpus.list is committed");
    let mut hits = Vec::new();
    for entry in text.lines().filter(|l| !l.trim().is_empty()) {
        let src = root.join(entry);
        let bytes = std::fs::read(&src).expect("corpus file");
        let src_text: String = bytes.iter().map(|&b| b as char).collect();
        let lower = src_text.to_ascii_lowercase();
        for spelling in ["vpsc", "ipsep", "ortho", "portho"] {
            if lower.contains(&format!("overlap={spelling}"))
                || lower.contains(&format!("overlap = {spelling}"))
            {
                hits.push(format!("{entry}: overlap={spelling}"));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "the accepted corpus reached a W5c overlap mode: {hits:?}"
    );
}
#[test]
fn mode_resolution_matches_this_builds_table() {
    let mut diag = Vec::new();
    let am = get_adjust_mode(None, &mut diag);
    assert_eq!(
        (am.mode, am.print),
        (graphviz::layout::neato::adjust::AdjustMode::None, "none")
    );
    let am = get_adjust_mode(Some(""), &mut diag);
    assert_eq!(am.mode, graphviz::layout::neato::adjust::AdjustMode::None);
    let am = get_adjust_mode(Some("false"), &mut diag);
    assert_eq!(am.mode, graphviz::layout::neato::adjust::AdjustMode::Prism);
    assert_eq!(am.value, 1000);
    let am = get_adjust_mode(Some("no"), &mut diag);
    assert_eq!(am.mode, graphviz::layout::neato::adjust::AdjustMode::Prism);
    let am = get_adjust_mode(Some("true"), &mut diag);
    assert_eq!(am.mode, graphviz::layout::neato::adjust::AdjustMode::None);
    for (spelling, want) in [
        ("voronoi", graphviz::layout::neato::adjust::AdjustMode::Vor),
        ("VORONOI", graphviz::layout::neato::adjust::AdjustMode::Vor),
        ("scale", graphviz::layout::neato::adjust::AdjustMode::NScale),
        (
            "compress",
            graphviz::layout::neato::adjust::AdjustMode::Compress,
        ),
        ("oscale", graphviz::layout::neato::adjust::AdjustMode::Scale),
        (
            "scalexy",
            graphviz::layout::neato::adjust::AdjustMode::ScaleXY,
        ),
        ("vpsc", graphviz::layout::neato::adjust::AdjustMode::Vpsc),
        ("ipsep", graphviz::layout::neato::adjust::AdjustMode::Ipsep),
        ("ortho", graphviz::layout::neato::adjust::AdjustMode::Ortho),
        (
            "porthoyx",
            graphviz::layout::neato::adjust::AdjustMode::POrthoyx,
        ),
    ] {
        let am = get_adjust_mode(Some(spelling), &mut diag);
        assert_eq!(am.mode, want, "{spelling}");
    }
    let am = get_adjust_mode(Some("prism0"), &mut diag);
    assert_eq!(am.mode, graphviz::layout::neato::adjust::AdjustMode::Prism);
    assert_eq!(am.value, 0);
    diag.clear();
    let am = get_adjust_mode(Some("banana"), &mut diag);
    assert_eq!(am.mode, graphviz::layout::neato::adjust::AdjustMode::Prism);
    assert_eq!(
        diag.iter().last().map(|(_, t)| t.as_str()),
        Some("Unrecognized overlap value \"banana\" - using false\n")
    );
    diag.clear();
    let am = get_adjust_mode(Some("1"), &mut diag);
    assert_eq!(am.mode, graphviz::layout::neato::adjust::AdjustMode::None);
    assert!(diag.is_empty(), "digit-led values warn never");
}
