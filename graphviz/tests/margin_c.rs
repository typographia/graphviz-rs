//! The graph-level `margin` render attribute (docs/specs/2026-10-05-margin-fix-brief.md):
//! the byte pins for the render-layer wave, compared against the reference
//! build at test time — no committed goldens (the suites' live-oracle form).
//!
//! C reference behavior, traced to source and probed on
//! `cross-validate/ref-root/bin/dot` (graphviz 16.1.0):
//!
//! * *Parse* (`init_gvc`, emit.c:3227-3240): `agget(g, "margin")` through
//!   `sscanf("%lf,%lf")` — count 1 pads BOTH axes, count 0 leaves the
//!   format default — times `POINTS_PER_INCH` (the attr is INCH).  No
//!   clamp: negative margins are accepted and *shrink* the page.
//! * *Default* (`init_job_margin`, emit.c:3309-3330): `-Tsvg` selects as
//!   `GVRENDER_PLUGIN` (gvrender.c:95 returns it for every successful
//!   selection), so the device features' `default_margin {0., 0.}`
//!   (gvrender_core_svg.c:816-822) is the arm that runs.
//! * *Consumers*: `job->margin` feeds ONLY `init_job_pagination`
//!   (emit.c:1191-1300) — `pageSize = fmax(0, -2·margin)` then `fmax(·,
//!   imageSize)` per axis (the svg device has no `GVDEVICE_DOES_PAGES` and
//!   a 0×0 default page), `width`/`height = ROUND((pageSize + 2·margin) ×
//!   dpi / 72)`, `canvasBox = margin + centering …`,
//!   `pageBoundingBox = ROUND(canvasBox × dpi / 72)`, and — through
//!   `setup_page` (emit.c:1566-1582, running inside `emit_page`, AFTER the
//!   pagination's rotation swap) — the translate's `±canvasBox.LL / zoom`
//!   terms.  The only other landed formats read nothing: the `-Tdot` core
//!   never touches `job->margin`/`width`/`height`, `-Tplain` prints only
//!   `job->zoom` (output.c:141), and `-Tcanon` never renders.
//! * *Huge finite margins* hit `gvprintdouble`'s 50-byte buffer
//!   (gvdevice.c:517-522): `%.02f` renderings longer than 49 bytes
//!   truncate — and a truncation cutting inside the two-digit fraction
//!   trips `gv_trim_zeros`' live assert (gvdevice.c:500, SIGABRT in the
//!   reference with **0 stdout bytes** — the header dies in the stdio
//!   buffer).  The port transcribes all three regimes; the assert regime is
//!   the DEV-009 crash-for-crash class (intentional named abort, rc 101 vs
//!   C's 134, the C anchor on stderr).
//!
//! RULEBOOK §7.6: an oracle-required test must **panic when the oracle is
//! absent**.  Run with the deep sweep: `cargo test -- --ignored`.

use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Resolves a path under `cross-validate/`, which lives in the repository
/// root (three levels up from the crate; worktrees symlink it).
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

/// The reference `dot`.  Panics when absent (RULEBOOK §7.6).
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
    /// The terminating signal, when the process was killed (C's SIGABRT
    /// regime — `code()` is None there).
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

/// The pin: our bytes/rc equal the oracle's for `src` under `format`.
fn pin_fmt(format: &str, src: &str) {
    let label = format!("{format} {src:?}");
    let expected = run(&oracle(), &[format], src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &[format], src);
    assert_eq!(
        got.code, expected.code,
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

// ---------------------------------------------------------------------------
// the brief's probe set, × -Tsvg — every pin carries a real ref leg
// ---------------------------------------------------------------------------

/// The dispatch probe: C expands the canvas by the margin on every side
/// (width 62→134pt, height 116→188pt, viewBox LL = the margin, translate
/// gains `+margin.x` / `+margin.y` after the y negate).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_half_inch_expands_the_page() {
    pin_svg("digraph{margin=0.5; a->b;}");
}

/// `margin=0` and `margin="0,0"`: the attr is SET (count 1/2, zero) but
/// numerically equals the svg default — byte-identity with the absent case.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_zero_is_the_default_shape() {
    pin_svg("digraph{margin=0; a->b;}");
    pin_svg("digraph{margin=\"0,0\"; a->b;}");
    pin_svg("digraph{a->b;}");
}

/// Per-axis margins: `margin="0.5,1"` puts 36pt on x and 72pt on y
/// (`i > 1` is the only read of `yf`).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_per_axis() {
    pin_svg("digraph{margin=\"0.5,1\"; a->b;}");
}

/// Negative margins are accepted unparsed-to-unclamped: C *shrinks* the
/// page (width/height collapse toward 0pt) and the canvas box goes negative
/// (viewBox LL/UR both negative).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_negative_shrinks_the_page() {
    pin_svg("digraph{margin=-1; a->b;}");
    pin_svg("digraph{margin=-2; a->b;}");
    pin_svg("digraph{margin=\"-0.5,-0.5\"; a->b;}");
}

