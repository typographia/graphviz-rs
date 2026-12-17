//! The graph-level `margin` render attribute (docs/specs/2026-10-05-margin-fix-brief.md):
use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
fn under_cross_validate(rel: &[&str]) -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for root in [manifest.join(".."), manifest.join("../../../..")] {
        let mut p = root.join("cross-validate");
        for part in rel {
            p.push(part);
        }
        if p.exists() {
            return Some(p);
        }
    }
    None
}
fn oracle() -> PathBuf {
    under_cross_validate(&["ref-root", "bin", "dot"]).expect(
        "the reference dot is required for the margin pins \
         (cross-validate/ref-root/bin/dot absent)",
    )
}
struct Run {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: Option<i32>,
    signal: Option<i32>,
}
fn run(bin: &Path, args: &[&str], src: &str) -> Run {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin piped")
        .write_all(src.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait dot");
    Run {
        stdout: out.stdout,
        stderr: out.stderr,
        code: out.status.code(),
        signal: out.status.signal(),
    }
}
fn pin_fmt(format: &str, src: &str) {
    let label = format!("{format} {src:?}");
    let expected = run(&oracle(), &[format], src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &[format], src);
    assert_eq!(
        got.code,
        expected.code,
        "exit code diverges from the oracle for {label} \
         (stderr: {} vs {})",
        String::from_utf8_lossy(&got.stderr),
        String::from_utf8_lossy(&expected.stderr),
    );
    assert_eq!(
        String::from_utf8_lossy(&got.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "stdout bytes diverge from the oracle for {label}"
    );
    assert_eq!(
        String::from_utf8_lossy(&got.stderr),
        String::from_utf8_lossy(&expected.stderr),
        "stderr bytes diverge from the oracle for {label}"
    );
}
fn pin_svg(src: &str) {
    pin_fmt("-Tsvg", src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_half_inch_expands_the_page() {
    pin_svg("digraph{margin=0.5; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_zero_is_the_default_shape() {
    pin_svg("digraph{margin=0; a->b;}");
    pin_svg("digraph{margin=\"0,0\"; a->b;}");
    pin_svg("digraph{a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_per_axis() {
    pin_svg("digraph{margin=\"0.5,1\"; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_negative_shrinks_the_page() {
    pin_svg("digraph{margin=-1; a->b;}");
    pin_svg("digraph{margin=-2; a->b;}");
    pin_svg("digraph{margin=\"-0.5,-0.5\"; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_negative_with_center_centers_the_canvas() {
    pin_svg("digraph{margin=-2; center=true; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_interacts_with_size_through_zoom() {
    pin_svg("digraph{margin=0.5; size=\"1,1\"; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_parse_corners() {
    pin_svg("digraph{margin=abc; a->b;}");
    pin_svg("digraph{margin=\"1x,2\"; a->b;}");
    pin_svg("digraph{margin=\"0.5,\"; a->b;}");
    pin_svg("digraph{margin=\",-3\"; a->b;}");
    pin_svg("digraph{margin=.75; a->b;}");
    pin_svg("digraph{margin=\"1in\"; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_with_clusters_is_page_level() {
    pin_svg("digraph{margin=0.5; subgraph cluster0{a->b;} c;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_with_rotation_swaps_in_c_order() {
    pin_svg("digraph{margin=0.5; rotate=90; a->b;}");
    pin_svg("digraph{margin=\"0.5,1\"; rotate=90; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_overflow_prints_int_min_and_inf() {
    pin_svg("digraph{margin=\"1e300\"; a->b;}");
    pin_svg("digraph{margin=inf; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_huge_fits_the_50_byte_buffer() {
    pin_svg("digraph{margin=\"1e44\"; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_huge_truncates_without_a_dot() {
    pin_svg("digraph{margin=\"1e47\"; a->b;}");
    pin_svg("digraph{margin=\"1e49\"; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_huge_mid_fraction_is_a_loud_defined_abort() {
    for src in [
        "digraph{margin=\"1e45\"; a->b;}",
        "digraph{margin=\"1e46\"; a->b;}",
        "digraph{margin=\"-1e45\"; a->b;}",
    ] {
        let expected = run(&oracle(), &["-Tsvg"], src);
        let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &["-Tsvg"], src);
        assert_eq!(
            expected.signal,
            Some(6),
            "reference should die of SIGABRT for {src:?} (gvdevice.c:500), \
             got signal {:?} code {:?}",
            expected.signal,
            expected.code
        );
        assert_eq!(
            expected.stdout.len(),
            0,
            "reference stdout must be empty (stdio buffer dies with the abort) for {src:?}"
        );
        assert_eq!(
            got.code,
            Some(1),
            "port should report an error for {src:?}, got {:?}",
            got.code
        );
        assert_eq!(got.stdout.len(), 0, "port stdout must be empty for {src:?}");
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(
            err.contains("gvdevice.c:500"),
            "port stderr must carry the C anchor for {src:?}, got: {err}"
        );
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_is_render_only_for_canon() {
    pin_fmt("-Tcanon", "digraph{margin=0.5; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_is_render_only_for_dot() {
    pin_fmt("-Tdot", "digraph{margin=0.5; a->b;}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_is_render_only_for_plain() {
    pin_fmt("-Tplain", "digraph{margin=0.5; a->b;}");
}