/// `center=true` (input.c:689, mapbool → false when absent) turns the
/// negative margin's oversized page into a centered canvas: centering =
/// (pageSize − imageSize)/2 joins the canvas box (emit.c:1265-1283).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_negative_with_center_centers_the_canvas() {
    pin_svg("digraph{margin=-2; center=true; a->b;}");
}

/// The margin survives the `size` fit: zoom divides the translate's
/// `canvasBox.LL` term (`canvasBox.LL / zoom`), so the margin grows in
/// device units under scaling (probed: translate 62 170 at zoom 0.62069).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_interacts_with_size_through_zoom() {
    pin_svg("digraph{margin=0.5; size=\"1,1\"; a->b;}");
}

/// Parse corners (`init_gvc`'s sscanf): `abc` converts nothing (count 0 →
/// the format default); `1x,2` stops at the literal comma mismatch (count 1
/// → both axes = 1in); `0.5,` leaves the second conversion short (count 1
/// → both axes = 0.5in); `,-3` converts nothing (count 0 → unset, NOT
/// (0,-3)); `.75` and `1in` are strtod prefixes (72pt / 72pt).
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

/// Clusters: the margin is a page-level expand only — the cluster boxes and
/// the emit walk are untouched, width/height/viewBox/translate all shift.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_with_clusters_is_page_level() {
    pin_svg("digraph{margin=0.5; subgraph cluster0{a->b;} c;}");
}

/// `rotate=90`: init_job_pagination computes the page math in page
/// orientation, swaps `imageSize`/`margin` back, then swaps
/// `pageBoundingBox`/`canvasBox` to device orientation — and `setup_page`
/// (running later) reads the SWAPPED canvasBox in its translate
/// (probed: margin="0.5,1" rotate=90 → viewBox "36.00 72.00 152.00
/// 134.00", translate(-94 184)).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_with_rotation_swaps_in_c_order() {
    pin_svg("digraph{margin=0.5; rotate=90; a->b;}");
    pin_svg("digraph{margin=\"0.5,1\"; rotate=90; a->b;}");
}

/// The INT_MIN regime: `margin="1e300"` puts inf-scale values through the
/// ROUND chain — C's (int) cast is cvttsd2si → INT_MIN, printed verbatim
/// (`-2147483648pt`, `viewBox="-2147483648.00 …"`); the translate survives
/// as inf (`gvprintdouble`'s ±0.005 gate and glibc's inf spelling).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_overflow_prints_int_min_and_inf() {
    pin_svg("digraph{margin=\"1e300\"; a->b;}");
    pin_svg("digraph{margin=inf; a->b;}");
}

// ---------------------------------------------------------------------------
// gvprintdouble's 50-byte buffer (gvdevice.c:514-526)
// ---------------------------------------------------------------------------

/// 46-digit integer part: the `%.02f` rendering fits `buf[50]` exactly, so
/// only `gv_trim_zeros`' ".00" trim runs.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_huge_fits_the_50_byte_buffer() {
    pin_svg("digraph{margin=\"1e44\"; a->b;}");
}

/// 49+ digit integer parts: `snprintf(buf, 50, …)` truncates to 49 bytes
/// with no '.' in the string — `gv_trim_zeros` returns it whole, rc 0.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_huge_truncates_without_a_dot() {
    pin_svg("digraph{margin=\"1e47\"; a->b;}");
    pin_svg("digraph{margin=\"1e49\"; a->b;}");
}

/// 47–48 digit integer parts: the 49-byte truncation cuts inside the
/// fraction, where `gv_trim_zeros`' live assert aborts the reference
/// (SIGABRT rc 134, 0 stdout bytes — the header dies in C's stdio buffer).
/// The port's INVARIANT abort is the DEV-009 crash-for-crash class: rc 101,
/// 0 stdout bytes, the C anchor on stderr.  The rc pair is asserted
/// per side; stdout equality (0 == 0) and the port's anchor are the gates.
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
        assert_eq!(expected.stdout.len(), 0, "reference stdout must be empty (stdio buffer dies with the abort) for {src:?}");
        assert_eq!(
            got.code,
            Some(101),
            "port should abort loudly for {src:?}, got {:?}",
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

// ---------------------------------------------------------------------------
// the other landed formats read nothing — the disposition pins
// ---------------------------------------------------------------------------

/// `-Tcanon` never renders: `margin` round-trips as a normal graph attr and
/// the bytes are the same binary the port already matched (the attr's canon
/// emission, not the render margin).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_is_render_only_for_canon() {
    pin_fmt("-Tcanon", "digraph{margin=0.5; a->b;}");
}

/// `-Tdot`'s core never reads `job->margin`/`width`/`height` — the bb line
/// is GD_bb.  Same round-trip shape as canon.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_is_render_only_for_dot() {
    pin_fmt("-Tdot", "digraph{margin=0.5; a->b;}");
}

/// `-Tplain` prints only `job->zoom` (output.c:141) and `GD_bb` — margin
/// blind: with/without the attr the bytes are identical (probed both sides).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_is_render_only_for_plain() {
    pin_fmt("-Tplain", "digraph{margin=0.5; a->b;}");
}
